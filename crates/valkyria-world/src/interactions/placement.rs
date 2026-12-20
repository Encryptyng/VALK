//! Exact vanilla Minecraft 1.8.9 block placement metadata calculator,
//! rail shape & neighbor update solver, and placement entity collision checks.

use valkyria_core::{BlockPos, Face};
use valkyria_physics::Aabb;

use super::{
    can_attach_button_or_lever, can_place_torch_at, can_place_vine_on, has_solid_top_surface,
    horizontal_facing_from_yaw, horizontal_index, is_material_solid, is_normal_cube,
    is_replaceable_at, is_stairs, is_valid_trapdoor_support, offset_pos, opposite_face,
    rotate_y_ccw, rotate_y_cw, sign_rotation_from_yaw,
};
use crate::{BlockShape, ClientWorld, block_props, blocks};

// ============================================================================
// 2. Exact 1.8.9 Placement Metadata Calculator (`compute_placement_state`)
// ============================================================================

/// A single block state write produced by a placement calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockPlacement {
    pub pos: BlockPos,
    /// Full 1.8.9 16-bit block state `(block_id << 4) | meta`.
    pub state: u16,
}

/// Complete placement plan returned by [`compute_placement_state`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacementResult {
    /// Primary block placed (the placed block itself, the merged double slab, the lower half of a
    /// door, or the foot half of a bed).
    pub primary: BlockPlacement,
    /// Optional secondary block placed atomically (upper door half, bed head half, or first neighbor rail update).
    pub secondary: Option<BlockPlacement>,
    /// Additional atomic neighbor updates beyond `secondary` (e.g. 2nd+ adjacent rail rotations).
    pub extra_updates: [Option<BlockPlacement>; 3],
    /// True when placing a single slab merged into an existing matching single slab to create a
    /// double slab (`43`, `125`, or `181`).
    pub merged_double_slab: bool,
}

impl PlacementResult {
    #[inline]
    const fn single(pos: BlockPos, block_id: u16, meta: u8) -> Self {
        Self {
            primary: BlockPlacement {
                pos,
                state: (block_id << 4) | ((meta & 0x0F) as u16),
            },
            secondary: None,
            extra_updates: [None; 3],
            merged_double_slab: false,
        }
    }

    #[inline]
    const fn double_slab(pos: BlockPos, double_block_id: u16, variant: u8) -> Self {
        Self {
            primary: BlockPlacement {
                pos,
                state: (double_block_id << 4) | ((variant & 0x07) as u16),
            },
            secondary: None,
            extra_updates: [None; 3],
            merged_double_slab: true,
        }
    }

    #[inline]
    const fn two_block(
        primary_pos: BlockPos,
        block_id: u16,
        primary_meta: u8,
        secondary_pos: BlockPos,
        secondary_meta: u8,
    ) -> Self {
        Self {
            primary: BlockPlacement {
                pos: primary_pos,
                state: (block_id << 4) | ((primary_meta & 0x0F) as u16),
            },
            secondary: Some(BlockPlacement {
                pos: secondary_pos,
                state: (block_id << 4) | ((secondary_meta & 0x0F) as u16),
            }),
            extra_updates: [None; 3],
            merged_double_slab: false,
        }
    }

    /// Returns all neighbor/secondary block placements (`secondary` followed by all present `extra_updates`).
    pub fn all_neighbor_updates(&self) -> Vec<BlockPlacement> {
        let mut out = Vec::new();
        if let Some(sec) = self.secondary {
            out.push(sec);
        }
        for u in self.extra_updates.into_iter().flatten() {
            out.push(u);
        }
        out
    }
}

/// Maps a 1.8.9 numeric item ID (block item `1..=197` or placeable non-block item `256+`) to the
/// corresponding base block ID placed in the world.
///
/// For signs (`323`) and banners (`425`), returns the standing block ID (`63` / `176`); wall vs
/// standing selection is resolved in [`compute_placement_state`] from `clicked_face`.
#[inline]
pub const fn item_to_block_id(item_id: i16) -> Option<u16> {
    match item_id {
        1..=197 => Some(item_id as u16),
        // Non-block items that place blocks in vanilla 1.8.9 (`Item.registerItems()`)
        287 => Some(132), // string -> tripwire
        295 => Some(59),  // wheat_seeds -> wheat
        323 => Some(63),  // sign -> standing_sign / wall_sign
        324 => Some(64),  // wooden_door -> oak wooden_door
        330 => Some(71),  // iron_door -> iron_door
        331 => Some(55),  // redstone -> redstone_wire
        338 => Some(83),  // reeds -> reeds
        354 => Some(92),  // cake -> cake
        355 => Some(26),  // bed -> bed
        356 => Some(93),  // repeater -> unpowered_repeater
        361 => Some(104), // pumpkin_seeds -> pumpkin_stem
        362 => Some(105), // melon_seeds -> melon_stem
        372 => Some(115), // nether_wart -> nether_wart
        379 => Some(117), // brewing_stand -> brewing_stand
        380 => Some(118), // cauldron -> cauldron
        390 => Some(140), // flower_pot -> flower_pot
        391 => Some(141), // carrot -> carrots
        392 => Some(142), // potato -> potatoes
        397 => Some(144), // skull -> skull
        404 => Some(149), // comparator -> unpowered_comparator
        425 => Some(176), // banner -> standing_banner / wall_banner
        427 => Some(193), // spruce_door -> spruce_door
        428 => Some(194), // birch_door -> birch_door
        429 => Some(195), // jungle_door -> jungle_door
        430 => Some(196), // acacia_door -> acacia_door
        431 => Some(197), // dark_oak_door -> dark_oak_door
        _ => None,
    }
}

/// Computes the 6-direction facing (`0=Down, 1=Up, 2=North, 3=South, 4=West, 5=East`) for pistons,
/// sticky pistons, dispensers, and droppers from player yaw/pitch degrees.
///
/// - `player_pitch_deg >= 45.0` (looking down): faces `Up` (`1`) towards the player.
/// - `player_pitch_deg <= -45.0` (looking up): faces `Down` (`0`) towards the player.
/// - Otherwise: faces `player_horizontal_facing.opposite()` (`2=N, 3=S, 4=W, 5=E`).
#[inline]
pub fn piston_facing_from_yaw_pitch(player_yaw_deg: f32, player_pitch_deg: f32) -> Face {
    if player_pitch_deg >= 45.0 {
        Face::Up
    } else if player_pitch_deg <= -45.0 {
        Face::Down
    } else {
        opposite_face(horizontal_facing_from_yaw(player_yaw_deg))
    }
}

/// Exact vanilla 1.8.9 `BlockPistonBase.getFacingFromEntity` when the caller has exact player
/// coordinates and eye height.
#[inline]
pub fn piston_facing_from_entity_pos(
    place_pos: BlockPos,
    player_x: f64,
    player_eye_y: f64,
    player_z: f64,
    player_yaw_deg: f32,
) -> Face {
    if ((player_x as f32) - (place_pos.x as f32)).abs() < 2.0
        && ((player_z as f32) - (place_pos.z as f32)).abs() < 2.0
    {
        if player_eye_y - (place_pos.y as f64) > 2.0 {
            return Face::Up;
        }
        if (place_pos.y as f64) - player_eye_y > 0.0 {
            return Face::Down;
        }
    }
    opposite_face(horizontal_facing_from_yaw(player_yaw_deg))
}

/// Computes top-half placement flag for slabs and stairs (`BlockSlab.java:81`, `BlockStairs.java:503`):
/// - `Face::Down` -> always top / upside-down (`true`)
/// - `Face::Up` -> always bottom (`false`, even though `hit_y == 1.0` on top of the block below)
/// - Side faces (`North`/`South`/`West`/`East`) -> strict `hit_y > 0.5`
#[inline]
fn is_upper_half_placement(clicked_face: Face, hit_y: f32) -> bool {
    match clicked_face {
        Face::Down => true,
        Face::Up => false,
        Face::North | Face::South | Face::West | Face::East => hit_y > 0.5,
    }
}

/// Computes pillar axis metadata bits (`0=Y, 4=X, 8=Z`) from `clicked_face` for logs and hay.
#[inline]
const fn pillar_axis_bits(clicked_face: Face) -> u8 {
    match clicked_face {
        Face::Up | Face::Down => 0,
        Face::East | Face::West => 4,
        Face::North | Face::South => 8,
    }
}

/// Computes exact 1.8.9 trapdoor facing bits (`0=North, 1=South, 2=West, 3=East`).
#[inline]
const fn trapdoor_facing_bits(face: Face) -> u8 {
    match face {
        Face::North => 0,
        Face::South => 1,
        Face::West => 2,
        Face::East => 3,
        _ => 0,
    }
}

/// Computes exact 1.8.9 stair facing bits (`5 - EnumFacing.getIndex()`:
/// `0=East, 1=West, 2=South, 3=North`).
#[inline]
const fn stair_facing_bits(facing: Face) -> u8 {
    match facing {
        Face::East => 0,
        Face::West => 1,
        Face::South => 2,
        Face::North => 3,
        _ => 0,
    }
}

/// Computes exact 1.8.9 door lower-half facing bits (`0=East, 1=South, 2=West, 3=North`),
/// matching `BlockDoor.getMetaFromState` / `BlockDoor.getStateFromMeta`.
#[inline]
const fn door_lower_facing_bits(facing: Face) -> u8 {
    match facing {
        Face::East => 0,
        Face::South => 1,
        Face::West => 2,
        Face::North => 3,
        _ => 0,
    }
}

/// Returns true if the chest at `pos` already has an adjacent matching chest (`BlockChest.isDoubleChest`).
fn is_double_chest_at(world: &ClientWorld, pos: BlockPos, chest_id: u16) -> bool {
    if blocks::block_id(world.get_block(pos.x, pos.y, pos.z)) != chest_id {
        return false;
    }
    for face in [Face::North, Face::East, Face::South, Face::West] {
        let neighbor_pos = offset_pos(pos, face);
        if blocks::block_id(world.get_block(neighbor_pos.x, neighbor_pos.y, neighbor_pos.z)) == chest_id {
            return true;
        }
    }
    false
}

/// Exact vanilla 1.8.9 chest placement validation (`BlockChest.canPlaceBlockAt`, lines 245-284)
/// and double-chest facing alignment (`BlockChest.onBlockPlacedBy` / `checkForSurroundingChests`).
///
/// Returns `None` if placing a chest at `place_pos` would form a triple or L-shaped chest.
/// Otherwise returns `Some((facing, optional_partner_pos))`.
fn resolve_chest_placement(
    world: &ClientWorld,
    place_pos: BlockPos,
    chest_id: u16,
    player_facing: Face,
) -> Option<(Face, Option<BlockPos>)> {
    let default_facing = opposite_face(player_facing);
    if chest_id == 130 {
        return Some((default_facing, None));
    }

    let mut adjacent_count = 0u8;
    let mut partner_face: Option<Face> = None;
    let mut partner_pos: Option<BlockPos> = None;
    for face in [Face::West, Face::East, Face::North, Face::South] {
        let neighbor_pos = offset_pos(place_pos, face);
        if blocks::block_id(world.get_block(neighbor_pos.x, neighbor_pos.y, neighbor_pos.z)) == chest_id {
            if is_double_chest_at(world, neighbor_pos, chest_id) {
                return None;
            }
            adjacent_count += 1;
            if adjacent_count > 1 {
                return None;
            }
            partner_face = Some(face);
            partner_pos = Some(neighbor_pos);
        }
    }

    let Some(p_face) = partner_face else {
        return Some((default_facing, None));
    };
    let p_pos = partner_pos.unwrap();
    let partner_meta = blocks::meta(world.get_block(p_pos.x, p_pos.y, p_pos.z));

    let facing = match p_face {
        Face::North | Face::South => {
            // Double chest oriented along Z axis -> front must face West (4) or East (5).
            if matches!(default_facing, Face::West | Face::East) {
                default_facing
            } else {
                let mut f = if partner_meta == Face::West as u8 {
                    Face::West
                } else {
                    Face::East
                };
                let west_solid =
                    is_normal_cube(world.get_block(place_pos.x - 1, place_pos.y, place_pos.z))
                        || is_normal_cube(world.get_block(p_pos.x - 1, p_pos.y, p_pos.z));
                let east_solid =
                    is_normal_cube(world.get_block(place_pos.x + 1, place_pos.y, place_pos.z))
                        || is_normal_cube(world.get_block(p_pos.x + 1, p_pos.y, p_pos.z));
                if west_solid && !east_solid {
                    f = Face::East;
                } else if east_solid && !west_solid {
                    f = Face::West;
                }
                f
            }
        }
        Face::West | Face::East => {
            // Double chest oriented along X axis -> front must face North (2) or South (3).
            if matches!(default_facing, Face::North | Face::South) {
                default_facing
            } else {
                let mut f = if partner_meta == Face::North as u8 {
                    Face::North
                } else {
                    Face::South
                };
                let north_solid =
                    is_normal_cube(world.get_block(place_pos.x, place_pos.y, place_pos.z - 1))
                        || is_normal_cube(world.get_block(p_pos.x, p_pos.y, p_pos.z - 1));
                let south_solid =
                    is_normal_cube(world.get_block(place_pos.x, place_pos.y, place_pos.z + 1))
                        || is_normal_cube(world.get_block(p_pos.x, p_pos.y, p_pos.z + 1));
                if north_solid && !south_solid {
                    f = Face::South;
                } else if south_solid && !north_solid {
                    f = Face::North;
                }
                f
            }
        }
        _ => default_facing,
    };

    Some((facing, Some(p_pos)))
}

/// Vanilla 1.8.9 `BlockRailBase.EnumRailDirection` metadata values.
pub const RAIL_NORTH_SOUTH: u8 = 0;
pub const RAIL_EAST_WEST: u8 = 1;
pub const RAIL_ASCENDING_EAST: u8 = 2;
pub const RAIL_ASCENDING_WEST: u8 = 3;
pub const RAIL_ASCENDING_NORTH: u8 = 4;
pub const RAIL_ASCENDING_SOUTH: u8 = 5;
pub const RAIL_SOUTH_EAST: u8 = 6;
pub const RAIL_SOUTH_WEST: u8 = 7;
pub const RAIL_NORTH_WEST: u8 = 8;
pub const RAIL_NORTH_EAST: u8 = 9;

/// Returns `true` if `block_id` is one of the 4 vanilla 1.8.9 rail blocks
/// (`27` powered rail, `28` detector rail, `66` normal rail, `157` activator rail),
/// matching `BlockRailBase.isRailBlock` (delegated to [`crate::block_registry::is_rail_block_id`]).
#[inline]
pub const fn is_rail_block_id(block_id: u16) -> bool {
    crate::block_registry::is_rail_block_id(block_id)
}

/// Computes exact vanilla 1.8.9 single-block placement metadata for block items (`1..=255`)
/// from clicked face (`0=Down..=5=East`), fractional `hit_y`, target block pos, and player
/// pose. Returns `None` if placement on `face` is invalid (e.g. ladder/trapdoor/vine/tripwire
/// hook on vertical faces, torch on bottom face).
///
/// Shared single source of truth used by both `valkyria-world` and `valkyria-server`.
#[allow(clippy::too_many_arguments)]
pub fn compute_basic_block_placement_meta(
    block_id: u16,
    item_damage: i16,
    face: i8,
    hit_y: f32,
    target: BlockPos,
    px: f64,
    py: f64,
    pz: f64,
    eye_height: f64,
    yaw: f32,
) -> Option<u16> {
    let player_facing = horizontal_facing_from_yaw(yaw);
    let horiz = horizontal_index(player_facing);
    let damage = (item_damage as u16) & 0x0F;
    let face_enum = match face {
        0 => Face::Down,
        1 => Face::Up,
        2 => Face::North,
        3 => Face::South,
        4 => Face::West,
        5 => Face::East,
        _ => Face::Up,
    };

    if crate::block_registry::is_single_slab_id(block_id) {
        let variant = (item_damage as u16) & 7;
        let is_top = face == 0 || (face != 1 && hit_y > 0.5);
        return Some(variant | if is_top { 8 } else { 0 });
    }
    if crate::block_registry::is_stairs_id(block_id) {
        let is_top = face == 0 || (face != 1 && hit_y > 0.5);
        return Some(u16::from(stair_facing_bits(player_facing)) | if is_top { 4 } else { 0 });
    }
    if crate::block_registry::is_fence_gate_id(block_id) {
        return Some(u16::from(horiz));
    }

    match block_id {
        // Pistons (29, 33), Dispensers (23), Droppers (158) — BlockPistonBase.getFacingFromEntity
        29 | 33 | 23 | 158 => Some(
            piston_facing_from_entity_pos(target, px, py + eye_height, pz, yaw) as u16,
        ),
        // Logs (17, 162) — axis from face (Y=0, X=4, Z=8)
        17 | 162 => Some(((item_damage as u16) & 3) | u16::from(pillar_axis_bits(face_enum))),
        // Hay Bale (170) — axis from face
        170 => Some(u16::from(pillar_axis_bits(face_enum))),
        // Quartz Block (155): Pillar (damage=2) rotates Y=2, X=3, Z=4
        155 => {
            if item_damage == 2 {
                Some(match face {
                    4 | 5 => 3,
                    2 | 3 => 4,
                    _ => 2,
                })
            } else {
                Some(damage)
            }
        }
        // Furnaces (61, 62), Chests (54, 146), Ender Chest (130) — face player
        61 | 62 | 54 | 146 | 130 => Some(opposite_face(player_facing) as u16),
        // Ladder (65) — horizontal wall face only
        65 => match face {
            2..=5 => Some(face as u16),
            _ => None,
        },
        // Torches (50, 76) — BlockTorch.getMetaFromState
        50 | 76 => match face {
            5 => Some(1), // East
            4 => Some(2), // West
            3 => Some(3), // South
            2 => Some(4), // North
            1 => Some(5), // Up
            _ => None,    // Reject Down
        },
        // Trapdoors (96, 167) — reject vertical faces
        96 | 167 => {
            if !(2..=5).contains(&face) {
                return None;
            }
            Some(u16::from(trapdoor_facing_bits(face_enum)) | if hit_y > 0.5 { 8 } else { 0 })
        }
        // Hopper (154) — opposite clicked face, Up -> Down
        154 => {
            let opp = match face {
                0 | 1 => 0,
                2 => 3,
                3 => 2,
                4 => 5,
                5 => 4,
                _ => 0,
            };
            Some(opp)
        }
        // Buttons (77, 143) — BlockButton.getMetaFromState
        77 | 143 => Some(match face {
            0 => 0,
            5 => 1,
            4 => 2,
            3 => 3,
            2 => 4,
            _ => 5,
        }),
        // Lever (69) — BlockLever.EnumOrientation.forFacings
        69 => Some(match face {
            0 => {
                if horiz == 1 || horiz == 3 {
                    0 // DOWN_X
                } else {
                    7 // DOWN_Z
                }
            }
            1 => {
                if horiz == 0 || horiz == 2 {
                    5 // UP_Z
                } else {
                    6 // UP_X
                }
            }
            5 => 1, // EAST
            4 => 2, // WEST
            3 => 3, // SOUTH
            2 => 4, // NORTH
            _ => 5,
        }),
        // Pumpkins, Jack o'Lantern (86, 91) & End Portal Frame (120) — face player
        86 | 91 | 120 => Some(u16::from((horiz + 2) & 3)),
        // Anvil (145) — (damage << 2) | horiz.rotateY()
        145 => {
            let facing = u16::from((horiz + 1) & 3);
            let anvil_dmg = (item_damage as u16) & 3;
            Some((anvil_dmg << 2) | facing)
        }
        // Leaves (18, 161) — set no_decay bit (| 4) for player-placed leaves
        18 | 161 => Some(((item_damage as u16) & 3) | 4),
        // Vines (106) — BlockVine.onBlockPlaced (attaches to face.opposite())
        106 => match face {
            2 => Some(1), // North face -> attaches South
            5 => Some(2), // East face -> attaches West
            3 => Some(4), // South face -> attaches North
            4 => Some(8), // West face -> attaches East
            _ => None,
        },
        // Huge Mushroom Blocks (`99`, `100`): always places `EnumType.ALL_OUTSIDE` (`meta = 14`)
        99 | 100 => Some(14),
        // Tripwire Hook (131) — reject vertical faces
        131 => match face {
            3 => Some(0), // South
            4 => Some(1), // West
            2 => Some(2), // North
            5 => Some(3), // East
            _ => None,
        },
        _ => Some(damage),
    }
}

/// Returns `true` for rails where `BlockRailBase.isPowered == true` (`27`, `28`, `157`):
/// straight + ascending shapes (`0..=5`) only, bit `0x08` stores powered state, no curves (`6..=9`).
#[inline]
const fn is_straight_only_rail(block_id: u16) -> bool {
    matches!(block_id, 27 | 28 | 157)
}

#[inline]
const fn rail_shape_from_state(state: u16) -> u8 {
    let id = blocks::block_id(state);
    let meta = blocks::meta(state);
    if id == 66 {
        if meta <= 9 { meta } else { 0 }
    } else {
        let shape = meta & 0x07;
        if shape <= 5 { shape } else { 0 }
    }
}

#[inline]
const fn rail_state_with_shape(state: u16, shape: u8) -> u16 {
    let id = blocks::block_id(state);
    if id == 66 {
        let clamped = if shape <= 9 { shape } else { 0 };
        (66u16 << 4) | (clamped as u16)
    } else {
        let powered_bit = blocks::meta(state) & 0x08;
        let clamped = if shape <= 5 { shape } else { 0 };
        (id << 4) | ((powered_bit | clamped) as u16)
    }
}

struct RailWorldOverlay<'a, F: Fn(i32, i32, i32) -> u16> {
    world_get: &'a F,
    overrides: Vec<(BlockPos, u16)>,
}

impl<'a, F: Fn(i32, i32, i32) -> u16> RailWorldOverlay<'a, F> {
    fn new(world_get: &'a F) -> Self {
        Self {
            world_get,
            overrides: Vec::with_capacity(4),
        }
    }

    fn get(&self, pos: BlockPos) -> u16 {
        for &(p, st) in self.overrides.iter().rev() {
            if p == pos {
                return st;
            }
        }
        (self.world_get)(pos.x, pos.y, pos.z)
    }

    fn set(&mut self, pos: BlockPos, state: u16) {
        for entry in &mut self.overrides {
            if entry.0 == pos {
                entry.1 = state;
                return;
            }
        }
        self.overrides.push((pos, state));
    }

    fn is_rail(&self, pos: BlockPos) -> bool {
        is_rail_block_id(blocks::block_id(self.get(pos)))
    }
}

struct RailNode {
    pos: BlockPos,
    state: u16,
    is_powered_type: bool,
    connected: Vec<BlockPos>,
}

impl RailNode {
    fn new(pos: BlockPos, state: u16) -> Self {
        let id = blocks::block_id(state);
        let shape = rail_shape_from_state(state);
        let mut node = Self {
            pos,
            state,
            is_powered_type: is_straight_only_rail(id),
            connected: Vec::with_capacity(4),
        };
        node.update_connected_rails(shape);
        node
    }

    /// Exact `BlockRailBase.Rail.func_180360_a`.
    fn update_connected_rails(&mut self, shape: u8) {
        self.connected.clear();
        let n = offset_pos(self.pos, Face::North);
        let s = offset_pos(self.pos, Face::South);
        let w = offset_pos(self.pos, Face::West);
        let e = offset_pos(self.pos, Face::East);
        match shape {
            RAIL_NORTH_SOUTH => {
                self.connected.push(n);
                self.connected.push(s);
            }
            RAIL_EAST_WEST => {
                self.connected.push(w);
                self.connected.push(e);
            }
            RAIL_ASCENDING_EAST => {
                self.connected.push(w);
                self.connected.push(offset_pos(e, Face::Up));
            }
            RAIL_ASCENDING_WEST => {
                self.connected.push(offset_pos(w, Face::Up));
                self.connected.push(e);
            }
            RAIL_ASCENDING_NORTH => {
                self.connected.push(offset_pos(n, Face::Up));
                self.connected.push(s);
            }
            RAIL_ASCENDING_SOUTH => {
                self.connected.push(n);
                self.connected.push(offset_pos(s, Face::Up));
            }
            RAIL_SOUTH_EAST => {
                self.connected.push(e);
                self.connected.push(s);
            }
            RAIL_SOUTH_WEST => {
                self.connected.push(w);
                self.connected.push(s);
            }
            RAIL_NORTH_WEST => {
                self.connected.push(w);
                self.connected.push(n);
            }
            RAIL_NORTH_EAST => {
                self.connected.push(e);
                self.connected.push(n);
            }
            _ => {}
        }
    }

    /// Exact `BlockRailBase.Rail.findRailAt`.
    fn find_rail_at<F: Fn(i32, i32, i32) -> u16>(
        world: &RailWorldOverlay<'_, F>,
        pos: BlockPos,
    ) -> Option<Self> {
        let st = world.get(pos);
        if is_rail_block_id(blocks::block_id(st)) {
            return Some(Self::new(pos, st));
        }
        let up = offset_pos(pos, Face::Up);
        let st_up = world.get(up);
        if is_rail_block_id(blocks::block_id(st_up)) {
            return Some(Self::new(up, st_up));
        }
        let down = offset_pos(pos, Face::Down);
        let st_down = world.get(down);
        if is_rail_block_id(blocks::block_id(st_down)) {
            return Some(Self::new(down, st_down));
        }
        None
    }

    /// Exact `BlockRailBase.Rail.func_180363_c` (matches X and Z, ignoring Y).
    fn is_connected_to_xz(&self, pos: BlockPos) -> bool {
        self.connected.iter().any(|c| c.x == pos.x && c.z == pos.z)
    }

    /// Exact `BlockRailBase.Rail.func_150653_a`.
    fn is_connected_to_rail(&self, other: &Self) -> bool {
        self.is_connected_to_xz(other.pos)
    }

    /// Exact `BlockRailBase.Rail.func_150651_b` (prune disconnected/one-way endpoints).
    fn remove_soft_connections<F: Fn(i32, i32, i32) -> u16>(
        &mut self,
        world: &RailWorldOverlay<'_, F>,
    ) {
        let mut i = 0;
        while i < self.connected.len() {
            if let Some(other) = Self::find_rail_at(world, self.connected[i])
                && other.is_connected_to_rail(self)
            {
                self.connected[i] = other.pos;
                i += 1;
                continue;
            }
            self.connected.remove(i);
        }
    }

    /// Exact `BlockRailBase.Rail.func_150649_b`.
    fn can_connect_to(&self, other: &Self) -> bool {
        self.is_connected_to_rail(other) || self.connected.len() != 2
    }

    /// Exact `BlockRailBase.Rail.func_180361_d`.
    fn has_neighbor_rail<F: Fn(i32, i32, i32) -> u16>(
        &self,
        world: &RailWorldOverlay<'_, F>,
        target: BlockPos,
    ) -> bool {
        let Some(mut other) = Self::find_rail_at(world, target) else {
            return false;
        };
        other.remove_soft_connections(world);
        other.can_connect_to(self)
    }

    /// Exact `BlockRailBase.Rail.func_150645_c` (connect neighbor rail to `other` and re-shape).
    fn connect_to<F: Fn(i32, i32, i32) -> u16>(
        &mut self,
        world: &mut RailWorldOverlay<'_, F>,
        other: &Self,
    ) -> u16 {
        self.connected.push(other.pos);
        let n = offset_pos(self.pos, Face::North);
        let s = offset_pos(self.pos, Face::South);
        let w = offset_pos(self.pos, Face::West);
        let e = offset_pos(self.pos, Face::East);

        let has_n = self.is_connected_to_xz(n);
        let has_s = self.is_connected_to_xz(s);
        let has_w = self.is_connected_to_xz(w);
        let has_e = self.is_connected_to_xz(e);

        let mut shape: Option<u8> = None;
        if has_n || has_s {
            shape = Some(RAIL_NORTH_SOUTH);
        }
        if has_w || has_e {
            shape = Some(RAIL_EAST_WEST);
        }

        if !self.is_powered_type {
            if has_s && has_e && !has_n && !has_w {
                shape = Some(RAIL_SOUTH_EAST);
            }
            if has_s && has_w && !has_n && !has_e {
                shape = Some(RAIL_SOUTH_WEST);
            }
            if has_n && has_w && !has_s && !has_e {
                shape = Some(RAIL_NORTH_WEST);
            }
            if has_n && has_e && !has_s && !has_w {
                shape = Some(RAIL_NORTH_EAST);
            }
        }

        if shape == Some(RAIL_NORTH_SOUTH) {
            if world.is_rail(offset_pos(n, Face::Up)) {
                shape = Some(RAIL_ASCENDING_NORTH);
            }
            if world.is_rail(offset_pos(s, Face::Up)) {
                shape = Some(RAIL_ASCENDING_SOUTH);
            }
        }
        if shape == Some(RAIL_EAST_WEST) {
            if world.is_rail(offset_pos(e, Face::Up)) {
                shape = Some(RAIL_ASCENDING_EAST);
            }
            if world.is_rail(offset_pos(w, Face::Up)) {
                shape = Some(RAIL_ASCENDING_WEST);
            }
        }

        let final_shape = shape.unwrap_or(RAIL_NORTH_SOUTH);
        self.state = rail_state_with_shape(self.state, final_shape);
        world.set(self.pos, self.state);
        self.state
    }
}

/// Exact vanilla 1.8.9 `BlockRailBase.Rail.func_180364_a` (`place`) rail shape and neighbor
/// update calculator.
///
/// Inspects N (`z-1`), S (`z+1`), W (`x-1`), E (`x+1`) at `y`, `y+1`, and `y-1`, returning
/// `(shape, neighbor_updates)`:
/// - `shape` (`0..=9` for normal rail `66`; `0..=5` only for powered `27`, detector `28`, and
///   activator `157` rails).
/// - `neighbor_updates`: every adjacent rail `(BlockPos, new_state)` whose 16-bit block state
///   changed so previously placed rails automatically rotate, curve, or ascend slopes to connect
///   smoothly (preserving powered bit `0x08` on `27`/`28`/`157`).
pub fn compute_rail_shape_and_neighbor_updates(
    world_get: impl Fn(i32, i32, i32) -> u16,
    pos: BlockPos,
    rail_id: u16,
) -> (u8, Vec<(BlockPos, u16)>) {
    compute_rail_shape_and_neighbor_updates_with_power(world_get, pos, rail_id, false)
}

/// Variant of [`compute_rail_shape_and_neighbor_updates`] taking `is_redstone_powered`
/// (`world.isBlockPowered(pos)`) for exact T-junction / 4-way switch direction selection.
pub fn compute_rail_shape_and_neighbor_updates_with_power(
    world_get: impl Fn(i32, i32, i32) -> u16,
    pos: BlockPos,
    rail_id: u16,
    is_redstone_powered: bool,
) -> (u8, Vec<(BlockPos, u16)>) {
    if !is_rail_block_id(rail_id) {
        return (0, Vec::new());
    }

    let mut overlay = RailWorldOverlay::new(&world_get);
    let initial_state = rail_id << 4; // default state: NORTH_SOUTH (0), unpowered
    overlay.set(pos, initial_state);

    let mut rail = RailNode::new(pos, initial_state);
    let n = offset_pos(pos, Face::North);
    let s = offset_pos(pos, Face::South);
    let w = offset_pos(pos, Face::West);
    let e = offset_pos(pos, Face::East);

    let has_n = rail.has_neighbor_rail(&overlay, n);
    let has_s = rail.has_neighbor_rail(&overlay, s);
    let has_w = rail.has_neighbor_rail(&overlay, w);
    let has_e = rail.has_neighbor_rail(&overlay, e);

    let mut shape: Option<u8> = None;
    if (has_n || has_s) && !has_w && !has_e {
        shape = Some(RAIL_NORTH_SOUTH);
    }
    if (has_w || has_e) && !has_n && !has_s {
        shape = Some(RAIL_EAST_WEST);
    }

    if !rail.is_powered_type {
        if has_s && has_e && !has_n && !has_w {
            shape = Some(RAIL_SOUTH_EAST);
        }
        if has_s && has_w && !has_n && !has_e {
            shape = Some(RAIL_SOUTH_WEST);
        }
        if has_n && has_w && !has_s && !has_e {
            shape = Some(RAIL_NORTH_WEST);
        }
        if has_n && has_e && !has_s && !has_w {
            shape = Some(RAIL_NORTH_EAST);
        }
    }

    if shape.is_none() {
        if has_n || has_s {
            shape = Some(RAIL_NORTH_SOUTH);
        }
        if has_w || has_e {
            shape = Some(RAIL_EAST_WEST);
        }

        if !rail.is_powered_type {
            if is_redstone_powered {
                if has_s && has_e {
                    shape = Some(RAIL_SOUTH_EAST);
                }
                if has_w && has_s {
                    shape = Some(RAIL_SOUTH_WEST);
                }
                if has_e && has_n {
                    shape = Some(RAIL_NORTH_EAST);
                }
                if has_n && has_w {
                    shape = Some(RAIL_NORTH_WEST);
                }
            } else {
                if has_n && has_w {
                    shape = Some(RAIL_NORTH_WEST);
                }
                if has_e && has_n {
                    shape = Some(RAIL_NORTH_EAST);
                }
                if has_w && has_s {
                    shape = Some(RAIL_SOUTH_WEST);
                }
                if has_s && has_e {
                    shape = Some(RAIL_SOUTH_EAST);
                }
            }
        }
    }

    if shape == Some(RAIL_NORTH_SOUTH) {
        if overlay.is_rail(offset_pos(n, Face::Up)) {
            shape = Some(RAIL_ASCENDING_NORTH);
        }
        if overlay.is_rail(offset_pos(s, Face::Up)) {
            shape = Some(RAIL_ASCENDING_SOUTH);
        }
    }
    if shape == Some(RAIL_EAST_WEST) {
        if overlay.is_rail(offset_pos(e, Face::Up)) {
            shape = Some(RAIL_ASCENDING_EAST);
        }
        if overlay.is_rail(offset_pos(w, Face::Up)) {
            shape = Some(RAIL_ASCENDING_WEST);
        }
    }

    let final_shape = shape.unwrap_or(RAIL_NORTH_SOUTH);
    rail.update_connected_rails(final_shape);
    rail.state = rail_state_with_shape(rail.state, final_shape);
    overlay.set(pos, rail.state);

    let mut neighbor_updates = Vec::new();
    let targets = rail.connected.clone();
    for target in targets {
        if let Some(mut neighbor) = RailNode::find_rail_at(&overlay, target) {
            if neighbor.pos == pos {
                continue;
            }
            let prev_state = neighbor.state;
            neighbor.remove_soft_connections(&overlay);
            if neighbor.can_connect_to(&rail) {
                let new_state = neighbor.connect_to(&mut overlay, &rail);
                if new_state != prev_state {
                    neighbor_updates.push((neighbor.pos, new_state));
                }
            }
        }
    }

    (final_shape, neighbor_updates)
}

/// Computes exact Minecraft 1.8.9 block state(s) (`(block_id << 4) | meta`) for placing `item_id`
/// with `item_damage` when right-clicking a block face (`clicked_face`) at fractional hit offset
/// `hit_frac` (`[0.0..=1.0; 3]`), with player look angles `player_yaw_deg` / `player_pitch_deg`,
/// targeting `place_pos`.
///
/// For exact vanilla 1.8.9 piston/dispenser/dropper facing (`BlockPistonBase.getFacingFromEntity`),
/// call [`compute_placement_state_with_eye`] with `Some(player_eye_pos)`.
///
/// Returns `None` if `item_id` does not place a block, if a wall-only/floor-only/support rule
/// rejects placement, or if a multi-block placement is obstructed or out of vertical bounds.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn compute_placement_state(
    item_id: i16,
    item_damage: i16,
    clicked_face: Face,
    hit_frac: [f32; 3],
    player_yaw_deg: f32,
    player_pitch_deg: f32,
    world: &ClientWorld,
    place_pos: BlockPos,
) -> Option<PlacementResult> {
    compute_placement_state_with_eye(
        item_id,
        item_damage,
        clicked_face,
        hit_frac,
        player_yaw_deg,
        player_pitch_deg,
        None,
        world,
        place_pos,
    )
}

/// Exact Minecraft 1.8.9 placement calculator with optional `player_eye_pos` (`[x, eye_y, z]`)
/// for exact `BlockPistonBase.getFacingFromEntity` orientation on pistons, dispensers, and droppers.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn compute_placement_state_with_eye(
    item_id: i16,
    item_damage: i16,
    clicked_face: Face,
    hit_frac: [f32; 3],
    player_yaw_deg: f32,
    player_pitch_deg: f32,
    player_eye_pos: Option<[f64; 3]>,
    world: &ClientWorld,
    place_pos: BlockPos,
) -> Option<PlacementResult> {
    // Infer the actual clicked block position without corrupting it when `place_pos` is a
    // non-air replaceable block (tallgrass, snow layer 0, deadbush, vine, water, etc.).
    let clicked_pos = if is_replaceable_at(world, place_pos)
        && blocks::block_id(world.get_block(place_pos.x, place_pos.y, place_pos.z)) != 0
    {
        place_pos
    } else {
        offset_pos(place_pos, opposite_face(clicked_face))
    };
    compute_placement_state_with_clicked_pos(
        item_id,
        item_damage,
        clicked_face,
        hit_frac,
        player_yaw_deg,
        player_pitch_deg,
        player_eye_pos,
        world,
        clicked_pos,
        place_pos,
    )
}

/// Exact Minecraft 1.8.9 placement calculator taking both the raycast `clicked_pos` and resolved
/// `place_pos` so replaceable-block clicks never corrupt `clicked_pos` lookups.
#[allow(clippy::too_many_arguments)]
pub fn compute_placement_state_with_clicked_pos(
    item_id: i16,
    item_damage: i16,
    clicked_face: Face,
    hit_frac: [f32; 3],
    player_yaw_deg: f32,
    player_pitch_deg: f32,
    player_eye_pos: Option<[f64; 3]>,
    world: &ClientWorld,
    clicked_pos: BlockPos,
    place_pos: BlockPos,
) -> Option<PlacementResult> {
    if !(0..256).contains(&place_pos.y) {
        return None;
    }

    // Dye item (351): ONLY cocoa beans (damage == 3) place block 127 (`ItemDye.java:50-73`).
    let base_id = if item_id == 351 {
        if item_damage == 3 {
            127u16
        } else {
            return None;
        }
    } else {
        item_to_block_id(item_id)?
    };
    let damage = (item_damage.max(0) as u8) & 0x0F;
    let player_facing = horizontal_facing_from_yaw(player_yaw_deg);
    let hit_y = hit_frac[1];

    match base_id {
        // --- Logs (17: oak/spruce/birch/jungle, 162: acacia/dark_oak) ---
        17 | 162 => {
            let variant = damage & 0x03;
            let meta = variant | pillar_axis_bits(clicked_face);
            Some(PlacementResult::single(place_pos, base_id, meta))
        }

        // --- Leaves (18: oak..jungle, 161: acacia/dark_oak) ---
        // Exact 1.8.9 `ItemLeaves.getMetadata`: OR non-decay bit `| 4`.
        18 => Some(PlacementResult::single(
            place_pos,
            18,
            (damage & 0x03) | 0x04,
        )),
        161 => Some(PlacementResult::single(
            place_pos,
            161,
            (damage & 0x01) | 0x04,
        )),

        // --- Hay Bale (170) ---
        170 => {
            let meta = pillar_axis_bits(clicked_face);
            Some(PlacementResult::single(place_pos, 170, meta))
        }

        // --- Quartz Block (155): normal (0), chiseled (1), pillar (2=Y, 3=X, 4=Z) ---
        155 => {
            let meta = match damage {
                0 => 0,
                1 => 1,
                _ => match clicked_face {
                    Face::Up | Face::Down => 2,
                    Face::East | Face::West => 3,
                    Face::North | Face::South => 4,
                },
            };
            Some(PlacementResult::single(place_pos, 155, meta))
        }

        // --- All 13 Vanilla 1.8.9 Stairs ---
        53 | 67 | 108 | 109 | 114 | 128 | 134 | 135 | 136 | 156 | 163 | 164 | 180 => {
            let facing_bits = stair_facing_bits(player_facing);
            let top_bit = if is_upper_half_placement(clicked_face, hit_y) {
                0x04
            } else {
                0x00
            };
            Some(PlacementResult::single(
                place_pos,
                base_id,
                facing_bits | top_bit,
            ))
        }

        // --- All Single Slabs (44 -> 43, 126 -> 125, 182 -> 181) with Double-Slab Merging ---
        44 | 126 | 182 => {
            let double_id = match base_id {
                44 => 43u16,
                126 => 125u16,
                _ => 181u16,
            };
            let variant = match base_id {
                182 => 0, // stone_slab2 only has red_sandstone (variant 0) in 1.8.9
                126 => (damage & 0x07).min(5),
                _ => damage & 0x07,
            };

            // Check 1: Clicking top of existing bottom slab or bottom of existing top slab at clicked_pos.
            let clicked_state = world.get_block(clicked_pos.x, clicked_pos.y, clicked_pos.z);
            if blocks::block_id(clicked_state) == base_id {
                let existing_meta = blocks::meta(clicked_state);
                let existing_variant = existing_meta & 0x07;
                let existing_is_top = (existing_meta & 0x08) != 0;
                let faces_match = (clicked_face == Face::Up && !existing_is_top)
                    || (clicked_face == Face::Down && existing_is_top);
                if existing_variant == variant && faces_match {
                    return Some(PlacementResult::double_slab(
                        clicked_pos,
                        double_id,
                        variant,
                    ));
                }
            }

            // Check 2: Existing matching single slab already occupies place_pos (side-click merge).
            let target_state = world.get_block(place_pos.x, place_pos.y, place_pos.z);
            if blocks::block_id(target_state) == base_id
                && (blocks::meta(target_state) & 0x07) == variant
            {
                return Some(PlacementResult::double_slab(place_pos, double_id, variant));
            }

            // Otherwise place a new single slab at place_pos.
            let top_bit = if is_upper_half_placement(clicked_face, hit_y) {
                0x08
            } else {
                0x00
            };
            Some(PlacementResult::single(
                place_pos,
                base_id,
                variant | top_bit,
            ))
        }

        // --- Torches (50) & Redstone Torches (76, 75): exact `BlockTorch.canPlaceBlockAt` / `onBlockPlaced` ---
        50 | 75 | 76 => {
            let chosen_face = if can_place_torch_at(world, place_pos, clicked_face) {
                Some(clicked_face)
            } else {
                let mut found = None;
                for face in [Face::North, Face::East, Face::South, Face::West] {
                    if can_place_torch_at(world, place_pos, face) {
                        found = Some(face);
                        break;
                    }
                }
                if found.is_none() && can_place_torch_at(world, place_pos, Face::Up) {
                    found = Some(Face::Up);
                }
                found
            }?;
            let meta = match chosen_face {
                Face::East => 1,
                Face::West => 2,
                Face::South => 3,
                Face::North => 4,
                _ => 5,
            };
            let placed_id = if base_id == 75 { 76 } else { base_id };
            Some(PlacementResult::single(place_pos, placed_id, meta))
        }

        // --- Ladders (65): attached to horizontal normal cube (`BlockLadder.canPlaceBlockAt` / `onBlockPlaced`) ---
        65 => {
            let can_attach = |face: Face| -> bool {
                matches!(face, Face::North | Face::South | Face::West | Face::East) && {
                    let support = offset_pos(place_pos, opposite_face(face));
                    is_normal_cube(world.get_block(support.x, support.y, support.z))
                }
            };
            let chosen_face = if can_attach(clicked_face) {
                Some(clicked_face)
            } else {
                [Face::North, Face::East, Face::South, Face::West]
                    .into_iter()
                    .find(|&f| can_attach(f))
            }?;
            Some(PlacementResult::single(place_pos, 65, chosen_face as u8))
        }

        // --- Furnaces (61, 62): face towards player (2=N, 3=S, 4=W, 5=E) ---
        61 | 62 => {
            let meta = opposite_face(player_facing) as u8;
            Some(PlacementResult::single(place_pos, base_id, meta))
        }

        // --- Chests (54), Trapped Chests (146), Ender Chests (130): face towards player (2..=5) ---
        // Rejects triple/L-shaped chests (`BlockChest.java:245-284`) and updates partner facing if needed.
        54 | 130 | 146 => {
            let (facing, partner_pos) =
                resolve_chest_placement(world, place_pos, base_id, player_facing)?;
            let meta = facing as u8;
            if let Some(p_pos) = partner_pos {
                let partner_meta = blocks::meta(world.get_block(p_pos.x, p_pos.y, p_pos.z));
                if partner_meta != meta {
                    return Some(PlacementResult::two_block(
                        place_pos, base_id, meta, p_pos, meta,
                    ));
                }
            }
            Some(PlacementResult::single(place_pos, base_id, meta))
        }

        // --- Snow Layers (78): stacking 0..=7 (`ItemSnow.java:35-53`) ---
        78 => {
            let clicked_state = world.get_block(clicked_pos.x, clicked_pos.y, clicked_pos.z);
            if clicked_face == Face::Up && blocks::block_id(clicked_state) == 78 {
                let existing = blocks::meta(clicked_state) & 7;
                if existing < 7 {
                    return Some(PlacementResult::single(clicked_pos, 78, existing + 1));
                }
            }

            let target_state = world.get_block(place_pos.x, place_pos.y, place_pos.z);
            if blocks::block_id(target_state) == 78 {
                let existing = blocks::meta(target_state) & 7;
                if existing < 7 {
                    return Some(PlacementResult::single(place_pos, 78, existing + 1));
                }
            }

            // `BlockSnow.canPlaceBlockAt` (`BlockSnow.java:75-87`)
            if place_pos.y <= 0 {
                return None;
            }
            let below = world.get_block(place_pos.x, place_pos.y - 1, place_pos.z);
            let below_id = blocks::block_id(below);
            if matches!(below_id, 0 | 79 | 174) {
                return None;
            }
            let valid_support = matches!(below_id, 18 | 161)
                || (below_id == 78 && (blocks::meta(below) & 7) >= 6)
                || (block_props(below).opaque && block_props(below).solid_collision);
            if !valid_support {
                return None;
            }
            Some(PlacementResult::single(place_pos, 78, 0))
        }

        // --- Cocoa (item 351:3 -> block 127): horizontal faces of Jungle Log (`ItemDye.java:50-73`) ---
        127 => {
            if matches!(clicked_face, Face::Up | Face::Down) {
                return None;
            }
            let clicked_state = world.get_block(clicked_pos.x, clicked_pos.y, clicked_pos.z);
            // Must be BlockOldLog (17) with JUNGLE variant (meta & 3 == 3).
            if blocks::block_id(clicked_state) != 17 || (blocks::meta(clicked_state) & 0x03) != 3 {
                return None;
            }
            if world.get_block(place_pos.x, place_pos.y, place_pos.z) != blocks::AIR {
                return None;
            }
            let meta = horizontal_index(opposite_face(clicked_face));
            Some(PlacementResult::single(place_pos, 127, meta))
        }

        // --- Skull (item 397 -> block 144): `ItemSkull.java:31-87` ---
        // Rejects Face::Down, requires solid clicked block, places 144 with meta = clicked_face as u8.
        144 => {
            if clicked_face == Face::Down {
                return None;
            }
            let clicked_state = world.get_block(clicked_pos.x, clicked_pos.y, clicked_pos.z);
            if !is_material_solid(clicked_state) {
                return None;
            }
            Some(PlacementResult::single(place_pos, 144, clicked_face as u8))
        }

        // --- Double Plants (175): 2-block placement with upper half meta = 8 (`BlockDoublePlant.java:60-62, 143-145`) ---
        175 => {
            if place_pos.y <= 0 || place_pos.y >= 255 {
                return None;
            }
            let below_id = blocks::block_id(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z));
            if !matches!(below_id, 2 | 3 | 60) {
                return None;
            }
            let upper_pos = BlockPos::new(place_pos.x, place_pos.y + 1, place_pos.z);
            if world.get_block(upper_pos.x, upper_pos.y, upper_pos.z) != blocks::AIR {
                return None;
            }
            let variant = damage & 0x07;
            Some(PlacementResult::two_block(
                place_pos, 175, variant, upper_pos, 0x08,
            ))
        }

        // --- Pumpkins (86) & Jack o'Lanterns (91): require solid top surface below (`BlockPumpkin.canPlaceBlockAt`) ---
        86 | 91 => {
            if place_pos.y <= 0
                || !has_solid_top_surface(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z))
            {
                return None;
            }
            let meta = horizontal_index(opposite_face(player_facing));
            Some(PlacementResult::single(place_pos, base_id, meta))
        }

        // --- End Portal Frame (120): 2-bit horizontal facing towards player ---
        120 => {
            let meta = horizontal_index(opposite_face(player_facing));
            Some(PlacementResult::single(place_pos, 120, meta))
        }

        // --- Signs (item 323 / blocks 63, 68): `ItemSign.onItemUse` requires solid clicked block ---
        63 | 68 => {
            if clicked_face == Face::Down
                || !is_material_solid(world.get_block(clicked_pos.x, clicked_pos.y, clicked_pos.z))
            {
                return None;
            }
            match clicked_face {
                Face::Up => {
                    let rot = sign_rotation_from_yaw(player_yaw_deg);
                    Some(PlacementResult::single(place_pos, 63, rot))
                }
                Face::North | Face::South | Face::West | Face::East => {
                    Some(PlacementResult::single(place_pos, 68, clicked_face as u8))
                }
                Face::Down => None,
            }
        }

        // --- Banners (item 425 / blocks 176, 177): `ItemBanner.onItemUse` requires solid clicked block ---
        176 | 177 => {
            if clicked_face == Face::Down
                || !is_material_solid(world.get_block(clicked_pos.x, clicked_pos.y, clicked_pos.z))
            {
                return None;
            }
            match clicked_face {
                Face::Up => {
                    let rot = sign_rotation_from_yaw(player_yaw_deg);
                    Some(PlacementResult::single(place_pos, 176, rot))
                }
                Face::North | Face::South | Face::West | Face::East => {
                    Some(PlacementResult::single(place_pos, 177, clicked_face as u8))
                }
                Face::Down => None,
            }
        }

        // --- Redstone Repeaters (93, 94) & Comparators (149, 150): `BlockRedstoneDiode.canPlaceBlockAt` ---
        // Vanilla BlockRedstoneDiode: FACING = player_facing.opposite(), meta = FACING.horizontal_index()
        // -> 0=outputs North, 1=outputs East, 2=outputs South, 3=outputs West.
        93 | 94 | 149 | 150 => {
            if place_pos.y <= 0
                || !has_solid_top_surface(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z))
            {
                return None;
            }
            let meta = horizontal_index(opposite_face(player_facing));
            let placed_id = if base_id == 94 {
                93
            } else if base_id == 150 {
                149
            } else {
                base_id
            };
            Some(PlacementResult::single(place_pos, placed_id, meta))
        }

        // --- Pistons (33), Sticky Pistons (29), Dispensers (23), Droppers (158) ---
        // Exact `BlockPistonBase.getFacingFromEntity` when `player_eye_pos` is provided.
        23 | 29 | 33 | 158 => {
            let facing = if let Some([ex, ey, ez]) = player_eye_pos {
                piston_facing_from_entity_pos(place_pos, ex, ey, ez, player_yaw_deg)
            } else {
                piston_facing_from_yaw_pitch(player_yaw_deg, player_pitch_deg)
            };
            Some(PlacementResult::single(place_pos, base_id, facing as u8))
        }

        // --- Hoppers (154): points into clicked block, never UP (clamped to DOWN=0) ---
        154 => {
            let facing = match opposite_face(clicked_face) {
                Face::Up => Face::Down,
                other => other,
            };
            Some(PlacementResult::single(place_pos, 154, facing as u8))
        }

        // --- Trapdoors (96 wooden, 167 iron): `BlockTrapDoor.canPlaceBlockOnSide`, strict `hit_y > 0.5` ---
        96 | 167 => {
            let facing_bits = match clicked_face {
                Face::North | Face::South | Face::West | Face::East => {
                    trapdoor_facing_bits(clicked_face)
                }
                Face::Down | Face::Up => return None,
            };
            let support = offset_pos(place_pos, opposite_face(clicked_face));
            if !is_valid_trapdoor_support(world.get_block(support.x, support.y, support.z)) {
                return None;
            }
            let top_bit = if hit_y > 0.5 { 0x08 } else { 0x00 };
            Some(PlacementResult::single(
                place_pos,
                base_id,
                facing_bits | top_bit,
            ))
        }

        // --- All 6 Fence Gates (107, 183..=187): `BlockFenceGate.canPlaceBlockAt` requires solid below ---
        107 | 183..=187 => {
            if place_pos.y <= 0
                || !is_material_solid(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z))
            {
                return None;
            }
            let meta = horizontal_index(player_facing);
            Some(PlacementResult::single(place_pos, base_id, meta))
        }

        // --- All 7 Doors (64, 71, 193..=197): require Face::Up + solid floor (`ItemDoor.java:22`, `BlockDoor.java:217`) ---
        64 | 71 | 193..=197 => {
            if clicked_face != Face::Up || place_pos.y <= 0 || place_pos.y >= 255 {
                return None;
            }
            if !has_solid_top_surface(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z)) {
                return None;
            }
            let upper_pos = BlockPos::new(place_pos.x, place_pos.y + 1, place_pos.z);
            if !is_replaceable_at(world, upper_pos) {
                return None;
            }

            // Vanilla ItemDoor.placeDoor:
            // right = place_pos.offset(facing.rotateY())
            // left  = place_pos.offset(facing.rotateYCCW())
            let right_pos = offset_pos(place_pos, rotate_y_cw(player_facing));
            let left_pos = offset_pos(place_pos, rotate_y_ccw(player_facing));

            let left_solid = (is_normal_cube(world.get_block(left_pos.x, left_pos.y, left_pos.z))
                as u8)
                + (is_normal_cube(world.get_block(left_pos.x, left_pos.y + 1, left_pos.z)) as u8);
            let right_solid = (is_normal_cube(
                world.get_block(right_pos.x, right_pos.y, right_pos.z),
            ) as u8)
                + (is_normal_cube(world.get_block(right_pos.x, right_pos.y + 1, right_pos.z))
                    as u8);

            let left_is_door =
                blocks::block_id(world.get_block(left_pos.x, left_pos.y, left_pos.z)) == base_id
                    || blocks::block_id(world.get_block(left_pos.x, left_pos.y + 1, left_pos.z))
                        == base_id;
            let right_is_door =
                blocks::block_id(world.get_block(right_pos.x, right_pos.y, right_pos.z)) == base_id
                    || blocks::block_id(world.get_block(right_pos.x, right_pos.y + 1, right_pos.z))
                        == base_id;

            let is_right_hinge =
                (left_is_door && !right_is_door) || right_solid > left_solid;

            let lower_meta = door_lower_facing_bits(player_facing);
            let upper_meta = 0x08 | if is_right_hinge { 0x01 } else { 0x00 };

            Some(PlacementResult::two_block(
                place_pos,
                base_id,
                lower_meta,
                upper_pos,
                upper_meta,
            ))
        }

        // --- Beds (26): require Face::Up + solid floor under foot & head (`ItemBed.java:23, 40`) ---
        26 => {
            if clicked_face != Face::Up || place_pos.y <= 0 {
                return None;
            }
            let head_pos = offset_pos(place_pos, player_facing);
            if !is_replaceable_at(world, head_pos) {
                return None;
            }
            if !has_solid_top_surface(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z))
                || !has_solid_top_surface(world.get_block(head_pos.x, head_pos.y - 1, head_pos.z))
            {
                return None;
            }
            let facing_bits = horizontal_index(player_facing);
            let foot_meta = facing_bits;
            let head_meta = facing_bits | 0x08;
            Some(PlacementResult::two_block(
                place_pos,
                26,
                foot_meta,
                head_pos,
                head_meta,
            ))
        }

        // --- Anvils (145): facing = player_facing.rotateY(), damage in bits 2..=3 ---
        145 => {
            let facing_bits = horizontal_index(rotate_y_cw(player_facing));
            let anvil_damage = (item_damage.clamp(0, 2) as u8) << 2;
            Some(PlacementResult::single(
                place_pos,
                145,
                facing_bits | anvil_damage,
            ))
        }

        // --- Buttons (77 stone, 143 wooden): `BlockButton.canPlaceBlockOnSide` ---
        77 | 143 => {
            if !can_attach_button_or_lever(world, place_pos, opposite_face(clicked_face)) {
                return None;
            }
            let meta = match clicked_face {
                Face::Down => 0,
                Face::East => 1,
                Face::West => 2,
                Face::South => 3,
                Face::North => 4,
                Face::Up => 5,
            };
            Some(PlacementResult::single(place_pos, base_id, meta))
        }

        // --- Lever (69): `BlockLever.canPlaceBlockOnSide` ---
        69 => {
            if !can_attach_button_or_lever(world, place_pos, opposite_face(clicked_face)) {
                return None;
            }
            let facing_z = matches!(player_facing, Face::North | Face::South);
            let meta = match clicked_face {
                Face::East => 1,
                Face::West => 2,
                Face::South => 3,
                Face::North => 4,
                Face::Up => {
                    if facing_z {
                        5
                    } else {
                        6
                    }
                }
                Face::Down => {
                    if facing_z {
                        7
                    } else {
                        0
                    }
                }
            };
            Some(PlacementResult::single(place_pos, 69, meta))
        }

        // --- Tripwire Hook (131): horizontal faces + normal cube backing (`BlockTripWireHook.java:62-64`) ---
        131 => {
            if matches!(clicked_face, Face::Up | Face::Down) {
                return None;
            }
            let back_pos = offset_pos(place_pos, opposite_face(clicked_face));
            if !is_normal_cube(world.get_block(back_pos.x, back_pos.y, back_pos.z)) {
                return None;
            }
            Some(PlacementResult::single(
                place_pos,
                131,
                horizontal_index(clicked_face),
            ))
        }

        // --- Vines (106): `BlockVine.canPlaceBlockOnSide` (`141-157`) ---
        106 => {
            let meta = match clicked_face {
                Face::Down => return None,
                Face::Up => {
                    if !can_place_vine_on(world.get_block(place_pos.x, place_pos.y + 1, place_pos.z)) {
                        return None;
                    }
                    0
                }
                Face::North | Face::East | Face::South | Face::West => {
                    let support = offset_pos(place_pos, opposite_face(clicked_face));
                    if !can_place_vine_on(world.get_block(support.x, support.y, support.z)) {
                        return None;
                    }
                    match clicked_face {
                        Face::North => 1, // attached to South wall
                        Face::East => 2,  // attached to West wall
                        Face::South => 4, // attached to North wall
                        Face::West => 8,  // attached to East wall
                        _ => 0,
                    }
                }
            };
            Some(PlacementResult::single(place_pos, 106, meta))
        }

        // --- Rails (27, 28, 66, 157): `BlockRailBase.canPlaceBlockAt` + `Rail.func_180364_a` ---
        27 | 28 | 66 | 157 => {
            if place_pos.y <= 0
                || !has_solid_top_surface(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z))
            {
                return None;
            }
            let (shape, neighbor_updates) = compute_rail_shape_and_neighbor_updates(
                |x, y, z| world.get_block(x, y, z),
                place_pos,
                base_id,
            );
            let secondary = neighbor_updates
                .first()
                .map(|&(pos, state)| BlockPlacement { pos, state });
            let mut extra_updates = [None; 3];
            for (slot, &(pos, state)) in extra_updates
                .iter_mut()
                .zip(neighbor_updates.iter().skip(1))
            {
                *slot = Some(BlockPlacement { pos, state });
            }
            Some(PlacementResult {
                primary: BlockPlacement {
                    pos: place_pos,
                    state: (base_id << 4) | ((shape & 0x0F) as u16),
                },
                secondary,
                extra_updates,
                merged_double_slab: false,
            })
        }

        // --- Farmland Crops & Stems: Wheat (59), Pumpkin Stem (104), Melon Stem (105),
        //     Carrots (391->141), Potatoes (392->142) (`ItemSeeds` & `ItemSeedFood.onItemUse`) ---
        // Carrots/Potatoes MUST return `None` unless clicking `Face::Up` of Farmland (`60`)
        // with Air above so right-clicking eats them instead of planting!
        59 | 104 | 105 | 141 | 142 => {
            if clicked_face != Face::Up || place_pos.y <= 0 {
                return None;
            }
            if place_pos != offset_pos(clicked_pos, Face::Up) {
                return None;
            }
            if blocks::block_id(world.get_block(clicked_pos.x, clicked_pos.y, clicked_pos.z)) != 60 {
                return None;
            }
            if world.get_block(place_pos.x, place_pos.y, place_pos.z) != blocks::AIR {
                return None;
            }
            Some(PlacementResult::single(place_pos, base_id, 0))
        }

        // --- Nether Wart (item 372 -> block 115): `ItemSeeds.onItemUse` on Soul Sand (`88`) ---
        115 => {
            if clicked_face != Face::Up || place_pos.y <= 0 {
                return None;
            }
            if place_pos != offset_pos(clicked_pos, Face::Up) {
                return None;
            }
            if blocks::block_id(world.get_block(clicked_pos.x, clicked_pos.y, clicked_pos.z)) != 88 {
                return None;
            }
            if world.get_block(place_pos.x, place_pos.y, place_pos.z) != blocks::AIR {
                return None;
            }
            Some(PlacementResult::single(place_pos, 115, 0))
        }

        // --- Saplings (6) & Flowers (37, 38): `BlockBush.canPlaceBlockAt` (Grass/Dirt/Farmland) ---
        6 | 37 | 38 => {
            if place_pos.y <= 0 {
                return None;
            }
            let below_id = blocks::block_id(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z));
            if !matches!(below_id, 2 | 3 | 60) {
                return None;
            }
            Some(PlacementResult::single(place_pos, base_id, damage))
        }

        // --- Sugar Cane / Reeds (83): `BlockReed.canPlaceBlockAt` ---
        83 => {
            if place_pos.y <= 0 {
                return None;
            }
            let below_y = place_pos.y - 1;
            let below_id = blocks::block_id(world.get_block(place_pos.x, below_y, place_pos.z));
            let valid = if below_id == 83 {
                true
            } else if matches!(below_id, 2 | 3 | 12) {
                [Face::North, Face::South, Face::West, Face::East]
                    .into_iter()
                    .any(|f| {
                        let neighbor_pos = offset_pos(BlockPos::new(place_pos.x, below_y, place_pos.z), f);
                        matches!(blocks::block_id(world.get_block(neighbor_pos.x, neighbor_pos.y, neighbor_pos.z)), 8 | 9)
                    })
            } else {
                false
            };
            if !valid {
                return None;
            }
            Some(PlacementResult::single(place_pos, 83, 0))
        }

        // --- Cake (92): `BlockCake.canPlaceBlockAt` requires solid material below ---
        92 => {
            if place_pos.y <= 0
                || !is_material_solid(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z))
            {
                return None;
            }
            Some(PlacementResult::single(place_pos, 92, 0))
        }

        // --- Carpet (171): `BlockCarpet.canPlaceBlockAt` requires non-air below ---
        171 => {
            if place_pos.y <= 0
                || blocks::block_id(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z)) == 0
            {
                return None;
            }
            Some(PlacementResult::single(place_pos, 171, damage))
        }

        // --- Redstone Wire (55): `BlockRedstoneWire.canPlaceBlockAt` (solid top or glowstone) ---
        55 => {
            if place_pos.y <= 0 {
                return None;
            }
            let below = world.get_block(place_pos.x, place_pos.y - 1, place_pos.z);
            if !has_solid_top_surface(below) && blocks::block_id(below) != 89 {
                return None;
            }
            Some(PlacementResult::single(place_pos, 55, 0))
        }

        // --- Pressure Plates (70, 72, 147, 148): `BlockBasePressurePlate.canPlaceBlockAt` ---
        70 | 72 | 147 | 148 => {
            if place_pos.y <= 0 {
                return None;
            }
            let below = world.get_block(place_pos.x, place_pos.y - 1, place_pos.z);
            if !has_solid_top_surface(below)
                && !matches!(blocks::block_id(below), 85 | 113 | 188..=192)
            {
                return None;
            }
            Some(PlacementResult::single(place_pos, base_id, 0))
        }

        // --- Cactus (81): `BlockCactus.canPlaceBlockAt` (sand/cactus below, no horizontal solid neighbors) ---
        81 => {
            if place_pos.y <= 0 {
                return None;
            }
            let below_id = blocks::block_id(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z));
            if below_id != 12 && below_id != 81 {
                return None;
            }
            for face in [Face::North, Face::South, Face::West, Face::East] {
                let neighbor_pos = offset_pos(place_pos, face);
                if is_material_solid(world.get_block(neighbor_pos.x, neighbor_pos.y, neighbor_pos.z)) {
                    return None;
                }
            }
            Some(PlacementResult::single(place_pos, 81, 0))
        }

        // --- Flower Pot (item 390 -> block 140): `BlockFlowerPot.canPlaceBlockAt` requires solid top surface below ---
        140 => {
            if place_pos.y <= 0
                || !has_solid_top_surface(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z))
            {
                return None;
            }
            Some(PlacementResult::single(place_pos, 140, 0))
        }

        // --- Tallgrass (31): grass/dirt/farmland below ---
        31 => {
            let below_id = if place_pos.y > 0 {
                blocks::block_id(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z))
            } else {
                0
            };
            if !matches!(below_id, 2 | 3 | 60) {
                return None;
            }
            Some(PlacementResult::single(place_pos, 31, damage))
        }

        // --- Dead Bush (32): sand/dirt/hardened clay/stained clay below ---
        32 => {
            let below_id = if place_pos.y > 0 {
                blocks::block_id(world.get_block(place_pos.x, place_pos.y - 1, place_pos.z))
            } else {
                0
            };
            if !matches!(below_id, 3 | 12 | 159 | 172) {
                return None;
            }
            Some(PlacementResult::single(place_pos, 32, 0))
        }

        // --- Mushrooms (39, 40): full opaque block below (`BlockMushroom.canBlockStay`) ---
        39 | 40 => {
            if place_pos.y <= 0 {
                return None;
            }
            let below = world.get_block(place_pos.x, place_pos.y - 1, place_pos.z);
            let below_id = blocks::block_id(below);
            let below_meta = blocks::meta(below);
            let is_mycelium_or_podzol = below_id == 110 || (below_id == 3 && below_meta == 2);
            let is_full_opaque = block_props(below).opaque
                && matches!(block_props(below).shape, BlockShape::FullCube);
            if !is_mycelium_or_podzol && !is_full_opaque {
                return None;
            }
            Some(PlacementResult::single(place_pos, base_id, 0))
        }

        // --- Lily Pad (111): still or flowing source water (`8:0` or `9:0`) directly below ---
        111 => {
            if place_pos.y <= 0 {
                return None;
            }
            let below = world.get_block(place_pos.x, place_pos.y - 1, place_pos.z);
            if !matches!(blocks::block_id(below), 8 | 9) || blocks::meta(below) != 0 {
                return None;
            }
            Some(PlacementResult::single(place_pos, 111, 0))
        }

        // --- Standard blocks: preserve damage/variant metadata (0..=15) ---
        _ => Some(PlacementResult::single(place_pos, base_id, damage)),
    }
}

/// Returns `true` if placing `(block_id, meta)` at `pos` would intersect any entity bounding box
/// in `entity_aabbs` (each `(min, max)` in world coordinates), matching vanilla 1.8.9
/// `World.canBlockBePlaced` / `World.checkNoEntityCollision` (`World.java:2223-2233`).
///
/// Uses [`crate::physics_bridge::push_block_collision_aabbs`] so both full and partial blocks
/// (and merged double slabs) block placement inside players or mobs, while non-solid blocks
/// (torches, flowers, snow layer 0, open fence gates) never collide.
pub fn placement_collides_entities(
    pos: BlockPos,
    block_id: u16,
    meta: u8,
    world: &ClientWorld,
    entity_aabbs: &[([f64; 3], [f64; 3])],
) -> bool {
    if entity_aabbs.is_empty() {
        return false;
    }
    let state = (block_id << 4) | ((meta & 0x0F) as u16);
    if !block_props(state).solid_collision {
        return false;
    }
    // Exact vanilla 1.8.9 `World.canBlockBePlaced`: tests `blockIn.getCollisionBoundingBox(defaultState)`:
    // - Stairs use a full `[0..1]^3` cube (BlockStairs doesn't override getCollisionBoundingBox).
    // - Single slabs (`44, 126, 182`) test default bottom-half `[0..0.5]` even when placing a top slab!
    let mut block_boxes = Vec::with_capacity(4);
    if is_stairs(block_id) {
        block_boxes.push(Aabb::from_raw(
            pos.x as f64,
            pos.y as f64,
            pos.z as f64,
            pos.x as f64 + 1.0,
            pos.y as f64 + 1.0,
            pos.z as f64 + 1.0,
        ));
    } else if matches!(block_id, 44 | 126 | 182) {
        block_boxes.push(Aabb::from_raw(
            pos.x as f64,
            pos.y as f64,
            pos.z as f64,
            pos.x as f64 + 1.0,
            pos.y as f64 + 0.5,
            pos.z as f64 + 1.0,
        ));
    } else {
        let query = Aabb::from_raw(
            pos.x as f64 - 0.1,
            pos.y as f64 - 0.1,
            pos.z as f64 - 0.1,
            pos.x as f64 + 1.1,
            pos.y as f64 + 1.6,
            pos.z as f64 + 1.1,
        );
        crate::physics_bridge::push_block_collision_aabbs(
            world,
            pos.x,
            pos.y,
            pos.z,
            state,
            query,
            &mut block_boxes,
        );
    }
    if block_boxes.is_empty() {
        return false;
    }

    for &(min, max) in entity_aabbs {
        let ent = Aabb::from_raw(min[0], min[1], min[2], max[0], max[1], max[2]);
        for bb in &block_boxes {
            if bb.intersects(&ent) {
                return true;
            }
        }
    }
    false
}

/// Applies a [`PlacementResult`] to `world` via [`ClientWorld::apply_block_change`].
pub fn apply_placement(world: &mut ClientWorld, plan: &PlacementResult) {
    world.apply_block_change(
        plan.primary.pos.x,
        plan.primary.pos.y,
        plan.primary.pos.z,
        plan.primary.state,
    );
    if let Some(sec) = plan.secondary {
        world.apply_block_change(sec.pos.x, sec.pos.y, sec.pos.z, sec.state);
    }
    for extra in plan.extra_updates.into_iter().flatten() {
        world.apply_block_change(extra.pos.x, extra.pos.y, extra.pos.z, extra.state);
    }
}
