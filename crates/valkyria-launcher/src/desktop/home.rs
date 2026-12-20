use super::*;

#[path = "launch_button.rs"]
mod launch;
use launch::{Action, launch_button};

/// A continuous vertical highlight with rounded corners at any UI scale.
fn rounded_gradient(p: &Painter, r: Rect, radius: f32, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    for i in 0..=17 {
        let lower = i > 8;
        let angle =
            if lower { (17 - i) as f32 } else { i as f32 } * std::f32::consts::FRAC_PI_2 / 8.;
        let dy = radius * (1. - angle.cos());
        let inset = radius * (1. - angle.sin());
        let y = if lower { r.bottom() - dy } else { r.top() + dy };
        let ink = blend(top, bottom, (y - r.top()) / r.height());
        mesh.colored_vertex(pos2(r.left() + inset, y), ink);
        mesh.colored_vertex(pos2(r.right() - inset, y), ink);
        if i > 0 {
            let k = 2 * (i - 1);
            mesh.add_triangle(k, k + 1, k + 2);
            mesh.add_triangle(k + 1, k + 2, k + 3);
        }
    }
    p.add(Shape::mesh(mesh));
}

pub(super) fn margin(w: f32) -> f32 {
    (w * 0.041).clamp(30., 92.).round()
}

pub(super) fn cards_inset(w: f32, h: f32) -> f32 {
    (h * 0.25).min(w * 0.175).clamp(120., 265.).round() + margin(w) * 0.75
}

fn card_box(ui: &Ui, r: Rect, id: &str, enabled: bool) -> (Response, Rect, f32) {
    let b = if enabled {
        hit(ui, r, id)
    } else {
        ui.interact(r, ui.id().with(id), Sense::hover())
    };
    let hover = transition(
        ui.ctx(),
        b.id,
        enabled && (b.hovered() || b.has_focus()),
        0.16,
    );
    let lift = if b.is_pointer_button_down_on() {
        1.
    } else {
        -4. * hover
    };
    (b, r.translate(vec2(0., lift)), hover)
}

fn edition_card(
    ui: &Ui,
    rect: Rect,
    title: &str,
    image: [TextureId; 2],
    next: bool,
    selected: bool,
    enabled: bool,
) -> bool {
    let (b, r, hover) = card_box(ui, rect, title, enabled);
    let p = ui.painter();
    let scale = (rect.height() / 175.).clamp(0.78, 1.28);
    let pad = (22. * scale).round();
    let radius = (15. * scale).round();
    let uv = landscape::cover(r, 16. / 9., vec2(0.5, 0.56), 1.025 + 0.055 * hover);
    let focus = transition(ui.ctx(), b.id.with("focus"), selected || hover > 0.01, 0.22);
    let light = (203. + 52. * focus) as u8;
    Image::new((image[0], r.size()))
        .tint(Color32::from_gray(light))
        .uv(uv)
        .rounding(radius)
        .paint_at(ui, r);
    if focus < 1. {
        Image::new((image[1], r.size()))
            .uv(uv)
            .rounding(radius)
            .tint(Color32::WHITE.gamma_multiply(0.52 * (1. - focus)))
            .paint_at(ui, r);
    }
    rounded_gradient(
        p,
        r,
        radius,
        rgba(10, 9, 29, (32. - 30. * hover) as u8),
        rgba(7, 7, 24, 231),
    );
    let edge = if selected || b.has_focus() {
        Stroke::new(2_f32, Color32::from_rgb(177, 150, 255))
    } else {
        Stroke::new(1_f32, glass((45. + hover * 120.) as u8))
    };
    p.rect_stroke(r, radius, edge);
    if selected {
        let c = r.right_top() + vec2(-pad - 7., pad + 6.);
        p.circle_filled(c, 12. * scale, Color32::from_rgb(186, 163, 255));
        glyph(p, "Check", c, 14. * scale, Color32::from_rgb(28, 18, 54));
    }
    if next {
        let text = "Coming soon";
        let size = (12. * scale).max(11.);
        let width = p
            .layout_no_wrap(text.into(), semibold(size), Color32::WHITE)
            .size()
            .x
            + 25.;
        let tag = box_at(r.left() + pad, r.top() + pad, width, size + 14.);
        p.rect_filled(tag, 7., rgba(20, 15, 41, 207));
        p.rect_stroke(tag, 7., Stroke::new(1_f32, glass(41)));
        p.text(
            tag.center(),
            Align2::CENTER_CENTER,
            text,
            semibold(size),
            Color32::WHITE,
        );
    }
    p.text(
        r.left_bottom() + vec2(pad, -pad + 4.),
        Align2::LEFT_BOTTOM,
        title,
        display(22. * scale),
        Color32::WHITE,
    );
    b.clicked()
}

impl Desktop {
    pub(super) fn welcome(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let pal = palette(ui);
        let s = (w / 1180.).min(h / 730.).clamp(0.78, 1.5);
        let centered = !self.session.cfg.show_character;
        let width = (308. * s).clamp(262., 368.);
        let x = if centered {
            (w - width) * 0.5
        } else {
            (w * 0.079).clamp(44., 146.)
        };
        let mid = h * if centered && !self.session.cfg.minimal_background {
            0.59
        } else {
            0.49
        };
        let mark = 302. * s;
        let cx = x + width * 0.5;
        let title = pos2(cx, mid - 75. * s);
        let rise = (1. - self.phase).powi(3) * 13.;
        let p = ui.painter().clone();
        let mut shadow = epaint::RectShape::filled(
            Rect::from_center_size(pos2(cx, mid), vec2(width + 90., 265. * s)),
            72.,
            if pal.light {
                rgba(244, 242, 255, 170)
            } else {
                rgba(6, 6, 20, 155)
            },
        );
        shadow.blur_width = 110. * s;
        p.add(shadow);
        let reveal = 1. - (1. - (self.phase / 0.76).min(1.)).powi(2);
        let mut clip = p.clip_rect();
        clip.max.x = title.x - mark * 0.55 + reveal * mark * 1.1;
        self.scene
            .mark(&p.with_clip_rect(clip), title + vec2(0., rise), mark);
        let mut below = ui.new_child(
            UiBuilder::new()
                .id_salt("welcome-actions")
                .max_rect(ui.max_rect()),
        );
        below.set_opacity(((self.phase - 0.18) / 0.67).clamp(0., 1.));
        let p = below.painter().clone();
        let intro = if self.session.profiles.is_empty() {
            "Sign in to play Minecraft Java Edition."
        } else {
            "Welcome back. Choose an account to play."
        };
        p.text(
            pos2(cx, mid + 4. * s + rise),
            Align2::CENTER_CENTER,
            intro,
            medium((16. * s).clamp(14., 21.)),
            pal.ink,
        );
        let r = box_at(x, mid + 44. * s + rise, width, (55. * s).clamp(48., 66.));
        if launch_button(
            &mut below,
            r,
            Action::Login(self.session.accounts.is_some()),
            self.session.cfg.animate_background,
            self.clock,
        ) {
            self.begin_login();
        }
        if !self.session.profiles.is_empty() {
            let other = box_at(x, r.bottom() + 12., r.width(), 40.);
            let pick = hit(&below, other, "choose-saved");
            let hover = transition(ui.ctx(), pick.id, pick.hovered() || pick.has_focus(), 0.14);
            p.rect_filled(
                other,
                10.,
                blend(pal.panel.gamma_multiply(0.65), pal.selected, hover),
            );
            p.rect_stroke(
                other,
                10.,
                Stroke::new(1_f32, blend(pal.line, pal.accent, hover)),
            );
            glyph(
                &p,
                "User",
                other.left_center() + vec2(23., 0.),
                17.,
                pal.accent,
            );
            glyph(
                &p,
                "Next",
                other.right_center() - vec2(22. - hover * 2., 0.),
                16.,
                pal.sub,
            );
            p.text(
                other.center(),
                Align2::CENTER_CENTER,
                "Use a saved account",
                medium(14.),
                pal.ink,
            );
            if pick.clicked() {
                self.go(Page::Accounts);
            }
        } else if self.session.accounts.is_none() {
            p.text(
                r.left_bottom() + vec2(0., 22.),
                Align2::LEFT_CENTER,
                "Account storage unavailable",
                medium(13.),
                pal.red,
            );
        }
        self.draw_greeter(ui);
        self.community_links(ui, margin(w), h - 40., s);
    }

    pub(super) fn home(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let pal = palette(ui);
        let p = ui.painter().clone();
        let left = margin(w);
        let s = (w / 1180.).min(h / 740.).clamp(0.79, 1.42);
        let bh = (56. * s).clamp(46., 68.).round();
        let cards_top = (h - cards_inset(w, h)).round();
        let y = (h * 0.42 + 10. * (1. - self.phase).powi(3))
            .min(cards_top - 49. * s - bh - 63.)
            .round();
        let title = if self.preview_26 {
            "26.4"
        } else {
            "Muninn"
        };
        let face = display((51. * s).round());
        let mut heading = p.layout_no_wrap(title.into(), face, Color32::WHITE);
        let height = heading.size().y;
        let tint = if pal.light {
            Color32::from_rgb(86, 54, 184)
        } else {
            Color32::from_rgb(198, 180, 255)
        };
        let heading_width = heading.size().x;
        for row in &mut Arc::make_mut(&mut heading).rows {
            for vertex in &mut row.visuals.mesh.vertices {
                let t = (vertex.pos.x / heading_width).clamp(0., 1.);
                vertex.color = blend(pal.ink, tint, t * t);
            }
        }
        p.galley(pos2(left - 2., y - 3. * s - height * 0.5), heading, pal.ink);
        let eyebrow = pos2(left + 10., y - 61. * s);
        let ink = if pal.light {
            pal.accent
        } else {
            Color32::from_rgb(201, 191, 251)
        };
        glyph(&p, "Cube", eyebrow, 18., ink);
        let mut job = egui::text::LayoutJob::simple_singleline(
            if self.preview_26 {
                "MINECRAFT JAVA EDITION".into()
            } else {
                format!("MINECRAFT 1.8.9  ·  {}", self.session.cfg.game_renderer.label().to_ascii_uppercase())
            },
            semibold((13. * s).clamp(11., 16.)),
            ink,
        );
        job.sections[0].format.extra_letter_spacing = 1.7 * s;
        let label = p.layout_job(job);
        p.galley(eyebrow + vec2(18., -label.size().y * 0.5), label, ink);
        let launching = self.session.play_after_setup && self.session.setup.is_some()
            || self.session.launch_pending;
        let busy = self.session.game.is_some()
            || self.session.login.is_some()
            || self.session.setup.is_some();
        let action = Action::game(&self.session, self.preview_26);
        let bw = (240. * s).clamp(204., 304.).round();
        let r = box_at(left, (y + 49. * s).round(), bw, bh);
        if launch_button(ui, r, action, self.session.cfg.animate_background, self.clock) {
            if let Err(e) = self.session.launch() {
                self.session.error(e);
            } else {
                ui.ctx().request_repaint();
            }
        }
        if !self.preview_26 {
            let option = box_at(r.right() + 10., r.top(), bh, bh);
            let response = hit(
                ui,
                option,
                if launching {
                    "cancel_launch"
                } else {
                    "quick_settings"
                },
            )
            .on_hover_text(if launching {
                "Cancel launch"
            } else {
                "Minecraft settings"
            });
            let hover = transition(
                ui.ctx(),
                response.id,
                response.hovered() || response.has_focus(),
                0.14,
            );
            p.rect_filled(
                option,
                12.,
                blend(pal.panel.gamma_multiply(0.76), pal.selected, hover),
            );
            p.rect_stroke(
                option,
                12.,
                Stroke::new(1_f32, blend(pal.line, pal.accent, hover * 0.76)),
            );
            if response.has_focus() {
                p.rect_stroke(option, 11., Stroke::new(1_f32, pal.accent));
            }
            glyph(
                &p,
                if launching { "Close" } else { "Sliders" },
                option.center() - vec2(0., hover),
                (21. * s).clamp(18., 26.) + hover,
                blend(pal.ink, pal.accent, hover),
            );
            if response.clicked() {
                if launching {
                    self.cancel_flow();
                } else {
                    self.settings_tab = browse::SettingsTab::Game;
                    self.settings_query.clear();
                    self.go(Page::Settings);
                }
            }
        }
        if self.session.cfg.show_character && !self.preview_26 {
            // Reserve the bottom row for version selection, including its hit targets.
            let backdrop = box_at(0., 0., w, h - cards_inset(w, h) + h * 0.075);
            let mut scene =
                ui.new_child(UiBuilder::new().id_salt("home-player").max_rect(backdrop));
            self.draw_greeter(&mut scene);
        } else {
            self.greeter = None;
        }
        self.community_links(ui, left, r.bottom() + (34. * s).clamp(30., 42.), s);
        self.editions(ui, w, h, !launching && !busy);
    }

    fn draw_greeter(&mut self, ui: &mut Ui) {
        if !self.session.cfg.show_character {
            self.greeter = None;
            return;
        }
        let id = self
            .session
            .active()
            .map(|p| p.id.as_str())
            .unwrap_or("guest");
        self.greeter
            .get_or_insert_with(|| avatar3d::Greeter::new(ui.ctx()))
            .show(
                ui,
                &self.session.game_root,
                if self.session.cfg.use_player_skin {
                    id
                } else {
                    "valk-guest"
                },
                self.clock,
                self.session.cfg.animate_background,
                self.session.game.is_none(),
                self.preview.is_some(),
                rooftop::Perch::scene(self.scene.name),
            );
    }
    fn editions(&mut self, ui: &mut Ui, w: f32, h: f32, enabled: bool) {
        let pad = margin(w);
        let gap = (w * 0.016).clamp(12., 28.).round();
        let top = (h - cards_inset(w, h)).round();
        let height = (h - top - pad * 0.75).round();
        let width = (w - pad * 2. - gap) * 0.5;
        let entry = |index: f32| {
            let t = ((self.phase - index * 0.11) / 0.78).clamp(0., 1.);
            (1. - t).powi(3) * 23.
        };
        let first = box_at(pad, top + entry(0.), width, height);
        let second = box_at(pad + width + gap, top + entry(1.), width, height);
        let next_art = self.scene.preview_texture(ui.ctx());
        if edition_card(
            ui,
            first,
            "Muninn  ·  1.8.9",
            self.scene.city.layers(),
            false,
            !self.preview_26,
            enabled,
        ) {
            self.preview_26 = false;
        }
        if edition_card(ui, second, "26.4", next_art, true, self.preview_26, enabled) {
            self.preview_26 = true;
        }
    }
}

pub(super) fn outline(p: &Painter, kind: &str, c: Pos2, color: Color32) {
    let stroke = Stroke::new(1.45_f32, color);
    let at = |x, y| c + vec2(x, y);
    let path = |points: &[(f32, f32)]| {
        p.add(Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    match kind {
        "Cube" => {
            path(&[
                (0., -8.),
                (7., -4.),
                (7., 4.),
                (0., 8.),
                (-7., 4.),
                (-7., -4.),
                (0., -8.),
            ]);
            path(&[(-7., -4.), (0., 0.), (7., -4.)]);
            path(&[(0., 0.), (0., 8.)]);
        }
        "Graphics" => {
            p.rect_stroke(
                Rect::from_center_size(at(0., -1.6), vec2(16., 11.)),
                2.,
                stroke,
            );
            path(&[(0., 4.), (0., 7.)]);
            path(&[(-4., 7.), (4., 7.)]);
        }
        "Scene" => {
            p.rect_stroke(Rect::from_center_size(c, vec2(17., 15.)), 3., stroke);
            p.circle_filled(at(-3.5, -3.), 1.4, color);
            path(&[(-8., 4.), (-4., 0.), (-1., 3.), (4., -2.), (8., 2.)]);
        }
        "Camera" => {
            path(&[
                (-8., -3.),
                (-7., -4.),
                (-4., -4.),
                (-2., -7.),
                (2., -7.),
                (4., -4.),
                (7., -4.),
                (8., -3.),
                (8., 5.),
                (7., 6.),
                (-7., 6.),
                (-8., 5.),
                (-8., -3.),
            ]);
            p.circle_stroke(at(0., 1.), 3., stroke);
        }
        "Folder" => path(&[
            (-8., -6.),
            (-3., -6.),
            (-1., -4.),
            (7., -4.),
            (8., -3.),
            (8., 5.),
            (7., 6.),
            (-7., 6.),
            (-8., 5.),
            (-8., -6.),
        ]),
        _ => glyph(p, kind, c, 17., color),
    }
}
