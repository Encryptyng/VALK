//! Project Valkyria client-specific configuration layered alongside vanilla
//! 1.8.9 `options.txt`. All defaults preserve the authentic vanilla 1.8.9 look.

use serde::{Deserialize, Serialize};

use crate::options::VanillaOptions;

/// Swapchain presentation mode used by the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresentMode {
    /// Standard vertical sync (matches vanilla 1.8.9 `enableVsync:true`).
    #[default]
    Fifo,
    /// Adaptive VSync that tears only when missing a refresh deadline.
    FifoRelaxed,
    /// Low-latency triple-buffered presentation without tearing.
    Mailbox,
    /// Uncapped immediate presentation (may tear; matches `enableVsync:false`).
    Immediate,
}

/// Renderer and visual settings specific to Project Valkyria.
///
/// Every field defaults to reproducing the authentic vanilla 1.8.9 look:
/// - `present_mode`: [`PresentMode::Fifo`] (VSync enabled, matching vanilla)
/// - `lod_distance`: `0` (disabled; vanilla has no distant LOD horizon)
/// - `vertex_ao`: `true` (smooth lighting enabled, matching vanilla `ao:2`)
/// - `chunk_uploads_per_frame`: `8` (steady frame-paced mesh uploads)
/// - `show_fps_in_title`: `false` (vanilla title bar without FPS counter)
/// - `pvp_overlays_enabled`: `false` (no extra PvP HUD overlays by default)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphicsSettings {
    /// Swapchain presentation mode.
    pub present_mode: PresentMode,
    /// Distant LOD render radius in chunks (`0` disables LOD for pure vanilla look).
    pub lod_distance: u32,
    /// Whether per-vertex ambient occlusion (smooth lighting) is enabled.
    pub vertex_ao: bool,
    /// Maximum number of rebuilt chunk meshes uploaded to the GPU per frame.
    pub chunk_uploads_per_frame: u32,
    /// Whether to display the live FPS counter in the OS window title.
    pub show_fps_in_title: bool,
    /// Whether optional PvP HUD overlays (keystrokes, CPS, potion timers, etc.) are enabled.
    pub pvp_overlays_enabled: bool,
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            present_mode: PresentMode::Fifo,
            lod_distance: 0,
            vertex_ao: true,
            chunk_uploads_per_frame: 8,
            show_fps_in_title: false,
            pvp_overlays_enabled: false,
        }
    }
}

impl GraphicsSettings {
    /// Builds [`GraphicsSettings`] initialized to match the visual behavior of
    /// a [`VanillaOptions`] configuration while keeping Valkyria-only extras
    /// off for a vanilla look.
    pub fn from_vanilla(vanilla: &VanillaOptions) -> Self {
        Self {
            present_mode: if vanilla.enable_vsync {
                PresentMode::Fifo
            } else {
                PresentMode::Immediate
            },
            lod_distance: 0,
            vertex_ao: vanilla.ao > 0,
            chunk_uploads_per_frame: 8,
            show_fps_in_title: false,
            pvp_overlays_enabled: false,
        }
    }
}

/// Top-level Project Valkyria configuration container.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ValkyriaConfig {
    /// Renderer and visual settings.
    pub graphics: GraphicsSettings,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphics_settings_default_to_vanilla_look() {
        let g = GraphicsSettings::default();
        assert_eq!(g.present_mode, PresentMode::Fifo);
        assert_eq!(g.lod_distance, 0);
        assert!(g.vertex_ao);
        assert_eq!(g.chunk_uploads_per_frame, 8);
        assert!(!g.show_fps_in_title);
        assert!(!g.pvp_overlays_enabled);
    }

    #[test]
    fn graphics_settings_from_vanilla_tracks_vsync_and_ao() {
        let default_vanilla = VanillaOptions::default();
        assert_eq!(
            GraphicsSettings::from_vanilla(&default_vanilla),
            GraphicsSettings::default()
        );

        let mut custom = VanillaOptions::default();
        custom.enable_vsync = false;
        custom.ao = 0;
        let g = GraphicsSettings::from_vanilla(&custom);
        assert_eq!(g.present_mode, PresentMode::Immediate);
        assert!(!g.vertex_ao);
        assert_eq!(g.lod_distance, 0);
        assert!(!g.show_fps_in_title);
        assert!(!g.pvp_overlays_enabled);
    }
}
