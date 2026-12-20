//! Exact Minecraft 1.8.9 Mob Variant Render Layers & Animated TileEntity Models.
//!
//! All geometry, inflation deltas, UV coordinates, pivots, animations, and transforms follow
//! the decompiled vanilla Minecraft 1.8.9 client directly:
//! - [`build_spider_eyes_mesh`]: `net.minecraft.client.renderer.entity.layers.LayerSpiderEyes`
//! - [`build_enderman_eyes_mesh`]: `net.minecraft.client.renderer.entity.layers.LayerEndermanEyes`
//! - [`build_enderman_held_block_mesh`]: `net.minecraft.client.renderer.entity.layers.LayerHeldBlock`
//! - [`build_pig_saddle_mesh`]: `net.minecraft.client.renderer.entity.layers.LayerSaddle`
//! - [`build_mooshroom_mushrooms_mesh`]: `net.minecraft.client.renderer.entity.layers.LayerMooshroomMushroom`
//! - [`build_iron_golem_flower_mesh`]: `net.minecraft.client.renderer.entity.layers.LayerIronGolemFlower`
//! - [`build_stuck_arrow_mesh`]: `net.minecraft.client.renderer.entity.layers.LayerArrow`
//! - [`build_spawner_mini_mob_mesh`]: `net.minecraft.client.renderer.tileentity.TileEntityMobSpawnerRenderer`
//! - [`build_moving_piston_mesh`]: `net.minecraft.client.renderer.tileentity.TileEntityPistonRenderer`

use crate::geometry::{append_quad, append_shaded_box};
use core::f32::consts::{FRAC_PI_2, PI};
use glam::{Mat4, Vec3};

use crate::armor_layers::build_stuck_arrows_mesh;
#[cfg(test)]
use crate::armor_layers::{
    STUCK_ARROW_INDEX_COUNT, STUCK_ARROW_VERTEX_COUNT, build_stuck_arrows_on_parts,
};
use crate::biped::{DEFAULT_COLOR, LIVING_ENTITY_Y_OFFSET, PlayerAnimState, wrap_degrees};
use crate::box_mesh::{
    BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex, MODEL_SCALE, ModelBoxPart,
};
use crate::held_item_3d::HeldBlockFaceUvs;
use crate::mobs::{MOB_TEX_HEIGHT_32, MOB_TEX_WIDTH, MobTextureKey, build_mob_mesh};

// ============================================================================
// Constants & Texture Paths
// ============================================================================

/// Resource path for Spider & Cave Spider glowing eyes (`LayerSpiderEyes.SPIDER_EYES`).
pub const SPIDER_EYES_TEXTURE: &str = "textures/entity/spider_eyes.png";

/// Resource path for Enderman glowing eyes (`LayerEndermanEyes.RES_ENDERMAN_EYES`).
pub const ENDERMAN_EYES_TEXTURE: &str = "textures/entity/enderman/enderman_eyes.png";

/// Resource path for Pig saddle shell (`LayerSaddle.TEXTURE`).
pub const PIG_SADDLE_TEXTURE: &str = "textures/entity/pig/pig_saddle.png";

/// Resource path for Mooshroom red mushroom block sprite (`Blocks.red_mushroom`).
pub const RED_MUSHROOM_TEXTURE: &str = "textures/blocks/mushroom_red.png";

/// Resource path for Iron Golem poppy flower sprite (`Blocks.red_flower`).
pub const POPPY_FLOWER_TEXTURE: &str = "textures/blocks/flower_rose.png";

/// Resource path for normal piston head front face (`piston_top_normal`).
pub const PISTON_HEAD_NORMAL_TEXTURE: &str = "textures/blocks/piston_top_normal.png";

/// Resource path for sticky piston head front face (`piston_top_sticky`).
pub const PISTON_HEAD_STICKY_TEXTURE: &str = "textures/blocks/piston_top_sticky.png";

/// Render scale of a regular Spider (`RenderSpider`).
pub const SPIDER_RENDER_SCALE: f32 = 1.0;

/// Render scale of a Cave Spider (`RenderCaveSpider.preRenderCallback`: `0.7F`).
pub const CAVE_SPIDER_RENDER_SCALE: f32 = 0.7;

/// Slight head inflation in model pixels (`0.05` px = `0.003125` blocks) so `LayerSpiderEyes`
/// renders cleanly over `ModelSpider` head without Z-fighting.
pub const SPIDER_EYES_INFLATE: f32 = 0.05;

/// Fullbright emissive vertex color for `LayerSpiderEyes` (`GlStateManager.color(1, 1, 1, 1)`).
pub const SPIDER_EYES_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Slight head inflation in model pixels (`0.05` px = `0.003125` blocks) so `LayerEndermanEyes`
/// renders cleanly over `ModelEnderman` head without Z-fighting.
pub const ENDERMAN_EYES_INFLATE: f32 = 0.05;

/// Fullbright pure white emissive vertex color for `LayerEndermanEyes` (`LayerEndermanEyes.java:29`:
/// `GlStateManager.color(1.0F, 1.0F, 1.0F, 1.0F)` — `enderman_eyes.png` already carries its purple pigment).
pub const ENDERMAN_EYES_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Enderman held block scale (`LayerHeldBlock.doRenderLayer`: `float f = 0.5F`).
pub const ENDERMAN_HELD_BLOCK_SCALE: f32 = 0.5;

/// Pig saddle model inflation in model pixels (`LayerSaddle`: `new ModelPig(0.5F)`).
pub const PIG_SADDLE_INFLATE: f32 = 0.5;

/// Number of vertices emitted for `build_spider_eyes_mesh` (`1` cuboid = `24`).
pub const SPIDER_EYES_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;
/// Number of indices emitted for `build_spider_eyes_mesh` (`1` cuboid = `36`).
pub const SPIDER_EYES_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Number of vertices emitted for `build_enderman_eyes_mesh` (`1` cuboid = `24`).
pub const ENDERMAN_EYES_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;
/// Number of indices emitted for `build_enderman_eyes_mesh` (`1` cuboid = `36`).
pub const ENDERMAN_EYES_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Number of vertices emitted for `build_enderman_held_block_mesh` (`1` cube = `24`).
pub const ENDERMAN_HELD_BLOCK_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;
/// Number of indices emitted for `build_enderman_held_block_mesh` (`1` cube = `36`).
pub const ENDERMAN_HELD_BLOCK_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Number of vertices emitted for `build_pig_saddle_mesh` (`7` cuboids = `168`).
pub const PIG_SADDLE_VERTEX_COUNT: usize = 7 * BOX_VERTEX_COUNT;
/// Number of indices emitted for `build_pig_saddle_mesh` (`7` cuboids = `252`).
pub const PIG_SADDLE_INDEX_COUNT: usize = 7 * BOX_INDEX_COUNT;

/// Vertices emitted for a single double-sided crossed plant (`2` diagonal planes × `2` sides × `4`).
pub const CROSSED_PLANT_VERTEX_COUNT: usize = 16;
/// Indices emitted for a single double-sided crossed plant (`4` quads × `6`).
pub const CROSSED_PLANT_INDEX_COUNT: usize = 24;

/// Number of vertices emitted for `build_mooshroom_mushrooms_mesh` (`3` crossed mushrooms = `48`).
pub const MOOSHROOM_MUSHROOMS_VERTEX_COUNT: usize = 3 * CROSSED_PLANT_VERTEX_COUNT;
/// Number of indices emitted for `build_mooshroom_mushrooms_mesh` (`3` crossed mushrooms = `72`).
pub const MOOSHROOM_MUSHROOMS_INDEX_COUNT: usize = 3 * CROSSED_PLANT_INDEX_COUNT;

/// Number of vertices emitted for `build_iron_golem_flower_mesh` (`1` crossed poppy = `16`).
pub const IRON_GOLEM_FLOWER_VERTEX_COUNT: usize = CROSSED_PLANT_VERTEX_COUNT;
/// Number of indices emitted for `build_iron_golem_flower_mesh` (`1` crossed poppy = `24`).
pub const IRON_GOLEM_FLOWER_INDEX_COUNT: usize = CROSSED_PLANT_INDEX_COUNT;

/// Miniature preview mob scale inside a Mob Spawner (`TileEntityMobSpawnerRenderer.renderMob`: `0.4375F = 7/16`).
pub const SPAWNER_MINI_MOB_SCALE: f32 = 0.4375;

/// Vertical pivot translation inside `TileEntityMobSpawnerRenderer.renderMob` (`0.4F`).
pub const SPAWNER_MOB_Y_OFFSET: f32 = 0.4;

/// Forward X-axis tilt in degrees inside `TileEntityMobSpawnerRenderer.renderMob` (`-30.0F`).
pub const SPAWNER_MOB_TILT_X_DEG: f32 = -30.0;

/// Spin angle multiplier in degrees per `MobSpawnerBaseLogic.mobRotation` unit (`10.0F`).
pub const SPAWNER_MOB_ROTATION_MULTIPLIER: f32 = 10.0;

/// Vertices emitted for a sliding full pushed block (`1` cuboid = `24`).
pub const MOVING_PISTON_BLOCK_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;
/// Indices emitted for a sliding full pushed block (`1` cuboid = `36`).
pub const MOVING_PISTON_BLOCK_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Vertices emitted for a sliding piston head (`2` cuboids: plate + shaft = `48`).
pub const MOVING_PISTON_HEAD_VERTEX_COUNT: usize = 2 * BOX_VERTEX_COUNT;
/// Indices emitted for a sliding piston head (`2` cuboids: plate + shaft = `72`).
pub const MOVING_PISTON_HEAD_INDEX_COUNT: usize = 2 * BOX_INDEX_COUNT;

/// Exact vanilla `assets/minecraft/models/block/cross.json` half-span along X and Z:
/// `[0.8..15.2] / 16` rotated 45° with `rescale: true` spans `[0.05..0.95]` on both X and Z.
const CROSS_MIN: f32 = 0.05;
const CROSS_MAX: f32 = 0.95;

// ============================================================================
// Shared Types (Face, MovingPistonPart)
// ============================================================================

/// Cardinal block facing matching vanilla Minecraft 1.8.9 `EnumFacing` and `valkyria_core::Face`
/// ordering: `Down(0)`, `Up(1)`, `North(2)`, `South(3)`, `West(4)`, `East(5)`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Face {
    /// `-Y` (`[0, -1, 0]`).
    Down = 0,
    /// `+Y` (`[0, +1, 0]`).
    Up = 1,
    /// `-Z` (`[0, 0, -1]`).
    North = 2,
    /// `+Z` (`[0, 0, +1]`).
    South = 3,
    /// `-X` (`[-1, 0, 0]`).
    West = 4,
    /// `+X` (`[+1, 0, 0]`).
    East = 5,
}

impl Face {
    /// All 6 cardinal faces in vanilla `EnumFacing` index order.
    pub const ALL: [Face; 6] = [
        Self::Down,
        Self::Up,
        Self::North,
        Self::South,
        Self::West,
        Self::East,
    ];

    /// Converts a vanilla `EnumFacing` / piston metadata index (`0..=5`) into a [`Face`].
    #[inline]
    #[must_use]
    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(Self::Down),
            1 => Some(Self::Up),
            2 => Some(Self::North),
            3 => Some(Self::South),
            4 => Some(Self::West),
            5 => Some(Self::East),
            _ => None,
        }
    }

    /// Integer unit normal vector `[nx, ny, nz]` (`EnumFacing.getFrontOffset{X,Y,Z}`).
    #[inline]
    #[must_use]
    pub const fn normal_i32(self) -> [i32; 3] {
        match self {
            Self::Down => [0, -1, 0],
            Self::Up => [0, 1, 0],
            Self::North => [0, 0, -1],
            Self::South => [0, 0, 1],
            Self::West => [-1, 0, 0],
            Self::East => [1, 0, 0],
        }
    }

    /// Floating-point unit normal vector `[nx, ny, nz]`.
    #[inline]
    #[must_use]
    pub const fn normal(self) -> [f32; 3] {
        match self {
            Self::Down => [0.0, -1.0, 0.0],
            Self::Up => [0.0, 1.0, 0.0],
            Self::North => [0.0, 0.0, -1.0],
            Self::South => [0.0, 0.0, 1.0],
            Self::West => [-1.0, 0.0, 0.0],
            Self::East => [1.0, 0.0, 0.0],
        }
    }

    /// Returns the opposite cardinal face (`EnumFacing.getOpposite`).
    #[inline]
    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::North => Self::South,
            Self::South => Self::North,
            Self::West => Self::East,
            Self::East => Self::West,
        }
    }
}

/// Geometry variant rendered by [`build_moving_piston_mesh`] (`TileEntityPistonRenderer.java`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MovingPistonPart {
    /// A full `1×1×1` block being pushed or pulled by a piston (`24` vertices, `36` indices).
    PushedBlock,
    /// A sliding piston head (`16×16×4` px front plate + `4×4×{12,16}` px arm shaft; `48` vertices,
    /// `72` indices). Automatically uses the short `12` px arm when
    /// `(extending && progress < 0.5) || (!extending && progress >= 0.5)` matching vanilla 1.8.9.
    PistonHead {
        /// Whether this is a sticky piston head (`piston_top_sticky.png`) vs normal (`piston_top_normal.png`).
        sticky: bool,
    },
    /// Stationary 12px recessed extended piston body (`block/piston_extended.json`) rendered at
    /// `block_pos` while a piston head retracts back into its cavity (`TileEntityPistonRenderer`).
    ExtendedBase,
}

/// Returns the vanilla 1.8.9 front-plate texture path for a normal or sticky piston head.
#[cfg(test)]
#[inline]
#[must_use]
const fn piston_head_front_texture(sticky: bool) -> &'static str {
    if sticky {
        PISTON_HEAD_STICKY_TEXTURE
    } else {
        PISTON_HEAD_NORMAL_TEXTURE
    }
}

// ============================================================================
// Internal Shared Helpers
// ============================================================================

/// Standard `RendererLivingEntity.doRender` world transform converting Y-down model pixels into
/// Y-up world coordinates at `world_pos` with feet (`y = 24` px) resting at `world_pos[1]`,
/// including optional `death_time` tip-over up to `max_death_deg` (`90°` default, `180°` for
/// arthropods: Spider, CaveSpider, Silverfish, Endermite).
#[inline]
fn mob_world_transform_death_max(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    render_scale: f32,
    death_time: f32,
    max_death_deg: f32,
) -> Mat4 {
    let death_deg = crate::mobs::death_tip_angle_max_deg(death_time, max_death_deg);
    if death_deg <= 0.0 {
        let (s, c) = crate::box_mesh::fast_sin_cos_f32((180.0 - anim.body_yaw_deg).to_radians());
        return Mat4::from_cols(
            glam::Vec4::new(-render_scale * c, 0.0, render_scale * s, 0.0),
            glam::Vec4::new(0.0, -render_scale, 0.0, 0.0),
            glam::Vec4::new(render_scale * s, 0.0, render_scale * c, 0.0),
            glam::Vec4::new(
                world_pos[0],
                world_pos[1] - render_scale * LIVING_ENTITY_Y_OFFSET,
                world_pos[2],
                1.0,
            ),
        );
    }
    let mut m = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians());
    m *= crate::box_mesh::fast_rot_z(death_deg.to_radians());
    m * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_scale(Vec3::splat(render_scale))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0))
}

/// Standard `RendererLivingEntity.doRender` world transform converting Y-down model pixels into
/// Y-up world coordinates at `world_pos` with feet (`y = 24` px) resting at `world_pos[1]`,
/// including optional `death_time` 90° sideways tip-over (`RendererLivingEntity.rotateCorpse`).
#[inline]
fn mob_world_transform_death(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    render_scale: f32,
    death_time: f32,
) -> Mat4 {
    mob_world_transform_death_max(world_pos, anim, render_scale, death_time, 90.0)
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
fn iron_golem_triangle_wave(phase: f32, period: f32) -> f32 {
    let wrapped = phase.rem_euclid(period);
    ((wrapped - period * 0.5).abs() - period * 0.25) / (period * 0.25)
}

/// Appends a single vanilla 1.8.9 `assets/minecraft/models/block/cross.json` double-sided
/// crossed plant (2 diagonal planes × 2 sides = 4 quads = 16 vertices, 24 indices) in `[0..1]^3`
/// transformed by `world_mat`.
fn append_crossed_plant(
    world_mat: Mat4,
    uv: [f32; 4],
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let [u0, v0, u1, v1] = uv;

    vertices.reserve(CROSSED_PLANT_VERTEX_COUNT);
    indices.reserve(CROSSED_PLANT_INDEX_COUNT);

    // Diagonal plane A: (0.05, y, 0.05) -> (0.95, y, 0.95)
    let a0 = Vec3::new(CROSS_MIN, 1.0, CROSS_MIN);
    let a1 = Vec3::new(CROSS_MIN, 0.0, CROSS_MIN);
    let a2 = Vec3::new(CROSS_MAX, 0.0, CROSS_MAX);
    let a3 = Vec3::new(CROSS_MAX, 1.0, CROSS_MAX);

    append_quad(
        world_mat,
        a0,
        a1,
        a2,
        a3,
        [u0, v0],
        [u0, v1],
        [u1, v1],
        [u1, v0],
        color,
        vertices,
        indices,
    );
    append_quad(
        world_mat,
        a3,
        a2,
        a1,
        a0,
        [u1, v0],
        [u1, v1],
        [u0, v1],
        [u0, v0],
        color,
        vertices,
        indices,
    );

    // Diagonal plane B: (0.05, y, 0.95) -> (0.95, y, 0.05)
    let b0 = Vec3::new(CROSS_MIN, 1.0, CROSS_MAX);
    let b1 = Vec3::new(CROSS_MIN, 0.0, CROSS_MAX);
    let b2 = Vec3::new(CROSS_MAX, 0.0, CROSS_MIN);
    let b3 = Vec3::new(CROSS_MAX, 1.0, CROSS_MIN);

    append_quad(
        world_mat,
        b0,
        b1,
        b2,
        b3,
        [u0, v0],
        [u0, v1],
        [u1, v1],
        [u1, v0],
        color,
        vertices,
        indices,
    );
    append_quad(
        world_mat,
        b3,
        b2,
        b1,
        b0,
        [u1, v0],
        [u1, v1],
        [u0, v1],
        [u0, v0],
        color,
        vertices,
        indices,
    );
}

// ============================================================================
// 1. Spider Glowing Eyes (LayerSpiderEyes.java)
// ============================================================================

/// Builds and appends the glowing fullbright Spider / Cave Spider eyes overlay slightly inflated
/// over `ModelSpider`'s head (`net.minecraft.client.renderer.entity.layers.LayerSpiderEyes`).
///
/// - Uses exact `ModelSpider` head dimensions (`8×8×8`, origin `[-4, -4, -8]`, pivot `[0, 15, -3]`,
///   UV `(32, 4)` on `64×32` `textures/entity/spider_eyes.png`) inflated by [`SPIDER_EYES_INFLATE`]
///   (`+0.05` model pixels) to prevent Z-fighting.
/// - Applies `0.7×` render scale when `is_cave_spider` is `true` (`RenderCaveSpider`) and `1.0×`
///   otherwise (`RenderSpider`).
/// - Emits fullbright [`SPIDER_EYES_COLOR`] (`[1.0, 1.0, 1.0, 1.0]`, unaffected by `hurt_flash`).
/// - Appends `24` vertices and `36` indices.
/// Builds and appends Spider / Cave Spider eyes with optional `death_time` 90° tip-over.
pub fn build_spider_eyes_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_cave_spider: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let render_scale = if is_cave_spider {
        CAVE_SPIDER_RENDER_SCALE
    } else {
        SPIDER_RENDER_SCALE
    };

    let mut head = box64x32(
        32,
        4,
        [-4.0, -4.0, -8.0],
        [8, 8, 8],
        SPIDER_EYES_INFLATE,
        [0.0, 15.0, -3.0],
    );
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let base = mob_world_transform_death_max(world_pos, anim, render_scale, death_time, 180.0);
    head.append_mesh(base, MODEL_SCALE, SPIDER_EYES_COLOR, vertices, indices);
}

#[cfg(test)]
fn build_spider_eyes_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_cave_spider: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_spider_eyes_mesh_ex(world_pos, anim, is_cave_spider, 0.0, vertices, indices);
}

// ============================================================================
// 2. Enderman Glowing Purple Eyes (LayerEndermanEyes.java)
// ============================================================================

/// Builds and appends the glowing purple Enderman eyes overlay slightly inflated over
/// `ModelEnderman`'s head (`net.minecraft.client.renderer.entity.layers.LayerEndermanEyes`).
///
/// - Uses exact `ModelEnderman` head dimensions (`8×8×8`, origin `[-4, -8, -4]`, pivot `[0, -13, 0]`
///   or `[0, -18, 0]` when `is_screaming` is `true` matching `ModelEnderman.setRotationAngles`,
///   UV `(0, 0)` on `64×32` `textures/entity/enderman/enderman_eyes.png`) inflated by
///   [`ENDERMAN_EYES_INFLATE`] (`+0.05` model pixels) to prevent Z-fighting.
/// - Emits fullbright glowing purple [`ENDERMAN_EYES_COLOR`] (unaffected by `hurt_flash`).
/// - Appends `24` vertices and `36` indices.
/// Builds and appends glowing purple Enderman eyes with optional `death_time` 90° tip-over.
pub fn build_enderman_eyes_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_screaming: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    // ModelEnderman: y_off = -14.0, head.pivot.y = y_off + 1.0 = -13.0;
    // when attacking/screaming, head rises by -5.0 px to reveal the open jaw.
    let head_pivot_y = if is_screaming { -18.0 } else { -13.0 };

    let mut head = box64x32(
        0,
        0,
        [-4.0, -8.0, -4.0],
        [8, 8, 8],
        ENDERMAN_EYES_INFLATE,
        [0.0, head_pivot_y, 0.0],
    );
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let base = mob_world_transform_death(world_pos, anim, 1.0, death_time);
    head.append_mesh(base, MODEL_SCALE, ENDERMAN_EYES_COLOR, vertices, indices);
}

#[cfg(test)]
fn build_enderman_eyes_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_screaming: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_enderman_eyes_mesh_ex(world_pos, anim, is_screaming, 0.0, vertices, indices);
}

// ============================================================================
// 3. Enderman Held Block (LayerHeldBlock.java)
// ============================================================================

/// Builds and appends the `0.5`-scale 3D block cube held between an Enderman's outstretched arms
/// (`net.minecraft.client.renderer.entity.layers.LayerHeldBlock.doRenderLayer`).
///
/// Exact vanilla 1.8.9 matrix stack on top of `RendererLivingEntity` base:
/// 1. `translate(0.0, 0.6875, -0.75)`
/// 2. `rotate(20°, X)`
/// 3. `rotate(45°, Y)`
/// 4. `translate(0.25, 0.1875, 0.25)`
/// 5. `scale(-0.5, -0.5, 0.5)`
/// 6. `BlockModelRenderer.renderModelBrightness` `rotate(90°, Y)` over unit block `[0..1]^3`
///
/// Appends `24` vertices and `36` indices with vanilla directional face shading.
/// Builds and appends an Enderman's held block with optional `death_time` 90° tip-over.
pub fn build_enderman_held_block_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    face_uvs: &HeldBlockFaceUvs,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = mob_world_transform_death(world_pos, anim, 1.0, death_time);
    let f = ENDERMAN_HELD_BLOCK_SCALE;

    // LayerHeldBlock.java lines 24-30 + BlockModelRenderer.renderModelBrightness rotate(90, Y).
    let block_mat = base
        * Mat4::from_translation(Vec3::new(0.0, 0.6875, -0.75))
        * crate::box_mesh::fast_rot_x(20.0_f32.to_radians())
        * crate::box_mesh::fast_rot_y(45.0_f32.to_radians())
        * Mat4::from_translation(Vec3::new(0.25, 0.1875, 0.25))
        * Mat4::from_scale(Vec3::new(-f, -f, f))
        * crate::box_mesh::fast_rot_y(FRAC_PI_2);

    append_shaded_box(
        block_mat,
        Vec3::ZERO,
        Vec3::ONE,
        face_uvs,
        DEFAULT_COLOR,
        vertices,
        indices,
    );
}

#[cfg(test)]
fn build_enderman_held_block_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    face_uvs: &HeldBlockFaceUvs,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_enderman_held_block_mesh_ex(world_pos, anim, face_uvs, 0.0, vertices, indices);
}

// ============================================================================
// 4. Pig Saddle Layer (LayerSaddle.java)
// ============================================================================

/// Builds and appends the `+0.5` model-pixel inflated `ModelPig(0.5F)` saddle shell over `ModelPig`
/// (`net.minecraft.client.renderer.entity.layers.LayerSaddle`).
///
/// - Uses exact `ModelPig(0.5F)` geometry (`head`, `snout`, `body`, `leg1..leg4`) with
///   [`PIG_SADDLE_INFLATE`] (`+0.5` px = `+0.03125` blocks per face) and `64×32` UVs matching
///   `textures/entity/pig/pig_saddle.png`.
/// - Tracks head pitch/yaw and quadruped leg swing identically to `ModelPig`.
/// - Does not combine hurt-flash tint (`LayerSaddle.shouldCombineTextures() == false`).
/// - Appends `168` vertices (`7 × 24`) and `252` indices (`7 × 36`).
/// Builds and appends the pig saddle overlay with optional `death_time` 90° tip-over.
pub fn build_pig_saddle_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    death_time: f32,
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
    let inflate = PIG_SADDLE_INFLATE;

    let mut head = box64x32(0, 0, [-4.0, -4.0, -8.0], [8, 8, 8], inflate, [0.0, 12.0, -6.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let mut snout = box64x32(16, 16, [-2.0, 0.0, -9.0], [4, 3, 1], inflate, [0.0, 12.0, -6.0]);
    snout.rotate_x = head_rx;
    snout.rotate_y = head_ry;

    let mut body = box64x32(
        28,
        8,
        [-5.0, -10.0, -7.0],
        [10, 16, 8],
        inflate,
        [0.0, 11.0, 2.0],
    );
    body.rotate_x = FRAC_PI_2;

    let mut leg1 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], inflate, [-3.0, 18.0, 7.0]);
    let mut leg2 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], inflate, [3.0, 18.0, 7.0]);
    let mut leg3 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], inflate, [-3.0, 18.0, -5.0]);
    let mut leg4 = box64x32(0, 16, [-2.0, 0.0, -2.0], [4, 6, 4], inflate, [3.0, 18.0, -5.0]);
    leg1.rotate_x = leg_a;
    leg2.rotate_x = leg_b;
    leg3.rotate_x = leg_b;
    leg4.rotate_x = leg_a;

    let base = mob_world_transform_death(world_pos, anim, 1.0, death_time);
    vertices.reserve(PIG_SADDLE_VERTEX_COUNT);
    indices.reserve(PIG_SADDLE_INDEX_COUNT);

    for part in [head, snout, body, leg1, leg2, leg3, leg4] {
        part.append_mesh(base, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    }
}

#[cfg(test)]
fn build_pig_saddle_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_pig_saddle_mesh_ex(world_pos, anim, 0.0, vertices, indices);
}

// ============================================================================
// 5. Mooshroom Back & Head Red Mushrooms (LayerMooshroomMushroom.java)
// ============================================================================

/// Builds and appends the 3 crossed red mushrooms mounted on an adult Mooshroom's back and head
/// (`net.minecraft.client.renderer.entity.layers.LayerMooshroomMushroom.doRenderLayer`).
///
/// - When `is_baby` is `true`, emits nothing (matching `!entity.isChild()` in vanilla 1.8.9).
/// - Mushroom 1 (rear back): `S(1, -1, 1) * T(0.2, 0.35, 0.5) * R_y(42°) * T(-0.5, -0.5, 0.5) * R_y(90°)`.
/// - Mushroom 2 (mid back): chained from Mushroom 1's frame by `T(0.1, 0.0, -0.6) * R_y(42°) * T(-0.5, -0.5, 0.5) * R_y(90°)`.
/// - Mushroom 3 (head): attached via `ModelCow.head.postRender(0.0625)` then `S(1, -1, 1) * T(0.0, 0.7, -0.2) * R_y(12°) * T(-0.5, -0.5, 0.5) * R_y(90°)`.
/// - `mushroom_uv`: atlas UV rect `[u0, v0, u1, v1]` for `Blocks.red_mushroom` (`[0, 0, 1, 1]` for standalone texture).
/// - Appends `48` vertices (`3 × 16`) and `72` indices (`3 × 24`) for adults, or `0` for babies.
/// Builds and appends adult Mooshroom mushrooms with optional `death_time` 90° tip-over.
pub fn build_mooshroom_mushrooms_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_baby: bool,
    mushroom_uv: [f32; 4],
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    if is_baby {
        return;
    }

    let base = mob_world_transform_death(world_pos, anim, 1.0, death_time);
    let block_center = Mat4::from_translation(Vec3::new(-0.5, -0.5, 0.5))
        * crate::box_mesh::fast_rot_y(FRAC_PI_2);

    // LayerMooshroomMushroom.java lines 26-41: back mushrooms #1 and #2.
    let back_frame = base
        * Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0))
        * Mat4::from_translation(Vec3::new(0.2, 0.35, 0.5))
        * crate::box_mesh::fast_rot_y(42.0_f32.to_radians());

    let mushroom_1_mat = back_frame * block_center;
    let mushroom_2_mat = back_frame
        * Mat4::from_translation(Vec3::new(0.1, 0.0, -0.6))
        * crate::box_mesh::fast_rot_y(42.0_f32.to_radians())
        * block_center;

    // LayerMooshroomMushroom.java lines 43-50: head mushroom #3 following ModelCow.head.postRender.
    let (head_rx, head_ry) = head_angles_rad(anim);
    let mut head = box64x32(0, 0, [-4.0, -4.0, -6.0], [8, 8, 6], 0.0, [0.0, 4.0, -8.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let mushroom_3_mat = base
        * head.local_transform(MODEL_SCALE)
        * Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0))
        * Mat4::from_translation(Vec3::new(0.0, 0.7, -0.2))
        * crate::box_mesh::fast_rot_y(12.0_f32.to_radians())
        * block_center;

    vertices.reserve(MOOSHROOM_MUSHROOMS_VERTEX_COUNT);
    indices.reserve(MOOSHROOM_MUSHROOMS_INDEX_COUNT);

    append_crossed_plant(mushroom_1_mat, mushroom_uv, DEFAULT_COLOR, vertices, indices);
    append_crossed_plant(mushroom_2_mat, mushroom_uv, DEFAULT_COLOR, vertices, indices);
    append_crossed_plant(mushroom_3_mat, mushroom_uv, DEFAULT_COLOR, vertices, indices);
}

#[cfg(test)]
fn build_mooshroom_mushrooms_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_baby: bool,
    mushroom_uv: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_mooshroom_mushrooms_mesh_ex(world_pos, anim, is_baby, mushroom_uv, 0.0, vertices, indices);
}

// ============================================================================
// 6. Iron Golem Offered Poppy Flower (LayerIronGolemFlower.java)
// ============================================================================

/// Computes the exact vanilla 1.8.9 `ModelIronGolem.ironGolemRightArm.rotateAngleX` in radians
/// while offering a poppy (`hold_rose_tick > 0`):
/// `-0.8 + 0.025 * triangle_wave(hold_rose_tick, 70.0)`.
#[inline]
#[must_use]
pub fn iron_golem_flower_right_arm_rx(hold_rose_tick: f32) -> f32 {
    -0.8 + 0.025 * iron_golem_triangle_wave(hold_rose_tick, 70.0)
}

/// Builds and appends the poppy flower (`Blocks.red_flower`) held in an Iron Golem's raised right
/// arm (`net.minecraft.client.renderer.entity.layers.LayerIronGolemFlower.doRenderLayer`).
///
/// - When `hold_rose_tick <= 0.0`, emits nothing (`entity.getHoldRoseTick() != 0` in vanilla).
/// - Uses exact vanilla 1.8.9 transforms:
///   1. `rotate(5° + 180° * right_arm_rx / PI, X)`
///   2. `rotate(90°, X)`
///   3. `translate(-0.9375, -0.625, -0.9375)`
///   4. `scale(0.5, -0.5, 0.5)`
///   5. `renderBlockBrightness` `rotate(90°, Y)` over `cross.json` poppy
/// - `poppy_uv`: atlas UV rect `[u0, v0, u1, v1]` for `Blocks.red_flower` (`[0, 0, 1, 1]` for standalone texture).
/// - Appends `16` vertices and `24` indices when `hold_rose_tick > 0.0`, or `0` otherwise.
/// Builds and appends Iron Golem's offered poppy flower with optional `death_time` 90° tip-over.
pub fn build_iron_golem_flower_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    hold_rose_tick: f32,
    poppy_uv: [f32; 4],
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    if hold_rose_tick <= 0.0 {
        return;
    }

    let mut root = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians());
    let death_deg = crate::mobs::player::death_tip_angle_deg(death_time);
    if death_deg > 0.0 {
        root *= crate::box_mesh::fast_rot_z(death_deg.to_radians());
    }
    let sway_deg = crate::extra_mobs::iron_golem_walk_sway_deg(anim);
    if sway_deg != 0.0 {
        root *= crate::box_mesh::fast_rot_z(sway_deg.to_radians());
    }
    let base = root
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0));
    let right_arm_rx = iron_golem_flower_right_arm_rx(hold_rose_tick);

    // LayerIronGolemFlower.java lines 26-34 + BlockModelRenderer.renderModelBrightness rotate(90, Y).
    let angle_deg = 5.0 + 180.0 * right_arm_rx / PI;
    let flower_mat = base
        * crate::box_mesh::fast_rot_x(angle_deg.to_radians() + FRAC_PI_2)
        * Mat4::from_translation(Vec3::new(-0.9375, -0.625, -0.9375))
        * Mat4::from_scale(Vec3::new(0.5, -0.5, 0.5))
        * crate::box_mesh::fast_rot_y(FRAC_PI_2);

    append_crossed_plant(flower_mat, poppy_uv, DEFAULT_COLOR, vertices, indices);
}

#[cfg(test)]
fn build_iron_golem_flower_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    hold_rose_tick: f32,
    poppy_uv: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_iron_golem_flower_mesh_ex(
        world_pos,
        anim,
        hold_rose_tick,
        poppy_uv,
        0.0,
        vertices,
        indices,
    );
}

// ============================================================================
// 7. Stuck Arrows Embedded in Player / Living Entity (LayerArrow.java)
// ============================================================================

/// Builds and appends `arrow_count` deterministic stuck arrows embedded in a player / biped body
/// (`net.minecraft.client.renderer.entity.layers.LayerArrow.doRenderLayer`).
///
/// Uses the exact 48-bit `java.util.Random(entity_id)` LCG over `ModelBiped`'s 7-part `boxList`
/// so every arrow stays locked to its body part as the entity walks, sneaks, swings, or aims.
/// Emits `arrow_count * 24` vertices and `arrow_count * 36` indices (using `32×32` `arrow.png` UVs)
/// and returns the number of arrows emitted.
pub fn build_stuck_arrow_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    entity_id: i32,
    arrow_count: u32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> usize {
    build_stuck_arrows_mesh(world_pos, anim, entity_id, arrow_count, vertices, indices)
}

/// Builds and appends `arrow_count` deterministic stuck arrows embedded in any arbitrary living
/// entity's posed [`ModelBoxPart`] list (matching `LayerArrow.doRenderLayer` for non-biped mobs).
///
/// Emits `arrow_count *` [`STUCK_ARROW_VERTEX_COUNT`] vertices and `arrow_count *`
/// [`STUCK_ARROW_INDEX_COUNT`] indices, returning the number of arrows emitted.
#[cfg(test)]
fn build_stuck_arrow_mesh_on_parts(
    entity_base_transform: Mat4,
    parts: &[ModelBoxPart],
    entity_id: i32,
    arrow_count: u32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> usize {
    let emitted = build_stuck_arrows_on_parts(
        entity_base_transform,
        parts,
        entity_id,
        arrow_count,
        vertices,
        indices,
    );
    debug_assert!(emitted == 0 || vertices.len() >= emitted * STUCK_ARROW_VERTEX_COUNT);
    debug_assert!(emitted == 0 || indices.len() >= emitted * STUCK_ARROW_INDEX_COUNT);
    emitted
}

// ============================================================================
// 8. Mob Spawner Spinning Miniature Preview Mob (TileEntityMobSpawnerRenderer.java)
// ============================================================================

/// Computes the exact vanilla 1.8.9 `TileEntityMobSpawnerRenderer.renderMob` Y-axis spin angle
/// in degrees from `(prev_mob_rotation, mob_rotation, partial_ticks)`:
/// `(prev + (cur - prev) * partial_ticks) * 10.0`.
#[cfg(test)]
#[inline]
#[must_use]
fn spawner_mob_spin_deg(
    prev_mob_rotation: f32,
    mob_rotation: f32,
    partial_ticks: f32,
) -> f32 {
    let pt = partial_ticks.clamp(0.0, 1.0);
    (prev_mob_rotation + (mob_rotation - prev_mob_rotation) * pt) * SPAWNER_MOB_ROTATION_MULTIPLIER
}

/// Builds and appends the spinning `0.4375`-scale miniature preview mob rendered inside a
/// Minecraft 1.8.9 Mob Spawner cage (block ID `52`,
/// `net.minecraft.client.renderer.tileentity.TileEntityMobSpawnerRenderer.renderMob`).
///
/// Exact vanilla 1.8.9 transform stack at `block_pos`:
/// 1. `translate(block_pos.x + 0.5, block_pos.y, block_pos.z + 0.5)`
/// 2. `translate(0.0, 0.4, 0.0)`
/// 3. `rotate(mob_rotation * 10.0°, Y)`
/// 4. `rotate(-30.0°, X)`
/// 5. `translate(0.0, -0.4, 0.0)`
/// 6. `scale(0.4375, 0.4375, 0.4375)`
///
/// - `mob_type`: vanilla 1.8.9 `EntityList` mob ID (e.g. `MOB_ID_ZOMBIE`, `MOB_ID_SKELETON`,
///   `MOB_ID_SPIDER`, `MOB_ID_BLAZE`, `MOB_ID_PIG`, etc.).
/// - `mob_rotation`: interpolated `MobSpawnerBaseLogic.mobRotation` value (multiplied by `10.0°`
///   matching vanilla `TileEntityMobSpawnerRenderer.renderMob`).
/// - `age_in_ticks`: optional idle animation tick counter (e.g. for spinning Blaze rods or wings).
///
/// Returns the [`MobTextureKey`] to bind when rendering the miniature mob.
pub fn build_spawner_mini_mob_mesh(
    block_pos: [f32; 3],
    mob_type: u8,
    mob_rotation: f32,
    age_in_ticks: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> MobTextureKey {
    let start_vert = vertices.len();
    let anim = PlayerAnimState {
        age_in_ticks,
        ..Default::default()
    };

    let tex_key = build_mob_mesh(mob_type, [0.0, 0.0, 0.0], &anim, vertices, indices);

    // TileEntityMobSpawnerRenderer.java lines 14-31: uniform `0.4375×` spawner scale.
    // Note: `build_mob_mesh(59)` already applies `RenderCaveSpider`'s `0.7×` scale internally,
    // so multiplying by `0.7` again here would double-shrink Cave Spiders to `0.49×`.
    let spin_rad = (mob_rotation * SPAWNER_MOB_ROTATION_MULTIPLIER).to_radians();
    let spawner_mat = Mat4::from_translation(Vec3::new(
        block_pos[0] + 0.5,
        block_pos[1] + SPAWNER_MOB_Y_OFFSET,
        block_pos[2] + 0.5,
    )) * crate::box_mesh::fast_rot_y(spin_rad)
        * crate::box_mesh::fast_rot_x(SPAWNER_MOB_TILT_X_DEG.to_radians())
        * Mat4::from_translation(Vec3::new(0.0, -SPAWNER_MOB_Y_OFFSET, 0.0))
        * Mat4::from_scale(Vec3::splat(SPAWNER_MINI_MOB_SCALE));

    for v in &mut vertices[start_vert..] {
        v.pos = spawner_mat.transform_point3(Vec3::from(v.pos)).to_array();
        v.normal = spawner_mat
            .transform_vector3(Vec3::from(v.normal))
            .normalize_or_zero()
            .to_array();
    }

    tex_key
}

// ============================================================================
// 9. Moving Piston Sliding Head / Pushed Block (TileEntityPistonRenderer.java)
// ============================================================================

/// Computes the exact vanilla 1.8.9 `TileEntityPiston.getOffset{X,Y,Z}` displacement vector in
/// blocks along `facing.normal()` for `progress` clamped to `0.0..=1.0`:
/// - When `extending` is `true`: `(progress - 1.0) * normal` (slides from `block_pos - normal`
///   at `progress = 0.0` to `block_pos` at `progress = 1.0`).
/// - When `extending` is `false`: `(1.0 - progress) * normal` (retracts from `block_pos + normal`
///   at `progress = 0.0` back to `block_pos` at `progress = 1.0`).
#[inline]
#[must_use]
pub fn moving_piston_offset(facing: Face, progress: f32, extending: bool) -> [f32; 3] {
    let p = progress.clamp(0.0, 1.0);
    let factor = if extending { p - 1.0 } else { 1.0 - p };
    let n = facing.normal();
    [n[0] * factor, n[1] * factor, n[2] * factor]
}

/// Sub-samples a normalized `[u_min, v_min, u_max, v_max]` region inside an atlas tile `[u0, v0, u1, v1]`.
#[inline]
fn atlas_sub_uv(tile: [f32; 4], u_min: f32, v_min: f32, u_max: f32, v_max: f32) -> [f32; 4] {
    let du = tile[2] - tile[0];
    let dv = tile[3] - tile[1];
    [
        tile[0] + du * u_min,
        tile[1] + dv * v_min,
        tile[0] + du * u_max,
        tile[1] + dv * v_max,
    ]
}

/// Appends a shaded box with explicit per-face 4-corner UVs `[[u, v]; 4]` matching the canonical
/// face order `[+Y Top, -Y Bottom, -Z North, +Z South, +X East, -X West]`.
fn append_shaded_box_custom_uvs(
    world_mat: Mat4,
    min: Vec3,
    max: Vec3,
    face_corner_uvs: &[[[f32; 2]; 4]; 6],
    base_color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    vertices.reserve(BOX_VERTEX_COUNT);
    indices.reserve(BOX_INDEX_COUNT);

    let faces: [[Vec3; 4]; 6] = [
        // +Y Top
        [
            Vec3::new(min.x, max.y, min.z),
            Vec3::new(min.x, max.y, max.z),
            Vec3::new(max.x, max.y, max.z),
            Vec3::new(max.x, max.y, min.z),
        ],
        // -Y Bottom
        [
            Vec3::new(min.x, min.y, max.z),
            Vec3::new(min.x, min.y, min.z),
            Vec3::new(max.x, min.y, min.z),
            Vec3::new(max.x, min.y, max.z),
        ],
        // -Z North
        [
            Vec3::new(max.x, max.y, min.z),
            Vec3::new(max.x, min.y, min.z),
            Vec3::new(min.x, min.y, min.z),
            Vec3::new(min.x, max.y, min.z),
        ],
        // +Z South
        [
            Vec3::new(min.x, max.y, max.z),
            Vec3::new(min.x, min.y, max.z),
            Vec3::new(max.x, min.y, max.z),
            Vec3::new(max.x, max.y, max.z),
        ],
        // +X East
        [
            Vec3::new(max.x, max.y, max.z),
            Vec3::new(max.x, min.y, max.z),
            Vec3::new(max.x, min.y, min.z),
            Vec3::new(max.x, max.y, min.z),
        ],
        // -X West
        [
            Vec3::new(min.x, max.y, min.z),
            Vec3::new(min.x, min.y, min.z),
            Vec3::new(min.x, min.y, max.z),
            Vec3::new(min.x, max.y, max.z),
        ],
    ];

    for (corners, uvs) in faces.into_iter().zip(face_corner_uvs.iter()) {
        append_quad(
            world_mat,
            corners[0],
            corners[1],
            corners[2],
            corners[3],
            uvs[0],
            uvs[1],
            uvs[2],
            uvs[3],
            base_color,
            vertices,
            indices,
        );
    }
}

/// Exact vanilla `blockstates/piston.json` & `piston_head.json` block-center rotation taking
/// the canonical `-Z` (North) piston model to any of the 6 cardinal facings.
#[inline]
fn piston_facing_transform(facing: Face) -> Mat4 {
    let pivot = Vec3::splat(0.5);
    let rot = match facing {
        Face::North => Mat4::IDENTITY,
        Face::South => Mat4::from_scale(Vec3::new(-1.0, 1.0, -1.0)),
        Face::East => crate::box_mesh::fast_rot_y(-std::f32::consts::FRAC_PI_2),
        Face::West => crate::box_mesh::fast_rot_y(std::f32::consts::FRAC_PI_2),
        Face::Down => crate::box_mesh::fast_rot_x(-std::f32::consts::FRAC_PI_2),
        Face::Up => crate::box_mesh::fast_rot_x(std::f32::consts::FRAC_PI_2),
    };
    Mat4::from_translation(pivot) * rot * Mat4::from_translation(-pivot)
}

#[inline]
fn uv_rect_corners(r: [f32; 4]) -> [[f32; 2]; 4] {
    [[r[0], r[1]], [r[0], r[3]], [r[2], r[3]], [r[2], r[1]]]
}

/// Builds per-face corner UVs for a canonical North (`-Z`) piston section (`piston_head` plate or
/// `piston_extended` body) where `side_sub` is the exact `piston_side.png` sub-rectangle
/// (`[0, 0, 1, 4/16]` for the wooden plate collar, `[0, 4/16, 1, 1]` for the cobblestone base body),
/// rotated identically to vanilla `block/piston_head.json` and `block/piston_extended.json`!
fn north_piston_section_uvs(
    front: [f32; 4],
    back: [f32; 4],
    side_sub: [f32; 4],
) -> [[[f32; 2]; 4]; 6] {
    let [u0, v0, u1, v1] = side_sub;
    [
        // +Y Top (`rot=0`: v0 at North min.z, v1 at South max.z)
        [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
        // -Y Bottom (`rot=180`: v0 at North min.z, v1 at South max.z)
        [[u1, v1], [u1, v0], [u0, v0], [u0, v1]],
        // -Z North (front face: platform or piston_inner)
        uv_rect_corners(front),
        // +Z South (rear face: unsticky wood or piston_bottom)
        uv_rect_corners(back),
        // +X East (`rot=90`: v0 at North min.z, v1 at South max.z)
        [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
        // -X West (`rot=270`: v0 at North min.z, v1 at South max.z)
        [[u1, v0], [u0, v0], [u0, v1], [u1, v1]],
    ]
}

/// Builds per-face corner UVs for the canonical North (`-Z`) piston connecting arm shaft matching
/// `assets/minecraft/models/block/piston_head.json` (`uv: [4, 0, 16, 4]` wood-and-iron rod).
fn north_piston_arm_uvs(side_tile: [f32; 4]) -> [[[f32; 2]; 4]; 6] {
    let rod = atlas_sub_uv(side_tile, 4.0 / 16.0, 0.0, 1.0, 4.0 / 16.0);
    let end = atlas_sub_uv(side_tile, 0.0, 0.0, 4.0 / 16.0, 4.0 / 16.0);
    let [u0, v0, u1, v1] = rod;
    [
        // +Y Top (`rot=270`: long u-axis along Z from North to South)
        [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
        // -Y Bottom (`rot=90`: long u-axis along Z from North to South)
        [[u1, v0], [u0, v0], [u0, v1], [u1, v1]],
        // -Z North end cap (hidden behind plate)
        uv_rect_corners(end),
        // +Z South end cap (inside base)
        uv_rect_corners(end),
        // +X East (long u-axis along Z: u0 at North min.z, u1 at South max.z)
        [[u1, v0], [u1, v1], [u0, v1], [u0, v0]],
        // -X West (long u-axis along Z: u0 at North min.z, u1 at South max.z)
        [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
    ]
}

/// Builds and appends a smoothly interpolated sliding piston head or pushed block mesh
/// (`net.minecraft.client.renderer.tileentity.TileEntityPistonRenderer.renderTileEntityAt`).
///
/// - `block_pos`: destination block coordinates `[x, y, z]` of the `TileEntityPiston` (block `36`).
/// - `facing`: [`Face`] direction along which the piston extends.
/// - `progress`: animation progress clamped to `0.0..=1.0`.
/// - `extending`: `true` while pushing (`offset = (progress - 1) * normal`), `false` while
///   retracting (`offset = (1 - progress) * normal`).
/// - `part`: [`MovingPistonPart::PushedBlock`] (`24` vertices, `36` indices) or
///   [`MovingPistonPart::PistonHead`] (`48` vertices, `72` indices, automatically switching
///   between vanilla `piston_head_short` and full `piston_head` at `progress = 0.5`).
/// - `face_uvs`: per-face atlas UV rectangles (for `PistonHead`, `top` is mapped to the `facing`
///   front plate, `bottom` to the rear of the plate, and side UVs to the perimeter & arm shaft).
#[allow(clippy::too_many_arguments)]
pub fn build_moving_piston_mesh(
    block_pos: [f32; 3],
    facing: Face,
    progress: f32,
    extending: bool,
    part: MovingPistonPart,
    face_uvs: &HeldBlockFaceUvs,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let p = progress.clamp(0.0, 1.0);
    let offset = moving_piston_offset(facing, p, extending);
    let translate = Mat4::from_translation(Vec3::new(
        block_pos[0] + offset[0],
        block_pos[1] + offset[1],
        block_pos[2] + offset[2],
    ));

    match part {
        MovingPistonPart::PushedBlock => {
            append_shaded_box(
                translate,
                Vec3::ZERO,
                Vec3::ONE,
                face_uvs,
                DEFAULT_COLOR,
                vertices,
                indices,
            );
        }
        MovingPistonPart::PistonHead { sticky: _ } => {
            // TileEntityPistonRenderer.java lines 45-64:
            // Extending uses SHORT head while progress < 0.5; retracting uses SHORT while progress >= 0.5.
            let short_arm = if extending { p < 0.5 } else { p >= 0.5 };
            let arm_overhang = if short_arm { 0.0 } else { 4.0 / 16.0 };
            let head_mat = translate * piston_facing_transform(facing);

            // Exact vanilla `block/piston_head.json` canonical North (`-Z`) geometry + rotated sub-UVs:
            // plate `[0, 0, 0]..[16, 16, 4]` uses ONLY the top 4px wooden collar (`v = 0..4/16`),
            // arm `[6, 6, 4]..[10, 10, 16+overhang]` uses ONLY the `[4..16, 0..4]` wood-iron strip.
            let collar_sub = atlas_sub_uv(face_uvs.north, 0.0, 0.0, 1.0, 4.0 / 16.0);
            let plate_uvs = north_piston_section_uvs(face_uvs.top, face_uvs.bottom, collar_sub);
            let arm_uvs = north_piston_arm_uvs(face_uvs.north);

            vertices.reserve(MOVING_PISTON_HEAD_VERTEX_COUNT);
            indices.reserve(MOVING_PISTON_HEAD_INDEX_COUNT);

            append_shaded_box_custom_uvs(
                head_mat,
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 1.0, 4.0 / 16.0),
                &plate_uvs,
                DEFAULT_COLOR,
                vertices,
                indices,
            );
            append_shaded_box_custom_uvs(
                head_mat,
                Vec3::new(6.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0),
                Vec3::new(10.0 / 16.0, 10.0 / 16.0, 1.0 + arm_overhang),
                &arm_uvs,
                DEFAULT_COLOR,
                vertices,
                indices,
            );
        }
        MovingPistonPart::ExtendedBase => {
            // Exact vanilla `block/piston_extended.json`: canonical North (`-Z`) recessed 12px body
            // `[0, 0, 4]..[16, 16, 16]` using ONLY the bottom 12px cobblestone strip (`v = 4/16..1`)
            // of `piston_side` (never the top 4px wooden rim!), rotated to `facing`!
            let base_mat =
                Mat4::from_translation(Vec3::from(block_pos)) * piston_facing_transform(facing);
            let cobble_sub = atlas_sub_uv(face_uvs.north, 0.0, 4.0 / 16.0, 1.0, 1.0);
            let base_uvs = north_piston_section_uvs(face_uvs.top, face_uvs.bottom, cobble_sub);
            append_shaded_box_custom_uvs(
                base_mat,
                Vec3::new(0.0, 0.0, 4.0 / 16.0),
                Vec3::new(1.0, 1.0, 1.0),
                &base_uvs,
                DEFAULT_COLOR,
                vertices,
                indices,
            );
        }
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extra_mobs::{MOB_ID_BLAZE, MOB_ID_IRON_GOLEM};
    use crate::mobs::{
        MOB_ID_CAVE_SPIDER, MOB_ID_ENDERMAN, MOB_ID_MOOSHROOM, MOB_ID_PIG, MOB_ID_SKELETON,
        MOB_ID_SPIDER, MOB_ID_ZOMBIE,
    };

    fn assert_valid_general_mesh(label: &str, vertices: &[EntityVertex], indices: &[u32]) {
        assert!(!vertices.is_empty(), "{label}: empty vertices");
        assert!(!indices.is_empty(), "{label}: empty indices");
        assert_eq!(indices.len() % 3, 0, "{label}: non-triangle index count");
        for &idx in indices {
            assert!(
                (idx as usize) < vertices.len(),
                "{label}: index {idx} out of bounds ({})",
                vertices.len()
            );
        }
        for (i, v) in vertices.iter().enumerate() {
            assert!(
                v.pos.iter().all(|c| c.is_finite()),
                "{label}: v[{i}] non-finite pos {:?}",
                v.pos
            );
            assert!(
                v.uv.iter().all(|c| c.is_finite()),
                "{label}: v[{i}] non-finite uv {:?}",
                v.uv
            );
            assert!(
                v.normal.iter().all(|c| c.is_finite()),
                "{label}: v[{i}] non-finite normal {:?}",
                v.normal
            );
            assert!(
                v.color.iter().all(|c| c.is_finite()),
                "{label}: v[{i}] non-finite color {:?}",
                v.color
            );
            assert!(
                (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                "{label}: v[{i}] UV out of [0, 1]: {:?}",
                v.uv
            );
            let n_len = Vec3::from(v.normal).length();
            assert!(
                (n_len - 1.0).abs() < 1e-4,
                "{label}: v[{i}] normal not unit length ({n_len})"
            );
        }
    }

    fn assert_outward_cuboids(label: &str, vertices: &[EntityVertex], indices: &[u32]) {
        assert_valid_general_mesh(label, vertices, indices);
        assert_eq!(
            vertices.len() % BOX_VERTEX_COUNT,
            0,
            "{label}: vertex count not multiple of 24"
        );
        assert_eq!(
            indices.len() % BOX_INDEX_COUNT,
            0,
            "{label}: index count not multiple of 36"
        );
        for (b, box_verts) in vertices.chunks_exact(BOX_VERTEX_COUNT).enumerate() {
            let center = box_verts
                .iter()
                .map(|v| Vec3::from(v.pos))
                .sum::<Vec3>()
                / (BOX_VERTEX_COUNT as f32);
            for face in 0..6 {
                let q = &box_verts[face * 4..(face + 1) * 4];
                let fc = (Vec3::from(q[0].pos)
                    + Vec3::from(q[1].pos)
                    + Vec3::from(q[2].pos)
                    + Vec3::from(q[3].pos))
                    * 0.25;
                let n = Vec3::from(q[0].normal);
                assert!(
                    n.dot(fc - center) > 0.0,
                    "{label}: box {b} face {face} normal points inward"
                );
                let ccw_n = (Vec3::from(q[1].pos) - Vec3::from(q[0].pos))
                    .cross(Vec3::from(q[2].pos) - Vec3::from(q[0].pos))
                    .normalize();
                assert!(
                    ccw_n.dot(n) > 0.999,
                    "{label}: box {b} face {face} triangle winding disagrees with outward normal"
                );
            }
        }
    }

    fn aabb(vertices: &[EntityVertex]) -> (Vec3, Vec3) {
        let mut mn = Vec3::splat(f32::INFINITY);
        let mut mx = Vec3::splat(f32::NEG_INFINITY);
        for v in vertices {
            let p = Vec3::from(v.pos);
            mn = mn.min(p);
            mx = mx.max(p);
        }
        (mn, mx)
    }

    fn centroid(vertices: &[EntityVertex]) -> Vec3 {
        vertices.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / (vertices.len() as f32)
    }

    // ------------------------------------------------------------------------
    // 1. Spider Eyes
    // ------------------------------------------------------------------------

    #[test]
    fn spider_eyes_enclose_head_fullbright_and_scale_for_cave_spider() {
        let anim = PlayerAnimState {
            head_yaw_deg: 20.0,
            head_pitch_deg: -10.0,
            body_yaw_deg: 5.0,
            hurt_flash: true, // Eyes must remain fullbright white even on hurt flash
            ..Default::default()
        };

        let mut base_v = Vec::new();
        let mut base_i = Vec::new();
        build_mob_mesh(MOB_ID_SPIDER, [4.0, 64.0, -2.0], &anim, &mut base_v, &mut base_i);

        let mut eyes_v = Vec::new();
        let mut eyes_i = Vec::new();
        build_spider_eyes_mesh([4.0, 64.0, -2.0], &anim, false, &mut eyes_v, &mut eyes_i);

        assert_eq!(eyes_v.len(), SPIDER_EYES_VERTEX_COUNT);
        assert_eq!(eyes_i.len(), SPIDER_EYES_INDEX_COUNT);
        assert_outward_cuboids("SpiderEyes", &eyes_v, &eyes_i);

        // Fullbright white unaffected by hurt_flash.
        assert!(eyes_v.iter().all(|v| v.color == SPIDER_EYES_COLOR));

        // Spider head is the first cuboid in build_spider_mesh. Eyes must share centroid and strictly
        // enclose the base head by SPIDER_EYES_INFLATE * MODEL_SCALE on every side.
        let head_slice = &base_v[..BOX_VERTEX_COUNT];
        let head_delta = (centroid(head_slice) - centroid(&eyes_v)).length();
        assert!(head_delta < 1e-4, "spider eyes head centroid delta={head_delta}");
        let (h_min, h_max) = aabb(head_slice);
        let (e_min, e_max) = aabb(&eyes_v);
        assert!(e_min.x < h_min.x && e_max.x > h_max.x);
        assert!(e_min.y < h_min.y && e_max.y > h_max.y);
        assert!(e_min.z < h_min.z && e_max.z > h_max.z);

        // Cave spider eyes use 0.7x render scale and match CaveSpider head centroid.
        let mut cave_base_v = Vec::new();
        let mut cave_base_i = Vec::new();
        build_mob_mesh(
            MOB_ID_CAVE_SPIDER,
            [0.0, 64.0, 0.0],
            &anim,
            &mut cave_base_v,
            &mut cave_base_i,
        );
        let mut cave_eyes_v = Vec::new();
        let mut cave_eyes_i = Vec::new();
        build_spider_eyes_mesh([0.0, 64.0, 0.0], &anim, true, &mut cave_eyes_v, &mut cave_eyes_i);
        assert_outward_cuboids("CaveSpiderEyes", &cave_eyes_v, &cave_eyes_i);
        let cave_delta = (centroid(&cave_base_v[..BOX_VERTEX_COUNT]) - centroid(&cave_eyes_v)).length();
        assert!(cave_delta < 1e-4, "cave spider eyes head centroid delta={cave_delta}");

        let (_, smax) = aabb(&eyes_v);
        let (smin, _) = aabb(&eyes_v);
        let (cmin, cmax) = aabb(&cave_eyes_v);
        let ratio = (cmax - cmin).length() / (smax - smin).length();
        assert!((ratio - CAVE_SPIDER_RENDER_SCALE).abs() < 1e-4, "ratio={ratio}");
    }

    // ------------------------------------------------------------------------
    // 2. Enderman Eyes
    // ------------------------------------------------------------------------

    #[test]
    fn enderman_eyes_purple_glow_enclose_head_and_lift_when_screaming() {
        let anim = PlayerAnimState {
            head_yaw_deg: -15.0,
            head_pitch_deg: 12.0,
            hurt_flash: true,
            ..Default::default()
        };

        let mut base_v = Vec::new();
        let mut base_i = Vec::new();
        build_mob_mesh(MOB_ID_ENDERMAN, [0.0, 64.0, 0.0], &anim, &mut base_v, &mut base_i);

        let mut eyes_v = Vec::new();
        let mut eyes_i = Vec::new();
        build_enderman_eyes_mesh([0.0, 64.0, 0.0], &anim, false, &mut eyes_v, &mut eyes_i);

        assert_eq!(eyes_v.len(), ENDERMAN_EYES_VERTEX_COUNT);
        assert_eq!(eyes_i.len(), ENDERMAN_EYES_INDEX_COUNT);
        assert_outward_cuboids("EndermanEyes", &eyes_v, &eyes_i);

        // Pure white fullbright vertex color (`LayerEndermanEyes.java:29`, no double-tint).
        for v in &eyes_v {
            assert_eq!(v.color, ENDERMAN_EYES_COLOR);
            assert_eq!(v.color, [1.0, 1.0, 1.0, 1.0]);
        }

        // Non-screaming Enderman eyes match base ModelEnderman head centroid & strictly enclose it.
        let head_slice = &base_v[..BOX_VERTEX_COUNT];
        assert!((centroid(head_slice) - centroid(&eyes_v)).length() < 1e-5);
        let (h_min, h_max) = aabb(head_slice);
        let (e_min, e_max) = aabb(&eyes_v);
        assert!(e_min.x < h_min.x && e_max.x > h_max.x);
        assert!(e_min.y < h_min.y && e_max.y > h_max.y);
        assert!(e_min.z < h_min.z && e_max.z > h_max.z);

        // Screaming lifts Enderman head + eyes upward by exactly 5 model pixels (5/16 = 0.3125 blocks).
        let mut scream_v = Vec::new();
        let mut scream_i = Vec::new();
        build_enderman_eyes_mesh([0.0, 64.0, 0.0], &anim, true, &mut scream_v, &mut scream_i);
        assert_outward_cuboids("EndermanEyesScreaming", &scream_v, &scream_i);
        let dy = centroid(&scream_v).y - centroid(&eyes_v).y;
        assert!((dy - 5.0 * MODEL_SCALE).abs() < 1e-4, "expected +0.3125 lift, got {dy}");
    }

    // ------------------------------------------------------------------------
    // 3. Enderman Held Block
    // ------------------------------------------------------------------------

    #[test]
    fn enderman_held_block_is_half_scale_centered_in_front_between_arms() {
        let anim = PlayerAnimState::default(); // facing South (+Z)
        let uvs = HeldBlockFaceUvs::top_bottom_side(
            [0.0, 0.0, 0.25, 0.25],
            [0.25, 0.0, 0.5, 0.25],
            [0.5, 0.0, 0.75, 0.25],
        );

        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        build_enderman_held_block_mesh([10.0, 64.0, -5.0], &anim, &uvs, &mut verts, &mut idxs);

        assert_eq!(verts.len(), ENDERMAN_HELD_BLOCK_VERTEX_COUNT);
        assert_eq!(idxs.len(), ENDERMAN_HELD_BLOCK_INDEX_COUNT);
        assert_outward_cuboids("EndermanHeldBlock", &verts, &idxs);

        // Check exact 0.5-block edge length on the top quad.
        let edge_len = (Vec3::from(verts[1].pos) - Vec3::from(verts[0].pos)).length();
        assert!(
            (edge_len - ENDERMAN_HELD_BLOCK_SCALE).abs() < 1e-5,
            "expected 0.5 edge length, got {edge_len}"
        );

        // Centered on X (world x ≈ 10.0), in front of body (+Z > -5.0 + 0.5), at arm-tip height (y in 64.4..65.4).
        let c = centroid(&verts);
        assert!((c.x - 10.0).abs() < 1e-4, "held block X not centered: {}", c.x);
        assert!(
            (64.4..=65.4).contains(&c.y),
            "held block Y out of hand height range: {}",
            c.y
        );
        assert!(
            c.z > -5.0 + 0.5 && c.z < -5.0 + 1.0,
            "held block Z not in front of Enderman: {}",
            c.z
        );

        // Rotating body_yaw = 90° (facing West, -X) moves the held block to -X.
        let anim_west = PlayerAnimState {
            body_yaw_deg: 90.0,
            ..Default::default()
        };
        let mut w_verts = Vec::new();
        let mut w_idxs = Vec::new();
        build_enderman_held_block_mesh([0.0, 0.0, 0.0], &anim_west, &uvs, &mut w_verts, &mut w_idxs);
        let cw = centroid(&w_verts);
        assert!(cw.x < -0.5 && cw.z.abs() < 1e-4, "west held block centroid: {cw}");
    }

    // ------------------------------------------------------------------------
    // 4. Pig Saddle Layer
    // ------------------------------------------------------------------------

    #[test]
    fn pig_saddle_inflates_half_pixel_over_model_pig_and_tracks_animation() {
        let anim = PlayerAnimState {
            limb_swing: 5.5,
            limb_swing_amount: 0.8,
            head_yaw_deg: 25.0,
            head_pitch_deg: 10.0,
            hurt_flash: true, // LayerSaddle.shouldCombineTextures() == false
            ..Default::default()
        };

        let mut pig_v = Vec::new();
        let mut pig_i = Vec::new();
        build_mob_mesh(MOB_ID_PIG, [0.0, 64.0, 0.0], &anim, &mut pig_v, &mut pig_i);

        let mut saddle_v = Vec::new();
        let mut saddle_i = Vec::new();
        build_pig_saddle_mesh([0.0, 64.0, 0.0], &anim, &mut saddle_v, &mut saddle_i);

        assert_eq!(saddle_v.len(), PIG_SADDLE_VERTEX_COUNT);
        assert_eq!(saddle_i.len(), PIG_SADDLE_INDEX_COUNT);
        assert_eq!(saddle_v.len(), pig_v.len());
        assert_outward_cuboids("PigSaddle", &saddle_v, &saddle_i);
        assert!(saddle_v.iter().all(|v| v.color == DEFAULT_COLOR));

        // Body is cuboid index 2 (head=0, snout=1, body=2). Saddle body must expand by exactly
        // 2 * 0.5 * MODEL_SCALE = 0.0625 blocks on every axis around the exact same centroid.
        let pig_body = &pig_v[2 * BOX_VERTEX_COUNT..3 * BOX_VERTEX_COUNT];
        let sad_body = &saddle_v[2 * BOX_VERTEX_COUNT..3 * BOX_VERTEX_COUNT];
        assert!((centroid(pig_body) - centroid(sad_body)).length() < 1e-5);
        let (p_min, p_max) = aabb(pig_body);
        let (s_min, s_max) = aabb(sad_body);
        let expected_expand = 2.0 * PIG_SADDLE_INFLATE * MODEL_SCALE;
        let diff = (s_max - s_min) - (p_max - p_min);
        assert!((diff.x - expected_expand).abs() < 1e-4, "diff.x={}", diff.x);
        assert!((diff.y - expected_expand).abs() < 1e-4, "diff.y={}", diff.y);
        assert!((diff.z - expected_expand).abs() < 1e-4, "diff.z={}", diff.z);
    }

    // ------------------------------------------------------------------------
    // 5. Mooshroom Mushrooms
    // ------------------------------------------------------------------------

    #[test]
    fn mooshroom_emits_three_crossed_mushrooms_on_back_and_head_and_skips_babies() {
        let idle = PlayerAnimState::default();
        let uv = [0.25, 0.25, 0.5, 0.5];

        // Baby emits nothing.
        let mut baby_v = Vec::new();
        let mut baby_i = Vec::new();
        build_mooshroom_mushrooms_mesh([0.0, 64.0, 0.0], &idle, true, uv, &mut baby_v, &mut baby_i);
        assert!(baby_v.is_empty() && baby_i.is_empty());

        // Adult emits 3 crossed mushrooms (48 verts, 72 indices).
        let mut cow_v = Vec::new();
        let mut cow_i = Vec::new();
        build_mob_mesh(MOB_ID_MOOSHROOM, [0.0, 64.0, 0.0], &idle, &mut cow_v, &mut cow_i);
        let (_, cow_max) = aabb(&cow_v);

        let mut mush_v = Vec::new();
        let mut mush_i = Vec::new();
        build_mooshroom_mushrooms_mesh([0.0, 64.0, 0.0], &idle, false, uv, &mut mush_v, &mut mush_i);
        assert_eq!(mush_v.len(), MOOSHROOM_MUSHROOMS_VERTEX_COUNT);
        assert_eq!(mush_i.len(), MOOSHROOM_MUSHROOMS_INDEX_COUNT);
        assert_valid_general_mesh("MooshroomMushrooms", &mush_v, &mush_i);

        // Each mushroom sits atop the cow's back/head (base near cow_max.y ~ 65.5, extending above).
        let m1 = &mush_v[0..CROSSED_PLANT_VERTEX_COUNT];
        let m2 = &mush_v[CROSSED_PLANT_VERTEX_COUNT..2 * CROSSED_PLANT_VERTEX_COUNT];
        let m3 = &mush_v[2 * CROSSED_PLANT_VERTEX_COUNT..3 * CROSSED_PLANT_VERTEX_COUNT];
        let c1 = centroid(m1);
        let c2 = centroid(m2);
        let c3 = centroid(m3);
        assert!(c1.y > cow_max.y - 0.1 && c2.y > cow_max.y - 0.1 && c3.y > cow_max.y);
        // Mushroom 3 is furthest forward (+Z) on the head, ahead of back mushrooms 1 and 2.
        assert!(c3.z > c2.z && c2.z > c1.z, "c1.z={}, c2.z={}, c3.z={}", c1.z, c2.z, c3.z);

        // Turning the head moves mushroom #3 while mushrooms #1 and #2 on the back remain fixed!
        let turned = PlayerAnimState {
            head_yaw_deg: 60.0,
            head_pitch_deg: 30.0,
            ..Default::default()
        };
        let mut turned_v = Vec::new();
        let mut turned_i = Vec::new();
        build_mooshroom_mushrooms_mesh(
            [0.0, 64.0, 0.0],
            &turned,
            false,
            uv,
            &mut turned_v,
            &mut turned_i,
        );
        let t1 = centroid(&turned_v[0..CROSSED_PLANT_VERTEX_COUNT]);
        let t2 = centroid(&turned_v[CROSSED_PLANT_VERTEX_COUNT..2 * CROSSED_PLANT_VERTEX_COUNT]);
        let t3 = centroid(&turned_v[2 * CROSSED_PLANT_VERTEX_COUNT..3 * CROSSED_PLANT_VERTEX_COUNT]);
        assert!((t1 - c1).length() < 1e-5, "back mushroom #1 should not move with head");
        assert!((t2 - c2).length() < 1e-5, "back mushroom #2 should not move with head");
        assert!((t3 - c3).length() > 0.15, "head mushroom #3 must rotate with head");
    }

    // ------------------------------------------------------------------------
    // 6. Iron Golem Flower
    // ------------------------------------------------------------------------

    #[test]
    fn iron_golem_flower_renders_in_raised_right_arm_only_when_holding_rose() {
        let anim = PlayerAnimState::default(); // facing South (+Z)
        let uv = [0.0, 0.0, 1.0, 1.0];

        // When hold_rose_tick == 0, emits nothing.
        let mut empty_v = Vec::new();
        let mut empty_i = Vec::new();
        build_iron_golem_flower_mesh([0.0, 64.0, 0.0], &anim, 0.0, uv, &mut empty_v, &mut empty_i);
        assert!(empty_v.is_empty() && empty_i.is_empty());

        // When hold_rose_tick > 0, emits 1 crossed poppy in front of the Iron Golem's right arm.
        let mut flower_v = Vec::new();
        let mut flower_i = Vec::new();
        build_iron_golem_flower_mesh(
            [0.0, 64.0, 0.0],
            &anim,
            100.0,
            uv,
            &mut flower_v,
            &mut flower_i,
        );
        assert_eq!(flower_v.len(), IRON_GOLEM_FLOWER_VERTEX_COUNT);
        assert_eq!(flower_i.len(), IRON_GOLEM_FLOWER_INDEX_COUNT);
        assert_valid_general_mesh("IronGolemFlower", &flower_v, &flower_i);

        let c = centroid(&flower_v);
        // Right arm is on the -X side of the Iron Golem (`x ≈ -0.6875`), extended forward (+Z > 1.0),
        // at mid-body height (`y` in `64.5..66.0`).
        assert!((c.x - (-0.6875)).abs() < 1e-3, "flower X should align with right arm: {}", c.x);
        assert!(c.z > 1.0, "flower should be held forward (+Z): {}", c.z);
        assert!((64.5..=66.0).contains(&c.y), "flower Y out of range: {}", c.y);

        // Changing hold_rose_tick gently oscillates the flower height via triangle wave.
        let mut flower2_v = Vec::new();
        let mut flower2_i = Vec::new();
        build_iron_golem_flower_mesh(
            [0.0, 64.0, 0.0],
            &anim,
            135.0,
            uv,
            &mut flower2_v,
            &mut flower2_i,
        );
        assert!((centroid(&flower2_v) - c).length() > 1e-3);
        let _ = MOB_ID_IRON_GOLEM;
    }

    // ------------------------------------------------------------------------
    // 7. Stuck Arrows
    // ------------------------------------------------------------------------

    #[test]
    fn stuck_arrows_are_deterministic_scale_with_count_and_track_entity_pose() {
        let anim = PlayerAnimState {
            limb_swing: 4.0,
            limb_swing_amount: 0.6,
            head_yaw_deg: 30.0,
            ..Default::default()
        };

        // Zero arrows emits nothing.
        let mut v0 = Vec::new();
        let mut i0 = Vec::new();
        assert_eq!(build_stuck_arrow_mesh([0.0, 64.0, 0.0], &anim, 42, 0, &mut v0, &mut i0), 0);
        assert!(v0.is_empty() && i0.is_empty());

        // 5 arrows produces exact vertex/index counts and is bit-identical across calls.
        let mut v1 = Vec::new();
        let mut i1 = Vec::new();
        let n1 = build_stuck_arrow_mesh([2.0, 64.0, -3.0], &anim, 1337, 5, &mut v1, &mut i1);
        assert_eq!(n1, 5);
        assert_eq!(v1.len(), 5 * STUCK_ARROW_VERTEX_COUNT);
        assert_eq!(i1.len(), 5 * STUCK_ARROW_INDEX_COUNT);
        assert_valid_general_mesh("StuckArrows", &v1, &i1);

        let mut v2 = Vec::new();
        let mut i2 = Vec::new();
        build_stuck_arrow_mesh([2.0, 64.0, -3.0], &anim, 1337, 5, &mut v2, &mut i2);
        assert_eq!(v1, v2);
        assert_eq!(i1, i2);

        // Different entity_id produces a distinct deterministic placement.
        let mut v3 = Vec::new();
        let mut i3 = Vec::new();
        build_stuck_arrow_mesh([2.0, 64.0, -3.0], &anim, 9999, 5, &mut v3, &mut i3);
        assert_ne!(v1, v3);

        // Arbitrary living-entity parts helper also works cleanly.
        let custom_part = box64x32(0, 0, [-4.0, -4.0, -4.0], [8, 8, 8], 0.0, [0.0, 12.0, 0.0]);
        let mut custom_v = Vec::new();
        let mut custom_i = Vec::new();
        let emitted = build_stuck_arrow_mesh_on_parts(
            mob_world_transform_death([0.0, 64.0, 0.0], &anim, 1.0, 0.0),
            &[custom_part],
            77,
            3,
            &mut custom_v,
            &mut custom_i,
        );
        assert_eq!(emitted, 3);
        assert_eq!(custom_v.len(), 3 * STUCK_ARROW_VERTEX_COUNT);
        assert_valid_general_mesh("StuckArrowsOnParts", &custom_v, &custom_i);
    }

    // ------------------------------------------------------------------------
    // 8. Mob Spawner Spinning Mini Mob
    // ------------------------------------------------------------------------

    #[test]
    fn spawner_mini_mob_scales_to_0_4375_centers_in_cage_and_spins() {
        let block_pos = [12.0, 40.0, -8.0];

        // Compare full-scale zombie height vs spawner miniature zombie height.
        let mut full_v = Vec::new();
        let mut full_i = Vec::new();
        build_mob_mesh(
            MOB_ID_ZOMBIE,
            [0.0, 0.0, 0.0],
            &PlayerAnimState::default(),
            &mut full_v,
            &mut full_i,
        );
        let (f_min, f_max) = aabb(&full_v);
        let full_diag = (f_max - f_min).length();

        let mut mini0_v = Vec::new();
        let mut mini0_i = Vec::new();
        let key = build_spawner_mini_mob_mesh(
            block_pos,
            MOB_ID_ZOMBIE,
            0.0,
            0.0,
            &mut mini0_v,
            &mut mini0_i,
        );
        assert_eq!(key, MobTextureKey::Zombie);
        assert_eq!(mini0_v.len(), full_v.len());
        assert_eq!(mini0_i.len(), full_i.len());
        assert_outward_cuboids("SpawnerMiniZombie", &mini0_v, &mini0_i);

        // Edge scale ratio must be exact 0.4375 (compare vertex pairwise distance).
        let full_span = (Vec3::from(full_v[2].pos) - Vec3::from(full_v[0].pos)).length();
        let mini_span = (Vec3::from(mini0_v[2].pos) - Vec3::from(mini0_v[0].pos)).length();
        assert!(
            (mini_span / full_span - SPAWNER_MINI_MOB_SCALE).abs() < 1e-5,
            "scale mismatch: {} / {} != 0.4375",
            mini_span,
            full_span
        );
        assert!(full_diag > 1.5);

        // Centroid sits cleanly inside the [12..13, 40..41, -8..-7] spawner cage.
        let c0 = centroid(&mini0_v);
        assert!((12.0..=13.0).contains(&c0.x), "x={}", c0.x);
        assert!((40.0..=41.0).contains(&c0.y), "y={}", c0.y);
        assert!((-8.0..=-7.0).contains(&c0.z), "z={}", c0.z);

        // Advancing mob_rotation spins the mini mob around the cage center.
        let mut mini1_v = Vec::new();
        let mut mini1_i = Vec::new();
        build_spawner_mini_mob_mesh(
            block_pos,
            MOB_ID_ZOMBIE,
            9.0, // 90 deg spin
            5.0,
            &mut mini1_v,
            &mut mini1_i,
        );
        assert_outward_cuboids("SpawnerMiniZombieSpun", &mini1_v, &mini1_i);
        let pos_delta: f32 = mini0_v
            .iter()
            .zip(&mini1_v)
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(pos_delta > 1.0, "spawner mob did not rotate: delta={pos_delta}");

        // Works across diverse spawner mob types (Skeleton, Spider, Blaze, Pig).
        for &(mob_id, expected_key) in &[
            (MOB_ID_SKELETON, MobTextureKey::Skeleton),
            (MOB_ID_SPIDER, MobTextureKey::Spider),
            (MOB_ID_BLAZE, MobTextureKey::Blaze),
            (MOB_ID_PIG, MobTextureKey::Pig),
        ] {
            let mut mv = Vec::new();
            let mut mi = Vec::new();
            let k = build_spawner_mini_mob_mesh(block_pos, mob_id, 18.0, 12.0, &mut mv, &mut mi);
            assert_eq!(k, expected_key);
            assert_outward_cuboids("SpawnerMiniVariety", &mv, &mi);
        }

        // Verify spin helper matches vanilla (prev + (cur - prev) * pt) * 10.
        assert!((spawner_mob_spin_deg(10.0, 20.0, 0.25) - 125.0).abs() < 1e-5);
    }

    // ------------------------------------------------------------------------
    // 9. Moving Piston (Sliding Head & Pushed Block)
    // ------------------------------------------------------------------------

    #[test]
    fn moving_piston_interpolates_smoothly_along_all_six_faces_extending_and_retracting() {
        let block_pos = [5.0, 70.0, -3.0];
        let uvs = HeldBlockFaceUvs::top_bottom_side(
            [0.0, 0.0, 0.25, 0.25],
            [0.25, 0.0, 0.5, 0.25],
            [0.5, 0.0, 0.75, 0.25],
        );

        for face in Face::ALL {
            assert_eq!(Face::from_index(face as u8), Some(face));
            let n = Vec3::from(face.normal());

            // Extending PushedBlock slides from block_pos - normal (progress=0) to block_pos (progress=1).
            let mut v0 = Vec::new();
            let mut i0 = Vec::new();
            build_moving_piston_mesh(
                block_pos,
                face,
                0.0,
                true,
                MovingPistonPart::PushedBlock,
                &uvs,
                &mut v0,
                &mut i0,
            );
            assert_eq!(v0.len(), MOVING_PISTON_BLOCK_VERTEX_COUNT);
            assert_eq!(i0.len(), MOVING_PISTON_BLOCK_INDEX_COUNT);
            assert_outward_cuboids("MovingPistonBlockStart", &v0, &i0);

            let mut v_mid = Vec::new();
            let mut i_mid = Vec::new();
            build_moving_piston_mesh(
                block_pos,
                face,
                0.5,
                true,
                MovingPistonPart::PushedBlock,
                &uvs,
                &mut v_mid,
                &mut i_mid,
            );

            let mut v1 = Vec::new();
            let mut i1 = Vec::new();
            build_moving_piston_mesh(
                block_pos,
                face,
                1.0,
                true,
                MovingPistonPart::PushedBlock,
                &uvs,
                &mut v1,
                &mut i1,
            );

            let c0 = centroid(&v0);
            let cm = centroid(&v_mid);
            let c1 = centroid(&v1);
            let dest_center = Vec3::from(block_pos) + Vec3::splat(0.5);

            assert!((c0 - (dest_center - n)).length() < 1e-5, "{face:?} c0={c0}");
            assert!((cm - (dest_center - 0.5 * n)).length() < 1e-5, "{face:?} cm={cm}");
            assert!((c1 - dest_center).length() < 1e-5, "{face:?} c1={c1}");

            // Retracting PushedBlock slides from block_pos + normal (progress=0) to block_pos (progress=1).
            let mut r0 = Vec::new();
            let mut ri0 = Vec::new();
            build_moving_piston_mesh(
                block_pos,
                face,
                0.0,
                false,
                MovingPistonPart::PushedBlock,
                &uvs,
                &mut r0,
                &mut ri0,
            );
            assert!((centroid(&r0) - (dest_center + n)).length() < 1e-5);

            // PistonHead emits 2 cuboids (plate + shaft) and transitions short->full arm at progress=0.5.
            let mut h_short_v = Vec::new();
            let mut h_short_i = Vec::new();
            build_moving_piston_mesh(
                block_pos,
                face,
                0.25,
                true,
                MovingPistonPart::PistonHead { sticky: true },
                &uvs,
                &mut h_short_v,
                &mut h_short_i,
            );
            assert_eq!(h_short_v.len(), MOVING_PISTON_HEAD_VERTEX_COUNT);
            assert_eq!(h_short_i.len(), MOVING_PISTON_HEAD_INDEX_COUNT);
            assert_outward_cuboids("MovingPistonHeadShort", &h_short_v, &h_short_i);

            let mut h_long_v = Vec::new();
            let mut h_long_i = Vec::new();
            build_moving_piston_mesh(
                block_pos,
                face,
                0.75,
                true,
                MovingPistonPart::PistonHead { sticky: false },
                &uvs,
                &mut h_long_v,
                &mut h_long_i,
            );
            assert_eq!(h_long_v.len(), MOVING_PISTON_HEAD_VERTEX_COUNT);
            assert_eq!(h_long_i.len(), MOVING_PISTON_HEAD_INDEX_COUNT);
            assert_outward_cuboids("MovingPistonHeadLong", &h_long_v, &h_long_i);

            // Long arm (1.0 block) is strictly 0.25 blocks longer along `normal` than short arm (0.75 blocks).
            let (s_min, s_max) = aabb(&h_short_v[BOX_VERTEX_COUNT..]);
            let (l_min, l_max) = aabb(&h_long_v[BOX_VERTEX_COUNT..]);
            let short_len = (s_max - s_min).dot(n.abs());
            let long_len = (l_max - l_min).dot(n.abs());
            assert!((short_len - 0.75).abs() < 1e-4, "{face:?} short_len={short_len}");
            assert!((long_len - 1.0).abs() < 1e-4, "{face:?} long_len={long_len}");
        }

        // Clamping out-of-range progress keeps values finite and bounded.
        assert_eq!(
            moving_piston_offset(Face::East, 2.5, true),
            moving_piston_offset(Face::East, 1.0, true)
        );
        assert_eq!(
            moving_piston_offset(Face::East, -0.5, true),
            moving_piston_offset(Face::East, 0.0, true)
        );
        assert_eq!(piston_head_front_texture(false), PISTON_HEAD_NORMAL_TEXTURE);
        assert_eq!(piston_head_front_texture(true), PISTON_HEAD_STICKY_TEXTURE);
    }

    // ------------------------------------------------------------------------
    // Batch Appending Across All 9 Builders
    // ------------------------------------------------------------------------

    #[test]
    fn batch_appending_preserves_index_offsets_across_all_nine_builders() {
        let anim = PlayerAnimState {
            limb_swing: 3.2,
            limb_swing_amount: 0.7,
            head_yaw_deg: 15.0,
            head_pitch_deg: -8.0,
            ..Default::default()
        };
        let uvs = HeldBlockFaceUvs::default();
        let mut verts = Vec::new();
        let mut idxs = Vec::new();

        build_spider_eyes_mesh([0.0, 64.0, 0.0], &anim, false, &mut verts, &mut idxs);
        build_enderman_eyes_mesh([2.0, 64.0, 0.0], &anim, false, &mut verts, &mut idxs);
        build_enderman_held_block_mesh([2.0, 64.0, 0.0], &anim, &uvs, &mut verts, &mut idxs);
        build_pig_saddle_mesh([4.0, 64.0, 0.0], &anim, &mut verts, &mut idxs);
        build_mooshroom_mushrooms_mesh(
            [6.0, 64.0, 0.0],
            &anim,
            false,
            [0.0, 0.0, 1.0, 1.0],
            &mut verts,
            &mut idxs,
        );
        build_iron_golem_flower_mesh(
            [8.0, 64.0, 0.0],
            &anim,
            50.0,
            [0.0, 0.0, 1.0, 1.0],
            &mut verts,
            &mut idxs,
        );
        build_stuck_arrow_mesh([10.0, 64.0, 0.0], &anim, 101, 2, &mut verts, &mut idxs);
        build_spawner_mini_mob_mesh([12.0, 64.0, 0.0], MOB_ID_PIG, 4.5, 2.0, &mut verts, &mut idxs);
        build_moving_piston_mesh(
            [14.0, 64.0, 0.0],
            Face::Up,
            0.4,
            true,
            MovingPistonPart::PistonHead { sticky: false },
            &uvs,
            &mut verts,
            &mut idxs,
        );

        assert_valid_general_mesh("AllNineBatched", &verts, &idxs);
        assert_eq!(*idxs.iter().min().unwrap(), 0);
        assert_eq!(*idxs.iter().max().unwrap() as usize, verts.len() - 1);
    }

    #[test]
    fn spider_eyes_flip_180_degrees_on_death_matching_spider_head() {
        let anim = PlayerAnimState {
            head_yaw_deg: 20.0,
            head_pitch_deg: -10.0,
            ..Default::default()
        };
        let dead_var = crate::mobs::MobVariantVisual {
            death_time: 20.0,
            ..Default::default()
        };
        for &(mob_id, is_cave) in &[(MOB_ID_SPIDER, false), (MOB_ID_CAVE_SPIDER, true)] {
            let mut body_v = Vec::new();
            let mut body_i = Vec::new();
            let mut eyes_v = Vec::new();
            let mut eyes_i = Vec::new();
            crate::mobs::build_mob_mesh_with_variant(
                mob_id,
                [2.0, 64.0, -3.0],
                &anim,
                &dead_var,
                &mut body_v,
                &mut body_i,
            );
            build_spider_eyes_mesh_ex(
                [2.0, 64.0, -3.0],
                &anim,
                is_cave,
                20.0,
                &mut eyes_v,
                &mut eyes_i,
            );
            assert_outward_cuboids("SpiderEyesDead180", &eyes_v, &eyes_i);
            let head_c = centroid(&body_v[..BOX_VERTEX_COUNT]);
            let eyes_c = centroid(&eyes_v);
            assert!(
                (head_c - eyes_c).length() < 1e-4,
                "dead spider eyes must flip 180° locked to spider head: {head_c:?} vs {eyes_c:?}"
            );
            // Flipped 180° around y=64.0 places spider head below y=64.0.
            assert!(eyes_c.y < 64.0, "180° flipped spider eyes should be inverted below origin_y: {}", eyes_c.y);
        }
    }

    #[test]
    fn iron_golem_flower_tracks_render_walk_sway_z_rotation() {
        let uv = [0.0, 0.0, 1.0, 1.0];
        let walk_neg = PlayerAnimState {
            limb_swing: 0.5,
            limb_swing_amount: 0.8,
            ..Default::default()
        };
        let walk_pos = PlayerAnimState {
            limb_swing: 7.0,
            limb_swing_amount: 0.8,
            ..Default::default()
        };
        let idle = PlayerAnimState {
            limb_swing: 0.5,
            limb_swing_amount: 0.005, // < 0.01 threshold
            ..Default::default()
        };

        let mut v_idle = Vec::new();
        let mut v_neg = Vec::new();
        let mut v_pos = Vec::new();
        let mut idx = Vec::new();
        build_iron_golem_flower_mesh_ex([0.0, 64.0, 0.0], &idle, 100.0, uv, 0.0, &mut v_idle, &mut idx);
        idx.clear();
        build_iron_golem_flower_mesh_ex([0.0, 64.0, 0.0], &walk_neg, 100.0, uv, 0.0, &mut v_neg, &mut idx);
        idx.clear();
        build_iron_golem_flower_mesh_ex([0.0, 64.0, 0.0], &walk_pos, 100.0, uv, 0.0, &mut v_pos, &mut idx);

        let c_idle = centroid(&v_idle);
        let c_neg = centroid(&v_neg);
        let c_pos = centroid(&v_pos);
        // Idle (< 0.01) stays unswayed at right-arm X ≈ -0.6875; walk_neg and walk_pos sway opposite directions!
        assert!((c_idle.x - (-0.6875)).abs() < 1e-3, "idle flower X={}", c_idle.x);
        assert!(
            (c_neg.x - c_idle.x) * (c_pos.x - c_idle.x) < -0.01,
            "walking flower should sway symmetrically around idle X: neg={}, idle={}, pos={}",
            c_neg.x,
            c_idle.x,
            c_pos.x
        );
    }

    #[test]
    fn spawner_mini_cave_spider_applies_single_0_7_scale_not_double() {
        let mut sp_v = Vec::new();
        let mut sp_i = Vec::new();
        build_spawner_mini_mob_mesh([0.0, 64.0, 0.0], 52, 0.0, 0.0, &mut sp_v, &mut sp_i);
        let mut cs_v = Vec::new();
        let mut cs_i = Vec::new();
        build_spawner_mini_mob_mesh([0.0, 64.0, 0.0], 59, 0.0, 0.0, &mut cs_v, &mut cs_i);
        assert_outward_cuboids("SpawnerCaveSpider", &cs_v, &cs_i);
        let span_x = |verts: &[EntityVertex]| {
            let min = verts.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
            let max = verts.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max);
            max - min
        };
        let ratio = span_x(&cs_v) / span_x(&sp_v);
        assert!(
            (ratio - 0.7).abs() < 1e-4,
            "Cave Spider in spawner must be 0.7× of regular Spider (not double-scaled 0.49×), got {ratio}"
        );
    }

    #[test]
    fn moving_piston_extended_base_has_12px_recessed_cavity() {
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        let uvs = HeldBlockFaceUvs::all([0.0, 0.0, 1.0, 1.0]);
        build_moving_piston_mesh(
            [10.0, 64.0, 20.0],
            Face::East,
            0.5,
            false,
            MovingPistonPart::ExtendedBase,
            &uvs,
            &mut verts,
            &mut indices,
        );
        assert_valid_general_mesh("PistonExtendedBase", &verts, &indices);
        let min_x = verts.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
        let max_x = verts.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max);
        assert!((min_x - 10.0).abs() < 1e-4, "min_x={min_x}");
        assert!(
            (max_x - 10.75).abs() < 1e-4,
            "East-facing retracted piston base must stop at +0.75 (12px cavity), got {max_x}"
        );
    }

    #[test]
    fn moving_piston_head_and_extended_base_use_exact_189_sub_uvs_and_orientations() {
        // Distinct non-overlapping UV tiles so front/back/side are unambiguous:
        // top (front) = [0.0..0.1], bottom (back) = [0.2..0.3], side = [0.5..0.9] x [0.0..1.0]
        let uvs = HeldBlockFaceUvs::top_bottom_side(
            [0.0, 0.0, 0.1, 0.1],
            [0.2, 0.0, 0.3, 0.1],
            [0.5, 0.0, 0.9, 1.0],
        );
        for facing in [
            Face::Down,
            Face::Up,
            Face::North,
            Face::South,
            Face::West,
            Face::East,
        ] {
            // 1. ExtendedBase: 24 verts / 36 indices; side faces must NEVER sample top 4px wooden rim (v < 0.25)!
            let mut bv = Vec::new();
            let mut bi = Vec::new();
            build_moving_piston_mesh(
                [0.0, 64.0, 0.0],
                facing,
                0.5,
                false,
                MovingPistonPart::ExtendedBase,
                &uvs,
                &mut bv,
                &mut bi,
            );
            assert_eq!(bv.len(), BOX_VERTEX_COUNT);
            assert_eq!(bi.len(), BOX_INDEX_COUNT);
            assert_outward_cuboids("ExtendedBase", &bv, &bi);
            for v in &bv {
                if v.uv[0] >= 0.49 {
                    assert!(
                        v.uv[1] >= 0.25 - 1e-5,
                        "ExtendedBase ({facing:?}) side face must crop out top 4px wood collar, got uv={:?}",
                        v.uv
                    );
                }
            }

            // 2. PistonHead: 48 verts / 72 indices; plate collar & arm must ONLY sample top 4px (v <= 0.25)!
            let mut hv = Vec::new();
            let mut hi = Vec::new();
            build_moving_piston_mesh(
                [0.0, 64.0, 0.0],
                facing,
                0.75,
                true,
                MovingPistonPart::PistonHead { sticky: true },
                &uvs,
                &mut hv,
                &mut hi,
            );
            assert_eq!(hv.len(), MOVING_PISTON_HEAD_VERTEX_COUNT);
            assert_eq!(hi.len(), MOVING_PISTON_HEAD_INDEX_COUNT);
            assert_outward_cuboids("PistonHead", &hv, &hi);
            for v in &hv {
                if v.uv[0] >= 0.49 {
                    assert!(
                        v.uv[1] <= 0.25 + 1e-5,
                        "PistonHead ({facing:?}) side/arm must ONLY sample top 4px wood/rod strip, got uv={:?}",
                        v.uv
                    );
                }
            }
        }
    }
}
