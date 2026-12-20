//! Damage sources, protection values and fall damage rules.

use super::ceiling_float_int;
#[cfg(test)]
use valkyria_core::JavaRandom;
use valkyria_core::jmath::floor_float;

/// Vanilla 1.8.9 damage source kinds (`net.minecraft.util.DamageSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DamageSourceKind {
    InFire,
    LightningBolt,
    OnFire,
    Lava,
    InWall,
    Drown,
    Starve,
    Cactus,
    Fall,
    OutOfWorld,
    Generic,
    Magic,
    Wither,
    Anvil,
    FallingBlock,
    Mob,
    Player,
    Arrow,
    Fireball,
    Thrown,
    IndirectMagic,
    Thorns,
    Explosion,
}

/// Exact vanilla 1.8.9 `net.minecraft.util.DamageSource` flags and constructors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageSource {
    pub kind: DamageSourceKind,
    /// `isUnblockable()` — bypasses armor (`Void/OutOfWorld`, `Starve`, `Drown`, `Fall`, `Magic`, `OnFire`, `InWall`, `Wither`, `Generic`, `IndirectMagic`).
    pub unblockable: bool,
    /// `canHarmInCreative()` — bypasses creative invulnerability and Protection EPF (`OutOfWorld`).
    pub allowed_in_creative: bool,
    /// `isDamageAbsolute()` — bypasses Resistance potion and Protection EPF (`Starve`).
    pub absolute: bool,
    /// `isFireDamage()` — blocked by Fire Resistance potion, reduced by Fire Protection EPF.
    pub fire: bool,
    /// `isProjectile()` — reduced by Projectile Protection EPF.
    pub projectile: bool,
    /// `isMagicDamage()`.
    pub magic: bool,
    /// `isExplosion()` — reduced by Blast Protection EPF.
    pub explosion: bool,
    /// `isDifficultyScaled()`.
    pub difficulty_scaled: bool,
    /// `getHungerDamage()` (`0.3F` default, `0.0F` if unblockable or absolute).
    pub hunger_damage: f32,
}

impl DamageSource {
    const fn base(kind: DamageSourceKind) -> Self {
        Self {
            kind,
            unblockable: false,
            allowed_in_creative: false,
            absolute: false,
            fire: false,
            projectile: false,
            magic: false,
            explosion: false,
            difficulty_scaled: false,
            hunger_damage: 0.3,
        }
    }

    pub const fn in_fire() -> Self {
        let mut s = Self::base(DamageSourceKind::InFire);
        s.fire = true;
        s
    }

    pub const fn lightning_bolt() -> Self {
        Self::base(DamageSourceKind::LightningBolt)
    }

    pub const fn on_fire() -> Self {
        let mut s = Self::base(DamageSourceKind::OnFire);
        s.unblockable = true;
        s.hunger_damage = 0.0;
        s.fire = true;
        s
    }

    pub const fn lava() -> Self {
        let mut s = Self::base(DamageSourceKind::Lava);
        s.fire = true;
        s
    }

    pub const fn in_wall() -> Self {
        let mut s = Self::base(DamageSourceKind::InWall);
        s.unblockable = true;
        s.hunger_damage = 0.0;
        s
    }

    pub const fn drown() -> Self {
        let mut s = Self::base(DamageSourceKind::Drown);
        s.unblockable = true;
        s.hunger_damage = 0.0;
        s
    }

    pub const fn starve() -> Self {
        let mut s = Self::base(DamageSourceKind::Starve);
        s.unblockable = true;
        s.absolute = true;
        s.hunger_damage = 0.0;
        s
    }

    pub const fn cactus() -> Self {
        Self::base(DamageSourceKind::Cactus)
    }

    pub const fn fall() -> Self {
        let mut s = Self::base(DamageSourceKind::Fall);
        s.unblockable = true;
        s.hunger_damage = 0.0;
        s
    }

    pub const fn out_of_world() -> Self {
        let mut s = Self::base(DamageSourceKind::OutOfWorld);
        s.unblockable = true;
        s.allowed_in_creative = true;
        s.hunger_damage = 0.0;
        s
    }

    /// Alias for [`Self::out_of_world`] (void damage).
    pub const fn void() -> Self {
        Self::out_of_world()
    }

    pub const fn generic() -> Self {
        let mut s = Self::base(DamageSourceKind::Generic);
        s.unblockable = true;
        s.hunger_damage = 0.0;
        s
    }

    pub const fn magic() -> Self {
        let mut s = Self::base(DamageSourceKind::Magic);
        s.unblockable = true;
        s.magic = true;
        s.hunger_damage = 0.0;
        s
    }

    pub const fn wither() -> Self {
        let mut s = Self::base(DamageSourceKind::Wither);
        s.unblockable = true;
        s.hunger_damage = 0.0;
        s
    }

    pub const fn anvil() -> Self {
        Self::base(DamageSourceKind::Anvil)
    }

    pub const fn falling_block() -> Self {
        Self::base(DamageSourceKind::FallingBlock)
    }

    pub const fn mob() -> Self {
        Self::base(DamageSourceKind::Mob)
    }

    pub const fn player() -> Self {
        Self::base(DamageSourceKind::Player)
    }

    pub const fn arrow() -> Self {
        let mut s = Self::base(DamageSourceKind::Arrow);
        s.projectile = true;
        s
    }

    pub const fn fireball() -> Self {
        let mut s = Self::base(DamageSourceKind::Fireball);
        s.fire = true;
        s.projectile = true;
        s
    }

    pub const fn thrown() -> Self {
        let mut s = Self::base(DamageSourceKind::Thrown);
        s.projectile = true;
        s
    }

    pub const fn indirect_magic() -> Self {
        let mut s = Self::base(DamageSourceKind::IndirectMagic);
        s.unblockable = true;
        s.magic = true;
        s.hunger_damage = 0.0;
        s
    }

    pub const fn thorns() -> Self {
        let mut s = Self::base(DamageSourceKind::Thorns);
        s.magic = true;
        s
    }

    pub const fn explosion() -> Self {
        let mut s = Self::base(DamageSourceKind::Explosion);
        s.explosion = true;
        s.difficulty_scaled = true;
        s
    }
}

/// Vanilla 1.8.9 `EnchantmentProtection.protectionType` (`0..=4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProtectionEnchantment {
    /// Protection (`protectionType = 0`, factor `0.75`).
    Protection,
    /// Fire Protection (`protectionType = 1`, factor `1.25`).
    FireProtection,
    /// Feather Falling (`protectionType = 2`, factor `2.5`).
    FeatherFalling,
    /// Blast Protection (`protectionType = 3`, factor `1.5`).
    BlastProtection,
    /// Projectile Protection (`protectionType = 4`, factor `1.5`).
    ProjectileProtection,
}

/// A single protection enchantment entry on one armor piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProtectionEnchantEntry {
    pub kind: ProtectionEnchantment,
    pub level: i32,
}

impl ProtectionEnchantEntry {
    #[inline]
    pub const fn new(kind: ProtectionEnchantment, level: i32) -> Self {
        Self { kind, level }
    }

    /// Exact `EnchantmentProtection.calcModifierDamage(int level, DamageSource source)`
    /// (`EnchantmentProtection.java` lines 39-56).
    #[inline]
    pub fn calc_modifier_damage(self, source: &DamageSource) -> i32 {
        if source.allowed_in_creative || self.level <= 0 {
            return 0;
        }
        let f = (6 + self.level * self.level) as f32 / 3.0_f32;
        match self.kind {
            ProtectionEnchantment::Protection => floor_float(f * 0.75_f32),
            ProtectionEnchantment::FireProtection if source.fire => floor_float(f * 1.25_f32),
            ProtectionEnchantment::FeatherFalling if source.kind == DamageSourceKind::Fall => floor_float(f * 2.5_f32),
            ProtectionEnchantment::BlastProtection if source.explosion => floor_float(f * 1.5_f32),
            ProtectionEnchantment::ProjectileProtection if source.projectile => floor_float(f * 1.5_f32),
            _ => 0,
        }
    }
}

/// Defender's armor, potion effects, and protection enchantments for [`compute_final_damage`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArmorAndEnchantDefense {
    /// Total armor points (`EntityLivingBase.getTotalArmorValue()`, `0..=20` for leather..diamond).
    pub armor_points: i32,
    /// Whether the entity is wearing a helmet (`getEquipmentInSlot(4) != null`), which reduces
    /// `Anvil` and `FallingBlock` damage by `25%` (`*= 0.75F`) before armor/potion calculations.
    pub has_helmet: bool,
    /// Resistance potion amplifier (`None` = inactive, `Some(0)` = Resistance I = 20%,
    /// `Some(1)` = Resistance II = 40%, ..., `Some(4)` = Resistance V = 100%).
    pub resistance_amplifier: Option<i32>,
    /// Fire Resistance potion active (`EntityLivingBase.attackEntityFrom` line 625).
    pub has_fire_resistance: bool,
    /// Creative / invulnerable (`capabilities.disableDamage`).
    pub is_invulnerable: bool,
    /// All protection enchantments present across worn armor pieces.
    pub protection_enchants: Vec<ProtectionEnchantEntry>,
}

/// Controls how the randomized `[ceil(epf/2), epf]` EPF roll in `EnchantmentHelper` is evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpfRollMode {
    /// Minimum possible vanilla roll: `(epf + 1) >> 1` (`ceil(epf * 0.5)`).
    Min,
    /// Maximum possible vanilla roll: `epf`.
    Max,
    /// Exact integer value clamped to `[(epf + 1) >> 1, epf]`.
    Fixed(i32),
}

/// Sums and clamps raw EPF to `0..=25` (`EnchantmentHelper.getEnchantmentModifierDamage` lines 130-137).
#[cfg(test)]
pub(super) fn calc_raw_epf(enchants: &[ProtectionEnchantEntry], source: &DamageSource) -> i32 {
    let mut epf = 0_i32;
    for &entry in enchants {
        epf += entry.calc_modifier_damage(source);
    }
    epf.clamp(0, 25)
}

/// Rolls the randomized EPF exactly as `EnchantmentHelper.getEnchantmentModifierDamage` line 139:
/// `((epf + 1) >> 1) + rng.next_int((epf >> 1) + 1)`.
///
/// The result is uniformly distributed in `[ceil(epf * 0.5), epf]` (capped at `20` later in
/// `apply_potion_damage_calculations`).
#[cfg(test)]
#[inline]
fn roll_epf_random(raw_epf: i32, rng: &mut JavaRandom) -> i32 {
    let clamped = raw_epf.clamp(0, 25);
    ((clamped + 1) >> 1) + rng.next_int((clamped >> 1) + 1)
}

/// Evaluates a deterministic EPF roll according to [`EpfRollMode`].
#[cfg(test)]
#[inline]
pub(super) fn roll_epf_deterministic(raw_epf: i32, mode: EpfRollMode) -> i32 {
    let clamped = raw_epf.clamp(0, 25);
    let min_roll = (clamped + 1) >> 1;
    let max_roll = min_roll + (clamped >> 1); // == clamped
    match mode {
        EpfRollMode::Min => min_roll,
        EpfRollMode::Max => max_roll,
        EpfRollMode::Fixed(v) => v.clamp(min_roll, max_roll),
    }
}

/// Exact `EntityLivingBase.applyArmorCalculations(DamageSource, float)` (lines 859-868).
#[cfg(test)]
#[inline]
fn apply_armor_calculations(source: &DamageSource, mut damage: f32, armor_points: i32) -> f32 {
    if !source.unblockable {
        let i = 25 - armor_points;
        let f = damage * i as f32;
        damage = f / 25.0_f32;
    }
    damage
}

/// Exact `EntityLivingBase.applyPotionDamageCalculations(DamageSource, float)` (lines 870-898).
///
/// `rolled_epf` is the value returned by `EnchantmentHelper.getEnchantmentModifierDamage`
/// (capped to `20` inside this function).
#[cfg(test)]
#[inline]
fn apply_potion_damage_calculations(
    source: &DamageSource,
    mut damage: f32,
    resistance_amplifier: Option<i32>,
    rolled_epf: i32,
) -> f32 {
    if source.absolute {
        return damage;
    }
    if let Some(amp) = resistance_amplifier
        && source.kind != DamageSourceKind::OutOfWorld
    {
        let i = (amp + 1) * 5;
        let j = 25 - i;
        let f = damage * j as f32;
        damage = f / 25.0_f32;
    }
    if damage <= 0.0_f32 {
        return 0.0_f32;
    }
    let epf = rolled_epf.min(20);
    if epf > 0 && epf <= 20 {
        let j = 25 - epf;
        let f = damage * j as f32;
        damage = f / 25.0_f32;
    }
    damage
}

/// Computes the exact final 1.8.9 damage after invulnerability, Fire Resistance, helmet anvil
/// reduction, armor, Resistance potion, and randomized Protection EPF.
#[cfg(test)]
pub(super) fn compute_final_damage(
    raw_damage: f32,
    source: &DamageSource,
    defense: &ArmorAndEnchantDefense,
    rng: &mut JavaRandom,
) -> f32 {
    if raw_damage <= 0.0_f32 {
        return 0.0_f32;
    }
    if defense.is_invulnerable && !source.allowed_in_creative {
        return 0.0_f32;
    }
    if source.fire && defense.has_fire_resistance {
        return 0.0_f32;
    }

    let mut damage = raw_damage;
    if (source.kind == DamageSourceKind::Anvil || source.kind == DamageSourceKind::FallingBlock) && defense.has_helmet {
        damage *= 0.75_f32;
    }

    damage = apply_armor_calculations(source, damage, defense.armor_points);
    let raw_epf = calc_raw_epf(&defense.protection_enchants, source);
    let rolled_epf = roll_epf_random(raw_epf, rng);
    apply_potion_damage_calculations(source, damage, defense.resistance_amplifier, rolled_epf)
}

/// Deterministic variant of [`compute_final_damage`] using [`EpfRollMode`] (useful for computing
/// exact min/max damage bounds or unit tests).
#[cfg(test)]
pub(super) fn compute_final_damage_deterministic(
    raw_damage: f32,
    source: &DamageSource,
    defense: &ArmorAndEnchantDefense,
    epf_mode: EpfRollMode,
) -> f32 {
    if raw_damage <= 0.0_f32 {
        return 0.0_f32;
    }
    if defense.is_invulnerable && !source.allowed_in_creative {
        return 0.0_f32;
    }
    if source.fire && defense.has_fire_resistance {
        return 0.0_f32;
    }

    let mut damage = raw_damage;
    if (source.kind == DamageSourceKind::Anvil || source.kind == DamageSourceKind::FallingBlock) && defense.has_helmet {
        damage *= 0.75_f32;
    }

    damage = apply_armor_calculations(source, damage, defense.armor_points);
    let raw_epf = calc_raw_epf(&defense.protection_enchants, source);
    let rolled_epf = roll_epf_deterministic(raw_epf, epf_mode);
    apply_potion_damage_calculations(source, damage, defense.resistance_amplifier, rolled_epf)
}

/// Landing surface category for exact 1.8.9 fall damage calculation.
///
/// Verified directly from decompiled 1.8.9 `Block.java`, `BlockSlime.java`, `BlockHay.java`,
/// `BlockWeb.java`, and `Entity.java`:
/// - `Water` and `Cobweb` reset `fallDistance = 0.0F` -> `0` damage.
/// - `SlimeBlock` passes `damageMultiplier = 0.0F` unless sneaking (`is_sneaking == true` -> `1.0F`).
/// - `HayBale` does **NOT** reduce fall damage in 1.8.9 (Hay Bale 80% reduction was added in 1.9;
///   `BlockHay.java` in 1.8.9 has no `onFallenUpon` override).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallLandingSurface {
    /// Any standard solid block (stone, dirt, hay bale in 1.8.9, bed in 1.8.9, farmland, etc.).
    Solid,
    /// Water (`Entity.handleWaterMovement` calls `resetHeight` -> `fallDistance = 0`).
    Water,
    /// Cobweb (`BlockWeb.onEntityCollidedWithBlock` calls `setInWeb` -> `fallDistance = 0`).
    Cobweb,
    /// Slime block (`BlockSlime.onFallenUpon`: `0.0F` unless sneaking, `1.0F` if sneaking).
    SlimeBlock,
}

/// Computes exact 1.8.9 raw fall damage before Resistance / Feather Falling / Protection EPF
/// (`EntityLivingBase.fall` lines 814-819 + `EntityPlayer.fall` line 1377 + `BlockSlime.onFallenUpon`).
///
/// - `jump_boost_amplifier`: `None` if Jump Boost is inactive, `Some(0)` for Jump Boost I
///   (reduces effective fall distance by `1.0`), `Some(1)` for Jump Boost II (by `2.0`), etc.
/// - `allow_flying_or_creative`: `true` if `capabilities.allowFlying` (Creative / Spectator).
/// - Returns `ceil(fall_distance - 3.0 - jump_boost_reduction)` clamped at `>= 0.0`.
pub fn compute_fall_damage(
    fall_distance: f32,
    jump_boost_amplifier: Option<i32>,
    surface: FallLandingSurface,
    is_sneaking: bool,
    allow_flying_or_creative: bool,
) -> f32 {
    if allow_flying_or_creative {
        return 0.0;
    }

    let multiplier = match surface {
        FallLandingSurface::Water | FallLandingSurface::Cobweb => return 0.0,
        FallLandingSurface::SlimeBlock => {
            if is_sneaking {
                1.0_f32
            } else {
                0.0_f32
            }
        }
        FallLandingSurface::Solid => 1.0_f32,
    };

    let jump_reduction = match jump_boost_amplifier {
        Some(amp) => (amp + 1) as f32,
        None => 0.0_f32,
    };

    let damage = ceiling_float_int((fall_distance - 3.0_f32 - jump_reduction) * multiplier);
    if damage > 0 { damage as f32 } else { 0.0 }
}
