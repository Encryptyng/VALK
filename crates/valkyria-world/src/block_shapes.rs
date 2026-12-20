//! Exact Minecraft 1.8.9 special block selection bounding boxes and fluid flow/push physics.
//!
//! Matches vanilla 1.8.9 decompiled sources:
//! - `Block.getSelectedBoundingBox` / `Block.setBlockBoundsBasedOnState` across all special blocks
//! - `BlockLiquid.getLiquidHeightPercent`, `BlockLiquid.getFlowVector`, `BlockLiquid.modifyAcceleration`
//! - `World.handleMaterialAcceleration` (0.014 blocks/tick² fluid push acceleration)

use valkyria_core::BlockPos;
#[cfg(test)]
use valkyria_core::jmath;
use valkyria_physics::Aabb;

use crate::{BlockShape, ClientWorld, block_props, blocks};

/// Vanilla 1.8.9 `World.handleMaterialAcceleration` push scale (`0.014` blocks/tick²).
pub const FLUID_PUSH_ACCELERATION: f64 = 0.014;

#[inline]
fn offset_aabb(
    x: i32,
    y: i32,
    z: i32,
    min_x: f64,
    min_y: f64,
    min_z: f64,
    max_x: f64,
    max_y: f64,
    max_z: f64,
) -> Aabb {
    let fx = x as f64;
    let fy = y as f64;
    let fz = z as f64;
    Aabb::from_raw(
        fx + min_x,
        fy + min_y,
        fz + min_z,
        fx + max_x,
        fy + max_y,
        fz + max_z,
    )
}

/// Vanilla 1.8.9 `Block.isFullBlock()` approximation for neighbor connection checks.
#[inline]
const fn is_full_block(state: u16) -> bool {
    let props = block_props(state);
    props.opaque && matches!(props.shape, BlockShape::FullCube)
}

/// Vanilla 1.8.9 `BlockPane.canPaneConnectToBlock`.
///
/// Uses `Block.isFullBlock()` (`isOpaqueCube()`): includes TNT (`46`), Glowstone (`89`),
/// and Sea Lantern (`169`) which have translucent `Material` but `isFullBlock() == true`.
#[inline]
const fn can_pane_connect(neighbor_state: u16) -> bool {
    let id = blocks::block_id(neighbor_state);
    is_full_block(neighbor_state) || matches!(id, 18 | 20 | 46 | 89 | 95 | 101 | 102 | 160 | 161 | 169)
}

/// Vanilla 1.8.9 `BlockFence.canConnectTo`.
///
/// Wooden fences (`85`, `188..=192`) connect to wooden fences, fence gates, and non-gourd
/// blocks with `blockMaterial.isOpaque() && isFullCube()` (including Slime `165`, excluding
/// barriers `166` and gourds `86, 91, 103`). Nether brick fences (`113`) only connect to
/// nether brick fences, fence gates, and those same full opaque-material cubes.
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
    // `blockMaterial.isOpaque() && isFullCube()` except `Material.gourd` (86/91/103),
    // `Material.tnt` (46), and `Material.glass` full cubes (Glowstone 89, Sea Lantern 169).
    // Mob Spawner (52), End Portal Frame (120), and Slime (165) have `isOpaque() && isFullCube()`.
    (is_full_block(neighbor_state) || matches!(nid, 52 | 120 | 165))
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
    (is_full_block(neighbor_state) || matches!(nid, 52 | 120 | 165))
        && !matches!(nid, 46 | 86 | 89 | 91 | 103 | 169)
}

/// Exact vanilla 1.8.9 `BlockEndPortalFrame.addCollisionBoxesToList`:
/// - Base frame bounds: `[0.0, 0.0, 0.0] .. [1.0, 0.8125, 1.0]` (`13/16` tall)
/// - When `(meta & 4) != 0` (`BlockEndPortalFrame.EYE == true`), adds a second collision box
///   for the inserted Eye of Ender: `[0.3125, 0.8125, 0.3125] .. [0.6875, 1.0, 0.6875]`.
#[inline]
pub const fn end_portal_frame_collision_boxes(
    x: i32,
    y: i32,
    z: i32,
    meta: u8,
) -> (Aabb, Option<Aabb>) {
    let fx = x as f64;
    let fy = y as f64;
    let fz = z as f64;
    let base = Aabb::from_raw(fx, fy, fz, fx + 1.0, fy + 0.8125, fz + 1.0);
    let eye = if (meta & 4) != 0 {
        Some(Aabb::from_raw(
            fx + 0.3125,
            fy + 0.8125,
            fz + 0.3125,
            fx + 0.6875,
            fy + 1.0,
            fz + 0.6875,
        ))
    } else {
        None
    };
    (base, eye)
}

/// Vanilla 1.8.9 `BlockVine.canPlaceOn` (`isFullCube() && blockMaterial.blocksMovement()`).
#[inline]
const fn can_vine_attach_to(neighbor_state: u16) -> bool {
    let id = blocks::block_id(neighbor_state);
    if matches!(id, 20 | 29 | 33 | 78 | 95 | 138) {
        return false;
    }
    let props = block_props(neighbor_state);
    matches!(props.shape, BlockShape::FullCube) && material_blocks_movement(neighbor_state)
}

/// Exact 1.8.9 `BlockDoor.combineMetadata` + `BlockDoor.setBoundBasedOnMeta`.
fn door_selection_bounds(world: &impl BlockStateLookup, x: i32, y: i32, z: i32, meta: u8) -> Aabb {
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

    let combined = (lower_meta & 7)
        | if is_top { 8 } else { 0 }
        | if (upper_meta & 1) != 0 { 16 } else { 0 }
        | if (upper_meta & 2) != 0 { 32 } else { 0 };

    // EnumFacing.getHorizontal(combined & 3).rotateYCCW():
    // 0 -> SOUTH.rotateYCCW() = EAST
    // 1 -> WEST.rotateYCCW()  = SOUTH
    // 2 -> NORTH.rotateYCCW() = WEST
    // 3 -> EAST.rotateYCCW()  = NORTH
    let facing = combined & 3;
    let open = (combined & 4) != 0;
    // Matches BlockDoor.isHingeLeft(combined) == ((combined & 16) != 0).
    let hinge_flag = (combined & 16) != 0;
    const T: f64 = 0.1875;

    if open {
        match facing {
            // EAST
            0 => {
                if !hinge_flag {
                    offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 1.0, T)
                } else {
                    offset_aabb(x, y, z, 0.0, 0.0, 1.0 - T, 1.0, 1.0, 1.0)
                }
            }
            // SOUTH
            1 => {
                if !hinge_flag {
                    offset_aabb(x, y, z, 1.0 - T, 0.0, 0.0, 1.0, 1.0, 1.0)
                } else {
                    offset_aabb(x, y, z, 0.0, 0.0, 0.0, T, 1.0, 1.0)
                }
            }
            // WEST
            2 => {
                if !hinge_flag {
                    offset_aabb(x, y, z, 0.0, 0.0, 1.0 - T, 1.0, 1.0, 1.0)
                } else {
                    offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 1.0, T)
                }
            }
            // NORTH
            _ => {
                if !hinge_flag {
                    offset_aabb(x, y, z, 0.0, 0.0, 0.0, T, 1.0, 1.0)
                } else {
                    offset_aabb(x, y, z, 1.0 - T, 0.0, 0.0, 1.0, 1.0, 1.0)
                }
            }
        }
    } else {
        match facing {
            // EAST
            0 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, T, 1.0, 1.0),
            // SOUTH
            1 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 1.0, T),
            // WEST
            2 => offset_aabb(x, y, z, 1.0 - T, 0.0, 0.0, 1.0, 1.0, 1.0),
            // NORTH
            _ => offset_aabb(x, y, z, 0.0, 0.0, 1.0 - T, 1.0, 1.0, 1.0),
        }
    }
}

/// Exact 1.8.9 `Block.getSelectedBoundingBox` (after `setBlockBoundsBasedOnState`) for any block.
///
/// Returns `None` for air (`id == 0`), liquids (`8..=11`), and unknown block IDs (`>= 198`).
/// Covers all vanilla 1.8.9 special blocks including chests, doors, trapdoors, cake, beds,
/// enchanting tables, brewing stands, anvils, cauldrons, hoppers, skulls, flower pots,
/// torches, levers, buttons, pressure plates, repeaters/comparators, glass panes & iron bars,
/// slabs, stairs, snow layers, carpets, soul sand, fences, cobblestone walls, fence gates,
/// ladders, signs, banners, rails, pistons, vines, cocoa, portals, tripwires, and plants.
pub fn selection_bounds_for_block(
    world: &impl BlockStateLookup,
    x: i32,
    y: i32,
    z: i32,
    state: u16,
) -> Option<Aabb> {
    let id = blocks::block_id(state);
    if id == 0 || id >= crate::BLOCK_ID_COUNT as u16 || matches!(id, 8..=11) {
        return None;
    }

    let meta = blocks::meta(state);

    let bb = match id {
        // Sapling (6), Tall Grass (31), Dead Bush (32): 0.1..0.9, 0.0..0.8, 0.1..0.9
        6 | 31 | 32 => offset_aabb(x, y, z, 0.1, 0.0, 0.1, 0.9, 0.8, 0.9),

        // Bed (26): 0.0..0.5625
        26 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.5625, 1.0),

        // Rails: golden_rail (27), detector_rail (28), rail (66), activator_rail (157).
        // Ascending shapes have shape index 2..=5 -> height 0.625; flat/curved -> 0.125.
        27 | 28 | 157 => {
            let shape = meta & 7;
            let h = if (2..=5).contains(&shape) { 0.625 } else { 0.125 };
            offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, h, 1.0)
        }
        66 => {
            let h = if (2..=5).contains(&meta) { 0.625 } else { 0.125 };
            offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, h, 1.0)
        }

        // Sticky piston (29) and Piston (33): shrunk by 0.25 on facing side when extended (meta & 8).
        29 | 33 => {
            if (meta & 8) != 0 {
                match meta & 7 {
                    0 => offset_aabb(x, y, z, 0.0, 0.25, 0.0, 1.0, 1.0, 1.0), // DOWN
                    1 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.75, 1.0), // UP
                    2 => offset_aabb(x, y, z, 0.0, 0.0, 0.25, 1.0, 1.0, 1.0), // NORTH
                    3 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 1.0, 0.75), // SOUTH
                    4 => offset_aabb(x, y, z, 0.25, 0.0, 0.0, 1.0, 1.0, 1.0), // WEST
                    5 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 0.75, 1.0, 1.0), // EAST
                    _ => Aabb::unit_block(x, y, z),
                }
            } else {
                Aabb::unit_block(x, y, z)
            }
        }

        // Piston head (34): 0.25-thick plate on the facing side.
        34 => match meta & 7 {
            0 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.25, 1.0), // DOWN
            1 => offset_aabb(x, y, z, 0.0, 0.75, 0.0, 1.0, 1.0, 1.0), // UP
            2 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 1.0, 0.25), // NORTH
            3 => offset_aabb(x, y, z, 0.0, 0.0, 0.75, 1.0, 1.0, 1.0), // SOUTH
            4 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 0.25, 1.0, 1.0), // WEST
            5 => offset_aabb(x, y, z, 0.75, 0.0, 0.0, 1.0, 1.0, 1.0), // EAST
            _ => Aabb::unit_block(x, y, z),
        },

        // Piston moving block (36): exact 1.8.9 `BlockPistonMoving.setBlockBoundsBasedOnState`
        // (`BlockPistonMoving.java:136-163`), shifting the stored block's bounds by `-facing * factor`
        // using `prev_progress` (`getProgress(0.0F)`), with `factor = 0.0` when storing piston base.
        36 => {
            if let Some(mp) = world.moving_piston_at(BlockPos::new(x, y, z)) {
                let stored_id = blocks::block_id(mp.stored_state);
                if stored_id != 0 && stored_id != 36 {
                    let mut factor = if mp.extending {
                        1.0_f32 - mp.prev_progress
                    } else {
                        mp.prev_progress
                    };
                    if stored_id == 29 || stored_id == 33 {
                        factor = 0.0;
                    }
                    let base = selection_bounds_for_block(world, x, y, z, mp.stored_state)
                        .unwrap_or_else(|| Aabb::unit_block(x, y, z));
                    let (dx, dy, dz) = match mp.facing {
                        0 => (0.0_f32, -1.0_f32, 0.0_f32), // DOWN
                        1 => (0.0_f32, 1.0_f32, 0.0_f32),  // UP
                        2 => (0.0_f32, 0.0_f32, -1.0_f32), // NORTH
                        3 => (0.0_f32, 0.0_f32, 1.0_f32),  // SOUTH
                        4 => (-1.0_f32, 0.0_f32, 0.0_f32), // WEST
                        5 => (1.0_f32, 0.0_f32, 0.0_f32),  // EAST
                        _ => (0.0_f32, 0.0_f32, 0.0_f32),
                    };
                    let ox = -(dx * factor) as f64;
                    let oy = -(dy * factor) as f64;
                    let oz = -(dz * factor) as f64;
                    Aabb::from_raw(
                        base.min_x + ox,
                        base.min_y + oy,
                        base.min_z + oz,
                        base.max_x + ox,
                        base.max_y + oy,
                        base.max_z + oz,
                    )
                } else {
                    Aabb::unit_block(x, y, z)
                }
            } else {
                Aabb::unit_block(x, y, z)
            }
        }

        // Flowers (37, 38): 0.3..0.7, 0.0..0.6, 0.3..0.7 (exact 1:1 vanilla 1.8.9 `BlockFlower`!)
        37 | 38 => offset_aabb(x, y, z, 0.3, 0.0, 0.3, 0.7, 0.6, 0.7),

        // Mushrooms (39, 40): 0.3..0.7, 0.0..0.4, 0.3..0.7
        39 | 40 => offset_aabb(x, y, z, 0.3, 0.0, 0.3, 0.7, 0.4, 0.7),

        // Slabs: stone_slab (44), wooden_slab (126), stone_slab2 (182).
        44 | 126 | 182 => {
            if (meta & 8) != 0 {
                offset_aabb(x, y, z, 0.0, 0.5, 0.0, 1.0, 1.0, 1.0)
            } else {
                offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.5, 1.0)
            }
        }

        // Torches: torch (50), unlit_redstone_torch (75), redstone_torch (76).
        50 | 75 | 76 => match meta {
            1 => offset_aabb(x, y, z, 0.0, 0.2, 0.35, 0.3, 0.8, 0.65), // EAST
            2 => offset_aabb(x, y, z, 0.7, 0.2, 0.35, 1.0, 0.8, 0.65), // WEST
            3 => offset_aabb(x, y, z, 0.35, 0.2, 0.0, 0.65, 0.8, 0.3), // SOUTH
            4 => offset_aabb(x, y, z, 0.35, 0.2, 0.7, 0.65, 0.8, 1.0), // NORTH
            _ => offset_aabb(x, y, z, 0.4, 0.0, 0.4, 0.6, 0.6, 0.6),   // UP (floor)
        },

        // Stairs (all 13 vanilla 1.8.9 stair blocks):
        // BlockStairs.getSelectedBoundingBox delegates to modelBlock -> full unit cube.
        53 | 67 | 108 | 109 | 114 | 128 | 134 | 135 | 136 | 156 | 163 | 164 | 180 => {
            Aabb::unit_block(x, y, z)
        }

        // Chest (54) and Trapped Chest (146): 0.0625..0.9375, 0..0.875, expanding to 0.0 or 1.0
        // toward an adjacent chest of the same block ID (exact N -> S -> W -> E priority).
        54 | 146 => {
            if blocks::block_id(world.lookup_block_state(x, y, z - 1)) == id {
                offset_aabb(x, y, z, 0.0625, 0.0, 0.0, 0.9375, 0.875, 0.9375)
            } else if blocks::block_id(world.lookup_block_state(x, y, z + 1)) == id {
                offset_aabb(x, y, z, 0.0625, 0.0, 0.0625, 0.9375, 0.875, 1.0)
            } else if blocks::block_id(world.lookup_block_state(x - 1, y, z)) == id {
                offset_aabb(x, y, z, 0.0, 0.0, 0.0625, 0.9375, 0.875, 0.9375)
            } else if blocks::block_id(world.lookup_block_state(x + 1, y, z)) == id {
                offset_aabb(x, y, z, 0.0625, 0.0, 0.0625, 1.0, 0.875, 0.9375)
            } else {
                offset_aabb(x, y, z, 0.0625, 0.0, 0.0625, 0.9375, 0.875, 0.9375)
            }
        }

        // Ender Chest (130): never connects, always 0.0625..0.9375, 0..0.875.
        130 => offset_aabb(x, y, z, 0.0625, 0.0, 0.0625, 0.9375, 0.875, 0.9375),

        // Redstone wire (55): 0..0.0625
        55 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.0625, 1.0),

        // Crops (wheat=59, carrots=141, potatoes=142) and Nether Wart (115): 0..0.25
        59 | 115 | 141 | 142 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.25, 1.0),

        // Farmland (60): 0..0.9375
        60 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.9375, 1.0),

        // Standing Sign (63) and Standing Banner (176): 0.25..0.75, 0.0..1.0, 0.25..0.75
        63 | 176 => offset_aabb(x, y, z, 0.25, 0.0, 0.25, 0.75, 1.0, 0.75),

        // Doors: wooden_door (64), iron_door (71), spruce..dark_oak (193..=197).
        64 | 71 | 193..=197 => door_selection_bounds(world, x, y, z, meta),

        // Ladder (65): 0.125-thick strip on the backing wall.
        // Exact 1.8.9 `BlockLadder.getStateFromMeta` calls `EnumFacing.getFront(meta)` (`meta % 6`),
        // mapping Y-axis (`0, 1`) to NORTH.
        65 => match meta % 6 {
            3 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 1.0, 0.125), // SOUTH
            4 => offset_aabb(x, y, z, 0.875, 0.0, 0.0, 1.0, 1.0, 1.0), // WEST
            5 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 0.125, 1.0, 1.0), // EAST
            _ => offset_aabb(x, y, z, 0.0, 0.0, 0.875, 1.0, 1.0, 1.0), // NORTH (2, 0, 1)
        },

        // Wall Sign (68): y = 0.28125..0.78125, 0.125 thick on backing wall (`EnumFacing.getFront(meta)`).
        68 => match meta % 6 {
            3 => offset_aabb(x, y, z, 0.0, 0.28125, 0.0, 1.0, 0.78125, 0.125), // SOUTH
            4 => offset_aabb(x, y, z, 0.875, 0.28125, 0.0, 1.0, 0.78125, 1.0), // WEST
            5 => offset_aabb(x, y, z, 0.0, 0.28125, 0.0, 0.125, 0.78125, 1.0), // EAST
            _ => offset_aabb(x, y, z, 0.0, 0.28125, 0.875, 1.0, 0.78125, 1.0), // NORTH (2, 0, 1)
        },

        // Wall Banner (177): y = 0.0..0.78125, 0.125 thick on backing wall (`EnumFacing.getFront(meta)`).
        177 => match meta % 6 {
            3 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.78125, 0.125), // SOUTH
            4 => offset_aabb(x, y, z, 0.875, 0.0, 0.0, 1.0, 0.78125, 1.0), // WEST
            5 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 0.125, 0.78125, 1.0), // EAST
            _ => offset_aabb(x, y, z, 0.0, 0.0, 0.875, 1.0, 0.78125, 1.0), // NORTH (2, 0, 1)
        },

        // Lever (69): exact BlockLever.setBlockBoundsBasedOnState.
        69 => match meta & 7 {
            1 => offset_aabb(x, y, z, 0.0, 0.2, 0.3125, 0.375, 0.8, 0.6875),   // EAST
            2 => offset_aabb(x, y, z, 0.625, 0.2, 0.3125, 1.0, 0.8, 0.6875),   // WEST
            3 => offset_aabb(x, y, z, 0.3125, 0.2, 0.0, 0.6875, 0.8, 0.375),   // SOUTH
            4 => offset_aabb(x, y, z, 0.3125, 0.2, 0.625, 0.6875, 0.8, 1.0),   // NORTH
            5 | 6 => offset_aabb(x, y, z, 0.25, 0.0, 0.25, 0.75, 0.6, 0.75),   // UP_Z / UP_X
            _ => offset_aabb(x, y, z, 0.25, 0.4, 0.25, 0.75, 1.0, 0.75),       // DOWN_X (0) / DOWN_Z (7)
        },

        // Pressure plates: stone (70), wooden (72), weighted light (147), weighted heavy (148).
        70 | 72 => {
            let max_y = if meta == 1 { 0.03125 } else { 0.0625 };
            offset_aabb(x, y, z, 0.0625, 0.0, 0.0625, 0.9375, max_y, 0.9375)
        }
        147 | 148 => {
            let max_y = if meta > 0 { 0.03125 } else { 0.0625 };
            offset_aabb(x, y, z, 0.0625, 0.0, 0.0625, 0.9375, max_y, 0.9375)
        }

        // Buttons: stone_button (77), wooden_button (143).
        77 | 143 => {
            let depth = if (meta & 8) != 0 { 0.0625 } else { 0.125 };
            match meta & 7 {
                0 => offset_aabb(x, y, z, 0.3125, 1.0 - depth, 0.375, 0.6875, 1.0, 0.625), // DOWN
                1 => offset_aabb(x, y, z, 0.0, 0.375, 0.3125, depth, 0.625, 0.6875),       // EAST
                2 => offset_aabb(x, y, z, 1.0 - depth, 0.375, 0.3125, 1.0, 0.625, 0.6875), // WEST
                3 => offset_aabb(x, y, z, 0.3125, 0.375, 0.0, 0.6875, 0.625, depth),       // SOUTH
                4 => offset_aabb(x, y, z, 0.3125, 0.375, 1.0 - depth, 0.6875, 0.625, 1.0), // NORTH
                _ => offset_aabb(x, y, z, 0.3125, 0.0, 0.375, 0.6875, depth, 0.625),       // UP (5+)
            }
        }

        // Snow layer (78): BlockSnow.setBlockBoundsBasedOnState uses LAYERS = (meta & 7) + 1 -> LAYERS / 8.0.
        78 => {
            let layers = (meta & 7) + 1;
            offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, (layers as f64) * 0.125, 1.0)
        }

        // Cactus (81): exact BlockCactus.getSelectedBoundingBox (0.0625..0.9375 horizontally, 0..1 vertically).
        81 => offset_aabb(x, y, z, 0.0625, 0.0, 0.0625, 0.9375, 1.0, 0.9375),

        // Sugar cane / Reeds (83): 0.125..0.875, 0..1, 0.125..0.875.
        83 => offset_aabb(x, y, z, 0.125, 0.0, 0.125, 0.875, 1.0, 0.875),

        // Fences: oak (85), nether_brick (113), spruce..acacia (188..=192).
        85 | 113 | 188..=192 => {
            let north = can_fence_connect(id, world.lookup_block_state(x, y, z - 1));
            let south = can_fence_connect(id, world.lookup_block_state(x, y, z + 1));
            let west = can_fence_connect(id, world.lookup_block_state(x - 1, y, z));
            let east = can_fence_connect(id, world.lookup_block_state(x + 1, y, z));
            let min_x = if west { 0.0 } else { 0.375 };
            let max_x = if east { 1.0 } else { 0.625 };
            let min_z = if north { 0.0 } else { 0.375 };
            let max_z = if south { 1.0 } else { 0.625 };
            offset_aabb(x, y, z, min_x, 0.0, min_z, max_x, 1.0, max_z)
        }

        // Soul sand (88): exact BlockSoulSand.getSelectedBoundingBox is full cube (collision is 0..0.875).
        88 => Aabb::unit_block(x, y, z),

        // Nether portal (90): exact 1.8.9 `BlockPortal.getStateFromMeta` (`BlockPortal.java:202`):
        // `(meta & 3) == 2 ? EnumFacing.Axis.Z : EnumFacing.Axis.X` (metas 0, 1, 3 are all Axis X!).
        90 => {
            if (meta & 3) == 2 {
                offset_aabb(x, y, z, 0.375, 0.0, 0.0, 0.625, 1.0, 1.0)
            } else {
                offset_aabb(x, y, z, 0.0, 0.0, 0.375, 1.0, 1.0, 0.625)
            }
        }

        // Cake (92): min_x = (1 + bites * 2) / 16 = 0.0625 + bites * 0.125, y = 0..0.5, z = 0.0625..0.9375.
        92 => {
            let bites = (meta & 7).min(6);
            let min_x = 0.0625 + (bites as f64) * 0.125;
            offset_aabb(x, y, z, min_x, 0.0, 0.0625, 0.9375, 0.5, 0.9375)
        }

        // Redstone repeaters (93, 94) and comparators (149, 150): 0..0.125.
        93 | 94 | 149 | 150 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.125, 1.0),

        // Trapdoors: wooden (96), iron (167).
        96 | 167 => {
            let open = (meta & 4) != 0;
            if open {
                match meta & 3 {
                    0 => offset_aabb(x, y, z, 0.0, 0.0, 0.8125, 1.0, 1.0, 1.0), // NORTH
                    1 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 1.0, 0.1875), // SOUTH
                    2 => offset_aabb(x, y, z, 0.8125, 0.0, 0.0, 1.0, 1.0, 1.0), // WEST
                    _ => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 0.1875, 1.0, 1.0), // EAST
                }
            } else if (meta & 8) != 0 {
                offset_aabb(x, y, z, 0.0, 0.8125, 0.0, 1.0, 1.0, 1.0) // TOP
            } else {
                offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.1875, 1.0) // BOTTOM
            }
        }

        // Iron bars (101), glass pane (102), stained glass pane (160):
        // Exact 1.8.9 BlockPane.setBlockBoundsBasedOnState (isolated pane spans 0..1 on both axes).
        101 | 102 | 160 => {
            let north = can_pane_connect(world.lookup_block_state(x, y, z - 1));
            let south = can_pane_connect(world.lookup_block_state(x, y, z + 1));
            let west = can_pane_connect(world.lookup_block_state(x - 1, y, z));
            let east = can_pane_connect(world.lookup_block_state(x + 1, y, z));

            let (mut min_x, mut max_x) = (0.4375, 0.5625);
            let (mut min_z, mut max_z) = (0.4375, 0.5625);

            if (!west || !east) && (west || east || north || south) {
                if west {
                    min_x = 0.0;
                } else if east {
                    max_x = 1.0;
                }
            } else {
                min_x = 0.0;
                max_x = 1.0;
            }

            if (!north || !south) && (west || east || north || south) {
                if north {
                    min_z = 0.0;
                } else if south {
                    max_z = 1.0;
                }
            } else {
                min_z = 0.0;
                max_z = 1.0;
            }

            offset_aabb(x, y, z, min_x, 0.0, min_z, max_x, 1.0, max_z)
        }

        // Pumpkin / Melon stems (104, 105): 0.375..0.625, height = (age * 2 + 2) / 16.
        104 | 105 => {
            let age = (meta & 7) as f64;
            let max_y = (age * 2.0 + 2.0) / 16.0;
            offset_aabb(x, y, z, 0.375, 0.0, 0.375, 0.625, max_y, 0.625)
        }

        // Vine (106): exact BlockVine.setBlockBoundsBasedOnState (meta bits: 1=S, 2=W, 4=N, 8=E).
        106 => {
            let mut min_x = 1.0_f64;
            let mut min_y = 1.0_f64;
            let mut min_z = 1.0_f64;
            let mut max_x = 0.0_f64;
            let mut max_y = 0.0_f64;
            let mut max_z = 0.0_f64;
            let mut has_side = false;

            if (meta & 2) != 0 {
                // WEST
                max_x = max_x.max(0.0625);
                min_x = 0.0;
                min_y = 0.0;
                max_y = 1.0;
                min_z = 0.0;
                max_z = 1.0;
                has_side = true;
            }
            if (meta & 8) != 0 {
                // EAST
                min_x = min_x.min(0.9375);
                max_x = 1.0;
                min_y = 0.0;
                max_y = 1.0;
                min_z = 0.0;
                max_z = 1.0;
                has_side = true;
            }
            if (meta & 4) != 0 {
                // NORTH
                max_z = max_z.max(0.0625);
                min_z = 0.0;
                min_x = 0.0;
                max_x = 1.0;
                min_y = 0.0;
                max_y = 1.0;
                has_side = true;
            }
            if (meta & 1) != 0 {
                // SOUTH
                min_z = min_z.min(0.9375);
                max_z = 1.0;
                min_x = 0.0;
                max_x = 1.0;
                min_y = 0.0;
                max_y = 1.0;
                has_side = true;
            }
            if !has_side && can_vine_attach_to(world.lookup_block_state(x, y + 1, z)) {
                min_y = min_y.min(0.9375);
                max_y = 1.0;
                min_x = 0.0;
                max_x = 1.0;
                min_z = 0.0;
                max_z = 1.0;
            }
            // Exact 1.8.9 `BlockVine.setBlockBoundsBasedOnState` (`BlockVine.java:74-133`):
            // when no side is attached and ceiling is not solid, bounds remain inverted `[1,1,1,0,0,0]`.
            offset_aabb(x, y, z, min_x, min_y, min_z, max_x, max_y, max_z)
        }

        // Fence gates: oak (107), spruce..acacia (183..=187).
        107 | 183..=187 => {
            if (meta & 1) == 0 {
                // Facing SOUTH (0) or NORTH (2) -> Axis Z
                offset_aabb(x, y, z, 0.0, 0.0, 0.375, 1.0, 1.0, 0.625)
            } else {
                // Facing WEST (1) or EAST (3) -> Axis X
                offset_aabb(x, y, z, 0.375, 0.0, 0.0, 0.625, 1.0, 1.0)
            }
        }

        // Lily pad (111): 0..0.015625
        111 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.015625, 1.0),

        // Enchanting table (116): 0..0.75
        116 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.75, 1.0),

        // Brewing stand (117): exact 1.8.9 base plate selection bounds (0..0.125).
        117 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.125, 1.0),

        // Cauldron (118) & Hopper (154): exact 1.8.9 selection bounds are full unit cube.
        118 | 154 => Aabb::unit_block(x, y, z),

        // End portal (119): 0..0.0625
        119 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.0625, 1.0),

        // End portal frame (120): 0..0.8125
        120 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.8125, 1.0),

        // Dragon egg (122): 0.0625..0.9375 horizontally, 0..1 vertically.
        122 => offset_aabb(x, y, z, 0.0625, 0.0, 0.0625, 0.9375, 1.0, 0.9375),

        // Cocoa (127): exact BlockCocoa.setBlockBoundsBasedOnState.
        127 => {
            let age = ((meta >> 2) & 3).min(2) as f64;
            let width = 4.0 + age * 2.0;
            let height = 5.0 + age * 2.0;
            let half_w = width / 2.0;
            let min_y = (12.0 - height) / 16.0;
            match meta & 3 {
                // SOUTH (0)
                0 => offset_aabb(
                    x,
                    y,
                    z,
                    (8.0 - half_w) / 16.0,
                    min_y,
                    (15.0 - width) / 16.0,
                    (8.0 + half_w) / 16.0,
                    0.75,
                    0.9375,
                ),
                // WEST (1)
                1 => offset_aabb(
                    x,
                    y,
                    z,
                    0.0625,
                    min_y,
                    (8.0 - half_w) / 16.0,
                    (1.0 + width) / 16.0,
                    0.75,
                    (8.0 + half_w) / 16.0,
                ),
                // NORTH (2)
                2 => offset_aabb(
                    x,
                    y,
                    z,
                    (8.0 - half_w) / 16.0,
                    min_y,
                    0.0625,
                    (8.0 + half_w) / 16.0,
                    0.75,
                    (1.0 + width) / 16.0,
                ),
                // EAST (3)
                _ => offset_aabb(
                    x,
                    y,
                    z,
                    (15.0 - width) / 16.0,
                    min_y,
                    (8.0 - half_w) / 16.0,
                    0.9375,
                    0.75,
                    (8.0 + half_w) / 16.0,
                ),
            }
        }

        // Tripwire hook (131): facing = EnumFacing.getHorizontal(meta & 3).
        131 => match meta & 3 {
            0 => offset_aabb(x, y, z, 0.3125, 0.2, 0.0, 0.6875, 0.8, 0.375),   // SOUTH
            1 => offset_aabb(x, y, z, 0.625, 0.2, 0.3125, 1.0, 0.8, 0.6875),   // WEST
            2 => offset_aabb(x, y, z, 0.3125, 0.2, 0.625, 0.6875, 0.8, 1.0),   // NORTH
            _ => offset_aabb(x, y, z, 0.0, 0.2, 0.3125, 0.375, 0.8, 0.6875),   // EAST
        },

        // Tripwire (132): exact BlockTripWire.setBlockBoundsBasedOnState.
        132 => {
            let suspended = (meta & 2) != 0;
            let attached = (meta & 4) != 0;
            if !suspended {
                offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.09375, 1.0)
            } else if !attached {
                offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.5, 1.0)
            } else {
                offset_aabb(x, y, z, 0.0, 0.0625, 0.0, 1.0, 0.15625, 1.0)
            }
        }

        // Cobblestone wall (139): exact BlockWall.setBlockBoundsBasedOnState.
        139 => {
            let north = can_wall_connect(world.lookup_block_state(x, y, z - 1));
            let south = can_wall_connect(world.lookup_block_state(x, y, z + 1));
            let west = can_wall_connect(world.lookup_block_state(x - 1, y, z));
            let east = can_wall_connect(world.lookup_block_state(x + 1, y, z));

            let mut min_x = if west { 0.0 } else { 0.25 };
            let mut max_x = if east { 1.0 } else { 0.75 };
            let mut min_z = if north { 0.0 } else { 0.25 };
            let mut max_z = if south { 1.0 } else { 0.75 };
            let mut max_y = 1.0;

            if north && south && !west && !east {
                max_y = 0.8125;
                min_x = 0.3125;
                max_x = 0.6875;
            } else if !north && !south && west && east {
                max_y = 0.8125;
                min_z = 0.3125;
                max_z = 0.6875;
            }

            offset_aabb(x, y, z, min_x, 0.0, min_z, max_x, max_y, max_z)
        }

        // Flower pot (140): 0.3125..0.6875, 0..0.375, 0.3125..0.6875.
        140 => offset_aabb(x, y, z, 0.3125, 0.0, 0.3125, 0.6875, 0.375, 0.6875),

        // Skull (144): exact BlockSkull.setBlockBoundsBasedOnState.
        144 => match meta & 7 {
            2 => offset_aabb(x, y, z, 0.25, 0.25, 0.5, 0.75, 0.75, 1.0), // NORTH
            3 => offset_aabb(x, y, z, 0.25, 0.25, 0.0, 0.75, 0.75, 0.5), // SOUTH
            4 => offset_aabb(x, y, z, 0.5, 0.25, 0.25, 1.0, 0.75, 0.75), // WEST
            5 => offset_aabb(x, y, z, 0.0, 0.25, 0.25, 0.5, 0.75, 0.75), // EAST
            _ => offset_aabb(x, y, z, 0.25, 0.0, 0.25, 0.75, 0.5, 0.75), // UP (floor)
        },

        // Anvil (145): facing = EnumFacing.getHorizontal(meta & 3).
        // Axis X (WEST=1, EAST=3) -> z 0.125..0.875; Axis Z (SOUTH=0, NORTH=2) -> x 0.125..0.875.
        145 => {
            if (meta & 1) == 1 {
                offset_aabb(x, y, z, 0.0, 0.0, 0.125, 1.0, 1.0, 0.875)
            } else {
                offset_aabb(x, y, z, 0.125, 0.0, 0.0, 0.875, 1.0, 1.0)
            }
        }

        // Daylight detectors (151, 178): 0..0.375
        151 | 178 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.375, 1.0),

        // Carpet (171): 0..0.0625
        171 => offset_aabb(x, y, z, 0.0, 0.0, 0.0, 1.0, 0.0625, 1.0),

        // All other blocks: full unit cube.
        _ => Aabb::unit_block(x, y, z),
    };

    Some(bb)
}

// ============================================================================
// Fluid height, flow vector, and push acceleration (BlockLiquid + World)
// ============================================================================

/// Exact Minecraft 1.8.9 `BlockLiquid.getLiquidHeightPercent(int meta)`.
///
/// Returns `((meta >= 8 ? 0 : meta) + 1) / 9.0`.
/// Note: in vanilla 1.8.9 this value is the *drop* from the top of the block, so the fluid
/// surface is at `y + 1.0 - liquid_height_percent(meta)`.
#[inline]
pub fn liquid_height_percent(meta: u8) -> f32 {
    let clamped = if meta >= 8 { 0 } else { meta };
    (clamped as f32 + 1.0) / 9.0
}

#[inline]
const fn is_matching_liquid(state: u16, is_lava: bool) -> bool {
    let id = blocks::block_id(state);
    if is_lava {
        id == 10 || id == 11
    } else {
        id == 8 || id == 9
    }
}

/// Vanilla 1.8.9 `Material.blocksMovement()` for a block state.
#[inline]
const fn material_blocks_movement(state: u16) -> bool {
    let id = blocks::block_id(state);
    if id == 0 || id >= crate::BLOCK_ID_COUNT as u16 {
        return false;
    }
    // Non-blocking materials in 1.8.9 Material.java:
    // - MaterialTransparent: air (0), fire (51)
    // - MaterialLiquid: water (8, 9), lava (10, 11)
    // - MaterialLogic: plants (6, 37..=40, 59, 83, 104, 105, 111, 115, 141, 142, 175),
    //   vine (31, 32, 106), circuits (27, 28, 50, 55, 65, 66, 69, 75..=77, 93, 94, 131, 132,
    //   140, 143, 144, 149, 150, 157), carpet (171), snow_layer (78)
    // - MaterialPortal: portal (90), end_portal (119)
    // - Material.web: web (30) overrides blocksMovement() -> false
    !matches!(
        id,
        0 | 6
            | 8..=11
            | 27
            | 28
            | 30..=32
            | 37..=40
            | 50
            | 51
            | 55
            | 59
            | 65
            | 66
            | 69
            | 75..=78
            | 83
            | 90
            | 93
            | 94
            | 104..=106
            | 111
            | 115
            | 119
            | 127
            | 131
            | 132
            | 140..=144
            | 149
            | 150
            | 157
            | 171
            | 175
    )
}

/// Vanilla 1.8.9 `Material.isSolid()` for a block state.
#[inline]
const fn material_is_solid(state: u16) -> bool {
    let id = blocks::block_id(state);
    // Identical to material_blocks_movement except Material.web (30) has isSolid() == true.
    id == 30 || material_blocks_movement(state)
}

/// Vanilla 1.8.9 `BlockLiquid.isBlockSolid` for horizontal directions (`EnumFacing.Plane.HORIZONTAL`).
#[inline]
const fn is_block_solid_for_liquid(state: u16, is_lava: bool) -> bool {
    if is_matching_liquid(state, is_lava) {
        return false;
    }
    // Material.ice (79) returns false in BlockLiquid.isBlockSolid (packed_ice 174 is solid).
    if blocks::block_id(state) == 79 {
        return false;
    }
    material_is_solid(state)
}

/// Shared block queries for fluid flow, selection bounds and voxel rays.
/// A non-client view need not expose animated piston data. Moving piston
/// blocks are excluded by the ray selector regardless of this extra data.
pub trait BlockStateLookup {
    fn lookup_block_state(&self, x: i32, y: i32, z: i32) -> u16;

    fn moving_piston_at(&self, _pos: BlockPos) -> Option<&crate::MovingPistonClient> {
        None
    }
}

impl BlockStateLookup for ClientWorld {
    #[inline]
    fn lookup_block_state(&self, x: i32, y: i32, z: i32) -> u16 {
        self.get_block(x, y, z)
    }

    #[inline]
    fn moving_piston_at(&self, pos: BlockPos) -> Option<&crate::MovingPistonClient> {
        self.moving_pistons.get(&pos)
    }
}

/// Vanilla 1.8.9 `BlockLiquid.getEffectiveFlowDecay`: returns `-1` if not matching liquid,
/// `0` if level `>= 8`, otherwise `level` (`0..=7`).
#[inline]
fn effective_flow_decay<W: BlockStateLookup + ?Sized>(
    world: &W,
    x: i32,
    y: i32,
    z: i32,
    is_lava: bool,
) -> i32 {
    let state = world.lookup_block_state(x, y, z);
    if !is_matching_liquid(state, is_lava) {
        return -1;
    }
    let level = blocks::meta(state) as i32;
    if level >= 8 { 0 } else { level }
}

/// Vanilla 1.8.9 `Vec3.normalize()` (returns zero vector when length `< 1.0e-4`).
#[inline]
fn normalize_vec3(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len < 1.0e-4 {
        [0.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// Exact Minecraft 1.8.9 `BlockLiquid.getFlowVector(IBlockAccess, BlockPos)`.
///
/// Compares the block's effective flow decay against all 4 cardinal horizontal neighbors
/// (including step-down flow into `neighbor.down()` when the horizontal neighbor does not
/// block movement), adds the `(0, -6, 0)` falling-liquid downward vector when `level >= 8`
/// and any cardinal neighbor (at `y` or `y + 1`) is solid, and normalizes the result.
pub fn compute_liquid_flow_vector<W: BlockStateLookup + ?Sized>(
    world: &W,
    x: i32,
    y: i32,
    z: i32,
    is_lava: bool,
) -> [f64; 3] {
    let self_state = world.lookup_block_state(x, y, z);
    if !is_matching_liquid(self_state, is_lava) {
        return [0.0, 0.0, 0.0];
    }

    let self_level = blocks::meta(self_state);
    let my_decay = if self_level >= 8 { 0 } else { self_level as i32 };
    let mut vec = [0.0_f64; 3];

    // EnumFacing.Plane.HORIZONTAL: NORTH (0,-1), EAST (+1,0), SOUTH (0,+1), WEST (-1,0)
    const HORIZONTAL_OFFSETS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

    for (dx, dz) in HORIZONTAL_OFFSETS {
        let nx = x + dx;
        let nz = z + dz;
        let n_decay = effective_flow_decay(world, nx, y, nz, is_lava);
        if n_decay < 0 {
            let n_state = world.lookup_block_state(nx, y, nz);
            if !material_blocks_movement(n_state) {
                let down_decay = effective_flow_decay(world, nx, y - 1, nz, is_lava);
                if down_decay >= 0 {
                    let diff = down_decay - (my_decay - 8);
                    vec[0] += (dx * diff) as f64;
                    vec[2] += (dz * diff) as f64;
                }
            }
        } else {
            let diff = n_decay - my_decay;
            vec[0] += (dx * diff) as f64;
            vec[2] += (dz * diff) as f64;
        }
    }

    if self_level >= 8 {
        for (dx, dz) in HORIZONTAL_OFFSETS {
            let nx = x + dx;
            let nz = z + dz;
            if is_block_solid_for_liquid(world.lookup_block_state(nx, y, nz), is_lava)
                || is_block_solid_for_liquid(world.lookup_block_state(nx, y + 1, nz), is_lava)
            {
                vec = normalize_vec3(vec);
                vec[1] -= 6.0;
                break;
            }
        }
    }

    normalize_vec3(vec)
}

/// Exact Minecraft 1.8.9 `World.handleMaterialAcceleration(AxisAlignedBB, Material, Entity)`.
///
/// Iterates over every block cell intersecting `entity_bb` using vanilla's loop bounds
/// `[floor(min), floor(max + 1))`, checks each matching liquid block's surface height
/// `(y + 1) - liquid_height_percent(level)`, sums each liquid block's normalized flow
/// vector (`BlockLiquid.modifyAcceleration`), and if the summed vector is non-zero,
/// normalizes it and multiplies by `0.014` (`FLUID_PUSH_ACCELERATION`).
///
/// Returns `(accel_vec, in_fluid)`.
///
/// Note: `Entity.handleWaterMovement()` calls `handleMaterialAcceleration` with
/// `entity_bb.expand(0.0, -0.4000000059604645, 0.0).contract(0.001, 0.001, 0.001)`.
#[cfg(test)]
fn compute_fluid_push_acceleration(
    world: &ClientWorld,
    entity_bb: Aabb,
    is_lava: bool,
) -> ([f64; 3], bool) {
    if entity_bb.has_nan() {
        return ([0.0, 0.0, 0.0], false);
    }

    let min_x = jmath::floor_double(entity_bb.min_x);
    let max_x = jmath::floor_double(entity_bb.max_x + 1.0);
    let raw_min_y = jmath::floor_double(entity_bb.min_y);
    let raw_max_y = jmath::floor_double(entity_bb.max_y + 1.0);
    let min_y = raw_min_y.max(0);
    let max_y = raw_max_y.min(256);
    let min_z = jmath::floor_double(entity_bb.min_z);
    let max_z = jmath::floor_double(entity_bb.max_z + 1.0);

    let mut in_fluid = false;
    let mut flow_sum = [0.0_f64; 3];

    for x in min_x..max_x {
        for y in min_y..max_y {
            for z in min_z..max_z {
                let state = world.lookup_block_state(x, y, z);
                if is_matching_liquid(state, is_lava) {
                    let level = blocks::meta(state);
                    let surface_y = (y + 1) as f64 - (liquid_height_percent(level) as f64);
                    if (raw_max_y as f64) >= surface_y {
                        in_fluid = true;
                        let flow = compute_liquid_flow_vector(world, x, y, z, is_lava);
                        flow_sum[0] += flow[0];
                        flow_sum[1] += flow[1];
                        flow_sum[2] += flow[2];
                    }
                }
            }
        }
    }

    let len =
        (flow_sum[0] * flow_sum[0] + flow_sum[1] * flow_sum[1] + flow_sum[2] * flow_sum[2]).sqrt();
    if len > 0.0 {
        let dir = normalize_vec3(flow_sum);
        (
            [
                dir[0] * FLUID_PUSH_ACCELERATION,
                dir[1] * FLUID_PUSH_ACCELERATION,
                dir[2] * FLUID_PUSH_ACCELERATION,
            ],
            in_fluid,
        )
    } else {
        ([0.0, 0.0, 0.0], in_fluid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(id: u16, meta: u8) -> u16 {
        (id << 4) | ((meta & 0xF) as u16)
    }

    #[test]
    fn air_and_liquids_have_no_selection_bounds() {
        let world = ClientWorld::new();
        assert_eq!(selection_bounds_for_block(&world, 0, 64, 0, blocks::AIR), None);
        assert_eq!(selection_bounds_for_block(&world, 0, 64, 0, state(8, 0)), None);
        assert_eq!(selection_bounds_for_block(&world, 0, 64, 0, state(9, 0)), None);
        assert_eq!(selection_bounds_for_block(&world, 0, 64, 0, state(10, 0)), None);
        assert_eq!(selection_bounds_for_block(&world, 0, 64, 0, state(11, 0)), None);
    }

    #[test]
    fn chest_single_double_and_ender_bounds() {
        let mut world = ClientWorld::new();
        let chest = state(54, 2);
        let trapped = state(146, 2);
        let ender = state(130, 2);

        // Isolated single chest: 0.0625..0.9375, 0..0.875, 0.0625..0.9375.
        world.set_block(0, 64, 0, chest);
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, chest),
            Some(Aabb::from_raw(0.0625, 64.0, 0.0625, 0.9375, 64.875, 0.9375))
        );

        // Adjacent chest on East (+X) connects both halves along X.
        world.set_block(1, 64, 0, chest);
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, chest),
            Some(Aabb::from_raw(0.0625, 64.0, 0.0625, 1.0, 64.875, 0.9375))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 1, 64, 0, chest),
            Some(Aabb::from_raw(1.0, 64.0, 0.0625, 1.9375, 64.875, 0.9375))
        );

        // Trapped chest next to normal chest does NOT connect (different block ID).
        world.set_block(5, 64, 0, chest);
        world.set_block(6, 64, 0, trapped);
        assert_eq!(
            selection_bounds_for_block(&world, 5, 64, 0, chest),
            Some(Aabb::from_raw(5.0625, 64.0, 0.0625, 5.9375, 64.875, 0.9375))
        );

        // Ender chest never connects.
        world.set_block(10, 64, 0, ender);
        world.set_block(11, 64, 0, ender);
        assert_eq!(
            selection_bounds_for_block(&world, 10, 64, 0, ender),
            Some(Aabb::from_raw(10.0625, 64.0, 0.0625, 10.9375, 64.875, 0.9375))
        );
    }

    #[test]
    fn door_closed_open_left_and_right_hinge_bounds() {
        let mut world = ClientWorld::new();

        // Lower half facing EAST (meta=0, closed), upper half left hinge (meta=8).
        world.set_block(0, 64, 0, state(64, 0));
        world.set_block(0, 65, 0, state(64, 8));
        // Both halves share exact 0.1875-thick West wall bounds.
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(64, 0)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 0.1875, 65.0, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 65, 0, state(64, 8)),
            Some(Aabb::from_raw(0.0, 65.0, 0.0, 0.1875, 66.0, 1.0))
        );

        // Open same door (lower meta |= 4 -> 4) with left hinge (upper meta=8): swings to North wall (z=0..0.1875).
        world.set_block(0, 64, 0, state(64, 4));
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(64, 4)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 65.0, 0.1875))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 65, 0, state(64, 8)),
            Some(Aabb::from_raw(0.0, 65.0, 0.0, 1.0, 66.0, 0.1875))
        );

        // Right hinge (upper meta=9): swings to South wall (z=0.8125..1.0).
        world.set_block(0, 65, 0, state(64, 9));
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(64, 4)),
            Some(Aabb::from_raw(0.0, 64.0, 0.8125, 1.0, 65.0, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 65, 0, state(64, 9)),
            Some(Aabb::from_raw(0.0, 65.0, 0.8125, 1.0, 66.0, 1.0))
        );
    }

    #[test]
    fn trapdoor_closed_bottom_top_and_open_bounds() {
        let world = ClientWorld::new();
        // Closed bottom (meta=0): y = 0..0.1875
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(96, 0)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 64.1875, 1.0))
        );
        // Closed top (meta=8): y = 0.8125..1.0
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(96, 8)),
            Some(Aabb::from_raw(0.0, 64.8125, 0.0, 1.0, 65.0, 1.0))
        );
        // Open facing North (meta=4): z = 0.8125..1.0
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(96, 4)),
            Some(Aabb::from_raw(0.0, 64.0, 0.8125, 1.0, 65.0, 1.0))
        );
        // Open iron trapdoor facing East (meta = 3 | 4 | 8 = 15): x = 0..0.1875
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(167, 15)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 0.1875, 65.0, 1.0))
        );
    }

    #[test]
    fn cake_bites_shrink_min_x_by_eighth_per_bite() {
        let world = ClientWorld::new();
        for bites in 0u8..=6 {
            let bb = selection_bounds_for_block(&world, 2, 64, 3, state(92, bites)).unwrap();
            let expected_min_x = 2.0 + 0.0625 + (bites as f64) * 0.125;
            assert_eq!(
                bb,
                Aabb::from_raw(expected_min_x, 64.0, 3.0625, 2.9375, 64.5, 3.9375)
            );
        }
    }

    #[test]
    fn glass_pane_and_iron_bars_nsew_connections() {
        let mut world = ClientWorld::new();
        let pane = state(102, 0);
        let bars = state(101, 0);

        // Isolated pane in 1.8.9 spans full 0..1 cross on both X and Z.
        world.set_block(0, 64, 0, pane);
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, pane),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 65.0, 1.0))
        );

        // Connect only North to stone -> thin X strip (0.4375..0.5625), Z from 0.0..0.5625.
        world.set_block(0, 64, -1, blocks::STONE);
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, pane),
            Some(Aabb::from_raw(0.4375, 64.0, 0.0, 0.5625, 65.0, 0.5625))
        );

        // Connect South to iron bars -> spans full Z (0..1), thin X (0.4375..0.5625).
        world.set_block(0, 64, 1, bars);
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, pane),
            Some(Aabb::from_raw(0.4375, 64.0, 0.0, 0.5625, 65.0, 1.0))
        );

        // Connect East to glass -> X expands to 0.4375..1.0, Z stays 0..1.
        world.set_block(1, 64, 0, blocks::GLASS);
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, pane),
            Some(Aabb::from_raw(0.4375, 64.0, 0.0, 1.0, 65.0, 1.0))
        );
    }

    #[test]
    fn special_blocks_misc_bounds() {
        let mut world = ClientWorld::new();

        // Bed, enchanting table, brewing stand, repeater, flower pot, skull, anvil, snow, carpet, fence.
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(26, 0)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 64.5625, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(116, 0)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 64.75, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(117, 0)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 64.125, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(93, 0)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 64.125, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(140, 0)),
            Some(Aabb::from_raw(0.3125, 64.0, 0.3125, 0.6875, 64.375, 0.6875))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(144, 1)),
            Some(Aabb::from_raw(0.25, 64.0, 0.25, 0.75, 64.5, 0.75))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(145, 0)),
            Some(Aabb::from_raw(0.125, 64.0, 0.0, 0.875, 65.0, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(145, 1)),
            Some(Aabb::from_raw(0.0, 64.0, 0.125, 1.0, 65.0, 0.875))
        );
        // Snow layer meta 0 (1 layer) -> 0.125; meta 7 (8 layers) -> 1.0.
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(78, 0)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 64.125, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(78, 7)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 65.0, 1.0))
        );
        // Pressure plate unpowered vs powered.
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(70, 0)),
            Some(Aabb::from_raw(0.0625, 64.0, 0.0625, 0.9375, 64.0625, 0.9375))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(70, 1)),
            Some(Aabb::from_raw(0.0625, 64.0, 0.0625, 0.9375, 64.03125, 0.9375))
        );
        // Fence isolated vs connected East to stone.
        world.set_block(0, 64, 0, state(85, 0));
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(85, 0)),
            Some(Aabb::from_raw(0.375, 64.0, 0.375, 0.625, 65.0, 0.625))
        );
        world.set_block(1, 64, 0, blocks::STONE);
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(85, 0)),
            Some(Aabb::from_raw(0.375, 64.0, 0.375, 1.0, 65.0, 0.625))
        );

        // Torches: floor (meta=5) vs wall East (meta=1).
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(50, 5)),
            Some(Aabb::from_raw(0.4, 64.0, 0.4, 0.6, 64.6, 0.6))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(50, 1)),
            Some(Aabb::from_raw(0.0, 64.2, 0.35, 0.3, 64.8, 0.65))
        );

        // Lever: floor (meta=5) vs ceiling (meta=0) vs wall North (meta=4).
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(69, 5)),
            Some(Aabb::from_raw(0.25, 64.0, 0.25, 0.75, 64.6, 0.75))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(69, 0)),
            Some(Aabb::from_raw(0.25, 64.4, 0.25, 0.75, 65.0, 0.75))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(69, 4)),
            Some(Aabb::from_raw(0.3125, 64.2, 0.625, 0.6875, 64.8, 1.0))
        );

        // Button: East unpowered (meta=1, depth 0.125) vs powered (meta=9, depth 0.0625).
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(77, 1)),
            Some(Aabb::from_raw(0.0, 64.375, 0.3125, 0.125, 64.625, 0.6875))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(77, 9)),
            Some(Aabb::from_raw(0.0, 64.375, 0.3125, 0.0625, 64.625, 0.6875))
        );

        // Slabs (bottom & top), carpet, soul sand, stairs, cauldron, hopper.
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(44, 0)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 64.5, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(44, 8)),
            Some(Aabb::from_raw(0.0, 64.5, 0.0, 1.0, 65.0, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(171, 0)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 64.0625, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(88, 0)),
            Some(Aabb::unit_block(0, 64, 0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(53, 0)),
            Some(Aabb::unit_block(0, 64, 0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(118, 0)),
            Some(Aabb::unit_block(0, 64, 0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(154, 0)),
            Some(Aabb::unit_block(0, 64, 0))
        );

        // Cobblestone wall straight N-S line drops height to 0.8125 and narrows X to 0.3125..0.6875.
        world.set_block(5, 64, 5, state(139, 0));
        world.set_block(5, 64, 4, state(139, 0));
        world.set_block(5, 64, 6, state(139, 0));
        assert_eq!(
            selection_bounds_for_block(&world, 5, 64, 5, state(139, 0)),
            Some(Aabb::from_raw(5.3125, 64.0, 5.0, 5.6875, 64.8125, 6.0))
        );
    }

    #[test]
    fn water_step_down_flow_and_lava_push_isolation() {
        let mut world = ClientWorld::new();
        // Water source at (0, 64, 0), air at (1, 64, 0), falling water (meta=8) at (1, 63, 0).
        // Effective decay at (1, 63, 0) is 0 -> diff = 0 - (0 - 8) = +8 toward +X!
        world.set_block(0, 63, 0, blocks::STONE);
        world.set_block(0, 64, 0, state(9, 0));
        world.set_block(1, 63, 0, state(8, 8));

        let flow = compute_liquid_flow_vector(&world, 0, 64, 0, false);
        assert!((flow[0] - 1.0).abs() < 1e-9, "expected +X flow into dropoff, got {flow:?}");

        // Blocking (1, 64, 0) with stone prevents the step-down check -> zero flow.
        world.set_block(1, 64, 0, blocks::STONE);
        assert_eq!(compute_liquid_flow_vector(&world, 0, 64, 0, false), [0.0, 0.0, 0.0]);

        // Flowing lava channel toward +Z (South) at (10, 64, 0..=2).
        world.set_block(10, 64, 0, state(11, 0));
        world.set_block(10, 64, 1, state(10, 2));
        world.set_block(10, 64, 2, state(10, 4));
        // Adjacent water at (11, 64, 1) must not affect lava flow decay.
        world.set_block(11, 64, 1, state(8, 7));

        let bb = Aabb::for_entity(10.5, 64.0, 1.5, 0.6, 1.8);
        let (accel, in_lava) = compute_fluid_push_acceleration(&world, bb, true);
        assert!(in_lava);
        assert!(accel[0].abs() < 1e-9, "got {accel:?}");
        assert!(accel[1].abs() < 1e-9, "got {accel:?}");
        assert!((accel[2] - FLUID_PUSH_ACCELERATION).abs() < 1e-9, "got {accel:?}");
    }

    #[test]
    fn liquid_height_percent_matches_189() {
        assert!((liquid_height_percent(0) - (1.0 / 9.0)).abs() < 1e-6);
        assert!((liquid_height_percent(1) - (2.0 / 9.0)).abs() < 1e-6);
        assert!((liquid_height_percent(7) - (8.0 / 9.0)).abs() < 1e-6);
        // Falling liquid (meta >= 8) clamps to 0 -> 1/9.
        assert!((liquid_height_percent(8) - (1.0 / 9.0)).abs() < 1e-6);
        assert!((liquid_height_percent(15) - (1.0 / 9.0)).abs() < 1e-6);
    }

    #[test]
    fn flowing_water_push_direction_and_acceleration() {
        let mut world = ClientWorld::new();
        // Water channel flowing East (+X) from x=0 (source, level 0) to x=3 (level 3).
        for x in 0..=3 {
            world.set_block(x, 63, 0, blocks::STONE);
            world.set_block(x, 64, 0, state(8, x as u8));
        }

        // Flow vector at x=1 points strictly +X (1.0, 0.0, 0.0).
        let flow = compute_liquid_flow_vector(&world, 1, 64, 0, false);
        assert!((flow[0] - 1.0).abs() < 1e-9, "got {flow:?}");
        assert!(flow[1].abs() < 1e-9, "got {flow:?}");
        assert!(flow[2].abs() < 1e-9, "got {flow:?}");

        // Entity standing in the flowing stream at x=1.5 gets pushed +X by exact 0.014 blocks/tick^2.
        let entity_bb = Aabb::for_entity(1.5, 64.0, 0.5, 0.6, 1.8);
        let (accel, in_water) = compute_fluid_push_acceleration(&world, entity_bb, false);
        assert!(in_water);
        assert!((accel[0] - FLUID_PUSH_ACCELERATION).abs() < 1e-9, "got {accel:?}");
        assert!(accel[1].abs() < 1e-9, "got {accel:?}");
        assert!(accel[2].abs() < 1e-9, "got {accel:?}");

        // Same entity is NOT in lava.
        let (lava_accel, in_lava) = compute_fluid_push_acceleration(&world, entity_bb, true);
        assert!(!in_lava);
        assert_eq!(lava_accel, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn falling_water_against_wall_pushes_downward() {
        let mut world = ClientWorld::new();
        // Falling water (meta = 8) at (0, 64, 0) adjacent to a solid stone wall at (-1, 64, 0).
        world.set_block(-1, 64, 0, blocks::STONE);
        world.set_block(0, 64, 0, state(8, 8));

        let flow = compute_liquid_flow_vector(&world, 0, 64, 0, false);
        assert!(flow[0].abs() < 1e-9, "got {flow:?}");
        assert!((flow[1] - (-1.0)).abs() < 1e-9, "got {flow:?}");
        assert!(flow[2].abs() < 1e-9, "got {flow:?}");

        let entity_bb = Aabb::for_entity(0.5, 64.0, 0.5, 0.6, 1.8);
        let (accel, in_water) = compute_fluid_push_acceleration(&world, entity_bb, false);
        assert!(in_water);
        assert!((accel[1] - (-FLUID_PUSH_ACCELERATION)).abs() < 1e-9, "got {accel:?}");
    }

    #[test]
    fn still_water_pool_has_zero_push_acceleration() {
        let mut world = ClientWorld::new();
        for z in -1..=1 {
            for x in -1..=1 {
                world.set_block(x, 63, z, blocks::STONE);
                world.set_block(x, 64, z, blocks::WATER);
            }
        }
        let entity_bb = Aabb::for_entity(0.5, 64.0, 0.5, 0.6, 1.8);
        let (accel, in_water) = compute_fluid_push_acceleration(&world, entity_bb, false);
        assert!(in_water);
        assert_eq!(accel, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn end_portal_frame_selection_and_collision_boxes_and_pane_fence_189_connections() {
        let mut world = ClientWorld::new();

        // BlockEndPortalFrame (120): selection bounds always 0..0.8125 (`setBlockBoundsForItemRender`).
        assert_eq!(
            selection_bounds_for_block(&world, 3, 64, 5, state(120, 0)),
            Some(Aabb::from_raw(3.0, 64.0, 5.0, 4.0, 64.8125, 6.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 3, 64, 5, state(120, 4)),
            Some(Aabb::from_raw(3.0, 64.0, 5.0, 4.0, 64.8125, 6.0))
        );

        // BlockEndPortalFrame.addCollisionBoxesToList: base [0..1, 0..0.8125, 0..1],
        // plus eye [0.3125..0.6875, 0.8125..1.0, 0.3125..0.6875] ONLY when `(meta & 4) != 0`.
        let (base_empty, eye_empty) = end_portal_frame_collision_boxes(3, 64, 5, 2);
        assert_eq!(base_empty, Aabb::from_raw(3.0, 64.0, 5.0, 4.0, 64.8125, 6.0));
        assert_eq!(eye_empty, None);

        let (base_filled, eye_filled) = end_portal_frame_collision_boxes(3, 64, 5, 2 | 4);
        assert_eq!(base_filled, Aabb::from_raw(3.0, 64.0, 5.0, 4.0, 64.8125, 6.0));
        assert_eq!(
            eye_filled,
            Some(Aabb::from_raw(3.3125, 64.8125, 5.3125, 3.6875, 65.0, 5.6875))
        );

        // Glass pane connects to Glowstone (89), TNT (46), Sea Lantern (169) (`Block.isFullBlock() == true`).
        world.set_block(10, 64, 10, state(102, 0));
        world.set_block(11, 64, 10, state(89, 0));
        assert_eq!(
            selection_bounds_for_block(&world, 10, 64, 10, state(102, 0)),
            Some(Aabb::from_raw(10.4375, 64.0, 10.4375, 11.0, 65.0, 10.5625))
        );

        // Fence connects to Slime block (165: `Material.clay.isOpaque() && isFullCube()`)
        // and does NOT connect to Glowstone (89: `Material.glass.isOpaque() == false`).
        world.set_block(20, 64, 20, state(85, 0));
        world.set_block(21, 64, 20, state(165, 0));
        world.set_block(19, 64, 20, state(89, 0));
        assert_eq!(
            selection_bounds_for_block(&world, 20, 64, 20, state(85, 0)),
            Some(Aabb::from_raw(20.375, 64.0, 20.375, 21.0, 65.0, 20.625))
        );
    }

    #[test]
    fn vanilla_189_ladder_mod6_portal_axis_vine_empty_and_piston36_selection_bounds() {
        let mut world = ClientWorld::new();

        // Ladder (65), Wall Sign (68), Wall Banner (177) use `EnumFacing.getFront(meta)` (`meta % 6`):
        // meta=9 -> 9%6=3 (SOUTH), meta=10 -> 4 (WEST), meta=11 -> 5 (EAST), meta=15 -> 3 (SOUTH).
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(65, 9)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 65.0, 0.125))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(65, 10)),
            Some(Aabb::from_raw(0.875, 64.0, 0.0, 1.0, 65.0, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(68, 11)),
            Some(Aabb::from_raw(0.0, 64.28125, 0.0, 0.125, 64.78125, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(177, 15)),
            Some(Aabb::from_raw(0.0, 64.0, 0.0, 1.0, 64.78125, 0.125))
        );

        // Portal (90): `(meta & 3) == 2` is Axis Z; metas 0, 1, 3 are all Axis X.
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(90, 0)),
            Some(Aabb::from_raw(0.0, 64.0, 0.375, 1.0, 65.0, 0.625))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(90, 2)),
            Some(Aabb::from_raw(0.375, 64.0, 0.0, 0.625, 65.0, 1.0))
        );
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(90, 3)),
            Some(Aabb::from_raw(0.0, 64.0, 0.375, 1.0, 65.0, 0.625))
        );

        // Vine (106) meta 0 with air above leaves inverted `[1,1,1,0,0,0]` bounds.
        assert_eq!(
            selection_bounds_for_block(&world, 0, 64, 0, state(106, 0)),
            Some(Aabb::from_raw(1.0, 65.0, 1.0, 0.0, 64.0, 0.0))
        );

        // Moving piston (36): `BlockPistonMoving.setBlockBoundsBasedOnState` shifts stored bounds
        // by `-facing * factor` using `prev_progress` (`getProgress(0.0F)`).
        let pos = BlockPos::new(5, 64, 5);
        world.set_block(pos.x, pos.y, pos.z, state(36, 2));
        world.moving_pistons.insert(
            pos,
            crate::MovingPistonClient {
                pos,
                stored_state: blocks::STONE,
                facing: 5, // EAST (+X)
                extending: true,
                is_head: false,
                progress: 1.0,
                prev_progress: 0.5,
            },
        );
        // factor = 1.0 - 0.5 = 0.5 -> shifted by -0.5 on X -> [4.5..5.5]
        assert_eq!(
            selection_bounds_for_block(&world, 5, 64, 5, state(36, 2)),
            Some(Aabb::from_raw(4.5, 64.0, 5.0, 5.5, 65.0, 6.0))
        );
    }
}
