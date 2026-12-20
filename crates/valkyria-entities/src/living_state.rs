//! Minecraft 1.8.9 (Protocol 47) client-side living entity metadata decoder, equipment tracker,
//! entity status event decoder, and riding/leash attachment tracker.
//!
//! Matches vanilla 1.8.9 (`net.minecraft.entity.DataWatcher`, `Entity`, `EntityLivingBase`,
//! `EntityAgeable`, `EntitySheep`, `EntityCreeper`, `EntitySlime`, `EntityMagmaCube`,
//! `EntityVillager`, `EntityWolf`, `EntityHorse`, `EntityEnderman`, `EntityItem`,
//! `EntityArmorStand`, `S04PacketEntityEquipment`, `S19PacketEntityStatus`, and
//! `S1BPacketEntityAttach`).

use valkyria_core::BlockPos;
use valkyria_nbt::combat_and_enchants::EnchantmentId;
use valkyria_nbt::{ItemStack, NbtTag};

use crate::FastIntMap;
use crate::entity::{EntityKind, default_dimensions, wrap_angle_delta_f32};

// ---------------------------------------------------------------------------
// Exact `java.util.Random` 48-bit LCG helpers (1:1 vanilla client RNG)
// ---------------------------------------------------------------------------

const JAVA_LCG_MULTIPLIER: u64 = 0x5DEE_CE66_D;
const JAVA_LCG_ADDEND: u64 = 0xB;
const JAVA_LCG_MASK: u64 = (1u64 << 48) - 1;

#[inline]
const fn java_lcg_seed(seed: i64) -> u64 {
    ((seed as u64) ^ JAVA_LCG_MULTIPLIER) & JAVA_LCG_MASK
}

#[inline]
fn java_lcg_next(state: &mut u64, bits: u32) -> u32 {
    *state = state
        .wrapping_mul(JAVA_LCG_MULTIPLIER)
        .wrapping_add(JAVA_LCG_ADDEND)
        & JAVA_LCG_MASK;
    (*state >> (48 - bits)) as u32
}

#[inline]
fn java_lcg_next_float(state: &mut u64) -> f32 {
    (java_lcg_next(state, 24) as f32) / ((1u32 << 24) as f32)
}

#[inline]
fn java_lcg_next_int(state: &mut u64, bound: u32) -> u32 {
    debug_assert!(bound > 0);
    if bound.is_power_of_two() {
        return (((bound as u64).wrapping_mul(java_lcg_next(state, 31) as u64)) >> 31) as u32;
    }
    loop {
        let bits = java_lcg_next(state, 31);
        let val = bits % bound;
        if (bits as i32)
            .wrapping_sub(val as i32)
            .wrapping_add(bound as i32 - 1)
            >= 0
        {
            return val;
        }
    }
}

// ---------------------------------------------------------------------------
// Vanilla 1.8.9 EntityList mob IDs & object IDs
// ---------------------------------------------------------------------------

/// Vanilla 1.8.9 `EntityList` mob ID constants used for polymorphic `DataWatcher` decoding.
pub mod mob_id {
    pub const ARMOR_STAND: u8 = 30;
    pub const CREEPER: u8 = 50;
    pub const SKELETON: u8 = 51;
    pub const SPIDER: u8 = 52;
    pub const GIANT: u8 = 53;
    pub const ZOMBIE: u8 = 54;
    pub const SLIME: u8 = 55;
    pub const GHAST: u8 = 56;
    pub const PIG_ZOMBIE: u8 = 57;
    pub const ENDERMAN: u8 = 58;
    pub const CAVE_SPIDER: u8 = 59;
    pub const SILVERFISH: u8 = 60;
    pub const BLAZE: u8 = 61;
    pub const MAGMA_CUBE: u8 = 62;
    pub const ENDER_DRAGON: u8 = 63;
    pub const WITHER: u8 = 64;
    pub const BAT: u8 = 65;
    pub const WITCH: u8 = 66;
    pub const ENDERMITE: u8 = 67;
    pub const GUARDIAN: u8 = 68;
    pub const PIG: u8 = 90;
    pub const SHEEP: u8 = 91;
    pub const COW: u8 = 92;
    pub const CHICKEN: u8 = 93;
    pub const SQUID: u8 = 94;
    pub const WOLF: u8 = 95;
    pub const MOOSHROOM: u8 = 96;
    pub const SNOWMAN: u8 = 97;
    pub const OCELOT: u8 = 98;
    pub const IRON_GOLEM: u8 = 99;
    pub const HORSE: u8 = 100;
    pub const RABBIT: u8 = 101;
    pub const VILLAGER: u8 = 120;
}

/// Vanilla 1.8.9 `S0EPacketSpawnObject` type ID for `EntityBoat`.
pub const OBJECT_ID_BOAT: u8 = 1;
/// Vanilla 1.8.9 `S0EPacketSpawnObject` type ID for `EntityItem`.
pub const OBJECT_ID_ITEM: u8 = 2;
/// Vanilla 1.8.9 `S0EPacketSpawnObject` type ID for `EntityMinecart`.
pub const OBJECT_ID_MINECART: u8 = 10;
/// Vanilla 1.8.9 `S0EPacketSpawnObject` type ID for `EntityEnderCrystal`.
pub const OBJECT_ID_ENDER_CRYSTAL: u8 = 51;
/// Vanilla 1.8.9 `S0EPacketSpawnObject` type ID for `EntityArrow`.
pub const OBJECT_ID_ARROW: u8 = 60;
/// Vanilla 1.8.9 `S0EPacketSpawnObject` type ID for `EntityWitherSkull`.
pub const OBJECT_ID_WITHER_SKULL: u8 = 66;
/// Vanilla 1.8.9 `S0EPacketSpawnObject` type ID for `EntityItemFrame`.
pub const OBJECT_ID_ITEM_FRAME: u8 = 71;
/// Vanilla 1.8.9 `S0EPacketSpawnObject` type ID for `EntityFireworkRocket`.
pub const OBJECT_ID_FIREWORK_ROCKET: u8 = 76;
/// Vanilla 1.8.9 `S0EPacketSpawnObject` type ID for `EntityArmorStand`.
pub const OBJECT_ID_ARMOR_STAND: u8 = 78;

/// Vanilla 1.8.9 default EnderCrystal health (`EntityEnderCrystal` constructor: `this.health = 5`).
pub const DEFAULT_ENDER_CRYSTAL_HEALTH: i32 = 5;

/// Returns `true` if `kind` inherits from vanilla 1.8.9 `EntityLivingBase`
/// (which registers `DataWatcher` indices `6..=9` for health, potion color, ambient potion,
/// and stuck arrow count): `EntityPlayer`, living mobs, and `EntityArmorStand`.
#[inline]
pub const fn is_living_entity_kind(kind: &EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::Player { .. }
            | EntityKind::Mob(_)
            | EntityKind::Object(OBJECT_ID_ARMOR_STAND)
    )
}

/// Vanilla 1.8.9 default air supply ticks (`Entity.entityInit` index 1).
pub const DEFAULT_AIR_TICKS: i16 = 300;

/// Vanilla 1.8.9 default living entity health before explicit metadata arrives.
pub const DEFAULT_HEALTH: f32 = 20.0;

/// Vanilla 1.8.9 hurt flash duration in ticks (`EntityLivingBase.maxHurtTime`).
pub const HURT_FLASH_TICKS: u8 = 10;

/// Vanilla 1.8.9 death animation duration in ticks (`EntityLivingBase.deathTime`).
pub const DEATH_ANIM_TICKS: u8 = 20;

/// Returns `true` if `mob_type` inherits from vanilla 1.8.9 `EntityAgeable`
/// (where `DataWatcher` index `12 < 0` indicates a baby with scale `0.5`).
#[inline]
pub const fn is_ageable_mob(mob_type: u8) -> bool {
    matches!(
        mob_type,
        mob_id::PIG
            | mob_id::SHEEP
            | mob_id::COW
            | mob_id::CHICKEN
            | mob_id::WOLF
            | mob_id::MOOSHROOM
            | mob_id::OCELOT
            | mob_id::HORSE
            | mob_id::RABBIT
            | mob_id::VILLAGER
    )
}

// ---------------------------------------------------------------------------
// Protocol 47 DataWatcher entry types
// ---------------------------------------------------------------------------

/// Decoded value of a single Protocol 47 `DataWatcher` entry (`DataWatcher.readWatchedListFromPacketBuffer`).
#[derive(Debug, Clone, PartialEq)]
pub enum MetadataValue {
    /// Type 0: signed byte (`Byte`).
    Byte(i8),
    /// Type 1: signed 16-bit integer (`Short`).
    Short(i16),
    /// Type 2: signed 32-bit integer (`Integer`).
    Int(i32),
    /// Type 3: 32-bit IEEE 754 float (`Float`).
    Float(f32),
    /// Type 4: UTF-8 string (`String`).
    String(String),
    /// Type 5: optional `ItemStack` (`ItemStack`).
    ItemStack(Option<ItemStack>),
    /// Type 6: block coordinates (`3 * i32` -> `BlockPos`).
    BlockPos(BlockPos),
    /// Type 7: Euler angles in degrees (`3 * f32` -> `Rotations`).
    Rotations([f32; 3]),
}

impl MetadataValue {
    #[inline]
    pub fn as_byte(&self) -> Option<i8> {
        match *self {
            Self::Byte(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn as_short(&self) -> Option<i16> {
        match *self {
            Self::Short(v) => Some(v),
            Self::Byte(v) => Some(v as i16),
            _ => None,
        }
    }

    #[inline]
    pub fn as_int(&self) -> Option<i32> {
        match *self {
            Self::Int(v) => Some(v),
            Self::Short(v) => Some(v as i32),
            Self::Byte(v) => Some(v as i32),
            _ => None,
        }
    }

    #[inline]
    pub fn as_float(&self) -> Option<f32> {
        match *self {
            Self::Float(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    #[inline]
    pub fn as_rotations(&self) -> Option<[f32; 3]> {
        match *self {
            Self::Rotations(r) => Some(r),
            _ => None,
        }
    }
}

/// Single decoded `DataWatcher` entry (`index` in `0..=31`, plus typed `value`).
#[derive(Debug, Clone, PartialEq)]
pub struct MetadataEntry {
    pub index: u8,
    pub value: MetadataValue,
}

impl MetadataEntry {
    #[inline]
    pub const fn new(index: u8, value: MetadataValue) -> Self {
        Self { index, value }
    }
}

// ---------------------------------------------------------------------------
// Mob-specific & ArmorStand DataWatcher state structs
// ---------------------------------------------------------------------------

/// `EntitySheep` (`mob_id::SHEEP`, index `16`) metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SheepMetadata {
    /// Vanilla wool/dye color `0..=15` (`index 16 & 0x0F`, `0` = white).
    pub wool_color: u8,
    /// `true` if sheared (`(index 16 & 0x10) != 0`).
    pub sheared: bool,
}

impl SheepMetadata {
    /// Decode `EntitySheep` `DataWatcher` index `16` byte.
    #[inline]
    pub const fn from_byte(raw: i8) -> Self {
        let b = raw as u8;
        Self {
            wool_color: b & 0x0F,
            sheared: (b & 0x10) != 0,
        }
    }
}

/// `EntityCreeper` (`mob_id::CREEPER`, indices `16`, `17`, `18`) metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreeperMetadata {
    /// Fuse state (`index 16`: `-1` = idle, `1` = swelling).
    pub state: i8,
    /// Charged/powered lightning aura (`index 17 == 1`).
    pub powered: bool,
    /// Ignited via flint and steel (`index 18 != 0`).
    pub ignited: bool,
}

impl Default for CreeperMetadata {
    fn default() -> Self {
        Self {
            state: -1,
            powered: false,
            ignited: false,
        }
    }
}

impl CreeperMetadata {
    /// Returns `true` when the creeper fuse is actively swelling (`state > 0`).
    #[inline]
    pub const fn is_swelling(&self) -> bool {
        self.state > 0
    }
}

/// `EntitySlime` / `EntityMagmaCube` (`mob_id::SLIME` / `mob_id::MAGMA_CUBE`, index `16`) metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlimeMetadata {
    /// Vanilla slime size (`1` tiny, `2` small, `4` big).
    pub size: u8,
}

impl Default for SlimeMetadata {
    fn default() -> Self {
        Self { size: 1 }
    }
}

impl SlimeMetadata {
    /// Render scale multiplier matching `RenderSlime.preRenderCallback`.
    #[inline]
    pub fn scale(&self) -> f32 {
        self.size.max(1) as f32
    }

    /// Vanilla 1.8.9 hitbox width & height (`0.51000005F * size`).
    #[inline]
    pub fn hitbox_size(&self) -> f32 {
        0.51000005 * self.scale()
    }
}

/// Vanilla 1.8.9 `EntityVillager` profession (`DataWatcher` index `16`: `0..=4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum VillagerProfession {
    #[default]
    Farmer = 0,
    Librarian = 1,
    Priest = 2,
    Blacksmith = 3,
    Butcher = 4,
}

impl VillagerProfession {
    #[inline]
    pub const fn from_id(id: i32) -> Option<Self> {
        match id {
            0 => Some(Self::Farmer),
            1 => Some(Self::Librarian),
            2 => Some(Self::Priest),
            3 => Some(Self::Blacksmith),
            4 => Some(Self::Butcher),
            _ => None,
        }
    }
}

/// `EntityVillager` (`mob_id::VILLAGER`, index `16`) metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VillagerMetadata {
    /// Raw profession ID (`0..=4` in vanilla 1.8.9).
    pub profession: u8,
}

impl VillagerMetadata {
    #[inline]
    pub const fn profession_enum(&self) -> Option<VillagerProfession> {
        VillagerProfession::from_id(self.profession as i32)
    }
}

/// `EntityWolf` (`mob_id::WOLF`, indices `16..=20`) metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct WolfMetadata {
    /// Sitting flag (`index 16 & 0x01`).
    pub sitting: bool,
    /// Angry/hostile flag (`index 16 & 0x02`).
    pub angry: bool,
    /// Tamed flag (`index 16 & 0x04`).
    pub tamed: bool,
    /// Owner UUID string (`index 17`).
    pub owner: Option<String>,
    /// Synced wolf health (`index 18`, controls tail elevation in 1.8.9).
    pub wolf_health: f32,
    /// Begging/tilted head (`index 19 == 1`).
    pub begging: bool,
    /// Collar dye color (`index 20 & 0x0F`, default `14` = red).
    pub collar_color: u8,
}

impl Default for WolfMetadata {
    fn default() -> Self {
        Self {
            sitting: false,
            angry: false,
            tamed: false,
            owner: None,
            wolf_health: 8.0,
            begging: false,
            collar_color: 14,
        }
    }
}

/// Vanilla 1.8.9 `EntityHorse` subtype (`DataWatcher` index `19`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum HorseType {
    #[default]
    Horse = 0,
    Donkey = 1,
    Mule = 2,
    Zombie = 3,
    Skeleton = 4,
}

impl HorseType {
    #[inline]
    pub const fn from_id(id: u8) -> Self {
        match id {
            1 => Self::Donkey,
            2 => Self::Mule,
            3 => Self::Zombie,
            4 => Self::Skeleton,
            _ => Self::Horse,
        }
    }
}

/// Vanilla 1.8.9 `EntityHorse` armor tier (`DataWatcher` index `22`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum HorseArmor {
    #[default]
    None = 0,
    Iron = 1,
    Gold = 2,
    Diamond = 3,
}

impl HorseArmor {
    #[inline]
    pub const fn from_id(id: i32) -> Self {
        match id {
            1 => Self::Iron,
            2 => Self::Gold,
            3 => Self::Diamond,
            _ => Self::None,
        }
    }
}

/// `EntityHorse` (`mob_id::HORSE`, indices `16`, `19`, `20`, `21`, `22`) metadata.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HorseMetadata {
    /// Bitmask from index `16` (`0x02` tamed, `0x04` saddled, `0x08` chest, `0x10` bred,
    /// `0x20` eating, `0x40` rearing, `0x80` mouth open).
    pub flags: u32,
    /// Horse type from index `19` (`0..=4`).
    pub horse_type: HorseType,
    /// Packed variant/color integer from index `20` (`color = variant & 0xFF`, `markings = (variant >> 8) & 0xFF`).
    pub variant: i32,
    /// Owner UUID string from index `21`.
    pub owner: Option<String>,
    /// Equipped horse armor tier from index `22` (`0..=3`).
    pub armor: HorseArmor,
}

impl HorseMetadata {
    #[inline]
    pub const fn is_tamed(&self) -> bool {
        (self.flags & 0x02) != 0
    }

    #[inline]
    pub const fn is_saddled(&self) -> bool {
        (self.flags & 0x04) != 0
    }

    #[inline]
    pub const fn has_chest(&self) -> bool {
        (self.flags & 0x08) != 0
    }

    #[inline]
    pub const fn is_bred(&self) -> bool {
        (self.flags & 0x10) != 0
    }

    #[inline]
    pub const fn is_eating(&self) -> bool {
        (self.flags & 0x20) != 0
    }

    #[inline]
    pub const fn is_rearing(&self) -> bool {
        (self.flags & 0x40) != 0
    }

    /// Mouth-open flag (`DW 16 & 0x80`, `EntityHorse.getHorseWatchableBoolean(128)`).
    #[inline]
    pub const fn is_mouth_open(&self) -> bool {
        (self.flags & 0x80) != 0
    }

    /// Returns `true` for Donkey (`1`) or Mule (`2`).
    #[inline]
    pub const fn is_donkey_or_mule(&self) -> bool {
        matches!(self.horse_type, HorseType::Donkey | HorseType::Mule)
    }

    /// Returns `true` for Zombie (`3`) or Skeleton (`4`) horses.
    #[inline]
    pub const fn is_undead(&self) -> bool {
        matches!(self.horse_type, HorseType::Zombie | HorseType::Skeleton)
    }

    /// Numeric `EntityHorse` subtype ID (`0=Horse, 1=Donkey, 2=Mule, 3=Zombie, 4=Skeleton`).
    #[inline]
    pub const fn horse_type_id(&self) -> u8 {
        self.horse_type as u8
    }

    /// Numeric `EntityHorse` armor tier ID (`0=None, 1=Iron, 2=Gold, 3=Diamond`).
    #[inline]
    pub const fn armor_id(&self) -> u8 {
        self.armor as u8
    }

    /// Base horse coat color (`0..=6`: white, creamy, chestnut, brown, black, gray, dark_brown).
    #[inline]
    pub const fn coat_color(&self) -> u8 {
        (self.variant & 0xFF) as u8
    }

    /// Horse markings pattern (`0..=4`: none, white, white_field, white_dots, black_dots).
    #[inline]
    pub const fn markings(&self) -> u8 {
        ((self.variant >> 8) & 0xFF) as u8
    }
}

/// `EntityEnderman` (`mob_id::ENDERMAN`, indices `16`, `17`, `18`) metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EndermanMetadata {
    /// Carried block state/ID (`index 16`, `i16`).
    ///
    /// In vanilla 1.8.9 this stores `Block.getStateId(state) & 0xFFFF` (block ID in bits `0..12`,
    /// block metadata in bits `12..16`), while legacy/plugin servers may put plain block ID here
    /// and metadata in `carried_block_data` (`index 17`).
    pub carried_block_id: i16,
    /// Carried block metadata byte (`index 17`).
    pub carried_block_data: u8,
    /// Screaming/aggro state (`index 18 != 0`).
    pub screaming: bool,
}

impl EndermanMetadata {
    /// Returns `true` if the Enderman is carrying a non-air block.
    ///
    /// Uses unsigned 12-bit mask `((carried_block_id as u16) & 0x0FFF) != 0` because vanilla 1.8.9
    /// packs 4-bit block metadata into bits `12..16` (`Block.getStateId(state) & 0xFFFF`), making
    /// `carried_block_id` negative as a signed `i16` whenever block metadata is `8..=15`.
    #[inline]
    pub const fn is_carrying_block(&self) -> bool {
        ((self.carried_block_id as u16) & 0x0FFF) != 0
    }

    /// Extract the 12-bit numeric block ID from `carried_block_id`.
    #[inline]
    pub const fn block_id(&self) -> u16 {
        (self.carried_block_id as u16) & 0x0FFF
    }

    /// Extract the 4-bit block metadata (preferring the packed upper nibble of `index 16` when
    /// non-zero, falling back to `carried_block_data` from `index 17`).
    #[inline]
    pub const fn block_meta(&self) -> u8 {
        let packed = ((self.carried_block_id as u16) >> 12) & 0x0F;
        if packed != 0 {
            packed as u8
        } else {
            self.carried_block_data & 0x0F
        }
    }

    /// Unpack vanilla 1.8.9 `DataWatcher` index `16` (`Block.getStateId(state) & 0xFFFF`) into
    /// `(block_id, meta)`, returning `None` when carrying air (`id == 0`).
    #[inline]
    pub const fn carried_block_id_and_meta(&self) -> Option<(u16, u8)> {
        let raw = self.carried_block_id as u16;
        let id = raw & 0x0FFF;
        if id == 0 {
            None
        } else {
            let meta = ((raw >> 12) & 0x0F) as u8;
            Some((id, meta))
        }
    }
}

/// `EntityArmorStand` (`OBJECT_ID_ARMOR_STAND = 78`, indices `10..=16`) metadata.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArmorStandMetadata {
    /// Small armor stand (`index 10 & 0x01`, scale `0.5`).
    pub is_small: bool,
    /// No gravity (`index 10 & 0x02`).
    pub no_gravity: bool,
    /// Show arms (`index 10 & 0x04`).
    pub has_arms: bool,
    /// Hide stone baseplate (`index 10 & 0x08`).
    pub no_baseplate: bool,
    /// Marker armor stand (`index 10 & 0x10`, zero-size hitbox).
    pub is_marker: bool,
    /// Head Euler rotation in degrees (`index 11`).
    pub head_rotation: [f32; 3],
    /// Body Euler rotation in degrees (`index 12`).
    pub body_rotation: [f32; 3],
    /// Left arm Euler rotation in degrees (`index 13`).
    pub left_arm_rotation: [f32; 3],
    /// Right arm Euler rotation in degrees (`index 14`).
    pub right_arm_rotation: [f32; 3],
    /// Left leg Euler rotation in degrees (`index 15`).
    pub left_leg_rotation: [f32; 3],
    /// Right leg Euler rotation in degrees (`index 16`).
    pub right_leg_rotation: [f32; 3],
}

impl Default for ArmorStandMetadata {
    /// Exact vanilla 1.8.9 `EntityArmorStand` default pose rotations.
    fn default() -> Self {
        Self {
            is_small: false,
            no_gravity: false,
            has_arms: false,
            no_baseplate: false,
            is_marker: false,
            head_rotation: [0.0, 0.0, 0.0],
            body_rotation: [0.0, 0.0, 0.0],
            left_arm_rotation: [-10.0, 0.0, -10.0],
            right_arm_rotation: [-15.0, 0.0, 10.0],
            left_leg_rotation: [-1.0, 0.0, -1.0],
            right_leg_rotation: [1.0, 0.0, 1.0],
        }
    }
}

impl ArmorStandMetadata {
    /// Apply `EntityArmorStand` flags byte (`index 10`).
    #[inline]
    pub fn apply_flags(&mut self, raw: i8) {
        let b = raw as u8;
        self.is_small = (b & 0x01) != 0;
        self.no_gravity = (b & 0x02) != 0;
        self.has_arms = (b & 0x04) != 0;
        self.no_baseplate = (b & 0x08) != 0;
        self.is_marker = (b & 0x10) != 0;
    }
}

/// `EntityZombie` / `EntityPigZombie` (`mob_id::ZOMBIE` / `mob_id::PIG_ZOMBIE`, indices `13`, `14`) metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ZombieMetadata {
    /// Zombie villager flag (`index 13 == 1`).
    pub is_villager: bool,
    /// Currently being cured with golden apple (`index 14 == 1`).
    pub is_converting: bool,
}

/// `EntitySkeleton` (`mob_id::SKELETON`, index `13`) metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SkeletonMetadata {
    /// Skeleton variant (`index 13`: `0` = normal skeleton, `1` = Wither Skeleton).
    pub skeleton_type: u8,
}

impl SkeletonMetadata {
    /// Returns `true` for a Wither Skeleton (`index 13 == 1`, hitbox `0.72 x 2.535`).
    #[inline]
    pub const fn is_wither(&self) -> bool {
        self.skeleton_type == 1
    }
}

/// `EntityGuardian` (`mob_id::GUARDIAN`, indices `16`, `17`) metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuardianMetadata {
    /// Synced flag bitmask (`index 16`: `0x02` retracting spikes, `0x04` elder guardian).
    pub flags: i32,
    /// Targeted entity ID (`index 17`, `0` = none).
    pub targeted_entity_id: i32,
}

impl GuardianMetadata {
    /// Returns `true` if spikes are retracting / swimming (`index 16 & 0x02 != 0`).
    #[inline]
    pub const fn is_retracting_spikes(&self) -> bool {
        (self.flags & 0x02) != 0
    }

    /// Returns `true` for an Elder Guardian (`index 16 & 0x04 != 0`, hitbox `1.9975 x 1.9975`).
    #[inline]
    pub const fn is_elder(&self) -> bool {
        (self.flags & 0x04) != 0
    }
}

/// `EntityPlayer` (`EntityKind::Player`, indices `10`, `17`, `18`) metadata.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerMetadata {
    /// Skin layer visibility bitmask (`index 10`: cape, jacket, sleeves, pants, hat).
    pub skin_parts: u8,
    /// Golden absorption hearts (`index 17`).
    pub absorption_hearts: f32,
    /// Score value (`index 18`).
    pub score: i32,
}

impl Default for PlayerMetadata {
    fn default() -> Self {
        Self {
            // EntityPlayer.java:142: dataWatcher.addObject(10, Byte.valueOf((byte)0))
            skin_parts: 0,
            absorption_hearts: 0.0,
            score: 0,
        }
    }
}

/// `EntityPig` (`mob_id::PIG`, index `16`) metadata (`EntityPig.java:62`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PigMetadata {
    /// Saddled flag (`index 16 != 0`).
    pub saddled: bool,
}

/// `EntityOcelot` (`mob_id::OCELOT`, indices `16`, `17`, `18`) metadata (`EntityTameable` + `EntityOcelot.java:57`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OcelotMetadata {
    /// Sitting flag (`index 16 & 0x01`).
    pub sitting: bool,
    /// Tamed flag (`index 16 & 0x04`).
    pub tamed: bool,
    /// Owner UUID string (`index 17`).
    pub owner: Option<String>,
    /// Cat skin variant (`index 18`: `0` = ocelot, `1` = black/tuxedo, `2` = red/tabby, `3` = siamese).
    pub cat_type: u8,
}

/// `EntityRabbit` (`mob_id::RABBIT`, index `18`) metadata (`EntityRabbit.java:118`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RabbitMetadata {
    /// Rabbit skin type (`index 18`: `0..=5`, `99` = Killer Bunny).
    pub rabbit_type: u8,
}

/// `EntityBat` (`mob_id::BAT`, index `16`) metadata (`EntityBat.java:25`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BatMetadata {
    /// Upside-down hanging flag (`index 16 & 0x01 != 0`).
    pub hanging: bool,
}

/// `EntityBlaze` (`mob_id::BLAZE`, index `16`) metadata (`EntityBlaze.java:50`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BlazeMetadata {
    /// On-fire / charging fireball flag (`index 16 & 0x01 != 0`).
    pub on_fire_attack: bool,
}

/// `EntityGhast` (`mob_id::GHAST`, index `16`) metadata (`EntityGhast.java:75`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GhastMetadata {
    /// Mouth-open shooting fireball state (`index 16 != 0`).
    pub attacking: bool,
}

/// `EntitySpider` / `EntityCaveSpider` (`mob_id::SPIDER` / `mob_id::CAVE_SPIDER`, index `16`) metadata (`EntitySpider.java:59`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpiderMetadata {
    /// Climbing wall flag (`index 16 & 0x01 != 0`).
    pub climbing: bool,
}

/// `EntityWitch` (`mob_id::WITCH`, index `21`) metadata (`EntityWitch.java:53`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WitchMetadata {
    /// Aggressive / drinking potion state (`index 21 == 1`).
    pub aggressive: bool,
}

/// `EntityIronGolem` (`mob_id::IRON_GOLEM`, index `16`) metadata (`EntityIronGolem.java:64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IronGolemMetadata {
    /// Player-created flag (`index 16 & 0x01 != 0`).
    pub player_created: bool,
}

/// `EntityWither` (`mob_id::WITHER`, indices `17..=20`) metadata (`EntityWither.java:73-76`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WitherMetadata {
    /// Watched target entity IDs for `[center, left, right]` heads (`indices 17, 18, 19`).
    pub watched_targets: [i32; 3],
    /// Spawn invulnerability timer (`index 20`).
    pub invul_time: i32,
}

/// `EntityArrow` (`OBJECT_ID_ARROW = 60`, index `16`) metadata (`EntityArrow.java:102`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArrowMetadata {
    /// Critical particle trail flag (`index 16 & 0x01 != 0`).
    pub critical: bool,
}

/// `EntityWitherSkull` (`OBJECT_ID_WITHER_SKULL = 66`, index `10`) metadata (`EntityWitherSkull.java:100`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WitherSkullMetadata {
    /// Blue/charged invulnerable skull (`index 10 == 1`, motion factor `0.73F`).
    pub invulnerable: bool,
}

/// `EntityBoat` (`OBJECT_ID_BOAT = 1`, indices `17..=19`) metadata (`EntityBoat.java:47-49`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoatMetadata {
    /// Ticks since last hit (`index 17`).
    pub time_since_hit: i32,
    /// Rocking forward direction (`index 18`, default `1`).
    pub forward_direction: i32,
    /// Accumulated damage taken (`index 19`).
    pub damage_taken: f32,
}

impl Default for BoatMetadata {
    fn default() -> Self {
        Self {
            time_since_hit: 0,
            forward_direction: 1,
            damage_taken: 0.0,
        }
    }
}

/// `EntityMinecart` (`OBJECT_ID_MINECART = 10`, indices `16..=22`) metadata (`EntityMinecart.java:90-95` + `EntityMinecartFurnace.java:38`).
#[derive(Debug, Clone, PartialEq)]
pub struct MinecartMetadata {
    /// Furnace minecart powered flag (`index 16 != 0`).
    pub furnace_powered: bool,
    /// Shaking power / time since hit (`index 17`).
    pub shaking_power: i32,
    /// Shaking direction (`index 18`, default `1`).
    pub shaking_direction: i32,
    /// Accumulated damage taken (`index 19`).
    pub damage_taken: f32,
    /// Custom display block packed state `id | (meta << 12)` (`index 20`).
    pub display_block_state: i32,
    /// Custom display block Y offset in 1/16 blocks (`index 21`, default `6`).
    pub display_block_offset: i32,
    /// Whether custom display block is rendered (`index 22 != 0`).
    pub show_display_block: bool,
    /// `EntityMinecartCommandBlock` command string (`index 23`).
    pub command: String,
    /// `EntityMinecartCommandBlock` last output JSON (`index 24`).
    pub last_output: String,
}

impl Default for MinecartMetadata {
    fn default() -> Self {
        Self {
            furnace_powered: false,
            shaking_power: 0,
            shaking_direction: 1,
            damage_taken: 0.0,
            display_block_state: 0,
            display_block_offset: 6,
            show_display_block: false,
            command: String::new(),
            last_output: String::new(),
        }
    }
}

/// Entity-class-specific `DataWatcher` payload stored inside [`EntityExtendedState`].
#[derive(Debug, Clone, PartialEq, Default)]
pub enum MobMetadata {
    #[default]
    None,
    Sheep(SheepMetadata),
    Creeper(CreeperMetadata),
    Slime(SlimeMetadata),
    Villager(VillagerMetadata),
    Wolf(WolfMetadata),
    Horse(HorseMetadata),
    Enderman(EndermanMetadata),
    ArmorStand(ArmorStandMetadata),
    Zombie(ZombieMetadata),
    Skeleton(SkeletonMetadata),
    Guardian(GuardianMetadata),
    Player(PlayerMetadata),
    Pig(PigMetadata),
    Ocelot(OcelotMetadata),
    Rabbit(RabbitMetadata),
    Bat(BatMetadata),
    Blaze(BlazeMetadata),
    Ghast(GhastMetadata),
    Spider(SpiderMetadata),
    Witch(WitchMetadata),
    IronGolem(IronGolemMetadata),
    Wither(WitherMetadata),
    Arrow(ArrowMetadata),
    WitherSkull(WitherSkullMetadata),
    Boat(BoatMetadata),
    Minecart(MinecartMetadata),
}

impl MobMetadata {
    /// Construct the vanilla default `MobMetadata` variant for an [`EntityKind`].
    pub fn for_kind(kind: &EntityKind) -> Self {
        match kind {
            EntityKind::Player { .. } => Self::Player(PlayerMetadata::default()),
            EntityKind::Mob(mob_id::SHEEP) => Self::Sheep(SheepMetadata::default()),
            EntityKind::Mob(mob_id::CREEPER) => Self::Creeper(CreeperMetadata::default()),
            EntityKind::Mob(mob_id::SLIME | mob_id::MAGMA_CUBE) => {
                Self::Slime(SlimeMetadata::default())
            }
            EntityKind::Mob(mob_id::VILLAGER) => Self::Villager(VillagerMetadata::default()),
            EntityKind::Mob(mob_id::WOLF) => Self::Wolf(WolfMetadata::default()),
            EntityKind::Mob(mob_id::HORSE) => Self::Horse(HorseMetadata::default()),
            EntityKind::Mob(mob_id::ENDERMAN) => Self::Enderman(EndermanMetadata::default()),
            EntityKind::Mob(mob_id::ZOMBIE | mob_id::PIG_ZOMBIE) => {
                Self::Zombie(ZombieMetadata::default())
            }
            EntityKind::Mob(mob_id::SKELETON) => Self::Skeleton(SkeletonMetadata::default()),
            EntityKind::Mob(mob_id::GUARDIAN) => Self::Guardian(GuardianMetadata::default()),
            EntityKind::Mob(mob_id::PIG) => Self::Pig(PigMetadata::default()),
            EntityKind::Mob(mob_id::OCELOT) => Self::Ocelot(OcelotMetadata::default()),
            EntityKind::Mob(mob_id::RABBIT) => Self::Rabbit(RabbitMetadata::default()),
            EntityKind::Mob(mob_id::BAT) => Self::Bat(BatMetadata::default()),
            EntityKind::Mob(mob_id::BLAZE) => Self::Blaze(BlazeMetadata::default()),
            EntityKind::Mob(mob_id::GHAST) => Self::Ghast(GhastMetadata::default()),
            EntityKind::Mob(mob_id::SPIDER | mob_id::CAVE_SPIDER) => {
                Self::Spider(SpiderMetadata::default())
            }
            EntityKind::Mob(mob_id::WITCH) => Self::Witch(WitchMetadata::default()),
            EntityKind::Mob(mob_id::IRON_GOLEM) => Self::IronGolem(IronGolemMetadata::default()),
            EntityKind::Mob(mob_id::WITHER) => Self::Wither(WitherMetadata::default()),
            EntityKind::Object(OBJECT_ID_ARMOR_STAND) | EntityKind::Mob(mob_id::ARMOR_STAND) => {
                Self::ArmorStand(ArmorStandMetadata::default())
            }
            EntityKind::Object(OBJECT_ID_ARROW) => Self::Arrow(ArrowMetadata::default()),
            EntityKind::Object(OBJECT_ID_WITHER_SKULL) => {
                Self::WitherSkull(WitherSkullMetadata::default())
            }
            EntityKind::Object(OBJECT_ID_BOAT) => Self::Boat(BoatMetadata::default()),
            EntityKind::Object(OBJECT_ID_MINECART) => Self::Minecart(MinecartMetadata::default()),
            _ => Self::None,
        }
    }
}

// ---------------------------------------------------------------------------
// 1. Per-Entity Extended State (`EntityExtendedState`)
// ---------------------------------------------------------------------------

/// Inline per-entity revision stamp ignored by structural `PartialEq` so cache invalidation
/// stays strictly per-entity without altering value-equality semantics in tests.
#[derive(Debug, Clone, Copy, Default)]
#[repr(transparent)]
pub(crate) struct EntityRev(pub(crate) u32);

impl PartialEq for EntityRev {
    #[inline]
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for EntityRev {}

/// Complete client-side Minecraft 1.8.9 `DataWatcher` & living status state for one entity.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityExtendedState {
    /// Entity kind used to disambiguate polymorphic `DataWatcher` indices `10..=22`.
    pub kind: Option<EntityKind>,
    pub(crate) rev: EntityRev,

    // --- Base Entity flags (DataWatcher index 0) ---
    /// Bit `0x01`: entity is burning / on fire.
    pub on_fire: bool,
    /// Bit `0x02`: entity is sneaking / crouched.
    pub sneaking: bool,
    /// Bit `0x08`: entity is sprinting.
    pub sprinting: bool,
    /// Bit `0x10`: entity is eating, drinking, drawing a bow, or blocking with a sword.
    pub using_item: bool,
    /// Bit `0x20`: entity is invisible.
    pub invisible: bool,

    // --- Base Entity properties (indices 1..=4) ---
    /// Remaining air supply ticks (`index 1`, default `300`).
    pub air_ticks: i16,
    /// Custom display name tag (`index 2`; `None` when empty).
    pub custom_name: Option<String>,
    /// Whether the custom name tag always renders (`index 3 != 0`).
    pub always_show_name_tag: bool,
    /// Whether entity sounds are muted (`index 4 != 0`).
    pub silent: bool,

    // --- EntityLivingBase properties (indices 6..=9) ---
    /// Current health (`index 6`, `Float`).
    pub health: f32,
    /// Whether an explicit health value (`index 6`) has been received from the server.
    pub health_received: bool,
    /// Active potion swirl particle RGB color (`index 7`, `0x00RRGGBB`; `0` = none).
    pub potion_effect_color: u32,
    /// Whether active potion particles are ambient/translucent (`index 8 != 0`, e.g. beacon).
    pub ambient_potion: bool,
    /// Number of arrows visibly stuck in the entity model (`index 9`).
    pub stuck_arrow_count: u8,
    /// `EntityLiving` AI disabled flag (`index 15 != 0`, `EntityLiving.java:123`).
    pub no_ai: bool,

    // --- Ageable / baby flag (index 12) ---
    /// Raw byte from `DataWatcher` index `12` (`< 0` for `EntityAgeable` babies, `1` for baby zombies).
    pub age_raw: i8,
    /// `true` if this entity is a baby (effective render scale `0.5`).
    pub is_baby: bool,

    // --- Dropped Item (`EntityItem`, index 10) ---
    /// Item stack carried by a dropped item entity (`EntityKind::Item`, index `10`).
    pub dropped_item: Option<ItemStack>,
    /// Pre-decoded enchantment glint flag for `dropped_item` (zero NBT lookup on 1,750+ item loops!).
    pub dropped_item_glint: bool,

    // --- Non-living object DataWatcher fields using indices 8..=9 ---
    /// Displayed item stack inside an `EntityItemFrame` (`Object(71)`, index `8`, Type 5).
    pub item_frame_item: Option<ItemStack>,
    /// Pre-decoded enchantment glint flag for `item_frame_item`.
    pub item_frame_glint: bool,
    /// Item rotation step `0..=7` inside an `EntityItemFrame` (`Object(71)`, index `9`, Type 0).
    pub item_frame_rotation: u8,
    /// Health integer of an `EntityEnderCrystal` (`Object(51)`, index `8`, Type 2, default `5`).
    pub ender_crystal_health: i32,
    /// Firework rocket `ItemStack` payload (`EntityFireworkRocket`, `Object(76)`, index `8`, Type 5).
    pub firework_item: Option<ItemStack>,

    // --- Mob / ArmorStand / Player specific DataWatcher fields ---
    pub mob_data: MobMetadata,

    // --- Status / animation timers driven by S19PacketEntityStatus ---
    /// Most recent `S19PacketEntityStatus` event received for this entity.
    pub last_status: Option<EntityStatusEvent>,
    /// Remaining ticks of red hurt flash (`10 -> 0`).
    pub hurt_ticks: u8,
    /// `true` once `EntityStatusEvent::Death` (`3`) has been received.
    pub dead: bool,
    /// Death animation tick counter (`0 -> 20`).
    pub death_ticks: u8,

    // --- Smooth client-side EntityHorse animation timers (EntityHorse.java:898-938) ---
    /// Current grass-eating head lean (`0.0..=1.0`, `EntityHorse.headLean`).
    pub horse_head_lean: f32,
    /// Previous-tick grass-eating head lean (`EntityHorse.prevHeadLean`).
    pub horse_prev_head_lean: f32,
    /// Current rearing amount (`0.0..=1.0`, `EntityHorse.rearingAmount`).
    pub horse_rearing_amount: f32,
    /// Previous-tick rearing amount (`EntityHorse.prevRearingAmount`).
    pub horse_prev_rearing_amount: f32,
    /// Current mouth openness (`0.0..=1.0`, `EntityHorse.mouthOpenness`).
    pub horse_mouth_openness: f32,
    /// Previous-tick mouth openness (`EntityHorse.prevMouthOpenness`).
    pub horse_prev_mouth_openness: f32,
    /// Horse tail swish countdown (`0..=8`, `EntityHorse.field_110278_bp`).
    pub horse_tail_counter: u8,
    /// Deterministic per-entity Java LCG state for `EntityHorse` `1/200` tail swish triggers.
    horse_rng: u64,

    // --- Smooth client-side EntityWolf animation timers (EntityWolf.java:182-243) ---
    pub wolf_head_rotation_course: f32,
    pub wolf_prev_head_rotation_course: f32,
    pub wolf_is_wet: bool,
    pub wolf_is_shaking: bool,
    pub wolf_time_shaking: f32,
    pub wolf_prev_time_shaking: f32,
    wolf_wet_managed: bool,

    // --- Client-side Slime / MagmaCube squishFactor (EntitySlime.java:98-131) ---
    pub slime_squish_amount: f32,
    pub slime_squish_factor: f32,
    pub slime_prev_squish_factor: f32,
    pub slime_was_on_ground: bool,

    // --- Client-side S19 EntityStatus animation timers (1.8.9) ---
    /// `EntityRabbit.field_175540_bm` (`0..=10`) & `field_175535_bn` (`10`) on S19 opcode `1`.
    pub rabbit_jump_ticks: u8,
    pub rabbit_jump_duration: u8,
    /// `EntitySheep.sheepTimer` (`40 -> 0`) on S19 opcode `10` (grass-eating head dip).
    pub sheep_eat_timer: u8,
    /// `EntityMinecartTNT.minecartTNTFuse` (`-1` idle, `80 -> 0` ignited) on S19 opcode `10`.
    pub minecart_tnt_fuse: i16,
    /// `EntitySquid.squidRotation` / `prevSquidRotation` reset to `0.0` on S19 opcode `19`.
    pub squid_rotation: f32,
    pub prev_squid_rotation: f32,
    /// `EntitySquid` full client-side orientation & tentacle timers (`EntitySquid.java:14-35, 93-171`).
    pub squid_pitch: f32,
    pub prev_squid_pitch: f32,
    pub squid_yaw: f32,
    pub prev_squid_yaw: f32,
    pub squid_tentacle_angle: f32,
    pub prev_squid_tentacle_angle: f32,
    pub squid_rotation_velocity: f32,
    pub squid_field_70871_bb: f32,
    pub squid_initialized: bool,
    /// `EntityChicken` airborne wing-flap timers (`EntityChicken.java:25-29, 60-75`).
    pub chicken_wing_rotation: f32,
    pub chicken_prev_wing_rotation: f32,
    pub chicken_dest_pos: f32,
    pub chicken_prev_dest_pos: f32,
    pub chicken_wing_rot_delta: f32,
    /// `EntityGuardian` tail, spikes, and laser charge timers (`EntityGuardian.java:40-47, 177-187, 239-335`).
    pub guardian_tail_anim: f32,
    pub guardian_prev_tail_anim: f32,
    pub guardian_tail_speed: f32,
    pub guardian_spikes_anim: f32,
    pub guardian_prev_spikes_anim: f32,
    pub guardian_attack_time: i32,
    pub guardian_last_target_id: i32,
    pub guardian_initialized: bool,
    guardian_rng: u64,
    /// `EntityIronGolem.attackTimer` (`10 -> 0`) on S19 opcode `4`.
    pub iron_golem_attack_timer: u8,
    /// `EntityIronGolem.holdRoseTick` (`400 -> 0`) on S19 opcode `11`.
    pub iron_golem_rose_timer: u16,
}

impl Default for EntityExtendedState {
    fn default() -> Self {
        Self {
            kind: None,
            rev: EntityRev(0),
            on_fire: false,
            sneaking: false,
            sprinting: false,
            using_item: false,
            invisible: false,
            air_ticks: DEFAULT_AIR_TICKS,
            custom_name: None,
            always_show_name_tag: false,
            silent: false,
            health: DEFAULT_HEALTH,
            health_received: false,
            potion_effect_color: 0,
            ambient_potion: false,
            stuck_arrow_count: 0,
            no_ai: false,
            age_raw: 0,
            is_baby: false,
            dropped_item: None,
            dropped_item_glint: false,
            item_frame_item: None,
            item_frame_glint: false,
            item_frame_rotation: 0,
            ender_crystal_health: DEFAULT_ENDER_CRYSTAL_HEALTH,
            firework_item: None,
            mob_data: MobMetadata::None,
            last_status: None,
            hurt_ticks: 0,
            dead: false,
            death_ticks: 0,
            horse_head_lean: 0.0,
            horse_prev_head_lean: 0.0,
            horse_rearing_amount: 0.0,
            horse_prev_rearing_amount: 0.0,
            horse_mouth_openness: 0.0,
            horse_prev_mouth_openness: 0.0,
            horse_tail_counter: 0,
            horse_rng: java_lcg_seed(1),
            wolf_head_rotation_course: 0.0,
            wolf_prev_head_rotation_course: 0.0,
            wolf_is_wet: false,
            wolf_is_shaking: false,
            wolf_time_shaking: 0.0,
            wolf_prev_time_shaking: 0.0,
            wolf_wet_managed: false,
            slime_squish_amount: 0.0,
            slime_squish_factor: 0.0,
            slime_prev_squish_factor: 0.0,
            slime_was_on_ground: false,
            rabbit_jump_ticks: 0,
            rabbit_jump_duration: 0,
            sheep_eat_timer: 0,
            minecart_tnt_fuse: -1,
            squid_rotation: 0.0,
            prev_squid_rotation: 0.0,
            squid_pitch: 0.0,
            prev_squid_pitch: 0.0,
            squid_yaw: 0.0,
            prev_squid_yaw: 0.0,
            squid_tentacle_angle: 0.0,
            prev_squid_tentacle_angle: 0.0,
            squid_rotation_velocity: 0.0,
            squid_field_70871_bb: 0.0,
            squid_initialized: false,
            chicken_wing_rotation: 0.0,
            chicken_prev_wing_rotation: 0.0,
            chicken_dest_pos: 0.0,
            chicken_prev_dest_pos: 0.0,
            chicken_wing_rot_delta: 1.0,
            guardian_tail_anim: 0.0,
            guardian_prev_tail_anim: 0.0,
            guardian_tail_speed: 0.0,
            guardian_spikes_anim: 0.0,
            guardian_prev_spikes_anim: 0.0,
            guardian_attack_time: 0,
            guardian_last_target_id: 0,
            guardian_initialized: false,
            guardian_rng: java_lcg_seed(1),
            iron_golem_attack_timer: 0,
            iron_golem_rose_timer: 0,
        }
    }
}

impl EntityExtendedState {
    /// Per-entity monotonic metadata revision stamped by [`ExtendedEntityMap`] on every
    /// spawn, `S1C` metadata update, status update, or mutable borrow (`0` when unset).
    #[inline]
    pub fn rev(&self) -> u32 {
        self.rev.0
    }

    /// Create a new extended state initialized with vanilla defaults for `kind`.
    pub fn for_kind(kind: EntityKind) -> Self {
        let mob_data = MobMetadata::for_kind(&kind);
        Self {
            kind: Some(kind),
            mob_data,
            ..Self::default()
        }
    }

    /// Set or update the entity's [`EntityKind`], initializing its default [`MobMetadata`] variant
    /// if the kind changed.
    pub fn set_kind(&mut self, kind: EntityKind) {
        if self.kind.as_ref() != Some(&kind) {
            self.mob_data = MobMetadata::for_kind(&kind);
            self.kind = Some(kind);
        }
    }

    /// Decode and apply `DataWatcher` index `0` flags byte.
    #[inline]
    pub fn apply_flags(&mut self, raw: i8) {
        let b = raw as u8;
        self.on_fire = (b & 0x01) != 0;
        self.sneaking = (b & 0x02) != 0;
        self.sprinting = (b & 0x08) != 0;
        self.using_item = (b & 0x10) != 0;
        self.invisible = (b & 0x20) != 0;
    }

    /// Apply a slice of `DataWatcher` entries using the state's currently known [`EntityKind`].
    pub fn apply_metadata(&mut self, entries: &[MetadataEntry]) {
        for entry in entries {
            self.apply_entry(entry);
        }
    }

    /// Apply a slice of `DataWatcher` entries with an explicit [`EntityKind`].
    pub fn apply_metadata_for_kind(&mut self, kind: &EntityKind, entries: &[MetadataEntry]) {
        self.set_kind(kind.clone());
        self.apply_metadata(entries);
    }

    /// Apply a single `DataWatcher` entry according to vanilla 1.8.9 index semantics.
    pub fn apply_entry(&mut self, entry: &MetadataEntry) {
        // Universal base `Entity` indices (`0..=4`) shared by every entity class.
        match entry.index {
            0 => {
                if let Some(flags) = entry.value.as_byte() {
                    self.apply_flags(flags);
                }
                return;
            }
            1 => {
                if let Some(air) = entry.value.as_short() {
                    self.air_ticks = air;
                }
                return;
            }
            2 => {
                if let Some(name) = entry.value.as_str() {
                    self.custom_name = if name.is_empty() {
                        None
                    } else {
                        Some(name.to_owned())
                    };
                }
                return;
            }
            3 => {
                if let Some(v) = entry.value.as_byte() {
                    self.always_show_name_tag = v != 0;
                }
                return;
            }
            4 => {
                if let Some(v) = entry.value.as_byte() {
                    self.silent = v != 0;
                }
                return;
            }
            _ => {}
        }

        // `EntityLivingBase` indices (`6..=9`): ONLY apply to living entities
        // (`EntityPlayer`, `EntityLiving` mobs, and `EntityArmorStand`).
        // Non-living objects reuse indices `8` and `9` for different types/meanings
        // (ItemFrame item/rotation, EnderCrystal health, FireworkRocket item).
        if (6..=9).contains(&entry.index) && self.kind.as_ref().is_some_and(is_living_entity_kind) {
            match entry.index {
                6 => {
                    if let Some(hp) = entry.value.as_float() {
                        self.health = hp;
                        self.health_received = true;
                    }
                }
                7 => {
                    if let Some(color) = entry.value.as_int() {
                        self.potion_effect_color = (color as u32) & 0x00FF_FFFF;
                    }
                }
                8 => {
                    if let Some(ambient) = entry.value.as_byte() {
                        self.ambient_potion = ambient != 0;
                    }
                }
                9 => {
                    if let Some(arrows) = entry.value.as_byte() {
                        self.stuck_arrow_count = arrows.max(0) as u8;
                    }
                }
                _ => {}
            }
            return;
        }

        // Polymorphic indices (`8..=22`), dispatched by EntityKind
        match self.kind.as_ref() {
            Some(EntityKind::Item | EntityKind::Object(OBJECT_ID_ITEM)) => {
                if entry.index == 10
                    && let MetadataValue::ItemStack(stack) = &entry.value
                {
                    self.dropped_item_glint = stack.as_ref().is_some_and(compute_stack_glint);
                    self.dropped_item = stack.clone();
                }
            }
            Some(EntityKind::Object(OBJECT_ID_ITEM_FRAME)) => match entry.index {
                8 => {
                    if let MetadataValue::ItemStack(stack) = &entry.value {
                        self.item_frame_glint = stack.as_ref().is_some_and(compute_stack_glint);
                        self.item_frame_item = stack.clone();
                    }
                }
                9 => {
                    if let Some(rot) = entry.value.as_byte() {
                        self.item_frame_rotation = rot.rem_euclid(8) as u8;
                    }
                }
                _ => {}
            },
            Some(EntityKind::Object(OBJECT_ID_ENDER_CRYSTAL)) => {
                if entry.index == 8
                    && let Some(hp) = entry.value.as_int()
                {
                    self.ender_crystal_health = hp;
                }
            }
            Some(EntityKind::Object(OBJECT_ID_FIREWORK_ROCKET)) => {
                if entry.index == 8
                    && let MetadataValue::ItemStack(stack) = &entry.value
                {
                    self.firework_item = stack.clone();
                }
            }
            Some(EntityKind::Object(OBJECT_ID_ARMOR_STAND) | EntityKind::Mob(mob_id::ARMOR_STAND)) => {
                self.apply_armor_stand_entry(entry);
            }
            Some(EntityKind::Object(OBJECT_ID_ARROW)) => {
                if entry.index == 16
                    && let Some(flags) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::Arrow(ArrowMetadata {
                        critical: (flags & 0x01) != 0,
                    });
                }
            }
            Some(EntityKind::Object(OBJECT_ID_WITHER_SKULL)) => {
                if entry.index == 10
                    && let Some(flag) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::WitherSkull(WitherSkullMetadata {
                        invulnerable: flag == 1,
                    });
                }
            }
            Some(EntityKind::Object(OBJECT_ID_BOAT)) => {
                if !matches!(self.mob_data, MobMetadata::Boat(_)) {
                    self.mob_data = MobMetadata::Boat(BoatMetadata::default());
                }
                if let MobMetadata::Boat(b) = &mut self.mob_data {
                    match entry.index {
                        17 => {
                            if let Some(v) = entry.value.as_int() {
                                b.time_since_hit = v;
                            }
                        }
                        18 => {
                            if let Some(v) = entry.value.as_int() {
                                b.forward_direction = v;
                            }
                        }
                        19 => {
                            if let Some(v) = entry.value.as_float() {
                                b.damage_taken = v;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Some(EntityKind::Object(OBJECT_ID_MINECART)) => {
                if !matches!(self.mob_data, MobMetadata::Minecart(_)) {
                    self.mob_data = MobMetadata::Minecart(MinecartMetadata::default());
                }
                if let MobMetadata::Minecart(m) = &mut self.mob_data {
                    match entry.index {
                        16 => {
                            if let Some(v) = entry.value.as_byte() {
                                m.furnace_powered = v != 0;
                            }
                        }
                        17 => {
                            if let Some(v) = entry.value.as_int() {
                                m.shaking_power = v;
                            }
                        }
                        18 => {
                            if let Some(v) = entry.value.as_int() {
                                m.shaking_direction = v;
                            }
                        }
                        19 => {
                            if let Some(v) = entry.value.as_float() {
                                m.damage_taken = v;
                            }
                        }
                        20 => {
                            if let Some(v) = entry.value.as_int() {
                                m.display_block_state = v;
                            }
                        }
                        21 => {
                            if let Some(v) = entry.value.as_int() {
                                m.display_block_offset = v;
                            }
                        }
                        22 => {
                            if let Some(v) = entry.value.as_byte() {
                                m.show_display_block = v != 0;
                            }
                        }
                        23 => {
                            if let Some(v) = entry.value.as_str() {
                                m.command = v.to_owned();
                            }
                        }
                        24 => {
                            if let Some(v) = entry.value.as_str() {
                                m.last_output = v.to_owned();
                            }
                        }
                        _ => {}
                    }
                }
            }
            Some(EntityKind::Player { .. }) => {
                self.apply_player_entry(entry);
            }
            Some(EntityKind::Mob(mob_type)) => {
                let mob_type = *mob_type;
                self.apply_mob_entry(mob_type, entry);
            }
            // Fallback when metadata arrives without a registered EntityKind:
            // handle unambiguous value-typed entries (ItemStack on 10, Rotations on 11..=16,
            // negative age byte on 12).
            None
            | Some(EntityKind::Object(_))
            | Some(EntityKind::XpOrb)
            | Some(EntityKind::Painting { .. })
            | Some(EntityKind::Lightning) => {
                match (entry.index, &entry.value) {
                    (10, MetadataValue::ItemStack(stack)) => {
                        self.dropped_item_glint = stack.as_ref().is_some_and(compute_stack_glint);
                        self.dropped_item = stack.clone();
                    }
                    (11..=16, MetadataValue::Rotations(_)) => {
                        self.apply_armor_stand_entry(entry);
                    }
                    (12, MetadataValue::Byte(age)) => {
                        self.age_raw = *age;
                        self.is_baby = *age < 0;
                    }
                    _ => {}
                }
            }
        }
    }

    fn apply_armor_stand_entry(&mut self, entry: &MetadataEntry) {
        if !matches!(self.mob_data, MobMetadata::ArmorStand(_)) {
            self.mob_data = MobMetadata::ArmorStand(ArmorStandMetadata::default());
        }
        let MobMetadata::ArmorStand(stand) = &mut self.mob_data else {
            return;
        };
        match entry.index {
            10 => {
                if let Some(flags) = entry.value.as_byte() {
                    stand.apply_flags(flags);
                }
            }
            11 => {
                if let Some(rot) = entry.value.as_rotations() {
                    stand.head_rotation = rot;
                }
            }
            12 => {
                if let Some(rot) = entry.value.as_rotations() {
                    stand.body_rotation = rot;
                }
            }
            13 => {
                if let Some(rot) = entry.value.as_rotations() {
                    stand.left_arm_rotation = rot;
                }
            }
            14 => {
                if let Some(rot) = entry.value.as_rotations() {
                    stand.right_arm_rotation = rot;
                }
            }
            15 => {
                if let Some(rot) = entry.value.as_rotations() {
                    stand.left_leg_rotation = rot;
                }
            }
            16 => {
                if let Some(rot) = entry.value.as_rotations() {
                    stand.right_leg_rotation = rot;
                }
            }
            _ => {}
        }
    }

    fn apply_player_entry(&mut self, entry: &MetadataEntry) {
        if !matches!(self.mob_data, MobMetadata::Player(_)) {
            self.mob_data = MobMetadata::Player(PlayerMetadata::default());
        }
        let MobMetadata::Player(player) = &mut self.mob_data else {
            return;
        };
        match entry.index {
            10 => {
                if let Some(mask) = entry.value.as_byte() {
                    player.skin_parts = mask as u8;
                }
            }
            17 => {
                if let Some(abs) = entry.value.as_float() {
                    player.absorption_hearts = abs;
                }
            }
            18 => {
                if let Some(score) = entry.value.as_int() {
                    player.score = score;
                }
            }
            _ => {}
        }
    }

    fn apply_mob_entry(&mut self, mob_type: u8, entry: &MetadataEntry) {
        // EntityLiving.entityInit(): index 15 = NoAI byte (`EntityLiving.java:123`)
        if entry.index == 15 {
            if let Some(v) = entry.value.as_byte() {
                self.no_ai = v != 0;
            }
            return;
        }

        // Ageable mobs: index 12 < 0 -> baby (scale 0.5)
        if entry.index == 12 && is_ageable_mob(mob_type) {
            if let Some(age) = entry.value.as_byte() {
                self.age_raw = age;
                self.is_baby = age < 0;
            }
            return;
        }

        // Zombie & Zombie Pigman: index 12 == 1 -> baby (scale 0.5)
        if matches!(mob_type, mob_id::ZOMBIE | mob_id::PIG_ZOMBIE) {
            if !matches!(self.mob_data, MobMetadata::Zombie(_)) {
                self.mob_data = MobMetadata::Zombie(ZombieMetadata::default());
            }
            match entry.index {
                12 => {
                    if let Some(v) = entry.value.as_byte() {
                        self.age_raw = v;
                        self.is_baby = v != 0;
                    }
                }
                13 => {
                    if let Some(v) = entry.value.as_byte()
                        && let MobMetadata::Zombie(z) = &mut self.mob_data
                    {
                        z.is_villager = v != 0;
                    }
                }
                14 => {
                    if let Some(v) = entry.value.as_byte()
                        && let MobMetadata::Zombie(z) = &mut self.mob_data
                    {
                        z.is_converting = v != 0;
                    }
                }
                _ => {}
            }
            return;
        }

        match mob_type {
            mob_id::SHEEP => {
                if entry.index == 16
                    && let Some(raw) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::Sheep(SheepMetadata::from_byte(raw));
                }
            }
            mob_id::CREEPER => {
                if !matches!(self.mob_data, MobMetadata::Creeper(_)) {
                    self.mob_data = MobMetadata::Creeper(CreeperMetadata::default());
                }
                if let MobMetadata::Creeper(c) = &mut self.mob_data {
                    match entry.index {
                        16 => {
                            if let Some(state) = entry.value.as_byte() {
                                c.state = state;
                            }
                        }
                        17 => {
                            if let Some(powered) = entry.value.as_byte() {
                                c.powered = powered == 1;
                            }
                        }
                        18 => {
                            if let Some(ignited) = entry.value.as_byte() {
                                c.ignited = ignited != 0;
                            }
                        }
                        _ => {}
                    }
                }
            }
            mob_id::SLIME | mob_id::MAGMA_CUBE => {
                if entry.index == 16
                    && let Some(size) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::Slime(SlimeMetadata {
                        size: size.max(1) as u8,
                    });
                }
            }
            mob_id::VILLAGER => {
                if entry.index == 16
                    && let Some(prof) = entry.value.as_int()
                {
                    self.mob_data = MobMetadata::Villager(VillagerMetadata {
                        profession: prof.clamp(0, 4) as u8,
                    });
                }
            }
            mob_id::WOLF => {
                if !matches!(self.mob_data, MobMetadata::Wolf(_)) {
                    self.mob_data = MobMetadata::Wolf(WolfMetadata::default());
                }
                if let MobMetadata::Wolf(w) = &mut self.mob_data {
                    match entry.index {
                        16 => {
                            if let Some(raw) = entry.value.as_byte() {
                                let b = raw as u8;
                                w.sitting = (b & 0x01) != 0;
                                w.angry = (b & 0x02) != 0;
                                w.tamed = (b & 0x04) != 0;
                            }
                        }
                        17 => {
                            if let Some(owner) = entry.value.as_str() {
                                w.owner = if owner.is_empty() {
                                    None
                                } else {
                                    Some(owner.to_owned())
                                };
                            }
                        }
                        18 => {
                            if let Some(hp) = entry.value.as_float() {
                                w.wolf_health = hp;
                            }
                        }
                        19 => {
                            if let Some(beg) = entry.value.as_byte() {
                                w.begging = beg == 1;
                            }
                        }
                        20 => {
                            if let Some(color) = entry.value.as_byte() {
                                w.collar_color = (color as u8) & 0x0F;
                            }
                        }
                        _ => {}
                    }
                }
            }
            mob_id::HORSE => {
                if !matches!(self.mob_data, MobMetadata::Horse(_)) {
                    self.mob_data = MobMetadata::Horse(HorseMetadata::default());
                }
                if let MobMetadata::Horse(h) = &mut self.mob_data {
                    match entry.index {
                        16 => {
                            if let Some(flags) = entry.value.as_int() {
                                h.flags = flags as u32;
                            }
                        }
                        19 => {
                            if let Some(ty) =
                                entry.value.as_byte().or_else(|| entry.value.as_int().map(|v| v as i8))
                            {
                                h.horse_type = HorseType::from_id(ty as u8);
                            }
                        }
                        20 => {
                            if let Some(variant) = entry.value.as_int() {
                                h.variant = variant;
                            }
                        }
                        21 => {
                            if let Some(owner) = entry.value.as_str() {
                                h.owner = if owner.is_empty() {
                                    None
                                } else {
                                    Some(owner.to_owned())
                                };
                            }
                        }
                        22 => {
                            if let Some(armor) = entry.value.as_int() {
                                h.armor = HorseArmor::from_id(armor);
                            }
                        }
                        _ => {}
                    }
                }
            }
            mob_id::ENDERMAN => {
                if !matches!(self.mob_data, MobMetadata::Enderman(_)) {
                    self.mob_data = MobMetadata::Enderman(EndermanMetadata::default());
                }
                if let MobMetadata::Enderman(e) = &mut self.mob_data {
                    match entry.index {
                        16 => {
                            if let Some(block_id) = entry.value.as_short() {
                                e.carried_block_id = block_id;
                            }
                        }
                        17 => {
                            if let Some(data) = entry.value.as_byte() {
                                e.carried_block_data = data as u8;
                            }
                        }
                        18 => {
                            if let Some(screaming) = entry.value.as_byte() {
                                e.screaming = screaming != 0;
                            }
                        }
                        _ => {}
                    }
                }
            }
            mob_id::SKELETON => {
                if !matches!(self.mob_data, MobMetadata::Skeleton(_)) {
                    self.mob_data = MobMetadata::Skeleton(SkeletonMetadata::default());
                }
                if entry.index == 13
                    && let Some(ty) = entry.value.as_byte()
                    && let MobMetadata::Skeleton(s) = &mut self.mob_data
                {
                    s.skeleton_type = ty.max(0) as u8;
                }
            }
            mob_id::GUARDIAN => {
                if !matches!(self.mob_data, MobMetadata::Guardian(_)) {
                    self.mob_data = MobMetadata::Guardian(GuardianMetadata::default());
                }
                let mut reset_target_id = None;
                if let MobMetadata::Guardian(g) = &mut self.mob_data {
                    match entry.index {
                        16 => {
                            if let Some(flags) = entry.value.as_int() {
                                g.flags = flags;
                            }
                        }
                        17 => {
                            if let Some(target_id) = entry.value.as_int() {
                                g.targeted_entity_id = target_id;
                                reset_target_id = Some(target_id);
                            }
                        }
                        _ => {}
                    }
                }
                // Exact `EntityGuardian.onDataWatcherUpdate(17)` (`EntityGuardian.java:183-186`):
                // reset beam charge timer whenever DW 17 updates.
                if let Some(target_id) = reset_target_id {
                    self.guardian_attack_time = 0;
                    self.guardian_last_target_id = target_id;
                }
            }
            mob_id::PIG => {
                if entry.index == 16
                    && let Some(v) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::Pig(PigMetadata { saddled: v != 0 });
                }
            }
            mob_id::OCELOT => {
                if !matches!(self.mob_data, MobMetadata::Ocelot(_)) {
                    self.mob_data = MobMetadata::Ocelot(OcelotMetadata::default());
                }
                if let MobMetadata::Ocelot(o) = &mut self.mob_data {
                    match entry.index {
                        16 => {
                            if let Some(raw) = entry.value.as_byte() {
                                let b = raw as u8;
                                o.sitting = (b & 0x01) != 0;
                                o.tamed = (b & 0x04) != 0;
                            }
                        }
                        17 => {
                            if let Some(owner) = entry.value.as_str() {
                                o.owner = if owner.is_empty() {
                                    None
                                } else {
                                    Some(owner.to_owned())
                                };
                            }
                        }
                        18 => {
                            if let Some(ty) = entry.value.as_byte() {
                                o.cat_type = ty as u8;
                            }
                        }
                        _ => {}
                    }
                }
            }
            mob_id::RABBIT => {
                if entry.index == 18
                    && let Some(ty) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::Rabbit(RabbitMetadata {
                        rabbit_type: ty as u8,
                    });
                }
            }
            mob_id::BAT => {
                if entry.index == 16
                    && let Some(v) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::Bat(BatMetadata {
                        hanging: (v & 0x01) != 0,
                    });
                }
            }
            mob_id::BLAZE => {
                if entry.index == 16
                    && let Some(v) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::Blaze(BlazeMetadata {
                        on_fire_attack: (v & 0x01) != 0,
                    });
                }
            }
            mob_id::GHAST => {
                if entry.index == 16
                    && let Some(v) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::Ghast(GhastMetadata { attacking: v != 0 });
                }
            }
            mob_id::SPIDER | mob_id::CAVE_SPIDER => {
                if entry.index == 16
                    && let Some(v) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::Spider(SpiderMetadata {
                        climbing: (v & 0x01) != 0,
                    });
                }
            }
            mob_id::WITCH => {
                if entry.index == 21
                    && let Some(v) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::Witch(WitchMetadata {
                        aggressive: v == 1,
                    });
                }
            }
            mob_id::IRON_GOLEM => {
                if entry.index == 16
                    && let Some(v) = entry.value.as_byte()
                {
                    self.mob_data = MobMetadata::IronGolem(IronGolemMetadata {
                        player_created: (v & 0x01) != 0,
                    });
                }
            }
            mob_id::WITHER => {
                if !matches!(self.mob_data, MobMetadata::Wither(_)) {
                    self.mob_data = MobMetadata::Wither(WitherMetadata::default());
                }
                if let MobMetadata::Wither(w) = &mut self.mob_data {
                    match entry.index {
                        17 => {
                            if let Some(id) = entry.value.as_int() {
                                w.watched_targets[0] = id;
                            }
                        }
                        18 => {
                            if let Some(id) = entry.value.as_int() {
                                w.watched_targets[1] = id;
                            }
                        }
                        19 => {
                            if let Some(id) = entry.value.as_int() {
                                w.watched_targets[2] = id;
                            }
                        }
                        20 => {
                            if let Some(invul) = entry.value.as_int() {
                                w.invul_time = invul;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    /// Apply a decoded `S19PacketEntityStatus` event to this entity's timers/flags.
    pub fn apply_status_event(&mut self, event: EntityStatusEvent) {
        self.last_status = Some(event);
        match event {
            EntityStatusEvent::RabbitJump => {
                // Vanilla `EntityRabbit.handleStatusUpdate(1)` (`EntityRabbit.java:382-385`)
                self.rabbit_jump_duration = 10;
                self.rabbit_jump_ticks = 0;
            }
            EntityStatusEvent::Hurt => {
                self.hurt_ticks = HURT_FLASH_TICKS;
            }
            EntityStatusEvent::Death => {
                self.dead = true;
                self.health = 0.0;
                self.health_received = true;
            }
            EntityStatusEvent::IronGolemAttack => {
                // Vanilla `EntityIronGolem.handleStatusUpdate(4)` (`EntityIronGolem.java:174-176`)
                self.iron_golem_attack_timer = 10;
            }
            EntityStatusEvent::WolfShakeWater => {
                // Vanilla `EntityWolf.handleStatusUpdate(8)` (`EntityWolf.java:365-368`)
                self.wolf_is_shaking = true;
                self.wolf_time_shaking = 0.0;
                self.wolf_prev_time_shaking = 0.0;
            }
            EntityStatusEvent::ItemUseFinished => {
                // Vanilla `EntityPlayer.handleStatusUpdate(9)` (`EntityPlayer.java:381-382`)
                self.using_item = false;
            }
            EntityStatusEvent::SheepEatGrass => {
                // Vanilla `EntityMinecartTNT.handleStatusUpdate(10)` (`EntityMinecartTNT.java:112-120`)
                // and `EntitySheep.handleStatusUpdate(10)` (`EntitySheep.java:120-121`).
                if matches!(self.kind, Some(EntityKind::Object(OBJECT_ID_MINECART))) {
                    self.minecart_tnt_fuse = 80;
                } else {
                    self.sheep_eat_timer = 40;
                }
            }
            EntityStatusEvent::IronGolemRose => {
                // Vanilla `EntityIronGolem.handleStatusUpdate(11)` (`EntityIronGolem.java:177-178`)
                self.iron_golem_rose_timer = 400;
            }
            EntityStatusEvent::SquidResetRotation => {
                // Vanilla `EntitySquid.handleStatusUpdate(19)` (`EntitySquid.java:166-167`)
                self.squid_rotation = 0.0;
            }
            EntityStatusEvent::TameFailSmoke
            | EntityStatusEvent::TameSuccessHearts
            | EntityStatusEvent::VillagerHearts
            | EntityStatusEvent::VillagerAngry
            | EntityStatusEvent::VillagerHappy
            | EntityStatusEvent::WitchMagic
            | EntityStatusEvent::ZombieCure
            | EntityStatusEvent::FireworkExplode
            | EntityStatusEvent::BreedHearts
            | EntityStatusEvent::ExplosionSmoke
            | EntityStatusEvent::GuardianAttackSound
            | EntityStatusEvent::ReducedDebugOn
            | EntityStatusEvent::ReducedDebugOff
            | EntityStatusEvent::OpLevel(_)
            | EntityStatusEvent::Unknown(_) => {}
        }
    }

    /// Advance one 20 Hz client tick for status timers (`hurt_ticks`, `death_ticks`) and
    /// smooth client-side `EntityHorse` animation ramps (`EntityHorse.java:898-938`).
    pub fn tick(&mut self) {
        if self.hurt_ticks > 0 {
            self.hurt_ticks -= 1;
        }
        // Exact vanilla 1.8.9: Ender Dragon death animation lasts 200 ticks (`EntityDragon.deathTicks`),
        // whereas standard living mobs last `DEATH_ANIM_TICKS` (20 ticks).
        let max_death_ticks = if matches!(self.kind, Some(EntityKind::Mob(mob_id::ENDER_DRAGON))) {
            200u8
        } else {
            DEATH_ANIM_TICKS
        };
        if self.dead && self.death_ticks < max_death_ticks {
            self.death_ticks += 1;
        }
        if let MobMetadata::Horse(h) = &self.mob_data {
            let eating = h.is_eating();
            let rearing = h.is_rearing();
            let mouth_open = h.is_mouth_open();

            self.horse_prev_head_lean = self.horse_head_lean;
            if eating {
                self.horse_head_lean =
                    (self.horse_head_lean + (1.0 - self.horse_head_lean) * 0.4 + 0.05).min(1.0);
            } else {
                self.horse_head_lean =
                    (self.horse_head_lean + (0.0 - self.horse_head_lean) * 0.4 - 0.05).max(0.0);
            }

            self.horse_prev_rearing_amount = self.horse_rearing_amount;
            if rearing {
                self.horse_prev_head_lean = 0.0;
                self.horse_head_lean = 0.0;
                self.horse_rearing_amount = (self.horse_rearing_amount
                    + (1.0 - self.horse_rearing_amount) * 0.4
                    + 0.05)
                    .min(1.0);
            } else {
                let r = self.horse_rearing_amount;
                self.horse_rearing_amount =
                    (r + (0.8 * r * r * r - r) * 0.6 - 0.05).max(0.0);
            }

            self.horse_prev_mouth_openness = self.horse_mouth_openness;
            if mouth_open {
                self.horse_mouth_openness = (self.horse_mouth_openness
                    + (1.0 - self.horse_mouth_openness) * 0.7
                    + 0.05)
                    .min(1.0);
            } else {
                self.horse_mouth_openness = (self.horse_mouth_openness
                    + (0.0 - self.horse_mouth_openness) * 0.7
                    - 0.05)
                    .max(0.0);
            }
            if self.horse_tail_counter > 0 {
                self.horse_tail_counter = if self.horse_tail_counter >= 8 {
                    0
                } else {
                    self.horse_tail_counter + 1
                };
            } else if java_lcg_next_int(&mut self.horse_rng, 200) == 0 {
                // Exact `EntityHorse.onLivingUpdate()` (`EntityHorse.java:834-837`):
                // 1/200 chance per tick to start an 8-tick tail swish.
                self.horse_tail_counter = 1;
            }
        }
        if let MobMetadata::Wolf(w) = &self.mob_data {
            self.wolf_prev_head_rotation_course = self.wolf_head_rotation_course;
            let target = if w.begging { 1.0 } else { 0.0 };
            self.wolf_head_rotation_course += (target - self.wolf_head_rotation_course) * 0.4;
            if !self.wolf_wet_managed && self.wolf_is_shaking {
                self.wolf_prev_time_shaking = self.wolf_time_shaking;
                self.wolf_time_shaking += 0.05;
                if self.wolf_prev_time_shaking >= 2.0 {
                    self.wolf_is_wet = false;
                    self.wolf_is_shaking = false;
                    self.wolf_prev_time_shaking = 0.0;
                    self.wolf_time_shaking = 0.0;
                }
            }
        }
        // Vanilla `EntityBoat.onUpdate` & `EntityMinecart.onUpdate`: decrement hit-rocking timers & damage!
        match &mut self.mob_data {
            MobMetadata::Boat(b) => {
                if b.time_since_hit > 0 {
                    b.time_since_hit -= 1;
                }
                if b.damage_taken > 0.0 {
                    b.damage_taken = (b.damage_taken - 1.0).max(0.0);
                }
            }
            MobMetadata::Minecart(m) => {
                if m.shaking_power > 0 {
                    m.shaking_power -= 1;
                }
                if m.damage_taken > 0.0 {
                    m.damage_taken = (m.damage_taken - 1.0).max(0.0);
                }
            }
            _ => {}
        }
        // Vanilla S19 animation timers:
        // `EntityRabbit.onLivingUpdate` (`EntityRabbit.java:204-213`)
        if self.rabbit_jump_ticks != self.rabbit_jump_duration {
            self.rabbit_jump_ticks = self.rabbit_jump_ticks.saturating_add(1);
        } else if self.rabbit_jump_duration != 0 {
            self.rabbit_jump_ticks = 0;
            self.rabbit_jump_duration = 0;
        }
        // `EntitySheep.onLivingUpdate` (`EntitySheep.java:76-78`)
        if self.sheep_eat_timer > 0 {
            self.sheep_eat_timer -= 1;
        }
        // `EntityMinecartTNT.onUpdate` (`EntityMinecartTNT.java:42-46`)
        if self.minecart_tnt_fuse > 0 {
            self.minecart_tnt_fuse -= 1;
        }
        // `EntitySquid.onLivingUpdate` (`EntitySquid.java:97-103`):
        // Keep fallback rotation step only when `tick_squid_client` has not taken ownership.
        if matches!(self.kind, Some(EntityKind::Mob(mob_id::SQUID))) && !self.squid_initialized {
            self.prev_squid_rotation = self.squid_rotation;
            self.squid_rotation = (self.squid_rotation + 0.2).min(std::f32::consts::TAU);
        }
        // `EntityIronGolem.onLivingUpdate` (`EntityIronGolem.java:104-112`)
        if self.iron_golem_attack_timer > 0 {
            self.iron_golem_attack_timer -= 1;
        }
        if self.iron_golem_rose_timer > 0 {
            self.iron_golem_rose_timer -= 1;
        }
    }

    /// Exact vanilla `EntitySheep.getHeadRotationPointY` & `getHeadRotationAngleX` (`EntitySheep.java:127-144`).
    /// Returns `Some((head_y_drop_frac, head_pitch_rad))` while eating grass (`sheep_eat_timer > 0`).
    #[inline]
    pub fn sheep_eat_head_pose(&self, partial_ticks: f32) -> Option<(f32, f32)> {
        if self.sheep_eat_timer == 0 {
            return None;
        }
        let t = self.sheep_eat_timer as f32;
        let y_drop = if (4..=36).contains(&self.sheep_eat_timer) {
            1.0
        } else if self.sheep_eat_timer < 4 {
            (t - partial_ticks) / 4.0
        } else {
            -(t - 40.0 - partial_ticks) / 4.0
        };
        let pitch_rad = if self.sheep_eat_timer > 4 && self.sheep_eat_timer <= 36 {
            let f = (t - 4.0 - partial_ticks) / 32.0;
            0.628_318_55 + 0.219_911_49 * (f * 28.7).sin()
        } else {
            0.628_318_55
        };
        Some((y_drop.clamp(0.0, 1.0), pitch_rad))
    }

    /// Exact vanilla `EntityRabbit.func_175521_o(partialTicks)` (`0.0..=1.0` jump arc completion).
    #[inline]
    pub fn rabbit_jump_completion(&self, partial_ticks: f32) -> f32 {
        if self.rabbit_jump_duration == 0 {
            0.0
        } else {
            ((self.rabbit_jump_ticks as f32 + partial_ticks) / self.rabbit_jump_duration as f32)
                .clamp(0.0, 1.0)
        }
    }

    /// Exact vanilla `EntitySquid.onLivingUpdate()` client-side animation & orientation tick
    /// (`EntitySquid.java:14-35, 93-171`), returning the updated `render_yaw_offset` in degrees.
    pub fn tick_squid_client(
        &mut self,
        entity_id: i32,
        in_water: bool,
        mx: f64,
        my: f64,
        mz: f64,
        cur_render_yaw: f32,
    ) -> f32 {
        if !self.squid_initialized {
            let mut rng = java_lcg_seed(1i64 + i64::from(entity_id));
            self.squid_rotation_velocity = 1.0 / (java_lcg_next_float(&mut rng) + 1.0) * 0.2;
            self.squid_initialized = true;
        }

        self.prev_squid_pitch = self.squid_pitch;
        self.prev_squid_yaw = self.squid_yaw;
        self.prev_squid_rotation = self.squid_rotation;
        self.prev_squid_tentacle_angle = self.squid_tentacle_angle;

        self.squid_rotation += self.squid_rotation_velocity;
        if self.squid_rotation > std::f32::consts::TAU {
            self.squid_rotation = std::f32::consts::TAU;
        }

        let mut new_render_yaw = cur_render_yaw;
        if in_water {
            if self.squid_rotation < std::f32::consts::PI {
                let f = self.squid_rotation / std::f32::consts::PI;
                self.squid_tentacle_angle =
                    (f * f * std::f32::consts::PI).sin() * std::f32::consts::PI * 0.25;
                if f > 0.75 {
                    self.squid_field_70871_bb = 1.0;
                } else {
                    self.squid_field_70871_bb *= 0.8;
                }
            } else {
                self.squid_tentacle_angle = 0.0;
                self.squid_field_70871_bb *= 0.99;
            }

            let has_horiz = mx.abs() > 1e-6 || mz.abs() > 1e-6;
            let has_vel = has_horiz || my.abs() > 1e-6;
            if has_vel {
                if has_horiz {
                    let target_yaw =
                        -((mx.atan2(mz) as f32) * 180.0 / std::f32::consts::PI);
                    new_render_yaw =
                        cur_render_yaw + wrap_angle_delta_f32(target_yaw - cur_render_yaw) * 0.1;
                }
                let horiz = (mx * mx + mz * mz).sqrt();
                let target_pitch =
                    -((horiz.atan2(my) as f32) * 180.0 / std::f32::consts::PI);
                self.squid_pitch += (target_pitch - self.squid_pitch) * 0.1;
            } else {
                self.squid_pitch += (0.0 - self.squid_pitch) * 0.1;
            }

            self.squid_yaw += std::f32::consts::PI * self.squid_field_70871_bb * 1.5;
        } else {
            self.squid_tentacle_angle =
                self.squid_rotation.sin().abs() * std::f32::consts::PI * 0.25;
            self.squid_pitch += (-90.0 - self.squid_pitch) * 0.02;
        }

        new_render_yaw
    }

    /// Render-interpolated `EntitySquid.squidPitch` in degrees (`RenderSquid.java:20`).
    #[inline]
    pub fn squid_pitch_deg(&self, partial_ticks: f32) -> f32 {
        self.prev_squid_pitch + (self.squid_pitch - self.prev_squid_pitch) * partial_ticks
    }

    /// Render-interpolated `EntitySquid.squidYaw` in degrees (`RenderSquid.java:21`).
    #[inline]
    pub fn squid_yaw_deg(&self, partial_ticks: f32) -> f32 {
        self.prev_squid_yaw + (self.squid_yaw - self.prev_squid_yaw) * partial_ticks
    }

    /// Exact vanilla `EntitySquid.onLivingUpdate` / `RenderSquid.handleRotationFloat`
    /// interpolated tentacle spread angle in radians.
    #[inline]
    pub fn squid_tentacle_angle(&self, partial_ticks: f32) -> f32 {
        if self.squid_initialized {
            self.prev_squid_tentacle_angle
                + (self.squid_tentacle_angle - self.prev_squid_tentacle_angle) * partial_ticks
        } else {
            let rot = self.prev_squid_rotation
                + (self.squid_rotation - self.prev_squid_rotation) * partial_ticks;
            if rot < std::f32::consts::PI {
                let f = rot / std::f32::consts::PI;
                (f * f * std::f32::consts::PI).sin() * std::f32::consts::PI * 0.25
            } else {
                0.0
            }
        }
    }

    /// Advance vanilla 1.8.9 `EntityChicken.onLivingUpdate()` airborne wing-flap timers
    /// (`EntityChicken.java:60-75`).
    pub fn tick_chicken_wings(&mut self, on_ground: bool) {
        self.chicken_prev_wing_rotation = self.chicken_wing_rotation;
        self.chicken_prev_dest_pos = self.chicken_dest_pos;
        let delta = if on_ground { -1.0_f64 } else { 4.0_f64 } * 0.3_f64;
        self.chicken_dest_pos = (((self.chicken_dest_pos as f64) + delta) as f32).clamp(0.0, 1.0);
        if !on_ground && self.chicken_wing_rot_delta < 1.0 {
            self.chicken_wing_rot_delta = 1.0;
        }
        self.chicken_wing_rot_delta = ((self.chicken_wing_rot_delta as f64) * 0.9) as f32;
        self.chicken_wing_rotation += self.chicken_wing_rot_delta * 2.0;
    }

    /// Render-interpolated `RenderChicken.handleRotationFloat()` wing flap angle in radians
    /// (`RenderChicken.java:19-23`).
    #[inline]
    pub fn chicken_wing_flap(&self, partial_ticks: f32) -> f32 {
        let wing_rot = self.chicken_prev_wing_rotation
            + (self.chicken_wing_rotation - self.chicken_prev_wing_rotation) * partial_ticks;
        let dest = self.chicken_prev_dest_pos
            + (self.chicken_dest_pos - self.chicken_prev_dest_pos) * partial_ticks;
        (wing_rot.sin() + 1.0) * dest
    }

    /// Advance vanilla 1.8.9 `EntityGuardian.onLivingUpdate()` client-side tail, spike, and
    /// beam charge animation timers (`EntityGuardian.java:40-47, 177-187, 239-335`).
    ///
    /// Returns `true` when the dry-land `"mob.guardian.flop"` sound should play.
    pub fn tick_guardian_client(
        &mut self,
        entity_id: i32,
        in_water: bool,
        on_ground: bool,
    ) -> bool {
        if !self.guardian_initialized {
            self.guardian_rng = java_lcg_seed(1i64 + i64::from(entity_id));
            let init_tail = java_lcg_next_float(&mut self.guardian_rng);
            self.guardian_tail_anim = init_tail;
            self.guardian_prev_tail_anim = init_tail;
            self.guardian_initialized = true;
        }

        let (is_retracting_spikes, is_elder, target_id) = match &self.mob_data {
            MobMetadata::Guardian(g) => (
                g.is_retracting_spikes(),
                g.is_elder(),
                g.targeted_entity_id,
            ),
            _ => (false, false, 0),
        };

        self.guardian_prev_tail_anim = self.guardian_tail_anim;
        let flop_sound = if !in_water {
            self.guardian_tail_speed = 2.0;
            on_ground && !self.silent
        } else {
            if is_retracting_spikes {
                if self.guardian_tail_speed < 0.5 {
                    self.guardian_tail_speed = 4.0;
                } else {
                    self.guardian_tail_speed += (0.5 - self.guardian_tail_speed) * 0.1;
                }
            } else {
                self.guardian_tail_speed += (0.125 - self.guardian_tail_speed) * 0.2;
            }
            false
        };
        self.guardian_tail_anim += self.guardian_tail_speed;

        self.guardian_prev_spikes_anim = self.guardian_spikes_anim;
        if !in_water {
            self.guardian_spikes_anim = java_lcg_next_float(&mut self.guardian_rng);
        } else if is_retracting_spikes {
            self.guardian_spikes_anim += (0.0 - self.guardian_spikes_anim) * 0.25;
        } else {
            self.guardian_spikes_anim += (1.0 - self.guardian_spikes_anim) * 0.06;
        }

        if target_id != self.guardian_last_target_id {
            self.guardian_attack_time = 0;
            self.guardian_last_target_id = target_id;
        }
        let max_charge = if is_elder { 60 } else { 80 };
        if target_id != 0 {
            if self.guardian_attack_time < max_charge {
                self.guardian_attack_time += 1;
            }
        } else {
            self.guardian_attack_time = 0;
        }

        if in_water {
            self.air_ticks = DEFAULT_AIR_TICKS;
        }

        flop_sound
    }

    /// Render-interpolated `EntityGuardian.func_175471_a(partialTicks)` tail animation phase.
    #[inline]
    pub fn guardian_tail_animation(&self, partial_ticks: f32) -> f32 {
        self.guardian_prev_tail_anim
            + (self.guardian_tail_anim - self.guardian_prev_tail_anim) * partial_ticks
    }

    /// Render-interpolated `EntityGuardian.func_175469_o(partialTicks)` spike extension (`0.0..=1.0`).
    #[inline]
    pub fn guardian_spikes_animation(&self, partial_ticks: f32) -> f32 {
        self.guardian_prev_spikes_anim
            + (self.guardian_spikes_anim - self.guardian_prev_spikes_anim) * partial_ticks
    }

    /// Render-interpolated `EntityGuardian.func_175477_p(partialTicks)` laser beam charge scale
    /// (divides by `60.0` for Elder Guardian, `80.0` for normal Guardian).
    #[inline]
    pub fn guardian_attack_scale(&self, partial_ticks: f32) -> f32 {
        let duration = if self.guardian().is_some_and(GuardianMetadata::is_elder) {
            60.0
        } else {
            80.0
        };
        (self.guardian_attack_time as f32 + partial_ticks) / duration
    }

    /// Update Slime/MagmaCube `squishFactor` each client tick (`EntitySlime.java:98-131`).
    pub fn tick_slime_squish(&mut self, on_ground: bool, is_magma_cube: bool) {
        self.slime_squish_factor += (self.slime_squish_amount - self.slime_squish_factor) * 0.5;
        self.slime_prev_squish_factor = self.slime_squish_factor;
        if on_ground && !self.slime_was_on_ground {
            self.slime_squish_amount = -0.5;
        } else if !on_ground && self.slime_was_on_ground {
            self.slime_squish_amount = 1.0;
        }
        self.slime_was_on_ground = on_ground;
        self.slime_squish_amount *= if is_magma_cube { 0.9 } else { 0.6 };
    }

    /// Interpolated `EntitySlime.prevSquishFactor -> squishFactor`.
    #[inline]
    pub fn interpolated_slime_squish(&self, partial_ticks: f32) -> f32 {
        self.slime_prev_squish_factor
            + (self.slime_squish_factor - self.slime_prev_squish_factor) * partial_ticks
    }

    /// Advance vanilla 1.8.9 `EntityWolf.onUpdate()` wet fur & shake-dry animation state
    /// (`EntityWolf.java:180-220`).
    pub fn tick_wolf_wet(&mut self, in_water_or_rain: bool) {
        self.wolf_wet_managed = true;
        if in_water_or_rain {
            self.wolf_is_wet = true;
            self.wolf_is_shaking = false;
            self.wolf_time_shaking = 0.0;
            self.wolf_prev_time_shaking = 0.0;
        } else {
            if self.wolf_is_wet && !self.wolf_is_shaking {
                self.wolf_is_shaking = true;
                self.wolf_time_shaking = 0.0;
                self.wolf_prev_time_shaking = 0.0;
            }
            if self.wolf_is_shaking {
                self.wolf_prev_time_shaking = self.wolf_time_shaking;
                self.wolf_time_shaking += 0.05;
                if self.wolf_prev_time_shaking >= 2.0 {
                    self.wolf_is_wet = false;
                    self.wolf_is_shaking = false;
                    self.wolf_prev_time_shaking = 0.0;
                    self.wolf_time_shaking = 0.0;
                }
            }
        }
    }

    /// Exact vanilla `EntityWolf.getShakeAngle(partialTicks, offset)` (`EntityWolf.java:230-239`).
    ///
    /// `ModelWolf` calls this with `offset = 0.0` (head), `-0.08` (mane), `-0.16` (body), `-0.20` (tail).
    #[inline]
    pub fn wolf_shake_angle(&self, partial_ticks: f32, offset: f32) -> f32 {
        let f = ((self.wolf_prev_time_shaking
            + (self.wolf_time_shaking - self.wolf_prev_time_shaking) * partial_ticks
            + offset)
            / 1.8)
            .clamp(0.0, 1.0);
        (f * std::f32::consts::PI).sin()
            * (f * std::f32::consts::PI * 11.0).sin()
            * 0.15
            * std::f32::consts::PI
    }

    /// Exact vanilla `EntityWolf.getShadingWhileWet(partialTicks)` (`EntityWolf.java:226-228`,
    /// `RenderWolf.java:24-27`), returning `1.0` when dry and `0.75..=1.0` while wet/shaking dry.
    #[inline]
    pub fn wolf_wet_shading(&self, partial_ticks: f32) -> f32 {
        if !self.wolf_is_wet {
            return 1.0;
        }
        let t = self.wolf_prev_time_shaking
            + (self.wolf_time_shaking - self.wolf_prev_time_shaking) * partial_ticks;
        (0.75 + t / 2.0 * 0.25).clamp(0.75, 1.0)
    }

    /// Interpolated `EntityWolf.getInterestedAngle(partialTicks)` (`0.0..=0.15*PI` rad).
    #[inline]
    pub fn wolf_begging_angle(&self, partial_ticks: f32) -> f32 {
        (self.wolf_prev_head_rotation_course
            + (self.wolf_head_rotation_course - self.wolf_prev_head_rotation_course) * partial_ticks)
            * 0.15
            * std::f32::consts::PI
    }

    /// Render-interpolated `EntityHorse.getGrassEatingAmount(partialTicks)` in `0.0..=1.0`.
    #[inline]
    pub fn horse_eating_amount(&self, partial_ticks: f32) -> f32 {
        (self.horse_prev_head_lean
            + (self.horse_head_lean - self.horse_prev_head_lean) * partial_ticks)
            .clamp(0.0, 1.0)
    }

    /// Render-interpolated `EntityHorse.getRearingAmount(partialTicks)` in `0.0..=1.0`.
    #[inline]
    pub fn horse_rearing_amount(&self, partial_ticks: f32) -> f32 {
        (self.horse_prev_rearing_amount
            + (self.horse_rearing_amount - self.horse_prev_rearing_amount) * partial_ticks)
            .clamp(0.0, 1.0)
    }

    /// Previous-tick `EntityHorse.prevRearingAmount` used by `EntityHorse.updateRiderPosition()`
    /// (`EntityHorse.java:1357-1367`).
    #[inline]
    pub fn horse_prev_rearing_amount(&self) -> f32 {
        self.horse_prev_rearing_amount
    }

    /// Returns `true` while the horse is actively swishing its tail (`EntityHorse.field_110278_bp > 0`).
    #[inline]
    pub fn horse_tail_swishing(&self) -> bool {
        self.horse_tail_counter > 0
    }

    /// Render-interpolated `EntityHorse.getMouthOpennessAngle(partialTicks)` in `0.0..=1.0`.
    #[inline]
    pub fn horse_mouth_openness(&self, partial_ticks: f32) -> f32 {
        (self.horse_prev_mouth_openness
            + (self.horse_mouth_openness - self.horse_prev_mouth_openness) * partial_ticks)
            .clamp(0.0, 1.0)
    }

    /// Effective visual scale multiplier for the renderer:
    /// - Elder Guardian: `2.35` (`RenderGuardian.preRenderCallback`)
    /// - Slime / MagmaCube: `slime.size` (`1.0`, `2.0`, `4.0`, ...)
    /// - Small ArmorStand: `0.5`
    /// - Baby Ageable / Baby Zombie: `0.5`
    /// - Otherwise: `1.0`
    pub fn effective_scale(&self) -> f32 {
        match &self.mob_data {
            MobMetadata::Guardian(g) if g.is_elder() => 2.35,
            MobMetadata::Slime(slime) => slime.scale(),
            MobMetadata::ArmorStand(stand) if stand.is_small => 0.5,
            _ if self.is_baby => 0.5,
            _ => 1.0,
        }
    }

    /// Effective `(width, height)` hitbox dimensions accounting for baby scale (`0.5x`),
    /// Slime/MagmaCube size (`0.51000005 * size`), Wither Skeleton (`0.72 x 2.535`),
    /// Elder Guardian (`1.9975 x 1.9975`), and small/marker armor stands.
    /// Returns `None` if `kind` is not set.
    pub fn effective_dimensions(&self) -> Option<(f32, f32)> {
        let kind = self.kind.as_ref()?;
        match &self.mob_data {
            MobMetadata::Slime(slime) => {
                let s = slime.hitbox_size();
                Some((s, s))
            }
            MobMetadata::Skeleton(skeleton) if skeleton.is_wither() => Some((0.72, 2.535)),
            MobMetadata::Guardian(guardian) if guardian.is_elder() => Some((1.9975, 1.9975)),
            MobMetadata::ArmorStand(stand) => {
                // EntityArmorStand.java:49, 549: in 1.8.9 non-marker armor stands always keep
                // their full (0.5, 1.975) hitbox even when small (only marker shrinks to 0x0).
                if stand.is_marker {
                    Some((0.0, 0.0))
                } else {
                    Some(default_dimensions(kind))
                }
            }
            _ => {
                let (w, h) = default_dimensions(kind);
                if self.is_baby {
                    Some((w * 0.5, h * 0.5))
                } else {
                    Some((w, h))
                }
            }
        }
    }

    /// Custom name tag if present and non-empty.
    #[inline]
    pub fn custom_name(&self) -> Option<&str> {
        self.custom_name.as_deref()
    }

    /// Typed accessors for mob-specific metadata.
    #[inline]
    pub fn sheep(&self) -> Option<&SheepMetadata> {
        match &self.mob_data {
            MobMetadata::Sheep(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn creeper(&self) -> Option<&CreeperMetadata> {
        match &self.mob_data {
            MobMetadata::Creeper(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn slime(&self) -> Option<&SlimeMetadata> {
        match &self.mob_data {
            MobMetadata::Slime(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn villager(&self) -> Option<&VillagerMetadata> {
        match &self.mob_data {
            MobMetadata::Villager(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn wolf(&self) -> Option<&WolfMetadata> {
        match &self.mob_data {
            MobMetadata::Wolf(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn horse(&self) -> Option<&HorseMetadata> {
        match &self.mob_data {
            MobMetadata::Horse(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn enderman(&self) -> Option<&EndermanMetadata> {
        match &self.mob_data {
            MobMetadata::Enderman(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn armor_stand(&self) -> Option<&ArmorStandMetadata> {
        match &self.mob_data {
            MobMetadata::ArmorStand(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn zombie(&self) -> Option<&ZombieMetadata> {
        match &self.mob_data {
            MobMetadata::Zombie(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn skeleton(&self) -> Option<&SkeletonMetadata> {
        match &self.mob_data {
            MobMetadata::Skeleton(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn guardian(&self) -> Option<&GuardianMetadata> {
        match &self.mob_data {
            MobMetadata::Guardian(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn player(&self) -> Option<&PlayerMetadata> {
        match &self.mob_data {
            MobMetadata::Player(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn pig(&self) -> Option<&PigMetadata> {
        match &self.mob_data {
            MobMetadata::Pig(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn ocelot(&self) -> Option<&OcelotMetadata> {
        match &self.mob_data {
            MobMetadata::Ocelot(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn rabbit(&self) -> Option<&RabbitMetadata> {
        match &self.mob_data {
            MobMetadata::Rabbit(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn bat(&self) -> Option<&BatMetadata> {
        match &self.mob_data {
            MobMetadata::Bat(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn blaze(&self) -> Option<&BlazeMetadata> {
        match &self.mob_data {
            MobMetadata::Blaze(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn ghast(&self) -> Option<&GhastMetadata> {
        match &self.mob_data {
            MobMetadata::Ghast(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn spider(&self) -> Option<&SpiderMetadata> {
        match &self.mob_data {
            MobMetadata::Spider(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn witch(&self) -> Option<&WitchMetadata> {
        match &self.mob_data {
            MobMetadata::Witch(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn iron_golem(&self) -> Option<&IronGolemMetadata> {
        match &self.mob_data {
            MobMetadata::IronGolem(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn wither(&self) -> Option<&WitherMetadata> {
        match &self.mob_data {
            MobMetadata::Wither(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn arrow(&self) -> Option<&ArrowMetadata> {
        match &self.mob_data {
            MobMetadata::Arrow(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn wither_skull(&self) -> Option<&WitherSkullMetadata> {
        match &self.mob_data {
            MobMetadata::WitherSkull(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn boat(&self) -> Option<&BoatMetadata> {
        match &self.mob_data {
            MobMetadata::Boat(v) => Some(v),
            _ => None,
        }
    }

    #[inline]
    pub fn minecart(&self) -> Option<&MinecartMetadata> {
        match &self.mob_data {
            MobMetadata::Minecart(v) => Some(v),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// 2. Entity Equipment (`EntityEquipment`)
// ---------------------------------------------------------------------------

/// Exact Minecraft 1.8.9 `S04PacketEntityEquipment` 5-slot equipment array.
///
/// Slot layout (`EntityLivingBase.setCurrentItemOrArmor`):
/// - `0` = held item
/// - `1` = boots
/// - `2` = leggings
/// - `3` = chestplate
/// - `4` = helmet
/// Exact vanilla 1.8.9 glint check on an [`ItemStack`], pre-computed once on `S04` equipment update.
#[inline]
fn compute_stack_glint(stack: &ItemStack) -> bool {
    if matches!(stack.item_id, 384 | 387 | 399 | 403)
        || (stack.item_id == 322 && stack.damage > 0)
        || (stack.item_id == 373 && matches!(stack.damage & 0x0F, 1..=6 | 8..=14))
    {
        return true;
    }
    let Some(nbt) = stack.nbt.as_ref() else {
        return false;
    };
    if matches!(nbt.get("ench"), Some(NbtTag::List(_))) {
        return true;
    }
    if let Some(NbtTag::List(stored)) = nbt.get("StoredEnchantments") {
        for tag in stored {
            if let NbtTag::Compound(entry) = tag {
                let raw_id = entry.get("id").and_then(NbtTag::as_i16_lossy).unwrap_or(-1);
                if EnchantmentId::from_id(raw_id).is_some() {
                    return true;
                }
            }
        }
    }
    if stack.item_id == 373
        && let Some(NbtTag::List(list)) = nbt.get("CustomPotionEffects")
    {
        return !list.is_empty();
    }
    false
}

/// Exact vanilla 1.8.9 leather dye RGB (`display.color`), pre-computed once on `S04` equipment update.
#[inline]
fn compute_leather_dye_rgb(stack: &ItemStack) -> Option<u32> {
    if !matches!(stack.item_id, 298..=301) {
        return None;
    }
    stack
        .nbt
        .as_ref()
        .and_then(|n| n.get_compound("display"))
        .and_then(|d| d.get_int("color"))
        .map(|c| (c as u32) & 0x00FF_FFFF)
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EntityEquipment {
    pub slots: [Option<ItemStack>; 5],
    slot_glint: [bool; 5],
    slot_leather_dye: [Option<u32>; 5],
    pub(crate) rev: EntityRev,
}

impl EntityEquipment {
    pub const SLOT_HELD: usize = 0;
    pub const SLOT_BOOTS: usize = 1;
    pub const SLOT_LEGGINGS: usize = 2;
    pub const SLOT_CHESTPLATE: usize = 3;
    pub const SLOT_HELMET: usize = 4;

    /// Construct an empty equipment array.
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply a `S04PacketEntityEquipment` update (`slot` in `0..=4`).
    ///
    /// Returns `true` if `slot` was valid (`0..=4`), or `false` if out of range.
    pub fn set_slot(&mut self, slot: i16, item: Option<ItemStack>) -> bool {
        if !(0..5).contains(&slot) {
            return false;
        }
        let idx = slot as usize;
        let filtered = item.filter(|s| !s.is_empty());
        self.slot_glint[idx] = filtered.as_ref().is_some_and(compute_stack_glint);
        self.slot_leather_dye[idx] = filtered.as_ref().and_then(compute_leather_dye_rgb);
        self.slots[idx] = filtered;
        true
    }

    /// Pre-decoded vanilla enchantment glint flag for `slot` (`0..=4`), zero NBT lookup at render time.
    #[inline]
    pub fn slot_glint(&self, slot: usize) -> bool {
        self.slot_glint.get(slot).copied().unwrap_or(false)
    }

    /// Pre-decoded vanilla leather dye RGB for `slot` (`0..=4`), zero NBT lookup at render time.
    #[inline]
    pub fn slot_leather_dye(&self, slot: usize) -> Option<u32> {
        self.slot_leather_dye.get(slot).copied().flatten()
    }

    /// Per-entity monotonic equipment revision stamped by [`ExtendedEntityMap::set_equipment`].
    #[inline]
    pub fn rev(&self) -> u32 {
        self.rev.0
    }

    /// Look up any slot by index (`0..=4`).
    #[inline]
    pub fn get_slot(&self, slot: usize) -> Option<&ItemStack> {
        self.slots.get(slot).and_then(Option::as_ref)
    }

    /// Held item (slot `0`).
    #[inline]
    pub fn held_item(&self) -> Option<&ItemStack> {
        self.slots[Self::SLOT_HELD].as_ref()
    }

    /// Boots (slot `1`).
    #[inline]
    pub fn boots(&self) -> Option<&ItemStack> {
        self.slots[Self::SLOT_BOOTS].as_ref()
    }

    /// Leggings (slot `2`).
    #[inline]
    pub fn leggings(&self) -> Option<&ItemStack> {
        self.slots[Self::SLOT_LEGGINGS].as_ref()
    }

    /// Chestplate (slot `3`).
    #[inline]
    pub fn chestplate(&self) -> Option<&ItemStack> {
        self.slots[Self::SLOT_CHESTPLATE].as_ref()
    }

    /// Helmet (slot `4`).
    #[inline]
    pub fn helmet(&self) -> Option<&ItemStack> {
        self.slots[Self::SLOT_HELMET].as_ref()
    }

    /// Return the 4 armor slots in exact vanilla 1.8.9 order: `[boots, leggings, chestplate, helmet]`.
    #[inline]
    pub fn armor_slots(&self) -> [Option<&ItemStack>; 4] {
        [
            self.slots[Self::SLOT_BOOTS].as_ref(),
            self.slots[Self::SLOT_LEGGINGS].as_ref(),
            self.slots[Self::SLOT_CHESTPLATE].as_ref(),
            self.slots[Self::SLOT_HELMET].as_ref(),
        ]
    }

    /// Returns `true` if all 5 equipment slots are empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    /// Clear all 5 equipment slots.
    #[inline]
    pub fn clear(&mut self) {
        self.slots = Default::default();
    }
}

// ---------------------------------------------------------------------------
// 3. Entity Status (`EntityStatusEvent`) & Attachments (`RidingTracker`)
// ---------------------------------------------------------------------------

/// Decoded Minecraft 1.8.9 `S19PacketEntityStatus` (`0x1A`) status code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntityStatusEvent {
    /// `1`: Rabbit jump animation (`EntityRabbit.handleStatusUpdate(1)`).
    RabbitJump,
    /// `2`: Living entity hurt animation + hurt sound.
    Hurt,
    /// `3`: Living entity death animation + death sound.
    Death,
    /// `4`: Iron Golem attack arm-swing animation.
    IronGolemAttack,
    /// `6`: Tame failure smoke particles (`EntityTameable` / `EntityHorse`).
    TameFailSmoke,
    /// `7`: Tame success heart particles (`EntityTameable` / `EntityHorse`).
    TameSuccessHearts,
    /// `8`: Wolf shaking water off after swimming.
    WolfShakeWater,
    /// `9`: Player finished consuming/using item.
    ItemUseFinished,
    /// `10`: Sheep eating grass animation (or Minecart TNT fuse).
    SheepEatGrass,
    /// `11`: Iron Golem holding out poppy/rose (`EntityIronGolem.handleStatusUpdate(11)`).
    IronGolemRose,
    /// `12`: Villager mating hearts (`EntityVillager.handleStatusUpdate(12)`).
    VillagerHearts,
    /// `13`: Villager angry particles (`EntityVillager.handleStatusUpdate(13)`).
    VillagerAngry,
    /// `14`: Villager happy particles (`EntityVillager.handleStatusUpdate(14)`).
    VillagerHappy,
    /// `15`: Witch magic spell particles (`EntityWitch.handleStatusUpdate(15)`).
    WitchMagic,
    /// `16`: Zombie villager cure sound (`EntityZombie.handleStatusUpdate(16)`).
    ZombieCure,
    /// `17`: Firework rocket explosion burst (`EntityFireworkRocket.handleStatusUpdate(17)`).
    FireworkExplode,
    /// `18`: Animal breeding / love-mode heart particles.
    BreedHearts,
    /// `19`: Squid rotation reset (`EntitySquid.handleStatusUpdate(19)`).
    SquidResetRotation,
    /// `20`: Mob spawn / explosion smoke particles.
    ExplosionSmoke,
    /// `21`: Guardian attack sound (`EntityGuardian.handleStatusUpdate(21)`).
    GuardianAttackSound,
    /// `22`: Enable reduced F3 debug info (`EntityPlayerSP.handleStatusUpdate(22)`).
    ReducedDebugOn,
    /// `23`: Disable reduced F3 debug info (`EntityPlayerSP.handleStatusUpdate(23)`).
    ReducedDebugOff,
    /// `24..=28`: Client op permission level `0..=4` (`EntityPlayerSP.handleStatusUpdate(24..=28)`).
    OpLevel(u8),
    /// Any other vanilla or server-specific status code.
    Unknown(u8),
}

impl EntityStatusEvent {
    /// Decode the signed byte from `S19PacketEntityStatus` (`0x1A`).
    #[inline]
    pub const fn from_status_byte(status: i8) -> Self {
        match status as u8 {
            1 => Self::RabbitJump,
            2 => Self::Hurt,
            3 => Self::Death,
            4 => Self::IronGolemAttack,
            6 => Self::TameFailSmoke,
            7 => Self::TameSuccessHearts,
            8 => Self::WolfShakeWater,
            9 => Self::ItemUseFinished,
            10 => Self::SheepEatGrass,
            11 => Self::IronGolemRose,
            12 => Self::VillagerHearts,
            13 => Self::VillagerAngry,
            14 => Self::VillagerHappy,
            15 => Self::WitchMagic,
            16 => Self::ZombieCure,
            17 => Self::FireworkExplode,
            18 => Self::BreedHearts,
            19 => Self::SquidResetRotation,
            20 => Self::ExplosionSmoke,
            21 => Self::GuardianAttackSound,
            22 => Self::ReducedDebugOn,
            23 => Self::ReducedDebugOff,
            code @ 24..=28 => Self::OpLevel(code - 24),
            other => Self::Unknown(other),
        }
    }

    /// Convert back to the wire status byte.
    #[inline]
    pub const fn to_status_byte(self) -> u8 {
        match self {
            Self::RabbitJump => 1,
            Self::Hurt => 2,
            Self::Death => 3,
            Self::IronGolemAttack => 4,
            Self::TameFailSmoke => 6,
            Self::TameSuccessHearts => 7,
            Self::WolfShakeWater => 8,
            Self::ItemUseFinished => 9,
            Self::SheepEatGrass => 10,
            Self::IronGolemRose => 11,
            Self::VillagerHearts => 12,
            Self::VillagerAngry => 13,
            Self::VillagerHappy => 14,
            Self::WitchMagic => 15,
            Self::ZombieCure => 16,
            Self::FireworkExplode => 17,
            Self::BreedHearts => 18,
            Self::SquidResetRotation => 19,
            Self::ExplosionSmoke => 20,
            Self::GuardianAttackSound => 21,
            Self::ReducedDebugOn => 22,
            Self::ReducedDebugOff => 23,
            Self::OpLevel(lvl) => {
                if lvl <= 4 {
                    24 + lvl
                } else {
                    28
                }
            }
            Self::Unknown(code) => code,
        }
    }
}

/// Tracks `S1BPacketEntityAttach` (`0x1B`) riding (vehicle mount) and leash holder relationships.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RidingTracker {
    /// Map of `rider_entity_id -> vehicle_entity_id`.
    riding: FastIntMap<i32, i32>,
    /// Map of `leashed_entity_id -> leash_holder_entity_id`.
    leashed_to: FastIntMap<i32, i32>,
}

impl RidingTracker {
    /// Create an empty attachment tracker.
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply a `S1BPacketEntityAttach` packet (`0x1B`).
    ///
    /// Matches vanilla `NetHandlerPlayClient.handleEntityAttach`:
    /// - When `leash == false`: attaches `entity_id` as rider of `vehicle_id`, or dismounts if `vehicle_id < 0`.
    /// - When `leash == true`: attaches `entity_id`'s leash to `vehicle_id`, or unleashes if `vehicle_id < 0`.
    pub fn apply_attach(&mut self, entity_id: i32, vehicle_id: i32, leash: bool) {
        if leash {
            if vehicle_id < 0 {
                self.leashed_to.remove(&entity_id);
            } else {
                self.leashed_to.insert(entity_id, vehicle_id);
            }
        } else if vehicle_id < 0 {
            self.riding.remove(&entity_id);
        } else {
            self.riding.insert(entity_id, vehicle_id);
        }
    }

    /// Return the vehicle entity ID that `entity_id` is currently riding, if any.
    #[inline]
    pub fn vehicle_of(&self, entity_id: i32) -> Option<i32> {
        if self.riding.is_empty() {
            return None;
        }
        self.riding.get(&entity_id).copied()
    }

    /// Return the rider currently mounted on `vehicle_id` (in 1.8.9 vehicles hold a single rider).
    pub fn rider_of(&self, vehicle_id: i32) -> Option<i32> {
        if self.riding.is_empty() {
            return None;
        }
        self.riding
            .iter()
            .find_map(|(&rider, &veh)| (veh == vehicle_id).then_some(rider))
    }

    /// Return all riders mounted on `vehicle_id` (sorted for deterministic iteration).
    pub fn passengers_of(&self, vehicle_id: i32) -> Vec<i32> {
        if self.riding.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<i32> = self
            .riding
            .iter()
            .filter_map(|(&rider, &veh)| (veh == vehicle_id).then_some(rider))
            .collect();
        out.sort_unstable();
        out
    }

    /// Return the leash holder entity ID for `entity_id`, if leashed.
    #[inline]
    pub fn leash_holder_of(&self, entity_id: i32) -> Option<i32> {
        if self.leashed_to.is_empty() {
            return None;
        }
        self.leashed_to.get(&entity_id).copied()
    }

    /// Return all entities currently leashed to `holder_id` (sorted for deterministic iteration).
    pub fn leashed_entities_of(&self, holder_id: i32) -> Vec<i32> {
        if self.leashed_to.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<i32> = self
            .leashed_to
            .iter()
            .filter_map(|(&entity, &holder)| (holder == holder_id).then_some(entity))
            .collect();
        out.sort_unstable();
        out
    }

    /// Returns `true` if `entity_id` is currently riding a vehicle.
    #[inline]
    pub fn is_riding(&self, entity_id: i32) -> bool {
        !self.riding.is_empty() && self.riding.contains_key(&entity_id)
    }

    /// Returns `true` if `entity_id` is currently attached to a leash holder.
    #[inline]
    pub fn is_leashed(&self, entity_id: i32) -> bool {
        !self.leashed_to.is_empty() && self.leashed_to.contains_key(&entity_id)
    }

    /// Remove all riding and leash links involving `entity_id` (as rider, vehicle, leashed mob,
    /// or leash holder), called on `S13PacketDestroyEntities`.
    pub fn remove_entity(&mut self, entity_id: i32) {
        self.riding.remove(&entity_id);
        self.riding.retain(|_, &mut veh| veh != entity_id);
        self.leashed_to.remove(&entity_id);
        self.leashed_to.retain(|_, &mut holder| holder != entity_id);
    }

    /// Clear all riding and leash links (e.g. on respawn or disconnect).
    #[inline]
    pub fn clear(&mut self) {
        self.riding.clear();
        self.leashed_to.clear();
    }

    /// Number of active riding links.
    #[inline]
    pub fn riding_count(&self) -> usize {
        self.riding.len()
    }

    /// Number of active leash links.
    #[inline]
    pub fn leash_count(&self) -> usize {
        self.leashed_to.len()
    }
}

// ---------------------------------------------------------------------------
// 4. Unified `ExtendedEntityMap`
// ---------------------------------------------------------------------------

/// Compact 8-byte L1/L2-resident dropped-item summary stored alongside `ExtendedEntityMap::states`
/// so rendering 1,750+ dropped items touches only `~48 KB` instead of probing `~1.9 MB` of full
/// `EntityExtendedState` entries!
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DroppedItemFast {
    pub item_id: i16,
    pub damage: i16,
    pub count: u8,
    pub has_glint: bool,
    pub has_visual_nbt: bool,
}

const DROPPED_FAST_DENSE_WINDOW: usize = 8192;

/// Unified client-side container storing per-entity [`EntityExtendedState`],
/// [`EntityEquipment`], and [`RidingTracker`] links with renderer-ready getters.
#[derive(Debug, Clone)]
pub struct ExtendedEntityMap {
    states: FastIntMap<i32, EntityExtendedState>,
    /// 512-byte (4,096-bit) L1-resident exact-presence Bloom filter for `states`:
    /// rejects entities without extended metadata in 1 cycle with zero HashMap probe!
    states_bloom: [u64; 64],
    /// Flat 8-byte/entry L1-resident table for dense entity-ID clusters `[base, base + 8192)`
    /// (zero hashing / zero HashMap probing on 1,750-item TNT craters!).
    dropped_fast_base: i32,
    dropped_fast_dense_count: usize,
    dropped_fast_dense: Vec<Option<DroppedItemFast>>,
    /// Overflow map for outlier entity IDs outside `[dropped_fast_base, +8192)`.
    dropped_items_fast: FastIntMap<i32, DroppedItemFast>,
    equipment: FastIntMap<i32, EntityEquipment>,
    /// 512-byte (4,096-bit) L1-resident exact-presence Bloom filter for `equipment`:
    /// rejects 97%+ of unequipped hub hologram ArmorStands & mobs in 1 cycle with zero HashMap probe!
    equipment_bloom: [u64; 64],
    riding: RidingTracker,
    small_armor_stand_count: u32,
    metadata_version: u64,
    equipment_version: u64,
    next_entity_rev: u32,
}

impl Default for ExtendedEntityMap {
    fn default() -> Self {
        Self {
            states: FastIntMap::default(),
            states_bloom: [0u64; 64],
            dropped_fast_base: 0,
            dropped_fast_dense_count: 0,
            dropped_fast_dense: Vec::new(),
            dropped_items_fast: FastIntMap::default(),
            equipment: FastIntMap::default(),
            equipment_bloom: [0u64; 64],
            riding: RidingTracker::default(),
            small_armor_stand_count: 0,
            metadata_version: 0,
            equipment_version: 0,
            next_entity_rev: 1,
        }
    }
}

impl ExtendedEntityMap {
    /// Create an empty `ExtendedEntityMap`.
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of entities with extended state entries.
    #[inline]
    pub fn len(&self) -> usize {
        self.states.len()
    }

    /// Returns `true` if no entity states, equipment, or attachment links are tracked.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
            && self.equipment.is_empty()
            && self.riding.riding_count() == 0
            && self.riding.leash_count() == 0
    }

    /// Clear all state, equipment, and attachment links (e.g. on dimension change / respawn).
    pub fn clear(&mut self) {
        self.states.clear();
        self.states_bloom = [0u64; 64];
        self.dropped_fast_base = 0;
        self.dropped_fast_dense_count = 0;
        self.dropped_fast_dense.clear();
        self.dropped_items_fast.clear();
        self.equipment.clear();
        self.equipment_bloom = [0u64; 64];
        self.riding.clear();
        self.small_armor_stand_count = 0;
        self.metadata_version = self.metadata_version.wrapping_add(1);
        self.equipment_version = self.equipment_version.wrapping_add(1);
    }

    /// Monotonic counter incremented on every extended metadata mutation (`S1C`, spawn, destroy, clear)
    /// so retained nametag caches can skip per-ArmorStand / ItemFrame extended-state lookups in O(1).
    #[inline]
    pub fn metadata_version(&self) -> u64 {
        self.metadata_version
    }

    /// Monotonic counter incremented on every `S04` equipment mutation, destroy, or clear so
    /// stationary ArmorStand/Player/Mob GPU instance caches can validate in O(1).
    #[inline]
    pub fn equipment_version(&self) -> u64 {
        self.equipment_version
    }

    #[inline]
    fn bump_entity_rev(&mut self) -> EntityRev {
        self.next_entity_rev = self.next_entity_rev.wrapping_add(1).max(1);
        EntityRev(self.next_entity_rev)
    }

    /// O(1) Bloom-guarded per-entity metadata revision (`0` when entity has no extended state).
    #[inline]
    pub fn entity_meta_rev(&self, entity_id: i32) -> u32 {
        self.state(entity_id).map_or(0, EntityExtendedState::rev)
    }

    /// O(1) Bloom-guarded per-entity equipment revision (`0` when entity has no equipment).
    #[inline]
    pub fn entity_equip_rev(&self, entity_id: i32) -> u32 {
        self.equipment(entity_id).map_or(0, EntityEquipment::rev)
    }

    #[inline]
    fn rebuild_equipment_bloom(&mut self) {
        self.equipment_bloom = [0u64; 64];
        for &id in self.equipment.keys() {
            let idx = (id as u32) & 4095;
            self.equipment_bloom[(idx >> 6) as usize] |= 1u64 << (idx & 63);
        }
    }

    #[inline]
    fn rebuild_states_bloom(&mut self) {
        self.states_bloom = [0u64; 64];
        for &id in self.states.keys() {
            let idx = (id as u32) & 4095;
            self.states_bloom[(idx >> 6) as usize] |= 1u64 << (idx & 63);
        }
    }

    #[inline]
    fn mark_state_bloom(&mut self, entity_id: i32) {
        let idx = (entity_id as u32) & 4095;
        self.states_bloom[(idx >> 6) as usize] |= 1u64 << (idx & 63);
    }

    #[inline]
    fn remove_dropped_item_fast(&mut self, entity_id: i32) {
        let off = entity_id.wrapping_sub(self.dropped_fast_base) as u32 as usize;
        if off < self.dropped_fast_dense.len()
            && self.dropped_fast_dense[off].take().is_some()
        {
            self.dropped_fast_dense_count = self.dropped_fast_dense_count.saturating_sub(1);
            if self.dropped_fast_dense_count == 0 {
                self.dropped_fast_dense.clear();
            }
        }
        if !self.dropped_items_fast.is_empty() {
            self.dropped_items_fast.remove(&entity_id);
        }
    }

    #[inline]
    fn set_dropped_item_fast_entry(&mut self, entity_id: i32, fast: Option<DroppedItemFast>) {
        let Some(df) = fast else {
            self.remove_dropped_item_fast(entity_id);
            return;
        };
        if self.dropped_fast_dense_count == 0 {
            self.dropped_fast_dense.clear();
            self.dropped_fast_base = entity_id;
        }
        let off = entity_id.wrapping_sub(self.dropped_fast_base) as u32 as usize;
        if off < DROPPED_FAST_DENSE_WINDOW {
            if off >= self.dropped_fast_dense.len() {
                self.dropped_fast_dense.resize(off + 1, None);
            }
            if self.dropped_fast_dense[off].replace(df).is_none() {
                self.dropped_fast_dense_count += 1;
            }
            if !self.dropped_items_fast.is_empty() {
                self.dropped_items_fast.remove(&entity_id);
            }
        } else {
            self.dropped_items_fast.insert(entity_id, df);
        }
    }

    #[inline]
    fn extract_dropped_item_fast(state: &EntityExtendedState) -> Option<DroppedItemFast> {
        let st = state.dropped_item.as_ref()?;
        let has_visual_nbt = st.nbt.is_some()
            && matches!(st.item_id, 298..=301 | 373 | 397 | 401 | 402 | 425);
        Some(DroppedItemFast {
            item_id: st.item_id,
            damage: st.damage,
            count: st.count.max(1),
            has_glint: state.dropped_item_glint,
            has_visual_nbt,
        })
    }

    #[inline]
    fn is_state_small_armor_stand(state: &EntityExtendedState) -> bool {
        state.armor_stand().is_some_and(|st| st.is_small)
    }

    /// Returns `true` if at least one tracked ArmorStand currently has `is_small == true`.
    ///
    /// Allows O(1) bypass of `state(entity_id)` lookups across hundreds of lobby hologram
    /// ArmorStands when no small ArmorStands exist in the world.
    #[inline]
    pub fn has_small_armor_stands(&self) -> bool {
        self.small_armor_stand_count > 0
    }

    /// Register (or reset) an entity with its [`EntityKind`] on spawn
    /// (`S0C`, `S0E`, `S0F`, `S11`), initializing vanilla mob defaults.
    pub fn register_entity(&mut self, entity_id: i32, kind: EntityKind) -> &mut EntityExtendedState {
        let rev = self.bump_entity_rev();
        let mut state = EntityExtendedState::for_kind(kind);
        state.rev = rev;
        state.horse_rng = java_lcg_seed(1i64 + i64::from(entity_id));
        self.remove_dropped_item_fast(entity_id);
        if let Some(prev) = self.states.insert(entity_id, state)
            && Self::is_state_small_armor_stand(&prev)
        {
            self.small_armor_stand_count = self.small_armor_stand_count.saturating_sub(1);
        }
        self.mark_state_bloom(entity_id);
        self.metadata_version = self.metadata_version.wrapping_add(1);
        self.states.get_mut(&entity_id).expect("just inserted")
    }

    /// Remove all extended state, equipment, and riding/leash references for destroyed entities
    /// (`S13PacketDestroyEntities`).
    pub fn destroy_entities(&mut self, ids: &[i32]) {
        let mut equip_removed = false;
        let mut state_removed = false;
        for &id in ids {
            if let Some(prev) = self.states.remove(&id) {
                state_removed = true;
                if Self::is_state_small_armor_stand(&prev) {
                    self.small_armor_stand_count = self.small_armor_stand_count.saturating_sub(1);
                }
            }
            self.remove_dropped_item_fast(id);
            if self.equipment.remove(&id).is_some() {
                equip_removed = true;
            }
            self.riding.remove_entity(id);
        }
        if equip_removed {
            self.rebuild_equipment_bloom();
            self.equipment_version = self.equipment_version.wrapping_add(1);
        }
        if state_removed {
            self.rebuild_states_bloom();
            self.metadata_version = self.metadata_version.wrapping_add(1);
        }
    }

    /// Apply a batch of `S1CPacketEntityMetadata` entries to `entity_id`.
    ///
    /// Creates a default [`EntityExtendedState`] if `entity_id` was not previously registered.
    pub fn apply_metadata(&mut self, entity_id: i32, entries: &[MetadataEntry]) {
        let rev = self.bump_entity_rev();
        let fast = {
            let state = self.states.entry(entity_id).or_default();
            state.rev = rev;
            let was_small = Self::is_state_small_armor_stand(state);
            state.apply_metadata(entries);
            let now_small = Self::is_state_small_armor_stand(state);
            if now_small != was_small {
                if now_small {
                    self.small_armor_stand_count = self.small_armor_stand_count.saturating_add(1);
                } else {
                    self.small_armor_stand_count = self.small_armor_stand_count.saturating_sub(1);
                }
            }
            Self::extract_dropped_item_fast(state)
        };
        self.mark_state_bloom(entity_id);
        self.metadata_version = self.metadata_version.wrapping_add(1);
        self.set_dropped_item_fast_entry(entity_id, fast);
    }

    /// Apply a batch of `S1CPacketEntityMetadata` entries with an explicit [`EntityKind`].
    pub fn apply_metadata_with_kind(
        &mut self,
        entity_id: i32,
        kind: &EntityKind,
        entries: &[MetadataEntry],
    ) {
        let rev = self.bump_entity_rev();
        let fast_opt = {
            let state = self.states.entry(entity_id).or_insert_with(|| {
                let mut s = EntityExtendedState::for_kind(kind.clone());
                s.horse_rng = java_lcg_seed(1i64 + i64::from(entity_id));
                s
            });
            state.rev = rev;
            let was_small = Self::is_state_small_armor_stand(state);
            state.apply_metadata_for_kind(kind, entries);
            let now_small = Self::is_state_small_armor_stand(state);
            if now_small != was_small {
                if now_small {
                    self.small_armor_stand_count = self.small_armor_stand_count.saturating_add(1);
                } else {
                    self.small_armor_stand_count = self.small_armor_stand_count.saturating_sub(1);
                }
            }
            matches!(kind, EntityKind::Item).then(|| Self::extract_dropped_item_fast(state))
        };
        self.mark_state_bloom(entity_id);
        self.metadata_version = self.metadata_version.wrapping_add(1);
        if let Some(fast) = fast_opt {
            self.set_dropped_item_fast_entry(entity_id, fast);
        }
    }

    /// Apply a `S04PacketEntityEquipment` update (`slot` in `0..=4`).
    ///
    /// Returns `false` if `slot` is outside `0..=4`.
    pub fn set_equipment(&mut self, entity_id: i32, slot: i16, item: Option<ItemStack>) -> bool {
        if !(0..5).contains(&slot) {
            return false;
        }
        let rev = self.bump_entity_rev();
        let equip = self.equipment.entry(entity_id).or_default();
        equip.rev = rev;
        let ok = equip.set_slot(slot, item);
        if equip.is_empty() {
            self.equipment.remove(&entity_id);
            self.rebuild_equipment_bloom();
        } else {
            let idx = (entity_id as u32) & 4095;
            self.equipment_bloom[(idx >> 6) as usize] |= 1u64 << (idx & 63);
        }
        self.equipment_version = self.equipment_version.wrapping_add(1);
        ok
    }

    /// Decode and apply a `S19PacketEntityStatus` packet, returning the decoded [`EntityStatusEvent`]
    /// for downstream particle and sound systems.
    pub fn apply_status(&mut self, entity_id: i32, status: i8) -> EntityStatusEvent {
        let event = EntityStatusEvent::from_status_byte(status);
        let rev = self.bump_entity_rev();
        let state = self.states.entry(entity_id).or_default();
        state.rev = rev;
        state.apply_status_event(event);
        self.mark_state_bloom(entity_id);
        event
    }

    /// Apply a `S1BPacketEntityAttach` packet (`leash = false` for riding, `leash = true` for lead).
    #[inline]
    pub fn apply_attach(&mut self, entity_id: i32, vehicle_id: i32, leash: bool) {
        self.riding.apply_attach(entity_id, vehicle_id, leash);
    }

    /// Advance all tracked entities' status animation timers by one 20 Hz tick.
    pub fn tick_all(&mut self) {
        for state in self.states.values_mut() {
            state.tick();
        }
    }

    // --- Direct state / sub-structure lookups ---

    #[inline]
    pub fn state(&self, entity_id: i32) -> Option<&EntityExtendedState> {
        let idx = (entity_id as u32) & 4095;
        if (self.states_bloom[(idx >> 6) as usize] & (1u64 << (idx & 63))) == 0 {
            return None;
        }
        self.states.get(&entity_id)
    }

    #[inline]
    pub fn state_mut(&mut self, entity_id: i32) -> Option<&mut EntityExtendedState> {
        let idx = (entity_id as u32) & 4095;
        if (self.states_bloom[(idx >> 6) as usize] & (1u64 << (idx & 63))) == 0 {
            return None;
        }
        let rev = self.bump_entity_rev();
        let state = self.states.get_mut(&entity_id)?;
        state.rev = rev;
        Some(state)
    }

    #[inline]
    pub fn equipment(&self, entity_id: i32) -> Option<&EntityEquipment> {
        let idx = (entity_id as u32) & 4095;
        if (self.equipment_bloom[(idx >> 6) as usize] & (1u64 << (idx & 63))) == 0 {
            return None;
        }
        self.equipment.get(&entity_id)
    }

    #[inline]
    pub fn riding(&self) -> &RidingTracker {
        &self.riding
    }

    // --- Clean renderer-facing getters ---

    /// Effective visual scale for `entity_id` (`0.5` for babies & small armor stands,
    /// `slime_size` for slimes & magma cubes, `1.0` otherwise).
    #[inline]
    pub fn effective_scale(&self, entity_id: i32) -> f32 {
        self.states
            .get(&entity_id)
            .map(EntityExtendedState::effective_scale)
            .unwrap_or(1.0)
    }

    /// Effective `(width, height)` hitbox dimensions for `entity_id`, accounting for baby `0.5x`,
    /// Slime/MagmaCube `0.51000005 * size`, Wither Skeleton, Elder Guardian, and small/marker ArmorStand.
    #[inline]
    pub fn effective_dimensions(&self, entity_id: i32) -> Option<(f32, f32)> {
        self.states
            .get(&entity_id)
            .and_then(EntityExtendedState::effective_dimensions)
    }

    /// Custom name tag for `entity_id`, if set and non-empty.
    #[inline]
    pub fn custom_name(&self, entity_id: i32) -> Option<&str> {
        self.states
            .get(&entity_id)
            .and_then(EntityExtendedState::custom_name)
    }

    /// Returns `true` if `entity_id`'s name tag should always render.
    #[inline]
    pub fn always_show_name_tag(&self, entity_id: i32) -> bool {
        self.states
            .get(&entity_id)
            .is_some_and(|s| s.always_show_name_tag)
    }

    /// Held item (`S04PacketEntityEquipment` slot `0`) for `entity_id`.
    #[inline]
    pub fn held_item(&self, entity_id: i32) -> Option<&ItemStack> {
        self.equipment
            .get(&entity_id)
            .and_then(EntityEquipment::held_item)
    }

    /// Armor slots `[boots, leggings, chestplate, helmet]` (`S04` slots `1..=4`) for `entity_id`.
    #[inline]
    pub fn armor_slots(&self, entity_id: i32) -> [Option<&ItemStack>; 4] {
        self.equipment
            .get(&entity_id)
            .map(EntityEquipment::armor_slots)
            .unwrap_or([None, None, None, None])
    }

    /// Returns `true` if `entity_id` has the `DataWatcher` invisible flag (`0x20`) set.
    #[inline]
    pub fn is_invisible(&self, entity_id: i32) -> bool {
        self.states.get(&entity_id).is_some_and(|s| s.invisible)
    }

    /// Returns `true` if `entity_id` has the `DataWatcher` on-fire flag (`0x01`) set.
    #[inline]
    pub fn is_on_fire(&self, entity_id: i32) -> bool {
        self.states.get(&entity_id).is_some_and(|s| s.on_fire)
    }

    /// Returns `true` if `entity_id` has the `DataWatcher` sneaking flag (`0x02`) set.
    #[inline]
    pub fn is_sneaking(&self, entity_id: i32) -> bool {
        self.states.get(&entity_id).is_some_and(|s| s.sneaking)
    }

    /// Returns `true` if `entity_id` has the `DataWatcher` sprinting flag (`0x08`) set.
    #[inline]
    pub fn is_sprinting(&self, entity_id: i32) -> bool {
        self.states.get(&entity_id).is_some_and(|s| s.sprinting)
    }

    /// Returns `true` if `entity_id` has the `DataWatcher` using-item flag (`0x10`) set.
    #[inline]
    pub fn is_using_item(&self, entity_id: i32) -> bool {
        self.states.get(&entity_id).is_some_and(|s| s.using_item)
    }

    /// O(1) L1-resident dropped-item summary lookup (`8` bytes/entry flat dense slab for
    /// clustered entity IDs, seamlessly falling back to `dropped_items_fast` for outlier IDs!).
    #[inline]
    pub fn dropped_item_fast(&self, entity_id: i32) -> Option<DroppedItemFast> {
        let off = entity_id.wrapping_sub(self.dropped_fast_base) as u32 as usize;
        if off < self.dropped_fast_dense.len()
            && let Some(df) = self.dropped_fast_dense[off]
        {
            return Some(df);
        }
        if self.dropped_items_fast.is_empty() {
            return None;
        }
        self.dropped_items_fast.get(&entity_id).copied()
    }

    /// Dropped `ItemStack` for an `EntityItem` (`DataWatcher` index `10`).
    #[inline]
    pub fn dropped_item(&self, entity_id: i32) -> Option<&ItemStack> {
        self.states
            .get(&entity_id)
            .and_then(|s| s.dropped_item.as_ref())
    }

    /// Displayed `ItemStack` inside an `EntityItemFrame` (`Object(71)`, `DataWatcher` index `8`).
    #[inline]
    pub fn item_frame_item(&self, entity_id: i32) -> Option<&ItemStack> {
        self.states
            .get(&entity_id)
            .and_then(|s| s.item_frame_item.as_ref())
    }

    /// Item rotation `0..=7` inside an `EntityItemFrame` (`Object(71)`, `DataWatcher` index `9`).
    #[inline]
    pub fn item_frame_rotation(&self, entity_id: i32) -> u8 {
        self.states
            .get(&entity_id)
            .map(|s| s.item_frame_rotation)
            .unwrap_or(0)
    }

    /// Health integer of an `EntityEnderCrystal` (`Object(51)`, `DataWatcher` index `8`).
    #[inline]
    pub fn ender_crystal_health(&self, entity_id: i32) -> Option<i32> {
        self.states
            .get(&entity_id)
            .map(|s| s.ender_crystal_health)
    }

    /// Firework `ItemStack` payload of an `EntityFireworkRocket` (`Object(76)`, `DataWatcher` index `8`).
    #[inline]
    pub fn firework_item(&self, entity_id: i32) -> Option<&ItemStack> {
        self.states
            .get(&entity_id)
            .and_then(|s| s.firework_item.as_ref())
    }

    /// Vehicle entity ID that `entity_id` is currently riding, if any.
    #[inline]
    pub fn vehicle_of(&self, entity_id: i32) -> Option<i32> {
        self.riding.vehicle_of(entity_id)
    }

    /// Leash holder entity ID for `entity_id`, if leashed.
    #[inline]
    pub fn leash_holder_of(&self, entity_id: i32) -> Option<i32> {
        self.riding.leash_holder_of(entity_id)
    }

    /// Synced health value for `entity_id`, if tracked.
    #[inline]
    pub fn health(&self, entity_id: i32) -> Option<f32> {
        self.states.get(&entity_id).map(|s| s.health)
    }

    /// Active potion swirl color (`0x00RRGGBB`, `0` if none).
    #[inline]
    pub fn potion_effect_color(&self, entity_id: i32) -> u32 {
        self.states
            .get(&entity_id)
            .map(|s| s.potion_effect_color)
            .unwrap_or(0)
    }

    /// Number of arrows stuck in `entity_id`'s model.
    #[inline]
    pub fn stuck_arrow_count(&self, entity_id: i32) -> u8 {
        self.states
            .get(&entity_id)
            .map(|s| s.stuck_arrow_count)
            .unwrap_or(0)
    }

    /// Decoded `EntityHorse` metadata (`DW 16/19/20/21/22`) for `entity_id`, if it is a horse.
    #[inline]
    pub fn horse(&self, entity_id: i32) -> Option<&HorseMetadata> {
        self.states
            .get(&entity_id)
            .and_then(EntityExtendedState::horse)
    }

    /// Propagate decoded `DataWatcher` flags (`burning`, `invisible`, `sneaking`, `sprinting`,
    /// `using_item`, `custom_name`, `custom_name_visible`, `is_baby`), synced held item ID,
    /// and resized `(width, height)` hitboxes (baby `0.5x`, Slime/MagmaCube `0.51000005 * size`,
    /// small/marker ArmorStand, Wither Skeleton, Elder Guardian) onto every matching
    /// [`crate::TrackedEntity`] in `store`.
    pub fn sync_to_entity_store(&self, store: &mut crate::EntityStore) {
        for (&id, entity) in store.iter_mut() {
            entity.is_ridden = self.riding.rider_of(id).is_some();
            if let Some(state) = self.states.get(&id) {
                entity.burning = state.on_fire;
                entity.sneaking = state.sneaking;
                entity.sprinting = state.sprinting;
                entity.using_item = state.using_item;
                entity.invisible = state.invisible;
                entity.custom_name = state.custom_name.clone();
                entity.custom_name_visible = state.always_show_name_tag;
                entity.is_baby = state.is_baby;
                entity.is_dead = state.dead;
                if let Some(dragon) = &mut entity.dragon {
                    dragon.no_ai = state.no_ai;
                }
                if let MobMetadata::WitherSkull(ws) = &state.mob_data {
                    entity.wither_skull_invulnerable = ws.invulnerable;
                }

                let dims = state.effective_dimensions().unwrap_or_else(|| {
                    match &state.mob_data {
                        MobMetadata::Slime(slime) => {
                            let s = slime.hitbox_size();
                            (s, s)
                        }
                        MobMetadata::Skeleton(skeleton) if skeleton.is_wither() => (0.72, 2.535),
                        MobMetadata::Guardian(guardian) if guardian.is_elder() => (1.9975, 1.9975),
                        MobMetadata::ArmorStand(stand) => {
                            if stand.is_marker {
                                (0.0, 0.0)
                            } else {
                                default_dimensions(&entity.kind)
                            }
                        }
                        _ => {
                            let (w, h) = default_dimensions(&entity.kind);
                            if state.is_baby {
                                (w * 0.5, h * 0.5)
                            } else {
                                (w, h)
                            }
                        }
                    }
                });
                entity.set_size(dims.0, dims.1);
            }

            if let Some(equip) = self.equipment.get(&id) {
                entity.held_item_id = equip.held_item().map(|s| s.item_id).unwrap_or(0);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_base_entity_and_living_metadata() {
        let mut map = ExtendedEntityMap::new();
        map.register_entity(
            10,
            EntityKind::Player {
                uuid: [1u8; 16],
                name: "Technoblade".into(),
            },
        );

        let entries = [
            MetadataEntry::new(0, MetadataValue::Byte((0x01 | 0x02 | 0x08 | 0x10 | 0x20) as i8)),
            MetadataEntry::new(1, MetadataValue::Short(180)),
            MetadataEntry::new(2, MetadataValue::String("§cBlood God".into())),
            MetadataEntry::new(3, MetadataValue::Byte(1)),
            MetadataEntry::new(6, MetadataValue::Float(14.5)),
            MetadataEntry::new(7, MetadataValue::Int(0x007C_AF_C6)),
            MetadataEntry::new(8, MetadataValue::Byte(1)),
            MetadataEntry::new(9, MetadataValue::Byte(3)),
            MetadataEntry::new(10, MetadataValue::Byte(0x3F)),
            MetadataEntry::new(17, MetadataValue::Float(4.0)),
            MetadataEntry::new(18, MetadataValue::Int(999)),
        ];
        map.apply_metadata(10, &entries);

        assert!(map.is_on_fire(10));
        assert!(map.is_sneaking(10));
        assert!(map.is_sprinting(10));
        assert!(map.is_using_item(10));
        assert!(map.is_invisible(10));
        assert_eq!(map.custom_name(10), Some("§cBlood God"));
        assert!(map.always_show_name_tag(10));
        assert_eq!(map.health(10), Some(14.5));
        assert_eq!(map.potion_effect_color(10), 0x007C_AF_C6);
        assert_eq!(map.stuck_arrow_count(10), 3);
        assert_eq!(map.effective_scale(10), 1.0);

        let st = map.state(10).unwrap();
        assert_eq!(st.air_ticks, 180);
        assert!(st.ambient_potion);
        assert!(st.health_received);
        let player = st.player().unwrap();
        assert_eq!(player.skin_parts, 0x3F);
        assert_eq!(player.absorption_hearts, 4.0);
        assert_eq!(player.score, 999);

        // Clearing custom name with empty string yields None
        map.apply_metadata(
            10,
            &[
                MetadataEntry::new(0, MetadataValue::Byte(0)),
                MetadataEntry::new(2, MetadataValue::String(String::new())),
                MetadataEntry::new(3, MetadataValue::Byte(0)),
            ],
        );
        assert!(!map.is_on_fire(10));
        assert!(!map.is_invisible(10));
        assert_eq!(map.custom_name(10), None);
        assert!(!map.always_show_name_tag(10));
    }

    #[test]
    fn decode_ageable_baby_and_sheep_wool_and_sheared() {
        let mut map = ExtendedEntityMap::new();
        map.register_entity(20, EntityKind::Mob(mob_id::SHEEP));
        assert_eq!(map.effective_scale(20), 1.0);

        // Pink (color 6) sheared (0x10) baby sheep (age = -1)
        map.apply_metadata(
            20,
            &[
                MetadataEntry::new(12, MetadataValue::Byte(-1)),
                MetadataEntry::new(16, MetadataValue::Byte((0x10 | 6) as i8)),
            ],
        );

        assert_eq!(map.effective_scale(20), 0.5);
        let st = map.state(20).unwrap();
        assert!(st.is_baby);
        assert_eq!(st.effective_dimensions(), Some((0.45, 0.65)));
        let sheep = st.sheep().unwrap();
        assert_eq!(sheep.wool_color, 6);
        assert!(sheep.sheared);

        // Grow into adult, regrow lime (color 5) wool
        map.apply_metadata(
            20,
            &[
                MetadataEntry::new(12, MetadataValue::Byte(0)),
                MetadataEntry::new(16, MetadataValue::Byte(5)),
            ],
        );
        assert_eq!(map.effective_scale(20), 1.0);
        let sheep = map.state(20).unwrap().sheep().unwrap();
        assert_eq!(sheep.wool_color, 5);
        assert!(!sheep.sheared);

        // Baby zombie uses index 12 == 1
        map.register_entity(21, EntityKind::Mob(mob_id::ZOMBIE));
        map.apply_metadata(
            21,
            &[
                MetadataEntry::new(12, MetadataValue::Byte(1)),
                MetadataEntry::new(13, MetadataValue::Byte(1)),
                MetadataEntry::new(14, MetadataValue::Byte(1)),
            ],
        );
        assert_eq!(map.effective_scale(21), 0.5);
        let z = map.state(21).unwrap().zombie().unwrap();
        assert!(z.is_villager);
        assert!(z.is_converting);
    }

    #[test]
    fn decode_creeper_slime_magmacube_and_villager() {
        let mut map = ExtendedEntityMap::new();

        // Charged swelling creeper
        map.register_entity(30, EntityKind::Mob(mob_id::CREEPER));
        assert!(!map.state(30).unwrap().creeper().unwrap().is_swelling());
        map.apply_metadata(
            30,
            &[
                MetadataEntry::new(16, MetadataValue::Byte(1)),
                MetadataEntry::new(17, MetadataValue::Byte(1)),
                MetadataEntry::new(18, MetadataValue::Byte(1)),
            ],
        );
        let c = map.state(30).unwrap().creeper().unwrap();
        assert_eq!(c.state, 1);
        assert!(c.is_swelling());
        assert!(c.powered);
        assert!(c.ignited);

        // Big Slime (size 4) and Medium MagmaCube (size 2)
        map.register_entity(31, EntityKind::Mob(mob_id::SLIME));
        map.apply_metadata(31, &[MetadataEntry::new(16, MetadataValue::Byte(4))]);
        assert_eq!(map.effective_scale(31), 4.0);
        assert_eq!(map.state(31).unwrap().slime().unwrap().size, 4);
        let (w, h) = map.state(31).unwrap().effective_dimensions().unwrap();
        assert!((w - 0.51000005 * 4.0).abs() < 1e-5);
        assert!((h - 0.51000005 * 4.0).abs() < 1e-5);

        map.register_entity(32, EntityKind::Mob(mob_id::MAGMA_CUBE));
        map.apply_metadata(32, &[MetadataEntry::new(16, MetadataValue::Byte(2))]);
        assert_eq!(map.effective_scale(32), 2.0);

        // Villager blacksmith (profession 3)
        map.register_entity(33, EntityKind::Mob(mob_id::VILLAGER));
        map.apply_metadata(33, &[MetadataEntry::new(16, MetadataValue::Int(3))]);
        let v = map.state(33).unwrap().villager().unwrap();
        assert_eq!(v.profession, 3);
        assert_eq!(v.profession_enum(), Some(VillagerProfession::Blacksmith));
    }

    #[test]
    fn decode_wolf_horse_and_enderman() {
        let mut map = ExtendedEntityMap::new();

        // Tamed sitting wolf with cyan collar (9)
        map.register_entity(40, EntityKind::Mob(mob_id::WOLF));
        map.apply_metadata(
            40,
            &[
                MetadataEntry::new(16, MetadataValue::Byte(0x01 | 0x04)),
                MetadataEntry::new(17, MetadataValue::String("owner-uuid".into())),
                MetadataEntry::new(18, MetadataValue::Float(20.0)),
                MetadataEntry::new(19, MetadataValue::Byte(1)),
                MetadataEntry::new(20, MetadataValue::Byte(9)),
            ],
        );
        let wolf = map.state(40).unwrap().wolf().unwrap();
        assert!(wolf.sitting);
        assert!(!wolf.angry);
        assert!(wolf.tamed);
        assert_eq!(wolf.owner.as_deref(), Some("owner-uuid"));
        assert_eq!(wolf.wolf_health, 20.0);
        assert!(wolf.begging);
        assert_eq!(wolf.collar_color, 9);

        // Saddled tamed chestnut horse with white dots and diamond armor
        map.register_entity(41, EntityKind::Mob(mob_id::HORSE));
        let variant = (3 << 8) | 2; // markings=3 (white_dots), coat=2 (chestnut)
        map.apply_metadata(
            41,
            &[
                MetadataEntry::new(16, MetadataValue::Int(0x02 | 0x04 | 0x40)),
                MetadataEntry::new(19, MetadataValue::Byte(0)),
                MetadataEntry::new(20, MetadataValue::Int(variant)),
                MetadataEntry::new(22, MetadataValue::Int(3)),
            ],
        );
        let horse = map.state(41).unwrap().horse().unwrap();
        assert!(horse.is_tamed());
        assert!(horse.is_saddled());
        assert!(horse.is_rearing());
        assert!(!horse.has_chest());
        assert_eq!(horse.horse_type, HorseType::Horse);
        assert_eq!(horse.coat_color(), 2);
        assert_eq!(horse.markings(), 3);
        assert_eq!(horse.armor, HorseArmor::Diamond);

        // Screaming Enderman carrying wool via split index 16 + 17, then vanilla 1.8.9 packed state_id
        map.register_entity(42, EntityKind::Mob(mob_id::ENDERMAN));
        map.apply_metadata(
            42,
            &[
                MetadataEntry::new(16, MetadataValue::Short(35)),
                MetadataEntry::new(17, MetadataValue::Byte(14)),
                MetadataEntry::new(18, MetadataValue::Byte(1)),
            ],
        );
        let ender = map.state(42).unwrap().enderman().unwrap();
        assert!(ender.is_carrying_block());
        assert_eq!(ender.block_id(), 35);
        assert_eq!(ender.block_meta(), 14);
        assert!(ender.screaming);

        // Vanilla 1.8.9 packed IBlockState in index 16: block_id=17 (log), meta=2 (birch)
        let packed_birch_log = ((2u16 << 12) | 17u16) as i16;
        map.apply_metadata(
            42,
            &[
                MetadataEntry::new(16, MetadataValue::Short(packed_birch_log)),
                MetadataEntry::new(18, MetadataValue::Byte(0)),
            ],
        );
        let ender = map.state(42).unwrap().enderman().unwrap();
        assert_eq!(ender.block_id(), 17);
        assert_eq!(ender.block_meta(), 2);
        assert_eq!(ender.carried_block_id_and_meta(), Some((17, 2)));
        assert!(!ender.screaming);

        // Vanilla 1.8.9 packed IBlockState with metadata 8..=15 (bit 15 set -> negative i16!):
        // block_id=35 (wool), meta=14 (red wool) -> 0xE023 as i16 = -8157
        let packed_red_wool = ((14u16 << 12) | 35u16) as i16;
        assert!(packed_red_wool < 0);
        map.apply_metadata(
            42,
            &[MetadataEntry::new(16, MetadataValue::Short(packed_red_wool))],
        );
        let ender = map.state(42).unwrap().enderman().unwrap();
        assert!(ender.is_carrying_block());
        assert_eq!(ender.block_id(), 35);
        assert_eq!(ender.block_meta(), 14);
        assert_eq!(ender.carried_block_id_and_meta(), Some((35, 14)));

        // Metadata 8 (minimum negative bit-15 nibble) and air (id=0)
        let meta8 = EndermanMetadata {
            carried_block_id: ((8u16 << 12) | 1u16) as i16,
            carried_block_data: 0,
            screaming: false,
        };
        assert!(meta8.carried_block_id < 0);
        assert!(meta8.is_carrying_block());
        assert_eq!(meta8.carried_block_id_and_meta(), Some((1, 8)));

        let air = EndermanMetadata {
            carried_block_id: ((15u16 << 12) | 0u16) as i16,
            carried_block_data: 0,
            screaming: false,
        };
        assert!(!air.is_carrying_block());
        assert_eq!(air.carried_block_id_and_meta(), None);
    }

    #[test]
    fn non_living_objects_dispatch_indices_6_to_9_without_corrupting_living_fields() {
        let mut map = ExtendedEntityMap::new();

        // 1. EntityItemFrame (Object 71): index 8 = ItemStack, index 9 = rotation (0..=7)
        map.register_entity(300, EntityKind::Object(OBJECT_ID_ITEM_FRAME));
        let map_item = ItemStack::new(358, 1, 0);
        map.apply_metadata(
            300,
            &[
                MetadataEntry::new(8, MetadataValue::ItemStack(Some(map_item.clone()))),
                MetadataEntry::new(9, MetadataValue::Byte(5)),
            ],
        );
        assert_eq!(map.item_frame_item(300), Some(&map_item));
        assert_eq!(map.item_frame_rotation(300), 5);
        // Must NOT corrupt living fields!
        assert_eq!(map.stuck_arrow_count(300), 0);
        assert!(!map.state(300).unwrap().ambient_potion);
        assert!(!map.state(300).unwrap().health_received);

        // Rotation wraps modulo 8 (vanilla `var1 % 8`)
        map.apply_metadata(300, &[MetadataEntry::new(9, MetadataValue::Byte(11))]);
        assert_eq!(map.item_frame_rotation(300), 3);
        assert_eq!(map.stuck_arrow_count(300), 0);

        // 2. EntityEnderCrystal (Object 51): index 8 = Int health (default 5)
        map.register_entity(301, EntityKind::Object(OBJECT_ID_ENDER_CRYSTAL));
        assert_eq!(map.ender_crystal_health(301), Some(DEFAULT_ENDER_CRYSTAL_HEALTH));
        map.apply_metadata(301, &[MetadataEntry::new(8, MetadataValue::Int(0))]);
        assert_eq!(map.ender_crystal_health(301), Some(0));
        assert!(!map.state(301).unwrap().ambient_potion);

        // 3. EntityFireworkRocket (Object 76): index 8 = ItemStack
        map.register_entity(302, EntityKind::Object(OBJECT_ID_FIREWORK_ROCKET));
        let rocket = ItemStack::new(401, 1, 0);
        map.apply_metadata(
            302,
            &[MetadataEntry::new(8, MetadataValue::ItemStack(Some(rocket.clone())))],
        );
        assert_eq!(map.firework_item(302), Some(&rocket));
        assert!(!map.state(302).unwrap().ambient_potion);

        // 4. EntityArmorStand (Object 78) IS an EntityLivingBase -> indices 6..=9 DO apply
        map.register_entity(303, EntityKind::Object(OBJECT_ID_ARMOR_STAND));
        map.apply_metadata(
            303,
            &[
                MetadataEntry::new(6, MetadataValue::Float(12.0)),
                MetadataEntry::new(7, MetadataValue::Int(0x0011_2233)),
                MetadataEntry::new(8, MetadataValue::Byte(1)),
                MetadataEntry::new(9, MetadataValue::Byte(2)),
            ],
        );
        let stand_state = map.state(303).unwrap();
        assert!(stand_state.health_received);
        assert_eq!(stand_state.health, 12.0);
        assert_eq!(stand_state.potion_effect_color, 0x0011_2233);
        assert!(stand_state.ambient_potion);
        assert_eq!(stand_state.stuck_arrow_count, 2);

        // 5. Generic non-living object (Boat = Object 1) ignores 6..=9 for living fields
        map.register_entity(304, EntityKind::Object(1));
        map.apply_metadata(
            304,
            &[
                MetadataEntry::new(6, MetadataValue::Float(5.0)),
                MetadataEntry::new(7, MetadataValue::Int(0x00AA_BBCC)),
                MetadataEntry::new(8, MetadataValue::Byte(1)),
                MetadataEntry::new(9, MetadataValue::Byte(4)),
            ],
        );
        let boat_state = map.state(304).unwrap();
        assert!(!boat_state.health_received);
        assert_eq!(boat_state.health, DEFAULT_HEALTH);
        assert_eq!(boat_state.potion_effect_color, 0);
        assert!(!boat_state.ambient_potion);
        assert_eq!(boat_state.stuck_arrow_count, 0);
    }

    #[test]
    fn decode_dropped_item_and_armor_stand_poses() {
        let mut map = ExtendedEntityMap::new();

        // Dropped diamond sword (EntityItem, index 10)
        map.register_entity(50, EntityKind::Item);
        let sword = ItemStack::new(276, 1, 0);
        map.apply_metadata(
            50,
            &[MetadataEntry::new(
                10,
                MetadataValue::ItemStack(Some(sword.clone())),
            )],
        );
        assert_eq!(map.dropped_item(50), Some(&sword));

        // Small ArmorStand with arms, no baseplate, and custom pose rotations
        map.register_entity(51, EntityKind::Object(OBJECT_ID_ARMOR_STAND));
        // Verify vanilla 1.8.9 default arm/leg rotations before updates
        let default_stand = map.state(51).unwrap().armor_stand().unwrap();
        assert_eq!(default_stand.left_arm_rotation, [-10.0, 0.0, -10.0]);
        assert_eq!(default_stand.right_arm_rotation, [-15.0, 0.0, 10.0]);
        assert_eq!(default_stand.left_leg_rotation, [-1.0, 0.0, -1.0]);
        assert_eq!(default_stand.right_leg_rotation, [1.0, 0.0, 1.0]);
        assert_eq!(map.effective_scale(51), 1.0);

        map.apply_metadata(
            51,
            &[
                MetadataEntry::new(10, MetadataValue::Byte(0x01 | 0x04 | 0x08)),
                MetadataEntry::new(11, MetadataValue::Rotations([15.0, -30.0, 5.0])),
                MetadataEntry::new(12, MetadataValue::Rotations([1.0, 2.0, 3.0])),
                MetadataEntry::new(13, MetadataValue::Rotations([-45.0, 0.0, -10.0])),
                MetadataEntry::new(14, MetadataValue::Rotations([-90.0, 15.0, 0.0])),
                MetadataEntry::new(15, MetadataValue::Rotations([10.0, 0.0, -2.0])),
                MetadataEntry::new(16, MetadataValue::Rotations([-10.0, 0.0, 2.0])),
            ],
        );
        assert_eq!(map.effective_scale(51), 0.5);
        let stand = map.state(51).unwrap().armor_stand().unwrap();
        assert!(stand.is_small);
        assert!(stand.has_arms);
        assert!(stand.no_baseplate);
        assert!(!stand.no_gravity);
        assert!(!stand.is_marker);
        assert_eq!(stand.head_rotation, [15.0, -30.0, 5.0]);
        assert_eq!(stand.body_rotation, [1.0, 2.0, 3.0]);
        assert_eq!(stand.left_arm_rotation, [-45.0, 0.0, -10.0]);
        assert_eq!(stand.right_arm_rotation, [-90.0, 15.0, 0.0]);
        assert_eq!(stand.left_leg_rotation, [10.0, 0.0, -2.0]);
        assert_eq!(stand.right_leg_rotation, [-10.0, 0.0, 2.0]);
        // In 1.8.9, non-marker small armor stands keep full (0.5, 1.975) hitbox (EntityArmorStand.java:49, 549)
        assert_eq!(
            map.state(51).unwrap().effective_dimensions(),
            Some((0.5, 1.975))
        );
    }

    #[test]
    fn equipment_five_slots_and_invalid_slot_rejected() {
        let mut map = ExtendedEntityMap::new();
        let sword = ItemStack::new(276, 1, 0);
        let boots = ItemStack::new(313, 1, 0);
        let leggings = ItemStack::new(312, 1, 0);
        let chestplate = ItemStack::new(311, 1, 0);
        let helmet = ItemStack::new(310, 1, 0);

        assert!(map.set_equipment(60, 0, Some(sword.clone())));
        assert!(map.set_equipment(60, 1, Some(boots.clone())));
        assert!(map.set_equipment(60, 2, Some(leggings.clone())));
        assert!(map.set_equipment(60, 3, Some(chestplate.clone())));
        assert!(map.set_equipment(60, 4, Some(helmet.clone())));
        assert!(!map.set_equipment(60, -1, Some(sword.clone())));
        assert!(!map.set_equipment(60, 5, Some(sword.clone())));

        assert_eq!(map.held_item(60), Some(&sword));
        assert_eq!(
            map.armor_slots(60),
            [
                Some(&boots),
                Some(&leggings),
                Some(&chestplate),
                Some(&helmet)
            ]
        );

        // Clearing held item leaves armor intact
        assert!(map.set_equipment(60, 0, None));
        assert_eq!(map.held_item(60), None);
        assert_eq!(map.equipment(60).unwrap().helmet(), Some(&helmet));
    }

    #[test]
    fn entity_status_events_and_timers() {
        assert_eq!(EntityStatusEvent::from_status_byte(2), EntityStatusEvent::Hurt);
        assert_eq!(EntityStatusEvent::from_status_byte(3), EntityStatusEvent::Death);
        assert_eq!(
            EntityStatusEvent::from_status_byte(6),
            EntityStatusEvent::TameFailSmoke
        );
        assert_eq!(
            EntityStatusEvent::from_status_byte(7),
            EntityStatusEvent::TameSuccessHearts
        );
        assert_eq!(
            EntityStatusEvent::from_status_byte(18),
            EntityStatusEvent::BreedHearts
        );
        assert_eq!(
            EntityStatusEvent::from_status_byte(20),
            EntityStatusEvent::ExplosionSmoke
        );
        assert_eq!(
            EntityStatusEvent::from_status_byte(99),
            EntityStatusEvent::Unknown(99)
        );

        let mut map = ExtendedEntityMap::new();
        map.register_entity(70, EntityKind::Mob(mob_id::COW));

        assert_eq!(map.apply_status(70, 2), EntityStatusEvent::Hurt);
        assert_eq!(map.state(70).unwrap().hurt_ticks, HURT_FLASH_TICKS);

        for _ in 0..4 {
            map.tick_all();
        }
        assert_eq!(map.state(70).unwrap().hurt_ticks, 6);

        assert_eq!(map.apply_status(70, 3), EntityStatusEvent::Death);
        assert!(map.state(70).unwrap().dead);
        assert_eq!(map.health(70), Some(0.0));

        for _ in 0..25 {
            map.tick_all();
        }
        assert_eq!(map.state(70).unwrap().hurt_ticks, 0);
        assert_eq!(map.state(70).unwrap().death_ticks, DEATH_ANIM_TICKS);
    }

    #[test]
    fn riding_leash_tracker_and_destroy_entities_cleanup() {
        let mut map = ExtendedEntityMap::new();
        map.register_entity(100, EntityKind::Mob(mob_id::HORSE));
        map.register_entity(101, EntityKind::Player {
            uuid: [2u8; 16],
            name: "Rider".into(),
        });
        map.register_entity(102, EntityKind::Mob(mob_id::SHEEP));
        map.set_equipment(101, 0, Some(ItemStack::new(261, 1, 0)));

        // Player 101 rides Horse 100; Sheep 102 is leashed to Player 101
        map.apply_attach(101, 100, false);
        map.apply_attach(102, 101, true);

        assert_eq!(map.vehicle_of(101), Some(100));
        assert_eq!(map.riding().rider_of(100), Some(101));
        assert_eq!(map.leash_holder_of(102), Some(101));
        assert_eq!(map.riding().leashed_entities_of(101), vec![102]);

        // Explicit dismount with vehicle_id = -1 and explicit unleash with vehicle_id = -1
        map.apply_attach(101, -1, false);
        assert_eq!(map.vehicle_of(101), None);
        assert!(!map.riding().is_riding(101));

        map.apply_attach(102, -1, true);
        assert_eq!(map.leash_holder_of(102), None);
        assert!(!map.riding().is_leashed(102));

        // Re-mount & re-leash, then destroy Horse 100 and Player 101 -> cleans up states, equipment, riding, and leash
        map.apply_attach(101, 100, false);
        map.apply_attach(102, 101, true);
        map.destroy_entities(&[100, 101]);

        assert!(map.state(100).is_none());
        assert!(map.state(101).is_none());
        assert!(map.equipment(101).is_none());
        assert_eq!(map.held_item(101), None);
        assert_eq!(map.vehicle_of(101), None);
        assert_eq!(map.leash_holder_of(102), None);
        assert!(!map.riding().is_leashed(102));

        // Sheep 102 remains intact until destroyed
        assert!(map.state(102).is_some());
        map.destroy_entities(&[102]);
        assert!(map.is_empty());
    }

    #[test]
    fn decode_wither_skeleton_and_elder_guardian_dimensions() {
        let mut map = ExtendedEntityMap::new();

        // Normal skeleton -> Wither Skeleton (index 13 == 1 -> 0.72 x 2.535)
        map.register_entity(200, EntityKind::Mob(mob_id::SKELETON));
        assert_eq!(map.effective_dimensions(200), Some((0.6, 1.8)));
        map.apply_metadata(200, &[MetadataEntry::new(13, MetadataValue::Byte(1))]);
        assert!(map.state(200).unwrap().skeleton().unwrap().is_wither());
        assert_eq!(map.effective_dimensions(200), Some((0.72, 2.535)));

        // Normal guardian -> Elder Guardian (index 16 & 0x04 != 0 -> 1.9975 x 1.9975)
        map.register_entity(201, EntityKind::Mob(mob_id::GUARDIAN));
        assert_eq!(map.effective_dimensions(201), Some((0.85, 0.85)));
        map.apply_metadata(
            201,
            &[
                MetadataEntry::new(16, MetadataValue::Int(0x04 | 0x02)),
                MetadataEntry::new(17, MetadataValue::Int(42)),
            ],
        );
        let g = map.state(201).unwrap().guardian().unwrap();
        assert!(g.is_elder());
        assert!(g.is_retracting_spikes());
        assert_eq!(g.targeted_entity_id, 42);
        assert_eq!(map.effective_dimensions(201), Some((1.9975, 1.9975)));
    }

    #[test]
    fn sync_to_entity_store_propagates_flags_names_baby_and_resized_hitboxes() {
        let mut store = crate::EntityStore::new();
        let mut ext = ExtendedEntityMap::new();

        // 1. Burning, invisible, named baby Zombie holding a diamond sword
        store.spawn_mob(1, mob_id::ZOMBIE, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        ext.register_entity(1, EntityKind::Mob(mob_id::ZOMBIE));
        ext.apply_metadata(
            1,
            &[
                MetadataEntry::new(0, MetadataValue::Byte((0x01 | 0x20) as i8)),
                MetadataEntry::new(2, MetadataValue::String("Mini Boss".into())),
                MetadataEntry::new(3, MetadataValue::Byte(1)),
                MetadataEntry::new(12, MetadataValue::Byte(1)),
            ],
        );
        ext.set_equipment(1, 0, Some(ItemStack::new(276, 1, 0)));

        // 2. Big Slime (size 4 -> 0.51000005 * 4)
        store.spawn_mob(2, mob_id::SLIME, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        ext.register_entity(2, EntityKind::Mob(mob_id::SLIME));
        ext.apply_metadata(2, &[MetadataEntry::new(16, MetadataValue::Byte(4))]);

        // 3. Small non-marker ArmorStand keeps 1.8.9 full hitbox (0.5 x 1.975)
        store.spawn_object(3, OBJECT_ID_ARMOR_STAND, 0, 0, 0, 0, 0, 0, 0, 0);
        ext.register_entity(3, EntityKind::Object(OBJECT_ID_ARMOR_STAND));
        ext.apply_metadata(3, &[MetadataEntry::new(10, MetadataValue::Byte(0x01))]);

        ext.sync_to_entity_store(&mut store);

        let z = store.get(1).unwrap();
        assert!(z.burning);
        assert!(z.invisible);
        assert_eq!(z.custom_name.as_deref(), Some("Mini Boss"));
        assert!(z.custom_name_visible);
        assert!(z.is_baby);
        assert_eq!(z.held_item_id, 276);
        assert_eq!((z.width, z.height), (0.3, 0.975));

        let s = store.get(2).unwrap();
        assert!((s.width - 0.51000005 * 4.0).abs() < 1e-6);
        assert!((s.height - 0.51000005 * 4.0).abs() < 1e-6);

        let stand = store.get(3).unwrap();
        assert_eq!((stand.width, stand.height), (0.5, 1.975));
    }

    #[test]
    fn decode_remaining_vanilla_189_mob_and_object_datawatchers() {
        let mut map = ExtendedEntityMap::new();
        let mut store = crate::EntityStore::new();

        // Pig saddle + NoAI
        map.register_entity(10, EntityKind::Mob(mob_id::PIG));
        map.apply_metadata(
            10,
            &[
                MetadataEntry::new(15, MetadataValue::Byte(1)),
                MetadataEntry::new(16, MetadataValue::Byte(1)),
            ],
        );
        assert!(map.state(10).unwrap().no_ai);
        assert!(map.state(10).unwrap().pig().unwrap().saddled);

        // Ocelot tameable + skin
        map.register_entity(11, EntityKind::Mob(mob_id::OCELOT));
        map.apply_metadata(
            11,
            &[
                MetadataEntry::new(16, MetadataValue::Byte(0x01 | 0x04)),
                MetadataEntry::new(17, MetadataValue::String("cat-owner".into())),
                MetadataEntry::new(18, MetadataValue::Byte(3)),
            ],
        );
        let cat = map.state(11).unwrap().ocelot().unwrap();
        assert!(cat.sitting && cat.tamed);
        assert_eq!(cat.owner.as_deref(), Some("cat-owner"));
        assert_eq!(cat.cat_type, 3);

        // Killer Bunny (rabbit_type = 99), Bat hanging, Blaze fire, Ghast attacking, Spider climbing, Witch, Golem, Wither
        map.register_entity(12, EntityKind::Mob(mob_id::RABBIT));
        map.apply_metadata(12, &[MetadataEntry::new(18, MetadataValue::Byte(99))]);
        assert_eq!(map.state(12).unwrap().rabbit().unwrap().rabbit_type, 99);

        map.register_entity(13, EntityKind::Mob(mob_id::WITHER));
        map.apply_metadata(
            13,
            &[
                MetadataEntry::new(17, MetadataValue::Int(5)),
                MetadataEntry::new(18, MetadataValue::Int(6)),
                MetadataEntry::new(19, MetadataValue::Int(7)),
                MetadataEntry::new(20, MetadataValue::Int(220)),
            ],
        );
        let wither = map.state(13).unwrap().wither().unwrap();
        assert_eq!(wither.watched_targets, [5, 6, 7]);
        assert_eq!(wither.invul_time, 220);

        // Arrow critical (Object 60, index 16)
        map.register_entity(14, EntityKind::Object(OBJECT_ID_ARROW));
        map.apply_metadata(14, &[MetadataEntry::new(16, MetadataValue::Byte(1))]);
        assert!(map.state(14).unwrap().arrow().unwrap().critical);

        // WitherSkull invulnerable (Object 66, index 10) propagates to TrackedEntity
        store.spawn_object(15, OBJECT_ID_WITHER_SKULL, 0, 0, 0, 0, 0, 0, 0, 0);
        map.register_entity(15, EntityKind::Object(OBJECT_ID_WITHER_SKULL));
        map.apply_metadata(15, &[MetadataEntry::new(10, MetadataValue::Byte(1))]);
        assert!(map.state(15).unwrap().wither_skull().unwrap().invulnerable);

        // Death status propagates is_dead to TrackedEntity so dead mobs are skipped by raycast
        store.spawn_mob(16, mob_id::ZOMBIE, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        map.register_entity(16, EntityKind::Mob(mob_id::ZOMBIE));
        assert_eq!(map.apply_status(16, 3), EntityStatusEvent::Death);

        // Firework explode status (17)
        assert_eq!(
            EntityStatusEvent::from_status_byte(17),
            EntityStatusEvent::FireworkExplode
        );

        map.sync_to_entity_store(&mut store);
        assert!(store.get(15).unwrap().wither_skull_invulnerable);
        assert!(store.get(16).unwrap().is_dead);
        assert!(!store.get(16).unwrap().can_be_collided_with());
    }

    #[test]
    fn wave_1c_player_skin_default_and_all_s19_status_codes() {
        assert_eq!(PlayerMetadata::default().skin_parts, 0);

        let codes: &[(i8, EntityStatusEvent)] = &[
            (1, EntityStatusEvent::RabbitJump),
            (11, EntityStatusEvent::IronGolemRose),
            (12, EntityStatusEvent::VillagerHearts),
            (13, EntityStatusEvent::VillagerAngry),
            (14, EntityStatusEvent::VillagerHappy),
            (15, EntityStatusEvent::WitchMagic),
            (16, EntityStatusEvent::ZombieCure),
            (19, EntityStatusEvent::SquidResetRotation),
            (21, EntityStatusEvent::GuardianAttackSound),
            (22, EntityStatusEvent::ReducedDebugOn),
            (23, EntityStatusEvent::ReducedDebugOff),
            (24, EntityStatusEvent::OpLevel(0)),
            (25, EntityStatusEvent::OpLevel(1)),
            (26, EntityStatusEvent::OpLevel(2)),
            (27, EntityStatusEvent::OpLevel(3)),
            (28, EntityStatusEvent::OpLevel(4)),
        ];
        for &(byte, expected) in codes {
            let decoded = EntityStatusEvent::from_status_byte(byte);
            assert_eq!(decoded, expected);
            assert_eq!(decoded.to_status_byte(), byte as u8);
        }
    }

    #[test]
    fn decode_horse_datawatcher_fields_and_smooth_animation_timers() {
        let mut map = ExtendedEntityMap::new();
        map.register_entity(77, EntityKind::Mob(mob_id::HORSE));
        map.apply_metadata(
            77,
            &[
                // tamed(0x02) | saddled(0x04) | chest(0x08) | bred(0x10) | rearing(0x40) | mouth_open(0x80)
                MetadataEntry::new(16, MetadataValue::Int(0x02 | 0x04 | 0x08 | 0x10 | 0x40 | 0x80)),
                MetadataEntry::new(19, MetadataValue::Byte(2)), // Mule
                MetadataEntry::new(20, MetadataValue::Int(3 | (4 << 8))), // brown + black dots
                MetadataEntry::new(22, MetadataValue::Int(3)), // Diamond armor
            ],
        );

        let horse = map.horse(77).expect("horse metadata present");
        assert!(horse.is_tamed());
        assert!(horse.is_saddled());
        assert!(horse.has_chest());
        assert!(horse.is_bred());
        assert!(!horse.is_eating());
        assert!(horse.is_rearing());
        assert!(horse.is_mouth_open());
        assert_eq!(horse.horse_type, HorseType::Mule);
        assert_eq!(horse.horse_type_id(), 2);
        assert!(horse.is_donkey_or_mule());
        assert!(!horse.is_undead());
        assert_eq!(horse.coat_color(), 3);
        assert_eq!(horse.markings(), 4);
        assert_eq!(horse.armor, HorseArmor::Diamond);
        assert_eq!(horse.armor_id(), 3);

        // Smooth rearing & mouth openness ramp up on ticks
        map.tick_all();
        let st = map.state(77).unwrap();
        assert!(st.horse_rearing_amount(1.0) > 0.4);
        assert!(st.horse_rearing_amount(0.5) < st.horse_rearing_amount(1.0));
        assert!(st.horse_mouth_openness(1.0) > 0.7);
    }

    #[test]
    fn elder_guardian_effective_scale_matches_vanilla_2_35() {
        let mut map = ExtendedEntityMap::new();
        map.register_entity(680, EntityKind::Mob(mob_id::GUARDIAN));
        assert!((map.state(680).unwrap().effective_scale() - 1.0).abs() < 1e-6);
        map.apply_metadata(680, &[MetadataEntry::new(16, MetadataValue::Int(0x04))]);
        assert!(map.state(680).unwrap().guardian().unwrap().is_elder());
        assert!((map.state(680).unwrap().effective_scale() - 2.35).abs() < 1e-6);
    }

    #[test]
    fn s19_opcodes_1_10_19_drive_rabbit_sheep_tnt_minecart_and_squid_timers() {
        let mut map = ExtendedEntityMap::new();
        // Opcode 1: EntityRabbit jump arc
        map.register_entity(101, EntityKind::Mob(mob_id::RABBIT));
        assert_eq!(map.apply_status(101, 1), EntityStatusEvent::RabbitJump);
        assert_eq!(map.state(101).unwrap().rabbit_jump_duration, 10);
        assert!((map.state(101).unwrap().rabbit_jump_completion(0.5) - 0.05).abs() < 1e-5);
        for _ in 0..11 {
            map.tick_all();
        }
        assert_eq!(map.state(101).unwrap().rabbit_jump_duration, 0);

        // Opcode 10 on Sheep: sheepTimer = 40 -> head dip & chew pose
        map.register_entity(91, EntityKind::Mob(mob_id::SHEEP));
        assert_eq!(map.apply_status(91, 10), EntityStatusEvent::SheepEatGrass);
        assert_eq!(map.state(91).unwrap().sheep_eat_timer, 40);
        for _ in 0..10 {
            map.tick_all();
        }
        let (y_drop, pitch_rad) = map.state(91).unwrap().sheep_eat_head_pose(0.0).unwrap();
        assert!((y_drop - 1.0).abs() < 1e-5);
        assert!(pitch_rad > 0.4);

        // Opcode 10 on MinecartTNT: minecart_tnt_fuse = 80
        map.register_entity(10, EntityKind::Object(OBJECT_ID_MINECART));
        assert_eq!(map.apply_status(10, 10), EntityStatusEvent::SheepEatGrass);
        assert_eq!(map.state(10).unwrap().minecart_tnt_fuse, 80);
        map.tick_all();
        assert_eq!(map.state(10).unwrap().minecart_tnt_fuse, 79);

        // Opcode 19 on Squid: resets squidRotation to 0.0
        map.register_entity(94, EntityKind::Mob(mob_id::SQUID));
        for _ in 0..5 {
            map.tick_all();
        }
        assert!(map.state(94).unwrap().squid_rotation > 0.5);
        assert_eq!(map.apply_status(94, 19), EntityStatusEvent::SquidResetRotation);
        assert_eq!(map.state(94).unwrap().squid_rotation, 0.0);
        assert!(map.state(94).unwrap().squid_tentacle_angle(1.0).abs() < 1e-5);
    }

    #[test]
    fn squid_client_pitch_yaw_tentacles_and_beached_flop() {
        let mut st = EntityExtendedState::for_kind(EntityKind::Mob(mob_id::SQUID));
        assert!(!st.squid_initialized);

        // First underwater tick initializes Java LCG rotation velocity in [0.1, 0.2]
        let yaw1 = st.tick_squid_client(42, true, 0.2, 0.1, 0.0, 0.0);
        assert!(st.squid_initialized);
        assert!(
            (0.1..=0.2).contains(&st.squid_rotation_velocity),
            "vel = {}",
            st.squid_rotation_velocity
        );
        // Moving along +X -> atan2(0.2, 0.0) = +90° -> target_yaw = -90° -> 10% step = -9.0°
        assert!((yaw1 - -9.0).abs() < 1e-3, "yaw1 = {yaw1}");
        // Pitch moves toward -atan2(0.2, 0.1) deg (~ -63.435°), 10% step = ~ -6.3435°
        let expected_pitch1 = -((0.2_f64.atan2(0.1) as f32) * 180.0 / std::f32::consts::PI) * 0.1;
        assert!((st.squid_pitch - expected_pitch1).abs() < 1e-3);
        assert!((st.squid_pitch_deg(0.5) - expected_pitch1 * 0.5).abs() < 1e-3);
        assert!(st.squid_tentacle_angle(1.0) > 0.0);

        // Verify tick() does NOT double-advance squid_rotation once squid_initialized is true
        let rot_before = st.squid_rotation;
        st.tick();
        assert_eq!(st.squid_rotation, rot_before);

        // Run through full stroke past f > 0.75 so field_70871_bb hits 1.0 and squid_yaw spins
        let mut yaw = yaw1;
        for _ in 0..30 {
            yaw = st.tick_squid_client(42, true, 0.2, 0.1, 0.0, yaw);
        }
        assert!(st.squid_yaw > 0.0);
        assert!(st.squid_yaw_deg(0.5) > 0.0);
        // Eventually clamps to TAU until S19(19) resets it
        for _ in 0..50 {
            yaw = st.tick_squid_client(42, true, 0.0, 0.0, 0.0, yaw);
        }
        assert!((st.squid_rotation - std::f32::consts::TAU).abs() < 1e-5);
        assert_eq!(st.squid_tentacle_angle(1.0), 0.0);
        // Zero velocity keeps yaw steady and damps pitch toward 0
        let yaw_hold = st.tick_squid_client(42, true, 0.0, 0.0, 0.0, yaw);
        assert_eq!(yaw_hold, yaw);

        // S19(19) resets squid_rotation to 0.0; beached (!in_water) flops tentacles & pitches to -90°
        st.apply_status_event(EntityStatusEvent::SquidResetRotation);
        assert_eq!(st.squid_rotation, 0.0);
        let pitch_before_beach = st.squid_pitch;
        let yaw_beached = st.tick_squid_client(42, false, 0.0, -0.1, 0.0, yaw_hold);
        assert_eq!(yaw_beached, yaw_hold);
        assert!(st.squid_pitch < pitch_before_beach);
        assert!(st.squid_tentacle_angle > 0.0);
        for _ in 0..200 {
            st.tick_squid_client(42, false, 0.0, 0.0, 0.0, yaw_beached);
        }
        assert!((st.squid_pitch - -90.0).abs() < 2.0);
    }

    #[test]
    fn chicken_airborne_only_wing_flap_and_smooth_landing_fold() {
        let mut st = EntityExtendedState::for_kind(EntityKind::Mob(mob_id::CHICKEN));
        assert_eq!(st.chicken_wing_rot_delta, 1.0);

        // Grounded: dest_pos stays clamped to 0.0 -> wings stay completely folded
        for _ in 0..10 {
            st.tick_chicken_wings(true);
            assert_eq!(st.chicken_dest_pos, 0.0);
            assert_eq!(st.chicken_wing_flap(0.5), 0.0);
            assert_eq!(st.chicken_wing_flap(1.0), 0.0);
        }
        assert!(st.chicken_wing_rot_delta < 0.5);

        // Airborne: dest_pos snaps to 1.0, wing_rot_delta resets to 1.0 -> 0.9, wings actively flap
        st.tick_chicken_wings(false);
        assert_eq!(st.chicken_dest_pos, 1.0);
        assert!((st.chicken_wing_rot_delta - 0.9).abs() < 1e-6);
        assert!(st.chicken_wing_flap(1.0) > 0.0);

        // Landing: dest_pos decays smoothly 1.0 -> 0.7 -> 0.4 -> 0.1 -> 0.0
        st.tick_chicken_wings(true);
        assert!((st.chicken_dest_pos - 0.7).abs() < 1e-5);
        st.tick_chicken_wings(true);
        assert!((st.chicken_dest_pos - 0.4).abs() < 1e-5);
        st.tick_chicken_wings(true);
        assert!((st.chicken_dest_pos - 0.1).abs() < 1e-5);
        st.tick_chicken_wings(true);
        assert_eq!(st.chicken_dest_pos, 0.0);
        assert_eq!(st.chicken_wing_flap(1.0), 0.0);
    }

    #[test]
    fn guardian_tail_spikes_beam_charge_and_dry_land_flop() {
        let mut st = EntityExtendedState::for_kind(EntityKind::Mob(mob_id::GUARDIAN));

        // Idle in water: tail speed eases toward 0.125, spikes extend toward 1.0, no flop sound
        let flop = st.tick_guardian_client(68, true, false);
        assert!(!flop);
        assert!(st.guardian_initialized);
        assert!((st.guardian_tail_speed - 0.025).abs() < 1e-5);
        assert!((st.guardian_spikes_anim - 0.06).abs() < 1e-5);
        assert!(st.guardian_tail_animation(0.5) > 0.0);
        assert!(st.guardian_spikes_animation(1.0) > 0.0);

        // Enable swimming/retracting spikes (DW 16 bit 0x02): tail bursts to 4.0, spikes retract
        st.apply_metadata(&[MetadataEntry::new(16, MetadataValue::Int(0x02))]);
        assert!(!st.tick_guardian_client(68, true, false));
        assert_eq!(st.guardian_tail_speed, 4.0);
        assert!(st.guardian_spikes_anim < 0.06);
        // Subsequent swimming tick decays tail speed from 4.0 toward 0.5
        assert!(!st.tick_guardian_client(68, true, false));
        assert!((st.guardian_tail_speed - (4.0 + (0.5 - 4.0) * 0.1)).abs() < 1e-5);

        // Normal guardian laser beam charge divides by 80.0
        st.apply_metadata(&[MetadataEntry::new(17, MetadataValue::Int(999))]);
        assert_eq!(st.guardian_attack_time, 0);
        for _ in 0..40 {
            st.tick_guardian_client(68, true, false);
        }
        assert_eq!(st.guardian_attack_time, 40);
        assert!((st.guardian_attack_scale(0.0) - 0.5).abs() < 1e-5);
        for _ in 0..60 {
            st.tick_guardian_client(68, true, false);
        }
        assert_eq!(st.guardian_attack_time, 80);
        assert!((st.guardian_attack_scale(0.0) - 1.0).abs() < 1e-5);

        // Retargeting DW 17 resets guardian_attack_time to 0; Elder Guardian divides by 60.0
        st.apply_metadata(&[
            MetadataEntry::new(16, MetadataValue::Int(0x04)),
            MetadataEntry::new(17, MetadataValue::Int(1000)),
        ]);
        assert_eq!(st.guardian_attack_time, 0);
        for _ in 0..30 {
            st.tick_guardian_client(68, true, false);
        }
        assert_eq!(st.guardian_attack_time, 30);
        assert!((st.guardian_attack_scale(0.0) - 0.5).abs() < 1e-5);
        for _ in 0..40 {
            st.tick_guardian_client(68, true, false);
        }
        assert_eq!(st.guardian_attack_time, 60);

        // Dry land: tail speed = 2.0, flop returns true on ground unless silent
        assert!(!st.tick_guardian_client(68, false, false));
        assert_eq!(st.guardian_tail_speed, 2.0);
        assert!(st.tick_guardian_client(68, false, true));
        st.silent = true;
        assert!(!st.tick_guardian_client(68, false, true));
    }

    #[test]
    fn wolf_wet_shading_and_shake_angle_lifecycle() {
        let mut st = EntityExtendedState::for_kind(EntityKind::Mob(mob_id::WOLF));
        // Dry wolf has shading 1.0 and zero shake angle
        assert!(!st.wolf_is_wet);
        assert_eq!(st.wolf_wet_shading(0.5), 1.0);
        assert_eq!(st.wolf_shake_angle(0.5, 0.0), 0.0);

        // Entering water sets wolf_is_wet = true, shading drops to 0.75
        st.tick_wolf_wet(true);
        assert!(st.wolf_is_wet);
        assert!(!st.wolf_is_shaking);
        assert!((st.wolf_wet_shading(0.0) - 0.75).abs() < 1e-6);

        // Leaving water starts shake-dry cycle; verify calling tick() alongside does not double-tick
        st.tick_wolf_wet(false);
        st.tick();
        assert!(st.wolf_is_wet);
        assert!(st.wolf_is_shaking);
        assert!((st.wolf_time_shaking - 0.05).abs() < 1e-6);

        // Mid-shake: shading smoothly brightens from 0.75 -> 1.0, shake angle matches vanilla formula
        for _ in 0..15 {
            st.tick_wolf_wet(false);
            st.tick();
        }
        let shading_mid = st.wolf_wet_shading(0.5);
        assert!(shading_mid > 0.80 && shading_mid < 0.90, "mid shading = {shading_mid}");
        let t_mid = st.wolf_prev_time_shaking
            + (st.wolf_time_shaking - st.wolf_prev_time_shaking) * 0.5;
        let f_body = ((t_mid - 0.16) / 1.8).clamp(0.0, 1.0);
        let expected_angle = (f_body * std::f32::consts::PI).sin()
            * (f_body * std::f32::consts::PI * 11.0).sin()
            * 0.15
            * std::f32::consts::PI;
        assert!((st.wolf_shake_angle(0.5, -0.16) - expected_angle).abs() < 1e-6);

        // Complete the full 2.0s (41 ticks total) shake cycle -> wolf dries off cleanly
        for _ in 0..30 {
            st.tick_wolf_wet(false);
            st.tick();
        }
        assert!(!st.wolf_is_wet);
        assert!(!st.wolf_is_shaking);
        assert_eq!(st.wolf_wet_shading(0.5), 1.0);
    }

    #[test]
    fn horse_tail_swish_lcg_and_prev_rearing_amount() {
        let mut map = ExtendedEntityMap::new();
        map.register_entity(500, EntityKind::Mob(mob_id::HORSE));
        map.apply_metadata(500, &[MetadataEntry::new(16, MetadataValue::Int(0x40))]); // rearing

        assert_eq!(map.state(500).unwrap().horse_prev_rearing_amount(), 0.0);
        map.tick_all();
        let after_1 = map.state(500).unwrap().horse_rearing_amount;
        assert!(after_1 > 0.4);
        assert_eq!(map.state(500).unwrap().horse_prev_rearing_amount(), 0.0);
        map.tick_all();
        assert!((map.state(500).unwrap().horse_prev_rearing_amount() - after_1).abs() < 1e-6);

        // Over 1000 ticks, deterministic 1/200 LCG triggers tail swish at least once,
        // and each swish lasts exactly 8 ticks (counter 1..=8 then back to 0).
        let mut swish_starts = 0u32;
        let mut swish_len = 0u32;
        let mut was_swishing = map.state(500).unwrap().horse_tail_swishing();
        for _ in 0..1000 {
            map.tick_all();
            let swishing = map.state(500).unwrap().horse_tail_swishing();
            if swishing && !was_swishing {
                swish_starts += 1;
                swish_len = 1;
            } else if swishing {
                swish_len += 1;
            } else if was_swishing {
                assert_eq!(swish_len, 8, "horse tail swish must last exactly 8 ticks");
                swish_len = 0;
            }
            was_swishing = swishing;
        }
        assert!(swish_starts >= 1, "horse tail swish should trigger via 1/200 LCG");
    }
}
