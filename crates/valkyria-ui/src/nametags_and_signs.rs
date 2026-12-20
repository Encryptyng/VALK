//! 1-to-1 port of vanilla Minecraft 1.8.9 3D-projected nametags, Sign Editor, and Command Block UI:
//! - **3D-Projected Player & Mob Nametags** (`RendererLivingEntity.renderName`,
//!   `Render.renderLivingLabel`, `RenderPlayer.renderOffsetLivingLabel`):
//!   - Translucent `rgba(0, 0, 0, 0.25)` dark plate padded `1px` around text
//!     (`x - w/2 - 1 .. x + w/2 + 1`, height `9px`), centered above projected `(x_px, y_px)`.
//!   - Full `§` formatting code support (team prefixes, suffixes, colors, and `§r` reset),
//!     sneaking text opacity (`32/255`, `32m` max range vs `64m` normal), and optional
//!     `BELOW_NAME` scoreboard line (`distance < 10` blocks, e.g. `"20 ❤"`).
//! - **Sign Editor Screen** (`GuiEditSign` + `TileEntitySignRenderer`):
//!   - Centered `"Edit sign message"` title at `y = 40`, oak wooden sign preview board with
//!     4 editable text lines (max `90px` rendered width per line per `GuiEditSign.java:76`),
//!     Up/Down/Enter line navigation, blinking `"> text <"` active line markers, Backspace/char
//!     input, and `"Done"` button at `(sw/2 - 100, sh/4 + 120, 200, 20)` returning
//!     [`SignEditorAction::Done`] ready for `C12PacketUpdateSign`.
//! - **Command Block Screen** (`GuiCommandBlock`):
//!   - Exact 1.8.9 command [`GuiTextField`] (max `32,767` chars) at `(sw/2 - 150, 50, 300, 20)`,
//!     `@p`/`@r`/`@a`/`@e` selector hints at `y = 75 + i*9`, `"Previous Output"` read-only
//!     field at `(sw/2 - 150, 150, 276, 20)` + `"O"`/`"X"` toggle at `(sw/2 + 130, 150, 20, 20)`,
//!     and `"Done"` / `"Cancel"` buttons at `(sw/2 - 154, sh/4 + 132, 150, 20)` and
//!     `(sw/2 + 4, sh/4 + 132, 150, 20)`.

use crate::components::buttons::{button_text_color, button_uv};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_textured_rect};
use crate::components::background::push_screen_backdrop;
use crate::components::buttons::push_vanilla_button_bg;
use crate::components::text::push_centered_button_label;
use crate::debug_and_widgets::{GuiTextField, TextFieldKey};
use crate::quad::{UiDrawList, measure_unicode_text};
use crate::screens::{
    BUTTON_HEIGHT, BUTTON_WIDTH,
    ScreenDrawBatches, ScreenTexture,
    mouse_to_gui, push_screen_text,
};
use crate::vanilla_hud::ScaledResolution;

// ============================================================================
// Exact Vanilla 1.8.9 Constants & Colors
// ============================================================================

/// Vanilla `Render.renderLivingLabel` & `RendererLivingEntity.renderName` plate color
/// (`rgba(0.0, 0.0, 0.0, 0.25)`).
pub const NAMETAG_BG_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 0.25];

/// Vanilla non-sneaking nametag foreground text color (`-1` / `0xFFFFFFFF`).
pub const NAMETAG_TEXT_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Vanilla sneaking nametag foreground text color (`553648127` / `0x20FFFFFF`, alpha `32/255`,
/// `RendererLivingEntity.java:421`).
pub const NAMETAG_SNEAKING_TEXT_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 32.0 / 255.0];

/// Vanilla nametag plate horizontal padding on each side (`1px`, `-w/2 - 1 .. +w/2 + 1`).
pub const NAMETAG_PLATE_PAD_X: f32 = 1.0;

/// Vanilla nametag plate vertical height (`9px`, `y = -1 .. 8`, `Render.java:287-290`).
pub const NAMETAG_PLATE_HEIGHT: f32 = 9.0;

/// Maximum render distance for non-sneaking entity nametags (`64.0` blocks,
/// `RendererLivingEntity.java:391`).
pub const NAMETAG_MAX_DISTANCE: f32 = 64.0;

/// Maximum render distance for sneaking entity nametags (`32.0` blocks,
/// `RendererLivingEntity.java:391`).
pub const NAMETAG_MAX_DISTANCE_SNEAKING: f32 = 32.0;

/// Maximum render distance for `BELOW_NAME` scoreboard slot (`< 10.0` blocks,
/// `distanceSq < 100.0`, `RenderPlayer.java:104`).
pub const NAMETAG_BELOW_NAME_MAX_DISTANCE: f32 = 10.0;

/// Vertical lift between the `BELOW_NAME` line and the player's primary nametag in font pixels
/// (`FONT_HEIGHT * 1.15F = 9.0 * 1.15 = 10.35`, `RenderPlayer.java:110`).
pub const NAMETAG_BELOW_NAME_LINE_OFFSET: f32 = 9.0 * 1.15;

/// Number of editable text lines on a vanilla Minecraft 1.8.9 sign (`TileEntitySign`).
pub const SIGN_LINE_COUNT: usize = 4;

/// Maximum rendered text width per sign line in unscaled font pixels (`90px`, `GuiEditSign.java:76`).
///
/// Vanilla Minecraft 1.8.9 enforces ONLY `fontRendererObj.getStringWidth(line + ch) <= 90` with
/// no fixed character-count cap (e.g. up to 45 narrow `'i'`/`'!'` glyphs fit on one line).
pub const SIGN_MAX_LINE_WIDTH_PX: f32 = 90.0;

/// Vertical line stride on the sign board (`10px`, `TileEntitySignRenderer.java:80`).
pub const SIGN_LINE_STRIDE_Y: i32 = 10;

/// Title string rendered at `y = 40` in `GuiEditSign` (`en_US.lang:507`: `sign.edit=Edit sign message`).
pub const SIGN_EDIT_TITLE: &str = "Edit sign message";

/// Sign preview board width in scaled GUI pixels (accommodates `"> " + 90px + " <"` plus margin).
pub const SIGN_BOARD_WIDTH: i32 = 120;

/// Sign preview board height in scaled GUI pixels (4 × 10px lines plus top/bottom wood margin).
pub const SIGN_BOARD_HEIGHT: i32 = 52;

/// Sign preview board top Y in scaled GUI pixels (centered below title at `y = 40`).
pub const SIGN_BOARD_TOP_Y: i32 = 66;

/// Standing sign wooden post width in scaled GUI pixels.
pub const SIGN_POST_WIDTH: i32 = 10;

/// Standing sign wooden post height in scaled GUI pixels.
pub const SIGN_POST_HEIGHT: i32 = 46;

/// Maximum command string length in vanilla 1.8.9 `GuiCommandBlock` (`32767`, `GuiCommandBlock.java:39`).
pub const COMMAND_BLOCK_MAX_LEN: usize = 32_767;

/// Vanilla `GuiCommandBlock` primary button width (`150px`, `GuiCommandBlock.java:35-36`).
pub const COMMAND_BLOCK_BUTTON_WIDTH: i32 = 150;

/// Vanilla `GuiCommandBlock` output toggle button size (`20×20`, `GuiCommandBlock.java:37`).
pub const COMMAND_BLOCK_TOGGLE_SIZE: i32 = 20;

/// Vanilla `GuiCommandBlock` command text field width (`300px`, `GuiCommandBlock.java:38`).
pub const COMMAND_BLOCK_INPUT_WIDTH: i32 = 300;

/// Vanilla `GuiCommandBlock` previous output text field width (`276px`, `GuiCommandBlock.java:42`).
pub const COMMAND_BLOCK_OUTPUT_WIDTH: i32 = 276;

/// Vanilla `GuiCommandBlock` label & selector hint color (`#A0A0A0`, Java `10526880`).
pub const COMMAND_BLOCK_LABEL_COLOR: [f32; 4] = [
    160.0 / 255.0,
    160.0 / 255.0,
    160.0 / 255.0,
    1.0,
];

/// Exact vanilla 1.8.9 `GuiCommandBlock` title (`advMode.setCommand`).
pub const COMMAND_BLOCK_TITLE: &str = "Set Console Command for Block";

/// Exact vanilla 1.8.9 `GuiCommandBlock` input label (`advMode.command`).
pub const COMMAND_BLOCK_COMMAND_LABEL: &str = "Console Command";

/// Exact vanilla 1.8.9 `GuiCommandBlock` previous output label (`advMode.previousOutput`).
pub const COMMAND_BLOCK_OUTPUT_LABEL: &str = "Previous Output";

/// Exact vanilla 1.8.9 `GuiCommandBlock` selector hint lines (`GuiCommandBlock.java:108-118`,
/// `en_US.lang` `advMode.nearestPlayer` / `randomPlayer` / `allPlayers` / `allEntities`).
pub const COMMAND_BLOCK_SELECTOR_HINTS: [&str; 4] = [
    "Use \"@p\" to target nearest player",
    "Use \"@r\" to target random player",
    "Use \"@a\" to target all players",
    "Use \"@e\" to target all entities",
];

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Exact vanilla 1.8.9 `ModelSign.signBoard` (`addBox(-12, -14, -1, 24, 12, 2)`, tex offset `(0, 0)`)
/// front face UV on the 64×32 `textures/entity/sign.png` texture (`u: 2..26, v: 2..14`).
pub const UV_SIGN_BOARD_FRONT: [f32; 4] = [2.0 / 64.0, 2.0 / 32.0, 26.0 / 64.0, 14.0 / 32.0];

/// Exact vanilla 1.8.9 `ModelSign.signStick` (`addBox(-1, -2, -1, 2, 14, 2)`, tex offset `(0, 14)`)
/// front face UV on the 64×32 `textures/entity/sign.png` texture (`u: 2..4, v: 16..30`).
pub const UV_SIGN_POST_FRONT: [f32; 4] = [2.0 / 64.0, 16.0 / 32.0, 4.0 / 64.0, 30.0 / 32.0];

// ============================================================================
// 1. 3D-Projected Player & Mob Nametags (`RendererLivingEntity.renderLivingLabel`)
// ============================================================================

/// Screen-projected nametag entry for a player or named mob in the 3D world.
#[derive(Clone, Debug, PartialEq)]
pub struct NametagEntry {
    /// Projected screen-space X anchor in physical display pixels (horizontal center).
    pub x_px: f32,
    /// Projected screen-space Y anchor in physical display pixels (bottom edge directly above head).
    pub y_px: f32,
    /// Entity display name (supports full Minecraft `§` color/formatting codes).
    pub text: String,
    /// Optional scoreboard team prefix prepended before `text` (supports `§` codes).
    pub team_prefix: Option<String>,
    /// Optional scoreboard team suffix appended after `text` (supports `§` codes).
    pub team_suffix: Option<String>,
    /// Optional `BELOW_NAME` scoreboard line (e.g. `"20 §c❤"` or `"20 HP"`).
    /// Shown directly below the main nametag when not sneaking and `distance_blocks < 10.0`.
    pub below_name: Option<String>,
    /// World distance in blocks from the camera/local player (used for vanilla 64m / 32m / 10m
    /// cutoffs and back-to-front painter's order).
    pub distance_blocks: f32,
    /// Whether the entity is sneaking (`32m` max distance, `32/255` text alpha, hides `below_name`).
    pub is_sneaking: bool,
    /// Whether the nametag is occluded behind solid blocks (`32/255` dim see-through text alpha,
    /// matching vanilla `Render.renderLivingLabel` depth-off pass `0x20FFFFFF`).
    pub is_occluded: bool,
    /// Per-tag scale multiplier applied on top of `res.scale_factor` (default `1.0`).
    pub scale: f32,
}

impl Default for NametagEntry {
    fn default() -> Self {
        Self {
            x_px: 0.0,
            y_px: 0.0,
            text: String::new(),
            team_prefix: None,
            team_suffix: None,
            below_name: None,
            distance_blocks: 0.0,
            is_sneaking: false,
            is_occluded: false,
            scale: 1.0,
        }
    }
}

impl NametagEntry {
    /// Creates a standard non-sneaking nametag centered above `(x_px, y_px)` at `distance_blocks`.
    pub fn new(x_px: f32, y_px: f32, text: impl Into<String>, distance_blocks: f32) -> Self {
        Self {
            x_px,
            y_px,
            text: text.into(),
            team_prefix: None,
            team_suffix: None,
            below_name: None,
            distance_blocks,
            is_sneaking: false,
            is_occluded: false,
            scale: 1.0,
        }
    }

    /// Builder helper setting optional scoreboard team prefix and suffix.
    pub fn with_team(
        mut self,
        prefix: Option<impl Into<String>>,
        suffix: Option<impl Into<String>>,
    ) -> Self {
        self.team_prefix = prefix.map(Into::into);
        self.team_suffix = suffix.map(Into::into);
        self
    }

    /// Builder helper setting the `BELOW_NAME` scoreboard line (e.g. `"20 §c❤"`).
    pub fn with_below_name(mut self, below_name: impl Into<String>) -> Self {
        self.below_name = Some(below_name.into());
        self
    }

    /// Builder helper marking this entity as sneaking (`32m` cutoff, `32/255` alpha).
    #[inline]
    pub fn with_sneaking(mut self, sneaking: bool) -> Self {
        self.is_sneaking = sneaking;
        self
    }

    /// Builder helper marking this nametag as occluded behind blocks (`32/255` see-through alpha).
    #[inline]
    pub fn with_occluded(mut self, occluded: bool) -> Self {
        self.is_occluded = occluded;
        self
    }

    /// Builder helper overriding the per-tag scale multiplier.
    #[inline]
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Returns the full formatted display name (`prefix + text + suffix`), matching vanilla
    /// `ScorePlayerTeam.formatPlayerName`.
    pub fn formatted_name(&self) -> String {
        let prefix = self.team_prefix.as_deref().unwrap_or("");
        let suffix = self.team_suffix.as_deref().unwrap_or("");
        let mut combined = String::with_capacity(prefix.len() + self.text.len() + suffix.len());
        combined.push_str(prefix);
        combined.push_str(&self.text);
        combined.push_str(suffix);
        combined
    }

    /// Returns `true` if this entry passes vanilla 1.8.9 distance and finite-coordinate checks.
    ///
    /// Exact `RendererLivingEntity.java:391-392`:
    /// - Sneaking: `distance < 32.0`
    /// - Standing: `distance < 64.0`
    #[inline]
    pub fn is_within_render_distance(&self) -> bool {
        if !(self.x_px.is_finite()
            && self.y_px.is_finite()
            && self.distance_blocks.is_finite()
            && self.scale.is_finite())
            || self.distance_blocks < 0.0
            || self.scale <= 0.0
        {
            return false;
        }
        let max_dist = if self.is_sneaking {
            NAMETAG_MAX_DISTANCE_SNEAKING
        } else {
            NAMETAG_MAX_DISTANCE
        };
        self.distance_blocks < max_dist
    }

    /// Returns `true` if the `BELOW_NAME` scoreboard objective line should render for this entry.
    ///
    /// Exact `RendererLivingEntity.java:396-428` & `RenderPlayer.java:104`:
    /// - Not sneaking
    /// - `distance_blocks < 10.0` (`distanceSq < 100.0`)
    /// - `below_name` is `Some` and non-empty
    #[inline]
    pub fn should_show_below_name(&self) -> bool {
        !self.is_sneaking
            && self.distance_blocks.is_finite()
            && self.distance_blocks >= 0.0
            && self.distance_blocks < NAMETAG_BELOW_NAME_MAX_DISTANCE
            && self.below_name.as_deref().is_some_and(|s| !s.is_empty())
    }
}

/// Builds exact vanilla 1.8.9 3D-projected nametag plates and formatted labels into a fresh
/// [`ScreenDrawBatches`].
///
/// Entries are sorted back-to-front by `distance_blocks` so closer nametags cleanly occlude
/// farther ones. Each visible label emits:
/// 1. Translucent dark plate `rgba(0, 0, 0, 0.25)` spanning `[x - w/2 - 1, x + w/2 + 1]`
///    with height `9px` (scaled by `res.scale_factor * entry.scale`), centered above `(x_px, y_px)`.
/// 2. Unshadowed bitmap ASCII text supporting `§` formatting codes, with `32/255` opacity when
///    sneaking (`553648127`) or full `1.0` opacity when standing.
/// 3. Optional `BELOW_NAME` scoreboard line directly below the primary nametag when not sneaking
///    and `distance_blocks < 10.0` (`RenderPlayer.renderOffsetLivingLabel`).
#[cfg(test)]
fn build_nametags_overlay(
    res: ScaledResolution,
    entries: &[NametagEntry],
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_nametags_overlay_into(&mut out, res, entries);
    out
}

/// Appends exact vanilla 1.8.9 3D-projected nametag plates and formatted labels into `out`.
#[cfg(test)]
fn build_nametags_overlay_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    entries: &[NametagEntry],
) {
    if !is_valid_resolution(res) || entries.is_empty() {
        return;
    }

    let screen_width_px = res.display_width as f32;
    let screen_height_px = res.display_height as f32;
    let gui_scale = res.scale_factor as f32;

    // Collect indices of distance-valid entries and sort farthest-first (painter's order).
    let mut order: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| e.is_within_render_distance().then_some(i))
        .collect();
    order.sort_by(|&a, &b| {
        entries[b]
            .distance_blocks
            .total_cmp(&entries[a].distance_blocks)
    });

    // Coalesce non-overlapping nametag layers into ONE Solid plate batch + ONE text batch so
    // 20-50 world nametags collapse from 40-100 alternating draw calls down to 2 draw calls,
    // while flushing a new painter's-order layer whenever a closer tag overlaps a farther tag!
    let mut layer_rects: Vec<[f32; 4]> = Vec::with_capacity(order.len());
    let mut layer_solid = UiDrawList::with_capacity(order.len() * 2);
    let mut layer_text = ScreenDrawBatches::new();

    let flush_layer = |out: &mut ScreenDrawBatches,
                       layer_rects: &mut Vec<[f32; 4]>,
                       layer_solid: &mut UiDrawList,
                       layer_text: &mut ScreenDrawBatches| {
        if !layer_solid.is_empty() {
            let dst = out.batch_mut(ScreenTexture::Solid);
            dst.append(layer_solid);
            layer_solid.clear();
        }
        for (tex, list) in layer_text.batches.drain(..) {
            if !list.is_empty() {
                out.batch_mut(tex).append(&list);
            }
        }
        layer_rects.clear();
    };

    for idx in order {
        let entry = &entries[idx];
        let full_name = entry.formatted_name();
        if full_name.is_empty() {
            continue;
        }

        let eff_scale = gui_scale * entry.scale;
        if !eff_scale.is_finite() || eff_scale <= 0.0 {
            continue;
        }

        let text_color = if entry.is_sneaking || entry.is_occluded {
            NAMETAG_SNEAKING_TEXT_COLOR
        } else {
            NAMETAG_TEXT_COLOR
        };

        let show_below = entry.should_show_below_name();
        let below_text = if show_below {
            entry.below_name.as_deref()
        } else {
            None
        };

        // Vanilla Render.java:280-282 easter egg: "deadmau5" shifts label 10px upward for ears.
        let deadmau5_shift = if full_name == "deadmau5" {
            -10.0 * eff_scale
        } else {
            0.0
        };

        let plate_h = NAMETAG_PLATE_HEIGHT * eff_scale;
        let pad_x = NAMETAG_PLATE_PAD_X * eff_scale;

        let main_w = crate::quad::measure_unicode_text(eff_scale, &full_name);
        let below_w = below_text.map_or(0.0, |t| crate::quad::measure_unicode_text(eff_scale, t));
        let max_half_w = main_w.max(below_w) * 0.5 + pad_x;

        let below_plate_y = entry.y_px - plate_h;
        let main_plate_y = if below_text.is_some() {
            below_plate_y - NAMETAG_BELOW_NAME_LINE_OFFSET * eff_scale + deadmau5_shift
        } else {
            entry.y_px - plate_h + deadmau5_shift
        };
        let top_y = main_plate_y.min(below_plate_y);
        let bottom_y = entry.y_px;

        // Viewport cull: skip tags strictly outside the display bounds.
        if entry.x_px + max_half_w < 0.0
            || entry.x_px - max_half_w > screen_width_px
            || bottom_y < 0.0
            || top_y > screen_height_px
        {
            continue;
        }

        let rect = [entry.x_px - max_half_w, top_y, entry.x_px + max_half_w, bottom_y];
        let overlaps_current = layer_rects
            .iter()
            .any(|r| rect[0] < r[2] && rect[2] > r[0] && rect[1] < r[3] && rect[3] > r[1]);
        if overlaps_current {
            flush_layer(out, &mut layer_rects, &mut layer_solid, &mut layer_text);
        }
        layer_rects.push(rect);

        // Emit plates into current layer's solid batch and glyphs into current layer's text batches.
        push_nametag_plate(&mut layer_solid, entry.x_px, main_plate_y, main_w, eff_scale);
        if let Some(_below) = below_text {
            push_nametag_plate(&mut layer_solid, entry.x_px, below_plate_y, below_w, eff_scale);
        }

        // Exact Render.java:287-296: plate is [-1, 8], text drawn at y = 0 => main_plate_y + 1 * scale.
        crate::screens::push_screen_text(
            &mut layer_text,
            entry.x_px - main_w * 0.5,
            main_plate_y + eff_scale,
            eff_scale,
            &full_name,
            text_color,
            false,
        );
        if let Some(below) = below_text {
            crate::screens::push_screen_text(
                &mut layer_text,
                entry.x_px - below_w * 0.5,
                below_plate_y + eff_scale,
                eff_scale,
                below,
                text_color,
                false,
            );
        }
    }

    flush_layer(out, &mut layer_rects, &mut layer_solid, &mut layer_text);
    out.prune_empty();
}

/// Builds a single nametag's translucent dark plate(s) and unshadowed formatted glyph quads
/// in unscaled local font pixels centered at `(0.0, 0.0)` with full `1.0` text alpha, ready for
/// GPU-projected retained nametag rendering (`nametag.wgsl` multiplies text alpha dynamically per
/// anchor for sneaking/occluded `32/255` dimming without ever rebuilding glyph geometry).
pub fn build_single_nametag_local(
    full_name: &str,
    below_name: Option<&str>,
    out: &mut ScreenDrawBatches,
) {
    if full_name.is_empty() {
        return;
    }
    let below_text = below_name.filter(|s| !s.is_empty());
    let deadmau5_shift = if full_name == "deadmau5" { -10.0 } else { 0.0 };
    let main_w = crate::quad::measure_unicode_text(1.0, full_name);
    let below_w = below_text.map_or(0.0, |t| crate::quad::measure_unicode_text(1.0, t));
    let below_plate_y = -NAMETAG_PLATE_HEIGHT;
    let main_plate_y = if below_text.is_some() {
        below_plate_y - NAMETAG_BELOW_NAME_LINE_OFFSET + deadmau5_shift
    } else {
        -NAMETAG_PLATE_HEIGHT + deadmau5_shift
    };

    {
        let solid = out.batch_mut(ScreenTexture::Solid);
        push_nametag_plate(solid, 0.0, main_plate_y, main_w, 1.0);
        if below_text.is_some() {
            push_nametag_plate(solid, 0.0, below_plate_y, below_w, 1.0);
        }
    }
    crate::screens::push_screen_text(
        out,
        -main_w * 0.5,
        main_plate_y + 1.0,
        1.0,
        full_name,
        NAMETAG_TEXT_COLOR,
        false,
    );
    if let Some(below) = below_text {
        crate::screens::push_screen_text(
            out,
            -below_w * 0.5,
            below_plate_y + 1.0,
            1.0,
            below,
            NAMETAG_TEXT_COLOR,
            false,
        );
    }
}

#[inline]
fn push_nametag_plate(
    solid: &mut UiDrawList,
    center_x: f32,
    plate_y: f32,
    text_w: f32,
    eff_scale: f32,
) {
    let pad_x = NAMETAG_PLATE_PAD_X * eff_scale;
    let plate_x = center_x - text_w * 0.5 - pad_x;
    let plate_w = text_w + 2.0 * pad_x;
    let plate_h = NAMETAG_PLATE_HEIGHT * eff_scale;
    solid.push_rect(plate_x, plate_y, plate_w, plate_h, NAMETAG_BG_COLOR);
}

// ============================================================================
// 2. Sign Editor Screen (`GuiEditSign.java`)
// ============================================================================

/// Logical keyboard inputs handled by [`SignEditorState::handle_key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignEditorKey {
    /// Up Arrow (`Keyboard.KEY_UP` = 200): `editLine = (editLine - 1) & 3`.
    Up,
    /// Down Arrow (`Keyboard.KEY_DOWN` = 208): `editLine = (editLine + 1) & 3`.
    Down,
    /// Return / Numpad Enter (`28` / `156`): `editLine = (editLine + 1) & 3`.
    Enter,
    /// Backspace (`14`): deletes last character on active line.
    Backspace,
    /// Escape (`1`): commits and closes, equivalent to clicking `"Done"`.
    Escape,
}

/// Interactive result produced by clicking or confirming the Sign Editor screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignEditorAction {
    /// `"Done"` button clicked (or `Escape` pressed): 4 finalized sign lines ready to send via
    /// `C12PacketUpdateSign`.
    Done([String; SIGN_LINE_COUNT]),
    /// User clicked directly on sign line index `0..=3` to make it the active edit line.
    SelectLine(usize),
}

/// Complete mutable state for the vanilla 1.8.9 `GuiEditSign` screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignEditorState {
    /// World block position `(x, y, z)` of the sign being edited (for `C12PacketUpdateSign`).
    pub block_pos: [i32; 3],
    /// `true` for a standing floor sign (`Blocks.standing_sign`, shows wooden post); `false` for wall sign.
    pub is_standing: bool,
    /// The 4 editable sign text lines (each capped solely at `90px` rendered font width).
    pub lines: [String; SIGN_LINE_COUNT],
    /// Active line index being edited (`0..=3`).
    pub edit_line: usize,
    /// Tick counter incremented at 20 TPS (`GuiEditSign.updateCounter`); active `"> text <"`
    /// markers are visible while `(update_counter / 6) % 2 == 0`.
    pub update_counter: u32,
}

impl Default for SignEditorState {
    fn default() -> Self {
        Self::new([0, 0, 0], true)
    }
}

impl SignEditorState {
    /// Creates a blank Sign Editor state for the sign at `block_pos`.
    pub fn new(block_pos: [i32; 3], is_standing: bool) -> Self {
        Self {
            block_pos,
            is_standing,
            lines: [String::new(), String::new(), String::new(), String::new()],
            edit_line: 0,
            update_counter: 0,
        }
    }

    /// Creates a Sign Editor pre-populated with existing lines (filtered and clamped to vanilla's
    /// `90px` rendered width limit, `GuiEditSign.java:76`).
    pub fn with_lines(block_pos: [i32; 3], is_standing: bool, initial_lines: [&str; 4]) -> Self {
        let mut state = Self::new(block_pos, is_standing);
        for (idx, raw) in initial_lines.iter().enumerate() {
            state.edit_line = idx;
            for ch in raw.chars() {
                let _ = state.handle_char(ch);
            }
        }
        state.edit_line = 0;
        state
    }

    /// Advances the 20 TPS blink counter (`GuiEditSign.updateScreen`).
    #[inline]
    pub fn tick(&mut self) {
        self.update_counter = self.update_counter.wrapping_add(1);
    }

    /// Returns the active line index masked to `0..=3`.
    #[inline]
    pub const fn active_line(&self) -> usize {
        self.edit_line & 3
    }

    /// Returns `true` when the blinking `"> text <"` edit markers should be drawn
    /// (`GuiEditSign.java:120`: `this.updateCounter / 6 % 2 == 0`).
    #[inline]
    pub const fn is_cursor_visible(&self) -> bool {
        (self.update_counter / 6).is_multiple_of(2)
    }

    /// Handles a logical key press matching `GuiEditSign.java:62-84`.
    ///
    /// Returns `Some(SignEditorAction::Done(..))` when `Escape` is pressed.
    pub fn handle_key(&mut self, key: SignEditorKey) -> Option<SignEditorAction> {
        match key {
            SignEditorKey::Up => {
                // Exact `editLine = editLine - 1 & 3` wrapping 0 -> 3.
                self.edit_line = self.edit_line.wrapping_sub(1) & 3;
                None
            }
            SignEditorKey::Down | SignEditorKey::Enter => {
                // Exact `editLine = editLine + 1 & 3` wrapping 3 -> 0.
                self.edit_line = self.edit_line.wrapping_add(1) & 3;
                None
            }
            SignEditorKey::Backspace => {
                let idx = self.active_line();
                self.lines[idx].pop();
                None
            }
            SignEditorKey::Escape => Some(SignEditorAction::Done(self.lines.clone())),
        }
    }

    /// Appends `ch` to the active line if allowed by vanilla `ChatAllowedCharacters` and within
    /// the `90px` rendered width limit (`GuiEditSign.java:76`:
    /// `fontRendererObj.getStringWidth(line + ch) <= 90`, with no fixed character-count cap).
    ///
    /// Returns `true` if the character was appended.
    pub fn handle_char(&mut self, ch: char) -> bool {
        if !is_allowed_chat_char(ch) {
            return false;
        }
        let idx = self.active_line();
        let mut candidate = String::with_capacity(self.lines[idx].len() + ch.len_utf8());
        candidate.push_str(&self.lines[idx]);
        candidate.push(ch);
        if measure_unicode_text(1.0, &candidate) > SIGN_MAX_LINE_WIDTH_PX {
            return false;
        }
        self.lines[idx] = candidate;
        true
    }

    /// Applies a mouse click at physical display coordinates `(mouse_x_px, mouse_y_px)`, updating
    /// `edit_line` when clicking a line row or returning `SignEditorAction::Done` on `"Done"`.
    pub fn handle_click(
        &mut self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> Option<SignEditorAction> {
        let action = sign_editor_click_at(res, self, mouse_x_px, mouse_y_px)?;
        if let SignEditorAction::SelectLine(idx) = action {
            self.edit_line = idx & 3;
        }
        Some(action)
    }
}

/// Returns the exact vanilla 1.8.9 `"Done"` button rect `(x, y, w, h)` in scaled GUI pixels:
/// `(sw / 2 - 100, sh / 4 + 120, 200, 20)` (`GuiEditSign.java:31`).
#[inline]
pub const fn sign_editor_done_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 - 100, gui_height / 4 + 120, BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Returns the wooden sign preview board rect `(x, y, w, h)` in scaled GUI pixels.
#[inline]
pub const fn sign_editor_board_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    (
        gui_width / 2 - SIGN_BOARD_WIDTH / 2,
        SIGN_BOARD_TOP_Y,
        SIGN_BOARD_WIDTH,
        SIGN_BOARD_HEIGHT,
    )
}

/// Returns the clickable rect `(x, y, w, h)` for sign text row `line_idx` (`0..=3`) in scaled GUI pixels.
#[inline]
pub const fn sign_editor_line_rect(
    res: ScaledResolution,
    line_idx: usize,
) -> Option<(i32, i32, i32, i32)> {
    if line_idx >= SIGN_LINE_COUNT {
        return None;
    }
    let (bx, by, bw, _) = sign_editor_board_rect(res);
    let line_y = by + 6 + (line_idx as i32) * SIGN_LINE_STRIDE_Y;
    Some((bx + 4, line_y, bw - 8, SIGN_LINE_STRIDE_Y))
}

/// Hit-tests a mouse click on the vanilla 1.8.9 Sign Editor screen (`GuiEditSign`).
///
/// - Clicking inside `"Done"` (`(sw/2 - 100, sh/4 + 120, 200, 20)`) returns
///   `Some(SignEditorAction::Done(state.lines.clone()))`.
/// - Clicking on sign board row `0..=3` returns `Some(SignEditorAction::SelectLine(idx))`.
/// - Clicking elsewhere returns `None`.
pub fn sign_editor_click_at(
    res: ScaledResolution,
    state: &SignEditorState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<SignEditorAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;

    let (dx, dy, dw, dh) = sign_editor_done_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, dx, dy, dw, dh) {
        return Some(SignEditorAction::Done(state.lines.clone()));
    }

    for idx in 0..SIGN_LINE_COUNT {
        if let Some((lx, ly, lw, lh)) = sign_editor_line_rect(res, idx)
            && point_in_rect(mouse_gui_x, mouse_gui_y, lx, ly, lw, lh)
        {
            return Some(SignEditorAction::SelectLine(idx));
        }
    }

    None
}

/// Builds the 1-to-1 vanilla 1.8.9 `GuiEditSign` screen into [`ScreenDrawBatches`].
///
/// Renders:
/// 1. Vanilla darkened world backdrop (`#C0101010` -> `#D0101010`).
/// 2. Wooden oak sign preview board (with optional standing post) centered above the Done button.
/// 3. Centered `"Edit sign message"` title at `y = 40`.
/// 4. Four centered black text lines on the sign board, with blinking `"> text <"` markers on the
///    active `edit_line` (`TileEntitySignRenderer.java:78-83`).
/// 5. Vanilla `widgets.png` `"Done"` button at `(sw/2 - 100, sh/4 + 120, 200, 20)`.
pub fn build_sign_editor_screen(
    res: ScaledResolution,
    state: &SignEditorState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_scale = res.scale_factor as f32;
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);

    // 1. Default darkened backdrop (`GuiScreen.drawDefaultBackground`).
    push_screen_backdrop(&mut out, res);

    // 2. Authentic textured oak sign preview board (+ standing post) from `textures/entity/sign.png`
    //    (`ModelSign.java:8-10` on 64×32 sheet; zero synthetic solid-color plank rectangles).
    let (bx, by, bw, bh) = sign_editor_board_rect(res);
    {
        let sign_tex = out.batch_mut(ScreenTexture::EntitySign);

        // Standing sign oak post beneath the board (`ModelSign.signStick`, `u: 2..4, v: 16..30`).
        if state.is_standing {
            let post_x = gui_width / 2 - SIGN_POST_WIDTH / 2;
            let post_y = by + bh;
            push_scaled_textured_rect(
                sign_tex,
                post_x,
                post_y,
                SIGN_POST_WIDTH,
                SIGN_POST_HEIGHT,
                UV_SIGN_POST_FRONT,
                WHITE,
                gui_scale,
            );
        }

        // Oak sign board front face (`ModelSign.signBoard`, `u: 2..26, v: 2..14`).
        push_scaled_textured_rect(
            sign_tex,
            bx,
            by,
            bw,
            bh,
            UV_SIGN_BOARD_FRONT,
            WHITE,
            gui_scale,
        );
    }

    // 3. Vanilla `widgets.png` `"Done"` button at `(sw/2 - 100, sh/4 + 120, 200, 20)`.
    let (dx, dy, dw, dh) = sign_editor_done_button_rect(res);
    let done_hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, dx, dy, dw, dh));
    let done_uv = button_uv(true, done_hovered);
    push_vanilla_button_bg(
        out.batch_mut(ScreenTexture::GuiWidgets),
        dx,
        dy,
        dw,
        dh,
        done_uv,
        gui_scale,
    );

    // 4. Title at y = 40, 4 sign lines (with `"> text <"` active markers), and `"Done"` label.
    // Routed through `push_screen_text` so both ASCII and Cyrillic (`unicode_page_04.png`) render natively.
    // Exact GuiEditSign.java:89: drawCenteredString(fontRendererObj, title, width / 2, 40, 16777215)
    let sign_title = crate::i18n_bridge::tr("sign.edit", SIGN_EDIT_TITLE);
    push_centered_text(&mut out, gui_width / 2, 40, &sign_title, WHITE, true, gui_scale);

    let active_idx = state.active_line();
    let show_markers = state.is_cursor_visible();
    for line_idx in 0..SIGN_LINE_COUNT {
        let raw = &state.lines[line_idx];
        let text_y = by + 7 + (line_idx as i32) * SIGN_LINE_STRIDE_Y;
        if line_idx == active_idx && show_markers {
            let decorated = format!("> {raw} <");
            // Exact TileEntitySignRenderer.java:79-80: unshadowed black centered text.
            push_centered_text(&mut out, gui_width / 2, text_y, &decorated, BLACK, false, gui_scale);
        } else if !raw.is_empty() {
            push_centered_text(&mut out, gui_width / 2, text_y, raw, BLACK, false, gui_scale);
        }
    }

    let done_text_color = button_text_color(true, done_hovered);
    let done_label = crate::i18n_bridge::tr("gui.done", "Done");
    push_centered_button_label(&mut out, dx, dy, dw, dh, &done_label, done_text_color, gui_scale);

    out.prune_empty();
    out
}

// ============================================================================
// 3. Command Block Screen (`GuiCommandBlock.java`)
// ============================================================================

/// Interactive buttons on the vanilla 1.8.9 `GuiCommandBlock` screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandBlockButton {
    /// `"Done"` (`id = 0`, `(sw/2 - 154, sh/4 + 132, 150, 20)`). Enabled when command is non-blank.
    Done,
    /// `"Cancel"` (`id = 1`, `(sw/2 + 4, sh/4 + 132, 150, 20)`).
    Cancel,
    /// Track-output toggle `"O"` / `"X"` (`id = 4`, `(sw/2 + 130, 150, 20, 20)`).
    ToggleTrackOutput,
}

/// Logical keyboard events handled by [`CommandBlockState::handle_key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandBlockKey {
    /// Delegates cursor movement, selection, and deletion to the focused [`GuiTextField`].
    TextField(TextFieldKey),
    /// Return / Numpad Enter (`28` / `156`): triggers `"Done"` if enabled.
    Enter,
    /// Escape (`1`): triggers `"Cancel"`, restoring initial `track_output`.
    Escape,
}

/// Interactive result produced by clicking or confirming the Command Block screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandBlockAction {
    /// `"Done"` clicked or `Enter` pressed while command is non-blank; ready for
    /// `C17PacketCustomPayload("MC|AdvCdm", ...)`.
    Done {
        command: String,
        track_output: bool,
    },
    /// `"Cancel"` clicked or `Escape` pressed; closes screen without applying command.
    Cancel,
    /// `"O"` / `"X"` toggle clicked; carries the new `track_output` boolean state.
    ToggleTrackOutput(bool),
    /// User clicked inside the command input text box.
    FocusCommandField,
    /// User clicked inside the read-only previous output text box.
    FocusOutputField,
}

/// Complete mutable state for the vanilla 1.8.9 `GuiCommandBlock` screen.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandBlockState {
    /// World block position `(x, y, z)` of the command block (for `MC|AdvCdm` payload).
    pub block_pos: [i32; 3],
    /// Editable command text box (`id = 2`, max `32,767` chars, focused on open).
    pub command_field: GuiTextField,
    /// Read-only previous output text box (`id = 3`, max `32,767` chars, `enabled = false`).
    pub previous_output_field: GuiTextField,
    /// Whether this command block currently tracks previous output (`"O"` vs `"X"`).
    pub track_output: bool,
    /// Snapshot of `track_output` when the screen opened, restored on `"Cancel"`
    /// (`GuiCommandBlock.java:20, 46, 60`: `field_175389_t`).
    pub initial_track_output: bool,
    /// Stored last command execution output text (restored into `previous_output_field` when
    /// toggling output tracking back on).
    pub last_output: Option<String>,
}

impl Default for CommandBlockState {
    fn default() -> Self {
        Self::new([0, 0, 0], "", None, true)
    }
}

impl CommandBlockState {
    /// Creates a vanilla 1.8.9 `GuiCommandBlock` state matching `GuiCommandBlock.initGui`.
    pub fn new(
        block_pos: [i32; 3],
        initial_command: &str,
        last_output: Option<String>,
        track_output: bool,
    ) -> Self {
        let mut command_field = GuiTextField::new(2, 0, 50, COMMAND_BLOCK_INPUT_WIDTH, 20);
        command_field.set_max_string_length(COMMAND_BLOCK_MAX_LEN);
        command_field.set_focused(true);
        command_field.set_text(initial_command);

        let mut previous_output_field =
            GuiTextField::new(3, 0, 150, COMMAND_BLOCK_OUTPUT_WIDTH, 20);
        previous_output_field.set_max_string_length(COMMAND_BLOCK_MAX_LEN);
        previous_output_field.enabled = false;
        previous_output_field.set_text("-");

        let mut state = Self {
            block_pos,
            command_field,
            previous_output_field,
            track_output,
            initial_track_output: track_output,
            last_output,
        };
        state.refresh_output_field();
        state
    }

    /// Returns the current command string.
    #[inline]
    pub fn command(&self) -> &str {
        self.command_field.text()
    }

    /// Returns the currently displayed previous output text (`last_output` or `"-"`).
    #[inline]
    pub fn previous_output_text(&self) -> &str {
        self.previous_output_field.text()
    }

    /// Returns `true` when `"Done"` is enabled (`!command.trim().is_empty()`,
    /// `GuiCommandBlock.java:48, 85`).
    #[inline]
    pub fn is_done_enabled(&self) -> bool {
        crate::components::command_block::can_submit(&self.command_field)
    }

    /// Returns the exact label displayed on the track-output toggle button (`"O"` or `"X"`,
    /// `GuiCommandBlock.java:130, 135`).
    #[inline]
    pub const fn track_output_label(&self) -> &'static str {
        crate::components::command_block::output_toggle_label(self.track_output)
    }

    /// Synchronizes both [`GuiTextField`] rectangles to `res` (`GuiCommandBlock.initGui`).
    pub fn sync_layout(&mut self, res: ScaledResolution) {
        self.command_field.set_gui_rect(command_block_command_field_rect(res));
        self.previous_output_field.set_gui_rect(command_block_output_field_rect(res));
    }

    /// Updates `previous_output_field` text from `track_output` and `last_output`, matching
    /// `GuiCommandBlock.func_175388_a` (`GuiCommandBlock.java:128-138`).
    pub fn refresh_output_field(&mut self) {
        if self.track_output {
            if let Some(ref output) = self.last_output {
                self.previous_output_field.set_text(output);
            }
        } else {
            self.previous_output_field.set_text("-");
        }
    }

    /// Toggles `track_output` and updates `previous_output_field` (`GuiCommandBlock.java:74-77`).
    pub fn toggle_track_output(&mut self) -> bool {
        self.track_output = !self.track_output;
        self.refresh_output_field();
        self.track_output
    }

    /// Handles a typed character in the focused command field (`GuiCommandBlock.java:83-85`).
    pub fn handle_char(&mut self, ch: char) -> bool {
        self.command_field.handle_char(ch)
    }

    /// Handles a logical key press matching `GuiCommandBlock.java:82-91`.
    pub fn handle_key(
        &mut self,
        key: CommandBlockKey,
        shift: bool,
        ctrl: bool,
    ) -> Option<CommandBlockAction> {
        match key {
            CommandBlockKey::TextField(tf_key) => {
                self.command_field.handle_key(tf_key, shift, ctrl);
                self.previous_output_field.handle_key(tf_key, shift, ctrl);
                None
            }
            CommandBlockKey::Enter => {
                if self.is_done_enabled() {
                    if !self.track_output {
                        self.last_output = None;
                    }
                    Some(CommandBlockAction::Done {
                        command: self.command_field.text().to_string(),
                        track_output: self.track_output,
                    })
                } else {
                    None
                }
            }
            CommandBlockKey::Escape => {
                self.track_output = self.initial_track_output;
                self.refresh_output_field();
                Some(CommandBlockAction::Cancel)
            }
        }
    }

    /// Handles a mouse click at physical display pixels `(mouse_x_px, mouse_y_px)`, updating text
    /// field focus/cursor placement and applying toggle/cancel/done state transitions.
    pub fn handle_click(
        &mut self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> Option<CommandBlockAction> {
        self.sync_layout(res);
        if let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px) {
            self.command_field.mouse_clicked_gui(mouse_gui_x, mouse_gui_y, 0);
            self.previous_output_field.mouse_clicked_gui(mouse_gui_x, mouse_gui_y, 0);
        }

        let action = command_block_click_at(res, self, mouse_x_px, mouse_y_px)?;
        match &action {
            CommandBlockAction::ToggleTrackOutput(_) => {
                let updated = self.toggle_track_output();
                Some(CommandBlockAction::ToggleTrackOutput(updated))
            }
            CommandBlockAction::Cancel => {
                self.track_output = self.initial_track_output;
                self.refresh_output_field();
                Some(CommandBlockAction::Cancel)
            }
            CommandBlockAction::Done { .. } => {
                if !self.track_output {
                    self.last_output = None;
                }
                Some(action)
            }
            CommandBlockAction::FocusCommandField | CommandBlockAction::FocusOutputField => {
                Some(action)
            }
        }
    }
}

/// Returns the exact vanilla 1.8.9 `(x, y, w, h)` rect in scaled GUI pixels for a
/// `GuiCommandBlock` button (`GuiCommandBlock.java:35-37`).
#[inline]
pub const fn command_block_button_rect(
    res: ScaledResolution,
    button: CommandBlockButton,
) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let action_y = (res.scaled_height as i32) / 4 + 120 + 12;
    match button {
        CommandBlockButton::Done => (
            gui_center_x - 4 - COMMAND_BLOCK_BUTTON_WIDTH,
            action_y,
            COMMAND_BLOCK_BUTTON_WIDTH,
            BUTTON_HEIGHT,
        ),
        CommandBlockButton::Cancel => (
            gui_center_x + 4,
            action_y,
            COMMAND_BLOCK_BUTTON_WIDTH,
            BUTTON_HEIGHT,
        ),
        CommandBlockButton::ToggleTrackOutput => (
            gui_center_x + 150 - COMMAND_BLOCK_TOGGLE_SIZE,
            150,
            COMMAND_BLOCK_TOGGLE_SIZE,
            COMMAND_BLOCK_TOGGLE_SIZE,
        ),
    }
}

/// Returns the exact vanilla 1.8.9 command input box rect `(sw/2 - 150, 50, 300, 20)`
/// (`GuiCommandBlock.java:38`).
#[inline]
pub const fn command_block_command_field_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    (gui_center_x - 150, 50, COMMAND_BLOCK_INPUT_WIDTH, 20)
}

/// Returns the exact vanilla 1.8.9 previous output box rect `(sw/2 - 150, 150, 276, 20)`
/// (`GuiCommandBlock.java:42`).
#[inline]
pub const fn command_block_output_field_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    (gui_center_x - 150, 150, COMMAND_BLOCK_OUTPUT_WIDTH, 20)
}

/// Hit-tests a mouse click on the vanilla 1.8.9 Command Block screen (`GuiCommandBlock`).
///
/// - `"Done"` returns `Some(CommandBlockAction::Done { .. })` only when `state.is_done_enabled()`.
/// - `"Cancel"` returns `Some(CommandBlockAction::Cancel)`.
/// - `"O"`/`"X"` toggle returns `Some(CommandBlockAction::ToggleTrackOutput(!state.track_output))`.
/// - Command / previous-output boxes return `FocusCommandField` / `FocusOutputField`.
pub fn command_block_click_at(
    res: ScaledResolution,
    state: &CommandBlockState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<CommandBlockAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;

    let output = crate::components::command_block::Output::Field(&state.previous_output_field);
    if let Some(button) = output.button_at(res, mouse_gui_x, mouse_gui_y) {
        return match button {
            CommandBlockButton::Done => state.is_done_enabled().then(|| CommandBlockAction::Done {
                command: state.command().to_string(),
                track_output: state.track_output,
            }),
            CommandBlockButton::Cancel => Some(CommandBlockAction::Cancel),
            CommandBlockButton::ToggleTrackOutput => Some(CommandBlockAction::ToggleTrackOutput(!state.track_output)),
        };
    }

    let (fx, fy, fw, fh) = command_block_command_field_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, fx, fy, fw, fh) {
        return Some(CommandBlockAction::FocusCommandField);
    }

    if !state.previous_output_text().is_empty() {
        let (ox, oy, ow, oh) = command_block_output_field_rect(res);
        if point_in_rect(mouse_gui_x, mouse_gui_y, ox, oy, ow, oh) {
            return Some(CommandBlockAction::FocusOutputField);
        }
    }

    None
}

/// Builds the 1-to-1 vanilla 1.8.9 `GuiCommandBlock` screen into [`ScreenDrawBatches`].
///
/// Renders:
/// 1. Vanilla darkened world backdrop (`#C0101010` -> `#D0101010`).
/// 2. Centered `"Set Console Command for Block"` title at `y = 20` and `"Console Command"`
///    label at `(sw/2 - 150, 37)`.
/// 3. Command input [`GuiTextField`] at `(sw/2 - 150, 50, 300, 20)` with blinking cursor.
/// 4. Four `@p`/`@r`/`@a`/`@e` selector hint lines at `y = 75, 84, 93, 102`.
/// 5. `"Previous Output"` label at `y = 136` and read-only `#707070` [`GuiTextField`] at
///    `(sw/2 - 150, 150, 276, 20)` (when non-empty).
/// 6. Vanilla `widgets.png` `"Done"`, `"Cancel"`, and `"O"`/`"X"` toggle buttons.
pub fn build_command_block_screen(
    res: ScaledResolution,
    state: &CommandBlockState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    elapsed_secs: f64,
) -> ScreenDrawBatches {
    crate::components::command_block::Output::Field(&state.previous_output_field).screen(
        res, &state.command_field, state.track_output, mouse_x_px, mouse_y_px, elapsed_secs,
    )
}

// ============================================================================
// Internal Shared Helpers
// ============================================================================

/// Exact vanilla 1.8.9 `ChatAllowedCharacters.isAllowedCharacter` (`ch != '§' && ch >= ' ' && ch != 127`).
#[inline]
const fn is_allowed_chat_char(ch: char) -> bool {
    ch != '§' && ch >= ' ' && ch != '\u{7f}'
}

#[inline]
fn push_centered_text(
    out: &mut ScreenDrawBatches,
    center_gx: i32,
    gy: i32,
    text: &str,
    color: [f32; 4],
    shadow: bool,
    gui_scale: f32,
) {
    let w = measure_unicode_text(1.0, text);
    let x = ((center_gx as f32) - w * 0.5) * gui_scale;
    push_screen_text(out, x, (gy as f32) * gui_scale, gui_scale, text, color, shadow);
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn test_res() -> ScaledResolution {
        // 1280x720 at GUI scale 2 -> 640x360 scaled GUI pixels.
        ScaledResolution::new(1280, 720, 2, false)
    }

    fn test_res_1x() -> ScaledResolution {
        ScaledResolution::new(800, 600, 1, false)
    }

    fn assert_valid_batches(batches: &ScreenDrawBatches) {
        for (tex, list) in &batches.batches {
            assert!(
                !list.is_empty(),
                "pruned ScreenDrawBatches must not contain empty {tex:?} batch"
            );
            assert_eq!(list.vertices.len() % 4, 0);
            assert_eq!(list.indices.len() % 6, 0);
            assert_eq!(list.vertices.len(), list.quad_count() * 4);
            let vc = list.vertices.len() as u32;
            for &idx in &list.indices {
                assert!(idx < vc, "index {idx} out of bounds ({vc}) in {tex:?}");
            }
            for (i, v) in list.vertices.iter().enumerate() {
                assert!(v.pos[0].is_finite(), "{tex:?} v[{i}].pos.x non-finite");
                assert!(v.pos[1].is_finite(), "{tex:?} v[{i}].pos.y non-finite");
                assert!(v.uv[0].is_finite(), "{tex:?} v[{i}].uv.x non-finite");
                assert!(v.uv[1].is_finite(), "{tex:?} v[{i}].uv.y non-finite");
                for c in 0..4 {
                    assert!(
                        v.color[c].is_finite() && (0.0..=1.0).contains(&v.color[c]),
                        "{tex:?} v[{i}].color[{c}] invalid: {}",
                        v.color[c]
                    );
                }
            }
        }
    }

    // --- 1. 3D-Projected Nametags Tests ---

    #[test]
    fn nametag_exact_plate_geometry_and_color() {
        let res = test_res_1x();
        let entry = NametagEntry::new(400.0, 300.0, "Steve", 12.0);
        let batches = build_nametags_overlay(res, &[entry]);
        assert_valid_batches(&batches);

        // First batch is Solid plate, second batch is FontAscii glyphs.
        assert_eq!(batches.batches.len(), 2);
        assert_eq!(batches.batches[0].0, ScreenTexture::Solid);
        assert_eq!(batches.batches[1].0, ScreenTexture::FontAscii);

        let plate = &batches.batches[0].1;
        assert_eq!(plate.quad_count(), 1);
        let w = measure_unicode_text(1.0, "Steve");
        let v0 = plate.vertices[0];
        let v2 = plate.vertices[2];

        // Exact vanilla plate bounds: x - w/2 - 1 .. x + w/2 + 1, height 9px above y_px.
        assert!((v0.pos[0] - (400.0 - w * 0.5 - 1.0)).abs() < 1e-4);
        assert!((v2.pos[0] - (400.0 + w * 0.5 + 1.0)).abs() < 1e-4);
        assert!((v0.pos[1] - (300.0 - 9.0)).abs() < 1e-4);
        assert!((v2.pos[1] - 300.0).abs() < 1e-4);
        assert_eq!(v0.color, [0.0, 0.0, 0.0, 0.25]);

        // Font glyphs are unshadowed (5 glyphs = 5 quads) at full white opacity.
        let font = &batches.batches[1].1;
        assert_eq!(font.quad_count(), 5);
        assert!((font.vertices[0].pos[0] - (400.0 - w * 0.5)).abs() < 1e-4);
        assert!((font.vertices[0].pos[1] - (300.0 - 8.0)).abs() < 1e-4);
        assert_eq!(font.vertices[0].color, NAMETAG_TEXT_COLOR);
    }

    #[test]
    fn nametag_sneaking_opacity_distance_cutoff_and_formatting_codes() {
        let res = test_res_1x();
        let sneaking_visible = NametagEntry::new(200.0, 200.0, "§aAlex", 20.0)
            .with_team(Some("§c[RED] "), Some(" §7[5]"))
            .with_below_name("20 ❤")
            .with_sneaking(true);
        let sneaking_too_far = NametagEntry::new(300.0, 200.0, "FarSneak", 32.0).with_sneaking(true);
        let standing_too_far = NametagEntry::new(350.0, 200.0, "FarStand", 64.0);

        assert!(sneaking_visible.is_within_render_distance());
        assert!(!sneaking_visible.should_show_below_name());
        assert!(!sneaking_too_far.is_within_render_distance());
        assert!(!standing_too_far.is_within_render_distance());

        let batches = build_nametags_overlay(
            res,
            &[sneaking_visible, sneaking_too_far, standing_too_far],
        );
        assert_valid_batches(&batches);

        // Only 1 solid plate (sneaking suppresses BELOW_NAME and far entries are culled).
        assert_eq!(batches.batches[0].0, ScreenTexture::Solid);
        assert_eq!(batches.batches[0].1.quad_count(), 1);

        // Every glyph inherits sneaking alpha 32/255 while preserving §c / §a / §7 RGB colors.
        let font = &batches.batches[1].1;
        assert!(!font.is_empty());
        let expected_alpha = 32.0 / 255.0;
        for v in &font.vertices {
            assert!((v.color[3] - expected_alpha).abs() < 1e-5);
        }
        // First visible glyph '[' uses §c (red: 0xFF5555).
        assert!((font.vertices[0].color[0] - 1.0).abs() < 1e-5);
        assert!((font.vertices[0].color[1] - (85.0 / 255.0)).abs() < 1e-5);
        assert!((font.vertices[0].color[2] - (85.0 / 255.0)).abs() < 1e-5);
    }

    #[test]
    fn nametag_below_name_scoreboard_distance_threshold_and_stacking() {
        let res = test_res_1x();

        // Within 10 blocks -> renders both primary name and BELOW_NAME line.
        let near = NametagEntry::new(400.0, 300.0, "Steve", 9.9).with_below_name("20 ❤");
        assert!(near.should_show_below_name());
        let near_batches = build_nametags_overlay(res, &[near]);
        assert_valid_batches(&near_batches);
        let solid = &near_batches.batches[0].1;
        assert_eq!(solid.quad_count(), 2, "expected main plate + below_name plate");

        // Main plate sits exactly 9 * 1.15 = 10.35px above the below_name plate.
        let main_top_y = solid.vertices[0].pos[1];
        let below_top_y = solid.vertices[4].pos[1];
        assert!((below_top_y - (300.0 - 9.0)).abs() < 1e-4);
        assert!(((below_top_y - main_top_y) - NAMETAG_BELOW_NAME_LINE_OFFSET).abs() < 1e-4);

        // At 10.0 blocks (distanceSq == 100.0, not < 100.0) -> BELOW_NAME hidden.
        let far = NametagEntry::new(400.0, 300.0, "Steve", 10.0).with_below_name("20 ❤");
        assert!(!far.should_show_below_name());
        let far_batches = build_nametags_overlay(res, &[far]);
        assert_valid_batches(&far_batches);
        assert_eq!(far_batches.batches[0].1.quad_count(), 1);
    }

    #[test]
    fn nametag_back_to_front_sorting_and_nan_safety() {
        let res = test_res();
        let near = NametagEntry::new(640.0, 360.0, "Near", 5.0);
        let far = NametagEntry::new(640.0, 360.0, "FarPlayer", 25.0);
        let hostile = NametagEntry::new(f32::NAN, f32::INFINITY, "Bad", f32::NAN);

        let batches = build_nametags_overlay(res, &[near, hostile, far]);
        assert_valid_batches(&batches);
        // 2 visible entries -> 4 alternating batches (Solid, Font, Solid, Font): Far first, Near last.
        assert_eq!(batches.batches.len(), 4);
        let first_plate_w =
            batches.batches[0].1.vertices[2].pos[0] - batches.batches[0].1.vertices[0].pos[0];
        let second_plate_w =
            batches.batches[2].1.vertices[2].pos[0] - batches.batches[2].1.vertices[0].pos[0];
        // "FarPlayer" is wider than "Near", verifying farthest-first painter's order.
        assert!(first_plate_w > second_plate_w);
    }

    // --- 2. Sign Editor Screen (`GuiEditSign`) Tests ---

    #[test]
    fn sign_editor_navigation_char_limits_and_backspace() {
        let mut sign = SignEditorState::new([10, 64, -20], true);
        assert_eq!(sign.active_line(), 0);
        assert!(sign.is_cursor_visible());

        // Up wraps 0 -> 3; Down/Enter wrap 3 -> 0 -> 1.
        assert_eq!(sign.handle_key(SignEditorKey::Up), None);
        assert_eq!(sign.active_line(), 3);
        assert_eq!(sign.handle_key(SignEditorKey::Enter), None);
        assert_eq!(sign.active_line(), 0);
        assert_eq!(sign.handle_key(SignEditorKey::Down), None);
        assert_eq!(sign.active_line(), 1);

        // Character input enforces ONLY vanilla 90px width limit (`GuiEditSign.java:76`) and rejects disallowed chars.
        assert!(!sign.handle_char('§'));
        assert!(!sign.handle_char('\n'));
        assert!(!sign.handle_char('\u{7f}'));
        for ch in "ABCDEFGHIJKLMNO".chars() {
            assert!(sign.handle_char(ch), "expected '{ch}' to fit within 90px");
        }
        assert_eq!(sign.lines[1], "ABCDEFGHIJKLMNO"); // 14*6 + 4('I') = 88px
        assert!(!sign.handle_char('P'), "88+6 = 94px must exceed 90px vanilla sign cap");
        assert!(sign.handle_char('i'), "88+2 = 90px must fit within 90px vanilla sign cap (GuiEditSign.java:76)");
        assert!(!sign.handle_char('i'), "90+2 = 92px must exceed 90px vanilla sign cap");

        // Narrow 'i' (2px each): 45 * 2 = 90px fits with NO artificial 15-char cap; 46th = 92px rejected.
        sign.edit_line = 3;
        for n in 1..=45 {
            assert!(
                sign.handle_char('i'),
                "narrow 'i' #{n} ({}px) must fit within 90px without any 15-char cap",
                n * 2
            );
        }
        assert_eq!(sign.lines[3].len(), 45);
        assert!(!sign.handle_char('i'), "46th 'i' (92px) must exceed 90px vanilla cap");

        // Wide '@' (7px each): 12 * 7 = 84px fits, 13 * 7 = 91px > 90px rejected.
        sign.edit_line = 2;
        for _ in 0..12 {
            assert!(sign.handle_char('@'));
        }
        assert!(!sign.handle_char('@'), "91px must exceed 90px vanilla sign width cap");

        // Backspace pops last char safely (and is a no-op on empty line).
        sign.handle_key(SignEditorKey::Backspace);
        assert_eq!(sign.lines[2].len(), 11);
        sign.edit_line = 0;
        sign.handle_key(SignEditorKey::Backspace);
        assert!(sign.lines[0].is_empty());

        // Escape commits all 4 lines ready for C12PacketUpdateSign.
        let action = sign.handle_key(SignEditorKey::Escape);
        assert_eq!(action, Some(SignEditorAction::Done(sign.lines.clone())));
    }

    #[test]
    fn sign_editor_blink_cadence_layout_and_click_handling() {
        let _i18n_guard = crate::i18n_bridge::test_read_guard();
        let res = test_res(); // 640x360 scaled GUI
        let mut sign = SignEditorState::with_lines(
            [1, 70, 2],
            true,
            ["Line 1", "Line 2", "Line 3", "Line 4"],
        );

        // Exact Done button rect: (640/2 - 100, 360/4 + 120, 200, 20) = (220, 210, 200, 20).
        let (dx, dy, dw, dh) = sign_editor_done_button_rect(res);
        assert_eq!((dx, dy, dw, dh), (220, 210, 200, 20));

        // Clicking line 2 selects edit_line = 2.
        let (lx, ly, lw, lh) = sign_editor_line_rect(res, 2).unwrap();
        let line_click = sign.handle_click(
            res,
            ((lx + lw / 2) * 2) as f32,
            ((ly + lh / 2) * 2) as f32,
        );
        assert_eq!(line_click, Some(SignEditorAction::SelectLine(2)));
        assert_eq!(sign.active_line(), 2);

        // Clicking Done returns SignEditorAction::Done with all 4 lines.
        let done_click = sign_editor_click_at(
            res,
            &sign,
            ((dx + dw / 2) * 2) as f32,
            ((dy + dh / 2) * 2) as f32,
        );
        assert_eq!(
            done_click,
            Some(SignEditorAction::Done([
                "Line 1".into(),
                "Line 2".into(),
                "Line 3".into(),
                "Line 4".into(),
            ]))
        );

        // Cursor blink toggles every 6 ticks (`updateCounter / 6 % 2 == 0`).
        assert!(sign.is_cursor_visible());
        let with_markers = build_sign_editor_screen(res, &sign, 0.0, 0.0);
        assert_valid_batches(&with_markers);
        for _ in 0..6 {
            sign.tick();
        }
        assert!(!sign.is_cursor_visible());
        let without_markers = build_sign_editor_screen(res, &sign, 0.0, 0.0);
        assert_valid_batches(&without_markers);

        // With `> ` and ` <` markers active, FontAscii emits 2 extra glyph quads ('>' and '<').
        let font_quads = |b: &ScreenDrawBatches| -> usize {
            b.batches
                .iter()
                .filter(|(t, _)| *t == ScreenTexture::FontAscii)
                .map(|(_, l)| l.quad_count())
                .sum()
        };
        assert_eq!(font_quads(&with_markers) - font_quads(&without_markers), 2);
    }

    // --- 3. Command Block Screen (`GuiCommandBlock`) Tests ---

    #[test]
    fn command_block_exact_layout_rects_and_max_length() {
        let res = test_res(); // 640x360 scaled GUI
        assert_eq!(
            command_block_button_rect(res, CommandBlockButton::Done),
            (166, 222, 150, 20)
        );
        assert_eq!(
            command_block_button_rect(res, CommandBlockButton::Cancel),
            (324, 222, 150, 20)
        );
        assert_eq!(
            command_block_button_rect(res, CommandBlockButton::ToggleTrackOutput),
            (450, 150, 20, 20)
        );
        assert_eq!(command_block_command_field_rect(res), (170, 50, 300, 20));
        assert_eq!(command_block_output_field_rect(res), (170, 150, 276, 20));

        let cb = CommandBlockState::new([0, 64, 0], "", None, true);
        assert_eq!(cb.command_field.max_string_length, 32_767);
        assert_eq!(cb.previous_output_field.max_string_length, 32_767);
        assert!(cb.command_field.is_focused);
        assert!(cb.command_field.enabled);
        assert!(!cb.previous_output_field.enabled);
        assert_eq!(cb.previous_output_text(), "-");
        assert_eq!(cb.track_output_label(), "O");
        assert!(!cb.is_done_enabled());
    }

    #[test]
    fn command_block_editing_output_toggle_done_and_cancel() {
        let res = test_res();
        let mut cb = CommandBlockState::new(
            [12, 65, -4],
            "   ",
            Some("Teleported Steve to 0, 64, 0".into()),
            true,
        );

        // Whitespace-only command keeps Done disabled.
        assert!(!cb.is_done_enabled());
        let (dx, dy, dw, dh) = command_block_button_rect(res, CommandBlockButton::Done);
        assert_eq!(
            command_block_click_at(res, &cb, ((dx + dw / 2) * 2) as f32, ((dy + dh / 2) * 2) as f32),
            None
        );
        assert_eq!(cb.handle_key(CommandBlockKey::Enter, false, false), None);

        // Toggle O -> X switches output text to "-", and X -> O restores last_output.
        assert_eq!(cb.previous_output_text(), "Teleported Steve to 0, 64, 0");
        let (tx, ty, tw, th) =
            command_block_button_rect(res, CommandBlockButton::ToggleTrackOutput);
        let t1 = cb.handle_click(res, ((tx + tw / 2) * 2) as f32, ((ty + th / 2) * 2) as f32);
        assert_eq!(t1, Some(CommandBlockAction::ToggleTrackOutput(false)));
        assert_eq!(cb.track_output_label(), "X");
        assert_eq!(cb.previous_output_text(), "-");

        // Cancel restores initial_track_output (`true`) and previous output text.
        let (cx, cy, cw, ch) = command_block_button_rect(res, CommandBlockButton::Cancel);
        let cancel = cb.handle_click(res, ((cx + cw / 2) * 2) as f32, ((cy + ch / 2) * 2) as f32);
        assert_eq!(cancel, Some(CommandBlockAction::Cancel));
        assert!(cb.track_output);
        assert_eq!(cb.track_output_label(), "O");
        assert_eq!(cb.previous_output_text(), "Teleported Steve to 0, 64, 0");

        // Select all & replace with a real command, then press Enter -> Done.
        cb.command_field.set_focused(true);
        cb.handle_key(CommandBlockKey::TextField(TextFieldKey::SelectAll), false, true);
        for ch in "/tp @p 0 100 0".chars() {
            assert!(cb.handle_char(ch));
        }
        assert!(cb.is_done_enabled());

        let done = cb.handle_key(CommandBlockKey::Enter, false, false);
        assert_eq!(
            done,
            Some(CommandBlockAction::Done {
                command: "/tp @p 0 100 0".into(),
                track_output: true,
            })
        );
    }

    #[test]
    fn command_block_screen_builds_valid_geometry_in_both_modes() {
        let _i18n_guard = crate::i18n_bridge::test_read_guard();
        let res = test_res();
        let mut cb = CommandBlockState::new(
            [0, 64, 0],
            "/say Hello @a",
            Some("[12:00:00] [@] Hello Steve".into()),
            true,
        );

        let batches_on = build_command_block_screen(res, &cb, 350.0, 450.0, 0.1);
        assert_valid_batches(&batches_on);
        assert!(batches_on.total_quad_count() > 80);

        cb.toggle_track_output();
        let batches_off = build_command_block_screen(res, &cb, 910.0, 310.0, 0.4);
        assert_valid_batches(&batches_off);

        // Zero resolution returns empty cleanly.
        let empty =
            build_command_block_screen(ScaledResolution::new(0, 0, 1, false), &cb, 0.0, 0.0, 0.0);
        assert!(empty.is_empty());

        // Escape cancels and restores initial_track_output (`true`).
        assert_eq!(cb.handle_key(CommandBlockKey::Escape, false, false), Some(CommandBlockAction::Cancel));
        assert!(cb.track_output);
        assert_eq!(cb.track_output_label(), "O");

        // Wall sign omits the standing wooden post (fewer solid quads than standing sign).
        let standing = SignEditorState::new([0, 64, 0], true);
        let wall = SignEditorState::new([0, 64, 0], false);
        let standing_b = build_sign_editor_screen(res, &standing, 0.0, 0.0);
        let wall_b = build_sign_editor_screen(res, &wall, 0.0, 0.0);
        assert_valid_batches(&standing_b);
        assert_valid_batches(&wall_b);
        assert!(standing_b.total_quad_count() > wall_b.total_quad_count());

        // Vanilla deadmau5 easter egg shifts label 10px upward (`Render.java:280-282`).
        let normal_tag = build_nametags_overlay(
            test_res_1x(),
            &[NametagEntry::new(400.0, 300.0, "Notch", 8.0)],
        );
        let deadmau5_tag = build_nametags_overlay(
            test_res_1x(),
            &[NametagEntry::new(400.0, 300.0, "deadmau5", 8.0)],
        );
        assert_valid_batches(&deadmau5_tag);
        let normal_y = normal_tag.batches[0].1.vertices[0].pos[1];
        let deadmau5_y = deadmau5_tag.batches[0].1.vertices[0].pos[1];
        assert!(((normal_y - deadmau5_y) - 10.0).abs() < 1e-4);
    }

    #[test]
    fn sign_editor_emits_authentic_sign_png_uvs_with_zero_synthetic_plank_solids() {
        let res = test_res();
        let standing = SignEditorState::with_lines([0, 64, 0], true, ["Hello", "World", "", ""]);
        let wall = SignEditorState::with_lines([0, 64, 0], false, ["Hello", "World", "", ""]);

        let standing_b = build_sign_editor_screen(res, &standing, 0.0, 0.0);
        let wall_b = build_sign_editor_screen(res, &wall, 0.0, 0.0);
        assert_valid_batches(&standing_b);
        assert_valid_batches(&wall_b);

        // Both modes emit ONLY 1 Solid quad (the darkened screen backdrop) — ZERO synthetic oak plank quads!
        let solid_count = |b: &ScreenDrawBatches| -> usize {
            b.batches
                .iter()
                .filter(|(t, _)| *t == ScreenTexture::Solid)
                .map(|(_, l)| l.quad_count())
                .sum()
        };
        assert_eq!(solid_count(&standing_b), 1, "standing sign must emit 0 synthetic plank/post Solid quads");
        assert_eq!(solid_count(&wall_b), 1, "wall sign must emit 0 synthetic plank Solid quads");

        // Standing sign emits 2 textured `EntitySign` quads: post (`u:2..4, v:16..30`) + board (`u:2..26, v:2..14`).
        let standing_sign = standing_b
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::EntitySign)
            .map(|(_, l)| l)
            .expect("standing sign must emit ScreenTexture::EntitySign batch");
        assert_eq!(standing_sign.quad_count(), 2);
        assert_eq!(standing_sign.vertices[0].uv, [UV_SIGN_POST_FRONT[0], UV_SIGN_POST_FRONT[1]]);
        assert_eq!(standing_sign.vertices[2].uv, [UV_SIGN_POST_FRONT[2], UV_SIGN_POST_FRONT[3]]);
        assert_eq!(standing_sign.vertices[4].uv, [UV_SIGN_BOARD_FRONT[0], UV_SIGN_BOARD_FRONT[1]]);
        assert_eq!(standing_sign.vertices[6].uv, [UV_SIGN_BOARD_FRONT[2], UV_SIGN_BOARD_FRONT[3]]);

        // Wall sign emits 1 textured `EntitySign` quad: board front (`u:2..26, v:2..14`) only.
        let wall_sign = wall_b
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::EntitySign)
            .map(|(_, l)| l)
            .expect("wall sign must emit ScreenTexture::EntitySign batch");
        assert_eq!(wall_sign.quad_count(), 1);
        assert_eq!(wall_sign.vertices[0].uv, [UV_SIGN_BOARD_FRONT[0], UV_SIGN_BOARD_FRONT[1]]);
        assert_eq!(wall_sign.vertices[2].uv, [UV_SIGN_BOARD_FRONT[2], UV_SIGN_BOARD_FRONT[3]]);
    }
}
