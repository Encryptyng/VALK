//! Modal priority, search shortcuts, dragging and hit tests for recorded regions.

use super::{
    HitAction, OverlayActionOutput, OverlayInput, OverlayUiState, actions, color, counter, infer_anchor, library,
    resize, set_interface_scale, studio,
};
use super::menu::filtered_mods;
use crate::overlay_state::{
    HudDragState, ModCategory, ModId, OverlayMode, OverlayPage, OverlayRuntime, SnapGuide, pretty_key_name,
};

/// Processes clicks, dragging, magnetic HUD snapping, scroll-to-scale, search typing,
/// `Ctrl+K`, `Ctrl+V` Share Code import, and keybind rebinding.
pub fn handle_overlay_input(
    runtime: &mut OverlayRuntime,
    ui: &OverlayUiState,
    inp: &OverlayInput<'_>,
    server_host: &str,
) -> OverlayActionOutput {
    let mut out = OverlayActionOutput::default();
    if !runtime.is_open() {
        return out;
    }

    if super::ram::input(runtime, ui, inp, &mut out) {
        return out;
    }
    if super::native::controls::input(runtime,ui,inp) {
        return out;
    }
    if studio::input(runtime, ui, inp) {
        return out;
    }
    if runtime.color_picker.is_some() {
        return color::input(runtime, ui, inp);
    }
    if runtime.hud_library.is_some() && !library::toolbar_click(runtime, ui, inp) {
        library::input(runtime, ui, inp);
        return out;
    }
    if runtime.resizing_hud.is_some() {
        resize::update(runtime, inp);
        return out;
    }

    // Input priority mirrors painting order. A modal, held drag or key capture consumes the frame.
    if handle_keyboard(runtime, ui, inp, server_host) || handle_drag(runtime, ui, inp) {
        return out;
    }
    if super::native::library(runtime) && super::native::wheel(runtime,ui,inp) {
        return out;
    }
    // Scroll wheel inside Mod Menu viewport
    if runtime.mode == OverlayMode::Menu
        && inp.scroll_delta != 0
        && let Some([scroll_left_px, scroll_top_px, scroll_width_px, scroll_height_px]) = ui.scroll_area
        && inp.mouse_x >= scroll_left_px
        && inp.mouse_x <= scroll_left_px + scroll_width_px
        && inp.mouse_y >= scroll_top_px
        && inp.mouse_y <= scroll_top_px + scroll_height_px
    {
        let step = if runtime.page == OverlayPage::Mods && runtime.active_mod_settings.is_none() {
            runtime.keyboard_mod=None;
            if super::catalog::active(runtime) {
                super::catalog::stride(runtime.store.prefs.catalog_list,scroll_height_px)
            } else { scroll_height_px * 0.25 }
        } else {
            38.0
        };
        runtime.scroll_y = (runtime.scroll_y - (inp.scroll_delta as f32) * step).clamp(0.0, ui.max_scroll_y);
        runtime.invalidate();
    }

    // Left click hit-testing (topmost hit wins)
    if inp.left_pressed {
        let hit_action = ui.hits.iter().rev().find(|r| r.contains(inp.mouse_x, inp.mouse_y)).map(|r| r.action.clone());

        if let Some(action) = hit_action {
            if matches!(action,HitAction::GlassOpacity) {
                runtime.dragging_glass=true;
                super::catalog::set_opacity(runtime,ui,inp.mouse_x,inp.now_secs);
            }
            actions::apply(action, runtime, inp, server_host, &mut out);
            return out;
        }

        // HUD Editor: click on any HUD widget to select + start dragging (or click empty space to deselect)
        if runtime.mode == OverlayMode::HudEditor {
            if let Some(&(id, rx, ry, _, _)) = runtime.hud_rects.iter().rev().find(|&&(_, rx, ry, rw, rh)| {
                inp.mouse_x >= rx && inp.mouse_x <= rx + rw && inp.mouse_y >= ry && inp.mouse_y <= ry + rh
            }) {
                runtime.editing_selected = Some(id);
                if runtime.store.profile().get(id).locked {
                    runtime
                        .push_toast(format!("{} is locked (click lock icon to unlock)", id.meta().name), inp.now_secs);
                } else {
                    runtime.dragging_hud =
                        Some(HudDragState { id, grab_off_x: inp.mouse_x - rx, grab_off_y: inp.mouse_y - ry });
                }
                runtime.invalidate();
            } else {
                runtime.editing_selected = None;
                runtime.invalidate();
            }
        }
    }

    out
}

fn handle_keyboard(runtime: &mut OverlayRuntime, ui:&OverlayUiState, inp: &OverlayInput<'_>, server_host: &str) -> bool {
    // Keybind capture mode intercepts next key press cleanly
    if let Some(slot) = runtime.capturing_keybind {
        if inp.escape_pressed {
            runtime.capturing_keybind = None;
            runtime.invalidate();
            return true;
        }
        if inp.backspace_pressed {
            let def = slot.default_key().to_owned();
            runtime.capturing_keybind = None;
            let cleared = def.is_empty();
            if runtime.set_keybind_value(slot, def, inp.now_secs) {
                runtime.push_toast(if cleared { "Keybind cleared" } else { "Keybind reset to default" }, inp.now_secs);
            }
            return true;
        }
        if let Some(key) = inp.last_pressed_key
            && !key.is_empty()
        {
            let pretty = pretty_key_name(key);
            runtime.capturing_keybind = None;
            if runtime.set_keybind_value(slot, key.to_owned(), inp.now_secs) {
                runtime.push_toast(format!("Bound {} to {pretty}", slot.label()), inp.now_secs);
            }
            return true;
        }
        // A click ends capture and still reaches the clicked control, including Reset.
        if inp.left_pressed {
            runtime.capturing_keybind = None;
            runtime.invalidate();
            return false;
        }
        return true;
    }

    // Escape closes settings drilldown -> closes menu / exits HUD editor
    if inp.escape_pressed {
        runtime.keyboard_mod=None;
        if runtime.search_focused {
            if runtime.active_mod_settings == Some(ModId::ItemCounter) {
                runtime.counter_query.clear();
                runtime.counter_page = 0;
            } else {
                runtime.search_query.clear();
            }
            runtime.search_focused = false;
            runtime.scroll_y = 0.0;
            return true;
        }
        match runtime.mode {
            OverlayMode::HudEditor => runtime.close(),
            OverlayMode::Menu => {
                if (runtime.store.prefs.native_menu || runtime.store.prefs.catalog_layout()) && runtime.active_mod_settings.is_none() && runtime.page != OverlayPage::Mods {
                    runtime.page=OverlayPage::Mods;
                    runtime.scroll_y=0.;
                    runtime.invalidate();
                } else if runtime.editor_settings {
                    library::back_to_editor(runtime);
                } else if runtime.active_mod_settings.is_some() {
                    runtime.active_mod_settings = None;
                    runtime.scroll_y = runtime.grid_return_y;
                    runtime.invalidate();
                } else {
                    runtime.close();
                }
            }
            OverlayMode::Closed => {}
        }
        return true;
    }

    // Ctrl+K opens global Mods search bar immediately
    if runtime.mode == OverlayMode::Menu
        && inp.ctrl_down
        && inp.last_pressed_key.is_some_and(|k| k.eq_ignore_ascii_case("KeyK"))
    {
        runtime.page = OverlayPage::Mods;
        runtime.keyboard_mod=None;
        runtime.active_mod_settings = None;
        runtime.category = ModCategory::All;
        runtime.editor_settings = false;
        runtime.search_focused = true;
        runtime.scroll_y = 0.0;
        runtime.invalidate();
        return true;
    }

    // Ctrl+V on Profiles page imports a HIL1:... Share Code!
    if runtime.mode == OverlayMode::Menu
        && runtime.page == OverlayPage::Profiles
        && let Some(pasted) = inp.paste_text
    {
        match runtime.import_profile_share_code(pasted, inp.now_secs) {
            Ok(()) => runtime.push_toast("Imported profile from Share Code!", inp.now_secs),
            Err(e) => runtime.push_toast(format!("Import failed: {e}"), inp.now_secs),
        }
        return true;
    }

    if super::native::library(runtime) {
        if super::native::keys(runtime,ui,inp,server_host){return true;}
    } else if super::catalog::active(runtime) && super::catalog::keyboard(runtime,ui,inp,server_host) {
        return true;
    }

    // Search bar text typing when focused
    if runtime.mode == OverlayMode::Menu && runtime.search_focused {
        let counter = runtime.active_mod_settings == Some(ModId::ItemCounter);
        let query = if counter { &mut runtime.counter_query } else { &mut runtime.search_query };
        let mut changed = false;
        if inp.backspace_pressed && !query.is_empty() {
            query.pop();
            changed = true;
        }
        if let Some(pasted) = inp.paste_text {
            for ch in pasted.chars() {
                if !ch.is_control() && query.chars().count() < 40 {
                    query.push(ch);
                    changed = true;
                }
            }
        }
        for &ch in inp.typed_chars {
            if !ch.is_control() && query.chars().count() < 40 {
                query.push(ch);
                changed = true;
            }
        }
        if changed {
            if counter {
                runtime.counter_page = 0;
            }
            runtime.scroll_y = 0.0;
            runtime.invalidate();
        }
    }

    if inp.enter_pressed && runtime.search_focused {
        if runtime.active_mod_settings == Some(ModId::ItemCounter) {
            counter::submit(runtime, inp.now_secs);
            return true;
        }
        let q = runtime.search_query.trim().to_lowercase();
        if !q.is_empty()
            && let Some(id) = filtered_mods(runtime, runtime.category, &q, server_host)
                .min_by_key(|id| !id.meta().name.to_ascii_lowercase().starts_with(&q))
        {
            if super::native::library(runtime) {
                runtime.native_selected=id;
                runtime.search_focused=false;
                runtime.invalidate();
                return true;
            }
            runtime.grid_return_y = runtime.scroll_y;
            runtime.active_mod_settings = Some(id);
            runtime.search_focused = false;
            runtime.scroll_y = 0.0;
            return true;
        }
    }

    if inp.ctrl_down && inp.scroll_delta != 0 && runtime.dragging_hud.is_none() {
        let scales = crate::overlay_state::INTERFACE_SCALES;
        let i = scales.iter().position(|&s| s == runtime.store.prefs.interface_scale).unwrap_or(2);
        let next = if inp.scroll_delta > 0 { (i + 1).min(scales.len() - 1) } else { i.saturating_sub(1) };
        set_interface_scale(runtime, scales[next], inp.now_secs);
        return true;
    }

    false
}

fn handle_drag(runtime: &mut OverlayRuntime, ui: &OverlayUiState, inp: &OverlayInput<'_>) -> bool {
    if runtime.dragging_glass {
        if inp.left_released || !inp.left_down {
            runtime.dragging_glass=false;
        } else {
            super::catalog::set_opacity(runtime,ui,inp.mouse_x,inp.now_secs);
            return true;
        }
    }
    // Active slider dragging (smooth continuous tracking)
    if let Some((mod_id, target)) = runtime.dragging_slider {
        if !inp.left_down || inp.left_released {
            runtime.dragging_slider = None;
        } else if let Some(region) = ui
            .hits
            .iter()
            .rev()
            .find(|h| matches!(h.action, HitAction::DragSlider(mid, t, _, _) if mid == mod_id && t == target))
            && let HitAction::DragSlider(_, _, x0, x1) = region.action
        {
            actions::apply_slider_drag(runtime, mod_id, target, x0, x1, inp.mouse_x, inp.now_secs);
            return true;
        }
    }

    // HUD Editor dragging & scroll-to-scale
    if runtime.mode == OverlayMode::HudEditor {
        let screen_width_px = inp.display_width.max(1) as f32;
        let screen_height_px = inp.display_height.max(1) as f32;

        if inp.right_pressed
            && runtime.dragging_hud.is_none()
            && !ui.hits.iter().any(|r| r.contains(inp.mouse_x, inp.mouse_y))
            && let Some(&(id, ..)) = runtime
                .hud_rects
                .iter()
                .rev()
                .find(|&&(_, x, y, w, h)| (x..=x + w).contains(&inp.mouse_x) && (y..=y + h).contains(&inp.mouse_y))
        {
            library::settings(runtime, id);
            return true;
        }
        // Scroll maintains the proportions set with the side handles.
        if inp.scroll_delta != 0 && !ui.hits.iter().any(|r| r.contains(inp.mouse_x, inp.mouse_y)) {
            let target_id = runtime
                .hud_rects
                .iter()
                .rev()
                .find(|&&(_, rx, ry, rw, rh)| {
                    inp.mouse_x >= rx && inp.mouse_x <= rx + rw && inp.mouse_y >= ry && inp.mouse_y <= ry + rh
                })
                .map(|r| r.0)
                .or(runtime.editing_selected);
            if let Some(id) = target_id
                && !runtime.store.profile().get(id).locked
            {
                resize::nudge(runtime, id, if inp.scroll_delta > 0 { 1 } else { -1 }, inp.now_secs);
            }
        }

        // Ongoing HUD widget drag with magnetic snapping
        if let Some(drag) = runtime.dragging_hud {
            if !inp.left_down || inp.left_released {
                runtime.dragging_hud = None;
                runtime.active_guides.clear();
            } else if let Some(&(_, _, _, rw, rh)) = runtime.hud_rects.iter().find(|r| r.0 == drag.id) {
                let raw_x = (inp.mouse_x - drag.grab_off_x).clamp(0.0, (screen_width_px - rw).max(0.0));
                let raw_y = (inp.mouse_y - drag.grab_off_y).clamp(0.0, (screen_height_px - rh).max(0.0));
                let (snapped_x, snapped_y, guides) = if runtime.store.prefs.snapping && !inp.shift_down {
                    compute_magnetic_snap(
                        drag.id,
                        raw_x,
                        raw_y,
                        rw,
                        rh,
                        screen_width_px,
                        screen_height_px,
                        &runtime.hud_rects,
                        &ui.last_vanilla_ghosts,
                    )
                } else {
                    (raw_x, raw_y, Vec::new())
                };
                runtime.active_guides = guides;
                let anchor = infer_anchor(snapped_x, snapped_y, rw, rh, screen_width_px, screen_height_px);
                let cfg = runtime.store.profile_mut().get_mut(drag.id);
                cfg.x = (snapped_x / screen_width_px).clamp(0.0, 1.0);
                cfg.y = (snapped_y / screen_height_px).clamp(0.0, 1.0);
                cfg.anchor = anchor;
                runtime.mark_changed(inp.now_secs);
            }
            return true;
        }
    }

    false
}
#[allow(clippy::too_many_arguments)]
pub(super) fn compute_magnetic_snap(
    dragged: ModId,
    mut x: f32,
    mut y: f32,
    w: f32,
    h: f32,
    screen_width_px: f32,
    screen_height_px: f32,
    hud_rects: &[(ModId, f32, f32, f32, f32)],
    ghosts: &[(&'static str, f32, f32, f32, f32)],
) -> (f32, f32, Vec<SnapGuide>) {
    let threshold = 7.0f32;
    let mut xs = vec![12.0, screen_width_px * 0.5, screen_width_px - 12.0];
    let mut ys = vec![12.0, screen_height_px * 0.5, screen_height_px - 12.0];
    for &(id, rx, ry, rw, rh) in hud_rects {
        if id == dragged {
            continue;
        }
        xs.extend_from_slice(&[rx, rx + rw * 0.5, rx + rw]);
        ys.extend_from_slice(&[ry, ry + rh * 0.5, ry + rh]);
    }
    for &(_, gx, gy, gw, gh) in ghosts {
        xs.extend_from_slice(&[gx, gx + gw * 0.5, gx + gw]);
        ys.extend_from_slice(&[gy, gy + gh * 0.5, gy + gh]);
    }

    let mut guides = Vec::new();
    let mut best_dx = threshold + 1.0;
    let mut snap_x = None;
    for &tx in &xs {
        for anchor_off in [0.0, w * 0.5, w] {
            let d = (x + anchor_off - tx).abs();
            if d < best_dx {
                best_dx = d;
                snap_x = Some((tx - anchor_off, tx));
            }
        }
    }
    if let Some((nx, guide_x)) = snap_x {
        x = nx.clamp(0.0, (screen_width_px - w).max(0.0));
        guides.push(SnapGuide { vertical: true, pos_px: guide_x });
    }

    let mut best_dy = threshold + 1.0;
    let mut snap_y = None;
    for &ty in &ys {
        for anchor_off in [0.0, h * 0.5, h] {
            let d = (y + anchor_off - ty).abs();
            if d < best_dy {
                best_dy = d;
                snap_y = Some((ty - anchor_off, ty));
            }
        }
    }
    if let Some((ny, guide_y)) = snap_y {
        y = ny.clamp(0.0, (screen_height_px - h).max(0.0));
        guides.push(SnapGuide { vertical: false, pos_px: guide_y });
    }

    (x, y, guides)
}
