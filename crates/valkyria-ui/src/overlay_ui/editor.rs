//! HUD selection, resize handles, snap guides and toolbar.

use super::canvas::Canvas;
use super::icons::{IconKind, draw_icon};
use super::motion::{alpha, mix};
use super::{
    BAD, DARK_INK, HitAction, HitRegion, HudLibrary, INK, INK_2, LibraryAction, OverlayUiState, WARN, WHITE,
    color, library, menu, resize,
};
use crate::overlay_state::{ModId, OverlayRuntime, OverlayTelemetry};
use crate::vanilla_hud::ScaledResolution;

/// Keep titles, dimensions and actions visible at the same time. The widget itself
/// keeps its own text font, size and color, independent of the inspector.
fn inspector(
    c: &mut Canvas<'_>,
    ui: &mut OverlayUiState,
    runtime: &OverlayRuntime,
    (id, _, _, ww, hh): (ModId, f32, f32, f32, f32),
    [x, y, w, h]: [f32; 4],
    [mx, my]: [f32; 2],
    s: f32,
    accent: [f32; 4],
) {
    let cfg = runtime.store.profile().get(id);
    let dark = !c.light;
    let edge = if dark { WHITE } else { DARK_INK };
    let theme = super::native::Theme::new(runtime);
    let panel = if dark { mix(theme.card, theme.base, 0.22) } else { theme.card };
    let muted = alpha(edge, 0.12);
    let danger = if dark { BAD } else { [0.74, 0.14, 0.24, 1.] };
    let lock = if dark { WARN } else { [0.65, 0.34, 0.04, 1.] };
    let highlight = if cfg.locked { lock } else { accent };
    c.shadow([x, y, w, h], 16. * s, 20. * s, 0.48);
    c.panel([x, y, w, h], 16. * s, s, panel, alpha(highlight, 0.32));
    ui.hits.push(HitRegion { x, y, w, h, action: HitAction::ModalConsume });

    let left = x + 14. * s;
    let right = x + w - 14. * s;
    let mid = y + 32. * s;
    let modern = c.modern_menu;
    c.push_solid(|d| {
        d.push_rounded_rect(left, mid - 18. * s, 36. * s, 36. * s, 10. * s, alpha(highlight, 0.135));
        d.push_rect(left, (y + 62. * s).round(), right - left, s.round().max(1.), muted);
    });
    let ic = if cfg.locked { IconKind::Lock } else { super::icons::mod_icon(id) };
    if !cfg.locked && modern && c.modern_font.is_some() {
        super::icons::symbol(c, super::icons::mod_symbol(id), left + 18. * s, mid, 22. * s, highlight);
    } else {
        draw_icon(c, ic, left + 18. * s, mid, 21. * s, highlight);
    }
    let text_x = left + 46. * s;
    let title = id.meta().name;
    let width = right - 110. * s - text_x;
    let size = 16. * s;
    let size = size * (width / c.measure(size, true, modern, title).max(1.)).min(1.);
    c.text(text_x, mid - 10. * s - size * 0.5, size, true, modern, title, INK, false);
    let dims = format!("{} × {} px", ww.round() as u32, hh.round() as u32);
    c.text(text_x, mid + 4. * s, 12.5 * s, false, modern, &dims, INK_2, false);

    let sx = right - 100. * s;
    c.panel([sx, mid - 16. * s, 100. * s, 32. * s], 9. * s, s, alpha(edge, 0.045), muted);
    c.text_centered_in(
        sx + 25. * s,
        mid - 16. * s,
        50. * s,
        32. * s,
        13. * s,
        true,
        modern,
        &format!("{:.0}%", cfg.scale * 100.),
        highlight,
        false,
    );
    for (i, direction) in [-1, 1].into_iter().enumerate() {
        let enabled = !cfg.locked
            && if direction < 0 { cfg.scale > resize::MIN_SCALE } else { cfg.scale < resize::MAX_SCALE };
        let bx = sx + i as f32 * 73. * s;
        let r = HitRegion {
            x: bx,
            y: mid - 16. * s,
            w: 27. * s,
            h: 32. * s,
            action: HitAction::EditorScale(id, direction),
        };
        let hover = ui.motion.editor_hover(i, enabled && r.contains(mx, my));
        let ink = if enabled { mix(c.foreground(INK), accent, hover) } else { alpha(edge, 0.26) };
        let cx = (bx + 13.5 * s).round();
        c.push_solid(|d| {
            d.push_rounded_rect(bx + s, mid - 14. * s, 25. * s, 28. * s, 8. * s, alpha(accent, 0.17 * hover));
            let stroke = (1.8 * s).round().max(1.);
            d.push_rect(cx - 5. * s, mid - stroke * 0.5, 10. * s, stroke, ink);
            if direction > 0 {
                d.push_rect(cx - stroke * 0.5, mid - 5. * s, stroke, 10. * s, ink);
            }
        });
        if enabled {
            ui.hits.push(r);
        }
    }

    let actions = [
        (IconKind::Gear, "Settings", HitAction::EditorToolSettings(id)),
        (IconKind::Lock, if cfg.locked { "Unlock" } else { "Lock" }, HitAction::EditorToolLock(id)),
        (IconKind::Reset, "Reset", HitAction::EditorToolReset(id)),
        (IconKind::EyeOff, "Hide", HitAction::EditorToolDisable(id)),
    ];
    let gap = 6. * s;
    let bw = (right - left - 3. * gap) * 0.25;
    for (i, (icon, label, action)) in actions.into_iter().enumerate() {
        let l = left + i as f32 * (bw + gap);
        let t = y + 74. * s;
        let r = HitRegion { x: l, y: t, w: bw, h: 54. * s, action };
        let hover = ui.motion.editor_hover(2 + i, r.contains(mx, my));
        let locked = i == 1 && cfg.locked;
        let hue = if i == 3 {
            danger
        } else if locked {
            lock
        } else {
            accent
        };
        let surface = if locked {
            0.14
        } else if i == 3 {
            0.055
        } else {
            0.045
        };
        let color = if locked || i == 3 { hue } else { mix(c.foreground(INK), accent, hover) };
        let fill = if locked || i == 3 { hue } else { mix(edge, hue, hover) };
        c.panel(
            [l, t, bw, r.h],
            10. * s,
            s,
            alpha(fill, surface + 0.105 * hover),
            alpha(hue, if locked { 0.44 } else { 0.06 + 0.32 * hover }),
        );
        draw_icon(c, icon, l + bw * 0.5, t + (17.5 - hover) * s, (19. + hover * 2.) * s, color);
        let px = 12.5 * s;
        let px = px * ((bw - 7. * s) / c.measure(px, true, modern, label).max(1.)).min(1.);
        c.text_centered_in(l, t + 29. * s, bw, 20. * s, px, true, modern, label, color, false);
        ui.hits.push(r);
    }
    color::quick_colors(c, ui, id, cfg, [left, y + 137. * s, right - left], s, [mx, my], accent);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_hud_editor_foreground(
    canvas: &mut Canvas<'_>,
    runtime: &OverlayRuntime,
    ui: &mut OverlayUiState,
    tel: &OverlayTelemetry,
    res: ScaledResolution,
    mouse_x: f32,
    mouse_y: f32,
    dp: f32,
) {
    let screen_width_px = res.display_width.max(1) as f32;
    let screen_height_px = res.display_height.max(1) as f32;
    let library_scale = dp;
    // The short toolbar can use larger labels than the full mod grid in a small window.
    let dp = (dp * 1.12)
        .max(0.78_f32.min(screen_width_px / 1024.))
        .min(screen_width_px / 724.)
        .min(screen_height_px / 412.);
    canvas.light = runtime.store.prefs.light_menu();
    canvas.glass = false;
    let accent = super::catalog::accent(runtime);
    let theme = super::native::Theme::new(runtime);
    let edge_ink = if canvas.light { DARK_INK } else { WHITE };
    let panel = mix(theme.card, theme.base, 0.40);
    let accent_soft = alpha(accent, 0.18);
    let tint = if canvas.light { accent } else { mix(accent, WHITE, 0.30) };
    let line = (2. * dp).round().max(1.);
    let pad = (5. * dp).round().max(2.);
    let selected = runtime.hud_rects.iter().copied().find(|r| Some(r.0) == runtime.editing_selected);
    let placement = runtime.hud_library.as_ref().and_then(HudLibrary::placement);
    let highlighted = placement.map(|p| p.0).or(runtime.editing_selected);
    // Keep the widget art unobscured. Corner marks indicate selection.
    for &(id, x, y, ww, hh) in &runtime.hud_rects {
        let active = Some(id) == highlighted;
        let over = mouse_x >= x && mouse_x <= x + ww && mouse_y >= y && mouse_y <= y + hh;
        let locked = runtime.store.profile().get(id).locked;
        let edge = if active {
            if locked { WARN } else { mix(accent, WHITE, 0.32) }
        } else if over {
            INK
        } else {
            alpha(INK, 0.21)
        };
        canvas.push_solid(|d| {
            let (l, r, t, b) = (x - pad, x + ww + pad, y - pad, y + hh + pad);
            if active || over {
                d.push_rounded_border(
                    l - 1.,
                    t - 1.,
                    r - l + 2.,
                    b - t + 2.,
                    6. * dp,
                    false,
                    alpha(DARK_INK, 0.82),
                );
            }
            d.push_rounded_border(l, t, r - l, b - t, 5. * dp, active && line >= 2., edge);
        });
    }

    // Magnetic accent-colored snap guide lines
    for g in &runtime.active_guides {
        canvas.push_solid(|d| {
            if g.vertical {
                d.push_rect(g.pos_px - 2.0, 0.0, 5.0, screen_height_px, accent_soft);
                d.push_rect(g.pos_px, 0.0, 1.25, screen_height_px, accent);
            } else {
                d.push_rect(0.0, g.pos_px - 2.0, screen_width_px, 5.0, accent_soft);
                d.push_rect(0.0, g.pos_px, screen_width_px, 1.25, accent);
            }
        });
    }

    if placement.is_some() {
        return;
    }

    if runtime.hud_library.is_none()
        && let Some((id, x, y, ww, hh)) = selected
        && !runtime.store.profile().get(id).locked
    {
        resize::handles(
            canvas,
            ui,
            id,
            [x, y, ww, hh],
            [screen_width_px, screen_height_px],
            [mouse_x, mouse_y],
            pad,
            dp,
            mix(accent, WHITE, 0.36),
        );
    }

    // Move the controls away from a selected widget along the top edge.
    let (add_icon, add_action) = if runtime.hud_library.is_some() {
        (IconKind::Close, HitAction::Library(LibraryAction::Close))
    } else {
        (IconKind::Plus, HitAction::AddHud)
    };
    // Leave room for the default coordinates and effects widgets in narrow windows.
    let compact = screen_width_px - 670. * dp < 452.;
    let add_label = if runtime.hud_library.is_some() { "Close" } else { "Add HUD" };
    let tools = [
        (Some(add_icon), add_label, if compact { 110. } else { 124. }, true, add_action),
        ((!compact).then_some(IconKind::Grid), "Mods", if compact { 67. } else { 100. }, false, HitAction::EditorOpenMods),
        ((!compact).then_some(IconKind::Magnet), if compact { "Snap" } else { "Snapping" },
            if compact { 94. } else { 164. }, runtime.store.prefs.snapping, HitAction::EditorToggleSnap),
        ((!compact).then_some(IconKind::Reset), "Reset layout", if compact { 120. } else { 150. }, false, HitAction::EditorResetLayout),
        (None, "Done", if compact { 82. } else { 92. }, false, HitAction::ExitEditor),
    ];
    let inset = 8. * dp;
    let tool_gap = 6. * dp;
    let bar_w =
        2. * inset + tools.iter().map(|tool| tool.2 * dp).sum::<f32>() + (tools.len() - 1) as f32 * tool_gap;
    let bar_h = 42. * dp + 2. * inset;
    let bx = ((screen_width_px - bar_w) * 0.5).round();
    let top = (12. + 8. * ui.motion.open) * dp;
    let dock_low = selected.is_some_and(|(_, x, y, ww, _)| y < top + bar_h + pad && x < bx + bar_w && x + ww > bx);
    let by = if dock_low { (screen_height_px - top - bar_h).max(0.) } else { top };
    let panel_border = alpha(edge_ink, 0.15);
    if let Some((_, _, _, ww, hh)) = selected
        && runtime.resizing_hud.is_some()
    {
        let label = format!("{} × {} px", ww.round() as u32, hh.round() as u32);
        let width = canvas.measure(13. * dp, true, canvas.modern_menu, &label) + 26. * dp;
        let left = (mouse_x - width * 0.5).clamp(0., (screen_width_px - width).max(0.));
        let ty = if mouse_y > 60. * dp { mouse_y - 52. * dp } else { mouse_y + 20. * dp };
        canvas.panel([left, ty, width, 32. * dp], 9. * dp, dp, panel, panel_border);
        canvas.text_centered_in(
            left,
            ty,
            width,
            32. * dp,
            13. * dp,
            true,
            canvas.modern_menu,
            &label,
            tint,
            !canvas.modern_menu,
        );
    }
    // Hide the inspector while the attached chooser owns the space below the toolbar.
    if runtime.hud_library.is_none()
        && let Some((id, x, y, ww, hh)) = selected
        && runtime.dragging_hud.is_none()
        && runtime.resizing_hud.is_none()
    {
        let width = 324. * dp;
        let height = 184. * dp;
        let margin = 17. * dp;
        let centered = x + (ww - width) * 0.5;
        let middle = y + (hh - height) * 0.5;
        // Prefer below, then above. Use a side when that keeps neighboring widgets visible.
        let candidates = [
            (centered, y + hh + margin),
            (centered, y - margin - height),
            (x + ww + margin, middle),
            (x - margin - width, middle),
        ];
        let mut best = (f32::INFINITY, margin, margin);
        for (cx, cy) in candidates {
            let left = cx.clamp(margin, (screen_width_px - width - margin).max(margin)).round();
            let crosses = left < bx + bar_w && left + width > bx;
            let min_y = if crosses && !dock_low { by + bar_h + margin } else { margin };
            let max_y =
                if crosses && dock_low { by - margin - height } else { screen_height_px - margin - height };
            let ty = cy.clamp(min_y, max_y.max(min_y)).round();
            let mut score = 0.;
            for &(widget, wx, wy, w, h) in &runtime.hud_rects {
                let x_overlap = (left + width).min(wx + w + pad) - left.max(wx - pad);
                let y_overlap = (ty + height).min(wy + h + pad) - ty.max(wy - pad);
                if x_overlap > 0. && y_overlap > 0. {
                    if widget == id {
                        score += screen_width_px * screen_height_px;
                    }
                    score += x_overlap * y_overlap;
                }
            }
            if score < best.0 {
                best = (score, left, ty);
            }
            if score == 0. {
                break;
            }
        }
        let (_, left, ty) = best;
        inspector(
            canvas,
            ui,
            runtime,
            (id, x, y, ww, hh),
            [left, ty, width, height],
            [mouse_x, mouse_y],
            dp,
            accent,
        );
    }

    let bounds = [bx, by, bar_w, bar_h];
    let modern = canvas.modern_menu;
    canvas.shadow(bounds, 14. * dp, 18. * dp, 0.46);
    canvas.panel(bounds, 15. * dp, dp.round().max(1.), panel, panel_border);
    ui.hits.push(HitRegion { x: bx, y: by, w: bar_w, h: bar_h, action: HitAction::ModalConsume });
    let mut x = bx + inset;
    for (idx, (icon, text, width, active, action)) in tools.into_iter().enumerate() {
        let width = width * dp;
        let y = by + inset;
        let height = bar_h - 2. * inset;
        let region = HitRegion { x, y, w: width, h: height, action };
        let over = region.contains(mouse_x, mouse_y);
        let add = matches!(region.action, HitAction::AddHud | HitAction::Library(LibraryAction::Close));
        let done = matches!(region.action, HitAction::ExitEditor);
        let hover = ui.motion.toolbar_hover(5 + idx, over);
        let snap = matches!(region.action, HitAction::EditorToggleSnap);
        let fill = if add {
            mix(accent, edge_ink, 0.09 * hover)
        } else if done {
            alpha(accent, 0.15 + 0.12 * hover)
        } else {
            alpha(edge_ink, 0.08 * hover)
        };
        canvas.push_solid(|d| {
            d.push_rounded_rect(x, y, width, height, 10. * dp, fill);
            if idx == 2 || idx == 3 {
                d.push_rect(
                    (x - tool_gap * 0.5).round(),
                    y + 10. * dp,
                    dp.max(1.),
                    height - 20. * dp,
                    panel_border,
                );
            }
        });
        let fg = if add {
            menu::bar_ink(fill, WHITE)
        } else if done || (snap && active) {
            tint
        } else {
            mix(canvas.foreground(INK), accent, hover)
        };
        let icon_space = if icon.is_some() || done { 25. * dp } else { 0. };
        let switch_space = if snap { 35. * dp } else { 0. };
        let px = 14.5 * dp;
        let px = px
            * ((width - icon_space - switch_space - 16. * dp) / canvas.measure(px, true, modern, text).max(1.))
                .min(1.);
        let tw = canvas.measure(px, true, modern, text);
        let left = x + (width - tw - icon_space - switch_space) * 0.5;
        let mid = y + height * 0.5;
        if add {
            canvas.light = false;
        }
        if let Some(ic) = icon {
            draw_icon(canvas, ic, left + 9. * dp, mid, (18. + hover) * dp, fg);
        } else if done {
            canvas.push_solid(|d| {
                d.push_solid_line(left + 3. * dp, mid, left + 7. * dp, mid + 4. * dp, 1.9 * dp, 0.55 * dp, fg);
                d.push_solid_line(
                    left + 7. * dp,
                    mid + 4. * dp,
                    left + 15. * dp,
                    mid - 5. * dp,
                    1.9 * dp,
                    0.55 * dp,
                    fg,
                );
            });
        }
        let tx = left + icon_space;
        canvas.text(tx, mid - px * 0.5, px, true, modern, text, fg, false);
        canvas.light = runtime.store.prefs.light_menu();
        if snap {
            let value = ui.motion.preference_switch(super::PrefField::Snapping, active);
            super::widgets::switch(canvas, [tx + tw + 22. * dp, mid], 14. * dp, value, accent, hover);
        }
        ui.hits.push(region);
        x += width + tool_gap;
    }
    if let Some(lib) = &runtime.hud_library {
        let join_y = if dock_low { by } else { by + bar_h };
        library::draw(
            canvas,
            runtime,
            lib,
            ui,
            tel,
            [screen_width_px * 0.5, join_y, screen_height_px],
            dock_low,
            [mouse_x, mouse_y],
            library_scale,
        );
    }
}
