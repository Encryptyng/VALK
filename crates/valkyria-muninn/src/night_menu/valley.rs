//! Shared title-scene effects and geometry helpers.
use glam::{Vec3, vec3};
use valkyria_particles::{ParticleVertex, sky_mesh::Starfield189};
use valkyria_render::{FrameExtras, LineVertex};
use valkyria_world::ClientWorld;

pub(super) const fn state(id: u16, meta: u16) -> u16 {
    (id << 4) | meta
}
// Local block lighting is baked once on scene changes. Avoid full flood-fills
// across city districts and never allocate new chunks just to light empty air.
pub(super) fn bake_light(world: &mut ClientWorld, x: i32, y: i32, z: i32, radius: i32, peak: i32, falloff: i32) {
    for dx in -radius..=radius {
        let span = radius - dx.abs();
        for dz in -span..=span {
            let (u, w) = (x + dx, z + dz);
            let Some(col) = world.chunks.get_mut(&valkyria_core::ChunkPos::new(u >> 4, w >> 4)) else {
                continue;
            };
            let range = span - dz.abs();
            for dy in -range..=range {
                let v = (y + dy) as usize;
                let Some(Some(sec)) = col.sections.get_mut(v >> 4) else {
                    continue;
                };
                let (i, j, k) = ((u & 15) as usize, v & 15, (w & 15) as usize);
                let level = (peak - falloff * (dx.abs() + dy.abs() + dz.abs())).clamp(0, 15) as u8;
                sec.set_block_light(i, j, k, level.max(sec.get_block_light(i, j, k)));
            }
        }
    }
}

pub(super) fn quad(
    out: &mut Vec<ParticleVertex>,
    indices: &mut Vec<u32>,
    center: Vec3,
    right: Vec3,
    down: Vec3,
    uv: [f32; 2],
    alpha: f32,
) {
    let base = out.len() as u32;
    for (a, b) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
        out.push(ParticleVertex {
            pos: (center + right * (2. * a - 1.) + down * (2. * b - 1.)).to_array(),
            uv: [a * uv[0], b * uv[1]],
            color: [1., 1., 1., alpha],
        });
    }
    indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}
pub(super) fn stars(frame_extras: &mut FrameExtras, eye: Vec3, elapsed_secs: f32) {
    // Retain just the visible sky patch, precomputing static twinkle phase sin/cos once.
    static STARS: std::sync::LazyLock<Vec<([Vec3; 4], f32, f32)>> = std::sync::LazyLock::new(|| {
        let mut stars = Vec::new();
        Starfield189::new().build_star_mesh([0.; 3], 0.5, 0.8, &mut stars, &mut Vec::new());
        stars
            .chunks_exact(4)
            .filter(|quad| {
                let [_, y, z] = quad[0].pos;
                z < -25. && y > -1. && y < 70.
            })
            .map(|quad| {
                let pts = [
                    Vec3::from_array(quad[0].pos),
                    Vec3::from_array(quad[1].pos),
                    Vec3::from_array(quad[2].pos),
                    Vec3::from_array(quad[3].pos),
                ];
                let (sx, cx) = pts[0].x.sin_cos();
                (pts, sx, cx)
            })
            .collect()
    });
    let (st, ct) = (elapsed_secs * 1.35).sin_cos();
    frame_extras.sky_backdrop_verts.reserve(STARS.len() * 4);
    frame_extras.sky_backdrop_indices.reserve(STARS.len() * 6);
    for (pts, sx, cx) in STARS.iter() {
        let base = frame_extras.sky_backdrop_verts.len() as u32;
        let b = 0.73 + 0.15 * (st * cx + ct * sx);
        for p in pts {
            frame_extras.sky_backdrop_verts.push(LineVertex {
                pos: (eye + *p).to_array(),
                color: [b, b, b, b],
            });
        }
        frame_extras
            .sky_backdrop_indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}
/// Shared moonlit sky for the menu worlds. Only the sky geometry is replaced;
/// foreground particles, block light and player textures keep their own passes.
pub(super) fn night(frame: &mut FrameExtras, eye: Vec3, t: f32, delta: f32, moon: [f32; 2]) {
    use valkyria_render::shaderpack::vk_pipeline::ShaderFrameState;

    let mut sky = valkyria_particles::sky::compute_sky_189(18_000, 0.);
    sky.sky_rgb = [0.004, 0.006, 0.016];
    sky.fog_rgb = [0.055, 0.070, 0.113];
    let (_, near, far) = frame.fog_override.unwrap_or((sky.fog_rgb, 48., 180.));
    frame.fog_override = Some((sky.fog_rgb, near, far));
    frame.shader_state = Some(ShaderFrameState {
        menu_moon: Some(moon),
        sun_angle: 0.75,
        world_time: 18_000,
        frame_time: delta.max(0.001),
        frame_time_counter: t,
        sky_color: sky.sky_rgb,
        fog_color: sky.fog_rgb,
        fog_start: near,
        fog_end: far,
        ..Default::default()
    });
    frame.sky = Some(sky);
    frame.sun_verts.clear();
    frame.sun_indices.clear();
    frame.moon_verts.clear();
    frame.moon_indices.clear();
    frame.sky_backdrop_verts.clear();
    frame.sky_backdrop_indices.clear();
    // A black zenith, a faint blue horizon and a narrow silver halo.
    let center = vec3(moon[0], moon[1], -100.);
    const COLS: u32 = 72;
    for row in 0..=24 {
        let y = row as f32 * 5. - 20.;
        let horizon = (1. - (y / 38.).clamp(0., 1.)).powi(3);
        for col in 0..=COLS {
            let at = vec3(col as f32 * 6. - 216., y, -100.);
            let halo = 1. / (1. + at.distance_squared(center) / 53.);
            let color = vec3(0.002, 0.003, 0.009)
                + vec3(0.038, 0.052, 0.092) * horizon
                + vec3(0.14, 0.20, 0.34) * halo;
            frame.sky_backdrop_verts.push(LineVertex {
                pos: (eye + at).to_array(), color: color.extend(1.).to_array(),
            });
            if row > 0 && col > 0 {
                let b = row * (COLS + 1) + col;
                let a = b - COLS - 1;
                frame.sky_backdrop_indices.extend([a-1, a, b-1, b-1, a, b]);
            }
        }
    }
    stars(frame, eye, t);
    quad(&mut frame.moon_verts, &mut frame.moon_indices, eye + center,
        Vec3::X * 13., -Vec3::Y * 13., [0.25, 0.5], 0.94);
}

pub(super) fn castle_sky(
    frame_extras: &mut FrameExtras,
    eye: Vec3,
    elapsed_secs: f32,
    lights: &[Vec3],
    show_player: bool,
) {
    lanterns(frame_extras, elapsed_secs, lights);
    let mut sky = valkyria_particles::sky::compute_sky_189(18000, 0.);
    super::castle::midnight(frame_extras, eye, elapsed_secs);
    super::castle::flight(frame_extras, elapsed_secs);
    sky.sky_rgb = [0.017, 0.022, 0.03];
    sky.fog_rgb = [0.21, 0.23, 0.28];
    frame_extras.fog_override = Some((sky.fog_rgb, 65., 185.));
    frame_extras.sky = Some(sky);
    stars(frame_extras, eye, elapsed_secs);
    quad(
        &mut frame_extras.moon_verts,
        &mut frame_extras.moon_indices,
        eye + vec3(24., 36., -80.),
        Vec3::X * 20.,
        -Vec3::Y * 20.,
        [0.25, 0.5],
        1.,
    );
    if !show_player {
        return;
    }
    quad(
        &mut frame_extras.shadow_verts,
        &mut frame_extras.shadow_indices,
        super::model::FEET + Vec3::Y * 0.012,
        Vec3::X * 0.55,
        Vec3::Z * 0.55,
        [1., 1.],
        0.33,
    );
}

// A soft light sprite in the normal depth-tested additive entity pass.
// Its RGB profile falls off to black, matching the engine's ONE + ONE blend.
pub(super) const GLOW: u64 = u64::from_be_bytes(*b"nightFX1");
pub(super) fn glow_texture() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let d = ((x as f32 - 31.5).hypot(y as f32 - 31.5) / 32.).min(1.);
            let v = ((1. - d).powi(3) * 255.) as u8;
            pixels.extend([v, v, v, 255]);
        }
    }
    pixels
}
fn lanterns(frame_extras: &mut FrameExtras, elapsed_secs: f32, points: &[Vec3]) {
    use valkyria_render::{EntityBatchTexture, LitEntityBatch};
    let est_quads = 13 + points.len() * 2;
    let mut batch = LitEntityBatch::opaque(
        EntityBatchTexture::CachedPlayerSkin(GLOW),
        Vec::with_capacity(est_quads * 4),
        Vec::with_capacity(est_quads * 6),
        15,
        15,
    );
    batch.fullbright = true;
    batch.unshaded = true;
    batch.additive = true;
    super::castle::lights(points, elapsed_secs, |p, r, g| {
        super::seasons::sprite(
            &mut batch,
            p,
            Vec3::X * r,
            -Vec3::Y * r,
            [0.87 * g, 0.94 * g, g, 1.],
            true,
        );
    });
    frame_extras.lit_entity_batches.push(batch);
}
