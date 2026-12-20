//! Reusable 1.8.9 `GuiSlot` Scrollable List Widget

use super::{
    BLACK, DOUBLE_CLICK_WINDOW_SECS, SCROLLBAR_THUMB_BASE_COLOR, SCROLLBAR_THUMB_HIGHLIGHT_COLOR,
    SCROLLBAR_TRACK_COLOR, SLOT_SCROLLBAR_MIN_THUMB_HEIGHT, SLOT_SCROLLBAR_WIDTH, SLOT_SELECTION_BORDER_COLOR,
    SLOT_SELECTION_FILL_COLOR, TRANSPARENT_BLACK, WHITE, push_clipped_scaled_rect,
};
use crate::components::{is_valid_resolution, push_scaled_gradient_rect, push_scaled_rect};
use crate::components::background::push_scrolled_background;
use crate::quad::measure_text;
use crate::screens::{ScreenDrawBatches, ScreenTexture, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;

/// Outcome returned by [`GuiSlot::mouse_clicked`] / [`GuiSlot::mouse_clicked_gui`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotClickOutcome {
    /// Click did not hit the scrollbar or any valid list row.
    None,
    /// Click grabbed the scrollbar track or thumb.
    ScrollbarPressed,
    /// Single click selected row `index`.
    Selected(usize),
    /// Double-click (within 250ms on the same row) activated row `index`.
    DoubleClicked(usize),
}

/// Per-row geometry & state passed to the caller's custom row renderer in [`GuiSlot::render_into`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotRowContext {
    /// Zero-based row index (`0..item_count`).
    pub index: usize,
    /// Left X of the centered list column in scaled GUI pixels.
    pub x: i32,
    /// Top Y of this row in scaled GUI pixels (scrolled).
    pub y: i32,
    /// Width of the centered list column in scaled GUI pixels.
    pub width: i32,
    /// Height of this row in scaled GUI pixels (`slot_height`).
    pub height: i32,
    /// Clip top Y of the scrollable viewport in scaled GUI pixels.
    pub clip_top: i32,
    /// Clip bottom Y of the scrollable viewport in scaled GUI pixels.
    pub clip_bottom: i32,
    /// Whether this row is currently selected.
    pub is_selected: bool,
    /// Whether the mouse cursor is currently hovering this row.
    pub is_hovered: bool,
}

/// Reusable 1-to-1 port of vanilla Minecraft 1.8.9 `net.minecraft.client.gui.GuiSlot`.
#[derive(Clone, Debug, PartialEq)]
pub struct GuiSlot {
    /// Left boundary of the list viewport in scaled GUI pixels (vanilla default `0`).
    pub left: i32,
    /// Right boundary of the list viewport in scaled GUI pixels (usually `res.scaled_width`).
    pub right: i32,
    /// Top Y of the scrollable viewport in scaled GUI pixels (e.g. `32`).
    pub top: i32,
    /// Bottom Y of the scrollable viewport in scaled GUI pixels (e.g. `height - 64`).
    pub bottom: i32,
    /// Total screen/container height for rendering the bottom dirt cap (`bottom..total_height`).
    pub total_height: i32,
    /// Centered list content column width (vanilla default `220`).
    pub list_width: i32,
    /// Height of each item row in scaled GUI pixels (e.g. `20` or `36`).
    pub slot_height: i32,
    /// Optional top header padding inside the scrollable content area.
    pub header_padding: i32,
    /// Total number of rows in the list.
    pub item_count: usize,
    /// Currently selected row index, if any.
    pub selected_index: Option<usize>,
    /// Current vertical scroll offset in scaled GUI pixels (`0.0..=max_scroll()`).
    pub scroll_amount: f32,
    /// Whether to draw the vanilla `#808080` border / `#000000` fill around the selected row.
    pub show_selection_box: bool,
    /// Whether the user is currently dragging the scrollbar thumb.
    pub is_dragging_scrollbar: bool,
    /// Scaled GUI Y offset inside the thumb when drag started (for smooth 1:1 dragging).
    drag_grab_offset_y: f32,
    /// Last clicked row index for 250ms double-click detection.
    last_clicked_index: Option<usize>,
    /// Timestamp (seconds) of the last row click for 250ms double-click detection.
    last_clicked_time_secs: f64,
}

impl GuiSlot {
    /// Creates a new vanilla 1.8.9 `GuiSlot` spanning `[0, width)` vertically between `top..bottom`.
    pub fn new(
        width: i32,
        height: i32,
        top: i32,
        bottom: i32,
        slot_height: i32,
        item_count: usize,
    ) -> Self {
        let clamped_top = top.max(0);
        let clamped_bottom = bottom.max(clamped_top);
        Self {
            left: 0,
            right: width.max(0),
            top: clamped_top,
            bottom: clamped_bottom,
            total_height: height.max(clamped_bottom),
            list_width: 220,
            slot_height: slot_height.max(1),
            header_padding: 0,
            item_count,
            selected_index: None,
            scroll_amount: 0.0,
            show_selection_box: true,
            is_dragging_scrollbar: false,
            drag_grab_offset_y: 0.0,
            last_clicked_index: None,
            last_clicked_time_secs: f64::NEG_INFINITY,
        }
    }

    /// Resizes the list bounds (e.g. on window resize) and re-clamps `scroll_amount`.
    pub fn resize(&mut self, width: i32, height: i32, top: i32, bottom: i32) {
        self.left = 0;
        self.right = width.max(0);
        self.top = top.max(0);
        self.bottom = bottom.max(self.top);
        self.total_height = height.max(self.bottom);
        self.clamp_scroll();
    }

    /// Updates `item_count`, keeping `selected_index` and `scroll_amount` in valid bounds.
    pub fn set_item_count(&mut self, count: usize) {
        self.item_count = count;
        if let Some(sel) = self.selected_index
            && sel >= count
        {
            self.selected_index = if count > 0 { Some(count - 1) } else { None };
        }
        self.clamp_scroll();
    }

    /// Viewport width (`right - left`).
    #[inline]
    pub const fn viewport_width(&self) -> i32 {
        let w = self.right - self.left;
        if w > 0 { w } else { 0 }
    }

    /// Viewport height (`bottom - top`).
    #[inline]
    pub const fn viewport_height(&self) -> i32 {
        let h = self.bottom - self.top;
        if h > 0 { h } else { 0 }
    }

    /// Centered left X of the item column (`left + viewport_width/2 - list_width/2`).
    #[inline]
    pub const fn list_left(&self) -> i32 {
        self.left + (self.viewport_width() - self.list_width) / 2
    }

    /// Centered right X of the item column (`list_left + list_width`).
    #[inline]
    pub const fn list_right(&self) -> i32 {
        self.list_left() + self.list_width
    }

    /// Exact vanilla 1.8.9 scrollbar X coordinate.
    ///
    /// Equals `width / 2 + 124` for vanilla's default `list_width = 220`, adapting cleanly for
    /// wider lists (such as `ServerSelectionList`'s `305px`) and staying inside `right - 6`.
    #[inline]
    pub fn scrollbar_x(&self) -> i32 {
        let ideal = self.left + self.viewport_width() / 2 + self.list_width / 2 + 14;
        let max_x = (self.right - SLOT_SCROLLBAR_WIDTH).max(self.left);
        ideal.clamp(self.left, max_x)
    }

    /// Total scrollable content height in scaled GUI pixels (`item_count * slot_height + header_padding`).
    #[inline]
    pub fn content_height(&self) -> i32 {
        let rows_h = (self.item_count.min(i32::MAX as usize) as i32)
            .saturating_mul(self.slot_height.max(1));
        rows_h.saturating_add(self.header_padding.max(0))
    }

    /// Maximum valid scroll offset in scaled GUI pixels (`GuiSlot.func_148135_f`).
    #[inline]
    pub fn max_scroll(&self) -> f32 {
        let visible = (self.viewport_height() - 4).max(0);
        (self.content_height() - visible).max(0) as f32
    }

    /// Clamps `scroll_amount` to `0.0..=max_scroll()` (handling NaN safely).
    #[inline]
    pub fn clamp_scroll(&mut self) {
        let max = self.max_scroll();
        if !self.scroll_amount.is_finite() {
            self.scroll_amount = 0.0;
        } else {
            self.scroll_amount = self.scroll_amount.clamp(0.0, max);
        }
    }

    /// Computes `(thumb_x, thumb_y, thumb_w, thumb_h)` in scaled GUI pixels, or `None` if
    /// scrolling is not needed (`max_scroll() <= 0.0`).
    pub fn scrollbar_thumb_rect(&self) -> Option<(i32, i32, i32, i32)> {
        let max_scroll = self.max_scroll();
        let vp_h = self.viewport_height();
        let content_h = self.content_height();
        if max_scroll <= 0.0 || vp_h <= 0 || content_h <= 0 {
            return None;
        }

        let max_thumb_h = (vp_h - 8).max(1);
        let min_thumb_h = SLOT_SCROLLBAR_MIN_THUMB_HEIGHT.min(max_thumb_h);
        let raw_h = ((vp_h as i64) * (vp_h as i64) / (content_h as i64)) as i32;
        let thumb_h = raw_h.clamp(min_thumb_h, max_thumb_h);

        // Exact GuiSlot.java:196 integer scroll thumb Y:
        // int var15 = (int)this.amountScrolled * (this.bottom - this.top - var14) / var13 + this.top;
        let max_scroll_i32 = (max_scroll as i32).max(1);
        let scroll_i32 = if self.scroll_amount.is_finite() {
            (self.scroll_amount.clamp(0.0, max_scroll)) as i32
        } else {
            0
        };
        let thumb_y = self.top
            + ((scroll_i32 as i64) * ((vp_h - thumb_h).max(0) as i64) / (max_scroll_i32 as i64))
                as i32;
        Some((
            self.scrollbar_x(),
            thumb_y.clamp(self.top, self.bottom - thumb_h),
            SLOT_SCROLLBAR_WIDTH,
            thumb_h,
        ))
    }

    /// Scrolls by `delta_px` (positive scrolls down, negative scrolls up) and clamps.
    pub fn scroll_by(&mut self, delta_px: f32) {
        if !delta_px.is_finite() {
            return;
        }
        self.scroll_amount += delta_px;
        self.clamp_scroll();
    }

    /// Handles a mouse wheel notch (`wheel_delta > 0.0` scrolls up, `< 0.0` scrolls down),
    /// matching vanilla `GuiSlot.handleMouseInput` (`slot_height / 2` per notch).
    pub fn handle_mouse_wheel(&mut self, wheel_delta: f32) {
        if !wheel_delta.is_finite() || wheel_delta == 0.0 {
            return;
        }
        let step = (self.slot_height.max(1) as f32) * 0.5;
        self.scroll_by(-wheel_delta * step);
    }

    /// Scrolls minimally so row `index` is completely visible inside `[top, bottom)`.
    pub fn ensure_visible(&mut self, index: usize) {
        if index >= self.item_count {
            return;
        }
        let row_top = (self.header_padding.max(0) + (index as i32) * self.slot_height.max(1)) as f32;
        let row_bottom = row_top + (self.slot_height.max(1) as f32);
        let vp_h = (self.viewport_height() - 8).max(1) as f32;
        if row_top < self.scroll_amount {
            self.scroll_amount = row_top;
        } else if row_bottom > self.scroll_amount + vp_h {
            self.scroll_amount = row_bottom - vp_h;
        }
        self.clamp_scroll();
    }

    /// Returns the row index at physical display coordinates `(mouse_x_px, mouse_y_px)`, if any.
    pub fn slot_index_at(
        &self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> Option<usize> {
        let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
        self.slot_index_at_gui(mouse_gui_x, mouse_gui_y)
    }

    /// Returns the row index at scaled GUI integer coordinates `(mx, my)`, if any.
    ///
    /// Matches vanilla `GuiSlot.getSlotIndexFromScreenCoords` (`GuiSlot.java:91-101`).
    pub fn slot_index_at_gui(&self, mx: i32, my: i32) -> Option<usize> {
        if mx < self.list_left()
            || mx >= self.list_right()
            || mx >= self.scrollbar_x()
            || my < self.top
            || my >= self.bottom
        {
            return None;
        }
        let scroll = if self.scroll_amount.is_finite() {
            self.scroll_amount.round() as i32
        } else {
            0
        };
        let rel_y = my - self.top - self.header_padding + scroll - 4;
        if rel_y < 0 {
            return None;
        }
        let idx = (rel_y / self.slot_height.max(1)) as usize;
        if idx < self.item_count { Some(idx) } else { None }
    }

    /// Handles a mouse click in physical display pixels (`button == 0` is left click).
    pub fn mouse_clicked(
        &mut self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        button: u8,
        now_secs: f64,
    ) -> SlotClickOutcome {
        let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px) else {
            return SlotClickOutcome::None;
        };
        self.mouse_clicked_gui(mouse_gui_x, mouse_gui_y, button, now_secs)
    }

    /// Handles a mouse click in scaled GUI integer coordinates (`button == 0` is left click).
    ///
    /// Supports scrollbar thumb dragging, scrollbar track jumping, row selection, and exact
    /// vanilla 250ms double-click detection.
    pub fn mouse_clicked_gui(
        &mut self,
        mx: i32,
        my: i32,
        button: u8,
        now_secs: f64,
    ) -> SlotClickOutcome {
        if button != 0 || my < self.top || my >= self.bottom {
            return SlotClickOutcome::None;
        }

        // 1. Scrollbar track / thumb hit-test
        if let Some((sb_x, thumb_y, sb_w, thumb_h)) = self.scrollbar_thumb_rect()
            && mx >= sb_x
            && mx < sb_x + sb_w
        {
            self.is_dragging_scrollbar = true;
            if my >= thumb_y && my < thumb_y + thumb_h {
                self.drag_grab_offset_y = (my - thumb_y) as f32;
            } else {
                // Jump thumb center directly to click Y
                self.drag_grab_offset_y = (thumb_h as f32) * 0.5;
                self.update_scroll_from_drag_y(my as f32, thumb_h);
            }
            return SlotClickOutcome::ScrollbarPressed;
        }

        // 2. List row selection & 250ms double-click detection
        if let Some(idx) = self.slot_index_at_gui(mx, my) {
            let is_double_click = self.last_clicked_index == Some(idx)
                && now_secs.is_finite()
                && self.last_clicked_time_secs.is_finite()
                && (now_secs - self.last_clicked_time_secs) >= 0.0
                && (now_secs - self.last_clicked_time_secs) < DOUBLE_CLICK_WINDOW_SECS;

            self.selected_index = Some(idx);
            self.last_clicked_index = Some(idx);
            self.last_clicked_time_secs = now_secs;

            if is_double_click {
                return SlotClickOutcome::DoubleClicked(idx);
            }
            return SlotClickOutcome::Selected(idx);
        }

        SlotClickOutcome::None
    }

    /// Updates `scroll_amount` while dragging the scrollbar thumb (physical display pixels).
    pub fn mouse_dragged(&mut self, res: ScaledResolution, mouse_y_px: f32) {
        if !self.is_dragging_scrollbar {
            return;
        }
        let Some((_, my)) = mouse_to_gui(res, 0.0, mouse_y_px) else {
            return;
        };
        self.mouse_dragged_gui(my as f32);
    }

    /// Updates `scroll_amount` while dragging the scrollbar thumb (scaled GUI Y coordinate).
    pub fn mouse_dragged_gui(&mut self, mouse_gui_y: f32) {
        if !self.is_dragging_scrollbar || !mouse_gui_y.is_finite() {
            return;
        }
        let Some((_, _, _, thumb_h)) = self.scrollbar_thumb_rect() else {
            return;
        };
        self.update_scroll_from_drag_y(mouse_gui_y, thumb_h);
    }

    /// Releases any active scrollbar drag gesture.
    #[inline]
    pub fn mouse_released(&mut self) {
        self.is_dragging_scrollbar = false;
    }

    fn update_scroll_from_drag_y(&mut self, mouse_gui_y: f32, thumb_h: i32) {
        let track_travel = (self.viewport_height() - thumb_h) as f32;
        let max_scroll = self.max_scroll();
        if track_travel <= 0.0 || max_scroll <= 0.0 {
            self.scroll_amount = 0.0;
            return;
        }
        let desired_thumb_top = mouse_gui_y - self.drag_grab_offset_y - (self.top as f32);
        let frac = (desired_thumb_top / track_travel).clamp(0.0, 1.0);
        self.scroll_amount = frac * max_scroll;
        self.clamp_scroll();
    }

    /// Renders the complete vanilla 1.8.9 `GuiSlot` chrome and calls `draw_row` for every visible
    /// row inside `[top, bottom)`.
    pub fn render_into<F>(
        &self,
        out: &mut ScreenDrawBatches,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        mut draw_row: F,
    ) where
        F: FnMut(&mut ScreenDrawBatches, SlotRowContext),
    {
        if !is_valid_resolution(res) || self.viewport_width() <= 0 || self.viewport_height() <= 0 {
            return;
        }

        let gui_scale = res.scale_factor as f32;
        let scroll_px = if self.scroll_amount.is_finite() {
            self.scroll_amount.clamp(0.0, self.max_scroll()).round() as i32
        } else {
            0
        };
        let hovered_row = self.slot_index_at(res, mouse_x_px, mouse_y_px);

        // 1. Recessed darkened dirt viewport (`options_background.png` tinted by 32/255, scrolling with content)
        push_scrolled_background(
        out.batch_mut(ScreenTexture::OptionsBackground),
        self.left,
        self.top,
        self.viewport_width(),
        self.viewport_height(),
        gui_scale,
        true,
        scroll_px,
    );

        // 2. Visible rows (selection frame + hover tint + caller content)
        let col_x = self.list_left();
        let col_w = self.list_width;
        let row_h = self.slot_height.max(1);

        for idx in 0..self.item_count {
            let row_y = self.top + 4 + self.header_padding + (idx as i32) * row_h - scroll_px;
            if row_y + row_h <= self.top || row_y >= self.bottom {
                continue;
            }

            let is_selected = self.selected_index == Some(idx);
            let is_hovered = hovered_row == Some(idx);

            if is_selected && self.show_selection_box {
                let solid = out.batch_mut(ScreenTexture::Solid);
                // Exact vanilla GuiSlot.java:330-342:
                // outer #808080 from [left..right] = col_x..col_x+col_w, y = row_y-2..row_y-2+row_h
                // inner #000000 from [left+1..right-1] = col_x+1..col_x+col_w-1, y = row_y-1..row_y-3+row_h
                push_clipped_scaled_rect(
                    solid,
                    col_x,
                    row_y - 2,
                    col_w,
                    row_h,
                    self.left,
                    self.top,
                    self.right,
                    self.bottom,
                    SLOT_SELECTION_BORDER_COLOR,
                    gui_scale,
                );
                push_clipped_scaled_rect(
                    solid,
                    col_x + 1,
                    row_y - 1,
                    (col_w - 2).max(0),
                    (row_h - 2).max(0),
                    self.left,
                    self.top,
                    self.right,
                    self.bottom,
                    SLOT_SELECTION_FILL_COLOR,
                    gui_scale,
                );
            }

            draw_row(
                out,
                SlotRowContext {
                    index: idx,
                    x: col_x,
                    y: row_y,
                    width: col_w,
                    height: row_h,
                    clip_top: self.top,
                    clip_bottom: self.bottom,
                    is_selected,
                    is_hovered,
                },
            );
        }

        // 3. Top and bottom opaque dirt caps (`GuiSlot.overlayBackground`: `options_background.png` tinted by 64/255)
        let bg = out.batch_mut(ScreenTexture::OptionsBackground);
        if self.top > 0 {
            push_scrolled_background(bg, self.left, 0, self.viewport_width(), self.top, gui_scale, false, 0);
        }
        if self.total_height > self.bottom {
            push_scrolled_background(
        bg,
        self.left,
        self.bottom,
        self.viewport_width(),
        self.total_height - self.bottom,
        gui_scale,
        false,
        0,
    );
        }

        // 4. 4px fade shadows at top/bottom viewport boundaries
        let solid = out.batch_mut(ScreenTexture::Solid);

        let shadow_h = 4.min(self.viewport_height());
        push_scaled_gradient_rect(
            solid,
            self.left,
            self.top,
            self.viewport_width(),
            shadow_h,
            BLACK,
            TRANSPARENT_BLACK,
            gui_scale,
        );
        push_scaled_gradient_rect(
            solid,
            self.left,
            self.bottom - shadow_h,
            self.viewport_width(),
            shadow_h,
            TRANSPARENT_BLACK,
            BLACK,
            gui_scale,
        );

        // 4. Scrollbar track (`#000000`) + beveled thumb (`#808080` + `#C0C0C0` highlight)
        if let Some((sb_x, thumb_y, sb_w, thumb_h)) = self.scrollbar_thumb_rect() {
            // Black track
            push_scaled_rect(
                solid,
                sb_x,
                self.top,
                sb_w,
                self.viewport_height(),
                SCROLLBAR_TRACK_COLOR,
                gui_scale,
            );
            // #808080 thumb base (provides 1px bottom & right bevel shadow)
            push_scaled_rect(
                solid,
                sb_x,
                thumb_y,
                sb_w,
                thumb_h,
                SCROLLBAR_THUMB_BASE_COLOR,
                gui_scale,
            );
            // #C0C0C0 thumb highlight face `(sb_x, thumb_y, sb_w - 1, thumb_h - 1)`
            if sb_w > 1 && thumb_h > 1 {
                push_scaled_rect(
                    solid,
                    sb_x,
                    thumb_y,
                    sb_w - 1,
                    thumb_h - 1,
                    SCROLLBAR_THUMB_HIGHLIGHT_COLOR,
                    gui_scale,
                );
            }
        }
    }

    /// Convenience helper that renders a `GuiSlot` whose rows are plain or `§`-formatted labels.
    pub fn render_labels_into(
        &self,
        out: &mut ScreenDrawBatches,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        labels: &[&str],
    ) {
        let gui_scale = res.scale_factor as f32;
        self.render_into(out, res, mouse_x_px, mouse_y_px, |batches, row| {
            let Some(&label) = labels.get(row.index) else {
                return;
            };
            let text_y = row.y + (row.height - 8) / 2;
            // Skip partially clipped text lines that would bleed outside the viewport caps
            if text_y < row.clip_top || text_y + 8 > row.clip_bottom {
                return;
            }
            let text_w = measure_text(1.0, label);
            let tx = (row.x as f32) + ((row.width as f32) - text_w) * 0.5;
            batches.batch_mut(ScreenTexture::FontAscii).push_text(
                tx * gui_scale,
                (text_y as f32) * gui_scale,
                gui_scale,
                label,
                WHITE,
                true,
            );
        });
    }
}
