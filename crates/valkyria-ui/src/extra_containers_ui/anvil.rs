//! Anvil (`GuiRepair` / `ContainerRepair`)

use super::{
    ANVIL_COST_ERR_COLOR, ANVIL_COST_OK_COLOR, ANVIL_RENAME_MAX_LEN, ANVIL_SLOT_COUNT, ANVIL_SLOT_POSITIONS,
    ANVIL_TOO_EXPENSIVE_LEVEL, UV_ANVIL_CROSS, UV_ANVIL_INPUT_DISABLED, UV_ANVIL_INPUT_ENABLED,
    UV_CONTAINER_176X166, WHITE, anvil_origin, anvil_slot_at, resolve_container_title, vanilla_anvil_shadow_color,
};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_textured_rect};
use crate::components::background::push_screen_backdrop;
use crate::components::items::{draw_cursor_and_slot_tooltip, draw_slots_and_labels};
use crate::components::slots::is_point_in_slot;
use crate::debug_and_widgets::GuiTextField;
use crate::i18n_bridge::{tr, tr_fmt};
use crate::quad::measure_unicode_text;
use crate::screens::{
    CONTAINER_WIDTH, INVENTORY_HEIGHT, ScreenDrawBatches, ScreenTexture, SlotItem, mouse_to_gui, push_screen_text,
};
use crate::vanilla_hud::ScaledResolution;

/// Exact vanilla 1.8.9 `GuiRepair` rename [`GuiTextField`] rectangle relative to `(gui_left, gui_top)`.
///
/// Matches `GuiRepair.java:40`: `(62, 24, 103, 12)`.
pub const ANVIL_RENAME_FIELD_RECT: (i32, i32, i32, i32) = (62, 24, 103, 12);

/// Exact vanilla 1.8.9 `GuiRepair` rename input frame bar rectangle relative to `(gui_left, gui_top)`.
///
/// Matches `GuiRepair.java:135`: `(59, 20, 110, 16)`.
pub const ANVIL_RENAME_BAR_RECT: (i32, i32, i32, i32) = (59, 20, 110, 16);

/// Both APIs expose a cost preview. The live screen additionally checks the output slot.
pub(crate) fn anvil_cost(
    cost: i32,
    player_level: i32,
    creative_mode: bool,
    has_output: bool,
) -> Option<(String, [f32; 4])> {
    if cost <= 0 {
        return None;
    }
    if cost >= ANVIL_TOO_EXPENSIVE_LEVEL && !creative_mode {
        return Some((tr("container.repair.expensive", "Too Expensive!").into_owned(), ANVIL_COST_ERR_COLOR));
    }
    if !has_output {
        return None;
    }
    let affordable = creative_mode || player_level >= cost;
    let color = if affordable { ANVIL_COST_OK_COLOR } else { ANVIL_COST_ERR_COLOR };
    let cost_s = cost.to_string();
    let text = tr_fmt("container.repair.cost", "Enchantment Cost: %1$d", &[&cost_s]);
    Some((text, color))
}

fn name_field_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let (left, top) = anvil_origin(res);
    let (x, y, w, h) = ANVIL_RENAME_FIELD_RECT;
    (left + x, top + y, w, h)
}

/// Interactive UI state for vanilla 1.8.9 `GuiRepair` (Anvil).
#[derive(Clone, Debug, PartialEq)]
pub struct AnvilUiState {
    /// Embedded vanilla [`GuiTextField`] configured at `(62, 24, 103, 12)` (`max_string_length = 30`).
    pub name_field: GuiTextField,
    /// `ContainerRepair.maximumCost` (`0` = no cost shown, `>= 40` in survival = `"Too Expensive!"`).
    pub maximum_cost: i32,
    /// Current player XP level for affordability color (`#80FF20` vs `#FF6060`).
    pub player_level: i32,
    /// Whether player is in Creative Mode (bypasses `>= 40` cap and level check).
    pub creative_mode: bool,
    /// Optional explicit invalid-output override; if `false`, also auto-detected from `(slot0 || slot1) && !slot2`.
    pub has_invalid_output: bool,
    /// Optional explicit valid-output flag when `slots` slice is omitted/short in unit callers.
    pub has_valid_output: bool,
}

impl Default for AnvilUiState {
    fn default() -> Self {
        let mut name_field = GuiTextField::new(
            0,
            ANVIL_RENAME_FIELD_RECT.0,
            ANVIL_RENAME_FIELD_RECT.1,
            ANVIL_RENAME_FIELD_RECT.2,
            ANVIL_RENAME_FIELD_RECT.3,
        );
        name_field.set_max_string_length(ANVIL_RENAME_MAX_LEN);
        name_field.enable_background_drawing = false;
        name_field.enabled_color = WHITE;
        name_field.disabled_color = WHITE;
        // Exact GuiRepair.java:41-42: `nameField.setCanLoseFocus(false); nameField.setFocused(true);`
        name_field.can_lose_focus = false;
        name_field.set_focused(true);
        name_field.enabled = false;
        Self {
            name_field,
            maximum_cost: 0,
            player_level: 0,
            creative_mode: false,
            has_invalid_output: false,
            has_valid_output: false,
        }
    }
}

impl AnvilUiState {
    /// Creates a new default [`AnvilUiState`] matching `GuiRepair.initGui`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Synchronizes `name_field` when slot 0 contents change (exact `GuiRepair.sendSlotContents`, lines 147-154).
    pub fn sync_input_slot(&mut self, slot0: Option<&SlotItem>) {
        match slot0.filter(|s| !s.is_empty()) {
            Some(item) => {
                self.name_field.set_text(&item.display_name);
                self.name_field.enabled = true;
            }
            None => {
                self.name_field.set_text("");
                self.name_field.enabled = false;
            }
        }
    }

    /// Returns whether the red crossed arrow `(176, 0, 28, 21)` should draw at `(99, 45)` (`GuiRepair.java:136`).
    pub fn should_draw_invalid_cross(&self, slots: &[SlotItem]) -> bool {
        if self.has_invalid_output {
            return true;
        }
        let has_in0 = slots.first().is_some_and(|s| !s.is_empty());
        let has_in1 = slots.get(1).is_some_and(|s| !s.is_empty());
        let has_out = self.has_valid_output || slots.get(2).is_some_and(|s| !s.is_empty());
        (has_in0 || has_in1) && !has_out
    }

    /// Returns whether the rename bar should draw enabled (`UV_ANVIL_INPUT_ENABLED`).
    pub fn is_rename_bar_enabled(&self, slots: &[SlotItem]) -> bool {
        self.name_field.enabled || slots.first().is_some_and(|s| !s.is_empty())
    }

    /// Computes exact vanilla 1.8.9 Anvil cost string and color (`GuiRepair.java:61-72`).
    ///
    /// - `maximum_cost <= 0`: `None`
    /// - `maximum_cost >= 40 && !creative_mode`: `Some(("Too Expensive!", #FF6060))`
    /// - Output slot empty: `None`
    /// - Otherwise: `Some(("Enchantment Cost: N", #80FF20 if affordable else #FF6060))`
    pub fn cost_display(&self, slots: &[SlotItem]) -> Option<(String, [f32; 4])> {
        let has_output = self.has_valid_output || slots.get(2).is_some_and(|s| !s.is_empty());
        anvil_cost(self.maximum_cost, self.player_level, self.creative_mode, has_output)
    }

    /// Computes the exact vanilla `MC|ItemName` payload string (`GuiRepair.java:103-112`):
    /// if the item in slot 0 has no custom display name and the field matches its default name,
    /// vanilla sends `""`.
    pub fn rename_packet_text(&self, slot0: Option<&SlotItem>, slot0_has_custom_name: bool) -> String {
        let text = self.name_field.text();
        if let Some(item) = slot0.filter(|s| !s.is_empty())
            && !slot0_has_custom_name
            && text == item.display_name
        {
            return String::new();
        }
        text.to_string()
    }

    /// Handles a mouse click in display pixels, updating `name_field` focus/cursor and returning the [`AnvilAction`].
    pub fn handle_mouse_click(
        &mut self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        button: u8,
    ) -> Option<AnvilAction> {
        self.name_field.set_gui_rect(name_field_rect(res));
        self.name_field.mouse_clicked(res, mouse_x_px, mouse_y_px, button);
        anvil_click_at(res, mouse_x_px, mouse_y_px)
    }
}

/// Interactive click action on a vanilla 1.8.9 `GuiRepair` (Anvil) screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnvilAction {
    /// Clicked one of the 39 container slots (`0..=2` anvil, `3..=38` player inventory).
    ClickSlot(i16),
    /// Clicked the rename [`GuiTextField`] bar at `(59, 20, 110, 16)`.
    FocusRenameField,
    /// Clicked outside the `176×166` container rectangle (drop held item).
    ClickOutside,
}

/// Hit-tests `GuiRepair` slots, rename text bar, and outside region at display pixel `(mouse_x_px, mouse_y_px)`.
pub fn anvil_click_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<AnvilAction> {
    hit_anvil(res, mouse_x_px, mouse_y_px, ANVIL_RENAME_FIELD_RECT)
}

pub(crate) fn hit_anvil(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
    field_rect: (i32, i32, i32, i32),
) -> Option<AnvilAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (gui_left, gui_top) = anvil_origin(res);
    if !point_in_rect(mouse_gui_x, mouse_gui_y, gui_left, gui_top, CONTAINER_WIDTH, INVENTORY_HEIGHT) {
        return Some(AnvilAction::ClickOutside);
    }

    let rel_x = mouse_gui_x - gui_left;
    let rel_y = mouse_gui_y - gui_top;
    // Exact `GuiRepair.java:40, 117`: `GuiTextField` bounds `(62, 24, 103, 12)`.
    let (fx, fy, fw, fh) = field_rect;
    if point_in_rect(rel_x, rel_y, fx, fy, fw, fh) {
        return Some(AnvilAction::FocusRenameField);
    }

    for (idx, &(sx, sy)) in ANVIL_SLOT_POSITIONS.iter().enumerate() {
        if is_point_in_slot(rel_x, rel_y, sx, sy) {
            return Some(AnvilAction::ClickSlot(idx as i16));
        }
    }
    None
}

/// Focuses `state.name_field` when clicking inside the vanilla 1.8.9 Anvil rename text box
/// `(62, 24, 103, 12)` (`GuiRepair.java:40`), and unfocuses it when clicking anywhere outside.
///
/// Also updates the text field's cursor position on an inside click. Returns `true` if the click
/// landed inside the rename text field.
pub fn anvil_click_name_field(
    res: ScaledResolution,
    state: &mut AnvilUiState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> bool {
    let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px) else {
        if state.name_field.can_lose_focus {
            state.name_field.set_focused(false);
        }
        return false;
    };

    let (fx, fy, fw, fh) = name_field_rect(res);
    state.name_field.set_gui_rect((fx, fy, fw, fh));
    let inside = point_in_rect(mouse_gui_x, mouse_gui_y, fx, fy, fw, fh);
    if state.name_field.can_lose_focus {
        state.name_field.set_focused(inside);
    } else if inside {
        state.name_field.set_focused(true);
    }
    if inside {
        state.name_field.mouse_clicked_gui(mouse_gui_x, mouse_gui_y, 0);
    }
    inside
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiRepair` (Anvil) draw batches using `ScreenTexture::Anvil`.
pub fn build_anvil_screen(
    res: ScaledResolution,
    state: &AnvilUiState,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
    time_secs: f64,
) -> ScreenDrawBatches {
    AnvilScreen {
        rename: RenameField::Editable(&state.name_field),
        rename_enabled: state.is_rename_bar_enabled(slots),
        invalid_output: state.should_draw_invalid_cross(slots),
        cost: state.cost_display(slots),
    }
    .paint(res, slots, cursor_item, mouse_x_px, mouse_y_px, time_secs)
}

pub(crate) enum RenameField<'a> {
    Editable(&'a GuiTextField),
    Preview { text: &'a str, focused: bool },
}

/// Both screens share the panel and slot passes. The preview places text below
/// the item layer, while the live editable field and its selection sit above.
pub(crate) struct AnvilScreen<'a> {
    pub(crate) rename: RenameField<'a>,
    pub(crate) rename_enabled: bool,
    pub(crate) invalid_output: bool,
    pub(crate) cost: Option<(String, [f32; 4])>,
}

impl AnvilScreen<'_> {
    pub(crate) fn paint(
        self,
        res: ScaledResolution,
        slots: &[SlotItem],
        cursor_item: Option<&SlotItem>,
        mouse_x_px: f32,
        mouse_y_px: f32,
        time_secs: f64,
    ) -> ScreenDrawBatches {
        let mut out = ScreenDrawBatches::new();
        if !is_valid_resolution(res) {
            return out;
        }

        let gui_scale = res.scale_factor as f32;
        let (gui_left, gui_top) = anvil_origin(res);

        let rename_enabled = self.rename_enabled;

        push_screen_backdrop(&mut out, res);

        // Exact `GuiRepair.java:134-138`: panel (0,0,176,166), rename bar (59,20,110,16), red cross (99,45,28,21)
        {
            let anvil = out.batch_mut(ScreenTexture::Anvil);
            push_scaled_textured_rect(
                anvil,
                gui_left,
                gui_top,
                CONTAINER_WIDTH,
                INVENTORY_HEIGHT,
                UV_CONTAINER_176X166,
                WHITE,
                gui_scale,
            );
            let bar_uv = if rename_enabled { UV_ANVIL_INPUT_ENABLED } else { UV_ANVIL_INPUT_DISABLED };
            push_scaled_textured_rect(
                anvil,
                gui_left + ANVIL_RENAME_BAR_RECT.0,
                gui_top + ANVIL_RENAME_BAR_RECT.1,
                ANVIL_RENAME_BAR_RECT.2,
                ANVIL_RENAME_BAR_RECT.3,
                bar_uv,
                WHITE,
                gui_scale,
            );
            if self.invalid_output {
                push_scaled_textured_rect(anvil, gui_left + 99, gui_top + 45, 28, 21, UV_ANVIL_CROSS, WHITE, gui_scale);
            }
        }

        let hovered_slot = anvil_slot_at(res, mouse_x_px, mouse_y_px)
            .filter(|&id| id >= 0 && (id as usize) < ANVIL_SLOT_COUNT)
            .map(|id| id as usize);

        let rect = name_field_rect(res);
        if let RenameField::Preview { text, focused } = self.rename {
            crate::components::text::draw_text_input_overlay(
                &mut out,
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                text,
                "",
                rename_enabled,
                focused && rename_enabled,
                time_secs,
                gui_scale,
            );
            if let Some((cost_text, cost_color)) = &self.cost {
                draw_cost(&mut out, gui_left, gui_top, gui_scale, cost_text, *cost_color, false);
            }
        }
        // Slots, foreground title ("Repair & Name" at (60, 6)), hover highlight
        let anvil_title = resolve_container_title("", "container.repair", "Repair & Name");
        draw_slots_and_labels(
            &mut out,
            gui_left,
            gui_top,
            &ANVIL_SLOT_POSITIONS,
            slots,
            hovered_slot,
            &[(anvil_title.as_ref(), 60, 6)],
            gui_scale,
        );

        if let RenameField::Editable(field) = self.rename {
            if let Some((cost_text, cost_color)) = &self.cost {
                draw_cost(&mut out, gui_left, gui_top, gui_scale, cost_text, *cost_color, true);
            }
            let mut render_field = field.clone();
            render_field.set_gui_rect(rect);
            render_field.enable_background_drawing = false;
            render_field.enabled = rename_enabled;
            render_field.render_into(&mut out, res, time_secs);
        }
        // Cursor item and slot hover tooltip on top
        draw_cursor_and_slot_tooltip(&mut out, res, slots, hovered_slot, cursor_item, mouse_x_px, mouse_y_px);

        out.prune_empty();
        out
    }
}

fn draw_cost(
    out: &mut ScreenDrawBatches,
    gui_left: i32,
    gui_top: i32,
    gui_scale: f32,
    text: &str,
    color: [f32; 4],
    editable: bool,
) {
    let width = measure_unicode_text(1., text).ceil() as i32;
    let x = gui_left + CONTAINER_WIDTH - 8 - width;
    let y = gui_top + 67;
    if editable {
        let shadow = vanilla_anvil_shadow_color(color);
        for (dx, dy) in [(0, 1), (1, 0), (1, 1)] {
            push_screen_text(
                out,
                (x + dx) as f32 * gui_scale,
                (y + dy) as f32 * gui_scale,
                gui_scale,
                text,
                shadow,
                false,
            );
        }
    } else {
        crate::components::push_scaled_rect(
            out.batch_mut(ScreenTexture::Solid),
            x - 2,
            y,
            width + 4,
            12,
            [0., 0., 0., 0.31],
            gui_scale,
        );
    }
    let text_y = if editable { y } else { y + 2 };
    push_screen_text(out, x as f32 * gui_scale, text_y as f32 * gui_scale, gui_scale, text, color, !editable);
}
