//! Exact Minecraft 1.8.9 mob models, texture-sheet keys, and animated mesh builders.
//!
//! All dimensions, UV coordinates, pivots, texture dimensions (`64x32` vs `64x64`), and
//! `set_rotation_angles` math match the decompiled vanilla 1.8.9 client models:
//! `ModelQuadruped`, `ModelPig`, `ModelCow`, `ModelSheep2`, `ModelChicken`, `ModelCreeper`,
//! `ModelZombie`, `ModelSkeleton`, `ModelSpider`, `ModelEnderman`, `ModelVillager`,
//! `ModelWolf`, `ModelSlime`, and `ModelSquid`.

use core::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};
use glam::{Mat4, Vec3};

#[path = "player.rs"]
pub mod player;

use crate::biped::{
    DEFAULT_COLOR, HURT_FLASH_COLOR, LIVING_ENTITY_Y_OFFSET, ModelBiped, PLAYER_RENDER_SCALE,
    PlayerAnimState, build_player_mesh, wrap_degrees,
};
use crate::box_mesh::{
    EntityVertex, GpuEntityBoxInstance, MODEL_SCALE, ModelBoxPart, pack_rgba8_unorm,
    upside_down_world_matrix,
};
use crate::extra_mobs::{
    MOB_ID_BAT, MOB_ID_BLAZE, MOB_ID_ENDER_DRAGON, MOB_ID_GHAST, MOB_ID_GUARDIAN, MOB_ID_HORSE,
    MOB_ID_IRON_GOLEM, MOB_ID_OCELOT, MOB_ID_RABBIT, MOB_ID_SILVERFISH, MOB_ID_SNOWMAN,
    MOB_ID_WITCH, MOB_ID_WITHER, OBJ_ID_ARMOR_STAND, OBJ_ID_ARROW, OBJ_ID_BOAT, OBJ_ID_MINECART,
    OBJ_ID_WITHER_SKULL, build_extra_mob_mesh,
};
pub use crate::extra_mobs::{
    build_throwable_sprite_mesh, s0e_object_item_sprite, s0e_object_sprite_scale,
};

/// Standard legacy mob texture width (`64` px).
pub const MOB_TEX_WIDTH: f32 = 64.0;
/// Standard legacy mob texture height (`32` px), used by Pig, Cow, Sheep, Chicken, Creeper,
/// Skeleton, Spider, Enderman, Wolf, Slime, Squid, Blaze, Ghast, Silverfish, Ocelot, Rabbit,
/// Boat, Minecart, and Sign.
pub const MOB_TEX_HEIGHT_32: f32 = 32.0;
/// Modern 64x64 mob texture height (`64` px), used by Steve, Zombie, Villager, Bat, Snowman,
/// Wither, Guardian, and ChestNormal.
pub const MOB_TEX_HEIGHT_64: f32 = 64.0;

/// Vanilla 1.8.9 `EntityList` mob type IDs supported by [`build_mob_mesh`].
pub use valkyria_core::entities::{
    MOB_ID_CREEPER, MOB_ID_SKELETON, MOB_ID_SPIDER, MOB_ID_GIANT, MOB_ID_ZOMBIE, MOB_ID_SLIME,
    MOB_ID_PIG_ZOMBIE, MOB_ID_ENDERMAN, MOB_ID_CAVE_SPIDER, MOB_ID_MAGMA_CUBE, MOB_ID_ENDERMITE,
    MOB_ID_PIG, MOB_ID_SHEEP, MOB_ID_COW, MOB_ID_CHICKEN, MOB_ID_SQUID, MOB_ID_WOLF,
    MOB_ID_MOOSHROOM, MOB_ID_VILLAGER,
};

/// Identifies which vanilla 1.8.9 entity / tile-entity texture sheet to bind for rendering.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MobTextureKey {
    Steve,
    Pig,
    Cow,
    Sheep,
    Chicken,
    Creeper,
    Zombie,
    Skeleton,
    Spider,
    Enderman,
    Villager,
    Wolf,
    Slime,
    Squid,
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
    Boat,
    Minecart,
    Arrow,
    ChestNormal,
    Sign,
}

impl MobTextureKey {
    /// All 32 vanilla 1.8.9 entity, vehicle, projectile, and tile-entity texture keys in canonical order.
    pub const ALL: [MobTextureKey; 32] = [
        Self::Steve,
        Self::Pig,
        Self::Cow,
        Self::Sheep,
        Self::Chicken,
        Self::Creeper,
        Self::Zombie,
        Self::Skeleton,
        Self::Spider,
        Self::Enderman,
        Self::Villager,
        Self::Wolf,
        Self::Slime,
        Self::Squid,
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
        Self::Boat,
        Self::Minecart,
        Self::Arrow,
        Self::ChestNormal,
        Self::Sign,
    ];

    /// Canonical index in [`MobTextureKey::ALL`] (`0..32`).
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Steve => 0,
            Self::Pig => 1,
            Self::Cow => 2,
            Self::Sheep => 3,
            Self::Chicken => 4,
            Self::Creeper => 5,
            Self::Zombie => 6,
            Self::Skeleton => 7,
            Self::Spider => 8,
            Self::Enderman => 9,
            Self::Villager => 10,
            Self::Wolf => 11,
            Self::Slime => 12,
            Self::Squid => 13,
            Self::Horse => 14,
            Self::IronGolem => 15,
            Self::Blaze => 16,
            Self::Ghast => 17,
            Self::Witch => 18,
            Self::Silverfish => 19,
            Self::Bat => 20,
            Self::Ocelot => 21,
            Self::Rabbit => 22,
            Self::Snowman => 23,
            Self::Wither => 24,
            Self::Guardian => 25,
            Self::EnderDragon => 26,
            Self::Boat => 27,
            Self::Minecart => 28,
            Self::Arrow => 29,
            Self::ChestNormal => 30,
            Self::Sign => 31,
        }
    }

    /// Exact lookup key used in `VanillaMobTextures` (core 14) and `ExtendedMobTextures` (extended 18).
    #[must_use]
    pub const fn asset_key(self) -> &'static str {
        match self {
            Self::Steve => "steve",
            Self::Pig => "pig",
            Self::Cow => "cow",
            Self::Sheep => "sheep",
            Self::Chicken => "chicken",
            Self::Creeper => "creeper",
            Self::Zombie => "zombie",
            Self::Skeleton => "skeleton",
            Self::Spider => "spider",
            Self::Enderman => "enderman",
            Self::Villager => "villager",
            Self::Wolf => "wolf",
            Self::Slime => "slime",
            Self::Squid => "squid",
            Self::Horse => "horse",
            Self::IronGolem => "iron_golem",
            Self::Blaze => "blaze",
            Self::Ghast => "ghast",
            Self::Witch => "witch",
            Self::Silverfish => "silverfish",
            Self::Bat => "bat",
            Self::Ocelot => "ocelot",
            Self::Rabbit => "rabbit",
            Self::Snowman => "snowman",
            Self::Wither => "wither",
            Self::Guardian => "guardian",
            Self::EnderDragon => "ender_dragon",
            Self::Boat => "boat",
            Self::Minecart => "minecart",
            Self::Arrow => "arrow",
            Self::ChestNormal => "chest_normal",
            Self::Sign => "sign",
        }
    }

    /// Returns the exact vanilla 1.8.9 texture dimensions `(width, height)` in pixels.
    #[must_use]
    pub const fn texture_dimensions(self) -> (f32, f32) {
        match self {
            Self::Steve
            | Self::Zombie
            | Self::Villager
            | Self::Bat
            | Self::Snowman
            | Self::Wither
            | Self::Guardian
            | Self::ChestNormal => (MOB_TEX_WIDTH, MOB_TEX_HEIGHT_64),
            Self::Pig
            | Self::Cow
            | Self::Sheep
            | Self::Chicken
            | Self::Creeper
            | Self::Skeleton
            | Self::Spider
            | Self::Enderman
            | Self::Wolf
            | Self::Slime
            | Self::Squid
            | Self::Blaze
            | Self::Ghast
            | Self::Silverfish
            | Self::Ocelot
            | Self::Rabbit
            | Self::Boat
            | Self::Minecart
            | Self::Sign => (MOB_TEX_WIDTH, MOB_TEX_HEIGHT_32),
            Self::Horse | Self::IronGolem => (128.0, 128.0),
            Self::Witch => (64.0, 128.0),
            Self::EnderDragon => (256.0, 256.0),
            Self::Arrow => (32.0, 32.0),
        }
    }
}

/// Maps every vanilla 1.8.9 `S0F SpawnMob` entity type ID (`50..=120`) to its real [`MobTextureKey`].
#[must_use]
pub const fn mob_texture_key(mob_type: u8) -> MobTextureKey {
    match mob_type {
        MOB_ID_CREEPER => MobTextureKey::Creeper,
        MOB_ID_SKELETON => MobTextureKey::Skeleton,
        MOB_ID_SPIDER | MOB_ID_CAVE_SPIDER => MobTextureKey::Spider,
        MOB_ID_GIANT | MOB_ID_ZOMBIE | MOB_ID_PIG_ZOMBIE => MobTextureKey::Zombie,
        MOB_ID_SLIME | MOB_ID_MAGMA_CUBE => MobTextureKey::Slime,
        MOB_ID_GHAST => MobTextureKey::Ghast,
        MOB_ID_ENDERMAN => MobTextureKey::Enderman,
        MOB_ID_SILVERFISH | MOB_ID_ENDERMITE => MobTextureKey::Silverfish,
        MOB_ID_BLAZE => MobTextureKey::Blaze,
        MOB_ID_ENDER_DRAGON => MobTextureKey::EnderDragon,
        MOB_ID_WITHER => MobTextureKey::Wither,
        MOB_ID_BAT => MobTextureKey::Bat,
        MOB_ID_WITCH => MobTextureKey::Witch,
        MOB_ID_GUARDIAN => MobTextureKey::Guardian,
        MOB_ID_PIG => MobTextureKey::Pig,
        MOB_ID_SHEEP => MobTextureKey::Sheep,
        MOB_ID_COW | MOB_ID_MOOSHROOM => MobTextureKey::Cow,
        MOB_ID_CHICKEN => MobTextureKey::Chicken,
        MOB_ID_SQUID => MobTextureKey::Squid,
        MOB_ID_WOLF => MobTextureKey::Wolf,
        MOB_ID_SNOWMAN => MobTextureKey::Snowman,
        MOB_ID_OCELOT => MobTextureKey::Ocelot,
        MOB_ID_IRON_GOLEM => MobTextureKey::IronGolem,
        MOB_ID_HORSE => MobTextureKey::Horse,
        MOB_ID_RABBIT => MobTextureKey::Rabbit,
        MOB_ID_VILLAGER => MobTextureKey::Villager,
        _ => MobTextureKey::Steve,
    }
}

/// Maps a vanilla 1.8.9 `S0EPacketSpawnObject` object type ID to its [`MobTextureKey`].
#[must_use]
pub const fn object_texture_key(obj_type: u8) -> MobTextureKey {
    match obj_type {
        OBJ_ID_BOAT => MobTextureKey::Boat,
        OBJ_ID_MINECART => MobTextureKey::Minecart,
        OBJ_ID_ARROW => MobTextureKey::Arrow,
        OBJ_ID_WITHER_SKULL => MobTextureKey::Wither,
        OBJ_ID_ARMOR_STAND => MobTextureKey::ChestNormal,
        _ => MobTextureKey::Steve,
    }
}

/// Builds and appends exact animated Minecraft 1.8.9 geometry for `mob_type` at `world_pos`,
/// returning the [`MobTextureKey`] texture sheet to bind when drawing the appended vertices.
///
/// Handles all core mobs, extended mobs (`Horse`, `IronGolem`, `Blaze`, `Ghast`, `Witch`,
/// `Silverfish`, `Bat`, `Ocelot`, `Rabbit`, `Snowman`, `Wither`, `Guardian`, `EnderDragon`),
/// `Giant` (`53`), and `Endermite` (`67`). Unknown mob IDs fall back to the Steve biped player
/// model (`MobTextureKey::Steve`).
pub fn build_mob_mesh(
    mob_type: u8,
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> MobTextureKey {
    let key = mob_texture_key(mob_type);
    if build_extra_mob_mesh(mob_type, world_pos, anim, vertices, indices) {
        return key;
    }
    match mob_type {
        MOB_ID_PIG => build_pig_mesh(world_pos, anim, vertices, indices),
        MOB_ID_COW | MOB_ID_MOOSHROOM => build_cow_mesh(world_pos, anim, vertices, indices),
        MOB_ID_SHEEP => build_sheep_mesh(world_pos, anim, vertices, indices),
        MOB_ID_CHICKEN => build_chicken_mesh(world_pos, anim, vertices, indices),
        MOB_ID_CREEPER => build_creeper_mesh(world_pos, anim, vertices, indices),
        MOB_ID_GIANT => build_zombie_mesh_scaled(world_pos, anim, 6.0, vertices, indices),
        MOB_ID_ZOMBIE | MOB_ID_PIG_ZOMBIE => {
            build_zombie_mesh_scaled(world_pos, anim, 1.0, vertices, indices)
        }
        MOB_ID_SKELETON => build_skeleton_mesh(world_pos, anim, vertices, indices),
        MOB_ID_SPIDER => build_spider_mesh(world_pos, anim, 1.0, vertices, indices),
        MOB_ID_CAVE_SPIDER => build_spider_mesh(world_pos, anim, 0.7, vertices, indices),
        MOB_ID_ENDERMAN => build_enderman_mesh(world_pos, anim, vertices, indices),
        MOB_ID_ENDERMITE => build_endermite_mesh(world_pos, anim, vertices, indices),
        MOB_ID_VILLAGER => build_villager_mesh(world_pos, anim, vertices, indices),
        MOB_ID_WOLF => build_wolf_mesh(world_pos, anim, vertices, indices),
        MOB_ID_SLIME => build_slime_mesh(world_pos, anim, vertices, indices),
        MOB_ID_MAGMA_CUBE => build_magma_cube_mesh(world_pos, anim, vertices, indices),
        MOB_ID_SQUID => build_squid_mesh(world_pos, anim, vertices, indices),
        _ => build_player_mesh(world_pos, anim, vertices, indices),
    }
    key
}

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
const fn box64x32(
    tex_u: u32,
    tex_v: u32,
    origin: [f32; 3],
    size: [u32; 3],
    inflate: f32,
    pivot: [f32; 3],
) -> ModelBoxPart {
    ModelBoxPart::new(tex_u, tex_v, origin, size, inflate, pivot)
        .with_texture_size(MOB_TEX_WIDTH, MOB_TEX_HEIGHT_32)
}

#[inline]
const fn box64x64(
    tex_u: u32,
    tex_v: u32,
    origin: [f32; 3],
    size: [u32; 3],
    inflate: f32,
    pivot: [f32; 3],
) -> ModelBoxPart {
    ModelBoxPart::new(tex_u, tex_v, origin, size, inflate, pivot)
        .with_texture_size(MOB_TEX_WIDTH, MOB_TEX_HEIGHT_64)
}

fn append_parts(
    parts: &[ModelBoxPart],
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    render_scale: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = mob_world_transform(world_pos, anim, render_scale);
    let color = vertex_color(anim);
    for part in parts {
        part.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    }
}

/// Vanilla 1.8.9 `ModelPig` (extends `ModelQuadruped(6, 0.0)`, `64x32`).
fn build_pig_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let phase = anim.limb_swing * 0.6662;
    let leg_a = if anim.limb_swing_amount == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_cos_f32(phase) * 1.4 * anim.limb_swing_amount
    };
    let leg_b = -leg_a;

    let mut head = box64x32(0, 0, [-4.0, -4.0, -8.0], [8, 8, 8], 0.0, [0.0, 12.0, -6.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let mut snout = box64x32(16, 16, [-2.0, 0.0, -9.0], [4, 3, 1], 0.0, [0.0, 12.0, -6.0]);
    snout.rotate_x = head_rx;
    snout.rotate_y = head_ry;

    let mut body = box64x32(28, 8, [-5.0, -10.0, -7.0], [10, 16, 8], 0.0, [0.0, 11.0, 2.0]);
    body.rotate_x = FRAC_PI_2;

    let mut leg1 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [-3.0, 18.0, 7.0]);
    let mut leg2 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [3.0, 18.0, 7.0]);
    let mut leg3 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [-3.0, 18.0, -5.0]);
    let mut leg4 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [3.0, 18.0, -5.0]);
    leg1.rotate_x = leg_a;
    leg2.rotate_x = leg_b;
    leg3.rotate_x = leg_b;
    leg4.rotate_x = leg_a;

    append_parts(
        &[head, snout, body, leg1, leg2, leg3, leg4],
        world_pos,
        anim,
        1.0,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelCow` (extends `ModelQuadruped(12, 0.0)`, `64x32`).
fn build_cow_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let phase = anim.limb_swing * 0.6662;
    let leg_a = if anim.limb_swing_amount == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_cos_f32(phase) * 1.4 * anim.limb_swing_amount
    };
    let leg_b = -leg_a;

    let mut head = box64x32(0, 0, [-4.0, -4.0, -6.0], [8, 8, 6], 0.0, [0.0, 4.0, -8.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let mut horn_right = box64x32(22, 0, [-5.0, -5.0, -4.0], [1, 3, 1], 0.0, [0.0, 4.0, -8.0]);
    horn_right.rotate_x = head_rx;
    horn_right.rotate_y = head_ry;

    let mut horn_left = box64x32(22, 0, [4.0, -5.0, -4.0], [1, 3, 1], 0.0, [0.0, 4.0, -8.0]);
    horn_left.rotate_x = head_rx;
    horn_left.rotate_y = head_ry;

    let mut body = box64x32(18, 4, [-6.0, -10.0, -7.0], [12, 18, 10], 0.0, [0.0, 5.0, 2.0]);
    body.rotate_x = FRAC_PI_2;

    let mut udder = box64x32(52, 0, [-2.0, 2.0, -8.0], [4, 6, 1], 0.0, [0.0, 5.0, 2.0]);
    udder.rotate_x = FRAC_PI_2;

    let mut leg1 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-4.0, 12.0, 7.0]);
    let mut leg2 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [4.0, 12.0, 7.0]);
    let mut leg3 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-4.0, 12.0, -6.0]);
    let mut leg4 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [4.0, 12.0, -6.0]);
    leg1.rotate_x = leg_a;
    leg2.rotate_x = leg_b;
    leg3.rotate_x = leg_b;
    leg4.rotate_x = leg_a;

    append_parts(
        &[head, horn_right, horn_left, body, udder, leg1, leg2, leg3, leg4],
        world_pos,
        anim,
        1.0,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelSheep2` (extends `ModelQuadruped(12, 0.0)`, `64x32`).
fn build_sheep_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let phase = anim.limb_swing * 0.6662;
    let leg_a = if anim.limb_swing_amount == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_cos_f32(phase) * 1.4 * anim.limb_swing_amount
    };
    let leg_b = -leg_a;

    let mut head = box64x32(0, 0, [-3.0, -4.0, -6.0], [6, 6, 8], 0.0, [0.0, 6.0, -8.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let mut body = box64x32(28, 8, [-4.0, -10.0, -7.0], [8, 16, 6], 0.0, [0.0, 5.0, 2.0]);
    body.rotate_x = FRAC_PI_2;

    let mut leg1 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-3.0, 12.0, 7.0]);
    let mut leg2 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [3.0, 12.0, 7.0]);
    let mut leg3 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-3.0, 12.0, -5.0]);
    let mut leg4 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [3.0, 12.0, -5.0]);
    leg1.rotate_x = leg_a;
    leg2.rotate_x = leg_b;
    leg3.rotate_x = leg_b;
    leg4.rotate_x = leg_a;

    append_parts(
        &[head, body, leg1, leg2, leg3, leg4],
        world_pos,
        anim,
        1.0,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelChicken` (`64x32`).
fn build_chicken_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let phase = anim.limb_swing * 0.6662;
    // Exact vanilla 1.8.9 `RenderChicken.handleRotationFloat`: wings stay folded (`0.0`) on ground
    // and only flap via explicit `MobVariantVisual.chicken_wing_flap` when airborne.
    let wing_flap = 0.0;

    let mut head = box64x32(0, 0, [-2.0, -6.0, -2.0], [4, 6, 3], 0.0, [0.0, 15.0, -4.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let mut bill = box64x32(14, 0, [-2.0, -4.0, -4.0], [4, 2, 2], 0.0, [0.0, 15.0, -4.0]);
    bill.rotate_x = head_rx;
    bill.rotate_y = head_ry;

    let mut chin = box64x32(14, 4, [-1.0, -2.0, -3.0], [2, 2, 2], 0.0, [0.0, 15.0, -4.0]);
    chin.rotate_x = head_rx;
    chin.rotate_y = head_ry;

    let mut body = box64x32(0, 9, [-3.0, -4.0, -3.0], [6, 8, 6], 0.0, [0.0, 16.0, 0.0]);
    body.rotate_x = FRAC_PI_2;

    let mut right_leg = box64x32(26, 0, [-1.0, 0.0, -3.0], [3, 5, 3], 0.0, [-2.0, 19.0, 1.0]);
    let mut left_leg = box64x32(26, 0, [-1.0, 0.0, -3.0], [3, 5, 3], 0.0, [1.0, 19.0, 1.0]);
    let leg_a = if anim.limb_swing_amount == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_cos_f32(phase) * 1.4 * anim.limb_swing_amount
    };
    right_leg.rotate_x = leg_a;
    left_leg.rotate_x = -leg_a;

    let mut right_wing = box64x32(24, 13, [0.0, 0.0, -3.0], [1, 4, 6], 0.0, [-4.0, 13.0, 0.0]);
    let mut left_wing = box64x32(24, 13, [-1.0, 0.0, -3.0], [1, 4, 6], 0.0, [4.0, 13.0, 0.0]);
    right_wing.rotate_z = wing_flap;
    left_wing.rotate_z = -wing_flap;

    append_parts(
        &[head, bill, chin, body, right_leg, left_leg, right_wing, left_wing],
        world_pos,
        anim,
        1.0,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelCreeper` (`64x32`).
fn build_creeper_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let phase = anim.limb_swing * 0.6662;
    let leg_a = if anim.limb_swing_amount == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_cos_f32(phase) * 1.4 * anim.limb_swing_amount
    };
    let leg_b = -leg_a;

    let mut head = box64x32(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0, 6.0, 0.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let body = box64x32(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 0.0, [0.0, 6.0, 0.0]);

    let mut leg1 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [-2.0, 18.0, 4.0]);
    let mut leg2 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [2.0, 18.0, 4.0]);
    let mut leg3 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [-2.0, 18.0, -4.0]);
    let mut leg4 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [2.0, 18.0, -4.0]);
    leg1.rotate_x = leg_a;
    leg2.rotate_x = leg_b;
    leg3.rotate_x = leg_b;
    leg4.rotate_x = leg_a;

    append_parts(
        &[head, body, leg1, leg2, leg3, leg4],
        world_pos,
        anim,
        1.0,
        vertices,
        indices,
    );
}

/// Applies exact `ModelZombie.setRotationAngles` outstretched horizontal arms over a `ModelBiped`.
fn apply_zombie_arm_angles(model: &mut ModelBiped, anim: &PlayerAnimState) {
    let swing = anim.swing_progress.clamp(0.0, 1.0);
    let (f, f1) = if swing > 0.0 {
        let f = crate::box_mesh::fast_sin_f32(swing * PI);
        let f1 = crate::box_mesh::fast_sin_f32((1.0 - (1.0 - swing) * (1.0 - swing)) * PI);
        (f, f1)
    } else {
        (0.0, 0.0)
    };
    let sway_z = crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.09) * 0.05 + 0.05;
    let sway_x = crate::box_mesh::fast_sin_f32(anim.age_in_ticks * 0.067) * 0.05;

    model.right_arm.rotate_z = 0.0;
    model.left_arm.rotate_z = 0.0;
    model.right_arm.rotate_y = -(0.1 - f * 0.6);
    model.left_arm.rotate_y = 0.1 - f * 0.6;
    model.right_arm.rotate_x = -FRAC_PI_2 - (f * 1.2 - f1 * 0.4);
    model.left_arm.rotate_x = -FRAC_PI_2 - (f * 1.2 - f1 * 0.4);
    model.right_arm.rotate_z += sway_z;
    model.left_arm.rotate_z -= sway_z;
    model.right_arm.rotate_x += sway_x;
    model.left_arm.rotate_x -= sway_x;
}

/// Vanilla 1.8.9 `ModelZombie` (`64x64`, classic mirrored biped UVs + outstretched `-PI/2` arms).
/// Also used by `RenderGiantZombie` (`MOB_ID_GIANT`) at `render_scale = 6.0`.
fn build_zombie_mesh_scaled(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    render_scale: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut model = ModelBiped {
        head: box64x64(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0, 0.0, 0.0]),
        headwear: box64x64(32, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.5, [0.0, 0.0, 0.0]),
        body: box64x64(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 0.0, [0.0, 0.0, 0.0]),
        right_arm: box64x64(40, 16, [-3.0, -2.0, -2.0], [4, 12, 4], 0.0, [-5.0, 2.0, 0.0]),
        left_arm: box64x64(40, 16, [-1.0, -2.0, -2.0], [4, 12, 4], 0.0, [5.0, 2.0, 0.0])
            .with_mirror(true),
        right_leg: box64x64(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-1.9, 12.0, 0.0]),
        left_leg: box64x64(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [1.9, 12.0, 0.0])
            .with_mirror(true),
    };
    model.set_rotation_angles(anim);
    apply_zombie_arm_angles(&mut model, anim);

    let base = mob_world_transform(world_pos, anim, render_scale);
    let color = vertex_color(anim);
    for part in model.parts() {
        part.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    }
}

/// Appends a cuboid part with both outward CCW and inward CW triangle indices sharing the same
/// 24 outward-normal vertices so alpha-cutout hollow torsos (e.g., `ModelSkeleton` ribcage/spine
/// on `skeleton.png`) remain visible from both sides even when backface culling is enabled.
fn append_part_double_sided(
    part: &ModelBoxPart,
    base: Mat4,
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let idx_start = indices.len();
    part.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    let idx_end = indices.len();
    indices.reserve(idx_end - idx_start);
    let mut k = idx_start;
    while k + 2 < idx_end {
        let i0 = indices[k];
        let i1 = indices[k + 1];
        let i2 = indices[k + 2];
        indices.push(i0);
        indices.push(i2);
        indices.push(i1);
        k += 3;
    }
}

/// Builds the posed vanilla 1.8.9 `ModelSkeleton` (`ModelSkeleton.java` + `ModelBiped.java`):
/// - `bipedHead`: `(0, 0)` `8x8x8` at `[-4, -8, -4]`, pivot `[0, 0, 0]`
/// - `bipedHeadwear`: `(32, 0)` `8x8x8` inflated `0.5` at `[-4, -8, -4]`, pivot `[0, 0, 0]`
/// - `bipedBody`: `(16, 16)` `8x12x4` at `[-4, 0, -2]`, pivot `[0, 0, 0]` (ribcage + spine)
/// - `bipedRightArm`: `(40, 16)` `2x12x2` at `[-1, -2, -1]`, pivot `[-5, 2, 0]`
/// - `bipedLeftArm`: `(40, 16)` mirrored `2x12x2` at `[-1, -2, -1]`, pivot `[5, 2, 0]`
/// - `bipedRightLeg`: `(0, 16)` `2x12x2` at `[-1, 0, -1]`, pivot `[-2, 12, 0]`
/// - `bipedLeftLeg`: `(0, 16)` mirrored `2x12x2` at `[-1, 0, -1]`, pivot `[2, 12, 0]`
fn build_posed_skeleton_model(anim: &PlayerAnimState) -> ModelBiped {
    let mut model = ModelBiped {
        head: box64x32(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0, 0.0, 0.0]),
        headwear: box64x32(32, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.5, [0.0, 0.0, 0.0]),
        body: box64x32(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 0.0, [0.0, 0.0, 0.0]),
        right_arm: box64x32(40, 16, [-1.0, -2.0, -1.0], [2, 12, 2], 0.0, [-5.0, 2.0, 0.0]),
        left_arm: box64x32(40, 16, [-1.0, -2.0, -1.0], [2, 12, 2], 0.0, [5.0, 2.0, 0.0])
            .with_mirror(true),
        right_leg: box64x32(0, 16, [-1.0, 0.0, -1.0], [2, 12, 2], 0.0, [-2.0, 12.0, 0.0]),
        left_leg: box64x32(0, 16, [-1.0, 0.0, -1.0], [2, 12, 2], 0.0, [2.0, 12.0, 0.0])
            .with_mirror(true),
    };
    model.set_rotation_angles(anim);
    if !anim.aimed_bow {
        apply_zombie_arm_angles(&mut model, anim);
    }
    model
}

/// Vanilla 1.8.9 `ModelSkeleton` (`64x32`, slim `2x12x2` arms & legs, extends `ModelZombie`).
/// Preserves exact `ModelBiped` bow-aim pose when `anim.aimed_bow` is active and emits
/// `bipedBody` double-sided so the alpha-cutout ribcage and back spine are never culled.
fn build_skeleton_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let model = build_posed_skeleton_model(anim);
    let base = mob_world_transform(world_pos, anim, 1.0);
    let color = vertex_color(anim);
    model.head.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    append_part_double_sided(&model.body, base, color, vertices, indices);
    model.right_arm.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    model.left_arm.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    model.right_leg.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    model.left_leg.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    model.headwear.append_mesh(base, MODEL_SCALE, color, vertices, indices);
}

/// Vanilla 1.8.9 `ModelEnderMite` (`64x32`, 4 undulating segments).
fn build_endermite_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    const BOX_SIZES: [[u32; 3]; 4] = [[4, 3, 2], [6, 4, 5], [3, 3, 1], [1, 2, 1]];
    const TEX_POS: [[u32; 2]; 4] = [[0, 0], [0, 5], [0, 14], [0, 18]];

    let mut z_cursor = -3.5_f32;
    let mut parts = [box64x32(0, 0, [0.0; 3], [1, 1, 1], 0.0, [0.0; 3]); 4];
    for i in 0..4 {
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
            [ws * PI * 0.1 * dist_from_mid, (24 - dy) as f32, z_cursor],
        );
        seg.rotate_y = wc * PI * 0.01 * (1.0 + dist_from_mid);
        parts[i] = seg;
        if i < 3 {
            z_cursor += (dz + BOX_SIZES[i + 1][2]) as f32 * 0.5;
        }
    }

    append_parts(&parts, world_pos, anim, 1.0, vertices, indices);
}

/// Vanilla 1.8.9 `ModelSpider` (`64x32`, used for Spider at `1.0` and Cave Spider at `0.7`).
fn build_spider_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    render_scale: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let y = 15.0;

    let mut head = box64x32(32, 4, [-4.0, -4.0, -8.0], [8, 8, 8], 0.0, [0.0, y, -3.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let neck = box64x32(0, 0, [-3.0, -3.0, -3.0], [6, 6, 6], 0.0, [0.0, y, 0.0]);
    let body = box64x32(0, 12, [-5.0, -4.0, -6.0], [10, 8, 12], 0.0, [0.0, y, 9.0]);

    let mut leg1 = box64x32(18, 0, [-15.0, -1.0, -1.0], [16, 2, 2], 0.0, [-4.0, y, 2.0]);
    let mut leg2 = box64x32(18, 0, [-1.0, -1.0, -1.0], [16, 2, 2], 0.0, [4.0, y, 2.0]);
    let mut leg3 = box64x32(18, 0, [-15.0, -1.0, -1.0], [16, 2, 2], 0.0, [-4.0, y, 1.0]);
    let mut leg4 = box64x32(18, 0, [-1.0, -1.0, -1.0], [16, 2, 2], 0.0, [4.0, y, 1.0]);
    let mut leg5 = box64x32(18, 0, [-15.0, -1.0, -1.0], [16, 2, 2], 0.0, [-4.0, y, 0.0]);
    let mut leg6 = box64x32(18, 0, [-1.0, -1.0, -1.0], [16, 2, 2], 0.0, [4.0, y, 0.0]);
    let mut leg7 = box64x32(18, 0, [-15.0, -1.0, -1.0], [16, 2, 2], 0.0, [-4.0, y, -1.0]);
    let mut leg8 = box64x32(18, 0, [-1.0, -1.0, -1.0], [16, 2, 2], 0.0, [4.0, y, -1.0]);

    // Exact ModelSpider.setRotationAngles (lines 77-119).
    let z_base = FRAC_PI_4;
    let y_base = FRAC_PI_4 * 0.5;
    let phase = anim.limb_swing * 0.6662;
    let amp = anim.limb_swing_amount;

    let (dy1, dy2, dy3, dy4, dz1, dz2, dz3, dz4) = if amp == 0.0 {
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
    } else {
        // cos(a+PI)=-cos(a), cos(a+PI/2)=-sin(a), cos(a+3PI/2)=sin(a)
        let (s2, c2) = crate::box_mesh::fast_sin_cos_f32(phase * 2.0);
        let (s1, c1) = crate::box_mesh::fast_sin_cos_f32(phase);
        let dy_a = -(c2 * 0.4) * amp;
        let dy_b = (s2 * 0.4) * amp;
        let dz_a = (s1 * 0.4).abs() * amp;
        let dz_b = (c1 * 0.4).abs() * amp;
        (dy_a, -dy_a, dy_b, -dy_b, dz_a, dz_a, dz_b, dz_b)
    };

    leg1.rotate_z = -z_base + dz1;
    leg2.rotate_z = z_base - dz1;
    leg3.rotate_z = -z_base * 0.74 + dz2;
    leg4.rotate_z = z_base * 0.74 - dz2;
    leg5.rotate_z = -z_base * 0.74 + dz3;
    leg6.rotate_z = z_base * 0.74 - dz3;
    leg7.rotate_z = -z_base + dz4;
    leg8.rotate_z = z_base - dz4;

    leg1.rotate_y = y_base * 2.0 + dy1;
    leg2.rotate_y = -y_base * 2.0 - dy1;
    leg3.rotate_y = y_base + dy2;
    leg4.rotate_y = -y_base - dy2;
    leg5.rotate_y = -y_base + dy3;
    leg6.rotate_y = y_base - dy3;
    leg7.rotate_y = -y_base * 2.0 + dy4;
    leg8.rotate_y = y_base * 2.0 - dy4;

    append_parts(
        &[head, neck, body, leg1, leg2, leg3, leg4, leg5, leg6, leg7, leg8],
        world_pos,
        anim,
        render_scale,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelEnderman` (`64x32`, tall `2x30x2` arms & legs, `y_offset = -14.0`)
/// with explicit `is_carrying` (arms held forward at `rotate_x = -0.5, rotate_z = ±0.05`),
/// `is_screaming` (upper skull raised 5 px above `bipedHeadwear` jaw drop), and `death_time`
/// sideways 90° tip-over matching `RendererLivingEntity.rotateCorpse`.
pub fn build_enderman_mesh_with_state_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_carrying: bool,
    is_screaming: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let y_off = -14.0;
    let mut model = ModelBiped {
        head: box64x32(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0, y_off, 0.0]),
        headwear: box64x32(0, 16, [-4.0, -8.0, -4.0], [8, 8, 8], -0.5, [0.0, y_off, 0.0]),
        body: box64x32(32, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 0.0, [0.0, y_off, 0.0]),
        right_arm: box64x32(56, 0, [-1.0, -2.0, -1.0], [2, 30, 2], 0.0, [-3.0, 2.0 + y_off, 0.0]),
        left_arm: box64x32(56, 0, [-1.0, -2.0, -1.0], [2, 30, 2], 0.0, [5.0, 2.0 + y_off, 0.0])
            .with_mirror(true),
        right_leg: box64x32(56, 0, [-1.0, 0.0, -1.0], [2, 30, 2], 0.0, [-2.0, 12.0 + y_off, 0.0]),
        left_leg: box64x32(56, 0, [-1.0, 0.0, -1.0], [2, 30, 2], 0.0, [2.0, 12.0 + y_off, 0.0])
            .with_mirror(true),
    };

    // Exact ModelEnderman.setRotationAngles (lines 35-105).
    model.set_rotation_angles(anim);
    model.body.rotate_x = 0.0;
    model.body.pivot = [0.0, y_off, 0.0];

    let max_limb_rx = 0.4;
    model.right_arm.rotate_x = (model.right_arm.rotate_x * 0.5).clamp(-max_limb_rx, max_limb_rx);
    model.left_arm.rotate_x = (model.left_arm.rotate_x * 0.5).clamp(-max_limb_rx, max_limb_rx);
    model.right_leg.rotate_x = (model.right_leg.rotate_x * 0.5).clamp(-max_limb_rx, max_limb_rx);
    model.left_leg.rotate_x = (model.left_leg.rotate_x * 0.5).clamp(-max_limb_rx, max_limb_rx);

    if is_carrying {
        model.right_arm.rotate_x = -0.5;
        model.left_arm.rotate_x = -0.5;
        model.right_arm.rotate_z = 0.05;
        model.left_arm.rotate_z = -0.05;
    }

    // Exact `ModelBiped.setRotationAngles` (`swingProgress > -9990.0F`) sets symmetric
    // `right_arm.pivot.x = -5.0`, `left_arm.pivot.x = +5.0`, and `ModelEnderman.setRotationAngles`
    // only clears `rotationPointZ = 0.0` without restoring the constructor's `-3.0`.
    model.right_arm.pivot = [-5.0, 2.0 + y_off, 0.0];
    model.left_arm.pivot = [5.0, 2.0 + y_off, 0.0];
    model.right_leg.pivot = [-2.0, 9.0 + y_off, 0.0];
    model.left_leg.pivot = [2.0, 9.0 + y_off, 0.0];
    model.head.pivot = [0.0, y_off + 1.0, 0.0];
    model.headwear.copy_angles_from(&model.head);

    if is_screaming {
        // ModelEnderman.java:102-105: raise upper skull 5px to drop open the jaw (`headwear`).
        model.head.pivot[1] -= 5.0;
    }

    let base = mob_world_transform_variant(world_pos, anim, Vec3::ONE, death_time);
    let color = vertex_color(anim);
    for part in model.parts() {
        part.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    }
}

/// Vanilla 1.8.9 `ModelEnderman` (`64x32`, tall `2x30x2` arms & legs, `y_offset = -14.0`)
/// with explicit `is_carrying` and `is_screaming` state flags.
pub fn build_enderman_mesh_with_state(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_carrying: bool,
    is_screaming: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_enderman_mesh_with_state_ex(
        world_pos,
        anim,
        is_carrying,
        is_screaming,
        0.0,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelEnderman` (`64x32`, tall `2x30x2` arms & legs, `y_offset = -14.0`).
fn build_enderman_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let is_carrying = anim.held_item_right > 0;
    let is_screaming = anim.aimed_bow;
    build_enderman_mesh_with_state(
        world_pos,
        anim,
        is_carrying,
        is_screaming,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelVillager` (`64x64`, `RenderVillager` scale `0.9375`).
fn build_villager_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let phase = anim.limb_swing * 0.6662;

    let mut head = box64x64(0, 0, [-4.0, -10.0, -4.0], [8, 10, 8], 0.0, [0.0, 0.0, 0.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    // villagerNose is a child of villagerHead at rotationPoint (0, -2, 0) with box (-1, -1, -6, 2, 4, 2).
    let mut nose = box64x64(24, 0, [-1.0, -3.0, -6.0], [2, 4, 2], 0.0, [0.0, 0.0, 0.0]);
    nose.rotate_x = head_rx;
    nose.rotate_y = head_ry;

    let body = box64x64(16, 20, [-4.0, 0.0, -3.0], [8, 12, 6], 0.0, [0.0, 0.0, 0.0]);
    let robe = box64x64(0, 38, [-4.0, 0.0, -3.0], [8, 18, 6], 0.5, [0.0, 0.0, 0.0]);

    // Crossed villager arms (3 boxes sharing pivot [0, 3, -1], rotate_x = -0.75).
    let mut arm_right = box64x64(44, 22, [-8.0, -2.0, -2.0], [4, 8, 4], 0.0, [0.0, 3.0, -1.0]);
    let mut arm_left = box64x64(44, 22, [4.0, -2.0, -2.0], [4, 8, 4], 0.0, [0.0, 3.0, -1.0]);
    let mut arm_mid = box64x64(40, 38, [-4.0, 2.0, -2.0], [8, 4, 4], 0.0, [0.0, 3.0, -1.0]);
    arm_right.rotate_x = -0.75;
    arm_left.rotate_x = -0.75;
    arm_mid.rotate_x = -0.75;

    let mut right_leg = box64x64(0, 22, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-2.0, 12.0, 0.0]);
    let mut left_leg = box64x64(0, 22, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [2.0, 12.0, 0.0])
        .with_mirror(true);
    let leg_a = if anim.limb_swing_amount == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_cos_f32(phase) * 1.4 * anim.limb_swing_amount * 0.5
    };
    right_leg.rotate_x = leg_a;
    left_leg.rotate_x = -leg_a;

    append_parts(
        &[head, nose, body, robe, right_leg, left_leg, arm_right, arm_left, arm_mid],
        world_pos,
        anim,
        PLAYER_RENDER_SCALE,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `RenderSkeleton.preRenderCallback` Wither Skeleton scale (`1.2F`).
pub const WITHER_SKELETON_SCALE: f32 = 1.2;

/// Builds and appends a Wither Skeleton mesh (`RenderSkeleton.java:22-28`: `1.2×` scale over
/// `ModelSkeleton` with double-sided ribcage body) with optional `death_time` 90° sideways tip-over.
pub fn build_wither_skeleton_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let model = build_posed_skeleton_model(anim);
    let base =
        mob_world_transform_variant(world_pos, anim, Vec3::splat(WITHER_SKELETON_SCALE), death_time);
    let color = vertex_color(anim);
    model.head.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    append_part_double_sided(&model.body, base, color, vertices, indices);
    model.right_arm.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    model.left_arm.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    model.right_leg.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    model.left_leg.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    model.headwear.append_mesh(base, MODEL_SCALE, color, vertices, indices);
}

/// Builds and appends a Wither Skeleton mesh (`RenderSkeleton.java:22-28`: `1.2×` scale over
/// `ModelSkeleton` with double-sided ribcage body).
#[cfg(test)]
pub(crate) fn build_wither_skeleton_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_wither_skeleton_mesh_ex(world_pos, anim, 0.0, vertices, indices);
}

/// Appends a `ModelBoxPart` using `Y-X-Z` Euler order (`T(pivot) * Ry * Rx * Rz`) matching
/// `ModelWolf.java` head/tail rotation behavior.
fn append_part_yxz(
    part: &ModelBoxPart,
    parent_transform: Mat4,
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut m = Mat4::from_translation(Vec3::from(part.pivot) * MODEL_SCALE);
    if part.rotate_y != 0.0 {
        m *= crate::box_mesh::fast_rot_y(part.rotate_y);
    }
    if part.rotate_x != 0.0 {
        m *= crate::box_mesh::fast_rot_x(part.rotate_x);
    }
    if part.rotate_z != 0.0 {
        m *= crate::box_mesh::fast_rot_z(part.rotate_z);
    }
    let mut unrotated = *part;
    unrotated.pivot = [0.0; 3];
    unrotated.rotate_x = 0.0;
    unrotated.rotate_y = 0.0;
    unrotated.rotate_z = 0.0;
    unrotated.append_mesh(parent_transform * m, MODEL_SCALE, color, vertices, indices);
}

/// Builds posed `ModelWolf` parts (`ModelWolf.java:59-136`) with explicit sitting, angry,
/// tail pitch (`getTailRotation()`), begging head roll (`getInterestedAngle`), wet-shake Z rolls
/// (`shake_angles = [head_z, mane_z, body_z, tail_z]`).
/// Returns `(head_parts_yxz, body_parts_zyx, tail_yxz)` matching `ModelWolf.render`:
/// `wolfHeadMain` and `wolfTail` use `renderWithRotation` (`Y-X-Z`), while `wolfBody`,
/// `wolfMane`, and `wolfLeg1..4` use standard `render` (`Z-Y-X`).
#[allow(clippy::too_many_arguments)]
fn build_posed_wolf_parts_full(
    anim: &PlayerAnimState,
    is_sitting: bool,
    is_angry: bool,
    tail_angle_rad: f32,
    begging_angle_rad: f32,
    shake_angles: [f32; 4],
) -> ([ModelBoxPart; 4], [ModelBoxPart; 6], ModelBoxPart) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let head_rz = begging_angle_rad + shake_angles[0];
    let phase = anim.limb_swing * 0.6662;
    let leg_a = if anim.limb_swing_amount == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_cos_f32(phase) * 1.4 * anim.limb_swing_amount
    };
    let leg_b = -leg_a;

    let head_pivot = [-1.0, 13.5, -7.0];
    let mut head = box64x32(0, 0, [-3.0, -3.0, -2.0], [6, 6, 4], 0.0, head_pivot);
    let mut ear_r = box64x32(16, 14, [-3.0, -5.0, 0.0], [2, 2, 1], 0.0, head_pivot);
    let mut ear_l = box64x32(16, 14, [1.0, -5.0, 0.0], [2, 2, 1], 0.0, head_pivot);
    let mut snout = box64x32(0, 10, [-1.5, 0.0, -5.0], [3, 3, 4], 0.0, head_pivot);
    for p in [&mut head, &mut ear_r, &mut ear_l, &mut snout] {
        p.rotate_x = head_rx;
        p.rotate_y = head_ry;
        p.rotate_z = head_rz;
    }

    let mut body = box64x32(18, 14, [-4.0, -2.0, -3.0], [6, 9, 6], 0.0, [0.0, 14.0, 2.0]);
    let mut mane = box64x32(21, 0, [-4.0, -3.0, -3.0], [8, 6, 7], 0.0, [-1.0, 14.0, -3.0]);
    let mut leg1 = box64x32(0, 18, [-1.0, 0.0, -1.0], [2, 8, 2], 0.0, [-2.5, 16.0, 7.0]);
    let mut leg2 = box64x32(0, 18, [-1.0, 0.0, -1.0], [2, 8, 2], 0.0, [0.5, 16.0, 7.0]);
    let mut leg3 = box64x32(0, 18, [-1.0, 0.0, -1.0], [2, 8, 2], 0.0, [-2.5, 16.0, -4.0]);
    let mut leg4 = box64x32(0, 18, [-1.0, 0.0, -1.0], [2, 8, 2], 0.0, [0.5, 16.0, -4.0]);
    let mut tail = box64x32(9, 18, [-1.0, 0.0, -1.0], [2, 8, 2], 0.0, [-1.0, 12.0, 8.0]);

    // ModelWolf.java:87-91: tail Y wag applies in BOTH standing and sitting unless angry.
    tail.rotate_y = if is_angry { 0.0 } else { leg_a };
    tail.rotate_x = tail_angle_rad;

    if is_sitting {
        // Exact vanilla 1.8.9 `ModelWolf.setLivingAnimations` sitting branch (`ModelWolf.java:93-107`).
        mane.pivot = [-1.0, 16.0, -3.0];
        mane.rotate_x = PI * 2.0 / 5.0;
        mane.rotate_y = 0.0;
        body.pivot = [0.0, 18.0, 0.0];
        body.rotate_x = FRAC_PI_4;
        tail.pivot = [-1.0, 21.0, 6.0];
        leg1.pivot = [-2.5, 22.0, 2.0];
        leg1.rotate_x = PI * 1.5;
        leg2.pivot = [0.5, 22.0, 2.0];
        leg2.rotate_x = PI * 1.5;
        leg3.rotate_x = 5.811_947;
        leg3.pivot = [-2.49, 17.0, -4.0];
        leg4.rotate_x = 5.811_947;
        leg4.pivot = [0.51, 17.0, -4.0];
    } else {
        body.rotate_x = FRAC_PI_2;
        mane.rotate_x = FRAC_PI_2;
        leg1.rotate_x = leg_a;
        leg2.rotate_x = leg_b;
        leg3.rotate_x = leg_b;
        leg4.rotate_x = leg_a;
    }

    // ModelWolf.java:124-127: wet shake Z rolls.
    mane.rotate_z = shake_angles[1];
    body.rotate_z = shake_angles[2];
    tail.rotate_z = shake_angles[3];

    ([head, ear_r, ear_l, snout], [body, mane, leg1, leg2, leg3, leg4], tail)
}

/// Vanilla 1.8.9 `ModelWolf` + `RenderWolf` (`64x32`) with full vanilla animation state:
/// sitting, angry tail lock, tail pitch (`getTailRotation()`), begging head tilt
/// (`getInterestedAngle`), wet-shake Z rolls (`[head_z, mane_z, body_z, tail_z]`),
/// wet-fur shading (`wet_shade` in `0.75..=1.0`), baby split scale, and `death_time` tip-over.
///
/// Uses exact `ModelWolf.java:59-81` Euler orders: `Y-X-Z` (`renderWithRotation`) on head parts
/// and tail, and standard `Z-Y-X` (`render`) on body, mane, and legs.
#[allow(clippy::too_many_arguments)]
pub fn build_wolf_mesh_full(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_sitting: bool,
    is_angry: bool,
    tail_angle_rad: f32,
    begging_angle_rad: f32,
    shake_angles: [f32; 4],
    wet_shade: f32,
    is_baby: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (heads, body_parts, tail) = build_posed_wolf_parts_full(
        anim,
        is_sitting,
        is_angry,
        tail_angle_rad,
        begging_angle_rad,
        shake_angles,
    );
    let base = mob_world_transform_variant(world_pos, anim, Vec3::ONE, death_time);
    let shade = wet_shade.clamp(0.0, 1.0);
    let color = tint_with_hurt([shade, shade, shade], 1.0, anim);
    if is_baby {
        let head_base =
            base * Mat4::from_translation(Vec3::new(0.0, 5.0 * MODEL_SCALE, 2.0 * MODEL_SCALE));
        let body_base = base
            * Mat4::from_scale(Vec3::splat(0.5))
            * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0));
        for p in &heads {
            append_part_yxz(p, head_base, color, vertices, indices);
        }
        for p in &body_parts {
            p.append_mesh(body_base, MODEL_SCALE, color, vertices, indices);
        }
        append_part_yxz(&tail, body_base, color, vertices, indices);
    } else {
        for p in &heads {
            append_part_yxz(p, base, color, vertices, indices);
        }
        for p in &body_parts {
            p.append_mesh(base, MODEL_SCALE, color, vertices, indices);
        }
        append_part_yxz(&tail, base, color, vertices, indices);
    }
}

/// Vanilla 1.8.9 `ModelWolf` (`64x32`) with explicit sitting, tail pitch (`getTailRotation()`),
/// begging head roll, and baby split scale support.
#[allow(clippy::too_many_arguments)]
pub fn build_wolf_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_sitting: bool,
    tail_angle_rad: f32,
    is_begging: bool,
    is_baby: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let begging_angle_rad = if is_begging { 0.35 } else { 0.0 };
    build_wolf_mesh_full(
        world_pos,
        anim,
        is_sitting,
        false,
        tail_angle_rad,
        begging_angle_rad,
        [0.0; 4],
        1.0,
        is_baby,
        0.0,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `ModelWolf` (`64x32`), supporting sitting pose (`anim.is_sneaking`) and `Y-X-Z`
/// Euler order (`ModelWolf.java:59-107`).
fn build_wolf_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_wolf_mesh_ex(world_pos, anim, anim.is_sneaking, PI / 5.0, false, false, vertices, indices);
}

/// Vanilla 1.8.9 `ModelSlime(16)` opaque inner body/face (`64x32`).
/// Render the translucent outer shell separately via [`build_slime_gel_mesh`] (`LayerSlimeGel`).
fn build_slime_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let inner_body = box64x32(0, 16, [-3.0, 17.0, -3.0], [6, 6, 6], 0.0, [0.0, 0.0, 0.0]);
    let right_eye = box64x32(32, 0, [-3.25, 18.0, -3.5], [2, 2, 2], 0.0, [0.0, 0.0, 0.0]);
    let left_eye = box64x32(32, 4, [1.25, 18.0, -3.5], [2, 2, 2], 0.0, [0.0, 0.0, 0.0]);
    let mouth = box64x32(32, 8, [0.0, 21.0, -3.5], [1, 1, 1], 0.0, [0.0, 0.0, 0.0]);

    append_parts(
        &[inner_body, right_eye, left_eye, mouth],
        world_pos,
        anim,
        1.0,
        vertices,
        indices,
    );
}

/// Vanilla 1.8.9 `LayerSlimeGel` (`ModelSlime(0)`) translucent outer gel shell (`64x32`).
pub fn build_slime_gel_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let outer_gel = box64x32(0, 0, [-4.0, 16.0, -4.0], [8, 8, 8], 0.0, [0.0, 0.0, 0.0]);
    append_parts(&[outer_gel], world_pos, anim, 1.0, vertices, indices);
}

/// Vanilla 1.8.9 `ModelMagmaCube` (`64x32`, `4x4x4` glowing core + 8 stacked `8x1x8` slices).
///
/// Matches `ModelMagmaCube.java:12-29` 1-to-1: slice `i` uses UV `(24, 10)` for `i == 2`,
/// `(24, 19)` for `i == 3`, and `(0, i)` for all other slices.
fn build_magma_cube_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let squish = crate::box_mesh::fast_sin_f32(anim.age_in_ticks * 0.2).max(0.0)
        * anim.limb_swing_amount
        * 2.0;
    let core = box64x32(0, 16, [-2.0, 18.0, -2.0], [4, 4, 4], 0.0, [0.0; 3]);
    let mut parts = [core; 9];
    for i in 0..8_u32 {
        let (u, v) = if i == 2 {
            (24, 10)
        } else if i == 3 {
            (24, 19)
        } else {
            (0, i)
        };
        let slice_y = -(4.0 - i as f32) * squish * 1.7;
        parts[(i + 1) as usize] = box64x32(
            u,
            v,
            [-4.0, (16 + i) as f32, -4.0],
            [8, 1, 8],
            0.0,
            [0.0, slice_y, 0.0],
        );
    }
    append_parts(&parts, world_pos, anim, 1.0, vertices, indices);
}

/// Vanilla 1.8.9 `ModelSquid` (`64x32`, `12x16x12` mantle + 8 radial `2x18x2` tentacles).
///
/// Matches `ModelSquid.java` 1-to-1:
/// - `squidBody`: `(0, 0)` box `(-6, -8, -6, 12, 16, 12)` at `rotationPointY = 8` (`24 + (-16)`)
/// - `squidTentacles[0..8]`: `(48, 0)` box `(-1, 0, -1, 2, 18, 2)` arranged in a radius-`5.0`
///   circle at `rotationPointY = 15` (`31 + (-16)`), `rotateAngleY = i * -TAU / 8 + PI / 2`,
///   and smoothly animated outward/inward `rotateAngleX` fanning with `age_in_ticks`.
///
/// Vertically grounds tentacle tips (`y_model = 33`) at `world_pos[1]` and pivots pitch/roll
/// around the squid's geometric midpoint (`+33/32 = +1.03125` blocks) so all 8 tentacles render
/// cleanly above ground/waterbed instead of clipping below `world_pos[1]`.
fn build_squid_mesh_with_angles(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    tentacle_pitch: f32,
    squid_pitch_deg: f32,
    squid_yaw_deg: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let body = box64x32(0, 0, [-6.0, -8.0, -6.0], [12, 16, 12], 0.0, [0.0, 8.0, 0.0]);
    let mut parts = [body; 9];
    for i in 0..8 {
        let angle = (i as f32) * TAU / 8.0;
        let (sa, ca) = crate::box_mesh::fast_sin_cos_f32(angle);
        let px = ca * 5.0;
        let pz = sa * 5.0;
        let mut tentacle = box64x32(48, 0, [-1.0, 0.0, -1.0], [2, 18, 2], 0.0, [px, 15.0, pz]);
        tentacle.rotate_y = (i as f32) * -TAU / 8.0 + FRAC_PI_2;
        tentacle.rotate_x = tentacle_pitch;
        parts[i + 1] = tentacle;
    }

    // Exact vanilla 1.8.9 `RenderSquid.rotateCorpse` (`RenderSquid.java:19-27`) +
    // `RendererLivingEntity.doRender` (does NOT call `super.rotateCorpse`, so no death Z tip-over):
    // T(world_pos) * T(0, 0.5, 0) * Ry(180 - body_yaw) * Rx(squid_pitch) * Ry(squid_yaw)
    // * T(0, -1.2, 0) * S(-1, -1, 1) * T(0, -1.5078125, 0).
    let squid_pitch_rad = squid_pitch_deg.to_radians();
    let squid_roll_rad = squid_yaw_deg.to_radians();
    let base = Mat4::from_translation(Vec3::new(
        world_pos[0],
        world_pos[1] + 0.5,
        world_pos[2],
    )) * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians())
        * crate::box_mesh::fast_rot_x(squid_pitch_rad)
        * crate::box_mesh::fast_rot_y(squid_roll_rad)
        * Mat4::from_translation(Vec3::new(0.0, -1.2, 0.0))
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0));
    let color = vertex_color(anim);
    for part in &parts {
        part.append_mesh(base, MODEL_SCALE, color, vertices, indices);
    }
}

fn build_squid_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    // Smooth continuous outward/inward tentacle fanning in [0.12, PI/4] matching EntitySquid thrust.
    let tentacle_pitch =
        0.12 + crate::box_mesh::fast_sin_f32(anim.age_in_ticks * 0.12).abs() * (FRAC_PI_4 - 0.12);
    let squid_yaw_deg = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg);
    build_squid_mesh_with_angles(
        world_pos,
        anim,
        tentacle_pitch,
        anim.head_pitch_deg,
        squid_yaw_deg,
        vertices,
        indices,
    );
}

// ============================================================================
// Distinct Mob Variant Textures, MobVariantVisual, and Variant Mesh Builder
// ============================================================================

/// Distinct vanilla 1.8.9 entity texture resolution including mob sub-variants
/// (`PigZombie`, `CaveSpider`, `Mooshroom`, `MagmaCube`, `Endermite`) and overlay layers
/// (`SheepFur`, `CreeperArmor`, `WolfCollar`) that are distinct from the 32 base [`MobTextureKey`] sheets.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ExtraEntityTexture {
    Base(MobTextureKey),
    /// `assets/minecraft/textures/entity/zombie_pigman.png` (`64×64`, mob ID `57`).
    PigZombie,
    /// `assets/minecraft/textures/entity/spider/cave_spider.png` (`64×32`, mob ID `59`).
    CaveSpider,
    /// `assets/minecraft/textures/entity/cow/mooshroom.png` (`64×32`, mob ID `96`).
    Mooshroom,
    /// `assets/minecraft/textures/entity/slime/magmacube.png` (`64×32`, mob ID `62`).
    MagmaCube,
    /// `assets/minecraft/textures/entity/endermite.png` (`64×32`, mob ID `67`).
    Endermite,
    /// `assets/minecraft/textures/entity/sheep/sheep_fur.png` (`64×32`, wool overlay).
    SheepFur,
    /// `assets/minecraft/textures/entity/creeper/creeper_armor.png` (`64×32`, charged aura).
    CreeperArmor,
    /// `assets/minecraft/textures/entity/wolf/wolf_collar.png` (`64×32`, tamed wolf collar).
    WolfCollar,
    /// `assets/minecraft/textures/entity/armorstand/wood.png` (`64×64`, Armor Stand `S0E` ID `78`).
    ArmorStand,
    /// `assets/minecraft/textures/entity/skeleton/wither_skeleton.png` (`64×32`, Wither Skeleton).
    WitherSkeleton,
}

impl ExtraEntityTexture {
    /// Canonical short asset key for texture lookup.
    #[must_use]
    pub const fn asset_key(self) -> &'static str {
        match self {
            Self::Base(k) => k.asset_key(),
            Self::PigZombie => "zombie_pigman",
            Self::CaveSpider => "cave_spider",
            Self::Mooshroom => "mooshroom",
            Self::MagmaCube => "magma_cube",
            Self::Endermite => "endermite",
            Self::SheepFur => "sheep_fur",
            Self::CreeperArmor => "creeper_armor",
            Self::WolfCollar => "wolf_collar",
            Self::ArmorStand => "armor_stand",
            Self::WitherSkeleton => "wither_skeleton",
        }
    }

    /// Exact vanilla 1.8.9 archive texture path inside `1.8.9.jar`.
    #[must_use]
    pub const fn texture_path(self) -> &'static str {
        match self {
            Self::PigZombie => "assets/minecraft/textures/entity/zombie_pigman.png",
            Self::CaveSpider => "assets/minecraft/textures/entity/spider/cave_spider.png",
            Self::Mooshroom => "assets/minecraft/textures/entity/cow/mooshroom.png",
            Self::MagmaCube => "assets/minecraft/textures/entity/slime/magmacube.png",
            Self::Endermite => "assets/minecraft/textures/entity/endermite.png",
            Self::SheepFur => "assets/minecraft/textures/entity/sheep/sheep_fur.png",
            Self::CreeperArmor => "assets/minecraft/textures/entity/creeper/creeper_armor.png",
            Self::WolfCollar => "assets/minecraft/textures/entity/wolf/wolf_collar.png",
            Self::ArmorStand => "assets/minecraft/textures/entity/armorstand/wood.png",
            Self::WitherSkeleton => "assets/minecraft/textures/entity/skeleton/wither_skeleton.png",
            Self::Base(k) => match k {
                MobTextureKey::Steve => "assets/minecraft/textures/entity/steve.png",
                MobTextureKey::Pig => "assets/minecraft/textures/entity/pig/pig.png",
                MobTextureKey::Cow => "assets/minecraft/textures/entity/cow/cow.png",
                MobTextureKey::Sheep => "assets/minecraft/textures/entity/sheep/sheep.png",
                MobTextureKey::Chicken => "assets/minecraft/textures/entity/chicken.png",
                MobTextureKey::Creeper => "assets/minecraft/textures/entity/creeper/creeper.png",
                MobTextureKey::Zombie => "assets/minecraft/textures/entity/zombie/zombie.png",
                MobTextureKey::Skeleton => "assets/minecraft/textures/entity/skeleton/skeleton.png",
                MobTextureKey::Spider => "assets/minecraft/textures/entity/spider/spider.png",
                MobTextureKey::Enderman => "assets/minecraft/textures/entity/enderman/enderman.png",
                MobTextureKey::Villager => "assets/minecraft/textures/entity/villager/villager.png",
                MobTextureKey::Wolf => "assets/minecraft/textures/entity/wolf/wolf.png",
                MobTextureKey::Slime => "assets/minecraft/textures/entity/slime/slime.png",
                MobTextureKey::Squid => "assets/minecraft/textures/entity/squid.png",
                MobTextureKey::Horse => "assets/minecraft/textures/entity/horse/horse_brown.png",
                MobTextureKey::IronGolem => "assets/minecraft/textures/entity/iron_golem.png",
                MobTextureKey::Blaze => "assets/minecraft/textures/entity/blaze.png",
                MobTextureKey::Ghast => "assets/minecraft/textures/entity/ghast/ghast.png",
                MobTextureKey::Witch => "assets/minecraft/textures/entity/witch.png",
                MobTextureKey::Silverfish => "assets/minecraft/textures/entity/silverfish.png",
                MobTextureKey::Bat => "assets/minecraft/textures/entity/bat.png",
                MobTextureKey::Ocelot => "assets/minecraft/textures/entity/cat/ocelot.png",
                MobTextureKey::Rabbit => "assets/minecraft/textures/entity/rabbit/brown.png",
                MobTextureKey::Snowman => "assets/minecraft/textures/entity/snowman.png",
                MobTextureKey::Wither => "assets/minecraft/textures/entity/wither/wither.png",
                MobTextureKey::Guardian => "assets/minecraft/textures/entity/guardian.png",
                MobTextureKey::EnderDragon => {
                    "assets/minecraft/textures/entity/enderdragon/dragon.png"
                }
                MobTextureKey::Boat => "assets/minecraft/textures/entity/boat.png",
                MobTextureKey::Minecart => "assets/minecraft/textures/entity/minecart.png",
                MobTextureKey::Arrow => "assets/minecraft/textures/entity/arrow.png",
                MobTextureKey::ChestNormal => "assets/minecraft/textures/entity/chest/normal.png",
                MobTextureKey::Sign => "assets/minecraft/textures/entity/sign.png",
            },
        }
    }

    /// Exact vanilla 1.8.9 texture sheet dimensions `(width, height)` in pixels.
    #[must_use]
    pub const fn texture_dimensions(self) -> (f32, f32) {
        match self {
            Self::Base(k) => k.texture_dimensions(),
            Self::PigZombie | Self::ArmorStand => (MOB_TEX_WIDTH, MOB_TEX_HEIGHT_64),
            Self::CaveSpider
            | Self::Mooshroom
            | Self::MagmaCube
            | Self::Endermite
            | Self::SheepFur
            | Self::CreeperArmor
            | Self::WolfCollar
            | Self::WitherSkeleton => (MOB_TEX_WIDTH, MOB_TEX_HEIGHT_32),
        }
    }

    /// Fallback compatible [`MobTextureKey`] for 32-key render pipelines.
    #[must_use]
    pub const fn base_key(self) -> MobTextureKey {
        match self {
            Self::Base(k) => k,
            Self::PigZombie => MobTextureKey::Zombie,
            Self::CaveSpider => MobTextureKey::Spider,
            Self::Mooshroom => MobTextureKey::Cow,
            Self::MagmaCube => MobTextureKey::Slime,
            Self::Endermite => MobTextureKey::Silverfish,
            Self::SheepFur => MobTextureKey::Sheep,
            Self::CreeperArmor => MobTextureKey::Creeper,
            Self::WolfCollar => MobTextureKey::Wolf,
            Self::ArmorStand => MobTextureKey::ChestNormal,
            Self::WitherSkeleton => MobTextureKey::Skeleton,
        }
    }
}

/// Maps a vanilla 1.8.9 `S0EPacketSpawnObject` ID to its exact [`ExtraEntityTexture`]
/// (resolving Armor Stand `78` to `ExtraEntityTexture::ArmorStand` `wood.png` `64×64`).
#[must_use]
pub const fn object_extra_texture(obj_type: u8) -> ExtraEntityTexture {
    match obj_type {
        OBJ_ID_ARMOR_STAND => ExtraEntityTexture::ArmorStand,
        _ => ExtraEntityTexture::Base(object_texture_key(obj_type)),
    }
}

/// Maps every vanilla 1.8.9 mob type ID to its exact distinct [`ExtraEntityTexture`], giving
/// `PigZombie` (`57`), `CaveSpider` (`59`), `Mooshroom` (`96`), `MagmaCube` (`62`), and
/// `Endermite` (`67`) their real distinct vanilla textures instead of parent mob textures.
#[must_use]
pub const fn mob_extra_texture(mob_type: u8) -> ExtraEntityTexture {
    match mob_type {
        MOB_ID_PIG_ZOMBIE => ExtraEntityTexture::PigZombie,
        MOB_ID_CAVE_SPIDER => ExtraEntityTexture::CaveSpider,
        MOB_ID_MOOSHROOM => ExtraEntityTexture::Mooshroom,
        MOB_ID_MAGMA_CUBE => ExtraEntityTexture::MagmaCube,
        MOB_ID_ENDERMITE => ExtraEntityTexture::Endermite,
        _ => ExtraEntityTexture::Base(mob_texture_key(mob_type)),
    }
}

/// Exact vanilla 1.8.9 `EntitySheep.DYE_TO_RGB` table for all 16 `EnumDyeColor` metadata indices
/// (`0` = White through `15` = Black).
pub const SHEEP_DYE_RGB: [[f32; 3]; 16] = [
    [1.0, 1.0, 1.0],       // 0: White
    [0.85, 0.5, 0.2],      // 1: Orange
    [0.7, 0.3, 0.85],      // 2: Magenta
    [0.4, 0.6, 0.85],      // 3: Light Blue
    [0.9, 0.9, 0.2],       // 4: Yellow
    [0.5, 0.8, 0.1],       // 5: Lime
    [0.95, 0.5, 0.65],     // 6: Pink
    [0.3, 0.3, 0.3],       // 7: Gray
    [0.6, 0.6, 0.6],       // 8: Silver / Light Gray
    [0.3, 0.5, 0.6],       // 9: Cyan
    [0.5, 0.25, 0.7],      // 10: Purple
    [0.2, 0.3, 0.7],       // 11: Blue
    [0.4, 0.3, 0.2],       // 12: Brown
    [0.4, 0.5, 0.2],       // 13: Green
    [0.6, 0.2, 0.2],       // 14: Red
    [0.1, 0.1, 0.1],       // 15: Black
];

/// Look up the vanilla 1.8.9 RGB fleece tint for sheep dye metadata `0..=15`.
#[inline]
#[must_use]
pub const fn sheep_dye_rgb(dye_meta: u8) -> [f32; 3] {
    SHEEP_DYE_RGB[(dye_meta & 0x0F) as usize]
}

/// Visual state modifiers for rendering mob variants (babies, slime/magma cube size, dyed/sheared
/// sheep wool, swelling/charged creepers, wolf collar tint, and sideways death tip-over).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MobVariantVisual {
    /// Renders baby mob proportions (full / `0.75x` head, `0.5x` body and limbs).
    pub is_baby: bool,
    /// Slime / MagmaCube size (`1` = small, `2` = medium, `4` = large; `0` clamped to `1`).
    pub slime_size: u8,
    /// Interpolated `EntitySlime.squishFactor` for jump stretch/land squash (`RenderSlime` / `ModelMagmaCube`).
    pub slime_squish: f32,
    /// Optional RGB fleece tint for sheep (`SHEEP_DYE_RGB[meta]`); defaults to white `[1, 1, 1]`.
    pub sheep_wool_rgb: Option<[f32; 3]>,
    /// When `true`, omits the fluffy `ModelSheep1` wool coat so the sheared body shows.
    pub sheep_sheared: bool,
    /// Creeper fuse inflation progress in `0.0..=1.0` (`EntityCreeper.getCreeperFlashIntensity`).
    pub creeper_swell: f32,
    /// When `true`, emits the inflated `+2.0` px charged creeper lightning aura shell.
    pub creeper_charged: bool,
    /// Optional RGB collar tint for tamed wolves (`None` = untamed, no collar emitted).
    pub wolf_collar_rgb: Option<[f32; 3]>,
    /// Elapsed death ticks (`0.0..=20.0`), rotating the mob sideways up to `90°` around local Z.
    pub death_time: f32,
    /// Sheep grass-eating head Y-drop fraction `0.0..=1.0` (`EntitySheep.getHeadRotationPointY`).
    pub sheep_head_y_drop: f32,
    /// Optional explicit Squid tentacle spread angle in radians (driven by `EntitySquid.squidRotation` / S19 opcode 19).
    pub squid_tentacle_angle: Option<f32>,
    /// Optional explicit `EntitySquid.squidPitch` (degrees) for `RenderSquid.rotateCorpse` (`Rx`).
    pub squid_pitch_deg: Option<f32>,
    /// Optional explicit `EntitySquid.squidYaw` (degrees) for `RenderSquid.rotateCorpse` (`Ry`).
    pub squid_yaw_deg: Option<f32>,
    /// Optional explicit `RenderChicken.handleRotationFloat` wing flap angle in radians.
    pub chicken_wing_flap: Option<f32>,
}

impl Default for MobVariantVisual {
    fn default() -> Self {
        Self {
            is_baby: false,
            slime_size: 1,
            slime_squish: 0.0,
            sheep_wool_rgb: None,
            sheep_sheared: false,
            creeper_swell: 0.0,
            creeper_charged: false,
            wolf_collar_rgb: None,
            death_time: 0.0,
            sheep_head_y_drop: 0.0,
            squid_tentacle_angle: None,
            squid_pitch_deg: None,
            squid_yaw_deg: None,
            chicken_wing_flap: None,
        }
    }
}

/// Computes exact vanilla `RendererLivingEntity.rotateCorpse` (`RendererLivingEntity.java:340-347`)
/// death roll in degrees (`0.0..=max_deg`) from `death_time` and `getDeathMaxRotation` (`90.0`
/// default; `180.0` for arthropods: Spider, CaveSpider, Silverfish, Endermite).
#[inline]
#[must_use]
pub fn death_tip_angle_max_deg(death_time: f32, max_deg: f32) -> f32 {
    if !death_time.is_finite() || death_time <= 1.0 {
        return 0.0;
    }
    let f = (((death_time - 1.0).max(0.0) / 20.0) * 1.6).sqrt().min(1.0);
    f * max_deg
}

/// Exact vanilla `getDeathMaxRotation` (`180.0°` for `Spider`, `CaveSpider`, `Silverfish`, and
/// `Endermite` per `RenderSpider.java:16-18`, `RenderSilverfish.java:14-16`,
/// `RenderEndermite.java:14-16`; `90.0°` for all other living mobs).
#[inline]
const fn mob_death_max_rotation_deg(mob_type: u8) -> f32 {
    match mob_type {
        MOB_ID_SPIDER | MOB_ID_CAVE_SPIDER | MOB_ID_SILVERFISH | MOB_ID_ENDERMITE => 180.0,
        _ => 90.0,
    }
}

/// Computes `RendererLivingEntity.rotateCorpse` root matrix with optional `death_time` 90° tip-over
/// and non-uniform pre-render scale (`scale_vec`, e.g., creeper swelling or slime sizing).
#[inline]
fn mob_world_transform_variant(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    scale_vec: Vec3,
    death_time: f32,
) -> Mat4 {
    let death_deg = player::death_tip_angle_deg(death_time);
    if death_deg <= 0.0 {
        let (s, c) = crate::box_mesh::fast_sin_cos_f32((180.0 - anim.body_yaw_deg).to_radians());
        return Mat4::from_cols(
            glam::Vec4::new(-scale_vec.x * c, 0.0, scale_vec.x * s, 0.0),
            glam::Vec4::new(0.0, -scale_vec.y, 0.0, 0.0),
            glam::Vec4::new(scale_vec.z * s, 0.0, scale_vec.z * c, 0.0),
            glam::Vec4::new(
                world_pos[0],
                world_pos[1] - scale_vec.y * LIVING_ENTITY_Y_OFFSET,
                world_pos[2],
                1.0,
            ),
        );
    }
    let mut m = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians());
    m *= crate::box_mesh::fast_rot_z(death_deg.to_radians());
    m * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_scale(scale_vec)
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0))
}

/// Computes exact vanilla `RenderCreeper.preRenderCallback` `(scale_xz, scale_y)` factors from
/// `creeper_swell` in `0.0..=1.0`:
/// `f1 = 1.0 + sin(f * 100.0) * f * 0.01`, `scale_xz = (1 + f^4 * 0.4) * f1`,
/// `scale_y = (1 + f^4 * 0.1) / f1`.
#[inline]
#[must_use]
pub fn creeper_swell_scales(creeper_swell: f32) -> (f32, f32) {
    let f = creeper_swell.clamp(0.0, 1.0);
    if f <= 0.0 {
        return (1.0, 1.0);
    }
    let f1 = 1.0 + crate::box_mesh::fast_sin_f32(f * 100.0) * f * 0.01;
    let f2 = f * f;
    let f4 = f2 * f2;
    let scale_xz = (1.0 + f4 * 0.4) * f1;
    let scale_y = (1.0 + f4 * 0.1) / f1;
    (scale_xz, scale_y)
}

#[inline]
fn tint_with_hurt(rgb: [f32; 3], alpha: f32, anim: &PlayerAnimState) -> [f32; 4] {
    if anim.hurt_flash {
        [
            rgb[0] * HURT_FLASH_COLOR[0],
            rgb[1] * HURT_FLASH_COLOR[1],
            rgb[2] * HURT_FLASH_COLOR[2],
            alpha,
        ]
    } else {
        [rgb[0], rgb[1], rgb[2], alpha]
    }
}

/// Appends head parts and body/limb parts applying exact vanilla baby scaling when `is_baby` is true:
/// - `biped_head_scale = true`: head scaled `0.75x` (`ModelBiped.render` for Zombie/Skeleton/Villager)
/// - `biped_head_scale = false`: head kept at `1.0x` (`ModelQuadruped.render` for Pig/Cow/Sheep/Chicken/Wolf)
/// - body & limbs scaled `0.5x` and translated down by `24 * MODEL_SCALE` so feet stay grounded.
#[allow(clippy::too_many_arguments)]
fn append_parts_baby_aware(
    head_parts: &[ModelBoxPart],
    body_parts: &[ModelBoxPart],
    base: Mat4,
    is_baby: bool,
    biped_head_scale: bool,
    child_y_offset: f32,
    child_z_offset: f32,
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    if !is_baby {
        for p in head_parts {
            p.append_mesh(base, MODEL_SCALE, color, vertices, indices);
        }
        for p in body_parts {
            p.append_mesh(base, MODEL_SCALE, color, vertices, indices);
        }
        return;
    }

    let head_base = if biped_head_scale {
        // ModelBiped.java:70-75: head scale = 0.75, translate(0, 16 * scale, 0) before head.
        base * Mat4::from_scale(Vec3::splat(0.75))
            * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0))
    } else {
        // ModelQuadruped.java:46-48: head full 1.0 scale, translate(0, childYOffset*scale, childZOffset*scale).
        base * Mat4::from_translation(Vec3::new(
            0.0,
            child_y_offset * MODEL_SCALE,
            child_z_offset * MODEL_SCALE,
        ))
    };

    let body_base = base
        * Mat4::from_scale(Vec3::splat(0.5))
        * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0));

    for p in head_parts {
        p.append_mesh(head_base, MODEL_SCALE, color, vertices, indices);
    }
    for p in body_parts {
        p.append_mesh(body_base, MODEL_SCALE, color, vertices, indices);
    }
}

/// Applies post-hoc world-space `death_time` tip-over (`max_death_deg` = `90°` default or `180°`
/// for arthropods) and optional uniform `0.5x` baby shrink around `world_pos` to vertices appended
/// in `start_vert..vertices.len()`.
fn transform_appended_range_around_pos(
    world_pos: [f32; 3],
    body_yaw_deg: f32,
    is_baby: bool,
    death_time: f32,
    max_death_deg: f32,
    vertices: &mut [EntityVertex],
) {
    let death_deg = death_tip_angle_max_deg(death_time, max_death_deg);
    if !is_baby && death_deg <= 0.0 {
        return;
    }

    let origin = Vec3::from(world_pos);
    let yaw_rad = (180.0 - body_yaw_deg).to_radians();
    let mut local_xform = Mat4::IDENTITY;
    if death_deg > 0.0 {
        local_xform *= crate::box_mesh::fast_rot_y(yaw_rad)
            * crate::box_mesh::fast_rot_z(death_deg.to_radians())
            * crate::box_mesh::fast_rot_y(-yaw_rad);
    }
    if is_baby {
        local_xform *= Mat4::from_scale(Vec3::splat(0.5));
    }

    for v in vertices {
        let rel = Vec3::from(v.pos) - origin;
        v.pos = (origin + local_xform.transform_point3(rel)).to_array();
        v.normal = local_xform
            .transform_vector3(Vec3::from(v.normal))
            .normalize_or_zero()
            .to_array();
    }
}

/// Builds and appends animated Minecraft 1.8.9 mob geometry with full variant visuals:
/// - Baby mob proportions (larger head `1.0x`/`0.75x`, `0.5x` body/limbs)
/// - Slime & MagmaCube `slime_size` scaling + translucent outer gel layer (and 8-slice `ModelMagmaCube`)
/// - Creeper swelling (`RenderCreeper.preRenderCallback`) & charged creeper aura
/// - Sheep dyed 16-color wool coat (`ModelSheep1`) & sheared state
/// - Wolf dyed collar
/// - Sideways `90°` (or arthropod `180°`) death tip-over (`death_time`)
///
/// Returns the exact distinct [`ExtraEntityTexture`] (`PigZombie`, `CaveSpider`, `Mooshroom`,
/// `MagmaCube`, `Endermite`, or `Base(MobTextureKey)`).
pub fn build_mob_mesh_with_variant(
    mob_type: u8,
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    variant: &MobVariantVisual,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> ExtraEntityTexture {
    let tex = mob_extra_texture(mob_type);
    let start_vert = vertices.len();

    if build_extra_mob_mesh(mob_type, world_pos, anim, vertices, indices) {
        transform_appended_range_around_pos(
            world_pos,
            anim.body_yaw_deg,
            variant.is_baby,
            variant.death_time,
            mob_death_max_rotation_deg(mob_type),
            &mut vertices[start_vert..],
        );
        return tex;
    }

    let color = vertex_color(anim);
    match mob_type {
        MOB_ID_PIG => {
            let (head_rx, head_ry) = head_angles_rad(anim);
            let leg_a = if anim.limb_swing_amount != 0.0 {
                crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount
            } else {
                0.0
            };
            let leg_b = -leg_a;

            let mut head = box64x32(0, 0, [-4.0, -4.0, -8.0], [8, 8, 8], 0.0, [0.0, 12.0, -6.0]);
            head.rotate_x = head_rx;
            head.rotate_y = head_ry;
            let mut snout = box64x32(16, 16, [-2.0, 0.0, -9.0], [4, 3, 1], 0.0, [0.0, 12.0, -6.0]);
            snout.rotate_x = head_rx;
            snout.rotate_y = head_ry;

            let mut body = box64x32(28, 8, [-5.0, -10.0, -7.0], [10, 16, 8], 0.0, [0.0, 11.0, 2.0]);
            body.rotate_x = FRAC_PI_2;
            let mut leg1 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [-3.0, 18.0, 7.0]);
            let mut leg2 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [3.0, 18.0, 7.0]);
            let mut leg3 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [-3.0, 18.0, -5.0]);
            let mut leg4 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [3.0, 18.0, -5.0]);
            leg1.rotate_x = leg_a;
            leg2.rotate_x = leg_b;
            leg3.rotate_x = leg_b;
            leg4.rotate_x = leg_a;

            let base = mob_world_transform_variant(world_pos, anim, Vec3::ONE, variant.death_time);
            append_parts_baby_aware(
                &[head, snout],
                &[body, leg1, leg2, leg3, leg4],
                base,
                variant.is_baby,
                false,
                4.0,
                4.0,
                color,
                vertices,
                indices,
            );
        }
        MOB_ID_COW | MOB_ID_MOOSHROOM => {
            let (head_rx, head_ry) = head_angles_rad(anim);
            let leg_a = if anim.limb_swing_amount != 0.0 {
                crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount
            } else {
                0.0
            };
            let leg_b = -leg_a;

            let mut head = box64x32(0, 0, [-4.0, -4.0, -6.0], [8, 8, 6], 0.0, [0.0, 4.0, -8.0]);
            head.rotate_x = head_rx;
            head.rotate_y = head_ry;
            let mut horn_r = box64x32(22, 0, [-5.0, -5.0, -4.0], [1, 3, 1], 0.0, [0.0, 4.0, -8.0]);
            horn_r.rotate_x = head_rx;
            horn_r.rotate_y = head_ry;
            let mut horn_l = box64x32(22, 0, [4.0, -5.0, -4.0], [1, 3, 1], 0.0, [0.0, 4.0, -8.0]);
            horn_l.rotate_x = head_rx;
            horn_l.rotate_y = head_ry;

            let mut body = box64x32(18, 4, [-6.0, -10.0, -7.0], [12, 18, 10], 0.0, [0.0, 5.0, 2.0]);
            body.rotate_x = FRAC_PI_2;
            let mut udder = box64x32(52, 0, [-2.0, 2.0, -8.0], [4, 6, 1], 0.0, [0.0, 5.0, 2.0]);
            udder.rotate_x = FRAC_PI_2;
            let mut leg1 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-4.0, 12.0, 7.0]);
            let mut leg2 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [4.0, 12.0, 7.0]);
            let mut leg3 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-4.0, 12.0, -6.0]);
            let mut leg4 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [4.0, 12.0, -6.0]);
            leg1.rotate_x = leg_a;
            leg2.rotate_x = leg_b;
            leg3.rotate_x = leg_b;
            leg4.rotate_x = leg_a;

            // Exact ModelCow.java:23: childYOffset = 8.0, childZOffset = 6.0.
            let base = mob_world_transform_variant(world_pos, anim, Vec3::ONE, variant.death_time);
            append_parts_baby_aware(
                &[head, horn_r, horn_l],
                &[body, udder, leg1, leg2, leg3, leg4],
                base,
                variant.is_baby,
                false,
                8.0,
                6.0,
                color,
                vertices,
                indices,
            );
        }
        MOB_ID_SHEEP => {
            let (head_rx, head_ry) = head_angles_rad(anim);
            let leg_a = if anim.limb_swing_amount != 0.0 {
                crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount
            } else {
                0.0
            };
            let leg_b = -leg_a;

            let mut head = box64x32(
                0,
                0,
                [-3.0, -4.0, -6.0],
                [6, 6, 8],
                0.0,
                [0.0, 6.0 + variant.sheep_head_y_drop * 9.0, -8.0],
            );
            head.rotate_x = head_rx;
            head.rotate_y = head_ry;
            let mut body = box64x32(28, 8, [-4.0, -10.0, -7.0], [8, 16, 6], 0.0, [0.0, 5.0, 2.0]);
            body.rotate_x = FRAC_PI_2;
            let mut leg1 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-3.0, 12.0, 7.0]);
            let mut leg2 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [3.0, 12.0, 7.0]);
            let mut leg3 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-3.0, 12.0, -5.0]);
            let mut leg4 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [3.0, 12.0, -5.0]);
            leg1.rotate_x = leg_a;
            leg2.rotate_x = leg_b;
            leg3.rotate_x = leg_b;
            leg4.rotate_x = leg_a;

            let base = mob_world_transform_variant(world_pos, anim, Vec3::ONE, variant.death_time);
            append_parts_baby_aware(
                &[head],
                &[body, leg1, leg2, leg3, leg4],
                base,
                variant.is_baby,
                false,
                8.0,
                4.0,
                color,
                vertices,
                indices,
            );

            // Wool renders exclusively via dedicated `build_sheep_wool_layer_mesh` (`sheep_fur.png`)
            // so wool cuboids are never baked onto `sheep.png`.
        }
        MOB_ID_CHICKEN => {
            let (head_rx, head_ry) = head_angles_rad(anim);
            let phase = anim.limb_swing * 0.6662;
            let wing_flap = variant.chicken_wing_flap.unwrap_or(0.0);

            let mut head = box64x32(0, 0, [-2.0, -6.0, -2.0], [4, 6, 3], 0.0, [0.0, 15.0, -4.0]);
            head.rotate_x = head_rx;
            head.rotate_y = head_ry;
            let mut bill = box64x32(14, 0, [-2.0, -4.0, -4.0], [4, 2, 2], 0.0, [0.0, 15.0, -4.0]);
            bill.rotate_x = head_rx;
            bill.rotate_y = head_ry;
            let mut chin = box64x32(14, 4, [-1.0, -2.0, -3.0], [2, 2, 2], 0.0, [0.0, 15.0, -4.0]);
            chin.rotate_x = head_rx;
            chin.rotate_y = head_ry;

            let mut body = box64x32(0, 9, [-3.0, -4.0, -3.0], [6, 8, 6], 0.0, [0.0, 16.0, 0.0]);
            body.rotate_x = FRAC_PI_2;
            let mut r_leg = box64x32(26, 0, [-1.0, 0.0, -3.0], [3, 5, 3], 0.0, [-2.0, 19.0, 1.0]);
            let mut l_leg = box64x32(26, 0, [-1.0, 0.0, -3.0], [3, 5, 3], 0.0, [1.0, 19.0, 1.0]);
            let leg_a = if anim.limb_swing_amount != 0.0 {
                crate::box_mesh::fast_cos_f32(phase) * 1.4 * anim.limb_swing_amount
            } else {
                0.0
            };
            r_leg.rotate_x = leg_a;
            l_leg.rotate_x = -leg_a;
            let mut r_wing = box64x32(24, 13, [0.0, 0.0, -3.0], [1, 4, 6], 0.0, [-4.0, 13.0, 0.0]);
            let mut l_wing = box64x32(24, 13, [-1.0, 0.0, -3.0], [1, 4, 6], 0.0, [4.0, 13.0, 0.0]);
            r_wing.rotate_z = wing_flap;
            l_wing.rotate_z = -wing_flap;

            let base = mob_world_transform_variant(world_pos, anim, Vec3::ONE, variant.death_time);
            append_parts_baby_aware(
                &[head, bill, chin],
                &[body, r_leg, l_leg, r_wing, l_wing],
                base,
                variant.is_baby,
                false,
                5.0,
                2.0,
                color,
                vertices,
                indices,
            );
        }
        MOB_ID_CREEPER => {
            let (head_rx, head_ry) = head_angles_rad(anim);
            let leg_a = if anim.limb_swing_amount != 0.0 {
                crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount
            } else {
                0.0
            };
            let leg_b = -leg_a;

            let (s_xz, s_y) = creeper_swell_scales(variant.creeper_swell);
            let base = mob_world_transform_variant(
                world_pos,
                anim,
                Vec3::new(s_xz, s_y, s_xz),
                variant.death_time,
            );

            let build_creeper_parts = |inflate: f32| -> [ModelBoxPart; 6] {
                let mut head =
                    box64x32(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], inflate, [0.0, 6.0, 0.0]);
                head.rotate_x = head_rx;
                head.rotate_y = head_ry;
                let body =
                    box64x32(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], inflate, [0.0, 6.0, 0.0]);
                let mut leg1 =
                    box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], inflate, [-2.0, 18.0, 4.0]);
                let mut leg2 =
                    box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], inflate, [2.0, 18.0, 4.0]);
                let mut leg3 =
                    box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], inflate, [-2.0, 18.0, -4.0]);
                let mut leg4 =
                    box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], inflate, [2.0, 18.0, -4.0]);
                leg1.rotate_x = leg_a;
                leg2.rotate_x = leg_b;
                leg3.rotate_x = leg_b;
                leg4.rotate_x = leg_a;
                [head, body, leg1, leg2, leg3, leg4]
            };

            let parts = build_creeper_parts(0.0);
            for p in &parts {
                p.append_mesh(base, MODEL_SCALE, color, vertices, indices);
            }
            // Charged aura renders exclusively via dedicated `build_creeper_armor_layer_mesh`
            // (`creeper_armor.png`) so it is never baked onto `creeper.png`.
        }
        MOB_ID_SKELETON => {
            let model = build_posed_skeleton_model(anim);
            let base = mob_world_transform_variant(world_pos, anim, Vec3::ONE, variant.death_time);
            if variant.is_baby {
                let head_base = base
                    * Mat4::from_scale(Vec3::splat(0.75))
                    * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0));
                let body_base = base
                    * Mat4::from_scale(Vec3::splat(0.5))
                    * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0));
                model.head.append_mesh(head_base, MODEL_SCALE, color, vertices, indices);
                append_part_double_sided(&model.body, body_base, color, vertices, indices);
                model.right_arm.append_mesh(body_base, MODEL_SCALE, color, vertices, indices);
                model.left_arm.append_mesh(body_base, MODEL_SCALE, color, vertices, indices);
                model.right_leg.append_mesh(body_base, MODEL_SCALE, color, vertices, indices);
                model.left_leg.append_mesh(body_base, MODEL_SCALE, color, vertices, indices);
                model.headwear.append_mesh(head_base, MODEL_SCALE, color, vertices, indices);
            } else {
                model.head.append_mesh(base, MODEL_SCALE, color, vertices, indices);
                append_part_double_sided(&model.body, base, color, vertices, indices);
                model.right_arm.append_mesh(base, MODEL_SCALE, color, vertices, indices);
                model.left_arm.append_mesh(base, MODEL_SCALE, color, vertices, indices);
                model.right_leg.append_mesh(base, MODEL_SCALE, color, vertices, indices);
                model.left_leg.append_mesh(base, MODEL_SCALE, color, vertices, indices);
                model.headwear.append_mesh(base, MODEL_SCALE, color, vertices, indices);
            }
        }
        MOB_ID_ZOMBIE | MOB_ID_PIG_ZOMBIE | MOB_ID_GIANT => {
            let render_scale = if mob_type == MOB_ID_GIANT { 6.0 } else { 1.0 };
            let mut model = ModelBiped {
                head: box64x64(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0, 0.0, 0.0]),
                headwear: box64x64(32, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.5, [0.0, 0.0, 0.0]),
                body: box64x64(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 0.0, [0.0, 0.0, 0.0]),
                right_arm: box64x64(40, 16, [-3.0, -2.0, -2.0], [4, 12, 4], 0.0, [-5.0, 2.0, 0.0]),
                left_arm: box64x64(40, 16, [-1.0, -2.0, -2.0], [4, 12, 4], 0.0, [5.0, 2.0, 0.0])
                    .with_mirror(true),
                right_leg: box64x64(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-1.9, 12.0, 0.0]),
                left_leg: box64x64(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [1.9, 12.0, 0.0])
                    .with_mirror(true),
            };
            model.set_rotation_angles(anim);
            apply_zombie_arm_angles(&mut model, anim);

            let base = mob_world_transform_variant(
                world_pos,
                anim,
                Vec3::splat(render_scale),
                variant.death_time,
            );
            append_parts_baby_aware(
                &[model.head, model.headwear],
                &[model.body, model.right_arm, model.left_arm, model.right_leg, model.left_leg],
                base,
                variant.is_baby && mob_type != MOB_ID_GIANT,
                true,
                0.0,
                0.0,
                color,
                vertices,
                indices,
            );
        }
        MOB_ID_WOLF => {
            build_wolf_mesh_full(
                world_pos,
                anim,
                anim.is_sneaking,
                false,
                PI / 5.0,
                0.0,
                [0.0; 4],
                1.0,
                variant.is_baby,
                variant.death_time,
                vertices,
                indices,
            );
            // Wolf collar renders exclusively via dedicated `build_wolf_collar_layer_mesh`
            // (`wolf_collar.png`) so it is never baked onto `wolf.png`.
        }
        MOB_ID_SLIME => {
            // Exact vanilla `RenderSlime.preRenderCallback`:
            // `f2 = squish / (size * 0.5 + 1.0); f3 = 1.0 / (f2 + 1.0); scale(f3*size, size/f3, f3*size)`
            let size = variant.slime_size.max(1) as f32;
            let f2 = variant.slime_squish / (size * 0.5 + 1.0);
            let f3 = (1.0 / (f2 + 1.0).max(0.1)).clamp(0.4, 2.5);
            let scale = Vec3::new(f3 * size, (1.0 / f3) * size, f3 * size);
            let base = mob_world_transform_variant(world_pos, anim, scale, variant.death_time);
            let inner_body = box64x32(0, 16, [-3.0, 17.0, -3.0], [6, 6, 6], 0.0, [0.0; 3]);
            let right_eye = box64x32(32, 0, [-3.25, 18.0, -3.5], [2, 2, 2], 0.0, [0.0; 3]);
            let left_eye = box64x32(32, 4, [1.25, 18.0, -3.5], [2, 2, 2], 0.0, [0.0; 3]);
            let mouth = box64x32(32, 8, [0.0, 21.0, -3.5], [1, 1, 1], 0.0, [0.0; 3]);
            for p in [&inner_body, &right_eye, &left_eye, &mouth] {
                p.append_mesh(base, MODEL_SCALE, color, vertices, indices);
            }
        }
        MOB_ID_MAGMA_CUBE => {
            // Exact vanilla `RenderMagmaCube.preRenderCallback` (`RenderMagmaCube.java:19-25`) +
            // `ModelMagmaCube` (8 stacked horizontal slices + glowing core).
            let size = variant.slime_size.max(1) as f32;
            let f2 = variant.slime_squish / (size * 0.5 + 1.0);
            let f3 = (1.0 / (f2 + 1.0).max(0.1)).clamp(0.4, 2.5);
            let scale = Vec3::new(f3 * size, (1.0 / f3) * size, f3 * size);
            let base = mob_world_transform_variant(world_pos, anim, scale, variant.death_time);
            let squish = variant.slime_squish.max(0.0);

            let core = box64x32(0, 16, [-2.0, 18.0, -2.0], [4, 4, 4], 0.0, [0.0; 3]);
            core.append_mesh(base, MODEL_SCALE, color, vertices, indices);

            for i in 0..8_u32 {
                let (u, v) = if i == 2 {
                    (24, 10)
                } else if i == 3 {
                    (24, 19)
                } else {
                    // Exact ModelMagmaCube.java:14: var3 = var1 (keeps max V <= 28/32 <= 1.0).
                    (0, i)
                };
                let slice_y = -(4.0 - i as f32) * squish * 1.7;
                let slice = box64x32(
                    u,
                    v,
                    [-4.0, (16 + i) as f32, -4.0],
                    [8, 1, 8],
                    0.0,
                    [0.0, slice_y, 0.0],
                );
                slice.append_mesh(base, MODEL_SCALE, color, vertices, indices);
            }
        }
        MOB_ID_SQUID => {
            // Exact vanilla `RenderSquid.rotateCorpse` (`RenderSquid.java:19-27`):
            // overrides `rotateCorpse` without calling `super.rotateCorpse` (no death Z tip-over).
            let tentacle_pitch = variant.squid_tentacle_angle.unwrap_or_else(|| {
                0.12 + crate::box_mesh::fast_sin_f32(anim.age_in_ticks * 0.12).abs()
                    * (FRAC_PI_4 - 0.12)
            });
            let squid_pitch_deg = variant.squid_pitch_deg.unwrap_or(anim.head_pitch_deg);
            let squid_yaw_deg = variant
                .squid_yaw_deg
                .unwrap_or_else(|| wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg));
            build_squid_mesh_with_angles(
                world_pos,
                anim,
                tentacle_pitch,
                squid_pitch_deg,
                squid_yaw_deg,
                vertices,
                indices,
            );
        }
        _ => {
            build_mob_mesh(mob_type, world_pos, anim, vertices, indices);
            transform_appended_range_around_pos(
                world_pos,
                anim.body_yaw_deg,
                variant.is_baby,
                variant.death_time,
                mob_death_max_rotation_deg(mob_type),
                &mut vertices[start_vert..],
            );
        }
    }

    tex
}

/// Dedicated `LayerSheepWool` (`ModelSheep1`) mesh for `ExtraEntityTexture::SheepFur`
/// (`sheep_fur.png`), supporting grazing `sheep_head_y_drop` (`ModelSheep1.java:36`).
#[allow(clippy::too_many_arguments)]
pub fn build_sheep_wool_layer_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    wool_rgb: [f32; 3],
    is_baby: bool,
    death_time: f32,
    sheep_head_y_drop: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> ExtraEntityTexture {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let phase = anim.limb_swing * 0.6662;
    let leg_a = if anim.limb_swing_amount == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_cos_f32(phase) * 1.4 * anim.limb_swing_amount
    };
    let leg_b = -leg_a;
    let base = mob_world_transform_variant(world_pos, anim, Vec3::ONE, death_time);
    let wool_color = tint_with_hurt(wool_rgb, 1.0, anim);

    let mut w_head = box64x32(
        0,
        0,
        [-3.0, -4.0, -4.0],
        [6, 6, 6],
        0.6,
        [0.0, 6.0 + sheep_head_y_drop * 9.0, -8.0],
    );
    w_head.rotate_x = head_rx;
    w_head.rotate_y = head_ry;
    let mut w_body = box64x32(28, 8, [-4.0, -10.0, -7.0], [8, 16, 6], 1.75, [0.0, 5.0, 2.0]);
    w_body.rotate_x = FRAC_PI_2;
    let mut w_leg1 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.5, [-3.0, 12.0, 7.0]);
    let mut w_leg2 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.5, [3.0, 12.0, 7.0]);
    let mut w_leg3 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.5, [-3.0, 12.0, -5.0]);
    let mut w_leg4 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.5, [3.0, 12.0, -5.0]);
    w_leg1.rotate_x = leg_a;
    w_leg2.rotate_x = leg_b;
    w_leg3.rotate_x = leg_b;
    w_leg4.rotate_x = leg_a;

    append_parts_baby_aware(
        &[w_head],
        &[w_body, w_leg1, w_leg2, w_leg3, w_leg4],
        base,
        is_baby,
        false,
        8.0,
        4.0,
        wool_color,
        vertices,
        indices,
    );
    ExtraEntityTexture::SheepFur
}

/// Dedicated `LayerCreeperCharge` (`ModelCreeper(2.0)`) mesh for `ExtraEntityTexture::CreeperArmor` (`creeper_armor.png`).
///
/// Uses exact `RenderCreeper.java:22-26` `f^4` fuse swell via [`creeper_swell_scales`] and scrolls
/// UVs by `anim.age_in_ticks * 0.01` (`LayerCreeperCharge.java:27`).
pub fn build_creeper_armor_layer_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    swell: f32,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> ExtraEntityTexture {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let phase = anim.limb_swing * 0.6662;
    let leg_a = if anim.limb_swing_amount == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_cos_f32(phase) * 1.4 * anim.limb_swing_amount
    };
    let leg_b = -leg_a;
    let (sxz, sy) = creeper_swell_scales(swell);
    let base = mob_world_transform_variant(world_pos, anim, Vec3::new(sxz, sy, sxz), death_time);
    let mut head = box64x32(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 2.0, [0.0, 6.0, 0.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;
    let body = box64x32(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 2.0, [0.0, 6.0, 0.0]);
    let mut leg1 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 2.0, [-2.0, 18.0, 4.0]);
    let mut leg2 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 2.0, [2.0, 18.0, 4.0]);
    let mut leg3 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 2.0, [-2.0, 18.0, -4.0]);
    let mut leg4 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 2.0, [2.0, 18.0, -4.0]);
    leg1.rotate_x = leg_a;
    leg2.rotate_x = leg_b;
    leg3.rotate_x = leg_b;
    leg4.rotate_x = leg_a;
    let start_vert = vertices.len();
    for p in &[head, body, leg1, leg2, leg3, leg4] {
        p.append_mesh(base, MODEL_SCALE, [0.5, 0.5, 0.5, 1.0], vertices, indices);
    }
    let uv_scroll = anim.age_in_ticks * 0.01;
    for v in &mut vertices[start_vert..] {
        v.uv[0] += uv_scroll;
        v.uv[1] += uv_scroll;
    }
    ExtraEntityTexture::CreeperArmor
}

/// Vanilla 1.8.9 `LayerSlimeGel` (`ModelSlime(0)`) translucent outer gel shell (`64x32`),
/// scaled by `variant.slime_size` and tipped by `variant.death_time` for rendering in the
/// translucent alpha-blended entity pass.
pub fn build_slime_gel_mesh_with_variant(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    variant: &MobVariantVisual,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let size = variant.slime_size.max(1) as f32;
    let f2 = variant.slime_squish / (size * 0.5 + 1.0);
    let f3 = (1.0 / (f2 + 1.0).max(0.1)).clamp(0.4, 2.5);
    let scale = Vec3::new(f3 * size, (1.0 / f3) * size, f3 * size);
    let base = mob_world_transform_variant(world_pos, anim, scale, variant.death_time);
    let color = vertex_color(anim);
    let outer_gel = box64x32(0, 0, [-4.0, 16.0, -4.0], [8, 8, 8], 0.0, [0.0; 3]);
    outer_gel.append_mesh(base, MODEL_SCALE, color, vertices, indices);
}

#[inline]
fn mob_world_transform_gpu(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    scale_vec: Vec3,
    death_time: f32,
    max_death_deg: f32,
    upside_down_height: Option<f32>,
) -> Mat4 {
    let death_deg = death_tip_angle_max_deg(death_time, max_death_deg);
    if death_deg <= 0.0 && upside_down_height.is_none() {
        let (s, c) = crate::box_mesh::fast_sin_cos_f32((180.0 - anim.body_yaw_deg).to_radians());
        return Mat4::from_cols(
            glam::Vec4::new(-scale_vec.x * c, 0.0, scale_vec.x * s, 0.0),
            glam::Vec4::new(0.0, -scale_vec.y, 0.0, 0.0),
            glam::Vec4::new(scale_vec.z * s, 0.0, scale_vec.z * c, 0.0),
            glam::Vec4::new(
                world_pos[0],
                world_pos[1] - scale_vec.y * LIVING_ENTITY_Y_OFFSET,
                world_pos[2],
                1.0,
            ),
        );
    }
    let mut m = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians());
    if death_deg > 0.0 {
        m *= crate::box_mesh::fast_rot_z(death_deg.to_radians());
    }
    let m = m
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_scale(scale_vec)
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0));
    if let Some(h) = upside_down_height {
        upside_down_world_matrix(world_pos, h, anim.body_yaw_deg) * m
    } else {
        m
    }
}

#[inline]
fn mat_translate_pivot(base: Mat4, pivot: [f32; 3]) -> Mat4 {
    let mut w = base.w_axis;
    if pivot[0] != 0.0 {
        w += base.x_axis * (pivot[0] * MODEL_SCALE);
    }
    if pivot[1] != 0.0 {
        w += base.y_axis * (pivot[1] * MODEL_SCALE);
    }
    if pivot[2] != 0.0 {
        w += base.z_axis * (pivot[2] * MODEL_SCALE);
    }
    Mat4::from_cols(base.x_axis, base.y_axis, base.z_axis, w)
}

#[inline]
fn mat_rot_x_sc(base: Mat4, pivot: [f32; 3], sin_x: f32, cos_x: f32) -> Mat4 {
    let x = base.x_axis;
    let y = base.y_axis;
    let z = base.z_axis;
    let mut w = base.w_axis;
    if pivot[0] != 0.0 {
        w += x * (pivot[0] * MODEL_SCALE);
    }
    if pivot[1] != 0.0 {
        w += y * (pivot[1] * MODEL_SCALE);
    }
    if pivot[2] != 0.0 {
        w += z * (pivot[2] * MODEL_SCALE);
    }
    Mat4::from_cols(x, y * cos_x + z * sin_x, z * cos_x - y * sin_x, w)
}

#[inline]
fn mat_rot_z_sc(base: Mat4, pivot: [f32; 3], sin_z: f32, cos_z: f32) -> Mat4 {
    let x = base.x_axis;
    let y = base.y_axis;
    let z = base.z_axis;
    let mut w = base.w_axis;
    if pivot[0] != 0.0 {
        w += x * (pivot[0] * MODEL_SCALE);
    }
    if pivot[1] != 0.0 {
        w += y * (pivot[1] * MODEL_SCALE);
    }
    if pivot[2] != 0.0 {
        w += z * (pivot[2] * MODEL_SCALE);
    }
    Mat4::from_cols(x * cos_z + y * sin_z, y * cos_z - x * sin_z, z, w)
}

#[inline]
fn mat_rot_x_pi_2(base: Mat4, pivot: [f32; 3]) -> Mat4 {
    let x = base.x_axis;
    let y = base.y_axis;
    let z = base.z_axis;
    let mut w = base.w_axis;
    if pivot[0] != 0.0 {
        w += x * (pivot[0] * MODEL_SCALE);
    }
    if pivot[1] != 0.0 {
        w += y * (pivot[1] * MODEL_SCALE);
    }
    if pivot[2] != 0.0 {
        w += z * (pivot[2] * MODEL_SCALE);
    }
    Mat4::from_cols(x, z, -y, w)
}

#[inline]
fn mob_baby_bases(
    base: Mat4,
    is_baby: bool,
    biped_head_scale: bool,
    child_y: f32,
    child_z: f32,
) -> (Mat4, Mat4) {
    if !is_baby {
        return (base, base);
    }
    let head_base = if biped_head_scale {
        base * Mat4::from_scale(Vec3::splat(0.75))
            * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0))
    } else {
        base * Mat4::from_translation(Vec3::new(0.0, child_y * MODEL_SCALE, child_z * MODEL_SCALE))
    };
    let body_base = base
        * Mat4::from_scale(Vec3::splat(0.5))
        * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0));
    (head_base, body_base)
}

struct UndeadBipedTemplate {
    head: ModelBoxPart,
    headwear: ModelBoxPart,
    body: ModelBoxPart,
    right_arm: ModelBoxPart,
    left_arm: ModelBoxPart,
    right_leg: ModelBoxPart,
    left_leg: ModelBoxPart,
    leg_piv_x: f32,
}

static SKELETON_TEMPLATE: UndeadBipedTemplate = UndeadBipedTemplate {
    head: box64x32(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0, 0.0, 0.0]),
    headwear: box64x32(32, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.5, [0.0, 0.0, 0.0]),
    body: box64x32(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 0.0, [0.0, 0.0, 0.0]),
    right_arm: box64x32(40, 16, [-1.0, -2.0, -1.0], [2, 12, 2], 0.0, [-5.0, 2.0, 0.0]),
    left_arm: box64x32(40, 16, [-1.0, -2.0, -1.0], [2, 12, 2], 0.0, [5.0, 2.0, 0.0])
        .with_mirror(true),
    right_leg: box64x32(0, 16, [-1.0, 0.0, -1.0], [2, 12, 2], 0.0, [-2.0, 12.0, 0.0]),
    left_leg: box64x32(0, 16, [-1.0, 0.0, -1.0], [2, 12, 2], 0.0, [2.0, 12.0, 0.0])
        .with_mirror(true),
    leg_piv_x: 2.0,
};

static ZOMBIE_TEMPLATE: UndeadBipedTemplate = UndeadBipedTemplate {
    head: box64x64(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0, 0.0, 0.0]),
    headwear: box64x64(32, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.5, [0.0, 0.0, 0.0]),
    body: box64x64(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 0.0, [0.0, 0.0, 0.0]),
    right_arm: box64x64(40, 16, [-3.0, -2.0, -2.0], [4, 12, 4], 0.0, [-5.0, 2.0, 0.0]),
    left_arm: box64x64(40, 16, [-1.0, -2.0, -2.0], [4, 12, 4], 0.0, [5.0, 2.0, 0.0])
        .with_mirror(true),
    right_leg: box64x64(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-1.9, 12.0, 0.0]),
    left_leg: box64x64(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [1.9, 12.0, 0.0])
        .with_mirror(true),
    leg_piv_x: 1.9,
};

#[allow(clippy::too_many_arguments)]
#[inline]
fn push_undead_biped_gpu(
    tpl: &UndeadBipedTemplate,
    base: Mat4,
    anim: &PlayerAnimState,
    is_baby: bool,
    use_zombie_arms: bool,
    color_u32: u32,
    overlay_u32: u32,
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let (head_base, body_base) = mob_baby_bases(base, is_baby, true, 0.0, 0.0);
    let head_ry = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg).to_radians();
    let head_rx = anim.head_pitch_deg.to_radians();
    let head_piv = [0.0, if anim.is_sneaking { 1.0 } else { 0.0 }, 0.0];
    let head_mat =
        ModelBoxPart::world_matrix_from_pose(head_base, MODEL_SCALE, head_piv, head_rx, head_ry, 0.0);

    let (body_ry, r_arm_piv, l_arm_piv) = if anim.swing_progress > 0.0 {
        let swing = anim.swing_progress.clamp(0.0, 1.0);
        let bry = crate::box_mesh::fast_sin_f32(swing.sqrt() * PI * 2.0) * 0.2;
        let (sb, cb) = crate::box_mesh::fast_sin_cos_f32(bry);
        (bry, [-cb * 5.0, 2.0, sb * 5.0], [cb * 5.0, 2.0, -sb * 5.0])
    } else {
        (0.0, [-5.0, 2.0, 0.0], [5.0, 2.0, 0.0])
    };
    let body_rx = if anim.is_sneaking { 0.5 } else { 0.0 };
    let body_mat = if body_rx == 0.0 && body_ry == 0.0 {
        body_base
    } else {
        ModelBoxPart::world_matrix_from_pose(body_base, MODEL_SCALE, [0.0; 3], body_rx, body_ry, 0.0)
    };

    let sway_z = crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.09) * 0.05 + 0.05;
    let sway_x = crate::box_mesh::fast_sin_f32(anim.age_in_ticks * 0.067) * 0.05;
    let (r_arm_rx, r_arm_ry, l_arm_rx, l_arm_ry) = if use_zombie_arms {
        let swing = anim.swing_progress.clamp(0.0, 1.0);
        let (f, f1) = if swing > 0.0 {
            (
                crate::box_mesh::fast_sin_f32(swing * PI),
                crate::box_mesh::fast_sin_f32((1.0 - (1.0 - swing) * (1.0 - swing)) * PI),
            )
        } else {
            (0.0, 0.0)
        };
        let arm_x = -FRAC_PI_2 - (f * 1.2 - f1 * 0.4);
        let arm_y = 0.1 - f * 0.6;
        (arm_x + sway_x, -arm_y, arm_x - sway_x, arm_y)
    } else {
        // Exact `ModelBiped` bow-aiming pose (`anim.aimed_bow == true`)
        (
            -FRAC_PI_2 + head_rx + sway_x,
            -0.1 + head_ry,
            -FRAC_PI_2 + head_rx - sway_x,
            0.1 + head_ry + 0.4,
        )
    };
    let r_arm_mat = ModelBoxPart::world_matrix_from_pose(
        body_base, MODEL_SCALE, r_arm_piv, r_arm_rx, r_arm_ry, sway_z,
    );
    let l_arm_mat = ModelBoxPart::world_matrix_from_pose(
        body_base, MODEL_SCALE, l_arm_piv, l_arm_rx, l_arm_ry, -sway_z,
    );

    let (leg_y, leg_z) = if anim.is_sneaking { (9.0, 4.0) } else { (12.0, 0.1) };
    let (leg_s, leg_c) = if anim.limb_swing_amount != 0.0 {
        let leg_swing =
            crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount;
        if leg_swing != 0.0 {
            crate::box_mesh::fast_sin_cos_f32(leg_swing)
        } else {
            (0.0, 1.0)
        }
    } else {
        (0.0, 1.0)
    };
    let r_leg_mat = mat_rot_x_sc(body_base, [-tpl.leg_piv_x, leg_y, leg_z], leg_s, leg_c);
    let l_leg_mat = mat_rot_x_sc(body_base, [tpl.leg_piv_x, leg_y, leg_z], -leg_s, leg_c);

    out.reserve(7);
    out.push(tpl.head.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out.push(tpl.headwear.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out.push(tpl.body.to_gpu_instance_from_world_mat(body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out.push(tpl.right_arm.to_gpu_instance_from_world_mat(r_arm_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out.push(tpl.left_arm.to_gpu_instance_from_world_mat(l_arm_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out.push(tpl.right_leg.to_gpu_instance_from_world_mat(r_leg_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out.push(tpl.left_leg.to_gpu_instance_from_world_mat(l_leg_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
}

/// Precomputed `age_in_ticks`-invariant Zombie / PigZombie / Skeleton arm pose so steady-pose
/// undead mobs reuse their 5 static body/head/leg boxes across frames while recomputing ONLY
/// the 2 breathing arms bit-for-bit as `partial_ticks` advances!
#[derive(Clone, Copy, Debug)]
pub struct CachedUndeadArmPose {
    pub body_base: Mat4,
    pub r_arm_w: glam::Vec4,
    pub l_arm_w: glam::Vec4,
    pub r_arm_base_rx: f32,
    pub r_arm_ry_sc: (f32, f32),
    pub l_arm_base_rx: f32,
    pub l_arm_ry_sc: (f32, f32),
    pub is_skeleton: bool,
    pub color_u32: u32,
    pub overlay_u32: u32,
    pub bl: u8,
    pub sl: u8,
    pub tex_layer: u32,
}

impl CachedUndeadArmPose {
    /// Appends ONLY the 2 `age_in_ticks`-dependent outstretched/bow-aiming arms (bit-identical
    /// to [`append_mob_box_instances`] for `MOB_ID_ZOMBIE`, `MOB_ID_PIG_ZOMBIE`, `MOB_ID_SKELETON`).
    #[inline]
    pub fn append_dynamic_arms(&self, age_in_ticks: f32, out: &mut Vec<GpuEntityBoxInstance>) {
        let (sz, cz, sway_x) = self::player::CachedPlayerArmPose::compute_arm_sway(age_in_ticks);
        self.append_dynamic_arms_with_sway(sz, cz, sway_x, out);
    }

    /// Same as [`Self::append_dynamic_arms`], taking precomputed `(sz, cz, sway_x)`.
    #[inline]
    pub fn append_dynamic_arms_with_sway(
        &self,
        sz: f32,
        cz: f32,
        sway_x: f32,
        out: &mut Vec<GpuEntityBoxInstance>,
    ) {
        let tpl = if self.is_skeleton {
            &SKELETON_TEMPLATE
        } else {
            &ZOMBIE_TEMPLATE
        };
        // Right arm: T(r_arm_w) * Rz(+sway_z) * Ry(r_arm_ry) * Rx(r_arm_base_rx + sway_x)
        let bx = self.body_base.x_axis;
        let by = self.body_base.y_axis;
        let bz = self.body_base.z_axis;
        let rx0 = bx * cz + by * sz;
        let ry0 = by * cz - bx * sz;
        let (rsy, rcy) = self.r_arm_ry_sc;
        let rx1 = rx0 * rcy - bz * rsy;
        let rz1 = rx0 * rsy + bz * rcy;
        let r_ax = self.r_arm_base_rx + sway_x;
        let (rsx, rcx) = if r_ax != 0.0 {
            crate::box_mesh::fast_sin_cos_f32(r_ax)
        } else {
            (0.0, 1.0)
        };
        let ry2 = ry0 * rcx + rz1 * rsx;
        let rz2 = rz1 * rcx - ry0 * rsx;
        let r_arm_mat = Mat4::from_cols(rx1, ry2, rz2, self.r_arm_w);

        // Left arm: T(l_arm_w) * Rz(-sway_z) * Ry(l_arm_ry) * Rx(l_arm_base_rx - sway_x)
        let lx0 = bx * cz - by * sz;
        let ly0 = by * cz + bx * sz;
        let (lsy, lcy) = self.l_arm_ry_sc;
        let lx1 = lx0 * lcy - bz * lsy;
        let lz1 = lx0 * lsy + bz * lcy;
        let l_ax = self.l_arm_base_rx - sway_x;
        let (lsx, lcx) = if l_ax != 0.0 {
            crate::box_mesh::fast_sin_cos_f32(l_ax)
        } else {
            (0.0, 1.0)
        };
        let ly2 = ly0 * lcx + lz1 * lsx;
        let lz2 = lz1 * lcx - ly0 * lsx;
        let l_arm_mat = Mat4::from_cols(lx1, ly2, lz2, self.l_arm_w);

        let r_inst = tpl.right_arm.to_gpu_instance_from_world_mat(
            r_arm_mat, MODEL_SCALE, 64, 64, self.color_u32, self.overlay_u32, self.bl, self.sl, 0, self.tex_layer,
        );
        let l_inst = tpl.left_arm.to_gpu_instance_from_world_mat(
            l_arm_mat, MODEL_SCALE, 64, 64, self.color_u32, self.overlay_u32, self.bl, self.sl, 0, self.tex_layer,
        );
        out.extend_from_slice(&[r_inst, l_inst]);
    }
}

/// Emits ONLY the 5 `age_in_ticks`-invariant boxes (`head`, `headwear`, `body`, `right_leg`,
/// `left_leg`) for a Zombie (`54`), PigZombie (`57`), or Skeleton (`51`), returning
/// [`CachedUndeadArmPose`] to emit the 2 breathing arm boxes each frame.
#[allow(clippy::too_many_arguments)]
pub fn append_undead_biped_static_and_arm_pose(
    mob_type: u8,
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    variant: &MobVariantVisual,
    upside_down_height: Option<f32>,
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out_static: &mut Vec<GpuEntityBoxInstance>,
) -> Option<CachedUndeadArmPose> {
    let (is_skeleton, tpl, use_zombie_arms) = match mob_type {
        MOB_ID_SKELETON => (true, &SKELETON_TEMPLATE, !anim.aimed_bow),
        MOB_ID_ZOMBIE | MOB_ID_PIG_ZOMBIE => (false, &ZOMBIE_TEMPLATE, true),
        _ => return None,
    };
    let color_u32 = pack_rgba8_unorm(vertex_color(anim));
    let overlay_u32 = pack_rgba8_unorm(overlay);
    let base = mob_world_transform_gpu(world_pos, anim, Vec3::ONE, variant.death_time, 90.0, upside_down_height);
    let (head_base, body_base) = mob_baby_bases(base, variant.is_baby, true, 0.0, 0.0);
    let head_ry = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg).to_radians();
    let head_rx = anim.head_pitch_deg.to_radians();
    let head_piv = [0.0, if anim.is_sneaking { 1.0 } else { 0.0 }, 0.0];
    let head_mat =
        ModelBoxPart::world_matrix_from_pose(head_base, MODEL_SCALE, head_piv, head_rx, head_ry, 0.0);

    let (body_ry, r_arm_piv, l_arm_piv) = if anim.swing_progress > 0.0 {
        let swing = anim.swing_progress.clamp(0.0, 1.0);
        let bry = crate::box_mesh::fast_sin_f32(swing.sqrt() * PI * 2.0) * 0.2;
        let (sb, cb) = crate::box_mesh::fast_sin_cos_f32(bry);
        (bry, [-cb * 5.0, 2.0, sb * 5.0], [cb * 5.0, 2.0, -sb * 5.0])
    } else {
        (0.0, [-5.0, 2.0, 0.0], [5.0, 2.0, 0.0])
    };
    let body_rx = if anim.is_sneaking { 0.5 } else { 0.0 };
    let body_mat = if body_rx == 0.0 && body_ry == 0.0 {
        body_base
    } else {
        ModelBoxPart::world_matrix_from_pose(body_base, MODEL_SCALE, [0.0; 3], body_rx, body_ry, 0.0)
    };

    let (r_arm_base_rx, r_arm_ry, l_arm_base_rx, l_arm_ry) = if use_zombie_arms {
        let swing = anim.swing_progress.clamp(0.0, 1.0);
        let (f, f1) = if swing > 0.0 {
            (
                crate::box_mesh::fast_sin_f32(swing * PI),
                crate::box_mesh::fast_sin_f32((1.0 - (1.0 - swing) * (1.0 - swing)) * PI),
            )
        } else {
            (0.0, 0.0)
        };
        let arm_x = -FRAC_PI_2 - (f * 1.2 - f1 * 0.4);
        let arm_y = 0.1 - f * 0.6;
        (arm_x, -arm_y, arm_x, arm_y)
    } else {
        (-FRAC_PI_2 + head_rx, -0.1 + head_ry, -FRAC_PI_2 + head_rx, 0.1 + head_ry + 0.4)
    };

    let (leg_y, leg_z) = if anim.is_sneaking { (9.0, 4.0) } else { (12.0, 0.1) };
    let (leg_s, leg_c) = if anim.limb_swing_amount != 0.0 {
        let leg_swing =
            crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount;
        if leg_swing != 0.0 {
            crate::box_mesh::fast_sin_cos_f32(leg_swing)
        } else {
            (0.0, 1.0)
        }
    } else {
        (0.0, 1.0)
    };
    let r_leg_mat = mat_rot_x_sc(body_base, [-tpl.leg_piv_x, leg_y, leg_z], leg_s, leg_c);
    let l_leg_mat = mat_rot_x_sc(body_base, [tpl.leg_piv_x, leg_y, leg_z], -leg_s, leg_c);

    out_static.reserve(5);
    out_static.push(tpl.head.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out_static.push(tpl.headwear.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out_static.push(tpl.body.to_gpu_instance_from_world_mat(body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out_static.push(tpl.right_leg.to_gpu_instance_from_world_mat(r_leg_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out_static.push(tpl.left_leg.to_gpu_instance_from_world_mat(l_leg_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));

    let r_arm_w = body_base.w_axis
        + body_base.x_axis * (r_arm_piv[0] * MODEL_SCALE)
        + body_base.y_axis * (r_arm_piv[1] * MODEL_SCALE)
        + body_base.z_axis * (r_arm_piv[2] * MODEL_SCALE);
    let l_arm_w = body_base.w_axis
        + body_base.x_axis * (l_arm_piv[0] * MODEL_SCALE)
        + body_base.y_axis * (l_arm_piv[1] * MODEL_SCALE)
        + body_base.z_axis * (l_arm_piv[2] * MODEL_SCALE);
    let r_arm_ry_sc = if r_arm_ry != 0.0 {
        crate::box_mesh::fast_sin_cos_f32(r_arm_ry)
    } else {
        (0.0, 1.0)
    };
    let l_arm_ry_sc = if l_arm_ry != 0.0 {
        crate::box_mesh::fast_sin_cos_f32(l_arm_ry)
    } else {
        (0.0, 1.0)
    };
    Some(CachedUndeadArmPose {
        body_base,
        r_arm_w,
        l_arm_w,
        r_arm_base_rx,
        r_arm_ry_sc,
        l_arm_base_rx,
        l_arm_ry_sc,
        is_skeleton,
        color_u32,
        overlay_u32,
        bl,
        sl,
        tex_layer,
    })
}

static PIG_HEAD: ModelBoxPart = box64x32(0, 0, [-4.0, -4.0, -8.0], [8, 8, 8], 0.0, [0.0, 12.0, -6.0]);
static PIG_SNOUT: ModelBoxPart = box64x32(16, 16, [-2.0, 0.0, -9.0], [4, 3, 1], 0.0, [0.0, 12.0, -6.0]);
static PIG_BODY: ModelBoxPart = box64x32(28, 8, [-5.0, -10.0, -7.0], [10, 16, 8], 0.0, [0.0, 11.0, 2.0]);
static PIG_LEG: ModelBoxPart = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.0, [0.0; 3]);

static COW_HEAD: ModelBoxPart = box64x32(0, 0, [-4.0, -4.0, -6.0], [8, 8, 6], 0.0, [0.0, 4.0, -8.0]);
static COW_HORN_R: ModelBoxPart = box64x32(22, 0, [-5.0, -5.0, -4.0], [1, 3, 1], 0.0, [0.0, 4.0, -8.0]);
static COW_HORN_L: ModelBoxPart = box64x32(22, 0, [4.0, -5.0, -4.0], [1, 3, 1], 0.0, [0.0, 4.0, -8.0]);
static COW_BODY: ModelBoxPart = box64x32(18, 4, [-6.0, -10.0, -7.0], [12, 18, 10], 0.0, [0.0, 5.0, 2.0]);
static COW_UDDER: ModelBoxPart = box64x32(52, 0, [-2.0, 2.0, -8.0], [4, 6, 1], 0.0, [0.0, 5.0, 2.0]);
static QUADRUPED_LEG12: ModelBoxPart = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [0.0; 3]);

static SHEEP_HEAD: ModelBoxPart = box64x32(0, 0, [-3.0, -4.0, -6.0], [6, 6, 8], 0.0, [0.0, 6.0, -8.0]);
static SHEEP_BODY: ModelBoxPart = box64x32(28, 8, [-4.0, -10.0, -7.0], [8, 16, 6], 0.0, [0.0, 5.0, 2.0]);
static SHEEP_WOOL_HEAD: ModelBoxPart = box64x32(0, 0, [-3.0, -4.0, -4.0], [6, 6, 6], 0.6, [0.0, 6.0, -8.0]);
static SHEEP_WOOL_BODY: ModelBoxPart = box64x32(28, 8, [-4.0, -10.0, -7.0], [8, 16, 6], 1.75, [0.0, 5.0, 2.0]);
static SHEEP_WOOL_LEG: ModelBoxPart = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], 0.5, [0.0; 3]);

static CHICKEN_HEAD: ModelBoxPart = box64x32(0, 0, [-2.0, -6.0, -2.0], [4, 6, 3], 0.0, [0.0, 15.0, -4.0]);
static CHICKEN_BILL: ModelBoxPart = box64x32(14, 0, [-2.0, -4.0, -4.0], [4, 2, 2], 0.0, [0.0, 15.0, -4.0]);
static CHICKEN_CHIN: ModelBoxPart = box64x32(14, 4, [-1.0, -2.0, -3.0], [2, 2, 2], 0.0, [0.0, 15.0, -4.0]);
static CHICKEN_BODY: ModelBoxPart = box64x32(0, 9, [-3.0, -4.0, -3.0], [6, 8, 6], 0.0, [0.0, 16.0, 0.0]);
static CHICKEN_LEG: ModelBoxPart = box64x32(26, 0, [-1.0, 0.0, -3.0], [3, 5, 3], 0.0, [0.0; 3]);
static CHICKEN_R_WING: ModelBoxPart = box64x32(24, 13, [0.0, 0.0, -3.0], [1, 4, 6], 0.0, [-4.0, 13.0, 0.0]);
static CHICKEN_L_WING: ModelBoxPart = box64x32(24, 13, [-1.0, 0.0, -3.0], [1, 4, 6], 0.0, [4.0, 13.0, 0.0]);

static CREEPER_HEAD: ModelBoxPart = box64x32(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0, 6.0, 0.0]);
static CREEPER_BODY: ModelBoxPart = box64x32(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 0.0, [0.0, 6.0, 0.0]);

static SPIDER_HEAD: ModelBoxPart = box64x32(32, 4, [-4.0, -4.0, -8.0], [8, 8, 8], 0.0, [0.0, 15.0, -3.0]);
static SPIDER_NECK: ModelBoxPart = box64x32(0, 0, [-3.0, -3.0, -3.0], [6, 6, 6], 0.0, [0.0, 15.0, 0.0]);
static SPIDER_BODY: ModelBoxPart = box64x32(0, 12, [-5.0, -4.0, -6.0], [10, 8, 12], 0.0, [0.0, 15.0, 9.0]);
static SPIDER_LEG_L: ModelBoxPart = box64x32(18, 0, [-15.0, -1.0, -1.0], [16, 2, 2], 0.0, [0.0; 3]);
static SPIDER_LEG_R: ModelBoxPart = box64x32(18, 0, [-1.0, -1.0, -1.0], [16, 2, 2], 0.0, [0.0; 3]);

static VILLAGER_HEAD: ModelBoxPart = box64x64(0, 0, [-4.0, -10.0, -4.0], [8, 10, 8], 0.0, [0.0; 3]);
static VILLAGER_NOSE: ModelBoxPart = box64x64(24, 0, [-1.0, -3.0, -6.0], [2, 4, 2], 0.0, [0.0; 3]);
static VILLAGER_BODY: ModelBoxPart = box64x64(16, 20, [-4.0, 0.0, -3.0], [8, 12, 6], 0.0, [0.0; 3]);
static VILLAGER_ROBE: ModelBoxPart = box64x64(0, 38, [-4.0, 0.0, -3.0], [8, 18, 6], 0.5, [0.0; 3]);
static VILLAGER_ARM_R: ModelBoxPart = box64x64(44, 22, [-8.0, -2.0, -2.0], [4, 8, 4], 0.0, [0.0, 3.0, -1.0]);
static VILLAGER_ARM_L: ModelBoxPart = box64x64(44, 22, [4.0, -2.0, -2.0], [4, 8, 4], 0.0, [0.0, 3.0, -1.0]);
static VILLAGER_ARM_M: ModelBoxPart = box64x64(40, 38, [-4.0, 2.0, -2.0], [8, 4, 4], 0.0, [0.0, 3.0, -1.0]);
static VILLAGER_LEG_R: ModelBoxPart = box64x64(0, 22, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-2.0, 12.0, 0.0]);
static VILLAGER_LEG_L: ModelBoxPart = box64x64(0, 22, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [2.0, 12.0, 0.0])
    .with_mirror(true);
/// Exact `sin(-0.75)` and `cos(-0.75)` for folded Villager arms (`ModelVillager.java`).
const VILLAGER_ARM_SIN: f32 = -0.681_638_76;
const VILLAGER_ARM_COS: f32 = 0.731_688_87;

static SLIME_INNER_BODY: ModelBoxPart = box64x32(0, 16, [-3.0, 17.0, -3.0], [6, 6, 6], 0.0, [0.0; 3]);
static SLIME_RIGHT_EYE: ModelBoxPart = box64x32(32, 0, [-3.25, 18.0, -3.5], [2, 2, 2], 0.0, [0.0; 3]);
static SLIME_LEFT_EYE: ModelBoxPart = box64x32(32, 4, [1.25, 18.0, -3.5], [2, 2, 2], 0.0, [0.0; 3]);
static SLIME_MOUTH: ModelBoxPart = box64x32(32, 8, [0.0, 21.0, -3.5], [1, 1, 1], 0.0, [0.0; 3]);
static SLIME_OUTER_GEL: ModelBoxPart = box64x32(0, 0, [-4.0, 16.0, -4.0], [8, 8, 8], 0.0, [0.0; 3]);

/// Appends compact 80-byte [`GpuEntityBoxInstance`] entries for common vanilla 1.8.9 mobs
/// (`Pig`, `Cow`/`Mooshroom`, `Sheep`, `Chicken`, `Creeper`, `Skeleton`, `Zombie`/`PigZombie`/`Giant`,
/// `Spider`/`CaveSpider`, `Villager`, `Slime`) directly into `out`, matching
/// [`build_mob_mesh_with_variant`] 100% 1-to-1 with ZERO CPU vertex/index tessellation
/// and ZERO per-mob stack `ModelBoxPart`/`ModelBiped` construction!
///
/// Returns `true` if `mob_type` was handled by the GPU-instanced box path, or `false` to fall back.
#[allow(clippy::too_many_arguments)]
pub fn append_mob_box_instances(
    mob_type: u8,
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    variant: &MobVariantVisual,
    upside_down_height: Option<f32>,
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) -> bool {
    let color_u32 = pack_rgba8_unorm(vertex_color(anim));
    let overlay_u32 = pack_rgba8_unorm(overlay);
    match mob_type {
        MOB_ID_PIG => {
            let (head_rx, head_ry) = head_angles_rad(anim);
            let (ls, lc) = if anim.limb_swing_amount != 0.0 {
                let leg_a = crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount;
                if leg_a != 0.0 { crate::box_mesh::fast_sin_cos_f32(leg_a) } else { (0.0, 1.0) }
            } else {
                (0.0, 1.0)
            };
            let base = mob_world_transform_gpu(world_pos, anim, Vec3::ONE, variant.death_time, 90.0, upside_down_height);
            let (head_base, body_base) = mob_baby_bases(base, variant.is_baby, false, 4.0, 4.0);
            let head_mat = ModelBoxPart::world_matrix_from_pose(head_base, MODEL_SCALE, [0.0, 12.0, -6.0], head_rx, head_ry, 0.0);
            let body_mat = mat_rot_x_pi_2(body_base, [0.0, 11.0, 2.0]);
            out.reserve(7);
            out.push(PIG_HEAD.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(PIG_SNOUT.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(PIG_BODY.to_gpu_instance_from_world_mat(body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(PIG_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [-3.0, 18.0, 7.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(PIG_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [3.0, 18.0, 7.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(PIG_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [-3.0, 18.0, -5.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(PIG_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [3.0, 18.0, -5.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            true
        }
        MOB_ID_COW | MOB_ID_MOOSHROOM => {
            let (head_rx, head_ry) = head_angles_rad(anim);
            let (ls, lc) = if anim.limb_swing_amount != 0.0 {
                let leg_a = crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount;
                if leg_a != 0.0 { crate::box_mesh::fast_sin_cos_f32(leg_a) } else { (0.0, 1.0) }
            } else {
                (0.0, 1.0)
            };
            let base = mob_world_transform_gpu(world_pos, anim, Vec3::ONE, variant.death_time, 90.0, upside_down_height);
            let (head_base, body_base) = mob_baby_bases(base, variant.is_baby, false, 8.0, 6.0);
            let head_mat = ModelBoxPart::world_matrix_from_pose(head_base, MODEL_SCALE, [0.0, 4.0, -8.0], head_rx, head_ry, 0.0);
            let body_mat = mat_rot_x_pi_2(body_base, [0.0, 5.0, 2.0]);
            out.reserve(9);
            out.push(COW_HEAD.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(COW_HORN_R.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(COW_HORN_L.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(COW_BODY.to_gpu_instance_from_world_mat(body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(COW_UDDER.to_gpu_instance_from_world_mat(body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(QUADRUPED_LEG12.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [-4.0, 12.0, 7.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(QUADRUPED_LEG12.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [4.0, 12.0, 7.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(QUADRUPED_LEG12.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [-4.0, 12.0, -6.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(QUADRUPED_LEG12.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [4.0, 12.0, -6.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            true
        }
        MOB_ID_SHEEP => {
            let (head_rx, head_ry) = head_angles_rad(anim);
            let (ls, lc) = if anim.limb_swing_amount != 0.0 {
                let leg_a = crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount;
                if leg_a != 0.0 { crate::box_mesh::fast_sin_cos_f32(leg_a) } else { (0.0, 1.0) }
            } else {
                (0.0, 1.0)
            };
            let base = mob_world_transform_gpu(world_pos, anim, Vec3::ONE, variant.death_time, 90.0, upside_down_height);
            let (head_base, body_base) = mob_baby_bases(base, variant.is_baby, false, 8.0, 4.0);
            let head_mat = ModelBoxPart::world_matrix_from_pose(
                head_base,
                MODEL_SCALE,
                [0.0, 6.0 + variant.sheep_head_y_drop * 9.0, -8.0],
                head_rx,
                head_ry,
                0.0,
            );
            let body_mat = mat_rot_x_pi_2(body_base, [0.0, 5.0, 2.0]);
            out.reserve(6);
            out.push(SHEEP_HEAD.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SHEEP_BODY.to_gpu_instance_from_world_mat(body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(QUADRUPED_LEG12.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [-3.0, 12.0, 7.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(QUADRUPED_LEG12.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [3.0, 12.0, 7.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(QUADRUPED_LEG12.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [-3.0, 12.0, -5.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(QUADRUPED_LEG12.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [3.0, 12.0, -5.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            true
        }
        MOB_ID_CHICKEN => {
            let (head_rx, head_ry) = head_angles_rad(anim);
            let wing_flap = variant.chicken_wing_flap.unwrap_or(0.0);
            let (ls, lc) = if anim.limb_swing_amount != 0.0 {
                let leg_a = crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount;
                if leg_a != 0.0 { crate::box_mesh::fast_sin_cos_f32(leg_a) } else { (0.0, 1.0) }
            } else {
                (0.0, 1.0)
            };
            let (ws, wc) = if wing_flap != 0.0 {
                crate::box_mesh::fast_sin_cos_f32(wing_flap)
            } else {
                (0.0, 1.0)
            };
            let base = mob_world_transform_gpu(world_pos, anim, Vec3::ONE, variant.death_time, 90.0, upside_down_height);
            let (head_base, body_base) = mob_baby_bases(base, variant.is_baby, false, 5.0, 2.0);
            let head_mat = ModelBoxPart::world_matrix_from_pose(head_base, MODEL_SCALE, [0.0, 15.0, -4.0], head_rx, head_ry, 0.0);
            let body_mat = mat_rot_x_pi_2(body_base, [0.0, 16.0, 0.0]);
            out.reserve(8);
            out.push(CHICKEN_HEAD.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(CHICKEN_BILL.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(CHICKEN_CHIN.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(CHICKEN_BODY.to_gpu_instance_from_world_mat(body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(CHICKEN_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [-2.0, 19.0, 1.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(CHICKEN_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [1.0, 19.0, 1.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(CHICKEN_R_WING.to_gpu_instance_from_world_mat(mat_rot_z_sc(body_base, [-4.0, 13.0, 0.0], ws, wc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(CHICKEN_L_WING.to_gpu_instance_from_world_mat(mat_rot_z_sc(body_base, [4.0, 13.0, 0.0], -ws, wc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            true
        }
        MOB_ID_CREEPER => {
            let (head_rx, head_ry) = head_angles_rad(anim);
            let (ls, lc) = if anim.limb_swing_amount != 0.0 {
                let leg_a = crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount;
                if leg_a != 0.0 { crate::box_mesh::fast_sin_cos_f32(leg_a) } else { (0.0, 1.0) }
            } else {
                (0.0, 1.0)
            };
            let (s_xz, s_y) = creeper_swell_scales(variant.creeper_swell);
            let base = mob_world_transform_gpu(world_pos, anim, Vec3::new(s_xz, s_y, s_xz), variant.death_time, 90.0, upside_down_height);
            let head_mat = ModelBoxPart::world_matrix_from_pose(base, MODEL_SCALE, [0.0, 6.0, 0.0], head_rx, head_ry, 0.0);
            let body_mat = mat_translate_pivot(base, [0.0, 6.0, 0.0]);
            out.reserve(6);
            out.push(CREEPER_HEAD.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(CREEPER_BODY.to_gpu_instance_from_world_mat(body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(PIG_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(base, [-2.0, 18.0, 4.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(PIG_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(base, [2.0, 18.0, 4.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(PIG_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(base, [-2.0, 18.0, -4.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(PIG_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(base, [2.0, 18.0, -4.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            true
        }
        MOB_ID_SKELETON => {
            let base = mob_world_transform_gpu(world_pos, anim, Vec3::ONE, variant.death_time, 90.0, upside_down_height);
            push_undead_biped_gpu(
                &SKELETON_TEMPLATE,
                base,
                anim,
                variant.is_baby,
                !anim.aimed_bow,
                color_u32,
                overlay_u32,
                bl,
                sl,
                tex_layer,
                out,
            );
            true
        }
        MOB_ID_ZOMBIE | MOB_ID_PIG_ZOMBIE | MOB_ID_GIANT => {
            let render_scale = if mob_type == MOB_ID_GIANT { 6.0 } else { 1.0 };
            let base = mob_world_transform_gpu(world_pos, anim, Vec3::splat(render_scale), variant.death_time, 90.0, upside_down_height);
            push_undead_biped_gpu(
                &ZOMBIE_TEMPLATE,
                base,
                anim,
                variant.is_baby && mob_type != MOB_ID_GIANT,
                true,
                color_u32,
                overlay_u32,
                bl,
                sl,
                tex_layer,
                out,
            );
            true
        }
        MOB_ID_SPIDER | MOB_ID_CAVE_SPIDER => {
            let base_scale = if mob_type == MOB_ID_CAVE_SPIDER { 0.7 } else { 1.0 };
            let render_scale = if variant.is_baby { base_scale * 0.5 } else { base_scale };
            let (head_rx, head_ry) = head_angles_rad(anim);
            let y = 15.0;
            let z_base = FRAC_PI_4;
            let y_base = FRAC_PI_4 * 0.5;
            let phase = anim.limb_swing * 0.6662;
            let amp = anim.limb_swing_amount;
            let (dy1, dy2, dy3, dy4, dz1, dz2, dz3, dz4) = if amp != 0.0 {
                let (s2, c2) = crate::box_mesh::fast_sin_cos_f32(phase * 2.0);
                let (s1, c1) = crate::box_mesh::fast_sin_cos_f32(phase);
                let k = 0.4 * amp;
                let dy1 = -c2 * k;
                let dy2 = c2 * k;
                let dy3 = s2 * k;
                let dy4 = -s2 * k;
                let dz12 = s1.abs() * k;
                let dz34 = c1.abs() * k;
                (dy1, dy2, dy3, dy4, dz12, dz12, dz34, dz34)
            } else {
                (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
            };
            let base = mob_world_transform_gpu(world_pos, anim, Vec3::splat(render_scale), variant.death_time, 180.0, upside_down_height);
            out.reserve(11);
            out.push(SPIDER_HEAD.to_gpu_instance_from_world_mat(ModelBoxPart::world_matrix_from_pose(base, MODEL_SCALE, [0.0, y, -3.0], head_rx, head_ry, 0.0), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SPIDER_NECK.to_gpu_instance_from_world_mat(mat_translate_pivot(base, [0.0, y, 0.0]), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SPIDER_BODY.to_gpu_instance_from_world_mat(mat_translate_pivot(base, [0.0, y, 9.0]), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SPIDER_LEG_L.to_gpu_instance_from_world_mat(ModelBoxPart::world_matrix_from_pose(base, MODEL_SCALE, [-4.0, y, 2.0], 0.0, y_base * 2.0 + dy1, -z_base + dz1), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SPIDER_LEG_R.to_gpu_instance_from_world_mat(ModelBoxPart::world_matrix_from_pose(base, MODEL_SCALE, [4.0, y, 2.0], 0.0, -y_base * 2.0 - dy1, z_base - dz1), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SPIDER_LEG_L.to_gpu_instance_from_world_mat(ModelBoxPart::world_matrix_from_pose(base, MODEL_SCALE, [-4.0, y, 1.0], 0.0, y_base + dy2, -z_base * 0.74 + dz2), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SPIDER_LEG_R.to_gpu_instance_from_world_mat(ModelBoxPart::world_matrix_from_pose(base, MODEL_SCALE, [4.0, y, 1.0], 0.0, -y_base - dy2, z_base * 0.74 - dz2), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SPIDER_LEG_L.to_gpu_instance_from_world_mat(ModelBoxPart::world_matrix_from_pose(base, MODEL_SCALE, [-4.0, y, 0.0], 0.0, -y_base + dy3, -z_base * 0.74 + dz3), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SPIDER_LEG_R.to_gpu_instance_from_world_mat(ModelBoxPart::world_matrix_from_pose(base, MODEL_SCALE, [4.0, y, 0.0], 0.0, y_base - dy3, z_base * 0.74 - dz3), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SPIDER_LEG_L.to_gpu_instance_from_world_mat(ModelBoxPart::world_matrix_from_pose(base, MODEL_SCALE, [-4.0, y, -1.0], 0.0, -y_base * 2.0 + dy4, -z_base + dz4), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SPIDER_LEG_R.to_gpu_instance_from_world_mat(ModelBoxPart::world_matrix_from_pose(base, MODEL_SCALE, [4.0, y, -1.0], 0.0, y_base * 2.0 - dy4, z_base - dz4), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            true
        }
        MOB_ID_VILLAGER => {
            let (head_rx, head_ry) = head_angles_rad(anim);
            let (ls, lc) = if anim.limb_swing_amount != 0.0 {
                let leg_a = crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 0.7 * anim.limb_swing_amount;
                if leg_a != 0.0 { crate::box_mesh::fast_sin_cos_f32(leg_a) } else { (0.0, 1.0) }
            } else {
                (0.0, 1.0)
            };
            let scale = if variant.is_baby { PLAYER_RENDER_SCALE * 0.5 } else { PLAYER_RENDER_SCALE };
            let base = mob_world_transform_gpu(world_pos, anim, Vec3::splat(scale), variant.death_time, 90.0, upside_down_height);
            let head_mat = ModelBoxPart::world_matrix_from_pose(base, MODEL_SCALE, [0.0; 3], head_rx, head_ry, 0.0);
            let arm_mat = mat_rot_x_sc(base, [0.0, 3.0, -1.0], VILLAGER_ARM_SIN, VILLAGER_ARM_COS);
            out.reserve(9);
            out.push(VILLAGER_HEAD.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(VILLAGER_NOSE.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(VILLAGER_BODY.to_gpu_instance_from_world_mat(base, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(VILLAGER_ROBE.to_gpu_instance_from_world_mat(base, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(VILLAGER_LEG_R.to_gpu_instance_from_world_mat(mat_rot_x_sc(base, [-2.0, 12.0, 0.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(VILLAGER_LEG_L.to_gpu_instance_from_world_mat(mat_rot_x_sc(base, [2.0, 12.0, 0.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(VILLAGER_ARM_R.to_gpu_instance_from_world_mat(arm_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(VILLAGER_ARM_L.to_gpu_instance_from_world_mat(arm_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(VILLAGER_ARM_M.to_gpu_instance_from_world_mat(arm_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            true
        }
        MOB_ID_SLIME => {
            let size = variant.slime_size.max(1) as f32;
            let f2 = variant.slime_squish / (size * 0.5 + 1.0);
            let f3 = (1.0 / (f2 + 1.0).max(0.1)).clamp(0.4, 2.5);
            let scale = Vec3::new(f3 * size, (1.0 / f3) * size, f3 * size);
            let base = mob_world_transform_gpu(world_pos, anim, scale, variant.death_time, 90.0, upside_down_height);
            out.reserve(4);
            out.push(SLIME_INNER_BODY.to_gpu_instance_from_world_mat(base, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SLIME_RIGHT_EYE.to_gpu_instance_from_world_mat(base, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SLIME_LEFT_EYE.to_gpu_instance_from_world_mat(base, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            out.push(SLIME_MOUTH.to_gpu_instance_from_world_mat(base, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
            true
        }
        _ => false,
    }
}

/// GPU-instanced Wither Skeleton (`1.2×` scale over `ModelSkeleton`) matching
/// [`build_wither_skeleton_mesh_ex`] 100% 1-to-1.
#[allow(clippy::too_many_arguments)]
pub fn append_wither_skeleton_box_instances(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    death_time: f32,
    upside_down_height: Option<f32>,
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let base = mob_world_transform_gpu(
        world_pos,
        anim,
        Vec3::splat(WITHER_SKELETON_SCALE),
        death_time,
        90.0,
        upside_down_height,
    );
    let color_u32 = pack_rgba8_unorm(vertex_color(anim));
    let overlay_u32 = pack_rgba8_unorm(overlay);
    push_undead_biped_gpu(
        &SKELETON_TEMPLATE,
        base,
        anim,
        false,
        !anim.aimed_bow,
        color_u32,
        overlay_u32,
        bl,
        sl,
        tex_layer,
        out,
    );
}

/// GPU-instanced `LayerSheepWool` (`ModelSheep1`, `sheep_fur.png`) matching
/// [`build_sheep_wool_layer_mesh_ex`] 100% 1-to-1.
#[allow(clippy::too_many_arguments)]
pub fn append_sheep_wool_box_instances(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    wool_rgb: [f32; 3],
    is_baby: bool,
    death_time: f32,
    sheep_head_y_drop: f32,
    upside_down_height: Option<f32>,
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let (ls, lc) = if anim.limb_swing_amount != 0.0 {
        let leg_a = crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662) * 1.4 * anim.limb_swing_amount;
        if leg_a != 0.0 { crate::box_mesh::fast_sin_cos_f32(leg_a) } else { (0.0, 1.0) }
    } else {
        (0.0, 1.0)
    };
    let base = mob_world_transform_gpu(world_pos, anim, Vec3::ONE, death_time, 90.0, upside_down_height);
    let (head_base, body_base) = mob_baby_bases(base, is_baby, false, 8.0, 4.0);
    let color_u32 = pack_rgba8_unorm(tint_with_hurt(wool_rgb, 1.0, anim));
    let overlay_u32 = pack_rgba8_unorm(overlay);
    let head_mat = ModelBoxPart::world_matrix_from_pose(
        head_base,
        MODEL_SCALE,
        [0.0, 6.0 + sheep_head_y_drop * 9.0, -8.0],
        head_rx,
        head_ry,
        0.0,
    );
    let body_mat = mat_rot_x_pi_2(body_base, [0.0, 5.0, 2.0]);
    out.reserve(6);
    out.push(SHEEP_WOOL_HEAD.to_gpu_instance_from_world_mat(head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out.push(SHEEP_WOOL_BODY.to_gpu_instance_from_world_mat(body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out.push(SHEEP_WOOL_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [-3.0, 12.0, 7.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out.push(SHEEP_WOOL_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [3.0, 12.0, 7.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out.push(SHEEP_WOOL_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [-3.0, 12.0, -5.0], -ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
    out.push(SHEEP_WOOL_LEG.to_gpu_instance_from_world_mat(mat_rot_x_sc(body_base, [3.0, 12.0, -5.0], ls, lc), MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer));
}

/// GPU-instanced translucent `LayerSlimeGel` matching [`build_slime_gel_mesh_with_variant`] 1:1.
#[allow(clippy::too_many_arguments)]
pub fn append_slime_gel_box_instances(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    variant: &MobVariantVisual,
    upside_down_height: Option<f32>,
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let size = variant.slime_size.max(1) as f32;
    let f2 = variant.slime_squish / (size * 0.5 + 1.0);
    let f3 = (1.0 / (f2 + 1.0).max(0.1)).clamp(0.4, 2.5);
    let scale = Vec3::new(f3 * size, (1.0 / f3) * size, f3 * size);
    let base = mob_world_transform_gpu(world_pos, anim, scale, variant.death_time, 90.0, upside_down_height);
    out.push(SLIME_OUTER_GEL.to_gpu_instance_from_world_mat(
        base,
        MODEL_SCALE,
        64,
        64,
        pack_rgba8_unorm(vertex_color(anim)),
        pack_rgba8_unorm(overlay),
        bl,
        sl,
        0,
        tex_layer,
    ));
}

/// Dedicated `LayerWolfCollar` mesh for `ExtraEntityTexture::WolfCollar` (`wolf_collar.png`),
/// using exact `Z-Y-X` (`ModelRenderer.render`) Euler order matching `ModelWolf.wolfMane`,
/// explicit `is_sitting`, and wet-shake `mane_shake_z`.
#[allow(clippy::too_many_arguments)]
pub fn build_wolf_collar_layer_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    collar_rgb: [f32; 3],
    is_sitting: bool,
    is_baby: bool,
    mane_shake_z: f32,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> ExtraEntityTexture {
    let base = mob_world_transform_variant(world_pos, anim, Vec3::ONE, death_time);
    let collar_color = tint_with_hurt(collar_rgb, 1.0, anim);
    let mut collar = if is_sitting {
        let mut c = box64x32(21, 0, [-4.0, -3.0, -3.0], [8, 6, 7], 0.05, [-1.0, 16.0, -3.0]);
        c.rotate_x = PI * 2.0 / 5.0;
        c
    } else {
        let mut c = box64x32(21, 0, [-4.0, -3.0, -3.0], [8, 6, 7], 0.05, [-1.0, 14.0, -3.0]);
        c.rotate_x = FRAC_PI_2;
        c
    };
    collar.rotate_z = mane_shake_z;
    if !is_baby {
        collar.append_mesh(base, MODEL_SCALE, collar_color, vertices, indices);
    } else {
        let body_base = base
            * Mat4::from_scale(Vec3::splat(0.5))
            * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0));
        collar.append_mesh(body_base, MODEL_SCALE, collar_color, vertices, indices);
    }
    ExtraEntityTexture::WolfCollar
}

#[cfg(test)]
mod variant_tests {
    use super::*;
    use crate::box_mesh::{BOX_INDEX_COUNT, BOX_VERTEX_COUNT};

    fn mesh_bounds(verts: &[EntityVertex]) -> (Vec3, Vec3) {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for v in verts {
            let p = Vec3::from(v.pos);
            min = min.min(p);
            max = max.max(p);
        }
        (min, max)
    }

    #[test]
    fn distinct_mob_texture_mappings_for_pig_zombie_cave_spider_mooshroom_magma_cube_endermite() {
        assert_eq!(mob_extra_texture(MOB_ID_PIG_ZOMBIE), ExtraEntityTexture::PigZombie);
        assert_eq!(mob_extra_texture(MOB_ID_CAVE_SPIDER), ExtraEntityTexture::CaveSpider);
        assert_eq!(mob_extra_texture(MOB_ID_MOOSHROOM), ExtraEntityTexture::Mooshroom);
        assert_eq!(mob_extra_texture(MOB_ID_MAGMA_CUBE), ExtraEntityTexture::MagmaCube);
        assert_eq!(mob_extra_texture(MOB_ID_ENDERMITE), ExtraEntityTexture::Endermite);

        assert_eq!(
            ExtraEntityTexture::PigZombie.texture_path(),
            "assets/minecraft/textures/entity/zombie_pigman.png"
        );
        assert_eq!(
            ExtraEntityTexture::CaveSpider.texture_path(),
            "assets/minecraft/textures/entity/spider/cave_spider.png"
        );
        assert_eq!(
            ExtraEntityTexture::Mooshroom.texture_path(),
            "assets/minecraft/textures/entity/cow/mooshroom.png"
        );
        assert_eq!(
            ExtraEntityTexture::MagmaCube.texture_path(),
            "assets/minecraft/textures/entity/slime/magmacube.png"
        );
        assert_eq!(
            ExtraEntityTexture::Endermite.texture_path(),
            "assets/minecraft/textures/entity/endermite.png"
        );
    }

    #[test]
    fn baby_mob_scaling_shrinks_body_while_keeping_feet_grounded() {
        let anim = PlayerAnimState::default();
        let adult = MobVariantVisual::default();
        let baby = MobVariantVisual {
            is_baby: true,
            ..Default::default()
        };

        for mob_id in [MOB_ID_ZOMBIE, MOB_ID_PIG, MOB_ID_COW, MOB_ID_SHEEP, MOB_ID_WOLF] {
            let mut av = Vec::new();
            let mut ai = Vec::new();
            let mut bv = Vec::new();
            let mut bi = Vec::new();
            build_mob_mesh_with_variant(mob_id, [0.0, 64.0, 0.0], &anim, &adult, &mut av, &mut ai);
            build_mob_mesh_with_variant(mob_id, [0.0, 64.0, 0.0], &anim, &baby, &mut bv, &mut bi);

            let (amin, amax) = mesh_bounds(&av);
            let (bmin, bmax) = mesh_bounds(&bv);
            let adult_h = amax.y - amin.y;
            let baby_h = bmax.y - bmin.y;
            assert!(
                baby_h < adult_h * 0.78,
                "mob {mob_id}: baby height {baby_h} should be notably shorter than adult {adult_h}"
            );
            assert!(
                (bmin.y - 64.0).abs() < 0.05,
                "mob {mob_id}: baby feet should stay grounded near 64.0, got {}",
                bmin.y
            );
        }
    }

    #[test]
    fn slime_and_magma_cube_size_scaling_and_translucent_gel_layer() {
        let anim = PlayerAnimState::default();
        let small = MobVariantVisual {
            slime_size: 1,
            ..Default::default()
        };
        let big = MobVariantVisual {
            slime_size: 4,
            ..Default::default()
        };

        let mut sv = Vec::new();
        let mut si = Vec::new();
        let mut bv = Vec::new();
        let mut bi = Vec::new();
        let t_slime =
            build_mob_mesh_with_variant(MOB_ID_SLIME, [0.0, 64.0, 0.0], &anim, &small, &mut sv, &mut si);
        build_mob_mesh_with_variant(MOB_ID_SLIME, [0.0, 64.0, 0.0], &anim, &big, &mut bv, &mut bi);
        assert_eq!(t_slime, ExtraEntityTexture::Base(MobTextureKey::Slime));

        let (smin, smax) = mesh_bounds(&sv);
        let (bmin, bmax) = mesh_bounds(&bv);
        assert!(((bmax.y - bmin.y) / (smax.y - smin.y) - 4.0).abs() < 1e-4);
        // Outer gel cube renders separately via `build_slime_gel_mesh_with_variant` in translucent pass.
        let mut gv = Vec::new();
        let mut gi = Vec::new();
        build_slime_gel_mesh_with_variant([0.0, 64.0, 0.0], &anim, &small, &mut gv, &mut gi);
        assert_eq!(gv.len(), BOX_VERTEX_COUNT);
        assert!(gv.iter().all(|v| (v.color[3] - 1.0).abs() < 1e-6));

        // MagmaCube uses 1 core + 8 slices = 9 boxes and returns ExtraEntityTexture::MagmaCube.
        let mut mv = Vec::new();
        let mut mi = Vec::new();
        let t_magma = build_mob_mesh_with_variant(
            MOB_ID_MAGMA_CUBE,
            [0.0, 64.0, 0.0],
            &anim,
            &big,
            &mut mv,
            &mut mi,
        );
        assert_eq!(t_magma, ExtraEntityTexture::MagmaCube);
        assert_eq!(mv.len(), 9 * BOX_VERTEX_COUNT);
        assert_eq!(mi.len(), 9 * BOX_INDEX_COUNT);
    }

    #[test]
    fn creeper_swell_charged_aura_sheep_wool_sheared_wolf_collar_and_death_tip() {
        let anim = PlayerAnimState::default();

        // Creeper swelling widens XZ and charged adds inflated +2px aura layer (12 boxes vs 6).
        let (s_xz, s_y) = creeper_swell_scales(0.9);
        assert!(s_xz > 1.2 && s_y > 1.0);

        let mut cv0 = Vec::new();
        let mut ci0 = Vec::new();
        let mut cv1 = Vec::new();
        let mut ci1 = Vec::new();
        build_mob_mesh_with_variant(
            MOB_ID_CREEPER,
            [0.0; 3],
            &anim,
            &MobVariantVisual::default(),
            &mut cv0,
            &mut ci0,
        );
        build_mob_mesh_with_variant(
            MOB_ID_CREEPER,
            [0.0; 3],
            &anim,
            &MobVariantVisual {
                creeper_swell: 0.95,
                creeper_charged: true,
                ..Default::default()
            },
            &mut cv1,
            &mut ci1,
        );
        // Base Creeper stays 6 boxes (never bakes charged aura onto creeper.png);
        // dedicated `build_creeper_armor_layer_mesh` emits 6 boxes with scrolling UVs on creeper_armor.png.
        assert_eq!(cv0.len(), 6 * BOX_VERTEX_COUNT);
        assert_eq!(cv1.len(), 6 * BOX_VERTEX_COUNT);
        let mut ca_v = Vec::new();
        let mut ca_i = Vec::new();
        let ca_tex = build_creeper_armor_layer_mesh(
            [0.0; 3],
            &PlayerAnimState { age_in_ticks: 25.0, ..anim },
            0.95,
            0.0,
            &mut ca_v,
            &mut ca_i,
        );
        assert_eq!(ca_tex, ExtraEntityTexture::CreeperArmor);
        assert_eq!(ca_v.len(), 6 * BOX_VERTEX_COUNT);

        // Base Sheep stays 6 boxes (never bakes wool onto sheep.png);
        // dedicated `build_sheep_wool_layer_mesh` emits 6 dyed wool boxes on sheep_fur.png.
        let red = sheep_dye_rgb(14);
        let mut sv_wool = Vec::new();
        let mut si_wool = Vec::new();
        let mut sv_sheared = Vec::new();
        let mut si_sheared = Vec::new();
        build_mob_mesh_with_variant(
            MOB_ID_SHEEP,
            [0.0; 3],
            &anim,
            &MobVariantVisual {
                sheep_wool_rgb: Some(red),
                sheep_sheared: false,
                ..Default::default()
            },
            &mut sv_wool,
            &mut si_wool,
        );
        build_mob_mesh_with_variant(
            MOB_ID_SHEEP,
            [0.0; 3],
            &anim,
            &MobVariantVisual {
                sheep_wool_rgb: Some(red),
                sheep_sheared: true,
                ..Default::default()
            },
            &mut sv_sheared,
            &mut si_sheared,
        );
        assert_eq!(sv_sheared.len(), 6 * BOX_VERTEX_COUNT);
        assert_eq!(sv_wool.len(), 6 * BOX_VERTEX_COUNT);
        let mut sw_v = Vec::new();
        let mut sw_i = Vec::new();
        let sw_tex = build_sheep_wool_layer_mesh_ex(
            [0.0; 3], &anim, red, false, 0.0, 0.0, &mut sw_v, &mut sw_i,
        );
        assert_eq!(sw_tex, ExtraEntityTexture::SheepFur);
        assert_eq!(sw_v.len(), 6 * BOX_VERTEX_COUNT);
        assert!(
            sw_v.iter()
                .all(|v| (v.color[0] - red[0]).abs() < 1e-6 && (v.color[1] - red[1]).abs() < 1e-6)
        );

        // Base Wolf stays 11 boxes (never bakes fake collar onto wolf.png);
        // dedicated `build_wolf_collar_layer_mesh` emits 1 dyed collar box on wolf_collar.png.
        let mut wv = Vec::new();
        let mut wi = Vec::new();
        build_mob_mesh_with_variant(
            MOB_ID_WOLF,
            [0.0; 3],
            &anim,
            &MobVariantVisual {
                wolf_collar_rgb: Some([0.2, 0.3, 0.9]),
                ..Default::default()
            },
            &mut wv,
            &mut wi,
        );
        assert_eq!(wv.len(), 11 * BOX_VERTEX_COUNT);
        let mut wc_v = Vec::new();
        let mut wc_i = Vec::new();
        let wc_tex = build_wolf_collar_layer_mesh_ex(
            [0.0; 3],
            &anim,
            [0.2, 0.3, 0.9],
            false,
            false,
            0.0,
            0.0,
            &mut wc_v,
            &mut wc_i,
        );
        assert_eq!(wc_tex, ExtraEntityTexture::WolfCollar);
        assert_eq!(wc_v.len(), BOX_VERTEX_COUNT);

        // Death 90° tip-over flattens standing zombie height into horizontal width.
        let mut dv = Vec::new();
        let mut di = Vec::new();
        build_mob_mesh_with_variant(
            MOB_ID_ZOMBIE,
            [0.0, 64.0, 0.0],
            &anim,
            &MobVariantVisual {
                death_time: 20.0,
                ..Default::default()
            },
            &mut dv,
            &mut di,
        );
        let (dmin, dmax) = mesh_bounds(&dv);
        assert!((dmax.x - dmin.x) > 1.8, "dead zombie should lie flat along X: {}", dmax.x - dmin.x);
    }

    #[test]
    fn enderman_screaming_jaw_drop_carrying_arms_and_squid_orientation() {
        let anim = PlayerAnimState::default();

        // 1. Enderman screaming raises upper head 5/16 blocks above jaw, and carrying raises arms forward.
        let mut e_calm_v = Vec::new();
        let mut e_calm_i = Vec::new();
        build_enderman_mesh_with_state([0.0, 64.0, 0.0], &anim, false, false, &mut e_calm_v, &mut e_calm_i);

        let mut e_angry_v = Vec::new();
        let mut e_angry_i = Vec::new();
        build_enderman_mesh_with_state([0.0, 64.0, 0.0], &anim, true, true, &mut e_angry_v, &mut e_angry_i);

        let calm_head_max_y = e_calm_v[..BOX_VERTEX_COUNT]
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        let angry_head_max_y = e_angry_v[..BOX_VERTEX_COUNT]
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            ((angry_head_max_y - calm_head_max_y) - 5.0 * MODEL_SCALE).abs() < 1e-4,
            "Enderman screaming head lift should be 5/16: delta={}",
            angry_head_max_y - calm_head_max_y
        );

        // Arms (cuboids 3 and 4) visibly swing forward when carrying a block.
        let arm_diff: f32 = e_calm_v[3 * BOX_VERTEX_COUNT..5 * BOX_VERTEX_COUNT]
            .iter()
            .zip(&e_angry_v[3 * BOX_VERTEX_COUNT..5 * BOX_VERTEX_COUNT])
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(arm_diff > 5.0, "Enderman carrying arms should tilt forward: {arm_diff}");

        // 2. Squid rotates with pitch/roll around 0.5 Y centering.
        let mut sq0_v = Vec::new();
        let mut sq0_i = Vec::new();
        build_mob_mesh(MOB_ID_SQUID, [0.0, 64.0, 0.0], &anim, &mut sq0_v, &mut sq0_i);

        let pitched = PlayerAnimState {
            head_pitch_deg: 60.0,
            head_yaw_deg: 45.0,
            ..anim
        };
        let mut sq1_v = Vec::new();
        let mut sq1_i = Vec::new();
        build_mob_mesh(MOB_ID_SQUID, [0.0, 64.0, 0.0], &pitched, &mut sq1_v, &mut sq1_i);
        let sq_diff: f32 = sq0_v
            .iter()
            .zip(&sq1_v)
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(sq_diff > 10.0, "Squid pitch/roll should rotate body: {sq_diff}");
    }

    #[test]
    fn magma_cube_all_slice_uvs_stay_strictly_within_0_to_1_on_64x32_sheet() {
        let anim = PlayerAnimState {
            limb_swing_amount: 0.5,
            age_in_ticks: 10.0,
            ..Default::default()
        };
        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        build_mob_mesh_with_variant(
            MOB_ID_MAGMA_CUBE,
            [0.0, 64.0, 0.0],
            &anim,
            &MobVariantVisual {
                slime_size: 2,
                ..Default::default()
            },
            &mut verts,
            &mut idxs,
        );
        assert_eq!(verts.len(), 9 * BOX_VERTEX_COUNT);
        for (i, v) in verts.iter().enumerate() {
            assert!(
                (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                "MagmaCube vertex {i} UV out of [0, 1]: {:?}",
                v.uv
            );
        }
    }

    #[test]
    fn biped_and_player_have_strict_outward_ccw_winding_and_exact_modelbiped_pivots() {
        // Verify exact ModelBiped.java pixel coordinates:
        // In Y-down model pixels (feet at y = 24), scaled by PLAYER_RENDER_SCALE (0.9375):
        // head pivot y=0 (24px above feet), body y=0..12 (12..24px), arms x=±5 y=2 (22px),
        // legs x=±1.9 y=12 (12px).
        let biped = ModelBiped::new_player();
        assert_eq!(biped.head.pivot, [0.0, 0.0, 0.0]);
        assert_eq!(biped.body.pivot, [0.0, 0.0, 0.0]);
        assert_eq!(biped.right_arm.pivot, [-5.0, 2.0, 0.0]);
        assert_eq!(biped.left_arm.pivot, [5.0, 2.0, 0.0]);
        assert_eq!(biped.right_leg.pivot, [-1.9, 12.0, 0.0]);
        assert_eq!(biped.left_leg.pivot, [1.9, 12.0, 0.0]);

        let anim = PlayerAnimState {
            limb_swing: 5.0,
            limb_swing_amount: 0.8,
            age_in_ticks: 24.0,
            head_yaw_deg: 25.0,
            head_pitch_deg: -18.0,
            body_yaw_deg: -15.0,
            swing_progress: 0.4,
            is_sneaking: false,
            held_item_right: 3,
            aimed_bow: false,
            hurt_flash: false,
        };

        // Check both 7-part ModelBiped (paper doll) and 12-part ModelPlayer (Steve & Alex).
        let mut biped_v = Vec::new();
        let mut biped_i = Vec::new();
        build_player_mesh([0.0, 0.0, 0.0], &anim, &mut biped_v, &mut biped_i);

        let mut player_steve_v = Vec::new();
        let mut player_steve_i = Vec::new();
        let p_anim: player::PlayerAnimState = anim.into();
        player::build_player_mesh([0.0, 0.0, 0.0], &p_anim, &mut player_steve_v, &mut player_steve_i);

        let mut player_alex_v = Vec::new();
        let mut player_alex_i = Vec::new();
        let alex_anim = player::PlayerAnimState {
            slim_arms: true,
            ..p_anim
        };
        player::build_player_mesh([0.0, 0.0, 0.0], &alex_anim, &mut player_alex_v, &mut player_alex_i);

        for (label, verts, idxs) in [
            ("ModelBiped", &biped_v, &biped_i),
            ("ModelPlayerSteve", &player_steve_v, &player_steve_i),
            ("ModelPlayerAlex", &player_alex_v, &player_alex_i),
        ] {
            for (box_idx, (box_verts, box_idxs)) in verts
                .chunks_exact(BOX_VERTEX_COUNT)
                .zip(idxs.chunks_exact(BOX_INDEX_COUNT))
                .enumerate()
            {
                let base_v = (box_idx * BOX_VERTEX_COUNT) as u32;
                let center = box_verts.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>()
                    / (BOX_VERTEX_COUNT as f32);
                for tri in box_idxs.chunks_exact(3) {
                    let v0 = &box_verts[(tri[0] - base_v) as usize];
                    let v1 = &box_verts[(tri[1] - base_v) as usize];
                    let v2 = &box_verts[(tri[2] - base_v) as usize];
                    let p0 = Vec3::from(v0.pos);
                    let p1 = Vec3::from(v1.pos);
                    let p2 = Vec3::from(v2.pos);
                    let ccw_n = (p1 - p0).cross(p2 - p0).normalize();
                    let stored_n = Vec3::from(v0.normal);
                    assert!(
                        ccw_n.dot(stored_n) > 0.999,
                        "{label} box {box_idx}: triangle CCW normal {ccw_n:?} disagrees with stored normal {stored_n:?}"
                    );
                    let tri_center = (p0 + p1 + p2) / 3.0;
                    assert!(
                        ccw_n.dot(tri_center - center) > 0.0,
                        "{label} box {box_idx}: triangle is wound inside-out!"
                    );
                }
            }
        }
    }

    #[test]
    fn skeleton_double_sided_ribcage_body_and_squid_eight_animated_tentacles_above_ground() {
        // 1. Skeleton (`ModelSkeleton`): 7 boxes with double-sided `bipedBody` (8*36 indices),
        // exact 8x12x4 body spanning y in [0.75..1.5], and ribcage UV in [16..40]/64 x [16..32]/32.
        let idle = PlayerAnimState::default();
        let mut sk_v = Vec::new();
        let mut sk_i = Vec::new();
        build_mob_mesh_with_variant(
            MOB_ID_SKELETON,
            [0.0, 64.0, 0.0],
            &idle,
            &MobVariantVisual::default(),
            &mut sk_v,
            &mut sk_i,
        );
        assert_eq!(sk_v.len(), 7 * BOX_VERTEX_COUNT);
        assert_eq!(sk_i.len(), 8 * BOX_INDEX_COUNT, "body box must be double-sided");

        // Body is box index 1 (vertices 24..48), offset by `+0.0078125` (`-1.5078125F`).
        let body_verts = &sk_v[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT];
        let (bmin, bmax) = mesh_bounds(body_verts);
        assert!((bmin.y - 64.7578125).abs() < 1e-4, "body bottom={}", bmin.y);
        assert!((bmax.y - 65.5078125).abs() < 1e-4, "body top={}", bmax.y);
        assert!(((bmax.x - bmin.x) - 0.5).abs() < 1e-4);
        assert!(((bmax.z - bmin.z) - 0.25).abs() < 1e-4);
        for v in body_verts {
            assert!(
                (16.0 / 64.0 - 1e-5..=40.0 / 64.0 + 1e-5).contains(&v.uv[0]),
                "skeleton body U out of (16,16) 8x12x4 region: {}",
                v.uv[0]
            );
            assert!(
                (16.0 / 32.0 - 1e-5..=1.0 + 1e-5).contains(&v.uv[1]),
                "skeleton body V out of (16,16) 8x12x4 region: {}",
                v.uv[1]
            );
        }

        // 2. Squid (`ModelSquid`): 1 mantle + 8 radial tentacles = 9 boxes, all tentacles visible
        // above world_pos[1] and animated smoothly over age_in_ticks.
        let mut sq_t0_v = Vec::new();
        let mut sq_t0_i = Vec::new();
        build_mob_mesh(MOB_ID_SQUID, [0.0, 64.0, 0.0], &idle, &mut sq_t0_v, &mut sq_t0_i);
        assert_eq!(sq_t0_v.len(), 9 * BOX_VERTEX_COUNT);
        assert_eq!(sq_t0_i.len(), 9 * BOX_INDEX_COUNT);

        // Exact `RenderSquid.java:22-26`: T(0, 0.5, 0) * Ry(180-yaw) * Rx(pitch) * Ry(roll) * T(0, -1.2, 0)
        // * S(-1, -1, 1) * T(0, -1.5078125, 0) places mantle top at y + 0.8078125 and tentacles below.
        let (sq_min, sq_max) = mesh_bounds(&sq_t0_v);
        assert!(
            (sq_max.y - (64.0 + 0.8078125)).abs() < 1e-4,
            "squid mantle top should match RenderSquid.java:22-26 (+0.8078125): max_y={}",
            sq_max.y
        );
        assert!(
            (sq_max.y - sq_min.y) > 1.9,
            "squid mantle + tentacles should span ~2.06 blocks: span={}",
            sq_max.y - sq_min.y
        );

        let animated = PlayerAnimState {
            age_in_ticks: 13.0,
            ..idle
        };
        let mut sq_t1_v = Vec::new();
        let mut sq_t1_i = Vec::new();
        build_mob_mesh(MOB_ID_SQUID, [0.0, 64.0, 0.0], &animated, &mut sq_t1_v, &mut sq_t1_i);
        let tentacle_delta: f32 = sq_t0_v[BOX_VERTEX_COUNT..]
            .iter()
            .zip(&sq_t1_v[BOX_VERTEX_COUNT..])
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(
            tentacle_delta > 5.0,
            "all 8 squid tentacles should fan outward/inward over age_in_ticks: {tentacle_delta}"
        );
    }

    #[test]
    fn phase7_endermite_elder_guardian_rabbit_scale_baby_zombie_villager_and_death_tip_layers() {
        let anim = PlayerAnimState::default();

        // 1. Endermite (67) must produce non-empty 4-box mesh via `build_mob_mesh_with_variant`.
        let mut em_v = Vec::new();
        let mut em_i = Vec::new();
        let em_tex = build_mob_mesh_with_variant(
            MOB_ID_ENDERMITE,
            [0.0, 64.0, 0.0],
            &anim,
            &MobVariantVisual::default(),
            &mut em_v,
            &mut em_i,
        );
        assert_eq!(em_tex, ExtraEntityTexture::Endermite);
        assert_eq!(em_v.len(), 4 * BOX_VERTEX_COUNT);
        assert_eq!(em_i.len(), 4 * BOX_INDEX_COUNT);

        // 2. Elder Guardian scales by exact vanilla 2.35x (`RenderGuardian.preRenderCallback`).
        let mut g_v = Vec::new();
        let mut g_i = Vec::new();
        let mut eg_v = Vec::new();
        let mut eg_i = Vec::new();
        crate::extra_mobs::build_guardian_mesh_ex([0.0, 64.0, 0.0], &anim, false, 0.0, &mut g_v, &mut g_i);
        crate::extra_mobs::build_guardian_mesh_ex([0.0, 64.0, 0.0], &anim, true, 0.0, &mut eg_v, &mut eg_i);
        let (gmin, gmax) = mesh_bounds(&g_v);
        let (egmin, egmax) = mesh_bounds(&eg_v);
        let ratio = (egmax.y - egmin.y) / (gmax.y - gmin.y);
        assert!(
            (ratio - crate::extra_mobs::ELDER_GUARDIAN_SCALE).abs() < 1e-4,
            "Elder Guardian height ratio must be 2.35x, got {ratio}"
        );

        // 3. Adult Rabbit renders at vanilla 1.8.9 `ModelRabbit.render` 1.0x scale (0.6x was MC 1.9+).
        let mut rb_v = Vec::new();
        let mut rb_i = Vec::new();
        build_mob_mesh_with_variant(
            101,
            [0.0, 64.0, 0.0],
            &anim,
            &MobVariantVisual::default(),
            &mut rb_v,
            &mut rb_i,
        );
        let (rmin, rmax) = mesh_bounds(&rb_v);
        let rabbit_h = rmax.y - rmin.y;
        assert!(
            rabbit_h > 0.90 && rabbit_h < 1.25,
            "Adult Rabbit height at 1.0x vanilla 1.8.9 scale should be ~1.06 blocks, got {rabbit_h}"
        );

        // 4. Baby Zombie Villager shrinks height while staying grounded, and tips 90° on death.
        let mut zv_adult = Vec::new();
        let mut zv_baby = Vec::new();
        let mut zv_dead = Vec::new();
        let mut idx = Vec::new();
        crate::wave5_layers::build_zombie_villager_mesh_ex([0.0, 64.0, 0.0], &anim, false, 0.0, &mut zv_adult, &mut idx);
        idx.clear();
        crate::wave5_layers::build_zombie_villager_mesh_ex([0.0, 64.0, 0.0], &anim, true, 0.0, &mut zv_baby, &mut idx);
        idx.clear();
        crate::wave5_layers::build_zombie_villager_mesh_ex([0.0, 64.0, 0.0], &anim, false, 20.0, &mut zv_dead, &mut idx);
        let (zamin, zamax) = mesh_bounds(&zv_adult);
        let (zbmin, zbmax) = mesh_bounds(&zv_baby);
        let (zdmin, zdmax) = mesh_bounds(&zv_dead);
        assert!((zbmax.y - zbmin.y) < (zamax.y - zamin.y) * 0.75);
        assert!((zbmin.y - 64.0).abs() < 0.05);
        assert!((zdmax.y - zdmin.y) < (zamax.y - zamin.y) * 0.6);

        // 5. Wither Skeleton, Enderman, Iron Golem, and overlay layers tip 90° on `death_time = 20.0`.
        let mut ws0 = Vec::new();
        let mut ws1 = Vec::new();
        idx.clear();
        build_wither_skeleton_mesh_ex([0.0, 64.0, 0.0], &anim, 0.0, &mut ws0, &mut idx);
        idx.clear();
        build_wither_skeleton_mesh_ex([0.0, 64.0, 0.0], &anim, 20.0, &mut ws1, &mut idx);
        let (ws0_min, ws0_max) = mesh_bounds(&ws0);
        let (ws1_min, ws1_max) = mesh_bounds(&ws1);
        assert!((ws1_max.y - ws1_min.y) < (ws0_max.y - ws0_min.y) * 0.5);

        let mut em0 = Vec::new();
        let mut em1 = Vec::new();
        idx.clear();
        build_enderman_mesh_with_state_ex([0.0, 64.0, 0.0], &anim, false, false, 0.0, &mut em0, &mut idx);
        idx.clear();
        build_enderman_mesh_with_state_ex([0.0, 64.0, 0.0], &anim, false, false, 20.0, &mut em1, &mut idx);
        let (em0_min, em0_max) = mesh_bounds(&em0);
        let (em1_min, em1_max) = mesh_bounds(&em1);
        assert!((em1_max.y - em1_min.y) < (em0_max.y - em0_min.y) * 0.4);

        let mut ee0 = Vec::new();
        let mut ee1 = Vec::new();
        idx.clear();
        crate::mob_layers::build_enderman_eyes_mesh_ex([0.0, 64.0, 0.0], &anim, false, 0.0, &mut ee0, &mut idx);
        idx.clear();
        crate::mob_layers::build_enderman_eyes_mesh_ex([0.0, 64.0, 0.0], &anim, false, 20.0, &mut ee1, &mut idx);
        let (_, ee0_max) = mesh_bounds(&ee0);
        let (_, ee1_max) = mesh_bounds(&ee1);
        assert!(ee1_max.y < ee0_max.y - 1.5, "Enderman eyes must tip down on death");

        let mut ps0 = Vec::new();
        let mut ps1 = Vec::new();
        idx.clear();
        crate::mob_layers::build_pig_saddle_mesh_ex([0.0, 64.0, 0.0], &anim, 0.0, &mut ps0, &mut idx);
        idx.clear();
        crate::mob_layers::build_pig_saddle_mesh_ex([0.0, 64.0, 0.0], &anim, 20.0, &mut ps1, &mut idx);
        let (_, ps0_max) = mesh_bounds(&ps0);
        let (_, ps1_max) = mesh_bounds(&ps1);
        assert!(ps1_max.y < ps0_max.y - 0.15, "Pig saddle must tip down on death");
    }

    #[test]
    fn squid_explicit_pitch_yaw_and_no_death_tip_over() {
        let def = MobVariantVisual::default();
        assert_eq!(def.squid_pitch_deg, None);
        assert_eq!(def.squid_yaw_deg, None);
        assert_eq!(def.chicken_wing_flap, None);

        let anim = PlayerAnimState {
            head_pitch_deg: 10.0,
            head_yaw_deg: 15.0,
            ..Default::default()
        };

        // Explicit squid_pitch_deg & squid_yaw_deg override anim head angles.
        let mut v_default = Vec::new();
        let mut i_default = Vec::new();
        build_mob_mesh_with_variant(
            MOB_ID_SQUID,
            [0.0, 64.0, 0.0],
            &anim,
            &MobVariantVisual {
                squid_tentacle_angle: Some(0.3),
                ..Default::default()
            },
            &mut v_default,
            &mut i_default,
        );

        let mut v_explicit = Vec::new();
        let mut i_explicit = Vec::new();
        build_mob_mesh_with_variant(
            MOB_ID_SQUID,
            [0.0, 64.0, 0.0],
            &anim,
            &MobVariantVisual {
                squid_tentacle_angle: Some(0.3),
                squid_pitch_deg: Some(75.0),
                squid_yaw_deg: Some(120.0),
                ..Default::default()
            },
            &mut v_explicit,
            &mut i_explicit,
        );
        let delta: f32 = v_default
            .iter()
            .zip(&v_explicit)
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(delta > 20.0, "explicit squid pitch/yaw should rotate squid: delta={delta}");

        // RenderSquid.rotateCorpse overrides without calling super.rotateCorpse -> NO death Z tip!
        let mut v_dead = Vec::new();
        let mut i_dead = Vec::new();
        build_mob_mesh_with_variant(
            MOB_ID_SQUID,
            [0.0, 64.0, 0.0],
            &anim,
            &MobVariantVisual {
                squid_tentacle_angle: Some(0.3),
                squid_pitch_deg: Some(75.0),
                squid_yaw_deg: Some(120.0),
                death_time: 20.0,
                ..Default::default()
            },
            &mut v_dead,
            &mut i_dead,
        );
        assert_eq!(v_explicit, v_dead, "Squid must NOT tip over on death_time");
    }

    #[test]
    fn chicken_wings_fold_while_walking_and_flap_only_with_variant_wing_flap() {
        let idle = PlayerAnimState::default();
        let walking = PlayerAnimState {
            limb_swing: 7.5,
            limb_swing_amount: 1.0,
            age_in_ticks: 13.0,
            ..Default::default()
        };

        let mut v_idle = Vec::new();
        let mut i_idle = Vec::new();
        let mut v_walk = Vec::new();
        let mut i_walk = Vec::new();
        build_mob_mesh_with_variant(
            MOB_ID_CHICKEN,
            [0.0, 64.0, 0.0],
            &idle,
            &MobVariantVisual::default(),
            &mut v_idle,
            &mut i_idle,
        );
        build_mob_mesh_with_variant(
            MOB_ID_CHICKEN,
            [0.0, 64.0, 0.0],
            &walking,
            &MobVariantVisual::default(),
            &mut v_walk,
            &mut i_walk,
        );
        // Parts 6 & 7 are right_wing and left_wing: must be identical when walking on ground!
        assert_eq!(
            &v_idle[6 * BOX_VERTEX_COUNT..8 * BOX_VERTEX_COUNT],
            &v_walk[6 * BOX_VERTEX_COUNT..8 * BOX_VERTEX_COUNT],
            "Chicken wings must not fake-flap from limb_swing_amount while walking"
        );

        // Plain build_mob_mesh(MOB_ID_CHICKEN) also keeps wings folded while walking.
        let mut v_plain = Vec::new();
        let mut i_plain = Vec::new();
        build_mob_mesh(MOB_ID_CHICKEN, [0.0, 64.0, 0.0], &walking, &mut v_plain, &mut i_plain);
        assert_eq!(
            &v_idle[6 * BOX_VERTEX_COUNT..8 * BOX_VERTEX_COUNT],
            &v_plain[6 * BOX_VERTEX_COUNT..8 * BOX_VERTEX_COUNT]
        );

        // Explicit airborne wing flap raises wings outward along X.
        let mut v_flap = Vec::new();
        let mut i_flap = Vec::new();
        build_mob_mesh_with_variant(
            MOB_ID_CHICKEN,
            [0.0, 64.0, 0.0],
            &walking,
            &MobVariantVisual {
                chicken_wing_flap: Some(1.2),
                ..Default::default()
            },
            &mut v_flap,
            &mut i_flap,
        );
        let (fold_min, fold_max) = mesh_bounds(&v_walk[6 * BOX_VERTEX_COUNT..8 * BOX_VERTEX_COUNT]);
        let (flap_min, flap_max) = mesh_bounds(&v_flap[6 * BOX_VERTEX_COUNT..8 * BOX_VERTEX_COUNT]);
        assert!(
            (flap_max.x - flap_min.x) > (fold_max.x - fold_min.x) + 0.2,
            "explicit chicken_wing_flap must spread wings outward"
        );
    }

    #[test]
    fn sheep_wool_layer_ex_drops_head_pivot_when_grazing() {
        let anim = PlayerAnimState::default();
        let rgb = sheep_dye_rgb(4);
        let mut v0 = Vec::new();
        let mut i0 = Vec::new();
        let mut v_graze = Vec::new();
        let mut i_graze = Vec::new();

        let t0 = build_sheep_wool_layer_mesh_ex(
            [0.0, 64.0, 0.0],
            &anim,
            rgb,
            false,
            0.0,
            0.0,
            &mut v0,
            &mut i0,
        );
        let t1 = build_sheep_wool_layer_mesh_ex(
            [0.0, 64.0, 0.0],
            &anim,
            rgb,
            false,
            0.0,
            1.0,
            &mut v_graze,
            &mut i_graze,
        );
        assert_eq!(t0, ExtraEntityTexture::SheepFur);
        assert_eq!(t1, ExtraEntityTexture::SheepFur);

        // Head wool (first 24 vertices) drops by exact 9.0 * MODEL_SCALE = 0.5625 blocks; body/legs unchanged.
        let dy = v0[0].pos[1] - v_graze[0].pos[1];
        assert!((dy - 9.0 * MODEL_SCALE).abs() < 1e-4, "expected 9px drop, got {dy}");
        assert_eq!(&v0[BOX_VERTEX_COUNT..], &v_graze[BOX_VERTEX_COUNT..]);
    }

    #[test]
    fn magma_cube_pre_render_squish_squash_and_stretch() {
        let anim = PlayerAnimState::default();
        let mut v_rest = Vec::new();
        let mut v_stretch = Vec::new();
        let mut v_squash = Vec::new();
        let mut idx = Vec::new();

        build_mob_mesh_with_variant(
            MOB_ID_MAGMA_CUBE,
            [0.0, 64.0, 0.0],
            &anim,
            &MobVariantVisual {
                slime_size: 2,
                slime_squish: 0.0,
                ..Default::default()
            },
            &mut v_rest,
            &mut idx,
        );
        idx.clear();
        build_mob_mesh_with_variant(
            MOB_ID_MAGMA_CUBE,
            [0.0, 64.0, 0.0],
            &anim,
            &MobVariantVisual {
                slime_size: 2,
                slime_squish: 1.0,
                ..Default::default()
            },
            &mut v_stretch,
            &mut idx,
        );
        idx.clear();
        build_mob_mesh_with_variant(
            MOB_ID_MAGMA_CUBE,
            [0.0, 64.0, 0.0],
            &anim,
            &MobVariantVisual {
                slime_size: 2,
                slime_squish: -0.6,
                ..Default::default()
            },
            &mut v_squash,
            &mut idx,
        );

        let (rmin, rmax) = mesh_bounds(&v_rest);
        let (stmin, stmax) = mesh_bounds(&v_stretch);
        let (sqmin, sqmax) = mesh_bounds(&v_squash);

        // Positive squish narrows XZ and stretches Y.
        assert!((stmax.x - stmin.x) < (rmax.x - rmin.x) * 0.8);
        assert!((stmax.y - stmin.y) > (rmax.y - rmin.y) * 1.4);
        // Negative squish widens XZ and compresses Y (exact RenderMagmaCube.preRenderCallback).
        assert!((sqmax.x - sqmin.x) > (rmax.x - rmin.x) * 1.2);
        assert!((sqmax.y - sqmin.y) < (rmax.y - rmin.y) * 0.8);
    }

    #[test]
    fn wolf_full_euler_order_sitting_tail_wag_angry_lock_shake_wet_shade_and_collar_ex() {
        let walking = PlayerAnimState {
            limb_swing: 0.0, // cos(0) = 1.0 -> leg_a = 1.4
            limb_swing_amount: 1.0,
            ..Default::default()
        };

        // 1. Sitting wolf wags tail when NOT angry, locks tail.rotate_y = 0 when angry.
        let mut sit_calm_v = Vec::new();
        let mut sit_angry_v = Vec::new();
        let mut idx = Vec::new();
        build_wolf_mesh_full(
            [0.0, 64.0, 0.0],
            &walking,
            true,
            false,
            PI / 5.0,
            0.0,
            [0.0; 4],
            1.0,
            false,
            0.0,
            &mut sit_calm_v,
            &mut idx,
        );
        idx.clear();
        build_wolf_mesh_full(
            [0.0, 64.0, 0.0],
            &walking,
            true,
            true,
            PI / 5.0,
            0.0,
            [0.0; 4],
            1.0,
            false,
            0.0,
            &mut sit_angry_v,
            &mut idx,
        );
        // Tail is box index 10 (last of 11 boxes).
        let tail_slice = 10 * BOX_VERTEX_COUNT..11 * BOX_VERTEX_COUNT;
        let tail_delta: f32 = sit_calm_v[tail_slice.clone()]
            .iter()
            .zip(&sit_angry_v[tail_slice])
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(tail_delta > 1.0, "sitting non-angry wolf must wag tail: delta={tail_delta}");

        // 2. ZYX body/mane shake rolls around spine (Z) rather than yawing sideways, and wet_shade dims RGB.
        let shake = [0.25, 0.45, -0.40, 0.20];
        let mut shake_v = Vec::new();
        let mut collar_v = Vec::new();
        idx.clear();
        build_wolf_mesh_full(
            [0.0, 64.0, 0.0],
            &PlayerAnimState::default(),
            false,
            false,
            PI / 5.0,
            0.3,
            shake,
            0.75,
            false,
            0.0,
            &mut shake_v,
            &mut idx,
        );
        assert!(
            shake_v
                .iter()
                .all(|v| (v.color[0] - 0.75).abs() < 1e-6 && (v.color[2] - 0.75).abs() < 1e-6),
            "wet_shade must multiply RGB"
        );

        // Box index 5 is `mane` (heads 0..4, body 4, mane 5).
        // Verify collar_ex (ZYX + mane_shake_z) stays locked to wolfMane centroid!
        idx.clear();
        let ctex = build_wolf_collar_layer_mesh_ex(
            [0.0, 64.0, 0.0],
            &PlayerAnimState::default(),
            [0.8, 0.2, 0.2],
            false,
            false,
            shake[1],
            0.0,
            &mut collar_v,
            &mut idx,
        );
        assert_eq!(ctex, ExtraEntityTexture::WolfCollar);
        let mane_verts = &shake_v[5 * BOX_VERTEX_COUNT..6 * BOX_VERTEX_COUNT];
        let mane_center = mane_verts.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>()
            / (BOX_VERTEX_COUNT as f32);
        let collar_center = collar_v.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>()
            / (BOX_VERTEX_COUNT as f32);
        assert!(
            (mane_center - collar_center).length() < 1e-4,
            "wolf collar_ex must match wolfMane centroid under ZYX shake: {mane_center:?} vs {collar_center:?}"
        );

        // 3. Death tip-over flattens wolf height.
        let mut dead_v = Vec::new();
        idx.clear();
        build_wolf_mesh_full(
            [0.0, 64.0, 0.0],
            &PlayerAnimState::default(),
            false,
            false,
            PI / 5.0,
            0.0,
            [0.0; 4],
            1.0,
            false,
            20.0,
            &mut dead_v,
            &mut idx,
        );
        let (_, dead_max) = mesh_bounds(&dead_v);
        let (_, alive_max) = mesh_bounds(&sit_angry_v);
        assert!(dead_max.y < alive_max.y - 0.2, "dead wolf should tip sideways");
    }

    #[test]
    fn arthropods_flip_180_degrees_on_death() {
        assert!((death_tip_angle_max_deg(20.0, 180.0) - 180.0).abs() < 1e-5);
        assert!((death_tip_angle_max_deg(20.0, 90.0) - 90.0).abs() < 1e-5);
        assert_eq!(death_tip_angle_max_deg(0.0, 180.0), 0.0);

        let anim = PlayerAnimState::default();
        let origin_y = 64.0_f32;
        for mob_id in [MOB_ID_SPIDER, MOB_ID_CAVE_SPIDER, MOB_ID_SILVERFISH, MOB_ID_ENDERMITE] {
            let mut alive_v = Vec::new();
            let mut dead_v = Vec::new();
            let mut idx = Vec::new();
            build_mob_mesh_with_variant(
                mob_id,
                [0.0, origin_y, 0.0],
                &anim,
                &MobVariantVisual::default(),
                &mut alive_v,
                &mut idx,
            );
            idx.clear();
            build_mob_mesh_with_variant(
                mob_id,
                [0.0, origin_y, 0.0],
                &anim,
                &MobVariantVisual {
                    death_time: 20.0,
                    ..Default::default()
                },
                &mut dead_v,
                &mut idx,
            );
            // 180° Z rotation around world_pos negates every vertex's (y - origin_y)!
            for (a, d) in alive_v.iter().zip(&dead_v) {
                let expected_y = origin_y - (a.pos[1] - origin_y);
                assert!(
                    (d.pos[1] - expected_y).abs() < 1e-4,
                    "arthropod {mob_id} did not flip 180° on death: alive_y={}, dead_y={}, expected={expected_y}",
                    a.pos[1],
                    d.pos[1]
                );
            }
        }
    }

    #[test]
    fn fuzz_zero_struct_gpu_mobs_match_cpu_builders() {
        let mut rng: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next_f32 = || -> f32 {
            rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            ((rng >> 40) as f32) * (1.0 / ((1u32 << 24) as f32))
        };

        let gpu_mob_ids: [u8; 13] = [
            MOB_ID_PIG,
            MOB_ID_COW,
            MOB_ID_MOOSHROOM,
            MOB_ID_SHEEP,
            MOB_ID_CHICKEN,
            MOB_ID_CREEPER,
            MOB_ID_SKELETON,
            MOB_ID_ZOMBIE,
            MOB_ID_PIG_ZOMBIE,
            MOB_ID_GIANT,
            MOB_ID_SPIDER,
            MOB_ID_CAVE_SPIDER,
            MOB_ID_VILLAGER,
        ];

        let eval_gpu_bounds = |insts: &[GpuEntityBoxInstance]| -> ([f32; 3], [f32; 3]) {
            let mut bmin = [f32::INFINITY; 3];
            let mut bmax = [f32::NEG_INFINITY; 3];
            for inst in insts {
                for row in [inst.row0, inst.row1, inst.row2] {
                    for v in row {
                        assert!(v.is_finite(), "non-finite GpuEntityBoxInstance matrix entry: {v}");
                    }
                }
                for cx in [0.0_f32, 1.0] {
                    for cy in [0.0_f32, 1.0] {
                        for cz in [0.0_f32, 1.0] {
                            let px = inst.row0[0] * cx + inst.row0[1] * cy + inst.row0[2] * cz + inst.row0[3];
                            let py = inst.row1[0] * cx + inst.row1[1] * cy + inst.row1[2] * cz + inst.row1[3];
                            let pz = inst.row2[0] * cx + inst.row2[1] * cy + inst.row2[2] * cz + inst.row2[3];
                            bmin[0] = bmin[0].min(px);
                            bmin[1] = bmin[1].min(py);
                            bmin[2] = bmin[2].min(pz);
                            bmax[0] = bmax[0].max(px);
                            bmax[1] = bmax[1].max(py);
                            bmax[2] = bmax[2].max(pz);
                        }
                    }
                }
            }
            (bmin, bmax)
        };

        let mut cpu_v = Vec::new();
        let mut cpu_i = Vec::new();
        let mut gpu_out = Vec::new();
        let mut total_checks = 0usize;

        for case in 0..200usize {
            let pos = [
                (next_f32() - 0.5) * 40.0,
                64.0 + (next_f32() - 0.5) * 8.0,
                (next_f32() - 0.5) * 40.0,
            ];
            let anim = PlayerAnimState {
                limb_swing: next_f32() * 30.0,
                limb_swing_amount: if case % 5 == 0 { 0.0 } else { next_f32() },
                age_in_ticks: next_f32() * 500.0,
                head_yaw_deg: (next_f32() - 0.5) * 360.0,
                head_pitch_deg: (next_f32() - 0.5) * 160.0,
                body_yaw_deg: (next_f32() - 0.5) * 360.0,
                swing_progress: if case % 3 == 0 { next_f32() } else { 0.0 },
                is_sneaking: (case % 7) == 0,
                held_item_right: (case % 4) as u8,
                aimed_bow: (case % 6) == 0,
                hurt_flash: (case % 11) == 0,
            };
            let variant = MobVariantVisual {
                is_baby: (case % 4) == 0,
                death_time: if case % 9 == 0 { next_f32() * 20.0 } else { 0.0 },
                creeper_swell: if case % 5 == 0 { next_f32() } else { 0.0 },
                sheep_head_y_drop: next_f32(),
                chicken_wing_flap: if case % 2 == 0 { Some(next_f32() * 1.5) } else { None },
                slime_size: ((case % 4) + 1) as u8,
                slime_squish: (next_f32() - 0.5) * 0.4,
                ..Default::default()
            };

            // Check every GPU mob ID against CPU builder
            for &mid in &gpu_mob_ids {
                cpu_v.clear();
                cpu_i.clear();
                gpu_out.clear();
                build_mob_mesh_with_variant(mid, pos, &anim, &variant, &mut cpu_v, &mut cpu_i);
                assert!(append_mob_box_instances(
                    mid, pos, &anim, &variant, None, [0.0; 4], 15, 15, 0, &mut gpu_out,
                ));
                assert_eq!(
                    gpu_out.len() * 24,
                    cpu_v.len(),
                    "mob {mid} case {case}: GPU box count {} != CPU boxes {}",
                    gpu_out.len(),
                    cpu_v.len() / 24
                );
                let (cmin, cmax) = mesh_bounds(&cpu_v);
                let (gmin, gmax) = eval_gpu_bounds(&gpu_out);
                let tol = if mid == MOB_ID_GIANT { 1.5e-2 } else { 2.5e-3 };
                for axis in 0..3 {
                    assert!(
                        (cmin[axis] - gmin[axis]).abs() < tol && (cmax[axis] - gmax[axis]).abs() < tol,
                        "mob {mid} case {case} axis {axis} mismatch: cpu=[{}, {}] gpu=[{}, {}]",
                        cmin[axis], cmax[axis], gmin[axis], gmax[axis]
                    );
                }
                total_checks += 1;
            }

            // Check Slime + SlimeGel + WitherSkeleton + SheepWool
            cpu_v.clear();
            cpu_i.clear();
            gpu_out.clear();
            build_mob_mesh_with_variant(MOB_ID_SLIME, pos, &anim, &variant, &mut cpu_v, &mut cpu_i);
            assert!(append_mob_box_instances(
                MOB_ID_SLIME, pos, &anim, &variant, None, [0.0; 4], 15, 15, 0, &mut gpu_out,
            ));
            assert_eq!(gpu_out.len() * 24, cpu_v.len());
            let (cmin, cmax) = mesh_bounds(&cpu_v);
            let (gmin, gmax) = eval_gpu_bounds(&gpu_out);
            for axis in 0..3 {
                assert!((cmin[axis] - gmin[axis]).abs() < 3e-3 && (cmax[axis] - gmax[axis]).abs() < 3e-3);
            }

            cpu_v.clear();
            cpu_i.clear();
            gpu_out.clear();
            build_slime_gel_mesh_with_variant(pos, &anim, &variant, &mut cpu_v, &mut cpu_i);
            append_slime_gel_box_instances(pos, &anim, &variant, None, [0.0; 4], 15, 15, 0, &mut gpu_out);
            assert_eq!(gpu_out.len() * 24, cpu_v.len());
            let (cmin, cmax) = mesh_bounds(&cpu_v);
            let (gmin, gmax) = eval_gpu_bounds(&gpu_out);
            for axis in 0..3 {
                assert!((cmin[axis] - gmin[axis]).abs() < 3e-3 && (cmax[axis] - gmax[axis]).abs() < 3e-3);
            }

            cpu_v.clear();
            cpu_i.clear();
            gpu_out.clear();
            build_wither_skeleton_mesh_ex(pos, &anim, variant.death_time, &mut cpu_v, &mut cpu_i);
            append_wither_skeleton_box_instances(
                pos, &anim, variant.death_time, None, [0.0; 4], 15, 15, 0, &mut gpu_out,
            );
            assert_eq!(gpu_out.len() * 24, cpu_v.len());
            let (cmin, cmax) = mesh_bounds(&cpu_v);
            let (gmin, gmax) = eval_gpu_bounds(&gpu_out);
            for axis in 0..3 {
                assert!((cmin[axis] - gmin[axis]).abs() < 3e-3 && (cmax[axis] - gmax[axis]).abs() < 3e-3);
            }

            cpu_v.clear();
            cpu_i.clear();
            gpu_out.clear();
            build_sheep_wool_layer_mesh_ex(
                pos,
                &anim,
                [0.9, 0.4, 0.2],
                variant.is_baby,
                variant.death_time,
                variant.sheep_head_y_drop,
                &mut cpu_v,
                &mut cpu_i,
            );
            append_sheep_wool_box_instances(
                pos,
                &anim,
                [0.9, 0.4, 0.2],
                variant.is_baby,
                variant.death_time,
                variant.sheep_head_y_drop,
                None,
                [0.0; 4],
                15,
                15,
                0,
                &mut gpu_out,
            );
            assert_eq!(gpu_out.len() * 24, cpu_v.len());
            let (cmin, cmax) = mesh_bounds(&cpu_v);
            let (gmin, gmax) = eval_gpu_bounds(&gpu_out);
            for axis in 0..3 {
                assert!((cmin[axis] - gmin[axis]).abs() < 3e-3 && (cmax[axis] - gmax[axis]).abs() < 3e-3);
            }
            total_checks += 4;
        }
        eprintln!("FUZZ_7A6_PASS: {total_checks} randomized mob/variant GPU-vs-CPU parity checks passed (0 errors)");
    }

    #[test]
    fn undead_biped_split_cache_matches_full_gpu_boxes_exactly() {
        let cases = [
            (MOB_ID_ZOMBIE, false, false, false, 0.0f32, 0.0f32),
            (MOB_ID_ZOMBIE, true, false, false, 0.35, 0.7),
            (MOB_ID_ZOMBIE, false, true, false, 0.5, 0.0),
            (MOB_ID_PIG_ZOMBIE, false, false, false, 0.0, 0.4),
            (MOB_ID_SKELETON, false, false, false, 0.0, 0.25),
            (MOB_ID_SKELETON, false, false, true, 0.0, 0.6),
        ];
        for (idx, &(mob_type, is_baby, sneaking, aimed_bow, swing, limb_amt)) in cases.iter().enumerate() {
            let anim = PlayerAnimState {
                body_yaw_deg: 37.5 * (idx as f32),
                head_yaw_deg: 52.0 * (idx as f32),
                head_pitch_deg: -14.0 + 7.0 * (idx as f32),
                limb_swing: 3.1 * (idx as f32 + 1.0),
                limb_swing_amount: limb_amt,
                age_in_ticks: 41.25 + 13.7 * (idx as f32),
                swing_progress: swing,
                is_sneaking: sneaking,
                aimed_bow,
                ..PlayerAnimState::default()
            };
            let variant = MobVariantVisual {
                is_baby,
                ..MobVariantVisual::default()
            };
            let pos = [12.3, 66.0, -7.4];
            let mut full = Vec::new();
            assert!(append_mob_box_instances(
                mob_type, pos, &anim, &variant, None, [0.0; 4], 9, 14, 7, &mut full
            ));
            let mut split = Vec::new();
            let arms = append_undead_biped_static_and_arm_pose(
                mob_type, pos, &anim, &variant, None, [0.0; 4], 9, 14, 7, &mut split,
            )
            .expect("undead arm pose");
            arms.append_dynamic_arms(anim.age_in_ticks, &mut split);
            assert_eq!(full.len(), 7);
            assert_eq!(split.len(), 7);
            // full order: [head, headwear, body, r_arm, l_arm, r_leg, l_leg]
            // split order: [head, headwear, body, r_leg, l_leg, r_arm, l_arm]
            let map = [0usize, 1, 2, 5, 6, 3, 4];
            for (fi, &si) in map.iter().enumerate() {
                let a = full[fi];
                let b = split[si];
                assert_eq!(a.uv_pos_size, b.uv_pos_size, "case {idx} part {fi} uv");
                assert_eq!(a.meta_packed, b.meta_packed, "case {idx} part {fi} meta");
                assert_eq!(a.color_rgba8, b.color_rgba8, "case {idx} part {fi} color");
                assert_eq!(a.overlay_rgba8, b.overlay_rgba8, "case {idx} part {fi} overlay");
                for k in 0..4 {
                    assert!((a.row0[k] - b.row0[k]).abs() < 1e-5, "case {idx} part {fi} row0[{k}]");
                    assert!((a.row1[k] - b.row1[k]).abs() < 1e-5, "case {idx} part {fi} row1[{k}]");
                    assert!((a.row2[k] - b.row2[k]).abs() < 1e-5, "case {idx} part {fi} row2[{k}]");
                }
            }
        }
    }
}
