//! Complete vanilla Minecraft 1.8.9 42-type particle system (`EnumParticleTypes` 0..=41).
//!
//! Implements:
//! - All 42 vanilla 1.8.9 `EnumParticleTypes` wire IDs (`0..=41`) matching `S2APacketParticles` (`0x2A`)
//! - Exact 16x16 `textures/particle/particles.png` UV sprite grid lookup and per-age frame animations
//! - Full [`VanillaParticleEngine`] with 4,000-particle oldest-first eviction cap, authentic per-type
//!   physics (gravity, air drag, upward buoyancy for smoke/bubble/cloud/explosion, orbital attraction
//!   curves for portal and enchantment table glyphs, color tinting/fading, and age-based size scaling)
//! - Exact `S2APacketParticles` burst spawning using Box-Muller Gaussian spread (`count > 0`) and
//!   explicit velocity / RGB / note-hue single-particle spawning (`count == 0`)
//! - Single-draw-call camera-facing billboard mesh builder (`build_particle_sheet_mesh`) producing
//!   [`ParticleVertex`] quads with `particles.png` UVs.

use std::collections::VecDeque;
use std::f32::consts::TAU;

use glam::Vec3;

use crate::particles::{GpuParticleInstance, ParticleVertex};

/// Maximum number of active particles in [`VanillaParticleEngine`] (vanilla 1.8.9 `EffectRenderer` cap).
pub const MAX_VANILLA_PARTICLES: usize = 4000;

/// Total number of vanilla 1.8.9 `EnumParticleTypes` variants (`0..=41`).
pub const PARTICLE_TYPE_COUNT: usize = 42;

/// Vanilla `textures/particle/particles.png` sprite grid resolution (16x16 tiles, 256 slots).
pub const PARTICLE_SHEET_GRID: u32 = 16;

/// Vanilla 1.8.9 default particle render cull distance (`16.0` blocks; `256.0` squared)
/// when `long_distance == false` and `!kind.ignore_range()`.
pub const VANILLA_SHORT_DISTANCE_SQ: f32 = 256.0;

/// Base gravity per 20 TPS tick for block/item debris (`EntityFX` `0.04`).
pub const VANILLA_GRAVITY: f32 = 0.04;

/// Base velocity damping per 20 TPS tick (`EntityFX` `0.9800000190734863`).
pub const VANILLA_AIR_DRAG: f32 = 0.98;

/// Vanilla Elder Guardian jumpscare (`MobAppearance`, `id == 41`) overlay countdown in 20 TPS ticks
/// (`MobAppearance.java`: `this.particleMaxAge = 30`).
pub const MOB_APPEARANCE_DURATION_TICKS: u32 = 30;

/// Texture atlas category used by a vanilla 1.8.9 particle type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParticleAtlas {
    /// Standard 16x16 `textures/particle/particles.png` sprite sheet (layer 0).
    ParticlesSheet,
    /// Block terrain texture atlas (`EntityDiggingFX`, `EntityBlockDustFX`, `Barrier`, layer 1).
    TerrainAtlas,
    /// Item icon texture atlas (`EntityBreakingFX`: snowball, slime, item crack, layer 2).
    ItemAtlas,
    /// 4x4 `textures/entity/explosion.png` sheet (`EntityLargeExplodeFX`, layer 3).
    ExplosionAtlas,
    /// Dedicated `textures/particle/footprint.png` (`EntityFootStepFX`, layer 3).
    Footstep,
    /// Special client-side visual effect (`EntityHugeExplodeFX`, `EntityPickupFX`, `MobAppearance`).
    Special,
}

/// All 42 vanilla Minecraft 1.8.9 `EnumParticleTypes` matching `S2APacketParticles` wire IDs `0..=41`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EnumParticleTypes {
    ExplosionNormal = 0,
    ExplosionLarge = 1,
    ExplosionHuge = 2,
    FireworksSpark = 3,
    WaterBubble = 4,
    WaterSplash = 5,
    WaterWake = 6,
    Suspended = 7,
    SuspendedDepth = 8,
    Crit = 9,
    CritMagic = 10,
    SmokeNormal = 11,
    SmokeLarge = 12,
    Spell = 13,
    SpellInstant = 14,
    SpellMob = 15,
    SpellMobAmbient = 16,
    SpellWitch = 17,
    DripWater = 18,
    DripLava = 19,
    VillagerAngry = 20,
    VillagerHappy = 21,
    TownAura = 22,
    Note = 23,
    Portal = 24,
    EnchantmentTable = 25,
    Flame = 26,
    Lava = 27,
    Footstep = 28,
    Cloud = 29,
    Redstone = 30,
    Snowball = 31,
    SnowShovel = 32,
    Slime = 33,
    Heart = 34,
    Barrier = 35,
    ItemCrack = 36,
    BlockCrack = 37,
    BlockDust = 38,
    WaterDrop = 39,
    ItemTake = 40,
    MobAppearance = 41,
}

impl EnumParticleTypes {
    /// Complete ordered list of all 42 vanilla 1.8.9 particle types (`0..=41`).
    pub const ALL: [Self; PARTICLE_TYPE_COUNT] = [
        Self::ExplosionNormal,
        Self::ExplosionLarge,
        Self::ExplosionHuge,
        Self::FireworksSpark,
        Self::WaterBubble,
        Self::WaterSplash,
        Self::WaterWake,
        Self::Suspended,
        Self::SuspendedDepth,
        Self::Crit,
        Self::CritMagic,
        Self::SmokeNormal,
        Self::SmokeLarge,
        Self::Spell,
        Self::SpellInstant,
        Self::SpellMob,
        Self::SpellMobAmbient,
        Self::SpellWitch,
        Self::DripWater,
        Self::DripLava,
        Self::VillagerAngry,
        Self::VillagerHappy,
        Self::TownAura,
        Self::Note,
        Self::Portal,
        Self::EnchantmentTable,
        Self::Flame,
        Self::Lava,
        Self::Footstep,
        Self::Cloud,
        Self::Redstone,
        Self::Snowball,
        Self::SnowShovel,
        Self::Slime,
        Self::Heart,
        Self::Barrier,
        Self::ItemCrack,
        Self::BlockCrack,
        Self::BlockDust,
        Self::WaterDrop,
        Self::ItemTake,
        Self::MobAppearance,
    ];

    /// Converts a vanilla 1.8.9 `S2APacketParticles` wire ID (`0..=41`) to [`EnumParticleTypes`].
    #[inline]
    pub const fn from_id(id: i32) -> Option<Self> {
        if id < 0 || id >= PARTICLE_TYPE_COUNT as i32 {
            None
        } else {
            Some(Self::ALL[id as usize])
        }
    }

    /// Returns the vanilla 1.8.9 wire protocol ID (`0..=41`).
    #[inline]
    pub const fn id(self) -> i32 {
        self as u8 as i32
    }

    /// Returns the vanilla 1.8.9 string particle name (`EnumParticleTypes.getParticleName()`).
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ExplosionNormal => "explode",
            Self::ExplosionLarge => "largeexplode",
            Self::ExplosionHuge => "hugeexplosion",
            Self::FireworksSpark => "fireworksSpark",
            Self::WaterBubble => "bubble",
            Self::WaterSplash => "splash",
            Self::WaterWake => "wake",
            Self::Suspended => "suspended",
            Self::SuspendedDepth => "depthsuspend",
            Self::Crit => "crit",
            Self::CritMagic => "magicCrit",
            Self::SmokeNormal => "smoke",
            Self::SmokeLarge => "largesmoke",
            Self::Spell => "spell",
            Self::SpellInstant => "instantSpell",
            Self::SpellMob => "mobSpell",
            Self::SpellMobAmbient => "mobSpellAmbient",
            Self::SpellWitch => "witchMagic",
            Self::DripWater => "dripWater",
            Self::DripLava => "dripLava",
            Self::VillagerAngry => "angryVillager",
            Self::VillagerHappy => "happyVillager",
            Self::TownAura => "townaura",
            Self::Note => "note",
            Self::Portal => "portal",
            Self::EnchantmentTable => "enchantmenttable",
            Self::Flame => "flame",
            Self::Lava => "lava",
            Self::Footstep => "footstep",
            Self::Cloud => "cloud",
            Self::Redstone => "reddust",
            Self::Snowball => "snowballpoof",
            Self::SnowShovel => "snowshovel",
            Self::Slime => "slime",
            Self::Heart => "heart",
            Self::Barrier => "barrier",
            Self::ItemCrack => "iconcrack_",
            Self::BlockCrack => "blockcrack_",
            Self::BlockDust => "blockdust_",
            Self::WaterDrop => "droplet",
            Self::ItemTake => "take",
            Self::MobAppearance => "mobappearance",
        }
    }

    /// Resolves a particle type from its vanilla 1.8.9 string identifier.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    /// Returns `true` if vanilla 1.8.9 ignores the 16-block render range check (`shouldIgnoreRange`).
    #[inline]
    pub const fn ignore_range(self) -> bool {
        matches!(
            self,
            Self::ExplosionNormal
                | Self::ExplosionLarge
                | Self::ExplosionHuge
                | Self::MobAppearance
        )
    }

    /// Returns the number of trailing VarInt extra arguments in `S2APacketParticles` (`getArgumentCount`).
    #[inline]
    pub const fn argument_count(self) -> usize {
        match self {
            Self::ItemCrack => 2,
            Self::BlockCrack | Self::BlockDust => 1,
            _ => 0,
        }
    }

    /// Returns the vanilla texture atlas category for this particle type.
    #[inline]
    pub const fn atlas(self) -> ParticleAtlas {
        match self {
            Self::ExplosionLarge => ParticleAtlas::ExplosionAtlas,
            Self::ExplosionHuge | Self::ItemTake | Self::MobAppearance => ParticleAtlas::Special,
            Self::Footstep => ParticleAtlas::Footstep,
            // `Barrier.java` binds `Item.getItemFromBlock(Blocks.barrier)` -> `textures/items/barrier.png`.
            Self::Snowball | Self::Slime | Self::ItemCrack | Self::Barrier => {
                ParticleAtlas::ItemAtlas
            }
            Self::BlockCrack | Self::BlockDust => ParticleAtlas::TerrainAtlas,
            _ => ParticleAtlas::ParticlesSheet,
        }
    }

    /// Returns `true` if this particle natively samples `textures/particle/particles.png`.
    #[inline]
    pub const fn uses_particles_sheet(self) -> bool {
        matches!(self.atlas(), ParticleAtlas::ParticlesSheet)
    }

    /// Returns the canonical initial `particleTextureIndex` (`0..=255`) on the 16x16 `particles.png` sheet
    /// (or frame `0` on non-sheet atlases such as `ExplosionLarge`, `Barrier`, `Footstep`, `ItemTake`,
    /// and `MobAppearance` — NEVER the angry-villager thundercloud `81`).
    #[inline]
    pub const fn base_texture_index(self) -> u32 {
        match self {
            // Puff / smoke / explosion sequence starts at frame 7 and shrinks to 0 on `particles.png`.
            Self::ExplosionNormal
            | Self::SmokeNormal
            | Self::SmokeLarge
            | Self::Cloud
            | Self::Redstone
            | Self::SnowShovel => 7,
            // Firework spark animates 167 -> 160 (row 10).
            Self::FireworksSpark => 167,
            // Water bubble sits at row 2, col 0.
            Self::WaterBubble => 32,
            // Water splashes call `nextTextureIndexX()` after `EntityRainFX` (`19..=22` -> `20..=23`).
            Self::WaterSplash => 20,
            // Water ripples and rain droplets occupy row 1, cols 3..=6 (`19..=22`).
            Self::WaterWake | Self::WaterDrop => 19,
            // Tiny suspended / aura dot at row 0, col 0, and frame 0 for non-particles.png atlases.
            Self::Suspended
            | Self::SuspendedDepth
            | Self::TownAura
            | Self::Portal
            | Self::ExplosionLarge
            | Self::ExplosionHuge
            | Self::Footstep
            | Self::Snowball
            | Self::Slime
            | Self::Barrier
            | Self::ItemCrack
            | Self::BlockCrack
            | Self::BlockDust
            | Self::ItemTake
            | Self::MobAppearance => 0,
            // PvP crit and Sharpness magic crit stars (row 4, cols 1 & 2).
            Self::Crit => 65,
            Self::CritMagic => 66,
            // Standard potion spell swirls animate 135 -> 128 (row 8).
            Self::Spell | Self::SpellMob | Self::SpellMobAmbient => 135,
            // Instant / witch sparkle spells animate 151 -> 144 (row 9).
            Self::SpellInstant | Self::SpellWitch => 151,
            // Hanging drip starts at 113, falls at 112, splats at 114 (row 7).
            Self::DripWater | Self::DripLava => 113,
            // Angry villager thundercloud (row 5, col 1) — exclusively for `VillagerAngry`.
            Self::VillagerAngry => 81,
            // Happy villager green sparkle (row 5, col 2).
            Self::VillagerHappy => 82,
            // Music note (row 4, col 0).
            Self::Note => 64,
            // Standard Galactic Alphabet glyphs occupy 225..=250 (rows 14..=15).
            Self::EnchantmentTable => 225,
            // Torch / fire flame (row 3, col 0).
            Self::Flame => 48,
            // Lava pop spark (row 3, col 1).
            Self::Lava => 49,
            // Breeding / taming heart (row 5, col 0).
            Self::Heart => 80,
        }
    }

    /// Computes the authentic 1.8.9 animated `particleTextureIndex` (`0..=255`) at `(age, max_age)`
    /// (or 4x4 `explosion.png` frame `0..=15` for `ExplosionLarge`).
    ///
    /// - `variant`: per-particle static tile seed (e.g. `0..8` for `Portal`, `0..26` for
    ///   `EnchantmentTable`, `0..4` for `WaterSplash`/`WaterDrop`, or `bob_timer` for `DripWater`/`DripLava`).
    /// - `on_ground`: whether a drip particle has landed and switched to its puddle sprite (`114`).
    #[inline]
    pub const fn texture_index_at_age(
        self,
        age: u32,
        max_age: u32,
        variant: u32,
        on_ground: bool,
    ) -> u32 {
        let denom = if max_age == 0 { 1 } else { max_age };
        let step8 = (age.saturating_mul(8)) / denom;
        let rev8 = if step8 >= 7 { 0 } else { 7 - step8 };

        match self {
            // 4x4 `textures/entity/explosion.png` frame `0..=15` (`EntityLargeExplodeFX`).
            Self::ExplosionLarge => Self::large_explosion_frame(age, max_age),
            // Shrink/age across frames 7 -> 0 on `particles.png`.
            Self::ExplosionNormal
            | Self::SmokeNormal
            | Self::SmokeLarge
            | Self::Cloud
            | Self::Redstone
            | Self::SnowShovel => rev8,
            // Firework spark ages across frames 167 -> 160.
            Self::FireworksSpark => 160 + rev8,
            // Potion spell swirl ages across frames 135 -> 128.
            Self::Spell | Self::SpellMob | Self::SpellMobAmbient => 128 + rev8,
            // Instant / witch sparkle ages across frames 151 -> 144.
            Self::SpellInstant | Self::SpellWitch => 144 + rev8,
            // Drip: 113 while hanging (age < bob_timer), 112 while falling, 114 when splatted.
            Self::DripWater | Self::DripLava => {
                if on_ground {
                    114
                } else if age < variant {
                    113
                } else {
                    112
                }
            }
            // Portal uses a fixed random puff tile in 0..=7.
            Self::Portal => variant % 8,
            // Enchantment table uses a fixed random Galactic Alphabet glyph in 225..=250.
            Self::EnchantmentTable => 225 + (variant % 26),
            // `EntitySplashFX` increments `EntityRainFX`'s `19 + rand(4)` via `nextTextureIndexX()` -> `20..=23`.
            Self::WaterSplash => 20 + (variant % 4),
            // Rain droplets pick a static variant in `19..=22` (`EntityRainFX`).
            Self::WaterDrop => 19 + (variant % 4),
            // Fishing wake cycles continuously through 19..=22.
            Self::WaterWake => 19 + (age % 4),
            // Static sprites on `particles.png`.
            Self::WaterBubble => 32,
            Self::Flame => 48,
            Self::Lava => 49,
            Self::Note => 64,
            Self::Crit => 65,
            Self::CritMagic => 66,
            Self::Heart => 80,
            Self::VillagerAngry => 81,
            Self::VillagerHappy => 82,
            // Non-particles.png atlases (ItemAtlas, TerrainAtlas, Footstep, Special) & index-0 dots.
            Self::Suspended
            | Self::SuspendedDepth
            | Self::TownAura
            | Self::ExplosionHuge
            | Self::Footstep
            | Self::Snowball
            | Self::Slime
            | Self::Barrier
            | Self::ItemCrack
            | Self::BlockCrack
            | Self::BlockDust
            | Self::ItemTake
            | Self::MobAppearance => 0,
        }
    }

    /// Computes `[u_min, v_min, u_max, v_max]` on the 16x16 `particles.png` atlas for the given age.
    #[inline]
    pub const fn uv_at_age(
        self,
        age: u32,
        max_age: u32,
        variant: u32,
        on_ground: bool,
    ) -> [f32; 4] {
        particle_sheet_uv(self.texture_index_at_age(age, max_age, variant, on_ground))
    }

    /// Computes the 4x4 `explosion.png` frame index (`0..=15`) for `ExplosionLarge`
    /// (`EntityLargeExplodeFX.renderParticle`: `(int)((age + partial) * 15 / maxAge)`).
    #[inline]
    pub const fn large_explosion_frame(age: u32, max_age: u32) -> u32 {
        let denom = if max_age == 0 { 1 } else { max_age };
        let frame = (age.saturating_mul(15)) / denom;
        if frame > 15 { 15 } else { frame }
    }
}

/// Converts a 1.8.9 `particleTextureIndex` (`0..=255`) into `[u_min, v_min, u_max, v_max]`
/// on the 16x16 `textures/particle/particles.png` sprite grid, using vanilla's `0.0624375`
/// edge inset (`EntityFX.renderParticle`) to prevent bleeding into neighboring sprite tiles.
#[inline]
pub const fn particle_sheet_uv(texture_index: u32) -> [f32; 4] {
    let idx = texture_index & 0xFF;
    let col = (idx % PARTICLE_SHEET_GRID) as f32;
    let row = (idx / PARTICLE_SHEET_GRID) as f32;
    let inv = 1.0 / (PARTICLE_SHEET_GRID as f32);
    let u0 = col * inv;
    let v0 = row * inv;
    [u0, v0, u0 + 0.0624375, v0 + 0.0624375]
}

/// Converts an `EntityLargeExplodeFX` frame (`0..=15`) into `[u_min, v_min, u_max, v_max]`
/// on the 4x4 `textures/entity/explosion.png` sprite grid (`EntityLargeExplodeFX.java:42-45`).
#[inline]
pub const fn explosion_sheet_uv(frame: u32) -> [f32; 4] {
    let f = if frame > 15 { 15 } else { frame };
    let u0 = (f % 4) as f32 * 0.25;
    let v0 = (f / 4) as f32 * 0.25;
    [u0, v0, u0 + 0.24975, v0 + 0.24975]
}

/// Returns `true` if `kind` renders fullbright (emissive / self-lit even in pitch-black caves),
/// matching vanilla 1.8.9 `getBrightnessForRender` overrides in `EntityFlameFX`, `EntityLavaFX`,
/// `EntityDropParticleFX` (`DripLava`, brightness `257`), `EntityPortalFX`,
/// `EntityEnchantmentTableParticleFX`, and `EntityFirework.SparkFX`.
#[inline]
pub const fn is_fullbright_particle(kind: EnumParticleTypes) -> bool {
    matches!(
        kind,
        EnumParticleTypes::Flame
            | EnumParticleTypes::Lava
            | EnumParticleTypes::DripLava
            | EnumParticleTypes::Portal
            | EnumParticleTypes::EnchantmentTable
            | EnumParticleTypes::FireworksSpark
    )
}

/// Returns `true` if `kind` performs solid-block world collision (`noClip == false` in vanilla 1.8.9).
///
/// Verified against every `net/minecraft/client/particle/Entity*FX.java` subclass:
/// only `Portal`, `EnchantmentTable`, `Flame`, and `EntityAuraFX` (`SuspendedDepth`, `TownAura`,
/// `VillagerHappy`) set `noClip = true`.
#[inline]
const fn collides_with_world(kind: EnumParticleTypes) -> bool {
    matches!(
        kind,
        EnumParticleTypes::ExplosionNormal
            | EnumParticleTypes::FireworksSpark
            | EnumParticleTypes::WaterBubble
            | EnumParticleTypes::WaterSplash
            | EnumParticleTypes::WaterWake
            | EnumParticleTypes::Crit
            | EnumParticleTypes::CritMagic
            | EnumParticleTypes::SmokeNormal
            | EnumParticleTypes::SmokeLarge
            | EnumParticleTypes::Spell
            | EnumParticleTypes::SpellInstant
            | EnumParticleTypes::SpellMob
            | EnumParticleTypes::SpellMobAmbient
            | EnumParticleTypes::SpellWitch
            | EnumParticleTypes::DripWater
            | EnumParticleTypes::DripLava
            | EnumParticleTypes::VillagerAngry
            | EnumParticleTypes::Note
            | EnumParticleTypes::Lava
            | EnumParticleTypes::Cloud
            | EnumParticleTypes::Redstone
            | EnumParticleTypes::Snowball
            | EnumParticleTypes::SnowShovel
            | EnumParticleTypes::Slime
            | EnumParticleTypes::Heart
            | EnumParticleTypes::ItemCrack
            | EnumParticleTypes::BlockCrack
            | EnumParticleTypes::BlockDust
            | EnumParticleTypes::WaterDrop
    )
}

/// Unpacks a 24-bit `0xRRGGBB` integer color into normalized linear `[r, g, b]` channels in `[0.0, 1.0]`.
#[inline]
fn unpack_rgb24(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xFF) as f32 / 255.0,
        ((rgb >> 8) & 0xFF) as f32 / 255.0,
        (rgb & 0xFF) as f32 / 255.0,
    ]
}

/// Computes the vanilla 1.8.9 `EntityNoteFX` rainbow RGB color for a normalized pitch value in `[0.0, 1.0]`.
#[inline]
pub fn note_block_color(note_value: f32) -> [f32; 4] {
    let r = ((note_value + 0.0) * TAU).sin() * 0.65 + 0.35;
    let g = ((note_value + (1.0 / 3.0)) * TAU).sin() * 0.65 + 0.35;
    let b = ((note_value + (2.0 / 3.0)) * TAU).sin() * 0.65 + 0.35;
    [
        r.clamp(0.0, 1.0),
        g.clamp(0.0, 1.0),
        b.clamp(0.0, 1.0),
        1.0,
    ]
}

/// Single simulated vanilla 1.8.9 particle inside [`VanillaParticleEngine`].
#[derive(Debug, Clone, Copy)]
pub struct VanillaParticle {
    pub kind: EnumParticleTypes,
    pub pos: [f32; 3],
    pub prev_pos: [f32; 3],
    pub vel: [f32; 3],
    /// Orbital anchor point for `Portal` (`portalPosX/Y/Z`) and `EnchantmentTable` (`coordX/Y/Z`).
    pub origin: [f32; 3],
    pub color: [f32; 4],
    /// Initial/reference scale used by age-dependent scale curves (`Flame`, `Lava`, `Portal`, `Smoke`, etc.).
    pub base_scale: f32,
    /// Current scale before partial-tick interpolation.
    pub scale: f32,
    /// Per-tick gravity acceleration (`> 0` pulls down, `< 0` floats upward).
    pub gravity: f32,
    /// Per-tick multiplicative air drag (`0.0..=1.0`).
    pub drag: f32,
    pub age: u32,
    pub max_age: u32,
    /// Current 16x16 `particles.png` tile index (`0..=255`).
    pub texture_index: u32,
    /// Per-particle static tile seed or drip `bob_timer`.
    pub variant: u32,
    /// Set when a drip or debris particle hits a surface.
    pub on_ground: bool,
    /// Optional `S2APacketParticles` extra data (`[item_id, item_meta]` or `[block_state_id, 0]`).
    pub extra_data: [i32; 2],
    /// Random `[jitter_x, jitter_y]` in `[0.0, 3.0)` for vanilla 1/4×1/4 sub-UV cropping
    /// (`EntityFX.particleTextureJitterX/Y` used by `EntityDiggingFX` & `EntityBreakingFX`).
    pub uv_jitter: [f32; 2],
    /// Optional explicit atlas UV override `[u_min, v_min, u_max, v_max]` for `BlockCrack`,
    /// `BlockDust`, or `ItemCrack` particles when pre-resolved at spawn time.
    pub custom_uv: Option<[f32; 4]>,
    /// Optional firework fade target RGB (`EntityFirework.SparkFX.fadeColour*`).
    pub fade_color: Option<[f32; 3]>,
    /// Whether a `FireworksSpark` leaves stationary trailing sparks (`EntityFirework.SparkFX.trail`).
    pub firework_trail: bool,
    /// Whether a `FireworksSpark` twinkles/flickers (`EntityFirework.SparkFX.twinkle`).
    pub firework_twinkle: bool,
}

impl VanillaParticle {
    /// Returns the particle's current `[u_min, v_min, u_max, v_max]` rectangle
    /// (`custom_uv` if explicitly overridden, 4x4 `explosion.png` for `ExplosionLarge`,
    /// full `[0..1]` for `Footstep`, otherwise the 16x16 `particles.png` tile).
    #[inline]
    pub const fn current_uv(&self) -> [f32; 4] {
        match self.custom_uv {
            Some(uv) => uv,
            None => match self.kind {
                EnumParticleTypes::ExplosionLarge => explosion_sheet_uv(self.texture_index),
                EnumParticleTypes::Footstep => [0.0, 0.0, 1.0, 1.0],
                _ => particle_sheet_uv(self.texture_index),
            },
        }
    }

    /// Crops a resolved terrain or item atlas tile `[u_min, v_min, u_max, v_max]` into this
    /// particle's random vanilla 1/4×1/4 sub-UV square (`EntityDiggingFX` / `EntityBreakingFX`).
    #[inline]
    pub fn crop_atlas_uv(&self, tile_uv: [f32; 4]) -> [f32; 4] {
        let u_span = tile_uv[2] - tile_uv[0];
        let v_span = tile_uv[3] - tile_uv[1];
        let jx = self.uv_jitter[0].clamp(0.0, 3.0);
        let jy = self.uv_jitter[1].clamp(0.0, 3.0);
        [
            tile_uv[0] + u_span * (jx * 0.25),
            tile_uv[1] + v_span * (jy * 0.25),
            tile_uv[0] + u_span * ((jx + 1.0) * 0.25),
            tile_uv[1] + v_span * ((jy + 1.0) * 0.25),
        ]
    }

    /// Computes the interpolated billboard half-extent (`0.1 * effective_scale`) for rendering.
    #[inline]
    pub fn render_half_size(&self, partial_ticks: f32) -> f32 {
        let t = ((self.age as f32 + partial_ticks) / self.max_age.max(1) as f32).clamp(0.0, 1.0);
        if self.kind == EnumParticleTypes::FireworksSpark && self.custom_uv.is_some() {
            // `EntityFirework.OverlayFX`: central flash pulse `7.1 * sin(pi * t)`.
            return 7.1 * (t * std::f32::consts::PI).sin().max(0.0);
        }
        let effective_scale = match self.kind {
            // `EntityFlameFX`: shrinks gently to half size as it burns out.
            EnumParticleTypes::Flame => self.base_scale * (1.0 - t * t * 0.5),
            // `EntityLavaFX`: shrinks quadratically to zero.
            EnumParticleTypes::Lava => self.base_scale * (1.0 - t * t),
            // `EntityPortalFX`: swells from 0 to full size along `1 - (1 - t)^2`.
            EnumParticleTypes::Portal => {
                let inv = 1.0 - t;
                self.base_scale * (1.0 - inv * inv)
            }
            // Vanilla 32x pop-in curve (`EntitySmokeFX`, `EntityCrit2FX`, `EntityHeartFX`,
            // `EntityNoteFX`, `EntityCloudFX`, `EntityReddustFX`, `EntitySnowShovelFX`).
            EnumParticleTypes::Crit
            | EnumParticleTypes::CritMagic
            | EnumParticleTypes::SmokeNormal
            | EnumParticleTypes::SmokeLarge
            | EnumParticleTypes::VillagerAngry
            | EnumParticleTypes::Note
            | EnumParticleTypes::Cloud
            | EnumParticleTypes::Redstone
            | EnumParticleTypes::SnowShovel
            | EnumParticleTypes::Heart => self.base_scale * (t * 32.0).clamp(0.0, 1.0),
            _ => self.scale,
        };
        0.1 * effective_scale
    }

    /// Computes the interpolated RGBA color (applying fade / twinkle curves where vanilla does).
    #[inline]
    pub fn render_color(&self, partial_ticks: f32) -> [f32; 4] {
        let t = ((self.age as f32 + partial_ticks) / self.max_age.max(1) as f32).clamp(0.0, 1.0);
        let mut c = self.color;
        match self.kind {
            // `EntityFootStepFX`: `min(1.0, 2.0 - 2.0 * t^2) * 0.2`.
            EnumParticleTypes::Footstep => {
                c[3] = (2.0 - 2.0 * t * t).clamp(0.0, 1.0) * 0.2;
            }
            // `MobAppearance`: Elder Guardian spectral pulse `0.05 + 0.5 * sin(pi * t)`.
            EnumParticleTypes::MobAppearance => {
                c[3] = (0.05 + 0.5 * (t * std::f32::consts::PI).sin()).clamp(0.0, 1.0);
            }
            // `EntityFirework.SparkFX` & `EntityFirework.OverlayFX`.
            EnumParticleTypes::FireworksSpark => {
                if self.custom_uv.is_some() {
                    // `EntityFirework.OverlayFX`: fades from 0.6 down to 0.1 across 4 ticks.
                    c[3] = (0.6 - t * 0.5).clamp(0.0, 1.0);
                } else {
                    let fade = if t > 0.5 { 1.0 - (t - 0.5) } else { 1.0 };
                    let twinkle = if self.firework_twinkle
                        && self.age >= self.max_age / 3
                        && ((self.age + self.max_age) / 3) % 2 != 0
                    {
                        0.0
                    } else {
                        1.0
                    };
                    c[3] = (c[3] * fade * twinkle).clamp(0.0, 1.0);
                }
            }
            _ => {}
        }
        c
    }

    /// Performs axis-separated solid-block collision (`Y -> X -> Z`, matching `Entity.moveEntity`).
    #[inline]
    fn move_with_collision<FSolid>(&mut self, is_solid: &mut FSolid)
    where
        FSolid: FnMut(i32, i32, i32) -> bool,
    {
        // Y axis
        let bx = self.pos[0].floor() as i32;
        let bz = self.pos[2].floor() as i32;
        let dy = self.vel[1];
        if dy != 0.0 {
            let ny = self.pos[1] + dy;
            let by_new = ny.floor() as i32;
            if is_solid(bx, by_new, bz) {
                if dy < 0.0 {
                    if self.pos[1] >= (by_new + 1) as f32 {
                        self.pos[1] = (by_new + 1) as f32;
                    }
                    self.on_ground = true;
                } else {
                    if self.pos[1] < by_new as f32 {
                        self.pos[1] = by_new as f32 - 1e-4;
                    }
                    self.on_ground = false;
                }
                self.vel[1] = 0.0;
            } else {
                self.pos[1] = ny;
                self.on_ground = false;
            }
        } else {
            self.on_ground = false;
        }

        // X axis
        let by = self.pos[1].floor() as i32;
        let dx = self.vel[0];
        if dx != 0.0 {
            let nx = self.pos[0] + dx;
            let bx_new = nx.floor() as i32;
            if is_solid(bx_new, by, bz) {
                if dx > 0.0 {
                    if self.pos[0] < bx_new as f32 {
                        self.pos[0] = bx_new as f32 - 1e-4;
                    }
                } else if self.pos[0] >= (bx_new + 1) as f32 {
                    self.pos[0] = (bx_new + 1) as f32;
                }
                self.vel[0] = 0.0;
            } else {
                self.pos[0] = nx;
            }
        }

        // Z axis
        let bx = self.pos[0].floor() as i32;
        let dz = self.vel[2];
        if dz != 0.0 {
            let nz = self.pos[2] + dz;
            let bz_new = nz.floor() as i32;
            if is_solid(bx, by, bz_new) {
                if dz > 0.0 {
                    if self.pos[2] < bz_new as f32 {
                        self.pos[2] = bz_new as f32 - 1e-4;
                    }
                } else if self.pos[2] >= (bz_new + 1) as f32 {
                    self.pos[2] = (bz_new + 1) as f32;
                }
                self.vel[2] = 0.0;
            } else {
                self.pos[2] = nz;
            }
        }
    }

    /// Advances this particle by one 20 TPS tick without world geometry collision.
    /// Returns `true` if still alive.
    #[inline]
    fn tick(&mut self) -> bool {
        self.tick_with_world(&mut |_, _, _| false, &mut |_, _, _| true, 1.0)
    }

    /// Advances this particle by one 20 TPS tick with solid-block collision (`is_solid`)
    /// and water-bounds checks (`is_water` for `WaterBubble` & `Suspended`). Returns `true` if still alive.
    #[inline]
    fn tick_with_world<FSolid, FWater>(
        &mut self,
        is_solid: &mut FSolid,
        is_water: &mut FWater,
        ground_death_roll: f32,
    ) -> bool
    where
        FSolid: FnMut(i32, i32, i32) -> bool,
        FWater: FnMut(i32, i32, i32) -> bool,
    {
        self.prev_pos = self.pos;
        self.age = self.age.saturating_add(1);
        if self.age >= self.max_age {
            return false;
        }

        let frac = self.age as f32 / self.max_age.max(1) as f32;

        match self.kind {
            // `EntityCrit2FX`: move -> color shift (g *= 0.96, b *= 0.90) -> drag 0.70 -> gravity 0.02 -> ground friction.
            EnumParticleTypes::Crit | EnumParticleTypes::CritMagic => {
                self.move_with_collision(is_solid);
                self.color[1] *= 0.96;
                self.color[2] *= 0.90;
                self.vel[0] *= self.drag;
                self.vel[1] *= self.drag;
                self.vel[2] *= self.drag;
                self.vel[1] -= self.gravity;
                if self.on_ground {
                    self.vel[0] *= 0.7;
                    self.vel[2] *= 0.7;
                }
            }
            // `EntityPortalFX`: exact vanilla orbital curve converging into `self.origin`.
            EnumParticleTypes::Portal => {
                let f1 = frac;
                let curve = 1.0 - (-frac + frac * frac * 2.0);
                self.pos[0] = self.origin[0] + self.vel[0] * curve;
                self.pos[1] = self.origin[1] + self.vel[1] * curve + (1.0 - f1);
                self.pos[2] = self.origin[2] + self.vel[2] * curve;
            }
            // `EntityEnchantmentTableParticleFX`: glyph arcs from `origin + vel` into `origin` with `-1.2 * t^4` dip.
            EnumParticleTypes::EnchantmentTable => {
                let inv = 1.0 - frac;
                let dip = frac * frac * frac * frac;
                self.pos[0] = self.origin[0] + self.vel[0] * inv;
                self.pos[1] = self.origin[1] + self.vel[1] * inv - dip * 1.2;
                self.pos[2] = self.origin[2] + self.vel[2] * inv;
            }
            // `EntityDropParticleFX`: hangs for `variant` (`bob_timer = 40`) ticks, then drops under gravity `0.06`.
            // Water drips stay blue `[0.2, 0.3, 1.0]` and expire immediately on landing (engine spawns splash).
            EnumParticleTypes::DripWater | EnumParticleTypes::DripLava => {
                if self.kind == EnumParticleTypes::DripWater {
                    self.color = [0.2, 0.3, 1.0, 1.0];
                    if self.on_ground {
                        return false;
                    }
                } else {
                    // Exact `EntityDropParticleFX.java:57-59`: `40 - bobTimer` continues increasing
                    // even after `bobTimer` drops below 0 while falling, cooling lava drip to deeper red.
                    let elapsed = self.age as f32;
                    self.color[0] = 1.0;
                    self.color[1] = (16.0 / (elapsed + 16.0)).clamp(0.0, 1.0);
                    self.color[2] = (4.0 / (elapsed + 8.0)).clamp(0.0, 1.0);
                }
                if self.on_ground {
                    self.vel[0] *= 0.7;
                    self.vel[1] = 0.0;
                    self.vel[2] *= 0.7;
                } else {
                    self.vel[1] -= self.gravity;
                    if self.age < self.variant {
                        self.vel[0] *= 0.02;
                        self.vel[1] *= 0.02;
                        self.vel[2] *= 0.02;
                    }
                    self.move_with_collision(is_solid);
                    self.vel[0] *= self.drag;
                    self.vel[1] *= self.drag;
                    self.vel[2] *= self.drag;
                    if self.age >= self.variant && (self.on_ground || self.pos[1] <= 0.0) {
                        self.on_ground = true;
                        self.vel[0] *= 0.7;
                        self.vel[1] = 0.0;
                        self.vel[2] *= 0.7;
                        if self.kind == EnumParticleTypes::DripWater {
                            return false;
                        }
                    } else if self.age < self.variant {
                        self.on_ground = false;
                    }
                }
            }
            // `EntitySuspendFX.java:28-30`: underwater suspended speck dies immediately outside water.
            EnumParticleTypes::Suspended => {
                if !is_water(
                    self.pos[0].floor() as i32,
                    self.pos[1].floor() as i32,
                    self.pos[2].floor() as i32,
                ) {
                    return false;
                }
            }
            // Stationary particles (`ExplosionLarge`, `ExplosionHuge`, `Footstep`, `Barrier`, `MobAppearance`).
            EnumParticleTypes::ExplosionLarge
            | EnumParticleTypes::ExplosionHuge
            | EnumParticleTypes::Footstep
            | EnumParticleTypes::Barrier
            | EnumParticleTypes::MobAppearance => {}
            // Standard `EntityFX` integration: gravity/buoyancy -> move (with optional collision) -> drag -> ground friction.
            // Note: negative `self.gravity` produces upward float (smoke, bubble, cloud, explosion, spell).
            _ => {
                if self.kind == EnumParticleTypes::FireworksSpark && self.age > self.max_age / 2 {
                    if let Some(fade) = self.fade_color {
                        self.color[0] += (fade[0] - self.color[0]) * 0.2;
                        self.color[1] += (fade[1] - self.color[1]) * 0.2;
                        self.color[2] += (fade[2] - self.color[2]) * 0.2;
                    }
                }
                self.vel[1] -= self.gravity;
                if collides_with_world(self.kind) {
                    self.move_with_collision(is_solid);
                    // Exact vanilla `posY == prevPosY` horizontal ceiling-slide acceleration
                    // (`EntitySmokeFX`, `EntityReddustFX`, `EntitySpellParticleFX`, `EntityHeartFX`, `EntityNoteFX`).
                    if matches!(
                        self.kind,
                        EnumParticleTypes::SmokeNormal
                            | EnumParticleTypes::SmokeLarge
                            | EnumParticleTypes::Redstone
                            | EnumParticleTypes::Spell
                            | EnumParticleTypes::SpellInstant
                            | EnumParticleTypes::SpellMob
                            | EnumParticleTypes::SpellMobAmbient
                            | EnumParticleTypes::SpellWitch
                            | EnumParticleTypes::Heart
                            | EnumParticleTypes::VillagerAngry
                            | EnumParticleTypes::Note
                    ) && self.pos[1] == self.prev_pos[1]
                    {
                        self.vel[0] *= 1.1;
                        self.vel[2] *= 1.1;
                    }
                } else {
                    self.pos[0] += self.vel[0];
                    self.pos[1] += self.vel[1];
                    self.pos[2] += self.vel[2];
                }
                self.vel[0] *= self.drag;
                self.vel[1] *= self.drag;
                self.vel[2] *= self.drag;
                if self.on_ground && collides_with_world(self.kind) {
                    // Exact vanilla `EntityRainFX.java:40-43` (also inherited by `EntitySplashFX`):
                    // 50% chance to expire immediately when touching the ground!
                    if matches!(
                        self.kind,
                        EnumParticleTypes::WaterDrop | EnumParticleTypes::WaterSplash
                    ) && ground_death_roll < 0.5
                    {
                        return false;
                    }
                    self.vel[0] *= 0.7;
                    self.vel[2] *= 0.7;
                }
                // `EntityBubbleFX.java:32-34`: kill immediately if bubble leaves water.
                if self.kind == EnumParticleTypes::WaterBubble
                    && !is_water(
                        self.pos[0].floor() as i32,
                        self.pos[1].floor() as i32,
                        self.pos[2].floor() as i32,
                    )
                {
                    return false;
                }
            }
        }

        // Update animated `particles.png` sprite frame for the new age.
        self.texture_index = self
            .kind
            .texture_index_at_age(self.age, self.max_age, self.variant, self.on_ground);

        true
    }
}

/// Full vanilla 1.8.9 42-type particle engine with 4,000-particle cap, `S2APacketParticles`
/// Gaussian burst handler, per-type 20 TPS physics, and single-draw-call `particles.png` mesh builder.
#[derive(Debug, Clone)]
pub struct VanillaParticleEngine {
    particles: VecDeque<VanillaParticle>,
    rng_state: u64,
    spare_gaussian: Option<f64>,
    viewer_pos: Option<[f32; 3]>,
    /// Remaining 20 TPS ticks for the Elder Guardian jumpscare overlay (`MobAppearance`, `id == 41`),
    /// counting down from `30` to `0` (`MobAppearance.java:22`).
    pub mob_appearance_ticks: u32,
    version: u64,
    /// Per-emitter density for normal criticals, magic criticals, spells and debris.
    pub spawn_percent: [u8;4],
    spawn_remainder: [u8;4],
}

impl Default for VanillaParticleEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl VanillaParticleEngine {
    /// Creates an empty particle engine with a deterministic default PRNG seed.
    pub fn new() -> Self {
        Self::with_seed(0x9E37_79B9_7F4A_7C15)
    }

    /// Creates an empty particle engine with a custom PRNG seed.
    pub fn with_seed(seed: u64) -> Self {
        let state = if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        };
        Self {
            particles: VecDeque::with_capacity(256),
            rng_state: state,
            spare_gaussian: None,
            viewer_pos: None,
            mob_appearance_ticks: 0,
            version: 1,
            spawn_percent:[100;4],
            spawn_remainder:[0;4],
        }
    }

    /// Monotonic revision bumped whenever particles spawn, tick, or clear.
    #[inline]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Number of currently active particles (always `<= MAX_VANILLA_PARTICLES`).
    #[inline]
    pub fn len(&self) -> usize {
        self.particles.len()
    }

    /// Returns `true` if no particles are active.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    /// Clears all active particles and resets the Elder Guardian overlay timer.
    #[inline]
    pub fn clear(&mut self) {
        if !self.particles.is_empty() || self.mob_appearance_ticks != 0 {
            self.particles.clear();
            self.mob_appearance_ticks = 0;
            self.version = self.version.wrapping_add(1).max(1);
        }
    }

    /// Computes the exact vanilla 1.8.9 `MobAppearance` Elder Guardian jumpscare overlay alpha
    /// (`0.05 + 0.5 * sin(π * progress)` in `0.0..=0.55`) from [`Self::mob_appearance_ticks`] (`30` -> `0`).
    #[inline]
    pub fn mob_appearance_alpha(&self) -> f32 {
        if self.mob_appearance_ticks == 0 {
            return 0.0;
        }
        let elapsed = MOB_APPEARANCE_DURATION_TICKS
            .saturating_sub(self.mob_appearance_ticks.min(MOB_APPEARANCE_DURATION_TICKS));
        let progress = elapsed as f32 / (MOB_APPEARANCE_DURATION_TICKS as f32);
        let wave = (progress * std::f32::consts::PI).sin();
        (0.05 + 0.50 * wave).clamp(0.0, 0.55)
    }

    /// Iterates over all active particles from oldest to newest.
    #[inline]
    pub fn particles(&self) -> impl Iterator<Item = &VanillaParticle> {
        self.particles.iter()
    }

    /// Sets the optional viewer/camera position used for vanilla 16-block distance culling
    /// on short-range `S2APacketParticles` packets (`long_distance == false`).
    ///
    /// Pass `None` to disable distance culling.
    #[inline]
    pub fn set_viewer_pos(&mut self, pos: Option<[f32; 3]>) {
        self.viewer_pos = pos;
    }

    /// Returns the currently configured viewer/camera position, if any.
    #[inline]
    pub fn viewer_pos(&self) -> Option<[f32; 3]> {
        self.viewer_pos
    }

    /// Handles a vanilla 1.8.9 `S2APacketParticles` (`0x2A`) packet and spawns the exact vanilla burst.
    ///
    /// Replicates `NetHandlerPlayClient.handleParticles`:
    /// - Unknown `particle_id` or negative `count` -> ignored (returns `0`).
    /// - If `viewer_pos` is set, `!long_distance && !kind.ignore_range()`, and distance to `pos`
    ///   exceeds `16.0` blocks -> culled (returns `0`).
    /// - When `count == 0`: spawns **1** particle at `pos` with explicit velocity/parameter
    ///   `[speed * offset[0], speed * offset[1], speed * offset[2]]` (supporting vanilla RGB coloring
    ///   for `Redstone`, `SpellMob`, `SpellMobAmbient`, and pitch hue for `Note`).
    /// - When `count > 0`: spawns `count` particles (clamped to `MAX_VANILLA_PARTICLES`) around `pos`
    ///   using independent Gaussian offsets (`N(0, 1) * offset`) and Gaussian velocities (`N(0, 1) * speed`).
    ///
    /// Returns the number of particles spawned.
    pub fn handle_s2a_packet(
        &mut self,
        particle_id: i32,
        long_distance: bool,
        pos: [f32; 3],
        offset: [f32; 3],
        speed: f32,
        count: i32,
        data: &[i32],
    ) -> usize {
        let Some(kind) = EnumParticleTypes::from_id(particle_id) else {
            return 0;
        };
        if count < 0 {
            return 0;
        }

        if !long_distance && !kind.ignore_range() {
            if let Some(viewer) = self.viewer_pos {
                let dx = pos[0] - viewer[0];
                let dy = pos[1] - viewer[1];
                let dz = pos[2] - viewer[2];
                if dx * dx + dy * dy + dz * dz > VANILLA_SHORT_DISTANCE_SQ {
                    return 0;
                }
            }
        }

        if count == 0 {
            let param = [speed * offset[0], speed * offset[1], speed * offset[2]];
            self.spawn_particle_internal(kind, pos, param, data, true, None);
            return 1;
        }

        let spawn_count = (count as usize).min(MAX_VANILLA_PARTICLES);
        for _ in 0..spawn_count {
            let ox = self.next_gaussian() * offset[0];
            let oy = self.next_gaussian() * offset[1];
            let oz = self.next_gaussian() * offset[2];
            let vx = self.next_gaussian() * speed;
            let vy = self.next_gaussian() * speed;
            let vz = self.next_gaussian() * speed;

            self.spawn_particle_internal(
                kind,
                [pos[0] + ox, pos[1] + oy, pos[2] + oz],
                [vx, vy, vz],
                data,
                false,
                None,
            );
        }
        spawn_count
    }

    /// Spawns a single vanilla particle of `kind` at `pos` with initial velocity/parameter `vel`.
    pub fn spawn_particle(
        &mut self,
        kind: EnumParticleTypes,
        pos: [f32; 3],
        vel: [f32; 3],
        data: &[i32],
    ) {
        self.spawn_particle_internal(kind, pos, vel, data, false, None);
    }

    /// Spawns a single vanilla particle of `kind` with an optional pre-resolved atlas UV override
    /// (`[u_min, v_min, u_max, v_max]`) for `BlockCrack` (`37`), `BlockDust` (`38`), or
    /// `ItemCrack` (`36`).
    pub fn spawn_particle_with_uv(
        &mut self,
        kind: EnumParticleTypes,
        pos: [f32; 3],
        vel: [f32; 3],
        data: &[i32],
        uv_override: Option<[f32; 4]>,
    ) {
        self.spawn_particle_internal(kind, pos, vel, data, false, uv_override);
    }

    /// Exact `RenderGlobal.playAuxSFX(2002)` splash potion particle spawner preserving
    /// `Spell` (swirl) vs `SpellInstant` (sparkle), radial burst velocity * `vel_mult`, RGB tint,
    /// and vanilla `RenderGlobal.spawnEntityFX` 16-block (`256.0` sq) distance cull.
    pub fn spawn_colored_spell(
        &mut self,
        kind: EnumParticleTypes,
        pos: [f32; 3],
        vel: [f32; 3],
        vel_mult: f32,
        rgb: [f32; 3],
    ) {
        if !kind.ignore_range()
            && let Some(viewer) = self.viewer_pos
        {
            let dx = pos[0] - viewer[0];
            let dy = pos[1] - viewer[1];
            let dz = pos[2] - viewer[2];
            if dx * dx + dy * dy + dz * dz > VANILLA_SHORT_DISTANCE_SQ {
                return;
            }
        }
        self.spawn_particle_internal(kind, pos, vel, &[], false, None);
        if let Some(p) = self.particles.back_mut() {
            p.vel[0] *= vel_mult;
            p.vel[1] *= vel_mult;
            p.vel[2] *= vel_mult;
            p.color = [
                rgb[0].clamp(0.0, 1.0),
                rgb[1].clamp(0.0, 1.0),
                rgb[2].clamp(0.0, 1.0),
                1.0,
            ];
        }
    }

    /// Exact vanilla 1.8.9 `EntityFirework.StarterFX` burst spawner producing colored
    /// `FireworksSpark` particles (plus the central `OverlayFX` flash) for all 5 vanilla shapes:
    /// - `0` (or fallback): small ball (`speed = 0.25`, `size = 2`)
    /// - `1`: large ball (`speed = 0.5`, `size = 4`)
    /// - `2`: 5-pointed star
    /// - `3`: creeper face
    /// - `4`: upward fountain burst (`70` sparks)
    pub fn spawn_firework_burst(
        &mut self,
        pos: [f32; 3],
        shape: u8,
        colors: &[u32],
        fade_colors: &[u32],
        trail: bool,
        twinkle: bool,
    ) {
        // Exact vanilla `EntityFirework.StarterFX.onUpdate` (`EntityFirework.java:249-251`):
        // empty `Colors` falls back to `ItemDye.dyeColors[0]` (Black `1973019` = `0x1E1B1B`).
        const DEFAULT_COLORS: [u32; 1] = [0x1E_1B_1B];
        const STAR_SHAPE: &[[f64; 2]] = &[
            [0.0, 1.0],
            [0.3455, 0.309],
            [0.9511, 0.309],
            [0.3795918367346939, -0.12653061224489795],
            [0.6122448979591837, -0.8040816326530612],
            [0.0, -0.35918367346938773],
        ];
        const CREEPER_SHAPE: &[[f64; 2]] = &[
            [0.0, 0.2],
            [0.2, 0.2],
            [0.2, 0.6],
            [0.6, 0.6],
            [0.6, 0.2],
            [0.2, 0.2],
            [0.2, 0.0],
            [0.4, 0.0],
            [0.4, -0.6],
            [0.2, -0.6],
            [0.2, -0.4],
            [0.0, -0.4],
        ];

        let palette = if colors.is_empty() {
            &DEFAULT_COLORS[..]
        } else {
            colors
        };

        match shape {
            1 => self.spawn_firework_ball(pos, 0.5, 4, palette, fade_colors, trail, twinkle),
            2 => self.spawn_firework_shaped(
                pos,
                0.5,
                STAR_SHAPE,
                palette,
                fade_colors,
                trail,
                twinkle,
                false,
            ),
            3 => self.spawn_firework_shaped(
                pos,
                0.5,
                CREEPER_SHAPE,
                palette,
                fade_colors,
                trail,
                twinkle,
                true,
            ),
            4 => self.spawn_firework_spread_burst(pos, palette, fade_colors, trail, twinkle),
            _ => self.spawn_firework_ball(pos, 0.25, 2, palette, fade_colors, trail, twinkle),
        }

        // Vanilla `EntityFirework.OverlayFX`: brief colored central flash on `particles.png` `[0.25..0.5, 0.125..0.375]`.
        let flash_rgb = unpack_rgb24(palette[0]);
        self.push_particle(VanillaParticle {
            kind: EnumParticleTypes::FireworksSpark,
            pos,
            prev_pos: pos,
            vel: [0.0, 0.0, 0.0],
            origin: pos,
            color: [flash_rgb[0], flash_rgb[1], flash_rgb[2], 0.6],
            base_scale: 71.0,
            scale: 71.0,
            gravity: 0.0,
            drag: 1.0,
            age: 0,
            max_age: 4,
            texture_index: 167,
            variant: 0,
            on_ground: false,
            extra_data: [0, 0],
            uv_jitter: [0.0, 0.0],
            custom_uv: Some([0.25, 0.125, 0.5, 0.375]),
            fade_color: None,
            firework_trail: false,
            firework_twinkle: false,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_firework_ball(
        &mut self,
        pos: [f32; 3],
        speed: f64,
        size: i32,
        colors: &[u32],
        fade_colors: &[u32],
        trail: bool,
        twinkle: bool,
    ) {
        for y in -size..=size {
            for x in -size..=size {
                for z in -size..=size {
                    if x.abs() != size && y.abs() != size && z.abs() != size {
                        continue;
                    }
                    let dx = x as f64 + (self.next_f64() - self.next_f64()) * 0.5;
                    let dy = y as f64 + (self.next_f64() - self.next_f64()) * 0.5;
                    let dz = z as f64 + (self.next_f64() - self.next_f64()) * 0.5;
                    let norm = ((dx * dx + dy * dy + dz * dz).sqrt() / speed
                        + self.next_gaussian() as f64 * 0.05)
                        .max(1e-4);
                    self.spawn_firework_spark(
                        pos,
                        [(dx / norm) as f32, (dy / norm) as f32, (dz / norm) as f32],
                        colors,
                        fade_colors,
                        trail,
                        twinkle,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_firework_shaped(
        &mut self,
        pos: [f32; 3],
        speed: f64,
        shape: &[[f64; 2]],
        colors: &[u32],
        fade_colors: &[u32],
        trail: bool,
        twinkle: bool,
        keep_shape: bool,
    ) {
        let x0 = shape[0][0];
        let y0 = shape[0][1];
        self.spawn_firework_spark(
            pos,
            [(x0 * speed) as f32, (y0 * speed) as f32, 0.0],
            colors,
            fade_colors,
            trail,
            twinkle,
        );
        let base_angle = self.next_f32() as f64 * std::f64::consts::PI;
        let spread = if keep_shape { 0.034 } else { 0.34 };

        for i in 0..3 {
            let angle = base_angle + (i as f64) * std::f64::consts::PI * spread;
            let mut prev_x = x0;
            let mut prev_y = y0;

            for pt in &shape[1..] {
                let next_x = pt[0];
                let next_y = pt[1];

                for step in 1..=4 {
                    let frac = step as f64 * 0.25;
                    let mut vx = (prev_x + (next_x - prev_x) * frac) * speed;
                    let vy = (prev_y + (next_y - prev_y) * frac) * speed;
                    let vz = vx * angle.sin();
                    vx *= angle.cos();

                    for sign in [-1.0_f64, 1.0_f64] {
                        self.spawn_firework_spark(
                            pos,
                            [(vx * sign) as f32, vy as f32, (vz * sign) as f32],
                            colors,
                            fade_colors,
                            trail,
                            twinkle,
                        );
                    }
                }

                prev_x = next_x;
                prev_y = next_y;
            }
        }
    }

    fn spawn_firework_spread_burst(
        &mut self,
        pos: [f32; 3],
        colors: &[u32],
        fade_colors: &[u32],
        trail: bool,
        twinkle: bool,
    ) {
        let bias_x = self.next_gaussian() as f64 * 0.05;
        let bias_z = self.next_gaussian() as f64 * 0.05;
        for _ in 0..70 {
            let vx = self.next_gaussian() as f64 * 0.15 + bias_x;
            let vz = self.next_gaussian() as f64 * 0.15 + bias_z;
            let vy = self.next_f64() * 0.5;
            self.spawn_firework_spark(
                pos,
                [vx as f32, vy as f32, vz as f32],
                colors,
                fade_colors,
                trail,
                twinkle,
            );
        }
    }

    fn spawn_firework_spark(
        &mut self,
        pos: [f32; 3],
        vel: [f32; 3],
        colors: &[u32],
        fade_colors: &[u32],
        trail: bool,
        twinkle: bool,
    ) {
        let rgb = unpack_rgb24(colors[(self.next_u64() as usize) % colors.len()]);
        let fade_color = if fade_colors.is_empty() {
            None
        } else {
            Some(unpack_rgb24(
                fade_colors[(self.next_u64() as usize) % fade_colors.len()],
            ))
        };
        let base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75;
        let max_age = 48 + (self.next_u64() % 12) as u32;
        let uv_jitter = [self.next_f32() * 3.0, self.next_f32() * 3.0];
        let texture_index =
            EnumParticleTypes::FireworksSpark.texture_index_at_age(0, max_age, 0, false);

        self.push_particle(VanillaParticle {
            kind: EnumParticleTypes::FireworksSpark,
            pos,
            prev_pos: pos,
            vel,
            origin: pos,
            color: [rgb[0], rgb[1], rgb[2], 0.99],
            base_scale,
            scale: base_scale,
            gravity: 0.004,
            drag: 0.91,
            age: 0,
            max_age,
            texture_index,
            variant: 0,
            on_ground: false,
            extra_data: [0, 0],
            uv_jitter,
            custom_uv: None,
            fade_color,
            firework_trail: trail,
            firework_twinkle: twinkle,
        });
    }

    /// Advances all active particles by one 20 TPS tick.
    ///
    /// Applies per-type physics (gravity, buoyancy, drag, orbital attraction, color fade,
    /// animated sprite frames), ticks [`Self::mob_appearance_ticks`], spawns `ExplosionLarge`
    /// sub-bursts from active `ExplosionHuge` emitters, spawns `WaterSplash` on `DripWater`
    /// landing/expiry, and evicts expired particles.
    pub fn tick(&mut self) {
        self.tick_with_ground(|_, _, _| false);
    }

    /// Advances all active particles by one 20 TPS tick with an optional solid-block collision
    /// query `is_solid(bx, by, bz)`. Delegates to [`Self::tick_with_world`] with `is_water`
    /// always returning `true` for backwards compatibility.
    pub fn tick_with_ground<F>(&mut self, is_solid: F)
    where
        F: FnMut(i32, i32, i32) -> bool,
    {
        self.tick_with_world(is_solid, |_, _, _| true);
    }

    /// Advances all active particles by one 20 TPS tick with world solid-block collision
    /// (`is_solid(bx, by, bz)`) and water-bounds checks (`is_water(bx, by, bz)` for
    /// [`EnumParticleTypes::WaterBubble`]).
    pub fn tick_with_world<FSolid, FWater>(&mut self, mut is_solid: FSolid, mut is_water: FWater)
    where
        FSolid: FnMut(i32, i32, i32) -> bool,
        FWater: FnMut(i32, i32, i32) -> bool,
    {
        self.mob_appearance_ticks = self.mob_appearance_ticks.saturating_sub(1);

        let mut huge_emitters: Vec<([f32; 3], f32)> = Vec::new();
        let mut drip_water_splashes: Vec<[f32; 3]> = Vec::new();
        let mut lava_smoke_candidates: Vec<([f32; 3], [f32; 3], f32)> = Vec::new();
        let mut firework_trails: Vec<([f32; 3], [f32; 4], Option<[f32; 3]>, bool)> = Vec::new();

        for p in &self.particles {
            if p.kind == EnumParticleTypes::ExplosionHuge && p.age < p.max_age {
                let frac = p.age as f32 / p.max_age.max(1) as f32;
                huge_emitters.push((p.pos, frac));
            } else if p.kind == EnumParticleTypes::Lava && p.age < p.max_age {
                // Vanilla `EntityLavaFX.onUpdate`: `if (rand.nextFloat() > age / maxAge)` spawn `SmokeNormal`.
                let frac = p.age as f32 / p.max_age.max(1) as f32;
                lava_smoke_candidates.push((p.pos, p.vel, frac));
            }
        }

        let had_particles = !self.particles.is_empty();
        let mut rng_state = self.rng_state;
        self.particles.retain_mut(|p| {
            let was_drip_water = p.kind == EnumParticleTypes::DripWater;
            // Advance deterministic xorshift64* roll for `EntityRainFX.java:41` (`Math.random() < 0.5`).
            let ground_roll = if matches!(
                p.kind,
                EnumParticleTypes::WaterDrop | EnumParticleTypes::WaterSplash
            ) {
                rng_state ^= rng_state >> 12;
                rng_state ^= rng_state << 25;
                rng_state ^= rng_state >> 27;
                let mixed = rng_state.wrapping_mul(0x2545_F491_4F6C_DD1D);
                ((mixed >> 40) as f32) * (1.0 / ((1u32 << 24) as f32))
            } else {
                1.0
            };
            let alive = p.tick_with_world(&mut is_solid, &mut is_water, ground_roll);
            if was_drip_water && !alive && (p.on_ground || p.age >= p.variant) {
                drip_water_splashes.push([p.pos[0], p.pos[1].max(0.0), p.pos[2]]);
            }
            if alive
                && p.kind == EnumParticleTypes::FireworksSpark
                && p.firework_trail
                && p.age < p.max_age / 2
                && (p.age + p.max_age) % 2 == 0
            {
                firework_trails.push((p.pos, p.color, p.fade_color, p.firework_twinkle));
            }
            alive
        });
        self.rng_state = rng_state;
        if had_particles {
            self.version = self.version.wrapping_add(1).max(1);
        }

        // Vanilla `EntityHugeExplodeFX.onUpdate`: spawn 6 `ExplosionLarge` puffs within ±4.0 blocks
        // with `vx = timeSinceStart / maximumTime`.
        for (center, frac) in huge_emitters {
            for _ in 0..6 {
                let px = center[0] + (self.next_f32() - self.next_f32()) * 4.0;
                let py = center[1] + (self.next_f32() - self.next_f32()) * 4.0;
                let pz = center[2] + (self.next_f32() - self.next_f32()) * 4.0;
                self.spawn_particle_internal(
                    EnumParticleTypes::ExplosionLarge,
                    [px, py, pz],
                    [frac, 0.0, 0.0],
                    &[],
                    false,
                    None,
                );
            }
        }

        // Vanilla `EntityDropParticleFX.onUpdate`: water drip spawns splash droplets on landing.
        for landing_pos in drip_water_splashes {
            self.spawn_particle_internal(
                EnumParticleTypes::WaterSplash,
                landing_pos,
                [0.0, 0.0, 0.0],
                &[],
                false,
                None,
            );
        }

        // Vanilla `EntityLavaFX.onUpdate`: lava sparks leave a rising `SmokeNormal` trail.
        for (lava_pos, lava_vel, frac) in lava_smoke_candidates {
            if self.next_f32() > frac {
                self.spawn_particle_internal(
                    EnumParticleTypes::SmokeNormal,
                    lava_pos,
                    lava_vel,
                    &[],
                    false,
                    None,
                );
            }
        }

        // Vanilla `EntityFirework.SparkFX.onUpdate`: spawn stationary fading trail sparks at `age = max_age / 2`.
        for (tpos, tcolor, tfade, ttwinkle) in firework_trails {
            let base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75;
            let max_age = 48 + (self.next_u64() % 12) as u32;
            let age = max_age / 2;
            let uv_jitter = [self.next_f32() * 3.0, self.next_f32() * 3.0];
            let texture_index =
                EnumParticleTypes::FireworksSpark.texture_index_at_age(age, max_age, 0, false);
            self.push_particle(VanillaParticle {
                kind: EnumParticleTypes::FireworksSpark,
                pos: tpos,
                prev_pos: tpos,
                vel: [0.0, 0.0, 0.0],
                origin: tpos,
                color: [tcolor[0], tcolor[1], tcolor[2], 0.99],
                base_scale,
                scale: base_scale,
                gravity: 0.004,
                drag: 0.91,
                age,
                max_age,
                texture_index,
                variant: 0,
                on_ground: false,
                extra_data: [0, 0],
                uv_jitter,
                custom_uv: None,
                fade_color: tfade,
                firework_trail: false,
                firework_twinkle: ttwinkle,
            });
        }
    }

    /// Returns `true` if `kind` natively renders from the 16x16 `particles.png` sheet.
    ///
    /// Excludes all non-`particles.png` atlases so they never draw wrong/fallback sprites:
    /// - `ExplosionLarge` (`1`): 4x4 `textures/entity/explosion.png` (`build_explosion_mesh`)
    /// - `ExplosionHuge` (`2`): invisible emitter spawning `ExplosionLarge` puffs
    /// - `Footstep` (`28`): horizontal ground quad using `textures/particle/footprint.png` (`build_footstep_mesh`)
    /// - `Snowball` (`31`), `Slime` (`33`), `Barrier` (`35`), `ItemCrack` (`36`): item atlas (`build_item_crack_mesh`)
    /// - `BlockCrack` (`37`) & `BlockDust` (`38`): terrain atlas (`build_terrain_crack_mesh`)
    /// - `ItemTake` (`40`): `EntityPickupFX` special entity animation
    /// - `MobAppearance` (`41`): Elder Guardian jumpscare overlay (`mob_appearance_ticks`, NEVER thundercloud `81`)
    #[inline]
    pub const fn is_sheet_renderable(kind: EnumParticleTypes) -> bool {
        matches!(kind.atlas(), ParticleAtlas::ParticlesSheet)
    }

    /// Builds camera-facing billboard quads for all `particles.png`-compatible active particles,
    /// ready to draw in a single GPU draw call.
    ///
    /// Automatically excludes the invisible `ExplosionHuge` emitter (`id == 2`, which emits
    /// `ExplosionLarge` puffs on `tick()`) as well as terrain-atlas (`BlockCrack` / `BlockDust`)
    /// and item-atlas (`ItemCrack` / `Snowball` / `Slime`) breaking particles so they are rendered
    /// with their real atlas UVs via [`Self::build_terrain_crack_mesh`] and
    /// [`Self::build_item_crack_mesh`] instead of a tiny `particles.png` index-0 dot.
    ///
    /// Each particle appends 4 [`ParticleVertex`] vertices and 6 `u32` CCW triangle indices
    /// (`cam_right × cam_up` pointing toward the camera). Positions, sizes, and fade colors are
    /// smoothly interpolated using `partial_ticks` in `[0.0, 1.0]`.
    pub fn build_particle_sheet_mesh(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) {
        self.build_particles_mesh_lit(
            cam_right,
            cam_up,
            partial_ticks,
            |_, _, _| [1.0, 1.0, 1.0],
            verts,
            indices,
        );
    }

    /// Builds camera-facing billboard quads for all `particles.png`-compatible active particles
    /// with per-particle world lighting baked into `ParticleVertex.color.rgb`.
    ///
    /// Fullbright emissive particles ([`is_fullbright_particle`]: `Flame`, `Lava`, `Portal`,
    /// `EnchantmentTable`, `FireworksSpark`) multiply by `[1.0, 1.0, 1.0]` so they stay bright
    /// in pitch-black caves; all other particles multiply by
    /// `sample_light_rgb(px.floor() as i32, py.floor() as i32, pz.floor() as i32)`.
    pub fn build_particles_mesh_lit<F>(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        mut sample_light_rgb: F,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) where
        F: FnMut(i32, i32, i32) -> [f32; 3],
    {
        let t = partial_ticks.clamp(0.0, 1.0);
        let right = Vec3::from(cam_right);
        let up = Vec3::from(cam_up);

        verts.reserve(self.particles.len() * 4);
        indices.reserve(self.particles.len() * 6);

        for p in &self.particles {
            if !Self::is_sheet_renderable(p.kind) {
                continue;
            }

            let uv_rect = p.current_uv();
            let mut color = p.render_color(t);
            let light = if is_fullbright_particle(p.kind) {
                [1.0, 1.0, 1.0]
            } else {
                sample_light_rgb(
                    p.pos[0].floor() as i32,
                    p.pos[1].floor() as i32,
                    p.pos[2].floor() as i32,
                )
            };
            color[0] *= light[0];
            color[1] *= light[1];
            color[2] *= light[2];
            Self::append_billboard_quad(p, right, up, t, uv_rect, color, verts, indices);
        }
    }

    /// Builds camera-facing billboard quads for terrain-atlas crack and dust particles
    /// (`EnumParticleTypes::BlockCrack` = `37`, `EnumParticleTypes::BlockDust` = `38`).
    ///
    /// `resolve_block_uv_and_tint` maps each particle's `block_state_id` (`p.extra_data[0]`) to
    /// `Some((tile_uv, tint_rgb))` in the terrain block atlas (or `None` to skip). Unless the
    /// particle already carries `custom_uv`, `tile_uv` is cropped to its random vanilla 1/4×1/4
    /// sub-UV square via [`VanillaParticle::crop_atlas_uv`], and `tint_rgb` multiplies the
    /// particle's `0.6` RGB shading (`EntityDiggingFX`).
    pub fn build_terrain_crack_mesh<F>(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
        resolve_block_uv_and_tint: F,
    ) where
        F: FnMut(i32) -> Option<([f32; 4], [f32; 3])>,
    {
        self.build_terrain_crack_mesh_lit(
            cam_right,
            cam_up,
            partial_ticks,
            verts,
            indices,
            resolve_block_uv_and_tint,
            |_, _, _| [1.0, 1.0, 1.0],
        );
    }

    /// Lit variant of [`Self::build_terrain_crack_mesh`], multiplying each particle's RGB by
    /// `sample_light_rgb(px.floor() as i32, py.floor() as i32, pz.floor() as i32)` (or
    /// `[1.0, 1.0, 1.0]` if [`is_fullbright_particle`] is true).
    #[allow(clippy::too_many_arguments)]
    pub fn build_terrain_crack_mesh_lit<FTile, FLight>(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
        mut tile_lookup: FTile,
        mut sample_light_rgb: FLight,
    ) where
        FTile: FnMut(i32) -> Option<([f32; 4], [f32; 3])>,
        FLight: FnMut(i32, i32, i32) -> [f32; 3],
    {
        let t = partial_ticks.clamp(0.0, 1.0);
        let right = Vec3::from(cam_right);
        let up = Vec3::from(cam_up);

        for p in &self.particles {
            if !matches!(
                p.kind,
                EnumParticleTypes::BlockCrack | EnumParticleTypes::BlockDust
            ) {
                continue;
            }
            let (uv_rect, tint_rgb) = if let Some(override_uv) = p.custom_uv {
                let tint = tile_lookup(p.extra_data[0])
                    .map(|(_, rgb)| rgb)
                    .unwrap_or([1.0, 1.0, 1.0]);
                (override_uv, tint)
            } else if let Some((tile_uv, rgb)) = tile_lookup(p.extra_data[0]) {
                (p.crop_atlas_uv(tile_uv), rgb)
            } else {
                continue;
            };

            let light = if is_fullbright_particle(p.kind) {
                [1.0, 1.0, 1.0]
            } else {
                sample_light_rgb(
                    p.pos[0].floor() as i32,
                    p.pos[1].floor() as i32,
                    p.pos[2].floor() as i32,
                )
            };
            let mut color = p.render_color(t);
            color[0] *= tint_rgb[0] * light[0];
            color[1] *= tint_rgb[1] * light[1];
            color[2] *= tint_rgb[2] * light[2];

            Self::append_billboard_quad(p, right, up, t, uv_rect, color, verts, indices);
        }
    }

    /// Builds camera-facing billboard quads for item-atlas particles
    /// (`EnumParticleTypes::ItemCrack` = `36`, `Snowball` = `31`, `Slime` = `33`, `Barrier` = `35`).
    ///
    /// `resolve_item_uv` maps `(item_id, item_meta)` — `(p.extra_data[0], p.extra_data[1])` for
    /// `ItemCrack`, `(332, 0)` for `Snowball`, `(341, 0)` for `Slime`, `(166, 0)` for `Barrier` —
    /// to `Some(tile_uv)` in the item texture atlas (or `None` to skip). Breaking crumbs crop to
    /// their random vanilla 1/4×1/4 sub-UV square (`EntityBreakingFX`), whereas `Barrier` renders
    /// the full uncropped `items/barrier.png` tile (`Barrier.java:27-30`).
    pub fn build_item_crack_mesh<F>(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
        resolve_item_uv: F,
    ) where
        F: FnMut(i32, i32) -> Option<[f32; 4]>,
    {
        self.build_item_crack_mesh_lit(
            cam_right,
            cam_up,
            partial_ticks,
            verts,
            indices,
            resolve_item_uv,
            |_, _, _| [1.0, 1.0, 1.0],
        );
    }

    /// Lit variant of [`Self::build_item_crack_mesh`], multiplying each particle's RGB by
    /// `sample_light_rgb(px.floor() as i32, py.floor() as i32, pz.floor() as i32)` (or
    /// `[1.0, 1.0, 1.0]` if [`is_fullbright_particle`] is true).
    #[allow(clippy::too_many_arguments)]
    pub fn build_item_crack_mesh_lit<FTile, FLight>(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
        mut tile_lookup: FTile,
        mut sample_light_rgb: FLight,
    ) where
        FTile: FnMut(i32, i32) -> Option<[f32; 4]>,
        FLight: FnMut(i32, i32, i32) -> [f32; 3],
    {
        let t = partial_ticks.clamp(0.0, 1.0);
        let right = Vec3::from(cam_right);
        let up = Vec3::from(cam_up);

        for p in &self.particles {
            let (item_id, item_meta, full_tile) = match p.kind {
                EnumParticleTypes::ItemCrack => (p.extra_data[0], p.extra_data[1], false),
                EnumParticleTypes::Snowball => (332, 0, false),
                EnumParticleTypes::Slime => (341, 0, false),
                EnumParticleTypes::Barrier => (166, 0, true),
                _ => continue,
            };
            let uv_rect = if let Some(override_uv) = p.custom_uv {
                override_uv
            } else if let Some(tile_uv) = tile_lookup(item_id, item_meta) {
                if full_tile {
                    tile_uv
                } else {
                    p.crop_atlas_uv(tile_uv)
                }
            } else {
                continue;
            };

            let light = if is_fullbright_particle(p.kind) {
                [1.0, 1.0, 1.0]
            } else {
                sample_light_rgb(
                    p.pos[0].floor() as i32,
                    p.pos[1].floor() as i32,
                    p.pos[2].floor() as i32,
                )
            };
            let mut color = p.render_color(t);
            color[0] *= light[0];
            color[1] *= light[1];
            color[2] *= light[2];
            Self::append_billboard_quad(p, right, up, t, uv_rect, color, verts, indices);
        }
    }

    /// Builds camera-facing billboard quads for `ExplosionLarge` (`id == 1`) particles bound to
    /// vanilla's 4x4 `textures/entity/explosion.png` atlas (`EntityLargeExplodeFX.renderParticle`).
    pub fn build_explosion_mesh(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) {
        let t = partial_ticks.clamp(0.0, 1.0);
        let right = Vec3::from(cam_right);
        let up = Vec3::from(cam_up);

        for p in &self.particles {
            if p.kind != EnumParticleTypes::ExplosionLarge {
                continue;
            }
            let frame = (((p.age as f32 + t) * 15.0) / p.max_age.max(1) as f32) as u32;
            if frame > 15 {
                continue;
            }
            let uv_rect = explosion_sheet_uv(frame);
            let color = p.render_color(t);
            Self::append_billboard_quad(p, right, up, t, uv_rect, color, verts, indices);
        }
    }

    /// Builds horizontal ground-aligned quads for `Footstep` (`id == 28`) particles bound to
    /// vanilla's `textures/particle/footprint.png` (`EntityFootStepFX.renderParticle`) at full
    /// brightness (`light = 1.0`).
    ///
    /// For world-lit footsteps that darken in caves (`EntityFootStepFX.java:42`), see
    /// [`Self::build_footstep_mesh_lit`].
    pub fn build_footstep_mesh(
        &self,
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) {
        self.build_footstep_mesh_lit(partial_ticks, |_, _, _| 1.0, verts, indices);
    }

    /// World-light-aware variant of [`Self::build_footstep_mesh`] matching `EntityFootStepFX.java:42`
    /// (`this.worldObj.getLightBrightness(new BlockPos(this))`).
    ///
    /// `light_at(x, y, z)` returns the normalized light brightness (`lightBrightnessTable[max(bl, sl)]`
    /// in `0.0..=1.0`), multiplying each footstep quad's RGB so footsteps darken naturally in caves.
    pub fn build_footstep_mesh_lit(
        &self,
        partial_ticks: f32,
        mut light_at: impl FnMut(f32, f32, f32) -> f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) {
        let t = partial_ticks.clamp(0.0, 1.0);
        const HALF: f32 = 0.125;

        for p in &self.particles {
            if p.kind != EnumParticleTypes::Footstep {
                continue;
            }
            let [x, y, z] = p.pos;
            let light = light_at(x, y, z).clamp(0.0, 1.0);
            let mut color = p.render_color(t);
            color[0] *= light;
            color[1] *= light;
            color[2] *= light;
            let fy = y + 0.005;
            let base = verts.len() as u32;
            verts.extend_from_slice(&[
                ParticleVertex {
                    pos: [x - HALF, fy, z + HALF],
                    uv: [0.0, 1.0],
                    color,
                },
                ParticleVertex {
                    pos: [x + HALF, fy, z + HALF],
                    uv: [1.0, 1.0],
                    color,
                },
                ParticleVertex {
                    pos: [x + HALF, fy, z - HALF],
                    uv: [1.0, 0.0],
                    color,
                },
                ParticleVertex {
                    pos: [x - HALF, fy, z - HALF],
                    uv: [0.0, 0.0],
                    color,
                },
            ]);
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    /// Single-pass unified lit builder for ALL 5 vanilla particle draw layers (`particles.png`
    /// sheet, terrain block cracks/block-atlas item cracks, item-atlas item cracks, 4×4
    /// `explosion.png`, and ground-aligned `footprint.png`).
    ///
    /// Replaces 6 separate linear scans over `self.particles` with ONE pass and ONE shared
    /// world-light cache while producing 100% identical quads per draw layer!
    #[allow(clippy::too_many_arguments)]
    pub fn build_all_layers_lit<FBlockTile, FItemTile, FLightRgb, FFootLight>(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        mut block_tile_lookup: FBlockTile,
        mut item_tile_lookup: FItemTile,
        mut sample_light_rgb: FLightRgb,
        mut foot_light_at: FFootLight,
        terrain_verts: &mut Vec<ParticleVertex>,
        terrain_indices: &mut Vec<u32>,
        sheet_verts: &mut Vec<ParticleVertex>,
        sheet_indices: &mut Vec<u32>,
        item_verts: &mut Vec<ParticleVertex>,
        item_indices: &mut Vec<u32>,
        exp_verts: &mut Vec<ParticleVertex>,
        exp_indices: &mut Vec<u32>,
        foot_verts: &mut Vec<ParticleVertex>,
        foot_indices: &mut Vec<u32>,
    ) where
        FBlockTile: FnMut(i32) -> Option<([f32; 4], [f32; 3])>,
        FItemTile: FnMut(i32, i32) -> Option<([f32; 4], bool /* uses_item_atlas */)>,
        FLightRgb: FnMut(i32, i32, i32) -> [f32; 3],
        FFootLight: FnMut(f32, f32, f32) -> f32,
    {
        if self.particles.is_empty() {
            return;
        }
        let t = partial_ticks.clamp(0.0, 1.0);
        let right = Vec3::from(cam_right);
        let up = Vec3::from(cam_up);
        const FOOT_HALF: f32 = 0.125;
        let mut last_blk = [i32::MIN; 3];
        let mut last_light = [1.0f32; 3];
        let mut sample_light_cached = |pos: [f32; 3]| -> [f32; 3] {
            let b = [
                pos[0].floor() as i32,
                pos[1].floor() as i32,
                pos[2].floor() as i32,
            ];
            if b == last_blk {
                last_light
            } else {
                let l = sample_light_rgb(b[0], b[1], b[2]);
                last_blk = b;
                last_light = l;
                l
            }
        };
        let (slice_a, slice_b) = self.particles.as_slices();

        for slice in [slice_a, slice_b] {
            for p in slice {
                match p.kind {
                    EnumParticleTypes::ExplosionLarge => {
                        let frame = (((p.age as f32 + t) * 15.0) / p.max_age.max(1) as f32) as u32;
                        if frame <= 15 {
                            let uv_rect = explosion_sheet_uv(frame);
                            let color = p.render_color(t);
                            Self::append_billboard_quad(
                                p, right, up, t, uv_rect, color, exp_verts, exp_indices,
                            );
                        }
                    }
                    EnumParticleTypes::Footstep => {
                        let [x, y, z] = p.pos;
                        let light = foot_light_at(x, y, z).clamp(0.0, 1.0);
                        let mut color = p.render_color(t);
                        color[0] *= light;
                        color[1] *= light;
                        color[2] *= light;
                        let fy = y + 0.005;
                        let base = foot_verts.len() as u32;
                        foot_verts.extend_from_slice(&[
                            ParticleVertex {
                                pos: [x - FOOT_HALF, fy, z + FOOT_HALF],
                                uv: [0.0, 1.0],
                                color,
                            },
                            ParticleVertex {
                                pos: [x + FOOT_HALF, fy, z + FOOT_HALF],
                                uv: [1.0, 1.0],
                                color,
                            },
                            ParticleVertex {
                                pos: [x + FOOT_HALF, fy, z - FOOT_HALF],
                                uv: [1.0, 0.0],
                                color,
                            },
                            ParticleVertex {
                                pos: [x - FOOT_HALF, fy, z - FOOT_HALF],
                                uv: [0.0, 0.0],
                                color,
                            },
                        ]);
                        foot_indices.extend_from_slice(&[
                            base,
                            base + 1,
                            base + 2,
                            base,
                            base + 2,
                            base + 3,
                        ]);
                    }
                    EnumParticleTypes::BlockCrack | EnumParticleTypes::BlockDust => {
                        let (uv_rect, tint_rgb) = if let Some(override_uv) = p.custom_uv {
                            let tint = block_tile_lookup(p.extra_data[0])
                                .map(|(_, rgb)| rgb)
                                .unwrap_or([1.0, 1.0, 1.0]);
                            (override_uv, tint)
                        } else if let Some((tile_uv, rgb)) = block_tile_lookup(p.extra_data[0]) {
                            (p.crop_atlas_uv(tile_uv), rgb)
                        } else {
                            continue;
                        };
                        let light = sample_light_cached(p.pos);
                        let mut color = p.render_color(t);
                        color[0] *= tint_rgb[0] * light[0];
                        color[1] *= tint_rgb[1] * light[1];
                        color[2] *= tint_rgb[2] * light[2];
                        Self::append_billboard_quad(
                            p,
                            right,
                            up,
                            t,
                            uv_rect,
                            color,
                            terrain_verts,
                            terrain_indices,
                        );
                    }
                    EnumParticleTypes::ItemCrack
                    | EnumParticleTypes::Snowball
                    | EnumParticleTypes::Slime
                    | EnumParticleTypes::Barrier => {
                        let (item_id, item_meta, full_tile) = match p.kind {
                            EnumParticleTypes::ItemCrack => {
                                (p.extra_data[0], p.extra_data[1], false)
                            }
                            EnumParticleTypes::Snowball => (332, 0, false),
                            EnumParticleTypes::Slime => (341, 0, false),
                            EnumParticleTypes::Barrier => (166, 0, true),
                            _ => unreachable!(),
                        };
                        let Some((tile_uv, uses_item_atlas)) =
                            item_tile_lookup(item_id, item_meta)
                        else {
                            continue;
                        };
                        let uv_rect = if let Some(override_uv) = p.custom_uv {
                            override_uv
                        } else if full_tile {
                            tile_uv
                        } else {
                            p.crop_atlas_uv(tile_uv)
                        };
                        let light = sample_light_cached(p.pos);
                        let mut color = p.render_color(t);
                        color[0] *= light[0];
                        color[1] *= light[1];
                        color[2] *= light[2];
                        if uses_item_atlas {
                            Self::append_billboard_quad(
                                p, right, up, t, uv_rect, color, item_verts, item_indices,
                            );
                        } else {
                            Self::append_billboard_quad(
                                p,
                                right,
                                up,
                                t,
                                uv_rect,
                                color,
                                terrain_verts,
                                terrain_indices,
                            );
                        }
                    }
                    kind if Self::is_sheet_renderable(kind) => {
                        let uv_rect = p.current_uv();
                        let mut color = p.render_color(t);
                        if !is_fullbright_particle(kind) {
                            let light = sample_light_cached(p.pos);
                            color[0] *= light[0];
                            color[1] *= light[1];
                            color[2] *= light[2];
                        }
                        Self::append_billboard_quad(
                            p, right, up, t, uv_rect, color, sheet_verts, sheet_indices,
                        );
                    }
                    _ => {}
                }
            }
        }
    }

    /// Camera-independent, sub-tick-independent GPU-instanced builder for ALL 5 vanilla particle
    /// draw layers (`terrain`, `particles.png` sheet, `item`, `explosion.png`, `footprint.png`).
    #[allow(clippy::too_many_arguments)]
    pub fn build_all_layers_gpu_instances<FBlockTile, FItemTile, FLightRgb, FFootLight>(
        &self,
        mut block_tile_lookup: FBlockTile,
        mut item_tile_lookup: FItemTile,
        mut sample_light_rgb: FLightRgb,
        mut foot_light_at: FFootLight,
        terrain_out: &mut Vec<GpuParticleInstance>,
        sheet_out: &mut Vec<GpuParticleInstance>,
        item_out: &mut Vec<GpuParticleInstance>,
        exp_out: &mut Vec<GpuParticleInstance>,
        foot_out: &mut Vec<GpuParticleInstance>,
    ) where
        FBlockTile: FnMut(i32) -> Option<([f32; 4], [f32; 3])>,
        FItemTile: FnMut(i32, i32) -> Option<([f32; 4], bool /* uses_item_atlas */)>,
        FLightRgb: FnMut(i32, i32, i32) -> [f32; 3],
        FFootLight: FnMut(f32, f32, f32) -> f32,
    {
        if self.particles.is_empty() {
            return;
        }
        let mut last_blk = [i32::MIN; 3];
        let mut last_light = [1.0f32; 3];
        let mut sample_light_cached = |pos: [f32; 3]| -> [f32; 3] {
            let b = [
                pos[0].floor() as i32,
                pos[1].floor() as i32,
                pos[2].floor() as i32,
            ];
            if b == last_blk {
                last_light
            } else {
                let l = sample_light_rgb(b[0], b[1], b[2]);
                last_blk = b;
                last_light = l;
                l
            }
        };
        let (slice_a, slice_b) = self.particles.as_slices();
        for slice in [slice_a, slice_b] {
            for p in slice {
                match p.kind {
                    EnumParticleTypes::ExplosionLarge => {
                        let c0 = p.render_color(0.0);
                        let c1 = p.render_color(1.0);
                        exp_out.push(GpuParticleInstance {
                            prev_pos_scale0: [
                                p.prev_pos[0],
                                p.prev_pos[1],
                                p.prev_pos[2],
                                p.render_half_size(0.0),
                            ],
                            pos_scale1: [
                                p.pos[0],
                                p.pos[1],
                                p.pos[2],
                                p.render_half_size(1.0),
                            ],
                            uv_rect: [p.age as f32, p.max_age.max(1) as f32, 0.0, 0.0],
                            color0: c0,
                            extra: [c1[3], 2.0, 0.0, 0.0],
                        });
                    }
                    EnumParticleTypes::Footstep => {
                        let [x, y, z] = p.pos;
                        let light = foot_light_at(x, y, z).clamp(0.0, 1.0);
                        let c0 = p.render_color(0.0);
                        let c1 = p.render_color(1.0);
                        foot_out.push(GpuParticleInstance {
                            prev_pos_scale0: [x, y, z, 0.125],
                            pos_scale1: [x, y, z, 0.125],
                            uv_rect: [0.0, 0.0, 1.0, 1.0],
                            color0: [c0[0] * light, c0[1] * light, c0[2] * light, c0[3]],
                            extra: [c1[3], 1.0, 0.0, 0.0],
                        });
                    }
                    EnumParticleTypes::BlockCrack | EnumParticleTypes::BlockDust => {
                        let (uv_rect, tint_rgb) = if let Some(override_uv) = p.custom_uv {
                            let tint = block_tile_lookup(p.extra_data[0])
                                .map(|(_, rgb)| rgb)
                                .unwrap_or([1.0, 1.0, 1.0]);
                            (override_uv, tint)
                        } else if let Some((tile_uv, rgb)) = block_tile_lookup(p.extra_data[0]) {
                            (p.crop_atlas_uv(tile_uv), rgb)
                        } else {
                            continue;
                        };
                        let light = sample_light_cached(p.pos);
                        let c0 = p.render_color(0.0);
                        let c1 = p.render_color(1.0);
                        terrain_out.push(GpuParticleInstance {
                            prev_pos_scale0: [
                                p.prev_pos[0],
                                p.prev_pos[1],
                                p.prev_pos[2],
                                p.render_half_size(0.0),
                            ],
                            pos_scale1: [
                                p.pos[0],
                                p.pos[1],
                                p.pos[2],
                                p.render_half_size(1.0),
                            ],
                            uv_rect,
                            color0: [
                                c0[0] * tint_rgb[0] * light[0],
                                c0[1] * tint_rgb[1] * light[1],
                                c0[2] * tint_rgb[2] * light[2],
                                c0[3],
                            ],
                            extra: [c1[3], 0.0, 0.0, 0.0],
                        });
                    }
                    EnumParticleTypes::ItemCrack
                    | EnumParticleTypes::Snowball
                    | EnumParticleTypes::Slime
                    | EnumParticleTypes::Barrier => {
                        let (item_id, item_meta, full_tile) = match p.kind {
                            EnumParticleTypes::ItemCrack => {
                                (p.extra_data[0], p.extra_data[1], false)
                            }
                            EnumParticleTypes::Snowball => (332, 0, false),
                            EnumParticleTypes::Slime => (341, 0, false),
                            EnumParticleTypes::Barrier => (166, 0, true),
                            _ => unreachable!(),
                        };
                        let Some((tile_uv, uses_item_atlas)) =
                            item_tile_lookup(item_id, item_meta)
                        else {
                            continue;
                        };
                        let uv_rect = if let Some(override_uv) = p.custom_uv {
                            override_uv
                        } else if full_tile {
                            tile_uv
                        } else {
                            p.crop_atlas_uv(tile_uv)
                        };
                        let light = sample_light_cached(p.pos);
                        let c0 = p.render_color(0.0);
                        let c1 = p.render_color(1.0);
                        let inst = GpuParticleInstance {
                            prev_pos_scale0: [
                                p.prev_pos[0],
                                p.prev_pos[1],
                                p.prev_pos[2],
                                p.render_half_size(0.0),
                            ],
                            pos_scale1: [
                                p.pos[0],
                                p.pos[1],
                                p.pos[2],
                                p.render_half_size(1.0),
                            ],
                            uv_rect,
                            color0: [
                                c0[0] * light[0],
                                c0[1] * light[1],
                                c0[2] * light[2],
                                c0[3],
                            ],
                            extra: [c1[3], 0.0, 0.0, 0.0],
                        };
                        if uses_item_atlas {
                            item_out.push(inst);
                        } else {
                            terrain_out.push(inst);
                        }
                    }
                    kind if Self::is_sheet_renderable(kind) => {
                        let uv_rect = p.current_uv();
                        let mut c0 = p.render_color(0.0);
                        let c1 = p.render_color(1.0);
                        if !is_fullbright_particle(kind) {
                            let light = sample_light_cached(p.pos);
                            c0[0] *= light[0];
                            c0[1] *= light[1];
                            c0[2] *= light[2];
                        }
                        sheet_out.push(GpuParticleInstance {
                            prev_pos_scale0: [
                                p.prev_pos[0],
                                p.prev_pos[1],
                                p.prev_pos[2],
                                p.render_half_size(0.0),
                            ],
                            pos_scale1: [
                                p.pos[0],
                                p.pos[1],
                                p.pos[2],
                                p.render_half_size(1.0),
                            ],
                            uv_rect,
                            color0: c0,
                            extra: [c1[3], 0.0, 0.0, 0.0],
                        });
                    }
                    _ => {}
                }
            }
        }
    }

    /// Builds camera-facing billboard quads for active particles matching `predicate`.
    ///
    /// Useful when rendering `particles.png`-native particles (`|p| p.kind.uses_particles_sheet()`)
    /// separately from terrain-atlas debris (`BlockCrack` / `BlockDust`).
    pub fn build_particle_sheet_mesh_filtered<F>(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
        mut predicate: F,
    ) where
        F: FnMut(&VanillaParticle) -> bool,
    {
        let t = partial_ticks.clamp(0.0, 1.0);
        let right = Vec3::from(cam_right);
        let up = Vec3::from(cam_up);

        verts.reserve(self.particles.len() * 4);
        indices.reserve(self.particles.len() * 6);

        for p in &self.particles {
            if !predicate(p) {
                continue;
            }

            let uv_rect = p.current_uv();
            let color = p.render_color(t);
            Self::append_billboard_quad(p, right, up, t, uv_rect, color, verts, indices);
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn append_billboard_quad(
        p: &VanillaParticle,
        right: Vec3,
        up: Vec3,
        t: f32,
        uv_rect: [f32; 4],
        color: [f32; 4],
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) {
        let center = Vec3::from(p.prev_pos).lerp(Vec3::from(p.pos), t);
        let half = p.render_half_size(t);
        let r = right * half;
        let u = up * half;

        let [u_min, v_min, u_max, v_max] = uv_rect;
        let base = verts.len() as u32;

        // CCW quad: bottom-left -> bottom-right -> top-right -> top-left.
        verts.extend_from_slice(&[
            ParticleVertex {
                pos: (center - r - u).to_array(),
                uv: [u_min, v_max],
                color,
            },
            ParticleVertex {
                pos: (center + r - u).to_array(),
                uv: [u_max, v_max],
                color,
            },
            ParticleVertex {
                pos: (center + r + u).to_array(),
                uv: [u_max, v_min],
                color,
            },
            ParticleVertex {
                pos: (center - r + u).to_array(),
                uv: [u_min, v_min],
                color,
            },
        ]);

        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn spawn_particle_internal(
        &mut self,
        kind: EnumParticleTypes,
        pos: [f32; 3],
        param: [f32; 3],
        data: &[i32],
        is_zero_count_s2a: bool,
        custom_uv: Option<[f32; 4]>,
    ) {
        let extra_data = [
            data.first().copied().unwrap_or(0),
            data.get(1).copied().unwrap_or(0),
        ];

        let mut spawn_pos = pos;
        let origin = pos;
        let vel;
        let color;
        let base_scale;
        let gravity;
        let drag;
        let max_age;
        let mut variant = 0_u32;

        match kind {
            EnumParticleTypes::ExplosionNormal => {
                vel = [
                    param[0] + (self.next_f32() * 2.0 - 1.0) * 0.05,
                    param[1] + (self.next_f32() * 2.0 - 1.0) * 0.05,
                    param[2] + (self.next_f32() * 2.0 - 1.0) * 0.05,
                ];
                let c = self.next_f32() * 0.3 + 0.7;
                color = [c, c, c, 1.0];
                let r = self.next_f32();
                base_scale = r * r * 6.0 + 1.0;
                max_age = ((16.0 / (self.next_f32() * 0.8 + 0.2)) as u32) + 2;
                gravity = -0.004; // Upward buoyancy (`motionY += 0.004`)
                drag = 0.90;
            }
            EnumParticleTypes::ExplosionLarge => {
                vel = [0.0, 0.0, 0.0];
                let c = self.next_f32() * 0.6 + 0.4;
                color = [c, c, c, 1.0];
                // Exact `EntityLargeExplodeFX`: `size = 1.0 - param * 0.5` (unclamped),
                // rendered half-extent = `2.0 * size` -> `base_scale = 20.0 * size` (`0.1 * base_scale = 2.0 * size`).
                let size = 1.0 - param[0] * 0.5;
                base_scale = 20.0 * size;
                max_age = 6 + (self.next_u64() % 4) as u32;
                gravity = 0.0;
                drag = 1.0;
            }
            EnumParticleTypes::ExplosionHuge => {
                vel = [0.0, 0.0, 0.0];
                color = [1.0, 0.92, 0.85, 0.9];
                base_scale = 14.0;
                max_age = 8;
                gravity = 0.0;
                drag = 1.0;
            }
            EnumParticleTypes::FireworksSpark => {
                vel = param;
                color = [1.0, 1.0, 1.0, 0.99];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75;
                max_age = 48 + (self.next_u64() % 12) as u32;
                gravity = 0.004;
                drag = 0.91;
            }
            EnumParticleTypes::WaterBubble => {
                vel = [
                    param[0] * 0.2 + (self.next_f32() * 2.0 - 1.0) * 0.02,
                    param[1] * 0.2 + (self.next_f32() * 2.0 - 1.0) * 0.02,
                    param[2] * 0.2 + (self.next_f32() * 2.0 - 1.0) * 0.02,
                ];
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * (self.next_f32() * 0.6 + 0.2);
                max_age = ((8.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(1);
                gravity = -0.002; // Floats upward in water (`motionY += 0.002`)
                drag = 0.85;
            }
            EnumParticleTypes::WaterSplash => {
                if param[1] == 0.0 && (param[0] != 0.0 || param[2] != 0.0) {
                    vel = [param[0], param[1] + 0.1, param[2]];
                } else {
                    let base = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                    vel = [
                        base[0] * 0.3,
                        self.next_f32() * 0.2 + 0.1,
                        base[2] * 0.3,
                    ];
                }
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0;
                max_age = ((8.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(1);
                // `EntitySplashFX` overrides `EntityRainFX.particleGravity` from `0.06F` to `0.04F`.
                gravity = 0.04;
                drag = VANILLA_AIR_DRAG;
                variant = (self.next_u64() % 4) as u32;
            }
            EnumParticleTypes::WaterWake => {
                // Exact `EntityFishWakeFX`: pure white surface ripple ring around fishing bobber.
                vel = [param[0], param[1], param[2]];
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0;
                max_age = ((8.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(1);
                gravity = 0.0;
                drag = VANILLA_AIR_DRAG;
            }
            EnumParticleTypes::Suspended => {
                spawn_pos[1] -= 0.125;
                vel = [0.0, 0.0, 0.0];
                color = [0.4, 0.4, 0.7, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * (self.next_f32() * 0.6 + 0.2);
                max_age = ((16.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(1);
                gravity = 0.0;
                drag = 1.0;
            }
            EnumParticleTypes::SuspendedDepth | EnumParticleTypes::TownAura => {
                let base = self.vanilla_entity_fx_velocity(param[0], param[1], param[2]);
                vel = [base[0] * 0.02, base[1] * 0.02, base[2] * 0.02];
                let c = self.next_f32() * 0.1 + 0.2;
                color = [c, c, c, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * (self.next_f32() * 0.6 + 0.5);
                max_age = ((20.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(1);
                gravity = 0.0;
                drag = 0.99;
            }
            EnumParticleTypes::Crit | EnumParticleTypes::CritMagic => {
                let base = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                vel = [
                    base[0] * 0.1 + param[0] * 0.4,
                    base[1] * 0.1 + param[1] * 0.4,
                    base[2] * 0.1 + param[2] * 0.4,
                ];
                let c = self.next_f32() * 0.3 + 0.6;
                color = if kind == EnumParticleTypes::CritMagic {
                    [c * 0.3, c * 0.8, c, 1.0]
                } else {
                    [c, c, c, 1.0]
                };
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75;
                max_age = ((6.0 / (self.next_f32() * 0.8 + 0.6)) as u32).max(1);
                gravity = 0.02;
                drag = 0.70;
            }
            EnumParticleTypes::SmokeNormal | EnumParticleTypes::SmokeLarge => {
                let scale_mult = if kind == EnumParticleTypes::SmokeLarge {
                    2.5
                } else {
                    1.0
                };
                let base = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                vel = [
                    base[0] * 0.1 + param[0],
                    base[1] * 0.1 + param[1],
                    base[2] * 0.1 + param[2],
                ];
                let c = self.next_f32() * 0.3;
                color = [c, c, c, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75 * scale_mult;
                max_age = (((8.0 / (self.next_f32() * 0.8 + 0.2)) * scale_mult) as u32).max(1);
                gravity = -0.004; // Upward smoke rise (`motionY += 0.004`)
                drag = 0.96;
            }
            EnumParticleTypes::Spell
            | EnumParticleTypes::SpellInstant
            | EnumParticleTypes::SpellMob
            | EnumParticleTypes::SpellMobAmbient
            | EnumParticleTypes::SpellWitch => {
                // Exact `EntitySpellParticleFX.MobFactory`: always decodes `param` RGB as color
                // for `SpellMob`/`SpellMobAmbient` (both `S2A` count=0 and client `spawn_particle`)!
                let use_param_as_color = matches!(
                    kind,
                    EnumParticleTypes::SpellMob | EnumParticleTypes::SpellMobAmbient
                ) && (is_zero_count_s2a
                    || param[0] != 0.0
                    || param[1] != 0.0
                    || param[2] != 0.0);
                // Exact `EntitySpellParticleFX`: super receives `(0.5 - rand, ySpeed, 0.5 - rand)`,
                // `motionY *= 0.2`, and when `xSpeed == 0 && zSpeed == 0`, `motionX/Z *= 0.1`.
                let rx = 0.5 - self.next_f32();
                let rz = 0.5 - self.next_f32();
                let y_in = if use_param_as_color { 0.0 } else { param[1] };
                let base = self.vanilla_entity_fx_velocity(rx, y_in, rz);
                vel = if use_param_as_color || (param[0] == 0.0 && param[2] == 0.0) {
                    [base[0] * 0.1, base[1] * 0.2, base[2] * 0.1]
                } else {
                    [base[0], base[1] * 0.2, base[2]]
                };
                color = match kind {
                    EnumParticleTypes::SpellWitch => {
                        let f = self.next_f32() * 0.5 + 0.35;
                        [f, 0.0, f, 1.0]
                    }
                    EnumParticleTypes::SpellMob => {
                        if use_param_as_color {
                            [
                                param[0].clamp(0.0, 1.0),
                                param[1].clamp(0.0, 1.0),
                                param[2].clamp(0.0, 1.0),
                                1.0,
                            ]
                        } else {
                            [0.75, 0.85, 1.0, 1.0]
                        }
                    }
                    EnumParticleTypes::SpellMobAmbient => {
                        if use_param_as_color {
                            [
                                param[0].clamp(0.0, 1.0),
                                param[1].clamp(0.0, 1.0),
                                param[2].clamp(0.0, 1.0),
                                0.15,
                            ]
                        } else {
                            [0.75, 0.85, 1.0, 0.15]
                        }
                    }
                    _ => [1.0, 1.0, 1.0, 1.0],
                };
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75;
                max_age = ((8.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(1);
                gravity = -0.004; // Upward potion swirl (`motionY += 0.004`)
                drag = 0.96;
            }
            EnumParticleTypes::DripWater | EnumParticleTypes::DripLava => {
                vel = [0.0, 0.0, 0.0];
                color = if kind == EnumParticleTypes::DripWater {
                    [0.2, 0.3, 1.0, 1.0]
                } else {
                    // Exact `EntityDropParticleFX` initial color at `bobTimer = 40` (`elapsed = 0`): `[1.0, 1.0, 0.5, 1.0]`!
                    [1.0, 1.0, 0.5, 1.0]
                };
                base_scale = 0.6;
                max_age = ((64.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(42);
                gravity = 0.06;
                drag = VANILLA_AIR_DRAG;
                variant = 40; // `bobTimer = 40` ticks hanging before dropping
            }
            EnumParticleTypes::VillagerAngry => {
                // `EntityHeartFX.AngryVillagerFactory` spawns at `y + 0.5`.
                spawn_pos[1] += 0.5;
                let base = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                vel = [
                    base[0] * 0.01,
                    base[1] * 0.01 + 0.1,
                    base[2] * 0.01,
                ];
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75 * 2.0;
                max_age = 16;
                gravity = 0.0;
                drag = 0.86;
            }
            EnumParticleTypes::VillagerHappy => {
                let base = self.vanilla_entity_fx_velocity(param[0], param[1], param[2]);
                vel = [base[0] * 0.02, base[1] * 0.02, base[2] * 0.02];
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * (self.next_f32() * 0.6 + 0.5);
                max_age = ((20.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(1);
                gravity = 0.0;
                drag = 0.99;
            }
            EnumParticleTypes::Note => {
                let note_hue = if is_zero_count_s2a || param[0] != 0.0 {
                    param[0]
                } else {
                    (self.next_u64() % 25) as f32 / 24.0
                };
                let base = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                vel = [base[0] * 0.01, base[1] * 0.01 + 0.2, base[2] * 0.01];
                color = note_block_color(note_hue);
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75 * 2.0;
                max_age = 6;
                gravity = 0.0;
                drag = 0.66;
            }
            EnumParticleTypes::Portal => {
                vel = param;
                // Continuous start position at `t = 0` (`curve = 1.0`, `1 - f1 = 1.0`).
                spawn_pos = [
                    origin[0] + vel[0],
                    origin[1] + vel[1] + 1.0,
                    origin[2] + vel[2],
                ];
                let f = self.next_f32() * 0.6 + 0.4;
                color = [f * 0.9, f * 0.3, f, 1.0];
                base_scale = self.next_f32() * 0.2 + 0.5;
                max_age = (self.next_f32() * 10.0) as u32 + 40;
                gravity = 0.0;
                drag = 1.0;
                variant = (self.next_u64() % 8) as u32;
            }
            EnumParticleTypes::EnchantmentTable => {
                vel = param;
                // Continuous start position at `t = 0` (`inv = 1.0`, `dip = 0.0`).
                spawn_pos = [
                    origin[0] + vel[0],
                    origin[1] + vel[1],
                    origin[2] + vel[2],
                ];
                let f = self.next_f32() * 0.6 + 0.4;
                color = [f * 0.9, f * 0.9, f, 1.0];
                base_scale = self.next_f32() * 0.5 + 0.2;
                max_age = (self.next_f32() * 10.0) as u32 + 30;
                gravity = 0.0;
                drag = 1.0;
                variant = (self.next_u64() % 26) as u32;
            }
            EnumParticleTypes::Flame => {
                let base = self.vanilla_entity_fx_velocity(param[0], param[1], param[2]);
                vel = [
                    base[0] * 0.01 + param[0],
                    base[1] * 0.01 + param[1],
                    base[2] * 0.01 + param[2],
                ];
                spawn_pos[0] += (self.next_f32() - self.next_f32()) * 0.05;
                spawn_pos[1] += (self.next_f32() - self.next_f32()) * 0.05;
                spawn_pos[2] += (self.next_f32() - self.next_f32()) * 0.05;
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0;
                max_age = ((8.0 / (self.next_f32() * 0.8 + 0.2)) as u32) + 4;
                gravity = 0.0;
                drag = 0.96;
            }
            EnumParticleTypes::Lava => {
                let base = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                vel = [
                    base[0] * 0.8,
                    self.next_f32() * 0.4 + 0.05,
                    base[2] * 0.8,
                ];
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * (self.next_f32() * 2.0 + 0.2);
                max_age = ((16.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(1);
                gravity = 0.03;
                drag = 0.999;
            }
            EnumParticleTypes::Footstep => {
                vel = [0.0, 0.0, 0.0];
                // Vanilla `EntityFootStepFX`: white base RGB so `footprint.png` renders with proper tint/alpha!
                color = [1.0, 1.0, 1.0, 0.2];
                base_scale = 1.25;
                max_age = 200;
                gravity = 0.0;
                drag = 1.0;
            }
            EnumParticleTypes::Cloud => {
                let base = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                vel = [
                    base[0] * 0.1 + param[0],
                    base[1] * 0.1 + param[1],
                    base[2] * 0.1 + param[2],
                ];
                let c = 1.0 - self.next_f32() * 0.3;
                color = [c, c, c, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75 * 2.5;
                max_age = ((((8.0 / (self.next_f32() * 0.8 + 0.3)) as u32) as f32 * 2.5) as u32)
                    .max(1);
                // `EntityCloudFX.onUpdate` has zero gravity (`drag = 0.96`); upward drift comes
                // from `EntityFX(0, 0, 0)`'s `+0.1` initial `motionY` scaled by `0.1`.
                gravity = 0.0;
                drag = 0.96;
            }
            EnumParticleTypes::Redstone => {
                let base = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                vel = [base[0] * 0.1, base[1] * 0.1, base[2] * 0.1];
                let (mut r, g, b) = if is_zero_count_s2a
                    || param[0] != 0.0
                    || param[1] != 0.0
                    || param[2] != 0.0
                {
                    (param[0], param[1], param[2])
                } else {
                    (1.0, 0.0, 0.0)
                };
                if r == 0.0 {
                    r = 1.0;
                }
                let f = self.next_f32() * 0.4 + 0.6;
                let fr = (self.next_f32() * 0.2 + 0.8) * f;
                let fg = (self.next_f32() * 0.2 + 0.8) * f;
                let fb = (self.next_f32() * 0.2 + 0.8) * f;
                color = [
                    (r * fr).clamp(0.0, 1.0),
                    (g * fg).clamp(0.0, 1.0),
                    (b * fb).clamp(0.0, 1.0),
                    1.0,
                ];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75;
                max_age = ((8.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(1);
                gravity = 0.0;
                drag = 0.96;
            }
            EnumParticleTypes::Snowball => {
                vel = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                // Exact `EntityBreakingFX.java:29`: pure white tint `(1.0, 1.0, 1.0)`.
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = self.next_f32() * 0.5 + 0.5;
                max_age = ((4.0 / (self.next_f32() * 0.9 + 0.1)) as u32).max(1);
                gravity = VANILLA_GRAVITY;
                drag = VANILLA_AIR_DRAG;
            }
            EnumParticleTypes::SnowShovel => {
                let base = self.vanilla_entity_fx_velocity(param[0], param[1], param[2]);
                vel = [
                    base[0] * 0.1 + param[0],
                    base[1] * 0.1 + param[1],
                    base[2] * 0.1 + param[2],
                ];
                let c = 1.0 - self.next_f32() * 0.3;
                color = [c, c, c, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75;
                max_age = ((8.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(1);
                gravity = 0.03;
                drag = 0.99;
            }
            EnumParticleTypes::Slime => {
                vel = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                // Exact `EntityBreakingFX.SlimeFactory`: white tint (slimeball.png is already green!).
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = self.next_f32() * 0.5 + 0.5;
                max_age = ((4.0 / (self.next_f32() * 0.9 + 0.1)) as u32).max(1);
                gravity = VANILLA_GRAVITY;
                drag = VANILLA_AIR_DRAG;
            }
            EnumParticleTypes::Heart => {
                let base = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                vel = [
                    base[0] * 0.01,
                    base[1] * 0.01 + 0.1,
                    base[2] * 0.01,
                ];
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75 * 2.0;
                max_age = 16;
                gravity = 0.0;
                drag = 0.86;
            }
            EnumParticleTypes::Barrier => {
                // `Barrier.java`: white tint (`1.0, 1.0, 1.0`), half-extent `0.5` (`base_scale = 5.0`), 80 ticks.
                vel = [0.0, 0.0, 0.0];
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = 5.0;
                max_age = 80;
                gravity = 0.0;
                drag = 1.0;
            }
            EnumParticleTypes::ItemCrack => {
                let base = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                vel = [
                    base[0] * 0.1 + param[0],
                    base[1] * 0.1 + param[1],
                    base[2] * 0.1 + param[2],
                ];
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = self.next_f32() * 0.5 + 0.5;
                max_age = ((4.0 / (self.next_f32() * 0.9 + 0.1)) as u32).max(1);
                gravity = VANILLA_GRAVITY;
                drag = VANILLA_AIR_DRAG;
            }
            EnumParticleTypes::BlockCrack => {
                vel = self.vanilla_entity_fx_velocity(param[0], param[1], param[2]);
                color = [0.6, 0.6, 0.6, 1.0];
                base_scale = self.next_f32() * 0.5 + 0.5;
                max_age = ((4.0 / (self.next_f32() * 0.9 + 0.1)) as u32).max(1);
                gravity = VANILLA_GRAVITY;
                drag = VANILLA_AIR_DRAG;
            }
            EnumParticleTypes::BlockDust => {
                vel = param;
                color = [0.6, 0.6, 0.6, 1.0];
                base_scale = self.next_f32() * 0.5 + 0.5;
                max_age = ((4.0 / (self.next_f32() * 0.9 + 0.1)) as u32).max(1);
                gravity = VANILLA_GRAVITY;
                drag = VANILLA_AIR_DRAG;
            }
            EnumParticleTypes::WaterDrop => {
                let base = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
                vel = [
                    base[0] * 0.3,
                    self.next_f32() * 0.2 + 0.1,
                    base[2] * 0.3,
                ];
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = (self.next_f32() * 0.5 + 0.5) * 2.0;
                max_age = ((8.0 / (self.next_f32() * 0.8 + 0.2)) as u32).max(1);
                gravity = 0.06;
                drag = VANILLA_AIR_DRAG;
                variant = (self.next_u64() % 4) as u32;
            }
            EnumParticleTypes::ItemTake => {
                vel = param;
                color = [1.0, 1.0, 1.0, 1.0];
                base_scale = 0.5;
                max_age = 3;
                gravity = 0.0;
                drag = VANILLA_AIR_DRAG;
            }
            EnumParticleTypes::MobAppearance => {
                self.mob_appearance_ticks = MOB_APPEARANCE_DURATION_TICKS;
                vel = [0.0, 0.0, 0.0];
                color = [1.0, 1.0, 1.0, 0.5];
                base_scale = 8.0;
                max_age = 30;
                gravity = 0.0;
                drag = 1.0;
            }
        }

        let uv_jitter = [self.next_f32() * 3.0, self.next_f32() * 3.0];
        let texture_index = kind.texture_index_at_age(0, max_age, variant, false);
        let mut particle = VanillaParticle {
            kind,
            pos: spawn_pos,
            prev_pos: spawn_pos,
            vel,
            origin,
            color,
            base_scale,
            scale: base_scale,
            gravity,
            drag,
            age: 0,
            max_age,
            texture_index,
            variant,
            on_ground: false,
            extra_data,
            uv_jitter,
            custom_uv,
            fade_color: None,
            firework_trail: false,
            firework_twinkle: false,
        };
        if matches!(kind, EnumParticleTypes::Crit | EnumParticleTypes::CritMagic) {
            // Exact `EntityCrit2FX` constructor runs one `onUpdate()` tick immediately at spawn.
            let _ = particle.tick();
        }
        self.push_particle(particle);
    }

    #[inline]
    fn push_particle(&mut self, particle: VanillaParticle) {
        if let Some(i)=match particle.kind.id() {
            9=>Some(0),10=>Some(1),13..=17=>Some(2),37|38=>Some(3),_=>None,
        } {
            self.spawn_remainder[i]+=self.spawn_percent[i].min(100);
            if self.spawn_remainder[i]<100 {return;}
            self.spawn_remainder[i]-=100;
        }
        if self.particles.len() >= MAX_VANILLA_PARTICLES {
            self.particles.pop_front();
        }
        self.particles.push_back(particle);
        self.version = self.version.wrapping_add(1).max(1);
    }

    /// Replicates `EntityFX(world, x, y, z, mx, my, mz)` velocity randomization.
    #[inline]
    fn vanilla_entity_fx_velocity(&mut self, mx: f32, my: f32, mz: f32) -> [f32; 3] {
        let vx = mx + (self.next_f32() * 2.0 - 1.0) * 0.4;
        let vy = my + (self.next_f32() * 2.0 - 1.0) * 0.4;
        let vz = mz + (self.next_f32() * 2.0 - 1.0) * 0.4;
        let speed = (self.next_f32() + self.next_f32() + 1.0) * 0.15;
        let len = (vx * vx + vy * vy + vz * vz).sqrt().max(1e-6);
        let scale = speed * 0.4 / len;
        [vx * scale, vy * scale + 0.1, vz * scale]
    }

    /// Fast xorshift64* PRNG.
    #[inline]
    fn next_u64(&mut self) -> u64 {
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform `f32` in `[0.0, 1.0)`.
    #[inline]
    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * (1.0 / ((1u32 << 24) as f32))
    }

    /// Uniform `f64` in `[0.0, 1.0)`.
    #[inline]
    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    /// Standard normal `N(0, 1)` variate via Box-Muller transform (matching `java.util.Random.nextGaussian`).
    #[inline]
    fn next_gaussian(&mut self) -> f32 {
        if let Some(spare) = self.spare_gaussian.take() {
            return spare as f32;
        }
        let u1 = self.next_f64().max(1e-12);
        let u2 = self.next_f64();
        let mag = (-2.0 * u1.ln()).sqrt();
        let theta = std::f64::consts::TAU * u2;
        let z0 = mag * theta.cos();
        let z1 = mag * theta.sin();
        self.spare_gaussian = Some(z1);
        z0 as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_42_vanilla_particle_ids_roundtrip_wire_id_and_name() {
        assert_eq!(EnumParticleTypes::ALL.len(), 42);
        for id in 0..42_i32 {
            let kind = EnumParticleTypes::from_id(id)
                .unwrap_or_else(|| panic!("missing particle id {id}"));
            assert_eq!(kind.id(), id);
            assert_eq!(EnumParticleTypes::from_name(kind.name()), Some(kind));
        }

        // Verify boundary & key vanilla IDs explicitly.
        assert_eq!(
            EnumParticleTypes::from_id(0),
            Some(EnumParticleTypes::ExplosionNormal)
        );
        assert_eq!(
            EnumParticleTypes::from_id(9),
            Some(EnumParticleTypes::Crit)
        );
        assert_eq!(
            EnumParticleTypes::from_id(10),
            Some(EnumParticleTypes::CritMagic)
        );
        assert_eq!(
            EnumParticleTypes::from_id(24),
            Some(EnumParticleTypes::Portal)
        );
        assert_eq!(
            EnumParticleTypes::from_id(25),
            Some(EnumParticleTypes::EnchantmentTable)
        );
        assert_eq!(
            EnumParticleTypes::from_id(26),
            Some(EnumParticleTypes::Flame)
        );
        assert_eq!(
            EnumParticleTypes::from_id(34),
            Some(EnumParticleTypes::Heart)
        );
        assert_eq!(
            EnumParticleTypes::from_id(36),
            Some(EnumParticleTypes::ItemCrack)
        );
        assert_eq!(
            EnumParticleTypes::from_id(37),
            Some(EnumParticleTypes::BlockCrack)
        );
        assert_eq!(
            EnumParticleTypes::from_id(38),
            Some(EnumParticleTypes::BlockDust)
        );
        assert_eq!(
            EnumParticleTypes::from_id(41),
            Some(EnumParticleTypes::MobAppearance)
        );
        assert_eq!(EnumParticleTypes::from_id(-1), None);
        assert_eq!(EnumParticleTypes::from_id(42), None);

        // Verify S2A trailing VarInt argument counts.
        assert_eq!(EnumParticleTypes::ItemCrack.argument_count(), 2);
        assert_eq!(EnumParticleTypes::BlockCrack.argument_count(), 1);
        assert_eq!(EnumParticleTypes::BlockDust.argument_count(), 1);
        assert_eq!(EnumParticleTypes::Flame.argument_count(), 0);
        assert!(EnumParticleTypes::ExplosionNormal.ignore_range());
        assert!(EnumParticleTypes::ExplosionLarge.ignore_range());
        assert!(EnumParticleTypes::ExplosionHuge.ignore_range());
        assert!(EnumParticleTypes::MobAppearance.ignore_range());
        assert!(!EnumParticleTypes::SmokeNormal.ignore_range());
    }

    #[test]
    fn sprite_grid_uv_lookup_matches_authentic_189_indices_and_animations() {
        // Static vanilla 1.8.9 sprite indices.
        assert_eq!(EnumParticleTypes::WaterBubble.base_texture_index(), 32);
        assert_eq!(EnumParticleTypes::Flame.base_texture_index(), 48);
        assert_eq!(EnumParticleTypes::Lava.base_texture_index(), 49);
        assert_eq!(EnumParticleTypes::Note.base_texture_index(), 64);
        assert_eq!(EnumParticleTypes::Crit.base_texture_index(), 65);
        assert_eq!(EnumParticleTypes::CritMagic.base_texture_index(), 66);
        assert_eq!(EnumParticleTypes::Heart.base_texture_index(), 80);
        assert_eq!(EnumParticleTypes::VillagerAngry.base_texture_index(), 81);
        assert_eq!(EnumParticleTypes::VillagerHappy.base_texture_index(), 82);

        // Check exact 16x16 UV math with vanilla 0.0624375 edge inset for Flame (index 48 -> col 0, row 3).
        let flame_uv = particle_sheet_uv(48);
        assert!((flame_uv[0] - 0.0).abs() < 1e-6);
        assert!((flame_uv[1] - 3.0 / 16.0).abs() < 1e-6);
        assert!((flame_uv[2] - 0.0624375).abs() < 1e-6);
        assert!((flame_uv[3] - (3.0 / 16.0 + 0.0624375)).abs() < 1e-6);

        // Check Crit (index 65 -> col 1, row 4).
        let crit_uv = particle_sheet_uv(65);
        assert!((crit_uv[0] - 1.0 / 16.0).abs() < 1e-6);
        assert!((crit_uv[1] - 4.0 / 16.0).abs() < 1e-6);
        assert!((crit_uv[2] - (1.0 / 16.0 + 0.0624375)).abs() < 1e-6);
        assert!((crit_uv[3] - (4.0 / 16.0 + 0.0624375)).abs() < 1e-6);

        // Smoke & explosion shrink/age monotonically from 7 down to 0.
        let smoke_frames: Vec<u32> = (0..8)
            .map(|age| EnumParticleTypes::SmokeNormal.texture_index_at_age(age, 8, 0, false))
            .collect();
        assert_eq!(smoke_frames, vec![7, 6, 5, 4, 3, 2, 1, 0]);

        let explode_frames: Vec<u32> = (0..8)
            .map(|age| EnumParticleTypes::ExplosionNormal.texture_index_at_age(age, 8, 0, false))
            .collect();
        assert_eq!(explode_frames, vec![7, 6, 5, 4, 3, 2, 1, 0]);

        // Spell animates 135..=128; SpellInstant & SpellWitch animate 151..=144; FireworksSpark 167..=160.
        let spell_frames: Vec<u32> = (0..8)
            .map(|age| EnumParticleTypes::Spell.texture_index_at_age(age, 8, 0, false))
            .collect();
        assert_eq!(spell_frames, vec![135, 134, 133, 132, 131, 130, 129, 128]);

        let witch_frames: Vec<u32> = (0..8)
            .map(|age| EnumParticleTypes::SpellWitch.texture_index_at_age(age, 8, 0, false))
            .collect();
        assert_eq!(witch_frames, vec![151, 150, 149, 148, 147, 146, 145, 144]);

        let fw_frames: Vec<u32> = (0..8)
            .map(|age| EnumParticleTypes::FireworksSpark.texture_index_at_age(age, 8, 0, false))
            .collect();
        assert_eq!(fw_frames, vec![167, 166, 165, 164, 163, 162, 161, 160]);

        // Drip water/lava: 113 hanging -> 112 falling -> 114 on ground.
        assert_eq!(
            EnumParticleTypes::DripWater.texture_index_at_age(10, 80, 40, false),
            113
        );
        assert_eq!(
            EnumParticleTypes::DripWater.texture_index_at_age(45, 80, 40, false),
            112
        );
        assert_eq!(
            EnumParticleTypes::DripWater.texture_index_at_age(50, 80, 40, true),
            114
        );

        // Portal variants sit in 0..=7; EnchantmentTable glyphs sit in 225..=250.
        for v in 0..8 {
            assert_eq!(
                EnumParticleTypes::Portal.texture_index_at_age(5, 45, v, false),
                v
            );
        }
        for v in 0..26 {
            assert_eq!(
                EnumParticleTypes::EnchantmentTable.texture_index_at_age(5, 35, v, false),
                225 + v
            );
        }
    }

    #[test]
    fn smoke_bubble_and_cloud_float_upward_while_debris_falls() {
        let mut engine = VanillaParticleEngine::with_seed(101);
        engine.spawn_particle(
            EnumParticleTypes::SmokeNormal,
            [0.0, 10.0, 0.0],
            [0.0, 0.0, 0.0],
            &[],
        );
        engine.spawn_particle(
            EnumParticleTypes::WaterBubble,
            [2.0, 10.0, 0.0],
            [0.0, 0.0, 0.0],
            &[],
        );
        engine.spawn_particle(
            EnumParticleTypes::Cloud,
            [4.0, 10.0, 0.0],
            [0.0, 0.0, 0.0],
            &[],
        );
        engine.spawn_particle(
            EnumParticleTypes::BlockDust,
            [6.0, 10.0, 0.0],
            [0.0, 0.0, 0.0],
            &[1],
        );

        let bubble_vy0 = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::WaterBubble)
            .unwrap()
            .vel[1];

        // Run 4 ticks (short enough that none expire).
        for _ in 0..4 {
            engine.tick();
        }

        let smoke = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::SmokeNormal)
            .unwrap();
        let bubble = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::WaterBubble)
            .unwrap();
        let cloud = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::Cloud)
            .unwrap();
        let dust = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::BlockDust)
            .unwrap();

        assert!(smoke.pos[1] > 10.0, "smoke should float upward");
        assert!(
            bubble.gravity < 0.0 && bubble.vel[1] > bubble_vy0,
            "bubble should accelerate upward via buoyancy (vy0={bubble_vy0}, vy={})",
            bubble.vel[1]
        );
        assert!(cloud.pos[1] > 10.0, "cloud should float upward");
        assert!(dust.pos[1] < 10.0, "block dust should fall under gravity");
    }

    #[test]
    fn portal_and_enchantment_particles_converge_to_origin_orbitally() {
        let mut engine = VanillaParticleEngine::with_seed(202);
        let target = [10.0, 64.0, -4.0];
        let offset_vel = [2.0, 0.5, -1.5];

        engine.spawn_particle(EnumParticleTypes::Portal, target, offset_vel, &[]);
        engine.spawn_particle(EnumParticleTypes::EnchantmentTable, target, offset_vel, &[]);

        let portal_start = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::Portal)
            .unwrap();
        // Portal particle must be purple (blue > red > green) and texture index in 0..=7.
        assert!(portal_start.color[2] > portal_start.color[0]);
        assert!(portal_start.color[0] > portal_start.color[1]);
        assert!(portal_start.texture_index <= 7);

        let ench_start = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::EnchantmentTable)
            .unwrap();
        assert!((225..=250).contains(&ench_start.texture_index));

        let portal_max = portal_start.max_age;
        let ench_max = ench_start.max_age;

        let portal_init_horiz =
            Vec3::new(portal_start.pos[0] - target[0], 0.0, portal_start.pos[2] - target[2])
                .length();
        let ench_init_horiz =
            Vec3::new(ench_start.pos[0] - target[0], 0.0, ench_start.pos[2] - target[2]).length();

        let mut portal_near_end_horiz = portal_init_horiz;
        let mut ench_near_end_horiz = ench_init_horiz;

        for tick in 1..=portal_max.max(ench_max) {
            engine.tick();
            if tick == portal_max - 1 {
                let p = engine
                    .particles()
                    .find(|p| p.kind == EnumParticleTypes::Portal)
                    .unwrap();
                portal_near_end_horiz =
                    Vec3::new(p.pos[0] - target[0], 0.0, p.pos[2] - target[2]).length();
            }
            if tick == ench_max - 1 {
                let p = engine
                    .particles()
                    .find(|p| p.kind == EnumParticleTypes::EnchantmentTable)
                    .unwrap();
                ench_near_end_horiz =
                    Vec3::new(p.pos[0] - target[0], 0.0, p.pos[2] - target[2]).length();
            }
        }

        assert!(
            portal_near_end_horiz < portal_init_horiz * 0.15,
            "portal should converge to origin: init={portal_init_horiz}, end={portal_near_end_horiz}"
        );
        assert!(
            ench_near_end_horiz < ench_init_horiz * 0.15,
            "enchantment glyph should converge to origin: init={ench_init_horiz}, end={ench_near_end_horiz}"
        );
        assert!(engine.is_empty(), "both particles should expire after max_age");
    }

    #[test]
    fn size_scaling_over_age_matches_vanilla_curves() {
        let mut engine = VanillaParticleEngine::with_seed(303);
        engine.spawn_particle(
            EnumParticleTypes::Flame,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            &[],
        );
        engine.spawn_particle(
            EnumParticleTypes::Portal,
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            &[],
        );

        let flame_early = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::Flame)
            .unwrap()
            .render_half_size(0.0);
        let portal_early = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::Portal)
            .unwrap()
            .render_half_size(0.0);

        for _ in 0..8 {
            engine.tick();
        }

        let flame_later = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::Flame)
            .unwrap()
            .render_half_size(0.0);
        let portal_later = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::Portal)
            .unwrap()
            .render_half_size(0.0);

        assert!(
            flame_later < flame_early,
            "flame should shrink as it ages: early={flame_early}, later={flame_later}"
        );
        assert!(
            portal_later > portal_early,
            "portal should grow from 0 as it ages: early={portal_early}, later={portal_later}"
        );
    }

    #[test]
    fn s2a_packet_gaussian_spread_and_zero_count_color_parameters() {
        let mut engine = VanillaParticleEngine::with_seed(404);

        // 1. Gaussian burst (`count > 0`) around (10, 64, -5) with offset (2.0, 1.0, 0.5).
        let center = [10.0, 64.0, -5.0];
        let offset = [2.0, 1.0, 0.5];
        let spawned = engine.handle_s2a_packet(
            EnumParticleTypes::Flame.id(),
            false,
            center,
            offset,
            0.05,
            500,
            &[],
        );
        assert_eq!(spawned, 500);
        assert_eq!(engine.len(), 500);

        let mut sum = [0.0_f64; 3];
        let mut sq = [0.0_f64; 3];
        for p in engine.particles() {
            for axis in 0..3 {
                let d = (p.pos[axis] - center[axis]) as f64;
                sum[axis] += d;
                sq[axis] += d * d;
            }
        }
        let n = 500.0_f64;
        for axis in 0..3 {
            let mean = sum[axis] / n;
            let std_dev = (sq[axis] / n - mean * mean).sqrt();
            assert!(
                mean.abs() < 0.35,
                "axis {axis} mean should be near 0, got {mean}"
            );
            let expected = offset[axis] as f64;
            assert!(
                (std_dev - expected).abs() < expected * 0.25,
                "axis {axis} std_dev expected ~{expected}, got {std_dev}"
            );
        }

        // 2. `count == 0` RGB color override for Redstone & SpellMobAmbient.
        engine.clear();
        let red_count = engine.handle_s2a_packet(
            EnumParticleTypes::Redstone.id(),
            true,
            [0.0, 0.0, 0.0],
            [0.2, 0.8, 1.0],
            1.0,
            0,
            &[],
        );
        assert_eq!(red_count, 1);
        let red = engine.particles().next().unwrap();
        assert!(red.color[2] > red.color[1] && red.color[1] > red.color[0]);

        engine.clear();
        engine.handle_s2a_packet(
            EnumParticleTypes::SpellMobAmbient.id(),
            true,
            [0.0, 0.0, 0.0],
            [0.1, 0.9, 0.3],
            1.0,
            0,
            &[],
        );
        let amb = engine.particles().next().unwrap();
        assert!((amb.color[3] - 0.15).abs() < 1e-6);
        assert!((amb.color[1] - 0.9).abs() < 1e-6);

        // 3. Invalid wire ID and negative count safely return 0.
        assert_eq!(
            engine.handle_s2a_packet(999, true, [0.0; 3], [0.0; 3], 0.0, 5, &[]),
            0
        );
        assert_eq!(
            engine.handle_s2a_packet(0, true, [0.0; 3], [0.0; 3], 0.0, -3, &[]),
            0
        );
    }

    #[test]
    fn s2a_packet_respects_long_distance_and_viewer_culling() {
        let mut engine = VanillaParticleEngine::with_seed(505);
        engine.set_viewer_pos(Some([0.0, 64.0, 0.0]));

        // 30 blocks away with long_distance = false -> culled for normal particles.
        let culled = engine.handle_s2a_packet(
            EnumParticleTypes::Flame.id(),
            false,
            [30.0, 64.0, 0.0],
            [0.1, 0.1, 0.1],
            0.0,
            10,
            &[],
        );
        assert_eq!(culled, 0);
        assert!(engine.is_empty());

        // Same position with long_distance = true -> spawns all 10.
        let far_ok = engine.handle_s2a_packet(
            EnumParticleTypes::Flame.id(),
            true,
            [30.0, 64.0, 0.0],
            [0.1, 0.1, 0.1],
            0.0,
            10,
            &[],
        );
        assert_eq!(far_ok, 10);

        // ExplosionLarge has ignore_range = true -> spawns even with long_distance = false.
        let boom = engine.handle_s2a_packet(
            EnumParticleTypes::ExplosionLarge.id(),
            false,
            [50.0, 64.0, 0.0],
            [0.0, 0.0, 0.0],
            0.0,
            1,
            &[],
        );
        assert_eq!(boom, 1);
        assert_eq!(engine.len(), 11);
    }

    #[test]
    fn engine_enforces_4000_particle_cap_evicting_oldest() {
        let mut engine = VanillaParticleEngine::with_seed(606);
        for i in 0..(MAX_VANILLA_PARTICLES + 300) {
            engine.spawn_particle(
                EnumParticleTypes::Flame,
                [i as f32, 10.0, 0.0],
                [0.0, 0.0, 0.0],
                &[],
            );
        }
        assert_eq!(engine.len(), MAX_VANILLA_PARTICLES);
        let oldest = engine.particles().next().unwrap();
        // `EntityFlameFX` applies `±0.05` spawn position jitter around `origin`.
        assert!((oldest.origin[0] - 300.0).abs() < 1e-5);
        assert!((oldest.pos[0] - 300.0).abs() <= 0.05 + 1e-5);
    }

    #[test]
    fn huge_explosion_emits_large_explosion_puffs_on_tick() {
        let mut engine = VanillaParticleEngine::with_seed(707);
        engine.handle_s2a_packet(
            EnumParticleTypes::ExplosionHuge.id(),
            true,
            [0.0, 70.0, 0.0],
            [0.0, 0.0, 0.0],
            0.0,
            1,
            &[],
        );
        assert_eq!(engine.len(), 1);

        // Before ticking, invisible ExplosionHuge emitter must NOT draw a giant scale=14 smoke quad.
        let mut pre_v = Vec::new();
        let mut pre_i = Vec::new();
        engine.build_particle_sheet_mesh(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.0,
            &mut pre_v,
            &mut pre_i,
        );
        assert!(pre_v.is_empty() && pre_i.is_empty());

        engine.tick();
        // 1 surviving ExplosionHuge + 6 newly spawned ExplosionLarge puffs.
        let large_count = engine
            .particles()
            .filter(|p| p.kind == EnumParticleTypes::ExplosionLarge)
            .count();
        assert_eq!(large_count, 6);

        // ExplosionLarge renders on the 4x4 `explosion.png` atlas (`build_explosion_mesh`),
        // NOT on `particles.png` (`build_particle_sheet_mesh`).
        let mut sheet_v = Vec::new();
        let mut sheet_i = Vec::new();
        engine.build_particle_sheet_mesh(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.5,
            &mut sheet_v,
            &mut sheet_i,
        );
        assert!(sheet_v.is_empty() && sheet_i.is_empty());

        let mut post_v = Vec::new();
        let mut post_i = Vec::new();
        engine.build_explosion_mesh(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.5,
            &mut post_v,
            &mut post_i,
        );
        assert_eq!(post_v.len(), 6 * 4);
        assert_eq!(post_i.len(), 6 * 6);
    }

    #[test]
    fn all_42_types_spawn_tick_and_build_valid_single_draw_call_sheet_mesh() {
        let mut engine = VanillaParticleEngine::with_seed(808);
        for (i, &kind) in EnumParticleTypes::ALL.iter().enumerate() {
            let extra = match kind {
                EnumParticleTypes::ItemCrack => &[264_i32, 0][..],
                EnumParticleTypes::BlockCrack | EnumParticleTypes::BlockDust => &[1_i32][..],
                _ => &[][..],
            };
            let spawned = engine.handle_s2a_packet(
                kind.id(),
                true,
                [i as f32 * 2.0, 64.0, 0.0],
                [0.2, 0.2, 0.2],
                0.05,
                1,
                extra,
            );
            assert_eq!(spawned, 1, "failed to spawn {kind:?}");
        }
        assert_eq!(engine.len(), 42);

        // Advance one tick and build the unified particles.png billboard mesh.
        engine.tick();

        let mut verts = Vec::new();
        let mut indices = Vec::new();
        engine.build_particle_sheet_mesh(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.5,
            &mut verts,
            &mut indices,
        );

        let sheet_active = engine
            .particles()
            .filter(|p| VanillaParticleEngine::is_sheet_renderable(p.kind))
            .count();
        assert!(engine.len() >= 42, "expected at least 42 active particles after 1 tick");
        assert_eq!(verts.len(), sheet_active * 4);
        assert_eq!(indices.len(), sheet_active * 6);
        assert!(indices.iter().all(|&idx| (idx as usize) < verts.len()));

        for v in &verts {
            assert!(v.pos.iter().all(|c| c.is_finite()));
            assert!(v.uv[0] >= 0.0 && v.uv[0] <= 1.0);
            assert!(v.uv[1] >= 0.0 && v.uv[1] <= 1.0);
            assert!(v.color.iter().all(|c| c.is_finite() && (0.0..=1.0).contains(c)));
        }

        // Verify CCW front-facing winding (+Z = cam_right x cam_up) on every quad.
        for q in 0..sheet_active {
            let v0 = Vec3::from(verts[q * 4].pos);
            let v1 = Vec3::from(verts[q * 4 + 1].pos);
            let v2 = Vec3::from(verts[q * 4 + 2].pos);
            let normal = (v1 - v0).cross(v2 - v0);
            if normal.length_squared() > 1e-10 {
                assert!(
                    (normal.normalize() - Vec3::Z).length() < 1e-4,
                    "quad {q} normal should face +Z"
                );
            }
        }
    }

    #[test]
    fn crit_fade_drip_lava_phase_transition_and_note_rainbow_color() {
        let mut engine = VanillaParticleEngine::with_seed(909);

        // Crit color fades green by 0.96 and blue by 0.90 per tick.
        engine.spawn_particle(
            EnumParticleTypes::Crit,
            [0.0, 10.0, 0.0],
            [0.5, 0.2, 0.0],
            &[],
        );
        let init_color = engine.particles().next().unwrap().color;
        engine.tick();
        let after_color = engine.particles().next().unwrap().color;
        assert!((after_color[1] - init_color[1] * 0.96).abs() < 1e-5);
        assert!((after_color[2] - init_color[2] * 0.90).abs() < 1e-5);

        // DripLava hangs on tile 113 for 40 ticks, then switches to falling tile 112.
        engine.clear();
        engine.spawn_particle(
            EnumParticleTypes::DripLava,
            [0.0, 20.0, 0.0],
            [0.0, 0.0, 0.0],
            &[],
        );
        assert_eq!(engine.particles().next().unwrap().texture_index, 113);
        for _ in 0..10 {
            engine.tick();
        }
        let hanging = engine.particles().next().unwrap();
        assert_eq!(hanging.texture_index, 113);
        let y_hanging = hanging.pos[1];

        for _ in 0..31 {
            engine.tick();
        }
        let falling = engine.particles().next().unwrap();
        assert_eq!(falling.texture_index, 112);
        assert!(falling.pos[1] < y_hanging);

        // Note color varies cleanly across distinct pitches.
        let c0 = note_block_color(0.0);
        let c1 = note_block_color(0.5);
        assert!((c0[0] - c1[0]).abs() > 0.01 || (c0[1] - c1[1]).abs() > 0.01);
        assert!((c0[3] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn filtered_mesh_and_extra_data_preservation() {
        let mut engine = VanillaParticleEngine::with_seed(1010);
        engine.handle_s2a_packet(
            EnumParticleTypes::Heart.id(),
            true,
            [0.0, 5.0, 0.0],
            [0.0, 0.0, 0.0],
            0.0,
            1,
            &[],
        );
        engine.handle_s2a_packet(
            EnumParticleTypes::ItemCrack.id(),
            true,
            [2.0, 5.0, 0.0],
            [0.0, 0.0, 0.0],
            0.0,
            1,
            &[276, 3],
        );

        let item_p = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::ItemCrack)
            .unwrap();
        assert_eq!(item_p.extra_data, [276, 3]);
        assert_eq!(item_p.kind.atlas(), ParticleAtlas::ItemAtlas);

        let mut sheet_verts = Vec::new();
        let mut sheet_indices = Vec::new();
        engine.build_particle_sheet_mesh_filtered(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            1.0,
            &mut sheet_verts,
            &mut sheet_indices,
            |p| p.kind.uses_particles_sheet(),
        );
        // Only Heart is native ParticlesSheet (ItemCrack is ItemAtlas).
        assert_eq!(sheet_verts.len(), 4);
        assert_eq!(sheet_indices.len(), 6);
        let heart_uv = particle_sheet_uv(80);
        assert!((sheet_verts[0].uv[0] - heart_uv[0]).abs() < 1e-6);
        assert!((sheet_verts[2].uv[1] - heart_uv[1]).abs() < 1e-6);
    }

    #[test]
    fn entity_fx_parity_for_splash_wake_footstep_angry_villager_and_explosion_frames() {
        let mut engine = VanillaParticleEngine::with_seed(1111);

        // `EntitySplashFX` overrides gravity to 0.04 and calls `nextTextureIndexX()` -> `20..=23`.
        engine.spawn_particle(EnumParticleTypes::WaterSplash, [0.0; 3], [0.0; 3], &[]);
        // `EntityRainFX` (`WaterDrop`) uses gravity 0.06 and `19..=22`.
        engine.spawn_particle(EnumParticleTypes::WaterDrop, [0.0; 3], [0.0; 3], &[]);
        // `EntityFishWakeFX` uses `maxAge = (int)(8.0 / (rand * 0.8 + 0.2))` in `8..=40`.
        engine.spawn_particle(EnumParticleTypes::WaterWake, [0.0; 3], [0.1, 0.0, 0.1], &[]);
        // `EntityHeartFX.AngryVillagerFactory` spawns at `y + 0.5`.
        engine.spawn_particle(EnumParticleTypes::VillagerAngry, [1.0, 2.0, 3.0], [0.0; 3], &[]);
        // `EntityFootStepFX` starts at alpha `0.2`.
        engine.spawn_particle(EnumParticleTypes::Footstep, [0.0; 3], [0.0; 3], &[]);

        let splash = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::WaterSplash)
            .unwrap();
        assert!((splash.gravity - 0.04).abs() < 1e-6);
        assert!((20..=23).contains(&splash.texture_index));

        let drop = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::WaterDrop)
            .unwrap();
        assert!((drop.gravity - 0.06).abs() < 1e-6);
        assert!((19..=22).contains(&drop.texture_index));

        let wake = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::WaterWake)
            .unwrap();
        assert!((8..=40).contains(&wake.max_age));

        let angry = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::VillagerAngry)
            .unwrap();
        assert!((angry.pos[1] - 2.5).abs() < 1e-6);

        let foot = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::Footstep)
            .unwrap();
        assert!((foot.render_color(0.0)[3] - 0.2).abs() < 1e-6);

        // `EntityLargeExplodeFX`: `age * 15 / maxAge`.
        assert_eq!(EnumParticleTypes::large_explosion_frame(0, 6), 0);
        assert_eq!(EnumParticleTypes::large_explosion_frame(3, 6), 7);
        assert_eq!(EnumParticleTypes::large_explosion_frame(6, 6), 15);
    }

    #[test]
    fn terrain_and_item_crack_meshes_resolve_cropped_atlas_uvs_separately_from_particle_sheet() {
        let mut engine = VanillaParticleEngine::with_seed(1212);
        // Spawn a Flame (sheet), BlockCrack (terrain), BlockDust (terrain), ItemCrack (item), Snowball (item).
        engine.spawn_particle(EnumParticleTypes::Flame, [0.0, 5.0, 0.0], [0.0; 3], &[]);
        engine.spawn_particle(EnumParticleTypes::BlockCrack, [1.0, 5.0, 0.0], [0.0; 3], &[18]); // leaves
        engine.spawn_particle(EnumParticleTypes::BlockDust, [2.0, 5.0, 0.0], [0.0; 3], &[1]); // stone
        engine.spawn_particle(EnumParticleTypes::ItemCrack, [3.0, 5.0, 0.0], [0.0; 3], &[260, 0]); // apple crumbs
        engine.spawn_particle(EnumParticleTypes::Snowball, [4.0, 5.0, 0.0], [0.0; 3], &[]);

        // Particle sheet only emits Flame (none of the crack/crumb particles fall back to index-0 dot).
        let mut sv = Vec::new();
        let mut si = Vec::new();
        engine.build_particle_sheet_mesh([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.5, &mut sv, &mut si);
        assert_eq!(sv.len(), 4);
        assert_eq!(si.len(), 6);

        // Terrain crack mesh emits BlockCrack + BlockDust with 1/4x1/4 cropped atlas UVs and tint.
        let mut tv = Vec::new();
        let mut ti = Vec::new();
        engine.build_terrain_crack_mesh(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.5,
            &mut tv,
            &mut ti,
            |block_state| match block_state {
                18 => Some(([0.25, 0.25, 0.50, 0.50], [0.4, 0.8, 0.3])),
                1 => Some(([0.50, 0.50, 0.75, 0.75], [1.0, 1.0, 1.0])),
                _ => None,
            },
        );
        assert_eq!(tv.len(), 8);
        assert_eq!(ti.len(), 12);
        // First quad (leaves) lies inside [0.25..0.50]^2 with 1/4 width (0.0625) and 0.6 * tint RGB.
        let u_span = tv[1].uv[0] - tv[0].uv[0];
        assert!((u_span - 0.0625).abs() < 1e-5);
        assert!((tv[0].color[0] - 0.6 * 0.4).abs() < 1e-5);
        assert!((tv[0].color[1] - 0.6 * 0.8).abs() < 1e-5);
        assert!((tv[0].color[2] - 0.6 * 0.3).abs() < 1e-5);

        // Item crack mesh emits ItemCrack (apple 260) + Snowball (332) with 1/4x1/4 cropped item atlas UVs.
        let mut iv = Vec::new();
        let mut ii = Vec::new();
        engine.build_item_crack_mesh(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.5,
            &mut iv,
            &mut ii,
            |item_id, _meta| match item_id {
                260 => Some([0.0, 0.5, 0.25, 0.75]),
                332 => Some([0.75, 0.0, 1.0, 0.25]),
                _ => None,
            },
        );
        assert_eq!(iv.len(), 8);
        assert_eq!(ii.len(), 12);
        for v in &iv[0..4] {
            assert!((0.0 - 1e-6..=0.25 + 1e-6).contains(&v.uv[0]));
            assert!((0.5 - 1e-6..=0.75 + 1e-6).contains(&v.uv[1]));
        }
        for v in &iv[4..8] {
            assert!((0.75 - 1e-6..=1.0 + 1e-6).contains(&v.uv[0]));
            assert!((0.0 - 1e-6..=0.25 + 1e-6).contains(&v.uv[1]));
        }
    }

    #[test]
    fn drip_water_hangs_then_falls_and_spawns_splash_on_landing() {
        let mut engine = VanillaParticleEngine::with_seed(1313);
        let spawned = engine.handle_s2a_packet(
            EnumParticleTypes::DripWater.id(),
            true,
            [5.5, 10.0, 5.5],
            [0.0, 0.0, 0.0],
            0.0,
            1,
            &[],
        );
        assert_eq!(spawned, 1);

        let initial = engine.particles().next().unwrap();
        assert_eq!(initial.kind, EnumParticleTypes::DripWater);
        assert_eq!(initial.color, [0.2, 0.3, 1.0, 1.0]);
        assert!((initial.gravity - 0.06).abs() < 1e-6);
        assert_eq!(initial.variant, 40); // bob_timer = 40 ticks
        assert_eq!(initial.texture_index, 113);

        // Hang on ceiling for 20 ticks: stays near y=10 with hanging sprite 113 and blue tint.
        for _ in 0..20 {
            engine.tick();
        }
        let hanging = engine.particles().next().unwrap();
        assert_eq!(hanging.texture_index, 113);
        assert_eq!(hanging.color, [0.2, 0.3, 1.0, 1.0]);
        assert!((hanging.pos[1] - 10.0).abs() < 0.05);

        // Advance past bob_timer=40: detaches and falls with sprite 112 under gravity 0.06.
        for _ in 0..22 {
            engine.tick();
        }
        let falling = engine.particles().next().unwrap();
        assert_eq!(falling.texture_index, 112);
        assert!(falling.pos[1] < 9.9);

        // Land on a solid floor at y <= 8: drip expires and spawns a WaterSplash!
        let mut landed = false;
        for _ in 0..40 {
            engine.tick_with_ground(|_x, y, _z| y <= 8);
            if engine
                .particles()
                .any(|p| p.kind == EnumParticleTypes::WaterSplash)
            {
                landed = true;
                break;
            }
        }
        assert!(landed, "DripWater must spawn WaterSplash on landing");
        assert!(
            engine
                .particles()
                .all(|p| p.kind != EnumParticleTypes::DripWater),
            "DripWater must expire immediately upon landing"
        );
    }

    #[test]
    fn fish_wake_expands_bluish_white_ring_frames_on_water_surface() {
        let mut engine = VanillaParticleEngine::with_seed(1414);
        engine.spawn_particle(
            EnumParticleTypes::WaterWake,
            [0.0, 62.9, 0.0],
            [0.08, 0.0, -0.04],
            &[],
        );

        let p0 = *engine.particles().next().unwrap();
        // Bluish-white ring tint (blue >= green >= red) and frames cycle through 19..=22.
        assert!(p0.color[2] >= p0.color[1] && p0.color[1] >= p0.color[0]);
        assert!((p0.gravity).abs() < 1e-6);
        assert_eq!(p0.texture_index, 19);

        let size0 = p0.render_half_size(0.0);
        let alpha0 = p0.render_color(0.0)[3];

        let mut seen_frames = vec![p0.texture_index];
        for _ in 0..4 {
            engine.tick();
            if let Some(p) = engine.particles().next() {
                seen_frames.push(p.texture_index);
            }
        }
        assert_eq!(seen_frames, vec![19, 20, 21, 22, 19]);

        let p_later = engine.particles().next().unwrap();
        assert!(
            (p_later.pos[1] - 62.9).abs() < 1e-5,
            "fishWake must stay on water surface"
        );
        // Exact `EntityFishWakeFX.java`: inherits `EntityFX.renderParticle` (constant scale & alpha = 1.0).
        assert!(
            (p_later.render_half_size(0.0) - size0).abs() < 1e-6,
            "fishWake scale must remain constant per EntityFishWakeFX.java"
        );
        assert!(
            (p_later.render_color(0.0)[3] - alpha0).abs() < 1e-6 && (alpha0 - 1.0).abs() < 1e-6,
            "fishWake alpha must remain 1.0 per EntityFishWakeFX.java"
        );
    }

    #[test]
    fn mob_appearance_ticks_countdown_and_smooth_alpha_curve() {
        let mut engine = VanillaParticleEngine::with_seed(1515);
        assert_eq!(engine.mob_appearance_ticks, 0);
        assert_eq!(engine.mob_appearance_alpha(), 0.0);

        let spawned = engine.handle_s2a_packet(
            EnumParticleTypes::MobAppearance.id(),
            false,
            [100.0, 64.0, 100.0],
            [0.0; 3],
            0.0,
            1,
            &[],
        );
        assert_eq!(spawned, 1);
        // Exact vanilla `MobAppearance.java`: 30 ticks (NOT 100!).
        assert_eq!(engine.mob_appearance_ticks, 30);

        // MobAppearance MUST NOT emit an angry-villager thundercloud (`81`) into `particles.png`.
        assert_ne!(EnumParticleTypes::MobAppearance.base_texture_index(), 81);
        assert!(!VanillaParticleEngine::is_sheet_renderable(
            EnumParticleTypes::MobAppearance
        ));
        let mut sv = Vec::new();
        let mut si = Vec::new();
        engine.build_particle_sheet_mesh([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.0, &mut sv, &mut si);
        assert!(sv.is_empty() && si.is_empty());

        let alpha_start = engine.mob_appearance_alpha();
        assert!(alpha_start > 0.0 && alpha_start <= 0.1);

        // At midpoint (15 ticks remaining), reaches smooth peak of 0.55 (`0.05 + 0.5 * sin(pi/2)`).
        for _ in 0..15 {
            engine.tick();
        }
        assert_eq!(engine.mob_appearance_ticks, 15);
        let alpha_mid = engine.mob_appearance_alpha();
        assert!(
            (alpha_mid - 0.55).abs() < 1e-5,
            "expected peak 0.55 at midpoint, got {alpha_mid}"
        );

        // All ticks in 1..=29 remain strictly in (0.0, 0.55].
        for _ in 0..14 {
            engine.tick();
            let a = engine.mob_appearance_alpha();
            assert!(a > 0.0 && a <= 0.55, "alpha out of bounds: {a}");
        }
        assert_eq!(engine.mob_appearance_ticks, 1);
        assert!(engine.mob_appearance_alpha() < alpha_mid);

        // Final tick expires countdown cleanly to 0.0.
        engine.tick();
        assert_eq!(engine.mob_appearance_ticks, 0);
        assert_eq!(engine.mob_appearance_alpha(), 0.0);
    }

    #[test]
    fn non_sheet_atlases_for_explosion_large_barrier_footstep_item_take_and_mob_appearance() {
        assert_eq!(EnumParticleTypes::ExplosionLarge.atlas(), ParticleAtlas::ExplosionAtlas);
        assert_eq!(EnumParticleTypes::Barrier.atlas(), ParticleAtlas::ItemAtlas);
        assert_eq!(EnumParticleTypes::Footstep.atlas(), ParticleAtlas::Footstep);
        assert_eq!(EnumParticleTypes::ItemTake.atlas(), ParticleAtlas::Special);
        assert_eq!(EnumParticleTypes::MobAppearance.atlas(), ParticleAtlas::Special);

        // None of these may emit angry-villager thundercloud (`81`) or draw on `particles.png`.
        for kind in [
            EnumParticleTypes::ExplosionLarge,
            EnumParticleTypes::Barrier,
            EnumParticleTypes::Footstep,
            EnumParticleTypes::ItemTake,
            EnumParticleTypes::MobAppearance,
        ] {
            assert!(!VanillaParticleEngine::is_sheet_renderable(kind));
            assert_ne!(kind.base_texture_index(), 81);
            assert_ne!(kind.texture_index_at_age(0, 30, 0, false), 81);
        }

        let mut engine = VanillaParticleEngine::with_seed(1616);
        engine.spawn_particle(EnumParticleTypes::Barrier, [1.0, 64.0, 1.0], [0.0; 3], &[]);
        engine.spawn_particle(EnumParticleTypes::Footstep, [2.0, 64.0, 2.0], [0.0; 3], &[]);
        engine.spawn_particle(EnumParticleTypes::ItemTake, [3.0, 64.0, 3.0], [0.0; 3], &[]);

        // Nothing leaked to `particles.png`.
        let mut sv = Vec::new();
        let mut si = Vec::new();
        engine.build_particle_sheet_mesh([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.0, &mut sv, &mut si);
        assert!(sv.is_empty());

        // Barrier renders uncropped from ItemAtlas with item ID 166.
        let mut iv = Vec::new();
        let mut ii = Vec::new();
        engine.build_item_crack_mesh(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.0,
            &mut iv,
            &mut ii,
            |item_id, _| {
                if item_id == 166 {
                    Some([0.25, 0.5, 0.5, 0.75])
                } else {
                    None
                }
            },
        );
        assert_eq!(iv.len(), 4);
        assert!((iv[1].uv[0] - iv[0].uv[0] - 0.25).abs() < 1e-6);

        // Footstep renders as horizontal ground quad on `footprint.png` (`[0..1]` UV, constant Y).
        let mut fv = Vec::new();
        let mut fi = Vec::new();
        engine.build_footstep_mesh(0.0, &mut fv, &mut fi);
        assert_eq!(fv.len(), 4);
        assert_eq!(fi.len(), 6);
        assert!(fv.iter().all(|v| (v.pos[1] - 64.005).abs() < 1e-6));
    }

    #[test]
    fn lit_mesh_builders_dim_normal_particles_and_keep_fullbright_emissive() {
        assert!(is_fullbright_particle(EnumParticleTypes::Flame));
        assert!(is_fullbright_particle(EnumParticleTypes::Lava));
        assert!(is_fullbright_particle(EnumParticleTypes::Portal));
        assert!(is_fullbright_particle(EnumParticleTypes::EnchantmentTable));
        assert!(is_fullbright_particle(EnumParticleTypes::FireworksSpark));
        assert!(!is_fullbright_particle(EnumParticleTypes::SmokeNormal));
        assert!(!is_fullbright_particle(EnumParticleTypes::BlockCrack));
        assert!(!is_fullbright_particle(EnumParticleTypes::ItemCrack));

        let mut engine = VanillaParticleEngine::with_seed(1717);
        engine.spawn_particle(EnumParticleTypes::Flame, [0.5, 5.5, 0.5], [0.0; 3], &[]);
        engine.spawn_particle(EnumParticleTypes::Heart, [1.5, 5.5, 0.5], [0.0; 3], &[]);
        engine.spawn_particle(EnumParticleTypes::BlockCrack, [2.5, 5.5, 0.5], [0.0; 3], &[1]);
        engine.spawn_particle(EnumParticleTypes::ItemCrack, [3.5, 5.5, 0.5], [0.0; 3], &[260, 0]);

        let dark_light = |_: i32, _: i32, _: i32| [0.2_f32, 0.25, 0.3];

        let mut sv = Vec::new();
        let mut si = Vec::new();
        engine.build_particles_mesh_lit(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.0,
            dark_light,
            &mut sv,
            &mut si,
        );
        assert_eq!(sv.len(), 8);
        // Flame (first quad) stays fullbright `[1.0, 1.0, 1.0]`.
        assert!((sv[0].color[0] - 1.0).abs() < 1e-5);
        assert!((sv[0].color[1] - 1.0).abs() < 1e-5);
        assert!((sv[0].color[2] - 1.0).abs() < 1e-5);
        // Heart (second quad) is dimmed by dark_light.
        assert!((sv[4].color[0] - 0.2).abs() < 1e-5);
        assert!((sv[4].color[1] - 0.25).abs() < 1e-5);
        assert!((sv[4].color[2] - 0.3).abs() < 1e-5);

        // Terrain crack lit multiplies 0.6 * tint * light.
        let mut tv = Vec::new();
        let mut ti = Vec::new();
        engine.build_terrain_crack_mesh_lit(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.0,
            &mut tv,
            &mut ti,
            |_| Some(([0.0, 0.0, 0.25, 0.25], [1.0, 1.0, 1.0])),
            dark_light,
        );
        assert_eq!(tv.len(), 4);
        assert!((tv[0].color[0] - 0.6 * 0.2).abs() < 1e-5);
        assert!((tv[0].color[1] - 0.6 * 0.25).abs() < 1e-5);
        assert!((tv[0].color[2] - 0.6 * 0.3).abs() < 1e-5);

        // Item crack lit multiplies white * light.
        let mut iv = Vec::new();
        let mut ii = Vec::new();
        engine.build_item_crack_mesh_lit(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.0,
            &mut iv,
            &mut ii,
            |_, _| Some([0.0, 0.0, 0.25, 0.25]),
            dark_light,
        );
        assert_eq!(iv.len(), 4);
        assert!((iv[0].color[0] - 0.2).abs() < 1e-5);
        assert!((iv[0].color[1] - 0.25).abs() < 1e-5);
        assert!((iv[0].color[2] - 0.3).abs() < 1e-5);
    }

    #[test]
    fn world_collision_stops_debris_on_floors_walls_and_kills_airborne_bubbles() {
        let mut engine = VanillaParticleEngine::with_seed(1818);

        // 1. BlockDust falling onto floor at y <= 9 (top surface at y = 10.0) and moving toward +X wall at x >= 2.
        engine.spawn_particle(
            EnumParticleTypes::BlockDust,
            [1.8, 10.05, 0.5],
            [0.5, -0.2, 0.0],
            &[1],
        );
        engine.tick_with_world(
            |x, y, _| y <= 9 || x >= 2,
            |_, _, _| false,
        );
        let dust = engine.particles().next().unwrap();
        assert!(dust.on_ground, "BlockDust must land on solid floor");
        assert!((dust.pos[1] - 10.0).abs() < 1e-4, "must stop at floor top y=10.0");
        assert!(dust.vel[1].abs() < 1e-6, "vy must be zeroed on floor hit");
        assert!(dust.pos[0] < 2.0, "must not pass into solid +X wall");
        assert!(dust.vel[0].abs() < 1e-6, "vx must be zeroed on wall hit");

        // 2. WaterBubble survives underwater (y <= 62) and dies immediately upon exiting into air (y >= 63).
        engine.clear();
        engine.spawn_particle(
            EnumParticleTypes::WaterBubble,
            [0.5, 62.5, 0.5],
            [0.0, 0.0, 0.0],
            &[],
        );
        engine.tick_with_world(|_, _, _| false, |_, y, _| y <= 62);
        assert_eq!(engine.len(), 1, "bubble must stay alive inside water");

        engine.clear();
        engine.spawn_particle(
            EnumParticleTypes::WaterBubble,
            [0.5, 63.5, 0.5],
            [0.0, 0.0, 0.0],
            &[],
        );
        engine.tick_with_world(|_, _, _| false, |_, y, _| y <= 62);
        assert!(engine.is_empty(), "bubble must die immediately outside water");
    }

    #[test]
    fn firework_burst_spawns_all_five_shapes_with_colors_fade_trail_and_twinkle() {
        let mut engine = VanillaParticleEngine::with_seed(1919);

        for shape in 0..=4_u8 {
            engine.clear();
            engine.spawn_firework_burst(
                [0.0, 80.0, 0.0],
                shape,
                &[0xFF_00_00],
                &[0x00_00_FF],
                true,
                true,
            );
            assert!(
                engine.len() >= 70,
                "shape {shape} should spawn full firework burst, got {}",
                engine.len()
            );
            for p in engine.particles() {
                assert_eq!(p.kind, EnumParticleTypes::FireworksSpark);
                assert!((p.color[0] - 1.0).abs() < 1e-4);
                assert!(p.color[1] < 1e-4);
                assert!(p.color[2] < 1e-4);
            }
        }

        // Verify trail spawning and fade color shift over ticks.
        engine.clear();
        engine.spawn_firework_burst(
            [0.0, 80.0, 0.0],
            4,
            &[0xFF_00_00],
            &[0x00_00_FF],
            true,
            true,
        );
        let initial_len = engine.len();
        for _ in 0..5 {
            engine.tick();
        }
        assert!(
            engine.len() > initial_len,
            "trail=true should spawn additional trailing sparks"
        );

        // Advance past half lifetime so fade_color blends red -> blue.
        for _ in 0..32 {
            engine.tick();
        }
        assert!(
            engine.particles().any(|p| p.color[2] > 0.1),
            "fade_colors should shift spark RGB toward blue after half lifetime"
        );
    }

    #[test]
    fn drip_lava_is_fullbright_and_footstep_lit_darkens_in_caves() {
        assert!(is_fullbright_particle(EnumParticleTypes::DripLava));
        assert!(!is_fullbright_particle(EnumParticleTypes::DripWater));

        let mut engine = VanillaParticleEngine::with_seed(2020);
        engine.spawn_particle(EnumParticleTypes::DripLava, [1.5, 10.5, 2.5], [0.0; 3], &[]);
        engine.spawn_particle(EnumParticleTypes::DripWater, [3.5, 10.5, 2.5], [0.0; 3], &[]);
        engine.spawn_particle(EnumParticleTypes::Footstep, [4.25, 10.0, -1.75], [0.0; 3], &[]);

        let cave_rgb = |_: i32, _: i32, _: i32| [0.15_f32, 0.2, 0.25];
        let mut sv = Vec::new();
        let mut si = Vec::new();
        engine.build_particles_mesh_lit(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.0,
            cave_rgb,
            &mut sv,
            &mut si,
        );
        assert_eq!(sv.len(), 8);
        // DripLava (first quad) stays fullbright `[1.0, 1.0, 0.5]` even in pitch-black cave.
        assert!((sv[0].color[0] - 1.0).abs() < 1e-5);
        assert!((sv[0].color[1] - 1.0).abs() < 1e-5);
        assert!((sv[0].color[2] - 0.5).abs() < 1e-5);
        // DripWater (second quad, base `[0.2, 0.3, 1.0]`) dims by cave light.
        assert!((sv[4].color[0] - 0.2 * 0.15).abs() < 1e-5);
        assert!((sv[4].color[1] - 0.3 * 0.2).abs() < 1e-5);
        assert!((sv[4].color[2] - 1.0 * 0.25).abs() < 1e-5);

        // Footstep lit darkens in caves (`EntityFootStepFX.java:42`), while unlit stays at 1.0.
        let mut fv_lit = Vec::new();
        let mut fi_lit = Vec::new();
        let mut sampled_pos = None;
        engine.build_footstep_mesh_lit(
            0.0,
            |x, y, z| {
                sampled_pos = Some((x, y, z));
                0.25
            },
            &mut fv_lit,
            &mut fi_lit,
        );
        assert_eq!(sampled_pos, Some((4.25, 10.0, -1.75)));
        assert_eq!(fv_lit.len(), 4);
        assert_eq!(fi_lit.len(), 6);
        for v in &fv_lit {
            assert!((v.color[0] - 0.25).abs() < 1e-6);
            assert!((v.color[1] - 0.25).abs() < 1e-6);
            assert!((v.color[2] - 0.25).abs() < 1e-6);
            assert!((v.color[3] - 0.2).abs() < 1e-6);
        }

        let mut fv_unlit = Vec::new();
        let mut fi_unlit = Vec::new();
        engine.build_footstep_mesh(0.0, &mut fv_unlit, &mut fi_unlit);
        assert_eq!(fv_unlit.len(), 4);
        for v in &fv_unlit {
            assert!((v.color[0] - 1.0).abs() < 1e-6);
            assert!((v.color[1] - 1.0).abs() < 1e-6);
            assert!((v.color[2] - 1.0).abs() < 1e-6);
            assert!((v.color[3] - 0.2).abs() < 1e-6);
        }
    }

    #[test]
    fn spawn_colored_spell_respects_vanilla_16_block_distance_cull() {
        let mut engine = VanillaParticleEngine::with_seed(77);
        engine.set_viewer_pos(Some([0.0, 64.0, 0.0]));
        // 20 blocks away (> 16 blocks, distSq = 400 > 256): culled!
        engine.spawn_colored_spell(
            EnumParticleTypes::Spell,
            [20.0, 64.0, 0.0],
            [0.1, 0.2, 0.0],
            2.0,
            [0.8, 0.2, 0.4],
        );
        assert!(engine.is_empty());
        // 5 blocks away (<= 16 blocks): spawned with exact velocity multiplier & RGB tint!
        engine.spawn_colored_spell(
            EnumParticleTypes::SpellInstant,
            [5.0, 64.0, 0.0],
            [0.1, 0.2, 0.0],
            2.5,
            [0.9, 0.1, 0.2],
        );
        assert_eq!(engine.len(), 1);
        let p = engine.particles().next().unwrap();
        assert!((p.color[0] - 0.9).abs() < 1e-6);
        assert!((p.color[1] - 0.1).abs() < 1e-6);
        assert!((p.color[2] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn pass21_vanilla_particles_collision_water_lava_firework_and_rain_1to1() {
        // 1. Suspended dies outside water (`EntitySuspendFX.java:28-30`)
        let mut engine = VanillaParticleEngine::with_seed(42);
        engine.spawn_particle(EnumParticleTypes::Suspended, [0.5, 10.5, 0.5], [0.0; 3], &[]);
        engine.tick_with_world(|_, _, _| false, |_, _, _| false);
        assert!(engine.is_empty(), "Suspended must die immediately outside water");

        // 2. DripLava continues reddening past bobTimer=40 while falling (`EntityDropParticleFX.java:58-59`)
        engine.spawn_particle(EnumParticleTypes::DripLava, [0.5, 80.5, 0.5], [0.0; 3], &[]);
        for _ in 0..40 {
            engine.tick();
        }
        let g40 = engine.particles().next().unwrap().color[1];
        for _ in 0..10 {
            engine.tick();
        }
        let g50 = engine.particles().next().unwrap().color[1];
        assert!(g50 < g40, "DripLava green channel must keep decreasing past age 40 ({g50} < {g40})");

        // 3. Empty Firework Colors defaults to ItemDye.dyeColors[0] (Black 0x1E1B1B, `EntityFirework.java:250`)
        engine.clear();
        engine.spawn_firework_burst([0.0, 20.0, 0.0], 0, &[], &[], false, false);
        let spark = engine
            .particles()
            .find(|p| p.kind == EnumParticleTypes::FireworksSpark && p.custom_uv.is_none())
            .unwrap();
        assert!(
            (spark.color[0] - (0x1E as f32 / 255.0)).abs() < 1e-4
                && (spark.color[1] - (0x1B as f32 / 255.0)).abs() < 1e-4
                && (spark.color[2] - (0x1B as f32 / 255.0)).abs() < 1e-4,
            "Empty firework colors must default to ItemDye.dyeColors[0] (0x1E1B1B)"
        );

        // 4. Snowball particle tint is pure white (1.0, 1.0, 1.0, `EntityBreakingFX.java:29`)
        engine.clear();
        engine.spawn_particle(EnumParticleTypes::Snowball, [0.0, 5.0, 0.0], [0.0; 3], &[]);
        let sb = engine.particles().next().unwrap();
        assert_eq!(sb.color, [1.0, 1.0, 1.0, 1.0]);

        // 5. Heart collides with ceiling & boosts horizontal velocity (`EntityHeartFX.java:47-50`)
        engine.clear();
        engine.spawn_particle(EnumParticleTypes::Heart, [0.5, 4.99, 0.5], [0.0; 3], &[]);
        {
            let h = engine.particles.front_mut().unwrap();
            h.vel = [0.2, 0.1, 0.0];
        }
        engine.tick_with_ground(|_, y, _| y >= 5);
        let h_after = engine.particles().next().unwrap();
        assert!(h_after.pos[1] < 5.0, "Heart must collide with solid ceiling at y=5");
    }
}
