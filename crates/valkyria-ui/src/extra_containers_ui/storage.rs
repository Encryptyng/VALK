//! These containers have one standard panel, an inventory and a title.
use super::{
    BREWING_SLOT_POSITIONS, BrewingUiState, DISPENSER_SLOT_POSITIONS, HOPPER_HEIGHT, HOPPER_SLOT_POSITIONS,
    UV_CONTAINER_176X166, UV_HOPPER_BG, WHITE, resolve_container_title,
};
use crate::components::{is_valid_resolution, push_scaled_textured_rect};
use crate::components::background::push_screen_backdrop;
use crate::components::items::draw_container_slots_and_overlays;
use crate::components::slots::{centered_origin, hit_test_fixed_container};
use crate::i18n_bridge::tr;
use crate::quad::measure_unicode_text;
use crate::screens::{CONTAINER_WIDTH, INVENTORY_HEIGHT, ScreenDrawBatches, ScreenTexture, SlotItem};
use crate::vanilla_hud::ScaledResolution;

/// Builds 1-to-1 vanilla 1.8.9 `GuiDispenser` (Dispenser or Dropper) draw batches using `ScreenTexture::Dispenser`.
pub fn build_dispenser_screen(
    res: ScaledResolution,
    title: &str,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    Storage::Dispenser(title).draw(res, slots, cursor_item, mouse_x_px, mouse_y_px)
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiHopper` (`176×133`) draw batches using `ScreenTexture::Hopper`.
pub fn build_hopper_screen(
    res: ScaledResolution,
    title: &str,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    Storage::Hopper(title).draw(res, slots, cursor_item, mouse_x_px, mouse_y_px)
}

#[derive(Clone, Copy)]
pub(super) enum Storage<'a> {
    Hopper(&'a str),
    Dispenser(&'a str),
    Brewing(&'a BrewingUiState),
}

impl Storage<'_> {
    pub(super) fn draw(
        self,
        res: ScaledResolution,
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
        let (texture, positions, title) = match self {
            Self::Dispenser(title) => (
                ScreenTexture::Dispenser,
                DISPENSER_SLOT_POSITIONS.as_slice(),
                resolve_container_title(title, "container.dispenser", "Dispenser"),
            ),
            Self::Hopper(title) => (
                ScreenTexture::Hopper,
                HOPPER_SLOT_POSITIONS.as_slice(),
                resolve_container_title(title, "container.hopper", "Item Hopper"),
            ),
            Self::Brewing(state) => (
                ScreenTexture::BrewingStand,
                BREWING_SLOT_POSITIONS.as_slice(),
                resolve_container_title(&state.title, "container.brewing", "Brewing Stand"),
            ),
        };
        let (height, uv, title_x) = match self {
            Self::Hopper(_) => (HOPPER_HEIGHT, UV_HOPPER_BG, 8),
            _ => (
                INVENTORY_HEIGHT,
                UV_CONTAINER_176X166,
                (CONTAINER_WIDTH - measure_unicode_text(1., &title).round() as i32) / 2,
            ),
        };
        let (gui_left, gui_top) = centered_origin(res, CONTAINER_WIDTH, height);
        push_screen_backdrop(&mut out, res);
        let panel = out.batch_mut(texture);
        push_scaled_textured_rect(panel, gui_left, gui_top, CONTAINER_WIDTH, height, uv, WHITE, gui_scale);
        if let Self::Brewing(state) = self {
            state.draw_progress(panel, gui_left, gui_top, gui_scale);
        }

        let hovered_slot = hit_test_fixed_container(res, CONTAINER_WIDTH, height, positions, mouse_x_px, mouse_y_px)
            .and_then(|slot| usize::try_from(slot).ok());
        let inventory = tr("container.inventory", "Inventory");
        draw_container_slots_and_overlays(
            &mut out,
            res,
            gui_left,
            gui_top,
            positions,
            slots,
            hovered_slot,
            &[(&title, title_x, 6), (&inventory, 8, height - 96 + 2)],
            cursor_item,
            mouse_x_px,
            mouse_y_px,
            true,
        );
        out.prune_empty();
        out
    }
}
