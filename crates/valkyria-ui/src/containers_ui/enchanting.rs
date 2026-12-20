//! Enchanting Table (`GuiEnchantment` / `ContainerEnchantment`)

use super::ENCHANTING_OPTION_COUNT;
use crate::screens::{ScreenDrawBatches, SlotItem};
use crate::vanilla_hud::ScaledResolution;

pub use crate::extra_containers_ui::enchanting_button_rect as enchanting_option_rect;
use crate::extra_containers_ui::{EnchantingAction, EnchantingTable, Offer, enchanting_target_at};

/// One of the 3 clickable enchantment level option rows in `GuiEnchantment`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnchantingOption {
    /// Required XP level (`0` = empty/unavailable row).
    pub level_cost: u16,
    /// Arcane rune phrase shown inside the option button.
    pub rune_text: String,
    /// Optional 1.8.9 enchantment clue shown on hover (e.g., `"Sharpness IV"`).
    pub clue_name: Option<String>,
}

/// Live state for a vanilla 1.8.9 `GuiEnchantment` screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnchantingState {
    pub title: String,
    pub options: [EnchantingOption; ENCHANTING_OPTION_COUNT],
    pub player_level: i32,
    pub lapis_count: u8,
    pub creative_mode: bool,
}

impl Default for EnchantingState {
    fn default() -> Self {
        Self {
            title: "Enchant".to_string(),
            options: [EnchantingOption::default(), EnchantingOption::default(), EnchantingOption::default()],
            player_level: 0,
            lapis_count: 0,
            creative_mode: false,
        }
    }
}

impl EnchantingState {
    fn offer(&self, row: usize) -> Offer<'_> {
        let option = &self.options[row];
        Offer {
            level_cost: option.level_cost,
            lapis_cost: (row + 1) as u8,
            rune_text: &option.rune_text,
            clue_name: option.clue_name.as_deref(),
        }
    }

    /// Returns `true` if option row `row_idx` (`0..3`) is populated and affordable.
    #[inline]
    pub fn is_option_selectable(&self, row_idx: usize) -> bool {
        row_idx < self.options.len()
            && self.offer(row_idx).selectable(self.player_level, self.lapis_count, self.creative_mode)
    }
}

/// Interactive hit result for `GuiEnchantment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnchantingHit {
    /// Clicked container slot (`0..=37`: `0` item, `1` lapis, `2..=37` player inventory).
    Slot(i16),
    /// Clicked one of the 3 enchantment level rows (`0..3`).
    EnchantOption(usize),
    /// Clicked outside the 176×166 container bounds.
    Outside,
}

/// Full hit-tester for `GuiEnchantment` covering slots, all 3 option rows, and outside drops.
pub fn enchanting_hit_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<EnchantingHit> {
    enchanting_target_at(res, mouse_x_px, mouse_y_px).map(|target| match target {
        EnchantingAction::ClickSlot(id) => EnchantingHit::Slot(id),
        EnchantingAction::Enchant(row) => EnchantingHit::EnchantOption(row),
        EnchantingAction::ClickOutside => EnchantingHit::Outside,
    })
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiEnchantment` draw batches.
pub fn build_enchanting_screen(
    res: ScaledResolution,
    state: &EnchantingState,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    EnchantingTable {
        title: &state.title,
        offers: std::array::from_fn(|row| state.offer(row)),
        xp_seed: None,
        player_level: state.player_level,
        lapis: state.lapis_count,
        creative: state.creative_mode,
    }
    .paint(res, slots, cursor_item, mouse_x_px, mouse_y_px)
}
