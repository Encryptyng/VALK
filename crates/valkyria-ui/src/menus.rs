//! 1-to-1 port of vanilla Minecraft 1.8.9 full-screen menus:
//! - Main Menu (`GuiMainMenu`): real tiled `options_background.png` backdrop, exact two-piece
//!   `title/minecraft.png` logo, pulsing tilted yellow splash text, vanilla `widgets.png` buttons
//!   (`200×20` Singleplayer/Multiplayer, `98×20` side-by-side Options/Quit), and footer strings.
//! - Multiplayer Server List (`GuiMultiplayer` / `ServerSelectionList` / `ServerListEntryNormal`):
//!   recessed tiled `options_background.png` server list (`32/255` tint), header/footer dirt
//!   overlays (`64/255` tint), 4px edge shadows, selection frame, MOTD, player counts, exact
//!   `icons.png` ping bars, and footer action buttons.
//! - Options Screen (`GuiOptions` / `GuiOptionSlider`): real tiled `options_background.png`
//!   backdrop and exact vanilla 2-column grid of sliders (FOV `30..=110`, Sensitivity `0..=200%`,
//!   Render Distance `2..=32`) and toggles (GUI Scale, VSync, View Bobbing, Smooth Lighting /
//!   Vertex AO) plus Done button.
//! - Game Over / Death Screen (`GuiGameOver`): exact `#60500000` -> `#A0803030` red gradient,
//!   2× scaled `"You died!"`, yellow score line, and `Respawn` / `Title screen` buttons.
//! - Add / Edit Server (`GuiScreenAddServer`), Sleep Screen (`GuiSleepMP`), and
//!   Open to LAN (`GuiShareToLan`).

pub use crate::components::background::{OPTIONS_BG_RECESSED_TINT, OPTIONS_BG_TINT};
pub use crate::components::buttons::{UV_SLIDER_KNOB_LEFT, UV_SLIDER_KNOB_RIGHT, slider_ratio_at};
use crate::quad::{measure_text, measure_unicode_text};
#[cfg(test)]
use crate::quad::UiDrawList;
use crate::screens::{ScreenDrawBatches, ScreenTexture, push_screen_text};
#[cfg(test)]
use crate::screens::{BUTTON_HEIGHT, BUTTON_WIDTH, UV_BUTTON_DISABLED, UV_BUTTON_HOVERED, UV_BUTTON_NORMAL};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};

// ============================================================================
// Exact Vanilla 1.8.9 Constants & Colors
// ============================================================================

/// Vanilla `GuiMainMenu` `title/minecraft.png` left half UV `(0, 0, 155, 44)` on 256×256 sheet.
pub const UV_TITLE_LEFT: [f32; 4] = sprite_uv(0, 0, 155, 44);
/// Vanilla `GuiMainMenu` `title/minecraft.png` right half UV `(0, 45, 155, 44)` on 256×256 sheet.
pub const UV_TITLE_RIGHT: [f32; 4] = sprite_uv(0, 45, 155, 44);
/// Vanilla `GuiMainMenu` half-width button size (`Options...` and `Quit Game`: `98×20`).
pub const MAIN_MENU_HALF_BUTTON_WIDTH: i32 = 98;

/// Default pulsing yellow splash text rendered on the Main Menu.
pub const MAIN_MENU_SPLASH: &str = "Minecraft 1.8.9!";
/// Bottom-left footer version string on the Main Menu (`GuiMainMenu.java:437, 442`).
pub const MAIN_MENU_FOOTER_LEFT: &str = "Minecraft 1.8.9";
/// Bottom-right copyright notice on the Main Menu (`GuiMainMenu.java:443-444`).
pub const MAIN_MENU_FOOTER_RIGHT: &str = "Copyright Mojang AB. Do not distribute!";

/// Vanilla `GuiOptionSlider` / half-column button width (`150` scaled GUI px).
pub const OPTION_BUTTON_WIDTH: i32 = 150;

/// Minimum and maximum FOV in degrees (`GameSettings.Options.FOV`: `30..=110`).
pub const FOV_MIN_DEG: f32 = 30.0;
pub const FOV_MAX_DEG: f32 = 110.0;
/// Minimum and maximum render distance in chunks (`2..=32`).
pub const RENDER_DISTANCE_MIN: u8 = 2;
pub const RENDER_DISTANCE_MAX: u8 = 32;

/// Vanilla `ServerSelectionList` header height (`32`), footer height (`64`), and row height (`36`).
pub const MULTIPLAYER_LIST_TOP: i32 = 32;
pub const MULTIPLAYER_FOOTER_HEIGHT: i32 = 64;
pub const MULTIPLAYER_ROW_HEIGHT: i32 = 36;
/// Vanilla `ServerSelectionList.getListWidth()` = `220 + 85 = 305`.
pub const MULTIPLAYER_LIST_WIDTH: i32 = 305;

/// Vanilla `GuiGameOver` top red gradient `#60500000` (Java `1615855616`).
pub const DEATH_GRADIENT_TOP: [f32; 4] = [80.0 / 255.0, 0.0, 0.0, 96.0 / 255.0];
/// Vanilla `GuiGameOver` bottom red gradient `#A0803030` (Java `-1602211792`).
pub const DEATH_GRADIENT_BOTTOM: [f32; 4] = [128.0 / 255.0, 48.0 / 255.0, 48.0 / 255.0, 160.0 / 255.0];

/// Classic vanilla splash yellow (`0xFFFFFF00`, Java `-256`).
pub const SPLASH_YELLOW: [f32; 4] = [1.0, 1.0, 0.0, 1.0];

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const TRANSPARENT_BLACK: [f32; 4] = [0.0, 0.0, 0.0, 0.0];
const GRAY_TEXT: [f32; 4] = [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0];
const SELECTION_BORDER_GRAY: [f32; 4] = [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0];
const LABEL_GRAY: [f32; 4] = [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0, 1.0];

/// Curated list of iconic vanilla 1.8.9 Main Menu splash strings (`texts/splashes.txt`).
pub const VANILLA_SPLASH_TEXTS: &[&str] = &[
    "Minecraft 1.8.9!",
    "As seen on TV!",
    "Awesome!",
    "100% pure!",
    "May contain nuts!",
    "Singleplayer!",
    "Keyboard compatible!",
    "Undocumented!",
    "Ingots!",
    "Exploding creepers!",
    "That's no moon!",
    "l33t!",
    "Create!",
    "Survive!",
    "Dungeon!",
    "Exclusive!",
    "Also try Terraria!",
    "Water proof!",
];

/// Vanilla 1.8.9 Main Menu pulsing yellow splash text (`GuiMainMenu.java:429-436`).
///
/// Renders `#FFFF00` text rotated `-20°` around `(sw / 2 + 90, 70)` with the exact vanilla
/// pulse curve `1.8 - |sin((ms % 1000) / 1000 * 2π) * 0.1|`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainMenuSplash {
    pub text: String,
}

impl Default for MainMenuSplash {
    fn default() -> Self {
        Self {
            text: MAIN_MENU_SPLASH.to_string(),
        }
    }
}

impl MainMenuSplash {
    /// Creates a [`MainMenuSplash`] with a custom splash string.
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }

    /// Deterministically picks a splash from [`VANILLA_SPLASH_TEXTS`] using `seed`.
    pub fn from_seed(seed: u64) -> Self {
        let idx = (seed as usize) % VANILLA_SPLASH_TEXTS.len();
        Self::new(VANILLA_SPLASH_TEXTS[idx])
    }

    /// Computes exact vanilla 1.8.9 splash pulse factor (`GuiMainMenu.java:433`):
    /// `1.8 - abs(sin((ms % 1000) / 1000 * 2π) * 0.1)`.
    #[inline]
    pub fn pulse_scale(time_secs: f64) -> f32 {
        let ms = if time_secs.is_finite() {
            time_secs.abs() * 1000.0
        } else {
            0.0
        };
        let phase = ((ms % 1000.0) / 1000.0) * std::f64::consts::TAU;
        1.8 - ((phase.sin() * 0.1).abs() as f32)
    }

    /// Computes the final font scale in physical display pixels for this splash at `res` and `time_secs`.
    #[inline]
    pub fn font_scale(&self, res: ScaledResolution, time_secs: f64) -> f32 {
        let raw_w = measure_text(1.0, &self.text);
        (Self::pulse_scale(time_secs) * 100.0 / (raw_w + 32.0)) * (res.scale_factor as f32)
    }
}

mod main_menu;
pub use main_menu::*;
mod multiplayer;
pub use multiplayer::*;
mod options;
pub use options::*;
mod death;
pub use death::*;
mod add_server;
pub use add_server::*;
mod sleep;
pub use sleep::*;
mod lan;
pub use lan::*;

// ============================================================================
// Internal Shared Geometry Helpers
// ============================================================================


#[inline]
fn has_non_ascii_text(text: &str) -> bool {
    text.chars().any(|c| !c.is_ascii() && c != '§')
}

#[inline]
pub(crate) fn measure_menu_text(scale: f32, text: &str) -> f32 {
    if has_non_ascii_text(text) {
        measure_unicode_text(scale, text)
    } else {
        measure_text(scale, text)
    }
}

#[allow(clippy::too_many_arguments)]
fn push_menu_text(
    out: &mut ScreenDrawBatches,
    x: f32,
    y: f32,
    scale: f32,
    text: &str,
    color: [f32; 4],
    shadow: bool,
) -> f32 {
    if has_non_ascii_text(text) {
        push_screen_text(out, x, y, scale, text, color, shadow)
    } else {
        out.batch_mut(ScreenTexture::FontAscii)
            .push_text(x, y, scale, text, color, shadow)
    }
}

#[allow(clippy::too_many_arguments)]
fn push_centered_button_label(
    out: &mut ScreenDrawBatches,
    bx: i32,
    by: i32,
    bw: i32,
    bh: i32,
    label: &str,
    color: [f32; 4],
    gui_scale: f32,
) {
    if crate::options_view::push_modern_label(out, [bx, by, bw, bh], gui_scale, label, color) {
        return;
    }
    let label_w = measure_menu_text(1.0, label);
    let lx = ((bx as f32) + ((bw as f32) - label_w) * 0.5) * gui_scale;
    let ly = ((by + (bh - 8) / 2) as f32) * gui_scale;
    push_menu_text(out, lx, ly, gui_scale, label, color, true);
}

#[cfg(test)]
mod tests;
