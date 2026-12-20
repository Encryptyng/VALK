//! OptiFine / Iris compatible `Shaders` & `Shader Options` GUI screens styled 1:1 with
//! vanilla Minecraft 1.8.9 `GuiScreen` / `GuiSlot` (`options_background.png` + `widgets.png` +
//! `ascii.png` / Unicode font).

use crate::components::buttons::{button_text_color, button_uv};
use crate::components::point_in_rect;
use crate::components::background::{OPTIONS_BG_RECESSED_TINT, OPTIONS_BG_TINT};
use crate::debug_and_widgets::{
    SCROLLBAR_THUMB_BASE_COLOR, SCROLLBAR_THUMB_HIGHLIGHT_COLOR, SCROLLBAR_TRACK_COLOR,
    SLOT_SCROLLBAR_MIN_THUMB_HEIGHT, SLOT_SCROLLBAR_WIDTH, SLOT_SELECTION_BORDER_COLOR,
    SLOT_SELECTION_FILL_COLOR,
};
use crate::i18n_bridge::tr;
use crate::quad::{UiDrawList, measure_text};
use crate::screens::{
    BUTTON_HEIGHT, BUTTON_WIDTH,
    ScreenDrawBatches, ScreenTexture, 
    mouse_to_gui, push_screen_text,
};
use crate::vanilla_hud::ScaledResolution;

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const GRAY: [f32; 4] = [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const TRANSPARENT_BLACK: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

pub const SHADERS_LIST_TOP: i32 = 34;
pub const SHADERS_LIST_BOTTOM_MARGIN: i32 = 62;
pub const SHADERS_SLOT_HEIGHT: i32 = 20;
pub const SHADERS_LIST_WIDTH: i32 = 240;

pub const SHADER_OPTS_LIST_TOP: i32 = 54;
pub const SHADER_OPTS_LIST_BOTTOM_MARGIN: i32 = 36;
pub const SHADER_OPTS_ROW_HEIGHT: i32 = 24;
pub const SHADER_OPTS_BTN_WIDTH: i32 = 150;

/// Single discovered OptiFine / Iris shaderpack entry shown in the Shaders list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderPackUiItem {
    /// Stable filename/directory key persisted in `options.txt` (`shaderPack:<id>`).
    pub id: String,
    /// Display name shown in the list row.
    pub display_name: String,
    /// Short badge tag (`"ZIP"` or `"Folder"`).
    pub kind_tag: String,
}

/// Live state for the `Shaders` selection screen (`Video Settings -> Shaders...`).
#[derive(Clone, Debug, PartialEq)]
pub struct ShadersScreenState {
    pub packs: Vec<ShaderPackUiItem>,
    /// Currently active pack `id` (`None` = `(OFF)` vanilla 1.8.9).
    pub active_pack_id: Option<String>,
    /// Optional status subtitle shown under the screen title (compile ms, pass count, or `§c` error).
    pub status_line: String,
    /// Vertical scroll offset in scaled GUI pixels.
    pub scroll_offset: f32,
}

impl ShadersScreenState {
    pub fn new(
        packs: Vec<ShaderPackUiItem>,
        active_pack_id: Option<String>,
        status_line: String,
    ) -> Self {
        Self {
            packs,
            active_pack_id,
            status_line,
            scroll_offset: 0.0,
        }
    }

    pub fn scroll_by(&mut self, delta_px: f32, res: ScaledResolution) {
        let base = if self.scroll_offset.is_finite() {
            self.scroll_offset
        } else {
            0.0
        };
        let delta = if delta_px.is_finite() { delta_px } else { 0.0 };
        let max_s = shaders_list_max_scroll(res, self.packs.len()) as f32;
        self.scroll_offset = (base + delta).clamp(0.0, max_s);
    }
}

/// Interactive actions returned when clicking the `Shaders` screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShadersScreenAction {
    /// Select `(OFF)` (disable shaders, restore 1:1 zero-overhead vanilla).
    SelectOff,
    /// Select & live-compile the shaderpack at `packs[idx]`.
    SelectPack(usize),
    /// Open `.local/shaderpacks/` in the OS file manager.
    OpenFolder,
    /// Open `Shader Options...` for the currently active pack.
    OpenShaderOptions,
    /// Re-scan `shaderpacks/` folders and hot-reload the active shaderpack (`F3+R`).
    Reload,
    /// Save & return to Video Settings.
    Done,
}

/// Single configurable `#define` / `const` option inside `Shader Options...`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderOptionUiItem {
    pub name: String,
    pub display_name: String,
    pub is_bool: bool,
    pub default_value: String,
    pub current_value: String,
    pub allowed_values: Vec<String>,
}

impl ShaderOptionUiItem {
    /// Cycles this option to its next value (bool toggles `"true"`/`"false"`, enum/numeric wraps).
    pub fn cycle_next(&mut self) {
        if self.is_bool {
            let on = self.current_value.eq_ignore_ascii_case("true") || self.current_value == "1";
            self.current_value = if on {
                "false".to_string()
            } else {
                "true".to_string()
            };
            return;
        }
        if self.allowed_values.is_empty() {
            return;
        }
        let next_idx = self
            .allowed_values
            .iter()
            .position(|v| v == &self.current_value)
            .map(|i| (i + 1) % self.allowed_values.len())
            .unwrap_or(0);
        self.current_value = self.allowed_values[next_idx].clone();
    }

    pub fn formatted_label(&self) -> String {
        if self.is_bool {
            let on = self.current_value.eq_ignore_ascii_case("true") || self.current_value == "1";
            let state = if on { "§aON" } else { "§cOFF" };
            format!("{}: {}", self.display_name, state)
        } else {
            format!("{}: §e{}", self.display_name, self.current_value)
        }
    }
}

/// Single `shaders.properties` preset profile (`LOW`, `MEDIUM`, `HIGH`, `ULTRA`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderProfileUiItem {
    pub name: String,
    pub display_name: String,
    pub overrides: Vec<(String, String)>,
}

/// Live state for the `Shader Options` sub-screen.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderOptionsScreenState {
    pub pack_id: String,
    pub pack_display_name: String,
    pub profiles: Vec<ShaderProfileUiItem>,
    pub active_profile_index: Option<usize>,
    pub options: Vec<ShaderOptionUiItem>,
    pub dirty: bool,
    pub scroll_offset: f32,
}

impl ShaderOptionsScreenState {
    pub fn active_profile_label(&self) -> String {
        if self.profiles.is_empty() {
            return "Profile: Default".to_string();
        }
        match self.active_profile_index.and_then(|i| self.profiles.get(i)) {
            Some(p) => format!("Profile: §b{}", p.display_name),
            None => "Profile: §eCustom".to_string(),
        }
    }

    pub fn cycle_profile(&mut self) {
        if self.profiles.is_empty() {
            return;
        }
        let next = match self.active_profile_index {
            Some(i) => (i + 1) % self.profiles.len(),
            None => 0,
        };
        self.active_profile_index = Some(next);
        // Reset to defaults then apply profile overrides cleanly
        for opt in &mut self.options {
            opt.current_value = opt.default_value.clone();
        }
        if let Some(prof) = self.profiles.get(next) {
            for (k, v) in &prof.overrides {
                if let Some(opt) = self.options.iter_mut().find(|o| o.name == *k) {
                    opt.current_value = v.clone();
                }
            }
        }
        self.dirty = true;
    }

    pub fn reset_defaults(&mut self) {
        for opt in &mut self.options {
            opt.current_value = opt.default_value.clone();
        }
        self.active_profile_index = None;
        self.dirty = true;
    }

    pub fn scroll_by(&mut self, delta_px: f32, res: ScaledResolution) {
        let base = if self.scroll_offset.is_finite() {
            self.scroll_offset
        } else {
            0.0
        };
        let delta = if delta_px.is_finite() { delta_px } else { 0.0 };
        let max_s = shader_options_max_scroll(res, self.options.len()) as f32;
        self.scroll_offset = (base + delta).clamp(0.0, max_s);
    }
}

/// Interactive actions returned when clicking the `Shader Options` screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderOptionsAction {
    CycleProfile,
    ResetDefaults,
    CycleOption(usize),
    Done,
}

// ============================================================================
// Geometry helpers
// ============================================================================

#[inline]
pub const fn shaders_list_bounds(res: ScaledResolution) -> (i32, i32) {
    let gui_height = res.scaled_height as i32;
    let top = SHADERS_LIST_TOP;
    let bottom = if gui_height > SHADERS_LIST_TOP + SHADERS_LIST_BOTTOM_MARGIN {
        gui_height - SHADERS_LIST_BOTTOM_MARGIN
    } else {
        top
    };
    (top, bottom)
}

#[inline]
pub const fn shaders_list_max_scroll(res: ScaledResolution, pack_count: usize) -> i32 {
    let (top, bottom) = shaders_list_bounds(res);
    let total_rows = (pack_count as i32) + 1; // +1 for `(OFF)`
    let content_h = total_rows * SHADERS_SLOT_HEIGHT + 8;
    let visible_h = (bottom - top) - 4;
    let diff = content_h - visible_h;
    if diff > 0 { diff } else { 0 }
}

#[inline]
pub const fn shaders_footer_rects(
    res: ScaledResolution,
) -> (
    (i32, i32, i32, i32), // OpenFolder
    (i32, i32, i32, i32), // ShaderOptions
    (i32, i32, i32, i32), // Reload
    (i32, i32, i32, i32), // Done
) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let row1_y = gui_height - 54;
    let row2_y = gui_height - 28;
    (
        (gui_width / 2 - 155, row1_y, 114, BUTTON_HEIGHT),
        (gui_width / 2 - 36, row1_y, 118, BUTTON_HEIGHT),
        (gui_width / 2 + 87, row1_y, 68, BUTTON_HEIGHT),
        (gui_width / 2 - BUTTON_WIDTH / 2, row2_y, BUTTON_WIDTH, BUTTON_HEIGHT),
    )
}

#[inline]
pub const fn shader_options_bounds(res: ScaledResolution) -> (i32, i32) {
    let gui_height = res.scaled_height as i32;
    let top = SHADER_OPTS_LIST_TOP;
    let bottom = if gui_height > SHADER_OPTS_LIST_TOP + SHADER_OPTS_LIST_BOTTOM_MARGIN {
        gui_height - SHADER_OPTS_LIST_BOTTOM_MARGIN
    } else {
        top
    };
    (top, bottom)
}

#[inline]
pub const fn shader_options_max_scroll(res: ScaledResolution, opt_count: usize) -> i32 {
    let (top, bottom) = shader_options_bounds(res);
    let rows = (opt_count as i32 + 1) / 2;
    let content_h = rows * SHADER_OPTS_ROW_HEIGHT + 8;
    let visible_h = (bottom - top) - 4;
    let diff = content_h - visible_h;
    if diff > 0 { diff } else { 0 }
}

#[inline]
pub const fn shader_options_bar_rects(
    res: ScaledResolution,
) -> (
    (i32, i32, i32, i32), // Profile
    (i32, i32, i32, i32), // Reset
    (i32, i32, i32, i32), // Done
) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (
        (gui_width / 2 - 155, 26, 210, BUTTON_HEIGHT),
        (gui_width / 2 + 60, 26, 95, BUTTON_HEIGHT),
        (gui_width / 2 - BUTTON_WIDTH / 2, gui_height - 28, BUTTON_WIDTH, BUTTON_HEIGHT),
    )
}

#[inline]
fn clamped_scroll_i32(scroll: f32, max_scroll: i32) -> i32 {
    let finite_scroll = if scroll.is_finite() { scroll } else { 0.0 };
    (finite_scroll.round() as i32).clamp(0, max_scroll.max(0))
}

// ============================================================================
// Hit-testing
// ============================================================================

pub fn shaders_screen_click_at(
    res: ScaledResolution,
    state: &ShadersScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<ShadersScreenAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (r_folder, r_opts, r_reload, r_done) = shaders_footer_rects(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, r_done.0, r_done.1, r_done.2, r_done.3) {
        return Some(ShadersScreenAction::Done);
    }
    if point_in_rect(mouse_gui_x, mouse_gui_y, r_folder.0, r_folder.1, r_folder.2, r_folder.3) {
        return Some(ShadersScreenAction::OpenFolder);
    }
    if state.active_pack_id.is_some()
        && point_in_rect(mouse_gui_x, mouse_gui_y, r_opts.0, r_opts.1, r_opts.2, r_opts.3)
    {
        return Some(ShadersScreenAction::OpenShaderOptions);
    }
    if point_in_rect(mouse_gui_x, mouse_gui_y, r_reload.0, r_reload.1, r_reload.2, r_reload.3) {
        return Some(ShadersScreenAction::Reload);
    }

    let (top, bottom) = shaders_list_bounds(res);
    if mouse_gui_y < top || mouse_gui_y >= bottom {
        return None;
    }
    let gui_width = res.scaled_width as i32;
    let list_left = gui_width / 2 - SHADERS_LIST_WIDTH / 2;
    if mouse_gui_x < list_left || mouse_gui_x >= list_left + SHADERS_LIST_WIDTH {
        return None;
    }
    let scroll_px = clamped_scroll_i32(
        state.scroll_offset,
        shaders_list_max_scroll(res, state.packs.len()),
    );
    let rel_y = mouse_gui_y - (top + 4 - scroll_px);
    if rel_y < 0 {
        return None;
    }
    let row = (rel_y / SHADERS_SLOT_HEIGHT) as usize;
    if row == 0 {
        Some(ShadersScreenAction::SelectOff)
    } else if row - 1 < state.packs.len() {
        Some(ShadersScreenAction::SelectPack(row - 1))
    } else {
        None
    }
}

pub fn shader_options_click_at(
    res: ScaledResolution,
    state: &ShaderOptionsScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<ShaderOptionsAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (r_prof, r_reset, r_done) = shader_options_bar_rects(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, r_done.0, r_done.1, r_done.2, r_done.3) {
        return Some(ShaderOptionsAction::Done);
    }
    if !state.profiles.is_empty()
        && point_in_rect(mouse_gui_x, mouse_gui_y, r_prof.0, r_prof.1, r_prof.2, r_prof.3)
    {
        return Some(ShaderOptionsAction::CycleProfile);
    }
    if point_in_rect(mouse_gui_x, mouse_gui_y, r_reset.0, r_reset.1, r_reset.2, r_reset.3) {
        return Some(ShaderOptionsAction::ResetDefaults);
    }

    let (top, bottom) = shader_options_bounds(res);
    if mouse_gui_y < top || mouse_gui_y >= bottom {
        return None;
    }
    let gui_width = res.scaled_width as i32;
    let scroll_px = clamped_scroll_i32(
        state.scroll_offset,
        shader_options_max_scroll(res, state.options.len()),
    );
    for idx in 0..state.options.len() {
        let row = (idx / 2) as i32;
        let col = (idx % 2) as i32;
        let bx = gui_width / 2 - 155 + col * 160;
        let by = top + 4 - scroll_px + row * SHADER_OPTS_ROW_HEIGHT;
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, SHADER_OPTS_BTN_WIDTH, BUTTON_HEIGHT) {
            return Some(ShaderOptionsAction::CycleOption(idx));
        }
    }
    None
}

// ============================================================================
// Rendering helpers (100% vanilla textures: OptionsBackground + GuiWidgets + Font)
// ============================================================================

fn push_tiled_options_bg(
    draw: &mut UiDrawList,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    v_scroll_px: i32,
    tint: [f32; 4],
    gui_scale: f32,
) {
    if w <= 0 || h <= 0 {
        return;
    }
    let u1 = (w as f32) / 32.0;
    let v0 = ((y + v_scroll_px) as f32) / 32.0;
    let v1 = ((y + h + v_scroll_px) as f32) / 32.0;
    draw.push_textured_rect(
        (x as f32) * gui_scale,
        (y as f32) * gui_scale,
        (w as f32) * gui_scale,
        (h as f32) * gui_scale,
        [0.0, v0, u1, v1],
        tint,
    );
}

fn push_button_bg(
    draw: &mut UiDrawList,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    uv: [f32; 4],
    gui_scale: f32,
) {
    let half_w = w / 2;
    let right_w = w - half_w;
    let left_u1 = (half_w as f32) / 256.0;
    let right_u0 = (200.0 - (right_w as f32)) / 256.0;
    draw.push_textured_rect(
        (x as f32) * gui_scale,
        (y as f32) * gui_scale,
        (half_w as f32) * gui_scale,
        (h as f32) * gui_scale,
        [uv[0], uv[1], left_u1, uv[3]],
        WHITE,
    );
    draw.push_textured_rect(
        ((x + half_w) as f32) * gui_scale,
        (y as f32) * gui_scale,
        (right_w as f32) * gui_scale,
        (h as f32) * gui_scale,
        [right_u0, uv[1], uv[2], uv[3]],
        WHITE,
    );
}

fn push_button_with_label(
    out: &mut ScreenDrawBatches,
    rect: (i32, i32, i32, i32),
    label: &str,
    enabled: bool,
    mouse_gui: Option<(i32, i32)>,
    gui_scale: f32,
) {
    let (x, y, w, h) = rect;
    let hovered = enabled && mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, x, y, w, h));
    let uv = button_uv(enabled, hovered);
    let text_col = button_text_color(enabled, hovered);
    push_button_bg(out.batch_mut(ScreenTexture::GuiWidgets), x, y, w, h, uv, gui_scale);
    if crate::options_view::push_modern_label(out, [x, y, w, h], gui_scale, label, text_col) {
        return;
    }
    let tw = measure_text(1.0, label);
    let tx = (x as f32 + ((w as f32 - tw) * 0.5).floor()) * gui_scale;
    let ty = (y as f32 + ((h - 8) / 2) as f32) * gui_scale;
    push_screen_text(out, tx, ty, gui_scale, label, text_col, true);
}

#[allow(clippy::too_many_arguments)]
fn push_scroll_chrome(
    out: &mut ScreenDrawBatches,
    gui_width: i32,
    gui_height: i32,
    top: i32,
    bottom: i32,
    content_h: i32,
    scroll_px: i32,
    max_scroll: i32,
    scrollbar_x: i32,
    gui_scale: f32,
) {
    let mut caps = UiDrawList::new();
    push_tiled_options_bg(&mut caps, 0, 0, gui_width, top, 0, OPTIONS_BG_TINT, gui_scale);
    push_tiled_options_bg(&mut caps, 0, bottom, gui_width, gui_height - bottom, 0, OPTIONS_BG_TINT, gui_scale);
    out.push(ScreenTexture::OptionsBackground, caps);

    let mut solid = UiDrawList::new();
    solid.push_gradient_rect(
        0.0,
        (top as f32) * gui_scale,
        (gui_width as f32) * gui_scale,
        4.0 * gui_scale,
        BLACK,
        TRANSPARENT_BLACK,
    );
    solid.push_gradient_rect(
        0.0,
        ((bottom - 4) as f32) * gui_scale,
        (gui_width as f32) * gui_scale,
        4.0 * gui_scale,
        TRANSPARENT_BLACK,
        BLACK,
    );
    if max_scroll > 0 && bottom > top {
        let track_h = bottom - top;
        let thumb_h = ((track_h * track_h) / content_h.max(1))
            .clamp(SLOT_SCROLLBAR_MIN_THUMB_HEIGHT, track_h - 3);
        let thumb_y = top + ((scroll_px * (track_h - thumb_h)) / max_scroll).max(0);
        solid.push_rect(
            (scrollbar_x as f32) * gui_scale,
            (top as f32) * gui_scale,
            (SLOT_SCROLLBAR_WIDTH as f32) * gui_scale,
            (track_h as f32) * gui_scale,
            SCROLLBAR_TRACK_COLOR,
        );
        solid.push_rect(
            (scrollbar_x as f32) * gui_scale,
            (thumb_y as f32) * gui_scale,
            (SLOT_SCROLLBAR_WIDTH as f32) * gui_scale,
            (thumb_h as f32) * gui_scale,
            SCROLLBAR_THUMB_BASE_COLOR,
        );
        solid.push_rect(
            (scrollbar_x as f32) * gui_scale,
            (thumb_y as f32) * gui_scale,
            ((SLOT_SCROLLBAR_WIDTH - 1) as f32) * gui_scale,
            ((thumb_h - 1).max(1) as f32) * gui_scale,
            SCROLLBAR_THUMB_HIGHLIGHT_COLOR,
        );
    }
    out.push(ScreenTexture::Solid, solid);
}

/// Builds the complete `Shaders` pack selector screen (`Video Settings -> Shaders...`).
pub fn build_shaders_screen(
    res: ScaledResolution,
    state: &ShadersScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    let gui_scale = res.scale_factor as f32;
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);
    let (top, bottom) = shaders_list_bounds(res);
    let max_scroll = shaders_list_max_scroll(res, state.packs.len());
    let scroll_px = clamped_scroll_i32(state.scroll_offset, max_scroll);

    // 1. Recessed list background
    let mut list_bg = UiDrawList::new();
    push_tiled_options_bg(
        &mut list_bg,
        0,
        top,
        gui_width,
        bottom - top,
        scroll_px,
        OPTIONS_BG_RECESSED_TINT,
        gui_scale,
    );
    out.push(ScreenTexture::OptionsBackground, list_bg);

    // 2. Scrollable shaderpack rows (Row 0 = `(OFF)`, Rows 1.. = discovered `.zip`/folder packs)
    let list_left = gui_width / 2 - SHADERS_LIST_WIDTH / 2;
    let mut sel_solid = UiDrawList::new();
    let total_rows = state.packs.len() + 1;
    let mut row_texts: Vec<(i32, i32, String, [f32; 4])> = Vec::with_capacity(total_rows * 2);

    for row in 0..total_rows {
        let ry = top + 4 - scroll_px + (row as i32) * SHADERS_SLOT_HEIGHT;
        if ry + SHADERS_SLOT_HEIGHT <= top || ry >= bottom {
            continue;
        }
        let is_selected = if row == 0 {
            state.active_pack_id.is_none()
        } else {
            state.active_pack_id.as_deref() == Some(state.packs[row - 1].id.as_str())
        };
        let is_hovered = mouse_gui.is_some_and(|(mx, my)| {
            my >= top
                && my < bottom
                && point_in_rect(mx, my, list_left, ry, SHADERS_LIST_WIDTH, SHADERS_SLOT_HEIGHT)
        });
        if is_selected {
            sel_solid.push_rect(
                (list_left as f32) * gui_scale,
                (ry as f32) * gui_scale,
                (SHADERS_LIST_WIDTH as f32) * gui_scale,
                (SHADERS_SLOT_HEIGHT as f32) * gui_scale,
                SLOT_SELECTION_BORDER_COLOR,
            );
            sel_solid.push_rect(
                ((list_left + 1) as f32) * gui_scale,
                ((ry + 1) as f32) * gui_scale,
                ((SHADERS_LIST_WIDTH - 2) as f32) * gui_scale,
                ((SHADERS_SLOT_HEIGHT - 2) as f32) * gui_scale,
                SLOT_SELECTION_FILL_COLOR,
            );
        } else if is_hovered {
            sel_solid.push_rect(
                ((list_left + 1) as f32) * gui_scale,
                ((ry + 1) as f32) * gui_scale,
                ((SHADERS_LIST_WIDTH - 2) as f32) * gui_scale,
                ((SHADERS_SLOT_HEIGHT - 2) as f32) * gui_scale,
                [1.0, 1.0, 1.0, 0.08],
            );
        }

        if row == 0 {
            let label = if is_selected {
                "§a(OFF) §7- Vanilla 1.8.9 (Max FPS)"
            } else {
                "(OFF) - Vanilla 1.8.9 (Max FPS)"
            };
            row_texts.push((list_left + 6, ry + 6, label.to_string(), WHITE));
        } else {
            let item = &state.packs[row - 1];
            let label = if is_selected {
                format!("§a> {}", item.display_name)
            } else {
                item.display_name.clone()
            };
            row_texts.push((list_left + 6, ry + 6, label, WHITE));
            let tag_w = measure_text(1.0, &item.kind_tag) as i32;
            row_texts.push((
                list_left + SHADERS_LIST_WIDTH - tag_w - 6,
                ry + 6,
                item.kind_tag.clone(),
                GRAY,
            ));
        }
    }
    if !sel_solid.is_empty() {
        out.push(ScreenTexture::Solid, sel_solid);
    }
    for (tx, ty, txt, col) in row_texts {
        push_screen_text(&mut out, (tx as f32) * gui_scale, (ty as f32) * gui_scale, gui_scale, &txt, col, true);
    }

    // 3. Header/footer caps + shadows + scrollbar
    let content_h = (total_rows as i32) * SHADERS_SLOT_HEIGHT + 8;
    let scrollbar_x = gui_width / 2 + SHADERS_LIST_WIDTH / 2 + 6;
    push_scroll_chrome(
        &mut out,
        gui_width,
        gui_height,
        top,
        bottom,
        content_h,
        scroll_px,
        max_scroll,
        scrollbar_x,
        gui_scale,
    );

    // 4. Title & status subtitle
    let title = "Shaders (OptiFine / Iris Vulkan)";
    crate::components::text::push_centered_title_screen(&mut out, gui_width, 7, title, gui_scale);
    if !state.status_line.is_empty() {
        let sub_w = measure_text(1.0, &state.status_line);
        push_screen_text(
            &mut out,
            (((gui_width as f32) - sub_w) * 0.5).floor() * gui_scale,
            20.0 * gui_scale,
            gui_scale,
            &state.status_line,
            GRAY,
            true,
        );
    }

    // 5. Footer buttons
    let (r_folder, r_opts, r_reload, r_done) = shaders_footer_rects(res);
    push_button_with_label(&mut out, r_folder, "Shaders Folder", true, mouse_gui, gui_scale);
    push_button_with_label(
        &mut out,
        r_opts,
        "Shader Options...",
        state.active_pack_id.is_some(),
        mouse_gui,
        gui_scale,
    );
    push_button_with_label(&mut out, r_reload, "Reload", true, mouse_gui, gui_scale);
    let done_label = tr("gui.done", "Done");
    push_button_with_label(&mut out, r_done, &done_label, true, mouse_gui, gui_scale);
    out
}

/// Builds the `Shader Options...` screen for toggling/cycling discovered `#define`/`const` options.
pub fn build_shader_options_screen(
    res: ScaledResolution,
    state: &ShaderOptionsScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    let gui_scale = res.scale_factor as f32;
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);
    let (top, bottom) = shader_options_bounds(res);
    let max_scroll = shader_options_max_scroll(res, state.options.len());
    let scroll_px = clamped_scroll_i32(state.scroll_offset, max_scroll);

    // 1. Recessed list background
    let mut list_bg = UiDrawList::new();
    push_tiled_options_bg(
        &mut list_bg,
        0,
        top,
        gui_width,
        bottom - top,
        scroll_px,
        OPTIONS_BG_RECESSED_TINT,
        gui_scale,
    );
    out.push(ScreenTexture::OptionsBackground, list_bg);

    // 2. Scrollable 2-column shader options buttons
    for (idx, opt) in state.options.iter().enumerate() {
        let row = (idx / 2) as i32;
        let col = (idx % 2) as i32;
        let bx = gui_width / 2 - 155 + col * 160;
        let by = top + 4 - scroll_px + row * SHADER_OPTS_ROW_HEIGHT;
        if by + BUTTON_HEIGHT <= top || by >= bottom {
            continue;
        }
        let in_view = mouse_gui.filter(|&(_, my)| my >= top && my < bottom);
        let label = opt.formatted_label();
        push_button_with_label(
            &mut out,
            (bx, by, SHADER_OPTS_BTN_WIDTH, BUTTON_HEIGHT),
            &label,
            true,
            in_view,
            gui_scale,
        );
    }
    if state.options.is_empty() {
        let msg = "No configurable options found in this shaderpack.";
        let mw = measure_text(1.0, msg);
        push_screen_text(
            &mut out,
            (((gui_width as f32) - mw) * 0.5).floor() * gui_scale,
            ((top + bottom) / 2 - 4) as f32 * gui_scale,
            gui_scale,
            msg,
            GRAY,
            true,
        );
    }

    // 3. Header/footer caps + shadows + scrollbar
    let rows = (state.options.len() as i32 + 1) / 2;
    let content_h = rows * SHADER_OPTS_ROW_HEIGHT + 8;
    let scrollbar_x = gui_width / 2 + 162;
    push_scroll_chrome(
        &mut out,
        gui_width,
        gui_height,
        top,
        bottom,
        content_h,
        scroll_px,
        max_scroll,
        scrollbar_x,
        gui_scale,
    );

    // 4. Title + Top Profile/Reset bar + Done button
    let title = format!("Shader Options - {}", state.pack_display_name);
    crate::components::text::push_centered_title_screen(&mut out, gui_width, 8, &title, gui_scale);
    let (r_prof, r_reset, r_done) = shader_options_bar_rects(res);
    let prof_label = state.active_profile_label();
    push_button_with_label(
        &mut out,
        r_prof,
        &prof_label,
        !state.profiles.is_empty(),
        mouse_gui,
        gui_scale,
    );
    push_button_with_label(&mut out, r_reset, "Reset", true, mouse_gui, gui_scale);
    let done_label = tr("gui.done", "Done");
    push_button_with_label(&mut out, r_done, &done_label, true, mouse_gui, gui_scale);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaders_screen_renders_and_hit_tests_cleanly() {
        let res = ScaledResolution::new(1280, 720, 2, false);
        let state = ShadersScreenState::new(
            vec![ShaderPackUiItem {
                id: "ValkyriaOptiFine_Vibrant.zip".to_string(),
                display_name: "ValkyriaOptiFine_Vibrant.zip".to_string(),
                kind_tag: "ZIP".to_string(),
            }],
            Some("ValkyriaOptiFine_Vibrant.zip".to_string()),
            "Active: 12 passes (42 ms)".to_string(),
        );
        let batches = build_shaders_screen(res, &state, 640.0, 360.0);
        assert!(!batches.batches.is_empty());

        let gui_scale = res.scale_factor as f32;
        // Row 0 = (OFF)
        let off_y = (SHADERS_LIST_TOP + 10) as f32 * gui_scale;
        assert_eq!(
            shaders_screen_click_at(res, &state, (res.scaled_width as f32 * 0.5) * gui_scale, off_y),
            Some(ShadersScreenAction::SelectOff)
        );
        // Row 1 = pack 0
        let p0_y = (SHADERS_LIST_TOP + SHADERS_SLOT_HEIGHT + 10) as f32 * gui_scale;
        assert_eq!(
            shaders_screen_click_at(res, &state, (res.scaled_width as f32 * 0.5) * gui_scale, p0_y),
            Some(ShadersScreenAction::SelectPack(0))
        );
        // Footer buttons
        let (r_folder, r_opts, r_reload, r_done) = shaders_footer_rects(res);
        assert_eq!(
            shaders_screen_click_at(
                res,
                &state,
                (r_folder.0 + 10) as f32 * gui_scale,
                (r_folder.1 + 10) as f32 * gui_scale
            ),
            Some(ShadersScreenAction::OpenFolder)
        );
        assert_eq!(
            shaders_screen_click_at(
                res,
                &state,
                (r_opts.0 + 10) as f32 * gui_scale,
                (r_opts.1 + 10) as f32 * gui_scale
            ),
            Some(ShadersScreenAction::OpenShaderOptions)
        );
        assert_eq!(
            shaders_screen_click_at(
                res,
                &state,
                (r_reload.0 + 10) as f32 * gui_scale,
                (r_reload.1 + 10) as f32 * gui_scale
            ),
            Some(ShadersScreenAction::Reload)
        );
        assert_eq!(
            shaders_screen_click_at(
                res,
                &state,
                (r_done.0 + 10) as f32 * gui_scale,
                (r_done.1 + 10) as f32 * gui_scale
            ),
            Some(ShadersScreenAction::Done)
        );
    }

    #[test]
    fn shader_options_profiles_toggles_and_reset_work() {
        let res = ScaledResolution::new(1280, 720, 2, false);
        let mut state = ShaderOptionsScreenState {
            pack_id: "ValkyriaOptiFine_Vibrant.zip".to_string(),
            pack_display_name: "ValkyriaOptiFine_Vibrant.zip".to_string(),
            profiles: vec![
                ShaderProfileUiItem {
                    name: "LOW".to_string(),
                    display_name: "Low".to_string(),
                    overrides: vec![
                        ("SHADOW_RES".to_string(), "512".to_string()),
                        ("BLOOM_ENABLED".to_string(), "false".to_string()),
                    ],
                },
                ShaderProfileUiItem {
                    name: "ULTRA".to_string(),
                    display_name: "Ultra".to_string(),
                    overrides: vec![
                        ("SHADOW_RES".to_string(), "2048".to_string()),
                        ("BLOOM_ENABLED".to_string(), "true".to_string()),
                    ],
                },
            ],
            active_profile_index: None,
            options: vec![
                ShaderOptionUiItem {
                    name: "SHADOW_RES".to_string(),
                    display_name: "Shadow Resolution".to_string(),
                    is_bool: false,
                    default_value: "1024".to_string(),
                    current_value: "1024".to_string(),
                    allowed_values: vec!["512".into(), "1024".into(), "2048".into()],
                },
                ShaderOptionUiItem {
                    name: "BLOOM_ENABLED".to_string(),
                    display_name: "HDR Bloom".to_string(),
                    is_bool: true,
                    default_value: "true".to_string(),
                    current_value: "true".to_string(),
                    allowed_values: vec!["false".into(), "true".into()],
                },
            ],
            dirty: false,
            scroll_offset: 0.0,
        };
        let batches = build_shader_options_screen(res, &state, 640.0, 360.0);
        assert!(!batches.batches.is_empty());

        state.cycle_profile();
        assert_eq!(state.options[0].current_value, "512");
        assert_eq!(state.options[1].current_value, "false");
        state.options[0].cycle_next();
        assert_eq!(state.options[0].current_value, "1024");
        state.options[1].cycle_next();
        assert_eq!(state.options[1].current_value, "true");
        state.reset_defaults();
        assert_eq!(state.options[0].current_value, "1024");
        assert_eq!(state.options[1].current_value, "true");
    }
}
