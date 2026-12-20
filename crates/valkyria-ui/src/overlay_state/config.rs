//! In-memory option groups with flat, backwards-compatible profile keys.
//! The existing JSON keys are also used by HIL1 profiles and AIM1 presets.

mod counter;
mod hud;
mod reticle;
#[cfg(test)]
mod tests;
mod visuals;

pub use counter::{BEDWARS_ITEMS, COUNTER_LIMIT, SKYWARS_ITEMS, counter_catalog};
pub use hud::{ChatOptions, HudOptions, HudStyle, KeystrokeOptions, ScoreboardOptions};
pub use reticle::{CrosshairStyle, ReticleOptions};
pub use visuals::{AnimationOptions, EffectOptions, ItemPhysicsOptions, ZoomOptions};

use super::{HudAnchor, ModId, chroma_rgba, rgb_u8};
use crate::customization::Customization;
use crate::details::Field;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Shared mod identity, placement and settings. Flatten only at the JSON boundary.
/// Each nested type supplies its own defaults for missing legacy keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModConfig {
    pub enabled: bool,
    pub locked: bool,
    pub mode: u8,
    /// Normalized screen position relative to the selected anchor.
    pub x: f32,
    pub y: f32,
    pub anchor: HudAnchor,
    pub scale: f32,
    /// Independent width and height multipliers applied after uniform scaling.
    pub stretch: [f32; 2],
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub details: BTreeMap<Field, i16>,
    #[serde(skip_serializing_if = "Customization::is_default")]
    pub custom: Customization,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub hand_presets: BTreeMap<i16, Customization>,

    #[serde(flatten)]
    pub style: HudStyle,
    #[serde(flatten)]
    pub hud: HudOptions,
    #[serde(flatten)]
    pub keystrokes: KeystrokeOptions,
    #[serde(flatten)]
    pub scoreboard: ScoreboardOptions,
    #[serde(flatten)]
    pub chat: ChatOptions,
    #[serde(flatten)]
    pub reticle: ReticleOptions,
    #[serde(flatten)]
    pub zoom: ZoomOptions,
    #[serde(flatten)]
    pub items: ItemPhysicsOptions,
    #[serde(flatten)]
    pub effects: EffectOptions,
    #[serde(flatten)]
    pub animations: AnimationOptions,
}

impl Default for ModConfig {
    fn default() -> Self {
        Self::default_for(ModId::Fps)
    }
}

impl ModConfig {
    pub fn default_for(id: ModId) -> Self {
        let meta = id.meta();
        Self {
            enabled: meta.default_enabled,
            locked: false,
            mode: 0,
            x: meta.default_pos[0],
            y: meta.default_pos[1],
            anchor: meta.default_anchor,
            scale: 1.0,
            stretch: [1.; 2],
            details: BTreeMap::new(),
            custom: default_customization(id),
            hand_presets: BTreeMap::new(),

            style: HudStyle::default_for(id),
            hud: HudOptions::default_for(id),
            keystrokes: KeystrokeOptions::default(),
            scoreboard: ScoreboardOptions::default(),
            chat: ChatOptions::default(),
            reticle: ReticleOptions::default(),
            zoom: ZoomOptions::default(),
            items: ItemPhysicsOptions::default(),
            effects: EffectOptions::default_for(id),
            animations: AnimationOptions::default(),
        }
    }

    pub(crate) fn reset_placement(&mut self, id: ModId) {
        let defaults = id.meta();
        [self.x, self.y] = defaults.default_pos;
        self.anchor = defaults.default_anchor;
        self.scale = 1.;
        self.stretch = [1.; 2];
    }

    pub fn sanitize_reticle(&mut self) {
        self.reticle.sanitize();
    }

    pub fn effect_rgba(&self, elapsed: f64) -> [f32; 4] {
        let alpha = self.effects.strength.min(100) as f32 * 0.01;
        if self.style.chroma {
            chroma_rgba(elapsed, alpha)
        } else {
            rgb_u8(self.effects.color, alpha)
        }
    }
}

fn default_customization(id: ModId) -> Customization {
    let mut custom = Customization::default();
    match id {
        ModId::ColorCorrection => {
            custom.saturation = 2;
            custom.contrast = 1;
        }
        ModId::CameraTweaks => custom.distance = -10,
        ModId::Viewmodel => custom.scale = -10,
        ModId::Hotbar => custom.smooth = 12,
        ModId::Nametags => custom.scale = 10,
        _ => {}
    }
    custom
}
