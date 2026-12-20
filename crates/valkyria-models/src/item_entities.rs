//! Exact Minecraft 1.8.9 world dropped items, item frames, and paintings 3D mesh builders.
//!
//! Geometry, animations, RNG micro-offsets, UVs, and transforms follow the decompiled
//! vanilla Minecraft 1.8.9 client:
//! - `net.minecraft.client.renderer.entity.RenderEntityItem` (`doRender`, `func_177077_a`, `func_177078_a`)
//! - `net.minecraft.client.renderer.tileentity.RenderItemFrame` (`doRender`, `renderItem`)
//!   + `assets/minecraft/models/block/item_frame.json` & `item_frame_map.json`
//! - `net.minecraft.client.renderer.entity.RenderPainting` (`doRender`, `renderPainting`)
//! - `net.minecraft.entity.item.EntityPainting` (`EnumArt` — all 26 paintings)
//! - `net.minecraft.entity.EntityHanging` (`updateFacingWithBoundingBox`, `updateBoundingBox`)

mod motion;
pub use motion::DropMotion;

use core::f32::consts::PI;
use glam::{Mat4, Vec3};

use crate::biped::DEFAULT_COLOR;
use crate::box_mesh::{EntityVertex, MODEL_SCALE, pack_rgba8_unorm};
use crate::held_item_3d::{
    BuiltInTileEntity, HELD_ITEM_THICKNESS, HeldBlockFaceUvs, HeldItemTextureKind,
    append_extruded_item_slices_with_half_z, append_held_block_for_item_id,
    build_held_banner_mesh, build_held_chest_mesh, build_held_skull_mesh,
    builtin_tile_entity_for_item, crop_tile_uv, held_block_bounds_px, is_block_item,
    is_flat_block_item, is_flat_item, item_uses_item_atlas,
};
pub use crate::held_item_3d::build_extruded_item_quads_from_rgba;

/// Exact seed passed to `java.util.Random.setSeed(187L)` in `RenderEntityItem.doRender`.
pub const DROPPED_ITEM_RANDOM_SEED: u64 = 187;

/// Combined scale of a dropped 3D block item (`0.5` in `RenderEntityItem` * `0.5` in `RenderItem`).
pub const DROPPED_ITEM_BLOCK_SCALE: f32 = 0.25;

/// Combined scale of a dropped 2D extruded item (`1.0` in `RenderEntityItem` * `0.5` in `RenderItem`).
pub const DROPPED_ITEM_FLAT_SCALE: f32 = 0.5;

/// Base vertical lift above `EntityItem.posY` (`0.25F * ground.scale.y` in `RenderEntityItem`).
pub const DROPPED_ITEM_Y_LIFT: f32 = 0.25;

/// Half-range of the `Random(187)` cluster offset for stacked 3D block items (`[-0.15, +0.15]`).
pub const DROPPED_ITEM_BLOCK_SPREAD: f32 = 0.15;

/// Exact precomputed `java.util.Random(187L)` cluster offsets for up to 5 stacked 3D block copies
/// (`RenderEntityItem.doRender` lines 71, 89-94), matching `dropped_block.wgsl` 100% bit-for-bit.
pub const DROPPED_BLOCK_CLUSTER_OFFSETS: [[f32; 3]; 5] = [
    [0.0, 0.0, 0.0],
    [0.07211214304, 0.02491743676, -0.01848757267],
    [-0.002575761173, 0.07685644925, 0.1363935024],
    [-0.02669012733, -0.08350791782, 0.06762894988],
    [-0.08549709618, 0.05365375057, 0.0770919621],
];

/// Per-block-state palette entry (128 bytes) shared across all dropped block instances of the same
/// block state in one frame (`dropped_block.wgsl` `@group(3) @binding(1)`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuDroppedBlockUvSet {
    /// Cropped `BlockAtlas` UV rectangles `[u0, v0, u1, v1]` in canonical order:
    /// `[0] +Y Top, [1] -Y Bottom, [2] +Z South, [3] -Z North, [4] +X East, [5] -X West`.
    pub face_uvs: [[f32; 4]; 6],
    /// Local element center `[cx, cy, cz, 0.0]` in `[-0.5, +0.5]` block units (matches `append_held_block_element`).
    pub center_pad: [f32; 4],
    /// Local element half-extents `[hx, hy, hz, 0.0]` in block units (`0.5` for full cubes).
    pub half_pad: [f32; 4],
}

impl GpuDroppedBlockUvSet {
    /// Builds the exact GPU UV & geometry bounds palette entry matching `append_held_block_element`.
    #[inline]
    #[must_use]
    pub fn from_block_item(item_id: i16, uvs: &HeldBlockFaceUvs) -> Self {
        let ([fx, fy, fz], [tx, ty, tz]) = held_block_bounds_px(item_id);
        let center_pad = [
            (fx + tx) * (0.5 * MODEL_SCALE) - 0.5,
            (fy + ty) * (0.5 * MODEL_SCALE) - 0.5,
            (fz + tz) * (0.5 * MODEL_SCALE) - 0.5,
            0.0,
        ];
        let half_pad = [
            (tx - fx) * (0.5 * MODEL_SCALE),
            (ty - fy) * (0.5 * MODEL_SCALE),
            (tz - fz) * (0.5 * MODEL_SCALE),
            0.0,
        ];
        let face_uvs = [
            crop_tile_uv(uvs.top, [fx, fz, tx, tz]),
            crop_tile_uv(uvs.bottom, [fx, 16.0 - tz, tx, 16.0 - fz]),
            crop_tile_uv(uvs.south, [fx, 16.0 - ty, tx, 16.0 - fy]),
            crop_tile_uv(uvs.north, [16.0 - tx, 16.0 - ty, 16.0 - fx, 16.0 - fy]),
            crop_tile_uv(uvs.east, [16.0 - tz, 16.0 - ty, 16.0 - fz, 16.0 - fy]),
            crop_tile_uv(uvs.west, [fz, 16.0 - ty, tz, 16.0 - fy]),
        ];
        Self {
            face_uvs,
            center_pad,
            half_pad,
        }
    }
}

/// `GpuDroppedBlockInstance::meta_packed` flag bit 30: when set, `pos_rot = [wx, wy, wz, hover_start]`
/// and `scale = age_ticks` (scale fixed at `0.25`), and the vertex shader evaluates exact vanilla
/// bobbing (`sin((age_ticks + partial_ticks)*0.1 + hover_start)*0.1 + 0.1 + 0.25`) and Y rotation
/// (`(age_ticks + partial_ticks)*0.05 + hover_start`) on the GPU — making stationary dropped blocks
/// 100% static on CPU across all sub-tick frames!
pub const DROPPED_BLOCK_GPU_ANIM_BIT: u32 = 1 << 30;

/// Compact 32-byte GPU instance for one dropped 3D block cube copy (`dropped_block.wgsl`
/// `@group(3) @binding(0)`). Renders 1,500+ TNT crater dropped blocks in ONE single GPU draw call!
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuDroppedBlockInstance {
    /// `[world_x, world_y + bob + 0.25, world_z, rot_y_rad]`.
    pub pos_rot: [f32; 4],
    /// Packed RGBA8 tint for faces `1..6` (`-Y, +Z, -Z, +X, -X`).
    pub side_tint_rgba8: u32,
    /// Packed RGBA8 tint for face `0` (`+Y` top, e.g. grass biome tint).
    pub top_tint_rgba8: u32,
    /// Bit layout: `uv_set_idx(16) | bl(4)<<16 | sl(4)<<20 | cluster_idx(3)<<24 | flags(5)<<27`.
    pub meta_packed: u32,
    /// Uniform block scale, or X pitch in radians when meta bit 31 is set (scale fixed at 0.25).
    pub scale: f32,
}

impl GpuDroppedBlockInstance {
    /// Returns `true` if `item_id` renders as a single-cuboid 3D block from `BlockAtlas`
    /// (covering all full cubes, slabs, carpets, snow layers, enchanting tables, etc. — 95%+ of blocks).
    #[inline]
    #[must_use]
    pub const fn supports_item_id(item_id: i16) -> bool {
        if !is_block_item(item_id) || item_uses_item_atlas(item_id) {
            return false;
        }
        // Exclude built-in tile entities (chest/enderchest/trapped_chest/skull/banner) and
        // multi-cuboid blocks (hopper, anvil, stairs, fences, fence gates, walls, dragon egg,
        // beacon, cauldron, brewing stand, bed) which continue using the exact CPU mesh builder.
        !matches!(
            item_id,
            26 | 53
                | 54
                | 67
                | 85
                | 107..=109
                | 113
                | 114
                | 117
                | 118
                | 122
                | 128
                | 130
                | 134..=136
                | 138
                | 139
                | 144
                | 145
                | 146
                | 154
                | 156
                | 163
                | 164
                | 176
                | 177
                | 180
                | 183..=192
        )
    }

    /// Appends `1..=5` GPU-instanced cube copies for one dropped 3D block stack (exact vanilla
    /// `RenderEntityItem.doRender` bobbing, rotation, `Random(187)` spread, and lightmap).
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn append_dropped_stack(
        world_pos: [f32; 3],
        age_ticks: f32,
        partial_ticks: f32,
        hover_start: f32,
        stack_size: u8,
        uv_set_idx: u16,
        side_tint: [f32; 4],
        top_tint: [f32; 4],
        block_light: u8,
        sky_light: u8,
        out: &mut Vec<Self>,
    ) {
        let side_tint_rgba8 = pack_rgba8_unorm(side_tint);
        let top_tint_rgba8 = pack_rgba8_unorm(top_tint);
        Self::append_dropped_stack_packed(
            world_pos,
            age_ticks,
            partial_ticks,
            hover_start,
            stack_size,
            uv_set_idx,
            side_tint_rgba8,
            top_tint_rgba8,
            block_light,
            sky_light,
            out,
        );
    }

    /// Pre-packed RGBA8 variant of [`Self::append_dropped_stack`] avoiding redundant float->u8
    /// color packing on hot 1,500+ TNT crater dropped block loops.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn append_dropped_stack_packed(
        world_pos: [f32; 3],
        age_ticks: f32,
        partial_ticks: f32,
        hover_start: f32,
        stack_size: u8,
        uv_set_idx: u16,
        side_tint_rgba8: u32,
        top_tint_rgba8: u32,
        block_light: u8,
        sky_light: u8,
        out: &mut Vec<Self>,
    ) {
        let count = dropped_item_model_count(stack_size);
        let bob = dropped_item_bob_offset(age_ticks, partial_ticks, hover_start);
        let rot_y_rad = (age_ticks + partial_ticks) / 20.0 + hover_start;
        let pos_rot = [
            world_pos[0],
            world_pos[1] + bob + DROPPED_ITEM_Y_LIFT,
            world_pos[2],
            rot_y_rad,
        ];
        let base_meta = u32::from(uv_set_idx)
            | (u32::from(block_light & 0x0F) << 16)
            | (u32::from(sky_light & 0x0F) << 20);
        if out.capacity() - out.len() < count {
            out.reserve(count.max(256));
        }
        let len = out.len();
        let spare = &mut out.spare_capacity_mut()[..count];
        for (cluster_idx, slot) in spare.iter_mut().enumerate() {
            slot.write(Self {
                pos_rot,
                side_tint_rgba8,
                top_tint_rgba8,
                meta_packed: base_meta | ((cluster_idx as u32) << 24),
                scale: DROPPED_ITEM_BLOCK_SCALE,
            });
        }
        // SAFETY: We just initialized all `count` slots after ensuring capacity >= len + count.
        unsafe {
            out.set_len(len + count);
        }
    }

    /// GPU-animated variant of [`Self::append_dropped_stack_packed`] for vanilla world drops
    /// (`item_physics == false`): stores tick-constant `(world_pos, hover_start, age_ticks)` with
    /// [`DROPPED_BLOCK_GPU_ANIM_BIT`] so the vertex shader computes exact bob & Y rotation using
    /// `partial_ticks`, enabling 0-CPU-work caching across all sub-tick frames!
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn append_dropped_stack_gpu_anim(
        world_pos: [f32; 3],
        age_ticks: f32,
        hover_start: f32,
        stack_size: u8,
        uv_set_idx: u16,
        side_tint_rgba8: u32,
        top_tint_rgba8: u32,
        block_light: u8,
        sky_light: u8,
        out: &mut Vec<Self>,
    ) {
        let count = dropped_item_model_count(stack_size);
        let pos_rot = [world_pos[0], world_pos[1], world_pos[2], hover_start];
        let base_meta = u32::from(uv_set_idx)
            | (u32::from(block_light & 0x0F) << 16)
            | (u32::from(sky_light & 0x0F) << 20)
            | DROPPED_BLOCK_GPU_ANIM_BIT;
        if out.capacity() - out.len() < count {
            out.reserve(count.max(256));
        }
        let len = out.len();
        let spare = &mut out.spare_capacity_mut()[..count];
        for (cluster_idx, slot) in spare.iter_mut().enumerate() {
            slot.write(Self {
                pos_rot,
                side_tint_rgba8,
                top_tint_rgba8,
                meta_packed: base_meta | ((cluster_idx as u32) << 24),
                scale: age_ticks,
            });
        }
        // SAFETY: We just initialized all `count` slots after ensuring capacity >= len + count.
        unsafe {
            out.set_len(len + count);
        }
    }
}

/// Z-spacing between layered copies of a stacked flat 2D dropped item (`0.046875F = 3 / 64`).
pub const DROPPED_ITEM_FLAT_Z_STEP: f32 = 0.046875;

/// Vanilla 1.8.9 item ID for `minecraft:painting`.
pub const ITEM_ID_PAINTING: i16 = 321;

/// Vanilla 1.8.9 item ID for `minecraft:filled_map` (uses expanded `item_frame_map.json` border
/// and 90° rotation steps in `RenderItemFrame`).
pub const ITEM_ID_FILLED_MAP: i16 = 358;

/// Vanilla 1.8.9 item ID for `minecraft:item_frame`.
pub const ITEM_ID_ITEM_FRAME: i16 = 389;

/// Number of textured quads emitted by the birch wood + leather backdrop of an item frame
/// (`2` backdrop + `6` bottom + `6` top + `4` west + `4` east = `22` quads from `item_frame.json`).
pub const ITEM_FRAME_BORDER_QUAD_COUNT: usize = 22;

/// Number of vertices emitted for the item frame border + backdrop (`22 * 4 = 88`).
pub const ITEM_FRAME_BORDER_VERTEX_COUNT: usize = ITEM_FRAME_BORDER_QUAD_COUNT * 4;

/// Number of triangle indices emitted for the item frame border + backdrop (`22 * 6 = 132`).
pub const ITEM_FRAME_BORDER_INDEX_COUNT: usize = ITEM_FRAME_BORDER_QUAD_COUNT * 6;

/// Local Z translation applied before rendering a mounted item in `RenderItemFrame.doRender` (`7 / 16`).
pub const ITEM_FRAME_MOUNT_Z_OFFSET: f32 = 0.4375;

/// Scale of a 3D block mounted in an item frame (`0.5` in `RenderItemFrame` * `0.5` in `RenderItem`).
pub const ITEM_FRAME_BLOCK_SCALE: f32 = 0.25;

/// Scale of a flat 2D item mounted in an item frame (`0.5` * `2.0` preTransform * `0.5` RenderItem).
pub const ITEM_FRAME_FLAT_SCALE: f32 = 0.5;

/// Width in pixels of `textures/painting/paintings_kristoffer_zetterstrand.png`.
pub const PAINTING_TEX_WIDTH: f32 = 256.0;

/// Height in pixels of `textures/painting/paintings_kristoffer_zetterstrand.png`.
pub const PAINTING_TEX_HEIGHT: f32 = 256.0;

/// Painting wood frame thickness in world blocks (`1 / 16 = 0.0625`, spanning `[-0.5, +0.5]` px).
pub const PAINTING_THICKNESS: f32 = MODEL_SCALE;

/// Wall center offset from `EntityHanging.updateBoundingBox` (`15 / 32 = 0.46875` blocks).
pub const PAINTING_WALL_OFFSET: f32 = 0.46875;

/// Vanilla resource path for the 1.8.9 painting atlas texture.
pub const PAINTING_TEXTURE_PATH: &str = "textures/painting/paintings_kristoffer_zetterstrand.png";

/// Total number of vanilla Minecraft 1.8.9 painting motives (`EntityPainting.EnumArt`).
pub const PAINTING_ART_COUNT: usize = 26;

// ============================================================================
// Exact `java.util.Random` 48-bit LCG (for `RenderEntityItem` seed `187L`)
// ============================================================================
// Shared Hanging Facing & Geometry Helpers
// ============================================================================

/// Horizontal wall facing direction for hanging entities (`EntityItemFrame` and `EntityPainting`),
/// using vanilla Minecraft 1.8.9 `EnumFacing.getHorizontalIndex()` (`0 = South, 1 = West, 2 = North, 3 = East`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum HangingFacing {
    /// South (`+Z`), `horizontalIndex = 0`, `EnumFacing` index `3`, `rotationYaw = 0°`.
    South = 0,
    /// West (`-X`), `horizontalIndex = 1`, `EnumFacing` index `4`, `rotationYaw = 90°`.
    West = 1,
    /// North (`-Z`), `horizontalIndex = 2`, `EnumFacing` index `2`, `rotationYaw = 180°`.
    North = 2,
    /// East (`+X`), `horizontalIndex = 3`, `EnumFacing` index `5`, `rotationYaw = 270°`.
    East = 3,
}

impl HangingFacing {
    /// All 4 horizontal cardinal facings in vanilla `EnumFacing.HORIZONTALS` order.
    pub const ALL: [Self; 4] = [Self::South, Self::West, Self::North, Self::East];

    /// Converts a vanilla 1.8.9 horizontal facing index (`0..=3`, wrapping mod 4) used by
    /// `S10PacketSpawnPainting`, `S0EPacketSpawnObject` (item frame `data`), and NBT `"Facing"`.
    #[inline]
    #[must_use]
    pub const fn from_horizontal_index(index: u8) -> Self {
        match index & 3 {
            0 => Self::South,
            1 => Self::West,
            2 => Self::North,
            _ => Self::East,
        }
    }

    /// Converts a vanilla `EnumFacing` index (`2 = North, 3 = South, 4 = West, 5 = East`).
    #[inline]
    #[must_use]
    pub const fn from_enum_facing(facing_index: u8) -> Option<Self> {
        match facing_index {
            2 => Some(Self::North),
            3 => Some(Self::South),
            4 => Some(Self::West),
            5 => Some(Self::East),
            _ => None,
        }
    }

    /// Returns the vanilla `EnumFacing.getHorizontalIndex()` (`0..=3`).
    #[inline]
    #[must_use]
    pub const fn horizontal_index(self) -> u8 {
        self as u8
    }

    /// Returns the vanilla `EntityHanging.rotationYaw` in degrees (`horizontalIndex * 90°`).
    #[inline]
    #[must_use]
    pub const fn rotation_yaw_deg(self) -> f32 {
        (self as u8 as f32) * 90.0
    }

    /// Returns the outward unit wall normal vector `[nx, ny, nz]` in world space.
    #[inline]
    #[must_use]
    pub const fn normal(self) -> [f32; 3] {
        match self {
            Self::South => [0.0, 0.0, 1.0],
            Self::West => [-1.0, 0.0, 0.0],
            Self::North => [0.0, 0.0, -1.0],
            Self::East => [1.0, 0.0, 0.0],
        }
    }

    /// Returns `EnumFacing.rotateYCCW()` used by `EntityHanging.updateBoundingBox`.
    #[inline]
    #[must_use]
    pub const fn rotate_y_ccw(self) -> Self {
        match self {
            Self::South => Self::East,
            Self::West => Self::South,
            Self::North => Self::West,
            Self::East => Self::North,
        }
    }
}

/// Appends a single CCW quad transformed by `transform`, computing its outward unit normal from
/// vertex winding `(q1 - q0) × (q2 - q0)`.
fn append_quad(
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

/// Appends a single CCW quad with unit vertex shading (`1.0` factor on `tint`), because
/// `entity.wgsl` already applies Minecraft directional normal lighting on the GPU.
fn append_world_shaded_quad(
    local_corners: [Vec3; 4],
    uvs: [[f32; 2]; 4],
    transform: Mat4,
    tint: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    append_quad(local_corners, uvs, transform, tint, vertices, indices);
}

/// Appends a 16×16 GPU alpha-cutout extruded 3D item mesh (`[-0.5, +0.5] × [-0.5, +0.5] × [-1/32, +1/32]`,
/// `66` quads = `264` vertices, `396` indices) with horizontally mirrored back face and all 16×4
/// pixel-boundary extrusion slices so flat items never show a hollow paper-strip gap edge-on.
fn append_extruded_item_prism(
    transform: Mat4,
    item_uv: [f32; 4],
    tint: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    append_extruded_item_slices_with_half_z(
        transform,
        item_uv,
        tint,
        HELD_ITEM_THICKNESS * 0.5,
        vertices,
        indices,
    );
}

// ============================================================================
// 1. Dropped Item Entities (`RenderEntityItem.java`)
// ============================================================================

/// Complete Minecraft 1.8.9 dropped item entity render state (`EntityItem` + `RenderEntityItem`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DroppedItemState {
    pub motion: Option<DropMotion>,
    /// Vanilla 1.8.9 item/block ID (`<= 0` = empty/air, `1..=255` = 3D block cube, `>= 256` = extruded 2D item).
    pub item_id: i16,
    /// Item stack size (`1..=64`) controlling stack cluster count (`1..=5` copies via `getModelCount`).
    pub stack_size: u8,
    /// Entity age in integer/continuous ticks (`EntityItem.getAge()`).
    pub age: f32,
    /// Sub-tick interpolation factor in `0.0..=1.0` (`partialTicks`).
    pub partial_ticks: f32,
    /// Per-entity random phase offset in `[0, 2π)` (`EntityItem.hoverStart`).
    pub hover_start: f32,
    /// Per-face `BlockAtlas` UVs used when `item_id` is in `1..=255`.
    pub block_uvs: HeldBlockFaceUvs,
    /// `ItemAtlas` UV rectangle `[u0, v0, u1, v1]` used when `item_id >= 256`.
    pub item_uv: [f32; 4],
    /// Base RGBA tint multiplier (defaults to opaque white `[1.0, 1.0, 1.0, 1.0]`).
    pub tint: [f32; 4],
    /// Optional separate RGBA tint for the `+Y` top face of 3D blocks (e.g., grass biome tint).
    pub top_face_tint: Option<[f32; 4]>,
    /// Optional layer-1 overlay UV (potion bottle liquid, spawn egg spots, dyed leather armor overlay).
    pub overlay_uv: Option<[f32; 4]>,
    /// RGBA tint for layer-1 overlay (defaults to opaque white).
    pub overlay_tint: [f32; 4],
}

impl Default for DroppedItemState {
    fn default() -> Self {
        Self {
            item_id: 1,
            stack_size: 1,
            age: 0.0,
            partial_ticks: 0.0,
            hover_start: 0.0,
            motion: None,
            block_uvs: HeldBlockFaceUvs::default(),
            item_uv: [0.0, 0.0, 1.0, 1.0],
            tint: DEFAULT_COLOR,
            top_face_tint: None,
            overlay_uv: None,
            overlay_tint: DEFAULT_COLOR,
        }
    }
}

/// Exact vanilla 1.8.9 `RenderEntityItem.func_177078_a` (`getModelCount`):
/// - `1` for stack size `1` (or `<= 1`)
/// - `2` for stack size `2..=16`
/// - `3` for stack size `17..=32`
/// - `4` for stack size `33..=48`
/// - `5` for stack size `49..=64` (and `> 48`)
#[inline]
#[must_use]
pub const fn dropped_item_model_count(stack_size: u8) -> usize {
    if stack_size > 48 {
        5
    } else if stack_size > 32 {
        4
    } else if stack_size > 16 {
        3
    } else if stack_size > 1 {
        2
    } else {
        1
    }
}

/// Exact vanilla 1.8.9 `RenderEntityItem.func_177077_a` vertical bobbing offset:
/// `sin((age + partial_ticks) / 10.0 + hover_start) * 0.1 + 0.1` (range `[0.0, 0.2]`).
#[inline]
#[must_use]
pub fn dropped_item_bob_offset(age: f32, partial_ticks: f32, hover_start: f32) -> f32 {
    crate::box_mesh::fast_sin_f32((age + partial_ticks) * 0.1 + hover_start) * 0.1 + 0.1
}

/// Exact vanilla 1.8.9 `RenderEntityItem.func_177077_a` continuous Y rotation angle in degrees:
/// `((age + partial_ticks) / 20.0 + hover_start) * (180.0 / PI)`.
#[inline]
#[must_use]
pub fn dropped_item_rotation_deg(age: f32, partial_ticks: f32, hover_start: f32) -> f32 {
    ((age + partial_ticks) / 20.0 + hover_start) * (180.0 / PI)
}

/// Computes the exact vanilla 1.8.9 per-copy local micro-offsets for a dropped item stack cluster.
///
/// - For 3D blocks (`is_block == true`): copy `0` is at `[0, 0, 0]`, and each subsequent copy
///   draws 3 floats from `java.util.Random(187L)` mapped to `[-0.15, +0.15]` along X, Y, Z
///   (`RenderEntityItem.doRender` lines 71, 89-94).
/// - For flat 2D items (`is_block == false`): copies are centered and layered along local Z by
///   `0.046875` (`3 / 64`) blocks (`RenderEntityItem` lines 45-46, 108).
#[must_use]
pub fn dropped_item_cluster_offsets(count: usize, is_block: bool) -> Vec<[f32; 3]> {
    let mut offsets = Vec::with_capacity(count);
    if is_block {
        let mut rng = valkyria_core::JavaLcg::from_u64(DROPPED_ITEM_RANDOM_SEED);
        for i in 0..count {
            if i == 0 {
                offsets.push([0.0, 0.0, 0.0]);
            } else {
                let ox = (rng.next_float() * 2.0 - 1.0) * DROPPED_ITEM_BLOCK_SPREAD;
                let oy = (rng.next_float() * 2.0 - 1.0) * DROPPED_ITEM_BLOCK_SPREAD;
                let oz = (rng.next_float() * 2.0 - 1.0) * DROPPED_ITEM_BLOCK_SPREAD;
                offsets.push([ox, oy, oz]);
            }
        }
    } else {
        let z_start = -DROPPED_ITEM_FLAT_Z_STEP * (count.saturating_sub(1) as f32) * 0.5;
        for i in 0..count {
            offsets.push([0.0, 0.0, z_start + (i as f32) * DROPPED_ITEM_FLAT_Z_STEP]);
        }
    }
    offsets
}

/// Builds and appends a Minecraft 1.8.9 dropped item entity mesh (`RenderEntityItem.doRender`)
/// at `world_pos`, returning the texture atlas required (`BlockAtlas` for `1..=255`, `ItemAtlas`
/// for `>= 256`), or `None` if `item_id <= 0` or `stack_size == 0`.
///
/// For 3D blocks (`is_block_item`), emits `count * 24` vertices (`count * 36` indices).
/// For flat items (`>= 256` or `is_flat_block_item`), emits `count * HELD_ITEM_VERTEX_COUNT`
/// (`count * 264`) vertices using 16×16 GPU alpha-cutout 3D extrusion so dropped items never show
/// a hollow gap edge-on; pass raw sprite RGBA to [`build_dropped_item_entity_mesh_with_rgba`]
/// for minimal `ItemModelGenerator` span-merged pixel extrusion.
#[cfg(test)]
fn build_dropped_item_entity_mesh(
    world_pos: [f32; 3],
    state: &DroppedItemState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> Option<HeldItemTextureKind> {
    build_dropped_item_entity_mesh_with_rgba(world_pos, state, None, vertices, indices)
}

/// Builds and appends a Minecraft 1.8.9 dropped item entity mesh (`RenderEntityItem.doRender`)
/// at `world_pos`, optionally using exact `ItemModelGenerator` alpha-aware pixel extrusion when
/// `rgba` (`Some((pixels_rgba8, width, height))`) is supplied for a flat item or flat block item.
///
/// When `rgba` is `None`, flat items automatically use 16×16 GPU alpha-cutout pixel-boundary
/// extrusion slices (`append_extruded_item_prism`) so every opaque silhouette pixel has solid
/// `1/16`-thick side walls with zero hollow gap.
pub fn build_dropped_item_entity_mesh_with_rgba(
    world_pos: [f32; 3],
    state: &DroppedItemState,
    rgba: Option<(&[u8], usize, usize)>,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> Option<HeldItemTextureKind> {
    if state.item_id <= 0 || state.stack_size == 0 {
        return None;
    }

    let is_block = is_block_item(state.item_id);
    let count = dropped_item_model_count(state.stack_size);
    let base_transform = state.base_transform(world_pos, is_block);

    let offsets = dropped_item_cluster_offsets(count, is_block);

    if is_block {
        let block_scale = Mat4::from_scale(Vec3::splat(DROPPED_ITEM_BLOCK_SCALE));
        for offset in offsets {
            let instance_mat =
                base_transform * Mat4::from_translation(Vec3::from(offset)) * block_scale;
            append_held_block_for_item_id(
                state.item_id,
                instance_mat,
                &state.block_uvs,
                state.tint,
                state.top_face_tint,
                [1.0, 1.0, 1.0],
                vertices,
                indices,
            );
        }
        Some(HeldItemTextureKind::BlockAtlas)
    } else if is_flat_block_item(state.item_id) && !item_uses_item_atlas(state.item_id) {
        // Non-cube flat/cross block items (torches, flowers, saplings, rails, ladders, cobwebs,
        // glass panes, iron bars, vines, lily pads, etc.) render as extruded flat sprites sampling
        // their actual `BlockAtlas` tile UV rect rather than `[0.0..1.0]^2` on `ItemAtlas`.
        // Note: `154` (Hopper) and `166` (Barrier) use `ItemAtlas` (`items/hopper.png` &
        // `items/barrier.png`) per vanilla 1.8.9 `models/item/{hopper,barrier}.json`.
        let flat_scale = Mat4::from_scale(Vec3::splat(DROPPED_ITEM_FLAT_SCALE));
        let sprite_uv = if state.block_uvs.north != [0.0, 0.0, 1.0, 1.0] {
            state.block_uvs.north
        } else if state.block_uvs.top != [0.0, 0.0, 1.0, 1.0] {
            state.block_uvs.top
        } else {
            state.item_uv
        };
        let block_tint = state.top_face_tint.unwrap_or(state.tint);
        for offset in offsets {
            let instance_mat =
                base_transform * Mat4::from_translation(Vec3::from(offset)) * flat_scale;
            if let Some((pixels, w, h)) = rgba {
                build_extruded_item_quads_from_rgba(
                    pixels,
                    w,
                    h,
                    sprite_uv,
                    instance_mat,
                    block_tint,
                    vertices,
                    indices,
                );
            } else {
                append_extruded_item_prism(instance_mat, sprite_uv, block_tint, vertices, indices);
            }
        }
        Some(HeldItemTextureKind::BlockAtlas)
    } else {
        debug_assert!(is_flat_item(state.item_id));
        let flat_scale = Mat4::from_scale(Vec3::splat(DROPPED_ITEM_FLAT_SCALE));
        for offset in offsets {
            let instance_mat =
                base_transform * Mat4::from_translation(Vec3::from(offset)) * flat_scale;
            if let Some((pixels, w, h)) = rgba {
                build_extruded_item_quads_from_rgba(
                    pixels,
                    w,
                    h,
                    state.item_uv,
                    instance_mat,
                    state.tint,
                    vertices,
                    indices,
                );
            } else {
                append_extruded_item_prism(
                    instance_mat,
                    state.item_uv,
                    state.tint,
                    vertices,
                    indices,
                );
            }
            if let Some(ov_uv) = state.overlay_uv {
                let ov_mat = instance_mat * Mat4::from_scale(Vec3::new(1.002, 1.002, 1.032));
                append_extruded_item_prism(ov_mat, ov_uv, state.overlay_tint, vertices, indices);
            }
        }
        Some(HeldItemTextureKind::ItemAtlas)
    }
}

/// Fast zero-allocation dropped-item mesh builder reusing a pre-cached pixel-tight
/// [`crate::held_item_3d::CachedExtrudedSpriteMesh`] across all clustered sub-items (`1..=5`)
/// so generators with dozens of dropped stacks never crop or scan atlas RGBA pixels per frame.
pub fn build_dropped_item_entity_mesh_cached(
    world_pos: [f32; 3],
    state: &DroppedItemState,
    cached_sprite: Option<&crate::held_item_3d::CachedExtrudedSpriteMesh>,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> Option<HeldItemTextureKind> {
    if state.item_id <= 0 || state.stack_size == 0 {
        return None;
    }
    let is_block = is_block_item(state.item_id);
    if is_block {
        return build_dropped_item_entity_mesh_with_rgba(world_pos, state, None, vertices, indices);
    }
    let Some(mesh) = cached_sprite else {
        return build_dropped_item_entity_mesh_with_rgba(world_pos, state, None, vertices, indices);
    };
    let count = dropped_item_model_count(state.stack_size);
    let base_transform = state.base_transform(world_pos, false);
    let offsets = dropped_item_cluster_offsets(count, false);
    let flat_scale = Mat4::from_scale(Vec3::splat(DROPPED_ITEM_FLAT_SCALE));
    let is_flat_block = is_flat_block_item(state.item_id) && !item_uses_item_atlas(state.item_id);
    let base_color = if is_flat_block {
        state.top_face_tint.unwrap_or(state.tint)
    } else {
        state.tint
    };
    vertices.reserve(mesh.verts.len() * offsets.len());
    indices.reserve(mesh.indices.len() * offsets.len());
    for offset in offsets {
        let instance_mat =
            base_transform * Mat4::from_translation(Vec3::from(offset)) * flat_scale;
        mesh.append_transformed(instance_mat, base_color, state.overlay_tint, vertices, indices);
    }
    Some(if is_flat_block {
        HeldItemTextureKind::BlockAtlas
    } else {
        HeldItemTextureKind::ItemAtlas
    })
}

/// Builds and appends a dropped 3D `TileEntityItemStackRenderer` item (`54` Chest, `146` Trapped
/// Chest, `130` Ender Chest, `397` Skull, `425` Banner) using real `ModelChest`,
/// `ModelSkeletonHead`/`ModelHumanoidHead`, and `ModelBanner` geometry with `RenderEntityItem`
/// bobbing, spin, and cluster spread. Returns `None` if `state.item_id` is not a built-in TE item.
pub fn build_dropped_builtin_tile_entity_mesh(
    world_pos: [f32; 3],
    state: &DroppedItemState,
    item_damage: u8,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> Option<BuiltInTileEntity> {
    if state.stack_size == 0 {
        return None;
    }
    let te_kind = builtin_tile_entity_for_item(state.item_id)?;
    let count = dropped_item_model_count(state.stack_size);
    let base_transform = state.base_transform(world_pos, true);
    let scale = Mat4::from_scale(Vec3::splat(DROPPED_ITEM_BLOCK_SCALE));
    let offsets = dropped_item_cluster_offsets(count, true);

    for offset in offsets {
        let instance_mat = base_transform * Mat4::from_translation(Vec3::from(offset)) * scale;
        match te_kind {
            BuiltInTileEntity::Chest
            | BuiltInTileEntity::TrappedChest
            | BuiltInTileEntity::EnderChest => {
                build_held_chest_mesh(instance_mat, vertices, indices);
            }
            BuiltInTileEntity::Skull => {
                build_held_skull_mesh(instance_mat, item_damage, vertices, indices);
            }
            BuiltInTileEntity::Banner => {
                build_held_banner_mesh(instance_mat, state.tint, vertices, indices);
            }
        }
    }
    Some(te_kind)
}

// ============================================================================
// 2. Item Frames (`RenderItemFrame.java`, `item_frame.json`, `item_frame_map.json`)
// ============================================================================

/// Complete Minecraft 1.8.9 item frame descriptor (`EntityItemFrame` + `RenderItemFrame`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ItemFrameState {
    /// Horizontal wall facing direction (`South`, `West`, `North`, `East`) pointing into the room.
    pub facing: HangingFacing,
    /// Mounted item rotation step (`0..=7`). Regular items rotate by `(rotation % 8) * 45°`;
    /// filled maps (`item_id == 358`) rotate by `(rotation % 4) * 90°`.
    pub rotation: u8,
    /// Mounted item ID (`<= 0` = empty frame, `1..=255` = 3D block, `>= 256` = flat item,
    /// `358` = filled map with full `16×16` `item_frame_map.json` border).
    pub item_id: i16,
    /// `BlockAtlas` tile UV `[u0, v0, u1, v1]` for `blocks/planks_birch`.
    pub wood_uv: [f32; 4],
    /// `BlockAtlas` tile UV `[u0, v0, u1, v1]` for `blocks/itemframe_background`.
    pub backdrop_uv: [f32; 4],
    /// Per-face `BlockAtlas` UVs used when the mounted item is a 3D block (`1..=255`).
    pub block_uvs: HeldBlockFaceUvs,
    /// `ItemAtlas` tile UV `[u0, v0, u1, v1]` used when the mounted item is flat (`>= 256`).
    pub item_uv: [f32; 4],
    /// Base RGBA tint for the birch wood frame (defaults to opaque white `[1.0, 1.0, 1.0, 1.0]`).
    pub frame_tint: [f32; 4],
    /// Base RGBA tint for the leather/map backdrop (defaults to opaque white `[1.0, 1.0, 1.0, 1.0]`).
    pub backdrop_tint: [f32; 4],
    /// Base RGBA tint for the mounted item (defaults to opaque white `[1.0, 1.0, 1.0, 1.0]`).
    pub item_tint: [f32; 4],
    /// Optional separate RGBA tint for the `+Y` top face of a mounted 3D block.
    pub top_face_tint: Option<[f32; 4]>,
    /// Optional layer-1 `ItemAtlas` overlay UV (for Potions, Spawn Eggs, and Leather Armor).
    pub overlay_uv: Option<[f32; 4]>,
    /// RGBA tint for the optional layer-1 overlay sprite.
    pub overlay_tint: [f32; 4],
}

impl Default for ItemFrameState {
    fn default() -> Self {
        Self {
            facing: HangingFacing::South,
            rotation: 0,
            item_id: 0,
            wood_uv: [0.0, 0.0, 1.0, 1.0],
            backdrop_uv: [0.0, 0.0, 1.0, 1.0],
            block_uvs: HeldBlockFaceUvs::default(),
            item_uv: [0.0, 0.0, 1.0, 1.0],
            frame_tint: DEFAULT_COLOR,
            backdrop_tint: DEFAULT_COLOR,
            item_tint: DEFAULT_COLOR,
            top_face_tint: None,
            overlay_uv: None,
            overlay_tint: DEFAULT_COLOR,
        }
    }
}

/// Index ranges and texture atlas assignments emitted by [`build_item_frame_mesh`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ItemFrameMeshParts {
    /// Index range `(start, end)` for the birch wood border + leather/map backdrop (`BlockAtlas`).
    pub frame_index_range: (usize, usize),
    /// Optional `(index_range, texture_kind)` for the mounted item (`None` if frame is empty).
    pub mounted_item: Option<((usize, usize), HeldItemTextureKind)>,
}

/// Exact `RenderItemFrame.renderItem` mounted-item Z rotation in degrees:
/// - Regular items: `(rotation % 8) * 45.0` (8 steps of `45°`)
/// - Filled maps (`is_map == true`): `((rotation % 4) * 2) * 45.0` (4 steps of `90°`)
#[inline]
#[must_use]
pub const fn item_frame_rotation_deg(rotation: u8, is_map: bool) -> f32 {
    let step = if is_map {
        (rotation % 4) * 2
    } else {
        rotation % 8
    };
    (step as f32) * 45.0
}

/// Exact `RenderItemFrame.doRender` world transform centered at `hanging_block_pos + 0.5`:
/// `T(bx + 0.5, by + 0.5, bz + 0.5) * Ry(180° - facing.rotation_yaw_deg())`.
#[inline]
#[must_use]
pub fn item_frame_world_transform(hanging_block_pos: [f32; 3], facing: HangingFacing) -> Mat4 {
    Mat4::from_translation(Vec3::from(hanging_block_pos) + Vec3::splat(0.5))
        * crate::box_mesh::fast_rot_y((180.0 - facing.rotation_yaw_deg()).to_radians())
}

/// Maps a `[px0, py0, px1, py1]` pixel UV rectangle in `[0..16]` into a normalized atlas tile.
#[inline]
fn sub_tile_uv(tile_uv: [f32; 4], px_uv: [f32; 4]) -> [[f32; 2]; 4] {
    let [u0, v0, u1, v1] = tile_uv;
    let du = u1 - u0;
    let dv = v1 - v0;
    let su0 = u0 + du * (px_uv[0] / 16.0);
    let sv0 = v0 + dv * (px_uv[1] / 16.0);
    let su1 = u0 + du * (px_uv[2] / 16.0);
    let sv1 = v0 + dv * (px_uv[3] / 16.0);
    [[su0, sv0], [su0, sv1], [su1, sv1], [su1, sv0]]
}

#[derive(Copy, Clone)]
enum BlockFace {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

/// Appends one face of a JSON block-model cuboid (`from`..`to` in `[0..16]` pixel coordinates,
/// shifted by `-0.5` blocks to match `RenderItemFrame.doRender` line 64).
#[allow(clippy::too_many_arguments)]
fn append_json_element_face(
    from: [f32; 3],
    to: [f32; 3],
    face: BlockFace,
    tile_uv: [f32; 4],
    px_uv: [f32; 4],
    transform: Mat4,
    tint: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let x0 = from[0] * MODEL_SCALE - 0.5;
    let y0 = from[1] * MODEL_SCALE - 0.5;
    let z0 = from[2] * MODEL_SCALE - 0.5;
    let x1 = to[0] * MODEL_SCALE - 0.5;
    let y1 = to[1] * MODEL_SCALE - 0.5;
    let z1 = to[2] * MODEL_SCALE - 0.5;

    let corners = match face {
        BlockFace::Up => [
            Vec3::new(x0, y1, z0),
            Vec3::new(x0, y1, z1),
            Vec3::new(x1, y1, z1),
            Vec3::new(x1, y1, z0),
        ],
        BlockFace::Down => [
            Vec3::new(x0, y0, z1),
            Vec3::new(x0, y0, z0),
            Vec3::new(x1, y0, z0),
            Vec3::new(x1, y0, z1),
        ],
        BlockFace::South => [
            Vec3::new(x0, y1, z1),
            Vec3::new(x0, y0, z1),
            Vec3::new(x1, y0, z1),
            Vec3::new(x1, y1, z1),
        ],
        BlockFace::North => [
            Vec3::new(x1, y1, z0),
            Vec3::new(x1, y0, z0),
            Vec3::new(x0, y0, z0),
            Vec3::new(x0, y1, z0),
        ],
        BlockFace::East => [
            Vec3::new(x1, y1, z1),
            Vec3::new(x1, y0, z1),
            Vec3::new(x1, y0, z0),
            Vec3::new(x1, y1, z0),
        ],
        BlockFace::West => [
            Vec3::new(x0, y1, z0),
            Vec3::new(x0, y0, z0),
            Vec3::new(x0, y0, z1),
            Vec3::new(x0, y1, z1),
        ],
    };

    let uvs = sub_tile_uv(tile_uv, px_uv);
    append_world_shaded_quad(corners, uvs, transform, tint, vertices, indices);
}

/// Builds and appends ONLY the birch wood border and leather/map backdrop of an item frame
/// (`BlockAtlas`, exact 22 quads / `88` vertices / `132` indices from vanilla `item_frame.json`
/// or `item_frame_map.json` when `state.item_id == ITEM_ID_FILLED_MAP`).
pub fn build_item_frame_border_mesh(
    hanging_block_pos: [f32; 3],
    state: &ItemFrameState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let frame_mat = item_frame_world_transform(hanging_block_pos, state.facing);
    let is_map = state.item_id == ITEM_ID_FILLED_MAP;

    vertices.reserve(ITEM_FRAME_BORDER_VERTEX_COUNT);
    indices.reserve(ITEM_FRAME_BORDER_INDEX_COUNT);

    if is_map {
        // Exact vanilla 1.8.9 `assets/minecraft/models/block/item_frame_map.json`.
        let z_front = 15.001;
        let z_back = 16.0;

        // Element 0: leather/map backdrop [1, 1, 15.001] -> [15, 15, 16]
        for face in [BlockFace::North, BlockFace::South] {
            append_json_element_face(
                [1.0, 1.0, z_front],
                [15.0, 15.0, z_back],
                face,
                state.backdrop_uv,
                [1.0, 1.0, 15.0, 15.0],
                frame_mat,
                state.backdrop_tint,
                vertices,
                indices,
            );
        }

        // Element 1: bottom birch wood bar [0, 0, 15.001] -> [16, 1, 16]
        let bottom_faces = [
            (BlockFace::Down, [0.0, 0.0, 16.0, 1.0]),
            (BlockFace::Up, [0.0, 15.0, 16.0, 16.0]),
            (BlockFace::North, [0.0, 15.0, 16.0, 16.0]),
            (BlockFace::South, [0.0, 15.0, 16.0, 16.0]),
            (BlockFace::West, [15.0, 15.0, 16.0, 16.0]),
            (BlockFace::East, [0.0, 15.0, 1.0, 16.0]),
        ];
        for (face, px_uv) in bottom_faces {
            append_json_element_face(
                [0.0, 0.0, z_front],
                [16.0, 1.0, z_back],
                face,
                state.wood_uv,
                px_uv,
                frame_mat,
                state.frame_tint,
                vertices,
                indices,
            );
        }

        // Element 2: top birch wood bar [0, 15, 15.001] -> [16, 16, 16]
        let top_faces = [
            (BlockFace::Down, [0.0, 0.0, 16.0, 1.0]),
            (BlockFace::Up, [0.0, 15.0, 16.0, 16.0]),
            (BlockFace::North, [0.0, 0.0, 16.0, 1.0]),
            (BlockFace::South, [0.0, 0.0, 16.0, 1.0]),
            (BlockFace::West, [15.0, 0.0, 16.0, 1.0]),
            (BlockFace::East, [0.0, 0.0, 1.0, 1.0]),
        ];
        for (face, px_uv) in top_faces {
            append_json_element_face(
                [0.0, 15.0, z_front],
                [16.0, 16.0, z_back],
                face,
                state.wood_uv,
                px_uv,
                frame_mat,
                state.frame_tint,
                vertices,
                indices,
            );
        }

        // Element 3: west birch wood bar [0, 1, 15.001] -> [1, 15, 16]
        let west_faces = [
            (BlockFace::North, [15.0, 1.0, 16.0, 15.0]),
            (BlockFace::South, [0.0, 1.0, 1.0, 15.0]),
            (BlockFace::West, [15.0, 1.0, 16.0, 15.0]),
            (BlockFace::East, [0.0, 1.0, 1.0, 15.0]),
        ];
        for (face, px_uv) in west_faces {
            append_json_element_face(
                [0.0, 1.0, z_front],
                [1.0, 15.0, z_back],
                face,
                state.wood_uv,
                px_uv,
                frame_mat,
                state.frame_tint,
                vertices,
                indices,
            );
        }

        // Element 4: east birch wood bar [15, 1, 15.001] -> [16, 15, 16]
        let east_faces = [
            (BlockFace::North, [0.0, 1.0, 1.0, 15.0]),
            (BlockFace::South, [15.0, 1.0, 16.0, 15.0]),
            (BlockFace::West, [15.0, 1.0, 16.0, 15.0]),
            (BlockFace::East, [0.0, 1.0, 1.0, 15.0]),
        ];
        for (face, px_uv) in east_faces {
            append_json_element_face(
                [15.0, 1.0, z_front],
                [16.0, 15.0, z_back],
                face,
                state.wood_uv,
                px_uv,
                frame_mat,
                state.frame_tint,
                vertices,
                indices,
            );
        }
    } else {
        // Exact vanilla 1.8.9 `assets/minecraft/models/block/item_frame.json`.
        // Element 0: leather backdrop [3, 3, 15.5] -> [13, 13, 16]
        for face in [BlockFace::North, BlockFace::South] {
            append_json_element_face(
                [3.0, 3.0, 15.5],
                [13.0, 13.0, 16.0],
                face,
                state.backdrop_uv,
                [3.0, 3.0, 13.0, 13.0],
                frame_mat,
                state.backdrop_tint,
                vertices,
                indices,
            );
        }

        // Element 1: bottom birch wood bar [2, 2, 15] -> [14, 3, 16]
        let bottom_faces = [
            (BlockFace::Down, [2.0, 0.0, 14.0, 1.0]),
            (BlockFace::Up, [2.0, 15.0, 14.0, 16.0]),
            (BlockFace::North, [2.0, 13.0, 14.0, 14.0]),
            (BlockFace::South, [2.0, 13.0, 14.0, 14.0]),
            (BlockFace::West, [15.0, 13.0, 16.0, 14.0]),
            (BlockFace::East, [0.0, 13.0, 1.0, 14.0]),
        ];
        for (face, px_uv) in bottom_faces {
            append_json_element_face(
                [2.0, 2.0, 15.0],
                [14.0, 3.0, 16.0],
                face,
                state.wood_uv,
                px_uv,
                frame_mat,
                state.frame_tint,
                vertices,
                indices,
            );
        }

        // Element 2: top birch wood bar [2, 13, 15] -> [14, 14, 16]
        let top_faces = [
            (BlockFace::Down, [2.0, 0.0, 14.0, 1.0]),
            (BlockFace::Up, [2.0, 15.0, 14.0, 16.0]),
            (BlockFace::North, [2.0, 2.0, 14.0, 3.0]),
            (BlockFace::South, [2.0, 2.0, 14.0, 3.0]),
            (BlockFace::West, [15.0, 2.0, 16.0, 3.0]),
            (BlockFace::East, [0.0, 2.0, 1.0, 3.0]),
        ];
        for (face, px_uv) in top_faces {
            append_json_element_face(
                [2.0, 13.0, 15.0],
                [14.0, 14.0, 16.0],
                face,
                state.wood_uv,
                px_uv,
                frame_mat,
                state.frame_tint,
                vertices,
                indices,
            );
        }

        // Element 3: west birch wood bar [2, 3, 15] -> [3, 13, 16]
        let west_faces = [
            (BlockFace::North, [13.0, 3.0, 14.0, 13.0]),
            (BlockFace::South, [2.0, 3.0, 3.0, 13.0]),
            (BlockFace::West, [15.0, 3.0, 16.0, 13.0]),
            (BlockFace::East, [0.0, 3.0, 1.0, 13.0]),
        ];
        for (face, px_uv) in west_faces {
            append_json_element_face(
                [2.0, 3.0, 15.0],
                [3.0, 13.0, 16.0],
                face,
                state.wood_uv,
                px_uv,
                frame_mat,
                state.frame_tint,
                vertices,
                indices,
            );
        }

        // Element 4: east birch wood bar [13, 3, 15] -> [14, 13, 16]
        let east_faces = [
            (BlockFace::North, [2.0, 3.0, 3.0, 13.0]),
            (BlockFace::South, [13.0, 3.0, 14.0, 13.0]),
            (BlockFace::West, [15.0, 3.0, 16.0, 13.0]),
            (BlockFace::East, [0.0, 3.0, 1.0, 13.0]),
        ];
        for (face, px_uv) in east_faces {
            append_json_element_face(
                [13.0, 3.0, 15.0],
                [14.0, 13.0, 16.0],
                face,
                state.wood_uv,
                px_uv,
                frame_mat,
                state.frame_tint,
                vertices,
                indices,
            );
        }
    }
}

/// Builds a reusable local-space [`crate::held_item_3d::CachedExtrudedSpriteMesh`] for the birch
/// wood border (layer 0, `80` verts) and leather/map backdrop (layer 1, `8` verts) of an item
/// frame (`item_frame.json` when `!is_map`, `item_frame_map.json` when `is_map`).
///
/// Uploaded ONCE per resource reload to `extruded_item.wgsl` (`BlockAtlas`), allowing 40+ lobby
/// item frames to render in ONE single instanced draw call (`96 bytes/frame` instead of copying
/// `4,752 bytes` of CPU vertices per frame — 49.5× less bandwidth, 100% 1:1 identical!).
#[must_use]
pub fn build_item_frame_border_local_mesh(
    is_map: bool,
    wood_uv: [f32; 4],
    backdrop_uv: [f32; 4],
) -> crate::held_item_3d::CachedExtrudedSpriteMesh {
    let mut verts = Vec::with_capacity(ITEM_FRAME_BORDER_VERTEX_COUNT);
    let mut indices = Vec::with_capacity(ITEM_FRAME_BORDER_INDEX_COUNT);
    let frame_mat = Mat4::IDENTITY;

    if is_map {
        let z_front = 15.001;
        let z_back = 16.0;
        let bottom_faces = [
            (BlockFace::Down, [0.0, 0.0, 16.0, 1.0]),
            (BlockFace::Up, [0.0, 15.0, 16.0, 16.0]),
            (BlockFace::North, [0.0, 15.0, 16.0, 16.0]),
            (BlockFace::South, [0.0, 15.0, 16.0, 16.0]),
            (BlockFace::West, [15.0, 15.0, 16.0, 16.0]),
            (BlockFace::East, [0.0, 15.0, 1.0, 16.0]),
        ];
        for (face, px_uv) in bottom_faces {
            append_json_element_face(
                [0.0, 0.0, z_front],
                [16.0, 1.0, z_back],
                face,
                wood_uv,
                px_uv,
                frame_mat,
                DEFAULT_COLOR,
                &mut verts,
                &mut indices,
            );
        }
        let top_faces = [
            (BlockFace::Down, [0.0, 0.0, 16.0, 1.0]),
            (BlockFace::Up, [0.0, 15.0, 16.0, 16.0]),
            (BlockFace::North, [0.0, 0.0, 16.0, 1.0]),
            (BlockFace::South, [0.0, 0.0, 16.0, 1.0]),
            (BlockFace::West, [15.0, 0.0, 16.0, 1.0]),
            (BlockFace::East, [0.0, 0.0, 1.0, 1.0]),
        ];
        for (face, px_uv) in top_faces {
            append_json_element_face(
                [0.0, 15.0, z_front],
                [16.0, 16.0, z_back],
                face,
                wood_uv,
                px_uv,
                frame_mat,
                DEFAULT_COLOR,
                &mut verts,
                &mut indices,
            );
        }
        let west_faces = [
            (BlockFace::North, [15.0, 1.0, 16.0, 15.0]),
            (BlockFace::South, [0.0, 1.0, 1.0, 15.0]),
            (BlockFace::West, [15.0, 1.0, 16.0, 15.0]),
            (BlockFace::East, [0.0, 1.0, 1.0, 15.0]),
        ];
        for (face, px_uv) in west_faces {
            append_json_element_face(
                [0.0, 1.0, z_front],
                [1.0, 15.0, z_back],
                face,
                wood_uv,
                px_uv,
                frame_mat,
                DEFAULT_COLOR,
                &mut verts,
                &mut indices,
            );
        }
        let east_faces = [
            (BlockFace::North, [0.0, 1.0, 1.0, 15.0]),
            (BlockFace::South, [15.0, 1.0, 16.0, 15.0]),
            (BlockFace::West, [15.0, 1.0, 16.0, 15.0]),
            (BlockFace::East, [0.0, 1.0, 1.0, 15.0]),
        ];
        for (face, px_uv) in east_faces {
            append_json_element_face(
                [15.0, 1.0, z_front],
                [16.0, 15.0, z_back],
                face,
                wood_uv,
                px_uv,
                frame_mat,
                DEFAULT_COLOR,
                &mut verts,
                &mut indices,
            );
        }
        let layer0_vert_count = verts.len();
        for face in [BlockFace::North, BlockFace::South] {
            append_json_element_face(
                [1.0, 1.0, z_front],
                [15.0, 15.0, z_back],
                face,
                backdrop_uv,
                [1.0, 1.0, 15.0, 15.0],
                frame_mat,
                DEFAULT_COLOR,
                &mut verts,
                &mut indices,
            );
        }
        crate::held_item_3d::CachedExtrudedSpriteMesh {
            verts,
            indices,
            layer0_vert_count,
        }
    } else {
        let bottom_faces = [
            (BlockFace::Down, [2.0, 0.0, 14.0, 1.0]),
            (BlockFace::Up, [2.0, 15.0, 14.0, 16.0]),
            (BlockFace::North, [2.0, 13.0, 14.0, 14.0]),
            (BlockFace::South, [2.0, 13.0, 14.0, 14.0]),
            (BlockFace::West, [15.0, 13.0, 16.0, 14.0]),
            (BlockFace::East, [0.0, 13.0, 1.0, 14.0]),
        ];
        for (face, px_uv) in bottom_faces {
            append_json_element_face(
                [2.0, 2.0, 15.0],
                [14.0, 3.0, 16.0],
                face,
                wood_uv,
                px_uv,
                frame_mat,
                DEFAULT_COLOR,
                &mut verts,
                &mut indices,
            );
        }
        let top_faces = [
            (BlockFace::Down, [2.0, 0.0, 14.0, 1.0]),
            (BlockFace::Up, [2.0, 15.0, 14.0, 16.0]),
            (BlockFace::North, [2.0, 2.0, 14.0, 3.0]),
            (BlockFace::South, [2.0, 2.0, 14.0, 3.0]),
            (BlockFace::West, [15.0, 2.0, 16.0, 3.0]),
            (BlockFace::East, [0.0, 2.0, 1.0, 3.0]),
        ];
        for (face, px_uv) in top_faces {
            append_json_element_face(
                [2.0, 13.0, 15.0],
                [14.0, 14.0, 16.0],
                face,
                wood_uv,
                px_uv,
                frame_mat,
                DEFAULT_COLOR,
                &mut verts,
                &mut indices,
            );
        }
        let west_faces = [
            (BlockFace::North, [13.0, 3.0, 14.0, 13.0]),
            (BlockFace::South, [2.0, 3.0, 3.0, 13.0]),
            (BlockFace::West, [15.0, 3.0, 16.0, 13.0]),
            (BlockFace::East, [0.0, 3.0, 1.0, 13.0]),
        ];
        for (face, px_uv) in west_faces {
            append_json_element_face(
                [2.0, 3.0, 15.0],
                [3.0, 13.0, 16.0],
                face,
                wood_uv,
                px_uv,
                frame_mat,
                DEFAULT_COLOR,
                &mut verts,
                &mut indices,
            );
        }
        let east_faces = [
            (BlockFace::North, [2.0, 3.0, 3.0, 13.0]),
            (BlockFace::South, [13.0, 3.0, 14.0, 13.0]),
            (BlockFace::West, [15.0, 3.0, 16.0, 13.0]),
            (BlockFace::East, [0.0, 3.0, 1.0, 13.0]),
        ];
        for (face, px_uv) in east_faces {
            append_json_element_face(
                [13.0, 3.0, 15.0],
                [14.0, 13.0, 16.0],
                face,
                wood_uv,
                px_uv,
                frame_mat,
                DEFAULT_COLOR,
                &mut verts,
                &mut indices,
            );
        }
        let layer0_vert_count = verts.len();
        for face in [BlockFace::North, BlockFace::South] {
            append_json_element_face(
                [3.0, 3.0, 15.5],
                [13.0, 13.0, 16.0],
                face,
                backdrop_uv,
                [3.0, 3.0, 13.0, 13.0],
                frame_mat,
                DEFAULT_COLOR,
                &mut verts,
                &mut indices,
            );
        }
        crate::held_item_3d::CachedExtrudedSpriteMesh {
            verts,
            indices,
            layer0_vert_count,
        }
    }
}

/// Exact world transform for a flat 2D sprite mounted inside an `EntityItemFrame` (matching
/// `build_item_frame_mounted_item_mesh` 1:1 for zero-CPU GPU instancing via `GpuExtrudedItemInstance`).
#[inline]
pub fn item_frame_flat_item_transform(
    hanging_block_pos: [f32; 3],
    facing: HangingFacing,
    rotation: u8,
) -> Mat4 {
    let frame_mat = item_frame_world_transform(hanging_block_pos, facing);
    let rot_z_rad = item_frame_rotation_deg(rotation, false).to_radians();
    frame_mat
        * Mat4::from_translation(Vec3::new(0.0, 0.0, ITEM_FRAME_MOUNT_Z_OFFSET))
        * crate::box_mesh::fast_rot_z(rot_z_rad)
        * Mat4::from_scale(Vec3::new(
            -ITEM_FRAME_FLAT_SCALE,
            ITEM_FRAME_FLAT_SCALE,
            -ITEM_FRAME_FLAT_SCALE,
        ))
}

/// Builds and appends ONLY the mounted item inside an item frame (`RenderItemFrame.renderItem`),
/// rotated by `item_frame_rotation_deg(state.rotation, is_map)` around the wall normal.
///
/// Returns `None` if `state.item_id <= 0`. For `ITEM_ID_FILLED_MAP` emits a single outward-facing
/// `1×1` quad matching `RenderItemFrame.java:94-101` + `MapItemRenderer.java:91-96`.
pub fn build_item_frame_mounted_item_mesh(
    hanging_block_pos: [f32; 3],
    state: &ItemFrameState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> Option<HeldItemTextureKind> {
    if state.item_id <= 0 {
        return None;
    }

    let is_map = state.item_id == ITEM_ID_FILLED_MAP;
    let frame_mat = item_frame_world_transform(hanging_block_pos, state.facing);
    let rot_z_rad = item_frame_rotation_deg(state.rotation, is_map).to_radians();

    // RenderItemFrame.doRender line 67 + renderItem line 91:
    // T(0, 0, 0.4375) * Rz(rotation_deg).
    let mount_mat = frame_mat
        * Mat4::from_translation(Vec3::new(0.0, 0.0, ITEM_FRAME_MOUNT_Z_OFFSET))
        * crate::box_mesh::fast_rot_z(rot_z_rad);

    if is_map {
        // Exact vanilla `RenderItemFrame.java:94-101` + `MapItemRenderer.java:91-96`:
        // single flat 1×1 quad at local z = -1.01 / 128.0 in front of `ITEM_FRAME_MOUNT_Z_OFFSET`
        // (`Rz(180°)` maps canvas (0,0) -> (+0.5,+0.5) top-left and (128,128) -> (-0.5,-0.5) bottom-right,
        // with outward normal along local -Z == world `facing.normal()`).
        let z = -1.01 / 128.0;
        let [u0, v0, u1, v1] = state.item_uv;
        append_quad(
            [
                Vec3::new(0.5, 0.5, z),
                Vec3::new(0.5, -0.5, z),
                Vec3::new(-0.5, -0.5, z),
                Vec3::new(-0.5, 0.5, z),
            ],
            [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
            mount_mat,
            state.item_tint,
            vertices,
            indices,
        );
        Some(HeldItemTextureKind::ItemAtlas)
    } else if is_block_item(state.item_id) {
        // 3D block: 0.5 (RenderItemFrame) * 0.5 (RenderItem) = 0.25-block scale, using exact
        // multi-box non-cube shapes (stairs, fences, gates, walls, buttons, anvil, cauldron, etc.).
        let block_mat = mount_mat * Mat4::from_scale(Vec3::splat(ITEM_FRAME_BLOCK_SCALE));
        append_held_block_for_item_id(
            state.item_id,
            block_mat,
            &state.block_uvs,
            state.item_tint,
            state.top_face_tint,
            [1.0, 1.0, 1.0],
            vertices,
            indices,
        );
        Some(HeldItemTextureKind::BlockAtlas)
    } else if is_flat_block_item(state.item_id) && !item_uses_item_atlas(state.item_id) {
        let flat_mat = mount_mat
            * Mat4::from_scale(Vec3::new(
                -ITEM_FRAME_FLAT_SCALE,
                ITEM_FRAME_FLAT_SCALE,
                -ITEM_FRAME_FLAT_SCALE,
            ));
        let sprite_uv = if state.block_uvs.north != [0.0, 0.0, 1.0, 1.0] {
            state.block_uvs.north
        } else if state.block_uvs.top != [0.0, 0.0, 1.0, 1.0] {
            state.block_uvs.top
        } else {
            state.item_uv
        };
        let block_tint = state.top_face_tint.unwrap_or(state.item_tint);
        append_extruded_item_prism(flat_mat, sprite_uv, block_tint, vertices, indices);
        Some(HeldItemTextureKind::BlockAtlas)
    } else {
        // Flat item: 0.5 (RenderItemFrame) * 2.0 (preTransform) * 0.5 (RenderItem) = 0.5,
        // rotated 180° around Y so its +Z front sprite faces outward along -Z (world `facing`).
        let flat_mat = mount_mat
            * Mat4::from_scale(Vec3::new(
                -ITEM_FRAME_FLAT_SCALE,
                ITEM_FRAME_FLAT_SCALE,
                -ITEM_FRAME_FLAT_SCALE,
            ));
        append_extruded_item_prism(flat_mat, state.item_uv, state.item_tint, vertices, indices);
        if let Some(ov_uv) = state.overlay_uv {
            let ov_mat = flat_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.004));
            append_extruded_item_prism(ov_mat, ov_uv, state.overlay_tint, vertices, indices);
        }
        Some(HeldItemTextureKind::ItemAtlas)
    }
}

/// Builds and appends a framed 3D `TileEntityItemStackRenderer` item (`54` Chest, `146` Trapped
/// Chest, `130` Ender Chest, `397` Skull, `425` Banner) inside an Item Frame with exact
/// `RenderItemFrame` mount offset and 45° step rotation.
pub fn build_item_frame_builtin_tile_entity_mesh(
    hanging_block_pos: [f32; 3],
    state: &ItemFrameState,
    item_damage: u8,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> Option<BuiltInTileEntity> {
    let te_kind = builtin_tile_entity_for_item(state.item_id)?;
    let frame_mat = item_frame_world_transform(hanging_block_pos, state.facing);
    let rot_z_rad = item_frame_rotation_deg(state.rotation, false).to_radians();
    let mount_mat = frame_mat
        * Mat4::from_translation(Vec3::new(0.0, 0.0, ITEM_FRAME_MOUNT_Z_OFFSET))
        * crate::box_mesh::fast_rot_z(rot_z_rad)
        * Mat4::from_scale(Vec3::splat(ITEM_FRAME_BLOCK_SCALE));

    match te_kind {
        BuiltInTileEntity::Chest
        | BuiltInTileEntity::TrappedChest
        | BuiltInTileEntity::EnderChest => {
            build_held_chest_mesh(mount_mat, vertices, indices);
        }
        BuiltInTileEntity::Skull => {
            build_held_skull_mesh(mount_mat, item_damage, vertices, indices);
        }
        BuiltInTileEntity::Banner => {
            build_held_banner_mesh(mount_mat, state.item_tint, vertices, indices);
        }
    }
    Some(te_kind)
}

/// Builds and appends a complete Minecraft 1.8.9 item frame mesh (birch wood border + leather/map
/// backdrop + optional rotated mounted item) mounted on the wall face at `hanging_block_pos`.
///
/// Returns [`ItemFrameMeshParts`] detailing the exact index ranges for the frame (`BlockAtlas`)
/// and optional mounted item (`BlockAtlas` or `ItemAtlas`).
pub fn build_item_frame_mesh(
    hanging_block_pos: [f32; 3],
    state: &ItemFrameState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> ItemFrameMeshParts {
    let frame_start = indices.len();
    build_item_frame_border_mesh(hanging_block_pos, state, vertices, indices);
    let frame_end = indices.len();

    let item_start = indices.len();
    let mounted_item =
        build_item_frame_mounted_item_mesh(hanging_block_pos, state, vertices, indices)
            .map(|tex_kind| ((item_start, indices.len()), tex_kind));

    ItemFrameMeshParts {
        frame_index_range: (frame_start, frame_end),
        mounted_item,
    }
}

// ============================================================================
// 3. All 26 Vanilla 1.8.9 Paintings (`EntityPainting.EnumArt` + `RenderPainting`)
// ============================================================================

/// Metadata record for one `EntityPainting.EnumArt` variant on the `256×256`
/// `textures/painting/paintings_kristoffer_zetterstrand.png` sheet.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PaintingArtSpec {
    /// Vanilla 1.8.9 motive string sent in `S10PacketSpawnPainting` and NBT `"Motive"`.
    pub title: &'static str,
    /// Width in pixels (`16`, `32`, or `64`).
    pub size_x: u16,
    /// Height in pixels (`16`, `32`, `48`, or `64`).
    pub size_y: u16,
    /// Top-left atlas X offset in pixels (`0..256`).
    pub offset_x: u16,
    /// Top-left atlas Y offset in pixels (`0..256`).
    pub offset_y: u16,
}

/// Complete table of all 26 vanilla Minecraft 1.8.9 paintings (`EntityPainting.EnumArt`,
/// exact declaration order from `Kebab` through `DonkeyKong`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PaintingArt {
    Kebab = 0,
    Aztec = 1,
    Alban = 2,
    Aztec2 = 3,
    Bomb = 4,
    Plant = 5,
    Wasteland = 6,
    Pool = 7,
    Courbet = 8,
    Sea = 9,
    Sunset = 10,
    Creebet = 11,
    Wanderer = 12,
    Graham = 13,
    Match = 14,
    Bust = 15,
    Stage = 16,
    Void = 17,
    SkullAndRoses = 18,
    Wither = 19,
    Fighters = 20,
    Pointer = 21,
    Pigscene = 22,
    BurningSkull = 23,
    Skeleton = 24,
    DonkeyKong = 25,
}

impl PaintingArt {
    /// All 26 vanilla Minecraft 1.8.9 paintings in exact `EntityPainting.EnumArt` declaration order.
    pub const ALL: [Self; PAINTING_ART_COUNT] = [
        Self::Kebab,
        Self::Aztec,
        Self::Alban,
        Self::Aztec2,
        Self::Bomb,
        Self::Plant,
        Self::Wasteland,
        Self::Pool,
        Self::Courbet,
        Self::Sea,
        Self::Sunset,
        Self::Creebet,
        Self::Wanderer,
        Self::Graham,
        Self::Match,
        Self::Bust,
        Self::Stage,
        Self::Void,
        Self::SkullAndRoses,
        Self::Wither,
        Self::Fighters,
        Self::Pointer,
        Self::Pigscene,
        Self::BurningSkull,
        Self::Skeleton,
        Self::DonkeyKong,
    ];

    /// Exact `EntityPainting.EnumArt` table (`title`, `sizeX`, `sizeY`, `offsetX`, `offsetY`)
    /// copied 1-to-1 from decompiled Minecraft 1.8.9 `EntityPainting.java` lines 114-139.
    const SPECS: [PaintingArtSpec; PAINTING_ART_COUNT] = [
        PaintingArtSpec { title: "Kebab", size_x: 16, size_y: 16, offset_x: 0, offset_y: 0 },
        PaintingArtSpec { title: "Aztec", size_x: 16, size_y: 16, offset_x: 16, offset_y: 0 },
        PaintingArtSpec { title: "Alban", size_x: 16, size_y: 16, offset_x: 32, offset_y: 0 },
        PaintingArtSpec { title: "Aztec2", size_x: 16, size_y: 16, offset_x: 48, offset_y: 0 },
        PaintingArtSpec { title: "Bomb", size_x: 16, size_y: 16, offset_x: 64, offset_y: 0 },
        PaintingArtSpec { title: "Plant", size_x: 16, size_y: 16, offset_x: 80, offset_y: 0 },
        PaintingArtSpec { title: "Wasteland", size_x: 16, size_y: 16, offset_x: 96, offset_y: 0 },
        PaintingArtSpec { title: "Pool", size_x: 32, size_y: 16, offset_x: 0, offset_y: 32 },
        PaintingArtSpec { title: "Courbet", size_x: 32, size_y: 16, offset_x: 32, offset_y: 32 },
        PaintingArtSpec { title: "Sea", size_x: 32, size_y: 16, offset_x: 64, offset_y: 32 },
        PaintingArtSpec { title: "Sunset", size_x: 32, size_y: 16, offset_x: 96, offset_y: 32 },
        PaintingArtSpec { title: "Creebet", size_x: 32, size_y: 16, offset_x: 128, offset_y: 32 },
        PaintingArtSpec { title: "Wanderer", size_x: 16, size_y: 32, offset_x: 0, offset_y: 64 },
        PaintingArtSpec { title: "Graham", size_x: 16, size_y: 32, offset_x: 16, offset_y: 64 },
        PaintingArtSpec { title: "Match", size_x: 32, size_y: 32, offset_x: 0, offset_y: 128 },
        PaintingArtSpec { title: "Bust", size_x: 32, size_y: 32, offset_x: 32, offset_y: 128 },
        PaintingArtSpec { title: "Stage", size_x: 32, size_y: 32, offset_x: 64, offset_y: 128 },
        PaintingArtSpec { title: "Void", size_x: 32, size_y: 32, offset_x: 96, offset_y: 128 },
        PaintingArtSpec { title: "SkullAndRoses", size_x: 32, size_y: 32, offset_x: 128, offset_y: 128 },
        PaintingArtSpec { title: "Wither", size_x: 32, size_y: 32, offset_x: 160, offset_y: 128 },
        PaintingArtSpec { title: "Fighters", size_x: 64, size_y: 32, offset_x: 0, offset_y: 96 },
        PaintingArtSpec { title: "Pointer", size_x: 64, size_y: 64, offset_x: 0, offset_y: 192 },
        PaintingArtSpec { title: "Pigscene", size_x: 64, size_y: 64, offset_x: 64, offset_y: 192 },
        PaintingArtSpec { title: "BurningSkull", size_x: 64, size_y: 64, offset_x: 128, offset_y: 192 },
        PaintingArtSpec { title: "Skeleton", size_x: 64, size_y: 48, offset_x: 192, offset_y: 64 },
        PaintingArtSpec { title: "DonkeyKong", size_x: 64, size_y: 48, offset_x: 192, offset_y: 112 },
    ];

    /// Looks up a painting by exact vanilla 1.8.9 `"Motive"` / `S10PacketSpawnPainting` title.
    #[must_use]
    pub fn from_title(title: &str) -> Option<Self> {
        let mut i = 0;
        while i < PAINTING_ART_COUNT {
            if Self::SPECS[i].title == title {
                return Some(Self::ALL[i]);
            }
            i += 1;
        }
        None
    }

    /// Looks up a painting by title, falling back to [`PaintingArt::Kebab`] on unknown motives
    /// (matching `EntityPainting.readEntityFromNBT` lines 70-72).
    #[must_use]
    pub fn from_title_or_default(title: &str) -> Self {
        Self::from_title(title).unwrap_or(Self::Kebab)
    }

    /// Returns the full [`PaintingArtSpec`] for this painting.
    #[inline]
    #[must_use]
    pub const fn spec(self) -> PaintingArtSpec {
        Self::SPECS[self as usize]
    }

    /// Returns the exact vanilla motive title string.
    #[inline]
    #[must_use]
    pub const fn title(self) -> &'static str {
        self.spec().title
    }

    /// Returns the painting width in pixels (`16`, `32`, or `64`).
    #[inline]
    #[must_use]
    pub const fn size_x(self) -> u16 {
        self.spec().size_x
    }

    /// Returns the painting height in pixels (`16`, `32`, `48`, or `64`).
    #[inline]
    #[must_use]
    pub const fn size_y(self) -> u16 {
        self.spec().size_y
    }

    /// Returns the top-left X offset in pixels on `paintings_kristoffer_zetterstrand.png`.
    #[inline]
    #[must_use]
    pub const fn offset_x(self) -> u16 {
        self.spec().offset_x
    }

    /// Returns the top-left Y offset in pixels on `paintings_kristoffer_zetterstrand.png`.
    #[inline]
    #[must_use]
    pub const fn offset_y(self) -> u16 {
        self.spec().offset_y
    }

    /// Returns the painting width in whole blocks (`size_x / 16`: `1`, `2`, or `4`).
    #[inline]
    #[must_use]
    pub const fn blocks_x(self) -> usize {
        (self.size_x() / 16) as usize
    }

    /// Returns the painting height in whole blocks (`size_y / 16`: `1`, `2`, `3`, or `4`).
    #[inline]
    #[must_use]
    pub const fn blocks_y(self) -> usize {
        (self.size_y() / 16) as usize
    }

    /// Returns the normalized `[u0, v0, u1, v1]` front-artwork UV rectangle on the `256×256` atlas.
    #[inline]
    #[must_use]
    pub const fn uv_rect(self) -> [f32; 4] {
        let s = self.spec();
        [
            s.offset_x as f32 / PAINTING_TEX_WIDTH,
            s.offset_y as f32 / PAINTING_TEX_HEIGHT,
            (s.offset_x + s.size_x) as f32 / PAINTING_TEX_WIDTH,
            (s.offset_y + s.size_y) as f32 / PAINTING_TEX_HEIGHT,
        ]
    }

    /// Total number of exterior quads emitted by [`build_painting_mesh`] for this painting:
    /// `2 * blocks_x * blocks_y` (tiled front artwork + tiled wooden back)
    /// `+ 2 * blocks_x` (top + bottom wooden rims)
    /// `+ 2 * blocks_y` (left + right wooden rims).
    #[inline]
    #[must_use]
    pub const fn quad_count(self) -> usize {
        let bx = self.blocks_x();
        let by = self.blocks_y();
        2 * bx * by + 2 * bx + 2 * by
    }

    /// Total number of vertices emitted by [`build_painting_mesh`] (`quad_count() * 4`).
    #[inline]
    #[must_use]
    pub const fn vertex_count(self) -> usize {
        self.quad_count() * 4
    }

    /// Total number of triangle indices emitted by [`build_painting_mesh`] (`quad_count() * 6`).
    #[inline]
    #[must_use]
    pub const fn index_count(self) -> usize {
        self.quad_count() * 6
    }
}

/// Computes the exact world-space entity center `(posX, posY, posZ)` of a painting from its
/// anchor block coordinate `hanging_block_pos` (`EntityHanging.updateBoundingBox` lines 41-58).
#[cfg(test)]
#[must_use]
fn painting_center_pos(
    hanging_block_pos: [f32; 3],
    facing: HangingFacing,
    art: PaintingArt,
) -> [f32; 3] {
    let mut x = hanging_block_pos[0] + 0.5;
    let mut y = hanging_block_pos[1] + 0.5;
    let mut z = hanging_block_pos[2] + 0.5;

    let normal = facing.normal();
    x -= normal[0] * PAINTING_WALL_OFFSET;
    z -= normal[2] * PAINTING_WALL_OFFSET;

    let offset_w = if art.size_x() % 32 == 0 { 0.5 } else { 0.0 };
    let offset_h = if art.size_y() % 32 == 0 { 0.5 } else { 0.0 };
    y += offset_h;

    let ccw_normal = facing.rotate_y_ccw().normal();
    x += offset_w * ccw_normal[0];
    z += offset_w * ccw_normal[2];

    [x, y, z]
}

/// Builds and appends a Minecraft 1.8.9 painting mesh (`RenderPainting.doRender` + `renderPainting`)
/// anchored at `hanging_block_pos` (integer block coordinate from `S10PacketSpawnPainting` / NBT),
/// automatically applying the exact `EntityHanging.updateBoundingBox` wall and multi-block center offsets.
///
/// Emits `art.vertex_count()` vertices and `art.index_count()` CCW triangle indices mapped to
/// `textures/painting/paintings_kristoffer_zetterstrand.png` (`256×256`), including the tiled
/// front artwork and the wooden plank back + top/bottom/side frame edges.
#[cfg(test)]
pub(crate) fn build_painting_mesh(
    hanging_block_pos: [f32; 3],
    facing: HangingFacing,
    art: PaintingArt,
    tint: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let center = painting_center_pos(hanging_block_pos, facing, art);
    build_painting_mesh_at_center(center, facing, art, tint, vertices, indices);
}

/// Builds and appends a Minecraft 1.8.9 painting mesh centered directly at `center_pos`
/// (exact `EntityPainting.posX/posY/posZ` as passed to `RenderPainting.doRender`).
pub fn build_painting_mesh_at_center(
    center_pos: [f32; 3],
    facing: HangingFacing,
    art: PaintingArt,
    tint: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let spec = art.spec();
    let size_x = spec.size_x as f32;
    let size_y = spec.size_y as f32;
    let offset_x = spec.offset_x as f32;
    let offset_y = spec.offset_y as f32;

    let tiles_x = art.blocks_x();
    let tiles_y = art.blocks_y();

    // RenderPainting.doRender lines 23-29:
    // T(pos) * Ry(180° - rotationYaw) * S(1/16).
    let transform = Mat4::from_translation(Vec3::from(center_pos))
        * crate::box_mesh::fast_rot_y((180.0 - facing.rotation_yaw_deg()).to_radians())
        * Mat4::from_scale(Vec3::splat(MODEL_SCALE));

    let x_origin = -size_x * 0.5;
    let y_origin = -size_y * 0.5;
    let half_z = 0.5_f32; // 0.5 pixels -> total thickness = 1 pixel = 1/16 block.

    // Exact wooden back & edge UV constants from RenderPainting.java lines 44-55
    // (wood plank tile sits at pixels [192..208, 0..16] on the 256×256 sheet).
    const BACK_U0: f32 = 192.0 / 256.0; // 0.75
    const BACK_U1: f32 = 208.0 / 256.0; // 0.8125
    const BACK_V0: f32 = 0.0;
    const BACK_V1: f32 = 16.0 / 256.0; // 0.0625

    const TOP_BOT_U0: f32 = 192.0 / 256.0; // 0.75
    const TOP_BOT_U1: f32 = 208.0 / 256.0; // 0.8125
    const TOP_BOT_V: f32 = 0.5 / 256.0; // 0.001953125

    const SIDE_U: f32 = 192.5 / 256.0; // 0.751953125
    const SIDE_V0: f32 = 0.0;
    const SIDE_V1: f32 = 16.0 / 256.0; // 0.0625

    vertices.reserve(art.vertex_count());
    indices.reserve(art.index_count());

    for tx in 0..tiles_x {
        for ty in 0..tiles_y {
            let x_hi = x_origin + ((tx + 1) * 16) as f32;
            let x_lo = x_origin + (tx * 16) as f32;
            let y_hi = y_origin + ((ty + 1) * 16) as f32;
            let y_lo = y_origin + (ty * 16) as f32;

            // Exact RenderPainting.java lines 64-67 front artwork UVs.
            let u_right = (offset_x + size_x - (tx * 16) as f32) / PAINTING_TEX_WIDTH;
            let u_left = (offset_x + size_x - ((tx + 1) * 16) as f32) / PAINTING_TEX_WIDTH;
            let v_bot = (offset_y + size_y - (ty * 16) as f32) / PAINTING_TEX_HEIGHT;
            let v_top = (offset_y + size_y - ((ty + 1) * 16) as f32) / PAINTING_TEX_HEIGHT;

            // Front artwork face (-Z in local space -> world `facing`), full tint color.
            append_quad(
                [
                    Vec3::new(x_hi, y_lo, -half_z),
                    Vec3::new(x_lo, y_lo, -half_z),
                    Vec3::new(x_lo, y_hi, -half_z),
                    Vec3::new(x_hi, y_hi, -half_z),
                ],
                [
                    [u_left, v_bot],
                    [u_right, v_bot],
                    [u_right, v_top],
                    [u_left, v_top],
                ],
                transform,
                tint,
                vertices,
                indices,
            );

            // Wooden back face (+Z in local space -> against wall), tiled 16×16 per block.
            append_world_shaded_quad(
                [
                    Vec3::new(x_hi, y_hi, half_z),
                    Vec3::new(x_lo, y_hi, half_z),
                    Vec3::new(x_lo, y_lo, half_z),
                    Vec3::new(x_hi, y_lo, half_z),
                ],
                [
                    [BACK_U0, BACK_V0],
                    [BACK_U1, BACK_V0],
                    [BACK_U1, BACK_V1],
                    [BACK_U0, BACK_V1],
                ],
                transform,
                tint,
                vertices,
                indices,
            );

            // Exterior top wooden rim (+Y).
            if ty + 1 == tiles_y {
                append_world_shaded_quad(
                    [
                        Vec3::new(x_hi, y_hi, -half_z),
                        Vec3::new(x_lo, y_hi, -half_z),
                        Vec3::new(x_lo, y_hi, half_z),
                        Vec3::new(x_hi, y_hi, half_z),
                    ],
                    [
                        [TOP_BOT_U0, TOP_BOT_V],
                        [TOP_BOT_U1, TOP_BOT_V],
                        [TOP_BOT_U1, TOP_BOT_V],
                        [TOP_BOT_U0, TOP_BOT_V],
                    ],
                    transform,
                    tint,
                    vertices,
                    indices,
                );
            }

            // Exterior bottom wooden rim (-Y).
            if ty == 0 {
                append_world_shaded_quad(
                    [
                        Vec3::new(x_hi, y_lo, half_z),
                        Vec3::new(x_lo, y_lo, half_z),
                        Vec3::new(x_lo, y_lo, -half_z),
                        Vec3::new(x_hi, y_lo, -half_z),
                    ],
                    [
                        [TOP_BOT_U0, TOP_BOT_V],
                        [TOP_BOT_U1, TOP_BOT_V],
                        [TOP_BOT_U1, TOP_BOT_V],
                        [TOP_BOT_U0, TOP_BOT_V],
                    ],
                    transform,
                    tint,
                    vertices,
                    indices,
                );
            }

            // Exterior +X wooden side rim.
            if tx + 1 == tiles_x {
                append_world_shaded_quad(
                    [
                        Vec3::new(x_hi, y_hi, half_z),
                        Vec3::new(x_hi, y_lo, half_z),
                        Vec3::new(x_hi, y_lo, -half_z),
                        Vec3::new(x_hi, y_hi, -half_z),
                    ],
                    [
                        [SIDE_U, SIDE_V0],
                        [SIDE_U, SIDE_V1],
                        [SIDE_U, SIDE_V1],
                        [SIDE_U, SIDE_V0],
                    ],
                    transform,
                    tint,
                    vertices,
                    indices,
                );
            }

            // Exterior -X wooden side rim.
            if tx == 0 {
                append_world_shaded_quad(
                    [
                        Vec3::new(x_lo, y_hi, -half_z),
                        Vec3::new(x_lo, y_lo, -half_z),
                        Vec3::new(x_lo, y_lo, half_z),
                        Vec3::new(x_lo, y_hi, half_z),
                    ],
                    [
                        [SIDE_U, SIDE_V0],
                        [SIDE_U, SIDE_V1],
                        [SIDE_U, SIDE_V1],
                        [SIDE_U, SIDE_V0],
                    ],
                    transform,
                    tint,
                    vertices,
                    indices,
                );
            }
        }
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::box_mesh::{BOX_INDEX_COUNT, BOX_VERTEX_COUNT};
    use crate::held_item_3d::{HELD_ITEM_INDEX_COUNT, HELD_ITEM_VERTEX_COUNT};
    use std::collections::HashSet;

    fn assert_valid_mesh(label: &str, verts: &[EntityVertex], idxs: &[u32]) {
        assert!(!verts.is_empty(), "{label}: empty vertices");
        assert!(!idxs.is_empty(), "{label}: empty indices");
        assert_eq!(verts.len() % 4, 0, "{label}: vertices not multiple of 4");
        assert_eq!(idxs.len() % 6, 0, "{label}: indices not multiple of 6");
        for &idx in idxs {
            assert!(
                (idx as usize) < verts.len(),
                "{label}: index {idx} out of bounds ({})",
                verts.len()
            );
        }
        for (i, v) in verts.iter().enumerate() {
            assert!(v.pos.iter().all(|c| c.is_finite()), "{label}[{i}] non-finite pos");
            assert!(v.uv.iter().all(|c| c.is_finite()), "{label}[{i}] non-finite uv");
            assert!(v.normal.iter().all(|c| c.is_finite()), "{label}[{i}] non-finite normal");
            assert!(v.color.iter().all(|c| c.is_finite()), "{label}[{i}] non-finite color");
            assert!(
                (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                "{label}[{i}] UV out of [0,1]: {:?}",
                v.uv
            );
            let n_len = Vec3::from(v.normal).length();
            assert!(
                (n_len - 1.0).abs() < 1e-4,
                "{label}[{i}] normal not unit length: {n_len}"
            );
        }
    }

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
    fn dropped_item_model_count_matches_exact_vanilla_thresholds() {
        assert_eq!(dropped_item_model_count(0), 1);
        assert_eq!(dropped_item_model_count(1), 1);
        for s in 2..=16 {
            assert_eq!(dropped_item_model_count(s), 2, "stack_size={s}");
        }
        for s in 17..=32 {
            assert_eq!(dropped_item_model_count(s), 3, "stack_size={s}");
        }
        for s in 33..=48 {
            assert_eq!(dropped_item_model_count(s), 4, "stack_size={s}");
        }
        for s in 49..=64 {
            assert_eq!(dropped_item_model_count(s), 5, "stack_size={s}");
        }
    }

    #[test]
    fn dropped_item_bobbing_rotation_and_java_random_187_offsets_are_exact() {
        // Bobbing formula: sin((age + partial_ticks) / 10.0 + hover_start) * 0.1 + 0.1
        assert!((dropped_item_bob_offset(0.0, 0.0, 0.0) - 0.1).abs() < 1e-6);
        let peak_age = 10.0 * (PI * 0.5);
        assert!((dropped_item_bob_offset(peak_age, 0.0, 0.0) - 0.2).abs() < 1e-6);
        let trough_age = 10.0 * (PI * 1.5);
        assert!(dropped_item_bob_offset(trough_age, 0.0, 0.0).abs() < 1e-6);

        // Rotation formula: ((age + partial_ticks) / 20.0 + hover_start) * (180 / PI)
        let rot = dropped_item_rotation_deg(20.0, 0.0, 0.0);
        assert!((rot - (180.0 / PI)).abs() < 1e-5);
        let half_turn = dropped_item_rotation_deg(20.0 * PI, 0.0, 0.0);
        assert!((half_turn - 180.0).abs() < 1e-4);

        // Java Random(187L) exact deterministic micro-offsets for 3D block clusters.
        let offsets = dropped_item_cluster_offsets(5, true);
        assert_eq!(offsets.len(), 5);
        assert_eq!(offsets[0], [0.0, 0.0, 0.0]);
        for &o in &offsets[1..] {
            for c in o {
                assert!(
                    (-DROPPED_ITEM_BLOCK_SPREAD..=DROPPED_ITEM_BLOCK_SPREAD).contains(&c),
                    "cluster offset {c} out of [-0.15, +0.15]"
                );
            }
            assert!(Vec3::from(o).length() > 1e-3, "non-zero spread expected");
        }
        // Determinism check: identical seed always produces identical cluster.
        assert_eq!(offsets, dropped_item_cluster_offsets(5, true));
        // Verify exact first float from java.util.Random(187L):
        // seed0 = (187 ^ 0x5DEECE66D) & mask
        // seed1 = (seed0 * 0x5DEECE66D + 0xB) & mask
        let seed0 = (187u64 ^ 0x5DEE_CE66_D) & ((1u64 << 48) - 1);
        let seed1 = (seed0.wrapping_mul(0x5DEE_CE66_D).wrapping_add(0xB)) & ((1u64 << 48) - 1);
        let expected_f0 = ((seed1 >> 24) as u32 as f32) / ((1u32 << 24) as f32);
        let expected_ox = (expected_f0 * 2.0 - 1.0) * 0.15;
        assert!((offsets[1][0] - expected_ox).abs() < 1e-7);

        // Flat item cluster offsets: symmetric Z layers spaced by 0.046875.
        let flat_offsets = dropped_item_cluster_offsets(4, false);
        assert_eq!(flat_offsets.len(), 4);
        assert!((flat_offsets[0][2] + flat_offsets[3][2]).abs() < 1e-6);
        assert!((flat_offsets[1][2] - flat_offsets[0][2] - 0.046875).abs() < 1e-6);
    }

    #[test]
    fn dropped_item_3d_block_and_flat_item_meshes_match_scale_shading_and_stacking() {
        // Empty / invalid items emit nothing.
        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        let air = DroppedItemState {
            item_id: 0,
            stack_size: 1,
            ..Default::default()
        };
        assert_eq!(build_dropped_item_entity_mesh([0.0; 3], &air, &mut verts, &mut idxs), None);
        assert!(verts.is_empty() && idxs.is_empty());

        // Single 3D block item at age=0, hover_start=0: exact 0.25-block cube centered at y = 0.35 (0.1 bob + 0.25 lift).
        let block_state = DroppedItemState {
            item_id: 2, // grass block
            stack_size: 1,
            age: 0.0,
            partial_ticks: 0.0,
            hover_start: 0.0,
            block_uvs: HeldBlockFaceUvs::top_bottom_side(
                [0.0, 0.0, 0.25, 0.25],
                [0.25, 0.0, 0.5, 0.25],
                [0.5, 0.0, 0.75, 0.25],
            ),
            top_face_tint: Some([0.5, 0.8, 0.3, 1.0]),
            ..Default::default()
        };
        let kind = build_dropped_item_entity_mesh([10.0, 64.0, -5.0], &block_state, &mut verts, &mut idxs);
        assert_eq!(kind, Some(HeldItemTextureKind::BlockAtlas));
        assert_eq!(verts.len(), BOX_VERTEX_COUNT);
        assert_eq!(idxs.len(), BOX_INDEX_COUNT);
        assert_valid_mesh("DroppedBlock1", &verts, &idxs);

        let (bmin, bmax) = mesh_bounds(&verts);
        let size = bmax - bmin;
        assert!((size.x - 0.25).abs() < 1e-5 && (size.y - 0.25).abs() < 1e-5 && (size.z - 0.25).abs() < 1e-5);
        let center_y = (bmin.y + bmax.y) * 0.5;
        assert!((center_y - (64.0 + 0.1 + 0.25)).abs() < 1e-5);

        // Verify unit (1.0) vertex shading factor (no duplicate CPU directional shading; entity.wgsl
        // applies directional normal lighting on the GPU). Top face still receives top_face_tint.
        assert_eq!(verts[0].color, [0.5, 0.8, 0.3, 1.0]); // +Y top
        assert_eq!(verts[4].color, [1.0, 1.0, 1.0, 1.0]); // -Y bottom
        assert_eq!(verts[8].color, [1.0, 1.0, 1.0, 1.0]); // +Z south
        assert_eq!(verts[16].color, [1.0, 1.0, 1.0, 1.0]); // +X east

        // Full 64-stack of blocks emits 5 clustered cubes (5 * 24 = 120 verts, 5 * 36 = 180 idxs).
        let mut stack_v = Vec::new();
        let mut stack_i = Vec::new();
        let block_stack = DroppedItemState {
            stack_size: 64,
            age: 15.5,
            partial_ticks: 0.25,
            hover_start: 1.2,
            ..block_state
        };
        assert_eq!(
            build_dropped_item_entity_mesh([0.0, 0.0, 0.0], &block_stack, &mut stack_v, &mut stack_i),
            Some(HeldItemTextureKind::BlockAtlas)
        );
        assert_eq!(stack_v.len(), 5 * BOX_VERTEX_COUNT);
        assert_eq!(stack_i.len(), 5 * BOX_INDEX_COUNT);
        assert_valid_mesh("DroppedBlock64", &stack_v, &stack_i);

        // Flat 2D diamond sword (id 276), stack of 20 -> 3 extruded prisms (ItemAtlas).
        let mut flat_v = Vec::new();
        let mut flat_i = Vec::new();
        let sword_state = DroppedItemState {
            item_id: 276,
            stack_size: 20,
            age: 0.0,
            partial_ticks: 0.0,
            hover_start: 0.0,
            item_uv: [0.125, 0.25, 0.25, 0.375],
            ..Default::default()
        };
        assert_eq!(
            build_dropped_item_entity_mesh([0.0, 10.0, 0.0], &sword_state, &mut flat_v, &mut flat_i),
            Some(HeldItemTextureKind::ItemAtlas)
        );
        assert_eq!(flat_v.len(), 3 * HELD_ITEM_VERTEX_COUNT);
        assert_eq!(flat_i.len(), 3 * HELD_ITEM_INDEX_COUNT);
        assert_valid_mesh("DroppedSword20", &flat_v, &flat_i);
        // Flat item vertices have unit shading factor (no duplicate CPU face darkening).
        assert!(flat_v.iter().all(|v| v.color == DEFAULT_COLOR));

        // Flat/cross block items (torches, flowers, saplings, rails, ladders, cobwebs, panes,
        // vines, lily pads) sample their BlockAtlas tile UV rect instead of [0..1]^2 on ItemAtlas!
        let tile_uv = [0.125, 0.0625, 0.1875, 0.125];
        for flat_block_id in [6_i16, 27, 28, 30, 31, 37, 38, 50, 65, 66, 102, 106, 111] {
            let mut fb_v = Vec::new();
            let mut fb_i = Vec::new();
            let fb_state = DroppedItemState {
                item_id: flat_block_id,
                stack_size: 1,
                block_uvs: HeldBlockFaceUvs::all(tile_uv),
                item_uv: [0.0, 0.0, 1.0, 1.0],
                ..Default::default()
            };
            let fb_kind =
                build_dropped_item_entity_mesh([0.0, 64.0, 0.0], &fb_state, &mut fb_v, &mut fb_i);
            assert_eq!(
                fb_kind,
                Some(HeldItemTextureKind::BlockAtlas),
                "flat block {flat_block_id} must bind BlockAtlas"
            );
            assert_valid_mesh("DroppedFlatBlock", &fb_v, &fb_i);
            for v in &fb_v {
                assert!(
                    v.uv[0] >= tile_uv[0] - 1e-6
                        && v.uv[0] <= tile_uv[2] + 1e-6
                        && v.uv[1] >= tile_uv[1] - 1e-6
                        && v.uv[1] <= tile_uv[3] + 1e-6,
                    "flat block {flat_block_id} UV {:?} escaped tile {:?}",
                    v.uv,
                    tile_uv
                );
                assert_eq!(v.color, DEFAULT_COLOR);
            }
        }
        let (fmin, fmax) = mesh_bounds(&flat_v);
        assert!((fmax.y - fmin.y - 0.5).abs() < 1e-5, "flat dropped item should be 0.5 blocks tall");
        // Verify all UVs stay strictly inside item_uv.
        for v in &flat_v {
            assert!((0.125 - 1e-6..=0.25 + 1e-6).contains(&v.uv[0]));
            assert!((0.25 - 1e-6..=0.375 + 1e-6).contains(&v.uv[1]));
        }
    }

    #[test]
    fn item_frame_all_four_wall_facings_eight_rotations_and_map_variant() {
        let block_pos = [4.0, 65.0, -8.0];

        for facing in HangingFacing::ALL {
            let state = ItemFrameState {
                facing,
                rotation: 0,
                item_id: 276, // diamond sword
                wood_uv: [0.0, 0.0, 0.5, 0.5],
                backdrop_uv: [0.5, 0.0, 1.0, 0.5],
                item_uv: [0.0, 0.5, 0.5, 1.0],
                ..Default::default()
            };
            let mut verts = Vec::new();
            let mut idxs = Vec::new();
            let parts = build_item_frame_mesh(block_pos, &state, &mut verts, &mut idxs);

            assert_eq!(parts.frame_index_range, (0, ITEM_FRAME_BORDER_INDEX_COUNT));
            let ((item_start, item_end), tex_kind) = parts.mounted_item.expect("mounted sword");
            assert_eq!(item_start, ITEM_FRAME_BORDER_INDEX_COUNT);
            assert_eq!(item_end, ITEM_FRAME_BORDER_INDEX_COUNT + HELD_ITEM_INDEX_COUNT);
            assert_eq!(tex_kind, HeldItemTextureKind::ItemAtlas);
            assert_eq!(verts.len(), ITEM_FRAME_BORDER_VERTEX_COUNT + HELD_ITEM_VERTEX_COUNT);
            assert_valid_mesh("ItemFrameSword", &verts, &idxs);

            // First emitted quad of item_frame.json is the front backdrop face (`North` in local space):
            // its world normal must match `facing.normal()`!
            let front_normal = Vec3::from(verts[0].normal);
            let expected_normal = Vec3::from(facing.normal());
            assert!(
                (front_normal - expected_normal).length() < 1e-5,
                "facing {facing:?}: expected front normal {expected_normal:?}, got {front_normal:?}"
            );

            // Frame back must sit flush against the supporting wall face!
            let frame_verts = &verts[..ITEM_FRAME_BORDER_VERTEX_COUNT];
            let (fmin, fmax) = mesh_bounds(frame_verts);
            match facing {
                HangingFacing::South => assert!((fmin.z - block_pos[2]).abs() < 1e-5),
                HangingFacing::North => assert!((fmax.z - (block_pos[2] + 1.0)).abs() < 1e-5),
                HangingFacing::East => assert!((fmin.x - block_pos[0]).abs() < 1e-5),
                HangingFacing::West => assert!((fmax.x - (block_pos[0] + 1.0)).abs() < 1e-5),
            }
        }

        // Verify all 8 rotation steps (0..=7 -> 0°, 45°, ..., 315°) produce distinct orientations
        // for a mounted flat item, and rotation 8 wraps back to 0.
        let mut rotated_corners = Vec::new();
        for rot in 0..=8u8 {
            assert!((item_frame_rotation_deg(rot, false) - ((rot % 8) as f32 * 45.0)).abs() < 1e-6);
            let state = ItemFrameState {
                facing: HangingFacing::North,
                rotation: rot,
                item_id: 276,
                ..Default::default()
            };
            let mut v = Vec::new();
            let mut i = Vec::new();
            build_item_frame_mounted_item_mesh([0.0; 3], &state, &mut v, &mut i);
            rotated_corners.push(Vec3::from(v[8].pos)); // front face corner 0
        }
        // Step 0 and Step 8 match identically.
        assert!((rotated_corners[0] - rotated_corners[8]).length() < 1e-5);
        // Every consecutive step differs significantly.
        for rot in 0..8 {
            assert!(
                (rotated_corners[rot] - rotated_corners[rot + 1]).length() > 0.1,
                "rotation {rot} -> {} should rotate mounted item",
                rot + 1
            );
        }

        // Empty frame emits only the border/backdrop (`mounted_item == None`).
        let mut ev = Vec::new();
        let mut ei = Vec::new();
        let empty_parts = build_item_frame_mesh(block_pos, &ItemFrameState::default(), &mut ev, &mut ei);
        assert!(empty_parts.mounted_item.is_none());
        assert_eq!(ev.len(), ITEM_FRAME_BORDER_VERTEX_COUNT);
        assert_eq!(ei.len(), ITEM_FRAME_BORDER_INDEX_COUNT);

        // Mounted 3D block returns BlockAtlas and produces a 0.25-block cube.
        let mut bv = Vec::new();
        let mut bi = Vec::new();
        let block_frame = ItemFrameState {
            facing: HangingFacing::South,
            rotation: 2,
            item_id: 41, // gold block
            ..Default::default()
        };
        let bparts = build_item_frame_mesh([0.0; 3], &block_frame, &mut bv, &mut bi);
        assert_eq!(bparts.mounted_item.unwrap().1, HeldItemTextureKind::BlockAtlas);
        assert_valid_mesh("ItemFrameBlock", &bv, &bi);

        // Filled map (item_id 358) uses expanded 16×16 `item_frame_map.json` border and 90° rotation steps.
        assert_eq!(item_frame_rotation_deg(0, true), 0.0);
        assert_eq!(item_frame_rotation_deg(1, true), 90.0);
        assert_eq!(item_frame_rotation_deg(2, true), 180.0);
        assert_eq!(item_frame_rotation_deg(3, true), 270.0);
        assert_eq!(item_frame_rotation_deg(4, true), 0.0);

        let mut mv = Vec::new();
        let mut mi = Vec::new();
        let map_frame = ItemFrameState {
            facing: HangingFacing::South,
            rotation: 1,
            item_id: ITEM_ID_FILLED_MAP,
            ..Default::default()
        };
        build_item_frame_border_mesh([0.0; 3], &map_frame, &mut mv, &mut mi);
        assert_valid_mesh("ItemFrameMapBorder", &mv, &mi);
        let (mmin, mmax) = mesh_bounds(&mv);
        assert!((mmax.x - mmin.x - 1.0).abs() < 1e-5 && (mmax.y - mmin.y - 1.0).abs() < 1e-5);
    }

    #[test]
    fn all_26_vanilla_paintings_have_exact_specs_disjoint_uvs_and_valid_3d_meshes() {
        assert_eq!(PaintingArt::ALL.len(), 26);

        // Exact vanilla 1.8.9 `EntityPainting.EnumArt` title order & dimensions.
        let expected: [(&str, u16, u16, u16, u16); 26] = [
            ("Kebab", 16, 16, 0, 0),
            ("Aztec", 16, 16, 16, 0),
            ("Alban", 16, 16, 32, 0),
            ("Aztec2", 16, 16, 48, 0),
            ("Bomb", 16, 16, 64, 0),
            ("Plant", 16, 16, 80, 0),
            ("Wasteland", 16, 16, 96, 0),
            ("Pool", 32, 16, 0, 32),
            ("Courbet", 32, 16, 32, 32),
            ("Sea", 32, 16, 64, 32),
            ("Sunset", 32, 16, 96, 32),
            ("Creebet", 32, 16, 128, 32),
            ("Wanderer", 16, 32, 0, 64),
            ("Graham", 16, 32, 16, 64),
            ("Match", 32, 32, 0, 128),
            ("Bust", 32, 32, 32, 128),
            ("Stage", 32, 32, 64, 128),
            ("Void", 32, 32, 96, 128),
            ("SkullAndRoses", 32, 32, 128, 128),
            ("Wither", 32, 32, 160, 128),
            ("Fighters", 64, 32, 0, 96),
            ("Pointer", 64, 64, 0, 192),
            ("Pigscene", 64, 64, 64, 192),
            ("BurningSkull", 64, 64, 128, 192),
            ("Skeleton", 64, 48, 192, 64),
            ("DonkeyKong", 64, 48, 192, 112),
        ];

        let mut occupied_tiles: HashSet<(u16, u16)> = HashSet::new();
        // Reserve the wooden back tile [192..208, 0..16] -> tile (12, 0).
        occupied_tiles.insert((12, 0));

        for (&art, &(title, sx, sy, ox, oy)) in PaintingArt::ALL.iter().zip(expected.iter()) {
            assert_eq!(art.title(), title);
            assert_eq!(art.size_x(), sx);
            assert_eq!(art.size_y(), sy);
            assert_eq!(art.offset_x(), ox);
            assert_eq!(art.offset_y(), oy);
            assert_eq!(PaintingArt::from_title(title), Some(art));
            assert!(ox + sx <= 256 && oy + sy <= 256, "{title} overflows 256×256 atlas");

            // Check no overlap between any two paintings or the wood back tile.
            for tx in (ox / 16)..((ox + sx) / 16) {
                for ty in (oy / 16)..((oy + sy) / 16) {
                    assert!(
                        occupied_tiles.insert((tx, ty)),
                        "painting {title} overlaps tile ({tx}, {ty})"
                    );
                }
            }

            // Build mesh on every wall facing and verify geometry, bounds, outward normals, and UVs.
            for facing in HangingFacing::ALL {
                let mut verts = Vec::new();
                let mut idxs = Vec::new();
                let anchor = [10.0, 64.0, -4.0];
                build_painting_mesh(anchor, facing, art, DEFAULT_COLOR, &mut verts, &mut idxs);
                assert_eq!(verts.len(), art.vertex_count());
                assert_eq!(idxs.len(), art.index_count());
                assert_valid_mesh(title, &verts, &idxs);

                // Every quad normal must point strictly outward from the painting's center!
                let center = Vec3::from(painting_center_pos(anchor, facing, art));
                for q in verts.chunks_exact(4) {
                    let fc = (Vec3::from(q[0].pos)
                        + Vec3::from(q[1].pos)
                        + Vec3::from(q[2].pos)
                        + Vec3::from(q[3].pos))
                        * 0.25;
                    assert!(
                        Vec3::from(q[0].normal).dot(fc - center) > 0.0,
                        "{title} ({facing:?}): quad normal points inward"
                    );
                }

                // First emitted quad is front artwork tile (0, 0): normal must match `facing`.
                assert!(
                    (Vec3::from(verts[0].normal) - Vec3::from(facing.normal())).length() < 1e-5,
                    "{title} ({facing:?}): front face normal mismatch"
                );

                // Verify physical world dimensions match `(blocks_x, blocks_y, 1/16)`.
                let (bmin, bmax) = mesh_bounds(&verts);
                let dims = bmax - bmin;
                let expected_w = art.blocks_x() as f32;
                let expected_h = art.blocks_y() as f32;
                assert!((dims.y - expected_h).abs() < 1e-4, "{title}: height mismatch");
                match facing {
                    HangingFacing::North | HangingFacing::South => {
                        assert!((dims.x - expected_w).abs() < 1e-4);
                        assert!((dims.z - PAINTING_THICKNESS).abs() < 1e-5);
                    }
                    HangingFacing::East | HangingFacing::West => {
                        assert!((dims.z - expected_w).abs() < 1e-4);
                        assert!((dims.x - PAINTING_THICKNESS).abs() < 1e-5);
                    }
                }
            }
        }

        // Unknown painting title falls back to Kebab (`EntityPainting.readEntityFromNBT`).
        assert_eq!(PaintingArt::from_title("NotARealPainting"), None);
        assert_eq!(PaintingArt::from_title_or_default("NotARealPainting"), PaintingArt::Kebab);

        // Verify DonkeyKong (64×48 at 192,112) front artwork tile UVs span exact [192..256]/256 × [112..160]/256
        // and wooden back face maps strictly to [192..208]/256 × [0..16]/256.
        let mut dk_v = Vec::new();
        let mut dk_i = Vec::new();
        build_painting_mesh(
            [0.0, 64.0, 0.0],
            HangingFacing::South,
            PaintingArt::DonkeyKong,
            DEFAULT_COLOR,
            &mut dk_v,
            &mut dk_i,
        );
        let front_n = Vec3::from(HangingFacing::South.normal());
        let mut fu_min = f32::INFINITY;
        let mut fu_max = f32::NEG_INFINITY;
        let mut fv_min = f32::INFINITY;
        let mut fv_max = f32::NEG_INFINITY;
        let mut front_quad_count = 0usize;
        for q in dk_v.chunks_exact(4) {
            if (Vec3::from(q[0].normal) - front_n).length() < 1e-4 {
                front_quad_count += 1;
                for v in q {
                    fu_min = fu_min.min(v.uv[0]);
                    fu_max = fu_max.max(v.uv[0]);
                    fv_min = fv_min.min(v.uv[1]);
                    fv_max = fv_max.max(v.uv[1]);
                }
            }
        }
        assert_eq!(front_quad_count, 4 * 3);
        let expected_uv = PaintingArt::DonkeyKong.uv_rect();
        assert!((fu_min - expected_uv[0]).abs() < 1e-6);
        assert!((fv_min - expected_uv[1]).abs() < 1e-6);
        assert!((fu_max - expected_uv[2]).abs() < 1e-6);
        assert!((fv_max - expected_uv[3]).abs() < 1e-6);

        // Verify HangingFacing protocol & EnumFacing conversions.
        assert_eq!(HangingFacing::from_horizontal_index(0), HangingFacing::South);
        assert_eq!(HangingFacing::from_horizontal_index(1), HangingFacing::West);
        assert_eq!(HangingFacing::from_horizontal_index(2), HangingFacing::North);
        assert_eq!(HangingFacing::from_horizontal_index(3), HangingFacing::East);
        assert_eq!(HangingFacing::from_horizontal_index(4), HangingFacing::South);
        assert_eq!(HangingFacing::from_enum_facing(2), Some(HangingFacing::North));
        assert_eq!(HangingFacing::from_enum_facing(3), Some(HangingFacing::South));
        assert_eq!(HangingFacing::from_enum_facing(4), Some(HangingFacing::West));
        assert_eq!(HangingFacing::from_enum_facing(5), Some(HangingFacing::East));
        assert_eq!(HangingFacing::from_enum_facing(0), None);
        assert_eq!(HangingFacing::South.horizontal_index(), 0);
    }

    #[test]
    fn batch_appending_preserves_index_offsets_across_all_item_and_hanging_entities() {
        let mut verts = Vec::new();
        let mut idxs = Vec::new();

        build_dropped_item_entity_mesh(
            [1.0, 64.0, 2.0],
            &DroppedItemState {
                item_id: 1,
                stack_size: 32, // 3 copies
                ..Default::default()
            },
            &mut verts,
            &mut idxs,
        );
        let after_drop_v = verts.len();
        let after_drop_i = idxs.len();
        assert_eq!(after_drop_v, 3 * BOX_VERTEX_COUNT);
        assert_eq!(after_drop_i, 3 * BOX_INDEX_COUNT);

        let frame_parts = build_item_frame_mesh(
            [4.0, 65.0, 2.0],
            &ItemFrameState {
                facing: HangingFacing::West,
                rotation: 3,
                item_id: 264, // diamond
                ..Default::default()
            },
            &mut verts,
            &mut idxs,
        );
        assert_eq!(frame_parts.frame_index_range.0, after_drop_i);
        let after_frame_v = verts.len();
        let after_frame_i = idxs.len();

        build_painting_mesh(
            [8.0, 65.0, 2.0],
            HangingFacing::East,
            PaintingArt::DonkeyKong,
            DEFAULT_COLOR,
            &mut verts,
            &mut idxs,
        );
        assert_eq!(verts.len(), after_frame_v + PaintingArt::DonkeyKong.vertex_count());
        assert_eq!(idxs.len(), after_frame_i + PaintingArt::DonkeyKong.index_count());
        assert_eq!(*idxs[after_frame_i..].iter().min().unwrap() as usize, after_frame_v);
        assert_eq!(
            *idxs[after_frame_i..].iter().max().unwrap() as usize,
            verts.len() - 1
        );
        assert_valid_mesh("CombinedBatch", &verts, &idxs);
    }

    #[test]
    fn dropped_flat_item_rgba_and_fallback_extrusion_have_solid_1_16_edges_without_hollow_gaps() {
        // Synthetic 16×16 diagonal diamond-sword sprite with a fully transparent outer border
        // (rows 0..2, 14..16 and cols 0..2, 14..16 are all alpha = 0).
        let mut sword_rgba = vec![0u8; 16 * 16 * 4];
        for i in 2..14 {
            let px = i;
            let py = 15 - i;
            let idx = (py * 16 + px) * 4;
            sword_rgba[idx..idx + 4].copy_from_slice(&[60, 220, 230, 255]);
        }

        let state = DroppedItemState {
            item_id: 276,
            stack_size: 1,
            age: 0.0,
            partial_ticks: 0.0,
            hover_start: 0.0,
            item_uv: [0.0, 0.0, 0.25, 0.25],
            ..Default::default()
        };

        // 1. Alpha-aware `ItemModelGenerator` path via `build_dropped_item_entity_mesh_with_rgba`:
        // 12 diagonal opaque pixels -> 2 faces + 12 UP + 12 DOWN + 12 LEFT + 12 RIGHT = 50 quads.
        let mut rgba_v = Vec::new();
        let mut rgba_i = Vec::new();
        let kind = build_dropped_item_entity_mesh_with_rgba(
            [0.0, 10.0, 0.0],
            &state,
            Some((&sword_rgba, 16, 16)),
            &mut rgba_v,
            &mut rgba_i,
        );
        assert_eq!(kind, Some(HeldItemTextureKind::ItemAtlas));
        assert_eq!(rgba_v.len(), 50 * 4);
        assert_eq!(rgba_i.len(), 50 * 6);
        assert_valid_mesh("DroppedSwordRGBA", &rgba_v, &rgba_i);

        // World Z thickness = (1/16) * DROPPED_ITEM_FLAT_SCALE (0.5) = 0.03125 blocks.
        let (rmin, rmax) = mesh_bounds(&rgba_v);
        assert!((rmax.z - rmin.z - (HELD_ITEM_THICKNESS * DROPPED_ITEM_FLAT_SCALE)).abs() < 1e-5);

        // Every side quad (quads 2..50) must have a non-Z outward normal and span full thickness!
        let side_quad_count = rgba_v.chunks_exact(4).skip(2).filter(|q| {
            let n = Vec3::from(q[0].normal);
            n.z.abs() < 1e-4 && (n.x.abs() > 0.99 || n.y.abs() > 0.99)
        }).count();
        assert_eq!(side_quad_count, 48);

        // 2. Fallback path without RGBA (`build_dropped_item_entity_mesh`):
        // Emits all 66 quads (2 faces + 16*4 pixel-boundary extrusion slices) so interior pixels
        // have solid extruded side walls on the GPU even when the outer border is transparent!
        let mut fb_v = Vec::new();
        let mut fb_i = Vec::new();
        build_dropped_item_entity_mesh([0.0, 10.0, 0.0], &state, &mut fb_v, &mut fb_i);
        assert_eq!(fb_v.len(), HELD_ITEM_VERTEX_COUNT);
        assert_eq!(fb_i.len(), HELD_ITEM_INDEX_COUNT);
        assert_valid_mesh("DroppedSwordFallbackSlices", &fb_v, &fb_i);
        let fb_side_quads = fb_v.chunks_exact(4).filter(|q| {
            let n = Vec3::from(q[0].normal);
            n.z.abs() < 1e-4 && (n.x.abs() > 0.99 || n.y.abs() > 0.99)
        }).count();
        assert_eq!(fb_side_quads, 64, "all 16*4 pixel-boundary side slices must be emitted");
        let (fmin, fmax) = mesh_bounds(&fb_v);
        assert!((fmax.z - fmin.z - (HELD_ITEM_THICKNESS * DROPPED_ITEM_FLAT_SCALE)).abs() < 1e-5);
    }

    #[test]
    fn dropped_rail_with_full_block_atlas_crops_subtile_hovers_above_ground_and_scales_half() {
        // Construct a 64x64 multi-tile block atlas filled with unrelated opaque tiles, while
        // the rail tile at (1, 2) [x: 16..32, y: 32..48] has two vertical iron rail bars.
        let mut atlas = vec![255u8; 64 * 64 * 4];
        for py in 32..48 {
            for px in 16..32 {
                let idx = (py * 64 + px) * 4;
                atlas[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
        // Two 2px-wide vertical rails at local x = 2..4 and x = 12..14 across all 16 rows.
        for ly in 0..16 {
            for lx in [2usize, 3, 12, 13] {
                let idx = ((32 + ly) * 64 + (16 + lx)) * 4;
                atlas[idx..idx + 4].copy_from_slice(&[160, 160, 170, 255]);
            }
        }
        let rail_uv = [16.0 / 64.0, 32.0 / 64.0, 32.0 / 64.0, 48.0 / 64.0];
        let state = DroppedItemState {
            item_id: 66, // minecraft:rail (flat block item)
            stack_size: 1,
            age: 0.0,
            partial_ticks: 0.0,
            hover_start: 0.0,
            block_uvs: HeldBlockFaceUvs::all(rail_uv),
            ..Default::default()
        };

        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        let kind = build_dropped_item_entity_mesh_with_rgba(
            [0.0, 64.0, 0.0],
            &state,
            Some((&atlas, 64, 64)),
            &mut verts,
            &mut idxs,
        );
        assert_eq!(kind, Some(HeldItemTextureKind::BlockAtlas));
        // One span per row and facing. The UVs cut out the gap between the rails.
        // 2 front/back faces + UP + DOWN + 2 LEFT + 2 RIGHT = 8 quads.
        assert_eq!(verts.len(), 8 * 4);
        assert_eq!(idxs.len(), 8 * 6);
        assert_valid_mesh("DroppedRailAtlasCropped", &verts, &idxs);

        // Hovers cleanly above ground at y >= 64.0 with 0.5-block total height.
        let (rmin, rmax) = mesh_bounds(&verts);
        assert!(rmin.y >= 64.0 + 0.09, "dropped rail must hover above floor: min_y={}", rmin.y);
        assert!(((rmax.y - rmin.y) - DROPPED_ITEM_FLAT_SCALE).abs() < 1e-4);

        // Dropped Enchanting Table (116) uses exact 12/16 partial height scaled by 0.25 = 0.1875.
        let enc_state = DroppedItemState {
            item_id: 116,
            stack_size: 1,
            age: 0.0,
            partial_ticks: 0.0,
            hover_start: 0.0,
            ..Default::default()
        };
        let mut ev = Vec::new();
        let mut ei = Vec::new();
        assert_eq!(
            build_dropped_item_entity_mesh([0.0, 64.0, 0.0], &enc_state, &mut ev, &mut ei),
            Some(HeldItemTextureKind::BlockAtlas)
        );
        assert_valid_mesh("DroppedEnchantingTable", &ev, &ei);
        let (emin, emax) = mesh_bounds(&ev);
        assert!(((emax.y - emin.y) - (0.75 * DROPPED_ITEM_BLOCK_SCALE)).abs() < 1e-5);
    }

    #[test]
    fn dropped_and_framed_barrier_and_hopper_route_to_item_atlas() {
        let item_tile = [0.125_f32, 0.25, 0.1875, 0.3125];
        let block_tile = [0.75_f32, 0.75, 0.8125, 0.8125];

        for id in [154_i16, 166_i16] {
            let dropped = DroppedItemState {
                item_id: id,
                stack_size: 1,
                block_uvs: HeldBlockFaceUvs::all(block_tile),
                item_uv: item_tile,
                ..Default::default()
            };
            let mut dv = Vec::new();
            let mut di = Vec::new();
            let d_kind = build_dropped_item_entity_mesh([0.0, 64.0, 0.0], &dropped, &mut dv, &mut di);
            assert_eq!(
                d_kind,
                Some(HeldItemTextureKind::ItemAtlas),
                "dropped item {id} must route to ItemAtlas"
            );
            assert_valid_mesh("DroppedItemAtlasBlock", &dv, &di);
            for v in &dv {
                assert!((item_tile[0] - 1e-6..=item_tile[2] + 1e-6).contains(&v.uv[0]));
                assert!((item_tile[1] - 1e-6..=item_tile[3] + 1e-6).contains(&v.uv[1]));
            }

            let framed = ItemFrameState {
                item_id: id,
                block_uvs: HeldBlockFaceUvs::all(block_tile),
                item_uv: item_tile,
                ..Default::default()
            };
            let mut fv = Vec::new();
            let mut fi = Vec::new();
            let f_kind = build_item_frame_mounted_item_mesh([0.0, 64.0, 0.0], &framed, &mut fv, &mut fi);
            assert_eq!(
                f_kind,
                Some(HeldItemTextureKind::ItemAtlas),
                "framed item {id} must route to ItemAtlas"
            );
            assert_valid_mesh("FramedItemAtlasBlock", &fv, &fi);
            for v in &fv {
                assert!((item_tile[0] - 1e-6..=item_tile[2] + 1e-6).contains(&v.uv[0]));
                assert!((item_tile[1] - 1e-6..=item_tile[3] + 1e-6).contains(&v.uv[1]));
            }
        }
    }

    #[test]
    fn framed_filled_map_emits_single_outward_quad_at_vanilla_depth_for_all_facings() {
        let block_pos = [10.0, 64.0, -6.0];
        for facing in HangingFacing::ALL {
            let state = ItemFrameState {
                facing,
                rotation: 0,
                item_id: ITEM_ID_FILLED_MAP,
                item_uv: [0.0, 0.0, 1.0, 1.0],
                ..Default::default()
            };
            let mut v = Vec::new();
            let mut i = Vec::new();
            let kind = build_item_frame_mounted_item_mesh(block_pos, &state, &mut v, &mut i);
            assert_eq!(kind, Some(HeldItemTextureKind::ItemAtlas));
            assert_eq!(v.len(), 4, "framed map must emit 1 clean quad (4 verts) without side rims");
            assert_eq!(i.len(), 6);
            assert_valid_mesh("FramedFilledMapQuad", &v, &i);

            let n = Vec3::from(v[0].normal);
            let expected_n = Vec3::from(facing.normal());
            assert!(
                (n - expected_n).length() < 1e-5,
                "facing {facing:?}: expected outward normal {expected_n:?}, got {n:?}"
            );

            // Verify map quad sits strictly in front of the item_frame_map.json leather backdrop!
            let mut bv = Vec::new();
            let mut bi = Vec::new();
            build_item_frame_border_mesh(block_pos, &state, &mut bv, &mut bi);
            let map_dot = Vec3::from(v[0].pos).dot(expected_n);
            let backdrop_dot = Vec3::from(bv[0].pos).dot(expected_n);
            assert!(
                map_dot > backdrop_dot + 0.005,
                "facing {facing:?}: map quad ({map_dot}) must sit clearly in front of backdrop ({backdrop_dot})"
            );
        }
    }

    #[test]
    fn gpu_dropped_block_cluster_offsets_match_java_random_187_bit_exact() {
        assert_eq!(std::mem::size_of::<GpuDroppedBlockInstance>(), 32);
        assert_eq!(std::mem::size_of::<GpuDroppedBlockUvSet>(), 128);
        let computed = dropped_item_cluster_offsets(5, true);
        for i in 0..5 {
            for axis in 0..3 {
                assert_eq!(
                    DROPPED_BLOCK_CLUSTER_OFFSETS[i][axis].to_bits(),
                    computed[i][axis].to_bits(),
                    "cluster offset [{i}][{axis}] must match JavaRandom(187) bit-exact"
                );
            }
        }
    }

    #[test]
    fn fast_sin_cos_matches_ieee_f32_across_wide_range() {
        let mut max_sin_err = 0.0f32;
        let mut max_cos_err = 0.0f32;
        for i in -5000..=5000 {
            let x = (i as f32) * 0.2137;
            let (fs, fc) = crate::box_mesh::fast_sin_cos_f32(x);
            let fs1 = crate::box_mesh::fast_sin_f32(x);
            let fc1 = crate::box_mesh::fast_cos_f32(x);
            let (rs, rc) = x.sin_cos();
            max_sin_err = max_sin_err.max((fs - rs).abs()).max((fs1 - rs).abs());
            max_cos_err = max_cos_err.max((fc - rc).abs()).max((fc1 - rc).abs());
        }
        assert!(max_sin_err < 1e-6, "fast_sin max error {max_sin_err} >= 1e-6");
        assert!(max_cos_err < 1e-6, "fast_cos max error {max_cos_err} >= 1e-6");
    }

    #[test]
    fn item_frame_border_local_mesh_matches_world_mesh_all_facings() {
        let wood_uv = [0.125, 0.25, 0.1875, 0.3125];
        let backdrop_uv = [0.5, 0.5, 0.5625, 0.5625];
        let pos = [12.0, 67.0, -5.0];
        for is_map in [false, true] {
            let local = build_item_frame_border_local_mesh(is_map, wood_uv, backdrop_uv);
            assert_eq!(local.verts.len(), ITEM_FRAME_BORDER_VERTEX_COUNT);
            assert_eq!(local.indices.len(), ITEM_FRAME_BORDER_INDEX_COUNT);
            assert_eq!(local.layer0_vert_count, ITEM_FRAME_BORDER_VERTEX_COUNT - 8);
            for facing in [
                HangingFacing::South,
                HangingFacing::West,
                HangingFacing::North,
                HangingFacing::East,
            ] {
                let state = ItemFrameState {
                    facing,
                    rotation: 0,
                    item_id: if is_map { ITEM_ID_FILLED_MAP } else { 276 },
                    wood_uv,
                    backdrop_uv,
                    ..ItemFrameState::default()
                };
                let mut ref_v = Vec::new();
                let mut ref_i = Vec::new();
                build_item_frame_border_mesh(pos, &state, &mut ref_v, &mut ref_i);

                let frame_mat = item_frame_world_transform(pos, facing);
                let mut got_v = Vec::new();
                let mut got_i = Vec::new();
                local.append_transformed(frame_mat, DEFAULT_COLOR, DEFAULT_COLOR, &mut got_v, &mut got_i);

                assert_eq!(got_v.len(), ref_v.len());
                assert_eq!(got_i.len(), ref_i.len());
                // `local` emits 80 wood verts (0..80) then 8 backdrop verts (80..88), whereas `ref`
                // emits 8 backdrop verts (0..8) then 80 wood verts (8..88). Verify exact 1:1 match!
                for k in 0..80 {
                    let a = got_v[k];
                    let b = ref_v[k + 8];
                    for c in 0..3 {
                        assert!((a.pos[c] - b.pos[c]).abs() < 1e-5, "wood pos mismatch");
                        assert!((a.normal[c] - b.normal[c]).abs() < 1e-5, "wood normal mismatch");
                    }
                    assert!((a.uv[0] - b.uv[0]).abs() < 1e-6 && (a.uv[1] - b.uv[1]).abs() < 1e-6);
                }
                for k in 0..8 {
                    let a = got_v[80 + k];
                    let b = ref_v[k];
                    for c in 0..3 {
                        assert!((a.pos[c] - b.pos[c]).abs() < 1e-5, "backdrop pos mismatch");
                        assert!((a.normal[c] - b.normal[c]).abs() < 1e-5, "backdrop normal mismatch");
                    }
                    assert!((a.uv[0] - b.uv[0]).abs() < 1e-6 && (a.uv[1] - b.uv[1]).abs() < 1e-6);
                }
            }
        }
    }
}
