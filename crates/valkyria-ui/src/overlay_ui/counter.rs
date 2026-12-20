//! Item Counter settings, using the same icons and numeric IDs as the in-game HUD.
use super::icons::{IconKind, draw_icon};
use super::motion::alpha;
use super::rows::SettingsRowCtx;
use super::{BAD, HitAction, HitRegion, INK, INK_2, INK_3, StudioAction, clip_quads_y};
#[cfg(test)]
use super::{
    OverlayInput, OverlayUiState, build_overlay_full_batches, build_overlay_hud_batches, handle_overlay_input,
};
use crate::overlay_state::{BEDWARS_ITEMS, COUNTER_LIMIT, SKYWARS_ITEMS, counter_catalog};
use crate::overlay_state::{ModId, OverlayRuntime, OverlayTelemetry};
#[cfg(test)]
use crate::vanilla_hud::ScaledResolution;

const PAGE_SIZE: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterAction {
    Search,
    Clear,
    Page(usize),
    Toggle(i16),
    BedWars,
    SkyWars,
}

fn matches(query: &str) -> Vec<(i16, &'static str)> {
    let q = query.trim().to_ascii_lowercase();
    let number = match q.as_str() {
        "gapple" | "gapples" => Some(322),
        "pearls" => Some(368),
        "arrows" => Some(262),
        _ => q.parse::<i16>().ok(),
    };
    counter_catalog()
        .iter()
        .copied()
        .filter(|&(id, name)| q.is_empty() || Some(id) == number || name.to_ascii_lowercase().contains(&q))
        .collect()
}

impl OverlayRuntime {
    /// Title screens have no inventory. Only resolve icons for the visible page and selection.
    pub fn populate_counter_icons(&self, tel: &mut OverlayTelemetry, icon: impl Fn(i16) -> crate::SlotItem) {
        if self.mode == crate::overlay_state::OverlayMode::HudEditor {
            let counter = self.store.profile().get(ModId::ItemCounter);
            if counter.enabled || self.hud_library.is_some() {
                tel.counter_ids.clone_from(&counter.hud.counter_items);
                tel.counter_icons = tel.counter_ids.iter().copied().map(icon).collect();
            }
            return;
        }
        if self.active_mod_settings != Some(ModId::ItemCounter) {
            return;
        }
        let items = &self.store.profile().get(ModId::ItemCounter).hud.counter_items;
        let results = matches(&self.counter_query);
        let page = self.counter_page.min(results.len().saturating_sub(1) / PAGE_SIZE);
        let visible = results.iter().skip(page * PAGE_SIZE).take(PAGE_SIZE).map(|row| row.0);
        for id in items.iter().copied().chain(visible) {
            tel.counter_catalog_icons.entry(id).or_insert_with(|| icon(id));
        }
    }
}

pub(super) fn submit(rt: &mut OverlayRuntime, now: f64) {
    if !rt.counter_query.trim().is_empty()
        && let Some(&(id, _)) = matches(&rt.counter_query).get(rt.counter_page * PAGE_SIZE)
        && !rt.store.profile().get(ModId::ItemCounter).hud.counter_items.contains(&id)
    {
        apply(rt, CounterAction::Toggle(id), now);
    }
    rt.search_focused = false;
}

pub(super) fn apply(rt: &mut OverlayRuntime, action: CounterAction, now: f64) {
    use CounterAction::*;
    let items = &mut rt.store.profile_mut().get_mut(ModId::ItemCounter).hud.counter_items;
    match action {
        Search | Clear => {
            if action == Clear {
                rt.counter_query.clear();
                rt.counter_page = 0;
            }
            rt.search_focused = true;
            return;
        }
        Page(page) => {
            rt.counter_page = page;
            return;
        }
        BedWars | SkyWars => {
            *items = if action == BedWars { BEDWARS_ITEMS } else { SKYWARS_ITEMS }.to_vec();
            rt.counter_query.clear();
            rt.counter_page = 0;
        }
        Toggle(id) => {
            if let Some(i) = items.iter().position(|&item| item == id) {
                if items.len() == 1 {
                    rt.push_toast("Keep at least one item", now);
                    return;
                }
                items.remove(i);
            } else if items.len() >= COUNTER_LIMIT {
                rt.push_toast("Remove an item to free a slot", now);
                return;
            } else if counter_catalog().iter().any(|entry| entry.0 == id) {
                items.push(id);
            }
        }
    }
    rt.mark_changed(now);
}

fn cell(ctx: &mut SettingsRowCtx<'_, '_>, rect: [f32; 4], action: CounterAction, active: bool) -> bool {
    let [x, y, w, h] = rect;
    let hit = HitRegion { x, y, w, h, action: HitAction::Counter(action) };
    let hover = hit.contains(ctx.mouse_x, ctx.mouse_y) && (ctx.y_top..ctx.y_bottom).contains(&ctx.mouse_y);
    let s = ctx.dp;
    let ink = if ctx.canvas.light { super::DARK_INK } else { super::WHITE };
    let level = ctx.ui.motion.settings_hover(ctx.row_index, hover);
    ctx.row_index += 1;
    let edge = if active { ctx.accent } else { super::motion::mix(ink, ctx.accent, level) };
    let fill = if active {
        alpha(ctx.accent, 0.13 + 0.10 * level)
    } else {
        alpha(ink, 0.043 + 0.052 * level)
    };
    let border = alpha(edge, if active { 0.39 + 0.43 * level } else { 0.12 + 0.70 * level });
    ctx.canvas.push_solid(|d| {
        d.push_rounded_rect(x, y, w, h, 10. * s, fill);
        d.push_rounded_border(x, y, w, h, 10. * s, false, border);
    });
    ctx.ui.hits.push(hit);
    hover
}

fn chevron(ctx: &mut SettingsRowCtx<'_, '_>, x: f32, y: f32, direction: i8, ink: [f32; 4]) {
    let s = ctx.dp;
    let dx = direction as f32 * 2.3 * s;
    let ink = ctx.canvas.foreground(ink);
    ctx.canvas.push_solid(|d| {
        for dy in [-4.5, 4.5] {
            d.push_solid_line(x - dx, y + dy * s, x + dx, y, (1.9 * s).max(1.25), 0.6 * s, ink);
        }
    });
}

fn item_label(ctx: &mut SettingsRowCtx<'_, '_>, name: &str, x: f32, cy: f32, width: f32, active: bool) {
    let modern = ctx.canvas.modern_menu;
    let s = ctx.dp;
    let size = 14. * s;
    let ink = if active { ctx.accent } else { INK };
    let width_needed = ctx.canvas.measure(size, true, modern, name);
    if width_needed > width
        && let Some((a, b)) = name.split_once(' ')
    {
        for (i, line) in [a, b].into_iter().enumerate() {
            let px = (13. * s).min(size * width / ctx.canvas.measure(size, true, modern, line).max(1.));
            ctx.canvas.text(x, cy + (i as f32 - 0.5) * 16. * s - px * 0.5, px, true, modern, line, ink, false);
        }
    } else {
        let px = size * (width / width_needed.max(1.)).min(1.);
        ctx.canvas.text(x, cy - px * 0.5, px, true, modern, name, ink, false);
    }
}
fn icon(ctx: &mut SettingsRowCtx<'_, '_>, tel: &OverlayTelemetry, id: i16, x: f32, y: f32, size: f32) {
    let Some(item) = tel.counter_catalog_icons.get(&id) else { return };
    let scale = size / 16.;
    let batches = &mut ctx.canvas.batches;
    let start = batches.batches.len().saturating_sub(1);
    let quads = batches.batches.last().map_or(0, |(_, list)| list.quad_count());
    crate::screens::draw_single_item_with_glint(
        batches,
        (x / scale).round() as i32,
        (y / scale).round() as i32,
        item,
        scale,
    );
    for (i, (_, list)) in batches.batches[start..].iter_mut().enumerate() {
        clip_quads_y(list, if i == 0 { quads } else { 0 }, ctx.y_top, ctx.y_bottom);
    }
}

pub(super) fn settings(
    ctx: &mut SettingsRowCtx<'_, '_>,
    rt: &OverlayRuntime,
    tel: &OverlayTelemetry,
    mut y: f32,
) -> f32 {
    use CounterAction::*;
    let (x, w, s) = (ctx.x, ctx.w, ctx.dp);
    let modern = ctx.canvas.modern_menu;
    let items = &rt.store.profile().get(ModId::ItemCounter).hud.counter_items;
    let gap = 8. * s;
    let top = y;
    for (i, (name, preset, action)) in
        [("Bed Wars", BEDWARS_ITEMS, BedWars), ("SkyWars", SKYWARS_ITEMS, SkyWars)].into_iter().enumerate()
    {
        let left = x + w - (2 - i) as f32 * 112. * s + gap;
        let active = items.as_slice() == preset;
        cell(ctx, [left, y, 104. * s, 34. * s], action, active);
        ctx.canvas.text_centered_in(
            left,
            y,
            104. * s,
            34. * s,
            14. * s,
            true,
            modern,
            name,
            if active { ctx.accent } else { INK },
            false,
        );
    }
    y += 44. * s;
    let slot = (w + gap) / 4.;
    let mut hint = "Select an item below to track it".to_owned();
    if items.len() == COUNTER_LIMIT {
        hint = "Remove a tracked item to free a slot".to_owned();
    }
    for i in 0..COUNTER_LIMIT {
        let left = x + slot * (i % 4) as f32;
        let row = y + (i / 4) as f32 * 60. * s;
        let cy = row + 26. * s;
        let width = slot - gap;
        let rect = [left, row, width, 52. * s];
        let Some(&id) = items.get(i) else {
            let hot = cell(ctx, rect, Search, false);
            draw_icon(
                ctx.canvas,
                IconKind::Plus,
                left + width * 0.5,
                cy,
                18. * s,
                if hot { ctx.accent } else { INK_3 },
            );
            continue;
        };
        let name = counter_catalog().iter().find(|e| e.0 == id).map_or("Item", |e| e.1);
        let over = cell(ctx, rect, Toggle(id), false);
        let controls = left + width - 58. * s;
        // The gaps around the two reorder controls must never remove an item.
        ctx.ui.hits.last_mut().unwrap().w = controls - left;
        let removing = over && ctx.mouse_x < controls;
        let has_icon = tel.counter_catalog_icons.contains_key(&id);
        let tx = left + if has_icon { 46. } else { 14. } * s;
        if removing {
            hint = format!("Remove {name}");
            draw_icon(ctx.canvas, IconKind::Close, left + 24. * s, cy, 18. * s, BAD);
        } else {
            icon(ctx, tel, id, left + 11. * s, cy - 13. * s, 26. * s);
        }
        let count = tel.counter_ids.iter().position(|&v| v == id).and_then(|idx| tel.resource_counts.get(idx));
        let counted;
        let label = if let Some(n) = count {
            counted = format!("{name}  ({n})");
            &counted
        } else {
            name
        };
        item_label(ctx, label, if removing { left + 46. * s } else { tx }, cy, controls - left - 52. * s, false);
        for (index, dir) in [-1, 1].into_iter().enumerate() {
            if (dir < 0 && i == 0) || (dir > 0 && i + 1 == items.len()) {
                continue;
            }
            let bx = controls + index as f32 * 26. * s;
            let hit = HitRegion {
                x: bx,
                y: cy - 19. * s,
                w: 26. * s,
                h: 38. * s,
                action: HitAction::Studio(StudioAction::Order(i, dir)),
            };
            let hot = hit.contains(ctx.mouse_x, ctx.mouse_y);
            if hot {
                hint = format!("Move {name} {}", if dir < 0 { "earlier" } else { "later" });
                ctx.canvas.push_solid(|d| {
                    d.push_rounded_rect(bx, cy - 14. * s, 26. * s, 28. * s, 7. * s, alpha(ctx.accent, 0.17))
                });
            }
            ctx.ui.hits.push(hit);
            chevron(ctx, bx + 13. * s, cy, dir, if hot { ctx.accent } else { INK_2 });
        }
    }
    ctx.canvas.text(x, top + 8. * s, 17. * s, true, modern, "Tracked items", INK, false);
    let badge = x + ctx.canvas.measure(17. * s, true, modern, "Tracked items") + 12. * s;
    ctx.canvas
        .push_solid(|d| d.push_rounded_rect(badge, top + 5. * s, 60. * s, 25. * s, 8. * s, alpha(ctx.accent, 0.14)));
    ctx.canvas.text_centered_in(
        badge,
        top + 5. * s,
        60. * s,
        25. * s,
        13. * s,
        true,
        modern,
        &format!("{} / {}", items.len(), COUNTER_LIMIT),
        ctx.accent,
        false,
    );
    ctx.canvas.text(badge + 75. * s, top + 10. * s, 13. * s, false, modern, &hint, INK_2, false);
    y += 129. * s;
    let results = matches(&rt.counter_query);
    let pages = results.len().div_ceil(PAGE_SIZE).max(1);
    let page = rt.counter_page.min(pages - 1);
    let bar = w - 184. * s;
    let h = 39. * s;
    cell(ctx, [x, y, bar, h], Search, rt.search_focused);
    draw_icon(ctx.canvas, IconKind::Search, x + 20. * s, y + h * 0.5, 18. * s, INK_2);
    let empty = rt.counter_query.is_empty();
    let mut query = if empty { "Search items by name or ID" } else { &rt.counter_query };
    while !query.is_empty() && ctx.canvas.measure(14. * s, false, modern, query) > bar - 84. * s {
        query = &query[query.chars().next().unwrap().len_utf8()..];
    }
    let len = ctx.canvas.text(
        x + 39. * s,
        y + 12. * s,
        14. * s,
        false,
        modern,
        query,
        if empty { INK_2 } else { INK },
        false,
    );
    if rt.search_focused && (rt.store.prefs.reduce_motion || tel.elapsed_secs.fract() < 0.55) {
        let cursor = x + 38. * s + if empty { 0. } else { len + 2. * s };
        ctx.canvas.push_solid(|d| d.push_rect(cursor, y + 10. * s, 1.5 * s, 19. * s, ctx.accent));
    }
    if !empty {
        draw_icon(ctx.canvas, IconKind::Close, x + bar - 19. * s, y + 19. * s, 15. * s, INK);
        ctx.ui.hits.push(HitRegion { x: x + bar - h, y, w: h, h, action: HitAction::Counter(Clear) });
    }
    for (left, enabled, target, dir) in
        [(x + bar + gap, page > 0, page.saturating_sub(1), -1), (x + w - h, page + 1 < pages, page + 1, 1)]
    {
        if enabled {
            cell(ctx, [left, y, h, h], Page(target), false);
        }
        chevron(ctx, left + h * 0.5, y + h * 0.5, dir, if enabled { INK } else { alpha(INK_3, 0.45) });
    }
    ctx.canvas.text_centered_in(
        x + bar + gap,
        y,
        w - bar - gap,
        h,
        14. * s,
        true,
        modern,
        &format!("{} / {}", page + 1, pages),
        INK_2,
        false,
    );
    y += h + 10. * s;
    let col = (w + gap) / 5.;
    if results.is_empty() {
        ctx.canvas.text_centered_in(x, y, w, 96. * s, 15. * s, false, modern, "No matching items", INK_2, false);
    }
    for (i, &(id, name)) in results.iter().skip(page * PAGE_SIZE).take(PAGE_SIZE).enumerate() {
        let left = x + (i % 5) as f32 * col;
        let row = y + (i / 5) as f32 * 56. * s;
        let cy = row + 24. * s;
        let active = items.contains(&id);
        let hot = cell(ctx, [left, row, col - gap, 48. * s], Toggle(id), active);
        icon(ctx, tel, id, left + 10. * s, cy - 12. * s, 24. * s);
        let right = left + col - gap - 18. * s;
        let tx = left + if tel.counter_catalog_icons.contains_key(&id) { 42. } else { 14. } * s;
        item_label(ctx, name, tx, cy, right - tx - 15. * s, active);
        if active {
            let accent = ctx.accent;
            let ink = super::menu::bar_ink(accent, super::WHITE);
            ctx.canvas.push_solid(|d| {
                d.push_circle(right, cy, 8.5 * s, accent);
                d.push_solid_line(right - 4. * s, cy, right - s, cy + 3. * s, 1.8 * s, 0.55 * s, ink);
                d.push_solid_line(right - s, cy + 3. * s, right + 4. * s, cy - 3. * s, 1.8 * s, 0.55 * s, ink);
            });
        } else if hot {
            draw_icon(ctx.canvas, IconKind::Plus, right, cy, 15. * s, ctx.accent);
        }
    }
    ctx.section(y + 112. * s, "COUNTER")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay_state::OverlayStore;

    #[test]
    fn old_inventory_counter_migrates_once_and_preserves_placement() {
        let mut store = OverlayStore::default();
        let profile = store.profile_mut();
        profile.mods.remove(&ModId::ItemCounter);
        let inv = profile.get_mut(ModId::InventoryHud);
        inv.enabled = true;
        inv.mode = 1;
        inv.x = 0.3;
        inv.y = 0.6;
        inv.scale = 1.4;
        let old_json = serde_json::to_string(&store).unwrap();
        let mut rt = OverlayRuntime::new(serde_json::from_str(&old_json).unwrap());
        let counter = rt.store.profile().get(ModId::ItemCounter);
        assert!(counter.enabled);
        assert_eq!(counter.hud.counter_items, BEDWARS_ITEMS);
        assert_eq!((counter.x, counter.y, counter.scale), (0.3, 0.6, 1.4));
        assert!(!rt.store.profile().get(ModId::InventoryHud).enabled);
        apply(&mut rt, CounterAction::SkyWars, 0.);
        let json = serde_json::to_string(&rt.store).unwrap();
        let loaded = OverlayRuntime::new(serde_json::from_str(&json).unwrap());
        assert_eq!(loaded.store.profile().get(ModId::ItemCounter).hud.counter_items, SKYWARS_ITEMS);
    }

    #[test]
    fn clean_import_and_limit_choices() {
        let mut rt = OverlayRuntime::default();
        let cfg = rt.store.profile_mut().get_mut(ModId::ItemCounter);
        cfg.hud.counter_items = vec![35, -1, 35, 32767, 262];
        rt.store.sanitize();
        assert_eq!(rt.store.profile().get(ModId::ItemCounter).hud.counter_items, [35, 262]);
        for id in [368, 322, 344, 332, 265, 266, 264] {
            apply(&mut rt, CounterAction::Toggle(id), 1.);
        }
        let items = &rt.store.profile().get(ModId::ItemCounter).hud.counter_items;
        assert_eq!(items.len(), COUNTER_LIMIT);
        assert!(!items.contains(&264));
        assert_eq!(matches("368"), matches("Ender Pearl"));
        assert_eq!(matches("wool"), vec![(35, "Wool")]);
    }

    #[test]
    fn picker_clicks_paging_search_and_both_hud_layouts() {
        use CounterAction::*;
        for (w, h) in [(960, 540), (1280, 720), (2560, 1440)] {
            let mut rt = OverlayRuntime::default();
            rt.open_menu();
            rt.search_query = "counter".into();
            rt.active_mod_settings = Some(ModId::ItemCounter);
            let mut ui = OverlayUiState::default();
            let res = ScaledResolution::new(w, h, 0, false);
            let tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
            for action in [Page(1), Page(0), SkyWars, BedWars, Toggle(35), Search] {
                build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., None);
                let hit = ui.hits.iter().find(|r| matches!(r.action, HitAction::Counter(a) if a == action)).unwrap();
                handle_overlay_input(
                    &mut rt,
                    &ui,
                    &OverlayInput {
                        mouse_x: hit.x + hit.w * 0.5,
                        mouse_y: hit.y + hit.h * 0.5,
                        left_pressed: true,
                        ..Default::default()
                    },
                    "",
                );
                if let Page(i) = action {
                    assert_eq!(rt.counter_page, i);
                }
                if action == SkyWars {
                    assert_eq!(rt.store.profile().get(ModId::ItemCounter).hud.counter_items, SKYWARS_ITEMS);
                }
            }
            assert!(rt.search_focused);
            handle_overlay_input(
                &mut rt,
                &ui,
                &OverlayInput { typed_chars: &['p', 'e', 'a', 'r', 'l'], enter_pressed: true, ..Default::default() },
                "",
            );
            assert_eq!(rt.search_query, "counter");
            assert_eq!(rt.store.profile().get(ModId::ItemCounter).hud.counter_items, [265, 266, 264, 388, 368]);
            rt.close();
            rt.store.profile_mut().get_mut(ModId::InventoryHud).enabled = true;
            for mode in [0, 1] {
                let cfg = rt.store.profile_mut().get_mut(ModId::ItemCounter);
                cfg.enabled = true;
                cfg.mode = mode;
                build_overlay_hud_batches(&mut rt, &tel, res, None);
                assert!(rt.hud_rects.iter().any(|r| r.0 == ModId::InventoryHud));
                let &(_, x, y, cw, ch) = rt.hud_rects.iter().find(|r| r.0 == ModId::ItemCounter).unwrap();
                assert_eq!(cw > ch, mode == 0);
                assert!((1.0..30.).contains(&(w as f32 - x - cw)));
                assert!((1.0..30.).contains(&(h as f32 - y - ch)));
            }
        }
    }
}
