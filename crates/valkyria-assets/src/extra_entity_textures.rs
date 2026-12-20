//! Extended Minecraft 1.8.9 armor, paintings, map, enchantment glint, special
//! world/block-entity, and extra GUI texture loaders.
//!
//! Reads all 32 official vanilla 1.8.9 PNGs directly out of the user's `1.8.9.jar`
//! (or `client.zip`) via [`VanillaAssets`], with deterministic procedural fallbacks
//! when an entry is absent in synthetic test archives.

use std::collections::HashMap;
use std::path::Path;

use image::RgbaImage;

use crate::{AssetError, RgbaTexture, VanillaAssets};

/// All 12 vanilla 1.8.9 armor layer texture keys and their exact paths inside `1.8.9.jar`.
pub const ARMOR_TEXTURE_PATHS: [(&str, &str); 12] = [
    (
        "leather_layer_1",
        "assets/minecraft/textures/models/armor/leather_layer_1.png",
    ),
    (
        "leather_layer_2",
        "assets/minecraft/textures/models/armor/leather_layer_2.png",
    ),
    (
        "leather_layer_1_overlay",
        "assets/minecraft/textures/models/armor/leather_layer_1_overlay.png",
    ),
    (
        "leather_layer_2_overlay",
        "assets/minecraft/textures/models/armor/leather_layer_2_overlay.png",
    ),
    (
        "chainmail_layer_1",
        "assets/minecraft/textures/models/armor/chainmail_layer_1.png",
    ),
    (
        "chainmail_layer_2",
        "assets/minecraft/textures/models/armor/chainmail_layer_2.png",
    ),
    (
        "iron_layer_1",
        "assets/minecraft/textures/models/armor/iron_layer_1.png",
    ),
    (
        "iron_layer_2",
        "assets/minecraft/textures/models/armor/iron_layer_2.png",
    ),
    (
        "diamond_layer_1",
        "assets/minecraft/textures/models/armor/diamond_layer_1.png",
    ),
    (
        "diamond_layer_2",
        "assets/minecraft/textures/models/armor/diamond_layer_2.png",
    ),
    (
        "gold_layer_1",
        "assets/minecraft/textures/models/armor/gold_layer_1.png",
    ),
    (
        "gold_layer_2",
        "assets/minecraft/textures/models/armor/gold_layer_2.png",
    ),
];

/// All 12 vanilla 1.8.9 special world, painting, map, glint, block-entity, and world-border
/// texture keys and their exact paths inside `1.8.9.jar`.
pub const SPECIAL_WORLD_TEXTURE_PATHS: [(&str, &str); 12] = [
    (
        "paintings",
        "assets/minecraft/textures/painting/paintings_kristoffer_zetterstrand.png",
    ),
    (
        "enchanted_item_glint",
        "assets/minecraft/textures/misc/enchanted_item_glint.png",
    ),
    (
        "map_background",
        "assets/minecraft/textures/map/map_background.png",
    ),
    ("map_icons", "assets/minecraft/textures/map/map_icons.png"),
    (
        "beacon_beam",
        "assets/minecraft/textures/entity/beacon_beam.png",
    ),
    (
        "enchanting_table_book",
        "assets/minecraft/textures/entity/enchanting_table_book.png",
    ),
    (
        "banner_base",
        "assets/minecraft/textures/entity/banner_base.png",
    ),
    (
        "chest_normal_double",
        "assets/minecraft/textures/entity/chest/normal_double.png",
    ),
    (
        "chest_ender",
        "assets/minecraft/textures/entity/chest/ender.png",
    ),
    (
        "chest_trapped",
        "assets/minecraft/textures/entity/chest/trapped.png",
    ),
    (
        "chest_trapped_double",
        "assets/minecraft/textures/entity/chest/trapped_double.png",
    ),
    ("forcefield", "assets/minecraft/textures/misc/forcefield.png"),
];

/// All 8 extra vanilla 1.8.9 GUI texture keys and their exact paths inside `1.8.9.jar`.
pub const EXTRA_GUI_TEXTURE_PATHS: [(&str, &str); 8] = [
    ("book", "assets/minecraft/textures/gui/book.png"),
    (
        "villager",
        "assets/minecraft/textures/gui/container/villager.png",
    ),
    (
        "beacon",
        "assets/minecraft/textures/gui/container/beacon.png",
    ),
    ("horse", "assets/minecraft/textures/gui/container/horse.png"),
    (
        "achievement_background",
        "assets/minecraft/textures/gui/achievement/achievement_background.png",
    ),
    (
        "stats_icons",
        "assets/minecraft/textures/gui/container/stats_icons.png",
    ),
    (
        "resource_packs",
        "assets/minecraft/textures/gui/resource_packs.png",
    ),
    (
        "server_selection",
        "assets/minecraft/textures/gui/server_selection.png",
    ),
];

/// All 55 additional vanilla 1.8.9 entity skins, mob profession/color variants, eyes/armor
/// overlays, beams, and special entity textures inside `1.8.9.jar`.
pub const ENTITY_VARIANT_TEXTURE_PATHS: [(&str, &str); 55] = [
    (
        "armorstand_wood",
        "assets/minecraft/textures/entity/armorstand/wood.png",
    ),
    (
        "wither_skeleton",
        "assets/minecraft/textures/entity/skeleton/wither_skeleton.png",
    ),
    (
        "zombie_villager",
        "assets/minecraft/textures/entity/zombie/zombie_villager.png",
    ),
    (
        "villager_farmer",
        "assets/minecraft/textures/entity/villager/farmer.png",
    ),
    (
        "villager_librarian",
        "assets/minecraft/textures/entity/villager/librarian.png",
    ),
    (
        "villager_priest",
        "assets/minecraft/textures/entity/villager/priest.png",
    ),
    (
        "villager_smith",
        "assets/minecraft/textures/entity/villager/smith.png",
    ),
    (
        "villager_butcher",
        "assets/minecraft/textures/entity/villager/butcher.png",
    ),
    ("cat_black", "assets/minecraft/textures/entity/cat/black.png"),
    ("cat_red", "assets/minecraft/textures/entity/cat/red.png"),
    (
        "cat_siamese",
        "assets/minecraft/textures/entity/cat/siamese.png",
    ),
    (
        "rabbit_white",
        "assets/minecraft/textures/entity/rabbit/white.png",
    ),
    (
        "rabbit_black",
        "assets/minecraft/textures/entity/rabbit/black.png",
    ),
    (
        "rabbit_gold",
        "assets/minecraft/textures/entity/rabbit/gold.png",
    ),
    (
        "rabbit_salt",
        "assets/minecraft/textures/entity/rabbit/salt.png",
    ),
    (
        "rabbit_white_splotched",
        "assets/minecraft/textures/entity/rabbit/white_splotched.png",
    ),
    (
        "rabbit_toast",
        "assets/minecraft/textures/entity/rabbit/toast.png",
    ),
    (
        "rabbit_caerbannog",
        "assets/minecraft/textures/entity/rabbit/caerbannog.png",
    ),
    (
        "wolf_tame",
        "assets/minecraft/textures/entity/wolf/wolf_tame.png",
    ),
    (
        "wolf_angry",
        "assets/minecraft/textures/entity/wolf/wolf_angry.png",
    ),
    (
        "pig_saddle",
        "assets/minecraft/textures/entity/pig/pig_saddle.png",
    ),
    (
        "spider_eyes",
        "assets/minecraft/textures/entity/spider_eyes.png",
    ),
    (
        "enderman_eyes",
        "assets/minecraft/textures/entity/enderman/enderman_eyes.png",
    ),
    (
        "ghast_shooting",
        "assets/minecraft/textures/entity/ghast/ghast_shooting.png",
    ),
    (
        "guardian_elder",
        "assets/minecraft/textures/entity/guardian_elder.png",
    ),
    (
        "guardian_beam",
        "assets/minecraft/textures/entity/guardian_beam.png",
    ),
    (
        "wither_invulnerable",
        "assets/minecraft/textures/entity/wither/wither_invulnerable.png",
    ),
    (
        "wither_armor",
        "assets/minecraft/textures/entity/wither/wither_armor.png",
    ),
    (
        "endercrystal_beam",
        "assets/minecraft/textures/entity/endercrystal/endercrystal_beam.png",
    ),
    (
        "dragon_exploding",
        "assets/minecraft/textures/entity/enderdragon/dragon_exploding.png",
    ),
    (
        "horse_white",
        "assets/minecraft/textures/entity/horse/horse_white.png",
    ),
    (
        "horse_creamy",
        "assets/minecraft/textures/entity/horse/horse_creamy.png",
    ),
    (
        "horse_chestnut",
        "assets/minecraft/textures/entity/horse/horse_chestnut.png",
    ),
    (
        "horse_black",
        "assets/minecraft/textures/entity/horse/horse_black.png",
    ),
    (
        "horse_gray",
        "assets/minecraft/textures/entity/horse/horse_gray.png",
    ),
    (
        "horse_darkbrown",
        "assets/minecraft/textures/entity/horse/horse_darkbrown.png",
    ),
    (
        "horse_markings_white",
        "assets/minecraft/textures/entity/horse/horse_markings_white.png",
    ),
    (
        "horse_markings_whitefield",
        "assets/minecraft/textures/entity/horse/horse_markings_whitefield.png",
    ),
    (
        "horse_markings_whitedots",
        "assets/minecraft/textures/entity/horse/horse_markings_whitedots.png",
    ),
    (
        "horse_markings_blackdots",
        "assets/minecraft/textures/entity/horse/horse_markings_blackdots.png",
    ),
    (
        "donkey",
        "assets/minecraft/textures/entity/horse/donkey.png",
    ),
    ("mule", "assets/minecraft/textures/entity/horse/mule.png"),
    (
        "horse_zombie",
        "assets/minecraft/textures/entity/horse/horse_zombie.png",
    ),
    (
        "horse_skeleton",
        "assets/minecraft/textures/entity/horse/horse_skeleton.png",
    ),
    (
        "horse_armor_iron",
        "assets/minecraft/textures/entity/horse/armor/horse_armor_iron.png",
    ),
    (
        "horse_armor_gold",
        "assets/minecraft/textures/entity/horse/armor/horse_armor_gold.png",
    ),
    (
        "horse_armor_diamond",
        "assets/minecraft/textures/entity/horse/armor/horse_armor_diamond.png",
    ),
    ("lead_knot", "assets/minecraft/textures/entity/lead_knot.png"),
    ("alex", "assets/minecraft/textures/entity/alex.png"),
    (
        "chest_christmas",
        "assets/minecraft/textures/entity/chest/christmas.png",
    ),
    (
        "chest_christmas_double",
        "assets/minecraft/textures/entity/chest/christmas_double.png",
    ),
    (
        "end_portal",
        "assets/minecraft/textures/entity/end_portal.png",
    ),
    (
        "endercrystal",
        "assets/minecraft/textures/entity/endercrystal/endercrystal.png",
    ),
    (
        "dragon_eyes",
        "assets/minecraft/textures/entity/enderdragon/dragon_eyes.png",
    ),
    (
        "experience_orb",
        "assets/minecraft/textures/entity/experience_orb.png",
    ),
];

/// All 39 vanilla 1.8.9 `TileEntityBanner.EnumBannerPattern` pattern codes and their exact mask
/// PNG paths inside `assets/minecraft/textures/entity/banner/`.
pub const BANNER_PATTERN_PATHS: [(&str, &str); 39] = [
    ("b", "assets/minecraft/textures/entity/banner/base.png"),
    (
        "bl",
        "assets/minecraft/textures/entity/banner/square_bottom_left.png",
    ),
    (
        "br",
        "assets/minecraft/textures/entity/banner/square_bottom_right.png",
    ),
    (
        "tl",
        "assets/minecraft/textures/entity/banner/square_top_left.png",
    ),
    (
        "tr",
        "assets/minecraft/textures/entity/banner/square_top_right.png",
    ),
    (
        "bs",
        "assets/minecraft/textures/entity/banner/stripe_bottom.png",
    ),
    (
        "ts",
        "assets/minecraft/textures/entity/banner/stripe_top.png",
    ),
    (
        "ls",
        "assets/minecraft/textures/entity/banner/stripe_left.png",
    ),
    (
        "rs",
        "assets/minecraft/textures/entity/banner/stripe_right.png",
    ),
    (
        "cs",
        "assets/minecraft/textures/entity/banner/stripe_center.png",
    ),
    (
        "ms",
        "assets/minecraft/textures/entity/banner/stripe_middle.png",
    ),
    (
        "drs",
        "assets/minecraft/textures/entity/banner/stripe_downright.png",
    ),
    (
        "dls",
        "assets/minecraft/textures/entity/banner/stripe_downleft.png",
    ),
    (
        "ss",
        "assets/minecraft/textures/entity/banner/small_stripes.png",
    ),
    ("cr", "assets/minecraft/textures/entity/banner/cross.png"),
    (
        "sc",
        "assets/minecraft/textures/entity/banner/straight_cross.png",
    ),
    (
        "bt",
        "assets/minecraft/textures/entity/banner/triangle_bottom.png",
    ),
    (
        "tt",
        "assets/minecraft/textures/entity/banner/triangle_top.png",
    ),
    (
        "bts",
        "assets/minecraft/textures/entity/banner/triangles_bottom.png",
    ),
    (
        "tts",
        "assets/minecraft/textures/entity/banner/triangles_top.png",
    ),
    (
        "ld",
        "assets/minecraft/textures/entity/banner/diagonal_left.png",
    ),
    (
        "rd",
        "assets/minecraft/textures/entity/banner/diagonal_up_right.png",
    ),
    (
        "lud",
        "assets/minecraft/textures/entity/banner/diagonal_up_left.png",
    ),
    (
        "rud",
        "assets/minecraft/textures/entity/banner/diagonal_right.png",
    ),
    ("mc", "assets/minecraft/textures/entity/banner/circle.png"),
    ("mr", "assets/minecraft/textures/entity/banner/rhombus.png"),
    (
        "vh",
        "assets/minecraft/textures/entity/banner/half_vertical.png",
    ),
    (
        "hh",
        "assets/minecraft/textures/entity/banner/half_horizontal.png",
    ),
    (
        "vhr",
        "assets/minecraft/textures/entity/banner/half_vertical_right.png",
    ),
    (
        "hhb",
        "assets/minecraft/textures/entity/banner/half_horizontal_bottom.png",
    ),
    ("bo", "assets/minecraft/textures/entity/banner/border.png"),
    (
        "cbo",
        "assets/minecraft/textures/entity/banner/curly_border.png",
    ),
    ("cre", "assets/minecraft/textures/entity/banner/creeper.png"),
    (
        "gra",
        "assets/minecraft/textures/entity/banner/gradient.png",
    ),
    (
        "gru",
        "assets/minecraft/textures/entity/banner/gradient_up.png",
    ),
    ("bri", "assets/minecraft/textures/entity/banner/bricks.png"),
    ("sku", "assets/minecraft/textures/entity/banner/skull.png"),
    ("flo", "assets/minecraft/textures/entity/banner/flower.png"),
    ("moj", "assets/minecraft/textures/entity/banner/mojang.png"),
];

/// All 12 vanilla 1.8.9 biped armor layer textures from `assets/minecraft/textures/models/armor/`.
///
/// Layer 1 covers helmet, chestplate, and boots; layer 2 covers leggings. Leather additionally
/// ships `_overlay` textures for its undyed leather trim regions.
#[derive(Debug, Clone)]
pub struct ArmorTextures {
    pub leather_layer_1: RgbaTexture,
    pub leather_layer_2: RgbaTexture,
    pub leather_layer_1_overlay: RgbaTexture,
    pub leather_layer_2_overlay: RgbaTexture,
    pub chainmail_layer_1: RgbaTexture,
    pub chainmail_layer_2: RgbaTexture,
    pub iron_layer_1: RgbaTexture,
    pub iron_layer_2: RgbaTexture,
    pub diamond_layer_1: RgbaTexture,
    pub diamond_layer_2: RgbaTexture,
    pub gold_layer_1: RgbaTexture,
    pub gold_layer_2: RgbaTexture,
    /// Keys that were absent or unreadable in the archive and received fallback textures.
    pub missing_entries: Vec<String>,
}

impl ArmorTextures {
    /// Load all 12 vanilla 1.8.9 armor PNGs from `assets`, generating deterministic
    /// 64×32 fallback textures if an entry is missing in a synthetic test archive.
    pub fn load(assets: &mut VanillaAssets) -> Self {
        let mut missing_entries = Vec::new();
        let mut load = |key: &str, path: &str, tint: [u8; 4]| -> RgbaTexture {
            load_texture_or_fallback(assets, key, path, 64, 32, tint, &mut missing_entries)
        };

        Self {
            leather_layer_1: load(
                "leather_layer_1",
                "assets/minecraft/textures/models/armor/leather_layer_1.png",
                [160, 101, 64, 255],
            ),
            leather_layer_2: load(
                "leather_layer_2",
                "assets/minecraft/textures/models/armor/leather_layer_2.png",
                [160, 101, 64, 255],
            ),
            leather_layer_1_overlay: load(
                "leather_layer_1_overlay",
                "assets/minecraft/textures/models/armor/leather_layer_1_overlay.png",
                [128, 86, 56, 255],
            ),
            leather_layer_2_overlay: load(
                "leather_layer_2_overlay",
                "assets/minecraft/textures/models/armor/leather_layer_2_overlay.png",
                [128, 86, 56, 255],
            ),
            chainmail_layer_1: load(
                "chainmail_layer_1",
                "assets/minecraft/textures/models/armor/chainmail_layer_1.png",
                [150, 154, 160, 255],
            ),
            chainmail_layer_2: load(
                "chainmail_layer_2",
                "assets/minecraft/textures/models/armor/chainmail_layer_2.png",
                [150, 154, 160, 255],
            ),
            iron_layer_1: load(
                "iron_layer_1",
                "assets/minecraft/textures/models/armor/iron_layer_1.png",
                [214, 214, 214, 255],
            ),
            iron_layer_2: load(
                "iron_layer_2",
                "assets/minecraft/textures/models/armor/iron_layer_2.png",
                [214, 214, 214, 255],
            ),
            diamond_layer_1: load(
                "diamond_layer_1",
                "assets/minecraft/textures/models/armor/diamond_layer_1.png",
                [74, 237, 217, 255],
            ),
            diamond_layer_2: load(
                "diamond_layer_2",
                "assets/minecraft/textures/models/armor/diamond_layer_2.png",
                [74, 237, 217, 255],
            ),
            gold_layer_1: load(
                "gold_layer_1",
                "assets/minecraft/textures/models/armor/gold_layer_1.png",
                [242, 214, 62, 255],
            ),
            gold_layer_2: load(
                "gold_layer_2",
                "assets/minecraft/textures/models/armor/gold_layer_2.png",
                [242, 214, 62, 255],
            ),
            missing_entries,
        }
    }

    /// Look up an armor layer texture matching vanilla 1.8.9 `LayerArmorBase.getArmorResource`.
    ///
    /// - `tier_name`: `"leather"` (or `"cloth"`), `"chainmail"` (or `"chain"`), `"iron"`,
    ///   `"diamond"`, or `"gold"` (or `"golden"`), matched ASCII case-insensitively.
    /// - `layer`: `1` (helmet / chestplate / boots) or `2` (leggings).
    /// - `is_overlay`: `true` selects the undyed trim overlay texture (present only for leather).
    pub fn get(&self, tier_name: &str, layer: u8, is_overlay: bool) -> Option<&RgbaTexture> {
        let tier = tier_name.to_ascii_lowercase();
        match (tier.as_str(), layer, is_overlay) {
            ("leather" | "cloth", 1, false) => Some(&self.leather_layer_1),
            ("leather" | "cloth", 2, false) => Some(&self.leather_layer_2),
            ("leather" | "cloth", 1, true) => Some(&self.leather_layer_1_overlay),
            ("leather" | "cloth", 2, true) => Some(&self.leather_layer_2_overlay),
            ("chainmail" | "chain", 1, false) => Some(&self.chainmail_layer_1),
            ("chainmail" | "chain", 2, false) => Some(&self.chainmail_layer_2),
            ("iron", 1, false) => Some(&self.iron_layer_1),
            ("iron", 2, false) => Some(&self.iron_layer_2),
            ("diamond", 1, false) => Some(&self.diamond_layer_1),
            ("diamond", 2, false) => Some(&self.diamond_layer_2),
            ("gold" | "golden", 1, false) => Some(&self.gold_layer_1),
            ("gold" | "golden", 2, false) => Some(&self.gold_layer_2),
            _ => None,
        }
    }

    /// Map a vanilla 1.8.9 `LayerArmorBase` armor slot index (`1` = boots, `2` = leggings,
    /// `3` = chestplate, `4` = helmet) to its armor layer number (`2` for leggings, `1` otherwise).
    pub const fn layer_for_slot(armor_slot: u8) -> u8 {
        if armor_slot == 2 { 2 } else { 1 }
    }

    /// Iterate over all 12 `(key, texture)` pairs in canonical order.
    pub fn iter(&self) -> [(&'static str, &RgbaTexture); 12] {
        [
            ("leather_layer_1", &self.leather_layer_1),
            ("leather_layer_2", &self.leather_layer_2),
            ("leather_layer_1_overlay", &self.leather_layer_1_overlay),
            ("leather_layer_2_overlay", &self.leather_layer_2_overlay),
            ("chainmail_layer_1", &self.chainmail_layer_1),
            ("chainmail_layer_2", &self.chainmail_layer_2),
            ("iron_layer_1", &self.iron_layer_1),
            ("iron_layer_2", &self.iron_layer_2),
            ("diamond_layer_1", &self.diamond_layer_1),
            ("diamond_layer_2", &self.diamond_layer_2),
            ("gold_layer_1", &self.gold_layer_1),
            ("gold_layer_2", &self.gold_layer_2),
        ]
    }

    /// Return all 12 armor texture keys sorted alphabetically.
    pub fn list_names(&self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = ARMOR_TEXTURE_PATHS.iter().map(|&(k, _)| k).collect();
        names.sort_unstable();
        names
    }

    /// Number of armor textures stored in this struct (`12`).
    pub const fn len(&self) -> usize {
        ARMOR_TEXTURE_PATHS.len()
    }

    /// Always `false` since all 12 slots are populated (from archive or fallback).
    pub const fn is_empty(&self) -> bool {
        false
    }
}

/// Special vanilla 1.8.9 world, painting, map, enchantment glint, block-entity,
/// and world-border textures loaded directly from `1.8.9.jar`.
#[derive(Debug, Clone)]
pub struct SpecialWorldTextures {
    pub paintings: RgbaTexture,
    pub enchanted_item_glint: RgbaTexture,
    pub map_background: RgbaTexture,
    pub map_icons: RgbaTexture,
    pub beacon_beam: RgbaTexture,
    pub enchanting_table_book: RgbaTexture,
    pub banner_base: RgbaTexture,
    pub chest_normal_double: RgbaTexture,
    pub chest_ender: RgbaTexture,
    pub chest_trapped: RgbaTexture,
    pub chest_trapped_double: RgbaTexture,
    pub forcefield: RgbaTexture,
    /// Keys that were absent or unreadable in the archive and received fallback textures.
    pub missing_entries: Vec<String>,
}

impl SpecialWorldTextures {
    /// Load all 12 special world/entity/misc textures from `assets`, falling back gracefully
    /// if an entry is missing in a synthetic test archive.
    pub fn load(assets: &mut VanillaAssets) -> Self {
        let mut missing_entries = Vec::new();
        let mut load = |key: &str, path: &str, w: u32, h: u32, tint: [u8; 4]| -> RgbaTexture {
            load_texture_or_fallback(assets, key, path, w, h, tint, &mut missing_entries)
        };

        Self {
            paintings: load(
                "paintings",
                "assets/minecraft/textures/painting/paintings_kristoffer_zetterstrand.png",
                256,
                256,
                [186, 134, 84, 255],
            ),
            enchanted_item_glint: load(
                "enchanted_item_glint",
                "assets/minecraft/textures/misc/enchanted_item_glint.png",
                64,
                64,
                [152, 80, 240, 255],
            ),
            map_background: load(
                "map_background",
                "assets/minecraft/textures/map/map_background.png",
                64,
                64,
                [214, 192, 148, 255],
            ),
            map_icons: load(
                "map_icons",
                "assets/minecraft/textures/map/map_icons.png",
                32,
                32,
                [240, 240, 240, 255],
            ),
            beacon_beam: load(
                "beacon_beam",
                "assets/minecraft/textures/entity/beacon_beam.png",
                16,
                16,
                [245, 252, 255, 255],
            ),
            enchanting_table_book: load(
                "enchanting_table_book",
                "assets/minecraft/textures/entity/enchanting_table_book.png",
                64,
                32,
                [172, 46, 46, 255],
            ),
            banner_base: load(
                "banner_base",
                "assets/minecraft/textures/entity/banner_base.png",
                64,
                64,
                [230, 224, 212, 255],
            ),
            chest_normal_double: load(
                "chest_normal_double",
                "assets/minecraft/textures/entity/chest/normal_double.png",
                128,
                64,
                [172, 120, 48, 255],
            ),
            chest_ender: load(
                "chest_ender",
                "assets/minecraft/textures/entity/chest/ender.png",
                64,
                64,
                [38, 62, 68, 255],
            ),
            chest_trapped: load(
                "chest_trapped",
                "assets/minecraft/textures/entity/chest/trapped.png",
                64,
                64,
                [182, 108, 44, 255],
            ),
            chest_trapped_double: load(
                "chest_trapped_double",
                "assets/minecraft/textures/entity/chest/trapped_double.png",
                128,
                64,
                [182, 108, 44, 255],
            ),
            forcefield: load(
                "forcefield",
                "assets/minecraft/textures/misc/forcefield.png",
                16,
                16,
                [80, 180, 255, 255],
            ),
            missing_entries,
        }
    }

    /// Look up a special world texture by its canonical key (e.g. `"paintings"`, `"forcefield"`).
    pub fn get(&self, name: &str) -> Option<&RgbaTexture> {
        match name {
            "paintings" => Some(&self.paintings),
            "enchanted_item_glint" => Some(&self.enchanted_item_glint),
            "map_background" => Some(&self.map_background),
            "map_icons" => Some(&self.map_icons),
            "beacon_beam" => Some(&self.beacon_beam),
            "enchanting_table_book" => Some(&self.enchanting_table_book),
            "banner_base" => Some(&self.banner_base),
            "chest_normal_double" => Some(&self.chest_normal_double),
            "chest_ender" => Some(&self.chest_ender),
            "chest_trapped" => Some(&self.chest_trapped),
            "chest_trapped_double" => Some(&self.chest_trapped_double),
            "forcefield" => Some(&self.forcefield),
            _ => None,
        }
    }

    /// Compute normalized `(u0, v0, u1, v1)` UVs inside the 256×256 vanilla
    /// `paintings_kristoffer_zetterstrand.png` sheet for a painting motif defined by
    /// `(offset_x_px, offset_y_px, width_px, height_px)` (matching `EntityPainting.EnumArt`).
    pub fn painting_uv(
        offset_x_px: u32,
        offset_y_px: u32,
        width_px: u32,
        height_px: u32,
    ) -> (f32, f32, f32, f32) {
        const SHEET: f32 = 256.0;
        let u0 = (offset_x_px.min(256) as f32) / SHEET;
        let v0 = (offset_y_px.min(256) as f32) / SHEET;
        let u1 = (offset_x_px.saturating_add(width_px).min(256) as f32) / SHEET;
        let v1 = (offset_y_px.saturating_add(height_px).min(256) as f32) / SHEET;
        (u0, v0, u1, v1)
    }

    /// Compute normalized `(u0, v0, u1, v1)` UVs inside the 32×32 vanilla `map_icons.png`
    /// 4×4 sprite grid (`icon_type % 16`, matching `MapItemRenderer`).
    pub fn map_icon_uv(icon_type: u8) -> (f32, f32, f32, f32) {
        let idx = icon_type % 16;
        let col = (idx % 4) as f32;
        let row = (idx / 4) as f32;
        (col * 0.25, row * 0.25, (col + 1.0) * 0.25, (row + 1.0) * 0.25)
    }

    /// Iterate over all 12 `(key, texture)` pairs in canonical order.
    pub fn iter(&self) -> [(&'static str, &RgbaTexture); 12] {
        [
            ("paintings", &self.paintings),
            ("enchanted_item_glint", &self.enchanted_item_glint),
            ("map_background", &self.map_background),
            ("map_icons", &self.map_icons),
            ("beacon_beam", &self.beacon_beam),
            ("enchanting_table_book", &self.enchanting_table_book),
            ("banner_base", &self.banner_base),
            ("chest_normal_double", &self.chest_normal_double),
            ("chest_ender", &self.chest_ender),
            ("chest_trapped", &self.chest_trapped),
            ("chest_trapped_double", &self.chest_trapped_double),
            ("forcefield", &self.forcefield),
        ]
    }

    /// Return all 12 special world texture keys sorted alphabetically.
    pub fn list_names(&self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = SPECIAL_WORLD_TEXTURE_PATHS
            .iter()
            .map(|&(k, _)| k)
            .collect();
        names.sort_unstable();
        names
    }

    /// Number of special world textures stored in this struct (`12`).
    pub const fn len(&self) -> usize {
        SPECIAL_WORLD_TEXTURE_PATHS.len()
    }

    /// Always `false` since all 12 slots are populated (from archive or fallback).
    pub const fn is_empty(&self) -> bool {
        false
    }
}

/// Extra vanilla 1.8.9 GUI textures (books, villager trading, beacon, horse inventory,
/// achievements, statistics icons, resource packs, and server selection).
#[derive(Debug, Clone)]
pub struct ExtraGuiTextures {
    pub book: RgbaTexture,
    pub villager: RgbaTexture,
    pub beacon: RgbaTexture,
    pub horse: RgbaTexture,
    pub achievement_background: RgbaTexture,
    pub stats_icons: RgbaTexture,
    pub resource_packs: RgbaTexture,
    pub server_selection: RgbaTexture,
    /// Keys that were absent or unreadable in the archive and received fallback textures.
    pub missing_entries: Vec<String>,
}

impl ExtraGuiTextures {
    /// Load all 8 extra GUI textures from `assets`, falling back gracefully if an entry is
    /// missing in a synthetic test archive.
    pub fn load(assets: &mut VanillaAssets) -> Self {
        let mut missing_entries = Vec::new();
        let mut load = |key: &str, path: &str, w: u32, h: u32, tint: [u8; 4]| -> RgbaTexture {
            load_texture_or_fallback(assets, key, path, w, h, tint, &mut missing_entries)
        };

        Self {
            book: load(
                "book",
                "assets/minecraft/textures/gui/book.png",
                256,
                256,
                [232, 218, 186, 255],
            ),
            villager: load(
                "villager",
                "assets/minecraft/textures/gui/container/villager.png",
                256,
                256,
                [198, 198, 198, 255],
            ),
            beacon: load(
                "beacon",
                "assets/minecraft/textures/gui/container/beacon.png",
                256,
                256,
                [188, 206, 212, 255],
            ),
            horse: load(
                "horse",
                "assets/minecraft/textures/gui/container/horse.png",
                256,
                256,
                [198, 198, 198, 255],
            ),
            achievement_background: load(
                "achievement_background",
                "assets/minecraft/textures/gui/achievement/achievement_background.png",
                256,
                256,
                [142, 134, 126, 255],
            ),
            stats_icons: load(
                "stats_icons",
                "assets/minecraft/textures/gui/container/stats_icons.png",
                128,
                128,
                [210, 210, 210, 255],
            ),
            resource_packs: load(
                "resource_packs",
                "assets/minecraft/textures/gui/resource_packs.png",
                256,
                256,
                [216, 216, 216, 255],
            ),
            server_selection: load(
                "server_selection",
                "assets/minecraft/textures/gui/server_selection.png",
                256,
                256,
                [216, 216, 216, 255],
            ),
            missing_entries,
        }
    }

    /// Look up an extra GUI texture by its canonical key (e.g. `"book"`, `"stats_icons"`).
    pub fn get(&self, name: &str) -> Option<&RgbaTexture> {
        match name {
            "book" => Some(&self.book),
            "villager" => Some(&self.villager),
            "beacon" => Some(&self.beacon),
            "horse" => Some(&self.horse),
            "achievement_background" => Some(&self.achievement_background),
            "stats_icons" => Some(&self.stats_icons),
            "resource_packs" => Some(&self.resource_packs),
            "server_selection" => Some(&self.server_selection),
            _ => None,
        }
    }

    /// Iterate over all 8 `(key, texture)` pairs in canonical order.
    pub fn iter(&self) -> [(&'static str, &RgbaTexture); 8] {
        [
            ("book", &self.book),
            ("villager", &self.villager),
            ("beacon", &self.beacon),
            ("horse", &self.horse),
            ("achievement_background", &self.achievement_background),
            ("stats_icons", &self.stats_icons),
            ("resource_packs", &self.resource_packs),
            ("server_selection", &self.server_selection),
        ]
    }

    /// Return all 8 extra GUI texture keys sorted alphabetically.
    pub fn list_names(&self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = EXTRA_GUI_TEXTURE_PATHS
            .iter()
            .map(|&(k, _)| k)
            .collect();
        names.sort_unstable();
        names
    }

    /// Number of extra GUI textures stored in this struct (`8`).
    pub const fn len(&self) -> usize {
        EXTRA_GUI_TEXTURE_PATHS.len()
    }

    /// Always `false` since all 8 slots are populated (from archive or fallback).
    pub const fn is_empty(&self) -> bool {
        false
    }
}

/// Additional vanilla 1.8.9 entity skins, mob variants, emissive eyes, saddles, beams,
/// horse coats/markings/armor, and special entity textures loaded directly from `1.8.9.jar`.
#[derive(Debug, Clone)]
pub struct EntityVariantTextures {
    pub textures: HashMap<String, RgbaTexture>,
    /// Keys that were absent or unreadable in the archive and received vanilla's missing texture.
    pub missing_entries: Vec<String>,
}

impl EntityVariantTextures {
    /// Load all 55 entity variant/overlay PNGs from `assets`, falling back to vanilla's
    /// canonical 16×16 magenta/black missing texture if an entry is absent.
    pub fn load(assets: &mut VanillaAssets) -> Self {
        let mut missing_entries = Vec::new();
        let mut textures = HashMap::with_capacity(ENTITY_VARIANT_TEXTURE_PATHS.len());
        for &(key, path) in &ENTITY_VARIANT_TEXTURE_PATHS {
            let tex = load_texture_or_fallback(
                assets,
                key,
                path,
                16,
                16,
                [248, 0, 248, 255],
                &mut missing_entries,
            );
            textures.insert(key.to_owned(), tex);
        }
        Self {
            textures,
            missing_entries,
        }
    }

    /// Look up an entity variant/overlay texture by canonical key (e.g. `"wither_skeleton"`,
    /// `"villager_farmer"`, `"horse_armor_diamond"`, `"lead_knot"`).
    pub fn get(&self, name: &str) -> Option<&RgbaTexture> {
        self.textures.get(name)
    }

    /// Return all 55 entity variant texture keys sorted alphabetically.
    pub fn list_names(&self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = ENTITY_VARIANT_TEXTURE_PATHS
            .iter()
            .map(|&(k, _)| k)
            .collect();
        names.sort_unstable();
        names
    }

    /// Number of entity variant textures stored in this struct (`55`).
    pub const fn len(&self) -> usize {
        ENTITY_VARIANT_TEXTURE_PATHS.len()
    }

    /// Always `false` since all 55 slots are populated (from archive or missing texture).
    pub const fn is_empty(&self) -> bool {
        false
    }
}

fn load_banner_patterns_with_missing(
    assets: &mut VanillaAssets,
) -> (HashMap<String, RgbaImage>, Vec<String>) {
    let mut patterns = HashMap::with_capacity(BANNER_PATTERN_PATHS.len());
    let mut missing = Vec::new();
    for &(code, path) in &BANNER_PATTERN_PATHS {
        match assets
            .read_bytes(path)
            .and_then(|bytes| Ok(image::load_from_memory(&bytes)?.to_rgba8()))
        {
            Ok(img) if img.width() > 0 && img.height() > 0 => {
                patterns.insert(code.to_owned(), img);
            }
            _ => {
                missing.push(format!("banner_{code}"));
            }
        }
    }
    (patterns, missing)
}

/// Complete bundle of all armor, special world/entity/misc, extra GUI, entity variant/overlay,
/// and banner pattern textures loaded from a Minecraft 1.8.9 archive.
#[derive(Debug, Clone)]
pub struct ExtraEntityAssetBundle {
    pub armor: ArmorTextures,
    pub special_world: SpecialWorldTextures,
    pub extra_gui: ExtraGuiTextures,
    pub entity_variants: EntityVariantTextures,
    /// All 39 vanilla 1.8.9 banner pattern masks keyed by pattern code (`"b"`, `"bs"`, `"cre"`, `"moj"`, etc.).
    pub banner_patterns: HashMap<String, RgbaImage>,
    /// Banner pattern keys (`banner_<code>`) that were absent or unreadable in the archive.
    pub missing_banner_patterns: Vec<String>,
}

impl ExtraEntityAssetBundle {
    /// Total number of textures in this bundle (`12 + 12 + 8 + 55 + 39 = 126`).
    pub const fn total_texture_count(&self) -> usize {
        self.armor.len()
            + self.special_world.len()
            + self.extra_gui.len()
            + self.entity_variants.len()
            + BANNER_PATTERN_PATHS.len()
    }

    /// Look up a loaded banner pattern mask by its vanilla 1.8.9 code (e.g. `"bs"`, `"cre"`, `"moj"`).
    pub fn get_banner_pattern(&self, code: &str) -> Option<&RgbaImage> {
        self.banner_patterns.get(code)
    }

    /// Number of entries that fell back or were missing because they were absent or unreadable
    /// in the archive.
    pub fn missing_count(&self) -> usize {
        self.armor.missing_entries.len()
            + self.special_world.missing_entries.len()
            + self.extra_gui.missing_entries.len()
            + self.entity_variants.missing_entries.len()
            + self.missing_banner_patterns.len()
    }

    /// Returns `true` when every single one of the 126 textures was decoded directly from the archive.
    pub fn all_loaded_from_archive(&self) -> bool {
        self.missing_count() == 0
    }

    /// Collect all missing entry keys across armor, special world, extra GUI, entity variants,
    /// and banner patterns.
    pub fn missing_entries(&self) -> Vec<&str> {
        let mut out = Vec::with_capacity(self.missing_count());
        out.extend(self.armor.missing_entries.iter().map(String::as_str));
        out.extend(
            self.special_world
                .missing_entries
                .iter()
                .map(String::as_str),
        );
        out.extend(self.extra_gui.missing_entries.iter().map(String::as_str));
        out.extend(
            self.entity_variants
                .missing_entries
                .iter()
                .map(String::as_str),
        );
        out.extend(self.missing_banner_patterns.iter().map(String::as_str));
        out
    }

    /// Verify that all 126 textures loaded directly from the archive without fallbacks.
    pub fn verify_all_present(&self) -> Result<(), AssetError> {
        let missing = self.missing_entries();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(AssetError::Missing(missing.join(", ")))
        }
    }
}

/// Open `archive_path` (`1.8.9.jar` / `client.zip`) and load all armor, special world,
/// extra GUI, entity variant/overlay, and banner pattern textures into an
/// [`ExtraEntityAssetBundle`].
///
/// Missing entries inside synthetic test archives receive vanilla's canonical 16×16 magenta/black
/// missing texture recorded in each sub-struct's `missing_entries` list.
pub fn load_extra_entity_assets(
    archive_path: impl AsRef<Path>,
) -> Result<ExtraEntityAssetBundle, AssetError> {
    let mut assets = VanillaAssets::open(archive_path)?;
    Ok(load_extra_entity_assets_from_archive(&mut assets))
}

/// Load all armor, special world, extra GUI, entity variant/overlay, and banner pattern textures
/// from an already-open [`VanillaAssets`] archive.
pub fn load_extra_entity_assets_from_archive(
    assets: &mut VanillaAssets,
) -> ExtraEntityAssetBundle {
    let armor = ArmorTextures::load(assets);
    let special_world = SpecialWorldTextures::load(assets);
    let extra_gui = ExtraGuiTextures::load(assets);
    let entity_variants = EntityVariantTextures::load(assets);
    let (banner_patterns, missing_banner_patterns) = load_banner_patterns_with_missing(assets);
    ExtraEntityAssetBundle {
        armor,
        special_world,
        extra_gui,
        entity_variants,
        banner_patterns,
        missing_banner_patterns,
    }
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

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::Path;

    use super::*;

    const CLIENT_ZIP_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip");

    fn assert_exact_texture(label: &str, tex: &RgbaTexture, expected_dims: (u32, u32)) {
        assert_eq!(
            (tex.width, tex.height),
            expected_dims,
            "texture '{label}' dimensions mismatch"
        );
        assert_eq!(
            tex.rgba.len(),
            (tex.width * tex.height * 4) as usize,
            "texture '{label}' RGBA byte length mismatch"
        );
        assert!(
            tex.rgba.iter().any(|&b| b != 0),
            "texture '{label}' must contain non-zero pixel data"
        );
    }

    #[test]
    fn loads_all_32_vanilla_189_textures_from_real_client_zip() {
        if !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip")).try_exists().unwrap() {
            eprintln!("Skipping game integration test: supply client.zip at the workspace root.");
            return;
        }
        let jar_path = Path::new(CLIENT_ZIP_PATH);
        assert!(
            jar_path.exists(),
            "official Minecraft 1.8.9 client.zip not found at {CLIENT_ZIP_PATH}"
        );

        let bundle = load_extra_entity_assets(jar_path).expect("load_extra_entity_assets");
        assert_eq!(bundle.total_texture_count(), 126);
        assert_eq!(bundle.missing_count(), 0);
        assert!(bundle.all_loaded_from_archive());
        assert!(bundle.missing_entries().is_empty());
        bundle
            .verify_all_present()
            .expect("all 126 PNGs must exist in official 1.8.9 client.zip");

        // 1. All 12 armor textures must be exact 64x32 vanilla dimensions.
        assert_eq!(bundle.armor.len(), 12);
        assert!(!bundle.armor.is_empty());
        assert!(bundle.armor.missing_entries.is_empty());
        for (key, tex) in bundle.armor.iter() {
            assert_exact_texture(key, tex, (64, 32));
        }

        // Verify armor lookup helper across all tiers, layers, aliases, and overlays.
        for tier in ["leather", "chainmail", "iron", "diamond", "gold"] {
            for layer in [1u8, 2u8] {
                let tex = bundle
                    .armor
                    .get(tier, layer, false)
                    .unwrap_or_else(|| panic!("missing armor texture {tier} layer {layer}"));
                assert_exact_texture(&format!("{tier}_layer_{layer}"), tex, (64, 32));
            }
        }
        assert!(bundle.armor.get("LEATHER", 1, true).is_some());
        assert!(bundle.armor.get("cloth", 2, true).is_some());
        assert!(bundle.armor.get("chain", 1, false).is_some());
        assert!(bundle.armor.get("golden", 2, false).is_some());
        assert!(bundle.armor.get("iron", 1, true).is_none());
        assert!(bundle.armor.get("diamond", 2, true).is_none());
        assert!(bundle.armor.get("diamond", 0, false).is_none());
        assert!(bundle.armor.get("diamond", 3, false).is_none());
        assert!(bundle.armor.get("netherite", 1, false).is_none());

        assert_eq!(ArmorTextures::layer_for_slot(1), 1);
        assert_eq!(ArmorTextures::layer_for_slot(2), 2);
        assert_eq!(ArmorTextures::layer_for_slot(3), 1);
        assert_eq!(ArmorTextures::layer_for_slot(4), 1);

        let armor_names = bundle.armor.list_names();
        assert_eq!(armor_names.len(), 12);
        assert!(armor_names.windows(2).all(|w| w[0] <= w[1]));

        // 2. All 12 special world textures with exact 1.8.9 pixel dimensions.
        assert_eq!(bundle.special_world.len(), 12);
        assert!(!bundle.special_world.is_empty());
        assert!(bundle.special_world.missing_entries.is_empty());

        let expected_special: [(&str, (u32, u32)); 12] = [
            ("paintings", (256, 256)),
            ("enchanted_item_glint", (64, 64)),
            ("map_background", (64, 64)),
            ("map_icons", (32, 32)),
            ("beacon_beam", (16, 16)),
            ("enchanting_table_book", (64, 32)),
            ("banner_base", (64, 64)),
            ("chest_normal_double", (128, 64)),
            ("chest_ender", (64, 64)),
            ("chest_trapped", (64, 64)),
            ("chest_trapped_double", (128, 64)),
            ("forcefield", (16, 16)),
        ];
        for (key, dims) in expected_special {
            let tex = bundle
                .special_world
                .get(key)
                .unwrap_or_else(|| panic!("missing special world texture '{key}'"));
            assert_exact_texture(key, tex, dims);
        }
        assert!(bundle.special_world.get("nonexistent").is_none());

        let special_names = bundle.special_world.list_names();
        assert_eq!(special_names.len(), 12);
        assert!(special_names.windows(2).all(|w| w[0] <= w[1]));

        // 3. All 8 extra GUI textures with exact 1.8.9 pixel dimensions.
        assert_eq!(bundle.extra_gui.len(), 8);
        assert!(!bundle.extra_gui.is_empty());
        assert!(bundle.extra_gui.missing_entries.is_empty());

        let expected_gui: [(&str, (u32, u32)); 8] = [
            ("book", (256, 256)),
            ("villager", (256, 256)),
            ("beacon", (256, 256)),
            ("horse", (256, 256)),
            ("achievement_background", (256, 256)),
            ("stats_icons", (128, 128)),
            ("resource_packs", (256, 256)),
            ("server_selection", (256, 256)),
        ];
        for (key, dims) in expected_gui {
            let tex = bundle
                .extra_gui
                .get(key)
                .unwrap_or_else(|| panic!("missing extra GUI texture '{key}'"));
            assert_exact_texture(key, tex, dims);
        }
        assert!(bundle.extra_gui.get("nonexistent").is_none());

        let gui_names = bundle.extra_gui.list_names();
        assert_eq!(gui_names.len(), 8);
        assert!(gui_names.windows(2).all(|w| w[0] <= w[1]));

        // 4. All 55 entity variant/overlay textures must load cleanly with zero fallbacks.
        assert_eq!(bundle.entity_variants.len(), 55);
        assert!(!bundle.entity_variants.is_empty());
        assert!(bundle.entity_variants.missing_entries.is_empty());
        for &(key, _) in &ENTITY_VARIANT_TEXTURE_PATHS {
            let tex = bundle
                .entity_variants
                .get(key)
                .unwrap_or_else(|| panic!("missing entity variant texture '{key}'"));
            assert!(tex.width > 0 && tex.height > 0);
            assert_eq!(tex.rgba.len(), (tex.width * tex.height * 4) as usize);
            assert!(tex.rgba.iter().any(|&b| b != 0));
        }

        // 5. All 39 banner pattern masks must load cleanly keyed by exact vanilla pattern code.
        assert_eq!(bundle.banner_patterns.len(), 39);
        assert!(bundle.missing_banner_patterns.is_empty());
        for &(code, _) in &BANNER_PATTERN_PATHS {
            let img = bundle
                .get_banner_pattern(code)
                .unwrap_or_else(|| panic!("missing banner pattern '{code}'"));
            assert_eq!((img.width(), img.height()), (64, 64));
        }
        assert!(bundle.get_banner_pattern("bs").is_some());
        assert!(bundle.get_banner_pattern("ts").is_some());
        assert!(bundle.get_banner_pattern("cre").is_some());
        assert!(bundle.get_banner_pattern("sku").is_some());
        assert!(bundle.get_banner_pattern("flo").is_some());
        assert!(bundle.get_banner_pattern("moj").is_some());
    }

    #[test]
    fn graceful_fallbacks_when_synthetic_archive_is_empty() {
        let mut tmp_path = std::env::temp_dir();
        tmp_path.push(format!(
            "valkyria_extra_entity_textures_empty_{}.zip",
            std::process::id()
        ));

        {
            let file = std::fs::File::create(&tmp_path).expect("create temp zip");
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer
                .start_file("META-INF/MANIFEST.MF", options)
                .expect("start manifest");
            writer
                .write_all(b"Manifest-Version: 1.0\n")
                .expect("write manifest");
            writer.finish().expect("finish temp zip");
        }

        let bundle = load_extra_entity_assets(&tmp_path)
            .expect("load_extra_entity_assets should fall back gracefully on empty archive");
        let _ = std::fs::remove_file(&tmp_path);

        assert_eq!(bundle.total_texture_count(), 126);
        assert_eq!(bundle.missing_count(), 126);
        assert!(!bundle.all_loaded_from_archive());
        assert_eq!(bundle.missing_entries().len(), 126);
        assert!(matches!(
            bundle.verify_all_present(),
            Err(AssetError::Missing(_))
        ));

        let assert_vanilla_missing = |key: &str, tex: &RgbaTexture| {
            assert_exact_texture(key, tex, (16, 16));
            assert_eq!(&tex.rgba[0..4], &[248, 0, 248, 255], "'{key}' top-left must be magenta");
            assert_eq!(&tex.rgba[(8 * 4)..(8 * 4 + 4)], &[0, 0, 0, 255], "'{key}' top-right must be black");
            assert_eq!(
                &tex.rgba[((8 * 16 + 8) * 4)..((8 * 16 + 8) * 4 + 4)],
                &[248, 0, 248, 255],
                "'{key}' bottom-right must be magenta"
            );
        };

        assert_eq!(bundle.armor.missing_entries.len(), 12);
        for (key, tex) in bundle.armor.iter() {
            assert_vanilla_missing(key, tex);
        }

        assert_eq!(bundle.special_world.missing_entries.len(), 12);
        for (key, tex) in bundle.special_world.iter() {
            assert_vanilla_missing(key, tex);
        }

        assert_eq!(bundle.extra_gui.missing_entries.len(), 8);
        for (key, tex) in bundle.extra_gui.iter() {
            assert_vanilla_missing(key, tex);
        }

        assert_eq!(bundle.entity_variants.missing_entries.len(), 55);
        for &(key, _) in &ENTITY_VARIANT_TEXTURE_PATHS {
            let tex = bundle.entity_variants.get(key).expect("missing fallback entry");
            assert_vanilla_missing(key, tex);
        }

        assert!(bundle.banner_patterns.is_empty());
        assert_eq!(bundle.missing_banner_patterns.len(), 39);
    }

    #[test]
    fn painting_and_map_icon_uv_helpers_match_vanilla_189() {
        // Kebab painting: offset (0, 0), size 16x16 in 256x256 sheet.
        assert_eq!(
            SpecialWorldTextures::painting_uv(0, 0, 16, 16),
            (0.0, 0.0, 0.0625, 0.0625)
        );
        // Donkey Kong painting: offset (192, 112), size 64x48 in 256x256 sheet.
        assert_eq!(
            SpecialWorldTextures::painting_uv(192, 112, 64, 48),
            (0.75, 0.4375, 1.0, 0.625)
        );

        // Map icon 0 (white player arrow) -> top-left cell of 4x4 grid.
        assert_eq!(
            SpecialWorldTextures::map_icon_uv(0),
            (0.0, 0.0, 0.25, 0.25)
        );
        // Map icon 5 -> col 1, row 1.
        assert_eq!(
            SpecialWorldTextures::map_icon_uv(5),
            (0.25, 0.25, 0.5, 0.5)
        );
        // Wraps modulo 16.
        assert_eq!(
            SpecialWorldTextures::map_icon_uv(16),
            SpecialWorldTextures::map_icon_uv(0)
        );
    }
}
