//! Soft Flat mod browser. The menu owns only the selection and layout;
//! all changes go through the same actions as the HUD and full settings pages.
use super::{
    icons::{self, IconKind, draw_icon},
    motion::alpha,
    *,
};
use crate::modern_font::{PINNED_MODERN_FONT_ATLAS_KEY, wordmark_uv};
use crate::overlay_state::{config::ReticleOptions, pretty_key_name, rgb_u8};
use NativeAction::*;
#[path = "controls.rs"]
pub(super) mod controls;

pub const NATIVE_SCENES: [u64; 4] = [
    u64::from_be_bytes(*b"VlkDusk0"),
    u64::from_be_bytes(*b"VlkSnow1"),
    u64::from_be_bytes(*b"VlkNite2"),
    u64::from_be_bytes(*b"VlkLake3"),
];
const PALETTE: [[u8; 3]; 6] = [
    [123, 228, 193],
    [155, 182, 255],
    [188, 159, 255],
    [253, 153, 181],
    [255, 184, 113],
    [255, 255, 255],
];
type Ink = [f32; 4];
const H: f32 = 704.;
const RAIL: f32 = 108.;
const LIST: f32 = 375.;
const ROWS: usize = 9;
const BASE: Ink = [0.107, 0.118, 0.145, 1.];
const BLACK: Ink = [0.061, 0.070, 0.089, 1.];
const PLATE: Ink = [0.145, 0.158, 0.193, 1.];
const HOVER: Ink = [0.205, 0.222, 0.262, 1.];
const TRACK: Ink = [0.275, 0.298, 0.35, 1.];
const PAPER: Ink = [0.919, 0.932, 0.958, 1.];
const GREY: Ink = [0.665, 0.701, 0.765, 1.];
const EDGE: Ink = [0.205, 0.219, 0.257, 1.];

#[derive(Debug, Clone, Copy)]
pub enum NativeAction {
    Catalog(bool),
    SoftFlat,
    Choose(ModId),
    Scene(u8),
    Prev,
    Next,
}

pub(super) fn library(rt: &OverlayRuntime) -> bool {
    rt.store.prefs.native_menu
        && rt.mode == OverlayMode::Menu
        && rt.page == OverlayPage::Mods
        && rt.active_mod_settings.is_none()
}
fn has_preview(id: ModId) -> bool {
    id.meta().is_hud || id == ModId::Crosshair
}

/// Share the preview policy with the texture uploader in the game client.
pub fn native_preview_scene(rt: &OverlayRuntime) -> Option<usize> {
    (library(rt) && has_preview(rt.native_selected) && rt.store.prefs.native_preview)
        .then_some(rt.store.prefs.native_scene.min(3) as usize)
}

pub(super) fn apply(a: NativeAction, r: &mut OverlayRuntime, t: f64) {
    let p = &mut r.store.prefs;
    match a {
        SoftFlat | Catalog(_) => {
            p.native_menu = matches!(a, SoftFlat);
            if let Catalog(glass) = a {
                p.glass_menu = glass;
            }
            p.menu_style = crate::overlay_state::MenuStyle::Modern;
            p.tabbed_menu = false;
            r.scroll_y = 0.;
            r.grid_return_y = 0.;
            r.search_focused = false;
            r.dragging_glass = false;
            r.keyboard_mod = None;
        }
        Choose(id) => {
            r.native_selected = id;
            r.invalidate();
            return;
        }
        Scene(i) => p.native_scene = i.min(3),
        Prev => p.native_scene = (p.native_scene + 3) % 4,
        Next => p.native_scene = (p.native_scene + 1) % 4,
    }
    r.mark_changed(t);
}
fn results(rt: &OverlayRuntime, host: &str) -> Vec<ModId> {
    let query = rt.search_query.trim().to_lowercase();
    menu::ordered_mods(rt, rt.category, &query, host)
}
pub(super) fn wheel(rt: &mut OverlayRuntime, ui: &OverlayUiState, input: &OverlayInput) -> bool {
    let Some([x, y, w, h]) = ui.scroll_area else {
        return false;
    };
    if input.scroll_delta == 0
        || input.ctrl_down
        || input.mouse_x < x
        || input.mouse_x > x + w
        || input.mouse_y < y
        || input.mouse_y > y + h
    {
        return false;
    }
    rt.scroll_y =
        (rt.scroll_y - input.scroll_delta as f32 * h / ROWS as f32).clamp(0., ui.max_scroll_y);
    rt.keyboard_mod = None;
    rt.invalidate();
    true
}
pub(super) fn keys(
    rt: &mut OverlayRuntime,
    _ui: &OverlayUiState,
    input: &OverlayInput,
    host: &str,
) -> bool {
    if input.ctrl_down {
        return false;
    }
    let key = input.last_pressed_key.unwrap_or("");
    if rt.search_focused && !matches!(key, "ArrowDown" | "ArrowUp") {
        return false;
    }
    if !matches!(
        key,
        "ArrowDown" | "ArrowUp" | "KeyF" | "KeyR" | "Enter" | "NumpadEnter" | "Slash"
    ) && !input.enter_pressed
    {
        return false;
    }
    if key == "Slash" {
        rt.search_focused = true;
        rt.invalidate();
        return true;
    }
    let mods = results(rt, host);
    if mods.is_empty() {
        return false;
    }
    let idx = mods
        .iter()
        .position(|m| *m == rt.native_selected)
        .unwrap_or(0);
    let id = mods[idx];
    rt.search_focused = false;
    match key {
        "ArrowDown" | "ArrowUp" => {
            let next = if key == "ArrowDown" {
                (idx + 1).min(mods.len() - 1)
            } else {
                idx.saturating_sub(1)
            };
            rt.native_selected = mods[next];
            rt.keyboard_mod = Some(mods[next]);
            rt.invalidate();
        }
        "KeyF" => actions::apply(
            HitAction::ToggleFavorite(id),
            rt,
            input,
            host,
            &mut Default::default(),
        ),
        "KeyR" => actions::apply(
            HitAction::ResetMod(id),
            rt,
            input,
            host,
            &mut Default::default(),
        ),
        _ => rt.toggle_mod(id, host, input.now_secs),
    }
    true
}

#[derive(Clone, Copy)]
pub(super) struct Theme {
    pub(super) base: Ink,
    pub(super) card: Ink,
    pub(super) sidebar: Ink,
    list: Ink,
    hover: Ink,
}

impl Theme {
    pub(super) fn new(rt: &OverlayRuntime) -> Self {
        // Preserve the selected hue but keep light labels readable on bright custom fills.
        let surface = |target| {
            let [r, g, b, _] = rgb_u8(widgets::theme_rgb(rt, target), 1.);
            if rt.store.prefs.light_menu() {
                let v=0.299*r+0.587*g+0.114*b;
                return motion::mix([r,g,b,1.],WHITE,(0.79-v).max(0.)/(1.-v).max(0.01));
            }
            let scale = 0.32 / (0.299 * r + 0.587 * g + 0.114 * b).max(0.32);
            [r * scale, g * scale, b * scale, 1.]
        };
        let base = surface(ColorTarget::MenuBackground);
        let card = surface(ColorTarget::CardBackground);
        let sidebar = surface(ColorTarget::Sidebar);
        Self {
            base,
            card,
            sidebar,
            list: motion::mix(base, card, 0.42),
            hover: motion::mix(card, if rt.store.prefs.light_menu(){BLACK}else{WHITE}, 0.11),
        }
    }
}

struct Draw<'a, 'b> {
    c: &'a mut Canvas<'b>,
    ui: &'a mut OverlayUiState,
    s: f32,
    mouse: [f32; 2],
    accent: Ink,
    theme: Theme,
    selected_level: Option<f32>,
}
impl Draw<'_, '_> {
    fn area(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        [x * self.s, y * self.s, w * self.s, h * self.s]
    }
    fn hit(&mut self, box_: [f32; 4], action: HitAction) -> bool {
        let [x, y, w, h] = self.area(box_);
        let hit = HitRegion { x, y, w, h, action };
        let hot = hit.contains(self.mouse[0], self.mouse[1]);
        self.ui.hits.push(hit);
        hot
    }
    fn rect(&mut self, r: [f32; 4], color: Ink) {
        let color = if self.c.light && color==EDGE {crate::menus::TitleTheme::Light.colors().border} else {color};
        let [x, y, w, h] = self.area(r);
        self.c.push_solid(|d| d.push_rect(x, y, w, h, color));
    }
    fn text(
        &mut self,
        x: f32,
        y: f32,
        size: f32,
        max: f32,
        bold: bool,
        label: &str,
        col: Ink,
    ) -> f32 {
        let px = size * self.s;
        let px = px * (max * self.s / self.c.measure(px, bold, true, label).max(1.)).min(1.);
        self.c.text(
            x * self.s,
            y * self.s - px * 0.5,
            px,
            bold,
            true,
            label,
            col,
            false,
        ) / self.s
    }
    fn middle(&mut self, r: [f32; 4], size: f32, label: &str, col: Ink) {
        let [x, y, w, h] = self.area(r);
        let px = size * self.s;
        let px = px * ((w - 4. * self.s) / self.c.measure(px, true, true, label).max(1.)).min(1.);
        self.c
            .text_centered_in(x, y, w, h, px, true, true, label, col, false);
    }
    fn icon(&mut self, k: IconKind, x: f32, y: f32, size: f32, color: Ink) {
        draw_icon(self.c, k, x * self.s, y * self.s, size * self.s, color);
    }

    fn panel(&mut self, r: [f32; 4], radius: f32, color: Ink) {
        let color=if self.c.light && [BLACK,BASE,PLATE,HOVER].contains(&color){
            motion::mix(self.theme.base,self.accent,if color==HOVER {0.15}else{0.06})
        } else {color};
        let [x, y, w, h] = self.area(r);
        let radius = radius * self.s;
        self.c
            .push_solid(|d| d.push_rounded_rect(x, y, w, h, radius, color));
    }

    fn circle(&mut self, x: f32, y: f32, r: f32, color: Ink) {
        let s = self.s;
        self.c
            .push_solid(|d| d.push_circle(x * s, y * s, r * s, color));
    }
    fn button(&mut self, r: [f32; 4], label: &str, action: HitAction) {
        let over = self.hit(r, action);
        self.panel(r, 8., if over { HOVER } else { PLATE });
        self.middle(r, 14.4, label, if over { WHITE } else { PAPER });
    }
    fn switch(&mut self, x: f32, y: f32, size: f32, t: f32, hot: bool) {
        let center = [(x + size * 0.91) * self.s, y * self.s];
        widgets::switch(self.c, center, size * self.s, t, self.accent, hot as u8 as f32);
    }
    fn shell(
        &mut self,
        r: &OverlayRuntime,
        tel: &OverlayTelemetry,
        [x, y, w, h]: [f32; 4],
        rail: f32,
        dp: f32,
    ) {
        let [a, b, ww, hh] = self.area([x, y, w, h]);
        let radius = 22. * self.s;
        self.c.shadow([a, b, ww, hh], radius, 28. * self.s, 0.35);
        let theme = self.theme;
        let width = rail * self.s;
        self.c.push_solid(|d| {
            d.push_rounded_rect(a, b, ww, hh, radius, theme.base);
            d.push_rounded_rect_corners(
                a,
                b,
                width,
                hh,
                radius,
                true,
                false,
                false,
                true,
                theme.sidebar,
            );
        });
        if r.store.prefs.wide_sidebar() {
            let inset = (MENU_PAD * dp).round();
            catalog::sidebar(
                self.c,
                r,
                self.ui,
                tel,
                r.page,
                [a + inset, b + inset - (10. * dp).round()],
                self.mouse,
                dp,
                false,
            );
        } else {
            self.rail(r, tel, x, y, h);
        }
    }

    fn rail(&mut self, r: &OverlayRuntime, tel: &OverlayTelemetry, x: f32, y: f32, h: f32) {
        let s = self.s;
        let icons = r.store.prefs.sidebar_layout == crate::overlay_state::SidebarLayout::Icons;
        let rail = rail_width(r, H);
        if self.c.modern_font.is_some() {
            let (cx, cy) = (x + rail * 0.5, y + 41.);
            let half = if icons { 23. } else { 34. };
            self.c
                .current_list_mut(ScreenTexture::DynamicUiIcon(PINNED_MODERN_FONT_ATLAS_KEY))
                .push_textured_rect(
                    (cx - half) * s,
                    (cy - half * 0.206) * s,
                    2. * half * s,
                    half * 0.412 * s,
                    wordmark_uv(),
                    if self.theme.base[0]>0.75 {self.accent} else {WHITE},
                );
        } else {
            self.middle([x, y + 20., rail, 42.], 18., "VALK", WHITE);
        }
        let cx = x + rail * 0.5;
        for (i, (label, kind, page)) in [
            ("Mods", IconKind::Grid, Some(OverlayPage::Mods)),
            ("HUD", IconKind::Layout, None),
            ("Profiles", IconKind::User, Some(OverlayPage::Profiles)),
            ("Keybinds", IconKind::Keyboard, Some(OverlayPage::Keybinds)),
            ("Preferences", IconKind::Gear, Some(OverlayPage::Preferences)),
        ]
        .into_iter()
        .enumerate()
        {
            let top = y + 86. + i as f32 * 78.;
            let bounds = if icons {
                [x + 9., top, rail - 18., 52.]
            } else {
                [x + 10., top, rail - 20., 68.]
            };
            let hot = self.hit(
                bounds,
                page.map_or(HitAction::EnterEditor, HitAction::NavPage),
            );
            let active = page == Some(r.page);
            if active || hot {
                self.panel(
                    bounds,
                    13.,
                    if active {
                        motion::mix(self.theme.sidebar, self.accent, 0.19)
                    } else {
                        PLATE
                    },
                );
            }
            let ink = if active {
                self.accent
            } else if hot {
                WHITE
            } else {
                GREY
            };
            self.icon(kind, cx, top + if icons { 26. } else { 23. }, 23., ink);
            if !icons {
                self.middle([x + 13., top + 38., rail - 26., 20.], 13., label, ink);
            }
        }

        let bot = y + h;
        let hot = self.hit(
            [x + 6., bot - 94., rail - 12., 83.],
            HitAction::NavPage(OverlayPage::Profiles),
        );
        self.panel(
            [cx - 22., bot - 83., 44., 44.],
            10.,
            if hot { HOVER } else { PLATE },
        );
        if let Some(key) = tel.profile_skin {
            let d = self.c.current_list_mut(ScreenTexture::DynamicUiIcon(key));
            for u in [8., 40.] {
                d.push_textured_rect(
                    (cx - 17.) * s,
                    (bot - 78.) * s,
                    34. * s,
                    34. * s,
                    [u / 64., 8. / 64., (u + 8.) / 64., 16. / 64.],
                    WHITE,
                );
            }
        } else {
            self.icon(IconKind::User, cx, bot - 61., 23., GREY);
        }
        let mut name = r.store.active_profile.as_str();
        if name.chars().count() > 13 {
            name = &name[..name.char_indices().nth(12).unwrap().0];
        }
        self.middle(
            [x + 6., bot - 35., rail - 12., 21.],
            13.,
            name,
            if hot { self.accent } else { GREY },
        );
    }
    fn footer(&mut self, r: &OverlayRuntime, [x, y, w, h]: [f32; 4], rail: f32) {
        let fy = y + h - 29.;
        self.rect([x + rail, y + h - 58., w - rail, 1.], EDGE);
        let mut xx = x + rail + 26.;
        let hints: &[(&str, &str)] = if library(r) {
            &[
                ("Ctrl K", "Поиск"),
                ("Enter", "Переключить"),
                ("F", "Избранное"),
                ("R", "Сброс мода"),
            ]
        } else {
            &[("Esc", "Назад")]
        };
        for &(key, title) in hints {
            let kw = if key.len() > 3 {
                53.
            } else if key.len() > 1 {
                36.
            } else {
                24.
            };
            self.panel([xx, fy - 12., kw, 24.], 6., PLATE);
            self.middle([xx, fy - 12., kw, 24.], 12.4, key, PAPER);
            xx += kw + 8.;
            xx += self.text(xx, fy, 13.4, 118., false, title, GREY) + 23.;
        }
    }
}

pub(super) fn rail_width(rt: &OverlayRuntime, height: f32) -> f32 {
    let width = if rt.store.prefs.sidebar_layout == crate::overlay_state::SidebarLayout::Icons {
        70.
    } else {
        RAIL
    };
    width * height / H
}

pub(super) fn catalog_rail(
    c: &mut Canvas<'_>,
    ui: &mut OverlayUiState,
    rt: &OverlayRuntime,
    tel: &OverlayTelemetry,
    [x, y, _, h]: [f32; 4],
    mouse: [f32; 2],
) {
    let s = h / H;
    let mut draw = Draw {
        c,
        ui,
        mouse,
        s,
        accent: catalog::accent(rt),
        theme: Theme::new(rt),
        selected_level: None,
    };
    draw.rail(rt, tel, x / s, y / s, H);
}

/// Fixed bottom row shared by the three Preferences layouts.
/// The right edge stays anchored when switching between wide and narrow sidebars.
pub(super) fn appearance(
    c: &mut Canvas<'_>,
    ui: &mut OverlayUiState,
    rt: &OverlayRuntime,
    [left, right, bottom]: [f32; 3],
    mouse: [f32; 2],
    s: f32,
) {
    let prefs = &rt.store.prefs;
    let accent = if prefs.native_menu {
        accent(rt, 1.)
    } else {
        catalog::accent(rt)
    };
    let mut d = Draw {
        c,
        ui,
        mouse,
        s,
        accent,
        theme: Theme::new(rt),
        selected_level: None,
    };
    let mid = bottom / s - 31.;
    let start = left / s;
    let width = (right - left) / s;
    let x = right / s - 332.;
    if prefs.native_menu {
        d.panel([start, mid - 31., width, 62.], 12., d.theme.card);
    } else {
        d.c.panel(
            [left, bottom - 62. * s, right - left, 62. * s],
            12. * s,
            s,
            RAISE,
            alpha(INK, 0.075),
        );
    }
    let glass = d.c.glass;
    let (label, toggle_x) = if glass {
        ("Backdrop blur", start + 152.)
    } else if prefs.native_menu || prefs.catalog_layout() {
        ("Dim the menu backdrop", start + 239.)
    } else {
        ("Dim and blur the menu backdrop", start + 286.)
    };
    let hot = d.hit(
        [start + 6., mid - 23., toggle_x - start + 46., 46.],
        HitAction::TogglePref(PrefField::DimBackdrop),
    );
    d.text(
        start + 18.,
        mid,
        15.,
        toggle_x - start - 28.,
        true,
        label,
        if hot { WHITE } else { PAPER },
    );
    let level =
        d.ui.motion
            .preference_switch(PrefField::DimBackdrop, prefs.dim_backdrop);
    d.switch(toggle_x, mid, 22., level, hot);
    if glass {
        let sep = toggle_x + 61.;
        d.rect([sep, mid - 13., 1., 26.], alpha(INK, 0.13));
        let a = sep + 94.;
        let b = x - 89.;
        let value = prefs.glass_opacity;
        let end = a + (b - a) * ((value as f32 - 34.) / 58.).clamp(0., 1.);
        let hot = d.hit([a, mid - 20., b - a, 40.], HitAction::GlassOpacity);
        d.text(sep + 19., mid, 15., 64., true, "Opacity", PAPER);
        d.panel([a, mid - 2., b - a, 4.], 2., alpha(if d.c.light { accent } else { WHITE }, 0.2));
        if end > a {
            d.panel([a, mid - 2., end - a, 4.], 2., accent);
        }
        if hot {
            d.circle(end, mid, 12., alpha(accent, 0.18));
        }
        d.circle(end, mid, 6.5, accent);
        d.middle(
            [b + 10., mid - 16., 54., 32.],
            14.,
            &format!("{value}%"),
            accent,
        );
        d.rect([x - 15., mid - 13., 1., 26.], alpha(INK, 0.13));
    }
    d.panel([x, mid - 21., 320., 42.], 11., BLACK);
    let selected = if prefs.native_menu { 2 } else { usize::from(!prefs.glass_menu) };
    let position = d.ui.motion.surface_position(selected);
    let selected_fill = motion::mix(if d.c.light { d.theme.card } else { PLATE }, accent, 0.22);
    d.panel([x + 5. + position * 104., mid - 17., 102., 34.], 8., selected_fill);
    for (i, (label, action)) in [
        ("Glass", Catalog(true)),
        ("Matte", Catalog(false)),
        ("Soft Flat", SoftFlat),
    ]
    .into_iter()
    .enumerate()
    {
        let pos = [x + 5. + i as f32 * 104., mid - 17., 102., 34.];
        let hot = d.hit(pos, HitAction::Native(action));
        let active = i == selected;
        if hot && !active {
            d.panel(pos, 8., alpha(accent, 0.09));
        }
        d.middle(
            pos,
            14.,
            label,
            if active {
                accent
            } else if hot {
                WHITE
            } else {
                GREY
            },
        );
    }
}
impl Draw<'_, '_> {
    fn list(
        &mut self,
        rt: &mut OverlayRuntime,
        tel: &OverlayTelemetry,
        [x, y, w, h]: [f32; 4],
    ) -> Option<ModId> {
        let mods = results(rt, &tel.server_host);
        let count = menu::filtered_mods(rt, ModCategory::Enabled, "", &tel.server_host).count();
        let len = self.text(x + 4., y + 24., 28., 160., true, "Моды", WHITE);
        self.panel([x + len + 14., y + 12., 37., 24.], 8., self.theme.card);
        self.middle(
            [x + len + 14., y + 12., 37., 24.],
            13.,
            &mods.len().to_string(),
            GREY,
        );
        self.text(
            x + w - 115.,
            y + 25.,
            14.,
            112.,
            false,
            &format!("Включено  {count}"),
            GREY,
        );
        let sy = y + 57.;
        let hot = self.hit([x, sy, w, 44.], HitAction::FocusSearch);
        let focus = rt.search_focused;
        self.panel(
            [x, sy, w, 44.],
            11.,
            if hot || focus {
                self.theme.hover
            } else {
                self.theme.card
            },
        );
        if focus {
            let [a, b, c, h] = self.area([x, sy, w, 44.]);
            let ink = self.accent;
            let radius = 11. * self.s;
            self.c
                .push_solid(|d| d.push_rounded_border(a, b, c, h, radius, false, ink));
        }
        self.icon(
            IconKind::Search,
            x + 22.,
            sy + 22.,
            18.,
            if focus { self.accent } else { GREY },
        );
        if rt.search_query.is_empty() && !focus {
            self.text(x + 41., sy + 22., 15.4, w - 118., false, "Найти мод…", GREY);
            self.panel([x + w - 63., sy + 10., 52., 24.], 6., self.theme.hover);
            self.middle([x + w - 63., sy + 10., 52., 24.], 12., "Ctrl K", GREY);
        } else {
            let mut tail = rt.search_query.as_str();
            while !tail.is_empty()
                && self.c.measure(15.5 * self.s, false, true, tail) > (w - 91.) * self.s
            {
                tail = &tail[tail.chars().next().unwrap().len_utf8()..];
            }
            let end = self.text(x + 41., sy + 22., 15.5, w - 91., false, tail, WHITE);
            if focus && tel.elapsed_secs.fract() < 0.5 {
                self.rect([x + 43. + end, sy + 13., 1.4, 18.], self.accent);
            }
            if !tail.is_empty() {
                let over = self.hit([x + w - 42., sy, 42., 44.], HitAction::ClearSearch);
                self.icon(
                    IconKind::Close,
                    x + w - 21.,
                    sy + 22.,
                    17.,
                    if over { WHITE } else { GREY },
                );
            }
        }
        if !rt.store.prefs.wide_sidebar() {
            let ty = y + 116.;
            let tw = (w + 3.) / 7.;
            for (i, (cat, label)) in ModCategory::ALL
                .into_iter()
                .zip(["Все", "", "Вкл.", "HUD", "PvP", "Вид", "QoL"])
                .enumerate()
            {
                let left = x + tw * i as f32;
                let cell = [left, ty, tw - 3., 31.];
                let hot = self.hit(cell, HitAction::SelectCategory(cat));
                let selected = rt.category == cat;
                let t = self.ui.motion.category(cat, selected);
                if t > 0.005 || hot {
                    self.panel(
                        cell,
                        8.,
                        motion::mix(
                            if hot {
                                self.theme.hover
                            } else {
                                self.theme.list
                            },
                            self.accent,
                            0.18 * t,
                        ),
                    );
                }
                let ink = if selected {
                    self.accent
                } else if hot {
                    WHITE
                } else {
                    GREY
                };
                if label.is_empty() {
                    icons::symbol(
                        self.c,
                        crate::modern_font::Symbol::Star,
                        (left + (tw - 3.) / 2.) * self.s,
                        (ty + 15.5) * self.s,
                        17. * self.s,
                        ink,
                    );
                } else {
                    self.middle(cell, 14., label, ink);
                }
            }
        }
        let header = if rt.store.prefs.wide_sidebar() {
            115.
        } else {
            161.
        };
        let top = y + header;
        let height = h - header;
        let row = height / ROWS as f32;
        self.ui.scroll_area = Some(self.area([x, top, w, height]));
        self.ui.max_scroll_y = mods.len().saturating_sub(ROWS) as f32 * row * self.s;
        if mods.is_empty() {
            rt.scroll_y = 0.;
            self.middle([x, top, w, 76.], 16., "Совпадений нет", GREY);
            return None;
        }
        let selected = mods
            .iter()
            .position(|&id| id == rt.native_selected)
            .unwrap_or(0);
        rt.native_selected = mods[selected];
        let mut first = (rt.scroll_y / (row * self.s)).round() as usize;
        if rt.keyboard_mod.is_some() {
            first = first.clamp(selected.saturating_sub(ROWS - 1), selected);
        }
        first = first.min(mods.len().saturating_sub(ROWS));
        rt.scroll_y = first as f32 * row * self.s;
        for (i, &id) in mods.iter().skip(first).take(ROWS).enumerate() {
            let yy = top + i as f32 * row;
            let mid = yy + row * 0.5;
            let chosen = id == rt.native_selected;
            let blocked = rt.blocked_reason(id, &tel.server_host).is_some();
            let on = rt.is_mod_active(id, &tel.server_host);
            let hot = self.hit([x, yy, w - 88., row], HitAction::Native(Choose(id)));
            let fav = self.hit([x + w - 88., yy, 36., row], HitAction::ToggleFavorite(id));
            let toggle = self.hit([x + w - 52., yy, 52., row], HitAction::ToggleMod(id));
            let hover = self.ui.motion.hover(id, hot || fav || toggle);
            let level = self.ui.motion.mod_switch(id, on);
            if chosen {
                self.selected_level = Some(level);
            }
            let bg = if chosen {
                motion::mix(self.theme.list, self.accent, 0.154 + 0.04 * hover)
            } else {
                motion::mix(self.theme.list, self.theme.hover, hover * 0.75)
            };
            if chosen || hover > 0.005 {
                self.panel([x, yy + 2., w, row - 4.], 10., bg);
            }
            if chosen {
                self.panel([x + 1., mid - 10., 3., 20.], 1.5, self.accent);
            }
            let ink = if chosen {
                self.accent
            } else {
                motion::mix(GREY, PAPER, hover)
            };
            icons::symbol(
                self.c,
                icons::mod_symbol(id),
                (x + 25.) * self.s,
                mid * self.s,
                21. * self.s,
                ink,
            );
            self.text(
                x + 47.,
                mid,
                16.3,
                w - 135.,
                true,
                id.meta().name,
                if chosen || hot { WHITE } else { PAPER },
            );
            let pinned = rt.store.prefs.favorites.contains(&id);
            if pinned || chosen || hover > 0.01 || fav {
                let shape = if pinned {
                    crate::modern_font::Symbol::StarFilled
                } else {
                    crate::modern_font::Symbol::Star
                };
                icons::symbol(
                    self.c,
                    shape,
                    (x + w - 70.) * self.s,
                    mid * self.s,
                    16. * self.s,
                    if pinned {
                        [1., 0.78, 0.39, 1.]
                    } else if fav {
                        WHITE
                    } else {
                        alpha(GREY, if chosen { 0.8 } else { hover * 0.82 })
                    },
                );
            }
            if blocked {
                self.icon(IconKind::Lock, x + w - 29., mid, 17., GREY);
            } else {
                self.switch(x + w - 46., mid, 18., level, toggle);
            }
        }
        if mods.len() > ROWS {
            let unit = height / mods.len() as f32;
            self.panel(
                [
                    x + w + 8.,
                    top + first as f32 * unit,
                    3.,
                    ROWS as f32 * unit,
                ],
                1.5,
                self.theme.hover,
            );
        }
        Some(rt.native_selected)
    }
    fn hud_preview(
        &mut self,
        rt: &OverlayRuntime,
        tel: &OverlayTelemetry,
        id: ModId,
        [x, y, w, h]: [f32; 4],
    ) {
        let Some(scene) = native_preview_scene(rt) else {
            return;
        };
        let c = rt.store.profile().get(id);
        let cx = x + w * 0.5;
        let cy = y + h * 0.51;
        let active = rt.is_mod_active(id, &tel.server_host);
        let aspect = (w / h) / (768. / 432.);
        let u = 0.5 * aspect.min(1.);
        let v = 0.5 * (1. / aspect).min(1.);
        let [l, t, ww, hh] = self.area([x, y, w, h]);
        // Use the same coordinates for the image and contrast veil. Narrow
        // strips on the corners follow a circle without a stencil pass.
        let radius = (14. * self.s).round().clamp(2., 32.).min(hh * 0.25);
        let rows = radius.floor() as usize;
        let band = |i: usize| {
            if i == rows * 2 {
                return (l, t + rows as f32, ww, hh - 2. * rows as f32);
            }
            let j = (i / 2) as f32;
            let inset = radius
                - (radius * radius - (radius - j - 0.5).powi(2))
                    .max(0.)
                    .sqrt();
            (
                l + inset,
                if i % 2 == 0 { t + j } else { t + hh - j - 1. },
                ww - inset * 2.,
                1.,
            )
        };
        let mat = self
            .c
            .current_list_mut(ScreenTexture::DynamicUiIcon(NATIVE_SCENES[scene]));
        for i in 0..=2 * rows {
            let (a, b, bw, bh) = band(i);
            let tx = |z: f32| 0.5 + u * (2. * (z - l) / ww - 1.);
            let ty = |z: f32| 0.5 + v * (2. * (z - t) / hh - 1.);
            mat.push_textured_rect(a, b, bw, bh, [tx(a), ty(b), tx(a + bw), ty(b + bh)], WHITE);
        }
        self.c.push_solid(|d| {
            for i in 0..=2 * rows {
                let (a, b, bw, bh) = band(i);
                let vy = (t + hh * 0.63).max(b);
                if b + bh > vy {
                    let shade = |z: f32| {
                        alpha(
                            BLACK,
                            ((z - t - hh * 0.63) / (hh * 0.37)).clamp(0., 1.) * 0.75,
                        )
                    };
                    d.push_quad_colors(
                        a,
                        vy,
                        bw,
                        b + bh - vy,
                        shade(vy),
                        shade(vy),
                        shade(b + bh),
                        shade(b + bh),
                    );
                }
            }
        });
        let ar = x + w - 153.;
        self.panel([ar, y + 13., 140., 33.], 9., BLACK);
        for (off, action, dir) in [(0., Prev, 1.), (107., Next, -1.)] {
            let left = ar + off;
            let over = self.hit([left, y + 13., 33., 33.], HitAction::Native(action));
            let ink = if over { self.accent } else { PAPER };
            for dy in [-1., 1.] {
                let s = self.s;
                self.c.push_solid(|d| {
                    d.push_solid_line(
                        (left + 16.5 - dir * 2.) * s,
                        (y + 29.5) * s,
                        (left + 16.5 + dir * 2.) * s,
                        (y + 29.5 + dy * 4.5) * s,
                        1.65 * s,
                        0.,
                        ink,
                    )
                });
            }
        }
        self.middle(
            [ar + 33., y + 13., 74., 33.],
            13.7,
            ["Закат", "Снег", "Ночь", "Озеро"][scene],
            PAPER,
        );
        let mark = self.c.vertex_mark();
        match id {
            ModId::Keystrokes => {
                let tail = match (c.keystrokes.show_mouse, c.keystrokes.show_space) {
                    (true, true) => 112.5,
                    (true, false) => 91.,
                    (false, true) => 82.5,
                    (false, false) => 61.,
                };
                let unit = (0.90 * c.scale.sqrt()).min((h - 16.) / (tail + 19.));
                let block = 38. * unit;
                let pitch = 42. * unit;
                let first = cy - (tail - 19.) * unit * 0.5;
                let pressed = rgb_u8(c.keystrokes.press_color, 1.);
                let mut key = |a: f32, b: f32, width: f32, height: f32, label: &str, held: bool| {
                    let rect = [a - width * 0.5, b - height * 0.5, width, height];
                    let fill = if held { pressed } else { BASE };
                    self.panel(rect, 6. * unit, fill);
                    let ink = if held {
                        menu::bar_ink(pressed, WHITE)
                    } else {
                        WHITE
                    };
                    if label.is_empty() {
                        self.rect([a - 17. * unit, b - unit, 34. * unit, 2. * unit], ink);
                    } else {
                        self.middle(
                            rect,
                            if label.len() == 1 {
                                20. * unit
                            } else {
                                13. * unit
                            },
                            label,
                            ink,
                        );
                    }
                };
                for (dx, dy, k, down) in [
                    (0., 0., "W", tel.key_w),
                    (-1., 1., "A", tel.key_a),
                    (0., 1., "S", tel.key_s),
                    (1., 1., "D", tel.key_d),
                ] {
                    key(
                        cx + dx * pitch,
                        first + dy * pitch,
                        block,
                        block,
                        k,
                        down && !rt.search_focused,
                    );
                }
                if c.keystrokes.show_mouse {
                    key(
                        cx - 31.5 * unit,
                        first + 78. * unit,
                        59. * unit,
                        26. * unit,
                        "M1",
                        tel.key_lmb,
                    );
                    key(
                        cx + 31.5 * unit,
                        first + 78. * unit,
                        59. * unit,
                        26. * unit,
                        "M2",
                        tel.key_rmb,
                    );
                }
                if c.keystrokes.show_space {
                    key(
                        cx,
                        first
                            + if c.keystrokes.show_mouse {
                                104. * unit
                            } else {
                                74. * unit
                            },
                        122. * unit,
                        17. * unit,
                        "",
                        tel.key_space && !rt.search_focused,
                    );
                }
            }
            ModId::Crosshair => studio::reticle(
                self.c,
                cx * self.s,
                cy * self.s,
                c,
                self.s * 2.15,
                rgb_u8(c.reticle.color, 1.),
            ),
            _ if id.meta().is_hud && id != ModId::PlayerPreview => {
                studio::hud_sample(
                    self.c,
                    self.ui,
                    rt,
                    tel,
                    id,
                    c,
                    [cx * self.s, cy * self.s, (w - 325.) * self.s, h * self.s],
                    self.s * 1.65,
                );
            }
            _ => motion::preview(
                self.c,
                rt,
                tel,
                &self.ui.motion,
                id,
                cx * self.s,
                cy * self.s,
                self.s * (h / 132.) * c.scale.clamp(0.5, 1.25),
                0.,
            ),
        }
        if !active {
            self.c.modulate_since(mark, |_| 0.49);
        }
        let hint = if !active {
            "Мод выключен"
        } else if id == ModId::Keystrokes {
            "Нажми W A S D или пробел"
        } else {
            ""
        };
        self.text(x + 19., y + h - 22., 13., w - 160., true, hint, WHITE);
        for j in 0..4 {
            let a = x + w - 87. + 18. * j as f32;
            self.hit(
                [a - 8., y + h - 34., 17., 25.],
                HitAction::Native(Scene(j as u8)),
            );
            self.circle(
                a,
                y + h - 21.,
                if j == scene { 4.2 } else { 3.1 },
                if j == scene {
                    self.accent
                } else {
                    alpha(WHITE, 0.65)
                },
            );
        }
    }
}

pub(super) fn accent(rt: &OverlayRuntime, a: f32) -> Ink {
    if rt.mode == OverlayMode::Menu {
        alpha(catalog::accent(rt), a)
    } else {
        rt.store.accent_rgba(a)
    }
}
fn description(id: ModId) -> &'static str {
    use ModId::*;
    match id {
        Keystrokes => "Показывает нажатия клавиш движения и кнопок мыши во время игры.",
        Cps => "Считает клики мыши за последнюю секунду.",
        Fps => "Показывает частоту кадров в игре.",
        Coordinates => "Выводит координаты игрока и направление взгляда.",
        Ping => "Показывает задержку соединения с сервером.",
        Clock => "Показывает местное время.",
        ToggleSprint => "Позволяет включить бег одним нажатием клавиши.",
        Crosshair => "Настрой размер и цвет прицела. Сравни его на светлом и тёмном фоне.",
        Zoom => "Удерживай назначенную клавишу, чтобы приблизить изображение.",
        Fullbright => "Повышает яркость тёмных участков мира.",
        Freelook => "Осмотрись вокруг, сохраняя направление движения.",
        ArmorStatus => "Показывает оставшуюся прочность брони.",
        PotionEffects => "Отображает активные эффекты и время их действия.",
        ScoreboardTweaks => "Меняет отображение таблицы результатов.",
        ReachCombo => "Выводит дальность удара и счётчик комбо.",
        ItemPhysics => "Изменяет движение выброшенных предметов.",
        OldAnimations => "Возвращает классические анимации боя и предметов.",
        BlockHighlight => "Подсвечивает блок под прицелом.",
        DamageTint => "Меняет цвет вспышки при попадании.",
        HurtCam => "Регулирует тряску камеры от удара.",
        GlintCustomizer => "Настраивает блеск зачарованных предметов.",
        LowFire => "Уменьшает высоту огня на экране.",
        FovChanger => "Меняет угол обзора при движении.",
        Particles => "Настраивает количество, цвет и размер частиц.",
        TimeChanger => "Меняет время суток на стороне клиента.",
        WeatherChanger => "Позволяет настроить погоду.",
        ChatTweaks => "Группирует повторы в чате и добавляет время к сообщениям.",
        ConfirmDisconnect => "Запрашивает подтверждение перед выходом с сервера.",
        ScrollableTooltips => "Добавляет прокрутку длинных подсказок.",
        Exclusive => "Управляет полноэкранным режимом.",
        SkinLayers => "Объёмный внешний слой скина.",
        WavyCapes => "Плавная анимация плаща при движении.",
        InventoryHud => "Показывает содержимое инвентаря в игре.",
        PlayerPreview => "Выводит модель игрока на экран.",
        GuiBlur => "Регулирует размытие игрового фона под меню.",
        MotionBlur => "Шлейф кадров или размытие поворотов камеры.",
        Skybox => "Заменяет небо в игре.",
        Viewmodel => "Настраивает положение руки и предметов.",
        ColorCorrection => "Меняет насыщенность и контраст изображения.",
        Hotbar => "Оформление панели быстрого доступа.",
        CameraTweaks => "Настройки камеры от третьего лица.",
        Nametags => "Меняет размер и оформление имён игроков.",
        ItemCounter => "Считает выбранные предметы в инвентаре.",
    }
}
impl Draw<'_, '_> {
    fn detail(
        &mut self,
        rt: &OverlayRuntime,
        tel: &OverlayTelemetry,
        id: ModId,
        [x, y, w, h]: [f32; 4],
    ) {
        let c = rt.store.profile().get(id);
        let meta = id.meta();
        let on = rt.is_mod_active(id, &tel.server_host);
        let blocked = rt.blocked_reason(id, &tel.server_host);
        let with_preview = has_preview(id);
        let r = if with_preview { 57. } else { 64. };
        self.panel(
            [x, y + 3., 51., 51.],
            13.,
            motion::mix(self.theme.card, self.accent, 0.11),
        );
        icons::symbol(
            self.c,
            icons::mod_symbol(id),
            (x + 25.5) * self.s,
            (y + 28.5) * self.s,
            28. * self.s,
            self.accent,
        );
        self.text(x + 66., y + 15., 26., w - 278., true, meta.name, WHITE);
        let reason = blocked.map(|host| format!("Недоступно на {host}"));
        self.text(
            x + 66.,
            y + 43.,
            14.7,
            w - 266.,
            false,
            reason.as_deref().unwrap_or(description(id)),
            GREY,
        );
        let right = x + w;
        let hot = self.hit([right - 186., y + 6., 133., 42.], HitAction::ToggleMod(id));
        if blocked.is_some() {
            self.icon(IconKind::Lock, right - 84., y + 27., 19., GREY);
        } else {
            self.middle(
                [right - 185., y + 6., 78., 42.],
                14.1,
                if on {
                    "Включён"
                } else {
                    "Выключен"
                },
                if on { self.accent } else { GREY },
            );
            let t = self
                .selected_level
                .unwrap_or_else(|| self.ui.motion.mod_switch(id, on));
            self.switch(right - 98., y + 27., 23., t, hot);
        }
        let close = [right - 35., y + 9., 35., 35.];
        let hot = self.hit(close, HitAction::CloseMenu);
        self.panel(
            close,
            10.,
            if hot {
                self.theme.hover
            } else {
                self.theme.card
            },
        );
        self.icon(
            IconKind::Close,
            right - 17.5,
            y + 26.5,
            18.,
            if hot { WHITE } else { GREY },
        );
        let ty = y + 66.;
        if with_preview {
            let py = ty + 70. + 4. * r + 16.;
            let visible = rt.store.prefs.native_preview;
            let hot = self.hit(
                [x, py, w, 48.],
                HitAction::TogglePref(PrefField::NativePreview),
            );
            self.icon(
                if visible {
                    IconKind::Eye
                } else {
                    IconKind::EyeOff
                },
                x + 12.,
                py + 24.,
                19.,
                if hot { self.accent } else { GREY },
            );
            self.text(
                x + 32.,
                py + 24.,
                17.,
                w - 175.,
                true,
                "Предпросмотр",
                PAPER,
            );
            let area = [right - 105., py + 7., 105., 34.];
            self.panel(
                area,
                9.,
                if hot {
                    self.theme.hover
                } else {
                    self.theme.card
                },
            );
            self.middle(
                area,
                14.,
                if visible {
                    "Скрыть"
                } else {
                    "Показать"
                },
                if hot { WHITE } else { PAPER },
            );
            if visible {
                let top = py + 55.;
                self.hud_preview(rt, tel, id, [x, top, w, y + h - top]);
            }
        }
        self.text(
            x + 1.,
            ty + 37.,
            18.5,
            w - 200.,
            true,
            "Быстрые настройки",
            WHITE,
        );
        let advanced = [right - 145., ty + 19., 145., 36.];
        let hot = self.hit(advanced, HitAction::OpenModSettings(id));
        self.panel(
            advanced,
            9.,
            if hot {
                self.theme.hover
            } else {
                self.theme.card
            },
        );
        self.icon(IconKind::Gear, right - 125., ty + 37., 16., self.accent);
        self.middle(
            [right - 111., ty + 19., 100., 36.],
            14.,
            "Все настройки",
            PAPER,
        );
        let mut row = 0;
        let row_count = match id {
            ModId::Particles | ModId::OldAnimations | ModId::BlockHighlight => 6,
            ModId::GlintCustomizer | ModId::ItemPhysics => 5,
            ModId::Zoom
            | ModId::ChatTweaks
            | ModId::FovChanger
            | ModId::DamageTint
            | ModId::Skybox
            | ModId::ScoreboardTweaks => 4,
            ModId::MotionBlur | ModId::SkinLayers | ModId::WavyCapes => 4,
            ModId::GuiBlur | ModId::LowFire | ModId::HurtCam => 3,
            _ if with_preview => 4,
            _ => 2,
        };
        self.panel([x, ty + 70., w, r * row_count as f32], 13., self.theme.card);
        let x = x + 18.;
        let w = w - 36.;
        let mut control = |this: &mut Self, label: &str| {
            let y = ty + 70. + r * row as f32;
            if row != 0 {
                this.rect([x, y, w, 1.], EDGE);
            }
            row += 1;
            this.text(x, y + r * 0.5, 16., w * 0.46, true, label, PAPER);
            y + r * 0.5
        };
        let slider = |this: &mut Self, mid: f32, target: SliderTarget, t: f32, label: String| {
            let t = t.clamp(0., 1.);
            let (a, b) = (x + w * 0.485, x + w - 84.);
            let end = a + (b - a) * t;
            let over = this.hit(
                [a - 10., mid - 19., b - a + 20., 38.],
                HitAction::DragSlider(id, target, a * this.s, b * this.s),
            );
            this.panel([a, mid - 2.5, b - a, 5.], 2.5, TRACK);
            if t > 0. {
                this.panel([a, mid - 2.5, end - a, 5.], 2.5, this.accent);
            }
            if over {
                this.circle(
                    end,
                    mid,
                    13.,
                    motion::mix(this.theme.card, this.accent, 0.18),
                );
            }
            this.circle(end, mid, 7.6, this.accent);
            this.panel([b + 18., mid - 15., 66., 30.], 7., BASE);
            this.middle([b + 18., mid - 15., 66., 30.], 14., &label, PAPER);
        };
        let colors = |this: &mut Self, mid: f32, field: ColorField| {
            let current = field.read(c);
            if !PALETTE.contains(&current) {
                let a = x + w - 13. - 6. * 36.;
                this.circle(a, mid, 15., PAPER);
                this.circle(a, mid, 13., this.theme.card);
                this.circle(a, mid, 10.5, rgb_u8(current, 1.));
            }
            for (i, col) in PALETTE.iter().enumerate() {
                let a = x + w - 13. - (5 - i) as f32 * 36.;
                let over = this.hit(
                    [a - 17., mid - 18., 34., 36.],
                    HitAction::PickColor(id, field, *col),
                );
                if current == *col || over {
                    this.circle(a, mid, 15., if over { WHITE } else { PAPER });
                    this.circle(a, mid, 13., this.theme.card);
                }
                this.circle(a, mid, 10.5, rgb_u8(*col, 1.));
            }
        };
        let toggle = |this: &mut Self, mid: f32, field: BoolField| {
            let selected = field.read(c);
            let t = this.ui.motion.setting_switch(field, selected);
            let over = this.hit([x, mid - r * 0.5, w, r], HitAction::ToggleField(id, field));
            this.switch(x + w - 40., mid, 22., t, over);
        };
        use ModId::*;
        if meta.is_hud {
            let mid = control(self, "Масштаб");
            slider(
                self,
                mid,
                SliderTarget::Scale,
                (c.scale - resize::MIN_SCALE) / (resize::MAX_SCALE - resize::MIN_SCALE),
                format!("{:.0}%", 100. * c.scale),
            );
            if id == Keystrokes {
                let mid = control(self, "Цвет нажатия");
                colors(self, mid, ColorField::PressColor);
                let mid = control(self, "Кнопки мыши");
                toggle(self, mid, BoolField::ShowMouse);
                let mid = control(self, "Пробел");
                toggle(self, mid, BoolField::ShowSpace);
            } else {
                let mid = control(self, "Цвет текста");
                colors(self, mid, ColorField::TextColor);
                let mid = control(self, "Подложка");
                toggle(self, mid, BoolField::ShowBg);
                let mid = control(self, "Положение");
                self.button(
                    [x + w - 168., mid - 15., 168., 30.],
                    "Переместить HUD",
                    HitAction::JumpToModInEditor(id),
                );
            }
        } else if id == Crosshair {
            let mid = control(self, "Размер");
            slider(
                self,
                mid,
                SliderTarget::CrosshairSize,
                (c.reticle.size as f32 - ReticleOptions::MIN_SIZE as f32)
                    / (ReticleOptions::MAX_SIZE - ReticleOptions::MIN_SIZE) as f32,
                format!("{} px", c.reticle.size),
            );
            let mid = control(self, "Цвет");
            colors(self, mid, ColorField::CrosshairColor);
            let mid = control(self, "Зазор");
            slider(
                self,
                mid,
                SliderTarget::CrosshairGap,
                c.reticle.gap as f32 / ReticleOptions::MAX_GAP as f32,
                format!("{} px", c.reticle.gap),
            );
            let mid = control(self, "Форма");
            for (i, name) in ["Плюс", "Точка", "Круг"].into_iter().enumerate() {
                let rect = [x + w - 239. + 82. * i as f32, mid - 15., 75., 30.];
                let hot = self.hit(
                    rect,
                    HitAction::SetSegment(id, SegField::CrosshairStyle, i as u8),
                );
                let sel = i == c.reticle.style as usize;
                self.panel(
                    rect,
                    7.,
                    if sel {
                        self.accent
                    } else if hot {
                        EDGE
                    } else {
                        self.theme.card
                    },
                );
                self.middle(rect, 13., name, if sel { BLACK } else { PAPER });
            }
        } else {
            match id {
                Zoom => {
                    let mid = control(self, "Приближение");
                    slider(
                        self,
                        mid,
                        SliderTarget::ZoomFactor,
                        (c.zoom.factor - 2.) / 6.,
                        format!("{:.1}x", c.zoom.factor),
                    );
                    let mid = control(self, "Плавный зум");
                    toggle(self, mid, BoolField::SmoothZoom);
                }
                GuiBlur | MotionBlur | SkinLayers | WavyCapes | LowFire | HurtCam | FovChanger | Particles
                | BlockHighlight | DamageTint | GlintCustomizer => {
                    let choices = match id {
                        MotionBlur => Some(("Метод", ["Фосфор", "Повороты"])),
                        SkinLayers => Some(("Игроки", ["Рядом", "Только я"])),
                        WavyCapes => Some(("Мой плащ", ["Авто / VALK", "С аккаунта"])),
                        _ => None,
                    };
                    if let Some((label, names)) = choices {
                        let mid = control(self, label);
                        for (i, name) in names.into_iter().enumerate() {
                            let rect = [x + w - 239. + 123. * i as f32, mid - 15., 116., 30.];
                            let hot = self.hit(rect, HitAction::SetSegment(id, SegField::Mode, i as u8));
                            let sel = i == c.mode.min(1) as usize;
                            self.panel(rect, 7., if sel { self.accent } else if hot { EDGE } else { BASE });
                            self.middle(rect, 13., name, if sel { BLACK } else { PAPER });
                        }
                    }
                    let mid = control(
                        self,
                        match id {
                            SkinLayers => "Глубина слоя",
                            WavyCapes => "Сила волн",
                            Particles => "Плотность частиц",
                            LowFire => "Высота огня",
                            HurtCam => "Тряска камеры",
                            FovChanger => "Динамический FOV",
                            BlockHighlight => "Непрозрачность контура",
                            DamageTint => "Яркость вспышки",
                            GlintCustomizer => "Интенсивность блеска",
                            _ => "Сила размытия",
                        },
                    );
                    let e = &c.effects;
                    let (fraction, value) = e.strength_display(id == MotionBlur && c.mode == 0);
                    slider(self, mid, SliderTarget::EffectStrength, fraction, value);
                    if id == Particles {
                        let mid = control(self, "Размер частиц");
                        slider(
                            self,
                            mid,
                            SliderTarget::ParticleScale,
                            (e.particle_scale.clamp(25, 200) - 25) as f32 / 175.,
                            format!("{}%", e.particle_scale),
                        );
                        let mid = control(self, "Изменить цвет частиц");
                        toggle(self, mid, BoolField::TintParticles);
                    } else if id == FovChanger {
                        let mid = control(self, "Приближение при стрельбе из лука");
                        toggle(self, mid, BoolField::BowFov);
                    } else if id == BlockHighlight {
                        let mid = control(self, "Толщина контура");
                        slider(
                            self,
                            mid,
                            SliderTarget::OutlineWidth,
                            (e.outline_width.clamp(1, 8) - 1) as f32 / 7.,
                            e.outline_width.to_string(),
                        );
                        let mid = control(self, "Непрозрачность заливки");
                        slider(
                            self,
                            mid,
                            SliderTarget::FillOpacity,
                            e.fill_opacity as f32 / 100.,
                            format!("{}%", e.fill_opacity),
                        );
                    } else if id == GlintCustomizer {
                        let mid = control(self, "Скорость перелива");
                        slider(
                            self,
                            mid,
                            SliderTarget::GlintSpeed,
                            e.glint_speed as f32 / 200.,
                            format!("{}%", e.glint_speed),
                        );
                    }
                    if matches!(
                        id,
                        Particles | BlockHighlight | DamageTint | GlintCustomizer
                    ) {
                        let mid = control(self, "Цвет");
                        colors(self, mid, ColorField::Effect);
                    }
                }
                ItemPhysics => {
                    let mid = control(self, "Скорость вращения");
                    slider(
                        self,
                        mid,
                        SliderTarget::ItemSpinSpeed,
                        c.items.spin_speed as f32 / 200.,
                        format!("{}%", c.items.spin_speed),
                    );
                    let mid = control(self, "Плавное приземление");
                    toggle(self, mid, BoolField::ItemSettle);
                    let mid = control(self, "Отскок при падении");
                    toggle(self, mid, BoolField::ItemBounce);
                }
                OldAnimations => {
                    for (name, field) in [
                        ("Блок мечом", BoolField::ClassicBlock),
                        ("Еда", BoolField::ClassicEat),
                        ("Лук", BoolField::ClassicBow),
                        ("Удочка", BoolField::ClassicRod),
                    ] {
                        let mid = control(self, name);
                        toggle(self, mid, field);
                    }
                }
                Skybox => {
                    let mid = control(self, "Солнце, луна и звёзды");
                    toggle(self, mid, BoolField::Celestial);
                    let mid = control(self, "Скрыть облака");
                    toggle(self, mid, BoolField::HideClouds);
                }
                ScoreboardTweaks => {
                    let mid = control(self, "Скрыть красные числа");
                    toggle(self, mid, BoolField::ScoreboardHideNumbers);
                    let mid = control(self, "Скрыть таблицу");
                    toggle(self, mid, BoolField::ScoreboardHidden);
                }
                ChatTweaks => {
                    let mid = control(self, "Время сообщений");
                    toggle(self, mid, BoolField::Timestamps);
                    let mid = control(self, "Объединять повторы");
                    toggle(self, mid, BoolField::GroupRepeats);
                }
                _ => {}
            }
            let mid = control(self, "Клавиша мода");
            let slot = KeybindSlot::ModToggle(id);
            let key = rt.keybind_value(slot);
            let label = if rt.capturing_keybind == Some(slot) {
                "Нажми клавишу".into()
            } else if key.is_empty() {
                "Назначить".into()
            } else {
                pretty_key_name(key)
            };
            self.button(
                [x + w - 176., mid - 15., 176., 30.],
                &label,
                HitAction::StartRebind(slot),
            );
            let mid = control(self, "Параметры");
            self.button(
                [x + w - 176., mid - 15., 176., 30.],
                "Сбросить настройки",
                HitAction::ResetMod(id),
            );
        }
        debug_assert_eq!(row, row_count);
    }
}

fn subpage(
    d: &mut Draw<'_, '_>,
    rt: &mut OverlayRuntime,
    tel: &OverlayTelemetry,
    [left, top, width, height]: [f32; 4],
) {
    let dp = d.s;
    let [x, y, w, h] = d.area([left, top, width, height]);
    let [mx, my] = d.mouse;
    let c = &mut *d.c;
    let ui = &mut *d.ui;
    let id = rt.active_mod_settings;
    let back = HitRegion {
        x,
        y,
        w: 48. * dp,
        h: 48. * dp,
        action: if id.is_some() {
            HitAction::BackToMods
        } else {
            HitAction::NavPage(OverlayPage::Mods)
        },
    };
    draw_icon(
        c,
        IconKind::Back,
        x + 20. * dp,
        y + 24. * dp,
        25. * dp,
        if back.contains(mx, my) {
            d.accent
        } else {
            WHITE
        },
    );
    ui.hits.push(back);
    let mut start = y + 64. * dp;
    if let Some(id) = id {
        settings::render_mod_header(
            c,
            rt,
            ui,
            id,
            [x + 52. * dp, y, w - 52. * dp, 48. * dp],
            [mx, my],
            dp,
        );
        if settings::grouped(c, id) {
            settings::enabled_row(c, rt, ui, id, [x, start, w], dp);
            start += settings::ENABLED_HEIGHT * dp;
        }
    } else {
        let title = match rt.page {
            OverlayPage::Profiles => "Profiles",
            OverlayPage::Preferences => "Preferences",
            OverlayPage::Keybinds => "Keybinds",
            _ => "Моды",
        };
        c.text(
            x + 58. * dp,
            y + 10. * dp,
            26. * dp,
            true,
            true,
            title,
            WHITE,
            false,
        );
        if rt.page == OverlayPage::Preferences {
            controls::preferences(c, ui, rt, [x, start, w], [mx, my], dp * 1.10);
            return;
        }
    }
    let bottom = y + h;
    ui.scroll_area = Some([x, start, w, bottom - start]);
    c.clip_y = Some((start, bottom));
    let idx = ui.hits.len();
    let content = if let Some(id) = id {
        settings::render_mod_settings(c, rt, ui, tel, id, x, start, w, bottom, mx, my, dp)
    } else {
        match rt.page {
            OverlayPage::Profiles => {
                profiles::render_profiles_page(c, rt, ui, x, start, w, bottom, mx, my, dp)
            }
            OverlayPage::Keybinds => {
                keybinds::render_keybinds_page(c, rt, ui, x, start, w, bottom, mx, my, dp)
            }

            OverlayPage::Mods | OverlayPage::Preferences => 0.,
        }
    };
    c.clip_y = None;
    for hit in &mut ui.hits[idx..] {
        let end = (hit.y + hit.h).min(bottom);
        hit.y = hit.y.max(start);
        hit.h = (end - hit.y).max(0.);
    }
    ui.hits.retain(|hit| hit.h > 0.);
    ui.max_scroll_y = (content - (bottom - start)).max(0.);
    rt.scroll_y = rt.scroll_y.clamp(0., ui.max_scroll_y);
    if ui.max_scroll_y > 0. {
        let length = (bottom - start).powi(2) / content;
        let y = start + (bottom - start - length) * rt.scroll_y / ui.max_scroll_y;
        c.push_solid(|l| l.push_rect(x + w + 10. * dp, y, 3. * dp, length, d.accent));
    }
}

pub(super) fn draw(
    c: &mut Canvas<'_>,
    rt: &mut OverlayRuntime,
    ui: &mut OverlayUiState,
    tel: &OverlayTelemetry,
    res: ScaledResolution,
    mouse: [f32; 2],
) {
    let (width, height) = (
        res.display_width.max(1) as f32,
        res.display_height.max(1) as f32,
    );
    let dp = super::interface_scale(width, height, rt.store.prefs.interface_scale, true);
    let [left, top, frame_w, frame_h] = menu::frame_bounds(width, height, dp);
    let s = frame_h / H;
    let w = width / s;
    let h = height / s;
    let x = left / s;
    let y = top / s;
    let window = frame_w / s;
    let accent = accent(rt, 1.);
    let mut d = Draw {
        c,
        ui,
        mouse,
        s,
        accent,
        theme: Theme::new(rt),
        selected_level: None,
    };
    d.rect(
        [0., 0., w, h],
        alpha(
            BLACK,
            if rt.store.prefs.dim_backdrop {
                0.66
            } else {
                0.30
            },
        ),
    );
    d.hit([0., 0., w, h], HitAction::ScrimClose);
    d.hit([x, y, window, H], HitAction::ModalConsume);
    let rail = if rt.store.prefs.wide_sidebar() {
        (207. * dp + (MENU_PAD * dp).round()) / s
    } else {
        rail_width(rt, H)
    };
    d.shell(rt, tel, [x, y, window, H], rail, dp);
    let preferences_open = rt.page == OverlayPage::Preferences && rt.active_mod_settings.is_none();
    if !preferences_open {
        d.footer(rt, [x, y, window, H], rail);
    }
    if library(rt) {
        d.rect([x + rail, y, LIST, H - 58.], d.theme.list);
        if let Some(id) = d.list(
            rt,
            tel,
            [x + rail + 18., y + 17., LIST - 36., H - 58. - 34.],
        ) {
            d.detail(
                rt,
                tel,
                id,
                [
                    x + rail + LIST + 30.,
                    y + 23.,
                    window - rail - LIST - 60.,
                    H - 58. - 46.,
                ],
            );
        } else {
            d.middle(
                [x + rail + LIST, y, window - rail - LIST, H - 58.],
                18.,
                "Попробуй другой запрос или фильтр",
                GREY,
            );
            d.button(
                [x + window - 117., y + 22., 88., 34.],
                "Закрыть",
                HitAction::CloseMenu,
            );
        }
    } else {
        if preferences_open {
            let inset = (MENU_PAD * dp).round();
            appearance(
                d.c,
                d.ui,
                rt,
                [
                    left + (rail + 28.) * s,
                    left + frame_w - inset,
                    top + frame_h - inset,
                ],
                mouse,
                dp,
            );
            let close = [x + window - 65., y + 23., 36., 36.];
            let hot = d.hit(close, HitAction::CloseMenu);
            d.panel(close, 9., if hot { HOVER } else { PLATE });
            d.icon(
                IconKind::Close,
                close[0] + 18.,
                close[1] + 18.,
                18.,
                if hot { WHITE } else { GREY },
            );
        }
        subpage(
            &mut d,
            rt,
            tel,
            [x + rail + 28., y + 20., window - rail - 56., H - 100.],
        );
    }
    d.c.accent_frame([left, top, frame_w, frame_h], 22. * s, rt);
}
