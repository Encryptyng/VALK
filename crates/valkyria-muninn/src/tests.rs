//! Shared test imports and fixtures. Each submodule covers one subsystem.

use crate::item_icons::set_active_biome_colormaps;
use crate::session::{GameSession, SessionScreen};
use valkyria_assets::i18n::LanguageInfo;
use valkyria_render::{
    CameraState, FrameExtras, FrameInput, LiveController, LiveKeyBindings, RenderResources,
};
use valkyria_settings::VanillaOptions;
use valkyria_ui::ScaledResolution;
use valkyria_ui::debug_and_widgets::GuiTextField;
use valkyria_ui::extra_menus::{CustomizeWorldState, FlatPreset, FlatWorldState};
use valkyria_ui::menus::{
    holiday_splash_override, is_minceraft_easter_egg, multiplayer_list_bounds,
};
use valkyria_ui::resource_pack_and_lang_screens::LanguageScreenState;
use valkyria_ui::settings_screens::{VideoSettingsValues, build_video_settings_screen};
use valkyria_ui::shader_screens::{
    ShaderOptionUiItem, ShaderOptionsScreenState, ShaderPackUiItem, ShaderProfileUiItem,
    ShadersScreenState, build_shader_options_screen, build_shaders_screen,
};
use valkyria_world::ClientWorld;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::app_controller::*;
use crate::app_menus::*;
use crate::session::{chat_input_word_jump_left, chat_input_word_jump_right};

mod benchmarks;
mod frame_pacing;
mod live_render;
mod menu_input;
mod session_fuzz;
