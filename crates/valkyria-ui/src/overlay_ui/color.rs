use super::canvas::Canvas;
use super::icons::{IconKind, draw_icon};
use super::motion::alpha;
use super::{
    ColorField, DARK_INK, HitAction, HitRegion, INK, INK_2, INK_3, OverlayActionOutput, OverlayInput,
    OverlayUiState, WARN, WHITE,
};
use crate::overlay_state::{ModConfig, ModId, OverlayProfile, OverlayRuntime, rgb_u8};
use crate::quad::UiDrawList;
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorTarget {
    Widget(ModId, ColorField),
    Accent,
    MenuBackground,
    CardBackground,
    Sidebar,
}

impl ColorField {
    pub(super) fn read(self, cfg: &ModConfig) -> [u8; 3] {
        match self {
            ColorField::Edge => cfg.style.edge_color,
            ColorField::Effect => cfg.effects.color,
            ColorField::TextColor => cfg.style.text_color,
            ColorField::PressColor => cfg.keystrokes.press_color,
            ColorField::Background => cfg.style.bg_color,
            ColorField::CrosshairColor => cfg.reticle.color,
        }
    }
}

impl ColorTarget {
    fn link(self) -> u8 {
        match self {
            Self::Accent => 1,
            Self::MenuBackground => 2,
            Self::CardBackground => 4,
            Self::Sidebar => 8,
            Self::Widget(..) => 0,
        }
    }

    pub(super) fn inherit(self, rt: &mut OverlayRuntime) {
        rt.store.prefs.launcher_colors |= self.link();
        rt.store.prefs.sync_launcher_colors(rt.launcher_theme);
    }

    pub(super) fn unlink(self, rt: &mut OverlayRuntime) {
        rt.store.prefs.launcher_colors &= !self.link();
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Widget(_, ColorField::Edge) => "Outline color",
            Self::Widget(_, ColorField::Effect) => "Effect color",
            Self::Widget(_, ColorField::TextColor) => "Text color",
            Self::Widget(_, ColorField::PressColor) => "Pressed key color",
            Self::Widget(_, ColorField::Background) => "Background color",
            Self::Widget(_, ColorField::CrosshairColor) => "Crosshair color",
            Self::Accent => "Accent color",
            Self::MenuBackground => "Menu background",
            Self::CardBackground => "Mod cards",
            Self::Sidebar => "Sidebar",
        }
    }

    pub(super) fn current(self, rt: &OverlayRuntime) -> [u8; 3] {
        let (id, field) = match self {
            Self::Accent if rt.store.prefs.accent_idx == 0 && rt.store.prefs.custom_accent.is_none() => {
                return super::catalog::DEFAULT_ACCENT;
            }
            Self::Accent => return rt.store.accent_rgb(),
            Self::MenuBackground => return rt.store.prefs.menu_background,
            Self::CardBackground => return rt.store.prefs.card_background,
            Self::Sidebar => return rt.store.prefs.sidebar_background,
            Self::Widget(id, field) => (id, field),
        };
        field.read(rt.store.profile().get(id))
    }

    fn update_widget(self, profile: &mut OverlayProfile, rgb: [u8; 3]) {
        if let Self::Widget(id, field) = self {
            Self::set_field(profile.get_mut(id), field, rgb);
        }
    }

    fn set_field(cfg: &mut ModConfig, field: ColorField, rgb: [u8; 3]) {
        match field {
            ColorField::Effect => {
                cfg.effects.color = rgb;
                cfg.style.chroma = false;
            }
            ColorField::TextColor => {
                cfg.style.text_color = rgb;
                cfg.style.chroma = false;
            }
            ColorField::CrosshairColor => {
                cfg.reticle.color = rgb;
                cfg.style.chroma = false;
            }
            ColorField::PressColor => cfg.keystrokes.press_color = rgb,
            ColorField::Edge => cfg.style.edge_color = rgb,
            ColorField::Background => cfg.style.bg_color = rgb,
        }
    }

    pub(super) fn apply(self, rt: &mut OverlayRuntime, rgb: [u8; 3], now: f64) {
        self.unlink(rt);
        match self {
            Self::Accent => rt.store.prefs.custom_accent = Some(rgb),
            Self::MenuBackground => rt.store.prefs.menu_background = rgb,
            Self::CardBackground => rt.store.prefs.card_background = rgb,
            Self::Sidebar => rt.store.prefs.sidebar_background = rgb,
            Self::Widget(..) => self.update_widget(rt.store.profile_mut(), rgb),
        }
        rt.mark_changed(now);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerControl {
    Area,
    Hue,
    Swatch([u8; 3]),
    Channel(usize),
    Hex,
    Copy,
    Cancel,
    Apply,
    Original,
}

#[derive(Clone, Debug)]
pub struct ColorPicker {
    target: ColorTarget,
    original: [u8; 3],
    rgb: [u8; 3],
    hsv: [f32; 3],
    hex: String,
    typing: bool,
    select_all: bool,
    drag: Option<PickerControl>,
    copied_until: f64,
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("{r:02X}{g:02X}{b:02X}")
}

pub fn to_hsv(rgb: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(|x| x as f32 / 255.);
    let v = r.max(g).max(b);
    let delta = v - r.min(g).min(b);
    if delta == 0. {
        return [0., 0., v];
    }
    let h = if v == r {
        (g - b) / delta
    } else if v == g {
        2. + (b - r) / delta
    } else {
        4. + (r - g) / delta
    };
    [h.rem_euclid(6.) / 6., delta / v, v]
}

pub fn hsv_rgb([h, s, v]: [f32; 3]) -> [f32; 4] {
    let hue = h.rem_euclid(1.) * 6.;
    let c = v * s;
    let x = c * (1. - (hue % 2. - 1.).abs());
    let m = v - c;
    let (r, g, b) = match hue as u8 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    [r + m, g + m, b + m, 1.]
}

impl ColorPicker {
    pub(super) fn previews_grid(&self) -> bool {
        matches!(self.target, ColorTarget::MenuBackground | ColorTarget::CardBackground)
    }

    pub(super) fn preview_rgb(&self, target: ColorTarget) -> Option<[u8; 3]> {
        (self.target == target).then_some(self.rgb)
    }

    pub(super) fn preview_config(&self, id: ModId, cfg: &ModConfig) -> Option<ModConfig> {
        let ColorTarget::Widget(target, field) = self.target else { return None };
        if target != id {
            return None;
        }
        let mut sample = cfg.clone();
        ColorTarget::set_field(&mut sample, field, self.rgb);
        Some(sample)
    }

    pub(super) fn preview(&self, profile: &mut OverlayProfile) {
        self.target.update_widget(profile, self.rgb);
    }
    pub(super) fn preview_key(&self) -> bool {
        self.target == ColorTarget::Widget(ModId::Keystrokes, ColorField::PressColor)
    }

    pub(super) fn new(rt: &OverlayRuntime, target: ColorTarget) -> Self {
        let rgb = target.current(rt);
        Self {
            target,
            original: rgb,
            rgb,
            hsv: to_hsv(rgb),
            hex: hex(rgb),
            typing: false,
            select_all: false,
            drag: None,
            copied_until: 0.,
        }
    }

    fn set(&mut self, rgb: [u8; 3]) {
        self.rgb = rgb;
        let previous_hue = self.hsv[0];
        self.hsv = to_hsv(rgb);
        if self.hsv[1] == 0. {
            self.hsv[0] = previous_hue;
        }
        self.hex = hex(rgb);
    }

    fn track(&mut self, hit: &HitRegion, inp: &OverlayInput<'_>) {
        let x = ((inp.mouse_x - hit.x) / hit.w).clamp(0., 1.);
        let y = ((inp.mouse_y - hit.y) / hit.h).clamp(0., 1.);
        match self.drag {
            Some(PickerControl::Area) => {
                self.hsv[1] = x;
                self.hsv[2] = 1. - y;
            }
            Some(PickerControl::Hue) => self.hsv[0] = x,
            Some(PickerControl::Channel(i)) => {
                let mut rgb = self.rgb;
                rgb[i] = (255. * x).round() as u8;
                self.set(rgb);
                return;
            }
            _ => return,
        }
        let [r, g, b, _] = hsv_rgb(self.hsv);
        self.rgb = [r, g, b].map(|v| (255. * v).round() as u8);
        self.hex = hex(self.rgb);
    }
}

pub(super) fn input(rt: &mut OverlayRuntime, ui: &OverlayUiState, inp: &OverlayInput<'_>) -> OverlayActionOutput {
    use PickerControl::*;
    let mut out = OverlayActionOutput::default();
    let mut p = rt.color_picker.take().unwrap();
    let hit = ui.hits.iter().rev().find(|r| r.contains(inp.mouse_x, inp.mouse_y));
    let action = if inp.left_pressed {
        hit.and_then(|r| if let HitAction::Picker(a) = r.action { Some(a) } else { None })
    } else {
        None
    };
    if inp.escape_pressed || action == Some(Cancel) {
        rt.invalidate();
        return out;
    }
    if inp.left_pressed || inp.paste_text.is_some() || !inp.typed_chars.is_empty() || inp.backspace_pressed {
        p.copied_until = 0.;
    }
    if inp.left_pressed {
        p.typing = action == Some(Hex);
        p.select_all = p.typing;
        p.drag = None;
        match action {
            Some(Area | Hue | Channel(_)) => p.drag = action,
            Some(Original) => p.set(p.original),
            Some(Swatch(rgb)) => p.set(rgb),
            Some(Copy) if p.hex.len() == 6 => {
                out.copy_to_clipboard = Some(format!("#{}", hex(p.rgb)));
                p.copied_until = inp.now_secs + 1.2;
            }
            _ => {}
        }
    }
    if let Some(ctrl) = p.drag {
        if (inp.left_pressed || inp.left_down || inp.left_released)
            && let Some(r) = ui.hits.iter().find(|r| matches!(r.action,HitAction::Picker(a) if a==ctrl))
        {
            p.track(r, inp);
        }
        if inp.left_released || !inp.left_down {
            p.drag = None;
        }
    }
    if let Some(t) = inp.paste_text {
        let v = t.trim().trim_start_matches('#');
        if v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()) {
            p.hex = v.to_ascii_uppercase();
            p.typing = true;
            p.select_all = true;
        }
    } else if p.typing {
        if inp.ctrl_down && inp.last_pressed_key == Some("KeyA") {
            p.select_all = true;
        }
        if inp.backspace_pressed {
            if p.select_all {
                p.hex.clear();
            } else {
                p.hex.pop();
            }
            p.select_all = false;
        }
        if !inp.ctrl_down {
            for ch in inp.typed_chars.iter().filter(|c| c.is_ascii_hexdigit()) {
                if p.select_all {
                    p.hex.clear();
                    p.select_all = false;
                }
                if p.hex.len() < 6 {
                    p.hex.push(ch.to_ascii_uppercase());
                }
            }
        }
    }
    if p.hex.len() == 6
        && let Ok(v) = u32::from_str_radix(&p.hex, 16)
    {
        let [_, r, g, b] = v.to_be_bytes();
        if p.rgb != [r, g, b] {
            p.set([r, g, b]);
        }
        if inp.enter_pressed || action == Some(Apply) {
            p.target.apply(rt, p.rgb, inp.now_secs);
            return out;
        }
    }
    if inp.left_pressed
        || inp.left_down
        || inp.left_released
        || inp.paste_text.is_some()
        || !inp.typed_chars.is_empty()
        || inp.backspace_pressed
    {
        rt.invalidate();
    }
    rt.color_picker = Some(p);
    out
}

pub(super) fn quick_colors(
    c: &mut Canvas<'_>,
    ui: &mut OverlayUiState,
    id: ModId,
    cfg: &ModConfig,
    [x, y, available]: [f32; 3],
    dp: f32,
    [mx, my]: [f32; 2],
    accent: [f32; 4],
) {
    let count = if id == ModId::Keystrokes { 3 } else { 2 };
    let gap = 6. * dp;
    let width = (available + gap) / count as f32 - gap;
    let ink = if c.light { DARK_INK } else { WHITE };
    for (i, (field, label, rgb)) in [
        (ColorField::TextColor, "Text", cfg.style.text_color),
        (ColorField::Background, if count == 2 { "Background" } else { "Base" }, cfg.style.bg_color),
        (ColorField::PressColor, "Press", cfg.keystrokes.press_color),
    ]
    .into_iter()
    .take(count)
    .enumerate()
    {
        let left = x + i as f32 * (width + gap);
        let hit = HitRegion {
            x: left,
            y,
            w: width,
            h: 33. * dp,
            action: HitAction::OpenColor(ColorTarget::Widget(id, field)),
        };
        let hover = ui.motion.editor_hover(6 + i, hit.contains(mx, my));
        let mid = y + hit.h * 0.5;
        let edge = super::motion::mix(ink, accent, hover);
        c.panel(
            [left, y, width, hit.h],
            9. * dp,
            dp,
            alpha(edge, 0.042 + 0.07 * hover),
            alpha(edge, 0.11 + 0.23 * hover),
        );
        c.push_solid(|d| {
            let side = 16. * dp;
            d.push_rounded_rect(left + 9. * dp, mid - side * 0.5, side, side, 5. * dp, rgb_u8(rgb, 1.));
            d.push_rounded_border(left + 9. * dp, mid - side * 0.5, side, side, 5. * dp, false, alpha(ink, 0.32));
            let cx = left + width - 13. * dp;
            for sign in [-1., 1.] {
                d.push_solid_line(
                    cx + 3.4 * dp * sign,
                    mid - 1.6 * dp,
                    cx,
                    mid + 1.6 * dp,
                    1.5 * dp,
                    0.35 * dp,
                    alpha(edge, 0.76),
                );
            }
        });
        let px = 13. * dp;
        let px = px * ((width - 54. * dp) / c.measure(px, true, c.modern_menu, label).max(1.)).min(1.);
        c.text(left + 32. * dp, mid - px * 0.5, px, true, c.modern_menu, label, INK, false);
        ui.hits.push(hit);
    }
}

pub(super) fn custom_button(
    c: &mut Canvas<'_>,
    ui: &mut OverlayUiState,
    sx: f32,
    mid: f32,
    dp: f32,
    rgb: [u8; 3],
    target: ColorTarget,
    [top, bottom]: [f32; 2],
    [mx, my]: [f32; 2],
) {
    let (w, h) = (142. * dp, 29. * dp);
    let x = sx - w - 12. * dp;
    let y = mid - h * 0.5;
    let end = (y + h).min(bottom);
    let start = y.max(top);
    if end <= start {
        return;
    }
    let hit = HitRegion { x, y: start, w, h: end - start, action: HitAction::OpenColor(target) };
    let hot = hit.contains(mx, my);
    let edge = if c.light { DARK_INK } else { WHITE };
    c.push_solid(|d| {
        d.push_rounded_rect(x, y, w, h, 8. * dp, alpha(edge, if hot { 0.13 } else { 0.055 }));
        d.push_rounded_border(x, y, w, h, 8. * dp, false, alpha(edge, if hot { 0.45 } else { 0.16 }));
        d.push_rounded_rect(x + 6. * dp, mid - 8.5 * dp, 17. * dp, 17. * dp, 5. * dp, rgb_u8(rgb, 1.));
        d.push_rounded_border(x + 6. * dp, mid - 8.5 * dp, 17. * dp, 17. * dp, 5. * dp, false, alpha(edge, 0.3));
    });
    let text = format!("#{}", hex(rgb));
    let px = 13. * dp;
    let px = px * (82. * dp / c.measure(px, true, c.modern_menu, &text).max(1.)).min(1.);
    c.text(x + 31. * dp, mid - px * 0.5, px, true, c.modern_menu, &text, INK, false);
    draw_icon(c, IconKind::Plus, x + w - 15. * dp, mid, 15. * dp, if hot { WHITE } else { INK_2 });
    ui.hits.push(hit);
}

// Two triangles per segment interpolate from white at the center to pure
// hues on the rim. Use the same solid-quad layout on both rendering backends.
pub fn wheel(d: &mut UiDrawList, cx: f32, cy: f32, r: f32) {
    let point = |i: usize| {
        let hue = i as f32 / 120.;
        let (sin, cos) = (TAU * hue).sin_cos();
        ([cx + r * cos, cy + r * sin], hsv_rgb([hue, 1., 1.]))
    };
    let mut prev = point(0);
    for i in (0..120).step_by(2) {
        let mid = point(i + 1);
        let end = point(i + 2);
        let start = d.vertices.len();
        d.push_rect(cx, cy, 1., 1., WHITE);
        for (v, (pos, color)) in d.vertices[start..].iter_mut().zip([([cx, cy], WHITE), prev, mid, end]) {
            v.pos = pos;
            v.color = color;
        }
        prev = end;
    }
}

// Tint the actual rounded geometry, including the antialiased corner quads.
fn ramp(d: &mut UiDrawList, [x, y, w, h]: [f32; 4], radius: f32, from: [f32; 4], to: [f32; 4], vertical: bool) {
    let start = d.vertices.len();
    d.push_rounded_rect(x, y, w, h, radius, WHITE);
    for v in &mut d.vertices[start..] {
        let t = if vertical { (v.pos[1] - y) / h } else { (v.pos[0] - x) / w };
        v.color = super::motion::mix(from, to, t.clamp(0., 1.));
    }
}

fn thumb(d: &mut UiDrawList, x: f32, y: f32, r: f32, fill: [f32; 4]) {
    d.push_circle(x, y, r, alpha(DARK_INK, 0.8));
    d.push_circle(x, y, r * 0.86, WHITE);
    d.push_circle(x, y, r * 0.61, fill);
}

pub(super) fn draw(
    c: &mut Canvas<'_>,
    ui: &mut OverlayUiState,
    p: &ColorPicker,
    widget_x: Option<f32>,
    [width, height]: [f32; 2],
    [mx, my]: [f32; 2],
    dp: f32,
    rt: &OverlayRuntime,
    now: f64,
) {
    use super::motion::mix;
    use PickerControl::*;
    let dp = dp.max((width / 870.).min(height / 530.).min(1.));
    let (w, h) = (600. * dp, 388. * dp);
    let x = match widget_x {
        Some(cx) if cx < width * 0.5 => width - w - 24. * dp,
        Some(_) => 24. * dp,
        None => (width - w) * 0.5,
    }
    .round();
    let y = ((height - h) * 0.5).round();
    let xx = |v: f32| x + v * dp;
    let yy = |v: f32| y + v * dp;
    let rect = |l, t, w: f32, h: f32| [xx(l), yy(t), w * dp, h * dp];
    let mut hit = |a, [x, y, w, h]: [f32; 4]| {
        let region = HitRegion { x, y, w, h, action: HitAction::Picker(a) };
        let over = region.contains(mx, my);
        ui.hits.push(region);
        over
    };
    let modern = c.modern_menu;
    let theme = super::native::Theme::new(rt);
    let accent = super::catalog::accent(rt);
    let edge = if c.light { DARK_INK } else { WHITE };
    let border = alpha(edge, 0.14);
    let base = mix(theme.card, if c.light { WHITE } else { DARK_INK }, 0.35);
    let field = mix(base, edge, 0.06);
    let valid = p.hex.len() == 6;
    let warning = if c.light { [0.71, 0.13, 0.17, 1.] } else { WARN };
    let current = rgb_u8(p.rgb, 1.);
    if widget_x.is_none() && !p.previews_grid() {
        c.push_solid(|d| d.push_rect(0., 0., width, height, [0.01, 0.012, 0.023, 0.53]));
    }
    c.shadow([x, y, w, h], 20. * dp, 32. * dp, 0.55);
    c.panel([x, y, w, h], 20. * dp, dp, base, border);
    c.push_solid(|d| {
        d.push_circle(xx(36.), yy(33.), 11. * dp, current);
        d.push_circle_ring(xx(36.), yy(33.), 11. * dp, false, alpha(edge, 0.36));
        d.push_rect(xx(24.), yy(317.), w - 48. * dp, dp, border);
    });
    c.text(xx(58.), yy(21.), 20. * dp, true, modern, p.target.label(), WHITE, false);
    let close = rect(544., 15., 36., 36.);
    let hot = hit(Cancel, close);
    if hot {
        c.panel(close, 9. * dp, dp, field, border);
    }
    draw_icon(c, IconKind::Close, xx(562.), yy(33.), 20. * dp, if hot { WHITE } else { INK_2 });

    let [hue, saturation, brightness] = p.hsv;
    let area = rect(24., 68., 280., 195.);
    let spectrum = rect(24., 271., 280., 34.);
    let over_area = hit(Area, area);
    let over_hue = hit(Hue, spectrum);
    c.push_solid(|d| {
        // White to hue, darkened vertically. A separate alpha pass keeps the
        // brightness correct on both sides of the triangle diagonal.
        ramp(d, area, 12. * dp, WHITE, hsv_rgb([hue, 1., 1.]), false);
        ramp(d, area, 12. * dp, [0.; 4], [0., 0., 0., 1.], true);
        d.push_rounded_border(area[0], area[1], area[2], area[3], 12. * dp, false, border);
        thumb(
            d,
            xx(24. + 280. * saturation),
            yy(68. + 195. * (1. - brightness)),
            dp * if over_area { 10. } else { 9. },
            current,
        );
        for i in 0..6 {
            let start = i as f32 / 6.;
            let end = (i + 1) as f32 / 6.;
            let left = xx(24. + 280. * start);
            let right = xx(24. + 280. * end);
            let n = d.vertices.len();
            d.push_rounded_rect_corners(
                left,
                yy(282.),
                right - left,
                12. * dp,
                6. * dp,
                i == 0,
                i == 5,
                i == 5,
                i == 0,
                WHITE,
            );
            for v in &mut d.vertices[n..] {
                v.color = hsv_rgb([((v.pos[0] - xx(24.)) / (280. * dp)).clamp(0., 1.), 1., 1.]);
            }
        }
        thumb(d, xx(24. + hue * 280.), yy(288.), dp * if over_hue { 11. } else { 10. }, hsv_rgb([hue, 1., 1.]));
    });

    for (i, (name, rgb)) in [("Original", p.original), ("New", p.rgb)].into_iter().enumerate() {
        let l = 328. + 129. * i as f32;
        let swatch = rect(l, 68., 119., 42.);
        let restore = i == 0 && hit(Original, swatch);
        c.panel(swatch, 10. * dp, dp, field, if restore { accent } else { border });
        c.panel(rect(l + 8., 76., 26., 26.), 6. * dp, dp, rgb_u8(rgb, 1.), border);
        c.text(xx(l + 42.), yy(81.), 13. * dp, true, modern, if restore { "Restore" } else { name }, INK, false);
    }
    let code_box = rect(328., 122., 160., 42.);
    let hover = hit(Hex, code_box);
    let focus = if !valid {
        warning
    } else if p.typing || hover {
        accent
    } else {
        border
    };
    c.panel(code_box, 10. * dp, dp, field, focus);
    let code = format!("#{}", p.hex);
    let size = 15. * dp;
    let len = c.measure(size, true, modern, &code);
    if p.typing {
        c.push_solid(|d| {
            if p.select_all {
                d.push_rounded_rect(xx(338.), yy(131.), len + 7. * dp, 24. * dp, 4. * dp, alpha(accent, 0.23));
            } else {
                d.push_rect(xx(344.) + len, yy(134.), 1.5 * dp, 18. * dp, accent);
            }
        });
    }
    c.text(xx(342.), yy(135.), size, true, modern, &code, if valid { WHITE } else { warning }, false);
    for (i, label) in ["R", "G", "B"].into_iter().enumerate() {
        let row = 192. + 47. * i as f32;
        c.text(xx(330.), yy(row - 8.), 14. * dp, true, modern, label, INK_2, false);
        let value = p.rgb[i];
        let hot = hit(Channel(i), rect(355., row - 17., 155., 34.));
        let mut a = current;
        let mut b = current;
        a[i] = 0.;
        b[i] = 1.;
        c.push_solid(|d| {
            ramp(d, rect(355., row - 4., 155., 8.), 4. * dp, a, b, false);
            d.push_rounded_border(xx(355.), yy(row - 4.), 155. * dp, 8. * dp, 4. * dp, false, border);
            thumb(
                d,
                xx(355. + 155. * value as f32 / 255.),
                yy(row),
                if hot { 10. * dp } else { 8.5 * dp },
                current,
            );
        });
        let value_box = rect(524., row - 15., 52., 30.);
        c.panel(value_box, 8. * dp, dp, field, alpha(edge, 0.08));
        let [l, t, w, h] = value_box;
        c.text_centered_in(l, t, w, h, 13. * dp, true, modern, &value.to_string(), INK, false);
    }
    if valid {
        let swatches = [
            [255; 3],
            [0; 3],
            [255, 104, 121],
            [255, 186, 87],
            [86, 219, 153],
            [82, 202, 255],
            [128, 123, 255],
            [215, 142, 255],
        ];
        for (i, rgb) in swatches.into_iter().enumerate() {
            let cx = 39. + i as f32 * 33.;
            let hot = hit(Swatch(rgb), rect(cx - 16., 335., 32., 36.));
            c.push_solid(|d| {
                d.push_circle(xx(cx), yy(353.), 11. * dp, rgb_u8(rgb, 1.));
                d.push_circle_ring(xx(cx), yy(353.), 11. * dp, false, border);
                if hot || rgb == p.rgb {
                    d.push_circle_ring(xx(cx), yy(353.), 14. * dp, false, accent);
                }
            });
        }
    } else {
        c.text(xx(24.), yy(345.), 14. * dp, true, modern, "Enter 6 hex digits", warning, false);
    }
    for (action, bounds, label) in [
        (Copy, rect(498., 122., 78., 42.), if now < p.copied_until { "Copied" } else { "Copy" }),
        (Cancel, rect(328., 332., 114., 42.), "Cancel"),
        (Apply, rect(452., 332., 124., 42.), "Apply"),
    ] {
        let enabled = valid || action == Cancel;
        let hot = enabled && hit(action, bounds);
        let primary = action == Apply && enabled;
        let fill = if primary { if c.light { mix(base, accent, 0.20) } else { accent } } else { field };
        c.panel(
            bounds,
            10. * dp,
            dp,
            if hot { mix(fill, edge, 0.08) } else { fill },
            if hot || primary { accent } else { border },
        );
        let ink = if !enabled {
            INK_3
        } else if primary && c.light {
            accent
        } else if primary {
            super::menu::bar_ink(accent, WHITE)
        } else {
            INK
        };
        let [l, t, w, h] = bounds;
        c.text_centered_in(l, t, w, h, 14. * dp, true, modern, label, ink, false);
    }
}

impl crate::overlay_state::OverlayPrefs {
    pub(crate) fn sync_launcher_colors(&mut self, theme: crate::menus::TitleTheme) {
        let colors = self.menu_palette.unwrap_or(theme).launcher_colors();
        let mask = self.launcher_colors;
        if mask & ColorTarget::Accent.link() != 0 {
            self.custom_accent = Some(colors.accent);
            self.accent_idx = 0;
        }
        if mask & ColorTarget::MenuBackground.link() != 0 {
            self.menu_background = colors.background;
        }
        if mask & ColorTarget::CardBackground.link() != 0 {
            self.card_background = colors.card;
        }
        if mask & ColorTarget::Sidebar.link() != 0 {
            self.sidebar_background = colors.sidebar;
        }
    }
    pub(super) fn inherits_background(&self) -> bool {
        self.launcher_colors & ColorTarget::MenuBackground.link() != 0
    }

    pub(super) fn light_menu(&self) -> bool {
        self.inherits_background()
            && self.menu_background == crate::menus::TitleTheme::Light.launcher_colors().background
    }
}
impl OverlayRuntime {
    pub(crate) fn inherit_menu_colors(&mut self) {
        self.store.prefs.launcher_colors = ColorTarget::Accent.link()
            | ColorTarget::MenuBackground.link()
            | ColorTarget::CardBackground.link()
            | ColorTarget::Sidebar.link();
        self.store.prefs.sync_launcher_colors(self.launcher_theme);
    }
    pub fn reset_menu_colors(&mut self, now: f64) {
        self.set_menu_palette(None, now);
    }

    pub fn set_menu_palette(&mut self, palette: Option<crate::menus::TitleTheme>, now: f64) {
        self.store.prefs.menu_palette = palette;
        self.inherit_menu_colors();
        self.mark_changed(now);
    }
}
