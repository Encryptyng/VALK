//! Vanilla Minecraft 1.8.9 Overworld sky, fog, celestial angle, and day/night lighting math.
//!
//! Directly implements the decompiled 1.8.9 formulas from:
//! - `WorldProvider.calculateCelestialAngle`
//! - `WorldProvider.calcSunriseSunsetColors`
//! - `WorldProvider.getFogColor`
//! - `World.getSkyColor` & `BiomeGenBase.getSkyColorByTemp`
//! - `World.getSunBrightness`
//! - `World.getStarBrightness`
//! - `EntityRenderer.updateFogColor` (sunrise/sunset horizon blend & rain darkening)
//! - `RenderGlobal.renderSky` (sun orbital direction & rain star attenuation)

use std::f32::consts::{PI, TAU};

/// Number of game ticks in one full Minecraft day (20 minutes at 20 TPS).
pub const TICKS_PER_DAY: i64 = 24_000;

/// Exact 1.8.9 `WorldProvider.moonPhaseFactors` brightness/slime-spawn multipliers per moon phase (`0..8`).
pub const MOON_PHASE_FACTORS: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];

/// Default Overworld Plains biome temperature (`BiomeGenPlains`: `0.8F`, `#78A7FF` zenith sky).
const DEFAULT_BIOME_TEMP: f32 = 0.8;

/// Computed Overworld sky, fog, sun, and star parameters for a given time of day and weather.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyColors {
    /// Zenith/dome sky color in linear-ish sRGB `[0.0, 1.0]` (`World.getSkyColor`).
    pub sky_rgb: [f32; 3],
    /// Horizon/atmosphere fog color in `[0.0, 1.0]` (`WorldProvider.getFogColor` +
    /// sunrise/sunset horizon glow and rain attenuation).
    pub fog_rgb: [f32; 3],
    /// Overworld skylight/sun brightness multiplier in `[0.2, 1.0]` (`World.getSunBrightness`).
    pub sun_brightness: f32,
    /// Normalized celestial orbital angle in `[0.0, 1.0)` (`0.0` = noon, `0.5` = midnight).
    pub celestial_angle: f32,
    /// Starfield alpha/brightness in `[0.0, 0.5]` (`World.getStarBrightness * (1 - rain)`).
    pub star_brightness: f32,
    /// Unit vector pointing toward the sun (`+X` East sunrise, `+Y` noon, `-X` West sunset, `-Y` midnight).
    pub sun_dir: [f32; 3],
}

/// Exact 1.8.9 `WorldProvider.calculateCelestialAngle(worldTime, partialTicks)`.
///
/// Key reference points (at `partial_ticks = 0.0`):
/// - `6000` (noon): `0.0`
/// - `12000` (sunset start): `~0.2155`
/// - `18000` (midnight): `0.5`
/// - `0` (sunrise): `~0.7845`
pub fn calculate_celestial_angle(time_of_day: i64, partial_ticks: f32) -> f32 {
    let i = time_of_day.rem_euclid(TICKS_PER_DAY) as f32;
    let mut f = (i + partial_ticks) / 24_000.0 - 0.25;
    if f < 0.0 {
        f += 1.0;
    }
    if f > 1.0 {
        f -= 1.0;
    }
    let f1 = 1.0 - (((f as f64 * std::f64::consts::PI).cos() + 1.0) * 0.5) as f32;
    f + (f1 - f) / 3.0
}

/// Exact 1.8.9 `WorldProvider.calcSunriseSunsetColors(celestialAngle)`.
///
/// Returns `Some([r, g, b, alpha])` during sunrise and sunset when
/// `cos(celestial_angle * 2π) ∈ [-0.4, 0.4]`, and `None` during full day or deep night.
pub fn calc_sunrise_sunset_colors(celestial_angle: f32) -> Option<[f32; 4]> {
    let span = 0.4_f32;
    let cos_angle = (celestial_angle * TAU).cos();
    if (-span..=span).contains(&cos_angle) {
        let t = cos_angle / span * 0.5 + 0.5;
        let alpha_base = 1.0 - (1.0 - (t * PI).sin()) * 0.99;
        let alpha = alpha_base * alpha_base;
        let r = t * 0.3 + 0.7;
        let g = t * t * 0.7 + 0.2;
        let b = 0.2;
        Some([r, g, b, alpha])
    } else {
        None
    }
}

/// Exact 1.8.9 `WorldProvider.getMoonPhase(worldTime)` (`0..8`).
///
/// Matches `(int)(worldTime / 24000L % 8L + 8L) % 8`.
#[cfg(test)]
#[inline]
const fn get_moon_phase(world_time: i64) -> u8 {
    let day = world_time.div_euclid(TICKS_PER_DAY);
    day.rem_euclid(8) as u8
}

/// Exact 1.8.9 `World.getSkyColor` zenith sky RGB for `celestial_angle`, `biome_temp`,
/// `rain_strength`, and `thunder_strength`.
pub fn get_sky_color(
    celestial_angle: f32,
    biome_temp: f32,
    rain_strength: f32,
    thunder_strength: f32,
) -> [f32; 3] {
    let cos_a = (celestial_angle * TAU).cos();
    let day_factor = (cos_a * 2.0 + 0.5).clamp(0.0, 1.0);
    let base_sky = biome_sky_color_by_temp(biome_temp);
    let mut r = base_sky[0] * day_factor;
    let mut g = base_sky[1] * day_factor;
    let mut b = base_sky[2] * day_factor;

    let rain = rain_strength.clamp(0.0, 1.0);
    if rain > 0.0 {
        let luma = (r * 0.3 + g * 0.59 + b * 0.11) * 0.6;
        let keep = 1.0 - rain * 0.75;
        r = r * keep + luma * (1.0 - keep);
        g = g * keep + luma * (1.0 - keep);
        b = b * keep + luma * (1.0 - keep);
    }

    let thunder = thunder_strength.clamp(0.0, 1.0);
    if thunder > 0.0 {
        let luma = (r * 0.3 + g * 0.59 + b * 0.11) * 0.2;
        let keep = 1.0 - thunder * 0.75;
        r = r * keep + luma * (1.0 - keep);
        g = g * keep + luma * (1.0 - keep);
        b = b * keep + luma * (1.0 - keep);
    }

    [r, g, b]
}

/// Exact 1.8.9 `WorldProvider.getFogColor(celestialAngle, partialTicks)`.
pub fn get_fog_color(celestial_angle: f32) -> [f32; 3] {
    let day_factor = ((celestial_angle * TAU).cos() * 2.0 + 0.5).clamp(0.0, 1.0);
    [
        0.7529412 * (day_factor * 0.94 + 0.06),
        0.84705883 * (day_factor * 0.94 + 0.06),
        1.0 * (day_factor * 0.91 + 0.09),
    ]
}

/// Exact 1.8.9 `World.getSunBrightness(partialTicks)` in `[0.2, 1.0]`.
pub fn get_sun_brightness(celestial_angle: f32, rain_strength: f32, thunder_strength: f32) -> f32 {
    let cos_a = (celestial_angle * TAU).cos();
    let rain = rain_strength.clamp(0.0, 1.0);
    let thunder = thunder_strength.clamp(0.0, 1.0);
    let mut f = 1.0 - (1.0 - (cos_a * 2.0 + 0.2)).clamp(0.0, 1.0);
    f *= 1.0 - rain * (5.0 / 16.0);
    f *= 1.0 - thunder * (5.0 / 16.0);
    f * 0.8 + 0.2
}

/// Exact 1.8.9 `World.getStarBrightness(partialTicks)` in `[0.0, 0.5]` (before rain attenuation).
///
/// In `RenderGlobal.renderSky`, multiply by `1.0 - rain_strength`.
pub fn get_star_brightness(celestial_angle: f32) -> f32 {
    let cos_a = (celestial_angle * TAU).cos();
    let star_f = (1.0 - (cos_a * 2.0 + 0.25)).clamp(0.0, 1.0);
    star_f * star_f * 0.5
}

/// Exact 1.8.9 `World.getCloudColour(partialTicks)` RGB in `[0.0, 1.0]`.
pub fn get_cloud_colour(
    celestial_angle: f32,
    rain_strength: f32,
    thunder_strength: f32,
) -> [f32; 3] {
    let day_factor = ((celestial_angle * TAU).cos() * 2.0 + 0.5).clamp(0.0, 1.0);
    let mut r = 1.0_f32;
    let mut g = 1.0_f32;
    let mut b = 1.0_f32;

    let rain = rain_strength.clamp(0.0, 1.0);
    if rain > 0.0 {
        let luma = (r * 0.3 + g * 0.59 + b * 0.11) * 0.6;
        let keep = 1.0 - rain * 0.95;
        r = r * keep + luma * (1.0 - keep);
        g = g * keep + luma * (1.0 - keep);
        b = b * keep + luma * (1.0 - keep);
    }

    r *= day_factor * 0.9 + 0.1;
    g *= day_factor * 0.9 + 0.1;
    b *= day_factor * 0.85 + 0.15;

    let thunder = thunder_strength.clamp(0.0, 1.0);
    if thunder > 0.0 {
        let luma = (r * 0.3 + g * 0.59 + b * 0.11) * 0.2;
        let keep = 1.0 - thunder * 0.95;
        r = r * keep + luma * (1.0 - keep);
        g = g * keep + luma * (1.0 - keep);
        b = b * keep + luma * (1.0 - keep);
    }

    [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]
}

/// Computes exact 1.8.9 Overworld sky, fog, sun, and star parameters at `time_of_day`
/// (with `partial_ticks = 0.0`) and `rain_strength` clamped to `[0.0, 1.0]`.
pub fn compute_sky_189(time_of_day: i64, rain_strength: f32) -> SkyColors {
    compute_sky_189_interpolated(time_of_day, 0.0, rain_strength)
}

/// Sub-tick interpolated variant of [`compute_sky_189`] for smooth frame-rate sky updates.
pub fn compute_sky_189_interpolated(
    time_of_day: i64,
    partial_ticks: f32,
    rain_strength: f32,
) -> SkyColors {
    let rain = rain_strength.clamp(0.0, 1.0);
    let celestial_angle = calculate_celestial_angle(time_of_day, partial_ticks);
    let (sin_a, cos_a) = (celestial_angle * TAU).sin_cos();

    // 1. Zenith sky color (`World.getSkyColor` with Plains default temperature 0.8 -> #78A7FF).
    let sky_rgb = get_sky_color(celestial_angle, DEFAULT_BIOME_TEMP, rain, 0.0);

    // 2. Base horizon fog color (`WorldProvider.getFogColor` + rain darkening).
    // Note: vanilla `EntityRenderer.updateFogColor` weights sunrise/sunset fog tint strictly by
    // `dot(look_dir, sun_horizon_dir).max(0.0)` — never 360° across the whole horizon.
    // Use `compute_sky_189_with_view` or `compute_fog_params` for view-directional sunset fog.
    let [mut fog_r, mut fog_g, mut fog_b] = get_fog_color(celestial_angle);

    if rain > 0.0 {
        let rg_scale = 1.0 - rain * 0.5;
        let b_scale = 1.0 - rain * 0.4;
        fog_r *= rg_scale;
        fog_g *= rg_scale;
        fog_b *= b_scale;
    }

    // 3. Sun brightness (`World.getSunBrightness`).
    let sun_brightness = get_sun_brightness(celestial_angle, rain, 0.0);

    // 4. Star brightness (`World.getStarBrightness` attenuated by rain in `RenderGlobal.renderSky`).
    let star_brightness = get_star_brightness(celestial_angle) * (1.0 - rain);

    // 5. Sun direction (`RenderGlobal.renderSky`: rotateY(-90°) * rotateX(angle * 360°) * +Y).
    let sun_dir = [-sin_a, cos_a, 0.0];

    SkyColors {
        sky_rgb,
        fog_rgb: [fog_r, fog_g, fog_b],
        sun_brightness,
        celestial_angle,
        star_brightness,
        sun_dir,
    }
}

/// Dimension fog profile matching vanilla 1.8.9 `WorldProvider.doesXZShowFog` / `getFogColor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FogDimension {
    Overworld,
    Nether,
    End,
}

/// Medium surrounding the camera eye (`ActiveRenderInfo.getBlockAtEntityViewpoint`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FogMedium {
    Air,
    Water,
    Lava,
}

/// OpenGL / shader fog falloff mode (`GL_LINEAR = 9729` vs `GL_EXP = 2048`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FogMode {
    Linear,
    Exp,
}

/// Inputs for exact vanilla 1.8.9 `EntityRenderer.updateFogColor` & `setupFog`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FogInput {
    pub dimension: FogDimension,
    pub medium: FogMedium,
    /// Far clip plane distance in blocks (`render_distance_chunks * 16.0`).
    pub far_plane: f32,
    /// Render distance in chunks (vanilla gates directional sunset fog at `>= 4`).
    pub render_distance_chunks: u8,
    /// Celestial angle in `[0.0, 1.0)`.
    pub celestial_angle: f32,
    /// Normalized camera look direction `[x, y, z]`.
    pub look_dir: [f32; 3],
    /// Current zenith sky RGB (`World.getSkyColor`).
    pub sky_rgb: [f32; 3],
    /// Rain strength in `[0.0, 1.0]`.
    pub rain_strength: f32,
    /// Thunder strength in `[0.0, 1.0]`.
    pub thunder_strength: f32,
    /// Remaining ticks of Blindness potion effect (`0` = inactive).
    pub blindness_ticks: u32,
    /// Whether Water Breathing potion effect is active.
    pub water_breathing: bool,
    /// Helmet Respiration enchantment level (`0..=3`).
    pub respiration_level: u8,
    /// `true` for sky/horizon fog pass (`var1 == -1`), `false` for terrain/world pass (`var1 == 0`).
    pub is_sky_pass: bool,
}

/// Computed vanilla 1.8.9 fog parameters (`EntityRenderer.setupFog` + `updateFogColor`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FogParams {
    pub mode: FogMode,
    pub start: f32,
    pub end: f32,
    pub density: f32,
    pub rgb: [f32; 3],
}

/// Exact vanilla 1.8.9 `EntityRenderer.updateFogColor` view-directional Overworld sky & fog
/// calculation with directional sunrise/sunset weighting (`dot(look_dir, sun_horizon_dir)`)
/// and thunder darkening.
#[cfg(test)]
fn compute_sky_189_with_view(
    time_of_day: i64,
    partial_ticks: f32,
    rain_strength: f32,
    thunder_strength: f32,
    look_dir: [f32; 3],
    render_distance_chunks: u8,
) -> SkyColors {
    compute_sky_189_with_view_and_temp(
        time_of_day,
        partial_ticks,
        rain_strength,
        thunder_strength,
        look_dir,
        render_distance_chunks,
        DEFAULT_BIOME_TEMP,
    )
}

/// Exact vanilla 1.8.9 `World.getSkyColor` + `EntityRenderer.updateFogColor` taking the player's
/// live biome temperature (`BiomeGenBase.temperature`) for authentic Desert / Taiga / Plains zenith
/// sky tinting alongside directional sunrise/sunset horizon fog and thunder darkening.
pub fn compute_sky_189_with_view_and_temp(
    time_of_day: i64,
    partial_ticks: f32,
    rain_strength: f32,
    thunder_strength: f32,
    look_dir: [f32; 3],
    render_distance_chunks: u8,
    biome_temp: f32,
) -> SkyColors {
    let rain = rain_strength.clamp(0.0, 1.0);
    let thunder = thunder_strength.clamp(0.0, 1.0);
    let celestial_angle = calculate_celestial_angle(time_of_day, partial_ticks);
    let (sin_a, cos_a) = (celestial_angle * TAU).sin_cos();

    let sky_rgb = get_sky_color(celestial_angle, biome_temp, rain, thunder);
    let sun_brightness = get_sun_brightness(celestial_angle, rain, thunder);
    let star_brightness = get_star_brightness(celestial_angle) * (1.0 - rain);
    let sun_dir = [-sin_a, cos_a, 0.0];

    let fog = compute_fog_params(&FogInput {
        dimension: FogDimension::Overworld,
        medium: FogMedium::Air,
        far_plane: (render_distance_chunks.max(2) as f32) * 16.0,
        render_distance_chunks,
        celestial_angle,
        look_dir,
        sky_rgb,
        rain_strength: rain,
        thunder_strength: thunder,
        blindness_ticks: 0,
        water_breathing: false,
        respiration_level: 0,
        is_sky_pass: false,
    });

    SkyColors {
        sky_rgb,
        fog_rgb: fog.rgb,
        sun_brightness,
        celestial_angle,
        star_brightness,
        sun_dir,
    }
}

/// Computes exact vanilla 1.8.9 `EntityRenderer.setupFog` + `updateFogColor` ratios and color:
/// - Overworld air: linear `start = 0.75 * far`, `end = far` (sky pass: `0.0..far`)
/// - Nether air: linear `start = 0.05 * far`, `end = min(far, 192.0) * 0.5`
/// - Blindness: linear `end = 5.0` (fading over final 20 ticks), `start = 0.25 * end` (sky pass `0.0..0.8 * end`), RGB darkened to black
/// - Water / Water Breathing: exponential `density = 0.01` with Water Breathing, else `0.1 - 0.03 * respiration`; brighter blue fog with Water Breathing/Respiration
/// - Lava: exponential `density = 2.0`, RGB `[0.6, 0.1, 0.0]`
/// - Directional sunrise/sunset fog tint weighted by `dot(look_dir, sun_horizon_dir).max(0.0)`
/// - Rain & thunder darkening.
pub fn compute_fog_params(input: &FogInput) -> FogParams {
    let far = input.far_plane.max(1.0);
    let rain = input.rain_strength.clamp(0.0, 1.0);
    let thunder = input.thunder_strength.clamp(0.0, 1.0);

    // 1. Compute fog RGB (`EntityRenderer.updateFogColor`).
    let [mut r, mut g, mut b] = match input.medium {
        FogMedium::Water => {
            let mut resp = (input.respiration_level as f32) * 0.2;
            if input.water_breathing {
                resp = resp * 0.3 + 0.6;
            }
            [
                (0.02 + resp).clamp(0.0, 1.0),
                (0.02 + resp).clamp(0.0, 1.0),
                (0.2 + resp).clamp(0.0, 1.0),
            ]
        }
        FogMedium::Lava => [0.6, 0.1, 0.0],
        FogMedium::Air => match input.dimension {
            FogDimension::Nether => [0.2, 0.03, 0.03],
            FogDimension::End => [
                (160.0 / 255.0) * 0.15,
                (128.0 / 255.0) * 0.15,
                (160.0 / 255.0) * 0.15,
            ],
            FogDimension::Overworld => {
                let [mut fr, mut fg, mut fb] = get_fog_color(input.celestial_angle);

                // Exact vanilla `EntityRenderer.updateFogColor` directional sunrise/sunset weighting:
                // `sunHorizon = sin(angle * 2π) > 0 ? (-1, 0, 0) : (+1, 0, 0)`.
                if input.render_distance_chunks >= 4 {
                    let sin_a = (input.celestial_angle * TAU).sin();
                    let sun_hx = if sin_a > 0.0 { -1.0_f32 } else { 1.0_f32 };
                    let look_len = (input.look_dir[0] * input.look_dir[0]
                        + input.look_dir[1] * input.look_dir[1]
                        + input.look_dir[2] * input.look_dir[2])
                        .sqrt();
                    let look_x = if look_len > 1e-6 {
                        input.look_dir[0] / look_len
                    } else {
                        0.0
                    };
                    let dot = (look_x * sun_hx).max(0.0);
                    if dot > 0.0
                        && let Some([sr, sg, sb, sa]) =
                            calc_sunrise_sunset_colors(input.celestial_angle)
                    {
                        let f = dot * sa;
                        fr = fr * (1.0 - f) + sr * f;
                        fg = fg * (1.0 - f) + sg * f;
                        fb = fb * (1.0 - f) + sb * f;
                    }
                }

                // Render-distance blend toward zenith sky (`EntityRenderer.java:1464-1465, 1493-1495`).
                let rd_norm = 0.25 + 0.75 * (input.render_distance_chunks as f32) / 32.0;
                let sky_blend = (1.0 - rd_norm.clamp(0.0, 1.0).powf(0.25)).clamp(0.0, 1.0);
                fr += (input.sky_rgb[0] - fr) * sky_blend;
                fg += (input.sky_rgb[1] - fg) * sky_blend;
                fb += (input.sky_rgb[2] - fb) * sky_blend;

                if rain > 0.0 {
                    let rg_scale = 1.0 - rain * 0.5;
                    let b_scale = 1.0 - rain * 0.4;
                    fr *= rg_scale;
                    fg *= rg_scale;
                    fb *= b_scale;
                }
                if thunder > 0.0 {
                    let t_scale = 1.0 - thunder * 0.5;
                    fr *= t_scale;
                    fg *= t_scale;
                    fb *= t_scale;
                }

                [fr.clamp(0.0, 1.0), fg.clamp(0.0, 1.0), fb.clamp(0.0, 1.0)]
            }
        },
    };

    // Blindness fog darkening (`EntityRenderer.java:1539-1557`).
    if input.blindness_ticks > 0 {
        let scale = if input.blindness_ticks < 20 {
            1.0 - (input.blindness_ticks as f32) / 20.0
        } else {
            0.0
        };
        let sq = scale * scale;
        r *= sq;
        g *= sq;
        b *= sq;
    }

    // 2. Compute fog mode & distances (`EntityRenderer.setupFog`).
    let (mode, start, end, density) = if input.blindness_ticks > 0 {
        let mut blind_far = 5.0_f32;
        if input.blindness_ticks < 20 {
            blind_far = 5.0 + (far - 5.0) * (1.0 - (input.blindness_ticks as f32) / 20.0);
        }
        if input.is_sky_pass {
            (FogMode::Linear, 0.0, blind_far * 0.8, 0.0)
        } else {
            (FogMode::Linear, blind_far * 0.25, blind_far, 0.0)
        }
    } else {
        match input.medium {
            FogMedium::Water => {
                let d = if input.water_breathing {
                    0.01
                } else {
                    (0.1 - (input.respiration_level as f32) * 0.03).max(0.01)
                };
                (FogMode::Exp, 0.0, far, d)
            }
            FogMedium::Lava => (FogMode::Exp, 0.0, far, 2.0),
            FogMedium::Air => match input.dimension {
                FogDimension::Nether | FogDimension::End => {
                    (FogMode::Linear, far * 0.05, far.min(192.0) * 0.5, 0.0)
                }
                FogDimension::Overworld => {
                    if input.is_sky_pass {
                        (FogMode::Linear, 0.0, far, 0.0)
                    } else {
                        (FogMode::Linear, far * 0.75, far, 0.0)
                    }
                }
            },
        }
    };

    FogParams {
        mode,
        start,
        end,
        density,
        rgb: [r, g, b],
    }
}

/// Exact 1.8.9 `BiomeGenBase.getSkyColorByTemp(temp)` via `MathHelper.hsvToRGB`.
fn biome_sky_color_by_temp(temp: f32) -> [f32; 3] {
    let t = (temp / 3.0).clamp(-1.0, 1.0);
    hsv_to_rgb(0.62222224 - t * 0.05, 0.5 + t * 0.1, 1.0)
}

/// Exact 1.8.9 `MathHelper.hsvToRGB(hue, saturation, value)` returning normalized RGB floats.
fn hsv_to_rgb(hue: f32, saturation: f32, value: f32) -> [f32; 3] {
    let h6 = hue * 6.0;
    let sector = (h6 as i32).rem_euclid(6);
    let frac = h6 - sector as f32;
    let p = value * (1.0 - saturation);
    let q = value * (1.0 - frac * saturation);
    let t = value * (1.0 - (1.0 - frac) * saturation);

    let (r, g, b) = match sector {
        0 => (value, t, p),
        1 => (q, value, p),
        2 => (p, value, t),
        3 => (p, q, value),
        4 => (t, p, value),
        _ => (value, p, q),
    };

    [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn celestial_angles_match_vanilla_189_key_times() {
        // Exact noon (6000) -> 0.0
        assert!(calculate_celestial_angle(6_000, 0.0).abs() < 1e-6);
        // Exact midnight (18000) -> 0.5
        assert!((calculate_celestial_angle(18_000, 0.0) - 0.5).abs() < 1e-6);
        // Sunset start (12000) -> ~0.2154822
        assert!((calculate_celestial_angle(12_000, 0.0) - 0.2154822).abs() < 1e-4);
        // Sunrise (0) -> ~0.7845178
        assert!((calculate_celestial_angle(0, 0.0) - 0.7845178).abs() < 1e-4);
        // Periodic across days and negative times.
        assert!(
            (calculate_celestial_angle(30_000, 0.0) - calculate_celestial_angle(6_000, 0.0)).abs()
                < 1e-6
        );
        assert!(
            (calculate_celestial_angle(-6_000, 0.0) - calculate_celestial_angle(18_000, 0.0)).abs()
                < 1e-6
        );
    }

    #[test]
    fn noon_sky_is_bright_vanilla_plains_blue() {
        let sky = compute_sky_189(6_000, 0.0);

        assert!(sky.celestial_angle.abs() < 1e-6);
        assert!((sky.sun_brightness - 1.0).abs() < 1e-6);
        assert!(sky.star_brightness.abs() < 1e-6);

        // Vanilla plains noon sky (#78A7FF -> ~(0.473, 0.656, 1.0)).
        assert!((sky.sky_rgb[0] - 0.4733).abs() < 0.01);
        assert!((sky.sky_rgb[1] - 0.6559).abs() < 0.01);
        assert!((sky.sky_rgb[2] - 1.0).abs() < 0.01);
        assert!(sky.sky_rgb[2] > sky.sky_rgb[1] && sky.sky_rgb[1] > sky.sky_rgb[0]);

        // Vanilla noon fog (0.753, 0.847, 1.0).
        assert!((sky.fog_rgb[0] - 0.7529412).abs() < 1e-4);
        assert!((sky.fog_rgb[1] - 0.84705883).abs() < 1e-4);
        assert!((sky.fog_rgb[2] - 1.0).abs() < 1e-4);

        // Sun straight overhead (+Y).
        assert!(sky.sun_dir[0].abs() < 1e-6);
        assert!((sky.sun_dir[1] - 1.0).abs() < 1e-6);
        assert!(sky.sun_dir[2].abs() < 1e-6);
    }

    #[test]
    fn sunset_fog_is_directional_not_360_and_sky_is_deep_blue() {
        // Peak sunset horizon (~12700 ticks, celestial_angle ~0.246 -> cos ~ 0.0).
        let base_sky = compute_sky_189(12_700, 0.0);

        // Dome sky is deep twilight blue (dimmer than noon, blue dominant).
        assert!(base_sky.sky_rgb[2] > base_sky.sky_rgb[1] && base_sky.sky_rgb[1] > base_sky.sky_rgb[0]);
        assert!(base_sky.sky_rgb[2] < 0.75 && base_sky.sky_rgb[2] > 0.25);

        // Base 360° fog MUST NOT be tinted orange (no 360° sunset fog bug!).
        assert!(base_sky.fog_rgb[2] > base_sky.fog_rgb[0]);

        // Sun is setting in the West (-X).
        assert!(base_sky.sun_dir[0] < -0.95);
        assert!(base_sky.sun_dir[1].abs() < 0.2);

        // Looking West (-X) toward the setting sun blends warm orange-red sunset fog!
        let looking_west = compute_sky_189_with_view(12_700, 0.0, 0.0, 0.0, [-1.0, 0.0, 0.0], 8);
        assert!(looking_west.fog_rgb[0] > 0.65);
        assert!(looking_west.fog_rgb[0] > looking_west.fog_rgb[1]);
        assert!(looking_west.fog_rgb[1] > looking_west.fog_rgb[2]);

        // Looking East (+X) away from the setting sun has ZERO sunset orange tint!
        let looking_east = compute_sky_189_with_view(12_700, 0.0, 0.0, 0.0, [1.0, 0.0, 0.0], 8);
        assert!(looking_east.fog_rgb[2] > looking_east.fog_rgb[0]);
        assert!(looking_west.fog_rgb[0] > looking_east.fog_rgb[0] + 0.3);

        // Looking North (0, 0, -1) perpendicular also gets zero sunset tint.
        let looking_north = compute_sky_189_with_view(12_700, 0.0, 0.0, 0.0, [0.0, 0.0, -1.0], 8);
        assert!((looking_north.fog_rgb[0] - looking_east.fog_rgb[0]).abs() < 1e-5);
    }

    #[test]
    fn midnight_is_dark_and_starry() {
        let sky = compute_sky_189(18_000, 0.0);

        assert!((sky.celestial_angle - 0.5).abs() < 1e-6);
        assert!((sky.sun_brightness - 0.2).abs() < 1e-6);
        assert!(
            (sky.star_brightness - 0.5).abs() < 1e-6,
            "expected midnight star_brightness = 0.5, got {}",
            sky.star_brightness
        );

        // Dark sky & night fog.
        assert!(sky.sky_rgb.iter().all(|&c| c < 0.02));
        assert!(sky.fog_rgb.iter().all(|&c| c < 0.12));

        // Sun at nadir (-Y).
        assert!(sky.sun_dir[0].abs() < 1e-5);
        assert!((sky.sun_dir[1] + 1.0).abs() < 1e-5);
    }

    #[test]
    fn sunrise_transitions_smoothly_across_day_wraparound() {
        let before_wrap = compute_sky_189(23_999, 0.0);
        let at_wrap = compute_sky_189(0, 0.0);
        let after_wrap = compute_sky_189(1, 0.0);

        for c in 0..3 {
            assert!((before_wrap.sky_rgb[c] - at_wrap.sky_rgb[c]).abs() < 2e-3);
            assert!((before_wrap.fog_rgb[c] - at_wrap.fog_rgb[c]).abs() < 2e-3);
            // Second difference across wraparound is tiny -> C1-smooth across 24,000-tick boundary.
            let d1 = at_wrap.fog_rgb[c] - before_wrap.fog_rgb[c];
            let d2 = after_wrap.fog_rgb[c] - at_wrap.fog_rgb[c];
            assert!((d2 - d1).abs() < 1e-4);
        }
        assert!((before_wrap.sun_brightness - at_wrap.sun_brightness).abs() < 1e-3);

        // Sunrise progression: 22500 (dark pre-dawn) -> 23300 (warm sunrise glow) -> 1500 (morning blue).
        let predawn = compute_sky_189(22_500, 0.0);
        let sunrise = compute_sky_189(23_300, 0.0);
        let morning = compute_sky_189(1_500, 0.0);

        assert!(predawn.sun_brightness < sunrise.sun_brightness);
        assert!(sunrise.sun_brightness < morning.sun_brightness);
        // Sun rises in the East (+X).
        assert!(sunrise.sun_dir[0] > 0.95);
        // Warm sunrise glow when looking East (+X), NOT when looking West (-X).
        let sunrise_east = compute_sky_189_with_view(23_300, 0.0, 0.0, 0.0, [1.0, 0.0, 0.0], 8);
        let sunrise_west = compute_sky_189_with_view(23_300, 0.0, 0.0, 0.0, [-1.0, 0.0, 0.0], 8);
        assert!(sunrise_east.fog_rgb[0] > sunrise_east.fog_rgb[2]);
        assert!(sunrise_west.fog_rgb[2] > sunrise_west.fog_rgb[0]);
    }

    #[test]
    fn fog_params_match_vanilla_overworld_nether_blindness_water_and_thunder() {
        let noon_angle = calculate_celestial_angle(6_000, 0.0);
        let base_input = FogInput {
            dimension: FogDimension::Overworld,
            medium: FogMedium::Air,
            far_plane: 128.0,
            render_distance_chunks: 8,
            celestial_angle: noon_angle,
            look_dir: [0.0, 0.0, -1.0],
            sky_rgb: get_sky_color(noon_angle, DEFAULT_BIOME_TEMP, 0.0, 0.0),
            rain_strength: 0.0,
            thunder_strength: 0.0,
            blindness_ticks: 0,
            water_breathing: false,
            respiration_level: 0,
            is_sky_pass: false,
        };

        // Overworld air: start = 0.75 * far, end = far.
        let ow = compute_fog_params(&base_input);
        assert_eq!(ow.mode, FogMode::Linear);
        assert!((ow.start - 96.0).abs() < 1e-5);
        assert!((ow.end - 128.0).abs() < 1e-5);

        // Nether air: start = 0.05 * far, end = min(far, 192) * 0.5.
        let nether = compute_fog_params(&FogInput {
            dimension: FogDimension::Nether,
            far_plane: 256.0,
            ..base_input
        });
        assert_eq!(nether.mode, FogMode::Linear);
        assert!((nether.start - 12.8).abs() < 1e-4);
        assert!((nether.end - 96.0).abs() < 1e-4);

        // Thunder darkening halves fog RGB on top of rain darkening.
        let thunder = compute_fog_params(&FogInput {
            thunder_strength: 1.0,
            ..base_input
        });
        assert!((thunder.rgb[0] - ow.rgb[0] * 0.5).abs() < 1e-4);

        // Blindness clamps fog to 1.25..5.0 and darkens fog to black.
        let blind = compute_fog_params(&FogInput {
            blindness_ticks: 60,
            ..base_input
        });
        assert_eq!(blind.mode, FogMode::Linear);
        assert!((blind.start - 1.25).abs() < 1e-5);
        assert!((blind.end - 5.0).abs() < 1e-5);
        assert!(blind.rgb.iter().all(|&c| c.abs() < 1e-6));

        // Water vs Water Breathing.
        let water = compute_fog_params(&FogInput {
            medium: FogMedium::Water,
            ..base_input
        });
        let water_wb = compute_fog_params(&FogInput {
            medium: FogMedium::Water,
            water_breathing: true,
            ..base_input
        });
        assert_eq!(water.mode, FogMode::Exp);
        assert!((water.density - 0.1).abs() < 1e-5);
        assert!((water_wb.density - 0.01).abs() < 1e-5);
        assert!(water_wb.rgb[2] > water.rgb[2]);
    }

    #[test]
    fn rain_darkens_sky_fog_sun_and_obscures_stars() {
        let clear_noon = compute_sky_189(6_000, 0.0);
        let rainy_noon = compute_sky_189(6_000, 1.0);
        assert!(rainy_noon.sun_brightness < clear_noon.sun_brightness);
        assert!((rainy_noon.sun_brightness - 0.75).abs() < 1e-5);
        assert!(rainy_noon.sky_rgb[2] < clear_noon.sky_rgb[2]);
        assert!(rainy_noon.fog_rgb[0] < clear_noon.fog_rgb[0]);

        let rainy_midnight = compute_sky_189(18_000, 1.0);
        assert!(rainy_midnight.star_brightness.abs() < 1e-6);
    }

    #[test]
    fn sun_dir_is_unit_length_throughout_day() {
        for tick in (0..TICKS_PER_DAY).step_by(500) {
            let sky = compute_sky_189(tick, 0.0);
            let len = (sky.sun_dir[0].powi(2) + sky.sun_dir[1].powi(2) + sky.sun_dir[2].powi(2))
                .sqrt();
            assert!((len - 1.0).abs() < 1e-5, "tick {tick}: sun_dir len = {len}");
        }
    }

    #[test]
    fn vanilla_world_helpers_match_189_thunder_clouds_and_moon_phases() {
        // Moon phase cycles 0..8 every 24,000 ticks, including negative world times.
        assert_eq!(get_moon_phase(0), 0);
        assert_eq!(get_moon_phase(24_000), 1);
        assert_eq!(get_moon_phase(7 * 24_000), 7);
        assert_eq!(get_moon_phase(8 * 24_000), 0);
        assert_eq!(get_moon_phase(-1), 7);

        // `World.getCloudColour` at clear noon, rainy noon, thunder noon, and midnight.
        let noon_angle = calculate_celestial_angle(6_000, 0.0);
        let midnight_angle = calculate_celestial_angle(18_000, 0.0);
        let clear_cloud = get_cloud_colour(noon_angle, 0.0, 0.0);
        assert!((clear_cloud[0] - 1.0).abs() < 1e-5);
        assert!((clear_cloud[1] - 1.0).abs() < 1e-5);
        assert!((clear_cloud[2] - 1.0).abs() < 1e-5);

        let rain_cloud = get_cloud_colour(noon_angle, 1.0, 0.0);
        // keep = 0.05, luma = 0.6 -> 0.05 + 0.6 * 0.95 = 0.62
        assert!((rain_cloud[0] - 0.62).abs() < 1e-5);

        let thunder_cloud = get_cloud_colour(noon_angle, 1.0, 1.0);
        assert!(thunder_cloud[0] < rain_cloud[0]);
        // luma = 0.62 * 0.2 = 0.124 -> 0.62 * 0.05 + 0.124 * 0.95 = 0.1488
        assert!((thunder_cloud[0] - 0.1488).abs() < 1e-5);

        let night_cloud = get_cloud_colour(midnight_angle, 0.0, 0.0);
        assert!((night_cloud[0] - 0.1).abs() < 1e-5);
        assert!((night_cloud[1] - 0.1).abs() < 1e-5);
        assert!((night_cloud[2] - 0.15).abs() < 1e-5);

        // `World.getSunBrightness` with both rain and thunder = 1.0:
        // (1 - 5/16)^2 * 0.8 + 0.2 = (121/256) * 0.8 + 0.2 = 0.578125
        let storm_sun = get_sun_brightness(noon_angle, 1.0, 1.0);
        assert!((storm_sun - 0.578125).abs() < 1e-5);

        // `World.getStarBrightness` at midnight = 0.5, noon = 0.0.
        assert!((get_star_brightness(midnight_angle) - 0.5).abs() < 1e-6);
        assert!(get_star_brightness(noon_angle).abs() < 1e-6);
    }
}
