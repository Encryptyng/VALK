//! Common slot rendering for containers, the player inventory and Creative.
//! Keep the icon, glint, overlay, label and cursor passes in their original painter order.

use super::{push_scaled_rect, push_scaled_textured_rect, slots::item_tooltip_lines};
use crate::screens::{
    CONTAINER_LABEL_COLOR, DRAG_SPLIT_HIGHLIGHT_COLOR, SLOT_HOVER_COLOR, push_item_count, push_item_durability_bar,
    push_item_glint_textured, push_screen_text, push_vanilla_tooltip,
};
use crate::{ItemIconAtlas, ScaledResolution, ScreenDrawBatches, ScreenTexture, SlotItem, UiDrawList, mouse_to_gui};

/// Draw a base sprite, its optional second layer, then a masked glint over each layer.
fn push_layers(target: &mut UiDrawList, item: &SlotItem, uv: [f32; 4], gx: i32, gy: i32, gui_scale: f32) {
    push_scaled_textured_rect(target, gx, gy, 16, 16, uv, item.color, gui_scale);
    if let Some(ouv) = item.overlay_uv {
        push_scaled_textured_rect(target, gx, gy, 16, 16, ouv, item.overlay_color, gui_scale);
    }
    if item.has_glint {
        push_item_glint_textured(target, gx, gy, uv, gui_scale);
        if let Some(ouv) = item.overlay_uv {
            push_item_glint_textured(target, gx, gy, ouv, gui_scale);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_item_icon(
    item: &SlotItem,
    gx: i32,
    gy: i32,
    gui_scale: f32,
    item_icons: &mut UiDrawList,
    block_icons: &mut UiDrawList,
    iso_block_icons: &mut UiDrawList,
) {
    if let Some(uv) = item.uv {
        let target = match item.atlas {
            ItemIconAtlas::Items => item_icons,
            ItemIconAtlas::Blocks => block_icons,
            ItemIconAtlas::BlockIcons => iso_block_icons,
        };

        push_layers(target, item, uv, gx, gy, gui_scale);
    }
}

/// Helper to draw a single cursor/preview item icon + alpha-masked glint + durability + count.
pub fn draw_single_item_with_glint(out: &mut ScreenDrawBatches, gx: i32, gy: i32, item: &SlotItem, gui_scale: f32) {
    if item.is_empty() {
        return;
    }
    if let Some(uv) = item.uv {
        let tex = item.atlas.screen_texture();
        let batch = out.batch_mut(tex);

        push_layers(batch, item, uv, gx, gy, gui_scale);
    }
    if let Some(frac) = item.durability_frac {
        let solid = out.batch_mut(ScreenTexture::Solid);
        push_item_durability_bar(solid, gx, gy, frac, gui_scale);
    }
    if item.count != 1 || item.count_override.is_some() {
        push_item_count(item, gx, gy, gui_scale, out.batch_mut(ScreenTexture::FontAscii));
    }
}

pub(crate) fn draw_items_in_slots(
    out: &mut ScreenDrawBatches,
    gui_left: i32,
    gui_top: i32,
    slot_positions: &[(i32, i32)],
    slots: &[SlotItem],
    gui_scale: f32,
) {
    // Group non-overlapping slot icon passes by texture so all slots draw in <= 6 batches.
    // Exact vanilla `GuiContainer.drawSlot` (`GuiContainer.java:216-222`):
    // 1. Drag-split `0x80FFFFFF` translucent highlight BEHIND the item icon
    // 2. Item / block icon + overlay + enchantment glint
    // 3. Durability bar + stack count overlay (or `§e` capped override)
    let mut drag_highlights = UiDrawList::new();
    let mut item_icons = UiDrawList::new();
    let mut block_icons = UiDrawList::new();
    let mut iso_block_icons = UiDrawList::new();
    let mut item_overlays = UiDrawList::new();
    let mut slot_counts = UiDrawList::new();

    for (idx, &(sx, sy)) in slot_positions.iter().enumerate() {
        let Some(item) = slots.get(idx) else {
            continue;
        };
        if item.is_empty() {
            continue;
        }
        let gx = gui_left + sx;
        let gy = gui_top + sy;
        if item.drag_highlight {
            push_scaled_rect(&mut drag_highlights, gx, gy, 16, 16, DRAG_SPLIT_HIGHLIGHT_COLOR, gui_scale);
        }
        push_item_icon(item, gx, gy, gui_scale, &mut item_icons, &mut block_icons, &mut iso_block_icons);
        if let Some(frac) = item.durability_frac {
            push_item_durability_bar(&mut item_overlays, gx, gy, frac, gui_scale);
        }
        push_item_count(item, gx, gy, gui_scale, &mut slot_counts);
    }

    out.push(ScreenTexture::Solid, drag_highlights);
    out.push(ScreenTexture::BlockAtlas, block_icons);
    out.push(ScreenTexture::BlockIconAtlas, iso_block_icons);
    out.push(ScreenTexture::ItemAtlas, item_icons);
    out.push(ScreenTexture::Solid, item_overlays);
    out.push(ScreenTexture::FontAscii, slot_counts);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_slots_and_labels(
    out: &mut ScreenDrawBatches,
    gui_left: i32,
    gui_top: i32,
    slot_positions: &[(i32, i32)],
    slots: &[SlotItem],
    hovered_slot: Option<usize>,
    labels: &[(&str, i32, i32)],
    gui_scale: f32,
) {
    draw_items_in_slots(out, gui_left, gui_top, slot_positions, slots, gui_scale);
    // Hovered slot highlight: white 50% translucent overlay (GuiContainer.java:96)
    if let Some(idx) = hovered_slot
        && let Some(&(sx, sy)) = slot_positions.get(idx)
    {
        push_scaled_rect(
            out.batch_mut(ScreenTexture::Solid),
            gui_left + sx,
            gui_top + sy,
            16,
            16,
            SLOT_HOVER_COLOR,
            gui_scale,
        );
    }

    // Container foreground labels (`#404040`, no shadow — GuiInventory/GuiChest, full Unicode/Cyrillic support)
    if !labels.is_empty() {
        for &(text, lx, ly) in labels {
            push_screen_text(
                out,
                ((gui_left + lx) as f32) * gui_scale,
                ((gui_top + ly) as f32) * gui_scale,
                gui_scale,
                text,
                CONTAINER_LABEL_COLOR,
                false,
            );
        }
    }
}

pub(crate) fn draw_cursor_and_tooltip(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    cursor_item: Option<&SlotItem>,
    tooltip_lines: Option<&[String]>,
    mouse_gui: Option<(i32, i32)>,
) {
    let Some((mouse_gui_x, mouse_gui_y)) = mouse_gui else {
        return;
    };
    if let Some(item) = cursor_item.filter(|item| !item.is_empty()) {
        draw_single_item_with_glint(out, mouse_gui_x - 8, mouse_gui_y - 8, item, res.scale_factor as f32);
    } else if let Some(lines) = tooltip_lines {
        push_vanilla_tooltip(out, res, lines, mouse_gui_x, mouse_gui_y);
    }
}

pub(crate) fn draw_cursor_and_slot_tooltip(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    slots: &[SlotItem],
    hovered_slot: Option<usize>,
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) {
    let Some(mouse_gui) = mouse_to_gui(res, mouse_x_px, mouse_y_px) else {
        return;
    };
    let lines = hovered_slot
        .filter(|_| cursor_item.is_none_or(SlotItem::is_empty))
        .and_then(|index| slots.get(index))
        .filter(|item| !item.is_empty())
        .map(item_tooltip_lines);
    draw_cursor_and_tooltip(out, res, cursor_item, lines.as_deref(), Some(mouse_gui));
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_container_slots_and_overlays(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    gui_left: i32,
    gui_top: i32,
    slot_positions: &[(i32, i32)],
    slots: &[SlotItem],
    hovered_slot: Option<usize>,
    labels: &[(&str, i32, i32)],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
    draw_hover_tooltip: bool,
) {
    draw_slots_and_labels(out, gui_left, gui_top, slot_positions, slots, hovered_slot, labels, res.scale_factor as f32);
    draw_cursor_and_slot_tooltip(
        out,
        res,
        slots,
        hovered_slot.filter(|_| draw_hover_tooltip),
        cursor_item,
        mouse_x_px,
        mouse_y_px,
    );
}
