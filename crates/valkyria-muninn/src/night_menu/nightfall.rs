//! Moonlit lakeshore. The skyline is vertex colour; the moon is the base game's first phase.
use super::{lighting, model, seasons::sprite, valley};
use glam::{Vec3, vec3};
use valkyria_models::EntityVertex;
use valkyria_render::{EntityBatchTexture, FrameExtras, LineVertex, LitEntityBatch};
use serde::Deserialize;
use std::sync::LazyLock;
const BASE: Vec3 = vec3(0., 65., 0.);
const MOON: Vec3 = vec3(-2., 26., -92.);
const WATER: f32 = -1.24;
#[derive(Deserialize)]
pub(super) struct Night {
    #[serde(skip)]
    pub hide_player: bool,
    seat: [f32; 3],
    yaw: f32,
    #[serde(default)]
    windows: Vec<[f32; 3]>,
    #[serde(default)]
    emitters: Vec<Emitter>,
    #[serde(default)]
    chimneys: Vec<[f32; 3]>,
    #[serde(default)]
    blossoms: Vec<[f32; 3]>,
}
#[derive(Deserialize)]
struct Emitter {
    at: [f32; 3],
    rgb: [f32; 3],
    radius: f32,
    #[serde(default)]
    halo: f32,
}

// Voxel traversal from an exposed surface to a light. Opaque blocks stop
// the ray, including roof overhangs. Windows pass light into the street.
fn clear_path(world: &valkyria_world::ClientWorld, start: Vec3, end: Vec3) -> bool {
    use valkyria_world::block_registry::block_props;
    let delta = end - start;
    let mut cell = start.floor().as_ivec3();
    let target = end.floor().as_ivec3();
    let step = delta.signum().as_ivec3();
    let stride = delta.abs().max(Vec3::splat(1e-7)).recip();
    let mut t = (cell.as_vec3() + step.max(glam::IVec3::ZERO).as_vec3() - start).abs() * stride;
    for k in 0..3 {
        if cell[k] == target[k] {
            t[k] = f32::INFINITY;
        }
    }
    loop {
        if block_props(world.get_block(cell.x, cell.y, cell.z)).opaque {
            return false;
        }
        if cell == target {
            return true;
        }
        let axis = if t.x <= t.y && t.x <= t.z {
            0
        } else if t.y <= t.z {
            1
        } else {
            2
        };
        cell[axis] += step[axis];
        t[axis] = if cell[axis] == target[axis] {
            f32::INFINITY
        } else {
            t[axis] + stride[axis]
        };
    }
}

impl Night {
    // Sample the accessible sky at block corners. Walls, eaves and bridge
    // supports occlude both moonlight and the diffuse light at their feet.
    pub fn sky_access(world: &valkyria_world::ClientWorld, center: Vec3, n: Vec3) -> [f32; 4] {
        use valkyria_world::block_registry::block_props;
        let up = if n.y != 0. { -n.y * Vec3::Z } else { Vec3::Y };
        let right = up.cross(n);
        let start = center + n * 0.02;
        let solid = |p: Vec3| {
            let b = p.floor().as_ivec3();
            block_props(world.get_block(b.x, b.y, b.z)).opaque
        };
        let direction = vec3(-0.022, 0.283, -1.);
        let sky = if n.dot(direction) > 0. && !clear_path(world, start, start + direction * 8.) {
            0.62
        } else {
            1.
        };
        [(-1., 1.), (-1., -1.), (1., -1.), (1., 1.)].map(|(x, y)| {
            let a = right * x * 0.66;
            let b = up * y * 0.66;
            let x = solid(start + a);
            let y = solid(start + b);
            let levels = if x && y {
                3
            } else {
                u8::from(x) + u8::from(y) + u8::from(solid(start + a + b))
            };
            sky * (1. - levels as f32 * 0.141)
        })
    }
    pub fn bake_face(
        &self,
        world: &valkyria_world::ClientWorld,
        center: Vec3,
        n: Vec3,
        extent: Vec3,
    ) -> [Vec3; 4] {
        let mut out = [Vec3::ZERO; 4];
        let up = if n.y != 0. { -n.y * Vec3::Z } else { Vec3::Y };
        let right = up.cross(n);
        for source in &self.emitters {
            let at = Vec3::from_array(source.at) + BASE;
            let d = at - center;
            let radius2 = source.radius * source.radius;
            if d.length_squared() > radius2 || d.dot(n) <= 0. {
                continue;
            }
            let center_clear = clear_path(world, center + n * 0.012, at);
            if !center_clear && d.length_squared() > 16. {
                continue;
            }
            for (i, (x, y)) in [(-0.5, 0.5), (-0.5, -0.5), (0.5, -0.5), (0.5, 0.5)]
                .into_iter()
                .enumerate()
            {
                let offset = (right * x + up * y) * extent;
                let ray = d - offset;
                let r2 = ray.length_squared();
                let cosine = ray.normalize_or_zero().dot(n).max(0.);
                let atten = (1. - r2 / radius2).max(0.).powi(2) / (1. + 0.127 * r2);
                if atten < 0.003 {
                    continue;
                }
                let edge_clear = clear_path(world, center + offset * 0.84 + n * 0.012, at);
                let visible = match (center_clear, edge_clear) {
                    (true, true) => 1.,
                    (true, false) => 0.22,
                    (false, true) => 0.52,
                    (false, false) => 0.,
                };
                out[i] += Vec3::from_array(source.rgb) * atten * (0.39 + cosine * 1.11) * visible;
            }
        }
        out
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.blossoms.len() > 12
            || self.blossoms.iter().flatten().any(|v| v.abs() > 128.)
            || self.chimneys.len() > 16
            || self.chimneys.iter().flatten().any(|v| v.abs() > 128.)
            || self.emitters.len() > 96
            || self.emitters.iter().any(|e| {
                !(0.1..=12.).contains(&e.radius)
                    || !(0.0..=1.).contains(&e.halo)
                    || e.at.iter().any(|v| v.abs() > 128.)
                    || e.rgb.iter().any(|v| !(0.0..=8.).contains(v))
            })
            || self.windows.len() > 128
            || self.yaw.abs() > 360.
            || self
                .windows
                .iter()
                .chain([&self.seat])
                .flatten()
                .any(|v| v.abs() > 64.)
        {
            return Err("Invalid night scene".into());
        }
        Ok(())
    }
    pub fn visibility(&self, lamp: Vec3, fast: bool) -> lighting::Visibility {
        lighting::Visibility::new(
            lamp,
            (!self.hide_player).then_some((self.seat.into(), self.yaw)),
            fast,
        )
    }
    pub fn view(
        &self,
        eye: Vec3,
        aspect: f32,
        t: f32,
        mx: f32,
        my: f32,
        pitch: f32,
    ) -> model::View {
        let dx = 0.049 * (t * 0.196).sin() + 0.058 * mx;
        let dz = 0.023 * (t * 0.187).sin() + 2.62 * (1.71 / aspect - 1.).clamp(0., 0.77);
        model::View {
            eye: eye + vec3(dx, 0.022 * (t * 0.224).sin() - 0.024 * my, dz),
            yaw: 180. - dx * 11.4,
            pitch: pitch + my * 0.44,
        }
    }
    // Place the player in the free space beside the centered 200-unit title
    // stack. Scale the camera distance only if the lamp would leave the frame.
    pub fn frame_title(&self, view: &mut model::View, res: valkyria_ui::ScaledResolution) {
        let w = res.display_width.max(1) as f32;
        let h = res.display_height.max(1) as f32;
        let focal = 0.5 * h / (model::FOV.to_radians() * 0.5).tan();
        let half = 100. * res.scale_factor as f32;
        let gutter = (0.5 * w - half).max(0.16 * w);
        let distance = (1.74 * focal / gutter).clamp(0., 5.85);
        let extra = (distance - (view.eye.z - self.seat[2])).max(0.);
        view.eye.z += extra;
        let margin =
            (0.30 * gutter).min(gutter - 1.18 * focal / (view.eye.z - self.seat[2]).max(1.));
        let target = (half + margin.max(0.22 * gutter)) / focal;
        let offset = target * (view.eye.z - self.seat[2]) - (self.seat[0] - view.eye.x);
        view.eye.x -= offset.clamp(0., 2.8);
    }

    pub fn paint(&self, p: Vec3, n: Vec3, plane: bool) -> Vec3 {
        let sun = n.dot(vec3(-0.43, 0.67, -0.63)).max(0.);
        let moon = vec3(0.39, 0.621, 1.027) * sun * (0.57 + 0.43 * (p.x * 1.52).cos().abs());
        let ambient = vec3(0.156, 0.191, 0.366) + vec3(0.042, 0.083, 0.145) * n.y;
        let dist = (p.z.abs() * 0.15).clamp(0., 1.);
        let mut light = ambient + moon;
        if p.z < -27. && p.z > -52. && p.y < 11. && p.x.abs() < 22. {
            for w in &self.windows {
                if (w[0] - p.x).abs() > 1.65 || (w[2] - p.z).abs() > 1.5 {
                    continue;
                }
                let r2 = p.distance_squared((*w).into());
                light += vec3(1.75, 0.64, 0.102) * (1. - r2 * 0.36).max(0.) / (0.44 + r2 * 2.7);
            }
        }
        if !self.emitters.is_empty() && p.z < -9. && p.z > -72. && p.x.abs() < 29. {
            let moonlit = (0.4 + 0.6 * n.y.max(0.)) * (0.7 + 0.3 * (p.x * 1.1 + p.z * 0.68).cos());
            light += vec3(0.205, 0.38, 0.59) * moonlit;
        }
        if p.z < -75. && p.y > 6. {
            light += vec3(0.25, 0.42, 0.71) * ((p.y - 6.) * 0.185).clamp(0., 1.);
        }
        if !self.hide_player && n.y > 0.9 && (p.y - self.seat[1]).abs() < 0.008 {
            // Contact on the log below the sitting player and the lamp.
            let delta = p - Vec3::from_array(self.seat);
            light *= 1. - 0.59 * (-(delta.x * delta.x * 4.9 + delta.z * delta.z * 12.)).exp();
        }
        light * if plane { 1.31 } else { 1. } * (1. - dist * 0.34)
    }
    pub fn draw(
        &self,
        frame: &mut FrameExtras,
        t: f32,
        view: &model::View,
        slim: bool,
        layers: u8,
        fast: bool,
        lamp: Vec3,
    ) {
        let eye = view.eye;
        let flame = lighting::Flame::at(t);
        frame.cinematic_lights = Some(flame.uniforms());
        let mut lake = LitEntityBatch::opaque(
            EntityBatchTexture::CinematicLake,
            Vec::with_capacity(4),
            vec![0, 1, 2, 0, 2, 3],
            15,
            15,
        );
        lake.fullbright = true;
        lake.no_fog = true;
        for (x, z) in [(-110., -82.), (-110., 2.), (110., 2.), (110., -82.)] {
            lake.verts.push(EntityVertex {
                pos: [x, BASE.y + WATER, z],
                uv: [x, z],
                normal: [eye.y - BASE.y - WATER, if fast { 1. } else { 0. }, t],
                color: [
                    MOON.x / -MOON.z,
                    MOON.y / -MOON.z,
                    0.5 * (flame.village[0] + flame.village[1]) - 1.,
                    1.,
                ],
            });
        }
        frame.lit_entity_batches.push(lake);
        let mut sky = valkyria_particles::sky::compute_sky_189(18000, 0.);
        sky.sky_rgb = [0.012, 0.025, 0.073];
        sky.fog_rgb = [0.145, 0.243, 0.396];
        frame.fog_override = Some((sky.fog_rgb, 9., 98.));
        frame.sky = Some(sky);
        let start = frame.sky_backdrop_verts.len();
        frame.sky_backdrop_verts.extend_from_slice(&SKY.0);
        for vertex in &mut frame.sky_backdrop_verts[start..] {
            vertex.pos[0] += eye.x;
            vertex.pos[1] += eye.y;
            vertex.pos[2] += eye.z;
        }
        frame.sky_backdrop_indices.extend_from_slice(&SKY.1);
        let mut moon = LitEntityBatch::opaque(
            EntityBatchTexture::Cinematic,
            Vec::with_capacity(4),
            Vec::with_capacity(6),
            15,
            15,
        );
        moon.additive = true;
        moon.no_fog = true;
        moon.unshaded = true;
        moon.fullbright = true;
        for (u, v) in [(0., 0.), (0., 1.), (1., 1.), (1., 0.)] {
            let p = eye + MOON + vec3((u - 0.5) * 25., (0.5 - v) * 25., 0.);
            moon.verts.push(EntityVertex {
                pos: p.to_array(),
                normal: [0., 0., 1.],
                uv: [0.5 + u * 0.125, v * 0.125],
                color: [0.78, 0.806, 0.832, 1.],
            });
        }
        moon.indices.extend([0, 1, 2, 0, 2, 3]);
        frame.lit_entity_batches.push(moon);
        let light = BASE + lamp;
        if !self.hide_player {
            frame.lit_entity_batches.push(model::seated(
                BASE + Vec3::from_array(self.seat),
                self.yaw,
                t,
                slim,
                layers,
                light,
            ));
        }
        let mut fx = LitEntityBatch::opaque(
            EntityBatchTexture::CachedPlayerSkin(valley::GLOW),
            Vec::with_capacity(2176),
            Vec::with_capacity(3264),
            15,
            15,
        );
        fx.fullbright = true;
        fx.unshaded = true;
        fx.additive = true;
        fx.no_fog = true;
        let pulse = flame.gain;
        for (size, k) in [(0.94, 0.30), (0.47, 0.49), (0.21, 0.51)] {
            sprite(
                &mut fx,
                light + flame.offset() * 0.49 + vec3(-0.025, 0.012, 0.174),
                Vec3::X * size,
                -Vec3::Y * size,
                [k * pulse, k * 0.49 * pulse, k * 0.12 * pulse, 1.],
                true,
            );
        }
        // Dust briefly picks up the lantern colour as it crosses the light.
        if !fast {
            for i in 0..15 {
                let f = i as f32;
                let age = (t * 0.17 + f * 0.618).fract();
                let phase = f * 4.79 + t * 0.88;
                let offset = vec3(
                    0.31 * phase.cos() - 0.08,
                    age * 0.78 - 0.18,
                    0.24 + 0.15 * (phase * 1.12).sin(),
                );
                let b = (age * std::f32::consts::PI).sin() * pulse * 0.72;
                let size = 0.009 + 0.006 * (f * 0.32).sin().abs();
                sprite(
                    &mut fx,
                    light + offset,
                    Vec3::X * size,
                    -Vec3::Y * size,
                    [b, b * 0.57, b * 0.16, 1.],
                    true,
                );
            }
        }
        for (i, p) in self.windows.iter().enumerate() {
            let size = 2.17 + 0.15 * (t + i as f32 * 2.7).sin();
            sprite(
                &mut fx,
                BASE + Vec3::from_array(*p) + Vec3::Z * 0.12,
                Vec3::X * size,
                -Vec3::Y * size,
                [0.77, 0.326, 0.087, 1.],
                true,
            );
        }
        for (i, light) in self
            .emitters
            .iter()
            .enumerate()
            .filter(|(_, l)| l.halo > 0.)
        {
            let origin = BASE + Vec3::from_array(light.at) + Vec3::Z * 0.35;
            let pulse = light.halo
                * flame.distant(light.at.into())
                * (0.95 + 0.05 * (t * 3.1 + i as f32 * 1.7).sin());
            let shapes = if light.halo < 0.2 {
                [(3.7, 0.79), (1.8, 0.44)]
            } else {
                [(2.01, 0.44), (0.61, 1.06)]
            };
            for (size, gain) in shapes {
                let v = pulse * gain;
                sprite(
                    &mut fx,
                    origin,
                    Vec3::X * size,
                    -Vec3::Y * size,
                    [v, v * 0.54, v * 0.155, 1.],
                    true,
                );
            }
        }
        if !fast {
            // Lightweight drifting petals in front of the flowering canopy.
            for tree in &self.blossoms {
                let origin = BASE + Vec3::from_array(*tree);
                for i in 0..27 {
                    let k = i as f32;
                    let age =
                        (t * (0.092 + 0.078 * (k * 0.797).fract()) + (k * 0.618).fract()).fract();
                    let wave = t * 1.72 + k * 2.7;
                    let point = origin
                        + vec3(
                            -3.1 + (k * 0.415).fract() * 5.7 + age * 1.4 + 0.33 * wave.sin(),
                            -age * 4.97,
                            1.56 + (k * 0.825).fract() * 2.2 + 0.7 * age,
                        );
                    let alpha = (age * std::f32::consts::PI).sin() * 0.72;
                    let right = vec3(wave.cos(), wave.sin(), 0.) * 0.044;
                    sprite(
                        &mut fx,
                        point,
                        right,
                        right.cross(Vec3::Z) * (wave * 1.48).cos(),
                        [alpha, alpha * 0.55, alpha * 0.59, 1.],
                        false,
                    );
                }
            }
            for (index, stack) in self.chimneys.iter().enumerate() {
                let origin = BASE + Vec3::from_array(*stack);
                for i in 0..16 {
                    let age = (t * 0.171 + i as f32 / 16. + index as f32 * 0.39).fract();
                    let drift = age * (1.76 + 0.48 * (t * 0.72 + age * 7.).sin());
                    let radius = 0.56 + age * 1.6;
                    let alpha = 0.088 * (1. - age).powi(2);
                    sprite(
                        &mut fx,
                        origin + vec3(drift, age * 4.68, 0.),
                        Vec3::X * radius,
                        -Vec3::Y * radius,
                        [alpha * 0.79, alpha * 0.88, alpha, 1.],
                        true,
                    );
                }
            }
        }
        // A short streak traverses the upper sky occasionally.
        let age = (t + 12.4).rem_euclid(16.);
        if age < 1.6 && !fast {
            let k = (age * 1.9635).sin();
            let start = eye + vec3(18. - age * 21., 39. - age * 11., -87.);
            for j in 0..22 {
                let u = j as f32 / 22.;
                let v = k * (1. - u).powi(2);
                sprite(
                    &mut fx,
                    start + vec3(8. * u, 4.19 * u, 0.),
                    Vec3::X * 0.68,
                    -Vec3::Y * 0.38,
                    [v * 0.57, v * 0.74, v, 1.],
                    true,
                );
            }
        }
        for i in 1..if fast { 28 } else { 87 } {
            let f = i as f32;
            let phase = f * 2.183;
            let p = vec3(
                (f * 0.61803).fract() * 9. - 4.55 + 0.131 * (t + phase).sin(),
                -0.61 + (f * 0.41).fract() * 2.52 + 0.13 * (phase + 0.532 * t).cos(),
                1.14 - (f * 0.6371).fract() * 4.44,
            );
            let lum = (0.54 + 0.46 * (phase + t * 1.37).sin()).powi(3);
            if lum < 0.03 {
                continue;
            }
            for (r, k) in [(0.113, 0.24), (0.023, 2.1)] {
                let b = lum * k;
                sprite(
                    &mut fx,
                    BASE + p,
                    Vec3::X * r,
                    -Vec3::Y * r,
                    [b, b * 0.84, b * 0.27, 1.],
                    true,
                )
            }
        }
        frame.lit_entity_batches.push(fx);
    }
}
static SKY: LazyLock<(Vec<LineVertex>, Vec<u32>)> = LazyLock::new(|| {
    let mut vs = vec![];
    let mut ix = vec![];
    const COL: u32 = 111;
    for j in 0..44 {
        let y = if j == 0 { -72. } else { (j as f32 - 5.) * 2. };
        for i in 0..COL {
            let u = i as f32 - 55.;
            let x = u * 3. + u.signum() * (u.abs() - 44.).max(0.) * 12.;
            let p = vec3(x, y, -92.);
            vs.push(LineVertex {
                pos: p.to_array(),
                color: sky_at(p).extend(1.).to_array(),
            });
            if i > 0 && j > 0 {
                let b = j * COL + i;
                let a = b - COL;
                ix.extend([a - 1, a, b - 1, b - 1, a, b]);
            }
        }
    }
    for i in 0..1103 {
        let f = i as f32;
        let x = 254. * ((f * 0.618034).fract() - 0.5);
        let y = 6. + 55. * (f * 0.7487).fract();
        let k = 0.4 + 0.53 * (f * 0.728).fract();
        let r = 0.063 + 0.131 * (f * 0.4153).fract().powi(3);
        let b = vs.len() as u32;
        for (u, v) in [(-1., 0.), (0., 1.), (1., 0.), (0., -1.)] {
            vs.push(LineVertex {
                pos: [x + r * u, y + r * v, -91.],
                color: [k, k * 0.98, 1., 1.],
            });
        }
        ix.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    (vs, ix)
});

fn sky_at(p: Vec3) -> Vec3 {
    let (x, y) = (p.x, p.y);
    let a = vec3(0.756, 0.34, 0.368).lerp(vec3(0.193, 0.204, 0.47), ((y + 1.) / 14.).clamp(0., 1.));
    let sky = a.lerp(vec3(0.014, 0.028, 0.106), ((y - 10.) / 36.).clamp(0., 1.));
    let d = p.distance(MOON);
    let halo = vec3(0.329, 0.487, 0.638) / (1. + (d / 11.).powi(2));
    let bend = 33. + 7. * (0.082 * x).sin() + 1.95 * (0.173 * x).sin();
    let ribbon = vec3(0.041, 0.612, 0.477)
        * (-((y - bend) / 5.).powi(2)).exp()
        * (0.56 + 0.42 * (0.39 * x).cos())
        * (0.63 + 0.37 * (0.095 * x).sin());
    sky + halo + ribbon
}

// Project the far shore onto the mirrored camera's slope plane. Reuse this
// map during the small camera sway. No frame readback or per-frame CPU waves.
impl Night {
    pub fn reflect(
        &self,
        eye: Vec3,
        mesh: &[EntityVertex],
        indices: &[u32],
        atlas: &[u8],
    ) -> valkyria_assets::RgbaTexture {
        use glam::{Vec2, vec2};
        const W: usize = 1024;
        const H: usize = 256;
        const SCALE: f32 = 320.;
        let mut pixels = vec![0u8; W * H * 4];
        let mut depth = vec![0f32; W * H];
        let origin = vec2(W as f32 * 0.5, 0.);
        let mirrored = vec3(eye.x, 2. * WATER - eye.y, eye.z);
        let pack = |rgb: Vec3| (rgb * 255.).to_array().map(|x| x as u8);
        let mut rng = 387981u32;
        // The alpha plane is an independent repeating noise field.
        for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            p[3] = (rng >> 24) as u8;
            let dir = (vec2((i % W) as f32, (i / W) as f32) - origin) / SCALE;
            let rgb = if dir.y < 0.038 {
                vec3(0.047, 0.079, 0.153)
            } else {
                sky_at(dir.extend(-1.) * 92.)
            };
            p[..3].copy_from_slice(&pack(rgb));
        }
        let project = |p: Vec3| {
            let d = p - mirrored;
            let inv = 1. / (-d.z).max(0.001);
            (origin + d.truncate() * inv * SCALE).extend(inv)
        };
        let projected: Vec<_> = mesh
            .iter()
            .map(|v| project(Vec3::from_array(v.pos) - BASE))
            .collect();
        let limit = vec2(W as f32, H as f32);
        let mut budget = 4_000_000usize;
        for tri in indices.chunks_exact(3) {
            let ids = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            let [pa, pb, pc] = ids.map(|i| projected[i]);
            if pa.z.max(pb.z).max(pc.z) > 0.22 {
                continue;
            }
            let [a, b, c] = [pa, pb, pc].map(|p| p.truncate());
            let min = a.min(b).min(c).clamp(Vec2::ZERO, limit).as_uvec2();
            let max = a.max(b).max(c).ceil().clamp(Vec2::ZERO, limit).as_uvec2();
            let area = (max.x - min.x) * (max.y - min.y);
            let u = b - a;
            let v = c - a;
            let det = u.perp_dot(v);
            if det.abs() < 0.015 || area == 0 {
                continue;
            }
            if area as usize > budget {
                break;
            }
            budget -= area as usize;
            let iz = vec3(pa.z, pb.z, pc.z);
            let [ta, tb, tc] = ids.map(|i| Vec2::from_array(mesh[i].uv));
            let [ca, cb, cc] = ids.map(|i| Vec3::from_slice(&mesh[i].color));
            for y in min.y..max.y {
                for x in min.x..max.x {
                    let rel = vec2(x as f32 + 0.5, y as f32 + 0.5) - a;
                    let j = rel.perp_dot(v) / det;
                    let k = u.perp_dot(rel) / det;
                    let weights = vec3(1. - j - k, j, k);
                    if weights.min_element() < -0.0001 {
                        continue;
                    }
                    let bary = weights * iz;
                    let d = bary.element_sum();
                    let i = y as usize * W + x as usize;
                    if d < depth[i] {
                        continue;
                    }
                    let uv = ((ta * bary.x + tb * bary.y + tc * bary.z) * (256. / d))
                        .clamp(Vec2::ZERO, Vec2::splat(255.))
                        .as_uvec2();
                    let offset = 4 * (uv.y * 256 + uv.x) as usize;
                    if atlas[offset + 3] < 26 {
                        continue;
                    }
                    let sample = vec3(
                        atlas[offset] as f32,
                        atlas[offset + 1] as f32,
                        atlas[offset + 2] as f32,
                    ) / 255.;
                    let fog = ((1. / d - 9.) / 89.).clamp(0., 1.);
                    let lit = sample * ((ca * bary.x + cb * bary.y + cc * bary.z) / d);
                    let lit = if lit.x > 0.65 {
                        lit * vec3(1., 0.53, 0.43)
                    } else {
                        lit
                    };
                    let rgb = lit.lerp(vec3(0.145, 0.243, 0.396), fog * (1. - lit.x.clamp(0., 1.)));
                    pixels[4 * i..4 * i + 3].copy_from_slice(&pack(rgb));
                    depth[i] = d;
                }
            }
        }
        for (p, strength) in self.windows.iter().map(|&p| (p, 1.)).chain(
            self.emitters
                .iter()
                .filter(|l| l.halo > 0.)
                .map(|l| (l.at, l.halo * 0.68)),
        ) {
            let s = project(p.into());
            if s.z > 0.22 {
                continue;
            }
            let radius = (s.z * 78.).clamp(1.7, 6.);
            for dy in -14..=14 {
                for dx in -14..=14 {
                    let x = s.x as i32 + dx;
                    let y = s.y as i32 + dy;
                    if !(0..W as i32).contains(&x) || !(0..H as i32).contains(&y) {
                        continue;
                    }
                    let idx = y as usize * W + x as usize;
                    if depth[idx] > s.z + 0.003 {
                        continue;
                    }
                    let energy = (-((dx * dx + dy * dy) as f32) / (radius * radius)).exp();
                    for (ch, lum) in [255., 79., 17.].into_iter().enumerate() {
                        let c = &mut pixels[4 * idx + ch];
                        *c = c.saturating_add((energy * lum * strength) as u8);
                    }
                }
            }
        }
        valkyria_assets::RgbaTexture {
            width: W as u32,
            height: H as u32,
            rgba: pixels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use valkyria_world::ClientWorld;

    #[test]
    fn interior_light_passes_through_panes_and_stops_at_walls() {
        let n: Night = serde_json::from_str(
            r#"{"seat":[0,0,0],"yaw":0,
            "emitters":[{"at":[0.5,1.5,-3.5],"rgb":[3,1,0.3],"radius":6}]}"#,
        )
        .unwrap();
        n.validate().unwrap();
        let mut world = ClientWorld::new();
        let center = vec3(0.5, 66.5, 0.);
        let measure = |w: &ClientWorld| n.bake_face(w, center, -Vec3::Z, Vec3::ONE)[0];
        let open = measure(&world);
        assert!(open.x > open.y && open.y > open.z && open.z > 0.);
        world.set_block(0, 66, -2, 102 << 4);
        assert_eq!(open, measure(&world));
        world.set_block(0, 66, -2, 5 << 4);
        assert_eq!(Vec3::ZERO, measure(&world));
        assert_eq!(
            n.bake_face(&world, center, Vec3::Z, Vec3::ONE),
            [Vec3::ZERO; 4]
        );
    }

    #[test]
    fn light_budget_is_bounded_and_old_files_still_load() {
        let mut n: Night =
            serde_json::from_str(r#"{"seat":[0,0,0],"yaw":0,"windows":[[1,2,-30]]}"#).unwrap();
        n.validate().unwrap();
        n.emitters = (0..97)
            .map(|_| Emitter {
                at: [0.; 3],
                rgb: [1.; 3],
                radius: 3.,
                halo: 0.,
            })
            .collect();
        assert!(n.validate().is_err());
        n.emitters.truncate(1);
        n.emitters[0].radius = -1.;
        assert!(n.validate().is_err());
    }
}
