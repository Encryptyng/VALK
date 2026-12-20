//! Vanilla 1.8.9 F3 Debug Screen (`GuiOverlayDebug`)

use super::sanitize_f64;
use crate::vanilla_hud::ScaledResolution;
#[cfg(test)]
use super::{DEBUG_LINE_HEIGHT, F3_LINE_BG_COLOR, F3_TEXT_COLOR};
#[cfg(test)]
use crate::{
    components::{is_valid_resolution, push_scaled_rect},
    quad::{UiDrawList, measure_text},
    screens::{ScreenDrawBatches, ScreenTexture},
};

/// Targeted block details displayed in the F3 debug screen (left `Looking at:` + right state block).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TargetedBlockInfo {
    /// World coordinates `(x, y, z)` of the raycast-targeted block.
    pub coords: [i32; 3],
    /// Namespaced block identifier (e.g. `"minecraft:grass"` or `"minecraft:oak_stairs"`).
    pub name: String,
    /// Block state key/value properties (e.g. `("facing", "north")`, `("snowy", "false")`).
    pub properties: Vec<(String, String)>,
}

impl TargetedBlockInfo {
    /// Creates a targeted block snapshot with optional block state properties.
    pub fn new(
        coords: [i32; 3],
        name: impl Into<String>,
        properties: Vec<(String, String)>,
    ) -> Self {
        Self {
            coords,
            name: name.into(),
            properties,
        }
    }
}

/// Complete telemetry snapshot rendered by the vanilla 1.8.9 F3 Debug Overlay (`GuiOverlayDebug`).
#[derive(Clone, Debug, PartialEq)]
pub struct DebugOverlayState {
    /// Version banner on line 0 (e.g. `"Minecraft 1.8.9 (1.8.9/Muninn)"`).
    pub version: String,
    /// Smoothed frames per second.
    pub fps: u32,
    /// Chunk rebuilds/updates per second.
    pub chunk_updates: u32,
    /// FPS cap label shown after `T:` (e.g. `"inf"`, `"120"`, `"vsync"`).
    pub fps_limit_label: String,
    /// Number of currently visible/rendered chunk sections (`C: visible/total`).
    pub visible_chunks: u32,
    /// Total loaded/allocated chunk sections (`C: visible/total`).
    pub total_chunks: u32,
    /// Current client render distance in chunks (`D:`).
    pub render_distance: u8,
    /// Number of currently rendered entities (`E: rendered/total`).
    pub rendered_entities: u32,
    /// Total loaded entities in the client world.
    pub total_entities: u32,
    /// Exact player world coordinates `(x, y, z)`.
    pub player_pos: [f64; 3],
    /// Integer block coordinates `(bx, by, bz)` containing the player's feet.
    pub block_pos: [i32; 3],
    /// Chunk section coordinates `(cx, cy, cz)`.
    pub chunk_pos: [i32; 3],
    /// Local coordinates `(lx, ly, lz)` within the 16×16×16 chunk section (`0..=15`).
    pub chunk_local_pos: [i32; 3],
    /// Player yaw in degrees (vanilla convention: `0 = +Z South`, `90 = -X West`, `±180 = -Z North`, `-90 = +X East`).
    pub yaw: f32,
    /// Player pitch in degrees (`-90.0..=90.0`).
    pub pitch: f32,
    /// Current biome display name (e.g. `"Plains"`).
    pub biome: String,
    /// Combined client light level (`0..=15`).
    pub light_total: u8,
    /// Client sky light level (`0..=15`).
    pub light_sky: u8,
    /// Client block light level (`0..=15`).
    pub light_block: u8,
    /// Local regional difficulty (`0.00..=6.75`).
    pub local_difficulty: f32,
    /// World elapsed day count (`world_time / 24000`).
    pub day_count: u64,
    /// Block currently targeted by the player's crosshair raycast, if any.
    pub targeted_block: Option<TargetedBlockInfo>,
    /// Operating system description (right column).
    pub os_info: String,
    /// CPU description (right column).
    pub cpu_info: String,
    /// Used RAM in MiB.
    pub ram_used_mb: u64,
    /// Physical system memory in MiB, used when no game limit is active.
    pub ram_total_mb: u64,
    /// Enforced game working-set ceiling in MiB.
    pub ram_limit_mb: Option<u64>,
    /// GPU adapter name (e.g. `"NVIDIA GeForce RTX 4080"`).
    pub gpu_adapter: String,
    /// GPU graphics backend (e.g. `"Vulkan"`, `"DX12"`, `"Metal"`).
    pub gpu_backend: String,
    /// Physical display width in pixels (falls back to `res.display_width` if `0`).
    pub display_width: u32,
    /// Physical display height in pixels (falls back to `res.display_height` if `0`).
    pub display_height: u32,
    /// Vanilla 1.8.9 `gamerule reducedDebugInfo` / Chat Settings `Reduced Debug Info`.
    pub reduced_debug: bool,
}

impl Default for DebugOverlayState {
    fn default() -> Self {
        Self {
            version: "Minecraft 1.8.9 (1.8.9/Muninn)".to_string(),
            fps: 0,
            chunk_updates: 0,
            fps_limit_label: "inf".to_string(),
            visible_chunks: 0,
            total_chunks: 0,
            render_distance: 12,
            rendered_entities: 0,
            total_entities: 0,
            player_pos: [0.0, 64.0, 0.0],
            block_pos: [0, 64, 0],
            chunk_pos: [0, 4, 0],
            chunk_local_pos: [0, 0, 0],
            yaw: 0.0,
            pitch: 0.0,
            biome: "Plains".to_string(),
            light_total: 15,
            light_sky: 15,
            light_block: 0,
            local_difficulty: 0.75,
            day_count: 0,
            targeted_block: None,
            os_info: "Windows 64bit".to_string(),
            cpu_info: "Native Rust CPU".to_string(),
            ram_used_mb: 0,
            ram_total_mb: 1024,
            ram_limit_mb: None,
            gpu_adapter: "Unknown GPU".to_string(),
            gpu_backend: "wgpu".to_string(),
            display_width: 0,
            display_height: 0,
            reduced_debug: false,
        }
    }
}

impl DebugOverlayState {
    /// Updates `player_pos` and automatically derives `block_pos`, `chunk_pos`, and
    /// `chunk_local_pos` using exact vanilla floor / Euclidean bit-shift math.
    pub fn set_player_position(&mut self, x: f64, y: f64, z: f64) {
        let sx = sanitize_f64(x);
        let sy = sanitize_f64(y);
        let sz = sanitize_f64(z);
        self.player_pos = [sx, sy, sz];

        let bx = sx.floor() as i32;
        let by = sy.floor() as i32;
        let bz = sz.floor() as i32;
        self.block_pos = [bx, by, bz];
        self.chunk_pos = [bx >> 4, by >> 4, bz >> 4];
        self.chunk_local_pos = [bx & 15, by & 15, bz & 15];
    }
}

/// Wraps an angle in degrees to vanilla Minecraft's `[-180.0, 180.0)` range
/// (`MathHelper.wrapAngleTo180_float`).
#[inline]
pub fn wrap_angle_180(deg: f32) -> f32 {
    if !deg.is_finite() {
        return 0.0;
    }
    let mut a = deg % 360.0;
    if a >= 180.0 {
        a -= 360.0;
    }
    if a < -180.0 {
        a += 360.0;
    }
    if a == -0.0 { 0.0 } else { a }
}

/// Maps a Minecraft yaw angle to exact 1.8.9 `GuiOverlayDebug` facing strings and wrapped yaw.
///
/// Returns `(cardinal_name, towards_axis, wrapped_yaw)`:
/// - `south`, `"Towards positive Z"` (`[-45, 45)`)
/// - `west`, `"Towards negative X"` (`[45, 135)`)
/// - `north`, `"Towards negative Z"` (`[135, 180)` or `[-180, -135)`)
/// - `east`, `"Towards positive X"` (`[-135, -45)`)
#[inline]
pub fn debug_facing_from_yaw(yaw_deg: f32) -> (&'static str, &'static str, f32) {
    let wrapped = wrap_angle_180(yaw_deg);
    let quadrant = (((wrapped as f64) * 4.0 / 360.0) + 0.5).floor() as i32 & 3;
    match quadrant {
        0 => ("south", "Towards positive Z", wrapped),
        1 => ("west", "Towards negative X", wrapped),
        2 => ("north", "Towards negative Z", wrapped),
        _ => ("east", "Towards positive X", wrapped),
    }
}

/// Formats the exact vanilla 1.8.9 left-column F3 debug lines (`GuiOverlayDebug.call`).
///
/// Empty strings represent blank vertical spacers matching vanilla's layout.
pub fn format_debug_left_lines(state: &DebugOverlayState) -> Vec<String> {
    let fps_cap = if state.fps_limit_label.is_empty() {
        "inf"
    } else {
        state.fps_limit_label.as_str()
    };
    let total_entities = state.total_entities.max(state.rendered_entities);
    let culled_entities = total_entities.saturating_sub(state.rendered_entities);

    let px = sanitize_f64(state.player_pos[0]);
    let py = sanitize_f64(state.player_pos[1]);
    let pz = sanitize_f64(state.player_pos[2]);

    let (bx, by, bz) = (state.block_pos[0], state.block_pos[1], state.block_pos[2]);
    let (lx, ly, lz) = (
        state.chunk_local_pos[0],
        state.chunk_local_pos[1],
        state.chunk_local_pos[2],
    );
    let (cx, cy, cz) = (state.chunk_pos[0], state.chunk_pos[1], state.chunk_pos[2]);

    let (cardinal, towards, wrapped_yaw) = debug_facing_from_yaw(state.yaw);
    let pitch = if state.pitch.is_finite() {
        state.pitch.clamp(-90.0, 90.0)
    } else {
        0.0
    };
    let local_diff = if state.local_difficulty.is_finite() {
        state.local_difficulty.max(0.0)
    } else {
        0.0
    };

    let mut lines = Vec::with_capacity(14);
    lines.push(state.version.clone());
    lines.push(format!(
        "{} fps ({} chunk updates) T: {}",
        state.fps, state.chunk_updates, fps_cap
    ));
    lines.push(format!(
        "C: {}/{} (s) D: {}, pC: 000, pU: 0, aB: 0",
        state.visible_chunks, state.total_chunks, state.render_distance
    ));
    lines.push(format!(
        "E: {}/{}, B: 0, I: {}",
        state.rendered_entities, total_entities, culled_entities
    ));
    lines.push(String::new());
    lines.push(format!("XYZ: {px:.3} / {py:.5} / {pz:.3}"));
    lines.push(format!("Block: {bx} {by} {bz}"));
    lines.push(format!("Chunk: {lx} {ly} {lz} in {cx} {cy} {cz}"));
    lines.push(format!(
        "Facing: {cardinal} ({towards}) ({wrapped_yaw:.1} / {pitch:.1})"
    ));
    lines.push(format!("Biome: {}", state.biome));
    lines.push(format!(
        "Light: {} ({} sky, {} block)",
        state.light_total.min(15),
        state.light_sky.min(15),
        state.light_block.min(15)
    ));
    lines.push(format!(
        "Local Difficulty: {local_diff:.2} (Day {})",
        state.day_count
    ));

    if let Some(target) = &state.targeted_block {
        lines.push(format!(
            "Looking at: {} {} {}",
            target.coords[0], target.coords[1], target.coords[2]
        ));
    }

    lines
}

/// Formats the exact vanilla 1.8.9 right-column F3 debug lines (`GuiOverlayDebug.getDebugInfoRight`).
pub fn format_debug_right_lines(state: &DebugOverlayState, res: ScaledResolution) -> Vec<String> {
    let limit = state.ram_limit_mb.filter(|&value| value > 0);
    let budget = limit.unwrap_or(state.ram_total_mb);
    let ram_pct = if budget > 0 {
        state
            .ram_used_mb
            .saturating_mul(100)
            .checked_div(budget)
            .unwrap_or(0)
            .min(100)
    } else {
        0
    };

    let screen_width_px = if state.display_width > 0 {
        state.display_width
    } else {
        res.display_width
    };
    let screen_height_px = if state.display_height > 0 {
        state.display_height
    } else {
        res.display_height
    };

    let mut lines = Vec::with_capacity(12);
    lines.push(format!("OS: {}", state.os_info));
    lines.push(format!(
        "Mem: {:2}% {:03}/{:03}MB",
        ram_pct, state.ram_used_mb, budget
    ));
    lines.push(match limit {
        Some(mib) => {
            let gb = format!("{:.2}", mib as f64 / 1024.);
            format!("RAM limit: {} GB", gb.trim_end_matches('0').trim_end_matches('.'))
        }
        None => "RAM limit: Auto".to_owned(),
    });
    lines.push(format!("CPU: {}", state.cpu_info));
    lines.push(String::new());
    lines.push(format!(
        "Display: {}x{} ({})",
        screen_width_px, screen_height_px, state.gpu_backend
    ));
    lines.push(state.gpu_adapter.clone());
    lines.push(format!("Backend: {}", state.gpu_backend));

    if let Some(target) = &state.targeted_block {
        lines.push(String::new());
        lines.push(target.name.clone());
        for (key, value) in &target.properties {
            let formatted_val = if value == "true" {
                "§atrue"
            } else if value == "false" {
                "§cfalse"
            } else {
                value.as_str()
            };
            lines.push(format!("{key}: {formatted_val}"));
        }
    }

    lines
}

/// Formats the exact vanilla 1.8.9 reduced-debug left-column lines (`GuiOverlayDebug.call` when
/// `isReducedDebug()` is `true` — e.g. `reducedDebugInfo` gamerule or option enabled).
///
/// Omits world coordinates, biome, light, local difficulty, and looking-at block, replacing them
/// with only `Chunk-relative: x y z` (exact `GuiOverlayDebug.java:92-104`).
pub fn format_debug_left_lines_reduced(state: &DebugOverlayState) -> Vec<String> {
    let fps_cap = if state.fps_limit_label.is_empty() {
        "inf"
    } else {
        state.fps_limit_label.as_str()
    };
    let total_entities = state.total_entities.max(state.rendered_entities);
    let culled_entities = total_entities.saturating_sub(state.rendered_entities);

    vec![
        state.version.clone(),
        format!(
            "{} fps ({} chunk updates) T: {}",
            state.fps, state.chunk_updates, fps_cap
        ),
        format!(
            "C: {}/{} (s) D: {}, pC: 000, pU: 0, aB: 0",
            state.visible_chunks, state.total_chunks, state.render_distance
        ),
        format!(
            "E: {}/{}, B: 0, I: {}",
            state.rendered_entities, total_entities, culled_entities
        ),
        String::new(),
        format!(
            "Chunk-relative: {} {} {}",
            state.block_pos[0] & 15,
            state.block_pos[1] & 15,
            state.block_pos[2] & 15
        ),
    ]
}

/// Formats the exact vanilla 1.8.9 reduced-debug right-column lines
/// (`GuiOverlayDebug.getDebugInfoRight` when `isReducedDebug()` is `true` — omits targeted block).
pub fn format_debug_right_lines_reduced(
    state: &DebugOverlayState,
    res: ScaledResolution,
) -> Vec<String> {
    let mut reduced_state = state.clone();
    reduced_state.targeted_block = None;
    format_debug_right_lines(&reduced_state, res)
}

/// Builds the complete 1-to-1 vanilla 1.8.9 F3 Debug Overlay (`GuiOverlayDebug`) into a fresh
/// [`ScreenDrawBatches`].
///
/// Emits tightly fitted translucent dark-gray (`0x90505050`) per-line backdrop bars followed by
/// crisp `#E0E0E0` bitmap ASCII text (`FontAscii`, no drop shadow) at 9px line height:
/// - Left column anchored at `x = 2` (backdrop `x = 1`, width `text_w + 2`).
/// - Right column right-aligned at `sw - 2` (backdrop `x = sw - 3 - text_w`, width `text_w + 2`).
#[cfg(test)]
pub(crate) fn build_f3_debug_overlay(
    res: ScaledResolution,
    state: &DebugOverlayState,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_f3_debug_overlay_into(&mut out, res, state);
    out
}

/// Appends the 1-to-1 vanilla 1.8.9 F3 Debug Overlay (`GuiOverlayDebug`) into `out`.
#[cfg(test)]
pub(crate) fn build_f3_debug_overlay_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    state: &DebugOverlayState,
) {
    if !is_valid_resolution(res) {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_scale = res.scale_factor as f32;

    let left_lines = if state.reduced_debug {
        format_debug_left_lines_reduced(state)
    } else {
        format_debug_left_lines(state)
    };
    let right_lines = if state.reduced_debug {
        format_debug_right_lines_reduced(state, res)
    } else {
        format_debug_right_lines(state, res)
    };

    // 1. All tightly fitted per-line `0x90505050` backdrop bars in a single Solid batch.
    let mut solid_bars = UiDrawList::with_capacity(left_lines.len() + right_lines.len());
    let mut font_glyphs = UiDrawList::with_capacity(512);

    for (idx, line) in left_lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let text_w = measure_text(1.0, line).ceil() as i32;
        let line_y = 2 + DEBUG_LINE_HEIGHT * (idx as i32);

        // Exact GuiOverlayDebug.renderDebugInfoLeft: drawRect(1, y - 1, 2 + k + 1, y + 8, 0x90505050)
        push_scaled_rect(
            &mut solid_bars,
            1,
            line_y - 1,
            text_w + 2,
            DEBUG_LINE_HEIGHT,
            F3_LINE_BG_COLOR,
            gui_scale,
        );
        font_glyphs.push_text(
            2.0 * gui_scale,
            (line_y as f32) * gui_scale,
            gui_scale,
            line,
            F3_TEXT_COLOR,
            false,
        );
    }

    for (idx, line) in right_lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let text_w = measure_text(1.0, line).ceil() as i32;
        let text_x = gui_width - 2 - text_w;
        let line_y = 2 + DEBUG_LINE_HEIGHT * (idx as i32);

        // Exact GuiOverlayDebug.renderDebugInfoRight: drawRect(l - 1, y - 1, l + k + 1, y + 8, 0x90505050)
        push_scaled_rect(
            &mut solid_bars,
            text_x - 1,
            line_y - 1,
            text_w + 2,
            DEBUG_LINE_HEIGHT,
            F3_LINE_BG_COLOR,
            gui_scale,
        );
        font_glyphs.push_text(
            (text_x as f32) * gui_scale,
            (line_y as f32) * gui_scale,
            gui_scale,
            line,
            F3_TEXT_COLOR,
            false,
        );
    }

    out.push(ScreenTexture::Solid, solid_bars);
    out.push(ScreenTexture::FontAscii, font_glyphs);
    out.prune_empty();
}
