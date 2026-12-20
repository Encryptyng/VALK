use super::*;

fn arrow(p: &Painter, center: Pos2, s: f32, ink: Color32) {
    p.add(Shape::convex_polygon(
        vec![
            center + vec2(-0.38, -0.5) * s,
            center + vec2(0.48, 0.) * s,
            center + vec2(-0.38, 0.5) * s,
        ],
        ink,
        Stroke::NONE,
    ));
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum Action {
    Login(bool),
    Play(bool),
    Working(&'static str, Option<f32>),
    Running(u64),
    Preview,
}

impl Action {
    pub(super) fn game(session: &Session, preview: bool) -> Self {
        if preview {
            Self::Preview
        } else if session.game.is_some() {
            Self::Running(session.history.elapsed_secs())
        } else if session.login.is_some() {
            Self::Working("Signing in", None)
        } else if let Some(job) = &session.setup {
            Self::checking(&job.progress)
        } else if session.launch_pending {
            Self::Working("Launching", None)
        } else {
            Self::Play(
                !session.ready && !session.game_root.join("versions/1.8.9/1.8.9.jar").is_file(),
            )
        }
    }

    fn checking(progress: &install::Progress) -> Self {
        if progress.total > 0 {
            let ratio = progress.done.min(progress.total) as f32 / progress.total as f32;
            return Self::Working("Verifying", Some(ratio));
        }
        let stage = match progress.stage {
            "Installing Minecraft 1.8.9" => "Installing",
            "Checking the asset index" => "Checking assets",
            _ => "Finding game",
        };
        Self::Working(stage, None)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Login(_) => "Sign in with Microsoft",
            Self::Play(true) => "Set up and play",
            Self::Play(false) => "Launch",
            Self::Working(stage, _) => stage,
            Self::Running(_) => "Playing",
            Self::Preview => "Coming soon",
        }
    }
}

fn play_time(seconds: u64) -> String {
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

// One diagonal highlight, clipped to the rounded silhouette. No offscreen texture.
fn shine(p: &Painter, r: Rect, radius: f32, t: f32) {
    if !(0.0..1.0).contains(&t) {
        return;
    }
    let half = r.width() * 0.21;
    let x = r.left() + r.width() * (1.62 * t - 0.31);
    let mut mesh = Mesh::default();
    for row in 0..=20 {
        let y = r.top() + r.height() * row as f32 / 20.;
        let dy = (radius - (y - r.top()).min(r.bottom() - y)).max(0.);
        let dx = radius - (radius * radius - dy * dy).max(0.).sqrt();
        let mid = x - (y - r.center().y) * 0.27;
        for offset in [-half, 0., half] {
            let point = (mid + offset).clamp(r.left() + dx, r.right() - dx);
            let weight = (1. - (point - mid).abs() / half).max(0.);
            mesh.colored_vertex(
                pos2(point, y),
                Color32::from_white_alpha((weight * 81.) as u8),
            );
        }
        if row > 0 {
            for i in [3 * row - 3, 3 * row - 2] {
                mesh.add_triangle(i, i + 1, i + 3);
                mesh.add_triangle(i + 1, i + 4, i + 3);
            }
        }
    }
    p.add(Shape::mesh(mesh));
}

const SWEEP_SECONDS: f64 = 2.4;

// The highlight wraps beyond the rounded edges. Hover never resets the cycle.
fn launch_motion(seconds: f64) -> (f32, f32) {
    let phase = (seconds.rem_euclid(SWEEP_SECONDS) / SWEEP_SECONDS) as f32;
    let pulse = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
    (phase, pulse)
}

pub(super) fn launch_button(
    ui: &mut Ui,
    r: Rect,
    action: Action,
    motion: bool,
    clock: f32,
) -> bool {
    let enabled = matches!(action, Action::Play(_) | Action::Login(true));
    let login = matches!(action, Action::Login(_));
    let working = matches!(action, Action::Working(..));
    let label = action.label();
    let response = ui.interact(
        r,
        ui.id()
            .with(if login { "login_action" } else { "main_action" }),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    let hot = enabled && (response.hovered() || response.has_focus());
    let t = transition(ui.ctx(), response.id, hot, 0.17);
    let pressed = response.is_pointer_button_down_on() && enabled;
    let press = transition(ui.ctx(), response.id.with("press"), pressed, 0.075);
    let r = if motion {
        r.translate(vec2(0., -1.5 * t + 2.5 * press))
            .shrink2(vec2(1.3, 0.6) * press)
    } else {
        r
    };
    winter::button(ui, &response, r, if login { 5. } else { 2. });
    let p = ui.painter();
    let pal = palette(ui);
    let radius = r.height() * 0.25;
    let col = if matches!(action, Action::Running(_)) {
        pal.ink
    } else if !enabled && !working {
        pal.sub
    } else if pal.light {
        Color32::WHITE
    } else {
        Color32::from_rgb(33, 20, 62)
    };
    let looping = motion && matches!(action, Action::Play(_));
    let (phase, pulse) = if looping {
        let now = ui.input(|i| i.time);
        if ui.input(|i| !i.focused && !i.viewport().minimized.unwrap_or(false)) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(40));
        }
        launch_motion(now)
    } else {
        (0., 0.)
    };
    if enabled || working {
        let glow = (if pal.light { 0.26 } else { 0.42 }) + 0.18 * pulse + 0.18 * t - press * 0.21;
        let mut shadow = epaint::RectShape::filled(
            r.shrink(4.).translate(vec2(0., 8. + t * 3.)),
            radius,
            Color32::from_rgb(139, 102, 255).gamma_multiply(glow),
        );
        shadow.blur_width = 28. + 7. * pulse + 10. * t;
        p.add(shadow);
        let (top, bottom) = if pal.light {
            (
                Color32::from_rgb(126, 87, 252),
                Color32::from_rgb(91, 56, 205),
            )
        } else {
            (
                Color32::from_rgb(222, 212, 255),
                Color32::from_rgb(183, 163, 255),
            )
        };
        let lit = |c| {
            blend(
                blend(c, Color32::WHITE, t * 0.19),
                Color32::BLACK,
                press * 0.08,
            )
        };
        rounded_gradient(p, r, radius, lit(top), lit(bottom));
        rounded_gradient(
            p,
            r,
            radius,
            Color32::from_white_alpha(65),
            Color32::from_black_alpha(30),
        );
        let face = Rect::from_min_max(r.min + vec2(0., 1.), r.max - vec2(0., 2. - press));
        rounded_gradient(p, face, radius - 1., lit(top), lit(bottom));
        if looping {
            shine(p, face, radius - 1., phase);
        }
    } else {
        p.rect_filled(r, radius, pal.surface);
        p.rect_stroke(r, radius, Stroke::new(1_f32, pal.line));
    }
    if response.has_focus() {
        p.rect_stroke(r.expand(3.), radius + 3., Stroke::new(1.5_f32, pal.accent));
    }

    let size = if login {
        15.
    } else {
        (r.height() * 0.305).clamp(14., 19.)
    };
    let text = p.layout_no_wrap(label.into(), semibold(size), col);
    let width = text.size().x;
    let tail = match action {
        Action::Play(_) => 27.,
        Action::Working(_, Some(_)) => 51.,
        Action::Running(sec) => {
            if sec >= 3600 {
                80.
            } else {
                58.
            }
        }
        _ => 0.,
    };
    let left = r.center().x - (width + 30. + tail) / 2.;
    let cy = r.center().y - if working { 3. } else { 0. };
    let center = pos2(left + 10., cy);
    p.galley(pos2(left + 30., cy - text.size().y * 0.5), text, col);
    let end = left + 30. + width;
    match action {
        Action::Login(_) => {
            p.rect_filled(
                Rect::from_center_size(center, Vec2::splat(25.)),
                5.,
                Color32::WHITE,
            );
            for (i, c) in [0xf25022, 0x7fba00, 0x00a4ef, 0xffb900]
                .into_iter()
                .enumerate()
            {
                p.rect_filled(
                    box_at(
                        left + 1. + (i % 2) as f32 * 10.,
                        cy - 9. + (i / 2) as f32 * 10.,
                        9.,
                        9.,
                    ),
                    0.,
                    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8),
                );
            }
        }
        Action::Play(_) => {
            arrow(p, center, size * 0.91, col);
            let shift = if motion {
                3. * t + 3.5 * pulse * pulse
            } else {
                0.
            };
            let tip = pos2(end + 24. + shift, cy);
            let stroke = Stroke::new(1.85_f32, col);
            p.line_segment([tip - vec2(12., 0.), tip], stroke);
            p.add(Shape::line(
                vec![tip - vec2(5., 5.), tip, tip + vec2(-5., 5.)],
                stroke,
            ));
        }
        Action::Running(seconds) => {
            p.circle_filled(center, 8., pal.green.gamma_multiply(0.16));
            p.circle_filled(center, 4., pal.green);
            p.text(
                pos2(end + 11., cy),
                Align2::LEFT_CENTER,
                play_time(seconds),
                medium(size - 1.),
                pal.sub,
            );
        }
        Action::Preview => glyph(p, "Clock", center, size, col),
        Action::Working(_, fraction) => {
            let angle = if motion { clock * 5.8 } else { -1.57 };
            let points = (0..=24)
                .map(|i| center + Vec2::angled(angle + i as f32 * 0.2) * 7.)
                .collect();
            p.add(Shape::line(points, Stroke::new(2_f32, col)));
            let rail = box_at(r.left() + 19., r.bottom() - 9., r.width() - 38., 3.);
            p.rect_filled(rail, 1.5, col.gamma_multiply(0.18));
            if let Some(value) = fraction {
                p.text(
                    pos2(end + tail, cy),
                    Align2::RIGHT_CENTER,
                    format!("{}%", (100. * value) as u32),
                    medium(size - 2.),
                    col,
                );
                if value > 0. {
                    p.rect_filled(
                        box_at(rail.left(), rail.top(), rail.width() * value, 3.),
                        1.5,
                        col,
                    );
                }
            } else if motion {
                let shift = (1. - (clock * 3.2).cos()) * rail.width() * 0.36;
                p.rect_filled(
                    box_at(rail.left() + shift, rail.top(), rail.width() * 0.28, 3.),
                    1.5,
                    col,
                );
            }
        }
    }
    enabled && response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shine_and_arrow_keep_moving_without_hover_or_pauses() {
        for cycle in [0., 1., 3., 25., 1000.] {
            for i in 0..60 {
                let t = i as f64 / 60.;
                let (phase, pulse) = launch_motion((cycle + t) * SWEEP_SECONDS);
                let error = (phase - t as f32).abs();
                assert!(error.min((1. - error).abs()) < 1e-5);
                assert!((0.0..=1.0).contains(&pulse));
            }
        }
        assert_eq!(launch_motion(0.), (0., 0.));
        assert_eq!(launch_motion(SWEEP_SECONDS / 2.), (0.5, 1.));
        assert_eq!(launch_motion(SWEEP_SECONDS), (0., 0.));
    }

    #[test]
    fn progress_uses_verified_files_only() {
        let mut report = install::Progress::default();
        assert_eq!(
            Action::checking(&report),
            Action::Working("Finding game", None)
        );
        report.total = 40;
        report.done = 10;
        assert_eq!(
            Action::checking(&report),
            Action::Working("Verifying", Some(0.25))
        );
        report.done = 41;
        assert_eq!(
            Action::checking(&report),
            Action::Working("Verifying", Some(1.0))
        );
        assert_eq!(play_time(59), "00:59");
        assert_eq!(play_time(3601), "1:00:01");
    }

    #[test]
    fn compact_actions_paint_their_label_and_fit_the_button() {
        let ctx = Context::default();
        fonts(&ctx);
        for action in [
            Action::Login(true),
            Action::Play(true),
            Action::Play(false),
            Action::Working("Checking assets", None),
            Action::Working("Verifying", Some(0.75)),
            Action::Running(3650),
            Action::Preview,
        ] {
            let width = if matches!(action, Action::Login(_)) {
                262.
            } else {
                204.
            };
            let bounds = box_at(30., 50., width, 46.);
            let output = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    assert!(!launch_button(ui, bounds, action, false, 0.));
                });
            });
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                if t.galley.text() == action.label() && bounds.contains_rect(t.visual_bounding_rect()))), "{action:?}");
        }
    }
}
