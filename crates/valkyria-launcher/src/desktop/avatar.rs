//! Small articulated skin model rendered in the launcher with a single textured mesh.
use super::*;
use glam::{Mat3, Vec3, vec3};
use valkyria_assets::skins::SkinCache;
use rooftop::Perch;

// Reuse the game's own original VALK outfit and legacy skin converter.
#[allow(dead_code)]
#[path = "../../../valkyria-muninn/src/night_menu/skin.rs"]
mod skin;

fn local_skin(game: &Path, id: &str) -> Option<(Vec<u8>, bool)> {
    if matches!(id, "guest" | "valk-guest") {
        return None;
    }
    let path = game.join("valk/menu_skin.png");
    if std::fs::metadata(&path).is_ok_and(|f| f.len() <= 1024 * 1024)
        && let Ok(bytes) = std::fs::read(path)
        && let Some(skin) = skin::local(&bytes)
    {
        return Some(skin);
    }
    let uuid = id.strip_prefix("ms:")?.replace('-', "");
    if uuid.len() != 32 || !uuid.bytes().all(|v| v.is_ascii_hexdigit()) {
        return None;
    }
    let id = u128::from_str_radix(&uuid, 16).ok()?.to_be_bytes();
    let cache = SkinCache::new_offline(game.join("valk/skins"));
    let cached = cache.load_cached(id)?;
    (cached.skin_rgba.len() == 64 * 64 * 4).then_some((cached.skin_rgba, cached.is_slim_alex))
}

fn skin_texture(ctx: &Context, data: &[u8]) -> TextureHandle {
    ctx.load_texture(
        "Valk greeter",
        ColorImage::from_rgba_unmultiplied([64, 64], data),
        TextureOptions::NEAREST,
    )
}

#[derive(Clone, Copy)]
struct Face {
    corners: [Vec3; 4],
    uv: Rect,
    depth: f32,
    light: Color32,
}
struct Model {
    faces: Vec<Face>,
    view: Mat3,
}
impl Model {
    fn new() -> Self {
        Self {
            faces: Vec::with_capacity(36),
            view: Mat3::from_rotation_x(0.155),
        }
    }
    // Local positive Y points up. The front of a part looks toward positive Z.
    fn part(&mut self, center: Vec3, basis: Mat3, size: Vec3, base: [f32; 2], layer: [f32; 2]) {
        self.segment(center, basis, size, base, layer, 0.);
    }

    fn segment(
        &mut self,
        center: Vec3,
        basis: Mat3,
        size: Vec3,
        base: [f32; 2],
        layer: [f32; 2],
        row: f32,
    ) {
        let [w, h, d] = size.to_array();
        let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z];
        let rot = self.view * basis;
        let center = self.view * center;
        // Face normal, texture right/down, atlas offset and dimensions.
        for (normal, u, v, ox, oy, tw, th) in [
            (z, x, -y, d, d, w, h),
            (-z, -x, -y, d + w + d, d, w, h),
            (-x, z, -y, 0., d, d, h),
            (x, -z, -y, d + w, d, d, h),
            (y, x, z, d, 0., w, d),
            (-y, x, -z, d + w, 0., w, d),
        ] {
            let n = rot * normal;
            if n.z <= 0.0001 {
                continue;
            }
            let key = (n.dot(vec3(-0.41, 0.65, 0.64))).max(0.);
            let fill = n.dot(vec3(0.93, 0.34, 0.13)).max(0.);
            let shade = |a: f32, b: f32| ((a + key * 90. + fill * b).min(255.)) as u8;
            let light = Color32::from_rgb(shade(165., 86.), shade(142., 48.), shade(182., 17.));
            for ([bx, by], extra) in [
                (base, 0.),
                (layer, if w == 8. && h == 8. { 0.46 } else { 0.22 }),
            ] {
                let middle = center + n * (normal.abs().dot(size) * 0.5 + extra);
                let right = rot * u * (tw * 0.5 + extra);
                let down = rot * v * (th * 0.5 + extra);
                self.faces.push(Face {
                    corners: [
                        middle - right - down,
                        middle + right - down,
                        middle + right + down,
                        middle - right + down,
                    ],
                    depth: middle.z,
                    uv: box_at(
                        (bx + ox + 0.006) / 64.,
                        (by + oy + (if oy == 0. { 0. } else { row }) + 0.006) / 64.,
                        (tw - 0.012) / 64.,
                        (th - 0.012) / 64.,
                    ),
                    light,
                });
            }
        }
    }
    fn mesh(&mut self, id: TextureId, origin: Pos2, s: f32) -> Mesh {
        self.faces.sort_by(|a, b| a.depth.total_cmp(&b.depth));
        let mut mesh = Mesh::with_texture(id);
        mesh.vertices.reserve(self.faces.len() * 4);
        mesh.indices.reserve(self.faces.len() * 6);
        for face in &self.faces {
            let base = mesh.vertices.len() as u32;
            let uv = face.uv;
            for (p, uv) in face.corners.iter().zip([
                uv.left_top(),
                uv.right_top(),
                uv.right_bottom(),
                uv.left_bottom(),
            ]) {
                let pos = origin + vec2(p.x, -p.y) * s;
                let lamp = ((p.x + 2.) / 11.).clamp(0., 1.)
                    * (1. - ((p.y - 5.) / 18.).abs()).clamp(0., 1.);
                let shadow = 0.76 + 0.24 * ((p.y + 5.) / 23.).clamp(0., 1.);
                let [r, g, b, _] = face.light.to_array();
                let color = Color32::from_rgb(
                    (r as f32 * shadow + lamp * 87.) as u8,
                    (g as f32 * shadow + lamp * 47.) as u8,
                    (b as f32 * (0.2 + 0.8 * shadow) - lamp * 24.) as u8,
                );
                mesh.vertices.push(epaint::Vertex { pos, uv, color });
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
        mesh
    }
}
fn smooth(v: f32) -> f32 {
    let t = v.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn pulse(t: f32, center: f32, width: f32) -> f32 {
    smooth(1. - (t - center).abs() / width)
}
fn pose(t: f32, clock: f32, look: Vec2, slim: bool, perch: Perch) -> Model {
    let mut m = Model::new();
    let (rx, ry, rz) = (
        Mat3::from_rotation_x,
        Mat3::from_rotation_y,
        Mat3::from_rotation_z,
    );
    let wave = smooth((t - 0.2) / 0.54) * (1. - smooth((t - 2.1) / 0.6));
    let nod = pulse(t, 0.41, 0.26) - 0.6 * pulse(t, 0.75, 0.31);
    let idle = (clock * 1.72).sin();
    let (_, _, _, angle, lean) = perch.pose();
    let yaw = ry(angle);
    let body = yaw * rz(0.04 * wave + idle * 0.015) * rx(lean);
    // Idle motion starts above the hips. The seat stays fixed through every greeting.
    let pelvis = vec3(0., 2.15, 0.);
    let neck = pelvis + body.y_axis * (12. + 0.075 * idle - 0.3 * nod);
    m.part(
        pelvis + body.y_axis * 6.,
        body,
        vec3(8., 12., 4.),
        [16., 16.],
        [16., 32.],
    );
    let glance = 1. - smooth(t / 0.55);
    let head = ry(-0.37 + (angle + 0.63) * 0.82 - 0.93 * glance + 0.16 * wave + look.x * 0.39)
        * rx(-0.045 + look.y * 0.26 + nod * 0.18 + 0.025 * idle + lean * 0.33)
        * rz(0.028 + 0.102 * wave + idle * 0.025);
    m.part(
        neck + head.y_axis * 4.,
        head,
        Vec3::splat(8.),
        [0., 0.],
        [32., 0.],
    );
    let width = if slim { 3. } else { 4. };
    for side in [-1., 1.] {
        let far = side < 0.;
        let hip = pelvis + yaw.x_axis * side * 2.;
        let thighs = yaw * ry(side * 0.145) * rx(-std::f32::consts::FRAC_PI_2);
        let knee = hip - thighs.y_axis * 6.;
        let shin =
            yaw * rx(-0.12 - 0.42 * lean + side * (0.13 + lean * 0.3) * (clock * 2.35).sin());
        let (base, layer) = if far {
            ([0., 16.], [0., 32.])
        } else {
            ([16., 48.], [0., 48.])
        };
        for (start, axis, offset) in [(hip, thighs, 0.), (knee, shin, 6.)] {
            m.segment(
                start - axis.y_axis * 3.,
                axis,
                vec3(4., 6., 4.),
                base,
                layer,
                offset,
            );
        }
        let shoulder = neck + body.x_axis * (4. + width * 0.5) * side - body.y_axis * 2.;
        let raise = if far { 0. } else { wave };
        let angle = side * (0.14 + 0.025 * idle) + raise * (2.1 + 0.31 * ((t - 0.60) * 11.8).sin());
        let reach = if far { 0.08 } else { 0.29 };
        let arm = body * rz(angle) * rx(-reach + 0.34 * raise);
        let (base, layer) = if far {
            ([40., 16.], [40., 32.])
        } else {
            ([32., 48.], [48., 48.])
        };
        m.part(
            shoulder - arm.y_axis * 4.,
            arm,
            vec3(width, 12., 4.),
            base,
            layer,
        );
    }
    m
}

pub(super) fn guest_texture(ctx: &Context) -> (TextureHandle, bool) {
    let (data, slim) = skin::guest();
    (skin_texture(ctx, &data), slim)
}

pub(super) struct Greeter {
    skin: TextureHandle,
    slim: bool,
    account: String,
    perch: Perch,
    start: f32,
    look: Vec2,
}
impl Greeter {
    pub fn new(ctx: &Context) -> Self {
        let (skin, slim) = guest_texture(ctx);
        Self {
            skin,
            slim,
            account: String::new(),
            perch: Perch::Porch,
            start: 0.,
            look: Vec2::ZERO,
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        game: &Path,
        id: &str,
        clock: f32,
        motion: bool,
        free: bool,
        preview: bool,
        perch: Perch,
    ) {
        let now = if preview {
            clock
        } else {
            ui.input(|i| i.time as f32)
        };
        if self.account != id || self.perch != perch {
            let custom = if preview {
                std::env::var_os("VALK_STUDIO_SKIN")
                    .and_then(|path| std::fs::read(path).ok())
                    .and_then(|data| skin::local(&data))
            } else {
                local_skin(game, id)
            };
            let (data, slim) = custom.unwrap_or_else(skin::guest);
            self.skin = skin_texture(ui.ctx(), &data);
            self.slim = slim;
            if !preview && self.account != id {
                self.start = now;
            }
            self.account = id.to_owned();
            self.perch = perch;
        }
        let r = ui.max_rect();
        let (x, y, scale, _, _) = perch.pose();
        let s = (r.height() * 0.0202).min(r.width() * 0.0133) * scale;
        let seat = pos2(r.width() * x, r.height() * y);
        let bounds = box_at(seat.x - 12. * s, seat.y - 25. * s, 26. * s, 32. * s);
        if motion && free && hit(ui, bounds, "greet").clicked() {
            self.start = now;
        }
        let age = (now - self.start).max(0.);
        let t = if motion && free { age } else { 6. };
        if motion && age < 3. && !preview && ui.input(|i| i.focused) {
            ui.ctx().request_repaint();
        }
        let aim = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|_| !preview && free && motion)
            .map_or(Vec2::ZERO, |m| {
                let d = (m - (seat - vec2(0., 18. * s))) / (s * 20.);
                vec2(d.x.clamp(-1., 1.), d.y.clamp(-1., 1.))
            });
        let dt = ui.input(|i| i.stable_dt.min(0.06));
        self.look += (aim - self.look) * (1. - (-6.5 * dt).exp());
        let tick = if motion && free { clock } else { 0. };
        let p = ui.painter();
        let body = pose(t, tick, self.look, self.slim, perch).mesh(self.skin.id(), seat, s);
        rooftop::draw(p, seat, s, tick, perch);
        p.add(Shape::mesh(body));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seated_pose_has_valid_uvs_and_bounded_vertices() {
        for slim in [true, false] {
            for look in [vec2(-1., 1.), Vec2::ZERO, vec2(1., -1.)] {
                for frame in 0..=120 {
                    let t = frame as f32 / 30.;
                    let mut model = pose(t, t, look, slim, Perch::Porch);
                    let mesh = model.mesh(TextureId::default(), pos2(0., 0.), 1.);
                    assert!(!mesh.indices.is_empty());
                    assert!(
                        mesh.indices
                            .iter()
                            .all(|i| (*i as usize) < mesh.vertices.len())
                    );
                    for v in mesh.vertices {
                        assert!(v.pos.x.is_finite() && v.pos.y.is_finite());
                        assert!(v.pos.x.abs() < 18. && v.pos.y > -40. && v.pos.y < 12.);
                        assert!(box_at(0., 0., 1., 1.).contains(v.uv));
                    }
                }
            }
        }
    }

    #[test]
    fn seated_player_stays_in_frame_above_footer() {
        for (width, height) in [(840., 540.), (1180., 740.), (1778., 998.), (2560., 1080.)] {
            let s = (height * 0.0202_f32).min(width * 0.0133);

            for name in [
                "Castle",
                "Cologne",
                "Lake",
                "Frost",
                "Sakura",
                "Dunes",
                "Farm",
                "Heartwood",
                "Harbor",
            ] {
                let perch = Perch::scene(name);
                let (x, y, scale, _, _) = perch.pose();
                let seat = pos2(width * x, height * y);
                let s = s * scale;
                for slim in [false, true] {
                    for frame in 0..=120 {
                        let t = frame as f32 / 30.;
                        let mesh =
                            pose(t, t, Vec2::ZERO, slim, perch).mesh(TextureId::default(), seat, s);
                        assert!(mesh.is_valid());
                        for v in mesh.vertices {
                            assert!(
                                v.pos.x > 0.
                                    && v.pos.x < width
                                    && v.pos.y > 0.
                                    && v.pos.y < height * 0.91
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn seated_greeting_is_wordless_and_bobs_without_sliding_off_the_ledge() {
        let mut idle = pose(6., 0., Vec2::ZERO, false, Perch::Porch);
        let mut wave = pose(1.2, 0., Vec2::ZERO, false, Perch::Porch);
        let vertices = |m: &mut Model| m.mesh(TextureId::default(), pos2(0., 0.), 1.).vertices;
        let idle = vertices(&mut idle);
        let wave = vertices(&mut wave);
        let lowest = |vs: &Vec<epaint::Vertex>| vs.iter().map(|v| v.pos.y).fold(0., f32::max);
        assert!((lowest(&wave) - lowest(&idle)).abs() < 0.01);
        assert!(wave.iter().any(|v| v.pos.x > 8. && v.pos.y < -14.));
    }

    #[test]
    fn player_skin_prefers_the_menu_skin_and_handles_legacy_and_cache() {
        let game = std::env::temp_dir().join(format!(
            "valk-guest-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let folder = game.join("valk/skins");
        fs::create_dir_all(&folder).unwrap();
        let id = "ms:00000000-0000-0000-0000-000000000001";
        assert!(local_skin(&game, id).is_none());
        fs::write(folder.join("00000000000000000000000000000001.png"), skin::GUEST_PNG).unwrap();
        assert_eq!(local_skin(&game, id).unwrap().0.len(), 64 * 64 * 4);
        let custom = game.join("valk/menu_skin.png");
        fs::write(&custom, skin::GUEST_PNG).unwrap();
        assert_eq!(local_skin(&game, id).unwrap(), skin::guest());
        let bytes = vec![255; 64 * 32 * 4];
        image::save_buffer(&custom, &bytes, 64, 32, image::ColorType::Rgba8).unwrap();
        let (rgba, slim) = local_skin(&game, id).unwrap();
        assert!(!slim);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        assert_eq!(&rgba[0..4], &bytes[0..4]);
        assert!(local_skin(&game, "valk-guest").is_none());
        assert!(local_skin(&game, "guest").is_none());
        fs::write(&custom, b"invalid").unwrap();
        assert!(local_skin(&game, "guest").is_none());
        fs::remove_dir_all(&game).unwrap();
    }
    #[test]
    fn pointer_click_replays_the_greeting() {
        let ctx = Context::default();
        fonts(&ctx);
        let mut actor = Greeter::new(&ctx);
        let pos = pos2(880., 386.);
        let mut frame = |time, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(box_at(0., 0., 1180., 740.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default()
                        .frame(Frame::none())
                        .show(ctx, |ui| {
                            actor.show(
                                ui,
                                Path::new("."),
                                "guest",
                                time,
                                true,
                                true,
                                true,
                                Perch::Porch,
                            );
                        });
                },
            );
        };
        frame(6., vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                6.5,
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        assert_eq!(actor.start, 6.5);
    }
}
