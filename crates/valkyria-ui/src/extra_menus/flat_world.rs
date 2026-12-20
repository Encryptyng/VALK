//! GuiCreateFlatWorld + GuiFlatPresets

use super::{
    BLACK, FLAT_LIST_BOTTOM_MARGIN, FLAT_LIST_TOP, FLAT_PRESETS_LIST_BOTTOM_MARGIN, FLAT_PRESETS_LIST_TOP,
    FLAT_PRESETS_ROW_HEIGHT, FLAT_ROW_HEIGHT, LABEL_GRAY, OPTION_BUTTON_WIDTH, SELECTION_BORDER_GRAY,
    UV_STATS_SLOT_BG, WHITE, push_slot_overlays_and_scrollbar, vanilla_189_biome_name,
};
use crate::components::{
    clamped_scroll_i32, is_valid_resolution, point_in_rect, push_scaled_rect, push_scaled_textured_rect,
};
use crate::components::background::push_scrolled_background;
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::components::text::{push_centered_button_label, push_centered_title_screen};
use crate::debug_and_widgets::GuiTextField;
use crate::i18n_bridge::tr;
use crate::quad::{UiDrawList, measure_text, measure_unicode_text};
use crate::screens::{BUTTON_HEIGHT, ScreenDrawBatches, ScreenTexture, mouse_to_gui, push_screen_text};
use crate::vanilla_hud::ScaledResolution;

/// A single Superflat layer entry displayed in `GuiCreateFlatWorld`.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatLayerEntry {
    /// Namespaced block identifier (e.g. `"minecraft:grass"`).
    pub block_id: String,
    /// Human-readable display name (e.g. `"Grass Block"`).
    pub display_name: String,
    /// Layer thickness in blocks (`>= 1`).
    pub layer_count: u16,
    /// Representative RGB swatch color shown inside the 18×18 icon slot.
    pub swatch_color: [f32; 4],
}

impl FlatLayerEntry {
    /// Creates a new Superflat layer entry.
    pub fn new(
        block_id: impl Into<String>,
        display_name: impl Into<String>,
        layer_count: u16,
        swatch_color: [f32; 4],
    ) -> Self {
        Self {
            block_id: block_id.into(),
            display_name: display_name.into(),
            layer_count: layer_count.max(1),
            swatch_color,
        }
    }

    /// Formats the right-column height string (`"1"` or `"{count}"`).
    pub fn height_label(&self) -> String {
        self.layer_count.to_string()
    }
}

/// All 8 vanilla Minecraft 1.8.9 `GuiFlatPresets` Superflat presets in canonical order
/// (`GuiFlatPresets.java:141-221`; `"The Void"` was added in 1.9 and is excluded).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlatPreset {
    ClassicFlat,
    TunnelersDream,
    WaterWorld,
    Overworld,
    SnowyKingdom,
    BottomlessPit,
    Desert,
    RedstoneReady,
}

impl FlatPreset {
    /// All 8 vanilla 1.8.9 Superflat presets (`GuiFlatPresets.java:141-221`).
    pub const ALL: [Self; 8] = [
        Self::ClassicFlat,
        Self::TunnelersDream,
        Self::WaterWorld,
        Self::Overworld,
        Self::SnowyKingdom,
        Self::BottomlessPit,
        Self::Desert,
        Self::RedstoneReady,
    ];

    /// Exact vanilla 1.8.9 preset name (`GuiFlatPresets.java:141-220`).
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ClassicFlat => "Classic Flat",
            Self::TunnelersDream => "Tunnelers' Dream",
            Self::WaterWorld => "Water World",
            Self::Overworld => "Overworld",
            Self::SnowyKingdom => "Snowy Kingdom",
            Self::BottomlessPit => "Bottomless Pit",
            Self::Desert => "Desert",
            Self::RedstoneReady => "Redstone Ready",
        }
    }

    /// Vanilla 1.8.9 biome ID used by this preset.
    #[inline]
    pub const fn biome_id(self) -> u8 {
        match self {
            Self::ClassicFlat | Self::Overworld | Self::BottomlessPit => 1,
            Self::TunnelersDream => 3,
            Self::WaterWorld => 24,
            Self::SnowyKingdom => 12,
            Self::Desert | Self::RedstoneReady => 2,
        }
    }

    /// Biome display name used by this preset (canonical `valkyria-core` biome registry).
    #[inline]
    pub const fn biome_name(self) -> &'static str {
        vanilla_189_biome_name(self.biome_id())
    }

    /// Exact vanilla 1.8.9 preset generator string (`GuiFlatPresets.java:141-221`).
    #[inline]
    pub const fn preset_code(self) -> &'static str {
        match self {
            Self::ClassicFlat => "3;minecraft:bedrock,2*minecraft:dirt,minecraft:grass;1;village",
            Self::TunnelersDream => {
                "3;minecraft:bedrock,230*minecraft:stone,5*minecraft:dirt,minecraft:grass;3;biome_1,dungeon,decoration,stronghold,mineshaft"
            }
            Self::WaterWorld => {
                "3;minecraft:bedrock,5*minecraft:stone,5*minecraft:dirt,5*minecraft:sand,90*minecraft:water;24;biome_1,oceanmonument"
            }
            Self::Overworld => {
                "3;minecraft:bedrock,59*minecraft:stone,3*minecraft:dirt,minecraft:grass;1;village,biome_1,decoration,stronghold,mineshaft,lake,lava_lake,dungeon"
            }
            Self::SnowyKingdom => {
                "3;minecraft:bedrock,59*minecraft:stone,3*minecraft:dirt,minecraft:grass,minecraft:snow_layer;12;village,biome_1"
            }
            Self::BottomlessPit => {
                "3;2*minecraft:cobblestone,3*minecraft:dirt,minecraft:grass;1;village,biome_1"
            }
            Self::Desert => {
                "3;minecraft:bedrock,3*minecraft:stone,52*minecraft:sandstone,8*minecraft:sand;2;village,biome_1,decoration,stronghold,mineshaft,dungeon"
            }
            Self::RedstoneReady => {
                "3;minecraft:bedrock,3*minecraft:stone,52*minecraft:sandstone;2;"
            }
        }
    }

    /// Representative icon color shown next to the preset row in `GuiFlatPresets`.
    #[inline]
    pub const fn icon_color(self) -> [f32; 4] {
        match self {
            Self::ClassicFlat => [0.35, 0.65, 0.25, 1.0],
            Self::TunnelersDream => [0.50, 0.50, 0.52, 1.0],
            Self::WaterWorld => [0.18, 0.42, 0.85, 1.0],
            Self::Overworld => [0.28, 0.58, 0.22, 1.0],
            Self::SnowyKingdom => [0.92, 0.96, 1.0, 1.0],
            Self::BottomlessPit => [0.46, 0.46, 0.46, 1.0],
            Self::Desert => [0.86, 0.80, 0.56, 1.0],
            Self::RedstoneReady => [0.82, 0.14, 0.12, 1.0],
        }
    }

    /// Returns the Superflat layer list ordered top-to-bottom (matching `GuiCreateFlatWorld` display).
    pub fn layers(self) -> Vec<FlatLayerEntry> {
        let bedrock = || FlatLayerEntry::new("minecraft:bedrock", "Bedrock", 1, [0.28, 0.28, 0.28, 1.0]);
        let stone = |n| FlatLayerEntry::new("minecraft:stone", "Stone", n, [0.50, 0.50, 0.52, 1.0]);
        let cobble = |n| FlatLayerEntry::new("minecraft:cobblestone", "Cobblestone", n, [0.45, 0.45, 0.45, 1.0]);
        let dirt = |n| FlatLayerEntry::new("minecraft:dirt", "Dirt", n, [0.52, 0.36, 0.24, 1.0]);
        let grass = || FlatLayerEntry::new("minecraft:grass", "Grass Block", 1, [0.35, 0.65, 0.25, 1.0]);
        let sand = |n| FlatLayerEntry::new("minecraft:sand", "Sand", n, [0.86, 0.80, 0.56, 1.0]);
        let sandstone = |n| FlatLayerEntry::new("minecraft:sandstone", "Sandstone", n, [0.84, 0.78, 0.58, 1.0]);
        let water = |n| FlatLayerEntry::new("minecraft:water", "Water", n, [0.18, 0.42, 0.85, 1.0]);
        let snow = || FlatLayerEntry::new("minecraft:snow_layer", "Snow", 1, [0.94, 0.97, 1.0, 1.0]);

        match self {
            Self::ClassicFlat => vec![grass(), dirt(2), bedrock()],
            Self::TunnelersDream => vec![grass(), dirt(5), stone(230), bedrock()],
            Self::WaterWorld => vec![water(90), sand(5), dirt(5), stone(5), bedrock()],
            Self::Overworld => vec![grass(), dirt(3), stone(59), bedrock()],
            Self::SnowyKingdom => vec![snow(), grass(), dirt(3), stone(59), bedrock()],
            Self::BottomlessPit => vec![grass(), dirt(3), cobble(2)],
            Self::Desert => vec![sand(8), sandstone(52), stone(3), bedrock()],
            Self::RedstoneReady => vec![sandstone(52), stone(3), bedrock()],
        }
    }
}

/// Combined state for `GuiCreateFlatWorld` and its `GuiFlatPresets` sub-screen.
#[derive(Clone, Debug)]
pub struct FlatWorldState {
    /// Layers ordered top-to-bottom as displayed in `GuiCreateFlatWorld`.
    pub layers: Vec<FlatLayerEntry>,
    /// Currently selected layer index in [`Self::layers`].
    pub selected_layer: Option<usize>,
    /// When `true`, displays `GuiFlatPresets`; when `false`, displays `GuiCreateFlatWorld`.
    pub showing_presets: bool,
    /// Currently highlighted preset index (`0..9`) in `GuiFlatPresets`.
    pub selected_preset: usize,
    /// Editable shareable preset string field in `GuiFlatPresets`.
    pub preset_field: GuiTextField,
    /// Vertical scroll offset in scaled GUI pixels for the active list.
    pub scroll_offset: f32,
    /// Current Superflat biome name.
    pub biome_name: String,
}

impl Default for FlatWorldState {
    fn default() -> Self {
        Self::new()
    }
}

/// Interactive action emitted by [`flat_world_click_at`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlatWorldAction {
    SelectLayer(usize),
    RemoveLayer,
    OpenPresets,
    SelectPreset(FlatPreset),
    UsePreset(FlatPreset),
    CancelPresets,
    Done,
    Cancel,
}

impl FlatWorldState {
    /// Creates a new [`FlatWorldState`] initialized with vanilla `Classic Flat`.
    pub fn new() -> Self {
        let preset = FlatPreset::ClassicFlat;
        let mut preset_field = GuiTextField::new(0, 50, 40, 300, 20);
        preset_field.set_max_string_length(1230);
        preset_field.set_text(preset.preset_code());
        Self {
            layers: preset.layers(),
            selected_layer: None,
            showing_presets: false,
            selected_preset: 0,
            preset_field,
            scroll_offset: 0.0,
            biome_name: preset.biome_name().to_string(),
        }
    }

    /// Loads one of the 9 vanilla presets into `self.layers` and updates biome & preset code.
    pub fn apply_preset(&mut self, preset: FlatPreset) {
        self.layers = preset.layers();
        self.selected_layer = None;
        self.biome_name = preset.biome_name().to_string();
        if let Some(idx) = FlatPreset::ALL.iter().position(|&p| p == preset) {
            self.selected_preset = idx;
        }
        self.preset_field.set_text(preset.preset_code());
        self.scroll_offset = 0.0;
    }

    /// Returns `true` if a valid layer is currently selected and can be removed.
    #[inline]
    pub fn can_remove_layer(&self) -> bool {
        self.selected_layer.is_some_and(|i| i < self.layers.len()) && !self.layers.is_empty()
    }

    /// Removes the currently selected layer. Returns `true` if a layer was removed.
    pub fn remove_selected_layer(&mut self) -> bool {
        let Some(idx) = self.selected_layer else {
            return false;
        };
        if idx >= self.layers.len() {
            self.selected_layer = None;
            return false;
        }
        self.layers.remove(idx);
        if self.layers.is_empty() {
            self.selected_layer = None;
        } else {
            self.selected_layer = Some(idx.min(self.layers.len() - 1));
        }
        true
    }

    /// Sum of block heights across all configured layers.
    pub fn total_height(&self) -> u32 {
        self.layers.iter().map(|l| l.layer_count as u32).sum()
    }

    /// Returns the currently highlighted preset in `GuiFlatPresets`.
    #[inline]
    pub fn active_preset(&self) -> FlatPreset {
        FlatPreset::ALL[self.selected_preset.min(FlatPreset::ALL.len() - 1)]
    }

    /// Applies a [`FlatWorldAction`] to `self`. Returns `true` on screen exit (`Done` or `Cancel`).
    pub fn apply(&mut self, action: FlatWorldAction) -> bool {
        match action {
            FlatWorldAction::SelectLayer(idx) => {
                if idx < self.layers.len() {
                    self.selected_layer = Some(idx);
                }
                false
            }
            FlatWorldAction::RemoveLayer => {
                self.remove_selected_layer();
                false
            }
            FlatWorldAction::OpenPresets => {
                self.showing_presets = true;
                self.scroll_offset = 0.0;
                self.preset_field
                    .set_text(self.active_preset().preset_code());
                false
            }
            FlatWorldAction::SelectPreset(preset) => {
                if let Some(idx) = FlatPreset::ALL.iter().position(|&p| p == preset) {
                    self.selected_preset = idx;
                }
                self.preset_field.set_text(preset.preset_code());
                false
            }
            FlatWorldAction::UsePreset(preset) => {
                let code = self.preset_field.text().trim().to_string();
                if code.is_empty() || code == preset.preset_code() {
                    self.apply_preset(preset);
                } else if let Some((layers, biome_name)) = parse_flat_preset_code(&code) {
                    self.layers = layers;
                    self.selected_layer = None;
                    if let Some(b) = biome_name {
                        self.biome_name = b;
                    }
                    self.scroll_offset = 0.0;
                } else {
                    self.apply_preset(preset);
                }
                self.showing_presets = false;
                false
            }
            FlatWorldAction::CancelPresets => {
                self.showing_presets = false;
                self.scroll_offset = 0.0;
                false
            }
            FlatWorldAction::Done | FlatWorldAction::Cancel => true,
        }
    }
}

/// Parses a vanilla 1.8.9 `FlatGeneratorInfo.createFlatGeneratorFromString` preset string
/// (e.g. `"3;minecraft:bedrock,2*minecraft:dirt,minecraft:grass;1;village"`) into top-to-bottom
/// [`FlatLayerEntry`] layers plus optional biome name.
fn parse_flat_preset_code(code: &str) -> Option<(Vec<FlatLayerEntry>, Option<String>)> {
    let parts: Vec<&str> = code.split(';').collect();
    if parts.is_empty() {
        return None;
    }
    let layers_str = if parts.len() >= 2 && parts[0].trim().parse::<u32>().is_ok() {
        parts[1].trim()
    } else {
        parts[0].trim()
    };
    if layers_str.is_empty() {
        return None;
    }
    let mut parsed_bottom_up: Vec<FlatLayerEntry> = Vec::new();
    for token in layers_str.split(',') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let (count, raw_block) = if let Some((c_str, b_str)) = token.split_once('*').or_else(|| token.split_once('x')) {
            let count = c_str.trim().parse::<u16>().ok()?.clamp(1, 256);
            (count, b_str.trim())
        } else {
            (1u16, token)
        };
        if raw_block.is_empty() {
            continue;
        }
        let block_id = if raw_block.contains(':') {
            raw_block.to_string()
        } else {
            format!("minecraft:{raw_block}")
        };
        let short = block_id.rsplit(':').next().unwrap_or(&block_id);
        let display_name = short
            .split('_')
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut chs = w.chars();
                match chs.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), chs.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let color = match short {
            "bedrock" => [0.28, 0.28, 0.28, 1.0],
            "stone" => [0.50, 0.50, 0.52, 1.0],
            "cobblestone" => [0.45, 0.45, 0.45, 1.0],
            "dirt" => [0.52, 0.36, 0.24, 1.0],
            "grass" => [0.35, 0.65, 0.25, 1.0],
            "sand" => [0.86, 0.80, 0.56, 1.0],
            "sandstone" => [0.84, 0.78, 0.58, 1.0],
            "water" | "flowing_water" => [0.18, 0.42, 0.85, 1.0],
            "snow" | "snow_layer" => [0.94, 0.97, 1.0, 1.0],
            "air" => [0.18, 0.18, 0.22, 1.0],
            _ => [0.55, 0.55, 0.58, 1.0],
        };
        parsed_bottom_up.push(FlatLayerEntry::new(block_id, display_name, count, color));
    }
    if parsed_bottom_up.is_empty() {
        return None;
    }
    // `GuiCreateFlatWorld` displays layers top-to-bottom.
    parsed_bottom_up.reverse();
    let biome_name = parts
        .get(2)
        .and_then(|s| s.trim().parse::<u8>().ok())
        .map(|id| {
            vanilla_189_biome_name(id).to_string()
        });
    Some((parsed_bottom_up, biome_name))
}


/// Button rectangles for `GuiCreateFlatWorld` (`Remove Layer`, `Presets`, `Done`, `Cancel`).
#[inline]
pub const fn flat_remove_layer_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 - 155, gui_height - 52, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
}

#[inline]
pub const fn flat_presets_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 + 5, gui_height - 52, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
}

#[inline]
pub const fn flat_done_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 - 155, gui_height - 28, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
}

#[inline]
pub const fn flat_cancel_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 + 5, gui_height - 28, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Button rectangles for `GuiFlatPresets` (`Use Preset`, `Cancel`).
#[inline]
pub const fn flat_use_preset_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    flat_done_button_rect(res)
}

#[inline]
pub const fn flat_cancel_presets_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    flat_cancel_button_rect(res)
}

/// Hit-tests `GuiCreateFlatWorld` / `GuiFlatPresets` at physical pixel `(mouse_x_px, mouse_y_px)`.
pub fn flat_world_click_at(
    res: ScaledResolution,
    state: &FlatWorldState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<FlatWorldAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;

    if state.showing_presets {
        let (ux, uy, uw, uh) = flat_use_preset_rect(res);
        if point_in_rect(mouse_gui_x, mouse_gui_y, ux, uy, uw, uh) {
            return Some(FlatWorldAction::UsePreset(state.active_preset()));
        }
        let (cx, cy, cw, ch) = flat_cancel_presets_rect(res);
        if point_in_rect(mouse_gui_x, mouse_gui_y, cx, cy, cw, ch) {
            return Some(FlatWorldAction::CancelPresets);
        }

        let top = FLAT_PRESETS_LIST_TOP;
        let bottom = (gui_height - FLAT_PRESETS_LIST_BOTTOM_MARGIN).max(top);
        let list_x = gui_width / 2 - 140;
        let list_w = 280;
        if point_in_rect(mouse_gui_x, mouse_gui_y, list_x, top, list_w, bottom - top) {
            let content_h = (FlatPreset::ALL.len() as i32) * FLAT_PRESETS_ROW_HEIGHT;
            let max_scroll = (content_h - (bottom - top - 4).max(0)).max(0);
            let scroll = clamped_scroll_i32(state.scroll_offset, max_scroll);
            let rel_y = mouse_gui_y - top - 4 + scroll;
            if rel_y >= 0 {
                let idx = (rel_y / FLAT_PRESETS_ROW_HEIGHT) as usize;
                if let Some(&preset) = FlatPreset::ALL.get(idx) {
                    return Some(FlatWorldAction::SelectPreset(preset));
                }
            }
        }
        return None;
    }

    // Main `GuiCreateFlatWorld` buttons
    let (rx, ry, rw, rh) = flat_remove_layer_rect(res);
    if state.can_remove_layer() && point_in_rect(mouse_gui_x, mouse_gui_y, rx, ry, rw, rh) {
        return Some(FlatWorldAction::RemoveLayer);
    }
    let (px, py, pw, ph) = flat_presets_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, px, py, pw, ph) {
        return Some(FlatWorldAction::OpenPresets);
    }
    let (dx, dy, dw, dh) = flat_done_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, dx, dy, dw, dh) {
        return Some(FlatWorldAction::Done);
    }
    let (cx, cy, cw, ch) = flat_cancel_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, cx, cy, cw, ch) {
        return Some(FlatWorldAction::Cancel);
    }

    // Layer list hit-testing
    let top = FLAT_LIST_TOP;
    let bottom = (gui_height - FLAT_LIST_BOTTOM_MARGIN).max(top);
    let list_x = gui_width / 2 - 140;
    let list_w = 280;
    if point_in_rect(mouse_gui_x, mouse_gui_y, list_x, top, list_w, bottom - top) {
        let content_h = (state.layers.len() as i32) * FLAT_ROW_HEIGHT;
        let max_scroll = (content_h - (bottom - top - 4).max(0)).max(0);
        let scroll = clamped_scroll_i32(state.scroll_offset, max_scroll);
        let rel_y = mouse_gui_y - top - 4 + scroll;
        if rel_y >= 0 {
            let idx = (rel_y / FLAT_ROW_HEIGHT) as usize;
            if idx < state.layers.len() {
                return Some(FlatWorldAction::SelectLayer(idx));
            }
        }
    }

    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiCreateFlatWorld` or `GuiFlatPresets` draw batches.
pub fn build_flat_world_screen(
    res: ScaledResolution,
    state: &FlatWorldState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    elapsed_secs: f64,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);
    let list_x = gui_width / 2 - 140;
    let list_w = 280;

    if state.showing_presets {
        let top = FLAT_PRESETS_LIST_TOP;
        let bottom = (gui_height - FLAT_PRESETS_LIST_BOTTOM_MARGIN).max(top);
        let content_h = (FlatPreset::ALL.len() as i32) * FLAT_PRESETS_ROW_HEIGHT;
        let max_scroll = (content_h - (bottom - top - 4).max(0)).max(0);
        let scroll = clamped_scroll_i32(state.scroll_offset, max_scroll);

        // 1. Recessed viewport background
        push_scrolled_background(
            out.batch_mut(ScreenTexture::OptionsBackground),
            0,
            top,
            gui_width,
            bottom - top,
            gui_scale,
            true,
            scroll,
        );

        // 2. Preset rows
        let mut row_solid = UiDrawList::new();
        let mut row_slot_frames = UiDrawList::new();
        let mut row_font = UiDrawList::new();
        for (idx, preset) in FlatPreset::ALL.iter().enumerate() {
            let row_y = top + 4 + (idx as i32) * FLAT_PRESETS_ROW_HEIGHT - scroll;
            if row_y + FLAT_PRESETS_ROW_HEIGHT <= top || row_y >= bottom {
                continue;
            }
            let selected = idx == state.selected_preset;
            if selected {
                // Exact GuiSlot.java:330-342 selection frame width: `[list_x..list_x+list_w]`
                push_scaled_rect(
                    &mut row_solid,
                    list_x,
                    row_y - 1,
                    list_w,
                    FLAT_PRESETS_ROW_HEIGHT,
                    SELECTION_BORDER_GRAY,
                    gui_scale,
                );
                push_scaled_rect(
                    &mut row_solid,
                    list_x + 1,
                    row_y,
                    (list_w - 2).max(0),
                    FLAT_PRESETS_ROW_HEIGHT - 2,
                    BLACK,
                    gui_scale,
                );
            }

            // Authentic 18x18 `stats_icons.png` slot frame (`GuiFlatPresets.func_148171_c`, zero fake solid swatch)
            push_scaled_textured_rect(
                &mut row_slot_frames,
                list_x + 4,
                row_y + 2,
                18,
                18,
                UV_STATS_SLOT_BG,
                WHITE,
                gui_scale,
            );
            row_font.push_text(
                ((list_x + 28) as f32) * gui_scale,
                ((row_y + 7) as f32) * gui_scale,
                gui_scale,
                preset.name(),
                WHITE,
                true,
            );
        }
        out.push(ScreenTexture::Solid, row_solid);
        out.push(ScreenTexture::StatsIcons, row_slot_frames);
        out.push(ScreenTexture::FontAscii, row_font);

        // 3. Dirt caps, shadows, scrollbar
        push_slot_overlays_and_scrollbar(
            &mut out,
            gui_width,
            gui_height,
            top,
            bottom,
            content_h,
            scroll,
            max_scroll,
            gui_width / 2 + 144,
            gui_scale,
        );

        // 4. Header text + preset share box + bottom buttons
        let preset_rect = (50, 40, (gui_width - 100).max(80), 20);
        state.preset_field.render_at(&mut out, res, preset_rect, elapsed_secs);

        // Exact GuiFlatPresets.java:92-94 labels (localized + Unicode)
        let presets_title = tr("createWorld.customize.presets.title", "Select a Preset");
        let presets_share = tr(
            "createWorld.customize.presets.share",
            "Want to share your preset with someone? Use the box below!",
        );
        let presets_list = tr(
            "createWorld.customize.presets.list",
            "Or use one of the presets below!",
        );
        let use_preset_label = tr("createWorld.customize.presets.select", "Use Preset");
        let cancel_label = tr("gui.cancel", "Cancel");

        let mut widgets = UiDrawList::new();
        let (ux, uy, uw, uh) = flat_use_preset_rect(res);
        let use_hov = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, ux, uy, uw, uh));
        push_vanilla_button_bg(
            &mut widgets,
            ux,
            uy,
            uw,
            uh,
            button_uv(true, use_hov),
            gui_scale,
        );
        let (cx, cy, cw, ch) = flat_cancel_presets_rect(res);
        let cancel_hov = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, cx, cy, cw, ch));
        push_vanilla_button_bg(
            &mut widgets,
            cx,
            cy,
            cw,
            ch,
            button_uv(true, cancel_hov),
            gui_scale,
        );
        out.push(ScreenTexture::GuiWidgets, widgets);

        push_centered_title_screen(&mut out, gui_width, 8, &presets_title, gui_scale);
        push_screen_text(&mut out, 50.0 * gui_scale, 30.0 * gui_scale, gui_scale, &presets_share, LABEL_GRAY, true);
        push_screen_text(&mut out, 50.0 * gui_scale, 70.0 * gui_scale, gui_scale, &presets_list, LABEL_GRAY, true);
        push_centered_button_label(
            &mut out,
            ux,
            uy,
            uw,
            uh,
            &use_preset_label,
            button_text_color(true, use_hov),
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
        return out;
    }

    // Main `GuiCreateFlatWorld` view
    let top = FLAT_LIST_TOP;
    let bottom = (gui_height - FLAT_LIST_BOTTOM_MARGIN).max(top);
    let content_h = (state.layers.len() as i32) * FLAT_ROW_HEIGHT;
    let max_scroll = (content_h - (bottom - top - 4).max(0)).max(0);
    let scroll = clamped_scroll_i32(state.scroll_offset, max_scroll);

    push_scrolled_background(
        out.batch_mut(ScreenTexture::OptionsBackground),
        0,
        top,
        gui_width,
        bottom - top,
        gui_scale,
        true,
        scroll,
    );

    let mut row_solid = UiDrawList::new();
    let mut row_slot_frames = UiDrawList::new();
    let mut row_font = UiDrawList::new();
    for (idx, layer) in state.layers.iter().enumerate() {
        let row_y = top + 4 + (idx as i32) * FLAT_ROW_HEIGHT - scroll;
        if row_y + FLAT_ROW_HEIGHT <= top || row_y >= bottom {
            continue;
        }
        let selected = state.selected_layer == Some(idx);
        if selected {
            // Exact GuiSlot.java:330-342 selection frame width: `[list_x..list_x+list_w]`
            push_scaled_rect(
                &mut row_solid,
                list_x,
                row_y - 1,
                list_w,
                FLAT_ROW_HEIGHT,
                SELECTION_BORDER_GRAY,
                gui_scale,
            );
            push_scaled_rect(
                &mut row_solid,
                list_x + 1,
                row_y,
                (list_w - 2).max(0),
                FLAT_ROW_HEIGHT - 2,
                BLACK,
                gui_scale,
            );
        }

        // Authentic 18x18 `stats_icons.png` slot frame (`GuiCreateFlatWorld.func_148224_c`, zero fake solid swatch)
        push_scaled_textured_rect(
            &mut row_slot_frames,
            list_x + 4,
            row_y + 2,
            18,
            18,
            UV_STATS_SLOT_BG,
            WHITE,
            gui_scale,
        );
        row_font.push_text(
            ((list_x + 28) as f32) * gui_scale,
            ((row_y + 7) as f32) * gui_scale,
            gui_scale,
            &layer.display_name,
            WHITE,
            true,
        );
        let h_str = layer.height_label();
        let hw = measure_text(1.0, &h_str);
        row_font.push_text(
            ((list_x + list_w - 6) as f32 - hw) * gui_scale,
            ((row_y + 7) as f32) * gui_scale,
            gui_scale,
            &h_str,
            WHITE,
            true,
        );
    }
    out.push(ScreenTexture::Solid, row_solid);
    out.push(ScreenTexture::StatsIcons, row_slot_frames);
    out.push(ScreenTexture::FontAscii, row_font);

    push_slot_overlays_and_scrollbar(
        &mut out,
        gui_width,
        gui_height,
        top,
        bottom,
        content_h,
        scroll,
        max_scroll,
        gui_width / 2 + 144,
        gui_scale,
    );

    let mut widgets = UiDrawList::new();
    let can_remove = state.can_remove_layer();
    let (rx, ry, rw, rh) = flat_remove_layer_rect(res);
    let rem_hov =
        can_remove && mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, rx, ry, rw, rh));
    push_vanilla_button_bg(
        &mut widgets,
        rx,
        ry,
        rw,
        rh,
        button_uv(can_remove, rem_hov),
        gui_scale,
    );

    let (px, py, pw, ph) = flat_presets_button_rect(res);
    let pre_hov = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, px, py, pw, ph));
    push_vanilla_button_bg(
        &mut widgets,
        px,
        py,
        pw,
        ph,
        button_uv(true, pre_hov),
        gui_scale,
    );

    let (dx, dy, dw, dh) = flat_done_button_rect(res);
    let done_hov = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, dx, dy, dw, dh));
    push_vanilla_button_bg(
        &mut widgets,
        dx,
        dy,
        dw,
        dh,
        button_uv(true, done_hov),
        gui_scale,
    );

    let (cx, cy, cw, ch) = flat_cancel_button_rect(res);
    let cancel_hov = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, cx, cy, cw, ch));
    push_vanilla_button_bg(
        &mut widgets,
        cx,
        cy,
        cw,
        ch,
        button_uv(true, cancel_hov),
        gui_scale,
    );
    out.push(ScreenTexture::GuiWidgets, widgets);

    let flat_title = tr("createWorld.customize.flat.title", "Superflat Customization");
    let mat_hdr = tr("createWorld.customize.flat.tile", "Layer Material");
    let height_hdr = tr("createWorld.customize.flat.height", "Height");
    let rem_label = tr("createWorld.customize.flat.removeLayer", "Remove Layer");
    let presets_label = tr("createWorld.customize.presets", "Presets");
    let done_label = tr("gui.done", "Done");
    let cancel_label = tr("gui.cancel", "Cancel");

    push_centered_title_screen(&mut out, gui_width, 8, &flat_title, gui_scale);
    push_screen_text(&mut out, (list_x as f32) * gui_scale, 32.0 * gui_scale, gui_scale, &mat_hdr, WHITE, true);
    let height_hdr_w = measure_unicode_text(1.0, &height_hdr);
    push_screen_text(
        &mut out,
        ((list_x + list_w) as f32 - height_hdr_w) * gui_scale,
        32.0 * gui_scale,
        gui_scale,
        &height_hdr,
        WHITE,
        true,
    );
    push_centered_button_label(
        &mut out,
        rx,
        ry,
        rw,
        rh,
        &rem_label,
        button_text_color(can_remove, rem_hov),
        gui_scale,
    );
    push_centered_button_label(
        &mut out,
        px,
        py,
        pw,
        ph,
        &presets_label,
        button_text_color(true, pre_hov),
        gui_scale,
    );
    push_centered_button_label(
        &mut out,
        dx,
        dy,
        dw,
        dh,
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
