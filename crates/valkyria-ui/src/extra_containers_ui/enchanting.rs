//! Enchanting Table (`GuiEnchantment` / `ContainerEnchantment`)

use super::{
    ANVIL_COST_OK_COLOR, ENCHANTING_OPTION_COUNT, ENCHANTING_SLOT_POSITIONS, ENCHANT_LEVEL_DIM_COLOR,
    ENCHANT_RUNE_DISABLED_COLOR, ENCHANT_RUNE_HOVER_COLOR, ENCHANT_RUNE_NORMAL_COLOR, UV_CONTAINER_176X166,
    UV_ENCHANT_BUTTON_DISABLED, UV_ENCHANT_BUTTON_HOVERED, UV_ENCHANT_BUTTON_NORMAL, WHITE, enchanting_origin,
    generate_enchant_rune_phrase_from_rng, resolve_container_title, wrap_sga_lines,
};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_textured_rect};
use crate::components::background::push_screen_backdrop;
use crate::components::items::draw_container_slots_and_overlays;
use crate::components::slots::is_point_in_slot;
use crate::i18n_bridge::{tr, tr_fmt};
use crate::quad::{UiDrawList, measure_text};
use crate::screens::{
    CONTAINER_WIDTH, INVENTORY_HEIGHT, ScreenDrawBatches, ScreenTexture, SlotItem, mouse_to_gui,
    push_vanilla_tooltip,
};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};

/// One of the 3 enchantment offer buttons in vanilla 1.8.9 `GuiEnchantment`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnchantmentOption {
    /// Required XP level (`0` = empty/unavailable offer).
    pub level_cost: u16,
    /// Lapis Lazuli & XP levels consumed (`1`, `2`, `3`; if `0`, defaults to `row + 1`).
    pub lapis_cost: u8,
    /// Arcane galactic phrase rendered inside the button (auto-generated from `xp_seed` if empty).
    pub rune_text: String,
    /// Optional 1.8.9 enchantment clue shown in hover tooltip (e.g., `"Sharpness IV"`).
    pub clue_name: Option<String>,
}

impl EnchantmentOption {
    /// Returns the effective Lapis Lazuli / consumed level cost for row `row_idx` (`0..3`).
    #[inline]
    pub const fn effective_lapis_cost(&self, row_idx: usize) -> u8 {
        if self.lapis_cost > 0 { self.lapis_cost } else { (row_idx + 1) as u8 }
    }
}

/// Interactive UI state for vanilla 1.8.9 `GuiEnchantment`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnchantingUiState {
    /// Container title (default `"Enchant"`).
    pub title: String,
    /// Three enchantment offer rows (`0` = top, `1` = middle, `2` = bottom).
    pub options: [EnchantmentOption; ENCHANTING_OPTION_COUNT],
    /// Player's current experience level.
    pub player_level: i32,
    /// Number of Lapis Lazuli items currently in slot 1.
    pub lapis_count: u8,
    /// Whether player is in Creative Mode (bypasses lapis and level requirements).
    pub creative_mode: bool,
    /// Seed used to generate authentic 1.8.9 `EnchantmentNameParts` fallback runes.
    pub xp_seed: i32,
}

impl Default for EnchantingUiState {
    fn default() -> Self {
        Self {
            title: "Enchant".to_string(),
            options: [
                EnchantmentOption { lapis_cost: 1, ..EnchantmentOption::default() },
                EnchantmentOption { lapis_cost: 2, ..EnchantmentOption::default() },
                EnchantmentOption { lapis_cost: 3, ..EnchantmentOption::default() },
            ],
            player_level: 0,
            lapis_count: 0,
            creative_mode: false,
            xp_seed: 0,
        }
    }
}

impl EnchantingUiState {
    /// Returns `true` if row `row_idx` (`0..3`) is populated and selectable (`ContainerEnchantment.java:193-197`).
    #[inline]
    pub fn is_option_selectable(&self, row_idx: usize) -> bool {
        self.is_option_selectable_with_lapis(row_idx, self.lapis_count)
    }

    #[inline]

    pub(super) fn is_option_selectable_with_lapis(&self, row_idx: usize, lapis_count: u8) -> bool {
        self.options
            .get(row_idx)
            .is_some_and(|opt| opt.offer(row_idx).selectable(self.player_level, lapis_count, self.creative_mode))
    }
    /// Formats the exact vanilla 1.8.9 hover tooltip lines for enchantment row `row_idx` (`GuiEnchantment.java:194-232`).
    pub fn option_tooltip_lines(&self, row_idx: usize) -> Option<Vec<String>> {
        self.option_tooltip_lines_with_lapis(row_idx, self.lapis_count)
    }

    pub(super) fn option_tooltip_lines_with_lapis(&self, row_idx: usize, lapis_count: u8) -> Option<Vec<String>> {
        self.options.get(row_idx)?.offer(row_idx).tooltip(self.player_level, lapis_count, self.creative_mode)
    }
}

impl EnchantmentOption {
    fn offer(&self, row: usize) -> Offer<'_> {
        Offer {
            level_cost: self.level_cost,
            lapis_cost: self.effective_lapis_cost(row),
            rune_text: &self.rune_text,
            clue_name: self.clue_name.as_deref(),
        }
    }
}

/// A view onto one offer without copying strings from either API.
pub(crate) struct Offer<'a> {
    pub(crate) level_cost: u16,
    pub(crate) lapis_cost: u8,
    pub(crate) rune_text: &'a str,
    pub(crate) clue_name: Option<&'a str>,
}

impl Offer<'_> {
    pub(crate) fn selectable(&self, level: i32, lapis: u8, creative: bool) -> bool {
        self.level_cost != 0 && (creative || (lapis >= self.lapis_cost && level >= self.level_cost as i32))
    }

    fn tooltip(&self, player_level: i32, lapis_count: u8, creative_mode: bool) -> Option<Vec<String>> {
        if self.level_cost == 0 {
            return None;
        }
        // Exact `GuiEnchantment.java:194`: `if (enchantment != null && j1 > 0)` — suppress tooltip without clue.
        let clue = self.clue_name.filter(|s| !s.is_empty())?;
        let mut lines = Vec::with_capacity(4);
        let clue_line = tr_fmt("container.enchant.clue", "%s . . . ?", &[clue]);
        lines.push(format!("§f§o{clue_line}"));

        if !creative_mode {
            lines.push(String::new());
            if player_level < self.level_cost as i32 {
                let cost_s = self.level_cost.to_string();
                let req_line = tr_fmt("container.enchant.level.requirement", "Level Requirement: %d", &[&cost_s]);
                lines.push(format!("§c{req_line}"));
            } else {
                let req = self.lapis_cost;
                let req_s = req.to_string();
                let lapis_text = if req == 1 {
                    tr("container.enchant.lapis.one", "1 Lapis Lazuli").into_owned()
                } else {
                    tr_fmt("container.enchant.lapis.many", "%d Lapis Lazuli", &[&req_s])
                };
                if lapis_count >= req {
                    lines.push(format!("§7{lapis_text}"));
                } else {
                    lines.push(format!("§c{lapis_text}"));
                }

                let level_text = if req == 1 {
                    tr("container.enchant.level.one", "1 Enchantment Level").into_owned()
                } else {
                    tr_fmt("container.enchant.level.many", "%d Enchantment Levels", &[&req_s])
                };
                // Exact `GuiEnchantment.java:228`: once `player_level >= level_cost`, the
                // `"N Enchantment Level(s)"` line is always colored gray (`§7`).
                lines.push(format!("§7{level_text}"));
            }
        }

        Some(lines)
    }
}

/// Interactive click action on a vanilla 1.8.9 `GuiEnchantment` screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EnchantingAction {
    /// Clicked an enabled enchantment option button (`0`, `1`, or `2`; maps to `C11PacketEnchantItem`).
    Enchant(usize),
    /// Clicked one of the 38 container slots (`0` item, `1` lapis, `2..=37` player inventory).
    ClickSlot(i16),
    /// Clicked outside the `176×166` container rectangle.
    ClickOutside,
}

/// Returns `(x, y, w, h)` relative to `(gui_left, gui_top)` for enchantment button `row` (`0..3`).
///
/// Exact `GuiEnchantment.java:66-68`: `(60, 14 + row * 19, 108, 19)`.
#[inline]
pub const fn enchanting_button_rect(row: usize) -> Option<(i32, i32, i32, i32)> {
    if row < ENCHANTING_OPTION_COUNT { Some((60, 14 + (row as i32) * 19, 108, 19)) } else { None }
}

/// Returns the hovered enchantment button row (`0..3`) regardless of whether it is selectable.
pub fn enchanting_button_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<usize> {
    match enchanting_target_at(res, mouse_x_px, mouse_y_px) {
        Some(EnchantingAction::Enchant(row)) => Some(row),
        _ => None,
    }
}

/// Hit-tests `GuiEnchantment` buttons (honoring selectability), slots, and outside area.
pub fn enchanting_click_at(
    res: ScaledResolution,
    state: &EnchantingUiState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<EnchantingAction> {
    let target = enchanting_target_at(res, mouse_x_px, mouse_y_px)?;
    match target {
        EnchantingAction::Enchant(row) if !state.is_option_selectable(row) => None,
        _ => Some(target),
    }
}

/// Hover includes offers that are too expensive. Clicks filter those out separately.
pub(crate) fn enchanting_target_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<EnchantingAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (gui_left, gui_top) = enchanting_origin(res);
    if !point_in_rect(mouse_gui_x, mouse_gui_y, gui_left, gui_top, CONTAINER_WIDTH, INVENTORY_HEIGHT) {
        return Some(EnchantingAction::ClickOutside);
    }

    let rel_x = mouse_gui_x - gui_left;
    let rel_y = mouse_gui_y - gui_top;
    for row in 0..ENCHANTING_OPTION_COUNT {
        if let Some((bx, by, bw, bh)) = enchanting_button_rect(row)
            && point_in_rect(rel_x, rel_y, bx, by, bw, bh)
        {
            return Some(EnchantingAction::Enchant(row));
        }
    }

    for (idx, &(sx, sy)) in ENCHANTING_SLOT_POSITIONS.iter().enumerate() {
        if is_point_in_slot(rel_x, rel_y, sx, sy) {
            return Some(EnchantingAction::ClickSlot(idx as i16));
        }
    }
    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiEnchantment` draw batches using `ScreenTexture::EnchantingTable`.
pub fn build_enchanting_screen(
    res: ScaledResolution,
    state: &EnchantingUiState,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let effective_lapis = state.lapis_count.max(slots.get(1).filter(|s| !s.is_empty()).map_or(0, |s| s.count));
    EnchantingTable {
        title: &state.title,
        offers: std::array::from_fn(|row| state.options[row].offer(row)),
        xp_seed: Some(state.xp_seed),
        player_level: state.player_level,
        lapis: effective_lapis,
        creative: state.creative_mode,
    }
    .paint(res, slots, cursor_item, mouse_x_px, mouse_y_px)
}

pub(crate) struct EnchantingTable<'a> {
    pub(crate) title: &'a str,
    pub(crate) offers: [Offer<'a>; ENCHANTING_OPTION_COUNT],
    /// The original preview API supplies a single fixed rune line instead of a seed.
    pub(crate) xp_seed: Option<i32>,
    pub(crate) player_level: i32,
    pub(crate) lapis: u8,
    pub(crate) creative: bool,
}

impl EnchantingTable<'_> {
    pub(crate) fn paint(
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
        let (gui_left, gui_top) = enchanting_origin(res);

        let hit = enchanting_target_at(res, mouse_x_px, mouse_y_px);
        let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);

        push_screen_backdrop(&mut out, res);

        let active_tooltip = self.paint_offers(&mut out, gui_left, gui_top, gui_scale, hit);
        let title = resolve_container_title(self.title, "container.enchant", "Enchant");
        let inv_label = tr("container.inventory", "Inventory");

        let hovered_slot = match hit {
            Some(EnchantingAction::ClickSlot(id)) => Some(id as usize),
            _ => None,
        };
        draw_container_slots_and_overlays(
            &mut out,
            res,
            gui_left,
            gui_top,
            &ENCHANTING_SLOT_POSITIONS,
            slots,
            hovered_slot,
            &[(title.as_ref(), 12, 5), (inv_label.as_ref(), 8, INVENTORY_HEIGHT - 96 + 2)],
            cursor_item,
            mouse_x_px,
            mouse_y_px,
            true,
        );

        if cursor_item.is_none_or(SlotItem::is_empty)
            && let (Some(lines), Some((mx, my))) = (active_tooltip, mouse_gui)
        {
            push_vanilla_tooltip(&mut out, res, &lines, mx, my);
        }

        out.prune_empty();
        out
    }

    fn paint_offers(
        &self,
        out: &mut ScreenDrawBatches,
        gui_left: i32,
        gui_top: i32,
        gui_scale: f32,
        hit: Option<EnchantingAction>,
    ) -> Option<Vec<String>> {
        // Exact `GuiEnchantment.java:80, 140-181`:
        // 1. `EnchantingTable` batch: base 176×166 panel + 3 option buttons + 3 lapis tier orbs.
        //    (The 3D enchanting book is rendered by `valkyria-render` via `FrameExtras::gui_3d_book`!)
        // 2. `FontSga` batch: textured Standard Galactic Alphabet (`ascii_sga.png`) runic glyphs.
        // 3. `FontAscii` batch: right-aligned shadowed level cost numbers (`#80FF20` / `#407F10`).
        let mut active_tooltip: Option<Vec<String>> = None;
        let mut sga_batch = UiDrawList::new();
        let mut text_batch = UiDrawList::new();

        let ench = out.batch_mut(ScreenTexture::EnchantingTable);
        push_scaled_textured_rect(
            ench,
            gui_left,
            gui_top,
            CONTAINER_WIDTH,
            INVENTORY_HEIGHT,
            UV_CONTAINER_176X166,
            WHITE,
            gui_scale,
        );

        // Exact `GuiEnchantment.java:140`: reseed `EnchantmentNameParts` ONCE per frame with `xpSeed`,
        // then advance sequentially across rows 0, 1, 2.

        let mut rng = self.xp_seed.map(|seed| valkyria_core::JavaLcg::new(seed as i64));
        for row in 0..ENCHANTING_OPTION_COUNT {
            let Some((bx, by, bw, bh)) = enchanting_button_rect(row) else {
                continue;
            };

            let ench = out.batch_mut(ScreenTexture::EnchantingTable);
            let generated = rng.as_mut().map(generate_enchant_rune_phrase_from_rng);
            let opt = &self.offers[row];
            let selectable = opt.selectable(self.player_level, self.lapis, self.creative);
            let is_hovered = hit == Some(EnchantingAction::Enchant(row));

            let button_uv = if !selectable {
                UV_ENCHANT_BUTTON_DISABLED
            } else if is_hovered {
                UV_ENCHANT_BUTTON_HOVERED
            } else {
                UV_ENCHANT_BUTTON_NORMAL
            };

            push_scaled_textured_rect(ench, gui_left + bx, gui_top + by, bw, bh, button_uv, WHITE, gui_scale);

            if opt.level_cost == 0 {
                continue;
            }
            // Lapis / tier cost orb indicator (`GuiEnchantment.java:160, 173`):
            // lit at (16*i, 223, 16, 16), dim at (16*i, 239, 16, 16)
            let orb_tier = (opt.lapis_cost.clamp(1, 3) - 1) as u32;
            let orb_v = if selectable { 223 } else { 239 };
            push_scaled_textured_rect(
                ench,
                gui_left + bx + 1,
                gui_top + by + 1,
                16,
                16,
                sprite_uv(orb_tier * 16, orb_v, 16, 16),
                WHITE,
                gui_scale,
            );

            let rune_color = if !selectable {
                ENCHANT_RUNE_DISABLED_COLOR
            } else if is_hovered {
                ENCHANT_RUNE_HOVER_COLOR
            } else {
                ENCHANT_RUNE_NORMAL_COLOR
            };
            let level_color = if selectable { ANVIL_COST_OK_COLOR } else { ENCHANT_LEVEL_DIM_COLOR };

            let rune_str = if opt.rune_text.is_empty() {
                generated.as_deref().unwrap_or(["the elder", "scrolls klaatu", "berata niktu"][row])
            } else {
                opt.rune_text
            };
            let cost_str = opt.level_cost.to_string();
            let cost_w = measure_text(1.0, &cost_str).ceil() as i32;

            let mut draw_line = |offset: i32, text: &str| {
                sga_batch.push_sga_text(
                    ((gui_left + bx + 20) as f32) * gui_scale,
                    ((gui_top + by + 2 + offset) as f32) * gui_scale,
                    gui_scale,
                    text,
                    rune_color,
                );
            };
            if self.xp_seed.is_some() {
                // Reserve room on the second line for the right-aligned cost.
                let line_width = (86 - cost_w - 2).max(16);
                for (index, line) in wrap_sga_lines(rune_str, 86, line_width).into_iter().take(2).enumerate() {
                    draw_line(index as i32 * 9, &line);
                }
            } else {
                draw_line(0, rune_str);
            }
            // Level cost right-aligned at (gui_left + 80 + 86 - width, gui_top + 16 + 19*row + 7) (`GuiEnchantment.java:179`)
            text_batch.push_text(
                ((gui_left + bx + 20 + 86 - cost_w) as f32) * gui_scale,
                ((gui_top + by + 9) as f32) * gui_scale,
                gui_scale,
                &cost_str,
                level_color,
                true,
            );

            // Clue tooltip (`GuiEnchantment.java:194-233`)
            if is_hovered {
                active_tooltip = opt.tooltip(self.player_level, self.lapis, self.creative);
            }
            // The unwrapped preview text may extend across the next row. Keep its original draw order.
            if self.xp_seed.is_none() {
                out.push(ScreenTexture::FontSga, std::mem::take(&mut sga_batch));
                out.push(ScreenTexture::FontAscii, std::mem::take(&mut text_batch));
            }
        }
        out.push(ScreenTexture::FontSga, sga_batch);
        out.push(ScreenTexture::FontAscii, text_batch);

        active_tooltip
    }
}
