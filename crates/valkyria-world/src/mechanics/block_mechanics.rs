//! Rare vanilla Minecraft 1.8.9 block & entity mechanics:
//! Dragon Egg teleport, Fire table, Farmland hydration, Weighted pressure plates,
//! Tripwire hook circuits, Anvil fall damage/metadata, Flower Pots, Cake, Repeater
//! side-locking, and Name Tag Easter eggs (Dinnerbone, Grumm, jeb_).

use valkyria_core::BlockPos;

use super::{SplitMix64, horizontal_offset};
use crate::blocks;

// ============================================================================
// 3. Remaining Rare 1.8.9 Block & Entity Mechanics
// ============================================================================

/// Exact vanilla 1.8.9 `BlockDragonEgg.teleport` destination search.
///
/// Performs up to `1000` attempts picking offsets `dx, dz in -15..=15` (`rand(16) - rand(16)`)
/// and `dy in -7..=7` (`rand(8) - rand(8)`), returning the first air (`block_id == 0`) position
/// with `y in 1..255`.
pub fn compute_dragon_egg_teleport<FBlock>(
    pos: BlockPos,
    rng_seed: u64,
    mut get_block: FBlock,
) -> Option<BlockPos>
where
    FBlock: FnMut(BlockPos) -> u16,
{
    let mut rng = SplitMix64::new(rng_seed);
    for _ in 0..1000 {
        let dx = rng.next_i32(16) - rng.next_i32(16);
        let dy = rng.next_i32(8) - rng.next_i32(8);
        let dz = rng.next_i32(16) - rng.next_i32(16);
        let target = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if !(1..255).contains(&target.y) {
            continue;
        }
        if blocks::block_id(get_block(target)) == 0 {
            return Some(target);
        }
    }
    None
}

/// Exact vanilla 1.8.9 `BlockFire.init()` `(encouragement, flammability)` lookup table.
///
/// Returns `(0, 0)` for non-flammable blocks.
#[inline]
pub const fn fire_encouragement_and_flammability(block_id: u16) -> (u8, u8) {
    match block_id {
        // Planks, wooden slabs, wooden fences, wooden fence gates, oak/spruce/birch/jungle stairs
        5 | 53 | 85 | 107 | 125 | 126 | 134 | 135 | 136 | 183..=192 => (5, 20),
        // Logs (log, log2) & Coal Block
        17 | 162 | 173 => (5, 5),
        // Leaves (leaves, leaves2) & Wool
        18 | 35 | 161 => (30, 60),
        // Bookshelf
        47 => (30, 20),
        // TNT & Vines
        46 | 106 => (15, 100),
        // Tall grass, dead bush, flowers, double plants
        31 | 32 | 37 | 38 | 175 => (60, 100),
        // Hay bale & Carpet
        170 | 171 => (60, 20),
        _ => (0, 0),
    }
}

/// Exact vanilla 1.8.9 `BlockFarmland.hasWater` hydration check.
///
/// Returns `true` if any flowing or still water block (`8` or `9`) exists within
/// `dx in -4..=4`, `dz in -4..=4`, `dy in 0..=1` relative to `pos`.
pub fn is_farmland_hydrated<FBlock>(pos: BlockPos, mut get_block: FBlock) -> bool
where
    FBlock: FnMut(BlockPos) -> u16,
{
    for dy in 0..=1 {
        for dz in -4..=4 {
            for dx in -4..=4 {
                let id = blocks::block_id(get_block(BlockPos::new(
                    pos.x + dx,
                    pos.y + dy,
                    pos.z + dz,
                )));
                if id == 8 || id == 9 {
                    return true;
                }
            }
        }
    }
    false
}

/// Exact vanilla 1.8.9 `BlockPressurePlateWeighted.computeRedstoneStrength`.
///
/// - `147` (Light / Gold weighted pressure plate, max weight 15): `entity_count.min(15)`
/// - `148` (Heavy / Iron weighted pressure plate, max weight 150): `0` if `entity_count == 0`,
///   else `((entity_count.min(150) + 9) / 10).min(15)`
/// - Any other block ID returns `0`.
#[inline]
pub const fn weighted_pressure_plate_power(block_id: u16, entity_count: usize) -> u8 {
    if entity_count == 0 {
        return 0;
    }
    match block_id {
        147 => {
            if entity_count >= 15 {
                15
            } else {
                entity_count as u8
            }
        }
        148 => {
            let clamped = if entity_count >= 150 { 150 } else { entity_count };
            let power = (clamped + 9) / 10;
            if power >= 15 { 15 } else { power as u8 }
        }
        _ => 0,
    }
}

/// Vanilla 1.8.9 `BlockTripWireHook` circuit detection.
///
/// Walks up to `40` Tripwire (`132`) blocks along the hook's facing (`hook_meta & 3`:
/// `0=South, 1=West, 2=North, 3=East`) looking for an opposing `BlockTripWireHook` (`131`) whose
/// facing equals `(hook_meta + 2) & 3`. Returns `Some(wire_positions)` if a valid circuit of
/// `1..=40` unbroken tripwire blocks connects the two opposing hooks, or `None` otherwise.
pub fn detect_tripwire_circuit<FBlock>(
    hook_pos: BlockPos,
    hook_meta: u8,
    mut get_block: FBlock,
) -> Option<Vec<BlockPos>>
where
    FBlock: FnMut(BlockPos) -> u16,
{
    let facing = hook_meta & 3;
    let opposite = (facing + 2) & 3;
    let [dx, dz] = horizontal_offset(facing);
    // Vanilla BlockTripWireHook.java:109-136: every tripwire in the circuit must match
    // the hook's `SUSPENDED` state (`!World.doesBlockHaveSolidTopSurface(hook_pos.down())`).
    let hook_suspended = !crate::interactions::has_solid_top_surface(get_block(BlockPos::new(
        hook_pos.x,
        hook_pos.y - 1,
        hook_pos.z,
    )));
    let mut wires = Vec::new();

    // Up to 40 tripwire blocks (dist 1..=40) + opposing hook at dist <= 41 (matches vanilla < 42).
    for dist in 1..=41 {
        let block_pos = BlockPos::new(hook_pos.x + dx * dist, hook_pos.y, hook_pos.z + dz * dist);
        let state = get_block(block_pos);
        let id = blocks::block_id(state);
        if id == 131 {
            // Opposing tripwire hook found; must face opposite direction and span >= 1 tripwire.
            if (blocks::meta(state) & 3) == opposite && !wires.is_empty() {
                return Some(wires);
            }
            return None;
        }
        if id == 132 && dist <= 40 {
            let wire_suspended = (blocks::meta(state) & 2) != 0;
            if wire_suspended != hook_suspended {
                return None;
            }
            wires.push(block_pos);
        } else {
            return None;
        }
    }

    None
}

/// Exact vanilla 1.8.9 falling anvil damage (`EntityFallingBlock.fall`):
/// `((fall_blocks - 1.0).ceil() * 2.0).clamp(0.0, 40.0)`.
#[inline]
pub fn anvil_fall_damage(fall_blocks: f32) -> f32 {
    if fall_blocks.is_nan() {
        return 0.0;
    }
    ((fall_blocks - 1.0).ceil() * 2.0).clamp(0.0, 40.0)
}

/// Exact vanilla 1.8.9 `BlockAnvil` damage metadata transition (`meta = (damage << 2) | facing`).
///
/// Preserves the lower 2-bit horizontal facing while advancing the upper 2-bit damage level:
/// `0 -> 1 -> 2 -> None` (shatter).
#[inline]
pub const fn next_anvil_damage_meta(meta: u8) -> Option<u8> {
    let facing = meta & 0x03;
    let damage = (meta >> 2) & 0x03;
    if damage >= 2 {
        None
    } else {
        Some(facing | ((damage + 1) << 2))
    }
}

/// Maps all 21 non-empty vanilla 1.8.9 potted plants (all 22 `BlockFlowerPot.EnumFlowerType`
/// states including empty = `None` / `0`) from `(item_id, damage)` to exact `BlockFlowerPot`
/// legacy metadata (`1..=13`, matching `BlockFlowerPot.createNewTileEntity`) and extended
/// TileEntity variant IDs (`14..=21` for the 8 non-poppy `red_flower` variants):
///
/// - `1`: Poppy (`38:0`)
/// - `2`: Dandelion (`37:0`)
/// - `3`: Oak Sapling (`6:0`)
/// - `4`: Spruce Sapling (`6:1`)
/// - `5`: Birch Sapling (`6:2`)
/// - `6`: Jungle Sapling (`6:3`)
/// - `7`: Red Mushroom (`40:0`)
/// - `8`: Brown Mushroom (`39:0`)
/// - `9`: Cactus (`81:0`)
/// - `10`: Dead Bush (`32:0`)
/// - `11`: Fern (`31:2`)
/// - `12`: Acacia Sapling (`6:4`)
/// - `13`: Dark Oak Sapling (`6:5`)
/// - `14`: Blue Orchid (`38:1`)
/// - `15`: Allium (`38:2`)
/// - `16`: Azure Bluet / Houstonia (`38:3`)
/// - `17`: Red Tulip (`38:4`)
/// - `18`: Orange Tulip (`38:5`)
/// - `19`: White Tulip (`38:6`)
/// - `20`: Pink Tulip (`38:7`)
/// - `21`: Oxeye Daisy (`38:8`)
#[inline]
pub const fn flower_pot_meta_for_item(item_id: i16, damage: i16) -> Option<u8> {
    match (item_id, damage) {
        (38, 0) => Some(1),  // Poppy
        (37, 0) => Some(2),  // Dandelion
        (6, 0) => Some(3),   // Oak Sapling
        (6, 1) => Some(4),   // Spruce Sapling
        (6, 2) => Some(5),   // Birch Sapling
        (6, 3) => Some(6),   // Jungle Sapling
        (40, 0) => Some(7),  // Red Mushroom
        (39, 0) => Some(8),  // Brown Mushroom
        (81, 0) => Some(9),  // Cactus
        (32, 0) => Some(10), // Dead Bush
        (31, 2) => Some(11), // Fern
        (6, 4) => Some(12),  // Acacia Sapling
        (6, 5) => Some(13),  // Dark Oak Sapling
        (38, 1) => Some(14), // Blue Orchid
        (38, 2) => Some(15), // Allium
        (38, 3) => Some(16), // Azure Bluet (Houstonia)
        (38, 4) => Some(17), // Red Tulip
        (38, 5) => Some(18), // Orange Tulip
        (38, 6) => Some(19), // White Tulip
        (38, 7) => Some(20), // Pink Tulip
        (38, 8) => Some(21), // Oxeye Daisy
        _ => None,
    }
}

/// Exact vanilla 1.8.9 `BlockCake.eatCake` bite metadata progression.
///
/// `0..=5 -> Some(current_meta + 1)`, `>= 6 -> None` (cake completely consumed -> air).
#[inline]
pub const fn cake_eat_next_meta(current_meta: u8) -> Option<u8> {
    if current_meta < 6 {
        Some(current_meta + 1)
    } else {
        None
    }
}

/// Exact vanilla 1.8.9 `BlockRedstoneRepeater.isLocked`.
///
/// Checks both perpendicular sides of the repeater at `pos` (`facing = meta & 3`, where
/// `0=South, 1=West, 2=North, 3=East` points toward the repeater's input) for an adjacent
/// powered repeater (`94`) or powered comparator (`150`) outputting directly into `pos`.
pub fn is_repeater_locked<FBlock>(pos: BlockPos, meta: u8, mut get_block: FBlock) -> bool
where
    FBlock: FnMut(BlockPos) -> u16,
{
    let facing = meta & 3;
    // Perpendicular horizontal directions: rotateY = (facing + 1) & 3, rotateYCCW = (facing + 3) & 3.
    let sides = [(facing + 1) & 3, (facing + 3) & 3];
    for side in sides {
        let [dx, dz] = horizontal_offset(side);
        let adj_state = get_block(BlockPos::new(pos.x + dx, pos.y, pos.z + dz));
        let adj_id = blocks::block_id(adj_state);
        // Powered repeater (94) or powered comparator (150, or 149 with powered bit 8 set)
        // facing with input on `side` (i.e. outputting toward `opposite(side)` directly into `pos`).
        if (adj_id == 94 || adj_id == 150 || (adj_id == 149 && (blocks::meta(adj_state) & 8) != 0))
            && (blocks::meta(adj_state) & 3) == side
        {
            return true;
        }
    }
    false
}

/// Vanilla 1.8.9 name tag upside-down rendering Easter egg (`RendererLivingEntity`).
#[inline]
pub fn is_name_tag_upside_down(name: &str) -> bool {
    name == "Dinnerbone" || name == "Grumm"
}

/// Vanilla 1.8.9 name tag rainbow wool sheep Easter egg (`LayerSheepWool`).
#[inline]
pub fn is_name_tag_rainbow_sheep(name: &str) -> bool {
    name == "jeb_"
}
