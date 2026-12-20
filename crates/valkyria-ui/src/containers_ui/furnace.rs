//! Furnace (`GuiFurnace` / `ContainerFurnace`)

use super::{FURNACE_SLOT_COUNT, UV_CONTAINER_176X166, WHITE};
use crate::components::push_scaled_textured_rect;
use crate::components::background::push_screen_backdrop;
use crate::components::items::draw_container_slots_and_overlays;
use crate::components::slots::{fill_player_slots, hit_test_fixed_container};
use crate::i18n_bridge::tr;
use crate::quad::measure_unicode_text;
use crate::screens::{CONTAINER_WIDTH, INVENTORY_HEIGHT, ScreenDrawBatches, ScreenTexture, SlotItem};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};

/// Exact 1.8.9 `ContainerFurnace` 39-slot `(x, y)` coordinates relative to `(gui_left, gui_top)`.
///
/// - `0`: Input (smelting) `(56, 17)`
/// - `1`: Fuel `(56, 53)`
/// - `2`: Output `(116, 35)`
/// - `3..=29`: Main inventory 3×9 `(8 + col*18, 84 + row*18)`
/// - `30..=38`: Hotbar 1×9 `(8 + col*18, 142)`
pub const FURNACE_SLOT_POSITIONS: [(i32, i32); FURNACE_SLOT_COUNT] = build_furnace_positions();

const fn build_furnace_positions() -> [(i32, i32); FURNACE_SLOT_COUNT] {
    let mut out = [(0, 0); FURNACE_SLOT_COUNT];
    out[0] = (56, 17);
    out[1] = (56, 53);
    out[2] = (116, 35);
    fill_player_slots(&mut out, 3, 8, 84, 142);
    out
}

/// Live animation state for a vanilla 1.8.9 `GuiFurnace`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FurnaceState {
    pub title: String,
    /// Remaining fuel burn ticks (`TileEntityFurnace.furnaceBurnTime`).
    pub burn_time: u16,
    /// Total burn duration of the current fuel item (`TileEntityFurnace.currentItemBurnTime`).
    pub burn_duration: u16,
    /// Elapsed cook ticks on current item (`TileEntityFurnace.cookTime`).
    pub cook_time: u16,
    /// Total cook ticks required (`TileEntityFurnace.totalCookTime`, vanilla default `200`).
    pub total_cook_time: u16,
}

impl Default for FurnaceState {
    fn default() -> Self {
        Self {
            title: "Furnace".to_string(),
            burn_time: 0,
            burn_duration: 200,
            cook_time: 0,
            total_cook_time: 200,
        }
    }
}

impl FurnaceState {
    /// Returns normalized fuel burn progress (`0.0..=1.0`).
    #[inline]
    pub fn burn_ratio(&self) -> f32 {
        if self.burn_time == 0 {
            return 0.0;
        }
        let denom = if self.burn_duration == 0 {
            200
        } else {
            self.burn_duration
        };
        (self.burn_time as f32 / denom as f32).clamp(0.0, 1.0)
    }

    /// Returns normalized cook arrow progress (`0.0..=1.0`).
    #[inline]
    pub fn cook_ratio(&self) -> f32 {
        if self.cook_time == 0 || self.total_cook_time == 0 {
            return 0.0;
        }
        (self.cook_time as f32 / self.total_cook_time as f32).clamp(0.0, 1.0)
    }

    /// Exact `GuiFurnace.getBurnLeftScaled(13)` lit flame height in GUI pixels (`0..=14`).
    #[inline]
    pub fn burn_flame_px(&self) -> i32 {
        if self.burn_time == 0 {
            return 0;
        }
        let denom = if self.burn_duration == 0 {
            200
        } else {
            self.burn_duration as i32
        };
        let k = ((self.burn_time as i32) * 13 / denom).clamp(0, 13);
        k + 1
    }

    /// Exact `GuiFurnace.getCookProgressScaled(24)` filled arrow width in GUI pixels (`0..=24`).
    #[inline]
    pub fn cook_arrow_px(&self) -> i32 {
        if self.cook_time == 0 || self.total_cook_time == 0 {
            return 0;
        }
        ((self.cook_time as i32) * 24 / (self.total_cook_time as i32)).clamp(0, 24)
    }
}

/// Returns `(gui_left, gui_top)` for the centered 176×166 `GuiFurnace` panel.
#[inline]
pub const fn furnace_origin(res: ScaledResolution) -> (i32, i32) {
    crate::inventory_origin(res)
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerFurnace` slot (`0..39`).
#[cfg(test)]
#[inline]
pub(super) const fn furnace_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < FURNACE_SLOT_COUNT {
        Some(FURNACE_SLOT_POSITIONS[slot])
    } else {
        None
    }
}

/// Hit-tests the 176×166 vanilla 1.8.9 `GuiFurnace` screen at display pixel `(mouse_x_px, mouse_y_px)`.
pub fn furnace_slot_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<i16> {
    hit_test_fixed_container(
        res,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &FURNACE_SLOT_POSITIONS,
        mouse_x_px,
        mouse_y_px,
    )
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiFurnace` draw batches with animated flame and cook arrow.
pub fn build_furnace_screen(
    res: ScaledResolution,
    state: &FurnaceState,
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
    let (gui_left, gui_top) = furnace_origin(res);

    push_screen_backdrop(&mut out, res);

    // Exact `GuiFurnace.java:34-41`: `furnace.png` main panel + animated flame + cook arrow
    {
        let furnace = out.batch_mut(ScreenTexture::Furnace);
        push_scaled_textured_rect(
            furnace,
            gui_left,
            gui_top,
            CONTAINER_WIDTH,
            INVENTORY_HEIGHT,
            UV_CONTAINER_176X166,
            WHITE,
            gui_scale,
        );

        // Exact `GuiFurnace.java:53`: `k = getBurnLeftScaled(13)` (`0..=13`), draw at `(56, 36 + 12 - k)`
        // with UV `(176, 12 - k, 14, k + 1)` -> `v_off = 13 - flame_h` for `flame_h = k + 1` in `1..=14`.
        let flame_h = state.burn_flame_px().clamp(0, 14);
        if flame_h > 0 {
            let v_off = (13 - flame_h).max(0);
            push_scaled_textured_rect(
                furnace,
                gui_left + 56,
                gui_top + 36 + v_off,
                14,
                flame_h,
                sprite_uv(176, v_off as u32, 14, flame_h as u32),
                WHITE,
                gui_scale,
            );
        }

        let arrow_w = state.cook_arrow_px();
        if arrow_w > 0 {
            let draw_w = (arrow_w + 1).min(24);
            push_scaled_textured_rect(
                furnace,
                gui_left + 79,
                gui_top + 34,
                draw_w,
                16,
                sprite_uv(176, 14, draw_w as u32, 16),
                WHITE,
                gui_scale,
            );
        }
    }

    let title = crate::extra_containers_ui::resolve_container_title(
        &state.title,
        "container.furnace",
        "Furnace",
    );
    let title_x = (CONTAINER_WIDTH - measure_unicode_text(1.0, &title).round() as i32) / 2;
    let inv_label = tr("container.inventory", "Inventory");

    let hovered_slot = furnace_slot_at(res, mouse_x_px, mouse_y_px)
        .filter(|&id| id >= 0 && (id as usize) < FURNACE_SLOT_COUNT)
        .map(|id| id as usize);

    draw_container_slots_and_overlays(
        &mut out,
        res,
        gui_left,
        gui_top,
        &FURNACE_SLOT_POSITIONS,
        slots,
        hovered_slot,
        &[(title.as_ref(), title_x, 6), (inv_label.as_ref(), 8, 72)],
        cursor_item,
        mouse_x_px,
        mouse_y_px,
        true,
    );

    out.prune_empty();
    out
}
