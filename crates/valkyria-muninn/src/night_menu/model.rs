use glam::{Mat3, Vec3, vec3};
use valkyria_models::EntityVertex;
use valkyria_render::{EntityBatchTexture, LitEntityBatch};
use valkyria_ui::ScaledResolution;

pub(super) const FEET: Vec3 = vec3(10.5, 65., 10.5);
pub(super) const FOV: f32 = 56.;
const HEIGHT: f32 = 1.84;
pub(super) struct View {
    pub eye: Vec3,
    pub pitch: f32,
    pub yaw: f32,
}

pub(super) struct Pose {
    pub x: f32,
    pub foot: f32,
    pub scale: f32,
    pub wave: f32,
    look: [f32; 2],
    clock: f32,
    seated: bool,
    pan: f32,
    orbit_range: f32,
    pitch: f32,
}
fn ease(t: f32) -> f32 {
    let k = t.clamp(0., 1.);
    k * k * (3. - 2. * k)
}
impl Pose {
    pub fn new(res: ScaledResolution, wave_time_secs: f32, cursor: [f32; 2], scene: super::Scene) -> Self {
        let seated = scene == super::Scene::Sakura;
        let screen_width_px = res.display_width as f32;
        let screen_height_px = res.display_height as f32;
        let start = (res.scaled_width / 2 + 100) as f32 * res.scale_factor as f32;
        let gap = (screen_width_px - start).max(0.);
        let scale = (gap / 40.).min(screen_height_px * 0.0158);
        let x = start + gap * 0.415;
        let foot = screen_height_px * if seated { 0.77 } else { 0.825 };
        let cycle = wave_time_secs % 9.;
        let wave = ease(cycle / 0.55) * ease((3.15 - cycle) / 0.67);
        let look = [
            ((cursor[0] - x) / screen_width_px).clamp(-1., 1.),
            ((cursor[1] - foot + (if seated { 18. } else { 28. }) * scale) / screen_height_px).clamp(-1., 1.),
        ];
        Self {
            x,
            foot,
            scale,
            wave,
            look,
            clock: wave_time_secs,
            seated,
            // Pivot about the avatar to keep distant landmarks clear of the menu.
            pitch: match scene {
                super::Scene::Cathedral => -10.8,
                super::Scene::Castle => -8.3,
                super::Scene::Sakura | super::Scene::Dunes => -5.,
                super::Scene::Lake | super::Scene::Studio => -3.,
                super::Scene::Frost => -4.,
                super::Scene::Picture => 3.,
            },
            orbit_range: if scene == super::Scene::Picture { 1.8 } else { 0.72 },
            pan: {
                let aspect = screen_width_px / screen_height_px.max(1.);
                let offset = match scene {
                    super::Scene::Cathedral => -1.3,
                    super::Scene::Picture => 0.,
                    _ => 0.5,
                };
                if scene == super::Scene::Picture {
                    0.
                } else {
                    ((aspect - 1.78) * 10. + offset).clamp(-18., 4.)
                }
            },
        }
    }
    /// Turn around the same foot position to expose the landmark beside the left menu.
    pub fn with_title_layout(mut self, scene: super::Scene, left: bool) -> Self {
        if left {
            self.pan -= match scene {
                super::Scene::Frost => 19.,
                super::Scene::Cathedral => 14.,
                super::Scene::Castle => 12.,
                super::Scene::Lake => 9.,
                super::Scene::Sakura | super::Scene::Dunes => 6.,
                _ => 0.,
            };
        }
        self
    }
    pub fn with_pitch(mut self, pitch: Option<f32>) -> Self {
        self.pitch = pitch.unwrap_or(self.pitch);
        self
    }
    pub fn hit_height(&self, above: f32) -> bool {
        let (low, high) = if self.seated { (-6., 23.) } else { (0., 32.) };
        (low * self.scale..high * self.scale).contains(&above)
    }
    // Solve the perspective projection for the eye, keeping the player on the
    // same grass block as the UI scale, aspect ratio and camera angle change.
    pub fn view(&self, res: ScaledResolution, elapsed_secs: f32) -> View {
        let screen_width_px = res.display_width as f32;
        let screen_height_px = res.display_height.max(1) as f32;
        let k = (FOV.to_radians() * 0.5).tan();
        let pitch = self.pitch;
        let (s, c) = pitch.to_radians().sin_cos();
        let q = (2. * self.foot / screen_height_px - 1.) * k;
        let depth = (HEIGHT * (c + q * s) * screen_height_px / (64. * k * self.scale.max(1.)) + HEIGHT * s).min(8.);
        let offset = (2. * self.x - screen_width_px) * k * depth / screen_height_px;
        let orbit = self.pan + self.orbit_range * (elapsed_secs * 0.25).sin();
        let eye =
            FEET + Mat3::from_rotation_y(-orbit.to_radians()) * vec3(-offset, depth * (q * c + s), depth * (c - q * s));
        View {
            eye,
            pitch,
            yaw: 180. + orbit,
        }
    }
    pub fn draw(&self, view: &View, slim: bool, layers: u8) -> LitEntityBatch {
        let mut batch = LitEntityBatch::opaque(
            EntityBatchTexture::CachedPlayerSkin(super::PLAYER),
            Vec::with_capacity(336),
            Vec::with_capacity(504),
            14,
            15,
        );
        batch.unshaded = true;
        if self.scale < 0.5 {
            return batch;
        }
        let wave_time_secs = self.clock;
        let breath = (wave_time_secs * 2.35).sin() * 0.13;
        let yaw = Mat3::from_rotation_y(-0.21 + 0.09 * self.wave + 0.025 * (wave_time_secs * 1.5).sin());
        let to_eye = view.eye - FEET;
        let camera = Mat3::from_rotation_y(to_eye.x.atan2(to_eye.z));
        let body = camera * yaw;
        let pivot = vec3(0., if self.seated { 2.25 } else { 12. }, 0.);
        let shoulder = pivot + Vec3::Y * (10. + breath);
        let width = if slim { 3. } else { 4. };
        let mut mesh = Model { out: &mut batch };
        for side in [-1., 1.] {
            let base = if side < 0. { [0, 16] } else { [16, 48] };
            let coat = if side < 0. { [0, 32] } else { [0, 48] };
            let mut rot = body * Mat3::from_rotation_y(side * if self.seated { 0.17 } else { 0.105 });
            if self.seated {
                rot *= Mat3::from_rotation_x(-std::f32::consts::FRAC_PI_2);
            }
            let foot = body * (pivot + Vec3::X * (side * 2.25)) - rot.y_axis * 6.;
            mesh.part(
                foot,
                rot,
                [4, 12, 4],
                base,
                coat,
                layers & if side < 0. { 32 } else { 16 } != 0,
            );
        }
        let far = body * (shoulder - Vec3::X * (4. + width / 2.));
        let rest = if self.seated { -0.48 } else { -0.06 };
        let arm =
            body * Mat3::from_rotation_z(-0.10 - 0.045 * (wave_time_secs * 2.).sin()) * Mat3::from_rotation_x(rest);
        mesh.part(
            far - arm.y_axis * 4.,
            arm,
            [width as i32, 12, 4],
            [40, 16],
            [40, 32],
            layers & 8 != 0,
        );
        mesh.part(
            body * (pivot + vec3(0., 6. + breath, 0.)),
            body,
            [8, 12, 4],
            [16, 16],
            [16, 32],
            layers & 2 != 0,
        );
        let angle = -0.09 + self.look[0] * 0.37 + 0.095 * self.wave;
        let tilt = self.look[1] * 0.20 + 0.05 * (wave_time_secs * 3.).sin() * self.wave;
        let head = camera
            * Mat3::from_rotation_y(angle)
            * Mat3::from_rotation_x(tilt)
            * Mat3::from_rotation_z(-0.055 * self.wave);
        mesh.part(
            body * (shoulder + Vec3::Y * 2.) + head.y_axis * 4.,
            head,
            [8, 8, 8],
            [0, 0],
            [32, 0],
            layers & 64 != 0,
        );
        // Hinge the sleeve at the shoulder, then swing just the forearm for the greeting.
        let lift = 0.105 + (1.66 + 0.05 * (wave_time_secs * 6.4).sin()) * self.wave;
        let bend = (1.16 + 0.46 * (wave_time_secs * 7.7).sin()) * self.wave;
        let joint = body * (shoulder + Vec3::X * (4. + width / 2.));
        let upper = body
            * Mat3::from_rotation_x(if self.seated { rest + 0.38 * self.wave } else { -0.1 })
            * Mat3::from_rotation_z(lift);
        let lower = upper * Mat3::from_rotation_z(bend);
        let elbow = joint - upper.y_axis * 4.;
        for (center, rot, offset) in [(joint - upper.y_axis, upper, 0), (elbow - lower.y_axis * 3., lower, 6)] {
            for (x, pad) in [(32, 0.), (48, 0.24)] {
                if pad > 0. && layers & 4 == 0 {
                    continue;
                }
                mesh.cuboid(center, rot, [width as i32, 6, 4], [x, 48], pad, offset);
            }
        }
        batch
    }
}
struct Model<'a> {
    out: &'a mut LitEntityBatch,
}
impl Model<'_> {
    fn part(&mut self, c: Vec3, r: Mat3, size: [i32; 3], base: [i32; 2], coat: [i32; 2], show: bool) {
        self.cuboid(c, r, size, base, 0., 0);
        if show {
            self.cuboid(c, r, size, coat, if size[1] == 8 { 0.47 } else { 0.24 }, 0);
        }
    }
    fn cuboid(&mut self, c: Vec3, r: Mat3, [w, h, d]: [i32; 3], [u, v]: [i32; 2], pad: f32, offset: i32) {
        let x = r.x_axis * (w as f32 * 0.5 + pad);
        let y = r.y_axis * (h as f32 * 0.5 + pad);
        let z = r.z_axis * (d as f32 * 0.5 + pad);
        let row = v + d + offset;
        // Internal elbow caps sample the adjacent sleeve texels rather than the palm.
        let top_uv = if offset > 0 {
            [u + d, row, w, 1]
        } else {
            [u + d, v, w, d]
        };
        let bottom_uv = if h == 6 && offset == 0 {
            [u + d, row + h - 1, w, 1]
        } else {
            [u + d + w, v, w, d]
        };
        for (normal, horiz, down, uv) in [
            (z, x, -y, [u + d, row, w, h]),
            (-z, -x, -y, [u + 2 * d + w, row, w, h]),
            (x, -z, -y, [u + d + w, row, d, h]),
            (-x, z, -y, [u, row, d, h]),
            (y, x, z, top_uv),
            (-y, x, -z, bottom_uv),
        ] {
            let n = normal.normalize();
            let top = n.y.max(0.);
            let key = n.dot(vec3(-0.45, 0.5, 0.74)).max(0.);
            let rim = n.x.max(0.);
            let tint = [
                0.58 + 0.48 * key + 0.22 * rim,
                0.56 + 0.53 * key + 0.10 * top,
                0.69 + 0.4 * key + 0.12 * top,
                1.,
            ]
            .map(|v: f32| v.min(1.));
            let base = self.out.verts.len() as u32;
            for (a, b) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                let p = c + normal + horiz * (2 * a - 1) as f32 + down * (2 * b - 1) as f32;
                let [tx, ty, tw, th] = uv;
                self.out.verts.push(EntityVertex {
                    pos: (FEET + p * (HEIGHT / 32.)).to_array(),
                    normal: n.to_array(),
                    uv: [(tx + a * tw) as f32 / 64., (ty + b * th) as f32 / 64.],
                    color: tint,
                });
            }
            self.out
                .indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
}

/// Local skin coordinates match Pose::draw, including independent overlays and slim sleeves.
pub(super) fn seated(
    at: Vec3,
    yaw: f32,
    time: f32,
    slim: bool,
    layers: u8,
    lamp: Vec3,
) -> LitEntityBatch {
    let mut batch = LitEntityBatch::opaque(
        EntityBatchTexture::CachedPlayerSkin(super::PLAYER),
        Vec::with_capacity(400),
        Vec::with_capacity(620),
        15,
        15,
    );
    batch.fullbright = true;
    batch.unshaded = true;
    let mut mesh = Model { out: &mut batch };
    let body = Mat3::from_rotation_y(yaw.to_radians());
    let breath = 0.085 * (time * 1.52).sin();
    let spine = body * Mat3::from_rotation_x(-0.061 + breath * 0.017);
    // The horizontal thighs have a two-texel radius. Anchor their base at seat height.
    let pivot = vec3(0., 2., 0.);
    let neck = pivot + spine.y_axis * (12. + breath);
    let head = body
        * Mat3::from_rotation_y(-0.169 + 0.108 * (time * 0.37).sin())
        * Mat3::from_rotation_x(-0.112 + 0.04 * (time * 0.71).cos());
    mesh.part(
        pivot + spine.y_axis * (6. + breath),
        spine,
        [8, 12, 4],
        [16, 16],
        [16, 32],
        layers & 2 != 0,
    );
    mesh.part(
        neck + head.y_axis * 4.,
        head,
        [8, 8, 8],
        [0, 0],
        [32, 0],
        layers & 64 != 0,
    );
    let width = if slim { 3 } else { 4 };
    let body_end = mesh.out.verts.len();
    let mut arm_axis = Vec3::Y;
    let mut arm_center = Vec3::ZERO;
    let mut nearest = f32::INFINITY;
    for side in [-1., 1.] {
        let first = side < 0.;
        let hip = pivot + body.x_axis * side * 2.;
        let forward = body * Mat3::from_rotation_y(side * 0.061);
        let upper = body * Mat3::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        let knee = hip + forward.z_axis * 5.58;
        let lower = forward * Mat3::from_rotation_x(-0.15 + side * 0.056 * (time * 1.34).sin());
        let leg_uv = if first { [0, 16] } else { [16, 48] };
        let coat_uv = if first { [0, 32] } else { [0, 48] };
        for (r, center, offset) in [
            (upper, hip - upper.y_axis * 0.92, 0),
            (lower, knee - lower.y_axis * 2.19, 6),
        ] {
            mesh.cuboid(center, r, [4, 6, 4], leg_uv, 0., offset);
            if layers & (if first { 32 } else { 16 }) != 0 {
                mesh.cuboid(center, r, [4, 6, 4], coat_uv, 0.24, offset);
            }
        }
        let shoulder = neck + body.x_axis * side * (4. + width as f32 * 0.5) - spine.y_axis * 2.;
        let arm = body
            * Mat3::from_rotation_z(side * 0.059)
            * Mat3::from_rotation_x(if first { 0.329 } else { 0.163 });
        // Sit the lowest corner of each palm on the seat, including the
        // change in arm width for slim skins. Keep it planted during breathing.
        let mut hand = shoulder - arm.y_axis * 5.9;
        hand.y = arm.y_axis.y.abs() * 6.
            + arm.z_axis.y.abs() * 2.
            + arm.x_axis.y.abs() * width as f32 * 0.5;
        let arm_world = at + hand * (HEIGHT / 32.);
        if arm_world.distance_squared(lamp) < nearest {
            nearest = arm_world.distance_squared(lamp);
            arm_axis = arm.y_axis;
            arm_center = arm_world;
        }
        mesh.part(
            hand,
            arm,
            [width, 12, 4],
            if first { [40, 16] } else { [32, 48] },
            if first { [40, 32] } else { [48, 48] },
            layers & (if first { 8 } else { 4 }) != 0,
        );
    }
    let pulse = super::lighting::Flame::at(time);
    for (i, v) in batch.verts.iter_mut().enumerate() {
        let pos = at + (Vec3::from_array(v.pos) - FEET);
        v.pos = pos.to_array();
        let normal = Vec3::from_array(v.normal);
        let flame = lamp + pulse.offset() - pos;
        let glint = normal.dot(vec3(-0.72, 0.63, -0.26)).max(0.);
        // The near sleeve interrupts the ray from the lamp to the jacket.
        let mut visibility = 1.;
        if i < body_end {
            let from = arm_center - pos;
            let to_line = flame - arm_axis * flame.dot(arm_axis);
            let f = (from.dot(to_line) / to_line.length_squared().max(0.00001)).clamp(0., 1.);
            let offset = from - flame * f;
            let span = 5.1 * (HEIGHT / 32.);
            let d = (offset - arm_axis * offset.dot(arm_axis).clamp(-span, span)).length();
            visibility =
                0.28 + 0.72 * ((d - width as f32 * HEIGHT / 64. + 0.045) / 0.123).clamp(0., 1.);
        }
        let warm = pulse.gain
            * (0.17 + visibility * (0.11 + normal.dot(flame.normalize_or_zero()).max(0.)))
            / (0.27 + flame.length_squared() * 2.2);
        let light = vec3(0.35, 0.39, 0.585)
            + glint * vec3(0.416, 0.62, 0.88)
            + warm * vec3(1.21, 0.577, 0.171);
        // The lake is a broad, cool fill on upper surfaces and the unlit shoulder.
        let rim = (-normal.x * 0.72 + normal.y * 0.58 - normal.z * 0.26).max(0.);
        let light = light + vec3(0.084, 0.165, 0.29) * rim * ((pos.y - at.y) * 1.24).clamp(0., 1.);
        let contact = 0.54 + 0.46 * ((pos.y - at.y) / 0.106).clamp(0., 1.);
        v.color = (light * contact).extend(1.).to_array();
    }
    batch
}

#[cfg(test)]
#[test]
fn seated_player_stays_on_log() {
    let seat = vec3(1.197, 0.003, 0.184);
    for slim in [false, true] {
        for t in [0., 1., 2., 3., 5., 12.] {
            let b = seated(seat, -149., t, slim, 0, vec3(1.963, 0.258, 0.482));
            // Base skin cuboids in draw order: torso, head, then thigh, calf and hand per side.
            let parts: Vec<_> = b.verts.chunks_exact(24).collect();
            for index in [2, 4, 5, 7] {
                let part = parts[index];
                let bottom = part.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
                assert!((bottom - seat.y).abs() < 0.00001);
                assert!(
                    part.iter().any(|v| (v.pos[1] - seat.y).abs() < 0.00001
                        && (0.25..2.64).contains(&v.pos[0])
                        && (0.089..0.683).contains(&v.pos[2])),
                    "floating part {index}, slim={slim}, time={t}"
                );
            }
            for side in [2, 5] {
                let back = vec3(0.515, 0., 0.857);
                let rear = parts[side]
                    .iter()
                    .map(|v| (Vec3::from_array(v.pos) - seat).dot(back))
                    .fold(f32::NEG_INFINITY, f32::max);
                assert!(rear > 1.99 * HEIGHT / 32.);
            }
        }
    }
}
