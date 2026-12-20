//! Anvil (`GuiRepair` / `ContainerRepair`)

use super::ANVIL_RENAME_MAX_LEN;
use crate::screens::{ScreenDrawBatches, SlotItem};
use crate::vanilla_hud::ScaledResolution;
#[cfg(test)]
use crate::extra_containers_ui::{ANVIL_RENAME_BAR_RECT, AnvilAction, hit_anvil};
use crate::extra_containers_ui::{
    ANVIL_RENAME_FIELD_RECT, ANVIL_TOO_EXPENSIVE_LEVEL, AnvilScreen, RenameField, anvil_cost,
};

/// Interactive state for a vanilla 1.8.9 `GuiRepair` (Anvil).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnvilState {
    pub rename_text: String,
    pub rename_focused: bool,
    /// `true` when an item is placed in the left input slot (`anvil.png` enabled bar).
    pub rename_enabled: bool,
    /// XP level cost (`> 0` displays `"Enchantment Cost: N"` or `"Too Expensive!"`).
    pub repair_cost: i32,
    /// Current player XP level (determines green vs red cost text).
    pub player_level: i32,
    /// Creative mode bypasses the 40-level cap and level affordability check.
    pub creative_mode: bool,
    /// Draws the vanilla red cross over the output arrow when input combination is invalid.
    pub has_invalid_output: bool,
}

impl Default for AnvilState {
    fn default() -> Self {
        Self {
            rename_text: String::new(),
            rename_focused: false,
            rename_enabled: false,
            repair_cost: 0,
            player_level: 0,
            creative_mode: false,
            has_invalid_output: false,
        }
    }
}

impl AnvilState {
    /// Returns `true` if the player can afford `repair_cost` (green text in `GuiRepair.java:124-137`).
    #[inline]
    pub const fn can_afford(&self) -> bool {
        if self.creative_mode {
            return true;
        }
        self.repair_cost < ANVIL_TOO_EXPENSIVE_LEVEL && self.player_level >= self.repair_cost
    }

    /// Returns the formatted vanilla cost line and its exact green/red color, if visible.
    pub fn cost_display(&self) -> Option<(String, [f32; 4])> {
        anvil_cost(self.repair_cost, self.player_level, self.creative_mode, true)
    }

    /// Appends a character to the rename field (capped at vanilla's 30-char limit).
    pub fn push_rename_char(&mut self, ch: char) {
        if !self.rename_enabled || ch.is_control() || self.rename_text.chars().count() >= ANVIL_RENAME_MAX_LEN {
            return;
        }
        self.rename_text.push(ch);
    }

    /// Removes the last character from the rename field.
    pub fn backspace_rename(&mut self) {
        if self.rename_enabled {
            self.rename_text.pop();
        }
    }
}

/// Interactive hit result for `GuiRepair`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnvilHit {
    Slot(i16),
    RenameBox,
    Outside,
}

/// Returns `(x, y, w, h)` relative to `(gui_left, gui_top)` for the Anvil rename input box.
///
/// Exact `GuiRepair.java:46-47`: text box at `(62, 24, 103, 12)` inside outer bar `(59, 20, 110, 16)`.
#[inline]
pub const fn anvil_rename_box_rect() -> (i32, i32, i32, i32) {
    ANVIL_RENAME_FIELD_RECT
}

/// Full hit-tester for `GuiRepair` distinguishing slots, rename text box, and outside drops.
#[cfg(test)]
pub(super) fn anvil_hit_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<AnvilHit> {
    hit_anvil(res, mouse_x_px, mouse_y_px, ANVIL_RENAME_BAR_RECT).map(|action| match action {
        AnvilAction::ClickSlot(slot) => AnvilHit::Slot(slot),
        AnvilAction::FocusRenameField => AnvilHit::RenameBox,
        AnvilAction::ClickOutside => AnvilHit::Outside,
    })
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiRepair` (Anvil) draw batches.
pub fn build_anvil_screen(
    res: ScaledResolution,
    state: &AnvilState,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
    time_secs: f64,
) -> ScreenDrawBatches {
    let has_output = slots.get(2).is_some_and(|slot| !slot.is_empty());
    AnvilScreen {
        rename: RenameField::Preview { text: &state.rename_text, focused: state.rename_focused },
        rename_enabled: state.rename_enabled,
        invalid_output: state.has_invalid_output,
        cost: anvil_cost(state.repair_cost, state.player_level, state.creative_mode, has_output),
    }
    .paint(res, slots, cursor_item, mouse_x_px, mouse_y_px, time_secs)
}
