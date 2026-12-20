//! Account and installation flows share a centered dialog above the active scene.
use super::*;

fn heading(p: &Painter, at: Pos2, label: &str, size: f32, color: Color32) {
    p.text(at, Align2::CENTER_CENTER, label, font(size), color);
}
fn description(p: &Painter, at: Pos2, label: &str, width: f32, size: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple(label.into(), medium(size), color, width);
    job.wrap.max_rows = 3;
    job.halign = Align::Center;
    let galley = p.layout_job(job);
    p.galley(at - vec2(0., galley.size().y * 0.5), galley, color);
}
fn primary(
    ui: &mut Ui,
    center: Pos2,
    width: f32,
    label: &str,
    microsoft: bool,
    enabled: bool,
) -> bool {
    let rect = Rect::from_center_size(center, vec2(width, 48.));
    let resp = hit(ui, rect, label);
    let t = transition(ui.ctx(), resp.id, resp.hovered() && enabled, 0.14);
    let r = rect.translate(vec2(
        0.,
        if resp.is_pointer_button_down_on() {
            2.
        } else {
            -2. * t
        },
    ));
    let p = ui.painter();
    let pal = palette(ui);
    let fill = if enabled { pal.primary } else { pal.surface };
    let ink = if enabled { pal.on_primary } else { pal.sub };
    p.rect_filled(r, 12., blend(fill, ink, t * 0.09));
    if resp.has_focus() {
        p.rect_stroke(r.expand(3.), 14., Stroke::new(1.5_f32, pal.accent));
    }
    let label_width = p.layout_no_wrap(label.into(), font(15.), ink).size().x;
    let pos = r.center() - vec2(label_width * 0.5 + 17., 0.);
    if microsoft {
        p.rect_filled(
            Rect::from_center_size(pos + vec2(10.5, 0.), Vec2::splat(26.)),
            5.,
            Color32::WHITE,
        );
        for (i, color) in [0xf25022, 0x7fba00, 0x00a4ef, 0xffb900]
            .into_iter()
            .enumerate()
        {
            let at = pos + vec2((i % 2) as f32 * 11., (i / 2) as f32 * 11. - 10.5);
            p.rect_filled(
                Rect::from_min_size(at, Vec2::splat(10.)),
                0.,
                Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8),
            );
        }
    } else {
        glyph(p, "Play", pos + vec2(11., 0.), 18., ink);
    }
    text(p, pos + vec2(34., -1.), label, 15., ink);
    resp.clicked() && enabled
}
fn link(ui: &mut Ui, at: Pos2, label: &str, width: f32) -> bool {
    let pal = palette(ui);
    let r = Rect::from_center_size(at, vec2(width, 34.));
    let b = hit(ui, r, label);
    ui.painter().rect_filled(
        r,
        9.,
        if b.hovered() || b.has_focus() {
            pal.hover
        } else {
            pal.surface
        },
    );
    heading(
        ui.painter(),
        at,
        label,
        14.,
        if b.hovered() { pal.accent } else { pal.ink },
    );
    b.clicked()
}

impl Desktop {
    pub(super) fn cancel_flow(&mut self) {
        self.session.login = None;
        self.session.setup = None;
        self.session.launch_pending = false;
        self.session.setup_error = None;
        self.session.notice = None;
        let destination = if self.page == Page::SignIn && self.login_from == Page::Accounts {
            Page::Accounts
        } else if self.session.active().is_some() {
            Page::Play
        } else {
            Page::Welcome
        };
        self.go(destination);
    }
    pub(super) fn begin_login(&mut self) {
        self.session.notice = None;
        self.session.sign_in();
        self.go(Page::SignIn);
    }
    fn sign_in_dialog(&mut self, ui: &mut Ui, center: Pos2, s: f32) {
        let pal = palette(ui);
        let p = ui.painter().clone();
        let at = |dy: f32| center + vec2(0., dy * s);
        let demo = self.login_preview.unwrap_or("");
        let login = self.session.login.as_ref();
        let failed = (login.is_none() && self.preview.is_none()) || demo.ends_with("Relogin");
        let refreshing = login.is_some_and(|job| job.refreshing) || demo.ends_with("Refresh");
        let checking = login.is_some_and(|job| job.checking_profile) || demo.ends_with("Checking");
        let code = if demo.ends_with("DeviceCode") {
            "DEMO1234"
        } else {
            login.map_or("", |job| job.code.as_str())
        };
        let browser = login.is_some_and(|job| !job.url.is_empty()) || demo.ends_with("Browser");
        let expires = login
            .and_then(|job| job.expires)
            .map(|until| until.saturating_duration_since(Instant::now()).as_secs())
            .or_else(|| demo.ends_with("DeviceCode").then_some(548));
        let icon = if failed {
            "User"
        } else if refreshing {
            "Clock"
        } else {
            "Lock"
        };
        p.circle_filled(at(-155.), 25. * s, pal.selected);
        if (failed || refreshing)
            && let Some(account) = self.session.active()
            && self.login_from != Page::Accounts
        {
            self.heads.draw(
                &p,
                &self.session.game_root,
                &account.id,
                at(-155.) - vec2(16., 16.),
            );
        } else {
            glyph(&p, icon, at(-155.), 23. * s, pal.accent);
        }
        let title = if failed && self.login_from == Page::Welcome && self.session.active().is_none()
        {
            "Sign-in interrupted"
        } else if failed {
            "Sign in again"
        } else if refreshing {
            "Refreshing your session"
        } else if checking {
            "Checking your profile"
        } else if !code.is_empty() {
            "Enter your code"
        } else if browser {
            "Continue in your browser"
        } else {
            "Connecting to Microsoft"
        };
        heading(&p, at(-101.), title, 25. * s, pal.ink);
        if failed {
            let msg = self.session.notice.as_ref().map_or(
                "Your session has expired. Sign in with Microsoft to continue.",
                |n| n.0.as_str(),
            );
            description(&p, at(-36.), msg, 390. * s, 15. * s, pal.sub);
            if primary(ui, at(58.), 330. * s, "Sign in with Microsoft", true, true) {
                self.begin_login();
            }
        } else if !code.is_empty() || browser {
            let help = if code.is_empty() {
                "Sign in on the Microsoft page. VALK will continue automatically when you finish."
            } else {
                "Use this code on the Microsoft page that opened in your browser. Keep it private."
            };
            description(&p, at(-56.), help, 408. * s, 14.5 * s, pal.sub);
            if !code.is_empty() {
                let field = Rect::from_center_size(at(14.), vec2(370., 70.) * s);
                let copy = hit(ui, field, "copy-device-code");
                let copied_id = copy
                    .id
                    .with(("copied-at", login.and_then(|job| job.expires)));
                let now = ui.input(|input| input.time);
                if copy.clicked() && self.preview.is_none() {
                    ui.ctx().copy_text(code.to_owned());
                    ui.ctx().data_mut(|d| d.insert_temp(copied_id, now));
                }
                let copied = ui
                    .ctx()
                    .data(|d| d.get_temp::<f64>(copied_id))
                    .is_some_and(|time| now - time < 1.6);
                let highlight =
                    transition(ui.ctx(), copy.id, copy.hovered() || copy.has_focus(), 0.12);
                p.rect_filled(field, 13., blend(pal.field, pal.selected, highlight * 0.6));
                p.rect_stroke(
                    field,
                    13.,
                    Stroke::new(
                        1.3_f32,
                        if copied {
                            pal.green
                        } else {
                            blend(pal.line, pal.accent, 0.6 + highlight * 0.4)
                        },
                    ),
                );
                let font = FontId::monospace(34. * s);
                let width = p
                    .layout_no_wrap(code.into(), font.clone(), pal.ink)
                    .size()
                    .x;
                let fit = ((field.width() - 94. * s) / width.max(1.)).min(1.);
                p.text(
                    field.center() - vec2(12. * s, 0.),
                    Align2::CENTER_CENTER,
                    code,
                    FontId::monospace(font.size * fit),
                    pal.ink,
                );
                glyph(
                    &p,
                    if copied { "Check" } else { "Copy" },
                    field.right_center() - vec2(30. * s, 0.),
                    20. * s,
                    if copied { pal.green } else { pal.accent },
                );
                copy.on_hover_text(if copied { "Copied" } else { "Copy code" });
                let remaining = expires
                    .map(|seconds| format!("Expires in {}:{:02}", seconds / 60, seconds % 60))
                    .unwrap_or_default();
                heading(
                    &p,
                    at(69.),
                    if copied { "Code copied" } else { &remaining },
                    13. * s,
                    if copied { pal.green } else { pal.sub },
                );
            } else {
                ui.put(
                    Rect::from_center_size(at(14.), Vec2::splat(27. * s)),
                    Spinner::new().color(pal.accent),
                );
                heading(&p, at(66.), "Waiting for Microsoft", 14. * s, pal.sub);
            }
            let r = Rect::from_center_size(at(114.), vec2(290. * s, 43. * s));
            let open = hit(ui, r, "reopen-browser");
            let hover = transition(ui.ctx(), open.id, open.hovered() || open.has_focus(), 0.13);
            p.rect_filled(r, 11., blend(pal.primary, pal.on_primary, 0.08 * hover));
            p.text(
                r.center() - vec2(10. * s, 0.),
                Align2::CENTER_CENTER,
                "Open Microsoft in browser",
                semibold(14.5 * s),
                pal.on_primary,
            );
            glyph(
                &p,
                "External",
                r.right_center() - vec2(27. * s, 0.),
                16. * s,
                pal.on_primary,
            );
            if open.clicked()
                && let Some(job) = login
                && !job.url.is_empty()
            {
                ui.ctx().open_url(OpenUrl::new_tab(&job.url));
            }
        } else {
            let status = if refreshing {
                "Checking your saved Microsoft account."
            } else if checking {
                "Microsoft sign-in is complete. Loading your Minecraft profile…"
            } else {
                "Your browser will open automatically."
            };
            description(&p, at(-44.), status, 390. * s, 15. * s, pal.sub);
            ui.put(
                Rect::from_center_size(at(28.), Vec2::splat(30. * s)),
                Spinner::new().color(pal.accent),
            );
        }
        if link(
            ui,
            at(168.),
            if failed { "Back" } else { "Cancel" },
            112. * s,
        ) {
            self.cancel_flow();
        }
    }

    pub(super) fn landing(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let pal = palette(ui);
        let s = (h / 700.).min(w / 1120.).clamp(0.86, 1.26);
        let x = w * 0.5;
        let y = h * 0.50 + (1. - self.phase).powi(3) * 18.;
        let at = |dy: f32| pos2(x, y + s * dy);
        let p = ui.painter().clone();
        if matches!(self.page, Page::SignIn | Page::Setup) {
            let dialog = Rect::from_center_size(
                at(0.),
                vec2(
                    506. * s,
                    if self.page == Page::SignIn {
                        416. * s
                    } else {
                        384. * s
                    },
                ),
            );
            let mut shadow = epaint::RectShape::filled(
                dialog.translate(vec2(0., 16.)),
                23.,
                rgba(3, 3, 14, 140),
            );
            shadow.blur_width = 52.;
            p.add(shadow);
            p.rect_filled(dialog, 22., pal.panel);
            p.rect_stroke(dialog, 22., Stroke::new(1_f32, pal.line));
            if self.page == Page::Setup {
                p.circle_filled(at(-130.), 26. * s, pal.selected);
                glyph(&p, "Cube", at(-130.), 23. * s, pal.accent);
            }
        }
        match self.page {
            Page::Welcome => self.welcome(ui, w, h),
            Page::Play => self.home(ui, w, h),
            Page::SignIn => self.sign_in_dialog(ui, at(0.), s),
            Page::Setup => {
                if let Some(error) = self.session.setup_error.as_deref() {
                    heading(&p, at(-76.), "Setup interrupted", 29. * s, pal.ink);
                    description(&p, at(-14.), error, 445. * s, 15. * s, pal.ink);
                    if primary(ui, at(65.), 300. * s, "Retry setup", false, true) {
                        if !self.session.play_after_setup {
                            self.session.prepare(false);
                        } else if let Err(e) = self.session.launch() {
                            self.session.setup_error = Some(e);
                        }
                    }
                } else {
                    heading(&p, at(-75.), "Preparing Muninn", 27. * s, pal.ink);
                    let demo = install::Progress {
                        stage: "Verifying game resources",
                        done: 495,
                        total: 722,
                    };
                    let progress = self
                        .session
                        .setup
                        .as_ref()
                        .map(|j| &j.progress)
                        .unwrap_or(&demo);
                    let rect = Rect::from_center_size(at(22.), vec2(356. * s, 8.));
                    let ratio = (progress.done as f32 / progress.total.max(1) as f32).clamp(0., 1.);
                    let count = if progress.total == 0 {
                        "1.8.9".to_owned()
                    } else {
                        format!("{:.0}%", 100. * ratio)
                    };
                    text(
                        &p,
                        pos2(rect.left(), at(-9.).y),
                        progress.stage,
                        15. * s,
                        pal.ink,
                    );
                    p.text(
                        pos2(rect.right(), at(-9.).y),
                        Align2::RIGHT_CENTER,
                        count,
                        font(14. * s),
                        pal.accent,
                    );
                    p.rect_filled(rect, 4., pal.line);
                    let mut bar = rect;
                    if progress.total == 0 {
                        bar.min.x += rect.width() * (0.39 + 0.38 * (self.clock * 2.7).sin());
                        bar.max.x = bar.min.x + rect.width() * 0.22;
                    } else {
                        bar.max.x = bar.min.x + rect.width() * ratio;
                    }
                    p.rect_filled(bar, 4., pal.purple);
                    if progress.total > 0 {
                        p.circle_filled(bar.right_center(), 5., pal.accent);
                    }
                    heading(
                        &p,
                        at(63.),
                        if self.session.play_after_setup || self.preview.is_some() {
                            "The game will open when setup is complete."
                        } else {
                            "Only missing or damaged files are downloaded."
                        },
                        13.5 * s,
                        pal.sub,
                    );
                }
                if link(
                    ui,
                    at(133.),
                    if self.session.setup_error.is_some() {
                        "Back"
                    } else {
                        "Cancel"
                    },
                    110.,
                ) {
                    self.cancel_flow();
                }
            }
            _ => {}
        }
    }
}
