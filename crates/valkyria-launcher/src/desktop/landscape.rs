//! The selected landscape and the upcoming release preview share the Home renderer.
use super::*;

pub(super) struct Artwork {
    sharp: TextureHandle,
    soft: TextureHandle,
}
impl Artwork {
    pub fn id(&self) -> TextureId {
        self.sharp.id()
    }
    pub fn layers(&self) -> [TextureId; 2] {
        [self.sharp.id(), self.soft.id()]
    }
}

fn texture(ctx: &Context, bytes: &[u8], name: &str) -> Artwork {
    let image = image::load_from_memory(bytes)
        .expect("bundled Valk background")
        .into_rgba8();
    let upload = |img: &image::RgbaImage| {
        let size = [img.width() as usize, img.height() as usize];
        ctx.load_texture(
            name,
            ColorImage::from_rgba_unmultiplied(size, img),
            TextureOptions::LINEAR,
        )
    };
    // Small cached blur masks keep card and background transitions off the CPU.
    let reduced = image::imageops::thumbnail(&image, 256, 144);
    let soft = image::imageops::blur(&reduced, 2.4);
    Artwork {
        sharp: upload(&image),
        soft: upload(&soft),
    }
}

pub(super) struct Landscape {
    pub city: Artwork,
    preview_art: Option<(&'static str, Artwork)>,
    pub name: &'static str,
    pub night: bool,
    next_check: Option<Instant>,
    offset: Vec2,
}

pub(super) fn cover(rect: Rect, aspect: f32, anchor: Vec2, zoom: f32) -> Rect {
    let ratio = rect.aspect_ratio() / aspect;
    let size = vec2(ratio.min(1.), (1. / ratio).min(1.)) / zoom;
    let corner = (vec2(1., 1.) - size) * anchor;
    Rect::from_min_size(corner.to_pos2(), size)
}
// Only bundled names may select an asset. Custom PNG and live Studio projects
// continue to use the user's manual launcher backdrop.
struct World {
    name: &'static str,
    original: &'static [u8],
    night: &'static [u8],
}

macro_rules! world {
    ($name:literal,$file:literal) => {
        World {
            name: $name,
            original: include_bytes!(concat!("../../ui/", $file, ".png")),
            night: include_bytes!(concat!("../../ui/night/", $file, ".png")),
        }
    };
}

const WORLDS: &[World] = &[
    world!("Cologne", "rooftop"),
    world!("Frost", "new-year"),
    world!("Castle", "castle"),
    world!("Sakura", "sakura"),
    world!("Dunes", "dunes"),
    world!("Lake", "lake"),
    world!("Harbor", "harbor"),
    world!("Farm", "farm"),
    world!("Heartwood", "heartwood"),
];

fn selected(label: &str, holiday: bool) -> &'static World {
    let label = match label.trim() {
        "Atelier" | "Nightfall" => "Lake",
        name => name,
    };
    WORLDS
        .iter()
        .find(|art| art.name == label)
        .unwrap_or(&WORLDS[holiday as usize])
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct GameAppearance {
    night: bool,
}

fn game_night(root: &Path, scene: &str) -> bool {
    fs::read(root.join("valk/menu_appearance.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<GameAppearance>(&bytes).ok())
        .map_or(scene.trim() == "Frost", |appearance| appearance.night)
}

impl Landscape {
    pub fn select(
        &mut self,
        ctx: &Context,
        root: &Path,
        cfg: &LauncherConfig,
        preview: Option<&str>,
    ) {
        let manual = cfg.holiday_background;
        let (art, night) = if let Some(label) = preview {
            (selected(label, manual), cfg.night_background)
        } else if cfg.match_game_scene {
            let now = Instant::now();
            if self.next_check.is_some_and(|t| t > now) {
                return;
            }
            self.next_check = Some(now + Duration::from_secs(2));
            let label = fs::read_to_string(root.join("valk/menu_scene.txt"))
                .unwrap_or_else(|_| "Frost".into());
            (selected(&label, manual), game_night(root, &label))
        } else {
            self.next_check = None;
            (selected("", manual), cfg.night_background)
        };
        if self.name != art.name || self.night != night {
            let bytes = if night { art.night } else { art.original };
            self.city = texture(ctx, bytes, art.name);
            self.name = art.name;
            self.night = night;
        }
    }

    pub fn new(ctx: &Context, holiday: bool) -> Self {
        let art = selected("", holiday);
        let name = art.name;
        let city = texture(ctx, art.original, name);
        Self {
            name,
            next_check: None,
            night: false,
            city,
            preview_art: None,
            offset: Vec2::ZERO,
        }
    }

    pub fn preview_texture(&mut self, ctx: &Context) -> [TextureId; 2] {
        let name = if self.name == "Sakura" {
            "Harbor"
        } else {
            "Sakura"
        };
        if let Some((loaded, image)) = &self.preview_art
            && *loaded == name
        {
            return image.layers();
        }
        let image = texture(ctx, selected(name, false).original, name);
        let id = image.layers();
        self.preview_art = Some((name, image));
        id
    }

    pub fn mark(&self, p: &Painter, center: Pos2, width: f32) {
        let (start, end) = if theme::current(p.ctx()) == Theme::Light {
            (rgba(12, 12, 17, 248), rgba(39, 34, 57, 237))
        } else {
            (rgba(255, 255, 255, 248), rgba(220, 211, 251, 237))
        };
        // Geist 820 stores its kerning in GPOS. egui 0.29 only reads legacy
        // kern pairs, so apply the three pair offsets in em units here.
        let em = width / 2.743;
        let format = TextFormat::simple(
            FontId::new(em.round(), FontFamily::Name("valk-wordmark".into())),
            start,
        );
        let mut job = egui::text::LayoutJob::default();
        for (letter, leading) in [("V", 0.), ("A", -0.088), ("L", 0.012), ("K", 0.008)] {
            job.append(letter, leading * em, format.clone());
        }
        let mut word = p.layout_job(job);
        let size = word.size();
        // Shear the whole word about its midpoint so the baseline stays level.
        let slope = (-4_f32).to_radians().tan();
        for row in &mut Arc::make_mut(&mut word).rows {
            for v in &mut row.visuals.mesh.vertices {
                let t = 0.8 * v.pos.x / size.x + 0.2 * v.pos.y / size.y;
                v.color = blend(start, end, t.clamp(0., 1.));
                v.pos.x += (size.y * 0.5 - v.pos.y) * slope;
            }
        }
        p.galley((center - size * 0.5).round(), word, start);
    }

    /// Reuse Home art in the page header and bring the content area to
    /// full opacity before the first scrollable setting.
    pub fn settings_backdrop(
        &mut self,
        p: &Painter,
        r: Rect,
        pal: theme::Palette,
        minimal: bool,
        upcoming: bool,
        phase: f32,
        time: f32,
    ) {
        let fade_end = (r.height() * 0.31).clamp(171., 232.);
        let ease = 1. - (1. - phase).powi(3);
        let mut strip = r;
        strip.max.y = lerp(r.bottom()..=fade_end, ease);
        let painter = p.with_clip_rect(strip);
        p.rect_filled(r, 0., pal.bg);
        if minimal {
            let origin = 94. - r.height() * 0.33;
            let position = r.translate(vec2(0., origin * ease));
            super::horizon::draw(
                &painter,
                position,
                time,
                self.offset,
                upcoming as u8 as f32,
                pal.light,
            );
        } else {
            let layers = if upcoming {
                self.preview_texture(p.ctx())
            } else {
                self.city.layers()
            };
            let uv = cover(r, 16. / 9., vec2(0.5, 0.22), 1.028).translate(self.offset * 0.009);
            let area = r.translate(vec2(0., -r.height() * 0.235 * ease));
            painter.image(layers[0], area, uv, Color32::WHITE);
            painter.image(
                layers[1],
                area,
                uv,
                Color32::WHITE.gamma_multiply(0.52 * ease),
            );
        }
        let mut overlay = Mesh::default();
        for (i, (y, alpha)) in [
            (0., if pal.light { 0.72 } else { 0.66 }),
            (0.42, 0.72),
            (0.76, 0.91),
            (1., 1.),
        ]
        .into_iter()
        .enumerate()
        {
            let color = pal.bg.gamma_multiply(if y == 1. {
                1.
            } else {
                lerp(0.18..=alpha, ease)
            });
            for x in [r.left(), r.right()] {
                overlay.colored_vertex(pos2(x, y * strip.height()), color);
            }
            if i > 0 {
                let v = (i as u32 - 1) * 2;
                overlay.add_triangle(v, v + 1, v + 2);
                overlay.add_triangle(v + 1, v + 2, v + 3);
            }
        }
        p.add(overlay);
    }

    pub fn draw(
        &mut self,
        p: &Painter,
        r: Rect,
        dim: f32,
        centered: bool,
        minimal: bool,
        preview_mix: f32,
        time: f32,
        dt: f32,
    ) {
        if dt > 0. {
            let target =
                (p.ctx().pointer_hover_pos().unwrap_or(r.center()) - r.center()) / r.size();
            self.offset += (target - self.offset) * (1. - (-6. * dt).exp());
        }
        if minimal {
            super::horizon::draw(
                p,
                r,
                time,
                self.offset,
                preview_mix,
                theme::current(p.ctx()) == Theme::Light,
            );
            return;
        }
        let (w, h) = (r.width(), r.height());
        let uv = cover(
            r,
            16. / 9.,
            if self.name == "Frost" && centered {
                vec2(0.64, 0.35)
            } else if self.name == "Frost" {
                vec2(0.50, 0.22)
            } else {
                vec2(0.66, 0.5)
            },
            1.028,
        )
        .translate(self.offset * 0.009);
        p.image(self.city.id(), r, uv, Color32::WHITE);
        if self.name == "Frost" {
            // Anchors on the 16:9 Frost capture at [-4,68.3,19,172,-3.3].
            // Derive both position and scale from the crop, including on ultrawide screens.
            let scale = r.size() / uv.size() / vec2(960., 540.);
            let screen = |x, y| r.min + (vec2(x, y) - uv.min.to_vec2() * vec2(960., 540.)) * scale;
            let breathe = 0.8 + 0.2 * (time * 1.6).sin();
            rooftop::glow(
                p,
                screen(848., 142.),
                vec2(44., 44.) * scale,
                [(54. * breathe) as u8, (29. * breathe) as u8, 4],
            );
            for (i, (x, y)) in [
                (451., 305.),
                (535., 306.),
                (493., 229.),
                (660., 351.),
                (411., 332.),
                (545., 340.),
            ]
            .into_iter()
            .enumerate()
            {
                let pulse = 0.77
                    + 0.13 * (2.2 * time + i as f32 * 1.22).sin()
                    + 0.09 * (4.7 * time + x).cos();
                rooftop::glow(
                    p,
                    screen(x, y),
                    vec2(43., 37.) * scale,
                    [(49. * pulse) as u8, (19. * pulse) as u8, 2],
                );
            }
            for (i, (x, y)) in [
                (426., 235.),
                (462., 194.),
                (485., 170.),
                (526., 199.),
                (554., 227.),
                (448., 275.),
                (510., 272.),
                (625., 299.),
                (687., 298.),
                (842., 219.),
                (882., 260.),
                (837., 307.),
            ]
            .into_iter()
            .enumerate()
            {
                let t = (time * 1.8 + i as f32 * 2.4).sin().max(0.).powi(3);
                if t > 0.01 {
                    rooftop::glow(
                        p,
                        screen(x, y),
                        vec2(13., 13.) * scale,
                        [(80. * t) as u8, (45. * t) as u8, (11. * t) as u8],
                    );
                }
            }
            // Small translucent voxel puffs trail downwind from the chimney.
            for i in 0..15 {
                let t = (i as f32 / 15. + time * 0.095).fract();
                let drift = t * (41. + 9. * (time * 0.81 + i as f32 * 1.9).sin());
                let size = vec2(10. + 18. * t, 9. + 16. * t) * scale;
                let opacity = 38. * (1. - t).powi(2);
                p.rect_filled(
                    Rect::from_center_size(screen(447. + drift, 126. - 95. * t), size),
                    0.,
                    rgba(195, 204, 238, opacity as u8),
                );
            }
        } else if self.name == "Cologne" && !self.night {
            rooftop::glow(
                p,
                r.min + vec2(0.56 * w, h * 0.57),
                vec2(w * 0.38, h * 0.34),
                [48, 11, 15],
            );
            rooftop::glow(
                p,
                r.min + vec2(0.69 * w, h * 0.20),
                vec2(w * 0.33, h * 0.56),
                [22, 4, 50],
            );
        }
        if preview_mix > 0. {
            let city = self.preview_texture(p.ctx());
            let uv = cover(r, 16. / 9., vec2(0.4, 0.45), 1.028).translate(self.offset * 0.009);
            p.image(city[0], r, uv, Color32::WHITE.gamma_multiply(preview_mix));
            let amount = 4. * preview_mix * (1. - preview_mix);
            if amount > 0.001 {
                p.image(city[1], r, uv, Color32::WHITE.gamma_multiply(0.65 * amount));
            }
        }
        if centered {
            // Keep the skyline clear, shading only the caption and foreground.
            let light = theme::current(p.ctx()) == Theme::Light;
            let color = |a| {
                if light {
                    rgba(244, 244, 253, a)
                } else {
                    rgba(6, 6, 18, a)
                }
            };
            let mut mesh = Mesh::default();
            let bands = if light {
                [
                    (0., 237),
                    (0.12, 144),
                    (0.25, 16),
                    (0.46, 0),
                    (0.63, 96),
                    (0.8, 217),
                    (1., 253),
                ]
            } else {
                [
                    (0., 202),
                    (0.12, 77),
                    (0.25, 0),
                    (0.46, 0),
                    (0.63, 64),
                    (0.8, 172),
                    (1., 240),
                ]
            };
            for (i, (y, a)) in bands.into_iter().enumerate() {
                let y = r.top() + h * y;
                mesh.colored_vertex(pos2(r.left(), y), color(a));
                mesh.colored_vertex(pos2(r.right(), y), color(a));
                if i > 0 {
                    let k = (i as u32 - 1) * 2;
                    mesh.add_triangle(k, k + 1, k + 2);
                    mesh.add_triangle(k + 1, k + 2, k + 3);
                }
            }
            p.add(Shape::mesh(mesh));
        } else {
            let mut mesh = Mesh::default();
            for (i, (x, a)) in [
                (0., 230),
                (0.18, 194),
                (0.33, 155),
                (0.46, 60),
                (0.62, 16),
                (1., 6),
            ]
            .into_iter()
            .enumerate()
            {
                mesh.colored_vertex(pos2(w * x, 0.), rgba(12, 9, 33, a));
                mesh.colored_vertex(pos2(w * x, h), rgba(12, 9, 33, a));
                if i > 0 {
                    let k = (i as u32 - 1) * 2;
                    mesh.add_triangle(k, k + 1, k + 2);
                    mesh.add_triangle(k + 1, k + 2, k + 3);
                }
            }
            p.add(Shape::mesh(mesh));
            shade(p, box_at(0., 0., w, 0.28 * h), false, 221, 0);
            shade(p, box_at(0., 0.52 * h, w, 0.48 * h), false, 0, 234);
        }
        for n in 1..=if self.name == "Cologne" { 58 } else { 0 } {
            let i = n as f32;
            let d = (i * 0.56984).fract();
            let y = ((i * 0.75488 + time * (0.01 + d * 0.031) * -0.45).rem_euclid(1.)) * h;
            if y > h * 0.7 {
                continue;
            }
            let x = (i * 0.618034).fract() * w + 13. * (time * 0.6 + i).sin();
            let twinkle = 0.55 + 0.45 * (time * 1.1 + i).sin();
            let light = if x < w * 0.42 { 0.25 } else { 0.89 };
            p.circle_filled(
                r.min + vec2(x, y),
                0.65 + 1.35 * d,
                rgba(244, 228, 255, ((75. + 128. * d) * twinkle * light) as u8),
            );
        }
        if dim > 0. {
            p.rect_filled(r, 0., rgba(12, 11, 24, (dim * 224.) as u8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_game_scene_is_bundled_and_custom_art_falls_back_to_manual() {
        assert_eq!(WORLDS.len(), 9);
        for art in WORLDS {
            let name = art.name;
            for bytes in [art.original, art.night] {
                assert_eq!(selected(name, false).name, name);
                let image = image::load_from_memory(bytes).unwrap();
                assert_eq!((image.width(), image.height()), (1920, 1080));
            }
        }
        assert_eq!(selected("Nightfall", true).name, "Lake");
        assert_eq!(selected("Lake\n", true).name, "Lake");
        assert_eq!(selected("PNG", true).name, "Frost");
        assert_eq!(selected("Studio", false).name, "Cologne");
        assert_eq!(selected("unknown", false).name, "Cologne");
    }
}
