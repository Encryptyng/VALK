//! 1-to-1 port of vanilla Minecraft 1.8.9 Achievements, Statistics & Toast UI:
//! - All 34 vanilla 1.8.9 achievements ([`AchievementDef`], [`VANILLA_189_ACHIEVEMENTS`]) matching
//!   `net.minecraft.stats.AchievementList` and `en_US.lang` (exact `(col, row)`, parent DAG,
//!   `is_special` spiky frame flags, icon `(item_id, damage)`, titles, and descriptions).
//! - Client-side stat & achievement store ([`ClientStatStore`]) ingesting `S37PacketStatistics`
//!   (`Vec<(String, i32)>`), mirroring `StatFileWriter`, `StatList`, `StatBase` formatters
//!   (ticks -> time, cm -> km/m/cm, damage tenths, US thousands counts), and detecting newly
//!   earned achievements to trigger [`AchievementToast`].
//! - Top-right slide-down achievement notification toast ([`AchievementToast`],
//!   [`build_achievement_toast`]) matching `GuiAchievement.updateAchievementWindow` (exact 3s
//!   quartic slide-in / hold / slide-out curve, yellow `"Achievement get!"` header, achievement
//!   title, and icon).
//! - Interactive pannable/zoomable `GuiAchievements` screen ([`AchievementsScreenState`],
//!   [`build_achievements_screen`]) with underground strata backdrop, orthogonal parent-child
//!   connector lines, spiky golden special frames vs normal frames, hover tooltips, and `"Done"`.
//! - Interactive 4-tab `GuiStats` screen ([`StatsScreenState`], [`StatsTab`],
//!   [`build_stats_screen`]) for `General`, `Blocks`, `Items`, and `Mobs` with scrollable
//!   [`crate::debug_and_widgets::GuiSlot`] lists, sortable block/item columns, hover tooltips, and `"Done"`.

use crate::components::buttons::{button_text_color, button_uv};
use std::collections::HashMap;

use crate::i18n_bridge::tr;
use crate::quad::{UiDrawList, measure_text, measure_unicode_text};
use crate::screens::{ScreenDrawBatches, ScreenTexture, SlotItem, push_screen_text};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};

// ============================================================================
// Exact Vanilla 1.8.9 Constants, UVs & Palette Colors
// ============================================================================

/// Total number of vanilla Minecraft 1.8.9 achievements (`AchievementList.achievementList.size()`).
pub const VANILLA_189_ACHIEVEMENT_COUNT: usize = 34;

/// Grid stride between achievement columns/rows in scaled GUI pixels (`GuiAchievements.java:26-29`).
pub const ACHIEVEMENT_GRID_STRIDE: i32 = 24;

/// Exact vanilla 1.8.9 `AchievementList` display bounds (`col in -4..=9`, `row in -5..=13`).
pub const ACHIEVEMENT_MIN_COL: i32 = -4;
pub const ACHIEVEMENT_MAX_COL: i32 = 9;
pub const ACHIEVEMENT_MIN_ROW: i32 = -5;
pub const ACHIEVEMENT_MAX_ROW: i32 = 13;

/// Exact vanilla 1.8.9 `GuiAchievements` pan clamp limits (`GuiAchievements.java:26-29`).
pub const ACHIEVEMENT_PAN_MIN_X: i32 = ACHIEVEMENT_MIN_COL * ACHIEVEMENT_GRID_STRIDE - 112; // -208
pub const ACHIEVEMENT_PAN_MIN_Y: i32 = ACHIEVEMENT_MIN_ROW * ACHIEVEMENT_GRID_STRIDE - 112; // -232
pub const ACHIEVEMENT_PAN_MAX_X: i32 = ACHIEVEMENT_MAX_COL * ACHIEVEMENT_GRID_STRIDE - 77; // 139
pub const ACHIEVEMENT_PAN_MAX_Y: i32 = ACHIEVEMENT_MAX_ROW * ACHIEVEMENT_GRID_STRIDE - 77; // 235

/// Exact vanilla 1.8.9 `GuiAchievements` outer frame dimensions (`256 × 202`).
pub const ACHIEVEMENTS_WINDOW_WIDTH: i32 = 256;
pub const ACHIEVEMENTS_WINDOW_HEIGHT: i32 = 202;
/// Inner pannable viewport dimensions inside `GuiAchievements` (`224 × 155`).
pub const ACHIEVEMENTS_VIEWPORT_WIDTH: i32 = 224;
pub const ACHIEVEMENTS_VIEWPORT_HEIGHT: i32 = 155;
/// Viewport offsets relative to `(gui_left, gui_top)` (`GuiAchievements.java:98-99, 215-216`).
pub const ACHIEVEMENTS_DRAG_OFFSET_X: i32 = 8;
pub const ACHIEVEMENTS_CONTENT_OFFSET_X: i32 = 16;
pub const ACHIEVEMENTS_CONTENT_OFFSET_Y: i32 = 17;

/// Exact vanilla `GuiAchievement` toast dimensions (`160 × 32`) & total duration (`3.0s`).
pub const TOAST_WIDTH: i32 = 160;
pub const TOAST_HEIGHT: i32 = 32;
/// Exact vertical slide travel distance in `GuiAchievement.java:95` (`0 - (int)(var3 * 36.0)`).
pub const TOAST_SLIDE_DISTANCE: f64 = 36.0;
/// Total notification window duration in seconds (`GuiAchievement.java:68`: `3000.0 ms`).
pub const TOAST_DURATION_SECS: f64 = 3.0;

/// Exact `textures/gui/achievement/achievement_background.png` (256×256) sprite UVs.
pub const UV_ACHIEVEMENT_WINDOW: [f32; 4] = sprite_uv(0, 0, 256, 202);
pub const UV_ACHIEVEMENT_FRAME_NORMAL: [f32; 4] = sprite_uv(0, 202, 26, 26);
pub const UV_ACHIEVEMENT_FRAME_SPECIAL: [f32; 4] = sprite_uv(26, 202, 26, 26);
pub const UV_ACHIEVEMENT_TOAST: [f32; 4] = sprite_uv(96, 202, 160, 32);
pub const UV_ACHIEVEMENT_ARROW_RIGHT: [f32; 4] = sprite_uv(114, 234, 7, 11);
pub const UV_ACHIEVEMENT_ARROW_LEFT: [f32; 4] = sprite_uv(107, 234, 7, 11);
pub const UV_ACHIEVEMENT_ARROW_DOWN: [f32; 4] = sprite_uv(96, 234, 11, 7);
pub const UV_ACHIEVEMENT_ARROW_UP: [f32; 4] = sprite_uv(96, 241, 11, 7);

/// Exact `textures/gui/container/stats_icons.png` (128×128, `0.0078125 = 1/128`) sprite UVs.
pub const STATS_ICONS_SHEET_SIZE: f32 = 128.0;

#[inline]
const fn stats_icon_uv(u: u32, v: u32, w: u32, h: u32) -> [f32; 4] {
    let inv = 1.0 / STATS_ICONS_SHEET_SIZE;
    [
        (u as f32) * inv,
        (v as f32) * inv,
        ((u + w) as f32) * inv,
        ((v + h) as f32) * inv,
    ]
}

pub const UV_STAT_SLOT_BG: [f32; 4] = stats_icon_uv(0, 0, 18, 18);
pub const UV_STAT_HEADER_UNPRESSED: [f32; 4] = stats_icon_uv(0, 18, 18, 18);
pub const UV_STAT_SORT_DESC: [f32; 4] = stats_icon_uv(18, 0, 18, 18);
pub const UV_STAT_SORT_ASC: [f32; 4] = stats_icon_uv(36, 0, 18, 18);
pub const UV_STAT_ICON_CRAFTED: [f32; 4] = stats_icon_uv(18, 18, 18, 18);
pub const UV_STAT_ICON_USED: [f32; 4] = stats_icon_uv(36, 18, 18, 18);
pub const UV_STAT_ICON_MINED: [f32; 4] = stats_icon_uv(54, 18, 18, 18);
pub const UV_STAT_ICON_DEPLETED: [f32; 4] = stats_icon_uv(72, 18, 18, 18);

/// Exact vanilla `IProgressMeter.lanSearchStates` loading spinner frames.
pub const LOADING_SPINNER_FRAMES: [&str; 4] = ["O o o", "o O o", "o o O", "o O o"];

/// Exact vanilla toast header yellow (`-256` = `0xFFFFFF00`, `GuiAchievement.java:104`).
pub const TOAST_HEADER_YELLOW: [f32; 4] = [1.0, 1.0, 0.0, 1.0];
/// Exact vanilla unlocked connector line gray (`-6250336` = `#A0A0A0`, `GuiAchievements.java:288`).
pub const CONNECTOR_UNLOCKED_COLOR: [f32; 4] = [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0, 1.0];
/// Exact vanilla unlockable connector line green (`-16711936` = `#00FF00`, `GuiAchievements.java:290`).
pub const CONNECTOR_UNLOCKABLE_COLOR: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
/// Exact vanilla locked connector line black (`-16777216` = `#000000`, `GuiAchievements.java:286`).
pub const CONNECTOR_LOCKED_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// Exact vanilla achievement tooltip backdrop (`-1073741824` = `0xC0000000`, `GuiAchievements.java:396`).
pub const ACHIEVEMENT_TOOLTIP_BG: [f32; 4] = [0.0, 0.0, 0.0, 192.0 / 255.0];
/// Exact vanilla achievement `"Taken!"` lavender-blue (`-7302913` = `#9090FF`, `GuiAchievements.java:399`).
pub const ACHIEVEMENT_TAKEN_COLOR: [f32; 4] = [144.0 / 255.0, 144.0 / 255.0, 1.0, 1.0];
/// Exact vanilla achievement `"Requires ..."` muted red (`-9416624` = `#705050`, `GuiAchievements.java:407`).
pub const ACHIEVEMENT_REQUIRES_COLOR: [f32; 4] = [112.0 / 255.0, 80.0 / 255.0, 80.0 / 255.0, 1.0];
/// Exact vanilla special achievement tooltip title yellow (`-128` = `#FFFF80`, `GuiAchievements.java:424`).
pub const ACHIEVEMENT_SPECIAL_TITLE_COLOR: [f32; 4] = [1.0, 1.0, 128.0 / 255.0, 1.0];
/// Exact vanilla locked special achievement tooltip title (`-8355776` = `#808040`).
pub const ACHIEVEMENT_SPECIAL_LOCKED_TITLE_COLOR: [f32; 4] =
    [128.0 / 255.0, 128.0 / 255.0, 64.0 / 255.0, 1.0];
/// Exact vanilla locked normal achievement tooltip title (`-8355712` = `#808080`).
pub const ACHIEVEMENT_NORMAL_LOCKED_TITLE_COLOR: [f32; 4] =
    [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0];
/// Exact vanilla `GuiAchievements` window title dark gray (`4210752` = `#404040`).
pub const ACHIEVEMENTS_TITLE_COLOR: [f32; 4] = [64.0 / 255.0, 64.0 / 255.0, 64.0 / 255.0, 1.0];
/// Exact vanilla `GuiStats` odd-row light gray (`9474192` = `#909090`).
pub const STATS_ROW_ALT_COLOR: [f32; 4] = [144.0 / 255.0, 144.0 / 255.0, 144.0 / 255.0, 1.0];
/// Exact vanilla `GuiStats` mob zero-count dark gray (`6316128` = `#606060`).
pub const STATS_MOB_ZERO_COLOR: [f32; 4] = [96.0 / 255.0, 96.0 / 255.0, 96.0 / 255.0, 1.0];

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const DESC_GRAY: [f32; 4] = [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0, 1.0];
const FONT_LINE_HEIGHT: i32 = 9;

mod catalog;
pub use catalog::*;
mod stat_store;
pub use stat_store::*;
mod toast;
pub use toast::*;
mod achievements;
pub use achievements::*;
mod stats;
pub use stats::*;

// ============================================================================
// Internal Geometry & Formatting Helpers
// ============================================================================

#[inline]
fn is_valid_resolution(res: ScaledResolution) -> bool {
    res.display_width > 0
        && res.display_height > 0
        && res.scaled_width > 0
        && res.scaled_height > 0
        && res.scale_factor > 0
}

/// Renders a two-slice vanilla `widgets.png` button (`GuiButton.drawButton`).
#[allow(clippy::too_many_arguments)]
fn push_vanilla_button(
    out: &mut ScreenDrawBatches,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    label: &str,
    enabled: bool,
    hovered: bool,
    gui_scale: f32,
) {
    let uv = button_uv(enabled, hovered);
    let text_color = button_text_color(enabled, hovered);

    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    let left_w = width / 2;
    let right_w = width - left_w;
    let v_px = if !enabled {
        46u32
    } else if hovered {
        86u32
    } else {
        66u32
    };
    if width == 200 {
        widgets.push_textured_rect(
            (x as f32) * gui_scale,
            (y as f32) * gui_scale,
            (width as f32) * gui_scale,
            (height as f32) * gui_scale,
            uv,
            WHITE,
        );
    } else {
        let uv_left = sprite_uv(0, v_px, left_w as u32, height as u32);
        let uv_right = sprite_uv((200 - right_w) as u32, v_px, right_w as u32, height as u32);
        widgets.push_textured_rect(
            (x as f32) * gui_scale,
            (y as f32) * gui_scale,
            (left_w as f32) * gui_scale,
            (height as f32) * gui_scale,
            uv_left,
            WHITE,
        );
        widgets.push_textured_rect(
            ((x + left_w) as f32) * gui_scale,
            (y as f32) * gui_scale,
            (right_w as f32) * gui_scale,
            (height as f32) * gui_scale,
            uv_right,
            WHITE,
        );
    }

    let text_w = measure_unicode_text(1.0, label);
    push_screen_text(
        out,
        (((x as f32) + ((width as f32) - text_w) * 0.5) * gui_scale).floor(),
        (((y + (height - 8) / 2) as f32) * gui_scale).floor(),
        gui_scale,
        label,
        text_color,
        true,
    );
}

fn push_downloading_stats_overlay(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    time_secs: f64,
) {
    let gui_scale = res.scale_factor as f32;
    let gui_width = res.scaled_width as f32;
    let gui_height = res.scaled_height as f32;
    let msg = tr(
        "multiplayer.downloadingStats",
        "Downloading statistics & achievements...",
    );
    let frame_idx = if time_secs.is_finite() {
        (((time_secs.abs() * 1000.0) as u64) / 150) as usize % LOADING_SPINNER_FRAMES.len()
    } else {
        0
    };
    let spinner = LOADING_SPINNER_FRAMES[frame_idx];

    let msg_w = measure_unicode_text(1.0, &msg);
    let sp_w = measure_unicode_text(1.0, spinner);
    push_screen_text(
        out,
        (gui_width - msg_w) * 0.5 * gui_scale,
        (gui_height * 0.5) * gui_scale,
        gui_scale,
        &msg,
        WHITE,
        true,
    );
    push_screen_text(
        out,
        (gui_width - sp_w) * 0.5 * gui_scale,
        (gui_height * 0.5 + (FONT_LINE_HEIGHT * 2) as f32) * gui_scale,
        gui_scale,
        spinner,
        WHITE,
        true,
    );
}

fn push_right_aligned_stat_cell(
    font: &mut UiDrawList,
    right_x: i32,
    y: i32,
    value: i32,
    color: [f32; 4],
    gui_scale: f32,
) {
    let text = if value > 0 {
        format_integer_us(value)
    } else {
        "-".to_string()
    };
    let tw = measure_text(1.0, &text);
    font.push_text(((right_x as f32) - tw) * gui_scale, (y as f32) * gui_scale, gui_scale, &text, color, true);
}

fn push_stat_item_box(
    out: &mut ScreenDrawBatches,
    x: i32,
    y: i32,
    gui_scale: f32,
    item_id: u16,
    icon_overrides: &HashMap<(u16, u16), SlotItem>,
) {
    // Authentic `stats_icons.png` 18×18 item slot frame (`0, 0, 18, 18`)
    out.batch_mut(ScreenTexture::StatsIcons).push_textured_rect(
        ((x + 1) as f32) * gui_scale,
        ((y + 1) as f32) * gui_scale,
        18.0 * gui_scale,
        18.0 * gui_scale,
        UV_STAT_SLOT_BG,
        WHITE,
    );

    if let Some(slot) = icon_overrides.get(&(item_id, 0))
        && let Some(uv) = slot.uv
    {
        let batch = out.batch_mut(slot.atlas.screen_texture());
        batch.push_textured_rect(
            ((x + 2) as f32) * gui_scale,
            ((y + 2) as f32) * gui_scale,
            16.0 * gui_scale,
            16.0 * gui_scale,
            uv,
            slot.color,
        );
        if let Some(ouv) = slot.overlay_uv {
            batch.push_textured_rect(
                ((x + 2) as f32) * gui_scale,
                ((y + 2) as f32) * gui_scale,
                16.0 * gui_scale,
                16.0 * gui_scale,
                ouv,
                slot.overlay_color,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_achievement_icon(
    out: &mut ScreenDrawBatches,
    x: i32,
    y: i32,
    size: f32,
    gui_scale: f32,
    achievement: &AchievementDef,
    icon_overrides: &HashMap<(u16, u16), SlotItem>,
    tint: [f32; 4],
) {
    if let Some(slot) = icon_overrides.get(&achievement.icon)
        && let Some(uv) = slot.uv
    {
        let batch = out.batch_mut(slot.atlas.screen_texture());
        batch.push_textured_rect(
            (x as f32) * gui_scale,
            (y as f32) * gui_scale,
            size * gui_scale,
            size * gui_scale,
            uv,
            mul_rgba(slot.color, tint),
        );
        if let Some(ouv) = slot.overlay_uv {
            batch.push_textured_rect(
                (x as f32) * gui_scale,
                (y as f32) * gui_scale,
                size * gui_scale,
                size * gui_scale,
                ouv,
                mul_rgba(slot.overlay_color, tint),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_achievement_icon_clipped(
    out: &mut ScreenDrawBatches,
    x: f32,
    y: f32,
    size: f32,
    clip_x0: f32,
    clip_y0: f32,
    clip_x1: f32,
    clip_y1: f32,
    gui_scale: f32,
    achievement: &AchievementDef,
    icon_overrides: &HashMap<(u16, u16), SlotItem>,
    tint: [f32; 4],
) {
    if let Some(slot) = icon_overrides.get(&achievement.icon)
        && let Some(uv) = slot.uv
    {
        let rx0 = x.max(clip_x0);
        let ry0 = y.max(clip_y0);
        let rx1 = (x + size).min(clip_x1);
        let ry1 = (y + size).min(clip_y1);
        if rx1 > rx0 && ry1 > ry0 && size > 0.0 {
            let batch = out.batch_mut(slot.atlas.screen_texture());
            let u0 = uv[0] + (uv[2] - uv[0]) * ((rx0 - x) / size);
            let v0 = uv[1] + (uv[3] - uv[1]) * ((ry0 - y) / size);
            let u1 = uv[0] + (uv[2] - uv[0]) * ((rx1 - x) / size);
            let v1 = uv[1] + (uv[3] - uv[1]) * ((ry1 - y) / size);
            batch.push_textured_rect(
                rx0 * gui_scale,
                ry0 * gui_scale,
                (rx1 - rx0) * gui_scale,
                (ry1 - ry0) * gui_scale,
                [u0, v0, u1, v1],
                mul_rgba(slot.color, tint),
            );
            if let Some(ouv) = slot.overlay_uv {
                let ou0 = ouv[0] + (ouv[2] - ouv[0]) * ((rx0 - x) / size);
                let ov0 = ouv[1] + (ouv[3] - ouv[1]) * ((ry0 - y) / size);
                let ou1 = ouv[0] + (ouv[2] - ouv[0]) * ((rx1 - x) / size);
                let ov1 = ouv[1] + (ouv[3] - ouv[1]) * ((ry1 - y) / size);
                batch.push_textured_rect(
                    rx0 * gui_scale,
                    ry0 * gui_scale,
                    (rx1 - rx0) * gui_scale,
                    (ry1 - ry0) * gui_scale,
                    [ou0, ov0, ou1, ov1],
                    mul_rgba(slot.overlay_color, tint),
                );
            }
        }
    }
}

/// Emits a viewport-clipped textured quad with proportionally clipped UV coordinates.
#[allow(clippy::too_many_arguments)]
fn push_clipped_textured_rect_f32(
    list: &mut UiDrawList,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    clip_x0: f32,
    clip_y0: f32,
    clip_x1: f32,
    clip_y1: f32,
    uv: [f32; 4],
    color: [f32; 4],
    gui_scale: f32,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let rx0 = x.max(clip_x0);
    let ry0 = y.max(clip_y0);
    let rx1 = (x + w).min(clip_x1);
    let ry1 = (y + h).min(clip_y1);
    if rx1 > rx0 && ry1 > ry0 {
        let u0 = uv[0] + (uv[2] - uv[0]) * ((rx0 - x) / w);
        let v0 = uv[1] + (uv[3] - uv[1]) * ((ry0 - y) / h);
        let u1 = uv[0] + (uv[2] - uv[0]) * ((rx1 - x) / w);
        let v1 = uv[1] + (uv[3] - uv[1]) * ((ry1 - y) / h);
        list.push_textured_rect(
            rx0 * gui_scale,
            ry0 * gui_scale,
            (rx1 - rx0) * gui_scale,
            (ry1 - ry0) * gui_scale,
            [u0, v0, u1, v1],
            color,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_clipped_rect_f32(
    solid: &mut UiDrawList,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    clip_x0: f32,
    clip_y0: f32,
    clip_x1: f32,
    clip_y1: f32,
    color: [f32; 4],
    gui_scale: f32,
) {
    let rx0 = x.max(clip_x0);
    let ry0 = y.max(clip_y0);
    let rx1 = (x + w).min(clip_x1);
    let ry1 = (y + h).min(clip_y1);
    if rx1 > rx0 && ry1 > ry0 {
        solid.push_rect(rx0 * gui_scale, ry0 * gui_scale, (rx1 - rx0) * gui_scale, (ry1 - ry0) * gui_scale, color);
    }
}

/// Deterministic underground strata tile color matching `GuiAchievements.java:244-265`.
fn strata_tile_color(seed: u64, gx: i32, gy: i32, shade: f32) -> [f32; 4] {
    let mut h = seed
        .wrapping_add(gx as u64)
        .wrapping_add((gy as u64).wrapping_mul(16));
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^= h >> 33;

    let bound = (1 + gy).max(1) as u64;
    let roll = ((h % bound) as i32) + gy / 2;
    let base: [f32; 3] = if roll > 37 || gy == 35 {
        [0.24, 0.24, 0.25] // Bedrock
    } else if roll == 22 {
        if (h >> 16) & 1 == 0 {
            [0.34, 0.56, 0.58] // Diamond Ore
        } else {
            [0.54, 0.30, 0.30] // Redstone Ore
        }
    } else if roll == 10 {
        [0.54, 0.48, 0.43] // Iron Ore
    } else if roll == 8 {
        [0.36, 0.36, 0.37] // Coal Ore
    } else if roll > 4 {
        [0.46, 0.46, 0.47] // Stone
    } else if roll > 0 {
        [0.48, 0.35, 0.24] // Dirt
    } else {
        [0.74, 0.70, 0.52] // Sand
    };
    let jitter = 0.94 + (((h >> 24) & 0xF) as f32) * (0.12 / 15.0);
    [
        (base[0] * shade * jitter).clamp(0.0, 1.0),
        (base[1] * shade * jitter).clamp(0.0, 1.0),
        (base[2] * shade * jitter).clamp(0.0, 1.0),
        1.0,
    ]
}

#[inline]
fn mul_rgba(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

fn wrap_text_lines(text: &str, max_width_px: i32) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let limit = (max_width_px.max(24)) as f32;
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if !current.is_empty() && measure_text(1.0, &candidate) > limit {
            lines.push(current);
            current = word.to_string();
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

#[cfg(test)]
mod tests;
