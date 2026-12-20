use super::*;
use egui::*;
#[path = "account_menu.rs"]
mod account_menu;
#[path = "community.rs"]
mod community;
#[path = "art.rs"]
mod art;
#[path = "avatar.rs"]
mod avatar3d;
#[path = "browse.rs"]
mod browse;
#[path = "gpu_picker.rs"]
mod gpu_picker;
#[path = "home.rs"]
mod home;
#[path = "legal.rs"]
mod legal;
#[path = "horizon.rs"]
mod horizon;
#[path = "landscape.rs"]
mod landscape;
#[path = "rooftop.rs"]
mod rooftop;
#[path = "statistics.rs"]
mod statistics;
#[path = "theme.rs"]
mod theme;
#[path = "welcome.rs"]
mod welcome;
#[path = "window.rs"]
mod window;
#[path = "winter.rs"]
mod winter;
use art::*;
pub(super) use theme::Theme;
use theme::palette;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Welcome,
    SignIn,
    Setup,
    Play,
    Browse,
    Statistics,
    Settings,
    Accounts,
    Logs,
}
impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Welcome => "Welcome",
            Self::SignIn => "SignIn",
            Self::Setup => "Setup",
            Self::Play => "Play",
            Self::Browse => "Browse",
            Self::Statistics => "Statistics",
            Self::Accounts => "Accounts",
            Self::Settings => "Settings",
            Self::Logs => "Logs",
        }
    }
}
struct Confirm(String, String);
struct Desktop {
    snow: winter::Snow,
    browse: browse::Browser,
    review: legal::Review,
    settings_tab: browse::SettingsTab,
    gpu_picker: gpu_picker::Picker,
    settings_query: String,
    session: Session,
    greeter: Option<avatar3d::Greeter>,
    discord_icon: TextureHandle,
    preview_26: bool,
    heads: Heads,
    scene: landscape::Landscape,
    query: String,
    follow: bool,
    log_level: Option<Level>,
    page: Page,
    settings_from: Page,
    login_from: Page,
    login_preview: Option<&'static str>,
    confirm: Option<Confirm>,
    preview: Option<PathBuf>,
    frame: usize,
    settle: u8,
    phase: f32,
    clock: f32,
    stats: statistics::Chart,
    draft: LauncherConfig,
    #[cfg(windows)]
    ram: browse::RamDraft,
}

pub(super) fn run() -> eframe::Result<()> {
    let preview = if cfg!(debug_assertions) {
        std::env::var_os("VALKYRIA_LAUNCHER_PREVIEW").map(PathBuf::from)
    } else {
        None
    };
    let size = if preview.is_some() && std::env::var_os("VALK_PREVIEW_WIDE").is_some() {
        [1910., 940.]
    } else if preview.is_some() && std::env::var_os("VALKYRIA_SMALL").is_some() {
        [850., 540.]
    } else {
        [1180., 740.]
    };
    let mark = image::load_from_memory(include_bytes!("../../ui/app.png"))
        .expect("VALK launcher icon")
        .into_rgba8();
    let viewport = ViewportBuilder::default()
        .with_decorations(false)
        .with_resizable(true)
        .with_inner_size(size)
        .with_min_inner_size([840., 540.])
        .with_icon(IconData {
            width: mark.width(),
            height: mark.height(),
            rgba: mark.into_raw(),
        })
        .with_active(preview.is_none())
        .with_taskbar(preview.is_none());
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "VALK Launcher | Muninn 1.8.9",
        options,
        Box::new(move |cc| {
            let ctx = &cc.egui_ctx;
            fonts(ctx);
            ctx.style_mut(|s| {
                if preview.is_some() {
                    s.animation_time = 0.01;
                }
                s.spacing.item_spacing = vec2(10., 10.);
                s.spacing.button_padding = vec2(15., 10.);
                s.spacing.combo_height = 260.;
                // Keep a subtle scroll hint visible even before the pointer enters the list.
                s.spacing.scroll.floating_width = 3.;
                s.spacing.scroll.bar_width = 9.;
                s.spacing.scroll.dormant_handle_opacity = 0.26;
                s.spacing.scroll.active_handle_opacity = 0.47;
                s.text_styles.insert(TextStyle::Body, medium(14.));
                s.text_styles.insert(TextStyle::Button, font(14.));
            });
            let mut session = Session::new(detect_root_dir(), preview.is_some());
            if preview.is_none() && session.cfg.start_maximized {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
            }
            if let Some(dir) = &preview {
                // Preview fixtures are kept separate from the user's game history.
                session.history = history::History::new(dir, false).0;
            }
            let page = if session.active().is_some() && preview.is_none() {
                Page::Play
            } else {
                Page::Welcome
            };
            session.cfg.theme.install(ctx);
            let dir = if let Some(dir) = &preview {
                dir.join("demo")
            } else {
                session.game_root.join("valk")
            };
            Ok(Box::new(Desktop {
                snow: Default::default(),
                browse: browse::Browser::new(ctx, dir.clone()),
                gpu_picker: Default::default(),
                review: Default::default(),
                settings_tab: if preview.is_some() && std::env::var_os("VALK_PREVIEW_GPU").is_some() {
                    browse::SettingsTab::Game
                } else {
                    Default::default()
                },
                settings_query: String::new(),
                greeter: None,
                discord_icon: community::discord_icon(ctx),
                preview_26: false,
                heads: Heads::default(),
                #[cfg(windows)]
                ram: browse::RamDraft::load(&dir),
                draft: session.cfg.clone(),
                scene: landscape::Landscape::new(ctx, session.cfg.holiday_background),
                session,
                query: String::new(),
                follow: true,
                log_level: None,
                page,
                settings_from: Page::Play,
                login_from: Page::Welcome,
                login_preview: None,
                confirm: None,
                preview,
                frame: 0,
                settle: 0,
                phase: 0.,
                clock: 0.,
                stats: statistics::Chart::default(),
            }))
        }),
    )
}

fn shade_light_header(p: &Painter, w: f32, h: f32) {
    let mut mesh = Mesh::default();
    for (i, (y, a)) in [(0., 247), (65., 214), (h * 0.28, 0)].into_iter().enumerate() {
        for x in [0., w] { mesh.colored_vertex(pos2(x, y), rgba(245, 243, 255, a)); }
        if i > 0 {
            let k = (i as u32 - 1) * 2;
            mesh.add_triangle(k, k + 1, k + 2);
            mesh.add_triangle(k + 1, k + 2, k + 3);
        }
    }
    p.add(Shape::mesh(mesh));
}

fn page_width(w: f32) -> (f32, f32) {
    let width = (w - 2. * (w * 0.04).clamp(28., 80.)).min(1160.);
    ((w - width) * 0.5, width)
}

fn hit(ui: &Ui, r: Rect, id: &str) -> Response {
    ui.interact(r, ui.id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}
fn transition(ctx: &Context, id: Id, on: bool, duration: f32) -> f32 {
    if ctx.data(|d| d.get_temp::<bool>(Id::new("reduce-motion")).unwrap_or(false)) {
        on as u8 as f32
    } else {
        ctx.animate_bool_with_time(id, on, duration)
    }
}

fn action(ui: &mut Ui, label: &str, primary: bool, icon: Option<&str>) -> bool {
    let pal = palette(ui);
    let danger = matches!(label, "Remove" | "Sign out");
    let extra = if icon.is_some() { 23. } else { 0. };
    let compact = ui.ctx().screen_rect().width() < 990.;
    let font = semibold(if compact { 12.7 } else { 13.6 });
    let width = ui
        .painter()
        .layout_no_wrap(label.into(), font.clone(), pal.ink)
        .size()
        .x
        + extra
        + if compact { 24. } else { 32. };
    let (r, response) =
        ui.allocate_exact_size(vec2(width, if compact { 36. } else { 40. }), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let t = transition(ui.ctx(),response.id,response.hovered() || response.has_focus(),0.14);
    let p = ui.painter();
    let r = r.translate(vec2(
        0.,
        if response.is_pointer_button_down_on() {
            1.
        } else {
            -t
        },
    ));
    winter::button(ui, &response, r, 7.);
    let fill = if primary {
        blend(pal.primary, pal.on_primary, t * 0.09)
    } else if danger {
        blend(rgba(230, 74, 108, 22), rgba(230, 74, 108, 53), t)
    } else {
        blend(pal.surface, pal.hover, t)
    };
    let ink = if danger {
        pal.red
    } else if primary {
        pal.on_primary
    } else {
        pal.ink
    };
    if primary && t > 0.01 {
        let mut glow = epaint::RectShape::filled(r.shrink(2.), 10., pal.purple.gamma_multiply(0.25*t));
        glow.blur_width = 16.;
        p.add(glow);
    }
    p.rect_filled(r, 10., fill);
    p.rect_stroke(
        r,
        9.,
        Stroke::new(
            1_f32,
            if response.has_focus() {
                pal.accent
            } else {
                blend(if pal.light {pal.line} else { glass(if primary { 36 } else { 16 }) }, pal.accent, t * 0.42)
            },
        ),
    );
    let left = r.left() + if compact { 12. } else { 16. };
    if let Some(icon) = icon {
        glyph(
            p,
            icon,
            pos2(left + 8., r.center().y),
            16.,
            if primary { ink } else { pal.accent },
        );
    }
    p.text(
        pos2(left + extra, r.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        ink,
    );
    response.clicked()
}
fn button(ui: &mut Ui, label: &str, primary: bool) -> bool {
    action(ui, label, primary, None)
}
fn switch(ui: &mut Ui, value: &mut bool) {
    let pal = palette(ui);
    let (r, response) = ui.allocate_exact_size(vec2(42., 23.), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        *value = !*value;
    }
    let t = transition(ui.ctx(), response.id, *value, 0.16);
    let hover = transition(ui.ctx(), response.id.with("hover"), response.hovered() || response.has_focus(), 0.12);
    let p = ui.painter();
    p.rect_filled(
        r,
        12.,
        blend(
            if pal.light {
                Color32::from_rgb(161, 164, 179)
            } else {
                Color32::from_rgb(74, 74, 94)
            },
            pal.purple,
            t,
        ),
    );
    if hover>0. {
        p.rect_stroke(r.expand(2.), 14., Stroke::new(1_f32, pal.accent.gamma_multiply(hover * 0.8)));
    }
    p.circle_filled(
        r.left_center() + vec2(11.5 + 19. * t, 0.),
        8. + 0.65 * hover,
        Color32::WHITE,
    );
}
fn danger(ui: &mut Ui, label: &str) -> bool {
    button(ui, label, false)
}
fn card(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    let pal = palette(ui);
    let small = ui.ctx().screen_rect().height() < 630.;
    Frame::none()
        .inner_margin(if small { 12. } else { 18. })
        .fill(pal.panel)
        .stroke(Stroke::new(1_f32, pal.line))
        .rounding(15.)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            f(ui)
        });
}
fn label(ui: &mut Ui, s: &str) {
    let pal = palette(ui);
    ui.label(RichText::new(s).font(semibold(15.)).color(pal.ink));
}
fn hint(ui: &mut Ui, s: &str) {
    let pal = palette(ui);
    ui.label(RichText::new(s).font(medium(12.5)).color(pal.sub));
}
fn input(ui: &mut Ui, v: &mut String, ph: &str, w: f32) -> bool {
    let r = ui.add(
        TextEdit::singleline(v)
            .hint_text(ph)
            .font(medium(13.))
            .margin(vec2(12., 9.))
            .desired_width(w.max(64.) - 24.),
    );
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}
impl Desktop {
    fn signed_out_page(page: Page, has_saved: bool) -> Page {
        match page {
            Page::SignIn => Page::SignIn,
            Page::Accounts if has_saved => Page::Accounts,
            _ => Page::Welcome,
        }
    }

    fn go(&mut self, page: Page) {
        if self.page != page {
            if !matches!((self.page, page), (Page::Play, Page::Settings) | (Page::Settings, Page::Play)) {
                self.preview_26 = false;
            }
            if page == Page::SignIn {
                self.login_from = self.page;
            }
            if page == Page::Settings {
                self.settings_from = match self.page {
                    Page::Browse | Page::Statistics | Page::Logs | Page::Accounts => self.page,
                    _ => Page::Play,
                };
                self.gpu_picker = Default::default();
                #[cfg(windows)]
                self.ram.refresh();
            }
            if page == Page::Browse {
                self.browse.reload();
            }
            self.phase = 0.;
            self.follow = true;
        }
        self.page = if page == Page::Play && self.session.active().is_none() {
            Page::Welcome
        } else {
            page
        };
    }

    fn accounts(&mut self, ui: &mut Ui) {
        let pal = palette(ui);
        let s = &mut self.session;
        let mut sign_in_again = false;
        let mut accounts = s.profiles.clone();
        accounts.sort_by_key(|account| s.cfg.active_account_id.as_ref() != Some(&account.id));
        if let Some(active) = s.active() {
            let small = ui.ctx().screen_rect().height() < 630.;
            let (r, _) = ui.allocate_exact_size(
                vec2(ui.available_width(), if small { 109. } else { 152. }),
                Sense::hover(),
            );
            let p = ui.painter();
            let scene = &self.scene.city;
            let mut bg = epaint::RectShape::filled(r, 16., Color32::WHITE);
            bg.fill_texture_id = scene.id();
            bg.uv = landscape::cover(r, 16. / 9., vec2(0.5, 0.40), 1.);
            p.add(bg);
            p.rect_filled(r, 16., rgba(10, 9, 25, 100));
            let panel = Rect::from_min_max(r.min, pos2(r.left() + r.width() * 0.32, r.bottom()));
            p.rect_filled(
                panel,
                Rounding {
                    nw: 16.,
                    sw: 16.,
                    ne: 0.,
                    se: 0.,
                },
                rgba(25, 21, 50, 239),
            );
            let fade = Rect::from_min_max(
                panel.right_top(),
                pos2(r.left() + r.width() * 0.8, r.bottom()),
            );
            let mut m = Mesh::default();
            for point in [
                fade.left_top(),
                fade.right_top(),
                fade.right_bottom(),
                fade.left_bottom(),
            ] {
                m.colored_vertex(
                    point,
                    rgba(25, 21, 50, if point.x == fade.left() { 239 } else { 0 }),
                );
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(Shape::mesh(m));
            p.rect_stroke(r, 16., Stroke::new(1_f32, glass(30)));
            let x = r.left() + 24.;
            let y = r.center().y;
            let head = Rect::from_center_size(pos2(x + 30., y), Vec2::splat(60.));
            p.rect_filled(head, 15., glass(21));
            self.heads.draw(
                p,
                &s.game_root,
                &active.id,
                head.center() - vec2(16., 16.),
            );
            let active_label = if active.expired {
                "Session expired"
            } else {
                "Active account"
            };
            p.circle_filled(
                pos2(x + 83., y - 15.),
                3.8,
                if active.expired { pal.red } else { pal.green },
            );
            text(p, pos2(x + 95., y - 15.), active_label, 13., SUB);
            text(p, pos2(x + 79., y + 12.), &active.name, 24., INK);
        }
        ui.add_space(6.);
        label(ui, "Saved accounts");
        let mut back = false;
        if s.profiles.is_empty() {
            hint(ui, "Add an account to start playing.");
        }
        for profile in accounts {
            let active = s.cfg.active_account_id.as_ref() == Some(&profile.id);
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(38., 42.), Sense::hover());
                    self.heads.draw(
                        ui.painter(),
                        &s.game_root,
                        &profile.id,
                        r.min + vec2(0., 5.),
                    );
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.horizontal(|ui| {
                            label(ui, &profile.name);
                            if active {
                                let (status, ink) = if profile.expired { ("Selected", pal.sub) } else { ("Active", pal.green) };
                                ui.label(RichText::new(status).font(medium(12.)).color(ink));
                            }
                        });
                        hint(
                            ui,
                            if profile.expired {
                                "Session expired"
                            } else {
                                "Microsoft"
                            },
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled_ui(s.login.is_none(), |ui| {
                            if danger(ui, if active { "Sign out" } else { "Remove" }) {
                                self.confirm =
                                    Some(Confirm(profile.id.clone(), profile.name.clone()));
                            }
                            if profile.expired {
                                if button(ui, "Sign in again", true) { sign_in_again = true; }
                            } else if button(ui, "Refresh", false) && let Err(e) = s.refresh(&profile.id) {
                                s.error(e);
                            }
                            if !active && !profile.expired && button(ui, "Use account", true) {
                                match s.select(profile.id.clone()) {
                                    Ok(_) => back = true,
                                    Err(e) => s.error(e),
                                }
                            }
                        });
                    });
                });
            });
        }
        if sign_in_again {
            self.begin_login();
        } else if back {
            self.go(Page::Play);
        }
    }

    fn logs(&mut self, ui: &mut Ui) {
        let pal = palette(ui);
        let s = &self.session;
        let small = ui.available_width() < 920.;
        ui.horizontal(|ui| {
            ui.set_height(40.);
            let running = s.game.is_some();
            let color = if running { pal.green } else { pal.sub };
            let (r, _) = ui.allocate_exact_size(Vec2::splat(14.), Sense::hover());
            ui.painter().circle_filled(r.center(), 4., color);
            ui.label(
                RichText::new(if let Some(g) = &s.game {
                    format!("Live  /  PID {}", g.child.id())
                } else if let Some(code) = s.last_exit {
                    format!("Exited  /  {code}")
                } else {
                    "Waiting for launch".to_owned()
                })
                .color(color)
                .font(font(14.)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                switch(ui, &mut self.follow);
                hint(ui, "Auto-scroll");
                ui.add_space(10.);
                input(
                    ui,
                    &mut self.query,
                    "Search logs",
                    if small { 168. } else { 238. },
                );
                ui.add_space(4.);
                ui.spacing_mut().item_spacing.x = 3.;
                for (level, name) in [
                    (Some(Level::Error), "Errors"),
                    (Some(Level::Warn), "Warnings"),
                    (None, "All"),
                ] {
                    let selected = self.log_level == level;
                    let width = ui
                        .painter()
                        .layout_no_wrap(name.into(), medium(12.5), pal.ink)
                        .size()
                        .x
                        + 20.;
                    let (r, b) = ui.allocate_exact_size(vec2(width, 32.), Sense::click());
                    let b = b.on_hover_cursor(CursorIcon::PointingHand);
                    if selected || b.hovered() {
                        ui.painter().rect_filled(
                            r,
                            8.,
                            if selected { pal.selected } else { glass(18) },
                        );
                    }
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        name,
                        medium(12.5),
                        if selected { pal.ink } else { pal.sub },
                    );
                    if b.clicked() {
                        self.log_level = level;
                    }
                }
            });
        });
        let needle = self.query.trim().to_lowercase();
        let rows = s
            .logs
            .iter()
            .filter(|e| {
                self.log_level.is_none_or(|v| e.level == v)
                    && (needle.is_empty() || e.msg.to_lowercase().contains(&needle))
            })
            .collect::<Vec<_>>();
        let count = rows.len();
        let height = (ui.available_height() - 92.).max(95.);
        Frame::none()
            .fill(pal.field)
            .stroke(Stroke::new(1_f32, pal.line))
            .rounding(14.)
            .inner_margin(14.)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_height(height);
                ui.spacing_mut().item_spacing.y = 2.;
                if rows.is_empty() {
                    ui.painter().text(
                        ui.max_rect().center(),
                        Align2::CENTER_CENTER,
                        "No log entries match these filters",
                        medium(15.),
                        pal.sub,
                    );
                    return;
                }
                const ROW_HEIGHT: f32 = 23.;
                let mut scroll = ScrollArea::both()
                    .auto_shrink([false, false])
                    .id_salt("output");
                if self.follow {
                    scroll = scroll.vertical_scroll_offset(
                        ((ROW_HEIGHT + ui.spacing().item_spacing.y) * count as f32
                            - ui.spacing().item_spacing.y
                            - height)
                            .max(0.),
                    );
                }
                let result = scroll.show_rows(ui, ROW_HEIGHT, count, |ui, range| {
                    for index in range {
                        let e = rows[index];
                        let color = match e.level {
                            Level::Error => pal.red,
                            Level::Warn => {
                                if pal.light {
                                    Color32::from_rgb(149, 79, 6)
                                } else {
                                    Color32::from_rgb(255, 195, 112)
                                }
                            }
                            Level::Info => pal.ink,
                        };
                        let secs = e.elapsed.as_secs();
                        let t =
                            format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60);
                        ui.horizontal(|ui| {
                            ui.set_height(ROW_HEIGHT);
                            ui.add(
                                Label::new(RichText::new(t).monospace().size(13.).color(pal.sub))
                                    .extend(),
                            );
                            let tag = match e.level {
                                Level::Error => "ERROR",
                                Level::Warn => "WARN",
                                Level::Info => "INFO",
                            };
                            let (badge, _) = ui.allocate_exact_size(vec2(53., 19.), Sense::hover());
                            let tint = if e.level == Level::Info {
                                pal.accent
                            } else {
                                color
                            };
                            ui.painter()
                                .rect_filled(badge, 5., tint.gamma_multiply(0.12));
                            ui.painter().text(
                                badge.center(),
                                Align2::CENTER_CENTER,
                                tag,
                                semibold(10.5),
                                tint,
                            );
                            ui.add(
                                Label::new(
                                    RichText::new(&e.msg).monospace().size(13.5).color(color),
                                )
                                .extend()
                                .selectable(true),
                            );
                        });
                    }
                });
                if result
                    .inner_rect
                    .contains(ui.ctx().pointer_hover_pos().unwrap_or(Pos2::ZERO))
                    && ui.input(|i| i.raw_scroll_delta.y > 0.)
                {
                    self.follow = false;
                }
            });
        ui.horizontal(|ui| {
            hint(
                ui,
                &format!(
                    "{} / {} lines    ·    Time since launcher started",
                    count,
                    s.logs.len()
                ),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled_ui(!rows.is_empty(), |ui| {
                        action(ui, "Copy output", false, Some("Copy"))
                    })
                    .inner
                {
                    ui.ctx().copy_text(
                        rows.iter()
                            .map(|e| e.msg.as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                }
            });
        });
    }
    fn page(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let pal = palette(ui);
        if self.page == Page::Browse {
            self.browse_page(ui, w, h);
            return;
        }
        if self.page == Page::Settings {
            self.settings_page(ui, w, h);
            return;
        }
        let (left, width) = if self.page == Page::Statistics {
            let width = (w - 2. * (w * 0.06).clamp(28., 104.)).min(1460.);
            ((w - width) * 0.5, width)
        } else {
            page_width(w)
        };
        let top = (if h < 646. { 82. } else { 94. }) + 9. * (1. - self.phase).powi(3);
        let mut child = ui.new_child(UiBuilder::new().id_salt(self.page.name()).max_rect(box_at(
            left,
            top,
            width,
            h - top - 20.,
        )));
        child.horizontal(|ui| {
            let title = match self.page {
                Page::Logs => "Game logs",
                Page::Accounts => "Microsoft accounts",
                Page::Statistics => "Play statistics",
                _ => self.page.name(),
            };
            ui.label(
                RichText::new(title)
                    .font(semibold(if h < 646. { 23. } else { 26. }))
                    .color(pal.ink),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.page == Page::Statistics {
                    let running = self.session.game.is_some();
                    let col = if running { pal.green } else { pal.sub };
                    ui.label(RichText::new(if running {
                        "All accounts  ·  Tracking now"
                    } else {
                        "All accounts"
                    }).color(col).font(medium(14.)));
                    if running {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(10.), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4., col);
                    }
                }
                if self.page == Page::Accounts
                    && self.session.active().is_none()
                    && self.session.login.is_none()
                    && button(ui, "Back", false)
                {
                    self.go(Page::Welcome);
                    return;
                }
                if self.page == Page::Accounts
                    && self.session.login.is_none()
                    && action(ui, "Add account", true, Some("Plus"))
                {
                    self.begin_login();
                }
                if self.page == Page::Logs {
                    if action(ui, "Open log folder", false, Some("Folder")) {
                        open_folder_in_explorer(&self.session.root.join(".local"));
                    }
                }
            });
        });
        child.add_space(if h < 646. { 3. } else { 10. });
        if self.page == Page::Statistics {
            self.stats.show(&mut child, &self.session.history, self.phase,
                self.session.cfg.animate_background && self.preview.is_none());
            return;
        }
        if self.page == Page::Logs {
            self.logs(&mut child);
            return;
        }
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.set_width(ui.available_width() - 2.);
                match self.page {
                    Page::Browse
                    | Page::Play
                    | Page::Logs
                    | Page::Welcome
                    | Page::SignIn
                    | Page::Setup => (),
                    Page::Accounts => self.accounts(ui),
                    Page::Settings | Page::Statistics => (),
                }
            });
    }
}

impl eframe::App for Desktop {
    fn raw_input_hook(&mut self, _: &Context, input: &mut RawInput) {
        if self.preview.is_some() {
            input
                .events
                .retain(|e| matches!(e, Event::Screenshot { .. }));
        }
    }
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if self.preview.is_none() && legal::Review::required(&self.session.cfg) {
            if self.review.draw(ctx, &mut self.session) {
                self.draft = self.session.cfg.clone();
                ctx.request_repaint();
            }
            return;
        }
        let was_signing_in = self.session.login.is_some();
        let was_refreshing = self.session.login.as_ref().is_some_and(|job| job.refreshing);
        if was_signing_in && self.page != Page::SignIn && self.preview.is_none() {
            self.go(Page::SignIn);
        }
        let was_preparing = self.session.setup.is_some();
        let was_playing = self.session.game.is_some();
        self.session.poll(ctx);
        if self.preview.is_none() && self.session.game.is_some() && self.session.cfg.share_online {
            if self.session.online.is_none() {
                self.session.online = counters::Online::start();
            }
        } else {
            self.session.online = None;
        }
        if self.review.open {
            self.review.draw(ctx, &mut self.session);
            ctx.request_repaint_after(Duration::from_millis(250));
            return;
        }
        if self.preview.is_none() && self.session.cfg.discord_rpc && self.session.game.is_none() {
            self.session.presence.get_or_insert_with(valkyria_launcher::presence::Presence::launcher);
        } else {
            self.session.presence = None;
        }
        #[cfg(windows)]
        if was_playing && self.session.game.is_none() {
            self.ram.refresh();
        }
        let dt = ctx.input(|i| i.stable_dt.min(0.05));
        if self.preview.is_none() {
            if was_signing_in && self.session.login.is_none() {
                if self
                    .session
                    .notice
                    .as_ref()
                    .is_some_and(|(_, error, _)| *error)
                {
                    self.go(Page::SignIn);
                } else if self.login_from == Page::Accounts && was_refreshing {
                    self.go(Page::Accounts);
                } else if self.session.active().is_some() {
                    self.go(Page::Play);
                }
            }
            if (self.session.setup.is_some() && !self.session.play_after_setup)
                || (was_preparing && self.session.setup_error.is_some())
            {
                self.go(Page::Setup);
            }
            if was_preparing && self.session.setup.is_none() && self.session.setup_error.is_none() {
                self.go(Page::Play);
            }
            if !was_playing && self.session.game.is_some() && self.session.cfg.open_logs_on_launch {
                self.go(Page::Logs);
            }
            if self.session.active().is_none() {
                let allowed = Self::signed_out_page(self.page, !self.session.profiles.is_empty());
                if allowed != self.page {
                    self.go(allowed);
                }
            }
        }
        let preview = self.preview.clone();
        let pages = [
            (Page::Welcome, "Welcome", 0.92),
            (Page::Welcome, "BlackWelcome", 1.3),
            (Page::Welcome, "LightWelcome", 1.3),
            (Page::SignIn, "SignIn", 0.),
            (Page::Play, "Play", 1.20),
            (Page::Setup, "Setup", 0.),
            (Page::Accounts, "Accounts", 0.),
            (Page::Settings, "Settings", 0.),
            (Page::Logs, "Logs", 0.),
            (Page::Statistics, "Statistics", 0.),
            (Page::Play, "Seated", 4.835),
            (Page::Play, "Idle", 6.),
            (Page::Browse, "Browse", 0.),
            (Page::Browse, "BlackBrowse", 0.),
            (Page::Settings, "BlackSettings", 0.),
            (Page::Play, "BlackHome", 1.3),
            (Page::Browse, "LightBrowse", 0.),
            (Page::Play, "LightHome", 1.3),
            (Page::Settings, "LightSettings", 0.),
            (Page::Statistics, "LightStats", 0.),
            (Page::Logs, "LightLogs", 0.),
            (Page::Accounts, "LightAccounts", 0.),
            (Page::Browse, "LightRemoved", 0.),
            (Page::SignIn, "LightSignIn", 0.),
            (Page::Setup, "LightSetup", 0.),
            (Page::Play, "WinterHome", 1.2),
            (Page::Settings, "WinterSettings", 0.),
            (Page::Browse, "WinterBrowse", 0.),
            (Page::Play, "BlackHolidayDry", 1.2),
            (Page::Play, "LightHoliday", 1.2),
            (Page::Play, "BlackRooftopSnow", 1.2),
            (Page::Play, "RooftopDry", 1.2),
            (Page::Play, "MatchLakeNight", 5.),
            (Page::Play, "NightHome", 5.),
            (Page::Play, "RooftopNight", 5.),
            (Page::Settings, "NightSettings", 0.),
            (Page::Play, "MatchCastle", 5.),
            (Page::Play, "MatchLake", 5.),
            (Page::Play, "MatchSakura", 5.),
            (Page::Play, "MatchHarbor", 5.),
            (Page::Play, "MatchDunes", 5.),
            (Page::Play, "MatchFarm", 5.),
            (Page::Play, "MatchHeartwood", 5.),
        ];
        // Capture both palettes without touching any live profile or game preferences.
        let site = preview.is_some() && std::env::var_os("VALK_SITE_CATALOG").is_some();
        let site_pages = [
            (Page::Welcome, "Welcome", 1.2),
            (Page::Play, "Play", 5.),
            (Page::Play, "LightPlay", 5.),
            (Page::Browse, "Browse", 0.),
            (Page::Browse, "LightBrowse", 0.),
            (Page::Settings, "Settings", 0.),
            (Page::Settings, "LightSettings", 0.),
            (Page::Statistics, "Statistics", 0.),
            (Page::Statistics, "LightStats", 0.),
        ];
        let review = [
            (Page::Welcome, "Welcome", 1.2),
            (Page::Play, "BlackNightHome", 5.),
            (Page::Statistics, "BlackStatistics", 0.),
            (Page::Statistics, "BlackWeek", 0.),
            (Page::Statistics, "BlackMonth", 0.),
            (Page::Statistics, "BlackQuarter", 0.),
            (Page::Settings, "BlackGameSettings", 0.),
            (Page::Settings, "LightGameSettings", 0.),
            (Page::Play, "Play", 1.2),
            (Page::Statistics, "Statistics", 0.),
            (Page::Play, "LightHome", 5.),
            (Page::Statistics, "LightStats", 0.),
        ];
        let minimal = [
            (Page::Welcome, "Welcome", 1.2),
            (Page::Play, "BlackNightHome", 5.),
            (Page::Play, "Play", 1.2),
            (Page::Play, "BlackHome", 1.2),
            (Page::Play, "LightHome", 1.2),
            (Page::Browse, "Browse", 0.),
            (Page::Statistics, "Statistics", 0.),
            (Page::Settings, "Settings", 0.),
            (Page::Settings, "BlackGameSettings", 0.),
            (Page::Logs, "Logs", 0.),
            (Page::Accounts, "Accounts", 0.),
            (Page::Play, "MatchSakura", 1.2),
            (Page::Play, "Seated", 4.835),
            (Page::Play, "Launching", 1.2),
            (Page::Play, "ComingSoon", 1.2),
            (Page::Play, "AccountMenu", 1.2),
            (Page::Welcome, "BlackWelcome", 1.2),
            (Page::Welcome, "LightWelcome", 1.2),
            (Page::SignIn, "BlackDeviceCode", 1.2),
            (Page::SignIn, "BlackBrowser", 1.2),
            (Page::SignIn, "BlackRefresh", 1.2),
            (Page::SignIn, "BlackChecking", 1.2),
            (Page::SignIn, "BlackRelogin", 1.2),
            (Page::SignIn, "LightDeviceCode", 1.2),
            (Page::Accounts, "BlackExpired", 1.2),
            (Page::Play, "BlackHomeReturn", 1.2),
            (Page::Settings, "WorldSettings", 1.2),
            (Page::Settings, "BlackSettings", 1.2),
            (Page::Settings, "BlackStorage", 1.2),
            (Page::Settings, "LightSettings", 1.2),
            (Page::Play, "WorldNight", 1.2),
            (Page::Settings, "BlackAppearance", 1.2),
            (Page::Settings, "LightAppearance", 1.2),
        ];
        let legal_demo = preview.is_some() && std::env::var_os("VALK_PREVIEW_LEGAL").is_some();
        let docs = [(Page::Welcome, "Terms", 0.), (Page::Welcome, "PrivacyRu", 0.)];
        let pages = if legal_demo {
            &docs[..]
        } else if preview.is_some() && std::env::var_os("VALK_PREVIEW_MINIMAL").is_some() {
            &minimal[..]
        } else if preview.is_some() && std::env::var_os("VALK_PREVIEW_HOME_STATS").is_some() {
            &review[..]
        } else if site { &site_pages[..] } else { &pages[..] };
        let version_clip = preview.is_some() && std::env::var_os("VALK_VERSIONS_CLIP").is_some();
        let settings_clip = preview.is_some() && std::env::var_os("VALK_SETTINGS_CLIP").is_some();
        let tour = preview.is_some() && std::env::var_os("VALK_SIGN_IN_TOUR").is_some();
        let snow_clip = version_clip || settings_clip || (preview.is_some() && std::env::var_os("VALK_WINTER_CLIP").is_some());
        let welcome_clip = preview.is_some() && std::env::var_os("VALK_WELCOME_CLIP").is_some();
        let recording = tour || welcome_clip
            || snow_clip
            || (preview.is_some() && std::env::var_os("VALK_GREETING_CLIP").is_some());
        let limit = if tour { 420 } else if snow_clip {
            300
        } else if recording {
            180
        } else {
            pages.len()
        };
        if let Some(dir) = &preview {
            if welcome_clip {
                self.session.cfg.theme = Theme::Violet;
            }
            if (recording && !welcome_clip && !tour && self.frame == 0) || (tour && self.frame == 195) {
                self.session.cfg.show_character = !snow_clip && !tour;
                if snow_clip {
                    self.session.cfg.snowfall = true;
                    self.session.cfg.holiday_background = true;
                    self.session.cfg.night_background = version_clip;
                }
                self.page = Page::Play;
                self.session.profiles = vec![Profile {
                    id: "preview".into(),
                    name: "Player".into(),
                    expired: false,
                }];
                self.session.cfg.active_account_id = Some("preview".into());
                self.session.ready = true;
            }
            if self.frame >= limit {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            if let Some(image) = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            }) {
                let bytes: Vec<_> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
                let file = if recording {
                    dir.join(format!("frame-{:03}.png", self.frame))
                } else {
                    dir.join(format!("{}.png", pages[self.frame].1))
                };
                let _ = image::save_buffer(
                    file,
                    &bytes,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                );
                self.frame += 1;
                if self.frame >= limit {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }
                if !recording {
                    self.page = pages[self.frame].0;
                    let name = pages[self.frame].1;
                    self.login_preview = (self.page == Page::SignIn).then_some(name);
                    if let Some(profile) = self.session.profiles.first_mut() {
                        profile.expired = name.ends_with("Expired");
                    }
                    self.session.cfg.show_character = matches!(name, "Seated" | "Idle");
                    self.session.cfg.minimal_background = !name.starts_with("Match") && !name.starts_with("World") && !self.session.cfg.show_character;
                    self.session.launch_pending = name == "Launching";
                    self.preview_26 = name == "ComingSoon";
                    if name == "AccountMenu" {
                        ctx.memory_mut(|m| m.open_popup(Id::new("account-menu")));
                    } else {
                        ctx.memory_mut(|m| m.close_popup());
                    }
                    if self.page == Page::Settings {
                        self.settings_from = Page::Statistics;
                        self.settings_tab = if name.ends_with("GameSettings") {browse::SettingsTab::Game}
                            else if name.ends_with("Storage") {browse::SettingsTab::Storage}
                            else if name.ends_with("Appearance") {browse::SettingsTab::Appearance}
                            else {browse::SettingsTab::General};
                    }
                    if self.page == Page::Statistics {
                        self.stats.preview_range(match name {
                            "BlackWeek" => 7, "BlackMonth" => 30, "BlackQuarter" => 90, _ => 14,
                        });
                    }
                    self.session.cfg.theme = if name.starts_with("Black") {
                        Theme::Black
                    } else if name.starts_with("Light") {
                        Theme::Light
                    } else {
                        Theme::Violet
                    };
                    self.session.cfg.snowfall =
                        !site && !name.ends_with("Dry") && !name.starts_with("Match");
                    self.session.cfg.holiday_background = !name.contains("Rooftop");
                    self.session.cfg.night_background = name.contains("Night");
                    if name == "WinterBrowse" {
                        self.browse.filter_all();
                    }
                    if name == "LightRemoved" {
                        self.browse.preview_removed();
                    }
                }
                if self.page == Page::Play {
                    self.session.profiles = vec![Profile {
                        id: "preview".into(),
                        name: "Player".into(),
                        expired: false,
                    }];
                    self.session.cfg.active_account_id = Some("preview".into());
                    self.session.ready = true;
                }
                self.settle = 0;
            }
            // The preview should show the device name, not a transient spinner.
            if self.page == Page::Settings && !recording && self.session.started.elapsed() < Duration::from_secs(8)
                && matches!(self.gpu_picker, gpu_picker::Picker::Loading(_))
            {
                self.settle = 0;
            }
            self.settle += 1;
            if self.settle == if recording && self.frame > 0 { 2 } else { 8 } {
                ctx.send_viewport_cmd(ViewportCommand::Screenshot);
            }
            ctx.request_repaint();
        }
        self.session.cfg.theme.install(ctx);
        ctx.data_mut(|d| d.insert_temp(Id::new("reduce-motion"), !self.session.cfg.animate_background || (preview.is_some() && !recording)));
        if legal_demo {
            self.review.preview(self.frame);
            self.review.draw(ctx, &mut self.session);
            return;
        }
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        if esc && !ctx.memory(|m| m.any_popup_open()) {
            if self.confirm.is_some() {
                self.confirm = None;
            } else if self.page == Page::Browse && self.browse.escape() {
                ctx.request_repaint();
            } else if self.page == Page::Settings && !self.settings_query.is_empty() {
                self.settings_query.clear();
            } else if self.page == Page::Settings {
                self.go(self.settings_from);
            } else if self.page == Page::Logs && !self.query.is_empty() {
                self.query.clear();
            } else if self.session.login.is_some()
                || self.session.setup.is_some()
                || self.page == Page::SignIn
                || self.page == Page::Setup
            {
                self.cancel_flow();
            } else {
                self.go(if self.session.active().is_some() {
                    Page::Play
                } else {
                    Page::Welcome
                });
            }
        }
        // A deterministic, offline tour. No sign-in requests or real profiles.
        if tour {
            match self.frame {
                72 => { self.page = Page::SignIn; self.login_preview = Some("DeviceCode"); }
                156 => self.login_preview = Some("Checking"),
                195 => self.login_preview = None,
                241 => ctx.memory_mut(|m| m.open_popup(Id::new("account-menu"))),
                294 => ctx.memory_mut(|m| m.close_popup()),
                308 => self.go(Page::Settings),
                382 => self.settings_tab = browse::SettingsTab::Appearance,
                _ => {}
            }
        }
        if settings_clip {
            if self.frame == 100 { self.go(Page::Settings); }
            if self.frame == 210 { self.go(Page::Play); }
        }
        let scenic = matches!(
            self.page,
            Page::Play | Page::Welcome | Page::SignIn | Page::Setup
        );
        let animate = self.session.cfg.animate_background
            && self.session.game.is_none()
            && ctx.input(|i| i.focused);
        if preview.is_some() {
            self.phase = if tour {
                let start = [0,72,195,308].into_iter().rev().find(|&at| at <= self.frame).unwrap_or(0);
                let seconds = if start == 0 {0.72} else {0.32};
                ((self.frame - start) as f32 / (30. * seconds)).min(1.)
            } else if settings_clip && self.frame >= 100 {
                let start = if self.frame >= 210 { 210 } else { 100 };
                ((self.frame - start) as f32 / (30. * 0.32)).min(1.)
            } else { 1. };
            self.clock = if recording {
                self.frame as f32 / 30.
            } else {
                pages[self.frame].2
            };
        } else {
            self.phase = if self.session.cfg.animate_background {
                let duration = if self.page == Page::Welcome {0.72} else {0.32};
                (self.phase + dt / duration).min(1.)
            } else {
                1.
            };
            if animate && scenic {
                self.clock += dt;
            }
        }
        let preview_scene = preview.as_ref().map(|_| {
            if site {
                "Sakura"
            } else if recording {
                ""
            } else {
                pages[self.frame]
                    .1
                    .strip_prefix("Match")
                    .unwrap_or("")
                    .trim_end_matches("Night")
            }
        });
        self.scene.select(
            ctx,
            &self.session.game_root,
            &self.session.cfg,
            preview_scene,
        );
        if version_clip || settings_clip {
            self.preview_26 = version_clip && (100..210).contains(&self.frame);
            if self.frame == 32 {
                ctx.memory_mut(|m| m.open_popup(Id::new("account-menu")));
            } else if self.frame == 85 {
                ctx.memory_mut(|m| m.close_popup());
            }
        }
        // Keep data, forms and text unobstructed. Only the scenic landing pages collect snow.
        let snowfall = self.session.cfg.snowfall && !self.preview_26 && matches!(self.page, Page::Play | Page::Welcome);
        winter::begin(ctx, snowfall);
        let snow_dt = if snow_clip || welcome_clip || tour {
            if self.settle == 1 { 1. / 30. } else { 0. }
        } else if animate && preview.is_none() && self.confirm.is_none() {
            dt
        } else {
            0.
        };
        let dim = if preview.is_some() || !self.session.cfg.animate_background {
            (!scenic) as u8 as f32
        } else {
            ctx.animate_bool_with_time("dim_scene".into(), !scenic, 0.2)
        };
        CentralPanel::default()
            .frame(Frame::none())
            .show(ctx, |ui| {
                let pal = palette(ui);
                let r = ui.max_rect();
                let (w, h) = (r.width(), r.height());
                let centered = !self.session.cfg.show_character && self.page == Page::Welcome;
                let minimal = self.session.cfg.minimal_background && scenic;
                if scenic {
                    let mix = if version_clip {
                        // Match the live quarter-second transition at a fixed 30 fps.
                        let fade = |start: f32| ((self.frame as f32 - start) / 7.5).clamp(0., 1.);
                        fade(100.) - fade(210.)
                    } else if self.page == Page::Play && self.session.cfg.animate_background && preview.is_none() {
                        ctx.animate_bool_with_time(Id::new("edition-fade"), self.preview_26, 0.25)
                    } else { self.preview_26 as u8 as f32 };
                    self.scene.draw(
                        ui.painter(),
                        r,
                        dim,
                        centered,
                        minimal,
                        mix,
                        self.clock,
                        if animate && scenic && preview.is_none() {
                            dt
                        } else {
                            0.
                        },
                    );
                }
                if self.page == Page::Settings {
                    self.scene.settings_backdrop(ui.painter(), r, pal, self.session.cfg.minimal_background,
                        self.preview_26, self.phase, self.clock);
                } else if !scenic {
                    ui.painter().rect_filled(r, 0., pal.bg);
                    if theme::current(ctx) == Theme::Violet {
                        rooftop::glow(
                            ui.painter(),
                            pos2(w * 0.62, 0.),
                            vec2(w * 0.8, h * 0.55),
                            [13, 10, 26],
                        );
                    }
                } else if !centered && !minimal && pal.light {
                    let mut mesh = Mesh::default();
                    for i in 0..=48 {
                        let x = i as f32 / 48.;
                        let ends = if self.scene.name == "Frost" {
                            [(0., 0.53), (h, 0.495)]
                        } else {
                            [(0., 0.82), (h, 0.64)]
                        };
                        for (y, end) in ends {
                            let t = ((x - 0.18) / (end - 0.18)).clamp(0., 1.);
                            let opacity = (0.96 - 0.91 * t * t * (3. - 2. * t)) * 255.;
                            mesh.colored_vertex(pos2(w * x, y), rgba(245, 243, 255, opacity as u8));
                        }
                        if i > 0 {
                            let k = (i - 1) * 2;
                            mesh.add_triangle(k, k + 1, k + 2);
                            mesh.add_triangle(k + 1, k + 2, k + 3);
                        }
                    }
                    ui.painter().add(Shape::mesh(mesh));
                    shade_light_header(ui.painter(), w, h);
                } else if !centered && !minimal && theme::current(ctx) == Theme::Black {
                    shade(
                        ui.painter(),
                        r,
                        true,
                        if self.scene.name == "Frost" { 82 } else { 154 },
                        0,
                    );
                }
                if matches!(self.page, Page::Setup | Page::SignIn) {
                    let tint = if pal.light {rgba(237,236,255,124)} else {rgba(6,7,18,137)};
                    ui.painter().rect_filled(r,0.,tint);
                }
                if self.confirm.is_some() {
                    ui.disable();
                }
                self.header(ui, w);
                ui.set_opacity((self.phase * 2.).min(1.));
                if scenic {
                    self.landing(ui, w, h);
                } else {
                    self.page(ui, w, h);
                }
                self.account_dismiss_layer(ui);
                if snowfall {
                    let still = !self.session.cfg.animate_background
                        || (preview.is_some() && !snow_clip && !welcome_clip && !tour);
                    self.snow.paint(
                        ui,
                        snow_dt,
                        still,
                        matches!(self.page, Page::Play | Page::Welcome),
                        centered,
                    );
                }
                ui.set_opacity(1.);
                if self.confirm.is_none() {
                    window::resize(ctx, r);
                }
                if self.confirm.is_some() {
                    ui.painter()
                        .rect_filled(r, 0., Color32::from_black_alpha(155));
                }
                if let Some((s, error, at)) = &self.session.notice
                    && at.elapsed() < Duration::from_secs(5)
                    && self.confirm.is_none()
                    && !matches!(self.page, Page::SignIn | Page::Setup)
                    && (*error || s != "Signed in")
                {
                    let font = font(14.);
                    let col = if *error { pal.red } else { pal.green };
                    let galley = ui
                        .painter()
                        .layout(s.clone(), font, col, (w - 130.).min(520.));
                    let size = galley.size() + vec2(34., 22.);
                    let r = Rect::from_center_size(pos2(w * 0.5, if matches!(self.page, Page::Play | Page::Welcome) { 76. + size.y * 0.5 } else { h - 84. - size.y * 0.5 }), size);
                    ui.painter().rect_filled(r, 12., pal.panel);
                    ui.painter()
                        .rect_stroke(r, 12., Stroke::new(1_f32, col.gamma_multiply(0.6)));
                    ui.painter().galley(r.min + vec2(17., 11.), galley, col);
                }
            });
        if let Some(confirm) = &self.confirm {
            let active = self.session.active().is_some_and(|p| p.id == confirm.0);
            let title = if active {
                format!("Sign out of {}?", confirm.1)
            } else {
                format!("Remove account {}?", confirm.1)
            };
            let mut answer = None;
            Window::new("Remove")
                .title_bar(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.set_width(352.);
                    ui.add_space(8.);
                    label(ui, &title);
                    hint(ui, "This removes the saved sign-in from this device. You can sign in again with Microsoft.");
                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        if button(ui, "Cancel", false) {
                            answer = Some(false);
                        }
                        if danger(ui, if active {"Sign out"} else {"Remove"}) {
                            answer = Some(true);
                        }
                    });
                });
            if let Some(yes) = answer {
                let target = self.confirm.take().unwrap();
                if yes {
                    let s = &mut self.session;
                    let result = s.remove(&target.0);
                    if let Err(e) = result {
                        s.error(e);
                    }
                    if s.active().is_none() && (active || s.profiles.is_empty()) {
                        self.go(Page::Welcome);
                    }
                }
            }
        }
        if self.phase < 1. {
            ctx.request_repaint();
        }
        let ms = if animate && scenic {
            16
        } else if animate && snowfall && self.confirm.is_none() {
            32
        } else if self.page == Page::Logs && self.session.game.is_some() {
            80
        } else {
            260
        };
        ctx.request_repaint_after(Duration::from_millis(ms));
    }
}

#[cfg(test)]
mod entry_tests {
    use super::*;
    #[test]
    fn only_login_and_the_saved_account_picker_are_available_before_authentication() {
        for page in [
            Page::Play,
            Page::Statistics,
            Page::Browse,
            Page::Settings,
            Page::Logs,
            Page::Setup,
            Page::Accounts,
        ] {
            assert_eq!(Desktop::signed_out_page(page, false), Page::Welcome);
        }
        assert_eq!(
            Desktop::signed_out_page(Page::Accounts, true),
            Page::Accounts
        );
        assert_eq!(Desktop::signed_out_page(Page::SignIn, false), Page::SignIn);
    }
}
