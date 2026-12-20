//! Grouped action bindings, per-mod toggles and built-in shortcuts.
use super::{HitAction, HitRegion, INK, INK_2, INK_3, LINE, OverlayUiState, RAISE, RAISE_2, WHITE};
use super::canvas::Canvas;
use super::icons::{IconKind, draw_icon};
use super::menu::bar_ink;
use super::motion::{alpha, mix};
use crate::overlay_state::{KeybindSlot, ModId, OverlayRuntime, pretty_key_name};

fn description(slot: KeybindSlot) -> &'static str {
    match slot {
        KeybindSlot::OpenMenu => "Open or close the Valk interface.",
        KeybindSlot::ToggleSprint => "Switch sprinting on or off while moving.",
        KeybindSlot::Zoom => "Hold to zoom in, then release to restore your view.",
        KeybindSlot::Freelook => "Hold to look around without turning your player.",
        KeybindSlot::ModToggle(id) => id.meta().desc,
    }
}

#[allow(clippy::too_many_arguments)]
fn binding_group(
    canvas: &mut Canvas<'_>,
    rt: &OverlayRuntime,
    ui: &mut OverlayUiState,
    slots: impl ExactSizeIterator<Item = KeybindSlot>,
    [x, y, w]: [f32; 3],
    [top, bottom]: [f32; 2],
    [mx, my]: [f32; 2],
    dp: f32,
) -> f32 {
    let modern = canvas.modern_menu;
    let accent = super::native::accent(rt, 1.);
    let slots=slots.filter(|slot|rt.available_binding(*slot)).collect::<Vec<_>>();
    let row = 61. * dp;
    let height = slots.len() as f32 * row;
    if height == 0. {
        canvas.text(x + 14. * dp, y + 10. * dp, 13. * dp, false, modern, "Choose Show all to assign a mod shortcut.", INK_3, false);
        return y + 36. * dp;
    }
    let surface = if modern {
        alpha(super::native::Theme::new(rt).card, if canvas.glass { 0.84 } else { 1. })
    } else { RAISE };
    let divider = if canvas.light { alpha(super::DARK_INK, 0.09) } else { LINE };
    canvas.panel([x, y, w, height], 12. * dp, dp, surface, divider);
    for (i, slot) in slots.into_iter().enumerate() {
        let cy = y + row * i as f32;
        if cy >= bottom { break; }
        if cy + row <= top { continue; }
        if i != 0 {
            canvas.push_solid(|d| d.push_rect(x + 15. * dp, cy.round(), w - 30. * dp, dp.round().max(1.), divider));
        }
        let capturing = rt.capturing_keybind == Some(slot);
        let code = rt.keybind_value(slot);
        let label = if capturing { "Press key...".to_owned() } else { pretty_key_name(code) };
        let key_w = 152. * dp;
        let key_x = x + w - key_w - 58. * dp;
        let key_y = cy + (row - 32. * dp) * 0.5;
        let hit = HitRegion { x: key_x, y: key_y, w: key_w, h: 32. * dp, action: HitAction::StartRebind(slot) };
        let over = hit.contains(mx, my);
        let fill = if capturing && !canvas.light { accent } else if over || capturing {
            alpha(accent, 0.20)
        } else if canvas.light { alpha(accent, 0.075) } else { RAISE_2 };
        let ink = if capturing && canvas.light { accent } else if capturing { bar_ink(accent, WHITE) }
            else if code.is_empty() { INK_3 } else { INK };
        canvas.panel([key_x, key_y, key_w, hit.h], 8. * dp, dp, fill, if over { accent } else { LINE });
        let px = 14. * dp;
        let px = px * ((key_w - 46. * dp) / canvas.measure(px, true, modern, &label).max(1.)).min(1.);
        let mid = cy + row * 0.5;
        let start = key_x + (key_w - 24. * dp - canvas.measure(px, true, modern, &label)) * 0.5;
        draw_icon(canvas, IconKind::Keyboard, start + 8. * dp, mid, 16. * dp, ink);
        canvas.text(start + 24. * dp, mid - px * 0.5, px, true, modern, &label, ink, false);
        ui.hits.push(hit);

        if code != slot.default_key() {
            let reset = HitRegion {
                x: x + w - 48. * dp, y: key_y, w: 34. * dp, h: 32. * dp, action: HitAction::ResetKeybind(slot),
            };
            let icon = if matches!(slot, KeybindSlot::ModToggle(_)) { IconKind::Close } else { IconKind::Reset };
            let color = if reset.contains(mx, my) { WHITE } else { INK_3 };
            draw_icon(canvas, icon, reset.x + reset.w * 0.5, cy + row * 0.5, 17. * dp, color);
            ui.hits.push(reset);
        }

        let left = x + 17. * dp;
        canvas.text(left, cy + 11. * dp, 15. * dp, true, modern, slot.label(), INK, false);
        let desc = if capturing { "Esc cancels. Backspace restores the default binding." } else { description(slot) };
        let px = 12.5 * dp;
        let px = px * ((key_x - left - 12. * dp) / canvas.measure(px, false, modern, desc).max(1.)).min(1.);
        canvas.text(left, cy + 34. * dp, px, false, modern, desc, if capturing { INK } else { INK_2 }, false);
    }
    y + height
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_keybinds_page(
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
    let modern = canvas.modern_menu;
    let top = y_top - runtime.scroll_y;
    let clip = [y_top, y_bottom];
    let mouse = [mouse_x, mouse_y];
    let accent = super::native::accent(runtime, 1.);
    let tint = if canvas.light { accent } else { mix(accent, WHITE, 0.40) };
    canvas.text(x, top + 6. * dp, 14. * dp, false, modern,
        "Click a key to rebind. Esc cancels. Backspace resets.", INK_2, false);
    let mut cy = binding_group(canvas, runtime, ui, KeybindSlot::ALL.into_iter(), [x, top + 32. * dp, w], clip, mouse, dp);

    let show_all = runtime.show_unbound_mods;
    let toggles = runtime.store.keybinds.mod_toggles.keys().copied();
    let filter = HitRegion {
        x: x + w - 124. * dp, y: cy + 9. * dp, w: 124. * dp, h: 30. * dp, action: HitAction::ShowUnboundMods,
    };
    let label = if show_all { "Assigned only" } else { "Show all" };
    let ink = if filter.contains(mouse_x, mouse_y) { WHITE } else { tint };
    canvas.text(x, cy + 16. * dp, 15. * dp, true, modern, "Mod toggles", tint, false);
    if modern && canvas.modern_font.is_some() {
        let icon = if show_all { crate::modern_font::Symbol::Enabled } else { crate::modern_font::Symbol::Grid };
        let label_w = canvas.measure(13. * dp, true, modern, label);
        let left = filter.x + filter.w - label_w - 8. * dp;
        super::icons::symbol(canvas, icon, left - 15. * dp, filter.y + 15. * dp, 16. * dp, ink);
        canvas.text(left, filter.y + 8.5 * dp, 13. * dp, true, modern, label, ink, false);
    } else {
        canvas.text_centered_in(filter.x, filter.y, filter.w, filter.h, 13. * dp, true, modern, label, ink, false);
    }
    ui.hits.push(filter);
    let group = [x, cy + 45. * dp, w];
    cy = if show_all {
        binding_group(canvas, runtime, ui, ModId::ALL.into_iter().map(KeybindSlot::ModToggle), group, clip, mouse, dp)
    } else {
        binding_group(canvas, runtime, ui, toggles.map(KeybindSlot::ModToggle), group, clip, mouse, dp)
    };

    canvas.text(x, cy + 15. * dp, 15. * dp, true, modern, "Built-in shortcuts", tint, false);
    cy += 40. * dp;
    let card = super::native::Theme::new(runtime).card;
    canvas.panel([x,cy,w,96.*dp], 12.*dp, dp, alpha(card, if canvas.glass {0.84} else {1.}), LINE);
    for (label, key) in [
        ("Search mods", "Ctrl K"),
        ("Skip snapping while dragging", "Shift"),
        ("Close menu or HUD editor", "Esc"),
    ] {
        if cy + 32. * dp > y_top && cy < y_bottom {
            let px = 13. * dp;
            canvas.text(x + 17. * dp, cy + 9. * dp, px, false, modern, label, INK_2, false);
            canvas.text_centered_in(x + w - 210. * dp, cy, 152. * dp, 32. * dp, px, true, modern, key, INK, false);
        }
        cy += 32. * dp;
    }
    cy - top + 8. * dp
}
