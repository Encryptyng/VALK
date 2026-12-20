//! Canonical Minecraft 1.8.9 `SoundCategory` shared across audio, settings, and UI.

use serde::{Deserialize, Serialize};

/// Vanilla Minecraft 1.8.9 `SoundCategory` enum with exact category IDs, JSON names,
/// `options.txt` keys, and `en_US.lang` labels.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[repr(u8)]
pub enum SoundCategory {
    #[default]
    #[serde(rename = "master")]
    Master = 0,
    #[serde(rename = "music")]
    Music = 1,
    #[serde(rename = "record")]
    Records = 2,
    #[serde(rename = "weather")]
    Weather = 3,
    #[serde(rename = "block")]
    Blocks = 4,
    #[serde(rename = "hostile")]
    Mobs = 5,
    #[serde(rename = "neutral")]
    Animals = 6,
    #[serde(rename = "player")]
    Players = 7,
    #[serde(rename = "ambient")]
    Ambient = 8,
}

impl SoundCategory {
    /// Vanilla 1.8.9 alias for [`SoundCategory::Mobs`] (`"hostile"`).
    #[allow(non_upper_case_globals)]
    pub const Hostile: Self = Self::Mobs;

    /// Vanilla 1.8.9 alias for [`SoundCategory::Animals`] (`"neutral"`).
    #[allow(non_upper_case_globals)]
    pub const Neutral: Self = Self::Animals;

    /// Total number of vanilla 1.8.9 sound categories.
    pub const COUNT: usize = 9;

    /// All categories ordered by their vanilla category ID (`0..9`).
    pub const ALL: [Self; Self::COUNT] = [
        Self::Master,
        Self::Music,
        Self::Records,
        Self::Weather,
        Self::Blocks,
        Self::Mobs,
        Self::Animals,
        Self::Players,
        Self::Ambient,
    ];

    /// Zero-based index into a `[f32; 9]` category volume table.
    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Vanilla 1.8.9 JSON / `options.txt` category string name.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Master => "master",
            Self::Music => "music",
            Self::Records => "record",
            Self::Weather => "weather",
            Self::Blocks => "block",
            Self::Mobs => "hostile",
            Self::Animals => "neutral",
            Self::Players => "player",
            Self::Ambient => "ambient",
        }
    }

    /// Alias for [`Self::as_str`] matching `options.txt` (`soundCategory_<name>`).
    #[inline]
    pub const fn as_name(self) -> &'static str {
        self.as_str()
    }

    /// Parses a vanilla 1.8.9 category name (e.g. `"hostile"`, `"block"`, `"record"`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "master" => Some(Self::Master),
            "music" => Some(Self::Music),
            "record" => Some(Self::Records),
            "weather" => Some(Self::Weather),
            "block" => Some(Self::Blocks),
            "hostile" => Some(Self::Mobs),
            "neutral" => Some(Self::Animals),
            "player" => Some(Self::Players),
            "ambient" => Some(Self::Ambient),
            _ => None,
        }
    }

    /// Converts a vanilla category ID (`0..=8`) to a [`SoundCategory`].
    pub const fn from_id(id: u8) -> Option<Self> {
        match id {
            0 => Some(Self::Master),
            1 => Some(Self::Music),
            2 => Some(Self::Records),
            3 => Some(Self::Weather),
            4 => Some(Self::Blocks),
            5 => Some(Self::Mobs),
            6 => Some(Self::Animals),
            7 => Some(Self::Players),
            8 => Some(Self::Ambient),
            _ => None,
        }
    }

    /// Exact vanilla 1.8.9 `en_US.lang` translation key (`soundCategory.*`).
    #[inline]
    pub const fn lang_key(self) -> &'static str {
        match self {
            Self::Master => "soundCategory.master",
            Self::Music => "soundCategory.music",
            Self::Records => "soundCategory.record",
            Self::Weather => "soundCategory.weather",
            Self::Blocks => "soundCategory.block",
            Self::Mobs => "soundCategory.hostile",
            Self::Animals => "soundCategory.neutral",
            Self::Players => "soundCategory.player",
            Self::Ambient => "soundCategory.ambient",
        }
    }

    /// Exact vanilla 1.8.9 `en_US.lang` display label (`soundCategory.*`).
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Master => "Master Volume",
            Self::Music => "Music",
            Self::Records => "Jukebox/Noteblocks",
            Self::Weather => "Weather",
            Self::Blocks => "Blocks",
            Self::Mobs => "Hostile Creatures",
            Self::Animals => "Friendly Creatures",
            Self::Players => "Players",
            Self::Ambient => "Ambient/Environment",
        }
    }
}
