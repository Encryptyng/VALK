use super::*;
use egui::viewport::ResizeDirection;

fn edge(r: Rect, pos: Pos2) -> Option<(ResizeDirection, CursorIcon)> {
    use ResizeDirection::*;
    if !r.contains(pos) {
        return None;
    }
    let dx = (pos.x - r.left()).min(r.right() - pos.x);
    let dy = (pos.y - r.top()).min(r.bottom() - pos.y);
    let left = pos.x < r.center().x;
    let top = pos.y < r.center().y;
    if dx.min(dy) > 5. {
        return None;
    }
    Some(if dx.max(dy) <= 13. {
        match (left, top) {
            (true, true) => (NorthWest, CursorIcon::ResizeNwSe),
            (false, true) => (NorthEast, CursorIcon::ResizeNeSw),
            (true, false) => (SouthWest, CursorIcon::ResizeNeSw),
            (false, false) => (SouthEast, CursorIcon::ResizeNwSe),
        }
    } else if dx < dy {
        (if left { West } else { East }, CursorIcon::ResizeHorizontal)
    } else {
        (if top { North } else { South }, CursorIcon::ResizeVertical)
    })
}

pub(super) fn resize(ctx: &Context, bounds: Rect) {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    if let Some((direction, cursor)) = ctx.pointer_hover_pos().and_then(|pos| edge(bounds, pos)) {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

fn caption_drag(ui: &Ui, rect: Rect, key: &str, maximized: bool) {
    if rect.width() < 2. {
        return;
    }
    let r = ui.interact(rect, ui.id().with(key), Sense::click_and_drag());
    if r.double_clicked() {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if r.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

impl Desktop {
    fn tabs(&mut self, ui: &Ui, w: f32, mid: f32) -> Rect {
        let compact = w < 1040.;
        let pages = [
            (Page::Play, "Home"),
            (Page::Browse, "Mods"),
            (Page::Statistics, "Statistics"),
            (Page::Settings, "Settings"),
            (Page::Logs, "Logs"),
        ];
        let widths = if compact {
            [65., 62., 89., 86., 56.]
        } else {
            [81., 80., 107., 102., 70.]
        };
        let gap = if compact { 4. } else { 8. };
        let total = widths.iter().sum::<f32>() + gap * 4.;
        let area = box_at(((w - total) * 0.5).round(), mid - 19., total, 38.);
        let pal = palette(ui);
        let p = ui.painter();
        let mut x = area.left();
        let rects = widths.map(|width| {
            let item = box_at(x, area.top(), width, area.height());
            x += width + gap;
            item
        });
        if let Some(index) = pages.iter().position(|(page, _)| *page == self.page) {
            let animate = |key, target| {
                if self.preview.is_some() || !self.session.cfg.animate_background {
                    target
                } else {
                    ui.ctx().animate_value_with_time(Id::new(key), target, 0.17)
                }
            };
            let tab = rects[index];
            let rect = box_at(
                area.left() + animate("tabs-position", tab.left() - area.left()),
                area.top(),
                animate("tabs-width", tab.width()),
                area.height(),
            );
            let fill = if pal.light {
                pal.selected
            } else {
                pal.accent.gamma_multiply(0.13)
            };
            p.rect_filled(rect, 10., fill);
            p.rect_stroke(
                rect,
                10.,
                Stroke::new(1_f32, pal.accent.gamma_multiply(0.24)),
            );
        }
        for ((page, label), rect) in pages.into_iter().zip(rects) {
            let active = self.page == page;
            let response = hit(ui, rect, page.name());
            let over = transition(
                ui.ctx(),
                response.id,
                response.hovered() || response.has_focus(),
                0.13,
            );
            if !active {
                p.rect_filled(rect, 10., pal.accent.gamma_multiply(0.09 * over));
            }
            if response.has_focus() {
                p.rect_stroke(rect, 10., Stroke::new(1_f32, pal.accent));
            }
            let ink = if active {
                pal.accent
            } else {
                let base = if self.page == Page::Settings {
                    blend(pal.sub, pal.ink, 0.44)
                } else {
                    pal.sub
                };
                blend(base, pal.ink, over)
            };
            let size = if compact { 13. } else { 15. };
            let face = if active { semibold(size) } else { medium(size) };
            let lift = if response.is_pointer_button_down_on() {
                -1.
            } else {
                over
            };
            p.text(
                rect.center() - vec2(0., lift),
                Align2::CENTER_CENTER,
                label,
                face,
                ink,
            );
            if response.clicked() {
                self.go(page);
            }
        }
        area
    }

    pub(super) fn header(&mut self, ui: &mut Ui, w: f32) {
        let pal = palette(ui);
        let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        let p = ui.painter().clone();
        let controls = w - 138.;
        let mid = 36.;
        let margin = home::margin(w);
        let inner = !matches!(
            self.page,
            Page::Welcome | Page::Play | Page::Setup | Page::SignIn
        );
        if inner && self.page != Page::Settings {
            p.rect_filled(box_at(0., 0., w, 72.), 0., pal.bg);
            p.hline(0.0..=w, 72., Stroke::new(1_f32, pal.line));
        }
        let gutter = if max { 0. } else { 5. };
        if self.page != Page::Welcome {
            let logo_w = (w * 0.108).clamp(98., 150.);
            self.scene
                .mark(&p, pos2(margin + logo_w * 0.5, mid), logo_w);
        }
        if self.session.active().is_none()
            || matches!(self.page, Page::Welcome | Page::SignIn | Page::Setup)
        {
            if pal.light {
                p.rect_filled(
                    box_at(controls, mid - 19., 131., 38.),
                    12.,
                    pal.panel.gamma_multiply(0.95),
                );
            }
            caption_drag(
                ui,
                box_at(gutter, gutter, controls - gutter, 66. - gutter),
                "setup_drag",
                max,
            );
            window_controls(ui, controls, mid, max);
            return;
        }
        let nav = self.tabs(ui, w, mid);
        let Some(profile) = self.session.active() else {
            return;
        };
        let name = &profile.name;
        let name_width = p
            .layout_no_wrap(name.into(), medium(14.), pal.ink)
            .size()
            .x
            .min(w * 0.25);
        let show_name = controls - nav.right() >= name_width + 112.;
        let width = if show_name { name_width + 83. } else { 62. };
        let account = box_at(controls - width - 14., mid - 22., width, 44.);
        let resp = hit(ui, account, "profile");
        let menu = Id::new("account-menu");
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(menu));
        }
        let open = ui.memory(|m| m.is_popup_open(menu));
        let progress = transition(ui.ctx(), menu.with("open"), open, 0.16);
        let over = transition(ui.ctx(), resp.id, resp.hovered() || resp.has_focus(), 0.14);
        if self.page == Page::Accounts || open {
            p.rect_filled(account, 11., pal.selected);
        } else {
            p.rect_filled(account, 11., pal.accent.gamma_multiply(0.11 * over));
        }
        if resp.has_focus() {
            p.rect_stroke(account, 11., Stroke::new(1_f32, pal.accent));
        }
        let at = account.min + vec2(7., 6.);
        self.heads
            .draw(&p, &self.session.game_root, &profile.id, at);
        p.circle_filled(at + vec2(31., 31.), 5.5, pal.bg);
        p.circle_filled(
            at + vec2(31., 31.),
            3.8,
            if profile.expired { pal.sub } else { pal.green },
        );
        if show_name {
            p.with_clip_rect(Rect::from_min_max(account.min, account.max - vec2(30., 0.)))
                .text(
                    account.min + vec2(51., 22.),
                    Align2::LEFT_CENTER,
                    name,
                    medium(14.),
                    pal.ink,
                );
        }
        let center = account.right_center() - vec2(15., 0.);
        let turn = emath::Rot2::from_angle(progress * std::f32::consts::PI);
        let arrow = [vec2(-4., -2.), vec2(0., 2.), vec2(4., -2.)].map(|v| center + turn * v);
        p.add(Shape::line(
            arrow.to_vec(),
            Stroke::new(1.5_f32, blend(pal.sub, pal.accent, progress)),
        ));
        if open || progress > 0.001 {
            self.account_menu(ui, menu, &resp, open, progress);
        }
        caption_drag(
            ui,
            box_at(gutter, gutter, nav.left() - gutter, 66. - gutter),
            "header_drag",
            max,
        );
        caption_drag(
            ui,
            box_at(
                nav.right(),
                gutter,
                account.left() - nav.right(),
                66. - gutter,
            ),
            "right_drag",
            max,
        );
        caption_drag(
            ui,
            box_at(nav.left(), gutter, nav.width(), nav.top() - gutter),
            "tabs_drag",
            max,
        );
        caption_drag(
            ui,
            box_at(nav.left(), nav.bottom(), nav.width(), 66. - nav.bottom()),
            "below_tabs_drag",
            max,
        );
        window_controls(ui, controls, mid, max);
    }
}

fn window_controls(ui: &Ui, controls: f32, mid: f32, max: bool) {
    let pal = palette(ui);
    let p = ui.painter();
    p.vline(controls, 22.0..=46., Stroke::new(1_f32, pal.line));
    for (i, key) in ["Minimize", "Maximize", "Close"].into_iter().enumerate() {
        let r = box_at(controls + 7. + i as f32 * 41., mid - 18., 40., 36.);
        let hit = hit(ui, r, key);
        let t = transition(ui.ctx(), hit.id, hit.hovered(), 0.12);
        p.rect_filled(
            r,
            4.,
            if i == 2 {
                rgba(216, 52, 80, (230. * t) as u8)
            } else {
                glass((34. * t) as u8)
            },
        );
        let center = r.center();
        let stroke = Stroke::new(
            1.45_f32,
            blend(
                pal.ink,
                if pal.light {
                    pal.accent
                } else {
                    Color32::WHITE
                },
                t,
            ),
        );
        match i {
            0 => {
                p.line_segment([center - vec2(6., 0.), center + vec2(6., 0.)], stroke);
            }
            1 if max => {
                p.rect_stroke(
                    Rect::from_center_size(center + vec2(-1., 1.), Vec2::splat(9.)),
                    1.,
                    stroke,
                );
                p.add(Shape::line(
                    vec![
                        center + vec2(-3., -6.),
                        center + vec2(6., -6.),
                        center + vec2(6., 3.),
                    ],
                    stroke,
                ));
            }
            1 => {
                p.rect_stroke(Rect::from_center_size(center, Vec2::splat(11.)), 1., stroke);
            }
            _ => {
                for dy in [-5.5, 5.5] {
                    let v = vec2(5.5, dy);
                    p.line_segment([center - v, center + v], stroke);
                }
            }
        }
        if hit.clicked() {
            ui.ctx().send_viewport_cmd(match i {
                0 => ViewportCommand::Minimized(true),
                1 => ViewportCommand::Maximized(!max),
                _ => ViewportCommand::Close,
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edges_and_corners_exclude_interior() {
        use ResizeDirection::*;
        let bounds = box_at(0., 0., 1120., 700.);
        for (x, y, d) in [
            (0., 0., NorthWest),
            (600., 2., North),
            (1119., 4., NorthEast),
            (1116., 399., East),
            (1111., 699., SouthEast),
            (301., 695., South),
            (3., 692., SouthWest),
            (1., 200., West),
        ] {
            assert_eq!(edge(bounds, pos2(x, y)).unwrap().0, d);
        }
        assert!(edge(bounds, pos2(1100., 34.)).is_none());
        assert!(edge(bounds, pos2(80., 101.)).is_none());
    }

    fn frame(ctx: &Context, events: Vec<Event>, max: bool) -> Vec<ViewportCommand> {
        let bounds = box_at(0., 0., 1120., 700.);
        let input = RawInput {
            screen_rect: Some(bounds),
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            CentralPanel::default()
                .frame(Frame::none())
                .show(ctx, |ui| {
                    caption_drag(ui, box_at(500., 5., 250., 60.), "header_drag", max);
                    window_controls(ui, 982., 34., max);
                    resize(ctx, bounds);
                });
        });
        output.viewport_output[&ViewportId::ROOT].commands.clone()
    }
    fn button_event(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }
    fn click(ctx: &Context, x: f32, max: bool) -> Vec<ViewportCommand> {
        let pos = pos2(x, 34.);
        frame(
            ctx,
            vec![Event::PointerMoved(pos), button_event(pos, true)],
            max,
        );
        frame(ctx, vec![button_event(pos, false)], max)
    }
    #[test]
    fn titlebar_buttons_issue_native_commands() {
        for (x, max, expected) in [
            (1009., false, ViewportCommand::Minimized(true)),
            (1050., false, ViewportCommand::Maximized(true)),
            (1050., true, ViewportCommand::Maximized(false)),
            (1091., false, ViewportCommand::Close),
        ] {
            let ctx = Context::default();
            frame(&ctx, vec![], max);
            assert!(click(&ctx, x, max).contains(&expected));
        }
    }

    #[test]
    fn caption_double_click_drag_and_resize() {
        let ctx = Context::default();
        frame(&ctx, vec![], false);
        assert!(click(&ctx, 600., false).is_empty());
        assert!(click(&ctx, 600., false).contains(&ViewportCommand::Maximized(true)));
        let pos = pos2(600., 34.);
        frame(&ctx, vec![button_event(pos, true)], false);
        let drag = frame(&ctx, vec![Event::PointerMoved(pos + vec2(35., 0.))], false);
        assert!(drag.contains(&ViewportCommand::StartDrag));
        let ctx = Context::default();
        let pos = pos2(1119., 699.);
        let out = frame(
            &ctx,
            vec![Event::PointerMoved(pos), button_event(pos, true)],
            false,
        );
        assert!(out.contains(&ViewportCommand::BeginResize(ResizeDirection::SouthEast)));
    }
}
