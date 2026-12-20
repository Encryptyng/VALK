//! 1-to-1 port of vanilla Minecraft 1.8.9 pre-game & connection GUI screens:
//! - **Select World** (`GuiSelectWorld` + `GuiSelectWorld.List` / `GuiSlot`):
//!   scrollable saved-world list over real tiled `ScreenTexture::OptionsBackground` (`32/255`
//!   recessed viewport + `64/255` top/bottom dirt overlays + 4px black edge shadows + vanilla
//!   scrollbar), 3-line world entries (`world_name`, `folder_name (last_played)`,
//!   `Gamemode, Cheats, Version`), 250ms double-click play, and exact 2-row vanilla buttons
//!   (`Play Selected World`, `Create New World`, `Rename`, `Delete`, `Re-Create`, `Cancel`).
//! - **Create New World** (`GuiCreateWorld`):
//!   World Name [`crate::debug_and_widgets::GuiTextField`], sanitized save folder preview, Gamemode cycle
//!   (`Survival` / `Hardcore` / `Creative`) with vanilla 2-line descriptions & Hardcore lockouts,
//!   `"More World Options..."` toggle (`Seed` [`crate::debug_and_widgets::GuiTextField`], `Generate Structures`, `World Type`
//!   `Default`/`Superflat`/`Large Biomes`/`AMPLIFIED` with wrapped notice, `Allow Cheats`,
//!   `Bonus Chest`, `Customize`), plus `"Create New World"` & `"Cancel"`.
//! - **Direct Connect** (`GuiScreenServerList`) & **Add/Edit Server** (`GuiScreenAddServer`):
//!   Direct Connect (`Server Address` [`crate::debug_and_widgets::GuiTextField`], `Join Server`, `Cancel`) and Add/Edit
//!   Server (`Server Name` + `Server Address` [`crate::debug_and_widgets::GuiTextField`]s with Tab cycling,
//!   `Server Resource Packs: Prompt/Enabled/Disabled`, `Done`, `Cancel`).
//! - **Connecting** (`GuiConnecting`), **Downloading Terrain** (`GuiDownloadTerrain`), &
//!   **Disconnected** (`GuiDisconnected`):
//!   centered vanilla status screens (`"Connecting to the server..."`, `"Logging in..."`,
//!   `"Downloading terrain"`, `"Connection Lost"` with wrapped kick reason &
//!   `"Back to server list"` / `"Cancel"` button).
//!
//! Every screen uses real `ScreenTexture::OptionsBackground`, `ScreenTexture::GuiWidgets`,
//! `ScreenTexture::FontAscii`, `ScreenTexture::Solid`, and [`crate::debug_and_widgets::GuiTextField`] (zero procedural dirt).

pub use crate::components::background::{OPTIONS_BG_RECESSED_TINT, OPTIONS_BG_TINT};
pub use crate::components::text::wrap_text_to_width;
#[cfg(test)]
use crate::{
    debug_and_widgets::{SLOT_SCROLLBAR_MIN_THUMB_HEIGHT, SLOT_SCROLLBAR_WIDTH, TextFieldKey},
    quad::measure_unicode_text,
    screens::ScreenTexture,
    vanilla_hud::ScaledResolution,
};
use crate::screens::{ScreenDrawBatches, push_screen_text};

// ============================================================================
// Exact Vanilla 1.8.9 Constants & Colors
// ============================================================================

/// Vanilla `FontRenderer.FONT_HEIGHT` (9 scaled GUI pixels).
pub const FONT_LINE_HEIGHT: i32 = 9;

/// Vanilla secondary label gray (`#A0A0A0`, Java `10526880` / `-6250336`).
pub const LABEL_GRAY_COLOR: [f32; 4] = [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0, 1.0];
/// Vanilla `GuiSelectWorld` secondary metadata gray (`#808080`, Java `8421504`).
pub const WORLD_SUBTEXT_GRAY_COLOR: [f32; 4] = [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0];
/// Vanilla `GuiDisconnected` title gray (`#AAAAAA`, Java `11184810`).
pub const DISCONNECT_TITLE_GRAY_COLOR: [f32; 4] = [170.0 / 255.0, 170.0 / 255.0, 170.0 / 255.0, 1.0];

/// Exact vanilla `GuiSelectWorld.List` (`GuiSlot`) geometry constants (`GuiSelectWorld.java:192`).
pub const SELECT_WORLD_LIST_TOP: i32 = 32;
pub const SELECT_WORLD_FOOTER_HEIGHT: i32 = 64;
pub const SELECT_WORLD_ROW_HEIGHT: i32 = 36;
pub const SELECT_WORLD_LIST_WIDTH: i32 = 220;

/// Exact vanilla server address `GuiTextField` maximum length (`GuiScreenServerList.java:29`).
pub const SERVER_IP_MAX_LEN: usize = 128;

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const TRANSPARENT_BLACK: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

/// Exact vanilla `GuiCreateWorld.disallowedFilenames` (`GuiCreateWorld.java:40-65`).
const DISALLOWED_WORLD_FILENAMES: &[&str] = &[
    "CON", "COM", "PRN", "AUX", "CLOCK$", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6",
    "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Exact vanilla `ChatAllowedCharacters.allowedCharactersArray` replaced by `_` in save dirs.
const DISALLOWED_SAVE_DIR_CHARS: &[char] = &[
    '/', '\n', '\r', '\t', '\0', '\x0C', '`', '?', '*', '\\', '<', '>', '|', '"', ':',
];

mod select_world;
pub use select_world::*;
mod create_world;
pub use create_world::*;
mod direct_connect;
pub use direct_connect::*;
mod add_server;
pub use add_server::*;
mod connection;
pub use connection::*;

// ============================================================================
// Server address validation
// ============================================================================

/// Exact vanilla `GuiScreenServerList.java:32` / `GuiScreenAddServer.java:68-69` IP check:
/// `text.length() > 0 && text.split(":").length > 0`.
#[inline]
pub fn is_valid_server_address(addr: &str) -> bool {
    !addr.is_empty() && addr.chars().any(|c| c != ':')
}

// ============================================================================
// Internal Shared Geometry Helpers
// ============================================================================

#[inline]
fn push_label_text(
    out: &mut ScreenDrawBatches,
    gx: i32,
    gy: i32,
    text: &str,
    color: [f32; 4],
    gui_scale: f32,
) {
    push_screen_text(out, (gx as f32) * gui_scale, (gy as f32) * gui_scale, gui_scale, text, color, true);
}

#[cfg(test)]
mod tests;
