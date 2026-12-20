//! Horse Inventory (`GuiScreenHorseInventory` / `ContainerHorseInventory`)

use super::{
    HORSE_ARMOR_SLOT_POS, HORSE_BASE_SLOT_COUNT, HORSE_CHESTED_SLOT_COUNT, HORSE_CHEST_SLOT_COUNT,
    HORSE_SADDLE_SLOT_POS, WHITE, resolve_container_title,
};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_textured_rect};
use crate::components::background::push_screen_backdrop;
use crate::components::items::draw_container_slots_and_overlays;
use crate::components::slots::{centered_origin, is_point_in_slot};
use crate::i18n_bridge::tr;
use crate::screens::{
    CONTAINER_WIDTH, INVENTORY_HEIGHT, OUTSIDE_CONTAINER_SLOT, ScreenDrawBatches, ScreenTexture, SlotItem,
    mouse_to_gui,
};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};

/// Interactive UI state for vanilla 1.8.9 `GuiScreenHorseInventory` (`176×166`).
///
/// - Slot `0`: Saddle `(8, 18)`
/// - Slot `1`: Armor `(8, 36)` (active when `can_wear_armor` is `true`)
/// - Optional 3×5 donkey/mule chest slots `2..=16` at `(80 + col*18, 18 + row*18)` when `has_chest`
/// - Player main inventory 3×9 at `(8 + col*18, 84 + row*18)`
/// - Player hotbar 1×9 at `(8 + col*18, 142)`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HorseInventoryState {
    /// Container title (default `"Horse"`, e.g. `"Donkey"` or `"Mule"`).
    pub title: String,
    /// Whether this donkey/mule has a chest attached, exposing the 3×5 grid at `(80, 18)`.
    pub has_chest: bool,
    /// Whether this horse can equip horse armor in slot `1` at `(8, 36)`.
    pub can_wear_armor: bool,
}

impl Default for HorseInventoryState {
    fn default() -> Self {
        Self {
            title: "Horse".to_string(),
            has_chest: false,
            can_wear_armor: true,
        }
    }
}

impl HorseInventoryState {
    /// Creates a standard horse inventory state (saddle + armor, no chest).
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a donkey/mule inventory state (no armor slot, optional 3×5 chest).
    pub fn donkey(has_chest: bool) -> Self {
        Self {
            title: "Donkey".to_string(),
            has_chest,
            can_wear_armor: false,
        }
    }

    /// Total number of slots in this horse container (`38` without chest, `53` with chest).
    #[inline]
    pub const fn slot_count(&self) -> usize {
        horse_slot_count(self.has_chest)
    }
}

/// Returns `(gui_left, gui_top)` for the centered `176×166` `GuiScreenHorseInventory` panel.
#[inline]
pub const fn horse_origin(res: ScaledResolution) -> (i32, i32) {
    centered_origin(res, CONTAINER_WIDTH, INVENTORY_HEIGHT)
}

/// Returns total slot count for `ContainerHorseInventory` (`38` without chest, `53` with 3×5 chest).
#[inline]
pub const fn horse_slot_count(has_chest: bool) -> usize {
    if has_chest {
        HORSE_CHESTED_SLOT_COUNT
    } else {
        HORSE_BASE_SLOT_COUNT
    }
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerHorseInventory` slot.
///
/// Exact 1.8.9 `ContainerHorseInventory.java:18-62`:
/// - `0`: Saddle `(8, 18)`
/// - `1`: Armor `(8, 36)`
/// - If `has_chest`:
///   - `2..=16`: 3×5 chest `(80 + col*18, 18 + row*18)`
///   - `17..=43`: Main inventory 3×9 `(8 + col*18, 84 + row*18)`
///   - `44..=52`: Hotbar 1×9 `(8 + col*18, 142)`
/// - If `!has_chest`:
///   - `2..=28`: Main inventory 3×9 `(8 + col*18, 84 + row*18)`
///   - `29..=37`: Hotbar 1×9 `(8 + col*18, 142)`
#[inline]
pub const fn horse_slot_pos(has_chest: bool, slot: usize) -> Option<(i32, i32)> {
    if slot == 0 {
        return Some(HORSE_SADDLE_SLOT_POS);
    }
    if slot == 1 {
        return Some(HORSE_ARMOR_SLOT_POS);
    }
    if has_chest {
        if slot < 2 + HORSE_CHEST_SLOT_COUNT {
            let idx = slot - 2;
            let row = (idx / 5) as i32;
            let col = (idx % 5) as i32;
            return Some((80 + col * 18, 18 + row * 18));
        }
        let inv_start = 2 + HORSE_CHEST_SLOT_COUNT;
        if slot < inv_start + 27 {
            let idx = slot - inv_start;
            let row = (idx / 9) as i32;
            let col = (idx % 9) as i32;
            return Some((8 + col * 18, 84 + row * 18));
        }
        let hotbar_start = inv_start + 27;
        if slot < hotbar_start + 9 {
            let col = (slot - hotbar_start) as i32;
            return Some((8 + col * 18, 142));
        }
        None
    } else {
        if slot < 2 + 27 {
            let idx = slot - 2;
            let row = (idx / 9) as i32;
            let col = (idx % 9) as i32;
            return Some((8 + col * 18, 84 + row * 18));
        }
        if slot < 2 + 27 + 9 {
            let col = (slot - (2 + 27)) as i32;
            return Some((8 + col * 18, 142));
        }
        None
    }
}

/// Hit-tests `GuiScreenHorseInventory` slots (`Some(-999)` outside, `Some(slot)` on slot, `None` in padding).
///
/// Honors `state.has_chest` (15 extra donkey/mule chest slots) and `state.can_wear_armor`
/// (slot 1 is skipped when `false`, matching `ContainerHorseInventory.java:33`).
pub fn horse_slot_at(
    res: ScaledResolution,
    state: &HorseInventoryState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<i16> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (gui_left, gui_top) = horse_origin(res);
    if !point_in_rect(mouse_gui_x, mouse_gui_y, gui_left, gui_top, CONTAINER_WIDTH, INVENTORY_HEIGHT) {
        return Some(OUTSIDE_CONTAINER_SLOT);
    }

    let rel_x = mouse_gui_x - gui_left;
    let rel_y = mouse_gui_y - gui_top;
    let total = state.slot_count();
    for idx in 0..total {
        if idx == 1 && !state.can_wear_armor {
            continue;
        }
        if let Some((sx, sy)) = horse_slot_pos(state.has_chest, idx)
            && is_point_in_slot(rel_x, rel_y, sx, sy)
        {
            return Some(idx as i16);
        }
    }
    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiScreenHorseInventory` (`176×166`) draw batches.
pub fn build_horse_inventory_screen(
    res: ScaledResolution,
    state: &HorseInventoryState,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = horse_origin(res);
    let total = state.slot_count();

    let mut positions = Vec::with_capacity(total);
    for idx in 0..total {
        if let Some(pos) = horse_slot_pos(state.has_chest, idx) {
            positions.push(pos);
        }
    }

    push_screen_backdrop(&mut out, res);

    // 1. Authentic vanilla `textures/gui/container/horse.png` (`GuiScreenHorseInventory.java:65-78`)
    {
        let horse = out.batch_mut(ScreenTexture::Horse);
        push_scaled_textured_rect(
            horse,
            gui_left,
            gui_top,
            CONTAINER_WIDTH,
            INVENTORY_HEIGHT,
            sprite_uv(0, 0, CONTAINER_WIDTH as u32, INVENTORY_HEIGHT as u32),
            WHITE,
            gui_scale,
        );
        if state.has_chest {
            push_scaled_textured_rect(
                horse,
                gui_left + 79,
                gui_top + 17,
                90,
                54,
                sprite_uv(0, 166, 90, 54),
                WHITE,
                gui_scale,
            );
        }
        if state.can_wear_armor {
            push_scaled_textured_rect(
                horse,
                gui_left + 7,
                gui_top + 35,
                18,
                18,
                sprite_uv(0, 220, 18, 18),
                WHITE,
                gui_scale,
            );
        }
    }

    let hovered_slot = horse_slot_at(res, state, mouse_x_px, mouse_y_px)
        .filter(|&id| id >= 0 && (id as usize) < total)
        .map(|id| id as usize);

    // Filter out slot 1 item if horse cannot wear armor so it never draws invisibly
    let render_slots: Vec<SlotItem> = (0..total)
        .map(|idx| {
            if idx == 1 && !state.can_wear_armor {
                SlotItem::default()
            } else {
                slots.get(idx).cloned().unwrap_or_default()
            }
        })
        .collect();

    let title = resolve_container_title(&state.title, "entity.horse.name", "Horse");
    let inv_label = tr("container.inventory", "Inventory");

    draw_container_slots_and_overlays(
        &mut out,
        res,
        gui_left,
        gui_top,
        &positions,
        &render_slots,
        hovered_slot,
        &[
            (title.as_ref(), 8, 6),
            (inv_label.as_ref(), 8, INVENTORY_HEIGHT - 96 + 2),
        ],
        cursor_item,
        mouse_x_px,
        mouse_y_px,
        true,
    );

    out.prune_empty();
    out
}
