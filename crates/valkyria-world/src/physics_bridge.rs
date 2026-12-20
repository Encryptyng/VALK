//! Minecraft 1.8.9 `PhysicsWorld` bridge for [`ClientWorld`] and exact 3D voxel DDA block raycasting.

use valkyria_core::{BlockPos, ChunkPos, Face, jmath};
use valkyria_physics::{Aabb, PhysicsWorld, vehicles::VehicleAabb};

use crate::block_shapes::BlockStateLookup;
use crate::{BlockShape, ClientWorld, block_props, blocks};

/// Result of a voxel DDA block raycast ([`raycast_blocks`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockHit {
    /// Integer coordinates of the hit block.
    pub pos: BlockPos,
    /// Face of the block through which the ray entered.
    pub face: Face,
    /// Exact world-space impact coordinates along the ray.
    pub hit_pos: [f64; 3],
    /// Euclidean distance from the ray origin to `hit_pos`.
    pub distance: f64,
}

#[inline]
fn push_if_intersects(aabb: Aabb, query: Aabb, out: &mut Vec<Aabb>) {
    if aabb.intersects(&query) {
        out.push(aabb);
    }
}

#[inline]
const fn is_full_block_for_connect(state: u16) -> bool {
    let props = block_props(state);
    props.opaque && matches!(props.shape, BlockShape::FullCube)
}

/// Vanilla 1.8.9 `BlockPane.canPaneConnectToBlock` (`BlockPane.java:138`).
///
/// Calls `Block.isFullBlock()` (field `fullBlock` initialized once in `Block()` when
/// `BlockLeavesBase.fancyGraphics == false` -> `true` permanently for leaves `18` / `161`,
/// plus glass/stained glass/panes/TNT/glowstone/sea lantern).
#[inline]
const fn can_pane_connect(neighbor_state: u16) -> bool {
    let id = blocks::block_id(neighbor_state);
    is_full_block_for_connect(neighbor_state)
        || matches!(id, 18 | 20 | 46 | 89 | 95 | 101 | 102 | 160 | 161 | 169)
}

/// Vanilla 1.8.9 `BlockFence.canConnectTo`.
#[inline]
const fn can_fence_connect(self_id: u16, neighbor_state: u16) -> bool {
    let nid = blocks::block_id(neighbor_state);
    if nid == 166 {
        return false;
    }
    let same_fence_material = if self_id == 113 {
        nid == 113
    } else {
        matches!(nid, 85 | 188..=192)
    };
    if same_fence_material || matches!(nid, 107 | 183..=187) {
        return true;
    }
    (is_full_block_for_connect(neighbor_state) || matches!(nid, 52 | 120 | 165))
        && !matches!(nid, 46 | 86 | 89 | 91 | 103 | 169)
}

/// Vanilla 1.8.9 `BlockWall.canConnectTo`.
#[inline]
const fn can_wall_connect(neighbor_state: u16) -> bool {
    let nid = blocks::block_id(neighbor_state);
    if nid == 166 {
        return false;
    }
    if nid == 139 || matches!(nid, 107 | 183..=187) {
        return true;
    }
    (is_full_block_for_connect(neighbor_state) || matches!(nid, 52 | 120 | 165))
        && !matches!(nid, 46 | 86 | 89 | 91 | 103 | 169)
}

#[inline]
const fn is_stairs_id(id: u16) -> bool {
    matches!(
        id,
        53 | 67 | 108 | 109 | 114 | 128 | 134 | 135 | 136 | 156 | 163 | 164 | 180
    )
}

#[inline]
fn is_same_stair(world: &impl BlockStateLookup, x: i32, y: i32, z: i32, self_meta: u8) -> bool {
    let state = world.lookup_block_state(x, y, z);
    is_stairs_id(blocks::block_id(state)) && (blocks::meta(state) & 7) == (self_meta & 7)
}

#[inline]
fn stair_facing_same_half(
    world: &impl BlockStateLookup,
    x: i32,
    y: i32,
    z: i32,
    upside_down: bool,
) -> Option<u8> {
    let state = world.lookup_block_state(x, y, z);
    if is_stairs_id(blocks::block_id(state)) {
        let nm = blocks::meta(state);
        if ((nm & 4) != 0) == upside_down {
            return Some(nm & 3);
        }
    }
    None
}

/// Exact vanilla 1.8.9 `BlockStairs` collision / sub-block raycast AABBs:
/// - Base half slab (`setBaseCollisionBounds`)
/// - Upper/lower step (`func_176306_h`), shrunk to 1/4 block on outer corners
/// - Optional 3rd 1/4-block inner-corner step (`func_176304_i`), present only when not an outer corner
#[inline]
fn stair_sub_boxes(
    world: &impl BlockStateLookup,
    x: i32,
    y: i32,
    z: i32,
    meta: u8,
) -> (Aabb, Aabb, Option<Aabb>) {
    let fx = x as f64;
    let fy = y as f64;
    let fz = z as f64;
    let upside_down = (meta & 4) != 0;
    let facing = meta & 3; // 0 = East, 1 = West, 2 = South, 3 = North

    let (base_min_y, base_max_y, step_min_y, step_max_y) = if upside_down {
        (fy + 0.5, fy + 1.0, fy, fy + 0.5)
    } else {
        (fy, fy + 0.5, fy + 0.5, fy + 1.0)
    };

    let base_bb = Aabb::from_raw(fx, base_min_y, fz, fx + 1.0, base_max_y, fz + 1.0);

    // Exact vanilla `BlockStairs.func_176306_h`:
    let mut min_x = 0.0_f64;
    let mut max_x = 1.0_f64;
    let mut min_z = 0.0_f64;
    let mut max_z = 0.5_f64;
    let mut not_outer = true;

    match facing {
        // East (+X)
        0 => {
            min_x = 0.5;
            max_z = 1.0;
            if let Some(nf) = stair_facing_same_half(world, x + 1, y, z, upside_down) {
                if nf == 3 && !is_same_stair(world, x, y, z + 1, meta) {
                    max_z = 0.5;
                    not_outer = false;
                } else if nf == 2 && !is_same_stair(world, x, y, z - 1, meta) {
                    min_z = 0.5;
                    not_outer = false;
                }
            }
        }
        // West (-X)
        1 => {
            max_x = 0.5;
            max_z = 1.0;
            if let Some(nf) = stair_facing_same_half(world, x - 1, y, z, upside_down) {
                if nf == 3 && !is_same_stair(world, x, y, z + 1, meta) {
                    max_z = 0.5;
                    not_outer = false;
                } else if nf == 2 && !is_same_stair(world, x, y, z - 1, meta) {
                    min_z = 0.5;
                    not_outer = false;
                }
            }
        }
        // South (+Z)
        2 => {
            min_z = 0.5;
            max_z = 1.0;
            if let Some(nf) = stair_facing_same_half(world, x, y, z + 1, upside_down) {
                if nf == 1 && !is_same_stair(world, x + 1, y, z, meta) {
                    max_x = 0.5;
                    not_outer = false;
                } else if nf == 0 && !is_same_stair(world, x - 1, y, z, meta) {
                    min_x = 0.5;
                    not_outer = false;
                }
            }
        }
        // North (-Z)
        _ => {
            if let Some(nf) = stair_facing_same_half(world, x, y, z - 1, upside_down) {
                if nf == 1 && !is_same_stair(world, x + 1, y, z, meta) {
                    max_x = 0.5;
                    not_outer = false;
                } else if nf == 0 && !is_same_stair(world, x - 1, y, z, meta) {
                    min_x = 0.5;
                    not_outer = false;
                }
            }
        }
    }

    let step_bb = Aabb::from_raw(
        fx + min_x,
        step_min_y,
        fz + min_z,
        fx + max_x,
        step_max_y,
        fz + max_z,
    );

    // Exact vanilla `BlockStairs.func_176304_i` (only evaluated when `not_outer == true`):
    let inner_bb = if not_outer {
        let mut imin_x = 0.0_f64;
        let mut imax_x = 0.5_f64;
        let mut imin_z = 0.5_f64;
        let mut imax_z = 1.0_f64;
        let mut has_inner = false;

        match facing {
            // East (+X): check West neighbor
            0 => {
                if let Some(nf) = stair_facing_same_half(world, x - 1, y, z, upside_down) {
                    if nf == 3 && !is_same_stair(world, x, y, z - 1, meta) {
                        imin_z = 0.0;
                        imax_z = 0.5;
                        has_inner = true;
                    } else if nf == 2 && !is_same_stair(world, x, y, z + 1, meta) {
                        imin_z = 0.5;
                        imax_z = 1.0;
                        has_inner = true;
                    }
                }
            }
            // West (-X): check East neighbor
            1 => {
                if let Some(nf) = stair_facing_same_half(world, x + 1, y, z, upside_down) {
                    imin_x = 0.5;
                    imax_x = 1.0;
                    if nf == 3 && !is_same_stair(world, x, y, z - 1, meta) {
                        imin_z = 0.0;
                        imax_z = 0.5;
                        has_inner = true;
                    } else if nf == 2 && !is_same_stair(world, x, y, z + 1, meta) {
                        imin_z = 0.5;
                        imax_z = 1.0;
                        has_inner = true;
                    }
                }
            }
            // South (+Z): check North neighbor
            2 => {
                if let Some(nf) = stair_facing_same_half(world, x, y, z - 1, upside_down) {
                    imin_z = 0.0;
                    imax_z = 0.5;
                    if nf == 1 && !is_same_stair(world, x - 1, y, z, meta) {
                        has_inner = true;
                    } else if nf == 0 && !is_same_stair(world, x + 1, y, z, meta) {
                        imin_x = 0.5;
                        imax_x = 1.0;
                        has_inner = true;
                    }
                }
            }
            // North (-Z): check South neighbor
            _ => {
                if let Some(nf) = stair_facing_same_half(world, x, y, z + 1, upside_down) {
                    if nf == 1 && !is_same_stair(world, x - 1, y, z, meta) {
                        has_inner = true;
                    } else if nf == 0 && !is_same_stair(world, x + 1, y, z, meta) {
                        imin_x = 0.5;
                        imax_x = 1.0;
                        has_inner = true;
                    }
                }
            }
        }

        if has_inner {
            Some(Aabb::from_raw(
                fx + imin_x,
                step_min_y,
                fz + imin_z,
                fx + imax_x,
                step_max_y,
                fz + imax_z,
            ))
        } else {
            None
        }
    } else {
        None
    };

    (base_bb, step_bb, inner_bb)
}

/// Exact 1.8.9 `BlockDoor.combineMetadata` + `BlockDoor.setBoundBasedOnMeta` collision AABB.
fn door_collision_aabb(world: &impl BlockStateLookup, x: i32, y: i32, z: i32, meta: u8) -> Aabb {
    let is_top = (meta & 8) != 0;
    let lower_meta = if is_top {
        blocks::meta(world.lookup_block_state(x, y - 1, z))
    } else {
        meta
    };
    let upper_meta = if is_top {
        meta
    } else {
        blocks::meta(world.lookup_block_state(x, y + 1, z))
    };

    let facing = lower_meta & 3;
    let open = (lower_meta & 4) != 0;
    let hinge_right = (upper_meta & 1) != 0;
    let fx = x as f64;
    let fy = y as f64;
    let fz = z as f64;
    const T: f64 = 0.1875;

    if open {
        match facing {
            // EAST (0)
            0 => {
                if !hinge_right {
                    Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + T)
                } else {
                    Aabb::from_raw(fx, fy, fz + 1.0 - T, fx + 1.0, fy + 1.0, fz + 1.0)
                }
            }
            // SOUTH (1)
            1 => {
                if !hinge_right {
                    Aabb::from_raw(fx + 1.0 - T, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0)
                } else {
                    Aabb::from_raw(fx, fy, fz, fx + T, fy + 1.0, fz + 1.0)
                }
            }
            // WEST (2)
            2 => {
                if !hinge_right {
                    Aabb::from_raw(fx, fy, fz + 1.0 - T, fx + 1.0, fy + 1.0, fz + 1.0)
                } else {
                    Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + T)
                }
            }
            // NORTH (3)
            _ => {
                if !hinge_right {
                    Aabb::from_raw(fx, fy, fz, fx + T, fy + 1.0, fz + 1.0)
                } else {
                    Aabb::from_raw(fx + 1.0 - T, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0)
                }
            }
        }
    } else {
        match facing {
            // EAST (0)
            0 => Aabb::from_raw(fx, fy, fz, fx + T, fy + 1.0, fz + 1.0),
            // SOUTH (1)
            1 => Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + T),
            // WEST (2)
            2 => Aabb::from_raw(fx + 1.0 - T, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0),
            // NORTH (3)
            _ => Aabb::from_raw(fx, fy, fz + 1.0 - T, fx + 1.0, fy + 1.0, fz + 1.0),
        }
    }
}

/// Exact vanilla 1.8.9 single `Block.getCollisionBoundingBox(world, pos, state)` used by
/// `BlockPistonMoving.getBoundingBox` (`BlockPistonMoving.java:167`).
///
/// Multi-box blocks (`piston_head`, stairs, fences, panes, brewing stand, cauldron, end portal
/// frame, hopper) do not override `getCollisionBoundingBox` in 1.8.9 and therefore inherit
/// `Block.getCollisionBoundingBox`, returning their single `setBlockBoundsBasedOnState` box.
fn single_collision_bounding_box(
    world: &impl BlockStateLookup,
    x: i32,
    y: i32,
    z: i32,
    state: u16,
) -> Option<Aabb> {
    let props = block_props(state);
    let id = props.id;
    if id == 0 || id == 36 || (!props.solid_collision && id != 78) {
        return None;
    }
    if matches!(
        id,
        34 | 53
            | 67
            | 85
            | 101
            | 102
            | 108
            | 109
            | 113
            | 114
            | 117
            | 118
            | 120
            | 128
            | 134
            | 135
            | 136
            | 154
            | 156
            | 160
            | 163
            | 164
            | 180
            | 188..=192
    ) {
        return crate::block_shapes::selection_bounds_for_block(world, x, y, z, state);
    }
    let huge = Aabb::from_raw(
        x as f64 - 2.0,
        y as f64 - 2.0,
        z as f64 - 2.0,
        x as f64 + 3.0,
        y as f64 + 3.0,
        z as f64 + 3.0,
    );
    let mut boxes = Vec::new();
    push_block_collision_aabbs_for_entity(world, x, y, z, state, huge, false, &mut boxes);
    boxes.into_iter().next()
}

/// Emits the exact vanilla 1.8.9 `BlockPistonMoving.getCollisionBoundingBox` AABB for Block `36`
/// (`BlockPistonMoving.java:121-200`, `TileEntityPiston.getProgress(0.0F)`):
/// uses `prev_progress`, computes `factor = extending ? (1 - p) : p`, starts from the stored
/// block's single `getCollisionBoundingBox`, and shifts ONLY `min` (if `offset < 0`) or `max`
/// (if `offset >= 0`) along `facing` before normalizing via `Aabb::new`.
fn push_moving_piston_aabbs(
    world: &impl BlockStateLookup,
    pos: BlockPos,
    query: Aabb,
    out: &mut Vec<Aabb>,
) {
    let Some(mp) = world.moving_piston_at(pos) else {
        return;
    };
    let stored_id = blocks::block_id(mp.stored_state);
    if stored_id == 0 || stored_id == 36 {
        return;
    }
    let Some(base) = single_collision_bounding_box(world, pos.x, pos.y, pos.z, mp.stored_state)
    else {
        return;
    };
    let factor = if mp.extending {
        1.0_f32 - mp.prev_progress
    } else {
        mp.prev_progress
    };
    let (dx, dy, dz) = match mp.facing {
        0 => (0_i32, -1_i32, 0_i32), // DOWN
        1 => (0, 1, 0),              // UP
        2 => (0, 0, -1),             // NORTH
        3 => (0, 0, 1),              // SOUTH
        4 => (-1, 0, 0),             // WEST
        5 => (1, 0, 0),              // EAST
        _ => (0, 0, 0),
    };
    let mut min_x = base.min_x;
    let mut min_y = base.min_y;
    let mut min_z = base.min_z;
    let mut max_x = base.max_x;
    let mut max_y = base.max_y;
    let mut max_z = base.max_z;
    if dx < 0 {
        min_x -= (dx as f32 * factor) as f64;
    } else {
        max_x -= (dx as f32 * factor) as f64;
    }
    if dy < 0 {
        min_y -= (dy as f32 * factor) as f64;
    } else {
        max_y -= (dy as f32 * factor) as f64;
    }
    if dz < 0 {
        min_z -= (dz as f32 * factor) as f64;
    } else {
        max_z -= (dz as f32 * factor) as f64;
    }
    let moved = Aabb::new(min_x, min_y, min_z, max_x, max_y, max_z);
    push_if_intersects(moved, query, out);
}

/// Pushes the exact 1.8.9 collision AABBs of a single block at `(x, y, z)` that intersect `query`
/// for a standard (non-Boat) entity.
#[inline]
pub fn push_block_collision_aabbs(
    world: &impl BlockStateLookup,
    x: i32,
    y: i32,
    z: i32,
    state: u16,
    query: Aabb,
    out: &mut Vec<Aabb>,
) {
    push_block_collision_aabbs_for_entity(world, x, y, z, state, query, false, out);
}

/// Pushes the exact 1.8.9 collision AABBs of a single block at `(x, y, z)` that intersect `query`,
/// handling entity-type collision exceptions (`BlockLilyPad` skips collision for `EntityBoat`).
#[allow(clippy::too_many_arguments)]
pub fn push_block_collision_aabbs_for_entity(
    world: &impl BlockStateLookup,
    x: i32,
    y: i32,
    z: i32,
    state: u16,
    query: Aabb,
    is_boat: bool,
    out: &mut Vec<Aabb>,
) {
    let props = block_props(state);
    let id = props.id;
    if id == 36 {
        push_moving_piston_aabbs(world, BlockPos::new(x, y, z), query, out);
        return;
    }
    if !props.solid_collision && id != 78 {
        return;
    }

    let meta = blocks::meta(state);
    let fx = x as f64;
    let fy = y as f64;
    let fz = z as f64;

    match id {
        // Sticky piston (29) & Piston (33): exact 1.8.9 `BlockPistonBase.setBlockBoundsBasedOnState`.
        // Extended pistons (`meta & 8 != 0`) shrink by 0.25 on the facing side; retracted are full cube.
        29 | 33 => {
            let aabb = if (meta & 8) != 0 {
                match meta & 7 {
                    0 => Aabb::from_raw(fx, fy + 0.25, fz, fx + 1.0, fy + 1.0, fz + 1.0), // DOWN
                    1 => Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.75, fz + 1.0),       // UP
                    2 => Aabb::from_raw(fx, fy, fz + 0.25, fx + 1.0, fy + 1.0, fz + 1.0), // NORTH
                    3 => Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 0.75),       // SOUTH
                    4 => Aabb::from_raw(fx + 0.25, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0), // WEST
                    5 => Aabb::from_raw(fx, fy, fz, fx + 0.75, fy + 1.0, fz + 1.0),       // EAST
                    _ => Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0),
                }
            } else {
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0)
            };
            push_if_intersects(aabb, query, out);
        }

        // Piston head (34): exact 1.8.9 `BlockPistonExtension.addCollisionBoxesToList`
        // (0.25-thick head plate + piston shaft core box).
        34 => {
            let head_bb = match meta & 7 {
                0 => Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.25, fz + 1.0),       // DOWN
                1 => Aabb::from_raw(fx, fy + 0.75, fz, fx + 1.0, fy + 1.0, fz + 1.0), // UP
                2 => Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 0.25),       // NORTH
                3 => Aabb::from_raw(fx, fy, fz + 0.75, fx + 1.0, fy + 1.0, fz + 1.0), // SOUTH
                4 => Aabb::from_raw(fx, fy, fz, fx + 0.25, fy + 1.0, fz + 1.0),       // WEST
                5 => Aabb::from_raw(fx + 0.75, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0), // EAST
                _ => Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0),
            };
            push_if_intersects(head_bb, query, out);

            let core_bb = match meta & 7 {
                0 => Aabb::from_raw(fx + 0.375, fy + 0.25, fz + 0.375, fx + 0.625, fy + 1.0, fz + 0.625),
                1 => Aabb::from_raw(fx + 0.375, fy, fz + 0.375, fx + 0.625, fy + 0.75, fz + 0.625),
                2 => Aabb::from_raw(fx + 0.25, fy + 0.375, fz + 0.25, fx + 0.75, fy + 0.625, fz + 1.0),
                3 => Aabb::from_raw(fx + 0.25, fy + 0.375, fz, fx + 0.75, fy + 0.625, fz + 0.75),
                4 => Aabb::from_raw(fx + 0.375, fy + 0.25, fz + 0.25, fx + 0.625, fy + 0.75, fz + 1.0),
                5 => Aabb::from_raw(fx, fy + 0.375, fz + 0.25, fx + 0.75, fy + 0.625, fz + 0.75),
                _ => return,
            };
            push_if_intersects(core_bb, query, out);
        }

        // Slabs: stone_slab (44), wooden_slab (126), stone_slab2 (182).
        // Bit 3 (meta & 8) marks top slab (0.5..1.0); otherwise bottom slab (0.0..0.5).
        44 | 126 | 182 => {
            let aabb = if (meta & 8) != 0 {
                Aabb::from_raw(fx, fy + 0.5, fz, fx + 1.0, fy + 1.0, fz + 1.0)
            } else {
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.5, fz + 1.0)
            };
            push_if_intersects(aabb, query, out);
        }

        // All 7 Doors: wooden_door (64), iron_door (71), spruce..dark_oak (193..=197).
        // Thin 3/16 (0.1875) slab placed on the closed OR open side so open doors never block passage.
        64 | 71 | 193..=197 => {
            let aabb = door_collision_aabb(world, x, y, z, meta);
            push_if_intersects(aabb, query, out);
        }

        // Soul sand (88): exact 1.8.9 height 0.875 (14/16).
        88 => {
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.875, fz + 1.0),
                query,
                out,
            );
        }

        // Snow layer (78): exact 1.8.9 `BlockSnow.getCollisionBoundingBox`:
        // height = (meta & 7) * 0.125; 1-layer snow (meta 0) emits a 0.0-height AABB `[x..x+1, y..y, z..z+1]`.
        78 => {
            let layers = meta & 7;
            let h = (layers as f64) * 0.125;
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + h, fz + 1.0),
                query,
                out,
            );
        }

        // Carpet (171): exact 1.8.9 height 0.0625 (1/16).
        171 => {
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.0625, fz + 1.0),
                query,
                out,
            );
        }

        // Fences (85, 113, 188..=192): exact 1.8.9 `BlockFence.addCollisionBoxesToList`
        // (0.375..0.625 center post + connected arms, height 1.5).
        85 | 113 | 188..=192 => {
            let north = can_fence_connect(id, world.lookup_block_state(x, y, z - 1));
            let south = can_fence_connect(id, world.lookup_block_state(x, y, z + 1));
            let west = can_fence_connect(id, world.lookup_block_state(x - 1, y, z));
            let east = can_fence_connect(id, world.lookup_block_state(x + 1, y, z));

            let mut min_x = 0.375;
            let mut max_x = 0.625;
            let mut min_z = 0.375;
            let mut max_z = 0.625;
            if north {
                min_z = 0.0;
            }
            if south {
                max_z = 1.0;
            }
            if north || south {
                push_if_intersects(
                    Aabb::from_raw(fx + min_x, fy, fz + min_z, fx + max_x, fy + 1.5, fz + max_z),
                    query,
                    out,
                );
            }

            min_z = 0.375;
            max_z = 0.625;
            if west {
                min_x = 0.0;
            }
            if east {
                max_x = 1.0;
            }
            if west || east || (!north && !south) {
                push_if_intersects(
                    Aabb::from_raw(fx + min_x, fy, fz + min_z, fx + max_x, fy + 1.5, fz + max_z),
                    query,
                    out,
                );
            }
        }

        // Cobblestone wall (139): exact 1.8.9 `BlockWall.getCollisionBoundingBox` (height 1.5).
        139 => {
            let north = can_wall_connect(world.lookup_block_state(x, y, z - 1));
            let south = can_wall_connect(world.lookup_block_state(x, y, z + 1));
            let west = can_wall_connect(world.lookup_block_state(x - 1, y, z));
            let east = can_wall_connect(world.lookup_block_state(x + 1, y, z));

            let mut min_x = if west { 0.0 } else { 0.25 };
            let mut max_x = if east { 1.0 } else { 0.75 };
            let mut min_z = if north { 0.0 } else { 0.25 };
            let mut max_z = if south { 1.0 } else { 0.75 };

            if north && south && !west && !east {
                min_x = 0.3125;
                max_x = 0.6875;
            } else if !north && !south && west && east {
                min_z = 0.3125;
                max_z = 0.6875;
            }

            push_if_intersects(
                Aabb::from_raw(fx + min_x, fy, fz + min_z, fx + max_x, fy + 1.5, fz + max_z),
                query,
                out,
            );
        }

        // Iron bars (101), glass pane (102), stained glass pane (160):
        // exact 1.8.9 `BlockPane.addCollisionBoxesToList` (`0.4375..0.5625` bars + connected arms).
        101 | 102 | 160 => {
            let north = can_pane_connect(world.lookup_block_state(x, y, z - 1));
            let south = can_pane_connect(world.lookup_block_state(x, y, z + 1));
            let west = can_pane_connect(world.lookup_block_state(x - 1, y, z));
            let east = can_pane_connect(world.lookup_block_state(x + 1, y, z));

            if (!west || !east) && (west || east || north || south) {
                if west {
                    push_if_intersects(
                        Aabb::from_raw(fx, fy, fz + 0.4375, fx + 0.5, fy + 1.0, fz + 0.5625),
                        query,
                        out,
                    );
                } else if east {
                    push_if_intersects(
                        Aabb::from_raw(fx + 0.5, fy, fz + 0.4375, fx + 1.0, fy + 1.0, fz + 0.5625),
                        query,
                        out,
                    );
                }
            } else {
                push_if_intersects(
                    Aabb::from_raw(fx, fy, fz + 0.4375, fx + 1.0, fy + 1.0, fz + 0.5625),
                    query,
                    out,
                );
            }

            if (!north || !south) && (west || east || north || south) {
                if north {
                    push_if_intersects(
                        Aabb::from_raw(fx + 0.4375, fy, fz, fx + 0.5625, fy + 1.0, fz + 0.5),
                        query,
                        out,
                    );
                } else if south {
                    push_if_intersects(
                        Aabb::from_raw(fx + 0.4375, fy, fz + 0.5, fx + 0.5625, fy + 1.0, fz + 1.0),
                        query,
                        out,
                    );
                }
            } else {
                push_if_intersects(
                    Aabb::from_raw(fx + 0.4375, fy, fz, fx + 0.5625, fy + 1.0, fz + 1.0),
                    query,
                    out,
                );
            }
        }

        // Closed fence gates (107, 183..=187): exact 1.8.9 `BlockFenceGate.getCollisionBoundingBox`
        // (height 1.5, thickness 0.25 centered on axis). Open gates (`meta & 4 != 0`) return early above.
        107 | 183..=187 => {
            let aabb = if (meta & 1) == 0 {
                // Facing South/North (Z axis) -> gate bar spans X, thin in Z (0.375..0.625)
                Aabb::from_raw(fx, fy, fz + 0.375, fx + 1.0, fy + 1.5, fz + 0.625)
            } else {
                // Facing West/East (X axis) -> gate bar spans Z, thin in X (0.375..0.625)
                Aabb::from_raw(fx + 0.375, fy, fz, fx + 0.625, fy + 1.5, fz + 1.0)
            };
            push_if_intersects(aabb, query, out);
        }

        // All 13 vanilla 1.8.9 stair blocks (including inner-corner and outer-corner sub-boxes):
        53 | 67 | 108 | 109 | 114 | 128 | 134 | 135 | 136 | 156 | 163 | 164 | 180 => {
            let (base_bb, step_bb, inner_bb) = stair_sub_boxes(world, x, y, z, meta);
            push_if_intersects(base_bb, query, out);
            push_if_intersects(step_bb, query, out);
            if let Some(extra_bb) = inner_bb {
                push_if_intersects(extra_bb, query, out);
            }
        }

        // Ladder (65): exact 1.8.9 0.125-thick strip attached to the backing wall.
        // `BlockLadder.getStateFromMeta` calls `EnumFacing.getFront(meta)` (`meta % 6`),
        // mapping Y-axis (`0, 1`) to NORTH.
        65 => {
            let aabb = match meta % 6 {
                // Facing South -> attached to North (-Z) face of block
                3 => Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 0.125),
                // Facing West -> attached to East (+X) face of block
                4 => Aabb::from_raw(fx + 0.875, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0),
                // Facing East -> attached to West (-X) face of block
                5 => Aabb::from_raw(fx, fy, fz, fx + 0.125, fy + 1.0, fz + 1.0),
                // Facing North (2, 0, 1) -> attached to South (+Z) face of block
                _ => Aabb::from_raw(fx, fy, fz + 0.875, fx + 1.0, fy + 1.0, fz + 1.0),
            };
            push_if_intersects(aabb, query, out);
        }

        // Bed (26): height 9/16 (0.5625).
        26 => {
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.5625, fz + 1.0),
                query,
                out,
            );
        }

        // Cactus (81): inset 1/16 horizontally and from top.
        81 => {
            push_if_intersects(
                Aabb::from_raw(
                    fx + 0.0625,
                    fy,
                    fz + 0.0625,
                    fx + 0.9375,
                    fy + 0.9375,
                    fz + 0.9375,
                ),
                query,
                out,
            );
        }

        // Waterlily (111): height 1/64 (0.015625); exact 1.8.9 `BlockLilyPad.addCollisionBoxesToList`
        // (`BlockLilyPad.java:24-28`) skips collision for `EntityBoat` (boats break lily pads).
        111 => {
            if !is_boat {
                push_if_intersects(
                    Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.015625, fz + 1.0),
                    query,
                    out,
                );
            }
        }

        // Enchanting table (116): height 3/4 (0.75).
        116 => {
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.75, fz + 1.0),
                query,
                out,
            );
        }

        // Daylight detectors (151, 178): height 3/8 (0.375).
        151 | 178 => {
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.375, fz + 1.0),
                query,
                out,
            );
        }

        // Repeaters & comparators (93, 94, 149, 150): exact 1.8.9 `BlockRedstoneDiode` height 0.125.
        93 | 94 | 149 | 150 => {
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.125, fz + 1.0),
                query,
                out,
            );
        }

        // Chests (54, 146): exact 1.8.9 `BlockChest.setBlockBoundsBasedOnState`
        // (0.0625..0.9375, height 0.875, expanding to 0.0 or 1.0 toward adjacent matching chest).
        54 | 146 => {
            let aabb = if blocks::block_id(world.lookup_block_state(x, y, z - 1)) == id {
                Aabb::from_raw(fx + 0.0625, fy, fz, fx + 0.9375, fy + 0.875, fz + 0.9375)
            } else if blocks::block_id(world.lookup_block_state(x, y, z + 1)) == id {
                Aabb::from_raw(fx + 0.0625, fy, fz + 0.0625, fx + 0.9375, fy + 0.875, fz + 1.0)
            } else if blocks::block_id(world.lookup_block_state(x - 1, y, z)) == id {
                Aabb::from_raw(fx, fy, fz + 0.0625, fx + 0.9375, fy + 0.875, fz + 0.9375)
            } else if blocks::block_id(world.lookup_block_state(x + 1, y, z)) == id {
                Aabb::from_raw(fx + 0.0625, fy, fz + 0.0625, fx + 1.0, fy + 0.875, fz + 0.9375)
            } else {
                Aabb::from_raw(fx + 0.0625, fy, fz + 0.0625, fx + 0.9375, fy + 0.875, fz + 0.9375)
            };
            push_if_intersects(aabb, query, out);
        }

        // Ender chest (130): never connects, always 0.0625..0.9375, height 0.875.
        130 => {
            push_if_intersects(
                Aabb::from_raw(
                    fx + 0.0625,
                    fy,
                    fz + 0.0625,
                    fx + 0.9375,
                    fy + 0.875,
                    fz + 0.9375,
                ),
                query,
                out,
            );
        }

        // Cake (92): exact 1.8.9 `BlockCake.getCollisionBoundingBox` (bites = 0..=6).
        92 => {
            let bites = (meta & 7).min(6) as f64;
            let min_x = (1.0 + bites * 2.0) / 16.0;
            push_if_intersects(
                Aabb::from_raw(fx + min_x, fy, fz + 0.0625, fx + 0.9375, fy + 0.5, fz + 0.9375),
                query,
                out,
            );
        }

        // Trapdoors (96, 167): exact 1.8.9 `BlockTrapDoor.setBounds` (thickness 0.1875).
        96 | 167 => {
            let open = (meta & 4) != 0;
            let top = (meta & 8) != 0;
            let aabb = if open {
                match meta & 3 {
                    0 => Aabb::from_raw(fx, fy, fz + 0.8125, fx + 1.0, fy + 1.0, fz + 1.0), // North
                    1 => Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 0.1875),       // South
                    2 => Aabb::from_raw(fx + 0.8125, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0), // West
                    _ => Aabb::from_raw(fx, fy, fz, fx + 0.1875, fy + 1.0, fz + 1.0),       // East
                }
            } else if top {
                Aabb::from_raw(fx, fy + 0.8125, fz, fx + 1.0, fy + 1.0, fz + 1.0)
            } else {
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.1875, fz + 1.0)
            };
            push_if_intersects(aabb, query, out);
        }

        // Brewing stand (117): exact 1.8.9 `BlockBrewingStand.addCollisionBoxesToList` (rod + base).
        117 => {
            push_if_intersects(
                Aabb::from_raw(fx + 0.4375, fy, fz + 0.4375, fx + 0.5625, fy + 0.875, fz + 0.5625),
                query,
                out,
            );
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.125, fz + 1.0),
                query,
                out,
            );
        }

        // Cauldron (118): exact 1.8.9 `BlockCauldron.addCollisionBoxesToList` (floor 0.3125 + 4 walls).
        118 => {
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.3125, fz + 1.0),
                query,
                out,
            );
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 0.125, fy + 1.0, fz + 1.0),
                query,
                out,
            );
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 0.125),
                query,
                out,
            );
            push_if_intersects(
                Aabb::from_raw(fx + 0.875, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0),
                query,
                out,
            );
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz + 0.875, fx + 1.0, fy + 1.0, fz + 1.0),
                query,
                out,
            );
        }

        // End portal frame (120): exact 1.8.9 `BlockEndPortalFrame.addCollisionBoxesToList`.
        120 => {
            let (base_bb, eye_bb) =
                crate::block_shapes::end_portal_frame_collision_boxes(x, y, z, meta);
            push_if_intersects(base_bb, query, out);
            if let Some(eye) = eye_bb {
                push_if_intersects(eye, query, out);
            }
        }

        // Dragon egg (122): exact 1.8.9 `BlockDragonEgg` inset 0.0625 horizontally.
        122 => {
            push_if_intersects(
                Aabb::from_raw(fx + 0.0625, fy, fz + 0.0625, fx + 0.9375, fy + 1.0, fz + 0.9375),
                query,
                out,
            );
        }

        // Cocoa (127): exact 1.8.9 `BlockCocoa.setBlockBoundsBasedOnState` hanging pod AABB.
        127 => {
            let age = ((meta >> 2) & 3).min(2) as f64;
            let width = 4.0 + age * 2.0;
            let height = 5.0 + age * 2.0;
            let half_w = width / 2.0;
            let min_y = (12.0 - height) / 16.0;
            let aabb = match meta & 3 {
                // SOUTH (0)
                0 => Aabb::from_raw(
                    fx + (8.0 - half_w) / 16.0,
                    fy + min_y,
                    fz + (15.0 - width) / 16.0,
                    fx + (8.0 + half_w) / 16.0,
                    fy + 0.75,
                    fz + 0.9375,
                ),
                // WEST (1)
                1 => Aabb::from_raw(
                    fx + 0.0625,
                    fy + min_y,
                    fz + (8.0 - half_w) / 16.0,
                    fx + (1.0 + width) / 16.0,
                    fy + 0.75,
                    fz + (8.0 + half_w) / 16.0,
                ),
                // NORTH (2)
                2 => Aabb::from_raw(
                    fx + (8.0 - half_w) / 16.0,
                    fy + min_y,
                    fz + 0.0625,
                    fx + (8.0 + half_w) / 16.0,
                    fy + 0.75,
                    fz + (1.0 + width) / 16.0,
                ),
                // EAST (3)
                _ => Aabb::from_raw(
                    fx + (15.0 - width) / 16.0,
                    fy + min_y,
                    fz + (8.0 - half_w) / 16.0,
                    fx + 0.9375,
                    fy + 0.75,
                    fz + (8.0 + half_w) / 16.0,
                ),
            };
            push_if_intersects(aabb, query, out);
        }

        // Flower pot (140): exact 1.8.9 `BlockFlowerPot` (0.3125..0.6875, height 0.375).
        140 => {
            push_if_intersects(
                Aabb::from_raw(fx + 0.3125, fy, fz + 0.3125, fx + 0.6875, fy + 0.375, fz + 0.6875),
                query,
                out,
            );
        }

        // Skull (144): exact 1.8.9 `BlockSkull.setBlockBoundsBasedOnState`.
        144 => {
            let aabb = match meta & 7 {
                2 => Aabb::from_raw(fx + 0.25, fy + 0.25, fz + 0.5, fx + 0.75, fy + 0.75, fz + 1.0),
                3 => Aabb::from_raw(fx + 0.25, fy + 0.25, fz, fx + 0.75, fy + 0.75, fz + 0.5),
                4 => Aabb::from_raw(fx + 0.5, fy + 0.25, fz + 0.25, fx + 1.0, fy + 0.75, fz + 0.75),
                5 => Aabb::from_raw(fx, fy + 0.25, fz + 0.25, fx + 0.5, fy + 0.75, fz + 0.75),
                _ => Aabb::from_raw(fx + 0.25, fy, fz + 0.25, fx + 0.75, fy + 0.5, fz + 0.75),
            };
            push_if_intersects(aabb, query, out);
        }

        // Anvil (145): exact 1.8.9 `BlockAnvil.setBlockBoundsBasedOnState`.
        145 => {
            let aabb = if (meta & 1) == 1 {
                // West/East (X axis): Z inset 0.125..0.875
                Aabb::from_raw(fx, fy, fz + 0.125, fx + 1.0, fy + 1.0, fz + 0.875)
            } else {
                // South/North (Z axis): X inset 0.125..0.875
                Aabb::from_raw(fx + 0.125, fy, fz, fx + 0.875, fy + 1.0, fz + 1.0)
            };
            push_if_intersects(aabb, query, out);
        }

        // Hopper (154): exact 1.8.9 `BlockHopper.addCollisionBoxesToList` (floor 0.625 + 4 walls).
        154 => {
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.625, fz + 1.0),
                query,
                out,
            );
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 0.125, fy + 1.0, fz + 1.0),
                query,
                out,
            );
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 0.125),
                query,
                out,
            );
            push_if_intersects(
                Aabb::from_raw(fx + 0.875, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0),
                query,
                out,
            );
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz + 0.875, fx + 1.0, fy + 1.0, fz + 1.0),
                query,
                out,
            );
        }

        // All other solid-collision blocks: full unit cube.
        _ => {
            push_if_intersects(
                Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0),
                query,
                out,
            );
        }
    }
}

/// Checks whether any block whose unit cell strictly intersects `bb` matches `pred(block_id)`.
fn any_block_id_in_aabb(world: &ClientWorld, bb: Aabb, pred: impl Fn(u16) -> bool) -> bool {
    if bb.has_nan() || bb.min_x >= bb.max_x || bb.min_y >= bb.max_y || bb.min_z >= bb.max_z {
        return false;
    }

    let min_x = jmath::floor_double(bb.min_x);
    let max_x = jmath::floor_double(bb.max_x + 1.0);
    let min_y = jmath::floor_double(bb.min_y).max(0);
    let max_y = jmath::floor_double(bb.max_y + 1.0).min(256);
    let min_z = jmath::floor_double(bb.min_z);
    let max_z = jmath::floor_double(bb.max_z + 1.0);

    if min_y >= max_y {
        return false;
    }

    for x in min_x..max_x {
        let cx = x >> 4;
        let lx = (x & 15) as usize;
        for z in min_z..max_z {
            let cz = z >> 4;
            let Some(chunk) = world.chunks.get(&ChunkPos::new(cx, cz)) else {
                continue;
            };
            let lz = (z & 15) as usize;
            for y in min_y..max_y {
                let state = chunk.get_block(lx, y as usize, lz);
                if state != blocks::AIR && pred(blocks::block_id(state)) {
                    return true;
                }
            }
        }
    }

    false
}

impl PhysicsWorld for ClientWorld {
    fn collect_block_aabbs(&self, query: Aabb, out: &mut Vec<Aabb>) {
        if query.has_nan() {
            return;
        }

        // Exact 1.8.9 `World.getCollidingBoundingBoxes` loop bounds
        // (`min_y = floor(query.min_y - 1.0)` captures 1.5-tall fences/walls directly below).
        let min_x = jmath::floor_double(query.min_x);
        let max_x = jmath::floor_double(query.max_x + 1.0);
        let min_y = jmath::floor_double(query.min_y - 1.0).max(0);
        let max_y = jmath::floor_double(query.max_y + 1.0).min(256);
        let min_z = jmath::floor_double(query.min_z);
        let max_z = jmath::floor_double(query.max_z + 1.0);

        if min_y >= max_y {
            return;
        }

        for x in min_x..max_x {
            let cx = x >> 4;
            let lx = (x & 15) as usize;
            for z in min_z..max_z {
                let cz = z >> 4;
                let Some(chunk) = self.chunks.get(&ChunkPos::new(cx, cz)) else {
                    continue;
                };
                let lz = (z & 15) as usize;
                for y in min_y..max_y {
                    let state = chunk.get_block(lx, y as usize, lz);
                    if state == blocks::AIR {
                        continue;
                    }
                    push_block_collision_aabbs(self, x, y, z, state, query, out);
                }
            }
        }

        // Also check any moving piston (Block 36) outside the integer query bounds whose
        // offset swept AABB reaches into `query`.
        if !self.moving_pistons.is_empty() {
            for &mp_pos in self.moving_pistons.keys() {
                let in_loop = mp_pos.x >= min_x
                    && mp_pos.x < max_x
                    && mp_pos.y >= min_y
                    && mp_pos.y < max_y
                    && mp_pos.z >= min_z
                    && mp_pos.z < max_z;
                if !in_loop
                    && blocks::block_id(self.get_block(mp_pos.x, mp_pos.y, mp_pos.z)) == 36
                {
                    push_moving_piston_aabbs(self, mp_pos, query, out);
                }
            }
        }
    }

    #[inline]
    fn block_slipperiness(&self, x: i32, y: i32, z: i32) -> f32 {
        block_props(self.get_block(x, y, z)).slipperiness
    }

    #[inline]
    fn is_chunk_loaded(&self, x: i32, z: i32) -> bool {
        self.chunks.contains_key(&ChunkPos::new(x >> 4, z >> 4))
    }

    fn is_in_water(&self, bb: Aabb) -> bool {
        let min_x = jmath::floor_double(bb.min_x);
        let max_x = jmath::floor_double(bb.max_x + 1.0);
        let min_y = jmath::floor_double(bb.min_y).max(0);
        let max_y = jmath::floor_double(bb.max_y + 1.0).min(256);
        let min_z = jmath::floor_double(bb.min_z);
        let max_z = jmath::floor_double(bb.max_z + 1.0);
        for x in min_x..max_x {
            for y in min_y..max_y {
                for z in min_z..max_z {
                    let block_state = self.get_block(x, y, z);
                    if matches!(blocks::block_id(block_state), 8 | 9) {
                        let meta = blocks::meta(block_state);
                        let level = if meta >= 8 { 0 } else { meta };
                        let surface_y = (y + 1) as f64 - ((level as f64 + 1.0) / 9.0);
                        // Exact vanilla `World.handleMaterialAcceleration` (`World.java:1480`):
                        // `if ((double)l >= d0)` where `l = floor(bb.maxY + 1.0)` (catches shallow meta 5..7!).
                        if (max_y as f64) >= surface_y {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn is_in_lava(&self, bb: Aabb) -> bool {
        any_block_id_in_aabb(self, bb, |id| matches!(id, 10 | 11))
    }

    fn is_any_liquid(&self, bb: Aabb) -> bool {
        any_block_id_in_aabb(self, bb, |id| matches!(id, 8..=11))
    }

    #[inline]
    fn is_on_ladder(&self, x: i32, y: i32, z: i32) -> bool {
        matches!(blocks::block_id(self.get_block(x, y, z)), 65 | 106)
    }

    fn is_in_web(&self, bb: Aabb) -> bool {
        any_block_id_in_aabb(self, bb, |id| id == 30)
    }

    #[inline]
    fn is_soul_sand_at(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        Some(blocks::block_id(self.get_block(x, y, z)) == 88)
    }

    #[inline]
    fn is_normal_cube_at(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        let block_state = self.get_block(x, y, z);
        Some(crate::interactions::is_normal_cube(block_state))
    }

    #[inline]
    fn is_air_at(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        Some(self.get_block(x, y, z) == blocks::AIR)
    }

    #[inline]
    fn is_fence_like_at(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        Some(matches!(
            blocks::block_id(self.get_block(x, y, z)),
            85 | 107 | 113 | 139 | 183..=192
        ))
    }

    fn water_flow_vector_in_aabb(&self, bb: Aabb) -> Option<(f64, f64, f64)> {
        // Exact `World.handleMaterialAcceleration` (`World.java:1454-1495`) +
        // `BlockLiquid.getFlowVector` (`BlockLiquid.java:130-162`):
        // - Respects liquid surface height `(y + 1) - (level + 1) / 9.0`
        // - Excludes `Material.ice` (`79`) and water (`8 | 9`) in `isBlockSolid` (`BlockLiquid.java:75-84`)
        // - Normalizes each block's `getFlowVector` BEFORE accumulating (and normalizes before
        //   adding `-6.0` on falling water `meta >= 8` per-block)
        let effective_decay = |x: i32, y: i32, z: i32| -> i32 {
            let block_state = self.get_block(x, y, z);
            if !matches!(blocks::block_id(block_state), 8 | 9) {
                return -1;
            }
            let m = blocks::meta(block_state) as i32;
            if m >= 8 { 0 } else { m }
        };
        let is_block_solid_for_water = |x: i32, y: i32, z: i32| -> bool {
            let block_state = self.get_block(x, y, z);
            let id = blocks::block_id(block_state);
            if matches!(id, 8 | 9 | 79) {
                return false;
            }
            crate::interactions::is_material_solid(block_state)
        };
        let min_x = jmath::floor_double(bb.min_x);
        let max_x = jmath::floor_double(bb.max_x + 1.0);
        let min_y = jmath::floor_double(bb.min_y).max(0);
        let max_y = jmath::floor_double(bb.max_y + 1.0).min(256);
        let min_z = jmath::floor_double(bb.min_z);
        let max_z = jmath::floor_double(bb.max_z + 1.0);
        let mut vx = 0.0f64;
        let mut vy = 0.0f64;
        let mut vz = 0.0f64;
        let mut any = false;
        for x in min_x..max_x {
            for y in min_y..max_y {
                for z in min_z..max_z {
                    let block_state = self.get_block(x, y, z);
                    if !matches!(blocks::block_id(block_state), 8 | 9) {
                        continue;
                    }
                    let meta = blocks::meta(block_state);
                    let level = if meta >= 8 { 0 } else { meta };
                    let surface_y = (y + 1) as f64 - ((level as f64 + 1.0) / 9.0);
                    if (max_y as f64) < surface_y {
                        continue;
                    }
                    let decay = level as i32;
                    any = true;

                    let mut bx = 0.0f64;
                    let mut by = 0.0f64;
                    let mut bz = 0.0f64;
                    for (dx, dz) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
                        let nx = x + dx;
                        let nz = z + dz;
                        let nd = effective_decay(nx, y, nz);
                        if nd < 0 {
                            if !crate::fluid_and_crops::material_blocks_movement(
                                self.get_block(nx, y, nz),
                            ) {
                                let bd = effective_decay(nx, y - 1, nz);
                                if bd >= 0 {
                                    let diff = bd - (decay - 8);
                                    bx += (dx * diff) as f64;
                                    bz += (dz * diff) as f64;
                                }
                            }
                        } else {
                            let diff = nd - decay;
                            bx += (dx * diff) as f64;
                            bz += (dz * diff) as f64;
                        }
                    }
                    if meta >= 8 {
                        let side_solid = [(0, -1), (0, 1), (-1, 0), (1, 0)].iter().any(|&(dx, dz)| {
                            is_block_solid_for_water(x + dx, y, z + dz)
                                || is_block_solid_for_water(x + dx, y + 1, z + dz)
                        });
                        if side_solid {
                            let blen = (bx * bx + by * by + bz * bz).sqrt();
                            if blen > 0.0 {
                                bx /= blen;
                                by /= blen;
                                bz /= blen;
                            }
                            by -= 6.0;
                        }
                    }
                    // BlockLiquid.getFlowVector normalizes each block's vector before returning.
                    let blen = (bx * bx + by * by + bz * bz).sqrt();
                    if blen > 0.0 {
                        vx += bx / blen;
                        vy += by / blen;
                        vz += bz / blen;
                    }
                }
            }
        }
        if any {
            let len = (vx * vx + vy * vy + vz * vz).sqrt();
            // Exact vanilla `Vec3.normalize()` threshold (`1.0e-4`) so canceling flow noise never amplifies.
            if len >= 1.0e-4 {
                return Some((vx / len, vy / len, vz / len));
            }
        }
        Some((0.0, 0.0, 0.0))
    }
}

/// Exact vanilla 1.8.9 `BoatWorld` bridge for [`ClientWorld`] (`EntityBoat.onUpdate`):
/// - `is_aabb_in_water` mirrors `World.isAABBInMaterial(bb, Material.water)`
/// - `collect_block_aabbs` uses `is_boat = true` so lily pads (`111`) do not block boats
/// - `is_fragile_boat_obstacle` matches `Blocks.snow_layer` (`78`) & `Blocks.waterlily` (`111`)
impl valkyria_physics::vehicles::BoatWorld for ClientWorld {
    fn is_aabb_in_water(&self, bb: VehicleAabb) -> bool {
        let aabb = Aabb::from_raw(
            bb.min_x, bb.min_y, bb.min_z, bb.max_x, bb.max_y, bb.max_z,
        );
        any_block_id_in_aabb(self, aabb, |id| matches!(id, 8 | 9))
    }

    fn collect_block_aabbs(&self, query: VehicleAabb, out: &mut Vec<VehicleAabb>) {
        let q = Aabb::from_raw(
            query.min_x,
            query.min_y,
            query.min_z,
            query.max_x,
            query.max_y,
            query.max_z,
        );
        if q.has_nan() {
            return;
        }
        let min_x = jmath::floor_double(q.min_x);
        let max_x = jmath::floor_double(q.max_x + 1.0);
        let min_y = jmath::floor_double(q.min_y - 1.0).max(0);
        let max_y = jmath::floor_double(q.max_y + 1.0).min(256);
        let min_z = jmath::floor_double(q.min_z);
        let max_z = jmath::floor_double(q.max_z + 1.0);
        if min_y >= max_y {
            return;
        }
        let mut scratch = Vec::new();
        for x in min_x..max_x {
            let cx = x >> 4;
            let lx = (x & 15) as usize;
            for z in min_z..max_z {
                let cz = z >> 4;
                let Some(chunk) = self.chunks.get(&ChunkPos::new(cx, cz)) else {
                    continue;
                };
                let lz = (z & 15) as usize;
                for y in min_y..max_y {
                    let state = chunk.get_block(lx, y as usize, lz);
                    if state == blocks::AIR {
                        continue;
                    }
                    push_block_collision_aabbs_for_entity(
                        self,
                        x,
                        y,
                        z,
                        state,
                        q,
                        true,
                        &mut scratch,
                    );
                }
            }
        }
        out.extend(scratch.into_iter().map(|b| {
            VehicleAabb::new(b.min_x, b.min_y, b.min_z, b.max_x, b.max_y, b.max_z)
        }));
    }

    #[inline]
    fn is_fragile_boat_obstacle(&self, x: i32, y: i32, z: i32) -> bool {
        crate::block_registry::is_fragile_boat_obstacle_id(blocks::block_id(
            self.get_block(x, y, z),
        ))
    }
}

/// Returns whether a 1.8.9 block state is selectable by normal block raycasts
/// (non-air, non-liquid, non-fire `BlockFire.isCollidable() == false`, and non-moving-piston
/// `BlockPistonMoving.collisionRayTrace() == null`).
#[inline]
fn is_selectable_block(state: u16) -> bool {
    if state == blocks::AIR {
        return false;
    }
    let props = block_props(state);
    props.id != 0 && props.id != 36 && props.id != 51 && props.shape != BlockShape::Liquid
}

/// Exact vanilla 1.8.9 `Block.collisionRayTrace` (`Vec3.getIntermediateWith{X,Y,Z}Value`)
/// ray segment (`t in [0.0, max_dist]`) vs AABB face intersection.
///
/// Tests all 6 faces of `bb` and returns the nearest face intersection with `t in [0.0, max_dist]`.
/// When `origin` starts strictly inside `bb` (e.g. inside cobwebs, tallgrass, vines, ladders,
/// portals, signs, banners, or open doors), negative entry intersections are skipped and the
/// positive **exit** face intersection (`t_exit > 0.0`) is returned, matching vanilla 1.8.9 so
/// `block_dist > 0.0` and entities within `t_exit` remain hittable.
fn ray_intersect_aabb(
    origin: [f64; 3],
    dir: [f64; 3],
    max_dist: f64,
    bb: Aabb,
) -> Option<(f64, Face)> {
    const DIR_EPS: f64 = 1e-12;
    const BOUNDS_EPS: f64 = 1e-12;
    let mut best: Option<(f64, Face)> = None;

    let mut consider = |t: f64, face: Face| {
        if t < 0.0 || t > max_dist {
            return;
        }
        if best.is_none_or(|(best_t, _)| t < best_t) {
            best = Some((t, face));
        }
    };

    // X planes: min_x (West), max_x (East)
    if dir[0].abs() >= DIR_EPS {
        let inv_x = 1.0 / dir[0];
        for (plane_x, face) in [(bb.min_x, Face::West), (bb.max_x, Face::East)] {
            let t = (plane_x - origin[0]) * inv_x;
            if t >= 0.0 && t <= max_dist {
                let y = origin[1] + dir[1] * t;
                let z = origin[2] + dir[2] * t;
                if y >= bb.min_y - BOUNDS_EPS
                    && y <= bb.max_y + BOUNDS_EPS
                    && z >= bb.min_z - BOUNDS_EPS
                    && z <= bb.max_z + BOUNDS_EPS
                {
                    consider(t, face);
                }
            }
        }
    }

    // Y planes: min_y (Down), max_y (Up)
    if dir[1].abs() >= DIR_EPS {
        let inv_y = 1.0 / dir[1];
        for (plane_y, face) in [(bb.min_y, Face::Down), (bb.max_y, Face::Up)] {
            let t = (plane_y - origin[1]) * inv_y;
            if t >= 0.0 && t <= max_dist {
                let x = origin[0] + dir[0] * t;
                let z = origin[2] + dir[2] * t;
                if x >= bb.min_x - BOUNDS_EPS
                    && x <= bb.max_x + BOUNDS_EPS
                    && z >= bb.min_z - BOUNDS_EPS
                    && z <= bb.max_z + BOUNDS_EPS
                {
                    consider(t, face);
                }
            }
        }
    }

    // Z planes: min_z (North), max_z (South)
    if dir[2].abs() >= DIR_EPS {
        let inv_z = 1.0 / dir[2];
        for (plane_z, face) in [(bb.min_z, Face::North), (bb.max_z, Face::South)] {
            let t = (plane_z - origin[2]) * inv_z;
            if t >= 0.0 && t <= max_dist {
                let x = origin[0] + dir[0] * t;
                let y = origin[1] + dir[1] * t;
                if x >= bb.min_x - BOUNDS_EPS
                    && x <= bb.max_x + BOUNDS_EPS
                    && y >= bb.min_y - BOUNDS_EPS
                    && y <= bb.max_y + BOUNDS_EPS
                {
                    consider(t, face);
                }
            }
        }
    }

    best
}

/// Variant of World.rayTraceBlocks used by a particular interaction.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BlockRayMode {
    Selection,
    /// Empty buckets and similar items can select fluid sources.
    FluidSource,
    /// Full buckets ignore liquids and blocks without collision boxes.
    CollisionOnly,
}

/// Test a single visited voxel.
fn raycast_voxel_block(
    world: &impl BlockStateLookup,
    vx: i32,
    vy: i32,
    vz: i32,
    origin: [f64; 3],
    dir: [f64; 3],
    max_dist: f64,
    mode: BlockRayMode,
) -> Option<BlockHit> {
    let state = world.lookup_block_state(vx, vy, vz);
    let id = blocks::block_id(state);
    let meta = blocks::meta(state);
    let liquid = matches!(id, 8..=11);
    if liquid {
        if mode != BlockRayMode::FluidSource || meta != 0 {
            return None;
        }
    } else if !is_selectable_block(state)
        // A single snow layer has a non-null, zero-height collision box.
        // World.rayTraceBlocks still uses its 1/8-high selection outline.
        || (mode == BlockRayMode::CollisionOnly
            && ((!block_props(state).solid_collision && id != 78)
                || (matches!(id, 107 | 183..=187) && meta & 4 != 0)))
    {
        return None;
    }

    let hit = match id {
        // Cacti have inset collision and outline boxes, but their ray uses the whole voxel.
        // Liquid sources also occupy the whole voxel for the bucket ray.
        8..=11 | 81 => {
            let (x, y, z) = (f64::from(vx), f64::from(vy), f64::from(vz));
            ray_intersect_aabb(origin, dir, max_dist, Aabb::new(x, y, z, x + 1., y + 1., z + 1.))
        }
        // BlockStairs.collisionRayTrace selects six half-size octants, including
        // their interior faces. The movement boxes still account for corner stairs.
        53 | 67 | 108 | 109 | 114 | 128 | 134 | 135 | 136 | 156 | 163 | 164 | 180 => {
            let mut best: Option<(f64, Face)> = None;
            for cell in 0u8..8 {
                let raised = match meta & 3 {
                    0 => cell & 1 != 0, // east
                    1 => cell & 1 == 0,
                    2 => cell & 2 != 0, // south
                    _ => cell & 2 == 0,
                };
                if cell & 4 != meta & 4 && !raised {
                    continue;
                }
                let x = f64::from(vx) + f64::from(cell & 1) * 0.5;
                let y = f64::from(vy) + f64::from(cell >> 2) * 0.5;
                let z = f64::from(vz) + f64::from((cell >> 1) & 1) * 0.5;
                let bb = Aabb::new(x, y, z, x + 0.5, y + 0.5, z + 0.5);
                if let Some(cand) = ray_intersect_aabb(origin, dir, max_dist, bb)
                    && cand.0 < max_dist && best.is_none_or(|b| cand.0 < b.0)
                {
                    best = Some(cand);
                }
            }
            best
        }
        _ => {
            let bb = crate::block_shapes::selection_bounds_for_block(world, vx, vy, vz, state)?;
            ray_intersect_aabb(origin, dir, max_dist, bb)
        }
    };

    hit.map(|(t, face)| BlockHit {
        pos: BlockPos::new(vx, vy, vz),
        face,
        hit_pos: [
            origin[0] + dir[0] * t,
            origin[1] + dir[1] * t,
            origin[2] + dir[2] * t,
        ],
        distance: t,
    })
}

/// Casts a ray through `world` using Amanatides & Woo 3D voxel DDA with exact sub-block
/// selection AABB intersection (`Block.collisionRayTrace`).
///
/// `dir` does not need to be normalized; it is normalized internally so `hit.distance`
/// is always exact Euclidean distance from `origin` (capped at `max_dist`).
/// Air, liquid blocks (water / lava), fire (`51`), and empty sub-voxel regions of non-full
/// blocks (slabs, stairs, carpets, fences, torches, flowers, open doors, etc.) are traversed
/// without stopping.
pub fn raycast_blocks(
    world: &impl BlockStateLookup,
    origin: [f64; 3],
    dir: [f64; 3],
    max_dist: f64,
) -> Option<BlockHit> {
    raycast_blocks_with_mode(world, origin, dir, max_dist, BlockRayMode::Selection)
}

pub fn raycast_blocks_with_mode(
    world: &impl BlockStateLookup,
    origin: [f64; 3],
    dir: [f64; 3],
    max_dist: f64,
    mode: BlockRayMode,
) -> Option<BlockHit> {
    if !max_dist.is_finite()
        || max_dist <= 0.0
        || !origin[0].is_finite()
        || !origin[1].is_finite()
        || !origin[2].is_finite()
    {
        return None;
    }

    let len_sq = dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2];
    if !len_sq.is_finite() || len_sq <= 1e-18 {
        return None;
    }
    let inv_len = 1.0 / len_sq.sqrt();
    let dx = dir[0] * inv_len;
    let dy = dir[1] * inv_len;
    let dz = dir[2] * inv_len;
    let unit_dir = [dx, dy, dz];

    let mut vx = jmath::floor_double(origin[0]);
    let mut vy = jmath::floor_double(origin[1]);
    let mut vz = jmath::floor_double(origin[2]);

    // Check starting voxel against its actual sub-block selection bounds first.
    if let Some(hit) = raycast_voxel_block(world, vx, vy, vz, origin, unit_dir, max_dist, mode) {
        return Some(hit);
    }

    let (step_x, t_delta_x, mut t_max_x) = if dx > 0.0 {
        (1, 1.0 / dx, ((vx as f64 + 1.0) - origin[0]) / dx)
    } else if dx < 0.0 {
        (-1, -1.0 / dx, ((vx as f64) - origin[0]) / dx)
    } else {
        (0, f64::INFINITY, f64::INFINITY)
    };

    let (step_y, t_delta_y, mut t_max_y) = if dy > 0.0 {
        (1, 1.0 / dy, ((vy as f64 + 1.0) - origin[1]) / dy)
    } else if dy < 0.0 {
        (-1, -1.0 / dy, ((vy as f64) - origin[1]) / dy)
    } else {
        (0, f64::INFINITY, f64::INFINITY)
    };

    let (step_z, t_delta_z, mut t_max_z) = if dz > 0.0 {
        (1, 1.0 / dz, ((vz as f64 + 1.0) - origin[2]) / dz)
    } else if dz < 0.0 {
        (-1, -1.0 / dz, ((vz as f64) - origin[2]) / dz)
    } else {
        (0, f64::INFINITY, f64::INFINITY)
    };

    loop {
        let t_hit = if t_max_x <= t_max_y && t_max_x <= t_max_z {
            let t = t_max_x;
            vx += step_x;
            t_max_x += t_delta_x;
            t
        } else if t_max_y <= t_max_z {
            let t = t_max_y;
            vy += step_y;
            t_max_y += t_delta_y;
            t
        } else {
            let t = t_max_z;
            vz += step_z;
            t_max_z += t_delta_z;
            t
        };

        if t_hit > max_dist {
            return None;
        }

        // Early exit if ray has left the 0..256 build height and is moving away from it.
        if (vy >= 256 && dy >= 0.0) || (vy < 0 && dy <= 0.0) {
            return None;
        }

        if let Some(hit) = raycast_voxel_block(world, vx, vy, vz, origin, unit_dir, max_dist, mode) {
            return Some(hit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use valkyria_physics::{
        DEFAULT_SLIPPERINESS, ICE_SLIPPERINESS, PlayerInput, PlayerPhysicsState, SLIME_SLIPPERINESS,
    };

    fn flat_stone_world(y: i32, radius: i32) -> ClientWorld {
        let mut world = ClientWorld::new();
        for z in -radius..=radius {
            for x in -radius..=radius {
                world.set_block(x, y, z, blocks::STONE);
            }
        }
        world
    }

    #[test]
    fn player_walk_and_jump_on_client_world() {
        let world = flat_stone_world(63, 16);
        let mut player = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);

        // Settle onto ground.
        for _ in 0..3 {
            player.tick(PlayerInput::default(), &world);
        }
        assert!(player.on_ground);
        assert!((player.pos_y - 64.0).abs() < 1e-9);

        // Walk forward (+Z at yaw = 0) for 10 ticks.
        let walk = PlayerInput {
            forward: true,
            ..Default::default()
        };
        let start_z = player.pos_z;
        for _ in 0..10 {
            player.tick(walk, &world);
        }
        assert!(player.on_ground);
        assert!((player.pos_y - 64.0).abs() < 1e-9);
        assert!(
            player.pos_z > start_z + 1.0,
            "expected forward walking displacement, got z={}",
            player.pos_z
        );

        // Jump and verify apex ~1.2522 above ground and clean landing back at 64.0.
        let mut max_y = player.pos_y;
        player.tick(
            PlayerInput {
                jump: true,
                ..Default::default()
            },
            &world,
        );
        assert!(!player.on_ground);
        for _ in 0..20 {
            player.tick(PlayerInput::default(), &world);
            if player.pos_y > max_y {
                max_y = player.pos_y;
            }
        }
        assert!(
            (max_y - 65.2522).abs() < 0.01,
            "expected vanilla 1.8.9 jump apex ~65.2522, got {max_y}"
        );
        assert!(player.on_ground);
        assert!((player.pos_y - 64.0).abs() < 1e-9);
    }

    #[test]
    fn slab_step_up_and_top_slab_collision() {
        let mut world = flat_stone_world(63, 8);
        // Bottom stone slab at (0, 64, 2) -> height 0.5 (within player 0.6 step_height).
        world.set_block(0, 64, 2, 44 << 4);
        // Top stone slab at (0, 64, 5) -> y in 64.5..65.0 (cannot step up 1.0 directly).
        world.set_block(0, 64, 5, (44 << 4) | 8);

        let mut player = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
        for _ in 0..3 {
            player.tick(PlayerInput::default(), &world);
        }
        assert!(player.on_ground);

        // Walk forward (+Z) onto the bottom slab.
        let walk = PlayerInput {
            forward: true,
            ..Default::default()
        };
        for _ in 0..12 {
            player.tick(walk, &world);
        }
        assert!(player.on_ground);
        assert!(
            (player.pos_y - 64.5).abs() < 1e-9,
            "expected player to step onto 0.5-tall bottom slab, pos_y={}",
            player.pos_y
        );

        // Verify top slab AABB is strictly 64.5..65.0.
        let mut boxes = Vec::new();
        world.collect_block_aabbs(Aabb::from_raw(0.1, 64.0, 5.1, 0.9, 65.5, 5.9), &mut boxes);
        let top_slab = boxes
            .iter()
            .find(|b| b.min_z == 5.0 && b.max_z == 6.0)
            .expect("expected top slab AABB");
        assert_eq!(top_slab.min_y, 64.5);
        assert_eq!(top_slab.max_y, 65.0);
    }

    #[test]
    fn soul_sand_carpet_and_snow_layer_heights() {
        let mut world = flat_stone_world(63, 8);
        // Soul sand at (0, 64, 0) -> top at 64.875.
        world.set_block(0, 64, 0, 88 << 4);
        // Carpet at (2, 64, 0) -> top at 64.0625.
        world.set_block(2, 64, 0, 171 << 4);
        // Snow layer meta 0 (no collision) at (4, 64, 0).
        world.set_block(4, 64, 0, 78 << 4);
        // Snow layer meta 3 (height 3 * 0.125 = 0.375) at (6, 64, 0).
        world.set_block(6, 64, 0, (78 << 4) | 3);

        // Player drops onto soul sand -> settles at y = 64.875.
        let mut p_soul = PlayerPhysicsState::new(0.5, 65.5, 0.5, 0.0, 0.0);
        for _ in 0..15 {
            p_soul.tick(PlayerInput::default(), &world);
        }
        assert!(p_soul.on_ground);
        assert!((p_soul.pos_y - 64.875).abs() < 1e-9, "got {}", p_soul.pos_y);

        // Player drops onto carpet -> settles at y = 64.0625.
        let mut p_carpet = PlayerPhysicsState::new(2.5, 65.0, 0.5, 0.0, 0.0);
        for _ in 0..15 {
            p_carpet.tick(PlayerInput::default(), &world);
        }
        assert!(p_carpet.on_ground);
        assert!(
            (p_carpet.pos_y - 64.0625).abs() < 1e-9,
            "got {}",
            p_carpet.pos_y
        );

        // Player drops through meta-0 snow layer onto stone below -> settles at y = 64.0.
        let mut p_snow0 = PlayerPhysicsState::new(4.5, 65.0, 0.5, 0.0, 0.0);
        for _ in 0..15 {
            p_snow0.tick(PlayerInput::default(), &world);
        }
        assert!(p_snow0.on_ground);
        assert!((p_snow0.pos_y - 64.0).abs() < 1e-9, "got {}", p_snow0.pos_y);

        // Player drops onto meta-3 snow layer -> settles at y = 64.375.
        let mut p_snow3 = PlayerPhysicsState::new(6.5, 65.0, 0.5, 0.0, 0.0);
        for _ in 0..15 {
            p_snow3.tick(PlayerInput::default(), &world);
        }
        assert!(p_snow3.on_ground);
        assert!(
            (p_snow3.pos_y - 64.375).abs() < 1e-9,
            "got {}",
            p_snow3.pos_y
        );
    }

    #[test]
    fn fence_height_1_5_blocks_jump_and_supports_standing_from_above() {
        let mut world = flat_stone_world(63, 8);
        // Row of oak fences (85) at y = 64, z = 2 (top at y = 65.5).
        for x in -2..=2 {
            world.set_block(x, 64, 2, 85 << 4);
        }

        // Player standing directly above fence at y = 66.0 falls and lands at y = 65.5!
        // This exercises the `min_y = floor(query.min_y - 1.0)` 1.8.9 bounds check because
        // once standing at y = 65.5, the fence block itself is at y = 64.
        let mut on_fence = PlayerPhysicsState::new(0.5, 66.0, 2.5, 0.0, 0.0);
        for _ in 0..15 {
            on_fence.tick(PlayerInput::default(), &world);
        }
        assert!(on_fence.on_ground);
        assert!(
            (on_fence.pos_y - 65.5).abs() < 1e-9,
            "expected player to stand on 1.5-tall fence at y=65.5, got {}",
            on_fence.pos_y
        );

        // Player trying to jump over the fence from y = 64.0 cannot clear 1.5 height.
        let mut jumper = PlayerPhysicsState::new(0.5, 64.0, 1.2, 0.0, 0.0);
        for _ in 0..3 {
            jumper.tick(PlayerInput::default(), &world);
        }
        for _ in 0..20 {
            jumper.tick(
                PlayerInput {
                    forward: true,
                    jump: true,
                    ..Default::default()
                },
                &world,
            );
        }
        // Thin fence bar occupies z in 2.375..2.625, so player (half-width 0.3) presses up to
        // 2.075 without ever clearing the 1.5-tall fence.
        assert!(
            jumper.pos_z <= 2.075 + 1e-6 && jumper.pos_z > 1.9,
            "1.5-tall thin fence must allow approaching to ~2.075 while blocking jump-over, got pos_z={}",
            jumper.pos_z
        );
    }

    #[test]
    fn stairs_bottom_and_upside_down_collision_boxes() {
        let mut world = ClientWorld::new();
        // Normal oak stairs facing East (meta = 0): base 0..0.5, upper step on +X (0.5..1.0).
        world.set_block(0, 64, 0, 53 << 4);
        // Upside-down oak stairs facing North (meta = 4 | 3 = 7): base 0.5..1.0, lower step on -Z (0.0..0.5).
        world.set_block(2, 64, 0, (53 << 4) | 7);

        let mut boxes = Vec::new();
        world.collect_block_aabbs(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 65.0, 1.0), &mut boxes);
        assert_eq!(boxes.len(), 2);
        assert!(boxes.contains(&Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 64.5, 1.0)));
        assert!(boxes.contains(&Aabb::from_raw(0.5, 64.5, 0.0, 1.0, 65.0, 1.0)));

        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(2.0, 64.0, 0.0, 3.0, 65.0, 1.0), &mut boxes);
        assert_eq!(boxes.len(), 2);
        assert!(boxes.contains(&Aabb::from_raw(2.0, 64.5, 0.0, 3.0, 65.0, 1.0)));
        assert!(boxes.contains(&Aabb::from_raw(2.0, 64.0, 0.0, 3.0, 64.5, 0.5)));
    }

    #[test]
    fn water_lava_web_ladder_slipperiness_and_chunk_loaded() {
        let mut world = flat_stone_world(63, 4);
        world.set_block(0, 64, 0, 9 << 4); // water
        world.set_block(0, 65, 0, 8 << 4); // flowing water
        world.set_block(2, 64, 0, 11 << 4); // lava
        world.set_block(4, 64, 0, 30 << 4); // cobweb
        world.set_block(6, 64, 0, (65 << 4) | 2); // ladder
        world.set_block(6, 65, 0, 106 << 4); // vine
        world.set_block(1, 63, 0, 79 << 4); // ice
        world.set_block(3, 63, 0, 165 << 4); // slime

        // Water detection (both direct and via PlayerPhysicsState::tick).
        let water_query = Aabb::from_raw(0.2, 64.1, 0.2, 0.8, 64.9, 0.8);
        assert!(world.is_in_water(water_query));
        assert!(!world.is_in_lava(water_query));
        assert!(!world.is_in_water(Aabb::from_raw(1.0, 64.0, 0.0, 2.0, 65.0, 1.0)));

        let mut swimmer = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
        swimmer.tick(PlayerInput::default(), &world);
        assert!(swimmer.in_water);

        // Lava detection.
        assert!(world.is_in_lava(Aabb::from_raw(2.2, 64.1, 0.2, 2.8, 64.9, 0.8)));

        // Cobweb detection.
        assert!(world.is_in_web(Aabb::from_raw(4.2, 64.1, 0.2, 4.8, 64.9, 0.8)));
        assert!(!world.is_in_web(Aabb::from_raw(0.2, 64.1, 0.2, 0.8, 64.9, 0.8)));

        // Ladder & vine detection.
        assert!(world.is_on_ladder(6, 64, 0));
        assert!(world.is_on_ladder(6, 65, 0));
        assert!(!world.is_on_ladder(0, 64, 0));

        // Slipperiness.
        assert_eq!(world.block_slipperiness(0, 63, 0), DEFAULT_SLIPPERINESS);
        assert_eq!(world.block_slipperiness(1, 63, 0), ICE_SLIPPERINESS);
        assert_eq!(world.block_slipperiness(3, 63, 0), SLIME_SLIPPERINESS);

        // Chunk loaded check.
        assert!(world.is_chunk_loaded(0, 0));
        assert!(!world.is_chunk_loaded(1024, -1024));
    }

    #[test]
    fn raycast_hits_all_six_faces_accurately() {
        let mut world = ClientWorld::new();
        let target = BlockPos::new(10, 64, -5);
        world.set_block(target.x, target.y, target.z, blocks::STONE);

        // Put water in front of the West face to ensure liquids are skipped.
        world.set_block(target.x - 1, target.y, target.z, blocks::WATER);
        world.set_block(target.x - 2, target.y, target.z, 10 << 4); // flowing lava

        let cases = [
            // (origin, dir, expected_face, expected_hit_pos, expected_dist)
            (
                [6.5, 64.5, -4.5],
                [1.0, 0.0, 0.0],
                Face::West,
                [10.0, 64.5, -4.5],
                3.5,
            ),
            (
                [14.5, 64.5, -4.5],
                [-1.0, 0.0, 0.0],
                Face::East,
                [11.0, 64.5, -4.5],
                3.5,
            ),
            (
                [10.5, 60.5, -4.5],
                [0.0, 1.0, 0.0],
                Face::Down,
                [10.5, 64.0, -4.5],
                3.5,
            ),
            (
                [10.5, 68.5, -4.5],
                [0.0, -1.0, 0.0],
                Face::Up,
                [10.5, 65.0, -4.5],
                3.5,
            ),
            (
                [10.5, 64.5, -8.5],
                [0.0, 0.0, 1.0],
                Face::North,
                [10.5, 64.5, -5.0],
                3.5,
            ),
            (
                [10.5, 64.5, -0.5],
                [0.0, 0.0, -1.0],
                Face::South,
                [10.5, 64.5, -4.0],
                3.5,
            ),
        ];

        for (origin, dir, expected_face, expected_hit, expected_dist) in cases {
            let hit = raycast_blocks(&world, origin, dir, 6.0)
                .unwrap_or_else(|| panic!("expected hit on {expected_face:?}"));
            assert_eq!(hit.pos, target);
            assert_eq!(hit.face, expected_face);
            assert!(
                (hit.distance - expected_dist).abs() < 1e-9,
                "face={expected_face:?}: got dist={}, expected {expected_dist}",
                hit.distance
            );
            for i in 0..3 {
                assert!(
                    (hit.hit_pos[i] - expected_hit[i]).abs() < 1e-9,
                    "face={expected_face:?} axis={i}: got {}, expected {}",
                    hit.hit_pos[i],
                    expected_hit[i]
                );
            }
        }

        // Max distance too short misses.
        assert!(raycast_blocks(&world, [6.5, 64.5, -4.5], [1.0, 0.0, 0.0], 3.49).is_none());

        // Diagonal unnormalized ray hits expected face and reports true Euclidean distance.
        let diag_origin = [7.5, 64.5, -7.5];
        let diag_dir = [3.0, 0.0, 3.0]; // unnormalized 45-deg toward (10.5, 64.5, -4.5)
        let diag_hit = raycast_blocks(&world, diag_origin, diag_dir, 10.0)
            .expect("expected diagonal ray hit");
        assert_eq!(diag_hit.pos, target);
        assert!(matches!(diag_hit.face, Face::West | Face::North));
        let expected_diag_dist = (2.5_f64 * 2.5 + 2.5 * 2.5).sqrt();
        assert!((diag_hit.distance - expected_diag_dist).abs() < 1e-9);

        // Zero direction and non-positive max_dist return None.
        assert!(raycast_blocks(&world, [0.5, 64.5, 0.5], [0.0, 0.0, 0.0], 5.0).is_none());
        assert!(raycast_blocks(&world, [6.5, 64.5, -4.5], [1.0, 0.0, 0.0], 0.0).is_none());
    }

    #[test]
    fn non_solid_blocks_skipped_in_collision_and_ladder_climb_works() {
        let mut world = flat_stone_world(63, 6);
        // Place torch (50), tallgrass (31), water (9), and open fence gate (107 | 4).
        world.set_block(1, 64, 0, 50 << 4);
        world.set_block(2, 64, 0, (31 << 4) | 1);
        world.set_block(3, 64, 0, blocks::WATER);
        world.set_block(4, 64, 0, (107 << 4) | 4);

        let mut boxes = Vec::new();
        world.collect_block_aabbs(Aabb::from_raw(0.5, 64.0, -0.5, 4.5, 65.5, 0.5), &mut boxes);
        assert!(
            boxes.is_empty(),
            "non-solid blocks should yield no collision AABBs, got {boxes:?}"
        );

        // Torch is still selectable by block raycast.
        let torch_hit = raycast_blocks(&world, [0.5, 64.5, 0.5], [1.0, 0.0, 0.0], 5.0)
            .expect("torch should be raycast-selectable");
        assert_eq!(torch_hit.pos, BlockPos::new(1, 64, 0));
        assert_eq!(torch_hit.face, Face::West);

        // Ladder climbing: stone wall at z = 3, ladders facing North (meta = 2, attached to +Z wall) at z = 2.
        for y in 64..=67 {
            world.set_block(0, y, 3, blocks::STONE);
            world.set_block(0, y, 2, (65 << 4) | 2);
        }
        let mut climber = PlayerPhysicsState::new(0.5, 64.0, 2.5, 0.0, 0.0);
        for _ in 0..15 {
            climber.tick(
                PlayerInput {
                    forward: true,
                    ..Default::default()
                },
                &world,
            );
        }
        assert!(
            climber.pos_y > 65.2,
            "expected player pushing into ladder to climb upward, pos_y={}",
            climber.pos_y
        );
    }

    #[test]
    fn exact_189_non_full_block_collision_aabbs() {
        let mut world = ClientWorld::new();
        // Repeater (93): height 0.125
        world.set_block(0, 64, 0, 93 << 4);
        // Chest (54): 0.0625..0.9375, height 0.875
        world.set_block(2, 64, 0, 54 << 4);
        // End portal frame with eye (120 | 4): 2 AABBs
        world.set_block(4, 64, 0, (120 << 4) | 4);
        // Trapdoor closed bottom (96 | 0) and open North (96 | 4)
        world.set_block(6, 64, 0, 96 << 4);
        world.set_block(8, 64, 0, (96 << 4) | 4);
        // Cake with 2 bites (92 | 2): min_x = 5/16 = 0.3125
        world.set_block(10, 64, 0, (92 << 4) | 2);

        let mut boxes = Vec::new();
        world.collect_block_aabbs(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 65.0, 1.0), &mut boxes);
        assert_eq!(boxes, vec![Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 64.125, 1.0)]);

        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(2.0, 64.0, 0.0, 3.0, 65.0, 1.0), &mut boxes);
        assert_eq!(
            boxes,
            vec![Aabb::from_raw(2.0625, 64.0, 0.0625, 2.9375, 64.875, 0.9375)]
        );

        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(4.0, 64.0, 0.0, 5.0, 65.0, 1.0), &mut boxes);
        assert_eq!(boxes.len(), 2);
        assert!(boxes.contains(&Aabb::from_raw(4.0, 64.0, 0.0, 5.0, 64.8125, 1.0)));
        assert!(boxes.contains(&Aabb::from_raw(4.3125, 64.8125, 0.3125, 4.6875, 65.0, 0.6875)));

        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(6.0, 64.0, 0.0, 7.0, 65.0, 1.0), &mut boxes);
        assert_eq!(boxes, vec![Aabb::from_raw(6.0, 64.0, 0.0, 7.0, 64.1875, 1.0)]);

        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(8.0, 64.0, 0.0, 9.0, 65.0, 1.0), &mut boxes);
        assert_eq!(boxes, vec![Aabb::from_raw(8.0, 64.0, 0.8125, 9.0, 65.0, 1.0)]);

        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(10.0, 64.0, 0.0, 11.0, 65.0, 1.0), &mut boxes);
        assert_eq!(
            boxes,
            vec![Aabb::from_raw(10.3125, 64.0, 0.0625, 10.9375, 64.5, 0.9375)]
        );
    }

    #[test]
    fn doors_open_and_closed_collision_all_7_types() {
        for door_id in [64u16, 71, 193, 194, 195, 196, 197] {
            let mut world = flat_stone_world(63, 6);
            // Place door at (0, 64..=65, 2) facing South (lower meta = 1), left hinge (upper meta = 8).
            // Closed: thin slab at z in 2.0..2.1875 blocks walking +Z.
            world.set_block(0, 64, 2, (door_id << 4) | 1);
            world.set_block(0, 65, 2, (door_id << 4) | 8);

            let mut boxes = Vec::new();
            world.collect_block_aabbs(Aabb::from_raw(0.0, 64.0, 2.0, 1.0, 66.0, 3.0), &mut boxes);
            assert_eq!(boxes.len(), 2, "door_id={door_id}");
            assert!(boxes.contains(&Aabb::from_raw(0.0, 64.0, 2.0, 1.0, 65.0, 2.1875)));
            assert!(boxes.contains(&Aabb::from_raw(0.0, 65.0, 2.0, 1.0, 66.0, 2.1875)));

            // Open the door (lower meta = 1 | 4 = 5): swings to East side x in 0.8125..1.0!
            world.set_block(0, 64, 2, (door_id << 4) | 5);
            boxes.clear();
            world.collect_block_aabbs(Aabb::from_raw(0.0, 64.0, 2.0, 1.0, 66.0, 3.0), &mut boxes);
            assert!(boxes.contains(&Aabb::from_raw(0.8125, 64.0, 2.0, 1.0, 65.0, 3.0)));
            assert!(boxes.contains(&Aabb::from_raw(0.8125, 65.0, 2.0, 1.0, 66.0, 3.0)));

            // Player walks straight through the open door from z=1.5 to z>3.0!
            let mut player = PlayerPhysicsState::new(0.45, 64.0, 1.5, 0.0, 0.0);
            for _ in 0..3 {
                player.tick(PlayerInput::default(), &world);
            }
            for _ in 0..20 {
                player.tick(
                    PlayerInput {
                        forward: true,
                        ..Default::default()
                    },
                    &world,
                );
            }
            assert!(
                player.pos_z > 3.0,
                "open door id={door_id} must not block player, stuck at z={}",
                player.pos_z
            );
        }
    }

    #[test]
    fn panes_fences_walls_pistons_cocoa_and_double_chest_collision() {
        let mut world = ClientWorld::new();

        // Isolated oak fence (85): thin 0.375..0.625 post, height 1.5.
        world.set_block(0, 64, 0, 85 << 4);
        let mut boxes = Vec::new();
        world.collect_block_aabbs(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 66.0, 1.0), &mut boxes);
        assert_eq!(
            boxes,
            vec![Aabb::from_raw(0.375, 64.0, 0.375, 0.625, 65.5, 0.625)]
        );

        // Connected fence corner (stone on North + stone on East).
        world.set_block(0, 64, -1, blocks::STONE);
        world.set_block(1, 64, 0, blocks::STONE);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 66.0, 1.0), &mut boxes);
        assert_eq!(boxes.len(), 2);
        assert!(boxes.contains(&Aabb::from_raw(0.375, 64.0, 0.0, 0.625, 65.5, 0.625)));
        assert!(boxes.contains(&Aabb::from_raw(0.375, 64.0, 0.375, 1.0, 65.5, 0.625)));

        // Isolated cobblestone wall (139): 0.25..0.75, height 1.5.
        world.set_block(5, 64, 5, 139 << 4);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(5.0, 64.0, 5.0, 6.0, 66.0, 6.0), &mut boxes);
        assert_eq!(
            boxes,
            vec![Aabb::from_raw(5.25, 64.0, 5.25, 5.75, 65.5, 5.75)]
        );

        // Iron bars (101) & glass panes (102, 160) connected along X only -> single thin Z bar 0.4375..0.5625.
        for pane_id in [101u16, 102, 160] {
            world.set_block(10, 64, 10, pane_id << 4);
            world.set_block(9, 64, 10, blocks::STONE);
            world.set_block(11, 64, 10, blocks::STONE);
            boxes.clear();
            world.collect_block_aabbs(Aabb::from_raw(10.0, 64.0, 10.0, 11.0, 65.0, 11.0), &mut boxes);
            assert_eq!(
                boxes,
                vec![Aabb::from_raw(10.0, 64.0, 10.4375, 11.0, 65.0, 10.5625)],
                "pane id={pane_id}"
            );
        }

        // Extended piston (33, facing UP=1 | EXTENDED=8 = 9) -> height 0.75; head (34, facing UP=1) -> plate + shaft.
        world.set_block(15, 64, 15, (33 << 4) | 9);
        world.set_block(15, 65, 15, (34 << 4) | 1);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(15.0, 64.0, 15.0, 16.0, 65.0, 16.0), &mut boxes);
        assert_eq!(boxes, vec![Aabb::from_raw(15.0, 64.0, 15.0, 16.0, 64.75, 16.0)]);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(15.0, 65.0, 15.0, 16.0, 66.0, 16.0), &mut boxes);
        assert_eq!(boxes.len(), 2);
        assert!(boxes.contains(&Aabb::from_raw(15.0, 65.75, 15.0, 16.0, 66.0, 16.0)));
        assert!(boxes.contains(&Aabb::from_raw(15.375, 65.0, 15.375, 15.625, 65.75, 15.625)));

        // Cocoa (127): age 0 facing North (meta = 2) -> width 4, height 5 -> x 0.375..0.625, y 0.4375..0.75, z 0.0625..0.3125.
        world.set_block(20, 64, 20, (127 << 4) | 2);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(20.0, 64.0, 20.0, 21.0, 65.0, 21.0), &mut boxes);
        assert_eq!(
            boxes,
            vec![Aabb::from_raw(20.375, 64.4375, 20.0625, 20.625, 64.75, 20.3125)]
        );

        // Double chest (54): pair at (25,64,25) and (26,64,25) merge across x=26.0 seam.
        world.set_block(25, 64, 25, (54 << 4) | 2);
        world.set_block(26, 64, 25, (54 << 4) | 2);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(25.0, 64.0, 25.0, 26.0, 65.0, 26.0), &mut boxes);
        assert_eq!(
            boxes,
            vec![Aabb::from_raw(25.0625, 64.0, 25.0625, 26.0, 64.875, 25.9375)]
        );
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(26.0, 64.0, 25.0, 27.0, 65.0, 26.0), &mut boxes);
        assert_eq!(
            boxes,
            vec![Aabb::from_raw(26.0, 64.0, 25.0625, 26.9375, 64.875, 25.9375)]
        );
    }

    #[test]
    fn collision_ray_selects_single_snow_layer_but_ignores_web() {
        let mut world = ClientWorld::new();
        world.set_block(3, 64, 0, 30 << 4);
        world.set_block(4, 64, 0, 78 << 4);
        let trace = |y| raycast_blocks_with_mode(
            &world, [2.5, y, 0.5], [1.0, 0.0, 0.0], 4.0, BlockRayMode::CollisionOnly,
        );
        let hit = trace(64.04).unwrap();
        assert_eq!(hit.pos, BlockPos::new(4, 64, 0));
        assert_eq!(hit.face, Face::West);
        assert!(trace(64.13).is_none());
    }

    #[test]
    fn raycast_sub_block_bounds_and_excludes_fire() {
        let mut world = ClientWorld::new();
        // Stone backstop at (4, 64, 0)
        world.set_block(4, 64, 0, blocks::STONE);

        // Fire (51) at (2, 64, 0) must be completely ignored by raycast!
        world.set_block(2, 64, 0, 51 << 4);
        let through_fire = raycast_blocks(&world, [0.5, 64.5, 0.5], [1.0, 0.0, 0.0], 6.0).unwrap();
        assert_eq!(through_fire.pos, BlockPos::new(4, 64, 0));

        // Bottom slab at (2, 64, 0): aiming at y=64.75 passes over slab to stone behind;
        // aiming downward at slab hits exact top at y=64.5 with Face::Up!
        world.set_block(2, 64, 0, 44 << 4);
        let over_slab = raycast_blocks(&world, [0.5, 64.75, 0.5], [1.0, 0.0, 0.0], 6.0).unwrap();
        assert_eq!(over_slab.pos, BlockPos::new(4, 64, 0));

        let top_of_slab = raycast_blocks(&world, [2.5, 65.5, 0.5], [0.0, -1.0, 0.0], 5.0).unwrap();
        assert_eq!(top_of_slab.pos, BlockPos::new(2, 64, 0));
        assert_eq!(top_of_slab.face, Face::Up);
        assert!((top_of_slab.hit_pos[1] - 64.5).abs() < 1e-9);

        // Stairs facing East (53 | 0): upper-west half (x in 2.0..2.5, y in 64.5..65.0) is empty!
        // Aiming along +Z through (2.25, 64.75, -1.5) passes through stair cutout to stone at (2, 64, 2).
        world.set_block(2, 64, 0, 53 << 4);
        world.set_block(2, 64, 2, blocks::STONE);
        let through_stair =
            raycast_blocks(&world, [2.25, 64.75, -1.5], [0.0, 0.0, 1.0], 6.0).unwrap();
        assert_eq!(through_stair.pos, BlockPos::new(2, 64, 2));
        // Aiming at raised East step (2.75, 64.75) hits the stair!
        let hit_stair = raycast_blocks(&world, [2.75, 64.75, -1.5], [0.0, 0.0, 1.0], 6.0).unwrap();
        assert_eq!(hit_stair.pos, BlockPos::new(2, 64, 0));
        assert_eq!(hit_stair.face, Face::North);

        // Open door at (2, 64, 0) facing East (meta = 0 | 4 = 4, left hinge): open slab is at z in 0.0..0.1875.
        // Aiming at z=0.5 passes straight through open doorway to stone at (4, 64, 0)!
        world.set_block(2, 64, 0, (64 << 4) | 4);
        world.set_block(2, 65, 0, (64 << 4) | 8);
        let through_open_door =
            raycast_blocks(&world, [0.5, 64.5, 0.5], [1.0, 0.0, 0.0], 6.0).unwrap();
        assert_eq!(through_open_door.pos, BlockPos::new(4, 64, 0));
        // Aiming at z=0.1 hits the open door panel!
        let hit_open_door = raycast_blocks(&world, [0.5, 64.5, 0.1], [1.0, 0.0, 0.0], 6.0).unwrap();
        assert_eq!(hit_open_door.pos, BlockPos::new(2, 64, 0));

        // Flower (38) at (2, 64, 0): bounds 0.3..0.7, 0..0.6 -> aiming at y=0.8 passes through!
        world.set_block(2, 64, 0, 38 << 4);
        let over_flower = raycast_blocks(&world, [0.5, 64.8, 0.5], [1.0, 0.0, 0.0], 6.0).unwrap();
        assert_eq!(over_flower.pos, BlockPos::new(4, 64, 0));
        let hit_flower = raycast_blocks(&world, [0.5, 64.3, 0.5], [1.0, 0.0, 0.0], 6.0).unwrap();
        assert_eq!(hit_flower.pos, BlockPos::new(2, 64, 0));
        assert!((hit_flower.hit_pos[0] - 2.3).abs() < 1e-9);
    }

    #[test]
    fn stairs_outer_and_inner_corner_collision_and_raycast() {
        let mut world = ClientWorld::new();
        // Outer corner: East-facing stair (meta=0) at (5,64,5), with North-facing stair (meta=3) at East neighbor (6,64,5).
        // `func_176306_h` shrinks step_bb to [5.5..6.0, 64.5..65.0, 5.0..5.5] (1/4 block in NE quadrant)!
        world.set_block(5, 64, 5, 53 << 4);
        world.set_block(6, 64, 5, (53 << 4) | 3);

        let mut boxes = Vec::new();
        world.collect_block_aabbs(Aabb::from_raw(5.0, 64.0, 5.0, 6.0, 65.0, 6.0), &mut boxes);
        assert_eq!(boxes.len(), 2);
        assert!(boxes.contains(&Aabb::from_raw(5.0, 64.0, 5.0, 6.0, 64.5, 6.0)));
        assert!(boxes.contains(&Aabb::from_raw(5.5, 64.5, 5.0, 6.0, 65.0, 5.5)));

        // Unlike physical movement, the Java stair ray uses six fixed octants.
        world.set_block(5, 64, 7, blocks::STONE);
        let through_outer =
            raycast_blocks(&world, [5.75, 64.75, 3.5], [0.0, 0.0, 1.0], 6.0).unwrap();
        assert_eq!(through_outer.pos, BlockPos::new(5, 64, 5));
        assert_eq!(through_outer.face, Face::North);
        // The SE quarter is empty for collision but selectable from inside.
        world.set_block(3, 64, 5, blocks::STONE);
        let pass_se = raycast_blocks(&world, [5.9, 64.75, 5.75], [-1.0, 0.0, 0.0], 6.0).unwrap();
        assert_eq!(pass_se.pos, BlockPos::new(5, 64, 5));
        assert_eq!(pass_se.face, Face::West);
        assert!((pass_se.hit_pos[0] - 5.5).abs() < 1e-9);
        // Aim into NE quarter (z=5.25) hits the outer corner stair!
        let hit_ne = raycast_blocks(&world, [5.9, 64.75, 5.25], [-1.0, 0.0, 0.0], 6.0).unwrap();
        assert_eq!(hit_ne.pos, BlockPos::new(5, 64, 5));

        // Inner corner: East-facing stair (meta=0) at (15,64,5), with North-facing stair (meta=3) at West neighbor (14,64,5).
        // `func_176304_i` adds a 3rd 1/4-block step at [15.0..15.5, 64.5..65.0, 5.0..5.5] (NW quadrant)!
        world.set_block(15, 64, 5, 53 << 4);
        world.set_block(14, 64, 5, (53 << 4) | 3);

        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(15.0, 64.0, 5.0, 16.0, 65.0, 6.0), &mut boxes);
        assert_eq!(boxes.len(), 3);
        assert!(boxes.contains(&Aabb::from_raw(15.0, 64.0, 5.0, 16.0, 64.5, 6.0)));
        assert!(boxes.contains(&Aabb::from_raw(15.5, 64.5, 5.0, 16.0, 65.0, 6.0)));
        assert!(boxes.contains(&Aabb::from_raw(15.0, 64.5, 5.0, 15.5, 65.0, 5.5)));

        // The NW inner-corner collision box does not add a selectable octant.
        let hit_inner = raycast_blocks(&world, [15.25, 65.5, 5.25], [0.0, -1.0, 0.0], 4.0).unwrap();
        assert_eq!(hit_inner.pos, BlockPos::new(15, 64, 5));
        assert_eq!(hit_inner.face, Face::Up);
        assert!((hit_inner.hit_pos[1] - 64.5).abs() < 1e-9);
        let hit_base = raycast_blocks(&world, [15.25, 65.5, 5.75], [0.0, -1.0, 0.0], 4.0).unwrap();
        assert_eq!(hit_base.pos, BlockPos::new(15, 64, 5));
        assert!((hit_base.hit_pos[1] - 64.5).abs() < 1e-9);
    }

    #[test]
    fn aabb_voxel_loop_uses_floor_max_plus_one() {
        let mut world = ClientWorld::new();
        // Water at x=1, y=64, z=0. Query AABB has exact integer max_x = 1.0 -> floor(1.0 + 1.0) = 2 includes x=1!
        world.set_block(1, 64, 0, blocks::WATER);
        assert!(world.is_in_water(Aabb::from_raw(0.2, 64.1, 0.2, 1.0, 64.9, 0.8)));
        // Exact max_x = 0.9999 -> floor(1.9999) = 1 -> does NOT include x=1.
        assert!(!world.is_in_water(Aabb::from_raw(0.2, 64.1, 0.2, 0.9999, 64.9, 0.8)));
    }

    #[test]
    fn raycast_origin_inside_selectable_block_returns_positive_exit_distance() {
        let mut world = ClientWorld::new();
        // Cobweb (30) at (0, 64, 0): full cube selection [0..1, 64..65, 0..1].
        // Standing inside at (0.5, 64.5, 0.5) looking +X -> hits East exit face at distance 0.5 > 0.0!
        world.set_block(0, 64, 0, 30 << 4);
        let web_hit = raycast_blocks(&world, [0.5, 64.5, 0.5], [1.0, 0.0, 0.0], 4.5).unwrap();
        assert_eq!(web_hit.pos, BlockPos::new(0, 64, 0));
        assert_eq!(web_hit.face, Face::East);
        assert!((web_hit.distance - 0.5).abs() < 1e-9);
        assert!((web_hit.hit_pos[0] - 1.0).abs() < 1e-9);

        // Tallgrass (31) at (3, 64, 0): bounds 0.1..0.9, 0.0..0.8, 0.1..0.9.
        // Origin at (3.5, 64.4, 0.5) looking -Z -> hits North exit face at z=0.1, distance = 0.4 > 0.0!
        world.set_block(3, 64, 0, (31 << 4) | 1);
        let grass_hit = raycast_blocks(&world, [3.5, 64.4, 0.5], [0.0, 0.0, -1.0], 4.5).unwrap();
        assert_eq!(grass_hit.pos, BlockPos::new(3, 64, 0));
        assert_eq!(grass_hit.face, Face::North);
        assert!((grass_hit.distance - 0.4).abs() < 1e-9);
    }

    #[test]
    fn piston_moving_36_not_selectable_and_snow_layer_0_emits_zero_height_aabb() {
        let mut world = ClientWorld::new();
        // Block 36 (piston_extension / BlockPistonMoving) at (2, 64, 0), stone at (4, 64, 0).
        world.set_block(2, 64, 0, 36 << 4);
        world.set_block(4, 64, 0, blocks::STONE);
        let hit = raycast_blocks(&world, [0.5, 64.5, 0.5], [1.0, 0.0, 0.0], 6.0).unwrap();
        assert_eq!(hit.pos, BlockPos::new(4, 64, 0));

        // 1-layer snow (78:0) at (8, 64, 0): emits [8..9, 64..64, 0..1] when query spans y=64.
        world.set_block(8, 64, 0, 78 << 4);
        let mut boxes = Vec::new();
        world.collect_block_aabbs(Aabb::from_raw(8.1, 63.5, 0.1, 8.9, 64.5, 0.9), &mut boxes);
        assert_eq!(boxes, vec![Aabb::from_raw(8.0, 64.0, 0.0, 9.0, 64.0, 1.0)]);
    }

    #[test]
    fn end_portal_frame_cauldron_hopper_brewing_stand_bed_enchanting_lily_cactus_collisions() {
        let mut world = flat_stone_world(63, 12);

        // End Portal Frame empty (120:0) vs filled (120:4): player lands at 64.8125 vs 65.0!
        world.set_block(0, 64, 0, 120 << 4);
        world.set_block(2, 64, 0, (120 << 4) | 4);
        let mut p_empty = PlayerPhysicsState::new(0.5, 65.5, 0.5, 0.0, 0.0);
        let mut p_filled = PlayerPhysicsState::new(2.5, 65.5, 0.5, 0.0, 0.0);
        for _ in 0..15 {
            p_empty.tick(PlayerInput::default(), &world);
            p_filled.tick(PlayerInput::default(), &world);
        }
        assert!(p_empty.on_ground && (p_empty.pos_y - 64.8125).abs() < 1e-9);
        assert!(p_filled.on_ground && (p_filled.pos_y - 65.0).abs() < 1e-9);

        // Cauldron (118): 5-box hollow interior (floor 0.3125 + 4 walls of thickness 0.125).
        world.set_block(4, 64, 0, 118 << 4);
        let mut boxes = Vec::new();
        world.collect_block_aabbs(Aabb::from_raw(4.0, 64.0, 0.0, 5.0, 65.0, 1.0), &mut boxes);
        assert_eq!(boxes.len(), 5);
        // Player centered inside cauldron stands on the 0.3125 interior floor!
        let mut p_caul = PlayerPhysicsState::new(4.5, 65.5, 0.5, 0.0, 0.0);
        for _ in 0..20 {
            p_caul.tick(PlayerInput::default(), &world);
        }
        assert!(p_caul.on_ground && (p_caul.pos_y - 64.3125).abs() < 1e-9);

        // Hopper (154): 5-box hollow interior (floor 0.625 + 4 walls of thickness 0.125).
        world.set_block(6, 64, 0, 154 << 4);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(6.0, 64.0, 0.0, 7.0, 65.0, 1.0), &mut boxes);
        assert_eq!(boxes.len(), 5);
        let mut p_hop = PlayerPhysicsState::new(6.5, 65.5, 0.5, 0.0, 0.0);
        for _ in 0..20 {
            p_hop.tick(PlayerInput::default(), &world);
        }
        assert!(p_hop.on_ground && (p_hop.pos_y - 64.625).abs() < 1e-9);

        // Brewing stand (117): 2 boxes (rod 0.4375..0.5625 h=0.875 + base plate h=0.125).
        world.set_block(8, 64, 0, 117 << 4);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(8.0, 64.0, 0.0, 9.0, 65.0, 1.0), &mut boxes);
        assert_eq!(boxes.len(), 2);
        assert!(boxes.contains(&Aabb::from_raw(8.4375, 64.0, 0.4375, 8.5625, 64.875, 0.5625)));
        assert!(boxes.contains(&Aabb::from_raw(8.0, 64.0, 0.0, 9.0, 64.125, 1.0)));

        // Bed (26: 0.5625), Enchanting table (116: 0.75), Lily pad (111: 0.015625), Cactus (81: 1/16 inset).
        world.set_block(0, 64, 3, 26 << 4);
        world.set_block(2, 64, 3, 116 << 4);
        world.set_block(4, 64, 3, 111 << 4);
        world.set_block(6, 64, 3, 81 << 4);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(0.0, 64.0, 3.0, 1.0, 65.0, 4.0), &mut boxes);
        assert_eq!(boxes, vec![Aabb::from_raw(0.0, 64.0, 3.0, 1.0, 64.5625, 4.0)]);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(2.0, 64.0, 3.0, 3.0, 65.0, 4.0), &mut boxes);
        assert_eq!(boxes, vec![Aabb::from_raw(2.0, 64.0, 3.0, 3.0, 64.75, 4.0)]);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(4.0, 64.0, 3.0, 5.0, 65.0, 4.0), &mut boxes);
        assert_eq!(boxes, vec![Aabb::from_raw(4.0, 64.0, 3.0, 5.0, 64.015625, 4.0)]);
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(6.0, 64.0, 3.0, 7.0, 65.0, 4.0), &mut boxes);
        assert_eq!(
            boxes,
            vec![Aabb::from_raw(6.0625, 64.0, 3.0625, 6.9375, 64.9375, 3.9375)]
        );
    }

    #[test]
    fn wave1b_water_height_ice_exclusion_and_glowstone_fence_wall_disconnect() {
        let mut world = ClientWorld::new();
        // Exact vanilla `World.handleMaterialAcceleration` (`World.java:1480`):
        // standing in shallow flowing water `meta = 7` (`surface_y = 64.111`) with contracted
        // `handleWaterMovement` AABB (`min_y = 64.401, max_y = 65.399`) MUST return `in_water == true`,
        // while an AABB strictly in the air block above (`min_y = 65.2`) returns `false`!
        world.set_block(0, 64, 0, (8 << 4) | 7);
        assert!(world.is_in_water(Aabb::from_raw(0.2, 64.401, 0.2, 0.8, 65.399, 0.8)));
        assert!(
            !world.is_in_water(Aabb::from_raw(0.2, 65.2, 0.2, 0.8, 66.2, 0.8)),
            "AABB strictly in block above water must not be in water"
        );

        // Fence (85) and Cobblestone Wall (139) must NOT connect to Glowstone (89) or Sea Lantern (169).
        assert!(!can_fence_connect(85, 89 << 4));
        assert!(!can_fence_connect(85, 169 << 4));
        assert!(!can_wall_connect(89 << 4));
        assert!(!can_wall_connect(169 << 4));
    }

    #[test]
    fn block_36_moving_piston_aabb_pane_leaves_connect_lilypad_boat_and_ladder_mod6_189() {
        // 1. Leaves (18, 161) have `Block.isFullBlock() == true` permanently in 1.8.9
        //    (`BlockPane.java:138`, `Block.java:202`, `BlockLeaves.java:214-222`) -> panes connect!
        assert!(can_pane_connect(18 << 4));
        assert!(can_pane_connect(161 << 4));
        assert!(can_pane_connect(20 << 4)); // Glass also connects

        // 2. Block 36 (`BlockPistonMoving.getCollisionBoundingBox`) uses `prev_progress`
        //    (`getProgress(0.0F)`) and shifts ONE side along `facing` before normalizing.
        let mut world = ClientWorld::new();
        let pos = BlockPos::new(1, 64, 0);
        world.set_block(pos.x, pos.y, pos.z, 36 << 4);

        // Without MovingPistonClient TE, Block 36 has no collision box.
        let mut boxes = Vec::new();
        world.collect_block_aabbs(Aabb::from_raw(0.0, 64.0, 0.0, 2.0, 65.0, 1.0), &mut boxes);
        assert!(boxes.is_empty());

        // Extending East (+X) stone block at prev_progress = 0.5 -> factor = 0.5 ->
        // max_x -= 0.5 -> AABB [1.0..1.5] (one-sided clamp, NOT [0.5..1.5]!).
        world.moving_pistons.insert(
            pos,
            crate::MovingPistonClient {
                pos,
                stored_state: blocks::STONE,
                facing: 5, // East (+X)
                extending: true,
                is_head: false,
                progress: 1.0,
                prev_progress: 0.5,
            },
        );
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(1.0, 64.0, 0.0, 2.0, 65.0, 1.0), &mut boxes);
        assert_eq!(boxes, vec![Aabb::from_raw(1.0, 64.0, 0.0, 1.5, 65.0, 1.0)]);

        // Extending West (-X) stone block at prev_progress = 0.5 -> factor = 0.5 ->
        // dx = -1 < 0 -> min_x -= (-0.5) = +0.5 -> AABB [1.5..2.0].
        world.moving_pistons.get_mut(&pos).unwrap().facing = 4; // West (-X)
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(1.0, 64.0, 0.0, 2.0, 65.0, 1.0), &mut boxes);
        assert_eq!(boxes, vec![Aabb::from_raw(1.5, 64.0, 0.0, 2.0, 65.0, 1.0)]);

        // Top slab (44:8) moving Down (-Y) at prev_progress = 0.0 (factor = 1.0) ->
        // min_y = 64.5 - (-1.0) = 65.5, max_y = 65.0 -> normalized [65.0..65.5] protruding into y=65!
        world.moving_pistons.insert(
            pos,
            crate::MovingPistonClient {
                pos,
                stored_state: (44 << 4) | 8,
                facing: 0, // Down (-Y)
                extending: true,
                is_head: false,
                progress: 0.5,
                prev_progress: 0.0,
            },
        );
        boxes.clear();
        world.collect_block_aabbs(Aabb::from_raw(1.0, 65.0, 0.0, 2.0, 66.0, 1.0), &mut boxes);
        assert_eq!(boxes, vec![Aabb::from_raw(1.0, 65.0, 0.0, 2.0, 65.5, 1.0)]);

        // 3. Lily Pad (111): height 0.015625 for normal entities, empty for Boat!
        let lily_q = Aabb::from_raw(2.0, 63.5, 2.0, 3.0, 65.0, 3.0);
        let mut normal_boxes = Vec::new();
        push_block_collision_aabbs_for_entity(&world, 2, 64, 2, 111 << 4, lily_q, false, &mut normal_boxes);
        assert_eq!(
            normal_boxes,
            vec![Aabb::from_raw(2.0, 64.0, 2.0, 3.0, 64.015625, 3.0)]
        );
        let mut boat_boxes = Vec::new();
        push_block_collision_aabbs_for_entity(&world, 2, 64, 2, 111 << 4, lily_q, true, &mut boat_boxes);
        assert!(boat_boxes.is_empty(), "EntityBoat must have null collision against BlockLilyPad");

        // 4. Ladder (65) uses `EnumFacing.getFront(meta)` (`meta % 6`), e.g. meta 9 -> SOUTH, meta 10 -> WEST.
        let lad_q = Aabb::from_raw(-1.0, 63.0, -1.0, 2.0, 66.0, 2.0);
        let mut lad_boxes = Vec::new();
        push_block_collision_aabbs(&world, 0, 64, 0, (65 << 4) | 9, lad_q, &mut lad_boxes);
        assert_eq!(lad_boxes, vec![Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 65.0, 0.125)]);
        lad_boxes.clear();
        push_block_collision_aabbs(&world, 0, 64, 0, (65 << 4) | 10, lad_q, &mut lad_boxes);
        assert_eq!(lad_boxes, vec![Aabb::from_raw(0.875, 64.0, 0.0, 1.0, 65.0, 1.0)]);
    }

    #[test]
    fn wave10_client_world_physics_is_air_at_and_is_fence_like_at() {
        let mut world = ClientWorld::new();
        world.set_block(1, 64, 1, blocks::STONE);
        world.set_block(2, 64, 1, (50 << 4) | 5); // Torch
        world.set_block(3, 64, 1, blocks::WATER); // Water
        world.set_block(4, 64, 1, (106 << 4) | 1); // Vine
        world.set_block(5, 64, 1, 85 << 4); // Oak Fence
        world.set_block(6, 64, 1, 113 << 4); // Nether Brick Fence
        world.set_block(7, 64, 1, 107 << 4); // Oak Fence Gate
        world.set_block(8, 64, 1, 139 << 4); // Cobblestone Wall
        world.set_block(9, 64, 1, 188 << 4); // Spruce Fence
        world.set_block(10, 64, 1, 187 << 4); // Acacia Fence Gate

        // `is_air_at`: true ONLY for AIR (0), false for torches/water/vines/stone!
        assert_eq!(world.is_air_at(0, 64, 1), Some(true));
        assert_eq!(world.is_air_at(1, 64, 1), Some(false));
        assert_eq!(world.is_air_at(2, 64, 1), Some(false), "torch must NOT be treated as air");
        assert_eq!(world.is_air_at(3, 64, 1), Some(false), "water must NOT be treated as air");
        assert_eq!(world.is_air_at(4, 64, 1), Some(false), "vine must NOT be treated as air");

        // `is_fence_like_at`: true for all fences, nether brick fence, fence gates, and cobble walls.
        assert_eq!(world.is_fence_like_at(0, 64, 1), Some(false));
        assert_eq!(world.is_fence_like_at(1, 64, 1), Some(false));
        assert_eq!(world.is_fence_like_at(5, 64, 1), Some(true));
        assert_eq!(world.is_fence_like_at(6, 64, 1), Some(true));
        assert_eq!(world.is_fence_like_at(7, 64, 1), Some(true));
        assert_eq!(world.is_fence_like_at(8, 64, 1), Some(true));
        assert_eq!(world.is_fence_like_at(9, 64, 1), Some(true));
        assert_eq!(world.is_fence_like_at(10, 64, 1), Some(true));
    }
}
