//! Public overlay state API. Persisted configuration and runtime interaction are separate.
pub mod config;
mod profiles;
mod library;
pub use library::ModLibrary;
mod registry;
mod runtime;
mod sharing;
mod telemetry;

pub use config::{BEDWARS_ITEMS, COUNTER_LIMIT, CrosshairStyle, ModConfig, SKYWARS_ITEMS, counter_catalog};
pub use profiles::{
    DEFAULT_CARD_BG, DEFAULT_MENU_BG, DEFAULT_SIDEBAR_BG, SidebarLayout, INTERFACE_SCALES, KeybindSlot, MenuStyle, OverlayKeybinds, OverlayPrefs, OverlayProfile,
    ModSettings, OverlayStore,
};
pub use registry::{HudAnchor, ModCategory, ModId, ModMeta};
pub use runtime::{HudDragState, OverlayMode, OverlayPage, OverlayRuntime, SliderTarget, SnapGuide};
pub use sharing::{decode_base64url, encode_base64url};
pub use telemetry::{ArmorPieceTelemetry, OverlayTelemetry, PotionTelemetry};

/// Curated accent theme palette matching `prototypes/valkyria_overlay.html`.
pub const ACCENT_THEMES: [([u8; 3], &str); 5] = [
    ([0x68, 0x63, 0xff], "Iris"),
    ([0x7c, 0x5c, 0xff], "Violet"),
    ([0x13, 0xb8, 0xa6], "Teal"),
    ([0xff, 0x8a, 0x3d], "Orange"),
    ([0xff, 0x4d, 0x8d], "Rose"),
];

/// Curated per-mod text/crosshair color swatches matching `prototypes/valkyria_overlay.html`.
pub const COLOR_SWATCHES: [[u8; 3]; 6] = [
    [0xff, 0xff, 0xff], // White
    [0xff, 0xd8, 0x4a], // Gold
    [0x55, 0xff, 0xff], // Aqua
    [0x7d, 0xff, 0x6b], // Lime
    [0xff, 0x6b, 0x6b], // Coral Red
    [0xc0, 0x84, 0xfc], // Lavender
];

/// Converts an `[r, g, b]` color byte triple + alpha into linear-space `UiVertex` RGBA floats.
#[inline]
pub fn rgb_u8(c: [u8; 3], a: f32) -> [f32; 4] {
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, a]
}

/// Smooth rainbow chroma RGB wave for PvP HUD widgets (`phase_secs` = elapsed time).
#[inline]
pub fn chroma_rgba(phase_secs: f64, alpha: f32) -> [f32; 4] {
    let h = ((phase_secs * 0.35) % 1.0) as f32;
    let h6 = h * 6.0;
    let c = 0.85f32;
    let x = c * (1.0 - ((h6 % 2.0) - 1.0).abs());
    let m = 0.15f32;
    let (r, g, b) = match h6 as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m, alpha]
}

/// Human-friendly display name for a winit physical key name (e.g. `"ShiftRight"` -> `"Right Shift"`).
pub fn pretty_key_name(code: &str) -> String {
    match code {
        "" => "None".to_owned(),
        "ShiftRight" => "Right Shift".to_owned(),
        "ShiftLeft" => "Left Shift".to_owned(),
        "ControlLeft" => "Left Ctrl".to_owned(),
        "ControlRight" => "Right Ctrl".to_owned(),
        "AltLeft" => "Left Alt".to_owned(),
        "AltRight" => "Right Alt".to_owned(),
        "Space" => "Space".to_owned(),
        "Escape" => "Esc".to_owned(),
        "Tab" => "Tab".to_owned(),
        "Backquote" => "`".to_owned(),
        other => {
            if let Some(letter) = other.strip_prefix("Key") {
                letter.to_owned()
            } else if let Some(digit) = other.strip_prefix("Digit") {
                digit.to_owned()
            } else {
                other.to_owned()
            }
        }
    }
}

/// Cardinal/intercardinal facing label from Minecraft yaw degrees (`0 = South, 90 = West, 180 = North, 270 = East`).
pub fn mc_yaw_facing_label(yaw_deg: f32) -> &'static str {
    let norm = yaw_deg.rem_euclid(360.0);
    let octant = (((norm + 22.5) / 45.0).floor() as usize) % 8;
    ["South", "South West", "West", "North West", "North", "North East", "East", "South East"][octant]
}
