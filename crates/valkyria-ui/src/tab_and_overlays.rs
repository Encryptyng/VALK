//! 1-to-1 port of vanilla Minecraft 1.8.9 `GuiPlayerTabOverlay` and `GuiIngame` overlays:
//! - Player Tab List (`GuiPlayerTabOverlay.renderPlayerlist`, up to 4×20 = 80 players,
//!   header/footer, per-entry bars, optional scores, and exact 5-level `icons.png` ping bars)
//! - Title & Subtitle (`4x` / `2x` centered with smooth fade-in / stay / fade-out alpha),
//!   Action Bar (`sh - 68`), and Held Item Name (`sh - 59`)
//! - Boss Health Bar (`GuiIngame.renderBossHealth`, `icons.png` `(0, 74, 182, 5)` / `(0, 79, w, 5)`)
//! - Exact 1.8.9 `icons.png` heart UVs for Normal, Poison, Wither, Hardcore, and hurt blink
//! - Fullscreen gameplay status tints (fire, underwater, hurt flash, Nether portal)

use crate::components::{push_scaled_rect, push_scaled_textured_rect};
use crate::quad::{UiDrawList, measure_unicode_text};
use crate::screens::{ScreenDrawBatches, ScreenTexture};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};

// ============================================================================
// Exact 1.8.9 Constants (`GuiPlayerTabOverlay.java` & `GuiIngame.java`)
// ============================================================================

/// Maximum number of players shown in the vanilla 1.8.9 tab list (`4 × 20 = 80`).
pub const TAB_MAX_PLAYERS: usize = 80;
/// Maximum rows per column in the vanilla 1.8.9 tab list (`GuiPlayerTabOverlay.java:71`).
pub const TAB_MAX_ROWS: usize = 20;
/// Maximum number of columns in the vanilla 1.8.9 tab list.
pub const TAB_MAX_COLS: usize = 4;
/// Horizontal pixel gap between tab list columns (`GuiPlayerTabOverlay.java:88,126`).
pub const TAB_COL_GAP: i32 = 5;
/// Vertical stride per player row in scaled GUI pixels (`GuiPlayerTabOverlay.java:121,127`).
pub const TAB_ROW_HEIGHT: i32 = 9;
/// Height of each individual entry highlight bar (`GuiPlayerTabOverlay.java:128`).
pub const TAB_ENTRY_HEIGHT: i32 = 8;
/// Initial Y offset of the tab list from the top of the screen (`GuiPlayerTabOverlay.java:89`).
pub const TAB_TOP_Y: i32 = 10;
/// Vanilla 1.8.9 8×8 player skin head icon size in scaled GUI pixels (`GuiPlayerTabOverlay.java:145`).
pub const TAB_HEAD_SIZE: i32 = 8;
/// Horizontal column width & name X shift when player heads are shown (`8px` icon + `1px` gap,
/// `GuiPlayerTabOverlay.java:87, 152`).
pub const TAB_HEAD_STRIDE: i32 = 9;

/// Vanilla tab list outer dark backdrop (`0x80000000` / `-2147483648`).
pub const TAB_BACKDROP_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 128.0 / 255.0];
/// Vanilla tab list per-entry translucent bar (`0x20FFFFFF` / `553648127`).
pub const TAB_ENTRY_BG_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 32.0 / 255.0];
/// Vanilla spectator name tint in tab list (`0x90FFFFFF` / `-1862270977`).
pub const TAB_SPECTATOR_TEXT_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 144.0 / 255.0];
/// Spectator gamemode ID in Minecraft 1.8.9 (`WorldSettings.GameType.SPECTATOR`).
pub const GAMEMODE_SPECTATOR: u8 = 3;

/// Default vanilla title fade-in duration in ticks (`GuiIngame.java:87`).
pub const DEFAULT_TITLE_FADE_IN: i32 = 10;
/// Default vanilla title stay duration in ticks (`GuiIngame.java:88`).
pub const DEFAULT_TITLE_STAY: i32 = 70;
/// Default vanilla title fade-out duration in ticks (`GuiIngame.java:89`).
pub const DEFAULT_TITLE_FADE_OUT: i32 = 20;

/// Action bar vertical anchor offset from bottom (`sh - 68`, `GuiIngame.java:189`).
pub const ACTION_BAR_Y_OFFSET: i32 = 68;
/// Held item name vertical offset from bottom (`sh - 59`, `GuiIngame.java:364`).
pub const HELD_ITEM_Y_OFFSET: i32 = 59;

/// Boss health bar background `(0, 74, 182, 5)` in `icons.png` (`GuiIngame.java:705`).
pub const UV_BOSS_BAR_BG: [f32; 4] = sprite_uv(0, 74, 182, 5);

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const FONT_LINE_HEIGHT: i32 = 9;

// ============================================================================
// 1. Player Tab List Overlay (`GuiPlayerTabOverlay`)
// ============================================================================

/// Single player row displayed in the vanilla 1.8.9 Tab player list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabPlayerEntry {
    /// Raw username (used for sorting and fallback when `display_name` is `None`).
    pub name: String,
    /// Optional formatted display name (supports Minecraft `§` color codes).
    pub display_name: Option<String>,
    /// Latency in milliseconds (`< 0` displays the no-connection sprite).
    pub ping_ms: i32,
    /// Vanilla gamemode (`0` Survival, `1` Creative, `2` Adventure, `3` Spectator).
    pub gamemode: u8,
    /// Optional tab-list objective integer score displayed right-aligned in yellow.
    pub score: Option<i32>,
    /// Vanilla 1.8.9 scoreboard team name (`ScorePlayerTeam.getRegisteredName()`, `""` if none).
    pub team_name: String,
}

impl TabPlayerEntry {
    /// Returns `display_name` if present, otherwise `name`.
    #[inline]
    pub fn effective_name(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.name)
    }

    /// Returns `true` if this entry is in Spectator mode (`gamemode == 3`).
    #[inline]
    pub const fn is_spectator(&self) -> bool {
        self.gamemode == GAMEMODE_SPECTATOR
    }
}

/// Complete state snapshot for rendering the vanilla 1.8.9 `GuiPlayerTabOverlay`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabListState {
    pub header: Option<String>,
    pub footer: Option<String>,
    pub players: Vec<TabPlayerEntry>,
    /// Whether the active list-slot scoreboard objective renders as vanilla hearts
    /// (`IScoreObjectiveCriteria.EnumRenderType.HEARTS`, `GuiPlayerTabOverlay.java:78, 212`).
    pub tab_objective_is_hearts: bool,
}

/// Optional 8×8 player skin head + hat overlay descriptor paired with a [`TabPlayerEntry`]
/// (`GuiPlayerTabOverlay.java:137-153`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabPlayerHead {
    /// 64×64 skin texture reference (typically [`ScreenTexture::DynamicUiIcon`]).
    pub head_texture: ScreenTexture,
    /// Whether to draw the 8×8 hat overlay (`EnumPlayerModelParts.HAT`, `GuiPlayerTabOverlay.java:146`).
    pub show_hat: bool,
    /// Vertically invert V coordinates (`Dinnerbone`/`Grumm`, `GuiPlayerTabOverlay.java:139-149`).
    pub flip_head: bool,
}

impl TabPlayerHead {
    /// Creates a right-side-up 8×8 player head descriptor with hat overlay enabled.
    #[inline]
    pub const fn new(head_texture: ScreenTexture) -> Self {
        Self {
            head_texture,
            show_hat: true,
            flip_head: false,
        }
    }

    /// Sets whether the 8×8 hat overlay layer is rendered (`EnumPlayerModelParts.HAT`).
    #[inline]
    pub const fn with_hat(mut self, show_hat: bool) -> Self {
        self.show_hat = show_hat;
        self
    }

    /// Sets whether the head + hat V coordinates are vertically inverted (`Dinnerbone` / `Grumm`).
    #[inline]
    pub const fn with_flip(mut self, flip_head: bool) -> Self {
        self.flip_head = flip_head;
        self
    }
}

/// Exact 64×64 skin sheet `[u0, v0, u1, v1]` UV for the 8×8 player face layer
/// (`(8, 8, 8, 8)` normal; `(8, 16, 8, -8)` vertically flipped for `Dinnerbone`/`Grumm`,
/// `GuiPlayerTabOverlay.java:143-145`).
#[inline]
pub const fn tab_head_face_uv(flip_head: bool) -> [f32; 4] {
    if flip_head {
        [8.0 / 64.0, 16.0 / 64.0, 16.0 / 64.0, 8.0 / 64.0]
    } else {
        [8.0 / 64.0, 8.0 / 64.0, 16.0 / 64.0, 16.0 / 64.0]
    }
}

/// Exact 64×64 skin sheet `[u0, v0, u1, v1]` UV for the 8×8 player hat overlay layer
/// (`(40, 8, 8, 8)` normal; `(40, 16, 8, -8)` vertically flipped for `Dinnerbone`/`Grumm`,
/// `GuiPlayerTabOverlay.java:146-150`).
#[inline]
pub const fn tab_head_hat_uv(flip_head: bool) -> [f32; 4] {
    if flip_head {
        [40.0 / 64.0, 16.0 / 64.0, 48.0 / 64.0, 8.0 / 64.0]
    } else {
        [40.0 / 64.0, 8.0 / 64.0, 48.0 / 64.0, 16.0 / 64.0]
    }
}

/// Exact vanilla 1.8.9 `Dinnerbone` / `Grumm` upside-down tab head predicate
/// (`GuiPlayerTabOverlay.java:139-141`).
#[inline]
pub fn tab_head_should_flip(player_name: &str, cape_enabled: bool) -> bool {
    cape_enabled && (player_name == "Dinnerbone" || player_name == "Grumm")
}

/// Maps `ping_ms` to the exact vanilla 1.8.9 `icons.png` ping bar sprite index (`0..=5`).
///
/// Exact `GuiPlayerTabOverlay.drawPing` thresholds:
/// - `< 0` -> `5` (no signal / X)
/// - `0..150` -> `0` (5 bars)
/// - `150..300` -> `1` (4 bars)
/// - `300..600` -> `2` (3 bars)
/// - `600..1000` -> `3` (2 bars)
/// - `>= 1000` -> `4` (1 bar)
#[inline]
pub const fn ping_sprite_index(ping_ms: i32) -> u32 {
    if ping_ms < 0 {
        5
    } else if ping_ms < 150 {
        0
    } else if ping_ms < 300 {
        1
    } else if ping_ms < 600 {
        2
    } else if ping_ms < 1000 {
        3
    } else {
        4
    }
}

/// Computes the exact `icons.png` `[u0, v0, u1, v1]` UV for the 10×8 ping bar sprite
/// at `(u = 0, v = 176 + idx * 8, w = 10, h = 8)`.
#[inline]
pub const fn ping_sprite_uv(ping_ms: i32) -> [f32; 4] {
    let idx = ping_sprite_index(ping_ms);
    sprite_uv(0, 176 + idx * 8, 10, 8)
}

/// Computes `(columns, rows_per_column)` matching `GuiPlayerTabOverlay.renderPlayerlist`
/// for up to 80 players (`<= 20` rows per column, `1..=4` columns).
#[inline]
pub const fn tab_grid_dimensions(player_count: usize) -> (usize, usize) {
    let count = if player_count > TAB_MAX_PLAYERS {
        TAB_MAX_PLAYERS
    } else {
        player_count
    };
    if count == 0 {
        return (1, 0);
    }
    let mut cols = 1usize;
    let mut rows = count;
    while rows > TAB_MAX_ROWS {
        cols += 1;
        rows = (count + cols - 1) / cols;
    }
    (cols, rows)
}

/// Builds exact vanilla 1.8.9 `GuiPlayerTabOverlay.renderPlayerlist` draw batches.
///
/// Layout details (in scaled GUI pixels):
/// - Sorts non-spectators before spectators, then alphabetically by `name`, capped at 80 players
/// - Up to 4 columns × 20 rows (`5px` column gap, `9px` row stride, `8px` entry bar height)
/// - Outer translucent dark backdrop (`0x80000000`) for header, player grid, and footer
/// - Per-entry translucent highlight bars (`0x20FFFFFF`)
/// - Optional wrapped header above and footer below, centered horizontally
/// - Exact `icons.png` 10×8 ping sprite at `(entry_x + col_w - 11, entry_y)`
#[cfg(test)]
pub(crate) fn build_tab_list_overlay(res: ScaledResolution, tab: &TabListState) -> ScreenDrawBatches {
    build_tab_list_overlay_with_heads(res, tab, &[])
}

/// Builds exact vanilla 1.8.9 `GuiPlayerTabOverlay.renderPlayerlist` draw batches with optional
/// 8×8 player skin heads & hat overlays (`GuiPlayerTabOverlay.java:75, 87, 137-153`).
///
/// `heads` is aligned index-for-index with `tab.players` (entries beyond `heads.len()` default to
/// `None`). When any entry provides a head texture (`show_heads == true`), every row reserves
/// `+9px` column width, shifts player names and scores `+9px` right, and renders each player's
/// 8×8 face (`u: 8..16, v: 8..16`) + optional 8×8 hat (`u: 40..48, v: 8..16`, vertically inverted
/// when `flip_head` is `true`) at `(row_x, row_y)`.
pub fn build_tab_list_overlay_with_heads(
    res: ScaledResolution,
    tab: &TabListState,
    heads: &[Option<TabPlayerHead>],
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0 || res.display_height == 0 || res.scale_factor == 0 {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_scale = res.scale_factor as f32;
    let max_wrap_w = (gui_width - 50).max(40);

    let header_lines = tab
        .header
        .as_deref()
        .filter(|h| !h.is_empty())
        .map(|h| wrap_formatted_lines(h, max_wrap_w))
        .unwrap_or_default();
    let footer_lines = tab
        .footer
        .as_deref()
        .filter(|f| !f.is_empty())
        .map(|f| wrap_formatted_lines(f, max_wrap_w))
        .unwrap_or_default();

    if tab.players.is_empty() && header_lines.is_empty() && footer_lines.is_empty() {
        return out;
    }

    // Sort like vanilla `GuiPlayerTabOverlay.PlayerComparator`:
    // non-spectators first, then scoreboard team registered name, then username.
    // Pair each entry with its optional head before sorting so heads follow their player.
    let mut sorted: Vec<(&TabPlayerEntry, Option<TabPlayerHead>)> = tab
        .players
        .iter()
        .enumerate()
        .map(|(idx, entry)| (entry, heads.get(idx).copied().flatten()))
        .collect();
    sorted.sort_by(|(a, _), (b, _)| {
        a.is_spectator()
            .cmp(&b.is_spectator())
            .then_with(|| a.team_name.cmp(&b.team_name))
            .then_with(|| a.name.cmp(&b.name))
    });

    // Measure max name width and optional score width across players (matching Java lines 57-64).
    let mut max_name_w = 0i32;
    let mut max_score_w = 0i32;
    let mut any_score = false;
    for (entry, _) in &sorted {
        let nw = measure_unicode_text(1.0, entry.effective_name()).ceil() as i32;
        max_name_w = max_name_w.max(nw);
        if let Some(score) = entry.score {
            any_score = true;
            if !tab.tab_objective_is_hearts {
                let sw_score = measure_unicode_text(1.0, &format!(" {score}")).ceil() as i32;
                max_score_w = max_score_w.max(sw_score);
            }
        }
    }

    let visible = &sorted[..sorted.len().min(TAB_MAX_PLAYERS)];
    let count = visible.len();
    let (cols, rows) = tab_grid_dimensions(count);
    let cols_i = cols as i32;
    let rows_i = rows as i32;
    let show_heads = heads.iter().any(Option::is_some);
    let head_col_w = if show_heads { TAB_HEAD_STRIDE } else { 0 };
    let score_col_w = if any_score {
        if tab.tab_objective_is_hearts {
            90
        } else {
            max_score_w
        }
    } else {
        0
    };

    // Exact column width formula (`GuiPlayerTabOverlay.java:87`):
    // min(cols * ((show_heads ? 9 : 0) + max_name_w + score_col_w + 13), sw - 50) / cols
    let avail_w = (gui_width - 50).max(cols_i * (16 + head_col_w));
    let col_w = (cols_i * (head_col_w + max_name_w + score_col_w + 13)).min(avail_w) / cols_i;
    let grid_w = col_w * cols_i + (cols_i - 1) * TAB_COL_GAP;
    let grid_left = gui_width / 2 - grid_w / 2;

    let mut panel_w = grid_w;
    for line in &header_lines {
        panel_w = panel_w.max(measure_unicode_text(1.0, line).ceil() as i32);
    }
    for line in &footer_lines {
        panel_w = panel_w.max(measure_unicode_text(1.0, line).ceil() as i32);
    }

    let panel_left = gui_width / 2 - panel_w / 2 - 1;
    let panel_right = gui_width / 2 + panel_w / 2 + 1;
    let panel_full_w = panel_right - panel_left;

    // Pre-compute vertical layout offsets for header, grid, and footer (disjoint Y ranges).
    let mut y = TAB_TOP_Y;
    let header_y = y;
    if !header_lines.is_empty() {
        y += (header_lines.len() as i32) * FONT_LINE_HEIGHT + 1;
    }
    let grid_y = y;
    if count > 0 {
        y += rows_i * TAB_ROW_HEIGHT + 1;
    }
    let footer_y = y;

    // Pass 1: Solid backdrops (0x80000000) and per-entry bars (0x20FFFFFF).
    {
        let solid = out.batch_mut(ScreenTexture::Solid);
        if !header_lines.is_empty() {
            let h = (header_lines.len() as i32) * FONT_LINE_HEIGHT + 1;
            push_scaled_rect(solid, panel_left, header_y - 1, panel_full_w, h, TAB_BACKDROP_COLOR, gui_scale);
        }

        if count > 0 {
            let grid_bg_h = rows_i * TAB_ROW_HEIGHT + 1;
            push_scaled_rect(
                solid,
                panel_left,
                grid_y - 1,
                panel_full_w,
                grid_bg_h,
                TAB_BACKDROP_COLOR,
                gui_scale,
            );

            for i in 0..count {
                let col = (i / rows) as i32;
                let row = (i % rows) as i32;
                let ex = grid_left + col * col_w + col * TAB_COL_GAP;
                let ey = grid_y + row * TAB_ROW_HEIGHT;
                push_scaled_rect(solid, ex, ey, col_w, TAB_ENTRY_HEIGHT, TAB_ENTRY_BG_COLOR, gui_scale);
            }
        }

        if !footer_lines.is_empty() {
            let h = (footer_lines.len() as i32) * FONT_LINE_HEIGHT + 1;
            push_scaled_rect(solid, panel_left, footer_y - 1, panel_full_w, h, TAB_BACKDROP_COLOR, gui_scale);
        }
    }

    // Pass 1.5: Optional 8×8 player skin faces + 8×8 hat overlays (`GuiPlayerTabOverlay.java:137-153`).
    if show_heads && count > 0 {
        for (i, (_, head_opt)) in visible.iter().enumerate() {
            let Some(head) = head_opt else {
                continue;
            };
            let col = (i / rows) as i32;
            let row = (i % rows) as i32;
            let ex = grid_left + col * col_w + col * TAB_COL_GAP;
            let ey = grid_y + row * TAB_ROW_HEIGHT;
            let head_batch = out.batch_mut(head.head_texture);
            push_scaled_textured_rect(
                head_batch,
                ex,
                ey,
                TAB_HEAD_SIZE,
                TAB_HEAD_SIZE,
                tab_head_face_uv(head.flip_head),
                WHITE,
                gui_scale,
            );
            if head.show_hat {
                push_scaled_textured_rect(
                    head_batch,
                    ex,
                    ey,
                    TAB_HEAD_SIZE,
                    TAB_HEAD_SIZE,
                    tab_head_hat_uv(head.flip_head),
                    WHITE,
                    gui_scale,
                );
            }
        }
    }

    // Pass 2: Header text, player names + optional scores, and footer text (ASCII + Cyrillic FontUnicode04).
    {
        for (idx, line) in header_lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let lw = measure_unicode_text(1.0, line) as i32;
            let lx = ((gui_width / 2 - lw / 2) as f32) * gui_scale;
            let ly = ((header_y + (idx as i32) * FONT_LINE_HEIGHT) as f32) * gui_scale;
            crate::screens::push_screen_text(&mut out, lx, ly, gui_scale, line, WHITE, true);
        }

        for (i, (entry, _)) in visible.iter().enumerate() {
            let col = (i / rows) as i32;
            let row = (i % rows) as i32;
            let ex = grid_left + col * col_w + col * TAB_COL_GAP;
            let ey = grid_y + row * TAB_ROW_HEIGHT;
            let name_x = ex + head_col_w;

            // Exact GuiPlayerTabOverlay.java:155-160:
            // Spectators prepend EnumChatFormatting.ITALIC (`§o`) and draw with color -1862270977 (`0x90FFFFFF`).
            if entry.is_spectator() {
                let italic_name = format!("§o{}", entry.effective_name());
                crate::screens::push_screen_text(
                    &mut out,
                    (name_x as f32) * gui_scale,
                    (ey as f32) * gui_scale,
                    gui_scale,
                    &italic_name,
                    TAB_SPECTATOR_TEXT_COLOR,
                    true,
                );
            } else {
                crate::screens::push_screen_text(
                    &mut out,
                    (name_x as f32) * gui_scale,
                    (ey as f32) * gui_scale,
                    gui_scale,
                    entry.effective_name(),
                    WHITE,
                    true,
                );
            }

            if !entry.is_spectator()
                && let Some(score) = entry.score
            {
                let score_left = name_x + max_name_w + 1;
                let score_right = (score_left + score_col_w).min(ex + col_w - 12);
                if score_right - score_left > 5 {
                    if tab.tab_objective_is_hearts {
                        // Exact vanilla `GuiPlayerTabOverlay.drawScoreboardValues` (`:232-272`):
                        // when `score > 0`, draw hearts if `step > 3.0`, else draw colored `"{score/2.0}hp"`!
                        if score > 0 {
                            let total_slots = (score / 2).max(10);
                            let step = (((score_right - score_left - 4) as f32) / (total_slots as f32)).min(9.0);
                            if step <= 3.0 {
                                let frac = ((score as f32) / 20.0).clamp(0.0, 1.0);
                                let hp_color = [1.0 - frac, frac, 0.0, 1.0];
                                let half_val = (score as f32) / 2.0;
                                let mut hp_text = format!("{half_val}");
                                if !hp_text.contains('.') {
                                    hp_text.push_str(".0");
                                }
                                let with_hp = format!("{hp_text}hp");
                                if (score_right as f32) - measure_unicode_text(1.0, &with_hp) >= (score_left as f32) {
                                    hp_text = with_hp;
                                }
                                let tw = measure_unicode_text(1.0, &hp_text);
                                let cx = (((score_right + score_left) as f32) * 0.5 - tw * 0.5) * gui_scale;
                                crate::screens::push_screen_text(
                                    &mut out,
                                    cx,
                                    (ey as f32) * gui_scale,
                                    gui_scale,
                                    &hp_text,
                                    hp_color,
                                    true,
                                );
                            }
                        }
                    } else {
                        let score_text = format!("§e{score}");
                        let score_w = measure_unicode_text(1.0, &score_text);
                        crate::screens::push_screen_text(
                            &mut out,
                            ((score_right as f32) - score_w) * gui_scale,
                            (ey as f32) * gui_scale,
                            gui_scale,
                            &score_text,
                            WHITE,
                            true,
                        );
                    }
                }
            }
        }

        for (idx, line) in footer_lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let lw = measure_unicode_text(1.0, line) as i32;
            let lx = ((gui_width / 2 - lw / 2) as f32) * gui_scale;
            let ly = ((footer_y + (idx as i32) * FONT_LINE_HEIGHT) as f32) * gui_scale;
            crate::screens::push_screen_text(&mut out, lx, ly, gui_scale, line, WHITE, true);
        }
    }

    // Pass 3: Optional `RenderType::Hearts` objective sprites (`GuiPlayerTabOverlay.java:212-261`)
    // and ping signal bars (`icons.png`: u=0, v=176 + idx*8, w=10, h=8).
    if count > 0 {
        let icons = out.batch_mut(ScreenTexture::GuiIcons);
        let container_uv = heart_container_uv(HeartVariant::Normal, false);
        let full_uv = heart_sprite_uv(HeartVariant::Normal, false, false);
        let half_uv = heart_sprite_uv(HeartVariant::Normal, true, false);
        let abs_full_uv = sprite_uv(160, 0, 9, 9);
        let abs_half_uv = sprite_uv(169, 0, 9, 9);

        for (i, (entry, _)) in visible.iter().enumerate() {
            let col = (i / rows) as i32;
            let row = (i % rows) as i32;
            let ex = grid_left + col * col_w + col * TAB_COL_GAP;
            let ey = grid_y + row * TAB_ROW_HEIGHT;

            if tab.tab_objective_is_hearts
                && !entry.is_spectator()
                && let Some(score) = entry.score
                && score > 0
            {
                let score_left = ex + head_col_w + max_name_w + 1;
                let score_right = (score_left + score_col_w).min(ex + col_w - 12);
                if score_right - score_left > 5 {
                    let filled_hearts = (score + 1) / 2;
                    let total_slots = (score / 2).max(10);
                    let step = (((score_right - score_left - 4) as f32) / (total_slots as f32)).min(9.0);
                    if step > 3.0 {
                        for h in filled_hearts..total_slots {
                            let hx = (score_left as f32) + (h as f32) * step;
                            icons.push_textured_rect(
                                hx * gui_scale,
                                (ey as f32) * gui_scale,
                                9.0 * gui_scale,
                                9.0 * gui_scale,
                                container_uv,
                                WHITE,
                            );
                        }
                        for h in 0..filled_hearts {
                            let hx = (score_left as f32) + (h as f32) * step;
                            icons.push_textured_rect(
                                hx * gui_scale,
                                (ey as f32) * gui_scale,
                                9.0 * gui_scale,
                                9.0 * gui_scale,
                                container_uv,
                                WHITE,
                            );
                            if h * 2 + 1 < score {
                                icons.push_textured_rect(
                                    hx * gui_scale,
                                    (ey as f32) * gui_scale,
                                    9.0 * gui_scale,
                                    9.0 * gui_scale,
                                    if h >= 10 { abs_full_uv } else { full_uv },
                                    WHITE,
                                );
                            } else if h * 2 + 1 == score {
                                icons.push_textured_rect(
                                    hx * gui_scale,
                                    (ey as f32) * gui_scale,
                                    9.0 * gui_scale,
                                    9.0 * gui_scale,
                                    if h >= 10 { abs_half_uv } else { half_uv },
                                    WHITE,
                                );
                            }
                        }
                    }
                }
            }

            let ping_uv = ping_sprite_uv(entry.ping_ms);
            push_scaled_textured_rect(icons, ex + col_w - 11, ey, 10, 8, ping_uv, WHITE, gui_scale);
        }
    }

    out.prune_empty();
    out
}

// ============================================================================
// 2. Title, Subtitle, Action Bar & Held Item Name (`GuiIngame`)
// ============================================================================

/// Overlay timers and text strings matching vanilla 1.8.9 `GuiIngame` title/actionbar/held-item state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleOverlayState {
    /// Large `4x` centered title text (`S45PacketTitle`).
    pub title: String,
    /// Medium `2x` centered subtitle text beneath `title`.
    pub subtitle: String,
    /// Action bar / record-playing text displayed above the hotbar (`sh - 68`).
    pub action_bar: String,
    /// Remaining ticks for the title + subtitle display (`0` = hidden).
    pub title_ticks_left: i32,
    /// Fade-in duration in ticks (vanilla default `10`).
    pub fade_in: i32,
    /// Full-opacity stay duration in ticks (vanilla default `70`).
    pub stay: i32,
    /// Fade-out duration in ticks (vanilla default `20`).
    pub fade_out: i32,
    /// Remaining ticks for the action bar message (`0` = hidden, vanilla starts at `60`).
    pub action_bar_ticks_left: i32,
    /// Display name of the currently selected hotbar item (`sh - 59`).
    pub held_item_name: String,
    /// Remaining highlight ticks for the held item name (`0` = hidden, vanilla starts at `40`).
    pub held_item_ticks_left: i32,
}

impl Default for TitleOverlayState {
    fn default() -> Self {
        Self {
            title: String::new(),
            subtitle: String::new(),
            action_bar: String::new(),
            title_ticks_left: 0,
            fade_in: DEFAULT_TITLE_FADE_IN,
            stay: DEFAULT_TITLE_STAY,
            fade_out: DEFAULT_TITLE_FADE_OUT,
            action_bar_ticks_left: 0,
            held_item_name: String::new(),
            held_item_ticks_left: 0,
        }
    }
}

impl TitleOverlayState {
    /// Restores vanilla default title timing (`10` fade-in, `70` stay, `20` fade-out).
    #[inline]
    pub fn reset_title_times(&mut self) {
        self.fade_in = DEFAULT_TITLE_FADE_IN;
        self.stay = DEFAULT_TITLE_STAY;
        self.fade_out = DEFAULT_TITLE_FADE_OUT;
    }

    /// Triggers a title + optional subtitle using the currently configured fade/stay timings.
    pub fn show_title(&mut self, title: impl Into<String>, subtitle: impl Into<String>) {
        self.title = title.into();
        self.subtitle = subtitle.into();
        self.title_ticks_left = self.fade_in.max(0) + self.stay.max(0) + self.fade_out.max(0);
    }

    /// Triggers an action bar message for vanilla's default 60 ticks (`GuiIngame.java:870`).
    pub fn show_action_bar(&mut self, text: impl Into<String>) {
        self.action_bar = text.into();
        self.action_bar_ticks_left = 60;
    }

    /// Triggers the held item tooltip above the hotbar for vanilla's default 40 ticks (`GuiIngame.java:857`).
    pub fn show_held_item(&mut self, name: impl Into<String>) {
        self.held_item_name = name.into();
        self.held_item_ticks_left = if self.held_item_name.is_empty() { 0 } else { 40 };
    }

    /// Advances all overlay timers by one 20 Hz client tick (`GuiIngame.updateTick`).
    pub fn tick(&mut self) {
        if self.action_bar_ticks_left > 0 {
            self.action_bar_ticks_left -= 1;
        }
        if self.title_ticks_left > 0 {
            self.title_ticks_left -= 1;
            if self.title_ticks_left <= 0 {
                self.title.clear();
                self.subtitle.clear();
            }
        }
        if self.held_item_ticks_left > 0 {
            self.held_item_ticks_left -= 1;
        }
    }
}

/// Computes the exact vanilla 1.8.9 title/subtitle opacity byte (`0..=255`) from `GuiIngame.java:206-219`.
pub fn title_alpha_byte(
    ticks_left: i32,
    fade_in: i32,
    stay: i32,
    fade_out: i32,
    partial_ticks: f32,
) -> u8 {
    if ticks_left <= 0 {
        return 0;
    }
    let pt = sanitize_unit(partial_ticks);
    let fade_in = fade_in.max(0);
    let stay = stay.max(0);
    let fade_out = fade_out.max(0);
    let remaining = (ticks_left as f32) - pt;

    let mut alpha = 255i32;
    if ticks_left > fade_out + stay {
        if fade_in > 0 {
            let total = (fade_in + stay + fade_out) as f32;
            let elapsed = total - remaining;
            alpha = ((elapsed * 255.0) / (fade_in as f32)) as i32;
        }
    } else if ticks_left <= fade_out {
        alpha = if fade_out > 0 {
            ((remaining * 255.0) / (fade_out as f32)) as i32
        } else {
            0
        };
    }

    alpha.clamp(0, 255) as u8
}

/// Computes the exact vanilla 1.8.9 action bar opacity byte (`0..=255`) from `GuiIngame.java:179-185`.
pub fn action_bar_alpha_byte(ticks_left: i32, partial_ticks: f32) -> u8 {
    if ticks_left <= 0 {
        return 0;
    }
    let pt = sanitize_unit(partial_ticks);
    let remaining = ((ticks_left as f32) - pt).max(0.0);
    (((remaining * 255.0) / 20.0) as i32).clamp(0, 255) as u8
}

/// Computes the exact vanilla 1.8.9 held item highlight opacity byte (`0..=255`) from `GuiIngame.java:369-372`.
pub fn held_item_alpha_byte(ticks_left: i32) -> u8 {
    if ticks_left <= 0 {
        return 0;
    }
    (((ticks_left as f32) * 256.0 / 10.0) as i32).clamp(0, 255) as u8
}

/// Exact vanilla 1.8.9 `MathHelper.hsvToRGB(remaining / 50.0F, 0.7F, 0.6F)` rainbow color
/// used for jukebox "Now playing" action bar text (`GuiIngame.java:194`).
pub fn jukebox_rainbow_rgb(remaining_ticks: f32) -> [f32; 3] {
    let hue = if remaining_ticks.is_finite() {
        (remaining_ticks / 50.0).rem_euclid(1.0)
    } else {
        0.0
    };
    let s = 0.7f32;
    let v = 0.6f32;
    let h6 = hue * 6.0;
    let sector = (h6.floor() as i32) % 6;
    let f = h6 - (sector as f32);
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match sector {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]
}

/// Builds exact vanilla 1.8.9 `GuiIngame` title (`4x`), subtitle (`2x`), action bar (`sh - 68`),
/// and held item name (`sh - 59`) draw batches.
#[cfg(test)]
fn build_title_and_actionbar(
    res: ScaledResolution,
    state: &TitleOverlayState,
    partial_ticks: f32,
) -> ScreenDrawBatches {
    build_title_and_actionbar_ex(res, state, partial_ticks, true, false)
}

/// Extended vanilla 1.8.9 `GuiIngame` title, action bar, and held item builder supporting
/// the Creative-mode `+14px` held-item shift (`GuiIngame.java:365-367`) and jukebox HSV rainbow
/// tinting (`GuiIngame.java:193-195`).
pub fn build_title_and_actionbar_ex(
    res: ScaledResolution,
    state: &TitleOverlayState,
    partial_ticks: f32,
    show_survival_bars: bool,
    record_is_playing: bool,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0 || res.display_height == 0 || res.scale_factor == 0 {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    // 1. Held item name above hotbar (`GuiIngame.renderSelectedItem`: y = sh - 59, +14 in Creative, shadowed)
    if state.held_item_ticks_left > 0 && !state.held_item_name.is_empty() {
        let alpha_u8 = held_item_alpha_byte(state.held_item_ticks_left);
        if alpha_u8 > 0 {
            let alpha = (alpha_u8 as f32) / 255.0;
            let text_w = measure_unicode_text(1.0, &state.held_item_name);
            let x = (((gui_width as f32) - text_w) * 0.5) * gui_scale;
            let held_y = gui_height - HELD_ITEM_Y_OFFSET + if show_survival_bars { 0 } else { 14 };
            let y = (held_y as f32) * gui_scale;
            crate::screens::push_screen_text(
                &mut out,
                x,
                y,
                gui_scale,
                &state.held_item_name,
                [1.0, 1.0, 1.0, alpha],
                true,
            );
        }
    }

    // 2. Action bar (`GuiIngame.java:179-204`: origin (sw/2, sh - 68), text drawn at (-w/2, -4))
    if state.action_bar_ticks_left > 0 && !state.action_bar.is_empty() {
        let alpha_u8 = action_bar_alpha_byte(state.action_bar_ticks_left, partial_ticks);
        if alpha_u8 > 8 {
            let alpha = (alpha_u8 as f32) / 255.0;
            let text_w = measure_unicode_text(1.0, &state.action_bar);
            let x = (((gui_width / 2) as f32) - text_w * 0.5) * gui_scale;
            let y = (((gui_height - ACTION_BAR_Y_OFFSET) as f32) - 4.0) * gui_scale;
            let rgb = if record_is_playing {
                let remaining = (state.action_bar_ticks_left as f32) - sanitize_unit(partial_ticks);
                jukebox_rainbow_rgb(remaining)
            } else {
                [1.0, 1.0, 1.0]
            };
            crate::screens::push_screen_text(
                &mut out,
                x,
                y,
                gui_scale,
                &state.action_bar,
                [rgb[0], rgb[1], rgb[2], alpha],
                false,
            );
        }
    }

    // 3. Title (`4x` at y = -10.0 local) & Subtitle (`2x` at y = +5.0 local) around (sw/2, sh/2)
    if state.title_ticks_left > 0 && (!state.title.is_empty() || !state.subtitle.is_empty()) {
        let alpha_u8 = title_alpha_byte(
            state.title_ticks_left,
            state.fade_in,
            state.stay,
            state.fade_out,
            partial_ticks,
        );
        if alpha_u8 > 8 {
            let alpha = (alpha_u8 as f32) / 255.0;
            let center_x = ((gui_width / 2) as f32) * gui_scale;
            let center_y = ((gui_height / 2) as f32) * gui_scale;

            if !state.title.is_empty() {
                let title_scale = 4.0 * gui_scale;
                let title_w = measure_unicode_text(title_scale, &state.title);
                let tx = center_x - title_w * 0.5;
                let ty = center_y - 10.0 * title_scale;
                crate::screens::push_screen_text(
                    &mut out,
                    tx,
                    ty,
                    title_scale,
                    &state.title,
                    [1.0, 1.0, 1.0, alpha],
                    true,
                );
            }

            if !state.subtitle.is_empty() {
                let sub_scale = 2.0 * gui_scale;
                let sub_w = measure_unicode_text(sub_scale, &state.subtitle);
                let sx = center_x - sub_w * 0.5;
                let sy = center_y + 5.0 * sub_scale;
                crate::screens::push_screen_text(
                    &mut out,
                    sx,
                    sy,
                    sub_scale,
                    &state.subtitle,
                    [1.0, 1.0, 1.0, alpha],
                    true,
                );
            }
        }
    }

    out.prune_empty();
    out
}

// ============================================================================
// 2b. Boss Health Bar Overlay (`GuiIngame.renderBossHealth`)
// ============================================================================

/// Active boss bar snapshot matching vanilla 1.8.9 `BossStatus` (Ender Dragon / Wither).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BossBarState {
    pub name: String,
    /// Normalized remaining health in `0.0..=1.0`.
    pub health_scale: f32,
}

/// Builds exact vanilla 1.8.9 `GuiIngame.renderBossHealth` draw batches
/// (`182×5` purple bar at `(sw/2 - 91, 12)` + centered boss name at `y = 2`).
#[cfg(test)]
fn build_boss_bar_overlay(res: ScaledResolution, boss: &BossBarState) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0
        || res.display_height == 0
        || res.scale_factor == 0
        || boss.name.is_empty()
    {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_scale = res.scale_factor as f32;
    let bar_w = 182;
    let bar_x = gui_width / 2 - bar_w / 2;
    let bar_y = 12;

    let fill_ratio = sanitize_unit(boss.health_scale);
    let filled_w = ((fill_ratio * 183.0) as u32).min(182);

    let icons = out.batch_mut(ScreenTexture::GuiIcons);
    push_scaled_textured_rect(icons, bar_x, bar_y, bar_w, 5, UV_BOSS_BAR_BG, WHITE, gui_scale);
    if filled_w > 0 {
        push_scaled_textured_rect(
            icons,
            bar_x,
            bar_y,
            filled_w as i32,
            5,
            sprite_uv(0, 79, filled_w, 5),
            WHITE,
            gui_scale,
        );
    }

    let name_w = measure_unicode_text(1.0, &boss.name) as i32;
    let nx = ((gui_width / 2 - name_w / 2) as f32) * gui_scale;
    let ny = ((bar_y - 10) as f32) * gui_scale;
    crate::screens::push_screen_text(&mut out, nx, ny, gui_scale, &boss.name, WHITE, true);

    out.prune_empty();
    out
}

// ============================================================================
// 3. Exact 1.8.9 Heart Variant UVs (`icons.png`)
// ============================================================================

/// Vanilla 1.8.9 health heart visual variants (`GuiIngame.java:538-595`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum HeartVariant {
    /// Standard red survival hearts (`base u = 16`, `v = 0`).
    #[default]
    Normal,
    /// Poison potion hearts (`u += 36`, yellow-green).
    Poison,
    /// Wither potion hearts (`u += 72`, dark charcoal).
    Wither,
    /// Hardcore mode hearts (`v = 45` / `9 * 5`, fanged heart sprites).
    Hardcore,
}

/// Returns the exact 1.8.9 `icons.png` `[u0, v0, u1, v1]` UV for a 9×9 heart fill sprite.
///
/// Matches `GuiIngame.java:539-594`:
/// - Variant X base (`var36`): `Normal`/`Hardcore = 16`, `Poison = 16 + 36`, `Wither = 16 + 72`
/// - Fill offset: normal full `+36` (`52`), normal half `+45` (`61`),
///   blinking full `+54` (`70`), blinking half `+63` (`79`)
/// - Row Y (`9 * var28`): `Hardcore = 45`, all others `0`
#[inline]
pub const fn heart_sprite_uv(variant: HeartVariant, half: bool, blinking: bool) -> [f32; 4] {
    let base_u: u32 = match variant {
        HeartVariant::Normal | HeartVariant::Hardcore => 16,
        HeartVariant::Poison => 16 + 36,
        HeartVariant::Wither => 16 + 72,
    };
    let fill_offset: u32 = match (blinking, half) {
        (false, false) => 36,
        (false, true) => 45,
        (true, false) => 54,
        (true, true) => 63,
    };
    let v: u32 = match variant {
        HeartVariant::Hardcore => 45,
        HeartVariant::Normal | HeartVariant::Poison | HeartVariant::Wither => 0,
    };
    sprite_uv(base_u + fill_offset, v, 9, 9)
}

/// Returns the exact 1.8.9 `icons.png` `[u0, v0, u1, v1]` UV for a 9×9 heart container outline.
///
/// Matches `GuiIngame.java:567`: `u = 16 + (blinking ? 9 : 0)`, `v = Hardcore ? 45 : 0`.
#[inline]
pub const fn heart_container_uv(variant: HeartVariant, blinking: bool) -> [f32; 4] {
    let u = if blinking { 16 + 9 } else { 16 };
    let v = match variant {
        HeartVariant::Hardcore => 45,
        HeartVariant::Normal | HeartVariant::Poison | HeartVariant::Wither => 0,
    };
    sprite_uv(u, v, 9, 9)
}

// ============================================================================
// 4. Fullscreen Gameplay Screen Tint Overlays
// ============================================================================

/// Active fullscreen status overlays drawn over the 3D world view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScreenTintOverlay {
    /// Player is burning (warm orange-red flame gradient along the lower screen).
    pub on_fire: bool,
    /// Player camera is submerged underwater (cool deep-blue water tint).
    pub underwater: bool,
    /// Damage hurt-flash intensity in `0.0..=1.0` (red flash + edge vignette).
    pub hurt_alpha: f32,
    /// Nether portal swirl intensity in `0.0..=1.0` (vanilla quartic purple tint).
    pub portal_alpha: f32,
}

impl ScreenTintOverlay {
    /// Promotes this base tint overlay into an [`ExtendedScreenTintOverlay`] that also
    /// supports Pumpkin Blur, Vignette, and Sleep dark-tint overlays.
    #[inline]
    pub const fn extended(self) -> ExtendedScreenTintOverlay {
        ExtendedScreenTintOverlay {
            on_fire: self.on_fire,
            underwater: self.underwater,
            hurt_alpha: self.hurt_alpha,
            portal_alpha: self.portal_alpha,
            pumpkin_blur: false,
            vignette_alpha: 0.0,
            sleep_alpha: 0.0,
        }
    }
}

/// Full vanilla 1.8.9 fullscreen overlay set including Pumpkin Blur, Vignette,
/// Nether Portal swirl, Sleep dark-tint, Underwater, Fire, and Hurt flash.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ExtendedScreenTintOverlay {
    /// Player is burning (warm orange-red flame gradient along the lower screen).
    pub on_fire: bool,
    /// Player camera is submerged underwater (cool deep-blue water tint).
    pub underwater: bool,
    /// Damage hurt-flash intensity in `0.0..=1.0` (red flash + edge vignette).
    pub hurt_alpha: f32,
    /// Nether portal swirl intensity in `0.0..=1.0` (vanilla quartic purple tint).
    pub portal_alpha: f32,
    /// Player is wearing a carved pumpkin helmet in first-person (`misc/pumpkinblur.png`).
    pub pumpkin_blur: bool,
    /// Darkened edge vignette intensity in `0.0..=1.0` (`GuiIngame.renderVignette`).
    pub vignette_alpha: f32,
    /// Bed sleep fade-to-dark intensity in `0.0..=1.0` (`GuiIngame.java:162-176`).
    pub sleep_alpha: f32,
}

impl From<ScreenTintOverlay> for ExtendedScreenTintOverlay {
    #[inline]
    fn from(base: ScreenTintOverlay) -> Self {
        base.extended()
    }
}

impl ExtendedScreenTintOverlay {
    #[inline]
    pub const fn with_pumpkin_blur(mut self, enabled: bool) -> Self {
        self.pumpkin_blur = enabled;
        self
    }

    #[inline]
    pub const fn with_vignette(mut self, alpha: f32) -> Self {
        self.vignette_alpha = alpha;
        self
    }

    #[inline]
    pub const fn with_sleep_tint(mut self, alpha: f32) -> Self {
        self.sleep_alpha = alpha;
        self
    }
}

/// Pushes a fullscreen textured carved pumpkin helmet overlay (`textures/misc/pumpkinblur.png`)
/// into `list` (`ScreenTexture::PumpkinBlur`) matching `GuiIngame.renderPumpkinOverlay`.
pub fn push_pumpkin_blur_overlay(list: &mut UiDrawList, w: f32, h: f32) {
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return;
    }
    list.push_textured_rect(0.0, 0.0, w, h, [0.0, 0.0, 1.0, 1.0], WHITE);
}

/// Pushes a fullscreen radial vignette (`textures/misc/vignette.png`) into `list`
/// (`ScreenTexture::Vignette`) with an explicit RGB tint and alpha intensity.
///
/// Used for both cave darkness (`rgb = [0.0, 0.0, 0.0]`) and red world-border warning
/// (`rgb = [1.0, 0.0, 0.0]`, `GuiIngame.renderVignette`, lines 739-775).
pub fn push_vignette_overlay_colored(
    list: &mut UiDrawList,
    w: f32,
    h: f32,
    rgb: [f32; 3],
    alpha: f32,
) {
    let a = sanitize_unit(alpha);
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 || a <= 0.0 {
        return;
    }
    list.push_textured_rect(
        0.0,
        0.0,
        w,
        h,
        [0.0, 0.0, 1.0, 1.0],
        [rgb[0], rgb[1], rgb[2], a],
    );
}

/// Pushes a fullscreen radial cave-darkness vignette (`textures/misc/vignette.png`) into `list`
/// (`ScreenTexture::Vignette`) matching vanilla 1.8.9 `GuiIngame.renderVignette`.
pub fn push_vignette_overlay(list: &mut UiDrawList, w: f32, h: f32, alpha: f32) {
    push_vignette_overlay_colored(list, w, h, [0.0, 0.0, 0.0], alpha);
}

/// Computes the exact vanilla 1.8.9 bed-sleep overlay progress (`GuiIngame.java:144-148`)
/// for `sleep_timer` in `0..=110`.
#[inline]
pub fn sleep_overlay_alpha(sleep_timer: i32) -> f32 {
    if sleep_timer <= 0 {
        return 0.0;
    }
    let mut frac = (sleep_timer as f32) / 100.0;
    if frac > 1.0 {
        frac = 1.0 - ((sleep_timer - 100) as f32) / 10.0;
    }
    frac.clamp(0.0, 1.0)
}

/// Computes the exact vanilla 1.8.9 Nether portal overlay alpha (`GuiIngame.renderPortal`, lines 778-782):
/// for `t < 1.0`, returns `t^4 * 0.8 + 0.2`; for `t >= 1.0`, returns `1.0`.
#[inline]
pub fn portal_overlay_alpha(time_in_portal: f32) -> f32 {
    let t = sanitize_unit(time_in_portal);
    if t <= 0.0 {
        return 0.0;
    }
    if t < 1.0 {
        let t2 = t * t;
        t2 * t2 * 0.8 + 0.2
    } else {
        1.0
    }
}

/// Updates vanilla 1.8.9 `prevVignetteBrightness` (`GuiIngame.renderVignette`, lines 740-752).
#[inline]
pub fn update_vignette_brightness(prev_brightness: f32, player_brightness: f32) -> f32 {
    let target = if player_brightness.is_finite() {
        (1.0 - player_brightness).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let prev = if prev_brightness.is_finite() {
        prev_brightness
    } else {
        1.0
    };
    (prev as f64 + ((target - prev) as f64) * 0.01) as f32
}

/// Pushes a vanilla bed-sleep fade-to-dark midnight tint (`GuiIngame.java:140-155`) for `alpha` in `0.0..=1.0`,
/// using exact vanilla `0x101020` (`1052704`) RGB and `(int)(220.0 * alpha)` opacity.
pub fn push_sleep_tint_overlay(solid: &mut UiDrawList, w: f32, h: f32, alpha: f32) {
    let sleep = sanitize_unit(alpha);
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 || sleep <= 0.0 {
        return;
    }
    let a = (((220.0 * sleep) as i32).clamp(0, 255) as f32) / 255.0;
    solid.push_rect(
        0.0,
        0.0,
        w,
        h,
        [16.0 / 255.0, 16.0 / 255.0, 32.0 / 255.0, a],
    );
}

/// Builds fullscreen solid-quad [`ScreenDrawBatches`] for active status tints.
///
/// Returns an empty [`ScreenDrawBatches`] when all tint states are inactive.
#[cfg(test)]
fn build_screen_tints(res: ScaledResolution, tint: &ScreenTintOverlay) -> ScreenDrawBatches {
    build_extended_screen_tints(res, &ExtendedScreenTintOverlay::from(*tint))
}

/// Builds authentic vanilla 1.8.9 textured fullscreen [`ScreenDrawBatches`] for gameplay overlays:
/// Underwater (`ScreenTexture::Underwater`), Nether Portal (`ScreenTexture::BlockAtlas` portal sprite),
/// Pumpkin Blur (`ScreenTexture::PumpkinBlur`), Radial Vignette (`ScreenTexture::Vignette`), and
/// Bed Sleep dark-tint (`ScreenTexture::Solid`).
///
/// Vanilla 1.8.9 has NO 2D red hurt flash (`hurt_alpha` emits zero quads) and renders first-person
/// fire in 3D view-space (`ItemRenderer.renderFireInFirstPerson` in Render Pass 5).
#[cfg(test)]
fn build_extended_screen_tints(
    res: ScaledResolution,
    tint: &ExtendedScreenTintOverlay,
) -> ScreenDrawBatches {
    build_extended_screen_tints_ex(res, tint, None, 0.0)
}

/// Draws screen tints with an optional Nether portal sprite
/// UV rect in `BlockAtlas` and red world-border warning intensity (`0.0..=1.0`, `GuiIngame.java:748-763`).
pub fn build_extended_screen_tints_ex(
    res: ScaledResolution,
    tint: &ExtendedScreenTintOverlay,
    portal_uv: Option<[f32; 4]>,
    world_border_warning: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0 || res.display_height == 0 {
        return out;
    }

    let screen_width_px = res.display_width as f32;
    let screen_height_px = res.display_height as f32;
    let portal = sanitize_unit(tint.portal_alpha);
    let vignette = sanitize_unit(tint.vignette_alpha);
    let border_warn = sanitize_unit(world_border_warning);
    let sleep = sanitize_unit(tint.sleep_alpha);

    if !tint.underwater
        && !tint.pumpkin_blur
        && portal <= 0.0
        && vignette <= 0.0
        && border_warn <= 0.0
        && sleep <= 0.0
    {
        return out;
    }

    // 1. Vignette (`textures/misc/vignette.png`): red world-border warning takes precedence over
    //    cave darkness, matching `GuiIngame.renderVignette` (`GuiIngame.java:748-763`).
    if border_warn > 0.0 {
        push_vignette_overlay_colored(
            out.batch_mut(ScreenTexture::Vignette),
            screen_width_px,
            screen_height_px,
            [1.0, 0.0, 0.0],
            border_warn,
        );
    } else if vignette > 0.0 {
        push_vignette_overlay(out.batch_mut(ScreenTexture::Vignette), screen_width_px, screen_height_px, vignette);
    }

    // 2. Underwater overlay (`textures/misc/underwater.png`)
    if tint.underwater {
        out.batch_mut(ScreenTexture::Underwater).push_textured_rect(
            0.0,
            0.0,
            screen_width_px,
            screen_height_px,
            [0.0, 0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0, 0.5],
        );
    }

    // 3. Carved pumpkin helmet first-person overlay (`textures/misc/pumpkinblur.png`)
    if tint.pumpkin_blur {
        push_pumpkin_blur_overlay(out.batch_mut(ScreenTexture::PumpkinBlur), screen_width_px, screen_height_px);
    }

    // 4. Nether portal overlay (`BlockAtlas` portal sprite with vanilla quartic alpha curve)
    if portal > 0.0 {
        let alpha = portal_overlay_alpha(portal);
        let uv = portal_uv.unwrap_or([0.0, 0.0, 1.0, 1.0]);
        out.batch_mut(ScreenTexture::BlockAtlas).push_textured_rect(
            0.0,
            0.0,
            screen_width_px,
            screen_height_px,
            uv,
            [1.0, 1.0, 1.0, alpha],
        );
    }

    // 5. Bed sleep fade-to-dark tint (`GuiIngame.java:144-155`, `0x101020`, `220 * alpha`)
    if sleep > 0.0 {
        push_sleep_tint_overlay(out.batch_mut(ScreenTexture::Solid), screen_width_px, screen_height_px, sleep);
    }

    out.prune_empty();
    out
}

// ============================================================================
// Internal Helpers
// ============================================================================

#[inline]
fn sanitize_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Splits `text` on newlines and wraps lines exceeding `max_width` (in 1x GUI pixels),
/// matching `FontRenderer.listFormattedStringToWidth` / `wrapFormattedStringToWidth` /
/// `sizeStringToWidth` (`FontRenderer.java:561-620`) — breaking at spaces when possible,
/// hard-breaking overlong unspaced words, and propagating active `§` codes onto continuations.
fn wrap_formatted_lines(text: &str, max_width: i32) -> Vec<String> {
    let max_w = max_width.max(16) as f32;
    let mut out = Vec::new();
    let mut active_fmt = String::new();

    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }

        let mut remaining = if active_fmt.is_empty() {
            raw_line.to_string()
        } else {
            format!("{active_fmt}{raw_line}")
        };

        loop {
            if measure_unicode_text(1.0, &remaining) <= max_w {
                update_active_format(&mut active_fmt, &remaining);
                out.push(remaining);
                break;
            }

            // Port of FontRenderer.sizeStringToWidth (`FontRenderer.java:578-620`):
            let split_byte = size_formatted_string_to_width(&remaining, max_w);
            let head = &remaining[..split_byte];
            let next_byte = remaining[split_byte..].chars().next().map_or(split_byte, |c| {
                if c == ' ' {
                    split_byte + c.len_utf8()
                } else {
                    split_byte
                }
            });

            update_active_format(&mut active_fmt, head);
            out.push(head.to_string());

            let tail = &remaining[next_byte..];
            if tail.is_empty() {
                break;
            }
            remaining = if active_fmt.is_empty() {
                tail.to_string()
            } else {
                format!("{active_fmt}{tail}")
            };
        }
    }

    out
}

/// Exact port of `FontRenderer.sizeStringToWidth` (`FontRenderer.java:578-620`) returning
/// a UTF-8 byte boundary where `text` should wrap to fit within `max_w` pixels.
fn size_formatted_string_to_width(text: &str, max_w: f32) -> usize {
    let mut width = 0.0f32;
    let mut bold = false;
    let mut last_space_byte: Option<usize> = None;
    let mut first_glyph_end: Option<usize> = None;
    let mut chars = text.char_indices().peekable();
    let mut split_byte = text.len();

    while let Some((byte_idx, ch)) = chars.next() {
        if ch == '§' {
            if let Some(&(_, code)) = chars.peek() {
                chars.next();
                let lower = code.to_ascii_lowercase();
                if lower == 'l' {
                    bold = true;
                } else if lower == 'r' || matches!(lower, '0'..='9' | 'a'..='f') {
                    bold = false;
                }
            }
            continue;
        }

        if ch == ' ' {
            last_space_byte = Some(byte_idx);
        }

        let adv = crate::quad::unicode_char_advance(ch, crate::quad::force_unicode_font());
        width += adv + if bold && adv > 0.0 { 1.0 } else { 0.0 };

        if first_glyph_end.is_none() {
            first_glyph_end = Some(byte_idx + ch.len_utf8());
        }

        if width > max_w {
            split_byte = byte_idx;
            break;
        }
    }

    if split_byte != text.len()
        && let Some(sp) = last_space_byte
        && sp < split_byte
    {
        return sp;
    }

    if split_byte == 0 {
        first_glyph_end.unwrap_or(text.len())
    } else {
        split_byte
    }
}

/// Tracks active `§0`-`§f` color and `§k`-`§o` style codes (cleared by `§r`, styles cleared by color codes)
/// for wrapped continuation lines, matching vanilla `FontRenderer.getFormatFromString`.
fn update_active_format(active: &mut String, segment: &str) {
    let mut chars = segment.chars();
    while let Some(ch) = chars.next() {
        if ch == '§'
            && let Some(code) = chars.next()
        {
            let lower = code.to_ascii_lowercase();
            if lower == 'r' {
                active.clear();
            } else if matches!(lower, '0'..='9' | 'a'..='f') {
                active.clear();
                active.push('§');
                active.push(lower);
            } else if matches!(lower, 'k' | 'l' | 'm' | 'n' | 'o') {
                let tag = format!("§{lower}");
                if !active.contains(&tag) {
                    active.push_str(&tag);
                }
            }
        }
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vanilla_hud::{UV_HEART_CONTAINER, UV_HEART_FULL, UV_HEART_HALF, calc_gui_scale};

    fn assert_valid_batches(batches: &ScreenDrawBatches) {
        for (i, (_, list)) in batches.batches.iter().enumerate() {
            assert!(!list.is_empty(), "batch {i} must not be empty after prune");
            assert_eq!(list.vertices.len() % 4, 0);
            assert_eq!(list.indices.len() % 6, 0);
            assert_eq!(list.vertices.len(), list.quad_count() * 4);
            let vc = list.vertices.len() as u32;
            for &idx in &list.indices {
                assert!(idx < vc, "index {idx} out of bounds ({vc})");
            }
            for (vi, v) in list.vertices.iter().enumerate() {
                assert!(v.pos[0].is_finite() && v.pos[1].is_finite(), "batch {i} vert {vi} pos NaN");
                assert!(v.uv[0].is_finite() && v.uv[1].is_finite(), "batch {i} vert {vi} uv NaN");
                for c in 0..4 {
                    assert!(
                        v.color[c].is_finite() && (0.0..=1.0).contains(&v.color[c]),
                        "batch {i} vert {vi} color[{c}] invalid: {}",
                        v.color[c]
                    );
                }
            }
        }
    }

    fn quad_uvs(list: &UiDrawList, quad_idx: usize) -> [f32; 4] {
        let base = quad_idx * 4;
        [
            list.vertices[base].uv[0],
            list.vertices[base].uv[1],
            list.vertices[base + 2].uv[0],
            list.vertices[base + 2].uv[1],
        ]
    }

    fn quad_rect(list: &UiDrawList, quad_idx: usize) -> [f32; 4] {
        let base = quad_idx * 4;
        let x0 = list.vertices[base].pos[0];
        let y0 = list.vertices[base].pos[1];
        let x1 = list.vertices[base + 2].pos[0];
        let y1 = list.vertices[base + 2].pos[1];
        [x0, y0, x1 - x0, y1 - y0]
    }

    #[test]
    fn tab_grid_dimensions_exact_vanilla_189() {
        assert_eq!(tab_grid_dimensions(0), (1, 0));
        assert_eq!(tab_grid_dimensions(1), (1, 1));
        assert_eq!(tab_grid_dimensions(20), (1, 20));
        assert_eq!(tab_grid_dimensions(21), (2, 11));
        assert_eq!(tab_grid_dimensions(40), (2, 20));
        assert_eq!(tab_grid_dimensions(41), (3, 14));
        assert_eq!(tab_grid_dimensions(60), (3, 20));
        assert_eq!(tab_grid_dimensions(61), (4, 16));
        assert_eq!(tab_grid_dimensions(80), (4, 20));
        // Capped at 80 players (4 × 20)
        assert_eq!(tab_grid_dimensions(120), (4, 20));
    }

    #[test]
    fn ping_sprite_uv_exact_thresholds_and_coordinates() {
        assert_eq!(ping_sprite_index(-1), 5);
        assert_eq!(ping_sprite_index(0), 0);
        assert_eq!(ping_sprite_index(149), 0);
        assert_eq!(ping_sprite_index(150), 1);
        assert_eq!(ping_sprite_index(299), 1);
        assert_eq!(ping_sprite_index(300), 2);
        assert_eq!(ping_sprite_index(599), 2);
        assert_eq!(ping_sprite_index(600), 3);
        assert_eq!(ping_sprite_index(999), 3);
        assert_eq!(ping_sprite_index(1000), 4);

        assert_eq!(ping_sprite_uv(35), sprite_uv(0, 176, 10, 8));
        assert_eq!(ping_sprite_uv(200), sprite_uv(0, 184, 10, 8));
        assert_eq!(ping_sprite_uv(450), sprite_uv(0, 192, 10, 8));
        assert_eq!(ping_sprite_uv(800), sprite_uv(0, 200, 10, 8));
        assert_eq!(ping_sprite_uv(1500), sprite_uv(0, 208, 10, 8));
        assert_eq!(ping_sprite_uv(-5), sprite_uv(0, 216, 10, 8));
    }

    #[test]
    fn tab_list_overlay_layout_columns_header_footer_and_ping_sprites() {
        let res = calc_gui_scale(1920, 1080, 0); // scale 4, 480x270
        let gui_scale = res.scale_factor as f32;

        // Empty tab list produces empty batches.
        assert!(build_tab_list_overlay(res, &TabListState::default()).is_empty());

        // 25 players -> 2 columns × 13 rows, plus header, footer, scores, and spectator entry.
        let mut players = Vec::new();
        for i in 0..25 {
            players.push(TabPlayerEntry {
                name: format!("Player{i:02}"),
                display_name: if i == 0 {
                    Some("§b[MVP+] Player00".to_string())
                } else {
                    None
                },
                ping_ms: match i % 6 {
                    0 => 25,
                    1 => 180,
                    2 => 420,
                    3 => 750,
                    4 => 1200,
                    _ => -1,
                },
                gamemode: if i == 24 { GAMEMODE_SPECTATOR } else { 0 },
                score: Some(20 - (i % 10)),
                team_name: String::new(),
            });
        }

        let tab = TabListState {
            header: Some("§e§lHYPIXEL NETWORK\n§7play.hypixel.net".to_string()),
            footer: Some("§aRanks, Boosters & MORE!".to_string()),
            players,
            tab_objective_is_hearts: false,
        };

        let batches = build_tab_list_overlay(res, &tab);
        assert!(!batches.is_empty());
        assert_valid_batches(&batches);

        // Expect Solid (header bg + grid bg + 25 entry bars + footer bg = 28 quads), FontAscii, GuiIcons (25 ping bars)
        let solid = batches
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::Solid)
            .map(|(_, l)| l)
            .expect("tab list must emit Solid batch");
        assert_eq!(solid.quad_count(), 1 + 1 + 25 + 1);
        assert_eq!(solid.vertices[0].color, TAB_BACKDROP_COLOR);
        // Entry bars start at quad index 2 and use exact 0x20FFFFFF
        assert_eq!(solid.vertices[2 * 4].color, TAB_ENTRY_BG_COLOR);

        // Entry 0 (col 0, row 0) and Entry 13 (col 1, row 0) share Y and are separated by col_w + 5
        let r_col0_row0 = quad_rect(solid, 2);
        let r_col1_row0 = quad_rect(solid, 2 + 13);
        assert_eq!(r_col0_row0[1], r_col1_row0[1]);
        assert!((r_col1_row0[0] - (r_col0_row0[0] + r_col0_row0[2] + 5.0 * gui_scale)).abs() < 1e-3);
        assert_eq!(r_col0_row0[3], (TAB_ENTRY_HEIGHT as f32) * gui_scale);

        let icons = batches
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::GuiIcons)
            .map(|(_, l)| l)
            .expect("tab list must emit GuiIcons batch for ping sprites");
        assert_eq!(icons.quad_count(), 25);
        assert_eq!(quad_uvs(icons, 0), ping_sprite_uv(25));
        assert_eq!(quad_uvs(icons, 1), ping_sprite_uv(180));
        assert_eq!(quad_rect(icons, 0)[2], 10.0 * gui_scale);
        assert_eq!(quad_rect(icons, 0)[3], 8.0 * gui_scale);

        // Verify 95 players are capped cleanly at 80 (4 × 20)
        let huge = TabListState {
            header: None,
            footer: None,
            players: (0..95)
                .map(|i| TabPlayerEntry {
                    name: format!("P{i:03}"),
                    ping_ms: 40,
                    ..TabPlayerEntry::default()
                })
                .collect(),
            tab_objective_is_hearts: false,
        };
        let huge_batches = build_tab_list_overlay(res, &huge);
        assert_valid_batches(&huge_batches);
        let huge_icons = huge_batches
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::GuiIcons)
            .map(|(_, l)| l)
            .unwrap();
        assert_eq!(huge_icons.quad_count(), 80);
    }

    #[test]
    fn title_subtitle_actionbar_and_held_item_fade_and_positions() {
        let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
        let gui_scale = res.scale_factor as f32;
        let gui_height = res.scaled_height as f32;

        // Default vanilla fade curve: 10 fade-in, 70 stay, 20 fade-out (total = 100)
        assert_eq!(title_alpha_byte(0, 10, 70, 20, 0.0), 0);
        assert_eq!(title_alpha_byte(100, 10, 70, 20, 0.0), 0);
        assert_eq!(title_alpha_byte(95, 10, 70, 20, 0.0), 127);
        assert_eq!(title_alpha_byte(90, 10, 70, 20, 0.0), 255);
        assert_eq!(title_alpha_byte(50, 10, 70, 20, 0.5), 255);
        assert_eq!(title_alpha_byte(10, 10, 70, 20, 0.0), 127);
        assert!(title_alpha_byte(1, 10, 70, 20, 0.5) <= 8);

        // Zero fade-in/fade-out never divides by zero
        assert_eq!(title_alpha_byte(10, 0, 10, 0, 0.5), 255);

        // Action bar fades over last 20 ticks; held item fades over last 10 ticks
        assert_eq!(action_bar_alpha_byte(60, 0.0), 255);
        assert_eq!(action_bar_alpha_byte(10, 0.0), 127);
        assert_eq!(held_item_alpha_byte(40), 255);
        assert_eq!(held_item_alpha_byte(5), 128);
        assert_eq!(held_item_alpha_byte(0), 0);

        // Empty state produces empty batches
        let mut state = TitleOverlayState::default();
        assert!(build_title_and_actionbar(res, &state, 0.0).is_empty());

        // Check exact 4x title height (32 * s), 2x subtitle height (16 * s), action bar (sh - 68), held item (sh - 59)
        state.show_title("§cVICTORY", "§7You won the duel!");
        state.title_ticks_left = 50; // full opacity during stay
        state.show_action_bar("§a+15 Coins");
        state.show_held_item("§bDiamond Sword");

        let batches = build_title_and_actionbar(res, &state, 0.25);
        assert_valid_batches(&batches);
        assert_eq!(batches.batches.len(), 1);
        assert_eq!(batches.batches[0].0, ScreenTexture::FontAscii);

        let font = &batches.batches[0].1;
        // Held item "§bDiamond Sword" (12 non-space chars): shadow pass is quads 0..12, fg starts at quad 12
        let held_fg = quad_rect(font, 12);
        assert!((held_fg[1] - (gui_height - 59.0) * gui_scale).abs() < 1e-3);
        assert!((held_fg[3] - 8.0 * gui_scale).abs() < 1e-3);

        // Verify presence of action bar at (sh - 68 - 4) * s, 4x title (32*s), and 2x subtitle (16*s)
        let mut saw_action_bar = false;
        let mut saw_title_4x = false;
        let mut saw_subtitle_2x = false;
        for q in 0..font.quad_count() {
            let r = quad_rect(font, q);
            if (r[1] - (gui_height - 72.0) * gui_scale).abs() < 1e-3 && (r[3] - 8.0 * gui_scale).abs() < 1e-3 {
                saw_action_bar = true;
            }
            if (r[3] - 32.0 * gui_scale).abs() < 1e-3 {
                saw_title_4x = true;
            }
            if (r[3] - 16.0 * gui_scale).abs() < 1e-3 {
                saw_subtitle_2x = true;
            }
        }
        assert!(saw_action_bar, "missing action bar glyphs at sh - 68 (-4 centered)");
        assert!(saw_title_4x, "missing 4x scale title glyphs");
        assert!(saw_subtitle_2x, "missing 2x scale subtitle glyphs");

        // Tick drains timers cleanly and clears title/subtitle on expiry
        state.title_ticks_left = 1;
        state.action_bar_ticks_left = 1;
        state.held_item_ticks_left = 1;
        state.tick();
        assert_eq!(state.title_ticks_left, 0);
        assert!(state.title.is_empty() && state.subtitle.is_empty());
        assert_eq!(state.action_bar_ticks_left, 0);
        assert_eq!(state.held_item_ticks_left, 0);
    }

    #[test]
    fn heart_variant_uvs_match_vanilla_189_icons_sheet() {
        // Normal matches existing vanilla_hud constants
        assert_eq!(heart_sprite_uv(HeartVariant::Normal, false, false), UV_HEART_FULL);
        assert_eq!(heart_sprite_uv(HeartVariant::Normal, true, false), UV_HEART_HALF);
        assert_eq!(heart_sprite_uv(HeartVariant::Normal, false, true), sprite_uv(70, 0, 9, 9));
        assert_eq!(heart_sprite_uv(HeartVariant::Normal, true, true), sprite_uv(79, 0, 9, 9));

        // Poison (+36 X)
        assert_eq!(heart_sprite_uv(HeartVariant::Poison, false, false), sprite_uv(88, 0, 9, 9));
        assert_eq!(heart_sprite_uv(HeartVariant::Poison, true, false), sprite_uv(97, 0, 9, 9));
        assert_eq!(heart_sprite_uv(HeartVariant::Poison, false, true), sprite_uv(106, 0, 9, 9));
        assert_eq!(heart_sprite_uv(HeartVariant::Poison, true, true), sprite_uv(115, 0, 9, 9));

        // Wither (+72 X)
        assert_eq!(heart_sprite_uv(HeartVariant::Wither, false, false), sprite_uv(124, 0, 9, 9));
        assert_eq!(heart_sprite_uv(HeartVariant::Wither, true, false), sprite_uv(133, 0, 9, 9));
        assert_eq!(heart_sprite_uv(HeartVariant::Wither, false, true), sprite_uv(142, 0, 9, 9));
        assert_eq!(heart_sprite_uv(HeartVariant::Wither, true, true), sprite_uv(151, 0, 9, 9));

        // Hardcore (+45 Y)
        assert_eq!(heart_sprite_uv(HeartVariant::Hardcore, false, false), sprite_uv(52, 45, 9, 9));
        assert_eq!(heart_sprite_uv(HeartVariant::Hardcore, true, false), sprite_uv(61, 45, 9, 9));
        assert_eq!(heart_sprite_uv(HeartVariant::Hardcore, false, true), sprite_uv(70, 45, 9, 9));
        assert_eq!(heart_sprite_uv(HeartVariant::Hardcore, true, true), sprite_uv(79, 45, 9, 9));

        // Container blinking (+9 X) and hardcore (+45 Y)
        assert_eq!(heart_container_uv(HeartVariant::Normal, false), UV_HEART_CONTAINER);
        assert_eq!(heart_container_uv(HeartVariant::Normal, true), sprite_uv(25, 0, 9, 9));
        assert_eq!(heart_container_uv(HeartVariant::Hardcore, false), sprite_uv(16, 45, 9, 9));
        assert_eq!(heart_container_uv(HeartVariant::Hardcore, true), sprite_uv(25, 45, 9, 9));
    }

    #[test]
    fn screen_tints_and_boss_bar_handle_normal_and_hostile_inputs() {
        let res = calc_gui_scale(1280, 720, 0);

        // Inactive tint emits zero quads
        assert!(build_screen_tints(res, &ScreenTintOverlay::default()).is_empty());

        // Hostile NaN/Inf/negative alpha values are sanitized safely
        let hostile = ScreenTintOverlay {
            on_fire: false,
            underwater: false,
            hurt_alpha: f32::NAN,
            portal_alpha: f32::NEG_INFINITY,
        };
        assert!(build_screen_tints(res, &hostile).is_empty());

        // All 4 base screen tints active: underwater (`Underwater`) + portal (`BlockAtlas`),
        // while hurt_alpha emits ZERO fake 2D red flashes and on_fire is rendered in 3D Pass 5!
        let all = ScreenTintOverlay {
            on_fire: true,
            underwater: true,
            hurt_alpha: 0.75,
            portal_alpha: 0.6,
        };
        let tint_batches = build_screen_tints(res, &all);
        assert!(!tint_batches.is_empty());
        assert_valid_batches(&tint_batches);
        assert_eq!(tint_batches.batches.len(), 2);
        assert_eq!(tint_batches.batches[0].0, ScreenTexture::Underwater);
        assert_eq!(tint_batches.batches[1].0, ScreenTexture::BlockAtlas);
        assert_eq!(tint_batches.total_quad_count(), 2);

        // Hurt-only and fire-only emit zero 2D quads (no fabricated red flash / 2D fire rect)
        let hurt_only = ScreenTintOverlay {
            hurt_alpha: 1.0,
            on_fire: true,
            ..ScreenTintOverlay::default()
        };
        assert!(build_screen_tints(res, &hurt_only).is_empty());

        // Boss bar builds background + fill + centered name
        let boss = BossBarState {
            name: "§5Ender Dragon".to_string(),
            health_scale: 0.5,
        };
        let boss_batches = build_boss_bar_overlay(res, &boss);
        assert_valid_batches(&boss_batches);
        let boss_icons = boss_batches
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::GuiIcons)
            .map(|(_, l)| l)
            .unwrap();
        assert_eq!(boss_icons.quad_count(), 2);
        assert_eq!(quad_uvs(boss_icons, 0), UV_BOSS_BAR_BG);
        assert_eq!(quad_uvs(boss_icons, 1), sprite_uv(0, 79, 91, 5));
    }

    #[test]
    fn extended_screen_tints_pumpkin_vignette_portal_and_sleep() {
        let res = calc_gui_scale(1280, 720, 0);

        // Default extended tint is empty
        assert!(build_extended_screen_tints(res, &ExtendedScreenTintOverlay::default()).is_empty());

        // Hostile NaN/Inf values safely ignored
        let hostile = ExtendedScreenTintOverlay {
            pumpkin_blur: false,
            vignette_alpha: f32::NAN,
            sleep_alpha: f32::NEG_INFINITY,
            portal_alpha: f32::NAN,
            ..ExtendedScreenTintOverlay::default()
        };
        assert!(build_extended_screen_tints(res, &hostile).is_empty());

        // Vignette alone emits 1 authentic radial textured quad on `ScreenTexture::Vignette`
        let vig_only = ExtendedScreenTintOverlay::default().with_vignette(0.7);
        let vig_batches = build_extended_screen_tints(res, &vig_only);
        assert_eq!(vig_batches.batches.len(), 1);
        assert_eq!(vig_batches.batches[0].0, ScreenTexture::Vignette);
        assert_eq!(vig_batches.total_quad_count(), 1);

        // Pumpkin blur + vignette + Nether portal + sleep dark tint all active
        let ext = ScreenTintOverlay {
            on_fire: false,
            underwater: false,
            hurt_alpha: 0.0,
            portal_alpha: 0.5,
        }
        .extended()
        .with_pumpkin_blur(true)
        .with_vignette(0.7)
        .with_sleep_tint(0.6);

        let batches = build_extended_screen_tints(res, &ext);
        assert!(!batches.is_empty());
        assert_valid_batches(&batches);
        // 1 Vignette + 1 PumpkinBlur + 1 BlockAtlas (portal) + 1 Solid (sleep) = 4 quads
        assert_eq!(batches.total_quad_count(), 4);
        assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::Vignette));
        assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::PumpkinBlur));
        assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::BlockAtlas));
        assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::Solid));
    }

    #[test]
    fn tab_list_and_title_preserve_section_colors_and_wrapped_styles() {
        let res = calc_gui_scale(1280, 720, 0);
        let mut active = String::new();
        update_active_format(&mut active, "§6§lBold Gold");
        assert_eq!(active, "§6§l");
        update_active_format(&mut active, "§aGreen Resets Bold");
        assert_eq!(active, "§a");
        update_active_format(&mut active, "§r");
        assert_eq!(active, "");

        let tab = TabListState {
            header: Some("§6§lSERVER".to_string()),
            footer: Some("§bplay.example.net".to_string()),
            players: vec![TabPlayerEntry {
                name: "Steve".to_string(),
                display_name: Some("§c[ADMIN] §eSteve".to_string()),
                ping_ms: 30,
                gamemode: 0,
                score: None,
                team_name: String::new(),
            }],
            tab_objective_is_hearts: false,
        };
        let batches = build_tab_list_overlay(res, &tab);
        assert_valid_batches(&batches);
        let font = batches
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::FontAscii)
            .map(|(_, l)| l)
            .unwrap();
        // Verify gold (§6), aqua (§b), red (§c), yellow (§e) are all present in vertices
        for code in ['6', 'b', 'c', 'e'] {
            let rgb = crate::quad::minecraft_color_code(code).unwrap();
            assert!(
                font.vertices.iter().any(|v| {
                    (v.color[0] - rgb[0]).abs() < 1e-3
                        && (v.color[1] - rgb[1]).abs() < 1e-3
                        && (v.color[2] - rgb[2]).abs() < 1e-3
                }),
                "tab list missing §{code} color"
            );
        }
    }

    #[test]
    fn tab_list_spectator_italic_gray_and_long_word_wrap_and_overlay_curves() {
        let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
        let gui_scale = res.scale_factor as f32;
        let gui_height = res.scaled_height as f32;

        // 1. Spectator entry renders italicized (top +1.0*s, bottom -1.0*s) with TAB_SPECTATOR_TEXT_COLOR
        let tab = TabListState {
            header: Some("§eAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_string()),
            footer: None,
            players: vec![TabPlayerEntry {
                name: "Ghost".to_string(),
                display_name: None,
                ping_ms: 42,
                gamemode: GAMEMODE_SPECTATOR,
                score: Some(99), // spectator scores are hidden per GuiPlayerTabOverlay.java:162
                team_name: String::new(),
            }],
            tab_objective_is_hearts: false,
        };
        let batches = build_tab_list_overlay(res, &tab);
        assert_valid_batches(&batches);

        // Long unspaced header word wraps cleanly into >= 2 lines within (427 - 50 = 377px)
        let wrapped = wrap_formatted_lines(tab.header.as_deref().unwrap(), 377);
        assert!(wrapped.len() >= 2, "unspaced long header must wrap");
        assert!(wrapped[1].starts_with("§e"), "continuation must preserve §e color");

        // Verify spectator text has exact vanilla italic skew (top +1.0*s, bottom -1.0*s -> delta 2.0*s)
        // and alpha 144/255
        let font = batches
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::FontAscii)
            .map(|(_, l)| l)
            .unwrap();
        let saw_spectator_italic = (0..font.quad_count()).any(|q| {
            let base = q * 4;
            let v0 = font.vertices[base];
            let v3 = font.vertices[base + 3];
            (v0.color[3] - TAB_SPECTATOR_TEXT_COLOR[3]).abs() < 1e-3
                && v0.pos[0] > v3.pos[0]
                && (v0.pos[0] - v3.pos[0] - 2.0 * gui_scale).abs() < 1e-2
        });
        assert!(saw_spectator_italic, "spectator tab name must be italicized (§o) with 0x90FFFFFF tint");

        // 2. Creative mode held item name shifts +14px down + jukebox HSV rainbow
        let mut title_state = TitleOverlayState::default();
        title_state.show_held_item("Diamond");
        title_state.show_action_bar("Now playing: C418 - stal");
        let creative_batches = build_title_and_actionbar_ex(res, &title_state, 0.0, false, true);
        assert_valid_batches(&creative_batches);
        let c_font = &creative_batches.batches[0].1;
        // "Diamond" (7 chars): shadow pass is quads 0..7, foreground starts at quad index 7
        let held_fg = quad_rect(c_font, 7);
        assert!((held_fg[1] - (gui_height - 59.0 + 14.0) * gui_scale).abs() < 1e-3);

        // 3. Exact GuiIngame overlay curves: sleep, portal quartic, vignette smoothing
        assert_eq!(sleep_overlay_alpha(0), 0.0);
        assert!((sleep_overlay_alpha(50) - 0.5).abs() < 1e-6);
        assert!((sleep_overlay_alpha(100) - 1.0).abs() < 1e-6);
        assert!((sleep_overlay_alpha(105) - 0.5).abs() < 1e-6);
        assert_eq!(sleep_overlay_alpha(110), 0.0);

        assert_eq!(portal_overlay_alpha(0.0), 0.0);
        assert!((portal_overlay_alpha(0.5) - (0.0625 * 0.8 + 0.2)).abs() < 1e-6);
        assert_eq!(portal_overlay_alpha(1.0), 1.0);

        let v_next = update_vignette_brightness(1.0, 1.0); // target = 1 - 1 = 0 -> 1.0 + (0 - 1)*0.01 = 0.99
        assert!((v_next - 0.99).abs() < 1e-6);
    }

    #[test]
    fn tab_list_hearts_render_type_draws_containers_full_half_and_over_20_yellow_fallback() {
        let res = calc_gui_scale(1920, 1080, 0); // scale 4, 480x270
        let tab = TabListState {
            header: None,
            footer: None,
            players: vec![
                TabPlayerEntry {
                    name: "Alice".to_string(),
                    display_name: None,
                    ping_ms: 25,
                    gamemode: 0,
                    score: Some(15), // 7 full + 1 half + 2 empty = 10 containers + 7 full + 1 half
                    team_name: String::new(),
                },
                TabPlayerEntry {
                    name: "Bob".to_string(),
                    display_name: None,
                    ping_ms: 40,
                    gamemode: 0,
                    score: Some(26), // > 20 HP -> yellow numeric text fallback, 0 hearts
                    team_name: String::new(),
                },
                TabPlayerEntry {
                    name: "Zero".to_string(),
                    display_name: None,
                    ping_ms: 50,
                    gamemode: 0,
                    score: Some(0), // <= 0 -> neither hearts nor text
                    team_name: String::new(),
                },
            ],
            tab_objective_is_hearts: true,
        };

        let batches = build_tab_list_overlay(res, &tab);
        assert_valid_batches(&batches);

        let icons = batches
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::GuiIcons)
            .map(|(_, l)| l)
            .expect("hearts tab list must emit GuiIcons");

        let abs_full_uv = sprite_uv(160, 0, 9, 9);
        let mut containers = 0usize;
        let mut full = 0usize;
        let mut half = 0usize;
        let mut abs_full = 0usize;
        for q in 0..icons.quad_count() {
            let uv = quad_uvs(icons, q);
            if uv == UV_HEART_CONTAINER {
                containers += 1;
            } else if uv == UV_HEART_FULL {
                full += 1;
            } else if uv == UV_HEART_HALF {
                half += 1;
            } else if uv == abs_full_uv {
                abs_full += 1;
            }
        }
        // Alice (15 HP): 10 containers + 7 full red + 1 half red.
        // Bob (26 HP > 20): 13 containers + 10 full red + 3 golden absorption (`GuiPlayerTabOverlay.java:255`).
        assert_eq!(containers, 23, "expected 10 + 13 heart containers for 15 HP + 26 HP");
        assert_eq!(full, 17, "expected 7 + 10 full red hearts");
        assert_eq!(half, 1, "expected 1 half red heart");
        assert_eq!(abs_full, 3, "expected 3 golden absorption hearts for 26 HP");
        // (18 + 26) heart quads + 3 ping bars = 47 total GuiIcons quads.
        assert_eq!(icons.quad_count(), 18 + 26 + 3);
    }

    #[test]
    fn tab_list_overlay_skin_heads_hat_overlays_and_dinnerbone_flip() {
        let res = calc_gui_scale(1920, 1080, 0); // scale 4, 480x270
        let gui_scale = res.scale_factor as f32;

        // Exact 64x64 skin UV helpers (`GuiPlayerTabOverlay.java:143-150`)
        assert_eq!(tab_head_face_uv(false), [8.0 / 64.0, 8.0 / 64.0, 16.0 / 64.0, 16.0 / 64.0]);
        assert_eq!(tab_head_face_uv(true), [8.0 / 64.0, 16.0 / 64.0, 16.0 / 64.0, 8.0 / 64.0]);
        assert_eq!(tab_head_hat_uv(false), [40.0 / 64.0, 8.0 / 64.0, 48.0 / 64.0, 16.0 / 64.0]);
        assert_eq!(tab_head_hat_uv(true), [40.0 / 64.0, 16.0 / 64.0, 48.0 / 64.0, 8.0 / 64.0]);

        assert!(tab_head_should_flip("Dinnerbone", true));
        assert!(tab_head_should_flip("Grumm", true));
        assert!(!tab_head_should_flip("Dinnerbone", false));
        assert!(!tab_head_should_flip("Steve", true));

        // Deliberately unsorted order so we also verify heads follow their paired player after sort:
        // Sorted order: Alice (row 0), Dinnerbone (row 1), NoHat (row 2).
        let tab = TabListState {
            header: None,
            footer: None,
            players: vec![
                TabPlayerEntry {
                    name: "NoHat".to_string(),
                    display_name: None,
                    ping_ms: 50,
                    gamemode: 0,
                    score: None,
                    team_name: String::new(),
                },
                TabPlayerEntry {
                    name: "Dinnerbone".to_string(),
                    display_name: None,
                    ping_ms: 35,
                    gamemode: 0,
                    score: None,
                    team_name: String::new(),
                },
                TabPlayerEntry {
                    name: "Alice".to_string(),
                    display_name: None,
                    ping_ms: 20,
                    gamemode: 0,
                    score: None,
                    team_name: String::new(),
                },
            ],
            tab_objective_is_hearts: false,
        };

        let tex_no_hat = ScreenTexture::DynamicUiIcon(303);
        let tex_dinnerbone = ScreenTexture::DynamicUiIcon(202);
        let tex_alice = ScreenTexture::DynamicUiIcon(101);
        let heads = vec![
            Some(TabPlayerHead::new(tex_no_hat).with_hat(false)),
            Some(TabPlayerHead::new(tex_dinnerbone).with_flip(tab_head_should_flip("Dinnerbone", true))),
            Some(TabPlayerHead::new(tex_alice)),
        ];

        let no_heads_batches = build_tab_list_overlay(res, &tab);
        let head_batches = build_tab_list_overlay_with_heads(res, &tab, &heads);
        assert_valid_batches(&head_batches);

        // Verify column width expanded by exactly +9px (`TAB_HEAD_STRIDE * s`).
        let no_head_solid = no_heads_batches
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::Solid)
            .map(|(_, l)| l)
            .unwrap();
        let head_solid = head_batches
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::Solid)
            .map(|(_, l)| l)
            .unwrap();
        // Quad 0 is grid backdrop; quads 1..=3 are the 3 entry highlight bars.
        let bar_no_heads = quad_rect(no_head_solid, 1);
        let bar_row0 = quad_rect(head_solid, 1);
        let bar_row1 = quad_rect(head_solid, 2);
        let bar_row2 = quad_rect(head_solid, 3);
        assert!(
            ((bar_row0[2] - bar_no_heads[2]) - (TAB_HEAD_STRIDE as f32) * gui_scale).abs() < 1e-3,
            "show_heads must widen column by +9px"
        );

        // Verify batch painter order: Solid < head textures < FontAscii < GuiIcons.
        let solid_idx = head_batches.batches.iter().position(|(t, _)| *t == ScreenTexture::Solid).unwrap();
        let alice_idx = head_batches.batches.iter().position(|(t, _)| *t == tex_alice).unwrap();
        let dinnerbone_idx = head_batches.batches.iter().position(|(t, _)| *t == tex_dinnerbone).unwrap();
        let no_hat_idx = head_batches.batches.iter().position(|(t, _)| *t == tex_no_hat).unwrap();
        let font_idx = head_batches.batches.iter().position(|(t, _)| *t == ScreenTexture::FontAscii).unwrap();
        let icons_idx = head_batches.batches.iter().position(|(t, _)| *t == ScreenTexture::GuiIcons).unwrap();
        assert!(solid_idx < alice_idx);
        assert!(alice_idx < dinnerbone_idx);
        assert!(dinnerbone_idx < no_hat_idx);
        assert!(no_hat_idx < font_idx);
        assert!(font_idx < icons_idx);

        // Row 0 ("Alice"): 8x8 face + 8x8 hat at (bar_row0.x, bar_row0.y), upright UVs.
        let alice_list = &head_batches.batches[alice_idx].1;
        assert_eq!(alice_list.quad_count(), 2);
        assert_eq!(quad_rect(alice_list, 0), [bar_row0[0], bar_row0[1], 8.0 * gui_scale, 8.0 * gui_scale]);
        assert_eq!(quad_rect(alice_list, 1), [bar_row0[0], bar_row0[1], 8.0 * gui_scale, 8.0 * gui_scale]);
        assert_eq!(quad_uvs(alice_list, 0), [8.0 / 64.0, 8.0 / 64.0, 16.0 / 64.0, 16.0 / 64.0]);
        assert_eq!(quad_uvs(alice_list, 1), [40.0 / 64.0, 8.0 / 64.0, 48.0 / 64.0, 16.0 / 64.0]);

        // Row 1 ("Dinnerbone"): 8x8 face + 8x8 hat at (bar_row1.x, bar_row1.y), vertically flipped V!
        let db_list = &head_batches.batches[dinnerbone_idx].1;
        assert_eq!(db_list.quad_count(), 2);
        assert_eq!(quad_rect(db_list, 0), [bar_row1[0], bar_row1[1], 8.0 * gui_scale, 8.0 * gui_scale]);
        assert_eq!(quad_rect(db_list, 1), [bar_row1[0], bar_row1[1], 8.0 * gui_scale, 8.0 * gui_scale]);
        assert_eq!(quad_uvs(db_list, 0), [8.0 / 64.0, 16.0 / 64.0, 16.0 / 64.0, 8.0 / 64.0]);
        assert_eq!(quad_uvs(db_list, 1), [40.0 / 64.0, 16.0 / 64.0, 48.0 / 64.0, 8.0 / 64.0]);

        // Row 2 ("NoHat"): 8x8 face only (show_hat == false).
        let nh_list = &head_batches.batches[no_hat_idx].1;
        assert_eq!(nh_list.quad_count(), 1);
        assert_eq!(quad_rect(nh_list, 0), [bar_row2[0], bar_row2[1], 8.0 * gui_scale, 8.0 * gui_scale]);
        assert_eq!(quad_uvs(nh_list, 0), [8.0 / 64.0, 8.0 / 64.0, 16.0 / 64.0, 16.0 / 64.0]);

        // Player name ("Alice", 5 glyphs) foreground quad starts at bar_row0.x + 9 * s.
        let font_list = &head_batches.batches[font_idx].1;
        let alice_fg = quad_rect(font_list, 5); // 5 shadow quads precede the 5 foreground quads
        assert!(
            (alice_fg[0] - (bar_row0[0] + (TAB_HEAD_STRIDE as f32) * gui_scale)).abs() < 1e-3,
            "player name must shift +9px right when heads are shown"
        );

        // Ping bar remains right-aligned at (bar_row0.x + col_w - 11px).
        let icons_list = &head_batches.batches[icons_idx].1;
        assert_eq!(icons_list.quad_count(), 3);
        let ping0 = quad_rect(icons_list, 0);
        assert!((ping0[0] - (bar_row0[0] + bar_row0[2] - 11.0 * gui_scale)).abs() < 1e-3);
    }

    #[test]
    fn pass7_tab_hearts_absorption_over_20_and_narrow_hp_text_fallback() {
        let res = calc_gui_scale(1920, 1080, 0);
        // 1. Score = 24 (> 20 -> 12 hearts: 10 red + 2 golden absorption at u=160)
        let tab_abs = TabListState {
            tab_objective_is_hearts: true,
            players: vec![TabPlayerEntry {
                name: "Tank".to_string(),
                score: Some(24),
                ..TabPlayerEntry::default()
            }],
            ..TabListState::default()
        };
        let b = build_tab_list_overlay(res, &tab_abs);
        let icons = &b.batches.iter().find(|(t, _)| *t == ScreenTexture::GuiIcons).unwrap().1;
        let abs_full = sprite_uv(160, 0, 9, 9);
        let golden_count = (0..icons.quad_count())
            .filter(|&q| quad_uvs(icons, q) == abs_full)
            .count();
        assert_eq!(golden_count, 2, "Tab HEARTS objective with score=24 must draw 2 golden absorption hearts");

        // 2. Huge score = 100 (50 hearts -> step = 86 / 50 = 1.72 <= 3.0) falls back to colored "50.0hp" text!
        let tab_huge = TabListState {
            tab_objective_is_hearts: true,
            players: vec![TabPlayerEntry {
                name: "Boss".to_string(),
                score: Some(100),
                ..TabPlayerEntry::default()
            }],
            ..TabListState::default()
        };
        let b2 = build_tab_list_overlay(res, &tab_huge);
        let icons2 = &b2.batches.iter().find(|(t, _)| *t == ScreenTexture::GuiIcons).unwrap().1;
        assert_eq!(icons2.quad_count(), 1, "When step <= 3.0 only ping icon is drawn, zero heart sprites");
        let font2 = &b2.batches.iter().find(|(t, _)| *t == ScreenTexture::FontAscii).unwrap().1;
        // "Boss" (4*2=8 quads) + "50.0hp" (6*2=12 quads) = 20 font quads!
        assert!(font2.quad_count() >= 18, "Narrow HEARTS fallback must draw '50.0hp' text, got {} quads", font2.quad_count());
    }
}
