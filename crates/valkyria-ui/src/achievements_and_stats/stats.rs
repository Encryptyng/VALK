//! Interactive 4-Tab `GuiStats` Screen (`GuiStats.java`)

use super::{
    ACHIEVEMENT_TOOLTIP_BG, BlockStatRow, ClientStatStore, FONT_LINE_HEIGHT, ItemStatRow, MobStatRow,
    STATS_MOB_ZERO_COLOR, STATS_ROW_ALT_COLOR, UV_STAT_HEADER_UNPRESSED, UV_STAT_ICON_CRAFTED,
    UV_STAT_ICON_DEPLETED, UV_STAT_ICON_MINED, UV_STAT_ICON_USED, UV_STAT_SORT_ASC, UV_STAT_SORT_DESC,
    VANILLA_189_GENERAL_STATS, WHITE, is_valid_resolution, push_clipped_textured_rect_f32,
    push_downloading_stats_overlay, push_right_aligned_stat_cell, push_stat_item_box, push_vanilla_button,
};
use crate::components::point_in_rect;
use crate::debug_and_widgets::GuiSlot;
use crate::i18n_bridge::tr;
use crate::quad::{measure_text, measure_unicode_text};
use crate::screens::{
    BUTTON_HEIGHT, SCREEN_BACKDROP_BOTTOM_COLOR, SCREEN_BACKDROP_COLOR, ScreenDrawBatches, ScreenTexture, SlotItem,
    mouse_to_gui, push_screen_text,
};
use crate::vanilla_hud::ScaledResolution;
use std::collections::HashMap;

/// The 4 tabs of vanilla Minecraft 1.8.9 `GuiStats`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StatsTab {
    #[default]
    General,
    Blocks,
    Items,
    Mobs,
}

impl StatsTab {
    /// Exact vanilla `GuiStats` button ID (`1..=4`, `GuiStats.java:74-80`).
    #[inline]
    pub const fn button_id(self) -> i32 {
        match self {
            Self::General => 1,
            Self::Blocks => 2,
            Self::Items => 3,
            Self::Mobs => 4,
        }
    }

    /// Exact vanilla `en_US.lang` button label (`stat.*Button`).
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Blocks => "Blocks",
            Self::Items => "Items",
            Self::Mobs => "Mobs",
        }
    }

    /// Exact vanilla `GuiSlot` row height (`GuiStats.java:185, 460, 611`).
    #[inline]
    pub const fn slot_height(self) -> i32 {
        match self {
            Self::General => 10,
            Self::Blocks | Self::Items => 20,
            Self::Mobs => FONT_LINE_HEIGHT * 4, // 36
        }
    }

    /// Exact vanilla `GuiSlot` header padding (`20` for Blocks/Items, `0` for General/Mobs).
    #[inline]
    pub const fn header_padding(self) -> i32 {
        match self {
            Self::Blocks | Self::Items => 20,
            Self::General | Self::Mobs => 0,
        }
    }
}

/// Buttons on vanilla Minecraft 1.8.9 `GuiStats` (`Done` + 4 tabs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatsButton {
    Done,
    Tab(StatsTab),
}

/// Outcome returned by [`StatsScreenState::mouse_clicked`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsAction {
    None,
    CloseDone,
    SwitchedTab(StatsTab),
    SortedColumn(usize),
}

/// Sort direction matching vanilla `GuiStats.Stats.field_148215_p` (`-1` desc, `1` asc, `0` none).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatsSortOrder {
    #[default]
    None,
    Descending,
    Ascending,
}

/// Interactive state for vanilla Minecraft 1.8.9 `GuiStats`.
#[derive(Clone, Debug, PartialEq)]
pub struct StatsScreenState {
    pub active_tab: StatsTab,
    pub list: GuiSlot,
    /// Active sort column (`Some(0..=2)`) for `Blocks` or `Items`.
    pub sort_column: Option<usize>,
    /// Active sort direction (`None` -> `Descending` -> `Ascending` -> `None`).
    pub sort_order: StatsSortOrder,
    /// `true` while awaiting `S37PacketStatistics` (`GuiStats.doesGuiPauseGame`).
    pub loading: bool,
    /// Cached sorted block rows for the `Blocks` tab.
    pub block_rows: Vec<BlockStatRow>,
    /// Cached sorted item rows for the `Items` tab.
    pub item_rows: Vec<ItemStatRow>,
    /// Cached mob rows for the `Mobs` tab.
    pub mob_rows: Vec<MobStatRow>,
}

impl Default for StatsScreenState {
    fn default() -> Self {
        Self::new()
    }
}

impl StatsScreenState {
    /// Creates a `GuiStats` screen on the `General` tab ready to display statistics.
    pub fn new() -> Self {
        let mut list = GuiSlot::new(
            427,
            240,
            32,
            240 - 64,
            StatsTab::General.slot_height(),
            VANILLA_189_GENERAL_STATS.len(),
        );
        list.show_selection_box = false;
        Self {
            active_tab: StatsTab::General,
            list,
            sort_column: None,
            sort_order: StatsSortOrder::None,
            loading: false,
            block_rows: Vec::new(),
            item_rows: Vec::new(),
            mob_rows: Vec::new(),
        }
    }

    /// Creates a `GuiStats` screen in the initial loading state waiting for `S37PacketStatistics`.
    pub fn new_loading() -> Self {
        let mut s = Self::new();
        s.loading = true;
        s
    }

    /// Refreshes cached `Blocks`/`Items`/`Mobs` lists from `store` and marks loading finished.
    pub fn done_loading(&mut self, store: &ClientStatStore) {
        self.loading = false;
        self.sync_from_store(store);
    }

    /// Synchronizes cached tab rows and `GuiSlot` item counts from `store`.
    pub fn sync_from_store(&mut self, store: &ClientStatStore) {
        self.block_rows = store.block_rows();
        self.item_rows = store.item_rows();
        self.mob_rows = store.mob_rows();
        self.apply_current_sort();
        self.sync_slot_metrics();
    }

    /// Returns whether `tab`'s button is enabled (`GuiStats.java:81-91`: empty tabs are disabled).
    #[inline]
    pub fn is_tab_enabled(&self, tab: StatsTab) -> bool {
        match tab {
            StatsTab::General => true,
            StatsTab::Blocks => !self.block_rows.is_empty(),
            StatsTab::Items => !self.item_rows.is_empty(),
            StatsTab::Mobs => !self.mob_rows.is_empty(),
        }
    }

    /// Switches to `tab` (if enabled), resets scroll to top, and updates `GuiSlot` row metrics.
    pub fn select_tab(&mut self, tab: StatsTab) -> bool {
        if !self.is_tab_enabled(tab) {
            return false;
        }
        self.active_tab = tab;
        self.sort_column = None;
        self.sort_order = StatsSortOrder::None;
        self.list.scroll_amount = 0.0;
        self.sync_slot_metrics();
        true
    }

    /// Cycles column sorting identically to `GuiStats.Stats.func_148212_h` (`col in 0..=2`).
    pub fn toggle_sort_column(&mut self, col: usize) {
        if col > 2 || !matches!(self.active_tab, StatsTab::Blocks | StatsTab::Items) {
            return;
        }
        if self.sort_column != Some(col) {
            self.sort_column = Some(col);
            self.sort_order = StatsSortOrder::Descending;
        } else if self.sort_order == StatsSortOrder::Descending {
            self.sort_order = StatsSortOrder::Ascending;
        } else {
            self.sort_column = None;
            self.sort_order = StatsSortOrder::None;
        }
        self.apply_current_sort();
    }

    /// Updates `GuiSlot` dimensions for the current `ScaledResolution`.
    pub fn resize_for_resolution(&mut self, res: ScaledResolution) {
        let gui_width = res.scaled_width as i32;
        let gui_height = res.scaled_height as i32;
        self.list.resize(gui_width, gui_height, 32, (gui_height - 64).max(32));
        self.sync_slot_metrics();
    }

    /// Handles mouse clicks on buttons, sortable column headers, or the `GuiSlot` scrollbar.
    pub fn mouse_clicked(
        &mut self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        button: u8,
        now_secs: f64,
    ) -> StatsAction {
        if button != 0 || self.loading {
            return StatsAction::None;
        }
        self.resize_for_resolution(res);
        let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px) else {
            return StatsAction::None;
        };

        // 1. Done & 4 Tab buttons
        for btn in [
            StatsButton::Done,
            StatsButton::Tab(StatsTab::General),
            StatsButton::Tab(StatsTab::Blocks),
            StatsButton::Tab(StatsTab::Items),
            StatsButton::Tab(StatsTab::Mobs),
        ] {
            let (bx, by, bw, bh) = stats_button_rect(res, btn);
            if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
                return match btn {
                    StatsButton::Done => StatsAction::CloseDone,
                    StatsButton::Tab(tab) => {
                        if self.select_tab(tab) {
                            StatsAction::SwitchedTab(tab)
                        } else {
                            StatsAction::None
                        }
                    }
                };
            }
        }

        // 2. Sortable column headers on `Blocks` / `Items` (`GuiStats.java:246-260`)
        if matches!(self.active_tab, StatsTab::Blocks | StatsTab::Items)
            && mouse_gui_y >= self.list.top
            && mouse_gui_y < self.list.bottom
        {
            let scroll = if self.list.scroll_amount.is_finite() {
                self.list.scroll_amount.round() as i32
            } else {
                0
            };
            let header_y = self.list.top + 4 - scroll;
            let list_left = self.list.list_left();
            if mouse_gui_y >= header_y && mouse_gui_y < header_y + 20 {
                let rel_x = mouse_gui_x - list_left;
                let col = if (79..115).contains(&rel_x) {
                    Some(0)
                } else if (129..165).contains(&rel_x) {
                    Some(1)
                } else if (179..215).contains(&rel_x) {
                    Some(2)
                } else {
                    None
                };
                if let Some(c) = col {
                    self.toggle_sort_column(c);
                    return StatsAction::SortedColumn(c);
                }
            }
        }

        // 3. Forward to `GuiSlot` scrollbar & list interaction
        let _ = self
            .list
            .mouse_clicked(res, mouse_x_px, mouse_y_px, button, now_secs);
        StatsAction::None
    }

    /// Updates scrollbar dragging (`GuiSlot::mouse_dragged`).
    #[inline]
    pub fn mouse_dragged(&mut self, res: ScaledResolution, mouse_y_px: f32) {
        if !self.loading {
            self.list.mouse_dragged(res, mouse_y_px);
        }
    }

    /// Releases scrollbar drag.
    #[inline]
    pub fn mouse_released(&mut self) {
        self.list.mouse_released();
    }

    /// Handles mouse wheel scrolling inside the active tab's `GuiSlot`.
    #[inline]
    pub fn handle_mouse_wheel(&mut self, wheel_delta: f32) {
        if !self.loading {
            self.list.handle_mouse_wheel(wheel_delta);
        }
    }

    fn sync_slot_metrics(&mut self) {
        self.list.slot_height = self.active_tab.slot_height();
        self.list.header_padding = self.active_tab.header_padding();
        let count = match self.active_tab {
            StatsTab::General => VANILLA_189_GENERAL_STATS.len(),
            StatsTab::Blocks => self.block_rows.len(),
            StatsTab::Items => self.item_rows.len(),
            StatsTab::Mobs => self.mob_rows.len(),
        };
        self.list.set_item_count(count);
    }

    fn apply_current_sort(&mut self) {
        let dir = match self.sort_order {
            StatsSortOrder::None => 0,
            StatsSortOrder::Descending => -1,
            StatsSortOrder::Ascending => 1,
        };
        match self.active_tab {
            StatsTab::Blocks => {
                let col = self.sort_column;
                self.block_rows.sort_by(|a, b| {
                    if let Some(c) = col
                        && dir != 0
                    {
                        let (va, vb) = match c {
                            0 => (a.crafted, b.crafted),
                            1 => (a.used, b.used),
                            _ => (a.mined, b.mined),
                        };
                        if va != vb {
                            return if dir < 0 { vb.cmp(&va) } else { va.cmp(&vb) };
                        }
                    }
                    a.item_id
                        .cmp(&b.item_id)
                        .then_with(|| a.object_key.cmp(&b.object_key))
                });
            }
            StatsTab::Items => {
                let col = self.sort_column;
                self.item_rows.sort_by(|a, b| {
                    if let Some(c) = col
                        && dir != 0
                    {
                        let (va, vb) = match c {
                            0 => (a.depleted, b.depleted),
                            1 => (a.crafted, b.crafted),
                            _ => (a.used, b.used),
                        };
                        if va != vb {
                            return if dir < 0 { vb.cmp(&va) } else { va.cmp(&vb) };
                        }
                    }
                    a.item_id
                        .cmp(&b.item_id)
                        .then_with(|| a.object_key.cmp(&b.object_key))
                });
            }
            StatsTab::General | StatsTab::Mobs => {}
        }
    }
}

/// Returns exact vanilla 1.8.9 `(x, y, width, height)` in scaled GUI pixels for `GuiStats` buttons
/// (`GuiStats.java:73-80`).
#[inline]
pub const fn stats_button_rect(res: ScaledResolution, btn: StatsButton) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let gui_height = res.scaled_height as i32;
    match btn {
        StatsButton::Done => (gui_center_x + 4, gui_height - 28, 150, BUTTON_HEIGHT),
        StatsButton::Tab(StatsTab::General) => (gui_center_x - 160, gui_height - 52, 80, BUTTON_HEIGHT),
        StatsButton::Tab(StatsTab::Blocks) => (gui_center_x - 80, gui_height - 52, 80, BUTTON_HEIGHT),
        StatsButton::Tab(StatsTab::Items) => (gui_center_x, gui_height - 52, 80, BUTTON_HEIGHT),
        StatsButton::Tab(StatsTab::Mobs) => (gui_center_x + 80, gui_height - 52, 80, BUTTON_HEIGHT),
    }
}

/// Builds the complete vanilla 1.8.9 4-tab `GuiStats` screen into [`ScreenDrawBatches`].
pub fn build_stats_screen(
    res: ScaledResolution,
    state: &StatsScreenState,
    store: &ClientStatStore,
    icon_overrides: &HashMap<(u16, u16), SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
    time_secs: f64,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_scale = res.scale_factor as f32;
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;

    if state.loading {
        out.batch_mut(ScreenTexture::Solid).push_gradient_rect(
            0.0,
            0.0,
            (gui_width as f32) * gui_scale,
            (gui_height as f32) * gui_scale,
            SCREEN_BACKDROP_COLOR,
            SCREEN_BACKDROP_BOTTOM_COLOR,
        );
        push_downloading_stats_overlay(&mut out, res, time_secs);
        out.prune_empty();
        return out;
    }

    // Prepare a viewport-sized copy of `state.list` so rendering is always accurate even if
    // the caller hasn't invoked `resize_for_resolution` after a window resize.
    let mut list = state.list.clone();
    list.resize(gui_width, gui_height, 32, (gui_height - 64).max(32));
    list.slot_height = state.active_tab.slot_height();
    list.header_padding = state.active_tab.header_padding();
    let active_count = match state.active_tab {
        StatsTab::General => VANILLA_189_GENERAL_STATS.len(),
        StatsTab::Blocks => state.block_rows.len(),
        StatsTab::Items => state.item_rows.len(),
        StatsTab::Mobs => state.mob_rows.len(),
    };
    list.set_item_count(active_count);

    let general_rows = if state.active_tab == StatsTab::General {
        store.general_rows()
    } else {
        Vec::new()
    };

    // 1. Scrollable `GuiSlot` viewport + visible rows
    list.render_into(&mut out, res, mouse_x_px, mouse_y_px, |batches, row| {
        if row.y + row.height <= row.clip_top || row.y >= row.clip_bottom {
            return;
        }
        let color = if row.index.is_multiple_of(2) {
            WHITE
        } else {
            STATS_ROW_ALT_COLOR
        };
        match state.active_tab {
            StatsTab::General => {
                if let Some(entry) = general_rows.get(row.index)
                    && row.y + 1 >= row.clip_top
                    && row.y + 1 + FONT_LINE_HEIGHT <= row.clip_bottom
                {
                    let font = batches.batch_mut(ScreenTexture::FontAscii);
                    font.push_text(
                        ((row.x + 2) as f32) * gui_scale,
                        ((row.y + 1) as f32) * gui_scale,
                        gui_scale,
                        entry.label,
                        color,
                        true,
                    );
                    let val_w = measure_text(1.0, &entry.formatted_value);
                    font.push_text(
                        (((row.x + 2 + 213) as f32) - val_w) * gui_scale,
                        ((row.y + 1) as f32) * gui_scale,
                        gui_scale,
                        &entry.formatted_value,
                        color,
                        true,
                    );
                }
            }
            StatsTab::Blocks => {
                if let Some(entry) = state.block_rows.get(row.index)
                    && row.y >= row.clip_top
                    && row.y + 18 <= row.clip_bottom
                {
                    push_stat_item_box(
                        batches,
                        row.x + 40,
                        row.y,
                        gui_scale,
                        entry.item_id,
                        icon_overrides,
                    );
                    let font = batches.batch_mut(ScreenTexture::FontAscii);
                    push_right_aligned_stat_cell(font, row.x + 115, row.y + 5, entry.crafted, color, gui_scale);
                    push_right_aligned_stat_cell(font, row.x + 165, row.y + 5, entry.used, color, gui_scale);
                    push_right_aligned_stat_cell(font, row.x + 215, row.y + 5, entry.mined, color, gui_scale);
                }
            }
            StatsTab::Items => {
                if let Some(entry) = state.item_rows.get(row.index)
                    && row.y >= row.clip_top
                    && row.y + 18 <= row.clip_bottom
                {
                    push_stat_item_box(
                        batches,
                        row.x + 40,
                        row.y,
                        gui_scale,
                        entry.item_id,
                        icon_overrides,
                    );
                    let font = batches.batch_mut(ScreenTexture::FontAscii);
                    push_right_aligned_stat_cell(font, row.x + 115, row.y + 5, entry.depleted, color, gui_scale);
                    push_right_aligned_stat_cell(font, row.x + 165, row.y + 5, entry.crafted, color, gui_scale);
                    push_right_aligned_stat_cell(font, row.x + 215, row.y + 5, entry.used, color, gui_scale);
                }
            }
            StatsTab::Mobs => {
                if let Some(entry) = state.mob_rows.get(row.index) {
                    let font = batches.batch_mut(ScreenTexture::FontAscii);
                    let y0 = row.y + 1;
                    let y1 = y0 + FONT_LINE_HEIGHT;
                    let y2 = y0 + FONT_LINE_HEIGHT * 2;
                    if y0 >= row.clip_top && y0 + FONT_LINE_HEIGHT <= row.clip_bottom {
                        font.push_text(
                            ((row.x + 2 - 10) as f32) * gui_scale,
                            (y0 as f32) * gui_scale,
                            gui_scale,
                            &entry.display_name,
                            WHITE,
                            true,
                        );
                    }
                    if y1 >= row.clip_top && y1 + FONT_LINE_HEIGHT <= row.clip_bottom {
                        let c1 = if entry.killed == 0 {
                            STATS_MOB_ZERO_COLOR
                        } else {
                            STATS_ROW_ALT_COLOR
                        };
                        font.push_text(
                            ((row.x + 2) as f32) * gui_scale,
                            (y1 as f32) * gui_scale,
                            gui_scale,
                            &entry.killed_text,
                            c1,
                            true,
                        );
                    }
                    if y2 >= row.clip_top && y2 + FONT_LINE_HEIGHT <= row.clip_bottom {
                        let c2 = if entry.killed_by == 0 {
                            STATS_MOB_ZERO_COLOR
                        } else {
                            STATS_ROW_ALT_COLOR
                        };
                        font.push_text(
                            ((row.x + 2) as f32) * gui_scale,
                            (y2 as f32) * gui_scale,
                            gui_scale,
                            &entry.killed_by_text,
                            c2,
                            true,
                        );
                    }
                }
            }
        }
    });

    // 2. Column headers for `Blocks` and `Items` tabs from `stats_icons.png` (`GuiStats.java:205-243`)
    if matches!(state.active_tab, StatsTab::Blocks | StatsTab::Items) {
        let scroll = if list.scroll_amount.is_finite() {
            list.scroll_amount.round() as i32
        } else {
            0
        };
        let header_y = list.top + 4 - scroll;
        if header_y >= list.top - 16 && header_y + 18 <= list.bottom {
            let col_xs = [
                list.list_left() + 115 - 18,
                list.list_left() + 165 - 18,
                list.list_left() + 215 - 18,
            ];
            let icon_uvs = match state.active_tab {
                StatsTab::Blocks => [UV_STAT_ICON_CRAFTED, UV_STAT_ICON_USED, UV_STAT_ICON_MINED],
                StatsTab::Items => [UV_STAT_ICON_DEPLETED, UV_STAT_ICON_CRAFTED, UV_STAT_ICON_USED],
                _ => [UV_STAT_ICON_CRAFTED; 3],
            };
            let stats_icons = out.batch_mut(ScreenTexture::StatsIcons);
            for (idx, (&hx, &icon_uv)) in col_xs.iter().zip(icon_uvs.iter()).enumerate() {
                let is_sorted =
                    state.sort_column == Some(idx) && state.sort_order != StatsSortOrder::None;
                let bg_uv = if is_sorted {
                    match state.sort_order {
                        StatsSortOrder::Descending => UV_STAT_SORT_DESC,
                        StatsSortOrder::Ascending => UV_STAT_SORT_ASC,
                        StatsSortOrder::None => UV_STAT_HEADER_UNPRESSED,
                    }
                } else {
                    UV_STAT_HEADER_UNPRESSED
                };
                push_clipped_textured_rect_f32(
                    stats_icons,
                    hx as f32,
                    (header_y + 1) as f32,
                    18.0,
                    18.0,
                    list.left as f32,
                    list.top as f32,
                    list.right as f32,
                    list.bottom as f32,
                    bg_uv,
                    WHITE,
                    gui_scale,
                );
                push_clipped_textured_rect_f32(
                    stats_icons,
                    hx as f32,
                    (header_y + 1) as f32,
                    18.0,
                    18.0,
                    list.left as f32,
                    list.top as f32,
                    list.right as f32,
                    list.bottom as f32,
                    icon_uv,
                    WHITE,
                    gui_scale,
                );
            }
        }
    }

    // 3. Centered screen title `"Statistics"` (`GuiStats.java:127`)
    let title = tr("gui.stats", "Statistics");
    let title_w = measure_unicode_text(1.0, &title);
    push_screen_text(
        &mut out,
        (((gui_width as f32) - title_w) * 0.5) * gui_scale,
        20.0 * gui_scale,
        gui_scale,
        &title,
        WHITE,
        true,
    );

    // 4. Footer buttons: 4 tabs + `"Done"` (`GuiStats.java:73-91`)
    let gui_mouse = mouse_to_gui(res, mouse_x_px, mouse_y_px);
    for btn in [
        StatsButton::Done,
        StatsButton::Tab(StatsTab::General),
        StatsButton::Tab(StatsTab::Blocks),
        StatsButton::Tab(StatsTab::Items),
        StatsButton::Tab(StatsTab::Mobs),
    ] {
        let (bx, by, bw, bh) = stats_button_rect(res, btn);
        let (label, enabled) = match btn {
            StatsButton::Done => (tr("gui.done", "Done"), true),
            StatsButton::Tab(tab) => {
                let key = match tab {
                    StatsTab::General => "stat.generalButton",
                    StatsTab::Blocks => "stat.blocksButton",
                    StatsTab::Items => "stat.itemsButton",
                    StatsTab::Mobs => "stat.mobsButton",
                };
                (tr(key, tab.label()), state.is_tab_enabled(tab))
            }
        };
        let hovered = enabled
            && gui_mouse
                .is_some_and(|(mouse_gui_x, mouse_gui_y)| point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh));
        push_vanilla_button(&mut out, bx, by, bw, bh, &label, enabled, hovered, gui_scale);
    }

    // 5. Hover tooltips on `Blocks` / `Items` icons & column headers (`GuiStats.java:288-339`)
    if let Some((mouse_gui_x, mouse_gui_y)) = gui_mouse
        && matches!(state.active_tab, StatsTab::Blocks | StatsTab::Items)
        && mouse_gui_y >= list.top
        && mouse_gui_y <= list.bottom
    {
        let list_left = list.list_left();
        let tooltip = if let Some(idx) = list.slot_index_at_gui(mouse_gui_x, mouse_gui_y) {
            if mouse_gui_x >= list_left + 40 && mouse_gui_x <= list_left + 60 {
                match state.active_tab {
                    StatsTab::Blocks => state.block_rows.get(idx).map(|r| r.display_name.clone()),
                    StatsTab::Items => state.item_rows.get(idx).map(|r| r.display_name.clone()),
                    _ => None,
                }
            } else {
                None
            }
        } else {
            let col_idx = if mouse_gui_x >= list_left + 115 - 18 && mouse_gui_x <= list_left + 115 {
                Some(0)
            } else if mouse_gui_x >= list_left + 165 - 18 && mouse_gui_x <= list_left + 165 {
                Some(1)
            } else if mouse_gui_x >= list_left + 215 - 18 && mouse_gui_x <= list_left + 215 {
                Some(2)
            } else {
                None
            };
            col_idx.map(|c| match (state.active_tab, c) {
                (StatsTab::Blocks, 0) => tr("stat.crafted", "Times Crafted").into_owned(),
                (StatsTab::Blocks, 1) => tr("stat.used", "Times Used").into_owned(),
                (StatsTab::Blocks, _) => tr("stat.mined", "Times Mined").into_owned(),
                (StatsTab::Items, 0) => tr("stat.depleted", "Times Depleted").into_owned(),
                (StatsTab::Items, 1) => tr("stat.crafted", "Times Crafted").into_owned(),
                (StatsTab::Items, _) => tr("stat.used", "Times Used").into_owned(),
                _ => String::new(),
            })
        };

        if let Some(tip) = tooltip
            && !tip.is_empty()
        {
            let tx = mouse_gui_x + 12;
            let ty = mouse_gui_y - 12;
            let tw = measure_unicode_text(1.0, &tip).ceil() as i32;
            out.batch_mut(ScreenTexture::Solid).push_rect(
                ((tx - 3) as f32) * gui_scale,
                ((ty - 3) as f32) * gui_scale,
                ((tw + 6) as f32) * gui_scale,
                14.0 * gui_scale,
                ACHIEVEMENT_TOOLTIP_BG,
            );
            push_screen_text(
                &mut out,
                (tx as f32) * gui_scale,
                (ty as f32) * gui_scale,
                gui_scale,
                &tip,
                WHITE,
                true,
            );
        }
    }

    out.prune_empty();
    out
}
