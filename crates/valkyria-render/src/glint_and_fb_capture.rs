//! 1-to-1 Minecraft 1.8.9 Dynamic Lightmap (`EntityRenderer.updateLightmap`),
//! GPU Framebuffer Screenshot Row-Unpadding (`wgpu` 256-byte row alignment +
//! BGRA8 -> RGBA8 swizzle), and Enchantment Glint WGSL Shader & Uniform
//! (`RenderItem.renderEffect` / `LayerArmorBase.renderGlint`).
//!
//! 1-to-1 parity with the decompiled 1.8.9 client:
//! - `net.minecraft.world.WorldProvider.generateLightBrightnessTable`
//! - `net.minecraft.world.WorldProviderHell.generateLightBrightnessTable`
//! - `net.minecraft.world.WorldProviderEnd`
//! - `net.minecraft.world.World.getSunBrightness`
//! - `net.minecraft.client.renderer.EntityRenderer.updateTorchFlicker`
//! - `net.minecraft.client.renderer.EntityRenderer.updateLightmap`
//! - `net.minecraft.client.renderer.EntityRenderer.getNightVisionBrightness`
//! - `net.minecraft.client.renderer.entity.RenderItem.renderEffect`
//! - `net.minecraft.client.renderer.entity.layers.LayerArmorBase.renderGlint`
//!
//! Zero external crate dependencies: compiles standalone with
//! `rustc --edition=2024 --test -D warnings` and drops directly into
//! `valkyria-render`.

use std::fmt;

// ============================================================================
// 1. Exact 16x16 Vanilla 1.8.9 Dynamic Lightmap Generator
// ============================================================================

/// Side length of the vanilla 1.8.9 dynamic lightmap texture (`16x16` texels).
pub const LIGHTMAP_SIZE: usize = 16;

/// Total number of texels in the 16x16 lightmap (`block 0..=15` x `sky 0..=15`).
pub const LIGHTMAP_TEXEL_COUNT: usize = LIGHTMAP_SIZE * LIGHTMAP_SIZE;

/// Total byte size of the 16x16 RGBA8 lightmap texture (`1024` bytes).
pub const LIGHTMAP_RGBA8_BYTES: usize = LIGHTMAP_TEXEL_COUNT * 4;

/// Dimension lightmap profile matching `WorldProvider`, `WorldProviderHell`,
/// and `WorldProviderEnd` in vanilla 1.8.9.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LightmapDimension {
    /// Dimension `0`: `ambient = 0.0`, dynamic day/night sun brightness.
    #[default]
    Overworld,
    /// Dimension `-1`: `ambient = 0.1`, fixed `celestialAngle = 0.5` (`sun_brightness = 0.2`),
    /// producing the iconic warm red-orange Nether ambient glow even at light level `0`.
    Nether,
    /// Dimension `1`: `ambient = 0.0`, cool cyan-green End override (`0.22 / 0.28 / 0.25 + block * 0.75`).
    End,
}

impl LightmapDimension {
    /// Convert a vanilla 1.8.9 numeric dimension ID (`-1` Nether, `0` Overworld, `1` End).
    #[inline]
    pub const fn from_dimension_id(dimension_id: i32) -> Self {
        match dimension_id {
            -1 => Self::Nether,
            1 => Self::End,
            _ => Self::Overworld,
        }
    }

    /// Return the vanilla 1.8.9 numeric dimension ID (`-1`, `0`, or `1`).
    #[inline]
    pub const fn dimension_id(self) -> i32 {
        match self {
            Self::Overworld => 0,
            Self::Nether => -1,
            Self::End => 1,
        }
    }

    /// Ambient light floor used by `WorldProvider.generateLightBrightnessTable()`.
    ///
    /// `0.0` in Overworld & End (`WorldProvider`), `0.1` in Nether (`WorldProviderHell`).
    #[inline]
    pub const fn ambient_light(self) -> f32 {
        match self {
            Self::Overworld | Self::End => 0.0,
            Self::Nether => 0.1,
        }
    }

    /// Generate the exact 16-entry `lightBrightnessTable` for this dimension.
    #[inline]
    pub fn light_brightness_table(self) -> [f32; LIGHTMAP_SIZE] {
        generate_light_brightness_table(self.ambient_light())
    }
}

/// Exact vanilla 1.8.9 `WorldProvider.generateLightBrightnessTable()`.
///
/// For each light level `i` in `0..=15`:
/// ```text
/// f1 = 1.0 - (i as f32) / 15.0;
/// table[i] = (1.0 - f1) / (f1 * 3.0 + 1.0) * (1.0 - ambient) + ambient;
/// ```
/// With `ambient = 0.0` (Overworld/End), `table[0] = 0.0` and `table[15] = 1.0`.
/// With `ambient = 0.1` (Nether), `table[0] = 0.1` and `table[15] = 1.0`.
pub fn generate_light_brightness_table(ambient: f32) -> [f32; LIGHTMAP_SIZE] {
    let mut table = [0.0f32; LIGHTMAP_SIZE];
    for (i, slot) in table.iter_mut().enumerate() {
        let f1 = 1.0f32 - (i as f32) / 15.0f32;
        *slot = (1.0f32 - f1) / (f1 * 3.0f32 + 1.0f32) * (1.0f32 - ambient) + ambient;
    }
    table
}

/// Exact vanilla 1.8.9 `WorldProvider.calculateCelestialAngle(worldTime, partialTicks)`.
pub(crate) fn calculate_celestial_angle_189(world_time: i64, partial_ticks: f32) -> f32 {
    let time_of_day = world_time.rem_euclid(24_000) as f32;
    let mut f = (time_of_day + partial_ticks) / 24_000.0f32 - 0.25f32;
    if f < 0.0 {
        f += 1.0;
    }
    if f > 1.0 {
        f -= 1.0;
    }
    let f1 = 1.0f32 - (((f64::from(f) * std::f64::consts::PI).cos() + 1.0) / 2.0) as f32;
    f + (f1 - f) / 3.0f32
}

/// Exact vanilla 1.8.9 `MathHelper.cos(float)` (`SIN_TABLE[(int)(x * 10430.378F + 16384.0F) & 65535]`).
#[inline]
fn math_helper_cos_189(radians: f32) -> f32 {
    let idx = ((radians * 10_430.378f32 + 16_384.0f32) as i32) & 65_535;
    ((f64::from(idx)) * std::f64::consts::PI * 2.0 / 65_536.0).sin() as f32
}

/// Exact vanilla 1.8.9 `World.getSunBrightness(partialTicks)` (`0.2..=1.0`).
///
/// - Overworld noon (`world_time = 6000`, clear): `1.0`
/// - Overworld midnight (`world_time = 18000`, clear): `0.2`
/// - Rain / thunder each attenuate the solar term by `5/16` (`0.3125`).
pub fn compute_sun_brightness(
    world_time: i64,
    partial_ticks: f32,
    rain_strength: f32,
    thunder_strength: f32,
) -> f32 {
    let angle = calculate_celestial_angle_189(world_time, partial_ticks);
    let mut f1 =
        1.0f32 - (math_helper_cos_189(angle * std::f32::consts::PI * 2.0f32) * 2.0f32 + 0.2f32);
    f1 = f1.clamp(0.0, 1.0);
    f1 = 1.0f32 - f1;
    let rain = f64::from(rain_strength.clamp(0.0, 1.0));
    let thunder = f64::from(thunder_strength.clamp(0.0, 1.0));
    f1 = (f64::from(f1) * (1.0 - rain * 5.0 / 16.0)) as f32;
    f1 = (f64::from(f1) * (1.0 - thunder * 5.0 / 16.0)) as f32;
    f1 * 0.8f32 + 0.2f32
}

/// Exact vanilla 1.8.9 `EntityRenderer.getNightVisionBrightness(player, partialTicks)`.
///
/// - `duration_ticks <= 0`: `0.0` (inactive)
/// - `duration_ticks > 200`: `1.0` (steady full night vision)
/// - `1..=200`: `0.7 + sin((duration_ticks - partial_ticks) * PI * 0.2) * 0.3` (10-second fade pulse)
#[inline]
pub fn night_vision_brightness(duration_ticks: i32, partial_ticks: f32) -> f32 {
    if duration_ticks <= 0 {
        return 0.0;
    }
    if duration_ticks > 200 {
        1.0
    } else {
        0.7f32 + ((duration_ticks as f32 - partial_ticks) * std::f32::consts::PI * 0.2f32).sin() * 0.3f32
    }
}

/// Exact 20 TPS vanilla 1.8.9 torch flicker random walk (`EntityRenderer.updateTorchFlicker`).
///
/// Mirrors:
/// ```java
/// torchFlickerDX = (float)(torchFlickerDX + (Math.random() - Math.random()) * Math.random() * Math.random());
/// torchFlickerDX = (float)(torchFlickerDX * 0.9);
/// torchFlickerX = torchFlickerX + (torchFlickerDX - torchFlickerX) * 1.0F;
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TorchFlickerState {
    pub torch_flicker_x: f32,
    pub torch_flicker_dx: f32,
    rng_state: u64,
}

impl Default for TorchFlickerState {
    fn default() -> Self {
        Self::new(0x9E37_79B9_7F4A_7C15)
    }
}

impl TorchFlickerState {
    /// Create a new torch flicker state with a deterministic PRNG seed.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self {
            torch_flicker_x: 0.0,
            torch_flicker_dx: 0.0,
            rng_state: if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed },
        }
    }

    /// Generate a uniform `[0.0, 1.0)` `f64` (53 bits of precision, matching `Math.random()`).
    #[inline]
    fn next_unit_f64(&mut self) -> f64 {
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        let bits = x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    /// Advance by one 20 TPS tick using explicit `[0.0, 1.0)` random draws
    /// `(r0, r1, r2, r3)` for exact deterministic verification.
    #[inline]
    pub fn step_with_randoms(&mut self, r0: f64, r1: f64, r2: f64, r3: f64) -> f32 {
        self.torch_flicker_dx = (f64::from(self.torch_flicker_dx) + (r0 - r1) * r2 * r3) as f32;
        self.torch_flicker_dx = (f64::from(self.torch_flicker_dx) * 0.9) as f32;
        self.torch_flicker_x += (self.torch_flicker_dx - self.torch_flicker_x) * 1.0f32;
        self.torch_flicker_x
    }

    /// Advance by one 20 TPS client tick (`EntityRenderer.updateTorchFlicker`).
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let r0 = self.next_unit_f64();
        let r1 = self.next_unit_f64();
        let r2 = self.next_unit_f64();
        let r3 = self.next_unit_f64();
        self.step_with_randoms(r0, r1, r2, r3)
    }

    /// Current `torchFlickerX` scalar fed into [`LightmapParams::torch_flicker`].
    #[inline]
    pub const fn value(&self) -> f32 {
        self.torch_flicker_x
    }
}

/// Complete per-frame input parameters for vanilla 1.8.9 `EntityRenderer.updateLightmap`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightmapParams {
    /// Active dimension (`Overworld`, `Nether`, or `End`).
    pub dimension: LightmapDimension,
    /// `World.getSunBrightness(1.0F)` in `0.2..=1.0` (`1.0` noon, `0.2` midnight).
    /// Ignored in `Nether` where vanilla `WorldProviderHell` fixes `celestialAngle = 0.5` (`sun_brightness = 0.2`).
    pub sun_brightness: f32,
    /// Current `EntityRenderer.torchFlickerX` from [`TorchFlickerState`].
    pub torch_flicker: f32,
    /// True when `World.getLastLightningBolt() > 0` (overrides sky brightness multiplier to `1.0`).
    pub lightning_flash: bool,
    /// `GameSettings.gammaSetting` (`0.0` = Moody, `0.5` = Default, `1.0` = Bright).
    pub gamma_setting: f32,
    /// `0.0` when Night Vision is inactive, otherwise `EntityRenderer.getNightVisionBrightness` (`0.4..=1.0`).
    pub night_vision_brightness: f32,
    /// Interpolated Wither / boss sky darkening factor (`0.0..=1.0`, `EntityRenderer.bossColorModifier`).
    pub boss_darken_sky: f32,
}

impl Default for LightmapParams {
    fn default() -> Self {
        Self {
            dimension: LightmapDimension::Overworld,
            sun_brightness: 1.0,
            torch_flicker: 0.0,
            lightning_flash: false,
            gamma_setting: 0.5,
            night_vision_brightness: 0.0,
            boss_darken_sky: 0.0,
        }
    }
}

impl LightmapParams {
    /// Overworld midday clear sky preset (`sun_brightness = 1.0`, `gamma = 0.5`).
    #[inline]
    pub const fn overworld_noon(gamma_setting: f32) -> Self {
        Self {
            dimension: LightmapDimension::Overworld,
            sun_brightness: 1.0,
            torch_flicker: 0.0,
            lightning_flash: false,
            gamma_setting,
            night_vision_brightness: 0.0,
            boss_darken_sky: 0.0,
        }
    }

    /// Overworld midnight clear sky preset (`sun_brightness = 0.2`).
    #[inline]
    pub const fn overworld_midnight(gamma_setting: f32) -> Self {
        Self {
            dimension: LightmapDimension::Overworld,
            sun_brightness: 0.2,
            torch_flicker: 0.0,
            lightning_flash: false,
            gamma_setting,
            night_vision_brightness: 0.0,
            boss_darken_sky: 0.0,
        }
    }

    /// Nether preset (`ambient = 0.1`, fixed `sun_brightness = 0.2`).
    #[inline]
    pub const fn nether(gamma_setting: f32) -> Self {
        Self {
            dimension: LightmapDimension::Nether,
            sun_brightness: 0.2,
            torch_flicker: 0.0,
            lightning_flash: false,
            gamma_setting,
            night_vision_brightness: 0.0,
            boss_darken_sky: 0.0,
        }
    }

    /// The End preset (`0.22 / 0.28 / 0.25` cool cyan-green ambient).
    #[inline]
    pub const fn end(gamma_setting: f32) -> Self {
        Self {
            dimension: LightmapDimension::End,
            sun_brightness: 1.0,
            torch_flicker: 0.0,
            lightning_flash: false,
            gamma_setting,
            night_vision_brightness: 0.0,
            boss_darken_sky: 0.0,
        }
    }

    /// Set Night Vision intensity from remaining potion duration and `partial_ticks`.
    #[inline]
    pub fn with_night_vision(mut self, duration_ticks: i32, partial_ticks: f32) -> Self {
        self.night_vision_brightness = night_vision_brightness(duration_ticks, partial_ticks);
        self
    }
}

/// Exact 16x16 vanilla 1.8.9 dynamic lightmap texture (`1024` RGBA8 bytes).
///
/// Texel layout matches `EntityRenderer.lightmapColors[sky * 16 + block]`:
/// - U / X axis (`0..=15`): `block_light`
/// - V / Y axis (`0..=15`): `sky_light`
///
/// Ready to upload directly with `wgpu::Queue::write_texture` (`width = 16`,
/// `height = 16`, `bytes_per_row = Some(64)`, `format = Rgba8Unorm`).
#[derive(Debug, Clone, PartialEq)]
pub struct LightmapTexture189 {
    rgba8: [u8; LIGHTMAP_RGBA8_BYTES],
    rgb_f32: [[f32; 3]; LIGHTMAP_TEXEL_COUNT],
}

impl Default for LightmapTexture189 {
    fn default() -> Self {
        Self::generate(&LightmapParams::default())
    }
}

impl LightmapTexture189 {
    /// Allocate and compute a fresh 16x16 lightmap for `params`.
    pub fn generate(params: &LightmapParams) -> Self {
        let mut tex = Self {
            rgba8: [255u8; LIGHTMAP_RGBA8_BYTES],
            rgb_f32: [[1.0; 3]; LIGHTMAP_TEXEL_COUNT],
        };
        tex.update(params);
        tex
    }

    /// Recompute all 256 lightmap texels in-place using the exact vanilla 1.8.9
    /// `EntityRenderer.updateLightmap` pipeline.
    pub fn update(&mut self, params: &LightmapParams) {
        let table = params.dimension.light_brightness_table();

        // In vanilla 1.8.9 WorldProviderHell.calculateCelestialAngle() always returns 0.5F,
        // which makes World.getSunBrightness(1.0F) always equal 0.2F in the Nether.
        let sun = match params.dimension {
            LightmapDimension::Nether => 0.2f32,
            LightmapDimension::Overworld | LightmapDimension::End => {
                params.sun_brightness.clamp(0.0, 1.0)
            }
        };
        let sun_scaled = sun * 0.95f32 + 0.05f32;
        let block_scale = params.torch_flicker * 0.1f32 + 1.5f32;
        let boss = params.boss_darken_sky.clamp(0.0, 1.0);
        let nv = params.night_vision_brightness.clamp(0.0, 1.0);
        let gamma = params.gamma_setting;

        for idx in 0..LIGHTMAP_TEXEL_COUNT {
            let sky = idx / LIGHTMAP_SIZE;
            let block = idx % LIGHTMAP_SIZE;

            let mut sky_l = table[sky] * sun_scaled;
            let block_l = table[block] * block_scale;
            if params.lightning_flash {
                sky_l = table[sky];
            }

            let sky_r = sky_l * (sun * 0.65f32 + 0.35f32);
            let sky_g = sky_l * (sun * 0.65f32 + 0.35f32);
            let block_g = block_l * ((block_l * 0.6f32 + 0.4f32) * 0.6f32 + 0.4f32);
            let block_b = block_l * (block_l * block_l * 0.6f32 + 0.4f32);

            let mut r = sky_r + block_l;
            let mut g = sky_g + block_g;
            let mut b = sky_l + block_b;

            r = r * 0.96f32 + 0.03f32;
            g = g * 0.96f32 + 0.03f32;
            b = b * 0.96f32 + 0.03f32;

            if boss > 0.0f32 {
                r = r * (1.0f32 - boss) + r * 0.7f32 * boss;
                g = g * (1.0f32 - boss) + g * 0.6f32 * boss;
                b = b * (1.0f32 - boss) + b * 0.6f32 * boss;
            }

            if params.dimension == LightmapDimension::End {
                r = 0.22f32 + block_l * 0.75f32;
                g = 0.28f32 + block_g * 0.75f32;
                b = 0.25f32 + block_b * 0.75f32;
            }

            if nv > 0.0f32 {
                let mut inv = 1.0f32 / r.max(1e-6);
                let inv_g = 1.0f32 / g.max(1e-6);
                if inv > inv_g {
                    inv = inv_g;
                }
                let inv_b = 1.0f32 / b.max(1e-6);
                if inv > inv_b {
                    inv = inv_b;
                }
                r = r * (1.0f32 - nv) + r * inv * nv;
                g = g * (1.0f32 - nv) + g * inv * nv;
                b = b * (1.0f32 - nv) + b * inv * nv;
            }

            if r > 1.0f32 {
                r = 1.0f32;
            }
            if g > 1.0f32 {
                g = 1.0f32;
            }
            if b > 1.0f32 {
                b = 1.0f32;
            }

            // Vanilla 1.8.9 gamma S-curve: c_gamma = 1 - (1 - c)^4
            let ir = 1.0f32 - r;
            let ig = 1.0f32 - g;
            let ib = 1.0f32 - b;
            let sr = 1.0f32 - ir * ir * ir * ir;
            let sg = 1.0f32 - ig * ig * ig * ig;
            let sb = 1.0f32 - ib * ib * ib * ib;

            r = r * (1.0f32 - gamma) + sr * gamma;
            g = g * (1.0f32 - gamma) + sg * gamma;
            b = b * (1.0f32 - gamma) + sb * gamma;

            r = (r * 0.96f32 + 0.03f32).clamp(0.0, 1.0);
            g = (g * 0.96f32 + 0.03f32).clamp(0.0, 1.0);
            b = (b * 0.96f32 + 0.03f32).clamp(0.0, 1.0);

            self.rgb_f32[idx] = [r, g, b];

            let base = idx * 4;
            self.rgba8[base] = (r * 255.0f32) as u8;
            self.rgba8[base + 1] = (g * 255.0f32) as u8;
            self.rgba8[base + 2] = (b * 255.0f32) as u8;
            self.rgba8[base + 3] = 255u8;
        }
    }

    /// Texel index `sky * 16 + block` with both coordinates clamped to `0..=15`.
    #[inline]
    pub const fn texel_index(block_light: u8, sky_light: u8) -> usize {
        let b = if block_light > 15 { 15 } else { block_light } as usize;
        let s = if sky_light > 15 { 15 } else { sky_light } as usize;
        s * LIGHTMAP_SIZE + b
    }

    /// Sample floating-point `[r, g, b]` (`0.0..=1.0`) at `(block_light, sky_light)` (`0..=15`).
    #[inline]
    pub fn sample_rgb(&self, block_light: u8, sky_light: u8) -> [f32; 3] {
        self.rgb_f32[Self::texel_index(block_light, sky_light)]
    }

    /// Sample quantized `[r, g, b, 255]` texel at `(block_light, sky_light)` (`0..=15`).
    #[inline]
    pub fn sample_rgba8(&self, block_light: u8, sky_light: u8) -> [u8; 4] {
        let base = Self::texel_index(block_light, sky_light) * 4;
        [
            self.rgba8[base],
            self.rgba8[base + 1],
            self.rgba8[base + 2],
            self.rgba8[base + 3],
        ]
    }

    /// Sample packed `0xAARRGGBB` word matching vanilla `EntityRenderer.lightmapColors[idx]`.
    #[inline]
    pub fn sample_argb_u32(&self, block_light: u8, sky_light: u8) -> u32 {
        let [r, g, b, a] = self.sample_rgba8(block_light, sky_light);
        (u32::from(a) << 24) | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
    }

    /// Contiguous 1024-byte `16x16` RGBA8 slice ready for `wgpu::Queue::write_texture`.
    #[inline]
    pub fn as_rgba8(&self) -> &[u8] {
        &self.rgba8
    }
}

// ============================================================================
// 2. GPU Framebuffer Screenshot Row-Unpadding Helper (`wgpu` 256-Byte Align)
// ============================================================================

/// Exact `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT` (`256` bytes).
pub const WGPU_COPY_BYTES_PER_ROW_ALIGNMENT: u32 = 256;

/// Compute the `wgpu` staging-buffer row stride in bytes for an RGBA8/BGRA8
/// texture of pixel width `width`, aligned up to [`WGPU_COPY_BYTES_PER_ROW_ALIGNMENT`] (`256`).
#[inline]
pub const fn padded_bytes_per_row(width: u32) -> u32 {
    let unpadded = width.saturating_mul(4);
    let align = WGPU_COPY_BYTES_PER_ROW_ALIGNMENT;
    let rem = unpadded % align;
    if rem == 0 {
        unpadded
    } else {
        unpadded.saturating_add(align - rem)
    }
}

/// Errors returned when validating or unpadding a `wgpu` framebuffer readback buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramebufferCaptureError {
    /// Width or height was zero or overflowed staging buffer byte counts.
    InvalidDimensions { width: u32, height: u32 },
    /// Mapped staging buffer slice was smaller than required for the given layout.
    BufferTooSmall { required: usize, actual: usize },
}

impl fmt::Display for FramebufferCaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions { width, height } => {
                write!(f, "invalid framebuffer capture dimensions: {width}x{height}")
            }
            Self::BufferTooSmall { required, actual } => {
                write!(
                    f,
                    "mapped framebuffer staging buffer too small: need at least {required} bytes, got {actual}"
                )
            }
        }
    }
}

impl std::error::Error for FramebufferCaptureError {}

/// Staging buffer layout for `wgpu::CommandEncoder::copy_texture_to_buffer`
/// readback of an `Rgba8*` or `Bgra8*` swapchain / render target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FramebufferCaptureLayout {
    pub width: u32,
    pub height: u32,
    pub unpadded_bytes_per_row: u32,
    pub padded_bytes_per_row: u32,
    /// Full staging buffer allocation size (`padded_bytes_per_row * height`) in bytes.
    pub buffer_size: u64,
}

impl FramebufferCaptureLayout {
    /// Compute the staging buffer layout for a `width x height` 4-byte-per-pixel render target.
    #[inline]
    pub const fn new(width: u32, height: u32) -> Self {
        let unpadded = width.saturating_mul(4);
        let padded = padded_bytes_per_row(width);
        let buffer_size = (padded as u64).saturating_mul(height as u64);
        Self {
            width,
            height,
            unpadded_bytes_per_row: unpadded,
            padded_bytes_per_row: padded,
            buffer_size,
        }
    }

    /// Compute the 256-byte-aligned row stride in bytes for `width` RGBA8/BGRA8 pixels.
    #[inline]
    pub const fn padded_bytes_per_row(width: u32) -> u32 {
        padded_bytes_per_row(width)
    }

    /// Tightly packed output size (`width * height * 4`) in bytes.
    #[inline]
    pub const fn unpadded_byte_len(&self) -> usize {
        (self.unpadded_bytes_per_row as usize).saturating_mul(self.height as usize)
    }

    /// Minimum staging-buffer slice length required to unpad all `height` rows.
    ///
    /// Accepts both full `padded_bytes_per_row * height` buffers and buffers
    /// where the final row is not trailed by alignment padding.
    #[inline]
    pub const fn min_padded_byte_len(&self) -> Option<usize> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let unpadded = match (self.width as usize).checked_mul(4) {
            Some(v) => v,
            None => return None,
        };
        let padded = self.padded_bytes_per_row as usize;
        if padded < unpadded {
            return None;
        }
        let prefix_rows = (self.height - 1) as usize;
        let prefix_bytes = match prefix_rows.checked_mul(padded) {
            Some(v) => v,
            None => return None,
        };
        prefix_bytes.checked_add(unpadded)
    }

    /// Unpad a mapped `wgpu` staging buffer using this layout into tightly packed
    /// `width * height * 4` RGBA8 bytes ready for `client_extras::save_screenshot_png`.
    #[inline]
    pub fn unpad_rows(
        &self,
        padded_bytes: &[u8],
        is_bgra: bool,
    ) -> Result<Vec<u8>, FramebufferCaptureError> {
        unpad_wgpu_rgba_rows(padded_bytes, self.width, self.height, is_bgra)
    }
}

/// Swizzle tightly packed `BGRA8` pixels into `RGBA8` in place (swapping `B <-> R`).
///
/// Used when reading back DX12/Vulkan `Bgra8UnormSrgb` / `Bgra8Unorm` swapchains
/// before passing pixels into `client_extras::save_screenshot_png`.
#[inline]
pub fn bgra_to_rgba_in_place(pixels: &mut [u8]) {
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
}

/// Force alpha channel to `255` (opaque) across an RGBA8 pixel buffer in place,
/// matching vanilla `ScreenShotHelper` (`0xFF000000 | rgb`) so screenshots never
/// inherit undefined swapchain alpha.
#[inline]
pub fn force_opaque_alpha_in_place(pixels: &mut [u8]) {
    for px in pixels.chunks_exact_mut(4) {
        px[3] = 255;
    }
}

/// Remove `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT` (`256`-byte) row padding from a
/// mapped GPU staging buffer, producing tightly packed `width * height * 4` RGBA8
/// pixels ready to feed directly into `client_extras::save_screenshot_png`.
///
/// Set `is_bgra = true` when the source texture format is `Bgra8Unorm` / `Bgra8UnormSrgb`
/// to swizzle `B <-> R` into standard `RGBA8`.
pub fn unpad_wgpu_rgba_rows(
    padded_bytes: &[u8],
    width: u32,
    height: u32,
    is_bgra: bool,
) -> Result<Vec<u8>, FramebufferCaptureError> {
    if width == 0 || height == 0 {
        return Err(FramebufferCaptureError::InvalidDimensions { width, height });
    }
    let unpadded_row = (width as usize)
        .checked_mul(4)
        .ok_or(FramebufferCaptureError::InvalidDimensions { width, height })?;
    let padded_row = padded_bytes_per_row(width) as usize;
    if padded_row < unpadded_row {
        return Err(FramebufferCaptureError::InvalidDimensions { width, height });
    }
    let out_len = unpadded_row
        .checked_mul(height as usize)
        .ok_or(FramebufferCaptureError::InvalidDimensions { width, height })?;
    let required = ((height - 1) as usize)
        .checked_mul(padded_row)
        .and_then(|prefix| prefix.checked_add(unpadded_row))
        .ok_or(FramebufferCaptureError::InvalidDimensions { width, height })?;

    if padded_bytes.len() < required {
        return Err(FramebufferCaptureError::BufferTooSmall {
            required,
            actual: padded_bytes.len(),
        });
    }

    let mut out = vec![0u8; out_len];
    for row in 0..(height as usize) {
        let src_start = row * padded_row;
        let dst_start = row * unpadded_row;
        out[dst_start..dst_start + unpadded_row]
            .copy_from_slice(&padded_bytes[src_start..src_start + unpadded_row]);
    }

    if is_bgra {
        bgra_to_rgba_in_place(&mut out);
    }

    Ok(out)
}

// ============================================================================
// 3. 1-to-1 Enchantment Glint WGSL Shader & Uniform (`RenderItem.renderEffect`)
// ============================================================================

/// Vanilla 1.8.9 enchantment glint texture path inside `1.8.9.jar`.
pub const ENCHANTED_ITEM_GLINT_TEXTURE_PATH: &str =
    "assets/minecraft/textures/misc/enchanted_item_glint.png";

/// Exact vanilla 1.8.9 `RenderItem.renderEffect` ARGB tint (`-8372020 == 0xFF8040CC`).
pub const GLINT_TINT_COLOR_HEX: u32 = 0xFF80_40CC;

/// Exact vanilla 1.8.9 `RenderItem.renderEffect` normalized RGBA purple tint (`#8040CC`).
pub const GLINT_TINT_COLOR: [f32; 4] = [128.0 / 255.0, 64.0 / 255.0, 204.0 / 255.0, 1.0];

/// Exact vanilla 1.8.9 `LayerArmorBase.renderGlint` normalized RGBA purple tint
/// (`0.76 * (0.5, 0.25, 0.8)`).
pub const ARMOR_GLINT_TINT_COLOR: [f32; 4] = [0.5 * 0.76, 0.25 * 0.76, 0.8 * 0.76, 1.0];

/// Vanilla `RenderItem.renderEffect` pass 0 scroll period (`3000 ms`).
pub const GLINT_PASS0_PERIOD_MS: u64 = 3000;
/// Vanilla `RenderItem.renderEffect` pass 1 scroll period (`4873 ms`).
pub const GLINT_PASS1_PERIOD_MS: u64 = 4873;
/// Vanilla `RenderItem.renderEffect` pass 0 Z-rotation (`-50.0°`).
pub const GLINT_PASS0_ANGLE_DEG: f32 = -50.0;
/// Vanilla `RenderItem.renderEffect` pass 1 Z-rotation (`+10.0°`).
pub const GLINT_PASS1_ANGLE_DEG: f32 = 10.0;
/// Vanilla `RenderItem.renderEffect` texture scale (`8.0`).
pub const GLINT_ITEM_UV_SCALE: f32 = 8.0;
/// Vanilla `LayerArmorBase.renderGlint` texture scale (`1.0 / 3.0`).
pub const GLINT_ARMOR_UV_SCALE: f32 = 1.0 / 3.0;

/// Rendering mode selector stored in [`GlintUniform::params`]`[3]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GlintPassMode {
    /// Combined dual-pass additive glint in one draw call (sum of pass 0 + pass 1).
    #[default]
    DualCombined,
    /// Pass 0 only (`3000 ms`, `-50°`).
    Pass0Only,
    /// Pass 1 only (`4873 ms`, `+10°`).
    Pass1Only,
}

impl GlintPassMode {
    #[inline]
    pub const fn as_f32(self) -> f32 {
        match self {
            Self::DualCombined => 0.0,
            Self::Pass0Only => 1.0,
            Self::Pass1Only => 2.0,
        }
    }
}

/// Compute the exact vanilla 1.8.9 `RenderItem.renderEffect` 4x4 column-major
/// `GL_TEXTURE` UV transformation matrix for pass `0` or `1` at `system_time_ms`.
///
/// Exact OpenGL matrix product (`S(8) * T(tx, 0, 0) * Rz(angle_deg)`):
/// - Pass `0`: `tx = +(system_time_ms % 3000) / 3000.0 / 8.0`, `angle = -50.0°`
/// - Pass `1`: `tx = -(system_time_ms % 4873) / 4873.0 / 8.0`, `angle = +10.0°`
///
/// Notice `8.0 * tx` equals `±(time % period) / period`, giving seamless `[0, 1]`
/// tiling over `enchanted_item_glint.png`.
pub fn compute_glint_uv_matrix(system_time_ms: u64, pass: u8) -> [[f32; 4]; 4] {
    let scale = GLINT_ITEM_UV_SCALE;
    let (tx, angle_deg) = if pass == 0 {
        let phase = (system_time_ms % GLINT_PASS0_PERIOD_MS) as f32 / (GLINT_PASS0_PERIOD_MS as f32);
        (phase / scale, GLINT_PASS0_ANGLE_DEG)
    } else {
        let phase = (system_time_ms % GLINT_PASS1_PERIOD_MS) as f32 / (GLINT_PASS1_PERIOD_MS as f32);
        (-phase / scale, GLINT_PASS1_ANGLE_DEG)
    };

    let (sin_a, cos_a) = angle_deg.to_radians().sin_cos();

    // Column-major M = S(scale) * T(tx, 0, 0) * Rz(angle)
    [
        [scale * cos_a, scale * sin_a, 0.0, 0.0],
        [-scale * sin_a, scale * cos_a, 0.0, 0.0],
        [0.0, 0.0, scale, 0.0],
        [scale * tx, 0.0, 0.0, 1.0],
    ]
}

/// Compute the exact vanilla 1.8.9 `LayerArmorBase.renderGlint` 4x4 column-major
/// `GL_TEXTURE` UV transformation matrix for pass `0` or `1` at `entity_age_ticks`
/// (`entity.ticksExisted + partialTicks`).
///
/// Exact OpenGL matrix product (`S(1/3) * Rz(30° - pass * 60°) * T(0, ty, 0)`):
/// - `ty = entity_age_ticks * (0.001 + pass * 0.003) * 20.0`
pub fn compute_armor_glint_uv_matrix(entity_age_ticks: f32, pass: u8) -> [[f32; 4]; 4] {
    let scale = GLINT_ARMOR_UV_SCALE;
    let p = if pass == 0 { 0.0f32 } else { 1.0f32 };
    let angle_deg = 30.0f32 - p * 60.0f32;
    let ty = entity_age_ticks * (0.001f32 + p * 0.003f32) * 20.0f32;
    let (sin_a, cos_a) = angle_deg.to_radians().sin_cos();

    // Column-major M = S(scale) * Rz(angle) * T(0, ty, 0)
    [
        [scale * cos_a, scale * sin_a, 0.0, 0.0],
        [-scale * sin_a, scale * cos_a, 0.0, 0.0],
        [0.0, 0.0, scale, 0.0],
        [-scale * ty * sin_a, scale * ty * cos_a, 0.0, 1.0],
    ]
}

/// Apply a column-major 4x4 glint UV matrix to a 2D mesh UV `(u, v)` (`(M * [u, v, 0, 1]).xy`).
#[cfg(test)]
#[inline]
pub(crate) fn transform_glint_uv(matrix: &[[f32; 4]; 4], uv: [f32; 2]) -> [f32; 2] {
    let u = matrix[0][0] * uv[0] + matrix[1][0] * uv[1] + matrix[3][0];
    let v = matrix[0][1] * uv[0] + matrix[1][1] * uv[1] + matrix[3][1];
    [u, v]
}

/// GPU uniform buffer payload for [`GLINT_SHADER_WGSL`] (`@group(2) @binding(0)`).
///
/// Exact 160-byte `std140`/WGSL-aligned layout with zero implicit padding:
/// - `uv_matrix_0` (`mat4x4<f32>`, 64 bytes): Pass 0 scrolling UV matrix
/// - `uv_matrix_1` (`mat4x4<f32>`, 64 bytes): Pass 1 scrolling UV matrix
/// - `tint_color` (`vec4<f32>`, 16 bytes): Enchantment purple tint (`#8040CC`)
/// - `params` (`vec4<f32>`, 16 bytes): `[intensity, depth_bias_ndc, fog_enabled, pass_mode]`
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlintUniform {
    pub uv_matrix_0: [[f32; 4]; 4],
    pub uv_matrix_1: [[f32; 4]; 4],
    pub tint_color: [f32; 4],
    pub params: [f32; 4],
}

/// Shared between held items, world drops, armor and the 2D inventory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlintStyle {
    pub rgba: [f32; 4],
    pub speed: f32,
}

impl GlintStyle {
    pub(crate) fn apply(self, uniform: &mut GlintUniform) {
        uniform.tint_color = self.rgba;
        uniform.params[0] = self.rgba[3];
    }

    /// The UI squares the tint before blending. Bake intensity into RGB so the
    /// override fits exactly in one spare f32 as a 24-bit integer. Zero means vanilla.
    pub(crate) fn ui_tint(self) -> f32 {
        let scale = self.rgba[3].sqrt() * 255.;
        let [r, g, b, _] = self.rgba.map(|v| (v * scale).round() as u32);
        ((r << 16 | g << 8 | b) + 1) as f32
    }
}

impl Default for GlintUniform {
    fn default() -> Self {
        Self::for_item(0)
    }
}

impl GlintUniform {
    /// Byte size of the GPU uniform (`160` bytes).
    pub const BYTE_SIZE: usize = 160;

    /// Build a dual-pass vanilla 1.8.9 item enchantment glint uniform (`#8040CC`)
    /// for first-person / GUI items (no world fog).
    pub fn for_item(system_time_ms: u64) -> Self {
        Self {
            uv_matrix_0: compute_glint_uv_matrix(system_time_ms, 0),
            uv_matrix_1: compute_glint_uv_matrix(system_time_ms, 1),
            tint_color: GLINT_TINT_COLOR,
            params: [1.0, 0.0, 0.0, GlintPassMode::DualCombined.as_f32()],
        }
    }

    /// Build a dual-pass vanilla 1.8.9 item enchantment glint uniform with world
    /// distance fog attenuation enabled (for dropped / third-person held items).
    pub fn for_world_item(system_time_ms: u64) -> Self {
        let mut u = Self::for_item(system_time_ms);
        u.params[2] = 1.0;
        u
    }

    /// Build a dual-pass vanilla 1.8.9 enchanted armor glint uniform (`LayerArmorBase.renderGlint`).
    pub fn for_armor(entity_age_ticks: f32) -> Self {
        Self {
            uv_matrix_0: compute_armor_glint_uv_matrix(entity_age_ticks, 0),
            uv_matrix_1: compute_armor_glint_uv_matrix(entity_age_ticks, 1),
            tint_color: ARMOR_GLINT_TINT_COLOR,
            params: [1.0, 0.0, 1.0, GlintPassMode::DualCombined.as_f32()],
        }
    }

    /// Override clip-space depth bias (`depth_bias_ndc`, e.g. `-1.0e-4` when using
    /// `CompareFunction::LessEqual` instead of exact `CompareFunction::Equal`).
    #[inline]
    pub const fn with_depth_bias(mut self, depth_bias_ndc: f32) -> Self {
        self.params[1] = depth_bias_ndc;
        self
    }

    /// Override pass mode (`DualCombined`, `Pass0Only`, or `Pass1Only`).
    #[inline]
    pub const fn with_pass_mode(mut self, mode: GlintPassMode) -> Self {
        self.params[3] = mode.as_f32();
        self
    }

    /// Serialize this uniform to 160 little-endian bytes ready for `wgpu::Queue::write_buffer`
    /// with zero `unsafe`.
    pub fn to_bytes(&self) -> [u8; Self::BYTE_SIZE] {
        let mut out = [0u8; Self::BYTE_SIZE];
        let mut offset = 0usize;
        for col in &self.uv_matrix_0 {
            for &v in col {
                out[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
                offset += 4;
            }
        }
        for col in &self.uv_matrix_1 {
            for &v in col {
                out[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
                offset += 4;
            }
        }
        for &v in &self.tint_color {
            out[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
            offset += 4;
        }
        for &v in &self.params {
            out[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
            offset += 4;
        }
        out
    }
}

/// 1-to-1 Minecraft 1.8.9 Enchantment Glint WGSL shader for `EntityVertex` meshes.
///
/// Pipeline state parity with `RenderItem.renderEffect` & `LayerArmorBase.renderGlint`:
/// - Vertex layout: `EntityVertex` (`@location(0) pos: vec3<f32>`, `@location(1) uv: vec2<f32>`,
///   `@location(2) normal: vec3<f32>`, `@location(3) color: vec4<f32>`).
/// - Bind groups:
///   - `@group(0) @binding(0)`: shared `CameraUniform` (identical to `entity.wgsl`)
///   - `@group(1) @binding(0..1)`: `enchanted_item_glint.png` texture + `AddressMode::Repeat` sampler
///   - `@group(2) @binding(0)`: [`GlintUniform`] (160 bytes)
/// - Depth stencil: `depth_write_enabled: false`, `depth_compare: CompareFunction::Equal`
///   (or `LessEqual` with `DepthBiasState` / `glint.params.y` polygon-offset parity).
/// - Blend state: additive (`src_factor: BlendFactor::One`, `dst_factor: BlendFactor::One`,
///   `operation: BlendOperation::Add`) — the fragment shader pre-applies vanilla's
///   `GL_SRC_COLOR` self-multiplication (`s * s`) per pass so both single-draw dual-pass
///   and two-draw single-pass modes match OpenGL `glBlendFunc(GL_SRC_COLOR, GL_ONE)` exactly.
pub const GLINT_SHADER_WGSL: &str = r#"struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    fog_params: vec4<f32>, // x = fog_start, y = fog_end
    fog_color: vec4<f32>,  // rgb = dynamic 1.8.9 sky/horizon fog color
    grade_r: vec4<f32>,
    grade_g: vec4<f32>,
    grade_b: vec4<f32>,
    render_params: vec4<f32>,
    world_params: vec4<f32>,
};

struct GlintUniform {
    uv_matrix_0: mat4x4<f32>,
    uv_matrix_1: mat4x4<f32>,
    tint_color: vec4<f32>, // #8040CC (0.50196, 0.25098, 0.8, 1.0)
    params: vec4<f32>,     // x = intensity, y = depth_bias_ndc, z = fog_enabled, w = pass_mode
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var glint_tex: texture_2d<f32>;

@group(1) @binding(1)
var glint_sampler: sampler;

@group(2) @binding(0)
var<uniform> glint: GlintUniform;

struct EntityVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) color: vec4<f32>,
};

struct GlintVertexOut {
    @invariant @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv0: vec2<f32>,
    @location(1) uv1: vec2<f32>,
    @location(2) alpha: f32,
    @location(3) dist: f32,
};

@vertex
fn vs_main(in: EntityVertexIn) -> GlintVertexOut {
    var out: GlintVertexOut;
    let base_clip = camera.view_proj * vec4<f32>(in.pos, 1.0);
    var clip = base_clip;
    // Optional clip-space polygon-offset parity when CompareFunction::LessEqual is used;
    // keep params.y == 0.0 for exact CompareFunction::Equal depth matching.
    if (glint.params.y != 0.0) {
        clip.z = base_clip.z + glint.params.y * base_clip.w;
    }
    out.clip_pos = clip;

    let base_uv = vec4<f32>(in.uv, 0.0, 1.0);
    out.uv0 = (glint.uv_matrix_0 * base_uv).xy;
    out.uv1 = (glint.uv_matrix_1 * base_uv).xy;
    out.alpha = in.color.a;
    out.dist = length(in.pos - camera.camera_pos.xyz);
    return out;
}

@fragment
fn fs_main(in: GlintVertexOut) -> @location(0) vec4<f32> {
    // Sample both scrolling glint layers in uniform control flow before discard.
    let s0 = textureSample(glint_tex, glint_sampler, in.uv0).rgb * glint.tint_color.rgb;
    let s1 = textureSample(glint_tex, glint_sampler, in.uv1).rgb * glint.tint_color.rgb;

    if (in.alpha < 0.01) {
        discard;
    }

    let mode = glint.params.w;
    let w0 = select(0.0, 1.0, mode < 1.5);
    let w1 = select(0.0, 1.0, mode < 0.5 || mode >= 1.5);

    // Exact 1-to-1 parity with vanilla GL_SRC_COLOR + GL_ONE dual-pass additive blend:
    // Pass 0 adds (s0 * s0), Pass 1 adds (s1 * s1).
    var glow = (s0 * s0 * w0 + s1 * s1 * w1) * glint.params.x * in.alpha;

    // Under additive blending, distance fog attenuates glow toward black (0.0).
    if (glint.params.z > 0.5) {
        let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
        let fog_factor = clamp((in.dist - camera.fog_params.x) / fog_span, 0.0, 1.0);
        glow = glow * (1.0 - fog_factor);
    }

    if (camera.render_params.z > 0.0) {
        glow = max(
            vec3<f32>(dot(glow, camera.grade_r.xyz), dot(glow, camera.grade_g.xyz), dot(glow, camera.grade_b.xyz)),
            vec3<f32>(0.0),
        );
    }

    return vec4<f32>(glow, 1.0);
}
"#;

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    // ------------------------------------------------------------------------
    // 1. Dynamic Lightmap Tests
    // ------------------------------------------------------------------------

    #[test]
    fn light_brightness_table_matches_vanilla_overworld_and_nether() {
        let ow = LightmapDimension::Overworld.light_brightness_table();
        let nether = LightmapDimension::Nether.light_brightness_table();
        let end = LightmapDimension::End.light_brightness_table();

        assert_eq!(ow, end);
        assert!(approx_eq(ow[0], 0.0, 1e-6));
        assert!(approx_eq(ow[15], 1.0, 1e-6));
        assert!(approx_eq(ow[14], 14.0 / 18.0, 1e-6));

        assert!(approx_eq(nether[0], 0.1, 1e-6));
        assert!(approx_eq(nether[15], 1.0, 1e-6));
        assert!(approx_eq(nether[14], (14.0 / 18.0) * 0.9 + 0.1, 1e-6));

        // Strictly monotonic across 0..=15.
        for i in 0..15 {
            assert!(ow[i] < ow[i + 1], "overworld table not monotonic at {i}");
            assert!(
                nether[i] < nether[i + 1],
                "nether table not monotonic at {i}"
            );
            assert!(
                nether[i] > ow[i],
                "nether should be brighter than overworld at level {i}"
            );
        }
    }

    #[test]
    fn sun_brightness_noon_vs_midnight_and_rain() {
        let noon = compute_sun_brightness(6000, 0.0, 0.0, 0.0);
        let midnight = compute_sun_brightness(18000, 0.0, 0.0, 0.0);
        let rainy_noon = compute_sun_brightness(6000, 0.0, 1.0, 0.0);
        let storm_noon = compute_sun_brightness(6000, 0.0, 1.0, 1.0);

        assert!(approx_eq(noon, 1.0, 1e-5), "noon={noon}");
        assert!(approx_eq(midnight, 0.2, 1e-5), "midnight={midnight}");
        // Rain reduces solar term by 5/16 -> (11/16) * 0.8 + 0.2 = 0.75
        assert!(approx_eq(rainy_noon, 0.75, 1e-5), "rainy_noon={rainy_noon}");
        // Full storm -> (11/16)^2 * 0.8 + 0.2 = 0.578125
        assert!(approx_eq(storm_noon, 0.578125, 1e-5), "storm_noon={storm_noon}");
    }

    #[test]
    fn overworld_noon_vs_midnight_vs_lightning_flash() {
        let noon_lm = LightmapTexture189::generate(&LightmapParams::overworld_noon(0.0));
        let midnight_lm = LightmapTexture189::generate(&LightmapParams::overworld_midnight(0.0));

        assert_eq!(noon_lm.as_rgba8().len(), 1024);

        // Noon full sky (block=0, sky=15): bright neutral white ~0.9804 (250/255).
        let noon_sky = noon_lm.sample_rgb(0, 15);
        assert!(approx_eq(noon_sky[0], 0.9804, 1e-4));
        assert!(approx_eq(noon_sky[1], 0.9804, 1e-4));
        assert!(approx_eq(noon_sky[2], 0.9804, 1e-4));
        assert_eq!(noon_lm.sample_rgba8(0, 15), [250, 250, 250, 255]);

        // Cave (block=0, sky=0): dark ~0.0588.
        let cave = noon_lm.sample_rgb(0, 0);
        assert!(approx_eq(cave[0], 0.0588, 1e-4));
        assert!(cave[0] < 0.08);

        // Midnight full sky (block=0, sky=15): much dimmer than noon AND distinctly blue-tinted (B > R == G).
        let night_sky = midnight_lm.sample_rgb(0, 15);
        assert!(night_sky[0] < 0.25 && night_sky[2] < 0.35);
        assert!(approx_eq(night_sky[0], night_sky[1], 1e-6));
        assert!(
            night_sky[2] > night_sky[0] + 0.08,
            "midnight moonlight should be blue-shifted: {night_sky:?}"
        );

        // Lightning flash at midnight overrides sky light to full table[sky] (dramatically brighter blue-white).
        let mut lightning_params = LightmapParams::overworld_midnight(0.0);
        lightning_params.lightning_flash = true;
        let lightning_lm = LightmapTexture189::generate(&lightning_params);
        let flash_sky = lightning_lm.sample_rgb(0, 15);
        assert!(flash_sky[2] > 0.95, "lightning blue should peak near 1.0: {flash_sky:?}");
        assert!(flash_sky[0] > night_sky[0] * 2.5);
    }

    #[test]
    fn torch_glow_is_warm_orange_and_flickers() {
        let lm = LightmapTexture189::generate(&LightmapParams::overworld_midnight(0.0));
        // Mid-range torchlight (block=10, sky=0) must be warm orange: R > G > B.
        let torch = lm.sample_rgb(10, 0);
        assert!(
            torch[0] > torch[1] && torch[1] > torch[2],
            "expected warm orange torchlight R > G > B, got {torch:?}"
        );

        // Exact TorchFlickerState 20 TPS random walk check.
        let mut flicker = TorchFlickerState::new(42);
        let step1 = flicker.step_with_randoms(0.9, 0.1, 0.8, 0.5);
        // dx = (0 + (0.9 - 0.1) * 0.8 * 0.5) * 0.9 = 0.32 * 0.9 = 0.288
        assert!(approx_eq(step1, 0.288, 1e-6), "step1={step1}");
        assert!(approx_eq(flicker.value(), 0.288, 1e-6));

        // Positive torch flicker raises block light brightness.
        let mut flickered_params = LightmapParams::overworld_midnight(0.0);
        flickered_params.torch_flicker = 1.0;
        let flickered_lm = LightmapTexture189::generate(&flickered_params);
        let brighter_torch = flickered_lm.sample_rgb(8, 0);
        let base_torch = lm.sample_rgb(8, 0);
        assert!(brighter_torch[0] > base_torch[0]);

        // Running many 20 TPS ticks stays finite and bounded.
        for _ in 0..200 {
            let v = flicker.tick();
            assert!(v.is_finite() && v.abs() < 10.0);
        }
    }

    #[test]
    fn nether_warm_red_orange_and_end_cool_cyan_green_tints() {
        let nether_lm = LightmapTexture189::generate(&LightmapParams::nether(0.0));
        let n0 = nether_lm.sample_rgb(0, 0);
        // Nether even at (0, 0) is visibly lit and warm red-orange (R > G > B).
        assert!(n0[0] > 0.15, "nether ambient red too dark: {n0:?}");
        assert!(
            n0[0] > n0[1] && n0[1] > n0[2],
            "expected Nether warm red-orange R > G > B, got {n0:?}"
        );

        // Dimension ID lookup matches Nether even if sun_brightness was left at 1.0.
        let mut nether_default_sun = LightmapParams::overworld_noon(0.0);
        nether_default_sun.dimension = LightmapDimension::from_dimension_id(-1);
        let nether_lm2 = LightmapTexture189::generate(&nether_default_sun);
        assert_eq!(nether_lm.as_rgba8(), nether_lm2.as_rgba8());

        // The End at (0, 0) has cool cyan-green ambient (0.22, 0.28, 0.25 -> G > B > R).
        let end_lm = LightmapTexture189::generate(&LightmapParams::end(0.0));
        let e0 = end_lm.sample_rgb(0, 0);
        assert!(
            e0[1] > e0[2] && e0[2] > e0[0],
            "expected End cool cyan-green G > B > R, got {e0:?}"
        );
        // In the End, sky light does NOT change texel color (only block light does).
        assert_eq!(end_lm.sample_rgba8(0, 0), end_lm.sample_rgba8(0, 15));
        assert!(end_lm.sample_rgb(12, 0)[0] > e0[0]);
    }

    #[test]
    fn night_vision_gamma_scurve_and_boss_darken_sky() {
        // Night vision duration formula: >200 = 1.0, <=200 pulses in [0.4, 1.0].
        assert_eq!(night_vision_brightness(0, 0.0), 0.0);
        assert_eq!(night_vision_brightness(201, 0.5), 1.0);
        let nv_200 = night_vision_brightness(200, 0.0);
        assert!(approx_eq(nv_200, 0.7, 1e-4), "nv_200={nv_200}");
        // At duration = 102.5, (102.5 * 0.2 * PI) = 20.5 * PI -> sin = +1 -> 1.0.
        let nv_peak = night_vision_brightness(103, 0.5);
        assert!(approx_eq(nv_peak, 1.0, 1e-4), "nv_peak={nv_peak}");
        // At duration = 107.5, (107.5 * 0.2 * PI) = 21.5 * PI -> sin = -1 -> 0.4.
        let nv_trough = night_vision_brightness(108, 0.5);
        assert!(approx_eq(nv_trough, 0.4, 1e-4), "nv_trough={nv_trough}");

        // Night vision illuminates a pitch-black cave (0, 0) to near full white!
        let nv_params = LightmapParams::overworld_midnight(0.0).with_night_vision(400, 0.0);
        let nv_lm = LightmapTexture189::generate(&nv_params);
        let nv_cave = nv_lm.sample_rgb(0, 0);
        assert!(nv_cave[0] > 0.95 && nv_cave[1] > 0.95 && nv_cave[2] > 0.95);

        // Gamma S-curve: Moody (0.0) < Default (0.5) < Bright (1.0) at mid-dark light level.
        let moody = LightmapTexture189::generate(&LightmapParams::overworld_noon(0.0));
        let default = LightmapTexture189::generate(&LightmapParams::overworld_noon(0.5));
        let bright = LightmapTexture189::generate(&LightmapParams::overworld_noon(1.0));
        let c_moody = moody.sample_rgb(0, 6)[0];
        let c_default = default.sample_rgb(0, 6)[0];
        let c_bright = bright.sample_rgb(0, 6)[0];
        assert!(
            c_moody < c_default && c_default < c_bright,
            "gamma S-curve failed: moody={c_moody}, default={c_default}, bright={c_bright}"
        );

        // Boss sky darkening dims sky and tilts slightly reddish (0.7 R vs 0.6 G/B).
        let mut boss_params = LightmapParams::overworld_noon(0.0);
        boss_params.boss_darken_sky = 1.0;
        let boss_lm = LightmapTexture189::generate(&boss_params);
        let normal_sky = moody.sample_rgb(0, 15);
        let boss_sky = boss_lm.sample_rgb(0, 15);
        assert!(boss_sky[0] < normal_sky[0]);
        assert!(
            boss_sky[0] > boss_sky[1] && approx_eq(boss_sky[1], boss_sky[2], 1e-6),
            "boss darkening should preserve 0.7R / 0.6G / 0.6B ratio: {boss_sky:?}"
        );

        // ARGB packing check matches alpha=255 + RGB.
        let argb = moody.sample_argb_u32(0, 15);
        assert_eq!(argb, 0xFFFA_FAFA);
    }

    // ------------------------------------------------------------------------
    // 2. Framebuffer Capture Row-Unpadding & BGRA -> RGBA Tests
    // ------------------------------------------------------------------------

    #[test]
    fn wgpu_padded_bytes_per_row_alignment_256() {
        assert_eq!(padded_bytes_per_row(0), 0);
        assert_eq!(padded_bytes_per_row(1), 256);
        assert_eq!(padded_bytes_per_row(64), 256);
        assert_eq!(padded_bytes_per_row(65), 512);
        // Classic 1.8.9 default 854x480 window: 854 * 4 = 3416 -> rounds up to 3584 (14 * 256).
        assert_eq!(FramebufferCaptureLayout::padded_bytes_per_row(854), 3584);
        assert_eq!(padded_bytes_per_row(1920), 7680);

        let layout = FramebufferCaptureLayout::new(854, 480);
        assert_eq!(layout.unpadded_bytes_per_row, 3416);
        assert_eq!(layout.padded_bytes_per_row, 3584);
        assert_eq!(layout.buffer_size, 3584 * 480);
        assert_eq!(layout.unpadded_byte_len(), 854 * 480 * 4);
    }

    #[test]
    fn unpad_wgpu_rgba_rows_and_bgra_swizzle() {
        // 3x2 image -> unpadded_row = 12 bytes, padded_row = 256 bytes.
        let width = 3u32;
        let height = 2u32;
        let layout = FramebufferCaptureLayout::new(width, height);
        assert_eq!(layout.padded_bytes_per_row, 256);

        // Fill padding bytes with 0xEE sentinel so any misalignment is caught immediately.
        let mut staging = vec![0xEEu8; layout.buffer_size as usize];

        // Row 0 (BGRA): px0=(B=10,G=20,R=30,A=255), px1=(B=40,G=50,R=60,A=200), px2=(B=70,G=80,R=90,A=128)
        let row0_bgra: [u8; 12] = [10, 20, 30, 255, 40, 50, 60, 200, 70, 80, 90, 128];
        // Row 1 (BGRA): px0=(B=1,G=2,R=3,A=4), px1=(B=5,G=6,R=7,A=8), px2=(B=9,G=10,R=11,A=12)
        let row1_bgra: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        staging[0..12].copy_from_slice(&row0_bgra);
        staging[256..268].copy_from_slice(&row1_bgra);

        // Without BGRA swizzle (keeps byte order intact, removes 256-byte row padding).
        let raw = layout.unpad_rows(&staging, false).unwrap();
        assert_eq!(raw.len(), 24);
        assert_eq!(&raw[0..12], &row0_bgra);
        assert_eq!(&raw[12..24], &row1_bgra);

        // With BGRA -> RGBA swizzle (for DX12/Vulkan Bgra8UnormSrgb swapchains).
        let mut rgba = unpad_wgpu_rgba_rows(&staging, width, height, true).unwrap();
        assert_eq!(
            rgba,
            vec![
                30, 20, 10, 255, 60, 50, 40, 200, 90, 80, 70, 128, // Row 0 RGBA
                3, 2, 1, 4, 7, 6, 5, 8, 11, 10, 9, 12, // Row 1 RGBA
            ]
        );

        force_opaque_alpha_in_place(&mut rgba);
        assert!(rgba.chunks_exact(4).all(|px| px[3] == 255));

        // Standalone in-place BGRA <-> RGBA round-trip.
        let mut roundtrip = rgba.clone();
        bgra_to_rgba_in_place(&mut roundtrip);
        bgra_to_rgba_in_place(&mut roundtrip);
        assert_eq!(roundtrip, rgba);
    }

    #[test]
    fn unpad_wgpu_rejects_invalid_dims_and_short_buffers() {
        assert_eq!(
            unpad_wgpu_rgba_rows(&[], 0, 10, false),
            Err(FramebufferCaptureError::InvalidDimensions {
                width: 0,
                height: 10
            })
        );
        assert_eq!(
            unpad_wgpu_rgba_rows(&[0u8; 256], 3, 2, false),
            Err(FramebufferCaptureError::BufferTooSmall {
                required: 268,
                actual: 256
            })
        );
    }

    // ------------------------------------------------------------------------
    // 3. Enchantment Glint Matrix, Uniform & WGSL Shader Tests
    // ------------------------------------------------------------------------

    #[test]
    fn glint_uv_matrix_matches_vanilla_render_item_passes() {
        // At t = 0, translation is 0; matrix is pure S(8) * Rz(angle).
        let m0_t0 = compute_glint_uv_matrix(0, 0);
        let (s0, c0) = (-50.0f32).to_radians().sin_cos();
        assert!(approx_eq(m0_t0[0][0], 8.0 * c0, 1e-5));
        assert!(approx_eq(m0_t0[0][1], 8.0 * s0, 1e-5));
        assert!(approx_eq(m0_t0[1][0], -8.0 * s0, 1e-5));
        assert!(approx_eq(m0_t0[1][1], 8.0 * c0, 1e-5));
        assert!(approx_eq(m0_t0[3][0], 0.0, 1e-6));

        // Pass 0 wraps cleanly every 3000 ms, and at t = 1500 ms U-offset is exactly +0.5!
        let m0_half = compute_glint_uv_matrix(1500, 0);
        let uv_origin_half = transform_glint_uv(&m0_half, [0.0, 0.0]);
        assert!(approx_eq(uv_origin_half[0], 0.5, 1e-6));
        assert!(approx_eq(uv_origin_half[1], 0.0, 1e-6));
        assert_eq!(compute_glint_uv_matrix(3000, 0), m0_t0);

        // Pass 1 scrolls in the opposite direction (-U) with period 4873 ms and angle +10°.
        let m1_t0 = compute_glint_uv_matrix(0, 1);
        let (s1, c1) = (10.0f32).to_radians().sin_cos();
        assert!(approx_eq(m1_t0[0][0], 8.0 * c1, 1e-5));
        assert!(approx_eq(m1_t0[0][1], 8.0 * s1, 1e-5));
        let m1_mid = compute_glint_uv_matrix(2436, 1);
        let uv1 = transform_glint_uv(&m1_mid, [0.0, 0.0]);
        assert!(approx_eq(uv1[0], -(2436.0 / 4873.0), 1e-6));
        assert_eq!(compute_glint_uv_matrix(4873, 1), m1_t0);

        // Armor glint uses scale 1/3 and opposite ±30° rotations.
        let armor0 = compute_armor_glint_uv_matrix(10.0, 0);
        let armor1 = compute_armor_glint_uv_matrix(10.0, 1);
        assert!(approx_eq(armor0[2][2], 1.0 / 3.0, 1e-6));
        assert!(approx_eq(armor1[2][2], 1.0 / 3.0, 1e-6));
        assert!(armor0[0][1] > 0.0); // +30° -> sin > 0
        assert!(armor1[0][1] < 0.0); // -30° -> sin < 0
    }

    #[test]
    fn glint_uniform_layout_purple_tint_and_wgsl_shader_sanity() {
        assert_eq!(std::mem::size_of::<GlintUniform>(), GlintUniform::BYTE_SIZE);
        assert_eq!(GlintUniform::BYTE_SIZE, 160);

        // Verify exact #8040CC tint (Java -8372020 == 0xFF8040CC).
        assert_eq!((-8_372_020i32) as u32, GLINT_TINT_COLOR_HEX);
        let uniform = GlintUniform::for_item(1234)
            .with_depth_bias(-1.0e-4)
            .with_pass_mode(GlintPassMode::DualCombined);
        assert_eq!(uniform.tint_color, GLINT_TINT_COLOR);
        assert!(approx_eq(uniform.tint_color[0], 128.0 / 255.0, 1e-6));
        assert!(approx_eq(uniform.tint_color[1], 64.0 / 255.0, 1e-6));
        assert!(approx_eq(uniform.tint_color[2], 204.0 / 255.0, 1e-6));
        assert_eq!(uniform.params, [1.0, -1.0e-4, 0.0, 0.0]);

        let bytes = uniform.to_bytes();
        assert_eq!(bytes.len(), 160);
        // Verify tint_color starts at byte offset 128.
        let r = f32::from_le_bytes(bytes[128..132].try_into().unwrap());
        let g = f32::from_le_bytes(bytes[132..136].try_into().unwrap());
        let b = f32::from_le_bytes(bytes[136..140].try_into().unwrap());
        assert!(approx_eq(r, 128.0 / 255.0, 1e-6));
        assert!(approx_eq(g, 64.0 / 255.0, 1e-6));
        assert!(approx_eq(b, 204.0 / 255.0, 1e-6));

        // Verify WGSL shader exposes expected entry points, EntityVertex locations, and bindings.
        assert!(GLINT_SHADER_WGSL.contains("@vertex"));
        assert!(GLINT_SHADER_WGSL.contains("fn vs_main("));
        assert!(GLINT_SHADER_WGSL.contains("@fragment"));
        assert!(GLINT_SHADER_WGSL.contains("fn fs_main("));
        assert!(GLINT_SHADER_WGSL.contains("@group(0) @binding(0)"));
        assert!(GLINT_SHADER_WGSL.contains("@group(1) @binding(0)"));
        assert!(GLINT_SHADER_WGSL.contains("@group(1) @binding(1)"));
        assert!(GLINT_SHADER_WGSL.contains("@group(2) @binding(0)"));
        assert!(GLINT_SHADER_WGSL.contains("@location(0) pos: vec3<f32>"));
        assert!(GLINT_SHADER_WGSL.contains("@location(1) uv: vec2<f32>"));
        assert!(GLINT_SHADER_WGSL.contains("@location(2) normal: vec3<f32>"));
        assert!(GLINT_SHADER_WGSL.contains("@location(3) color: vec4<f32>"));
    }
}
