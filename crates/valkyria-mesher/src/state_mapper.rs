//! Maps Minecraft 1.8.9 16-bit block states (`(id << 4) | meta`) plus a 4-bit cardinal
//! neighbor mask into exact vanilla `assets/minecraft/blockstates/<name>.json` filenames
//! and variant keys.
//!
//! All lookups are zero-allocation `O(1)` static table / match dispatches.

use valkyria_core::Face;
use valkyria_world::{BlockShape, block_props};

/// Cardinal neighbor bit for North (`-Z`).
pub const NEIGHBOR_NORTH: u8 = 1;
/// Cardinal neighbor bit for South (`+Z`).
pub const NEIGHBOR_SOUTH: u8 = 2;
/// Cardinal neighbor bit for West (`-X`).
pub const NEIGHBOR_WEST: u8 = 4;
/// Cardinal neighbor bit for East (`+X`).
pub const NEIGHBOR_EAST: u8 = 8;

/// Returns `true` if `state` is an opaque-material full cube that is NOT a gourd (pumpkin/jack-o'-lantern/melon)
/// or barrier (`166`), matching vanilla `BlockFence.canConnectTo` / `BlockWall.canConnectTo`
/// (`blockMaterial.isOpaque() && isFullCube() && blockMaterial != Material.gourd`).
#[inline]
pub const fn is_opaque_non_gourd_full_cube(state: u16) -> bool {
    let id = state >> 4;
    if matches!(id, 0 | 46 | 86 | 89 | 91 | 103 | 166 | 169) {
        return false;
    }
    if matches!(id, 52 | 120 | 165) {
        return true;
    }
    let props = block_props(state);
    props.opaque && matches!(props.shape, BlockShape::FullCube)
}

/// Returns `true` if a wooden fence (`85, 188..=192`) connects to `neighbor_state` in direction `dir`.
///
/// Per vanilla 1.8.9 `BlockFence.canConnectTo`: connects to wooden fences, ANY fence gate
/// (`107, 183..=187`, regardless of facing), and opaque full cubes (excluding pumpkins/melons/barrier).
/// Does NOT connect to nether brick fence (`113`), glass, glass panes, iron bars, or walls.
#[inline]
pub const fn is_wood_fence_connectable(neighbor_state: u16, _dir: Face) -> bool {
    let id = neighbor_state >> 4;
    if id == 166 {
        return false;
    }
    valkyria_world::is_wood_fence_id(id)
        || valkyria_world::is_fence_gate_id(id)
        || is_opaque_non_gourd_full_cube(neighbor_state)
}

/// Returns `true` if a nether brick fence (`113`) connects to `neighbor_state` in direction `dir`.
///
/// Per vanilla 1.8.9 `BlockFence.canConnectTo`: connects ONLY to nether brick fence (`113`),
/// ANY fence gate (`107, 183..=187`), and opaque non-gourd full cubes.
#[inline]
pub const fn is_nether_brick_fence_connectable(neighbor_state: u16, _dir: Face) -> bool {
    let id = neighbor_state >> 4;
    if id == 166 {
        return false;
    }
    id == 113
        || valkyria_world::is_fence_gate_id(id)
        || is_opaque_non_gourd_full_cube(neighbor_state)
}

/// Returns `true` if glass panes (`102, 160`) or iron bars (`101`) connect to `neighbor_state`.
///
/// Per vanilla 1.8.9 `BlockPane.canPaneConnectToBlock`: connects to opaque full cubes, glass
/// (`20, 95`), glass panes (`102, 160`), and iron bars (`101`). Does NOT connect to fences,
/// fence gates, or cobblestone walls.
#[inline]
pub const fn is_pane_connectable(neighbor_state: u16) -> bool {
    let id = neighbor_state >> 4;
    if id == 0 || id == 166 {
        return false;
    }
    // `BlockPane.canPaneConnectToBlock`: `isFullBlock()` (includes Leaves `18, 161` permanently in 1.8.9!)
    // plus Glass (`20, 95`), Panes (`102, 160`), and Iron Bars (`101`).
    if matches!(id, 18 | 20 | 95 | 101 | 102 | 160 | 161) {
        return true;
    }
    let props = block_props(neighbor_state);
    props.opaque && matches!(props.shape, BlockShape::FullCube)
}

/// Returns `true` if a cobblestone/mossy wall (`139`) connects to `neighbor_state` in direction `dir`.
///
/// Per vanilla 1.8.9 `BlockWall.canConnectTo`: connects to walls (`139`), ANY fence gate
/// (`107, 183..=187`), and opaque non-gourd full cubes.
#[inline]
pub const fn is_wall_connectable(neighbor_state: u16, _dir: Face) -> bool {
    let id = neighbor_state >> 4;
    if id == 166 {
        return false;
    }
    id == 139
        || valkyria_world::is_fence_gate_id(id)
        || is_opaque_non_gourd_full_cube(neighbor_state)
}

/// Returns `true` if `state` is a normal opaque full cube (`Block.isNormalCube`).
#[inline]
pub const fn is_normal_cube(state: u16) -> bool {
    let id = state >> 4;
    if id == 0 || matches!(id, 89 | 166 | 169) {
        return false;
    }
    let props = block_props(state);
    props.opaque && matches!(props.shape, BlockShape::FullCube)
}

/// Exact vanilla 1.8.9 `Block.isBlockNormalCube()` (`blockMaterial.blocksMovement() && isFullCube()`),
/// used by `BlockVine.getActualState` (`UP` property).
///
/// Includes opaque full cubes as well as full-cube translucent solids such as leaves (`18, 161`),
/// TNT (`46`), ice (`79`), glowstone (`89`), sea lantern (`169`), and slime (`165`).
#[inline]
pub const fn is_block_normal_cube(state: u16) -> bool {
    let id = state >> 4;
    if id == 0 || matches!(id, 20 | 95) {
        return false;
    }
    if matches!(id, 18 | 46 | 52 | 79 | 89 | 120 | 161 | 165 | 166 | 169) {
        return true;
    }
    let props = block_props(state);
    props.opaque && matches!(props.shape, BlockShape::FullCube)
}

/// Returns `true` if `state` has a solid top surface (`World.doesBlockHaveSolidTopSurface`),
/// delegated to the canonical `valkyria-world` implementation.
#[inline]
pub const fn is_solid_top_surface(state: u16) -> bool {
    valkyria_world::interactions::has_solid_top_surface(state)
}

/// Returns `true` if `state` is flammable per vanilla 1.8.9 `BlockFire.init()`.
#[inline]
pub const fn can_catch_fire(state: u16) -> bool {
    let id = state >> 4;
    matches!(
        id,
        5 | 17
            | 18
            | 31
            | 32
            | 35
            | 37
            | 38
            | 46
            | 47
            | 53
            | 85
            | 106
            | 107
            | 125
            | 126
            | 134..=136
            | 161
            | 162
            | 170
            | 171
            | 173
            | 175
            | 183..=192
    )
}

/// Returns `true` if a neighboring block state should form a horizontal connection with
/// redstone wire (`55`) in direction `dir` (`BlockRedstoneWire.canConnectTo`).
#[inline]
pub const fn is_redstone_connectable_in_dir(state: u16, dir: Face) -> bool {
    let id = state >> 4;
    match id {
        55 => true,
        93 | 94 => {
            // Repeaters only connect to redstone wire along their front/back facing axis.
            let faces_z = (state & 1) == 0;
            match dir {
                Face::North | Face::South => faces_z,
                Face::West | Face::East => !faces_z,
                Face::Up | Face::Down => false,
            }
        }
        _ => is_redstone_connectable(state),
    }
}

/// Returns `true` if a neighboring block state should form a horizontal connection with
/// redstone wire (`55`).
#[inline]
pub const fn is_redstone_connectable(state: u16) -> bool {
    let id = state >> 4;
    matches!(
        id,
        28 // detector_rail
            | 55 // redstone_wire
            | 69 // lever
            | 70 | 72 // pressure plates
            | 75 | 76 // redstone torches
            | 77 | 143 // buttons
            | 93 | 94 // repeaters
            | 131 // tripwire_hook
            | 146 // trapped_chest
            | 147 | 148 // weighted pressure plates
            | 149 | 150 // comparators
            | 151 | 178 // daylight detectors
            | 152 // redstone_block
    )
}

/// Complete 3D neighborhood around a block used for exact vanilla 1.8.9 `Block.getActualState`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BlockNeighbors {
    pub north: u16,
    pub south: u16,
    pub west: u16,
    pub east: u16,
    pub below: u16,
    pub above: u16,
    /// Blocks at `(x, y+1, z-1)`, `(x, y+1, z+1)`, `(x-1, y+1, z)`, `(x+1, y+1, z)` for climbing redstone wire.
    pub north_up: u16,
    pub south_up: u16,
    pub west_up: u16,
    pub east_up: u16,
    /// Blocks at `(x, y-1, z-1)`, `(x, y-1, z+1)`, `(x-1, y-1, z)`, `(x+1, y-1, z)` for descending redstone wire.
    pub north_down: u16,
    pub south_down: u16,
    pub west_down: u16,
    pub east_down: u16,
}

/// Vanilla 1.8.9 `BlockStairs.EnumShape`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StairShape {
    Straight = 0,
    InnerLeft = 1,
    InnerRight = 2,
    OuterLeft = 3,
    OuterRight = 4,
}

/// Returns `true` if `state` is one of the 13 vanilla 1.8.9 stair blocks.
#[inline]
pub const fn is_stair_block(state: u16) -> bool {
    matches!(
        state >> 4,
        53 | 67 | 108 | 109 | 114 | 128 | 134..=136 | 156 | 163 | 164 | 180
    )
}

/// Computes exact vanilla 1.8.9 `BlockStairs.getActualState` shape (`straight`, `inner_left`,
/// `inner_right`, `outer_left`, `outer_right`) from the 4 horizontal neighbors.
pub const fn stair_shape_from_neighbors(
    state: u16,
    north: u16,
    south: u16,
    west: u16,
    east: u16,
) -> StairShape {
    if !is_stair_block(state) {
        return StairShape::Straight;
    }
    let meta = (state & 7) as u8;
    let facing = meta & 3; // 0=E, 1=W, 2=S, 3=N
    let half = meta & 4;
    let is_top = half != 0;

    #[inline]
    const fn same_stair(nb: u16, self_meta: u8) -> bool {
        is_stair_block(nb) && ((nb & 7) as u8) == self_meta
    }

    // 1. Check outer corner against front neighbor (`BlockStairs.func_176306_h` / `func_176307_f`).
    let outer = match facing {
        0 => {
            // EAST -> check east neighbor
            if is_stair_block(east) && ((east & 4) as u8) == half {
                let nf = (east & 3) as u8;
                if nf == 3 && !same_stair(south, meta) {
                    Some(if is_top { StairShape::OuterRight } else { StairShape::OuterLeft })
                } else if nf == 2 && !same_stair(north, meta) {
                    Some(if is_top { StairShape::OuterLeft } else { StairShape::OuterRight })
                } else {
                    None
                }
            } else {
                None
            }
        }
        1 => {
            // WEST -> check west neighbor
            if is_stair_block(west) && ((west & 4) as u8) == half {
                let nf = (west & 3) as u8;
                if nf == 3 && !same_stair(south, meta) {
                    Some(if is_top { StairShape::OuterLeft } else { StairShape::OuterRight })
                } else if nf == 2 && !same_stair(north, meta) {
                    Some(if is_top { StairShape::OuterRight } else { StairShape::OuterLeft })
                } else {
                    None
                }
            } else {
                None
            }
        }
        2 => {
            // SOUTH -> check south neighbor
            if is_stair_block(south) && ((south & 4) as u8) == half {
                let nf = (south & 3) as u8;
                if nf == 1 && !same_stair(east, meta) {
                    Some(if is_top { StairShape::OuterLeft } else { StairShape::OuterRight })
                } else if nf == 0 && !same_stair(west, meta) {
                    Some(if is_top { StairShape::OuterRight } else { StairShape::OuterLeft })
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => {
            // NORTH -> check north neighbor
            if is_stair_block(north) && ((north & 4) as u8) == half {
                let nf = (north & 3) as u8;
                if nf == 1 && !same_stair(east, meta) {
                    Some(if is_top { StairShape::OuterRight } else { StairShape::OuterLeft })
                } else if nf == 0 && !same_stair(west, meta) {
                    Some(if is_top { StairShape::OuterLeft } else { StairShape::OuterRight })
                } else {
                    None
                }
            } else {
                None
            }
        }
    };
    if let Some(shape) = outer {
        return shape;
    }

    // 2. Check inner corner against back neighbor (`BlockStairs.func_176305_g`).
    match facing {
        0 => {
            // EAST -> check west neighbor
            if is_stair_block(west) && ((west & 4) as u8) == half {
                let nf = (west & 3) as u8;
                if nf == 3 && !same_stair(north, meta) {
                    return if is_top { StairShape::InnerRight } else { StairShape::InnerLeft };
                } else if nf == 2 && !same_stair(south, meta) {
                    return if is_top { StairShape::InnerLeft } else { StairShape::InnerRight };
                }
            }
        }
        1 => {
            // WEST -> check east neighbor
            if is_stair_block(east) && ((east & 4) as u8) == half {
                let nf = (east & 3) as u8;
                if nf == 3 && !same_stair(north, meta) {
                    return if is_top { StairShape::InnerLeft } else { StairShape::InnerRight };
                } else if nf == 2 && !same_stair(south, meta) {
                    return if is_top { StairShape::InnerRight } else { StairShape::InnerLeft };
                }
            }
        }
        2 => {
            // SOUTH -> check north neighbor
            if is_stair_block(north) && ((north & 4) as u8) == half {
                let nf = (north & 3) as u8;
                if nf == 1 && !same_stair(west, meta) {
                    return if is_top { StairShape::InnerLeft } else { StairShape::InnerRight };
                } else if nf == 0 && !same_stair(east, meta) {
                    return if is_top { StairShape::InnerRight } else { StairShape::InnerLeft };
                }
            }
        }
        _ => {
            // NORTH -> check south neighbor
            if is_stair_block(south) && ((south & 4) as u8) == half {
                let nf = (south & 3) as u8;
                if nf == 1 && !same_stair(west, meta) {
                    return if is_top { StairShape::InnerRight } else { StairShape::InnerLeft };
                } else if nf == 0 && !same_stair(east, meta) {
                    return if is_top { StairShape::InnerLeft } else { StairShape::InnerRight };
                }
            }
        }
    }

    StairShape::Straight
}

/// Vanilla 1.8.9 `BlockRedstoneWire.EnumAttachPosition`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RedstoneAttach {
    None = 0,
    Side = 1,
    Up = 2,
}

/// Exact vanilla 1.8.9 `BlockRedstoneWire.getAttachPosition` for one horizontal direction.
#[inline]
pub const fn redstone_attach_position(
    side_state: u16,
    above_state: u16,
    side_up_state: u16,
    side_down_state: u16,
    dir: Face,
) -> RedstoneAttach {
    let side_normal = is_block_normal_cube(side_state);
    if is_redstone_connectable_in_dir(side_state, dir)
        || (!side_normal && (side_down_state >> 4) == 55)
    {
        RedstoneAttach::Side
    } else if !is_block_normal_cube(above_state) && side_normal && (side_up_state >> 4) == 55 {
        RedstoneAttach::Up
    } else {
        RedstoneAttach::None
    }
}

/// Returns `true` if a repeater (`93, 94`) is locked by a powered side-facing repeater (`94`)
/// or comparator (`150` or `149` with power bit 8) per `BlockRedstoneRepeater.isLocked`.
#[inline]
pub const fn is_repeater_locked(
    state: u16,
    north: u16,
    south: u16,
    west: u16,
    east: u16,
) -> bool {
    #[inline]
    const fn is_powered_diode(s: u16) -> bool {
        let id = s >> 4;
        id == 94 || id == 150 || (id == 149 && (s & 8) != 0)
    }
    let faces_z = (state & 1) == 0;
    if faces_z {
        // Repeater faces S (0) or N (2): check West (diode facing W=1 outputs East) and East (diode facing E=3 outputs West).
        (is_powered_diode(west) && (west & 3) == 1) || (is_powered_diode(east) && (east & 3) == 3)
    } else {
        // Repeater faces W (1) or E (3): check North (diode facing N=2 outputs South) and South (diode facing S=0 outputs North).
        (is_powered_diode(north) && (north & 3) == 2)
            || (is_powered_diode(south) && (south & 3) == 0)
    }
}

/// Returns `true` if a fence gate (`107, 183..=187`) is flanked by a cobblestone wall (`139`)
/// on either perpendicular side (`BlockFenceGate.getActualState`).
#[inline]
pub const fn is_fence_gate_in_wall(
    state: u16,
    north: u16,
    south: u16,
    west: u16,
    east: u16,
) -> bool {
    let faces_z = (state & 1) == 0;
    if faces_z {
        (west >> 4) == 139 || (east >> 4) == 139
    } else {
        (north >> 4) == 139 || (south >> 4) == 139
    }
}

/// Exact vanilla 1.8.9 `BlockTripWire.isConnectedTo(world, pos, state, direction)`:
/// - Connects to `tripwire_hook` (`131`) ONLY when the hook faces `dir.opposite()`
///   (`EnumFacing.getHorizontal(meta & 3)`: `0=S, 1=W, 2=N, 3=E`).
/// - Connects to `tripwire` (`132`) ONLY when both wires have the same `SUSPENDED` bit (`& 2`).
#[inline]
pub const fn is_tripwire_connected_to(self_state: u16, neighbor_state: u16, dir: Face) -> bool {
    match neighbor_state >> 4 {
        131 => {
            let hook_facing = neighbor_state & 3;
            match dir {
                Face::North => hook_facing == 0, // opposite = South (0)
                Face::East => hook_facing == 1,  // opposite = West (1)
                Face::South => hook_facing == 2, // opposite = North (2)
                Face::West => hook_facing == 3,  // opposite = East (3)
                Face::Up | Face::Down => false,
            }
        }
        132 => (self_state & 2) == (neighbor_state & 2),
        _ => false,
    }
}

/// All 13 vanilla 1.8.9 stair blockstate file names.
pub(crate) const ALL_STAIR_BLOCKSTATES: [&str; 13] = [
    "oak_stairs",
    "stone_stairs",
    "brick_stairs",
    "stone_brick_stairs",
    "nether_brick_stairs",
    "sandstone_stairs",
    "spruce_stairs",
    "birch_stairs",
    "jungle_stairs",
    "quartz_stairs",
    "acacia_stairs",
    "dark_oak_stairs",
    "red_sandstone_stairs",
];

/// All 40 stair variant keys indexed by `(shape as usize) * 8 + (meta & 7)`
/// where `shape`: `0=straight, 1=inner_left, 2=inner_right, 3=outer_left, 4=outer_right`,
/// and `meta & 7`: `0..4 = bottom E/W/S/N`, `4..8 = top E/W/S/N`.
pub(crate) const STAIR_VARIANTS: [&str; 40] = [
    // straight
    "facing=east,half=bottom,shape=straight",
    "facing=west,half=bottom,shape=straight",
    "facing=south,half=bottom,shape=straight",
    "facing=north,half=bottom,shape=straight",
    "facing=east,half=top,shape=straight",
    "facing=west,half=top,shape=straight",
    "facing=south,half=top,shape=straight",
    "facing=north,half=top,shape=straight",
    // inner_left
    "facing=east,half=bottom,shape=inner_left",
    "facing=west,half=bottom,shape=inner_left",
    "facing=south,half=bottom,shape=inner_left",
    "facing=north,half=bottom,shape=inner_left",
    "facing=east,half=top,shape=inner_left",
    "facing=west,half=top,shape=inner_left",
    "facing=south,half=top,shape=inner_left",
    "facing=north,half=top,shape=inner_left",
    // inner_right
    "facing=east,half=bottom,shape=inner_right",
    "facing=west,half=bottom,shape=inner_right",
    "facing=south,half=bottom,shape=inner_right",
    "facing=north,half=bottom,shape=inner_right",
    "facing=east,half=top,shape=inner_right",
    "facing=west,half=top,shape=inner_right",
    "facing=south,half=top,shape=inner_right",
    "facing=north,half=top,shape=inner_right",
    // outer_left
    "facing=east,half=bottom,shape=outer_left",
    "facing=west,half=bottom,shape=outer_left",
    "facing=south,half=bottom,shape=outer_left",
    "facing=north,half=bottom,shape=outer_left",
    "facing=east,half=top,shape=outer_left",
    "facing=west,half=top,shape=outer_left",
    "facing=south,half=top,shape=outer_left",
    "facing=north,half=top,shape=outer_left",
    // outer_right
    "facing=east,half=bottom,shape=outer_right",
    "facing=west,half=bottom,shape=outer_right",
    "facing=south,half=bottom,shape=outer_right",
    "facing=north,half=bottom,shape=outer_right",
    "facing=east,half=top,shape=outer_right",
    "facing=west,half=top,shape=outer_right",
    "facing=south,half=top,shape=outer_right",
    "facing=north,half=top,shape=outer_right",
];

/// All 15 vanilla 1.8.9 single-slab blockstate file names.
pub(crate) const ALL_SLAB_BLOCKSTATES: [&str; 15] = [
    "stone_slab",
    "sandstone_slab",
    "wood_old_slab",
    "cobblestone_slab",
    "brick_slab",
    "stone_brick_slab",
    "nether_brick_slab",
    "quartz_slab",
    "oak_slab",
    "spruce_slab",
    "birch_slab",
    "jungle_slab",
    "acacia_slab",
    "dark_oak_slab",
    "red_sandstone_slab",
];

pub(crate) const SLAB_VARIANTS: [&str; 2] = ["half=bottom", "half=top"];

/// All 3 vanilla 1.8.9 torch blockstate file names.
pub(crate) const ALL_TORCH_BLOCKSTATES: [&str; 3] =
    ["torch", "redstone_torch", "unlit_redstone_torch"];

pub(crate) const TORCH_VARIANTS: [&str; 5] = [
    "facing=up",
    "facing=east",
    "facing=west",
    "facing=south",
    "facing=north",
];

/// All 7 vanilla 1.8.9 fence blockstate file names.
pub(crate) const ALL_FENCE_BLOCKSTATES: [&str; 7] = [
    "fence",
    "nether_brick_fence",
    "spruce_fence",
    "birch_fence",
    "jungle_fence",
    "dark_oak_fence",
    "acacia_fence",
];

/// Cardinal NSEW connection variant keys indexed by `neighbors_solid & 0x0F`
/// (`N = 1, S = 2, W = 4, E = 8`). Shared by fences, glass panes, stained glass panes, and iron bars.
pub(crate) const NSEW_VARIANTS: [&str; 16] = [
    // 0b0000: none
    "east=false,north=false,south=false,west=false",
    // 0b0001: N
    "east=false,north=true,south=false,west=false",
    // 0b0010: S
    "east=false,north=false,south=true,west=false",
    // 0b0011: N|S
    "east=false,north=true,south=true,west=false",
    // 0b0100: W
    "east=false,north=false,south=false,west=true",
    // 0b0101: N|W
    "east=false,north=true,south=false,west=true",
    // 0b0110: S|W
    "east=false,north=false,south=true,west=true",
    // 0b0111: N|S|W
    "east=false,north=true,south=true,west=true",
    // 0b1000: E
    "east=true,north=false,south=false,west=false",
    // 0b1001: N|E
    "east=true,north=true,south=false,west=false",
    // 0b1010: S|E
    "east=true,north=false,south=true,west=false",
    // 0b1011: N|S|E
    "east=true,north=true,south=true,west=false",
    // 0b1100: W|E
    "east=true,north=false,south=false,west=true",
    // 0b1101: N|W|E
    "east=true,north=true,south=false,west=true",
    // 0b1110: S|W|E
    "east=true,north=false,south=true,west=true",
    // 0b1111: N|S|W|E
    "east=true,north=true,south=true,west=true",
];

/// Cobblestone wall variant keys indexed by `(up << 4) | (neighbors_solid & 0x0F)` (`N=1, S=2, W=4, E=8`).
/// Matches vanilla `BlockWall`: `up=true` when `!is_air(above)` or corner/end/post; `up=false` only
/// for straight N-S or straight E-W segments with air directly above.
pub(crate) const WALL_VARIANTS: [&str; 32] = [
    // up=false (0..16)
    "east=false,north=false,south=false,up=false,west=false",
    "east=false,north=true,south=false,up=false,west=false",
    "east=false,north=false,south=true,up=false,west=false",
    "east=false,north=true,south=true,up=false,west=false",
    "east=false,north=false,south=false,up=false,west=true",
    "east=false,north=true,south=false,up=false,west=true",
    "east=false,north=false,south=true,up=false,west=true",
    "east=false,north=true,south=true,up=false,west=true",
    "east=true,north=false,south=false,up=false,west=false",
    "east=true,north=true,south=false,up=false,west=false",
    "east=true,north=false,south=true,up=false,west=false",
    "east=true,north=true,south=true,up=false,west=false",
    "east=true,north=false,south=false,up=false,west=true",
    "east=true,north=true,south=false,up=false,west=true",
    "east=true,north=false,south=true,up=false,west=true",
    "east=true,north=true,south=true,up=false,west=true",
    // up=true (16..32)
    "east=false,north=false,south=false,up=true,west=false",
    "east=false,north=true,south=false,up=true,west=false",
    "east=false,north=false,south=true,up=true,west=false",
    "east=false,north=true,south=true,up=true,west=false",
    "east=false,north=false,south=false,up=true,west=true",
    "east=false,north=true,south=false,up=true,west=true",
    "east=false,north=false,south=true,up=true,west=true",
    "east=false,north=true,south=true,up=true,west=true",
    "east=true,north=false,south=false,up=true,west=false",
    "east=true,north=true,south=false,up=true,west=false",
    "east=true,north=false,south=true,up=true,west=false",
    "east=true,north=true,south=true,up=true,west=false",
    "east=true,north=false,south=false,up=true,west=true",
    "east=true,north=true,south=false,up=true,west=true",
    "east=true,north=false,south=true,up=true,west=true",
    "east=true,north=true,south=true,up=true,west=true",
];

/// All 6 vanilla 1.8.9 fence gate blockstate file names.
pub(crate) const ALL_FENCE_GATE_BLOCKSTATES: [&str; 6] = [
    "fence_gate",
    "spruce_fence_gate",
    "birch_fence_gate",
    "jungle_fence_gate",
    "dark_oak_fence_gate",
    "acacia_fence_gate",
];

/// Fence gate variant keys indexed by `(in_wall << 3) | (meta & 7)` (`meta & 3`: 0=S, 1=W, 2=N, 3=E; bit 2 = open).
pub(crate) const FENCE_GATE_VARIANTS: [&str; 16] = [
    "facing=south,in_wall=false,open=false",
    "facing=west,in_wall=false,open=false",
    "facing=north,in_wall=false,open=false",
    "facing=east,in_wall=false,open=false",
    "facing=south,in_wall=false,open=true",
    "facing=west,in_wall=false,open=true",
    "facing=north,in_wall=false,open=true",
    "facing=east,in_wall=false,open=true",
    "facing=south,in_wall=true,open=false",
    "facing=west,in_wall=true,open=false",
    "facing=north,in_wall=true,open=false",
    "facing=east,in_wall=true,open=false",
    "facing=south,in_wall=true,open=true",
    "facing=west,in_wall=true,open=true",
    "facing=north,in_wall=true,open=true",
    "facing=east,in_wall=true,open=true",
];

/// All 7 vanilla 1.8.9 door blockstate file names.
pub(crate) const ALL_DOOR_BLOCKSTATES: [&str; 7] = [
    "wooden_door",
    "iron_door",
    "spruce_door",
    "birch_door",
    "jungle_door",
    "acacia_door",
    "dark_oak_door",
];

/// All 32 door variant keys indexed by `(upper << 4) | (hinge_right << 3) | (open << 2) | (facing_meta & 3)`
/// where `facing_meta` matches 1.8.9 `BlockDoor`: `0=east, 1=south, 2=west, 3=north`.
pub(crate) const ALL_DOOR_VARIANTS: [&str; 32] = [
    // lower, hinge=left, open=false
    "facing=east,half=lower,hinge=left,open=false",
    "facing=south,half=lower,hinge=left,open=false",
    "facing=west,half=lower,hinge=left,open=false",
    "facing=north,half=lower,hinge=left,open=false",
    // lower, hinge=left, open=true
    "facing=east,half=lower,hinge=left,open=true",
    "facing=south,half=lower,hinge=left,open=true",
    "facing=west,half=lower,hinge=left,open=true",
    "facing=north,half=lower,hinge=left,open=true",
    // lower, hinge=right, open=false
    "facing=east,half=lower,hinge=right,open=false",
    "facing=south,half=lower,hinge=right,open=false",
    "facing=west,half=lower,hinge=right,open=false",
    "facing=north,half=lower,hinge=right,open=false",
    // lower, hinge=right, open=true
    "facing=east,half=lower,hinge=right,open=true",
    "facing=south,half=lower,hinge=right,open=true",
    "facing=west,half=lower,hinge=right,open=true",
    "facing=north,half=lower,hinge=right,open=true",
    // upper, hinge=left, open=false
    "facing=east,half=upper,hinge=left,open=false",
    "facing=south,half=upper,hinge=left,open=false",
    "facing=west,half=upper,hinge=left,open=false",
    "facing=north,half=upper,hinge=left,open=false",
    // upper, hinge=left, open=true
    "facing=east,half=upper,hinge=left,open=true",
    "facing=south,half=upper,hinge=left,open=true",
    "facing=west,half=upper,hinge=left,open=true",
    "facing=north,half=upper,hinge=left,open=true",
    // upper, hinge=right, open=false
    "facing=east,half=upper,hinge=right,open=false",
    "facing=south,half=upper,hinge=right,open=false",
    "facing=west,half=upper,hinge=right,open=false",
    "facing=north,half=upper,hinge=right,open=false",
    // upper, hinge=right, open=true
    "facing=east,half=upper,hinge=right,open=true",
    "facing=south,half=upper,hinge=right,open=true",
    "facing=west,half=upper,hinge=right,open=true",
    "facing=north,half=upper,hinge=right,open=true",
];

/// Build the exact 1.8.9 door variant key when combining lower-half (`facing_meta`, `open`)
/// and upper-half (`hinge_right`) metadata.
///
/// `facing_meta & 3`: `0 = east`, `1 = south`, `2 = west`, `3 = north`.
#[inline]
pub const fn door_variant_key(
    facing_meta: u8,
    open: bool,
    upper: bool,
    hinge_right: bool,
) -> &'static str {
    let idx = ((upper as usize) << 4)
        | ((hinge_right as usize) << 3)
        | ((open as usize) << 2)
        | ((facing_meta & 3) as usize);
    ALL_DOOR_VARIANTS[idx]
}

/// Trapdoor variant keys indexed by `meta & 15`:
/// `meta & 3`: `0=north, 1=south, 2=west, 3=east`; bit 2 (`& 4`): `open`; bit 3 (`& 8`): `half=top`.
pub(crate) const TRAPDOOR_VARIANTS: [&str; 16] = [
    // bottom, closed
    "facing=north,half=bottom,open=false",
    "facing=south,half=bottom,open=false",
    "facing=west,half=bottom,open=false",
    "facing=east,half=bottom,open=false",
    // bottom, open
    "facing=north,half=bottom,open=true",
    "facing=south,half=bottom,open=true",
    "facing=west,half=bottom,open=true",
    "facing=east,half=bottom,open=true",
    // top, closed
    "facing=north,half=top,open=false",
    "facing=south,half=top,open=false",
    "facing=west,half=top,open=false",
    "facing=east,half=top,open=false",
    // top, open
    "facing=north,half=top,open=true",
    "facing=south,half=top,open=true",
    "facing=west,half=top,open=true",
    "facing=east,half=top,open=true",
];

/// Regular rail variant keys indexed by `meta` (`0..=9`).
pub(crate) const RAIL_VARIANTS: [&str; 10] = [
    "shape=north_south",
    "shape=east_west",
    "shape=ascending_east",
    "shape=ascending_west",
    "shape=ascending_north",
    "shape=ascending_south",
    "shape=south_east",
    "shape=south_west",
    "shape=north_west",
    "shape=north_east",
];

/// Powered/detector/activator rail variant keys indexed by `(powered * 6) + shape_idx (0..6)`.
pub(crate) const POWERED_RAIL_VARIANTS: [&str; 12] = [
    "powered=false,shape=north_south",
    "powered=false,shape=east_west",
    "powered=false,shape=ascending_east",
    "powered=false,shape=ascending_west",
    "powered=false,shape=ascending_north",
    "powered=false,shape=ascending_south",
    "powered=true,shape=north_south",
    "powered=true,shape=east_west",
    "powered=true,shape=ascending_east",
    "powered=true,shape=ascending_west",
    "powered=true,shape=ascending_north",
    "powered=true,shape=ascending_south",
];

/// Bed variant keys indexed by `((is_head) << 2) | (meta & 3)` where `0=S, 1=W, 2=N, 3=E`.
pub(crate) const BED_VARIANTS: [&str; 8] = [
    "facing=south,part=foot",
    "facing=west,part=foot",
    "facing=north,part=foot",
    "facing=east,part=foot",
    "facing=south,part=head",
    "facing=west,part=head",
    "facing=north,part=head",
    "facing=east,part=head",
];

/// Ladder facing variants.
pub(crate) const LADDER_VARIANTS: [&str; 4] = [
    "facing=north",
    "facing=south",
    "facing=west",
    "facing=east",
];

/// Button variants indexed by `(powered * 6) + dir_idx (0=down,1=east,2=west,3=south,4=north,5=up)`.
pub(crate) const BUTTON_VARIANTS: [&str; 12] = [
    "facing=down,powered=false",
    "facing=east,powered=false",
    "facing=west,powered=false",
    "facing=south,powered=false",
    "facing=north,powered=false",
    "facing=up,powered=false",
    "facing=down,powered=true",
    "facing=east,powered=true",
    "facing=west,powered=true",
    "facing=south,powered=true",
    "facing=north,powered=true",
    "facing=up,powered=true",
];

/// Lever variants indexed by `meta & 15` (`meta & 7` = `EnumOrientation`, bit 3 = powered).
pub(crate) const LEVER_VARIANTS: [&str; 16] = [
    "facing=down_x,powered=false",
    "facing=east,powered=false",
    "facing=west,powered=false",
    "facing=south,powered=false",
    "facing=north,powered=false",
    "facing=up_z,powered=false",
    "facing=up_x,powered=false",
    "facing=down_z,powered=false",
    "facing=down_x,powered=true",
    "facing=east,powered=true",
    "facing=west,powered=true",
    "facing=south,powered=true",
    "facing=north,powered=true",
    "facing=up_z,powered=true",
    "facing=up_x,powered=true",
    "facing=down_z,powered=true",
];

/// Brewing stand variants indexed by `meta & 7` (bits 0, 1, 2 = bottle slots 0, 1, 2).
pub(crate) const BREWING_STAND_VARIANTS: [&str; 8] = [
    "has_bottle_0=false,has_bottle_1=false,has_bottle_2=false",
    "has_bottle_0=true,has_bottle_1=false,has_bottle_2=false",
    "has_bottle_0=false,has_bottle_1=true,has_bottle_2=false",
    "has_bottle_0=true,has_bottle_1=true,has_bottle_2=false",
    "has_bottle_0=false,has_bottle_1=false,has_bottle_2=true",
    "has_bottle_0=true,has_bottle_1=false,has_bottle_2=true",
    "has_bottle_0=false,has_bottle_1=true,has_bottle_2=true",
    "has_bottle_0=true,has_bottle_1=true,has_bottle_2=true",
];

/// Anvil variants indexed by `(damage.min(2) * 4) + (meta & 3)` where `0=S, 1=W, 2=N, 3=E`.
pub(crate) const ANVIL_VARIANTS: [&str; 12] = [
    "damage=0,facing=south",
    "damage=0,facing=west",
    "damage=0,facing=north",
    "damage=0,facing=east",
    "damage=1,facing=south",
    "damage=1,facing=west",
    "damage=1,facing=north",
    "damage=1,facing=east",
    "damage=2,facing=south",
    "damage=2,facing=west",
    "damage=2,facing=north",
    "damage=2,facing=east",
];

pub(crate) const CAULDRON_VARIANTS: [&str; 4] = ["level=0", "level=1", "level=2", "level=3"];

pub(crate) const POWER_0_15: [&str; 16] = [
    "power=0", "power=1", "power=2", "power=3", "power=4", "power=5", "power=6", "power=7",
    "power=8", "power=9", "power=10", "power=11", "power=12", "power=13", "power=14", "power=15",
];

pub(crate) const AGE_0_7: [&str; 8] = [
    "age=0", "age=1", "age=2", "age=3", "age=4", "age=5", "age=6", "age=7",
];

pub(crate) const MOISTURE_0_7: [&str; 8] = [
    "moisture=0",
    "moisture=1",
    "moisture=2",
    "moisture=3",
    "moisture=4",
    "moisture=5",
    "moisture=6",
    "moisture=7",
];

pub(crate) const SNOW_LAYERS: [&str; 8] = [
    "layers=1", "layers=2", "layers=3", "layers=4", "layers=5", "layers=6", "layers=7", "layers=8",
];

pub(crate) const CAKE_BITES: [&str; 7] = [
    "bites=0", "bites=1", "bites=2", "bites=3", "bites=4", "bites=5", "bites=6",
];

pub(crate) const END_PORTAL_FRAME_VARIANTS: [&str; 8] = [
    "eye=false,facing=south",
    "eye=false,facing=west",
    "eye=false,facing=north",
    "eye=false,facing=east",
    "eye=true,facing=south",
    "eye=true,facing=west",
    "eye=true,facing=north",
    "eye=true,facing=east",
];

pub(crate) const HOPPER_VARIANTS: [&str; 5] = [
    "facing=down",
    "facing=north",
    "facing=south",
    "facing=west",
    "facing=east",
];

pub(crate) const STAINED_GLASS_PANE_BLOCKSTATES: [&str; 16] = [
    "white_stained_glass_pane",
    "orange_stained_glass_pane",
    "magenta_stained_glass_pane",
    "light_blue_stained_glass_pane",
    "yellow_stained_glass_pane",
    "lime_stained_glass_pane",
    "pink_stained_glass_pane",
    "gray_stained_glass_pane",
    "silver_stained_glass_pane",
    "cyan_stained_glass_pane",
    "purple_stained_glass_pane",
    "blue_stained_glass_pane",
    "brown_stained_glass_pane",
    "green_stained_glass_pane",
    "red_stained_glass_pane",
    "black_stained_glass_pane",
];

pub(crate) const CARPET_BLOCKSTATES: [&str; 16] = [
    "white_carpet",
    "orange_carpet",
    "magenta_carpet",
    "light_blue_carpet",
    "yellow_carpet",
    "lime_carpet",
    "pink_carpet",
    "gray_carpet",
    "silver_carpet",
    "cyan_carpet",
    "purple_carpet",
    "blue_carpet",
    "brown_carpet",
    "green_carpet",
    "red_carpet",
    "black_carpet",
];

pub(crate) const FLOWER_BLOCKSTATES: [&str; 10] = [
    "dandelion",
    "poppy",
    "blue_orchid",
    "allium",
    "houstonia",
    "red_tulip",
    "orange_tulip",
    "white_tulip",
    "pink_tulip",
    "oxeye_daisy",
];

pub(crate) const SAPLING_BLOCKSTATES: [&str; 6] = [
    "oak_sapling",
    "spruce_sapling",
    "birch_sapling",
    "jungle_sapling",
    "acacia_sapling",
    "dark_oak_sapling",
];

pub(crate) const DOUBLE_PLANT_BLOCKSTATES: [&str; 6] = [
    "sunflower",
    "syringa",
    "double_grass",
    "double_fern",
    "double_rose",
    "paeonia",
];

/// Piston & sticky piston variant keys indexed by `(extended * 6) + dir_idx (0=D,1=U,2=N,3=S,4=W,5=E)`.
pub(crate) const PISTON_VARIANTS: [&str; 12] = [
    "extended=false,facing=down",
    "extended=false,facing=up",
    "extended=false,facing=north",
    "extended=false,facing=south",
    "extended=false,facing=west",
    "extended=false,facing=east",
    "extended=true,facing=down",
    "extended=true,facing=up",
    "extended=true,facing=north",
    "extended=true,facing=south",
    "extended=true,facing=west",
    "extended=true,facing=east",
];

/// Piston head variant keys indexed by `(sticky * 6) + dir_idx (0=D,1=U,2=N,3=S,4=W,5=E)`.
pub(crate) const PISTON_HEAD_VARIANTS: [&str; 12] = [
    "facing=down,short=false,type=normal",
    "facing=up,short=false,type=normal",
    "facing=north,short=false,type=normal",
    "facing=south,short=false,type=normal",
    "facing=west,short=false,type=normal",
    "facing=east,short=false,type=normal",
    "facing=down,short=false,type=sticky",
    "facing=up,short=false,type=sticky",
    "facing=north,short=false,type=sticky",
    "facing=south,short=false,type=sticky",
    "facing=west,short=false,type=sticky",
    "facing=east,short=false,type=sticky",
];

/// Vine variant keys indexed by `(up << 4) | (meta & 0x0F)` where vanilla `BlockVine` meta bits
/// are `1=south, 2=west, 4=north, 8=east`.
pub(crate) const VINE_VARIANTS: [&str; 32] = [
    // up=false
    "east=false,north=false,south=false,up=false,west=false",
    "east=false,north=false,south=true,up=false,west=false",
    "east=false,north=false,south=false,up=false,west=true",
    "east=false,north=false,south=true,up=false,west=true",
    "east=false,north=true,south=false,up=false,west=false",
    "east=false,north=true,south=true,up=false,west=false",
    "east=false,north=true,south=false,up=false,west=true",
    "east=false,north=true,south=true,up=false,west=true",
    "east=true,north=false,south=false,up=false,west=false",
    "east=true,north=false,south=true,up=false,west=false",
    "east=true,north=false,south=false,up=false,west=true",
    "east=true,north=false,south=true,up=false,west=true",
    "east=true,north=true,south=false,up=false,west=false",
    "east=true,north=true,south=true,up=false,west=false",
    "east=true,north=true,south=false,up=false,west=true",
    "east=true,north=true,south=true,up=false,west=true",
    // up=true
    "east=false,north=false,south=false,up=true,west=false",
    "east=false,north=false,south=true,up=true,west=false",
    "east=false,north=false,south=false,up=true,west=true",
    "east=false,north=false,south=true,up=true,west=true",
    "east=false,north=true,south=false,up=true,west=false",
    "east=false,north=true,south=true,up=true,west=false",
    "east=false,north=true,south=false,up=true,west=true",
    "east=false,north=true,south=true,up=true,west=true",
    "east=true,north=false,south=false,up=true,west=false",
    "east=true,north=false,south=true,up=true,west=false",
    "east=true,north=false,south=false,up=true,west=true",
    "east=true,north=false,south=true,up=true,west=true",
    "east=true,north=true,south=false,up=true,west=false",
    "east=true,north=true,south=true,up=true,west=false",
    "east=true,north=true,south=false,up=true,west=true",
    "east=true,north=true,south=true,up=true,west=true",
];

/// Cocoa bean variant keys indexed by `age.min(2) * 4 + (meta & 3)` (`0=S, 1=W, 2=N, 3=E`).
pub(crate) const COCOA_VARIANTS: [&str; 12] = [
    "age=0,facing=south",
    "age=0,facing=west",
    "age=0,facing=north",
    "age=0,facing=east",
    "age=1,facing=south",
    "age=1,facing=west",
    "age=1,facing=north",
    "age=1,facing=east",
    "age=2,facing=south",
    "age=2,facing=west",
    "age=2,facing=north",
    "age=2,facing=east",
];

/// All 81 vanilla 1.8.9 redstone wire variant keys indexed by
/// `(east as usize) * 27 + (north as usize) * 9 + (south as usize) * 3 + (west as usize)`
/// where `0 = none, 1 = side, 2 = up`.
pub(crate) const REDSTONE_WIRE_VARIANTS: [&str; 81] = [
    // east=none
    "east=none,north=none,south=none,west=none",
    "east=none,north=none,south=none,west=side",
    "east=none,north=none,south=none,west=up",
    "east=none,north=none,south=side,west=none",
    "east=none,north=none,south=side,west=side",
    "east=none,north=none,south=side,west=up",
    "east=none,north=none,south=up,west=none",
    "east=none,north=none,south=up,west=side",
    "east=none,north=none,south=up,west=up",
    "east=none,north=side,south=none,west=none",
    "east=none,north=side,south=none,west=side",
    "east=none,north=side,south=none,west=up",
    "east=none,north=side,south=side,west=none",
    "east=none,north=side,south=side,west=side",
    "east=none,north=side,south=side,west=up",
    "east=none,north=side,south=up,west=none",
    "east=none,north=side,south=up,west=side",
    "east=none,north=side,south=up,west=up",
    "east=none,north=up,south=none,west=none",
    "east=none,north=up,south=none,west=side",
    "east=none,north=up,south=none,west=up",
    "east=none,north=up,south=side,west=none",
    "east=none,north=up,south=side,west=side",
    "east=none,north=up,south=side,west=up",
    "east=none,north=up,south=up,west=none",
    "east=none,north=up,south=up,west=side",
    "east=none,north=up,south=up,west=up",
    // east=side
    "east=side,north=none,south=none,west=none",
    "east=side,north=none,south=none,west=side",
    "east=side,north=none,south=none,west=up",
    "east=side,north=none,south=side,west=none",
    "east=side,north=none,south=side,west=side",
    "east=side,north=none,south=side,west=up",
    "east=side,north=none,south=up,west=none",
    "east=side,north=none,south=up,west=side",
    "east=side,north=none,south=up,west=up",
    "east=side,north=side,south=none,west=none",
    "east=side,north=side,south=none,west=side",
    "east=side,north=side,south=none,west=up",
    "east=side,north=side,south=side,west=none",
    "east=side,north=side,south=side,west=side",
    "east=side,north=side,south=side,west=up",
    "east=side,north=side,south=up,west=none",
    "east=side,north=side,south=up,west=side",
    "east=side,north=side,south=up,west=up",
    "east=side,north=up,south=none,west=none",
    "east=side,north=up,south=none,west=side",
    "east=side,north=up,south=none,west=up",
    "east=side,north=up,south=side,west=none",
    "east=side,north=up,south=side,west=side",
    "east=side,north=up,south=side,west=up",
    "east=side,north=up,south=up,west=none",
    "east=side,north=up,south=up,west=side",
    "east=side,north=up,south=up,west=up",
    // east=up
    "east=up,north=none,south=none,west=none",
    "east=up,north=none,south=none,west=side",
    "east=up,north=none,south=none,west=up",
    "east=up,north=none,south=side,west=none",
    "east=up,north=none,south=side,west=side",
    "east=up,north=none,south=side,west=up",
    "east=up,north=none,south=up,west=none",
    "east=up,north=none,south=up,west=side",
    "east=up,north=none,south=up,west=up",
    "east=up,north=side,south=none,west=none",
    "east=up,north=side,south=none,west=side",
    "east=up,north=side,south=none,west=up",
    "east=up,north=side,south=side,west=none",
    "east=up,north=side,south=side,west=side",
    "east=up,north=side,south=side,west=up",
    "east=up,north=side,south=up,west=none",
    "east=up,north=side,south=up,west=side",
    "east=up,north=side,south=up,west=up",
    "east=up,north=up,south=none,west=none",
    "east=up,north=up,south=none,west=side",
    "east=up,north=up,south=none,west=up",
    "east=up,north=up,south=side,west=none",
    "east=up,north=up,south=side,west=side",
    "east=up,north=up,south=side,west=up",
    "east=up,north=up,south=up,west=none",
    "east=up,north=up,south=up,west=side",
    "east=up,north=up,south=up,west=up",
];

/// Build the exact 1.8.9 `redstone_wire` variant key from per-direction attach states.
#[inline]
pub const fn redstone_wire_variant_key(
    east: RedstoneAttach,
    north: RedstoneAttach,
    south: RedstoneAttach,
    west: RedstoneAttach,
) -> &'static str {
    REDSTONE_WIRE_VARIANTS[
        (east as usize) * 27 + (north as usize) * 9 + (south as usize) * 3 + (west as usize)
    ]
}

/// Repeater variant keys indexed by `(locked << 4) | (((meta >> 2) & 3) * 4 + (meta & 3))`
/// (`0=S, 1=W, 2=N, 3=E`).
pub(crate) const REPEATER_VARIANTS: [&str; 32] = [
    // locked=false
    "delay=1,facing=south,locked=false",
    "delay=1,facing=west,locked=false",
    "delay=1,facing=north,locked=false",
    "delay=1,facing=east,locked=false",
    "delay=2,facing=south,locked=false",
    "delay=2,facing=west,locked=false",
    "delay=2,facing=north,locked=false",
    "delay=2,facing=east,locked=false",
    "delay=3,facing=south,locked=false",
    "delay=3,facing=west,locked=false",
    "delay=3,facing=north,locked=false",
    "delay=3,facing=east,locked=false",
    "delay=4,facing=south,locked=false",
    "delay=4,facing=west,locked=false",
    "delay=4,facing=north,locked=false",
    "delay=4,facing=east,locked=false",
    // locked=true
    "delay=1,facing=south,locked=true",
    "delay=1,facing=west,locked=true",
    "delay=1,facing=north,locked=true",
    "delay=1,facing=east,locked=true",
    "delay=2,facing=south,locked=true",
    "delay=2,facing=west,locked=true",
    "delay=2,facing=north,locked=true",
    "delay=2,facing=east,locked=true",
    "delay=3,facing=south,locked=true",
    "delay=3,facing=west,locked=true",
    "delay=3,facing=north,locked=true",
    "delay=3,facing=east,locked=true",
    "delay=4,facing=south,locked=true",
    "delay=4,facing=west,locked=true",
    "delay=4,facing=north,locked=true",
    "delay=4,facing=east,locked=true",
];

/// Comparator variant keys indexed by `(powered << 3) | (subtract << 2) | (meta & 3)` (`0=S, 1=W, 2=N, 3=E`).
pub(crate) const COMPARATOR_VARIANTS: [&str; 16] = [
    "facing=south,mode=compare,powered=false",
    "facing=west,mode=compare,powered=false",
    "facing=north,mode=compare,powered=false",
    "facing=east,mode=compare,powered=false",
    "facing=south,mode=subtract,powered=false",
    "facing=west,mode=subtract,powered=false",
    "facing=north,mode=subtract,powered=false",
    "facing=east,mode=subtract,powered=false",
    "facing=south,mode=compare,powered=true",
    "facing=west,mode=compare,powered=true",
    "facing=north,mode=compare,powered=true",
    "facing=east,mode=compare,powered=true",
    "facing=south,mode=subtract,powered=true",
    "facing=west,mode=subtract,powered=true",
    "facing=north,mode=subtract,powered=true",
    "facing=east,mode=subtract,powered=true",
];

/// Nether portal axis variant keys.
pub(crate) const PORTAL_VARIANTS: [&str; 2] = ["axis=x", "axis=z"];

/// Tripwire hook variant keys indexed by
/// `(suspended << 4) | (powered << 3) | (attached << 2) | (meta & 3)` (`0=S, 1=W, 2=N, 3=E`).
pub(crate) const TRIPWIRE_HOOK_VARIANTS: [&str; 32] = [
    // suspended=false
    "attached=false,facing=south,powered=false,suspended=false",
    "attached=false,facing=west,powered=false,suspended=false",
    "attached=false,facing=north,powered=false,suspended=false",
    "attached=false,facing=east,powered=false,suspended=false",
    "attached=true,facing=south,powered=false,suspended=false",
    "attached=true,facing=west,powered=false,suspended=false",
    "attached=true,facing=north,powered=false,suspended=false",
    "attached=true,facing=east,powered=false,suspended=false",
    "attached=false,facing=south,powered=true,suspended=false",
    "attached=false,facing=west,powered=true,suspended=false",
    "attached=false,facing=north,powered=true,suspended=false",
    "attached=false,facing=east,powered=true,suspended=false",
    "attached=true,facing=south,powered=true,suspended=false",
    "attached=true,facing=west,powered=true,suspended=false",
    "attached=true,facing=north,powered=true,suspended=false",
    "attached=true,facing=east,powered=true,suspended=false",
    // suspended=true
    "attached=false,facing=south,powered=false,suspended=true",
    "attached=false,facing=west,powered=false,suspended=true",
    "attached=false,facing=north,powered=false,suspended=true",
    "attached=false,facing=east,powered=false,suspended=true",
    "attached=true,facing=south,powered=false,suspended=true",
    "attached=true,facing=west,powered=false,suspended=true",
    "attached=true,facing=north,powered=false,suspended=true",
    "attached=true,facing=east,powered=false,suspended=true",
    "attached=false,facing=south,powered=true,suspended=true",
    "attached=false,facing=west,powered=true,suspended=true",
    "attached=false,facing=north,powered=true,suspended=true",
    "attached=false,facing=east,powered=true,suspended=true",
    "attached=true,facing=south,powered=true,suspended=true",
    "attached=true,facing=west,powered=true,suspended=true",
    "attached=true,facing=north,powered=true,suspended=true",
    "attached=true,facing=east,powered=true,suspended=true",
];

/// Pumpkin & melon stem variant keys: ages `0..=7` upright (`0..8`) + attached N/E/S/W (`8..12`).
pub(crate) const STEM_VARIANTS: [&str; 12] = [
    "age=0,facing=up",
    "age=1,facing=up",
    "age=2,facing=up",
    "age=3,facing=up",
    "age=4,facing=up",
    "age=5,facing=up",
    "age=6,facing=up",
    "age=7,facing=up",
    "facing=north",
    "facing=east",
    "facing=south",
    "facing=west",
];

/// All 192 vanilla 1.8.9 `fire.json` variant keys indexed by
/// `(((alt as usize) * 2 + (flip as usize)) * 3 + (upper.min(2) as usize)) * 16 + (mask & 0x0F)`
/// where `mask` uses `N=1, S=2, W=4, E=8`.
pub(crate) const FIRE_VARIANTS: [&str; 192] = [
    // alt=false, flip=false, upper=0
    "alt=false,east=false,flip=false,north=false,south=false,upper=0,west=false",
    "alt=false,east=false,flip=false,north=true,south=false,upper=0,west=false",
    "alt=false,east=false,flip=false,north=false,south=true,upper=0,west=false",
    "alt=false,east=false,flip=false,north=true,south=true,upper=0,west=false",
    "alt=false,east=false,flip=false,north=false,south=false,upper=0,west=true",
    "alt=false,east=false,flip=false,north=true,south=false,upper=0,west=true",
    "alt=false,east=false,flip=false,north=false,south=true,upper=0,west=true",
    "alt=false,east=false,flip=false,north=true,south=true,upper=0,west=true",
    "alt=false,east=true,flip=false,north=false,south=false,upper=0,west=false",
    "alt=false,east=true,flip=false,north=true,south=false,upper=0,west=false",
    "alt=false,east=true,flip=false,north=false,south=true,upper=0,west=false",
    "alt=false,east=true,flip=false,north=true,south=true,upper=0,west=false",
    "alt=false,east=true,flip=false,north=false,south=false,upper=0,west=true",
    "alt=false,east=true,flip=false,north=true,south=false,upper=0,west=true",
    "alt=false,east=true,flip=false,north=false,south=true,upper=0,west=true",
    "alt=false,east=true,flip=false,north=true,south=true,upper=0,west=true",
    // alt=false, flip=false, upper=1
    "alt=false,east=false,flip=false,north=false,south=false,upper=1,west=false",
    "alt=false,east=false,flip=false,north=true,south=false,upper=1,west=false",
    "alt=false,east=false,flip=false,north=false,south=true,upper=1,west=false",
    "alt=false,east=false,flip=false,north=true,south=true,upper=1,west=false",
    "alt=false,east=false,flip=false,north=false,south=false,upper=1,west=true",
    "alt=false,east=false,flip=false,north=true,south=false,upper=1,west=true",
    "alt=false,east=false,flip=false,north=false,south=true,upper=1,west=true",
    "alt=false,east=false,flip=false,north=true,south=true,upper=1,west=true",
    "alt=false,east=true,flip=false,north=false,south=false,upper=1,west=false",
    "alt=false,east=true,flip=false,north=true,south=false,upper=1,west=false",
    "alt=false,east=true,flip=false,north=false,south=true,upper=1,west=false",
    "alt=false,east=true,flip=false,north=true,south=true,upper=1,west=false",
    "alt=false,east=true,flip=false,north=false,south=false,upper=1,west=true",
    "alt=false,east=true,flip=false,north=true,south=false,upper=1,west=true",
    "alt=false,east=true,flip=false,north=false,south=true,upper=1,west=true",
    "alt=false,east=true,flip=false,north=true,south=true,upper=1,west=true",
    // alt=false, flip=false, upper=2
    "alt=false,east=false,flip=false,north=false,south=false,upper=2,west=false",
    "alt=false,east=false,flip=false,north=true,south=false,upper=2,west=false",
    "alt=false,east=false,flip=false,north=false,south=true,upper=2,west=false",
    "alt=false,east=false,flip=false,north=true,south=true,upper=2,west=false",
    "alt=false,east=false,flip=false,north=false,south=false,upper=2,west=true",
    "alt=false,east=false,flip=false,north=true,south=false,upper=2,west=true",
    "alt=false,east=false,flip=false,north=false,south=true,upper=2,west=true",
    "alt=false,east=false,flip=false,north=true,south=true,upper=2,west=true",
    "alt=false,east=true,flip=false,north=false,south=false,upper=2,west=false",
    "alt=false,east=true,flip=false,north=true,south=false,upper=2,west=false",
    "alt=false,east=true,flip=false,north=false,south=true,upper=2,west=false",
    "alt=false,east=true,flip=false,north=true,south=true,upper=2,west=false",
    "alt=false,east=true,flip=false,north=false,south=false,upper=2,west=true",
    "alt=false,east=true,flip=false,north=true,south=false,upper=2,west=true",
    "alt=false,east=true,flip=false,north=false,south=true,upper=2,west=true",
    "alt=false,east=true,flip=false,north=true,south=true,upper=2,west=true",
    // alt=false, flip=true, upper=0
    "alt=false,east=false,flip=true,north=false,south=false,upper=0,west=false",
    "alt=false,east=false,flip=true,north=true,south=false,upper=0,west=false",
    "alt=false,east=false,flip=true,north=false,south=true,upper=0,west=false",
    "alt=false,east=false,flip=true,north=true,south=true,upper=0,west=false",
    "alt=false,east=false,flip=true,north=false,south=false,upper=0,west=true",
    "alt=false,east=false,flip=true,north=true,south=false,upper=0,west=true",
    "alt=false,east=false,flip=true,north=false,south=true,upper=0,west=true",
    "alt=false,east=false,flip=true,north=true,south=true,upper=0,west=true",
    "alt=false,east=true,flip=true,north=false,south=false,upper=0,west=false",
    "alt=false,east=true,flip=true,north=true,south=false,upper=0,west=false",
    "alt=false,east=true,flip=true,north=false,south=true,upper=0,west=false",
    "alt=false,east=true,flip=true,north=true,south=true,upper=0,west=false",
    "alt=false,east=true,flip=true,north=false,south=false,upper=0,west=true",
    "alt=false,east=true,flip=true,north=true,south=false,upper=0,west=true",
    "alt=false,east=true,flip=true,north=false,south=true,upper=0,west=true",
    "alt=false,east=true,flip=true,north=true,south=true,upper=0,west=true",
    // alt=false, flip=true, upper=1
    "alt=false,east=false,flip=true,north=false,south=false,upper=1,west=false",
    "alt=false,east=false,flip=true,north=true,south=false,upper=1,west=false",
    "alt=false,east=false,flip=true,north=false,south=true,upper=1,west=false",
    "alt=false,east=false,flip=true,north=true,south=true,upper=1,west=false",
    "alt=false,east=false,flip=true,north=false,south=false,upper=1,west=true",
    "alt=false,east=false,flip=true,north=true,south=false,upper=1,west=true",
    "alt=false,east=false,flip=true,north=false,south=true,upper=1,west=true",
    "alt=false,east=false,flip=true,north=true,south=true,upper=1,west=true",
    "alt=false,east=true,flip=true,north=false,south=false,upper=1,west=false",
    "alt=false,east=true,flip=true,north=true,south=false,upper=1,west=false",
    "alt=false,east=true,flip=true,north=false,south=true,upper=1,west=false",
    "alt=false,east=true,flip=true,north=true,south=true,upper=1,west=false",
    "alt=false,east=true,flip=true,north=false,south=false,upper=1,west=true",
    "alt=false,east=true,flip=true,north=true,south=false,upper=1,west=true",
    "alt=false,east=true,flip=true,north=false,south=true,upper=1,west=true",
    "alt=false,east=true,flip=true,north=true,south=true,upper=1,west=true",
    // alt=false, flip=true, upper=2
    "alt=false,east=false,flip=true,north=false,south=false,upper=2,west=false",
    "alt=false,east=false,flip=true,north=true,south=false,upper=2,west=false",
    "alt=false,east=false,flip=true,north=false,south=true,upper=2,west=false",
    "alt=false,east=false,flip=true,north=true,south=true,upper=2,west=false",
    "alt=false,east=false,flip=true,north=false,south=false,upper=2,west=true",
    "alt=false,east=false,flip=true,north=true,south=false,upper=2,west=true",
    "alt=false,east=false,flip=true,north=false,south=true,upper=2,west=true",
    "alt=false,east=false,flip=true,north=true,south=true,upper=2,west=true",
    "alt=false,east=true,flip=true,north=false,south=false,upper=2,west=false",
    "alt=false,east=true,flip=true,north=true,south=false,upper=2,west=false",
    "alt=false,east=true,flip=true,north=false,south=true,upper=2,west=false",
    "alt=false,east=true,flip=true,north=true,south=true,upper=2,west=false",
    "alt=false,east=true,flip=true,north=false,south=false,upper=2,west=true",
    "alt=false,east=true,flip=true,north=true,south=false,upper=2,west=true",
    "alt=false,east=true,flip=true,north=false,south=true,upper=2,west=true",
    "alt=false,east=true,flip=true,north=true,south=true,upper=2,west=true",
    // alt=true, flip=false, upper=0
    "alt=true,east=false,flip=false,north=false,south=false,upper=0,west=false",
    "alt=true,east=false,flip=false,north=true,south=false,upper=0,west=false",
    "alt=true,east=false,flip=false,north=false,south=true,upper=0,west=false",
    "alt=true,east=false,flip=false,north=true,south=true,upper=0,west=false",
    "alt=true,east=false,flip=false,north=false,south=false,upper=0,west=true",
    "alt=true,east=false,flip=false,north=true,south=false,upper=0,west=true",
    "alt=true,east=false,flip=false,north=false,south=true,upper=0,west=true",
    "alt=true,east=false,flip=false,north=true,south=true,upper=0,west=true",
    "alt=true,east=true,flip=false,north=false,south=false,upper=0,west=false",
    "alt=true,east=true,flip=false,north=true,south=false,upper=0,west=false",
    "alt=true,east=true,flip=false,north=false,south=true,upper=0,west=false",
    "alt=true,east=true,flip=false,north=true,south=true,upper=0,west=false",
    "alt=true,east=true,flip=false,north=false,south=false,upper=0,west=true",
    "alt=true,east=true,flip=false,north=true,south=false,upper=0,west=true",
    "alt=true,east=true,flip=false,north=false,south=true,upper=0,west=true",
    "alt=true,east=true,flip=false,north=true,south=true,upper=0,west=true",
    // alt=true, flip=false, upper=1
    "alt=true,east=false,flip=false,north=false,south=false,upper=1,west=false",
    "alt=true,east=false,flip=false,north=true,south=false,upper=1,west=false",
    "alt=true,east=false,flip=false,north=false,south=true,upper=1,west=false",
    "alt=true,east=false,flip=false,north=true,south=true,upper=1,west=false",
    "alt=true,east=false,flip=false,north=false,south=false,upper=1,west=true",
    "alt=true,east=false,flip=false,north=true,south=false,upper=1,west=true",
    "alt=true,east=false,flip=false,north=false,south=true,upper=1,west=true",
    "alt=true,east=false,flip=false,north=true,south=true,upper=1,west=true",
    "alt=true,east=true,flip=false,north=false,south=false,upper=1,west=false",
    "alt=true,east=true,flip=false,north=true,south=false,upper=1,west=false",
    "alt=true,east=true,flip=false,north=false,south=true,upper=1,west=false",
    "alt=true,east=true,flip=false,north=true,south=true,upper=1,west=false",
    "alt=true,east=true,flip=false,north=false,south=false,upper=1,west=true",
    "alt=true,east=true,flip=false,north=true,south=false,upper=1,west=true",
    "alt=true,east=true,flip=false,north=false,south=true,upper=1,west=true",
    "alt=true,east=true,flip=false,north=true,south=true,upper=1,west=true",
    // alt=true, flip=false, upper=2
    "alt=true,east=false,flip=false,north=false,south=false,upper=2,west=false",
    "alt=true,east=false,flip=false,north=true,south=false,upper=2,west=false",
    "alt=true,east=false,flip=false,north=false,south=true,upper=2,west=false",
    "alt=true,east=false,flip=false,north=true,south=true,upper=2,west=false",
    "alt=true,east=false,flip=false,north=false,south=false,upper=2,west=true",
    "alt=true,east=false,flip=false,north=true,south=false,upper=2,west=true",
    "alt=true,east=false,flip=false,north=false,south=true,upper=2,west=true",
    "alt=true,east=false,flip=false,north=true,south=true,upper=2,west=true",
    "alt=true,east=true,flip=false,north=false,south=false,upper=2,west=false",
    "alt=true,east=true,flip=false,north=true,south=false,upper=2,west=false",
    "alt=true,east=true,flip=false,north=false,south=true,upper=2,west=false",
    "alt=true,east=true,flip=false,north=true,south=true,upper=2,west=false",
    "alt=true,east=true,flip=false,north=false,south=false,upper=2,west=true",
    "alt=true,east=true,flip=false,north=true,south=false,upper=2,west=true",
    "alt=true,east=true,flip=false,north=false,south=true,upper=2,west=true",
    "alt=true,east=true,flip=false,north=true,south=true,upper=2,west=true",
    // alt=true, flip=true, upper=0
    "alt=true,east=false,flip=true,north=false,south=false,upper=0,west=false",
    "alt=true,east=false,flip=true,north=true,south=false,upper=0,west=false",
    "alt=true,east=false,flip=true,north=false,south=true,upper=0,west=false",
    "alt=true,east=false,flip=true,north=true,south=true,upper=0,west=false",
    "alt=true,east=false,flip=true,north=false,south=false,upper=0,west=true",
    "alt=true,east=false,flip=true,north=true,south=false,upper=0,west=true",
    "alt=true,east=false,flip=true,north=false,south=true,upper=0,west=true",
    "alt=true,east=false,flip=true,north=true,south=true,upper=0,west=true",
    "alt=true,east=true,flip=true,north=false,south=false,upper=0,west=false",
    "alt=true,east=true,flip=true,north=true,south=false,upper=0,west=false",
    "alt=true,east=true,flip=true,north=false,south=true,upper=0,west=false",
    "alt=true,east=true,flip=true,north=true,south=true,upper=0,west=false",
    "alt=true,east=true,flip=true,north=false,south=false,upper=0,west=true",
    "alt=true,east=true,flip=true,north=true,south=false,upper=0,west=true",
    "alt=true,east=true,flip=true,north=false,south=true,upper=0,west=true",
    "alt=true,east=true,flip=true,north=true,south=true,upper=0,west=true",
    // alt=true, flip=true, upper=1
    "alt=true,east=false,flip=true,north=false,south=false,upper=1,west=false",
    "alt=true,east=false,flip=true,north=true,south=false,upper=1,west=false",
    "alt=true,east=false,flip=true,north=false,south=true,upper=1,west=false",
    "alt=true,east=false,flip=true,north=true,south=true,upper=1,west=false",
    "alt=true,east=false,flip=true,north=false,south=false,upper=1,west=true",
    "alt=true,east=false,flip=true,north=true,south=false,upper=1,west=true",
    "alt=true,east=false,flip=true,north=false,south=true,upper=1,west=true",
    "alt=true,east=false,flip=true,north=true,south=true,upper=1,west=true",
    "alt=true,east=true,flip=true,north=false,south=false,upper=1,west=false",
    "alt=true,east=true,flip=true,north=true,south=false,upper=1,west=false",
    "alt=true,east=true,flip=true,north=false,south=true,upper=1,west=false",
    "alt=true,east=true,flip=true,north=true,south=true,upper=1,west=false",
    "alt=true,east=true,flip=true,north=false,south=false,upper=1,west=true",
    "alt=true,east=true,flip=true,north=true,south=false,upper=1,west=true",
    "alt=true,east=true,flip=true,north=false,south=true,upper=1,west=true",
    "alt=true,east=true,flip=true,north=true,south=true,upper=1,west=true",
    // alt=true, flip=true, upper=2
    "alt=true,east=false,flip=true,north=false,south=false,upper=2,west=false",
    "alt=true,east=false,flip=true,north=true,south=false,upper=2,west=false",
    "alt=true,east=false,flip=true,north=false,south=true,upper=2,west=false",
    "alt=true,east=false,flip=true,north=true,south=true,upper=2,west=false",
    "alt=true,east=false,flip=true,north=false,south=false,upper=2,west=true",
    "alt=true,east=false,flip=true,north=true,south=false,upper=2,west=true",
    "alt=true,east=false,flip=true,north=false,south=true,upper=2,west=true",
    "alt=true,east=false,flip=true,north=true,south=true,upper=2,west=true",
    "alt=true,east=true,flip=true,north=false,south=false,upper=2,west=false",
    "alt=true,east=true,flip=true,north=true,south=false,upper=2,west=false",
    "alt=true,east=true,flip=true,north=false,south=true,upper=2,west=false",
    "alt=true,east=true,flip=true,north=true,south=true,upper=2,west=false",
    "alt=true,east=true,flip=true,north=false,south=false,upper=2,west=true",
    "alt=true,east=true,flip=true,north=true,south=false,upper=2,west=true",
    "alt=true,east=true,flip=true,north=false,south=true,upper=2,west=true",
    "alt=true,east=true,flip=true,north=true,south=true,upper=2,west=true",
];

/// Tripwire variant keys indexed by `(attached << 5) | (suspended << 4) | (mask & 0x0F)` (`N=1, S=2, W=4, E=8`).
pub(crate) const TRIPWIRE_VARIANTS: [&str; 64] = [
    // attached=false, suspended=false
    "attached=false,east=false,north=false,south=false,suspended=false,west=false",
    "attached=false,east=false,north=true,south=false,suspended=false,west=false",
    "attached=false,east=false,north=false,south=true,suspended=false,west=false",
    "attached=false,east=false,north=true,south=true,suspended=false,west=false",
    "attached=false,east=false,north=false,south=false,suspended=false,west=true",
    "attached=false,east=false,north=true,south=false,suspended=false,west=true",
    "attached=false,east=false,north=false,south=true,suspended=false,west=true",
    "attached=false,east=false,north=true,south=true,suspended=false,west=true",
    "attached=false,east=true,north=false,south=false,suspended=false,west=false",
    "attached=false,east=true,north=true,south=false,suspended=false,west=false",
    "attached=false,east=true,north=false,south=true,suspended=false,west=false",
    "attached=false,east=true,north=true,south=true,suspended=false,west=false",
    "attached=false,east=true,north=false,south=false,suspended=false,west=true",
    "attached=false,east=true,north=true,south=false,suspended=false,west=true",
    "attached=false,east=true,north=false,south=true,suspended=false,west=true",
    "attached=false,east=true,north=true,south=true,suspended=false,west=true",
    // attached=false, suspended=true
    "attached=false,east=false,north=false,south=false,suspended=true,west=false",
    "attached=false,east=false,north=true,south=false,suspended=true,west=false",
    "attached=false,east=false,north=false,south=true,suspended=true,west=false",
    "attached=false,east=false,north=true,south=true,suspended=true,west=false",
    "attached=false,east=false,north=false,south=false,suspended=true,west=true",
    "attached=false,east=false,north=true,south=false,suspended=true,west=true",
    "attached=false,east=false,north=false,south=true,suspended=true,west=true",
    "attached=false,east=false,north=true,south=true,suspended=true,west=true",
    "attached=false,east=true,north=false,south=false,suspended=true,west=false",
    "attached=false,east=true,north=true,south=false,suspended=true,west=false",
    "attached=false,east=true,north=false,south=true,suspended=true,west=false",
    "attached=false,east=true,north=true,south=true,suspended=true,west=false",
    "attached=false,east=true,north=false,south=false,suspended=true,west=true",
    "attached=false,east=true,north=true,south=false,suspended=true,west=true",
    "attached=false,east=true,north=false,south=true,suspended=true,west=true",
    "attached=false,east=true,north=true,south=true,suspended=true,west=true",
    // attached=true, suspended=false
    "attached=true,east=false,north=false,south=false,suspended=false,west=false",
    "attached=true,east=false,north=true,south=false,suspended=false,west=false",
    "attached=true,east=false,north=false,south=true,suspended=false,west=false",
    "attached=true,east=false,north=true,south=true,suspended=false,west=false",
    "attached=true,east=false,north=false,south=false,suspended=false,west=true",
    "attached=true,east=false,north=true,south=false,suspended=false,west=true",
    "attached=true,east=false,north=false,south=true,suspended=false,west=true",
    "attached=true,east=false,north=true,south=true,suspended=false,west=true",
    "attached=true,east=true,north=false,south=false,suspended=false,west=false",
    "attached=true,east=true,north=true,south=false,suspended=false,west=false",
    "attached=true,east=true,north=false,south=true,suspended=false,west=false",
    "attached=true,east=true,north=true,south=true,suspended=false,west=false",
    "attached=true,east=true,north=false,south=false,suspended=false,west=true",
    "attached=true,east=true,north=true,south=false,suspended=false,west=true",
    "attached=true,east=true,north=false,south=true,suspended=false,west=true",
    "attached=true,east=true,north=true,south=true,suspended=false,west=true",
    // attached=true, suspended=true
    "attached=true,east=false,north=false,south=false,suspended=true,west=false",
    "attached=true,east=false,north=true,south=false,suspended=true,west=false",
    "attached=true,east=false,north=false,south=true,suspended=true,west=false",
    "attached=true,east=false,north=true,south=true,suspended=true,west=false",
    "attached=true,east=false,north=false,south=false,suspended=true,west=true",
    "attached=true,east=false,north=true,south=false,suspended=true,west=true",
    "attached=true,east=false,north=false,south=true,suspended=true,west=true",
    "attached=true,east=false,north=true,south=true,suspended=true,west=true",
    "attached=true,east=true,north=false,south=false,suspended=true,west=false",
    "attached=true,east=true,north=true,south=false,suspended=true,west=false",
    "attached=true,east=true,north=false,south=true,suspended=true,west=false",
    "attached=true,east=true,north=true,south=true,suspended=true,west=false",
    "attached=true,east=true,north=false,south=false,suspended=true,west=true",
    "attached=true,east=true,north=true,south=false,suspended=true,west=true",
    "attached=true,east=true,north=false,south=true,suspended=true,west=true",
    "attached=true,east=true,north=true,south=true,suspended=true,west=true",
];

/// All 22 vanilla 1.8.9 `flower_pot.json` content variants.
pub(crate) const FLOWER_POT_VARIANTS: [&str; 22] = [
    "contents=empty",
    "contents=rose",
    "contents=blue_orchid",
    "contents=allium",
    "contents=houstonia",
    "contents=red_tulip",
    "contents=orange_tulip",
    "contents=white_tulip",
    "contents=pink_tulip",
    "contents=oxeye_daisy",
    "contents=dandelion",
    "contents=oak_sapling",
    "contents=spruce_sapling",
    "contents=birch_sapling",
    "contents=jungle_sapling",
    "contents=acacia_sapling",
    "contents=dark_oak_sapling",
    "contents=mushroom_red",
    "contents=mushroom_brown",
    "contents=dead_bush",
    "contents=fern",
    "contents=cactus",
];

/// Nether wart growth stages (`0..=3`).
pub(crate) const NETHER_WART_AGES: [&str; 4] = ["age=0", "age=1", "age=2", "age=3"];

/// Map a Minecraft 1.8.9 16-bit block state (`(id << 4) | meta`) and 4-bit cardinal neighbor
/// mask (`N = 1, S = 2, W = 4, E = 8`) to its exact vanilla `(blockstate_file_name, variant_key)`
/// pair for non-trivial 1.8.9 block geometries.
///
/// Returns `None` for air, liquids, and standard full-cube blocks that are meshed directly
/// via fast face culling.
#[inline]
pub(crate) fn block_state_to_vanilla_key(
    state: u16,
    neighbors_solid: u8,
) -> Option<(&'static str, &'static str)> {
    block_state_to_vanilla_key_with_neighbors(state, neighbors_solid, 0, 0)
}

/// Neighbor-aware variant of [`block_state_to_vanilla_key`] that also accepts the vertically
/// adjacent block states `below_state` (`y - 1`) and `above_state` (`y + 1`).
///
/// Required by vanilla 1.8.9 two-block structures and ceiling vines:
/// - **Doors (`64, 71, 193..=197`)**: merges `facing`/`open` from the lower half with `hinge` from
///   the upper half.
/// - **Double Plants (`175`)**: upper half reads the plant species from the lower half.
/// - **Vines (`106`)**: sets `up=true` when the block above is an opaque solid cube.
pub fn block_state_to_vanilla_key_with_neighbors(
    state: u16,
    neighbors_solid: u8,
    below_state: u16,
    above_state: u16,
) -> Option<(&'static str, &'static str)> {
    let id = state >> 4;
    let meta = (state & 0xF) as u8;
    let mask = (neighbors_solid & 0x0F) as usize;

    match id {
        // 6: saplings (6 wood types x 2 stages; BlockPlanks.EnumType.byMetadata wraps >=6 to 0)
        6 => {
            let raw = (meta & 7) as usize;
            let bs = SAPLING_BLOCKSTATES[if raw < 6 { raw } else { 0 }];
            let var = if (meta & 8) != 0 {
                "stage=1"
            } else {
                "stage=0"
            };
            Some((bs, var))
        }

        // 26: bed (facing x head/foot; BlockBed.getStateFromMeta + BlockModelShapes ignores OCCUPIED)
        26 => {
            let is_head = usize::from((meta & 8) != 0);
            let dir = (meta & 3) as usize;
            Some(("bed", BED_VARIANTS[(is_head << 2) | dir]))
        }

        // 27, 28, 157: powered, detector, activator rails
        27 | 28 | 157 => {
            let bs = match id {
                27 => "golden_rail",
                28 => "detector_rail",
                _ => "activator_rail",
            };
            let raw = (meta & 7) as usize;
            let shape = if raw < 6 { raw } else { 0 };
            let powered = usize::from((meta & 8) != 0);
            Some((bs, POWERED_RAIL_VARIANTS[powered * 6 + shape]))
        }

        // 29, 33: sticky piston & piston (6 facings x retracted/extended)
        29 | 33 => {
            let bs = if id == 29 { "sticky_piston" } else { "piston" };
            let dir = match meta & 7 {
                0..=5 => (meta & 7) as usize,
                _ => 2, // default north
            };
            let extended = usize::from((meta & 8) != 0);
            Some((bs, PISTON_VARIANTS[extended * 6 + dir]))
        }

        // 30: cobweb
        30 => Some(("web", "normal")),

        // 31: tallgrass (BlockTallGrass.EnumType.byMetadata: 0=dead_bush, 1=tall_grass, 2=fern, >=3 -> 0)
        31 => {
            let bs = match meta {
                1 => "tall_grass",
                2 => "fern",
                _ => "dead_bush",
            };
            Some((bs, "normal"))
        }

        // 32: deadbush
        32 => Some(("dead_bush", "normal")),

        // 34: piston head (6 facings x normal/sticky)
        34 => {
            let dir = match meta & 7 {
                0..=5 => (meta & 7) as usize,
                _ => 2,
            };
            let sticky = usize::from((meta & 8) != 0);
            Some(("piston_head", PISTON_HEAD_VARIANTS[sticky * 6 + dir]))
        }

        // 37: yellow_flower (dandelion)
        37 => Some(("dandelion", "normal")),

        // 38: red_flower (9 variants)
        38 => {
            let bs = match meta {
                1 => "blue_orchid",
                2 => "allium",
                3 => "houstonia",
                4 => "red_tulip",
                5 => "orange_tulip",
                6 => "white_tulip",
                7 => "pink_tulip",
                8 => "oxeye_daisy",
                _ => "poppy",
            };
            Some((bs, "normal"))
        }

        // 39..=40: mushrooms
        39 => Some(("brown_mushroom", "normal")),
        40 => Some(("red_mushroom", "normal")),

        // 44: stone slabs (8 material types x bottom/top)
        44 => {
            let bs = ALL_SLAB_BLOCKSTATES[(meta & 7) as usize];
            let half = usize::from((meta & 8) != 0);
            Some((bs, SLAB_VARIANTS[half]))
        }

        // 50, 75, 76: torches & redstone torches (BlockTorch.getStateFromMeta switches on full meta)
        50 | 75 | 76 => {
            let bs = match id {
                50 => "torch",
                75 => "unlit_redstone_torch",
                _ => "redstone_torch",
            };
            let var = match meta {
                1 => "facing=east",
                2 => "facing=west",
                3 => "facing=south",
                4 => "facing=north",
                _ => "facing=up",
            };
            Some((bs, var))
        }

        // 51: fire (floor fire when below is solid/flammable; else side/ceiling fire)
        51 => {
            if is_solid_top_surface(below_state)
                || can_catch_fire(below_state)
                || (below_state == 0 && above_state == 0 && mask == 0)
            {
                Some(("fire", FIRE_VARIANTS[0]))
            } else {
                let upper = usize::from(can_catch_fire(above_state));
                Some(("fire", FIRE_VARIANTS[upper * 16 + mask]))
            }
        }

        // All 13 stairs
        53 | 67 | 108 | 109 | 114 | 128 | 134 | 135 | 136 | 156 | 163 | 164 | 180 => {
            let bs = match id {
                53 => "oak_stairs",
                67 => "stone_stairs",
                108 => "brick_stairs",
                109 => "stone_brick_stairs",
                114 => "nether_brick_stairs",
                128 => "sandstone_stairs",
                134 => "spruce_stairs",
                135 => "birch_stairs",
                136 => "jungle_stairs",
                156 => "quartz_stairs",
                163 => "acacia_stairs",
                164 => "dark_oak_stairs",
                _ => "red_sandstone_stairs",
            };
            Some((bs, STAIR_VARIANTS[(meta & 7) as usize]))
        }

        // 54, 130, 146: chests are built-in TileEntitySpecialRenderer blocks (`BlockModelShapes.java:150-152`)
        // and must return None here so world chests render exclusively via `TileEntityChestRenderer`.
        54 | 130 | 146 => None,

        // 55: redstone wire (flat NSEW connection mask; full climbing/descending in `_full`)
        55 => {
            let n = if (mask & (NEIGHBOR_NORTH as usize)) != 0 { RedstoneAttach::Side } else { RedstoneAttach::None };
            let s = if (mask & (NEIGHBOR_SOUTH as usize)) != 0 { RedstoneAttach::Side } else { RedstoneAttach::None };
            let w = if (mask & (NEIGHBOR_WEST as usize)) != 0 { RedstoneAttach::Side } else { RedstoneAttach::None };
            let e = if (mask & (NEIGHBOR_EAST as usize)) != 0 { RedstoneAttach::Side } else { RedstoneAttach::None };
            Some(("redstone_wire", redstone_wire_variant_key(e, n, s, w)))
        }

        // 59, 141, 142: wheat, carrots, potatoes
        59 => Some(("wheat", AGE_0_7[(meta & 7) as usize])),
        141 => Some(("carrots", AGE_0_7[(meta & 7) as usize])),
        142 => Some(("potatoes", AGE_0_7[(meta & 7) as usize])),

        // 60: farmland
        60 => Some(("farmland", MOISTURE_0_7[(meta & 7) as usize])),

        // 64, 71, 193..=197: all 7 doors (merges lower facing/open with upper hinge)
        64 | 71 | 193..=197 => {
            let bs = match id {
                64 => "wooden_door",
                71 => "iron_door",
                193 => "spruce_door",
                194 => "birch_door",
                195 => "jungle_door",
                196 => "acacia_door",
                _ => "dark_oak_door",
            };
            let upper = (meta & 8) != 0;
            let var = if upper {
                let hinge_right = (meta & 1) != 0;
                let (facing_meta, open) = if (below_state >> 4) == id && (below_state & 8) == 0 {
                    let bmeta = (below_state & 0xF) as u8;
                    (bmeta & 3, (bmeta & 4) != 0)
                } else {
                    (3, false) // BlockDoor default FACING = EnumFacing.NORTH (idx 3)
                };
                door_variant_key(facing_meta, open, true, hinge_right)
            } else {
                let facing_meta = meta & 3;
                let open = (meta & 4) != 0;
                let hinge_right = if (above_state >> 4) == id && (above_state & 8) != 0 {
                    (above_state & 1) != 0
                } else {
                    false
                };
                door_variant_key(facing_meta, open, false, hinge_right)
            };
            Some((bs, var))
        }

        // 65: ladder (BlockLadder.getStateFromMeta: EnumFacing.getFront(meta), Y -> NORTH)
        65 => {
            let var = match meta % 6 {
                3 => "facing=south",
                4 => "facing=west",
                5 => "facing=east",
                _ => "facing=north",
            };
            Some(("ladder", var))
        }

        // 66: regular rail (BlockRailBase.EnumRailDirection.byMetadata wraps >=10 to 0)
        66 => {
            let raw = meta as usize;
            let shape = if raw < RAIL_VARIANTS.len() { raw } else { 0 };
            Some(("rail", RAIL_VARIANTS[shape]))
        }

        // 69: lever
        69 => Some(("lever", LEVER_VARIANTS[(meta & 15) as usize])),

        // 70, 72: stone & wooden pressure plates (BlockPressurePlate: POWERED = (meta == 1))
        70 => Some((
            "stone_pressure_plate",
            if meta == 1 {
                "powered=true"
            } else {
                "powered=false"
            },
        )),
        72 => Some((
            "wooden_pressure_plate",
            if meta == 1 {
                "powered=true"
            } else {
                "powered=false"
            },
        )),

        // 77, 143: stone & wooden buttons
        77 | 143 => {
            let bs = if id == 77 {
                "stone_button"
            } else {
                "wooden_button"
            };
            let dir = match meta & 7 {
                0 => 0, // down
                1 => 1, // east
                2 => 2, // west
                3 => 3, // south
                4 => 4, // north
                _ => 5, // up
            };
            let powered = usize::from((meta & 8) != 0);
            Some((bs, BUTTON_VARIANTS[powered * 6 + dir]))
        }

        // 78: snow layer (1..=8)
        78 => Some(("snow_layer", SNOW_LAYERS[(meta & 7) as usize])),

        // 81: cactus
        81 => Some(("cactus", "normal")),

        // 83: sugar cane / reeds
        83 => Some(("reeds", "normal")),

        // 85, 113, 188..=192: all 7 fences
        85 | 113 | 188..=192 => {
            let bs = match id {
                85 => "fence",
                113 => "nether_brick_fence",
                188 => "spruce_fence",
                189 => "birch_fence",
                190 => "jungle_fence",
                191 => "dark_oak_fence",
                _ => "acacia_fence",
            };
            Some((bs, NSEW_VARIANTS[mask]))
        }

        // 90: nether portal (axis=x or axis=z)
        90 => {
            let var = if (meta & 3) == 2 {
                PORTAL_VARIANTS[1]
            } else {
                PORTAL_VARIANTS[0]
            };
            Some(("portal", var))
        }

        // 92: cake (BlockCake: BITES 0..=6)
        92 => {
            let raw = (meta & 7) as usize;
            let bites = if raw <= 6 { raw } else { 0 };
            Some(("cake", CAKE_BITES[bites]))
        }

        // 93, 94: unpowered & powered redstone repeaters (4 delays x 4 facings)
        93 | 94 => {
            let bs = if id == 93 {
                "unpowered_repeater"
            } else {
                "powered_repeater"
            };
            let dir = (meta & 3) as usize;
            let delay_idx = ((meta >> 2) & 3) as usize;
            Some((bs, REPEATER_VARIANTS[delay_idx * 4 + dir]))
        }

        // 96, 167: wooden & iron trapdoors
        96 | 167 => {
            let bs = if id == 96 {
                "trapdoor"
            } else {
                "iron_trapdoor"
            };
            Some((bs, TRAPDOOR_VARIANTS[(meta & 15) as usize]))
        }

        // 101: iron bars
        101 => Some(("iron_bars", NSEW_VARIANTS[mask])),

        // 102: glass pane
        102 => Some(("glass_pane", NSEW_VARIANTS[mask])),

        // 104, 105: pumpkin_stem & melon_stem (age 0..=7 upright; fruit bending in `_full`)
        104 => Some(("pumpkin_stem", STEM_VARIANTS[(meta & 7) as usize])),
        105 => Some(("melon_stem", STEM_VARIANTS[(meta & 7) as usize])),

        // 106: vines (BlockVine: meta bits 1=S, 2=W, 4=N, 8=E; UP = above.isBlockNormalCube())
        106 => {
            let up = usize::from(is_block_normal_cube(above_state));
            Some(("vine", VINE_VARIANTS[(up << 4) | (meta as usize & 0x0F)]))
        }

        // 107, 183..=187: all 6 fence gates
        107 | 183..=187 => {
            let bs = match id {
                107 => "fence_gate",
                183 => "spruce_fence_gate",
                184 => "birch_fence_gate",
                185 => "jungle_fence_gate",
                186 => "dark_oak_fence_gate",
                _ => "acacia_fence_gate",
            };
            Some((bs, FENCE_GATE_VARIANTS[(meta & 7) as usize]))
        }

        // 111: lily pad
        111 => Some(("waterlily", "normal")),

        // 115: nether wart (BlockNetherWart: AGE 0..=3)
        115 => Some(("nether_wart", NETHER_WART_AGES[(meta & 3) as usize])),

        // 116: enchanting table
        116 => Some(("enchanting_table", "normal")),

        // 117: brewing stand (BlockBrewingStand: bits 0,1,2 = has_bottle_0,1,2)
        117 => Some(("brewing_stand", BREWING_STAND_VARIANTS[(meta & 7) as usize])),

        // 118: cauldron (BlockCauldron: LEVEL 0..=3)
        118 => Some(("cauldron", CAULDRON_VARIANTS[(meta & 3) as usize])),

        // 120: end portal frame (BlockEndPortalFrame: facing = meta & 3, eye = (meta & 4) != 0)
        120 => Some((
            "end_portal_frame",
            END_PORTAL_FRAME_VARIANTS[(meta & 7) as usize],
        )),

        // 122: dragon egg
        122 => Some(("dragon_egg", "normal")),

        // 126: wooden slabs (BlockPlanks.EnumType.byMetadata wraps >=6 to 0)
        126 => {
            let raw = (meta & 7) as usize;
            let wood_idx = if raw < 6 { raw } else { 0 };
            let bs = ALL_SLAB_BLOCKSTATES[8 + wood_idx];
            let half = usize::from((meta & 8) != 0);
            Some((bs, SLAB_VARIANTS[half]))
        }

        // 127: cocoa (BlockCocoa: facing = meta & 3, age = (meta & 15) >> 2 in 0..=2)
        127 => {
            let dir = (meta & 3) as usize;
            let raw_age = ((meta >> 2) & 3) as usize;
            let age = if raw_age <= 2 { raw_age } else { 0 };
            Some(("cocoa", COCOA_VARIANTS[age * 4 + dir]))
        }

        // 131: tripwire hook (4 facings x attached x powered x suspended from block below)
        131 => {
            let dir = (meta & 3) as usize;
            let attached = usize::from((meta & 4) != 0);
            let powered = usize::from((meta & 8) != 0);
            let suspended = usize::from(!is_solid_top_surface(below_state));
            Some((
                "tripwire_hook",
                TRIPWIRE_HOOK_VARIANTS[(suspended << 4) | (powered << 3) | (attached << 2) | dir],
            ))
        }

        // 132: tripwire (attached x suspended x 16 NSEW)
        132 => {
            let suspended = usize::from((meta & 2) != 0);
            let attached = usize::from((meta & 4) != 0);
            Some((
                "tripwire",
                TRIPWIRE_VARIANTS[(attached << 5) | (suspended << 4) | mask],
            ))
        }

        // 138: beacon
        138 => Some(("beacon", "normal")),

        // 139: cobblestone wall & mossy cobblestone wall
        // Exact vanilla 1.8.9 `BlockWall.getActualState`: `UP = !world.isAirBlock(pos.up())`.
        // Note: `cobblestone_wall.json` already renders the center post for all non-straight masks
        // regardless of `up`, and only raises the post on straight N-S / E-W when `up=true`.
        139 => {
            let bs = if (meta & 1) != 0 {
                "mossy_cobblestone_wall"
            } else {
                "cobblestone_wall"
            };
            let up = usize::from(above_state != 0);
            Some((bs, WALL_VARIANTS[(up << 4) | mask]))
        }

        // 140: flower pot (legacy metadata contents; tile-entity NBT uses `flower_pot_variant_from_te`)
        140 => {
            let var = match meta {
                1 => "contents=rose",
                2 => "contents=dandelion",
                3 => "contents=oak_sapling",
                4 => "contents=spruce_sapling",
                5 => "contents=birch_sapling",
                6 => "contents=jungle_sapling",
                7 => "contents=mushroom_red",
                8 => "contents=mushroom_brown",
                9 => "contents=cactus",
                10 => "contents=dead_bush",
                11 => "contents=fern",
                12 => "contents=acacia_sapling",
                13 => "contents=dark_oak_sapling",
                _ => "contents=empty",
            };
            Some(("flower_pot", var))
        }

        // 145: anvil (BlockAnvil: facing = meta & 3, damage = (meta & 15) >> 2 in 0..=2)
        145 => {
            let dir = (meta & 3) as usize;
            let raw_dmg = ((meta >> 2) & 3) as usize;
            let dmg = if raw_dmg <= 2 { raw_dmg } else { 0 };
            Some(("anvil", ANVIL_VARIANTS[dmg * 4 + dir]))
        }

        // 147, 148: weighted pressure plates
        147 => Some(("light_weighted_pressure_plate", POWER_0_15[meta as usize])),
        148 => Some(("heavy_weighted_pressure_plate", POWER_0_15[meta as usize])),

        // 149, 150: unpowered & powered redstone comparators
        149 | 150 => {
            let bs = if id == 149 {
                "unpowered_comparator"
            } else {
                "powered_comparator"
            };
            // BlockRedstoneComparator.getStateFromMeta sets the model's
            // powered property from bit 8 even for legacy block ID 150.
            Some((bs, COMPARATOR_VARIANTS[meta as usize]))
        }

        // 151, 178: daylight detectors
        151 => Some(("daylight_detector", POWER_0_15[meta as usize])),
        178 => Some(("daylight_detector_inverted", POWER_0_15[meta as usize])),

        // 154: hopper
        154 => {
            let var = match meta & 7 {
                2 => "facing=north",
                3 => "facing=south",
                4 => "facing=west",
                5 => "facing=east",
                _ => "facing=down",
            };
            Some(("hopper", var))
        }

        // 160: stained glass panes (16 colors)
        160 => Some((
            STAINED_GLASS_PANE_BLOCKSTATES[meta as usize],
            NSEW_VARIANTS[mask],
        )),

        // 165: slime block (inner cube + translucent outer shell)
        165 => Some(("slime", "normal")),

        // 171: carpets (16 colors)
        171 => Some((CARPET_BLOCKSTATES[meta as usize], "normal")),

        // 175: double plants (BlockDoublePlant: upper reads species from lower; byMetadata wraps >=6 to 0)
        175 => {
            if (meta & 8) != 0 {
                let idx = if (below_state >> 4) == 175 && (below_state & 8) == 0 {
                    let raw = (below_state & 7) as usize;
                    if raw < 6 { raw } else { 0 }
                } else {
                    0 // BlockDoublePlant default VARIANT = SUNFLOWER
                };
                Some((DOUBLE_PLANT_BLOCKSTATES[idx], "half=upper"))
            } else {
                let raw = (meta & 7) as usize;
                let idx = if raw < 6 { raw } else { 0 };
                Some((DOUBLE_PLANT_BLOCKSTATES[idx], "half=lower"))
            }
        }

        // 182: red sandstone slab
        182 => {
            let half = usize::from((meta & 8) != 0);
            Some(("red_sandstone_slab", SLAB_VARIANTS[half]))
        }

        _ => None,
    }
}

/// Exact Minecraft 1.8.9 `BlockFlowerPot.getActualState` (`BlockFlowerPot.java:251-333`) mapping
/// from `TileEntityFlowerPot` (`Item` ID + `Data` metadata) to the `flower_pot.json` variant string.
#[inline]
pub const fn flower_pot_variant_from_te(item_id: u16, item_data: u16) -> &'static str {
    match item_id {
        // Blocks.sapling (6)
        6 => match item_data {
            0 => "contents=oak_sapling",
            1 => "contents=spruce_sapling",
            2 => "contents=birch_sapling",
            3 => "contents=jungle_sapling",
            4 => "contents=acacia_sapling",
            5 => "contents=dark_oak_sapling",
            _ => "contents=empty",
        },
        // Blocks.tallgrass (31)
        31 => match item_data {
            0 => "contents=dead_bush",
            2 => "contents=fern",
            _ => "contents=empty",
        },
        // Blocks.deadbush (32)
        32 => "contents=dead_bush",
        // Blocks.yellow_flower (37)
        37 => "contents=dandelion",
        // Blocks.red_flower (38)
        38 => match item_data {
            0 => "contents=rose",
            1 => "contents=blue_orchid",
            2 => "contents=allium",
            3 => "contents=houstonia",
            4 => "contents=red_tulip",
            5 => "contents=orange_tulip",
            6 => "contents=white_tulip",
            7 => "contents=pink_tulip",
            8 => "contents=oxeye_daisy",
            _ => "contents=empty",
        },
        // Blocks.brown_mushroom (39)
        39 => "contents=mushroom_brown",
        // Blocks.red_mushroom (40)
        40 => "contents=mushroom_red",
        // Blocks.cactus (81)
        81 => "contents=cactus",
        _ => "contents=empty",
    }
}

/// Full 3D neighbor-aware vanilla 1.8.9 blockstate mapper matching every `Block.getActualState` rule:
/// - Corner stairs (`inner_left`, `inner_right`, `outer_left`, `outer_right`)
/// - Split fence (`85, 188..=192` vs `113`), pane (`101, 102, 160`), and wall (`139`) connections
/// - Wall `up=true` when `!is_air(above)` or corner/end/post
/// - Fence gate `in_wall=true` when flanked by walls (`139`)
/// - Climbing (`up`) and descending (`side`) redstone wire (`55`)
/// - Repeater (`93, 94`) side locking (`locked=true`)
/// - Pumpkin/melon stem (`104, 105`) bending toward adjacent pumpkin (`86`) / melon (`103`)
/// - Fire (`51`) floor/side/ceiling states
/// - Tripwire hook (`131`) `suspended` check against `nb.below`
/// - Doors, double plants, and ceiling vines.
#[cfg(test)]
#[inline]
fn block_state_to_vanilla_key_full(
    state: u16,
    nb: &BlockNeighbors,
) -> Option<(&'static str, &'static str)> {
    block_state_to_vanilla_key_full_at(state, nb, 0, 0, 0)
}

/// World-coordinate variant of [`block_state_to_vanilla_key_full`] that also computes exact
/// vanilla `BlockFire.getActualState` `alt`/`flip`/`upper` parity from `(wx, wy, wz)`.
pub fn block_state_to_vanilla_key_full_at(
    state: u16,
    nb: &BlockNeighbors,
    wx: i32,
    wy: i32,
    wz: i32,
) -> Option<(&'static str, &'static str)> {
    let id = state >> 4;
    let meta = (state & 0xF) as u8;

    match id {
        // 51: fire (exact BlockFire.getActualState)
        51 => {
            if is_solid_top_surface(nb.below) || can_catch_fire(nb.below) {
                Some(("fire", FIRE_VARIANTS[0]))
            } else {
                let alt = ((wx.wrapping_add(wy).wrapping_add(wz)) & 1) == 1;
                let flip = (((wx / 2).wrapping_add(wy / 2).wrapping_add(wz / 2)) & 1) == 1;
                let upper = if can_catch_fire(nb.above) {
                    if alt { 1usize } else { 2usize }
                } else {
                    0usize
                };
                let mut mask = 0usize;
                if can_catch_fire(nb.north) {
                    mask |= NEIGHBOR_NORTH as usize;
                }
                if can_catch_fire(nb.south) {
                    mask |= NEIGHBOR_SOUTH as usize;
                }
                if can_catch_fire(nb.west) {
                    mask |= NEIGHBOR_WEST as usize;
                }
                if can_catch_fire(nb.east) {
                    mask |= NEIGHBOR_EAST as usize;
                }
                let idx = ((usize::from(alt) * 2 + usize::from(flip)) * 3 + upper) * 16 + mask;
                Some(("fire", FIRE_VARIANTS[idx]))
            }
        }

        // All 13 stairs with full corner shape detection
        53 | 67 | 108 | 109 | 114 | 128 | 134 | 135 | 136 | 156 | 163 | 164 | 180 => {
            let bs = match id {
                53 => "oak_stairs",
                67 => "stone_stairs",
                108 => "brick_stairs",
                109 => "stone_brick_stairs",
                114 => "nether_brick_stairs",
                128 => "sandstone_stairs",
                134 => "spruce_stairs",
                135 => "birch_stairs",
                136 => "jungle_stairs",
                156 => "quartz_stairs",
                163 => "acacia_stairs",
                164 => "dark_oak_stairs",
                _ => "red_sandstone_stairs",
            };
            let shape = stair_shape_from_neighbors(state, nb.north, nb.south, nb.west, nb.east);
            Some((bs, STAIR_VARIANTS[(shape as usize) * 8 + (meta & 7) as usize]))
        }

        // 55: redstone wire with climbing `up` and descending `side` connections
        55 => {
            let n = redstone_attach_position(nb.north, nb.above, nb.north_up, nb.north_down, Face::North);
            let s = redstone_attach_position(nb.south, nb.above, nb.south_up, nb.south_down, Face::South);
            let w = redstone_attach_position(nb.west, nb.above, nb.west_up, nb.west_down, Face::West);
            let e = redstone_attach_position(nb.east, nb.above, nb.east_up, nb.east_down, Face::East);
            Some(("redstone_wire", redstone_wire_variant_key(e, n, s, w)))
        }

        // 85, 188..=192: wooden fences (split predicate)
        85 | 188..=192 => {
            let mut mask = 0u8;
            if is_wood_fence_connectable(nb.north, Face::North) {
                mask |= NEIGHBOR_NORTH;
            }
            if is_wood_fence_connectable(nb.south, Face::South) {
                mask |= NEIGHBOR_SOUTH;
            }
            if is_wood_fence_connectable(nb.west, Face::West) {
                mask |= NEIGHBOR_WEST;
            }
            if is_wood_fence_connectable(nb.east, Face::East) {
                mask |= NEIGHBOR_EAST;
            }
            block_state_to_vanilla_key_with_neighbors(state, mask, nb.below, nb.above)
        }

        // 113: nether brick fence (split predicate)
        113 => {
            let mut mask = 0u8;
            if is_nether_brick_fence_connectable(nb.north, Face::North) {
                mask |= NEIGHBOR_NORTH;
            }
            if is_nether_brick_fence_connectable(nb.south, Face::South) {
                mask |= NEIGHBOR_SOUTH;
            }
            if is_nether_brick_fence_connectable(nb.west, Face::West) {
                mask |= NEIGHBOR_WEST;
            }
            if is_nether_brick_fence_connectable(nb.east, Face::East) {
                mask |= NEIGHBOR_EAST;
            }
            block_state_to_vanilla_key_with_neighbors(state, mask, nb.below, nb.above)
        }

        // 93, 94: repeaters with side-locking detection
        93 | 94 => {
            let bs = if id == 93 {
                "unpowered_repeater"
            } else {
                "powered_repeater"
            };
            let dir = (meta & 3) as usize;
            let delay_idx = ((meta >> 2) & 3) as usize;
            let locked = usize::from(is_repeater_locked(state, nb.north, nb.south, nb.west, nb.east));
            Some((bs, REPEATER_VARIANTS[(locked << 4) | (delay_idx * 4 + dir)]))
        }

        // 101, 102, 160: iron bars & glass panes (split predicate)
        101 | 102 | 160 => {
            let mut mask = 0u8;
            if is_pane_connectable(nb.north) {
                mask |= NEIGHBOR_NORTH;
            }
            if is_pane_connectable(nb.south) {
                mask |= NEIGHBOR_SOUTH;
            }
            if is_pane_connectable(nb.west) {
                mask |= NEIGHBOR_WEST;
            }
            if is_pane_connectable(nb.east) {
                mask |= NEIGHBOR_EAST;
            }
            block_state_to_vanilla_key_with_neighbors(state, mask, nb.below, nb.above)
        }

        // 104, 105: pumpkin & melon stems bending toward adjacent pumpkin (86) / melon (103)
        104 | 105 => {
            let (bs, fruit_id) = if id == 104 {
                ("pumpkin_stem", 86u16)
            } else {
                ("melon_stem", 103u16)
            };
            // Exact `BlockStem.getActualState` EnumFacing.Plane.HORIZONTAL iteration order: N, E, S, W.
            let var = if (nb.north >> 4) == fruit_id {
                STEM_VARIANTS[8]
            } else if (nb.east >> 4) == fruit_id {
                STEM_VARIANTS[9]
            } else if (nb.south >> 4) == fruit_id {
                STEM_VARIANTS[10]
            } else if (nb.west >> 4) == fruit_id {
                STEM_VARIANTS[11]
            } else {
                STEM_VARIANTS[(meta & 7) as usize]
            };
            Some((bs, var))
        }

        // 107, 183..=187: fence gates with `in_wall=true` when flanked by walls (139)
        107 | 183..=187 => {
            let bs = match id {
                107 => "fence_gate",
                183 => "spruce_fence_gate",
                184 => "birch_fence_gate",
                185 => "jungle_fence_gate",
                186 => "dark_oak_fence_gate",
                _ => "acacia_fence_gate",
            };
            let in_wall = usize::from(is_fence_gate_in_wall(
                state, nb.north, nb.south, nb.west, nb.east,
            ));
            Some((bs, FENCE_GATE_VARIANTS[(in_wall << 3) | ((meta & 7) as usize)]))
        }

        // 132: tripwire (exact BlockTripWire.isConnectedTo: hook facing opposite + wire matching suspended)
        132 => {
            let mut mask = 0u8;
            if is_tripwire_connected_to(state, nb.north, Face::North) {
                mask |= NEIGHBOR_NORTH;
            }
            if is_tripwire_connected_to(state, nb.south, Face::South) {
                mask |= NEIGHBOR_SOUTH;
            }
            if is_tripwire_connected_to(state, nb.west, Face::West) {
                mask |= NEIGHBOR_WEST;
            }
            if is_tripwire_connected_to(state, nb.east, Face::East) {
                mask |= NEIGHBOR_EAST;
            }
            block_state_to_vanilla_key_with_neighbors(state, mask, nb.below, nb.above)
        }

        // 139: cobblestone & mossy cobblestone walls (split predicate + `above != 0` post raise)
        139 => {
            let mut mask = 0u8;
            if is_wall_connectable(nb.north, Face::North) {
                mask |= NEIGHBOR_NORTH;
            }
            if is_wall_connectable(nb.south, Face::South) {
                mask |= NEIGHBOR_SOUTH;
            }
            if is_wall_connectable(nb.west, Face::West) {
                mask |= NEIGHBOR_WEST;
            }
            if is_wall_connectable(nb.east, Face::East) {
                mask |= NEIGHBOR_EAST;
            }
            block_state_to_vanilla_key_with_neighbors(state, mask, nb.below, nb.above)
        }

        _ => block_state_to_vanilla_key_with_neighbors(state, 0, nb.below, nb.above),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_13_stairs_with_exact_facing_and_half() {
        let stair_ids: [(u16, &str); 13] = [
            (53, "oak_stairs"),
            (67, "stone_stairs"),
            (108, "brick_stairs"),
            (109, "stone_brick_stairs"),
            (114, "nether_brick_stairs"),
            (128, "sandstone_stairs"),
            (134, "spruce_stairs"),
            (135, "birch_stairs"),
            (136, "jungle_stairs"),
            (156, "quartz_stairs"),
            (163, "acacia_stairs"),
            (164, "dark_oak_stairs"),
            (180, "red_sandstone_stairs"),
        ];

        for (id, expected_name) in stair_ids {
            assert_eq!(
                block_state_to_vanilla_key((id << 4) | 0, 0),
                Some((expected_name, "facing=east,half=bottom,shape=straight"))
            );
            assert_eq!(
                block_state_to_vanilla_key((id << 4) | 1, 0),
                Some((expected_name, "facing=west,half=bottom,shape=straight"))
            );
            assert_eq!(
                block_state_to_vanilla_key((id << 4) | 2, 0),
                Some((expected_name, "facing=south,half=bottom,shape=straight"))
            );
            assert_eq!(
                block_state_to_vanilla_key((id << 4) | 3, 0),
                Some((expected_name, "facing=north,half=bottom,shape=straight"))
            );
            assert_eq!(
                block_state_to_vanilla_key((id << 4) | 4, 0),
                Some((expected_name, "facing=east,half=top,shape=straight"))
            );
            assert_eq!(
                block_state_to_vanilla_key((id << 4) | 7, 0),
                Some((expected_name, "facing=north,half=top,shape=straight"))
            );
        }
    }

    #[test]
    fn maps_fences_with_cardinal_neighbor_mask() {
        let oak_fence = 85u16 << 4;
        assert_eq!(
            block_state_to_vanilla_key(oak_fence, 0),
            Some(("fence", "east=false,north=false,south=false,west=false"))
        );
        assert_eq!(
            block_state_to_vanilla_key(oak_fence, NEIGHBOR_NORTH | NEIGHBOR_EAST),
            Some(("fence", "east=true,north=true,south=false,west=false"))
        );
        assert_eq!(
            block_state_to_vanilla_key(
                oak_fence,
                NEIGHBOR_NORTH | NEIGHBOR_SOUTH | NEIGHBOR_WEST | NEIGHBOR_EAST
            ),
            Some(("fence", "east=true,north=true,south=true,west=true"))
        );
        assert_eq!(
            block_state_to_vanilla_key(113u16 << 4, NEIGHBOR_SOUTH | NEIGHBOR_WEST),
            Some((
                "nether_brick_fence",
                "east=false,north=false,south=true,west=true"
            ))
        );
    }

    #[test]
    fn maps_cobblestone_wall_up_post_flag() {
        let wall = 139u16 << 4;
        // Exact vanilla 1.8.9 BlockWall.getActualState: UP = !isAirBlock(pos.up()).
        assert_eq!(
            block_state_to_vanilla_key(wall, NEIGHBOR_NORTH | NEIGHBOR_SOUTH),
            Some((
                "cobblestone_wall",
                "east=false,north=true,south=true,up=false,west=false"
            ))
        );
        assert_eq!(
            block_state_to_vanilla_key(wall, NEIGHBOR_WEST | NEIGHBOR_EAST),
            Some((
                "cobblestone_wall",
                "east=true,north=false,south=false,up=false,west=true"
            ))
        );
        // With air above, up=false (cobblestone_wall.json itself picks post/corner models for non-straight masks).
        assert_eq!(
            block_state_to_vanilla_key(wall, NEIGHBOR_NORTH | NEIGHBOR_EAST),
            Some((
                "cobblestone_wall",
                "east=true,north=true,south=false,up=false,west=false"
            ))
        );
        // With any non-air block above, up=true.
        assert_eq!(
            block_state_to_vanilla_key_with_neighbors((139u16 << 4) | 1, 0, 0, (50 << 4) | 5),
            Some((
                "mossy_cobblestone_wall",
                "east=false,north=false,south=false,up=true,west=false"
            ))
        );
    }

    #[test]
    fn returns_none_for_air_and_full_cubes() {
        assert_eq!(block_state_to_vanilla_key(0, 0), None);
        assert_eq!(block_state_to_vanilla_key(1 << 4, 0), None); // stone
        assert_eq!(block_state_to_vanilla_key(2 << 4, 0), None); // grass
        assert_eq!(block_state_to_vanilla_key(4 << 4, 0), None); // cobblestone
    }

    #[test]
    fn corner_stairs_map_inner_and_outer_left_right_matching_vanilla() {
        let oak_east_bot = (53u16 << 4) | 0; // facing=east, half=bottom
        let oak_north_bot = (53u16 << 4) | 3; // facing=north, half=bottom
        let oak_south_bot = (53u16 << 4) | 2; // facing=south, half=bottom
        let oak_north_top = (53u16 << 4) | 7; // facing=north, half=top

        // East bottom stair with North bottom stair in front (east) -> outer_left.
        let nb_outer_l = BlockNeighbors { east: oak_north_bot, ..Default::default() };
        assert_eq!(
            block_state_to_vanilla_key_full(oak_east_bot, &nb_outer_l),
            Some(("oak_stairs", "facing=east,half=bottom,shape=outer_left"))
        );

        // East bottom stair with South bottom stair in front (east) -> outer_right.
        let nb_outer_r = BlockNeighbors { east: oak_south_bot, ..Default::default() };
        assert_eq!(
            block_state_to_vanilla_key_full(oak_east_bot, &nb_outer_r),
            Some(("oak_stairs", "facing=east,half=bottom,shape=outer_right"))
        );

        // East bottom stair with North bottom stair behind (west) -> inner_left.
        let nb_inner_l = BlockNeighbors { west: oak_north_bot, ..Default::default() };
        assert_eq!(
            block_state_to_vanilla_key_full(oak_east_bot, &nb_inner_l),
            Some(("oak_stairs", "facing=east,half=bottom,shape=inner_left"))
        );

        // East bottom stair with South bottom stair behind (west) -> inner_right.
        let nb_inner_r = BlockNeighbors { west: oak_south_bot, ..Default::default() };
        assert_eq!(
            block_state_to_vanilla_key_full(oak_east_bot, &nb_inner_r),
            Some(("oak_stairs", "facing=east,half=bottom,shape=inner_right"))
        );

        // Mismatched half (top vs bottom) does NOT form a corner.
        let nb_mismatch = BlockNeighbors { east: oak_north_top, ..Default::default() };
        assert_eq!(
            block_state_to_vanilla_key_full(oak_east_bot, &nb_mismatch),
            Some(("oak_stairs", "facing=east,half=bottom,shape=straight"))
        );
    }

    #[test]
    fn split_connection_predicates_and_wall_in_wall_gates_match_vanilla() {
        let oak_fence = 85u16 << 4;
        let nether_fence = 113u16 << 4;
        let glass = 20u16 << 4;
        let pane = 102u16 << 4;
        let bars = 101u16 << 4;
        let wall = 139u16 << 4;
        let stone = 1u16 << 4;
        let pumpkin = 86u16 << 4;
        let melon = 103u16 << 4;
        let gate_south = 107u16 << 4; // faces S -> spans E-W (aligns with W/E)
        let gate_west = (107u16 << 4) | 1; // faces W -> spans N-S (aligns with N/S)

        // Wooden fence connects to wooden fence, stone, ANY fence gate (vanilla 1.8.9 BlockFence.canConnectTo);
        // NOT nether fence/glass/pane/bars/wall/gourds.
        assert!(is_wood_fence_connectable(oak_fence, Face::East));
        assert!(is_wood_fence_connectable(stone, Face::East));
        assert!(is_wood_fence_connectable(gate_south, Face::East));
        assert!(is_wood_fence_connectable(gate_west, Face::East));
        assert!(!is_wood_fence_connectable(nether_fence, Face::East));
        assert!(!is_wood_fence_connectable(glass, Face::East));
        assert!(!is_wood_fence_connectable(pane, Face::East));
        assert!(!is_wood_fence_connectable(bars, Face::East));
        assert!(!is_wood_fence_connectable(wall, Face::East));
        assert!(!is_wood_fence_connectable(pumpkin, Face::East));
        assert!(!is_wood_fence_connectable(melon, Face::East));

        // Nether brick fence connects ONLY to nether brick fence, stone, ANY fence gate.
        assert!(is_nether_brick_fence_connectable(nether_fence, Face::North));
        assert!(is_nether_brick_fence_connectable(stone, Face::North));
        assert!(is_nether_brick_fence_connectable(gate_west, Face::North));
        assert!(is_nether_brick_fence_connectable(gate_south, Face::North));
        assert!(!is_nether_brick_fence_connectable(oak_fence, Face::North));

        // Panes/bars connect to glass/panes/bars/stone, NOT fences/gates/walls.
        assert!(is_pane_connectable(glass));
        assert!(is_pane_connectable(pane));
        assert!(is_pane_connectable(bars));
        assert!(is_pane_connectable(stone));
        assert!(!is_pane_connectable(oak_fence));
        assert!(!is_pane_connectable(gate_south));
        assert!(!is_pane_connectable(wall));

        // Wall raises central post (`up=true`) when non-air is above even on straight N-S.
        let straight_wall_with_torch = BlockNeighbors {
            north: wall,
            south: wall,
            above: (50u16 << 4) | 5,
            ..Default::default()
        };
        assert_eq!(
            block_state_to_vanilla_key_full(wall, &straight_wall_with_torch),
            Some((
                "cobblestone_wall",
                "east=false,north=true,south=true,up=true,west=false"
            ))
        );

        // Fence gate sets `in_wall=true` when flanked by cobblestone wall on its perpendicular sides.
        let gate_in_wall_nb = BlockNeighbors { west: wall, ..Default::default() };
        assert_eq!(
            block_state_to_vanilla_key_full(gate_south, &gate_in_wall_nb),
            Some(("fence_gate", "facing=south,in_wall=true,open=false"))
        );
        let gate_not_in_wall_nb = BlockNeighbors { north: wall, ..Default::default() };
        assert_eq!(
            block_state_to_vanilla_key_full(gate_south, &gate_not_in_wall_nb),
            Some(("fence_gate", "facing=south,in_wall=false,open=false"))
        );
    }

    #[test]
    fn comparator_model_uses_powered_property_for_both_ids() {
        let neighbors = BlockNeighbors::default();
        for (id, name) in [(149u16, "unpowered_comparator"), (150, "powered_comparator")] {
            for meta in 0..16 {
                let (model, variant) =
                    block_state_to_vanilla_key_full((id << 4) | meta, &neighbors).unwrap();
                assert_eq!(model, name);
                assert_eq!(variant.ends_with("powered=true"), meta & 8 != 0);
                assert_eq!(variant.contains("mode=subtract"), meta & 4 != 0);
            }
        }
    }

    #[test]
    fn stems_fire_redstone_wire_repeaters_and_tripwire_hook_full_states() {
        let stone = 1u16 << 4;
        let planks = 5u16 << 4;
        let wire = 55u16 << 4;

        // Pumpkin stem age 5 upright vs attached to East pumpkin (86).
        assert_eq!(
            block_state_to_vanilla_key_full((104 << 4) | 5, &BlockNeighbors::default()),
            Some(("pumpkin_stem", "age=5,facing=up"))
        );
        assert_eq!(
            block_state_to_vanilla_key_full(
                (104 << 4) | 7,
                &BlockNeighbors { east: 86 << 4, ..Default::default() }
            ),
            Some(("pumpkin_stem", "facing=east"))
        );
        // Melon stem attached to South melon (103).
        assert_eq!(
            block_state_to_vanilla_key_full(
                (105 << 4) | 7,
                &BlockNeighbors { south: 103 << 4, ..Default::default() }
            ),
            Some(("melon_stem", "facing=south"))
        );

        // Fire: floor fire on solid stone vs side/ceiling fire touching planks.
        assert_eq!(
            block_state_to_vanilla_key_full_at(
                51 << 4,
                &BlockNeighbors { below: stone, ..Default::default() },
                0, 64, 0
            ),
            Some((
                "fire",
                "alt=false,east=false,flip=false,north=false,south=false,upper=0,west=false"
            ))
        );
        assert_eq!(
            block_state_to_vanilla_key_full_at(
                51 << 4,
                &BlockNeighbors { north: planks, above: planks, ..Default::default() },
                1, 64, 0
            ),
            Some((
                "fire",
                "alt=true,east=false,flip=false,north=true,south=false,upper=1,west=false"
            ))
        );

        // Redstone wire climbing north (`up`) and descending south (`side`).
        let wire_nb = BlockNeighbors {
            north: stone,
            north_up: wire,
            south: 0,
            south_down: wire,
            above: 0,
            ..Default::default()
        };
        assert_eq!(
            block_state_to_vanilla_key_full(wire, &wire_nb),
            Some(("redstone_wire", "east=none,north=up,south=side,west=none"))
        );
        // Opaque block above blocks climbing `up`.
        let wire_blocked = BlockNeighbors { above: stone, ..wire_nb };
        assert_eq!(
            block_state_to_vanilla_key_full(wire, &wire_blocked),
            Some(("redstone_wire", "east=none,north=none,south=side,west=none"))
        );

        // Repeater facing South (0) locked by powered repeater on West facing West (1 -> outputs East).
        let rep_nb = BlockNeighbors { west: (94 << 4) | 1, ..Default::default() };
        assert_eq!(
            block_state_to_vanilla_key_full((93 << 4) | 0, &rep_nb),
            Some(("unpowered_repeater", "delay=1,facing=south,locked=true"))
        );
        // Unpowered repeater on West does NOT lock.
        let rep_unlocked = BlockNeighbors { west: (93 << 4) | 1, ..Default::default() };
        assert_eq!(
            block_state_to_vanilla_key_full((93 << 4) | 0, &rep_unlocked),
            Some(("unpowered_repeater", "delay=1,facing=south,locked=false"))
        );

        // Tripwire hook suspended when air below, grounded when stone below.
        assert_eq!(
            block_state_to_vanilla_key_with_neighbors((131 << 4) | 2, 0, 0, 0),
            Some((
                "tripwire_hook",
                "attached=false,facing=north,powered=false,suspended=true"
            ))
        );
        assert_eq!(
            block_state_to_vanilla_key_with_neighbors((131 << 4) | 2, 0, stone, 0),
            Some((
                "tripwire_hook",
                "attached=false,facing=north,powered=false,suspended=false"
            ))
        );
    }

    #[test]
    fn end_portal_frame_eye_and_facing_plus_tripwire_and_vine_189_parity() {
        // Exact BlockEndPortalFrame.getStateFromMeta: facing = meta & 3 (0=S,1=W,2=N,3=E), eye = (meta & 4) != 0.
        let expected_epf = [
            (0u16, "eye=false,facing=south"),
            (1, "eye=false,facing=west"),
            (2, "eye=false,facing=north"),
            (3, "eye=false,facing=east"),
            (4, "eye=true,facing=south"),
            (5, "eye=true,facing=west"),
            (6, "eye=true,facing=north"),
            (7, "eye=true,facing=east"),
        ];
        for (meta, expected_var) in expected_epf {
            assert_eq!(
                block_state_to_vanilla_key((120 << 4) | meta, 0),
                Some(("end_portal_frame", expected_var))
            );
            assert_eq!(
                block_state_to_vanilla_key_full((120 << 4) | meta, &BlockNeighbors::default()),
                Some(("end_portal_frame", expected_var))
            );
        }

        // Exact BlockTripWire.isConnectedTo:
        // Hook to the North must face South (meta 0) to connect; facing North (meta 2) must NOT connect.
        let wire_grounded = 132u16 << 4; // suspended=false
        let wire_suspended = (132u16 << 4) | 2; // suspended=true
        let hook_south = 131u16 << 4; // facing=south (0)
        let hook_north = (131u16 << 4) | 2; // facing=north (2)
        assert_eq!(
            block_state_to_vanilla_key_full(
                wire_grounded,
                &BlockNeighbors {
                    north: hook_south,
                    south: wire_grounded,
                    east: wire_suspended, // mismatched suspended -> no connect!
                    west: hook_north,     // wrong facing -> no connect!
                    ..Default::default()
                }
            ),
            Some((
                "tripwire",
                "attached=false,east=false,north=true,south=true,suspended=false,west=false"
            ))
        );

        // Exact BlockVine.getActualState: UP = above.isBlockNormalCube() -> true under oak leaves (18)!
        assert_eq!(
            block_state_to_vanilla_key_with_neighbors((106 << 4) | 1, 0, 0, 18 << 4),
            Some((
                "vine",
                "east=false,north=false,south=true,up=true,west=false"
            ))
        );

        // Exact World.doesBlockHaveSolidTopSurface (`World.java:1694-1708`):
        // Glowstone (89) and Sea Lantern (169) are non-opaque -> false;
        // Snow layer (78) is true ONLY for LAYERS==7 (`(meta & 7) == 6`).
        assert!(!is_solid_top_surface(89 << 4));
        assert!(!is_solid_top_surface(169 << 4));
        assert!(is_solid_top_surface((78 << 4) | 6));
        assert!(!is_solid_top_surface((78 << 4) | 7));
        assert!(is_solid_top_surface(154 << 4));

        // Exact BlockFlowerPot.getActualState (`BlockFlowerPot.java:251-333`):
        assert_eq!(flower_pot_variant_from_te(6, 0), "contents=oak_sapling");
        assert_eq!(flower_pot_variant_from_te(6, 5), "contents=dark_oak_sapling");
        assert_eq!(flower_pot_variant_from_te(31, 0), "contents=dead_bush");
        assert_eq!(flower_pot_variant_from_te(31, 2), "contents=fern");
        assert_eq!(flower_pot_variant_from_te(37, 0), "contents=dandelion");
        assert_eq!(flower_pot_variant_from_te(38, 0), "contents=rose");
        assert_eq!(flower_pot_variant_from_te(38, 8), "contents=oxeye_daisy");
        assert_eq!(flower_pot_variant_from_te(81, 0), "contents=cactus");
        assert_eq!(flower_pot_variant_from_te(0, 0), "contents=empty");
    }
}
