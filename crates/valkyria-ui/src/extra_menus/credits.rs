//! GuiWinGame (End Poem & Credits)

use super::{
    BLACK, TRANSPARENT_BLACK, UV_TITLE_LEFT, UV_TITLE_RIGHT, WHITE, WIN_GAME_BG_TINT, WIN_GAME_DEFAULT_SPEED,
    WIN_GAME_LINE_HEIGHT,
};
use crate::components::{is_valid_resolution, push_scaled_gradient_rect, push_scaled_textured_rect};
use crate::components::background::push_options_bg_tiled_region_tinted;
use crate::quad::measure_text;
use crate::screens::{ScreenDrawBatches, ScreenTexture};
use crate::vanilla_hud::ScaledResolution;

/// Vanilla 1.8.9 `GuiWinGame` scrolling End Poem & Credits state.
#[derive(Clone, Debug, PartialEq)]
pub struct EndCreditsState {
    /// Current vertical scroll offset in scaled GUI pixels.
    pub scroll_y: f32,
    /// Scroll speed in scaled GUI pixels per tick (vanilla default `0.5`).
    pub speed: f32,
    /// When `true` (e.g. holding Space), scrolls at `5×` speed (`GuiWinGame.java:189`).
    pub fast_forward: bool,
    /// Formatted `§`-colored lines of the End Poem & Credits.
    pub lines: Vec<String>,
    /// Set to `true` by [`Self::tick`] once all lines have scrolled past the top.
    pub finished: bool,
}

impl Default for EndCreditsState {
    fn default() -> Self {
        Self::new("Player")
    }
}

impl EndCreditsState {
    /// Creates a vanilla-style End Poem & Credits sequence personalized for `player_name`.
    pub fn new(player_name: impl Into<String>) -> Self {
        let name = player_name.into();
        let display_name = if name.trim().is_empty() {
            "Player".to_string()
        } else {
            name
        };
        Self {
            scroll_y: 0.0,
            speed: WIN_GAME_DEFAULT_SPEED,
            fast_forward: false,
            lines: default_end_poem_lines(&display_name),
            finished: false,
        }
    }

    /// Creates an [`EndCreditsState`] with custom `§`-colored lines.
    pub fn with_lines(lines: Vec<String>) -> Self {
        Self {
            scroll_y: 0.0,
            speed: WIN_GAME_DEFAULT_SPEED,
            fast_forward: false,
            lines,
            finished: false,
        }
    }

    /// Parses full vanilla Minecraft 1.8.9 `assets/minecraft/texts/end.txt` and
    /// `assets/minecraft/texts/credits.txt` matching `GuiWinGame.initGui()` (`GuiWinGame.java:67-115`):
    ///
    /// - Replaces every `"PLAYERNAME"` with `player_name` (falling back to `"Player"` when blank).
    /// - Expands every `"§f§k§a§b"` obfuscated glitch placeholder using exact Java
    ///   `new Random(8124371L)` (`3..=6` `'X'` characters prefixed with `"§f§k"`).
    /// - Word-wraps each paragraph to `274px` using vanilla font metrics (`wrap_book_text`),
    ///   appending one blank separator line after each paragraph.
    /// - Inserts `8` blank lines between `end.txt` and `credits.txt`, and expands `\t` to
    ///   4 spaces (`"    "`) inside `credits.txt`.
    pub fn from_vanilla_texts(end_txt: &str, credits_txt: &str, player_name: &str) -> Self {
        const WIN_GAME_WRAP_WIDTH_PX: i32 = 274;
        const GLITCH_MARKER: &str = "§f§k§a§b";

        let display_name = if player_name.trim().is_empty() {
            "Player"
        } else {
            player_name
        };

        // Exact Java `new java.util.Random(8124371L)` LCG (`GuiWinGame.java:77`).
        let mut rng_state: u64 = (8_124_371u64 ^ 0x5DEE_CE66_D) & ((1u64 << 48) - 1);
        let mut next_glitch_len = || -> usize {
            rng_state = (rng_state
                .wrapping_mul(0x5DEE_CE66_D)
                .wrapping_add(0xB))
                & ((1u64 << 48) - 1);
            let next31 = (rng_state >> 17) as u32;
            // bound = 4 (power of two): Java `(int)((4L * next(31)) >> 31) + 3`
            (((4u64 * u64::from(next31)) >> 31) as usize) + 3
        };

        let mut lines: Vec<String> = Vec::new();

        let end_clean = end_txt.strip_prefix('\u{FEFF}').unwrap_or(end_txt);
        for raw_line in end_clean.lines() {
            let mut line = raw_line.replace("PLAYERNAME", display_name);
            while let Some(idx) = line.find(GLITCH_MARKER) {
                let count = next_glitch_len();
                let replacement = format!("§f§k{}", &"XXXXXXXX"[..count]);
                line.replace_range(idx..idx + GLITCH_MARKER.len(), &replacement);
            }
            lines.extend(crate::book_and_tooltips::wrap_book_text(
                &line,
                WIN_GAME_WRAP_WIDTH_PX,
            ));
            lines.push(String::new());
        }

        for _ in 0..8 {
            lines.push(String::new());
        }

        let credits_clean = credits_txt.strip_prefix('\u{FEFF}').unwrap_or(credits_txt);
        for raw_line in credits_clean.lines() {
            let line = raw_line
                .replace("PLAYERNAME", display_name)
                .replace('\t', "    ");
            lines.extend(crate::book_and_tooltips::wrap_book_text(
                &line,
                WIN_GAME_WRAP_WIDTH_PX,
            ));
            lines.push(String::new());
        }

        Self::with_lines(lines)
    }

    /// Total scrollable vertical pixel span of the title + lines.
    #[inline]
    pub fn total_height(&self) -> f32 {
        120.0 + (self.lines.len() as f32) * WIN_GAME_LINE_HEIGHT
    }

    /// Advances the End Credits scroll by one game tick (`GuiWinGame.updateScreen`).
    pub fn tick(&mut self) {
        let base_speed = if self.speed.is_finite() && self.speed > 0.0 {
            self.speed
        } else {
            WIN_GAME_DEFAULT_SPEED
        };
        let mult = if self.fast_forward { 5.0 } else { 1.0 };
        let cur = if self.scroll_y.is_finite() {
            self.scroll_y
        } else {
            0.0
        };
        self.scroll_y = cur + base_speed * mult;
        // Mark finished once all text lines have cleared a tall 480px viewport.
        if self.scroll_y >= self.total_height() + 480.0 {
            self.finished = true;
        }
    }

    /// Resets scrolling back to the beginning.
    pub fn reset(&mut self) {
        self.scroll_y = 0.0;
        self.finished = false;
    }
}

fn default_end_poem_lines(player_name: &str) -> Vec<String> {
    vec![
        format!("§2I see the player you mean."),
        format!("§3{player_name}?"),
        "§2Yes. Take care. It has reached a higher level now.".to_string(),
        "§2It can read our thoughts.".to_string(),
        String::new(),
        "§3That doesn't matter. It thinks we are part of the game.".to_string(),
        "§2I like this player. It played well. It did not give up.".to_string(),
        "§3It is reading our thoughts as though they were words on a screen.".to_string(),
        "§2That is how it chooses to imagine many things, when it is deep in the dream of a game.".to_string(),
        String::new(),
        "§3Sometimes it believed itself to be in a universe that was made of energy".to_string(),
        "§3that was made of offs and ons; zeros and ones; lines of code.".to_string(),
        "§2Sometimes it believed it was playing a game.".to_string(),
        "§3And the universe said I love you".to_string(),
        "§2And the universe said you have played the game well".to_string(),
        "§3And the universe said everything you need is within you".to_string(),
        "§2And the universe said you are stronger than you know".to_string(),
        "§3And the universe said you are the daylight".to_string(),
        "§2And the universe said you are the night".to_string(),
        "§3And the universe said you are not alone".to_string(),
        "§2And the universe said I love you because you are love.".to_string(),
        String::new(),
        "§3And the game was over and the player woke up from the dream.".to_string(),
        "§2And the player began a new dream. And the player dreamed again, dreamed better.".to_string(),
        "§3And the player was the universe. And the player was love.".to_string(),
        "§2You are the player.".to_string(),
        String::new(),
        "§aWake up.".to_string(),
        String::new(),
        String::new(),
        "§e============= CREDITS =============".to_string(),
        String::new(),
        "§7Minecraft 1.8.9".to_string(),
        "§fMojang AB".to_string(),
        String::new(),
        "§7Valkyria Muninn".to_string(),
        "§fBuilt with Rust & wgpu".to_string(),
    ]
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiWinGame` (End Poem / Credits) draw batches.
pub fn build_win_game_screen(
    res: ScaledResolution,
    state: &EndCreditsState,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let scroll = if state.scroll_y.is_finite() {
        state.scroll_y.max(0.0)
    } else {
        0.0
    };

    // 1. Slow dark scrolling `options_background.png`
    push_options_bg_tiled_region_tinted(
        out.batch_mut(ScreenTexture::OptionsBackground),
        0,
        0,
        gui_width,
        gui_height,
        gui_scale,
        WIN_GAME_BG_TINT,
        (scroll * 0.5) as i32,
    );

    // 2. Two-piece `title/minecraft.png` banner at the top of the credits scroll
    let title_y = (gui_height as f32) + 50.0 - scroll;
    if title_y + 44.0 > 0.0 && title_y < (gui_height as f32) {
        let title_x = gui_width / 2 - 137;
        let ty = title_y.round() as i32;
        let title = out.batch_mut(ScreenTexture::TitleMinecraft);
        push_scaled_textured_rect(title, title_x, ty, 155, 44, UV_TITLE_LEFT, WHITE, gui_scale);
        push_scaled_textured_rect(title, title_x + 155, ty, 155, 44, UV_TITLE_RIGHT, WHITE, gui_scale);
    }

    // 3. Visible `§`-colored lines scrolled upward in the 274px center column (`GuiWinGame.java:171-180`)
    let col_left = ((gui_width / 2 - 137) as f32) * gui_scale;
    let font = out.batch_mut(ScreenTexture::FontAscii);
    for (idx, line) in state.lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let line_y = (gui_height as f32) + 120.0 + (idx as f32) * WIN_GAME_LINE_HEIGHT - scroll;
        if line_y + WIN_GAME_LINE_HEIGHT < 0.0 || line_y > (gui_height as f32) + WIN_GAME_LINE_HEIGHT {
            continue;
        }
        if let Some(centered) = line.strip_prefix("[C]") {
            let line_w = measure_text(1.0, centered);
            let x = col_left + ((274.0 - line_w) * 0.5) * gui_scale;
            font.push_text(x, line_y * gui_scale, gui_scale, centered, WHITE, true);
        } else {
            font.push_text(col_left, line_y * gui_scale, gui_scale, line, WHITE, true);
        }
    }

    // 4. Top & bottom dark vignette fade bars (32 scaled px each)
    let vignette_h = 32.min(gui_height / 2);
    if vignette_h > 0 {
        let solid = out.batch_mut(ScreenTexture::Solid);
        push_scaled_gradient_rect(solid, 0, 0, gui_width, vignette_h, BLACK, TRANSPARENT_BLACK, gui_scale);
        push_scaled_gradient_rect(
            solid,
            0,
            gui_height - vignette_h,
            gui_width,
            vignette_h,
            TRANSPARENT_BLACK,
            BLACK,
            gui_scale,
        );
    }

    out.prune_empty();
    out
}
