//! GuiSpectator

use super::SPECTATOR_SLOT_COUNT;
use crate::components::{is_valid_resolution, push_scaled_textured_rect};
use crate::components::buttons::clamp_unit_ratio;
use crate::quad::{UiDrawList, measure_unicode_text};
use crate::screens::{ScreenDrawBatches, ScreenTexture, push_screen_text};
use crate::vanilla_hud::{ScaledResolution, UV_HOTBAR, UV_HOTBAR_SELECTOR, sprite_uv};

/// Active category in the vanilla 1.8.9 `GuiSpectator` / `SpectatorMenu` hotbar wheel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SpectatorMenuCategory {
    #[default]
    Root,
    TeleportToPlayer,
    TeleportToTeam,
}

impl SpectatorMenuCategory {
    /// Exact vanilla 1.8.9 prompt line rendered above the 9-slot Spectator hotbar
    /// (`BaseSpectatorGroup.java:25`, `TeleportToPlayer.java:48`, `TeleportToTeam.java:41`).
    #[inline]
    pub const fn prompt(self) -> &'static str {
        match self {
            Self::Root => "Press a key to select a command, and again to use it.",
            Self::TeleportToPlayer => "Select a player to teleport to",
            Self::TeleportToTeam => "Select a team to teleport to",
        }
    }
}

/// A single slot entry in the 9-slot vanilla `GuiSpectator` hotbar wheel.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectatorMenuItem {
    pub name: String,
    pub icon_color: [f32; 4],
    pub enabled: bool,
    pub target_category: Option<SpectatorMenuCategory>,
    pub is_close: bool,
}

impl SpectatorMenuItem {
    /// Creates an enabled spectator menu item with a display label and icon tint color.
    pub fn new(name: impl Into<String>, icon_color: [f32; 4]) -> Self {
        Self {
            name: name.into(),
            icon_color,
            enabled: true,
            target_category: None,
            is_close: false,
        }
    }

    /// Root slot 0: `"Teleport to player"`.
    pub fn teleport_to_player() -> Self {
        Self {
            name: "Teleport to player".to_string(),
            icon_color: [0.32, 0.72, 0.96, 1.0],
            enabled: true,
            target_category: Some(SpectatorMenuCategory::TeleportToPlayer),
            is_close: false,
        }
    }

    /// Root slot 1: `"Teleport to team member"`.
    pub fn teleport_to_team() -> Self {
        Self {
            name: "Teleport to team member".to_string(),
            icon_color: [0.95, 0.76, 0.22, 1.0],
            enabled: true,
            target_category: Some(SpectatorMenuCategory::TeleportToTeam),
            is_close: false,
        }
    }

    /// Slot 8: `"Close menu"` (`SpectatorMenu.java:123`).
    pub fn close_menu() -> Self {
        Self {
            name: "Close menu".to_string(),
            icon_color: [0.85, 0.22, 0.22, 1.0],
            enabled: true,
            target_category: None,
            is_close: true,
        }
    }
}

/// Vanilla 1.8.9 `GuiSpectator` HUD wheel state.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectatorHudState {
    pub open: bool,
    pub category: SpectatorMenuCategory,
    /// Selected slot index (`0..=8`).
    pub selected_slot: u8,
    /// Visibility fade alpha (`0.0..=1.0`).
    pub alpha: f32,
    /// Fixed 9-slot hotbar entries (`None` = empty slot).
    pub slots: [Option<SpectatorMenuItem>; SPECTATOR_SLOT_COUNT],
}

impl Default for SpectatorHudState {
    fn default() -> Self {
        Self::new()
    }
}

impl SpectatorHudState {
    /// Creates a closed spectator HUD pre-populated with the vanilla Root category items.
    pub fn new() -> Self {
        let mut slots: [Option<SpectatorMenuItem>; SPECTATOR_SLOT_COUNT] = Default::default();
        slots[0] = Some(SpectatorMenuItem::teleport_to_player());
        slots[1] = Some(SpectatorMenuItem::teleport_to_team());
        slots[8] = Some(SpectatorMenuItem::close_menu());
        Self {
            open: false,
            category: SpectatorMenuCategory::Root,
            selected_slot: 0,
            alpha: 1.0,
            slots,
        }
    }

    /// Opens the spectator HUD at the root category with full opacity.
    pub fn open_root(&mut self) {
        self.open = true;
        self.category = SpectatorMenuCategory::Root;
        self.alpha = 1.0;
        self.slots = Default::default();
        self.slots[0] = Some(SpectatorMenuItem::teleport_to_player());
        self.slots[1] = Some(SpectatorMenuItem::teleport_to_team());
        self.slots[8] = Some(SpectatorMenuItem::close_menu());
    }

    /// Closes the spectator HUD.
    #[inline]
    pub fn close(&mut self) {
        self.open = false;
    }

    /// Sets `selected_slot` clamped into `0..=8`.
    #[inline]
    pub fn select_slot(&mut self, slot: u8) {
        self.selected_slot = slot.min((SPECTATOR_SLOT_COUNT - 1) as u8);
    }

    /// Cycles `selected_slot` by `delta` (e.g. mouse wheel scroll), wrapping around `0..9`.
    #[inline]
    pub fn scroll_slot(&mut self, delta: i32) {
        let count = SPECTATOR_SLOT_COUNT as i32;
        let cur = (self.selected_slot as i32).rem_euclid(count);
        self.selected_slot = (cur + delta).rem_euclid(count) as u8;
    }

    /// Returns the item in the currently selected slot, if any.
    #[inline]
    pub fn selected_item(&self) -> Option<&SpectatorMenuItem> {
        let idx = (self.selected_slot as usize).min(SPECTATOR_SLOT_COUNT - 1);
        self.slots[idx].as_ref()
    }
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiSpectator` bottom-center 9-slot hotbar wheel batches.
pub fn build_spectator_hud(
    res: ScaledResolution,
    state: &SpectatorHudState,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) || !state.open {
        return out;
    }

    let alpha = clamp_unit_ratio(state.alpha);
    if alpha <= 0.001 {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    // Exact vanilla `GuiSpectator.renderTooltip` vertical slide + hotbar coords
    let bar_x = gui_width / 2 - 91;
    let bar_y = ((gui_height as f32) - 22.0 * alpha).round() as i32;
    let slot_idx = (state.selected_slot as i32).clamp(0, (SPECTATOR_SLOT_COUNT - 1) as i32);
    let tint = [1.0, 1.0, 1.0, alpha];

    // 1. Hotbar background (`182×22`) + active selector (`24×22`) from `widgets.png`
    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    push_scaled_textured_rect(widgets, bar_x, bar_y, 182, 22, UV_HOTBAR, tint, gui_scale);
    push_scaled_textured_rect(
        widgets,
        bar_x - 1 + slot_idx * 20,
        bar_y - 1,
        24,
        22,
        UV_HOTBAR_SELECTOR,
        tint,
        gui_scale,
    );

    // 2. Slot icons from `textures/gui/spectator_widgets.png` + slot numbers ("1".."9") & caption
    //    Exact `GuiSpectator.java:78-117`: only non-empty slots draw an icon, disabled icons tint
    //    RGB by `0.25`, keybind digits render ONLY on non-empty enabled slots when `alpha_u8 > 3`,
    //    and caption renders ONLY when `alpha_u8 > 3`.
    let alpha_u8 = (alpha * 255.0) as i32;
    let mut spec_icons = UiDrawList::new();
    let mut digit_labels: Vec<(f32, f32, String)> = Vec::new();
    for (i, maybe_item) in state.slots.iter().enumerate() {
        let sx = bar_x + 3 + (i as i32) * 20;
        let sy = bar_y + 3;
        if let Some(item) = maybe_item {
            let icon_uv = if item.is_close {
                sprite_uv(128, 0, 16, 16)
            } else {
                match item.target_category {
                    Some(SpectatorMenuCategory::TeleportToPlayer) => sprite_uv(0, 0, 16, 16),
                    Some(SpectatorMenuCategory::TeleportToTeam) => sprite_uv(16, 0, 16, 16),
                    _ => sprite_uv(0, 0, 16, 16),
                }
            };
            let brightness = if item.enabled { 1.0 } else { 0.25 };
            let icon_tint = [brightness, brightness, brightness, alpha];
            push_scaled_textured_rect(&mut spec_icons, sx, sy, 16, 16, icon_uv, icon_tint, gui_scale);
            if alpha_u8 > 3 && item.enabled {
                // Exact `GuiSpectator.java:93`: right-aligned digit at `(sx + 17 - num_w, sy + 9)`
                let num = format!("{}", i + 1);
                let num_w = measure_unicode_text(1.0, &num);
                digit_labels.push(((((sx + 17) as f32) - num_w) * gui_scale, ((sy + 9) as f32) * gui_scale, num));
            }
        }
    }
    out.push(ScreenTexture::SpectatorWidgets, spec_icons);

    for (lx, ly, num) in digit_labels {
        push_screen_text(&mut out, lx, ly, gui_scale, &num, [1.0, 1.0, 1.0, alpha], true);
    }

    // 3. Caption above hotbar (exact `GuiSpectator.java:100-115`: `sh - 35`, only when `alpha_u8 > 3`)
    if alpha_u8 > 3 {
        let caption = state
            .selected_item()
            .map(|item| item.name.as_str())
            .unwrap_or_else(|| state.category.prompt());
        let cap_w = measure_unicode_text(1.0, caption);
        push_screen_text(
            &mut out,
            (((gui_width as f32) - cap_w) * 0.5) * gui_scale,
            ((gui_height - 35) as f32) * gui_scale,
            gui_scale,
            caption,
            [1.0, 1.0, 1.0, alpha],
            true,
        );
    }
    out.prune_empty();
    out
}
