//! Exact Minecraft 1.8.9 `TileEntitySpecialRenderer` geometry and animation mesh builders.
//!
//! All dimensions, pivots, UV coordinates, texture dimensions, and transforms follow the
//! decompiled vanilla Minecraft 1.8.9 models and renderers:
//! - `ModelChest` / `ModelLargeChest` + `TileEntityChestRenderer`
//! - `ModelSign` + `TileEntitySignRenderer`
//! - `ModelSkeletonHead` + `TileEntitySkullRenderer`
//! - `ModelBanner` + `TileEntityBannerRenderer`
//! - `TileEntityBeaconRenderer`
//! - `ModelBook` + `TileEntityEnchantmentTableRenderer`

use core::f32::consts::{FRAC_PI_2, PI};
#[cfg(test)]
use core::f32::consts::FRAC_PI_4;
use glam::{Mat4, Vec3};

use crate::box_mesh::{
    BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex, GpuEntityBoxInstance, MODEL_SCALE,
    ModelBoxPart, pack_rgba8_unorm,
};

/// Neutral white vertex tint (`[1.0, 1.0, 1.0, 1.0]`).
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Render scale shared by signs and banners (`2.0 / 3.0 = 0.6666667` in `TileEntitySignRenderer`
/// and `TileEntityBannerRenderer`).
const SIGN_BANNER_SCALE: f32 = 2.0 / 3.0;

/// Single-chest texture sheet width in pixels (`textures/entity/chest/normal.png`).
pub const CHEST_TEX_WIDTH: f32 = 64.0;
/// Single-chest texture sheet height in pixels.
pub const CHEST_TEX_HEIGHT: f32 = 64.0;
/// Double-chest texture sheet width in pixels (`textures/entity/chest/normal_double.png`).
pub const LARGE_CHEST_TEX_WIDTH: f32 = 128.0;
/// Double-chest texture sheet height in pixels.
pub const LARGE_CHEST_TEX_HEIGHT: f32 = 64.0;

/// Sign texture sheet width in pixels (`textures/entity/sign.png`).
pub const SIGN_TEX_WIDTH: f32 = 64.0;
/// Sign texture sheet height in pixels.
pub const SIGN_TEX_HEIGHT: f32 = 32.0;

/// Skull texture sheet width in pixels (`ModelSkeletonHead(0, 0, 64, 32)`).
pub const SKULL_TEX_WIDTH: f32 = 64.0;
/// Skull texture sheet height in pixels.
pub const SKULL_TEX_HEIGHT: f32 = 32.0;

/// Banner texture sheet width in pixels (`textures/entity/banner_base.png`).
pub const BANNER_TEX_WIDTH: f32 = 64.0;
/// Banner texture sheet height in pixels.
pub const BANNER_TEX_HEIGHT: f32 = 64.0;

/// Enchanting table book texture sheet width in pixels (`textures/entity/enchanting_table_book.png`).
pub const BOOK_TEX_WIDTH: f32 = 64.0;
/// Enchanting table book texture sheet height in pixels.
pub const BOOK_TEX_HEIGHT: f32 = 32.0;

/// Vertices emitted per chest (`3` cuboids: lid, knob, base).
pub const CHEST_VERTEX_COUNT: usize = 3 * BOX_VERTEX_COUNT;
/// Indices emitted per chest (`3` cuboids).
pub const CHEST_INDEX_COUNT: usize = 3 * BOX_INDEX_COUNT;

/// Vertices emitted per standing sign (`2` cuboids: board + standing post).
pub const STANDING_SIGN_VERTEX_COUNT: usize = 2 * BOX_VERTEX_COUNT;
/// Indices emitted per standing sign (`2` cuboids).
pub const STANDING_SIGN_INDEX_COUNT: usize = 2 * BOX_INDEX_COUNT;
/// Vertices emitted per wall sign (`1` cuboid: board only).
pub const WALL_SIGN_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;
/// Indices emitted per wall sign (`1` cuboid).
pub const WALL_SIGN_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Vertices emitted per skull (`1` cuboid).
pub const SKULL_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;
/// Indices emitted per skull (`1` cuboid).
pub const SKULL_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Vertices emitted per standing banner (`3` cuboids: slate, pole, crossbar).
pub const STANDING_BANNER_VERTEX_COUNT: usize = 3 * BOX_VERTEX_COUNT;
/// Indices emitted per standing banner (`3` cuboids).
pub const STANDING_BANNER_INDEX_COUNT: usize = 3 * BOX_INDEX_COUNT;
/// Vertices emitted per wall banner (`2` cuboids: slate, crossbar).
pub const WALL_BANNER_VERTEX_COUNT: usize = 2 * BOX_VERTEX_COUNT;
/// Indices emitted per wall banner (`2` cuboids).
pub const WALL_BANNER_INDEX_COUNT: usize = 2 * BOX_INDEX_COUNT;

/// Vertices emitted per active beacon beam (`4` inner core quads + `4` outer glow quads).
pub const BEACON_BEAM_VERTEX_COUNT: usize = 8 * 4;
/// Indices emitted per active beacon beam (`8` quads * `6` indices).
pub const BEACON_BEAM_INDEX_COUNT: usize = 8 * 6;

/// Vertices emitted per enchanting table book (`2` page cuboids + `5` two-sided thin plates).
pub const ENCHANTING_BOOK_VERTEX_COUNT: usize = 2 * BOX_VERTEX_COUNT + 5 * 8;
/// Indices emitted per enchanting table book (`2` page cuboids + `5` two-sided thin plates).
pub const ENCHANTING_BOOK_INDEX_COUNT: usize = 2 * BOX_INDEX_COUNT + 5 * 12;

/// Vertices emitted per End Portal horizontal starry plane (`1` quad = `4`).
pub const END_PORTAL_VERTEX_COUNT: usize = 4;
/// Indices emitted per End Portal horizontal starry plane (`1` quad = `6`).
pub const END_PORTAL_INDEX_COUNT: usize = 6;

/// Number of additive starry parallax layers emitted by [`build_end_portal_parallax_mesh`]
/// matching `TileEntityEndPortalRenderer.java` (`for (int i = 0; i < 16; i++)`: layer `0` is the
/// dark `end_sky.png` base, layers `1..=15` are additive `end_portal.png` starfield layers).
pub const END_PORTAL_PARALLAX_LAYER_COUNT: usize = 15;
/// Vertices emitted into the additive starfield layer batch per End Portal block (`15 * 4 = 60`).
pub const END_PORTAL_PARALLAX_VERTEX_COUNT: usize = END_PORTAL_PARALLAX_LAYER_COUNT * 4;
/// Indices emitted into the additive starfield layer batch per End Portal block (`15 * 6 = 90`).
pub const END_PORTAL_PARALLAX_INDEX_COUNT: usize = END_PORTAL_PARALLAX_LAYER_COUNT * 6;

/// Exact Minecraft 1.8.9 `TileEntityChestRenderer` cubic lid ease-out opening angle in radians
/// (`0.0..=FRAC_PI_2`) from raw `TileEntityChest.lidAngle` progress (`0.0..=1.0`):
/// `f = 1.0 - lid; f = 1.0 - f * f * f; angle = f * PI / 2`.
#[inline]
#[must_use]
pub fn chest_lid_angle_rad(lid_progress: f32) -> f32 {
    let f = 1.0 - lid_progress.clamp(0.0, 1.0);
    let eased = 1.0 - f * f * f;
    eased * FRAC_PI_2
}

/// Exact Minecraft 1.8.9 `TileEntityChestRenderer.java` (lines 135-137) signed `chestLid.rotateAngleX`
/// in radians (`-FRAC_PI_2..=0.0`): `-(eased * PI / 2)`.
#[cfg(test)]
#[inline]
#[must_use]
fn chest_lid_rotate_x(lid_progress: f32) -> f32 {
    -chest_lid_angle_rad(lid_progress)
}

/// Builds and appends a Minecraft 1.8.9 single or double chest mesh at `block_pos`, applying the
/// exact `TileEntityChestRenderer` cubic lid ease-out (`f = 1 - lid; f = 1 - f^3; angle = f * PI/2`)
/// to raw `lid_progress` in `0.0..=1.0`.
pub fn build_chest_mesh_eased(
    block_pos: [f32; 3],
    facing: u8,
    lid_progress: f32,
    is_double: bool,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_chest_mesh(
        block_pos,
        facing,
        chest_lid_angle_rad(lid_progress),
        is_double,
        verts,
        indices,
    );
}

/// Builds and appends a Minecraft 1.8.9 single (`ModelChest`) or double (`ModelLargeChest`)
/// chest mesh at `block_pos`.
///
/// - `facing`: vanilla 1.8.9 chest block metadata / `EnumFacing` index:
///   `2` = North (`-Z`), `3` = South (`+Z`), `4` = West (`-X`), `5` = East (`+X`).
/// - `lid_angle_rad`: lid opening angle in `0.0..=FRAC_PI_2` (`0.0` closed, `PI/2` fully open).
/// - `is_double`: `false` uses `ModelChest` (`14×10×14` base, `14×5×14` lid, `64×64` UVs);
///   `true` uses `ModelLargeChest` (`30×10×14` base, `30×5×14` lid, `128×64` UVs), extending
///   into `+X` for North/South facings and `+Z` for West/East facings just like
///   `TileEntityChestRenderer`.
pub fn build_chest_mesh(
    block_pos: [f32; 3],
    facing: u8,
    lid_angle_rad: f32,
    is_double: bool,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (width, knob_pivot_x, tex_w, tex_h) = if is_double {
        (30_u32, 16.0_f32, LARGE_CHEST_TEX_WIDTH, LARGE_CHEST_TEX_HEIGHT)
    } else {
        (14_u32, 8.0_f32, CHEST_TEX_WIDTH, CHEST_TEX_HEIGHT)
    };

    let open_rad = lid_angle_rad.clamp(0.0, FRAC_PI_2);

    // ModelChest.java / ModelLargeChest.java exact boxes and pivots.
    let mut chest_lid = ModelBoxPart::new(
        0,
        0,
        [0.0, -5.0, -14.0],
        [width, 5, 14],
        0.0,
        [1.0, 7.0, 15.0],
    )
    .with_texture_size(tex_w, tex_h);
    chest_lid.rotate_x = -open_rad;

    let mut chest_knob = ModelBoxPart::new(
        0,
        0,
        [-1.0, -2.0, -15.0],
        [2, 4, 1],
        0.0,
        [knob_pivot_x, 7.0, 15.0],
    )
    .with_texture_size(tex_w, tex_h);
    chest_knob.rotate_x = chest_lid.rotate_x;

    let chest_below = ModelBoxPart::new(
        0,
        19,
        [0.0, 0.0, 0.0],
        [width, 10, 14],
        0.0,
        [1.0, 6.0, 1.0],
    )
    .with_texture_size(tex_w, tex_h);

    // TileEntityChestRenderer.java lines 90-119.
    let yaw_deg: f32 = match facing {
        2 => 180.0, // NORTH (-Z)
        3 => 0.0,   // SOUTH (+Z)
        4 => 90.0,  // WEST (-X)
        5 => -90.0, // EAST (+X)
        _ => 0.0,
    };

    let mut transform = Mat4::from_translation(Vec3::new(
        block_pos[0],
        block_pos[1] + 1.0,
        block_pos[2] + 1.0,
    )) * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0))
        * Mat4::from_translation(Vec3::splat(0.5));

    if is_double {
        if facing == 2 {
            transform *= Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0));
        } else if facing == 5 {
            transform *= Mat4::from_translation(Vec3::new(0.0, 0.0, -1.0));
        }
    }

    transform *= crate::box_mesh::fast_rot_y(yaw_deg.to_radians())
        * Mat4::from_translation(Vec3::splat(-0.5));

    verts.reserve(CHEST_VERTEX_COUNT);
    indices.reserve(CHEST_INDEX_COUNT);

    chest_lid.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
    chest_knob.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
    chest_below.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
}

/// GPU-instanced single chest / trapped chest / ender chest (`ModelChest`, `64×64`) matching
/// [`build_chest_mesh_eased`] (`is_double == false`) 100% 1-to-1!
#[allow(clippy::too_many_arguments)]
pub fn append_single_chest_box_instances(
    block_pos: [f32; 3],
    facing: u8,
    lid_progress: f32,
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let open_rad = chest_lid_angle_rad(lid_progress).clamp(0.0, FRAC_PI_2);
    let mut chest_lid = ModelBoxPart::new(0, 0, [0.0, -5.0, -14.0], [14, 5, 14], 0.0, [1.0, 7.0, 15.0]);
    chest_lid.rotate_x = -open_rad;
    let mut chest_knob = ModelBoxPart::new(0, 0, [-1.0, -2.0, -15.0], [2, 4, 1], 0.0, [8.0, 7.0, 15.0]);
    chest_knob.rotate_x = -open_rad;
    let chest_below = ModelBoxPart::new(0, 19, [0.0, 0.0, 0.0], [14, 10, 14], 0.0, [1.0, 6.0, 1.0]);

    let yaw_deg: f32 = match facing {
        2 => 180.0,
        3 => 0.0,
        4 => 90.0,
        5 => -90.0,
        _ => 0.0,
    };
    let transform = Mat4::from_translation(Vec3::new(
        block_pos[0],
        block_pos[1] + 1.0,
        block_pos[2] + 1.0,
    )) * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0))
        * Mat4::from_translation(Vec3::splat(0.5))
        * crate::box_mesh::fast_rot_y(yaw_deg.to_radians())
        * Mat4::from_translation(Vec3::splat(-0.5));
    let color_u32 = pack_rgba8_unorm(WHITE);
    out.reserve(3);
    out.push(chest_lid.to_gpu_instance(transform, MODEL_SCALE, 64, 64, color_u32, 0, bl, sl, 0, tex_layer));
    out.push(chest_knob.to_gpu_instance(transform, MODEL_SCALE, 64, 64, color_u32, 0, bl, sl, 0, tex_layer));
    out.push(chest_below.to_gpu_instance(transform, MODEL_SCALE, 64, 64, color_u32, 0, bl, sl, 0, tex_layer));
}

/// Builds and appends a Minecraft 1.8.9 standing or wall `ModelSign` mesh at `block_pos`.
///
/// - `standing`: `true` renders both the `24×12×2` board and `2×14×2` standing post;
///   `false` offsets the sign against the attached wall and omits the post.
/// - `rotation_deg`: sign yaw in degrees matching `TileEntitySignRenderer` (`meta * 360 / 16`
///   for standing signs; `180` North, `0` South, `90` West, `-90` East for wall signs).
/// - Uses exact `64×32` `textures/entity/sign.png` UVs.
pub fn build_sign_mesh(
    block_pos: [f32; 3],
    standing: bool,
    rotation_deg: f32,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    // ModelSign.java lines 7-11 (ModelBase default 64x32 sheet).
    let sign_board = ModelBoxPart::new(
        0,
        0,
        [-12.0, -14.0, -1.0],
        [24, 12, 2],
        0.0,
        [0.0, 0.0, 0.0],
    )
    .with_texture_size(SIGN_TEX_WIDTH, SIGN_TEX_HEIGHT);

    let sign_stick = ModelBoxPart::new(
        0,
        14,
        [-1.0, -2.0, -1.0],
        [2, 14, 2],
        0.0,
        [0.0, 0.0, 0.0],
    )
    .with_texture_size(SIGN_TEX_WIDTH, SIGN_TEX_HEIGHT);

    // TileEntitySignRenderer.java lines 22-64.
    let mut transform = Mat4::from_translation(Vec3::new(
        block_pos[0] + 0.5,
        block_pos[1] + 0.75 * SIGN_BANNER_SCALE,
        block_pos[2] + 0.5,
    )) * crate::box_mesh::fast_rot_y((-rotation_deg).to_radians());

    if !standing {
        transform *= Mat4::from_translation(Vec3::new(0.0, -0.3125, -0.4375));
    }

    transform *= Mat4::from_scale(Vec3::new(
        SIGN_BANNER_SCALE,
        -SIGN_BANNER_SCALE,
        -SIGN_BANNER_SCALE,
    ));

    if standing {
        verts.reserve(STANDING_SIGN_VERTEX_COUNT);
        indices.reserve(STANDING_SIGN_INDEX_COUNT);
        sign_board.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
        sign_stick.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
    } else {
        verts.reserve(WALL_SIGN_VERTEX_COUNT);
        indices.reserve(WALL_SIGN_INDEX_COUNT);
        sign_board.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
    }
}

/// GPU-instanced standing or wall `ModelSign` wood board + post (`64×32` padded into `64×64`
/// `EntityTextureArrayAtlas` layer `entity_box_layers::SIGN`) matching [`build_sign_mesh`] 1:1!
#[allow(clippy::too_many_arguments)]
pub fn append_sign_box_instances(
    block_pos: [f32; 3],
    standing: bool,
    rotation_deg: f32,
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let sign_board = ModelBoxPart::new(
        0,
        0,
        [-12.0, -14.0, -1.0],
        [24, 12, 2],
        0.0,
        [0.0, 0.0, 0.0],
    );
    let mut transform = Mat4::from_translation(Vec3::new(
        block_pos[0] + 0.5,
        block_pos[1] + 0.75 * SIGN_BANNER_SCALE,
        block_pos[2] + 0.5,
    )) * crate::box_mesh::fast_rot_y((-rotation_deg).to_radians());

    if !standing {
        transform *= Mat4::from_translation(Vec3::new(0.0, -0.3125, -0.4375));
    }

    transform *= Mat4::from_scale(Vec3::new(
        SIGN_BANNER_SCALE,
        -SIGN_BANNER_SCALE,
        -SIGN_BANNER_SCALE,
    ));
    let color_u32 = pack_rgba8_unorm(WHITE);
    if standing {
        let sign_stick = ModelBoxPart::new(
            0,
            14,
            [-1.0, -2.0, -1.0],
            [2, 14, 2],
            0.0,
            [0.0, 0.0, 0.0],
        );
        out.reserve(2);
        out.push(sign_board.to_gpu_instance(
            transform,
            MODEL_SCALE,
            64,
            64,
            color_u32,
            0,
            bl,
            sl,
            0,
            tex_layer,
        ));
        out.push(sign_stick.to_gpu_instance(
            transform,
            MODEL_SCALE,
            64,
            64,
            color_u32,
            0,
            bl,
            sl,
            0,
            tex_layer,
        ));
    } else {
        out.push(sign_board.to_gpu_instance(
            transform,
            MODEL_SCALE,
            64,
            64,
            color_u32,
            0,
            bl,
            sl,
            0,
            tex_layer,
        ));
    }
}

/// Builds and appends a Minecraft 1.8.9 `ModelSkeletonHead` (`8×8×8` head) mesh at `block_pos`.
///
/// - `wall_face`: `None` (or `Some(1)` for `EnumFacing.UP`) mounts the skull on the floor using
///   `yaw_deg` (`skullRotation * 360 / 16`); `Some(2)` = North, `Some(3)` = South,
///   `Some(4)` = West, `Some(5)` = East mounts it against the corresponding wall face with the
///   exact `TileEntitySkullRenderer` offsets and fixed outward yaw.
/// - Uses `64×32` `ModelSkeletonHead(0, 0, 64, 32)` UVs.
#[cfg(test)]
fn build_skull_mesh(
    block_pos: [f32; 3],
    wall_face: Option<u8>,
    yaw_deg: f32,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    // TileEntitySkullRenderer.java lines 83-109.
    let (offset, effective_yaw_deg) = match wall_face {
        None | Some(1) => (Vec3::new(0.5, 0.0, 0.5), yaw_deg),
        Some(2) => (Vec3::new(0.5, 0.25, 0.74), 0.0),   // NORTH
        Some(3) => (Vec3::new(0.5, 0.25, 0.26), 180.0), // SOUTH
        Some(4) => (Vec3::new(0.74, 0.25, 0.5), 270.0), // WEST
        Some(_) => (Vec3::new(0.26, 0.25, 0.5), 90.0),  // EAST (5) / fallback
    };

    // ModelSkeletonHead.java lines 12-30.
    let mut head = ModelBoxPart::new(
        0,
        0,
        [-4.0, -8.0, -4.0],
        [8, 8, 8],
        0.0,
        [0.0, 0.0, 0.0],
    )
    .with_texture_size(SKULL_TEX_WIDTH, SKULL_TEX_HEIGHT);
    head.rotate_y = effective_yaw_deg.to_radians();

    let transform = Mat4::from_translation(Vec3::from(block_pos) + offset)
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));

    verts.reserve(SKULL_VERTEX_COUNT);
    indices.reserve(SKULL_INDEX_COUNT);

    head.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
}

/// Builds and appends a Minecraft 1.8.9 `TileEntitySkullRenderer` (`ModelSkeletonHead` /
/// `ModelHumanoidHead`) mesh at block position `pos`.
///
/// - `block_meta`: vanilla `BlockSkull` metadata (`1` = floor, `2` = North wall, `3` = South wall,
///   `4` = West wall, `5` = East wall; `0` also treated as floor).
/// - `rotation_16`: floor 16-direction rotation (`0..=15`, `22.5°` steps).
/// - `skull_type`: vanilla skull variant (`0` Skeleton `64×32`, `1` Wither Skeleton `64×32`,
///   `2` Zombie `64×64`, `3` Player `64×64` + `+0.25` headwear overlay, `4` Creeper `64×32`).
pub fn build_skull_tile_entity_mesh(
    pos: [f32; 3],
    block_meta: u8,
    rotation_16: u8,
    skull_type: u8,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let wall_face = match block_meta & 0x07 {
        f @ 2..=5 => Some(f),
        _ => None,
    };
    let floor_yaw_deg = (rotation_16 & 0x0F) as f32 * (360.0 / 16.0);

    let (offset, effective_yaw_deg) = match wall_face {
        None => (Vec3::new(0.5, 0.0, 0.5), floor_yaw_deg),
        Some(2) => (Vec3::new(0.5, 0.25, 0.74), 0.0),   // NORTH
        Some(3) => (Vec3::new(0.5, 0.25, 0.26), 180.0), // SOUTH
        Some(4) => (Vec3::new(0.74, 0.25, 0.5), 270.0), // WEST
        Some(_) => (Vec3::new(0.26, 0.25, 0.5), 90.0),  // EAST (5)
    };

    // Zombie (2) and Player (3) use 64x64 skins; Skeleton (0), Wither (1), Creeper (4) use 64x32.
    let tex_h = if skull_type == 2 || skull_type == 3 {
        64.0
    } else {
        SKULL_TEX_HEIGHT
    };

    let mut head = ModelBoxPart::new(
        0,
        0,
        [-4.0, -8.0, -4.0],
        [8, 8, 8],
        0.0,
        [0.0, 0.0, 0.0],
    )
    .with_texture_size(SKULL_TEX_WIDTH, tex_h);
    head.rotate_y = effective_yaw_deg.to_radians();

    let transform = Mat4::from_translation(Vec3::from(pos) + offset)
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));

    // Exact vanilla 1.8.9 `TileEntitySkullRenderer.renderSkull`:
    // Both Zombie (2) and Player (3) use `ModelHumanoidHead` (64x64 + outer +0.25 headwear layer).
    let extra_hat = skull_type == 2 || skull_type == 3;
    verts.reserve(if extra_hat { 2 * SKULL_VERTEX_COUNT } else { SKULL_VERTEX_COUNT });
    indices.reserve(if extra_hat { 2 * SKULL_INDEX_COUNT } else { SKULL_INDEX_COUNT });

    head.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);

    if extra_hat {
        // ModelHumanoidHead outer hat overlay (`(32, 0)`, `8×8×8`, `+0.25` inflate, `64×64`).
        let mut hat = ModelBoxPart::new(
            32,
            0,
            [-4.0, -8.0, -4.0],
            [8, 8, 8],
            0.25,
            [0.0, 0.0, 0.0],
        )
        .with_texture_size(SKULL_TEX_WIDTH, 64.0);
        hat.rotate_y = head.rotate_y;
        hat.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
    }
}

/// GPU-instanced placed Skull TileEntity (`TileEntitySkullRenderer`) matching
/// [`build_skull_tile_entity_mesh`] 100% 1-to-1!
#[allow(clippy::too_many_arguments)]
pub fn append_skull_tile_entity_box_instances(
    pos: [f32; 3],
    block_meta: u8,
    rotation_16: u8,
    skull_type: u8,
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let wall_face = match block_meta & 0x07 {
        f @ 2..=5 => Some(f),
        _ => None,
    };
    let floor_yaw_deg = (rotation_16 & 0x0F) as f32 * (360.0 / 16.0);
    let (offset, effective_yaw_deg) = match wall_face {
        None => (Vec3::new(0.5, 0.0, 0.5), floor_yaw_deg),
        Some(2) => (Vec3::new(0.5, 0.25, 0.74), 0.0),
        Some(3) => (Vec3::new(0.5, 0.25, 0.26), 180.0),
        Some(4) => (Vec3::new(0.74, 0.25, 0.5), 270.0),
        Some(_) => (Vec3::new(0.26, 0.25, 0.5), 90.0),
    };
    let mut head = ModelBoxPart::new(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0; 3]);
    head.rotate_y = effective_yaw_deg.to_radians();
    let transform = Mat4::from_translation(Vec3::from(pos) + offset)
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
    let color_u32 = pack_rgba8_unorm(WHITE);
    out.push(head.to_gpu_instance(transform, MODEL_SCALE, 64, 64, color_u32, 0, bl, sl, 0, tex_layer));
    if skull_type == 2 || skull_type == 3 {
        let mut hat = ModelBoxPart::new(32, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.25, [0.0; 3]);
        hat.rotate_y = head.rotate_y;
        out.push(hat.to_gpu_instance(transform, MODEL_SCALE, 64, 64, color_u32, 0, bl, sl, 0, tex_layer));
    }
}

/// Builds and appends a Minecraft 1.8.9 `TileEntityBannerRenderer` (`ModelBanner`) mesh at block
/// position `pos`:
/// - `is_wall = false`: standing banner (pole + crossbar + gently swaying cloth), with `meta`
///   specifying the 16-direction standing rotation (`0..=15`, `22.5°` steps).
/// - `is_wall = true`: wall-mounted banner (crossbar + gently swaying cloth), with `meta`
///   specifying wall facing (`2` North, `3` South, `4` West, `5` East).
/// - `_base_color_rgb`: retained for API compatibility; because `DynamicBanner` RGBA textures
///   from `compose_banner_rgba` already bake the base dye color and pattern layers into the
///   texture pixels, vertex color is emitted as neutral white `[1.0, 1.0, 1.0, 1.0]` to avoid
///   double-tinting the banner cloth and patterns. Call [`build_banner_mesh`] directly when
///   rendering against an untinted monochrome `banner_base.png`.
/// - `world_ticks`: world time driving wind sway.
pub fn build_banner_tile_entity_mesh(
    pos: [f32; 3],
    is_wall: bool,
    meta: u8,
    _base_color_rgb: [f32; 3],
    world_ticks: f32,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let yaw_deg = if is_wall {
        match meta {
            2 => 180.0, // NORTH
            3 => 0.0,   // SOUTH
            4 => 90.0,  // WEST
            5 => -90.0, // EAST
            _ => 0.0,
        }
    } else {
        (meta & 0x0F) as f32 * (360.0 / 16.0)
    };

    build_banner_mesh(
        pos,
        !is_wall,
        yaw_deg,
        world_ticks,
        WHITE,
        verts,
        indices,
    );
}

/// Builds and appends a Minecraft 1.8.9 End Portal horizontal dark-violet starry plane at
/// `y = pos[1] + 0.75` (`TileEntityEndPortalRenderer.java`: `f3 = 0.75F`), spanning `1×1` block
/// with upward CCW normal `[0.0, 1.0, 0.0]`.
#[cfg(test)]
fn build_end_portal_mesh(
    pos: [f32; 3],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let x0 = pos[0];
    let x1 = pos[0] + 1.0;
    let y = pos[1] + 0.75;
    let z0 = pos[2];
    let z1 = pos[2] + 1.0;

    // Deep starry dark-violet tint matching TileEntityEndPortalRenderer parallax layers.
    let color = [0.09, 0.05, 0.16, 1.0];
    let normal = [0.0, 1.0, 0.0];

    verts.reserve(END_PORTAL_VERTEX_COUNT);
    indices.reserve(END_PORTAL_INDEX_COUNT);

    let base = verts.len() as u32;
    let corners = [
        ([x0, y, z1], [0.0, 1.0]),
        ([x1, y, z1], [1.0, 1.0]),
        ([x1, y, z0], [1.0, 0.0]),
        ([x0, y, z0], [0.0, 0.0]),
    ];
    for (p, uv) in corners {
        verts.push(EntityVertex {
            pos: p,
            uv,
            normal,
            color,
        });
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Builds and appends authentic animated Minecraft 1.8.9 End Portal cosmic parallax layers
/// matching `net.minecraft.client.renderer.tileentity.TileEntityEndPortalRenderer.renderTileEntityAt`:
///
/// - **Layer `0` (`base_verts` / `base_indices`)**: opaque dark `end_sky.png` void backdrop at
///   `y = pos[1] + 0.75` (`var17 = 0.1`, `var15 = 65.0`, `var16 = 0.125`) that writes depth and
///   occludes blocks beneath the portal.
/// - **Layers `1..=15` (`layer_verts` / `layer_indices`)**: 15 additive (`GL_ONE, GL_ONE`)
///   `end_portal.png` starfield layers at bit-identical `y = pos[1] + 0.75` with:
///   - Exact `new Random(31100L)` per-layer RGB shimmer tint (`f10 = 2.0 / (18 - i)`,
///     `r = (rand*0.5 + 0.1)*f10`, `g = (rand*0.5 + 0.4)*f10`, `b = (rand*0.5 + 0.5)*f10`)
///   - Per-layer depth parallax `(vertex - cam_pos) * (16 - i) / h_denom`
///   - Exact per-layer rotation angle `(i*i*4321 + i*9) * 2.0` degrees
///   - Exact animated drift `(time_ms % 700_000) / 700_000`
pub fn build_end_portal_parallax_mesh(
    pos: [f32; 3],
    cam_pos: [f32; 3],
    time_secs: f64,
    base_verts: &mut Vec<EntityVertex>,
    base_indices: &mut Vec<u32>,
    layer_verts: &mut Vec<EntityVertex>,
    layer_indices: &mut Vec<u32>,
) {
    let x0 = pos[0];
    let x1 = pos[0] + 1.0;
    let y = pos[1] + 0.75;
    let z0 = pos[2];
    let z1 = pos[2] + 1.0;
    let normal = [0.0, 1.0, 0.0];

    let corner_positions = [
        [x0, y, z1],
        [x1, y, z1],
        [x1, y, z0],
        [x0, y, z0],
    ];

    // Signed camera height denominator matching `TileEntityEndPortalRenderer.java:54-85`:
    // preserves the exact signed projection when viewing from below (`cam_pos[1] < y`)
    // while clamping smoothly away from zero at grazing eye heights (`cam_pos[1] == y`).
    let dy = cam_pos[1] - y;
    let h_denom = if dy >= 0.0 { dy + 0.5 } else { dy - 0.5 };
    let time_ms = if time_secs.is_finite() {
        (time_secs * 1000.0).rem_euclid(700_000.0)
    } else {
        0.0
    };
    let drift = (time_ms / 700_000.0) as f32;

    let mut rng = valkyria_core::JavaLcg::from_u64(31_100);

    base_verts.reserve(END_PORTAL_VERTEX_COUNT);
    base_indices.reserve(END_PORTAL_INDEX_COUNT);
    layer_verts.reserve(END_PORTAL_PARALLAX_VERTEX_COUNT);
    layer_indices.reserve(END_PORTAL_PARALLAX_INDEX_COUNT);

    for layer_idx in 0..16usize {
        let r_rand = rng.next_float();
        let g_rand = rng.next_float();
        let b_rand = rng.next_float();

        let (depth, scale, color, angle_deg, is_base) = if layer_idx == 0 {
            // Layer 0: END_SKY_TEXTURE near-black cosmic void backdrop (TileEntityEndPortalRenderer:35-42, 92-94)
            (65.0_f32, 0.125_f32, [0.1, 0.1, 0.1, 1.0], 0.0_f32, true)
        } else {
            // Layers 1..=15: END_PORTAL_TEXTURE additive starry parallax layers (`TileEntityEndPortalRenderer.java:32-52`):
            // Exact 1.8.9 brightness factor `f10 = 1.0F / (float)(17 - i)`.
            let depth = (16 - layer_idx) as f32;
            let scale = if layer_idx == 1 { 0.5_f32 } else { 0.0625_f32 };
            let f10 = 1.0_f32 / (17 - layer_idx) as f32;
            let r = (r_rand * 0.5 + 0.1) * f10;
            let g = (g_rand * 0.5 + 0.4) * f10;
            let b = (b_rand * 0.5 + 0.5) * f10;
            let angle_deg = ((layer_idx * layer_idx * 4321 + layer_idx * 9) * 2) as f32;
            (depth, scale, [r, g, b, 1.0], angle_deg, false)
        };

        let (sin_a, cos_a) = crate::box_mesh::fast_sin_cos_f32(angle_deg.to_radians());
        let depth_ratio = depth / h_denom;

        let (verts_out, indices_out) = if is_base {
            (&mut *base_verts, &mut *base_indices)
        } else {
            (&mut *layer_verts, &mut *layer_indices)
        };
        let base_v = verts_out.len() as u32;

        for p in corner_positions {
            // Ray-projected intersection onto the virtual horizontal starfield plane at `depth` below `y`
            let px = p[0] + (p[0] - cam_pos[0]) * depth_ratio;
            let pz = p[2] + (p[2] - cam_pos[2]) * depth_ratio;
            // Exact TileEntityEndPortalRenderer.java lines 76-80 GL_TEXTURE matrix:
            // T(0, drift) * S(scale) * T(0.5, 0.5) * R_z(angle) * T(-0.5, -0.5)
            let rx = px - 0.5;
            let rz = pz - 0.5;
            let u = (rx * cos_a - rz * sin_a + 0.5) * scale;
            let v = (rx * sin_a + rz * cos_a + 0.5) * scale + drift;
            verts_out.push(EntityVertex {
                pos: p,
                uv: [u, v],
                normal,
                color,
            });
        }
        indices_out.extend_from_slice(&[
            base_v,
            base_v + 1,
            base_v + 2,
            base_v,
            base_v + 2,
            base_v + 3,
        ]);
    }
}

/// Builds and appends a Minecraft 1.8.9 `ModelBanner` mesh at `block_pos`.
///
/// - `standing`: `true` renders the pole (`2×42×2`), crossbar (`20×2×2`), and swaying cloth slate
///   (`20×40×1`); `false` mounts the crossbar and swaying slate against a wall and omits the pole.
/// - `yaw_deg`: banner yaw in degrees (`meta * 360 / 16` standing; `180` North, `0` South,
///   `90` West, `-90` East on a wall).
/// - `time_ticks`: world time in ticks (`totalWorldTime + partialTicks`) driving the wind sway
///   from `TileEntityBannerRenderer`.
/// - `color`: RGBA tint applied to the cloth `bannerSlate` (wood stand & crossbar stay neutral
///   white so their wood pixels in `banner_base.png` are not tinted).
pub fn build_banner_mesh(
    block_pos: [f32; 3],
    standing: bool,
    yaw_deg: f32,
    time_ticks: f32,
    color: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    // ModelBanner.java lines 8-24 (64x64 sheet).
    let mut banner_slate = ModelBoxPart::new(
        0,
        0,
        [-10.0, 0.0, -2.0],
        [20, 40, 1],
        0.0,
        [0.0, -32.0, 0.0],
    )
    .with_texture_size(BANNER_TEX_WIDTH, BANNER_TEX_HEIGHT);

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

    // TileEntityBannerRenderer.java lines 56-58.
    let sway_phase =
        block_pos[0].floor() * 7.0 + block_pos[1].floor() * 9.0 + block_pos[2].floor() * 13.0
            + time_ticks;
    banner_slate.rotate_x =
        (-0.0125 + 0.01 * crate::box_mesh::fast_cos_f32(sway_phase * PI * 0.02)) * PI;

    // TileEntityBannerRenderer.java lines 30-66.
    let mut transform = if standing {
        Mat4::from_translation(Vec3::new(
            block_pos[0] + 0.5,
            block_pos[1] + 0.75 * SIGN_BANNER_SCALE,
            block_pos[2] + 0.5,
        )) * crate::box_mesh::fast_rot_y((-yaw_deg).to_radians())
    } else {
        Mat4::from_translation(Vec3::new(
            block_pos[0] + 0.5,
            block_pos[1] - 0.25 * SIGN_BANNER_SCALE,
            block_pos[2] + 0.5,
        )) * crate::box_mesh::fast_rot_y((-yaw_deg).to_radians())
            * Mat4::from_translation(Vec3::new(0.0, -0.3125, -0.4375))
    };

    transform *= Mat4::from_scale(Vec3::new(
        SIGN_BANNER_SCALE,
        -SIGN_BANNER_SCALE,
        -SIGN_BANNER_SCALE,
    ));

    if standing {
        verts.reserve(STANDING_BANNER_VERTEX_COUNT);
        indices.reserve(STANDING_BANNER_INDEX_COUNT);
        banner_slate.append_mesh(transform, MODEL_SCALE, color, verts, indices);
        banner_stand.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
        banner_top.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
    } else {
        verts.reserve(WALL_BANNER_VERTEX_COUNT);
        indices.reserve(WALL_BANNER_INDEX_COUNT);
        banner_slate.append_mesh(transform, MODEL_SCALE, color, verts, indices);
        banner_top.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
    }
}

/// Builds and appends a Minecraft 1.8.9 beacon beam (`TileEntityBeaconRenderer`) at `block_pos`.
///
/// Emits:
/// 1. The rotating inner beam core (`radius = 0.2`, spinning at `-0.0375 rad/tick` with
///    scrolling V coordinates scaled by `2.5 * height` and full `color`).
/// 2. The axis-aligned translucent outer glow sheath (`[0.2..0.8]` in XZ, scrolling V scaled
///    by `height` and alpha scaled by `0.125`).
///
/// Returns early without emitting geometry if `height <= 0.0` or `!height.is_finite()`.
#[cfg(test)]
fn build_beacon_beam_mesh(
    block_pos: [f32; 3],
    height: f32,
    time_ticks: f32,
    color: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    if !height.is_finite() || height <= 0.0 {
        return;
    }

    // TileEntityBeaconRenderer.java lines 37-55.
    // Wrap scrolling V cleanly into [0.0, 1.0) in f64 before computing beam span so Repeat
    // samplers scroll smoothly without negative UV offsets or large-tick float drift.
    let t = time_ticks as f64;
    let v_scroll = (-t * 0.2).rem_euclid(1.0) as f32;

    let angle = (t * 0.025 * -1.5) as f32;
    let inner_radius = 0.2_f32;

    let corner = |offset_rad: f32| -> [f32; 2] {
        let a = angle + offset_rad;
        [0.5 + a.cos() * inner_radius, 0.5 + a.sin() * inner_radius]
    };

    let c0 = corner(3.0 * FRAC_PI_4); // 2.3561945 (-X, +Z at angle=0)
    let c1 = corner(FRAC_PI_4);       // 0.7853982 (+X, +Z at angle=0)
    let c2 = corner(5.0 * FRAC_PI_4); // 3.9269908 (-X, -Z at angle=0)
    let c3 = corner(7.0 * FRAC_PI_4); // 5.4977871 (+X, -Z at angle=0)

    let y_bot = block_pos[1];
    let y_top = block_pos[1] + height;

    let v_start = v_scroll;
    let v_end_inner = v_start + height * 2.5;
    let v_end_outer = v_start + height;

    let bx = block_pos[0];
    let bz = block_pos[2];

    let inner_color = color;
    let outer_color = [color[0], color[1], color[2], color[3] * 0.125];

    verts.reserve(BEACON_BEAM_VERTEX_COUNT);
    indices.reserve(BEACON_BEAM_INDEX_COUNT);

    // 4 rotating inner core faces (outward CCW winding).
    let inner_edges = [(c0, c1), (c3, c2), (c1, c3), (c2, c0)];
    for (a, b) in inner_edges {
        append_vertical_beam_quad(
            [bx + a[0], bz + a[1]],
            [bx + b[0], bz + b[1]],
            y_bot,
            y_top,
            v_start,
            v_end_inner,
            inner_color,
            verts,
            indices,
        );
    }

    // 4 axis-aligned outer translucent glow faces spanning [0.2..0.8] in XZ (outward CCW winding).
    let p00 = [0.2_f32, 0.2_f32];
    let p10 = [0.8_f32, 0.2_f32];
    let p01 = [0.2_f32, 0.8_f32];
    let p11 = [0.8_f32, 0.8_f32];
    let outer_edges = [
        (p10, p00), // -Z face
        (p01, p11), // +Z face
        (p11, p10), // +X face
        (p00, p01), // -X face
    ];
    for (a, b) in outer_edges {
        append_vertical_beam_quad(
            [bx + a[0], bz + a[1]],
            [bx + b[0], bz + b[1]],
            y_bot,
            y_top,
            v_start,
            v_end_outer,
            outer_color,
            verts,
            indices,
        );
    }
}

/// Builds and appends the floating, bobbing, opening `ModelBook` above an enchanting table
/// (`TileEntityEnchantmentTableRenderer` + `ModelBook`).
///
/// - `time_ticks`: world/table tick count driving vertical bobbing, idle flutter, and page flips.
/// - `open_amount`: book spread in `0.0..=1.0` (`0.0` closed, `1.0` fully open).
/// - `yaw_rad`: book rotation toward the nearest player in radians (`bookRotation`).
/// - Uses exact `64×32` `textures/entity/enchanting_table_book.png` UVs.
/// Builds and appends the floating `ModelBook` above an Enchanting Table with explicit vanilla
/// `TileEntityEnchantmentTable` interpolated `page_flip` (`TileEntityEnchantmentTableRenderer.java:32-50`).
#[allow(clippy::too_many_arguments)]
pub fn build_enchanting_book_mesh_ex(
    block_pos: [f32; 3],
    time_ticks: f32,
    open_amount: f32,
    yaw_rad: f32,
    page_flip: f32,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let spread = open_amount.clamp(0.0, 1.0);

    // TileEntityEnchantmentTableRenderer.java lines 32-50 page-flip curve:
    // `f3 = (f1 + 0.25F) * 1.6F - 0.3F` where `f1 = frac(pageFlip + 0.25F)`.
    let flip_right = (((page_flip + 0.25).rem_euclid(1.0)) * 1.6 - 0.3).clamp(0.0, 1.0);
    let flip_left = (((page_flip + 0.75).rem_euclid(1.0)) * 1.6 - 0.3).clamp(0.0, 1.0);

    // ModelBook.java lines 38-50.
    let open_angle = (crate::box_mesh::fast_sin_f32(time_ticks * 0.02) * 0.1 + 1.25) * spread;
    let pages_x = crate::box_mesh::fast_sin_f32(open_angle);

    // ModelBook.java lines 7-23 (ModelBase default 64x32 sheet).
    let mut cover_right = ModelBoxPart::new(
        0,
        0,
        [-6.0, -5.0, 0.0],
        [6, 10, 0],
        0.0,
        [0.0, 0.0, -1.0],
    )
    .with_texture_size(BOOK_TEX_WIDTH, BOOK_TEX_HEIGHT);
    cover_right.rotate_y = PI + open_angle;

    let mut cover_left = ModelBoxPart::new(
        16,
        0,
        [0.0, -5.0, 0.0],
        [6, 10, 0],
        0.0,
        [0.0, 0.0, 1.0],
    )
    .with_texture_size(BOOK_TEX_WIDTH, BOOK_TEX_HEIGHT);
    cover_left.rotate_y = -open_angle;

    let mut book_spine = ModelBoxPart::new(
        12,
        0,
        [-1.0, -5.0, 0.0],
        [2, 10, 0],
        0.0,
        [0.0, 0.0, 0.0],
    )
    .with_texture_size(BOOK_TEX_WIDTH, BOOK_TEX_HEIGHT);
    book_spine.rotate_y = FRAC_PI_2;

    let mut pages_right = ModelBoxPart::new(
        0,
        10,
        [0.0, -4.0, -0.99],
        [5, 8, 1],
        0.0,
        [pages_x, 0.0, 0.0],
    )
    .with_texture_size(BOOK_TEX_WIDTH, BOOK_TEX_HEIGHT);
    pages_right.rotate_y = open_angle;

    let mut pages_left = ModelBoxPart::new(
        12,
        10,
        [0.0, -4.0, -0.01],
        [5, 8, 1],
        0.0,
        [pages_x, 0.0, 0.0],
    )
    .with_texture_size(BOOK_TEX_WIDTH, BOOK_TEX_HEIGHT);
    pages_left.rotate_y = -open_angle;

    let mut flipping_page_right = ModelBoxPart::new(
        24,
        10,
        [0.0, -4.0, 0.0],
        [5, 8, 0],
        0.0,
        [pages_x, 0.0, 0.0],
    )
    .with_texture_size(BOOK_TEX_WIDTH, BOOK_TEX_HEIGHT);
    flipping_page_right.rotate_y = open_angle - open_angle * 2.0 * flip_right;

    let mut flipping_page_left = ModelBoxPart::new(
        24,
        10,
        [0.0, -4.0, 0.0],
        [5, 8, 0],
        0.0,
        [pages_x, 0.0, 0.0],
    )
    .with_texture_size(BOOK_TEX_WIDTH, BOOK_TEX_HEIGHT);
    flipping_page_left.rotate_y = open_angle - open_angle * 2.0 * flip_left;

    // TileEntityEnchantmentTableRenderer.java lines 15-30.
    let bob_y = 0.1 + crate::box_mesh::fast_sin_f32(time_ticks * 0.1) * 0.01;
    let transform = Mat4::from_translation(Vec3::new(
        block_pos[0] + 0.5,
        block_pos[1] + 0.75 + bob_y,
        block_pos[2] + 0.5,
    )) * crate::box_mesh::fast_rot_y(-yaw_rad)
        * crate::box_mesh::fast_rot_z(80.0_f32.to_radians());

    verts.reserve(ENCHANTING_BOOK_VERTEX_COUNT);
    indices.reserve(ENCHANTING_BOOK_INDEX_COUNT);

    // ModelBook.render draw order: covers, spine, page blocks, flipping pages.
    append_thin_z_plate(&cover_right, transform, MODEL_SCALE, WHITE, verts, indices);
    append_thin_z_plate(&cover_left, transform, MODEL_SCALE, WHITE, verts, indices);
    append_thin_z_plate(&book_spine, transform, MODEL_SCALE, WHITE, verts, indices);
    pages_right.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
    pages_left.append_mesh(transform, MODEL_SCALE, WHITE, verts, indices);
    append_thin_z_plate(
        &flipping_page_right,
        transform,
        MODEL_SCALE,
        WHITE,
        verts,
        indices,
    );
    append_thin_z_plate(
        &flipping_page_left,
        transform,
        MODEL_SCALE,
        WHITE,
        verts,
        indices,
    );
}

/// Builds and appends the floating `ModelBook` above an Enchanting Table using fallback
/// linear `page_flip = time_ticks * 0.01`. Prefer [`build_enchanting_book_mesh_ex`] when
/// `TileEntityEnchantmentTable`'s per-tick `pageFlip` state is available.
pub fn build_enchanting_book_mesh(
    block_pos: [f32; 3],
    time_ticks: f32,
    open_amount: f32,
    yaw_rad: f32,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_enchanting_book_mesh_ex(
        block_pos,
        time_ticks,
        open_amount,
        yaw_rad,
        time_ticks * 0.01,
        verts,
        indices,
    );
}

/// Emits the two non-degenerate front (`-Z`) and back (`+Z`) faces of a zero-depth (`dz == 0`)
/// `ModelBoxPart` with exact `ModelBox` UV unwrapping and outward CCW normals.
fn append_thin_z_plate(
    part: &ModelBoxPart,
    parent_transform: Mat4,
    scale: f32,
    color: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let world_mat = parent_transform * part.local_transform(scale);

    let dx = part.size[0] as f32;
    let dy = part.size[1] as f32;
    let mut x1 = part.origin[0] - part.inflate;
    let y1 = part.origin[1] - part.inflate;
    let z = part.origin[2];
    let mut x2 = part.origin[0] + dx + part.inflate;
    let y2 = part.origin[1] + dy + part.inflate;

    if part.mirror {
        core::mem::swap(&mut x1, &mut x2);
    }

    // Separate the two sides by +/-0.01 model px (+/-0.000625 blocks) so opposite cover/page
    // faces never Z-fight on cull_mode: None pipelines while remaining visually flush.
    const HALF_EPS_PX: f32 = 0.01;
    let z_neg = z - HALF_EPS_PX;
    let z_pos = z + HALF_EPS_PX;

    let cn0 = Vec3::new(x1, y1, z_neg) * scale;
    let cn1 = Vec3::new(x2, y1, z_neg) * scale;
    let cn2 = Vec3::new(x2, y2, z_neg) * scale;
    let cn3 = Vec3::new(x1, y2, z_neg) * scale;

    let cp0 = Vec3::new(x1, y1, z_pos) * scale;
    let cp1 = Vec3::new(x2, y1, z_pos) * scale;
    let cp2 = Vec3::new(x2, y2, z_pos) * scale;
    let cp3 = Vec3::new(x1, y2, z_pos) * scale;

    let u = part.tex_u as f32;
    let v = part.tex_v as f32;
    let tw = part.tex_width;
    let th = part.tex_height;

    // Exact ModelBox.java quadList[4] (-Z) and quadList[5] (+Z) when dz == 0.
    let faces = [
        ([cn1, cn0, cn3, cn2], (u, v, u + dx, v + dy)),
        ([cp0, cp1, cp2, cp3], (u + dx, v, u + 2.0 * dx, v + dy)),
    ];

    for (corners, (u1, v1, u2, v2)) in faces {
        let mut quad = [
            (corners[0], [u2 / tw, v1 / th]),
            (corners[1], [u1 / tw, v1 / th]),
            (corners[2], [u1 / tw, v2 / th]),
            (corners[3], [u2 / tw, v2 / th]),
        ];
        if part.mirror {
            quad.reverse();
        }

        let wp = [
            world_mat.transform_point3(quad[0].0),
            world_mat.transform_point3(quad[1].0),
            world_mat.transform_point3(quad[2].0),
            world_mat.transform_point3(quad[3].0),
        ];

        let normal = (wp[1] - wp[0]).cross(wp[2] - wp[0]).normalize_or_zero().to_array();
        let base = verts.len() as u32;
        for i in 0..4 {
            verts.push(EntityVertex {
                pos: wp[i].to_array(),
                uv: quad[i].1,
                normal,
                color,
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Emits one vertical beacon beam side quad from XZ point `a` to `b`, spanning `[y_bot, y_top]`,
/// with outward CCW winding `(a_top, a_bot, b_bot, b_top)`.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn append_vertical_beam_quad(
    a: [f32; 2],
    b: [f32; 2],
    y_bot: f32,
    y_top: f32,
    v_bot: f32,
    v_top: f32,
    color: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let p0 = Vec3::new(a[0], y_top, a[1]);
    let p1 = Vec3::new(a[0], y_bot, a[1]);
    let p2 = Vec3::new(b[0], y_bot, b[1]);
    let p3 = Vec3::new(b[0], y_top, b[1]);

    let normal = (p1 - p0).cross(p2 - p0).normalize_or_zero().to_array();
    let base = verts.len() as u32;

    let quad = [
        (p0, [1.0, v_top]),
        (p1, [1.0, v_bot]),
        (p2, [0.0, v_bot]),
        (p3, [0.0, v_top]),
    ];

    for (pos, uv) in quad {
        verts.push(EntityVertex {
            pos: pos.to_array(),
            uv,
            normal,
            color,
        });
    }

    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_mesh_integrity(
        label: &str,
        verts: &[EntityVertex],
        indices: &[u32],
        check_uv_unit_range: bool,
    ) {
        assert!(!verts.is_empty(), "{label}: empty vertices");
        assert!(!indices.is_empty(), "{label}: empty indices");
        assert_eq!(indices.len() % 3, 0, "{label}: indices not a multiple of 3");
        for &idx in indices {
            assert!(
                (idx as usize) < verts.len(),
                "{label}: out-of-bounds index {idx} >= {}",
                verts.len()
            );
        }
        for (i, v) in verts.iter().enumerate() {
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
            if check_uv_unit_range {
                assert!(
                    (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                    "{label}: v[{i}] UV out of 0..=1: {:?}",
                    v.uv
                );
            }
            let n_len = Vec3::from(v.normal).length();
            assert!(
                (n_len - 1.0).abs() < 1e-4,
                "{label}: v[{i}] normal not unit length: {n_len}"
            );
        }
    }

    fn assert_cuboid_outward_normals(label: &str, verts: &[EntityVertex]) {
        assert_eq!(verts.len() % BOX_VERTEX_COUNT, 0);
        for (b, box_verts) in verts.chunks_exact(BOX_VERTEX_COUNT).enumerate() {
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
                assert!(
                    Vec3::from(q[0].normal).dot(fc - center) > 0.0,
                    "{label}: box {b} face {face} normal points inward"
                );
            }
        }
    }

    fn bounds(verts: &[EntityVertex]) -> (Vec3, Vec3) {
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
    fn single_and_double_chest_dimensions_uvs_facings_and_lid_hinge() {
        let pos = [10.0, 64.0, -5.0];

        // Closed single chest facing South (+Z = 3).
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        build_chest_mesh(pos, 3, 0.0, false, &mut verts, &mut indices);
        assert_eq!(verts.len(), CHEST_VERTEX_COUNT);
        assert_eq!(indices.len(), CHEST_INDEX_COUNT);
        assert_mesh_integrity("SingleChestClosed", &verts, &indices, true);
        assert_cuboid_outward_normals("SingleChestClosed", &verts);

        let (min, max) = bounds(&verts);
        // Base sits cleanly at y = 64.0, closed lid top is at 64 + 14/16 = 64.875.
        assert!((min.y - pos[1]).abs() < 1e-5);
        assert!((max.y - (pos[1] + 14.0 / 16.0)).abs() < 1e-5);
        // Knob protrudes to z = pos[2] + 1.0 (South +Z face).
        assert!((max.z - (pos[2] + 1.0)).abs() < 1e-5);
        assert!((min.x - (pos[0] + 1.0 / 16.0)).abs() < 1e-5);
        assert!((max.x - (pos[0] + 15.0 / 16.0)).abs() < 1e-5);

        // Open single chest (lid_angle_rad = PI/2) swings lid upward above block top.
        let mut open_verts = Vec::new();
        let mut open_indices = Vec::new();
        build_chest_mesh(pos, 3, FRAC_PI_2, false, &mut open_verts, &mut open_indices);
        assert_mesh_integrity("SingleChestOpen", &open_verts, &open_indices, true);
        assert_cuboid_outward_normals("SingleChestOpen", &open_verts);
        let (_, open_max) = bounds(&open_verts);
        assert!(
            open_max.y > pos[1] + 1.35,
            "open lid should swing upward above block: open_max.y={}",
            open_max.y
        );

        // Exact TileEntityChestRenderer cubic lid ease-out:
        // lid = 0.0 -> 0.0, lid = 0.5 -> (1 - 0.125) * PI/2 = 0.875 * PI/2, lid = 1.0 -> PI/2.
        assert!((chest_lid_angle_rad(0.0)).abs() < 1e-6);
        assert!((chest_lid_angle_rad(0.5) - 0.875 * FRAC_PI_2).abs() < 1e-6);
        assert!((chest_lid_angle_rad(1.0) - FRAC_PI_2).abs() < 1e-6);
        assert!((chest_lid_rotate_x(0.5) - (-0.875 * FRAC_PI_2)).abs() < 1e-6);

        let mut eased_v = Vec::new();
        let mut eased_i = Vec::new();
        build_chest_mesh_eased(pos, 3, 0.5, false, &mut eased_v, &mut eased_i);
        assert_eq!(eased_v.len(), CHEST_VERTEX_COUNT);
        assert_mesh_integrity("SingleChestEasedHalf", &eased_v, &eased_i, true);
        assert_cuboid_outward_normals("SingleChestEasedHalf", &eased_v);
        let (_, eased_max) = bounds(&eased_v);
        assert!(
            eased_max.y > pos[1] + 1.4 && eased_v != open_verts,
            "half-open cubic eased lid (78.75 deg) should be nearly open and distinct from 90 deg: eased_max.y={}, open_max.y={}",
            eased_max.y,
            open_max.y
        );

        // Verify all 4 cardinal facings orient the knob toward the expected face.
        let expected_knob_bounds = [
            (2_u8, "North", 2_usize, pos[2]),       // min_z == bz
            (3_u8, "South", 2_usize, pos[2] + 1.0), // max_z == bz + 1
            (4_u8, "West", 0_usize, pos[0]),        // min_x == bx
            (5_u8, "East", 0_usize, pos[0] + 1.0),  // max_x == bx + 1
        ];
        for (facing, name, axis, expected_coord) in expected_knob_bounds {
            let mut v = Vec::new();
            let mut i = Vec::new();
            build_chest_mesh(pos, facing, 0.0, false, &mut v, &mut i);
            assert_mesh_integrity(name, &v, &i, true);
            assert_cuboid_outward_normals(name, &v);
            let knob = &v[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT];
            let (kmin, kmax) = bounds(knob);
            let actual = if facing == 2 || facing == 4 {
                kmin[axis]
            } else {
                kmax[axis]
            };
            assert!(
                (actual - expected_coord).abs() < 1e-5,
                "chest facing {name}: knob edge {actual} != {expected_coord}"
            );
        }

        // Double chest spans 2 blocks along X (North/South) or Z (West/East) with 128x64 UVs.
        for facing in [2_u8, 3, 4, 5] {
            let mut dv = Vec::new();
            let mut di = Vec::new();
            build_chest_mesh(pos, facing, 0.5, true, &mut dv, &mut di);
            assert_eq!(dv.len(), CHEST_VERTEX_COUNT);
            assert_eq!(di.len(), CHEST_INDEX_COUNT);
            assert_mesh_integrity("DoubleChest", &dv, &di, true);
            assert_cuboid_outward_normals("DoubleChest", &dv);

            let base_box = &dv[2 * BOX_VERTEX_COUNT..3 * BOX_VERTEX_COUNT];
            let (bmin, bmax) = bounds(base_box);
            let span_x = bmax.x - bmin.x;
            let span_z = bmax.z - bmin.z;
            if facing == 2 || facing == 3 {
                assert!((span_x - 30.0 / 16.0).abs() < 1e-5, "N/S double span_x={span_x}");
                assert!((span_z - 14.0 / 16.0).abs() < 1e-5, "N/S double span_z={span_z}");
                assert!((bmin.x - (pos[0] + 1.0 / 16.0)).abs() < 1e-5);
                assert!((bmax.x - (pos[0] + 31.0 / 16.0)).abs() < 1e-5);
            } else {
                assert!((span_x - 14.0 / 16.0).abs() < 1e-5, "W/E double span_x={span_x}");
                assert!((span_z - 30.0 / 16.0).abs() < 1e-5, "W/E double span_z={span_z}");
                assert!((bmin.z - (pos[2] + 1.0 / 16.0)).abs() < 1e-5);
                assert!((bmax.z - (pos[2] + 31.0 / 16.0)).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn standing_and_wall_sign_geometry_and_64x32_uvs() {
        let pos = [4.0, 70.0, 8.0];

        // Standing sign: board + post, post sits on ground y = 70.0, board is 1.0 wide x 0.5 tall.
        let mut sv = Vec::new();
        let mut si = Vec::new();
        build_sign_mesh(pos, true, 0.0, &mut sv, &mut si);
        assert_eq!(sv.len(), STANDING_SIGN_VERTEX_COUNT);
        assert_eq!(si.len(), STANDING_SIGN_INDEX_COUNT);
        assert_mesh_integrity("StandingSign", &sv, &si, true);
        assert_cuboid_outward_normals("StandingSign", &sv);

        let (smin, smax) = bounds(&sv);
        assert!((smin.y - pos[1]).abs() < 1e-5, "standing sign min_y={}", smin.y);
        assert!((smax.y - (pos[1] + 13.0 / 12.0)).abs() < 1e-5);
        assert!(((smax.x - smin.x) - 1.0).abs() < 1e-5);

        // Board front face UVs (quad 4): [2..26]/64 x [2..14]/32.
        let board_front = &sv[4 * 4..5 * 4];
        let u_max = board_front.iter().map(|v| v.uv[0]).fold(0.0_f32, f32::max);
        let v_max = board_front.iter().map(|v| v.uv[1]).fold(0.0_f32, f32::max);
        assert!((u_max - 26.0 / 64.0).abs() < 1e-6);
        assert!((v_max - 14.0 / 32.0).abs() < 1e-6);

        // Wall sign: board only, flush near the attached North wall (z ≈ pos[2] + 0.0625) at rot=0.
        let mut wv = Vec::new();
        let mut wi = Vec::new();
        build_sign_mesh(pos, false, 0.0, &mut wv, &mut wi);
        assert_eq!(wv.len(), WALL_SIGN_VERTEX_COUNT);
        assert_eq!(wi.len(), WALL_SIGN_INDEX_COUNT);
        assert_mesh_integrity("WallSign", &wv, &wi, true);
        assert_cuboid_outward_normals("WallSign", &wv);

        let (wmin, wmax) = bounds(&wv);
        let z_mid = 0.5 * (wmin.z + wmax.z);
        assert!((z_mid - (pos[2] + 0.0625)).abs() < 1e-5);
        assert!(((wmax.y - wmin.y) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn floor_and_wall_skull_positions_rotations_and_bounds() {
        let pos = [-2.0, 65.0, 12.0];

        // Floor skull sits cleanly on pos[1] and is 0.5 x 0.5 x 0.5 blocks.
        let mut fv = Vec::new();
        let mut fi = Vec::new();
        build_skull_mesh(pos, None, 45.0, &mut fv, &mut fi);
        assert_eq!(fv.len(), SKULL_VERTEX_COUNT);
        assert_eq!(fi.len(), SKULL_INDEX_COUNT);
        assert_mesh_integrity("FloorSkull", &fv, &fi, true);
        assert_cuboid_outward_normals("FloorSkull", &fv);

        let (fmin, fmax) = bounds(&fv);
        assert!((fmin.y - pos[1]).abs() < 1e-5);
        assert!((fmax.y - (pos[1] + 0.5)).abs() < 1e-5);

        // Wall skulls on all 4 cardinal walls face outward and sit at y in [by+0.25, by+0.75].
        let wall_cases = [
            (2_u8, Vec3::new(0.0, 0.0, -1.0)), // NORTH
            (3_u8, Vec3::new(0.0, 0.0, 1.0)),  // SOUTH
            (4_u8, Vec3::new(-1.0, 0.0, 0.0)), // WEST
            (5_u8, Vec3::new(1.0, 0.0, 0.0)),  // EAST
        ];
        for (face, expected_front) in wall_cases {
            let mut wv = Vec::new();
            let mut wi = Vec::new();
            build_skull_mesh(pos, Some(face), 123.0, &mut wv, &mut wi);
            assert_mesh_integrity("WallSkull", &wv, &wi, true);
            assert_cuboid_outward_normals("WallSkull", &wv);
            let (wmin, wmax) = bounds(&wv);
            assert!((wmin.y - (pos[1] + 0.25)).abs() < 1e-5);
            assert!((wmax.y - (pos[1] + 0.75)).abs() < 1e-5);
            let front_normal = Vec3::from(wv[4 * 4].normal);
            assert!(
                (front_normal - expected_front).length() < 1e-4,
                "wall skull face {face}: front normal {front_normal} != {expected_front}"
            );
        }
    }

    #[test]
    fn standing_and_wall_banner_geometry_tint_and_wind_sway() {
        let pos = [1.0, 64.0, 2.0];
        let tint = [0.8, 0.1, 0.15, 1.0];

        // Standing banner: slate + pole + crossbar, pole bottom rests at y = 64.0.
        let mut v0 = Vec::new();
        let mut i0 = Vec::new();
        build_banner_mesh(pos, true, 0.0, 0.0, tint, &mut v0, &mut i0);
        assert_eq!(v0.len(), STANDING_BANNER_VERTEX_COUNT);
        assert_eq!(i0.len(), STANDING_BANNER_INDEX_COUNT);
        assert_mesh_integrity("StandingBanner", &v0, &i0, true);
        assert_cuboid_outward_normals("StandingBanner", &v0);

        let (stand_min, stand_max) = bounds(&v0[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT]);
        let (top_min, top_max) = bounds(&v0[2 * BOX_VERTEX_COUNT..3 * BOX_VERTEX_COUNT]);
        assert!((stand_min.y - pos[1]).abs() < 1e-5);
        assert!((stand_max.y - (pos[1] + 1.75)).abs() < 1e-5);
        assert!((top_min.y - (pos[1] + 1.75)).abs() < 1e-5);
        assert!((top_max.y - (pos[1] + 11.0 / 6.0)).abs() < 1e-5);

        // Cloth slate receives banner color while pole & crossbar stay neutral white.
        assert!(v0[..BOX_VERTEX_COUNT].iter().all(|v| v.color == tint));
        assert!(v0[BOX_VERTEX_COUNT..].iter().all(|v| v.color == WHITE));

        // Advancing time_ticks sways the slate vertices smoothly.
        let mut v1 = Vec::new();
        let mut i1 = Vec::new();
        build_banner_mesh(pos, true, 0.0, 25.0, tint, &mut v1, &mut i1);
        assert_mesh_integrity("StandingBannerSway", &v1, &i1, true);
        let max_slate_delta = v0[..BOX_VERTEX_COUNT]
            .iter()
            .zip(&v1[..BOX_VERTEX_COUNT])
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .fold(0.0_f32, f32::max);
        assert!(
            max_slate_delta > 0.01,
            "banner slate should visibly sway over time: delta={max_slate_delta}"
        );

        // Wall banner omits standing pole (2 cuboids).
        let mut wv = Vec::new();
        let mut wi = Vec::new();
        build_banner_mesh(pos, false, 90.0, 10.0, tint, &mut wv, &mut wi);
        assert_eq!(wv.len(), WALL_BANNER_VERTEX_COUNT);
        assert_eq!(wi.len(), WALL_BANNER_INDEX_COUNT);
        assert_mesh_integrity("WallBanner", &wv, &wi, true);
        assert_cuboid_outward_normals("WallBanner", &wv);
    }

    #[test]
    fn beacon_beam_inner_rotation_outer_glow_and_outward_normals() {
        let pos = [0.0, 64.0, 0.0];
        let color = [0.2, 0.9, 1.0, 1.0];

        // Non-positive height emits nothing.
        let mut empty_v = Vec::new();
        let mut empty_i = Vec::new();
        build_beacon_beam_mesh(pos, 0.0, 10.0, color, &mut empty_v, &mut empty_i);
        assert!(empty_v.is_empty() && empty_i.is_empty());

        let mut v0 = Vec::new();
        let mut i0 = Vec::new();
        build_beacon_beam_mesh(pos, 64.0, 0.0, color, &mut v0, &mut i0);
        assert_eq!(v0.len(), BEACON_BEAM_VERTEX_COUNT);
        assert_eq!(i0.len(), BEACON_BEAM_INDEX_COUNT);
        // Beacon beam V coordinates intentionally repeat along height (> 1.0).
        assert_mesh_integrity("BeaconBeamT0", &v0, &i0, false);

        let (min, max) = bounds(&v0);
        assert!((min.y - 64.0).abs() < 1e-5);
        assert!((max.y - 128.0).abs() < 1e-5);
        // Outer glow spans [0.2..0.8] in XZ.
        assert!((min.x - 0.2).abs() < 1e-5 && (max.x - 0.8).abs() < 1e-5);
        assert!((min.z - 0.2).abs() < 1e-5 && (max.z - 0.8).abs() < 1e-5);

        // Inner core has full color; outer glow has alpha * 0.125.
        assert!(v0[..16].iter().all(|v| v.color == color));
        assert!(v0[16..].iter().all(|v| (v.color[3] - 0.125).abs() < 1e-6));

        // Every beam face normal points radially outward from column center (0.5, y, 0.5).
        let center_xz = Vec3::new(pos[0] + 0.5, 0.0, pos[2] + 0.5);
        for (q_idx, quad) in v0.chunks_exact(4).enumerate() {
            let fc = (Vec3::from(quad[0].pos)
                + Vec3::from(quad[1].pos)
                + Vec3::from(quad[2].pos)
                + Vec3::from(quad[3].pos))
                * 0.25;
            let radial = Vec3::new(fc.x - center_xz.x, 0.0, fc.z - center_xz.z);
            assert!(
                Vec3::from(quad[0].normal).dot(radial) > 0.0,
                "beacon quad {q_idx} normal points inward"
            );
        }

        // Advancing time rotates the inner core while keeping the outer sheath axis-aligned.
        let mut v1 = Vec::new();
        let mut i1 = Vec::new();
        build_beacon_beam_mesh(pos, 64.0, 20.0, color, &mut v1, &mut i1);
        assert_mesh_integrity("BeaconBeamT20", &v1, &i1, false);
        let inner_moved = v0[..16]
            .iter()
            .zip(&v1[..16])
            .any(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length() > 0.05);
        assert!(inner_moved, "inner beacon core should rotate with time_ticks");
        let outer_same_pos = v0[16..]
            .iter()
            .zip(&v1[16..])
            .all(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length() < 1e-6);
        assert!(outer_same_pos, "outer beacon glow stays axis-aligned");
    }

    #[test]
    fn enchanting_book_floats_bobs_opens_and_appends_cleanly() {
        let pos = [3.0, 64.0, -7.0];

        let mut closed_v = Vec::new();
        let mut closed_i = Vec::new();
        build_enchanting_book_mesh(pos, 0.0, 0.0, 0.0, &mut closed_v, &mut closed_i);
        assert_eq!(closed_v.len(), ENCHANTING_BOOK_VERTEX_COUNT);
        assert_eq!(closed_i.len(), ENCHANTING_BOOK_INDEX_COUNT);
        assert_mesh_integrity("EnchantBookClosed", &closed_v, &closed_i, true);

        let (cmin, cmax) = bounds(&closed_v);
        // Book floats above the 0.75-tall enchanting table.
        assert!(
            cmin.y > pos[1] + 0.70 && cmax.y > pos[1] + 1.0,
            "book should hover above enchanting table: y in [{}, {}]",
            cmin.y,
            cmax.y
        );

        // Opening the book spreads its covers wider in Z and bobbing shifts Y over time.
        let mut open_v = Vec::new();
        let mut open_i = Vec::new();
        build_enchanting_book_mesh(pos, 15.7, 1.0, 0.0, &mut open_v, &mut open_i);
        assert_mesh_integrity("EnchantBookOpen", &open_v, &open_i, true);
        let (omin, omax) = bounds(&open_v);
        assert!(
            (omax.z - omin.z) > (cmax.z - cmin.z) + 0.25,
            "open book should spread wider than closed book"
        );

        // Batch appending offsets indices cleanly across multiple TileEntity builders.
        let mut batch_v = Vec::new();
        let mut batch_i = Vec::new();
        build_chest_mesh(pos, 3, 0.2, false, &mut batch_v, &mut batch_i);
        build_sign_mesh(pos, true, 22.5, &mut batch_v, &mut batch_i);
        build_skull_mesh(pos, None, 90.0, &mut batch_v, &mut batch_i);
        build_banner_mesh(pos, true, 45.0, 12.0, [0.2, 0.4, 0.9, 1.0], &mut batch_v, &mut batch_i);
        build_beacon_beam_mesh(pos, 32.0, 5.0, [1.0, 1.0, 1.0, 1.0], &mut batch_v, &mut batch_i);
        build_enchanting_book_mesh(pos, 40.0, 0.8, 1.2, &mut batch_v, &mut batch_i);

        let expected_v = CHEST_VERTEX_COUNT
            + STANDING_SIGN_VERTEX_COUNT
            + SKULL_VERTEX_COUNT
            + STANDING_BANNER_VERTEX_COUNT
            + BEACON_BEAM_VERTEX_COUNT
            + ENCHANTING_BOOK_VERTEX_COUNT;
        let expected_i = CHEST_INDEX_COUNT
            + STANDING_SIGN_INDEX_COUNT
            + SKULL_INDEX_COUNT
            + STANDING_BANNER_INDEX_COUNT
            + BEACON_BEAM_INDEX_COUNT
            + ENCHANTING_BOOK_INDEX_COUNT;
        assert_eq!(batch_v.len(), expected_v);
        assert_eq!(batch_i.len(), expected_i);
        assert_mesh_integrity("AllTileEntitiesBatch", &batch_v, &batch_i, false);
    }

    #[test]
    fn skull_banner_and_end_portal_tile_entity_helpers_emit_exact_vanilla_geometry() {
        let pos = [8.0, 64.0, -4.0];

        // 1. Floor Skeleton skull (16-dir yaw) & Player skull (with outer hat layer = 2 cuboids).
        let mut skel_v = Vec::new();
        let mut skel_i = Vec::new();
        build_skull_tile_entity_mesh(pos, 1, 6, 0, &mut skel_v, &mut skel_i);
        assert_eq!(skel_v.len(), SKULL_VERTEX_COUNT);
        assert_mesh_integrity("SkullTESkeletonFloor", &skel_v, &skel_i, true);
        assert_cuboid_outward_normals("SkullTESkeletonFloor", &skel_v);

        let mut player_v = Vec::new();
        let mut player_i = Vec::new();
        build_skull_tile_entity_mesh(pos, 1, 0, 3, &mut player_v, &mut player_i);
        assert_eq!(player_v.len(), 2 * SKULL_VERTEX_COUNT);
        assert_mesh_integrity("SkullTEPlayerFloor", &player_v, &player_i, true);
        assert_cuboid_outward_normals("SkullTEPlayerFloor", &player_v);

        // Wall-mounted skulls for meta 2..=5 (Zombie skull type 2 uses ModelHumanoidHead = 2 cuboids).
        for meta in 2..=5 {
            let mut wv = Vec::new();
            let mut wi = Vec::new();
            build_skull_tile_entity_mesh(pos, meta, 0, 2, &mut wv, &mut wi);
            assert_eq!(wv.len(), 2 * SKULL_VERTEX_COUNT);
            assert_mesh_integrity("SkullTEWall", &wv, &wi, true);
            assert_cuboid_outward_normals("SkullTEWall", &wv);
            let (wmin, wmax) = bounds(&wv[..SKULL_VERTEX_COUNT]);
            assert!((wmin.y - (pos[1] + 0.25)).abs() < 1e-5);
            assert!((wmax.y - (pos[1] + 0.75)).abs() < 1e-5);
        }

        // 2. Standing & Wall Banner tile entity builders (DynamicBanner already bakes base dye,
        //    so vertex colors stay neutral WHITE to prevent double-tinting).
        let mut b_stand_v = Vec::new();
        let mut b_stand_i = Vec::new();
        build_banner_tile_entity_mesh(pos, false, 4, [0.9, 0.2, 0.2], 15.0, &mut b_stand_v, &mut b_stand_i);
        assert_eq!(b_stand_v.len(), STANDING_BANNER_VERTEX_COUNT);
        assert_mesh_integrity("BannerTEStanding", &b_stand_v, &b_stand_i, true);
        assert_cuboid_outward_normals("BannerTEStanding", &b_stand_v);
        assert!(b_stand_v.iter().all(|v| v.color == WHITE));

        // Verify beacon beam scrolling V wraps cleanly into [0.0, 1.0) at bottom even at huge ticks.
        let mut bv_big = Vec::new();
        let mut bi_big = Vec::new();
        build_beacon_beam_mesh(pos, 64.0, 123_456.75, [1.0; 4], &mut bv_big, &mut bi_big);
        for quad in bv_big.chunks_exact(4) {
            let v_bot = quad[1].uv[1];
            let v_top = quad[0].uv[1];
            assert!(
                (0.0..1.0).contains(&v_bot),
                "beacon v_bot should wrap cleanly in [0, 1): {v_bot}"
            );
            assert!(v_top > v_bot, "beacon v_top ({v_top}) should exceed v_bot ({v_bot})");
        }

        let mut b_wall_v = Vec::new();
        let mut b_wall_i = Vec::new();
        build_banner_tile_entity_mesh(pos, true, 4, [0.2, 0.5, 0.9], 20.0, &mut b_wall_v, &mut b_wall_i);
        assert_eq!(b_wall_v.len(), WALL_BANNER_VERTEX_COUNT);
        assert_mesh_integrity("BannerTEWall", &b_wall_v, &b_wall_i, true);
        assert_cuboid_outward_normals("BannerTEWall", &b_wall_v);

        // 3. End Portal horizontal starry plane at y + 0.75.
        let mut ep_v = Vec::new();
        let mut ep_i = Vec::new();
        build_end_portal_mesh(pos, &mut ep_v, &mut ep_i);
        assert_eq!(ep_v.len(), END_PORTAL_VERTEX_COUNT);
        assert_eq!(ep_i.len(), END_PORTAL_INDEX_COUNT);
        assert_mesh_integrity("EndPortalPlane", &ep_v, &ep_i, true);
        for v in &ep_v {
            assert!((v.pos[1] - (pos[1] + 0.75)).abs() < 1e-6);
            assert_eq!(v.normal, [0.0, 1.0, 0.0]);
            assert!(v.color[2] > v.color[1] && v.color[0] < 0.2); // Dark violet
        }

        // 4. End Portal 16-layer cosmic parallax builder (1 opaque base + 15 additive starfield layers).
        let mut base_v = Vec::new();
        let mut base_i = Vec::new();
        let mut layer_v = Vec::new();
        let mut layer_i = Vec::new();
        build_end_portal_parallax_mesh(
            pos,
            [pos[0] + 0.5, pos[1] + 2.5, pos[2] + 0.5],
            10.0,
            &mut base_v,
            &mut base_i,
            &mut layer_v,
            &mut layer_i,
        );
        assert_eq!(base_v.len(), END_PORTAL_VERTEX_COUNT);
        assert_eq!(base_i.len(), END_PORTAL_INDEX_COUNT);
        assert_eq!(layer_v.len(), END_PORTAL_PARALLAX_VERTEX_COUNT);
        assert_eq!(layer_i.len(), END_PORTAL_PARALLAX_INDEX_COUNT);
        assert_mesh_integrity("EndPortalParallaxBase", &base_v, &base_i, false);
        assert_mesh_integrity("EndPortalParallaxLayers", &layer_v, &layer_i, false);
        // Base is dark neutral 0.1 tint; foreground star layer (layer 15) is brighter teal/blue/violet.
        assert!((base_v[0].color[0] - 0.1).abs() < 1e-6);
        let first_star = layer_v[0].color;
        let last_star = layer_v[layer_v.len() - 1].color;
        assert!(last_star[2] > first_star[2], "foreground star layer must be brighter than deepest layer");
        assert!(last_star[2] > last_star[0], "vanilla End Portal tint favors blue/cyan over red");

        // Moving the camera shifts parallax UVs, and grazing eye height stays finite.
        let mut base_v2 = Vec::new();
        let mut base_i2 = Vec::new();
        let mut layer_v2 = Vec::new();
        let mut layer_i2 = Vec::new();
        build_end_portal_parallax_mesh(
            pos,
            [pos[0] + 4.5, pos[1] + 0.75, pos[2] - 2.5],
            25.0,
            &mut base_v2,
            &mut base_i2,
            &mut layer_v2,
            &mut layer_i2,
        );
        assert!(layer_v2.iter().all(|v| v.uv[0].is_finite() && v.uv[1].is_finite()));
        assert_ne!(layer_v[0].uv, layer_v2[0].uv, "camera movement & time must shift parallax UVs");

        // Viewing from below (`cam_pos.y < portal.y + 0.75`) preserves signed `dy = cam_y - y`
        // (`TileEntityEndPortalRenderer.java:54-85`) instead of mirroring via `.abs()`.
        let mut ab_b = Vec::new();
        let mut ab_bi = Vec::new();
        let mut ab_l = Vec::new();
        let mut ab_li = Vec::new();
        let mut bl_b = Vec::new();
        let mut bl_bi = Vec::new();
        let mut bl_l = Vec::new();
        let mut bl_li = Vec::new();
        build_end_portal_parallax_mesh(
            pos,
            [pos[0] + 2.5, pos[1] + 0.75 + 2.0, pos[2] + 0.5],
            0.0,
            &mut ab_b,
            &mut ab_bi,
            &mut ab_l,
            &mut ab_li,
        );
        build_end_portal_parallax_mesh(
            pos,
            [pos[0] + 2.5, pos[1] + 0.75 - 2.0, pos[2] + 0.5],
            0.0,
            &mut bl_b,
            &mut bl_bi,
            &mut bl_l,
            &mut bl_li,
        );
        assert_ne!(
            ab_b[0].uv[0], bl_b[0].uv[0],
            "above vs below End Portal must use signed height projection"
        );
        // Base layer (angle=0, scale=0.125): (p0.x - cam.x) = -2.5; above shifts U negative, below shifts U positive!
        assert!(ab_b[0].uv[0] < 0.0 && bl_b[0].uv[0] > 0.0);
    }

    #[test]
    fn enchanting_book_ex_drives_flipping_pages_from_explicit_page_flip_state() {
        let mut v0 = Vec::new();
        let mut i0 = Vec::new();
        let mut v1 = Vec::new();
        let mut i1 = Vec::new();
        build_enchanting_book_mesh_ex([0.0, 64.0, 0.0], 10.0, 1.0, 0.0, 0.1, &mut v0, &mut i0);
        build_enchanting_book_mesh_ex([0.0, 64.0, 0.0], 10.0, 1.0, 0.0, 0.6, &mut v1, &mut i1);
        assert_eq!(v0.len(), ENCHANTING_BOOK_VERTEX_COUNT);
        assert_eq!(i0.len(), ENCHANTING_BOOK_INDEX_COUNT);
        // Covers/spine/pages (everything before the last two 4-vertex flipping page plates) stay identical,
        // while the two flipping page plates rotate distinctly when `page_flip` changes.
        let flip_start = v0.len() - 16;
        assert_eq!(&v0[..flip_start], &v1[..flip_start]);
        assert_ne!(&v0[flip_start..], &v1[flip_start..]);
    }
}
