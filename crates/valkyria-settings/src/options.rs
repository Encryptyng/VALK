//! Vanilla Minecraft 1.8.9 `options.txt` model, parser, and serializer.
//!
//! Reference: decompiled `net.minecraft.client.settings.GameSettings` (1.8.9)
//! and `net.minecraft.client.renderer.EntityRenderer` (1.8.9).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::SettingsError;
use crate::keycodes;

/// Cloud rendering mode (`renderClouds` in 1.8.9 `options.txt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CloudMode {
    /// `renderClouds:false` (vanilla `clouds = 0`).
    Off,
    /// `renderClouds:fast` (vanilla `clouds = 1`).
    Fast,
    /// `renderClouds:true` (vanilla `clouds = 2`, default).
    #[default]
    Fancy,
}

impl CloudMode {
    /// Returns the vanilla 1.8.9 `options.txt` string representation.
    pub const fn as_options_str(self) -> &'static str {
        match self {
            Self::Off => "false",
            Self::Fast => "fast",
            Self::Fancy => "true",
        }
    }

    /// Parses the vanilla 1.8.9 `renderClouds` value (`"true"`, `"fast"`, `"false"`).
    pub fn from_options_str(s: &str) -> Option<Self> {
        match s {
            "true" => Some(Self::Fancy),
            "fast" => Some(Self::Fast),
            "false" => Some(Self::Off),
            _ => None,
        }
    }
}

pub use valkyria_core::SoundCategory;

/// Vanilla 1.8.9 player skin model parts (`net.minecraft.entity.player.EnumPlayerModelParts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ModelPart {
    Cape,
    Jacket,
    LeftSleeve,
    RightSleeve,
    LeftPantsLeg,
    RightPantsLeg,
    Hat,
}

impl ModelPart {
    /// All 7 vanilla 1.8.9 model parts in canonical `EnumPlayerModelParts.values()` order.
    pub const ALL: [Self; 7] = [
        Self::Cape,
        Self::Jacket,
        Self::LeftSleeve,
        Self::RightSleeve,
        Self::LeftPantsLeg,
        Self::RightPantsLeg,
        Self::Hat,
    ];

    /// Returns the `options.txt` suffix used after `modelPart_`.
    pub const fn as_name(self) -> &'static str {
        match self {
            Self::Cape => "cape",
            Self::Jacket => "jacket",
            Self::LeftSleeve => "left_sleeve",
            Self::RightSleeve => "right_sleeve",
            Self::LeftPantsLeg => "left_pants_leg",
            Self::RightPantsLeg => "right_pants_leg",
            Self::Hat => "hat",
        }
    }

    /// Returns the C15 Client Settings bitmask for this model part (`1 << partId`).
    pub const fn bitmask(self) -> u8 {
        match self {
            Self::Cape => 1 << 0,
            Self::Jacket => 1 << 1,
            Self::LeftSleeve => 1 << 2,
            Self::RightSleeve => 1 << 3,
            Self::LeftPantsLeg => 1 << 4,
            Self::RightPantsLeg => 1 << 5,
            Self::Hat => 1 << 6,
        }
    }

    /// Parses a `modelPart_*` suffix into a [`ModelPart`].
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "cape" => Some(Self::Cape),
            "jacket" => Some(Self::Jacket),
            "left_sleeve" => Some(Self::LeftSleeve),
            "right_sleeve" => Some(Self::RightSleeve),
            "left_pants_leg" => Some(Self::LeftPantsLeg),
            "right_pants_leg" => Some(Self::RightPantsLeg),
            "hat" => Some(Self::Hat),
            _ => None,
        }
    }
}

/// Vanilla 1.8.9 keybinding names and their default LWJGL 2 keycodes in exact
/// `GameSettings.keyBindings` serialization order.
pub const VANILLA_DEFAULT_KEYBINDS: &[(&str, i32)] = &[
    ("key.attack", keycodes::MOUSE_LEFT),
    ("key.use", keycodes::MOUSE_RIGHT),
    ("key.forward", keycodes::KEY_W),
    ("key.left", keycodes::KEY_A),
    ("key.back", keycodes::KEY_S),
    ("key.right", keycodes::KEY_D),
    ("key.jump", keycodes::KEY_SPACE),
    ("key.sneak", keycodes::KEY_LSHIFT),
    ("key.sprint", keycodes::KEY_LCONTROL),
    ("key.drop", keycodes::KEY_Q),
    ("key.inventory", keycodes::KEY_E),
    ("key.chat", keycodes::KEY_T),
    ("key.playerlist", keycodes::KEY_TAB),
    ("key.pickItem", keycodes::MOUSE_MIDDLE),
    ("key.command", keycodes::KEY_SLASH),
    ("key.screenshot", keycodes::KEY_F2),
    ("key.togglePerspective", keycodes::KEY_F5),
    ("key.smoothCamera", keycodes::KEY_NONE),
    ("key.streamStartStop", keycodes::KEY_F6),
    ("key.streamPauseUnpause", keycodes::KEY_F7),
    ("key.streamCommercial", keycodes::KEY_NONE),
    ("key.streamToggleMic", keycodes::KEY_NONE),
    ("key.fullscreen", keycodes::KEY_F11),
    ("key.spectatorOutlines", keycodes::KEY_NONE),
    ("key.hotbar.1", keycodes::KEY_1),
    ("key.hotbar.2", keycodes::KEY_2),
    ("key.hotbar.3", keycodes::KEY_3),
    ("key.hotbar.4", keycodes::KEY_4),
    ("key.hotbar.5", keycodes::KEY_5),
    ("key.hotbar.6", keycodes::KEY_6),
    ("key.hotbar.7", keycodes::KEY_7),
    ("key.hotbar.8", keycodes::KEY_8),
    ("key.hotbar.9", keycodes::KEY_9),
];

/// Complete Minecraft 1.8.9 `options.txt` representation with exact vanilla
/// defaults and lossless preservation of unknown keys on roundtrip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VanillaOptions {
    pub invert_y_mouse: bool,
    pub mouse_sensitivity: f32,
    /// Raw `options.txt` FOV encoding: `fov = (fov_degrees - 70.0) / 40.0`.
    /// `0.0` = 70°, `0.5` = 90°, `1.0` = 110°.
    pub fov: f32,
    pub gamma: f32,
    pub saturation: f32,
    pub render_distance: u8,
    pub gui_scale: u8,
    pub particles: u8,
    pub bob_view: bool,
    pub anaglyph_3d: bool,
    pub max_fps: u32,
    pub fbo_enable: bool,
    pub difficulty: u8,
    pub fancy_graphics: bool,
    pub ao: u8,
    pub render_clouds: CloudMode,
    pub resource_packs: Vec<String>,
    pub incompatible_resource_packs: Vec<String>,
    pub last_server: String,
    pub lang: String,
    pub chat_visibility: u8,
    pub chat_colors: bool,
    pub chat_links: bool,
    pub chat_links_prompt: bool,
    pub chat_opacity: f32,
    pub snooper_enabled: bool,
    pub fullscreen: bool,
    pub enable_vsync: bool,
    pub use_vbo: bool,
    pub hide_server_address: bool,
    pub advanced_item_tooltips: bool,
    pub pause_on_lost_focus: bool,
    pub touchscreen: bool,
    pub override_width: u32,
    pub override_height: u32,
    pub held_item_tooltips: bool,
    pub chat_height_focused: f32,
    pub chat_height_unfocused: f32,
    pub chat_scale: f32,
    pub chat_width: f32,
    pub show_inventory_achievement_hint: bool,
    pub mipmap_levels: u8,
    pub stream_bytes_per_pixel: f32,
    pub stream_mic_volume: f32,
    pub stream_system_volume: f32,
    pub stream_kbps: f32,
    pub stream_fps: f32,
    pub stream_compression: u8,
    pub stream_send_metadata: bool,
    pub stream_preferred_server: String,
    pub stream_chat_enabled: u8,
    pub stream_chat_user_filter: u8,
    pub stream_mic_toggle_behavior: u8,
    pub force_unicode_font: bool,
    pub allow_block_alternatives: bool,
    pub reduced_debug_info: bool,
    pub use_native_transport: bool,
    pub entity_shadows: bool,
    pub realms_notifications: bool,
    /// Active OptiFine / Iris shaderpack filename/folder (`None` = `Shaders: OFF`, default).
    /// Persisted in `options.txt` as `shaderPack:<name>` only when active so vanilla defaults stay 1:1.
    #[serde(default)]
    pub shader_pack: Option<String>,
    /// Optional World-Only FXAA 3.11 Console anti-aliasing when Shaders are OFF (default `false` for max FPS).
    /// Persisted in `options.txt` as `antiAliasing:true` only when enabled so vanilla defaults stay 1:1.
    #[serde(default)]
    pub anti_aliasing: bool,
    /// Keybindings keyed by description without the `key_` prefix (e.g.
    /// `"key.forward"` -> `17`). Contains all 33 vanilla 1.8.9 bindings plus
    /// any extra integer-valued `key_*` entries loaded from `options.txt`.
    pub key_bindings: BTreeMap<String, i32>,
    /// Sound volumes (`0.0..=1.0`) per vanilla [`SoundCategory`].
    pub sound_categories: BTreeMap<SoundCategory, f32>,
    /// Enabled state per vanilla [`ModelPart`].
    pub model_parts: BTreeMap<ModelPart, bool>,
    /// Unknown `key:value` lines preserved verbatim (in order of first
    /// appearance) across parse -> serialize roundtrips.
    pub unknown_entries: Vec<(String, String)>,
}

impl Default for VanillaOptions {
    fn default() -> Self {
        let mut key_bindings = BTreeMap::new();
        for &(desc, code) in VANILLA_DEFAULT_KEYBINDS {
            key_bindings.insert(desc.to_string(), code);
        }

        let mut sound_categories = BTreeMap::new();
        for cat in SoundCategory::ALL {
            sound_categories.insert(cat, 1.0);
        }

        let mut model_parts = BTreeMap::new();
        for part in ModelPart::ALL {
            model_parts.insert(part, true);
        }

        Self {
            invert_y_mouse: false,
            mouse_sensitivity: 0.5,
            fov: 0.0,
            gamma: 0.0,
            saturation: 0.0,
            render_distance: 12,
            gui_scale: 0,
            particles: 0,
            bob_view: true,
            anaglyph_3d: false,
            max_fps: 120,
            fbo_enable: true,
            difficulty: 2,
            fancy_graphics: true,
            ao: 2,
            render_clouds: CloudMode::Fancy,
            resource_packs: Vec::new(),
            incompatible_resource_packs: Vec::new(),
            last_server: String::new(),
            lang: "en_US".to_string(),
            chat_visibility: 0,
            chat_colors: true,
            chat_links: true,
            chat_links_prompt: true,
            chat_opacity: 1.0,
            snooper_enabled: true,
            fullscreen: false,
            enable_vsync: true,
            use_vbo: false,
            hide_server_address: false,
            advanced_item_tooltips: false,
            pause_on_lost_focus: true,
            touchscreen: false,
            override_width: 0,
            override_height: 0,
            held_item_tooltips: true,
            chat_height_focused: 1.0,
            chat_height_unfocused: 0.44366196,
            chat_scale: 1.0,
            chat_width: 1.0,
            show_inventory_achievement_hint: true,
            mipmap_levels: 4,
            stream_bytes_per_pixel: 0.5,
            stream_mic_volume: 1.0,
            stream_system_volume: 1.0,
            stream_kbps: 0.5412844,
            stream_fps: 0.31690142,
            stream_compression: 1,
            stream_send_metadata: true,
            stream_preferred_server: String::new(),
            stream_chat_enabled: 0,
            stream_chat_user_filter: 0,
            stream_mic_toggle_behavior: 0,
            force_unicode_font: false,
            allow_block_alternatives: true,
            reduced_debug_info: false,
            use_native_transport: true,
            entity_shadows: true,
            realms_notifications: true,
            shader_pack: None,
            anti_aliasing: false,
            key_bindings,
            sound_categories,
            model_parts,
            unknown_entries: Vec::new(),
        }
    }
}

/// Computes camera rotation deltas `(delta_yaw_deg, delta_pitch_deg)` in degrees
/// from raw mouse pixel/count deltas `(raw_dx, raw_dy)` and vanilla 1.8.9
/// `mouseSensitivity` (`0.0..=1.0`, default `0.5` = 100%).
///
/// Exact 1-to-1 port of `EntityRenderer.updateCameraAndRender` + `Entity.setAngles`
/// in Minecraft 1.8.9:
///
/// ```text
/// f  = sensitivity * 0.6 + 0.2
/// f1 = f * f * f * 8.0
/// delta_x_deg = raw_dx * f1 * 0.15
/// delta_y_deg = raw_dy * f1 * 0.15
/// ```
#[inline]
fn vanilla_mouse_delta_deg(raw_dx: f32, raw_dy: f32, sensitivity: f32) -> (f32, f32) {
    let f = sensitivity * 0.6_f32 + 0.2_f32;
    let f1 = f * f * f * 8.0_f32;
    (raw_dx * f1 * 0.15_f32, raw_dy * f1 * 0.15_f32)
}

/// Exact Windows-1252 (`Cp1252`) mapping for `0x80..=0x9F`, matching Java 8's default Windows
/// `FileReader`/`FileWriter` charset used by vanilla Minecraft 1.8.9 `GameSettings.java:633,933`.
const CP1252_C1_TABLE: [char; 32] = [
    '\u{20AC}', // 0x80 €
    '\u{0081}', // 0x81 (unused)
    '\u{201A}', // 0x82 ‚
    '\u{0192}', // 0x83 ƒ
    '\u{201E}', // 0x84 „
    '\u{2026}', // 0x85 …
    '\u{2020}', // 0x86 †
    '\u{2021}', // 0x87 ‡
    '\u{02C6}', // 0x88 ˆ
    '\u{2030}', // 0x89 ‰
    '\u{0160}', // 0x8A Š
    '\u{2039}', // 0x8B ‹
    '\u{0152}', // 0x8C Œ
    '\u{008D}', // 0x8D (unused)
    '\u{017D}', // 0x8E Ž
    '\u{008F}', // 0x8F (unused)
    '\u{0090}', // 0x90 (unused)
    '\u{2018}', // 0x91 ‘
    '\u{2019}', // 0x92 ’
    '\u{201C}', // 0x93 “
    '\u{201D}', // 0x94 ”
    '\u{2022}', // 0x95 •
    '\u{2013}', // 0x96 –
    '\u{2014}', // 0x97 —
    '\u{02DC}', // 0x98 ˜
    '\u{2122}', // 0x99 ™
    '\u{0161}', // 0x9A š
    '\u{203A}', // 0x9B ›
    '\u{0153}', // 0x9C œ
    '\u{009D}', // 0x9D (unused)
    '\u{017E}', // 0x9E ž
    '\u{0178}', // 0x9F Ÿ
];

/// Decode raw `options.txt` bytes: tries strict UTF-8 first, falling back cleanly to Windows-1252
/// (`Cp1252`) so vanilla 1.8.9 `options.txt` files containing raw `0xA7` (`§`) never fail with
/// `InvalidData`.
pub fn decode_options_bytes(bytes: &[u8]) -> String {
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.strip_prefix('\u{FEFF}').unwrap_or(utf8).to_owned();
    }
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        let ch = match b {
            0x00..=0x7F => b as char,
            0x80..=0x9F => CP1252_C1_TABLE[(b - 0x80) as usize],
            0xA0..=0xFF => char::from(b),
        };
        out.push(ch);
    }
    out
}

/// Normalize double- or multi-encoded UTF-8/Cp1252 `§` mojibake (`"Â§"` / `"Ã‚Â§"` -> `"§"`)
/// commonly introduced when vanilla 1.8.9 (`FileReader` / `Cp1252`) opens a UTF-8 `options.txt`
/// listing colored resource pack filenames (e.g. `"!         Â§bÂ§lBombies Â§8[Â§f180kÂ§8].zip"`).
pub fn normalize_resource_pack_name(name: &str) -> String {
    let mut cur = name.to_owned();
    loop {
        let next = cur.replace("Ã‚Â§", "§").replace("Â§", "§");
        if next == cur {
            return cur;
        }
        cur = next;
    }
}

/// Resolve a resource pack entry name from `options.txt` inside `pack_dir` (`resourcepacks/`).
///
/// Resolution order:
/// 1. Exact filename match (`pack_dir.join(stored_name)`).
/// 2. Mojibake-normalized `§` filename match (`pack_dir.join(normalize_resource_pack_name(stored_name))`).
/// 3. Directory scan fallback comparing `normalize_resource_pack_name` of each entry in `pack_dir`
///    (exact normalized match first, then ASCII case-insensitive normalized match).
///
/// Rejects empty names and path traversal segments (`/`, `\`, `.`, `..`).
pub fn resolve_resource_pack_path(pack_dir: &Path, stored_name: &str) -> Option<PathBuf> {
    if stored_name.is_empty()
        || stored_name == "."
        || stored_name == ".."
        || stored_name.contains('/')
        || stored_name.contains('\\')
    {
        return None;
    }

    let normalized = normalize_resource_pack_name(stored_name);

    if let Ok(read_dir) = fs::read_dir(pack_dir) {
        let mut entries: Vec<(String, PathBuf)> = read_dir
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                Some((name, e.path()))
            })
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));

        // 1. Exact on-disk filename match.
        if let Some((_, path)) = entries.iter().find(|(name, _)| name == stored_name) {
            return Some(path.clone());
        }

        // 2. Exact normalized `§` filename match.
        if normalized != stored_name
            && let Some((_, path)) = entries.iter().find(|(name, _)| name == &normalized)
        {
            return Some(path.clone());
        }

        // 3. Normalized directory scan fallback (also handles reverse mojibake on disk).
        if let Some((_, path)) = entries
            .iter()
            .find(|(name, _)| normalize_resource_pack_name(name) == normalized)
        {
            return Some(path.clone());
        }

        // 4. Case-insensitive normalized directory scan fallback (canonical on-disk casing).
        let norm_lower = normalized.to_lowercase();
        if let Some((_, path)) = entries
            .iter()
            .find(|(name, _)| normalize_resource_pack_name(name).to_lowercase() == norm_lower)
        {
            return Some(path.clone());
        }
    }

    // Fallback when directory listing is unavailable (e.g. traverse-only permissions).
    let exact = pack_dir.join(stored_name);
    if exact.exists() {
        return Some(exact);
    }
    if normalized != stored_name {
        let norm_path = pack_dir.join(&normalized);
        if norm_path.exists() {
            return Some(norm_path);
        }
    }

    None
}

impl VanillaOptions {
    /// Exact vanilla `GameSettings.shouldRenderClouds()` (`GameSettings.java:1072-1074`):
    /// clouds are disabled whenever `render_distance < 4` chunks regardless of `render_clouds`.
    #[inline]
    pub const fn effective_cloud_mode(&self) -> CloudMode {
        if self.render_distance >= 4 {
            self.render_clouds
        } else {
            CloudMode::Off
        }
    }

    /// Parses raw `options.txt` bytes, trying UTF-8 first and falling back cleanly to Windows-1252
    /// (`Cp1252`) decoding matching vanilla Minecraft 1.8.9 `GameSettings.loadOptions`.
    pub fn parse_bytes(bytes: &[u8]) -> Self {
        let text = decode_options_bytes(bytes);
        Self::parse(&text)
    }

    /// Parses a Minecraft 1.8.9 `options.txt` document, starting from vanilla
    /// defaults and overlaying every valid line. Unknown `key:value` lines are
    /// preserved in [`Self::unknown_entries`].
    pub fn parse(text: &str) -> Self {
        let mut opts = Self::default();
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);

        for raw_line in text.lines() {
            let line = raw_line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };

            match key {
                "invertYMouse" => opts.invert_y_mouse = parse_bool(value),
                "mouseSensitivity" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.mouse_sensitivity = v;
                    }
                }
                "fov" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.fov = v;
                    }
                }
                "gamma" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.gamma = v;
                    }
                }
                "saturation" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.saturation = v;
                    }
                }
                "renderDistance" => {
                    if let Ok(v) = value.parse::<u8>() {
                        opts.render_distance = v;
                    }
                }
                "guiScale" => {
                    if let Ok(v) = value.parse::<u8>() {
                        opts.gui_scale = v;
                    }
                }
                "particles" => {
                    if let Ok(v) = value.parse::<u8>() {
                        opts.particles = v;
                    }
                }
                "bobView" => opts.bob_view = parse_bool(value),
                "anaglyph3d" => opts.anaglyph_3d = parse_bool(value),
                "maxFps" => {
                    if let Ok(v) = value.parse::<u32>() {
                        opts.max_fps = v;
                    }
                }
                "fboEnable" => opts.fbo_enable = parse_bool(value),
                "difficulty" => {
                    if let Ok(v) = value.parse::<u8>() {
                        opts.difficulty = v;
                    }
                }
                "fancyGraphics" => opts.fancy_graphics = parse_bool(value),
                "ao" => {
                    if value == "true" {
                        opts.ao = 2;
                    } else if value == "false" {
                        opts.ao = 0;
                    } else if let Ok(v) = value.parse::<u8>() {
                        opts.ao = v;
                    }
                }
                "renderClouds" => {
                    if let Some(mode) = CloudMode::from_options_str(value) {
                        opts.render_clouds = mode;
                    }
                }
                "resourcePacks" => {
                    if let Some(list) = parse_json_string_list(value) {
                        opts.resource_packs = list
                            .into_iter()
                            .map(|name| normalize_resource_pack_name(&name))
                            .collect();
                    }
                }
                "incompatibleResourcePacks" => {
                    if let Some(list) = parse_json_string_list(value) {
                        opts.incompatible_resource_packs = list
                            .into_iter()
                            .map(|name| normalize_resource_pack_name(&name))
                            .collect();
                    }
                }
                "lastServer" => opts.last_server = value.to_string(),
                "lang" => {
                    if !value.is_empty() {
                        opts.lang = value.to_string();
                    }
                }
                "chatVisibility" => {
                    if let Ok(v) = value.parse::<u8>() {
                        opts.chat_visibility = v;
                    }
                }
                "chatColors" => opts.chat_colors = parse_bool(value),
                "chatLinks" => opts.chat_links = parse_bool(value),
                "chatLinksPrompt" => opts.chat_links_prompt = parse_bool(value),
                "chatOpacity" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.chat_opacity = v;
                    }
                }
                "snooperEnabled" => opts.snooper_enabled = parse_bool(value),
                "fullscreen" => opts.fullscreen = parse_bool(value),
                "enableVsync" => opts.enable_vsync = parse_bool(value),
                "useVbo" => opts.use_vbo = parse_bool(value),
                "hideServerAddress" => opts.hide_server_address = parse_bool(value),
                "advancedItemTooltips" => opts.advanced_item_tooltips = parse_bool(value),
                "pauseOnLostFocus" => opts.pause_on_lost_focus = parse_bool(value),
                "touchscreen" => opts.touchscreen = parse_bool(value),
                "overrideWidth" => {
                    if let Ok(v) = value.parse::<u32>() {
                        opts.override_width = v;
                    }
                }
                "overrideHeight" => {
                    if let Ok(v) = value.parse::<u32>() {
                        opts.override_height = v;
                    }
                }
                "heldItemTooltips" => opts.held_item_tooltips = parse_bool(value),
                "chatHeightFocused" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.chat_height_focused = v;
                    }
                }
                "chatHeightUnfocused" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.chat_height_unfocused = v;
                    }
                }
                "chatScale" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.chat_scale = v;
                    }
                }
                "chatWidth" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.chat_width = v;
                    }
                }
                "showInventoryAchievementHint" => {
                    opts.show_inventory_achievement_hint = parse_bool(value);
                }
                "mipmapLevels" => {
                    if let Ok(v) = value.parse::<u8>() {
                        opts.mipmap_levels = v;
                    }
                }
                "streamBytesPerPixel" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.stream_bytes_per_pixel = v;
                    }
                }
                "streamMicVolume" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.stream_mic_volume = v;
                    }
                }
                "streamSystemVolume" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.stream_system_volume = v;
                    }
                }
                "streamKbps" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.stream_kbps = v;
                    }
                }
                "streamFps" => {
                    if let Some(v) = parse_vanilla_float(value) {
                        opts.stream_fps = v;
                    }
                }
                "streamCompression" => {
                    if let Ok(v) = value.parse::<u8>() {
                        opts.stream_compression = v;
                    }
                }
                "streamSendMetadata" => opts.stream_send_metadata = parse_bool(value),
                "streamPreferredServer" => opts.stream_preferred_server = value.to_string(),
                "streamChatEnabled" => {
                    if let Ok(v) = value.parse::<u8>() {
                        opts.stream_chat_enabled = v;
                    }
                }
                "streamChatUserFilter" => {
                    if let Ok(v) = value.parse::<u8>() {
                        opts.stream_chat_user_filter = v;
                    }
                }
                "streamMicToggleBehavior" => {
                    if let Ok(v) = value.parse::<u8>() {
                        opts.stream_mic_toggle_behavior = v;
                    }
                }
                "forceUnicodeFont" => opts.force_unicode_font = parse_bool(value),
                "allowBlockAlternatives" => opts.allow_block_alternatives = parse_bool(value),
                "reducedDebugInfo" => opts.reduced_debug_info = parse_bool(value),
                "useNativeTransport" => opts.use_native_transport = parse_bool(value),
                "entityShadows" => opts.entity_shadows = parse_bool(value),
                "realmsNotifications" => opts.realms_notifications = parse_bool(value),
                "shaderPack" => {
                    let trimmed = value.trim();
                    if trimmed.is_empty()
                        || trimmed.eq_ignore_ascii_case("OFF")
                        || trimmed.eq_ignore_ascii_case("(none)")
                    {
                        opts.shader_pack = None;
                    } else {
                        opts.shader_pack = Some(trimmed.to_string());
                    }
                }
                "antiAliasing" => opts.anti_aliasing = parse_bool(value),
                _ => {
                    if let Some(desc) = key.strip_prefix("key_") {
                        if let Ok(code) = value.parse::<i32>() {
                            opts.key_bindings.insert(desc.to_string(), code);
                        } else if !is_vanilla_keybind(desc) {
                            opts.insert_unknown(key, value);
                        }
                    } else if let Some(cat_name) = key.strip_prefix("soundCategory_") {
                        if let Some(cat) = SoundCategory::from_name(cat_name) {
                            if let Some(level) = parse_vanilla_float(value) {
                                opts.sound_categories.insert(cat, level);
                            }
                        } else {
                            opts.insert_unknown(key, value);
                        }
                    } else if let Some(part_name) = key.strip_prefix("modelPart_") {
                        if let Some(part) = ModelPart::from_name(part_name) {
                            opts.model_parts.insert(part, parse_bool(value));
                        } else {
                            opts.insert_unknown(key, value);
                        }
                    } else {
                        opts.insert_unknown(key, value);
                    }
                }
            }
        }

        opts
    }

    /// Serializes this configuration into vanilla Minecraft 1.8.9 `options.txt`
    /// format, appending any preserved [`Self::unknown_entries`] at the end.
    pub fn to_options_txt(&self) -> String {
        let mut out = String::with_capacity(2048);

        let _ = writeln!(out, "invertYMouse:{}", self.invert_y_mouse);
        let _ = writeln!(
            out,
            "mouseSensitivity:{}",
            format_java_float(self.mouse_sensitivity)
        );
        let _ = writeln!(out, "fov:{}", format_java_float(self.fov));
        let _ = writeln!(out, "gamma:{}", format_java_float(self.gamma));
        let _ = writeln!(out, "saturation:{}", format_java_float(self.saturation));
        let _ = writeln!(out, "renderDistance:{}", self.render_distance);
        let _ = writeln!(out, "guiScale:{}", self.gui_scale);
        let _ = writeln!(out, "particles:{}", self.particles);
        let _ = writeln!(out, "bobView:{}", self.bob_view);
        let _ = writeln!(out, "anaglyph3d:{}", self.anaglyph_3d);
        let _ = writeln!(out, "maxFps:{}", self.max_fps);
        let _ = writeln!(out, "fboEnable:{}", self.fbo_enable);
        let _ = writeln!(out, "difficulty:{}", self.difficulty);
        let _ = writeln!(out, "fancyGraphics:{}", self.fancy_graphics);
        let _ = writeln!(out, "ao:{}", self.ao);
        let _ = writeln!(out, "renderClouds:{}", self.render_clouds.as_options_str());
        let _ = writeln!(
            out,
            "resourcePacks:{}",
            format_json_string_list(&self.resource_packs)
        );
        let _ = writeln!(
            out,
            "incompatibleResourcePacks:{}",
            format_json_string_list(&self.incompatible_resource_packs)
        );
        let _ = writeln!(out, "lastServer:{}", self.last_server);
        let _ = writeln!(out, "lang:{}", self.lang);
        let _ = writeln!(out, "chatVisibility:{}", self.chat_visibility);
        let _ = writeln!(out, "chatColors:{}", self.chat_colors);
        let _ = writeln!(out, "chatLinks:{}", self.chat_links);
        let _ = writeln!(out, "chatLinksPrompt:{}", self.chat_links_prompt);
        let _ = writeln!(out, "chatOpacity:{}", format_java_float(self.chat_opacity));
        let _ = writeln!(out, "snooperEnabled:{}", self.snooper_enabled);
        let _ = writeln!(out, "fullscreen:{}", self.fullscreen);
        let _ = writeln!(out, "enableVsync:{}", self.enable_vsync);
        let _ = writeln!(out, "useVbo:{}", self.use_vbo);
        let _ = writeln!(out, "hideServerAddress:{}", self.hide_server_address);
        let _ = writeln!(out, "advancedItemTooltips:{}", self.advanced_item_tooltips);
        let _ = writeln!(out, "pauseOnLostFocus:{}", self.pause_on_lost_focus);
        let _ = writeln!(out, "touchscreen:{}", self.touchscreen);
        let _ = writeln!(out, "overrideWidth:{}", self.override_width);
        let _ = writeln!(out, "overrideHeight:{}", self.override_height);
        let _ = writeln!(out, "heldItemTooltips:{}", self.held_item_tooltips);
        let _ = writeln!(
            out,
            "chatHeightFocused:{}",
            format_java_float(self.chat_height_focused)
        );
        let _ = writeln!(
            out,
            "chatHeightUnfocused:{}",
            format_java_float(self.chat_height_unfocused)
        );
        let _ = writeln!(out, "chatScale:{}", format_java_float(self.chat_scale));
        let _ = writeln!(out, "chatWidth:{}", format_java_float(self.chat_width));
        let _ = writeln!(
            out,
            "showInventoryAchievementHint:{}",
            self.show_inventory_achievement_hint
        );
        let _ = writeln!(out, "mipmapLevels:{}", self.mipmap_levels);
        let _ = writeln!(
            out,
            "streamBytesPerPixel:{}",
            format_java_float(self.stream_bytes_per_pixel)
        );
        let _ = writeln!(
            out,
            "streamMicVolume:{}",
            format_java_float(self.stream_mic_volume)
        );
        let _ = writeln!(
            out,
            "streamSystemVolume:{}",
            format_java_float(self.stream_system_volume)
        );
        let _ = writeln!(out, "streamKbps:{}", format_java_float(self.stream_kbps));
        let _ = writeln!(out, "streamFps:{}", format_java_float(self.stream_fps));
        let _ = writeln!(out, "streamCompression:{}", self.stream_compression);
        let _ = writeln!(out, "streamSendMetadata:{}", self.stream_send_metadata);
        let _ = writeln!(out, "streamPreferredServer:{}", self.stream_preferred_server);
        let _ = writeln!(out, "streamChatEnabled:{}", self.stream_chat_enabled);
        let _ = writeln!(
            out,
            "streamChatUserFilter:{}",
            self.stream_chat_user_filter
        );
        let _ = writeln!(
            out,
            "streamMicToggleBehavior:{}",
            self.stream_mic_toggle_behavior
        );
        let _ = writeln!(out, "forceUnicodeFont:{}", self.force_unicode_font);
        let _ = writeln!(
            out,
            "allowBlockAlternatives:{}",
            self.allow_block_alternatives
        );
        let _ = writeln!(out, "reducedDebugInfo:{}", self.reduced_debug_info);
        let _ = writeln!(out, "useNativeTransport:{}", self.use_native_transport);
        let _ = writeln!(out, "entityShadows:{}", self.entity_shadows);
        let _ = writeln!(out, "realmsNotifications:{}", self.realms_notifications);

        // Emit the 33 vanilla keybindings in exact 1.8.9 order.
        for &(desc, default_code) in VANILLA_DEFAULT_KEYBINDS {
            let code = self.key_bindings.get(desc).copied().unwrap_or(default_code);
            let _ = writeln!(out, "key_{desc}:{code}");
        }
        // Emit any additional (mod/custom) integer keybindings in deterministic order.
        for (desc, &code) in &self.key_bindings {
            if !is_vanilla_keybind(desc) {
                let _ = writeln!(out, "key_{desc}:{code}");
            }
        }

        // Emit all 9 vanilla sound categories in canonical order.
        for cat in SoundCategory::ALL {
            let level = self.sound_level(cat);
            let _ = writeln!(
                out,
                "soundCategory_{}:{}",
                cat.as_name(),
                format_java_float(level)
            );
        }

        // Emit all 7 vanilla player model parts in canonical order.
        for part in ModelPart::ALL {
            let enabled = self.is_model_part_enabled(part);
            let _ = writeln!(out, "modelPart_{}:{enabled}", part.as_name());
        }

        // Emit optional OptiFine/Iris shaderPack only when enabled so vanilla defaults stay bit-exact.
        if let Some(ref pack) = self.shader_pack
            && !pack.trim().is_empty()
        {
            let _ = writeln!(out, "shaderPack:{}", pack.trim());
        }
        if self.anti_aliasing {
            let _ = writeln!(out, "antiAliasing:true");
        }

        // Preserve unknown entries verbatim.
        for (k, v) in &self.unknown_entries {
            let _ = writeln!(out, "{k}:{v}");
        }

        out
    }

    /// Reads and parses a vanilla 1.8.9 `options.txt` file from disk.
    ///
    /// Reads raw bytes via [`fs::read`], decoding strict UTF-8 first and falling back cleanly to
    /// Windows-1252 (`Cp1252`) so vanilla 1.8.9 files containing raw `0xA7` (`§`) never fail with
    /// `InvalidData`.
    pub fn load_file(path: impl AsRef<Path>) -> Result<Self, SettingsError> {
        let path = path.as_ref();
        let bytes = fs::read(path).map_err(|source| SettingsError::ReadFile {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(Self::parse_bytes(&bytes))
    }

    /// Alias of [`Self::load_file`] reading raw bytes with UTF-8 + Windows-1252 (`Cp1252`)
    /// fallback and automatic `Â§` -> `§` mojibake normalization.
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Self, SettingsError> {
        Self::load_file(path)
    }

    /// Serializes and writes this configuration to `path` in vanilla 1.8.9
    /// `options.txt` format.
    pub fn save_file(&self, path: impl AsRef<Path>) -> Result<(), SettingsError> {
        let path = path.as_ref();
        valkyria_core::storage::atomic_write(path, self.to_options_txt().as_bytes()).map_err(|source| SettingsError::WriteFile {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Returns the vertical field of view in degrees using the exact 1.8.9
    /// formula: `fov * 40.0 + 70.0`.
    ///
    /// - `fov = 0.0` -> `70.0°` (Normal)
    /// - `fov = 0.5` -> `90.0°`
    /// - `fov = 1.0` -> `110.0°` (Quake Pro)
    #[inline]
    pub fn fov_degrees(&self) -> f32 {
        self.fov * 40.0 + 70.0
    }

    /// Sets the field of view from degrees using the exact 1.8.9 `options.txt`
    /// encoding: `fov = (deg - 70.0) / 40.0`.
    #[inline]
    pub fn set_fov_degrees(&mut self, deg: f32) {
        self.fov = (deg - 70.0) / 40.0;
    }

    /// Returns camera rotation in degrees per raw mouse count using the exact
    /// 1.8.9 `EntityRenderer.java` + `Entity.setAngles` formula:
    ///
    /// ```text
    /// f = mouse_sensitivity * 0.6 + 0.2
    /// deg_per_count = f * f * f * 8.0 * 0.15
    /// ```
    #[inline]
    pub fn mouse_deg_per_count(&self) -> f32 {
        vanilla_mouse_delta_deg(1.0, 0.0, self.mouse_sensitivity).0
    }

    /// Returns camera rotation in radians per raw mouse count using the exact
    /// 1.8.9 `EntityRenderer.java` + `Entity.setAngles` formula.
    #[inline]
    pub fn mouse_rad_per_count(&self) -> f32 {
        self.mouse_deg_per_count().to_radians()
    }

    /// Computes camera rotation deltas `(delta_yaw_deg, delta_pitch_deg)` in
    /// degrees for raw mouse deltas `(raw_dx, raw_dy)` using this profile's
    /// `mouse_sensitivity` and `invert_y_mouse` setting (matching
    /// `EntityRenderer.updateCameraAndRender`).
    #[inline]
    pub fn mouse_delta_deg(&self, raw_dx: f32, raw_dy: f32) -> (f32, f32) {
        let (dx_deg, dy_deg) = vanilla_mouse_delta_deg(raw_dx, raw_dy, self.mouse_sensitivity);
        let y_sign = if self.invert_y_mouse {
            -1.0_f32
        } else {
            1.0_f32
        };
        (dx_deg, dy_deg * y_sign)
    }

    /// Returns the LWJGL 2 keycode for a keybinding description (e.g.
    /// `"key.forward"`).
    pub fn key_code(&self, description: &str) -> Option<i32> {
        self.key_bindings.get(description).copied()
    }

    /// Sets the LWJGL 2 keycode for a keybinding description (e.g.
    /// `"key.forward"`).
    pub fn set_key_code(&mut self, description: impl Into<String>, keycode: i32) {
        self.key_bindings.insert(description.into(), keycode);
    }

    /// Returns the configured volume for a [`SoundCategory`], defaulting to
    /// `1.0` (matching `GameSettings.getSoundLevel`).
    pub fn sound_level(&self, category: SoundCategory) -> f32 {
        self.sound_categories.get(&category).copied().unwrap_or(1.0)
    }

    /// Sets the volume for a [`SoundCategory`].
    pub fn set_sound_level(&mut self, category: SoundCategory, level: f32) {
        self.sound_categories.insert(category, level);
    }

    /// Returns whether a player skin [`ModelPart`] is enabled (defaults to
    /// `true`).
    pub fn is_model_part_enabled(&self, part: ModelPart) -> bool {
        self.model_parts.get(&part).copied().unwrap_or(true)
    }

    /// Enables or disables a player skin [`ModelPart`].
    pub fn set_model_part_enabled(&mut self, part: ModelPart, enabled: bool) {
        self.model_parts.insert(part, enabled);
    }

    /// Computes the vanilla C15 Client Settings skin-parts bitmask.
    pub fn model_parts_bitmask(&self) -> u8 {
        let mut mask = 0u8;
        for part in ModelPart::ALL {
            if self.is_model_part_enabled(part) {
                mask |= part.bitmask();
            }
        }
        mask
    }

    fn insert_unknown(&mut self, key: &str, value: &str) {
        if let Some(entry) = self.unknown_entries.iter_mut().find(|(k, _)| k == key) {
            entry.1 = value.to_string();
        } else {
            self.unknown_entries
                .push((key.to_string(), value.to_string()));
        }
    }
}

fn is_vanilla_keybind(desc: &str) -> bool {
    VANILLA_DEFAULT_KEYBINDS.iter().any(|&(k, _)| k == desc)
}

fn parse_bool(value: &str) -> bool {
    value == "true"
}

/// Exact replica of `GameSettings.parseFloat` (treats `"true"` as `1.0` and
/// `"false"` as `0.0`).
fn parse_vanilla_float(value: &str) -> Option<f32> {
    match value {
        "true" => Some(1.0),
        "false" => Some(0.0),
        _ => value.parse::<f32>().ok().filter(|v| v.is_finite()),
    }
}

/// Formats an `f32` like Java's `Float.toString` (always including `.0` for
/// whole numbers and never emitting `-0.0`).
fn format_java_float(value: f32) -> String {
    let v = if value == 0.0 { 0.0 } else { value };
    let mut s = v.to_string();
    if v.is_finite() && !s.contains('.') && !s.contains('e') && !s.contains('E') {
        s.push_str(".0");
    }
    s
}

/// Serializes a list of strings as a compact JSON array matching
/// `Gson.toJson(List<String>)`.
fn format_json_string_list(items: &[String]) -> String {
    let mut out = String::from("[");
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        for ch in item.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\x08' => out.push_str("\\b"),
                '\x0c' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => {
                    let _ = write!(out, "\\u{:04x}", c as u32);
                }
                c => out.push(c),
            }
        }
        out.push('"');
    }
    out.push(']');
    out
}

/// Parses a JSON array of strings (as written by Gson for `resourcePacks` and
/// `incompatibleResourcePacks`).
fn parse_json_string_list(input: &str) -> Option<Vec<String>> {
    let mut chars = input.trim().chars().peekable();
    if chars.next()? != '[' {
        return None;
    }

    let mut result = Vec::new();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        match chars.peek()? {
            ']' => {
                chars.next();
                break;
            }
            '"' => {
                chars.next();
                let mut s = String::new();
                loop {
                    let ch = chars.next()?;
                    match ch {
                        '"' => break,
                        '\\' => {
                            let esc = chars.next()?;
                            match esc {
                                '"' => s.push('"'),
                                '\\' => s.push('\\'),
                                '/' => s.push('/'),
                                'b' => s.push('\x08'),
                                'f' => s.push('\x0c'),
                                'n' => s.push('\n'),
                                'r' => s.push('\r'),
                                't' => s.push('\t'),
                                'u' => {
                                    let mut hex = String::with_capacity(4);
                                    for _ in 0..4 {
                                        hex.push(chars.next()?);
                                    }
                                    let code = u32::from_str_radix(&hex, 16).ok()?;
                                    let decoded = char::from_u32(code)?;
                                    s.push(decoded);
                                }
                                _ => return None,
                            }
                        }
                        other => s.push(other),
                    }
                }
                result.push(s);

                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
                match chars.peek()? {
                    ',' => {
                        chars.next();
                    }
                    ']' => {
                        chars.next();
                        break;
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }

    while chars.peek().is_some_and(|c| c.is_whitespace()) {
        chars.next();
    }
    if chars.peek().is_some() {
        return None;
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_values_match_vanilla_1_8_9() {
        let opts = VanillaOptions::default();
        assert!(!opts.invert_y_mouse);
        assert_eq!(opts.mouse_sensitivity, 0.5);
        assert_eq!(opts.fov, 0.0);
        assert_eq!(opts.fov_degrees(), 70.0);
        assert_eq!(opts.gamma, 0.0);
        assert_eq!(opts.render_distance, 12);
        assert_eq!(opts.gui_scale, 0);
        assert!(opts.bob_view);
        assert_eq!(opts.max_fps, 120);
        assert!(opts.fbo_enable);
        assert!(opts.fancy_graphics);
        assert_eq!(opts.ao, 2);
        assert_eq!(opts.render_clouds, CloudMode::Fancy);
        assert!(opts.enable_vsync);
        assert_eq!(opts.mipmap_levels, 4);
        assert!(!opts.force_unicode_font);
        assert_eq!(opts.lang, "en_US");
        assert_eq!(opts.difficulty, 2);
        assert_eq!(opts.model_parts_bitmask(), 0x7F);

        assert_eq!(opts.key_code("key.forward"), Some(17));
        assert_eq!(opts.key_code("key.left"), Some(30));
        assert_eq!(opts.key_code("key.back"), Some(31));
        assert_eq!(opts.key_code("key.right"), Some(32));
        assert_eq!(opts.key_code("key.jump"), Some(57));
        assert_eq!(opts.key_code("key.sneak"), Some(42));
        assert_eq!(opts.key_code("key.sprint"), Some(29));
        assert_eq!(opts.key_code("key.attack"), Some(-100));
        assert_eq!(opts.key_code("key.use"), Some(-99));
        assert_eq!(opts.key_code("key.pickItem"), Some(-98));
        assert_eq!(opts.key_code("key.hotbar.1"), Some(2));
        assert_eq!(opts.key_code("key.hotbar.9"), Some(10));

        for cat in SoundCategory::ALL {
            assert_eq!(opts.sound_level(cat), 1.0);
        }
    }

    #[test]
    fn exact_1_8_9_fov_encoding_and_decoding() {
        let mut opts = VanillaOptions::default();

        opts.set_fov_degrees(70.0);
        assert_eq!(opts.fov, 0.0);
        assert_eq!(opts.fov_degrees(), 70.0);

        opts.set_fov_degrees(90.0);
        assert_eq!(opts.fov, 0.5);
        assert_eq!(opts.fov_degrees(), 90.0);

        opts.set_fov_degrees(110.0);
        assert_eq!(opts.fov, 1.0);
        assert_eq!(opts.fov_degrees(), 110.0);

        opts.set_fov_degrees(30.0);
        assert_eq!(opts.fov, -1.0);
        assert_eq!(opts.fov_degrees(), 30.0);

        // Verify options.txt text contains exact encoded fov value.
        opts.set_fov_degrees(90.0);
        let txt = opts.to_options_txt();
        assert!(txt.lines().any(|l| l == "fov:0.5"));
        let reparsed = VanillaOptions::parse(&txt);
        assert_eq!(reparsed.fov, 0.5);
        assert_eq!(reparsed.fov_degrees(), 90.0);
    }

    #[test]
    fn exact_1_8_9_mouse_sensitivity_formula() {
        let mut opts = VanillaOptions::default();

        // Default sensitivity = 0.5 ("100%"):
        // f = 0.5 * 0.6 + 0.2 = 0.5; f^3 * 8.0 * 0.15 = 0.125 * 8.0 * 0.15 = 0.15
        opts.mouse_sensitivity = 0.5;
        assert!((opts.mouse_deg_per_count() - 0.15_f32).abs() < 1e-7);

        // Minimum sensitivity = 0.0 ("*yawn*"):
        // f = 0.2; 0.2^3 * 8.0 * 0.15 = 0.0096
        opts.mouse_sensitivity = 0.0;
        let expected_min = 0.2_f32 * 0.2_f32 * 0.2_f32 * 8.0_f32 * 0.15_f32;
        assert_eq!(opts.mouse_deg_per_count(), expected_min);
        assert!((opts.mouse_deg_per_count() - 0.0096_f32).abs() < 1e-7);

        // Maximum sensitivity = 1.0 ("HYPERSPEED!!!"):
        // f = 0.8; 0.8^3 * 8.0 * 0.15 = 0.6144
        opts.mouse_sensitivity = 1.0;
        let expected_max = 0.8_f32 * 0.8_f32 * 0.8_f32 * 8.0_f32 * 0.15_f32;
        assert_eq!(opts.mouse_deg_per_count(), expected_max);
        assert!((opts.mouse_deg_per_count() - 0.6144_f32).abs() < 1e-6);

        // Arbitrary sensitivity = 0.35
        opts.mouse_sensitivity = 0.35;
        let f = 0.35_f32 * 0.6_f32 + 0.2_f32;
        assert_eq!(opts.mouse_deg_per_count(), f * f * f * 8.0_f32 * 0.15_f32);
        assert!(
            (opts.mouse_rad_per_count() - opts.mouse_deg_per_count().to_radians()).abs() < 1e-7
        );

        // Free helper vanilla_mouse_delta_deg matches EntityRenderer.updateCameraAndRender:
        // f = sensitivity * 0.6 + 0.2; f1 = f * f * f * 8.0; delta_deg = d * f1 * 0.15
        let (dx, dy) = vanilla_mouse_delta_deg(10.0, -4.0, 0.5);
        assert!((dx - 1.5_f32).abs() < 1e-6);
        assert!((dy - (-0.6_f32)).abs() < 1e-6);

        let f1 = f * f * f * 8.0_f32;
        let (dx_arb, dy_arb) = vanilla_mouse_delta_deg(-7.0, 12.0, 0.35);
        assert_eq!(dx_arb, -7.0_f32 * f1 * 0.15_f32);
        assert_eq!(dy_arb, 12.0_f32 * f1 * 0.15_f32);

        // VanillaOptions::mouse_delta_deg respects invert_y_mouse
        opts.mouse_sensitivity = 0.5;
        opts.invert_y_mouse = false;
        assert_eq!(opts.mouse_delta_deg(10.0, -4.0), (dx, dy));
        opts.invert_y_mouse = true;
        assert_eq!(opts.mouse_delta_deg(10.0, -4.0), (dx, -dy));
    }

    #[test]
    fn default_options_txt_emits_only_canonical_1_8_9_keys_and_roundtrips() {
        let default_opts = VanillaOptions::default();
        let txt = default_opts.to_options_txt();
        let keys: Vec<&str> = txt
            .lines()
            .map(|l| l.split_once(':').expect("every line has key:value").0)
            .collect();

        // Exact 1.8.9 GameSettings.saveOptions() count:
        // 59 scalar keys + 33 vanilla keybinds + 9 sound categories + 7 model parts = 108.
        assert_eq!(keys.len(), 108);

        // All core 1.8.9 keys present with exact spelling
        for required in [
            "invertYMouse",
            "mouseSensitivity",
            "fov",
            "gamma",
            "renderDistance",
            "bobView",
            "anaglyph3d",
            "maxFps",
            "fboEnable",
            "difficulty",
            "fancyGraphics",
            "ao",
            "renderClouds",
            "guiScale",
            "particles",
            "soundCategory_master",
            "soundCategory_ambient",
            "key_key.attack",
            "key_key.forward",
            "key_key.hotbar.9",
            "modelPart_cape",
            "modelPart_hat",
        ] {
            assert!(
                keys.contains(&required),
                "missing canonical 1.8.9 key {required}"
            );
        }

        // Lossless round-trip of vanilla default document
        let reparsed = VanillaOptions::parse(&txt);
        assert_eq!(reparsed, default_opts);
        assert!(reparsed.unknown_entries.is_empty());
        assert_eq!(reparsed.to_options_txt(), txt);
    }

    #[test]
    fn vanilla_options_txt_roundtrip_and_unknown_preservation() {
        let sample = "\
invertYMouse:true
mouseSensitivity:0.42
fov:0.5
gamma:1.0
saturation:0.0
renderDistance:16
guiScale:2
particles:1
bobView:false
anaglyph3d:false
maxFps:260
fboEnable:true
difficulty:3
fancyGraphics:false
ao:1
renderClouds:fast
resourcePacks:[\"faithful-32x.zip\",\"my \\\"custom\\\" pack.zip\"]
incompatibleResourcePacks:[]
lastServer:mc.hypixel.net:25565
lang:de_DE
chatVisibility:1
chatColors:true
chatLinks:false
chatLinksPrompt:true
chatOpacity:0.85
snooperEnabled:false
fullscreen:true
enableVsync:false
useVbo:true
mipmapLevels:2
forceUnicodeFont:true
key_key.forward:17
key_key.sprint:19
key_key.attack:-100
key_of.key.zoom:46
soundCategory_master:0.75
soundCategory_music:0.0
soundCategory_hostile:0.5
modelPart_cape:false
modelPart_hat:true
ofFogType:1
ofFastRender:true
customColonValue:foo:bar:baz
";

        let parsed = VanillaOptions::parse(sample);
        assert!(parsed.invert_y_mouse);
        assert_eq!(parsed.mouse_sensitivity, 0.42);
        assert_eq!(parsed.fov, 0.5);
        assert_eq!(parsed.fov_degrees(), 90.0);
        assert_eq!(parsed.gamma, 1.0);
        assert_eq!(parsed.render_distance, 16);
        assert_eq!(parsed.gui_scale, 2);
        assert_eq!(parsed.particles, 1);
        assert!(!parsed.bob_view);
        assert_eq!(parsed.max_fps, 260);
        assert_eq!(parsed.difficulty, 3);
        assert!(!parsed.fancy_graphics);
        assert_eq!(parsed.ao, 1);
        assert_eq!(parsed.render_clouds, CloudMode::Fast);
        assert_eq!(
            parsed.resource_packs,
            vec![
                "faithful-32x.zip".to_string(),
                "my \"custom\" pack.zip".to_string()
            ]
        );
        assert_eq!(parsed.last_server, "mc.hypixel.net:25565");
        assert_eq!(parsed.lang, "de_DE");
        assert!(!parsed.enable_vsync);
        assert!(parsed.use_vbo);
        assert_eq!(parsed.mipmap_levels, 2);
        assert!(parsed.force_unicode_font);
        assert_eq!(parsed.key_code("key.sprint"), Some(19));
        assert_eq!(parsed.key_code("of.key.zoom"), Some(46));
        assert_eq!(parsed.sound_level(SoundCategory::Master), 0.75);
        assert_eq!(parsed.sound_level(SoundCategory::Music), 0.0);
        assert_eq!(parsed.sound_level(SoundCategory::Mobs), 0.5);
        assert!(!parsed.is_model_part_enabled(ModelPart::Cape));
        assert!(parsed.is_model_part_enabled(ModelPart::Hat));
        assert_eq!(
            parsed.unknown_entries,
            vec![
                ("ofFogType".to_string(), "1".to_string()),
                ("ofFastRender".to_string(), "true".to_string()),
                ("customColonValue".to_string(), "foo:bar:baz".to_string()),
            ]
        );

        let serialized = parsed.to_options_txt();
        assert!(serialized.contains("ofFogType:1\n"));
        assert!(serialized.contains("ofFastRender:true\n"));
        assert!(serialized.contains("customColonValue:foo:bar:baz\n"));
        assert!(serialized.contains("key_of.key.zoom:46\n"));
        assert!(serialized.contains("renderClouds:fast\n"));
        assert!(serialized.contains("lastServer:mc.hypixel.net:25565\n"));

        let roundtripped = VanillaOptions::parse(&serialized);
        assert_eq!(parsed, roundtripped);
        assert_eq!(serialized, roundtripped.to_options_txt());
    }

    #[test]
    fn legacy_ao_and_boolean_float_quirks_parse_like_vanilla() {
        let legacy = "ao:false\nsoundCategory_music:false\nsoundCategory_master:true\nrenderDistance:bad\n";
        let opts = VanillaOptions::parse(legacy);
        assert_eq!(opts.ao, 0);
        assert_eq!(opts.sound_level(SoundCategory::Music), 0.0);
        assert_eq!(opts.sound_level(SoundCategory::Master), 1.0);
        assert_eq!(opts.render_distance, 12); // malformed line ignored, default preserved
    }

    #[test]
    fn save_and_load_file_roundtrip() {
        let mut dir = std::env::temp_dir();
        dir.push(format!(
            "valkyria_settings_test_{}",
            std::process::id()
        ));
        let path = dir.join("options.txt");

        let mut opts = VanillaOptions::default();
        opts.set_fov_degrees(90.0);
        opts.render_distance = 16;
        opts.set_key_code("key.sprint", keycodes::KEY_R);
        opts.unknown_entries
            .push(("ofZoomKey".to_string(), "46".to_string()));

        opts.save_file(&path).expect("save_file should succeed");
        let loaded = VanillaOptions::load_file(&path).expect("load_file should succeed");
        assert_eq!(opts, loaded);

        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn loads_utf8_raw_cp1252_and_double_encoded_mojibake_options_txt() {
        let expected_pack = "!         §b§lBombies §8[§f180k§8].zip";
        let mojibake_pack = "!         Â§bÂ§lBombies Â§8[Â§f180kÂ§8].zip";
        let triple_mojibake_pack = "!         Ã‚Â§bÃ‚Â§lBombies Ã‚Â§8[Ã‚Â§f180kÃ‚Â§8].zip";

        assert_eq!(normalize_resource_pack_name(expected_pack), expected_pack);
        assert_eq!(normalize_resource_pack_name(mojibake_pack), expected_pack);
        assert_eq!(
            normalize_resource_pack_name(triple_mojibake_pack),
            expected_pack
        );
        assert_eq!(
            normalize_resource_pack_name("faithful-32x.zip"),
            "faithful-32x.zip"
        );

        let mut dir = std::env::temp_dir();
        dir.push(format!(
            "valkyria_settings_cp1252_test_{}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);

        // 1. UTF-8 options.txt (`0xC2 0xA7` for `§`)
        let utf8_path = dir.join("options_utf8.txt");
        let utf8_content = format!(
            "renderDistance:20\nresourcePacks:[\"{expected_pack}\"]\nlang:it_IT\n"
        );
        fs::write(&utf8_path, utf8_content.as_bytes()).expect("write utf8 options");
        let loaded_utf8 =
            VanillaOptions::load_from_file(&utf8_path).expect("load utf8 options.txt");
        assert_eq!(loaded_utf8.render_distance, 20);
        assert_eq!(loaded_utf8.lang, "it_IT");
        assert_eq!(loaded_utf8.resource_packs, vec![expected_pack.to_owned()]);

        // 2. Raw Windows-1252 (Cp1252) options.txt written by vanilla Java 1.8.9 FileWriter:
        //    `§` is encoded as a single non-UTF-8 byte `0xA7`, plus Cp1252 `0x80` (€) in unknown key.
        let cp1252_path = dir.join("options_cp1252.txt");
        let mut raw_cp1252: Vec<u8> = Vec::new();
        raw_cp1252.extend_from_slice(b"renderDistance:24\n");
        raw_cp1252.extend_from_slice(
            b"resourcePacks:[\"!         \xA7b\xA7lBombies \xA78[\xA7f180k\xA78].zip\"]\n",
        );
        raw_cp1252.extend_from_slice(b"lastServer:mc.hypixel.net\n");
        raw_cp1252.extend_from_slice(b"customEuro:\x80100\n");
        assert!(
            std::str::from_utf8(&raw_cp1252).is_err(),
            "test fixture must be invalid UTF-8 to exercise Cp1252 fallback"
        );
        fs::write(&cp1252_path, &raw_cp1252).expect("write cp1252 options");
        let loaded_cp1252 =
            VanillaOptions::load_from_file(&cp1252_path).expect("Cp1252 options must NOT fail");
        assert_eq!(loaded_cp1252.render_distance, 24);
        assert_eq!(loaded_cp1252.last_server, "mc.hypixel.net");
        assert_eq!(loaded_cp1252.resource_packs, vec![expected_pack.to_owned()]);
        assert_eq!(
            loaded_cp1252.unknown_entries,
            vec![("customEuro".to_owned(), "€100".to_owned())]
        );

        // 3. Double-encoded `Â§` mojibake (both UTF-8 and Cp1252-encoded `0xC2 0xA7` + extra Cp1252 byte).
        let mojibake_path = dir.join("options_mojibake.txt");
        let mojibake_content = format!(
            "renderDistance:16\nresourcePacks:[\"{mojibake_pack}\"]\nincompatibleResourcePacks:[\"{triple_mojibake_pack}\"]\n"
        );
        fs::write(&mojibake_path, mojibake_content.as_bytes()).expect("write mojibake options");
        let loaded_mojibake =
            VanillaOptions::load_from_file(&mojibake_path).expect("load mojibake options");
        assert_eq!(loaded_mojibake.render_distance, 16);
        assert_eq!(
            loaded_mojibake.resource_packs,
            vec![expected_pack.to_owned()]
        );
        assert_eq!(
            loaded_mojibake.incompatible_resource_packs,
            vec![expected_pack.to_owned()]
        );

        let _ = fs::remove_file(&utf8_path);
        let _ = fs::remove_file(&cp1252_path);
        let _ = fs::remove_file(&mojibake_path);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn resolve_resource_pack_path_matches_exact_normalized_and_directory_fallback() {
        let mut dir = std::env::temp_dir();
        dir.push(format!(
            "valkyria_settings_pack_resolve_test_{}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);

        let real_name = "!         §b§lBombies §8[§f180k§8].zip";
        let mojibake_name = "!         Â§bÂ§lBombies Â§8[Â§f180kÂ§8].zip";
        let real_file = dir.join(real_name);
        fs::write(&real_file, b"PK\x05\x06").expect("create dummy pack zip");

        // 1. Exact match
        assert_eq!(
            resolve_resource_pack_path(&dir, real_name),
            Some(real_file.clone())
        );
        // 2. Mojibake stored name resolves cleanly to real `§` file
        assert_eq!(
            resolve_resource_pack_path(&dir, mojibake_name),
            Some(real_file.clone())
        );
        // 3. Directory scan fallback (case-insensitive + normalized)
        assert_eq!(
            resolve_resource_pack_path(&dir, "!         Â§bÂ§lBOMBIES Â§8[Â§f180KÂ§8].ZIP"),
            Some(real_file.clone())
        );
        // 4. Reverse mojibake on disk (file literally named with `Â§`, stored_name has `§`)
        let rev_name = "Test Â§aPack.zip";
        let rev_file = dir.join(rev_name);
        fs::write(&rev_file, b"PK\x05\x06").expect("create reverse mojibake pack");
        assert_eq!(
            resolve_resource_pack_path(&dir, "Test §aPack.zip"),
            Some(rev_file.clone())
        );
        // 5. Rejects empty and path traversal
        assert_eq!(resolve_resource_pack_path(&dir, ""), None);
        assert_eq!(resolve_resource_pack_path(&dir, ".."), None);
        assert_eq!(resolve_resource_pack_path(&dir, "../evil.zip"), None);
        assert_eq!(resolve_resource_pack_path(&dir, r"sub\pack.zip"), None);
        assert_eq!(resolve_resource_pack_path(&dir, "nonexistent.zip"), None);

        // 6. Live check against workspace resourcepacks directory if present
        let live_packs_dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../resourcepacks"));
        if live_packs_dir.is_dir() {
            let resolved = resolve_resource_pack_path(live_packs_dir, mojibake_name);
            assert!(
                resolved.as_ref().is_some_and(|p| p.is_file()),
                "live Bombies pack must resolve from mojibake name"
            );
        }

        let _ = fs::remove_file(&real_file);
        let _ = fs::remove_file(&rev_file);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn pass32_should_render_clouds_requires_render_distance_at_least_4() {
        let mut opts = VanillaOptions::default();
        opts.render_clouds = CloudMode::Fancy;
        opts.render_distance = 3;
        assert_eq!(
            opts.effective_cloud_mode(),
            CloudMode::Off,
            "GameSettings.shouldRenderClouds() must return Off when render_distance < 4"
        );
        opts.render_distance = 4;
        assert_eq!(opts.effective_cloud_mode(), CloudMode::Fancy);
        opts.render_clouds = CloudMode::Fast;
        assert_eq!(opts.effective_cloud_mode(), CloudMode::Fast);
        opts.render_distance = 2;
        assert_eq!(opts.effective_cloud_mode(), CloudMode::Off);
    }

    #[test]
    fn shader_pack_persistence_roundtrip_preserves_vanilla_default() {
        let mut opts = VanillaOptions::default();
        assert_eq!(opts.shader_pack, None);
        let default_txt = opts.to_options_txt();
        assert!(
            !default_txt.contains("shaderPack:"),
            "default Shaders: OFF must not pollute vanilla options.txt"
        );

        opts.shader_pack = Some("ValkyriaOptiFine_Vibrant.zip".to_string());
        let saved = opts.to_options_txt();
        assert!(saved.contains("shaderPack:ValkyriaOptiFine_Vibrant.zip"));
        let reparsed = VanillaOptions::parse(&saved);
        assert_eq!(
            reparsed.shader_pack.as_deref(),
            Some("ValkyriaOptiFine_Vibrant.zip")
        );

        let off_parsed = VanillaOptions::parse("shaderPack:OFF\n");
        assert_eq!(off_parsed.shader_pack, None);
        let none_parsed = VanillaOptions::parse("shaderPack:(none)\n");
        assert_eq!(none_parsed.shader_pack, None);
    }
}
