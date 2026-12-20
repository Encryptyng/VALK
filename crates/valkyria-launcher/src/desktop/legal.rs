//! Offline, revisioned agreements. Nothing here contacts a remote service.
use super::*;

pub(super) const REVISION: &str = "2026-12-20.5";
const DOCUMENTS: [[&str; 2]; 3] = [
    [
        include_str!("../../legal/terms.en.txt"),
        include_str!("../../legal/terms.ru.txt"),
    ],
    [
        include_str!("../../legal/eula.en.txt"),
        include_str!("../../legal/eula.ru.txt"),
    ],
    [
        include_str!("../../legal/privacy.en.txt"),
        include_str!("../../legal/privacy.ru.txt"),
    ],
];

#[derive(Default)]
pub(super) struct Review {
    pub open: bool,
    russian: bool,
    tab: usize,
    checked: bool,
    failed: bool,
    sharing: Option<(bool, bool)>,
}

impl Review {
    pub fn preview(&mut self, frame: usize) {
        self.russian = frame == 1;
        self.tab = if self.russian { 2 } else { 0 };
    }

    pub fn required(cfg: &LauncherConfig) -> bool {
        cfg.agreement_revision != REVISION || cfg.agreement_accepted_at == 0
    }

    fn accept(&mut self, session: &mut Session) -> bool {
        if !self.checked {
            return false;
        }
        let old = session.cfg.clone();
        if let Some((counts, online)) = self.sharing {
            session.cfg.share_launch_counts = counts;
            session.cfg.share_online = online;
        }
        session.cfg.agreement_revision = REVISION.into();
        session.cfg.agreement_accepted_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if session.save().is_err() {
            session.cfg = old;
            self.failed = true;
            return false;
        }
        self.open = false;
        self.sharing = None;
        self.checked = false;
        self.failed = false;
        true
    }

    pub fn draw(&mut self, ctx: &Context, session: &mut Session) -> bool {
        let required = Self::required(&session.cfg);
        let mut accepted = false;
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if required {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                self.open = false;
            }
        }
        CentralPanel::default()
            .frame(Frame::none())
            .show(ctx, |ui| {
                let pal = palette(ui);
                let area = ui.max_rect();
                let p = ui.painter().clone();
                p.rect_filled(area, 0., pal.bg);
                let drag = ui.interact(
                    box_at(0., 0., area.width(), 34.),
                    Id::new("legal-drag"),
                    Sense::drag(),
                );
                if drag.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                let card = Rect::from_center_size(
                    area.center(),
                    vec2(
                        (area.width() - 48.).min(820.),
                        (area.height() - 40.).min(628.),
                    ),
                );
                p.rect_filled(card, 20., pal.panel);
                p.rect_stroke(card, 20., Stroke::new(1_f32, pal.line));
                let x = card.left() + 28.;
                let w = card.width() - 56.;
                let y = card.top() + 26.;
                let bottom = card.bottom() - 24.;
                let ru = self.russian;
                let tr = |a, b| if ru { b } else { a };
                glyph(&p, "Lock", pos2(x + 10., y + 12.), 20., pal.accent);
                p.text(
                    pos2(x + 31., y + 12.),
                    Align2::LEFT_CENTER,
                    tr("Terms & privacy", "Условия и данные"),
                    semibold(23.),
                    pal.ink,
                );
                let mut lang = ui.new_child(
                    UiBuilder::new()
                        .max_rect(box_at(x + w - 120., y - 7., 120., 40.))
                        .layout(Layout::right_to_left(Align::Center)),
                );
                if button(&mut lang, tr("Русский", "English"), false) {
                    self.russian = !self.russian;
                }
                p.text(
                    pos2(x, y + 47.),
                    Align2::LEFT_CENTER,
                    if required {
                        tr(
                            "Choose what to share below. Both statistics switches are optional.",
                            "Выберите, чем делиться. Оба счётчика можно отключить и продолжить.",
                        )
                    } else {
                        tr(
                            "These documents are available offline.",
                            "Эти документы доступны без интернета.",
                        )
                    },
                    medium(14.),
                    pal.sub,
                );
                let mut tabs = ui.new_child(
                    UiBuilder::new()
                        .max_rect(box_at(x, y + 67., w, 38.))
                        .layout(Layout::left_to_right(Align::Center)),
                );
                for (i, name) in [
                    tr("Terms of Service", "Условия использования"),
                    tr("EULA", "Лицензия"),
                    tr("Privacy Policy", "Конфиденциальность"),
                ]
                .into_iter()
                .enumerate()
                {
                    if button(&mut tabs, name, self.tab == i) {
                        self.tab = i;
                    }
                }
                let pane = Rect::from_min_max(
                    pos2(x, y + 119.),
                    pos2(x + w, bottom - if required { 192. } else { 55. }),
                );
                p.rect_filled(pane, 12., pal.field);
                p.rect_stroke(pane, 12., Stroke::new(1_f32, pal.line));
                let mut body = ui.new_child(
                    UiBuilder::new()
                        .max_rect(pane.shrink2(vec2(17., 12.)))
                        .layout(Layout::top_down(Align::Min)),
                );
                let doc = DOCUMENTS[self.tab][ru as usize];
                ScrollArea::vertical()
                    .id_salt(("legal-body", self.tab, ru))
                    .auto_shrink([false, false])
                    .show(&mut body, |ui| {
                        ui.set_width(ui.available_width() - 10.);
                        ui.spacing_mut().item_spacing.y = 5.;
                        let mut title = true;
                        for (i, line) in doc.lines().enumerate() {
                            if line.trim().is_empty() {
                                title = true;
                                ui.add_space(7.);
                            } else if title {
                                let color = if i == 0 { pal.accent } else { pal.ink };
                                ui.label(RichText::new(line).font(semibold(15.)).color(color));
                                title = false;
                            } else {
                                ui.add(
                                    Label::new(
                                        RichText::new(line).font(medium(14.)).color(pal.sub),
                                    )
                                    .wrap(),
                                );
                            }
                        }
                    });
                if required {
                    let (counts, online) = self
                        .sharing
                        .get_or_insert((session.cfg.share_launch_counts, session.cfg.share_online));
                    let options = [
                        (
                            tr("Launch statistics", "Статистика запусков"),
                            tr("Version and launch result", "Версия и результат запуска"),
                            counts,
                        ),
                        (
                            tr("Online estimate", "Подсчёт онлайна"),
                            tr("One signal per minute, no ID", "Сигнал раз в минуту без ID"),
                            online,
                        ),
                    ];
                    let cw = (w - 12.) / 2.;
                    for (i, (label, desc, value)) in options.into_iter().enumerate() {
                        let tile = box_at(x + (cw + 12.) * i as f32, bottom - 179., cw, 62.);
                        p.rect_filled(tile, 12., pal.surface);
                        p.text(
                            tile.min + vec2(14., 21.),
                            Align2::LEFT_CENTER,
                            label,
                            semibold(14.),
                            pal.ink,
                        );
                        p.text(
                            tile.min + vec2(14., 41.),
                            Align2::LEFT_CENTER,
                            desc,
                            medium(12.5),
                            pal.sub,
                        );
                        let mut controls = ui.new_child(
                            UiBuilder::new()
                                .id_salt(("sharing", i))
                                .max_rect(tile.shrink(13.))
                                .layout(Layout::right_to_left(Align::Center)),
                        );
                        switch(&mut controls, value);
                        controls.label(
                            RichText::new(if *value {
                                tr("On", "Вкл.")
                            } else {
                                tr("Off", "Выкл.")
                            })
                            .font(medium(12.))
                            .color(pal.sub),
                        );
                    }
                    let mut row = ui.new_child(
                        UiBuilder::new()
                            .max_rect(box_at(x, bottom - 108., w, 35.))
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    row.spacing_mut().icon_width = 19.;
                    row.checkbox(
                        &mut self.checked,
                        RichText::new(tr(
                            "I agree to the Terms of Service and the EULA.",
                            "Я принимаю условия использования и лицензионное соглашение.",
                        ))
                        .font(semibold(14.))
                        .color(pal.ink),
                    );
                    if self.failed {
                        p.text(
                            pos2(x, bottom - 55.),
                            Align2::LEFT_CENTER,
                            tr(
                                "Could not save acceptance. Check folder permissions.",
                                "Не удалось сохранить выбор. Проверьте права на папку.",
                            ),
                            medium(12.),
                            pal.red,
                        );
                    }
                }
                let mut bar = ui.new_child(
                    UiBuilder::new()
                        .max_rect(box_at(x, bottom - 40., w, 40.))
                        .layout(Layout::right_to_left(Align::Center)),
                );
                if required {
                    let next = bar
                        .add_enabled_ui(self.checked, |ui| {
                            if !self.checked {
                                ui.set_opacity(0.42);
                            }
                            button(ui, tr("Continue", "Продолжить"), true)
                        })
                        .inner;
                    if next {
                        accepted = self.accept(session);
                    }
                    if button(&mut bar, tr("Decline & exit", "Отказаться и выйти"), false)
                    {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                } else if button(&mut bar, tr("Back to settings", "К настройкам"), true)
                {
                    self.open = false;
                }
                p.text(
                    pos2(x, bottom - 20.),
                    Align2::LEFT_CENTER,
                    format!("VALK   /   {REVISION}"),
                    medium(12.),
                    pal.sub,
                );
            });
        accepted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acceptance_is_explicit_local_and_revisioned() {
        let path = std::env::temp_dir().join(format!("valk-terms-{}", std::process::id()));
        let mut session = Session::new(path.clone(), true);
        session.cfg.vulkan_gpu = "chosen-card".into();
        let mut review = Review::default();
        assert!(Review::required(&session.cfg));
        assert!(!review.accept(&mut session));
        assert!(!path.join(LAUNCHER_CONFIG_REL).exists());
        assert!(session.cfg.share_online && session.cfg.share_launch_counts);
        review.sharing = Some((false, false));
        review.checked = true;
        assert!(!review.accept(&mut session));
        assert!(Review::required(&session.cfg));
        assert!(session.cfg.share_online && session.cfg.share_launch_counts);
        session.can_save = true;
        assert!(review.accept(&mut session));
        let mut loaded = LauncherConfig::load(&path).unwrap();
        assert!(!Review::required(&loaded));
        assert!(!loaded.discord_rpc && !loaded.discord_hypixel);
        assert!(!loaded.share_online && !loaded.share_launch_counts);
        assert_eq!(loaded.vulkan_gpu, "chosen-card");
        loaded.agreement_revision = "old".into();
        assert!(Review::required(&loaded));
        session.cfg = loaded;
        review.checked = true;
        assert!(review.accept(&mut session));
        let updated = LauncherConfig::load(&path).unwrap();
        assert!(!updated.share_launch_counts && !updated.share_online);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn escape_before_acceptance_exits_without_writing_any_settings() {
        let path = std::env::temp_dir().join(format!("valk-escape-{}", std::process::id()));
        let mut session = Session::new(path.clone(), true);
        session.can_save = true;
        let mut review = Review::default();
        let ctx = Context::default();
        fonts(&ctx);
        Theme::Black.install(&ctx);
        let event = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let output = ctx.run(
            RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ctx| {
                assert!(!review.draw(ctx, &mut session));
            },
        );
        assert!(output.viewport_output.values().any(|vp| {
            vp.commands
                .iter()
                .any(|cmd| matches!(cmd, ViewportCommand::Close))
        }));
        assert!(Review::required(&session.cfg) && !path.join(LAUNCHER_CONFIG_REL).exists());
    }

    #[test]
    fn local_documents_are_available_in_both_languages() {
        for pair in DOCUMENTS {
            for text in pair {
                assert!(text.contains("encrypted@valkclient.com"));
                assert!(text.lines().count() > 10);
            }
        }
    }
}
