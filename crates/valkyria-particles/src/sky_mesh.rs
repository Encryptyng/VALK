//! Vanilla Minecraft 1.8.9 celestial sphere, starfield, sun/moon, 3D clouds, and weather geometry.
//!
//! Directly matches the decompiled 1.8.9 client geometry builders:
//! - `RenderGlobal.generateStars` / `renderStars` (`java.util.Random(10842L)`, 1,500 trials on a
//!   100-block celestial sphere)
//! - `RenderGlobal.renderSky` (sun size `30.0`, opposing moon size `20.0` with 4x2 `moon_phases.png`
//!   UV mapping, rotated by `R_Y(-90°) · R_X(celestial_angle · 2π) == R_Z(celestial_angle · 2π) · R_Y(-90°)`)
//! - `RenderGlobal.renderCloudsFancy` & `World.getCloudColour` (scrolling 3D blocky clouds at
//!   `y = 128.0`, `4.0` blocks thick, `12.0`-block horizontal cells, `0.03` blocks/tick scroll,
//!   and vanilla directional face shading: top `1.0`, `±X` `0.9`, `±Z` `0.8`, bottom `0.7`, alpha `0.8`)
//! - `EntityRenderer.renderRainSnow` (animated falling rain/snow vertical strips in a radius-5
//!   cylinder around the camera with tangent facing and distance alpha falloff)

use std::f32::consts::TAU;

use crate::particles::ParticleVertex;
#[cfg(test)]
use crate::sky::get_cloud_colour;
use crate::sky::{SkyColors, calc_sunrise_sunset_colors};

/// Exact `java.util.Random` seed used in `RenderGlobal.renderStars` (`10842L`).
pub const STAR_SEED: i64 = 10_842;

/// Number of star candidate iterations in `RenderGlobal.renderStars` (`for (i = 0; i < 1500; i++)`).
pub const STAR_ATTEMPTS: usize = 1500;

/// Radius of the vanilla 1.8.9 celestial sphere in blocks (`100.0`).
pub const CELESTIAL_SPHERE_RADIUS: f32 = 100.0;

/// Half-extent of the vanilla 1.8.9 sun quad (`30.0` blocks -> `60x60` quad at distance `100`).
pub const SUN_HALF_SIZE: f32 = 30.0;

/// Half-extent of the vanilla 1.8.9 moon quad (`20.0` blocks -> `40x40` quad at distance `100`).
pub const MOON_HALF_SIZE: f32 = 20.0;

/// Base altitude of Overworld clouds (`WorldProvider.getCloudHeight() = 128.0F`).
pub const CLOUD_HEIGHT: f32 = 128.0;

/// Vertical thickness of fancy 3D clouds in blocks (`4.0F`).
pub const CLOUD_THICKNESS: f32 = 4.0;

/// Horizontal world size of a single cloud grid cell in blocks (`12.0F`).
pub const CLOUD_CELL_SIZE: f32 = 12.0;

/// Horizontal scroll speed of clouds in blocks per game tick (`0.03` blocks/tick).
pub const CLOUD_SCROLL_SPEED: f32 = 0.03;

/// Periodic wrap period of the cloud grid in cells (matches 256x256 `clouds.png`).
pub const CLOUD_GRID_PERIOD: i32 = 256;

/// Half-span of cloud cells generated around the camera (`±16` cells = `±192` blocks).
pub const CLOUD_GRID_RADIUS: i32 = 16;

/// Cylinder radius in blocks around the camera for fast rain/snow weather strips (`5` blocks).
pub const WEATHER_RADIUS: i32 = 5;

/// Vanilla 1.8.9 Fast graphics weather radius (`5` blocks).
pub const WEATHER_RADIUS_FAST: i32 = 5;

/// Vanilla 1.8.9 Fancy graphics weather radius (`10` blocks).
pub const WEATHER_RADIUS_FANCY: i32 = 10;

/// Guaranteed-opaque interior texel UV `(2.5/256, 4.5/256)` inside vanilla 1.8.9 `clouds.png`
/// (center of a solid 3×3 white opaque cloud patch) used by procedural fallback clouds so binding
/// `clouds.png` never punches transparent alpha holes into fallback cloud boxes.
#[cfg(test)]
const FALLBACK_CLOUD_SOLID_UV: [f32; 2] = [2.5 / 256.0, 4.5 / 256.0];

/// Vanilla 1.8.9 `RenderGlobal.renderSkyEnd()` dark-violet vertex tint (`40 / 255 = 0x28 / 255`).
pub const END_SKY_TINT: f32 = 40.0 / 255.0;

/// Vanilla 1.8.9 `RenderGlobal.renderSkyEnd()` UV repeat factor (`16.0 × 16.0` tiling of `end_sky.png`).
pub const END_SKY_UV_TILE: f32 = 16.0;

pub use valkyria_core::JavaRandom;

/// Applies the exact 1.8.9 `RenderGlobal.renderSky` celestial rotation to a local celestial-sphere
/// point `[x, y, z]`.
///
/// In `RenderGlobal.renderSky`:
/// ```text
/// GlStateManager.rotate(-90.0F, 0.0F, 1.0F, 0.0F);
/// GlStateManager.rotate(celestial_angle * 360.0F, 1.0F, 0.0F, 0.0F);
/// ```
/// Algebraically `R_Y(-90°) · R_X(θ) == R_Z(θ) · R_Y(-90°)` where `θ = celestial_angle * 2π`,
/// mapping the local zenith `[0, 100, 0]` to `[-100·sin(θ), 100·cos(θ), 0]` (matching
/// [`SkyColors::sun_dir`]) and local nadir `[0, -100, 0]` to `[+100·sin(θ), -100·cos(θ), 0]`.
#[inline]
pub fn celestial_rotate(local_pos: [f32; 3], celestial_angle: f32) -> [f32; 3] {
    let (sin_a, cos_a) = (celestial_angle * TAU).sin_cos();
    celestial_rotate_sc(local_pos, sin_a, cos_a)
}

#[inline(always)]
fn celestial_rotate_sc(local_pos: [f32; 3], sin_a: f32, cos_a: f32) -> [f32; 3] {
    let [x, y, z] = local_pos;
    [-(y * sin_a + z * cos_a), y * cos_a - z * sin_a, x]
}

/// 0-ULP bit-identical 16-segment unit-circle `(sin, cos)` table computed once at startup.
#[inline]
fn sky_ring_16_sin_cos() -> &'static [(f32, f32); 16] {
    static LUT: std::sync::LazyLock<[(f32, f32); 16]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|i| ((i as f32) * TAU / 16.0).sin_cos())
    });
    &LUT
}

#[inline]
fn sky_elev_30_sin_cos() -> (f32, f32) {
    static VAL: std::sync::LazyLock<(f32, f32)> =
        std::sync::LazyLock::new(|| 30.0_f32.to_radians().sin_cos());
    *VAL
}

/// Precomputed local-space quad corners for a single star on the 100-block celestial sphere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StarQuad {
    /// Four corners in CCW front-facing order as seen from the origin inside the sphere.
    pub corners: [[f32; 3]; 4],
}

/// Deterministic vanilla 1.8.9 starfield (`RenderGlobal.generateStars` / `renderStars`).
///
/// Runs the exact 1,500-iteration rejection-sampling loop with `java.util.Random(10842L)` on a
/// 100-block celestial sphere so every constellation matches Minecraft 1.8.9.
#[derive(Debug, Clone, PartialEq)]
pub struct Starfield189 {
    stars: Vec<StarQuad>,
}

impl Default for Starfield189 {
    fn default() -> Self {
        Self::new()
    }
}

impl Starfield189 {
    /// Generates the exact vanilla 1.8.9 starfield (`seed = 10842L`, `1500` candidate iterations).
    pub fn new() -> Self {
        Self::generate(STAR_SEED, STAR_ATTEMPTS)
    }

    /// Generates a starfield using the exact `RenderGlobal.renderStars` algorithm for any `seed`
    /// and candidate iteration count `attempts`.
    pub fn generate(seed: i64, attempts: usize) -> Self {
        let mut rng = JavaRandom::new(seed);
        let mut stars = Vec::with_capacity(attempts / 2 + 64);

        for _ in 0..attempts {
            // Exact Java float arithmetic promoted to double before length-squared check.
            let mut dx = (rng.next_float() * 2.0_f32 - 1.0_f32) as f64;
            let mut dy = (rng.next_float() * 2.0_f32 - 1.0_f32) as f64;
            let mut dz = (rng.next_float() * 2.0_f32 - 1.0_f32) as f64;
            let size = (0.15_f32 + rng.next_float() * 0.1_f32) as f64;
            let dist_sq = dx * dx + dy * dy + dz * dz;

            if dist_sq < 1.0 && dist_sq > 0.01 {
                let inv_len = 1.0 / dist_sq.sqrt();
                dx *= inv_len;
                dy *= inv_len;
                dz *= inv_len;

                let cx = dx * (CELESTIAL_SPHERE_RADIUS as f64);
                let cy = dy * (CELESTIAL_SPHERE_RADIUS as f64);
                let cz = dz * (CELESTIAL_SPHERE_RADIUS as f64);

                let yaw = dx.atan2(dz);
                let (sin_yaw, cos_yaw) = yaw.sin_cos();

                let pitch = (dx * dx + dz * dz).sqrt().atan2(dy);
                let (sin_pitch, cos_pitch) = pitch.sin_cos();

                let roll = rng.next_double() * std::f64::consts::PI * 2.0;
                let (sin_roll, cos_roll) = roll.sin_cos();

                let mut corners = [[0.0_f32; 3]; 4];
                for (corner_idx, corner) in corners.iter_mut().enumerate() {
                    let u = (((corner_idx & 2) as i32) - 1) as f64 * size;
                    let v = ((((corner_idx + 1) & 2) as i32) - 1) as f64 * size;

                    let rot_u = u * cos_roll - v * sin_roll;
                    let rot_v = v * cos_roll + u * sin_roll;

                    let py = rot_u * sin_pitch;
                    let horiz = -rot_u * cos_pitch;

                    let px = horiz * sin_yaw - rot_v * cos_yaw;
                    let pz = rot_v * sin_yaw + horiz * cos_yaw;

                    *corner = [(cx + px) as f32, (cy + py) as f32, (cz + pz) as f32];
                }

                stars.push(StarQuad { corners });
            }
        }

        Self { stars }
    }

    /// Number of accepted star quads on the celestial sphere.
    #[inline]
    pub fn star_count(&self) -> usize {
        self.stars.len()
    }

    /// Slice of precomputed local-space star quads.
    #[inline]
    pub fn stars(&self) -> &[StarQuad] {
        &self.stars
    }

    /// Appends rotated star quads around `cam_pos` into `verts` and `indices`.
    ///
    /// Emits nothing when `star_brightness <= 0.0` (daytime or heavy rain). Otherwise emits 4
    /// [`ParticleVertex`] entries and 6 `u32` CCW indices per star with vanilla 1.8.9 color
    /// `[b, b, b, b]` (`GlStateManager.color(b, b, b, b)`).
    pub fn build_star_mesh(
        &self,
        cam_pos: [f32; 3],
        celestial_angle: f32,
        star_brightness: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) {
        if star_brightness <= 0.0 {
            return;
        }
        let b = star_brightness.clamp(0.0, 1.0);
        let color = [b, b, b, b];
        let uvs = [[0.0_f32, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];

        verts.reserve(self.stars.len() * 4);
        indices.reserve(self.stars.len() * 6);

        for star in &self.stars {
            let base = verts.len() as u32;
            for (corner, uv) in star.corners.iter().zip(uvs.iter()) {
                let r = celestial_rotate(*corner, celestial_angle);
                verts.push(ParticleVertex {
                    pos: [cam_pos[0] + r[0], cam_pos[1] + r[1], cam_pos[2] + r[2]],
                    uv: *uv,
                    color,
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
}

/// Computes the exact 4x2 `moon_phases.png` UV rectangle `[u_min, v_min, u_max, v_max]` for
/// `moon_phase` (`0..8`, wrapping modulo 8).
///
/// Matches `RenderGlobal.renderSky`:
/// - `col = phase % 4` (`u = [col/4, (col+1)/4]`)
/// - `row = (phase / 4) % 2` (`v = [row/2, (row+1)/2]`)
#[inline]
pub const fn moon_phase_uv(moon_phase: u8) -> [f32; 4] {
    let phase = moon_phase % 8;
    let col = (phase % 4) as f32;
    let row = ((phase / 4) % 2) as f32;
    [col * 0.25, row * 0.5, (col + 1.0) * 0.25, (row + 1.0) * 0.5]
}

/// Computes vanilla 1.8.9 celestial (Sun & Moon) alpha from `rain_strength`:
/// `1.0 - rain_strength` clamped to `[0.0, 1.0]` (`RenderGlobal.renderSky`: `f17 = 1.0F - rain`).
#[inline]
pub fn celestial_alpha_for_rain(rain_strength: f32) -> f32 {
    (1.0 - rain_strength).clamp(0.0, 1.0)
}

/// Appends the rotating vanilla 1.8.9 Sun quad (half-size `30.0` at distance `100.0`) centered
/// around `cam_pos` into `verts` and `indices` with explicit `alpha` (`1.0 - rain_strength`).
///
/// Emits nothing when `alpha <= 0.0` (heavy overcast rain).
pub fn build_sun_mesh_with_alpha(
    cam_pos: [f32; 3],
    celestial_angle: f32,
    alpha: f32,
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let s = SUN_HALF_SIZE;
    let d = CELESTIAL_SPHERE_RADIUS;
    let color = [1.0_f32, 1.0, 1.0, a];

    // Exact `RenderGlobal.renderSky` sun quad corners & UVs (CCW viewed from origin).
    let local_corners = [
        ([-s, d, -s], [0.0_f32, 0.0]),
        ([s, d, -s], [1.0, 0.0]),
        ([s, d, s], [1.0, 1.0]),
        ([-s, d, s], [0.0, 1.0]),
    ];

    let base = verts.len() as u32;
    verts.reserve(4);
    indices.reserve(6);

    let (sin_a, cos_a) = (celestial_angle * TAU).sin_cos();
    for (local, uv) in local_corners {
        let r = celestial_rotate_sc(local, sin_a, cos_a);
        verts.push(ParticleVertex {
            pos: [cam_pos[0] + r[0], cam_pos[1] + r[1], cam_pos[2] + r[2]],
            uv,
            color,
        });
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Appends the rotating vanilla 1.8.9 Moon quad (half-size `20.0` at distance `-100.0`, directly
/// opposing the Sun) with exact 4x2 `moon_phases.png` phase UVs and explicit `alpha`
/// (`1.0 - rain_strength`) into `verts` and `indices`.
///
/// Emits nothing when `alpha <= 0.0` (heavy overcast rain).
pub fn build_moon_mesh_with_alpha(
    cam_pos: [f32; 3],
    celestial_angle: f32,
    moon_phase: u8,
    alpha: f32,
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let s = MOON_HALF_SIZE;
    let d = -CELESTIAL_SPHERE_RADIUS;
    let [u0, v0, u1, v1] = moon_phase_uv(moon_phase);
    let color = [1.0_f32, 1.0, 1.0, a];

    // Exact `RenderGlobal.renderSky` moon quad corners & phase UVs (CCW viewed from origin).
    let local_corners = [
        ([-s, d, s], [u1, v1]),
        ([s, d, s], [u0, v1]),
        ([s, d, -s], [u0, v0]),
        ([-s, d, -s], [u1, v0]),
    ];

    let base = verts.len() as u32;
    verts.reserve(4);
    indices.reserve(6);

    let (sin_a, cos_a) = (celestial_angle * TAU).sin_cos();
    for (local, uv) in local_corners {
        let r = celestial_rotate_sc(local, sin_a, cos_a);
        verts.push(ParticleVertex {
            pos: [cam_pos[0] + r[0], cam_pos[1] + r[1], cam_pos[2] + r[2]],
            uv,
            color,
        });
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Appends both the rotating 1.8.9 Sun and Moon quads faded by `alpha` (`1.0 - rain_strength`).
#[cfg(test)]
fn build_sun_and_moon_mesh_with_alpha(
    cam_pos: [f32; 3],
    celestial_angle: f32,
    moon_phase: u8,
    alpha: f32,
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    build_sun_mesh_with_alpha(cam_pos, celestial_angle, alpha, verts, indices);
    build_moon_mesh_with_alpha(cam_pos, celestial_angle, moon_phase, alpha, verts, indices);
}

/// Appends both the rotating 1.8.9 Sun quad (`size 30.0` at distance `100.0`, first 4 verts / 6
/// indices) and opposing Moon quad (`size 20.0` at distance `-100.0` with exact 4x2
/// `moon_phases.png` UV, next 4 verts / 6 indices), rotated around the Z axis by
/// `celestial_angle * 2π`.
#[cfg(test)]
fn build_sun_and_moon_mesh(
    cam_pos: [f32; 3],
    celestial_angle: f32,
    moon_phase: u8,
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    build_sun_and_moon_mesh_with_alpha(cam_pos, celestial_angle, moon_phase, 1.0, verts, indices);
}

/// Exact vanilla 1.8.9 `RenderGlobal.renderSkyEnd()` 6-face End dimension skybox cube.
///
/// Centered on `cam_pos` with radius `100.0` (`200×200×200` cube), tiled `16×16` UVs for
/// `textures/environment/end_sky.png`, and vanilla dark-violet tint `(40 / 255 = 0x28 / 255 ≈ 0.157)`.
/// Emits `24` vertices (`6` CCW inward-facing quads) and `36` indices.
pub fn build_end_skybox_mesh(
    cam_pos: [f32; 3],
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    let r = CELESTIAL_SPHERE_RADIUS;
    let t = END_SKY_UV_TILE;
    let color = [END_SKY_TINT, END_SKY_TINT, END_SKY_TINT, 1.0];

    let x0 = cam_pos[0] - r;
    let x1 = cam_pos[0] + r;
    let y0 = cam_pos[1] - r;
    let y1 = cam_pos[1] + r;
    let z0 = cam_pos[2] - r;
    let z1 = cam_pos[2] + r;

    verts.reserve(24);
    indices.reserve(36);

    // All 6 faces wound CCW when viewed from `cam_pos` inside the cube (normals point inward).
    let faces: [[([f32; 3], [f32; 2]); 4]; 6] = [
        // Down (-Y face, normal +Y)
        [
            ([x0, y0, z1], [0.0, t]),
            ([x1, y0, z1], [t, t]),
            ([x1, y0, z0], [t, 0.0]),
            ([x0, y0, z0], [0.0, 0.0]),
        ],
        // Up (+Y face, normal -Y)
        [
            ([x0, y1, z0], [0.0, 0.0]),
            ([x1, y1, z0], [t, 0.0]),
            ([x1, y1, z1], [t, t]),
            ([x0, y1, z1], [0.0, t]),
        ],
        // North (-Z face, normal +Z)
        [
            ([x0, y0, z0], [0.0, t]),
            ([x1, y0, z0], [t, t]),
            ([x1, y1, z0], [t, 0.0]),
            ([x0, y1, z0], [0.0, 0.0]),
        ],
        // South (+Z face, normal -Z)
        [
            ([x1, y0, z1], [0.0, t]),
            ([x0, y0, z1], [t, t]),
            ([x0, y1, z1], [t, 0.0]),
            ([x1, y1, z1], [0.0, 0.0]),
        ],
        // West (-X face, normal +X)
        [
            ([x0, y0, z1], [0.0, t]),
            ([x0, y0, z0], [t, t]),
            ([x0, y1, z0], [t, 0.0]),
            ([x0, y1, z1], [0.0, 0.0]),
        ],
        // East (+X face, normal -X)
        [
            ([x1, y0, z0], [0.0, t]),
            ([x1, y0, z1], [t, t]),
            ([x1, y1, z1], [t, 0.0]),
            ([x1, y1, z0], [0.0, 0.0]),
        ],
    ];

    for corners in faces {
        push_quad(verts, indices, corners, color);
    }
}

/// Vanilla 1.8.9 `RenderGlobal.renderSky` upper sky dome (`+90°` zenith down to `0°` horizon)
/// centered around `cam_pos` on the `100.0`-block celestial sphere.
///
/// Use together with [`build_sky_void_hemisphere_mesh`] so the renderer can draw in exact vanilla
/// `RenderGlobal.renderSky` order:
/// 1. [`build_sky_upper_dome_mesh`] (+ [`build_sunset_fan_mesh`])
/// 2. Sun, Moon, and Stars
/// 3. [`build_sky_void_hemisphere_mesh`] (cleanly clipping celestials below the horizon)
///
/// Emits `33` vertices (`1` zenith apex + `2` rings of `16` segments) and `144` CCW inward-facing
/// triangle indices.
pub fn build_sky_upper_dome_mesh(
    cam_pos: [f32; 3],
    sky: &SkyColors,
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    const SEGMENTS: usize = 16;
    let r = CELESTIAL_SPHERE_RADIUS;
    let [cx, cy, cz] = cam_pos;

    let zenith_col = [sky.sky_rgb[0], sky.sky_rgb[1], sky.sky_rgb[2], 1.0];
    let upper_mid_col = [
        sky.sky_rgb[0] * 0.75 + sky.fog_rgb[0] * 0.25,
        sky.sky_rgb[1] * 0.75 + sky.fog_rgb[1] * 0.25,
        sky.sky_rgb[2] * 0.75 + sky.fog_rgb[2] * 0.25,
        1.0,
    ];
    let horizon_col = [sky.fog_rgb[0], sky.fog_rgb[1], sky.fog_rgb[2], 1.0];

    let base = verts.len() as u32;
    verts.reserve(1 + 2 * SEGMENTS);
    indices.reserve(SEGMENTS * 9);

    // 0: Zenith apex (+Y)
    verts.push(ParticleVertex {
        pos: [cx, cy + r, cz],
        uv: [0.5, 0.0],
        color: zenith_col,
    });

    let ring_lut = sky_ring_16_sin_cos();
    let (sin_30, cos_30) = sky_elev_30_sin_cos();
    let ring_specs: [(f32, f32, [f32; 4], f32); 2] = [
        (sin_30, cos_30, upper_mid_col, 0.25),
        (0.0_f32, 1.0_f32, horizon_col, 0.5),
    ];
    for (sin_e, cos_e, col, v_coord) in ring_specs {
        let ring_r = r * cos_e;
        let ring_y = cy + r * sin_e;
        for (i, &(sin_t, cos_t)) in ring_lut.iter().enumerate() {
            verts.push(ParticleVertex {
                pos: [cx + ring_r * cos_t, ring_y, cz + ring_r * sin_t],
                uv: [(i as f32) * (1.0 / 16.0), v_coord],
                color: col,
            });
        }
    }

    let seg = SEGMENTS as u32;
    let ring0 = base + 1;
    let ring1 = ring0 + seg;

    // Upper cap: zenith -> ring0 (CCW inward)
    for i in 0..seg {
        let next = (i + 1) % seg;
        indices.extend_from_slice(&[base, ring0 + i, ring0 + next]);
    }
    // Upper band: ring0 -> ring1 (horizon) (CCW inward)
    for i in 0..seg {
        let next = (i + 1) % seg;
        indices.extend_from_slice(&[
            ring0 + i,
            ring1 + i,
            ring1 + next,
            ring0 + i,
            ring1 + next,
            ring0 + next,
        ]);
    }
}

/// Vanilla 1.8.9 `RenderGlobal.renderSky` post-celestial lower void hemisphere (`glSkyList2`,
/// translated by `-(cam_y - horizon_y)`) and sub-horizon pure-black void plane/curtain
/// (`RenderGlobal.java:1126-1180`).
///
/// Drawn **AFTER** Sun, Moon, and Stars so celestials are cleanly clipped at `horizon_y`
/// (`63.0` default Overworld, `0.0` Superflat):
/// - When `cam_pos[1] >= horizon_y`: emits the horizon-depressed lower void hemisphere
///   (`elev_rim = atan2(-(cam_y - horizon_y), 384.0)`, matching vanilla `glSkyList2`'s `384`-block
///   horizontal span translated by `-(cam_y - horizon_y)`), blending smoothly from `sky.fog_rgb`
///   at the rim into vanilla's dark void tint `(sky.r * 0.2 + 0.04, sky.g * 0.2 + 0.04,
///   sky.b * 0.6 + 0.1)` and deeper nadir.
/// - When `cam_pos[1] < horizon_y`: emits the pure-black (`[0, 0, 0, 1]`) sub-horizon void plane
///   (`glSkyList2` translated `+12.0` -> `y_rel = -4.0`) and rising deep-void curtain
///   (`-(d0 + 65.0)` from `RenderGlobal.java:1144-1167`).
///
/// Emits `33` vertices and `144` CCW inward-facing triangle indices on the `100.0`-block sphere.
pub fn build_sky_void_hemisphere_mesh(
    cam_pos: [f32; 3],
    sky: &SkyColors,
    horizon_y: f32,
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    const SEGMENTS: usize = 16;
    const VANILLA_SKY_PLANE_RADIUS: f32 = 384.0;
    let r = CELESTIAL_SPHERE_RADIUS;
    let [cx, cy, cz] = cam_pos;
    let d0 = cy - horizon_y;

    let (elev_rim, rim_col, mid_col, nadir_col) = if d0 < 0.0 {
        // Exact `RenderGlobal.java:1128-1168`: pure-black sub-horizon plane (`y_rel = -4.0`
        // across 384 blocks) + rising black void box wall (`y = -(d0 + 65.0)` when deep below world).
        let plane_elev = (-4.0_f32).atan2(VANILLA_SKY_PLANE_RADIUS);
        let box_top = -(d0 + 65.0);
        let rim = box_top.atan2(1.0).max(plane_elev);
        let black = [0.0_f32, 0.0, 0.0, 1.0];
        (rim, black, black, black)
    } else {
        // Exact `RenderGlobal.java:1170-1179`: dark lower void hemisphere shifted down by
        // `-(camY - horizon)`.
        let rim = (-d0).atan2(VANILLA_SKY_PLANE_RADIUS);
        let horizon_col = [sky.fog_rgb[0], sky.fog_rgb[1], sky.fog_rgb[2], 1.0];
        let void_r = (sky.sky_rgb[0] * 0.2 + 0.04).clamp(0.0, 1.0);
        let void_g = (sky.sky_rgb[1] * 0.2 + 0.04).clamp(0.0, 1.0);
        let void_b = (sky.sky_rgb[2] * 0.6 + 0.1).clamp(0.0, 1.0);
        let lower_mid_col = [void_r, void_g, void_b, 1.0];
        let nadir = [void_r * 0.25, void_g * 0.25, void_b * 0.25, 1.0];
        (rim, horizon_col, lower_mid_col, nadir)
    };

    let elev_mid = elev_rim + (-std::f32::consts::FRAC_PI_2 - elev_rim) * (20.0 / 90.0);

    let base = verts.len() as u32;
    verts.reserve(1 + 2 * SEGMENTS);
    indices.reserve(SEGMENTS * 9);

    let ring_lut = sky_ring_16_sin_cos();
    let ring_specs: [(f32, [f32; 4], f32); 2] = [
        (elev_rim, rim_col, 0.5),
        (elev_mid, mid_col, 0.75),
    ];
    for (elev, col, v_coord) in ring_specs {
        let (sin_e, cos_e) = elev.sin_cos();
        let ring_r = r * cos_e;
        let ring_y = cy + r * sin_e;
        for (i, &(sin_t, cos_t)) in ring_lut.iter().enumerate() {
            verts.push(ParticleVertex {
                pos: [cx + ring_r * cos_t, ring_y, cz + ring_r * sin_t],
                uv: [(i as f32) * (1.0 / 16.0), v_coord],
                color: col,
            });
        }
    }

    // Last vertex: Nadir apex (-Y)
    let nadir_idx = base + (2 * SEGMENTS) as u32;
    verts.push(ParticleVertex {
        pos: [cx, cy - r, cz],
        uv: [0.5, 1.0],
        color: nadir_col,
    });

    let seg = SEGMENTS as u32;
    let ring0 = base;
    let ring1 = ring0 + seg;

    // Lower band: rim ring -> void mid ring (CCW inward)
    for i in 0..seg {
        let next = (i + 1) % seg;
        indices.extend_from_slice(&[
            ring0 + i,
            ring1 + i,
            ring1 + next,
            ring0 + i,
            ring1 + next,
            ring0 + next,
        ]);
    }
    // Lower void cap: nadir -> void mid ring reversed (CCW inward)
    for i in 0..seg {
        let next = (i + 1) % seg;
        indices.extend_from_slice(&[nadir_idx, ring1 + next, ring1 + i]);
    }
}

/// Exact 1.8.9 `RenderGlobal.renderSky` sunrise/sunset horizon glow triangle fan.
///
/// Emits nothing when [`calc_sunrise_sunset_colors`] returns `None` (full day or deep night).
/// Otherwise appends 18 [`ParticleVertex`] entries (1 apex at distance `100.0` toward East `+X`
/// at sunrise or West `-X` at sunset, plus 17 rim vertices `0..=16` fading to alpha `0.0`) and
/// 48 `u32` CCW inward-facing triangle indices (`16` fan triangles).
pub fn build_sunset_fan_mesh(
    cam_pos: [f32; 3],
    celestial_angle: f32,
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    let Some([r, g, b, alpha]) = calc_sunrise_sunset_colors(celestial_angle) else {
        return;
    };

    // Exact `RenderGlobal.renderSky` rotation stack:
    //   GlStateManager.rotate(90.0F, 1, 0, 0);
    //   GlStateManager.rotate(sin(celestial_angle * 2π) < 0 ? 180.0F : 0.0F, 0, 0, 1);
    //   GlStateManager.rotate(90.0F, 0, 0, 1);
    // Sunset (sin >= 0): (x, y, z) -> (-y, -z,  x) -> apex (-100, 0, 0) West.
    // Sunrise (sin < 0): (x, y, z) -> ( y, -z, -x) -> apex (+100, 0, 0) East.
    let is_sunrise = (celestial_angle * TAU).sin() < 0.0;
    let transform = |lx: f32, ly: f32, lz: f32| -> [f32; 3] {
        let (wx, wy, wz) = if is_sunrise {
            (ly, -lz, -lx)
        } else {
            (-ly, -lz, lx)
        };
        [cam_pos[0] + wx, cam_pos[1] + wy, cam_pos[2] + wz]
    };

    const SEGMENTS: usize = 16;
    let base = verts.len() as u32;
    verts.reserve(SEGMENTS + 2);
    indices.reserve(SEGMENTS * 3);

    // Center apex vertex `(0.0, 100.0, 0.0)` with full sunrise/sunset glow alpha.
    verts.push(ParticleVertex {
        pos: transform(0.0, CELESTIAL_SPHERE_RADIUS, 0.0),
        uv: [0.5, 0.5],
        color: [r, g, b, alpha],
    });

    // 17 rim vertices `i = 0..=16` fading smoothly to alpha `0.0`.
    let ring_lut = sky_ring_16_sin_cos();
    let rim_color = [r, g, b, 0.0];
    for i in 0..=SEGMENTS {
        let (sin_t, cos_t) = if i < SEGMENTS {
            ring_lut[i]
        } else {
            TAU.sin_cos()
        };
        let lx = sin_t * 120.0;
        let ly = cos_t * 120.0;
        let lz = -cos_t * 40.0 * alpha;
        verts.push(ParticleVertex {
            pos: transform(lx, ly, lz),
            uv: [0.5 + sin_t * 0.5, 0.5 + cos_t * 0.5],
            color: rim_color,
        });
    }

    // Triangle fan converted to triangle list (CCW inward-facing as seen from camera).
    for i in 0..SEGMENTS as u32 {
        indices.extend_from_slice(&[base, base + 1 + i, base + 2 + i]);
    }
}

/// Computes the base 1.8.9 cloud RGB color (`World.getCloudColour`) from [`SkyColors`].
///
/// At clear noon this returns `[1.0, 1.0, 1.0]`; at midnight it returns `[0.1, 0.1, 0.15]`;
/// during rain it desaturates and darkens toward overcast gray (both day and night).
#[cfg(test)]
fn cloud_color_from_sky(sky: &SkyColors) -> [f32; 3] {
    let cos_a = (sky.celestial_angle * TAU).cos();

    // Recover rain strength from `World.getSunBrightness` (day/twilight) or
    // `RenderGlobal` rain-attenuated `World.getStarBrightness` (night/twilight).
    let clear_sun_f = (cos_a * 2.0 + 0.2).clamp(0.0, 1.0);
    let actual_sun_f = ((sky.sun_brightness - 0.2) / 0.8).clamp(0.0, 1.0);
    let clear_star = {
        let sf = (1.0 - (cos_a * 2.0 + 0.25)).clamp(0.0, 1.0);
        sf * sf * 0.5
    };
    let rain_est = if clear_sun_f > 1e-4 {
        ((1.0 - actual_sun_f / clear_sun_f) * (16.0 / 5.0)).clamp(0.0, 1.0)
    } else if clear_star > 1e-4 {
        (1.0 - sky.star_brightness / clear_star).clamp(0.0, 1.0)
    } else {
        0.0
    };

    get_cloud_colour(sky.celestial_angle, rain_est, 0.0)
}

/// Deterministic 256x256 periodic blocky cloud occupancy mask (classic 1.8.9 puffy cloud clusters).
#[cfg(test)]
fn is_cloud_cell(cell_x: i32, cell_z: i32) -> bool {
    let x = cell_x.rem_euclid(CLOUD_GRID_PERIOD) as f32;
    let z = cell_z.rem_euclid(CLOUD_GRID_PERIOD) as f32;

    // Two-octave periodic smooth value noise producing ~35% coverage blocky cloud formations.
    let n1 = periodic_value_noise(x / 8.0, z / 8.0, CLOUD_GRID_PERIOD / 8, 0x189A_C10D);
    let n2 = periodic_value_noise(x / 4.0, z / 4.0, CLOUD_GRID_PERIOD / 4, 0x5EED_C10D);
    let combined = n1 * 0.70 + n2 * 0.30;
    combined > 0.54
}

/// Smooth periodic 2D value noise in `[0.0, 1.0]` with integer wrap period `period`.
#[cfg(test)]
fn periodic_value_noise(x: f32, z: f32, period: i32, salt: u32) -> f32 {
    let ix = x.floor() as i32;
    let iz = z.floor() as i32;
    let fx = x - ix as f32;
    let fz = z - iz as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uz = fz * fz * (3.0 - 2.0 * fz);

    let x0 = ix.rem_euclid(period) as u32;
    let x1 = (ix + 1).rem_euclid(period) as u32;
    let z0 = iz.rem_euclid(period) as u32;
    let z1 = (iz + 1).rem_euclid(period) as u32;

    let c00 = cloud_lattice_hash(x0, z0, salt);
    let c10 = cloud_lattice_hash(x1, z0, salt);
    let c01 = cloud_lattice_hash(x0, z1, salt);
    let c11 = cloud_lattice_hash(x1, z1, salt);

    let nx0 = c00 + (c10 - c00) * ux;
    let nx1 = c01 + (c11 - c01) * ux;
    nx0 + (nx1 - nx0) * uz
}

#[cfg(test)]
#[inline]
fn cloud_lattice_hash(x: u32, z: u32, salt: u32) -> f32 {
    let mut h = x
        .wrapping_mul(0x27D4_EB2D)
        .wrapping_add(z.wrapping_mul(0x1656_67B1))
        ^ salt;
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    (h >> 8) as f32 * (1.0 / ((1u32 << 24) as f32))
}

/// Appends classic 1.8.9 scrolling 3D blocky clouds at `y = 128.0..132.0` (`4.0`-block thick
/// translucent boxes) around `cam_pos` into `verts` and `indices`.
///
/// Clouds scroll smoothly westward (`-X`) at `world_ticks * 0.03` blocks, cull interior faces
/// between neighboring cloud cells, sample a solid opaque white texel UV of `clouds.png` so
/// fast fallback clouds never suffer transparent alpha holes, and apply directional cloud shading:
/// - Top (`+Y`): `1.0 × base`, alpha `0.8`
/// - North/South (`±Z`): `0.9 × base`, alpha `0.8`
/// - East/West (`±X`): `0.8 × base`, alpha `0.8`
/// - Bottom (`-Y`): `0.7 × base`, alpha `0.8`
#[cfg(test)]
fn build_clouds_mesh(
    cam_pos: [f32; 3],
    world_ticks: f32,
    sky: &SkyColors,
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    let base_rgb = cloud_color_from_sky(sky);
    let alpha = 0.8_f32;
    let col_top = [base_rgb[0], base_rgb[1], base_rgb[2], alpha];
    let col_x = [
        base_rgb[0] * 0.9,
        base_rgb[1] * 0.9,
        base_rgb[2] * 0.9,
        alpha,
    ];
    let col_z = [
        base_rgb[0] * 0.8,
        base_rgb[1] * 0.8,
        base_rgb[2] * 0.8,
        alpha,
    ];
    let col_bottom = [
        base_rgb[0] * 0.7,
        base_rgb[1] * 0.7,
        base_rgb[2] * 0.7,
        alpha,
    ];

    let scroll_x = (world_ticks as f64) * (CLOUD_SCROLL_SPEED as f64);
    let cell_size = CLOUD_CELL_SIZE as f64;
    let sample_x = ((cam_pos[0] as f64) + scroll_x) / cell_size;
    let sample_z = (cam_pos[2] as f64) / cell_size;

    let center_gx = sample_x.floor() as i32;
    let center_gz = sample_z.floor() as i32;
    let frac_x = (sample_x - center_gx as f64) as f32;
    let frac_z = (sample_z - center_gz as f64) as f32;

    let y0 = CLOUD_HEIGHT;
    let y1 = CLOUD_HEIGHT + CLOUD_THICKNESS;
    let uv = FALLBACK_CLOUD_SOLID_UV;

    let radius = CLOUD_GRID_RADIUS;
    for rz in -radius..=radius {
        let gz = center_gz.wrapping_add(rz);
        let z0 = cam_pos[2] + (rz as f32 - frac_z) * CLOUD_CELL_SIZE;
        let z1 = z0 + CLOUD_CELL_SIZE;

        for rx in -radius..=radius {
            let gx = center_gx.wrapping_add(rx);
            if !is_cloud_cell(gx, gz) {
                continue;
            }

            let x0 = cam_pos[0] + (rx as f32 - frac_x) * CLOUD_CELL_SIZE;
            let x1 = x0 + CLOUD_CELL_SIZE;

            // Bottom face (-Y)
            push_quad(
                verts,
                indices,
                [
                    ([x0, y0, z0], uv),
                    ([x1, y0, z0], uv),
                    ([x1, y0, z1], uv),
                    ([x0, y0, z1], uv),
                ],
                col_bottom,
            );

            // Top face (+Y)
            push_quad(
                verts,
                indices,
                [
                    ([x0, y1, z1], uv),
                    ([x1, y1, z1], uv),
                    ([x1, y1, z0], uv),
                    ([x0, y1, z0], uv),
                ],
                col_top,
            );

            // West face (-X)
            if !is_cloud_cell(gx.wrapping_sub(1), gz) {
                push_quad(
                    verts,
                    indices,
                    [
                        ([x0, y0, z0], uv),
                        ([x0, y0, z1], uv),
                        ([x0, y1, z1], uv),
                        ([x0, y1, z0], uv),
                    ],
                    col_x,
                );
            }

            // East face (+X)
            if !is_cloud_cell(gx.wrapping_add(1), gz) {
                push_quad(
                    verts,
                    indices,
                    [
                        ([x1, y0, z1], uv),
                        ([x1, y0, z0], uv),
                        ([x1, y1, z0], uv),
                        ([x1, y1, z1], uv),
                    ],
                    col_x,
                );
            }

            // North face (-Z)
            if !is_cloud_cell(gx, gz.wrapping_sub(1)) {
                push_quad(
                    verts,
                    indices,
                    [
                        ([x1, y0, z0], uv),
                        ([x0, y0, z0], uv),
                        ([x0, y1, z0], uv),
                        ([x1, y1, z0], uv),
                    ],
                    col_z,
                );
            }

            // South face (+Z)
            if !is_cloud_cell(gx, gz.wrapping_add(1)) {
                push_quad(
                    verts,
                    indices,
                    [
                        ([x0, y0, z1], uv),
                        ([x1, y0, z1], uv),
                        ([x1, y1, z1], uv),
                        ([x0, y1, z1], uv),
                    ],
                    col_z,
                );
            }
        }
    }
}

/// Exact vanilla 1.8.9 `RenderGlobal.renderClouds` Fast-mode flat cloud sheet at `y = 128.33`
/// tiled directly across `textures/environment/clouds.png` scrolling West (`-X`), with custom RGB.
pub fn build_fast_clouds_mesh_colored(
    cam_pos: [f32; 3],
    world_ticks: f32,
    base_rgb: [f32; 3],
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    let col = [base_rgb[0], base_rgb[1], base_rgb[2], 0.8_f32];
    let uv_scale = 4.882_812_5e-4_f32; // 1.0 / 2048.0
    let mut sx = (cam_pos[0] as f64) + (world_ticks as f64) * 0.029_999_999_329_447_746;
    // Exact `RenderGlobal.renderClouds` (`RenderGlobal.java:1219`): Fast clouds have NO +0.33 Z offset.
    let mut sz = cam_pos[2] as f64;
    sx -= (sx / 2048.0).floor() * 2048.0;
    sz -= (sz / 2048.0).floor() * 2048.0;
    let u_off = (sx as f32) * uv_scale;
    let v_off = (sz as f32) * uv_scale;
    let y = CLOUD_HEIGHT + 0.33;

    for gx in (-256..256_i32).step_by(32) {
        let fx0 = gx as f32;
        let fx1 = (gx + 32) as f32;
        let wx0 = cam_pos[0] + fx0;
        let wx1 = cam_pos[0] + fx1;
        let u0 = fx0 * uv_scale + u_off;
        let u1 = fx1 * uv_scale + u_off;
        for gz in (-256..256_i32).step_by(32) {
            let fz0 = gz as f32;
            let fz1 = (gz + 32) as f32;
            let wz0 = cam_pos[2] + fz0;
            let wz1 = cam_pos[2] + fz1;
            let v0 = fz0 * uv_scale + v_off;
            let v1 = fz1 * uv_scale + v_off;
            push_quad(
                verts,
                indices,
                [
                    ([wx0, y, wz1], [u0, v1]),
                    ([wx1, y, wz1], [u1, v1]),
                    ([wx1, y, wz0], [u1, v0]),
                    ([wx0, y, wz0], [u0, v0]),
                ],
                col,
            );
        }
    }
}

/// Exact 1.8.9 `RenderGlobal.renderCloudsFancy` 8×8-tile textured cloud geometry for direct
/// binding to vanilla `textures/environment/clouds.png` (256×256 repeating alpha texture).
///
/// Emits the exact vanilla 8×8-cell chunks over `tx, tz ∈ -3..=4` (`12.0` blocks per cell,
/// `4.0` blocks thick at `y = 128.33`), with `0.00390625` (`1/256`) UV scaling, `+0.5`-texel
/// side-face sampling, `9.765625e-4` anti-z-fighting insets, camera-relative face culling, and
/// directional shading (`1.0` top, `0.8` `±X`, `0.9` `±Z`, `0.7` bottom, alpha `0.8`).
#[cfg(test)]
fn build_clouds_fancy_mesh(
    cam_pos: [f32; 3],
    world_ticks: f32,
    sky: &SkyColors,
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    let base_rgb = cloud_color_from_sky(sky);
    let alpha = 0.8_f32;
    let col_top = [base_rgb[0], base_rgb[1], base_rgb[2], alpha];
    let col_x = [
        base_rgb[0] * 0.9,
        base_rgb[1] * 0.9,
        base_rgb[2] * 0.9,
        alpha,
    ];
    let col_z = [
        base_rgb[0] * 0.8,
        base_rgb[1] * 0.8,
        base_rgb[2] * 0.8,
        alpha,
    ];
    let col_bottom = [
        base_rgb[0] * 0.7,
        base_rgb[1] * 0.7,
        base_rgb[2] * 0.7,
        alpha,
    ];

    let mut d1 = ((cam_pos[0] as f64) + (world_ticks as f64) * 0.029_999_999_329_447_746) / 12.0;
    let mut d2 = (cam_pos[2] as f64) / 12.0 + 0.330_000_013_113_021_85;
    d1 -= (d1 / 2048.0).floor() * 2048.0;
    d2 -= (d2 / 2048.0).floor() * 2048.0;

    let y_rel = CLOUD_HEIGHT - cam_pos[1] + 0.33;
    let y0 = CLOUD_HEIGHT + 0.33;
    let inset = 9.765_625e-4_f32;
    let y1_top = y0 + CLOUD_THICKNESS - inset;
    let y1_side = y0 + CLOUD_THICKNESS;

    let uv_scale = 0.003_906_25_f32; // 1.0 / 256.0
    let floor_d1 = d1.floor();
    let floor_d2 = d2.floor();
    let u_base = (floor_d1 as f32) * uv_scale;
    let v_base = (floor_d2 as f32) * uv_scale;
    let frac_x = (d1 - floor_d1) as f32;
    let frac_z = (d2 - floor_d2) as f32;

    for tx in -3..=4_i32 {
        for tz in -3..=4_i32 {
            let cell_x = (tx * 8) as f32;
            let cell_z = (tz * 8) as f32;
            let rx = cell_x - frac_x;
            let rz = cell_z - frac_z;

            let wx0 = cam_pos[0] + rx * CLOUD_CELL_SIZE;
            let wx8 = cam_pos[0] + (rx + 8.0) * CLOUD_CELL_SIZE;
            let wz0 = cam_pos[2] + rz * CLOUD_CELL_SIZE;
            let wz8 = cam_pos[2] + (rz + 8.0) * CLOUD_CELL_SIZE;

            let u0 = cell_x * uv_scale + u_base;
            let u8 = (cell_x + 8.0) * uv_scale + u_base;
            let v0 = cell_z * uv_scale + v_base;
            let v8 = (cell_z + 8.0) * uv_scale + v_base;

            // Bottom face (-Y) when camera is below or inside cloud layer (`y_rel > -5.0`).
            if y_rel > -5.0 {
                push_quad(
                    verts,
                    indices,
                    [
                        ([wx0, y0, wz8], [u0, v8]),
                        ([wx8, y0, wz8], [u8, v8]),
                        ([wx8, y0, wz0], [u8, v0]),
                        ([wx0, y0, wz0], [u0, v0]),
                    ],
                    col_bottom,
                );
            }

            // Top face (+Y) when camera is above or inside cloud layer (`y_rel <= 5.0`).
            if y_rel <= 5.0 {
                push_quad(
                    verts,
                    indices,
                    [
                        ([wx0, y1_top, wz8], [u0, v8]),
                        ([wx8, y1_top, wz8], [u8, v8]),
                        ([wx8, y1_top, wz0], [u8, v0]),
                        ([wx0, y1_top, wz0], [u0, v0]),
                    ],
                    col_top,
                );
            }

            // West faces (-X) for tiles at or east of camera (`tx > -1`).
            if tx > -1 {
                for s in 0..8 {
                    let sf = s as f32;
                    let wx = cam_pos[0] + (rx + sf) * CLOUD_CELL_SIZE;
                    let u_mid = (cell_x + sf + 0.5) * uv_scale + u_base;
                    push_quad(
                        verts,
                        indices,
                        [
                            ([wx, y0, wz8], [u_mid, v8]),
                            ([wx, y1_side, wz8], [u_mid, v8]),
                            ([wx, y1_side, wz0], [u_mid, v0]),
                            ([wx, y0, wz0], [u_mid, v0]),
                        ],
                        col_x,
                    );
                }
            }

            // East faces (+X) for tiles at or west of camera (`tx <= 1`).
            if tx <= 1 {
                for s in 0..8 {
                    let sf = s as f32;
                    let wx = cam_pos[0] + (rx + sf + 1.0 - inset) * CLOUD_CELL_SIZE;
                    let u_mid = (cell_x + sf + 0.5) * uv_scale + u_base;
                    push_quad(
                        verts,
                        indices,
                        [
                            ([wx, y0, wz8], [u_mid, v8]),
                            ([wx, y1_side, wz8], [u_mid, v8]),
                            ([wx, y1_side, wz0], [u_mid, v0]),
                            ([wx, y0, wz0], [u_mid, v0]),
                        ],
                        col_x,
                    );
                }
            }

            // North faces (-Z) for tiles at or south of camera (`tz > -1`).
            if tz > -1 {
                for s in 0..8 {
                    let sf = s as f32;
                    let wz = cam_pos[2] + (rz + sf) * CLOUD_CELL_SIZE;
                    let v_mid = (cell_z + sf + 0.5) * uv_scale + v_base;
                    push_quad(
                        verts,
                        indices,
                        [
                            ([wx0, y1_side, wz], [u0, v_mid]),
                            ([wx8, y1_side, wz], [u8, v_mid]),
                            ([wx8, y0, wz], [u8, v_mid]),
                            ([wx0, y0, wz], [u0, v_mid]),
                        ],
                        col_z,
                    );
                }
            }

            // South faces (+Z) for tiles at or north of camera (`tz <= 1`).
            if tz <= 1 {
                for s in 0..8 {
                    let sf = s as f32;
                    let wz = cam_pos[2] + (rz + sf + 1.0 - inset) * CLOUD_CELL_SIZE;
                    let v_mid = (cell_z + sf + 0.5) * uv_scale + v_base;
                    push_quad(
                        verts,
                        indices,
                        [
                            ([wx0, y1_side, wz], [u0, v_mid]),
                            ([wx8, y1_side, wz], [u8, v_mid]),
                            ([wx8, y0, wz], [u8, v_mid]),
                            ([wx0, y0, wz], [u0, v_mid]),
                        ],
                        col_z,
                    );
                }
            }
        }
    }
}

/// Half-span in cloud cells (`±24` cells = `±288` blocks) sampled by [`build_fancy_clouds_mesh`].
pub const FANCY_CLOUD_CELL_RADIUS: i32 = 24;

/// Builds exact vanilla 1.8.9 `RenderGlobal.renderCloudsFancy` 3D volumetric cloud geometry by
/// sampling opaque (`alpha > 128`) pixels directly from `clouds.png` around `(cam_x, cam_z)`.
///
/// - Samples `±24` cloud cells of `12 × 4 × 12` blocks around the camera, drifting smoothly **West
///   (`-X`)** at `time_ticks * 0.03` blocks (matching `RenderGlobal.renderCloudsFancy`).
/// - Emits 4-block-thick boxes spanning `cloud_y..=cloud_y + 4.0` with interior neighbor face
///   culling on `±X` and `±Z` so adjacent cloud cells share zero hidden walls.
/// - Applies directional vanilla cloud shading (`+Y = 1.0`, `±X = 0.9`, `±Z = 0.8`, `-Y = 0.7`,
///   `alpha = 0.8`) multiplied by `rgb` (time-of-day / rain cloud tint); `clouds.png` texel RGB is
///   sampled once in `sky_tex.wgsl` without pre-multiplying vertex colors.
/// - Safely returns an empty `(Vec::new(), Vec::new())` when `cloud_rgba` is empty or invalid.
/// Computes the integer `(wrapped_gx, wrapped_gz)` cloud texture grid cell, the base camera
/// coordinates `(base_cam_x, base_cam_z)` to pass into [`build_fancy_clouds_mesh`] with
/// `time_ticks = 0.0, rgb = [1.0, 1.0, 1.0]`, and the exact smooth world-space translation offset
/// `[offset_x, 0.0, offset_z]` for GPU-cached 3D Fancy Clouds.
///
/// Because the cloud pattern tiles modulo `(cloud_w, cloud_h)`, caching on `(wrapped_gx, wrapped_gz)`
/// keeps all vertex coordinates tightly bounded near origin (full `f32` precision even at ±30M blocks)
/// and rebuilds geometry only once every 12 blocks walked or ~20 seconds of drift.
/// Computes the integer `(wrapped_gx, wrapped_gz)` 32-block Fast-cloud grid cell, the base camera
/// coordinates `(base_x, base_z)` to pass into [`build_fast_clouds_mesh_colored`] with
/// `world_ticks = 0.0, base_rgb = [1.0, 1.0, 1.0]`, and the exact smooth world-space translation
/// offset `[offset_x, 0.0, offset_z]` for GPU-cached 2D Fast Clouds.
///
/// Rebuilds Fast Cloud geometry at most once every 32 blocks walked or ~53 seconds of cloud drift,
/// while preserving bit-exact vanilla `clouds.png` UV alignment across arbitrary coordinates.
#[inline]
pub fn fast_cloud_grid_coords(
    cam_x: f64,
    cam_z: f64,
    world_ticks: f64,
) -> (i32, i32, f32, f32, [f32; 3]) {
    const FAST_CELL: f64 = 32.0; // 2048.0 / 32.0 == 64 cells per repeating texture period
    let scroll_x = world_ticks * 0.029_999_999_329_447_746;
    let sample_x = (cam_x + scroll_x) / FAST_CELL;
    let sample_z = cam_z / FAST_CELL;
    let center_gx = sample_x.round() as i32;
    let center_gz = sample_z.round() as i32;
    let wrapped_gx = center_gx.rem_euclid(64);
    let wrapped_gz = center_gz.rem_euclid(64);
    let base_x = (wrapped_gx as f64) * FAST_CELL;
    let base_z = (wrapped_gz as f64) * FAST_CELL;
    let offset_x = ((center_gx as f64) * FAST_CELL - scroll_x - base_x) as f32;
    let offset_z = ((center_gz as f64) * FAST_CELL - base_z) as f32;
    (
        wrapped_gx,
        wrapped_gz,
        base_x as f32,
        base_z as f32,
        [offset_x, 0.0, offset_z],
    )
}

#[inline]
pub fn fancy_cloud_grid_coords(
    cam_x: f64,
    cam_z: f64,
    time_ticks: f64,
    cloud_w: u32,
    cloud_h: u32,
) -> (i32, i32, f64, f64, [f32; 3]) {
    let cell_size_f64 = CLOUD_CELL_SIZE as f64;
    let scroll_x = time_ticks * (CLOUD_SCROLL_SPEED as f64);
    let sample_x = (cam_x + scroll_x) / cell_size_f64;
    let sample_z = cam_z / cell_size_f64 + 0.330_000_013_113_021_85;
    let center_gx = sample_x.floor() as i32;
    let center_gz = sample_z.floor() as i32;
    let frac_x = sample_x - center_gx as f64;
    let frac_z = sample_z - center_gz as f64;
    let wrapped_gx = if cloud_w > 0 {
        center_gx.rem_euclid(cloud_w as i32)
    } else {
        center_gx
    };
    let wrapped_gz = if cloud_h > 0 {
        center_gz.rem_euclid(cloud_h as i32)
    } else {
        center_gz
    };
    // Small +1e-6 bias prevents `floor(wrapped - 1e-16)` underflow while canceling cleanly in `base - frac`.
    let base_cam_x = (wrapped_gx as f64 + 1e-6) * cell_size_f64;
    let base_cam_z = (wrapped_gz as f64 - 0.330_000_013_113_021_85 + 1e-6) * cell_size_f64;
    let origin_x = (wrapped_gx as f64) * cell_size_f64;
    let origin_z = (wrapped_gz as f64 - 0.330_000_013_113_021_85) * cell_size_f64;
    let offset_x = ((cam_x - frac_x * cell_size_f64) - origin_x) as f32;
    let offset_z = ((cam_z - frac_z * cell_size_f64) - origin_z) as f32;
    (wrapped_gx, wrapped_gz, base_cam_x, base_cam_z, [offset_x, 0.0, offset_z])
}

#[allow(clippy::too_many_arguments)]
fn build_fancy_clouds_mesh_grid(
    cloud_rgba: &[u8],
    cloud_w: u32,
    cloud_h: u32,
    center_gx: i32,
    center_gz: i32,
    base_x: f32,
    base_z: f32,
    cloud_y: f32,
    rgb: [f32; 3],
) -> (Vec<ParticleVertex>, Vec<u32>) {
    let expected_bytes = (cloud_w as usize)
        .saturating_mul(cloud_h as usize)
        .saturating_mul(4);
    if cloud_rgba.is_empty() || cloud_w == 0 || cloud_h == 0 || cloud_rgba.len() < expected_bytes {
        return (Vec::new(), Vec::new());
    }

    let cw_i = cloud_w as i32;
    let ch_i = cloud_h as i32;
    let pixel_idx = |gx: i32, gz: i32| -> usize {
        let px = gx.rem_euclid(cw_i) as usize;
        let pz = gz.rem_euclid(ch_i) as usize;
        (pz * (cloud_w as usize) + px) * 4
    };
    let is_opaque = |gx: i32, gz: i32| -> bool { cloud_rgba[pixel_idx(gx, gz) + 3] > 128 };

    let alpha = 0.8_f32;
    let cell_r = rgb[0];
    let cell_g = rgb[1];
    let cell_b = rgb[2];
    let col_top = [cell_r, cell_g, cell_b, alpha];
    let col_x = [cell_r * 0.9, cell_g * 0.9, cell_b * 0.9, alpha];
    let col_z = [cell_r * 0.8, cell_g * 0.8, cell_b * 0.8, alpha];
    let col_bottom = [cell_r * 0.7, cell_g * 0.7, cell_b * 0.7, alpha];

    let y0 = cloud_y;
    let y1 = cloud_y + CLOUD_THICKNESS;
    let inv_w = 1.0_f32 / (cloud_w as f32);
    let inv_h = 1.0_f32 / (cloud_h as f32);

    let mut verts = Vec::with_capacity(16_384);
    let mut indices = Vec::with_capacity(24_576);
    let radius = FANCY_CLOUD_CELL_RADIUS;

    for rz in -radius..=radius {
        let gz = center_gz.wrapping_add(rz);
        let z0 = base_z + (rz as f32) * CLOUD_CELL_SIZE;
        let z1 = z0 + CLOUD_CELL_SIZE;
        let v_mid = (gz.rem_euclid(ch_i) as f32 + 0.5) * inv_h;

        for rx in -radius..=radius {
            let gx = center_gx.wrapping_add(rx);
            if !is_opaque(gx, gz) {
                continue;
            }

            let x0 = base_x + (rx as f32) * CLOUD_CELL_SIZE;
            let x1 = x0 + CLOUD_CELL_SIZE;
            let u_mid = (gx.rem_euclid(cw_i) as f32 + 0.5) * inv_w;
            let uv = [u_mid, v_mid];

            // Bottom face (-Y, shading 0.7)
            push_quad(
                &mut verts,
                &mut indices,
                [
                    ([x0, y0, z0], uv),
                    ([x1, y0, z0], uv),
                    ([x1, y0, z1], uv),
                    ([x0, y0, z1], uv),
                ],
                col_bottom,
            );

            // Top face (+Y, shading 1.0)
            push_quad(
                &mut verts,
                &mut indices,
                [
                    ([x0, y1, z1], uv),
                    ([x1, y1, z1], uv),
                    ([x1, y1, z0], uv),
                    ([x0, y1, z0], uv),
                ],
                col_top,
            );

            // West face (-X, shading 0.8) — culled if west neighbor is opaque
            if !is_opaque(gx.wrapping_sub(1), gz) {
                push_quad(
                    &mut verts,
                    &mut indices,
                    [
                        ([x0, y0, z0], uv),
                        ([x0, y0, z1], uv),
                        ([x0, y1, z1], uv),
                        ([x0, y1, z0], uv),
                    ],
                    col_x,
                );
            }

            // East face (+X, shading 0.8) — culled if east neighbor is opaque
            if !is_opaque(gx.wrapping_add(1), gz) {
                push_quad(
                    &mut verts,
                    &mut indices,
                    [
                        ([x1, y0, z1], uv),
                        ([x1, y0, z0], uv),
                        ([x1, y1, z0], uv),
                        ([x1, y1, z1], uv),
                    ],
                    col_x,
                );
            }

            // North face (-Z, shading 0.9) — culled if north neighbor is opaque
            if !is_opaque(gx, gz.wrapping_sub(1)) {
                push_quad(
                    &mut verts,
                    &mut indices,
                    [
                        ([x1, y0, z0], uv),
                        ([x0, y0, z0], uv),
                        ([x0, y1, z0], uv),
                        ([x1, y1, z0], uv),
                    ],
                    col_z,
                );
            }

            // South face (+Z, shading 0.9) — culled if south neighbor is opaque
            if !is_opaque(gx, gz.wrapping_add(1)) {
                push_quad(
                    &mut verts,
                    &mut indices,
                    [
                        ([x0, y0, z1], uv),
                        ([x1, y0, z1], uv),
                        ([x1, y1, z1], uv),
                        ([x0, y1, z1], uv),
                    ],
                    col_z,
                );
            }
        }
    }

    (verts, indices)
}

#[allow(clippy::too_many_arguments)]
pub fn build_fancy_clouds_mesh(
    cloud_rgba: &[u8],
    cloud_w: u32,
    cloud_h: u32,
    cam_x: f64,
    cam_z: f64,
    time_ticks: f64,
    cloud_y: f32,
    rgb: [f32; 3],
) -> (Vec<ParticleVertex>, Vec<u32>) {
    let cell_size_f64 = CLOUD_CELL_SIZE as f64;
    let scroll_x = time_ticks * (CLOUD_SCROLL_SPEED as f64);
    let sample_x = (cam_x + scroll_x) / cell_size_f64;
    let sample_z = cam_z / cell_size_f64 + 0.330_000_013_113_021_85;
    let center_gx = sample_x.floor() as i32;
    let center_gz = sample_z.floor() as i32;
    let frac_x = (sample_x - center_gx as f64) as f32;
    let frac_z = (sample_z - center_gz as f64) as f32;
    let base_x = cam_x as f32 - frac_x * CLOUD_CELL_SIZE;
    let base_z = cam_z as f32 - frac_z * CLOUD_CELL_SIZE;
    build_fancy_clouds_mesh_grid(
        cloud_rgba,
        cloud_w,
        cloud_h,
        center_gx,
        center_gz,
        base_x,
        base_z,
        cloud_y,
        rgb,
    )
}

/// Convenience wrapper around [`build_fancy_clouds_mesh`] that automatically computes the exact
/// vanilla 1.8.9 time-of-day and rain cloud tint from [`SkyColors`] via [`cloud_color_from_sky`].
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn build_fancy_clouds_mesh_for_sky(
    cloud_rgba: &[u8],
    cloud_w: u32,
    cloud_h: u32,
    cam_x: f64,
    cam_z: f64,
    time_ticks: f64,
    cloud_y: f32,
    sky: &SkyColors,
) -> (Vec<ParticleVertex>, Vec<u32>) {
    let rgb = cloud_color_from_sky(sky);
    build_fancy_clouds_mesh(cloud_rgba, cloud_w, cloud_h, cam_x, cam_z, time_ticks, cloud_y, rgb)
}

pub use valkyria_core::biomes::{BiomePrecipitation, biome_precipitation, biome_precipitation_at_height};

/// Computes vanilla 1.8.9 sky/block light tint RGB for rain or snow columns
/// (`EntityRenderer.renderRainSnow`: rain uses `(sky, block)` light directly; snow averages
/// `(combined * 3 + fullbright) / 4`), so precipitation dims naturally at night instead of
/// rendering fullbright white.
pub fn weather_light_rgb(sky_light: u8, block_light: u8, daylight: f32, is_snow: bool) -> [f32; 3] {
    let mut sl = sky_light.min(15) as f32;
    let mut bl = block_light.min(15) as f32;
    if is_snow {
        // Exact vanilla `EntityRenderer.renderRainSnow`: `(combinedLight * 3 + 15728880) / 4`.
        sl = (sl * 3.0 + 15.0) * 0.25;
        bl = (bl * 3.0 + 15.0) * 0.25;
    }
    let curve = |lvl: f32| -> f32 {
        let f1 = 1.0 - lvl / 15.0;
        (1.0 - f1) / (f1 * 3.0 + 1.0)
    };
    let day = daylight.clamp(0.2, 1.0);
    let sky_f = curve(sl) * day;
    let sky_rg = sky_f * (day * 0.65 + 0.35);

    let f5 = curve(bl) * 1.5;
    let t = f5.min(0.92);
    let bl_r = f5.min(1.0);
    let bl_g = (f5 * ((t * 0.6 + 0.4) * 0.6 + 0.4)).min(0.97);
    let bl_b = (f5 * (t * t * 0.6 + 0.4)).min(0.90);

    let apply_gamma = |raw: f32| -> f32 {
        let c = raw.clamp(0.0, 1.0) * 0.96 + 0.03;
        let inv = 1.0 - c;
        let curved = 1.0 - inv * inv * inv * inv;
        let blended = c * 0.5 + curved * 0.5;
        (blended * 0.96 + 0.03).clamp(0.0, 1.0)
    };
    [
        apply_gamma(sky_rg + bl_r),
        apply_gamma(sky_rg + bl_g),
        apply_gamma(sky_f + bl_b),
    ]
}

/// Full vanilla 1.8.9 `EntityRenderer.renderRainSnow` weather mesh builder with:
/// - Configurable radius (`5` Fast .. `10` Fancy, clamped to `1..=10`)
/// - Biome precipitation classification (`BiomePrecipitation::None` skips Desert/Savanna/Mesa/Nether/End)
/// - Heightmap / opaque roof precipitation clipping (`top_y_fn`)
/// - Per-column sky & block light tinting (`light_rgb_fn(wx, sample_y, wz, is_snow)`).
#[allow(clippy::too_many_arguments)]
pub fn build_weather_mesh_vanilla<FB, FT, FL>(
    cam_pos: [f32; 3],
    rain_strength: f32,
    world_ticks: f32,
    radius: i32,
    precip_fn: FB,
    top_y_fn: FT,
    light_rgb_fn: FL,
    rain_verts: &mut Vec<ParticleVertex>,
    rain_idx: &mut Vec<u32>,
    snow_verts: &mut Vec<ParticleVertex>,
    snow_idx: &mut Vec<u32>,
) where
    FB: Fn(i32, i32) -> BiomePrecipitation,
    FT: Fn(i32, i32) -> i32,
    FL: Fn(i32, i32, i32, bool) -> [f32; 3],
{
    if rain_strength <= 0.0 {
        return;
    }
    let rain = rain_strength.clamp(0.0, 1.0);

    let cam_ix = cam_pos[0].floor() as i32;
    let cam_iy = cam_pos[1].floor() as i32;
    let cam_iz = cam_pos[2].floor() as i32;

    let r = radius.clamp(1, WEATHER_RADIUS_FANCY);
    let r_f = r as f32;
    let base_y_min = cam_iy - r;
    let base_y_max = cam_iy + r;

    let tick_floor = world_ticks.floor();
    let tick_i = tick_floor as i32;
    let partial = world_ticks - tick_floor;

    for dz in -r..=r {
        for dx in -r..=r {
            let dist_sq_i = dx * dx + dz * dz;
            if dist_sq_i == 0 {
                continue;
            }

            let wx = cam_ix + dx;
            let wz = cam_iz + dz;

            let precip = precip_fn(wx, wz);
            if matches!(precip, BiomePrecipitation::None) {
                continue;
            }
            let is_snow = matches!(precip, BiomePrecipitation::Snow);

            // Exact `EntityRenderer.renderRainSnow` roof/cave precipitation height clipping.
            let top_y = top_y_fn(wx, wz);
            let y_lo = base_y_min.max(top_y);
            let y_hi = base_y_max.max(top_y);
            if y_lo >= y_hi {
                continue;
            }
            let y_min = y_lo as f32;
            let y_max = y_hi as f32;
            let sample_y = top_y.max(cam_iy);

            // Tangent half-vector matching `EntityRenderer.rainXCoords / rainYCoords * 0.5`.
            let inv_len = 0.5 / (dist_sq_i as f32).sqrt();
            let ox = -(dz as f32) * inv_len;
            let oz = (dx as f32) * inv_len;

            let cx = wx as f32 + 0.5;
            let cz = wz as f32 + 0.5;

            // Exact `EntityRenderer.renderRainSnow` per-column seed hash.
            let x_part = wx
                .wrapping_mul(wx)
                .wrapping_mul(3121)
                .wrapping_add(wx.wrapping_mul(45_238_971));
            let z_part = wz
                .wrapping_mul(wz)
                .wrapping_mul(418_711)
                .wrapping_add(wz.wrapping_mul(13_761));
            let mut rng = JavaRandom::new((x_part ^ z_part) as i64);

            let rel_x = cx - cam_pos[0];
            let rel_z = cz - cam_pos[2];
            let norm_dist = (rel_x * rel_x + rel_z * rel_z).sqrt() / r_f;

            let (u0, u1, v0, v1, alpha) = if !is_snow {
                let phase = x_part.wrapping_add(z_part);
                let v_scroll = ((((tick_i.wrapping_add(phase)) & 31) as f64 + partial as f64)
                    / 32.0
                    * (3.0 + rng.next_double())) as f32;
                let a = (((1.0 - norm_dist * norm_dist) * 0.5 + 0.5) * rain).max(0.0);
                (0.0_f32, 1.0_f32, y_min * 0.25 + v_scroll, y_max * 0.25 + v_scroll, a)
            } else {
                let v_fall = (((tick_i & 511) as f32) + partial) / 512.0;
                let u_drift = (rng.next_double()
                    + (world_ticks as f64) * 0.01 * (rng.next_gaussian() as f32 as f64))
                    as f32;
                let v_drift = (rng.next_double()
                    + (world_ticks as f64) * (rng.next_gaussian() as f32 as f64) * 0.001)
                    as f32;
                let a = ((1.0 - norm_dist * norm_dist) * 0.3 + 0.5) * rain;
                (
                    u_drift,
                    1.0 + u_drift,
                    y_min * 0.25 + v_fall + v_drift,
                    y_max * 0.25 + v_fall + v_drift,
                    a,
                )
            };

            let rgb = light_rgb_fn(wx, sample_y, wz, is_snow);
            let color = [rgb[0], rgb[1], rgb[2], alpha];
            let corners = [
                ([cx - ox, y_min, cz - oz], [u0, v0]),
                ([cx + ox, y_min, cz + oz], [u1, v0]),
                ([cx + ox, y_max, cz + oz], [u1, v1]),
                ([cx - ox, y_max, cz - oz], [u0, v1]),
            ];
            if is_snow {
                push_quad(snow_verts, snow_idx, corners, color);
            } else {
                push_quad(rain_verts, rain_idx, corners, color);
            }
        }
    }
}

/// Appends height-clipped, biome-split falling rain and snow vertical strips inside a radius-5
/// cylinder around `cam_pos` matching vanilla 1.8.9 `EntityRenderer.renderRainSnow`.
///
/// For full vanilla biome rainfall skipping (`Desert`/`Savanna`/`Mesa`/`Nether`/`End`),
/// configurable `5..=10` radius, and sky/block lightmap tinting, see [`build_weather_mesh_vanilla`].
#[allow(clippy::too_many_arguments)]
fn build_weather_mesh_with_heights<FS, FT>(
    cam_pos: [f32; 3],
    rain_strength: f32,
    world_ticks: f32,
    is_snow_fn: FS,
    top_y_fn: FT,
    rain_verts: &mut Vec<ParticleVertex>,
    rain_idx: &mut Vec<u32>,
    snow_verts: &mut Vec<ParticleVertex>,
    snow_idx: &mut Vec<u32>,
) where
    FS: Fn(i32, i32) -> bool,
    FT: Fn(i32, i32) -> i32,
{
    build_weather_mesh_vanilla(
        cam_pos,
        rain_strength,
        world_ticks,
        WEATHER_RADIUS,
        |bx, bz| {
            if is_snow_fn(bx, bz) {
                BiomePrecipitation::Snow
            } else {
                BiomePrecipitation::Rain
            }
        },
        top_y_fn,
        |_, _, _, _| [1.0, 1.0, 1.0],
        rain_verts,
        rain_idx,
        snow_verts,
        snow_idx,
    );
}

/// Appends animated falling rain (`is_snow = false`) or snow (`is_snow = true`) vertical strips
/// inside a radius-5 cylinder around `cam_pos` into `verts` and `indices`.
///
/// Directly follows `EntityRenderer.renderRainSnow`:
/// - Emits nothing when `rain_strength <= 0.0`.
/// - Each `(dx, dz)` column with `0 < dx² + dz² <= 25` emits one camera-facing tangential vertical
///   strip spanning `[floor(cam_y) - 5, floor(cam_y) + 5]` (`10` blocks tall, `1` block wide).
/// - Rain streaks scroll fast downward (`(ticks + hash) & 31` over `32` ticks); snow falls slowly
///   (`(ticks & 511) / 512`) with per-column Gaussian horizontal drift.
/// - Alpha fades smoothly with horizontal distance from camera and scales by `rain_strength`.
pub fn build_weather_mesh(
    cam_pos: [f32; 3],
    rain_strength: f32,
    time_ticks: f32,
    is_snow: bool,
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
) {
    if rain_strength <= 0.0 {
        return;
    }
    verts.reserve(80 * 4);
    indices.reserve(80 * 6);
    let mut unused_verts = Vec::new();
    let mut unused_idx = Vec::new();
    if is_snow {
        build_weather_mesh_with_heights(
            cam_pos,
            rain_strength,
            time_ticks,
            |_, _| true,
            |_, _| i32::MIN,
            &mut unused_verts,
            &mut unused_idx,
            verts,
            indices,
        );
    } else {
        build_weather_mesh_with_heights(
            cam_pos,
            rain_strength,
            time_ticks,
            |_, _| false,
            |_, _| i32::MIN,
            verts,
            indices,
            &mut unused_verts,
            &mut unused_idx,
        );
    }
}

#[inline]
fn push_quad(
    verts: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
    corners: [([f32; 3], [f32; 2]); 4],
    color: [f32; 4],
) {
    let base = verts.len() as u32;
    for (pos, uv) in corners {
        verts.push(ParticleVertex { pos, uv, color });
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::compute_sky_189;
    use glam::Vec3;

    #[test]
    fn java_lcg_random_10842_matches_java_util_random_exact_sequence() {
        let mut r1 = JavaRandom::new(STAR_SEED);
        let mut r2 = JavaRandom::new(STAR_SEED);

        // Verify initial scramble `(10842 ^ 0x5DEECE66D) & ((1 << 48) - 1)`.
        assert_eq!(r1.raw_seed(), (10_842u64 ^ 0x5DEE_CE66_Du64) & ((1u64 << 48) - 1));

        // Verify exact first step of Java LCG formula:
        // seed1 = (seed0 * 0x5DEECE66D + 0xB) & ((1 << 48) - 1)
        let expected_seed1 = (r1.raw_seed().wrapping_mul(0x5DEE_CE66_D).wrapping_add(0xB))
            & ((1u64 << 48) - 1);
        let expected_f1 = (expected_seed1 >> 24) as f32 / ((1u32 << 24) as f32);

        let f1 = r1.next_float();
        assert_eq!(r1.raw_seed(), expected_seed1);
        assert_eq!(f1, expected_f1);

        // Determinism across repeated runs.
        assert_eq!(f1, r2.next_float());
        for _ in 0..64 {
            assert_eq!(r1.next_float().to_bits(), r2.next_float().to_bits());
            assert_eq!(r1.next_double().to_bits(), r2.next_double().to_bits());
        }
    }

    #[test]
    fn starfield_189_generates_deterministic_stars_on_100_block_sphere() {
        let sf_a = Starfield189::new();
        let sf_b = Starfield189::new();
        assert_eq!(sf_a, sf_b);

        // 1500 trials with unit-sphere rejection sampling (0.01 < r^2 < 1.0) accepts ~52.3%
        // (~785 stars). For seed 10842L the exact vanilla 1.8.9 accepted count is deterministic.
        let count = sf_a.star_count();
        assert!(
            (700..=860).contains(&count),
            "expected ~785 accepted vanilla stars from 1500 trials, got {count}"
        );

        // Every star quad lies tangent to the 100-block celestial sphere and faces the origin.
        for star in sf_a.stars() {
            let center = star
                .corners
                .iter()
                .fold(Vec3::ZERO, |acc, c| acc + Vec3::from(*c))
                / 4.0;
            assert!(
                (center.length() - CELESTIAL_SPHERE_RADIUS).abs() < 1e-3,
                "star center radius = {}, expected {}",
                center.length(),
                CELESTIAL_SPHERE_RADIUS
            );

            let v0 = Vec3::from(star.corners[0]);
            let v1 = Vec3::from(star.corners[1]);
            let v2 = Vec3::from(star.corners[2]);
            let normal = (v1 - v0).cross(v2 - v0).normalize();
            // Normal must point inward toward the origin (opposite to radial `center`).
            assert!(
                normal.dot(center.normalize()) < -0.99,
                "star quad normal should face origin, dot = {}",
                normal.dot(center.normalize())
            );
        }

        // Daytime (`star_brightness = 0`) emits nothing.
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        sf_a.build_star_mesh([10.0, 64.0, -5.0], 0.0, 0.0, &mut verts, &mut indices);
        assert!(verts.is_empty());
        assert!(indices.is_empty());

        // Midnight (`star_brightness = 0.5`) emits `count * 4` verts and `count * 6` indices.
        let cam = [10.0, 64.0, -5.0];
        sf_a.build_star_mesh(cam, 0.5, 0.5, &mut verts, &mut indices);
        assert_eq!(verts.len(), count * 4);
        assert_eq!(indices.len(), count * 6);
        assert!(indices.iter().all(|&i| (i as usize) < verts.len()));
        assert_eq!(verts[0].color, [0.5, 0.5, 0.5, 0.5]);

        // Every emitted vertex sits ~100 blocks from `cam`.
        for v in &verts {
            let dist = (Vec3::from(v.pos) - Vec3::from(cam)).length();
            assert!((dist - CELESTIAL_SPHERE_RADIUS).abs() < 0.5);
        }
    }

    #[test]
    fn sun_and_moon_are_exact_opposites_and_follow_celestial_angle_and_phases() {
        let cam = [100.0, 70.0, -50.0];

        // Test across multiple times of day and all 8 moon phases.
        for (idx, tick) in [6_000_i64, 12_700, 18_000, 23_300].into_iter().enumerate() {
            let sky = compute_sky_189(tick, 0.0);
            let phase = (idx * 2 + 1) as u8; // 1, 3, 5, 7

            let mut verts = Vec::new();
            let mut indices = Vec::new();
            build_sun_and_moon_mesh(cam, sky.celestial_angle, phase, &mut verts, &mut indices);

            assert_eq!(verts.len(), 8);
            assert_eq!(indices.len(), 12);

            let sun_center = verts[0..4]
                .iter()
                .fold(Vec3::ZERO, |a, v| a + Vec3::from(v.pos))
                / 4.0
                - Vec3::from(cam);
            let moon_center = verts[4..8]
                .iter()
                .fold(Vec3::ZERO, |a, v| a + Vec3::from(v.pos))
                / 4.0
                - Vec3::from(cam);

            // Both sit at distance 100 from camera and are exact opposites.
            assert!((sun_center.length() - 100.0).abs() < 1e-4);
            assert!((moon_center.length() - 100.0).abs() < 1e-4);
            assert!((sun_center + moon_center).length() < 1e-4);

            // Sun center direction matches `SkyColors::sun_dir`.
            let sun_dir = sun_center.normalize();
            assert!(
                (sun_dir - Vec3::from(sky.sun_dir)).length() < 1e-4,
                "tick {tick}: sun_dir {sun_dir:?} != sky.sun_dir {:?}",
                sky.sun_dir
            );

            // Sun width = 60.0 (half-size 30.0), Moon width = 40.0 (half-size 20.0).
            let sun_edge = (Vec3::from(verts[1].pos) - Vec3::from(verts[0].pos)).length();
            let moon_edge = (Vec3::from(verts[5].pos) - Vec3::from(verts[4].pos)).length();
            assert!((sun_edge - 60.0).abs() < 1e-4);
            assert!((moon_edge - 40.0).abs() < 1e-4);

            // Both quads face inward toward the camera (CCW).
            let sun_n = (Vec3::from(verts[1].pos) - Vec3::from(verts[0].pos))
                .cross(Vec3::from(verts[2].pos) - Vec3::from(verts[0].pos))
                .normalize();
            assert!(sun_n.dot(sun_dir) < -0.99);

            let moon_n = (Vec3::from(verts[5].pos) - Vec3::from(verts[4].pos))
                .cross(Vec3::from(verts[6].pos) - Vec3::from(verts[4].pos))
                .normalize();
            assert!(moon_n.dot(moon_center.normalize()) < -0.99);

            // Verify exact 4x2 moon_phases.png UV bounds for this phase.
            let [u0, v0, u1, v1] = moon_phase_uv(phase);
            for mv in &verts[4..8] {
                assert!((mv.uv[0] - u0).abs() < 1e-6 || (mv.uv[0] - u1).abs() < 1e-6);
                assert!((mv.uv[1] - v0).abs() < 1e-6 || (mv.uv[1] - v1).abs() < 1e-6);
            }
        }

        // Verify all 8 moon phases tile the 4x2 texture atlas cleanly.
        for phase in 0..8u8 {
            let [u0, v0, u1, v1] = moon_phase_uv(phase);
            assert!(((u1 - u0) - 0.25).abs() < 1e-6);
            assert!(((v1 - v0) - 0.5).abs() < 1e-6);
            assert!(u0 >= 0.0 && u1 <= 1.0 && v0 >= 0.0 && v1 <= 1.0);
        }
        assert_eq!(moon_phase_uv(0), [0.0, 0.0, 0.25, 0.5]);
        assert_eq!(moon_phase_uv(3), [0.75, 0.0, 1.0, 0.5]);
        assert_eq!(moon_phase_uv(4), [0.0, 0.5, 0.25, 1.0]);
        assert_eq!(moon_phase_uv(7), [0.75, 0.5, 1.0, 1.0]);
        assert_eq!(moon_phase_uv(8), moon_phase_uv(0));
    }

    #[test]
    fn clouds_build_3d_boxes_at_y128_with_directional_shading_and_smooth_scroll() {
        let noon = compute_sky_189(6_000, 0.0);
        let cam = [0.0, 64.0, 0.0];

        let mut verts_t0 = Vec::new();
        let mut idx_t0 = Vec::new();
        build_clouds_mesh(cam, 0.0, &noon, &mut verts_t0, &mut idx_t0);

        assert!(!verts_t0.is_empty());
        assert_eq!(verts_t0.len() % 4, 0);
        assert_eq!(idx_t0.len(), (verts_t0.len() / 4) * 6);
        assert!(idx_t0.iter().all(|&i| (i as usize) < verts_t0.len()));

        // All cloud geometry sits strictly at y = 128.0..=132.0 (4.0 blocks thick).
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut saw_top = false;
        let mut saw_bottom = false;
        let mut saw_x_side = false;
        let mut saw_z_side = false;

        for v in &verts_t0 {
            min_y = min_y.min(v.pos[1]);
            max_y = max_y.max(v.pos[1]);
            assert!((v.color[3] - 0.8).abs() < 1e-5, "clouds should have 0.8 alpha");
            if (v.color[0] - 1.0).abs() < 1e-4 {
                saw_top = true;
            } else if (v.color[0] - 0.9).abs() < 1e-4 {
                saw_z_side = true;
            } else if (v.color[0] - 0.8).abs() < 1e-4 {
                saw_x_side = true;
            } else if (v.color[0] - 0.7).abs() < 1e-4 {
                saw_bottom = true;
            }
        }
        assert!((min_y - 128.0).abs() < 1e-5);
        assert!((max_y - 132.0).abs() < 1e-5);
        assert!(saw_top && saw_bottom && saw_x_side && saw_z_side);

        // Advancing 10 ticks scrolls clouds smoothly by `-0.3` blocks along X (`world_ticks * 0.03`).
        let mut verts_t10 = Vec::new();
        let mut idx_t10 = Vec::new();
        build_clouds_mesh(cam, 10.0, &noon, &mut verts_t10, &mut idx_t10);

        assert_eq!(verts_t0.len(), verts_t10.len());
        for (a, b) in verts_t0.iter().zip(verts_t10.iter()) {
            assert!(((a.pos[0] - b.pos[0]) - 0.3).abs() < 1e-4);
            assert!((a.pos[1] - b.pos[1]).abs() < 1e-5);
            assert!((a.pos[2] - b.pos[2]).abs() < 1e-5);
        }

        // Midnight clouds are much darker than noon clouds and retain subtle blue tint.
        let midnight = compute_sky_189(18_000, 0.0);
        let night_col = cloud_color_from_sky(&midnight);
        assert!((night_col[0] - 0.1).abs() < 1e-4);
        assert!((night_col[1] - 0.1).abs() < 1e-4);
        assert!((night_col[2] - 0.15).abs() < 1e-4);

        // Cloud occupancy mask is periodic every 256 cells and has realistic sky coverage.
        let mut occupied = 0usize;
        for z in 0..CLOUD_GRID_PERIOD {
            for x in 0..CLOUD_GRID_PERIOD {
                assert_eq!(
                    is_cloud_cell(x, z),
                    is_cloud_cell(x + CLOUD_GRID_PERIOD, z - CLOUD_GRID_PERIOD)
                );
                if is_cloud_cell(x, z) {
                    occupied += 1;
                }
            }
        }
        let coverage = occupied as f32 / ((CLOUD_GRID_PERIOD * CLOUD_GRID_PERIOD) as f32);
        assert!(
            (0.20..=0.55).contains(&coverage),
            "cloud coverage = {coverage}"
        );
    }

    #[test]
    fn weather_mesh_emits_animated_radius5_cylinder_strips_for_rain_and_snow() {
        let cam = [12.3, 68.5, -4.7];

        // Clear weather (`rain_strength = 0.0`) emits nothing.
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        build_weather_mesh(cam, 0.0, 100.0, false, &mut verts, &mut indices);
        assert!(verts.is_empty());
        assert!(indices.is_empty());

        // Rain (`rain_strength = 1.0`): exact vanilla `EntityRenderer.renderRainSnow` square grid
        // `(-5..=5) x (-5..=5)` excluding `(0, 0)` -> `121 - 1 = 120` columns!
        let mut rain_t0 = Vec::new();
        let mut rain_idx0 = Vec::new();
        build_weather_mesh(cam, 1.0, 10.0, false, &mut rain_t0, &mut rain_idx0);

        assert_eq!(rain_t0.len(), 120 * 4);
        assert_eq!(rain_idx0.len(), 120 * 6);
        assert!(rain_idx0.iter().all(|&i| (i as usize) < rain_t0.len()));

        // Check cylinder bounds, vertical height (10 blocks), and camera-facing normals.
        for quad in rain_t0.chunks_exact(4) {
            let bottom_y = quad[0].pos[1];
            let top_y = quad[2].pos[1];
            assert!((bottom_y - 63.0).abs() < 1e-5);
            assert!((top_y - 73.0).abs() < 1e-5);

            let center = quad
                .iter()
                .fold(Vec3::ZERO, |a, v| a + Vec3::from(v.pos))
                / 4.0;
            let horiz_dist = Vec3::new(center.x - cam[0], 0.0, center.z - cam[2]).length();
            // Exact vanilla EntityRenderer.renderRainSnow square grid [-5..=5]^2 (corner dist <= sqrt(5.5^2 + 5.5^2) ≈ 7.78)
            assert!(horiz_dist <= 8.0, "strip outside radius-5 square grid: {horiz_dist}");

            // Width = 1.0 block.
            let width = (Vec3::from(quad[1].pos) - Vec3::from(quad[0].pos)).length();
            assert!((width - 1.0).abs() < 1e-4);

            // Alpha in [0.0, 1.0] (corner columns fade smoothly to 0.0 per `((1 - d^2) * 0.5 + 0.5) * rain`).
            assert!(quad[0].color[3] >= 0.0 && quad[0].color[3] <= 1.0);
        }

        // Rain animation changes UV V over time while positions remain anchored to world grid.
        let mut rain_t5 = Vec::new();
        let mut rain_idx5 = Vec::new();
        build_weather_mesh(cam, 1.0, 15.0, false, &mut rain_t5, &mut rain_idx5);
        assert_eq!(rain_t0.len(), rain_t5.len());
        let uv_changed = rain_t0
            .iter()
            .zip(rain_t5.iter())
            .any(|(a, b)| (a.uv[1] - b.uv[1]).abs() > 1e-3);
        assert!(uv_changed, "rain UVs should animate across ticks");

        // Snow (`is_snow = true`) also emits 80 columns and drifts horizontally (U changes over time).
        let mut snow_t0 = Vec::new();
        let mut snow_idx0 = Vec::new();
        build_weather_mesh(cam, 0.8, 10.0, true, &mut snow_t0, &mut snow_idx0);

        let mut snow_t20 = Vec::new();
        let mut snow_idx20 = Vec::new();
        build_weather_mesh(cam, 0.8, 30.0, true, &mut snow_t20, &mut snow_idx20);

        assert_eq!(snow_t0.len(), 120 * 4);
        assert_eq!(snow_t20.len(), 120 * 4);
        let snow_u_drifted = snow_t0
            .iter()
            .zip(snow_t20.iter())
            .any(|(a, b)| (a.uv[0] - b.uv[0]).abs() > 1e-3);
        let snow_v_fell = snow_t0
            .iter()
            .zip(snow_t20.iter())
            .any(|(a, b)| (a.uv[1] - b.uv[1]).abs() > 1e-3);
        assert!(snow_u_drifted, "snow UVs should drift horizontally");
        assert!(snow_v_fell, "snow UVs should fall vertically");
    }

    #[test]
    fn sunset_fan_mesh_matches_render_global_orientation_and_fades_to_zero_at_rim() {
        let cam = [10.0, 64.0, -20.0];

        // Noon & midnight emit nothing.
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        build_sunset_fan_mesh(cam, compute_sky_189(6_000, 0.0).celestial_angle, &mut verts, &mut indices);
        assert!(verts.is_empty() && indices.is_empty());
        build_sunset_fan_mesh(cam, compute_sky_189(18_000, 0.0).celestial_angle, &mut verts, &mut indices);
        assert!(verts.is_empty() && indices.is_empty());

        // Sunset (12,700 ticks): apex at West (-100, 0, 0) relative to cam.
        let sunset_angle = compute_sky_189(12_700, 0.0).celestial_angle;
        build_sunset_fan_mesh(cam, sunset_angle, &mut verts, &mut indices);
        assert_eq!(verts.len(), 18);
        assert_eq!(indices.len(), 48);
        assert!(indices.iter().all(|&i| (i as usize) < verts.len()));

        let apex_rel = Vec3::from(verts[0].pos) - Vec3::from(cam);
        assert!((apex_rel - Vec3::new(-100.0, 0.0, 0.0)).length() < 1e-4);
        assert!(verts[0].color[3] > 0.5);
        for rim in &verts[1..] {
            assert!(rim.color[3].abs() < 1e-6, "rim alpha must fade to 0");
        }
        // First triangle normal points inward toward the camera (+X for West sunset fan).
        let n_sunset = (Vec3::from(verts[1].pos) - Vec3::from(verts[0].pos))
            .cross(Vec3::from(verts[2].pos) - Vec3::from(verts[0].pos));
        assert!(n_sunset.dot(-apex_rel) > 0.0, "sunset fan must face inward (CCW)");

        // Sunrise (23,300 ticks): apex at East (+100, 0, 0) relative to cam.
        verts.clear();
        indices.clear();
        let sunrise_angle = compute_sky_189(23_300, 0.0).celestial_angle;
        build_sunset_fan_mesh(cam, sunrise_angle, &mut verts, &mut indices);
        assert_eq!(verts.len(), 18);
        assert_eq!(indices.len(), 48);
        let sunrise_apex = Vec3::from(verts[0].pos) - Vec3::from(cam);
        assert!((sunrise_apex - Vec3::new(100.0, 0.0, 0.0)).length() < 1e-4);
        let n_sunrise = (Vec3::from(verts[1].pos) - Vec3::from(verts[0].pos))
            .cross(Vec3::from(verts[2].pos) - Vec3::from(verts[0].pos));
        assert!(n_sunrise.dot(-sunrise_apex) > 0.0, "sunrise fan must face inward (CCW)");
    }

    #[test]
    fn clouds_fancy_mesh_and_rainy_midnight_cloud_color_match_189() {
        let noon = compute_sky_189(6_000, 0.0);
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        build_clouds_fancy_mesh([0.0, 64.0, 0.0], 0.0, &noon, &mut verts, &mut indices);
        assert!(!verts.is_empty());
        assert_eq!(verts.len() % 4, 0);
        assert_eq!(indices.len(), (verts.len() / 4) * 6);
        assert!(indices.iter().all(|&i| (i as usize) < verts.len()));

        // Rainy midnight recovers rain strength from star attenuation.
        let clear_midnight = compute_sky_189(18_000, 0.0);
        let rainy_midnight = compute_sky_189(18_000, 1.0);
        let clear_c = cloud_color_from_sky(&clear_midnight);
        let rainy_c = cloud_color_from_sky(&rainy_midnight);
        assert!(rainy_c[0] < clear_c[0] && rainy_c[2] < clear_c[2]);
        assert!((rainy_c[0] - 0.062).abs() < 1e-4);
    }

    #[test]
    fn end_skybox_is_6_face_inward_cube_with_16x16_uvs_and_vanilla_tint() {
        let cam = [15.0, 64.0, -30.0];
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        build_end_skybox_mesh(cam, &mut verts, &mut indices);

        assert_eq!(verts.len(), 24);
        assert_eq!(indices.len(), 36);
        assert!(indices.iter().all(|&i| (i as usize) < verts.len()));

        for quad in verts.chunks_exact(4) {
            let center = quad
                .iter()
                .fold(Vec3::ZERO, |acc, v| acc + Vec3::from(v.pos))
                / 4.0
                - Vec3::from(cam);
            assert!(
                (center.length() - CELESTIAL_SPHERE_RADIUS).abs() < 1e-4,
                "end skybox face distance = {}, expected 100.0",
                center.length()
            );
            let n = (Vec3::from(quad[1].pos) - Vec3::from(quad[0].pos))
                .cross(Vec3::from(quad[2].pos) - Vec3::from(quad[0].pos))
                .normalize();
            assert!(
                n.dot(center.normalize()) < -0.99,
                "end skybox face must point inward toward cam, dot={}",
                n.dot(center.normalize())
            );
            for v in quad {
                assert!((v.color[0] - END_SKY_TINT).abs() < 1e-6);
                assert!((v.color[1] - END_SKY_TINT).abs() < 1e-6);
                assert!((v.color[2] - END_SKY_TINT).abs() < 1e-6);
                assert!((v.color[3] - 1.0).abs() < 1e-6);
                assert!(v.uv[0] == 0.0 || (v.uv[0] - 16.0).abs() < 1e-6);
                assert!(v.uv[1] == 0.0 || (v.uv[1] - 16.0).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn sky_dome_and_void_mesh_covers_upper_sky_and_darker_lower_void_inward() {
        let cam = [0.0, 70.0, 0.0];
        let noon = compute_sky_189(6_000, 0.0);
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        build_sky_upper_dome_mesh(cam, &noon, &mut verts, &mut indices);
        build_sky_void_hemisphere_mesh(cam, &noon, 63.0, &mut verts, &mut indices);

        assert_eq!(verts.len(), 66);
        assert_eq!(indices.len(), 288);
        assert!(indices.iter().all(|&i| (i as usize) < verts.len()));

        // Zenith matches sky_rgb, nadir is darker void below camera.
        let zenith = verts[0];
        let nadir = *verts.last().unwrap();
        assert!((zenith.pos[1] - (cam[1] + 100.0)).abs() < 1e-4);
        assert!((nadir.pos[1] - (cam[1] - 100.0)).abs() < 1e-4);
        assert!((zenith.color[2] - noon.sky_rgb[2]).abs() < 1e-5);
        assert!(nadir.color[2] < zenith.color[2] * 0.35);

        // Every triangle lies on the 100-block sphere and faces inward toward `cam`.
        for tri in indices.chunks_exact(3) {
            let p0 = Vec3::from(verts[tri[0] as usize].pos);
            let p1 = Vec3::from(verts[tri[1] as usize].pos);
            let p2 = Vec3::from(verts[tri[2] as usize].pos);
            let centroid = (p0 + p1 + p2) / 3.0 - Vec3::from(cam);
            let n = (p1 - p0).cross(p2 - p0);
            assert!(
                n.dot(centroid) < 0.0,
                "sky dome triangle must face inward, dot={}",
                n.dot(centroid)
            );
        }
    }

    #[test]
    fn weather_mesh_with_heights_splits_biomes_and_clips_under_roofs_and_caves() {
        let cam = [0.5, 65.5, 0.5]; // cam_iy = 65 -> base vertical span [60, 70]
        let mut rain_v = Vec::new();
        let mut rain_i = Vec::new();
        let mut snow_v = Vec::new();
        let mut snow_i = Vec::new();

        // Columns with x < 0 are snow biome, x >= 0 are rain biome.
        // Columns with z < 0 have a solid roof at y = 72 (sheltered -> 0 geometry!).
        // Columns with z == 0 have a porch roof at y = 67 (clipped to [67, 70]).
        // Columns with z > 0 have open ground at y = 62 (clipped to [62, 70]).
        build_weather_mesh_with_heights(
            cam,
            1.0,
            40.0,
            |bx, _bz| bx < 0,
            |_bx, bz| {
                if bz < 0 {
                    72
                } else if bz == 0 {
                    67
                } else {
                    62
                }
            },
            &mut rain_v,
            &mut rain_i,
            &mut snow_v,
            &mut snow_i,
        );

        assert!(!rain_v.is_empty() && !rain_i.is_empty());
        assert!(!snow_v.is_empty() && !snow_i.is_empty());

        // No rain or snow ever emitted in sheltered columns (z < 0), and none below ground/porch!
        for quad in rain_v.chunks_exact(4).chain(snow_v.chunks_exact(4)) {
            let cz = (quad[0].pos[2] + quad[1].pos[2]) * 0.5;
            let bz = cz.floor() as i32;
            assert!(bz >= 0, "precipitation leaked under roof at bz={bz}");
            let min_y = quad[0].pos[1];
            let max_y = quad[2].pos[1];
            if bz == 0 {
                assert!((min_y - 67.0).abs() < 1e-5, "porch clip failed: min_y={min_y}");
            } else {
                assert!((min_y - 62.0).abs() < 1e-5, "ground clip failed: min_y={min_y}");
            }
            assert!((max_y - 70.0).abs() < 1e-5);
        }

        // Completely underground cave (roof at y = 80 everywhere) -> ZERO rain & snow emitted!
        rain_v.clear();
        rain_i.clear();
        snow_v.clear();
        snow_i.clear();
        build_weather_mesh_with_heights(
            cam,
            1.0,
            40.0,
            |bx, _| bx < 0,
            |_, _| 80,
            &mut rain_v,
            &mut rain_i,
            &mut snow_v,
            &mut snow_i,
        );
        assert!(rain_v.is_empty() && rain_i.is_empty());
        assert!(snow_v.is_empty() && snow_i.is_empty());
    }

    #[test]
    fn sun_and_moon_fade_alpha_by_one_minus_rain_strength() {
        let cam = [0.0, 64.0, 0.0];
        let alpha_half = celestial_alpha_for_rain(0.5);
        assert!((alpha_half - 0.5).abs() < 1e-6);

        let mut sun_v = Vec::new();
        let mut sun_i = Vec::new();
        build_sun_mesh_with_alpha(cam, 0.0, alpha_half, &mut sun_v, &mut sun_i);
        assert_eq!(sun_v.len(), 4);
        assert!(sun_v.iter().all(|v| (v.color[3] - 0.5).abs() < 1e-6));

        let mut moon_v = Vec::new();
        let mut moon_i = Vec::new();
        build_moon_mesh_with_alpha(cam, 0.5, 2, alpha_half, &mut moon_v, &mut moon_i);
        assert_eq!(moon_v.len(), 4);
        assert!(moon_v.iter().all(|v| (v.color[3] - 0.5).abs() < 1e-6));

        // Full rain (rain_strength = 1.0 -> alpha = 0.0) emits no sun or moon geometry.
        let alpha_zero = celestial_alpha_for_rain(1.0);
        assert_eq!(alpha_zero, 0.0);
        sun_v.clear();
        sun_i.clear();
        moon_v.clear();
        moon_i.clear();
        build_sun_mesh_with_alpha(cam, 0.0, alpha_zero, &mut sun_v, &mut sun_i);
        build_moon_mesh_with_alpha(cam, 0.5, 2, alpha_zero, &mut moon_v, &mut moon_i);
        assert!(sun_v.is_empty() && sun_i.is_empty());
        assert!(moon_v.is_empty() && moon_i.is_empty());
    }

    #[test]
    fn fancy_volumetric_clouds_mesh_samples_rgba_culls_neighbors_and_scrolls_west() {
        // Empty input safely returns empty mesh.
        let (ev, ei) = build_fancy_clouds_mesh(&[], 0, 0, 0.0, 0.0, 0.0, 128.0, [1.0, 1.0, 1.0]);
        assert!(ev.is_empty() && ei.is_empty());

        // Single opaque pixel in a 64x64 texture -> exactly 1 cloud cell within ±24 (6 faces = 24 verts, 36 indices).
        let mut tex = vec![0u8; 64 * 64 * 4];
        tex[0..4].copy_from_slice(&[255, 255, 255, 255]); // (0, 0) opaque
        let (v1, i1) = build_fancy_clouds_mesh(&tex, 64, 64, 0.0, 0.0, 0.0, 128.0, [1.0, 1.0, 1.0]);
        assert_eq!(v1.len(), 6 * 4);
        assert_eq!(i1.len(), 6 * 6);
        assert!(i1.iter().all(|&idx| (idx as usize) < v1.len()));

        // Verify thickness (128..132), directional shading (+Y=1.0, ±Z=0.9, ±X=0.8, -Y=0.7), and alpha=0.8.
        let mut saw_top = false;
        let mut saw_x = false;
        let mut saw_z = false;
        let mut saw_bottom = false;
        for v in &v1 {
            assert!(v.pos[1] >= 128.0 - 1e-5 && v.pos[1] <= 132.0 + 1e-5);
            assert!((v.color[3] - 0.8).abs() < 1e-5);
            if (v.color[0] - 1.0).abs() < 1e-5 {
                saw_top = true;
            } else if (v.color[0] - 0.9).abs() < 1e-5 {
                saw_z = true;
            } else if (v.color[0] - 0.8).abs() < 1e-5 {
                saw_x = true;
            } else if (v.color[0] - 0.7).abs() < 1e-5 {
                saw_bottom = true;
            }
        }
        assert!(saw_top && saw_x && saw_z && saw_bottom);

        // Scrolling West (`-X`) at time_ticks * 0.03: after 10 ticks, box shifts by -0.3 along X.
        let (v1_t10, _) =
            build_fancy_clouds_mesh(&tex, 64, 64, 0.0, 0.0, 10.0, 128.0, [1.0, 1.0, 1.0]);
        assert_eq!(v1_t10.len(), v1.len());
        for (a, b) in v1.iter().zip(v1_t10.iter()) {
            assert!(((a.pos[0] - b.pos[0]) - 0.3).abs() < 1e-4);
            assert!((b.pos[1] - a.pos[1]).abs() < 1e-5);
            assert!((b.pos[2] - a.pos[2]).abs() < 1e-5);
        }

        // Sky tinting: midnight fancy clouds are dimmed to ~0.10..0.15 rather than full white.
        let midnight = compute_sky_189(18_000, 0.0);
        let (v_night, _) =
            build_fancy_clouds_mesh_for_sky(&tex, 64, 64, 0.0, 0.0, 0.0, 128.0, &midnight);
        assert!(v_night.iter().all(|v| v.color[0] <= 0.11 && v.color[2] <= 0.16));

        // Two adjacent opaque pixels at (0,0) and (1,0): shared ±X interior wall culled!
        // Total faces = 6 + 6 - 2 = 10 faces (40 verts, 60 indices).
        tex[4..8].copy_from_slice(&[255, 255, 255, 255]); // (1, 0) opaque
        let (v2, i2) = build_fancy_clouds_mesh(&tex, 64, 64, 0.0, 0.0, 0.0, 128.0, [1.0, 1.0, 1.0]);
        assert_eq!(v2.len(), 10 * 4);
        assert_eq!(i2.len(), 10 * 6);
    }

    #[test]
    fn weather_mesh_vanilla_skips_arid_biomes_expands_radius10_and_dims_at_night() {
        // Biome precipitation classification.
        for arid in [2u8, 8, 9, 17, 35, 36, 37, 38, 39, 130, 163, 164, 165, 166, 167] {
            assert_eq!(biome_precipitation(arid), BiomePrecipitation::None);
        }
        for cold in [10u8, 11, 12, 13, 26, 30, 31, 140, 158] {
            assert_eq!(biome_precipitation(cold), BiomePrecipitation::Snow);
        }
        assert_eq!(biome_precipitation(1), BiomePrecipitation::Rain); // Plains

        // Desert emits zero rain and zero snow.
        let mut rv = Vec::new();
        let mut ri = Vec::new();
        let mut sv = Vec::new();
        let mut si = Vec::new();
        build_weather_mesh_vanilla(
            [0.0, 65.0, 0.0],
            1.0,
            20.0,
            WEATHER_RADIUS_FANCY,
            |_, _| biome_precipitation(2),
            |_, _| 60,
            |_, _, _, is_snow| weather_light_rgb(15, 0, 0.2, is_snow),
            &mut rv,
            &mut ri,
            &mut sv,
            &mut si,
        );
        assert!(rv.is_empty() && sv.is_empty());

        // Radius 10 Plains at midnight emits > 300 columns dimmed by moonlight (not fullbright white!).
        build_weather_mesh_vanilla(
            [0.0, 65.0, 0.0],
            1.0,
            20.0,
            WEATHER_RADIUS_FANCY,
            |_, _| biome_precipitation(1),
            |_, _| 60,
            |_, _, _, is_snow| weather_light_rgb(15, 0, 0.2, is_snow),
            &mut rv,
            &mut ri,
            &mut sv,
            &mut si,
        );
        assert!(rv.len() / 4 > 300, "radius 10 should emit >300 columns, got {}", rv.len() / 4);
        assert!(rv.iter().all(|v| v.color[0] < 0.5), "night rain must not be fullbright white");
    }

    #[test]
    fn sky_upper_dome_and_void_hemisphere_split_horizon_and_sub_horizon_black_void() {
        let noon = compute_sky_189(6_000, 0.0);
        let cam = [10.0, 70.0, -5.0];

        // 1. Upper dome covers zenith (+90°) down to horizon (0°), all CCW inward.
        let mut up_v = Vec::new();
        let mut up_i = Vec::new();
        build_sky_upper_dome_mesh(cam, &noon, &mut up_v, &mut up_i);
        assert_eq!(up_v.len(), 33);
        assert_eq!(up_i.len(), 144);
        assert!((up_v[0].pos[1] - (cam[1] + 100.0)).abs() < 1e-4);
        assert!((up_v[17].pos[1] - cam[1]).abs() < 1e-4);
        for tri in up_i.chunks_exact(3) {
            let p0 = Vec3::from(up_v[tri[0] as usize].pos);
            let p1 = Vec3::from(up_v[tri[1] as usize].pos);
            let p2 = Vec3::from(up_v[tri[2] as usize].pos);
            let centroid = (p0 + p1 + p2) / 3.0 - Vec3::from(cam);
            assert!((p1 - p0).cross(p2 - p0).dot(centroid) < 0.0);
        }

        // 2. Lower void hemisphere above horizon (Overworld 63.0 vs Superflat 0.0).
        let mut ow_v = Vec::new();
        let mut ow_i = Vec::new();
        build_sky_void_hemisphere_mesh(cam, &noon, 63.0, &mut ow_v, &mut ow_i);
        assert_eq!(ow_v.len(), 33);
        assert_eq!(ow_i.len(), 144);
        let expected_void_b = (noon.sky_rgb[2] * 0.6 + 0.1).clamp(0.0, 1.0);
        assert!((ow_v[16].color[2] - expected_void_b).abs() < 1e-5);
        assert!(ow_v[0].pos[1] < cam[1], "rim must depress below eye level when cam_y > horizon_y");
        for tri in ow_i.chunks_exact(3) {
            let p0 = Vec3::from(ow_v[tri[0] as usize].pos);
            let p1 = Vec3::from(ow_v[tri[1] as usize].pos);
            let p2 = Vec3::from(ow_v[tri[2] as usize].pos);
            let centroid = (p0 + p1 + p2) / 3.0 - Vec3::from(cam);
            assert!((p1 - p0).cross(p2 - p0).dot(centroid) < 0.0);
        }

        // Superflat horizon (0.0) depresses the rim lower than Overworld (63.0).
        let mut sf_v = Vec::new();
        let mut sf_i = Vec::new();
        build_sky_void_hemisphere_mesh(cam, &noon, 0.0, &mut sf_v, &mut sf_i);
        assert!(sf_v[0].pos[1] < ow_v[0].pos[1]);

        // 3. Below horizon (cam_y < horizon_y) emits pure-black sub-horizon void plane/hemisphere.
        let cam_sub = [10.0, 50.0, -5.0];
        let mut sub_v = Vec::new();
        let mut sub_i = Vec::new();
        build_sky_void_hemisphere_mesh(cam_sub, &noon, 63.0, &mut sub_v, &mut sub_i);
        assert_eq!(sub_v.len(), 33);
        assert_eq!(sub_i.len(), 144);
        assert!(sub_v.iter().all(|v| v.color == [0.0, 0.0, 0.0, 1.0]));
        for tri in sub_i.chunks_exact(3) {
            let p0 = Vec3::from(sub_v[tri[0] as usize].pos);
            let p1 = Vec3::from(sub_v[tri[1] as usize].pos);
            let p2 = Vec3::from(sub_v[tri[2] as usize].pos);
            let centroid = (p0 + p1 + p2) / 3.0 - Vec3::from(cam_sub);
            assert!((p1 - p0).cross(p2 - p0).dot(centroid) < 0.0);
        }

        // Deep void fall (cam_y = -10, horizon_y = 63 -> d0 = -73 < -65) rises black curtain above eye level.
        let cam_void = [0.0, -10.0, 0.0];
        let mut void_v = Vec::new();
        let mut void_i = Vec::new();
        build_sky_void_hemisphere_mesh(cam_void, &noon, 63.0, &mut void_v, &mut void_i);
        assert!(void_v[0].pos[1] > cam_void[1], "deep void black curtain must rise above camera");
        assert!(void_v.iter().all(|v| v.color == [0.0, 0.0, 0.0, 1.0]));
    }

    #[test]
    fn fancy_clouds_no_double_multiply_and_swapped_033_z_offset() {
        // Non-white resource-pack cloud pixel `[128, 64, 200, 255]` must NOT be pre-multiplied
        // into vertex colors because `sky_tex.wgsl` multiplies by `clouds.png` texel RGB.
        let mut tex = vec![0u8; 64 * 64 * 4];
        tex[0..4].copy_from_slice(&[128, 64, 200, 255]);
        let tint = [0.8_f32, 0.9, 1.0];
        let (verts, indices) = build_fancy_clouds_mesh(&tex, 64, 64, 0.0, 0.0, 0.0, 128.33, tint);
        assert_eq!(verts.len(), 6 * 4);
        assert_eq!(indices.len(), 6 * 6);

        // Quad 1 (verts 4..8) is the +Y top face with 1.0x tint (NOT multiplied by 128/255!).
        let top = verts[4].color;
        assert!((top[0] - tint[0]).abs() < 1e-6);
        assert!((top[1] - tint[1]).abs() < 1e-6);
        assert!((top[2] - tint[2]).abs() < 1e-6);
        assert!((top[3] - 0.8).abs() < 1e-6);

        // Fancy clouds include the exact vanilla `+0.33000001311302185` Z cell offset (`RenderGlobal.java:1279`),
        // placing cell (0, 0) at `z0 = -0.33 * 12.0 = -3.96` when `cam_z = 0.0`.
        let min_z = verts.iter().map(|v| v.pos[2]).fold(f32::INFINITY, f32::min);
        let max_z = verts.iter().map(|v| v.pos[2]).fold(f32::NEG_INFINITY, f32::max);
        let expected_z0 = -(0.330_000_013_113_021_85_f32 * CLOUD_CELL_SIZE);
        assert!((min_z - expected_z0).abs() < 1e-4, "min_z={min_z}, expected {expected_z0}");
        assert!((max_z - (expected_z0 + CLOUD_CELL_SIZE)).abs() < 1e-4);

        // Fast clouds (`RenderGlobal.java:1219`) must have NO `+0.33` Z offset (`v_off == 0.0` at cam_z=0).
        let mut fast_v = Vec::new();
        let mut fast_i = Vec::new();
        build_fast_clouds_mesh_colored([0.0, 64.0, 0.0], 0.0, [1.0, 1.0, 1.0], &mut fast_v, &mut fast_i);
        // Find a vertex at world z == 0.0; its V coordinate must be exact 0.0.
        let z0_vert = fast_v
            .iter()
            .find(|v| v.pos[2].abs() < 1e-5)
            .expect("fast clouds must include z=0 grid line");
        assert!(
            z0_vert.uv[1].abs() < 1e-6,
            "fast clouds must not apply +0.33 Z offset, got v={}",
            z0_vert.uv[1]
        );
    }
}
