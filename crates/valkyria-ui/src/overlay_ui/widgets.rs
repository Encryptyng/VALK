//! Common overlay controls and theme previews.

use super::{ColorTarget, HitAction, HitRegion, INK, INK_2, OverlayUiState, WHITE};
use super::canvas::Canvas;
use super::icons::{IconKind, draw_icon};
use super::motion::{alpha, mix};
use crate::overlay_state::OverlayRuntime;

pub(super) fn theme_rgb(rt: &OverlayRuntime, target: ColorTarget) -> [u8; 3] {
    rt.color_picker.as_ref().and_then(|picker| picker.preview_rgb(target)).unwrap_or_else(|| target.current(rt))
}

/// Keep thin marks legible even with black as the fill color.
pub(super) fn detail_ink(accent: [f32; 4]) -> [f32; 4] {
    let light = accent[0] * 0.299 + accent[1] * 0.587 + accent[2] * 0.114;
    mix(accent, WHITE, (0.46 - light).max(0.))
}

/// Keep the same track, thumb clearance and travel in cards, settings and preferences.
pub(super) fn switch(canvas: &mut Canvas<'_>, [cx, cy]: [f32; 2], height: f32, level: f32,
    accent: [f32; 4], hover: f32) {
    let h = height.round().max(6.);
    let w = (height * 1.85).round().max(h);
    let r = h * 0.5;
    let (x, y) = ((cx - w * 0.5).round(), (cy - r).round());
    let off = if canvas.light { [0.52, 0.54, 0.61, 1.] } else { [0.285, 0.30, 0.362, 1.] };
    let fill = mix(off, accent, level);
    let knob = mix(WHITE, super::menu::bar_ink(accent, WHITE), level);
    let stroke = if canvas.light { super::DARK_INK } else { WHITE };
    canvas.push_solid(|d| {
        if hover > 0.005 {
            let pad = r * 0.4;
            d.push_rounded_rect(x - pad, y - pad, w + 2. * pad, h + 2. * pad,
                r + pad, alpha(accent, 0.14 * hover));
        }
        d.push_rounded_rect(x, y, w, h, r, fill);
        d.push_rounded_border(x, y, w, h, r, false, alpha(stroke, 0.10 + hover * 0.14));
        let thumb = r * (0.70 + 0.05 * hover);
        let travel = 4. * level * (1. - level) * r * 0.34;
        let mid = x + r + (w - h) * level;
        d.push_rounded_rect(mid - thumb - travel * 0.5, y + r - thumb,
            2. * thumb + travel, 2. * thumb, thumb, knob);
    });
}

pub(super) fn draw_switch_visual(
    canvas: &mut Canvas<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    level: f32,
    accent: [f32; 4],
) {
    if canvas.modern_menu {
        switch(canvas, [x + w * 0.5, y + h * 0.5], h, level, accent, 0.);
        return;
    }
    let u = h / 11.;
    let l = x + (w - h) * 0.5;
    canvas.push_solid(|d| {
        d.push_rect(l, y, h, h, mix([0.04, 0.055, 0.072, 0.84], mix(accent, WHITE, 0.7), level));
        d.push_border(l, y, h, h, u.max(1.), alpha(INK, 0.42 + level * 0.4));
        for (i, (a, b)) in
            [(2., 5.), (3., 6.), (4., 7.), (5., 6.), (6., 5.), (7., 4.), (8., 3.)].into_iter().enumerate()
        {
            let opacity = (level * 7. - i as f32).clamp(0., 1.);
            if opacity > 0. {
                d.push_rect(l + a * u, y + b * u, u, 2. * u, alpha([0.08, 0.11, 0.15, 1.], opacity));
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn tile(canvas: &mut Canvas<'_>, x: f32, y: f32, w: f32, h: f32, dp: f32, hover: bool, active: bool) {
    if canvas.light {
        let c=crate::menus::TitleTheme::Light.colors();
        let fill=if active {c.selected} else if hover {c.border} else {c.base};
        canvas.panel([x,y,w,h],9.*dp,dp,fill,c.border);
        return;
    }
    let bg = if hover {
        [0.17, 0.196, 0.23, 0.98]
    } else if active {
        [0.125, 0.147, 0.175, 0.98]
    } else {
        [0.074, 0.092, 0.116, 0.89]
    };
    let edge = alpha(INK, if hover { 0.68 } else if active { 0.40 } else { 0.17 });
    let bg = if canvas.glass { alpha(bg, if active || hover {0.49} else {0.31}) } else { bg };
    canvas.panel([x, y, w, h], 9. * dp, (2. * dp).round().max(1.), bg, edge);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_pill_button(
    canvas: &mut Canvas<'_>,
    ui: &mut OverlayUiState,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    icon: Option<IconKind>,
    label: &str,
    active: bool,
    primary: bool,
    accent: [f32; 4],
    _accent_soft: [f32; 4],
    mouse_x: f32,
    mouse_y: f32,
    dp: f32,
    action: HitAction,
) {
    let hov = mouse_x >= x && mouse_x <= x + w && mouse_y >= y && mouse_y <= y + h;
    let modern = canvas.modern_menu;
    let fg = if canvas.light {
        let c=crate::menus::TitleTheme::Light.colors();
        if matches!(action,HitAction::DeleteProfile(_)){[0.69,0.12,0.22,1.]}
        else if primary||active||hov {c.accent} else {c.text}
    } else if primary && modern {
        super::menu::bar_ink(accent, WHITE)
    } else if primary {
        WHITE
    } else if active {
        mix(accent, WHITE, 0.76)
    } else if matches!(action, HitAction::DeleteProfile(_)) {
        mix(accent, WHITE, if hov { 0.36 } else { 0.15 })
    } else if hov {
        INK
    } else {
        INK_2
    };
    if modern && primary && canvas.light {
        let c=crate::menus::TitleTheme::Light.colors();
        canvas.panel([x,y,w,h],8.*dp,dp,c.selected,if hov {c.accent}else{c.border});
    } else if modern && primary {
        let fill = mix(accent, WHITE, if hov { 0.11 } else { 0. });
        canvas.panel([x, y, w, h], 8. * dp, dp, fill, alpha(INK, 0.22));
    } else if modern && active {
        canvas.panel([x,y,w,h], 8.*dp, dp, alpha(accent,0.17), alpha(accent,0.27));
    } else {
        tile(canvas, x, y, w, h, dp, hov, primary || active);
    }
    if let Some(ic) = icon {
        let px = 13.5 * dp;
        let available = (w - 34. * dp).max(1.);
        let px = px * (available / canvas.measure(px, true, modern, label).max(1.)).min(1.);
        let label_w = canvas.measure(px, true, modern, label);
        let start = x + (w - label_w - 22. * dp) * 0.5;
        draw_icon(canvas, ic, start + 7. * dp, y + h * 0.5, 15. * dp, fg);
        canvas.text(start + 22. * dp, y + (h - px) * 0.5, px, true, modern, label, fg, false);
    } else {
        let px = 13.5 * dp;
        let px = px * ((w - 14. * dp) / canvas.measure(px, true, modern, label).max(1.)).min(1.);
        canvas.text_centered_in(x, y, w, h, px, true, modern, label, fg, false);
    }
    ui.hits.push(HitRegion { x, y, w, h, action });
}
