//! Beacon (`GuiBeacon` / `ContainerBeacon`)

use super::{
    BEACON_BUTTON_SIZE, BEACON_EFFECT_HASTE, BEACON_EFFECT_JUMP_BOOST, BEACON_EFFECT_REGENERATION,
    BEACON_EFFECT_RESISTANCE, BEACON_EFFECT_SPEED, BEACON_EFFECT_STRENGTH, BEACON_HEADER_COLOR, BEACON_HEIGHT,
    BEACON_SLOT_COUNT, BEACON_WIDTH, WHITE,
};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_textured_rect};
use crate::components::background::push_screen_backdrop;
use crate::components::items::draw_container_slots_and_overlays;
use crate::components::slots::{centered_origin, fill_player_slots, hit_test_fixed_container, is_point_in_slot};
use crate::i18n_bridge::tr;
use crate::quad::{UiDrawList, measure_unicode_text};
use crate::screens::{ScreenDrawBatches, ScreenTexture, SlotItem, mouse_to_gui, push_screen_text, push_vanilla_tooltip};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};

/// Exact 1.8.9 `ContainerBeacon` 37-slot `(x, y)` coordinates relative to `(gui_left, gui_top)`.
///
/// - `0`: Payment slot `(136, 110)` (`ContainerBeacon.java:13`)
/// - `1..=27`: Main inventory 3×9 `(36 + col*18, 137 + row*18)` (`ContainerBeacon.java:14-21`)
/// - `28..=36`: Hotbar 1×9 `(36 + col*18, 195)` (`ContainerBeacon.java:24`)
pub const BEACON_SLOT_POSITIONS: [(i32, i32); BEACON_SLOT_COUNT] = build_beacon_positions();

const fn build_beacon_positions() -> [(i32, i32); BEACON_SLOT_COUNT] {
    let mut out = [(0, 0); BEACON_SLOT_COUNT];
    out[0] = (136, 110);
    fill_player_slots(&mut out, 1, 36, 137, 195);
    out
}

/// Exact vanilla 1.8.9 `GuiBeacon` confirm button rect relative to `(gui_left, gui_top)` (`GuiBeacon.java:39`).
pub const BEACON_CONFIRM_BUTTON_RECT: (i32, i32, i32, i32) =
    (164, 107, BEACON_BUTTON_SIZE, BEACON_BUTTON_SIZE);
/// Exact vanilla 1.8.9 `GuiBeacon` cancel button rect relative to `(gui_left, gui_top)` (`GuiBeacon.java:40`).
pub const BEACON_CANCEL_BUTTON_RECT: (i32, i32, i32, i32) =
    (190, 107, BEACON_BUTTON_SIZE, BEACON_BUTTON_SIZE);

/// Exact vanilla 1.8.9 `GuiBeacon` primary power buttons `(tier, effect_id, x, y)` (`GuiBeacon.java:54-70`).
const BEACON_PRIMARY_BUTTONS: [(u8, u8, i32, i32); 5] = [
    // Tier 0 (level >= 1): Speed (1), Haste (3) -> x = 76 + idx*24 - 46/2 = 53, 77; y = 22
    (0, BEACON_EFFECT_SPEED, 53, 22),
    (0, BEACON_EFFECT_HASTE, 77, 22),
    // Tier 1 (level >= 2): Resistance (11), Jump Boost (8) -> x = 53, 77; y = 47
    (1, BEACON_EFFECT_RESISTANCE, 53, 47),
    (1, BEACON_EFFECT_JUMP_BOOST, 77, 47),
    // Tier 2 (level >= 3): Strength (5) -> x = 76 - 22/2 = 65; y = 72
    (2, BEACON_EFFECT_STRENGTH, 65, 72),
];

/// Descriptor for a single interactive 22×22 button in `GuiBeacon`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct BeaconButtonSpec {
    x: i32,
    y: i32,
    enabled: bool,
    selected: bool,
    /// Optional vanilla potion effect ID for `PowerButton` (`inventory.png` 18×18 icon at `(bx+2, by+2)`).
    effect_id: Option<u8>,
    glyph: &'static str,
    tooltip: String,
    action: BeaconAction,
}

/// Interactive UI state for vanilla 1.8.9 `GuiBeacon`.
#[derive(Clone, Debug, PartialEq)]
pub struct BeaconUiState {
    /// Pyramid tier level (`0..=4`; `0` = inactive, `1..=3` unlock primary tiers, `4` unlocks secondary).
    pub levels: u8,
    /// Selected primary potion effect ID (`0` = none; e.g. `BEACON_EFFECT_SPEED`).
    pub primary_effect: u8,
    /// Selected secondary potion effect ID (`0` = none; `BEACON_EFFECT_REGENERATION` or `primary_effect` for II).
    pub secondary_effect: u8,
    /// Whether a valid payment ingot/gem is present in slot 0 (also auto-checked from `slots[0]` when building).
    pub has_payment: bool,
    /// Optional custom icons for the 4 vanilla payment hint items (Emerald, Diamond, Gold Ingot, Iron Ingot)
    /// rendered at `(42 + i*22, 109)` (`GuiBeacon.java:160-163`).
    pub payment_hint_icons: [Option<SlotItem>; 4],
}

impl Default for BeaconUiState {
    fn default() -> Self {
        Self {
            levels: 0,
            primary_effect: 0,
            secondary_effect: 0,
            has_payment: false,
            payment_hint_icons: [None, None, None, None],
        }
    }
}

impl BeaconUiState {
    /// Returns whether the Confirm (`Done`) button is enabled (`GuiBeacon.java:102`).
    #[inline]
    pub fn can_confirm(&self, slots: &[SlotItem]) -> bool {
        let paid = self.has_payment
            || slots.first().is_some_and(|s| {
                !s.is_empty() && matches!(s.item_id, 264 | 265 | 266 | 388)
            });
        paid && self.primary_effect > 0
    }

    /// Applies a [`BeaconAction`] to local UI selection state (matching `GuiBeacon.actionPerformed`).
    pub fn apply_action(&mut self, action: BeaconAction) {
        match action {
            BeaconAction::SelectPrimary(effect_id) => {
                if self.primary_effect != effect_id
                    && self.secondary_effect != 0
                    && self.secondary_effect != BEACON_EFFECT_REGENERATION
                {
                    // Vanilla `GuiBeacon`: changing primary invalidates Primary-II secondary.
                    self.secondary_effect = 0;
                }
                self.primary_effect = effect_id;
            }
            BeaconAction::SelectSecondary(effect_id) => {
                self.secondary_effect = effect_id;
            }
            BeaconAction::Confirm { .. }
            | BeaconAction::Cancel
            | BeaconAction::ClickSlot(_)
            | BeaconAction::ClickOutside => {}
        }
    }

    fn collect_buttons(&self, slots: &[SlotItem]) -> Vec<BeaconButtonSpec> {
        let mut out = Vec::with_capacity(9);

        // Primary power buttons (tiers 0..=2)
        for &(tier, effect_id, bx, by) in &BEACON_PRIMARY_BUTTONS {
            let enabled = tier < self.levels;
            let selected = enabled && self.primary_effect == effect_id;
            out.push(BeaconButtonSpec {
                x: bx,
                y: by,
                enabled,
                selected,
                effect_id: Some(effect_id),
                glyph: beacon_effect_short_label(effect_id),
                tooltip: beacon_effect_localized_name(effect_id),
                action: BeaconAction::SelectPrimary(effect_id),
            });
        }

        // Secondary power buttons (tier 3, level >= 4): Regeneration at (144, 47) + Primary II at (168, 47)
        let sec_enabled = self.levels >= 4;
        out.push(BeaconButtonSpec {
            x: 144,
            y: 47,
            enabled: sec_enabled,
            selected: sec_enabled && self.secondary_effect == BEACON_EFFECT_REGENERATION,
            effect_id: Some(BEACON_EFFECT_REGENERATION),
            glyph: beacon_effect_short_label(BEACON_EFFECT_REGENERATION),
            tooltip: beacon_effect_localized_name(BEACON_EFFECT_REGENERATION),
            action: BeaconAction::SelectSecondary(BEACON_EFFECT_REGENERATION),
        });

        if self.primary_effect > 0 {
            let base_name = beacon_effect_localized_name(self.primary_effect);
            let tooltip = if self.primary_effect == BEACON_EFFECT_REGENERATION {
                base_name
            } else {
                format!("{base_name} II")
            };
            out.push(BeaconButtonSpec {
                x: 168,
                y: 47,
                enabled: sec_enabled,
                selected: sec_enabled && self.secondary_effect == self.primary_effect,
                effect_id: Some(self.primary_effect),
                glyph: beacon_effect_short_label(self.primary_effect),
                tooltip,
                action: BeaconAction::SelectSecondary(self.primary_effect),
            });
        }

        // Confirm (164, 107) and Cancel (190, 107)
        out.push(BeaconButtonSpec {
            x: BEACON_CONFIRM_BUTTON_RECT.0,
            y: BEACON_CONFIRM_BUTTON_RECT.1,
            enabled: self.can_confirm(slots),
            selected: false,
            effect_id: None,
            glyph: "OK",
            tooltip: tr("gui.done", "Done").into_owned(),
            action: BeaconAction::Confirm {
                primary_effect: self.primary_effect,
                secondary_effect: self.secondary_effect,
            },
        });
        out.push(BeaconButtonSpec {
            x: BEACON_CANCEL_BUTTON_RECT.0,
            y: BEACON_CANCEL_BUTTON_RECT.1,
            enabled: true,
            selected: false,
            effect_id: None,
            glyph: "X",
            tooltip: tr("gui.cancel", "Cancel").into_owned(),
            action: BeaconAction::Cancel,
        });

        out
    }
}

/// Interactive click action on a vanilla 1.8.9 `GuiBeacon` screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BeaconAction {
    /// Selected a primary beacon effect (vanilla potion ID).
    SelectPrimary(u8),
    /// Selected a secondary beacon effect (vanilla potion ID).
    SelectSecondary(u8),
    /// Clicked the enabled Confirm (`Done`) button; caller sends `MC|Beacon` packet and closes screen.
    Confirm {
        primary_effect: u8,
        secondary_effect: u8,
    },
    /// Clicked the Cancel (`X`) button; closes screen without sending changes.
    Cancel,
    /// Clicked one of the 37 container slots (`0` payment, `1..=36` player inventory).
    ClickSlot(i16),
    /// Clicked outside the `230×219` container rectangle.
    ClickOutside,
}

/// Returns the vanilla 1.8.9 English display name for a beacon potion effect ID.
#[inline]
pub const fn beacon_effect_name(effect_id: u8) -> &'static str {
    match effect_id {
        BEACON_EFFECT_SPEED => "Speed",
        BEACON_EFFECT_HASTE => "Haste",
        BEACON_EFFECT_STRENGTH => "Strength",
        BEACON_EFFECT_JUMP_BOOST => "Jump Boost",
        BEACON_EFFECT_REGENERATION => "Regeneration",
        BEACON_EFFECT_RESISTANCE => "Resistance",
        _ => "Unknown",
    }
}

/// Returns the localized vanilla 1.8.9 display name for a beacon potion effect ID (`GuiBeacon.java:255-258`).
fn beacon_effect_localized_name(effect_id: u8) -> String {
    let fallback = beacon_effect_name(effect_id);
    match effect_id {
        BEACON_EFFECT_SPEED => tr("potion.moveSpeed", fallback).into_owned(),
        BEACON_EFFECT_HASTE => tr("potion.digSpeed", fallback).into_owned(),
        BEACON_EFFECT_STRENGTH => tr("potion.damageBoost", fallback).into_owned(),
        BEACON_EFFECT_JUMP_BOOST => tr("potion.jump", fallback).into_owned(),
        BEACON_EFFECT_REGENERATION => tr("potion.regeneration", fallback).into_owned(),
        BEACON_EFFECT_RESISTANCE => tr("potion.resistance", fallback).into_owned(),
        _ => fallback.to_string(),
    }
}

/// Exact vanilla 1.8.9 `GuiBeacon.PowerButton` 18×18 status icon UV in `inventory.png`
/// (`GuiBeacon.java:245-247`, `Potion.java:24-60`).
#[inline]
pub const fn beacon_effect_icon_uv(effect_id: u8) -> Option<[f32; 4]> {
    let icon_idx: u32 = match effect_id {
        BEACON_EFFECT_SPEED => 0,         // (0, 0) -> (0, 198)
        BEACON_EFFECT_HASTE => 2,         // (2, 0) -> (36, 198)
        BEACON_EFFECT_STRENGTH => 4,      // (4, 0) -> (72, 198)
        BEACON_EFFECT_JUMP_BOOST => 10,   // (2, 1) -> (36, 216)
        BEACON_EFFECT_REGENERATION => 7,  // (7, 0) -> (126, 198)
        BEACON_EFFECT_RESISTANCE => 14,   // (6, 1) -> (108, 216)
        _ => return None,
    };
    Some(sprite_uv(
        (icon_idx % 8) * 18,
        198 + (icon_idx / 8) * 18,
        18,
        18,
    ))
}

#[inline]
const fn beacon_effect_short_label(effect_id: u8) -> &'static str {
    match effect_id {
        BEACON_EFFECT_SPEED => "Sp",
        BEACON_EFFECT_HASTE => "Ha",
        BEACON_EFFECT_STRENGTH => "St",
        BEACON_EFFECT_JUMP_BOOST => "Ju",
        BEACON_EFFECT_REGENERATION => "Rg",
        BEACON_EFFECT_RESISTANCE => "Re",
        _ => "?",
    }
}

/// Returns `(gui_left, gui_top)` for the centered `230×219` `GuiBeacon` panel.
#[inline]
pub const fn beacon_origin(res: ScaledResolution) -> (i32, i32) {
    centered_origin(res, BEACON_WIDTH, BEACON_HEIGHT)
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerBeacon` slot (`0..37`).
#[cfg(test)]
#[inline]
pub(super) const fn beacon_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < BEACON_SLOT_COUNT {
        Some(BEACON_SLOT_POSITIONS[slot])
    } else {
        None
    }
}

/// Hit-tests the 37 slots of `GuiBeacon` (`Some(-999)` outside, `Some(0..=36)` on slot, `None` in padding).
pub fn beacon_slot_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<i16> {
    hit_test_fixed_container(
        res,
        BEACON_WIDTH,
        BEACON_HEIGHT,
        &BEACON_SLOT_POSITIONS,
        mouse_x_px,
        mouse_y_px,
    )
}

/// Hit-tests `GuiBeacon` power/confirm/cancel buttons, slots, and outside region,
/// checking live `slots[0]` payment status in addition to `state.has_payment`.
pub fn beacon_click_at_with_slots(
    res: ScaledResolution,
    state: &BeaconUiState,
    slots: &[SlotItem],
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<BeaconAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (gui_left, gui_top) = beacon_origin(res);
    if !point_in_rect(mouse_gui_x, mouse_gui_y, gui_left, gui_top, BEACON_WIDTH, BEACON_HEIGHT) {
        return Some(BeaconAction::ClickOutside);
    }

    let rel_x = mouse_gui_x - gui_left;
    let rel_y = mouse_gui_y - gui_top;

    for btn in state.collect_buttons(slots) {
        if point_in_rect(rel_x, rel_y, btn.x, btn.y, BEACON_BUTTON_SIZE, BEACON_BUTTON_SIZE) {
            if !btn.enabled || btn.selected {
                return None;
            }
            return Some(btn.action);
        }
    }

    for (idx, &(sx, sy)) in BEACON_SLOT_POSITIONS.iter().enumerate() {
        if is_point_in_slot(rel_x, rel_y, sx, sy) {
            return Some(BeaconAction::ClickSlot(idx as i16));
        }
    }
    None
}

/// Hit-tests `GuiBeacon` power/confirm/cancel buttons, slots, and outside region
/// (backward-compatible wrapper around [`beacon_click_at_with_slots`] using `state.has_payment`).
#[cfg(test)]
pub(super) fn beacon_click_at(
    res: ScaledResolution,
    state: &BeaconUiState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<BeaconAction> {
    beacon_click_at_with_slots(res, state, &[], mouse_x_px, mouse_y_px)
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiBeacon` (`230×219`) draw batches using real vanilla
/// `textures/gui/container/beacon.png` (`ScreenTexture::Beacon`) and `inventory.png` potion icons.
pub fn build_beacon_screen(
    res: ScaledResolution,
    state: &BeaconUiState,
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
    let (gui_left, gui_top) = beacon_origin(res);
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);

    push_screen_backdrop(&mut out, res);

    // 1. Authentic vanilla `textures/gui/container/beacon.png` (`0, 0, 230, 219`)
    push_scaled_textured_rect(
        out.batch_mut(ScreenTexture::Beacon),
        gui_left,
        gui_top,
        BEACON_WIDTH,
        BEACON_HEIGHT,
        sprite_uv(0, 0, BEACON_WIDTH as u32, BEACON_HEIGHT as u32),
        WHITE,
        gui_scale,
    );

    // 2. Payment hint icons at exact `GuiBeacon.java:160-163` coords:
    //    Emerald (42,109), Diamond (64,109), Gold Ingot (86,109), Iron Ingot (108,109)
    for (idx, maybe_item) in state.payment_hint_icons.iter().enumerate() {
        let Some(item) = maybe_item else {
            continue;
        };
        if item.is_empty() {
            continue;
        }
        let hx = gui_left + 42 + (idx as i32) * 22;
        let hy = gui_top + 109;
        if let Some(uv) = item.uv {
            push_scaled_textured_rect(
                out.batch_mut(item.atlas.screen_texture()),
                hx,
                hy,
                16,
                16,
                uv,
                item.color,
                gui_scale,
            );
        }
    }

    // 3. Interactive 22×22 power, confirm & cancel buttons from `beacon.png`
    //    Exact `GuiBeacon.Button.drawButton` (`GuiBeacon.java:220-241`):
    //    frames at `(0/22/44/66, 219, 22, 22)`, Confirm checkmark `(90, 220, 18, 18)`, Cancel X `(112, 220, 18, 18)`.
    let buttons = state.collect_buttons(slots);
    let mut hovered_tooltip: Option<String> = None;
    let mut beacon_buttons = UiDrawList::new();
    let mut power_icons = UiDrawList::new();

    for btn in &buttons {
        let bx = gui_left + btn.x;
        let by = gui_top + btn.y;
        let is_hovered = mouse_gui.is_some_and(|(mx, my)| {
            point_in_rect(mx, my, bx, by, BEACON_BUTTON_SIZE, BEACON_BUTTON_SIZE)
        });
        if is_hovered {
            hovered_tooltip = Some(btn.tooltip.clone());
        }

        // Exact vanilla `GuiBeacon.Button`: 0 = normal, 22 = selected, 44 = disabled, 66 = hovered
        let frame_u: u32 = if !btn.enabled {
            44
        } else if btn.selected {
            22
        } else if is_hovered {
            66
        } else {
            0
        };
        push_scaled_textured_rect(
            &mut beacon_buttons,
            bx,
            by,
            BEACON_BUTTON_SIZE,
            BEACON_BUTTON_SIZE,
            sprite_uv(frame_u, 219, 22, 22),
            WHITE,
            gui_scale,
        );

        // Exact `GuiBeacon.PowerButton.drawButton` (lines 201, 245-248): 18×18 potion sprite from `inventory.png` at `(bx + 2, by + 2)`
        if let Some(icon_uv) = btn.effect_id.and_then(beacon_effect_icon_uv) {
            let tint = if btn.enabled {
                WHITE
            } else {
                [0.65, 0.65, 0.65, 1.0]
            };
            push_scaled_textured_rect(
                &mut power_icons,
                bx + 2,
                by + 2,
                18,
                18,
                icon_uv,
                tint,
                gui_scale,
            );
        } else {
            // Confirm checkmark (`90, 220, 18, 18`) or Cancel red X (`112, 220, 18, 18`) in `beacon.png`
            let icon_u: u32 = match btn.action {
                BeaconAction::Confirm { .. } => 90,
                _ => 112,
            };
            push_scaled_textured_rect(
                &mut beacon_buttons,
                bx + 2,
                by + 2,
                18,
                18,
                sprite_uv(icon_u, 220, 18, 18),
                WHITE,
                gui_scale,
            );
        }
    }

    out.push(ScreenTexture::Beacon, beacon_buttons);
    out.push(ScreenTexture::GuiInventory, power_icons);

    // 4. Exact `GuiBeacon.java:139-140`: "Primary Power" centered at (62, 10), "Secondary Power" at (169, 10)
    {
        let primary_label = tr("tile.beacon.primary", "Primary Power");
        let primary_w = measure_unicode_text(1.0, &primary_label);
        push_screen_text(
            &mut out,
            ((gui_left + 62) as f32 - primary_w * 0.5) * gui_scale,
            ((gui_top + 10) as f32) * gui_scale,
            gui_scale,
            &primary_label,
            BEACON_HEADER_COLOR,
            true,
        );
        let secondary_label = tr("tile.beacon.secondary", "Secondary Power");
        let secondary_w = measure_unicode_text(1.0, &secondary_label);
        push_screen_text(
            &mut out,
            ((gui_left + 169) as f32 - secondary_w * 0.5) * gui_scale,
            ((gui_top + 10) as f32) * gui_scale,
            gui_scale,
            &secondary_label,
            BEACON_HEADER_COLOR,
            true,
        );
    }

    let hovered_slot = beacon_slot_at(res, mouse_x_px, mouse_y_px)
        .filter(|&id| id >= 0 && (id as usize) < BEACON_SLOT_COUNT)
        .map(|id| id as usize);

    draw_container_slots_and_overlays(
        &mut out,
        res,
        gui_left,
        gui_top,
        &BEACON_SLOT_POSITIONS,
        slots,
        hovered_slot,
        &[],
        cursor_item,
        mouse_x_px,
        mouse_y_px,
        true,
    );

    // Exact `GuiBeacon.java:142-147`: button hover tooltips draw in `drawGuiContainerForegroundLayer`
    // regardless of whether the cursor is holding an item!
    if let (Some(tip), Some((mx, my))) = (hovered_tooltip, mouse_gui) {
        push_vanilla_tooltip(&mut out, res, &[tip], mx, my);
    }

    out.prune_empty();
    out
}
