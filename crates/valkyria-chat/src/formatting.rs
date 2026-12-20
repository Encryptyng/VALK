//! Minecraft 1.8.9 chat formatting colors (`§0`–`§f`), text styles, and styled spans.
//!
//! Color values match `net.minecraft.client.gui.FontRenderer` and
//! `net.minecraft.util.EnumChatFormatting` from vanilla 1.8.9 exactly.

use serde::{Deserialize, Serialize};

/// The 16 Minecraft 1.8.9 chat colors (`§0` through `§f`).
///
/// Indices and RGB values follow `FontRenderer.java`:
/// ```text
/// l = (i >> 3 & 1) * 85
/// r = (i >> 2 & 1) * 170 + l  (+ 85 when i == 6)
/// g = (i >> 1 & 1) * 170 + l
/// b = (i >> 0 & 1) * 170 + l
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum ChatColor {
    /// `§0` — `#000000`
    Black = 0,
    /// `§1` — `#0000AA`
    DarkBlue = 1,
    /// `§2` — `#00AA00`
    DarkGreen = 2,
    /// `§3` — `#00AAAA`
    DarkAqua = 3,
    /// `§4` — `#AA0000`
    DarkRed = 4,
    /// `§5` — `#AA00AA`
    DarkPurple = 5,
    /// `§6` — `#FFAA00`
    Gold = 6,
    /// `§7` — `#AAAAAA`
    Gray = 7,
    /// `§8` — `#555555`
    DarkGray = 8,
    /// `§9` — `#5555FF`
    Blue = 9,
    /// `§a` — `#55FF55`
    Green = 10,
    /// `§b` — `#55FFFF`
    Aqua = 11,
    /// `§c` — `#FF5555`
    Red = 12,
    /// `§d` — `#FF55FF`
    LightPurple = 13,
    /// `§e` — `#FFFF55`
    Yellow = 14,
    /// `§f` — `#FFFFFF`
    #[default]
    White = 15,
}

impl ChatColor {
    /// Compatibility with callers using the original SpanColor API.
    pub const fn to_chat_color(self) -> Self {
        self
    }

    /// All 16 chat colors in vanilla index order (`0..=15`).
    pub const ALL: [ChatColor; 16] = [
        ChatColor::Black,
        ChatColor::DarkBlue,
        ChatColor::DarkGreen,
        ChatColor::DarkAqua,
        ChatColor::DarkRed,
        ChatColor::DarkPurple,
        ChatColor::Gold,
        ChatColor::Gray,
        ChatColor::DarkGray,
        ChatColor::Blue,
        ChatColor::Green,
        ChatColor::Aqua,
        ChatColor::Red,
        ChatColor::LightPurple,
        ChatColor::Yellow,
        ChatColor::White,
    ];

    /// Numeric color index `0..=15` (matching `EnumChatFormatting.getColorIndex()`).
    pub const fn index(self) -> u8 {
        self as u8
    }

    /// Converts a vanilla color index `0..=15` into a `ChatColor`.
    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(Self::Black),
            1 => Some(Self::DarkBlue),
            2 => Some(Self::DarkGreen),
            3 => Some(Self::DarkAqua),
            4 => Some(Self::DarkRed),
            5 => Some(Self::DarkPurple),
            6 => Some(Self::Gold),
            7 => Some(Self::Gray),
            8 => Some(Self::DarkGray),
            9 => Some(Self::Blue),
            10 => Some(Self::Green),
            11 => Some(Self::Aqua),
            12 => Some(Self::Red),
            13 => Some(Self::LightPurple),
            14 => Some(Self::Yellow),
            15 => Some(Self::White),
            _ => None,
        }
    }

    /// Legacy formatting code character (`'0'`–`'9'`, `'a'`–`'f'`).
    pub const fn code(self) -> char {
        match self {
            Self::Black => '0',
            Self::DarkBlue => '1',
            Self::DarkGreen => '2',
            Self::DarkAqua => '3',
            Self::DarkRed => '4',
            Self::DarkPurple => '5',
            Self::Gold => '6',
            Self::Gray => '7',
            Self::DarkGray => '8',
            Self::Blue => '9',
            Self::Green => 'a',
            Self::Aqua => 'b',
            Self::Red => 'c',
            Self::LightPurple => 'd',
            Self::Yellow => 'e',
            Self::White => 'f',
        }
    }

    /// Parses a legacy formatting code character (`'0'`–`'9'`, `'a'`–`'f'`, case-insensitive).
    pub const fn from_code(c: char) -> Option<Self> {
        match c {
            '0' => Some(Self::Black),
            '1' => Some(Self::DarkBlue),
            '2' => Some(Self::DarkGreen),
            '3' => Some(Self::DarkAqua),
            '4' => Some(Self::DarkRed),
            '5' => Some(Self::DarkPurple),
            '6' => Some(Self::Gold),
            '7' => Some(Self::Gray),
            '8' => Some(Self::DarkGray),
            '9' => Some(Self::Blue),
            'a' | 'A' => Some(Self::Green),
            'b' | 'B' => Some(Self::Aqua),
            'c' | 'C' => Some(Self::Red),
            'd' | 'D' => Some(Self::LightPurple),
            'e' | 'E' => Some(Self::Yellow),
            'f' | 'F' => Some(Self::White),
            _ => None,
        }
    }

    /// Canonical lowercase JSON name (e.g. `"dark_red"`, `"gold"`, `"white"`).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Black => "black",
            Self::DarkBlue => "dark_blue",
            Self::DarkGreen => "dark_green",
            Self::DarkAqua => "dark_aqua",
            Self::DarkRed => "dark_red",
            Self::DarkPurple => "dark_purple",
            Self::Gold => "gold",
            Self::Gray => "gray",
            Self::DarkGray => "dark_gray",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Aqua => "aqua",
            Self::Red => "red",
            Self::LightPurple => "light_purple",
            Self::Yellow => "yellow",
            Self::White => "white",
        }
    }

    /// Parses a color name as used in 1.8.9 JSON chat components.
    ///
    /// Matches `EnumChatFormatting.getValueByName`: case-insensitive and ignores
    /// non-ASCII-alphabetic characters (so both `"dark_red"` and `"DARKRED"` match).
    pub fn from_name(name: &str) -> Option<Self> {
        let normalized: String = name
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .map(|c| c.to_ascii_lowercase())
            .collect();

        match normalized.as_str() {
            "black" => Some(Self::Black),
            "darkblue" => Some(Self::DarkBlue),
            "darkgreen" => Some(Self::DarkGreen),
            "darkaqua" => Some(Self::DarkAqua),
            "darkred" => Some(Self::DarkRed),
            "darkpurple" => Some(Self::DarkPurple),
            "gold" => Some(Self::Gold),
            "gray" => Some(Self::Gray),
            "darkgray" => Some(Self::DarkGray),
            "blue" => Some(Self::Blue),
            "green" => Some(Self::Green),
            "aqua" => Some(Self::Aqua),
            "red" => Some(Self::Red),
            "lightpurple" => Some(Self::LightPurple),
            "yellow" => Some(Self::Yellow),
            "white" => Some(Self::White),
            _ => None,
        }
    }

    /// Exact 1.8.9 RGB bytes `[r, g, b]` from `FontRenderer.colorCode[0..16]`.
    pub const fn rgb(self) -> [u8; 3] {
        match self {
            Self::Black => [0x00, 0x00, 0x00],
            Self::DarkBlue => [0x00, 0x00, 0xAA],
            Self::DarkGreen => [0x00, 0xAA, 0x00],
            Self::DarkAqua => [0x00, 0xAA, 0xAA],
            Self::DarkRed => [0xAA, 0x00, 0x00],
            Self::DarkPurple => [0xAA, 0x00, 0xAA],
            Self::Gold => [0xFF, 0xAA, 0x00],
            Self::Gray => [0xAA, 0xAA, 0xAA],
            Self::DarkGray => [0x55, 0x55, 0x55],
            Self::Blue => [0x55, 0x55, 0xFF],
            Self::Green => [0x55, 0xFF, 0x55],
            Self::Aqua => [0x55, 0xFF, 0xFF],
            Self::Red => [0xFF, 0x55, 0x55],
            Self::LightPurple => [0xFF, 0x55, 0xFF],
            Self::Yellow => [0xFF, 0xFF, 0x55],
            Self::White => [0xFF, 0xFF, 0xFF],
        }
    }

    /// Exact 1.8.9 RGBA bytes `[r, g, b, 255]` from `FontRenderer.java`.
    pub const fn rgba(self) -> [u8; 4] {
        let [r, g, b] = self.rgb();
        [r, g, b, 0xFF]
    }

    /// Exact 1.8.9 normalized RGBA floats `[r, g, b, 1.0]` for GPU rendering.
    pub const fn rgba_f32(self) -> [f32; 4] {
        let [r, g, b] = self.rgb();
        [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
    }

    /// Packed `0x00RRGGBB` integer matching `FontRenderer.colorCode[index]`.
    pub const fn rgb_u32(self) -> u32 {
        let [r, g, b] = self.rgb();
        ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    }

    /// Exact 1.8.9 drop-shadow RGBA bytes from `FontRenderer.colorCode[index + 16]`.
    ///
    /// Note: Preserves the vanilla 1.8.9 `FontRenderer` quirk where `Gold` (`index = 6`)
    /// has shadow `#2A2A00` (`[42, 42, 0, 255]`) because `if (i == 6) r += 85` is not
    /// applied at `i = 22`.
    pub const fn shadow_rgba(self) -> [u8; 4] {
        let i = self.index() + 16;
        let base = ((i >> 3) & 1) * 85;
        let r = (((i >> 2) & 1) * 170 + base) / 4;
        let g = (((i >> 1) & 1) * 170 + base) / 4;
        let b = ((i & 1) * 170 + base) / 4;
        [r, g, b, 0xFF]
    }

    /// Exact 1.8.9 drop-shadow normalized RGBA floats `[r, g, b, 1.0]`.
    pub const fn shadow_rgba_f32(self) -> [f32; 4] {
        let [r, g, b, _] = self.shadow_rgba();
        [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
    }
}

/// Resolved text style flags and color for a rendered chat/scoreboard span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextStyle {
    pub color: ChatColor,
    pub bold: bool,
    pub italic: bool,
    pub underlined: bool,
    pub strikethrough: bool,
    pub obfuscated: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self::plain()
    }
}

impl TextStyle {
    /// Default plain white style with no formatting flags enabled.
    pub const fn plain() -> Self {
        Self {
            color: ChatColor::White,
            bold: false,
            italic: false,
            underlined: false,
            strikethrough: false,
            obfuscated: false,
        }
    }

    /// Plain style with the given `ChatColor` and no formatting flags enabled.
    pub const fn with_color(color: ChatColor) -> Self {
        Self {
            color,
            bold: false,
            italic: false,
            underlined: false,
            strikethrough: false,
            obfuscated: false,
        }
    }

    /// Resets this style to plain white with all formatting flags cleared (`§r`).
    pub fn reset(&mut self) {
        *self = Self::plain();
    }

    /// Applies a single legacy `§` formatting code character (`0-9`, `a-f`, `k-o`, `r`,
    /// case-insensitive) following exact vanilla 1.8.9 `FontRenderer.java` rules:
    ///
    /// - Color codes (`0`–`f`) set `color` AND clear all formatting flags (`k`–`o`).
    /// - Formatting codes (`k`, `l`, `m`, `n`, `o`) enable that flag without altering `color`.
    /// - Reset (`r`) resets `color` to `White` and clears all formatting flags.
    ///
    /// Returns `true` if `code` was a recognized formatting code, `false` otherwise.
    pub fn apply_legacy_code(&mut self, code: char) -> bool {
        if let Some(color) = ChatColor::from_code(code) {
            self.color = color;
            self.bold = false;
            self.italic = false;
            self.underlined = false;
            self.strikethrough = false;
            self.obfuscated = false;
            return true;
        }

        match code.to_ascii_lowercase() {
            'k' => {
                self.obfuscated = true;
                true
            }
            'l' => {
                self.bold = true;
                true
            }
            'm' => {
                self.strikethrough = true;
                true
            }
            'n' => {
                self.underlined = true;
                true
            }
            'o' => {
                self.italic = true;
                true
            }
            'r' => {
                self.reset();
                true
            }
            _ => false,
        }
    }

    /// Returns `true` if `code` is a valid 1.8.9 legacy formatting code (`0-9a-fA-Fk-oK-OrR`).
    pub const fn is_valid_legacy_code(code: char) -> bool {
        matches!(
            code,
            '0'..='9' | 'a'..='f' | 'A'..='F' | 'k'..='o' | 'K'..='O' | 'r' | 'R'
        )
    }

    /// Returns `true` if this style is plain white with no formatting flags set.
    pub const fn is_plain(&self) -> bool {
        matches!(self.color, ChatColor::White)
            && !self.bold
            && !self.italic
            && !self.underlined
            && !self.strikethrough
            && !self.obfuscated
    }
}

/// A contiguous run of text sharing a single resolved [`TextStyle`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyledSpan {
    pub text: String,
    pub style: TextStyle,
}

impl StyledSpan {
    /// Creates a new `StyledSpan`.
    pub fn new(text: impl Into<String>, style: TextStyle) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }

    /// Creates a plain white `StyledSpan`.
    pub fn plain(text: impl Into<String>) -> Self {
        Self::new(text, TextStyle::plain())
    }
}
