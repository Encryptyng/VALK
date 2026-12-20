//! GuiCustomizeWorldScreen

use super::{
    LABEL_GRAY, OPTION_BUTTON_WIDTH, WORLD_SEA_LEVEL_DEFAULT, WORLD_SEA_LEVEL_MAX, WORLD_SEA_LEVEL_MIN,
    push_slot_overlays_and_scrollbar,
};
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::background::push_scrolled_background;
use crate::components::buttons::{
    button_text_color, button_uv, clamp_unit_ratio, on_off_label, push_vanilla_button_bg, push_vanilla_slider,
    slider_ratio_at,
};
use crate::components::text::{push_centered_button_label, push_centered_title_screen};
use crate::i18n_bridge::tr;
use crate::quad::{UiDrawList, measure_unicode_text};
use crate::screens::{BUTTON_HEIGHT, ScreenDrawBatches, ScreenTexture, mouse_to_gui, push_screen_text};
use crate::vanilla_hud::ScaledResolution;

/// Controls rendered on Page 1 ("Basic Settings") of `GuiCustomizeWorldScreen`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CustomizeWorldOption {
    SeaLevel,
    Caves,
    Strongholds,
    Villages,
    Mineshafts,
    Temples,
    Monuments,
    Ravines,
    Dungeons,
    WaterLakes,
    LavaLakes,
    LavaOceans,
}

pub const CUSTOMIZE_WORLD_OPTIONS: [CustomizeWorldOption; 12] = [
    CustomizeWorldOption::SeaLevel,
    CustomizeWorldOption::Caves,
    CustomizeWorldOption::Strongholds,
    CustomizeWorldOption::Villages,
    CustomizeWorldOption::Mineshafts,
    CustomizeWorldOption::Temples,
    CustomizeWorldOption::Monuments,
    CustomizeWorldOption::Ravines,
    CustomizeWorldOption::Dungeons,
    CustomizeWorldOption::WaterLakes,
    CustomizeWorldOption::LavaLakes,
    CustomizeWorldOption::LavaOceans,
];

impl CustomizeWorldOption {
    #[inline]
    pub const fn is_slider(self) -> bool {
        matches!(self, Self::SeaLevel)
    }
}

/// Vanilla 1.8.9 `GuiCustomizeWorldScreen` world generator customization state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomizeWorldState {
    pub sea_level: i32,
    pub caves: bool,
    pub strongholds: bool,
    pub villages: bool,
    pub mineshafts: bool,
    pub temples: bool,
    pub monuments: bool,
    pub ravines: bool,
    pub dungeons: bool,
    pub water_lakes: bool,
    pub lava_lakes: bool,
    pub lava_oceans: bool,
}

impl Default for CustomizeWorldState {
    fn default() -> Self {
        Self::new()
    }
}

/// Interactive action emitted by [`customize_world_click_at`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomizeWorldAction {
    SetSeaLevel(i32),
    ToggleCaves(bool),
    ToggleStrongholds(bool),
    ToggleVillages(bool),
    ToggleMineshafts(bool),
    ToggleTemples(bool),
    ToggleMonuments(bool),
    ToggleRavines(bool),
    ToggleDungeons(bool),
    ToggleWaterLakes(bool),
    ToggleLavaLakes(bool),
    ToggleLavaOceans(bool),
    Defaults,
    Done,
    Cancel,
}

/// All 7 vanilla Minecraft 1.8.9 `GuiScreenCustomizePresets` world presets in canonical order
/// (`GuiScreenCustomizePresets.java:108-143`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CustomizeWorldPreset {
    WaterWorld,
    IsleLand,
    CaversDelight,
    MountainMadness,
    Drought,
    CavesOfChaos,
    GoodLuck,
}

impl CustomizeWorldPreset {
    /// All 7 vanilla 1.8.9 Customized World presets (`GuiScreenCustomizePresets.java:108-143`).
    pub const ALL: [Self; 7] = [
        Self::WaterWorld,
        Self::IsleLand,
        Self::CaversDelight,
        Self::MountainMadness,
        Self::Drought,
        Self::CavesOfChaos,
        Self::GoodLuck,
    ];

    /// Vanilla 1.8.9 `en_US.lang` translation key for this preset.
    pub const fn translation_key(self) -> &'static str {
        match self {
            Self::WaterWorld => "createWorld.customize.custom.preset.waterWorld",
            Self::IsleLand => "createWorld.customize.custom.preset.isleLand",
            Self::CaversDelight => "createWorld.customize.custom.preset.caveDelight",
            Self::MountainMadness => "createWorld.customize.custom.preset.mountains",
            Self::Drought => "createWorld.customize.custom.preset.drought",
            Self::CavesOfChaos => "createWorld.customize.custom.preset.caveChaos",
            Self::GoodLuck => "createWorld.customize.custom.preset.goodLuck",
        }
    }

    /// Vanilla 1.8.9 localized display name for this preset.
    pub fn name(self) -> String {
        let fallback = match self {
            Self::WaterWorld => "Water World",
            Self::IsleLand => "Isle Land",
            Self::CaversDelight => "Caver's Delight",
            Self::MountainMadness => "Mountain Madness",
            Self::Drought => "Drought",
            Self::CavesOfChaos => "Caves of Chaos",
            Self::GoodLuck => "Good Luck",
        };
        tr(self.translation_key(), fallback).into_owned()
    }

    /// Vanilla 1.8.9 preset preview icon path (`GuiScreenCustomizePresets.java:111-141`).
    pub const fn texture_path(self) -> &'static str {
        match self {
            Self::WaterWorld => "textures/gui/presets/water.png",
            Self::IsleLand => "textures/gui/presets/isles.png",
            Self::CaversDelight => "textures/gui/presets/delight.png",
            Self::MountainMadness => "textures/gui/presets/madness.png",
            Self::Drought => "textures/gui/presets/drought.png",
            Self::CavesOfChaos => "textures/gui/presets/chaos.png",
            Self::GoodLuck => "textures/gui/presets/luck.png",
        }
    }

    /// Exact vanilla 1.8.9 `ChunkProviderSettings.Factory` JSON preset string
    /// (`GuiScreenCustomizePresets.java:109-140`).
    pub const fn preset_json(self) -> &'static str {
        match self {
            Self::WaterWorld => {
                r#"{ "coordinateScale":684.412, "heightScale":684.412, "upperLimitScale":512.0, "lowerLimitScale":512.0, "depthNoiseScaleX":200.0, "depthNoiseScaleZ":200.0, "depthNoiseScaleExponent":0.5, "mainNoiseScaleX":5000.0, "mainNoiseScaleY":1000.0, "mainNoiseScaleZ":5000.0, "baseSize":8.5, "stretchY":8.0, "biomeDepthWeight":2.0, "biomeDepthOffset":0.5, "biomeScaleWeight":2.0, "biomeScaleOffset":0.375, "useCaves":true, "useDungeons":true, "dungeonChance":8, "useStrongholds":true, "useVillages":true, "useMineShafts":true, "useTemples":true, "useRavines":true, "useWaterLakes":true, "waterLakeChance":4, "useLavaLakes":true, "lavaLakeChance":80, "useLavaOceans":false, "seaLevel":255 }"#
            }
            Self::IsleLand => {
                r#"{"coordinateScale":3000.0, "heightScale":6000.0, "upperLimitScale":250.0, "lowerLimitScale":512.0, "depthNoiseScaleX":200.0, "depthNoiseScaleZ":200.0, "depthNoiseScaleExponent":0.5, "mainNoiseScaleX":80.0, "mainNoiseScaleY":160.0, "mainNoiseScaleZ":80.0, "baseSize":8.5, "stretchY":10.0, "biomeDepthWeight":1.0, "biomeDepthOffset":0.0, "biomeScaleWeight":1.0, "biomeScaleOffset":0.0, "useCaves":true, "useDungeons":true, "dungeonChance":8, "useStrongholds":true, "useVillages":true, "useMineShafts":true, "useTemples":true, "useRavines":true, "useWaterLakes":true, "waterLakeChance":4, "useLavaLakes":true, "lavaLakeChance":80, "useLavaOceans":false, "seaLevel":63 }"#
            }
            Self::CaversDelight => {
                r#"{"coordinateScale":684.412, "heightScale":684.412, "upperLimitScale":512.0, "lowerLimitScale":512.0, "depthNoiseScaleX":200.0, "depthNoiseScaleZ":200.0, "depthNoiseScaleExponent":0.5, "mainNoiseScaleX":5000.0, "mainNoiseScaleY":1000.0, "mainNoiseScaleZ":5000.0, "baseSize":8.5, "stretchY":5.0, "biomeDepthWeight":2.0, "biomeDepthOffset":1.0, "biomeScaleWeight":4.0, "biomeScaleOffset":1.0, "useCaves":true, "useDungeons":true, "dungeonChance":8, "useStrongholds":true, "useVillages":true, "useMineShafts":true, "useTemples":true, "useRavines":true, "useWaterLakes":true, "waterLakeChance":4, "useLavaLakes":true, "lavaLakeChance":80, "useLavaOceans":false, "seaLevel":63 }"#
            }
            Self::MountainMadness => {
                r#"{"coordinateScale":738.41864, "heightScale":157.69133, "upperLimitScale":801.4267, "lowerLimitScale":1254.1643, "depthNoiseScaleX":374.93652, "depthNoiseScaleZ":288.65228, "depthNoiseScaleExponent":1.2092624, "mainNoiseScaleX":1355.9908, "mainNoiseScaleY":745.5343, "mainNoiseScaleZ":1183.464, "baseSize":1.8758626, "stretchY":1.7137525, "biomeDepthWeight":1.7553768, "biomeDepthOffset":3.4701107, "biomeScaleWeight":1.0, "biomeScaleOffset":2.535211, "useCaves":true, "useDungeons":true, "dungeonChance":8, "useStrongholds":true, "useVillages":true, "useMineShafts":true, "useTemples":true, "useRavines":true, "useWaterLakes":true, "waterLakeChance":4, "useLavaLakes":true, "lavaLakeChance":80, "useLavaOceans":false, "seaLevel":63 }"#
            }
            Self::Drought => {
                r#"{"coordinateScale":684.412, "heightScale":684.412, "upperLimitScale":512.0, "lowerLimitScale":512.0, "depthNoiseScaleX":200.0, "depthNoiseScaleZ":200.0, "depthNoiseScaleExponent":0.5, "mainNoiseScaleX":1000.0, "mainNoiseScaleY":3000.0, "mainNoiseScaleZ":1000.0, "baseSize":8.5, "stretchY":10.0, "biomeDepthWeight":1.0, "biomeDepthOffset":0.0, "biomeScaleWeight":1.0, "biomeScaleOffset":0.0, "useCaves":true, "useDungeons":true, "dungeonChance":8, "useStrongholds":true, "useVillages":true, "useMineShafts":true, "useTemples":true, "useRavines":true, "useWaterLakes":true, "waterLakeChance":4, "useLavaLakes":true, "lavaLakeChance":80, "useLavaOceans":false, "seaLevel":20 }"#
            }
            Self::CavesOfChaos => {
                r#"{"coordinateScale":684.412, "heightScale":684.412, "upperLimitScale":2.0, "lowerLimitScale":64.0, "depthNoiseScaleX":200.0, "depthNoiseScaleZ":200.0, "depthNoiseScaleExponent":0.5, "mainNoiseScaleX":80.0, "mainNoiseScaleY":160.0, "mainNoiseScaleZ":80.0, "baseSize":8.5, "stretchY":12.0, "biomeDepthWeight":1.0, "biomeDepthOffset":0.0, "biomeScaleWeight":1.0, "biomeScaleOffset":0.0, "useCaves":true, "useDungeons":true, "dungeonChance":8, "useStrongholds":true, "useVillages":true, "useMineShafts":true, "useTemples":true, "useRavines":true, "useWaterLakes":true, "waterLakeChance":4, "useLavaLakes":true, "lavaLakeChance":80, "useLavaOceans":false, "seaLevel":6 }"#
            }
            Self::GoodLuck => {
                r#"{"coordinateScale":684.412, "heightScale":684.412, "upperLimitScale":512.0, "lowerLimitScale":512.0, "depthNoiseScaleX":200.0, "depthNoiseScaleZ":200.0, "depthNoiseScaleExponent":0.5, "mainNoiseScaleX":80.0, "mainNoiseScaleY":160.0, "mainNoiseScaleZ":80.0, "baseSize":8.5, "stretchY":12.0, "biomeDepthWeight":1.0, "biomeDepthOffset":0.0, "biomeScaleWeight":1.0, "biomeScaleOffset":0.0, "useCaves":true, "useDungeons":true, "dungeonChance":8, "useStrongholds":true, "useVillages":true, "useMineShafts":true, "useTemples":true, "useRavines":true, "useWaterLakes":true, "waterLakeChance":4, "useLavaLakes":true, "lavaLakeChance":80, "useLavaOceans":true, "seaLevel":40 }"#
            }
        }
    }
}

impl CustomizeWorldState {
    /// Initializes page-1 settings from one of the 7 vanilla [`CustomizeWorldPreset`] definitions.
    pub const fn from_preset(preset: CustomizeWorldPreset) -> Self {
        let mut s = Self::new();
        match preset {
            CustomizeWorldPreset::WaterWorld => s.sea_level = 255,
            CustomizeWorldPreset::IsleLand
            | CustomizeWorldPreset::CaversDelight
            | CustomizeWorldPreset::MountainMadness => s.sea_level = 63,
            CustomizeWorldPreset::Drought => s.sea_level = 20,
            CustomizeWorldPreset::CavesOfChaos => s.sea_level = 6,
            CustomizeWorldPreset::GoodLuck => {
                s.sea_level = 40;
                s.lava_oceans = true;
            }
        }
        s
    }

    /// Creates vanilla 1.8.9 default world customization settings (`sea_level = 63`, structures ON).
    #[inline]
    pub const fn new() -> Self {
        Self {
            sea_level: WORLD_SEA_LEVEL_DEFAULT,
            caves: true,
            strongholds: true,
            villages: true,
            mineshafts: true,
            temples: true,
            monuments: true,
            ravines: true,
            dungeons: true,
            water_lakes: true,
            lava_lakes: true,
            lava_oceans: false,
        }
    }

    /// Resets every field back to vanilla 1.8.9 defaults.
    pub fn reset_defaults(&mut self) {
        *self = Self::new();
    }

    /// Applies a [`CustomizeWorldAction`] to `self`. Returns `true` on `Done` or `Cancel`.
    pub fn apply(&mut self, action: CustomizeWorldAction) -> bool {
        match action {
            CustomizeWorldAction::SetSeaLevel(level) => {
                self.sea_level = level.clamp(WORLD_SEA_LEVEL_MIN, WORLD_SEA_LEVEL_MAX);
                false
            }
            CustomizeWorldAction::ToggleCaves(v) => {
                self.caves = v;
                false
            }
            CustomizeWorldAction::ToggleStrongholds(v) => {
                self.strongholds = v;
                false
            }
            CustomizeWorldAction::ToggleVillages(v) => {
                self.villages = v;
                false
            }
            CustomizeWorldAction::ToggleMineshafts(v) => {
                self.mineshafts = v;
                false
            }
            CustomizeWorldAction::ToggleTemples(v) => {
                self.temples = v;
                false
            }
            CustomizeWorldAction::ToggleMonuments(v) => {
                self.monuments = v;
                false
            }
            CustomizeWorldAction::ToggleRavines(v) => {
                self.ravines = v;
                false
            }
            CustomizeWorldAction::ToggleDungeons(v) => {
                self.dungeons = v;
                false
            }
            CustomizeWorldAction::ToggleWaterLakes(v) => {
                self.water_lakes = v;
                false
            }
            CustomizeWorldAction::ToggleLavaLakes(v) => {
                self.lava_lakes = v;
                false
            }
            CustomizeWorldAction::ToggleLavaOceans(v) => {
                self.lava_oceans = v;
                false
            }
            CustomizeWorldAction::Defaults => {
                self.reset_defaults();
                false
            }
            CustomizeWorldAction::Done | CustomizeWorldAction::Cancel => true,
        }
    }
}

/// Converts sea level (`1..=255`) into normalized slider ratio `0.0..=1.0`.
#[inline]
pub fn sea_level_to_ratio(sea_level: i32) -> f32 {
    let clamped = sea_level.clamp(WORLD_SEA_LEVEL_MIN, WORLD_SEA_LEVEL_MAX);
    ((clamped - WORLD_SEA_LEVEL_MIN) as f32) / ((WORLD_SEA_LEVEL_MAX - WORLD_SEA_LEVEL_MIN) as f32)
}

/// Converts normalized slider ratio `0.0..=1.0` into sea level (`1..=255`).
#[inline]
pub fn ratio_to_sea_level(ratio: f32) -> i32 {
    let r = clamp_unit_ratio(ratio);
    let span = (WORLD_SEA_LEVEL_MAX - WORLD_SEA_LEVEL_MIN) as f32;
    ((WORLD_SEA_LEVEL_MIN as f32) + r * span)
        .round()
        .clamp(WORLD_SEA_LEVEL_MIN as f32, WORLD_SEA_LEVEL_MAX as f32) as i32
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a [`CustomizeWorldOption`] control.
#[inline]
pub const fn customize_world_option_rect(
    res: ScaledResolution,
    option: CustomizeWorldOption,
) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let idx = match option {
        CustomizeWorldOption::SeaLevel => 0,
        CustomizeWorldOption::Caves => 1,
        CustomizeWorldOption::Strongholds => 2,
        CustomizeWorldOption::Villages => 3,
        CustomizeWorldOption::Mineshafts => 4,
        CustomizeWorldOption::Temples => 5,
        CustomizeWorldOption::Monuments => 6,
        CustomizeWorldOption::Ravines => 7,
        CustomizeWorldOption::Dungeons => 8,
        CustomizeWorldOption::WaterLakes => 9,
        CustomizeWorldOption::LavaLakes => 10,
        CustomizeWorldOption::LavaOceans => 11,
    };
    let x = gui_width / 2 - 155 + (idx % 2) * 160;
    let y = 38 + 24 * (idx / 2);
    (x, y, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Bottom bar button rectangles for `GuiCustomizeWorldScreen` (`Defaults`, `Done`, `Cancel`).
#[inline]
pub const fn customize_world_defaults_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 - 155, gui_height - 27, 98, BUTTON_HEIGHT)
}

#[inline]
pub const fn customize_world_done_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 - 49, gui_height - 27, 98, BUTTON_HEIGHT)
}

#[inline]
pub const fn customize_world_cancel_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 + 57, gui_height - 27, 98, BUTTON_HEIGHT)
}

/// Formats the localized vanilla 1.8.9 display label for a [`CustomizeWorldOption`]
/// (`GuiCustomizeWorldScreen.java:96-116`).
pub fn format_customize_world_label(
    option: CustomizeWorldOption,
    state: &CustomizeWorldState,
) -> String {
    match option {
        CustomizeWorldOption::SeaLevel => format!(
            "{}: {}",
            tr("createWorld.customize.custom.seaLevel", "Sea Level"),
            state.sea_level
        ),
        CustomizeWorldOption::Caves => on_off_label(
            &tr("createWorld.customize.custom.useCaves", "Caves"),
            state.caves,
        ),
        CustomizeWorldOption::Strongholds => on_off_label(
            &tr("createWorld.customize.custom.useStrongholds", "Strongholds"),
            state.strongholds,
        ),
        CustomizeWorldOption::Villages => on_off_label(
            &tr("createWorld.customize.custom.useVillages", "Villages"),
            state.villages,
        ),
        CustomizeWorldOption::Mineshafts => on_off_label(
            &tr("createWorld.customize.custom.useMineShafts", "Mineshafts"),
            state.mineshafts,
        ),
        CustomizeWorldOption::Temples => on_off_label(
            &tr("createWorld.customize.custom.useTemples", "Temples"),
            state.temples,
        ),
        CustomizeWorldOption::Monuments => on_off_label(
            &tr("createWorld.customize.custom.useMonuments", "Ocean Monuments"),
            state.monuments,
        ),
        CustomizeWorldOption::Ravines => on_off_label(
            &tr("createWorld.customize.custom.useRavines", "Ravines"),
            state.ravines,
        ),
        CustomizeWorldOption::Dungeons => on_off_label(
            &tr("createWorld.customize.custom.useDungeons", "Dungeons"),
            state.dungeons,
        ),
        CustomizeWorldOption::WaterLakes => on_off_label(
            &tr("createWorld.customize.custom.useWaterLakes", "Water Lakes"),
            state.water_lakes,
        ),
        CustomizeWorldOption::LavaLakes => on_off_label(
            &tr("createWorld.customize.custom.useLavaLakes", "Lava Lakes"),
            state.lava_lakes,
        ),
        CustomizeWorldOption::LavaOceans => on_off_label(
            &tr("createWorld.customize.custom.useLavaOceans", "Lava Oceans"),
            state.lava_oceans,
        ),
    }
}

/// Hit-tests `GuiCustomizeWorldScreen` at physical display pixel `(mouse_x_px, mouse_y_px)`.
pub fn customize_world_click_at(
    res: ScaledResolution,
    state: &CustomizeWorldState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<CustomizeWorldAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let slider_gui_x = mouse_x_px / (res.scale_factor as f32);

    // Check bottom bar first so footer buttons always win over clipped content
    let (dx, dy, dw, dh) = customize_world_defaults_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, dx, dy, dw, dh) {
        return Some(CustomizeWorldAction::Defaults);
    }
    let (ox, oy, ow, oh) = customize_world_done_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, ox, oy, ow, oh) {
        return Some(CustomizeWorldAction::Done);
    }
    let (cx, cy, cw, ch) = customize_world_cancel_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, cx, cy, cw, ch) {
        return Some(CustomizeWorldAction::Cancel);
    }

    let top = 32;
    let bottom = ((res.scaled_height as i32) - 32).max(top);
    if mouse_gui_y < top || mouse_gui_y >= bottom {
        return None;
    }

    for opt in CUSTOMIZE_WORLD_OPTIONS {
        let (bx, by, bw, bh) = customize_world_option_rect(res, opt);
        if !point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            continue;
        }
        return Some(match opt {
            CustomizeWorldOption::SeaLevel => {
                let ratio = slider_ratio_at(slider_gui_x, bx, bw);
                CustomizeWorldAction::SetSeaLevel(ratio_to_sea_level(ratio))
            }
            CustomizeWorldOption::Caves => CustomizeWorldAction::ToggleCaves(!state.caves),
            CustomizeWorldOption::Strongholds => {
                CustomizeWorldAction::ToggleStrongholds(!state.strongholds)
            }
            CustomizeWorldOption::Villages => CustomizeWorldAction::ToggleVillages(!state.villages),
            CustomizeWorldOption::Mineshafts => {
                CustomizeWorldAction::ToggleMineshafts(!state.mineshafts)
            }
            CustomizeWorldOption::Temples => CustomizeWorldAction::ToggleTemples(!state.temples),
            CustomizeWorldOption::Monuments => {
                CustomizeWorldAction::ToggleMonuments(!state.monuments)
            }
            CustomizeWorldOption::Ravines => CustomizeWorldAction::ToggleRavines(!state.ravines),
            CustomizeWorldOption::Dungeons => CustomizeWorldAction::ToggleDungeons(!state.dungeons),
            CustomizeWorldOption::WaterLakes => {
                CustomizeWorldAction::ToggleWaterLakes(!state.water_lakes)
            }
            CustomizeWorldOption::LavaLakes => {
                CustomizeWorldAction::ToggleLavaLakes(!state.lava_lakes)
            }
            CustomizeWorldOption::LavaOceans => {
                CustomizeWorldAction::ToggleLavaOceans(!state.lava_oceans)
            }
        });
    }

    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiCustomizeWorldScreen` draw batches.
pub fn build_customize_world_screen(
    res: ScaledResolution,
    state: &CustomizeWorldState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);
    let top = 32;
    let bottom = (gui_height - 32).max(top);

    // 1. Recessed viewport + top/bottom dirt caps & 4px edge shadows
    push_scrolled_background(
        out.batch_mut(ScreenTexture::OptionsBackground),
        0,
        top,
        gui_width,
        bottom - top,
        gui_scale,
        true,
        0,
    );

    let mut content_widgets = UiDrawList::new();
    let mut content_labels: Vec<(i32, i32, i32, i32, String, [f32; 4])> = Vec::new();
    for opt in CUSTOMIZE_WORLD_OPTIONS {
        let (bx, by, bw, bh) = customize_world_option_rect(res, opt);
        let hovered = mouse_gui.is_some_and(|(mx, my)| {
            my >= top && my < bottom && point_in_rect(mx, my, bx, by, bw, bh)
        });
        if opt.is_slider() {
            push_vanilla_slider(
                &mut content_widgets,
                bx,
                by,
                bw,
                bh,
                sea_level_to_ratio(state.sea_level),
                gui_scale,
            );
        } else {
            push_vanilla_button_bg(
                &mut content_widgets,
                bx,
                by,
                bw,
                bh,
                button_uv(true, hovered),
                gui_scale,
            );
        }
        let label = format_customize_world_label(opt, state);
        content_labels.push((
            bx,
            by,
            bw,
            bh,
            label,
            button_text_color(true, hovered),
        ));
    }
    out.push(ScreenTexture::GuiWidgets, content_widgets);
    for (bx, by, bw, bh, label, color) in content_labels {
        push_centered_button_label(&mut out, bx, by, bw, bh, &label, color, gui_scale);
    }

    push_slot_overlays_and_scrollbar(&mut out, gui_width, gui_height, top, bottom, bottom - top, 0, 0, gui_width, gui_scale);

    // 2. Fixed header & bottom action bar (`Defaults`, `Done`, `Cancel`)
    let mut fixed_widgets = UiDrawList::new();
    let (dx, dy, dw, dh) = customize_world_defaults_rect(res);
    let def_hov = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, dx, dy, dw, dh));
    push_vanilla_button_bg(
        &mut fixed_widgets,
        dx,
        dy,
        dw,
        dh,
        button_uv(true, def_hov),
        gui_scale,
    );

    let (ox, oy, ow, oh) = customize_world_done_rect(res);
    let done_hov = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, ox, oy, ow, oh));
    push_vanilla_button_bg(
        &mut fixed_widgets,
        ox,
        oy,
        ow,
        oh,
        button_uv(true, done_hov),
        gui_scale,
    );

    let (cx, cy, cw, ch) = customize_world_cancel_rect(res);
    let cancel_hov = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, cx, cy, cw, ch));
    push_vanilla_button_bg(
        &mut fixed_widgets,
        cx,
        cy,
        cw,
        ch,
        button_uv(true, cancel_hov),
        gui_scale,
    );
    out.push(ScreenTexture::GuiWidgets, fixed_widgets);

    let title = tr("options.customizeTitle", "Customize World Settings");
    let subtitle = tr("createWorld.customize.custom.page0", "Basic Settings");
    let defaults_label = tr("createWorld.customize.custom.defaults", "Defaults");
    let done_label = tr("gui.done", "Done");
    let cancel_label = tr("gui.cancel", "Cancel");

    push_centered_title_screen(&mut out, gui_width, 8, &title, gui_scale);
    let sub_w = measure_unicode_text(1.0, &subtitle);
    push_screen_text(
        &mut out,
        (((gui_width as f32) - sub_w) * 0.5) * gui_scale,
        20.0 * gui_scale,
        gui_scale,
        &subtitle,
        LABEL_GRAY,
        true,
    );
    push_centered_button_label(
        &mut out,
        dx,
        dy,
        dw,
        dh,
        &defaults_label,
        button_text_color(true, def_hov),
        gui_scale,
    );
    push_centered_button_label(
        &mut out,
        ox,
        oy,
        ow,
        oh,
        &done_label,
        button_text_color(true, done_hov),
        gui_scale,
    );
    push_centered_button_label(
        &mut out,
        cx,
        cy,
        cw,
        ch,
        &cancel_label,
        button_text_color(true, cancel_hov),
        gui_scale,
    );
    out.prune_empty();
    out
}
