//! Extended Minecraft 1.8.9 mob models and `S0EPacketSpawnObject` world object models.
//!
//! Geometry, UV coordinates, texture sheet sizes, pivots, and animation math are ported
//! directly from the decompiled vanilla 1.8.9 client models:
//! `ModelHorse`, `ModelIronGolem`, `ModelBlaze`, `ModelGhast`, `ModelWitch`,
//! `ModelSilverfish`, `ModelBat`, `ModelOcelot`, `ModelRabbit`, `ModelSnowMan`,
//! `ModelWither`, `ModelGuardian`, `ModelDragon`, `ModelBoat`, `ModelMinecart`,
//! `ModelArmorStand`, and `RenderArrow` / `RenderTNTPrimed`.

use crate::geometry::append_quad;
use core::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
use glam::{Mat4, Vec3};

use crate::biped::{
    DEFAULT_COLOR, HURT_FLASH_COLOR, LIVING_ENTITY_Y_OFFSET, PLAYER_RENDER_SCALE, PlayerAnimState,
    wrap_degrees,
};
use crate::box_mesh::{EntityVertex, MODEL_SCALE, ModelBoxPart};
use crate::held_item_3d::{
    HeldBlockFaceUvs, append_held_block_for_item_id, build_held_chest_mesh,
};

/// Vanilla 1.8.9 `EntityList` mob type IDs supported by [`build_extra_mob_mesh`].
pub use valkyria_core::entities::{
    MOB_ID_GHAST, MOB_ID_SILVERFISH, MOB_ID_BLAZE, MOB_ID_ENDER_DRAGON, MOB_ID_WITHER, MOB_ID_BAT,
    MOB_ID_WITCH, MOB_ID_GUARDIAN, MOB_ID_SNOWMAN, MOB_ID_OCELOT, MOB_ID_IRON_GOLEM, MOB_ID_HORSE,
    MOB_ID_RABBIT,
};

/// Vanilla 1.8.9 `S0EPacketSpawnObject` (`NetHandlerPlayClient.handleSpawnObject`) object type IDs
/// supported by [`build_object_mesh`] and [`build_object_billboard_mesh`].
pub const OBJ_ID_BOAT: u8 = 1;
pub const OBJ_ID_DROPPED_ITEM: u8 = 2;
pub const OBJ_ID_MINECART: u8 = 10;
pub const OBJ_ID_PRIMED_TNT: u8 = 50;
pub const OBJ_ID_ENDER_CRYSTAL: u8 = 51;
pub const OBJ_ID_ARROW: u8 = 60;
pub const OBJ_ID_SNOWBALL: u8 = 61;
pub const OBJ_ID_EGG: u8 = 62;
pub const OBJ_ID_FIREBALL: u8 = 63;
pub const OBJ_ID_SMALL_FIREBALL: u8 = 64;
pub const OBJ_ID_ENDER_PEARL: u8 = 65;
pub const OBJ_ID_WITHER_SKULL: u8 = 66;
pub const OBJ_ID_FALLING_BLOCK: u8 = 70;
pub const OBJ_ID_ITEM_FRAME: u8 = 71;
pub const OBJ_ID_ENDER_EYE: u8 = 72;
pub const OBJ_ID_POTION: u8 = 73;
pub const OBJ_ID_EXP_BOTTLE: u8 = 75;
pub const OBJ_ID_FIREWORK_ROCKET: u8 = 76;
pub const OBJ_ID_LEASH_KNOT: u8 = 77;
pub const OBJ_ID_ARMOR_STAND: u8 = 78;
pub const OBJ_ID_FISHING_HOOK: u8 = 90;

/// Exact `RenderSnowball.doRender` billboard sprite scale (`GlStateManager.scale(0.5F, 0.5F, 0.5F)`).
pub const THROWABLE_SPRITE_SCALE: f32 = 0.5;
/// Exact `RenderManager` scale for `EntityLargeFireball` (`new RenderFireball(this, 2.0F)`).
pub const LARGE_FIREBALL_SCALE: f32 = 2.0;
/// Exact `RenderManager` scale for `EntitySmallFireball` (`new RenderFireball(this, 0.5F)`).
pub const SMALL_FIREBALL_SCALE: f32 = 0.5;
/// Exact `RenderFish.doRender` scale for `EntityFishHook` bobber (`GlStateManager.scale(0.5F, 0.5F, 0.5F)`).
pub const FISH_HOOK_SCALE: f32 = 0.5;
/// Exact `RenderFish.doRender` UV rectangle `[u0, v0, u1, v1]` inside `textures/particle/particles.png`
/// (`(1, 2)` cell of the `16×16` particle sheet: `u = 1/16..2/16`, `v = 2/16..3/16`).
pub const FISH_HOOK_PARTICLE_UV: [f32; 4] = [0.0625, 0.125, 0.125, 0.1875];

/// Maps every vanilla 1.8.9 `S0EPacketSpawnObject` throwable/sprite entity type ID to its
/// `ItemAtlas` sprite key, matching `RenderManager.java:164-172` (`RenderSnowball`, `RenderPotion`,
/// `RenderFireball`):
/// - `61` (`EntitySnowball`) -> `"snowball"`
/// - `62` (`EntityEgg`) -> `"egg"`
/// - `63` (`EntityLargeFireball`) -> `"fireball"` (scale `2.0`)
/// - `64` (`EntitySmallFireball`) -> `"fireball"` (scale `0.5`)
/// - `65` (`EntityEnderPearl`) -> `"ender_pearl"`
/// - `72` (`EntityEnderEye`) -> `"ender_eye"`
/// - `73` (`EntityPotion`) -> `"potion_bottle_splash"`
/// - `75` (`EntityExpBottle`) -> `"experience_bottle"`
/// - `76` (`EntityFireworkRocket`) -> `"fireworks"`
#[inline]
#[must_use]
pub const fn s0e_object_item_sprite(obj_type: i8) -> Option<&'static str> {
    match obj_type {
        61 => Some("snowball"),
        62 => Some("egg"),
        63 | 64 => Some("fireball"),
        65 => Some("ender_pearl"),
        72 => Some("ender_eye"),
        73 => Some("potion_bottle_splash"),
        75 => Some("experience_bottle"),
        76 => Some("fireworks"),
        _ => None,
    }
}

/// Returns the exact vanilla 1.8.9 billboard render scale from `RenderManager.java:164-172` /
/// `RenderSnowball.java:26` / `RenderFireball.java:27` for sprite-rendered `S0E` projectiles:
/// - `63` (`EntityLargeFireball`): `2.0`
/// - `61, 62, 64, 65, 72, 73, 75, 76`: `0.5`
#[inline]
#[must_use]
pub const fn s0e_object_sprite_scale(obj_type: i8) -> Option<f32> {
    match obj_type {
        63 => Some(LARGE_FIREBALL_SCALE),
        61 | 62 | 64 | 65 | 72 | 73 | 75 | 76 => Some(THROWABLE_SPRITE_SCALE),
        _ => None,
    }
}

/// Returns the exact vanilla 1.8.9 numeric `Item` ID associated with each `RenderSnowball` /
/// `RenderPotion` / `RenderFireball` `S0E` projectile (`RenderManager.java:164-172`).
#[cfg(test)]
#[inline]
#[must_use]
const fn s0e_object_item_id(obj_type: i8) -> Option<i16> {
    match obj_type {
        61 => Some(332),      // minecraft:snowball
        62 => Some(344),      // minecraft:egg
        63 | 64 => Some(385), // minecraft:fire_charge
        65 => Some(368),      // minecraft:ender_pearl
        72 => Some(381),      // minecraft:ender_eye
        73 => Some(373),      // minecraft:potion
        75 => Some(384),      // minecraft:experience_bottle
        76 => Some(401),      // minecraft:fireworks
        _ => None,
    }
}

/// Extended Minecraft 1.8.9 mob model kinds handled by [`build_extra_mob_mesh`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ExtraMobKind {
    Horse,
    IronGolem,
    Blaze,
    Ghast,
    Witch,
    Silverfish,
    Bat,
    Ocelot,
    Rabbit,
    Snowman,
    Wither,
    Guardian,
    EnderDragon,
}

impl ExtraMobKind {
    /// All 13 extended mob kinds in canonical order.
    pub const ALL: [ExtraMobKind; 13] = [
        Self::Horse,
        Self::IronGolem,
        Self::Blaze,
        Self::Ghast,
        Self::Witch,
        Self::Silverfish,
        Self::Bat,
        Self::Ocelot,
        Self::Rabbit,
        Self::Snowman,
        Self::Wither,
        Self::Guardian,
        Self::EnderDragon,
    ];

    /// Maps a vanilla 1.8.9 `S0F SpawnMob` entity type ID to an [`ExtraMobKind`].
    #[must_use]
    pub const fn from_mob_type(mob_type: u8) -> Option<Self> {
        match mob_type {
            MOB_ID_HORSE => Some(Self::Horse),
            MOB_ID_IRON_GOLEM => Some(Self::IronGolem),
            MOB_ID_BLAZE => Some(Self::Blaze),
            MOB_ID_GHAST => Some(Self::Ghast),
            MOB_ID_WITCH => Some(Self::Witch),
            MOB_ID_SILVERFISH => Some(Self::Silverfish),
            MOB_ID_BAT => Some(Self::Bat),
            MOB_ID_OCELOT => Some(Self::Ocelot),
            MOB_ID_RABBIT => Some(Self::Rabbit),
            MOB_ID_SNOWMAN => Some(Self::Snowman),
            MOB_ID_WITHER => Some(Self::Wither),
            MOB_ID_GUARDIAN => Some(Self::Guardian),
            MOB_ID_ENDER_DRAGON => Some(Self::EnderDragon),
            _ => None,
        }
    }

    /// Returns the vanilla 1.8.9 `EntityList` mob type ID for this kind.
    #[must_use]
    pub const fn mob_type_id(self) -> u8 {
        match self {
            Self::Horse => MOB_ID_HORSE,
            Self::IronGolem => MOB_ID_IRON_GOLEM,
            Self::Blaze => MOB_ID_BLAZE,
            Self::Ghast => MOB_ID_GHAST,
            Self::Witch => MOB_ID_WITCH,
            Self::Silverfish => MOB_ID_SILVERFISH,
            Self::Bat => MOB_ID_BAT,
            Self::Ocelot => MOB_ID_OCELOT,
            Self::Rabbit => MOB_ID_RABBIT,
            Self::Snowman => MOB_ID_SNOWMAN,
            Self::Wither => MOB_ID_WITHER,
            Self::Guardian => MOB_ID_GUARDIAN,
            Self::EnderDragon => MOB_ID_ENDER_DRAGON,
        }
    }

    /// Returns the exact vanilla 1.8.9 texture sheet dimensions `(width, height)` in pixels.
    #[must_use]
    pub const fn texture_dimensions(self) -> (f32, f32) {
        match self {
            Self::Horse | Self::IronGolem => (128.0, 128.0),
            Self::Blaze | Self::Ghast | Self::Silverfish | Self::Ocelot | Self::Rabbit => {
                (64.0, 32.0)
            }
            Self::Witch => (64.0, 128.0),
            Self::Bat | Self::Snowman | Self::Wither | Self::Guardian => (64.0, 64.0),
            Self::EnderDragon => (256.0, 256.0),
        }
    }

    /// Returns the default vanilla 1.8.9 asset texture path for this mob kind.
    #[must_use]
    pub const fn texture_path(self) -> &'static str {
        match self {
            Self::Horse => "textures/entity/horse/horse_white.png",
            Self::IronGolem => "textures/entity/iron_golem.png",
            Self::Blaze => "textures/entity/blaze.png",
            Self::Ghast => "textures/entity/ghast/ghast.png",
            Self::Witch => "textures/entity/witch.png",
            Self::Silverfish => "textures/entity/silverfish.png",
            Self::Bat => "textures/entity/bat.png",
            Self::Ocelot => "textures/entity/cat/ocelot.png",
            Self::Rabbit => "textures/entity/rabbit/brown.png",
            Self::Snowman => "textures/entity/snowman.png",
            Self::Wither => "textures/entity/wither/wither.png",
            Self::Guardian => "textures/entity/guardian.png",
            Self::EnderDragon => "textures/entity/enderdragon/dragon.png",
        }
    }
}

/// Builds and appends animated Minecraft 1.8.9 geometry for an extended mob type at `world_pos`.
///
/// Returns `true` if `mob_type` matched one of the 13 [`ExtraMobKind`] variants and geometry was
/// appended, or `false` without mutating `vertices`/`indices` if unrecognized.
pub fn build_extra_mob_mesh(
    mob_type: u8,
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> bool {
    let Some(kind) = ExtraMobKind::from_mob_type(mob_type) else {
        return false;
    };

    match kind {
        ExtraMobKind::Horse => build_horse_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::IronGolem => build_iron_golem_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::Blaze => build_blaze_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::Ghast => build_ghast_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::Witch => build_witch_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::Silverfish => build_silverfish_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::Bat => build_bat_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::Ocelot => build_ocelot_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::Rabbit => build_rabbit_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::Snowman => build_snowman_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::Wither => build_wither_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::Guardian => build_guardian_mesh(world_pos, anim, vertices, indices),
        ExtraMobKind::EnderDragon => build_ender_dragon_mesh(world_pos, anim, vertices, indices),
    }

    true
}

/// Builds and appends Minecraft 1.8.9 geometry for a `S0EPacketSpawnObject` world object entity.
///
/// Supported `obj_type` IDs (all 21 vanilla `NetHandlerPlayClient.handleSpawnObject` types):
/// - `1`: Boat (`ModelBoat` 5-plank hull)
/// - `2`: Dropped Item (rotating, bobbing 0.25-block cube)
/// - `10`: Minecart (`ModelMinecart` 5-panel tub + inner floor)
/// - `50`: Primed TNT (flashing white/red 1-block cube)
/// - `51`: Ender Crystal (`RenderEnderCrystal` + `ModelEnderCrystal`)
/// - `60`: Arrow (crossed feathered dart oriented along `yaw_deg` / `pitch_deg`)
/// - `61, 62, 63, 64, 65, 72, 73, 75, 76`: Snowball / Egg / Large & Small Fireballs / EnderPearl /
///   EnderEye / Potion / ExpBottle / FireworkRocket (use [`build_object_billboard_mesh`] when
///   camera basis vectors `cam_right`/`cam_up` and `ItemAtlas` UVs are available)
/// - `66`: Wither Skull (`RenderWitherSkull` + `ModelSkeletonHead` `8×8×8` at UV `(0, 35)` on `64×64`)
/// - `70`: Falling Block (`RenderFallingBlock` `1×1×1` cube)
/// - `71`: Item Frame (`RenderItemFrame` wooden border + leather backdrop)
/// - `77`: Leash Knot (`RenderLeashKnot` + `ModelLeashKnot` `6×8×6` on `32×32`)
/// - `78`: ArmorStand (`ModelArmorStand` wooden frame + stone base plate)
/// - `90`: FishingHook (`RenderFish` bobber + hook)
///
/// Returns `true` if `obj_type` is supported and geometry was appended, or `false` otherwise.
pub fn build_object_mesh(
    obj_type: u8,
    world_pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    age_ticks: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> bool {
    match obj_type {
        OBJ_ID_BOAT => build_boat_mesh(world_pos, yaw_deg, age_ticks, vertices, indices),
        OBJ_ID_DROPPED_ITEM => build_dropped_item_mesh(world_pos, age_ticks, vertices, indices),
        OBJ_ID_MINECART => build_minecart_mesh(world_pos, yaw_deg, pitch_deg, vertices, indices),
        OBJ_ID_PRIMED_TNT => build_primed_tnt_mesh(world_pos, age_ticks, vertices, indices),
        OBJ_ID_ENDER_CRYSTAL => build_ender_crystal_mesh(world_pos, age_ticks, vertices, indices),
        OBJ_ID_ARROW => build_arrow_mesh(world_pos, yaw_deg, pitch_deg, vertices, indices),
        OBJ_ID_WITHER_SKULL => {
            build_wither_skull_mesh(world_pos, yaw_deg, pitch_deg, vertices, indices)
        }
        OBJ_ID_FALLING_BLOCK => build_falling_block_mesh(
            world_pos,
            [0.0, 0.0, 1.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
            vertices,
            indices,
        ),
        OBJ_ID_ITEM_FRAME => {
            let facing = ((yaw_deg / 90.0).round() as i32).rem_euclid(4) as u8;
            build_item_frame_mesh(world_pos, facing, vertices, indices);
        }
        OBJ_ID_LEASH_KNOT => build_leash_knot_object_mesh(world_pos, vertices, indices),
        OBJ_ID_SNOWBALL
        | OBJ_ID_EGG
        | OBJ_ID_FIREBALL
        | OBJ_ID_SMALL_FIREBALL
        | OBJ_ID_ENDER_PEARL
        | OBJ_ID_ENDER_EYE
        | OBJ_ID_POTION
        | OBJ_ID_EXP_BOTTLE
        | OBJ_ID_FIREWORK_ROCKET => {
            build_projectile_quad_mesh(obj_type, world_pos, yaw_deg, pitch_deg, vertices, indices)
        }
        OBJ_ID_ARMOR_STAND => build_armor_stand_mesh(world_pos, yaw_deg, vertices, indices),
        OBJ_ID_FISHING_HOOK => build_fishing_hook_mesh(world_pos, age_ticks, vertices, indices),
        _ => return false,
    }
    true
}

// ============================================================================
// Shared transform & geometry helpers
// ============================================================================

/// Standard `RendererLivingEntity.doRender` world transform converting Minecraft Y-down model
/// coordinates into Y-up world space at `world_pos` with feet (`y = 24` px) at `world_pos[1]`.
#[inline]
fn mob_world_transform(world_pos: [f32; 3], anim: &PlayerAnimState, render_scale: f32) -> Mat4 {
    let (s, c) = crate::box_mesh::fast_sin_cos_f32((180.0 - anim.body_yaw_deg).to_radians());
    Mat4::from_cols(
        glam::Vec4::new(-render_scale * c, 0.0, render_scale * s, 0.0),
        glam::Vec4::new(0.0, -render_scale, 0.0, 0.0),
        glam::Vec4::new(render_scale * s, 0.0, render_scale * c, 0.0),
        glam::Vec4::new(
            world_pos[0],
            world_pos[1] - render_scale * LIVING_ENTITY_Y_OFFSET,
            world_pos[2],
            1.0,
        ),
    )
}

#[inline]
fn vertex_color(anim: &PlayerAnimState) -> [f32; 4] {
    if anim.hurt_flash {
        HURT_FLASH_COLOR
    } else {
        DEFAULT_COLOR
    }
}

#[inline]
fn head_angles_rad(anim: &PlayerAnimState) -> (f32, f32) {
    let rx = anim.head_pitch_deg.to_radians();
    let ry = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg).to_radians();
    (rx, ry)
}

#[inline]
fn box_sized(
    tex_w: f32,
    tex_h: f32,
    tex_u: u32,
    tex_v: u32,
    origin: [f32; 3],
    size: [u32; 3],
    inflate: f32,
    pivot: [f32; 3],
) -> ModelBoxPart {
    ModelBoxPart::new(tex_u, tex_v, origin, size, inflate, pivot).with_texture_size(tex_w, tex_h)
}

#[inline]
fn box64x32(
    tex_u: u32,
    tex_v: u32,
    origin: [f32; 3],
    size: [u32; 3],
    inflate: f32,
    pivot: [f32; 3],
) -> ModelBoxPart {
    box_sized(64.0, 32.0, tex_u, tex_v, origin, size, inflate, pivot)
}

#[inline]
fn box64x64(
    tex_u: u32,
    tex_v: u32,
    origin: [f32; 3],
    size: [u32; 3],
    inflate: f32,
    pivot: [f32; 3],
) -> ModelBoxPart {
    box_sized(64.0, 64.0, tex_u, tex_v, origin, size, inflate, pivot)
}

#[inline]
fn box64x128(
    tex_u: u32,
    tex_v: u32,
    origin: [f32; 3],
    size: [u32; 3],
    inflate: f32,
    pivot: [f32; 3],
) -> ModelBoxPart {
    box_sized(64.0, 128.0, tex_u, tex_v, origin, size, inflate, pivot)
}

#[inline]
fn box128x128(
    tex_u: u32,
    tex_v: u32,
    origin: [f32; 3],
    size: [u32; 3],
    inflate: f32,
    pivot: [f32; 3],
) -> ModelBoxPart {
    box_sized(128.0, 128.0, tex_u, tex_v, origin, size, inflate, pivot)
}

#[inline]
fn box256x256(
    tex_u: u32,
    tex_v: u32,
    origin: [f32; 3],
    size: [u32; 3],
    inflate: f32,
    pivot: [f32; 3],
) -> ModelBoxPart {
    box_sized(256.0, 256.0, tex_u, tex_v, origin, size, inflate, pivot)
}

fn append_parts(
    parts: &[ModelBoxPart],
    base_transform: Mat4,
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    for part in parts {
        part.append_mesh(base_transform, MODEL_SCALE, color, vertices, indices);
    }
}

// ============================================================================
// 1. Extended 1.8.9 Mob Models
// ============================================================================

/// Slight model-pixel inflation for [`build_horse_markings_mesh`] (`0.064` px = `0.004` world blocks)
/// so horse markings (`horse_markings_*.png`) layer cleanly over the base coat with zero Z-fighting.
pub const HORSE_MARKINGS_INFLATE: f32 = 0.064;

/// Slight model-pixel inflation for [`build_horse_armor_mesh`] (`0.128` px = `0.008` world blocks)
/// so iron/gold/diamond horse armor layers cleanly over both the base coat and markings.
pub const HORSE_ARMOR_INFLATE: f32 = 0.128;

/// Visual state flags for rendering a complete Minecraft 1.8.9 `ModelHorse` (`EntityHorse`, mob ID `100`):
/// saddle/bridle/stirrups/reins, donkey/mule long ears & side chests, rearing, eating, mouth open,
/// foal proportions, subtype render scale (`0.87` Donkey / `0.92` Mule / `1.0` Horse), and death tip-over.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct HorseVisualFlags {
    /// Vanilla `EntityHorse.isHorseSaddled()` (`DW 16 & 0x04`): renders saddle, stirrups, face ropes, and bit metal.
    pub saddled: bool,
    /// Vanilla `EntityHorse.isChested()` (`DW 16 & 0x08`): renders `muleLeftChest` and `muleRightChest`.
    pub chested: bool,
    /// When `true` (or when `horse_type` is `1` Donkey or `2` Mule), renders long tilted mule ears
    /// (`muleLeftEar`/`muleRightEar`) instead of short horse ears.
    pub is_donkey_or_mule: bool,
    /// True when the horse currently has a rider (`riddenByEntity != null`): renders reins when saddled
    /// and tilts stirrups back `-60°` (`ModelHorse.java:213-216, 465-474`).
    pub is_ridden: bool,
    /// Vanilla `EntityHorse.isChild()` foal proportions (`ModelHorse.java:219-273`); hides saddle and chests.
    pub is_baby: bool,
    /// Vanilla `EntityHorse.getHorseType()` (`DW 19`: `0`=Horse, `1`=Donkey `0.87x`, `2`=Mule `0.92x`, `3`=Zombie, `4`=Skeleton).
    pub horse_type: u8,
    /// Smooth rearing progress in `0.0..=1.0` (`EntityHorse.getRearingAmount`).
    pub rearing: f32,
    /// Smooth mouth-opening progress in `0.0..=1.0` (`EntityHorse.getMouthOpennessAngle`).
    pub mouth_open: f32,
    /// Smooth grass-eating / head-lean progress in `0.0..=1.0` (`EntityHorse.getGrassEatingAmount`).
    pub eating: f32,
    /// Elapsed death ticks (`0.0..=20.0`) for `RendererLivingEntity.rotateCorpse` 90° sideways tip-over.
    pub death_time: f32,
    /// Vanilla `EntityHorse.field_110278_bp != 0` tail-swishing state (`ModelHorse.java:326, 491-506`).
    pub tail_swishing: bool,
}

impl HorseVisualFlags {
    /// Returns `true` if this equine should render long donkey/mule ears.
    #[inline]
    #[must_use]
    pub const fn uses_mule_ears(&self) -> bool {
        self.is_donkey_or_mule || matches!(self.horse_type, 1 | 2)
    }

    /// Exact `RenderHorse.preRenderCallback` scale (`0.87` Donkey, `0.92` Mule, `1.0` Horse/Undead).
    #[inline]
    #[must_use]
    pub const fn render_scale(&self) -> f32 {
        match self.horse_type {
            1 => 0.87,
            2 => 0.92,
            _ => 1.0,
        }
    }
}

/// Returns the exact vanilla 1.8.9 base texture path for an `EntityHorse` given `horse_type`
/// (`DW 19`: `0=Horse, 1=Donkey, 2=Mule, 3=Zombie, 4=Skeleton`) and `coat_color` (`DW 20 & 0xFF`, `0..=6`).
#[cfg(test)]
#[inline]
#[must_use]
pub(crate) const fn horse_base_texture_path(horse_type: u8, coat_color: u8) -> &'static str {
    match horse_type {
        1 => "textures/entity/horse/donkey.png",
        2 => "textures/entity/horse/mule.png",
        3 => "textures/entity/horse/horse_zombie.png",
        4 => "textures/entity/horse/horse_skeleton.png",
        _ => match coat_color {
            0 => "textures/entity/horse/horse_white.png",
            1 => "textures/entity/horse/horse_creamy.png",
            2 => "textures/entity/horse/horse_chestnut.png",
            3 => "textures/entity/horse/horse_brown.png",
            4 => "textures/entity/horse/horse_black.png",
            5 => "textures/entity/horse/horse_gray.png",
            6 => "textures/entity/horse/horse_darkbrown.png",
            _ => "textures/entity/horse/horse_white.png",
        },
    }
}

/// Returns the exact vanilla 1.8.9 markings overlay texture path for `markings` (`(DW 20 >> 8) & 0xFF`, `1..=4`),
/// or `None` when the horse has no markings (`0` or out of range).
#[cfg(test)]
#[inline]
#[must_use]
pub(crate) const fn horse_markings_texture_path(markings: u8) -> Option<&'static str> {
    match markings {
        1 => Some("textures/entity/horse/horse_markings_white.png"),
        2 => Some("textures/entity/horse/horse_markings_whitefield.png"),
        3 => Some("textures/entity/horse/horse_markings_whitedots.png"),
        4 => Some("textures/entity/horse/horse_markings_blackdots.png"),
        _ => None,
    }
}

/// Returns the exact vanilla 1.8.9 horse armor overlay texture path for `armor_tier` (`DW 22`: `1=Iron, 2=Gold, 3=Diamond`),
/// or `None` when unarmored (`0` or out of range).
#[cfg(test)]
#[inline]
#[must_use]
pub(crate) const fn horse_armor_texture_path(armor_tier: u8) -> Option<&'static str> {
    match armor_tier {
        1 => Some("textures/entity/horse/armor/horse_armor_iron.png"),
        2 => Some("textures/entity/horse/armor/horse_armor_gold.png"),
        3 => Some("textures/entity/horse/armor/horse_armor_diamond.png"),
        _ => None,
    }
}

/// Shared `ModelHorse` (`128x128`) builder supporting base coat + equipment (`include_equipment = true`),
/// markings overlay (`inflate = HORSE_MARKINGS_INFLATE`, `include_equipment = false`), and horse armor
/// overlay (`inflate = HORSE_ARMOR_INFLATE`, `include_equipment = false`).
#[allow(clippy::too_many_arguments)]
fn build_horse_mesh_internal(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    flags: &HorseVisualFlags,
    inflate: f32,
    include_equipment: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = mob_world_transform_death(world_pos, anim, flags.render_scale(), flags.death_time);
    let color = vertex_color(anim);

    let swing_amp = anim.limb_swing_amount;
    let leg_cos = -crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662);
    let front_swing = leg_cos * 0.8 * swing_amp;

    let rearing = flags.rearing.clamp(0.0, 1.0);
    let inv_rearing = 1.0 - rearing;
    let eating = flags.eating.clamp(0.0, 1.0);
    let mouth_open = flags.mouth_open.clamp(0.0, 1.0);
    let max_re = rearing.max(eating);
    let inv_re = 1.0 - max_re;

    // Head yaw clamped to [-20, 20] deg, pitch gets subtle bob when trotting (ModelHorse lines 307-319).
    let head_yaw_rad = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg)
        .clamp(-20.0, 20.0)
        .to_radians();
    let mut head_pitch_rad = anim.head_pitch_deg.to_radians();
    if swing_amp > 0.2 {
        head_pitch_rad += crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.4) * 0.15 * swing_amp;
    }

    // Blended head pitch/yaw/pivot across standing, rearing, and eating (ModelHorse lines 339-344).
    let base_head_rx = 0.523_598_8 + head_pitch_rad;
    let head_rx = rearing * (0.261_799_4 + head_pitch_rad) + eating * 2.181_66 + inv_re * base_head_rx;
    let head_ry = rearing * head_yaw_rad + inv_re * head_yaw_rad;
    let head_pivot = [
        0.0,
        rearing * -6.0 + eating * 11.0 + inv_re * 4.0,
        rearing * -1.0 + eating * -10.0 + inv_re * -10.0,
    ];

    // Body (ModelHorse lines 53-55, 338, 349).
    let mut body = box128x128(0, 34, [-5.0, -8.0, -19.0], [10, 10, 24], inflate, [0.0, 11.0, 9.0]);
    body.rotate_x = rearing * (-45.0_f32.to_radians());

    // Tail (ModelHorse lines 56-67, 326, 334-335, 345-346, 486-506).
    let tail_pivot = [
        0.0,
        rearing * 9.0 + inv_rearing * 3.0,
        rearing * 18.0 + inv_rearing * 14.0,
    ];
    let (tail_x, tail_ry) = if flags.tail_swishing {
        (0.0, crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.7))
    } else {
        ((-1.3089 + swing_amp * 1.5).min(0.0), 0.0)
    };
    let mut tail_base = box128x128(44, 0, [-1.0, -1.0, 0.0], [2, 2, 3], inflate, tail_pivot);
    let mut tail_middle = box128x128(38, 7, [-1.5, -2.0, 3.0], [3, 4, 7], inflate, tail_pivot);
    let mut tail_tip = box128x128(24, 3, [-1.5, -4.5, 9.0], [3, 4, 7], inflate, tail_pivot);
    tail_base.rotate_x = tail_x;
    tail_middle.rotate_x = tail_x;
    tail_tip.rotate_x = -0.2618 + tail_x;
    tail_base.rotate_y = tail_ry;
    tail_middle.rotate_y = tail_ry;
    tail_tip.rotate_y = tail_ry;

    // Four articulated legs: upper leg -> shin -> hoof (ModelHorse lines 68-103, 384-424).
    let rear_leg_base = 0.261_799_4 * rearing;
    let rear_kick = -crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.6);
    let front_leg_y = -2.0 * rearing + 9.0 * inv_rearing;
    let front_leg_z = -2.0 * rearing + -8.0 * inv_rearing;

    let back_left_angle = rear_leg_base + (-leg_cos * 0.5 * swing_amp) * inv_rearing;
    let back_right_angle = rear_leg_base + (leg_cos * 0.5 * swing_amp) * inv_rearing;
    let front_left_angle = (-1.047_197_6 + rear_kick) * rearing + front_swing * inv_rearing;
    let front_right_angle = (-1.047_197_6 - rear_kick) * rearing - front_swing * inv_rearing;

    let (bl_s, bl_c) = crate::box_mesh::fast_sin_cos_f32(back_left_angle);
    let mut back_left_leg =
        box128x128(78, 29, [-2.5, -2.0, -2.5], [4, 9, 5], inflate, [4.0, 9.0, 11.0]);
    back_left_leg.rotate_x = back_left_angle;
    let bl_shin_pivot = [4.0, 9.0 + bl_c * 7.0, 11.0 + bl_s * 7.0];
    let bl_shin_rx = -0.087_266_46 * rearing
        + (-leg_cos * 0.5 * swing_amp - (leg_cos * 0.5 * swing_amp).max(0.0)) * inv_rearing;
    let mut back_left_shin = box128x128(78, 43, [-2.0, 0.0, -1.5], [3, 5, 3], inflate, bl_shin_pivot);
    let mut back_left_hoof = box128x128(78, 51, [-2.5, 5.1, -2.0], [4, 3, 4], inflate, bl_shin_pivot);
    back_left_shin.rotate_x = bl_shin_rx;
    back_left_hoof.rotate_x = bl_shin_rx;

    let (br_s, br_c) = crate::box_mesh::fast_sin_cos_f32(back_right_angle);
    let mut back_right_leg =
        box128x128(96, 29, [-1.5, -2.0, -2.5], [4, 9, 5], inflate, [-4.0, 9.0, 11.0]);
    back_right_leg.rotate_x = back_right_angle;
    let br_shin_pivot = [-4.0, 9.0 + br_c * 7.0, 11.0 + br_s * 7.0];
    let br_shin_rx = -0.087_266_46 * rearing
        + (leg_cos * 0.5 * swing_amp - (-leg_cos * 0.5 * swing_amp).max(0.0)) * inv_rearing;
    let mut back_right_shin = box128x128(96, 43, [-1.0, 0.0, -1.5], [3, 5, 3], inflate, br_shin_pivot);
    let mut back_right_hoof = box128x128(96, 51, [-1.5, 5.1, -2.0], [4, 3, 4], inflate, br_shin_pivot);
    back_right_shin.rotate_x = br_shin_rx;
    back_right_hoof.rotate_x = br_shin_rx;

    let (fl_s, fl_c) = crate::box_mesh::fast_sin_cos_f32(front_left_angle);
    let mut front_left_leg =
        box128x128(44, 29, [-1.9, -1.0, -2.1], [3, 8, 4], inflate, [4.0, front_leg_y, front_leg_z]);
    front_left_leg.rotate_x = front_left_angle;
    let fl_shin_pivot = [4.0, front_leg_y + fl_c * 7.0, front_leg_z + fl_s * 7.0];
    let fl_shin_rx = (front_left_angle + PI * (0.2 + rear_kick * 0.2).max(0.0)) * rearing
        + (front_swing + (leg_cos * 0.5 * swing_amp).max(0.0)) * inv_rearing;
    let mut front_left_shin = box128x128(44, 41, [-1.9, 0.0, -1.6], [3, 5, 3], inflate, fl_shin_pivot);
    let mut front_left_hoof = box128x128(44, 51, [-2.4, 5.1, -2.1], [4, 3, 4], inflate, fl_shin_pivot);
    front_left_shin.rotate_x = fl_shin_rx;
    front_left_hoof.rotate_x = fl_shin_rx;

    let (fr_s, fr_c) = crate::box_mesh::fast_sin_cos_f32(front_right_angle);
    let mut front_right_leg =
        box128x128(60, 29, [-1.1, -1.0, -2.1], [3, 8, 4], inflate, [-4.0, front_leg_y, front_leg_z]);
    front_right_leg.rotate_x = front_right_angle;
    let fr_shin_pivot = [-4.0, front_leg_y + fr_c * 7.0, front_leg_z + fr_s * 7.0];
    let fr_shin_rx = (front_right_angle + PI * (0.2 - rear_kick * 0.2).max(0.0)) * rearing
        + (-front_swing + (-leg_cos * 0.5 * swing_amp).max(0.0)) * inv_rearing;
    let mut front_right_shin =
        box128x128(60, 41, [-1.1, 0.0, -1.6], [3, 5, 3], inflate, fr_shin_pivot);
    let mut front_right_hoof =
        box128x128(60, 51, [-1.6, 5.1, -2.1], [4, 3, 4], inflate, fr_shin_pivot);
    front_right_shin.rotate_x = fr_shin_rx;
    front_right_hoof.rotate_x = fr_shin_rx;

    // Neck, mane, ears (horse vs donkey/mule), head + child upper/lower muzzle (ModelHorse lines 104-137, 181-184, 350-381).
    let mut head = box128x128(0, 0, [-2.5, -10.0, -1.5], [5, 5, 7], inflate, head_pivot);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let mut upper_muzzle =
        box128x128(24, 18, [-2.0, -10.0, -7.0], [4, 3, 6], inflate, [0.0, 0.02, 0.02 - mouth_open]);
    upper_muzzle.rotate_x = -0.094_247_78 * mouth_open;
    let mut lower_muzzle =
        box128x128(24, 27, [-2.0, -7.0, -6.5], [4, 2, 5], inflate, [0.0, 0.0, mouth_open]);
    lower_muzzle.rotate_x = 0.157_079_64 * mouth_open;

    let (mut left_ear, mut right_ear) = if flags.uses_mule_ears() {
        let mut l = box128x128(0, 12, [-2.0, -16.0, 4.0], [2, 7, 1], inflate, head_pivot);
        let mut r = box128x128(0, 12, [0.0, -16.0, 4.0], [2, 7, 1], inflate, head_pivot);
        l.rotate_z = 0.261_799_4;
        r.rotate_z = -0.261_799_4;
        (l, r)
    } else {
        (
            box128x128(0, 0, [0.45, -12.0, 4.0], [2, 3, 1], inflate, head_pivot),
            box128x128(0, 0, [-2.45, -12.0, 4.0], [2, 3, 1], inflate, head_pivot),
        )
    };

    let mut neck = box128x128(0, 12, [-2.05, -9.8, -2.0], [4, 14, 8], inflate, head_pivot);
    let mut mane = box128x128(58, 0, [-1.0, -11.5, 5.0], [2, 16, 4], inflate, head_pivot);
    for p in [&mut left_ear, &mut right_ear, &mut neck, &mut mane] {
        p.rotate_x = head_rx;
        p.rotate_y = head_ry;
    }

    // Saddle, bridle, stirrups, and optional reins (ModelHorse lines 146-188, 202-217, 425-484).
    if include_equipment && flags.saddled && !flags.is_baby {
        let saddle_y = rearing * 0.5 + inv_rearing * 2.0;
        let saddle_z = rearing * 11.0 + inv_rearing * 2.0;
        let saddle_pivot = [0.0, saddle_y, saddle_z];

        let mut saddle_bottom = box128x128(80, 0, [-5.0, 0.0, -3.0], [10, 1, 8], 0.0, saddle_pivot);
        let mut saddle_front = box128x128(106, 9, [-1.5, -1.0, -3.0], [3, 1, 2], 0.0, saddle_pivot);
        let mut saddle_back = box128x128(80, 9, [-4.0, -1.0, 3.0], [8, 1, 2], 0.0, saddle_pivot);
        saddle_bottom.rotate_x = body.rotate_x;
        saddle_front.rotate_x = body.rotate_x;
        saddle_back.rotate_x = body.rotate_x;

        let left_stirrup_pivot = [5.0, saddle_y, saddle_z];
        let right_stirrup_pivot = [-5.0, saddle_y, saddle_z];
        let mut left_saddle_rope = box128x128(70, 0, [-0.5, 0.0, -0.5], [1, 6, 1], 0.0, left_stirrup_pivot);
        let mut left_saddle_metal = box128x128(74, 0, [-0.5, 6.0, -1.0], [1, 2, 2], 0.0, left_stirrup_pivot);
        let mut right_saddle_rope = box128x128(80, 0, [-0.5, 0.0, -0.5], [1, 6, 1], 0.0, right_stirrup_pivot);
        let mut right_saddle_metal = box128x128(74, 4, [-0.5, 6.0, -1.0], [1, 2, 2], 0.0, right_stirrup_pivot);

        if flags.is_ridden {
            for p in [
                &mut left_saddle_rope,
                &mut left_saddle_metal,
                &mut right_saddle_rope,
                &mut right_saddle_metal,
            ] {
                p.rotate_x = -1.047_197_6;
                p.rotate_z = 0.0;
            }
        } else {
            let stirrup_rx = front_swing / 3.0;
            let stirrup_rz = front_swing / 5.0;
            left_saddle_rope.rotate_x = stirrup_rx;
            left_saddle_metal.rotate_x = stirrup_rx;
            right_saddle_rope.rotate_x = stirrup_rx;
            right_saddle_metal.rotate_x = stirrup_rx;
            left_saddle_rope.rotate_z = stirrup_rz;
            left_saddle_metal.rotate_z = stirrup_rz;
            right_saddle_rope.rotate_z = -stirrup_rz;
            right_saddle_metal.rotate_z = -stirrup_rz;
        }

        let mut face_ropes = box128x128(80, 12, [-2.5, -10.1, -7.0], [5, 5, 12], 0.2, head_pivot);
        let mut left_face_metal = box128x128(74, 13, [1.5, -8.0, -4.0], [1, 2, 2], 0.0, head_pivot);
        let mut right_face_metal = box128x128(74, 13, [-2.5, -8.0, -4.0], [1, 2, 2], 0.0, head_pivot);
        for p in [&mut face_ropes, &mut left_face_metal, &mut right_face_metal] {
            p.rotate_x = head_rx;
            p.rotate_y = head_ry;
        }

        append_parts(
            &[
                face_ropes,
                saddle_bottom,
                saddle_front,
                saddle_back,
                left_saddle_rope,
                left_saddle_metal,
                right_saddle_rope,
                right_saddle_metal,
                left_face_metal,
                right_face_metal,
            ],
            base,
            color,
            vertices,
            indices,
        );

        if flags.is_ridden {
            // ModelHorse.java:175-180 (`size = [0, 3, 16]`): tiny 0.05px inflate preserves exact UVs
            // while giving all 6 strap faces valid outward unit normals.
            let mut left_rein = box128x128(44, 10, [2.6, -6.0, -6.0], [0, 3, 16], 0.05, head_pivot);
            let mut right_rein = box128x128(44, 5, [-2.6, -6.0, -6.0], [0, 3, 16], 0.05, head_pivot);
            left_rein.rotate_x = head_pitch_rad;
            left_rein.rotate_y = head_ry;
            right_rein.rotate_x = head_pitch_rad;
            right_rein.rotate_y = head_ry;
            append_parts(&[left_rein, right_rein], base, color, vertices, indices);
        }
    }

    // Foal (`is_baby`) 3-group transforms matching ModelHorse.render lines 219-273 (`horseSize = 0.5`).
    let (legs_base, body_base, head_base) = if flags.is_baby {
        let s = 0.5_f32;
        let legs_m = base
            * Mat4::from_scale(Vec3::new(s, 0.5 + s * 0.5, s))
            * Mat4::from_translation(Vec3::new(0.0, 0.95 * (1.0 - s), 0.0));
        let body_m = base
            * Mat4::from_scale(Vec3::splat(s))
            * Mat4::from_translation(Vec3::new(0.0, 1.35 * (1.0 - s), 0.0));
        let head_s = 0.5 + s * s * 0.5;
        let head_t = if eating <= 0.0 {
            Vec3::new(0.0, 1.35 * (1.0 - s), 0.0)
        } else {
            Vec3::new(
                0.0,
                0.9 * (1.0 - s) * eating + 1.35 * (1.0 - s) * (1.0 - eating),
                0.15 * (1.0 - s) * eating,
            )
        };
        let head_m = base * Mat4::from_scale(Vec3::splat(head_s)) * Mat4::from_translation(head_t);
        (legs_m, body_m, head_m)
    } else {
        (base, base, base)
    };

    append_parts(
        &[
            back_left_leg,
            back_left_shin,
            back_left_hoof,
            back_right_leg,
            back_right_shin,
            back_right_hoof,
            front_left_leg,
            front_left_shin,
            front_left_hoof,
            front_right_leg,
            front_right_shin,
            front_right_hoof,
        ],
        legs_base,
        color,
        vertices,
        indices,
    );

    append_parts(
        &[body, tail_base, tail_middle, tail_tip, neck, mane],
        body_base,
        color,
        vertices,
        indices,
    );

    append_parts(&[left_ear, right_ear, head], head_base, color, vertices, indices);
    let head_xform = head_base * head.local_transform(MODEL_SCALE);
    append_parts(&[upper_muzzle, lower_muzzle], head_xform, color, vertices, indices);

    // Donkey / Mule side chests (ModelHorse lines 138-145, 275-278, 336-337, 347-348, 382-383).
    if include_equipment && flags.chested && !flags.is_baby {
        let chest_y = rearing * 5.5 + inv_rearing * 3.0;
        let chest_z = rearing * 15.0 + inv_rearing * 10.0;
        let mut left_chest = box128x128(0, 34, [-3.0, 0.0, 0.0], [8, 8, 3], 0.0, [-7.5, chest_y, chest_z]);
        let mut right_chest = box128x128(0, 47, [-3.0, 0.0, 0.0], [8, 8, 3], 0.0, [4.5, chest_y, chest_z]);
        left_chest.rotate_x = front_swing / 5.0;
        left_chest.rotate_y = FRAC_PI_2;
        right_chest.rotate_x = -front_swing / 5.0;
        right_chest.rotate_y = FRAC_PI_2;
        append_parts(&[left_chest, right_chest], base, color, vertices, indices);
    }
}

/// Builds and appends a full Minecraft 1.8.9 `ModelHorse` base-coat mesh with explicit
/// [`HorseVisualFlags`] (saddle, stirrups, bridle, reins, donkey/mule ears & side chests,
/// rearing, grass eating, mouth open, foal scaling, and death tip-over).
pub fn build_horse_mesh_with_flags(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    flags: &HorseVisualFlags,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_horse_mesh_internal(world_pos, anim, flags, 0.0, true, vertices, indices);
}

/// Builds and appends the slightly inflated (`+0.004` world blocks) `ModelHorse` markings overlay
/// mesh (`textures/entity/horse/horse_markings_*.png`, `128x128`) so markings layer cleanly on top
/// of the base horse coat without Z-fighting.
pub fn build_horse_markings_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    flags: &HorseVisualFlags,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_horse_mesh_internal(
        world_pos,
        anim,
        flags,
        HORSE_MARKINGS_INFLATE,
        false,
        vertices,
        indices,
    );
}

/// Builds and appends the slightly inflated (`+0.008` world blocks) `ModelHorse` armor overlay mesh
/// (`textures/entity/horse/armor/horse_armor_{iron,gold,diamond}.png`, `128x128`) so horse armor
/// layers cleanly over both the base coat and markings without Z-fighting.
pub fn build_horse_armor_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    flags: &HorseVisualFlags,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_horse_mesh_internal(
        world_pos,
        anim,
        flags,
        HORSE_ARMOR_INFLATE,
        false,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelHorse` (`128x128`, articulated 3-segment legs, neck/mane, child muzzle, tail).
fn build_horse_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_horse_mesh_with_flags(
        world_pos,
        anim,
        &HorseVisualFlags::default(),
        vertices,
        indices,
    );
}

/// Exact `ModelIronGolem.func_78172_a` triangle-wave helper (normalized in `[-1.0, 1.0]`).
#[inline]
fn iron_golem_triangle_wave(phase: f32, period: f32) -> f32 {
    let wrapped = phase.rem_euclid(period);
    ((wrapped - period * 0.5).abs() - period * 0.25) / (period * 0.25)
}

/// Vanilla 1.8.9 `RenderGuardian.preRenderCallback` scale for Elder Guardians (`EntityGuardian.getElderScale() = 2.35F`).
pub const ELDER_GUARDIAN_SCALE: f32 = 2.35;

/// Vanilla 1.8.9 `ModelRabbit.render` adult render scale (`0.6F`).
/// Exact vanilla 1.8.9 `ModelRabbit` adult scale (`1.0`; `0.6F` was only added in MC 1.9).
pub const RABBIT_ADULT_SCALE: f32 = 1.0;

/// `RendererLivingEntity.rotateCorpse` world transform with optional `death_time` 90° tip-over.
#[inline]
fn mob_world_transform_death(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    render_scale: f32,
    death_time: f32,
) -> Mat4 {
    let death_deg = crate::mobs::player::death_tip_angle_deg(death_time);
    if death_deg <= 0.0 {
        return mob_world_transform(world_pos, anim, render_scale);
    }
    let m = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians())
        * crate::box_mesh::fast_rot_z(death_deg.to_radians());
    m * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_scale(Vec3::splat(render_scale))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0))
}

/// Exact vanilla 1.8.9 `RenderIronGolem.rotateCorpse` (`RenderIronGolem.java:21-29`) Z-axis
/// walk sway in degrees (`6.5 * ((abs((limb_swing + 6.0) % 13.0 - 6.5) - 3.25) / 3.25)` when
/// `limb_swing_amount >= 0.01`, else `0.0`).
#[inline]
#[must_use]
pub(crate) fn iron_golem_walk_sway_deg(anim: &PlayerAnimState) -> f32 {
    if anim.limb_swing_amount < 0.01 {
        return 0.0;
    }
    6.5 * iron_golem_triangle_wave(anim.limb_swing + 6.0, 13.0)
}

#[allow(clippy::too_many_arguments)]
fn build_iron_golem_mesh_internal(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    hold_rose_tick: i32,
    death_time: f32,
    apply_walk_sway: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let death_deg = crate::mobs::player::death_tip_angle_deg(death_time);
    let sway_deg = if apply_walk_sway {
        iron_golem_walk_sway_deg(anim)
    } else {
        0.0
    };
    let base = if death_deg <= 0.0 && sway_deg == 0.0 {
        let (s, c) = crate::box_mesh::fast_sin_cos_f32((180.0 - anim.body_yaw_deg).to_radians());
        Mat4::from_cols(
            glam::Vec4::new(-c, 0.0, s, 0.0),
            glam::Vec4::new(0.0, -1.0, 0.0, 0.0),
            glam::Vec4::new(s, 0.0, c, 0.0),
            glam::Vec4::new(
                world_pos[0],
                world_pos[1] - LIVING_ENTITY_Y_OFFSET,
                world_pos[2],
                1.0,
            ),
        )
    } else {
        let mut root = Mat4::from_translation(Vec3::from(world_pos))
            * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians());
        if death_deg > 0.0 {
            root *= crate::box_mesh::fast_rot_z(death_deg.to_radians());
        }
        if sway_deg != 0.0 {
            root *= crate::box_mesh::fast_rot_z(sway_deg.to_radians());
        }
        root * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
            * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0))
    };
    let color = vertex_color(anim);
    let (head_rx, head_ry) = head_angles_rad(anim);
    let y_off = -7.0;

    let mut head = box128x128(0, 0, [-4.0, -12.0, -5.5], [8, 10, 8], 0.0, [0.0, y_off, -2.0]);
    let mut nose = box128x128(24, 0, [-1.0, -5.0, -7.5], [2, 4, 2], 0.0, [0.0, y_off, -2.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;
    nose.rotate_x = head_rx;
    nose.rotate_y = head_ry;

    let body = box128x128(0, 40, [-9.0, -2.0, -6.0], [18, 12, 11], 0.0, [0.0, y_off, 0.0]);
    let pelvis = box128x128(0, 70, [-4.5, 10.0, -3.0], [9, 5, 6], 0.5, [0.0, y_off, 0.0]);

    let mut right_arm = box128x128(60, 21, [-13.0, -2.5, -3.0], [4, 30, 6], 0.0, [0.0, -7.0, 0.0]);
    let mut left_arm = box128x128(60, 58, [9.0, -2.5, -3.0], [4, 30, 6], 0.0, [0.0, -7.0, 0.0]);

    let walk_wave = iron_golem_triangle_wave(anim.limb_swing, 13.0);
    if anim.swing_progress > 0.0 {
        let attack_ticks = (1.0 - anim.swing_progress.clamp(0.0, 1.0)) * 10.0;
        let slam = -2.0 + 1.5 * iron_golem_triangle_wave(attack_ticks, 10.0);
        right_arm.rotate_x = slam;
        left_arm.rotate_x = slam;
    } else if hold_rose_tick > 0 {
        // ModelIronGolem.java lines 78-81: extend right arm offering poppy.
        right_arm.rotate_x = -0.8 + 0.025 * iron_golem_triangle_wave(hold_rose_tick as f32, 70.0);
        left_arm.rotate_x = 0.0;
    } else {
        right_arm.rotate_x = (-0.2 + 1.5 * walk_wave) * anim.limb_swing_amount;
        left_arm.rotate_x = (-0.2 - 1.5 * walk_wave) * anim.limb_swing_amount;
    }

    let mut left_leg =
        box128x128(37, 0, [-3.5, -3.0, -3.0], [6, 16, 5], 0.0, [-4.0, 18.0 + y_off, 0.0]);
    let mut right_leg =
        box128x128(60, 0, [-3.5, -3.0, -3.0], [6, 16, 5], 0.0, [5.0, 18.0 + y_off, 0.0])
            .with_mirror(true);
    left_leg.rotate_x = -1.5 * walk_wave * anim.limb_swing_amount;
    right_leg.rotate_x = 1.5 * walk_wave * anim.limb_swing_amount;

    append_parts(
        &[head, nose, body, pelvis, left_leg, right_leg, right_arm, left_arm],
        base,
        color,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `RenderIronGolem` + `ModelIronGolem` (`128x128`, massive torso, 30px arms,
/// triangle-wave gait, `RenderIronGolem.rotateCorpse` Z-axis walk sway, slam, extended right arm
/// when `hold_rose_tick > 0`, and optional `death_time` sideways tip-over).
pub fn build_iron_golem_mesh_with_rose_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    hold_rose_tick: i32,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_iron_golem_mesh_internal(
        world_pos,
        anim,
        hold_rose_tick,
        death_time,
        true,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `RenderIronGolem` + `ModelIronGolem` (`128x128`, massive torso, 30px arms,
/// triangle-wave gait, Z-sway & slam).
fn build_iron_golem_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let hold_rose_tick = if anim.held_item_right > 0 {
        (anim.age_in_ticks.max(1.0)) as i32
    } else {
        0
    };
    build_iron_golem_mesh_with_rose_ex(world_pos, anim, hold_rose_tick, 0.0, vertices, indices);
}

/// Vanilla 1.8.9 `ModelBlaze` (`64x32`, head + 12 orbiting rods in 3 counter-rotating rings).
fn build_blaze_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = mob_world_transform(world_pos, anim, 1.0);
    let color = vertex_color(anim);
    let (head_rx, head_ry) = head_angles_rad(anim);
    let age = anim.age_in_ticks;

    let mut head = box64x32(0, 0, [-4.0, -4.0, -4.0], [8, 8, 8], 0.0, [0.0, 0.0, 0.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;
    head.append_mesh(base, MODEL_SCALE, color, vertices, indices);

    // Upper ring: 4 rods at radius 9, y = -2.
    // Verified directly against vanilla 1.8.9 `client.zip/baw.class` bytecode (`ldc 1.5707964F; fadd`
    // at pc 84/180/279) and Mock-GL11 `models.json`: step is exact `FRAC_PI_2` (FernFlower
    // mis-decompiles `fadd 1.5707964F` as `var8++`).
    let mut angle = age * PI * -0.1;
    for i in 0..4 {
        let (sa, ca) = crate::box_mesh::fast_sin_cos_f32(angle);
        let rod = box64x32(
            0,
            16,
            [0.0, 0.0, 0.0],
            [2, 8, 2],
            0.0,
            [
                ca * 9.0,
                -2.0 + crate::box_mesh::fast_cos_f32(((i * 2) as f32 + age) * 0.25),
                sa * 9.0,
            ],
        );
        rod.append_mesh(base, MODEL_SCALE, color, vertices, indices);
        angle += FRAC_PI_2;
    }

    // Middle ring: 4 rods at radius 7, y = 2 (`ModelBlaze` `baw.class`: step = PI/2 = 1.5707964F).
    angle = FRAC_PI_4 + age * PI * 0.03;
    for i in 4..8 {
        let (sa, ca) = crate::box_mesh::fast_sin_cos_f32(angle);
        let rod = box64x32(
            0,
            16,
            [0.0, 0.0, 0.0],
            [2, 8, 2],
            0.0,
            [
                ca * 7.0,
                2.0 + crate::box_mesh::fast_cos_f32(((i * 2) as f32 + age) * 0.25),
                sa * 7.0,
            ],
        );
        rod.append_mesh(base, MODEL_SCALE, color, vertices, indices);
        angle += FRAC_PI_2;
    }

    // Lower ring: 4 rods at radius 5, y = 11 (`ModelBlaze` `baw.class`: step = PI/2 = 1.5707964F).
    angle = 0.471_238_94 + age * PI * -0.05;
    for i in 8..12 {
        let (sa, ca) = crate::box_mesh::fast_sin_cos_f32(angle);
        let rod = box64x32(
            0,
            16,
            [0.0, 0.0, 0.0],
            [2, 8, 2],
            0.0,
            [
                ca * 5.0,
                11.0 + crate::box_mesh::fast_cos_f32((i as f32 * 1.5 + age) * 0.5),
                sa * 5.0,
            ],
        );
        rod.append_mesh(base, MODEL_SCALE, color, vertices, indices);
        angle += FRAC_PI_2;
    }
}

/// Reproduces exact Java `new Random(1660L).nextInt(7) + 8` tentacle lengths from `ModelGhast`.
const fn java_ghast_tentacle_lengths() -> [u32; 9] {
    const MASK: u64 = (1u64 << 48) - 1;
    let mut seed = (1660u64 ^ 0x5DEE_CE66Du64) & MASK;
    let mut lengths = [8u32; 9];
    let mut i = 0;
    while i < 9 {
        loop {
            seed = (seed.wrapping_mul(0x5DEE_CE66Du64).wrapping_add(0xBu64)) & MASK;
            let bits = (seed >> 17) as i32;
            let val = bits % 7;
            if bits - val + 6 >= 0 {
                lengths[i] = (val as u32) + 8;
                break;
            }
        }
        i += 1;
    }
    lengths
}

const GHAST_TENTACLE_LENGTHS: [u32; 9] = java_ghast_tentacle_lengths();

/// Vanilla 1.8.9 `ModelGhast` (`64x32`, `16x16x16` body + 9 swaying tentacles, `RenderGhast` scale `4.5`).
fn build_ghast_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    // RenderGhast.preRenderCallback scales by (8 + 1) / 2 = 4.5; ModelGhast.render translates (0, 0.6, 0).
    let base = mob_world_transform(world_pos, anim, 4.5)
        * Mat4::from_translation(Vec3::new(0.0, 0.6, 0.0));
    let color = vertex_color(anim);

    let body = box64x32(0, 0, [-8.0, -8.0, -8.0], [16, 16, 16], 0.0, [0.0, 8.0, 0.0]);
    body.append_mesh(base, MODEL_SCALE, color, vertices, indices);

    for (i, &len) in GHAST_TENTACLE_LENGTHS.iter().enumerate() {
        let px = (((i % 3) as f32 - ((i / 3) % 2) as f32 * 0.5 + 0.25) / 2.0 * 2.0 - 1.0) * 5.0;
        let pz = ((i / 3) as f32 / 2.0 * 2.0 - 1.0) * 5.0;
        let mut tentacle = box64x32(0, 0, [-1.0, 0.0, -1.0], [2, len, 2], 0.0, [px, 15.0, pz]);
        tentacle.rotate_x = 0.2 * crate::box_mesh::fast_sin_f32(anim.age_in_ticks * 0.3 + i as f32) + 0.4;
        tentacle.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    }
}

/// Vanilla 1.8.9 `ModelWitch` (`64x128`, extends `ModelVillager` + nose wart + 4-tier witch hat)
/// with exact `ModelWitch.java:43-52` per-entity nose twitch (`0.01 * (entity_id % 10) * age`),
/// lifted drinking nose (`rotate_x = -0.9`, offset `[0, +3.0, -1.5]` px) when `holding_item`,
/// and `death_time` sideways tip-over.
pub fn build_witch_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    holding_item: bool,
    entity_id: i32,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = mob_world_transform_death(world_pos, anim, PLAYER_RENDER_SCALE, death_time);
    let color = vertex_color(anim);
    let (head_rx, head_ry) = head_angles_rad(anim);
    let phase = anim.limb_swing * 0.6662;

    // Head (ModelVillager on 64x128 sheet).
    let mut head = box64x128(0, 0, [-4.0, -10.0, -4.0], [8, 10, 8], 0.0, [0.0, 0.0, 0.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;
    head.append_mesh(base, MODEL_SCALE, color, vertices, indices);

    let head_xform = base * head.local_transform(MODEL_SCALE);

    // Twitching witch nose + wart child (ModelWitch.java:13-15, 43-52).
    // Note `ModelRenderer.offset{Y,Z}` translates before `rotationPoint * MODEL_SCALE`:
    // `offsetY = +0.1875` (+3.0 px), `offsetZ = -0.09375` (-1.5 px).
    let twitch_phase = 0.01 * (entity_id.unsigned_abs() % 10) as f32 * anim.age_in_ticks;
    let (ts, tc) = crate::box_mesh::fast_sin_cos_f32(twitch_phase);
    let mut nose = box64x128(24, 0, [-1.0, -1.0, -6.0], [2, 4, 2], 0.0, [0.0, -2.0, 0.0]);
    nose.rotate_x = ts * 4.5_f32.to_radians();
    nose.rotate_z = tc * 2.5_f32.to_radians();
    if holding_item {
        nose.rotate_x = -0.9;
        nose.pivot[1] += 3.0;
        nose.pivot[2] -= 1.5;
    }
    nose.append_mesh(head_xform, MODEL_SCALE, color, vertices, indices);

    let nose_xform = head_xform * nose.local_transform(MODEL_SCALE);
    let wart = box64x128(0, 0, [0.0, 3.0, -6.75], [1, 1, 1], -0.25, [0.0, -2.0, 0.0]);
    wart.append_mesh(nose_xform, MODEL_SCALE, color, vertices, indices);

    // 4-tier hierarchical witch hat (ModelWitch lines 16-37).
    let hat_brim = box64x128(0, 64, [0.0, 0.0, 0.0], [10, 2, 10], 0.0, [-5.0, -10.03125, -5.0]);
    hat_brim.append_mesh(head_xform, MODEL_SCALE, color, vertices, indices);
    let hat1_xform = head_xform * hat_brim.local_transform(MODEL_SCALE);

    let mut hat_mid = box64x128(0, 76, [0.0, 0.0, 0.0], [7, 4, 7], 0.0, [1.75, -4.0, 2.0]);
    hat_mid.rotate_x = -0.052_359_88;
    hat_mid.rotate_z = 0.026_179_94;
    hat_mid.append_mesh(hat1_xform, MODEL_SCALE, color, vertices, indices);
    let hat2_xform = hat1_xform * hat_mid.local_transform(MODEL_SCALE);

    let mut hat_upper = box64x128(0, 87, [0.0, 0.0, 0.0], [4, 4, 4], 0.0, [1.75, -4.0, 2.0]);
    hat_upper.rotate_x = -0.104_719_76;
    hat_upper.rotate_z = 0.052_359_88;
    hat_upper.append_mesh(hat2_xform, MODEL_SCALE, color, vertices, indices);
    let hat3_xform = hat2_xform * hat_upper.local_transform(MODEL_SCALE);

    let mut hat_tip = box64x128(0, 95, [0.0, 0.0, 0.0], [1, 2, 1], 0.25, [1.75, -2.0, 2.0]);
    hat_tip.rotate_x = -0.209_439_52;
    hat_tip.rotate_z = 0.104_719_76;
    hat_tip.append_mesh(hat3_xform, MODEL_SCALE, color, vertices, indices);

    // Villager body, robe, crossed arms, legs on 64x128 sheet.
    let body = box64x128(16, 20, [-4.0, 0.0, -3.0], [8, 12, 6], 0.0, [0.0, 0.0, 0.0]);
    let robe = box64x128(0, 38, [-4.0, 0.0, -3.0], [8, 18, 6], 0.5, [0.0, 0.0, 0.0]);

    let mut arm_right = box64x128(44, 22, [-8.0, -2.0, -2.0], [4, 8, 4], 0.0, [0.0, 3.0, -1.0]);
    let mut arm_left = box64x128(44, 22, [4.0, -2.0, -2.0], [4, 8, 4], 0.0, [0.0, 3.0, -1.0]);
    let mut arm_mid = box64x128(40, 38, [-4.0, 2.0, -2.0], [8, 4, 4], 0.0, [0.0, 3.0, -1.0]);
    arm_right.rotate_x = -0.75;
    arm_left.rotate_x = -0.75;
    arm_mid.rotate_x = -0.75;

    let mut right_leg = box64x128(0, 22, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-2.0, 12.0, 0.0]);
    let mut left_leg = box64x128(0, 22, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [2.0, 12.0, 0.0])
        .with_mirror(true);
    let leg_a = crate::box_mesh::fast_cos_f32(phase) * 1.4 * anim.limb_swing_amount * 0.5;
    right_leg.rotate_x = leg_a;
    left_leg.rotate_x = -leg_a;

    append_parts(
        &[body, robe, right_leg, left_leg, arm_right, arm_left, arm_mid],
        base,
        color,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelWitch` (`64x128`, extends `ModelVillager` + nose wart + 4-tier witch hat).
fn build_witch_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_witch_mesh_ex(
        world_pos,
        anim,
        anim.held_item_right > 0,
        3,
        0.0,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelSilverfish` (`64x32`, 7 undulating body segments + 3 dorsal frills).
fn build_silverfish_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    const BOX_SIZES: [[u32; 3]; 7] = [
        [3, 2, 2],
        [4, 3, 2],
        [6, 4, 3],
        [3, 3, 3],
        [2, 2, 3],
        [2, 1, 2],
        [1, 1, 2],
    ];
    const TEX_POS: [[u32; 2]; 7] = [
        [0, 0],
        [0, 4],
        [0, 9],
        [0, 16],
        [0, 22],
        [11, 0],
        [13, 4],
    ];

    let base = mob_world_transform(world_pos, anim, 1.0);
    let color = vertex_color(anim);

    let mut z_cursor = -3.5_f32;
    let mut z_positions = [0.0_f32; 7];
    let mut segments = [box64x32(0, 0, [0.0; 3], [1, 1, 1], 0.0, [0.0; 3]); 7];

    for i in 0..7 {
        let [dx, dy, dz] = BOX_SIZES[i];
        let [u, v] = TEX_POS[i];
        let wave = anim.age_in_ticks * 0.9 + (i as f32) * 0.15 * PI;
        let (ws, wc) = crate::box_mesh::fast_sin_cos_f32(wave);
        let dist_from_mid = (i as i32 - 2).unsigned_abs() as f32;

        let mut seg = box64x32(
            u,
            v,
            [dx as f32 * -0.5, 0.0, dz as f32 * -0.5],
            [dx, dy, dz],
            0.0,
            [ws * PI * 0.2 * dist_from_mid, (24 - dy) as f32, z_cursor],
        );
        seg.rotate_y = wc * PI * 0.05 * (1.0 + dist_from_mid);
        segments[i] = seg;
        z_positions[i] = z_cursor;
        if i < 6 {
            z_cursor += (dz + BOX_SIZES[i + 1][2]) as f32 * 0.5;
        }
    }

    let mut wing0 = box64x32(
        20,
        0,
        [-5.0, 0.0, BOX_SIZES[2][2] as f32 * -0.5],
        [10, 8, BOX_SIZES[2][2]],
        0.0,
        [0.0, 16.0, z_positions[2]],
    );
    wing0.rotate_y = segments[2].rotate_y;

    let mut wing1 = box64x32(
        20,
        11,
        [-3.0, 0.0, BOX_SIZES[4][2] as f32 * -0.5],
        [6, 4, BOX_SIZES[4][2]],
        0.0,
        [segments[4].pivot[0], 20.0, z_positions[4]],
    );
    wing1.rotate_y = segments[4].rotate_y;

    let mut wing2 = box64x32(
        20,
        18,
        [-3.0, 0.0, BOX_SIZES[4][2] as f32 * -0.5],
        [6, 5, BOX_SIZES[1][2]],
        0.0,
        [segments[1].pivot[0], 19.0, z_positions[1]],
    );
    wing2.rotate_y = segments[1].rotate_y;

    append_parts(&segments, base, color, vertices, indices);
    append_parts(&[wing0, wing1, wing2], base, color, vertices, indices);
}

/// Vanilla 1.8.9 `ModelBat` (`64x64`, `RenderBat` scale `0.35`), supporting flapping flight,
/// upside-down folded-wing ceiling hang (`is_hanging`, `ModelBat.java:53-78`), and `death_time`
/// 90° tip-over (`RenderBat.java:24-32`).
pub fn build_bat_mesh_with_death(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_hanging: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    // RenderBat.rotateCorpse: -0.1F vertical offset when hanging, cos(age * 0.3) * 0.1 when flying,
    // followed by super.rotateCorpse (body yaw + death tip-over).
    let hover_y = if is_hanging {
        -0.1
    } else {
        crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.3) * 0.1
    };
    let pos = [world_pos[0], world_pos[1] + hover_y, world_pos[2]];
    let base = mob_world_transform_death(pos, anim, 0.35, death_time);
    let color = vertex_color(anim);
    let (head_rx, head_ry) = head_angles_rad(anim);

    // Head + child ears (ModelBat lines 18-26, 56-63).
    let mut head = box64x64(
        0,
        0,
        [-3.0, -3.0, -3.0],
        [6, 6, 6],
        0.0,
        [0.0, if is_hanging { -2.0 } else { 0.0 }, 0.0],
    );
    if is_hanging {
        head.rotate_x = head_rx;
        head.rotate_y = PI - head_ry;
        head.rotate_z = PI;
    } else {
        head.rotate_x = head_rx;
        head.rotate_y = head_ry;
    }
    head.append_mesh(base, MODEL_SCALE, color, vertices, indices);

    let head_xform = base * head.local_transform(MODEL_SCALE);
    let right_ear = box64x64(24, 0, [-4.0, -6.0, -2.0], [3, 4, 1], 0.0, [0.0, 0.0, 0.0]);
    let left_ear =
        box64x64(24, 0, [1.0, -6.0, -2.0], [3, 4, 1], 0.0, [0.0, 0.0, 0.0]).with_mirror(true);
    append_parts(&[right_ear, left_ear], head_xform, color, vertices, indices);

    // Body + tail membrane (ModelBat lines 27-29, 66-81).
    let body_rx = if is_hanging {
        PI
    } else {
        FRAC_PI_4 + crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.1) * 0.15
    };
    let mut body = box64x64(0, 16, [-3.0, 4.0, -3.0], [6, 12, 6], 0.0, [0.0, 0.0, 0.0]);
    let mut tail = box64x64(0, 34, [-5.0, 16.0, 0.0], [10, 6, 1], 0.0, [0.0, 0.0, 0.0]);
    body.rotate_x = body_rx;
    tail.rotate_x = body_rx;
    append_parts(&[body, tail], base, color, vertices, indices);

    // Articulated wings (children of body, ModelBat lines 30-45, 64-85).
    let body_xform = base * body.local_transform(MODEL_SCALE);
    let (rw_pivot, lw_pivot, wing_rx, wing_ry, outer_ry) = if is_hanging {
        ([-3.0, 0.0, 3.0], [3.0, 0.0, 3.0], -0.157_079_64, -1.256_637_1, -1.727_876_1)
    } else {
        let flap = crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 1.3) * PI * 0.25;
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.0, flap, flap * 0.5)
    };

    let mut right_wing = box64x64(42, 0, [-12.0, 1.0, 1.5], [10, 16, 1], 0.0, rw_pivot);
    right_wing.rotate_x = wing_rx;
    right_wing.rotate_y = wing_ry;
    right_wing.append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
    let rw_xform = body_xform * right_wing.local_transform(MODEL_SCALE);
    let mut outer_right_wing =
        box64x64(24, 16, [-8.0, 1.0, 0.0], [8, 12, 1], 0.0, [-12.0, 1.0, 1.5]);
    outer_right_wing.rotate_y = outer_ry;
    outer_right_wing.append_mesh(rw_xform, MODEL_SCALE, color, vertices, indices);

    let mut left_wing =
        box64x64(42, 0, [2.0, 1.0, 1.5], [10, 16, 1], 0.0, lw_pivot).with_mirror(true);
    left_wing.rotate_x = wing_rx;
    left_wing.rotate_y = -wing_ry;
    left_wing.append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
    let lw_xform = body_xform * left_wing.local_transform(MODEL_SCALE);
    let mut outer_left_wing =
        box64x64(24, 16, [0.0, 1.0, 0.0], [8, 12, 1], 0.0, [12.0, 1.0, 1.5]).with_mirror(true);
    outer_left_wing.rotate_y = -outer_ry;
    outer_left_wing.append_mesh(lw_xform, MODEL_SCALE, color, vertices, indices);
}

/// Vanilla 1.8.9 `ModelBat` (`64x64`, `RenderBat` scale `0.35`), supporting both flapping flight
/// and upside-down folded-wing ceiling hang (`is_hanging`, `ModelBat.java:53-78`).
pub fn build_bat_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_hanging: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_bat_mesh_with_death(world_pos, anim, is_hanging, 0.0, vertices, indices);
}

/// Vanilla 1.8.9 `ModelBat` (`64x64`, `RenderBat` scale `0.35`, flapping articulated inner/outer wings).
fn build_bat_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_bat_mesh_ex(world_pos, anim, anim.is_sneaking, vertices, indices);
}

/// Vanilla 1.8.9 `ModelOcelot` (`64x32`, `ModelOcelot.java:89-167`) with full state priority
/// (`is_sneaking -> 0`, `is_sprinting -> 2`, `is_sitting -> 3`, `walk -> 1`), sprinting flat tail
/// and `+0.3` gallop leg phase, baby split scales, `0.8x` tamed cat scale (`RenderOcelot.java:34-36`),
/// and death-tip rotation.
#[allow(clippy::too_many_arguments)]
pub fn build_ocelot_mesh_full(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_sitting: bool,
    is_sprinting: bool,
    is_baby: bool,
    is_tamed: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let scale = if is_tamed { 0.8 } else { 1.0 };
    let base = mob_world_transform_death(world_pos, anim, scale, death_time);
    let color = vertex_color(anim);
    let (head_rx, head_ry) = head_angles_rad(anim);
    let phase = anim.limb_swing * 0.6662;
    let amp = anim.limb_swing_amount;

    // Exact `ModelOcelot.setLivingAnimations` state priority (`ModelOcelot.java:130-166`).
    let state: u8 = if anim.is_sneaking {
        0
    } else if is_sprinting {
        2
    } else if is_sitting {
        3
    } else {
        1
    };

    let head_pivot = match state {
        0 => [0.0, 17.0, -9.0],
        3 => [0.0, 11.7, -8.0],
        _ => [0.0, 15.0, -9.0],
    };
    let mut head_main = box64x32(0, 0, [-2.5, -2.0, -3.0], [5, 4, 5], 0.0, head_pivot);
    let mut head_nose = box64x32(0, 24, [-1.5, 0.0, -4.0], [3, 2, 2], 0.0, head_pivot);
    let mut head_ear1 = box64x32(0, 10, [-2.0, -3.0, 0.0], [1, 1, 2], 0.0, head_pivot);
    let mut head_ear2 = box64x32(6, 10, [1.0, -3.0, 0.0], [1, 1, 2], 0.0, head_pivot);
    for p in [&mut head_main, &mut head_nose, &mut head_ear1, &mut head_ear2] {
        p.rotate_x = head_rx;
        p.rotate_y = head_ry;
    }

    let body_pivot = match state {
        0 => [0.0, 13.0, -10.0],
        3 => [0.0, 8.0, -5.0],
        _ => [0.0, 12.0, -10.0],
    };
    let mut body = box64x32(20, 0, [-2.0, 3.0, -8.0], [4, 16, 6], 0.0, body_pivot);
    body.rotate_x = if state == 3 { FRAC_PI_4 } else { FRAC_PI_2 };

    let tail_pivot = match state {
        0 => [0.0, 16.0, 8.0],
        3 => [0.0, 23.0, 6.0],
        _ => [0.0, 15.0, 8.0],
    };
    let mut tail = box64x32(0, 15, [-0.5, 0.0, 0.0], [1, 8, 1], 0.0, tail_pivot);
    tail.rotate_x = match state {
        0 | 2 => FRAC_PI_2,
        3 => 1.727_876_1,
        _ => 0.9,
    };

    let tail2_pivot = match state {
        0 => [0.0, 16.0, 16.0],
        2 => [0.0, 15.0, 16.0],
        3 => [0.0, 22.0, 13.2],
        _ => [0.0, 20.0, 14.0],
    };
    let mut tail2 = box64x32(4, 15, [-0.5, 0.0, 0.0], [1, 8, 1], 0.0, tail2_pivot);
    let ls_cos = crate::box_mesh::fast_cos_f32(anim.limb_swing);
    tail2.rotate_x = match state {
        3 => 2.670_354,
        2 => 1.727_876_1 + 0.314_159_27 * ls_cos * amp,
        1 => 1.727_876_1 + FRAC_PI_4 * ls_cos * amp,
        _ => 1.727_876_1 + 0.471_238_94 * ls_cos * amp,
    };

    let (back_y, back_z, front_y, front_z) = if state == 3 {
        (21.0, 1.0, 15.8, -7.0)
    } else {
        (18.0, 5.0, 13.8, -5.0)
    };
    let mut back_left_leg = box64x32(8, 13, [-1.0, 0.0, 1.0], [2, 6, 2], 0.0, [1.1, back_y, back_z]);
    let mut back_right_leg = box64x32(8, 13, [-1.0, 0.0, 1.0], [2, 6, 2], 0.0, [-1.1, back_y, back_z]);
    let mut front_left_leg = box64x32(40, 0, [-1.0, 0.0, 0.0], [2, 10, 2], 0.0, [1.2, front_y, front_z]);
    let mut front_right_leg =
        box64x32(40, 0, [-1.0, 0.0, 0.0], [2, 10, 2], 0.0, [-1.2, front_y, front_z]);
    match state {
        3 => {
            back_left_leg.rotate_x = -FRAC_PI_2;
            back_right_leg.rotate_x = -FRAC_PI_2;
            front_left_leg.rotate_x = -0.157_079_64;
            front_right_leg.rotate_x = -0.157_079_64;
        }
        2 => {
            // Exact `ModelOcelot.java:94-98` gallop phase (+0.3 rad offset).
            let c0 = crate::box_mesh::fast_cos_f32(phase) * amp;
            let c1 = crate::box_mesh::fast_cos_f32(phase + 0.3) * amp;
            back_left_leg.rotate_x = c0;
            back_right_leg.rotate_x = c1;
            front_left_leg.rotate_x = -c1;
            front_right_leg.rotate_x = -c0;
        }
        _ => {
            let leg_a = crate::box_mesh::fast_cos_f32(phase) * amp;
            let leg_b = -leg_a;
            back_left_leg.rotate_x = leg_a;
            back_right_leg.rotate_x = leg_b;
            front_left_leg.rotate_x = leg_b;
            front_right_leg.rotate_x = leg_a;
        }
    }

    let head_parts = [head_main, head_nose, head_ear1, head_ear2];
    let body_parts = [
        body,
        tail,
        tail2,
        back_left_leg,
        back_right_leg,
        front_left_leg,
        front_right_leg,
    ];
    if is_baby {
        let head_base = base
            * Mat4::from_scale(Vec3::splat(0.75))
            * Mat4::from_translation(Vec3::new(0.0, 10.0 * MODEL_SCALE, 4.0 * MODEL_SCALE));
        let body_base = base
            * Mat4::from_scale(Vec3::splat(0.5))
            * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0));
        append_parts(&head_parts, head_base, color, vertices, indices);
        append_parts(&body_parts, body_base, color, vertices, indices);
    } else {
        append_parts(&head_parts, base, color, vertices, indices);
        append_parts(&body_parts, base, color, vertices, indices);
    }
}

/// Vanilla 1.8.9 `ModelOcelot` (`64x32`) with sitting, stalking, baby split scales,
/// `0.8x` tamed cat scale (`RenderOcelot.java:34-36`), and death-tip rotation.
#[allow(clippy::too_many_arguments)]
pub fn build_ocelot_mesh_with_tame_and_death(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_sitting: bool,
    is_baby: bool,
    is_tamed: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_ocelot_mesh_full(
        world_pos,
        anim,
        is_sitting,
        false,
        is_baby,
        is_tamed,
        death_time,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelOcelot` (`64x32`) with exact sitting (`state == 3`, `ModelOcelot.java:114-129`),
/// stalking sneak pose, and baby split head/body scales (`ModelOcelot.java:51-65`).
pub fn build_ocelot_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_sitting: bool,
    is_baby: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_ocelot_mesh_with_tame_and_death(
        world_pos,
        anim,
        is_sitting,
        is_baby,
        false,
        0.0,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelOcelot` (`64x32`, sleek feline body, 2-segment tail, stalking sneak pose).
fn build_ocelot_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_ocelot_mesh_ex(world_pos, anim, false, false, vertices, indices);
}

/// Exact vanilla 1.8.9 `ModelRabbit` (`64x32`, `ModelRabbit.java:30-150`):
/// adult scale `1.0`, baby head `1.0` (`+5px Y, +2px Z`) / body `0.5` (`+24px Y`),
/// explicit `jump_completion` (`hop = sin(jump_completion * PI)`), and death-tip rotation.
#[allow(clippy::too_many_arguments)]
pub fn build_rabbit_mesh_with_jump(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_baby: bool,
    jump_completion: f32,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = mob_world_transform_death(world_pos, anim, RABBIT_ADULT_SCALE, death_time);
    let color = vertex_color(anim);
    let (head_rx, head_ry) = head_angles_rad(anim);

    // Exact `ModelRabbit.java:146-149`: `field_178701_m = sin(jump_completion * PI)`.
    let hop = crate::box_mesh::fast_sin_f32(jump_completion * PI);
    let thigh_rx = (hop * 50.0 - 21.0).to_radians();
    let foot_rx = (hop * 50.0).to_radians();
    let arm_rx = (hop * -40.0 - 11.0).to_radians();

    let mut left_foot = box64x32(26, 24, [-1.0, 5.5, -3.7], [2, 1, 7], 0.0, [3.0, 17.5, 3.7]);
    let mut right_foot = box64x32(8, 24, [-1.0, 5.5, -3.7], [2, 1, 7], 0.0, [-3.0, 17.5, 3.7]);
    left_foot.rotate_x = foot_rx;
    right_foot.rotate_x = foot_rx;

    let mut left_thigh = box64x32(30, 15, [-1.0, 0.0, 0.0], [2, 4, 5], 0.0, [3.0, 17.5, 3.7]);
    let mut right_thigh = box64x32(16, 15, [-1.0, 0.0, 0.0], [2, 4, 5], 0.0, [-3.0, 17.5, 3.7]);
    left_thigh.rotate_x = thigh_rx;
    right_thigh.rotate_x = thigh_rx;

    let mut body = box64x32(0, 0, [-3.0, -2.0, -10.0], [6, 5, 10], 0.0, [0.0, 19.0, 8.0]);
    body.rotate_x = -0.349_065_84;

    let mut left_arm = box64x32(8, 15, [-1.0, 0.0, -1.0], [2, 7, 2], 0.0, [3.0, 17.0, -1.0]);
    let mut right_arm = box64x32(0, 15, [-1.0, 0.0, -1.0], [2, 7, 2], 0.0, [-3.0, 17.0, -1.0]);
    left_arm.rotate_x = arm_rx;
    right_arm.rotate_x = arm_rx;

    let head_pivot = [0.0, 16.0, -1.0];
    let mut head = box64x32(32, 0, [-2.5, -4.0, -5.0], [5, 4, 5], 0.0, head_pivot);
    let mut right_ear = box64x32(52, 0, [-2.5, -9.0, -1.0], [2, 5, 1], 0.0, head_pivot);
    let mut left_ear = box64x32(58, 0, [0.5, -9.0, -1.0], [2, 5, 1], 0.0, head_pivot);
    let mut nose = box64x32(32, 9, [-0.5, -2.5, -5.5], [1, 1, 1], 0.0, head_pivot);

    head.rotate_x = head_rx;
    head.rotate_y = head_ry;
    nose.rotate_x = head_rx;
    nose.rotate_y = head_ry;
    right_ear.rotate_x = head_rx;
    right_ear.rotate_y = head_ry - 0.261_799_4;
    left_ear.rotate_x = head_rx;
    left_ear.rotate_y = head_ry + 0.261_799_4;

    let mut tail = box64x32(52, 6, [-1.5, -1.5, 0.0], [3, 3, 2], 0.0, [0.0, 20.0, 7.0]);
    tail.rotate_x = -0.349_065_9;

    let body_parts = [
        left_foot,
        right_foot,
        left_thigh,
        right_thigh,
        body,
        left_arm,
        right_arm,
        tail,
    ];
    let head_parts = [head, right_ear, left_ear, nose];
    if is_baby {
        // Exact 1.8.9 `ModelRabbit.java:101-121`: head scale 1.0 (+5, +2), body scale 0.5 (+24 Y)!
        let head_base =
            base * Mat4::from_translation(Vec3::new(0.0, 5.0 * MODEL_SCALE, 2.0 * MODEL_SCALE));
        let body_base = base
            * Mat4::from_scale(Vec3::splat(0.5))
            * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0));
        append_parts(&head_parts, head_base, color, vertices, indices);
        append_parts(&body_parts, body_base, color, vertices, indices);
    } else {
        append_parts(&body_parts, base, color, vertices, indices);
        append_parts(&head_parts, base, color, vertices, indices);
    }
}

/// Exact vanilla 1.8.9 `ModelRabbit` (`64x32`, `ModelRabbit.java:30-135`):
/// adult scale `1.0`, baby head `1.0` (`+5px Y, +2px Z`) / body `0.5` (`+24px Y`),
/// unmirrored UVs (`mirror = true` was set after `addBox` in 1.8.9!), and death-tip rotation.
pub fn build_rabbit_mesh_with_death(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_baby: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let hop_fallback = (crate::box_mesh::fast_sin_f32(anim.limb_swing * 0.6662).abs()
        * anim.limb_swing_amount.clamp(0.0, 1.0))
    .clamp(0.0, 1.0);
    let jump_completion = hop_fallback.asin() / PI;
    build_rabbit_mesh_with_jump(
        world_pos,
        anim,
        is_baby,
        jump_completion,
        death_time,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelRabbit` (`64x32`) with exact 1.8.9 adult & baby proportions.
pub fn build_rabbit_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_baby: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_rabbit_mesh_with_death(world_pos, anim, is_baby, 0.0, vertices, indices);
}

/// Vanilla 1.8.9 `ModelRabbit` (`64x32`, 12 mirrored parts with hopping leg/arm extension and
/// exact `ModelRabbit.render` `0.6F` adult render scale).
fn build_rabbit_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_rabbit_mesh_ex(world_pos, anim, false, vertices, indices);
}

/// Vanilla 1.8.9 `ModelSnowMan` (`64x64`, 3 stacked snowballs + angled stick arms).
fn build_snowman_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = mob_world_transform(world_pos, anim, 1.0);
    let color = vertex_color(anim);
    let (head_rx, head_ry) = head_angles_rad(anim);

    let mut head = box64x64(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], -0.5, [0.0, 4.0, 0.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let mut body = box64x64(0, 16, [-5.0, -10.0, -5.0], [10, 10, 10], -0.5, [0.0, 13.0, 0.0]);
    body.rotate_y = head_ry * 0.25;

    let bottom_body = box64x64(0, 36, [-6.0, -12.0, -6.0], [12, 12, 12], -0.5, [0.0, 24.0, 0.0]);

    let (sin_b, cos_b) = crate::box_mesh::fast_sin_cos_f32(body.rotate_y);
    let mut right_hand =
        box64x64(32, 0, [-1.0, 0.0, -1.0], [12, 2, 2], -0.5, [cos_b * 5.0, 6.0, -sin_b * 5.0]);
    right_hand.rotate_y = body.rotate_y;
    right_hand.rotate_z = 1.0;

    let mut left_hand =
        box64x64(32, 0, [-1.0, 0.0, -1.0], [12, 2, 2], -0.5, [-cos_b * 5.0, 6.0, sin_b * 5.0]);
    left_hand.rotate_y = PI + body.rotate_y;
    left_hand.rotate_z = -1.0;

    append_parts(
        &[body, bottom_body, head, right_hand, left_hand],
        base,
        color,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelWither` (`64x64`, `RenderWither` pre-render invulnerability scale +
/// per-side-head target aim angles `[(left_pitch_rad, left_yaw_rel_rad), (right_pitch_rad, right_yaw_rel_rad)]`
/// + `death_time` tip-over).
#[allow(clippy::too_many_arguments)]
pub fn build_wither_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    invul_scale: f32,
    side_head_angles: Option<[(f32, f32); 2]>,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let scale = if invul_scale.is_finite() && invul_scale > 0.0 {
        invul_scale
    } else {
        2.0
    };
    let base = mob_world_transform_death(world_pos, anim, scale, death_time);
    let color = vertex_color(anim);
    let (head_rx, head_ry) = head_angles_rad(anim);
    let hover_cos = crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.1);

    // 3 heads (ModelWither lines 26-36, 61-72).
    let mut center_head = box64x64(0, 0, [-4.0, -4.0, -4.0], [8, 8, 8], 0.0, [0.0, 0.0, 0.0]);
    center_head.rotate_x = head_rx;
    center_head.rotate_y = head_ry;

    let mut left_head = box64x64(32, 0, [-4.0, -4.0, -4.0], [6, 6, 6], 0.0, [-8.0, 4.0, 0.0]);
    let mut right_head = box64x64(32, 0, [-4.0, -4.0, -4.0], [6, 6, 6], 0.0, [10.0, 4.0, 0.0]);
    if let Some([(l_rx, l_ry), (r_rx, r_ry)]) = side_head_angles {
        left_head.rotate_x = l_rx;
        left_head.rotate_y = l_ry;
        right_head.rotate_x = r_rx;
        right_head.rotate_y = r_ry;
    } else {
        left_head.rotate_x = head_rx * 0.6;
        left_head.rotate_y = head_ry * 0.5 - 0.15;
        right_head.rotate_x = head_rx * 0.6;
        right_head.rotate_y = head_ry * 0.5 + 0.15;
    }

    // Upper horizontal crossbar (ModelWither lines 16-17).
    let upper_body = box64x64(0, 16, [-10.0, 3.9, -0.5], [20, 3, 3], 0.0, [0.0, 0.0, 0.0]);

    // Oscillating spine + 3 ribs sharing pivot [-2.0, 6.9, -0.5] (ModelWither lines 18-23, 55).
    let spine_rx = (0.065 + 0.05 * hover_cos) * PI;
    let spine_pivot = [-2.0, 6.9, -0.5];
    let mut spine = box64x64(0, 22, [0.0, 0.0, 0.0], [3, 10, 3], 0.0, spine_pivot);
    let mut rib1 = box64x64(24, 22, [-4.0, 1.5, 0.5], [11, 2, 2], 0.0, spine_pivot);
    let mut rib2 = box64x64(24, 22, [-4.0, 4.0, 0.5], [11, 2, 2], 0.0, spine_pivot);
    let mut rib3 = box64x64(24, 22, [-4.0, 6.5, 0.5], [11, 2, 2], 0.0, spine_pivot);
    for p in [&mut spine, &mut rib1, &mut rib2, &mut rib3] {
        p.rotate_x = spine_rx;
    }

    // Lower tail attached to spine tip (ModelWither lines 24-25, 56-60).
    let (spine_s, spine_c) = crate::box_mesh::fast_sin_cos_f32(spine_rx);
    let mut tail = box64x64(
        12,
        22,
        [0.0, 0.0, 0.0],
        [3, 6, 3],
        0.0,
        [-2.0, 6.9 + spine_c * 10.0, -0.5 + spine_s * 10.0],
    );
    tail.rotate_x = (0.265 + 0.1 * hover_cos) * PI;

    append_parts(
        &[center_head, left_head, right_head, upper_body, spine, rib1, rib2, rib3, tail],
        base,
        color,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelWither` (`64x64`, `RenderWither` scale `2.0`, 3 heads + spine + 3 ribs + tail).
pub fn build_wither_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_wither_mesh_ex(world_pos, anim, 2.0, None, 0.0, vertices, indices);
}

/// Vanilla 1.8.9 `ModelGuardian` (`64x64`, `ModelGuardian.java:59-115`) with full explicit
/// `tail_anim` (`EntityGuardian.func_175471_a`), `spikes_anim` (`EntityGuardian.func_175469_o`),
/// world-space `eye_target_world` tracking (`ModelGuardian.java:81-102`), Elder Guardian `2.35x`
/// scale (`RenderGuardian.preRenderCallback`), and `death_time` 90° tip-over.
#[allow(clippy::too_many_arguments)]
pub fn build_guardian_mesh_full(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_elder: bool,
    tail_anim: f32,
    spikes_anim: f32,
    eye_target_world: Option<[f32; 3]>,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    const SPINE_RX: [f32; 12] = [1.75, 0.25, 0.0, 0.0, 0.5, 0.5, 0.5, 0.5, 1.25, 0.75, 0.0, 0.0];
    const SPINE_RY: [f32; 12] = [0.0, 0.0, 0.0, 0.0, 0.25, 1.75, 1.25, 0.75, 0.0, 0.0, 0.0, 0.0];
    const SPINE_RZ: [f32; 12] = [0.0, 0.0, 0.25, 1.75, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.75, 1.25];
    const SPINE_PX: [f32; 12] = [0.0, 0.0, 8.0, -8.0, -8.0, 8.0, 8.0, -8.0, 0.0, 0.0, 8.0, -8.0];
    const SPINE_PY: [f32; 12] = [-8.0, -8.0, -8.0, -8.0, 0.0, 0.0, 0.0, 0.0, 8.0, 8.0, 8.0, 8.0];
    const SPINE_PZ: [f32; 12] = [8.0, -8.0, 0.0, 0.0, -8.0, -8.0, 8.0, 8.0, 8.0, -8.0, 0.0, 0.0];

    let scale = if is_elder { ELDER_GUARDIAN_SCALE } else { 1.0 };
    let base = mob_world_transform_death(world_pos, anim, scale, death_time);
    let color = vertex_color(anim);
    let (head_rx, head_ry) = head_angles_rad(anim);
    let age = anim.age_in_ticks;

    // Exact `ModelGuardian.java:19-24`: root body rotates around pivot `[0, 0, 0]` (`rotationPointY = 0`).
    let body_xform =
        base * crate::box_mesh::fast_rot_y(head_ry) * crate::box_mesh::fast_rot_x(head_rx);

    // 5 boxes forming the rounded body shell (ModelGuardian lines 20-24).
    let body_boxes = [
        box64x64(0, 0, [-6.0, 10.0, -8.0], [12, 12, 16], 0.0, [0.0, 0.0, 0.0]),
        box64x64(0, 28, [-8.0, 10.0, -6.0], [2, 12, 12], 0.0, [0.0, 0.0, 0.0]),
        box64x64(0, 28, [6.0, 10.0, -6.0], [2, 12, 12], 0.0, [0.0, 0.0, 0.0]).with_mirror(true),
        box64x64(16, 40, [-6.0, 8.0, -6.0], [12, 2, 12], 0.0, [0.0, 0.0, 0.0]),
        box64x64(16, 40, [-6.0, 22.0, -6.0], [12, 2, 12], 0.0, [0.0, 0.0, 0.0]),
    ];
    append_parts(&body_boxes, body_xform, color, vertices, indices);

    // 12 pulsing spines (`ModelGuardian.java:70-79`): `retract = (1.0 - spikes_anim) * 0.55`.
    let retract = (1.0 - spikes_anim) * 0.55;
    for i in 0..12 {
        let pulse = 1.0 + crate::box_mesh::fast_cos_f32(age * 1.5 + i as f32) * 0.01 - retract;
        let mut spine = box64x64(
            0,
            0,
            [-1.0, -4.5, -1.0],
            [2, 9, 2],
            0.0,
            [SPINE_PX[i] * pulse, 16.0 + SPINE_PY[i] * pulse, SPINE_PZ[i] * pulse],
        );
        spine.rotate_x = PI * SPINE_RX[i];
        spine.rotate_y = PI * SPINE_RY[i];
        spine.rotate_z = PI * SPINE_RZ[i];
        spine.append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
    }

    // Front eye tracking (`ModelGuardian.java:81-102`).
    let (eye_x, eye_y) = if let Some(target) = eye_target_world {
        let guardian_eye_y = world_pos[1] + 0.425 * scale;
        let ey = if target[1] > guardian_eye_y { 0.0 } else { 1.0 };

        // `EntityLivingBase.getLook`: horizontal look vector from `head_yaw_deg`, `head_pitch_deg`.
        let yaw_rad = anim.head_yaw_deg.to_radians();
        let pitch_cos = crate::box_mesh::fast_cos_f32(anim.head_pitch_deg.to_radians());
        let (ys, yc) = crate::box_mesh::fast_sin_cos_f32(yaw_rad);
        let look_x = -ys * pitch_cos;
        let look_z = yc * pitch_cos;

        // `var23 = (guardian - target).normalize().rotateYaw(PI/2)` -> `(dn_z, 0, -dn_x)`.
        let dx = world_pos[0] - target[0];
        let dz = world_pos[2] - target[2];
        let len = (dx * dx + dz * dz).sqrt();
        let dot = if len >= 1.0e-4 {
            let dn_x = dx / len;
            let dn_z = dz / len;
            look_x * dn_z + look_z * (-dn_x)
        } else {
            0.0
        };
        let ex = if dot == 0.0 {
            0.0
        } else {
            dot.abs().sqrt() * 2.0 * dot.signum()
        };
        (ex, ey)
    } else {
        (0.0, 0.5)
    };
    let eye = box64x64(8, 0, [-1.0, 15.0, 0.0], [2, 2, 1], 0.0, [eye_x, eye_y, -8.25]);
    eye.append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);

    // 3-segment hierarchical wagging tail + caudal fin (`ModelGuardian.java:105-115`).
    let tail_sin = crate::box_mesh::fast_sin_f32(tail_anim);
    let mut tail0 = box64x64(40, 0, [-2.0, 14.0, 7.0], [4, 4, 8], 0.0, [0.0, 0.0, 0.0]);
    tail0.rotate_y = tail_sin * PI * 0.05;
    tail0.append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
    let tail0_xform = body_xform * tail0.local_transform(MODEL_SCALE);

    let mut tail1 = box64x64(0, 54, [0.0, 14.0, 0.0], [3, 3, 7], 0.0, [-1.5, 0.5, 14.0]);
    tail1.rotate_y = tail_sin * PI * 0.1;
    tail1.append_mesh(tail0_xform, MODEL_SCALE, color, vertices, indices);
    let tail1_xform = tail0_xform * tail1.local_transform(MODEL_SCALE);

    let mut tail2 = box64x64(41, 32, [0.0, 14.0, 0.0], [2, 2, 6], 0.0, [0.5, 0.5, 6.0]);
    tail2.rotate_y = tail_sin * PI * 0.15;
    let mut tail_fin = box64x64(25, 19, [1.0, 10.5, 3.0], [1, 9, 9], 0.0, [0.5, 0.5, 6.0]);
    tail_fin.rotate_y = tail2.rotate_y;
    append_parts(&[tail2, tail_fin], tail1_xform, color, vertices, indices);
}

/// Vanilla 1.8.9 `ModelGuardian` (`64x64`, 5-box faceted body + 12 pulsing spines + eye + 3-part
/// wagging tail), with exact `RenderGuardian.preRenderCallback` `2.35×` Elder Guardian scale and
/// `death_time` 90° tip-over.
pub fn build_guardian_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_elder: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let age = anim.age_in_ticks;
    // Spikes start retracted (`0.0` -> `retract = 0.55`), retract while swimming/moving, and
    // smoothly extend toward `1.0` at `0.06` per tick when hovering stationary in water.
    let spikes_anim = if anim.limb_swing_amount > 0.01 || age <= 0.0 {
        0.0
    } else {
        (1.0 - 0.94_f32.powf(age)).clamp(0.0, 1.0)
    };
    let tail_anim = age * 0.45 + anim.limb_swing;
    build_guardian_mesh_full(
        world_pos,
        anim,
        is_elder,
        tail_anim,
        spikes_anim,
        None,
        death_time,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelGuardian` (`64x64`, 5-box faceted body + 12 pulsing spines + eye + 3-part wagging tail).
pub fn build_guardian_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_guardian_mesh_ex(world_pos, anim, false, 0.0, vertices, indices);
}

/// Simplified articulated Minecraft 1.8.9 `ModelDragon` (`256x256`: body, 5-segment neck,
/// head + hinged jaw, articulated flapping wings, legs, and 12-segment undulating tail).
pub fn build_ender_dragon_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let color = vertex_color(anim);
    let (head_rx, head_ry) = head_angles_rad(anim);

    // Continuous wing-beat cycle (vanilla EntityDragon animTime advances ~0.05/tick).
    let anim_time = anim.age_in_ticks * 0.05;
    let wing_phase = anim_time * PI * 2.0;
    let mut bob = crate::box_mesh::fast_sin_f32(wing_phase - 1.0) + 1.0;
    bob = (bob * bob + bob * 2.0) * 0.05;

    // Exact `RenderDragon.rotateCorpse` uses `Ry(-body_yaw_deg)` (NOT `180 - yaw`!),
    // followed by `ModelDragon.render` `translate(0, bob - 2.0, -3.0)` + `rotate(bob * 2 deg, X)`.
    let dragon_world = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((-anim.body_yaw_deg).to_radians())
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0));
    let base = dragon_world
        * Mat4::from_translation(Vec3::new(0.0, bob - 2.0, -3.0))
        * crate::box_mesh::fast_rot_x((bob * 2.0).to_radians());

    // Main dragon torso + 3 dorsal scales (ModelDragon lines 62-67).
    let body_pivot = [0.0, 4.0, 8.0];
    let body_parts = [
        box256x256(0, 0, [-12.0, 0.0, -16.0], [24, 24, 64], 0.0, body_pivot),
        box256x256(220, 53, [-1.0, -6.0, -10.0], [2, 6, 12], 0.0, body_pivot),
        box256x256(220, 53, [-1.0, -6.0, 10.0], [2, 6, 12], 0.0, body_pivot),
        box256x256(220, 53, [-1.0, -6.0, 30.0], [2, 6, 12], 0.0, body_pivot),
    ];
    append_parts(&body_parts, base, color, vertices, indices);

    // 5-segment articulated neck leading forward to the head (ModelDragon lines 124-140).
    let mut nx = 0.0_f32;
    let mut ny = 20.0_f32;
    let mut nz = -12.0_f32;
    for i in 0..5 {
        let seg_rx = crate::box_mesh::fast_cos_f32(i as f32 * 0.45 + wing_phase) * 0.15
            + head_rx * 0.12;
        let seg_ry = head_ry * ((i + 1) as f32 / 6.0);
        let mut neck_box = box256x256(192, 104, [-5.0, -5.0, -5.0], [10, 10, 10], 0.0, [nx, ny, nz]);
        let mut neck_scale = box256x256(48, 0, [-1.0, -9.0, -3.0], [2, 4, 6], 0.0, [nx, ny, nz]);
        neck_box.rotate_x = seg_rx;
        neck_box.rotate_y = seg_ry;
        neck_scale.rotate_x = seg_rx;
        neck_scale.rotate_y = seg_ry;
        append_parts(&[neck_box, neck_scale], base, color, vertices, indices);

        let (rx_s, rx_c) = crate::box_mesh::fast_sin_cos_f32(seg_rx);
        let (ry_s, ry_c) = crate::box_mesh::fast_sin_cos_f32(seg_ry);
        ny += rx_s * 10.0;
        nz -= ry_c * rx_c * 10.0;
        nx -= ry_s * rx_c * 10.0;
    }

    // Dragon head + snout + nostrils + horns + hinged jaw (ModelDragon lines 45-58, 142-148).
    let mut head_root =
        box256x256(112, 30, [-8.0, -8.0, -10.0], [16, 16, 16], 0.0, [nx, ny, nz]);
    head_root.rotate_x = head_rx * 0.5;
    head_root.rotate_y = head_ry;
    let head_xform = base * head_root.local_transform(MODEL_SCALE);

    let head_parts = [
        box256x256(112, 30, [-8.0, -8.0, -10.0], [16, 16, 16], 0.0, [0.0; 3]),
        box256x256(176, 44, [-6.0, -1.0, -24.0], [12, 5, 16], 0.0, [0.0; 3]),
        box256x256(0, 0, [-5.0, -12.0, -4.0], [2, 4, 6], 0.0, [0.0; 3]).with_mirror(true),
        box256x256(112, 0, [-5.0, -3.0, -22.0], [2, 2, 4], 0.0, [0.0; 3]).with_mirror(true),
        box256x256(0, 0, [3.0, -12.0, -4.0], [2, 4, 6], 0.0, [0.0; 3]),
        box256x256(112, 0, [3.0, -3.0, -22.0], [2, 2, 4], 0.0, [0.0; 3]),
    ];
    append_parts(&head_parts, head_xform, color, vertices, indices);

    let (wp_s, wp_c) = crate::box_mesh::fast_sin_cos_f32(wing_phase);
    let mut jaw = box256x256(176, 65, [-6.0, 0.0, -16.0], [12, 4, 16], 0.0, [0.0, 4.0, -8.0]);
    jaw.rotate_x = (wp_s + 1.0) * 0.2;
    jaw.append_mesh(head_xform, MODEL_SCALE, color, vertices, indices);

    // Articulated flapping wings (left & mirrored right with positive-determinant transforms).
    let wing_rx = 0.125 - wp_c * 0.2;
    let wing_ry = 0.25;
    let wing_rz = (wp_s + 0.125) * 0.8;
    let wing_tip_rz = -(crate::box_mesh::fast_sin_f32(wing_phase + 2.0) + 0.5) * 0.75;

    // Helper emitting exact `ModelDragon.java:68-75` 0-thickness double-sided wing skin membrane
    // (`addBox("skin", x0, 0.0, 2.0, 56, 0, 56)` with UV offset `(-56, v_px)` -> samples
    // `[0..56, v_px..v_px+56]` on `256x256` `dragon.png`).
    let append_wing_membrane = |xform: Mat4,
                                x0_px: f32,
                                x1_px: f32,
                                v_px: f32,
                                mirror_u: bool,
                                verts: &mut Vec<EntityVertex>,
                                idxs: &mut Vec<u32>| {
        let x0 = x0_px * MODEL_SCALE;
        let x1 = x1_px * MODEL_SCALE;
        let z0 = 2.0 * MODEL_SCALE;
        let z1 = 58.0 * MODEL_SCALE;
        let (u0, u1) = if mirror_u {
            (56.0 / 256.0, 0.0)
        } else {
            (0.0, 56.0 / 256.0)
        };
        let v0 = v_px / 256.0;
        let v1 = (v_px + 56.0) / 256.0;
        // Top side (normal -Y in model space -> +Y in world space)
        append_quad(
            xform,
            Vec3::new(x0, 0.0, z0),
            Vec3::new(x1, 0.0, z0),
            Vec3::new(x1, 0.0, z1),
            Vec3::new(x0, 0.0, z1),
            [u0, v0],
            [u1, v0],
            [u1, v1],
            [u0, v1],
            color,
            verts,
            idxs,
        );
        // Bottom side (reverse winding)
        append_quad(
            xform,
            Vec3::new(x0, 0.0, z1),
            Vec3::new(x1, 0.0, z1),
            Vec3::new(x1, 0.0, z0),
            Vec3::new(x0, 0.0, z0),
            [u0, v1],
            [u1, v1],
            [u1, v0],
            [u0, v0],
            color,
            verts,
            idxs,
        );
    };

    // Left wing (-X side).
    let mut left_wing = box256x256(112, 88, [-56.0, -4.0, -4.0], [56, 8, 8], 0.0, [-12.0, 5.0, 2.0]);
    left_wing.rotate_x = wing_rx;
    left_wing.rotate_y = wing_ry;
    left_wing.rotate_z = wing_rz;
    left_wing.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    let lw_xform = base * left_wing.local_transform(MODEL_SCALE);
    append_wing_membrane(lw_xform, -56.0, 0.0, 88.0, false, vertices, indices);

    let mut left_tip = box256x256(112, 136, [-56.0, -2.0, -2.0], [56, 4, 4], 0.0, [-56.0, 0.0, 0.0]);
    left_tip.rotate_z = wing_tip_rz;
    left_tip.append_mesh(lw_xform, MODEL_SCALE, color, vertices, indices);
    let lt_xform = lw_xform * left_tip.local_transform(MODEL_SCALE);
    append_wing_membrane(lt_xform, -56.0, 0.0, 144.0, false, vertices, indices);

    // Right wing (+X side, mirrored cleanly without negative-determinant matrix).
    let mut right_wing =
        box256x256(112, 88, [0.0, -4.0, -4.0], [56, 8, 8], 0.0, [12.0, 5.0, 2.0]).with_mirror(true);
    right_wing.rotate_x = wing_rx;
    right_wing.rotate_y = -wing_ry;
    right_wing.rotate_z = -wing_rz;
    right_wing.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    let rw_xform = base * right_wing.local_transform(MODEL_SCALE);
    append_wing_membrane(rw_xform, 0.0, 56.0, 88.0, true, vertices, indices);

    let mut right_tip =
        box256x256(112, 136, [0.0, -2.0, -2.0], [56, 4, 4], 0.0, [56.0, 0.0, 0.0]).with_mirror(true);
    right_tip.rotate_z = -wing_tip_rz;
    right_tip.append_mesh(rw_xform, MODEL_SCALE, color, vertices, indices);
    let rt_xform = rw_xform * right_tip.local_transform(MODEL_SCALE);
    append_wing_membrane(rt_xform, 0.0, 56.0, 144.0, true, vertices, indices);

    // Articulated front and rear legs on both sides (ModelDragon lines 77-98, 163-168).
    for (side, mirrored) in [(-1.0_f32, false), (1.0_f32, true)] {
        let mut front_leg =
            box256x256(112, 104, [-4.0, -4.0, -4.0], [8, 24, 8], 0.0, [side * 12.0, 20.0, 2.0])
                .with_mirror(mirrored);
        front_leg.rotate_x = 1.3 + bob * 0.1;
        front_leg.append_mesh(base, MODEL_SCALE, color, vertices, indices);
        let fl_xform = base * front_leg.local_transform(MODEL_SCALE);

        let mut front_tip =
            box256x256(226, 138, [-3.0, -1.0, -3.0], [6, 24, 6], 0.0, [0.0, 20.0, -1.0])
                .with_mirror(mirrored);
        front_tip.rotate_x = -0.5 - bob * 0.1;
        front_tip.append_mesh(fl_xform, MODEL_SCALE, color, vertices, indices);
        let flt_xform = fl_xform * front_tip.local_transform(MODEL_SCALE);

        let mut front_foot =
            box256x256(144, 104, [-4.0, 0.0, -12.0], [8, 4, 16], 0.0, [0.0, 23.0, 0.0])
                .with_mirror(mirrored);
        front_foot.rotate_x = 0.75 + bob * 0.1;
        front_foot.append_mesh(flt_xform, MODEL_SCALE, color, vertices, indices);

        let mut rear_leg =
            box256x256(0, 0, [-8.0, -4.0, -8.0], [16, 32, 16], 0.0, [side * 16.0, 16.0, 42.0])
                .with_mirror(mirrored);
        rear_leg.rotate_x = 1.0 + bob * 0.1;
        rear_leg.append_mesh(base, MODEL_SCALE, color, vertices, indices);
        let rl_xform = base * rear_leg.local_transform(MODEL_SCALE);

        let mut rear_tip =
            box256x256(196, 0, [-6.0, -2.0, 0.0], [12, 32, 12], 0.0, [0.0, 32.0, -4.0])
                .with_mirror(mirrored);
        rear_tip.rotate_x = 0.5 + bob * 0.1;
        rear_tip.append_mesh(rl_xform, MODEL_SCALE, color, vertices, indices);
        let rlt_xform = rl_xform * rear_tip.local_transform(MODEL_SCALE);

        let mut rear_foot =
            box256x256(112, 0, [-9.0, 0.0, -20.0], [18, 6, 24], 0.0, [0.0, 31.0, 4.0])
                .with_mirror(mirrored);
        rear_foot.rotate_x = 0.75 + bob * 0.1;
        rear_foot.append_mesh(rlt_xform, MODEL_SCALE, color, vertices, indices);
    }

    // 12-segment undulating tail (ModelDragon lines 181-201).
    let mut tail_pitch = 0.0_f32;
    let mut tx = 0.0_f32;
    let mut ty = 10.0_f32;
    let mut tz = 60.0_f32;
    for i in 0..12 {
        tail_pitch += crate::box_mesh::fast_sin_f32(i as f32 * 0.45 + wing_phase) * 0.05;
        let tail_ry = PI + crate::box_mesh::fast_cos_f32(i as f32 * 0.35 + wing_phase) * 0.08;
        let mut tail_box = box256x256(192, 104, [-5.0, -5.0, -5.0], [10, 10, 10], 0.0, [tx, ty, tz]);
        let mut tail_scale = box256x256(48, 0, [-1.0, -9.0, -3.0], [2, 4, 6], 0.0, [tx, ty, tz]);
        tail_box.rotate_x = tail_pitch;
        tail_box.rotate_y = tail_ry;
        tail_scale.rotate_x = tail_pitch;
        tail_scale.rotate_y = tail_ry;
        append_parts(&[tail_box, tail_scale], base, color, vertices, indices);

        let (tp_s, tp_c) = crate::box_mesh::fast_sin_cos_f32(tail_pitch);
        let (tr_s, tr_c) = crate::box_mesh::fast_sin_cos_f32(tail_ry);
        ty += tp_s * 10.0;
        tz -= tr_c * tp_c * 10.0;
        tx -= tr_s * tp_c * 10.0;
    }
}

// ============================================================================
// 2. World Object Models (S0EPacketSpawnObject)
// ============================================================================

/// Vanilla 1.8.9 `ModelBoat` 5-plank hull (`64x32`, `RenderBoat.java:19-41`) with exact hit-rocking
/// (`time_since_hit`, `damage_taken`, `forward_direction`) and no invented idle sine bobbing.
pub fn build_boat_mesh_with_hit(
    world_pos: [f32; 3],
    yaw_deg: f32,
    time_since_hit: f32,
    damage_taken: f32,
    forward_direction: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut base = Mat4::from_translation(Vec3::new(
        world_pos[0],
        world_pos[1] + 0.25,
        world_pos[2],
    )) * crate::box_mesh::fast_rot_y((180.0 - yaw_deg).to_radians());

    // Exact RenderBoat.java:24-30 hit rocking:
    // if (f > 0) rotate(sin(f) * f * f1 / 10.0 * forwardDirection, 1, 0, 0)
    if time_since_hit > 0.0 {
        let dmg = damage_taken.max(0.0);
        let rock_deg =
            crate::box_mesh::fast_sin_f32(time_since_hit) * time_since_hit * dmg / 10.0
                * forward_direction;
        base *= crate::box_mesh::fast_rot_x(rock_deg.to_radians());
    }

    base *= Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));

    // ModelBoat.java: var1=24, var2=6, var3=20, var4=4.
    let mut bottom = box64x32(0, 8, [-12.0, -8.0, -3.0], [24, 16, 4], 0.0, [0.0, 4.0, 0.0]);
    bottom.rotate_x = FRAC_PI_2;

    let mut side_left = box64x32(0, 0, [-10.0, -7.0, -1.0], [20, 6, 2], 0.0, [-11.0, 4.0, 0.0]);
    side_left.rotate_y = 3.0 * FRAC_PI_2;

    let mut side_right = box64x32(0, 0, [-10.0, -7.0, -1.0], [20, 6, 2], 0.0, [11.0, 4.0, 0.0]);
    side_right.rotate_y = FRAC_PI_2;

    let mut side_front = box64x32(0, 0, [-10.0, -7.0, -1.0], [20, 6, 2], 0.0, [0.0, 4.0, -9.0]);
    side_front.rotate_y = PI;

    let side_back = box64x32(0, 0, [-10.0, -7.0, -1.0], [20, 6, 2], 0.0, [0.0, 4.0, 9.0]);

    append_parts(
        &[bottom, side_left, side_right, side_front, side_back],
        base,
        DEFAULT_COLOR,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelBoat` 5-plank hull (`64x32`, `RenderBoat.doRender` transform, no idle bob).
fn build_boat_mesh(
    world_pos: [f32; 3],
    yaw_deg: f32,
    _age_ticks: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_boat_mesh_with_hit(world_pos, yaw_deg, 0.0, 0.0, 1.0, vertices, indices);
}

/// Dropped item (`S0E` type `2`): rotating, bobbing 0.25-block cube.
fn build_dropped_item_mesh(
    world_pos: [f32; 3],
    age_ticks: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    // RenderEntityItem: gentle vertical sine bob + continuous Y-axis spin.
    let bob_y = crate::box_mesh::fast_sin_f32(age_ticks * 0.1) * 0.1 + 0.1;
    let spin_rad = age_ticks * 0.05;
    let base = Mat4::from_translation(Vec3::new(
        world_pos[0],
        world_pos[1] + 0.125 + bob_y,
        world_pos[2],
    )) * crate::box_mesh::fast_rot_y(spin_rad)
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));

    // 4x4x4 model pixels * (1/16) = 0.25-block cube.
    let cube = box_sized(16.0, 16.0, 0, 0, [-2.0, -2.0, -2.0], [4, 4, 4], 0.0, [0.0; 3]);
    cube.append_mesh(base, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
}

/// Vanilla 1.8.9 `ModelMinecart` 6-box tub (`64x32`, `RenderMinecart.doRender` transform)
/// with exact hit-wobble (`shaking_power`, `damage_taken`, `shaking_direction`, `RenderMinecart.java:63-71`)
/// and exact 3D inner floor cuboid `sideModels[5]` (`18×14×1` px, UV `(44, 10)`).
#[allow(clippy::too_many_arguments)]
pub fn build_minecart_mesh_with_hit(
    world_pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    shaking_power: f32,
    damage_taken: f32,
    shaking_direction: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut base = Mat4::from_translation(Vec3::new(world_pos[0], world_pos[1] + 0.375, world_pos[2]))
        * crate::box_mesh::fast_rot_y((180.0 - yaw_deg).to_radians())
        * crate::box_mesh::fast_rot_z((-pitch_deg).to_radians());

    // Exact `RenderMinecart.java:63-71`:
    // if (rollingAmplitude > 0) rotate(sin(f) * f * dmg / 10.0 * rollingDirection, 1, 0, 0)
    if shaking_power > 0.0 {
        let dmg = damage_taken.max(0.0);
        let rock_deg =
            crate::box_mesh::fast_sin_f32(shaking_power) * shaking_power * dmg / 10.0
                * shaking_direction;
        base *= crate::box_mesh::fast_rot_x(rock_deg.to_radians());
    }

    base *= Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));

    // ModelMinecart.java: var1=20, var2=8, var3=16, var4=4 (5 outer tub panels + 3D inner floor sideModels[5]).
    let mut bottom = box64x32(0, 10, [-10.0, -8.0, -1.0], [20, 16, 2], 0.0, [0.0, 4.0, 0.0]);
    bottom.rotate_x = FRAC_PI_2;

    let mut side_left = box64x32(0, 0, [-8.0, -9.0, -1.0], [16, 8, 2], 0.0, [-9.0, 4.0, 0.0]);
    side_left.rotate_y = 3.0 * FRAC_PI_2;

    let mut side_right = box64x32(0, 0, [-8.0, -9.0, -1.0], [16, 8, 2], 0.0, [9.0, 4.0, 0.0]);
    side_right.rotate_y = FRAC_PI_2;

    let mut side_front = box64x32(0, 0, [-8.0, -9.0, -1.0], [16, 8, 2], 0.0, [0.0, 4.0, -7.0]);
    side_front.rotate_y = PI;

    let side_back = box64x32(0, 0, [-8.0, -9.0, -1.0], [16, 8, 2], 0.0, [0.0, 4.0, 7.0]);

    // Exact `ModelMinecart.java:21-35` `sideModels[5]` 3D floor box (`18×14×1` at `[-9, -7, -1]`,
    // pivot `[0, 4.0 - (-0.1), 0] = [0, 4.1, 0]` per `RenderMinecart.java:88` `var4 = -0.1F`,
    // rotated `-PI/2` around X so `z ∈ [-1, 0]` maps to `dY ∈ [-1, 0]` -> `Y ∈ [3.1, 4.1]` cleanly
    // inside the tub above the outer floor at `Y = 5.0`, invisible from underneath).
    let mut inner_floor = box64x32(44, 10, [-9.0, -7.0, -1.0], [18, 14, 1], 0.0, [0.0, 4.1, 0.0]);
    inner_floor.rotate_x = -FRAC_PI_2;

    append_parts(
        &[bottom, side_left, side_right, side_front, side_back, inner_floor],
        base,
        DEFAULT_COLOR,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelMinecart` 6-box tub (`64x32`, `RenderMinecart.doRender` transform),
/// restoring exact 3D inner floor cuboid `sideModels[5]` (`18×14×1` px, UV `(44, 10)`).
fn build_minecart_mesh(
    world_pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_minecart_mesh_with_hit(
        world_pos,
        yaw_deg,
        pitch_deg,
        0.0,
        0.0,
        1.0,
        vertices,
        indices,
    );
}

/// Builds and appends the carried display block inside a Minecart (`RenderMinecart.java:73-85`:
/// Chest `54`, Furnace `61`/`62`, TNT `46`, Hopper `154`, Spawner `52`, Command Block `137`).
///
/// Uses exact `RenderMinecart.java:73-85` matrix:
/// `T(world_pos + [0, 0.375, 0]) * Ry(180 - yaw) * Rz(-pitch) * S(0.75) * T(0, (display_offset_px - 8) / 16.0, 0) * Ry(90°)`.
/// For Chest (`54`), emits real `ModelChest` geometry (`build_held_chest_mesh`, `chest/normal.png`);
/// for other blocks, emits the block mesh (`append_held_block_for_item_id`, `BlockAtlas`).
/// Computes the exact vanilla 1.8.9 TNT Minecart pre-detonation swell scale
/// (`RenderTntMinecart.java:18-25`): `1.0 + clamp(1.0 - (fuse - partial + 1.0) / 10.0, 0.0, 1.0)^4 * 0.3`
/// during the final 10 fuse ticks, or `1.0` otherwise.
#[inline]
#[must_use]
pub fn tnt_minecart_swell_scale(fuse_ticks: i32, partial_ticks: f32) -> f32 {
    if fuse_ticks > -1 {
        let rem = fuse_ticks as f32 - partial_ticks + 1.0;
        if rem < 10.0 {
            let t = (1.0 - rem / 10.0).clamp(0.0, 1.0);
            let t2 = t * t;
            return 1.0 + t2 * t2 * 0.3;
        }
    }
    1.0
}

#[inline]
fn minecart_display_block_matrix(
    world_pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    display_offset_px: i32,
    extra_scale: f32,
) -> Mat4 {
    Mat4::from_translation(Vec3::new(
        world_pos[0],
        world_pos[1] + 0.375,
        world_pos[2],
    )) * crate::box_mesh::fast_rot_y((180.0 - yaw_deg).to_radians())
        * crate::box_mesh::fast_rot_z((-pitch_deg).to_radians())
        * Mat4::from_scale(Vec3::splat(0.75))
        * Mat4::from_translation(Vec3::new(
            0.0,
            (display_offset_px - 8) as f32 / 16.0 + 0.5,
            0.0,
        ))
        * crate::box_mesh::fast_rot_y(FRAC_PI_2)
        * Mat4::from_scale(Vec3::splat(extra_scale))
}

/// Builds the display block carried inside a minecart (`RenderMinecart.func_180560_a`),
/// applying an `extra_scale` (e.g. `1.0` normally or [`tnt_minecart_swell_scale`] for
/// `RenderTntMinecart.java:18-25`).
#[allow(clippy::too_many_arguments)]
pub fn build_minecart_display_block_mesh_scaled(
    world_pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    display_block_id: i16,
    display_offset_px: i32,
    extra_scale: f32,
    block_uvs: &HeldBlockFaceUvs,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    if display_block_id <= 0 {
        return;
    }
    let scale = if extra_scale.is_finite() && extra_scale > 0.0 {
        extra_scale
    } else {
        1.0
    };
    let display_mat = minecart_display_block_matrix(
        world_pos,
        yaw_deg,
        pitch_deg,
        display_offset_px,
        scale,
    );

    if display_block_id == 54 {
        build_held_chest_mesh(display_mat, vertices, indices);
    } else {
        append_held_block_for_item_id(
            display_block_id,
            display_mat,
            block_uvs,
            DEFAULT_COLOR,
            None,
            [1.0, 1.0, 1.0],
            vertices,
            indices,
        );
    }
}

/// Builds the rotating miniature mob inside a Spawner Minecart's spawner cage
/// (`RenderMinecartMobSpawner.java:13-18` + `TileEntityMobSpawnerRenderer.renderMob`).
///
/// Transforms the miniature mob (`0.4375×` scale inside `0.75×` minecart display space) along the
/// cart's rail yaw/pitch so it sits centered inside the mob spawner block (`52`).
#[allow(clippy::too_many_arguments)]
pub fn build_minecart_spawner_mini_mob_mesh(
    world_pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    display_offset_px: i32,
    mob_type: u8,
    mob_rotation: f32,
    age_in_ticks: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> crate::mobs::MobTextureKey {
    let start_vert = vertices.len();
    let tex_key = crate::mob_layers::build_spawner_mini_mob_mesh(
        [-0.5, -0.5, -0.5],
        mob_type,
        mob_rotation,
        age_in_ticks,
        vertices,
        indices,
    );
    let display_mat = minecart_display_block_matrix(
        world_pos,
        yaw_deg,
        pitch_deg,
        display_offset_px,
        1.0,
    );
    for v in &mut vertices[start_vert..] {
        v.pos = display_mat.transform_point3(Vec3::from(v.pos)).to_array();
        v.normal = display_mat
            .transform_vector3(Vec3::from(v.normal))
            .normalize_or_zero()
            .to_array();
    }
    tex_key
}

/// Exact vanilla 1.8.9 Primed TNT (`S0E` type `50`, `RenderTNTPrimed.java:25-66`):
/// 1-block cube textured from the vanilla BlockAtlas (`tnt_top` on `+Y`, `tnt_bottom` on `-Y`,
/// `tnt_side` on all 4 sides) with pure white `[1.0, 1.0, 1.0, 1.0]` vertex colors (never red-tinted),
/// pre-detonation swell during the final 10 fuse ticks, and returning the vanilla white-flash overlay
/// weight (`1.0` when `(fuse / 5) % 2 == 0`, `0.0` otherwise) for `LitEntityBatch::with_overlay_color`.
///
/// Uses local fuse `age_ticks` in `0.0..=80.0` (wrapping values above `80.0` modulo `80.0` so
/// passing a large global world tick still cycles properly instead of sticking at max swell).
pub fn build_primed_tnt_block_mesh(
    world_pos: [f32; 3],
    age_ticks: f32,
    uv_top: [f32; 4],
    uv_side: [f32; 4],
    uv_bot: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> f32 {
    let local_age = if age_ticks <= 0.0 {
        0.0
    } else if age_ticks <= 80.0 {
        age_ticks
    } else {
        age_ticks.rem_euclid(80.0)
    };
    // Exact `RenderTNTPrimed.java:32-54`: 80-tick fuse, swells when `fuse - partialTicks + 1 < 10`,
    // flashes solid white when `(fuse / 5) % 2 == 0`.
    let fuse_i = (80 - local_age.floor() as i32).clamp(0, 80);
    let fuse_eff = (80.0 - local_age + 1.0).max(0.0);
    let flash_alpha = if (fuse_i / 5) % 2 == 0 { 1.0 } else { 0.0 };

    let swell = if fuse_eff < 10.0 {
        let t = (1.0 - fuse_eff / 10.0).clamp(0.0, 1.0);
        let t2 = t * t;
        1.0 + t2 * t2 * 0.3
    } else {
        1.0
    };

    let h = 0.5 * swell;
    let cx = world_pos[0];
    let cy = world_pos[1] + 0.5;
    let cz = world_pos[2];
    let (x0, x1) = (cx - h, cx + h);
    let (y0, y1) = (cy - h, cy + h);
    let (z0, z1) = (cz - h, cz + h);

    let [tu0, tv0, tu1, tv1] = uv_top;
    let [su0, sv0, su1, sv1] = uv_side;
    let [bu0, bv0, bu1, bv1] = uv_bot;
    let color = DEFAULT_COLOR;

    vertices.reserve(24);
    indices.reserve(36);
    // +Y Top (`tnt_top`)
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x0, y1, z1),
        Vec3::new(x1, y1, z1),
        Vec3::new(x1, y1, z0),
        Vec3::new(x0, y1, z0),
        [tu0, tv1],
        [tu1, tv1],
        [tu1, tv0],
        [tu0, tv0],
        color,
        vertices,
        indices,
    );
    // -Y Bottom (`tnt_bottom`)
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x0, y0, z0),
        Vec3::new(x1, y0, z0),
        Vec3::new(x1, y0, z1),
        Vec3::new(x0, y0, z1),
        [bu0, bv1],
        [bu1, bv1],
        [bu1, bv0],
        [bu0, bv0],
        color,
        vertices,
        indices,
    );
    // +Z South (`tnt_side`)
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x0, y0, z1),
        Vec3::new(x1, y0, z1),
        Vec3::new(x1, y1, z1),
        Vec3::new(x0, y1, z1),
        [su0, sv1],
        [su1, sv1],
        [su1, sv0],
        [su0, sv0],
        color,
        vertices,
        indices,
    );
    // -Z North (`tnt_side`)
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x1, y0, z0),
        Vec3::new(x0, y0, z0),
        Vec3::new(x0, y1, z0),
        Vec3::new(x1, y1, z0),
        [su0, sv1],
        [su1, sv1],
        [su1, sv0],
        [su0, sv0],
        color,
        vertices,
        indices,
    );
    // +X East (`tnt_side`)
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x1, y0, z1),
        Vec3::new(x1, y0, z0),
        Vec3::new(x1, y1, z0),
        Vec3::new(x1, y1, z1),
        [su0, sv1],
        [su1, sv1],
        [su1, sv0],
        [su0, sv0],
        color,
        vertices,
        indices,
    );
    // -X West (`tnt_side`)
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x0, y0, z0),
        Vec3::new(x0, y0, z1),
        Vec3::new(x0, y1, z1),
        Vec3::new(x0, y1, z0),
        [su0, sv1],
        [su1, sv1],
        [su1, sv0],
        [su0, sv0],
        color,
        vertices,
        indices,
    );

    flash_alpha
}

/// Legacy single-tile wrapper for `build_object_mesh(50, ...)`, forwarding to
/// [`build_primed_tnt_block_mesh`] with full `[0..1]^2` UVs and pure white vertex color.
fn build_primed_tnt_mesh(
    world_pos: [f32; 3],
    age_ticks: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let full = [0.0, 0.0, 1.0, 1.0];
    let _ = build_primed_tnt_block_mesh(
        world_pos,
        age_ticks,
        full,
        full,
        full,
        vertices,
        indices,
    );
}

/// Arrow (`S0E` type `60`): crossed feathered dart from `RenderArrow.doRender`, oriented by `yaw_deg` & `pitch_deg`.
fn build_arrow_mesh(
    world_pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_arrow_mesh_with_shake(world_pos, yaw_deg, pitch_deg, 0.0, vertices, indices);
}

/// Arrow (`S0E` type `60`) with exact vanilla `RenderArrow.java:39-43` impact twang/shake rotation
/// (`-sin(shake * 3.0) * shake` degrees around local Z when `shake = arrowShake - partialTicks > 0`).
pub fn build_arrow_mesh_with_shake(
    world_pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    arrow_shake: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    const ARROW_SCALE: f32 = 0.05625;
    let shake_deg = if arrow_shake.is_finite() && arrow_shake > 0.0 {
        -crate::box_mesh::fast_sin_f32(arrow_shake * 3.0) * arrow_shake
    } else {
        0.0
    };
    let base = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((yaw_deg - 90.0).to_radians())
        * crate::box_mesh::fast_rot_z((pitch_deg + shake_deg).to_radians())
        * crate::box_mesh::fast_rot_x(FRAC_PI_4)
        * Mat4::from_scale(Vec3::splat(ARROW_SCALE))
        * Mat4::from_translation(Vec3::new(-4.0, 0.0, 0.0));

    // Exact RenderArrow UV coordinates on textures/entity/arrow.png (32x32).
    let (u0, u1) = (0.0_f32, 0.5_f32);
    let (v0, v1) = (0.0_f32, 5.0 / 32.0);
    let (fu0, fu1) = (0.0_f32, 5.0 / 32.0);
    let (fv0, fv1) = (5.0 / 32.0, 10.0 / 32.0);

    // Back fletching cross-cap (both sides so visible from front and back).
    append_quad(
        base,
        Vec3::new(-7.0, -2.0, -2.0),
        Vec3::new(-7.0, -2.0, 2.0),
        Vec3::new(-7.0, 2.0, 2.0),
        Vec3::new(-7.0, 2.0, -2.0),
        [fu0, fv0],
        [fu1, fv0],
        [fu1, fv1],
        [fu0, fv1],
        DEFAULT_COLOR,
        vertices,
        indices,
    );
    append_quad(
        base,
        Vec3::new(-7.0, 2.0, -2.0),
        Vec3::new(-7.0, 2.0, 2.0),
        Vec3::new(-7.0, -2.0, 2.0),
        Vec3::new(-7.0, -2.0, -2.0),
        [fu0, fv0],
        [fu1, fv0],
        [fu1, fv1],
        [fu0, fv1],
        DEFAULT_COLOR,
        vertices,
        indices,
    );

    // Four 90-degree rotated longitudinal shaft/vane planes (crossed double-sided dart).
    for i in 0..4 {
        let vane_mat = base * crate::box_mesh::fast_rot_x(((i + 1) as f32) * FRAC_PI_2);
        append_quad(
            vane_mat,
            Vec3::new(-8.0, -2.0, 0.0),
            Vec3::new(8.0, -2.0, 0.0),
            Vec3::new(8.0, 2.0, 0.0),
            Vec3::new(-8.0, 2.0, 0.0),
            [u0, v0],
            [u1, v0],
            [u1, v1],
            [u0, v1],
            DEFAULT_COLOR,
            vertices,
            indices,
        );
    }
}

/// Vanilla 1.8.9 `RenderWitherSkull` + `ModelSkeletonHead(0, 35, 64, 64)` (`S0E` type `66`).
///
/// Exact 1-to-1 port of `RenderWitherSkull.java:33-47` and `ModelSkeletonHead.java:8-31`:
/// - `8×8×8` head box at `[-4, -8, -4]` with UV `(0, 35)` on `64×64` `wither.png` /
///   `wither_invulnerable.png`.
/// - `T(world_pos) * S(-1, -1, 1)` (positive determinant `+1`, outward CCW winding).
/// - `rotateAngleY = yaw_deg.to_radians()`, `rotateAngleX = pitch_deg.to_radians()`.
pub fn build_wither_skull_mesh(
    world_pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = Mat4::from_translation(Vec3::from(world_pos))
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
    let mut skull = box64x64(0, 35, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0, 0.0, 0.0]);
    skull.rotate_y = yaw_deg.to_radians();
    skull.rotate_x = pitch_deg.to_radians();
    skull.append_mesh(base, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
}

/// Vanilla 1.8.9 `RenderLeashKnot` + `ModelLeashKnot(0, 0, 32, 32)` (`S0E` type `77`).
///
/// Exact 1-to-1 port of `RenderLeashKnot.java:16-28` and `ModelLeashKnot.java:8-18`:
/// `6×8×6` cuboid at `[-3, -6, -3]` on `32×32` `textures/entity/lead_knot.png`.
fn build_leash_knot_object_mesh(
    world_pos: [f32; 3],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = Mat4::from_translation(Vec3::from(world_pos))
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
    let knot = box_sized(32.0, 32.0, 0, 0, [-3.0, -6.0, -3.0], [6, 8, 6], 0.0, [0.0; 3]);
    knot.append_mesh(base, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
}

/// Appends a camera-facing billboarded item sprite quad matching `RenderSnowball.doRender`
/// (`scale = 0.5`) or `RenderFireball.doRender` (`scale = 2.0` / `0.5`).
///
/// Emits 4 vertices and 6 CCW indices facing the camera (`normal = right x up`) with atlas UV
/// rectangle `uv = [u0, v0, u1, v1]`.
#[allow(clippy::too_many_arguments)]
pub fn build_throwable_sprite_mesh(
    pos: [f32; 3],
    cam_right: [f32; 3],
    cam_up: [f32; 3],
    uv: [f32; 4],
    color: [f32; 4],
    scale: f32,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let right = Vec3::from(cam_right).normalize_or(Vec3::X);
    let up = Vec3::from(cam_up).normalize_or(Vec3::Y);
    let center = Vec3::from(pos);
    let half = 0.5 * scale.max(0.0);
    let [u0, v0, u1, v1] = uv;

    let p0 = center - right * half - up * half;
    let p1 = center + right * half - up * half;
    let p2 = center + right * half + up * half;
    let p3 = center - right * half + up * half;

    append_quad(
        Mat4::IDENTITY,
        p0,
        p1,
        p2,
        p3,
        [u0, v1],
        [u1, v1],
        [u1, v0],
        [u0, v0],
        color,
        verts,
        indices,
    );
}

/// Exact 1-to-1 port of `RenderSnowball.doRender` (`61, 62, 65, 72, 73, 75, 76`),
/// `RenderFireball.doRender` (`63` scale `2.0`, `64` scale `0.5`, vertical bounds `[-0.25..0.75]`),
/// and `RenderFish.doRender` (`90` bobber, scale `0.5`).
///
/// Emits a camera-facing CCW quad oriented by `(cam_right, cam_up)` using the supplied atlas UV
/// rectangle `uv = [u0, v0, u1, v1]` and vertex `color`. Returns `true` if `obj_type` is a
/// billboarded `S0E` object, or `false` without mutating buffers otherwise.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn build_object_billboard_mesh(
    obj_type: i8,
    pos: [f32; 3],
    cam_right: [f32; 3],
    cam_up: [f32; 3],
    uv: [f32; 4],
    color: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> bool {
    match obj_type {
        // RenderFireball.java:27, 41-44: quad spans x in [-0.5..0.5], y in [-0.25..0.75], scaled by 2.0 (63) or 0.5 (64).
        63 | 64 => {
            let scale = if obj_type == 63 {
                LARGE_FIREBALL_SCALE
            } else {
                SMALL_FIREBALL_SCALE
            };
            let right = Vec3::from(cam_right).normalize_or(Vec3::X);
            let up = Vec3::from(cam_up).normalize_or(Vec3::Y);
            let center = Vec3::from(pos);
            let hw = 0.5 * scale;
            let y_bot = -0.25 * scale;
            let y_top = 0.75 * scale;
            let [u0, v0, u1, v1] = uv;

            let p0 = center - right * hw + up * y_bot;
            let p1 = center + right * hw + up * y_bot;
            let p2 = center + right * hw + up * y_top;
            let p3 = center - right * hw + up * y_top;

            append_quad(
                Mat4::IDENTITY,
                p0,
                p1,
                p2,
                p3,
                [u0, v1],
                [u1, v1],
                [u1, v0],
                [u0, v0],
                color,
                verts,
                indices,
            );
            true
        }
        // RenderSnowball.java:26 / RenderPotion: scale 0.5 camera-facing sprite (includes Eye of Ender 72 & Fireworks 76!).
        61 | 62 | 65 | 72 | 73 | 75 | 76 => {
            build_throwable_sprite_mesh(
                pos,
                cam_right,
                cam_up,
                uv,
                color,
                THROWABLE_SPRITE_SCALE,
                verts,
                indices,
            );
            true
        }
        // RenderFish.java:24, 40-43: scale 0.5 camera-facing bobber billboard from particles.png.
        90 => {
            build_throwable_sprite_mesh(
                pos,
                cam_right,
                cam_up,
                uv,
                color,
                FISH_HOOK_SCALE,
                verts,
                indices,
            );
            true
        }
        _ => false,
    }
}

/// Exact 1-to-1 port of `RenderFish.doRender` lines 21-46: camera-facing `0.5`-scale fishing bobber
/// quad mapped to [`FISH_HOOK_PARTICLE_UV`] (`[0.0625, 0.125, 0.125, 0.1875]`) inside
/// `textures/particle/particles.png`.
pub fn build_fishing_hook_billboard_mesh(
    pos: [f32; 3],
    cam_right: [f32; 3],
    cam_up: [f32; 3],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_throwable_sprite_mesh(
        pos,
        cam_right,
        cam_up,
        FISH_HOOK_PARTICLE_UV,
        DEFAULT_COLOR,
        FISH_HOOK_SCALE,
        verts,
        indices,
    );
}

/// Exact vanilla 1.8.9 `Vec3.rotatePitch` (`Vec3.java:126-133`).
#[inline]
fn mc_vec3_rotate_pitch(v: [f64; 3], rad: f64) -> [f64; 3] {
    let (s, c) = rad.sin_cos();
    [v[0], v[1] * c + v[2] * s, v[2] * c - v[1] * s]
}

/// Exact vanilla 1.8.9 `Vec3.rotateYaw` (`Vec3.java:135-142`).
#[inline]
fn mc_vec3_rotate_yaw(v: [f64; 3], rad: f64) -> [f64; 3] {
    let (s, c) = rad.sin_cos();
    [v[0] * c + v[2] * s, v[1], v[2] * c - v[0] * s]
}

/// Exact vanilla 1.8.9 1st-person fishing rod tip anchor (`RenderFish.java:48-58`):
/// starts from `Vec3(-0.36, 0.03, 0.35)`, rotates by `-pitch` then `-yaw`, applies cast swing
/// `f = sin(sqrt(swing_progress) * PI)` (`rotateYaw(f * 0.5)` then `rotatePitch(-f * 0.7)`),
/// and offsets from the angler's eye (`eye_height` = `1.62` standing, `1.54` sneaking).
#[inline]
#[must_use]
pub fn compute_fishing_rod_tip_first_person(
    angler_pos: [f64; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    swing_progress: f32,
    eye_height: f64,
) -> [f32; 3] {
    let swing = swing_progress.clamp(0.0, 1.0);
    let f10 = (swing.sqrt() * PI).sin() as f64;
    let mut v = [-0.36_f64, 0.03_f64, 0.35_f64];
    v = mc_vec3_rotate_pitch(v, -(pitch_deg as f64).to_radians());
    v = mc_vec3_rotate_yaw(v, -(yaw_deg as f64).to_radians());
    v = mc_vec3_rotate_yaw(v, f10 * 0.5);
    v = mc_vec3_rotate_pitch(v, -f10 * 0.7);
    [
        (angler_pos[0] + v[0]) as f32,
        (angler_pos[1] + eye_height + v[1]) as f32,
        (angler_pos[2] + v[2]) as f32,
    ]
}

/// Exact vanilla 1.8.9 3rd-person / remote angler fishing rod tip anchor (`RenderFish.java:59-69`):
/// anchors to the `render_yaw_offset`-rotated right hand (`x - cos*0.35 - sin*0.8`,
/// `y + eye_height - 0.45 + (if sneaking { -0.1875 } else { 0.0 })`, `z - sin*0.35 + cos*0.8`).
#[inline]
#[must_use]
pub fn compute_fishing_rod_tip_third_person(
    angler_pos: [f64; 3],
    body_yaw_deg: f32,
    eye_height: f64,
    sneaking: bool,
) -> [f32; 3] {
    let rad = (body_yaw_deg as f64).to_radians();
    let (s, c) = rad.sin_cos();
    let sneak_y = if sneaking { -0.1875 } else { 0.0 };
    [
        (angler_pos[0] - c * 0.35 - s * 0.8) as f32,
        (angler_pos[1] + eye_height - 0.45 + sneak_y) as f32,
        (angler_pos[2] - s * 0.35 + c * 0.8) as f32,
    ]
}

/// Exact 1-to-1 port of `RenderFish.doRender` lines 71-87: 16-segment black parabolic fishing line
/// connecting `bobber_pos` (lifted `+0.25` Y) to `rod_tip` via
/// `p(t) = (bobber.x + dx * t, bobber.y + 0.25 + dy * (t*t + t) * 0.5, bobber.z + dz * t)`.
///
/// Emits 16 camera-facing thin black ribbon segments (`64` vertices, `96` indices) for triangle
/// pipelines, or nothing if `rod_tip` and `bobber_pos` are coincident or non-finite.
pub fn build_fishing_line_mesh(
    rod_tip: [f32; 3],
    bobber_pos: [f32; 3],
    cam_pos: [f32; 3],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    const SEGMENTS: usize = 16;
    const HALF_WIDTH: f32 = 0.008;
    const LINE_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    let start = Vec3::new(bobber_pos[0], bobber_pos[1] + 0.25, bobber_pos[2]);
    let end = Vec3::from(rod_tip);
    let cam = Vec3::from(cam_pos);
    if !start.is_finite() || !end.is_finite() || !cam.is_finite() {
        return;
    }
    let d = end - start;
    if d.length_squared() < 1e-8 {
        return;
    }

    let eval = |t: f32| -> Vec3 {
        Vec3::new(
            start.x + d.x * t,
            start.y + d.y * (t * t + t) * 0.5,
            start.z + d.z * t,
        )
    };

    verts.reserve(SEGMENTS * 4);
    indices.reserve(SEGMENTS * 6);
    for i in 0..SEGMENTS {
        let t0 = i as f32 / SEGMENTS as f32;
        let t1 = (i + 1) as f32 / SEGMENTS as f32;
        let p0 = eval(t0);
        let p1 = eval(t1);
        let seg = p1 - p0;
        let to_cam = cam - (p0 + p1) * 0.5;
        let half_w = HALF_WIDTH.max((to_cam.length() * 0.0018).min(0.04));
        let side = seg.cross(to_cam).normalize_or(Vec3::X) * half_w;

        append_quad(
            Mat4::IDENTITY,
            p0 - side,
            p0 + side,
            p1 + side,
            p1 - side,
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
            LINE_COLOR,
            verts,
            indices,
        );
    }
}

/// Compact double-sided sprite quad fallback for thrown `S0E` projectiles when camera basis
/// vectors are unavailable (`Snowball`, `Egg`, `Fireball`, `SmallFireball`, `EnderPearl`,
/// `EnderEye`, `Potion`, `ExpBottle`, `FireworkRocket`). Uses exact vanilla `RenderSnowball`
/// (`0.5` -> `half = 0.25`) and `RenderFireball` (`2.0` -> `half = 1.0`, `0.5` -> `half = 0.25`)
/// sizes.
fn build_projectile_quad_mesh(
    obj_type: u8,
    world_pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (half, color) = match obj_type {
        OBJ_ID_SNOWBALL => (0.25, [0.95, 0.98, 1.0, 1.0]),
        OBJ_ID_EGG => (0.25, [0.95, 0.90, 0.75, 1.0]),
        OBJ_ID_FIREBALL => (1.0, [1.0, 0.55, 0.15, 1.0]),
        OBJ_ID_SMALL_FIREBALL => (0.25, [1.0, 0.48, 0.12, 1.0]),
        OBJ_ID_ENDER_PEARL => (0.25, [0.15, 0.65, 0.55, 1.0]),
        OBJ_ID_ENDER_EYE => (0.25, [0.35, 0.85, 0.52, 1.0]),
        OBJ_ID_POTION => (0.25, [0.55, 0.35, 0.95, 1.0]),
        OBJ_ID_EXP_BOTTLE => (0.25, [0.65, 1.0, 0.35, 1.0]),
        OBJ_ID_FIREWORK_ROCKET => (0.25, [0.92, 0.26, 0.24, 1.0]),
        _ => (0.25, DEFAULT_COLOR),
    };

    let base = Mat4::from_translation(Vec3::new(world_pos[0], world_pos[1] + half, world_pos[2]))
        * crate::box_mesh::fast_rot_y((180.0 - yaw_deg).to_radians())
        * crate::box_mesh::fast_rot_x(pitch_deg.to_radians());

    // Front and back faces so the compact quad renders cleanly under backface culling.
    append_quad(
        base,
        Vec3::new(-half, -half, 0.0),
        Vec3::new(half, -half, 0.0),
        Vec3::new(half, half, 0.0),
        Vec3::new(-half, half, 0.0),
        [0.0, 1.0],
        [1.0, 1.0],
        [1.0, 0.0],
        [0.0, 0.0],
        color,
        vertices,
        indices,
    );
    append_quad(
        base,
        Vec3::new(half, -half, 0.0),
        Vec3::new(-half, -half, 0.0),
        Vec3::new(-half, half, 0.0),
        Vec3::new(half, half, 0.0),
        [1.0, 1.0],
        [0.0, 1.0],
        [0.0, 0.0],
        [1.0, 0.0],
        color,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelArmorStand` (`64x64`) applying full head/body/arm/leg Euler pose rotations
/// and metadata flags (`is_small`, `has_arms`, `no_base_plate`, `yaw_deg`).
#[cfg(test)]
fn build_armor_stand_mesh_posed(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    crate::map_and_banner::build_armor_stand_mesh(world_pos, pose, vertices, indices);
}

/// Vanilla 1.8.9 `ModelArmorStand` (`64x64`, wooden stick frame + stone base plate).
fn build_armor_stand_mesh(
    world_pos: [f32; 3],
    yaw_deg: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((180.0 - yaw_deg).to_radians())
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0));

    // Exact ModelArmorStand.java:32: bipedHead pivot is `[0, 1, 0]`.
    let head = box64x64(0, 0, [-1.0, -7.0, -1.0], [2, 7, 2], 0.0, [0.0, 1.0, 0.0]);
    let shoulders = box64x64(0, 26, [-6.0, 0.0, -1.5], [12, 3, 3], 0.0, [0.0, 0.0, 0.0]);
    let right_arm = box64x64(24, 0, [-2.0, -2.0, -1.0], [2, 12, 2], 0.0, [-5.0, 2.0, 0.0]);
    let left_arm =
        box64x64(32, 16, [0.0, -2.0, -1.0], [2, 12, 2], 0.0, [5.0, 2.0, 0.0]).with_mirror(true);
    let right_leg = box64x64(8, 0, [-1.0, 0.0, -1.0], [2, 11, 2], 0.0, [-1.9, 12.0, 0.0]);
    let left_leg =
        box64x64(40, 16, [-1.0, 0.0, -1.0], [2, 11, 2], 0.0, [1.9, 12.0, 0.0]).with_mirror(true);
    let right_side = box64x64(16, 0, [-3.0, 3.0, -1.0], [2, 7, 2], 0.0, [0.0, 0.0, 0.0]);
    let left_side = box64x64(48, 16, [1.0, 3.0, -1.0], [2, 7, 2], 0.0, [0.0, 0.0, 0.0]);
    let waist = box64x64(0, 48, [-4.0, 10.0, -1.0], [8, 2, 2], 0.0, [0.0, 0.0, 0.0]);
    let mut base_plate = box64x64(0, 32, [-6.0, 11.0, -6.0], [12, 1, 12], 0.0, [0.0, 12.0, 0.0]);
    base_plate.rotate_y = (-yaw_deg).to_radians();

    append_parts(
        &[
            head, shoulders, right_arm, left_arm, right_leg, left_leg, right_side, left_side,
            waist, base_plate,
        ],
        base,
        DEFAULT_COLOR,
        vertices,
        indices,
    );
}

/// Fishing hook (`S0E` type `90`, `RenderFish.java:18-68`): delegates to exact `particles.png`
/// cell `(1, 2)` (`[8..16, 16..24] / 128`) billboard (`build_fishing_hook_billboard_mesh`).
fn build_fishing_hook_mesh(
    world_pos: [f32; 3],
    _age_ticks: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_fishing_hook_billboard_mesh(world_pos, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], vertices, indices);
}

// ============================================================================
// 3. Additional Vanilla 1.8.9 Special Entity & Effect 3D Mesh Builders
// ============================================================================

/// Returns the Y-rotation in radians aligning local `+Z` with a horizontal facing index
/// (`0` = South `+Z`, `1` = West `-X`, `2` = North `-Z`, `3` = East `+X`).
#[inline]
fn horizontal_facing_yaw_rad(facing: u8) -> f32 {
    match facing % 4 {
        0 => 0.0,         // South (+Z)
        1 => -FRAC_PI_2,  // West (-X)
        2 => PI,          // North (-Z)
        _ => FRAC_PI_2,   // East (+X)
    }
}

/// Builds and appends a 3D vanilla 1.8.9 painting mesh (`RenderPainting`) at `pos` facing `facing`
/// (`0` South, `1` West, `2` North, `3` East) with size `width_blocks × height_blocks` and front
/// artwork UV rectangle `uv = [u0, v0, u1, v1]` inside `paintings_kristoffer_zetterstrand.png`.
///
/// The back face and 4 thin wooden frame edges (`1/16` block thick) map to the vanilla wood-backing
/// region `[0.75..1.0, 0.0..0.25]` (`192..256 × 0..64` px on the `256×256` painting atlas).
#[cfg(test)]
fn build_painting_mesh(
    pos: [f32; 3],
    facing: u8,
    width_blocks: f32,
    height_blocks: f32,
    uv: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let hw = (width_blocks.max(0.0625)) * 0.5;
    let hh = (height_blocks.max(0.0625)) * 0.5;
    let ht = MODEL_SCALE * 0.5; // 1/16 block total thickness

    let world_mat = Mat4::from_translation(Vec3::from(pos))
        * Mat4::from_rotation_y(horizontal_facing_yaw_rad(facing));

    let [u0, v0, u1, v1] = uv;
    // Exact `RenderPainting.java:44-47`: wooden backing tile is `[192..208, 0..16] / 256`.
    let (bu0, bv0, bu1, bv1) = (192.0 / 256.0, 0.0, 208.0 / 256.0, 16.0 / 256.0);

    verts.reserve(24);
    indices.reserve(36);

    // Front artwork face (+Z)
    append_quad(
        world_mat,
        Vec3::new(-hw, -hh, ht),
        Vec3::new(hw, -hh, ht),
        Vec3::new(hw, hh, ht),
        Vec3::new(-hw, hh, ht),
        [u0, v1],
        [u1, v1],
        [u1, v0],
        [u0, v0],
        DEFAULT_COLOR,
        verts,
        indices,
    );
    // Back wooden face (-Z)
    append_quad(
        world_mat,
        Vec3::new(hw, -hh, -ht),
        Vec3::new(-hw, -hh, -ht),
        Vec3::new(-hw, hh, -ht),
        Vec3::new(hw, hh, -ht),
        [bu0, bv1],
        [bu1, bv1],
        [bu1, bv0],
        [bu0, bv0],
        DEFAULT_COLOR,
        verts,
        indices,
    );
    // Top wooden edge (+Y)
    append_quad(
        world_mat,
        Vec3::new(-hw, hh, ht),
        Vec3::new(hw, hh, ht),
        Vec3::new(hw, hh, -ht),
        Vec3::new(-hw, hh, -ht),
        [bu0, bv0],
        [bu1, bv0],
        [bu1, bv0 + 1.0 / 256.0],
        [bu0, bv0 + 1.0 / 256.0],
        DEFAULT_COLOR,
        verts,
        indices,
    );
    // Bottom wooden edge (-Y)
    append_quad(
        world_mat,
        Vec3::new(-hw, -hh, -ht),
        Vec3::new(hw, -hh, -ht),
        Vec3::new(hw, -hh, ht),
        Vec3::new(-hw, -hh, ht),
        [bu0, bv0],
        [bu1, bv0],
        [bu1, bv0 + 1.0 / 256.0],
        [bu0, bv0 + 1.0 / 256.0],
        DEFAULT_COLOR,
        verts,
        indices,
    );
    // Right wooden edge (+X)
    append_quad(
        world_mat,
        Vec3::new(hw, -hh, ht),
        Vec3::new(hw, -hh, -ht),
        Vec3::new(hw, hh, -ht),
        Vec3::new(hw, hh, ht),
        [bu0, bv1],
        [bu0 + 1.0 / 256.0, bv1],
        [bu0 + 1.0 / 256.0, bv0],
        [bu0, bv0],
        DEFAULT_COLOR,
        verts,
        indices,
    );
    // Left wooden edge (-X)
    append_quad(
        world_mat,
        Vec3::new(-hw, -hh, -ht),
        Vec3::new(-hw, -hh, ht),
        Vec3::new(-hw, hh, ht),
        Vec3::new(-hw, hh, -ht),
        [bu0, bv1],
        [bu0 + 1.0 / 256.0, bv1],
        [bu0 + 1.0 / 256.0, bv0],
        [bu0, bv0],
        DEFAULT_COLOR,
        verts,
        indices,
    );
}

/// Builds and appends a 3D vanilla 1.8.9 painting mesh (`RenderPainting` + `EntityPainting.EnumArt`)
/// for any of the 26 vanilla motives (`"Kebab"` 1×1 through `"DonkeyKong"` 4×3) anchored at block
/// position `pos` facing horizontal `direction` (`0` South, `1` West, `2` North, `3` East),
/// with exact `paintings_kristoffer_zetterstrand.png` UV rects and `EntityHanging` wall-centered offset.
#[cfg(test)]
fn build_painting_mesh_for_motive(
    pos: [f32; 3],
    title: &str,
    direction: u8,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let art = crate::item_entities::PaintingArt::from_title_or_default(title);
    let facing = crate::item_entities::HangingFacing::from_horizontal_index(direction);
    crate::item_entities::build_painting_mesh(pos, facing, art, DEFAULT_COLOR, verts, indices);
}

/// Maps an experience orb value to its vanilla 1.8.9 `EntityXPOrb.getTextureByXP` sprite index (`0..=10`).
#[inline]
#[must_use]
pub const fn xp_orb_texture_index(xp_value: i16) -> u8 {
    if xp_value >= 2477 {
        10
    } else if xp_value >= 1237 {
        9
    } else if xp_value >= 617 {
        8
    } else if xp_value >= 307 {
        7
    } else if xp_value >= 149 {
        6
    } else if xp_value >= 73 {
        5
    } else if xp_value >= 37 {
        4
    } else if xp_value >= 17 {
        3
    } else if xp_value >= 7 {
        2
    } else if xp_value >= 3 {
        1
    } else {
        0
    }
}

/// Builds and appends a pulsing green-yellow Minecraft 1.8.9 Experience Orb billboard (`RenderXPOrb`)
/// oriented toward the camera via `cam_right` and `cam_up`.
///
/// Selects the exact `4×4` cell (`0..=10`) inside `textures/entity/experience_orb.png` based on
/// `xp_value` and pulses vertex RGB identically to `RenderXPOrb.doRender`.
pub fn build_xp_orb_mesh(
    pos: [f32; 3],
    cam_right: [f32; 3],
    cam_up: [f32; 3],
    xp_value: i16,
    age_ticks: f32,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let idx = xp_orb_texture_index(xp_value);
    let col = (idx % 4) as f32;
    let row = (idx / 4) as f32;
    let u0 = col * 0.25;
    let v0 = row * 0.25;
    let u1 = (col + 1.0) * 0.25;
    let v1 = (row + 1.0) * 0.25;

    // Exact RenderXPOrb.doRender pulsing green-yellow color curve.
    let f8 = age_ticks * 0.5;
    let r = ((crate::box_mesh::fast_sin_f32(f8) + 1.0) * 0.5).clamp(0.0, 1.0);
    let g = 1.0_f32;
    let b = ((crate::box_mesh::fast_sin_f32(f8 + 4.188_790_3) + 1.0) * 0.1).clamp(0.0, 1.0);
    let color = [r, g, b, 0.502];

    // Exact `RenderXPOrb.java:32-53`: scale(0.3), x in [-0.5, +0.5], y in [-0.25, +0.75] ->
    // centered at `posY + 0.075` with half-size `0.15`.
    let right = Vec3::from(cam_right).normalize_or(Vec3::X);
    let up = Vec3::from(cam_up).normalize_or(Vec3::Y);
    let base_pos = Vec3::from(pos);
    let scale = 0.3_f32;

    let p0 = base_pos + right * (-0.5 * scale) + up * (-0.25 * scale);
    let p1 = base_pos + right * (0.5 * scale) + up * (-0.25 * scale);
    let p2 = base_pos + right * (0.5 * scale) + up * (0.75 * scale);
    let p3 = base_pos + right * (-0.5 * scale) + up * (0.75 * scale);

    append_quad(
        Mat4::IDENTITY,
        p0,
        p1,
        p2,
        p3,
        [u0, v1],
        [u1, v1],
        [u1, v0],
        [u0, v0],
        color,
        verts,
        indices,
    );
}

/// Builds and appends an exact Minecraft 1.8.9 `RenderLightningBolt.doRender` (`RenderLightningBolt.java:16-107`)
/// lightning bolt rising 128 blocks (`8 × 16`) from `pos` with 4 concentric additive glow passes
/// (`0.1 + pass * 0.2`, color `[0.45, 0.45, 0.5, 0.3]`), main 8-segment tapered trunk (`nextInt(11) - 5`),
/// and 2 forked 3-segment side branches (`nextInt(31) - 15`) driven deterministically by `java.util.Random(seed)`.
pub fn build_lightning_bolt_mesh(
    pos: [f32; 3],
    seed: u64,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    use crate::armor_layers::JavaRandom;

    const SEGMENTS: usize = 8;
    const SEG_HEIGHT: f32 = 16.0;
    const BOLT_COLOR: [f32; 4] = [0.45, 0.45, 0.5, 0.3];

    // Exact RenderLightningBolt.java lines 23-34: compute trunk spine offsets bottom-up.
    let mut trunk_x = [0.0_f64; SEGMENTS];
    let mut trunk_z = [0.0_f64; SEGMENTS];
    let mut acc_x = 0.0_f64;
    let mut acc_z = 0.0_f64;
    let mut init_rng = JavaRandom::new(seed as i64);
    for seg in (0..SEGMENTS).rev() {
        trunk_x[seg] = acc_x;
        trunk_z[seg] = acc_z;
        acc_x += (init_rng.next_int(11) - 5) as f64;
        acc_z += (init_rng.next_int(11) - 5) as f64;
    }

    // 4 concentric passes × (8 trunk segments + 3 branch-1 segments + 3 branch-2 segments) = 56 segments.
    verts.reserve(4 * 14 * 16);
    indices.reserve(4 * 14 * 24);

    let cx = f64::from(pos[0]) + 0.5;
    let cy = f64::from(pos[1]);
    let cz = f64::from(pos[2]) + 0.5;

    for pass in 0..4usize {
        let mut rng = JavaRandom::new(seed as i64);
        let base_w = 0.1 + (pass as f64) * 0.2;

        for branch in 0..3usize {
            let start_seg = if branch > 0 { 7 - branch } else { 7 };
            let end_seg = if branch > 0 { start_seg - 2 } else { 0 };

            let mut cur_x = trunk_x[start_seg] - acc_x;
            let mut cur_z = trunk_z[start_seg] - acc_z;

            for seg in (end_seg..=start_seg).rev() {
                let top_x = cur_x;
                let top_z = cur_z;
                if branch == 0 {
                    cur_x += (rng.next_int(11) - 5) as f64;
                    cur_z += (rng.next_int(11) - 5) as f64;
                } else {
                    cur_x += (rng.next_int(31) - 15) as f64;
                    cur_z += (rng.next_int(31) - 15) as f64;
                }

                // Exact RenderLightningBolt.java lines 69-77: trunk tapers wider toward sky; branches stay uniform.
                let w_top = if branch == 0 {
                    base_w * ((seg as f64) * 0.1 + 1.0)
                } else {
                    base_w
                } as f32;
                let w_bot = if branch == 0 {
                    base_w * (((seg as i32 - 1) as f64) * 0.1 + 1.0)
                } else {
                    base_w
                } as f32;

                let x0 = (cx + cur_x) as f32;
                let z0 = (cz + cur_z) as f32;
                let y0 = (cy + (seg as f64) * f64::from(SEG_HEIGHT)) as f32;

                let x1 = (cx + top_x) as f32;
                let z1 = (cz + top_z) as f32;
                let y1 = (cy + ((seg + 1) as f64) * f64::from(SEG_HEIGHT)) as f32;

                // +Z face
                append_quad(
                    Mat4::IDENTITY,
                    Vec3::new(x0 - w_bot, y0, z0 + w_bot),
                    Vec3::new(x0 + w_bot, y0, z0 + w_bot),
                    Vec3::new(x1 + w_top, y1, z1 + w_top),
                    Vec3::new(x1 - w_top, y1, z1 + w_top),
                    [0.0, 1.0],
                    [1.0, 1.0],
                    [1.0, 0.0],
                    [0.0, 0.0],
                    BOLT_COLOR,
                    verts,
                    indices,
                );
                // -Z face
                append_quad(
                    Mat4::IDENTITY,
                    Vec3::new(x0 + w_bot, y0, z0 - w_bot),
                    Vec3::new(x0 - w_bot, y0, z0 - w_bot),
                    Vec3::new(x1 - w_top, y1, z1 - w_top),
                    Vec3::new(x1 + w_top, y1, z1 - w_top),
                    [0.0, 1.0],
                    [1.0, 1.0],
                    [1.0, 0.0],
                    [0.0, 0.0],
                    BOLT_COLOR,
                    verts,
                    indices,
                );
                // +X face
                append_quad(
                    Mat4::IDENTITY,
                    Vec3::new(x0 + w_bot, y0, z0 + w_bot),
                    Vec3::new(x0 + w_bot, y0, z0 - w_bot),
                    Vec3::new(x1 + w_top, y1, z1 - w_top),
                    Vec3::new(x1 + w_top, y1, z1 + w_top),
                    [0.0, 1.0],
                    [1.0, 1.0],
                    [1.0, 0.0],
                    [0.0, 0.0],
                    BOLT_COLOR,
                    verts,
                    indices,
                );
                // -X face
                append_quad(
                    Mat4::IDENTITY,
                    Vec3::new(x0 - w_bot, y0, z0 - w_bot),
                    Vec3::new(x0 - w_bot, y0, z0 + w_bot),
                    Vec3::new(x1 - w_top, y1, z1 + w_top),
                    Vec3::new(x1 - w_top, y1, z1 - w_top),
                    [0.0, 1.0],
                    [1.0, 1.0],
                    [1.0, 0.0],
                    [0.0, 0.0],
                    BOLT_COLOR,
                    verts,
                    indices,
                );
            }
        }
    }
}

/// Builds and appends a 3D Minecraft 1.8.9 Item Frame (`item_frame.json`) at `pos` facing `facing`
/// (`0` South, `1` West, `2` North, `3` East): 4 birch-wood border strips + recessed leather backdrop.
pub fn build_item_frame_mesh(
    pos: [f32; 3],
    facing: u8,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = Mat4::from_translation(Vec3::from(pos))
        * crate::box_mesh::fast_rot_y(horizontal_facing_yaw_rad(facing))
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));

    let wood_color = [0.76, 0.67, 0.47, 1.0];
    let backdrop_color = [0.49, 0.28, 0.16, 1.0];

    // 12x12 px outer wooden border (1 px thick, 1 px deep) + 10x10 px recessed leather backing.
    let top_bar = box64x32(0, 0, [-6.0, -6.0, -0.5], [12, 1, 1], 0.0, [0.0; 3]);
    let bot_bar = box64x32(0, 0, [-6.0, 5.0, -0.5], [12, 1, 1], 0.0, [0.0; 3]);
    let left_bar = box64x32(0, 0, [-6.0, -5.0, -0.5], [1, 10, 1], 0.0, [0.0; 3]);
    let right_bar = box64x32(0, 0, [5.0, -5.0, -0.5], [1, 10, 1], 0.0, [0.0; 3]);
    let backdrop = box64x32(0, 12, [-5.0, -5.0, -0.75], [10, 10, 1], 0.0, [0.0; 3]);

    for bar in [&top_bar, &bot_bar, &left_bar, &right_bar] {
        bar.append_mesh(base, MODEL_SCALE, wood_color, verts, indices);
    }
    backdrop.append_mesh(base, MODEL_SCALE, backdrop_color, verts, indices);
}

/// Builds and appends a Minecraft 1.8.9 Ender Crystal (`RenderEnderCrystal` + `ModelEnderCrystal`):
/// stone bedrock base + bobbing, dual-axis rotating outer & middle translucent glass cubes +
/// glowing magenta inner core.
pub fn build_ender_crystal_mesh(
    pos: [f32; 3],
    age_ticks: f32,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    // Exact RenderEnderCrystal.doRender bobbing curve and continuous spin.
    let spin_rad = (age_ticks * 3.0).to_radians();
    let bob_raw = crate::box_mesh::fast_sin_f32(age_ticks * 0.2) * 0.5 + 0.5;
    let bob_y = (bob_raw * bob_raw + bob_raw) * 0.2;

    // Exact `ModelEnderCrystal.java:17-34`: +Y up with `scale(2.0, 2.0, 2.0)` (no upside-down flip)
    // and `translate(0, -0.5, 0)` so the 12x4x12 bedrock base sits at `Y in [posY - 1.0, posY - 0.5]`.
    let root = Mat4::from_translation(Vec3::from(pos))
        * Mat4::from_scale(Vec3::splat(2.0))
        * Mat4::from_translation(Vec3::new(0.0, -0.5, 0.0));

    // Bedrock base plate (`ModelEnderCrystal.java:17`: `addBox(-6.0F, 0.0F, -6.0F, 12, 4, 12)`).
    let base_slab = box64x32(0, 16, [-6.0, 0.0, -6.0], [12, 4, 12], 0.0, [0.0; 3]);
    base_slab.append_mesh(root, MODEL_SCALE, DEFAULT_COLOR, verts, indices);

    // Floating crystal center above base, nested 3-tier transforms matching ModelEnderCrystal.java:30-42:
    // scale(2.0) -> translate(0, 0.8 + bob_y, 0) -> rotate(spin, Y) -> rotate(60°, (0.7071, 0, 0.7071)) -> glass
    // -> scale(0.875) -> rotate(60°, diag) -> rotate(spin, Y) -> glass
    // -> scale(0.875) -> rotate(60°, diag) -> rotate(spin, Y) -> cube
    let diag_axis = Vec3::new(0.707_106_77, 0.0, 0.707_106_77);
    let tilt_mat = Mat4::from_axis_angle(diag_axis, 60.0_f32.to_radians());
    let spin_mat = crate::box_mesh::fast_rot_y(spin_rad);

    let outer_xform = Mat4::from_translation(Vec3::new(pos[0], pos[1] + 0.6 + 2.0 * bob_y, pos[2]))
        * Mat4::from_scale(Vec3::splat(2.0))
        * spin_mat
        * tilt_mat;

    let step_xform = Mat4::from_scale(Vec3::splat(0.875)) * tilt_mat * spin_mat;
    let middle_xform = outer_xform * step_xform;
    let core_xform = middle_xform * step_xform;

    let glass_box = box64x32(0, 0, [-4.0, -4.0, -4.0], [8, 8, 8], 0.0, [0.0; 3]);
    let core_box = box64x32(32, 0, [-4.0, -4.0, -4.0], [8, 8, 8], 0.0, [0.0; 3]);

    // Exact `ModelEnderCrystal.java:26-42` draw order: `base -> outer glass -> middle glass -> core`
    // (un-tinted `endercrystal.png`, rendered with vanilla `GL_CULL_FACE` / `GL_BACK` enabled).
    glass_box.append_mesh(outer_xform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);
    glass_box.append_mesh(middle_xform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);
    core_box.append_mesh(core_xform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);
}

/// Builds and appends a 1×1×1 falling block cube (`RenderFallingBlock`, e.g., sand, gravel, anvil)
/// resting with bottom at `pos[1]` and centered horizontally at `(pos[0], pos[2])`, using per-face
/// atlas UV rectangles `[u0, v0, u1, v1]` for top (`+Y`), sides (`±X, ±Z`), and bottom (`-Y`).
pub fn build_falling_block_mesh(
    pos: [f32; 3],
    uv_top: [f32; 4],
    uv_side: [f32; 4],
    uv_bot: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let uvs = HeldBlockFaceUvs {
        top: uv_top,
        bottom: uv_bot,
        north: uv_side,
        south: uv_side,
        west: uv_side,
        east: uv_side,
    };
    build_falling_block_mesh_ex(pos, &uvs, [[1.0, 1.0, 1.0]; 6], verts, indices);
}

/// Builds and appends a 1×1×1 falling block cube (`RenderFallingBlock.java:24-52`) with distinct
/// per-face atlas UVs (`HeldBlockFaceUvs`) and per-face biome tint RGBs ordered
/// `[top, bottom, south, north, east, west]`.
pub fn build_falling_block_mesh_ex(
    pos: [f32; 3],
    uvs: &HeldBlockFaceUvs,
    face_tints: [[f32; 3]; 6],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let x0 = pos[0] - 0.5;
    let x1 = pos[0] + 0.5;
    let y0 = pos[1];
    let y1 = pos[1] + 1.0;
    let z0 = pos[2] - 0.5;
    let z1 = pos[2] + 0.5;

    let [tu0, tv0, tu1, tv1] = uvs.top;
    let [bu0, bv0, bu1, bv1] = uvs.bottom;
    let [su0, sv0, su1, sv1] = uvs.south;
    let [nu0, nv0, nu1, nv1] = uvs.north;
    let [eu0, ev0, eu1, ev1] = uvs.east;
    let [wu0, wv0, wu1, wv1] = uvs.west;

    let rgba = |rgb: [f32; 3]| -> [f32; 4] { [rgb[0], rgb[1], rgb[2], 1.0] };
    let c_top = rgba(face_tints[0]);
    let c_bot = rgba(face_tints[1]);
    let c_south = rgba(face_tints[2]);
    let c_north = rgba(face_tints[3]);
    let c_east = rgba(face_tints[4]);
    let c_west = rgba(face_tints[5]);

    verts.reserve(24);
    indices.reserve(36);

    // +Y Top
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x0, y1, z1),
        Vec3::new(x1, y1, z1),
        Vec3::new(x1, y1, z0),
        Vec3::new(x0, y1, z0),
        [tu0, tv1],
        [tu1, tv1],
        [tu1, tv0],
        [tu0, tv0],
        c_top,
        verts,
        indices,
    );
    // -Y Bottom
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x0, y0, z0),
        Vec3::new(x1, y0, z0),
        Vec3::new(x1, y0, z1),
        Vec3::new(x0, y0, z1),
        [bu0, bv0],
        [bu1, bv0],
        [bu1, bv1],
        [bu0, bv1],
        c_bot,
        verts,
        indices,
    );
    // +Z South
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x0, y0, z1),
        Vec3::new(x1, y0, z1),
        Vec3::new(x1, y1, z1),
        Vec3::new(x0, y1, z1),
        [su0, sv1],
        [su1, sv1],
        [su1, sv0],
        [su0, sv0],
        c_south,
        verts,
        indices,
    );
    // -Z North
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x1, y0, z0),
        Vec3::new(x0, y0, z0),
        Vec3::new(x0, y1, z0),
        Vec3::new(x1, y1, z0),
        [nu0, nv1],
        [nu1, nv1],
        [nu1, nv0],
        [nu0, nv0],
        c_north,
        verts,
        indices,
    );
    // +X East
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x1, y0, z1),
        Vec3::new(x1, y0, z0),
        Vec3::new(x1, y1, z0),
        Vec3::new(x1, y1, z1),
        [eu0, ev1],
        [eu1, ev1],
        [eu1, ev0],
        [eu0, ev0],
        c_east,
        verts,
        indices,
    );
    // -X West
    append_quad(
        Mat4::IDENTITY,
        Vec3::new(x0, y0, z0),
        Vec3::new(x0, y0, z1),
        Vec3::new(x0, y1, z1),
        Vec3::new(x0, y1, z0),
        [wu0, wv1],
        [wu1, wv1],
        [wu1, wv0],
        [wu0, wv0],
        c_west,
        verts,
        indices,
    );
}

/// Appends the exact 4-cuboid Falling Anvil (`145`, `models/block/anvil.json`) mesh resting at
/// `pos[1]` and centered horizontally at `(pos[0], pos[2])`, oriented by `facing = meta & 3`
/// (`0=South/0°`, `1=West/90°`, `2=North/180°`, `3=East/270°` matching `blockstates/anvil.json`)
/// using `uv_top` (`anvil_top_damaged_{0,1,2}`) and `uv_base` (`anvil_base`).
pub fn append_falling_anvil_mesh(
    pos: [f32; 3],
    facing: u8,
    uv_top: [f32; 4],
    uv_base: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let y_rot_deg = match facing & 3 {
        1 => -90.0_f32,
        2 => -180.0_f32,
        3 => -270.0_f32,
        _ => 0.0_f32,
    };
    let xform = Mat4::from_translation(Vec3::new(pos[0], pos[1] + 0.5, pos[2]))
        * crate::box_mesh::fast_rot_y(y_rot_deg.to_radians());
    let uvs = HeldBlockFaceUvs {
        top: uv_top,
        bottom: uv_base,
        north: uv_base,
        south: uv_base,
        west: uv_base,
        east: uv_base,
    };
    append_held_block_for_item_id(
        145,
        xform,
        &uvs,
        DEFAULT_COLOR,
        None,
        [1.0, 1.0, 1.0],
        verts,
        indices,
    );
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests;
