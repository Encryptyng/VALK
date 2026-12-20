use eframe::egui::*;

pub const INK: Color32 = Color32::from_rgb(244, 244, 255);
pub const SUB: Color32 = Color32::from_rgb(182, 185, 208);
pub const GREEN: Color32 = Color32::from_rgb(114, 234, 178);
pub const RED: Color32 = Color32::from_rgb(255, 144, 139);
pub fn box_at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn font(size: f32) -> FontId {
    semibold(size)
}
pub fn text(p: &Painter, pos: Pos2, s: &str, size: f32, col: Color32) {
    p.text(pos, Align2::LEFT_CENTER, s, font(size), col);
}
pub fn sub(p: &Painter, pos: Pos2, s: &str, size: f32, col: Color32) {
    p.text(pos, Align2::LEFT_CENTER, s, medium(size), col);
}
pub fn fonts(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    let mut family = defs.families[&FontFamily::Proportional].clone();
    let win_fonts =
        PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into()))
            .join("Fonts");
    let body_candidates = [
        win_fonts.join("segoeui.ttf"),
        PathBuf::from("/System/Library/Fonts/Supplemental/Arial.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/inter/Inter-Regular.ttf"),
        PathBuf::from("/usr/share/fonts/TTF/DejaVuSans.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
        PathBuf::from("/usr/share/fonts/noto/NotoSans-Regular.ttf"),
        PathBuf::from("/usr/share/fonts/google-noto/NotoSans-Regular.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf"),
        PathBuf::from("/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf"),
    ];
    let bold_candidates = [
        win_fonts.join("segoeuib.ttf"),
        PathBuf::from("/System/Library/Fonts/Supplemental/Arial Bold.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/inter/Inter-SemiBold.ttf"),
        PathBuf::from("/usr/share/fonts/TTF/DejaVuSans-Bold.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"),
        PathBuf::from("/usr/share/fonts/noto/NotoSans-Bold.ttf"),
        PathBuf::from("/usr/share/fonts/google-noto/NotoSans-Bold.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf"),
        PathBuf::from("/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf"),
    ];
    if let Some(data) = body_candidates.iter().find_map(|p| std::fs::read(p).ok()) {
        defs.font_data
            .insert("body".into(), FontData::from_owned(data));
        defs.families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .insert(0, "body".into());
    }
    if let Some(data) = bold_candidates.iter().find_map(|p| std::fs::read(p).ok()) {
        defs.font_data
            .insert("bold".into(), FontData::from_owned(data));
        family.insert(0, "bold".into());
    }
    // OFL fonts pinned to static weights so all platforms see the same metrics.
    for (name, file) in [
        (
            "valk-wordmark",
            include_bytes!("../../ui/fonts/Geist-820.ttf").as_slice(),
        ),
        (
            "valk-title",
            include_bytes!("../../ui/fonts/Unbounded-750.ttf").as_slice(),
        ),
        (
            "valk-medium",
            include_bytes!("../../ui/fonts/Manrope-550.ttf").as_slice(),
        ),
        (
            "valk-semibold",
            include_bytes!("../../ui/fonts/Manrope-710.ttf").as_slice(),
        ),
    ] {
        defs.font_data
            .insert(name.into(), FontData::from_static(file));
        let mut fonts = family.clone();
        fonts.insert(0, name.into());
        defs.families.insert(FontFamily::Name(name.into()), fonts);
    }
    defs.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "valk-medium".into());
    defs.families
        .insert(FontFamily::Name("strong".into()), family);
    ctx.set_fonts(defs);
}
use std::path::PathBuf;

pub fn glyph(p: &Painter, kind: &str, c: Pos2, size: f32, col: Color32) {
    let sc = size / 20.;
    let at = |x, y| c + vec2(x, y) * sc;
    let stroke = Stroke::new((1.7 * sc).max(1.35), col);
    let path = |points: &[(f32, f32)]| {
        p.add(Shape::line(
            points.iter().map(|(x, y)| at(*x, *y)).collect(),
            stroke,
        ));
    };
    let rect = |x, y, w, h| {
        p.rect_stroke(
            Rect::from_center_size(at(x, y), vec2(w, h) * sc),
            2. * sc,
            stroke,
        );
    };
    match kind {
        "Graphics" | "Cube" | "Folder" | "Scene" | "Camera" => {
            super::home::outline(p, kind, c, col)
        }
        "Grid" => {
            for x in [-5., 5.] {
                for y in [-5., 5.] {
                    p.rect_stroke(Rect::from_center_size(at(x, y), Vec2::splat(6. * sc)),
                        1.1 * sc, stroke);
                }
            }
        }
        "Trash" => {
            path(&[(-8., -5.), (8., -5.)]);
            path(&[(-6., -5.), (-5., 8.), (5., 8.), (6., -5.)]);
            path(&[(-3., -5.), (-2., -8.), (2., -8.), (3., -5.)]);
            for x in [-2., 2.] {
                path(&[(x, -2.), (x, 5.)]);
            }
        }
        "Layout" => {
            rect(0., 0., 16., 15.);
            path(&[(-8., -2.), (8., -2.)]);
            path(&[(-2., -2.), (-2., 7.)]);
        }
        "Sword" => {
            path(&[
                (-7., -8.),
                (-3., -7.),
                (6., 2.),
                (2., 6.),
                (-7., -3.),
                (-7., -8.),
            ]);
            path(&[(0., 8.), (8., 0.)]);
            path(&[(4., 4.), (8., 8.)]);
        }
        "Eye" => {
            path(&[
                (-9., 0.),
                (-6., -4.),
                (-3., -5.5),
                (3., -5.5),
                (6., -4.),
                (9., 0.),
                (6., 4.),
                (3., 5.5),
                (-3., 5.5),
                (-6., 4.),
                (-9., 0.),
            ]);
            p.circle_stroke(c, 2.4 * sc, stroke);
        }
        "User" => {
            p.circle_stroke(at(0., -4.), 4. * sc, stroke);
            path(&[
                (-7., 8.),
                (-6., 4.),
                (-3., 2.),
                (3., 2.),
                (6., 4.),
                (7., 8.),
            ]);
        }
        "Lock" => {
            rect(0., 3., 14., 11.);
            path(&[
                (-4., -2.),
                (-4., -5.),
                (-2., -8.),
                (2., -8.),
                (4., -5.),
                (4., -2.),
            ]);
            path(&[(0., 2.), (0., 5.)]);
        }
        "Plus" => {
            path(&[(-6., 0.), (6., 0.)]);
            path(&[(0., -6.), (0., 6.)]);
        }
        "Snow" => {
            for i in 0..6 {
                let v = Vec2::angled(
                    i as f32 * std::f32::consts::FRAC_PI_3 + std::f32::consts::FRAC_PI_6,
                ) * sc;
                p.line_segment([c, c + v * 9.], stroke);
                for k in [-1., 1.] {
                    p.line_segment([c + v * 4., c + v * 6. + v.rot90() * k * 2.7], stroke);
                }
            }
        }
        "Fir" => {
            path(&[
                (0., -9.),
                (-5., -2.),
                (-3., -2.),
                (-8., 5.),
                (8., 5.),
                (3., -2.),
                (5., -2.),
                (0., -9.),
            ]);
            path(&[(0., 5.), (0., 9.)]);
        }
        "Sliders" => {
            for sign in [-1., 1.] {
                let x = sign * 3.;
                let y = sign * 4.5;
                path(&[(-8., y), (x - 2.7, y)]);
                path(&[(x + 2.7, y), (8., y)]);
                p.circle_stroke(at(x, y), 2.7 * sc, stroke);
            }
        }
        "Home" => {
            path(&[(-9., 0.), (0., -8.), (9., 0.)]);
            path(&[
                (-7., -1.),
                (-7., 7.),
                (-2., 7.),
                (-2., 2.),
                (2., 2.),
                (2., 7.),
                (7., 7.),
                (7., -1.),
            ]);
        }
        "Check" => path(&[(-7., 0.), (-2., 5.), (7., -5.)]),
        "Next" => path(&[(-2.,-5.),(3.,0.),(-2.,5.)]),
        "Back" => {
            path(&[(-8.,0.), (8.,0.)]);
            path(&[(-2.,-6.),(-8.,0.),(-2.,6.)]);
        }
        "Reset" => {
            let arc = (0..=20).map(|i| c + Vec2::angled(-2.5 + 5.3*i as f32/20.) * 7. * sc).collect();
            p.add(Shape::line(arc, stroke));
            path(&[(-7.,-9.),(-7.,-3.),(-1.,-3.)]);
        }
        "Chat" => {
            path(&[(-8.,-6.),(8.,-6.),(8.,5.),(-1.,5.),(-6.,9.),(-6.,5.),(-8.,5.),(-8.,-6.)]);
            for x in [-4., 0., 4.] {
                p.circle_filled(at(x,-0.5), 1.1 * sc, col);
            }
        }
        "External" => {
            path(&[(-5.,5.),(5.,-5.)]);
            path(&[(-3.,-5.),(5.,-5.),(5.,3.)]);
        }
        "Down" => path(&[(-5., -2.), (0., 3.), (5., -2.)]),
        "Search" => {
            p.circle_stroke(at(-1.6, -1.6), 5.9 * sc, stroke);
            path(&[(3., 3.), (8., 8.)]);
        }
        "Memory" => {
            rect(0., 0., 13., 13.);
            rect(0., 0., 6., 6.);
            for n in [-3., 3.] {
                for v in [-1., 1.] {
                    path(&[(n, v * 6.5), (n, v * 9.)]);
                    path(&[(v * 6.5, n), (v * 9., n)]);
                }
            }
        }
        "Copy" => {
            rect(2., 2., 11., 12.);
            path(&[(-7., 4.), (-7., -7.), (3., -7.)]);
        }
        "Statistics" => {
            for (x, h) in [(-6., 1.), (0., -4.), (6., -8.)] {
                p.rect_filled(Rect::from_min_max(at(x - 1.6, h), at(x + 1.6, 7.)), 1., col);
            }
        }
        "Play" => {
            p.add(Shape::convex_polygon(
                vec![at(-5., -7.), at(7., 0.), at(-5., 7.)],
                col,
                Stroke::NONE,
            ));
        }
        "Logs" => {
            rect(0., 0., 17., 15.);
            path(&[(-5., -3.), (-2., 0.), (-5., 3.)]);
            path(&[(0., 3.), (5., 3.)]);
        }
        "Clock" => {
            p.circle_stroke(c, 8. * sc, stroke);
            path(&[(0., -5.), (0., 0.), (4., 2.)]);
        }
        "Trend" => {
            path(&[(-8., 5.), (-2., -1.), (1., 2.), (8., -6.)]);
            path(&[(2., -6.), (8., -6.), (8., 0.)]);
        }
        "Star" => {
            let points = (0..=10)
                .map(|i| {
                    c + Vec2::angled((i as f32 * 0.2 - 0.5) * std::f32::consts::PI)
                        * sc
                        * if i % 2 == 0 { 9. } else { 4.6 }
                })
                .collect();
            p.add(Shape::line(points, stroke));
        }
        "Close" => {
            path(&[(-6., -6.), (6., 6.)]);
            path(&[(-6., 6.), (6., -6.)]);
        }
        _ => {
            p.circle_stroke(c, 6. * sc, stroke);
            p.circle_stroke(c, 2. * sc, stroke);
            for i in 0..8 {
                let v = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                p.line_segment([c + v * 6. * sc, c + v * 9. * sc], stroke);
            }
        }
    }
}
pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}
pub fn glass(a: u8) -> Color32 {
    rgba(255, 255, 255, a)
}
pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let [r, g, b, a] = std::array::from_fn(|i| lerp(a[i] as f32..=b[i] as f32, t) as u8);
    Color32::from_rgba_premultiplied(r, g, b, a)
}
pub fn shade(p: &Painter, r: Rect, horiz: bool, a: u8, b: u8) {
    let mut m = Mesh::default();
    for (v, k) in [
        (r.left_top(), a),
        (r.right_top(), if horiz { b } else { a }),
        (r.right_bottom(), b),
        (r.left_bottom(), if horiz { a } else { b }),
    ] {
        m.colored_vertex(v, Color32::from_rgba_unmultiplied(7, 9, 21, k));
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("valk-title".into()))
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("valk-medium".into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("valk-semibold".into()))
}

#[derive(Default)]
pub(super) struct Heads {
    profiles: std::collections::HashMap<String, Option<TextureHandle>>,
    guest: Option<TextureHandle>,
}

impl Heads {
    fn load(p: &Painter, game: &std::path::Path, id: &str) -> Option<TextureHandle> {
        let path = if cfg!(debug_assertions) && id == "preview" {
            std::path::PathBuf::from(std::env::var_os("VALK_STUDIO_SKIN")?)
        } else {
            let uuid = id.strip_prefix("ms:")?.replace('-', "").to_ascii_lowercase();
            if uuid.len() != 32 || !uuid.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            game.join("valk").join("skins").join(format!("{uuid}.png"))
        };
        if std::fs::metadata(&path).ok()?.len() > 1024 * 1024 {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .ok()?;
        if !matches!(reader.into_dimensions().ok()?, (64, 32) | (64, 64)) {
            return None;
        }
        let pixels = image::load_from_memory(&bytes).ok()?.into_rgba8();
        let image = ColorImage::from_rgba_unmultiplied([64, pixels.height() as usize], &pixels);
        Some(
            p.ctx()
                .load_texture("valk-profile", image, TextureOptions::NEAREST),
        )
    }
    pub(super) fn draw(
        &mut self,
        p: &Painter,
        game: &std::path::Path,
        id: &str,
        pos: Pos2,
    ) {
        let texture = self.profiles
            .entry(id.to_owned())
            .or_insert_with(|| Self::load(p, game, id))
            .as_ref()
            .unwrap_or_else(|| self.guest.get_or_insert_with(|| super::avatar3d::guest_texture(p.ctx()).0));
        let h = texture.size_vec2().y;
        for (u, padding) in [(8., 0.), (40., 1.5)] {
            let rect = Rect::from_min_size(pos, vec2(32., 32.)).expand(padding);
            p.image(
                texture.id(),
                rect,
                box_at(u / 64., 8. / h, 8. / 64., 8. / h),
                Color32::WHITE,
            );
        }
    }
}
