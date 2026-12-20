//! Mods window, category filters and card grid.

use super::{
    BAD, ColorPicker, ColorTarget, DARK_INK, HitAction, HitRegion, INK, INK_2, INK_3, LINE_2, MENU_H, MENU_PAD,
    MENU_W, OverlayUiState, WHITE, navigation,
};
use super::canvas::Canvas;
use super::icons::{IconKind, draw_icon};
use super::keybinds::render_keybinds_page;
use super::motion::{alpha, ease, mix, preview};
use super::navigation::draw_star;
use super::preferences::render_prefs_page;
use super::profiles::render_profiles_page;
use super::settings::render_mod_settings;
use super::widgets::{theme_rgb, tile};
use crate::overlay_state::{ModCategory, ModId, OverlayPage, OverlayRuntime, OverlayTelemetry, rgb_u8};

/// Shade an existing rounded surface in place, keeping the SDF corner mask and alpha intact.
fn surface_gradient(
    list: &mut crate::quad::UiDrawList, start: usize, y: f32, height: f32,
    top: [f32; 4], bottom: [f32; 4],
) {
    for v in &mut list.vertices[start..] {
        v.color = mix(top, bottom, ((v.pos[1] - y) / height).clamp(0., 1.));
    }
}

/// Ramp the fade in as content moves behind an edge, so even a fractional scroll
/// cannot suddenly erase the first or last row.
fn edge_opacity(distance: f32, hidden: f32, depth: f32) -> f32 {
    let remaining = (1. - distance / depth).clamp(0., 1.);
    1. - remaining * (hidden / depth).clamp(0., 1.)
}

pub(super) fn frame_bounds(width: f32, height: f32, dp: f32) -> [f32; 4] {
    let w = ((MENU_W + 166.) * dp).min(width * 0.94 - 2. * MENU_PAD * dp).max(MENU_W * dp);
    let h = MENU_H * dp;
    let inset = (MENU_PAD * dp).round();
    [((width-w)*0.5).round()-inset, ((height-h)*0.5).round()-inset, w+2.*inset, h+2.*inset]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_mod_menu(
    canvas: &mut Canvas<'_>,
    runtime: &mut OverlayRuntime,
    ui: &mut OverlayUiState,
    tel: &OverlayTelemetry,
    screen_width_px: f32,
    screen_height_px: f32,
    mouse_x: f32,
    mouse_y: f32,
    dp: f32,
) {
    let accent = runtime.store.accent_rgba(1.0);
    let modern = canvas.modern_menu;
    let glass = canvas.glass;

    // Display the grid behind the picker without changing the saved colors or active page.
    let preview_grid = runtime.color_picker.as_ref().is_some_and(ColorPicker::previews_grid);
    let (page, settings) =
        if preview_grid { (OverlayPage::Mods, None) } else { (runtime.page, runtime.active_mod_settings) };
    let (mouse_x, mouse_y) = if preview_grid { (-1., -1.) } else { (mouse_x, mouse_y) };
    let background = theme_rgb(runtime, ColorTarget::MenuBackground);
    // The full-screen hit sits behind the frame and every interactive control.
    ui.hits.push(HitRegion { x: 0., y: 0., w: screen_width_px, h: screen_height_px, action: HitAction::ScrimClose });

    let catalog = runtime.store.prefs.catalog_layout();
    let bounds = frame_bounds(screen_width_px,screen_height_px,dp);
    let [frame_left, frame_top, frame_width, frame_height] = bounds;
    let inset = (MENU_PAD * dp).round();
    let menu_left = frame_left + inset;
    let menu_top = frame_top + inset;
    let menu_width = frame_width - 2. * inset;
    let menu_height = frame_height - 2. * inset;
    let theme=super::native::Theme::new(runtime);
    let wide=runtime.store.prefs.wide_sidebar();
    let rail = if catalog && !wide { super::native::rail_width(runtime,frame_height) } else { 207. * dp + inset };
    let stroke = dp.round().max(1.);
    let radius = if modern { 18. * dp } else { 0. };
    canvas.shadow(bounds, radius, 25. * dp, if glass { 0.16 } else if modern { 0.32 } else { 0.55 });
    canvas.push_solid(|d| {
        let start = d.vertices.len();
        let base = rgb_u8(background, 0.81);
        d.push_rounded_rect(frame_left, frame_top, frame_width, frame_height, radius, base);
        if glass {
            // Keep the tint linked to the live user colour picker.
            let density = runtime.store.prefs.glass_opacity as f32 * 0.01;
            let density = if runtime.store.prefs.dim_backdrop { density } else { 0.4 + 0.6 * density };
            let density = if runtime.store.prefs.light_menu() {
                0.74 + 0.23 * density
            } else {
                // Preserve visible glass at low opacity without losing secondary text in bright scenes.
                density + (0.92 - density).max(0.) * 0.32
            };
            let prefs = &runtime.store.prefs;
            let palette = prefs.menu_palette.unwrap_or(runtime.launcher_theme);
            let tint = if prefs.inherits_background() && background == palette.launcher_colors().background {
                mix(base, palette.glass_style().fill, 0.53)
            } else if background == crate::overlay_state::DEFAULT_MENU_BG {
                [0.026, 0.055, 0.113, 1.]
            } else { base };
            let top = alpha(mix(tint, super::catalog::accent(runtime), 0.072), density - 0.03);
            let bottom = alpha(tint, density + 0.04);
            surface_gradient(d, start, frame_top, frame_height, top, bottom);
        } else if catalog {
            let surface=theme.base;
            surface_gradient(d, start, frame_top, frame_height, surface, surface);
        } else if modern {
            // Busy scenes need a little more contrast when the dimmer is off.
            let extra = if runtime.store.prefs.dim_backdrop { 0. } else { 0.10 };
            let standard = background == crate::overlay_state::DEFAULT_MENU_BG;
            let surface = if standard { [0.163, 0.192, 0.244, 1.] } else { base };
            let top = alpha(mix(surface, accent, if standard { 0.055 } else { 0.035 }), 0.81 + extra);
            let bottom = alpha(mix(surface, WHITE, if standard { 0.012 } else { 0.02 }), 0.84 + extra);
            surface_gradient(d, start, frame_top, frame_height, top, bottom);
        }
        let sidebar = if catalog {theme.sidebar} else if modern { mix([0.24, 0.27, 0.34, 1.], accent, 0.065) } else { DARK_INK };
        d.push_rounded_rect_corners(
            frame_left, frame_top, rail, frame_height, radius,
            true, false, false, true, alpha(sidebar, if glass {0.68} else if catalog {1.} else if modern { 0.24 } else { 0.32 }),
        );
        let seam = if glass { alpha(INK, 0.15) } else if modern { alpha(INK, 0.07) } else { LINE_2 };
        d.push_rect(frame_left + rail, frame_top, dp.max(1.), frame_height, seam);
        if !modern {
            d.push_border(frame_left, frame_top, frame_width, frame_height, stroke, alpha(INK, 0.18));
        }
    });
    canvas.accent_frame(bounds, radius, runtime);
    ui.hits.push(HitRegion { x: frame_left, y: frame_top, w: frame_width, h: frame_height, action: HitAction::ModalConsume });
    // Lift the whole header while keeping the window centred and preserving the bottom inset.
    let menu_bottom = menu_top + menu_height;
    let menu_top = menu_top - (10. * dp).round();
    let grid = page == OverlayPage::Mods && settings.is_none();
    if catalog && wide {
        super::catalog::sidebar(canvas, runtime, ui, tel, page, [menu_left, menu_top], [mouse_x, mouse_y], dp, preview_grid);
    } else if catalog {
        super::native::catalog_rail(canvas, ui, runtime, tel, bounds, [mouse_x, mouse_y]);
    } else {
        navigation::sidebar(canvas, ui, page, [menu_left, menu_top], [mouse_x, mouse_y], dp, accent);
    }
    let content_left = frame_left + rail + inset;
    let content_width = menu_left + menu_width - content_left;
    let gap = 12. * dp;
    let side = 40. * dp;
    let button_y = menu_top + (51. * dp - side) * 0.5;
    let exit_x = content_left + content_width - side;
    if !grid {
        let back = HitRegion {
            x: content_left, y: button_y, w: side, h: side,
            action: if settings.is_some() { HitAction::BackToMods } else { HitAction::NavPage(OverlayPage::Mods) },
        };
        let over = back.contains(mouse_x, mouse_y);
        let emphasis = ui.motion.toolbar_hover(0, over);
        let tint = super::catalog::accent(runtime);
        if modern && emphasis > 0.005 {
            canvas.push_solid(|d| d.push_rounded_rect(back.x, back.y, side, side, 10. * dp, alpha(tint, 0.14 * emphasis)));
        }
        draw_icon(canvas, IconKind::Back, back.x + back.w * 0.5, back.y + side * 0.5, 21. * dp, mix(INK, tint, emphasis));
        let left = back.x + back.w + 6. * dp;
        ui.hits.push(back);
        if let Some(id) = settings {
            super::settings::render_mod_header(
                canvas, runtime, ui, id, [left, button_y, exit_x - gap - left, side], [mouse_x, mouse_y], dp,
            );
        } else {
            let name = match page {
                OverlayPage::Mods => "Mods",
                OverlayPage::Preferences => "Preferences",
                OverlayPage::Profiles => "Profiles",
                OverlayPage::Keybinds => "Keybinds",
            };
            canvas.text(left, button_y + (side - 23. * dp) * 0.5, 23. * dp, true, modern, name, WHITE, !modern);
        }
        canvas.push_solid(|d| d.push_rect(content_left, menu_top + 62. * dp, content_width, dp.max(1.), LINE_2));
    }

    {
        let x = exit_x;
        let over = mouse_x >= x && mouse_x < x + side && mouse_y >= button_y && mouse_y < button_y + side;
        let hover = ui.motion.toolbar_hover(1, over);
        if !modern {
            tile(canvas, x, button_y, side, side, dp, over, false);
        } else {
            let ink = if canvas.light { DARK_INK } else { WHITE };
            canvas.push_solid(|d| {
                d.push_rounded_rect(x, button_y, side, side, 10. * dp,
                    mix(alpha(ink, 0.042), alpha(BAD, 0.16), hover));
                d.push_rounded_border(x, button_y, side, side, 10. * dp, false,
                    mix(alpha(ink, 0.10), alpha(BAD, 0.27), hover));
            });
        }
        draw_icon(
            canvas,
            IconKind::Close,
            x + side * 0.5,
            button_y + side * 0.5,
            20. * dp,
            mix(INK, BAD, hover),
        );
        ui.hits.push(HitRegion { x, y: button_y, w: side, h: side, action: HitAction::CloseMenu });
    }

    let mut page_top = menu_top + 72. * dp;
    if grid && catalog {
        super::catalog::header(canvas, runtime, ui, tel, [content_left, menu_top, exit_x-gap-content_left], [mouse_x,mouse_y], dp,preview_grid);
        if !wide {
            navigation::categories(canvas, runtime, ui, [content_left, menu_top+50.*dp, content_width],
                [mouse_x,mouse_y], dp, preview_grid, &tel.server_host);
            page_top = menu_top + 114.*dp;
        }
    } else if grid {
        let query = if preview_grid { "" } else { runtime.search_query.as_str() };
        let focus = ui.motion.focus;
        let expanded = if query.is_empty() { focus } else { 1. };
        let search_w = side + 176. * dp * expanded;
        let search_x = exit_x - 8. * dp - search_w;
        let search_h = side;
        let mid = button_y + search_h * 0.5;
        let search = HitRegion { x: search_x, y: button_y, w: search_w, h: search_h, action: HitAction::FocusSearch };
        let over = search.contains(mouse_x, mouse_y);
        if !query.is_empty() {
            tile(canvas, search_x, button_y, search_w, search_h, dp, over, runtime.search_focused);
        }
        let icon = if over || runtime.search_focused { WHITE } else { INK_2 };
        draw_icon(canvas, IconKind::Search, search_x + side * 0.5, mid, 20. * dp, icon);
        ui.hits.push(search);
        let left = search_x + 36. * dp;
        let px = 14. * dp;
        let right = search_x + search_w;
        if !query.is_empty() {
            draw_icon(canvas, IconKind::Close, right - 19. * dp, mid, 16. * dp, INK);
            ui.hits.push(HitRegion {
                x: right - search_h,
                y: button_y,
                w: search_h,
                h: search_h,
                action: HitAction::ClearSearch,
            });
        }
        let mut query = query;
        let smooth = modern || !query.is_ascii();
        while !query.is_empty() && canvas.measure(px, false, smooth, query) > right - search_h - left {
            query = &query[query.chars().next().unwrap().len_utf8()..];
        }
        let tw = canvas.text(left, mid - px * 0.5, px, false, smooth, query, INK, !modern);
        if runtime.search_focused && expanded > 0.15 && tel.elapsed_secs.fract() < 0.58 {
            canvas.push_solid(|d| d.push_rect(left + tw, mid - 10. * dp, 2. * dp, 20. * dp, WHITE));
        }
        navigation::categories(
            canvas,
            runtime,
            ui,
            [content_left, menu_top, search_x - content_left - gap],
            [mouse_x, mouse_y],
            dp,
            preview_grid,
            &tel.server_host,
        );
    }

    // Full-width pages share one surface from the pinned switch to the last row.
    // The title and keybind remain in the regular fixed header.
    let grouped = settings.filter(|&id| super::settings::grouped(canvas, id));
    let layer = canvas.batches.batches.len();
    let group_top = page_top;
    if let Some(id) = grouped {
        // Reserve the backing layer now. Otherwise the label can merge into the
        // preceding header text batch and be covered by the panel drawn later.
        canvas.batches.batches.push((crate::screens::ScreenTexture::Solid, crate::quad::UiDrawList::new()));
        super::settings::enabled_row(canvas, runtime, ui, id, [content_left, page_top, content_width], dp);
        page_top += super::settings::ENABLED_HEIGHT * dp;
    }
    // Scrollable Page Viewport
    let inset = if grouped.is_some() { 20. * dp } else { 0. };
    let page_x = content_left + inset;
    let page_w = content_width - 2. * inset;
    let page_bottom = if page == OverlayPage::Preferences && settings.is_none() {
        // Keep appearance controls fixed and outside the scrolling settings viewport.
        super::native::appearance(canvas, ui, runtime, [content_left, menu_left + menu_width, menu_bottom], [mouse_x,mouse_y], dp);
        menu_bottom - 74. * dp
    } else if grid && catalog {
        let bottom = menu_bottom - 35.*dp;
        super::catalog::footer(canvas,runtime,tel,[content_left,bottom,content_width],dp);
        bottom
    } else { menu_bottom };
    let page_h = (page_bottom - page_top).max(60.0);
    ui.scroll_area = Some([page_x, page_top, page_w, page_h]);
    canvas.clip_y = Some((page_top, page_bottom));

    let content_hit_start = ui.hits.len();
    let content_mark = canvas.vertex_mark();
    let content_h = match (page, settings) {
        (OverlayPage::Mods, None) => {
            render_mods_grid(canvas, runtime, ui, tel, page_x, page_top, page_w, page_bottom, mouse_x, mouse_y, dp)
        }
        (OverlayPage::Mods, Some(mod_id)) => render_mod_settings(
            canvas,
            runtime,
            ui,
            tel,
            mod_id,
            page_x,
            page_top,
            page_w,
            page_bottom,
            mouse_x,
            mouse_y,
            dp,
        ),
        (OverlayPage::Profiles, _) => {
            render_profiles_page(canvas, runtime, ui, page_x, page_top, page_w, page_bottom, mouse_x, mouse_y, dp)
        }
        (OverlayPage::Keybinds, _) => {
            render_keybinds_page(canvas, runtime, ui, page_x, page_top, page_w, page_bottom, mouse_x, mouse_y, dp)
        }
        (OverlayPage::Preferences, _) => {
            render_prefs_page(canvas, runtime, ui, page_x, page_top, page_w, page_bottom, mouse_x, mouse_y, dp)
        }
    };

    // Fade the new page in place so clickable rows stay under the pointer.
    if !grid && ui.motion.page < 0.999 {
        canvas.modulate_since(content_mark, |_| 0.56 + 0.44 * ui.motion.page);
    }
    if grouped.is_some() {
        let panel = &mut canvas.batches.batches[layer].1;
        let height = (page_top - group_top) + (content_h + 9. * dp).min(page_h);
        let edge = if canvas.light { DARK_INK } else { INK };
        panel.push_rounded_rect(content_left, group_top, content_width, height, 14. * dp,
            alpha(theme.card, if glass { 0.86 } else { 1. }));
        panel.push_rounded_border(content_left, group_top, content_width, height, 14. * dp, false, alpha(edge, 0.10));
    }
    // Scrollable controls must never intercept clicks on the fixed header.
    for hit in &mut ui.hits[content_hit_start..] {
        let end = (hit.y + hit.h).min(page_bottom);
        hit.y = hit.y.max(page_top);
        hit.h = (end - hit.y).max(0.);
    }
    ui.hits.retain(|hit| hit.h > 0.);
    canvas.clip_y = None;
    ui.max_scroll_y = (content_h - page_h).max(0.0);
    if !preview_grid {
        runtime.scroll_y = runtime.scroll_y.clamp(0.0, ui.max_scroll_y);
    }

    // Sleek vertical scrollbar thumb when content overflows
    if ui.max_scroll_y > 1.0 {
        let track_x = (content_left + content_width + 8. * dp).round();
        let thumb_h = ((page_h / content_h) * page_h).clamp(28.0 * dp, page_h);
        let frac = (if grid { ui.motion.grid_scroll } else { runtime.scroll_y } / ui.max_scroll_y).clamp(0., 1.);
        let thumb_y = page_top + frac * (page_h - thumb_h);
        let ink = if canvas.light { DARK_INK } else { INK };
        let stroke = (3. * dp).round().max(2.);
        canvas.push_solid(|d| {
            d.push_rounded_rect(track_x, page_top, stroke, page_h, stroke * 0.5, alpha(ink, 0.06));
            d.push_rounded_rect(track_x, thumb_y.round(), stroke, thumb_h.round(), stroke * 0.5, alpha(ink, 0.36));
        });
    }
}

pub(super) fn matches_query(id: ModId, query: &str) -> bool {
    if query.is_empty() { return true; }
    static INDEX: std::sync::LazyLock<[[String; 3]; ModId::ALL.len()]> =
        std::sync::LazyLock::new(|| ModId::ALL.map(|id| {
            let meta = id.meta();
            [meta.name, meta.desc, super::catalog::labels(id).0].map(str::to_ascii_lowercase)
        }));
    id.search_haystack().contains(query)
        || super::catalog::labels(id).1.contains(query)
        || INDEX[id as usize].iter().any(|field| field.contains(query))
}

pub(super) fn filtered_mods<'a>(
    rt: &'a OverlayRuntime,
    category: ModCategory,
    query: &'a str,
    host: &'a str,
) -> impl Iterator<Item = ModId> + 'a {
    ModId::ALL.into_iter().filter(move |&id| category.matches(id, rt, host) && matches_query(id, query))
}

pub(super) fn ordered_mods(rt:&OverlayRuntime, category:ModCategory, query:&str,host:&str)->Vec<ModId>{
    let mut list:Vec<_>=filtered_mods(rt,category,query,host).collect();
    if rt.store.prefs.native_pin {list.sort_by_key(|m|!rt.store.prefs.favorites.contains(m));}
    list
}

pub(super) fn bar_ink(fill: [f32; 4], light: [f32; 4]) -> [f32; 4] {
    if fill[0] * 0.299 + fill[1] * 0.587 + fill[2] * 0.114 > 0.57 { DARK_INK } else { light }
}

// Both the mod browser and the HUD chooser use the profile's accent and card colors.
pub(super) fn card_surface(
    canvas: &mut Canvas<'_>,
    [cx, cy, width, body_h, bar_h]: [f32; 5],
    dp: f32,
    card: [f32; 4],
    accent: [f32; 4],
    [hover, level]: [f32; 2],
    over_bar: bool,
) -> [f32; 4] {
    if canvas.glass {
        let color = mix(card, accent, 0.17 * level + 0.045 * hover);
        let edge = mix(INK, accent, 0.46 * level);
        let body = alpha(color, 0.29 + hover * 0.16);
        let strip = alpha(mix(card, accent, 0.55 * level), 0.36 + level * 0.18);
        let strip = mix(strip, alpha(WHITE,0.64), if over_bar {0.12} else {0.02});
        let radius = 12. * dp;
        canvas.push_solid(|d| {
            let start = d.vertices.len();
            d.push_rounded_rect_corners(cx, cy, width, body_h, radius, true, true, false, false, body);
            surface_gradient(d, start, cy, body_h, mix(body, alpha(WHITE,0.5), 0.108 + hover*0.10), body);
            d.push_rounded_rect_corners(cx, cy+body_h, width, bar_h, radius, false, false, true, true, strip);
            d.push_rect(cx,cy+body_h,width,dp.max(1.),alpha(edge,0.11 + level*0.18));
            let rim = d.vertices.len();
            d.push_rounded_border(cx,cy,width,body_h+bar_h,radius,false,edge);
            surface_gradient(d,rim,cy,body_h+bar_h,
                alpha(edge,0.26+0.22*level+hover*0.39),alpha(edge,0.12+0.12*level+hover*0.23));
        });
        return mix(INK_2,WHITE,0.35+0.65*level.max(hover));
    }
    let bg = mix(card, alpha(mix(card, WHITE, 0.065), 0.82), hover);
    let edge = alpha(mix(INK, accent, hover * 0.55), 0.15 + 0.55 * hover);
    let bar = mix([0.19, 0.215, 0.26, 0.74], mix(accent, DARK_INK, 0.10), level);
    let bar = mix(bar, WHITE, if over_bar { 0.11 } else { 0.035 * hover });
    let modern = canvas.modern_menu;
    canvas.push_solid(|d| {
        if modern {
            let radius = 13. * dp;
            let start = d.vertices.len();
            d.push_rounded_rect_corners(cx, cy, width, body_h, radius, true, true, false, false, bg);
            let face = alpha(mix(bg, WHITE, 0.14 + hover * 0.035), 0.67 + hover * 0.12);
            let edge_light = mix(face, WHITE, 0.025);
            surface_gradient(d, start, cy, body_h, edge_light, face);
            d.push_radial_fade(cx, cy, width, body_h, [0.02, 0.03, 0.07, 0.22 - hover * 0.10]);
            let start = d.vertices.len();
            let neutral = alpha(mix(card, WHITE, 0.215), 0.69);
            let fill = mix(neutral, bar, level);
            let fill = mix(fill, WHITE, if over_bar { 0.09 * (1. - level) } else { 0. });
            d.push_rounded_rect_corners(cx, cy + body_h, width, bar_h, radius, false, false, true, true, fill);
            surface_gradient(d, start, cy + body_h, bar_h, mix(fill, WHITE, 0.055 * level), fill);
            d.push_rounded_border(cx, cy, width, body_h + bar_h, radius, false, alpha(edge, 0.06 + 0.26 * hover));
        } else {
            d.push_rect(cx, cy, width, body_h, bg);
            d.push_border(cx, cy, width, body_h, dp.round().max(1.), edge);
            d.push_rect(cx, cy + body_h, width, bar_h, bar);
        }
    });
    bar_ink(bar, mix(INK_2, WHITE, level.max(hover)))
}

#[allow(clippy::too_many_arguments)]
fn render_mods_grid(
    canvas: &mut Canvas<'_>,
    runtime: &OverlayRuntime,
    ui: &mut OverlayUiState,
    tel: &OverlayTelemetry,
    x: f32,
    y_top: f32,
    w: f32,
    y_bottom: f32,
    mouse_x: f32,
    mouse_y: f32,
    dp: f32,
) -> f32 {
    let preview_grid = runtime.color_picker.as_ref().is_some_and(ColorPicker::previews_grid);
    let q = runtime.search_query.trim().to_lowercase();
    let list: Vec<ModId> = if preview_grid {
        ModId::ALL.into_iter().filter(|&id|runtime.library().includes(id)).collect()
    } else {
        ordered_mods(runtime,runtime.category,&q,&tel.server_host)
    };

    let modern = canvas.modern_menu;
    if list.is_empty() {
        let msg = match runtime.category {
            _ if runtime.library().included_count()==0 => "Restore mods in the launcher under Browse.",
            ModCategory::Favorites if runtime.store.prefs.favorites.is_empty() => {
                "Click the star on a mod to add it here."
            }
            ModCategory::Enabled if q.is_empty() => "No mods currently enabled.",
            _ => "No matches. Try All mods or a different keyword.",
        };
        let mid = (y_top + y_bottom) * 0.5;
        if runtime.category == ModCategory::Favorites && runtime.store.prefs.favorites.is_empty() {
            draw_star(canvas, x + w * 0.5, mid - 32. * dp, 2. * dp, true, false, 0.);
        } else {
            draw_icon(canvas, IconKind::Search, x + w * 0.5, mid - 32. * dp, 34. * dp, INK_3);
        }
        canvas.text_centered_in(x, mid, w, 30. * dp, 15. * dp, false, modern, msg, INK_2, false);
        return 0.;
    }

    if runtime.store.prefs.catalog_layout() {
        return super::catalog::cards(canvas,runtime,ui,tel,&list,
            [x,y_top,w,y_bottom-y_top],[mouse_x,mouse_y],dp,preview_grid);
    }
    let gap = 19. * dp;
    let cols = 4usize;
    let card_w = (w - gap * (cols as f32 - 1.0)) / cols as f32;
    let card_h = 142. * dp;
    let bar_h = 42.0 * dp;
    let body_h = card_h - bar_h;
    let accent = runtime.store.accent_rgba(1.0);

    let rows = list.len().div_ceil(cols);
    let height = rows as f32 * (card_h + gap) - gap;
    let max_scroll = (height - (y_bottom - y_top)).max(0.);
    let scroll = if preview_grid { 0. } else { ui.motion.grid_scroll.clamp(0., max_scroll) };
    let fade_top = 26. * dp;
    let fade_bottom = 48. * dp;
    let card_rgb = theme_rgb(runtime, ColorTarget::CardBackground);
    let card = rgb_u8(card_rgb, 0.60);
    for (idx, id) in list.iter().copied().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let cx = x + (col as f32) * (card_w + gap);
        let enter = ease((ui.motion.age - row.min(2) as f32 * 0.022) / 0.19).min(ui.motion.page);
        let cy = y_top + row as f32 * (card_h + gap) - scroll + (1.0 - enter) * 11.0 * dp;
        if cy + card_h < y_top || cy > y_bottom {
            continue;
        }
        let mark = canvas.vertex_mark();
        let meta = id.meta();
        let cfg = runtime.store.profile().get(id);
        let blocked = runtime.blocked_reason(id, &tel.server_host);
        let on = cfg.enabled && blocked.is_none();
        let in_clip = mouse_y >= y_top && mouse_y <= y_bottom;
        let card_hov = in_clip && mouse_x >= cx && mouse_x <= cx + card_w && mouse_y >= cy && mouse_y <= cy + card_h;
        let hover = ui.motion.hover(id, card_hov);
        let level = ui.motion.mod_switch(id, on);
        let ink = card_surface(
            canvas,
            [cx, cy, card_w, body_h, bar_h],
            dp,
            card,
            accent,
            [hover, level],
            card_hov && mouse_y >= cy + body_h,
        );
        let center = cx + card_w * 0.5;
        if let Some(host) = blocked {
            draw_icon(canvas, IconKind::Lock, center, cy + 37. * dp, 23. * dp, INK_2);
            canvas.text_centered_in(
                cx,
                cy + 59. * dp,
                card_w,
                19. * dp,
                13. * dp,
                true,
                modern,
                &format!("Blocked on {host}"),
                BAD,
                false,
            );
        } else {
            let icon_mode = modern && canvas.modern_font.is_some();
            let reveal = if icon_mode { ((hover - 0.15) / 0.73).clamp(0., 1.) } else { 1. };
            let middle = cy + body_h * 0.5;
            if icon_mode && reveal < 1. {
                let color = mix(mix(INK_2, WHITE, 0.10), mix(INK, accent, 0.07), level);
                super::icons::symbol(
                    canvas, super::icons::mod_symbol(id), center, middle - 6. * dp * reveal,
                    (46. - 6. * reveal) * dp, alpha(color, 1. - reveal),
                );
            }
            canvas.fade(reveal, |c| {
                preview(
                    c, runtime, tel, &ui.motion, id, center,
                    middle + (6. * (1. - reveal) - 2. * hover) * dp,
                    dp * (1.03 + 0.06 * hover), hover,
                );
            });
            if modern && level > 0.01 && hover < 0.9 {
                let a = level * (1. - hover).powi(2);
                let (x, y) = (cx + 17. * dp, cy + 17. * dp);
                canvas.push_solid(|d| {
                    let dot = super::widgets::detail_ink(accent);
                    d.push_glow(x, y, 20. * dp, alpha(dot, 0.93 * a));
                    d.push_circle(x, y, 3.8 * dp, alpha(mix(dot, WHITE, 0.17), a));
                });
            }
        }
        if hover > 0.02 && blocked.is_none() {
            draw_icon(canvas, IconKind::Gear, cx + 17.0 * dp, cy + 17.0 * dp, 17.0 * dp, alpha(INK, hover));
        }
        let star = HitRegion {
            x: cx + card_w - 36. * dp,
            y: cy,
            w: 36. * dp,
            h: 36. * dp,
            action: HitAction::ToggleFavorite(id),
        };
        let starred = runtime.store.prefs.favorites.contains(&id);
        let over_star = in_clip && star.contains(mouse_x, mouse_y);
        let star_alpha = if !modern || starred || over_star { 1. } else { hover };
        canvas.fade(star_alpha, |c| draw_star(c, star.x + star.w * 0.5, cy + 18. * dp, dp, starred, over_star, hover));
        let px = (if modern && !canvas.minecraft_text { 18. } else { 16. }) * dp;
        let px = px * ((card_w - 14. * dp) / canvas.measure(px, true, modern, meta.name).max(1.)).min(1.);
        let fg = if blocked.is_some() { INK_3 } else { ink };
        canvas.text_centered_in(cx, cy + body_h, card_w, bar_h, px, true, modern, meta.name, fg, false);

        // Fade only clipped edges and let the actual backdrop show through. No extra render pass.
        if modern && scroll > 0. && cy < y_top + fade_top {
            canvas.modulate_since(mark, |y| edge_opacity(y - y_top, scroll, fade_top));
        }
        if modern && scroll < max_scroll && cy + card_h > y_bottom - fade_bottom {
            canvas.modulate_since(mark, |y| edge_opacity(y_bottom - y, max_scroll - scroll, fade_bottom));
        }

        // Hit regions (body opens settings, gear opens settings, bar toggles mod)
        let clipped_y0 = cy.max(y_top);
        let clipped_y1 = (cy + card_h).min(y_bottom);
        if clipped_y1 > clipped_y0 {
            let body_end = (cy + body_h).min(y_bottom);
            if body_end > clipped_y0 {
                ui.hits.push(HitRegion {
                    x: cx,
                    y: clipped_y0,
                    w: card_w,
                    h: body_end - clipped_y0,
                    action: HitAction::OpenModSettings(id),
                });
                ui.hits.push(star);
            }
            let bar_start = (cy + body_h).max(y_top);
            if clipped_y1 > bar_start {
                ui.hits.push(HitRegion {
                    x: cx,
                    y: bar_start,
                    w: card_w,
                    h: clipped_y1 - bar_start,
                    action: HitAction::ToggleMod(id),
                });
            }
        }
    }

    height
}
