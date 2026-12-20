//! Widget chooser for the HUD editor. Position changes are previews until release.
use super::{
    BAD, ColorTarget, HitAction, HitRegion, INK, INK_2, INK_3, LINE_2, MENU_W, OverlayInput, OverlayUiState,
    RAISE_2, WARN, WHITE, infer_anchor, menu,
};
use super::canvas::Canvas;
use super::icons::{IconKind, draw_icon};
use super::input::compute_magnetic_snap;
use super::menu::card_surface;
use super::motion::{alpha, ease, mix, preview};
use super::widgets::{theme_rgb, tile};
use crate::overlay_state::{ModConfig, ModId, OverlayPage, OverlayRuntime, OverlayTelemetry, rgb_u8};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibraryFilter {
    #[default]
    All,
    Active,
    Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryAction {
    Close,
    Clear,
    Search,
    Filter(LibraryFilter),
    Widget(ModId),
    Hide(ModId),
}

#[derive(Clone, Debug)]
struct Grab {
    id: ModId,
    start: [f32; 2],
    position: Option<[f32; 2]>,
}

#[derive(Clone, Debug)]
pub struct HudLibrary {
    opened: f64,
    filter: LibraryFilter,
    query: String,
    grab: Option<Grab>,
    pub(super) sizes: [[f32; 2]; ModId::ALL.len()],
}

impl HudLibrary {
    pub(super) fn new(opened: f64) -> Self {
        Self {
            opened,
            filter: LibraryFilter::All,
            query: String::new(),
            grab: None,
            sizes: [[0.; 2]; ModId::ALL.len()],
        }
    }

    pub(super) fn placement(&self) -> Option<(ModId, f32, f32)> {
        let grab = self.grab.as_ref()?;
        let [x, y] = grab.position?;
        Some((grab.id, x, y))
    }

    fn results(&self, rt: &OverlayRuntime, filter: LibraryFilter) -> impl Iterator<Item = ModId> {
        let q = self.query.trim().to_ascii_lowercase();
        ModId::ALL.into_iter().filter(move |&id| {
            if !rt.library().includes(id) || !id.meta().is_hud || !menu::matches_query(id, &q) {
                return false;
            }
            let on = visible(id, rt.store.profile().get(id));
            match filter {
                LibraryFilter::All => true,
                LibraryFilter::Active => on,
                LibraryFilter::Disabled => !on,
            }
        })
    }
}

pub(super) fn settings(rt: &mut OverlayRuntime, id: ModId) {
    rt.open_menu();
    rt.editor_settings = true;
    rt.page = OverlayPage::Mods;
    rt.editing_selected = Some(id);
    rt.active_mod_settings = Some(id);
    rt.scroll_y = 0.;
}

pub(super) fn back_to_editor(rt: &mut OverlayRuntime) {
    rt.enter_editor();
    rt.scroll_y = 0.;
    rt.editing_selected = rt
        .editing_selected
        .filter(|&id| visible(id, rt.store.profile().get(id)));
}

// Removing the sprint indicator should leave the sprint keybind working.
pub(super) fn visible(id: ModId, cfg: &ModConfig) -> bool {
    cfg.enabled && (id != ModId::ToggleSprint || cfg.hud.show_status_text)
}

pub(super) fn hide(rt: &mut OverlayRuntime, id: ModId, now: f64) {
    let cfg = rt.store.profile_mut().get_mut(id);
    if id == ModId::ToggleSprint {
        cfg.hud.show_status_text = false;
    } else {
        cfg.enabled = false;
    }
    if rt.editing_selected == Some(id) {
        rt.editing_selected = None;
    }
    rt.mark_changed(now);
}

fn select(rt: &mut OverlayRuntime, id: ModId, now: f64) {
    rt.editing_selected = Some(id);
    let cfg = rt.store.profile_mut().get_mut(id);
    if !visible(id, cfg) {
        cfg.enabled = true;
        if id == ModId::ToggleSprint {
            cfg.hud.show_status_text = true;
        }
        rt.mark_changed(now);
    }
}

// Toolbar actions stay usable while the chooser is open. A drag owns the pointer through release.
pub(super) fn toolbar_click(rt: &OverlayRuntime, ui: &OverlayUiState, inp: &OverlayInput<'_>) -> bool {
    inp.left_pressed
        && rt.hud_library.as_ref().is_some_and(|lib| lib.grab.is_none())
        && ui
            .hits
            .iter()
            .rev()
            .find(|r| r.contains(inp.mouse_x, inp.mouse_y))
            .is_some_and(|r| {
                matches!(
                    r.action,
                    HitAction::EditorOpenMods
                        | HitAction::EditorToggleSnap
                        | HitAction::EditorResetLayout
                        | HitAction::ExitEditor
                )
            })
}

pub(super) fn input(rt: &mut OverlayRuntime, ui: &OverlayUiState, inp: &OverlayInput<'_>) {
    let Some(mut lib) = rt.hud_library.take() else { return };
    let mouse = [inp.mouse_x, inp.mouse_y];
    if inp.escape_pressed || (inp.right_pressed && lib.grab.is_some()) {
        rt.active_guides.clear();
        if lib.grab.take().is_some() {
            rt.hud_library = Some(lib);
        }
        return;
    }
    if let Some(grab) = &mut lib.grab {
        let id = grab.id;
        let [w, h] = lib.sizes[id as usize];
        let screen_width_px = inp.display_width.max(1) as f32;
        let screen_height_px = inp.display_height.max(1) as f32;
        let movement = (mouse[0] - grab.start[0]).hypot(mouse[1] - grab.start[1]);
        if (grab.position.is_some() || movement >= 5.) && !rt.store.profile().get(id).locked {
            let raw_x = (mouse[0] - w * 0.5).clamp(0., (screen_width_px - w).max(0.));
            let raw_y = (mouse[1] - h * 0.5).clamp(0., (screen_height_px - h).max(0.));
            let (x, y, guides) = if rt.store.prefs.snapping && !inp.shift_down {
                compute_magnetic_snap(
                    id,
                    raw_x,
                    raw_y,
                    w,
                    h,
                    screen_width_px,
                    screen_height_px,
                    &rt.hud_rects,
                    &ui.last_vanilla_ghosts,
                )
            } else {
                (raw_x, raw_y, Vec::new())
            };
            rt.active_guides = guides;
            grab.position = Some([x / screen_width_px, y / screen_height_px]);
        }
        if inp.left_released || !inp.left_down {
            rt.active_guides.clear();
            select(rt, id, inp.now_secs);
            if let Some([x, y]) = grab.position {
                let cfg = rt.store.profile_mut().get_mut(id);
                cfg.x = x;
                cfg.y = y;
                cfg.anchor = infer_anchor(x * screen_width_px, y * screen_height_px, w, h, screen_width_px, screen_height_px);
                rt.mark_changed(inp.now_secs);
            }
            return;
        }
        rt.hud_library = Some(lib);
        return;
    }

    if inp.backspace_pressed {
        lib.query.pop();
    }
    let typed = inp.typed_chars.iter().copied().filter(|_| !inp.ctrl_down);
    let chars = inp.paste_text.unwrap_or("").chars().chain(typed);
    lib.query.extend(
        chars
            .filter(|ch| ch.is_ascii_graphic() || *ch == ' ')
            .take(40 - lib.query.len()),
    );
    if inp.enter_pressed {
        let q = lib.query.trim().to_ascii_lowercase();
        let best = lib
            .results(rt, lib.filter)
            .min_by_key(|id| !id.meta().name.to_ascii_lowercase().starts_with(&q));
        if let Some(id) = best {
            select(rt, id, inp.now_secs);
            return;
        }
    }
    if inp.left_pressed || inp.right_pressed {
        let hit = ui.hits.iter().rev().find(|r| r.contains(mouse[0], mouse[1]));
        match hit.map(|r| &r.action) {
            None | Some(HitAction::Library(LibraryAction::Close)) => return,
            Some(HitAction::Library(action)) => match *action {
                LibraryAction::Widget(id) | LibraryAction::Hide(id) if inp.right_pressed => {
                    settings(rt, id);
                    return;
                }
                LibraryAction::Widget(id) => {
                    if !inp.left_down || inp.left_released || rt.store.profile().get(id).locked {
                        select(rt, id, inp.now_secs);
                        return;
                    }
                    lib.grab = Some(Grab {
                        id,
                        start: mouse,
                        position: None,
                    });
                }
                LibraryAction::Hide(id) => hide(rt, id, inp.now_secs),
                LibraryAction::Filter(f) => lib.filter = f,
                LibraryAction::Clear => lib.query.clear(),
                _ => {}
            },
            _ => {}
        }
    }
    rt.hud_library = Some(lib);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    c: &mut Canvas<'_>,
    rt: &OverlayRuntime,
    lib: &HudLibrary,
    ui: &mut OverlayUiState,
    tel: &OverlayTelemetry,
    [center, join_y, screen_height]: [f32; 3],
    above: bool,
    [mx, my]: [f32; 2],
    dp: f32,
) {
    use LibraryAction::*;
    use LibraryFilter::*;
    let open = if rt.store.prefs.reduce_motion { 1. } else { ease((tel.elapsed_secs - lib.opened) as f32 / 0.16) };
    const COLS: usize = 5;
    const BODY: f32 = 84.;
    const FOOTER: f32 = 38.;
    const PAD: f32 = 16.;
    const GAP: f32 = 12.;
    let results: Vec<_> = lib.results(rt, lib.filter).collect();
    // Two rows accommodate search and filters. Grow for every further row of widgets.
    let rows = results.len().div_ceil(COLS).max(2);
    let grid_h = rows as f32 * (BODY + FOOTER + GAP) - GAP;
    let available = if above { join_y } else { screen_height - join_y };
    let dp = dp.min(available / (grid_h + 2. * PAD + 8. + GAP));
    let pad = PAD * dp;
    let gap = GAP * dp;
    let field = 184. * dp;
    let w = MENU_W * dp;
    let cw = (w - field - 2. * pad - (COLS - 1) as f32 * gap) / COLS as f32;
    let body = BODY * dp;
    let bar = FOOTER * dp;
    let ch = body + bar;
    let h = grid_h * dp;
    let x = (center - w * 0.5).round();
    let offset = (3. + open * 5.) * dp + pad;
    let y = if above { join_y - offset - h } else { join_y + offset };
    let grid_x = x + field + 2. * pad;
    let edge = dp.round().max(1.);
    let accent = super::catalog::accent(rt);
    let tint = if c.light { accent } else { mix(accent, WHITE, 0.54) };
    let bg = rgb_u8(theme_rgb(rt, ColorTarget::MenuBackground), 0.97);
    let card = rgb_u8(theme_rgb(rt, ColorTarget::CardBackground), 0.90);
    let modern = c.modern_menu;
    let bounds = [x - pad, y - pad, w + 2. * pad, h + 2. * pad];
    c.shadow(bounds, 15. * dp, 25. * dp, 0.54);
    c.panel(bounds, 15. * dp, edge, bg, alpha(INK, 0.18));
    ui.hits.push(HitRegion {
        x: x - pad,
        y: y - pad,
        w: w + 2. * pad,
        h: h + 2. * pad,
        action: HitAction::ModalConsume,
    });
    let hit = |ui: &mut OverlayUiState, x, y, w, h, action| {
        let region = HitRegion {
            x,
            y,
            w,
            h,
            action: HitAction::Library(action),
        };
        let over = region.contains(mx, my);
        ui.hits.push(region);
        over
    };
    // A single left rail holds the query and all three filters.
    let header = 46. * dp;
    let row = 48. * dp;
    c.push_solid(|d| d.push_rect(grid_x - pad, y - pad, edge, h + 2. * pad, LINE_2));
    for (i, (filter, label, icon)) in [
        (All, "All", IconKind::Grid),
        (Active, "Active", IconKind::Eye),
        (Disabled, "Disabled", IconKind::EyeOff),
    ]
    .into_iter()
    .enumerate()
    {
        let ty = y + header + 16. * dp + i as f32 * (row + 8. * dp);
        let active = lib.filter == filter;
        let over = hit(ui, x, ty, field, row, Filter(filter));
        let fg = if active || over { WHITE } else { INK_2 };
        c.push_solid(|d| {
            if modern && (active || over) {
                let fill = if active { alpha(accent, if over { 0.25 } else { 0.17 }) } else { alpha(accent, 0.09) };
                d.push_rounded_rect(x, ty, field, row, 8. * dp, fill);
            } else if active {
                d.push_rect(x, ty, field, row, alpha(accent, if over { 0.60 } else { 0.48 }));
                d.push_rect(x, ty, 3. * dp, row, tint);
            } else if over {
                d.push_rect(x, ty, field, row, RAISE_2);
            }
        });
        draw_icon(
            c,
            icon,
            x + 22. * dp,
            ty + 0.5 * row,
            22. * dp,
            if active { tint } else { fg },
        );
        c.text(x + 43. * dp, ty + 16. * dp, 15. * dp, true, modern, label, fg, false);
        let count = lib.results(rt, filter).count().to_string();
        c.text_centered_in(
            x + field - 40. * dp,
            ty,
            36. * dp,
            row,
            14. * dp,
            false,
            modern,
            &count,
            if active { tint } else { INK_2 },
            false,
        );
    }
    let over = hit(ui, x, y, field, header, Search);
    tile(c, x, y, field, header, dp, over, !lib.query.is_empty());
    draw_icon(c, IconKind::Search, x + 19. * dp, y + header * 0.5, 23. * dp, INK_2);
    let mut query = lib.query.as_str();
    while !query.is_empty() && c.measure(15. * dp, false, modern, query) > field - 76. * dp {
        query = &query[query.chars().next().unwrap().len_utf8()..];
    }
    let text_x = x + 36. * dp;
    if lib.query.is_empty() {
        c.text(text_x, y + 15. * dp, 15. * dp, false, modern, "Search...", INK_2, false);
    } else {
        let end = text_x + c.measure(15. * dp, false, modern, query);
        c.text(text_x, y + 15. * dp, 15. * dp, false, modern, query, WHITE, false);
        if tel.elapsed_secs.fract() < 0.58 {
            c.push_solid(|d| d.push_rect(end + 2. * dp, y + 15. * dp, edge, 20. * dp, tint));
        }
        let clear = hit(ui, x + field - 36. * dp, y, 36. * dp, header, Clear);
        draw_icon(
            c,
            IconKind::Close,
            x + field - 18. * dp,
            y + header * 0.5,
            18. * dp,
            if clear { WHITE } else { INK_2 },
        );
    }
    if results.is_empty() {
        let msg = if !lib.query.is_empty() {
            "No matching widgets"
        } else if lib.filter == Active {
            "No active widgets"
        } else {
            "All widgets are active"
        };
        c.text_centered_in(grid_x, y, x + w - grid_x, h, 16. * dp, true, modern, msg, INK_2, !modern);
    }
    for (i, id) in results.into_iter().enumerate() {
        let cx = grid_x + (i % COLS) as f32 * (cw + gap);
        let cy = y + (i / COLS) as f32 * (ch + gap);
        let cfg = rt.store.profile().get(id);
        let over = hit(ui, cx, cy, cw, ch, Widget(id));
        let hover = ui.motion.hover(id, over);
        let footer = cy + body;
        let on = visible(id, cfg);
        let side = 32. * dp;
        let hide = on && hit(ui, cx + cw - side, cy, side, side, Hide(id));
        let fg = card_surface(
            c,
            [cx, cy, cw, body, bar],
            dp,
            card,
            accent,
            [hover, if on { 1. } else { 0. }],
            over && my >= footer,
        );
        preview(
            c,
            rt,
            tel,
            &ui.motion,
            id,
            cx + cw * 0.5,
            cy + body * 0.55 - hover * 2. * dp,
            dp * (0.95 + 0.04 * hover),
            hover,
        );
        let label = id.meta().name;
        let px = 15. * dp;
        let px = px * ((cw - 14. * dp) / c.measure(px, true, modern, label).max(1.)).min(1.);
        c.text_centered_in(cx, footer, cw, bar, px, true, modern, label, fg, false);
        let icon = if hide {
            IconKind::EyeOff
        } else if on {
            IconKind::Eye
        } else {
            IconKind::Plus
        };
        let icon_color = if hide {
            BAD
        } else if on {
            tint
        } else {
            mix(INK_3, WHITE, hover)
        };
        draw_icon(c, icon, cx + cw - side * 0.5, cy + side * 0.5, 18. * dp, icon_color);
        if cfg.locked {
            draw_icon(c, IconKind::Lock, cx + 18. * dp, cy + 17. * dp, 17. * dp, WARN);
        }
    }
}
