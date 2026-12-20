//! Optional per-mod settings. Only deviations from defaults are serialized.
use crate::overlay_state::ModConfig;
use serde::{Deserialize, Serialize};

macro_rules! controls {
    ($($name:ident: ($min:expr, $default:expr, $max:expr, $suffix:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Field { $($name),+ }

        impl Field {
            /// The minimum, factory value, maximum and display suffix for this control.
            pub fn spec(self) -> (i16, i16, i16, &'static str) {
                match self {
                    $(Self::$name => ($min, $default, $max, $suffix)),+
                }
            }
        }
    };
}

controls! {
    // Widget appearance
    Padding: (0, 6, 22, " px"),
    Radius: (0, 4, 20, " px"),
    Border: (0, 0, 4, " px"),
    BorderAlpha: (0, 75, 100, "%"),
    Blur: (0, 0, 12, " px"),
    FontSize: (60, 100, 150, "%"),
    Align: (0, 0, 2, ""),

    // Crosshair and spacing
    Thickness: (1, 2, 8, " px"),
    Outline: (0, 1, 4, " px"),
    Opacity: (5, 100, 100, "%"),
    Center: (0, 0, 1, ""),
    Gap: (0, 3, 14, " px"),

    // Keystrokes
    KeySize: (30, 43, 70, " px"),
    KeySpeed: (0, 100, 240, "%"),

    // Widget content and warnings
    Vertical: (0, 0, 1, ""),
    Icons: (0, 0, 1, ""),
    Bars: (0, 1, 1, ""),
    Warning: (0, 20, 60, "%"),
    Held: (0, 0, 1, ""),
    Sort: (0, 0, 1, ""),
    Reverse: (0, 0, 1, ""),
    Countdown: (0, 10, 60, " s"),
    HideZero: (0, 0, 1, ""),
    LowCount: (0, 0, 64, ""),

    // Telemetry
    Refresh: (0, 0, 1000, " ms"),
    LowFps: (0, 0, 500, " FPS"),
    HighPing: (0, 0, 400, " ms"),

    // Zoom
    ZoomSpeed: (1, 14, 40, ""),
    Wheel: (0, 0, 1, ""),
    Sensitivity: (10, 100, 200, "%"),

    // Scoreboard and chat
    SidebarSize: (50, 100, 150, "%"),
    SidebarX: (0, 100, 100, "%"),
    SidebarY: (0, 50, 100, "%"),
    RowGap: (0, 0, 6, " px"),
    Stamp: (0, 0, 2, ""),
    ChatAlpha: (0, 50, 100, "%"),

    // Inventory and hotbar
    SlotSize: (70, 100, 140, "%"),
    SlotGap: (0, 0, 6, " px"),

    // Particles
    Crit: (0, 100, 100, "%"),
    Magic: (0, 100, 100, "%"),
    Potions: (0, 100, 100, "%"),
    Debris: (0, 100, 100, "%"),

    // Color correction
    Gamma: (-10, 0, 10, ""),
    Vibrance: (-10, 0, 10, ""),
    Exposure: (-10, 0, 10, ""),
    Highlights: (-10, 0, 10, ""),
    Shadows: (-10, 0, 10, ""),
}

impl ModConfig {
    pub fn val(&self, field: Field) -> i16 {
        let (min, default, max, _) = field.spec();
        self.details.get(&field).copied().unwrap_or(default).clamp(min, max)
    }

    pub fn set(&mut self, field: Field, value: i16) {
        let (min, default, max, _) = field.spec();
        let value = value.clamp(min, max);
        if value == default {
            self.details.remove(&field);
        } else {
            self.details.insert(field, value);
        }
    }

    pub fn text_scale(&self) -> f32 {
        self.val(Field::FontSize) as f32 * 0.01
    }
}

pub const RETICLE_KEY: u64 = 0x5245_5449_434c_4531;
