//! Exact `ItemStack.getTooltip(advanced_tooltips)` (`F3+H`)

#[cfg(test)]
use super::{
    HIDE_ATTRIBUTES, HIDE_CAN_DESTROY, HIDE_CAN_PLACE_ON, HIDE_ENCHANTMENTS,
    HIDE_POTION_EFFECTS, HIDE_UNBREAKABLE, format_attribute_modifier_line,
};
#[cfg(test)]
use crate::{ScaledResolution, ScreenDrawBatches, SlotItem, mouse_to_gui, push_vanilla_tooltip};

/// Vanilla 1.8.9 `EnumRarity` (`EnumRarity.java:5-18`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemRarity {
    /// White (`§f`).
    Common,
    /// Yellow (`§e`).
    Uncommon,
    /// Aqua (`§b`).
    Rare,
    /// Light Purple (`§d`).
    Epic,
}

impl ItemRarity {
    /// Exact vanilla 1.8.9 `EnumRarity.rarityColor` formatting code prefix.
    #[inline]
    pub const fn color_code(self) -> &'static str {
        match self {
            Self::Common => "§f",
            Self::Uncommon => "§e",
            Self::Rare => "§b",
            Self::Epic => "§d",
        }
    }
}

/// Potion effect entry attached to a [`TooltipItemInput`] (`PotionEffect`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PotionEffectTooltip {
    /// Vanilla 1.8.9 potion ID (`1..=23`, `Potion.java:24-93`).
    pub potion_id: u8,
    /// 0-based amplifier (`0` = level I / omitted, `1` = `II`, `2` = `III`, ...).
    pub amplifier: u8,
    /// Duration in game ticks (`20` ticks = `1` second; `<= 20` omits `(M:SS)`).
    pub duration_ticks: i32,
}

impl PotionEffectTooltip {
    #[inline]
    pub const fn new(potion_id: u8, amplifier: u8, duration_ticks: i32) -> Self {
        Self {
            potion_id,
            amplifier,
            duration_ticks,
        }
    }
}

/// Single firework explosion entry (`ItemFirework.java:40-54`, `ItemFireworkCharge.java:65-140`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FireworkExplosionTooltip {
    /// Explosion shape (`0` Small Ball, `1` Large Ball, `2` Star-shaped, `3` Creeper-shaped, `4` Burst).
    pub explosion_type: u8,
    /// Primary 24-bit RGB colors (`Explosion.Colors`, matched against `ItemDye.dyeColors`).
    pub colors: Vec<u32>,
    /// Fade-to 24-bit RGB colors (`Explosion.FadeColors`, matched against `ItemDye.dyeColors`).
    pub fade_colors: Vec<u32>,
    /// Whether the explosion leaves a trail (`Explosion.Trail`).
    pub trail: bool,
    /// Whether the explosion twinkles/flickers (`Explosion.Flicker`).
    pub flicker: bool,
}

/// Complete item metadata input for 1-to-1 vanilla 1.8.9 `ItemStack.getTooltip(advanced_tooltips)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TooltipItemInput {
    /// Numeric item/block ID (e.g. `276` for `minecraft:diamond_sword`).
    pub item_id: u16,
    /// Item damage / metadata value (e.g. `0`, `100`, or potion data `8194`).
    pub damage: i16,
    /// Maximum durability (`0` for non-damageable items, `1561` for diamond tools).
    pub max_damage: i16,
    /// Item display name (localized base name or custom anvil-renamed name).
    pub display_name: String,
    /// Custom lore lines (`tag.display.Lore`), rendered as `§5§o<line>`.
    pub lore: Vec<String>,
    /// Enchantments as `(enchantment_id, level)` pairs (`tag.ench`).
    pub enchantments: Vec<(u16, i16)>,
    /// Potion effects (`ItemPotion.getEffects`).
    pub potion_effects: Vec<PotionEffectTooltip>,
    /// Dyed leather armor RGB color (`tag.display.color`, 24-bit `0xRRGGBB`).
    pub leather_color: Option<u32>,
    /// Vanilla `HideFlags` bitmask (`0x01` enchants, `0x02` modifiers, `0x04` unbreakable,
    /// `0x08` CanDestroy, `0x10` CanPlaceOn, `0x20` potion effects/info).
    pub hide_flags: u8,
    /// Vanilla `tag.Unbreakable` boolean.
    pub unbreakable: bool,
    /// Base weapon/tool attack damage attribute modifier (e.g. `Some(7.0)` for Diamond Sword).
    /// Sharpness (`id = 16`) automatically adds `1.25 * level` (`ItemStack.java:520-522`).
    pub attack_damage: Option<f64>,
    /// Number of top-level keys in `stackTagCompound` (`tag.getKeySet().size()`).
    pub nbt_tag_count: usize,
    /// Vanilla registry identifier (e.g. `Some("minecraft:diamond_sword".into())`).
    pub registry_name: Option<String>,
    /// `true` when `tag.display.Name` is set (italicizes the title line with `§o`).
    pub has_custom_name: bool,
    /// Explicit rarity override; `None` computes exact vanilla 1.8.9 `Item.getRarity`.
    pub rarity: Option<ItemRarity>,
    /// Explicit `getHasSubtypes()` override for `F3+H` ID formatting:
    /// `Some(false)` emits `(#0276)`, while `None` / `Some(true)` emits `(#0276/0)`.
    pub has_subtypes: Option<bool>,
    /// Optional `CanDestroy` block names (`HideFlags & 0x08 == 0`).
    pub can_destroy: Vec<String>,
    /// Optional `CanPlaceOn` block names (`HideFlags & 0x10 == 0`).
    pub can_place_on: Vec<String>,
    /// Firework Rocket flight duration (`tag.Fireworks.Flight`, `ItemFirework.java:36-38`).
    pub firework_flight: Option<u8>,
    /// Firework Rocket (`401`) or Firework Star (`402`) explosions (`ItemFirework.java:40-54`, `ItemFireworkCharge.java:56-140`).
    pub firework_explosions: Vec<FireworkExplosionTooltip>,
    /// Filled Map (`358`) zoom scale `0..=4` shown under `F3+H` (`ItemMap.java:213-222`).
    pub map_scale: Option<u8>,
    /// Written Book (`387`) author (`ItemEditableBook.java:57-60`).
    pub book_author: Option<String>,
    /// Written Book (`387`) generation `0..=3` (`ItemEditableBook.java:62`).
    pub book_generation: Option<u8>,
}

/// Formats a level (`1..=10`) as exact vanilla 1.8.9 `en_US.lang` Roman numerals (`I`..`X`).
/// Levels outside `1..=10` fall back to their decimal representation.
pub fn format_roman_numeral(level: i16) -> String {
    match level {
        1 => "I".to_string(),
        2 => "II".to_string(),
        3 => "III".to_string(),
        4 => "IV".to_string(),
        5 => "V".to_string(),
        6 => "VI".to_string(),
        7 => "VII".to_string(),
        8 => "VIII".to_string(),
        9 => "IX".to_string(),
        10 => "X".to_string(),
        other => other.to_string(),
    }
}

/// Returns the exact vanilla 1.8.9 `en_US.lang` display name for all 25 enchantments (`0..=62`),
/// matching `Enchantment.java:20-44`.
pub const fn enchantment_display_name(enchantment_id: u16) -> Option<&'static str> {
    match enchantment_id {
        0 => Some("Protection"),
        1 => Some("Fire Protection"),
        2 => Some("Feather Falling"),
        3 => Some("Blast Protection"),
        4 => Some("Projectile Protection"),
        5 => Some("Respiration"),
        6 => Some("Aqua Affinity"),
        7 => Some("Thorns"),
        8 => Some("Depth Strider"),
        16 => Some("Sharpness"),
        17 => Some("Smite"),
        18 => Some("Bane of Arthropods"),
        19 => Some("Knockback"),
        20 => Some("Fire Aspect"),
        21 => Some("Looting"),
        32 => Some("Efficiency"),
        33 => Some("Silk Touch"),
        34 => Some("Unbreaking"),
        35 => Some("Fortune"),
        48 => Some("Power"),
        49 => Some("Punch"),
        50 => Some("Flame"),
        51 => Some("Infinity"),
        61 => Some("Luck of the Sea"),
        62 => Some("Lure"),
        _ => None,
    }
}

/// Formats an enchantment ID and level exactly like `Enchantment.getTranslatedName(lvl)`
/// (`Enchantment.java:115-118`, e.g. `"Sharpness V"`, `"Silk Touch I"`).
pub fn format_enchantment_line(enchantment_id: u16, level: i16) -> Option<String> {
    let name = enchantment_display_name(enchantment_id)?;
    Some(format!("{name} {}", format_roman_numeral(level)))
}

/// Exact vanilla 1.8.9 `ItemDye.dyeColors` table paired with `en_US.lang` `item.fireworksCharge.*`
/// names (`ItemDye.java:20-22`, `ItemFireworkCharge.java:86-97`).
const FIREWORK_DYE_COLORS: [(u32, &str); 16] = [
    (1_973_019, "Black"),
    (11_743_532, "Red"),
    (3_887_386, "Green"),
    (5_320_730, "Brown"),
    (2_437_522, "Blue"),
    (8_073_150, "Purple"),
    (2_651_799, "Cyan"),
    (11_250_603, "Light Gray"),
    (4_408_131, "Gray"),
    (14_188_952, "Pink"),
    (4_312_372, "Lime"),
    (14_602_026, "Yellow"),
    (6_719_955, "Light Blue"),
    (12_801_229, "Magenta"),
    (15_435_844, "Orange"),
    (15_790_320, "White"),
];

/// Resolves a 24-bit firework RGB color to its exact vanilla 1.8.9 `en_US.lang` dye name or `"Custom"`
/// (`ItemFireworkCharge.java:86-96`).
pub fn firework_dye_color_name(rgb: u32) -> &'static str {
    for &(dye_rgb, name) in &FIREWORK_DYE_COLORS {
        if rgb == dye_rgb {
            return name;
        }
    }
    "Custom"
}

/// Formats a firework explosion tag into exact vanilla 1.8.9 tooltip lines (`ItemFireworkCharge.java:65-140`).
pub fn format_firework_explosion_lines(exp: &FireworkExplosionTooltip) -> Vec<String> {
    let mut out = Vec::new();
    let shape = match exp.explosion_type {
        0 => "Small Ball",
        1 => "Large Ball",
        2 => "Star-shaped",
        3 => "Creeper-shaped",
        4 => "Burst",
        _ => "Unknown Shape",
    };
    out.push(shape.to_string());

    if !exp.colors.is_empty() {
        let joined: Vec<&str> = exp
            .colors
            .iter()
            .map(|&rgb| firework_dye_color_name(rgb))
            .collect();
        out.push(joined.join(", "));
    }

    if !exp.fade_colors.is_empty() {
        let joined: Vec<&str> = exp
            .fade_colors
            .iter()
            .map(|&rgb| firework_dye_color_name(rgb))
            .collect();
        out.push(format!("Fade to {}", joined.join(", ")));
    }

    if exp.trail {
        out.push("Trail".to_string());
    }
    if exp.flicker {
        out.push("Twinkle".to_string());
    }

    out
}

/// Formats potion ticks as `M:SS` matching `StringUtils.ticksToElapsedTime` (`StringUtils.java:8-13`).
pub fn format_potion_duration(duration_ticks: i32) -> String {
    let total_secs = duration_ticks.max(0) / 20;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

/// Vanilla 1.8.9 potion metadata (`Potion.java:24-93` + `en_US.lang`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct VanillaPotionMeta {
    name: &'static str,
    is_bad: bool,
    modifier: Option<(&'static str, f64, u8)>,
}

const fn vanilla_potion_meta(potion_id: u8) -> Option<VanillaPotionMeta> {
    match potion_id {
        1 => Some(VanillaPotionMeta {
            name: "Speed",
            is_bad: false,
            modifier: Some(("Speed", 0.200_000_002_980_232_24, 2)),
        }),
        2 => Some(VanillaPotionMeta {
            name: "Slowness",
            is_bad: true,
            modifier: Some(("Speed", -0.150_000_005_960_464_48, 2)),
        }),
        3 => Some(VanillaPotionMeta {
            name: "Haste",
            is_bad: false,
            modifier: None,
        }),
        4 => Some(VanillaPotionMeta {
            name: "Mining Fatigue",
            is_bad: true,
            modifier: None,
        }),
        5 => Some(VanillaPotionMeta {
            name: "Strength",
            is_bad: false,
            // Exact PotionAttackDamage.java:13: 1.3 * (amp + 1), operation 2 (+130% Attack Damage)
            modifier: Some(("Attack Damage", 1.3, 2)),
        }),
        6 => Some(VanillaPotionMeta {
            name: "Instant Health",
            is_bad: false,
            modifier: None,
        }),
        7 => Some(VanillaPotionMeta {
            name: "Instant Damage",
            is_bad: true,
            modifier: None,
        }),
        8 => Some(VanillaPotionMeta {
            name: "Jump Boost",
            is_bad: false,
            modifier: None,
        }),
        9 => Some(VanillaPotionMeta {
            name: "Nausea",
            is_bad: true,
            modifier: None,
        }),
        10 => Some(VanillaPotionMeta {
            name: "Regeneration",
            is_bad: false,
            modifier: None,
        }),
        11 => Some(VanillaPotionMeta {
            name: "Resistance",
            is_bad: false,
            modifier: None,
        }),
        12 => Some(VanillaPotionMeta {
            name: "Fire Resistance",
            is_bad: false,
            modifier: None,
        }),
        13 => Some(VanillaPotionMeta {
            name: "Water Breathing",
            is_bad: false,
            modifier: None,
        }),
        14 => Some(VanillaPotionMeta {
            name: "Invisibility",
            is_bad: false,
            modifier: None,
        }),
        15 => Some(VanillaPotionMeta {
            name: "Blindness",
            is_bad: true,
            modifier: None,
        }),
        16 => Some(VanillaPotionMeta {
            name: "Night Vision",
            is_bad: false,
            modifier: None,
        }),
        17 => Some(VanillaPotionMeta {
            name: "Hunger",
            is_bad: true,
            modifier: None,
        }),
        18 => Some(VanillaPotionMeta {
            name: "Weakness",
            is_bad: true,
            // Exact PotionAttackDamage.java:13: -0.5F * (amp + 1), operation 0 (-0.5 Attack Damage)
            modifier: Some(("Attack Damage", -0.5, 0)),
        }),
        19 => Some(VanillaPotionMeta {
            name: "Poison",
            is_bad: true,
            modifier: None,
        }),
        20 => Some(VanillaPotionMeta {
            name: "Wither",
            is_bad: true,
            modifier: None,
        }),
        21 => Some(VanillaPotionMeta {
            name: "Health Boost",
            is_bad: false,
            modifier: Some(("Max Health", 4.0, 0)),
        }),
        22 => Some(VanillaPotionMeta {
            name: "Absorption",
            is_bad: false,
            modifier: None,
        }),
        23 => Some(VanillaPotionMeta {
            name: "Saturation",
            is_bad: false,
            modifier: None,
        }),
        _ => None,
    }
}

/// Returns the exact vanilla 1.8.9 `en_US.lang` potion effect display name (`1..=23`).
pub const fn potion_display_name(potion_id: u8) -> Option<&'static str> {
    match vanilla_potion_meta(potion_id) {
        Some(meta) => Some(meta.name),
        None => None,
    }
}

/// Computes the exact vanilla 1.8.9 [`ItemRarity`] (`Item.java:253`, `ItemAppleGold.java:22`,
/// `ItemEnchantedBook.java:26`, `ItemRecord.java:54`).
pub fn resolve_item_rarity(item: &TooltipItemInput) -> ItemRarity {
    if let Some(explicit) = item.rarity {
        return explicit;
    }
    match item.item_id {
        // Golden Apple (`0` = Rare `§b`, `1` = Enchanted Golden Apple / Epic `§d`)
        322 => {
            if item.damage == 0 {
                ItemRarity::Rare
            } else {
                ItemRarity::Epic
            }
        }
        // Beacon (`138`, `ItemBlock` / `BlockBeacon`: Rare `§b`)
        138 => ItemRarity::Rare,
        // Bottle o' Enchanting (`384`), Skulls (`397`), Nether Star (`399`): Uncommon `§e`
        384 | 397 | 399 => ItemRarity::Uncommon,
        // Enchanted Book (`Uncommon` `§e` when enchanted)
        403 => {
            if !item.enchantments.is_empty() {
                ItemRarity::Uncommon
            } else {
                ItemRarity::Common
            }
        }
        // Music Discs (`2256..=2267`, `ItemRecord.getRarity` = `Rare` `§b`)
        2256..=2267 => ItemRarity::Rare,
        _ => {
            if !item.enchantments.is_empty() {
                ItemRarity::Rare
            } else {
                ItemRarity::Common
            }
        }
    }
}

/// Exact vanilla 1.8.9 maximum durability (`Item.getMaxDamage()`) for every damageable item.
///
/// Returns `None` for non-damageable items (blocks, food, arrows, gems, potions, etc.).
pub const fn item_max_durability(item_id: i16) -> Option<i16> {
    match item_id {
        // Wooden tools & sword (ToolMaterial.WOOD = 59)
        268 | 269 | 270 | 271 | 290 => Some(59),
        // Stone tools & sword (ToolMaterial.STONE = 131)
        272 | 273 | 274 | 275 | 291 => Some(131),
        // Iron tools & sword (ToolMaterial.IRON = 250)
        256 | 257 | 258 | 267 | 292 => Some(250),
        // Diamond tools & sword (ToolMaterial.EMERALD = 1561)
        276 | 277 | 278 | 279 | 293 => Some(1561),
        // Golden tools & sword (ToolMaterial.GOLD = 32)
        283 | 284 | 285 | 286 | 294 => Some(32),
        // Miscellaneous damageable tools & weapons
        259 => Some(64),  // Flint and Steel
        261 => Some(384), // Bow
        346 => Some(64),  // Fishing Rod
        359 => Some(238), // Shears
        398 => Some(25),  // Carrot on a Stick
        // Leather armor (factor 5 * [11, 16, 15, 13])
        298 => Some(55),
        299 => Some(80),
        300 => Some(75),
        301 => Some(65),
        // Chainmail armor (factor 15 * [11, 16, 15, 13])
        302 => Some(165),
        303 => Some(240),
        304 => Some(225),
        305 => Some(195),
        // Iron armor (factor 15 * [11, 16, 15, 13])
        306 => Some(165),
        307 => Some(240),
        308 => Some(225),
        309 => Some(195),
        // Diamond armor (factor 33 * [11, 16, 15, 13])
        310 => Some(363),
        311 => Some(528),
        312 => Some(495),
        313 => Some(429),
        // Golden armor (factor 7 * [11, 16, 15, 13])
        314 => Some(77),
        315 => Some(112),
        316 => Some(105),
        317 => Some(91),
        _ => None,
    }
}

/// Computes remaining durability fraction (`0.0..=1.0`) for a damaged vanilla 1.8.9 item.
///
/// Returns `None` when the item is undamaged (`damage <= 0`) or non-damageable.
#[inline]
pub fn item_durability_frac(item_id: i16, damage: i16) -> Option<f32> {
    if damage <= 0 {
        return None;
    }
    let max = item_max_durability(item_id)?;
    if max <= 0 {
        return None;
    }
    Some((1.0 - (damage as f32) / (max as f32)).clamp(0.0, 1.0))
}

/// Exact vanilla 1.8.9 `Item.hasEffect(ItemStack)` enchantment glint check.
///
/// Returns `true` for Bottle o' Enchanting (`384`), Written Book (`387`), Enchanted Golden
/// Apple (`322:1+`), Nether Star (`399`), Enchanted Book (`403`), non-water Potions
/// (`373` with `damage != 0`), or any item with enchantments (`enchanted == true`).
#[inline]
pub const fn item_has_glint(item_id: i16, damage: i16, enchanted: bool) -> bool {
    let potion_has_effects =
        item_id == 373 && (damage & 0x0F) != 0 && !matches!(damage, 0 | 16 | 32 | 64 | 8192);
    enchanted
        || matches!(item_id, 384 | 387 | 399 | 403)
        || (item_id == 322 && damage > 0)
        || potion_has_effects
}

/// Resolves the exact vanilla 1.8.9 `en_US.lang` display name for `(item_id, damage)`,
/// covering the full Creative catalog (all 16 dyes, wool, stained glass, stained clay,
/// carpets, skulls, music discs, slabs, stairs, banners, potions, spawn eggs, enchanted books)
/// as well as non-creative technical/special items.
pub fn vanilla_item_display_name(item_id: u16, damage: u16) -> Option<&'static str> {
    if let Some(entry) = crate::containers_ui::CREATIVE_CATALOG
        .iter()
        .find(|c| c.item_id == item_id && c.damage == damage)
    {
        return Some(entry.name);
    }
    match (item_id, damage) {
        (122, _) => Some("Dragon Egg"),
        (137, _) => Some("Command Block"),
        (144, 0) => Some("Skeleton Skull"),
        (144, 1) => Some("Wither Skeleton Skull"),
        (144, 2) => Some("Zombie Head"),
        (144, 3) => Some("Head"),
        (144, 4) => Some("Creeper Head"),
        (166, _) => Some("Barrier"),
        (358, _) => Some("Map"),
        (373, 16) => Some("Awkward Potion"),
        (373, 32) => Some("Thick Potion"),
        (373, 64) => Some("Mundane Potion"),
        (387, _) => Some("Written Book"),
        (401, _) => Some("Firework Rocket"),
        (422, _) => Some("Minecart with Command Block"),
        _ => crate::containers_ui::CREATIVE_CATALOG
            .iter()
            .find(|c| c.item_id == item_id && c.damage == 0)
            .map(|c| c.name),
    }
}

/// Builds the complete 1-to-1 vanilla 1.8.9 item tooltip line list matching
/// `ItemStack.getTooltip(player, advanced_tooltips)` + `GuiScreen.renderToolTip` rarity coloring.
#[cfg(test)]
pub(super) fn build_item_tooltip_lines(item: &TooltipItemInput, advanced_tooltips: bool) -> Vec<String> {
    let mut lines = Vec::new();
    let hide = item.hide_flags;

    // 1. Title line: rarity color + optional italic custom name + display name + §r + F3+H ID
    let rarity = resolve_item_rarity(item);
    let mut title = String::new();
    title.push_str(rarity.color_code());
    if item.has_custom_name {
        title.push_str("§o");
    }
    if item.display_name.is_empty() {
        if let Some(resolved) = vanilla_item_display_name(item.item_id, item.damage.max(0) as u16) {
            title.push_str(resolved);
        } else {
            title.push_str(&format!("Item #{}", item.item_id));
        }
    } else {
        title.push_str(&item.display_name);
    }
    title.push_str("§r");

    if advanced_tooltips {
        let include_meta = item.has_subtypes.unwrap_or(true);
        if include_meta {
            title.push_str(&format!(" (#{:04}/{})", item.item_id, item.damage));
        } else {
            title.push_str(&format!(" (#{:04})", item.item_id));
        }
    } else if !item.has_custom_name && item.item_id == 358 {
        // Filled map suffix (`ItemStack.java:464-466`)
        title.push_str(&format!(" #{}", item.damage));
    }
    lines.push(title);

    // 2. Item-specific `Item.addInformation` (Potions, Fireworks, Filled Map scale, Written Book)
    //    gated by HideFlags 0x20 (`ItemStack.java:474-476`).
    if (hide & HIDE_POTION_EFFECTS) == 0 {
        if !item.potion_effects.is_empty() {
            let mut potion_attrs: Vec<(&'static str, f64, u8)> = Vec::new();
            for effect in &item.potion_effects {
                let Some(meta) = vanilla_potion_meta(effect.potion_id) else {
                    continue;
                };
                if let Some((attr_name, base_amt, op)) = meta.modifier {
                    let scaled = base_amt * (effect.amplifier as f64 + 1.0);
                    potion_attrs.push((attr_name, scaled, op));
                }

                let mut line = String::new();
                line.push_str(if meta.is_bad { "§c" } else { "§7" });
                line.push_str(meta.name);
                if effect.amplifier > 0 {
                    line.push(' ');
                    line.push_str(&format_roman_numeral((effect.amplifier as i16) + 1));
                }
                if effect.duration_ticks > 20 {
                    line.push_str(" (");
                    line.push_str(&format_potion_duration(effect.duration_ticks));
                    line.push(')');
                }
                lines.push(line);
            }

            if !potion_attrs.is_empty() {
                lines.push(String::new());
                lines.push("§5When Applied:".to_string());
                for (attr_name, amount, op) in potion_attrs {
                    if let Some(formatted) = format_attribute_modifier_line(attr_name, amount, op) {
                        lines.push(formatted);
                    }
                }
            }
        } else if item.item_id == 373 && item.damage != 0 {
            lines.push("§7No Effects".to_string());
        }

        // Firework Rocket (`401`, `ItemFirework.java:32-57`) & Firework Star (`402`, `ItemFireworkCharge.java:56-140`)
        if let Some(flight) = item.firework_flight {
            lines.push(format!("Flight Duration: {flight}"));
        }
        if !item.firework_explosions.is_empty() {
            let is_charge = item.item_id == 402 && item.firework_flight.is_none();
            for exp in &item.firework_explosions {
                let mut exp_lines = format_firework_explosion_lines(exp);
                if !is_charge {
                    for extra in exp_lines.iter_mut().skip(1) {
                        *extra = format!("  {extra}");
                    }
                }
                lines.extend(exp_lines);
            }
        }

        // Filled Map scale under F3+H (`ItemMap.java:213-222`)
        if advanced_tooltips && item.item_id == 358 {
            if let Some(scale) = item.map_scale {
                let clamped = scale.min(4);
                lines.push(format!("Scaling at 1:{}", 1u32 << clamped));
                lines.push(format!("(Level {clamped}/4)"));
            } else {
                lines.push("Unknown map".to_string());
            }
        }

        // Written Book author & generation (`ItemEditableBook.java:54-64`)
        if let Some(author) = &item.book_author
            && !author.is_empty()
        {
            lines.push(format!("§7by {author}"));
        }
        if let Some(generation) = item.book_generation {
            let gen_label = match generation {
                0 => "Original",
                1 => "Copy of original",
                2 => "Copy of a copy",
                _ => "Tattered",
            };
            lines.push(format!("§7{gen_label}"));
        }
    }

    // 3. Enchantments gated by HideFlags 0x01 (`ItemStack.java:479-490`);
    //    Enchanted Book (`403`) also respects HideFlags 0x20 (`ItemEnchantedBook.java:36-48`).
    let show_enchants = (hide & HIDE_ENCHANTMENTS) == 0
        && (item.item_id != 403 || (hide & HIDE_POTION_EFFECTS) == 0);
    if show_enchants {
        for &(ench_id, level) in &item.enchantments {
            if let Some(ench_line) = format_enchantment_line(ench_id, level) {
                lines.push(ench_line);
            }
        }
    }

    // 4. Dyed leather color (`ItemStack.java:494-500`)
    if let Some(rgb) = item.leather_color {
        if advanced_tooltips {
            lines.push(format!("Color: #{:06X}", rgb & 0x00FF_FFFF));
        } else {
            lines.push("§oDyed".to_string());
        }
    }

    // 5. Lore (`ItemStack.java:502-509`)
    for lore_line in &item.lore {
        lines.push(format!("§5§o{lore_line}"));
    }

    // 6. Attribute modifiers (Attack Damage + Sharpness bonus) gated by HideFlags 0x02 (`ItemStack.java:513-552`)
    if (hide & HIDE_ATTRIBUTES) == 0
        && let Some(base_damage) = item.attack_damage
    {
        // Exact ItemStack.java:520-522 + EnchantmentDamage.java:42: Sharpness (id=16) adds 1.25 * lvl
        let sharpness_bonus: f64 = item
            .enchantments
            .iter()
            .filter(|&&(id, _)| id == 16)
            .map(|&(_, lvl)| (lvl as f64) * 1.25)
            .sum();
        let total = base_damage + sharpness_bonus;
        if let Some(attr_line) = format_attribute_modifier_line("Attack Damage", total, 0) {
            lines.push(String::new());
            lines.push(attr_line);
        }
    }

    // 7. Unbreakable gated by HideFlags 0x04 (`ItemStack.java:554-556`)
    if item.unbreakable && (hide & HIDE_UNBREAKABLE) == 0 {
        lines.push("§9Unbreakable".to_string());
    }

    // 8. CanDestroy gated by HideFlags 0x08 (`ItemStack.java:558-573`)
    if !item.can_destroy.is_empty() && (hide & HIDE_CAN_DESTROY) == 0 {
        lines.push(String::new());
        lines.push("§7Can break:".to_string());
        for block_name in &item.can_destroy {
            lines.push(format!("§8{block_name}"));
        }
    }

    // 9. CanPlaceOn gated by HideFlags 0x10 (`ItemStack.java:575-590`)
    if !item.can_place_on.is_empty() && (hide & HIDE_CAN_PLACE_ON) == 0 {
        lines.push(String::new());
        lines.push("§7Can be placed on:".to_string());
        for block_name in &item.can_place_on {
            lines.push(format!("§8{block_name}"));
        }
    }

    // 10. Advanced Tooltips footer (`F3+H`, `ItemStack.java:592-601`)
    if advanced_tooltips {
        // isItemDamaged(): max_damage > 0 && !unbreakable && damage > 0 (`ItemStack.java:168, 177, 593`)
        if item.max_damage > 0 && !item.unbreakable && item.damage > 0 {
            let remaining = (item.max_damage as i32) - (item.damage as i32);
            lines.push(format!("Durability: {} / {}", remaining, item.max_damage));
        }

        if let Some(reg_name) = &item.registry_name
            && !reg_name.is_empty()
        {
            lines.push(format!("§8{reg_name}"));
        }

        if item.nbt_tag_count > 0 {
            lines.push(format!("§8NBT: {} tag(s)", item.nbt_tag_count));
        }
    }

    lines
}

/// Populates `slot.display_name` and `slot.lore` from [`build_item_tooltip_lines`] so that
/// container screens (`screens.rs` / `containers_ui.rs`) render the single unified vanilla
/// tooltip without duplicating or clashing with a separate [`render_item_tooltip`] overlay.
#[cfg(test)]
pub(super) fn apply_tooltip_to_slot_item(
    slot: &mut SlotItem,
    input: &TooltipItemInput,
    advanced_tooltips: bool,
) {
    let mut lines = build_item_tooltip_lines(input, advanced_tooltips);
    if let Some(first) = lines.first().cloned() {
        slot.display_name = first;
        lines.remove(0);
        slot.lore = lines;
    }
}

/// Renders an item tooltip at physical display pixel `(mouse_x_px, mouse_y_px)` using the exact
/// vanilla 1.8.9 purple-bordered hover tooltip box (`GuiScreen.drawHoveringText`).
#[cfg(test)]
pub(super) fn render_item_tooltip(
    res: ScaledResolution,
    lines: &[String],
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if lines.is_empty() {
        return out;
    }
    let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px) else {
        return out;
    };
    push_vanilla_tooltip(&mut out, res, lines, mouse_gui_x, mouse_gui_y);
    out.prune_empty();
    out
}
