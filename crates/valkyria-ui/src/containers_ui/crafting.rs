//! Crafting Table 3×3 (`GuiCrafting` / `ContainerWorkbench`)

use super::{CRAFTING_SLOT_COUNT, UV_CONTAINER_176X166, WHITE};
use crate::components::push_scaled_textured_rect;
use crate::components::background::push_screen_backdrop;
use crate::components::items::draw_container_slots_and_overlays;
use crate::components::slots::{fill_player_slots, hit_test_fixed_container};
use crate::i18n_bridge::tr;
use crate::screens::{CONTAINER_WIDTH, INVENTORY_HEIGHT, ScreenDrawBatches, ScreenTexture, SlotItem};
use crate::vanilla_hud::ScaledResolution;

/// Exact 1.8.9 `ContainerWorkbench` 46-slot `(x, y)` coordinates relative to `(gui_left, gui_top)`.
///
/// - `0`: Crafting output `(124, 35)`
/// - `1..=9`: 3×3 crafting grid `(30 + col*18, 17 + row*18)`
/// - `10..=36`: Main inventory 3×9 `(8 + col*18, 84 + row*18)`
/// - `37..=45`: Hotbar 1×9 `(8 + col*18, 142)`
pub const CRAFTING_SLOT_POSITIONS: [(i32, i32); CRAFTING_SLOT_COUNT] = build_crafting_positions();

const fn build_crafting_positions() -> [(i32, i32); CRAFTING_SLOT_COUNT] {
    let mut out = [(0, 0); CRAFTING_SLOT_COUNT];
    out[0] = (124, 35);
    let mut i = 0;
    while i < 9 {
        let row = (i / 3) as i32;
        let col = (i % 3) as i32;
        out[1 + i] = (30 + col * 18, 17 + row * 18);
        i += 1;
    }
    fill_player_slots(&mut out, 10, 8, 84, 142);
    out
}

/// Returns `(gui_left, gui_top)` for the centered 176×166 `GuiCrafting` panel.
#[inline]
pub const fn crafting_origin(res: ScaledResolution) -> (i32, i32) {
    crate::inventory_origin(res)
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerWorkbench` slot (`0..46`).
#[cfg(test)]
#[inline]
pub(super) const fn crafting_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < CRAFTING_SLOT_COUNT {
        Some(CRAFTING_SLOT_POSITIONS[slot])
    } else {
        None
    }
}

/// Hit-tests the 176×166 vanilla 1.8.9 `GuiCrafting` screen at display pixel `(mouse_x_px, mouse_y_px)`.
pub fn crafting_slot_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<i16> {
    hit_test_fixed_container(
        res,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &CRAFTING_SLOT_POSITIONS,
        mouse_x_px,
        mouse_y_px,
    )
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiCrafting` (3×3 Crafting Table) draw batches.
pub fn build_crafting_screen(
    res: ScaledResolution,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0 || res.display_height == 0 || res.scale_factor == 0 {
        return out;
    }

    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = crafting_origin(res);

    push_screen_backdrop(&mut out, res);
    // Exact `GuiCrafting.java:34`: `crafting_table.png` (0, 0, 176, 166)
    push_scaled_textured_rect(
        out.batch_mut(ScreenTexture::CraftingTable),
        gui_left,
        gui_top,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        UV_CONTAINER_176X166,
        WHITE,
        gui_scale,
    );

    let hovered_slot = crafting_slot_at(res, mouse_x_px, mouse_y_px)
        .filter(|&id| id >= 0 && (id as usize) < CRAFTING_SLOT_COUNT)
        .map(|id| id as usize);

    let crafting_label = tr("container.crafting", "Crafting");
    let inv_label = tr("container.inventory", "Inventory");
    draw_container_slots_and_overlays(
        &mut out,
        res,
        gui_left,
        gui_top,
        &CRAFTING_SLOT_POSITIONS,
        slots,
        hovered_slot,
        &[(crafting_label.as_ref(), 28, 6), (inv_label.as_ref(), 8, 72)],
        cursor_item,
        mouse_x_px,
        mouse_y_px,
        true,
    );

    out.prune_empty();
    out
}
