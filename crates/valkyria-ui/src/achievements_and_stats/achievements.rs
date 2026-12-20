//! Interactive `GuiAchievements` Screen (`GuiAchievements.java`)

use super::{
    ACHIEVEMENTS_CONTENT_OFFSET_X, ACHIEVEMENTS_CONTENT_OFFSET_Y, ACHIEVEMENTS_DRAG_OFFSET_X,
    ACHIEVEMENTS_TITLE_COLOR, ACHIEVEMENTS_VIEWPORT_HEIGHT, ACHIEVEMENTS_VIEWPORT_WIDTH, ACHIEVEMENTS_WINDOW_HEIGHT,
    ACHIEVEMENTS_WINDOW_WIDTH, ACHIEVEMENT_GRID_STRIDE, ACHIEVEMENT_NORMAL_LOCKED_TITLE_COLOR,
    ACHIEVEMENT_PAN_MAX_X, ACHIEVEMENT_PAN_MAX_Y, ACHIEVEMENT_PAN_MIN_X, ACHIEVEMENT_PAN_MIN_Y,
    ACHIEVEMENT_REQUIRES_COLOR, ACHIEVEMENT_SPECIAL_LOCKED_TITLE_COLOR, ACHIEVEMENT_SPECIAL_TITLE_COLOR,
    ACHIEVEMENT_TAKEN_COLOR, ACHIEVEMENT_TOOLTIP_BG, AchievementDef, CONNECTOR_LOCKED_COLOR,
    CONNECTOR_UNLOCKABLE_COLOR, CONNECTOR_UNLOCKED_COLOR, ClientStatStore, DESC_GRAY, FONT_LINE_HEIGHT,
    UV_ACHIEVEMENT_ARROW_DOWN, UV_ACHIEVEMENT_ARROW_LEFT, UV_ACHIEVEMENT_ARROW_RIGHT, UV_ACHIEVEMENT_ARROW_UP,
    UV_ACHIEVEMENT_FRAME_NORMAL, UV_ACHIEVEMENT_FRAME_SPECIAL, UV_ACHIEVEMENT_WINDOW, VANILLA_189_ACHIEVEMENTS,
    WHITE, is_valid_resolution, push_achievement_icon_clipped, push_clipped_rect_f32,
    push_clipped_textured_rect_f32, push_downloading_stats_overlay, push_vanilla_button, strata_tile_color,
    wrap_text_lines,
};
use crate::components::point_in_rect;
use crate::i18n_bridge::{tr, tr_fmt};
use crate::quad::{UiDrawList, measure_unicode_text};
use crate::screens::{
    BUTTON_HEIGHT, SCREEN_BACKDROP_BOTTOM_COLOR, SCREEN_BACKDROP_COLOR, ScreenDrawBatches, ScreenTexture, SlotItem,
    mouse_to_gui, push_screen_text,
};
use crate::vanilla_hud::ScaledResolution;
use std::collections::HashMap;

/// Outcome returned by [`AchievementsScreenState`] mouse interaction handlers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AchievementsAction {
    None,
    /// User clicked the `"Done"` button (`id = 1`).
    CloseDone,
    /// User began panning the achievement tree viewport.
    StartedDrag,
}

/// Interactive state for vanilla Minecraft 1.8.9 `GuiAchievements`.
#[derive(Clone, Debug, PartialEq)]
pub struct AchievementsScreenState {
    /// Current horizontal pan offset in world-tree pixels (`field_146567_u`).
    pub drag_x: f64,
    /// Current vertical pan offset in world-tree pixels (`field_146566_v`).
    pub drag_y: f64,
    /// Previous tick horizontal pan offset (`field_146569_s`).
    pub prev_drag_x: f64,
    /// Previous tick vertical pan offset (`field_146568_t`).
    pub prev_drag_y: f64,
    /// Target horizontal pan offset (`field_146565_w`).
    pub target_x: f64,
    /// Target vertical pan offset (`field_146573_x`).
    pub target_y: f64,
    /// Zoom divisor (`field_146570_r`), clamped to `1.0..=2.0` (`1.0` = 100%, `2.0` = 50% zoomed out).
    pub zoom: f32,
    /// Whether the left mouse button is actively dragging the viewport.
    pub is_dragging: bool,
    /// Last scaled GUI mouse X during an active drag.
    pub last_mouse_x: i32,
    /// Last scaled GUI mouse Y during an active drag.
    pub last_mouse_y: i32,
    /// `true` while awaiting initial `S37PacketStatistics` (`GuiAchievements.loadingAchievements`).
    pub loading: bool,
    /// Key name substituted into `openInventory`'s description (default `"E"`).
    pub inventory_key_name: String,
    /// Seed used for deterministic underground strata tiling (mirrors player UUID hashCode).
    pub background_seed: u64,
}

impl Default for AchievementsScreenState {
    fn default() -> Self {
        Self::new()
    }
}

impl AchievementsScreenState {
    /// Creates an interactive `GuiAchievements` state centered on `openInventory` (`(-82, -70)`).
    pub fn new() -> Self {
        // Exact GuiAchievements.java:50-53:
        // openInventory is at (0, 0); short var3 = 141, var4 = 141;
        // x = 0 * 24 - 141 / 2 - 12 = -82; y = 0 * 24 - 141 / 2 = -70
        let init_x = (0 * ACHIEVEMENT_GRID_STRIDE - 141 / 2 - 12) as f64;
        let init_y = (0 * ACHIEVEMENT_GRID_STRIDE - 141 / 2) as f64;
        Self {
            drag_x: init_x,
            drag_y: init_y,
            prev_drag_x: init_x,
            prev_drag_y: init_y,
            target_x: init_x,
            target_y: init_y,
            zoom: 1.0,
            is_dragging: false,
            last_mouse_x: 0,
            last_mouse_y: 0,
            loading: false,
            inventory_key_name: "E".to_string(),
            background_seed: 0x5EED_189,
        }
    }

    /// Creates a `GuiAchievements` state in the initial loading state waiting for `S37PacketStatistics`.
    pub fn new_loading() -> Self {
        let mut s = Self::new();
        s.loading = true;
        s
    }

    /// Marks statistics loading complete (`IProgressMeter.doneLoading`).
    #[inline]
    pub fn done_loading(&mut self) {
        self.loading = false;
    }

    /// Clamps pan coordinates to exact vanilla 1.8.9 bounds (`GuiAchievements.java:138-152`).
    pub fn clamp_pan(&mut self) {
        let min_x = ACHIEVEMENT_PAN_MIN_X as f64;
        let min_y = ACHIEVEMENT_PAN_MIN_Y as f64;
        let max_x = (ACHIEVEMENT_PAN_MAX_X - 1) as f64;
        let max_y = (ACHIEVEMENT_PAN_MAX_Y - 1) as f64;
        for v in [&mut self.drag_x, &mut self.prev_drag_x, &mut self.target_x] {
            *v = if v.is_finite() { v.clamp(min_x, max_x) } else { -82.0 };
        }
        for v in [&mut self.drag_y, &mut self.prev_drag_y, &mut self.target_y] {
            *v = if v.is_finite() { v.clamp(min_y, max_y) } else { -70.0 };
        }
        if !self.zoom.is_finite() {
            self.zoom = 1.0;
        } else {
            self.zoom = self.zoom.clamp(1.0, 2.0);
        }
    }

    /// Advances smooth pan inertia by one client tick (`GuiAchievements.updateScreen`).
    pub fn tick(&mut self) {
        if self.loading {
            return;
        }
        self.prev_drag_x = self.drag_x;
        self.prev_drag_y = self.drag_y;
        let dx = self.target_x - self.drag_x;
        let dy = self.target_y - self.drag_y;
        if dx * dx + dy * dy < 4.0 {
            self.drag_x += dx;
            self.drag_y += dy;
        } else {
            self.drag_x += dx * 0.85;
            self.drag_y += dy * 0.85;
        }
        self.clamp_pan();
    }

    /// Handles mouse press in physical pixels (`button == 0` is left click).
    pub fn mouse_down(
        &mut self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        button: u8,
    ) -> AchievementsAction {
        if button != 0 || self.loading {
            return AchievementsAction::None;
        }
        let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px) else {
            return AchievementsAction::None;
        };

        let (bx, by, bw, bh) = achievements_done_button_rect(res);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            self.is_dragging = false;
            return AchievementsAction::CloseDone;
        }

        let (gui_left, gui_top) = achievements_window_origin(res);
        let drag_x0 = gui_left + ACHIEVEMENTS_DRAG_OFFSET_X;
        let drag_y0 = gui_top + ACHIEVEMENTS_CONTENT_OFFSET_Y;
        if point_in_rect(
            mouse_gui_x,
            mouse_gui_y,
            drag_x0,
            drag_y0,
            ACHIEVEMENTS_VIEWPORT_WIDTH,
            ACHIEVEMENTS_VIEWPORT_HEIGHT,
        ) {
            self.is_dragging = true;
            self.last_mouse_x = mouse_gui_x;
            self.last_mouse_y = mouse_gui_y;
            return AchievementsAction::StartedDrag;
        }

        AchievementsAction::None
    }

    /// Pans the achievement tree while the left mouse button is held (`GuiAchievements.java:104-111`).
    pub fn mouse_drag(&mut self, res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) {
        if !self.is_dragging || self.loading {
            return;
        }
        let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px) else {
            return;
        };
        let zoom = if self.zoom.is_finite() {
            self.zoom.clamp(1.0, 2.0) as f64
        } else {
            1.0
        };
        self.drag_x -= ((mouse_gui_x - self.last_mouse_x) as f64) * zoom;
        self.drag_y -= ((mouse_gui_y - self.last_mouse_y) as f64) * zoom;
        self.target_x = self.drag_x;
        self.prev_drag_x = self.drag_x;
        self.target_y = self.drag_y;
        self.prev_drag_y = self.drag_y;
        self.last_mouse_x = mouse_gui_x;
        self.last_mouse_y = mouse_gui_y;
        self.clamp_pan();
    }

    /// Ends an active viewport drag.
    #[inline]
    pub fn mouse_up(&mut self) {
        self.is_dragging = false;
    }

    /// Handles mouse wheel zoom (`wheel_delta < 0` zooms out, `> 0` zooms in by `0.25`,
    /// preserving viewport center identically to `GuiAchievements.java:117-136`).
    pub fn handle_mouse_wheel(&mut self, wheel_delta: f32) {
        if self.loading || !wheel_delta.is_finite() || wheel_delta == 0.0 {
            return;
        }
        let prev_zoom = if self.zoom.is_finite() {
            self.zoom.clamp(1.0, 2.0)
        } else {
            1.0
        };
        let mut next_zoom = prev_zoom;
        if wheel_delta < 0.0 {
            next_zoom += 0.25;
        } else {
            next_zoom -= 0.25;
        }
        next_zoom = next_zoom.clamp(1.0, 2.0);
        if (next_zoom - prev_zoom).abs() > f32::EPSILON {
            let old_w = prev_zoom * (ACHIEVEMENTS_WINDOW_WIDTH as f32);
            let old_h = prev_zoom * (ACHIEVEMENTS_WINDOW_HEIGHT as f32);
            let new_w = next_zoom * (ACHIEVEMENTS_WINDOW_WIDTH as f32);
            let new_h = next_zoom * (ACHIEVEMENTS_WINDOW_HEIGHT as f32);
            self.drag_x -= ((new_w - old_w) * 0.5) as f64;
            self.drag_y -= ((new_h - old_h) * 0.5) as f64;
            self.target_x = self.drag_x;
            self.prev_drag_x = self.drag_x;
            self.target_y = self.drag_y;
            self.prev_drag_y = self.drag_y;
            self.zoom = next_zoom;
            self.clamp_pan();
        }
    }

    /// Returns the achievement currently under the cursor, if visible inside the viewport.
    pub fn hovered_achievement(
        &self,
        res: ScaledResolution,
        stats: &ClientStatStore,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> Option<&'static AchievementDef> {
        if self.loading {
            return None;
        }
        let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
        let (gui_left, gui_top) = achievements_window_origin(res);
        let vp_x = gui_left + ACHIEVEMENTS_CONTENT_OFFSET_X;
        let vp_y = gui_top + ACHIEVEMENTS_CONTENT_OFFSET_Y;
        if !point_in_rect(
            mouse_gui_x,
            mouse_gui_y,
            vp_x,
            vp_y,
            ACHIEVEMENTS_VIEWPORT_WIDTH,
            ACHIEVEMENTS_VIEWPORT_HEIGHT,
        ) {
            return None;
        }

        let zoom = if self.zoom.is_finite() {
            self.zoom.clamp(1.0, 2.0)
        } else {
            1.0
        };
        let (pan_x, pan_y) = self.clamped_pan_ints(1.0);
        let rel_x = ((mouse_gui_x - vp_x) as f32) * zoom;
        let rel_y = ((mouse_gui_y - vp_y) as f32) * zoom;

        let mut hovered = None;
        for ach in &VANILLA_189_ACHIEVEMENTS {
            let node_x = (ach.col * ACHIEVEMENT_GRID_STRIDE - pan_x) as f32;
            let node_y = (ach.row * ACHIEVEMENT_GRID_STRIDE - pan_y) as f32;
            if node_x >= -24.0
                && node_y >= -24.0
                && node_x <= (ACHIEVEMENTS_VIEWPORT_WIDTH as f32) * zoom
                && node_y <= (ACHIEVEMENTS_VIEWPORT_HEIGHT as f32) * zoom
            {
                if stats.missing_parent_depth(ach.key) > 4 {
                    continue;
                }
                if rel_x >= node_x
                    && rel_x <= node_x + 22.0
                    && rel_y >= node_y
                    && rel_y <= node_y + 22.0
                {
                    hovered = Some(ach);
                }
            }
        }
        hovered
    }

    fn clamped_pan_ints(&self, partial_ticks: f32) -> (i32, i32) {
        let pt = if partial_ticks.is_finite() {
            partial_ticks.clamp(0.0, 1.0) as f64
        } else {
            1.0
        };
        let px = if self.prev_drag_x.is_finite() && self.drag_x.is_finite() {
            (self.prev_drag_x + (self.drag_x - self.prev_drag_x) * pt).floor() as i32
        } else {
            -82
        };
        let py = if self.prev_drag_y.is_finite() && self.drag_y.is_finite() {
            (self.prev_drag_y + (self.drag_y - self.prev_drag_y) * pt).floor() as i32
        } else {
            -70
        };
        (
            px.clamp(ACHIEVEMENT_PAN_MIN_X, ACHIEVEMENT_PAN_MAX_X - 1),
            py.clamp(ACHIEVEMENT_PAN_MIN_Y, ACHIEVEMENT_PAN_MAX_Y - 1),
        )
    }
}

/// Returns `(gui_left, gui_top)` for the centered 256×202 `GuiAchievements` window.
#[inline]
pub const fn achievements_window_origin(res: ScaledResolution) -> (i32, i32) {
    (
        (res.scaled_width as i32 - ACHIEVEMENTS_WINDOW_WIDTH) / 2,
        (res.scaled_height as i32 - ACHIEVEMENTS_WINDOW_HEIGHT) / 2,
    )
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for the `"Done"` button in `GuiAchievements`
/// (`GuiAchievements.java:60`: `(width / 2 + 24, height / 2 + 74, 80, 20)`).
#[inline]
pub const fn achievements_done_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    (
        (res.scaled_width as i32) / 2 + 24,
        (res.scaled_height as i32) / 2 + 74,
        80,
        BUTTON_HEIGHT,
    )
}

/// Builds the complete vanilla 1.8.9 `GuiAchievements` screen into [`ScreenDrawBatches`].
pub fn build_achievements_screen(
    res: ScaledResolution,
    state: &AchievementsScreenState,
    stats: &ClientStatStore,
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

    // 1. Default translucent dark backdrop (`GuiScreen.drawDefaultBackground`)
    out.batch_mut(ScreenTexture::Solid).push_gradient_rect(
        0.0,
        0.0,
        (gui_width as f32) * gui_scale,
        (gui_height as f32) * gui_scale,
        SCREEN_BACKDROP_COLOR,
        SCREEN_BACKDROP_BOTTOM_COLOR,
    );

    // Loading state (`GuiAchievements.java:84-93`)
    if state.loading {
        push_downloading_stats_overlay(&mut out, res, time_secs);
        out.prune_empty();
        return out;
    }

    let (gui_left, gui_top) = achievements_window_origin(res);
    let vp_x = gui_left + ACHIEVEMENTS_CONTENT_OFFSET_X;
    let vp_y = gui_top + ACHIEVEMENTS_CONTENT_OFFSET_Y;
    let vp_x1 = vp_x + ACHIEVEMENTS_VIEWPORT_WIDTH;
    let vp_y1 = vp_y + ACHIEVEMENTS_VIEWPORT_HEIGHT;
    let zoom = if state.zoom.is_finite() {
        state.zoom.clamp(1.0, 2.0)
    } else {
        1.0
    };
    let inv_zoom = 1.0 / zoom;
    let (pan_x, pan_y) = state.clamped_pan_ints(1.0);

    // 2. Deterministic underground strata background inside viewport (`GuiAchievements.java:226-269`)
    {
        let solid = out.batch_mut(ScreenTexture::Solid);
        let tile_x0 = (pan_x + 288) >> 4;
        let tile_y0 = (pan_y + 288) >> 4;
        let rem_x = (pan_x + 288).rem_euclid(16) as f32;
        let rem_y = (pan_y + 288).rem_euclid(16) as f32;
        let step = 16.0 * inv_zoom;

        let mut row_idx = 0i32;
        while ((row_idx as f32) * 16.0 - rem_y) * inv_zoom < (ACHIEVEMENTS_VIEWPORT_HEIGHT as f32) {
            let depth_shade = (0.6 - ((tile_y0 + row_idx) as f32) / 25.0 * 0.3).clamp(0.15, 0.85);
            let mut col_idx = 0i32;
            while ((col_idx as f32) * 16.0 - rem_x) * inv_zoom < (ACHIEVEMENTS_VIEWPORT_WIDTH as f32) {
                let gx = tile_x0 + col_idx;
                let gy = tile_y0 + row_idx;
                let tile_color = strata_tile_color(state.background_seed, gx, gy, depth_shade);
                let tx = (vp_x as f32) + ((col_idx as f32) * 16.0 - rem_x) * inv_zoom;
                let ty = (vp_y as f32) + ((row_idx as f32) * 16.0 - rem_y) * inv_zoom;
                push_clipped_rect_f32(
                    solid,
                    tx,
                    ty,
                    step + 0.5,
                    step + 0.5,
                    vp_x as f32,
                    vp_y as f32,
                    vp_x1 as f32,
                    vp_y1 as f32,
                    tile_color,
                    gui_scale,
                );
                col_idx += 1;
            }
            row_idx += 1;
        }
    }

    // 3. Orthogonal parent-child connector lines + arrowheads (`GuiAchievements.java:275-306`)
    {
        let mut conn_lines = UiDrawList::new();
        let mut ach_arrows = UiDrawList::new();
        for ach in &VANILLA_189_ACHIEVEMENTS {
            let Some(parent) = ach.parent_def() else {
                continue;
            };
            let depth = stats.missing_parent_depth(ach.key);
            if depth > 4 {
                continue;
            }
            let cx = (vp_x as f32) + ((ach.col * ACHIEVEMENT_GRID_STRIDE - pan_x + 11) as f32) * inv_zoom;
            let cy = (vp_y as f32) + ((ach.row * ACHIEVEMENT_GRID_STRIDE - pan_y + 11) as f32) * inv_zoom;
            let px = (vp_x as f32) + ((parent.col * ACHIEVEMENT_GRID_STRIDE - pan_x + 11) as f32) * inv_zoom;
            let py = (vp_y as f32) + ((parent.row * ACHIEVEMENT_GRID_STRIDE - pan_y + 11) as f32) * inv_zoom;

            let line_color = if stats.has_achievement_unlocked(ach.key) {
                CONNECTOR_UNLOCKED_COLOR
            } else if stats.can_unlock_achievement(ach.key) {
                CONNECTOR_UNLOCKABLE_COLOR
            } else {
                CONNECTOR_LOCKED_COLOR
            };

            let thickness = (2.0 * inv_zoom).max(1.0);
            // Horizontal segment from child X to parent X at child Y
            let hx0 = cx.min(px);
            let hw = (cx - px).abs().max(thickness);
            push_clipped_rect_f32(
                &mut conn_lines,
                hx0,
                cy - thickness * 0.5,
                hw,
                thickness,
                vp_x as f32,
                vp_y as f32,
                vp_x1 as f32,
                vp_y1 as f32,
                line_color,
                gui_scale,
            );
            // Vertical segment from child Y to parent Y at parent X
            let vy0 = cy.min(py);
            let vh = (cy - py).abs().max(thickness);
            push_clipped_rect_f32(
                &mut conn_lines,
                px - thickness * 0.5,
                vy0,
                thickness,
                vh,
                vp_x as f32,
                vp_y as f32,
                vp_x1 as f32,
                vp_y1 as f32,
                line_color,
                gui_scale,
            );

            // Directional arrowhead from `achievement_background.png` (`GuiAchievements.java:295-303`)
            if cx > px {
                push_clipped_textured_rect_f32(
                    &mut ach_arrows,
                    cx - 14.0 * inv_zoom,
                    cy - 5.5 * inv_zoom,
                    7.0 * inv_zoom,
                    11.0 * inv_zoom,
                    vp_x as f32,
                    vp_y as f32,
                    vp_x1 as f32,
                    vp_y1 as f32,
                    UV_ACHIEVEMENT_ARROW_RIGHT,
                    line_color,
                    gui_scale,
                );
            } else if cx < px {
                push_clipped_textured_rect_f32(
                    &mut ach_arrows,
                    cx + 7.0 * inv_zoom,
                    cy - 5.5 * inv_zoom,
                    7.0 * inv_zoom,
                    11.0 * inv_zoom,
                    vp_x as f32,
                    vp_y as f32,
                    vp_x1 as f32,
                    vp_y1 as f32,
                    UV_ACHIEVEMENT_ARROW_LEFT,
                    line_color,
                    gui_scale,
                );
            } else if cy > py {
                push_clipped_textured_rect_f32(
                    &mut ach_arrows,
                    cx - 5.5 * inv_zoom,
                    cy - 14.0 * inv_zoom,
                    11.0 * inv_zoom,
                    7.0 * inv_zoom,
                    vp_x as f32,
                    vp_y as f32,
                    vp_x1 as f32,
                    vp_y1 as f32,
                    UV_ACHIEVEMENT_ARROW_DOWN,
                    line_color,
                    gui_scale,
                );
            } else if cy < py {
                push_clipped_textured_rect_f32(
                    &mut ach_arrows,
                    cx - 5.5 * inv_zoom,
                    cy + 7.0 * inv_zoom,
                    11.0 * inv_zoom,
                    7.0 * inv_zoom,
                    vp_x as f32,
                    vp_y as f32,
                    vp_x1 as f32,
                    vp_y1 as f32,
                    UV_ACHIEVEMENT_ARROW_UP,
                    line_color,
                    gui_scale,
                );
            }
        }
        out.push(ScreenTexture::Solid, conn_lines);
        out.push(ScreenTexture::AchievementBackground, ach_arrows);
    }

    // 4. Achievement nodes (spiky golden special frames vs normal frames + icons)
    for ach in &VANILLA_189_ACHIEVEMENTS {
        let raw_x = ach.col * ACHIEVEMENT_GRID_STRIDE - pan_x;
        let raw_y = ach.row * ACHIEVEMENT_GRID_STRIDE - pan_y;
        if (raw_x as f32) < -24.0
            || (raw_y as f32) < -24.0
            || (raw_x as f32) > (ACHIEVEMENTS_VIEWPORT_WIDTH as f32) * zoom
            || (raw_y as f32) > (ACHIEVEMENTS_VIEWPORT_HEIGHT as f32) * zoom
        {
            continue;
        }
        let depth = stats.missing_parent_depth(ach.key);
        let unlocked = stats.has_achievement_unlocked(ach.key);
        let can_unlock = stats.can_unlock_achievement(ach.key);

        let frame_shade = if unlocked {
            0.75_f32
        } else if can_unlock {
            1.0_f32
        } else if depth < 3 {
            0.3_f32
        } else if depth == 3 {
            0.2_f32
        } else if depth == 4 {
            0.1_f32
        } else {
            continue;
        };

        let fx = (vp_x as f32) + ((raw_x - 2) as f32) * inv_zoom;
        let fy = (vp_y as f32) + ((raw_y - 2) as f32) * inv_zoom;
        let fw = 26.0 * inv_zoom;

        // Draw authentic vanilla achievement frame from `achievement_background.png` (clipped to viewport)
        {
            let frame_uv = if ach.is_special {
                UV_ACHIEVEMENT_FRAME_SPECIAL
            } else {
                UV_ACHIEVEMENT_FRAME_NORMAL
            };
            let frame_tint = if unlocked {
                [frame_shade, frame_shade * 0.92, frame_shade * 0.45, 1.0]
            } else {
                [frame_shade, frame_shade, frame_shade, 1.0]
            };
            push_clipped_textured_rect_f32(
                out.batch_mut(ScreenTexture::AchievementBackground),
                fx,
                fy,
                fw,
                fw,
                vp_x as f32,
                vp_y as f32,
                vp_x1 as f32,
                vp_y1 as f32,
                frame_uv,
                frame_tint,
                gui_scale,
            );
        }

        // Draw 16x16 icon inside node if its center is within viewport
        let ix = (vp_x as f32) + ((raw_x + 3) as f32) * inv_zoom;
        let iy = (vp_y as f32) + ((raw_y + 3) as f32) * inv_zoom;
        let icon_dim = 16.0 * inv_zoom;
        if ix + icon_dim > (vp_x as f32)
            && ix < (vp_x1 as f32)
            && iy + icon_dim > (vp_y as f32)
            && iy < (vp_y1 as f32)
        {
            let icon_tint = if can_unlock {
                WHITE
            } else {
                [0.1, 0.1, 0.1, 1.0]
            };
            push_achievement_icon_clipped(
                &mut out,
                ix,
                iy,
                icon_dim,
                vp_x as f32,
                vp_y as f32,
                vp_x1 as f32,
                vp_y1 as f32,
                gui_scale,
                ach,
                icon_overrides,
                icon_tint,
            );
        }
    }

    // 5. Outer 256×202 vanilla `achievement_background.png` window frame (`GuiAchievements.java:377`)
    out.batch_mut(ScreenTexture::AchievementBackground)
        .push_textured_rect(
            (gui_left as f32) * gui_scale,
            (gui_top as f32) * gui_scale,
            (ACHIEVEMENTS_WINDOW_WIDTH as f32) * gui_scale,
            (ACHIEVEMENTS_WINDOW_HEIGHT as f32) * gui_scale,
            UV_ACHIEVEMENT_WINDOW,
            WHITE,
        );

    // 6. `"Achievements"` window title (`GuiAchievements.java:191`)
    let window_title = tr("gui.achievements", "Achievements");
    push_screen_text(
        &mut out,
        ((gui_left + 15) as f32) * gui_scale,
        ((gui_top + 5) as f32) * gui_scale,
        gui_scale,
        &window_title,
        ACHIEVEMENTS_TITLE_COLOR,
        false,
    );

    // 7. `"Done"` button (`GuiAchievements.java:60`)
    let gui_mouse = mouse_to_gui(res, mouse_x_px, mouse_y_px);
    let (bx, by, bw, bh) = achievements_done_button_rect(res);
    let done_hovered =
        gui_mouse.is_some_and(|(mouse_gui_x, mouse_gui_y)| point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh));
    let done_label = tr("gui.done", "Done");
    push_vanilla_button(&mut out, bx, by, bw, bh, &done_label, true, done_hovered, gui_scale);

    // 8. Hover tooltip (`GuiAchievements.java:383-427`)
    if let Some((mouse_gui_x, mouse_gui_y)) = gui_mouse
        && let Some(hovered) = state.hovered_achievement(res, stats, mouse_x_px, mouse_y_px)
    {
        let depth = stats.missing_parent_depth(hovered.key);
        let can_unlock = stats.can_unlock_achievement(hovered.key);
        let unlocked = stats.has_achievement_unlocked(hovered.key);
        let hovered_title = tr(hovered.stat_id, hovered.title);

        let tip_x = mouse_gui_x + 12;
        let tip_y = mouse_gui_y - 4;
        let title_color = if can_unlock {
            if hovered.is_special {
                ACHIEVEMENT_SPECIAL_TITLE_COLOR
            } else {
                WHITE
            }
        } else if hovered.is_special {
            ACHIEVEMENT_SPECIAL_LOCKED_TITLE_COLOR
        } else {
            ACHIEVEMENT_NORMAL_LOCKED_TITLE_COLOR
        };

        if can_unlock {
            let desc_key = format!("{}.desc", hovered.stat_id);
            let desc_fallback = hovered.formatted_description(&state.inventory_key_name);
            let desc = if hovered.key == "openInventory" {
                let key = if state.inventory_key_name.is_empty() {
                    "E"
                } else {
                    state.inventory_key_name.as_str()
                };
                tr_fmt(&desc_key, &desc_fallback, &[key])
            } else {
                tr(&desc_key, &desc_fallback).into_owned()
            };
            let box_w = (measure_unicode_text(1.0, &hovered_title).ceil() as i32).max(120);
            let lines = wrap_text_lines(&desc, box_w);
            let mut body_h = (lines.len() as i32) * FONT_LINE_HEIGHT;
            if unlocked {
                body_h += 12;
            }
            out.batch_mut(ScreenTexture::Solid).push_rect(
                ((tip_x - 3) as f32) * gui_scale,
                ((tip_y - 3) as f32) * gui_scale,
                ((box_w + 6) as f32) * gui_scale,
                ((body_h + 18) as f32) * gui_scale,
                ACHIEVEMENT_TOOLTIP_BG,
            );
            push_screen_text(
                &mut out,
                (tip_x as f32) * gui_scale,
                (tip_y as f32) * gui_scale,
                gui_scale,
                &hovered_title,
                title_color,
                true,
            );
            for (i, line) in lines.iter().enumerate() {
                push_screen_text(
                    &mut out,
                    (tip_x as f32) * gui_scale,
                    ((tip_y + 12 + (i as i32) * FONT_LINE_HEIGHT) as f32) * gui_scale,
                    gui_scale,
                    line,
                    DESC_GRAY,
                    false,
                );
            }
            if unlocked {
                let taken_label = tr("achievement.taken", "Taken!");
                push_screen_text(
                    &mut out,
                    (tip_x as f32) * gui_scale,
                    ((tip_y + body_h + 4) as f32) * gui_scale,
                    gui_scale,
                    &taken_label,
                    ACHIEVEMENT_TAKEN_COLOR,
                    true,
                );
            }
        } else if depth <= 3 {
            let display_title = if depth == 3 {
                tr("achievement.unknown", "???")
            } else {
                hovered_title
            };
            let req_text = match hovered.parent_def() {
                Some(p) => {
                    let p_title = tr(p.stat_id, p.title);
                    tr_fmt("achievement.requires", "Requires '%1$s'", &[&p_title])
                }
                None => "Requires prerequisite".to_string(),
            };
            let box_w = (measure_unicode_text(1.0, &display_title).ceil() as i32).max(120);
            let lines = wrap_text_lines(&req_text, box_w);
            let body_h = (lines.len() as i32) * FONT_LINE_HEIGHT;
            out.batch_mut(ScreenTexture::Solid).push_rect(
                ((tip_x - 3) as f32) * gui_scale,
                ((tip_y - 3) as f32) * gui_scale,
                ((box_w + 6) as f32) * gui_scale,
                ((body_h + 18) as f32) * gui_scale,
                ACHIEVEMENT_TOOLTIP_BG,
            );
            push_screen_text(
                &mut out,
                (tip_x as f32) * gui_scale,
                (tip_y as f32) * gui_scale,
                gui_scale,
                &display_title,
                title_color,
                true,
            );
            for (i, line) in lines.iter().enumerate() {
                push_screen_text(
                    &mut out,
                    (tip_x as f32) * gui_scale,
                    ((tip_y + 12 + (i as i32) * FONT_LINE_HEIGHT) as f32) * gui_scale,
                    gui_scale,
                    line,
                    ACHIEVEMENT_REQUIRES_COLOR,
                    false,
                );
            }
        }
    }

    out.prune_empty();
    out
}
