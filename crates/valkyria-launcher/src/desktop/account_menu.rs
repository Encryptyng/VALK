//! Account actions and quick folders, anchored to the profile on every signed-in page.
use super::*;

impl Desktop {
    pub(super) fn account_menu(&mut self, ui: &Ui, id: Id, trigger: &Response, open: bool, t: f32) {
        let pal = palette(ui);
        let anchor = trigger.rect.right_bottom() + vec2(0., 10. * t);
        let size = vec2(264., 344.);
        let mut manage = false;
        let mut folder = None;
        let mut link = None;
        let panel = Area::new(id)
            .kind(UiKind::Popup)
            .order(Order::Foreground)
            .fixed_pos(anchor)
            .pivot(Align2::RIGHT_TOP)
            .default_size(size)
            .interactable(open)
            .movable(false)
            .show(ui.ctx(), |ui| {
                ui.set_opacity(t);
                if !open {
                    ui.disable();
                }
                let (bounds, _) = ui.allocate_exact_size(size, Sense::hover());
                let p = ui.painter();
                let mut shadow = epaint::RectShape::filled(
                    bounds.translate(vec2(0., 8.)),
                    16.,
                    Color32::from_black_alpha(112),
                );
                shadow.blur_width = 28.;
                p.add(shadow);
                p.rect_filled(
                    bounds,
                    16.,
                    if pal.light {
                        rgba(249, 249, 255, 249)
                    } else {
                        rgba(23, 22, 37, 248)
                    },
                );
                p.rect_stroke(
                    bounds,
                    16.,
                    Stroke::new(1_f32, if pal.light { pal.line } else { glass(36) }),
                );
                let at = bounds.min;
                let profile = box_at(at.x + 9., at.y + 9., size.x - 18., 55.);
                let account = hit(ui, profile, "manage-accounts");
                let over = transition(
                    ui.ctx(),
                    account.id,
                    account.hovered() || account.has_focus(),
                    0.12,
                );
                p.rect_filled(profile, 10., pal.accent.gamma_multiply(over * 0.14));
                if let Some(active) = self.session.active() {
                    self.heads
                        .draw(p, &self.session.game_root, &active.id, at + vec2(19., 20.));
                    p.with_clip_rect(profile.shrink2(vec2(27., 0.))).text(
                        at + vec2(65., 26.),
                        Align2::LEFT_CENTER,
                        &active.name,
                        semibold(15.),
                        pal.ink,
                    );
                }
                p.text(
                    at + vec2(65., 46.),
                    Align2::LEFT_CENTER,
                    "Manage accounts",
                    medium(12.5),
                    pal.sub,
                );
                glyph(
                    p,
                    "Next",
                    profile.right_center() - vec2(17. - over * 2., 0.),
                    16.,
                    pal.sub,
                );
                manage = account.clicked();
                p.hline(
                    bounds.left() + 17. ..=bounds.right() - 17.,
                    at.y + 72.,
                    Stroke::new(1_f32, pal.line),
                );
                p.text(
                    at + vec2(20., 91.),
                    Align2::LEFT_CENTER,
                    "QUICK ACCESS",
                    semibold(11.),
                    pal.sub,
                );
                p.hline(bounds.left() + 17. ..=bounds.right() - 17., at.y + 222., Stroke::new(1_f32, pal.line));
                p.text(at + vec2(20., 241.), Align2::LEFT_CENTER, "COMMUNITY", semibold(11.), pal.sub);
                for (i, (title, icon, target)) in [
                    ("Screenshots", "Camera", "screenshots"),
                    ("Resource packs", "Cube", "resourcepacks"),
                    ("Game folder", "Folder", ""),
                    ("Join Discord", "Discord", community::DISCORD),
                    ("valkclient.com", "Website", community::WEBSITE),
                ]
                .into_iter()
                .enumerate()
                {
                    let web = matches!(target, community::DISCORD | community::WEBSITE);
                    let y = at.y + 104. + 38. * i as f32 + if web { 36. } else { 0. };
                    let row = box_at(at.x + 9., y, size.x - 18., 37.);
                    let item = hit(ui, row, title);
                    let item = if web { item.on_hover_text(target) } else { item };
                    let hover =
                        transition(ui.ctx(), item.id, item.hovered() || item.has_focus(), 0.12);
                    p.rect_filled(row, 9., pal.accent.gamma_multiply(hover * 0.13));
                    let icon_pos = row.left_center() + vec2(19. + hover * 2., 0.);
                    if web {
                        community::icon(p, &self.discord_icon, target, icon_pos, 18., pal.accent);
                    } else {
                        glyph(p, icon, icon_pos, 18., pal.accent);
                    }
                    p.text(
                        icon_pos + vec2(21., 0.),
                        Align2::LEFT_CENTER,
                        title,
                        medium(14.5),
                        blend(pal.ink, pal.accent, hover),
                    );
                    glyph(
                        p,
                        "External",
                        row.right_center() - vec2(17. - hover, hover),
                        15.,
                        blend(pal.sub, pal.accent, hover),
                    );
                    if item.clicked() {
                        if web { link = Some(target); } else { folder = Some(target); }
                    }
                }
            });
        if !open {
            return;
        }
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        if escape
            || manage
            || folder.is_some()
            || link.is_some()
            || (trigger.clicked_elsewhere() && panel.response.clicked_elsewhere())
        {
            ui.memory_mut(|m| m.close_popup());
            if escape {
                trigger.request_focus();
            }
        }
        if manage {
            self.go(Page::Accounts);
        } else if let Some(url) = link {
            ui.ctx().open_url(OpenUrl::new_tab(url));
        } else if let Some(dir) = folder {
            open_folder_in_explorer(&self.session.game_root.join(dir));
        }
    }

    /// Register this after the page controls so dismissing the menu cannot also
    /// start a game, change a setting or remove a mod underneath it.
    pub(super) fn account_dismiss_layer(&self, ui: &Ui) {
        let menu = Id::new("account-menu");
        if ui.memory(|m| m.is_popup_open(menu)) {
            let mut r = ui.max_rect();
            r.min.y = 68.;
            ui.interact(r, menu.with("outside"), Sense::click());
        }
    }
}
