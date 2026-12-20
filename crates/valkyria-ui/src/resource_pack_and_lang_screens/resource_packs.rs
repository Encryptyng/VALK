//! Resource Packs Screen (`GuiScreenResourcePacks.java`)

use super::{
    BLACK, INCOMPATIBLE_PACK_BG_COLOR, OPTION_BUTTON_WIDTH, PACK_ICON_HOVER_OVERLAY_COLOR,
    RESOURCE_PACK_HEADER_PADDING, RESOURCE_PACK_ICON_SIZE, RESOURCE_PACK_LIST_BOTTOM_MARGIN, RESOURCE_PACK_LIST_TOP,
    RESOURCE_PACK_LIST_WIDTH, RESOURCE_PACK_SLOT_HEIGHT, RESOURCE_PACK_TEXT_MAX_WIDTH, SUBTEXT_GRAY_COLOR,
    TRANSPARENT_BLACK, VANILLA_189_PACK_FORMAT, WARNING_RED_COLOR, WHITE, YesNoDialogState,
    compute_scrollbar_thumb_rect, push_vanilla_scrollbar, sanitize_scroll, trim_text_with_ellipsis,
};
use crate::components::{
    is_valid_resolution, point_in_rect, push_scaled_gradient_rect, push_scaled_rect, push_scaled_textured_rect,
};
use crate::components::background::{push_options_bg_tiled_region, push_scrolled_background};
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::components::text::{push_centered_button_label, push_centered_text, wrap_text_to_width};
use crate::debug_and_widgets::SLOT_SCROLLBAR_WIDTH;
use crate::i18n_bridge::tr;
use crate::quad::{UiDrawList, measure_unicode_text};
use crate::screens::{BUTTON_HEIGHT, ScreenDrawBatches, ScreenTexture, mouse_to_gui, push_screen_text};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};

/// UI entry for a single resource pack row (`ResourcePackListEntry` / `ResourcePackListEntryDefault`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourcePackEntryUi {
    /// Unique pack identifier (archive filename, directory name, or `"default"`).
    pub id: String,
    /// Display title shown on line 1 (e.g. `"Default"`, `"Faithful 32x"`).
    pub name: String,
    /// Description shown below the title (from `pack.mcmeta`, supports `§` codes).
    pub description: String,
    /// `pack.mcmeta` `pack_format` integer (`1` = compatible with Minecraft 1.8.9).
    pub pack_format: i32,
    /// Whether this entry is the built-in Minecraft `"Default"` pack (pinned at bottom, unremovable).
    pub is_default: bool,
    /// Optional GPU UI icon cache key for this pack's real `pack.png` (`ScreenTexture::DynamicUiIcon`).
    /// When `None`, falls back to vanilla `ScreenTexture::UnknownPack` (`textures/misc/unknown_pack.png`).
    pub icon_key: Option<u64>,
}

impl ResourcePackEntryUi {
    /// Creates a user-installed resource pack entry (`is_default = false`, `icon_key = None`).
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        description: impl Into<String>,
        pack_format: i32,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            pack_format,
            is_default: false,
            icon_key: None,
        }
    }

    /// Creates the pinned built-in Minecraft 1.8.9 `"Default"` resource pack entry
    /// (`ResourcePackListEntryDefault.java`).
    pub fn default_pack() -> Self {
        Self {
            id: "default".to_string(),
            name: "Default".to_string(),
            description: "The default look of Minecraft".to_string(),
            pack_format: VANILLA_189_PACK_FORMAT,
            is_default: true,
            icon_key: None,
        }
    }

    /// Builder helper to attach a decoded `pack.png` dynamic UI icon key.
    #[inline]
    pub const fn with_icon_key(mut self, icon_key: Option<u64>) -> Self {
        self.icon_key = icon_key;
        self
    }

    /// Returns `true` iff `pack_format == 1` (exact vanilla 1.8.9 check, `ResourcePackListEntry.java:31`).
    #[inline]
    pub const fn is_compatible(&self) -> bool {
        self.pack_format == VANILLA_189_PACK_FORMAT
    }

    /// Returns `true` if this pack can be selected, removed, or reordered (`!is_default`).
    ///
    /// Matches `ResourcePackListEntry.func_148310_d()` (`false` for `ResourcePackListEntryDefault`).
    #[inline]
    pub const fn can_move_or_toggle(&self) -> bool {
        !self.is_default
    }

    /// Returns `(title, detail)` incompatibility warning strings when `pack_format != 1`.
    ///
    /// Exact vanilla 1.8.9 `en_US.lang` strings:
    /// - `pack_format < 1`: `("Incompatible", "(Made for an older version of Minecraft)")`
    /// - `pack_format > 1`: `("Incompatible", "(Made for a newer version of Minecraft)")`
    #[inline]
    pub const fn incompatibility_warning(&self) -> Option<(&'static str, &'static str)> {
        if self.pack_format < VANILLA_189_PACK_FORMAT {
            Some(("Incompatible", "(Made for an older version of Minecraft)"))
        } else if self.pack_format > VANILLA_189_PACK_FORMAT {
            Some(("Incompatible", "(Made for a newer version of Minecraft)"))
        } else {
            None
        }
    }

    /// Returns the combined single-string red warning banner for incompatible packs.
    #[inline]
    pub const fn incompatibility_banner(&self) -> Option<&'static str> {
        if self.pack_format < VANILLA_189_PACK_FORMAT {
            Some("Incompatible (Made for an older version of Minecraft)")
        } else if self.pack_format > VANILLA_189_PACK_FORMAT {
            Some("Incompatible (Made for a newer version of Minecraft)")
        } else {
            None
        }
    }

    /// Builds the exact vanilla 1.8.9 `GuiYesNo` confirmation dialog shown when enabling an
    /// incompatible pack (`ResourcePackListEntry.java:139-152`), or `None` if compatible.
    pub fn incompatibility_confirm_dialog(&self) -> Option<YesNoDialogState> {
        if self.is_compatible() {
            None
        } else {
            Some(YesNoDialogState::incompatible_resource_pack(self.pack_format))
        }
    }
}

/// Interactive actions returned by [`resource_packs_click_at`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResourcePacksAction {
    /// Clicked `"Open resource pack folder"` (`id = 2`).
    OpenFolder,
    /// Clicked `"Done"` (`id = 1`), carrying the active non-default pack IDs in top-to-bottom
    /// priority order (highest priority first).
    Done(Vec<String>),
    /// Selected, removed, or reordered a resource pack in the two lists.
    Changed,
}

/// Bottom footer buttons on `GuiScreenResourcePacks`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResourcePacksButton {
    /// `id = 2` — `"Open resource pack folder"` `(sw/2 - 154, sh - 48, 150, 20)`.
    OpenFolder,
    /// `id = 1` — `"Done"` `(sw/2 + 4, sh - 48, 150, 20)`.
    Done,
}

const RESOURCE_PACKS_BUTTONS: [ResourcePacksButton; 2] = [
    ResourcePacksButton::OpenFolder,
    ResourcePacksButton::Done,
];

impl ResourcePacksButton {
    /// Exact vanilla 1.8.9 `GuiButton.id` (`GuiScreenResourcePacks.java:35-36`).
    #[inline]
    pub const fn button_id(self) -> i32 {
        match self {
            Self::OpenFolder => 2,
            Self::Done => 1,
        }
    }

    /// Exact vanilla 1.8.9 English button label (`en_US.lang`).
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::OpenFolder => "Open resource pack folder",
            Self::Done => "Done",
        }
    }
}

/// Which of the two side-by-side lists on `GuiScreenResourcePacks`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResourcePackColumn {
    Available,
    Selected,
}

/// Interactive state for the vanilla 1.8.9 `GuiScreenResourcePacks` screen.
#[derive(Clone, Debug, PartialEq)]
pub struct ResourcePacksScreenState {
    /// Left column (`"Available Resource Packs"`).
    pub available: Vec<ResourcePackEntryUi>,
    /// Right column (`"Selected Resource Packs"`), highest priority at index `0` and the
    /// built-in `"Default"` pack pinned at the bottom.
    pub selected: Vec<ResourcePackEntryUi>,
    /// Vertical scroll offset for the Available list.
    pub available_scroll: f32,
    /// Vertical scroll offset for the Selected list.
    pub selected_scroll: f32,
    /// Set to `true` once any pack has been selected, removed, or reordered (`GuiScreenResourcePacks.changed`).
    pub changed: bool,
    /// Active scrollbar drag state for the Available list.
    pub dragging_available_scrollbar: bool,
    /// Active scrollbar drag state for the Selected list.
    pub dragging_selected_scrollbar: bool,
    drag_grab_offset_y: f32,
}

impl Default for ResourcePacksScreenState {
    fn default() -> Self {
        Self::new(Vec::new(), Vec::new())
    }
}

impl ResourcePacksScreenState {
    /// Creates a new `GuiScreenResourcePacks` state, guaranteeing that the built-in `"Default"`
    /// pack is pinned at the bottom of `selected` and absent from `available`.
    pub fn new(
        available: Vec<ResourcePackEntryUi>,
        selected: Vec<ResourcePackEntryUi>,
    ) -> Self {
        let mut state = Self {
            available,
            selected,
            available_scroll: 0.0,
            selected_scroll: 0.0,
            changed: false,
            dragging_available_scrollbar: false,
            dragging_selected_scrollbar: false,
            drag_grab_offset_y: 0.0,
        };
        state.ensure_default_pinned();
        state
    }

    /// Ensures exactly one `is_default` pack exists and is pinned at the very bottom of `selected`.
    pub fn ensure_default_pinned(&mut self) {
        self.available.retain(|p| !p.is_default);
        let mut default_entry: Option<ResourcePackEntryUi> = None;
        let mut non_default = Vec::with_capacity(self.selected.len());
        for entry in self.selected.drain(..) {
            if entry.is_default {
                if default_entry.is_none() {
                    default_entry = Some(entry);
                }
            } else {
                non_default.push(entry);
            }
        }
        non_default.push(default_entry.unwrap_or_else(ResourcePackEntryUi::default_pack));
        self.selected = non_default;
    }

    /// Returns active non-default selected pack IDs in top-to-bottom priority order
    /// (highest priority first, excluding the built-in Default pack).
    pub fn selected_pack_ids(&self) -> Vec<String> {
        self.selected
            .iter()
            .filter(|p| !p.is_default)
            .map(|p| p.id.clone())
            .collect()
    }

    /// Returns active non-default selected pack IDs in vanilla `options.txt` load order
    /// (lowest priority first, matching `Collections.reverse` in `GuiScreenResourcePacks.java:137`).
    pub fn selected_pack_ids_load_order(&self) -> Vec<String> {
        let mut ids = self.selected_pack_ids();
        ids.reverse();
        ids
    }

    /// Returns `true` if `selected[idx]` can be moved upward (`ResourcePackListEntry.func_148314_g`).
    #[inline]
    pub fn can_move_up(&self, idx: usize) -> bool {
        idx > 0
            && idx < self.selected.len()
            && self.selected[idx].can_move_or_toggle()
            && self.selected[idx - 1].can_move_or_toggle()
    }

    /// Returns `true` if `selected[idx]` can be moved downward (`ResourcePackListEntry.func_148307_h`).
    ///
    /// Always returns `false` if moving down would cross the pinned `"Default"` pack.
    #[inline]
    pub fn can_move_down(&self, idx: usize) -> bool {
        idx + 1 < self.selected.len()
            && self.selected[idx].can_move_or_toggle()
            && self.selected[idx + 1].can_move_or_toggle()
    }

    /// Moves `available[idx]` to index `0` (top) of `selected` (`ResourcePackListEntry.java:154-155`).
    pub fn select_available(&mut self, idx: usize) -> bool {
        if idx >= self.available.len() || !self.available[idx].can_move_or_toggle() {
            return false;
        }
        let pack = self.available.remove(idx);
        self.selected.insert(0, pack);
        self.changed = true;
        true
    }

    /// Removes `selected[idx]` (if not Default) and inserts it at index `0` of `available`
    /// (`ResourcePackListEntry.java:161-165`).
    pub fn deselect_selected(&mut self, idx: usize) -> bool {
        if idx >= self.selected.len() || !self.selected[idx].can_move_or_toggle() {
            return false;
        }
        let pack = self.selected.remove(idx);
        self.available.insert(0, pack);
        self.changed = true;
        true
    }

    /// Moves `selected[idx]` up by one slot (`idx -> idx - 1`) if allowed.
    pub fn move_selected_up(&mut self, idx: usize) -> bool {
        if !self.can_move_up(idx) {
            return false;
        }
        self.selected.swap(idx, idx - 1);
        self.changed = true;
        true
    }

    /// Moves `selected[idx]` down by one slot (`idx -> idx + 1`) if allowed (never below Default).
    pub fn move_selected_down(&mut self, idx: usize) -> bool {
        if !self.can_move_down(idx) {
            return false;
        }
        self.selected.swap(idx, idx + 1);
        self.changed = true;
        true
    }

    /// Total scrollable content height in scaled GUI pixels for `column` (`GuiSlot.getContentHeight`).
    #[inline]
    pub fn content_height(&self, column: ResourcePackColumn) -> i32 {
        let len = match column {
            ResourcePackColumn::Available => self.available.len(),
            ResourcePackColumn::Selected => self.selected.len(),
        };
        (len.min(i32::MAX as usize) as i32)
            .saturating_mul(RESOURCE_PACK_SLOT_HEIGHT)
            .saturating_add(RESOURCE_PACK_HEADER_PADDING)
    }

    /// Maximum valid vertical scroll offset for `column` (`GuiSlot.func_148135_f`).
    #[inline]
    pub fn max_scroll(&self, res: ScaledResolution, column: ResourcePackColumn) -> f32 {
        let (_, top, _, bottom) = resource_pack_list_bounds(res, column);
        let visible = (bottom - top - 4).max(0);
        (self.content_height(column) - visible).max(0) as f32
    }

    /// Clamps both list scroll offsets into `0.0..=max_scroll`.
    pub fn clamp_scrolls(&mut self, res: ScaledResolution) {
        let max_avail = self.max_scroll(res, ResourcePackColumn::Available);
        self.available_scroll = sanitize_scroll(self.available_scroll, max_avail);
        let max_sel = self.max_scroll(res, ResourcePackColumn::Selected);
        self.selected_scroll = sanitize_scroll(self.selected_scroll, max_sel);
    }

    #[inline]
    fn clamped_scroll_i32(&self, res: ScaledResolution, column: ResourcePackColumn) -> i32 {
        let max = self.max_scroll(res, column);
        let raw = match column {
            ResourcePackColumn::Available => self.available_scroll,
            ResourcePackColumn::Selected => self.selected_scroll,
        };
        sanitize_scroll(raw, max).round() as i32
    }

    /// Returns `(x, y, w, h)` for the scrollbar thumb of `column`, or `None` when not scrollable.
    pub fn scrollbar_thumb_rect(
        &self,
        res: ScaledResolution,
        column: ResourcePackColumn,
    ) -> Option<(i32, i32, i32, i32)> {
        let (left, top, width, bottom) = resource_pack_list_bounds(res, column);
        let sb_x = left + width - SLOT_SCROLLBAR_WIDTH;
        let max_scroll = self.max_scroll(res, column);
        let raw = match column {
            ResourcePackColumn::Available => self.available_scroll,
            ResourcePackColumn::Selected => self.selected_scroll,
        };
        compute_scrollbar_thumb_rect(
            sb_x,
            top,
            bottom,
            self.content_height(column),
            sanitize_scroll(raw, max_scroll),
            max_scroll,
        )
    }

    /// Scrolls whichever list lies under physical pixel `(mouse_x_px, mouse_y_px)` by
    /// `slot_height / 2 = 18px` per mouse wheel notch (`GuiSlot.java:300`).
    pub fn handle_mouse_wheel(
        &mut self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        wheel_delta: f32,
    ) {
        if !wheel_delta.is_finite() || wheel_delta == 0.0 {
            return;
        }
        let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px) else {
            return;
        };
        let step = (RESOURCE_PACK_SLOT_HEIGHT as f32) * 0.5;
        for col in [ResourcePackColumn::Available, ResourcePackColumn::Selected] {
            let (left, top, width, bottom) = resource_pack_list_bounds(res, col);
            if mouse_gui_x >= left && mouse_gui_x < left + width && mouse_gui_y >= top && mouse_gui_y < bottom {
                let max = self.max_scroll(res, col);
                let scroll = match col {
                    ResourcePackColumn::Available => &mut self.available_scroll,
                    ResourcePackColumn::Selected => &mut self.selected_scroll,
                };
                *scroll = sanitize_scroll(*scroll - wheel_delta * step, max);
                return;
            }
        }
    }

    /// Updates scrollbar position while dragging either list's scrollbar thumb.
    pub fn handle_mouse_drag(&mut self, res: ScaledResolution, mouse_y_px: f32) {
        let col = if self.dragging_available_scrollbar {
            ResourcePackColumn::Available
        } else if self.dragging_selected_scrollbar {
            ResourcePackColumn::Selected
        } else {
            return;
        };
        let Some((_, my)) = mouse_to_gui(res, 0.0, mouse_y_px) else {
            return;
        };
        if let Some((_, _, _, thumb_h)) = self.scrollbar_thumb_rect(res, col) {
            self.update_scroll_from_drag_y(res, col, my as f32, thumb_h);
        }
    }

    /// Releases any active scrollbar drag.
    #[inline]
    pub fn handle_mouse_release(&mut self) {
        self.dragging_available_scrollbar = false;
        self.dragging_selected_scrollbar = false;
    }

    fn update_scroll_from_drag_y(
        &mut self,
        res: ScaledResolution,
        column: ResourcePackColumn,
        my: f32,
        thumb_h: i32,
    ) {
        let (_, top, _, bottom) = resource_pack_list_bounds(res, column);
        let travel = (bottom - top - thumb_h).max(1) as f32;
        let thumb_top = my - self.drag_grab_offset_y;
        let frac = ((thumb_top - top as f32) / travel).clamp(0.0, 1.0);
        let max = self.max_scroll(res, column);
        let next = sanitize_scroll(frac * max, max);
        match column {
            ResourcePackColumn::Available => self.available_scroll = next,
            ResourcePackColumn::Selected => self.selected_scroll = next,
        }
    }

    /// Hit-tests which slot index and local `(rel_x, rel_y)` inside the entry lies under
    /// scaled GUI `(mx, my)` for `column`.
    fn hit_slot_gui(
        &self,
        res: ScaledResolution,
        column: ResourcePackColumn,
        mx: i32,
        my: i32,
    ) -> Option<(usize, i32, i32)> {
        let (left, top, width, bottom) = resource_pack_list_bounds(res, column);
        let sb_x = left + width - SLOT_SCROLLBAR_WIDTH;
        if mx < left || mx >= sb_x || my < top || my >= bottom {
            return None;
        }
        let scroll = self.clamped_scroll_i32(res, column);
        let rel_total_y = my - top - RESOURCE_PACK_HEADER_PADDING + scroll - 4;
        if rel_total_y < 0 {
            return None;
        }
        let idx = (rel_total_y / RESOURCE_PACK_SLOT_HEIGHT) as usize;
        let len = match column {
            ResourcePackColumn::Available => self.available.len(),
            ResourcePackColumn::Selected => self.selected.len(),
        };
        if idx >= len {
            return None;
        }
        let entry_x = left + 2;
        let entry_y =
            top + 4 - scroll + RESOURCE_PACK_HEADER_PADDING + (idx as i32) * RESOURCE_PACK_SLOT_HEIGHT;
        Some((idx, mx - entry_x, my - entry_y))
    }
}

/// Returns `(left, top, width, bottom)` in scaled GUI pixels for the Available (left) or
/// Selected (right) list on `GuiScreenResourcePacks` (`GuiScreenResourcePacks.java:56-61`).
///
/// Exact vanilla 1.8.9 coordinates:
/// - Available: `left = sw / 2 - 204`, `width = 200`, `top = 32`, `bottom = sh - 51`
/// - Selected: `left = sw / 2 + 4`, `width = 200`, `top = 32`, `bottom = sh - 51`
#[inline]
pub const fn resource_pack_list_bounds(
    res: ScaledResolution,
    column: ResourcePackColumn,
) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let gui_height = res.scaled_height as i32;
    let top = RESOURCE_PACK_LIST_TOP;
    let raw_bottom = gui_height - RESOURCE_PACK_LIST_BOTTOM_MARGIN;
    let bottom = if raw_bottom > top { raw_bottom } else { top };
    let left = match column {
        ResourcePackColumn::Available => gui_center_x - 4 - RESOURCE_PACK_LIST_WIDTH,
        ResourcePackColumn::Selected => gui_center_x + 4,
    };
    (left, top, RESOURCE_PACK_LIST_WIDTH, bottom)
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a `GuiScreenResourcePacks` footer button.
///
/// Exact `GuiScreenResourcePacks.java:35-36`:
/// - `OpenFolder` (`id = 2`): `(sw / 2 - 154, sh - 48, 150, 20)`
/// - `Done` (`id = 1`): `(sw / 2 + 4, sh - 48, 150, 20)`
#[inline]
pub const fn resource_packs_button_rect(
    res: ScaledResolution,
    button: ResourcePacksButton,
) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let gui_height = res.scaled_height as i32;
    match button {
        ResourcePacksButton::OpenFolder => (gui_center_x - 154, gui_height - 48, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT),
        ResourcePacksButton::Done => (gui_center_x + 4, gui_height - 48, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT),
    }
}

/// Hit-tests the two bottom buttons on `GuiScreenResourcePacks`.
pub fn resource_packs_button_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<ResourcePacksButton> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for button in RESOURCE_PACKS_BUTTONS {
        let (bx, by, bw, bh) = resource_packs_button_rect(res, button);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(button);
        }
    }
    None
}

/// Handles a left mouse click on `GuiScreenResourcePacks` at physical pixel `(mouse_x_px, mouse_y_px)`.
///
/// Behavior matches vanilla 1.8.9 `GuiScreenResourcePacks` + `ResourcePackListEntry`:
/// - Clicking `"Open resource pack folder"` returns `Some(ResourcePacksAction::OpenFolder)`.
/// - Clicking `"Done"` returns `Some(ResourcePacksAction::Done(selected_pack_ids))`.
/// - Clicking an entry in the left (`Available`) list moves it to the top (`index 0`) of
///   `Selected` and returns `Some(ResourcePacksAction::Changed)`.
/// - Clicking the left arrow (`rel_x < 16`) on a non-default entry in `Selected` removes it back
///   to `Available` and returns `Some(ResourcePacksAction::Changed)`.
/// - Clicking the up (`rel_x in 16..=32, rel_y < 16`) or down (`rel_x in 16..=32, rel_y >= 16`)
///   arrow on a non-default entry in `Selected` reorders it (never moving past the pinned
///   `"Default"` pack) and returns `Some(ResourcePacksAction::Changed)`.
pub fn resource_packs_click_at(
    res: ScaledResolution,
    state: &mut ResourcePacksScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<ResourcePacksAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;

    // 1. Bottom buttons first
    for button in RESOURCE_PACKS_BUTTONS {
        let (bx, by, bw, bh) = resource_packs_button_rect(res, button);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return match button {
                ResourcePacksButton::OpenFolder => Some(ResourcePacksAction::OpenFolder),
                ResourcePacksButton::Done => Some(ResourcePacksAction::Done(state.selected_pack_ids())),
            };
        }
    }

    // 2. Scrollbar hit-testing on both lists
    for col in [ResourcePackColumn::Available, ResourcePackColumn::Selected] {
        let (_, top, _, bottom) = resource_pack_list_bounds(res, col);
        if mouse_gui_y >= top
            && mouse_gui_y < bottom
            && let Some((sb_x, thumb_y, sb_w, thumb_h)) = state.scrollbar_thumb_rect(res, col)
            && mouse_gui_x >= sb_x
            && mouse_gui_x < sb_x + sb_w
        {
            match col {
                ResourcePackColumn::Available => {
                    state.dragging_available_scrollbar = true;
                    state.dragging_selected_scrollbar = false;
                }
                ResourcePackColumn::Selected => {
                    state.dragging_selected_scrollbar = true;
                    state.dragging_available_scrollbar = false;
                }
            }
            if mouse_gui_y >= thumb_y && mouse_gui_y < thumb_y + thumb_h {
                state.drag_grab_offset_y = (mouse_gui_y - thumb_y) as f32;
            } else {
                state.drag_grab_offset_y = (thumb_h as f32) * 0.5;
                state.update_scroll_from_drag_y(res, col, mouse_gui_y as f32, thumb_h);
            }
            return None;
        }
    }

    // 3. Left list (Available): clicking the 32×32 icon moves the pack to the top of Selected
    //    (`ResourcePackListEntry.java:135`: `if (p_148278_6_ <= 32)`).
    if let Some((idx, rel_x, rel_y)) = state.hit_slot_gui(res, ResourcePackColumn::Available, mouse_gui_x, mouse_gui_y)
        && (0..=RESOURCE_PACK_ICON_SIZE).contains(&rel_x)
        && (0..=RESOURCE_PACK_ICON_SIZE).contains(&rel_y)
        && state.select_available(idx)
    {
        state.clamp_scrolls(res);
        return Some(ResourcePacksAction::Changed);
    }

    // 4. Right list (Selected): left arrow removes, up/down arrows reorder (Default is locked)
    if let Some((idx, rel_x, rel_y)) = state.hit_slot_gui(res, ResourcePackColumn::Selected, mouse_gui_x, mouse_gui_y)
        && idx < state.selected.len()
        && state.selected[idx].can_move_or_toggle()
        && (0..=RESOURCE_PACK_ICON_SIZE).contains(&rel_x)
        && (0..RESOURCE_PACK_ICON_SIZE).contains(&rel_y)
    {
        let mutated = if rel_x < 16 {
            state.deselect_selected(idx)
        } else if rel_y < 16 {
            state.move_selected_up(idx)
        } else {
            state.move_selected_down(idx)
        };
        if mutated {
            state.clamp_scrolls(res);
            return Some(ResourcePacksAction::Changed);
        }
    }

    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiScreenResourcePacks` draw batches.
pub fn build_resource_packs_screen(
    res: ScaledResolution,
    state: &ResourcePacksScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_resource_packs_screen_into(&mut out, res, state, mouse_x_px, mouse_y_px);
    out
}

/// Appends 1-to-1 vanilla 1.8.9 `GuiScreenResourcePacks` draw batches into `out`.
pub fn build_resource_packs_screen_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    state: &ResourcePacksScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) {
    if !is_valid_resolution(res) {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);
    let hovered_btn = resource_packs_button_at(res, mouse_x_px, mouse_y_px);

    // 1. Full-screen `options_background.png` backdrop (`GuiScreen.drawBackground(0)`)
    push_options_bg_tiled_region(
        out.batch_mut(ScreenTexture::OptionsBackground),
        0,
        0,
        gui_width,
        gui_height,
        gui_scale,
        false,
    );

    // 2. Two recessed `options_background.png` scrollable list viewports (`32/255` tint)
    for col in [ResourcePackColumn::Available, ResourcePackColumn::Selected] {
        let (left, top, width, bottom) = resource_pack_list_bounds(res, col);
        if bottom > top {
            let scroll = state.clamped_scroll_i32(res, col);
            push_scrolled_background(
        out.batch_mut(ScreenTexture::OptionsBackground),
        left,
        top,
        width,
        bottom - top,
        gui_scale,
        true,
        scroll,
    );
        }
    }

    // 3. List headers & visible pack rows (`Solid` backdrops -> real `pack.png`/`unknown_pack.png`
    //    icons -> `Solid` hover tint -> `ResourcePacks` arrows -> Unicode/ASCII text batches)
    let mut list_bg_solid = UiDrawList::new();
    let mut list_icon_batches = ScreenDrawBatches::new();
    let mut list_hover_solid = UiDrawList::new();
    let mut list_rp_arrows = UiDrawList::new();
    let mut list_text_batches = ScreenDrawBatches::new();

    for col in [ResourcePackColumn::Available, ResourcePackColumn::Selected] {
        let (left, top, width, bottom) = resource_pack_list_bounds(res, col);
        if bottom <= top {
            continue;
        }
        let scroll = state.clamped_scroll_i32(res, col);
        let header_title = match col {
            ResourcePackColumn::Available => {
                tr("resourcePack.available.title", "Available Resource Packs")
            }
            ResourcePackColumn::Selected => {
                tr("resourcePack.selected.title", "Selected Resource Packs")
            }
        };
        let header_y = (top + 3).min(top + 4 - scroll);
        let header_w = measure_unicode_text(1.0, &header_title);
        let header_x = (left + width / 2) as f32 - header_w * 0.5;
        push_screen_text(
            &mut list_text_batches,
            header_x * gui_scale,
            (header_y as f32) * gui_scale,
            gui_scale,
            &header_title,
            WHITE,
            true,
        );
        // Vanilla `EnumChatFormatting.UNDERLINE` bar beneath list header (`GuiResourcePackList.java:23`)
        list_bg_solid.push_rect(
            header_x * gui_scale,
            ((header_y + 9) as f32) * gui_scale,
            header_w * gui_scale,
            1.0 * gui_scale,
            WHITE,
        );

        let hovered_slot = mouse_gui.and_then(|(mx, my)| state.hit_slot_gui(res, col, mx, my));
        let entries = match col {
            ResourcePackColumn::Available => &state.available,
            ResourcePackColumn::Selected => &state.selected,
        };
        let entry_x = left + 2;
        let base_y = top + 4 - scroll + RESOURCE_PACK_HEADER_PADDING;
        let slot_inner_h = RESOURCE_PACK_SLOT_HEIGHT - 4;

        for (idx, entry) in entries.iter().enumerate() {
            let entry_y = base_y + (idx as i32) * RESOURCE_PACK_SLOT_HEIGHT;
            if entry_y > bottom || entry_y + slot_inner_h < top {
                continue;
            }

            let hover_rel = hovered_slot.and_then(|(h_idx, rx, ry)| {
                if h_idx == idx { Some((rx, ry)) } else { None }
            });
            let is_hovered = hover_rel.is_some();

            // Incompatible pack crimson highlight (`ResourcePackListEntry.java:31-34`)
            if !entry.is_compatible() {
                push_scaled_rect(
                    &mut list_bg_solid,
                    entry_x - 1,
                    entry_y - 1,
                    width - 8,
                    slot_inner_h + 2,
                    INCOMPATIBLE_PACK_BG_COLOR,
                    gui_scale,
                );
            }

            // Authentic 32x32 `pack.png` or `textures/misc/unknown_pack.png` (`ResourcePackListEntry.java:36-38`)
            let icon_tex = match entry.icon_key {
                Some(key) => ScreenTexture::DynamicUiIcon(key),
                None => ScreenTexture::UnknownPack,
            };
            push_scaled_textured_rect(
                list_icon_batches.batch_mut(icon_tex),
                entry_x,
                entry_y,
                RESOURCE_PACK_ICON_SIZE,
                RESOURCE_PACK_ICON_SIZE,
                [0.0, 0.0, 1.0, 1.0],
                WHITE,
                gui_scale,
            );

            // Hovered directional controls from `textures/gui/resource_packs.png` (`ResourcePackListEntry.java:41-86`)
            if is_hovered && entry.can_move_or_toggle() {
                let (rx, ry) = hover_rel.unwrap_or((0, 0));
                push_scaled_rect(
                    &mut list_hover_solid,
                    entry_x,
                    entry_y,
                    RESOURCE_PACK_ICON_SIZE,
                    RESOURCE_PACK_ICON_SIZE,
                    PACK_ICON_HOVER_OVERLAY_COLOR,
                    gui_scale,
                );
                match col {
                    ResourcePackColumn::Available => {
                        let v: u32 = if (0..RESOURCE_PACK_ICON_SIZE).contains(&rx) {
                            32
                        } else {
                            0
                        };
                        push_scaled_textured_rect(
                            &mut list_rp_arrows,
                            entry_x,
                            entry_y,
                            RESOURCE_PACK_ICON_SIZE,
                            RESOURCE_PACK_ICON_SIZE,
                            sprite_uv(0, v, 32, 32),
                            WHITE,
                            gui_scale,
                        );
                    }
                    ResourcePackColumn::Selected => {
                        let remove_v: u32 = if (0..16).contains(&rx) { 32 } else { 0 };
                        push_scaled_textured_rect(
                            &mut list_rp_arrows,
                            entry_x,
                            entry_y,
                            RESOURCE_PACK_ICON_SIZE,
                            RESOURCE_PACK_ICON_SIZE,
                            sprite_uv(32, remove_v, 32, 32),
                            WHITE,
                            gui_scale,
                        );

                        if state.can_move_up(idx) {
                            let up_v: u32 = if (16..RESOURCE_PACK_ICON_SIZE).contains(&rx)
                                && (0..16).contains(&ry)
                            {
                                32
                            } else {
                                0
                            };
                            push_scaled_textured_rect(
                                &mut list_rp_arrows,
                                entry_x,
                                entry_y,
                                RESOURCE_PACK_ICON_SIZE,
                                RESOURCE_PACK_ICON_SIZE,
                                sprite_uv(96, up_v, 32, 32),
                                WHITE,
                                gui_scale,
                            );
                        }
                        if state.can_move_down(idx) {
                            let down_v: u32 = if (16..RESOURCE_PACK_ICON_SIZE).contains(&rx)
                                && (16..RESOURCE_PACK_ICON_SIZE).contains(&ry)
                            {
                                32
                            } else {
                                0
                            };
                            push_scaled_textured_rect(
                                &mut list_rp_arrows,
                                entry_x,
                                entry_y,
                                RESOURCE_PACK_ICON_SIZE,
                                RESOURCE_PACK_ICON_SIZE,
                                sprite_uv(64, down_v, 32, 32),
                                WHITE,
                                gui_scale,
                            );
                        }
                    }
                }
            }

            // Title & 2-line wrapped description (`ResourcePackListEntry.java:88-98`)
            let (raw_title, title_color, raw_desc, desc_color) =
                if !entry.is_compatible() {
                    let warn_title = tr("resourcePack.incompatible", "Incompatible");
                    let warn_detail = if entry.pack_format < VANILLA_189_PACK_FORMAT {
                        tr(
                            "resourcePack.incompatible.old",
                            "(Made for an older version of Minecraft)",
                        )
                    } else {
                        tr(
                            "resourcePack.incompatible.new",
                            "(Made for a newer version of Minecraft)",
                        )
                    };
                    if is_hovered && entry.can_move_or_toggle() {
                        (
                            warn_title.into_owned(),
                            WARNING_RED_COLOR,
                            warn_detail.into_owned(),
                            WARNING_RED_COLOR,
                        )
                    } else {
                        (
                            entry.name.clone(),
                            WHITE,
                            format!("{warn_title} {warn_detail}"),
                            WARNING_RED_COLOR,
                        )
                    }
                } else {
                    (
                        entry.name.clone(),
                        WHITE,
                        entry.description.clone(),
                        SUBTEXT_GRAY_COLOR,
                    )
                };

            let title = trim_text_with_ellipsis(&raw_title, RESOURCE_PACK_TEXT_MAX_WIDTH);
            let text_x = ((entry_x + 32 + 2) as f32) * gui_scale;
            push_screen_text(
                &mut list_text_batches,
                text_x,
                ((entry_y + 1) as f32) * gui_scale,
                gui_scale,
                &title,
                title_color,
                true,
            );

            let desc_lines = wrap_text_to_width(&raw_desc, RESOURCE_PACK_TEXT_MAX_WIDTH);
            for (line_idx, line) in desc_lines.iter().take(2).enumerate() {
                push_screen_text(
                    &mut list_text_batches,
                    text_x,
                    ((entry_y + 12 + 10 * (line_idx as i32)) as f32) * gui_scale,
                    gui_scale,
                    line,
                    desc_color,
                    true,
                );
            }
        }
    }

    out.push(ScreenTexture::Solid, list_bg_solid);
    for (icon_tex, icon_list) in list_icon_batches.batches {
        out.push(icon_tex, icon_list);
    }
    out.push(ScreenTexture::Solid, list_hover_solid);
    out.push(ScreenTexture::ResourcePacks, list_rp_arrows);
    for (text_tex, text_list) in list_text_batches.batches {
        out.push(text_tex, text_list);
    }

    // 4. Top (`0..top`) and bottom (`bottom..sh`) `options_background.png` caps (`64/255` tint)
    {
        let (_, top, _, bottom) = resource_pack_list_bounds(res, ResourcePackColumn::Available);
        let overlay = out.batch_mut(ScreenTexture::OptionsBackground);
        push_options_bg_tiled_region(overlay, 0, 0, gui_width, top, gui_scale, false);
        if gui_height > bottom {
            push_options_bg_tiled_region(overlay, 0, bottom, gui_width, gui_height - bottom, gui_scale, false);
        }
    }

    // 5. 4px black edge shadows & scrollbars for both lists (`GuiSlot.java:180-219`)
    {
        let solid = out.batch_mut(ScreenTexture::Solid);
        for col in [ResourcePackColumn::Available, ResourcePackColumn::Selected] {
            let (left, top, width, bottom) = resource_pack_list_bounds(res, col);
            if bottom <= top {
                continue;
            }
            push_scaled_gradient_rect(solid, left, top, width, 4, BLACK, TRANSPARENT_BLACK, gui_scale);
            push_scaled_gradient_rect(
                solid,
                left,
                bottom - 4,
                width,
                4,
                TRANSPARENT_BLACK,
                BLACK,
                gui_scale,
            );

            if let Some((sb_x, thumb_y, sb_w, thumb_h)) = state.scrollbar_thumb_rect(res, col) {
                push_vanilla_scrollbar(solid, sb_x, top, bottom, thumb_y, sb_w, thumb_h, gui_scale);
            }
        }
    }

    // 6. Footer buttons (`widgets.png`)
    {
        let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
        for button in RESOURCE_PACKS_BUTTONS {
            let (bx, by, bw, bh) = resource_packs_button_rect(res, button);
            let hovered = hovered_btn == Some(button);
            push_vanilla_button_bg(widgets, bx, by, bw, bh, button_uv(true, hovered), gui_scale);
        }
    }

    // 7. Screen title, folder hint & button labels (`GuiScreenResourcePacks.java:175-176`)
    {
        let title = tr("resourcePack.title", "Select Resource Packs");
        let folder_info = tr("resourcePack.folderInfo", "(Place resource pack files here)");
        push_centered_text(out, gui_width / 2, 16, &title, WHITE, gui_scale);
        push_centered_text(
            out,
            gui_width / 2 - 77,
            gui_height - 26,
            &folder_info,
            SUBTEXT_GRAY_COLOR,
            gui_scale,
        );
        for button in RESOURCE_PACKS_BUTTONS {
            let (bx, by, bw, bh) = resource_packs_button_rect(res, button);
            let hovered = hovered_btn == Some(button);
            let label = match button {
                ResourcePacksButton::OpenFolder => {
                    tr("resourcePack.openFolder", "Open resource pack folder")
                }
                ResourcePacksButton::Done => tr("gui.done", "Done"),
            };
            push_centered_button_label(
                out,
                bx,
                by,
                bw,
                bh,
                &label,
                button_text_color(true, hovered),
                gui_scale,
            );
        }
    }

    out.prune_empty();
}
