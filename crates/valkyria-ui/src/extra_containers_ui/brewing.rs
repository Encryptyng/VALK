//! Brewing Stand (`GuiBrewingStand` / `ContainerBrewingStand`)

use super::{BREWING_TOTAL_TICKS, WHITE, storage};
use crate::components::push_scaled_textured_rect;
use crate::quad::UiDrawList;
use crate::screens::{ScreenDrawBatches, SlotItem};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};

/// Exact vanilla 7-step bubble height lookup (`GuiBrewingStand.java:42-63`).
pub(super) const BREWING_BUBBLE_LENGTHS: [i32; 7] = [29, 24, 20, 16, 11, 6, 0];

/// Live UI animation state for vanilla 1.8.9 `GuiBrewingStand`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrewingUiState {
    /// Container title (default `"Brewing Stand"`).
    pub title: String,
    /// Remaining brew ticks (`0` = idle; `400` down to `1` while brewing).
    pub brew_time: u16,
}

impl Default for BrewingUiState {
    fn default() -> Self {
        Self { title: "Brewing Stand".to_string(), brew_time: 0 }
    }
}

impl BrewingUiState {
    /// Exact `GuiBrewingStand.java:36` downward progress arrow height in pixels (`0..=28`).
    #[inline]
    pub fn arrow_height_px(&self) -> i32 {
        if self.brew_time == 0 {
            return 0;
        }
        let clamped = self.brew_time.min(BREWING_TOTAL_TICKS) as f32;
        ((28.0 * (1.0 - clamped / (BREWING_TOTAL_TICKS as f32))) as i32).clamp(0, 28)
    }

    /// Exact `GuiBrewingStand.java:41-63` rising bubble gauge height in pixels (`0..=29`).
    #[inline]
    pub fn bubble_height_px(&self) -> i32 {
        if self.brew_time == 0 {
            return 0;
        }
        BREWING_BUBBLE_LENGTHS[((self.brew_time / 2) as usize) % BREWING_BUBBLE_LENGTHS.len()]
    }

    pub(super) fn draw_progress(&self, brewing: &mut UiDrawList, gui_left: i32, gui_top: i32, gui_scale: f32) {
        let arrow_h = self.arrow_height_px();
        if arrow_h > 0 {
            push_scaled_textured_rect(
                brewing,
                gui_left + 97,
                gui_top + 16,
                9,
                arrow_h,
                sprite_uv(176, 0, 9, arrow_h as u32),
                WHITE,
                gui_scale,
            );
        }

        let bubble_h = self.bubble_height_px();
        if bubble_h > 0 {
            let v_off = 29 - bubble_h;
            push_scaled_textured_rect(
                brewing,
                gui_left + 65,
                gui_top + 14 + v_off,
                12,
                bubble_h,
                sprite_uv(185, v_off as u32, 12, bubble_h as u32),
                WHITE,
                gui_scale,
            );
        }
    }
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiBrewingStand` draw batches using `ScreenTexture::BrewingStand`.
pub fn build_brewing_screen(
    res: ScaledResolution,
    state: &BrewingUiState,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    storage::Storage::Brewing(state).draw(res, slots, cursor_item, mouse_x_px, mouse_y_px)
}
