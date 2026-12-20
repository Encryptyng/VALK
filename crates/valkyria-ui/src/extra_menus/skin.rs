//! Adapter for callers that store the seven displayed skin parts as a packet byte.
use super::SKIN_PART_ALL;
use crate::screens::ScreenDrawBatches;
use crate::vanilla_hud::ScaledResolution;
use crate::settings_screens::{self, SkinCustomizationValues};
pub use crate::settings_screens::{
    SkinCustomizationAction, SkinModelPart as SkinPart, skin_done_button_rect as skin_done_rect,
    skin_part_button_rect as skin_part_rect,
};

/// Vanilla 1.8.9 `GuiCustomizeSkin` state backed by the exact `C15 ClientSettings`
/// `displayed_skin_parts: u8` bitmask (`0x01`..`0x40`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkinCustomizationState {
    pub displayed_skin_parts: u8,
}

impl Default for SkinCustomizationState {
    fn default() -> Self {
        Self { displayed_skin_parts: SKIN_PART_ALL }
    }
}

impl SkinCustomizationState {
    pub const fn new() -> Self {
        Self::from_bitmask(SKIN_PART_ALL)
    }

    pub const fn from_bitmask(mask: u8) -> Self {
        Self { displayed_skin_parts: SkinCustomizationValues::from_bitmask(mask).bitmask() }
    }

    const fn values(self) -> SkinCustomizationValues {
        SkinCustomizationValues { enabled_mask: self.displayed_skin_parts }
    }

    pub const fn bitmask(self) -> u8 {
        self.values().bitmask()
    }
    pub const fn is_enabled(self, part: SkinPart) -> bool {
        self.values().is_enabled(part)
    }

    pub fn set_enabled(&mut self, part: SkinPart, enabled: bool) {
        self.apply(SkinCustomizationAction::TogglePart(part, enabled));
    }

    pub fn toggle(&mut self, part: SkinPart) -> bool {
        let next = !self.is_enabled(part);
        self.set_enabled(part, next);
        next
    }

    pub fn apply(&mut self, action: SkinCustomizationAction) -> bool {
        let mut values = self.values();
        let done = values.apply(action);
        self.displayed_skin_parts = values.enabled_mask;
        done
    }
}

/// Hit-tests `GuiCustomizeSkin` at physical display pixel `(mouse_x_px, mouse_y_px)`.
pub fn skin_customization_click_at(
    res: ScaledResolution,
    state: &SkinCustomizationState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<SkinCustomizationAction> {
    settings_screens::skin_customization_click_at(res, &state.values(), mouse_x_px, mouse_y_px)
}
/// Builds 1-to-1 vanilla 1.8.9 `GuiCustomizeSkin` draw batches.
pub fn build_skin_customization_screen(
    res: ScaledResolution,
    state: &SkinCustomizationState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    settings_screens::build_skin_customization_screen(res, &state.values(), mouse_x_px, mouse_y_px)
}
