//! Landscape builders share a lighting bake and live atmospheric effects.
pub(super) mod dunes;
mod fir;
pub(super) mod frost;
pub(super) mod lake;
pub(super) mod sakura;
use super::{
    Scene,
    model::FEET,
    valley::{self, state},
};
use glam::{Vec3, vec3};
use valkyria_models::EntityVertex;
use valkyria_render::{EntityBatchTexture, FrameExtras, LineVertex, LitEntityBatch};
use valkyria_world::ClientWorld;

const GRASS: u16 = state(2, 0);
const SNOW: u16 = state(80, 0);
const STONE: u16 = state(98, 0);
const LOG: u16 = state(17, 1);
const PINE: u16 = state(18, 5);
const RED: u16 = state(159, 14);
const DARK: u16 = state(5, 5);
const LAMP: u16 = state(89, 0);
const SAND: u16 = state(24, 2);
const GOLD: u16 = state(41, 0);
const BLUE: u16 = state(22, 0);
const RAIL: u16 = state(85, 0);

type Set = (ClientWorld, Vec<Vec3>);

fn noise(x: i32, z: i32) -> i32 {
    let n = (x as u32).wrapping_mul(7919) ^ (z as u32).wrapping_mul(131);
    ((n ^ (n >> 7)).wrapping_mul(2654435761) >> 24) as i32
}

fn finish(mut world: ClientWorld, lamps: &[(i32, i32, i32)]) -> Set {
    let mut lights = Vec::with_capacity(lamps.len());
    for &(x, y, z) in lamps {
        world.set_block(x, y, z, LAMP);
        lights.push(vec3(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 1.08));
    }
    for &(x, y, z) in lamps {
        valley::bake_light(&mut world, x, y, z, 4, 15, 3);
    }
    world.dirty_chunks.extend(world.chunks.keys().copied());
    (world, lights)
}

fn blossom(world: &mut ClientWorld, x: i32, y: i32, z: i32, r: i32) {
    for a in -r..=r {
        for b in -r..=r {
            let n = noise(x + a, z + b);
            let d = a * a + b * b;
            if d > r * r + n % 3 {
                continue;
            }
            let bottom = if n % 7 == 0 { -2 } else { -1 };
            let top = if d < r * r / 2 { 1 } else { 0 };
            for h in bottom..=top {
                let block = match (n + h).rem_euclid(11) {
                    0..=2 if h < 0 => state(95, 6),
                    3 if h <= 0 => state(35, 2),
                    4 | 5 if h >= 0 => state(35, 0),
                    _ => state(35, 6),
                };
                if world.get_block(x + a, y + h, z + b) == 0 {
                    world.set_block(x + a, y + h, z + b, block);
                }
            }
        }
    }
}

fn sky(frame_extras: &mut FrameExtras, scene: Scene, eye: Vec3, elapsed_secs: f32) {
    let (horizon, zenith, sun, time) = match scene {
        Scene::Lake => (
            vec3(0.57, 0.67, 0.85),
            vec3(0.04, 0.085, 0.24),
            vec3(0., 47., -100.),
            16000,
        ),
        Scene::Frost => (
            vec3(0.32, 0.39, 0.61),
            vec3(0.022, 0.039, 0.116),
            vec3(2., 38., -100.),
            18000,
        ),
        Scene::Sakura => (
            vec3(1., 0.72, 0.78),
            vec3(0.43, 0.35, 0.70),
            vec3(22., 44., -100.),
            23200,
        ),
        _ => (
            vec3(1., 0.58, 0.26),
            vec3(0.32, 0.13, 0.41),
            vec3(32., 41., -100.),
            12300,
        ),
    };
    let mut sky = valkyria_particles::sky::compute_sky_189(time, 0.);
    sky.sky_rgb = zenith.to_array();
    sky.fog_rgb = horizon.to_array();
    let (near, far) = match scene {
        Scene::Lake => (38., 195.),
        Scene::Frost => (31., 111.),
        Scene::Sakura => (60., 174.),
        _ => (37., 196.),
    };
    frame_extras.fog_override = Some((sky.fog_rgb, near, far));
    frame_extras.sky = Some(sky);
    // A distant sky plane, always relative to the camera. Precompute static indices and
    // hoist column-only / row-only trig, sqrt, and lerp terms out of the sky grid!
    const ROWS: usize = 30;
    const COLS: usize = 116;
    static SKY_INDICES: std::sync::LazyLock<Vec<u32>> = std::sync::LazyLock::new(|| {
        let mut idx = Vec::with_capacity((ROWS - 1) * COLS * 6);
        for j in 1..ROWS {
            for i in 1..=COLS {
                let b = (j * (COLS + 1) + i) as u32;
                let a = b - COLS as u32 - 1;
                idx.extend_from_slice(&[a - 1, a, b - 1, b - 1, a, b]);
            }
        }
        idx
    });
    let mut col_x = [0.0f32; COLS + 1];
    let mut col_dx2 = [0.0f32; COLS + 1];
    let mut col_a = [0.0f32; COLS + 1];
    let mut col_b = [0.0f32; COLS + 1];
    let mut col_c = [0.0f32; COLS + 1];
    let is_frost = scene == Scene::Frost;
    for i in 0..=COLS {
        let x = (i as f32 - COLS as f32 * 0.5) * 4.;
        col_x[i] = x;
        let dx = (x - sun.x) * 0.041;
        col_dx2[i] = dx * dx;
        if is_frost {
            let u = x * 0.059 + elapsed_secs * 0.15;
            let (su, cu) = u.sin_cos();
            col_a[i] = 41. + 10. * su + 3. * (1.7 * u).cos();
            col_b[i] = (0.46 + 0.12 * (x * 0.67 + elapsed_secs * 0.3).sin()) * (0.6 + 0.4 * cu);
        } else {
            col_a[i] = (x * 0.115 + elapsed_secs * 0.04).cos();
            let (sx, cx) = (x * 0.04).sin_cos();
            col_b[i] = sx;
            col_c[i] = cx;
        }
    }
    let base_v = frame_extras.sky_backdrop_verts.len() as u32;
    frame_extras.sky_backdrop_verts.reserve(ROWS * (COLS + 1));
    let sun_tint = vec3(0.42, 0.28, 0.16);
    let aurora_tint = vec3(0.11, 0.72, 0.70);
    let band_tint = vec3(0.19, 0.11, 0.09);
    for j in 0..ROWS {
        let y = j as f32 * 4. - 16.;
        let h = (y / 52.).clamp(0., 1.);
        let row_rgb = horizon.lerp(zenith, h.sqrt());
        let dy = (y - sun.y) * 0.058;
        let dy2 = 1. + dy * dy;
        if is_frost {
            for i in 0..=COLS {
                let mut rgb = row_rgb + sun_tint / (dy2 + col_dx2[i]);
                let aurora_distance = (y - col_a[i]) * 0.12;
                let aurora_strength = col_b[i] / (1. + aurora_distance * aurora_distance);
                rgb += aurora_tint * aurora_strength;
                frame_extras.sky_backdrop_verts.push(LineVertex {
                    pos: [eye.x + col_x[i], eye.y + y, eye.z - 110.],
                    color: [rgb.x, rgb.y, rgb.z, 1.],
                });
            }
        } else {
            let (sy, cy) = (y * 0.72).sin_cos();
            let row_band_extra = 0.26 * (y * 2.7).sin() - 1.08;
            let band_scale = band_tint * h;
            for i in 0..=COLS {
                let mut rgb = row_rgb + sun_tint / (dy2 + col_dx2[i]);
                let band = (sy * col_c[i] + cy * col_b[i]) + col_a[i] + row_band_extra;
                if band > 0. {
                    rgb += band_scale * band;
                }
                frame_extras.sky_backdrop_verts.push(LineVertex {
                    pos: [eye.x + col_x[i], eye.y + y, eye.z - 110.],
                    color: [rgb.x, rgb.y, rgb.z, 1.],
                });
            }
        }
    }
    let idx = &*SKY_INDICES;
    if base_v == 0 {
        frame_extras.sky_backdrop_indices.extend_from_slice(idx);
    } else {
        frame_extras.sky_backdrop_indices.reserve(idx.len());
        frame_extras
            .sky_backdrop_indices
            .extend(idx.iter().map(|&k| base_v + k));
    }
    if matches!(scene, Scene::Frost | Scene::Lake) {
        valley::stars(frame_extras, eye, elapsed_secs);
        valley::quad(
            &mut frame_extras.moon_verts,
            &mut frame_extras.moon_indices,
            eye + sun,
            Vec3::X * 16.,
            -Vec3::Y * 16.,
            [0.25, 0.5],
            1.,
        );
    } else {
        valley::quad(
            &mut frame_extras.sun_verts,
            &mut frame_extras.sun_indices,
            eye + sun,
            Vec3::X * 22.,
            -Vec3::Y * 22.,
            [1., 1.],
            1.,
        );
    }
}

pub(super) fn sprite(batch: &mut LitEntityBatch, center: Vec3, right: Vec3, down: Vec3, color: [f32; 4], glow: bool) {
    let base = batch.verts.len() as u32;
    for (u, v) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
        batch.verts.push(EntityVertex {
            pos: (center + right * (2. * u - 1.) + down * (2. * v - 1.)).to_array(),
            normal: [0., 0., 1.],
            uv: if glow { [u, v] } else { [0.5; 2] },
            color,
        });
    }
    batch
        .indices
        .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

pub(super) fn draw(
    frame_extras: &mut FrameExtras,
    scene: Scene,
    eye: Vec3,
    elapsed_secs: f32,
    lights: &[Vec3],
    show: bool,
) {
    draw_scene(frame_extras, scene, eye, elapsed_secs, lights, show, false);
}

// Reuse the sky, weather and lamp shaders, excluding props attached to a specific map.
pub(super) fn draw_studio(
    frame_extras: &mut FrameExtras,
    scene: Scene,
    eye: Vec3,
    elapsed_secs: f32,
    lights: &[Vec3],
    show: bool,
) {
    draw_scene(frame_extras, scene, eye, elapsed_secs, lights, show, true);
}

fn draw_scene(
    frame_extras: &mut FrameExtras,
    scene: Scene,
    eye: Vec3,
    elapsed_secs: f32,
    lights: &[Vec3],
    show: bool,
    studio: bool,
) {
    sky(frame_extras, scene, eye, elapsed_secs);
    let tex = EntityBatchTexture::CachedPlayerSkin(valley::GLOW);
    let glow_count = lights.len()
        + if !studio && scene == Scene::Frost {
            fir::glow_count()
        } else {
            0
        };
    let mut lamps = LitEntityBatch::opaque(
        tex,
        Vec::with_capacity(glow_count * 4),
        Vec::with_capacity(glow_count * 6),
        15,
        15,
    );
    lamps.fullbright = true;
    lamps.unshaded = true;
    lamps.additive = true;
    for &p in lights {
        let radius = if !studio && scene == Scene::Frost {if p.z < -29. {3.6} else {1.8}} else {((eye.z - p.z) * 0.041).clamp(1.45, 3.8)};
        let g = if !studio && scene == Scene::Frost {
            0.88 + 0.055 * (elapsed_secs * 2.7 + p.x + p.z).sin()
        } else {
            0.54 + 0.05 * (elapsed_secs * 3. + p.x + p.y).sin()
        };
        sprite(
            &mut lamps,
            p,
            Vec3::X * radius,
            -Vec3::Y * radius,
            [g, g * 0.5, g * 0.16, 1.],
            true,
        );
    }
    if !studio && scene == Scene::Frost {
        frost::light_pools(&mut lamps,elapsed_secs);
        fir::draw(frame_extras, &mut lamps, elapsed_secs);
    }
    if scene == Scene::Lake {
        super::mist::draw(frame_extras, elapsed_secs, false);
        for i in 0..38 {
            let phase = i as f32 * 2.39;
            let a = elapsed_secs * 0.52 + phase;
            let p = vec3(
                5. + phase.sin() * 10. + 0.6 * a.cos(),
                64.2 + 0.53 * (1.7 * a).sin(),
                1. + 6. * phase.cos(),
            );
            let k = (0.5 + 0.5 * (2.5 * a).sin()).powi(2);
            for (r, g) in [(0.37, k * 0.52), (0.065, k * 2.5)] {
                sprite(
                    &mut lamps,
                    p,
                    Vec3::X * r,
                    -Vec3::Y * r,
                    [g, g * 0.85, g * 0.16, 1.],
                    true,
                );
            }
        }
    }
    frame_extras.lit_entity_batches.push(lamps);

    let count = match scene {
        Scene::Sakura => 90,
        Scene::Lake => 0,
        Scene::Frost => 370,
        _ => 55,
    };
    let mut motes = LitEntityBatch::translucent(
        tex,
        Vec::with_capacity(count * 4),
        Vec::with_capacity(count * 6),
        15,
        15,
        true,
    );
    for i in 0..count {
        let n = i as f32;
        let seed = noise(i as i32, 7) as f32 / 256.;
        let a = n * 2.39996 + elapsed_secs * (0.65 + seed);
        let z = 10. - (n * 0.75488).fract() * if scene == Scene::Frost { 32. } else { 20. };
        let x = (n * 0.618034).fract() * 29. - 9.;
        let fall = (seed + elapsed_secs * (0.056 + seed * 0.03)).fract();
        let (s, c) = a.sin_cos();
        let (p, r, color) = match scene {
            Scene::Sakura => (
                vec3(x + 1.4 * s, 73. - 11. * fall + 0.2 * c, z),
                0.042,
                [1., 0.61 + seed * 0.22, 0.83, 0.94],
            ),
            Scene::Frost => (vec3(x + s, 81. - 23. * fall, z), 0.027, [0.90, 0.95, 1., 0.80]),
            _ => (
                vec3(23. - 32. * fall, 63. + 4. * seed + 0.34 * s, z),
                0.018,
                [1., 0.82, 0.46, 0.67],
            ),
        };
        let stretch = if scene == Scene::Sakura {
            0.72 + 0.25 * (a * 3.).cos()
        } else {
            1.
        };
        sprite(
            &mut motes,
            p,
            vec3(c, s, 0.) * r,
            vec3(s, -c, 0.) * r * stretch,
            color,
            false,
        );
    }
    if !studio && scene == Scene::Sakura {
        // Fallen petals on the grass, with a clear patch where the player sits.
        for i in 0..115 {
            let x = 7. + noise(i, 42) as f32 / 51.;
            let z = 8. + noise(i, 63) as f32 / 52.;
            if x + z < 18. || (x - 10.3).hypot(z - 10.7) < 0.65 {
                continue;
            }
            let (s, c) = (i as f32 * 2.39).sin_cos();
            sprite(
                &mut motes,
                vec3(x, 65.008, z),
                vec3(c, 0., s) * 0.042,
                vec3(-s, 0., c) * 0.031,
                [1., 0.65 + 0.07 * (i % 4) as f32, 0.83, 0.94],
                false,
            );
        }
    }
    if !studio && scene == Scene::Lake {
        lake::spray(&mut motes, elapsed_secs);
    }
    if !studio && scene == Scene::Frost {
        frost::chimneys(&mut motes, elapsed_secs);
    }
    if !motes.verts.is_empty() {
        frame_extras.lit_entity_batches.push(motes);
    }
    if show {
        let center = if !studio && scene == Scene::Sakura {
            FEET + (eye - FEET).with_y(0.).normalize() * 0.22
        } else {
            FEET
        };
        valley::quad(
            &mut frame_extras.shadow_verts,
            &mut frame_extras.shadow_indices,
            center + Vec3::Y * 0.012,
            Vec3::X * 0.55,
            Vec3::Z * 0.55,
            [1., 1.],
            0.38,
        );
    }
}

// Low-opacity voxel puffs widen as they rise and drift with the wind.
pub(super) fn chimney(batch: &mut LitEntityBatch, at: Vec3, time: f32) {
    for i in 0..11 {
        let n = i as f32;
        let life = (n / 11. + time * 0.13 + at.x * 0.16).rem_euclid(1.);
        let ripple = (n * 2.1 + time * 0.74).sin();
        let p = at + vec3(life * (3.6 + 1.6 * ripple), life * 12., 0.);
        let size = 0.62 + life * 1.48;
        let alpha = 0.26 * (1. - life).powi(2);
        sprite(
            batch,
            p,
            Vec3::X * size,
            -Vec3::Y * size,
            [0.77, 0.79, 0.86, alpha],
            false,
        );
    }
}
