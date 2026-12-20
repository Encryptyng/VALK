//! Villager Trade (`GuiMerchant` / `ContainerMerchant`)

use super::{
    MERCHANT_ARROW_HEIGHT, MERCHANT_ARROW_WIDTH, MERCHANT_SLOT_COUNT, WHITE, is_point_in_region,
    resolve_container_title,
};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_textured_rect};
use crate::components::background::push_screen_backdrop;
use crate::components::items::{draw_container_slots_and_overlays, push_item_icon};
use crate::components::slots::{centered_origin, fill_player_slots, hit_test_fixed_container, is_point_in_slot, item_tooltip_lines};
use crate::i18n_bridge::tr;
use crate::quad::{UiDrawList, measure_unicode_text};
use crate::screens::{
    CONTAINER_WIDTH, INVENTORY_HEIGHT, ScreenDrawBatches, ScreenTexture, SlotItem, mouse_to_gui, push_item_count,
    push_item_durability_bar, push_vanilla_tooltip,
};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};

/// Exact 1.8.9 `ContainerMerchant` 39-slot `(x, y)` coordinates relative to `(gui_left, gui_top)`.
///
/// - `0`: Buy input 1 `(36, 53)` (`ContainerMerchant.java:18`)
/// - `1`: Buy input 2 `(62, 53)` (`ContainerMerchant.java:19`)
/// - `2`: Sell output `(120, 53)` (`ContainerMerchant.java:20`)
/// - `3..=29`: Main inventory 3×9 `(8 + col*18, 84 + row*18)`
/// - `30..=38`: Hotbar 1×9 `(8 + col*18, 142)`
pub const MERCHANT_SLOT_POSITIONS: [(i32, i32); MERCHANT_SLOT_COUNT] = build_merchant_positions();

const fn build_merchant_positions() -> [(i32, i32); MERCHANT_SLOT_COUNT] {
    let mut out = [(0, 0); MERCHANT_SLOT_COUNT];
    out[0] = (36, 53);
    out[1] = (62, 53);
    out[2] = (120, 53);
    fill_player_slots(&mut out, 3, 8, 84, 142);
    out
}

/// Exact `GuiMerchant.java:44`: previous recipe button `(36 - 19, 24 - 1, 12, 19)` = `(17, 23, 12, 19)`.
pub const MERCHANT_PREV_BUTTON_RECT: (i32, i32, i32, i32) =
    (17, 23, MERCHANT_ARROW_WIDTH, MERCHANT_ARROW_HEIGHT);
/// Exact `GuiMerchant.java:43`: next recipe button `(120 + 27, 24 - 1, 12, 19)` = `(147, 23, 12, 19)`.
pub const MERCHANT_NEXT_BUTTON_RECT: (i32, i32, i32, i32) =
    (147, 23, MERCHANT_ARROW_WIDTH, MERCHANT_ARROW_HEIGHT);
/// Exact `GuiMerchant.java:113`: upper recipe preview arrow / locked red X rect `(83, 21, 28, 21)`.
pub const MERCHANT_TOP_ARROW_RECT: (i32, i32, i32, i32) = (83, 21, 28, 21);
/// Exact `GuiMerchant.java:114`: lower active trade arrow / locked red X rect `(83, 51, 28, 21)`.
pub const MERCHANT_BOTTOM_ARROW_RECT: (i32, i32, i32, i32) = (83, 51, 28, 21);

/// Single villager trade offer shown in `GuiMerchant`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MerchantRecipeUi {
    /// Primary cost item (e.g., Emeralds), previewed at `(36, 24)`.
    pub buy_first: SlotItem,
    /// Optional secondary cost item, previewed at `(62, 24)`.
    pub buy_second: Option<SlotItem>,
    /// Output item offered by the villager, previewed at `(120, 24)`.
    pub sell: SlotItem,
    /// Number of times this trade has been used.
    pub uses: u32,
    /// Maximum allowed uses before locking (`0` = unlimited unless `is_disabled` is set).
    pub max_uses: u32,
    /// Explicit locked flag (draws red crossed arrows at `(83, 21)` and `(83, 51)`).
    pub is_disabled: bool,
}

impl MerchantRecipeUi {
    /// Returns `true` when this recipe is locked (`MerchantRecipe.isRecipeDisabled`).
    #[inline]
    pub const fn is_locked(&self) -> bool {
        self.is_disabled || (self.max_uses > 0 && self.uses >= self.max_uses)
    }
}

/// Interactive UI state for vanilla 1.8.9 `GuiMerchant` (Villager Trade).
#[derive(Clone, Debug, PartialEq)]
pub struct MerchantUiState {
    /// Villager profession / display name (default `"Villager"`).
    pub title: String,
    /// Available villager trade recipes.
    pub recipes: Vec<MerchantRecipeUi>,
    /// Index of the currently selected recipe (`0..recipes.len()`).
    pub selected_recipe: usize,
}

impl Default for MerchantUiState {
    fn default() -> Self {
        Self {
            title: "Villager".to_string(),
            recipes: Vec::new(),
            selected_recipe: 0,
        }
    }
}

impl MerchantUiState {
    /// Returns the currently selected recipe, if valid.
    #[inline]
    pub fn current_recipe(&self) -> Option<&MerchantRecipeUi> {
        self.recipes.get(self.selected_recipe)
    }

    /// Returns `true` when the Previous Recipe (`<`) button is enabled (`GuiMerchant.java:62`).
    #[inline]
    pub fn can_select_prev(&self) -> bool {
        !self.recipes.is_empty() && self.selected_recipe > 0
    }

    /// Returns `true` when the Next Recipe (`>`) button is enabled (`GuiMerchant.java:61`).
    #[inline]
    pub fn can_select_next(&self) -> bool {
        !self.recipes.is_empty() && self.selected_recipe + 1 < self.recipes.len()
    }

    /// Applies a [`MerchantAction`] to `selected_recipe` (matching `GuiMerchant.actionPerformed`).
    pub fn apply_action(&mut self, action: MerchantAction) {
        match action {
            MerchantAction::PreviousRecipe => {
                self.selected_recipe = self.selected_recipe.saturating_sub(1);
            }
            MerchantAction::NextRecipe => {
                if !self.recipes.is_empty() {
                    self.selected_recipe = (self.selected_recipe + 1).min(self.recipes.len() - 1);
                }
            }
            MerchantAction::ClickSlot(_) | MerchantAction::ClickOutside => {}
        }
    }
}

/// Interactive click action on a vanilla 1.8.9 `GuiMerchant` (Villager Trade) screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MerchantAction {
    /// Clicked the enabled Previous Recipe (`<`) button at `(17, 23, 12, 19)`.
    PreviousRecipe,
    /// Clicked the enabled Next Recipe (`>`) button at `(147, 23, 12, 19)`.
    NextRecipe,
    /// Clicked one of the 39 container slots (`0..=2` trade slots, `3..=38` player inventory).
    ClickSlot(i16),
    /// Clicked outside the `176×166` container rectangle.
    ClickOutside,
}

/// Returns `(gui_left, gui_top)` for the centered `176×166` `GuiMerchant` panel.
#[inline]
pub const fn merchant_origin(res: ScaledResolution) -> (i32, i32) {
    centered_origin(res, CONTAINER_WIDTH, INVENTORY_HEIGHT)
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerMerchant` slot (`0..39`).
#[cfg(test)]
#[inline]
pub(super) const fn merchant_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < MERCHANT_SLOT_COUNT {
        Some(MERCHANT_SLOT_POSITIONS[slot])
    } else {
        None
    }
}

/// Hit-tests the 39 slots of `GuiMerchant` (`Some(-999)` outside, `Some(0..=38)` on slot, `None` in padding).
pub fn merchant_slot_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<i16> {
    hit_test_fixed_container(
        res,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &MERCHANT_SLOT_POSITIONS,
        mouse_x_px,
        mouse_y_px,
    )
}

/// Hit-tests `GuiMerchant` prev/next recipe arrow buttons, trade/inventory slots, and outside area.
pub fn merchant_click_at(
    res: ScaledResolution,
    state: &MerchantUiState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<MerchantAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (gui_left, gui_top) = merchant_origin(res);
    if !point_in_rect(mouse_gui_x, mouse_gui_y, gui_left, gui_top, CONTAINER_WIDTH, INVENTORY_HEIGHT) {
        return Some(MerchantAction::ClickOutside);
    }

    let rel_x = mouse_gui_x - gui_left;
    let rel_y = mouse_gui_y - gui_top;

    let (px, py, pw, ph) = MERCHANT_PREV_BUTTON_RECT;
    if point_in_rect(rel_x, rel_y, px, py, pw, ph) {
        return state.can_select_prev().then_some(MerchantAction::PreviousRecipe);
    }

    let (nx, ny, nw, nh) = MERCHANT_NEXT_BUTTON_RECT;
    if point_in_rect(rel_x, rel_y, nx, ny, nw, nh) {
        return state.can_select_next().then_some(MerchantAction::NextRecipe);
    }

    for (idx, &(sx, sy)) in MERCHANT_SLOT_POSITIONS.iter().enumerate() {
        if is_point_in_slot(rel_x, rel_y, sx, sy) {
            return Some(MerchantAction::ClickSlot(idx as i16));
        }
    }
    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiMerchant` (Villager Trade, `176×166`) draw batches.
pub fn build_merchant_screen(
    res: ScaledResolution,
    state: &MerchantUiState,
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
    let (gui_left, gui_top) = merchant_origin(res);
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);

    push_screen_backdrop(&mut out, res);

    // 1. Authentic vanilla `textures/gui/container/villager.png` (`0, 0, 176, 166`)
    //    (NO fake procedural gray boxes or 18×18 preview slot borders!)
    push_scaled_textured_rect(
        out.batch_mut(ScreenTexture::Villager),
        gui_left,
        gui_top,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        sprite_uv(0, 0, CONTAINER_WIDTH as u32, INVENTORY_HEIGHT as u32),
        WHITE,
        gui_scale,
    );

    // 2. Prev (17, 23, 12, 19) & Next (147, 23, 12, 19) recipe arrows directly from `villager.png`
    //    Exact `GuiMerchant.MerchantButton.drawButton` (`GuiMerchant.java:202-222`):
    //    u = 176 + state * 12 (0 = normal, 1 = hovered, 2 = disabled); v = 0 (Next) / 19 (Prev).
    let prev_enabled = state.can_select_prev();
    let next_enabled = state.can_select_next();
    let prev_hovered = mouse_gui.is_some_and(|(mouse_gui_x, mouse_gui_y)| {
        point_in_rect(
            mouse_gui_x,
            mouse_gui_y,
            gui_left + MERCHANT_PREV_BUTTON_RECT.0,
            gui_top + MERCHANT_PREV_BUTTON_RECT.1,
            MERCHANT_PREV_BUTTON_RECT.2,
            MERCHANT_PREV_BUTTON_RECT.3,
        )
    });
    let next_hovered = mouse_gui.is_some_and(|(mouse_gui_x, mouse_gui_y)| {
        point_in_rect(
            mouse_gui_x,
            mouse_gui_y,
            gui_left + MERCHANT_NEXT_BUTTON_RECT.0,
            gui_top + MERCHANT_NEXT_BUTTON_RECT.1,
            MERCHANT_NEXT_BUTTON_RECT.2,
            MERCHANT_NEXT_BUTTON_RECT.3,
        )
    });

    {
        let villager = out.batch_mut(ScreenTexture::Villager);
        for (rect, enabled, hovered, is_forward) in [
            (MERCHANT_PREV_BUTTON_RECT, prev_enabled, prev_hovered, false),
            (MERCHANT_NEXT_BUTTON_RECT, next_enabled, next_hovered, true),
        ] {
            let state_idx: u32 = if !enabled {
                2
            } else if hovered {
                1
            } else {
                0
            };
            let u = 176 + state_idx * 12;
            let v = if is_forward { 0 } else { 19 };
            push_scaled_textured_rect(
                villager,
                gui_left + rect.0,
                gui_top + rect.1,
                rect.2,
                rect.3,
                sprite_uv(u, v, 12, 19),
                WHITE,
                gui_scale,
            );
        }
    }

    // 3. Active recipe preview items + locked red X overlays from `villager.png` (`212, 0, 28, 21`)
    let mut recipe_tooltip: Option<Vec<String>> = None;
    if let Some(recipe) = state.current_recipe() {
        if recipe.is_locked() {
            // Exact `GuiMerchant.java:113-114`: 28×21 red crossed arrow from `villager.png` (`212, 0, 28, 21`)
            let uv_villager_cross = sprite_uv(212, 0, 28, 21);
            let cross = out.batch_mut(ScreenTexture::Villager);
            push_scaled_textured_rect(
                cross,
                gui_left + MERCHANT_TOP_ARROW_RECT.0,
                gui_top + MERCHANT_TOP_ARROW_RECT.1,
                MERCHANT_TOP_ARROW_RECT.2,
                MERCHANT_TOP_ARROW_RECT.3,
                uv_villager_cross,
                WHITE,
                gui_scale,
            );
            push_scaled_textured_rect(
                cross,
                gui_left + MERCHANT_BOTTOM_ARROW_RECT.0,
                gui_top + MERCHANT_BOTTOM_ARROW_RECT.1,
                MERCHANT_BOTTOM_ARROW_RECT.2,
                MERCHANT_BOTTOM_ARROW_RECT.3,
                uv_villager_cross,
                WHITE,
                gui_scale,
            );
        }

        // Draw preview items: buy_first (36, 24), buy_second (62, 24), sell (120, 24)
        let mut preview_items = UiDrawList::new();
        let mut preview_blocks = UiDrawList::new();
        let mut preview_iso_blocks = UiDrawList::new();
        let mut preview_durability = UiDrawList::new();
        let mut preview_counts = UiDrawList::new();

        if !recipe.buy_first.is_empty() {
            push_item_icon(
                &recipe.buy_first,
                gui_left + 36,
                gui_top + 24,
                gui_scale,
                &mut preview_items,
                &mut preview_blocks,
                &mut preview_iso_blocks,
            );
            if let Some(frac) = recipe.buy_first.durability_frac {
                push_item_durability_bar(
                    &mut preview_durability,
                    gui_left + 36,
                    gui_top + 24,
                    frac,
                    gui_scale,
                );
            }
            push_item_count(
                &recipe.buy_first,
                gui_left + 36,
                gui_top + 24,
                gui_scale,
                &mut preview_counts,
            );
        }
        if let Some(second) = recipe.buy_second.as_ref().filter(|i| !i.is_empty()) {
            push_item_icon(
                second,
                gui_left + 62,
                gui_top + 24,
                gui_scale,
                &mut preview_items,
                &mut preview_blocks,
                &mut preview_iso_blocks,
            );
            if let Some(frac) = second.durability_frac {
                push_item_durability_bar(
                    &mut preview_durability,
                    gui_left + 62,
                    gui_top + 24,
                    frac,
                    gui_scale,
                );
            }
            push_item_count(second, gui_left + 62, gui_top + 24, gui_scale, &mut preview_counts);
        }
        if !recipe.sell.is_empty() {
            push_item_icon(
                &recipe.sell,
                gui_left + 120,
                gui_top + 24,
                gui_scale,
                &mut preview_items,
                &mut preview_blocks,
                &mut preview_iso_blocks,
            );
            if let Some(frac) = recipe.sell.durability_frac {
                push_item_durability_bar(
                    &mut preview_durability,
                    gui_left + 120,
                    gui_top + 24,
                    frac,
                    gui_scale,
                );
            }
            push_item_count(
                &recipe.sell,
                gui_left + 120,
                gui_top + 24,
                gui_scale,
                &mut preview_counts,
            );
        }

        out.push(ScreenTexture::BlockAtlas, preview_blocks);
        out.push(ScreenTexture::BlockIconAtlas, preview_iso_blocks);
        out.push(ScreenTexture::ItemAtlas, preview_items);
        out.push(ScreenTexture::Solid, preview_durability);
        out.push(ScreenTexture::FontAscii, preview_counts);

        // Hover tooltips for recipe previews and locked red X (`GuiMerchant.java:149-157`, exact `isPointInRegion`)
        if let Some((mouse_gui_x, mouse_gui_y)) = mouse_gui {
            let rel_x = mouse_gui_x - gui_left;
            let rel_y = mouse_gui_y - gui_top;
            if is_point_in_region(rel_x, rel_y, 36, 24, 16, 16) && !recipe.buy_first.is_empty() {
                recipe_tooltip = Some(item_tooltip_lines(&recipe.buy_first));
            } else if is_point_in_region(rel_x, rel_y, 62, 24, 16, 16)
                && let Some(second) = recipe.buy_second.as_ref().filter(|i| !i.is_empty())
            {
                recipe_tooltip = Some(item_tooltip_lines(second));
            } else if is_point_in_region(rel_x, rel_y, 120, 24, 16, 16) && !recipe.sell.is_empty()
            {
                recipe_tooltip = Some(item_tooltip_lines(&recipe.sell));
            } else if recipe.is_locked()
                && (is_point_in_region(
                    rel_x,
                    rel_y,
                    MERCHANT_TOP_ARROW_RECT.0,
                    MERCHANT_TOP_ARROW_RECT.1,
                    MERCHANT_TOP_ARROW_RECT.2,
                    MERCHANT_TOP_ARROW_RECT.3,
                ) || is_point_in_region(
                    rel_x,
                    rel_y,
                    MERCHANT_BOTTOM_ARROW_RECT.0,
                    MERCHANT_BOTTOM_ARROW_RECT.1,
                    MERCHANT_BOTTOM_ARROW_RECT.2,
                    MERCHANT_BOTTOM_ARROW_RECT.3,
                ))
            {
                recipe_tooltip = Some(vec![
                    tr("merchant.deprecated", "Trade something else to unlock!").into_owned(),
                ]);
            }
        }
    }

    let title = resolve_container_title(&state.title, "entity.Villager.name", "Villager");
    let title_x = (CONTAINER_WIDTH - measure_unicode_text(1.0, title.as_ref()).round() as i32) / 2;
    let inv_label = tr("container.inventory", "Inventory");

    let hovered_slot = merchant_slot_at(res, mouse_x_px, mouse_y_px)
        .filter(|&id| id >= 0 && (id as usize) < MERCHANT_SLOT_COUNT)
        .map(|id| id as usize);

    draw_container_slots_and_overlays(
        &mut out,
        res,
        gui_left,
        gui_top,
        &MERCHANT_SLOT_POSITIONS,
        slots,
        hovered_slot,
        &[
            (title.as_ref(), title_x, 6),
            (inv_label.as_ref(), 8, INVENTORY_HEIGHT - 96 + 2),
        ],
        cursor_item,
        mouse_x_px,
        mouse_y_px,
        true,
    );

    if cursor_item.is_none_or(SlotItem::is_empty)
        && let (Some(lines), Some((mouse_gui_x, mouse_gui_y))) = (recipe_tooltip, mouse_gui)
    {
        push_vanilla_tooltip(&mut out, res, &lines, mouse_gui_x, mouse_gui_y);
    }

    out.prune_empty();
    out
}
