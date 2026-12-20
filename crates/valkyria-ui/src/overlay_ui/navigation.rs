//! Right Shift navigation and pixel icons.
use super::{HitAction, HitRegion, INK_2, INK_3, LINE_2, OverlayUiState, RAISE_2, WHITE};
use super::canvas::Canvas;
use super::icons::{IconKind, draw_icon};
use super::menu::{bar_ink, filtered_mods};
use super::motion::{alpha, mix};
use crate::overlay_state::{ModCategory, OverlayPage, OverlayRuntime};
use crate::quad::UiDrawList;

pub(super) fn draw_star(c: &mut Canvas<'_>, cx: f32, cy: f32, dp: f32, starred: bool, over: bool, hover: f32) {
    if c.modern_menu && c.modern_font.is_some() {
        use crate::modern_font::Symbol;
        let (mark, color) = if starred {
            (Symbol::StarFilled, [1., 0.78, 0.28, 1.])
        } else {
            (Symbol::Star, alpha(INK_2, if over { 1. } else { 0.48 + 0.38 * hover }))
        };
        super::icons::symbol(c, mark, cx, cy, (18. + hover + if over { 2. } else { 0. }) * dp, color);
        return;
    }
    // Horizontal spans of a five-pointed pixel star, centered on the middle column.
    let spans = [0i32, 1, 1, 5, 4, 3, 2, 3, 3, 3];
    let unit = (dp * 1.6).max(1.);
    let color = if starred {
        mix([1., 0.78, 0.28, 1.], WHITE, if over { 0.35 } else { 0. })
    } else if over {
        WHITE
    } else {
        alpha(INK_2, 0.48 + 0.38 * hover)
    };
    c.push_solid(|d| {
        let span = |d: &mut UiDrawList, row: usize, from: i32, to: i32| {
            let x = (cx + (from as f32 - 0.5) * unit).round();
            let y = (cy + (row as f32 - 5.) * unit).round();
            let right = (cx + (to as f32 + 0.5) * unit).round();
            let bottom = (cy + (row as f32 - 4.) * unit).round();
            d.push_rect(x, y, right - x, bottom - y, color);
        };
        for (row, r) in spans.into_iter().enumerate() {
            if row >= 8 {
                let gap = if row == 8 { 1 } else { 3 };
                span(d, row, -r, -gap);
                span(d, row, gap, r);
            } else if starred || row == 0 {
                span(d, row, -r, r);
            } else {
                let inner = match row {
                    3 => 2,
                    7 => 2,
                    _ => r,
                };
                span(d, row, -r, -inner);
                span(d, row, inner, r);
                if row == 7 {
                    span(d, row, 0, 0);
                }
            }
        }
    });
}

pub(super) fn sidebar(
    c: &mut Canvas<'_>,
    ui: &mut OverlayUiState,
    page: OverlayPage,
    [x, y]: [f32; 2],
    [mx, my]: [f32; 2],
    dp: f32,
    accent: [f32; 4],
) {
    let tint = mix(accent, WHITE, 0.56);
    let modern = c.modern_menu;
    let glass = c.glass;
    let w = 190. * dp;
    let left = x + 8. * dp;
    let top = y + 140. * dp;
    let len = c.text(left, top, 12. * dp, true, modern, "SETTINGS", INK_3, false);
    c.push_solid(|d| d.push_rect(left + len + 12. * dp, top + 6. * dp, w - len - 24. * dp, dp.max(1.), LINE_2));
    for (label, icon, action, dy) in [
        ("Mods", IconKind::Grid, HitAction::NavPage(OverlayPage::Mods), 0.),
        ("Edit HUD", IconKind::Layout, HitAction::EnterEditor, 72.),
        (
            "Profiles",
            IconKind::User,
            HitAction::NavPage(OverlayPage::Profiles),
            168.,
        ),
        (
            "Keybinds",
            IconKind::Keyboard,
            HitAction::NavPage(OverlayPage::Keybinds),
            232.,
        ),
        (
            "Preferences",
            IconKind::Gear,
            HitAction::NavPage(OverlayPage::Preferences),
            296.,
        ),
    ] {
        let active = matches!(action,HitAction::NavPage(p) if p==page);
        let ty = y + dy * dp;
        let h = 51. * dp;
        let r = HitRegion { x, y: ty, w, h, action };
        let over = r.contains(mx, my);
        if active || over {
            c.push_solid(|d| {
                if glass {
                    let bg = if active { alpha(accent,if over {0.42} else {0.32}) } else { RAISE_2 };
                    d.push_glass([x,ty,w,h], 9.*dp, bg, alpha(tint,if active {0.61} else {0.22}));
                } else if modern {
                    let fill = if active { mix(accent, WHITE, if over { 0.09 } else { 0. }) } else { RAISE_2 };
                    d.push_rounded_rect(x, ty, w, h, 9. * dp, fill);
                } else if active {
                    d.push_rect(x, ty, w, h, alpha(accent, if over { 0.60 } else { 0.48 }));
                    d.push_rect(x, ty, 3. * dp, h, tint);
                } else {
                    d.push_rect(x, ty, w, h, RAISE_2);
                }
            });
        }
        let fg = if active && modern && !glass { bar_ink(accent, WHITE) } else if over || active { WHITE } else { INK_2 };
        draw_icon(
            c,
            icon,
            x + 24. * dp,
            ty + h * 0.5,
            23. * dp,
            if active && !modern { tint } else { fg },
        );
        c.text(x + 47. * dp, ty + 19. * dp, (if modern { 16. } else { 15. }) * dp, true, modern, label, fg, !modern);
        ui.hits.push(r);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn categories(
    c: &mut Canvas<'_>,
    rt: &OverlayRuntime,
    ui: &mut OverlayUiState,
    [x, y, w]: [f32; 3],
    [mx, my]: [f32; 2],
    dp: f32,
    preview: bool,
    host: &str,
) {
    let query = if preview {
        String::new()
    } else {
        rt.search_query.trim().to_lowercase()
    };
    let selected = if preview { ModCategory::All } else { rt.category };
    let accent = super::widgets::detail_ink(rt.store.accent_rgba(1.));
    let modern = c.modern_menu;
    let h = 51. * dp;
    let gap = 4. * dp;
    let smooth = modern && !c.minecraft_text && c.modern_font.is_some();
    let label = |cat: ModCategory| match cat {
        ModCategory::All => "All",
        ModCategory::Qol if !smooth => "QoL",
        _ => cat.label(),
    };
    // Size each hit region once, independently of the current search result counts.
    let widths = ModCategory::ALL.map(|cat| {
        c.measure(15. * dp, true, modern, label(cat)) + 7. * dp + c.measure(13. * dp, false, modern, "88")
    });
    let count_tabs = widths.len() as f32;
    let total = widths.iter().sum::<f32>();
    let available = w - (count_tabs - 1.) * gap;
    let scale = ((available - count_tabs * 12. * dp) / total.max(1.)).min(1.);
    let pad = (available - total * scale) / (2. * count_tabs);
    let unit = dp * scale;
    let mut tx = x;
    c.push_solid(|d| d.push_rect(x, y + h - dp, w, dp.max(1.), LINE_2));
    for (cat, width) in ModCategory::ALL.into_iter().zip(widths) {
        let tw = width * scale + 2. * pad;
        let hit = HitRegion { x: tx, y, w: tw, h, action: HitAction::SelectCategory(cat) };
        let over = hit.contains(mx, my);
        let active = cat == selected;
        let amount = ui.motion.category(cat, active);
        let fg = mix(if over { WHITE } else if rt.store.prefs.catalog_layout() { INK_2 } else { INK_3 }, WHITE, amount);
        let count = filtered_mods(rt, cat, &query, host).count().to_string();
        let left = tx + pad;
        let len = c.text(left, y + (h - 15. * unit) * 0.5, 15. * unit, true, modern, label(cat), fg, false);
        c.text(
            left + len + 7. * unit, y + (h - 13. * unit) * 0.5,
            13. * unit, false, modern, &count, mix(INK_3, INK_2, amount), false,
        );
        if active {
            let (offset, line_w) = ui.motion.tab((tx - x) / dp, tw / dp);
            c.push_solid(|d| d.push_rect(x + offset * dp, y + h - 2.5 * dp, line_w * dp, 2.5 * dp, accent));
        }
        ui.hits.push(hit);
        tx += tw + gap;
    }
}
