//! Exact Minecraft 1.8.9 3D held blocks/items (first-person & third-person),
//! entity ground drop shadows, and 3D-to-screen nametag projection.
//!
//! Geometry, animations, shadow attenuation, and nametag projection follow the decompiled
//! vanilla Minecraft 1.8.9 client:
//! - `net.minecraft.client.renderer.ItemRenderer` (`renderItemInFirstPerson`,
//!   `transformFirstPersonItem`, `doItemUsedTransformations`, `doBlockTransformations`,
//!   `doBowTransformations`, `performDrinking`)
//! - `net.minecraft.client.renderer.entity.layers.LayerHeldItem`
//! - `net.minecraft.client.renderer.entity.Render` (`renderShadow`, `renderShadowSingle`)
//! - `net.minecraft.client.renderer.entity.RendererLivingEntity` (`renderName`, `renderLivingLabel`)

use core::f32::consts::{FRAC_PI_2, PI};
#[cfg(test)]
use core::f32::consts::TAU;
use glam::{Mat4, Vec3};
#[cfg(test)]
use glam::Vec4;

use crate::biped::{DEFAULT_COLOR, ModelBiped, PLAYER_RENDER_SCALE, PlayerAnimState};
use crate::box_mesh::{BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex, MODEL_SCALE, ModelBoxPart};
use crate::first_person::{FirstPersonState, build_first_person_arm_with_sleeve_mesh};
use crate::tile_entities::{
    BANNER_TEX_HEIGHT, BANNER_TEX_WIDTH, CHEST_INDEX_COUNT, CHEST_TEX_HEIGHT, CHEST_TEX_WIDTH,
    CHEST_VERTEX_COUNT, SKULL_INDEX_COUNT, SKULL_TEX_HEIGHT, SKULL_TEX_WIDTH, SKULL_VERTEX_COUNT,
    STANDING_BANNER_INDEX_COUNT, STANDING_BANNER_VERTEX_COUNT,
};

/// Number of vertices emitted for a 3D held block cube (`6 faces * 4 vertices = 24`).
pub const HELD_BLOCK_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;

/// Number of triangle indices emitted for a 3D held block cube (`6 faces * 6 indices = 36`).
pub const HELD_BLOCK_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Pixel grid resolution (`16×16`) used for fallback GPU alpha-cutout 3D extrusion of flat items
/// when raw RGBA sprite pixels are not supplied (matches vanilla 1.7/1.8 16×16 item icons).
pub const EXTRUDED_ITEM_PIXEL_RES: usize = 16;

/// Number of quads emitted for a fallback 16×16 GPU alpha-cutout extruded 3D flat item
/// (`2` front/back faces + `16 * 4` horizontal/vertical pixel-boundary slices = `66` quads).
pub const EXTRUDED_ITEM_QUAD_COUNT: usize = 2 + EXTRUDED_ITEM_PIXEL_RES * 4;

/// Number of vertices emitted for an extruded 3D handheld item (`66 quads * 4 vertices = 264`).
pub const HELD_ITEM_VERTEX_COUNT: usize = EXTRUDED_ITEM_QUAD_COUNT * 4;

/// Number of triangle indices emitted for an extruded 3D handheld item (`66 quads * 6 indices = 396`).
pub const HELD_ITEM_INDEX_COUNT: usize = EXTRUDED_ITEM_QUAD_COUNT * 6;

/// Extrusion thickness of a 2D item sprite in item-local units (`1 / 16 = 0.0625`, spanning
/// `[7.5/16, 8.5/16]` -> `[-1/32, +1/32]` after centering, exact `ItemModelGenerator.func_178394_a`).
pub const HELD_ITEM_THICKNESS: f32 = 1.0 / 16.0;

/// Tiny local Z offset (`±0.001`) applied to the second extruded layer of 2-layer held items
/// (potions, spawn eggs, leather armor, firework stars) to prevent Z-fighting on both front and back faces.
pub const HELD_ITEM_OVERLAY_Z_OFFSET: f32 = 0.001;

/// Classic Minecraft directional face shade for top (`+Y`) faces (applied by `entity.wgsl`).
pub const FACE_SHADE_TOP: f32 = 1.0;
/// Classic Minecraft directional face shade for north/south (`±Z`) faces (applied by `entity.wgsl`).
pub const FACE_SHADE_NORTH_SOUTH: f32 = 0.8;
/// Classic Minecraft directional face shade for east/west (`±X`) faces (applied by `entity.wgsl`).
pub const FACE_SHADE_EAST_WEST: f32 = 0.6;
/// Classic Minecraft directional face shade for bottom (`-Y`) faces (applied by `entity.wgsl`).
pub const FACE_SHADE_BOTTOM: f32 = 0.5;

/// Vanilla 1.8.9 max eating/drinking animation duration in ticks (`32` ticks = 1.6 s).
pub const EAT_MAX_DURATION_TICKS: f32 = 32.0;

/// Vertical lift above `ground_y` for entity ground drop shadows to avoid Z-fighting
/// (exact `Render.renderShadowBlock` `+ 0.015625` = `1 / 64`).
pub const SHADOW_Y_OFFSET: f32 = 1.0 / 64.0;

/// Maximum height above ground (in blocks) at which a drop shadow remains visible (`Render.renderShadowBlock`).
pub const SHADOW_MAX_HEIGHT: f32 = 2.0;

/// Base center alpha of an entity ground drop shadow at ground level under full light
/// (exact `Render.renderShadowBlock`: `(1.0 - height / 2.0) * 0.5 * lightBrightness`).
pub const SHADOW_BASE_ALPHA: f32 = 0.5;

/// Radial segment count for the smooth circular-falloff entity ground shadow disc.
pub const SHADOW_SEGMENTS: usize = 12;

/// Number of vertices emitted per visible entity ground drop shadow (`1 center + 2 rings * 12`).
pub const SHADOW_VERTEX_COUNT: usize = 1 + SHADOW_SEGMENTS * 2;

/// Number of triangle indices emitted per visible entity ground drop shadow (`12 * 3 + 12 * 6`).
pub const SHADOW_INDEX_COUNT: usize = SHADOW_SEGMENTS * 9;

/// Vanilla 1.8.9 nametag height offset above an entity's bounding box top (`+0.5` blocks).
pub const NAMETAG_Y_OFFSET: f32 = 0.5;

/// Vanilla 1.8.9 standing nametag visibility radius in blocks (`RendererLivingEntity.NAME_TAG_RANGE`).
pub const NAMETAG_MAX_DISTANCE: f32 = 64.0;

/// Vanilla 1.8.9 sneaking nametag visibility radius in blocks (`RendererLivingEntity.NAME_TAG_RANGE_SNEAK`).
pub const NAMETAG_SNEAK_MAX_DISTANCE: f32 = 32.0;

/// Vanilla 1.8.9 nametag dark background plate alpha (`0.25`).
pub const NAMETAG_BG_OPACITY: f32 = 0.25;

/// Vanilla 1.8.9 sneaking nametag text opacity (`0x20 / 0xFF = 32.0 / 255.0` from `553648127 = 0x20FFFFFF`).
pub const NAMETAG_SNEAK_TEXT_OPACITY: f32 = 32.0 / 255.0;

/// Identifies which GPU texture sheet to bind when drawing a held-item mesh.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum HeldItemTextureKind {
    /// Player skin texture (`steve.png`, 64×64) — emitted for an empty hand (`item_id <= 0`).
    SteveArm,
    /// Terrain block texture atlas — emitted for 3D block items (`1..=255`) and flat blocks whose
    /// item model samples `textures/blocks/*.png` (torches, flowers, saplings, rails, etc.).
    BlockAtlas,
    /// Item icon texture atlas — emitted for thickness-extruded 2D items (`>= 256`) and block items
    /// whose vanilla 1.8.9 item model samples `textures/items/*.png` (`154` Hopper, `166` Barrier).
    ItemAtlas,
}

/// Per-face normalized atlas UV rectangles `[u0, v0, u1, v1]` for a 3D held block cube.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct HeldBlockFaceUvs {
    /// `+Y` top face UV rectangle `[u0, v0, u1, v1]`.
    pub top: [f32; 4],
    /// `-Y` bottom face UV rectangle `[u0, v0, u1, v1]`.
    pub bottom: [f32; 4],
    /// `-Z` north face UV rectangle `[u0, v0, u1, v1]`.
    pub north: [f32; 4],
    /// `+Z` south face UV rectangle `[u0, v0, u1, v1]`.
    pub south: [f32; 4],
    /// `+X` east face UV rectangle `[u0, v0, u1, v1]`.
    pub east: [f32; 4],
    /// `-X` west face UV rectangle `[u0, v0, u1, v1]`.
    pub west: [f32; 4],
}

impl HeldBlockFaceUvs {
    /// Assigns the same atlas UV rectangle to all 6 cube faces (e.g., stone, planks, dirt).
    #[must_use]
    pub const fn all(uv: [f32; 4]) -> Self {
        Self {
            top: uv,
            bottom: uv,
            north: uv,
            south: uv,
            east: uv,
            west: uv,
        }
    }

    /// Assigns separate top, bottom, and uniform side UV rectangles (e.g., grass, logs, TNT).
    #[must_use]
    pub const fn top_bottom_side(top: [f32; 4], bottom: [f32; 4], side: [f32; 4]) -> Self {
        Self {
            top,
            bottom,
            north: side,
            south: side,
            east: side,
            west: side,
        }
    }
}

impl Default for HeldBlockFaceUvs {
    fn default() -> Self {
        Self::all([0.0, 0.0, 1.0, 1.0])
    }
}

/// Built-in 3D TileEntity item types rendered via `TileEntityItemStackRenderer` (`RenderItem.java:123-128`,
/// `TileEntityItemStackRenderer.java:25-62`) instead of a flat sprite or plain block cube.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BuiltInTileEntity {
    /// Oak Chest (`item_id = 54`, `textures/entity/chest/normal.png`).
    Chest,
    /// Trapped Chest (`item_id = 146`, `textures/entity/chest/trapped.png`).
    TrappedChest,
    /// Ender Chest (`item_id = 130`, `textures/entity/chest/ender.png`).
    EnderChest,
    /// Mob / Player Skull (`item_id = 397`, `ModelSkeletonHead` / `ModelHumanoidHead`).
    Skull,
    /// Standing Banner (`item_id = 425`, `ModelBanner`).
    Banner,
}

/// Returns the [`BuiltInTileEntity`] kind if `item_id` is rendered by vanilla 1.8.9
/// `TileEntityItemStackRenderer` (`54` Chest, `130` Ender Chest, `146` Trapped Chest,
/// `397` Skull, `425` Banner).
#[inline]
#[must_use]
pub const fn builtin_tile_entity_for_item(item_id: i16) -> Option<BuiltInTileEntity> {
    match item_id {
        54 => Some(BuiltInTileEntity::Chest),
        146 => Some(BuiltInTileEntity::TrappedChest),
        130 => Some(BuiltInTileEntity::EnderChest),
        397 => Some(BuiltInTileEntity::Skull),
        425 => Some(BuiltInTileEntity::Banner),
        _ => None,
    }
}

/// Returns `true` if `item_id` uses vanilla 1.8.9 `TileEntityItemStackRenderer` (`54`, `130`,
/// `146`, `397`, `425`).
#[cfg(test)]
#[inline]
#[must_use]
pub(crate) const fn is_builtin_tile_entity_item(item_id: i16) -> bool {
    builtin_tile_entity_for_item(item_id).is_some()
}

/// Builds and appends a held/dropped/framed 3D `ModelChest` (`54` Chest, `146` Trapped Chest,
/// `130` Ender Chest) using exact `RenderItem.java:123-128` (`Ry(180°) * T(-0.5, -0.5, -0.5)`)
/// and `TileEntityItemStackRenderer.java:50-61` + `TileEntityChestRenderer` (`64×64` UVs).
pub fn build_held_chest_mesh(
    transform: Mat4,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let chest_lid = ModelBoxPart::new(
        0,
        0,
        [0.0, -5.0, -14.0],
        [14, 5, 14],
        0.0,
        [1.0, 7.0, 15.0],
    )
    .with_texture_size(CHEST_TEX_WIDTH, CHEST_TEX_HEIGHT);

    let chest_knob = ModelBoxPart::new(
        0,
        0,
        [-1.0, -2.0, -15.0],
        [2, 4, 1],
        0.0,
        [8.0, 7.0, 15.0],
    )
    .with_texture_size(CHEST_TEX_WIDTH, CHEST_TEX_HEIGHT);

    let chest_below = ModelBoxPart::new(
        0,
        19,
        [0.0, 0.0, 0.0],
        [14, 10, 14],
        0.0,
        [1.0, 6.0, 1.0],
    )
    .with_texture_size(CHEST_TEX_WIDTH, CHEST_TEX_HEIGHT);

    // RenderItem.java:123-128 (`Ry(180°) * T(-0.5, -0.5, -0.5)`) composed with
    // TileEntityChestRenderer at (0, 0, 0), facing=3 (yaw=0): `T(0, 1, 1) * S(1, -1, -1)`.
    let chest_mat = transform
        * Mat4::from_scale(Vec3::new(-1.0, 1.0, -1.0))
        * Mat4::from_translation(Vec3::new(-0.5, 0.5, 0.5))
        * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0));

    vertices.reserve(CHEST_VERTEX_COUNT);
    indices.reserve(CHEST_INDEX_COUNT);

    chest_lid.append_mesh(chest_mat, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    chest_knob.append_mesh(chest_mat, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    chest_below.append_mesh(chest_mat, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
}

/// Builds and appends a held/dropped/framed 3D `ModelSkeletonHead` / `ModelHumanoidHead` (`397`)
/// using exact `RenderItem.java:123-128` (`Ry(180°) * T(-0.5, -0.5, -0.5)`) and
/// `TileEntityItemStackRenderer.java:37-45` + `TileEntitySkullRenderer.renderSkull`.
///
/// - `skull_type`: `0` Skeleton (`64×32`), `1` Wither Skeleton (`64×32`), `2` Zombie (`64×64` + hat),
///   `3` Player (`64×64` + hat), `4` Creeper (`64×32`).
pub fn build_held_skull_mesh(
    transform: Mat4,
    skull_type: u8,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let skull_mat = transform
        * Mat4::from_scale(Vec3::new(-1.0, 1.0, -1.0))
        * Mat4::from_translation(Vec3::new(0.0, -0.5, 0.0))
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
    append_skull_parts(skull_mat, PI, skull_type, vertices, indices);
}

/// The five skull JSONs specify first-person Y rotation -180 and scale 0.55.
/// RenderItem's 180 degrees cancels that rotation. TileEntityItemStackRenderer
/// scales only the skull by two, after the half-block downward translation.
pub fn build_first_person_skull_mesh(
    transform: Mat4,
    skull_type: u8,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let skull_mat = transform
        * Mat4::from_scale(Vec3::splat(0.55))
        * Mat4::from_translation(Vec3::new(0.0, -0.5, 0.0))
        * Mat4::from_scale(Vec3::new(-2.0, -2.0, 2.0));
    append_skull_parts(skull_mat, 0.0, skull_type, vertices, indices);
}

fn append_skull_parts(
    skull_mat: Mat4,
    yaw: f32,
    skull_type: u8,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let is_humanoid = skull_type == 2 || skull_type == 3;
    let tex_h = if is_humanoid { 64.0 } else { SKULL_TEX_HEIGHT };

    let mut head = ModelBoxPart::new(
        0,
        0,
        [-4.0, -8.0, -4.0],
        [8, 8, 8],
        0.0,
        [0.0, 0.0, 0.0],
    )
    .with_texture_size(SKULL_TEX_WIDTH, tex_h);
    head.rotate_y = yaw;

    vertices.reserve(if is_humanoid {
        2 * SKULL_VERTEX_COUNT
    } else {
        SKULL_VERTEX_COUNT
    });
    indices.reserve(if is_humanoid {
        2 * SKULL_INDEX_COUNT
    } else {
        SKULL_INDEX_COUNT
    });

    head.append_mesh(skull_mat, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    if is_humanoid {
        let mut hat = ModelBoxPart::new(
            32,
            0,
            [-4.0, -8.0, -4.0],
            [8, 8, 8],
            0.25,
            [0.0, 0.0, 0.0],
        )
        .with_texture_size(SKULL_TEX_WIDTH, 64.0);
        hat.rotate_y = yaw;
        hat.append_mesh(skull_mat, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    }
}

/// Builds and appends a held/dropped/framed 3D `ModelBanner` (`425`) using exact
/// `RenderItem.java:123-128` (`Ry(180°) * T(-0.5, -0.5, -0.5)`) and
/// `TileEntityItemStackRenderer.java:25-32` + `TileEntityBannerRenderer` (world == null -> no sway).
pub fn build_held_banner_mesh(
    transform: Mat4,
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    append_banner_parts(transform, 0.0, color, vertices, indices);
}

/// The first-person camera rotates the banner by 225 degrees. The item
/// renderer supplies zero world time and zero partial ticks, so the cloth
/// retains the small angle at cos(0) while the pole and crossbar stay rigid.
pub fn build_first_person_banner_mesh(
    transform: Mat4,
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let display = transform * crate::box_mesh::fast_rot_y(225.0_f32.to_radians());
    let pitch = (-0.0125_f32 + 0.01_f32) * PI;
    append_banner_parts(display, pitch, color, vertices, indices);
}

fn append_banner_parts(
    transform: Mat4,
    pitch: f32,
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    const SIGN_BANNER_SCALE: f32 = 2.0 / 3.0;
    let mut banner_slate = ModelBoxPart::new(
        0,
        0,
        [-10.0, 0.0, -2.0],
        [20, 40, 1],
        0.0,
        [0.0, -32.0, 0.0],
    )
    .with_texture_size(BANNER_TEX_WIDTH, BANNER_TEX_HEIGHT);
    banner_slate.rotate_x = pitch;

    let banner_stand = ModelBoxPart::new(
        44,
        0,
        [-1.0, -30.0, -1.0],
        [2, 42, 2],
        0.0,
        [0.0, 0.0, 0.0],
    )
    .with_texture_size(BANNER_TEX_WIDTH, BANNER_TEX_HEIGHT);

    let banner_top = ModelBoxPart::new(
        0,
        42,
        [-10.0, -32.0, -1.0],
        [20, 2, 2],
        0.0,
        [0.0, 0.0, 0.0],
    )
    .with_texture_size(BANNER_TEX_WIDTH, BANNER_TEX_HEIGHT);

    // RenderItem.java:123-128 (`Ry(180°) * T(-0.5, -0.5, -0.5)`) composed with
    // TileEntityBannerRenderer standing at (0, 0, 0), yaw=0: `T(0.5, 0.75 * 2/3, 0.5) * S(2/3, -2/3, -2/3)`.
    let banner_mat = transform
        * Mat4::from_scale(Vec3::new(-1.0, 1.0, -1.0))
        * Mat4::from_translation(Vec3::new(0.0, 0.75 * SIGN_BANNER_SCALE - 0.5, 0.0))
        * Mat4::from_scale(Vec3::new(
            SIGN_BANNER_SCALE,
            -SIGN_BANNER_SCALE,
            -SIGN_BANNER_SCALE,
        ));

    vertices.reserve(STANDING_BANNER_VERTEX_COUNT);
    indices.reserve(STANDING_BANNER_INDEX_COUNT);

    banner_slate.append_mesh(banner_mat, MODEL_SCALE, color, vertices, indices);
    banner_stand.append_mesh(banner_mat, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    banner_top.append_mesh(banner_mat, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
}

/// Returns `true` if `item_id` is a vanilla 1.8.9 non-cube (2D/cross/flat) block (`1..=255`)
/// that renders as an extruded flat sprite (`builtin/generated`) rather than a `1×1×1` cube
/// in first-person and third-person hand rendering.
#[inline]
#[must_use]
pub const fn is_flat_block_item(item_id: i16) -> bool {
    matches!(
        item_id,
        6 // saplings
        | 27 | 28 | 66 | 157 // rails (powered, detector, normal, activator)
        | 30 // cobweb
        | 31 | 32 // tallgrass, fern, deadbush
        | 37 | 38 | 175 // flowers (dandelion, poppy/variants, double_plant)
        | 39 | 40 // brown & red mushrooms
        | 50 | 75 | 76 // torches & redstone torches
        | 65 // ladder
        | 69 // lever
        | 101 | 102 | 160 // iron bars, glass pane, stained glass pane
        | 106 // vines
        | 111 // lily pad
        | 131 // tripwire hook
        | 154 // hopper (uses builtin/generated items/hopper.png in vanilla 1.8.9)
        | 166 // barrier
    )
}

/// Returns `true` if `item_id` is a Minecraft 1.8.9 3D full-cube block item (`1..=255` excluding
/// non-cube flat/cross blocks such as torches, flowers, saplings, rails, panes, and vines).
#[inline]
#[must_use]
pub const fn is_block_item(item_id: i16) -> bool {
    item_id >= 1 && item_id <= 255 && !is_flat_block_item(item_id)
}

/// Returns `true` if `item_id` renders as an extruded 2D/flat sprite (`>= 256` or a flat/cross block).
#[inline]
#[must_use]
pub const fn is_flat_item(item_id: i16) -> bool {
    item_id >= 256 || is_flat_block_item(item_id)
}

/// Returns `true` if `item_id` samples the `ItemAtlas` (`textures/items/*.png`) rather than the
/// `BlockAtlas` (`textures/blocks/*.png`) in vanilla Minecraft 1.8.9:
/// - All standard items (`item_id >= 256`), PLUS
/// - Block items `154` (Hopper, `models/item/hopper.json` -> `items/hopper.png`) and
///   `166` (Barrier, `models/item/barrier.json` -> `items/barrier.png`).
#[inline]
#[must_use]
pub const fn item_uses_item_atlas(item_id: i16) -> bool {
    item_id >= 256 || matches!(item_id, 154 | 166)
}

/// Returns `true` if `item_id` uses the vanilla 1.8.9 `handheld_rod` display orientation
/// (fishing rod `346`, carrot on a stick `398`).
#[inline]
#[must_use]
pub const fn is_handheld_rod_item(item_id: i16) -> bool {
    matches!(item_id, 346 | 398)
}

/// Returns `true` if `item_id` is a vanilla 1.8.9 two-layer tinted held item
/// (leather armor `298..=301`, potions `373`, spawn eggs `383`, firework star `402`).
#[cfg(test)]
#[inline]
#[must_use]
const fn is_two_layer_item(item_id: i16) -> bool {
    matches!(item_id, 298..=301 | 373 | 383 | 402)
}

/// Returns `true` if `item_id` is a Minecraft 1.8.9 sword (`wood/stone/iron/gold/diamond`).
#[inline]
#[must_use]
pub const fn is_sword_item(item_id: i16) -> bool {
    matches!(item_id, 267 | 268 | 272 | 276 | 283)
}

/// Returns `true` if `item_id` is a Minecraft 1.8.9 bow (`261`).
#[inline]
#[must_use]
pub const fn is_bow_item(item_id: i16) -> bool {
    item_id == 261
}

/// Returns `true` if `item_id` uses the handheld tool/weapon grip in third-person rendering
/// (swords, pickaxes, axes, shovels, hoes, bow, stick, fishing rod, bone, blaze rod).
#[inline]
#[must_use]
pub const fn is_handheld_tool_or_weapon(item_id: i16) -> bool {
    is_sword_item(item_id)
        || is_bow_item(item_id)
        || matches!(
            item_id,
            256..=258 // iron shovel/pickaxe/axe
            | 269..=271 // wood shovel/pickaxe/axe
            | 273..=275 // stone shovel/pickaxe/axe
            | 277..=279 // diamond shovel/pickaxe/axe
            | 280 // stick
            | 284..=286 // gold shovel/pickaxe/axe
            | 290..=294 // hoes
            | 346 // fishing rod
            | 352 // bone
            | 369 // blaze rod
            | 398 // carrot on a stick
        )
}

/// Complete Minecraft 1.8.9 first-person held item state for `ItemRenderer.renderItemInFirstPerson`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FirstPersonHeldItemState {
    /// Per-action classic pose, selected by the client for this frame.
    pub classic_pose: bool,
    /// Vanilla 1.8.9 item/block ID (`<= 0` = bare arm, `1..=255` = 3D block, `>= 256` = extruded item).
    pub item_id: i16,
    /// Attack/interact swing progress in `0.0..=1.0` (`swingProgress`).
    pub swing_progress: f32,
    /// Hotbar equip-raise progress in `0.0..=1.0` (`0.0` = lowered, `1.0` = fully equipped).
    pub equip_progress: f32,
    /// Whether the player is performing the 1.8.9 RMB sword block-hit pose (`doBlockTransformations`).
    pub is_blocking_sword: bool,
    /// Bow pull-back progress in `0.0..=1.0` (`0.0` = idle, `> 0.0` = pulling with tremble).
    pub bow_pull_progress: f32,
    /// Remaining ticks for food/potion eating bobbing (`0.0` = not eating, `0.0..=32.0` = active).
    pub eat_ticks_remaining: f32,
    /// Continuous tick counter driving smooth full-draw bow trembling while held at `bow_pull_progress == 1.0`.
    pub age_in_ticks: f32,
    /// Per-face block atlas UVs used when `item_id` is in `1..=255`.
    pub block_uvs: HeldBlockFaceUvs,
    /// Item atlas UV rectangle `[u0, v0, u1, v1]` used when `item_id >= 256`.
    pub item_uv: [f32; 4],
    /// Base RGBA vertex tint multiplier (defaults to opaque white `[1.0, 1.0, 1.0, 1.0]`).
    pub tint: [f32; 4],
    /// Optional separate RGBA tint for the `+Y` top face of 3D blocks (e.g., grass biome tint).
    pub top_face_tint: Option<[f32; 4]>,
    /// Optional RGB tint multiplier for layer 0 (defaults to `[1.0, 1.0, 1.0]`; e.g., potion liquid,
    /// spawn egg base, leather armor dye color).
    pub tint_rgb: [f32; 3],
    /// Optional second extruded layer UV rectangle `[u0, v0, u1, v1]` for 2-layer items
    /// (potions `373` glass bottle overlay, spawn eggs `383` spots, leather armor `298..=301`,
    /// firework star `402`). Emitted at `±0.001` Z offset around layer 0 when `Some`.
    pub overlay_uv: Option<[f32; 4]>,
    /// RGB tint multiplier for the second extruded overlay layer (defaults to `[1.0, 1.0, 1.0]`).
    pub overlay_tint_rgb: [f32; 3],
}

impl Default for FirstPersonHeldItemState {
    fn default() -> Self {
        Self {
            classic_pose: false,
            item_id: 0,
            swing_progress: 0.0,
            equip_progress: 1.0,
            is_blocking_sword: false,
            bow_pull_progress: 0.0,
            eat_ticks_remaining: 0.0,
            age_in_ticks: 0.0,
            block_uvs: HeldBlockFaceUvs::default(),
            item_uv: [0.0, 0.0, 1.0, 1.0],
            tint: DEFAULT_COLOR,
            top_face_tint: None,
            tint_rgb: [1.0, 1.0, 1.0],
            overlay_uv: None,
            overlay_tint_rgb: [1.0, 1.0, 1.0],
        }
    }
}

/// Exact `ItemRenderer.doItemUsedTransformations(swingProgress)`.
#[inline]
fn do_item_used_transformations(swing: f32) -> Mat4 {
    let sqrt_swing = swing.sqrt();
    let tx = -0.4 * crate::box_mesh::fast_sin_f32(sqrt_swing * PI);
    let ty = 0.2 * crate::box_mesh::fast_sin_f32(sqrt_swing * PI * 2.0);
    let tz = -0.2 * crate::box_mesh::fast_sin_f32(swing * PI);
    Mat4::from_translation(Vec3::new(tx, ty, tz))
}

/// Exact `ItemRenderer.transformFirstPersonItem(equipDrop, swingProgress)`.
#[inline]
fn transform_first_person_item(equip_drop: f32, swing: f32) -> Mat4 {
    let f = crate::box_mesh::fast_sin_f32(swing * swing * PI);
    let f1 = crate::box_mesh::fast_sin_f32(swing.sqrt() * PI);

    Mat4::from_translation(Vec3::new(0.56, -0.52 + equip_drop * -0.6, -0.719_999_97))
        * crate::box_mesh::fast_rot_y((45.0 + f * -20.0).to_radians())
        * crate::box_mesh::fast_rot_z((f1 * -20.0).to_radians())
        * crate::box_mesh::fast_rot_x((f1 * -80.0).to_radians())
        * Mat4::from_scale(Vec3::splat(0.4))
}

/// Exact `ItemRenderer.doBlockTransformations()`.
#[inline]
fn do_block_transformations() -> Mat4 {
    Mat4::from_translation(Vec3::new(-0.5, 0.2, 0.0))
        * crate::box_mesh::fast_rot_y(30.0_f32.to_radians())
        * crate::box_mesh::fast_rot_x((-80.0_f32).to_radians())
        * crate::box_mesh::fast_rot_y(60.0_f32.to_radians())
}

/// Exact `ItemRenderer.doBowTransformations` pull-back stretch and tremble.
#[inline]
fn do_bow_transformations(bow_pull_progress: f32, age_in_ticks: f32) -> Mat4 {
    let p = bow_pull_progress.clamp(0.0, 1.0);
    // Single 1.8.9 bow draw curve: (p^2 + 2p) / 3, clamped to 1.0 (`ItemRenderer.java:240-241`).
    let f1 = ((p * p + p * 2.0) / 3.0).clamp(0.0, 1.0);

    let mut m = crate::box_mesh::fast_rot_z((-18.0_f32).to_radians())
        * crate::box_mesh::fast_rot_y((-12.0_f32).to_radians())
        * crate::box_mesh::fast_rot_x((-8.0_f32).to_radians())
        * Mat4::from_translation(Vec3::new(-0.9, 0.2, 0.0));

    if f1 > 0.1 {
        // Exact `ItemRenderer.java:245`: `MathHelper.sin((drawTicks - 0.1F) * 1.3F) * (f1 - 0.1F)`
        let draw_ticks = if age_in_ticks > 0.0 {
            age_in_ticks
        } else {
            p * 20.0
        };
        let tremble = crate::box_mesh::fast_sin_f32((draw_ticks - 0.1) * 1.3) * (f1 - 0.1);
        m *= Mat4::from_translation(Vec3::new(0.0, tremble * 0.01, 0.0));
    }

    m *= Mat4::from_translation(Vec3::new(0.0, 0.0, f1 * 0.1));
    m *= Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 + f1 * 0.2));
    m
}

/// Exact `ItemRenderer.performDrinking` food/potion eating bobbing transform.
#[inline]
fn perform_drinking_transform(eat_ticks_remaining: f32) -> Mat4 {
    let f = eat_ticks_remaining.max(0.0);
    let f1 = (f / EAT_MAX_DURATION_TICKS).clamp(0.0, 1.0);
    let bob_y = if f1 >= 0.8 {
        0.0
    } else {
        (crate::box_mesh::fast_cos_f32(f / 4.0 * PI) * 0.1).abs()
    };
    let f3 = 1.0 - f1.powf(27.0);

    Mat4::from_translation(Vec3::new(f3 * 0.6, bob_y + f3 * -0.5, 0.0))
        * crate::box_mesh::fast_rot_y((f3 * 90.0).to_radians())
        * crate::box_mesh::fast_rot_x((f3 * 10.0).to_radians())
        * crate::box_mesh::fast_rot_z((f3 * 30.0).to_radians())
}

/// Exact 1.8.9 `firstperson` display transform for `builtin/generated` 2D/extruded items:
/// - `RenderItem.preTransform`: `S(2.0)` for non-3D (`!isGui3d()`) items
/// - `ItemCameraTransforms.applyTransform(FIRST_PERSON)` (`diamond_sword.json` / `apple.json` /
///   `bow.json`): `T(0, 4/16, 2/16) * Ry(-135°) * Rx(0°) * Rz(+25°) * S(1.7)`
/// - `RenderItem.renderItem`: `S(0.5)` around the centered `[-0.5, +0.5]` item model
#[inline]
fn first_person_flat_item_display_transform() -> Mat4 {
    apply_vanilla_item_camera_transform([0.0, 4.0, 2.0], [0.0, -135.0, 25.0], [1.7, 1.7, 1.7])
}

/// Exact 1.8.9 `firstperson` display transform for `handheld_rod` items (`fishing_rod.json` and
/// `carrot_on_a_stick.json`): `T(0, 4/16, 2/16) * Ry(+45°) * Rx(0°) * Rz(+25°) * S(1.7)`,
/// flipping the sprite 180° around Y relative to swords so the rod projects forward out of the hand.
#[inline]
fn first_person_handheld_rod_display_transform() -> Mat4 {
    apply_vanilla_item_camera_transform([0.0, 4.0, 2.0], [0.0, 45.0, 25.0], [1.7, 1.7, 1.7])
}

/// Computes the camera-space (view-space) model matrix for a held block (`1..=255`) or
/// extruded 2D item (`>= 256` or flat/cross block) using exact Minecraft 1.8.9
/// `ItemRenderer.renderItemInFirstPerson` animations (equip raise, LMB swing arc,
/// sword block-hit + swing, bow pull-back tremble, and food/potion eating bob).
#[must_use]
pub fn first_person_held_item_transform(state: &FirstPersonHeldItemState) -> Mat4 {
    let swing = state.swing_progress.clamp(0.0, 1.0);
    let equip_drop = 1.0 - state.equip_progress.clamp(0.0, 1.0);

    let use_swing = if state.classic_pose { swing } else { 0. };
    let base = if state.classic_pose && state.is_blocking_sword {
        // Keep the guard high and shorten the downward part of the block-hit arc.
        Mat4::from_translation(Vec3::new(-0.04, 0.065, 0.04))
            * transform_first_person_item(equip_drop * 0.6, swing * (2. - swing))
            * do_block_transformations()
    } else if state.classic_pose && state.eat_ticks_remaining > 0. {
        let bob = (state.eat_ticks_remaining * PI * 0.25).cos().abs() * 0.045;
        Mat4::from_translation(Vec3::new(-0.045, bob, -0.035))
            * perform_drinking_transform(state.eat_ticks_remaining)
            * transform_first_person_item(equip_drop, use_swing)
    } else if state.eat_ticks_remaining > 0.0 {
        // Exact ItemRenderer.java case EAT/DRINK: performDrinking + transformFirstPersonItem(equipDrop, 0.0).
        perform_drinking_transform(state.eat_ticks_remaining)
            * transform_first_person_item(equip_drop, 0.0)
    } else if state.is_blocking_sword {
        // Exact 1.8.9 case BLOCK (`transformFirstPersonItem(equipDrop, 0) * doBlockTransformations()`)
        // extended with authentic 1.7/1.8.9 PvP simultaneous swing-while-blocking when `swing > 0`
        // (passes `swing` into `transformFirstPersonItem`, without `doItemUsedTransformations`).
        transform_first_person_item(equip_drop, swing) * do_block_transformations()
    } else if state.bow_pull_progress > 0.0 {
        let grip = if state.classic_pose {
            Mat4::from_translation(Vec3::new(-0.09, 0.035, -0.08)) * Mat4::from_rotation_z(0.08)
        } else {
            Mat4::IDENTITY
        };
        grip * transform_first_person_item(equip_drop, use_swing)
            * do_bow_transformations(state.bow_pull_progress, state.age_in_ticks)
    } else {
        do_item_used_transformations(swing) * transform_first_person_item(equip_drop, swing)
    };

    if state.classic_pose && state.item_id == 346 {
        base * first_person_flat_item_display_transform()
    } else if is_handheld_rod_item(state.item_id) {
        base * first_person_handheld_rod_display_transform()
    } else if is_flat_item(state.item_id) {
        base * first_person_flat_item_display_transform()
    } else {
        // Exact vanilla 1.8.9 `models/item/{daylight_detector,trapdoor,snow_layer,*_carpet}.json`
        // `display.firstperson` vertical lift so thin slabs/carpets/snow sit cleanly in view.
        let thin_lift_px = match state.item_id {
            78 | 171 => 5.25,          // snow_layer, carpet
            96 | 151 | 167 | 178 => 5.0, // trapdoor, daylight_detector, iron_trapdoor, inverted
            _ => 0.0,
        };
        if thin_lift_px > 0.0 {
            // ItemRenderer's 2x model scale precedes the camera transform.
            // RenderItem cancels that scale only after applying the translation.
            base * Mat4::from_translation(Vec3::new(0.0, thin_lift_px * MODEL_SCALE * 2.0, 0.0))
        } else if matches!(state.item_id, 107 | 183..=187) {
            base * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2)
        } else {
            base
        }
    }
}

/// Multiplies an RGBA tint by an RGB multiplier while preserving alpha.
#[inline]
fn mul_tint_rgb(tint: [f32; 4], rgb: [f32; 3]) -> [f32; 4] {
    [
        tint[0] * rgb[0],
        tint[1] * rgb[1],
        tint[2] * rgb[2],
        tint[3],
    ]
}

/// Appends a shaded, outward-CCW textured axis-aligned box spanning `[-half..+half]` transformed
/// by `transform`. Each face receives its own UV rectangle `[u0, v0, u1, v1]` and vertex color.
fn append_shaded_box(
    half: Vec3,
    transform: Mat4,
    face_uvs: [[f32; 4]; 6],
    face_colors: [[f32; 4]; 6],
    visible_faces: u8,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let hx = half.x;
    let hy = half.y;
    let hz = half.z;

    // 6 faces in canonical order: [0] +Y Top, [1] -Y Bottom, [2] +Z South, [3] -Z North, [4] +X East, [5] -X West.
    // All quads are wound CCW when viewed from outside (+normal direction).
    let face_corners: [[Vec3; 4]; 6] = [
        // +Y Top
        [
            Vec3::new(-hx, hy, -hz),
            Vec3::new(-hx, hy, hz),
            Vec3::new(hx, hy, hz),
            Vec3::new(hx, hy, -hz),
        ],
        // -Y Bottom
        [
            Vec3::new(-hx, -hy, hz),
            Vec3::new(-hx, -hy, -hz),
            Vec3::new(hx, -hy, -hz),
            Vec3::new(hx, -hy, hz),
        ],
        // +Z South (front of extruded item)
        [
            Vec3::new(-hx, hy, hz),
            Vec3::new(-hx, -hy, hz),
            Vec3::new(hx, -hy, hz),
            Vec3::new(hx, hy, hz),
        ],
        // -Z North (back of extruded item)
        [
            Vec3::new(hx, hy, -hz),
            Vec3::new(hx, -hy, -hz),
            Vec3::new(-hx, -hy, -hz),
            Vec3::new(-hx, hy, -hz),
        ],
        // +X East
        [
            Vec3::new(hx, hy, hz),
            Vec3::new(hx, -hy, hz),
            Vec3::new(hx, -hy, -hz),
            Vec3::new(hx, hy, -hz),
        ],
        // -X West
        [
            Vec3::new(-hx, hy, -hz),
            Vec3::new(-hx, -hy, -hz),
            Vec3::new(-hx, -hy, hz),
            Vec3::new(-hx, hy, hz),
        ],
    ];

    vertices.reserve(BOX_VERTEX_COUNT);
    indices.reserve(BOX_INDEX_COUNT);

    for face_idx in 0..6 {
        if visible_faces & (1 << face_idx) == 0 {
            continue;
        }
        let [ua, v0, ub, v1] = face_uvs[face_idx];
        let uvs = [[ua, v0], [ua, v1], [ub, v1], [ub, v0]];

        let world_pos = [
            transform.transform_point3(face_corners[face_idx][0]),
            transform.transform_point3(face_corners[face_idx][1]),
            transform.transform_point3(face_corners[face_idx][2]),
            transform.transform_point3(face_corners[face_idx][3]),
        ];

        let edge1 = world_pos[1] - world_pos[0];
        let edge2 = world_pos[2] - world_pos[0];
        let normal = edge1.cross(edge2).normalize_or_zero().to_array();
        let color = face_colors[face_idx];

        let base = vertices.len() as u32;
        for i in 0..4 {
            vertices.push(EntityVertex {
                pos: world_pos[i].to_array(),
                uv: uvs[i],
                normal,
                color,
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Maps a pixel-space UV sub-rectangle `[px0, py0, px1, py1]` in `[0..16]` into a normalized
/// block atlas tile `[u0, v0, u1, v1]`.
#[inline]
pub(crate) fn crop_tile_uv(tile: [f32; 4], px_uv: [f32; 4]) -> [f32; 4] {
    let [u0, v0, u1, v1] = tile;
    let du = u1 - u0;
    let dv = v1 - v0;
    [
        u0 + du * (px_uv[0] / 16.0),
        v0 + dv * (px_uv[1] / 16.0),
        u0 + du * (px_uv[2] / 16.0),
        v0 + dv * (px_uv[3] / 16.0),
    ]
}

/// Returns the exact vanilla 1.8.9 `[from_px, to_px]` cuboid bounds (in `[0..16]` block pixels)
/// for single-box 3D block items (`1..=255`). Full cubes return `([0, 0, 0], [16, 16, 16])`,
/// while partial-height blocks match their vanilla `models/block/*.json` dimensions so top faces
/// sit flush on the sides with zero transparent hollow gaps (e.g., Enchanting Table `116` is
/// `16×12×16` with side UVs `v: 4..16` matching `enchanting_table_base.json`).
#[must_use]
pub const fn held_block_bounds_px(item_id: i16) -> ([f32; 3], [f32; 3]) {
    match item_id {
        116 => ([0.0, 0.0, 0.0], [16.0, 12.0, 16.0]),             // enchanting_table (0..0.75)
        44 | 126 | 182 => ([0.0, 0.0, 0.0], [16.0, 8.0, 16.0]),   // slabs (0..0.5)
        151 | 178 => ([0.0, 0.0, 0.0], [16.0, 6.0, 16.0]),        // daylight_detector (0..0.375)
        120 => ([0.0, 0.0, 0.0], [16.0, 13.0, 16.0]),             // end_portal_frame (0..0.8125)
        171 => ([0.0, 0.0, 0.0], [16.0, 1.0, 16.0]),              // carpet (0..0.0625)
        78 => ([0.0, 0.0, 0.0], [16.0, 2.0, 16.0]),               // snow_layer (0..0.125)
        96 | 167 => ([0.0, 0.0, 0.0], [16.0, 3.0, 16.0]),         // trapdoors (0..0.1875)
        70 | 72 | 147 | 148 => ([1.0, 6.0, 1.0], [15.0, 10.0, 15.0]), // pressure_plates (0..0.0625)
        92 => ([1.0, 0.0, 1.0], [15.0, 8.0, 15.0]),               // cake (0..0.5)
        81 => ([0.0, 0.0, 0.0], [16.0, 16.0, 16.0]),              // cactus outer bounds
        77 | 143 => ([5.0, 6.0, 6.0], [11.0, 10.0, 10.0]),        // buttons (button_inventory.json)
        26 => ([0.0, 0.0, 0.0], [16.0, 9.0, 16.0]),               // bed (0..0.5625)
        60 => ([0.0, 0.0, 0.0], [16.0, 15.0, 16.0]),              // farmland (0..0.9375)
        54 | 130 | 146 => ([1.0, 0.0, 1.0], [15.0, 14.0, 15.0]),  // chests (0..0.875)
        117 => ([1.0, 0.0, 1.0], [15.0, 2.0, 15.0]),              // brewing_stand base (0..0.125)
        _ => ([0.0, 0.0, 0.0], [16.0, 16.0, 16.0]),               // full 16×16×16 cube
    }
}

/// Appends one vanilla `[from_px..to_px]` block element cuboid centered in `[-0.5, +0.5]^3` with
/// exact Minecraft 1.8.9 face UV cropping (`v: (16 - to.y)..(16 - from.y)` on sides).
#[allow(clippy::too_many_arguments)]
fn append_held_block_element(
    from_px: [f32; 3],
    to_px: [f32; 3],
    transform: Mat4,
    uvs: &HeldBlockFaceUvs,
    top_color: [f32; 4],
    base_color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    append_held_block_faces(
        from_px, to_px, transform, uvs, top_color, base_color, ALL_FACES, vertices, indices,
    );
}

// Face order matches append_shaded_box.
const VERTICAL: u8 = 0b00_00_11;
const NORTH_SOUTH: u8 = 0b00_11_00;
const EAST_WEST: u8 = 0b11_00_00;
const ALL_FACES: u8 = VERTICAL | NORTH_SOUTH | EAST_WEST;

#[allow(clippy::too_many_arguments)]
fn append_held_block_faces(
    from_px: [f32; 3],
    to_px: [f32; 3],
    transform: Mat4,
    uvs: &HeldBlockFaceUvs,
    top_color: [f32; 4],
    base_color: [f32; 4],
    visible_faces: u8,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let [fx, fy, fz] = from_px;
    let [tx, ty, tz] = to_px;
    let center = Vec3::new(
        (fx + tx) * (0.5 * MODEL_SCALE) - 0.5,
        (fy + ty) * (0.5 * MODEL_SCALE) - 0.5,
        (fz + tz) * (0.5 * MODEL_SCALE) - 0.5,
    );
    let half = Vec3::new(
        (tx - fx) * (0.5 * MODEL_SCALE),
        (ty - fy) * (0.5 * MODEL_SCALE),
        (tz - fz) * (0.5 * MODEL_SCALE),
    );
    let elem_transform = if center == Vec3::ZERO {
        transform
    } else {
        transform * Mat4::from_translation(center)
    };

    // Fence crossbars extend past the voxel but use only their own atlas tile.
    let fz = fz.max(0.0);
    let tz = tz.min(16.0);
    let face_uvs = [
        crop_tile_uv(uvs.top, [fx, fz, tx, tz]),                         // +Y Top
        crop_tile_uv(uvs.bottom, [fx, 16.0 - tz, tx, 16.0 - fz]),        // -Y Bottom
        crop_tile_uv(uvs.south, [fx, 16.0 - ty, tx, 16.0 - fy]),         // +Z South
        crop_tile_uv(uvs.north, [16.0 - tx, 16.0 - ty, 16.0 - fx, 16.0 - fy]), // -Z North
        crop_tile_uv(uvs.east, [16.0 - tz, 16.0 - ty, 16.0 - fz, 16.0 - fy]),  // +X East
        crop_tile_uv(uvs.west, [fz, 16.0 - ty, tz, 16.0 - fy]),          // -X West
    ];
    let face_colors = [
        top_color,
        base_color,
        base_color,
        base_color,
        base_color,
        base_color,
    ];
    append_shaded_box(
        half,
        elem_transform,
        face_uvs,
        face_colors,
        visible_faces,
        vertices,
        indices,
    );
}

/// Appends the exact Minecraft 1.8.9 3D block geometry for `item_id` (full `16×16×16` cube,
/// partial-height closed box such as Enchanting Table `16×12×16` / slabs `16×8×16` / carpet
/// `16×1×16` / daylight detector `16×6×16` / end portal frame `16×13×16` / snow `16×2×16`, or
/// 4-part Anvil `145` from `anvil.json`). Vertex RGB stays neutral (`tint * tint_rgb`) so
/// `entity.wgsl` applies `mc_directional_shade(in.normal)` exactly once without double-darkening.
#[allow(clippy::too_many_arguments)]
pub(crate) fn append_held_block_for_item_id(
    item_id: i16,
    transform: Mat4,
    uvs: &HeldBlockFaceUvs,
    tint: [f32; 4],
    top_face_tint: Option<[f32; 4]>,
    tint_rgb: [f32; 3],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base_color = mul_tint_rgb(tint, tint_rgb);
    let top_color = mul_tint_rgb(top_face_tint.unwrap_or(tint), tint_rgb);

    match item_id {
        // Hopper (`models/block/hopper_down.json`, 7 cuboids: recessed bowl floor + 4 rims + tapered funnel + spout).
        154 => {
            let side_uvs = HeldBlockFaceUvs::all(uvs.north);
            let floor_uvs = HeldBlockFaceUvs {
                top: uvs.bottom,
                ..side_uvs
            };
            let rim_uvs = HeldBlockFaceUvs {
                top: uvs.top,
                ..side_uvs
            };
            // Bowl floor `[0, 10, 0]..[16, 11, 16]` (top = `hopper_inside`, sides/bottom = `hopper_outside`).
            append_held_block_element(
                [0.0, 10.0, 0.0],
                [16.0, 11.0, 16.0],
                transform,
                &floor_uvs,
                base_color,
                base_color,
                vertices,
                indices,
            );
            // 4 recessed rim walls (top = `hopper_top`, sides/bottom = `hopper_outside`).
            const HOPPER_RIMS: [([f32; 3], [f32; 3]); 4] = [
                ([0.0, 11.0, 0.0], [2.0, 16.0, 16.0]),
                ([14.0, 11.0, 0.0], [16.0, 16.0, 16.0]),
                ([2.0, 11.0, 0.0], [14.0, 16.0, 2.0]),
                ([2.0, 11.0, 14.0], [14.0, 16.0, 16.0]),
            ];
            for &(from_px, to_px) in &HOPPER_RIMS {
                append_held_block_element(
                    from_px, to_px, transform, &rim_uvs, top_color, base_color, vertices, indices,
                );
            }
            // Tapered mid funnel `[4, 4, 4]..[12, 10, 12]` and bottom spout `[6, 0, 6]..[10, 4, 10]`.
            const HOPPER_FUNNEL: [([f32; 3], [f32; 3]); 2] = [
                ([4.0, 4.0, 4.0], [12.0, 10.0, 12.0]),
                ([6.0, 0.0, 6.0], [10.0, 4.0, 10.0]),
            ];
            for &(from_px, to_px) in &HOPPER_FUNNEL {
                append_held_block_element(
                    from_px, to_px, transform, &side_uvs, base_color, base_color, vertices, indices,
                );
            }
            return;
        }
        // Anvil (`models/block/anvil.json`, 4 cuboids).
        145 => {
            const ANVIL_PARTS: [([f32; 3], [f32; 3]); 4] = [
                ([2.0, 0.0, 2.0], [14.0, 4.0, 14.0]),
                ([4.0, 4.0, 3.0], [12.0, 5.0, 13.0]),
                ([6.0, 5.0, 4.0], [10.0, 10.0, 12.0]),
                ([3.0, 10.0, 0.0], [13.0, 16.0, 16.0]),
            ];
            for (idx, &(from_px, to_px)) in ANVIL_PARTS.iter().enumerate() {
                let part_uvs = if idx == 3 {
                    *uvs
                } else {
                    HeldBlockFaceUvs::all(uvs.north)
                };
                append_held_block_element(
                    from_px,
                    to_px,
                    transform,
                    &part_uvs,
                    if idx == 3 { top_color } else { base_color },
                    base_color,
                    vertices,
                    indices,
                );
            }
            return;
        }
        // All 13 Stairs (`models/block/stairs.json`, 2 cuboids: lower slab + upper step).
        53 | 67 | 108 | 109 | 114 | 128 | 134..=136 | 156 | 163 | 164 | 180 => {
            const STAIR_PARTS: [([f32; 3], [f32; 3]); 2] = [
                ([0.0, 0.0, 0.0], [16.0, 8.0, 16.0]),
                ([8.0, 8.0, 0.0], [16.0, 16.0, 16.0]),
            ];
            for &(from_px, to_px) in &STAIR_PARTS {
                append_held_block_element(
                    from_px, to_px, transform, uvs, top_color, base_color, vertices, indices,
                );
            }
            return;
        }
        // All 7 Fences (`models/block/fence_inventory.json`, 4 cuboids: 2 posts + 2 bars).
        85 | 113 | 188..=192 => {
            const FENCE_PARTS: [([f32; 3], [f32; 3]); 4] = [
                ([6.0, 0.0, 0.0], [10.0, 16.0, 4.0]),
                ([6.0, 0.0, 12.0], [10.0, 16.0, 16.0]),
                ([7.0, 13.0, -2.0], [9.0, 15.0, 18.0]),
                ([7.0, 5.0, -2.0], [9.0, 7.0, 18.0]),
            ];
            for &(from_px, to_px) in &FENCE_PARTS {
                append_held_block_element(
                    from_px, to_px, transform, uvs, top_color, base_color, vertices, indices,
                );
            }
            return;
        }
        107 | 183..=187 => {
            // Four vertical posts and four rails. The rail ends meet the posts.
            for x in [0., 14., 6., 8.] {
                let (bottom, top) = if x == 6. || x == 8. { (6., 15.) } else { (5., 16.) };
                append_held_block_element(
                    [x, bottom, 7.], [x + 2., top, 9.], transform, uvs,
                    top_color, base_color, vertices, indices,
                );
            }
            for x in [2., 10.] {
                for y in [6., 12.] {
                    append_held_block_faces(
                        [x, y, 7.], [x + 4., y + 3., 9.], transform, uvs,
                        top_color, base_color, VERTICAL | NORTH_SOUTH, vertices, indices,
                    );
                }
            }
            return;
        }
        81 => {
            for (from, to, faces) in [
                ([0., 0., 0.], [16., 16., 16.], VERTICAL),
                ([0., 0., 1.], [16., 16., 15.], NORTH_SOUTH),
                ([1., 0., 0.], [15., 16., 16.], EAST_WEST),
            ] {
                append_held_block_faces(from, to, transform, uvs, top_color, base_color, faces, vertices, indices);
            }
            return;
        }
        165 => {
            for inset in [0., 3.] {
                append_held_block_element(
                    [inset; 3], [16. - inset; 3], transform, uvs, top_color, base_color, vertices, indices,
                );
            }
            return;
        }
        // Cobblestone / Mossy Cobblestone Wall (`models/block/wall_inventory.json`, 2 cuboids).
        139 => {
            const WALL_PARTS: [([f32; 3], [f32; 3]); 2] = [
                ([4.0, 0.0, 4.0], [12.0, 16.0, 12.0]),
                ([5.0, 0.0, 0.0], [11.0, 13.0, 16.0]),
            ];
            for &(from_px, to_px) in &WALL_PARTS {
                append_held_block_element(
                    from_px, to_px, transform, uvs, top_color, base_color, vertices, indices,
                );
            }
            return;
        }
        // Dragon Egg (`models/block/dragon_egg.json`, 8-box stacked silhouette).
        122 => {
            const DRAGON_EGG_PARTS: [([f32; 3], [f32; 3]); 8] = [
                ([3.0, 0.0, 3.0], [13.0, 1.0, 13.0]),
                ([2.0, 1.0, 2.0], [14.0, 3.0, 14.0]),
                ([1.0, 3.0, 1.0], [15.0, 8.0, 15.0]),
                ([2.0, 8.0, 2.0], [14.0, 11.0, 14.0]),
                ([3.0, 11.0, 3.0], [13.0, 13.0, 13.0]),
                ([4.0, 13.0, 4.0], [12.0, 14.0, 12.0]),
                ([5.0, 14.0, 5.0], [11.0, 15.0, 11.0]),
                ([6.0, 15.0, 6.0], [10.0, 16.0, 10.0]),
            ];
            for &(from_px, to_px) in &DRAGON_EGG_PARTS {
                append_held_block_element(
                    from_px, to_px, transform, uvs, top_color, base_color, vertices, indices,
                );
            }
            return;
        }
        // Beacon (`models/block/beacon.json`: obsidian base + inner core + outer glass shell).
        138 => {
            let obsidian_uvs = HeldBlockFaceUvs::all(uvs.bottom);
            let core_uvs = HeldBlockFaceUvs::all(uvs.south);
            let glass_uvs = HeldBlockFaceUvs::all(uvs.top);
            append_held_block_element(
                [2.0, 0.1, 2.0], [14.0, 3.0, 14.0], transform, &obsidian_uvs, base_color, base_color, vertices, indices,
            );
            append_held_block_element(
                [3.0, 3.0, 3.0], [13.0, 14.0, 13.0], transform, &core_uvs, base_color, base_color, vertices, indices,
            );
            append_held_block_element(
                [0.0, 0.0, 0.0], [16.0, 16.0, 16.0], transform, &glass_uvs, top_color, base_color, vertices, indices,
            );
            return;
        }
        // Cauldron (`models/block/cauldron_empty.json`: floor + 4 walls + 4 corner feet).
        118 => {
            const CAULDRON_PARTS: [([f32; 3], [f32; 3]); 9] = [
                ([2.0, 3.0, 2.0], [14.0, 4.0, 14.0]),
                ([0.0, 3.0, 0.0], [16.0, 16.0, 2.0]),
                ([0.0, 3.0, 14.0], [16.0, 16.0, 16.0]),
                ([0.0, 3.0, 2.0], [2.0, 16.0, 14.0]),
                ([14.0, 3.0, 2.0], [16.0, 16.0, 14.0]),
                ([0.0, 0.0, 0.0], [4.0, 3.0, 4.0]),
                ([12.0, 0.0, 0.0], [16.0, 3.0, 4.0]),
                ([0.0, 0.0, 12.0], [4.0, 3.0, 16.0]),
                ([12.0, 0.0, 12.0], [16.0, 3.0, 16.0]),
            ];
            for &(from_px, to_px) in &CAULDRON_PARTS {
                append_held_block_element(
                    from_px, to_px, transform, uvs, top_color, base_color, vertices, indices,
                );
            }
            return;
        }
        // Brewing Stand (`models/block/brewing_stand.json`: central rod + 3 stone feet).
        117 => {
            let base_uvs = HeldBlockFaceUvs::all(uvs.bottom);
            append_held_block_element(
                [7.0, 0.0, 7.0], [9.0, 14.0, 9.0], transform, uvs, top_color, base_color, vertices, indices,
            );
            const BREWING_FEET: [([f32; 3], [f32; 3]); 3] = [
                ([9.0, 0.0, 5.0], [15.0, 2.0, 11.0]),
                ([2.0, 0.0, 1.0], [8.0, 2.0, 7.0]),
                ([2.0, 0.0, 9.0], [8.0, 2.0, 15.0]),
            ];
            for &(from_px, to_px) in &BREWING_FEET {
                append_held_block_element(
                    from_px, to_px, transform, &base_uvs, base_color, base_color, vertices, indices,
                );
            }
            return;
        }
        // Bed (`models/block/bed_head.json`: mattress `[0..16, 3..9, 0..16]` + 4 legs `[0..3]`).
        26 => {
            let leg_uvs = HeldBlockFaceUvs::all(uvs.bottom);
            append_held_block_element(
                [0.0, 3.0, 0.0], [16.0, 9.0, 16.0], transform, uvs, top_color, base_color, vertices, indices,
            );
            const BED_LEGS: [([f32; 3], [f32; 3]); 4] = [
                ([0.0, 0.0, 0.0], [3.0, 3.0, 3.0]),
                ([13.0, 0.0, 0.0], [16.0, 3.0, 3.0]),
                ([0.0, 0.0, 13.0], [3.0, 3.0, 16.0]),
                ([13.0, 0.0, 13.0], [16.0, 3.0, 16.0]),
            ];
            for &(from_px, to_px) in &BED_LEGS {
                append_held_block_element(
                    from_px, to_px, transform, &leg_uvs, base_color, base_color, vertices, indices,
                );
            }
            return;
        }
        _ => {}
    }

    let (from_px, to_px) = held_block_bounds_px(item_id);
    append_held_block_element(
        from_px,
        to_px,
        transform,
        uvs,
        top_color,
        base_color,
        vertices,
        indices,
    );
}

/// Appends a single outward-CCW quad transformed by `transform` with computed unit normal.
#[inline]
fn append_transformed_quad(
    local_corners: [Vec3; 4],
    uvs: [[f32; 2]; 4],
    transform: Mat4,
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let world_pos = [
        transform.transform_point3(local_corners[0]),
        transform.transform_point3(local_corners[1]),
        transform.transform_point3(local_corners[2]),
        transform.transform_point3(local_corners[3]),
    ];

    let edge1 = world_pos[1] - world_pos[0];
    let edge2 = world_pos[2] - world_pos[0];
    let normal = edge1.cross(edge2).normalize_or_zero().to_array();

    let base = vertices.len() as u32;
    for i in 0..4 {
        vertices.push(EntityVertex {
            pos: world_pos[i].to_array(),
            uv: uvs[i],
            normal,
            color,
        });
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Exact `ItemModelGenerator.SpanFacing` (`UP`, `DOWN`, `LEFT`, `RIGHT`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum ItemSpanFacing {
    Up,
    Down,
    Left,
    Right,
}

impl ItemSpanFacing {
    #[inline]
    const fn dx(self) -> isize {
        match self {
            Self::Up | Self::Down => 0,
            Self::Left => -1,
            Self::Right => 1,
        }
    }

    #[inline]
    const fn dy(self) -> isize {
        match self {
            Self::Up => -1,
            Self::Down => 1,
            Self::Left | Self::Right => 0,
        }
    }
}

/// Exact `ItemModelGenerator.Span` representing the extent `[min..=max]` of opaque boundary
/// pixels along a fixed row (`Up`/`Down`) or column (`Left`/`Right`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct ItemExtrusionSpan {
    facing: ItemSpanFacing,
    min: usize,
    max: usize,
    anchor: usize,
}

/// Exact `ItemModelGenerator.func_178391_a` (`isTransparent`): returns `true` for out-of-bounds
/// coordinates or any pixel whose alpha byte is `0`.
#[inline]
fn item_pixel_is_transparent(
    rgba: &[u8],
    x: isize,
    y: isize,
    width: usize,
    height: usize,
) -> bool {
    if x < 0 || y < 0 || x >= width as isize || y >= height as isize {
        return true;
    }
    rgba[((y as usize) * width + (x as usize)) * 4 + 3] == 0
}

/// Exact `ItemModelGenerator.func_178393_a` / `func_178396_a` / `func_178395_a` boundary span
/// extractor. A span is keyed by facing and row or column. Its UVs preserve transparent gaps.
fn extract_item_extrusion_spans(
    rgba: &[u8],
    width: usize,
    height: usize,
) -> Vec<ItemExtrusionSpan> {
    let mut spans = Vec::new();

    // Horizontal boundary runs (`UP` / `DOWN`): scan each row left-to-right.
    for facing in [ItemSpanFacing::Up, ItemSpanFacing::Down] {
        let dy = facing.dy();
        for py in 0..height {
            let mut active: Option<(usize, usize)> = None;
            for px in 0..width {
                let opaque = !item_pixel_is_transparent(rgba, px as isize, py as isize, width, height);
                let boundary = opaque
                    && item_pixel_is_transparent(rgba, px as isize, py as isize + dy, width, height);
                if boundary {
                    match &mut active {
                        Some((_, max_x)) => *max_x = px,
                        None => active = Some((px, px)),
                    }
                }
            }
            if let Some((min_x, max_x)) = active {
                spans.push(ItemExtrusionSpan {
                    facing,
                    min: min_x,
                    max: max_x,
                    anchor: py,
                });
            }
        }
    }

    // Vertical boundary runs (`LEFT` / `RIGHT`): scan each column top-to-bottom.
    for facing in [ItemSpanFacing::Left, ItemSpanFacing::Right] {
        let dx = facing.dx();
        for px in 0..width {
            let mut active: Option<(usize, usize)> = None;
            for py in 0..height {
                let opaque = !item_pixel_is_transparent(rgba, px as isize, py as isize, width, height);
                let boundary = opaque
                    && item_pixel_is_transparent(rgba, px as isize + dx, py as isize, width, height);
                if boundary {
                    match &mut active {
                        Some((_, max_y)) => *max_y = py,
                        None => active = Some((py, py)),
                    }
                }
            }
            if let Some((min_y, max_y)) = active {
                spans.push(ItemExtrusionSpan {
                    facing,
                    min: min_y,
                    max: max_y,
                    anchor: px,
                });
            }
        }
    }

    spans
}

/// Exact vanilla 1.8.9 `ItemModelGenerator` (`makeItemModel`, `func_178394_a`, `func_178397_a`,
/// `func_178393_a`, `func_178396_a`) 3D pixel-extruded flat item mesh builder from raw RGBA8 pixels.
///
/// Emits:
/// - Front face (`+Z` at `+1/32 = +0.03125`, exact `8.5/16 - 0.5`) spanning `[-0.5, +0.5]^2`
/// - Back face (`-Z` at `-1/32 = -0.03125`, exact `7.5/16 - 0.5`), horizontally mirrored U
/// - Solid `1/16`-thick (`[-1/32, +1/32]`) extruded side quads around every opaque-to-transparent
///   pixel boundary (`+Y`, `-Y`, `-X`, `+X`), merged per anchor and direction with outward CCW
///   normals and exact texel-center UVs so side edges match front/back pixel colors with zero gaps.
///
/// `rgba` must contain at least `width * height * 4` bytes in row-major top-to-bottom RGBA8 order.
/// Pixels with `alpha == 0` are transparent (exact `ItemModelGenerator.func_178391_a`). If `width`,
/// `height`, or `rgba.len()` is invalid, falls back cleanly to the 16×16 GPU alpha-cutout extruded
/// item slices so there is never a hollow gap between front and back.
pub fn build_extruded_item_quads_from_rgba(
    rgba: &[u8],
    width: usize,
    height: usize,
    item_uv: [f32; 4],
    transform: Mat4,
    tint: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_extruded_item_quads_from_rgba_with_half_z(
        rgba,
        width,
        height,
        item_uv,
        transform,
        tint,
        HELD_ITEM_THICKNESS * 0.5,
        vertices,
        indices,
    );
}

#[allow(clippy::too_many_arguments)]
fn build_extruded_item_quads_from_rgba_with_half_z(
    rgba: &[u8],
    width: usize,
    height: usize,
    item_uv: [f32; 4],
    transform: Mat4,
    tint: [f32; 4],
    half_z: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let inflate = (half_z - HELD_ITEM_THICKNESS * 0.5).max(0.0);
    if width == 0 || height == 0 || rgba.len() < width.saturating_mul(height).saturating_mul(4) {
        append_extruded_item_slices_with_half_z(transform, item_uv, tint, half_z, vertices, indices);
        return;
    }

    let [u0, v0, u1, v1] = item_uv;
    let du = u1 - u0;
    let dv = v1 - v0;

    // If `rgba` is a full multi-tile texture atlas (larger than a single 16×16 sprite) and
    // `item_uv` selects a strict sub-rectangle inside that atlas (e.g., `block_atlas.rgba` or
    // `item_atlas.rgba` passed directly by the client), crop out just the sprite's pixel sub-tile
    // so `extract_item_extrusion_spans` inspects only this item's pixels instead of the whole atlas!
    let cropped: Option<(Vec<u8>, usize, usize)> = if (width > EXTRUDED_ITEM_PIXEL_RES
        || height > EXTRUDED_ITEM_PIXEL_RES)
        && du > 0.0
        && dv > 0.0
        && (du < 0.999 || dv < 0.999)
    {
        let x0 = (u0.clamp(0.0, 1.0) * (width as f32)).round() as usize;
        let y0 = (v0.clamp(0.0, 1.0) * (height as f32)).round() as usize;
        let x1 = (u1.clamp(0.0, 1.0) * (width as f32))
            .round()
            .min(width as f32) as usize;
        let y1 = (v1.clamp(0.0, 1.0) * (height as f32))
            .round()
            .min(height as f32) as usize;
        let sub_w = x1.saturating_sub(x0);
        let sub_h = y1.saturating_sub(y0);
        if sub_w > 0 && sub_h > 0 && (sub_w < width || sub_h < height) {
            let mut tile_buf = Vec::with_capacity(sub_w * sub_h * 4);
            for row in y0..y1 {
                let row_start = (row * width + x0) * 4;
                let row_end = row_start + sub_w * 4;
                tile_buf.extend_from_slice(&rgba[row_start..row_end]);
            }
            Some((tile_buf, sub_w, sub_h))
        } else {
            None
        }
    } else {
        None
    };

    let (sprite_rgba, sprite_w, sprite_h) = match &cropped {
        Some((buf, sw, sh)) => (buf.as_slice(), *sw, *sh),
        None => (rgba, width, height),
    };
    let w_f = sprite_w as f32;
    let h_f = sprite_h as f32;

    let spans = extract_item_extrusion_spans(sprite_rgba, sprite_w, sprite_h);
    let quad_count = 2 + spans.len();
    vertices.reserve(quad_count * 4);
    indices.reserve(quad_count * 6);

    // 1. Front face (+Z, EnumFacing.SOUTH at z = 8.5/16 - 0.5 = +1/32): UV [0, 0, 16, 16].
    let xy_ext = 0.5 + inflate;
    append_transformed_quad(
        [
            Vec3::new(-xy_ext, xy_ext, half_z),
            Vec3::new(-xy_ext, -xy_ext, half_z),
            Vec3::new(xy_ext, -xy_ext, half_z),
            Vec3::new(xy_ext, xy_ext, half_z),
        ],
        [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
        transform,
        tint,
        vertices,
        indices,
    );

    // 2. Back face (-Z, EnumFacing.NORTH at z = 7.5/16 - 0.5 = -1/32): horizontally mirrored UV [16, 0, 0, 16].
    append_transformed_quad(
        [
            Vec3::new(xy_ext, xy_ext, -half_z),
            Vec3::new(xy_ext, -xy_ext, -half_z),
            Vec3::new(-xy_ext, -xy_ext, -half_z),
            Vec3::new(-xy_ext, xy_ext, -half_z),
        ],
        [[u1, v0], [u1, v1], [u0, v1], [u0, v0]],
        transform,
        tint,
        vertices,
        indices,
    );

    // 3. Exact `ItemModelGenerator.func_178397_a` 1/16-thick perimeter side quads per opaque boundary span.
    for span in spans {
        match span.facing {
            ItemSpanFacing::Up => {
                let x_lo = (span.min as f32) / w_f - 0.5 - inflate;
                let x_hi = ((span.max + 1) as f32) / w_f - 0.5 + inflate;
                let y = 0.5 - (span.anchor as f32) / h_f + inflate;
                let ua = u0 + du * ((span.min as f32) / w_f);
                let ub = u0 + du * (((span.max + 1) as f32) / w_f);
                let vc = v0 + dv * ((span.anchor as f32 + 0.5) / h_f);
                append_transformed_quad(
                    [
                        Vec3::new(x_lo, y, -half_z),
                        Vec3::new(x_lo, y, half_z),
                        Vec3::new(x_hi, y, half_z),
                        Vec3::new(x_hi, y, -half_z),
                    ],
                    [[ua, vc], [ua, vc], [ub, vc], [ub, vc]],
                    transform,
                    tint,
                    vertices,
                    indices,
                );
            }
            ItemSpanFacing::Down => {
                let x_lo = (span.min as f32) / w_f - 0.5 - inflate;
                let x_hi = ((span.max + 1) as f32) / w_f - 0.5 + inflate;
                let y = 0.5 - ((span.anchor + 1) as f32) / h_f - inflate;
                let ua = u0 + du * ((span.min as f32) / w_f);
                let ub = u0 + du * (((span.max + 1) as f32) / w_f);
                let vc = v0 + dv * ((span.anchor as f32 + 0.5) / h_f);
                append_transformed_quad(
                    [
                        Vec3::new(x_lo, y, half_z),
                        Vec3::new(x_lo, y, -half_z),
                        Vec3::new(x_hi, y, -half_z),
                        Vec3::new(x_hi, y, half_z),
                    ],
                    [[ua, vc], [ua, vc], [ub, vc], [ub, vc]],
                    transform,
                    tint,
                    vertices,
                    indices,
                );
            }
            ItemSpanFacing::Left => {
                let x = (span.anchor as f32) / w_f - 0.5 - inflate;
                let y_top = 0.5 - (span.min as f32) / h_f + inflate;
                let y_bot = 0.5 - ((span.max + 1) as f32) / h_f - inflate;
                let uc = u0 + du * ((span.anchor as f32 + 0.5) / w_f);
                let va = v0 + dv * ((span.min as f32) / h_f);
                let vb = v0 + dv * (((span.max + 1) as f32) / h_f);
                append_transformed_quad(
                    [
                        Vec3::new(x, y_top, -half_z),
                        Vec3::new(x, y_bot, -half_z),
                        Vec3::new(x, y_bot, half_z),
                        Vec3::new(x, y_top, half_z),
                    ],
                    [[uc, va], [uc, vb], [uc, vb], [uc, va]],
                    transform,
                    tint,
                    vertices,
                    indices,
                );
            }
            ItemSpanFacing::Right => {
                let x = ((span.anchor + 1) as f32) / w_f - 0.5 + inflate;
                let y_top = 0.5 - (span.min as f32) / h_f + inflate;
                let y_bot = 0.5 - ((span.max + 1) as f32) / h_f - inflate;
                let uc = u0 + du * ((span.anchor as f32 + 0.5) / w_f);
                let va = v0 + dv * ((span.min as f32) / h_f);
                let vb = v0 + dv * (((span.max + 1) as f32) / h_f);
                append_transformed_quad(
                    [
                        Vec3::new(x, y_top, half_z),
                        Vec3::new(x, y_bot, half_z),
                        Vec3::new(x, y_bot, -half_z),
                        Vec3::new(x, y_top, -half_z),
                    ],
                    [[uc, va], [uc, vb], [uc, vb], [uc, va]],
                    transform,
                    tint,
                    vertices,
                    indices,
                );
            }
        }
    }
}

/// Compact 24-byte static local-space vertex for a GPU-instanced extruded 2D item sprite
/// (`extruded_item.wgsl`). Uploaded once per unique sprite UV and shared across all held/dropped
/// instances with ZERO per-frame CPU vertex transforms or vertex buffer uploads.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuExtrudedSpriteVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    /// Packed `normal_code(8) | (is_overlay_layer(1) << 8)` where `normal_code`:
    /// `0=+X, 1=-X, 2=+Y, 3=-Y, 4=+Z, 5=-Z`.
    pub normal_layer: u32,
}

/// Persistent GPU-uploadable local mesh data for one cached extruded 2D sprite.
#[derive(Clone, Debug, Default)]
pub struct GpuExtrudedSpriteMeshData {
    pub verts: Vec<GpuExtrudedSpriteVertex>,
    pub indices: Vec<u32>,
}

/// 96-byte per-instance GPU transform & material record for `extruded_item.wgsl` /
/// `extruded_item_glint.wgsl`. Matches `CachedExtrudedSpriteMesh::append_transformed` bit-for-bit!
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuExtrudedItemInstance {
    /// `[transform.x_axis.x, y, z, transform.w_axis.x]`.
    pub col0_tx: [f32; 4],
    /// `[transform.y_axis.x, y, z, transform.w_axis.y]`.
    pub col1_ty: [f32; 4],
    /// `[transform.z_axis.x, y, z, transform.w_axis.z]`.
    pub col2_tz: [f32; 4],
    /// Layer-0 RGBA tint multiplier.
    pub base_color: [f32; 4],
    /// Layer-1 (overlay, e.g. potion liquid / spawn egg spots) RGBA tint multiplier.
    pub overlay_color: [f32; 4],
    /// `[block_light_0_15, sky_light_0_15, 0.0, 0.0]`.
    pub light_meta: [f32; 4],
}

impl GpuExtrudedItemInstance {
    /// Packs a single world-space 3D transform (`Mat4`), tints, and lightmap coordinates into a
    /// 96-byte GPU instance matching `CachedExtrudedSpriteMesh::append_transformed` 1:1.
    #[inline]
    #[must_use]
    pub fn from_transform(
        transform: Mat4,
        base_color: [f32; 4],
        overlay_color: [f32; 4],
        bl: u8,
        sl: u8,
    ) -> Self {
        let c0 = transform.x_axis;
        let c1 = transform.y_axis;
        let c2 = transform.z_axis;
        let c3 = transform.w_axis;
        Self {
            col0_tx: [c0.x, c0.y, c0.z, c3.x],
            col1_ty: [c1.x, c1.y, c1.z, c3.y],
            col2_tz: [c2.x, c2.y, c2.z, c3.z],
            base_color,
            overlay_color,
            light_meta: [f32::from(bl.min(15)), f32::from(sl.min(15)), 0.0, 0.0],
        }
    }

    /// Appends 1..=5 GPU instances for a dropped flat 2D item stack (`RenderEntityItem.doRender`),
    /// matching `build_dropped_item_entity_mesh_cached` bit-for-bit with zero heap allocations!
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn append_dropped_flat_stack(
        world_pos: [f32; 3],
        age: f32,
        partial_ticks: f32,
        hover_start: f32,
        stack_size: u8,
        base_color: [f32; 4],
        overlay_color: [f32; 4],
        bl: u8,
        sl: u8,
        out: &mut Vec<Self>,
    ) {
        if stack_size == 0 {
            return;
        }
        let count = crate::item_entities::dropped_item_model_count(stack_size);
        let bob = crate::item_entities::dropped_item_bob_offset(age, partial_ticks, hover_start);
        // Exact `RenderEntityItem.doRender`: `(age + partial_ticks) / 20.0 + hover_start` in radians.
        let rot_y_rad = (age + partial_ticks) * 0.05 + hover_start;
        let (sin_y, cos_y) = crate::box_mesh::fast_sin_cos_f32(rot_y_rad);
        let s = crate::item_entities::DROPPED_ITEM_FLAT_SCALE;
        let cos_s = cos_y * s;
        let sin_s = sin_y * s;
        let bx = world_pos[0];
        let by = world_pos[1] + bob + crate::item_entities::DROPPED_ITEM_Y_LIFT;
        let bz = world_pos[2];
        let z_step = crate::item_entities::DROPPED_ITEM_FLAT_Z_STEP;
        let z_start = -z_step * (count.saturating_sub(1) as f32) * 0.5;
        let light_meta = [f32::from(bl.min(15)), f32::from(sl.min(15)), 0.0, 0.0];
        out.reserve(count);
        for i in 0..count {
            let z_off = z_start + (i as f32) * z_step;
            out.push(Self {
                col0_tx: [cos_s, 0.0, -sin_s, bx + sin_y * z_off],
                col1_ty: [0.0, s, 0.0, by],
                col2_tz: [sin_s, 0.0, cos_s, bz + cos_y * z_off],
                base_color,
                overlay_color,
                light_meta,
            });
        }
    }

    /// GPU-animated variant of [`Self::append_dropped_flat_stack`] (`light_meta.z = 1.0`):
    /// stores tick-constant `(world_pos, hover_start, age_ticks, z_off)` so `extruded_item.wgsl`
    /// evaluates exact bobbing & Y spin on the GPU using `partial_ticks` with 0 CPU work per frame!
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn append_dropped_flat_stack_gpu_anim(
        world_pos: [f32; 3],
        age: f32,
        hover_start: f32,
        stack_size: u8,
        base_color: [f32; 4],
        overlay_color: [f32; 4],
        bl: u8,
        sl: u8,
        out: &mut Vec<Self>,
    ) {
        if stack_size == 0 {
            return;
        }
        let count = crate::item_entities::dropped_item_model_count(stack_size);
        let s = crate::item_entities::DROPPED_ITEM_FLAT_SCALE;
        let z_step = crate::item_entities::DROPPED_ITEM_FLAT_Z_STEP;
        let z_start = -z_step * (count.saturating_sub(1) as f32) * 0.5;
        let light_meta = [f32::from(bl.min(15)), f32::from(sl.min(15)), 1.0, 0.0];
        let col0_tx = [world_pos[0], world_pos[1], world_pos[2], hover_start];
        out.reserve(count);
        for i in 0..count {
            let z_off = z_start + (i as f32) * z_step;
            out.push(Self {
                col0_tx,
                col1_ty: [age, z_off, s, 0.0],
                col2_tz: [0.0; 4],
                base_color,
                overlay_color,
                light_meta,
            });
        }
    }
}

/// Pre-baked local-space pixel-tight extruded 2D item mesh (exact `ItemModelGenerator` boundary
/// spans built ONCE per unique atlas tile) for ultra-fast per-entity rigid transforms.
///
/// Reduces typical third-person held items from 66 fallback slices (`264` verts / `132` tris)
/// down to ~20–30 pixel-tight boundary quads (`80–120` verts / `40–60` tris) while transforming
/// normals via 3 pre-computed cofactor vectors once per item instead of 66× `cross + normalize`.
#[derive(Clone, Debug, Default)]
pub struct CachedExtrudedSpriteMesh {
    pub verts: Vec<EntityVertex>,
    pub indices: Vec<u32>,
    pub layer0_vert_count: usize,
}

impl CachedExtrudedSpriteMesh {
    /// Converts this cached local-space mesh into compact GPU-uploadable static vertex/index data
    /// for `extruded_item.wgsl` (`GpuExtrudedSpriteMeshData`).
    #[must_use]
    pub fn to_gpu_mesh_data(&self) -> GpuExtrudedSpriteMeshData {
        let mut verts = Vec::with_capacity(self.verts.len());
        for (idx, v) in self.verts.iter().enumerate() {
            let n = v.normal;
            let ncode: u32 = if n[2] != 0.0 {
                if n[2] > 0.0 { 4 } else { 5 }
            } else if n[1] != 0.0 {
                if n[1] > 0.0 { 2 } else { 3 }
            } else if n[0] >= 0.0 {
                0
            } else {
                1
            };
            let is_ov: u32 = u32::from(idx >= self.layer0_vert_count);
            verts.push(GpuExtrudedSpriteVertex {
                pos: v.pos,
                uv: v.uv,
                normal_layer: ncode | (is_ov << 8),
            });
        }
        GpuExtrudedSpriteMeshData {
            verts,
            indices: self.indices.clone(),
        }
    }
    /// Builds a reusable local-space pixel-tight extruded sprite mesh (layer 0 + optional layer 1).
    pub fn build_from_rgba(
        rgba: &[u8],
        width: usize,
        height: usize,
        item_uv: [f32; 4],
        overlay_uv: Option<[f32; 4]>,
    ) -> Self {
        let mut verts = Vec::with_capacity(128);
        let mut indices = Vec::with_capacity(192);
        build_extruded_item_quads_from_rgba_with_half_z(
            rgba,
            width,
            height,
            item_uv,
            Mat4::IDENTITY,
            DEFAULT_COLOR,
            HELD_ITEM_THICKNESS * 0.5,
            &mut verts,
            &mut indices,
        );
        let layer0_vert_count = verts.len();
        if let Some(ov_uv) = overlay_uv {
            build_extruded_item_quads_from_rgba_with_half_z(
                rgba,
                width,
                height,
                ov_uv,
                Mat4::IDENTITY,
                DEFAULT_COLOR,
                HELD_ITEM_THICKNESS * 0.5 + HELD_ITEM_OVERLAY_Z_OFFSET,
                &mut verts,
                &mut indices,
            );
        }
        Self {
            verts,
            indices,
            layer0_vert_count,
        }
    }

    /// Builds a reusable local-space 3D held block mesh (`item_id` in `1..=255`, full cubes,
    /// slabs, carpets, enchanting table, anvil, hopper, etc.) partitioned so non-`+Y` faces live
    /// in layer 0 (`base_color`) and `+Y` top faces live in layer 1 (`overlay_color`), enabling
    /// 100% GPU-instanced rendering for ALL held 3D blocks including grass/biome top-tinted blocks!
    pub fn build_held_block_local(item_id: i16, uvs: &HeldBlockFaceUvs) -> Self {
        let mut raw_v = Vec::with_capacity(24);
        let mut raw_i = Vec::with_capacity(36);
        append_held_block_for_item_id(
            item_id,
            Mat4::IDENTITY,
            uvs,
            DEFAULT_COLOR,
            None,
            [1.0; 3],
            &mut raw_v,
            &mut raw_i,
        );
        let mut verts = Vec::with_capacity(raw_v.len());
        let mut indices = Vec::with_capacity(raw_i.len());
        let mut top_v = Vec::with_capacity(4);
        let mut top_i = Vec::with_capacity(6);
        // Every element face is a 4-vertex quad with 6 indices (`[b, b+1, b+2, b, b+2, b+3]`).
        for q in 0..(raw_v.len() / 4) {
            let vslice = &raw_v[q * 4..q * 4 + 4];
            let is_top = vslice[0].normal[1] > 0.5;
            let (dv, di) = if is_top {
                (&mut top_v, &mut top_i)
            } else {
                (&mut verts, &mut indices)
            };
            let base = dv.len() as u32;
            dv.extend_from_slice(vslice);
            di.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let layer0_vert_count = verts.len();
        let top_base = verts.len() as u32;
        verts.extend_from_slice(&top_v);
        indices.extend(top_i.into_iter().map(|idx| idx + top_base));
        Self {
            verts,
            indices,
            layer0_vert_count,
        }
    }

    /// Builds a reusable local-space centered 3D cube mesh for ArmorStand/Player worn head blocks
    /// (`LayerCustomHead`, e.g. Carved Pumpkin `86`, Glass, Wool, TNT) for 100% GPU-instanced rendering!
    pub fn build_worn_block_local(uvs: &HeldBlockFaceUvs) -> Self {
        let mut verts = Vec::with_capacity(24);
        let mut indices = Vec::with_capacity(36);
        crate::wave5_layers::append_centered_shaded_cube(
            Mat4::IDENTITY,
            uvs,
            DEFAULT_COLOR,
            &mut verts,
            &mut indices,
        );
        let layer0_vert_count = verts.len();
        Self {
            verts,
            indices,
            layer0_vert_count,
        }
    }

    /// Cached constant local transform for vanilla 1.8.9 `models/item/stone.json` `display.thirdperson`
    /// (`rotation [10, -45, 170]`, `translation [0, 1.5, -2.75]`, `scale [0.375, 0.375, 0.375]`).
    #[inline]
    #[must_use]
    pub fn third_person_held_block_local_matrix() -> Mat4 {
        static LOCAL: std::sync::LazyLock<Mat4> = std::sync::LazyLock::new(|| {
            apply_vanilla_item_camera_transform(
                [0.0, 1.5, -2.75],
                [10.0, -45.0, 170.0],
                [0.375, 0.375, 0.375],
            )
        });
        *LOCAL
    }

    /// Streams transformed world-space vertices and offset indices into `vertices`/`indices`,
    /// matching `build_extruded_item_quads_from_rgba(transform)` bit-for-bit (including reflections).
    pub fn append_transformed(
        &self,
        transform: Mat4,
        base_color: [f32; 4],
        overlay_color: [f32; 4],
        vertices: &mut Vec<EntityVertex>,
        indices: &mut Vec<u32>,
    ) {
        if self.verts.is_empty() || self.indices.is_empty() {
            return;
        }
        let c0 = transform.x_axis.truncate();
        let c1 = transform.y_axis.truncate();
        let c2 = transform.z_axis.truncate();
        let c3 = transform.w_axis.truncate();
        // Exact cofactor basis: for any local axis-aligned normal `n`, `(cof M) * n` matches
        // `((M * e1) × (M * e2)).normalize_or_zero()` even under reflections and non-uniform scale!
        let nx = c1.cross(c2).normalize_or_zero();
        let ny = c2.cross(c0).normalize_or_zero();
        let nz = c0.cross(c1).normalize_or_zero();

        let base = vertices.len() as u32;
        vertices.reserve(self.verts.len());
        indices.reserve(self.indices.len());

        for (idx, v) in self.verts.iter().enumerate() {
            let p = v.pos;
            let wp = c0 * p[0] + c1 * p[1] + c2 * p[2] + c3;
            let n = v.normal;
            let wn = if n[2] != 0.0 {
                if n[2] > 0.0 { nz } else { -nz }
            } else if n[1] != 0.0 {
                if n[1] > 0.0 { ny } else { -ny }
            } else if n[0] >= 0.0 {
                nx
            } else {
                -nx
            };
            let color = if idx < self.layer0_vert_count {
                base_color
            } else {
                overlay_color
            };
            vertices.push(EntityVertex {
                pos: wp.to_array(),
                uv: v.uv,
                normal: wn.to_array(),
                color,
            });
        }
        indices.extend(self.indices.iter().map(|&i| i + base));
    }
}

/// Returns `Some(HeldItemTextureKind)` if `item_id` renders as an extruded flat 2D sprite in
/// third-person (along with which atlas it reads from), or `None` if it is a 3D block cube.
#[inline]
pub const fn third_person_extruded_atlas_kind(item_id: i16) -> Option<HeldItemTextureKind> {
    if item_id <= 0 || is_block_item(item_id) {
        None
    } else if is_flat_block_item(item_id) && !item_uses_item_atlas(item_id) {
        Some(HeldItemTextureKind::BlockAtlas)
    } else {
        Some(HeldItemTextureKind::ItemAtlas)
    }
}

/// Returns the exact vanilla 1.8.9 `display.thirdperson` local transform matrix for an extruded
/// flat 2D item (`torch`, `fishing_rod`, `bow`, `blaze_rod`, tools/swords, or generic flat items).
///
/// Precomputed once in a 5-entry `OnceLock` table — zero `Mat4` multiplies or `sin_cos` per call!
#[inline]
#[must_use]
pub fn third_person_flat_item_local_matrix(item_id: i16) -> Mat4 {
    static TABLE: std::sync::OnceLock<[Mat4; 5]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        [
            apply_vanilla_item_camera_transform([0.0, 1.0, -3.0], [-90.0, 0.0, 0.0], [0.55, 0.55, 0.55]),
            apply_vanilla_item_camera_transform([0.0, 0.0, -3.5], [180.0, 90.0, -35.0], [0.85, 0.85, 0.85]),
            apply_vanilla_item_camera_transform([0.75, 0.0, 0.25], [5.0, 80.0, -45.0], [1.0, 1.0, 1.0]),
            apply_vanilla_item_camera_transform([0.0, 0.75, -3.5], [0.0, 90.0, -35.0], [0.85, 0.85, 0.85]),
            apply_vanilla_item_camera_transform([0.0, 1.25, -3.5], [0.0, 90.0, -35.0], [0.85, 0.85, 0.85]),
        ]
    });
    if is_flat_block_item(item_id) && !item_uses_item_atlas(item_id) {
        table[0]
    } else if is_handheld_rod_item(item_id) {
        table[1]
    } else if is_bow_item(item_id) {
        table[2]
    } else if item_id == 369 {
        table[3]
    } else if is_handheld_tool_or_weapon(item_id) {
        table[4]
    } else {
        table[0]
    }
}

/// Appends a 16×16 GPU alpha-cutout extruded 3D flat item mesh (`66` quads = `264` vertices,
/// `396` indices, thickness `2 * half_z`) matching vanilla `ItemModelGenerator` pixel-for-pixel
/// even when raw CPU-side RGBA pixels are not passed.
///
/// Emits front (`+Z`) and mirrored back (`-Z`) faces plus all 16 `+Y`, 16 `-Y`, 16 `+X`, and 16 `-X`
/// pixel-boundary extrusion slices sampling exact texel centers. Because `entity.wgsl` discards
/// transparent pixels (`texel.a < 0.1`), every transparent border/interior pixel is cut away on the
/// GPU while every opaque silhouette pixel renders a solid `1/16`-thick extruded side wall — eliminating
/// the hollow paper-strip gap from every viewing angle.
///
/// Vertex layout preserves canonical outer faces in quads `0..6` (`+Y` row 0, `-Y` row 15,
/// `+Z` front at `8..12`, `-Z` back at `12..16`, `+X` col 15, `-X` col 0) followed by the 60
/// interior pixel-boundary slices in quads `6..66`.
pub(crate) fn append_extruded_item_slices_with_half_z(
    transform: Mat4,
    item_uv: [f32; 4],
    tint: [f32; 4],
    half_z: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let [u0, v0, u1, v1] = item_uv;
    let du = u1 - u0;
    let dv = v1 - v0;
    let res = EXTRUDED_ITEM_PIXEL_RES;
    let res_f = res as f32;

    // For 2-layer overlay items (`half_z > HELD_ITEM_THICKNESS * 0.5`), push XY slices slightly
    // outward along their face normal so layer 1 never Z-fights with layer 0 on extruded edges.
    let inflate = (half_z - HELD_ITEM_THICKNESS * 0.5).max(0.0);
    let xy_ext = 0.5 + inflate;

    vertices.reserve(HELD_ITEM_VERTEX_COUNT);
    indices.reserve(HELD_ITEM_INDEX_COUNT);

    let emit_up = |py: usize, verts: &mut Vec<EntityVertex>, idxs: &mut Vec<u32>| {
        let y = 0.5 - (py as f32) / res_f + inflate;
        let vc = v0 + dv * ((py as f32 + 0.5) / res_f);
        append_transformed_quad(
            [
                Vec3::new(-xy_ext, y, -half_z),
                Vec3::new(-xy_ext, y, half_z),
                Vec3::new(xy_ext, y, half_z),
                Vec3::new(xy_ext, y, -half_z),
            ],
            [[u0, vc], [u0, vc], [u1, vc], [u1, vc]],
            transform,
            tint,
            verts,
            idxs,
        );
    };
    let emit_down = |py: usize, verts: &mut Vec<EntityVertex>, idxs: &mut Vec<u32>| {
        let y = 0.5 - ((py + 1) as f32) / res_f - inflate;
        let vc = v0 + dv * ((py as f32 + 0.5) / res_f);
        append_transformed_quad(
            [
                Vec3::new(-xy_ext, y, half_z),
                Vec3::new(-xy_ext, y, -half_z),
                Vec3::new(xy_ext, y, -half_z),
                Vec3::new(xy_ext, y, half_z),
            ],
            [[u0, vc], [u0, vc], [u1, vc], [u1, vc]],
            transform,
            tint,
            verts,
            idxs,
        );
    };
    let emit_right = |px: usize, verts: &mut Vec<EntityVertex>, idxs: &mut Vec<u32>| {
        let x = ((px + 1) as f32) / res_f - 0.5 + inflate;
        let uc = u0 + du * ((px as f32 + 0.5) / res_f);
        append_transformed_quad(
            [
                Vec3::new(x, xy_ext, half_z),
                Vec3::new(x, -xy_ext, half_z),
                Vec3::new(x, -xy_ext, -half_z),
                Vec3::new(x, xy_ext, -half_z),
            ],
            [[uc, v0], [uc, v1], [uc, v1], [uc, v0]],
            transform,
            tint,
            verts,
            idxs,
        );
    };
    let emit_left = |px: usize, verts: &mut Vec<EntityVertex>, idxs: &mut Vec<u32>| {
        let x = (px as f32) / res_f - 0.5 - inflate;
        let uc = u0 + du * ((px as f32 + 0.5) / res_f);
        append_transformed_quad(
            [
                Vec3::new(x, xy_ext, -half_z),
                Vec3::new(x, -xy_ext, -half_z),
                Vec3::new(x, -xy_ext, half_z),
                Vec3::new(x, xy_ext, half_z),
            ],
            [[uc, v0], [uc, v1], [uc, v1], [uc, v0]],
            transform,
            tint,
            verts,
            idxs,
        );
    };

    // Quads 0..6: canonical outer faces (+Y row 0, -Y row 15, +Z front, -Z back, +X col 15, -X col 0).
    emit_up(0, vertices, indices);
    emit_down(res - 1, vertices, indices);
    // +Z front face (vertices 8..12)
    append_transformed_quad(
        [
            Vec3::new(-xy_ext, xy_ext, half_z),
            Vec3::new(-xy_ext, -xy_ext, half_z),
            Vec3::new(xy_ext, -xy_ext, half_z),
            Vec3::new(xy_ext, xy_ext, half_z),
        ],
        [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
        transform,
        tint,
        vertices,
        indices,
    );
    // -Z back face (vertices 12..16, horizontally mirrored U)
    append_transformed_quad(
        [
            Vec3::new(xy_ext, xy_ext, -half_z),
            Vec3::new(xy_ext, -xy_ext, -half_z),
            Vec3::new(-xy_ext, -xy_ext, -half_z),
            Vec3::new(-xy_ext, xy_ext, -half_z),
        ],
        [[u1, v0], [u1, v1], [u0, v1], [u0, v0]],
        transform,
        tint,
        vertices,
        indices,
    );
    emit_right(res - 1, vertices, indices);
    emit_left(0, vertices, indices);

    // Quads 6..66: remaining 60 interior pixel-boundary slices along +Y, -Y, +X, -X.
    for py in 1..res {
        emit_up(py, vertices, indices);
    }
    for py in 0..(res - 1) {
        emit_down(py, vertices, indices);
    }
    for px in 0..(res - 1) {
        emit_right(px, vertices, indices);
    }
    for px in 1..res {
        emit_left(px, vertices, indices);
    }
}

/// Appends layer 0 (and optional `±0.001` offset overlay layer 1) of a thickness-extruded
/// 3D handheld item.
#[allow(clippy::too_many_arguments)]
fn append_extruded_item_prism(
    transform: Mat4,
    item_uv: [f32; 4],
    tint: [f32; 4],
    tint_rgb: [f32; 3],
    overlay_uv: Option<[f32; 4]>,
    overlay_tint_rgb: [f32; 3],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base_half_z = HELD_ITEM_THICKNESS * 0.5;
    let base_color = mul_tint_rgb(tint, tint_rgb);
    append_extruded_item_slices_with_half_z(
        transform,
        item_uv,
        base_color,
        base_half_z,
        vertices,
        indices,
    );
    if let Some(ov_uv) = overlay_uv {
        let overlay_color = [
            overlay_tint_rgb[0],
            overlay_tint_rgb[1],
            overlay_tint_rgb[2],
            tint[3],
        ];
        append_extruded_item_slices_with_half_z(
            transform,
            ov_uv,
            overlay_color,
            base_half_z + HELD_ITEM_OVERLAY_Z_OFFSET,
            vertices,
            indices,
        );
    }
}

/// Builds and appends the Minecraft 1.8.9 first-person held hand, 3D block, or extruded 2D item
/// mesh in right-handed camera/view space (`+X` right, `+Y` up, `-Z` forward), returning the
/// [`HeldItemTextureKind`] texture sheet the renderer must bind.
///
/// - `item_id <= 0`: delegates to [`build_first_person_arm_with_sleeve_mesh`] (base arm +
///   `bipedRightArmwear` outer sleeve) and returns [`HeldItemTextureKind::SteveArm`].
/// - Full-cube blocks (`is_block_item`): emits a 3D isometric block cube (`24` vertices, `36` indices)
///   and returns [`HeldItemTextureKind::BlockAtlas`].
/// - Non-cube 2D/cross blocks (`is_flat_block_item` excluding `154` Hopper & `166` Barrier):
///   emits a thickness-extruded flat item prism using `block_uvs.north` and returns
///   [`HeldItemTextureKind::BlockAtlas`].
/// - Items (`item_uses_item_atlas`: `item_id >= 256`, plus `154` Hopper & `166` Barrier): emits a
///   thickness-extruded 3D handheld item prism using `item_uv` (`264` vertices, or `528` when
///   `overlay_uv` is `Some` for 2-layer items) and returns [`HeldItemTextureKind::ItemAtlas`].
pub fn build_first_person_held_item(
    state: &FirstPersonHeldItemState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> HeldItemTextureKind {
    if state.item_id <= 0 {
        let arm_state = FirstPersonState {
            swing_progress: state.swing_progress,
            equip_progress: state.equip_progress,
            is_blocking_sword: state.is_blocking_sword,
            held_block_or_item: false,
        };
        build_first_person_arm_with_sleeve_mesh(&arm_state, vertices, indices);
        return HeldItemTextureKind::SteveArm;
    }

    let transform = first_person_held_item_transform(state);
    if is_block_item(state.item_id) {
        // Draw the tinted cutout before the opaque dirt on equal-depth sides.
        if state.item_id == 2 && let Some(overlay) = state.overlay_uv {
            let grass = state.top_face_tint.unwrap_or(state.tint);
            append_held_block_faces(
                [0.; 3], [16.; 3], transform, &HeldBlockFaceUvs::all(overlay),
                grass, grass, NORTH_SOUTH | EAST_WEST, vertices, indices,
            );
        }
        append_held_block_for_item_id(
            state.item_id,
            transform,
            &state.block_uvs,
            state.tint,
            state.top_face_tint,
            state.tint_rgb,
            vertices,
            indices,
        );
        HeldItemTextureKind::BlockAtlas
    } else if is_flat_block_item(state.item_id) && !item_uses_item_atlas(state.item_id) {
        let sprite_uv = if state.block_uvs.north != [0.0, 0.0, 1.0, 1.0] {
            state.block_uvs.north
        } else {
            state.item_uv
        };
        let block_tint = state.top_face_tint.unwrap_or(state.tint);
        append_extruded_item_prism(
            transform,
            sprite_uv,
            block_tint,
            state.tint_rgb,
            state.overlay_uv,
            state.overlay_tint_rgb,
            vertices,
            indices,
        );
        HeldItemTextureKind::BlockAtlas
    } else {
        append_extruded_item_prism(
            transform,
            state.item_uv,
            state.tint,
            state.tint_rgb,
            state.overlay_uv,
            state.overlay_tint_rgb,
            vertices,
            indices,
        );
        HeldItemTextureKind::ItemAtlas
    }
}

/// Which biped mob rig is holding a third-person item in its right hand.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ThirdPersonHolder {
    /// Vanilla 1.8.9 `ModelPlayer` (`0.9375` scale, 4px arms, supports sneaking/blocking/bow).
    Player,
    /// Vanilla 1.8.9 `ModelZombie` (`1.0` scale, 4px outstretched horizontal arms).
    Zombie,
    /// Vanilla 1.8.9 `ModelSkeleton` (`1.0` scale, slim 2px arms, supports bow aiming).
    Skeleton,
    /// Vanilla 1.8.9 Wither Skeleton (`RenderSkeleton.preRenderCallback`, `1.2` scale).
    WitherSkeleton,
}

/// Held item descriptor for [`build_third_person_held_item`].
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ThirdPersonHeldItem {
    /// Vanilla 1.8.9 item/block ID (`<= 0` = empty hand, `1..=255` = 3D block, `>= 256` = extruded item).
    pub item_id: i16,
    /// Per-face block atlas UVs used when `item_id` is in `1..=255`.
    pub block_uvs: HeldBlockFaceUvs,
    /// Item atlas UV rectangle `[u0, v0, u1, v1]` used when `item_id >= 256`.
    pub item_uv: [f32; 4],
    /// Base RGBA tint multiplier (defaults to opaque white `[1.0, 1.0, 1.0, 1.0]`).
    pub tint: [f32; 4],
    /// Optional override RGBA tint for the `+Y` top face of 3D blocks.
    pub top_face_tint: Option<[f32; 4]>,
    /// Optional RGB tint multiplier for layer 0 (defaults to `[1.0, 1.0, 1.0]`).
    pub tint_rgb: [f32; 3],
    /// Optional second extruded layer UV rectangle `[u0, v0, u1, v1]` for 2-layer items.
    pub overlay_uv: Option<[f32; 4]>,
    /// RGB tint multiplier for the second extruded overlay layer (defaults to `[1.0, 1.0, 1.0]`).
    pub overlay_tint_rgb: [f32; 3],
}

impl Default for ThirdPersonHeldItem {
    fn default() -> Self {
        Self {
            item_id: 0,
            block_uvs: HeldBlockFaceUvs::default(),
            item_uv: [0.0, 0.0, 1.0, 1.0],
            tint: DEFAULT_COLOR,
            top_face_tint: None,
            tint_rgb: [1.0, 1.0, 1.0],
            overlay_uv: None,
            overlay_tint_rgb: [1.0, 1.0, 1.0],
        }
    }
}

/// Applies exact `ModelZombie.setRotationAngles` outstretched arm rotations to `right_arm`,
/// matching `crates/valkyria-models/src/mobs.rs`.
fn apply_zombie_right_arm_angles(right_arm: &mut ModelBoxPart, anim: &PlayerAnimState) {
    let swing = anim.swing_progress.clamp(0.0, 1.0);
    let f = if swing == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_sin_f32(swing * PI)
    };
    let f1 = if swing == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_sin_f32((1.0 - (1.0 - swing) * (1.0 - swing)) * PI)
    };
    let sway_z = crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.09) * 0.05 + 0.05;
    let sway_x = crate::box_mesh::fast_sin_f32(anim.age_in_ticks * 0.067) * 0.05;

    right_arm.rotate_z = sway_z;
    right_arm.rotate_y = -(0.1 - f * 0.6);
    right_arm.rotate_x = -FRAC_PI_2 - (f * 1.2 - f1 * 0.4) + sway_x;
}

/// Full vanilla 1.8.9 `LayerHeldItem.java:25-56` + `ModelBiped.java:104-111` right-hand bone
/// transform supporting Alex slim arms (`is_slim`), baby mobs (`is_baby`), AND seated riding
/// arm pitch (`is_riding` -> `-PI/5` right-arm pitch and sneak-shift suppression).
#[must_use]
pub fn third_person_right_hand_transform_full(
    holder: ThirdPersonHolder,
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_slim: bool,
    is_baby: bool,
    is_riding: bool,
) -> Mat4 {
    let mut model = ModelBiped::new_player();
    model.set_rotation_angles_with_riding(anim, is_riding);

    // Exact `RendererLivingEntity.doRender` (`-1.5078125F` Y offset) without pre-arm sneak shift:
    // sneak translate `+0.203125` is applied AFTER `postRenderArm` per `LayerHeldItem.java:25-56`.
    let scale = match holder {
        ThirdPersonHolder::Player => PLAYER_RENDER_SCALE,
        ThirdPersonHolder::Zombie | ThirdPersonHolder::Skeleton => 1.0,
        ThirdPersonHolder::WitherSkeleton => 1.2,
    };

    if matches!(holder, ThirdPersonHolder::Zombie)
        || (matches!(
            holder,
            ThirdPersonHolder::Skeleton | ThirdPersonHolder::WitherSkeleton
        ) && !anim.aimed_bow)
    {
        apply_zombie_right_arm_angles(&mut model.right_arm, anim);
    }

    // `ModelPlayer.postRenderArm`: slim Alex right arm has `pivot.y = 2.5` and shifts X by `+1.0` px.
    if is_slim && matches!(holder, ThirdPersonHolder::Player) {
        model.right_arm.pivot[0] += 1.0;
        model.right_arm.pivot[1] = 2.5;
    }

    let (sy, cy) = crate::box_mesh::fast_sin_cos_f32((180.0 - anim.body_yaw_deg).to_radians());
    let mut mat = Mat4::from_cols(
        glam::Vec4::new(-scale * cy, 0.0, scale * sy, 0.0),
        glam::Vec4::new(0.0, -scale, 0.0, 0.0),
        glam::Vec4::new(scale * sy, 0.0, scale * cy, 0.0),
        glam::Vec4::new(world_pos[0], world_pos[1] + scale * 1.5078125, world_pos[2], 1.0),
    );

    // Exact `LayerHeldItem.java:25-30` child transform before `postRenderArm`.
    if is_baby {
        mat *= Mat4::from_translation(Vec3::new(0.0, 0.625, 0.0))
            * crate::box_mesh::fast_rot_x(20.0_f32.to_radians())
            * Mat4::from_scale(Vec3::splat(0.5));
    }

    // `postRenderArm(0.0625F)` -> `T(-0.0625, 0.4375, 0.0625)` (for Player, Zombie, AND Skeleton).
    mat *= model.right_arm.local_transform(MODEL_SCALE)
        * Mat4::from_translation(Vec3::new(-0.0625, 0.4375, 0.0625));

    // Exact `LayerHeldItem.java:49-51`: sneak Y offset `+0.203125` AFTER `postRenderArm` (suppressed while riding).
    if anim.is_sneaking && !is_riding && matches!(holder, ThirdPersonHolder::Player) {
        mat *= Mat4::from_translation(Vec3::new(0.0, 0.203125, 0.0));
    }

    // Undo the Y-down / Z-flip of ModelBiped space with Rx(PI) (det = +1) so local +Y is up and +Z is forward.
    mat * Mat4::from_cols(
        glam::Vec4::X,
        glam::Vec4::NEG_Y,
        glam::Vec4::NEG_Z,
        glam::Vec4::W,
    )
}

#[inline]
fn apply_vanilla_item_camera_transform(
    translation_px: [f32; 3],
    rotation_deg: [f32; 3],
    scale: [f32; 3],
) -> Mat4 {
    // Exact algebra: `S(2.0) * T(t) * Ry * Rx * Rz * S(scale) * S(0.5)` == `T(2*t) * Ry * Rx * Rz * S(scale)`!
    let mut m = Mat4::from_translation(Vec3::new(
        translation_px[0] * (2.0 * MODEL_SCALE),
        translation_px[1] * (2.0 * MODEL_SCALE),
        translation_px[2] * (2.0 * MODEL_SCALE),
    ));
    if rotation_deg[1] != 0.0 {
        m *= crate::box_mesh::fast_rot_y(rotation_deg[1].to_radians());
    }
    if rotation_deg[0] != 0.0 {
        m *= crate::box_mesh::fast_rot_x(rotation_deg[0].to_radians());
    }
    if rotation_deg[2] != 0.0 {
        m *= crate::box_mesh::fast_rot_z(rotation_deg[2].to_radians());
    }
    m * Mat4::from_scale(Vec3::from(scale))
}

/// Builds and appends a third-person held 3D block or thickness-extruded sword/tool/item attached
/// to the right hand bone of a player, zombie, or skeleton, following exact Minecraft 1.8.9
/// `LayerHeldItem.doRenderLayer` + `ItemRenderer.renderItem` + `RenderItem.renderItemModelTransform`
/// + vanilla 1.8.9 `assets/minecraft/models/item/*.json` `display.thirdperson` transforms.
///
/// Returns `None` without emitting geometry if `item.item_id <= 0`. Otherwise appends
/// `HELD_BLOCK_VERTEX_COUNT` (`24`) vertices for 3D blocks or `HELD_ITEM_VERTEX_COUNT` (`264`, or
/// `528` with `overlay_uv`) vertices for extruded 2D items and returns `Some(HeldItemTextureKind)`.
#[cfg(test)]
fn build_third_person_held_item(
    holder: ThirdPersonHolder,
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    item: &ThirdPersonHeldItem,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> Option<HeldItemTextureKind> {
    build_third_person_held_item_ex(
        holder, world_pos, anim, item, false, false, false, vertices, indices,
    )
}

/// Appends a third-person held 3D block or thickness-extruded item in exact `LayerHeldItem.doRenderLayer`
/// post-`postRenderArm` + `translate(-0.0625, 0.4375, 0.0625)` model space (`layer_held_mat`).
pub fn append_third_person_held_item_at_matrix(
    layer_held_mat: Mat4,
    item: &ThirdPersonHeldItem,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> Option<HeldItemTextureKind> {
    if item.item_id <= 0 {
        return None;
    }

    if is_block_item(item.item_id) {
        // Exact vanilla 1.8.9 `models/item/stone.json` `display.thirdperson`:
        // rotation [10, -45, 170], translation [0, 1.5, -2.75], scale [0.375, 0.375, 0.375].
        let block_local = apply_vanilla_item_camera_transform(
            [0.0, 1.5, -2.75],
            [10.0, -45.0, 170.0],
            [0.375, 0.375, 0.375],
        );
        append_held_block_for_item_id(
            item.item_id,
            layer_held_mat * block_local,
            &item.block_uvs,
            item.tint,
            item.top_face_tint,
            item.tint_rgb,
            vertices,
            indices,
        );
        Some(HeldItemTextureKind::BlockAtlas)
    } else if is_flat_block_item(item.item_id) && !item_uses_item_atlas(item.item_id) {
        // Exact vanilla 1.8.9 `models/item/torch.json` / flat-block `display.thirdperson`:
        // rotation [-90, 0, 0], translation [0, 1, -3], scale [0.55, 0.55, 0.55].
        let block_local = apply_vanilla_item_camera_transform(
            [0.0, 1.0, -3.0],
            [-90.0, 0.0, 0.0],
            [0.55, 0.55, 0.55],
        );
        let sprite_uv = if item.block_uvs.north != [0.0, 0.0, 1.0, 1.0] {
            item.block_uvs.north
        } else {
            item.item_uv
        };
        let block_tint = item.top_face_tint.unwrap_or(item.tint);
        append_extruded_item_prism(
            layer_held_mat * block_local,
            sprite_uv,
            block_tint,
            item.tint_rgb,
            item.overlay_uv,
            item.overlay_tint_rgb,
            vertices,
            indices,
        );
        Some(HeldItemTextureKind::BlockAtlas)
    } else {
        let item_local = if is_handheld_rod_item(item.item_id) {
            // Exact vanilla 1.8.9 `models/item/fishing_rod.json` / `carrot_on_a_stick.json`:
            // rotation [180, 90, -35], translation [0, 0, -3.5], scale [0.85, 0.85, 0.85].
            apply_vanilla_item_camera_transform(
                [0.0, 0.0, -3.5],
                [180.0, 90.0, -35.0],
                [0.85, 0.85, 0.85],
            )
        } else if is_bow_item(item.item_id) {
            // Exact vanilla 1.8.9 `models/item/bow.json` `display.thirdperson`:
            // rotation [5, 80, -45], translation [0.75, 0, 0.25], scale [1, 1, 1].
            apply_vanilla_item_camera_transform(
                [0.75, 0.0, 0.25],
                [5.0, 80.0, -45.0],
                [1.0, 1.0, 1.0],
            )
        } else if item.item_id == 369 {
            // Exact vanilla 1.8.9 `models/item/blaze_rod.json` `display.thirdperson`:
            // rotation [0, 90, -35], translation [0, 0.75, -3.5], scale [0.85, 0.85, 0.85].
            apply_vanilla_item_camera_transform(
                [0.0, 0.75, -3.5],
                [0.0, 90.0, -35.0],
                [0.85, 0.85, 0.85],
            )
        } else if is_handheld_tool_or_weapon(item.item_id) {
            // Exact vanilla 1.8.9 `models/item/diamond_sword.json` / tools / stick / bone:
            // rotation [0, 90, -35], translation [0, 1.25, -3.5], scale [0.85, 0.85, 0.85].
            apply_vanilla_item_camera_transform(
                [0.0, 1.25, -3.5],
                [0.0, 90.0, -35.0],
                [0.85, 0.85, 0.85],
            )
        } else {
            // Exact vanilla 1.8.9 `models/item/apple.json` generic flat item `display.thirdperson`:
            // rotation [-90, 0, 0], translation [0, 1, -3], scale [0.55, 0.55, 0.55].
            apply_vanilla_item_camera_transform(
                [0.0, 1.0, -3.0],
                [-90.0, 0.0, 0.0],
                [0.55, 0.55, 0.55],
            )
        };
        append_extruded_item_prism(
            layer_held_mat * item_local,
            item.item_uv,
            item.tint,
            item.tint_rgb,
            item.overlay_uv,
            item.overlay_tint_rgb,
            vertices,
            indices,
        );
        Some(HeldItemTextureKind::ItemAtlas)
    }
}

/// Extended third-person held item mesh builder forwarding Alex slim-arm (`is_slim`), baby-mob
/// (`is_baby`), and seated riding (`is_riding`) transforms (`LayerHeldItem.java:25-56`).
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn build_third_person_held_item_ex(
    holder: ThirdPersonHolder,
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    item: &ThirdPersonHeldItem,
    is_slim: bool,
    is_baby: bool,
    is_riding: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> Option<HeldItemTextureKind> {
    if item.item_id <= 0 {
        return None;
    }

    // `third_person_right_hand_transform_full` appends `Rx(PI)` for callers expecting a Y-up hand frame.
    // Undo `Rx(PI)` to enter exact `LayerHeldItem.doRenderLayer` post-line-36 `ModelBiped` space
    // directly before `ItemRenderer.renderItem(entity, stack, TransformType.THIRD_PERSON)`.
    let layer_held_mat = third_person_right_hand_transform_full(
        holder, world_pos, anim, is_slim, is_baby, is_riding,
    ) * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0));

    append_third_person_held_item_at_matrix(layer_held_mat, item, vertices, indices)
}

/// Builds and appends a subtle dark translucent circular-falloff ground drop shadow slightly above
/// `ground_y` (`ground_y + 0.015`), scaled by `entity_width` and attenuated by height above ground
/// (`entity_pos[1] - ground_y`), matching Minecraft 1.8.9 `Render.renderShadow`.
///
/// The emitted disc has smooth radial vertex-alpha falloff (dark translucent center fading to
/// `0.0` at the outer perimeter) and normalized radial UVs in `[0.0, 1.0]^2`, so it renders
/// cleanly both with vertex-colored blending and with vanilla `shadow.png`.
///
/// Returns `true` if shadow geometry (`25` vertices, `108` indices) was emitted, or `false` if
/// culled (entity width `<= 0`, light `<= 0`, non-finite input, or `entity_pos[1] - ground_y >= 2.0`).
#[cfg(test)]
fn build_entity_shadow_mesh(
    entity_pos: [f32; 3],
    ground_y: f32,
    entity_width: f32,
    light_level: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> bool {
    if !entity_pos.iter().all(|c| c.is_finite())
        || !ground_y.is_finite()
        || !entity_width.is_finite()
        || !light_level.is_finite()
    {
        return false;
    }

    if entity_width <= 0.0 || light_level <= 0.0 {
        return false;
    }

    let raw_height = entity_pos[1] - ground_y;
    if raw_height < -0.25 || raw_height >= SHADOW_MAX_HEIGHT {
        return false;
    }

    let height_above_ground = raw_height.max(0.0);
    let height_t = height_above_ground / SHADOW_MAX_HEIGHT;
    let height_factor = (1.0 - height_t).clamp(0.0, 1.0);
    let peak_alpha = SHADOW_BASE_ALPHA * height_factor * light_level.clamp(0.0, 1.0);
    if peak_alpha <= 1e-4 {
        return false;
    }

    // Standard player width (0.6) maps to exact vanilla RenderPlayer shadowSize = 0.5 blocks.
    // Constant radius with height matching `Render.renderShadow` (`float shadowSize = this.shadowSize`).
    let radius = entity_width * (5.0 / 6.0);
    let inner_radius = radius * 0.55;
    let y = ground_y + SHADOW_Y_OFFSET;
    let cx = entity_pos[0];
    let cz = entity_pos[2];
    let normal = [0.0, 1.0, 0.0];

    vertices.reserve(SHADOW_VERTEX_COUNT);
    indices.reserve(SHADOW_INDEX_COUNT);

    let center_idx = vertices.len() as u32;
    vertices.push(EntityVertex {
        pos: [cx, y, cz],
        uv: [0.5, 0.5],
        normal,
        color: [0.0, 0.0, 0.0, peak_alpha],
    });

    let inner_start = center_idx + 1;
    let outer_start = inner_start + (SHADOW_SEGMENTS as u32);
    let inner_alpha = peak_alpha * 0.6;

    for i in 0..SHADOW_SEGMENTS {
        let angle = (i as f32) * TAU / (SHADOW_SEGMENTS as f32);
        let (sin_a, cos_a) = crate::box_mesh::fast_sin_cos_f32(angle);
        vertices.push(EntityVertex {
            pos: [cx + cos_a * inner_radius, y, cz + sin_a * inner_radius],
            uv: [0.5 + cos_a * 0.275, 0.5 + sin_a * 0.275],
            normal,
            color: [0.0, 0.0, 0.0, inner_alpha],
        });
    }

    for i in 0..SHADOW_SEGMENTS {
        let angle = (i as f32) * TAU / (SHADOW_SEGMENTS as f32);
        let (sin_a, cos_a) = crate::box_mesh::fast_sin_cos_f32(angle);
        vertices.push(EntityVertex {
            pos: [cx + cos_a * radius, y, cz + sin_a * radius],
            uv: [0.5 + cos_a * 0.5, 0.5 + sin_a * 0.5],
            normal,
            color: [0.0, 0.0, 0.0, 0.0],
        });
    }

    // Wind all triangles CCW when viewed from +Y so every face normal points strictly +Y.
    for i in 0..SHADOW_SEGMENTS {
        let curr = i as u32;
        let next = ((i + 1) % SHADOW_SEGMENTS) as u32;

        // Inner fan triangle: (center, inner[next], inner[curr]) -> +Y normal.
        indices.extend_from_slice(&[center_idx, inner_start + next, inner_start + curr]);

        // Outer falloff quad: (inner[curr], inner[next], outer[next], outer[curr]) -> +Y normal.
        let i0 = inner_start + curr;
        let i1 = inner_start + next;
        let o0 = outer_start + curr;
        let o1 = outer_start + next;
        indices.extend_from_slice(&[i0, i1, o1, i0, o1, o0]);
    }

    true
}

/// Screen-space projection result for an entity's 1.8.9 nametag plate.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ProjectedNametag {
    /// Horizontal nametag anchor in physical screen pixels (`0` = left edge).
    pub x_px: f32,
    /// Vertical nametag anchor in physical screen pixels (`0` = top edge).
    pub y_px: f32,
    /// Euclidean world-space distance (in blocks) from the camera to the nametag anchor.
    pub distance: f32,
    /// `true` when in front of the camera, inside the viewport, and within max render distance.
    pub visible: bool,
    /// Exact 1.8.9 nametag text opacity (`1.0` standing; `32/255 ≈ 0.1255` sneaking).
    pub text_opacity: f32,
    /// Exact 1.8.9 nametag background plate opacity (`0.25`).
    pub background_opacity: f32,
    /// Whether the nametag renders its subtle see-through pass behind walls (`!is_sneaking`).
    pub see_through_walls: bool,
}

/// Projects an entity's Minecraft 1.8.9 nametag world anchor
/// `(world_pos[0], world_pos[1] + entity_height + 0.5, world_pos[2])` through `view_proj`
/// (right-handed `wgpu` clip space with `z ∈ [0, 1]`) into physical display coordinates.
///
/// Enforces exact 1.8.9 distance culling (`64.0` blocks standing, `32.0` blocks sneaking) and
/// exact 1.8.9 sneak text opacity (`32 / 255` from `0x20FFFFFF`).
#[cfg(test)]
#[must_use]
fn project_nametag_to_screen(
    world_pos: [f32; 3],
    entity_height: f32,
    is_sneaking: bool,
    camera_pos: [f32; 3],
    view_proj: Mat4,
    screen_width: f32,
    screen_height: f32,
) -> ProjectedNametag {
    let text_opacity = if is_sneaking {
        NAMETAG_SNEAK_TEXT_OPACITY
    } else {
        1.0
    };
    let background_opacity = NAMETAG_BG_OPACITY;
    let see_through_walls = !is_sneaking;

    let anchor = Vec3::new(
        world_pos[0],
        world_pos[1] + entity_height + NAMETAG_Y_OFFSET,
        world_pos[2],
    );
    let distance = anchor.distance(Vec3::from(camera_pos));
    let max_distance = if is_sneaking {
        NAMETAG_SNEAK_MAX_DISTANCE
    } else {
        NAMETAG_MAX_DISTANCE
    };

    if !anchor.is_finite()
        || !distance.is_finite()
        || screen_width <= 0.0
        || screen_height <= 0.0
    {
        return ProjectedNametag {
            x_px: 0.0,
            y_px: 0.0,
            distance,
            visible: false,
            text_opacity,
            background_opacity,
            see_through_walls,
        };
    }

    let clip: Vec4 = view_proj * Vec4::new(anchor.x, anchor.y, anchor.z, 1.0);
    if !clip.is_finite() || clip.w <= 1e-5 {
        return ProjectedNametag {
            x_px: 0.0,
            y_px: 0.0,
            distance,
            visible: false,
            text_opacity,
            background_opacity,
            see_through_walls,
        };
    }

    let ndc = clip.truncate() / clip.w;
    let x_px = (ndc.x * 0.5 + 0.5) * screen_width;
    let y_px = (0.5 - ndc.y * 0.5) * screen_height;

    let in_frustum = (-1.0..=1.0).contains(&ndc.x)
        && (-1.0..=1.0).contains(&ndc.y)
        && (0.0..=1.0).contains(&ndc.z);
    let visible = in_frustum && distance <= max_distance && x_px.is_finite() && y_px.is_finite();

    ProjectedNametag {
        x_px,
        y_px,
        distance,
        visible,
        text_opacity,
        background_opacity,
        see_through_walls,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::first_person::{
        FIRST_PERSON_ARM_WITH_SLEEVE_INDEX_COUNT, FIRST_PERSON_ARM_WITH_SLEEVE_VERTEX_COUNT,
    };

    #[test]
    fn first_person_builtin_skulls_have_centered_bounds_and_outer_layer() {
        for kind in 0..=4 {
            let mut verts = Vec::new();
            let mut indices = Vec::new();
            build_first_person_skull_mesh(Mat4::IDENTITY, kind, &mut verts, &mut indices);
            let layers = if matches!(kind, 2 | 3) { 2 } else { 1 };
            assert_eq!(verts.len(), BOX_VERTEX_COUNT * layers);
            assert_eq!(indices.len(), BOX_INDEX_COUNT * layers);
            for (layer, part) in verts.chunks_exact(BOX_VERTEX_COUNT).enumerate() {
                let half = if layer == 0 { 0.275 } else { 0.2921875 };
                for v in part {
                    for p in v.pos {
                        assert!((p.abs() - half).abs() < 1e-6);
                    }
                }
                assert!(mesh_centroid(part).length() < 1e-6);
            }
        }
    }

    #[test]
    fn first_person_builtin_banner_has_fixed_pole_and_tilted_cloth() {
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        build_first_person_banner_mesh(Mat4::IDENTITY, DEFAULT_COLOR, &mut verts, &mut indices);
        assert_eq!(verts.len(), 3 * BOX_VERTEX_COUNT);
        assert_eq!(indices.len(), 3 * BOX_INDEX_COUNT);
        // ModelBanner corners (-10,40,-2), (-1,12,-1), (-10,-32,-1)
        // after their local pivots, tile entity scale and first-person yaw.
        for (part, expected) in verts.chunks_exact(BOX_VERTEX_COUNT).zip([
            Vec3::new(-0.22644816, -0.33262745, 0.36280748),
            Vec3::new(0.0, -0.5, 0.05892557),
            Vec3::new(-0.26516506, 1.3333334, 0.3240906),
        ]) {
            assert!(part.iter().any(|v| Vec3::from(v.pos).distance(expected) < 1e-5));
        }
    }

    fn mesh_centroid(vertices: &[EntityVertex]) -> Vec3 {
        vertices.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / (vertices.len() as f32)
    }

    fn assert_valid_extruded_item_mesh(label: &str, vertices: &[EntityVertex], indices: &[u32]) {
        assert!(!vertices.is_empty(), "{label}: empty verts");
        assert_eq!(vertices.len() % 4, 0, "{label}: vert count not multiple of 4");
        assert_eq!(indices.len() % 6, 0, "{label}: index count not multiple of 6");
        assert_eq!(
            indices.len() / 6,
            vertices.len() / 4,
            "{label}: quad count mismatch"
        );
        for &idx in indices {
            assert!((idx as usize) < vertices.len(), "{label}: index out of bounds");
        }
        for (i, v) in vertices.iter().enumerate() {
            assert!(v.pos.iter().all(|c| c.is_finite()), "{label}: v{i} pos");
            assert!(v.uv.iter().all(|c| c.is_finite()), "{label}: v{i} uv");
            assert!(v.normal.iter().all(|c| c.is_finite()), "{label}: v{i} normal");
            assert!(v.color.iter().all(|c| c.is_finite()), "{label}: v{i} color");
            assert!(
                (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                "{label}: v{i} uv out of [0,1]: {:?}",
                v.uv
            );
            let n_len = Vec3::from(v.normal).length();
            assert!((n_len - 1.0).abs() < 1e-4, "{label}: v{i} normal len {n_len}");
        }
        // Check outer 6 canonical faces of every 66-quad extruded item point strictly outward.
        if vertices.len() % HELD_ITEM_VERTEX_COUNT == 0 {
            for layer in vertices.chunks_exact(HELD_ITEM_VERTEX_COUNT) {
                let outer = &layer[..BOX_VERTEX_COUNT];
                let center = mesh_centroid(outer);
                for face in 0..6 {
                    let q = &outer[face * 4..(face + 1) * 4];
                    let fc = (Vec3::from(q[0].pos)
                        + Vec3::from(q[1].pos)
                        + Vec3::from(q[2].pos)
                        + Vec3::from(q[3].pos))
                        * 0.25;
                    let n = Vec3::from(q[0].normal);
                    assert!(
                        n.dot(fc - center) > 0.0,
                        "{label}: outer face {face} normal points inward"
                    );
                }
            }
        }
    }

    fn assert_valid_box_mesh(label: &str, vertices: &[EntityVertex], indices: &[u32]) {
        assert_eq!(vertices.len() % BOX_VERTEX_COUNT, 0, "{label}: vert count");
        assert_eq!(indices.len() % BOX_INDEX_COUNT, 0, "{label}: index count");
        for &idx in indices {
            assert!((idx as usize) < vertices.len(), "{label}: index out of bounds");
        }
        for (i, v) in vertices.iter().enumerate() {
            assert!(v.pos.iter().all(|c| c.is_finite()), "{label}: v{i} pos");
            assert!(v.uv.iter().all(|c| c.is_finite()), "{label}: v{i} uv");
            assert!(v.normal.iter().all(|c| c.is_finite()), "{label}: v{i} normal");
            assert!(v.color.iter().all(|c| c.is_finite()), "{label}: v{i} color");
            assert!(
                (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                "{label}: v{i} uv out of [0,1]: {:?}",
                v.uv
            );
            let n_len = Vec3::from(v.normal).length();
            assert!((n_len - 1.0).abs() < 1e-4, "{label}: v{i} normal len {n_len}");
        }
        for box_verts in vertices.chunks_exact(BOX_VERTEX_COUNT) {
            let center = mesh_centroid(box_verts);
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
                    "{label}: face {face} normal points inward"
                );
            }
        }
    }

    #[test]
    fn first_person_empty_hand_delegates_to_steve_arm() {
        let state = FirstPersonHeldItemState {
            item_id: 0,
            swing_progress: 0.25,
            equip_progress: 0.9,
            ..Default::default()
        };
        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        let kind = build_first_person_held_item(&state, &mut verts, &mut idxs);
        assert_eq!(kind, HeldItemTextureKind::SteveArm);
        assert_eq!(verts.len(), FIRST_PERSON_ARM_WITH_SLEEVE_VERTEX_COUNT);
        assert_eq!(idxs.len(), FIRST_PERSON_ARM_WITH_SLEEVE_INDEX_COUNT);
        assert_valid_box_mesh("FirstPersonEmptyArm", &verts, &idxs);

        // Verify base arm UVs [16..32]/64 and bipedRightArmwear sleeve UVs [32..48]/64.
        for v in &verts[..BOX_VERTEX_COUNT] {
            assert!((16.0 / 64.0 - 1e-6..=32.0 / 64.0 + 1e-6).contains(&v.uv[1]));
        }
        for v in &verts[BOX_VERTEX_COUNT..] {
            assert!((32.0 / 64.0 - 1e-6..=48.0 / 64.0 + 1e-6).contains(&v.uv[1]));
        }

        // Negative item IDs (e.g., -1 empty slot) also delegate to SteveArm.
        let mut verts2 = Vec::new();
        let mut idxs2 = Vec::new();
        let neg = FirstPersonHeldItemState {
            item_id: -1,
            ..state
        };
        assert_eq!(
            build_first_person_held_item(&neg, &mut verts2, &mut idxs2),
            HeldItemTextureKind::SteveArm
        );
        assert_eq!(verts, verts2);
    }

    #[test]
    fn first_person_3d_block_has_atlas_uvs_directional_shading_and_isometric_pose() {
        let block_uvs = HeldBlockFaceUvs::top_bottom_side(
            [0.0, 0.0, 0.125, 0.125],     // top (grass top)
            [0.125, 0.0, 0.25, 0.125],    // bottom (dirt)
            [0.25, 0.0, 0.375, 0.125],    // sides (grass side)
        );
        let state = FirstPersonHeldItemState {
            item_id: 2, // grass block
            block_uvs,
            top_face_tint: Some([0.55, 0.75, 0.34, 1.0]),
            ..Default::default()
        };

        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        let kind = build_first_person_held_item(&state, &mut verts, &mut idxs);
        assert_eq!(kind, HeldItemTextureKind::BlockAtlas);
        assert_eq!(verts.len(), HELD_BLOCK_VERTEX_COUNT);
        assert_eq!(idxs.len(), HELD_BLOCK_INDEX_COUNT);
        assert_valid_box_mesh("FirstPersonBlock", &verts, &idxs);

        // Vertex colors stay neutral (tint only, no double directional shade baked in;
        // `entity.wgsl` applies `mc_directional_shade(in.normal)` dynamically).
        assert_eq!(verts[0].color, [0.55, 0.75, 0.34, 1.0]); // +Y top grass tint
        assert_eq!(verts[4].color, [1.0, 1.0, 1.0, 1.0]); // -Y bottom neutral
        assert_eq!(verts[8].color, [1.0, 1.0, 1.0, 1.0]); // +Z south neutral
        assert_eq!(verts[12].color, [1.0, 1.0, 1.0, 1.0]); // -Z north neutral
        assert_eq!(verts[16].color, [1.0, 1.0, 1.0, 1.0]); // +X east neutral
        assert_eq!(verts[20].color, [1.0, 1.0, 1.0, 1.0]); // -X west neutral

        // Verify top UVs match [0..0.125] and side UVs match [0.25..0.375].
        for v in &verts[0..4] {
            assert!((0.0..=0.125).contains(&v.uv[0]) && (0.0..=0.125).contains(&v.uv[1]));
        }
        for v in &verts[8..12] {
            assert!((0.25..=0.375).contains(&v.uv[0]) && (0.0..=0.125).contains(&v.uv[1]));
        }

        // Resting isometric cube sits in the bottom-right view frustum (+X, -Y, -Z).
        let c = mesh_centroid(&verts);
        assert!(c.x > 0.4 && c.y < -0.4 && c.z < -0.5, "unexpected block center: {c}");
    }

    #[test]
    fn first_person_extruded_sword_animations_equip_swing_block_hit_bow_and_eat() {
        let base_sword = FirstPersonHeldItemState {
            item_id: 276, // diamond_sword
            item_uv: [0.25, 0.5, 0.3125, 0.5625],
            ..Default::default()
        };

        let mut v_idle = Vec::new();
        let mut i_idle = Vec::new();
        let kind = build_first_person_held_item(&base_sword, &mut v_idle, &mut i_idle);
        assert_eq!(kind, HeldItemTextureKind::ItemAtlas);
        assert_eq!(v_idle.len(), HELD_ITEM_VERTEX_COUNT);
        assert_eq!(i_idle.len(), HELD_ITEM_INDEX_COUNT);
        assert_valid_extruded_item_mesh("FirstPersonSwordIdle", &v_idle, &i_idle);
        for v in &v_idle {
            assert!((0.25 - 1e-6..=0.3125 + 1e-6).contains(&v.uv[0]));
            assert!((0.5 - 1e-6..=0.5625 + 1e-6).contains(&v.uv[1]));
        }
        let c_idle = mesh_centroid(&v_idle);

        // 1. Equip-raise drop lowers the item by exactly 0.6 in view-space Y when equip_progress = 0.
        let mut v_low = Vec::new();
        let mut i_low = Vec::new();
        build_first_person_held_item(
            &FirstPersonHeldItemState {
                equip_progress: 0.0,
                ..base_sword
            },
            &mut v_low,
            &mut i_low,
        );
        assert_valid_extruded_item_mesh("FirstPersonSwordEquipLow", &v_low, &i_low);
        let c_low = mesh_centroid(&v_low);
        assert!(((c_idle.y - c_low.y) - 0.6).abs() < 1e-4);

        // 2. LMB swing arc visibly displaces the sword.
        let mut v_swing = Vec::new();
        let mut i_swing = Vec::new();
        build_first_person_held_item(
            &FirstPersonHeldItemState {
                swing_progress: 0.5,
                ..base_sword
            },
            &mut v_swing,
            &mut i_swing,
        );
        assert_valid_extruded_item_mesh("FirstPersonSwordSwing", &v_swing, &i_swing);
        let c_swing = mesh_centroid(&v_swing);
        assert!((c_swing - c_idle).length() > 0.25);

        // 3. Sword block pose and combined 1.8.9 PvP swing-while-blocking pose.
        let mut v_block = Vec::new();
        let mut i_block = Vec::new();
        build_first_person_held_item(
            &FirstPersonHeldItemState {
                is_blocking_sword: true,
                ..base_sword
            },
            &mut v_block,
            &mut i_block,
        );
        assert_valid_extruded_item_mesh("FirstPersonSwordBlock", &v_block, &i_block);
        let c_block = mesh_centroid(&v_block);
        assert!(c_block.x < c_idle.x - 0.1, "block should pull sword inward: idle={c_idle}, block={c_block}");

        // Verify exact 1.8.9 sword orientation in idle and RMB block poses:
        // On the +Z front face (vertices 8..12), v[9] = (-hx,-hy) is the handle pommel and
        // v[11] = (+hx,+hy) is the blade tip.
        let idle_handle = Vec3::from(v_idle[9].pos);
        let idle_tip = Vec3::from(v_idle[11].pos);
        assert!(
            idle_tip.y > idle_handle.y + 0.5,
            "idle sword blade tip must point upward above handle: handle={idle_handle}, tip={idle_tip}"
        );
        let block_handle = Vec3::from(v_block[9].pos);
        let block_tip = Vec3::from(v_block[11].pos);
        assert!(
            block_tip.y > block_handle.y + 0.3 && block_tip.x < block_handle.x - 0.4,
            "blocking sword must angle diagonally across view (tip up-left of handle): handle={block_handle}, tip={block_tip}"
        );

        let mut v_block_hit = Vec::new();
        let mut i_block_hit = Vec::new();
        build_first_person_held_item(
            &FirstPersonHeldItemState {
                is_blocking_sword: true,
                swing_progress: 0.45,
                ..base_sword
            },
            &mut v_block_hit,
            &mut i_block_hit,
        );
        assert_valid_extruded_item_mesh("FirstPersonSwordBlockHit", &v_block_hit, &i_block_hit);
        let c_block_hit = mesh_centroid(&v_block_hit);
        assert!((c_block_hit - c_block).length() > 0.15, "swing-while-blocking must animate over static block");
        assert!((c_block_hit - c_swing).length() > 0.15, "swing-while-blocking must differ from normal swing");

        // 4. Bow pull-back stretches & trembles smoothly across ticks at full draw.
        let bow_t0 = FirstPersonHeldItemState {
            item_id: 261,
            bow_pull_progress: 1.0,
            age_in_ticks: 0.0,
            ..Default::default()
        };
        let bow_t1 = FirstPersonHeldItemState {
            age_in_ticks: 1.5,
            ..bow_t0
        };
        let mut v_bow0 = Vec::new();
        let mut i_bow0 = Vec::new();
        let mut v_bow1 = Vec::new();
        let mut i_bow1 = Vec::new();
        assert_eq!(
            build_first_person_held_item(&bow_t0, &mut v_bow0, &mut i_bow0),
            HeldItemTextureKind::ItemAtlas
        );
        build_first_person_held_item(&bow_t1, &mut v_bow1, &mut i_bow1);
        assert_valid_extruded_item_mesh("FirstPersonBow0", &v_bow0, &i_bow0);
        assert_valid_extruded_item_mesh("FirstPersonBow1", &v_bow1, &i_bow1);
        // Bow centroid and both bow limbs (v[9] bottom limb, v[11] top limb) stay strictly
        // in front of the 0.05 near clip plane, with the wooden bow arc (v[8] = -hx,+hy)
        // facing forward (-Z) ahead of the bowstring side (v[10] = +hx,-hy).
        let c_bow0 = mesh_centroid(&v_bow0);
        assert!(c_bow0.z < -0.4, "drawn bow center too close to near plane: {c_bow0}");
        assert!(
            v_bow0[9].pos[2] < -0.3 && v_bow0[11].pos[2] < -0.3,
            "drawn bow limbs clipped near plane: bottom={:?}, top={:?}",
            v_bow0[9].pos,
            v_bow0[11].pos
        );
        assert!(
            v_bow0[8].pos[2] < v_bow0[10].pos[2] - 0.3,
            "bow wooden arc must face forward (-Z) ahead of bowstring: front={:?}, string={:?}",
            v_bow0[8].pos,
            v_bow0[10].pos
        );
        let bow_delta = (mesh_centroid(&v_bow1) - mesh_centroid(&v_bow0)).length();
        assert!(bow_delta > 1e-4 && bow_delta < 0.05, "expected subtle bow tremble, got {bow_delta}");

        // 5. Food/potion eating bobbing oscillates as eat_ticks_remaining counts down.
        let eat_a = FirstPersonHeldItemState {
            item_id: 322, // golden_apple
            eat_ticks_remaining: 16.0,
            ..Default::default()
        };
        let eat_b = FirstPersonHeldItemState {
            eat_ticks_remaining: 18.0,
            ..eat_a
        };
        let mut v_eat_a = Vec::new();
        let mut i_eat_a = Vec::new();
        let mut v_eat_b = Vec::new();
        let mut i_eat_b = Vec::new();
        build_first_person_held_item(&eat_a, &mut v_eat_a, &mut i_eat_a);
        build_first_person_held_item(&eat_b, &mut v_eat_b, &mut i_eat_b);
        assert_valid_extruded_item_mesh("FirstPersonEatA", &v_eat_a, &i_eat_a);
        assert_valid_extruded_item_mesh("FirstPersonEatB", &v_eat_b, &i_eat_b);
        let c_eat_a = mesh_centroid(&v_eat_a);
        let c_eat_b = mesh_centroid(&v_eat_b);
        assert!(
            (c_eat_a.y - c_eat_b.y).abs() > 0.05,
            "eating bobbing should visibly oscillate Y: a={c_eat_a}, b={c_eat_b}"
        );
    }

    #[test]
    fn third_person_held_item_attaches_to_player_zombie_and_skeleton_right_hands() {
        let world_pos = [10.0, 64.0, -5.0];
        let sword = ThirdPersonHeldItem {
            item_id: 276,
            item_uv: [0.0, 0.0, 0.25, 0.25],
            ..Default::default()
        };
        let block = ThirdPersonHeldItem {
            item_id: 1,
            block_uvs: HeldBlockFaceUvs::all([0.5, 0.5, 0.75, 0.75]),
            ..Default::default()
        };
        let empty = ThirdPersonHeldItem::default();

        let idle = PlayerAnimState::default();
        let blocking = PlayerAnimState {
            held_item_right: 3,
            ..Default::default()
        };

        // Empty hand emits nothing.
        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        assert_eq!(
            build_third_person_held_item(
                ThirdPersonHolder::Player,
                world_pos,
                &idle,
                &empty,
                &mut verts,
                &mut idxs
            ),
            None
        );
        assert!(verts.is_empty() && idxs.is_empty());

        // Player holding sword (idle vs blocking moves sword forward +Z and upward +Y).
        let mut v_p_idle = Vec::new();
        let mut i_p_idle = Vec::new();
        assert_eq!(
            build_third_person_held_item(
                ThirdPersonHolder::Player,
                world_pos,
                &idle,
                &sword,
                &mut v_p_idle,
                &mut i_p_idle
            ),
            Some(HeldItemTextureKind::ItemAtlas)
        );
        assert_valid_extruded_item_mesh("ThirdPersonPlayerSwordIdle", &v_p_idle, &i_p_idle);

        let mut v_p_block = Vec::new();
        let mut i_p_block = Vec::new();
        build_third_person_held_item(
            ThirdPersonHolder::Player,
            world_pos,
            &blocking,
            &sword,
            &mut v_p_block,
            &mut i_p_block,
        );
        assert_valid_extruded_item_mesh("ThirdPersonPlayerSwordBlock", &v_p_block, &i_p_block);
        let c_p_idle = mesh_centroid(&v_p_idle);
        let c_p_block = mesh_centroid(&v_p_block);
        assert!(c_p_block.y > c_p_idle.y + 0.2 && c_p_block.z > c_p_idle.z);

        // Zombie holding a block has its outstretched arm placing the block well forward (+Z) at shoulder height.
        let mut v_zombie = Vec::new();
        let mut i_zombie = Vec::new();
        assert_eq!(
            build_third_person_held_item(
                ThirdPersonHolder::Zombie,
                world_pos,
                &idle,
                &block,
                &mut v_zombie,
                &mut i_zombie
            ),
            Some(HeldItemTextureKind::BlockAtlas)
        );
        assert_valid_box_mesh("ThirdPersonZombieBlock", &v_zombie, &i_zombie);
        let c_zombie = mesh_centroid(&v_zombie);
        assert!(
            c_zombie.z > world_pos[2] + 0.35 && c_zombie.y > world_pos[1] + 1.1,
            "zombie outstretched hand should place block forward at shoulder height: {c_zombie}"
        );

        // Standing player holding a 3D block (`stone.json` rotation [10, -45, 170]) keeps +Y top face upright.
        let mut v_p_block_item = Vec::new();
        let mut i_p_block_item = Vec::new();
        assert_eq!(
            build_third_person_held_item(
                ThirdPersonHolder::Player,
                world_pos,
                &idle,
                &block,
                &mut v_p_block_item,
                &mut i_p_block_item
            ),
            Some(HeldItemTextureKind::BlockAtlas)
        );
        assert_valid_box_mesh("ThirdPersonPlayerBlock", &v_p_block_item, &i_p_block_item);
        assert!(
            v_p_block_item[0].normal[1] > 0.9,
            "3D held block +Y top face must point upward in world space: {:?}",
            v_p_block_item[0].normal
        );

        // Skeleton holding a bow attaches cleanly to its slim right arm and respects aimed_bow pitch.
        let bow = ThirdPersonHeldItem {
            item_id: 261,
            ..Default::default()
        };
        let skel_aim = PlayerAnimState {
            aimed_bow: true,
            head_pitch_deg: -30.0,
            ..Default::default()
        };
        let mut v_skel = Vec::new();
        let mut i_skel = Vec::new();
        assert_eq!(
            build_third_person_held_item(
                ThirdPersonHolder::Skeleton,
                world_pos,
                &skel_aim,
                &bow,
                &mut v_skel,
                &mut i_skel
            ),
            Some(HeldItemTextureKind::ItemAtlas)
        );
        assert_valid_extruded_item_mesh("ThirdPersonSkeletonBow", &v_skel, &i_skel);
    }

    #[test]
    fn entity_ground_drop_shadow_scales_fades_and_has_circular_falloff() {
        let mut verts_ground = Vec::new();
        let mut idxs_ground = Vec::new();
        assert!(build_entity_shadow_mesh(
            [4.0, 64.0, -2.0],
            64.0,
            0.6,
            1.0,
            &mut verts_ground,
            &mut idxs_ground
        ));
        assert_eq!(verts_ground.len(), SHADOW_VERTEX_COUNT);
        assert_eq!(idxs_ground.len(), SHADOW_INDEX_COUNT);

        // All vertices sit at ground_y + 0.015 with +Y normals and normalized UVs.
        for v in &verts_ground {
            assert!((v.pos[1] - (64.0 + SHADOW_Y_OFFSET)).abs() < 1e-6);
            assert_eq!(v.normal, [0.0, 1.0, 0.0]);
            assert!((0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]));
            assert_eq!(v.color[0], 0.0);
            assert_eq!(v.color[1], 0.0);
            assert_eq!(v.color[2], 0.0);
        }

        // Verify CCW upward winding (+Y cross product) on every shadow triangle.
        for tri in idxs_ground.chunks_exact(3) {
            let p0 = Vec3::from(verts_ground[tri[0] as usize].pos);
            let p1 = Vec3::from(verts_ground[tri[1] as usize].pos);
            let p2 = Vec3::from(verts_ground[tri[2] as usize].pos);
            let cross = (p1 - p0).cross(p2 - p0);
            assert!(cross.y > 0.0, "shadow triangle wound downward: {cross}");
        }

        // Circular falloff: center alpha > inner ring alpha > outer ring alpha == 0.0.
        let center_a = verts_ground[0].color[3];
        let inner_a = verts_ground[1].color[3];
        let outer_a = verts_ground[1 + SHADOW_SEGMENTS].color[3];
        assert!((center_a - SHADOW_BASE_ALPHA).abs() < 1e-5);
        assert!(inner_a > 0.0 && inner_a < center_a);
        assert_eq!(outer_a, 0.0);

        // Player width 0.6 -> exact radius 0.50 on ground.
        let max_r = verts_ground
            .iter()
            .map(|v| (v.pos[0] - 4.0).hypot(v.pos[2] + 2.0))
            .fold(0.0_f32, f32::max);
        assert!((max_r - 0.5).abs() < 1e-5, "expected radius 0.5, got {max_r}");

        // Jumping 1.0 block high halves opacity (`Render.renderShadowBlock`: (1 - h/2) * 0.5)
        // while preserving constant vanilla `shadowSize` radius (`Render.renderShadow` line 133).
        let mut verts_mid = Vec::new();
        let mut idxs_mid = Vec::new();
        assert!(build_entity_shadow_mesh(
            [4.0, 65.0, -2.0],
            64.0,
            0.6,
            1.0,
            &mut verts_mid,
            &mut idxs_mid
        ));
        assert!((verts_mid[0].color[3] - SHADOW_BASE_ALPHA * 0.5).abs() < 1e-5);
        let mid_r = verts_mid
            .iter()
            .map(|v| (v.pos[0] - 4.0).hypot(v.pos[2] + 2.0))
            .fold(0.0_f32, f32::max);
        assert!((mid_r - max_r).abs() < 1e-5, "shadow radius stays constant with height in vanilla 1.8.9");

        // At or above SHADOW_MAX_HEIGHT (2.0 blocks), shadow is culled cleanly.
        let mut verts_high = Vec::new();
        let mut idxs_high = Vec::new();
        assert!(!build_entity_shadow_mesh(
            [4.0, 66.0, -2.0],
            64.0,
            0.6,
            1.0,
            &mut verts_high,
            &mut idxs_high
        ));
        assert!(verts_high.is_empty() && idxs_high.is_empty());
    }

    #[test]
    fn nametag_projection_centers_in_viewport_applies_sneak_opacity_and_culls_at_64_blocks() {
        let cam_pos = [0.0, 2.3, 0.0];
        let view = Mat4::look_at_rh(Vec3::from(cam_pos), Vec3::new(0.0, 2.3, -10.0), Vec3::Y);
        let proj = Mat4::perspective_rh(70.0_f32.to_radians(), 16.0 / 9.0, 0.05, 256.0);
        let view_proj = proj * view;

        // Player standing directly ahead at z = -10 with feet at y = 0, height = 1.8 -> anchor y = 2.3.
        let centered = project_nametag_to_screen(
            [0.0, 0.0, -10.0],
            1.8,
            false,
            cam_pos,
            view_proj,
            1920.0,
            1080.0,
        );
        assert!(centered.visible);
        assert!((centered.x_px - 960.0).abs() < 1e-3);
        assert!((centered.y_px - 540.0).abs() < 1e-3);
        assert!((centered.distance - 10.0).abs() < 1e-4);
        assert_eq!(centered.text_opacity, 1.0);
        assert_eq!(centered.background_opacity, NAMETAG_BG_OPACITY);
        assert!(centered.see_through_walls);

        // Sneaking player at 20 blocks: visible, exact 1.8.9 0x20/0xFF opacity, not see-through.
        let sneaking = project_nametag_to_screen(
            [0.0, 0.0, -20.0],
            1.65,
            true,
            cam_pos,
            view_proj,
            1920.0,
            1080.0,
        );
        assert!(sneaking.visible);
        assert!((sneaking.text_opacity - NAMETAG_SNEAK_TEXT_OPACITY).abs() < 1e-6);
        assert!(!sneaking.see_through_walls);

        // Sneaking player beyond 32 blocks is culled.
        let sneak_far = project_nametag_to_screen(
            [0.0, 0.0, -40.0],
            1.65,
            true,
            cam_pos,
            view_proj,
            1920.0,
            1080.0,
        );
        assert!(!sneak_far.visible);

        // Standing player at 63 blocks is visible; at 65 blocks (> 64) is culled.
        let stand_edge = project_nametag_to_screen(
            [0.0, 0.0, -63.0],
            1.8,
            false,
            cam_pos,
            view_proj,
            1920.0,
            1080.0,
        );
        assert!(stand_edge.visible);

        let stand_far = project_nametag_to_screen(
            [0.0, 0.0, -65.0],
            1.8,
            false,
            cam_pos,
            view_proj,
            1920.0,
            1080.0,
        );
        assert!(!stand_far.visible);

        // Entity behind the camera is never visible.
        let behind = project_nametag_to_screen(
            [0.0, 0.0, 10.0],
            1.8,
            false,
            cam_pos,
            view_proj,
            1920.0,
            1080.0,
        );
        assert!(!behind.visible);

        // Verify higher world Y projects to smaller y_px (top-left physical pixel origin).
        let higher = project_nametag_to_screen(
            [0.0, 1.0, -10.0],
            1.8,
            false,
            cam_pos,
            view_proj,
            1920.0,
            1080.0,
        );
        assert!(higher.visible && higher.y_px < centered.y_px);

        // Entity far outside left/right viewport is not visible even when within 64 blocks.
        let off_left = project_nametag_to_screen(
            [-50.0, 0.0, -10.0],
            1.8,
            false,
            cam_pos,
            view_proj,
            1920.0,
            1080.0,
        );
        assert!(!off_left.visible);
    }

    #[test]
    fn batch_appending_preserves_index_offsets_across_held_items_and_shadows() {
        let mut verts = Vec::new();
        let mut idxs = Vec::new();

        let block_state = FirstPersonHeldItemState {
            item_id: 1,
            ..Default::default()
        };
        let sword_state = FirstPersonHeldItemState {
            item_id: 276,
            ..Default::default()
        };

        build_first_person_held_item(&block_state, &mut verts, &mut idxs);
        assert_eq!(verts.len(), HELD_BLOCK_VERTEX_COUNT);
        assert_eq!(idxs.len(), HELD_BLOCK_INDEX_COUNT);

        build_first_person_held_item(&sword_state, &mut verts, &mut idxs);
        assert_eq!(verts.len(), HELD_BLOCK_VERTEX_COUNT + HELD_ITEM_VERTEX_COUNT);
        assert_eq!(idxs.len(), HELD_BLOCK_INDEX_COUNT + HELD_ITEM_INDEX_COUNT);
        let second_min = *idxs[HELD_BLOCK_INDEX_COUNT..].iter().min().unwrap();
        let second_max = *idxs[HELD_BLOCK_INDEX_COUNT..].iter().max().unwrap();
        assert_eq!(second_min as usize, HELD_BLOCK_VERTEX_COUNT);
        assert_eq!(
            second_max as usize,
            HELD_BLOCK_VERTEX_COUNT + HELD_ITEM_VERTEX_COUNT - 1
        );

        let mut sv = Vec::new();
        let mut si = Vec::new();
        assert!(build_entity_shadow_mesh([0.0, 64.0, 0.0], 64.0, 0.6, 1.0, &mut sv, &mut si));
        assert!(build_entity_shadow_mesh([3.0, 64.0, 1.0], 64.0, 0.9, 0.8, &mut sv, &mut si));
        assert_eq!(sv.len(), 2 * SHADOW_VERTEX_COUNT);
        assert_eq!(si.len(), 2 * SHADOW_INDEX_COUNT);
        assert_eq!(*si[SHADOW_INDEX_COUNT..].iter().min().unwrap() as usize, SHADOW_VERTEX_COUNT);
        assert_eq!(
            *si[SHADOW_INDEX_COUNT..].iter().max().unwrap() as usize,
            2 * SHADOW_VERTEX_COUNT - 1
        );
    }

    #[test]
    fn item_classification_and_degenerate_inputs_are_handled_safely() {
        assert!(!is_block_item(0) && is_block_item(1) && is_block_item(255) && !is_block_item(256));
        assert!(!is_flat_item(255) && is_flat_item(256) && is_flat_item(2267));
        assert!(is_sword_item(276) && is_handheld_tool_or_weapon(276));
        assert!(is_bow_item(261) && is_handheld_tool_or_weapon(261));
        assert!(is_handheld_tool_or_weapon(278)); // diamond_pickaxe
        assert!(!is_handheld_tool_or_weapon(260)); // apple

        let mut sv = Vec::new();
        let mut si = Vec::new();
        assert!(!build_entity_shadow_mesh([0.0, 64.0, 0.0], 64.0, 0.0, 1.0, &mut sv, &mut si));
        assert!(!build_entity_shadow_mesh([0.0, 64.0, 0.0], 64.0, 0.6, 0.0, &mut sv, &mut si));
        assert!(!build_entity_shadow_mesh([f32::NAN, 64.0, 0.0], 64.0, 0.6, 1.0, &mut sv, &mut si));
        assert!(sv.is_empty() && si.is_empty());

        let invalid_screen = project_nametag_to_screen(
            [0.0, 0.0, -5.0],
            1.8,
            false,
            [0.0, 2.3, 0.0],
            Mat4::IDENTITY,
            0.0,
            1080.0,
        );
        assert!(!invalid_screen.visible);
    }

    #[test]
    fn two_layer_held_items_emit_tinted_base_and_offset_overlay_without_double_shading() {
        assert!(is_two_layer_item(373)); // potion
        assert!(is_two_layer_item(383)); // spawn egg
        assert!(is_two_layer_item(298) && is_two_layer_item(301)); // leather armor
        assert!(is_two_layer_item(402)); // firework star
        assert!(!is_two_layer_item(276)); // diamond sword

        let potion = FirstPersonHeldItemState {
            item_id: 373,
            item_uv: [0.0, 0.0, 0.125, 0.125],
            tint_rgb: [0.95, 0.15, 0.2],
            overlay_uv: Some([0.125, 0.0, 0.25, 0.125]),
            overlay_tint_rgb: [1.0, 1.0, 1.0],
            ..Default::default()
        };

        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        let kind = build_first_person_held_item(&potion, &mut verts, &mut idxs);
        assert_eq!(kind, HeldItemTextureKind::ItemAtlas);
        assert_eq!(verts.len(), 2 * HELD_ITEM_VERTEX_COUNT);
        assert_eq!(idxs.len(), 2 * HELD_ITEM_INDEX_COUNT);
        assert_valid_extruded_item_mesh("FirstPersonPotion2Layer", &verts, &idxs);

        // Layer 0 carries neutral tint_rgb (no double directional shade).
        for v in &verts[..HELD_ITEM_VERTEX_COUNT] {
            assert_eq!(v.color, [0.95, 0.15, 0.2, 1.0]);
        }
        // Layer 1 carries neutral overlay_tint_rgb and sits strictly outside layer 0 along local Z.
        for v in &verts[HELD_ITEM_VERTEX_COUNT..] {
            assert_eq!(v.color, [1.0, 1.0, 1.0, 1.0]);
            assert!((0.125 - 1e-6..=0.25 + 1e-6).contains(&v.uv[0]));
        }

        // Front face (+Z, vertex 8) of overlay is offset outward along the face normal relative to layer 0.
        let p0 = Vec3::from(verts[8].pos);
        let p1 = Vec3::from(verts[HELD_ITEM_VERTEX_COUNT + 8].pos);
        let n0 = Vec3::from(verts[8].normal);
        let delta_along_normal = (p1 - p0).dot(n0);
        assert!(
            delta_along_normal > 1e-4,
            "overlay front face must be offset outward along normal: {delta_along_normal}"
        );
    }

    #[test]
    fn non_cube_blocks_render_as_extruded_flat_prisms_and_rods_use_handheld_rod_orientation() {
        let flat_blocks: &[i16] = &[
            6, 27, 28, 30, 31, 32, 37, 38, 39, 40, 50, 65, 66, 69, 75, 76, 101, 102, 106, 111,
            131, 157, 160, 166, 175,
        ];
        for &id in flat_blocks {
            assert!(is_flat_block_item(id), "expected flat block id {id}");
            assert!(!is_block_item(id), "flat block id {id} must not be classified as cube");
            assert!(is_flat_item(id), "flat block id {id} must use flat display transform");
        }

        // Torch (50) renders as a thin extruded prism using BlockAtlas UVs (not a 1x1x1 cube).
        let torch = FirstPersonHeldItemState {
            item_id: 50,
            block_uvs: HeldBlockFaceUvs::all([0.25, 0.25, 0.3125, 0.3125]),
            ..Default::default()
        };
        let mut tv = Vec::new();
        let mut ti = Vec::new();
        let kind = build_first_person_held_item(&torch, &mut tv, &mut ti);
        assert_eq!(kind, HeldItemTextureKind::BlockAtlas);
        assert_eq!(tv.len(), HELD_ITEM_VERTEX_COUNT);
        assert_valid_extruded_item_mesh("FirstPersonTorch", &tv, &ti);

        // Verify thin prism thickness (edge along Z is 1/16 of width/height, vs 1.0 for a cube).
        let front_c = (Vec3::from(tv[8].pos) + Vec3::from(tv[9].pos) + Vec3::from(tv[10].pos) + Vec3::from(tv[11].pos)) * 0.25;
        let back_c = (Vec3::from(tv[12].pos) + Vec3::from(tv[13].pos) + Vec3::from(tv[14].pos) + Vec3::from(tv[15].pos)) * 0.25;
        let thickness = (front_c - back_c).length();
        let width = (Vec3::from(tv[10].pos) - Vec3::from(tv[9].pos)).length();
        assert!(
            thickness < width * 0.1,
            "torch should be a thin extruded sprite, not a cube: thickness={thickness}, width={width}"
        );

        // Fishing rod (346) & carrot on a stick (398) use flipped handheld_rod orientation (Ry +45° vs Ry -135°).
        assert!(is_handheld_rod_item(346) && is_handheld_rod_item(398) && !is_handheld_rod_item(276));
        let sword_mat = first_person_held_item_transform(&FirstPersonHeldItemState {
            item_id: 276,
            ..Default::default()
        });
        let rod_mat = first_person_held_item_transform(&FirstPersonHeldItemState {
            item_id: 346,
            ..Default::default()
        });
        let carrot_rod_mat = first_person_held_item_transform(&FirstPersonHeldItemState {
            item_id: 398,
            ..Default::default()
        });
        assert_ne!(sword_mat, rod_mat);
        assert_eq!(rod_mat, carrot_rod_mat);

        // Verify rod sprite's top-right tip (+hx, +hy) projects further forward (-Z) than its bottom-left handle (-hx, -hy).
        let mut rv = Vec::new();
        let mut ri = Vec::new();
        build_first_person_held_item(
            &FirstPersonHeldItemState {
                item_id: 346,
                ..Default::default()
            },
            &mut rv,
            &mut ri,
        );
        assert_valid_extruded_item_mesh("FirstPersonFishingRod", &rv, &ri);
        let rod_handle = Vec3::from(rv[9].pos);
        let rod_tip = Vec3::from(rv[11].pos);
        assert!(
            rod_tip.z < rod_handle.z,
            "fishing rod tip should project forward (-Z) ahead of handle: handle={rod_handle}, tip={rod_tip}"
        );
    }

    #[test]
    fn item_model_generator_rgba_extrusion_builds_exact_pixel_boundary_side_quads() {
        let tile = [0.25_f32, 0.5, 0.5, 0.75];

        // 1. Fully opaque 16×16 texture -> 2 front/back faces + 4 merged perimeter spans = 6 quads.
        let solid_rgba = vec![255u8; 16 * 16 * 4];
        let mut sv = Vec::new();
        let mut si = Vec::new();
        build_extruded_item_quads_from_rgba(
            &solid_rgba,
            16,
            16,
            tile,
            Mat4::IDENTITY,
            DEFAULT_COLOR,
            &mut sv,
            &mut si,
        );
        assert_eq!(sv.len(), 6 * 4);
        assert_eq!(si.len(), 6 * 6);
        assert_valid_extruded_item_mesh("Solid16x16RGBA", &sv, &si);

        // 2. Single opaque pixel at (7, 8) inside transparent 16×16 -> 2 faces + 4 exact pixel-side quads.
        let mut dot_rgba = vec![0u8; 16 * 16 * 4];
        let dot_idx = (8 * 16 + 7) * 4;
        dot_rgba[dot_idx..dot_idx + 4].copy_from_slice(&[255, 0, 0, 255]);
        let mut dv = Vec::new();
        let mut di = Vec::new();
        build_extruded_item_quads_from_rgba(
            &dot_rgba,
            16,
            16,
            tile,
            Mat4::IDENTITY,
            DEFAULT_COLOR,
            &mut dv,
            &mut di,
        );
        assert_eq!(dv.len(), 6 * 4);
        assert_eq!(di.len(), 6 * 6);
        assert_valid_extruded_item_mesh("SinglePixelRGBA", &dv, &di);
        // Side quads (quads 2..6) wrap exact pixel (7, 8) with 1/16 thickness and texel-center UV.
        let expected_u_center = tile[0] + (tile[2] - tile[0]) * (7.5 / 16.0);
        let expected_v_center = tile[1] + (tile[3] - tile[1]) * (8.5 / 16.0);
        // Quad 2: UP (+Y) at y = 0.5 - 8/16 = 0.0, x in [-1/16..0], z in [-1/32..+1/32].
        let up_q = &dv[2 * 4..3 * 4];
        assert_eq!(up_q[0].normal, [0.0, 1.0, 0.0]);
        assert!((up_q[0].pos[1] - 0.0).abs() < 1e-6);
        assert!((up_q[0].uv[1] - expected_v_center).abs() < 1e-6);
        // Quad 3: DOWN (-Y) at y = 0.5 - 9/16 = -0.0625.
        let down_q = &dv[3 * 4..4 * 4];
        assert_eq!(down_q[0].normal, [0.0, -1.0, 0.0]);
        assert!((down_q[0].pos[1] - (-1.0 / 16.0)).abs() < 1e-6);
        // Quad 4: LEFT (-X) at x = 7/16 - 0.5 = -0.0625.
        let left_q = &dv[4 * 4..5 * 4];
        assert_eq!(left_q[0].normal, [-1.0, 0.0, 0.0]);
        assert!((left_q[0].pos[0] - (-1.0 / 16.0)).abs() < 1e-6);
        assert!((left_q[0].uv[0] - expected_u_center).abs() < 1e-6);
        // Quad 5: RIGHT (+X) at x = 8/16 - 0.5 = 0.0.
        let right_q = &dv[5 * 4..6 * 4];
        assert_eq!(right_q[0].normal, [1.0, 0.0, 0.0]);
        assert!((right_q[0].pos[0] - 0.0).abs() < 1e-6);
        assert!((right_q[0].uv[0] - expected_u_center).abs() < 1e-6);

        // 3. Disjoint fork on row 4 (pixels x=2..=4 and x=10..=12 separated by transparency)
        // shares one UP and one DOWN span, with transparent pixels cut out by the sprite.
        let mut fork_rgba = vec![0u8; 16 * 16 * 4];
        for px in [2usize, 3, 4, 10, 11, 12] {
            let idx = (4 * 16 + px) * 4;
            fork_rgba[idx..idx + 4].copy_from_slice(&[200, 200, 200, 255]);
        }
        let mut fv = Vec::new();
        let mut fi = Vec::new();
        build_extruded_item_quads_from_rgba(
            &fork_rgba,
            16,
            16,
            tile,
            Mat4::IDENTITY,
            DEFAULT_COLOR,
            &mut fv,
            &mut fi,
        );
        // 2 faces + UP + DOWN + 2 LEFT + 2 RIGHT = 8 quads.
        assert_eq!(fv.len(), 8 * 4);
        assert_eq!(fi.len(), 8 * 6);
        assert_valid_extruded_item_mesh("ForkSpriteRGBA", &fv, &fi);

        // 4. Invalid/empty RGBA falls back cleanly to 66-quad 16×16 GPU alpha-cutout slices.
        let mut fb_v = Vec::new();
        let mut fb_i = Vec::new();
        build_extruded_item_quads_from_rgba(
            &[],
            0,
            0,
            tile,
            Mat4::IDENTITY,
            DEFAULT_COLOR,
            &mut fb_v,
            &mut fb_i,
        );
        assert_eq!(fb_v.len(), HELD_ITEM_VERTEX_COUNT);
        assert_eq!(fb_i.len(), HELD_ITEM_INDEX_COUNT);
        assert_valid_extruded_item_mesh("FallbackSlices", &fb_v, &fb_i);
    }

    #[test]
    fn partial_height_held_blocks_have_closed_boxes_and_cropped_side_uvs_and_atlas_subtile_crop() {
        // 1. Enchanting Table (116): closed 16x12x16 (y: 0..0.75) with side v cropped to 4/16..16/16.
        let side_tile = [0.25_f32, 0.5, 0.5, 0.75];
        let top_tile = [0.0_f32, 0.0, 0.25, 0.25];
        let bot_tile = [0.5_f32, 0.0, 0.75, 0.25];
        let mut enc_v = Vec::new();
        let mut enc_i = Vec::new();
        append_held_block_for_item_id(
            116,
            Mat4::IDENTITY,
            &HeldBlockFaceUvs::top_bottom_side(top_tile, bot_tile, side_tile),
            DEFAULT_COLOR,
            None,
            [1.0, 1.0, 1.0],
            &mut enc_v,
            &mut enc_i,
        );
        assert_eq!(enc_v.len(), HELD_BLOCK_VERTEX_COUNT);
        assert_eq!(enc_i.len(), HELD_BLOCK_INDEX_COUNT);
        assert_valid_box_mesh("HeldEnchantingTable", &enc_v, &enc_i);

        // Top face (quad 0) sits flush at y = +0.25 (= 12/16 - 0.5), bottom (quad 1) at y = -0.5.
        for v in &enc_v[0..4] {
            assert!((v.pos[1] - 0.25).abs() < 1e-6, "top face y={}", v.pos[1]);
        }
        for v in &enc_v[4..8] {
            assert!((v.pos[1] - (-0.5)).abs() < 1e-6, "bottom face y={}", v.pos[1]);
        }
        // Side faces (quads 2..6) span y in [-0.5..+0.25] with v in [v0 + 4/16*dv .. v1].
        let expected_v_top = side_tile[1] + (side_tile[3] - side_tile[1]) * (4.0 / 16.0);
        for q in enc_v[8..24].chunks_exact(4) {
            let max_y = q.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
            let min_y = q.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
            let min_v = q.iter().map(|v| v.uv[1]).fold(f32::INFINITY, f32::min);
            let max_v = q.iter().map(|v| v.uv[1]).fold(f32::NEG_INFINITY, f32::max);
            assert!((max_y - 0.25).abs() < 1e-6);
            assert!((min_y - (-0.5)).abs() < 1e-6);
            assert!((min_v - expected_v_top).abs() < 1e-6);
            assert!((max_v - side_tile[3]).abs() < 1e-6);
        }

        // 2. Verify partial heights for slabs, daylight detector, end portal frame, carpet, snow, anvil.
        for &(id, expected_h) in &[
            (44_i16, 0.5_f32),
            (126, 0.5),
            (182, 0.5),
            (151, 0.375),
            (178, 0.375),
            (120, 0.8125),
            (171, 0.0625),
            (78, 0.125),
            (92, 0.5),
        ] {
            let mut bv = Vec::new();
            let mut bi = Vec::new();
            append_held_block_for_item_id(
                id,
                Mat4::IDENTITY,
                &HeldBlockFaceUvs::default(),
                DEFAULT_COLOR,
                None,
                [1.0, 1.0, 1.0],
                &mut bv,
                &mut bi,
            );
            assert_valid_box_mesh("PartialBlock", &bv, &bi);
            let min_y = bv.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
            let max_y = bv.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
            assert!(
                ((max_y - min_y) - expected_h).abs() < 1e-5,
                "block {id} height={} expected {expected_h}",
                max_y - min_y
            );
        }

        // Anvil (145) emits exact 4-box anvil.json geometry.
        let mut av = Vec::new();
        let mut ai = Vec::new();
        let anvil_state = FirstPersonHeldItemState {
            item_id: 145,
            ..Default::default()
        };
        assert_eq!(
            build_first_person_held_item(&anvil_state, &mut av, &mut ai),
            HeldItemTextureKind::BlockAtlas
        );
        assert_eq!(av.len(), 4 * HELD_BLOCK_VERTEX_COUNT);
        assert_eq!(ai.len(), 4 * HELD_BLOCK_INDEX_COUNT);
        assert_valid_box_mesh("HeldAnvil", &av, &ai);

        // 3. Multi-tile atlas cropping in `build_extruded_item_quads_from_rgba`:
        // Put opaque noise across a 64x64 atlas, and a single opaque pixel inside tile (2, 1)
        // [x: 32..48, y: 16..32]. Cropping must produce ONLY 2 faces + 4 side quads = 6 quads!
        let mut atlas = vec![255u8; 64 * 64 * 4];
        for py in 16..32 {
            for px in 32..48 {
                let idx = (py * 64 + px) * 4;
                atlas[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
        let single_idx = ((16 + 5) * 64 + (32 + 6)) * 4;
        atlas[single_idx..single_idx + 4].copy_from_slice(&[180, 120, 40, 255]);
        let rail_tile_uv = [32.0 / 64.0, 16.0 / 64.0, 48.0 / 64.0, 32.0 / 64.0];
        let mut cv = Vec::new();
        let mut ci = Vec::new();
        build_extruded_item_quads_from_rgba(
            &atlas,
            64,
            64,
            rail_tile_uv,
            Mat4::IDENTITY,
            DEFAULT_COLOR,
            &mut cv,
            &mut ci,
        );
        assert_eq!(cv.len(), 6 * 4, "multi-tile atlas must crop strictly to item_uv sub-tile");
        assert_eq!(ci.len(), 6 * 6);
        assert_valid_extruded_item_mesh("CroppedAtlasTile", &cv, &ci);
    }

    #[test]
    fn third_person_hand_riding_pitches_arm_forward_and_suppresses_sneak_shift() {
        let standing = PlayerAnimState {
            held_item_right: 1,
            ..PlayerAnimState::default()
        };
        let standing_mat = third_person_right_hand_transform_full(
            ThirdPersonHolder::Player,
            [0.0, 64.0, 0.0],
            &standing,
            false,
            false,
            false,
        );
        let riding_mat = third_person_right_hand_transform_full(
            ThirdPersonHolder::Player,
            [0.0, 64.0, 0.0],
            &standing,
            false,
            false,
            true,
        );
        let p_stand = standing_mat.transform_point3(Vec3::ZERO);
        let p_ride = riding_mat.transform_point3(Vec3::ZERO);
        assert!(
            (p_ride - p_stand).length() > 0.05,
            "riding must pitch right hand forward by -PI/5 matching ModelBiped seated pose"
        );

        let sneaking_riding = PlayerAnimState {
            is_sneaking: true,
            ..standing
        };
        let ride_sneak_mat = third_person_right_hand_transform_full(
            ThirdPersonHolder::Player,
            [0.0, 64.0, 0.0],
            &sneaking_riding,
            false,
            false,
            true,
        );
        let p_ride_sneak = ride_sneak_mat.transform_point3(Vec3::ZERO);
        assert!(
            (p_ride_sneak - p_ride).length() < 1e-5,
            "sneak offset must be suppressed while seated/riding"
        );
    }

    #[test]
    fn barrier_and_hopper_route_to_item_atlas_in_first_and_third_person() {
        assert!(item_uses_item_atlas(154)); // Hopper -> items/hopper.png
        assert!(item_uses_item_atlas(166)); // Barrier -> items/barrier.png
        assert!(item_uses_item_atlas(276)); // Diamond Sword
        assert!(!item_uses_item_atlas(1)); // Stone -> BlockAtlas
        assert!(!item_uses_item_atlas(50)); // Torch -> BlockAtlas

        let item_tile = [0.25_f32, 0.5, 0.3125, 0.5625];
        let block_tile = [0.75_f32, 0.75, 0.8125, 0.8125];

        for id in [154_i16, 166_i16] {
            assert!(is_flat_block_item(id));
            assert!(is_flat_item(id));
            assert!(!is_block_item(id));

            // First-person held item routes to ItemAtlas and samples `item_uv`.
            let fp = FirstPersonHeldItemState {
                item_id: id,
                block_uvs: HeldBlockFaceUvs::all(block_tile),
                item_uv: item_tile,
                ..Default::default()
            };
            let mut fv = Vec::new();
            let mut fi = Vec::new();
            let fp_kind = build_first_person_held_item(&fp, &mut fv, &mut fi);
            assert_eq!(fp_kind, HeldItemTextureKind::ItemAtlas, "FP item {id} must use ItemAtlas");
            assert_eq!(fv.len(), HELD_ITEM_VERTEX_COUNT);
            assert_valid_extruded_item_mesh("FPItemAtlasBlock", &fv, &fi);
            for v in &fv {
                assert!((item_tile[0] - 1e-6..=item_tile[2] + 1e-6).contains(&v.uv[0]));
                assert!((item_tile[1] - 1e-6..=item_tile[3] + 1e-6).contains(&v.uv[1]));
            }

            // Third-person held item also routes to ItemAtlas and samples `item_uv`.
            let tp = ThirdPersonHeldItem {
                item_id: id,
                block_uvs: HeldBlockFaceUvs::all(block_tile),
                item_uv: item_tile,
                ..Default::default()
            };
            let mut tv = Vec::new();
            let mut ti = Vec::new();
            let tp_kind = build_third_person_held_item(
                ThirdPersonHolder::Player,
                [0.0, 64.0, 0.0],
                &PlayerAnimState::default(),
                &tp,
                &mut tv,
                &mut ti,
            );
            assert_eq!(
                tp_kind,
                Some(HeldItemTextureKind::ItemAtlas),
                "TP item {id} must use ItemAtlas"
            );
            assert_eq!(tv.len(), HELD_ITEM_VERTEX_COUNT);
            assert_valid_extruded_item_mesh("TPItemAtlasBlock", &tv, &ti);
            for v in &tv {
                assert!((item_tile[0] - 1e-6..=item_tile[2] + 1e-6).contains(&v.uv[0]));
                assert!((item_tile[1] - 1e-6..=item_tile[3] + 1e-6).contains(&v.uv[1]));
            }
        }
    }

    #[test]
    fn cached_extruded_sprite_mesh_matches_direct_rgba_extrusion_1_to_1() {
        // Build a synthetic 16x16 sword-like sprite (diagonal opaque pixels + hilt).
        let mut rgba = vec![0u8; 16 * 16 * 4];
        for i in 2..14 {
            let idx = ((15 - i) * 16 + i) * 4;
            rgba[idx..idx + 4].copy_from_slice(&[80, 220, 240, 255]);
        }
        let uv = [0.0, 0.0, 1.0, 1.0];
        let tint = [0.9, 0.75, 0.5, 1.0];
        let cached = CachedExtrudedSpriteMesh::build_from_rgba(&rgba, 16, 16, uv, None);
        assert!(
            cached.verts.len() < HELD_ITEM_VERTEX_COUNT,
            "pixel-tight cached mesh ({}) should have far fewer verts than 66-slice fallback ({})",
            cached.verts.len(),
            HELD_ITEM_VERTEX_COUNT
        );

        // Test both proper rigid rotation + scale AND negative-determinant reflection (player hand!).
        let mats = [
            Mat4::from_translation(Vec3::new(12.5, 65.25, -4.75))
                * Mat4::from_rotation_y(0.73)
                * Mat4::from_rotation_x(-0.41)
                * Mat4::from_scale(Vec3::new(0.85, 0.85, 0.85)),
            Mat4::from_translation(Vec3::new(-3.0, 70.0, 9.0))
                * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
                * Mat4::from_rotation_z(1.1)
                * Mat4::from_scale(Vec3::new(0.55, 0.65, 0.75)),
        ];
        for mat in mats {
            let mut ref_v = Vec::new();
            let mut ref_i = Vec::new();
            build_extruded_item_quads_from_rgba(&rgba, 16, 16, uv, mat, tint, &mut ref_v, &mut ref_i);

            let mut got_v = Vec::new();
            let mut got_i = Vec::new();
            cached.append_transformed(mat, tint, DEFAULT_COLOR, &mut got_v, &mut got_i);

            assert_eq!(got_v.len(), ref_v.len());
            assert_eq!(got_i, ref_i);
            for (g, r) in got_v.iter().zip(ref_v.iter()) {
                for c in 0..3 {
                    assert!(
                        (g.pos[c] - r.pos[c]).abs() < 1e-4,
                        "pos mismatch: got {:?} vs ref {:?}",
                        g.pos,
                        r.pos
                    );
                    // Direct `edge1 × edge2` subtracts translated world coordinates (`y=70`),
                    // losing ~1e-4 f32 precision on 1/16-thick edges; analytical cofactor is exact.
                    assert!(
                        (g.normal[c] - r.normal[c]).abs() < 5e-4,
                        "normal mismatch: got {:?} vs ref {:?}",
                        g.normal,
                        r.normal
                    );
                }
                assert_eq!(g.uv, r.uv);
                assert_eq!(g.color, r.color);
            }
        }
    }

    #[test]
    fn player_limbs_held_item_layer_matrix_matches_full_transform_all_poses() {
        let pos = [14.25_f32, 67.5, -23.75];
        for &is_slim in &[false, true] {
            for &is_sneaking in &[false, true] {
                for &is_riding in &[false, true] {
                    for &held_item_right in &[0u8, 1, 3] {
                        for &swing_progress in &[0.0_f32, 0.37] {
                            for &aimed_bow in &[false, true] {
                                let anim = PlayerAnimState {
                                    limb_swing: 3.14,
                                    limb_swing_amount: 0.62,
                                    age_in_ticks: 125.5,
                                    head_yaw_deg: 42.0,
                                    head_pitch_deg: -18.5,
                                    body_yaw_deg: 21.0,
                                    swing_progress,
                                    is_sneaking,
                                    held_item_right,
                                    aimed_bow,
                                    hurt_flash: false,
                                };
                                let mut p_anim = crate::mobs::player::PlayerAnimState::from(anim);
                                p_anim.slim_arms = is_slim;
                                p_anim.is_riding = is_riding;
                                p_anim.aiming_bow = aimed_bow;
                                let mut model = crate::mobs::player::ModelPlayer::new(is_slim);
                                model.set_rotation_angles(&p_anim);
                                let limbs = model.compute_limb_matrices(pos, &p_anim, None);
                                let fast =
                                    limbs.held_item_layer_matrix(is_slim, is_sneaking, is_riding);
                                let reference = third_person_right_hand_transform_full(
                                    ThirdPersonHolder::Player,
                                    pos,
                                    &anim,
                                    is_slim,
                                    false,
                                    is_riding,
                                ) * Mat4::from_rotation_x(-PI);
                                let fa = fast.to_cols_array();
                                let ra = reference.to_cols_array();
                                for i in 0..16 {
                                    assert!(
                                        (fa[i] - ra[i]).abs() < 1e-4,
                                        "mismatch idx={i} slim={is_slim} sneak={is_sneaking} ride={is_riding} held={held_item_right} swing={swing_progress} bow={aimed_bow}: fast={} ref={}",
                                        fa[i],
                                        ra[i]
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn cached_held_and_worn_block_local_meshes_match_cpu_1_to_1() {
        let uvs = HeldBlockFaceUvs {
            top: [0.0, 0.0, 0.25, 0.25],
            bottom: [0.25, 0.0, 0.5, 0.25],
            north: [0.5, 0.0, 0.75, 0.25],
            south: [0.75, 0.0, 1.0, 0.25],
            east: [0.0, 0.25, 0.25, 0.5],
            west: [0.25, 0.25, 0.5, 0.5],
        };
        let base_tint = [0.95, 0.9, 0.85, 1.0];
        let grass_top_tint = [0.48, 0.78, 0.32, 1.0];
        // Both rigid positive-det and reflected third-person hand matrices
        let mats = [
            Mat4::from_translation(Vec3::new(10.5, 64.25, -7.5))
                * Mat4::from_rotation_y(0.8)
                * CachedExtrudedSpriteMesh::third_person_held_block_local_matrix(),
            Mat4::from_translation(Vec3::new(-4.0, 72.0, 12.0))
                * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
                * Mat4::from_rotation_x(0.45)
                * CachedExtrudedSpriteMesh::third_person_held_block_local_matrix(),
        ];

        for &(item_id, top_opt) in &[
            (2i16, Some(grass_top_tint)),
            (1i16, None),
            (53i16, None),
            (85i16, None),
            (145i16, None),
            (154i16, None),
        ] {
            let cached = CachedExtrudedSpriteMesh::build_held_block_local(item_id, &uvs);
            let overlay = top_opt.unwrap_or(base_tint);
            for mat in mats {
                let mut ref_v = Vec::new();
                let mut ref_i = Vec::new();
                append_held_block_for_item_id(
                    item_id,
                    mat,
                    &uvs,
                    base_tint,
                    top_opt,
                    [1.0; 3],
                    &mut ref_v,
                    &mut ref_i,
                );

                let mut got_v = Vec::new();
                let mut got_i = Vec::new();
                cached.append_transformed(mat, base_tint, overlay, &mut got_v, &mut got_i);

                assert_eq!(got_v.len(), ref_v.len(), "vert count mismatch for id={item_id}");
                assert_eq!(got_i.len(), ref_i.len(), "idx count mismatch for id={item_id}");
                // Every quad in `got_v` (partitioned non-top then top) must match a quad in `ref_v` 1:1.
                let mut matched = vec![false; ref_v.len() / 4];
                for q in 0..(got_v.len() / 4) {
                    let gq = &got_v[q * 4..q * 4 + 4];
                    let found = (0..(ref_v.len() / 4)).find(|&rq| {
                        !matched[rq]
                            && (0..4).all(|k| {
                                let g = gq[k];
                                let r = ref_v[rq * 4 + k];
                                (0..3).all(|c| {
                                    (g.pos[c] - r.pos[c]).abs() < 1e-4
                                        && (g.normal[c] - r.normal[c]).abs() < 5e-4
                                }) && g.uv == r.uv
                                    && (0..4).all(|c| (g.color[c] - r.color[c]).abs() < 1e-5)
                            })
                    });
                    let rq = found.unwrap_or_else(|| {
                        panic!("unmatched GPU held block quad q={q} for item_id={item_id}")
                    });
                    matched[rq] = true;
                }
            }
        }

        // Verify ArmorStand worn head block (`build_worn_block_local` + `armor_stand_worn_block_world_matrix`)
        // matches CPU `build_armor_stand_worn_block_mesh_ex` 1:1 including negative head scale!
        for &is_small in &[false, true] {
            let pose = crate::map_and_banner::ArmorStandPose {
                yaw_deg: 135.0,
                head: [12.0, -25.0, 5.0],
                body: [0.0, 15.0, 0.0],
                is_small,
                ..Default::default()
            };
            let worn_cached = CachedExtrudedSpriteMesh::build_worn_block_local(&uvs);
            let worn_mat = crate::armor_layers::armor_stand_worn_block_world_matrix(
                [8.5, 65.0, -3.25],
                &pose,
                None,
            );
            let mut got_v = Vec::new();
            let mut got_i = Vec::new();
            worn_cached.append_transformed(
                worn_mat,
                DEFAULT_COLOR,
                DEFAULT_COLOR,
                &mut got_v,
                &mut got_i,
            );

            let mut ref_v = Vec::new();
            let mut ref_i = Vec::new();
            crate::armor_layers::build_armor_stand_worn_block_mesh_ex(
                [8.5, 65.0, -3.25],
                &pose,
                None,
                &uvs,
                &mut ref_v,
                &mut ref_i,
            );
            assert_eq!(got_v.len(), ref_v.len());
            assert_eq!(got_i, ref_i);
            for (g, r) in got_v.iter().zip(ref_v.iter()) {
                for c in 0..3 {
                    assert!((g.pos[c] - r.pos[c]).abs() < 1e-4, "worn pos mismatch");
                    assert!((g.normal[c] - r.normal[c]).abs() < 5e-4, "worn normal mismatch");
                }
                assert_eq!(g.uv, r.uv);
                assert_eq!(g.color, r.color);
            }
        }
    }
}
