//! Select World (`GuiSelectWorld.java` + `GuiSlot.java`)

use super::{
    BLACK, SELECT_WORLD_FOOTER_HEIGHT, SELECT_WORLD_LIST_TOP, SELECT_WORLD_LIST_WIDTH, SELECT_WORLD_ROW_HEIGHT,
    TRANSPARENT_BLACK, WHITE, WORLD_SUBTEXT_GRAY_COLOR,
};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_gradient_rect, push_scaled_rect};
use crate::components::background::{push_options_bg_tiled_region, push_scrolled_background};
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::components::text::{push_centered_button_label, push_centered_text};
use crate::debug_and_widgets::{
    DOUBLE_CLICK_WINDOW_SECS, SCROLLBAR_THUMB_BASE_COLOR, SCROLLBAR_THUMB_HIGHLIGHT_COLOR, SCROLLBAR_TRACK_COLOR,
    SLOT_SCROLLBAR_MIN_THUMB_HEIGHT, SLOT_SCROLLBAR_WIDTH,
};
use crate::i18n_bridge::tr;
use crate::quad::{UiDrawList, measure_unicode_text, push_unicode_text};
use crate::screens::{BUTTON_HEIGHT, ScreenDrawBatches, ScreenTexture, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;

/// Gamemode displayed on line 3 of a saved world row in `GuiSelectWorld`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WorldGameMode {
    #[default]
    Survival,
    Creative,
    Adventure,
    Spectator,
    Hardcore,
}

impl WorldGameMode {
    /// Exact vanilla 1.8.9 localized gamemode string (`GuiSelectWorld.java:56-59, 245`).
    #[inline]
    pub const fn vanilla_label(self) -> &'static str {
        match self {
            Self::Survival => "Survival Mode",
            Self::Creative => "Creative Mode",
            Self::Adventure => "Adventure Mode",
            Self::Spectator => "Spectator Mode",
            Self::Hardcore => "§4Hardcore Mode!§r",
        }
    }
}

/// Display metadata for a single saved world in `GuiSelectWorld`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedWorldEntry {
    /// User-visible world name (falls back to `"World {index + 1}"` if empty).
    pub world_name: String,
    /// Save directory folder name on disk.
    pub folder_name: String,
    /// Formatted last-played timestamp (e.g. `"12/06/26 5:30 PM"`).
    pub last_played: String,
    /// World gamemode (including Hardcore).
    pub gamemode: WorldGameMode,
    /// Whether commands / cheats are enabled in this world.
    pub cheats_enabled: bool,
    /// Whether this world requires Anvil conversion (`"Must be converted!"`).
    pub requires_conversion: bool,
    /// Optional Minecraft version label (e.g. `"1.8.9"`).
    pub version: Option<String>,
}

impl SavedWorldEntry {
    /// Line 1 display title (`GuiSelectWorld.java:231-234`).
    pub fn display_title(&self, index: usize) -> String {
        if self.world_name.is_empty() {
            format!("{} {}", tr("selectWorld.world", "World"), index + 1)
        } else {
            self.world_name.clone()
        }
    }

    /// Line 2 subtitle: `"{folder_name} ({last_played})"` (`GuiSelectWorld.java:236-238`).
    pub fn subtitle_line(&self) -> String {
        if self.last_played.is_empty() {
            self.folder_name.clone()
        } else {
            format!("{} ({})", self.folder_name, self.last_played)
        }
    }

    /// Line 3 metadata: gamemode, optional cheats, optional version (`GuiSelectWorld.java:239-251`).
    pub fn metadata_line(&self) -> String {
        if self.requires_conversion {
            return tr("selectWorld.conversion", "Must be converted!").into_owned();
        }
        let mut out = match self.gamemode {
            WorldGameMode::Survival => tr("gameMode.survival", "Survival Mode").into_owned(),
            WorldGameMode::Creative => tr("gameMode.creative", "Creative Mode").into_owned(),
            WorldGameMode::Adventure => tr("gameMode.adventure", "Adventure Mode").into_owned(),
            WorldGameMode::Spectator => tr("gameMode.spectator", "Spectator Mode").into_owned(),
            WorldGameMode::Hardcore => format!("§4{}§r", tr("gameMode.hardcore", "Hardcore Mode!")),
        };
        if self.cheats_enabled {
            out.push_str(", ");
            out.push_str(&tr("selectWorld.cheats", "Cheats"));
        }
        if let Some(ver) = self.version.as_deref()
            && !ver.is_empty()
        {
            out.push_str(", ");
            out.push_str(ver);
        }
        out
    }
}

/// Exact vanilla 1.8.9 `GuiSelectWorld` bottom 2-row buttons (`GuiSelectWorld.java:91-97`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SelectWorldButton {
    /// `id = 1` — `"Play Selected World"` (`150×20`, top-left).
    PlaySelected,
    /// `id = 3` — `"Create New World"` (`150×20`, top-right).
    CreateNewWorld,
    /// `id = 6` — `"Rename"` (`72×20`, bottom row col 0).
    Rename,
    /// `id = 2` — `"Delete"` (`72×20`, bottom row col 1).
    Delete,
    /// `id = 7` — `"Re-Create"` (`72×20`, bottom row col 2).
    Recreate,
    /// `id = 0` — `"Cancel"` (`72×20`, bottom row col 3).
    Cancel,
}

const SELECT_WORLD_BUTTONS: [SelectWorldButton; 6] = [
    SelectWorldButton::PlaySelected,
    SelectWorldButton::CreateNewWorld,
    SelectWorldButton::Rename,
    SelectWorldButton::Delete,
    SelectWorldButton::Recreate,
    SelectWorldButton::Cancel,
];

impl SelectWorldButton {
    /// Exact vanilla 1.8.9 `GuiButton.id` (`GuiSelectWorld.java:92-97`).
    #[inline]
    pub const fn button_id(self) -> i32 {
        match self {
            Self::PlaySelected => 1,
            Self::CreateNewWorld => 3,
            Self::Rename => 6,
            Self::Delete => 2,
            Self::Recreate => 7,
            Self::Cancel => 0,
        }
    }

    /// Exact vanilla 1.8.9 English button label (`en_US.lang`).
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PlaySelected => "Play Selected World",
            Self::CreateNewWorld => "Create New World",
            Self::Rename => "Rename",
            Self::Delete => "Delete",
            Self::Recreate => "Re-Create",
            Self::Cancel => "Cancel",
        }
    }

    /// Returns `true` if this button is disabled until a world row is selected.
    #[inline]
    pub const fn requires_selection(self) -> bool {
        matches!(
            self,
            Self::PlaySelected | Self::Rename | Self::Delete | Self::Recreate
        )
    }
}

/// Interactive actions produced by `GuiSelectWorld` hit-testing and mouse clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SelectWorldAction {
    SelectRow(usize),
    PlaySelected(usize),
    CreateNewWorld,
    Rename(usize),
    Delete(usize),
    Recreate(usize),
    Cancel,
    ScrollbarPressed,
}

/// Interactive state for the vanilla 1.8.9 `GuiSelectWorld` screen.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectWorldState {
    pub worlds: Vec<SavedWorldEntry>,
    pub selected_index: Option<usize>,
    pub scroll_amount: f32,
    pub is_dragging_scrollbar: bool,
    drag_grab_offset_y: f32,
    last_clicked_index: Option<usize>,
    last_clicked_time_secs: f64,
}

impl Default for SelectWorldState {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl SelectWorldState {
    /// Creates a new `GuiSelectWorld` state with no world initially selected (`selectedIndex = -1`).
    pub fn new(worlds: Vec<SavedWorldEntry>) -> Self {
        Self {
            worlds,
            selected_index: None,
            scroll_amount: 0.0,
            is_dragging_scrollbar: false,
            drag_grab_offset_y: 0.0,
            last_clicked_index: None,
            last_clicked_time_secs: f64::NEG_INFINITY,
        }
    }

    /// Returns `true` when `selected_index` points to a valid entry in `worlds`.
    #[inline]
    pub fn has_valid_selection(&self) -> bool {
        self.selected_index.is_some_and(|i| i < self.worlds.len())
    }

    /// Returns whether `button` is currently enabled (`GuiSelectWorld.java:98-101, 203-207`).
    #[inline]
    pub fn is_button_enabled(&self, button: SelectWorldButton) -> bool {
        !button.requires_selection() || self.has_valid_selection()
    }

    /// Total scrollable content height in scaled GUI pixels (`worlds.len() * 36`).
    #[inline]
    pub fn content_height(&self) -> i32 {
        (self.worlds.len().min(i32::MAX as usize) as i32).saturating_mul(SELECT_WORLD_ROW_HEIGHT)
    }

    /// Maximum valid vertical scroll offset (`GuiSlot.func_148135_f`).
    #[inline]
    pub fn max_scroll(&self, res: ScaledResolution) -> f32 {
        let (_, top, _, bottom) = select_world_list_bounds(res);
        let visible = (bottom - top - 4).max(0);
        (self.content_height() - visible).max(0) as f32
    }

    /// Clamps `scroll_amount` into `0.0..=max_scroll(res)` safely.
    #[inline]
    pub fn clamp_scroll(&mut self, res: ScaledResolution) {
        let max = self.max_scroll(res);
        if !self.scroll_amount.is_finite() {
            self.scroll_amount = 0.0;
        } else {
            self.scroll_amount = self.scroll_amount.clamp(0.0, max);
        }
    }

    /// Exact vanilla scrollbar X coordinate (`width / 2 + 124`, clamped within screen).
    #[inline]
    pub fn scrollbar_x(res: ScaledResolution) -> i32 {
        let gui_width = res.scaled_width as i32;
        let ideal = gui_width / 2 + 124;
        let max_x = (gui_width - SLOT_SCROLLBAR_WIDTH).max(0);
        ideal.clamp(0, max_x)
    }

    /// Computes `(x, y, width, height)` for the scrollbar thumb in scaled GUI pixels,
    /// or `None` when all rows fit without scrolling (`GuiSlot.java:192-219`).
    pub fn scrollbar_thumb_rect(&self, res: ScaledResolution) -> Option<(i32, i32, i32, i32)> {
        let (_, top, _, bottom) = select_world_list_bounds(res);
        let vp_h = bottom - top;
        let content_h = self.content_height();
        let max_scroll = self.max_scroll(res);
        if max_scroll <= 0.0 || vp_h <= 0 || content_h <= 0 {
            return None;
        }

        let max_thumb_h = (vp_h - 8).max(1);
        let min_thumb_h = SLOT_SCROLLBAR_MIN_THUMB_HEIGHT.min(max_thumb_h);
        let raw_h = ((vp_h as i64) * (vp_h as i64) / (content_h as i64)) as i32;
        let thumb_h = raw_h.clamp(min_thumb_h, max_thumb_h);
        // Exact GuiSlot.java:196 integer scroll thumb Y
        let max_scroll_i32 = (max_scroll as i32).max(1);
        let scroll_i32 = if self.scroll_amount.is_finite() {
            self.scroll_amount.clamp(0.0, max_scroll) as i32
        } else {
            0
        };
        let thumb_y = (top
            + ((scroll_i32 as i64) * ((vp_h - thumb_h).max(0) as i64) / (max_scroll_i32 as i64))
                as i32)
            .clamp(top, bottom - thumb_h);
        Some((
            Self::scrollbar_x(res),
            thumb_y,
            SLOT_SCROLLBAR_WIDTH,
            thumb_h,
        ))
    }

    /// Handles a mouse wheel notch (`wheel_delta > 0.0` scrolls up, `< 0.0` scrolls down),
    /// scrolling by `slotHeight / 2 = 18px` per notch (`GuiSlot.java:300`).
    pub fn handle_mouse_wheel(&mut self, res: ScaledResolution, wheel_delta: f32) {
        if !wheel_delta.is_finite() || wheel_delta == 0.0 {
            return;
        }
        let step = (SELECT_WORLD_ROW_HEIGHT as f32) * 0.5;
        self.scroll_amount -= wheel_delta * step;
        self.clamp_scroll(res);
    }

    /// Hit-tests which world list row lies under physical pixel `(mouse_x_px, mouse_y_px)`.
    pub fn row_at(
        &self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> Option<usize> {
        let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
        self.row_at_gui(res, mouse_gui_x, mouse_gui_y)
    }

    /// Hit-tests which world list row lies under scaled GUI integer `(mx, my)`
    /// (`GuiSlot.getSlotIndexFromScreenCoords`, `GuiSlot.java:91-101`).
    pub fn row_at_gui(&self, res: ScaledResolution, mx: i32, my: i32) -> Option<usize> {
        let (list_left, top, list_w, bottom) = select_world_list_bounds(res);
        if mx < list_left
            || mx >= list_left + list_w
            || mx >= Self::scrollbar_x(res)
            || my < top
            || my >= bottom
        {
            return None;
        }
        let scroll = self.clamped_scroll_i32(res);
        let rel_y = my - top + scroll - 4;
        if rel_y < 0 {
            return None;
        }
        let idx = (rel_y / SELECT_WORLD_ROW_HEIGHT) as usize;
        if idx < self.worlds.len() {
            Some(idx)
        } else {
            None
        }
    }

    /// Pure hit-test of enabled footer buttons and list rows at `(mouse_x_px, mouse_y_px)`.
    pub fn action_at(
        &self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> Option<SelectWorldAction> {
        if let Some(btn) = select_world_button_at(res, mouse_x_px, mouse_y_px) {
            if !self.is_button_enabled(btn) {
                return None;
            }
            return self.button_to_action(btn);
        }
        self.row_at(res, mouse_x_px, mouse_y_px)
            .map(SelectWorldAction::SelectRow)
    }

    /// Handles a left mouse click at physical pixel `(mouse_x_px, mouse_y_px)`.
    ///
    /// - Enabled footer buttons fire their corresponding action.
    /// - Clicking the scrollbar starts dragging or jumps the thumb.
    /// - Single-clicking a world selects it; double-clicking within 250ms returns
    ///   `Some(SelectWorldAction::PlaySelected(idx))`.
    pub fn handle_mouse_click(
        &mut self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        now_secs: f64,
    ) -> Option<SelectWorldAction> {
        let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;

        // 1. Footer buttons first
        for btn in SELECT_WORLD_BUTTONS {
            let (bx, by, bw, bh) = select_world_button_rect(res, btn);
            if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
                if !self.is_button_enabled(btn) {
                    return None;
                }
                return self.button_to_action(btn);
            }
        }

        let (_, top, _, bottom) = select_world_list_bounds(res);
        if mouse_gui_y < top || mouse_gui_y >= bottom {
            return None;
        }

        // 2. Scrollbar track / thumb
        if let Some((sb_x, thumb_y, sb_w, thumb_h)) = self.scrollbar_thumb_rect(res)
            && mouse_gui_x >= sb_x
            && mouse_gui_x < sb_x + sb_w
        {
            self.is_dragging_scrollbar = true;
            if mouse_gui_y >= thumb_y && mouse_gui_y < thumb_y + thumb_h {
                self.drag_grab_offset_y = (mouse_gui_y - thumb_y) as f32;
            } else {
                self.drag_grab_offset_y = (thumb_h as f32) * 0.5;
                self.update_scroll_from_drag_y(res, mouse_gui_y as f32, thumb_h);
            }
            return Some(SelectWorldAction::ScrollbarPressed);
        }

        // 3. List row selection & 250ms double-click
        if let Some(idx) = self.row_at_gui(res, mouse_gui_x, mouse_gui_y) {
            let is_double_click = self.last_clicked_index == Some(idx)
                && now_secs.is_finite()
                && self.last_clicked_time_secs.is_finite()
                && (now_secs - self.last_clicked_time_secs) >= 0.0
                && (now_secs - self.last_clicked_time_secs) < DOUBLE_CLICK_WINDOW_SECS;

            self.selected_index = Some(idx);
            self.last_clicked_index = Some(idx);
            self.last_clicked_time_secs = now_secs;

            if is_double_click {
                return Some(SelectWorldAction::PlaySelected(idx));
            }
            return Some(SelectWorldAction::SelectRow(idx));
        }

        None
    }

    /// Updates vertical scroll while dragging the scrollbar thumb.
    pub fn handle_mouse_drag(&mut self, res: ScaledResolution, mouse_y_px: f32) {
        if !self.is_dragging_scrollbar {
            return;
        }
        let Some((_, my)) = mouse_to_gui(res, 0.0, mouse_y_px) else {
            return;
        };
        if let Some((_, _, _, thumb_h)) = self.scrollbar_thumb_rect(res) {
            self.update_scroll_from_drag_y(res, my as f32, thumb_h);
        }
    }

    /// Releases active scrollbar drag state.
    #[inline]
    pub fn handle_mouse_release(&mut self) {
        self.is_dragging_scrollbar = false;
    }

    fn update_scroll_from_drag_y(&mut self, res: ScaledResolution, my: f32, thumb_h: i32) {
        let (_, top, _, bottom) = select_world_list_bounds(res);
        let travel = (bottom - top - thumb_h).max(1) as f32;
        let thumb_top = my - self.drag_grab_offset_y;
        let frac = ((thumb_top - top as f32) / travel).clamp(0.0, 1.0);
        self.scroll_amount = frac * self.max_scroll(res);
        self.clamp_scroll(res);
    }

    fn clamped_scroll_i32(&self, res: ScaledResolution) -> i32 {
        let max = self.max_scroll(res);
        if self.scroll_amount.is_finite() {
            self.scroll_amount.clamp(0.0, max).round() as i32
        } else {
            0
        }
    }

    fn button_to_action(&self, btn: SelectWorldButton) -> Option<SelectWorldAction> {
        match btn {
            SelectWorldButton::PlaySelected => {
                self.selected_index.map(SelectWorldAction::PlaySelected)
            }
            SelectWorldButton::CreateNewWorld => Some(SelectWorldAction::CreateNewWorld),
            SelectWorldButton::Rename => self.selected_index.map(SelectWorldAction::Rename),
            SelectWorldButton::Delete => self.selected_index.map(SelectWorldAction::Delete),
            SelectWorldButton::Recreate => self.selected_index.map(SelectWorldAction::Recreate),
            SelectWorldButton::Cancel => Some(SelectWorldAction::Cancel),
        }
    }
}

/// Returns `(list_left, top, list_width, bottom)` in scaled GUI pixels for `GuiSelectWorld.List`.
#[inline]
pub fn select_world_list_bounds(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let list_w = SELECT_WORLD_LIST_WIDTH.min((gui_width - 12).max(0));
    let list_left = (gui_width - list_w) / 2;
    let top = SELECT_WORLD_LIST_TOP;
    let bottom = (gui_height - SELECT_WORLD_FOOTER_HEIGHT).max(top);
    (list_left, top, list_w, bottom)
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a `GuiSelectWorld` button.
///
/// Exact `GuiSelectWorld.java:91-97`:
/// - Row 1 (`y = sh - 52`): `PlaySelected` `(sw/2 - 154, 150×20)`, `CreateNewWorld` `(sw/2 + 4, 150×20)`
/// - Row 2 (`y = sh - 28`): `Rename` `(sw/2 - 154, 72×20)`, `Delete` `(sw/2 - 76, 72×20)`,
///   `Recreate` `(sw/2 + 4, 72×20)`, `Cancel` `(sw/2 + 82, 72×20)`
#[inline]
pub const fn select_world_button_rect(
    res: ScaledResolution,
    button: SelectWorldButton,
) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let gui_height = res.scaled_height as i32;
    match button {
        SelectWorldButton::PlaySelected => (gui_center_x - 154, gui_height - 52, 150, BUTTON_HEIGHT),
        SelectWorldButton::CreateNewWorld => (gui_center_x + 4, gui_height - 52, 150, BUTTON_HEIGHT),
        SelectWorldButton::Rename => (gui_center_x - 154, gui_height - 28, 72, BUTTON_HEIGHT),
        SelectWorldButton::Delete => (gui_center_x - 76, gui_height - 28, 72, BUTTON_HEIGHT),
        SelectWorldButton::Recreate => (gui_center_x + 4, gui_height - 28, 72, BUTTON_HEIGHT),
        SelectWorldButton::Cancel => (gui_center_x + 82, gui_height - 28, 72, BUTTON_HEIGHT),
    }
}

/// Hit-tests the 6 `GuiSelectWorld` footer buttons at physical pixel `(mouse_x_px, mouse_y_px)`.
pub fn select_world_button_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<SelectWorldButton> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for button in SELECT_WORLD_BUTTONS {
        let (bx, by, bw, bh) = select_world_button_rect(res, button);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(button);
        }
    }
    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiSelectWorld` draw batches.
pub fn build_select_world_screen(
    res: ScaledResolution,
    state: &SelectWorldState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_select_world_screen_into(&mut out, res, state, mouse_x_px, mouse_y_px);
    out
}

/// Appends 1-to-1 vanilla 1.8.9 `GuiSelectWorld` draw batches into `out`.
pub fn build_select_world_screen_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    state: &SelectWorldState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) {
    if !is_valid_resolution(res) {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let (list_left, top, list_w, bottom) = select_world_list_bounds(res);
    let scroll = state.clamped_scroll_i32(res);
    let hovered_btn = select_world_button_at(res, mouse_x_px, mouse_y_px);

    // 1. Recessed scrolled `options_background.png` list viewport (`32/255` tint)
    if bottom > top {
        let recessed = out.batch_mut(ScreenTexture::OptionsBackground);
        push_scrolled_background(recessed, 0, top, gui_width, bottom - top, gui_scale, true, scroll);
    }

    // 2. Visible world rows inside `[top, bottom)` (selection frame + 3-line text, ASCII + Cyrillic)
    let mut row_solid = UiDrawList::new();
    let mut row_font = UiDrawList::new();
    let mut row_unicode04 = UiDrawList::new();
    let mut row_decor_solid = UiDrawList::new();
    let base_y = top + 4 - scroll;
    let slot_x = list_left + 2;
    let slot_inner_h = SELECT_WORLD_ROW_HEIGHT - 4;

    for (idx, world) in state.worlds.iter().enumerate() {
        let slot_y = base_y + (idx as i32) * SELECT_WORLD_ROW_HEIGHT;
        if slot_y > bottom || slot_y + slot_inner_h < top {
            continue;
        }

        let is_selected = state.selected_index == Some(idx);

        if is_selected {
            push_scaled_rect(&mut row_solid, list_left, slot_y - 2, list_w, slot_inner_h + 4,
                [0.07, 0.09, 0.15, 0.70], gui_scale);
            row_solid.push_border(list_left as f32 * gui_scale, (slot_y - 2) as f32 * gui_scale,
                list_w as f32 * gui_scale, (slot_inner_h + 4) as f32 * gui_scale, gui_scale, [0.75, 0.80, 0.94, 0.7]);
        }

        // Exact `GuiSelectWorld.java:253-255` text offsets and colors, clamped inside the
        // 220px selection box (`list_w - 8`) so long folder names (e.g. `New World---...`)
        // never bleed outside the border or across the scrollbar.
        let max_line_px = (list_w - 8).max(40) as f32;
        let title = fit_world_text_to_width(&world.display_title(idx), max_line_px);
        let subtitle =
            fit_world_subtitle_to_width(&world.folder_name, &world.last_played, max_line_px);
        let meta = fit_world_text_to_width(&world.metadata_line(), max_line_px);

        let text_x = ((slot_x + 2) as f32) * gui_scale;
        push_unicode_text(
            &mut row_font,
            &mut row_unicode04,
            Some(&mut row_decor_solid),
            text_x,
            ((slot_y + 1) as f32) * gui_scale,
            gui_scale,
            &title,
            WHITE,
            true,
        );
        push_unicode_text(
            &mut row_font,
            &mut row_unicode04,
            Some(&mut row_decor_solid),
            text_x,
            ((slot_y + 12) as f32) * gui_scale,
            gui_scale,
            &subtitle,
            WORLD_SUBTEXT_GRAY_COLOR,
            true,
        );
        push_unicode_text(
            &mut row_font,
            &mut row_unicode04,
            Some(&mut row_decor_solid),
            text_x,
            ((slot_y + 22) as f32) * gui_scale,
            gui_scale,
            &meta,
            WORLD_SUBTEXT_GRAY_COLOR,
            true,
        );
    }

    out.push(ScreenTexture::Solid, row_solid);
    out.push(ScreenTexture::FontAscii, row_font);
    out.push(ScreenTexture::FontUnicode04, row_unicode04);
    out.push(ScreenTexture::Solid, row_decor_solid);

    // 3. Top (`0..top`) and bottom (`bottom..sh`) `options_background.png` overlays (`64/255` tint)
    {
        let overlay = out.batch_mut(ScreenTexture::OptionsBackground);
        push_options_bg_tiled_region(overlay, 0, 0, gui_width, top, gui_scale, false);
        if gui_height > bottom {
            push_options_bg_tiled_region(overlay, 0, bottom, gui_width, gui_height - bottom, gui_scale, false);
        }
    }

    // 4. Exact vanilla 4px black edge shadows + scrollbar (`GuiSlot.java:180-219`)
    if bottom > top {
        let solid = out.batch_mut(ScreenTexture::Solid);
        push_scaled_gradient_rect(solid, 0, top, gui_width, 4, BLACK, TRANSPARENT_BLACK, gui_scale);
        push_scaled_gradient_rect(solid, 0, bottom - 4, gui_width, 4, TRANSPARENT_BLACK, BLACK, gui_scale);

        if let Some((sb_x, thumb_y, sb_w, thumb_h)) = state.scrollbar_thumb_rect(res) {
            push_scaled_rect(solid, sb_x, top, sb_w, bottom - top, SCROLLBAR_TRACK_COLOR, gui_scale);
            push_scaled_rect(
                solid,
                sb_x,
                thumb_y,
                sb_w,
                thumb_h,
                SCROLLBAR_THUMB_BASE_COLOR,
                gui_scale,
            );
            push_scaled_rect(
                solid,
                sb_x,
                thumb_y,
                (sb_w - 1).max(1),
                (thumb_h - 1).max(1),
                SCROLLBAR_THUMB_HIGHLIGHT_COLOR,
                gui_scale,
            );
        }
    }

    // 5. Vanilla `widgets.png` footer buttons
    {
        let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
        for button in SELECT_WORLD_BUTTONS {
            let (bx, by, bw, bh) = select_world_button_rect(res, button);
            let enabled = state.is_button_enabled(button);
            let hovered = hovered_btn == Some(button);
            push_vanilla_button_bg(widgets, bx, by, bw, bh, button_uv(enabled, hovered), gui_scale);
        }
    }

    // 6. Screen title (`"Select World"`) + button labels (localized, ASCII + Cyrillic)
    let title = tr("selectWorld.title", "Select World");
    push_centered_text(out, gui_width / 2, 20, &title, WHITE, gui_scale);
    for button in SELECT_WORLD_BUTTONS {
        let (bx, by, bw, bh) = select_world_button_rect(res, button);
        let enabled = state.is_button_enabled(button);
        let hovered = hovered_btn == Some(button);
        let label = match button {
            SelectWorldButton::PlaySelected => tr("selectWorld.select", button.label()),
            SelectWorldButton::CreateNewWorld => tr("selectWorld.create", button.label()),
            SelectWorldButton::Rename => tr("selectWorld.rename", button.label()),
            SelectWorldButton::Delete => tr("selectWorld.delete", button.label()),
            SelectWorldButton::Recreate => tr("selectWorld.recreate", button.label()),
            SelectWorldButton::Cancel => tr("gui.cancel", button.label()),
        };
        push_centered_button_label(
            out,
            bx,
            by,
            bw,
            bh,
            &label,
            button_text_color(enabled, hovered),
            gui_scale,
        );
    }

    out.prune_empty();
}

/// Truncates `text` with `"..."` when its rendered GUI width exceeds `max_px` so long world
/// names/subtitles stay strictly inside the 220px `GuiSelectWorld` selection frame and never
/// collide with the right border or scrollbar.
fn fit_world_text_to_width(text: &str, max_px: f32) -> String {
    if measure_unicode_text(1.0, text) <= max_px {
        return text.to_owned();
    }
    let ellipsis = "...";
    let ell_w = measure_unicode_text(1.0, ellipsis);
    let budget = (max_px - ell_w).max(0.0);
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            if let Some(code) = chars.next() {
                out.push(ch);
                out.push(code);
            }
            continue;
        }
        let mut candidate = out.clone();
        candidate.push(ch);
        if measure_unicode_text(1.0, &candidate) > budget {
            break;
        }
        out.push(ch);
    }
    out.push_str(ellipsis);
    out
}

/// Formats `"{folder_name} ({last_played})"` while keeping the `({last_played})` timestamp
/// intact and truncating only `folder_name` with `"..."` when the full line would exceed `max_px`.
pub(super) fn fit_world_subtitle_to_width(folder_name: &str, last_played: &str, max_px: f32) -> String {
    if last_played.is_empty() {
        return fit_world_text_to_width(folder_name, max_px);
    }
    let full = format!("{folder_name} ({last_played})");
    if measure_unicode_text(1.0, &full) <= max_px {
        return full;
    }
    let suffix = format!(" ({last_played})");
    let suffix_w = measure_unicode_text(1.0, &suffix);
    if suffix_w >= max_px {
        return fit_world_text_to_width(&full, max_px);
    }
    let folder_fitted = fit_world_text_to_width(folder_name, max_px - suffix_w);
    format!("{folder_fitted}{suffix}")
}
