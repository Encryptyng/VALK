//! A camera-relative dusk sky. The colour field and index buffer are shared by all frames.
use super::super::{castle, model, seasons, valley};
use glam::{Vec3, vec3};
use valkyria_render::{EntityBatchTexture, FrameExtras, LineVertex, LitEntityBatch};
use std::sync::LazyLock;

struct SkyPatch {
    vertices: Vec<LineVertex>,
    indices: Vec<u32>,
}

fn color(x: f32, y: f32) -> Vec3 {
    let horizon = vec3(0.94, 0.45, 0.32);
    let rose = vec3(0.54, 0.27, 0.43);
    let blue = vec3(0.18, 0.20, 0.41);
    let deep = vec3(0.035, 0.047, 0.16);
    let h = y + 3. * (x * 0.026).sin();
    let mut sky = horizon
        .lerp(rose, (h / 17.).clamp(0., 1.))
        .lerp(blue, ((h - 12.) / 23.).clamp(0., 1.))
        .lerp(deep, ((h - 31.) / 46.).clamp(0., 1.));
    // Thin cloud banks catch the last orange light on their lower edges.
    for (base, width, scale) in [(12., 3., 0.14), (22., 2.4, 0.075), (32., 1.8, 0.13), (43., 1.4, 0.045)] {
        let u = (x + base * 9.) * scale;
        let bank = (u * 0.49).sin() + 0.36 * (u * 1.72).sin() + 0.18 * (u * 4.2).cos();
        let above = y - base - 1.6 * (u * 0.76).sin();
        let front = (above / width).abs();
        let cloud = (bank * 1.7 + 0.24 - front).clamp(0., 1.);
        let rim = (1. - (bank * 1.7 + 0.18 - front).abs() * 1.7).max(0.) * (bank * 2.).clamp(0., 1.);
        let weight = (1. - y / 62.).clamp(0., 1.);
        sky = sky.lerp(vec3(0.24, 0.17, 0.36), cloud * weight * 0.76);
        if above < 0. {
            sky += vec3(0.34, 0.18, 0.11) * rim * weight;
        }
    }
    let dusk = 1. / (1. + ((x + 56.) / 48.).powi(2) + ((y - 12.) / 14.).powi(2));
    sky += vec3(0.33, 0.23, 0.08) * dusk;
    let halo = 1. / (1. + ((x - 30.) / 12.).powi(2) + ((y - 57.) / 12.).powi(2));
    sky += vec3(0.28, 0.31, 0.39) * halo;
    sky.lerp(vec3(0.20, 0.16, 0.26), (-y / 11.).clamp(0., 1.))
}

static SKY: LazyLock<SkyPatch> = LazyLock::new(|| {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    // Spend the vertices at the horizon where the pink cloud edges are visible.
    const COLS: u32 = 151;
    for row in 0..=70 {
        let y = match row {
            0 => -56.,
            1 => -12.,
            2..=55 => row as f32 - 3.,
            _ => 52. + (row - 55) as f32 * 4.,
        };
        for col in 0..COLS {
            let u = col as f32 - 75.;
            let x = u * 2. + u.signum() * (u.abs() - 69.).max(0.) * 18.;
            vertices.push(LineVertex {
                pos: [x, y, -100.],
                color: color(x, y).extend(1.).to_array(),
            });
            if col > 0 && row > 0 {
                let b = row * COLS + col;
                let a = b - COLS;
                indices.extend([a - 1, a, b - 1, b - 1, a, b]);
            }
        }
    }
    SkyPatch { vertices, indices }
});

pub(in super::super) fn draw(frame: &mut FrameExtras, eye: Vec3, time: f32, lights: &[Vec3], player: bool) {
    let mut sky = valkyria_particles::sky::compute_sky_189(13900, 0.);
    sky.sky_rgb = [0.07, 0.09, 0.21];
    sky.fog_rgb = [0.36, 0.30, 0.48];
    frame.fog_override = Some((sky.fog_rgb, 102., 312.));
    frame.sky = Some(sky);
    frame.sky_backdrop_verts.extend(SKY.vertices.iter().map(|v| LineVertex {
        pos: (eye + Vec3::from_array(v.pos)).to_array(),
        color: v.color,
    }));
    frame.sky_backdrop_indices.extend_from_slice(&SKY.indices);
    // Sparse points fade into the warm haze beneath the upper sky.
    for i in 1..=230 {
        let n = i as f32;
        let x = 270. * ((n * 0.618034).fract() - 0.5);
        let y = 18. + 65. * (n * 0.73951).fract();
        if y < 32. {
            continue;
        }
        let k = 0.56 + 0.13 * (time * 1.1 + n).sin();
        let r = 0.07 + 0.17 * (n * 0.453).fract().powi(5);
        let base = frame.sky_backdrop_verts.len() as u32;
        for (u, v) in [(0., 1.), (1., 0.), (0., -1.), (-1., 0.)] {
            frame.sky_backdrop_verts.push(LineVertex {
                pos: (eye + vec3(x + r * u, y + r * v, -100.)).to_array(),
                color: [k, k, 1.15 * k, 1.],
            });
        }
        frame
            .sky_backdrop_indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    valley::quad(
        &mut frame.moon_verts,
        &mut frame.moon_indices,
        eye + vec3(30., 57., -100.),
        Vec3::X * 16.,
        -Vec3::Y * 16.,
        [0.25, 0.5],
        1.,
    );
    let mut lamps = LitEntityBatch::opaque(
        EntityBatchTexture::CachedPlayerSkin(valley::GLOW),
        Vec::with_capacity(lights.len() * 4),
        Vec::with_capacity(lights.len() * 6),
        15,
        15,
    );
    lamps.fullbright = true;
    lamps.unshaded = true;
    lamps.additive = true;
    for &p in lights {
        let near = p.z > 0.;
        let radius = if near { 1.5 } else { 3.5 };
        let strength = if near { 0.6 } else { 0.48 };
        let g = strength * (1. + 0.06 * (time * 3.1 + p.x + p.y).sin());
        let center = p + (eye - p).normalize() * if near { 0.1 } else { 1.65 };
        seasons::sprite(
            &mut lamps,
            center,
            Vec3::X * radius,
            -Vec3::Y * radius,
            [g, g * 0.5, g * 0.13, 1.],
            true,
        );
    }
    frame.lit_entity_batches.push(lamps);
    let mut smoke = LitEntityBatch::translucent(
        EntityBatchTexture::CachedPlayerSkin(valley::GLOW),
        Vec::with_capacity(220),
        Vec::with_capacity(330),
        15,
        15,
        true,
    );
    for x in super::town::FLUES {
        seasons::chimney(&mut smoke, vec3((x - 63) as f32, 83., -165.), time);
    }
    frame.lit_entity_batches.push(smoke);
    castle::flight(frame, time);
    if player {
        valley::quad(
            &mut frame.shadow_verts,
            &mut frame.shadow_indices,
            model::FEET + Vec3::Y * 0.012,
            Vec3::X * 0.56,
            Vec3::Z * 0.56,
            [1., 1.],
            0.46,
        );
    }
}
