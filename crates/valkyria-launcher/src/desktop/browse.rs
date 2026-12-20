//! Browse uses the same registry, search terms and icon masks as the running client.
use super::*;
use valkyria_ui::{
    overlay_state::{ModId, ModLibrary},
    overlay_ui::{mod_icon_mask, mod_matches_query},
};
use std::path::PathBuf;
use theme::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum SettingsTab {
    #[default]
    General,
    Appearance,
    Game,
    Storage,
    SignIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Filter {
    #[default]
    All,
    Included,
    Removed,
    Hud,
    Pvp,
    Visuals,
    Qol,
}

impl Filter {
    fn accepts(self, id: ModId, library: &ModLibrary) -> bool {
        match self {
            Self::All => true,
            Self::Included => library.includes(id),
            Self::Removed => !library.includes(id),
            Self::Hud => id.meta().cat_hud,
            Self::Pvp => id.meta().cat_pvp,
            Self::Visuals => id.is_visual(),
            Self::Qol => id.meta().cat_qol,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::All => "All mods",
            Self::Included => "Included",
            Self::Removed => "Removed",
            Self::Hud => "HUD",
            Self::Pvp => "PvP",
            Self::Visuals => "Visuals",
            Self::Qol => "Quality of Life",
        }
    }
}

pub(super) struct Browser {
    dir: PathBuf,
    library: ModLibrary,
    filter: Filter,
    query: String,
    confirm: Option<bool>,
    error: Option<String>,
    icons: TextureHandle,
}
impl Browser {
    pub fn new(ctx: &Context, dir: PathBuf) -> Self {
        let mut pixels = Vec::with_capacity(4096 * ModId::ALL.len());
        // Seven columns, one tile per mod in registry order.
        for group in ModId::ALL.chunks(7) {
            for row in 0..64 {
                for &id in group {
                    let mask = mod_icon_mask(id);
                    pixels.extend(
                        mask[row * 64..row * 64 + 64]
                            .iter()
                            .map(|&a| Color32::from_white_alpha(a)),
                    );
                }
                pixels.resize(pixels.len() + (7 - group.len()) * 64, Color32::TRANSPARENT);
            }
        }
        let icons = ctx.load_texture(
            "Valk mod symbols",
            ColorImage {
                size: [448, 64 * ModId::ALL.len().div_ceil(7)],
                pixels,
            },
            TextureOptions::LINEAR,
        );
        let mut result = Self {
            dir,
            icons,
            library: Default::default(),
            filter: Filter::All,
            query: String::new(),
            confirm: None,
            error: None,
        };
        result.reload();
        result
    }
    pub fn reload(&mut self) {
        self.confirm = None;
        match ModLibrary::load(&self.dir) {
            Ok(m) => {
                self.library = m;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }
    pub fn escape(&mut self) -> bool {
        if self.confirm.take().is_some() {
            true
        } else if !self.query.is_empty() {
            self.query.clear();
            true
        } else if self.filter != Filter::All {
            self.filter = Filter::All;
            true
        } else {
            false
        }
    }
    fn change(&mut self, ids: &[ModId], remove: bool) {
        self.confirm = None;
        if let Err(e) = self.library.update(&self.dir, ids, remove) {
            self.error = Some(e);
        }
    }
    fn symbol(&self, p: &Painter, id: ModId, at: Pos2, size: f32, ink: Color32) {
        let n = id as usize;
        let uv = box_at(
            (n % 7) as f32 / 7.,
            (n / 7) as f32 / ModId::ALL.len().div_ceil(7) as f32,
            1. / 7.,
            1. / ModId::ALL.len().div_ceil(7) as f32,
        );
        p.image(
            self.icons.id(),
            Rect::from_center_size(at, Vec2::splat(size)),
            uv,
            ink,
        );
    }
    fn results(&self) -> Vec<ModId> {
        let q = self.query.trim().to_lowercase();
        ModId::ALL
            .into_iter()
            .filter(|&id| self.filter.accepts(id, &self.library) && mod_matches_query(id, &q))
            .collect()
    }
    pub fn filter_all(&mut self) {
        self.filter = Filter::All;
    }
    pub fn preview_removed(&mut self) {
        self.reload();
        self.filter = Filter::Removed;
    }
}

#[derive(Clone, Copy)]
struct LayoutBox {
    left: f32,
    top: f32,
    side: f32,
    x: f32,
    w: f32,
    bottom: f32,
    small: bool,
}
impl LayoutBox {
    fn new(w: f32, h: f32) -> Self {
        let small = w < 990. || h < 640.;
        let left = ((w - 1380.) * 0.5).max(if small { 24. } else { 34. });
        let side = if small { 173. } else { 218. };
        let x = left + side + if small { 17. } else { 38. };
        Self {
            left,
            top: if small { 89. } else { 103. },
            side,
            x,
            w: w - left - x,
            bottom: h - if small { 17. } else { 31. },
            small,
        }
    }
    fn caption(self, ui: &Ui, name: &str, y: f32) {
        let c = palette(ui);
        ui.painter().text(
            pos2(self.left + 11., y),
            Align2::LEFT_CENTER,
            name,
            semibold(11.),
            c.sub,
        );
    }
    fn side_item(
        self,
        ui: &mut Ui,
        y: f32,
        title: &str,
        icon: &str,
        count: Option<usize>,
        active: bool,
    ) -> bool {
        let c = palette(ui);
        let h = if self.small { 33. } else { 39. };
        let r = box_at(self.left, y, self.side, h);
        let b = hit(ui, r, title);
        let p = ui.painter();
        let over = transition(ui.ctx(), b.id.with("over"), b.hovered() || b.has_focus(), 0.13);
        let selected = transition(ui.ctx(), b.id.with("selected"), active, 0.16);
        let bg = blend(c.hover.gamma_multiply(over), c.selected, selected);
        p.rect_filled(r, 10., bg);
        if selected > 0.001 {
            p.rect_filled(Rect::from_center_size(r.left_center()+vec2(2.,0.),
                vec2(3., selected*17.)),1.5,c.accent.gamma_multiply(selected));
        }
        if b.has_focus() {
            p.rect_stroke(r, 9., Stroke::new(1_f32, c.accent));
        }
        let ink = blend(blend(c.sub, c.ink, over), c.accent, selected);
        let offset = over * 2. + selected;
        glyph(p, icon, r.left_center() + vec2(21. + offset, 0.), 17. + over, ink);
        let size = if self.small {13.} else {14.5};
        p.text(
            r.left_center() + vec2(40. + offset, 0.),
            Align2::LEFT_CENTER,
            title,
            if active { semibold(size) } else { medium(size) },
            blend(c.ink, c.accent, selected),
        );
        if let Some(n) = count {
            let at = r.right_center() - vec2(23., 0.);
            if active {
                p.rect_filled(
                    Rect::from_center_size(at, vec2(29., 21.)),
                    6.,
                    blend(c.selected, c.accent, 0.13),
                );
            }
            p.text(at, Align2::CENTER_CENTER, n.to_string(), medium(12.), ink);
        }
        b.clicked()
    }
    fn heading(self, ui: &mut Ui, title: &str, query: &mut String, ph: &str) -> bool {
        let c = palette(ui);
        let p = ui.painter().clone();
        p.text(
            pos2(self.x, self.top + 18.),
            Align2::LEFT_CENTER,
            title,
            semibold(if self.small { 23. } else { 28. }),
            c.ink,
        );
        let width = (self.w * 0.36).clamp(207., 284.);
        let r = box_at(self.x + self.w - width, self.top, width, 38.);
        let field_id = ui.id().with(ph);
        if ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::K)) {
            ui.memory_mut(|m| m.request_focus(field_id));
        }
        let input = Rect::from_min_max(
            r.min,
            r.max - vec2(if query.is_empty() { 0. } else { 34. }, 0.),
        );
        if ui
            .interact(input, field_id.with("frame"), Sense::click())
            .on_hover_cursor(CursorIcon::Text)
            .clicked()
        {
            ui.memory_mut(|m| m.request_focus(field_id));
        }
        let focus = ui.memory(|m| m.has_focus(field_id));
        let halo = transition(ui.ctx(), field_id.with("glow"), focus, 0.16);
        let over = transition(ui.ctx(), field_id.with("hover"), ui.rect_contains_pointer(r), 0.14);
        if halo > 0.01 { p.rect_filled(r.expand(3.), 13., c.accent.gamma_multiply(0.10 * halo)); }
        p.rect_filled(r, 10., blend(c.panel, c.hover, 0.55 * over));
        p.rect_stroke(
            r,
            10.,
            Stroke::new(1_f32, blend(c.line, c.accent, halo.max(0.36 * over))),
        );
        glyph(
            &p,
            "Search",
            r.left_center() + vec2(18., 0.),
            16.,
            if focus { c.accent } else { c.sub },
        );
        let area = box_at(
            r.left() + 34.,
            r.top() + 7.,
            width - if focus { 68. } else { 86. },
            25.,
        );
        let res = ui.put(
            area,
            TextEdit::singleline(query)
                .id(field_id)
                .font(medium(13.))
                .frame(false)
                .clip_text(true)
                .hint_text(RichText::new(ph).font(medium(12.5)).color(c.sub)),
        );
        if query.is_empty() {
            if !focus {
                let key = Rect::from_center_size(r.right_center() - vec2(30., 0.), vec2(44., 22.));
                p.rect_filled(key, 5., c.surface);
                p.text(
                    key.center(),
                    Align2::CENTER_CENTER,
                    "Ctrl K",
                    medium(11.),
                    c.sub,
                );
            }
        } else {
            let at = r.right_center() - vec2(17., 0.);
            let clear = hit(
                ui,
                Rect::from_center_size(at, Vec2::splat(28.)),
                "clear-search",
            );
            glyph(
                &p,
                "Close",
                at,
                14.,
                if clear.hovered() { c.ink } else { c.sub },
            );
            if clear.clicked() {
                query.clear();
                res.request_focus();
                return true;
            }
        }
        res.changed()
    }
}
fn pill(ui: &Ui, r: Rect, tag: &str, label: &str, ink: Color32, bg: Color32) -> bool {
    let b = hit(ui, r, tag);
    winter::button(ui, &b, r, 5.);
    let p = ui.painter();
    p.rect_filled(
        r,
        8.,
        if b.hovered() {
            blend(bg, ink, 0.10)
        } else {
            bg
        },
    );
    if b.has_focus() {
        p.rect_stroke(r, 8., Stroke::new(1_f32, ink));
    }
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        semibold(12.5),
        ink,
    );
    b.clicked()
}

impl Desktop {
    pub(super) fn browse_page(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let layout = LayoutBox::new(w, h);
        let LayoutBox {
            left,
            top,
            side,
            x,
            w: width,
            bottom,
            small,
        } = layout;
        let c = palette(ui);
        let browser = &mut self.browse;
        let p = ui.painter().clone();
        let mut y = top + 10.;
        layout.caption(ui, "LIBRARY", y);
        y += 17.;
        let row = if small { 36. } else { 43. };
        let mut reset = layout.heading(ui, "Browse mods", &mut browser.query, "Search mods");
        let all = ModId::ALL.len();
        let included = browser.library.included_count();
        for (f, icon) in [
            (Filter::All, "Grid"),
            (Filter::Included, "Check"),
            (Filter::Removed, "Trash"),
            (Filter::Hud, "Layout"),
            (Filter::Pvp, "Sword"),
            (Filter::Visuals, "Eye"),
            (Filter::Qol, "Star"),
        ] {
            if f == Filter::Hud {
                y += if small { 17. } else { 26. };
                layout.caption(ui, "CATEGORIES", y);
                y += 17.;
            }
            let count = ModId::ALL
                .iter()
                .filter(|&&id| f.accepts(id, &browser.library))
                .count();
            if layout.side_item(ui, y, f.label(), icon, Some(count), browser.filter == f) {
                browser.filter = f;
                browser.confirm = None;
                reset = true;
            }
            y += row;
        }
        let by = bottom - 78.;
        p.hline(
            left + 9.0..=left + side - 9.,
            by - 13.,
            Stroke::new(1_f32, c.line),
        );
        if let Some(remove) = browser.confirm {
            p.text(
                pos2(left + 10., by + 10.),
                Align2::LEFT_CENTER,
                if remove {
                    "Remove all mods?"
                } else {
                    "Restore all mods?"
                },
                semibold(13.5),
                c.ink,
            );
            let half = (side - 6.) * 0.5;
            if pill(
                ui,
                box_at(left, by + 33., half, 34.),
                "cancel-bulk",
                "Cancel",
                c.ink,
                c.surface,
            ) {
                browser.confirm = None;
            }
            if pill(
                ui,
                box_at(left + half + 6., by + 33., half, 34.),
                "confirm-bulk",
                if remove { "Remove" } else { "Restore" },
                Color32::WHITE,
                if remove {
                    Color32::from_rgb(179, 55, 82)
                } else {
                    c.purple
                },
            ) {
                browser.change(&ModId::ALL, remove);
                reset = true;
            }
        } else {
            for (i, (remove, name, available)) in [
                (false, "Restore all", included < all),
                (true, "Remove all", included > 0),
            ]
            .into_iter()
            .enumerate()
            {
                let r = box_at(left, by + i as f32 * 40., side, 34.);
                if available && browser.error.is_none() {
                    if pill(
                        ui,
                        r,
                        name,
                        name,
                        if remove { c.red } else { c.accent },
                        c.panel,
                    ) {
                        browser.confirm = Some(remove);
                    }
                } else {
                    p.text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        name,
                        medium(12.5),
                        blend(c.bg, c.sub, 0.63),
                    );
                }
            }
        }
        p.text(
            pos2(x, top + 55.),
            Align2::LEFT_CENTER,
            "Changes apply to every profile the next time you play.",
            FontId::proportional(14.),
            c.sub,
        );
        let items = browser.results();
        let header = top + if small { 88. } else { 101. };
        let section = p.text(
            pos2(x, header),
            Align2::LEFT_CENTER,
            if browser.query.trim().is_empty() {
                browser.filter.label()
            } else {
                "Search results"
            },
            semibold(14.),
            c.ink,
        );
        let counter = section.right_center() + vec2(21., 0.);
        p.rect_filled(
            Rect::from_center_size(counter, vec2(28., 20.)),
            6.,
            c.surface,
        );
        p.text(
            counter,
            Align2::CENTER_CENTER,
            items.len().to_string(),
            medium(11.5),
            c.sub,
        );
        let summary = p.text(
            pos2(x + width - 12., header),
            Align2::RIGHT_CENTER,
            format!("{included} of {all} included"),
            medium(12.5),
            c.sub,
        );
        let track = Rect::from_center_size(summary.left_center() - vec2(60., 0.), vec2(94., 5.));
        p.rect_filled(track, 3., c.line);
        if included > 0 {
            p.rect_filled(
                Rect::from_min_size(
                    track.min,
                    vec2(
                        (track.width() * included as f32 / all as f32).max(4.),
                        track.height(),
                    ),
                ),
                3.,
                c.accent,
            );
        }
        let area = Rect::from_min_max(pos2(x, header + 19.), pos2(x + width, bottom));
        if let Some(msg) = &browser.error {
            p.text(
                area.left_top() + vec2(0., 18.),
                Align2::LEFT_CENTER,
                "Could not load the mod library",
                semibold(17.),
                c.red,
            );
            let g = p.layout(msg.clone(), medium(13.), c.sub, width);
            p.galley(area.left_top() + vec2(0., 42.), g, c.sub);
            if pill(
                ui,
                box_at(x, area.top() + 110., 120., 36.),
                "reload",
                "Retry",
                c.ink,
                c.panel,
            ) {
                browser.reload();
            }
            return;
        }
        if items.is_empty() {
            let msg = if !browser.query.is_empty() {
                "No matching mods"
            } else if browser.filter == Filter::Removed {
                "No mods removed"
            } else {
                "No mods in this section"
            };
            p.text(
                area.center() - vec2(0., 23.),
                Align2::CENTER_CENTER,
                msg,
                semibold(19.),
                c.ink,
            );
            if pill(
                ui,
                Rect::from_center_size(area.center() + vec2(0., 20.), vec2(148., 36.)),
                "reset-filters",
                "Show all mods",
                c.accent,
                c.selected,
            ) {
                browser.query.clear();
                browser.filter = Filter::All;
            }
            return;
        }
        let mut list = ui.new_child(UiBuilder::new().id_salt("browser-list").max_rect(area));
        let gap = if small { 6. } else { 8. };
        // Fit complete rows even at minimum window height. Leave room for two lines of copy.
        let span = area.height() + gap;
        let capacity = (span / (68. + gap)).floor().max(1.);
        let visible = (span / if small { 74. } else { 81. })
            .round()
            .clamp(1., capacity);
        let height = span / visible - gap;
        list.spacing_mut().item_spacing.y = gap;
        let mut scroll = ScrollArea::vertical()
            .id_salt("mod-scroll")
            .auto_shrink([false, false]);
        if reset {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let mut change = None;
        scroll.show_rows(&mut list, height, items.len(), |ui, range| {
            for i in range {
                let id = items[i];
                let meta = id.meta();
                let included = browser.library.includes(id);
                let (r, _) = ui
                    .allocate_exact_size(vec2(ui.available_width() - 12., height), Sense::hover());
                let p = ui.painter();
                let over = ui.rect_contains_pointer(r);
                let fill = if over {
                    blend(c.panel, c.hover, 0.68)
                } else if included {
                    c.panel
                } else {
                    blend(c.panel, c.bg, 0.35)
                };
                p.rect_filled(r, 11., fill);
                if over || c.light {
                    p.rect_stroke(
                        r.shrink(0.5),
                        11.,
                        Stroke::new(
                            1_f32,
                            if over {
                                blend(fill, c.accent, 0.4)
                            } else {
                                blend(fill, c.line, 0.54)
                            },
                        ),
                    );
                }
                let at = r.left_center() + vec2(if small { 31. } else { 35. }, 0.);
                p.rect_filled(
                    Rect::from_center_size(at, Vec2::splat(if small { 36. } else { 41. })),
                    10.,
                    if included { c.selected } else { c.field },
                );
                browser.symbol(p, id, at, 23., if included { c.accent } else { c.sub });
                let left = at.x + if small { 29. } else { 34. };
                let right = r.right() - 15.;
                let btn = Rect::from_center_size(pos2(right - 43., r.center().y), vec2(86., 34.));
                let status = btn.left() - 18.;
                let max_desc = status - left - 85.;
                let desc = p.layout(
                    meta.desc.into(),
                    medium(if small { 12. } else { 13. }),
                    c.sub,
                    max_desc,
                );
                let start = r.center().y - (desc.size().y + 22.) * 0.5;
                p.text(
                    pos2(left, start + 9.),
                    Align2::LEFT_CENTER,
                    meta.name,
                    semibold(if small { 14. } else { 15. }),
                    if included {
                        c.ink
                    } else {
                        blend(c.ink, c.sub, 0.32)
                    },
                );
                p.galley(pos2(left, start + 22.), desc, c.sub);

                let label = p.text(
                    pos2(status, r.center().y),
                    Align2::RIGHT_CENTER,
                    if included { "Included" } else { "Removed" },
                    medium(if small { 11.5 } else { 12. }),
                    if included {
                        blend(c.green, c.sub, 0.32)
                    } else {
                        c.sub
                    },
                );
                let marker = label.left_center() - vec2(10., 0.);
                if included {
                    p.circle_filled(marker, 3., c.green);
                } else {
                    p.circle_stroke(marker, 3., Stroke::new(1.3_f32, c.sub));
                }
                let button = hit(ui, btn, meta.name).on_hover_text(if included {
                    "Exclude from gameplay, HUD and keybinds. Your settings are kept."
                } else {
                    "Bring this mod back with its saved settings."
                });
                winter::button(ui, &button, btn, 6.);
                let hovered = button.hovered() || button.has_focus();
                let fg = if included {
                    if hovered { c.red } else { c.ink }
                } else {
                    c.accent
                };
                let bg = if included {
                    if hovered {
                        blend(fill, c.red, 0.13)
                    } else {
                        c.surface
                    }
                } else if hovered {
                    blend(c.selected, c.accent, 0.15)
                } else {
                    c.selected
                };
                p.rect_filled(btn, 8., bg);
                if !hovered && included {
                    p.rect_stroke(btn, 8., Stroke::new(1_f32, blend(c.surface, c.line, 0.75)));
                }
                if button.has_focus() {
                    p.rect_stroke(btn, 8., Stroke::new(1_f32, c.accent));
                }
                p.text(
                    btn.center(),
                    Align2::CENTER_CENTER,
                    if included { "Remove" } else { "Restore" },
                    semibold(12.5),
                    fg,
                );
                if button.clicked() {
                    change = Some((id, included));
                }
            }
        });
        if let Some((id, remove)) = change {
            browser.change(&[id], remove);
        }
    }
}

#[cfg(windows)]
#[derive(Default)]
pub(super) struct RamDraft {
    dir: PathBuf,
    value: String,
    saved: String,
    installed: Option<u64>,
    load_error: Option<String>,
}

#[cfg(windows)]
impl RamDraft {
    pub(super) fn load(dir: &std::path::Path) -> Self {
        let mut draft = Self {
            dir: dir.into(),
            installed: valkyria_launcher::ram::physical_bytes(),
            ..Self::default()
        };
        draft.refresh();
        draft
    }

    pub(super) fn refresh(&mut self) {
        if self.value != self.saved { return; }
        match valkyria_launcher::ram::Limit::load(&self.dir) {
            Ok(limit) => {
                self.saved = limit.input();
                self.value.clone_from(&self.saved);
                self.load_error = None;
            }
            Err(error) => self.load_error = Some(error),
        }
    }

    fn save(&mut self) -> Result<(), String> {
        if self.value == self.saved && self.load_error.is_none() { return Ok(()); }
        let limit = valkyria_launcher::ram::Limit::parse(&self.value)?;
        limit.save(&self.dir)?;
        self.saved = limit.input();
        self.value.clone_from(&self.saved);
        self.load_error = None;
        Ok(())
    }

    fn row(&mut self, ui: &mut Ui, small: bool) {
        let invalid = valkyria_launcher::ram::Limit::parse(&self.value).err();
        let info = match self.installed {
            Some(bytes) => format!("{:.1} GB system RAM · Applies next launch", bytes as f64 / (1_u64<<30) as f64),
            None => "Applies on next launch".into(),
        };
        let message = if self.value == self.saved && self.load_error.is_some() {
            "Cannot read limit. Set a value or choose Auto."
        } else {
            invalid.as_deref().unwrap_or(&info)
        };
        setting(ui, small, "Memory", "Game RAM limit", message, |ui| {
            if button(ui, "Auto", false) {
                self.value = if self.load_error.is_some() { "Auto".to_owned() } else { String::new() };
            }
            ui.label(RichText::new("GB").font(semibold(13.)));
            ui.add(TextEdit::singleline(&mut self.value)
                .hint_text("Auto")
                .font(medium(14.))
                .margin(vec2(10., 8.))
                .desired_width(62.))
                .on_hover_text("Maximum game RAM in GB, e.g. 4 or 6.5. Low limits can cause stutter. Auto lets Windows manage memory.");
        });
    }
}

impl Desktop {
    pub(super) fn settings_page(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let layout = LayoutBox::new(w, h);
        let LayoutBox {
            left,
            top,
            side,
            x,
            w: width,
            bottom,
            small,
        } = layout;
        let c = palette(ui);
        let p = ui.painter().clone();
        let back_to = match self.settings_from {
            Page::Play => "Home",
            Page::Browse => "Mods",
            other => other.name(),
        };
        let back_y = if small { 80. } else { 89. };
        let back = box_at(left, back_y - 14., side, 28.);
        let resp = hit(ui, back, "settings-back");
        let hover = transition(ui.ctx(), resp.id, resp.hovered() || resp.has_focus(), 0.13);
        let ink = blend(c.sub, c.accent, hover);
        glyph(&p, "Back", back.left_center()+vec2(11.-2.*hover,0.), 15., ink);
        p.text(back.left_center()+vec2(25.,0.),Align2::LEFT_CENTER,format!("Back to {back_to}"),medium(13.),ink);
        if resp.clicked() {
            self.go(self.settings_from);
            return;
        }

        let mut y = back_y + if small { 31. } else { 42. };
        let step = if small { 35. } else { 43. };
        let mut reset = false;
        let section = ui.id().with("settings-enter");
        let now = ui.input(|i| i.time);
        use SettingsTab::*;
        for (group, tabs) in [
            ("LAUNCHER", &[(General, "Sliders", "Launcher settings"), (Appearance, "Scene", "Appearance"), (Storage, "Folder", "Storage")][..]),
            ("GAME", &[(Game, "Graphics", "Minecraft")][..]),
            ("ACCOUNT", &[(SignIn, "Lock", "Microsoft sign-in")][..]),
        ] {
            layout.caption(ui, group, y);
            y += 14.;
            for &(tab, icon, name) in tabs {
                if layout.side_item(ui, y, name, icon, None, self.settings_tab == tab) {
                    if self.settings_tab != tab {
                        ui.ctx().data_mut(|d| d.insert_temp(section, now));
                    }
                    self.settings_tab = tab;
                    self.settings_query.clear();
                    reset = true;
                }
                y += step;
            }
            if group == "GAME" {
                if layout.side_item(ui, y, "Game logs", "Logs", None, false) {
                    self.go(Page::Logs);
                    return;
                }
                y += step;
            }
            y += if small { 14. } else { 23. };
        }
        y -= if small { 14. } else { 23. };
        if layout.side_item(ui, y, "Manage accounts", "User", None, false) {
            if self.session.active().is_some() {self.go(Page::Accounts);} else {self.begin_login();}
            return;
        }

        let foot = pos2(left+10., bottom-34.);
        p.text(foot, Align2::LEFT_CENTER, "Muninn  ·  1.8.9", medium(12.), c.sub);
        #[cfg(windows)]
        if let Some(bytes) = self.ram.installed {
            p.text(foot+vec2(0.,20.),Align2::LEFT_CENTER,format!("{:.1} GB system RAM", bytes as f64 / 1073741824.),medium(12.),c.sub);
        }
        let title = match self.settings_tab {
            General => "Launcher settings",
            Appearance => "Appearance",
            Storage => "Storage",
            Game => "Minecraft settings",
            SignIn => "Microsoft sign-in",
        };
        reset |= layout.heading(ui, title, &mut self.settings_query, "Search settings");
        let text = self.settings_query.trim().to_lowercase();
        let matches = |tab, terms: &str| {
            if text.is_empty() {
                self.settings_tab == tab
            } else {
                text.split_whitespace().all(|word| terms.contains(word))
            }
        };
        let colors = matches(
            Appearance,
            "appearance launcher color theme system windows automatic системная violet light black dark white тема светлая темная чёрная черная",
        );
        let backdrop = matches(Appearance, "appearance background backdrop alpine mountains minimalist world scene горы фон минимализм мир");
        let snow = matches(
            Appearance,
            "appearance winter snowfall snow flakes buttons зима снег снегопад снежинки сугробы",
        );
        let holiday = matches(
            Appearance,
            "appearance new year holiday christmas winter background frost cabin lodge новый год ёлка елка фон зима домик",
        );
        let sync = matches(
            Appearance,
            "appearance sync match game scene background world мир сцена синхронизация фон как в игре",
        );
        let night = matches(
            Appearance,
            "appearance night background black sky moon stars ночь темно темный тёмный луна небо фон",
        );
        let skin = matches(Appearance, "appearance show player model use minecraft skin character скин");
        let legal = matches(General, "terms privacy policy eula agreement license data online launch counts stats usage условия конфиденциальность лицензия данные онлайн");
        let discord = matches(General, "discord rich presence rpc hypixel server game mode activity privacy дискорд статус активность сервер");
        let maximize = matches(General, "launcher general start maximized fullscreen window развернуть окно");
        let game_logs = matches(General, "system launcher open game logs on launch output logs логи при запуске");
        let minimize = matches(General, "system launcher while playing minimize on launch hide background taskbar свернуть запуск фон");
        let motion = matches(
            General,
            "appearance animated background launcher animation effects particles motion greeting анимация",
        );
        let renderer = matches(Game, "minecraft settings graphics renderer rendering backend graphics api wgpu auto metal directx direct3d dx12 vulkan fast рендер рендерер графика вулкан директ икс");
        let gpu = !cfg!(target_os = "macos") && matches(Game, "minecraft settings graphics video card adapter gpu vulkan amd radeon nvidia intel integrated discrete видеокарта графика встроенная");
        let weak_gpu = matches(
            Game,
            "minecraft settings lightweight graphics weak gpu / uma mode integrated igpu graphics blur anti-aliasing fps lighter rendering performance слабая видеокарта графика встроенная производительность",
        );
        let ram = cfg!(windows) && matches(Game, "minecraft game settings ram memory limit gb gigabytes system physical оперативная память озу лимит гб");
        let mem = matches(
            Game,
            "minecraft settings save video memory low memory mode память",
        );
        let jar = matches(
            Game,
            "minecraft settings client jar custom archive game auto-detect игра",
        );
        let storage = matches(
            Storage,
            "storage files game folder shader packs resource packs screenshots папка скриншоты шейдеры ресурспак",
        );
        let auth = matches(
            SignIn,
            "advanced microsoft sign-in account azure client id redirect login вход",
        );
        let area = Rect::from_min_max(
            pos2(x, top + if small { 53. } else { 65. }),
            pos2(x + width, bottom - 58.),
        );
        let elapsed = ui.ctx().data(|d| d.get_temp::<f64>(section)).map_or(1., |start| (now - start) as f32);
        let enter = if self.session.cfg.animate_background && self.preview.is_none() {
            1. - (1. - (elapsed / 0.18).clamp(0., 1.)).powi(3)
        } else { 1. };
        if enter < 1. {ui.ctx().request_repaint();}
        let mut content = ui.new_child(
            UiBuilder::new()
                .id_salt("launcher-preferences")
                .max_rect(area.translate(vec2(8. * (1.-enter),0.))),
        );
        content.set_opacity(0.55 + 0.45 * enter);
        content.set_clip_rect(content.clip_rect().intersect(area.expand2(vec2(3., 0.))));
        let mut scroll = ScrollArea::vertical()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .id_salt("settings-scroll")
            .auto_shrink([false, false]);
        if reset {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let mut choice = self.session.cfg.theme;
        let mut minimal = self.session.cfg.minimal_background;
        let defaults = LauncherConfig::default();
        let mut snowfall = self.session.cfg.snowfall;
        let mut holiday_background = self.session.cfg.holiday_background;
        let mut follow = self.session.cfg.match_game_scene;
        let mut night_background = self.session.cfg.night_background;
        let preview = self.preview.is_some();
        let session = &mut self.session;
        let draft = &mut self.draft;
        let scroll_end = scroll.show(&mut content, |ui| {
            ui.set_width(ui.available_width() - 12.);
            ui.spacing_mut().item_spacing.y = 6.;
            if maximize || motion {
                group_title(ui, "GENERAL", c);
                if maximize {
                    setting(ui, small, "Layout", "Start maximized",
                        "Open the launcher at full window size next time.",
                        |ui| setting_switch(ui, &mut draft.start_maximized, defaults.start_maximized));
                }
                if motion {
                    setting(ui, small, "Trend", "Motion effects",
                        "Animate the scenery, menus and buttons.",
                        |ui| setting_switch(ui, &mut draft.animate_background, defaults.animate_background));
                }
                if text.is_empty() {
                    setting(ui, small, "Snow", "Snowfall",
                        "Show snow on Home and the welcome screen.",
                        |ui| setting_switch(ui, &mut snowfall, defaults.snowfall));
                }
            }
            if colors || backdrop || skin || snow || holiday || sync || night {
                group_title(ui, "APPEARANCE", c);
                if colors {
                    let gap = 10.;
                    let width = (ui.available_width() - 3. * gap) / 4.;
                    let height = if small { 92. } else { 121. };
                    let (whole, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                    for (i, (theme, title)) in [
                        (Theme::System, "System"),
                        (Theme::Violet, "Violet"),
                        (Theme::Black, "Black"),
                        (Theme::Light, "Light"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let box_ = box_at(
                            whole.left() + i as f32 * (width + gap),
                            whole.top() + 2.,
                            width,
                            height - 4.,
                        );
                        if theme_tile(
                            ui,
                            box_,
                            title,
                            theme,
                            theme == session.cfg.theme,
                            self.scene.city.id(),
                            minimal,
                        ) {
                            choice = theme;
                        }
                    }
                }
                if backdrop || holiday || sync || night {
                    setting(ui, small, "Scene", "Home background",
                        if minimal { "Layered mountains and a changing sky." } else { "Show your Minecraft landscape." },
                        |ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(if small { 158. } else { 184. }, 35.), Sense::hover());
                            let p = ui.painter();
                            p.rect_filled(r, 10., c.field);
                            let width = (r.width() - 6.) * 0.5;
                            let t = transition(ui.ctx(), ui.id().with("world"), !minimal, 0.18);
                            p.rect_filled(box_at(r.left()+3.+width*t,r.top()+3.,width,r.height()-6.),8.,c.selected);
                            for (i, title) in ["Alpine", "World"].into_iter().enumerate() {
                                let rect = box_at(r.left()+3.+width*i as f32,r.top()+3.,width,r.height()-6.);
                                let response = hit(ui, rect, title);
                                let ink = if minimal == (i == 0) { c.accent } else if response.hovered() { c.ink } else { c.sub };
                                p.text(rect.center(), Align2::CENTER_CENTER, title, semibold(13.5), ink);
                                if response.has_focus() {p.rect_stroke(rect, 8., Stroke::new(1_f32, c.accent));}
                                if response.clicked() {minimal = i == 0;}
                            }
                        });
                }
                if snow {
                    setting(
                        ui,
                        small,
                        "Snow",
                        "Snowfall",
                        "Snow settles on buttons and scatters on click.",
                        |ui| setting_switch(ui, &mut snowfall, defaults.snowfall),
                    );
                }
                if !minimal && holiday && !follow {
                    setting(
                        ui,
                        small,
                        "Fir",
                        "Winter cabin",
                        "Switch between the cabin and the city.",
                        |ui| setting_switch(ui, &mut holiday_background, defaults.holiday_background),
                    );
                }
                if !minimal && (sync || ((holiday || night) && follow)) {
                    let description = if follow {
                        format!(
                            "Game menu · {} · Night {}",
                            self.scene.name,
                            if self.scene.night { "on" } else { "off" }
                        )
                    } else {
                        String::from("Use the same scene and lighting as the game.")
                    };
                    setting(
                        ui,
                        small,
                        "Scene",
                        "Match the game menu",
                        &description,
                        |ui| setting_switch(ui, &mut follow, defaults.match_game_scene),
                    );
                }
                if !minimal && night && !follow {
                    setting(
                        ui,
                        small,
                        "Star",
                        "Night",
                        "Show the scene in moonlight.",
                        |ui| setting_switch(ui, &mut night_background, defaults.night_background),
                    );
                }
                if skin {
                    setting(
                        ui, small, "User", "Show character",
                        "Show your character on Home and at sign-in.",
                        |ui| setting_switch(ui, &mut draft.show_character, defaults.show_character),
                    );
                }
                if skin && draft.show_character {
                    setting(
                        ui,
                        small,
                        "User",
                        "Use Minecraft skin",
                        "Turn off to show the VALK character.",
                        |ui| setting_switch(ui, &mut draft.use_player_skin, defaults.use_player_skin),
                    );
                }
            }
            if discord {
                group_title(ui, "DISCORD", c);
                setting(ui, small, "Chat", "Discord Rich Presence",
                    "Show launcher activity, game status and elapsed time on Discord.",
                    |ui| setting_switch(ui, &mut draft.discord_rpc, defaults.discord_rpc));
                setting(ui, small, "Eye", "Show Hypixel activity",
                    "Include Hypixel and the current game mode. Other servers stay private.",
                    |ui| {
                        ui.add_enabled_ui(draft.discord_rpc, |ui| {
                            setting_switch(ui, &mut draft.discord_hypixel, defaults.discord_hypixel);
                        });
                    });
            }
            if legal {
                group_title(ui, "PRIVACY", c);
                setting(ui, small, "Lock", "Terms & privacy", "Read the terms, license and privacy policy offline.", |ui| {
                    if button(ui, "Review", false) { self.review.open = true; }
                });
                setting(ui, small, "Statistics", "Share launch counts", "Send the app version and game launch outcome.", |ui| {
                    setting_switch(ui, &mut draft.share_launch_counts, defaults.share_launch_counts);
                });
                setting(ui, small, "User", "Include me in the online count", "Send one signal per minute without a player ID.", |ui| {
                    setting_switch(ui, &mut draft.share_online, defaults.share_online);
                });
            }
            if minimize || game_logs {
                group_title(ui, "WHILE PLAYING", c);
                if minimize {
                    setting(ui, small, "Graphics", "Minimize on launch",
                        "Send the launcher to the taskbar when Minecraft starts.",
                        |ui| setting_switch(ui, &mut draft.minimize_on_launch, defaults.minimize_on_launch));
                }
                if game_logs {
                    setting(ui, small, "Logs", "Open game logs",
                        "Switch to live logs when the game starts.",
                        |ui| setting_switch(ui, &mut draft.open_logs_on_launch, defaults.open_logs_on_launch));
                }
            }
            if renderer || gpu || weak_gpu || ram || mem || jar {
                group_title(ui, "MINECRAFT", c);
                if renderer {
                    setting(ui, small, "Cube", "Graphics renderer", draft.game_renderer.description(), |ui| {
                        gpu_picker::renderer(ui, &mut draft.game_renderer);
                    });
                }
                if gpu && draft.game_renderer.uses_vulkan_device() {
                    self.gpu_picker.update(&session.root, ui);
                    let detail = self.gpu_picker.description(&draft.vulkan_gpu);
                    setting(ui, small, "Graphics", "Graphics card", detail, |ui| {
                        self.gpu_picker.controls(ui, &mut draft.vulkan_gpu);
                    });
                } else if gpu {
                    setting(ui, small, "Graphics", "Graphics card", "Manual selection requires Vulkan.", |ui| {
                        ui.label(RichText::new("Auto").font(medium(13.)).color(c.sub));
                    });
                }
                #[cfg(windows)]
                if ram { self.ram.row(ui, small); }
                if weak_gpu {
                    setting(
                        ui,
                        small,
                        "Graphics",
                        "Lightweight graphics",
                        "Turn off blur and anti-aliasing to improve FPS.",
                        |ui| setting_switch(ui, &mut draft.weak_gpu_mode, defaults.weak_gpu_mode),
                    );
                }
                if mem {
                    setting(
                        ui,
                        small,
                        "Memory",
                        "Save video memory",
                        "Use smaller buffers on GPUs with limited VRAM.",
                        |ui| setting_switch(ui, &mut draft.low_memory_mode, defaults.low_memory_mode),
                    );
                }
                if jar {
                    setting(ui, small, "Cube", "Minecraft JAR", "Minecraft 1.8.9", |ui| {
                        if action(ui, "Auto-detect", false, Some("Search")) {
                            draft.client_jar.clear();
                        }
                        let available = ui.available_width().min(if small { 187. } else { 322. });
                        input(ui, &mut draft.client_jar, "Automatic", available);
                    });
                }
            }
            if storage {
                group_title(ui, "STORAGE", c);
                for (dir, icon, title) in [
                    ("", "Folder", "Game folder"),
                    ("resourcepacks", "Cube", "Resource packs"),
                    ("shaderpacks", "Scene", "Shader packs"),
                    ("screenshots", "Camera", "Screenshots"),
                ] {
                    let path = session.game_root.join(dir);
                    let count = if dir == "shaderpacks" && !preview {
                        format!("{} installed", count_shaderpacks(&session.game_root))
                    } else if dir.is_empty() {
                        "Minecraft 1.8.9".to_string()
                    } else {
                        format!(".minecraft/{dir}")
                    };
                    ui.push_id(dir, |ui| {
                        setting(ui, small, icon, title, &count, |ui| {
                            if action(ui, "Open", false, Some("Folder")) {
                                if let Err(e) = fs::create_dir_all(&path) {
                                    session.error(e.to_string());
                                } else {
                                    open_folder_in_explorer(&path);
                                }
                            }
                        })
                    });
                }
            }
            if auth {
                group_title(ui, "MICROSOFT SIGN-IN", c);
                setting(
                    ui,
                    small,
                    "Lock",
                    "Azure client ID",
                    "Leave blank for device sign-in.",
                    |ui| {
                        input(
                            ui,
                            &mut draft.azure_client_id,
                            "Default",
                            if small { 208. } else { 270. },
                        );
                    },
                );
            }
            if !(auth
                || renderer
                || gpu
                || weak_gpu
                || mem
                || jar
                || colors
                || backdrop
                || skin
                || motion
                || minimize
                || legal
                || discord
                || maximize
                || game_logs
                || ram
                || snow
                || holiday
                || sync
                || night
                || storage)
            {
                ui.painter().text(
                    area.center(),
                    Align2::CENTER_CENTER,
                    "No matching settings",
                    medium(16.),
                    c.sub,
                );
            }
        });
        // Fade clipped rows just above the fixed action strip.
        if scroll_end.inner_rect.height()
            < scroll_end.content_size.y - scroll_end.state.offset.y - 1.
        {
            let fade = Rect::from_min_max(
                pos2(area.left(), area.bottom() - 17.),
                area.right_bottom() + vec2(-10., 4.),
            );
            let mut mesh = Mesh::default();
            for point in [
                fade.left_top(),
                fade.right_top(),
                fade.left_bottom(),
                fade.right_bottom(),
            ] {
                mesh.colored_vertex(
                    point,
                    if point.y == fade.top() {
                        Color32::TRANSPARENT
                    } else {
                        c.bg
                    },
                );
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(1, 2, 3);
            p.add(Shape::mesh(mesh));
        }
        #[cfg(windows)]
        let ram_dirty = self.ram.value != self.ram.saved;
        #[cfg(not(windows))]
        let ram_dirty = false;
        let dirty = ram_dirty || draft.game_renderer != session.cfg.game_renderer
            || draft.vulkan_gpu != session.cfg.vulkan_gpu
            || draft.weak_gpu_mode != session.cfg.weak_gpu_mode
            || draft.low_memory_mode != session.cfg.low_memory_mode
            || draft.start_maximized != session.cfg.start_maximized
            || draft.open_logs_on_launch != session.cfg.open_logs_on_launch
            || draft.share_launch_counts != session.cfg.share_launch_counts
            || draft.share_online != session.cfg.share_online
            || draft.discord_rpc != session.cfg.discord_rpc
            || draft.discord_hypixel != session.cfg.discord_hypixel
            || draft.minimize_on_launch != session.cfg.minimize_on_launch
            || draft.animate_background != session.cfg.animate_background
            || draft.client_jar != session.cfg.client_jar
            || draft.show_character != session.cfg.show_character
            || draft.use_player_skin != session.cfg.use_player_skin
            || draft.azure_client_id != session.cfg.azure_client_id;
        p.hline(x..=x + width, bottom - 50., Stroke::new(1_f32, c.line));
        let mut bar = ui.new_child(
            UiBuilder::new()
                .id_salt("settings-actions")
                .max_rect(box_at(x, bottom - 40., width, 40.)),
        );
        bar.horizontal_centered(|ui| {
            if action(ui, "Save changes", true, Some("Check")) {
                #[cfg(windows)]
                if let Err(error) = valkyria_launcher::ram::Limit::parse(&self.ram.value) {
                    session.error(error);
                    return;
                }
                if !draft.client_jar.trim().is_empty()
                    && !session.root.join(draft.client_jar.trim()).is_file()
                {
                    session.error("The selected game archive does not exist.".into());
                } else {
                    let before = session.cfg.clone();
                    session.cfg.client_jar = draft.client_jar.trim().into();
                    session.cfg.azure_client_id = draft.azure_client_id.trim().into();
                    session.cfg.game_renderer = draft.game_renderer;
                    session.cfg.vulkan_gpu = draft.vulkan_gpu.clone();
                    session.cfg.weak_gpu_mode = draft.weak_gpu_mode;
                    session.cfg.low_memory_mode = draft.low_memory_mode;
                    session.cfg.start_maximized = draft.start_maximized;
                    session.cfg.open_logs_on_launch = draft.open_logs_on_launch;
                    session.cfg.share_launch_counts = draft.share_launch_counts;
                    session.cfg.share_online = draft.share_online;
                    session.cfg.discord_rpc = draft.discord_rpc;
                    session.cfg.discord_hypixel = draft.discord_hypixel;
                    session.cfg.minimize_on_launch = draft.minimize_on_launch;
                    session.cfg.animate_background = draft.animate_background;
                    session.cfg.show_character = draft.show_character;
                    session.cfg.use_player_skin = draft.use_player_skin;
                    if let Err(e) = session.save() {
                        session.cfg = before;
                        session.error(e);
                    } else {
                        if before.client_jar != session.cfg.client_jar {
                            session.ready = false;
                        }
                        *draft = session.cfg.clone();
                        #[cfg(windows)]
                        if ram_dirty {
                            if let Err(e) = self.ram.save() {
                                session.error(e);
                                return;
                            }
                        }
                        session.notify("Settings saved");
                    }
                }
            }
            if button(ui, "Discard", false) {
                *draft = session.cfg.clone();
                #[cfg(windows)]
                { self.ram.value.clone_from(&self.ram.saved); self.ram.refresh(); }
            }
            if dirty {
                hint(ui, "Unsaved changes");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if session.active().is_some()
                    && session.game.is_none()
                    && session.login.is_none()
                    && button(ui, "Verify files", false)
                {
                    session.prepare(false);
                }
            });
        });
        self.change_appearance(
            ui.ctx(),
            choice,
            snowfall,
            holiday_background,
            follow,
            night_background,
            minimal,
        );
    }
}

/// Keep the state label and restore action in fixed columns across sections.
fn setting_switch(ui: &mut Ui, value: &mut bool, default: bool) {
    let c = palette(ui);
    let changed = *value != default;
    let (reset, response) = ui.allocate_exact_size(Vec2::splat(25.), if changed {Sense::click()} else {Sense::hover()});
    let hot = transition(ui.ctx(), response.id, changed && (response.hovered() || response.has_focus()), 0.13);
    let ink = if changed {blend(c.sub,c.accent,hot)} else {c.sub.gamma_multiply(0.35)};
    ui.painter().rect_filled(reset, 7., c.accent.gamma_multiply(hot*0.13));
    glyph(ui.painter(), "Reset", reset.center(), 16., ink);
    if changed && response.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if default {"Reset to On"} else {"Reset to Off"}).clicked() {
        *value = default;
    }
    switch(ui, value);
    ui.label(RichText::new(if *value {"On"} else {"Off"}).font(medium(12.5)).color(c.sub));
}

fn setting(
    ui: &mut Ui,
    small: bool,
    icon: &str,
    name: &str,
    description: &str,
    controls: impl FnOnce(&mut Ui),
) {
    let c = palette(ui);
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if small { 62. } else { 68. }),
        Sense::hover(),
    );
    let p = ui.painter();
    let hot = transition(ui.ctx(), ui.id().with(("setting", name)), ui.rect_contains_pointer(r), 0.14);
    p.rect_filled(r, 12., blend(c.panel, c.hover, 0.57 * hot));
    if c.light {
        p.rect_stroke(
            r.shrink(0.5),
            11.,
            Stroke::new(1_f32, blend(c.panel, c.line, 0.54)),
        );
    }
    let at = r.left_center() + vec2(if small { 22. } else { 26. }, 0.);
    glyph(p, icon, at, 20., blend(c.sub, c.accent, 0.45 + hot * 0.55));
    let left = at.x + if small { 21. } else { 25. };
    p.text(
        pos2(left, at.y - 10.),
        Align2::LEFT_CENTER,
        name,
        semibold(if small {14.} else {15.5}),
        c.ink,
    );
    p.text(
        pos2(left, at.y + 11.),
        Align2::LEFT_CENTER,
        description,
        medium(if small { 12. } else { 13. }),
        c.sub,
    );
    let region = Rect::from_min_max(pos2(left + 120., r.top()), r.max - vec2(16., 0.));
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(name)
            .max_rect(region)
            .layout(Layout::right_to_left(Align::Center)),
    );
    controls(&mut child);
}

fn group_title(ui: &mut Ui, label: &str, c: Palette) {
    ui.add_space(5.);
    ui.label(RichText::new(label).font(semibold(11.5)).color(c.sub));
}
fn theme_tile(ui: &Ui, r: Rect, name: &str, theme: Theme, active: bool, city: TextureId, minimal: bool) -> bool {
    let b = hit(ui, r, name);
    let p = ui.painter();
    let c = palette(ui);
    let theme = theme.resolve(ui.ctx().system_theme());
    let tile = theme.colors();
    // Reuse the active landscape texture across all theme previews.
    let over = transition(ui.ctx(),b.id.with("hover"),b.hovered()||b.has_focus(),0.15);
    let r = r.translate(vec2(0., if b.is_pointer_button_down_on() { 1. } else { -2.*over }));
    p.rect_filled(r, 11., tile.panel);
    let view = Rect::from_min_max(r.min + vec2(7., 7.), r.max - vec2(7., 34.));
    let uv = landscape::cover(view, 16. / 9., vec2(0.65, 0.63), 1. + 0.045*over);
    let tint = match theme {
        Theme::Black => Color32::from_rgb(150, 152, 174),
        Theme::Violet | Theme::System => Color32::from_rgb(255, 234, 255),
        Theme::Light => Color32::WHITE,
    };
    if minimal {
        super::horizon::draw(&p.with_clip_rect(p.clip_rect().intersect(view)), view, 0., Vec2::ZERO, 0., tile.light);
    } else {
        Image::new((city, view.size()))
            .uv(uv)
            .tint(tint)
            .rounding(6.)
            .paint_at(ui, view);
    }
    // Match the top navigation and left-aligned Home action at thumbnail scale.
    let scale = (view.height() / 60.).clamp(0.65, 1.12);
    let mut veil = Mesh::default();
    for (i, (y, a)) in [(0., 135), (0.32, 0), (0.55, 0), (1., 235)].into_iter().enumerate() {
        let color = rgba(tile.bg.r(), tile.bg.g(), tile.bg.b(), a);
        for x in [view.left(), view.right()] {
            veil.colored_vertex(pos2(x, view.top() + y * view.height()), color);
        }
        if i > 0 {
            let k = (i as u32 - 1) * 2;
            veil.add_triangle(k, k + 1, k + 2);
            veil.add_triangle(k + 1, k + 2, k + 3);
        }
    }
    p.add(Shape::mesh(veil));
    if theme == Theme::Violet {
        p.rect_filled(view, 6., rgba(104, 62, 220, 32));
    }
    for offset in [-1., 0., 1.] {
        let c = view.center_top() + vec2(offset*14.*scale, 7.*scale);
        p.rect_filled(Rect::from_center_size(c, vec2(10., 2.) * scale), 1.,
            if offset == -1. { tile.accent } else { tile.sub });
    }
    let origin = view.left_center() + vec2(8., 0.);
    let launch = Rect::from_min_size(origin, vec2(31., 10.) * scale);
    p.rect_filled(launch, 3., if tile.light {tile.purple} else {tile.accent});
    glyph(p, "Play", launch.center(), 8. * scale, if tile.light {Color32::WHITE} else {tile.bg});
    let card_width = (view.width()-22.) * 0.5;
    for i in 0..2 {
        let x = view.left() + 6. + i as f32 * (card_width + 5.);
        let y = view.bottom() - 13. * scale;
        p.rect_filled(box_at(x,y,card_width,9.*scale), 2., tile.panel.gamma_multiply(0.88));
        if i == 0 { p.rect_stroke(box_at(x,y,card_width,9.*scale), 2., Stroke::new(1_f32,tile.accent)); }
    }
    p.text(
        r.left_bottom() + vec2(14., -17.),
        Align2::LEFT_CENTER,
        name,
        semibold(13.),
        tile.ink,
    );
    if active {
        let center = r.right_bottom() - vec2(20., 17.);
        p.circle_filled(center, 9., tile.purple);
        glyph(p, "Check", center, 12., Color32::WHITE);
    }
    p.rect_stroke(
        r,
        11.,
        Stroke::new(
            if active { 2_f32 } else { 1_f32 },
            if active || b.hovered() || b.has_focus() {
                c.accent
            } else {
                c.line
            },
        ),
    );
    b.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use valkyria_ui::overlay_state::{KeybindSlot, ModCategory, OverlayRuntime, OverlayStore};

    fn setup() -> (PathBuf, Context, Desktop) {
        let dir = std::env::temp_dir().join(format!(
            "valk-browser-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let ctx = Context::default();
        fonts(&ctx);
        let mut session = Session::new(dir.clone(), true);
        session.cfg.theme.install(&ctx);
        session.can_save = true;
        session.game_root = dir.clone();
        let app = Desktop {
            snow: Default::default(),
            browse: Browser::new(&ctx, dir.join("valk")),
            settings_query: String::new(),
            review: Default::default(),
            settings_tab: SettingsTab::General,
            gpu_picker: Default::default(),
            greeter: None,
            discord_icon: community::discord_icon(&ctx),
            preview_26: false,
            heads: Heads::default(),
            #[cfg(windows)]
            ram: RamDraft::load(&dir.join("valk")),
            draft: session.cfg.clone(),
            scene: landscape::Landscape::new(&ctx, true),
            session,
            query: String::new(),
            follow: true,
            log_level: None,
            page: Page::Browse,
            settings_from: Page::Play,
            login_from: Page::Welcome,
            login_preview: None,
            confirm: None,
            preview: None,
            frame: 0,
            settle: 0,
            phase: 1.,
            clock: 0.,
            stats: statistics::Chart::default(),
        };
        (dir, ctx, app)
    }

    fn frame(ctx: &Context, app: &mut Desktop, events: Vec<Event>) -> PlatformOutput {
        ctx.run(
            RawInput {
                screen_rect: Some(box_at(0., 0., 1180., 740.)),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::none())
                    .show(ctx, |ui| {
                        app.header(ui, 1180.);
                        if matches!(app.page, Page::Play | Page::Welcome | Page::SignIn | Page::Setup) {
                            app.landing(ui, 1180., 740.);
                        } else {
                            app.page(ui, 1180., 740.);
                        }
                        app.account_dismiss_layer(ui);
                    });
            },
        ).platform_output
    }

    fn click(ctx: &Context, app: &mut Desktop, x: f32, y: f32) -> PlatformOutput {
        let pos = pos2(x, y);
        frame(ctx, app, vec![Event::PointerMoved(pos)]);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(ctx, app, vec![button(true)]);
        frame(ctx, app, vec![button(false)])
    }

    #[test]
    fn community_links_open_in_the_browser_without_launching_or_signing_in() {
        let (root, ctx, mut app) = setup();
        app.go(Page::Welcome);
        assert!(frame(&ctx, &mut app, vec![]).open_url.is_none());
        let discord = click(&ctx, &mut app, 80., 700.).open_url.unwrap();
        assert_eq!(discord.url, "https://discord.gg/valkyria");
        assert!(discord.new_tab && app.session.login.is_none());

        app.session.profiles.push(Profile {
            id: "preview".into(), name: "Player".into(), expired: false,
        });
        app.session.cfg.active_account_id = Some("preview".into());
        app.session.cfg.animate_background = false;
        app.go(Page::Play);
        app.phase = 1.;
        frame(&ctx, &mut app, vec![]);
        assert_eq!(click(&ctx, &mut app, 90., 444.).open_url.unwrap().url, discord.url);
        assert_eq!(click(&ctx, &mut app, 250., 444.).open_url.unwrap().url, "https://valk.ing/");
        click(&ctx, &mut app, 974., 36.);
        frame(&ctx, &mut app, vec![]);
        assert_eq!(click(&ctx, &mut app, 888., 375.).open_url.unwrap().url, "https://valkclient.com/");
        assert!(!ctx.memory(|m| m.any_popup_open()));
        assert!(app.session.setup.is_none() && !app.session.launch_pending);
        assert_eq!(app.page, Page::Play);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn tabs_editions_and_launch_controls_work_with_a_signed_in_profile() {
        let (root, ctx, mut app) = setup();
        app.session.profiles.push(Profile {
            id: "preview".into(), name: "Player".into(), expired: false,
        });
        app.session.cfg.active_account_id = Some("preview".into());
        app.session.ready = true;
        app.session.cfg.animate_background = false;
        app.go(Page::Play);
        frame(&ctx, &mut app, vec![]);
        assert!(app.greeter.is_some());
        app.session.cfg.show_character = false;
        frame(&ctx, &mut app, vec![]);
        assert!(app.greeter.is_none());
        app.session.cfg.show_character = true;
        for (x, page) in [(483., Page::Browse), (584., Page::Statistics),
                          (790., Page::Logs), (696., Page::Settings), (394., Page::Play)] {
            click(&ctx, &mut app, x, 36.);
            assert_eq!(app.page, page);
        }
        click(&ctx, &mut app, 974., 36.);
        assert!(ctx.memory(|m| m.is_popup_open(Id::new("account-menu"))));
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 880., 106.);
        assert_eq!(app.page, Page::Accounts);
        assert!(!ctx.memory(|m| m.any_popup_open()));
        click(&ctx, &mut app, 394., 36.);
        assert_eq!(app.page, Page::Play);
        app.phase = 1.;
        click(&ctx, &mut app, 775., 610.);
        assert!(app.preview_26);
        click(&ctx, &mut app, 125., 384.);
        assert!(app.session.setup.is_none() && !app.session.launch_pending && app.session.notice.is_none());
        click(&ctx, &mut app, 260., 610.);
        assert!(!app.preview_26);
        click(&ctx, &mut app, 974., 36.);
        assert!(ctx.memory(|m| m.is_popup_open(Id::new("account-menu"))));
        click(&ctx, &mut app, 125., 384.);
        assert!(!ctx.memory(|m| m.is_popup_open(Id::new("account-menu"))));
        assert!(app.session.notice.is_none() && app.session.setup.is_none());
        click(&ctx, &mut app, 326., 384.);
        assert_eq!(app.page, Page::Settings);
        assert_eq!(app.settings_tab, SettingsTab::Game);
        click(&ctx, &mut app, 88., 89.);
        assert_eq!(app.page, Page::Play);
        app.go(Page::Statistics);
        app.go(Page::Settings);
        click(&ctx, &mut app, 88., 89.);
        assert_eq!(app.page, Page::Statistics);
        app.go(Page::Play);
        app.phase = 1.;
        app.session.launch_pending = true;
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 326., 384.);
        assert!(!app.session.launch_pending);
        assert_eq!(app.page, Page::Play);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn browse_clicks_remove_restore_and_confirm_bulk_actions() {
        let (root, ctx, mut app) = setup();
        let profile = root.join("valk/overlay_profiles.json");
        let mut store = OverlayStore::default();
        store.prefs.favorites.insert(ModId::Keystrokes);
        store.profile_mut().get_mut(ModId::Keystrokes).scale = 1.75;
        store
            .keybinds
            .mod_toggles
            .insert(ModId::Keystrokes, "KeyB".into());
        store.save_atomic(&profile).unwrap();
        let bytes = fs::read(&profile).unwrap();
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 1088., 260.);
        assert!(!app.browse.library.includes(ModId::Keystrokes));
        let mut game = OverlayRuntime::load(&profile);
        assert!(
            game.store
                .profiles
                .values()
                .all(|p| !p.get(ModId::Keystrokes).enabled)
        );
        assert!(!ModCategory::Favorites.matches(ModId::Keystrokes, &game, ""));
        assert!(!game.available_binding(KeybindSlot::ModToggle(ModId::Keystrokes)));
        game.handle_mod_shortcut("KeyB", "", 1.);
        assert!(!game.is_mod_active(ModId::Keystrokes, ""));
        click(&ctx, &mut app, 120., 234.);
        assert_eq!(app.browse.results(), vec![ModId::Keystrokes]);
        click(&ctx, &mut app, 1088., 260.);
        assert!(app.browse.library.includes(ModId::Keystrokes));
        let restored = OverlayRuntime::load(&profile);
        assert_eq!(restored.store.profile().get(ModId::Keystrokes).scale, 1.75);
        assert!(restored.is_mod_active(ModId::Keystrokes, ""));
        click(&ctx, &mut app, 123., 685.);
        assert_eq!(app.browse.confirm, Some(true));
        assert_eq!(app.browse.library.included_count(), ModId::ALL.len());
        click(&ctx, &mut app, 87., 683.);
        assert_eq!(app.browse.confirm, None);
        click(&ctx, &mut app, 123., 685.);
        click(&ctx, &mut app, 199., 683.);
        assert_eq!(app.browse.library.included_count(), 0);
        let game = OverlayRuntime::load(&profile);
        assert!(ModId::ALL.iter().all(|id| !game.is_mod_active(*id, "")));
        click(&ctx, &mut app, 120., 645.);
        click(&ctx, &mut app, 202., 683.);
        assert_eq!(app.browse.library.included_count(), ModId::ALL.len());
        assert_eq!(fs::read(&profile).unwrap(), bytes);
        fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn search_padding_focuses_input_and_clear_preserves_focus() {
        let (root, ctx, mut app) = setup();
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 880., 120.);
        frame(&ctx, &mut app, vec![Event::Text("cps".into())]);
        assert_eq!(app.browse.query, "cps");
        click(&ctx, &mut app, 1129., 121.);
        assert!(app.browse.query.is_empty());
        frame(&ctx, &mut app, vec![Event::Text("fps".into())]);
        assert_eq!(app.browse.query, "fps");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn filters_and_search_and_theme_persistence() {
        let (root, ctx, mut app) = setup();
        for (f, n) in [
            (Filter::Hud, 13),
            (Filter::Pvp, 19),
            (Filter::Visuals, 23),
            (Filter::Qol, 13),
        ] {
            app.browse.filter = f;
            assert_eq!(app.browse.results().len(), n);
        }
        app.browse.filter = Filter::All;
        click(&ctx, &mut app, 975., 120.);
        frame(&ctx, &mut app, vec![Event::Text("ЯРКОСТЬ".into())]);
        assert!(app.browse.results().contains(&ModId::Fullbright));
        assert!(!app.browse.results().contains(&ModId::Fps));
        assert!(app.browse.escape());
        app.settings_tab = SettingsTab::Appearance;
        app.go(Page::Settings);
        frame(&ctx, &mut app, vec![]);
        for (x, theme) in [(610., 227.), (1020., 227.), (810., 227.)]
            .into_iter()
            .zip([Theme::Violet, Theme::Light, Theme::Black])
        {
            click(&ctx, &mut app, x.0, x.1);
            assert_eq!(app.session.cfg.theme, theme);
            assert_eq!(LauncherConfig::load(&root).unwrap().theme, theme);
            assert_eq!(theme::current(&ctx), theme);
        }
        fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn snow_and_fair_save_without_changing_the_palette_or_unrelated_drafts() {
        let legacy: LauncherConfig =
            serde_json::from_str(r#"{"theme":"winter","low_memory_mode":true}"#).unwrap();
        assert_eq!(legacy.theme, Theme::Violet);
        assert!(legacy.snowfall && legacy.holiday_background && legacy.low_memory_mode);
        let (root, ctx, mut app) = setup();
        app.settings_tab = SettingsTab::Appearance;
        app.go(Page::Settings);
        app.draft.low_memory_mode = true;
        app.session.cfg.minimal_background = true;
        app.session.cfg.match_game_scene = false;
        frame(&ctx, &mut app, vec![]);
        assert!(app.session.cfg.minimal_background);
        click(&ctx, &mut app, 1060., 357.);
        assert!(!app.session.cfg.minimal_background);
        click(&ctx, &mut app, 1062., 431.);
        let first = LauncherConfig::load(&root).unwrap();
        assert!(!first.snowfall && first.holiday_background);
        click(&ctx, &mut app, 810., 227.);
        click(&ctx, &mut app, 1062., 505.);
        let second = LauncherConfig::load(&root).unwrap();
        assert_eq!(second.theme, Theme::Black);
        assert!(!second.snowfall && !second.holiday_background);
        click(&ctx, &mut app, 1062., 431.);
        let last = LauncherConfig::load(&root).unwrap();
        assert!(last.snowfall && !last.holiday_background);
        assert_eq!(last.theme, Theme::Black);
        assert!(!last.low_memory_mode && app.draft.low_memory_mode);
        fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn matching_does_not_replace_manual_background_or_snow() {
        let (root, ctx, mut app) = setup();
        app.settings_tab = SettingsTab::Appearance;
        app.go(Page::Settings);
        frame(&ctx, &mut app, vec![]);
        let fresh = LauncherConfig::load(&root).unwrap();
        assert!(!fresh.minimal_background && fresh.match_game_scene);
        app.scene.select(&ctx, &root, &fresh, None);
        assert_eq!(app.scene.name, "Frost");
        assert!(app.scene.night);
        click(&ctx, &mut app, 1062., 505.);
        let cfg = LauncherConfig::load(&root).unwrap();
        assert!(!cfg.match_game_scene && cfg.holiday_background && cfg.snowfall);
        click(&ctx, &mut app, 1062., 579.);
        let cfg = LauncherConfig::load(&root).unwrap();
        assert!(cfg.match_game_scene && cfg.holiday_background && cfg.snowfall);
        fs::remove_dir_all(&root).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn ram_entry_save_revert_and_auto_use_the_game_directory() {
        use valkyria_launcher::ram::Limit;
        let (root, ctx, mut app) = setup();
        app.go(Page::Settings);
        app.settings_query = "RAM".into();
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 960., 230.);
        frame(&ctx, &mut app, vec![Event::Text("1.5".into())]);
        assert_eq!(app.ram.value, "1.5");
        let dir = root.join("valk");
        assert_eq!(Limit::load(&dir).unwrap(), Limit::default());
        click(&ctx, &mut app, 372., 687.);
        assert_eq!(Limit::load(&dir).unwrap().input(), "1.5");
        app.ram.value = "0".into();
        click(&ctx, &mut app, 372., 687.);
        assert_eq!(Limit::load(&dir).unwrap().input(), "1.5");
        click(&ctx, &mut app, 485., 687.);
        assert_eq!(app.ram.value, "1.5");
        click(&ctx, &mut app, 1085., 230.);
        click(&ctx, &mut app, 372., 687.);
        assert_eq!(Limit::load(&dir).unwrap(), Limit::default());
        assert!(!app.session.cfg.low_memory_mode);
        Limit::parse("1.25").unwrap().save(&dir).unwrap();
        app.go(Page::Play);
        app.go(Page::Settings);
        assert_eq!(app.ram.value, "1.25");
        fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn sign_in_cancel_returns_to_the_account_picker_or_welcome() {
        let (root, ctx, mut app) = setup();
        app.session.profiles.push(Profile {
            id: "preview".into(), name: "Player".into(), expired: true,
        });
        for origin in [Page::Accounts, Page::Welcome] {
            app.go(origin);
            app.go(Page::SignIn);
            app.phase = 1.;
            app.login_preview = Some("DeviceCode");
            app.preview = Some(root.clone());
            app.session.launch_pending = true;
            frame(&ctx, &mut app, vec![]);
            click(&ctx, &mut app, 590., 547.);
            assert_eq!(app.page, origin);
            assert!(!app.session.launch_pending);
            assert!(app.session.active().is_none());
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn startup_and_logs_preferences_save_and_discard_independently() {
        let (root, ctx, mut app) = setup();
        app.go(Page::Settings);
        for (query, key) in [("maximized", 0), ("open logs", 1)] {
            app.settings_query = query.into();
            frame(&ctx, &mut app, vec![]);
            click(&ctx, &mut app, 1062., 230.);
            assert_eq!(app.draft.start_maximized, key == 0);
            assert_eq!(app.draft.open_logs_on_launch, key == 1);
            click(&ctx, &mut app, 485., 687.);
            assert!(!app.draft.start_maximized && !app.draft.open_logs_on_launch);
        }
        click(&ctx, &mut app, 1062., 230.);
        click(&ctx, &mut app, 372., 687.);
        let saved = LauncherConfig::load(&root).unwrap();
        assert!(saved.open_logs_on_launch && !saved.start_maximized && !saved.minimize_on_launch);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn discord_is_opt_in_and_hypixel_requires_separate_consent() {
        let (root, ctx, mut app) = setup();
        app.go(Page::Settings);
        app.settings_query = "discord".into();
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 1062., 304.);
        assert!(!app.draft.discord_hypixel && !app.draft.discord_rpc);
        click(&ctx, &mut app, 1062., 230.);
        assert!(app.draft.discord_rpc && !app.draft.discord_hypixel);
        click(&ctx, &mut app, 1062., 304.);
        assert!(app.draft.discord_hypixel && !app.session.cfg.discord_rpc);
        click(&ctx, &mut app, 372., 687.);
        let saved = LauncherConfig::load(&root).unwrap();
        assert!(saved.discord_rpc && saved.discord_hypixel);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn minimize_on_launch_is_opt_in_and_resettable() {
        let (root, ctx, mut app) = setup();
        app.go(Page::Settings);
        app.settings_query = "minimize".into();
        assert!(!app.session.cfg.minimize_on_launch);
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 1062., 230.);
        assert!(app.draft.minimize_on_launch);
        assert!(!app.session.cfg.minimize_on_launch);
        click(&ctx, &mut app, 372., 687.);
        assert!(LauncherConfig::load(&root).unwrap().minimize_on_launch);
        click(&ctx, &mut app, 1106., 230.);
        assert!(!app.draft.minimize_on_launch);
        click(&ctx, &mut app, 372., 687.);
        assert!(!LauncherConfig::load(&root).unwrap().minimize_on_launch);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn weak_gpu_search_and_save_leave_adapter_and_memory_settings_alone() {
        let (root, ctx, mut app) = setup();
        app.go(Page::Settings);
        app.settings_query = "UMA".into();
        frame(&ctx, &mut app, vec![]);
        assert!(!app.draft.weak_gpu_mode);
        for enabled in [true, false] {
            click(&ctx, &mut app, 1062., 230.);
            assert_eq!(app.draft.weak_gpu_mode, enabled);
            assert_ne!(app.session.cfg.weak_gpu_mode, enabled);
            click(&ctx, &mut app, 372., 687.);
            let saved = LauncherConfig::load(&root).unwrap();
            assert_eq!(saved.weak_gpu_mode, enabled);
            assert!(!saved.low_memory_mode);
            assert!(saved.vulkan_gpu.is_empty());
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn renderer_picker_saves_directx_without_losing_vulkan_selection() {
        let (root, ctx, mut app) = setup();
        app.go(Page::Settings);
        app.settings_query = "renderer".into();
        app.draft.vulkan_gpu = "selected-card".into();
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 970., 230.);
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 950., 337.);
        assert_eq!(app.draft.game_renderer, GameRenderer::Dx12);
        assert_eq!(app.session.cfg.game_renderer, GameRenderer::VulkanFast);
        click(&ctx, &mut app, 372., 687.);
        let cfg = LauncherConfig::load(&root).unwrap();
        assert_eq!(cfg.game_renderer, GameRenderer::Dx12);
        assert_eq!(cfg.vulkan_gpu, "selected-card");
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn gpu_picker_saves_the_adapter_and_can_return_to_auto() {
        let (root, ctx, mut app) = setup();
        app.go(Page::Settings);
        app.settings_tab = SettingsTab::Game;
        app.settings_query = "adapter".into();
        #[cfg(target_os = "linux")]
        { app.draft.game_renderer = GameRenderer::Vulkan; }
        app.gpu_picker = gpu_picker::Picker::Ready(vec![
            valkyria_core::gpu::Adapter {
                id: "nvidia".into(), name: "NVIDIA GeForce RTX 5080".into(), integrated: false,
            },
            valkyria_core::gpu::Adapter {
                id: "amd".into(), name: "AMD Radeon(TM) Graphics".into(), integrated: true,
            },
        ]);
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 970., 230.);
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 950., 337.);
        assert_eq!(app.draft.vulkan_gpu, "amd");
        assert!(app.session.cfg.vulkan_gpu.is_empty());
        click(&ctx, &mut app, 372., 687.);
        assert_eq!(LauncherConfig::load(&root).unwrap().vulkan_gpu, "amd");
        click(&ctx, &mut app, 970., 230.);
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 950., 269.);
        assert!(app.draft.vulkan_gpu.is_empty());
        click(&ctx, &mut app, 372., 687.);
        assert!(LauncherConfig::load(&root).unwrap().vulkan_gpu.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn launcher_night_follows_game_only_when_linked() {
        let (root, ctx, mut app) = setup();
        app.go(Page::Settings);
        app.settings_query = "night".into();
        app.session.cfg.match_game_scene = false;
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, 1062., 303.);
        let cfg = LauncherConfig::load(&root).unwrap();
        assert!(cfg.night_background);
        let mut linked = cfg.clone();
        linked.match_game_scene = true;
        fs::create_dir_all(root.join("valk")).unwrap();
        fs::write(root.join("valk/menu_scene.txt"), "Nightfall").unwrap();
        fs::write(root.join("valk/menu_appearance.json"), r#"{"night":false}"#).unwrap();
        app.scene.select(&ctx, &root, &linked, None);
        assert_eq!(app.scene.name, "Lake");
        assert!(!app.scene.night);
        app.scene.select(&ctx, &root, &cfg, None);
        assert!(app.scene.night);
        fs::write(root.join("valk/menu_appearance.json"), r#"{"night":true}"#).unwrap();
        app.scene.select(&ctx, &root, &linked, None);
        assert!(app.scene.night);
        fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn simultaneous_windows_merge_edits_and_broken_files_are_not_overwritten() {
        let (root, _, mut app) = setup();
        let mut other = ModLibrary::default();
        other.update(&app.browse.dir, &[ModId::Zoom], true).unwrap();
        app.browse.change(&[ModId::Cps], true);
        assert_eq!(app.browse.library.included_count(), ModId::ALL.len() - 2);
        let file = app.browse.dir.join(ModLibrary::FILE);
        fs::write(&file, b"{broken").unwrap();
        app.browse.change(&ModId::ALL, false);
        assert!(app.browse.error.is_some());
        assert_eq!(fs::read(&file).unwrap(), b"{broken");
        fs::remove_dir_all(&root).unwrap();
    }
}
