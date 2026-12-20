//! Minecraft 1.8.9 enchantments, combat damage, armor/EPF mitigation, tool speed/durability,
//! food stats, and potion metadata bitfield decoding.
//!
//! All formulas and constants are verified directly against vanilla Minecraft 1.8.9
//! (`net.minecraft.enchantment.*`, `EntityPlayer`, `EntityLivingBase`, `EntityArrow`,
//! `ItemBow`, `ItemArmor`, `ItemFood`, `ItemAppleGold`, `ItemFishFood`, `PotionAttackDamage`,
//! and `PotionHelper`).

use crate::item::{Enchantment, ItemStack};
use crate::item_registry;
use crate::nbt::{NbtCompound, NbtTag};

// ============================================================================
// 1. All 25 Vanilla 1.8.9 Enchantments
// ============================================================================

/// All 25 vanilla Minecraft 1.8.9 enchantments (`net.minecraft.enchantment.Enchantment`).
#[repr(i16)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EnchantmentId {
    Protection = 0,
    FireProtection = 1,
    FeatherFalling = 2,
    BlastProtection = 3,
    ProjectileProtection = 4,
    Respiration = 5,
    AquaAffinity = 6,
    Thorns = 7,
    DepthStrider = 8,

    Sharpness = 16,
    Smite = 17,
    BaneOfArthropods = 18,
    Knockback = 19,
    FireAspect = 20,
    Looting = 21,

    Efficiency = 32,
    SilkTouch = 33,
    Unbreaking = 34,
    Fortune = 35,

    Power = 48,
    Punch = 49,
    Flame = 50,
    Infinity = 51,

    LuckOfTheSea = 61,
    Lure = 62,
}

/// Vanilla 1.8.9 `EnumEnchantmentType` target category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EnchantmentCategory {
    Armor,
    ArmorHead,
    ArmorTorso,
    ArmorFeet,
    Weapon,
    Digger,
    Breakable,
    Bow,
    FishingRod,
}

impl EnchantmentId {
    /// Complete ordered list of all 25 vanilla 1.8.9 enchantments.
    pub const ALL: [Self; 25] = [
        Self::Protection,
        Self::FireProtection,
        Self::FeatherFalling,
        Self::BlastProtection,
        Self::ProjectileProtection,
        Self::Respiration,
        Self::AquaAffinity,
        Self::Thorns,
        Self::DepthStrider,
        Self::Sharpness,
        Self::Smite,
        Self::BaneOfArthropods,
        Self::Knockback,
        Self::FireAspect,
        Self::Looting,
        Self::Efficiency,
        Self::SilkTouch,
        Self::Unbreaking,
        Self::Fortune,
        Self::Power,
        Self::Punch,
        Self::Flame,
        Self::Infinity,
        Self::LuckOfTheSea,
        Self::Lure,
    ];

    /// Convert a numeric 1.8.9 enchantment ID (`Enchantment.effectId`) to [`EnchantmentId`].
    pub const fn from_id(id: i16) -> Option<Self> {
        match id {
            0 => Some(Self::Protection),
            1 => Some(Self::FireProtection),
            2 => Some(Self::FeatherFalling),
            3 => Some(Self::BlastProtection),
            4 => Some(Self::ProjectileProtection),
            5 => Some(Self::Respiration),
            6 => Some(Self::AquaAffinity),
            7 => Some(Self::Thorns),
            8 => Some(Self::DepthStrider),
            16 => Some(Self::Sharpness),
            17 => Some(Self::Smite),
            18 => Some(Self::BaneOfArthropods),
            19 => Some(Self::Knockback),
            20 => Some(Self::FireAspect),
            21 => Some(Self::Looting),
            32 => Some(Self::Efficiency),
            33 => Some(Self::SilkTouch),
            34 => Some(Self::Unbreaking),
            35 => Some(Self::Fortune),
            48 => Some(Self::Power),
            49 => Some(Self::Punch),
            50 => Some(Self::Flame),
            51 => Some(Self::Infinity),
            61 => Some(Self::LuckOfTheSea),
            62 => Some(Self::Lure),
            _ => None,
        }
    }

    /// Return the numeric 1.8.9 enchantment ID (`Enchantment.effectId`).
    #[inline]
    pub const fn id(self) -> i16 {
        self as i16
    }

    /// Return the canonical vanilla 1.8.9 resource name (without `"minecraft:"` prefix).
    pub const fn resource_name(self) -> &'static str {
        match self {
            Self::Protection => "protection",
            Self::FireProtection => "fire_protection",
            Self::FeatherFalling => "feather_falling",
            Self::BlastProtection => "blast_protection",
            Self::ProjectileProtection => "projectile_protection",
            Self::Respiration => "respiration",
            Self::AquaAffinity => "aqua_affinity",
            Self::Thorns => "thorns",
            Self::DepthStrider => "depth_strider",
            Self::Sharpness => "sharpness",
            Self::Smite => "smite",
            Self::BaneOfArthropods => "bane_of_arthropods",
            Self::Knockback => "knockback",
            Self::FireAspect => "fire_aspect",
            Self::Looting => "looting",
            Self::Efficiency => "efficiency",
            Self::SilkTouch => "silk_touch",
            Self::Unbreaking => "unbreaking",
            Self::Fortune => "fortune",
            Self::Power => "power",
            Self::Punch => "punch",
            Self::Flame => "flame",
            Self::Infinity => "infinity",
            Self::LuckOfTheSea => "luck_of_the_sea",
            Self::Lure => "lure",
        }
    }

    /// Return the English display name (e.g. `"Sharpness"`, `"Bane of Arthropods"`).
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Protection => "Protection",
            Self::FireProtection => "Fire Protection",
            Self::FeatherFalling => "Feather Falling",
            Self::BlastProtection => "Blast Protection",
            Self::ProjectileProtection => "Projectile Protection",
            Self::Respiration => "Respiration",
            Self::AquaAffinity => "Aqua Affinity",
            Self::Thorns => "Thorns",
            Self::DepthStrider => "Depth Strider",
            Self::Sharpness => "Sharpness",
            Self::Smite => "Smite",
            Self::BaneOfArthropods => "Bane of Arthropods",
            Self::Knockback => "Knockback",
            Self::FireAspect => "Fire Aspect",
            Self::Looting => "Looting",
            Self::Efficiency => "Efficiency",
            Self::SilkTouch => "Silk Touch",
            Self::Unbreaking => "Unbreaking",
            Self::Fortune => "Fortune",
            Self::Power => "Power",
            Self::Punch => "Punch",
            Self::Flame => "Flame",
            Self::Infinity => "Infinity",
            Self::LuckOfTheSea => "Luck of the Sea",
            Self::Lure => "Lure",
        }
    }

    /// Return the vanilla 1.8.9 maximum enchantment level (`Enchantment.getMaxLevel()`).
    pub const fn max_level(self) -> i16 {
        match self {
            Self::Protection
            | Self::FireProtection
            | Self::FeatherFalling
            | Self::BlastProtection
            | Self::ProjectileProtection => 4,
            Self::Respiration
            | Self::Thorns
            | Self::DepthStrider
            | Self::Looting
            | Self::Unbreaking
            | Self::Fortune
            | Self::LuckOfTheSea
            | Self::Lure => 3,
            Self::AquaAffinity | Self::SilkTouch | Self::Flame | Self::Infinity => 1,
            Self::Sharpness
            | Self::Smite
            | Self::BaneOfArthropods
            | Self::Efficiency
            | Self::Power => 5,
            Self::Knockback | Self::FireAspect | Self::Punch => 2,
        }
    }

    /// Return the vanilla 1.8.9 enchantment weight (`Enchantment.getWeight()`).
    pub const fn weight(self) -> u8 {
        match self {
            Self::Protection | Self::Sharpness | Self::Efficiency | Self::Power => 10,
            Self::FireProtection
            | Self::FeatherFalling
            | Self::ProjectileProtection
            | Self::Smite
            | Self::BaneOfArthropods
            | Self::Knockback
            | Self::Unbreaking => 5,
            Self::BlastProtection
            | Self::Respiration
            | Self::AquaAffinity
            | Self::DepthStrider
            | Self::FireAspect
            | Self::Looting
            | Self::Fortune
            | Self::Punch
            | Self::Flame
            | Self::LuckOfTheSea
            | Self::Lure => 2,
            Self::Thorns | Self::SilkTouch | Self::Infinity => 1,
        }
    }

    /// Return the primary enchantment target category (`EnumEnchantmentType`).
    pub const fn category(self) -> EnchantmentCategory {
        match self {
            Self::Protection
            | Self::FireProtection
            | Self::BlastProtection
            | Self::ProjectileProtection => EnchantmentCategory::Armor,
            Self::FeatherFalling | Self::DepthStrider => EnchantmentCategory::ArmorFeet,
            Self::Respiration | Self::AquaAffinity => EnchantmentCategory::ArmorHead,
            Self::Thorns => EnchantmentCategory::ArmorTorso,
            Self::Sharpness
            | Self::Smite
            | Self::BaneOfArthropods
            | Self::Knockback
            | Self::FireAspect
            | Self::Looting => EnchantmentCategory::Weapon,
            Self::Efficiency | Self::SilkTouch | Self::Fortune => EnchantmentCategory::Digger,
            Self::Unbreaking => EnchantmentCategory::Breakable,
            Self::Power | Self::Punch | Self::Flame | Self::Infinity => EnchantmentCategory::Bow,
            Self::LuckOfTheSea | Self::Lure => EnchantmentCategory::FishingRod,
        }
    }

    /// Format the enchantment name with its Roman numeral level (e.g. `"Sharpness V"`, `"Protection IV"`).
    ///
    /// Matches vanilla 1.8.9 `Enchantment.getTranslatedName(int level)` which appends the Roman
    /// numeral for all levels (including `" I"` on max-level-1 enchantments in 1.8.9).
    pub fn format_display_name(self, level: i16) -> String {
        format!("{} {}", self.display_name(), to_roman_numeral(level))
    }

    /// Return `true` if vanilla 1.8.9 `self.canApplyTogether(other)` (`Enchantment.canApplyTogether`)
    /// returns `true`.
    ///
    /// Exact 1-to-1 directed match against decompiled 1.8.9:
    /// - `Enchantment.java:102`: no enchantment can apply with itself (`this != other`).
    /// - `EnchantmentProtection.java:64`: `Protection`, `FireProtection`, `BlastProtection`, and
    ///   `ProjectileProtection` are mutually exclusive, **except** `FeatherFalling` is compatible
    ///   with all four of them.
    /// - `EnchantmentDamage.java:56`: `Sharpness`, `Smite`, and `BaneOfArthropods` are mutually exclusive.
    /// - `EnchantmentLootBonus.java:33`: `Fortune` (35), `Looting` (21), and `LuckOfTheSea` (61)
    ///   all inherit `canApplyTogether` rejecting `SilkTouch` (33).
    /// - `EnchantmentUntouching.java:29`: `SilkTouch` (33) only rejects `Fortune` (35), so
    ///   `SilkTouch.can_apply_together(Looting)` and `SilkTouch.can_apply_together(LuckOfTheSea)`
    ///   return `true` (vanilla 1.8.9 asymmetry).
    pub const fn can_apply_together(self, other: Self) -> bool {
        if self as i16 == other as i16 {
            return false;
        }

        // EnchantmentProtection.canApplyTogether (Feather Falling is compatible with the other four)
        let self_prot = matches!(
            self,
            Self::Protection
                | Self::FireProtection
                | Self::BlastProtection
                | Self::ProjectileProtection
        );
        let other_prot = matches!(
            other,
            Self::Protection
                | Self::FireProtection
                | Self::BlastProtection
                | Self::ProjectileProtection
        );
        if self_prot && other_prot {
            return false;
        }

        // EnchantmentDamage.canApplyTogether
        let self_dmg = matches!(
            self,
            Self::Sharpness | Self::Smite | Self::BaneOfArthropods
        );
        let other_dmg = matches!(
            other,
            Self::Sharpness | Self::Smite | Self::BaneOfArthropods
        );
        if self_dmg && other_dmg {
            return false;
        }

        // EnchantmentLootBonus.canApplyTogether (Fortune, Looting, Luck of the Sea)
        if matches!(self, Self::Fortune | Self::Looting | Self::LuckOfTheSea)
            && matches!(other, Self::SilkTouch)
        {
            return false;
        }

        // EnchantmentUntouching.canApplyTogether (Silk Touch)
        if matches!(self, Self::SilkTouch) && matches!(other, Self::Fortune) {
            return false;
        }

        true
    }

    /// Return `true` if `self` and `other` are mutually compatible in both directions
    /// (`self.can_apply_together(other) && other.can_apply_together(self)`).
    #[inline]
    pub const fn is_compatible_with(self, other: Self) -> bool {
        self.can_apply_together(other) && other.can_apply_together(self)
    }

    /// Exact vanilla 1.8.9 `Enchantment.getMinEnchantability(int level)`.
    pub const fn min_enchantability(self, level: i16) -> i32 {
        let lvl = level as i32;
        match self {
            Self::Protection => 1 + (lvl - 1) * 11,
            Self::FireProtection => 10 + (lvl - 1) * 8,
            Self::FeatherFalling => 5 + (lvl - 1) * 6,
            Self::BlastProtection => 5 + (lvl - 1) * 8,
            Self::ProjectileProtection => 3 + (lvl - 1) * 6,
            Self::Respiration => 10 * lvl,
            Self::AquaAffinity => 1,
            Self::Thorns => 10 + 20 * (lvl - 1),
            Self::DepthStrider => lvl * 10,
            Self::Sharpness => 1 + (lvl - 1) * 11,
            Self::Smite | Self::BaneOfArthropods => 5 + (lvl - 1) * 8,
            Self::Knockback => 5 + 20 * (lvl - 1),
            Self::FireAspect => 10 + 20 * (lvl - 1),
            Self::Looting | Self::Fortune | Self::LuckOfTheSea | Self::Lure => 15 + (lvl - 1) * 9,
            Self::Efficiency => 1 + 10 * (lvl - 1),
            Self::SilkTouch => 15,
            Self::Unbreaking => 5 + (lvl - 1) * 8,
            Self::Power => 1 + (lvl - 1) * 10,
            Self::Punch => 12 + (lvl - 1) * 20,
            Self::Flame | Self::Infinity => 20,
        }
    }

    /// Exact vanilla 1.8.9 `Enchantment.getMaxEnchantability(int level)`.
    ///
    /// Several vanilla 1.8.9 subclasses call `super.getMinEnchantability(level) + 50` where
    /// `Enchantment.getMinEnchantability(level) == 1 + level * 10` (`51 + level * 10`).
    pub const fn max_enchantability(self, level: i16) -> i32 {
        let lvl = level as i32;
        let super_min_plus_50 = 1 + lvl * 10 + 50;
        match self {
            Self::Protection => self.min_enchantability(level) + 20,
            Self::FireProtection | Self::BlastProtection => self.min_enchantability(level) + 12,
            Self::FeatherFalling => self.min_enchantability(level) + 10,
            Self::ProjectileProtection => self.min_enchantability(level) + 15,
            Self::Respiration => self.min_enchantability(level) + 30,
            Self::AquaAffinity => self.min_enchantability(level) + 40,
            Self::DepthStrider => self.min_enchantability(level) + 15,
            Self::Sharpness | Self::Smite | Self::BaneOfArthropods => {
                self.min_enchantability(level) + 20
            }
            Self::Power => self.min_enchantability(level) + 15,
            Self::Punch => self.min_enchantability(level) + 25,
            Self::Flame | Self::Infinity => 50,
            Self::Thorns
            | Self::Knockback
            | Self::FireAspect
            | Self::Looting
            | Self::Efficiency
            | Self::SilkTouch
            | Self::Unbreaking
            | Self::Fortune
            | Self::LuckOfTheSea
            | Self::Lure => super_min_plus_50,
        }
    }

    /// Return `true` if this enchantment can be applied to `item_id` (including via anvil/book
    /// in vanilla 1.8.9 `Enchantment.canApply`).
    pub const fn can_apply_to_item(self, item_id: i16) -> bool {
        match self {
            Self::Protection
            | Self::FireProtection
            | Self::BlastProtection
            | Self::ProjectileProtection
            | Self::Thorns => item_registry::is_armor(item_id),
            Self::FeatherFalling | Self::DepthStrider => is_boots(item_id),
            Self::Respiration | Self::AquaAffinity => is_helmet(item_id),
            Self::Sharpness | Self::Smite | Self::BaneOfArthropods => {
                item_registry::is_sword(item_id) || item_registry::is_axe(item_id)
            }
            Self::Knockback | Self::FireAspect | Self::Looting => item_registry::is_sword(item_id),
            Self::Efficiency | Self::SilkTouch => {
                item_registry::is_pickaxe(item_id)
                    || item_registry::is_shovel(item_id)
                    || item_registry::is_axe(item_id)
                    || item_id == 359 // shears
            }
            Self::Fortune => {
                item_registry::is_pickaxe(item_id)
                    || item_registry::is_shovel(item_id)
                    || item_registry::is_axe(item_id)
            }
            Self::Unbreaking => item_max_durability(item_id).is_some(),
            Self::Power | Self::Punch | Self::Flame | Self::Infinity => {
                item_registry::is_bow(item_id)
            }
            Self::LuckOfTheSea | Self::Lure => item_id == 346, // fishing_rod
        }
    }
}

/// Convert an enchantment level into a Roman numeral string (`1..=3999` -> `"I"`..`"MMMCMXCIX"`),
/// falling back to decimal formatting for non-positive or out-of-range values.
pub fn to_roman_numeral(level: i16) -> String {
    if level <= 0 || level >= 4000 {
        return level.to_string();
    }
    const TABLE: [(i16, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut rem = level;
    let mut out = String::new();
    for (val, sym) in TABLE {
        while rem >= val {
            out.push_str(sym);
            rem -= val;
        }
    }
    out
}

/// A strongly-typed vanilla 1.8.9 enchantment entry `(EnchantmentId, level)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypedEnchantment {
    pub id: EnchantmentId,
    pub level: i16,
}

impl TypedEnchantment {
    #[inline]
    pub const fn new(id: EnchantmentId, level: i16) -> Self {
        Self { id, level }
    }

    /// Format as `"Sharpness V"`, `"Protection IV"`, etc.
    pub fn display_name(&self) -> String {
        self.id.format_display_name(self.level)
    }

    /// Convert to a raw [`Enchantment`].
    #[inline]
    pub const fn to_raw(self) -> Enchantment {
        Enchantment::new(self.id.id(), self.level)
    }

    /// Try converting a raw [`Enchantment`] into a [`TypedEnchantment`].
    #[inline]
    pub const fn from_raw(raw: Enchantment) -> Option<Self> {
        match EnchantmentId::from_id(raw.id) {
            Some(id) => Some(Self {
                id,
                level: raw.level,
            }),
            None => None,
        }
    }
}

/// Extract typed vanilla enchantments from an `NbtCompound` list key (`"ench"` or `"StoredEnchantments"`).
pub fn extract_enchantments_from_nbt(nbt: &NbtCompound, list_key: &str) -> Vec<TypedEnchantment> {
    let Some(list) = nbt.get_list(list_key) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(list.len());
    for tag in list {
        if let NbtTag::Compound(entry) = tag {
            let raw_id = entry.get("id").and_then(NbtTag::as_i16_lossy).unwrap_or(-1);
            let level = entry.get("lvl").and_then(NbtTag::as_i16_lossy).unwrap_or(0);
            if let Some(id) = EnchantmentId::from_id(raw_id) {
                out.push(TypedEnchantment { id, level });
            }
        }
    }
    out
}

/// Extract all recognized vanilla 1.8.9 enchantments from both `"ench"` and `"StoredEnchantments"`
/// on an [`ItemStack`].
pub fn extract_enchantments(stack: &ItemStack) -> Vec<TypedEnchantment> {
    let Some(nbt) = stack.nbt.as_ref() else {
        return Vec::new();
    };
    let mut out = extract_enchantments_from_nbt(nbt, "ench");
    out.extend(extract_enchantments_from_nbt(nbt, "StoredEnchantments"));
    out
}

/// Extract recognized vanilla 1.8.9 enchantments strictly from `"ench"` (active item enchantments).
pub fn extract_applied_enchantments(stack: &ItemStack) -> Vec<TypedEnchantment> {
    stack
        .nbt
        .as_ref()
        .map(|nbt| extract_enchantments_from_nbt(nbt, "ench"))
        .unwrap_or_default()
}

/// Extract recognized vanilla 1.8.9 enchantments strictly from `"StoredEnchantments"` (enchanted books).
pub fn extract_stored_enchantments(stack: &ItemStack) -> Vec<TypedEnchantment> {
    stack
        .nbt
        .as_ref()
        .map(|nbt| extract_enchantments_from_nbt(nbt, "StoredEnchantments"))
        .unwrap_or_default()
}

/// Return the highest level of `id` present in either `"ench"` or `"StoredEnchantments"` (`0` if absent).
#[cfg(test)]
fn enchantment_level(stack: &ItemStack, id: EnchantmentId) -> i16 {
    extract_enchantments(stack)
        .into_iter()
        .filter(|e| e.id == id && e.level > 0)
        .map(|e| e.level)
        .max()
        .unwrap_or(0)
}

/// Return the highest active level of `id` strictly in `"ench"` (`0` if absent).
///
/// Used by combat, armor, and tool formulas because `"StoredEnchantments"` on enchanted books
/// do not confer active bonuses when held or worn.
pub fn applied_enchantment_level(stack: &ItemStack, id: EnchantmentId) -> i16 {
    extract_applied_enchantments(stack)
        .into_iter()
        .filter(|e| e.id == id && e.level > 0)
        .map(|e| e.level)
        .max()
        .unwrap_or(0)
}

// ============================================================================
// 2. Exact 1.8.9 Melee & Bow Damage Calculation
// ============================================================================

/// Base unarmed player attack damage in 1.8.9 (`SharedMonsterAttributes.attackDamage` on players).
pub const BASE_FIST_DAMAGE: f32 = 1.0;

/// Target creature attribute (`net.minecraft.entity.EnumCreatureAttribute`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CreatureAttribute {
    #[default]
    Undefined,
    /// Zombies, Skeletons, Wither Skeletons, Zombie Pigmen, Wither.
    Undead,
    /// Spiders, Cave Spiders, Silverfish, Endermites.
    Arthropod,
}

/// Return the item's `generic.attackDamage` attribute bonus in Minecraft 1.8.9
/// (added on top of the player's `1.0` base fist damage).
///
/// Exact 1.8.9 `ItemSword` / `ItemAxe` / `ItemPickaxe` / `ItemSpade` values:
/// - Swords: Wood/Gold `+4`, Stone `+5`, Iron `+6`, Diamond `+7`
/// - Axes: Wood/Gold `+3`, Stone `+4`, Iron `+5`, Diamond `+6`
/// - Pickaxes: Wood/Gold `+2`, Stone `+3`, Iron `+4`, Diamond `+5`
/// - Shovels: Wood/Gold `+1`, Stone `+2`, Iron `+3`, Diamond `+4`
/// - Fist / Hoes / Other items: `+0`
pub const fn weapon_damage_bonus(item_id: i16) -> f32 {
    match item_id {
        // Swords (4.0 + material.damageVsEntity)
        268 | 283 => 4.0, // wooden_sword, golden_sword
        272 => 5.0,       // stone_sword
        267 => 6.0,       // iron_sword
        276 => 7.0,       // diamond_sword

        // Axes (3.0 + material.damageVsEntity)
        271 | 286 => 3.0, // wooden_axe, golden_axe
        275 => 4.0,       // stone_axe
        258 => 5.0,       // iron_axe
        279 => 6.0,       // diamond_axe

        // Pickaxes (2.0 + material.damageVsEntity)
        270 | 285 => 2.0, // wooden_pickaxe, golden_pickaxe
        274 => 3.0,       // stone_pickaxe
        257 => 4.0,       // iron_pickaxe
        278 => 5.0,       // diamond_pickaxe

        // Shovels (1.0 + material.damageVsEntity)
        269 | 284 => 1.0, // wooden_shovel, golden_shovel
        273 => 2.0,       // stone_shovel
        256 => 3.0,       // iron_shovel
        277 => 4.0,       // diamond_shovel

        _ => 0.0,
    }
}

/// Return total base melee attack damage (`1.0` fist + weapon attribute bonus) for a held item ID.
///
/// Exact 1.8.9 totals:
/// - Fist / non-weapon: `1.0`
/// - Wooden / Golden Sword: `5.0` (`4 + 1`)
/// - Stone Sword: `6.0` (`5 + 1`)
/// - Iron Sword: `7.0` (`6 + 1`)
/// - Diamond Sword: `8.0` (`7 + 1`)
#[cfg(test)]
#[inline]
const fn weapon_base_damage(item_id: i16) -> f32 {
    BASE_FIST_DAMAGE + weapon_damage_bonus(item_id)
}

/// Attacker state needed to determine whether a 1.8.9 melee strike is a critical hit.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CritConditions {
    /// Player's `fallDistance` (`> 0.0` required for a crit).
    pub fall_distance: f32,
    pub on_ground: bool,
    pub on_ladder: bool,
    pub in_water: bool,
    pub blinded: bool,
    pub riding: bool,
}

impl CritConditions {
    /// Convenience constructor for a valid critical-hit state (falling in mid-air).
    pub const fn falling_crit() -> Self {
        Self {
            fall_distance: 0.5,
            on_ground: false,
            on_ladder: false,
            in_water: false,
            blinded: false,
            riding: false,
        }
    }

    /// Convenience constructor for a normal grounded hit (not a crit).
    pub const fn grounded() -> Self {
        Self {
            fall_distance: 0.0,
            on_ground: true,
            on_ladder: false,
            in_water: false,
            blinded: false,
            riding: false,
        }
    }

    /// Return `true` if all vanilla 1.8.9 critical-hit preconditions are met
    /// (`EntityPlayer.attackTargetEntityWithCurrentItem`).
    #[inline]
    pub fn is_critical(self) -> bool {
        self.fall_distance > 0.0
            && !self.on_ground
            && !self.on_ladder
            && !self.in_water
            && !self.blinded
            && !self.riding
    }
}

/// Full input context for [`compute_melee_damage`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeleeAttackContext<'a> {
    /// Held item (`None` = bare fist).
    pub weapon: Option<&'a ItemStack>,
    /// Target's creature attribute (for Smite / Bane of Arthropods).
    pub target_attribute: CreatureAttribute,
    /// Critical hit state.
    pub crit: CritConditions,
    /// Signed Strength potion level (`0` = none or amplifier `-1`, `1` = Strength I `+130%`, `2` = Strength II `+260%`).
    pub strength_level: i32,
    /// Signed Weakness potion level (`0` = none or amplifier `-1`, `1` = Weakness I `-0.5`, `2` = Weakness II `-1.0`).
    pub weakness_level: i32,
    /// Whether the attacker is currently sprinting (`+1` effective Knockback level).
    pub is_sprinting: bool,
    /// Attacker's horizontal yaw in degrees (`0` = +Z South, `90` = -X West).
    pub attacker_yaw_deg: f32,
}

impl<'a> MeleeAttackContext<'a> {
    /// Construct a default grounded melee attack with the given optional weapon.
    pub const fn new(weapon: Option<&'a ItemStack>) -> Self {
        Self {
            weapon,
            target_attribute: CreatureAttribute::Undefined,
            crit: CritConditions::grounded(),
            strength_level: 0,
            weakness_level: 0,
            is_sprinting: false,
            attacker_yaw_deg: 0.0,
        }
    }
}

/// Output of [`compute_melee_damage`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeleeDamageResult {
    /// Base damage after weapon attribute, Weakness (`-0.5 * lvl`), and Strength (`+130% * lvl`),
    /// clamped `>= 0.0` (before crit and enchantments).
    pub attribute_damage: f32,
    /// Enchantment bonus (`Sharpness` + `Smite` + `Bane of Arthropods`), not scaled by crit or Strength.
    pub enchantment_bonus: f32,
    /// Whether the strike qualified as a critical hit (`attribute_damage > 0.0` and crit conditions met).
    pub is_critical: bool,
    /// Final pre-armor melee damage (`attribute_damage * (1.5 if crit) + enchantment_bonus`).
    pub total_damage: f32,
    /// Fire Aspect burn duration in ticks (`80 * fire_aspect_level`, i.e. `4 * level` seconds).
    pub fire_aspect_ticks: u32,
    /// Effective knockback level (`knockback_ench_level + (1 if sprinting)`).
    pub effective_knockback_level: i16,
    /// Knockback impulse vector `[vx, vy, vz]` (`+0.5 * effective_level` horizontal, `+0.1` vertical).
    pub knockback_impulse: [f64; 3],
}

/// Compute exact 1.8.9 enchantment damage bonus (`EnchantmentHelper.func_152377_a`) for a held weapon.
///
/// - Sharpness: `+1.25 * level` (exact 1.8.9 formula, NOT 1.9+!)
/// - Smite: `+2.5 * level` vs [`CreatureAttribute::Undead`]
/// - Bane of Arthropods: `+2.5 * level` vs [`CreatureAttribute::Arthropod`]
pub fn weapon_enchantment_bonus(weapon: &ItemStack, target: CreatureAttribute) -> f32 {
    let mut bonus = 0.0f32;
    for ench in extract_applied_enchantments(weapon) {
        if ench.level <= 0 {
            continue;
        }
        let lvl = ench.level as f32;
        match ench.id {
            EnchantmentId::Sharpness => bonus += 1.25 * lvl,
            EnchantmentId::Smite if target == CreatureAttribute::Undead => bonus += 2.5 * lvl,
            EnchantmentId::BaneOfArthropods if target == CreatureAttribute::Arthropod => {
                bonus += 2.5 * lvl
            }
            _ => {}
        }
    }
    bonus
}

/// Compute exact Minecraft 1.8.9 melee damage (`EntityPlayer.attackTargetEntityWithCurrentItem`).
///
/// Formula order (verified against vanilla 1.8.9):
/// 1. `base = 1.0 + weapon_damage_bonus(item_id) - 0.5 * weakness_level` (operation 0 additive).
/// 2. `attr = (base * (1.0 + 1.3 * strength_level)).max(0.0)` (operation 2 multiplicative Strength).
/// 3. `ench = Sharpness(1.25 * lvl) + Smite(2.5 * lvl if Undead) + BoA(2.5 * lvl if Arthropod)`.
/// 4. If critical and `attr > 0.0`, `attr_after_crit = attr * 1.5` (enchantment bonus is NOT critted).
/// 5. `total_damage = attr_after_crit + ench`.
pub fn compute_melee_damage(ctx: &MeleeAttackContext<'_>) -> MeleeDamageResult {
    compute_melee_damage_with_attributes(ctx, ctx.weapon)
}

/// Equipment attribute modifiers are refreshed in EntityLivingBase.onUpdate.
/// Enchantment effects, durability and Fire Aspect use the selected item immediately.
pub fn compute_melee_damage_with_attributes(
    ctx: &MeleeAttackContext<'_>,
    equipped: Option<&ItemStack>,
) -> MeleeDamageResult {
    // Check vanilla ItemStack.getAttributeModifiers() (`ItemStack.java:674-692`):
    // If `tag.AttributeModifiers` (TAG_List) is present on the weapon, it replaces
    // the item's default attackDamage modifier; otherwise use the item's built-in bonus.
    let mut op0_add = -0.5 * f64::from(ctx.weakness_level);
    let mut op1_add_pct = 0.0f64;
    let mut op2_mult = 1.0 + 1.3 * f64::from(ctx.strength_level);

    if let Some(stack) = equipped.filter(|s| !s.is_empty()) {
        if let Some(mods) = stack
            .nbt
            .as_ref()
            .and_then(|nbt| nbt.get_list("AttributeModifiers"))
        {
            for entry in mods {
                let NbtTag::Compound(c) = entry else {
                    continue;
                };
                if c.get_string("AttributeName") != Some("generic.attackDamage") {
                    continue;
                }
                let amount = match c.get("Amount") {
                    Some(NbtTag::Double(v)) => *v,
                    Some(NbtTag::Float(v)) => f64::from(*v),
                    Some(NbtTag::Long(v)) => *v as f64,
                    Some(NbtTag::Int(v)) => f64::from(*v),
                    Some(NbtTag::Short(v)) => f64::from(*v),
                    Some(NbtTag::Byte(v)) => f64::from(*v),
                    _ => 0.0,
                };
                let op = c
                    .get("Operation")
                    .and_then(NbtTag::as_i32_lossy)
                    .unwrap_or(0);
                match op {
                    0 => op0_add += amount,
                    1 => op1_add_pct += amount,
                    2 => op2_mult *= 1.0 + amount,
                    _ => {}
                }
            }
        } else {
            op0_add += f64::from(weapon_damage_bonus(stack.item_id));
        }
    }

    // Vanilla ModifiableAttributeInstance.computeValue():
    // d0 = base + sum(op0); d1 = d0 * (1 + sum(op1)) * prod(1 + op2); clamp [0, 2048].
    let d0 = f64::from(BASE_FIST_DAMAGE) + op0_add;
    let d1 = d0 * (1.0 + op1_add_pct) * op2_mult;
    let attribute_damage = (d1 as f32).clamp(0.0, 2048.0);

    let (enchantment_bonus, kb_ench, fire_aspect_lvl) = match ctx.weapon {
        Some(stack) if !stack.is_empty() => (
            weapon_enchantment_bonus(stack, ctx.target_attribute),
            applied_enchantment_level(stack, EnchantmentId::Knockback),
            applied_enchantment_level(stack, EnchantmentId::FireAspect),
        ),
        _ => (0.0, 0, 0),
    };

    // Vanilla EntityPlayer.attackTargetEntityWithCurrentItem (EntityPlayer.java:956):
    // `if (var2 > 0.0F || var4 > 0.0F)` — when both attribute_damage and enchantment_bonus are <= 0,
    // the strike does not land (no crit, no knockback, no Fire Aspect).
    if attribute_damage <= 0.0 && enchantment_bonus <= 0.0 {
        return MeleeDamageResult {
            attribute_damage,
            enchantment_bonus,
            is_critical: false,
            total_damage: 0.0,
            fire_aspect_ticks: 0,
            effective_knockback_level: 0,
            knockback_impulse: [0.0, 0.0, 0.0],
        };
    }

    // EntityPlayer.java:957-966: `is_critical` is computed independently of `var2 > 0.0F`;
    // only the `1.5x` attribute damage multiplier is gated by `attribute_damage > 0.0`.
    let is_critical = ctx.crit.is_critical();
    let attr_after_crit = if is_critical && attribute_damage > 0.0 {
        attribute_damage * 1.5
    } else {
        attribute_damage
    };
    let total_damage = attr_after_crit + enchantment_bonus;

    let effective_knockback_level = kb_ench + i16::from(ctx.is_sprinting);
    let knockback_impulse =
        compute_knockback_impulse(ctx.attacker_yaw_deg, kb_ench, ctx.is_sprinting);

    let fire_aspect_ticks = if fire_aspect_lvl > 0 {
        (fire_aspect_lvl as u32) * 80
    } else {
        0
    };

    MeleeDamageResult {
        attribute_damage,
        enchantment_bonus,
        is_critical,
        total_damage,
        fire_aspect_ticks,
        effective_knockback_level,
        knockback_impulse,
    }
}

/// Convert a raw Protocol 47 `u8` potion amplifier byte into its exact signed vanilla 1.8.9
/// 1-based level (`(raw_amp as i8) as i32 + 1`, so `0 -> 1`, `255 (-1i8) -> 0`, `254 (-2i8) -> -1`).
#[inline]
pub const fn signed_potion_level(raw_amplifier: u8) -> i32 {
    (raw_amplifier as i8) as i32 + 1
}

/// Exact vanilla 1.8.9 `MathHelper.sin(float)` 65536-entry LUT evaluation.
#[inline]
fn math_helper_sin(rad: f32) -> f32 {
    let idx = ((rad * 10430.378_f32) as i32) & 65535;
    ((idx as f64) * std::f64::consts::PI * 2.0 / 65536.0).sin() as f32
}

/// Exact vanilla 1.8.9 `MathHelper.cos(float)` 65536-entry LUT evaluation.
#[inline]
fn math_helper_cos(rad: f32) -> f32 {
    let idx = ((rad * 10430.378_f32 + 16384.0_f32) as i32) & 65535;
    ((idx as f64) * std::f64::consts::PI * 2.0 / 65536.0).sin() as f32
}

/// Compute exact 1.8.9 melee Knockback impulse vector `[vx, vy, vz]`.
///
/// Mirrors `EntityPlayer.attackTargetEntityWithCurrentItem` (`EntityPlayer.java:982-986`):
/// - `effective_level = knockback_level + (1 if is_sprinting)`
/// - If `effective_level <= 0`: `[0.0, 0.0, 0.0]`
/// - Otherwise: `(-MathHelper.sin(yaw * 3.1415927F / 180.0F) * level * 0.5F, 0.1, MathHelper.cos(...) * level * 0.5F)`.
pub fn compute_knockback_impulse(
    attacker_yaw_deg: f32,
    knockback_level: i16,
    is_sprinting: bool,
) -> [f64; 3] {
    let level = knockback_level.max(0) + i16::from(is_sprinting);
    if level <= 0 {
        return [0.0, 0.0, 0.0];
    }
    let yaw_rad = attacker_yaw_deg * 3.1415927_f32 / 180.0_f32;
    let level_f = level as f32;
    let kx = f64::from(-math_helper_sin(yaw_rad) * level_f * 0.5_f32);
    let kz = f64::from(math_helper_cos(yaw_rad) * level_f * 0.5_f32);
    [kx, 0.1, kz]
}

/// Vanilla 1.8.9 `EntityArrow.onUpdate` Punch knockback horizontal scale (`(double)0.6F`).
pub const VANILLA_PUNCH_KNOCKBACK_SCALE: f64 = 0.6000000238418579;

/// Compute exact 1.8.9 bow Punch impulse vector `[vx, vy, vz]` along the arrow's horizontal travel
/// direction `(arrow_vx, arrow_vz)` (`EntityArrow.onUpdate`).
///
/// Uses vanilla `0.6000000238418579 * punch_level` (`(double)0.6F`) horizontal along the
/// normalized XZ direction and `+0.1` vertical.
pub fn compute_punch_impulse(arrow_vx: f64, arrow_vz: f64, punch_level: i16) -> [f64; 3] {
    compute_punch_impulse_with_scale(arrow_vx, arrow_vz, punch_level, VANILLA_PUNCH_KNOCKBACK_SCALE)
}

/// Compute raw vanilla `EntityArrow.onUpdate` Punch impulse (`0.6000000238418579 * level`
/// horizontal + `0.1` vertical).
pub fn compute_punch_impulse_vanilla_arrow(
    arrow_vx: f64,
    arrow_vz: f64,
    punch_level: i16,
) -> [f64; 3] {
    compute_punch_impulse(arrow_vx, arrow_vz, punch_level)
}

fn compute_punch_impulse_with_scale(
    arrow_vx: f64,
    arrow_vz: f64,
    punch_level: i16,
    scale: f64,
) -> [f64; 3] {
    if punch_level <= 0 {
        return [0.0, 0.0, 0.0];
    }
    let horiz_len = (arrow_vx * arrow_vx + arrow_vz * arrow_vz).sqrt();
    if horiz_len <= 0.0 {
        return [0.0, 0.0, 0.0];
    }
    let factor = (punch_level as f64) * scale / horiz_len;
    [arrow_vx * factor, 0.1, arrow_vz * factor]
}

/// Output of [`compute_bow_damage`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BowDamageResult {
    /// Normalized pull factor `f = ((t/20)^2 + 2*(t/20)) / 3`, clamped to `1.0` (`0.0` if `< 0.1`).
    pub charge: f32,
    /// Arrow launch speed in blocks/tick (`charge * 3.0`).
    pub launch_speed: f32,
    /// Base `EntityArrow.damage` (`2.0`, or `2.5 + 0.5 * power_level` when Power > 0).
    pub arrow_base_damage: f64,
    /// True when fully drawn (`charge >= 1.0`, i.e. `charge_ticks >= 20`).
    pub is_critical: bool,
    /// Minimum damage on impact (`ceil(speed * arrow_base_damage)`).
    pub min_damage: i32,
    /// Maximum damage on impact (`min_damage + (min_damage / 2 + 1)` if critical).
    pub max_damage: i32,
    /// Expected damage on impact (mean over vanilla `rand.nextInt(k / 2 + 2)` when critical).
    pub expected_damage: f32,
    /// Rolled damage using the caller's optional `crit_roll` in `[0.0, 1.0)` (or `min_damage` if `None` and non-crit, `expected_damage` rounded if `None`? Stored as exact `f32`).
    pub rolled_damage: f32,
    /// Flame burn duration in ticks (`100` ticks = 5s if Flame > 0, else `0`).
    pub flame_fire_ticks: u32,
    /// Punch enchantment level.
    pub punch_level: i16,
    /// Whether Infinity is present (no arrow consumed).
    pub has_infinity: bool,
}

/// Compute exact Minecraft 1.8.9 bow charge progress (`ItemBow.onPlayerStoppedUsing`).
///
/// Returns `0.0` if the draw is below the `0.1` firing threshold (`charge_ticks < 2`),
/// otherwise `((t / 20)^2 + 2 * (t / 20)) / 3` clamped to `1.0`.
pub fn bow_charge_factor(charge_ticks: u32) -> f32 {
    let t = (charge_ticks as f32) / 20.0;
    let f = (t * t + t * 2.0) / 3.0;
    if f < 0.1 {
        0.0
    } else {
        f.min(1.0)
    }
}

/// Compute exact Minecraft 1.8.9 bow/arrow damage (`ItemBow.onPlayerStoppedUsing` + `EntityArrow.onUpdate`).
///
/// - `charge_ticks`: number of ticks the bow was held (full charge at `>= 20` ticks).
/// - `impact_speed_override`: optional actual arrow speed at impact (blocks/tick); if `None`,
///   uses the launch speed `charge * 3.0`.
/// - `crit_roll`: optional random roll in `[0.0, 1.0)` selecting the vanilla integer crit bonus
///   `rand.nextInt(k / 2 + 2)`; if `None`, `rolled_damage` equals `expected_damage`.
pub fn compute_bow_damage(
    bow: &ItemStack,
    charge_ticks: u32,
    impact_speed_override: Option<f32>,
    crit_roll: Option<f32>,
) -> BowDamageResult {
    let charge = bow_charge_factor(charge_ticks);
    let power_lvl = applied_enchantment_level(bow, EnchantmentId::Power);
    let punch_level = applied_enchantment_level(bow, EnchantmentId::Punch);
    let flame_lvl = applied_enchantment_level(bow, EnchantmentId::Flame);
    let has_infinity = applied_enchantment_level(bow, EnchantmentId::Infinity) > 0;
    let flame_fire_ticks = if flame_lvl > 0 { 100 } else { 0 };

    if charge <= 0.0 && impact_speed_override.is_none() {
        return BowDamageResult {
            charge: 0.0,
            launch_speed: 0.0,
            arrow_base_damage: 2.0,
            is_critical: false,
            min_damage: 0,
            max_damage: 0,
            expected_damage: 0.0,
            rolled_damage: 0.0,
            flame_fire_ticks,
            punch_level,
            has_infinity,
        };
    }

    let launch_speed = charge * 3.0;
    let speed = impact_speed_override.unwrap_or(launch_speed).max(0.0);

    // Vanilla ItemBow: base arrow damage = 2.0; if Power > 0: += power * 0.5 + 0.5
    let arrow_base_damage = if power_lvl > 0 {
        2.0 + (power_lvl as f64) * 0.5 + 0.5
    } else {
        2.0
    };

    let is_critical = charge >= 1.0;
    let k = ((speed as f64) * arrow_base_damage).ceil() as i32;

    if is_critical {
        // Vanilla EntityArrow: k += rand.nextInt(k / 2 + 2)
        // nextInt(n) yields uniform integer in 0..=(n - 1), so bonus in 0..=(k / 2 + 1)
        let bound = (k / 2 + 2).max(1);
        let max_bonus = bound - 1;
        let min_damage = k;
        let max_damage = k + max_bonus;
        let expected_damage = (k as f32) + (max_bonus as f32) * 0.5;
        let rolled_damage = match crit_roll {
            Some(r) => {
                let clamped = r.clamp(0.0, 1.0 - f32::EPSILON);
                let bonus = ((clamped * (bound as f32)).floor() as i32).min(max_bonus);
                (k + bonus) as f32
            }
            None => expected_damage,
        };

        BowDamageResult {
            charge,
            launch_speed,
            arrow_base_damage,
            is_critical,
            min_damage,
            max_damage,
            expected_damage,
            rolled_damage,
            flame_fire_ticks,
            punch_level,
            has_infinity,
        }
    } else {
        BowDamageResult {
            charge,
            launch_speed,
            arrow_base_damage,
            is_critical,
            min_damage: k,
            max_damage: k,
            expected_damage: k as f32,
            rolled_damage: k as f32,
            flame_fire_ticks,
            punch_level,
            has_infinity,
        }
    }
}

// ============================================================================
// 3. Exact 1.8.9 Armor & Protection EPF Formula
// ============================================================================

/// Return the vanilla 1.8.9 defense points (`ItemArmor.damageReduceAmount`) for an armor item ID
/// (`0` for non-armor items).
///
/// Full-set totals:
/// - Leather: `1 + 3 + 2 + 1 = 7` (28%)
/// - Gold: `2 + 5 + 3 + 1 = 11` (44%)
/// - Chainmail: `2 + 5 + 4 + 1 = 12` (48%)
/// - Iron: `2 + 6 + 5 + 2 = 15` (60%)
/// - Diamond: `3 + 8 + 6 + 3 = 20` (80%)
pub const fn armor_points(item_id: i16) -> i32 {
    match item_id {
        // Leather (298..=301)
        298 => 1, // leather_helmet
        299 => 3, // leather_chestplate
        300 => 2, // leather_leggings
        301 => 1, // leather_boots

        // Chainmail (302..=305)
        302 => 2, // chainmail_helmet
        303 => 5, // chainmail_chestplate
        304 => 4, // chainmail_leggings
        305 => 1, // chainmail_boots

        // Iron (306..=309)
        306 => 2, // iron_helmet
        307 => 6, // iron_chestplate
        308 => 5, // iron_leggings
        309 => 2, // iron_boots

        // Diamond (310..=313)
        310 => 3, // diamond_helmet
        311 => 8, // diamond_chestplate
        312 => 6, // diamond_leggings
        313 => 3, // diamond_boots

        // Gold (314..=317)
        314 => 2, // golden_helmet
        315 => 5, // golden_chestplate
        316 => 3, // golden_leggings
        317 => 1, // golden_boots

        _ => 0,
    }
}

/// Return `true` if `item_id` is a helmet (`leather`/`chainmail`/`iron`/`diamond`/`golden`).
#[inline]
pub const fn is_helmet(item_id: i16) -> bool {
    matches!(item_id, 298 | 302 | 306 | 310 | 314)
}

/// Return `true` if `item_id` is a chestplate.
#[inline]
pub const fn is_chestplate(item_id: i16) -> bool {
    matches!(item_id, 299 | 303 | 307 | 311 | 315)
}

/// Return `true` if `item_id` is leggings.
#[inline]
pub const fn is_leggings(item_id: i16) -> bool {
    matches!(item_id, 300 | 304 | 308 | 312 | 316)
}

/// Return `true` if `item_id` is boots.
#[inline]
pub const fn is_boots(item_id: i16) -> bool {
    matches!(item_id, 301 | 305 | 309 | 313 | 317)
}

/// Sum total vanilla armor defense points across worn armor slots (typically `[helmet, chest, legs, boots]`).
pub fn total_armor_points(armor: &[Option<&ItemStack>]) -> i32 {
    armor
        .iter()
        .filter_map(|slot| *slot)
        .filter(|stack| !stack.is_empty())
        .map(|stack| armor_points(stack.item_id))
        .sum()
}

/// Minecraft 1.8.9 `DamageSource` classification governing blocking, armor, Resistance, and EPF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DamageSourceKind {
    /// Standard melee attack (blockable, armor + Protection apply).
    Melee,
    /// Arrow / snowball projectile (blockable, armor + Protection + Projectile Protection).
    Projectile,
    /// Fireball projectile (`causeFireballDamage`: blockable, armor + Protection + Fire Protection + Projectile Protection).
    FireProjectile,
    /// Thorns enchantment / Guardian spikes (`causeThornsDamage`: magic, NOT armor-bypassing — armor + Protection apply).
    Thorns,
    /// TNT / Creeper / Ghast explosion (blockable, armor + Protection + Blast Protection).
    Explosion,
    /// Standing in fire or lava (`inFire` / `lava`: armor + Protection + Fire Protection apply).
    FireOrLava,
    /// Burning tick (`onFire`: bypasses armor, Protection + Fire Protection apply).
    OnFire,
    /// Fall damage (`fall`: bypasses armor, Protection + Feather Falling apply).
    Fall,
    /// Potion of Harming / Poison / Thorns (`magic`: bypasses armor, Protection + Resistance apply).
    Magic,
    /// Drowning / suffocation / Wither (`bypasses_armor`, Protection + Resistance apply).
    DrownOrSuffocation,
    /// Starvation (`starve`: bypasses armor, Resistance, and Protection).
    Starve,
    /// Void (`outOfWorld`: bypasses armor, Resistance, and Protection).
    Void,
}

impl DamageSourceKind {
    /// Return `true` if this source bypasses base armor AND sword blocking (`isUnblockable`).
    pub const fn bypasses_armor(self) -> bool {
        matches!(
            self,
            Self::OnFire
                | Self::Fall
                | Self::Magic
                | Self::DrownOrSuffocation
                | Self::Starve
                | Self::Void
        )
    }

    /// Return `true` if this source ignores the Resistance potion effect in vanilla 1.8.9
    /// (`EntityLivingBase.applyPotionDamageCalculations`: early return on `isDamageAbsolute()`
    /// for `Starve`, plus explicit `var1 != DamageSource.outOfWorld` guard for `Void`).
    pub const fn ignores_resistance(self) -> bool {
        matches!(self, Self::Starve | Self::Void)
    }

    /// Return `true` if this source ignores Protection enchantment EPF in vanilla 1.8.9
    /// (`EntityLivingBase.applyPotionDamageCalculations` skips `isDamageAbsolute()` for `Starve`,
    /// and `EnchantmentProtection.calcModifierDamage` returns `0` on `canHarmInCreative()` for `Void`).
    pub const fn ignores_epf(self) -> bool {
        matches!(self, Self::Starve | Self::Void)
    }

    /// Return `true` if this source ignores both Resistance and Protection EPF (`isDamageAbsolute` or `outOfWorld`).
    pub const fn ignores_resistance_and_epf(self) -> bool {
        self.ignores_resistance() && self.ignores_epf()
    }

    /// Return `true` if sword blocking applies in 1.8.9 (`!damageSrc.isUnblockable()`).
    pub const fn can_be_sword_blocked(self) -> bool {
        !self.bypasses_armor()
    }
}

/// Compute the 1.8.9 Enchantment Protection Factor (EPF) contributed by a single enchantment
/// on one armor piece (`EnchantmentProtection.calcModifierDamage`).
///
/// Vanilla 1.8.9 formula (`f = (6 + level^2) / 3.0`):
/// - `Protection` (all non-void/non-starve): `floor(f * 0.75)` -> `[1, 2, 3, 5]` for lv 1..=4
/// - `FireProtection` (fire/lava): `floor(f * 1.25)` -> `[2, 4, 6, 9]` for lv 1..=4
/// - `FeatherFalling` (fall): `floor(f * 2.5)` -> `[5, 8, 12, 18]` for lv 1..=4
/// - `BlastProtection` (explosion): `floor(f * 1.5)` -> `[3, 5, 7, 11]` for lv 1..=4
/// - `ProjectileProtection` (projectile): `floor(f * 1.5)` -> `[3, 5, 7, 11]` for lv 1..=4
pub fn protection_enchantment_epf(
    ench: EnchantmentId,
    level: i16,
    source: DamageSourceKind,
) -> i32 {
    if level <= 0 || source.ignores_epf() {
        return 0;
    }
    let lvl = level as f32;
    let f = (6.0 + lvl * lvl) / 3.0;
    match ench {
        EnchantmentId::Protection => (f * 0.75).floor() as i32,
        EnchantmentId::FireProtection
            if matches!(
                source,
                DamageSourceKind::FireOrLava
                    | DamageSourceKind::OnFire
                    | DamageSourceKind::FireProjectile
            ) =>
        {
            (f * 1.25).floor() as i32
        }
        EnchantmentId::FeatherFalling if source == DamageSourceKind::Fall => {
            (f * 2.5).floor() as i32
        }
        EnchantmentId::BlastProtection if source == DamageSourceKind::Explosion => {
            (f * 1.5).floor() as i32
        }
        EnchantmentId::ProjectileProtection
            if matches!(
                source,
                DamageSourceKind::Projectile | DamageSourceKind::FireProjectile
            ) =>
        {
            (f * 1.5).floor() as i32
        }
        _ => 0,
    }
}

/// Compute total raw EPF summed across all equipped armor pieces (before the 25 cap).
pub fn total_armor_epf(armor: &[Option<&ItemStack>], source: DamageSourceKind) -> i32 {
    if source.ignores_epf() {
        return 0;
    }
    let mut sum = 0i32;
    for slot in armor {
        let Some(stack) = *slot else {
            continue;
        };
        if stack.is_empty() {
            continue;
        }
        for ench in extract_applied_enchantments(stack) {
            sum += protection_enchantment_epf(ench.id, ench.level, source);
        }
    }
    sum
}

/// Input parameters for [`compute_damage_after_armor_and_enchants`].
#[derive(Debug, Clone, Copy)]
pub struct DefenseContext<'a> {
    /// Equipped armor pieces (typically 4 slots: helmet, chestplate, leggings, boots).
    pub armor: &'a [Option<&'a ItemStack>],
    /// Incoming damage source category.
    pub source: DamageSourceKind,
    /// Signed Resistance potion level (`0` = none or amplifier `-1`, `1` = Resistance I `-20%`, ..., `5` = `-100%`, negative = extra damage).
    pub resistance_level: i32,
    /// Whether the defender is actively sword-blocking (`(damage + 1.0) * 0.5`).
    pub is_sword_blocking: bool,
    /// Optional EPF random roll factor in `[0.0, 1.0]` (`0.0` = minimum 50% roll, `1.0` = maximum 100% roll).
    /// When `None`, `rolled_damage` equals the exact analytical expectation `expected_damage`.
    pub epf_roll: Option<f32>,
}

/// Detailed result of [`compute_damage_after_armor_and_enchants`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageMitigationResult {
    /// Original incoming damage.
    pub raw_damage: f32,
    /// Damage after 1.8.9 sword blocking (`(damage + 1.0) * 0.5` if blockable and blocking).
    pub after_blocking: f32,
    /// Total armor defense points (`0..=20` for vanilla armor).
    pub armor_points: i32,
    /// Damage after base armor reduction (`4%` per armor point, up to `80%` for 20 pts).
    pub after_armor: f32,
    /// Damage after Resistance potion (`20%` per level).
    pub after_resistance: f32,
    /// Raw summed EPF across all armor pieces (before the 25 cap).
    pub raw_epf: i32,
    /// Capped EPF (`min(raw_epf, 25)`).
    pub capped_epf: i32,
    /// Minimum possible post-roll effective EPF (`min(ceil(capped_epf / 2), 20)`).
    pub min_effective_epf: i32,
    /// Maximum possible post-roll effective EPF (`min(capped_epf, 20)`).
    pub max_effective_epf: i32,
    /// Exact analytical expected post-roll effective EPF over vanilla's discrete uniform roll.
    pub expected_effective_epf: f32,
    /// Minimum final damage (best-case EPF mitigation roll).
    pub min_damage: f32,
    /// Maximum final damage (worst-case EPF mitigation roll).
    pub max_damage: f32,
    /// Exact analytical expected final damage across vanilla's EPF roll distribution.
    pub expected_damage: f32,
    /// Final damage for the provided `epf_roll` (or `expected_damage` when `epf_roll` is `None`).
    pub rolled_damage: f32,
}

/// Sword blocking happens before durability loss and armor reduction.
#[inline]
pub fn damage_after_blocking(raw_damage: f32, source: DamageSourceKind, blocking: bool) -> f32 {
    if blocking && source.can_be_sword_blocked() && raw_damage > 0.0 {
        (raw_damage + 1.0) * 0.5
    } else {
        raw_damage
    }
}

fn base_armor_and_resistance(
    after_blocking: f32,
    armor_pts: i32,
    source: DamageSourceKind,
    resistance_level: i32,
) -> (f32, f32) {
    let after_armor = if source.bypasses_armor() {
        after_blocking
    } else {
        let clamped_armor = armor_pts.clamp(0, 25);
        after_blocking * ((25 - clamped_armor) as f32) / 25.0
    };

    // Step 3: Resistance potion (EntityLivingBase.applyPotionDamageCalculations, lines 874-882)
    let after_resistance =
        if resistance_level != 0 && !source.ignores_resistance() {
            let reduction_pts = resistance_level.saturating_mul(5);
            let remaining = (25 - reduction_pts).max(0);
            (after_armor * (remaining as f32) / 25.0).max(0.0)
        } else {
            after_armor
        };

    (after_armor, after_resistance)
}

fn epf_roll_range(capped_epf: i32) -> (i32, i32) {
    ((capped_epf + 1) >> 1, (capped_epf >> 1) + 1)
}

/// Resolve a live hit with armor points sampled before wear. Java applies the
/// enchantments on the pieces still equipped after InventoryPlayer.damageArmor.
pub fn rolled_damage_after_wear(
    after_blocking: f32,
    armor_points: i32,
    remaining_armor: &[Option<&ItemStack>],
    source: DamageSourceKind,
    resistance_level: i32,
    rng: &mut crate::commands_and_loot::JavaRandom,
) -> f32 {
    let (_, damage) = base_armor_and_resistance(after_blocking, armor_points, source, resistance_level);
    if damage <= 0.0 || source.ignores_epf() {
        return damage;
    }
    let epf = total_armor_epf(remaining_armor, source).clamp(0, 25);
    let (min, count) = epf_roll_range(epf);
    let effective = (min + rng.next_int(count as u32) as i32).min(20);
    if effective == 0 {
        damage
    } else {
        damage * (25 - effective) as f32 / 25.0
    }
}

/// Compute exact Minecraft 1.8.9 damage mitigation through:
/// 1. Sword blocking: `(damage + 1.0) * 0.5` (if blockable and blocking)
/// 2. Base armor points: `damage * (25 - armor_points) / 25` (`4%` per point, up to `80%` for full diamond)
/// 3. Resistance potion: `damage * (25 - 5 * resistance_level) / 25` (`20%` per level)
/// 4. Protection EPF: summed EPF capped at `25`, rolled uniformly in `[ceil(epf / 2) ..= epf]`
///    (50%–100% roll), then capped at `20` (up to `80%` further reduction: `damage * (25 - k) / 25`).
pub fn compute_damage_after_armor_and_enchants(
    raw_damage: f32,
    ctx: &DefenseContext<'_>,
) -> DamageMitigationResult {
    let raw_damage = raw_damage.max(0.0);

    let after_blocking = damage_after_blocking(raw_damage, ctx.source, ctx.is_sword_blocking);
    let armor_pts = total_armor_points(ctx.armor);
    let (after_armor, after_resistance) =
        base_armor_and_resistance(after_blocking, armor_pts, ctx.source, ctx.resistance_level);

    // Step 4: Protection EPF (EnchantmentHelper.getEnchantmentModifierDamage + applyPotionDamageCalculations)
    let raw_epf = total_armor_epf(ctx.armor, ctx.source);
    let capped_epf = raw_epf.clamp(0, 25);

    if capped_epf == 0 || after_resistance <= 0.0 {
        return DamageMitigationResult {
            raw_damage,
            after_blocking,
            armor_points: armor_pts,
            after_armor,
            after_resistance,
            raw_epf,
            capped_epf,
            min_effective_epf: 0,
            max_effective_epf: 0,
            expected_effective_epf: 0.0,
            min_damage: after_resistance,
            max_damage: after_resistance,
            expected_damage: after_resistance,
            rolled_damage: after_resistance,
        };
    }

    // Vanilla roll: k_raw = ((capped_epf + 1) >> 1) + rand.nextInt((capped_epf >> 1) + 1)
    // Yields discrete uniform integers in [roll_min ..= capped_epf], then clamped to <= 20.
    let (roll_min, roll_count) = epf_roll_range(capped_epf);
    let roll_max = roll_min + roll_count - 1; // == capped_epf

    let min_effective_epf = roll_min.min(20);
    let max_effective_epf = roll_max.min(20);

    // Exact analytical mean over all `roll_count` equally likely outcomes (accounting for the 20 cap)
    let sum_effective: i32 = (roll_min..=roll_max).map(|k| k.min(20)).sum();
    let expected_effective_epf = (sum_effective as f32) / (roll_count as f32);

    let min_damage = after_resistance * ((25 - max_effective_epf) as f32) / 25.0;
    let max_damage = after_resistance * ((25 - min_effective_epf) as f32) / 25.0;
    let expected_damage = after_resistance * (25.0 - expected_effective_epf) / 25.0;

    let rolled_damage = match ctx.epf_roll {
        Some(r) => {
            let t = r.clamp(0.0, 1.0);
            let idx = if t >= 1.0 {
                roll_count - 1
            } else {
                ((t * (roll_count as f32)).floor() as i32).clamp(0, roll_count - 1)
            };
            let k = (roll_min + idx).min(20);
            after_resistance * ((25 - k) as f32) / 25.0
        }
        None => expected_damage,
    };

    DamageMitigationResult {
        raw_damage,
        after_blocking,
        armor_points: armor_pts,
        after_armor,
        after_resistance,
        raw_epf,
        capped_epf,
        min_effective_epf,
        max_effective_epf,
        expected_effective_epf,
        min_damage,
        max_damage,
        expected_damage,
        rolled_damage,
    }
}

/// Compute 1.8.9 Thorns trigger probability (`0.15 * level`, clamped to `[0.0, 1.0]`).
/// When triggered, Thorns deals `1..=4` magic damage (or `level - 10` if `level > 10`) and costs
/// `3` durability (`1` otherwise).
#[inline]
pub fn thorns_trigger_probability(level: i16) -> f32 {
    if level <= 0 {
        0.0
    } else {
        (0.15 * (level as f32)).min(1.0)
    }
}

/// Compute 1.8.9 Thorns damage `(min, max)` when triggered (`EnchantmentThorns.func_92095_b`):
/// `level > 10 ? (level - 10, level - 10) : (1, 4)` (or `(0, 0)` when `level <= 0`).
#[inline]
pub const fn thorns_damage_range(level: i16) -> (i32, i32) {
    if level <= 0 {
        (0, 0)
    } else if level > 10 {
        let d = (level - 10) as i32;
        (d, d)
    } else {
        (1, 4)
    }
}

/// Apply vanilla 1.8.9 absorption heart deduction (`EntityPlayer.damageEntity` / `EntityLivingBase.damageEntity`),
/// returning `(health_damage, remaining_absorption)`.
#[inline]
pub fn apply_absorption(damage: f32, absorption: f32) -> (f32, f32) {
    let dmg = damage.max(0.0);
    let abs = absorption.max(0.0);
    let health_damage = (dmg - abs).max(0.0);
    let remaining_absorption = (abs - (dmg - health_damage)).max(0.0);
    (health_damage, remaining_absorption)
}

/// Compute remaining burn duration in ticks after Fire Protection (`EnchantmentProtection.getFireTimeForEntity`):
/// `base_ticks - floor(base_ticks * (max_fire_prot_level * 0.15F))`.
#[inline]
pub fn fire_protection_burn_ticks(base_ticks: i32, max_fire_prot_level: i16) -> i32 {
    if max_fire_prot_level <= 0 || base_ticks <= 0 {
        return base_ticks;
    }
    let reduction = ((base_ticks as f32) * (max_fire_prot_level as f32 * 0.15)).floor() as i32;
    base_ticks - reduction
}

/// Compute explosion knockback velocity after Blast Protection (`EnchantmentProtection.func_92092_a`):
/// `velocity - floor(velocity * (max_blast_prot_level * 0.15F))`.
#[inline]
pub fn blast_protection_knockback(velocity: f64, max_blast_prot_level: i16) -> f64 {
    if max_blast_prot_level <= 0 {
        return velocity;
    }
    let mult = (max_blast_prot_level as f32 * 0.15) as f64;
    velocity - (velocity * mult).floor()
}

/// Compute Bane of Arthropods Slowness IV (`amplifier = 3`) duration range `(min_ticks, max_ticks)`
/// applied to `CreatureAttribute::Arthropod` (`EnchantmentDamage.onEntityDamaged`: `20 + rand.nextInt(10 * level)`).
#[cfg(test)]
#[inline]
const fn bane_of_arthropods_slowness_ticks(level: i16) -> Option<(u32, u32)> {
    if level <= 0 {
        None
    } else {
        let span = (level as u32) * 10;
        Some((20, 20 + span - 1))
    }
}

// ============================================================================
// 4. Tool Efficiency, Aqua Affinity, Depth Strider & Unbreaking
// ============================================================================

/// Return the vanilla 1.8.9 base tool mining speed on a proper block
/// (`Item.ToolMaterial.efficiencyOnProperMaterial`), or `1.0` if non-tool.
#[cfg(test)]
const fn tool_base_mining_speed(item_id: i16) -> f32 {
    match item_id {
        // Wood tools: 2.0
        269 | 270 | 271 => 2.0,
        // Stone tools: 4.0
        273 | 274 | 275 => 4.0,
        // Iron tools: 6.0
        256 | 257 | 258 => 6.0,
        // Diamond tools: 8.0
        277 | 278 | 279 => 8.0,
        // Gold tools: 12.0
        284 | 285 | 286 => 12.0,
        // Swords & Shears base speed: 1.5 (15.0 on cobweb; shears 5.0 on wool, 15.0 on leaves)
        267 | 268 | 272 | 276 | 283 | 359 => 1.5,
        _ => 1.0,
    }
}

/// Return the vanilla 1.8.9 Efficiency mining speed bonus (`level^2 + 1` for `level > 0`, else `0.0`).
#[cfg(test)]
#[inline]
const fn efficiency_speed_bonus(level: i16) -> f32 {
    if level <= 0 {
        0.0
    } else {
        let l = level as i32;
        (l * l + 1) as f32
    }
}

/// Parameters for [`compute_mining_speed`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MiningSpeedContext {
    /// Base speed of the held item on the target block (`1.0` if bare hand or improper tool;
    /// e.g. `8.0` for Diamond Pickaxe on stone).
    pub base_tool_speed: f32,
    /// Efficiency enchantment level on the held tool.
    pub efficiency_level: i16,
    /// Haste potion tier (`0` = none, `1` = Haste I `+20%`, `2` = Haste II `+40%`).
    pub haste_level: u8,
    /// Mining Fatigue potion tier (`0` = none, `1` = `0.3x`, `2` = `0.09x`, `3` = `0.0027x`, `4+` = `0.00081x`).
    pub mining_fatigue_level: u8,
    /// Whether the player's head is submerged in water (`in_water && !has_aqua_affinity` divides speed by `5.0`).
    pub in_water: bool,
    /// Whether the player wears a helmet with Aqua Affinity (`5x` faster underwater vs without).
    pub has_aqua_affinity: bool,
    /// Whether the player is standing on the ground (`!on_ground` divides speed by `5.0`).
    pub on_ground: bool,
}

impl Default for MiningSpeedContext {
    fn default() -> Self {
        Self {
            base_tool_speed: 1.0,
            efficiency_level: 0,
            haste_level: 0,
            mining_fatigue_level: 0,
            in_water: false,
            has_aqua_affinity: false,
            on_ground: true,
        }
    }
}

/// Compute exact Minecraft 1.8.9 block-digging speed (`EntityPlayer.getToolDigEfficiency`).
///
/// - Efficiency adds `level^2 + 1` whenever `base_tool_speed > 1.0`.
/// - Haste multiplies by `1.0 + 0.2 * haste_level`.
/// - Mining Fatigue multiplies by `0.3`, `0.09`, `0.0027`, or `0.00081`.
/// - Submerged without Aqua Affinity divides speed by `5.0` (Aqua Affinity gives `5x` underwater speed).
/// - Not on ground divides speed by `5.0`.
#[cfg(test)]
fn compute_mining_speed(ctx: &MiningSpeedContext) -> f32 {
    let mut speed = ctx.base_tool_speed.max(1.0);

    if speed > 1.0 && ctx.efficiency_level > 0 {
        speed += efficiency_speed_bonus(ctx.efficiency_level);
    }

    if ctx.haste_level > 0 {
        speed *= 1.0 + 0.2 * f32::from(ctx.haste_level);
    }

    if ctx.mining_fatigue_level > 0 {
        let fatigue_mult = match ctx.mining_fatigue_level {
            1 => 0.3,
            2 => 0.09,
            3 => 0.0027,
            _ => 0.00081,
        };
        speed *= fatigue_mult;
    }

    if ctx.in_water && !ctx.has_aqua_affinity {
        speed /= 5.0;
    }

    if !ctx.on_ground {
        speed /= 5.0;
    }

    speed
}

/// Compute exact block-breaking time in game ticks (`20 ticks = 1 second`).
///
/// Returns `None` for unbreakable blocks (`hardness < 0.0`), `Some(0)` for instant breaks
/// (`hardness == 0.0` or `damage_per_tick >= 1.0`), otherwise `ceil(1.0 / damage_per_tick)`.
#[cfg(test)]
fn compute_block_break_ticks(
    block_hardness: f32,
    mining_speed: f32,
    can_harvest: bool,
) -> Option<u32> {
    if block_hardness < 0.0 {
        return None;
    }
    if block_hardness == 0.0 {
        return Some(0);
    }
    let divisor = if can_harvest { 30.0 } else { 100.0 };
    let damage_per_tick = mining_speed / block_hardness / divisor;
    if damage_per_tick >= 1.0 {
        Some(0)
    } else if damage_per_tick <= 0.0 {
        None
    } else {
        Some((1.0 / damage_per_tick).ceil() as u32)
    }
}

/// Underwater movement drag/acceleration parameters from Depth Strider (`EntityLivingBase.moveEntityWithHeading`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthStriderPhysics {
    /// Effective level (`min(level, 3)`, halved when `!on_ground`).
    pub effective_level: f32,
    /// Fraction of water slowdown removed (`effective_level / 3.0`, i.e. `1/3` per level).
    pub drag_reduction_fraction: f32,
    /// Horizontal water friction (`0.8` base, interpolated toward land `0.54600006`).
    pub water_drag: f32,
    /// Horizontal water acceleration (`0.02` base, interpolated toward `land_move_speed`).
    pub water_acceleration: f32,
}

/// Compute exact 1.8.9 Depth Strider water drag reduction (`1/3` per level, capped at level 3,
/// halved when swimming off the ground).
///
/// Typical `land_move_speed`: `0.1` walking, `0.13` sprinting.
#[cfg(test)]
fn compute_depth_strider(
    depth_strider_level: i16,
    on_ground: bool,
    land_move_speed: f32,
) -> DepthStriderPhysics {
    let mut eff = (depth_strider_level.clamp(0, 3)) as f32;
    if !on_ground {
        eff *= 0.5;
    }
    let frac = eff / 3.0;
    let base_drag = 0.8f32;
    let land_drag = 0.54600006f32;
    let base_accel = 0.02f32;

    let water_drag = base_drag + (land_drag - base_drag) * frac;
    let water_acceleration = base_accel + (land_move_speed - base_accel) * frac;

    DepthStriderPhysics {
        effective_level: eff,
        drag_reduction_fraction: frac,
        water_drag,
        water_acceleration,
    }
}

/// Return the probability that a single durability-damaging use is **negated** (item survives
/// without losing durability) under Unbreaking in 1.8.9 (`EnchantmentDurability.negateDamage`).
///
/// - Tools / weapons / non-armor: `level / (level + 1)` (`0%`, `50%`, `66.7%`, `75%` for lv 0..=3).
/// - Armor (`is_armor == true`): `0.4 * level / (level + 1)` (`0%`, `20%`, `26.7%`, `30%` for lv 0..=3),
///   because vanilla armor bypasses the Unbreaking roll `60%` of the time.
pub fn unbreaking_survival_probability(unbreaking_level: i16, is_armor: bool) -> f64 {
    if unbreaking_level <= 0 {
        return 0.0;
    }
    let lvl = unbreaking_level as f64;
    let tool_negate = lvl / (lvl + 1.0);
    if is_armor {
        0.4 * tool_negate
    } else {
        tool_negate
    }
}

/// Return the probability that a single use **consumes** 1 durability point (`1.0 - survival_prob`).
///
/// - Tools / weapons: `1 / (level + 1)`.
/// - Armor: `0.6 + 0.4 / (level + 1)`.
#[inline]
pub fn unbreaking_damage_probability(unbreaking_level: i16, is_armor: bool) -> f64 {
    1.0 - unbreaking_survival_probability(unbreaking_level, is_armor)
}

/// Return expected effective durability uses (`base_durability / damage_probability`).
#[cfg(test)]
fn effective_durability(base_durability: u32, unbreaking_level: i16, is_armor: bool) -> f64 {
    (base_durability as f64) / unbreaking_damage_probability(unbreaking_level, is_armor)
}

/// Return the vanilla 1.8.9 maximum durability (`Item.getMaxDamage`) for damageable items,
/// or `None` if the item has no durability bar.
pub const fn item_max_durability(item_id: i16) -> Option<u32> {
    let val = match item_id {
        // Wood tools & sword (59)
        268 | 269 | 270 | 271 | 290 => 59,
        // Stone tools & sword (131)
        272 | 273 | 274 | 275 | 291 => 131,
        // Iron tools & sword (250)
        256 | 257 | 258 | 267 | 292 => 250,
        // Diamond tools & sword (1561)
        276 | 277 | 278 | 279 | 293 => 1561,
        // Gold tools & sword (32)
        283 | 284 | 285 | 286 | 294 => 32,

        // Leather armor (5 * [11, 16, 15, 13])
        298 => 55,
        299 => 80,
        300 => 75,
        301 => 65,
        // Chainmail & Iron armor (15 * [11, 16, 15, 13])
        302 | 306 => 165,
        303 | 307 => 240,
        304 | 308 => 225,
        305 | 309 => 195,
        // Diamond armor (33 * [11, 16, 15, 13])
        310 => 363,
        311 => 528,
        312 => 495,
        313 => 429,
        // Gold armor (7 * [11, 16, 15, 13])
        314 => 77,
        315 => 112,
        316 => 105,
        317 => 91,

        // Other damageable items
        259 => 64,  // flint_and_steel
        261 => 384, // bow
        346 => 64,  // fishing_rod
        359 => 238, // shears
        398 => 25,  // carrot_on_a_stick

        _ => return None,
    };
    Some(val)
}

// ============================================================================
// 5. All 32 Vanilla 1.8.9 Foods & Potion Metadata Bitfield Decoder
// ============================================================================

/// Standard Minecraft 1.8.9 food & drink consumption duration in ticks (`1.6` seconds).
pub const STANDARD_EAT_TICKS: u16 = 32;

/// Number of distinct vanilla 1.8.9 `ItemFood` item/metadata entries (excluding milk bucket & cake).
pub const VANILLA_189_FOOD_COUNT: usize = 32;

/// Vanilla 1.8.9 status effect IDs (`net.minecraft.potion.Potion`).
pub mod status_effect {
    pub const SPEED: u8 = 1;
    pub const SLOWNESS: u8 = 2;
    pub const HASTE: u8 = 3;
    pub const MINING_FATIGUE: u8 = 4;
    pub const STRENGTH: u8 = 5;
    pub const INSTANT_HEALTH: u8 = 6;
    pub const INSTANT_DAMAGE: u8 = 7;
    pub const JUMP_BOOST: u8 = 8;
    pub const NAUSEA: u8 = 9;
    pub const REGENERATION: u8 = 10;
    pub const RESISTANCE: u8 = 11;
    pub const FIRE_RESISTANCE: u8 = 12;
    pub const WATER_BREATHING: u8 = 13;
    pub const INVISIBILITY: u8 = 14;
    pub const BLINDNESS: u8 = 15;
    pub const NIGHT_VISION: u8 = 16;
    pub const HUNGER: u8 = 17;
    pub const WEAKNESS: u8 = 18;
    pub const POISON: u8 = 19;
    pub const WITHER: u8 = 20;
    pub const HEALTH_BOOST: u8 = 21;
    pub const ABSORPTION: u8 = 22;
    pub const SATURATION: u8 = 23;
}

/// A status effect granted on consuming a food item (e.g. Golden Apple, Notch Apple, Pufferfish).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoodStatusEffect {
    /// Vanilla 1.8.9 `Potion.id` (see [`status_effect`]).
    pub effect_id: u8,
    /// Duration in game ticks (`20 ticks = 1 second`).
    pub duration_ticks: u32,
    /// Effect amplifier (`0` = Tier I, `1` = Tier II, `4` = Tier V).
    pub amplifier: u8,
    /// Application probability in `0.0..=1.0` (`1.0` = guaranteed).
    pub probability: f32,
}

/// Complete Minecraft 1.8.9 consumable food / milk metadata.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoodStats {
    /// Canonical human-readable item/variant name.
    pub name: &'static str,
    /// Vanilla item ID.
    pub item_id: i16,
    /// Metadata subtype (`0` for standard foods; `0..=3` for raw fish, `0..=1` for cooked fish & golden apple).
    pub metadata: i16,
    /// Hunger half-shanks restored (`healAmount`, `0..=20`).
    pub hunger: u8,
    /// Vanilla `saturationModifier` (actual saturation added = `2.0 * hunger * saturation_modifier`).
    pub saturation_modifier: f32,
    /// Consumption duration in ticks (`32` for all handheld foods and milk; `0` for placed cake slice).
    pub eat_ticks: u16,
    /// Whether this item can be consumed even at full hunger (Golden Apple, Notch Apple, Milk).
    pub always_edible: bool,
    /// Whether consuming this item clears all active status effects (`true` for Milk Bucket).
    pub clears_status_effects: bool,
    /// Whether wolves can be fed this meat (`isWolfsFavoriteMeat`).
    pub wolf_meat: bool,
    /// Container item returned upon consumption (e.g. `Some(281)` bowl for stews, `Some(325)` bucket for milk).
    pub return_item_id: Option<i16>,
    /// Status effects applied upon consumption.
    pub effects: &'static [FoodStatusEffect],
}

impl FoodStats {
    /// Exact saturation points restored (`2.0 * hunger * saturation_modifier`, clamped by vanilla
    /// to the player's resulting food level).
    #[inline]
    pub fn saturation_points(&self) -> f32 {
        2.0 * f32::from(self.hunger) * self.saturation_modifier
    }
}

const NO_EFFECTS: &[FoodStatusEffect] = &[];

const GOLDEN_APPLE_EFFECTS: &[FoodStatusEffect] = &[
    FoodStatusEffect {
        effect_id: status_effect::ABSORPTION,
        duration_ticks: 2400, // 2:00, Absorption I
        amplifier: 0,
        probability: 1.0,
    },
    FoodStatusEffect {
        effect_id: status_effect::REGENERATION,
        duration_ticks: 100, // 0:05, Regeneration II
        amplifier: 1,
        probability: 1.0,
    },
];

const NOTCH_APPLE_EFFECTS: &[FoodStatusEffect] = &[
    FoodStatusEffect {
        effect_id: status_effect::ABSORPTION,
        duration_ticks: 2400, // 2:00, Absorption I (1.8.9 exact — IV was added in 1.9)
        amplifier: 0,
        probability: 1.0,
    },
    FoodStatusEffect {
        effect_id: status_effect::REGENERATION,
        duration_ticks: 600, // 0:30, Regeneration V
        amplifier: 4,
        probability: 1.0,
    },
    FoodStatusEffect {
        effect_id: status_effect::RESISTANCE,
        duration_ticks: 6000, // 5:00, Resistance I
        amplifier: 0,
        probability: 1.0,
    },
    FoodStatusEffect {
        effect_id: status_effect::FIRE_RESISTANCE,
        duration_ticks: 6000, // 5:00, Fire Resistance I
        amplifier: 0,
        probability: 1.0,
    },
];

const PUFFERFISH_EFFECTS: &[FoodStatusEffect] = &[
    FoodStatusEffect {
        effect_id: status_effect::POISON,
        duration_ticks: 1200, // 1:00, Poison IV
        amplifier: 3,
        probability: 1.0,
    },
    FoodStatusEffect {
        effect_id: status_effect::HUNGER,
        duration_ticks: 300, // 0:15, Hunger III
        amplifier: 2,
        probability: 1.0,
    },
    FoodStatusEffect {
        effect_id: status_effect::NAUSEA,
        duration_ticks: 300, // 0:15, Nausea II
        amplifier: 1,
        probability: 1.0,
    },
];

const RAW_CHICKEN_EFFECTS: &[FoodStatusEffect] = &[FoodStatusEffect {
    effect_id: status_effect::HUNGER,
    duration_ticks: 600, // 0:30, Hunger I
    amplifier: 0,
    probability: 0.3,
}];

const ROTTEN_FLESH_EFFECTS: &[FoodStatusEffect] = &[FoodStatusEffect {
    effect_id: status_effect::HUNGER,
    duration_ticks: 600, // 0:30, Hunger I
    amplifier: 0,
    probability: 0.8,
}];

const SPIDER_EYE_EFFECTS: &[FoodStatusEffect] = &[FoodStatusEffect {
    effect_id: status_effect::POISON,
    duration_ticks: 100, // 0:05, Poison I
    amplifier: 0,
    probability: 1.0,
}];

const POISONOUS_POTATO_EFFECTS: &[FoodStatusEffect] = &[FoodStatusEffect {
    effect_id: status_effect::POISON,
    duration_ticks: 100, // 0:05, Poison I
    amplifier: 0,
    probability: 0.6,
}];

const fn make_food(
    name: &'static str,
    item_id: i16,
    metadata: i16,
    hunger: u8,
    saturation_modifier: f32,
    wolf_meat: bool,
) -> FoodStats {
    FoodStats {
        name,
        item_id,
        metadata,
        hunger,
        saturation_modifier,
        eat_ticks: STANDARD_EAT_TICKS,
        always_edible: false,
        clears_status_effects: false,
        wolf_meat,
        return_item_id: None,
        effects: NO_EFFECTS,
    }
}

/// All 32 vanilla Minecraft 1.8.9 `ItemFood` entries (covering all 27 food item IDs including
/// raw fish subtypes `0..=3`, cooked fish subtypes `0..=1`, and regular/enchanted golden apples).
pub const ALL_VANILLA_189_FOODS: [FoodStats; VANILLA_189_FOOD_COUNT] = [
    // 1. Apple
    make_food("apple", 260, 0, 4, 0.3, false),
    // 2. Mushroom Stew
    FoodStats {
        return_item_id: Some(281), // bowl
        ..make_food("mushroom_stew", 282, 0, 6, 0.6, false)
    },
    // 3. Bread
    make_food("bread", 297, 0, 5, 0.6, false),
    // 4. Raw Porkchop
    make_food("porkchop", 319, 0, 3, 0.3, true),
    // 5. Cooked Porkchop
    make_food("cooked_porkchop", 320, 0, 8, 0.8, true),
    // 6. Golden Apple (meta 0)
    FoodStats {
        always_edible: true,
        effects: GOLDEN_APPLE_EFFECTS,
        ..make_food("golden_apple", 322, 0, 4, 1.2, false)
    },
    // 7. Enchanted / Notch Golden Apple (meta 1)
    FoodStats {
        always_edible: true,
        effects: NOTCH_APPLE_EFFECTS,
        ..make_food("enchanted_golden_apple", 322, 1, 4, 1.2, false)
    },
    // 8. Raw Cod (fish:0)
    make_food("raw_cod", 349, 0, 2, 0.1, false),
    // 9. Raw Salmon (fish:1)
    make_food("raw_salmon", 349, 1, 2, 0.1, false),
    // 10. Clownfish (fish:2)
    make_food("clownfish", 349, 2, 1, 0.1, false),
    // 11. Pufferfish (fish:3)
    FoodStats {
        effects: PUFFERFISH_EFFECTS,
        ..make_food("pufferfish", 349, 3, 1, 0.1, false)
    },
    // 12. Cooked Cod (cooked_fish:0)
    make_food("cooked_cod", 350, 0, 5, 0.6, false),
    // 13. Cooked Salmon (cooked_fish:1)
    make_food("cooked_salmon", 350, 1, 6, 0.8, false),
    // 14. Cookie
    make_food("cookie", 357, 0, 2, 0.1, false),
    // 15. Melon Slice
    make_food("melon", 360, 0, 2, 0.3, false),
    // 16. Raw Beef
    make_food("beef", 363, 0, 3, 0.3, true),
    // 17. Cooked Beef (Steak)
    make_food("cooked_beef", 364, 0, 8, 0.8, true),
    // 18. Raw Chicken
    FoodStats {
        effects: RAW_CHICKEN_EFFECTS,
        ..make_food("chicken", 365, 0, 2, 0.3, true)
    },
    // 19. Cooked Chicken
    make_food("cooked_chicken", 366, 0, 6, 0.6, true),
    // 20. Rotten Flesh
    FoodStats {
        effects: ROTTEN_FLESH_EFFECTS,
        ..make_food("rotten_flesh", 367, 0, 4, 0.1, true)
    },
    // 21. Spider Eye
    FoodStats {
        effects: SPIDER_EYE_EFFECTS,
        ..make_food("spider_eye", 375, 0, 2, 0.8, false)
    },
    // 22. Carrot
    make_food("carrot", 391, 0, 3, 0.6, false),
    // 23. Potato
    make_food("potato", 392, 0, 1, 0.3, false),
    // 24. Baked Potato
    make_food("baked_potato", 393, 0, 5, 0.6, false),
    // 25. Poisonous Potato
    FoodStats {
        effects: POISONOUS_POTATO_EFFECTS,
        ..make_food("poisonous_potato", 394, 0, 2, 0.3, false)
    },
    // 26. Golden Carrot
    make_food("golden_carrot", 396, 0, 6, 1.2, false),
    // 27. Pumpkin Pie
    make_food("pumpkin_pie", 400, 0, 8, 0.3, false),
    // 28. Raw Rabbit
    make_food("rabbit", 411, 0, 3, 0.3, true),
    // 29. Cooked Rabbit
    make_food("cooked_rabbit", 412, 0, 5, 0.6, true),
    // 30. Rabbit Stew
    FoodStats {
        return_item_id: Some(281), // bowl
        ..make_food("rabbit_stew", 413, 0, 10, 0.6, false)
    },
    // 31. Raw Mutton
    make_food("mutton", 423, 0, 2, 0.3, true),
    // 32. Cooked Mutton
    make_food("cooked_mutton", 424, 0, 6, 0.8, true),
];

/// Milk Bucket (`item_id = 335`) consumable stats: 32 drink ticks, clears all active status effects,
/// returns an empty Bucket (`item_id = 325`).
pub const MILK_BUCKET_STATS: FoodStats = FoodStats {
    name: "milk_bucket",
    item_id: 335,
    metadata: 0,
    hunger: 0,
    saturation_modifier: 0.0,
    eat_ticks: STANDARD_EAT_TICKS,
    always_edible: true,
    clears_status_effects: true,
    wolf_meat: false,
    return_item_id: Some(325), // bucket
    effects: NO_EFFECTS,
};

/// Single slice of a placed Cake (`block 92` / `item 354`): instant eat (`0` ticks), `2` hunger,
/// `0.1` saturation modifier (`0.4` saturation per slice, up to 7 slices per cake).
pub const CAKE_SLICE_STATS: FoodStats = FoodStats {
    name: "cake_slice",
    item_id: 354,
    metadata: 0,
    hunger: 2,
    saturation_modifier: 0.1,
    eat_ticks: 0,
    always_edible: false,
    clears_status_effects: false,
    wolf_meat: false,
    return_item_id: None,
    effects: NO_EFFECTS,
};

/// Look up exact Minecraft 1.8.9 food & drink stats for `(item_id, damage)`.
///
/// Covers all 32 vanilla 1.8.9 `ItemFood` entries plus Milk Bucket (`335`) and Cake slice (`92` / `354`).
/// For Golden Apple (`322`), any `damage > 0` matches the Enchanted/Notch Golden Apple (matching
/// vanilla `ItemAppleGold.onFoodEaten`).
pub const fn food_stats(item_id: i16, damage: i16) -> Option<FoodStats> {
    match (item_id, damage) {
        (260, _) => Some(ALL_VANILLA_189_FOODS[0]),
        (282, _) => Some(ALL_VANILLA_189_FOODS[1]),
        (297, _) => Some(ALL_VANILLA_189_FOODS[2]),
        (319, _) => Some(ALL_VANILLA_189_FOODS[3]),
        (320, _) => Some(ALL_VANILLA_189_FOODS[4]),
        (322, 0) => Some(ALL_VANILLA_189_FOODS[5]),
        (322, _) => Some(ALL_VANILLA_189_FOODS[6]),
        (349, 0) => Some(ALL_VANILLA_189_FOODS[7]),
        (349, 1) => Some(ALL_VANILLA_189_FOODS[8]),
        (349, 2) => Some(ALL_VANILLA_189_FOODS[9]),
        (349, 3) => Some(ALL_VANILLA_189_FOODS[10]),
        (349, _) => Some(ALL_VANILLA_189_FOODS[7]), // vanilla FishType.byMetadata defaults to COD
        (350, 0) => Some(ALL_VANILLA_189_FOODS[11]),
        (350, 1) => Some(ALL_VANILLA_189_FOODS[12]),
        (350, _) => Some(ALL_VANILLA_189_FOODS[11]),
        (357, _) => Some(ALL_VANILLA_189_FOODS[13]),
        (360, _) => Some(ALL_VANILLA_189_FOODS[14]),
        (363, _) => Some(ALL_VANILLA_189_FOODS[15]),
        (364, _) => Some(ALL_VANILLA_189_FOODS[16]),
        (365, _) => Some(ALL_VANILLA_189_FOODS[17]),
        (366, _) => Some(ALL_VANILLA_189_FOODS[18]),
        (367, _) => Some(ALL_VANILLA_189_FOODS[19]),
        (375, _) => Some(ALL_VANILLA_189_FOODS[20]),
        (391, _) => Some(ALL_VANILLA_189_FOODS[21]),
        (392, _) => Some(ALL_VANILLA_189_FOODS[22]),
        (393, _) => Some(ALL_VANILLA_189_FOODS[23]),
        (394, _) => Some(ALL_VANILLA_189_FOODS[24]),
        (396, _) => Some(ALL_VANILLA_189_FOODS[25]),
        (400, _) => Some(ALL_VANILLA_189_FOODS[26]),
        (411, _) => Some(ALL_VANILLA_189_FOODS[27]),
        (412, _) => Some(ALL_VANILLA_189_FOODS[28]),
        (413, _) => Some(ALL_VANILLA_189_FOODS[29]),
        (423, _) => Some(ALL_VANILLA_189_FOODS[30]),
        (424, _) => Some(ALL_VANILLA_189_FOODS[31]),
        (335, _) => Some(MILK_BUCKET_STATS),
        (92 | 354, _) => Some(CAKE_SLICE_STATS),
        _ => None,
    }
}

// --- 1.8.9 Potion Damage Bitfield Decoder ---

/// Bitmask for the 4-bit potion effect ID in 1.8.9 (`damage & 0x000F`).
pub const POTION_ID_MASK: u16 = 0x000F;
/// Bitmask for the Tier II / Glowstone amplifier bit (`0x0020`).
pub const POTION_TIER_TWO_BIT: u16 = 0x0020;
/// Bitmask for the Extended / Redstone duration bit (`0x0040`).
pub const POTION_EXTENDED_BIT: u16 = 0x0040;
/// Bitmask for standard drinkable brewed potions (`0x2000`).
pub const POTION_DRINKABLE_BIT: u16 = 0x2000;
/// Bitmask for Splash potions (`0x4000`, `ItemPotion.isSplash`).
pub const POTION_SPLASH_BIT: u16 = 0x4000;

/// The 1.8.9 4-bit potion effect type encoded in `damage & 0x000F`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PotionEffectType {
    /// `0` — Water Bottle / Awkward / Thick / Mundane (no potion effect).
    None,
    /// `1` — Regeneration (`Potion.regeneration`, ID 10).
    Regeneration,
    /// `2` — Swiftness / Speed (`Potion.moveSpeed`, ID 1).
    Swiftness,
    /// `3` — Fire Resistance (`Potion.fireResistance`, ID 12).
    FireResistance,
    /// `4` — Poison (`Potion.poison`, ID 19).
    Poison,
    /// `5` — Healing / Instant Health (`Potion.heal`, ID 6).
    Healing,
    /// `6` — Night Vision (`Potion.nightVision`, ID 16).
    NightVision,
    /// `8` — Weakness (`Potion.weakness`, ID 18).
    Weakness,
    /// `9` — Strength (`Potion.damageBoost`, ID 5).
    Strength,
    /// `10` — Slowness (`Potion.moveSlowdown`, ID 2).
    Slowness,
    /// `11` — Leaping / Jump Boost (`Potion.jump`, ID 8).
    Leaping,
    /// `12` — Harming / Instant Damage (`Potion.harm`, ID 7).
    Harming,
    /// `13` — Water Breathing (`Potion.waterBreathing`, ID 13).
    WaterBreathing,
    /// `14` — Invisibility (`Potion.invisibility`, ID 14).
    Invisibility,
    /// `7` or `15` — Unused / invalid potion bits.
    Unknown(u8),
}

impl PotionEffectType {
    /// Decode the 4-bit potion effect index (`0..=15`).
    pub const fn from_bits(bits: u8) -> Self {
        match bits & 0x0F {
            0 => Self::None,
            1 => Self::Regeneration,
            2 => Self::Swiftness,
            3 => Self::FireResistance,
            4 => Self::Poison,
            5 => Self::Healing,
            6 => Self::NightVision,
            8 => Self::Weakness,
            9 => Self::Strength,
            10 => Self::Slowness,
            11 => Self::Leaping,
            12 => Self::Harming,
            13 => Self::WaterBreathing,
            14 => Self::Invisibility,
            other => Self::Unknown(other),
        }
    }

    /// Return the corresponding vanilla 1.8.9 `Potion.id` status effect ID, if any.
    pub const fn status_effect_id(self) -> Option<u8> {
        match self {
            Self::Regeneration => Some(status_effect::REGENERATION),
            Self::Swiftness => Some(status_effect::SPEED),
            Self::FireResistance => Some(status_effect::FIRE_RESISTANCE),
            Self::Poison => Some(status_effect::POISON),
            Self::Healing => Some(status_effect::INSTANT_HEALTH),
            Self::NightVision => Some(status_effect::NIGHT_VISION),
            Self::Weakness => Some(status_effect::WEAKNESS),
            Self::Strength => Some(status_effect::STRENGTH),
            Self::Slowness => Some(status_effect::SLOWNESS),
            Self::Leaping => Some(status_effect::JUMP_BOOST),
            Self::Harming => Some(status_effect::INSTANT_DAMAGE),
            Self::WaterBreathing => Some(status_effect::WATER_BREATHING),
            Self::Invisibility => Some(status_effect::INVISIBILITY),
            Self::None | Self::Unknown(_) => None,
        }
    }

    /// Return `true` if this potion is instantaneous (Healing or Harming).
    pub const fn is_instant(self) -> bool {
        matches!(self, Self::Healing | Self::Harming)
    }

    /// Return `true` if this potion supports Tier II (`0x20` glowstone bit) in 1.8.9.
    pub const fn supports_tier_two(self) -> bool {
        matches!(
            self,
            Self::Regeneration
                | Self::Swiftness
                | Self::Poison
                | Self::Healing
                | Self::Strength
                | Self::Leaping
                | Self::Harming
        )
    }

    /// Return `true` if this potion supports extended duration (`0x40` redstone bit) in 1.8.9.
    pub const fn supports_extended(self) -> bool {
        matches!(
            self,
            Self::Regeneration
                | Self::Swiftness
                | Self::FireResistance
                | Self::Poison
                | Self::NightVision
                | Self::Weakness
                | Self::Strength
                | Self::Slowness
                | Self::Leaping
                | Self::WaterBreathing
                | Self::Invisibility
        )
    }

    /// Return base Tier I drinkable duration in ticks (`0` for instant or none).
    pub const fn base_duration_ticks(self) -> u32 {
        match self {
            Self::Regeneration | Self::Poison => 900, // 0:45
            Self::Weakness | Self::Slowness => 1800,  // 1:30
            Self::Swiftness
            | Self::FireResistance
            | Self::NightVision
            | Self::Strength
            | Self::Leaping
            | Self::WaterBreathing
            | Self::Invisibility => 3600, // 3:00
            Self::Healing | Self::Harming | Self::None | Self::Unknown(_) => 0,
        }
    }

    /// Return the English potion effect name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "Water",
            Self::Regeneration => "Regeneration",
            Self::Swiftness => "Swiftness",
            Self::FireResistance => "Fire Resistance",
            Self::Poison => "Poison",
            Self::Healing => "Healing",
            Self::NightVision => "Night Vision",
            Self::Weakness => "Weakness",
            Self::Strength => "Strength",
            Self::Slowness => "Slowness",
            Self::Leaping => "Leaping",
            Self::Harming => "Harming",
            Self::WaterBreathing => "Water Breathing",
            Self::Invisibility => "Invisibility",
            Self::Unknown(_) => "Unknown",
        }
    }
}

/// Decoded Minecraft 1.8.9 potion item (`id = 373`) damage bitfield.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedPotion {
    /// Raw 16-bit metadata value.
    pub raw_damage: i16,
    /// Lower 4-bit potion effect ID (`raw_damage & 0x0F`).
    pub potion_id: u8,
    /// Parsed potion effect type.
    pub effect: PotionEffectType,
    /// Corresponding vanilla `Potion.id` status effect ID, if any.
    pub status_effect_id: Option<u8>,
    /// Raw Tier II bit (`(raw_damage & 0x20) != 0`).
    pub is_tier_two_bit: bool,
    /// Raw Extended duration bit (`(raw_damage & 0x40) != 0`).
    pub is_extended_bit: bool,
    /// Raw Splash potion bit (`(raw_damage & 0x4000) != 0`).
    pub is_splash: bool,
    /// Effective tier (`0` if no effect, `1` for Tier I, `2` for Tier II when supported).
    pub tier: u8,
    /// Effective `PotionEffect` amplifier (`0` = Tier I, `1` = Tier II).
    pub amplifier: u8,
    /// Effective duration in game ticks (`0` for instant / water / base potions).
    /// Accounts for Tier II (`0.5x`), Extended (`8/3x`), and Splash (`0.75x`).
    pub duration_ticks: u32,
    /// Instant health healed or instant damage dealt in HP (`4`/`8` for Healing I/II, `6`/`12` for Harming I/II, else `0`).
    pub instant_hp: u8,
}

/// Decode a Minecraft 1.8.9 potion item's `damage` bitfield (`PotionHelper` / `ItemPotion`).
///
/// Bit layout:
/// - `0x000F` (bits 0..=3): potion effect ID (`0..=15`)
/// - `0x0020` (bit 5): Tier II / Glowstone amplifier bit
/// - `0x0040` (bit 6): Extended / Redstone duration bit
/// - `0x2000` (bit 13): Drinkable flag
/// - `0x4000` (bit 14): Splash potion flag
pub fn decode_potion_damage(damage: i16) -> DecodedPotion {
    let bits = damage as u16;
    let potion_id = (bits & POTION_ID_MASK) as u8;
    let effect = PotionEffectType::from_bits(potion_id);
    let is_tier_two_bit = (bits & POTION_TIER_TWO_BIT) != 0;
    let is_extended_bit = (bits & POTION_EXTENDED_BIT) != 0;
    let is_splash = (bits & POTION_SPLASH_BIT) != 0;

    let status_effect_id = effect.status_effect_id();

    let (tier, amplifier) = if status_effect_id.is_none() {
        (0, 0)
    } else if is_tier_two_bit && effect.supports_tier_two() {
        (2, 1)
    } else {
        (1, 0)
    };

    let duration_ticks = if status_effect_id.is_none() {
        0
    } else if effect.is_instant() {
        // PotionHelper.java:322-323: instant potions carry duration = 1 tick.
        1
    } else {
        let mut dur = effect.base_duration_ticks() as f64;
        if is_extended_bit && effect.supports_extended() {
            dur *= 8.0 / 3.0;
        }
        if tier == 2 {
            dur *= 0.5;
        }
        // PotionHelper.java:327-330: Math.round(x) in Java is floor(x + 0.5).
        // Splash applies `(int)Math.round(dur * 0.75 + 0.5)` = `((dur * 0.75 + 0.5) + 0.5).floor()`.
        let base_rounded = (dur + 0.5).floor();
        if is_splash {
            ((base_rounded * 0.75 + 0.5) + 0.5).floor() as u32
        } else {
            base_rounded as u32
        }
    };

    let instant_hp = match effect {
        PotionEffectType::Healing => 4u8 << amplifier,
        PotionEffectType::Harming => 6u8 << amplifier,
        _ => 0,
    };

    DecodedPotion {
        raw_damage: damage,
        potion_id,
        effect,
        status_effect_id,
        is_tier_two_bit,
        is_extended_bit,
        is_splash,
        tier,
        amplifier,
        duration_ticks,
        instant_hp,
    }
}

/// Custom NBT potion effect entry from `"CustomPotionEffects"` on a potion `ItemStack`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomPotionEffect {
    pub id: u8,
    pub amplifier: u8,
    pub duration_ticks: i32,
    pub ambient: bool,
    pub show_particles: bool,
}

/// Extract `"CustomPotionEffects"` from a potion `ItemStack`'s NBT compound, if present.
pub fn extract_custom_potion_effects(stack: &ItemStack) -> Vec<CustomPotionEffect> {
    let Some(list) = stack
        .nbt
        .as_ref()
        .and_then(|nbt| nbt.get_list("CustomPotionEffects"))
    else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(list.len());
    for tag in list {
        if let NbtTag::Compound(c) = tag {
            let id = c.get("Id").and_then(NbtTag::as_i32_lossy).unwrap_or(0) as u8;
            let amplifier = c
                .get("Amplifier")
                .and_then(NbtTag::as_i32_lossy)
                .unwrap_or(0) as u8;
            let duration_ticks = c
                .get("Duration")
                .and_then(NbtTag::as_i32_lossy)
                .unwrap_or(0);
            let ambient = c
                .get("Ambient")
                .and_then(NbtTag::as_i32_lossy)
                .is_some_and(|v| v != 0);
            let show_particles = c
                .get("ShowParticles")
                .and_then(NbtTag::as_i32_lossy)
                .map_or(true, |v| v != 0);
            out.push(CustomPotionEffect {
                id,
                amplifier,
                duration_ticks,
                ambient,
                show_particles,
            });
        }
    }
    out
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_approx(actual: f32, expected: f32, eps: f32) {
        assert!(
            (actual - expected).abs() <= eps,
            "expected {expected} ± {eps}, got {actual}"
        );
    }

    fn assert_approx_f64(actual: f64, expected: f64, eps: f64) {
        assert!(
            (actual - expected).abs() <= eps,
            "expected {expected} ± {eps}, got {actual}"
        );
    }

    fn make_enchanted_stack(item_id: i16, key: &str, enchants: &[(EnchantmentId, i16)]) -> ItemStack {
        let mut entries = Vec::with_capacity(enchants.len());
        for &(id, lvl) in enchants {
            let mut c = NbtCompound::new();
            c.set_short("id", id.id());
            c.set_short("lvl", lvl);
            entries.push(NbtTag::Compound(c));
        }
        let mut nbt = NbtCompound::new();
        nbt.set_list(key, entries);
        ItemStack::with_nbt(item_id, 1, 0, nbt)
    }

    #[test]
    fn all_25_vanilla_189_enchantments_ids_names_and_max_levels() {
        assert_eq!(EnchantmentId::ALL.len(), 25);

        let expected_ids: [i16; 25] = [
            0, 1, 2, 3, 4, 5, 6, 7, 8, 16, 17, 18, 19, 20, 21, 32, 33, 34, 35, 48, 49, 50, 51, 61,
            62,
        ];
        for (i, &id) in expected_ids.iter().enumerate() {
            let ench = EnchantmentId::from_id(id).expect("valid 1.8.9 enchantment id");
            assert_eq!(ench, EnchantmentId::ALL[i]);
            assert_eq!(ench.id(), id);
            assert!(ench.max_level() >= 1 && ench.max_level() <= 5);
        }

        // Non-1.8.9 IDs (e.g. Frost Walker 9, Mending 70) must be None
        assert_eq!(EnchantmentId::from_id(9), None);
        assert_eq!(EnchantmentId::from_id(15), None);
        assert_eq!(EnchantmentId::from_id(70), None);
        assert_eq!(EnchantmentId::from_id(-1), None);

        // Roman numeral display formatting
        assert_eq!(EnchantmentId::Sharpness.format_display_name(5), "Sharpness V");
        assert_eq!(EnchantmentId::Protection.format_display_name(4), "Protection IV");
        assert_eq!(EnchantmentId::Unbreaking.format_display_name(3), "Unbreaking III");
        assert_eq!(EnchantmentId::FireAspect.format_display_name(2), "Fire Aspect II");
        assert_eq!(EnchantmentId::Infinity.format_display_name(1), "Infinity I");
        assert_eq!(EnchantmentId::Sharpness.format_display_name(10), "Sharpness X");
        assert_eq!(to_roman_numeral(4), "IV");
        assert_eq!(to_roman_numeral(9), "IX");
        assert_eq!(to_roman_numeral(14), "XIV");
    }

    #[test]
    fn enchantment_compatibility_matches_189() {
        use EnchantmentId::*;

        // Self-incompatible
        for ench in EnchantmentId::ALL {
            assert!(!ench.is_compatible_with(ench));
        }

        // Protection variants are mutually exclusive with each other...
        assert!(!Protection.is_compatible_with(FireProtection));
        assert!(!Protection.is_compatible_with(BlastProtection));
        assert!(!Protection.is_compatible_with(ProjectileProtection));
        assert!(!FireProtection.is_compatible_with(BlastProtection));
        assert!(!BlastProtection.is_compatible_with(ProjectileProtection));

        // ...but Feather Falling IS compatible with all four Protection types in 1.8.9!
        assert!(FeatherFalling.is_compatible_with(Protection));
        assert!(Protection.is_compatible_with(FeatherFalling));
        assert!(FeatherFalling.is_compatible_with(FireProtection));
        assert!(FeatherFalling.is_compatible_with(BlastProtection));
        assert!(FeatherFalling.is_compatible_with(ProjectileProtection));

        // Sword damage enchantments are mutually exclusive
        assert!(!Sharpness.is_compatible_with(Smite));
        assert!(!Sharpness.is_compatible_with(BaneOfArthropods));
        assert!(!Smite.is_compatible_with(BaneOfArthropods));
        assert!(Sharpness.is_compatible_with(Knockback));
        assert!(Sharpness.is_compatible_with(FireAspect));
        assert!(Sharpness.is_compatible_with(Looting));

        // Silk Touch vs Fortune / Looting / Luck of the Sea (EnchantmentLootBonus vs EnchantmentUntouching)
        assert!(!SilkTouch.can_apply_together(Fortune));
        assert!(!Fortune.can_apply_together(SilkTouch));
        assert!(!Looting.can_apply_together(SilkTouch));
        assert!(!LuckOfTheSea.can_apply_together(SilkTouch));
        assert!(SilkTouch.can_apply_together(Looting));
        assert!(SilkTouch.can_apply_together(LuckOfTheSea));
        assert!(!SilkTouch.is_compatible_with(Fortune));
        assert!(!Fortune.is_compatible_with(SilkTouch));
        assert!(!Looting.is_compatible_with(SilkTouch));
        assert!(!SilkTouch.is_compatible_with(Looting));
        assert!(!LuckOfTheSea.is_compatible_with(SilkTouch));
        assert!(!SilkTouch.is_compatible_with(LuckOfTheSea));
        assert!(Efficiency.is_compatible_with(SilkTouch));
        assert!(Efficiency.is_compatible_with(Fortune));

        // Spot-check min/max enchantability formulas
        assert_eq!(Protection.min_enchantability(4), 34);
        assert_eq!(Protection.max_enchantability(4), 54);
        assert_eq!(SilkTouch.min_enchantability(1), 15);
        assert_eq!(SilkTouch.max_enchantability(1), 61);
        assert_eq!(Fortune.min_enchantability(3), 33);
        assert_eq!(Fortune.max_enchantability(3), 81);
    }

    #[test]
    fn extracts_ench_and_stored_enchantments_from_item_stack() {
        let sword = make_enchanted_stack(
            276,
            "ench",
            &[
                (EnchantmentId::Sharpness, 5),
                (EnchantmentId::FireAspect, 2),
                (EnchantmentId::Unbreaking, 3),
            ],
        );
        let applied = extract_applied_enchantments(&sword);
        assert_eq!(applied.len(), 3);
        assert_eq!(applied[0].display_name(), "Sharpness V");
        assert_eq!(enchantment_level(&sword, EnchantmentId::Sharpness), 5);
        assert_eq!(applied_enchantment_level(&sword, EnchantmentId::FireAspect), 2);
        assert!(extract_stored_enchantments(&sword).is_empty());

        let book = make_enchanted_stack(
            403,
            "StoredEnchantments",
            &[(EnchantmentId::Protection, 4), (EnchantmentId::DepthStrider, 3)],
        );
        assert!(extract_applied_enchantments(&book).is_empty());
        assert_eq!(extract_stored_enchantments(&book).len(), 2);
        assert_eq!(enchantment_level(&book, EnchantmentId::Protection), 4);
        assert_eq!(applied_enchantment_level(&book, EnchantmentId::Protection), 0);
    }

    #[test]
    fn exact_189_weapon_base_damages() {
        // Fist
        assert_eq!(weapon_base_damage(0), 1.0);
        // Swords: Wood/Gold 4+1, Stone 5+1, Iron 6+1, Diamond 7+1
        assert_eq!(weapon_base_damage(268), 5.0);
        assert_eq!(weapon_base_damage(283), 5.0);
        assert_eq!(weapon_base_damage(272), 6.0);
        assert_eq!(weapon_base_damage(267), 7.0);
        assert_eq!(weapon_base_damage(276), 8.0);
        // Axes: 3+1, 4+1, 5+1, 6+1
        assert_eq!(weapon_base_damage(271), 4.0);
        assert_eq!(weapon_base_damage(286), 4.0);
        assert_eq!(weapon_base_damage(275), 5.0);
        assert_eq!(weapon_base_damage(258), 6.0);
        assert_eq!(weapon_base_damage(279), 7.0);
        // Pickaxes: 2+1, 3+1, 4+1, 5+1
        assert_eq!(weapon_base_damage(270), 3.0);
        assert_eq!(weapon_base_damage(285), 3.0);
        assert_eq!(weapon_base_damage(274), 4.0);
        assert_eq!(weapon_base_damage(257), 5.0);
        assert_eq!(weapon_base_damage(278), 6.0);
        // Shovels: 1+1, 2+1, 3+1, 4+1
        assert_eq!(weapon_base_damage(269), 2.0);
        assert_eq!(weapon_base_damage(284), 2.0);
        assert_eq!(weapon_base_damage(273), 3.0);
        assert_eq!(weapon_base_damage(256), 4.0);
        assert_eq!(weapon_base_damage(277), 5.0);
    }

    #[test]
    fn diamond_sword_sharpness_v_crit_and_strength_ii_exact_189() {
        let sharp_v_sword = make_enchanted_stack(276, "ench", &[(EnchantmentId::Sharpness, 5)]);

        // 1. Non-crit Diamond Sword Sharpness V: 8.0 + (5 * 1.25) = 14.25
        let res_normal = compute_melee_damage(&MeleeAttackContext::new(Some(&sharp_v_sword)));
        assert!(!res_normal.is_critical);
        assert_approx(res_normal.attribute_damage, 8.0, 1e-5);
        assert_approx(res_normal.enchantment_bonus, 6.25, 1e-5);
        assert_approx(res_normal.total_damage, 14.25, 1e-5);

        // 2. Crit Diamond Sword Sharpness V: (8.0 * 1.5) + 6.25 = 18.25 (Sharpness is NOT critted!)
        let mut crit_ctx = MeleeAttackContext::new(Some(&sharp_v_sword));
        crit_ctx.crit = CritConditions::falling_crit();
        let res_crit = compute_melee_damage(&crit_ctx);
        assert!(res_crit.is_critical);
        assert_approx(res_crit.total_damage, 18.25, 1e-5);

        // 3. Strength II in 1.8.9 = +260% (3.6x multiplier!)
        // Plain Diamond Sword + Strength II: 8.0 * 3.6 = 28.8
        let plain_sword = ItemStack::new(276, 1, 0);
        let mut str2_ctx = MeleeAttackContext::new(Some(&plain_sword));
        str2_ctx.strength_level = 2;
        let res_str2 = compute_melee_damage(&str2_ctx);
        assert_approx(res_str2.attribute_damage, 28.8, 1e-4);
        assert_approx(res_str2.total_damage, 28.8, 1e-4);

        // 4. Diamond Sword Sharpness V + Strength II + Crit:
        // (8.0 * 3.6) * 1.5 + 6.25 = 28.8 * 1.5 + 6.25 = 43.2 + 6.25 = 49.45
        let mut god_ctx = MeleeAttackContext::new(Some(&sharp_v_sword));
        god_ctx.strength_level = 2;
        god_ctx.crit = CritConditions::falling_crit();
        let res_god = compute_melee_damage(&god_ctx);
        assert!(res_god.is_critical);
        assert_approx(res_god.attribute_damage, 28.8, 1e-4);
        assert_approx(res_god.total_damage, 49.45, 1e-4);

        // 5. Weakness I (-0.5) + Strength I (+130% = 2.3x) on Diamond Sword:
        // (8.0 - 0.5) * 2.3 = 7.5 * 2.3 = 17.25
        let mut weak_str_ctx = MeleeAttackContext::new(Some(&plain_sword));
        weak_str_ctx.weakness_level = 1;
        weak_str_ctx.strength_level = 1;
        let res_ws = compute_melee_damage(&weak_str_ctx);
        assert_approx(res_ws.total_damage, 17.25, 1e-4);

        // 6. Smite V vs Undead (+12.5) and Bane of Arthropods V vs Arthropod (+12.5)
        let smite_sword = make_enchanted_stack(276, "ench", &[(EnchantmentId::Smite, 5)]);
        let mut undead_ctx = MeleeAttackContext::new(Some(&smite_sword));
        undead_ctx.target_attribute = CreatureAttribute::Undead;
        assert_approx(compute_melee_damage(&undead_ctx).total_damage, 20.5, 1e-5);
        undead_ctx.target_attribute = CreatureAttribute::Undefined;
        assert_approx(compute_melee_damage(&undead_ctx).total_damage, 8.0, 1e-5);

        let boa_sword = make_enchanted_stack(276, "ench", &[(EnchantmentId::BaneOfArthropods, 5)]);
        let mut spider_ctx = MeleeAttackContext::new(Some(&boa_sword));
        spider_ctx.target_attribute = CreatureAttribute::Arthropod;
        assert_approx(compute_melee_damage(&spider_ctx).total_damage, 20.5, 1e-5);

        // 7. Crit disqualifiers (in water, on ladder, blinded, riding, on ground)
        for bad_crit in [
            CritConditions { in_water: true, ..CritConditions::falling_crit() },
            CritConditions { on_ladder: true, ..CritConditions::falling_crit() },
            CritConditions { blinded: true, ..CritConditions::falling_crit() },
            CritConditions { riding: true, ..CritConditions::falling_crit() },
            CritConditions { on_ground: true, ..CritConditions::falling_crit() },
            CritConditions { fall_distance: 0.0, ..CritConditions::falling_crit() },
        ] {
            assert!(!bad_crit.is_critical());
        }
    }

    #[test]
    fn knockback_and_punch_impulse_vectors() {
        // Facing South (yaw = 0 -> +Z), Knockback II + sprinting = effective level 3 -> +1.5 Z, +0.1 Y
        let kb = compute_knockback_impulse(0.0, 2, true);
        assert_approx_f64(kb[0], 0.0, 1e-9);
        assert_approx_f64(kb[1], 0.1, 1e-9);
        assert_approx_f64(kb[2], 1.5, 1e-9);

        // Facing West (yaw = 90 -> -X), Knockback I, not sprinting -> -0.5 X, +0.1 Y
        let kb_w = compute_knockback_impulse(90.0, 1, false);
        assert_approx_f64(kb_w[0], -0.5, 1e-9);
        assert_approx_f64(kb_w[1], 0.1, 1e-9);
        assert_approx_f64(kb_w[2], 0.0, 1e-9);

        // Vanilla EntityArrow Punch II along diagonal (3, 4) -> unit (0.6, 0.8),
        // horizontal 0.6000000238418579 * 2 = 1.2000000476837158 -> (~0.72, 0.1, ~0.96)
        let punch = compute_punch_impulse(3.0, 4.0, 2);
        let expected_x = 3.0 * 2.0 * VANILLA_PUNCH_KNOCKBACK_SCALE / 5.0;
        let expected_z = 4.0 * 2.0 * VANILLA_PUNCH_KNOCKBACK_SCALE / 5.0;
        assert_approx_f64(punch[0], expected_x, 1e-12);
        assert_approx_f64(punch[1], 0.1, 1e-12);
        assert_approx_f64(punch[2], expected_z, 1e-12);

        let punch_vanilla = compute_punch_impulse_vanilla_arrow(3.0, 4.0, 2);
        assert_eq!(punch, punch_vanilla);
    }

    #[test]
    fn damage_source_void_starve_and_magic_resistance_and_epf() {
        let helm = make_enchanted_stack(310, "ench", &[(EnchantmentId::Protection, 4)]);
        let chest = make_enchanted_stack(311, "ench", &[(EnchantmentId::Protection, 4)]);
        let legs = make_enchanted_stack(312, "ench", &[(EnchantmentId::Protection, 4)]);
        let boots = make_enchanted_stack(313, "ench", &[(EnchantmentId::Protection, 4)]);
        let armor = [Some(&helm), Some(&chest), Some(&legs), Some(&boots)];

        // Starve: bypasses armor, ignores Resistance (isDamageAbsolute), ignores EPF
        assert!(DamageSourceKind::Starve.ignores_resistance());
        assert!(DamageSourceKind::Starve.ignores_epf());
        let starve = compute_damage_after_armor_and_enchants(
            10.0,
            &DefenseContext {
                armor: &armor,
                source: DamageSourceKind::Starve,
                resistance_level: 2,
                is_sword_blocking: true,
                epf_roll: None,
            },
        );
        assert_approx(starve.after_armor, 10.0, 1e-5);
        assert_approx(starve.after_resistance, 10.0, 1e-5);
        assert_eq!(starve.raw_epf, 0);
        assert_approx(starve.expected_damage, 10.0, 1e-5);

        // Void (outOfWorld): bypasses armor, ignores Resistance (EntityLivingBase.java:874 `var1 != DamageSource.outOfWorld`),
        // ignores EPF (EnchantmentProtection.java:40 `canHarmInCreative()`)
        assert!(DamageSourceKind::Void.ignores_resistance());
        assert!(DamageSourceKind::Void.ignores_epf());
        let void_dmg = compute_damage_after_armor_and_enchants(
            10.0,
            &DefenseContext {
                armor: &armor,
                source: DamageSourceKind::Void,
                resistance_level: 2,
                is_sword_blocking: true,
                epf_roll: None,
            },
        );
        assert_approx(void_dmg.after_armor, 10.0, 1e-5);
        assert_approx(void_dmg.after_resistance, 10.0, 1e-5);
        assert_eq!(void_dmg.raw_epf, 0);
        assert_approx(void_dmg.expected_damage, 10.0, 1e-5);

        // Magic: bypasses armor, but BOTH Resistance and Protection EPF apply!
        assert!(!DamageSourceKind::Magic.ignores_resistance());
        assert!(!DamageSourceKind::Magic.ignores_epf());
        let magic_dmg = compute_damage_after_armor_and_enchants(
            10.0,
            &DefenseContext {
                armor: &armor,
                source: DamageSourceKind::Magic,
                resistance_level: 1, // -20% -> 8.0
                is_sword_blocking: true,
                epf_roll: None,
            },
        );
        assert_approx(magic_dmg.after_armor, 10.0, 1e-5);
        assert_approx(magic_dmg.after_resistance, 8.0, 1e-5);
        assert_eq!(magic_dmg.raw_epf, 20);
        assert_approx(magic_dmg.expected_damage, 8.0 * 0.4, 1e-5);
    }

    #[test]
    fn bow_damage_charge_and_power_v_exact_189() {
        // Unenchanted full-charge bow: arrow_damage = 2.0, speed = 3.0 -> k = 6, crit bonus 0..=4 -> 6..=10
        let plain_bow = ItemStack::new(261, 1, 0);
        let res = compute_bow_damage(&plain_bow, 20, None, None);
        assert_approx(res.charge, 1.0, 1e-6);
        assert_approx(res.launch_speed, 3.0, 1e-6);
        assert!(res.is_critical);
        assert_eq!(res.min_damage, 6);
        assert_eq!(res.max_damage, 10);
        assert_approx(res.expected_damage, 8.0, 1e-5);

        // Power V + Flame + Punch II + Infinity full charge:
        // arrow_damage = 2.0 + 5*0.5 + 0.5 = 5.0; k = 15; crit bonus nextInt(9) = 0..=8 -> 15..=23 (avg 19.0)
        let god_bow = make_enchanted_stack(
            261,
            "ench",
            &[
                (EnchantmentId::Power, 5),
                (EnchantmentId::Punch, 2),
                (EnchantmentId::Flame, 1),
                (EnchantmentId::Infinity, 1),
            ],
        );
        let res_god = compute_bow_damage(&god_bow, 20, None, None);
        assert!(res_god.is_critical);
        assert_eq!(res_god.min_damage, 15);
        assert_eq!(res_god.max_damage, 23);
        assert_approx(res_god.expected_damage, 19.0, 1e-5);
        assert_eq!(res_god.flame_fire_ticks, 100);
        assert_eq!(res_god.punch_level, 2);
        assert!(res_god.has_infinity);
    }

    #[test]
    fn full_prot_iv_diamond_armor_mitigation_and_epf_caps() {
        let helm = make_enchanted_stack(310, "ench", &[(EnchantmentId::Protection, 4)]);
        let chest = make_enchanted_stack(311, "ench", &[(EnchantmentId::Protection, 4)]);
        let legs = make_enchanted_stack(312, "ench", &[(EnchantmentId::Protection, 4)]);
        let boots = make_enchanted_stack(313, "ench", &[(EnchantmentId::Protection, 4)]);
        let armor = [Some(&helm), Some(&chest), Some(&legs), Some(&boots)];

        let res = compute_damage_after_armor_and_enchants(
            100.0,
            &DefenseContext {
                armor: &armor,
                source: DamageSourceKind::Melee,
                resistance_level: 0,
                is_sword_blocking: false,
                epf_roll: None,
            },
        );

        // Full diamond = 20 armor points -> 80% base reduction -> 20.0 after armor
        assert_eq!(res.armor_points, 20);
        assert_approx(res.after_armor, 20.0, 1e-5);
        // Prot IV per piece = floor((6+16)/3 * 0.75) = 5 -> 4 * 5 = 20 EPF
        assert_eq!(res.raw_epf, 20);
        assert_eq!(res.capped_epf, 20);
        // Roll in 10..=20 -> min_effective_epf = 10 (40% reduction), max = 20 (80% reduction), avg = 15 (60% reduction)
        assert_eq!(res.min_effective_epf, 10);
        assert_eq!(res.max_effective_epf, 20);
        assert_approx(res.expected_effective_epf, 15.0, 1e-5);
        // Combined mitigation on 100.0 raw damage: min = 4.0 (96%), avg = 8.0 (92%), max = 12.0 (88%)
        assert_approx(res.min_damage, 4.0, 1e-5);
        assert_approx(res.expected_damage, 8.0, 1e-5);
        assert_approx(res.max_damage, 12.0, 1e-5);

        // Sword blocking + Resistance I on top of Full Prot IV Diamond against 18.25 (Sharp V Diamond Crit):
        // 1. Block: (18.25 + 1.0) * 0.5 = 9.625
        // 2. Armor (20 pts, 0.2x): 9.625 * 0.2 = 1.925
        // 3. Resistance I (-20%, 0.8x): 1.925 * 0.8 = 1.54
        // 4. Prot IV expected (0.4x): 1.54 * 0.4 = 0.616
        let res_block = compute_damage_after_armor_and_enchants(
            18.25,
            &DefenseContext {
                armor: &armor,
                source: DamageSourceKind::Melee,
                resistance_level: 1,
                is_sword_blocking: true,
                epf_roll: None,
            },
        );
        assert_approx(res_block.after_blocking, 9.625, 1e-5);
        assert_approx(res_block.after_armor, 1.925, 1e-5);
        assert_approx(res_block.after_resistance, 1.54, 1e-5);
        assert_approx(res_block.expected_damage, 0.616, 1e-4);

        // EPF cap at 25 then roll clamped at 20:
        // 2x Prot IV (5+5) + 2x Blast Prot IV (11+11) = 32 raw -> capped at 25 -> roll in 13..=25 clamped to 20
        let bp_helm = make_enchanted_stack(310, "ench", &[(EnchantmentId::BlastProtection, 4)]);
        let bp_chest = make_enchanted_stack(311, "ench", &[(EnchantmentId::BlastProtection, 4)]);
        let blast_armor = [Some(&bp_helm), Some(&bp_chest), Some(&legs), Some(&boots)];
        let res_blast = compute_damage_after_armor_and_enchants(
            100.0,
            &DefenseContext {
                armor: &blast_armor,
                source: DamageSourceKind::Explosion,
                resistance_level: 0,
                is_sword_blocking: false,
                epf_roll: None,
            },
        );
        assert_eq!(res_blast.raw_epf, 32);
        assert_eq!(res_blast.capped_epf, 25);
        assert_eq!(res_blast.min_effective_epf, 13);
        assert_eq!(res_blast.max_effective_epf, 20);
        // Mean of [13,14,15,16,17,18,19,20,20,20,20,20,20] = 232 / 13
        assert_approx(res_blast.expected_effective_epf, 232.0 / 13.0, 1e-5);

        // Feather Falling IV on boots = 18 EPF, fall bypasses base armor
        let ff_boots = make_enchanted_stack(
            313,
            "ench",
            &[
                (EnchantmentId::Protection, 4),
                (EnchantmentId::FeatherFalling, 4),
            ],
        );
        let fall_armor = [Some(&helm), Some(&chest), Some(&legs), Some(&ff_boots)];
        let res_fall = compute_damage_after_armor_and_enchants(
            20.0,
            &DefenseContext {
                armor: &fall_armor,
                source: DamageSourceKind::Fall,
                resistance_level: 0,
                is_sword_blocking: true, // fall is unblockable!
                epf_roll: None,
            },
        );
        assert_approx(res_fall.after_blocking, 20.0, 1e-5);
        assert_approx(res_fall.after_armor, 20.0, 1e-5);
        assert_eq!(res_fall.raw_epf, 38); // 4*5 + 18 = 38
        assert_eq!(res_fall.capped_epf, 25);
    }

    #[test]
    fn tool_efficiency_aqua_affinity_depth_strider_and_unbreaking() {
        // Efficiency bonus: level^2 + 1 -> [0, 2, 5, 10, 17, 26]
        assert_eq!(efficiency_speed_bonus(0), 0.0);
        assert_eq!(efficiency_speed_bonus(1), 2.0);
        assert_eq!(efficiency_speed_bonus(2), 5.0);
        assert_eq!(efficiency_speed_bonus(3), 10.0);
        assert_eq!(efficiency_speed_bonus(4), 17.0);
        assert_eq!(efficiency_speed_bonus(5), 26.0);

        // Diamond Pickaxe (8.0) + Efficiency V (+26.0) + Haste II (1.4x) = 47.6 -> instant mine stone (hardness 1.5)!
        let speed_haste2 = compute_mining_speed(&MiningSpeedContext {
            base_tool_speed: tool_base_mining_speed(278),
            efficiency_level: 5,
            haste_level: 2,
            ..Default::default()
        });
        assert_approx(speed_haste2, 47.6, 1e-4);
        assert_eq!(compute_block_break_ticks(1.5, speed_haste2, true), Some(0));

        // Aqua Affinity gives exact 5x underwater mining speed compared to without
        let underwater_no_aa = compute_mining_speed(&MiningSpeedContext {
            base_tool_speed: 8.0,
            efficiency_level: 5,
            in_water: true,
            has_aqua_affinity: false,
            on_ground: true,
            ..Default::default()
        });
        let underwater_with_aa = compute_mining_speed(&MiningSpeedContext {
            base_tool_speed: 8.0,
            efficiency_level: 5,
            in_water: true,
            has_aqua_affinity: true,
            on_ground: true,
            ..Default::default()
        });
        assert_approx(underwater_with_aa / underwater_no_aa, 5.0, 1e-5);
        assert_approx(underwater_with_aa, 34.0, 1e-5);

        // Depth Strider: 1/3 per level on ground
        let ds1 = compute_depth_strider(1, true, 0.1);
        let ds2 = compute_depth_strider(2, true, 0.1);
        let ds3 = compute_depth_strider(3, true, 0.1);
        assert_approx(ds1.drag_reduction_fraction, 1.0 / 3.0, 1e-6);
        assert_approx(ds2.drag_reduction_fraction, 2.0 / 3.0, 1e-6);
        assert_approx(ds3.drag_reduction_fraction, 1.0, 1e-6);
        assert_approx(ds3.water_acceleration, 0.1, 1e-6);
        assert_approx(ds3.water_drag, 0.54600006, 1e-6);
        // Halved when off-ground
        let ds3_air = compute_depth_strider(3, false, 0.1);
        assert_approx(ds3_air.drag_reduction_fraction, 0.5, 1e-6);

        // Unbreaking survival probability: tools vs armor
        assert_approx_f64(unbreaking_survival_probability(0, false), 0.0, 1e-9);
        assert_approx_f64(unbreaking_survival_probability(1, false), 0.5, 1e-9);
        assert_approx_f64(unbreaking_survival_probability(2, false), 2.0 / 3.0, 1e-9);
        assert_approx_f64(unbreaking_survival_probability(3, false), 0.75, 1e-9);
        assert_approx_f64(effective_durability(1561, 3, false), 1561.0 * 4.0, 1e-6);

        // Armor: 0.4 * level / (level + 1)
        assert_approx_f64(unbreaking_survival_probability(1, true), 0.20, 1e-9);
        assert_approx_f64(unbreaking_survival_probability(2, true), 0.4 * 2.0 / 3.0, 1e-9);
        assert_approx_f64(unbreaking_survival_probability(3, true), 0.30, 1e-9);
        assert_approx_f64(unbreaking_damage_probability(3, true), 0.70, 1e-9);
    }

    #[test]
    fn all_32_vanilla_189_foods_and_milk_effects() {
        assert_eq!(ALL_VANILLA_189_FOODS.len(), 32);

        for food in ALL_VANILLA_189_FOODS {
            let looked_up = food_stats(food.item_id, food.metadata)
                .expect("every vanilla food must resolve in food_stats");
            assert_eq!(looked_up, food);
            assert_eq!(food.eat_ticks, 32);
            assert!(food.hunger >= 1 && food.hunger <= 10);
        }

        // Steak & Cooked Porkchop: 8 hunger, 0.8 sat_mod -> 12.8 saturation
        let steak = food_stats(364, 0).unwrap();
        assert_eq!(steak.hunger, 8);
        assert_approx(steak.saturation_points(), 12.8, 1e-5);

        // Golden Carrot: 6 hunger, 1.2 sat_mod -> 14.4 saturation
        let gcarrot = food_stats(396, 0).unwrap();
        assert_eq!(gcarrot.hunger, 6);
        assert_approx(gcarrot.saturation_points(), 14.4, 1e-5);

        // Golden Apple (322:0): 4 hunger, 9.6 sat, always edible, Absorption I (2400t) + Regen II (100t)
        let gapple = food_stats(322, 0).unwrap();
        assert!(gapple.always_edible);
        assert_eq!(gapple.hunger, 4);
        assert_approx(gapple.saturation_points(), 9.6, 1e-5);
        assert_eq!(gapple.effects.len(), 2);
        assert_eq!(gapple.effects[0].effect_id, status_effect::ABSORPTION);
        assert_eq!(gapple.effects[0].duration_ticks, 2400);
        assert_eq!(gapple.effects[1].effect_id, status_effect::REGENERATION);
        assert_eq!(gapple.effects[1].amplifier, 1);
        assert_eq!(gapple.effects[1].duration_ticks, 100);

        // Notch Apple (322:1): Absorption I (2400t), Regen V (600t, amp 4), Resistance I (6000t), Fire Res I (6000t)
        let notch = food_stats(322, 1).unwrap();
        assert!(notch.always_edible);
        assert_eq!(notch.effects.len(), 4);
        assert_eq!(notch.effects[1].effect_id, status_effect::REGENERATION);
        assert_eq!(notch.effects[1].amplifier, 4);
        assert_eq!(notch.effects[1].duration_ticks, 600);
        assert_eq!(notch.effects[2].effect_id, status_effect::RESISTANCE);
        assert_eq!(notch.effects[2].duration_ticks, 6000);
        assert_eq!(notch.effects[3].effect_id, status_effect::FIRE_RESISTANCE);
        assert_eq!(notch.effects[3].duration_ticks, 6000);

        // Milk Bucket (335): 32 ticks, clears effects, returns empty bucket (325)
        let milk = food_stats(335, 0).unwrap();
        assert_eq!(milk.eat_ticks, 32);
        assert_eq!(milk.hunger, 0);
        assert!(milk.always_edible);
        assert!(milk.clears_status_effects);
        assert_eq!(milk.return_item_id, Some(325));
    }

    #[test]
    fn decode_189_potion_bitfields() {
        // Splash Healing II: 0x4000 | 0x0020 | 5 = 16421 (0x4025)
        let splash_heal2 = decode_potion_damage(16421);
        assert_eq!(splash_heal2.potion_id, 5);
        assert_eq!(splash_heal2.effect, PotionEffectType::Healing);
        assert_eq!(splash_heal2.status_effect_id, Some(status_effect::INSTANT_HEALTH));
        assert!(splash_heal2.is_tier_two_bit);
        assert!(!splash_heal2.is_extended_bit);
        assert!(splash_heal2.is_splash);
        assert_eq!(splash_heal2.tier, 2);
        assert_eq!(splash_heal2.amplifier, 1);
        assert_eq!(splash_heal2.duration_ticks, 1);
        assert_eq!(splash_heal2.instant_hp, 8);

        // Drinkable Strength II: 0x2000 | 0x0020 | 9 = 8233 -> 1:30 (1800 ticks)
        let str2 = decode_potion_damage(8233);
        assert_eq!(str2.potion_id, 9);
        assert_eq!(str2.effect, PotionEffectType::Strength);
        assert!(str2.is_tier_two_bit);
        assert!(!str2.is_extended_bit);
        assert!(!str2.is_splash);
        assert_eq!(str2.tier, 2);
        assert_eq!(str2.duration_ticks, 1800);

        // Drinkable Extended Swiftness: 0x2000 | 0x0040 | 2 = 8258 -> 8:00 (9600 ticks)
        let speed_ext = decode_potion_damage(8258);
        assert_eq!(speed_ext.potion_id, 2);
        assert_eq!(speed_ext.effect, PotionEffectType::Swiftness);
        assert!(!speed_ext.is_tier_two_bit);
        assert!(speed_ext.is_extended_bit);
        assert!(!speed_ext.is_splash);
        assert_eq!(speed_ext.tier, 1);
        assert_eq!(speed_ext.duration_ticks, 9600);

        // Splash Extended Fire Resistance: 0x4000 | 0x0040 | 3 = 16451 -> floor(7200*0.75 + 0.5 + 0.5) = 7201 ticks (PotionHelper.java:329)
        let splash_fres_ext = decode_potion_damage(16451);
        assert_eq!(splash_fres_ext.effect, PotionEffectType::FireResistance);
        assert!(splash_fres_ext.is_splash);
        assert!(splash_fres_ext.is_extended_bit);
        assert_eq!(splash_fres_ext.duration_ticks, 7201);

        // Splash Poison I: 0x4000 | 4 = 16388 -> floor(900*0.75 + 0.5 + 0.5) = 676 ticks (PotionHelper.java:329)
        let splash_poison = decode_potion_damage(16388);
        assert_eq!(splash_poison.effect, PotionEffectType::Poison);
        assert_eq!(splash_poison.tier, 1);
        assert_eq!(splash_poison.duration_ticks, 676);

        // Splash Harming II: 0x4000 | 0x0020 | 12 = 16428 -> 12 HP instant damage
        let splash_harm2 = decode_potion_damage(16428);
        assert_eq!(splash_harm2.effect, PotionEffectType::Harming);
        assert_eq!(splash_harm2.tier, 2);
        assert_eq!(splash_harm2.instant_hp, 12);

        // Water bottle (0) and Awkward potion (16)
        let water = decode_potion_damage(0);
        assert_eq!(water.effect, PotionEffectType::None);
        assert_eq!(water.status_effect_id, None);
        assert_eq!(water.tier, 0);
        assert!(!water.is_splash);
    }

    #[test]
    fn weakness_zero_damage_gate_absorption_and_protection_helpers() {
        // Bare fist (1.0) + Weakness II (-1.0) = 0.0 -> EntityPlayer.java:956 skips attack entirely!
        let mut ctx = MeleeAttackContext::new(None);
        ctx.weakness_level = 2;
        ctx.is_sprinting = true;
        ctx.crit = CritConditions::falling_crit();
        let res = compute_melee_damage(&ctx);
        assert_eq!(res.attribute_damage, 0.0);
        assert_eq!(res.total_damage, 0.0);
        assert!(!res.is_critical);
        assert_eq!(res.effective_knockback_level, 0);
        assert_eq!(res.knockback_impulse, [0.0, 0.0, 0.0]);
        assert_eq!(res.fire_aspect_ticks, 0);

        // Absorption deduction (`EntityPlayer.damageEntity`)
        assert_eq!(apply_absorption(3.0, 4.0), (0.0, 1.0));
        assert_eq!(apply_absorption(6.0, 4.0), (2.0, 0.0));

        // Fire Protection IV reduces burn ticks by 60% (`100 - floor(100 * 0.6) = 40`)
        assert_eq!(fire_protection_burn_ticks(100, 4), 40);
        assert_eq!(fire_protection_burn_ticks(100, 0), 100);

        // Blast Protection IV (`EnchantmentProtection.func_92092_a`)
        assert_approx_f64(blast_protection_knockback(10.0, 4), 4.0, 1e-9);

        // Bane of Arthropods V Slowness IV duration: 20..=69 ticks (`20 + nextInt(50)`)
        assert_eq!(bane_of_arthropods_slowness_ticks(5), Some((20, 69)));
        assert_eq!(bane_of_arthropods_slowness_ticks(0), None);

        // Thorns damage range (`1..=4` for lvl 1..=10, `lvl - 10` for lvl > 10)
        assert_eq!(thorns_damage_range(3), (1, 4));
        assert_eq!(thorns_damage_range(15), (5, 5));
    }

    #[test]
    fn wave1b_custom_nbt_attribute_modifiers_and_independent_crit_flag() {
        // Stick (280) with custom NBT AttributeModifiers (+9.0 generic.attackDamage) -> base 1.0 + 9.0 = 10.0!
        let mut attr = NbtCompound::new();
        attr.set_string("AttributeName", "generic.attackDamage");
        attr.set_string("Name", "custom_dmg");
        attr.set_double("Amount", 9.0);
        attr.set_int("Operation", 0);
        let mut tag = NbtCompound::new();
        tag.set_list("AttributeModifiers", vec![NbtTag::Compound(attr)]);
        let custom_stick = ItemStack::with_nbt(280, 1, 0, tag);

        let ctx = MeleeAttackContext::new(Some(&custom_stick));
        let res = compute_melee_damage(&ctx);
        assert_eq!(res.attribute_damage, 10.0);
        assert_eq!(res.total_damage, 10.0);

        // Weakness III on fist (attr = 0.0) + Sharpness I stick (ench = 1.25) with crit conditions:
        // EntityPlayer.java:957-966 sets is_critical = true independently, while gating 1.5x by attr > 0.
        let mut sharp = NbtCompound::new();
        sharp.set_short("id", Enchantment::SHARPNESS);
        sharp.set_short("lvl", 1);
        let mut ench_tag = NbtCompound::new();
        ench_tag.set_list("ench", vec![NbtTag::Compound(sharp)]);
        let sharp_stick = ItemStack::with_nbt(280, 1, 0, ench_tag);

        let mut ctx2 = MeleeAttackContext::new(Some(&sharp_stick));
        ctx2.weakness_level = 3; // 1.0 - 1.5 = -0.5 -> clamped to 0.0
        ctx2.crit = CritConditions::falling_crit();
        let res2 = compute_melee_damage(&ctx2);
        assert_eq!(res2.attribute_damage, 0.0);
        assert!(res2.is_critical, "is_critical must be computed independently of attribute_damage > 0");
        assert_eq!(res2.total_damage, 1.25);
    }

    #[test]
    fn pass2_signed_potion_amplifiers_and_vanilla_mathhelper_kb_lut() {
        // Raw amplifier 255 in Protocol 47 is signed i8(-1) -> level = -1 + 1 = 0 (neutral)
        assert_eq!(signed_potion_level(255), 0);
        // Raw amplifier 254 is signed i8(-2) -> level = -1
        assert_eq!(signed_potion_level(254), -1);
        // Raw amplifier 0 is level 1
        assert_eq!(signed_potion_level(0), 1);

        // Negative Weakness (-1, raw 254): vanilla adds +0.5 damage (`-0.5 * -1`) instead of subtracting!
        let mut ctx = MeleeAttackContext::new(None);
        ctx.weakness_level = signed_potion_level(254);
        let res = compute_melee_damage(&ctx);
        assert_eq!(res.attribute_damage, 1.5);

        // Negative Resistance (-1, raw 254): vanilla `25 - (-1)*5 = 30`, `damage * 30 / 25 = 1.2x`!
        let def = DefenseContext {
            armor: &[],
            source: DamageSourceKind::Melee,
            resistance_level: signed_potion_level(254),
            is_sword_blocking: false,
            epf_roll: Some(0.5),
        };
        let dmg = compute_damage_after_armor_and_enchants(10.0, &def);
        assert!((dmg.rolled_damage - 12.0).abs() < 1e-5, "got {}", dmg.rolled_damage);

        // Knockback uses exact vanilla 65536-entry MathHelper LUT (yaw = 45 deg)
        let kb = compute_knockback_impulse(45.0, 2, false);
        let rad = 45.0_f32 * 3.1415927_f32 / 180.0_f32;
        let expected_dx = f64::from(-math_helper_sin(rad) * 2.0_f32 * 0.5_f32);
        let expected_dz = f64::from(math_helper_cos(rad) * 2.0_f32 * 0.5_f32);
        assert_eq!(kb[0], expected_dx);
        assert_eq!(kb[1], 0.1);
        assert_eq!(kb[2], expected_dz);
    }
}
