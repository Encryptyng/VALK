//! Reticle shape, user-drawn pixels and encoded PNG payloads.

use super::super::decode_base64url;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrosshairStyle {
    #[default]
    Plus,
    Dot,
    Circle,
    Pixels,
    Png,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReticleOptions {
    #[serde(rename = "crosshair_style")]
    pub style: CrosshairStyle,
    #[serde(rename = "crosshair_size")]
    pub size: u8,
    #[serde(rename = "crosshair_gap")]
    pub gap: u8,
    #[serde(rename = "crosshair_color")]
    pub color: [u8; 3],
    #[serde(skip_serializing_if = "String::is_empty")]
    pub png: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pixels: Vec<u16>,
}

impl Default for ReticleOptions {
    fn default() -> Self {
        Self {
            style: CrosshairStyle::Plus,
            size: 14,
            gap: 0,
            color: [255; 3],
            png: String::new(),
            pixels: Vec::new(),
        }
    }
}

impl ReticleOptions {
    /// Each row in the pixel editor is a 15-bit mask.
    pub const GRID_SIZE: usize = 15;
    pub const MIN_SIZE: u8 = 4;
    pub const MAX_SIZE: u8 = 64;
    pub const MAX_GAP: u8 = 8;

    /// Presets store raw 32x32 RGBA bytes as unpadded URL-safe base64.
    pub const RGBA_BYTES: usize = 32 * 32 * 4;
    pub const ENCODED_LEN: usize = (Self::RGBA_BYTES * 8).div_ceil(6);

    pub fn sanitize(&mut self) {
        self.size = self.size.clamp(Self::MIN_SIZE, Self::MAX_SIZE);
        self.gap = self.gap.min(Self::MAX_GAP);
        self.pixels.truncate(Self::GRID_SIZE);
        if self.png.len() != Self::ENCODED_LEN
            || !decode_base64url(&self.png).is_ok_and(|v| v.len() == Self::RGBA_BYTES)
        {
            self.png.clear();
            if self.style == CrosshairStyle::Png {
                self.style = CrosshairStyle::Plus;
            }
        }
    }
}
