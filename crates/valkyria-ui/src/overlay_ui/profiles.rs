//! Profile selection, sharing and management.

use super::{BAD, BAD_SOFT, HitAction, INK, LINE, OverlayUiState, WHITE};
use super::canvas::Canvas;
use super::icons::{IconKind, draw_icon};
use super::motion::{alpha, mix};
use super::widgets::draw_pill_button;
use crate::overlay_state::OverlayRuntime;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_profiles_page(
    canvas: &mut Canvas<'_>,
    runtime: &OverlayRuntime,
    ui: &mut OverlayUiState,
    x: f32,
    y_top: f32,
    w: f32,
    y_bottom: f32,
    mouse_x: f32,
    mouse_y: f32,
    dp: f32,
) -> f32 {
    let accent = super::native::accent(runtime, 1.0);
    let accent_soft = super::native::accent(runtime, 0.20);
    let modern = canvas.modern_menu;
    let theme = super::native::Theme::new(runtime);
    let mut cy = y_top - runtime.scroll_y + 6. * dp;

    canvas.text(
        x,
        cy,
        14. * dp,
        false,
        modern,
        "Each profile keeps its own enabled mods, settings and HUD layout.",
        super::INK_2,
        false,
    );
    cy += 31.0 * dp;

    // Action row: + New profile | Copy Share Code (HIL1) | Paste Share Code (Ctrl+V)
    let btn_h = 36.0 * dp;
    draw_pill_button(
        canvas,
        ui,
        x,
        cy,
        118.0 * dp,
        btn_h,
        Some(IconKind::Plus),
        "New profile",
        false,
        true,
        accent,
        accent_soft,
        mouse_x,
        mouse_y,
        dp,
        HitAction::NewProfile,
    );
    draw_pill_button(
        canvas,
        ui,
        x + 126.0 * dp,
        cy,
        138.0 * dp,
        btn_h,
        None,
        "Copy share code",
        false,
        false,
        accent,
        accent_soft,
        mouse_x,
        mouse_y,
        dp,
        HitAction::CopyShareCode,
    );
    draw_pill_button(
        canvas,
        ui,
        x + 272.0 * dp,
        cy,
        178.0 * dp,
        btn_h,
        None,
        "Import with Ctrl V",
        false,
        false,
        accent,
        accent_soft,
        mouse_x,
        mouse_y,
        dp,
        HitAction::ImportShareCodeHint,
    );
    cy += btn_h + 14.0 * dp;

    let item_h = 72.0 * dp;
    let can_delete = runtime.store.profiles.len() > 1;
    for (name, profile) in &runtime.store.profiles {
        if cy + item_h >= y_top && cy <= y_bottom {
            let active = *name == runtime.store.active_profile;
            let hot = (x..x+w).contains(&mouse_x) && (cy..cy+item_h).contains(&mouse_y)
                && (y_top..y_bottom).contains(&mouse_y);
            let tint = if active { 0.14 } else if hot { 0.065 } else { 0. };
            let fill = alpha(mix(theme.card, accent, tint), if canvas.glass { 0.88 } else { 1. });
            let edge = if active { alpha(accent, 0.48) } else if hot { alpha(accent, 0.24) } else { LINE };
            canvas.panel([x, cy, w, item_h], 12. * dp, dp, fill, edge);
            let mark = x + 36. * dp;
            let mid = cy + item_h * 0.5;
            let radius = if modern { 10. * dp } else { 0. };
            let icon_alpha=if canvas.light {0.16}else{1.};
            let icon_ink = if canvas.light { accent } else { super::menu::bar_ink(accent, WHITE) };
            canvas.push_solid(|d| {
                let fill = if active { alpha(accent, icon_alpha) } else { alpha(accent, 0.09) };
                d.push_rounded_rect(mark - 21. * dp, mid - 21. * dp, 42. * dp, 42. * dp, radius, fill);
            });
            if active && modern && canvas.modern_font.is_some() {
                super::icons::symbol(canvas, crate::modern_font::Symbol::Enabled, mark, mid, 23. * dp, icon_ink);
            } else {
                draw_icon(canvas, IconKind::User, mark, mid, 22. * dp, if active { icon_ink } else { INK });
            }
            let left = x + 72. * dp;
            let font = modern || !name.is_ascii();
            let available = w - 390. * dp;
            let mut title = name.as_str();
            while !title.is_empty() && canvas.measure(17. * dp, true, font, title) > available {
                title = &title[..title.char_indices().next_back().unwrap().0];
            }
            canvas.text(left, cy + 15. * dp, 17. * dp, true, font, title, INK, false);
            let sub = format!("{} mods enabled", profile.enabled_count());
            canvas.text(left, cy + 42. * dp, 13. * dp, false, modern, &sub, super::INK_2, false);

            let mut rx = x + w - 16. * dp;
            let by = cy + (item_h - btn_h) * 0.5;
            if can_delete {
                let dw = 72. * dp;
                rx -= dw;
                draw_pill_button(
                    canvas,
                    ui,
                    rx,
                    by,
                    dw,
                    btn_h,
                    None,
                    "Delete",
                    false,
                    false,
                    BAD,
                    BAD_SOFT,
                    mouse_x,
                    mouse_y,
                    dp,
                    HitAction::DeleteProfile(name.clone()),
                );
                rx -= 8. * dp;
            }
            let dup_w = 94. * dp;
            rx -= dup_w;
            draw_pill_button(
                canvas,
                ui,
                rx,
                by,
                dup_w,
                btn_h,
                None,
                "Duplicate",
                false,
                false,
                accent,
                accent_soft,
                mouse_x,
                mouse_y,
                dp,
                HitAction::DuplicateProfile(name.clone()),
            );
            rx -= 8. * dp;
            let use_w = 104. * dp;
            rx -= use_w;
            draw_pill_button(
                canvas,
                ui,
                rx,
                by,
                use_w,
                btn_h,
                None,
                if active { "Active" } else { "Use profile" },
                active,
                false,
                accent,
                accent_soft,
                mouse_x,
                mouse_y,
                dp,
                HitAction::SelectProfile(name.clone()),
            );
        }
        cy += item_h + 12. * dp;
    }

    (cy + runtime.scroll_y - y_top) + 12.0 * dp
}
