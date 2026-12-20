//! Extended Minecraft 1.8.9 asset loaders: remaining mob skins, environment &
//! particle textures, title-screen panorama skybox faces, and the full `en_US.lang`
//! localization table.
//!
//! All entries are read directly from the user's official `1.8.9.jar` (or `client.zip`)
//! via [`VanillaAssets`], with graceful procedural fallback generation when an optional
//! texture entry is absent from an archive.

use std::collections::HashMap;
use std::path::Path;

use crate::resource_packs::ResourcePackStack;
use crate::{AssetError, RgbaTexture, VanillaAssets};

/// All 18 extended vanilla 1.8.9 entity & mob texture keys and their exact paths
/// inside `1.8.9.jar` / `client.zip`.
pub const EXTENDED_MOB_SKIN_PATHS: [(&str, &str); 18] = [
    ("horse", "assets/minecraft/textures/entity/horse/horse_brown.png"),
    ("iron_golem", "assets/minecraft/textures/entity/iron_golem.png"),
    ("blaze", "assets/minecraft/textures/entity/blaze.png"),
    ("ghast", "assets/minecraft/textures/entity/ghast/ghast.png"),
    ("witch", "assets/minecraft/textures/entity/witch.png"),
    ("silverfish", "assets/minecraft/textures/entity/silverfish.png"),
    ("bat", "assets/minecraft/textures/entity/bat.png"),
    ("ocelot", "assets/minecraft/textures/entity/cat/ocelot.png"),
    ("rabbit", "assets/minecraft/textures/entity/rabbit/brown.png"),
    ("snowman", "assets/minecraft/textures/entity/snowman.png"),
    ("wither", "assets/minecraft/textures/entity/wither/wither.png"),
    ("guardian", "assets/minecraft/textures/entity/guardian.png"),
    (
        "ender_dragon",
        "assets/minecraft/textures/entity/enderdragon/dragon.png",
    ),
    ("boat", "assets/minecraft/textures/entity/boat.png"),
    ("minecart", "assets/minecraft/textures/entity/minecart.png"),
    ("arrow", "assets/minecraft/textures/entity/arrow.png"),
    (
        "chest_normal",
        "assets/minecraft/textures/entity/chest/normal.png",
    ),
    ("sign", "assets/minecraft/textures/entity/sign.png"),
];

/// Exact archive paths for the 6 `GuiMainMenu` panorama cube-map faces (`0..=5`).
pub const PANORAMA_PATHS: [&str; 6] = [
    "assets/minecraft/textures/gui/title/background/panorama_0.png",
    "assets/minecraft/textures/gui/title/background/panorama_1.png",
    "assets/minecraft/textures/gui/title/background/panorama_2.png",
    "assets/minecraft/textures/gui/title/background/panorama_3.png",
    "assets/minecraft/textures/gui/title/background/panorama_4.png",
    "assets/minecraft/textures/gui/title/background/panorama_5.png",
];

/// Archive path for the vanilla 1.8.9 particle sprite sheet (`128x128`, 16x16 grid of 8x8 icons).
pub const PARTICLES_TEXTURE_PATH: &str = "assets/minecraft/textures/particle/particles.png";
/// Archive path for the vanilla 1.8.9 sun texture.
pub const SUN_TEXTURE_PATH: &str = "assets/minecraft/textures/environment/sun.png";
/// Archive path for the vanilla 1.8.9 8-phase moon sprite sheet (4x2 grid).
pub const MOON_PHASES_TEXTURE_PATH: &str = "assets/minecraft/textures/environment/moon_phases.png";
/// Archive path for the vanilla 1.8.9 cloud layer mask.
pub const CLOUDS_TEXTURE_PATH: &str = "assets/minecraft/textures/environment/clouds.png";
/// Archive path for the vanilla 1.8.9 rain streak sheet.
pub const RAIN_TEXTURE_PATH: &str = "assets/minecraft/textures/environment/rain.png";
/// Archive path for the vanilla 1.8.9 snow flake sheet.
pub const SNOW_TEXTURE_PATH: &str = "assets/minecraft/textures/environment/snow.png";
/// Archive path for the vanilla 1.8.9 End dimension sky texture.
pub const END_SKY_TEXTURE_PATH: &str = "assets/minecraft/textures/environment/end_sky.png";
/// Archive path for the vanilla 1.8.9 grass biome colormap (`256x256`).
pub const GRASS_COLORMAP_PATH: &str = "assets/minecraft/textures/colormap/grass.png";
/// Archive path for the vanilla 1.8.9 foliage biome colormap (`256x256`).
pub const FOLIAGE_COLORMAP_PATH: &str = "assets/minecraft/textures/colormap/foliage.png";
/// Archive path for the vanilla 1.8.9 Unicode page filename prefix (`unicode_page_XX.png`).
pub const UNICODE_PAGE_PREFIX: &str = "assets/minecraft/textures/font/unicode_page_";
/// Archive path for the vanilla 1.8.9 Unicode page 04 (Cyrillic U+0400..U+04FF) bitmap font sheet.
pub const UNICODE_PAGE_04_PATH: &str = "assets/minecraft/textures/font/unicode_page_04.png";
/// Archive path for the vanilla 1.8.9 Unicode glyph width table (`65536` bytes).
pub const GLYPH_SIZES_PATH: &str = "assets/minecraft/font/glyph_sizes.bin";
/// Archive path for the vanilla 1.8.9 Standard Galactic Alphabet font (`ascii_sga.png`).
pub const FONT_ASCII_SGA_PATH: &str = "assets/minecraft/textures/font/ascii_sga.png";
/// Archive path for the vanilla 1.8.9 vignette overlay (`vignette.png`).
pub const VIGNETTE_TEXTURE_PATH: &str = "assets/minecraft/textures/misc/vignette.png";
/// Archive path for the vanilla 1.8.9 pumpkin blur overlay (`pumpkinblur.png`).
pub const PUMPKINBLUR_TEXTURE_PATH: &str = "assets/minecraft/textures/misc/pumpkinblur.png";
/// Archive path for the vanilla 1.8.9 entity drop shadow texture (`shadow.png`).
pub const SHADOW_TEXTURE_PATH: &str = "assets/minecraft/textures/misc/shadow.png";
/// Archive path for the vanilla 1.8.9 enchantment glint overlay (`enchanted_item_glint.png`).
pub const ENCHANTED_ITEM_GLINT_TEXTURE_PATH: &str =
    "assets/minecraft/textures/misc/enchanted_item_glint.png";
/// Archive path for the vanilla 1.8.9 title screen splash texts (`splashes.txt`).
pub const SPLASHES_TEXT_PATH: &str = "assets/minecraft/texts/splashes.txt";
/// Archive path for the vanilla 1.8.9 US English localization table.
pub const EN_US_LANG_PATH: &str = "assets/minecraft/lang/en_US.lang";

/// All 11 additional vanilla 1.8.9 misc, HUD, GUI, font, explosion, and footprint texture paths.
pub const MISC_HUD_TEXTURE_PATHS: [(&str, &str); 11] = [
    ("vignette", VIGNETTE_TEXTURE_PATH),
    ("pumpkinblur", PUMPKINBLUR_TEXTURE_PATH),
    ("underwater", "assets/minecraft/textures/misc/underwater.png"),
    ("shadow", SHADOW_TEXTURE_PATH),
    (
        "unknown_pack",
        "assets/minecraft/textures/misc/unknown_pack.png",
    ),
    (
        "unknown_server",
        "assets/minecraft/textures/misc/unknown_server.png",
    ),
    (
        "spectator_widgets",
        "assets/minecraft/textures/gui/spectator_widgets.png",
    ),
    (
        "demo_background",
        "assets/minecraft/textures/gui/demo_background.png",
    ),
    ("ascii_sga", FONT_ASCII_SGA_PATH),
    ("explosion", "assets/minecraft/textures/entity/explosion.png"),
    (
        "footprint",
        "assets/minecraft/textures/particle/footprint.png",
    ),
];

/// Distinct mob sub-variant skins and overlay layer texture paths inside `1.8.9.jar`.
pub const MOB_VARIANT_SKIN_PATHS: [(&str, &str); 8] = [
    (
        "zombie_pigman",
        "assets/minecraft/textures/entity/zombie_pigman.png",
    ),
    (
        "cave_spider",
        "assets/minecraft/textures/entity/spider/cave_spider.png",
    ),
    (
        "mooshroom",
        "assets/minecraft/textures/entity/cow/mooshroom.png",
    ),
    (
        "magma_cube",
        "assets/minecraft/textures/entity/slime/magmacube.png",
    ),
    (
        "endermite",
        "assets/minecraft/textures/entity/endermite.png",
    ),
    (
        "sheep_fur",
        "assets/minecraft/textures/entity/sheep/sheep_fur.png",
    ),
    (
        "creeper_armor",
        "assets/minecraft/textures/entity/creeper/creeper_armor.png",
    ),
    (
        "wolf_collar",
        "assets/minecraft/textures/entity/wolf/wolf_collar.png",
    ),
];

/// Remaining vanilla 1.8.9 mob, boss, projectile, vehicle, and block-entity textures.
///
/// Missing entries are replaced with deterministic procedural fallback textures and
/// recorded in [`ExtendedMobTextures::missing_entries`] so callers can inspect whether
/// every texture came directly from the archive.
#[derive(Debug, Clone)]
pub struct ExtendedMobTextures {
    pub horse: RgbaTexture,
    pub iron_golem: RgbaTexture,
    pub blaze: RgbaTexture,
    pub ghast: RgbaTexture,
    pub witch: RgbaTexture,
    pub silverfish: RgbaTexture,
    pub bat: RgbaTexture,
    pub ocelot: RgbaTexture,
    pub rabbit: RgbaTexture,
    pub snowman: RgbaTexture,
    pub wither: RgbaTexture,
    pub guardian: RgbaTexture,
    pub ender_dragon: RgbaTexture,
    pub boat: RgbaTexture,
    pub minecart: RgbaTexture,
    pub arrow: RgbaTexture,
    pub chest_normal: RgbaTexture,
    pub sign: RgbaTexture,
    /// Keys that were absent or unreadable in the archive and received fallback textures.
    pub missing_entries: Vec<String>,
}

impl ExtendedMobTextures {
    /// Load all 18 extended mob/entity skins from `assets`, generating graceful fallback
    /// textures if any archive entry is missing or cannot be decoded.
    pub fn load(assets: &mut VanillaAssets) -> Self {
        let mut missing_entries = Vec::new();
        let mut load = |key: &str, path: &str, w: u32, h: u32, tint: [u8; 4]| -> RgbaTexture {
            load_texture_or_fallback(assets, key, path, w, h, tint, &mut missing_entries)
        };

        Self {
            horse: load(
                "horse",
                "assets/minecraft/textures/entity/horse/horse_brown.png",
                128,
                128,
                [139, 90, 43, 255],
            ),
            iron_golem: load(
                "iron_golem",
                "assets/minecraft/textures/entity/iron_golem.png",
                128,
                128,
                [210, 206, 198, 255],
            ),
            blaze: load(
                "blaze",
                "assets/minecraft/textures/entity/blaze.png",
                64,
                32,
                [245, 178, 36, 255],
            ),
            ghast: load(
                "ghast",
                "assets/minecraft/textures/entity/ghast/ghast.png",
                64,
                32,
                [240, 240, 240, 255],
            ),
            witch: load(
                "witch",
                "assets/minecraft/textures/entity/witch.png",
                64,
                128,
                [92, 54, 130, 255],
            ),
            silverfish: load(
                "silverfish",
                "assets/minecraft/textures/entity/silverfish.png",
                64,
                32,
                [136, 140, 145, 255],
            ),
            bat: load(
                "bat",
                "assets/minecraft/textures/entity/bat.png",
                64,
                64,
                [76, 62, 52, 255],
            ),
            ocelot: load(
                "ocelot",
                "assets/minecraft/textures/entity/cat/ocelot.png",
                64,
                32,
                [235, 194, 92, 255],
            ),
            rabbit: load(
                "rabbit",
                "assets/minecraft/textures/entity/rabbit/brown.png",
                64,
                32,
                [150, 114, 78, 255],
            ),
            snowman: load(
                "snowman",
                "assets/minecraft/textures/entity/snowman.png",
                64,
                64,
                [236, 246, 250, 255],
            ),
            wither: load(
                "wither",
                "assets/minecraft/textures/entity/wither/wither.png",
                64,
                64,
                [42, 42, 46, 255],
            ),
            guardian: load(
                "guardian",
                "assets/minecraft/textures/entity/guardian.png",
                64,
                64,
                [92, 142, 132, 255],
            ),
            ender_dragon: load(
                "ender_dragon",
                "assets/minecraft/textures/entity/enderdragon/dragon.png",
                256,
                256,
                [48, 32, 64, 255],
            ),
            boat: load(
                "boat",
                "assets/minecraft/textures/entity/boat.png",
                64,
                32,
                [162, 128, 82, 255],
            ),
            minecart: load(
                "minecart",
                "assets/minecraft/textures/entity/minecart.png",
                64,
                32,
                [118, 122, 128, 255],
            ),
            arrow: load(
                "arrow",
                "assets/minecraft/textures/entity/arrow.png",
                32,
                32,
                [188, 152, 102, 255],
            ),
            chest_normal: load(
                "chest_normal",
                "assets/minecraft/textures/entity/chest/normal.png",
                64,
                64,
                [172, 120, 48, 255],
            ),
            sign: load(
                "sign",
                "assets/minecraft/textures/entity/sign.png",
                64,
                32,
                [178, 144, 92, 255],
            ),
            missing_entries,
        }
    }

    /// Look up an extended mob skin by its canonical short key (e.g. `"horse"`,
    /// `"ender_dragon"`, `"chest_normal"`).
    pub fn get(&self, name: &str) -> Option<&RgbaTexture> {
        match name {
            "horse" => Some(&self.horse),
            "iron_golem" => Some(&self.iron_golem),
            "blaze" => Some(&self.blaze),
            "ghast" => Some(&self.ghast),
            "witch" => Some(&self.witch),
            "silverfish" => Some(&self.silverfish),
            "bat" => Some(&self.bat),
            "ocelot" => Some(&self.ocelot),
            "rabbit" => Some(&self.rabbit),
            "snowman" => Some(&self.snowman),
            "wither" => Some(&self.wither),
            "guardian" => Some(&self.guardian),
            "ender_dragon" => Some(&self.ender_dragon),
            "boat" => Some(&self.boat),
            "minecart" => Some(&self.minecart),
            "arrow" => Some(&self.arrow),
            "chest_normal" => Some(&self.chest_normal),
            "sign" => Some(&self.sign),
            _ => None,
        }
    }

    /// Look up a skin by either its canonical key or a Minecraft 1.8.9 entity string ID
    /// (case-insensitive, e.g. `"EntityHorse"`, `"VillagerGolem"`, `"Ozelot"`, `"EnderDragon"`).
    pub fn get_by_entity_name(&self, entity_name: &str) -> Option<&RgbaTexture> {
        if let Some(tex) = self.get(entity_name) {
            return Some(tex);
        }
        match entity_name.to_ascii_lowercase().as_str() {
            "entityhorse" => Some(&self.horse),
            "villagergolem" | "irongolem" => Some(&self.iron_golem),
            "ozelot" | "cat" => Some(&self.ocelot),
            "snowgolem" | "snow_golem" => Some(&self.snowman),
            "witherboss" | "wither_boss" => Some(&self.wither),
            "enderdragon" | "dragon" => Some(&self.ender_dragon),
            "minecartrideable" | "minecartchest" | "minecartfurnace" => Some(&self.minecart),
            "chest" => Some(&self.chest_normal),
            _ => None,
        }
    }

    /// Iterate over all 18 `(key, texture)` pairs in canonical order.
    pub fn iter(&self) -> [(&'static str, &RgbaTexture); 18] {
        [
            ("horse", &self.horse),
            ("iron_golem", &self.iron_golem),
            ("blaze", &self.blaze),
            ("ghast", &self.ghast),
            ("witch", &self.witch),
            ("silverfish", &self.silverfish),
            ("bat", &self.bat),
            ("ocelot", &self.ocelot),
            ("rabbit", &self.rabbit),
            ("snowman", &self.snowman),
            ("wither", &self.wither),
            ("guardian", &self.guardian),
            ("ender_dragon", &self.ender_dragon),
            ("boat", &self.boat),
            ("minecart", &self.minecart),
            ("arrow", &self.arrow),
            ("chest_normal", &self.chest_normal),
            ("sign", &self.sign),
        ]
    }

    /// Return all 18 extended mob skin names, sorted alphabetically.
    pub fn list_names(&self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = EXTENDED_MOB_SKIN_PATHS.iter().map(|&(k, _)| k).collect();
        names.sort_unstable();
        names
    }

    /// Number of extended mob textures stored in this struct (`18`).
    pub const fn len(&self) -> usize {
        EXTENDED_MOB_SKIN_PATHS.len()
    }

    /// Always `false` since all 18 texture slots are populated (from archive or fallback).
    pub const fn is_empty(&self) -> bool {
        false
    }
}

/// Vanilla 1.8.9 particle sheet, sky/weather environment textures, and the 6-face
/// `GuiMainMenu` panorama cube map.
#[derive(Debug, Clone)]
pub struct EnvironmentTextures {
    pub particles: RgbaTexture,
    pub sun: RgbaTexture,
    pub moon_phases: RgbaTexture,
    pub clouds: RgbaTexture,
    pub rain: RgbaTexture,
    pub snow: RgbaTexture,
    pub end_sky: RgbaTexture,
    /// Six panorama cube-map faces (`panorama_0.png` through `panorama_5.png`).
    pub panorama: [RgbaTexture; 6],
    /// Entry keys that were absent or unreadable in the archive and received fallback textures.
    pub missing_entries: Vec<String>,
}

impl EnvironmentTextures {
    /// Load all particle, environment, and title-screen panorama textures from `assets`,
    /// falling back gracefully if any entry is absent.
    pub fn load(assets: &mut VanillaAssets) -> Self {
        let mut missing_entries = Vec::new();
        let mut load = |key: &str, path: &str, w: u32, h: u32, tint: [u8; 4]| -> RgbaTexture {
            load_texture_or_fallback(assets, key, path, w, h, tint, &mut missing_entries)
        };

        let particles = load("particles", PARTICLES_TEXTURE_PATH, 128, 128, [255, 255, 255, 255]);
        let sun = load("sun", SUN_TEXTURE_PATH, 32, 32, [255, 242, 160, 255]);
        let moon_phases = load(
            "moon_phases",
            MOON_PHASES_TEXTURE_PATH,
            128,
            64,
            [220, 228, 245, 255],
        );
        let clouds = load("clouds", CLOUDS_TEXTURE_PATH, 256, 256, [255, 255, 255, 220]);
        let rain = load("rain", RAIN_TEXTURE_PATH, 64, 256, [120, 165, 255, 200]);
        let snow = load("snow", SNOW_TEXTURE_PATH, 64, 256, [245, 250, 255, 230]);
        let end_sky = load("end_sky", END_SKY_TEXTURE_PATH, 128, 128, [34, 22, 48, 255]);

        let panorama = [
            load("panorama_0", PANORAMA_PATHS[0], 256, 256, [122, 168, 232, 255]),
            load("panorama_1", PANORAMA_PATHS[1], 256, 256, [118, 164, 228, 255]),
            load("panorama_2", PANORAMA_PATHS[2], 256, 256, [114, 160, 224, 255]),
            load("panorama_3", PANORAMA_PATHS[3], 256, 256, [110, 156, 220, 255]),
            load("panorama_4", PANORAMA_PATHS[4], 256, 256, [136, 186, 244, 255]),
            load("panorama_5", PANORAMA_PATHS[5], 256, 256, [86, 118, 84, 255]),
        ];

        Self {
            particles,
            sun,
            moon_phases,
            clouds,
            rain,
            snow,
            end_sky,
            panorama,
            missing_entries,
        }
    }

    /// Compute normalized `(u0, v0, u1, v1)` UVs for a cell `(col, row)` in the 16x16
    /// vanilla `particles.png` atlas (`col` and `row` in `0..16`, clamped if out of range).
    pub fn particle_uv(col: u32, row: u32) -> (f32, f32, f32, f32) {
        let c = col.min(15) as f32;
        let r = row.min(15) as f32;
        let step = 1.0 / 16.0;
        (c * step, r * step, (c + 1.0) * step, (r + 1.0) * step)
    }

    /// Compute normalized `(u0, v0, u1, v1)` UVs for one of the 8 vanilla moon phases
    /// (`phase % 8`) inside the 4x2 `moon_phases.png` sprite sheet.
    pub fn moon_phase_uv(phase: u8) -> (f32, f32, f32, f32) {
        let idx = phase % 8;
        let col = (idx % 4) as f32;
        let row = (idx / 4) as f32;
        (col * 0.25, row * 0.5, (col + 1.0) * 0.25, (row + 1.0) * 0.5)
    }
}

/// Full vanilla 1.8.9 localization table parsed from `assets/minecraft/lang/en_US.lang`.
///
/// Mirrors Minecraft 1.8.9's `I18n.format` / `Locale.formatMessage` behavior for chat
/// `"translate"` JSON components, item/block names, death messages, and GUI labels.
#[derive(Debug, Clone, Default)]
pub struct LangTable {
    pub entries: HashMap<String, String>,
}

impl LangTable {
    /// Create an empty localization table.
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    /// Parse a Minecraft 1.8.9 `.lang` file (`key=value` lines).
    ///
    /// - Strips a leading UTF-8 BOM if present.
    /// - Skips blank lines and lines starting with `#`.
    /// - Splits on the first `=` so values containing `=` are preserved intact.
    /// - Supports both `\n` and `\r\n` line endings.
    pub fn parse(source: &str) -> Self {
        let clean = source.strip_prefix('\u{FEFF}').unwrap_or(source);
        let mut entries = HashMap::with_capacity(2600);

        for raw_line in clean.lines() {
            let line = raw_line.trim_end_matches('\r');
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                if !key.is_empty() {
                    entries.insert(key.to_owned(), value.to_owned());
                }
            }
        }

        Self { entries }
    }

    /// Load `assets/minecraft/lang/en_US.lang` directly from an open [`VanillaAssets`] archive.
    pub fn load_from_assets(assets: &mut VanillaAssets) -> Result<Self, AssetError> {
        Self::load_language(assets, "en_US")
    }

    /// Load `assets/minecraft/lang/<lang_code>.lang` from an open [`VanillaAssets`] archive.
    pub fn load_language(assets: &mut VanillaAssets, lang_code: &str) -> Result<Self, AssetError> {
        let path = format!("assets/minecraft/lang/{lang_code}.lang");
        let bytes = assets.read_bytes(&path)?;
        let text = String::from_utf8_lossy(&bytes);
        Ok(Self::parse(&text))
    }

    /// Number of loaded translation keys.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no translation keys are loaded.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Check whether a translation key exists in this table.
    pub fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// Look up the raw translation template for `key`, returning `None` if absent.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    /// Look up `key` in the localization table, falling back to `key` itself if absent.
    pub fn translate<'a>(&'a self, key: &'a str) -> &'a str {
        self.entries.get(key).map(String::as_str).unwrap_or(key)
    }

    /// Translate `key` and format placeholders (`%s`, `%d`, `%1$s`, `%2$s`, `%1$d`, `%%`, ...)
    /// using `args`, matching Minecraft 1.8.9 `I18n.format`.
    ///
    /// If `key` is not present in the table, `key` itself is used as the format pattern.
    pub fn format(&self, key: &str, args: &[&str]) -> String {
        let template = self.translate(key);
        format_pattern(template, args)
    }
}

/// Format a Minecraft 1.8.9 localization template string with `args`.
///
/// Supports:
/// - `%%` -> literal `%`
/// - `%s`, `%d`, `%f`, ... -> sequential argument index (`0`, `1`, `2`, ...)
/// - `%1$s`, `%2$s`, `%1$d`, ... -> 1-based explicit argument index (does not advance the
///   sequential counter, matching Java `String.format` and Minecraft `ChatComponentTranslation`)
/// - Optional numeric width/precision qualifiers such as `%.2f` or `%1$.1f`
/// - Invalid/dangling `%` sequences and out-of-range argument indices are emitted literally
///   without panicking.
pub fn format_pattern(pattern: &str, args: &[&str]) -> String {
    let bytes = pattern.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(pattern.len());
    let mut i = 0;
    let mut next_seq_idx = 0usize;

    while i < len {
        if bytes[i] != b'%' {
            // Copy UTF-8 chunk up to the next '%' for efficiency and UTF-8 safety.
            let start = i;
            i += 1;
            while i < len && bytes[i] != b'%' {
                i += 1;
            }
            out.push_str(&pattern[start..i]);
            continue;
        }

        // '%' at the very end of the template -> literal '%'.
        if i + 1 >= len {
            out.push('%');
            i += 1;
            continue;
        }

        // Escaped literal "%%".
        if bytes[i + 1] == b'%' {
            out.push('%');
            i += 2;
            continue;
        }

        let mut j = i + 1;

        // Optional positional index: digits followed by '$'.
        let mut explicit_idx: Option<usize> = None;
        let digit_start = j;
        while j < len && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j > digit_start && j < len && bytes[j] == b'$' {
            if let Ok(one_based) = pattern[digit_start..j].parse::<usize>()
                && one_based >= 1
            {
                explicit_idx = Some(one_based - 1);
                j += 1; // consume '$'
            } else {
                // Invalid index such as "%0$s" -> emit '%' literally.
                out.push('%');
                i += 1;
                continue;
            }
        } else {
            // Rewind: digits without '$' may belong to width/precision (e.g. "%2d").
            j = digit_start;
        }

        // Optional flags/width/precision: e.g. "-", "+", "0", width digits, ".precision".
        while j < len && matches!(bytes[j], b'-' | b'+' | b'0') {
            j += 1;
        }
        while j < len && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j < len && bytes[j] == b'.' {
            j += 1;
            while j < len && bytes[j].is_ascii_digit() {
                j += 1;
            }
        }

        // Expect a valid format conversion character.
        if j < len && is_supported_conversion(bytes[j]) {
            let arg_idx = match explicit_idx {
                Some(idx) => idx,
                None => {
                    let idx = next_seq_idx;
                    next_seq_idx += 1;
                    idx
                }
            };

            if let Some(arg) = args.get(arg_idx) {
                out.push_str(arg);
            } else {
                // Preserve placeholder verbatim when not enough arguments were supplied.
                out.push_str(&pattern[i..=j]);
            }
            i = j + 1;
        } else {
            // Not a valid format specifier (e.g. "hi %  s") -> emit '%' literally.
            out.push('%');
            i += 1;
        }
    }

    out
}

fn is_supported_conversion(b: u8) -> bool {
    matches!(
        b,
        b's' | b'S'
            | b'd'
            | b'i'
            | b'u'
            | b'f'
            | b'F'
            | b'e'
            | b'E'
            | b'g'
            | b'G'
            | b'x'
            | b'X'
            | b'o'
            | b'c'
            | b'C'
            | b'b'
            | b'B'
    )
}

/// Exact vanilla 1.8.9 `ColorizerGrass.getGrassColor` / `ColorizerFoliage.getFoliageColor`
/// lookup into a `256×256` RGBA8 biome colormap buffer.
///
/// Formula:
/// - `temp = temperature.clamp(0.0, 1.0)`
/// - `adj_rain = rainfall.clamp(0.0, 1.0) * temp`
/// - `x = ((1.0 - temp) * (width - 1)) as u32`
/// - `y = ((1.0 - adj_rain) * (height - 1)) as u32`
///
/// Returns normalized linear `[r, g, b]` in `0.0..=1.0`. Safely falls back to neutral
/// `[1.0, 1.0, 1.0]` if `width == 0`, `height == 0`, or `rgba` is truncated.
#[must_use]
pub fn sample_biome_colormap(
    rgba: &[u8],
    width: u32,
    height: u32,
    temperature: f32,
    rainfall: f32,
) -> [f32; 3] {
    if width == 0 || height == 0 {
        return [1.0, 1.0, 1.0];
    }
    let temp = if temperature.is_finite() {
        temperature.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let rain = if rainfall.is_finite() {
        rainfall.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let adj_rain = rain * temp;

    let max_x = width - 1;
    let max_y = height - 1;
    let x = (((1.0 - temp) * (max_x as f32)) as u32).min(max_x);
    let y = (((1.0 - adj_rain) * (max_y as f32)) as u32).min(max_y);

    let idx = ((y * width + x) * 4) as usize;
    if idx + 2 >= rgba.len() {
        return [1.0, 1.0, 1.0];
    }
    [
        f32::from(rgba[idx]) / 255.0,
        f32::from(rgba[idx + 1]) / 255.0,
        f32::from(rgba[idx + 2]) / 255.0,
    ]
}

/// Parsed `"texture"` metadata section from a `*.png.mcmeta` file, matching vanilla 1.8.9
/// `TextureMetadataSection.java:6-28` and `TextureMetadataSectionSerializer.java:13-47`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextureMcmeta {
    /// Whether the texture should be sampled with bilinear filtering (`blur: true`, default `false`).
    pub blur: bool,
    /// Whether the texture should use clamp-to-edge wrapping (`clamp: true`, default `false`).
    pub clamp: bool,
    /// Optional extra custom mipmap level indices (`mipmaps: [...]`, default empty).
    pub mipmaps: Vec<i32>,
}

/// Parse the `"texture"` metadata section from raw `.png.mcmeta` UTF-8 JSON bytes, matching
/// vanilla `TextureMetadataSectionSerializer.deserialize` (`TextureMetadataSectionSerializer.java:14-41`).
///
/// Returns `None` if `bytes` is not valid UTF-8/JSON, does not contain a `"texture"` object
/// section, or contains malformed field types.
pub fn parse_texture_mcmeta(bytes: &[u8]) -> Option<TextureMcmeta> {
    let text = std::str::from_utf8(bytes).ok()?;
    let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let root: serde_json::Value = serde_json::from_str(clean).ok()?;
    let tex_obj = root.as_object()?.get("texture")?.as_object()?;

    let blur = match tex_obj.get("blur") {
        None => false,
        Some(v) => v.as_bool()?,
    };
    let clamp = match tex_obj.get("clamp") {
        None => false,
        Some(v) => v.as_bool()?,
    };
    let mut mipmaps = Vec::new();
    if let Some(mips_val) = tex_obj.get("mipmaps") {
        let arr = mips_val.as_array()?;
        mipmaps.reserve(arr.len());
        for item in arr {
            if item.is_object() {
                return None;
            }
            if let Some(n) = item.as_i64() {
                mipmaps.push(i32::try_from(n).ok()?);
            } else if let Some(s) = item.as_str() {
                mipmaps.push(s.parse::<i32>().ok()?);
            } else if item.is_boolean() || item.is_f64() {
                return None;
            }
        }
    }

    Some(TextureMcmeta {
        blur,
        clamp,
        mipmaps,
    })
}

/// Load the paired `.mcmeta` `"texture"` metadata for `asset_path` from `stack`, following
/// vanilla `FallbackResourceManager.getResource` + `SimpleTexture.loadTexture` semantics:
///
/// - Scans highest-to-lowest priority packs; a higher-priority pack overriding `asset_path`
///   without a paired `<asset_path>.mcmeta` does NOT inherit a lower pack's `.mcmeta`.
/// - Defaults to `TextureMcmeta { blur: false, clamp: false, mipmaps: Vec::new() }` when
///   no paired `"texture"` metadata is present or parseable.
pub fn load_texture_mcmeta_for(stack: &ResourcePackStack, asset_path: &str) -> TextureMcmeta {
    let mcmeta_path = format!("{asset_path}.mcmeta");
    let mut mcmeta_pack = None;
    for pack in stack.iter_highest_to_lowest() {
        if mcmeta_pack.is_none() && pack.has_entry(&mcmeta_path) {
            mcmeta_pack = Some(pack);
        }
        if pack.has_entry(asset_path) {
            return mcmeta_pack
                .and_then(|mp| mp.read_entry(&mcmeta_path))
                .and_then(|bytes| parse_texture_mcmeta(&bytes))
                .unwrap_or_default();
        }
    }
    mcmeta_pack
        .and_then(|mp| mp.read_entry(&mcmeta_path))
        .and_then(|bytes| parse_texture_mcmeta(&bytes))
        .unwrap_or_default()
}

/// Load the paired `.mcmeta` `"texture"` metadata for `asset_path` directly from an open
/// [`VanillaAssets`] archive, defaulting to `TextureMcmeta::default()`.
pub fn load_texture_mcmeta_from_assets(
    assets: &mut VanillaAssets,
    asset_path: &str,
) -> TextureMcmeta {
    let mcmeta_path = format!("{asset_path}.mcmeta");
    assets
        .read_bytes(&mcmeta_path)
        .ok()
        .and_then(|bytes| parse_texture_mcmeta(&bytes))
        .unwrap_or_default()
}

/// Exact port of vanilla 1.8.9 `FontRenderer.readFontTexture()` (`FontRenderer.java:100-135`),
/// scanning the right edge of each `16x16` grid cell in `ascii.png` (or `ascii_sga.png`) for the
/// rightmost non-zero alpha pixel and normalizing to 8-px Minecraft font units (`+ 1` inter-glyph
/// spacing, with ASCII space `32` fixed to `4.0` matching `FontRenderer.getCharWidth(' ')`).
pub fn compute_ascii_char_widths(font_ascii: &RgbaTexture) -> [f32; 256] {
    let mut widths = [6.0_f32; 256];
    widths[32] = 4.0;

    let img_w = font_ascii.width as usize;
    let img_h = font_ascii.height as usize;
    if img_w < 16 || img_h < 16 || font_ascii.rgba.len() < img_w * img_h * 4 {
        return widths;
    }

    let cell_w = img_w / 16;
    let cell_h = img_h / 16;
    let scale = 8.0_f64 / (cell_w as f64);

    for idx in 0..256usize {
        if idx == 32 {
            widths[idx] = 4.0;
            continue;
        }
        let col = idx % 16;
        let row = idx / 16;

        let mut last_opaque_x: isize = -1;
        for cx in (0..cell_w).rev() {
            let px_x = col * cell_w + cx;
            let mut empty_col = true;
            for cy in 0..cell_h {
                let px_y = row * cell_h + cy;
                let alpha = font_ascii.rgba[(px_y * img_w + px_x) * 4 + 3];
                if alpha != 0 {
                    empty_col = false;
                    break;
                }
            }
            if !empty_col {
                last_opaque_x = cx as isize;
                break;
            }
        }

        // Exact Java: `(int)(0.5 + ++var12 * var8) + 1`
        let measured = (0.5 + ((last_opaque_x + 1) as f64) * scale).floor() as i32 + 1;
        widths[idx] = measured as f32;
    }

    widths
}

/// Exact port of vanilla 1.8.9 `standardGalacticFontRenderer.readFontTexture()`
/// (`Minecraft.java:404`, `FontRenderer.java:88-135`) on `textures/font/ascii_sga.png`.
pub fn compute_sga_char_widths(font_sga: &RgbaTexture) -> [f32; 256] {
    compute_ascii_char_widths(font_sga)
}

/// Build the canonical asset path for a Unicode font page (`0x00..=0xff`), matching
/// `FontRenderer.getUnicodePageLocation` (`FontRenderer.java:180-186`).
#[cfg(test)]
pub(crate) fn unicode_page_path(page: u8) -> String {
    format!("{UNICODE_PAGE_PREFIX}{page:02x}.png")
}

/// Parse the 2-hex-digit Unicode page index (`0x00..=0xff`) from a normalized asset path such as
/// `"assets/minecraft/textures/font/unicode_page_04.png"`.
pub fn parse_unicode_page_index(asset_path: &str) -> Option<u8> {
    let rest = asset_path.strip_prefix(UNICODE_PAGE_PREFIX)?;
    let hex = rest.strip_suffix(".png")?;
    if hex.len() != 2 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u8::from_str_radix(hex, 16).ok()
}

/// Load and decode a single Unicode font page (`assets/minecraft/textures/font/unicode_page_{page:02x}.png`)
/// from the highest-priority active pack in `stack` (`FontRenderer.java:180-190`).
#[cfg(test)]
pub(crate) fn load_unicode_page(stack: &ResourcePackStack, page: u8) -> Option<RgbaTexture> {
    let path = unicode_page_path(page);
    let bytes = stack.read_entry(&path)?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    if img.width() == 0 || img.height() == 0 {
        return None;
    }
    Some(RgbaTexture {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}

/// Read the raw PNG bytes for every `unicode_page_XX.png` (`0x00..=0xff`) present anywhere in `stack`,
/// resolving each page from the highest-priority pack that contains it.
pub fn load_all_present_unicode_page_pngs(stack: &ResourcePackStack) -> HashMap<u8, Vec<u8>> {
    let mut pages = HashMap::new();
    for entry in stack.list_entries(UNICODE_PAGE_PREFIX) {
        let Some(page) = parse_unicode_page_index(&entry) else {
            continue;
        };
        if let Some(bytes) = stack.read_entry(&entry)
            && !bytes.is_empty()
        {
            pages.insert(page, bytes);
        }
    }
    pages
}

/// Load and decode every `unicode_page_XX.png` (`0x00..=0xff`) present anywhere in `stack`
/// into RGBA8 [`RgbaTexture`]s keyed by page byte (`0x00..=0xff`).
#[cfg(test)]
pub(crate) fn load_all_present_unicode_pages(stack: &ResourcePackStack) -> HashMap<u8, RgbaTexture> {
    let mut pages = HashMap::new();
    for entry in stack.list_entries(UNICODE_PAGE_PREFIX) {
        let Some(page) = parse_unicode_page_index(&entry) else {
            continue;
        };
        if let Some(bytes) = stack.read_entry(&entry)
            && let Ok(img) = image::load_from_memory(&bytes)
        {
            let rgba = img.to_rgba8();
            if rgba.width() > 0 && rgba.height() > 0 {
                pages.insert(
                    page,
                    RgbaTexture {
                        width: rgba.width(),
                        height: rgba.height(),
                        rgba: rgba.into_raw(),
                    },
                );
            }
        }
    }
    pages
}

/// Load vanilla 1.8.9's 65536-byte `assets/minecraft/font/glyph_sizes.bin` table from the
/// highest-priority active pack in `stack` (`FontRenderer.java:137-148`).
///
/// If a truncated table is present, bytes beyond its length remain `0` (matching Java
/// `InputStream.read(new byte[65536])`). If `glyph_sizes.bin` is completely absent, returns a
/// neutral `[0x07; 65536]` fallback so synthetic archives still produce readable glyph widths.
#[cfg(test)]
pub(crate) fn load_glyph_sizes(stack: &ResourcePackStack) -> [u8; 65536] {
    match stack.read_entry(GLYPH_SIZES_PATH) {
        Some(bytes) if !bytes.is_empty() => {
            let mut out = [0u8; 65536];
            let n = bytes.len().min(65536);
            out[..n].copy_from_slice(&bytes[..n]);
            out
        }
        _ => [0x07u8; 65536],
    }
}

/// Load `assets/minecraft/textures/colormap/grass.png` and `foliage.png` from the highest-priority
/// active pack in `stack` (falling back to vanilla `client.zip` / missing checkerboard).
pub fn load_biome_colormaps_from_pack_stack(stack: &ResourcePackStack) -> BiomeColormaps {
    BiomeColormaps::load_from_pack_stack(stack)
}

/// Vanilla 1.8.9 `256×256` grass and foliage biome colormaps loaded from `colormap/{grass,foliage}.png`.
#[derive(Debug, Clone)]
pub struct BiomeColormaps {
    pub grass: RgbaTexture,
    pub foliage: RgbaTexture,
    pub missing_entries: Vec<String>,
}

impl BiomeColormaps {
    /// Load `grass.png` and `foliage.png` from `assets`, falling back gracefully if absent.
    pub fn load(assets: &mut VanillaAssets) -> Self {
        let mut missing_entries = Vec::new();
        let grass = load_texture_or_fallback(
            assets,
            "colormap_grass",
            GRASS_COLORMAP_PATH,
            256,
            256,
            [121, 192, 90, 255],
            &mut missing_entries,
        );
        let foliage = load_texture_or_fallback(
            assets,
            "colormap_foliage",
            FOLIAGE_COLORMAP_PATH,
            256,
            256,
            [89, 174, 48, 255],
            &mut missing_entries,
        );
        Self {
            grass,
            foliage,
            missing_entries,
        }
    }

    /// Load `grass.png` and `foliage.png` from the highest-priority active resource pack in
    /// `stack`, falling back to lower packs, vanilla `client.zip`, and finally vanilla's
    /// missing texture checkerboard if absent.
    pub fn load_from_pack_stack(stack: &ResourcePackStack) -> Self {
        let mut missing_entries = Vec::new();
        let grass = load_stack_texture_or_missing(
            stack,
            "colormap_grass",
            GRASS_COLORMAP_PATH,
            &mut missing_entries,
        );
        let foliage = load_stack_texture_or_missing(
            stack,
            "colormap_foliage",
            FOLIAGE_COLORMAP_PATH,
            &mut missing_entries,
        );
        Self {
            grass,
            foliage,
            missing_entries,
        }
    }

    /// Sample the grass colormap at `(temperature, rainfall)` using [`sample_biome_colormap`].
    #[must_use]
    pub fn sample_grass(&self, temperature: f32, rainfall: f32) -> [f32; 3] {
        sample_biome_colormap(
            &self.grass.rgba,
            self.grass.width,
            self.grass.height,
            temperature,
            rainfall,
        )
    }

    /// Sample the foliage colormap at `(temperature, rainfall)` using [`sample_biome_colormap`].
    #[must_use]
    pub fn sample_foliage(&self, temperature: f32, rainfall: f32) -> [f32; 3] {
        sample_biome_colormap(
            &self.foliage.rgba,
            self.foliage.width,
            self.foliage.height,
            temperature,
            rainfall,
        )
    }
}

/// Vanilla 1.8.9 Unicode font pages (`unicode_page_00.png`..`unicode_page_ff.png`, including
/// pre-decoded Cyrillic `unicode_page_04.png`) and 65536-byte `glyph_sizes.bin` character width table.
#[derive(Debug, Clone)]
pub struct UnicodeFontAssets {
    /// `assets/minecraft/textures/font/unicode_page_04.png` (Cyrillic U+0400..U+04FF, `256×256`).
    pub unicode_page_04: RgbaTexture,
    /// `assets/minecraft/font/glyph_sizes.bin` (`65536` packed start/end nibble bytes for BMP codepoints).
    pub glyph_sizes: Vec<u8>,
    /// Raw PNG bytes for every present `unicode_page_{page:02x}.png` (`0x00..=0xff`) resolved from
    /// the active archive/stack, allowing on-demand RGBA decoding of any BMP page (all 222 vanilla /
    /// custom pack pages, CJK, Cyrillic, Greek, Arabic, Latin-Extended, and `forceUnicodeFont=true`).
    pub unicode_page_pngs: HashMap<u8, Vec<u8>>,
    pub missing_entries: Vec<String>,
}

impl UnicodeFontAssets {
    /// Load `unicode_page_04.png`, all present `unicode_page_XX.png` PNG payloads, and
    /// `glyph_sizes.bin` from `assets`, falling back cleanly if absent.
    pub fn load(assets: &mut VanillaAssets) -> Self {
        let mut missing_entries = Vec::new();
        let unicode_page_04 = load_texture_or_fallback(
            assets,
            "unicode_page_04",
            UNICODE_PAGE_04_PATH,
            256,
            256,
            [255, 255, 255, 255],
            &mut missing_entries,
        );
        let glyph_sizes = match assets.read_bytes(GLYPH_SIZES_PATH) {
            Ok(bytes) if bytes.len() >= 65536 => bytes,
            _ => {
                missing_entries.push("glyph_sizes".to_owned());
                vec![0x07u8; 65536]
            }
        };
        let mut unicode_page_pngs = HashMap::new();
        for entry in assets.list_entries_with_prefix(UNICODE_PAGE_PREFIX) {
            if let Some(page) = parse_unicode_page_index(&entry)
                && let Ok(bytes) = assets.read_bytes(&entry)
                && !bytes.is_empty()
            {
                unicode_page_pngs.insert(page, bytes);
            }
        }
        Self {
            unicode_page_04,
            glyph_sizes,
            unicode_page_pngs,
            missing_entries,
        }
    }

    /// Load `unicode_page_04.png`, all present `unicode_page_XX.png` PNG payloads, and
    /// `glyph_sizes.bin` across `stack` (highest-priority pack wins per page).
    pub fn load_from_pack_stack(stack: &ResourcePackStack) -> Self {
        let mut missing_entries = Vec::new();
        let unicode_page_04 = load_stack_texture_or_missing(
            stack,
            "unicode_page_04",
            UNICODE_PAGE_04_PATH,
            &mut missing_entries,
        );
        let glyph_sizes = match stack.read_entry(GLYPH_SIZES_PATH) {
            Some(bytes) if bytes.len() >= 65_536 => bytes,
            _ => {
                missing_entries.push("glyph_sizes".to_owned());
                vec![0x07u8; 65_536]
            }
        };
        let unicode_page_pngs = load_all_present_unicode_page_pngs(stack);
        Self {
            unicode_page_04,
            glyph_sizes,
            unicode_page_pngs,
            missing_entries,
        }
    }

    /// Returns `true` if Unicode page `page` (`0x00..=0xff`) is available in this asset bundle.
    #[must_use]
    pub fn has_page(&self, page: u8) -> bool {
        self.unicode_page_pngs.contains_key(&page)
    }

    /// Number of present `unicode_page_XX.png` sheets loaded in this bundle (`222` in vanilla 1.8.9).
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.unicode_page_pngs.len()
    }

    /// Decode a specific Unicode font page (`0x00..=0xff`) into an RGBA8 [`RgbaTexture`].
    ///
    /// For page `0x04`, returns the already-decoded `unicode_page_04` directly when page `0x04`
    /// was present. Returns `None` for unpopulated Unicode pages.
    #[must_use]
    pub fn decode_page(&self, page: u8) -> Option<RgbaTexture> {
        if page == 0x04 && self.unicode_page_pngs.contains_key(&0x04) {
            return Some(self.unicode_page_04.clone());
        }
        let bytes = self.unicode_page_pngs.get(&page)?;
        let img = image::load_from_memory(bytes).ok()?.to_rgba8();
        if img.width() == 0 || img.height() == 0 {
            return None;
        }
        Some(RgbaTexture {
            width: img.width(),
            height: img.height(),
            rgba: img.into_raw(),
        })
    }

    /// Decode all present `unicode_page_XX.png` sheets into RGBA8 [`RgbaTexture`]s keyed by page byte.
    #[must_use]
    pub fn decode_all_pages(&self) -> HashMap<u8, RgbaTexture> {
        let mut out = HashMap::with_capacity(self.unicode_page_pngs.len());
        for &page in self.unicode_page_pngs.keys() {
            if let Some(tex) = self.decode_page(page) {
                out.insert(page, tex);
            }
        }
        out
    }

    /// Return the 65536-byte `glyph_sizes.bin` table as a fixed-size array.
    #[must_use]
    pub fn glyph_sizes_array(&self) -> [u8; 65536] {
        let mut out = [0x07u8; 65536];
        let n = self.glyph_sizes.len().min(65536);
        out[..n].copy_from_slice(&self.glyph_sizes[..n]);
        out
    }

    /// Returns `(start_col, end_col)` in `0..=15` for BMP character `ch` from `glyph_sizes.bin`
    /// matching vanilla `FontRenderer.renderUnicodeChar`.
    #[must_use]
    pub fn glyph_bounds(&self, ch: char) -> (u8, u8) {
        let code = ch as u32;
        if code >= 65536 || (code as usize) >= self.glyph_sizes.len() {
            return (0, 7);
        }
        let b = self.glyph_sizes[code as usize];
        ((b >> 4) & 0x0F, b & 0x0F)
    }
}

/// Distinct mob sub-variant skins (`zombie_pigman`, `cave_spider`, `mooshroom`, `magma_cube`,
/// `endermite`) and variant overlays (`sheep_fur`, `creeper_armor`, `wolf_collar`).
#[derive(Debug, Clone)]
pub struct MobVariantTextures {
    pub zombie_pigman: RgbaTexture,
    pub cave_spider: RgbaTexture,
    pub mooshroom: RgbaTexture,
    pub magma_cube: RgbaTexture,
    pub endermite: RgbaTexture,
    pub sheep_fur: RgbaTexture,
    pub creeper_armor: RgbaTexture,
    pub wolf_collar: RgbaTexture,
    pub missing_entries: Vec<String>,
}

impl MobVariantTextures {
    /// Load all 8 distinct mob sub-variant and overlay textures from `assets`.
    pub fn load(assets: &mut VanillaAssets) -> Self {
        let mut missing_entries = Vec::new();
        let mut load = |key: &str, path: &str, w: u32, h: u32, tint: [u8; 4]| -> RgbaTexture {
            load_texture_or_fallback(assets, key, path, w, h, tint, &mut missing_entries)
        };
        Self {
            zombie_pigman: load(
                "zombie_pigman",
                MOB_VARIANT_SKIN_PATHS[0].1,
                64,
                64,
                [214, 154, 148, 255],
            ),
            cave_spider: load(
                "cave_spider",
                MOB_VARIANT_SKIN_PATHS[1].1,
                64,
                32,
                [28, 66, 78, 255],
            ),
            mooshroom: load(
                "mooshroom",
                MOB_VARIANT_SKIN_PATHS[2].1,
                64,
                32,
                [172, 34, 34, 255],
            ),
            magma_cube: load(
                "magma_cube",
                MOB_VARIANT_SKIN_PATHS[3].1,
                64,
                32,
                [220, 96, 22, 255],
            ),
            endermite: load(
                "endermite",
                MOB_VARIANT_SKIN_PATHS[4].1,
                64,
                32,
                [76, 52, 92, 255],
            ),
            sheep_fur: load(
                "sheep_fur",
                MOB_VARIANT_SKIN_PATHS[5].1,
                64,
                32,
                [245, 245, 245, 255],
            ),
            creeper_armor: load(
                "creeper_armor",
                MOB_VARIANT_SKIN_PATHS[6].1,
                64,
                32,
                [112, 198, 255, 255],
            ),
            wolf_collar: load(
                "wolf_collar",
                MOB_VARIANT_SKIN_PATHS[7].1,
                64,
                32,
                [220, 64, 64, 255],
            ),
            missing_entries,
        }
    }

    /// Look up a variant texture by canonical key (e.g. `"zombie_pigman"`, `"mooshroom"`).
    pub fn get(&self, name: &str) -> Option<&RgbaTexture> {
        match name {
            "zombie_pigman" => Some(&self.zombie_pigman),
            "cave_spider" => Some(&self.cave_spider),
            "mooshroom" => Some(&self.mooshroom),
            "magma_cube" => Some(&self.magma_cube),
            "endermite" => Some(&self.endermite),
            "sheep_fur" => Some(&self.sheep_fur),
            "creeper_armor" => Some(&self.creeper_armor),
            "wolf_collar" => Some(&self.wolf_collar),
            _ => None,
        }
    }
}

/// Exact Java `String.hashCode()` over UTF-16 code units (`h = h * 31 + unit`).
///
/// Used by vanilla `GuiMainMenu.java:90` to exclude the easter-egg splash whose hash is `125780783`
/// (`"This message will never appear on the splash screen, isn't that weird?"`).
#[inline]
#[must_use]
pub fn java_string_hash_code(s: &str) -> i32 {
    let mut h: i32 = 0;
    for unit in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    h
}

/// Parse vanilla `assets/minecraft/texts/splashes.txt` into a `Vec<String>` of non-empty splash
/// lines (stripping UTF-8 BOM, trimming surrounding whitespace, and excluding vanilla's
/// `hashCode() == 125780783` forbidden splash line, matching `GuiMainMenu.java:86-93`).
#[must_use]
pub fn parse_splashes(source: &str) -> Vec<String> {
    let clean = source.strip_prefix('\u{FEFF}').unwrap_or(source);
    clean
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && java_string_hash_code(line) != 125_780_783)
        .map(str::to_owned)
        .collect()
}

/// Load all vanilla 1.8.9 title-screen splash texts from `assets/minecraft/texts/splashes.txt`.
///
/// Returns an empty `Vec` if the entry is absent in a synthetic archive.
pub fn load_splashes(assets: &mut VanillaAssets) -> Vec<String> {
    match assets.read_bytes(SPLASHES_TEXT_PATH) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            parse_splashes(&text)
        }
        Err(_) => Vec::new(),
    }
}

/// Additional vanilla 1.8.9 misc overlays, HUD/GUI widgets, Standard Galactic Alphabet font,
/// explosion sprite sheet, and footprint particle texture, along with paired `.png.mcmeta`
/// `"texture"` flags (`blur`/`clamp`) and scanned SGA glyph advances.
#[derive(Debug, Clone)]
pub struct MiscHudTextures {
    pub vignette: RgbaTexture,
    pub pumpkinblur: RgbaTexture,
    pub underwater: RgbaTexture,
    pub shadow: RgbaTexture,
    pub unknown_pack: RgbaTexture,
    pub unknown_server: RgbaTexture,
    pub spectator_widgets: RgbaTexture,
    pub demo_background: RgbaTexture,
    pub ascii_sga: RgbaTexture,
    pub explosion: RgbaTexture,
    pub footprint: RgbaTexture,
    /// Paired `.png.mcmeta` `"texture"` metadata for `vignette.png` (`blur: true` in vanilla).
    pub vignette_mcmeta: TextureMcmeta,
    /// Paired `.png.mcmeta` `"texture"` metadata for `pumpkinblur.png` (`blur: true` in vanilla).
    pub pumpkinblur_mcmeta: TextureMcmeta,
    /// Paired `.png.mcmeta` `"texture"` metadata for `shadow.png` (`clamp: true` in vanilla).
    pub shadow_mcmeta: TextureMcmeta,
    /// Per-glyph width table for all 256 slots scanned from `ascii_sga.png`
    /// (`FontRenderer.java:88-135`, matching `ResourceReloadSnapshot::ascii_char_widths`).
    pub sga_glyph_advances: [f32; 256],
    pub missing_entries: Vec<String>,
}

impl MiscHudTextures {
    /// Load all 11 misc/HUD/GUI/font/explosion/footprint textures from `assets`, falling back
    /// to vanilla's canonical 16×16 magenta/black missing texture when absent.
    pub fn load(assets: &mut VanillaAssets) -> Self {
        let mut missing_entries = Vec::new();
        let vignette_mcmeta = load_texture_mcmeta_from_assets(assets, VIGNETTE_TEXTURE_PATH);
        let pumpkinblur_mcmeta = load_texture_mcmeta_from_assets(assets, PUMPKINBLUR_TEXTURE_PATH);
        let shadow_mcmeta = load_texture_mcmeta_from_assets(assets, SHADOW_TEXTURE_PATH);
        let mut load = |key: &str, path: &str| -> RgbaTexture {
            load_texture_or_fallback(assets, key, path, 16, 16, [248, 0, 248, 255], &mut missing_entries)
        };
        let vignette = load("vignette", MISC_HUD_TEXTURE_PATHS[0].1);
        let pumpkinblur = load("pumpkinblur", MISC_HUD_TEXTURE_PATHS[1].1);
        let underwater = load("underwater", MISC_HUD_TEXTURE_PATHS[2].1);
        let shadow = load("shadow", MISC_HUD_TEXTURE_PATHS[3].1);
        let unknown_pack = load("unknown_pack", MISC_HUD_TEXTURE_PATHS[4].1);
        let unknown_server = load("unknown_server", MISC_HUD_TEXTURE_PATHS[5].1);
        let spectator_widgets = load("spectator_widgets", MISC_HUD_TEXTURE_PATHS[6].1);
        let demo_background = load("demo_background", MISC_HUD_TEXTURE_PATHS[7].1);
        let ascii_sga = load("ascii_sga", MISC_HUD_TEXTURE_PATHS[8].1);
        let explosion = load("explosion", MISC_HUD_TEXTURE_PATHS[9].1);
        let footprint = load("footprint", MISC_HUD_TEXTURE_PATHS[10].1);
        let sga_glyph_advances = compute_sga_char_widths(&ascii_sga);
        Self {
            vignette,
            pumpkinblur,
            underwater,
            shadow,
            unknown_pack,
            unknown_server,
            spectator_widgets,
            demo_background,
            ascii_sga,
            explosion,
            footprint,
            vignette_mcmeta,
            pumpkinblur_mcmeta,
            shadow_mcmeta,
            sga_glyph_advances,
            missing_entries,
        }
    }

    /// Look up a misc/HUD texture by canonical key (e.g. `"vignette"`, `"ascii_sga"`).
    pub fn get(&self, name: &str) -> Option<&RgbaTexture> {
        match name {
            "vignette" => Some(&self.vignette),
            "pumpkinblur" => Some(&self.pumpkinblur),
            "underwater" => Some(&self.underwater),
            "shadow" => Some(&self.shadow),
            "unknown_pack" => Some(&self.unknown_pack),
            "unknown_server" => Some(&self.unknown_server),
            "spectator_widgets" => Some(&self.spectator_widgets),
            "demo_background" => Some(&self.demo_background),
            "ascii_sga" => Some(&self.ascii_sga),
            "explosion" => Some(&self.explosion),
            "footprint" => Some(&self.footprint),
            _ => None,
        }
    }

    /// Iterate over all 11 `(key, texture)` pairs in canonical order.
    pub fn iter(&self) -> [(&'static str, &RgbaTexture); 11] {
        [
            ("vignette", &self.vignette),
            ("pumpkinblur", &self.pumpkinblur),
            ("underwater", &self.underwater),
            ("shadow", &self.shadow),
            ("unknown_pack", &self.unknown_pack),
            ("unknown_server", &self.unknown_server),
            ("spectator_widgets", &self.spectator_widgets),
            ("demo_background", &self.demo_background),
            ("ascii_sga", &self.ascii_sga),
            ("explosion", &self.explosion),
            ("footprint", &self.footprint),
        ]
    }

    /// Return all 11 misc/HUD texture keys sorted alphabetically.
    pub fn list_names(&self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = MISC_HUD_TEXTURE_PATHS.iter().map(|&(k, _)| k).collect();
        names.sort_unstable();
        names
    }

    /// Number of misc/HUD textures stored in this struct (`11`).
    pub const fn len(&self) -> usize {
        MISC_HUD_TEXTURE_PATHS.len()
    }

    /// Always `false` since all 11 slots are populated (from archive or missing texture).
    pub const fn is_empty(&self) -> bool {
        false
    }
}

/// Bundle of all extended vanilla 1.8.9 assets loaded from `1.8.9.jar` / `client.zip`.
#[derive(Debug, Clone)]
pub struct ExtendedVanillaAssets {
    pub mobs: ExtendedMobTextures,
    pub mob_variants: MobVariantTextures,
    pub environment: EnvironmentTextures,
    pub misc_hud: MiscHudTextures,
    pub colormaps: BiomeColormaps,
    pub unicode_font: UnicodeFontAssets,
    pub splashes: Vec<String>,
    pub lang: LangTable,
}

/// Open `jar_path` and load all extended mob skins, mob variants, environment/particle/panorama
/// textures, misc/HUD textures, biome colormaps, Cyrillic Unicode font assets, title splashes,
/// and `en_US.lang`.
pub fn load_extended_assets(jar_path: &Path) -> Result<ExtendedVanillaAssets, AssetError> {
    let mut assets = VanillaAssets::open(jar_path)?;
    load_extended_assets_from_archive(&mut assets)
}

/// Load all extended mob skins, mob variants, environment/particle/panorama textures, misc/HUD
/// textures, biome colormaps, Unicode font assets, title splashes, and `en_US.lang` from an
/// already-open [`VanillaAssets`] archive.
pub fn load_extended_assets_from_archive(
    assets: &mut VanillaAssets,
) -> Result<ExtendedVanillaAssets, AssetError> {
    let mobs = ExtendedMobTextures::load(assets);
    let mob_variants = MobVariantTextures::load(assets);
    let environment = EnvironmentTextures::load(assets);
    let misc_hud = MiscHudTextures::load(assets);
    let colormaps = BiomeColormaps::load(assets);
    let unicode_font = UnicodeFontAssets::load(assets);
    let splashes = load_splashes(assets);
    let lang = LangTable::load_from_assets(assets)?;
    Ok(ExtendedVanillaAssets {
        mobs,
        mob_variants,
        environment,
        misc_hud,
        colormaps,
        unicode_font,
        splashes,
        lang,
    })
}

/// Return vanilla 1.8.9's canonical 16×16 magenta (`#F800F8`) / black (`#000000`) 2×2 quadrant
/// missing texture (`TextureUtil.java:22-23, 306-310`).
///
/// The `_width`, `_height`, and `_accent` parameters are retained for API compatibility with
/// existing callers.
pub fn generate_fallback_texture(_width: u32, _height: u32, _accent: [u8; 4]) -> RgbaTexture {
    crate::vanilla_missing_texture()
}

fn load_texture_or_fallback(
    assets: &mut VanillaAssets,
    key: &str,
    inner_path: &str,
    _fallback_w: u32,
    _fallback_h: u32,
    _fallback_tint: [u8; 4],
    missing_entries: &mut Vec<String>,
) -> RgbaTexture {
    match assets.load_rgba_texture(inner_path) {
        Ok(tex) if tex.width > 0 && tex.height > 0 && !tex.rgba.is_empty() => tex,
        _ => {
            missing_entries.push(key.to_owned());
            crate::vanilla_missing_texture()
        }
    }
}

fn load_stack_texture_or_missing(
    stack: &ResourcePackStack,
    key: &str,
    asset_path: &str,
    missing_entries: &mut Vec<String>,
) -> RgbaTexture {
    if let Some(bytes) = stack.read_entry(asset_path)
        && let Ok(img) = image::load_from_memory(&bytes)
    {
        let rgba = img.to_rgba8();
        if rgba.width() > 0 && rgba.height() > 0 {
            return RgbaTexture {
                width: rgba.width(),
                height: rgba.height(),
                rgba: rgba.into_raw(),
            };
        }
    }
    missing_entries.push(key.to_owned());
    crate::vanilla_missing_texture()
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::Path;

    use super::*;

    const CLIENT_ZIP_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip");

    fn assert_non_empty_texture(label: &str, tex: &RgbaTexture) {
        assert!(tex.width > 0, "texture '{label}' width must be > 0");
        assert!(tex.height > 0, "texture '{label}' height must be > 0");
        assert_eq!(
            tex.rgba.len(),
            (tex.width * tex.height * 4) as usize,
            "texture '{label}' RGBA byte length mismatch"
        );
        assert!(
            tex.rgba.iter().any(|&b| b != 0),
            "texture '{label}' should contain non-zero pixel data"
        );
    }

    #[test]
    fn loads_all_extended_assets_from_real_client_zip() {
        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if !jar_path.exists() {
            eprintln!("skipping extended assets test: client.zip not found");
            return;
        }

        let extended = load_extended_assets(jar_path).expect("load_extended_assets(client.zip)");

        // 1. All 18 extended mob textures must load directly from client.zip with zero fallbacks.
        assert!(
            extended.mobs.missing_entries.is_empty(),
            "expected zero missing extended mob textures, got {:?}",
            extended.mobs.missing_entries
        );
        assert_eq!(extended.mobs.len(), 18);
        assert!(!extended.mobs.is_empty());

        let expected_mob_keys = [
            "horse",
            "iron_golem",
            "blaze",
            "ghast",
            "witch",
            "silverfish",
            "bat",
            "ocelot",
            "rabbit",
            "snowman",
            "wither",
            "guardian",
            "ender_dragon",
            "boat",
            "minecart",
            "arrow",
            "chest_normal",
            "sign",
        ];
        for key in expected_mob_keys {
            let tex = extended
                .mobs
                .get(key)
                .unwrap_or_else(|| panic!("missing extended mob texture '{key}'"));
            assert_non_empty_texture(key, tex);
        }

        // Verify sorted list_names() and entity-ID alias resolution.
        let names = extended.mobs.list_names();
        assert_eq!(names.len(), 18);
        assert!(names.windows(2).all(|w| w[0] <= w[1]));
        assert!(extended.mobs.get_by_entity_name("VillagerGolem").is_some());
        assert!(extended.mobs.get_by_entity_name("EnderDragon").is_some());
        assert!(extended.mobs.get_by_entity_name("Ozelot").is_some());
        assert!(extended.mobs.get("unknown_mob").is_none());

        // 2. All environment, particle, and 6 panorama skybox faces must load with zero fallbacks.
        assert!(
            extended.environment.missing_entries.is_empty(),
            "expected zero missing environment textures, got {:?}",
            extended.environment.missing_entries
        );

        assert_eq!(
            (
                extended.environment.particles.width,
                extended.environment.particles.height
            ),
            (128, 128),
            "particles.png must be 128x128"
        );
        assert_non_empty_texture("particles", &extended.environment.particles);
        assert_non_empty_texture("sun", &extended.environment.sun);
        assert_non_empty_texture("moon_phases", &extended.environment.moon_phases);
        assert_non_empty_texture("clouds", &extended.environment.clouds);
        assert_non_empty_texture("rain", &extended.environment.rain);
        assert_non_empty_texture("snow", &extended.environment.snow);
        assert_non_empty_texture("end_sky", &extended.environment.end_sky);

        // 2b. Biome colormaps (256x256 grass & foliage), Cyrillic unicode_page_04 + glyph_sizes,
        // splashes.txt, and distinct mob variant textures must load with zero fallbacks.
        assert!(
            extended.colormaps.missing_entries.is_empty(),
            "missing colormaps: {:?}",
            extended.colormaps.missing_entries
        );
        assert_eq!((extended.colormaps.grass.width, extended.colormaps.grass.height), (256, 256));
        assert_eq!(
            (extended.colormaps.foliage.width, extended.colormaps.foliage.height),
            (256, 256)
        );
        // Verify exact vanilla ColorizerGrass behavior: lush jungle (0.95, 0.9) is greener than arid desert (1.0, 0.0).
        let jungle_grass = extended.colormaps.sample_grass(0.95, 0.9);
        let desert_grass = extended.colormaps.sample_grass(1.0, 0.0);
        assert!(
            jungle_grass[1] > jungle_grass[0],
            "jungle grass should be strongly green: {jungle_grass:?}"
        );
        assert!(
            desert_grass[0] > jungle_grass[0],
            "desert grass should be warmer/more yellow than jungle: desert={desert_grass:?}, jungle={jungle_grass:?}"
        );

        assert!(
            extended.unicode_font.missing_entries.is_empty(),
            "missing unicode font assets: {:?}",
            extended.unicode_font.missing_entries
        );
        assert_eq!(
            (
                extended.unicode_font.unicode_page_04.width,
                extended.unicode_font.unicode_page_04.height
            ),
            (256, 256)
        );
        assert_eq!(extended.unicode_font.glyph_sizes.len(), 65536);
        let (cy_start, cy_end) = extended.unicode_font.glyph_bounds('Д');
        assert!(cy_end >= cy_start && cy_end <= 15);

        assert!(
            extended.splashes.len() >= 300,
            "expected 300+ vanilla 1.8.9 splashes, got {}",
            extended.splashes.len()
        );
        assert!(
            extended.splashes.iter().any(|s| s.contains("100%")),
            "expected classic vanilla splash text in splashes.txt"
        );

        assert!(
            extended.mob_variants.missing_entries.is_empty(),
            "missing mob variants: {:?}",
            extended.mob_variants.missing_entries
        );
        for &(k, _) in &MOB_VARIANT_SKIN_PATHS {
            let tex = extended
                .mob_variants
                .get(k)
                .unwrap_or_else(|| panic!("missing mob variant texture '{k}'"));
            assert_non_empty_texture(k, tex);
        }

        for (face_idx, face) in extended.environment.panorama.iter().enumerate() {
            assert_non_empty_texture(&format!("panorama_{face_idx}"), face);
            assert_eq!(
                face.width, face.height,
                "panorama_{face_idx} should be a square skybox face"
            );
        }

        // 2c. All 11 misc/HUD/GUI/font/explosion/footprint textures load with zero fallbacks.
        assert!(
            extended.misc_hud.missing_entries.is_empty(),
            "missing misc/HUD textures: {:?}",
            extended.misc_hud.missing_entries
        );
        assert_eq!(extended.misc_hud.len(), 11);
        for &(key, _) in &MISC_HUD_TEXTURE_PATHS {
            let tex = extended
                .misc_hud
                .get(key)
                .unwrap_or_else(|| panic!("missing misc/HUD texture '{key}'"));
            assert_non_empty_texture(key, tex);
        }

        // 3. Full en_US.lang localization table must have > 2,000 keys and authentic 1.8.9 strings.
        assert!(
            extended.lang.len() > 2000,
            "expected > 2000 en_US.lang keys, got {}",
            extended.lang.len()
        );
        assert_eq!(extended.lang.translate("menu.singleplayer"), "Singleplayer");
        assert_eq!(extended.lang.translate("tile.stone.stone.name"), "Stone");
        assert_eq!(
            extended.lang.translate("death.attack.player"),
            "%1$s was slain by %2$s"
        );
        assert_eq!(
            extended
                .lang
                .format("death.attack.player", &["Steve", "Alex"]),
            "Steve was slain by Alex"
        );
        assert_eq!(
            extended
                .lang
                .format("death.attack.player.item", &["Steve", "Alex", "Diamond Sword"]),
            "Steve was slain by Alex using Diamond Sword"
        );
        assert_eq!(
            extended
                .lang
                .format("options.stream.estimation", &["1920", "1080"]),
            "Estimated resolution: 1920x1080"
        );
        assert_eq!(
            extended.lang.format("container.repair.cost", &["12"]),
            "Enchantment Cost: 12"
        );
        assert_eq!(
            extended.lang.format("options.languageWarning", &[]),
            "Language translations may not be 100% accurate"
        );
        assert_eq!(
            extended
                .lang
                .format("translation.test.complex", &["a", "b", "c"]),
            "Prefix, ab again b and a lastly c and also a again!"
        );
        assert_eq!(
            extended
                .lang
                .format("translation.test.escape", &["A", "B"]),
            "%s %A %%s %%B"
        );
        assert_eq!(
            extended.lang.format("translation.test.invalid", &[]),
            "hi %"
        );
        assert_eq!(
            extended.lang.format("translation.test.invalid2", &[]),
            "hi %  s"
        );
        // Unknown key falls back to the key string itself.
        assert_eq!(
            extended.lang.translate("custom.untranslated.key"),
            "custom.untranslated.key"
        );
    }

    #[test]
    fn graceful_fallbacks_when_archive_entries_are_missing() {
        let mut tmp_path = std::env::temp_dir();
        tmp_path.push(format!(
            "valkyria_assets_empty_test_{}.zip",
            std::process::id()
        ));

        {
            let file = std::fs::File::create(&tmp_path).expect("create temp zip");
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer
                .start_file(EN_US_LANG_PATH, options)
                .expect("start en_US.lang");
            writer
                .write_all(b"# comment\nmenu.singleplayer=Singleplayer\n")
                .expect("write en_US.lang");
            writer.finish().expect("finish temp zip");
        }

        let extended = load_extended_assets(&tmp_path).expect("load_extended_assets on sparse zip");
        let _ = std::fs::remove_file(&tmp_path);

        assert_eq!(extended.mobs.missing_entries.len(), 18);
        for (key, tex) in extended.mobs.iter() {
            assert_non_empty_texture(key, tex);
        }

        assert_eq!(extended.environment.missing_entries.len(), 13);
        assert_eq!(extended.misc_hud.missing_entries.len(), 11);
        assert_eq!(extended.colormaps.missing_entries.len(), 2);
        assert_eq!(extended.unicode_font.missing_entries.len(), 2);
        assert_eq!(extended.mob_variants.missing_entries.len(), 8);
        assert!(extended.splashes.is_empty());
        // Missing textures use vanilla's canonical 16x16 magenta (#F800F8) / black (#000000) 2x2 quadrant.
        assert_eq!(
            (
                extended.environment.particles.width,
                extended.environment.particles.height
            ),
            (16, 16)
        );
        assert_eq!(&extended.environment.particles.rgba[0..4], &[248, 0, 248, 255]);
        assert_eq!(&extended.environment.particles.rgba[(8 * 4)..(8 * 4 + 4)], &[0, 0, 0, 255]);
        assert_eq!(
            &extended.environment.particles.rgba[((8 * 16 + 8) * 4)..((8 * 16 + 8) * 4 + 4)],
            &[248, 0, 248, 255]
        );
        assert_non_empty_texture("particles_fallback", &extended.environment.particles);
        for (idx, face) in extended.environment.panorama.iter().enumerate() {
            assert_eq!((face.width, face.height), (16, 16));
            assert_non_empty_texture(&format!("panorama_fallback_{idx}"), face);
        }

        assert_eq!(extended.lang.len(), 1);
        assert_eq!(extended.lang.translate("menu.singleplayer"), "Singleplayer");
    }

    #[test]
    fn lang_parser_and_formatter_edge_cases() {
        let sample = "\u{FEFF}# Header comment\r\n\r\n  # Indented comment\r\nkey.eq=a=b=c\r\nkey.fmt=%2$s beat %1$s (%d-%d) 100%%\n";
        let table = LangTable::parse(sample);

        assert_eq!(table.len(), 2);
        assert_eq!(table.translate("key.eq"), "a=b=c");
        assert_eq!(
            table.format("key.fmt", &["Red", "Blue", "3", "1"]),
            "Blue beat Red (Red-Blue) 100%"
        );
        // Out-of-bounds placeholder stays intact without panicking.
        assert_eq!(format_pattern("%1$s vs %3$s", &["Steve"]), "Steve vs %3$s");
        // Floating-point / precision specifiers supported.
        assert_eq!(format_pattern("FPS: %.1f (%2$d ms)", &["60.0", "16"]), "FPS: 60.0 (16 ms)");
    }

    #[test]
    fn particle_and_moon_phase_uv_helpers() {
        assert_eq!(
            EnvironmentTextures::particle_uv(0, 0),
            (0.0, 0.0, 0.0625, 0.0625)
        );
        assert_eq!(
            EnvironmentTextures::particle_uv(15, 15),
            (0.9375, 0.9375, 1.0, 1.0)
        );
        assert_eq!(
            EnvironmentTextures::particle_uv(99, 99),
            (0.9375, 0.9375, 1.0, 1.0)
        );
        assert_eq!(
            EnvironmentTextures::moon_phase_uv(0),
            (0.0, 0.0, 0.25, 0.5)
        );
        assert_eq!(
            EnvironmentTextures::moon_phase_uv(5),
            (0.25, 0.5, 0.5, 1.0)
        );
        assert_eq!(
            EnvironmentTextures::moon_phase_uv(8),
            EnvironmentTextures::moon_phase_uv(0)
        );
    }

    #[test]
    fn sample_biome_colormap_matches_exact_vanilla_colorizer_coordinates() {
        // Construct a synthetic 256x256 RGBA image where pixel (x, y) stores (x, y, 128, 255).
        let mut rgba = vec![0u8; 256 * 256 * 4];
        for y in 0..256u32 {
            for x in 0..256u32 {
                let i = ((y * 256 + x) * 4) as usize;
                rgba[i] = x as u8;
                rgba[i + 1] = y as u8;
                rgba[i + 2] = 128;
                rgba[i + 3] = 255;
            }
        }

        // Exact dyadic test: temp=0.75, rainfall=0.5 => adj_rain=0.375 => x=floor(0.25*255)=63, y=floor(0.625*255)=159.
        let c = sample_biome_colormap(&rgba, 256, 256, 0.75, 0.5);
        assert!((c[0] - 63.0 / 255.0).abs() < 1e-5, "got {:?}", c);
        assert!((c[1] - 159.0 / 255.0).abs() < 1e-5, "got {:?}", c);
        assert!((c[2] - 128.0 / 255.0).abs() < 1e-5, "got {:?}", c);

        // Plains (temp=0.8, rainfall=0.4): adj_rain=0.32 => exact truncation matches Java (int)((1 - temp) * 255).
        let plains = sample_biome_colormap(&rgba, 256, 256, 0.8, 0.4);
        let expected_x = ((1.0 - 0.8_f32) * 255.0) as u32;
        let expected_y = ((1.0 - (0.4_f32 * 0.8_f32)) * 255.0) as u32;
        assert!((plains[0] - expected_x as f32 / 255.0).abs() < 1e-5);
        assert!((plains[1] - expected_y as f32 / 255.0).abs() < 1e-5);

        // Out-of-range inputs clamp cleanly to [0, 1].
        let hot_wet = sample_biome_colormap(&rgba, 256, 256, 2.0, 2.0);
        assert_eq!(hot_wet, [0.0, 0.0, 128.0 / 255.0]);
        let cold_dry = sample_biome_colormap(&rgba, 256, 256, -1.0, -1.0);
        assert_eq!(cold_dry, [1.0, 1.0, 128.0 / 255.0]);

        // Degenerate zero-dimension buffer does not panic.
        assert_eq!(sample_biome_colormap(&[], 0, 0, 0.5, 0.5), [1.0, 1.0, 1.0]);
    }

    fn build_test_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let opts = zip::write::SimpleFileOptions::default();
            for &(path, data) in entries {
                writer.start_file(path, opts).unwrap();
                writer.write_all(data).unwrap();
            }
            writer.finish().unwrap();
        }
        cursor.into_inner()
    }

    fn encode_solid_png(w: u32, h: u32, px: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(px));
        let mut cursor = std::io::Cursor::new(Vec::new());
        img.write_to(&mut cursor, image::ImageFormat::Png).unwrap();
        cursor.into_inner()
    }

    #[test]
    fn texture_mcmeta_parser_and_stack_loader_match_vanilla() {
        // 1. Direct parser cases (blur, clamp, mipmaps, BOM, defaults, rejections).
        let blur = parse_texture_mcmeta(br#"{"texture":{"blur":true}}"#).expect("blur");
        assert_eq!(
            blur,
            TextureMcmeta {
                blur: true,
                clamp: false,
                mipmaps: Vec::new(),
            }
        );

        let full = parse_texture_mcmeta(
            "\u{FEFF}{\"texture\":{\"blur\":true,\"clamp\":true,\"mipmaps\":[1,2,4]}}".as_bytes(),
        )
        .expect("full texture mcmeta");
        assert_eq!(
            full,
            TextureMcmeta {
                blur: true,
                clamp: true,
                mipmaps: vec![1, 2, 4],
            }
        );

        let defaults = parse_texture_mcmeta(br#"{"texture":{}}"#).expect("empty texture section");
        assert_eq!(defaults, TextureMcmeta::default());

        // Animation-only .mcmeta returns None for parse_texture_mcmeta.
        assert!(parse_texture_mcmeta(br#"{"animation":{"frametime":2}}"#).is_none());
        assert!(parse_texture_mcmeta(br#"{"texture":{"blur":"yes"}}"#).is_none());
        assert!(parse_texture_mcmeta(br#"{"texture":{"mipmaps":[{"bad":1}]}}"#).is_none());

        // 2. Stack non-inheritance & override semantics matching FallbackResourceManager.
        let png = encode_solid_png(4, 4, [255, 255, 255, 255]);
        let base_zip = build_test_zip(&[
            (VIGNETTE_TEXTURE_PATH, &png),
            (
                &format!("{VIGNETTE_TEXTURE_PATH}.mcmeta"),
                br#"{"texture":{"blur":true}}"#,
            ),
            (SHADOW_TEXTURE_PATH, &png),
            (
                &format!("{SHADOW_TEXTURE_PATH}.mcmeta"),
                br#"{"texture":{"clamp":true}}"#,
            ),
            (PUMPKINBLUR_TEXTURE_PATH, &png),
            (
                &format!("{PUMPKINBLUR_TEXTURE_PATH}.mcmeta"),
                br#"{"texture":{"blur":true}}"#,
            ),
        ]);
        // Overlay replaces vignette.png WITHOUT .mcmeta (must NOT inherit vanilla blur:true!)
        // and overrides shadow.png.mcmeta with blur:true, clamp:true!
        let overlay_zip = build_test_zip(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"Mcmeta Test"}}"#,
            ),
            (VIGNETTE_TEXTURE_PATH, &png),
            (
                &format!("{SHADOW_TEXTURE_PATH}.mcmeta"),
                br#"{"texture":{"blur":true,"clamp":true,"mipmaps":[1]}}"#,
            ),
        ]);

        let base = crate::resource_packs::ResourcePackSource::from_zip_bytes("base.jar", base_zip)
            .unwrap();
        let overlay =
            crate::resource_packs::ResourcePackSource::from_zip_bytes("overlay.zip", overlay_zip)
                .unwrap();
        let stack = ResourcePackStack::with_overlays(base, vec![overlay]);

        // vignette.png overridden without .mcmeta -> defaults to blur:false, clamp:false
        assert_eq!(
            load_texture_mcmeta_for(&stack, VIGNETTE_TEXTURE_PATH),
            TextureMcmeta::default()
        );
        // shadow.png paired with overlay's .mcmeta -> blur:true, clamp:true, mipmaps:[1]
        assert_eq!(
            load_texture_mcmeta_for(&stack, SHADOW_TEXTURE_PATH),
            TextureMcmeta {
                blur: true,
                clamp: true,
                mipmaps: vec![1],
            }
        );
        // pumpkinblur.png untouched -> keeps base blur:true
        assert_eq!(
            load_texture_mcmeta_for(&stack, PUMPKINBLUR_TEXTURE_PATH),
            TextureMcmeta {
                blur: true,
                clamp: false,
                mipmaps: Vec::new(),
            }
        );

        // 3. Real client.zip verification.
        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if jar_path.exists() {
            let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
            let misc = MiscHudTextures::load(&mut assets);
            assert!(misc.vignette_mcmeta.blur);
            assert!(!misc.vignette_mcmeta.clamp);
            assert!(misc.pumpkinblur_mcmeta.blur);
            assert!(!misc.pumpkinblur_mcmeta.clamp);
            assert!(!misc.shadow_mcmeta.blur);
            assert!(misc.shadow_mcmeta.clamp);
        }
    }

    #[test]
    fn compute_sga_char_widths_scans_alpha_columns_and_matches_real_client_zip() {
        // Synthetic 128x128 (8x8 per cell) font sheet:
        // - slot 'a' (97): opaque pixel at cx=1 (width = floor(0.5 + 2 * 1.0) + 1 = 3.0)
        // - slot 'b' (98): opaque pixel at cx=5 (width = floor(0.5 + 6 * 1.0) + 1 = 7.0)
        // - slot 'c' (99): completely transparent (width = floor(0.5 + 0) + 1 = 1.0)
        let mut rgba = vec![0u8; 128 * 128 * 4];
        let mut paint = |slot: usize, cx: usize, cy: usize| {
            let col = slot % 16;
            let row = slot / 16;
            let x = col * 8 + cx;
            let y = row * 8 + cy;
            let idx = (y * 128 + x) * 4;
            rgba[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
        };
        paint(b'a' as usize, 1, 3);
        paint(b'b' as usize, 5, 2);

        let tex = RgbaTexture {
            width: 128,
            height: 128,
            rgba,
        };
        let widths = compute_sga_char_widths(&tex);
        assert_eq!(widths[b' ' as usize], 4.0);
        assert_eq!(widths[b'a' as usize], 3.0);
        assert_eq!(widths[b'b' as usize], 7.0);
        assert_eq!(widths[b'c' as usize], 1.0);

        // Verify HD 256x256 scaling (16x16 per cell, scale = 0.5):
        // opaque pixel at cx=9 -> (0.5 + 10 * 0.5).floor() + 1 = 6.0.
        let mut hd_rgba = vec![0u8; 256 * 256 * 4];
        let col = (b'z' as usize) % 16;
        let row = (b'z' as usize) / 16;
        let idx = ((row * 16 + 4) * 256 + (col * 16 + 9)) * 4;
        hd_rgba[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
        let hd_widths = compute_sga_char_widths(&RgbaTexture {
            width: 256,
            height: 256,
            rgba: hd_rgba,
        });
        assert_eq!(hd_widths[b'z' as usize], 6.0);

        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if jar_path.exists() {
            let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
            let misc = MiscHudTextures::load(&mut assets);
            assert_eq!(misc.sga_glyph_advances[b' ' as usize], 4.0);
            for ch in b'a'..=b'z' {
                let w = misc.sga_glyph_advances[ch as usize];
                assert!(
                    (2.0..=9.0).contains(&w),
                    "vanilla SGA char '{}' width out of expected range: {w}",
                    ch as char
                );
            }
        }
    }

    #[test]
    fn unicode_pages_glyph_sizes_and_biome_colormaps_override_via_pack_stack() {
        let base_grass = encode_solid_png(4, 4, [50, 180, 60, 255]);
        let base_foliage = encode_solid_png(4, 4, [30, 140, 40, 255]);
        let overlay_grass = encode_solid_png(4, 4, [220, 20, 40, 255]);
        let page_00 = encode_solid_png(16, 16, [10, 20, 30, 255]);
        let page_04 = encode_solid_png(16, 16, [40, 50, 60, 255]);
        let page_4e_base = encode_solid_png(16, 16, [70, 80, 90, 255]);
        let page_4e_overlay = encode_solid_png(16, 16, [200, 150, 100, 255]);
        let page_fe_overlay = encode_solid_png(16, 16, [12, 34, 56, 255]);

        let mut base_glyphs = vec![0x15u8; 65_536];
        base_glyphs[0x0414] = 0x1A;
        let mut overlay_glyphs = vec![0x26u8; 65_536];
        overlay_glyphs[0x4E2D] = 0x0F;

        let base_zip = build_test_zip(&[
            (GRASS_COLORMAP_PATH, &base_grass),
            (FOLIAGE_COLORMAP_PATH, &base_foliage),
            (&unicode_page_path(0x00), &page_00),
            (&unicode_page_path(0x04), &page_04),
            (&unicode_page_path(0x4E), &page_4e_base),
            (GLYPH_SIZES_PATH, &base_glyphs),
        ]);
        let overlay_zip = build_test_zip(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"Unicode + Colormap Pack"}}"#,
            ),
            (GRASS_COLORMAP_PATH, &overlay_grass),
            (&unicode_page_path(0x4E), &page_4e_overlay),
            (&unicode_page_path(0xFE), &page_fe_overlay),
            (GLYPH_SIZES_PATH, &overlay_glyphs),
        ]);

        let base = crate::resource_packs::ResourcePackSource::from_zip_bytes("base.jar", base_zip)
            .unwrap();
        let overlay =
            crate::resource_packs::ResourcePackSource::from_zip_bytes("overlay.zip", overlay_zip)
                .unwrap();
        let stack = ResourcePackStack::with_overlays(base, vec![overlay]);

        // Biome colormaps: overlay wins for grass.png, base fallback wins for foliage.png.
        let colormaps = load_biome_colormaps_from_pack_stack(&stack);
        assert!(colormaps.missing_entries.is_empty());
        assert_eq!(&colormaps.grass.rgba[0..4], &[220, 20, 40, 255]);
        assert_eq!(&colormaps.foliage.rgba[0..4], &[30, 140, 40, 255]);

        // Unicode page loaders & glyph_sizes.bin across full 0x00..=0xFF range.
        let p00 = load_unicode_page(&stack, 0x00).expect("page 0x00");
        assert_eq!(&p00.rgba[0..4], &[10, 20, 30, 255]);
        let p4e = load_unicode_page(&stack, 0x4E).expect("page 0x4E");
        assert_eq!(&p4e.rgba[0..4], &[200, 150, 100, 255]);
        let pfe = load_unicode_page(&stack, 0xFE).expect("page 0xFE");
        assert_eq!(&pfe.rgba[0..4], &[12, 34, 56, 255]);
        assert!(load_unicode_page(&stack, 0x01).is_none());

        let all_pages = load_all_present_unicode_pages(&stack);
        assert_eq!(all_pages.len(), 4);
        assert!(all_pages.contains_key(&0x00));
        assert!(all_pages.contains_key(&0x04));
        assert!(all_pages.contains_key(&0x4E));
        assert!(all_pages.contains_key(&0xFE));

        let sizes = load_glyph_sizes(&stack);
        assert_eq!(sizes[0x4E2D], 0x0F);
        assert_eq!(sizes[0x0041], 0x26);

        let ufont = UnicodeFontAssets::load_from_pack_stack(&stack);
        assert!(ufont.missing_entries.is_empty());
        assert_eq!(ufont.page_count(), 4);
        assert!(ufont.has_page(0xFE));
        assert_eq!(&ufont.unicode_page_04.rgba[0..4], &[40, 50, 60, 255]);
        assert_eq!(&ufont.decode_page(0x4E).unwrap().rgba[0..4], &[200, 150, 100, 255]);
        assert_eq!(ufont.glyph_sizes_array()[0x4E2D], 0x0F);

        // Real vanilla client.zip ships 222 Unicode pages (Latin, Greek, Cyrillic, Arabic, CJK, ...).
        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if jar_path.exists() {
            let real_base =
                crate::resource_packs::ResourcePackSource::open_zip(jar_path).expect("open client");
            let real_stack = ResourcePackStack::new(real_base);
            let real_ufont = UnicodeFontAssets::load_from_pack_stack(&real_stack);
            assert_eq!(real_ufont.page_count(), 222);
            for page in [0x00u8, 0x03, 0x04, 0x06, 0x4E] {
                let decoded = load_unicode_page(&real_stack, page)
                    .unwrap_or_else(|| panic!("expected vanilla unicode page 0x{page:02x}"));
                assert_eq!((decoded.width, decoded.height), (256, 256));
            }
            let real_sizes = load_glyph_sizes(&real_stack);
            assert_ne!(real_sizes[b'A' as usize], 0);
        }
    }

    #[test]
    fn pass32_parse_splashes_filters_java_hash_125780783() {
        let forbidden = "This message will never appear on the splash screen, isn't that weird?";
        assert_eq!(java_string_hash_code(forbidden), 125_780_783);
        let src = format!("\u{FEFF}As seen on TV!\n  {forbidden}  \n\nAwesome!\n");
        let parsed = parse_splashes(&src);
        assert_eq!(parsed, vec!["As seen on TV!".to_string(), "Awesome!".to_string()]);
    }
}
