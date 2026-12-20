//! Visual effects, item physics, camera zoom and animation preferences.

use super::ModId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoomOptions {
    #[serde(rename = "zoom_factor")]
    pub factor: f32,
    #[serde(rename = "smooth_zoom")]
    pub smooth: bool,
}

impl Default for ZoomOptions {
    fn default() -> Self {
        Self {
            factor: 4.0,
            smooth: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemPhysicsOptions {
    #[serde(rename = "item_spin_speed")]
    pub spin_speed: u16,
    #[serde(rename = "item_bounce")]
    pub bounce: bool,
    #[serde(rename = "item_settle")]
    pub settle: bool,
}

impl Default for ItemPhysicsOptions {
    fn default() -> Self {
        Self {
            spin_speed: 100,
            bounce: true,
            settle: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimationOptions {
    pub classic_block: bool,
    pub classic_eat: bool,
    pub classic_bow: bool,
    pub classic_rod: bool,
    pub bow_fov: bool,
}

impl Default for AnimationOptions {
    fn default() -> Self {
        Self {
            classic_block: true,
            classic_eat: true,
            classic_bow: true,
            classic_rod: true,
            bow_fov: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectOptions {
    #[serde(rename = "effect_color")]
    pub color: [u8; 3],
    #[serde(rename = "effect_strength")]
    pub strength: u8,
    pub glint_speed: u16,
    pub outline_width: u8,
    pub fill_opacity: u8,
    pub particle_scale: u16,
    pub tint_particles: bool,
}

impl Default for EffectOptions {
    fn default() -> Self {
        Self::default_for(ModId::Fps)
    }
}

impl EffectOptions {
    /// Keep persisted percentages and the directional slider compatible.
    /// The phosphor method has seven active levels and zero disables it.
    pub fn phosphor_level(&self) -> u8 {
        match self.strength {
            0 => 0,
            value => ((u16::from(value.min(100)) * 7 + 50) / 100).max(1) as u8,
        }
    }

    pub fn strength_display(&self, phosphor: bool) -> (f32, String) {
        if phosphor {
            let level = self.phosphor_level();
            (level as f32 / 7., format!("{level} / 7"))
        } else {
            (self.strength.min(100) as f32 / 100., format!("{}%", self.strength))
        }
    }

    pub(super) fn default_for(id: ModId) -> Self {
        Self {
            color: match id {
                ModId::BlockHighlight => [106, 209, 255],
                ModId::DamageTint => [255, 66, 94],
                _ => [173, 112, 255],
            },
            strength: match id {
                ModId::DamageTint => 40,
                ModId::HurtCam | ModId::LowFire => 30,
                ModId::FovChanger => 0,
                ModId::Particles | ModId::GuiBlur => 60,
                ModId::MotionBlur => 35,
                ModId::SkinLayers => 70,
                ModId::WavyCapes => 60,
                _ => 100,
            },
            glint_speed: 100,
            outline_width: 2,
            fill_opacity: 16,
            particle_scale: 100,
            tint_particles: false,
        }
    }
}
