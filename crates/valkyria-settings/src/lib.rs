//! Vanilla Minecraft 1.8.9 settings (`options.txt`), LWJGL 2 keycodes, and
//! Project Valkyria graphics configuration.

pub mod valkyria_config;
pub mod keybinds_and_chords;
pub mod keycodes;
pub mod options;

use std::path::PathBuf;
use thiserror::Error;

pub use valkyria_config::{GraphicsSettings, ValkyriaConfig, PresentMode};
pub use keybinds_and_chords::{
    KeybindAction, KeybindCategory, KeybindInputState, KeybindMap, KeybindRegistry, LwjglKey,
    WINIT_KEY_MAPPINGS, lwjgl_from_name,
};
pub use keycodes::ALL_KEYCODES;
pub use options::{CloudMode, ModelPart, SoundCategory, VanillaOptions};

/// Errors produced when loading or saving settings files.
#[derive(Debug, Error)]
pub enum SettingsError {
    /// Failed to read a settings file from disk.
    #[error("failed to read settings file '{path}': {source}")]
    ReadFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// Failed to write a settings file to disk.
    #[error("failed to write settings file '{path}': {source}")]
    WriteFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}
