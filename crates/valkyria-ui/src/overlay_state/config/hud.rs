//! Options used by the HUD widgets and their settings panes.

use super::{BEDWARS_ITEMS, ModId};
use serde::{Deserialize, Serialize};

/// Appearance copied between widgets, independent of placement and content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HudStyle {
    pub bg_color: [u8; 3],
    pub show_bg: bool,
    pub bg_opacity: u8,
    pub edge_color: [u8; 3],
    pub text_color: [u8; 3],
    pub chroma: bool,
    pub text_shadow: bool,
    pub modern_font: bool,
}

impl Default for HudStyle {
    fn default() -> Self {
        Self::default_for(ModId::Fps)
    }
}

impl HudStyle {
    pub(super) fn default_for(id: ModId) -> Self {
        Self {
            bg_color: [0; 3],
            show_bg: id != ModId::PlayerPreview,
            bg_opacity: if id == ModId::Hotbar { 65 } else { 42 },
            edge_color: [0; 3],
            text_color: [255; 3],
            chroma: false,
            text_shadow: true,
            modern_font: false,
        }
    }
}

/// Content and formatting for the text, clock, coordinates and counter widgets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HudOptions {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub caption: String,
    pub show_label: bool,
    pub cps_both_buttons: bool,
    pub show_facing: bool,
    pub decimals: u8,
    pub clock_24h: bool,
    pub clock_seconds: bool,
    pub show_status_text: bool,
    pub armor_show_percent: bool,
    pub show_reach: bool,
    pub show_combo: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub counter_items: Vec<i16>,
}

impl Default for HudOptions {
    fn default() -> Self {
        Self::default_for(ModId::Fps)
    }
}

impl HudOptions {
    pub(super) fn default_for(id: ModId) -> Self {
        Self {
            caption: String::new(),
            show_label: true,
            cps_both_buttons: true,
            show_facing: true,
            decimals: 1,
            clock_24h: true,
            clock_seconds: false,
            show_status_text: true,
            armor_show_percent: true,
            show_reach: true,
            show_combo: true,
            counter_items: if id == ModId::ItemCounter {
                BEDWARS_ITEMS.to_vec()
            } else {
                Vec::new()
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeystrokeOptions {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    pub show_mouse: bool,
    pub show_cps: bool,
    pub show_space: bool,
    pub press_color: [u8; 3],
}

impl Default for KeystrokeOptions {
    fn default() -> Self {
        Self {
            keys: Vec::new(),
            show_mouse: true,
            show_cps: true,
            show_space: true,
            press_color: [255; 3],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScoreboardOptions {
    #[serde(rename = "scoreboard_hide_numbers")]
    pub hide_numbers: bool,
    #[serde(rename = "scoreboard_hidden")]
    pub hidden: bool,
}

impl Default for ScoreboardOptions {
    fn default() -> Self {
        Self {
            hide_numbers: true,
            hidden: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatOptions {
    pub timestamps: bool,
    pub group_repeats: bool,
}

impl Default for ChatOptions {
    fn default() -> Self {
        Self {
            timestamps: true,
            group_repeats: true,
        }
    }
}
