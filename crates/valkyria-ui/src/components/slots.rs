//! Shared geometry for containers with fixed slot positions.
use super::point_in_rect;
use crate::screens::is_point_in_region;
use crate::{CONTAINER_WIDTH, INVENTORY_HEIGHT};
use crate::{OUTSIDE_CONTAINER_SLOT, ScaledResolution, SlotItem, mouse_to_gui};

#[inline]
pub(crate) const fn is_point_in_slot(rel_x: i32, rel_y: i32, slot_x: i32, slot_y: i32) -> bool {
    is_point_in_region(slot_x, slot_y, 16, 16, rel_x, rel_y)
}

#[inline]
pub(crate) const fn centered_origin(res: ScaledResolution, width: i32, height: i32) -> (i32, i32) {
    ((res.scaled_width as i32 - width) / 2, (res.scaled_height as i32 - height) / 2)
}

pub(crate) fn hit_test_fixed_container(
    res: ScaledResolution,
    width: i32,
    height: i32,
    positions: &[(i32, i32)],
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<i16> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (gui_left, gui_top) = centered_origin(res, width, height);
    if !point_in_rect(mouse_gui_x, mouse_gui_y, gui_left, gui_top, width, height) {
        return Some(OUTSIDE_CONTAINER_SLOT);
    }

    let rel_x = mouse_gui_x - gui_left;
    let rel_y = mouse_gui_y - gui_top;
    for (idx, &(slot_x, slot_y)) in positions.iter().enumerate() {
        if is_point_in_slot(rel_x, rel_y, slot_x, slot_y) {
            return Some(idx as i16);
        }
    }
    None
}

pub(crate) fn item_tooltip_lines(item: &SlotItem) -> Vec<String> {
    let mut lines = Vec::with_capacity(1 + item.lore.len());
    if item.display_name.is_empty() {
        lines.push(format!("Item #{}", item.item_id));
    } else {
        lines.push(item.display_name.clone());
    }
    lines.extend(item.lore.iter().cloned());
    lines
}

pub(crate) const fn fill_player_slots<const N: usize>(
    out: &mut [(i32, i32); N],
    start_idx: usize,
    inv_x: i32,
    inv_y: i32,
    hotbar_y: i32,
) {
    let mut i = 0;
    while i < 27 {
        let row = (i / 9) as i32;
        let col = (i % 9) as i32;
        out[start_idx + i] = (inv_x + col * 18, inv_y + row * 18);
        i += 1;
    }
    let mut col = 0;
    while col < 9 {
        out[start_idx + 27 + col] = (inv_x + (col as i32) * 18, hotbar_y);
        col += 1;
    }
}

/// Vanilla `GuiRepair` (Anvil) slot count (`3` anvil + `27` main + `9` hotbar = `39`).
pub const ANVIL_SLOT_COUNT: usize = 39;
/// Exact 1.8.9 `ContainerRepair` 39-slot `(x, y)` coordinates relative to `(gui_left, gui_top)`.
///
/// - `0`: Left input `(27, 47)` (`ContainerRepair.java:44`)
/// - `1`: Right input `(76, 47)` (`ContainerRepair.java:45`)
/// - `2`: Output `(134, 47)` (`ContainerRepair.java:47`)
/// - `3..=29`: Main inventory 3×9 `(8 + col*18, 84 + row*18)`
/// - `30..=38`: Hotbar 1×9 `(8 + col*18, 142)`
pub const ANVIL_SLOT_POSITIONS: [(i32, i32); ANVIL_SLOT_COUNT] = build_anvil_positions();

const fn build_anvil_positions() -> [(i32, i32); ANVIL_SLOT_COUNT] {
    let mut out = [(0, 0); ANVIL_SLOT_COUNT];
    out[0] = (27, 47);
    out[1] = (76, 47);
    out[2] = (134, 47);
    fill_player_slots(&mut out, 3, 8, 84, 142);
    out
}

/// Returns `(gui_left, gui_top)` for the centered `176×166` `GuiRepair` panel.
#[inline]
pub const fn anvil_origin(res: ScaledResolution) -> (i32, i32) {
    centered_origin(res, CONTAINER_WIDTH, INVENTORY_HEIGHT)
}

/// Hit-tests the 39 slots of `GuiRepair` (`Some(-999)` outside, `Some(0..=38)` on slot, `None` in padding).
pub fn anvil_slot_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<i16> {
    hit_test_fixed_container(res, CONTAINER_WIDTH, INVENTORY_HEIGHT, &ANVIL_SLOT_POSITIONS, mouse_x_px, mouse_y_px)
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerRepair` slot (`0..39`).
#[cfg(test)]
#[inline]
pub(crate) const fn anvil_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < ANVIL_SLOT_COUNT { Some(ANVIL_SLOT_POSITIONS[slot]) } else { None }
}

/// Vanilla `GuiBrewingStand` slot count (`4` stand + `27` main + `9` hotbar = `40`).
pub const BREWING_SLOT_COUNT: usize = 40;
/// Exact 1.8.9 `ContainerBrewingStand` 40-slot `(x, y)` coordinates relative to `(gui_left, gui_top)`.
///
/// - `0`: Left bottle `(56, 46)` (`ContainerBrewingStand.java:16`)
/// - `1`: Center bottle `(79, 53)` (`ContainerBrewingStand.java:17`)
/// - `2`: Right bottle `(102, 46)` (`ContainerBrewingStand.java:18`)
/// - `3`: Ingredient `(79, 17)` (`ContainerBrewingStand.java:19`)
/// - `4..=30`: Main inventory 3×9 `(8 + col*18, 84 + row*18)`
/// - `31..=39`: Hotbar 1×9 `(8 + col*18, 142)`
pub const BREWING_SLOT_POSITIONS: [(i32, i32); BREWING_SLOT_COUNT] = build_brewing_positions();

const fn build_brewing_positions() -> [(i32, i32); BREWING_SLOT_COUNT] {
    let mut out = [(0, 0); BREWING_SLOT_COUNT];
    out[0] = (56, 46);
    out[1] = (79, 53);
    out[2] = (102, 46);
    out[3] = (79, 17);
    fill_player_slots(&mut out, 4, 8, 84, 142);
    out
}

/// Returns `(gui_left, gui_top)` for the centered `176×166` `GuiBrewingStand` panel.
#[inline]
pub const fn brewing_origin(res: ScaledResolution) -> (i32, i32) {
    centered_origin(res, CONTAINER_WIDTH, INVENTORY_HEIGHT)
}

/// Hit-tests the 40 slots of `GuiBrewingStand` (`Some(-999)` outside, `Some(0..=39)` on slot, `None` in padding).
pub fn brewing_slot_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<i16> {
    hit_test_fixed_container(res, CONTAINER_WIDTH, INVENTORY_HEIGHT, &BREWING_SLOT_POSITIONS, mouse_x_px, mouse_y_px)
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerBrewingStand` slot (`0..40`).
#[cfg(test)]
#[inline]
pub(crate) const fn brewing_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < BREWING_SLOT_COUNT { Some(BREWING_SLOT_POSITIONS[slot]) } else { None }
}

/// Vanilla `GuiDispenser` / Dropper slot count (`9` grid + `27` main + `9` hotbar = `45`).
pub const DISPENSER_SLOT_COUNT: usize = 45;
/// Exact 1.8.9 `ContainerDispenser` 45-slot `(x, y)` coordinates relative to `(gui_left, gui_top)`.
///
/// - `0..=8`: 3×3 grid starting at `(62, 17)` (`ContainerDispenser.java:14`)
/// - `9..=35`: Main inventory 3×9 `(8 + col*18, 84 + row*18)`
/// - `36..=44`: Hotbar 1×9 `(8 + col*18, 142)`
pub const DISPENSER_SLOT_POSITIONS: [(i32, i32); DISPENSER_SLOT_COUNT] = build_dispenser_positions();

const fn build_dispenser_positions() -> [(i32, i32); DISPENSER_SLOT_COUNT] {
    let mut out = [(0, 0); DISPENSER_SLOT_COUNT];
    let mut i = 0;
    while i < 9 {
        let row = (i / 3) as i32;
        let col = (i % 3) as i32;
        out[i] = (62 + col * 18, 17 + row * 18);
        i += 1;
    }
    fill_player_slots(&mut out, 9, 8, 84, 142);
    out
}

/// Returns `(gui_left, gui_top)` for the centered `176×166` `GuiDispenser` panel.
#[inline]
pub const fn dispenser_origin(res: ScaledResolution) -> (i32, i32) {
    centered_origin(res, CONTAINER_WIDTH, INVENTORY_HEIGHT)
}

/// Hit-tests the 45 slots of `GuiDispenser` / Dropper (`Some(-999)` outside, `Some(0..=44)` on slot).
pub fn dispenser_slot_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<i16> {
    hit_test_fixed_container(res, CONTAINER_WIDTH, INVENTORY_HEIGHT, &DISPENSER_SLOT_POSITIONS, mouse_x_px, mouse_y_px)
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerDispenser` slot (`0..45`).
#[cfg(test)]
#[inline]
pub(crate) const fn dispenser_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < DISPENSER_SLOT_COUNT { Some(DISPENSER_SLOT_POSITIONS[slot]) } else { None }
}

/// Vanilla `GuiEnchantment` slot count (`2` table + `27` main + `9` hotbar = `38`).
pub const ENCHANTING_SLOT_COUNT: usize = 38;
/// Exact 1.8.9 `ContainerEnchantment` 38-slot `(x, y)` coordinates relative to `(gui_left, gui_top)`.
///
/// - `0`: Item to enchant `(15, 47)` (`ContainerEnchantment.java:45`)
/// - `1`: Lapis Lazuli `(35, 47)` (`ContainerEnchantment.java:56`)
/// - `2..=28`: Main inventory 3×9 `(8 + col*18, 84 + row*18)`
/// - `29..=37`: Hotbar 1×9 `(8 + col*18, 142)`
pub const ENCHANTING_SLOT_POSITIONS: [(i32, i32); ENCHANTING_SLOT_COUNT] = build_enchanting_positions();

const fn build_enchanting_positions() -> [(i32, i32); ENCHANTING_SLOT_COUNT] {
    let mut out = [(0, 0); ENCHANTING_SLOT_COUNT];
    out[0] = (15, 47);
    out[1] = (35, 47);
    fill_player_slots(&mut out, 2, 8, 84, 142);
    out
}

/// Returns `(gui_left, gui_top)` for the centered `176×166` `GuiEnchantment` panel.
#[inline]
pub const fn enchanting_origin(res: ScaledResolution) -> (i32, i32) {
    centered_origin(res, CONTAINER_WIDTH, INVENTORY_HEIGHT)
}

/// Hit-tests the 38 slots of `GuiEnchantment` (`Some(-999)` outside, `Some(0..=37)` on slot, `None` in padding).
pub fn enchanting_slot_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<i16> {
    hit_test_fixed_container(res, CONTAINER_WIDTH, INVENTORY_HEIGHT, &ENCHANTING_SLOT_POSITIONS, mouse_x_px, mouse_y_px)
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerEnchantment` slot (`0..38`).
#[cfg(test)]
#[inline]
pub(crate) const fn enchanting_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < ENCHANTING_SLOT_COUNT { Some(ENCHANTING_SLOT_POSITIONS[slot]) } else { None }
}

/// Vanilla `GuiHopper.ySize` (`133`, `GuiHopper.java:21`).
pub const HOPPER_HEIGHT: i32 = 133;
/// Vanilla `GuiHopper` slot count (`5` hopper + `27` main + `9` hotbar = `41`).
pub const HOPPER_SLOT_COUNT: usize = 41;
/// Exact 1.8.9 `ContainerHopper` 41-slot `(x, y)` coordinates relative to `(gui_left, gui_top)`.
///
/// - `0..=4`: 5 hopper slots `(44 + col*18, 20)` (`ContainerHopper.java:16`)
/// - `5..=31`: Main inventory 3×9 `(8 + col*18, 51 + row*18)` (`ContainerHopper.java:21`)
/// - `32..=40`: Hotbar 1×9 `(8 + col*18, 109)` (`ContainerHopper.java:26`)
pub const HOPPER_SLOT_POSITIONS: [(i32, i32); HOPPER_SLOT_COUNT] = build_hopper_positions();

const fn build_hopper_positions() -> [(i32, i32); HOPPER_SLOT_COUNT] {
    let mut out = [(0, 0); HOPPER_SLOT_COUNT];
    let mut col = 0;
    while col < 5 {
        out[col] = (44 + (col as i32) * 18, 20);
        col += 1;
    }
    fill_player_slots(&mut out, 5, 8, 51, 109);
    out
}

/// Returns `(gui_left, gui_top)` for the centered `176×133` `GuiHopper` panel.
#[inline]
pub const fn hopper_origin(res: ScaledResolution) -> (i32, i32) {
    centered_origin(res, CONTAINER_WIDTH, HOPPER_HEIGHT)
}

/// Hit-tests the 41 slots of `GuiHopper` (`Some(-999)` outside, `Some(0..=40)` on slot, `None` in padding).
pub fn hopper_slot_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<i16> {
    hit_test_fixed_container(res, CONTAINER_WIDTH, HOPPER_HEIGHT, &HOPPER_SLOT_POSITIONS, mouse_x_px, mouse_y_px)
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerHopper` slot (`0..41`).
#[cfg(test)]
#[inline]
pub(crate) const fn hopper_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < HOPPER_SLOT_COUNT { Some(HOPPER_SLOT_POSITIONS[slot]) } else { None }
}
