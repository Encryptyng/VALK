use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use valkyria_core::BlockPos;
use valkyria_nbt::ItemStack;
use valkyria_world::wave6_mechanics::is_repeater_locked;

use super::pistons::clear_moving_piston_at;
use crate::*;
/// Vanilla 1.8.9 strong power emitted from `src_pos` INTO `dst_pos` (`World.getStrongPower`).
/// When `exclude_wire` is `true`, Redstone Wire (`55`) does not contribute strong power (so wire cannot conduct through a solid block to another wire).
pub(crate) fn block_strong_power_toward_in_dim(
    dimension: i32,
    src_pos: BlockPos,
    dst_pos: BlockPos,
    exclude_wire: bool,
    world: &mut ServerWorld,
) -> u8 {
    let block_state = world.get_block_in_dim(dimension, src_pos);
    let block_id = block_state >> 4;
    let meta = block_state & 0x0F;
    match block_id {
        // Powered Repeater (94): strong power 15 into block directly in front
        94 => {
            let (fx, fz) = horiz_offset(((meta + 2) & 3) as u8);
            if src_pos.x + fx == dst_pos.x && src_pos.y == dst_pos.y && src_pos.z + fz == dst_pos.z
            {
                15
            } else {
                0
            }
        }
        // Diodes expose the same gated signal for weak and strong power.
        149 | 150 => block_emitted_power_toward_in_dim(dimension, src_pos, dst_pos, world),
        // Active Lever (69): strong power 15 into its attached support block
        69 if (meta & 8) != 0 => {
            let attached = match meta & 7 {
                0 | 7 => BlockPos::new(src_pos.x, src_pos.y + 1, src_pos.z),
                1 => BlockPos::new(src_pos.x - 1, src_pos.y, src_pos.z),
                2 => BlockPos::new(src_pos.x + 1, src_pos.y, src_pos.z),
                3 => BlockPos::new(src_pos.x, src_pos.y, src_pos.z - 1),
                4 => BlockPos::new(src_pos.x, src_pos.y, src_pos.z + 1),
                _ => BlockPos::new(src_pos.x, src_pos.y - 1, src_pos.z),
            };
            if attached == dst_pos { 15 } else { 0 }
        }
        // Pressed Buttons (77, 143): strong power 15 into attached block
        77 | 143 if (meta & 8) != 0 => {
            let attached = match meta & 7 {
                0 => BlockPos::new(src_pos.x, src_pos.y + 1, src_pos.z),
                1 => BlockPos::new(src_pos.x - 1, src_pos.y, src_pos.z),
                2 => BlockPos::new(src_pos.x + 1, src_pos.y, src_pos.z),
                3 => BlockPos::new(src_pos.x, src_pos.y, src_pos.z - 1),
                4 => BlockPos::new(src_pos.x, src_pos.y, src_pos.z + 1),
                _ => BlockPos::new(src_pos.x, src_pos.y - 1, src_pos.z),
            };
            if attached == dst_pos { 15 } else { 0 }
        }
        // Trapped Chest (146): strong power downward into block directly below (`BlockChest.java:398-400`)
        146 => {
            if src_pos.x == dst_pos.x && src_pos.y - 1 == dst_pos.y && src_pos.z == dst_pos.z {
                world
                    .chest_viewers
                    .get(&(dimension as i8, src_pos))
                    .copied()
                    .unwrap_or(0)
                    .min(15)
            } else {
                0
            }
        }
        // Pressure Plates (70, 72, 147, 148) & Detector Rail (28): strong power into block below
        28 | 70 | 72 | 147 | 148 => {
            if src_pos.x == dst_pos.x && src_pos.y - 1 == dst_pos.y && src_pos.z == dst_pos.z {
                block_emitted_redstone_power(block_state)
            } else {
                0
            }
        }
        // Powered Tripwire Hook (131): strong power 15 into attached wall block
        131 if (meta & 8) != 0 => {
            let attached = match meta & 3 {
                0 => BlockPos::new(src_pos.x, src_pos.y, src_pos.z - 1),
                1 => BlockPos::new(src_pos.x + 1, src_pos.y, src_pos.z),
                2 => BlockPos::new(src_pos.x, src_pos.y, src_pos.z + 1),
                _ => BlockPos::new(src_pos.x - 1, src_pos.y, src_pos.z),
            };
            if attached == dst_pos { 15 } else { 0 }
        }
        // Lit Redstone Torch (76): strong power 15 ONLY into block directly ABOVE (`BlockRedstoneTorch.java:152`)!
        76 => {
            if src_pos.x == dst_pos.x && src_pos.y + 1 == dst_pos.y && src_pos.z == dst_pos.z {
                15
            } else {
                0
            }
        }
        // Redstone Wire (55): directional strong/weak power matching `BlockRedstoneWire.java:342-399`
        // (excluded during wire propagation!).
        55 if !exclude_wire => {
            let pwr = (meta & 0x0F) as u8;
            if pwr > 0 && redstone_wire_powers_toward_in_dim(dimension, src_pos, dst_pos, world) {
                pwr
            } else {
                0
            }
        }
        _ => 0,
    }
}

/// Vanilla 1.8.9 `BlockRedstoneWire.canConnectTo` (`BlockRedstoneWire.java:379-399`).
#[inline]
fn redstone_wire_can_connect_to(state: u16, side: Option<(i32, i32)>) -> bool {
    let block_id = state >> 4;
    if block_id == 55 {
        return true;
    }
    let Some((dx, dz)) = side else {
        return false;
    };
    if block_id == 93 || block_id == 94 {
        let (fx, fz) = horiz_offset((state & 3) as u8);
        return (dx == fx && dz == fz) || (dx == -fx && dz == -fz);
    }
    matches!(
        block_id,
        28 | 69 | 70 | 72 | 75 | 76 | 77 | 131 | 143 | 146 | 147 | 148 | 149 | 150 | 151 | 152 | 178
    )
}

/// Vanilla 1.8.9 `BlockRedstoneWire.func_176339_d` (`BlockRedstoneWire.java:364-374`):
/// returns `true` if Redstone Wire at `pos` connects visually/logically toward horizontal `(dx, dz)`.
fn redstone_wire_connects_dir_in_dim(
    dimension: i32,
    pos: BlockPos,
    dx: i32,
    dz: i32,
    world: &mut ServerWorld,
) -> bool {
    let adj = BlockPos::new(pos.x + dx, pos.y, pos.z + dz);
    let adj_st = world.get_block_in_dim(dimension, adj);
    if redstone_wire_can_connect_to(adj_st, Some((dx, dz))) {
        return true;
    }
    let adj_solid = is_solid_support_block(adj_st);
    let above_solid = pos.y + 1 < 256
        && is_solid_support_block(world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y + 1, pos.z)));
    if !above_solid
        && adj_solid
        && adj.y + 1 < 256
        && (world.get_block_in_dim(dimension, BlockPos::new(adj.x, adj.y + 1, adj.z)) >> 4) == 55
    {
        return true;
    }
    !adj_solid
        && adj.y > 0
        && (world.get_block_in_dim(dimension, BlockPos::new(adj.x, adj.y - 1, adj.z)) >> 4) == 55
}

/// A wire always powers its support and an isolated dot emits in all four
/// horizontal directions. Otherwise Java queries the face from the receiver
/// back toward the wire. That face must be connected and have no side arms.
pub(crate) fn redstone_wire_powers_toward_in_dim(
    dimension: i32,
    src_pos: BlockPos,
    dst_pos: BlockPos,
    world: &mut ServerWorld,
) -> bool {
    let dx = dst_pos.x - src_pos.x;
    let dy = dst_pos.y - src_pos.y;
    let dz = dst_pos.z - src_pos.z;
    if dy == -1 && dx == 0 && dz == 0 {
        return true;
    }
    if dy != 0 || dx.abs() + dz.abs() != 1 {
        return false;
    }
    if redstone_wire_connects_dir_in_dim(dimension, src_pos, -dz, dx, world)
        || redstone_wire_connects_dir_in_dim(dimension, src_pos, dz, -dx, world)
    {
        return false;
    }
    redstone_wire_connects_dir_in_dim(dimension, src_pos, -dx, -dz, world)
        || !redstone_wire_connects_dir_in_dim(dimension, src_pos, dx, dz, world)
}

/// Vanilla 1.8.9 `World.getStrongPower(BlockPos)` (`World.java:2067-2096`).
pub(crate) fn get_strong_power_in_dim(
    dimension: i32,
    pos: BlockPos,
    exclude_wire: bool,
    world: &mut ServerWorld,
) -> u8 {
    let mut max_p = 0u8;
    for (dx, dy, dz) in [
        (0, -1, 0),
        (0, 1, 0),
        (0, 0, -1),
        (0, 0, 1),
        (-1, 0, 0),
        (1, 0, 0),
    ] {
        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if !(0..256).contains(&neighbor_pos.y) {
            continue;
        }
        max_p = max_p.max(block_strong_power_toward_in_dim(
            dimension,
            neighbor_pos,
            pos,
            exclude_wire,
            world,
        ));
        if max_p >= 15 {
            return 15;
        }
    }
    max_p
}

/// Vanilla 1.8.9 `World.getRedstonePower(BlockPos, EnumFacing)` (`World.java:2102-2106`):
/// if `src_pos` is a normal solid cube, conducts its strong power weakly to `dst_pos`;
/// otherwise returns `src_pos`'s direct emitted power toward `dst_pos`!
pub(crate) fn get_redstone_power_in_dim(
    dimension: i32,
    src_pos: BlockPos,
    dst_pos: BlockPos,
    exclude_wire: bool,
    world: &mut ServerWorld,
) -> u8 {
    if !(0..256).contains(&src_pos.y) {
        return 0;
    }
    let block_state = world.get_block_in_dim(dimension, src_pos);
    let block_id = block_state >> 4;
    if is_solid_support_block(block_state) {
        return get_strong_power_in_dim(dimension, src_pos, exclude_wire, world);
    }
    if block_id == 55 {
        // Exact vanilla `BlockRedstoneWire.getWeakPower` (`BlockRedstoneWire.java:342-361`):
        // directional side-powering + block below only (never above, never perpendicular to a line).
        let pwr = (block_state & 0x0F) as u8;
        return if exclude_wire
            || pwr == 0
            || !redstone_wire_powers_toward_in_dim(dimension, src_pos, dst_pos, world)
        {
            0
        } else {
            pwr
        };
    }
    block_emitted_power_toward_in_dim(dimension, src_pos, dst_pos, world)
}

/// Check if a block position receives redstone power (> 0) from any of its 6 neighbors in `dim` (`World.isBlockPowered`).
pub(crate) fn block_is_powered_in_dim(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> bool {
    for (dx, dy, dz) in [
        (1, 0, 0),
        (-1, 0, 0),
        (0, 1, 0),
        (0, -1, 0),
        (0, 0, 1),
        (0, 0, -1),
    ] {
        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if get_redstone_power_in_dim(dimension, neighbor_pos, pos, false, world) > 0 {
            return true;
        }
    }
    false
}

/// Evaluate a Redstone Torch (`75` unlit / `76` lit) at `tpos` in `dim`:
/// - Uses vanilla `BlockRedstoneTorch.shouldBeOff` -> `world.isSidePowered(attached, dir)`
///   (`get_redstone_power_in_dim(dim, attached, tpos, false, world) > 0`), eliminating double-solid-block conduction!
/// - Stores burnout toggle history per-world on `world.redstone_torch_burnout` (cleared on break/replace),
///   WITHOUT a hard 160-tick lockout (`BlockRedstoneTorch.java:21-43, 89-123`: `< 8` toggles in last 60 ticks,
///   scheduling a 160-tick fallback recovery check if nothing else updates it).
/// Returns `true` if the block state at `tpos` changed.
pub(crate) fn evaluate_redstone_torch_in_dim(
    dimension: i32,
    target_pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    let block_state = world.get_block_in_dim(dimension, target_pos);
    let block_id = block_state >> 4;
    let meta = block_state & 0x0F;
    if block_id != 75 && block_id != 76 {
        return false;
    }
    let attached = redstone_torch_attached_pos(target_pos, meta);
    let attached_powered = (0..256).contains(&attached.y)
        && get_redstone_power_in_dim(dimension, attached, target_pos, false, world) > 0;
    let desired_block_id = if attached_powered { 75u16 } else { 76u16 };
    let world_age = world.world_age;

    // Prune global map periodically so it stays bounded.
    if world.redstone_torch_burnout.len() > 256 {
        world.redstone_torch_burnout.retain(|_, q| {
            q.back().is_some_and(|&last| last <= world_age && world_age - last <= 60)
        });
    }

    let key = (dimension, target_pos);
    let (outcome_bid, emit_burnout_fx) = {
        let toggles = world.redstone_torch_burnout.entry(key).or_default();
        while let Some(&front) = toggles.front() {
            if world_age - front > 60 {
                toggles.pop_front();
            } else {
                break;
            }
        }
        if desired_block_id == block_id {
            return false;
        }
        // Vanilla `BlockRedstoneTorch.java:97-122`:
        // Turning OFF (`76 -> 75`) always succeeds and pushes a toggle; if `>= 8` toggles in last 60 ticks,
        // emit fizz + 5 smoke particles and schedule a 160-tick fallback recovery update.
        // Turning ON (`75 -> 76`) succeeds immediately whenever `< 8` toggles remain in the 60-tick window!
        if block_id == 76 && desired_block_id == 75 {
            toggles.push_back(world_age);
            let burned = toggles.len() >= 8;
            (75u16, burned)
        } else if toggles.len() >= 8 {
            return false;
        } else {
            (desired_block_id, false)
        }
    };

    let new_state = (outcome_bid << 4) | meta;
    let changed = block_state != new_state;
    if changed {
        world.set_block_in_dim(dimension, target_pos, new_state);
        broadcast_dim(players, dimension, &pkt_block_change(target_pos, new_state));
    }
    if emit_burnout_fx {
        // Vanilla `BlockRedstoneTorch.java`: `random.fizz` sound + 5 `SMOKE_NORMAL` (id=11) particles.
        let pitch = (2.6 + (world.rng.next_double() - world.rng.next_double()) * 0.8) as f32;
        broadcast_sound_near(
            players,
            dimension,
            "random.fizz",
            f64::from(target_pos.x) + 0.5,
            f64::from(target_pos.y) + 0.5,
            f64::from(target_pos.z) + 0.5,
            0.5,
            pitch,
        );
        for _ in 0..5 {
            let px = f64::from(target_pos.x) + world.rng.next_double() * 0.6 + 0.2;
            let py = f64::from(target_pos.y) + world.rng.next_double() * 0.6 + 0.2;
            let pz = f64::from(target_pos.z) + world.rng.next_double() * 0.6 + 0.2;
            broadcast_dim(
                players,
                dimension,
                &pkt_particles(
                    11, // SMOKE_NORMAL
                    false,
                    px as f32,
                    py as f32,
                    pz as f32,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    1,
                    &[],
                ),
            );
        }
        // Schedule 160-tick fallback recovery update (`BlockRedstoneTorch.java:105`).
        let recovery_tick = world_age + 160;
        let already_scheduled = world
            .scheduled_updates
            .iter()
            .any(|u| u.dimension == dimension && u.pos == target_pos && matches!(u.expected_block_id, 75 | 76));
        if !already_scheduled {
            world.scheduled_updates.push(ScheduledBlockUpdate {
                due_tick: recovery_tick,
                priority: 0,
                dimension: dimension,
                pos: target_pos,
                expected_block_id: 75,
                new_state: new_state,
                click_sound: false,
            });
        }
    }
    changed
}

/// Vanilla 1.8.9 `BlockPistonBase.shouldBeExtended`: skips the piston's own front face (`facing`)
/// to prevent front-face self-powering, and includes vanilla quasi-connectivity above (`pos.up()`).
pub(crate) fn piston_should_be_extended_in_dim(
    dimension: i32,
    pos: BlockPos,
    facing: u16,
    world: &mut ServerWorld,
) -> bool {
    let front_dir = match facing & 7 {
        0 => (0, -1, 0),
        1 => (0, 1, 0),
        2 => (0, 0, -1),
        3 => (0, 0, 1),
        4 => (-1, 0, 0),
        _ => (1, 0, 0),
    };
    for (dx, dy, dz) in [
        (0, -1, 0),
        (0, 1, 0),
        (0, 0, -1),
        (0, 0, 1),
        (-1, 0, 0),
        (1, 0, 0),
    ] {
        if (dx, dy, dz) == front_dir {
            continue;
        }
        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if get_redstone_power_in_dim(dimension, neighbor_pos, pos, false, world) > 0 {
            return true;
        }
    }
    // Check quasi-connectivity (BUD powering) at `pos.up()` (`BlockPistonBase.java:203-213`).
    if pos.y + 1 < 256 {
        let above = BlockPos::new(pos.x, pos.y + 1, pos.z);
        for (dx, dy, dz) in [(0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)] {
            let neighbor_pos = BlockPos::new(above.x + dx, above.y + dy, above.z + dz);
            if get_redstone_power_in_dim(dimension, neighbor_pos, above, false, world) > 0 {
                return true;
            }
        }
    }
    false
}

/// Vanilla 1.8.9 `BlockDispenser.onNeighborBlockChange`: direct power at `pos` OR quasi-connectivity at `pos.up()`.
pub(crate) fn dispenser_is_powered_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
) -> bool {
    block_is_powered_in_dim(dimension, pos, world)
        || (pos.y + 1 < 256
            && block_is_powered_in_dim(dimension, BlockPos::new(pos.x, pos.y + 1, pos.z), world))
}

/// Exact vanilla 1.8.9 `BlockRailPowered` signal propagation along up to 8 connected rails (`BlockRailPowered.java:32-146`).
fn powered_rail_step_next(pos: BlockPos, shape: u16, forward: bool) -> (BlockPos, bool, u16) {
    let mut x = pos.x;
    let mut y = pos.y;
    let mut z = pos.z;
    let mut check_down = true;
    let axis_shape = match shape & 7 {
        // 0 = NORTH_SOUTH
        0 => {
            if forward { z += 1; } else { z -= 1; }
            0
        }
        // 1 = EAST_WEST
        1 => {
            if forward { x -= 1; } else { x += 1; }
            1
        }
        // 2 = ASCENDING_EAST
        2 => {
            if forward {
                x -= 1;
            } else {
                x += 1;
                y += 1;
                check_down = false;
            }
            1
        }
        // 3 = ASCENDING_WEST
        3 => {
            if forward {
                x -= 1;
                y += 1;
                check_down = false;
            } else {
                x += 1;
            }
            1
        }
        // 4 = ASCENDING_NORTH
        4 => {
            if forward {
                z += 1;
            } else {
                z -= 1;
                y += 1;
                check_down = false;
            }
            0
        }
        // 5 = ASCENDING_SOUTH
        _ => {
            if forward {
                z += 1;
                y += 1;
                check_down = false;
            } else {
                z -= 1;
            }
            0
        }
    };
    (BlockPos::new(x, y, z), check_down, axis_shape)
}

fn powered_rail_find_signal(
    dimension: i32,
    pos: BlockPos,
    block_id: u16,
    shape: u16,
    forward: bool,
    depth: u8,
    world: &mut ServerWorld,
) -> bool {
    if depth >= 8 {
        return false;
    }
    let (next_pos, check_down, axis_shape) = powered_rail_step_next(pos, shape, forward);
    let check_candidate = |candidate_pos: BlockPos, world: &mut ServerWorld| -> bool {
        if !(0..256).contains(&candidate_pos.y) {
            return false;
        }
        let cst = world.get_block_in_dim(dimension, candidate_pos);
        if (cst >> 4) != block_id {
            return false;
        }
        let cshape = cst & 7;
        if axis_shape == 1 && matches!(cshape, 0 | 4 | 5) {
            return false;
        }
        if axis_shape == 0 && matches!(cshape, 1 | 2 | 3) {
            return false;
        }
        if block_is_powered_in_dim(dimension, candidate_pos, world) {
            return true;
        }
        powered_rail_find_signal(dimension, candidate_pos, block_id, cshape, forward, depth + 1, world)
    };
    check_candidate(next_pos, world)
        || (check_down && check_candidate(BlockPos::new(next_pos.x, next_pos.y - 1, next_pos.z), world))
}

fn collect_powered_rail_chain(
    dimension: i32,
    start: BlockPos,
    block_id: u16,
    world: &mut ServerWorld,
    out: &mut BTreeSet<(i32, i32, i32)>,
) {
    let mut queue = VecDeque::new();
    queue.push_back((start, 0u8));
    while let Some((cur, d)) = queue.pop_front() {
        if d >= 8 {
            continue;
        }
        let block_state = world.get_block_in_dim(dimension, cur);
        if (block_state >> 4) != block_id {
            continue;
        }
        let shape = block_state & 7;
        for forward in [true, false] {
            let (np, check_down, axis_shape) = powered_rail_step_next(cur, shape, forward);
            for cand in [Some(np), check_down.then_some(BlockPos::new(np.x, np.y - 1, np.z))]
                .into_iter()
                .flatten()
            {
                if !(0..256).contains(&cand.y) {
                    continue;
                }
                let cst = world.get_block_in_dim(dimension, cand);
                if (cst >> 4) != block_id {
                    continue;
                }
                let cshape = cst & 7;
                if (axis_shape == 1 && matches!(cshape, 0 | 4 | 5))
                    || (axis_shape == 0 && matches!(cshape, 1 | 2 | 3))
                {
                    continue;
                }
                if out.insert((cand.x, cand.y, cand.z)) {
                    queue.push_back((cand, d + 1));
                }
            }
        }
    }
}

/// Returns `true` for vanilla 1.8.9 one-way redstone diode support blocks:
/// Glowstone (`89`), upside-down single slabs (`44`, `126`, `182` with `meta & 8 != 0`),
/// and other non-normal-cube blocks with a solid top surface (e.g. upside-down stairs).
/// Redstone dust steps UP onto them and is never cut by them overhead, while dust on top
/// NEVER transmits downward off them (`BlockRedstoneWire.java`).
#[inline]
pub(crate) fn is_redstone_diode_block(state: u16) -> bool {
    let block_id = state >> 4;
    let meta = state & 0x0F;
    block_id == 89
        || (matches!(block_id, 44 | 126 | 182) && (meta & 8) != 0)
        || (!is_solid_support_block(state) && is_solid_top_surface(state))
}

/// Directed redstone wire neighbors matching vanilla `BlockRedstoneWire.java:114-128`:
/// - Horizontal 4 neighbors at same Y (no direct vertical `(0, ±1, 0)` wire-to-wire!)
/// - Step UP `(dx, +1, dz)` when `!is_solid_support_block(wp.up())` onto normal cubes, Glowstone (`89`), or top slabs!
/// - Step DOWN `(dx, -1, dz)` when `!is_solid_support_block(wp + (dx,0,dz))` AND `is_solid_support_block(wp.down())`
///   (Glowstone & upside-down slabs act as one-way diodes: never cut dust below, never transmit downward!).
fn redstone_wire_outgoing_neighbors(
    dimension: i32,
    world_pos: BlockPos,
    world: &mut ServerWorld,
) -> Vec<BlockPos> {
    let mut out = Vec::with_capacity(8);
    let above_st = if world_pos.y + 1 < 256 {
        world.get_block_in_dim(dimension, BlockPos::new(world_pos.x, world_pos.y + 1, world_pos.z))
    } else {
        0
    };
    // Glowstone & upside-down slabs are NOT normal cubes so they never cut dust below!
    let above_blocks = world_pos.y + 1 < 256 && is_solid_support_block(above_st);
    let below_st = if world_pos.y > 0 {
        world.get_block_in_dim(dimension, BlockPos::new(world_pos.x, world_pos.y - 1, world_pos.z))
    } else {
        0
    };
    let below_is_normal =
        world_pos.y > 0 && is_solid_support_block(below_st) && !is_redstone_diode_block(below_st);

    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let side = BlockPos::new(world_pos.x + dx, world_pos.y, world_pos.z + dz);
        let side_st = world.get_block_in_dim(dimension, side);
        if (side_st >> 4) == 55 {
            out.push(side);
        }
        let side_normal = is_solid_support_block(side_st);
        let side_can_step_up = side_normal || is_redstone_diode_block(side_st);
        if !above_blocks && side_can_step_up && world_pos.y + 1 < 256 {
            let up_diag = BlockPos::new(world_pos.x + dx, world_pos.y + 1, world_pos.z + dz);
            if (world.get_block_in_dim(dimension, up_diag) >> 4) == 55 {
                out.push(up_diag);
            }
        }
        if !side_normal && below_is_normal && world_pos.y > 0 {
            let dn_diag = BlockPos::new(world_pos.x + dx, world_pos.y - 1, world_pos.z + dz);
            if (world.get_block_in_dim(dimension, dn_diag) >> 4) == 55 {
                out.push(dn_diag);
            }
        }
    }
    out
}

/// Undirected wire discovery neighbors (finds all connected wires across horizontal + diagonal step-up/step-down).
fn redstone_wire_discovery_neighbors(
    dimension: i32,
    world_pos: BlockPos,
    world: &mut ServerWorld,
) -> Vec<BlockPos> {
    let mut out = Vec::with_capacity(12);
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        for dy in [-1, 0, 1] {
            let neighbor_pos = BlockPos::new(world_pos.x + dx, world_pos.y + dy, world_pos.z + dz);
            if (0..256).contains(&neighbor_pos.y) && (world.get_block_in_dim(dimension, neighbor_pos) >> 4) == 55 {
                out.push(neighbor_pos);
            }
        }
    }
    out
}

/// Bounded redstone signal propagation around `origin` in `dim`: updates torches (75<->76),
/// comparators (149/150), repeaters (93/94 with 2..8 tick delay & locking), wires (55),
/// lamps (123<->124 with 4-tick off delay), doors (64, 71, 193..=197 with POWERED bit),
/// trapdoors (96, 167), fence gates (107, 183..=187 with POWERED bit), hoppers (154 lock bit),
/// TNT (46), dispensers/droppers (23/158), note blocks (25), command blocks (137),
/// powered/activator rails (27/157 chained up to 8), and pistons (29, 33) with Slime Block BFS.
#[cfg(test)]
pub(crate) fn propagate_redstone(
    origin: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    propagate_redstone_depth_in_dim(0, origin, world, players, next_entity_id, 0);
}

pub(crate) fn propagate_redstone_in_dim(
    dimension: i32,
    origin: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    propagate_redstone_depth_in_dim(dimension, origin, world, players, next_entity_id, 0);
}

fn propagate_redstone_depth_in_dim(
    dimension: i32,
    origin: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
    depth: u8,
) {
    if depth >= 4 {
        return;
    }
    let dim_i8 = dimension as i8;
    // 1. Discover connected redstone wire network (sanity-bounded to 4096 wire blocks) & collect nearby consumers
    //    in deterministic `(x, y, z)` BTreeSet order so circuits behave identically across runs.
    const MAX_REDSTONE_WIRES: usize = 4096;
    let mut visited_wires: HashSet<BlockPos> = HashSet::new();
    let mut wire_queue: VecDeque<BlockPos> = VecDeque::new();
    let mut consumers: BTreeSet<(i32, i32, i32)> = BTreeSet::new();
    let mut comparators: BTreeSet<(i32, i32, i32)> = BTreeSet::new();
    let mut repeaters: BTreeSet<(i32, i32, i32)> = BTreeSet::new();
    let mut torches: BTreeSet<(i32, i32, i32)> = BTreeSet::new();
    let post_wire_propagations: Vec<BlockPos> = Vec::new();

    let neighbors6 = |p: BlockPos| -> [BlockPos; 6] {
        [
            BlockPos::new(p.x + 1, p.y, p.z),
            BlockPos::new(p.x - 1, p.y, p.z),
            BlockPos::new(p.x, p.y + 1, p.z),
            BlockPos::new(p.x, p.y - 1, p.z),
            BlockPos::new(p.x, p.y, p.z + 1),
            BlockPos::new(p.x, p.y, p.z - 1),
        ]
    };

    let is_consumer = |block_id: u16| -> bool {
        matches!(
            block_id,
            23 | 25 | 27 | 29 | 33 | 46 | 64 | 66 | 71 | 96 | 107 | 123 | 124 | 137 | 154 | 157
                | 158
                | 167
                | 183..=187
                | 193..=197
        )
    };

    // Vanilla `BlockPistonExtension.onNeighborBlockChange` (`BlockPistonExtension.java:166-168`):
    // forward neighbor updates hitting a Piston Head (`34`) to its paired Piston Base (`29 | 33`) directly behind it!
    let forward_piston_head = |block_pos: BlockPos, block_state: u16, world: &mut ServerWorld, consumers: &mut BTreeSet<(i32, i32, i32)>| {
        if (block_state >> 4) == 34
            && let Some((dx, dy, dz)) = piston_facing_offset((block_state & 0x0F) as u8)
        {
            let base = BlockPos::new(block_pos.x - dx, block_pos.y - dy, block_pos.z - dz);
            if (0..256).contains(&base.y)
                && matches!(world.get_block_in_dim(dimension, base) >> 4, 29 | 33)
            {
                consumers.insert((base.x, base.y, base.z));
            }
        }
    };

    // Seed search from origin and its 6 neighbors (and 2 hops for containers/solid-block conduction/torches).
    for seed in std::iter::once(origin).chain(neighbors6(origin)) {
        if !(0..256).contains(&seed.y) {
            continue;
        }
        let seed_st = world.get_block_in_dim(dimension, seed);
        let bid = seed_st >> 4;
        if bid == 55 && visited_wires.insert(seed) {
            wire_queue.push_back(seed);
        } else if bid == 149 || bid == 150 {
            comparators.insert((seed.x, seed.y, seed.z));
        } else if bid == 93 || bid == 94 {
            repeaters.insert((seed.x, seed.y, seed.z));
        } else if bid == 75 || bid == 76 {
            torches.insert((seed.x, seed.y, seed.z));
        } else {
            consumers.insert((seed.x, seed.y, seed.z));
            forward_piston_head(seed, seed_st, world, &mut consumers);
        }
        for n2 in neighbors6(seed) {
            if !(0..256).contains(&n2.y) {
                continue;
            }
            let n2_st = world.get_block_in_dim(dimension, n2);
            let bid2 = n2_st >> 4;
            if bid2 == 55 && visited_wires.insert(n2) {
                wire_queue.push_back(n2);
            } else if bid2 == 149 || bid2 == 150 {
                comparators.insert((n2.x, n2.y, n2.z));
            } else if bid2 == 93 || bid2 == 94 {
                repeaters.insert((n2.x, n2.y, n2.z));
            } else if bid2 == 75 || bid2 == 76 {
                torches.insert((n2.x, n2.y, n2.z));
            } else if is_consumer(bid2) {
                consumers.insert((n2.x, n2.y, n2.z));
            } else if bid2 == 34 {
                forward_piston_head(n2, n2_st, world, &mut consumers);
            }
            // Quasi-connectivity (BUD) discovery: Pistons (29/33) & Dispensers/Droppers (23/158) directly below `n2`!
            if n2.y > 0 {
                let qc_below = BlockPos::new(n2.x, n2.y - 1, n2.z);
                let qc_block_id = world.get_block_in_dim(dimension, qc_below) >> 4;
                if matches!(qc_block_id, 23 | 29 | 33 | 158) {
                    consumers.insert((qc_below.x, qc_below.y, qc_below.z));
                }
            }
        }
    }

    while let Some(wp) = wire_queue.pop_front() {
        if visited_wires.len() >= MAX_REDSTONE_WIRES {
            break;
        }
        // Discover diagonally-stepped connected wires (no direct vertical wire-to-wire!)
        for wnp in redstone_wire_discovery_neighbors(dimension, wp, world) {
            if visited_wires.len() < MAX_REDSTONE_WIRES && visited_wires.insert(wnp) {
                wire_queue.push_back(wnp);
            }
        }
        for np in neighbors6(wp) {
            if !(0..256).contains(&np.y) {
                continue;
            }
            let nst = world.get_block_in_dim(dimension, np);
            let neighbor_id = nst >> 4;
            if neighbor_id == 149 || neighbor_id == 150 {
                comparators.insert((np.x, np.y, np.z));
            } else if neighbor_id == 93 || neighbor_id == 94 {
                repeaters.insert((np.x, np.y, np.z));
            } else if neighbor_id == 75 || neighbor_id == 76 {
                torches.insert((np.x, np.y, np.z));
            } else if is_consumer(neighbor_id) {
                consumers.insert((np.x, np.y, np.z));
            } else if neighbor_id == 34 {
                forward_piston_head(np, nst, world, &mut consumers);
            } else if is_solid_support_block(nst) {
                // Discover torches, diodes & consumers powered through this solid block!
                for tn in neighbors6(np) {
                    if !(0..256).contains(&tn.y) {
                        continue;
                    }
                    let tn_st = world.get_block_in_dim(dimension, tn);
                    let tbid = tn_st >> 4;
                    if tbid == 75 || tbid == 76 {
                        torches.insert((tn.x, tn.y, tn.z));
                    } else if tbid == 93 || tbid == 94 {
                        repeaters.insert((tn.x, tn.y, tn.z));
                    } else if tbid == 149 || tbid == 150 {
                        comparators.insert((tn.x, tn.y, tn.z));
                    } else if is_consumer(tbid) {
                        consumers.insert((tn.x, tn.y, tn.z));
                    } else if tbid == 34 {
                        forward_piston_head(tn, tn_st, world, &mut consumers);
                    }
                    if tn.y > 0 {
                        let qc_below = BlockPos::new(tn.x, tn.y - 1, tn.z);
                        let qc_block_id = world.get_block_in_dim(dimension, qc_below) >> 4;
                        if matches!(qc_block_id, 23 | 29 | 33 | 158) {
                            consumers.insert((qc_below.x, qc_below.y, qc_below.z));
                        }
                    }
                }
            }
            // Quasi-connectivity (BUD) discovery below wire neighbors!
            if np.y > 0 {
                let qc_below = BlockPos::new(np.x, np.y - 1, np.z);
                let qc_block_id = world.get_block_in_dim(dimension, qc_below) >> 4;
                if matches!(qc_block_id, 23 | 29 | 33 | 158) {
                    consumers.insert((qc_below.x, qc_below.y, qc_below.z));
                }
            }
        }
    }

    // 1a. Schedule Redstone Torches (`BlockRedstoneTorch.java:52-54`: 2-tick scheduled update,
    //     `shouldBeOff` -> `world.isSidePowered(attached, dir)` = `get_redstone_power_in_dim > 0`).
    let schedule_torch = |target_pos: BlockPos, world: &mut ServerWorld| {
        let st = world.get_block_in_dim(dimension, target_pos);
        let bid = st >> 4;
        let meta = st & 0x0F;
        if bid != 75 && bid != 76 {
            return;
        }
        let attached = redstone_torch_attached_pos(target_pos, meta);
        let attached_powered = (0..256).contains(&attached.y)
            && get_redstone_power_in_dim(dimension, attached, target_pos, false, world) > 0;
        let desired_block_id = if attached_powered { 75u16 } else { 76u16 };
        if desired_block_id != bid {
            let ns = (desired_block_id << 4) | meta;
            let already = world
                .scheduled_updates
                .iter()
                .any(|u| u.dimension == dimension && u.pos == target_pos && matches!(u.expected_block_id, 75 | 76));
            if !already {
                world.scheduled_updates.push(ScheduledBlockUpdate {
                    due_tick: world.world_age + 2,
                    priority: 0,
                    dimension: dimension,
                    pos: target_pos,
                    expected_block_id: bid,
                    new_state: ns,
                    click_sound: false,
                });
            }
        }
    };
    let schedule_comparator = |cpos: BlockPos, world: &mut ServerWorld| {
        let st = world.get_block_in_dim(dimension, cpos);
        let bid = st >> 4;
        let meta = st & 0x0F;
        if bid != 149 && bid != 150 {
            return;
        }
        let (ns, out) = comparator_state_and_signal(dimension, cpos, meta, world);
        let prev = world
            .comparator_outputs
            .get(&(dim_i8, cpos))
            .copied()
            .unwrap_or(0);
        if out != prev || st != ns {
            let already = world
                .scheduled_updates
                .iter()
                .any(|u| u.dimension == dimension && u.pos == cpos && matches!(u.expected_block_id, 149 | 150));
            if !already {
                let (fx, fz) = horiz_offset(((meta + 2) & 3) as u8);
                let front_block_id =
                    world.get_block_in_dim(dimension, BlockPos::new(cpos.x + fx, cpos.y, cpos.z + fz)) >> 4;
                let priority = if matches!(front_block_id, 93 | 94 | 149 | 150) { -1 } else { 0 };
                world.scheduled_updates.push(ScheduledBlockUpdate {
                    due_tick: world.world_age + 2,
                    priority,
                    dimension: dimension,
                    pos: cpos,
                    expected_block_id: bid,
                    new_state: ns,
                    click_sound: false,
                });
            }
        }
    };

    let mut extra_wire_seeds: Vec<BlockPos> = Vec::new();
    for &(tx, ty, tz) in &torches {
        schedule_torch(BlockPos::new(tx, ty, tz), world);
    }

    // 1b. Schedule discovered Comparators (`BlockRedstoneComparator.java:106-127`: 2-tick delay)
    //     and Repeaters (`BlockRedstoneRepeater`: 2..=8 tick delay), and discover downstream wires/consumers.
    for &(cx, cy, cz) in &comparators {
        let cpos = BlockPos::new(cx, cy, cz);
        schedule_comparator(cpos, world);
        let st = world.get_block_in_dim(dimension, cpos);
        let bid = st >> 4;
        let meta = st & 0x0F;
        if bid == 149 || bid == 150 {
            let (fx, fz) = horiz_offset(((meta + 2) & 3) as u8);
            let front = BlockPos::new(cpos.x + fx, cpos.y, cpos.z + fz);
            let fst = world.get_block_in_dim(dimension, front);
            let fbid = fst >> 4;
            if fbid == 55 && visited_wires.insert(front) {
                extra_wire_seeds.push(front);
            } else if fbid == 93 || fbid == 94 {
                repeaters.insert((front.x, front.y, front.z));
            } else if is_consumer(fbid) {
                consumers.insert((front.x, front.y, front.z));
            } else if is_solid_support_block(fst) {
                for fn2 in neighbors6(front) {
                    if !(0..256).contains(&fn2.y) {
                        continue;
                    }
                    let fn2_block_id = world.get_block_in_dim(dimension, fn2) >> 4;
                    if fn2_block_id == 55 && visited_wires.insert(fn2) {
                        extra_wire_seeds.push(fn2);
                    } else if is_consumer(fn2_block_id) {
                        consumers.insert((fn2.x, fn2.y, fn2.z));
                    }
                }
            }
        }
    }
    let eval_repeater = |rpos: BlockPos,
                         world: &mut ServerWorld,
                         players: &HashMap<u64, ConnectedPlayer>| {
        let st = world.get_block_in_dim(dimension, rpos);
        let bid = st >> 4;
        let meta = st & 0x0F;
        if bid != 93 && bid != 94 {
            return;
        }
        // Respect vanilla side-locking (`BlockRedstoneRepeater.isLocked`)!
        if is_repeater_locked(rpos, meta as u8, |p| world.get_block_in_dim(dimension, p)) {
            return;
        }
        let (bx, bz) = horiz_offset((meta & 3) as u8);
        let back_pos = BlockPos::new(rpos.x + bx, rpos.y, rpos.z + bz);
        let back_pwr = get_redstone_power_in_dim(dimension, back_pos, rpos, false, world);
        let new_block_id = if back_pwr > 0 { 94u16 } else { 93u16 };
        let ns = (new_block_id << 4) | meta;
        if st != ns {
            // Apply vanilla 2..=8 tick repeater delay (`(((meta >> 2) & 3) + 1) * 2`) with exact
            // vanilla dedup `(dim, pos, diode)` & tick priority (`-3` facing diode, `-2` off, `-1` on)!
            let delay_ticks = i64::from(((meta >> 2) & 3) + 1) * 2;
            let already_scheduled = world
                .scheduled_updates
                .iter()
                .any(|u| u.dimension == dimension && u.pos == rpos && matches!(u.expected_block_id, 93 | 94));
            if !already_scheduled {
                let (fx, fz) = horiz_offset(((meta + 2) & 3) as u8);
                let front_block_id =
                    world.get_block_in_dim(dimension, BlockPos::new(rpos.x + fx, rpos.y, rpos.z + fz)) >> 4;
                let priority = if matches!(front_block_id, 93 | 94 | 149 | 150) {
                    -3
                } else if bid == 94 {
                    -2
                } else {
                    -1
                };
                world.scheduled_updates.push(ScheduledBlockUpdate {
                    due_tick: world.world_age + delay_ticks,
                    priority,
                    dimension: dimension,
                    pos: rpos,
                    expected_block_id: bid,
                    new_state: ns,
                    click_sound: false,
                });
            }
            let _ = players;
        }
    };
    let repeater_list: Vec<BlockPos> = repeaters
        .iter()
        .map(|&(rx, ry, rz)| BlockPos::new(rx, ry, rz))
        .collect();
    for &rpos in &repeater_list {
        eval_repeater(rpos, world, players);
        let st = world.get_block_in_dim(dimension, rpos);
        let meta = st & 0x0F;
        let (fx, fz) = horiz_offset(((meta + 2) & 3) as u8);
        let front = BlockPos::new(rpos.x + fx, rpos.y, rpos.z + fz);
        let fst = world.get_block_in_dim(dimension, front);
        let fbid = fst >> 4;
        if fbid == 55 && visited_wires.insert(front) {
            extra_wire_seeds.push(front);
        } else if is_consumer(fbid) {
            consumers.insert((front.x, front.y, front.z));
        } else if is_solid_support_block(fst) {
            for fn2 in neighbors6(front) {
                if !(0..256).contains(&fn2.y) {
                    continue;
                }
                let fn2_block_id = world.get_block_in_dim(dimension, fn2) >> 4;
                if fn2_block_id == 55 && visited_wires.insert(fn2) {
                    extra_wire_seeds.push(fn2);
                } else if is_consumer(fn2_block_id) {
                    consumers.insert((fn2.x, fn2.y, fn2.z));
                }
            }
        }
    }
    for wp in extra_wire_seeds {
        wire_queue.push_back(wp);
    }
    while let Some(wp) = wire_queue.pop_front() {
        if visited_wires.len() >= MAX_REDSTONE_WIRES {
            break;
        }
        for wnp in redstone_wire_discovery_neighbors(dimension, wp, world) {
            if visited_wires.len() < MAX_REDSTONE_WIRES && visited_wires.insert(wnp) {
                wire_queue.push_back(wnp);
            }
        }
        for np in neighbors6(wp) {
            if !(0..256).contains(&np.y) {
                continue;
            }
            let neighbor_id = world.get_block_in_dim(dimension, np) >> 4;
            if is_consumer(neighbor_id) {
                consumers.insert((np.x, np.y, np.z));
            }
        }
    }

    // 2. Recompute exact power (0..=15) across discovered redstone wires via directed relaxation
    //    (supporting strong-to-weak solid-block conduction + diagonal step-up/step-down + Glowstone diode)!
    if !visited_wires.is_empty() {
        let mut wire_power: HashMap<BlockPos, u8> = HashMap::with_capacity(visited_wires.len());
        let mut pq: VecDeque<BlockPos> = VecDeque::new();

        for &wp in &visited_wires {
            let mut direct = 0u8;
            for np in neighbors6(wp) {
                if !(0..256).contains(&np.y) {
                    continue;
                }
                direct = direct.max(get_redstone_power_in_dim(dimension, np, wp, true, world));
            }
            wire_power.insert(wp, direct);
            if direct > 0 {
                pq.push_back(wp);
            }
        }

        while let Some(wp) = pq.pop_front() {
            let pwr = *wire_power.get(&wp).unwrap_or(&0);
            if pwr <= 1 {
                continue;
            }
            let next_pwr = pwr - 1;
            for np in redstone_wire_outgoing_neighbors(dimension, wp, world) {
                if let Some(cur) = wire_power.get_mut(&np)
                    && next_pwr > *cur
                {
                    *cur = next_pwr;
                    pq.push_back(np);
                }
            }
        }

        let mut wire_updates: Vec<(BlockPos, u8)> = wire_power.into_iter().collect();
        wire_updates.sort_unstable_by_key(|(wp, _)| (wp.x, wp.y, wp.z));
        for (wp, new_pwr) in wire_updates {
            let new_state = (55 << 4) | u16::from(new_pwr & 0x0F);
            if world.get_block_in_dim(dimension, wp) != new_state {
                world.set_block_in_dim(dimension, wp, new_state);
                broadcast_dim(players, dimension, &pkt_block_change(wp, new_state));
            }
        }

        // Re-check torches, repeaters & comparators once more after wire strengths settle (all scheduled with vanilla delays!).
        for &(tx, ty, tz) in &torches {
            schedule_torch(BlockPos::new(tx, ty, tz), world);
        }
        for &rpos in &repeater_list {
            eval_repeater(rpos, world, players);
        }
        for &(cx, cy, cz) in &comparators {
            schedule_comparator(BlockPos::new(cx, cy, cz), world);
        }
    }

    // Expand discovered Powered/Activator Rails (27, 157) up to 8 connected rails along their track!
    let rail_seeds: Vec<(BlockPos, u16)> = consumers
        .iter()
        .filter_map(|&(x, y, z)| {
            let p = BlockPos::new(x, y, z);
            let bid = world.get_block_in_dim(dimension, p) >> 4;
            (bid == 27 || bid == 157).then_some((p, bid))
        })
        .collect();
    for (rpos, rbid) in rail_seeds {
        collect_powered_rail_chain(dimension, rpos, rbid, world, &mut consumers);
    }

    // 3. Update all nearby redstone consumers (lamps, doors, trapdoors, fence gates, hoppers, TNT,
    //    dispensers, note blocks, command blocks, powered/activator rails, pistons with Slime Block BFS).
    let mut post_piston_propagations: Vec<BlockPos> = post_wire_propagations;
    for (cx, cy, cz) in consumers {
        let cpos = BlockPos::new(cx, cy, cz);
        let st = world.get_block_in_dim(dimension, cpos);
        let bid = st >> 4;
        let meta = st & 0x0F;
        let powered = block_is_powered_in_dim(dimension, cpos, world);
        let ckey = (dim_i8, cpos);

        match bid {
            // Note Block (25): rising-edge redstone plays exact instrument sound + note particle!
            25 => {
                let was_powered = world.note_block_powered.contains(&ckey);
                if powered && !was_powered {
                    world.note_block_powered.insert(ckey);
                    play_note_block(dimension, cpos, world, players);
                } else if !powered && was_powered {
                    world.note_block_powered.remove(&ckey);
                }
            }
            // Command Block (137): exact `BlockCommandBlock.onNeighborBlockChange` (`BlockCommandBlock.java:33-44`):
            // tracks `TRIGGERED` bit (`meta & 1`) in block state AND enqueues trigger even when command is empty
            // so `SuccessCount` resets to `0` and updates adjacent comparators (`CommandBlockLogic.java:91-92`)!
            137 => {
                let was_powered = (meta & 1) != 0 || world.command_block_powered.contains(&ckey);
                if powered && !was_powered {
                    world.command_block_powered.insert(ckey);
                    let ns = (137 << 4) | 1;
                    if st != ns {
                        world.set_block_in_dim(dimension, cpos, ns);
                        broadcast_dim(players, dimension, &pkt_block_change(cpos, ns));
                    }
                    let cmd = world
                        .command_blocks
                        .get(&ckey)
                        .map(|(c, _)| c.clone())
                        .unwrap_or_default();
                    world
                        .pending_command_blocks
                        .push_back((dim_i8, cpos, cmd));
                } else if !powered && was_powered {
                    world.command_block_powered.remove(&ckey);
                    let ns = 137 << 4;
                    if st != ns {
                        world.set_block_in_dim(dimension, cpos, ns);
                        broadcast_dim(players, dimension, &pkt_block_change(cpos, ns));
                    }
                }
            }
            // Hopper (154): update lock bit (`meta & 8`: 1 = locked/powered, 0 = enabled)
            154 => {
                let new_meta = if powered { (meta & 7) | 8 } else { meta & 7 };
                let ns = (154 << 4) | new_meta;
                if st != ns {
                    world.set_block_in_dim(dimension, cpos, ns);
                    broadcast_dim(players, dimension, &pkt_block_change(cpos, ns));
                }
            }
            // Normal Rail (66): vanilla `BlockRail.onNeighborChangedInternal` (`BlockRail.java:19-23`):
            // when a T-junction has exactly 3 adjacent rails, redstone power flips its curved connection!
            66 => {
                let mut adj_rails = 0u8;
                for (dx, dz) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
                    let has_adj = (-1..=1).any(|dy| {
                        let np = BlockPos::new(cpos.x + dx, cpos.y + dy, cpos.z + dz);
                        (0..256).contains(&np.y)
                            && is_rail_block_id(world.get_block_in_dim(dimension, np) >> 4)
                    });
                    if has_adj {
                        adj_rails += 1;
                    }
                }
                if adj_rails == 3 {
                    update_rail_placement_in_dim(dimension, cpos, world, players);
                }
            }
            // Powered Rail (27) & Activator Rail (157): propagate power up to 8 connected rails!
            27 | 157 => {
                let was_powered = (meta & 8) != 0;
                let shape = meta & 7;
                let chain_powered = powered
                    || powered_rail_find_signal(dimension, cpos, bid, shape, true, 0, world)
                    || powered_rail_find_signal(dimension, cpos, bid, shape, false, 0, world);
                if was_powered != chain_powered {
                    let ns = (bid << 4) | if chain_powered { shape | 8 } else { shape };
                    world.set_block_in_dim(dimension, cpos, ns);
                    broadcast_dim(players, dimension, &pkt_block_change(cpos, ns));
                }
            }
            // Redstone Lamp (123 unlit <-> 124 lit): turns ON immediately, turns OFF after 4 ticks (`BlockRedstoneLight.java:38`)!
            123 if powered => {
                let ns = 124 << 4;
                world.set_block_in_dim(dimension, cpos, ns);
                broadcast_dim(players, dimension, &pkt_block_change(cpos, ns));
            }
            // Re-powering a lit lamp leaves its scheduled check intact.
            // A second falling edge must not postpone that check.
            124 if !powered => {
                let already = world.scheduled_updates.iter().any(|u| {
                    u.dimension == dimension
                        && u.pos == cpos
                        && u.expected_block_id == 124
                        && (u.new_state >> 4) == 123
                });
                if !already {
                    world.scheduled_updates.push(ScheduledBlockUpdate {
                        due_tick: world.world_age + 4,
                        priority: 0,
                        dimension: dimension,
                        pos: cpos,
                        expected_block_id: 124,
                        new_state: 123 << 4,
                        click_sound: false,
                    });
                }
            }
            // Doors (64, 71 iron door, 193..=197): track `POWERED` bit (bit 2 of upper half) so unrelated redstone never slams hand-opened doors!
            64 | 71 | 193..=197 => {
                let lower_pos = if (meta & 8) != 0 {
                    BlockPos::new(cpos.x, cpos.y - 1, cpos.z)
                } else {
                    cpos
                };
                let upper_pos = BlockPos::new(lower_pos.x, lower_pos.y + 1, lower_pos.z);
                let lower_st = world.get_block_in_dim(dimension, lower_pos);
                let upper_st = world.get_block_in_dim(dimension, upper_pos);
                if (lower_st >> 4) == bid && (upper_st >> 4) == bid {
                    let door_powered = block_is_powered_in_dim(dimension, lower_pos, world)
                        || block_is_powered_in_dim(dimension, upper_pos, world);
                    let was_powered = (upper_st & 2) != 0;
                    if door_powered != was_powered {
                        let new_upper_meta = if door_powered {
                            (upper_st & 0x0F) | 2
                        } else {
                            (upper_st & 0x0F) & !2
                        };
                        let new_upper_st = (bid << 4) | new_upper_meta;
                        world.set_block_in_dim(dimension, upper_pos, new_upper_st);
                        broadcast_dim(players, dimension, &pkt_block_change(upper_pos, new_upper_st));

                        let was_open = (lower_st & 4) != 0;
                        if was_open != door_powered {
                            let new_meta = if door_powered {
                                (lower_st & 0x0F) | 4
                            } else {
                                (lower_st & 0x0F) & !4
                            };
                            let ns = (bid << 4) | new_meta;
                            world.set_block_in_dim(dimension, lower_pos, ns);
                            broadcast_dim(players, dimension, &pkt_block_change(lower_pos, ns));
                            let sfx = if door_powered { 1003 } else { 1006 };
                            broadcast_effect_near(players, dimension, sfx, lower_pos, 0);
                        }
                    }
                }
            }
            // Trapdoors (96 wooden, 167 iron)
            96 | 167 => {
                let was_open = (meta & 4) != 0;
                if was_open != powered {
                    let new_meta = if powered { meta | 4 } else { meta & !4 };
                    let ns = (bid << 4) | new_meta;
                    world.set_block_in_dim(dimension, cpos, ns);
                    broadcast_dim(players, dimension, &pkt_block_change(cpos, ns));
                    let sfx = if powered { 1003 } else { 1006 };
                    broadcast_effect_near(players, dimension, sfx, cpos, 0);
                }
            }
            // Fence Gates (107, 183..=187): track `POWERED` bit (meta & 8) matching `BlockFenceGate.java:118-126`!
            107 | 183..=187 => {
                let was_open = (meta & 4) != 0;
                let was_powered = (meta & 8) != 0;
                if powered && !was_open && !was_powered {
                    let ns = (bid << 4) | (meta | 4 | 8);
                    world.set_block_in_dim(dimension, cpos, ns);
                    broadcast_dim(players, dimension, &pkt_block_change(cpos, ns));
                    broadcast_effect_near(players, dimension, 1003, cpos, 0);
                } else if !powered && was_open && was_powered {
                    let ns = (bid << 4) | (meta & !(4 | 8));
                    world.set_block_in_dim(dimension, cpos, ns);
                    broadcast_dim(players, dimension, &pkt_block_change(cpos, ns));
                    broadcast_effect_near(players, dimension, 1006, cpos, 0);
                } else if powered != was_powered {
                    let new_meta = if powered { meta | 8 } else { meta & !8 };
                    let ns = (bid << 4) | new_meta;
                    world.set_block_in_dim(dimension, cpos, ns);
                    broadcast_dim(players, dimension, &pkt_block_change(cpos, ns));
                }
            }
            // TNT (46): ignite immediately when powered + notify neighbors (`BlockTNT.java:70-74`)!
            46 if powered => {
                world.set_block_in_dim(dimension, cpos, block_states::AIR);
                broadcast_dim(players, dimension, &pkt_block_change(cpos, block_states::AIR));
                spawn_primed_tnt_in_dim(dimension, cpos, 80, world, players, next_entity_id);
                check_neighbor_support_in_dim(dimension, cpos, world, players, next_entity_id);
                if cpos.y + 1 < 256 {
                    settle_falling_column_in_dim(
                        dimension,
                        BlockPos::new(cpos.x, cpos.y + 1, cpos.z),
                        world,
                        players,
                        next_entity_id,
                    );
                }
                enqueue_neighbor_fluids_in_dim(dimension, cpos, world);
                post_piston_propagations.push(cpos);
            }
            // Dispenser (23) & Dropper (158): rising-edge redstone trigger WITH vanilla quasi-connectivity (`pos.up()`)
            // and vanilla 4-tick scheduled delay (`BlockDispenser.java:43-45, 118-134`)!
            23 | 158 => {
                let disp_powered = dispenser_is_powered_in_dim(dimension, cpos, world);
                let was_triggered = (meta & 8) != 0;
                if disp_powered && !was_triggered {
                    let ns = (bid << 4) | (meta | 8);
                    // Vanilla `BlockDispenser.java:98` uses `setBlockState(..., 4)` (no flag 2 `SEND_TO_CLIENTS`).
                    world.set_block_in_dim(dimension, cpos, ns);
                    let already = world
                        .scheduled_updates
                        .iter()
                        .any(|u| u.dimension == dimension && u.pos == cpos && u.expected_block_id == bid);
                    if !already {
                        world.scheduled_updates.push(ScheduledBlockUpdate {
                            due_tick: world.world_age + 4,
                            priority: 0,
                            dimension: dimension,
                            pos: cpos,
                            expected_block_id: bid,
                            new_state: ns,
                            click_sound: false,
                        });
                    }
                } else if !disp_powered && was_triggered {
                    let ns = (bid << 4) | (meta & 7);
                    // Vanilla `BlockDispenser.java:102` uses `setBlockState(..., 4)` (no flag 2 `SEND_TO_CLIENTS`).
                    world.set_block_in_dim(dimension, cpos, ns);
                }
            }
            // Pistons (33 normal, 29 sticky): skip front-face self-powering, push/pull up to 12 blocks incl. Slime BFS,
            // emit `S24 BlockAction` (`0`=extend / `1`=retract) and animate via 2-tick `ServerMovingPiston` (Block `36`)!
            29 | 33 => {
                let facing = meta & 7;
                let facing_u8 = facing as u8;
                let extended = (meta & 8) != 0;
                let piston_powered = piston_should_be_extended_in_dim(dimension, cpos, facing, world);
                let (dx, dy, dz) = piston_facing_offset(facing_u8).unwrap_or((1, 0, 0));
                let front = BlockPos::new(cpos.x + dx, cpos.y + dy, cpos.z + dz);
                let front2 = BlockPos::new(cpos.x + dx * 2, cpos.y + dy * 2, cpos.z + dz * 2);
                let head_meta = facing | if bid == 29 { 8 } else { 0 };

                if piston_powered && !extended && (0..256).contains(&front.y) {
                    if let Some((cluster, to_destroy)) =
                        collect_piston_plan(dimension, front, (dx, dy, dz), cpos, None, true, world)
                    {
                        // Broadcast `S24 BlockAction(action=0, facing, bid)` BEFORE mutating blocks so clients
                        // run vanilla 2-tick `TileEntityPiston` animation against the pre-move blocks (`BlockPistonBase.java:75,120`).
                        broadcast_dim(
                            players,
                            dimension,
                            &pkt_block_action(cpos, 0, facing_u8, i32::from(bid)),
                        );

                        let mut notify_positions: HashSet<BlockPos> = HashSet::new();
                        let mut moving_dests: HashSet<BlockPos> = HashSet::new();
                        // Pop `DESTROY` blocks (Pumpkin, Melon, Sugar Cane, Cactus, Leaves, Torches, etc.) before moving!
                        for &(dpos, dst_st) in &to_destroy {
                            let dbid = dst_st >> 4;
                            let popped_pot = if dbid == 140 {
                                world.flower_pots.remove(&(dimension as i8, dpos))
                            } else {
                                None
                            };
                            let popped_skull = if dbid == 144 {
                                world.skulls.remove(&(dimension as i8, dpos))
                            } else {
                                None
                            };
                            world.set_block_in_dim(dimension, dpos, block_states::AIR);
                            broadcast_dim(players, dimension, &pkt_block_change(dpos, block_states::AIR));
                            notify_positions.insert(dpos);
                            if !matches!(dbid, 8..=11 | 51) {
                                let effect_data =
                                    (i32::from(dst_st & 0x0F) << 12) | i32::from(dbid & 0x0FFF);
                                broadcast_effect_near(
                                    players,
                                    dimension,
                                    EFFECT_BLOCK_BREAK,
                                    dpos,
                                    effect_data,
                                );
                            }
                            if let Some((pop_id, pop_dmg)) = popped_pot
                                && world.gamerules.do_tile_drops
                            {
                                spawn_dropped_item_at_in_dim(
                                    dimension,
                                    f64::from(dpos.x) + 0.5,
                                    f64::from(dpos.y) + 0.5,
                                    f64::from(dpos.z) + 0.5,
                                    ItemStack::new(pop_id, 1, pop_dmg),
                                    10,
                                    world,
                                    players,
                                    next_entity_id,
                                );
                            }
                            if dbid == 144 && world.gamerules.do_tile_drops {
                                let skull_drop = skull_drop_item_stack(popped_skull.as_ref());
                                spawn_dropped_item_at_in_dim(
                                    dimension,
                                    f64::from(dpos.x) + 0.5,
                                    f64::from(dpos.y) + 0.5,
                                    f64::from(dpos.z) + 0.5,
                                    skull_drop,
                                    10,
                                    world,
                                    players,
                                    next_entity_id,
                                );
                            } else {
                                let is_secondary_half =
                                    matches!(dbid, 26 | 64 | 71 | 175 | 193..=197)
                                        && (dst_st & 8) != 0;
                                if !is_secondary_half
                                    && !matches!(dbid, 8..=11 | 51)
                                    && world.gamerules.do_tile_drops
                                {
                                    let ctx = valkyria_nbt::commands_and_loot::BlockLootContext::new(
                                        dbid,
                                        (dst_st & 0x0F) as u8,
                                    );
                                    let drops = valkyria_nbt::commands_and_loot::compute_block_drops(
                                        &ctx,
                                        &mut world.rng,
                                    );
                                    for d in drops.items {
                                        spawn_dropped_item_at_in_dim(
                                            dimension,
                                            f64::from(dpos.x) + 0.5,
                                            f64::from(dpos.y) + 0.5,
                                            f64::from(dpos.z) + 0.5,
                                            ItemStack::new(d.item_id, d.count, d.metadata),
                                            10,
                                            world,
                                            players,
                                            next_entity_id,
                                        );
                                    }
                                }
                            }
                        }
                        for &(src, _) in &cluster {
                            world.set_block_in_dim(dimension, src, block_states::AIR);
                            notify_positions.insert(src);
                        }
                        for &(src, pst) in &cluster {
                            let dst = BlockPos::new(src.x + dx, src.y + dy, src.z + dz);
                            world.set_block_in_dim(dimension, dst, (36 << 4) | facing);
                            world
                                .moving_pistons
                                .retain(|mp| !(mp.dimension == dimension && mp.pos == dst));
                            world.moving_pistons.push(ServerMovingPiston {
                                dimension: dimension,
                                pos: dst,
                                stored_state: pst,
                                facing: facing_u8,
                                extending: true,
                                is_head: false,
                                progress: 0.0,
                                last_progress: 0.0,
                            });
                            moving_dests.insert(dst);
                        }
                        let ns = (bid << 4) | (facing | 8);
                        let head_st = (34 << 4) | head_meta;
                        world.set_block_in_dim(dimension, front, (36 << 4) | head_meta);
                        world
                            .moving_pistons
                            .retain(|mp| !(mp.dimension == dimension && mp.pos == front));
                        world.moving_pistons.push(ServerMovingPiston {
                            dimension: dimension,
                            pos: front,
                            stored_state: head_st,
                            facing: facing_u8,
                            extending: true,
                            is_head: true,
                            progress: 0.0,
                            last_progress: 0.0,
                        });
                        moving_dests.insert(front);
                        world.set_block_in_dim(dimension, cpos, ns);
                        broadcast_dim(players, dimension, &pkt_block_change(cpos, ns));
                        notify_positions.insert(front);
                        notify_positions.insert(cpos);
                        for &(src, _) in &cluster {
                            if !moving_dests.contains(&src) {
                                broadcast_dim(players, dimension, &pkt_block_change(src, block_states::AIR));
                            }
                        }
                        for &dst in &moving_dests {
                            let dst_state = if dst == front {
                                (36 << 4) | head_meta
                            } else {
                                (36 << 4) | facing
                            };
                            broadcast_dim(players, dimension, &pkt_block_change(dst, dst_state));
                        }
                        for notify_pos in notify_positions {
                            check_neighbor_support_in_dim(dimension, notify_pos, world, players, next_entity_id);
                            settle_falling_column_in_dim(dimension, notify_pos, world, players, next_entity_id);
                            if notify_pos.y + 1 < 256 {
                                settle_falling_column_in_dim(
                                    dimension,
                                    BlockPos::new(notify_pos.x, notify_pos.y + 1, notify_pos.z),
                                    world,
                                    players,
                                    next_entity_id,
                                );
                            }
                            enqueue_neighbor_fluids_in_dim(dimension, notify_pos, world);
                            post_piston_propagations.push(notify_pos);
                        }
                        let pitch = world.rng.next_float() * 0.25 + 0.6;
                        broadcast_sound_near(
                            players,
                            dimension,
                            "tile.piston.out",
                            f64::from(cpos.x) + 0.5,
                            f64::from(cpos.y) + 0.5,
                            f64::from(cpos.z) + 0.5,
                            0.5,
                            pitch,
                        );
                    }
                } else if !piston_powered && extended {
                    // Finalize any in-flight extending head at `front` before retracting (`BlockPistonBase.java:128-131`).
                    let _ = clear_moving_piston_at(dimension, front, world, players);
                    let ns = (bid << 4) | facing;
                    broadcast_dim(players, dimension, &pkt_block_change(cpos, ns));
                    broadcast_dim(
                        players,
                        dimension,
                        &pkt_block_action(cpos, 1, facing_u8, i32::from(bid)),
                    );
                    // Replace base with Block `36` retracting `ServerMovingPiston` (`BlockPistonBase.java:133-141`).
                    world.set_block_in_dim(dimension, cpos, (36 << 4) | head_meta);
                    broadcast_dim(players, dimension, &pkt_block_change(cpos, (36 << 4) | head_meta));
                    world
                        .moving_pistons
                        .retain(|mp| !(mp.dimension == dimension && mp.pos == cpos));
                    world.moving_pistons.push(ServerMovingPiston {
                        dimension: dimension,
                        pos: cpos,
                        stored_state: ns,
                        facing: facing_u8,
                        extending: false,
                        is_head: true,
                        progress: 0.0,
                        last_progress: 0.0,
                    });
                    if (world.get_block_in_dim(dimension, front) >> 4) == 34 {
                        let mut pulled_cluster = false;
                        if bid == 29 && (0..256).contains(&front2.y) {
                            // Vanilla 1-tick sticky piston block spitting (`BlockPistonBase.java:146-155`):
                            // if `front2` is still extending in the same direction, finalize it in place and do not pull it.
                            let spit_block = world.moving_pistons.iter().any(|mp| {
                                mp.dimension == dimension
                                    && mp.pos == front2
                                    && mp.facing == facing_u8
                                    && mp.extending
                            });
                            if spit_block {
                                // Vanilla `TileEntityPiston.clearPistonTileEntity`: notifies neighbors so
                                // circuits adjacent to a spat Redstone Block (`152`) update immediately!
                                if clear_moving_piston_at(dimension, front2, world, players) {
                                    on_block_changed_in_dim(
                                        dimension,
                                        front2,
                                        world,
                                        players,
                                        next_entity_id,
                                    );
                                    post_piston_propagations.push(front2);
                                }
                            } else {
                                let f2_st = world.get_block_in_dim(dimension, front2);
                                let f2_id = f2_st >> 4;
                                if f2_id != 0
                                    && !is_piston_immovable(f2_st)
                                    && !is_piston_destroyed_block(f2_id)
                                    && let Some((cluster, to_destroy)) = collect_piston_plan(
                                        dimension,
                                        front2,
                                        (-dx, -dy, -dz),
                                        cpos,
                                        Some(front),
                                        true,
                                        world,
                                    )
                                {
                                    let mut notify_positions: HashSet<BlockPos> = HashSet::new();
                                    let mut moving_dests: HashSet<BlockPos> = HashSet::new();
                                    for &(dpos, dst_st) in &to_destroy {
                                        let dbid = dst_st >> 4;
                                        let popped_pot = if dbid == 140 {
                                            world.flower_pots.remove(&(dimension as i8, dpos))
                                        } else {
                                            None
                                        };
                                        let popped_skull = if dbid == 144 {
                                            world.skulls.remove(&(dimension as i8, dpos))
                                        } else {
                                            None
                                        };
                                        world.set_block_in_dim(dimension, dpos, block_states::AIR);
                                        broadcast_dim(
                                            players,
                                            dimension,
                                            &pkt_block_change(dpos, block_states::AIR),
                                        );
                                        notify_positions.insert(dpos);
                                        if !matches!(dbid, 8..=11 | 51) {
                                            let effect_data = (i32::from(dst_st & 0x0F) << 12)
                                                | i32::from(dbid & 0x0FFF);
                                            broadcast_effect_near(
                                                players,
                                                dimension,
                                                EFFECT_BLOCK_BREAK,
                                                dpos,
                                                effect_data,
                                            );
                                        }
                                        if let Some((pop_id, pop_dmg)) = popped_pot
                                            && world.gamerules.do_tile_drops
                                        {
                                            spawn_dropped_item_at_in_dim(
                                                dimension,
                                                f64::from(dpos.x) + 0.5,
                                                f64::from(dpos.y) + 0.5,
                                                f64::from(dpos.z) + 0.5,
                                                ItemStack::new(pop_id, 1, pop_dmg),
                                                10,
                                                world,
                                                players,
                                                next_entity_id,
                                            );
                                        }
                                        let is_secondary_half =
                                            matches!(dbid, 26 | 64 | 71 | 175 | 193..=197)
                                                && (dst_st & 8) != 0;
                                        if !is_secondary_half
                                            && !matches!(dbid, 8..=11 | 51)
                                            && world.gamerules.do_tile_drops
                                        {
                                            if dbid == 144 {
                                                let stack = skull_drop_item_stack(popped_skull.as_ref());
                                                spawn_dropped_item_at_in_dim(
                                                    dimension,
                                                    f64::from(dpos.x) + 0.5,
                                                    f64::from(dpos.y) + 0.5,
                                                    f64::from(dpos.z) + 0.5,
                                                    stack,
                                                    10,
                                                    world,
                                                    players,
                                                    next_entity_id,
                                                );
                                            } else {
                                                let ctx = valkyria_nbt::commands_and_loot::BlockLootContext::new(
                                                    dbid,
                                                    (dst_st & 0x0F) as u8,
                                                );
                                                let drops = valkyria_nbt::commands_and_loot::compute_block_drops(
                                                    &ctx,
                                                    &mut world.rng,
                                                );
                                                for d in drops.items {
                                                    spawn_dropped_item_at_in_dim(
                                                        dimension,
                                                        f64::from(dpos.x) + 0.5,
                                                        f64::from(dpos.y) + 0.5,
                                                        f64::from(dpos.z) + 0.5,
                                                        ItemStack::new(
                                                            d.item_id,
                                                            d.count,
                                                            d.metadata,
                                                        ),
                                                        10,
                                                        world,
                                                        players,
                                                        next_entity_id,
                                                    );
                                                }
                                            }
                                        }
                                    }
                                    world.set_block_in_dim(dimension, front, block_states::AIR);
                                    notify_positions.insert(front);
                                    for &(src, _) in &cluster {
                                        world.set_block_in_dim(dimension, src, block_states::AIR);
                                        notify_positions.insert(src);
                                    }
                                    for &(src, pst) in &cluster {
                                        let dst =
                                            BlockPos::new(src.x - dx, src.y - dy, src.z - dz);
                                        world.set_block_in_dim(dimension, dst, (36 << 4) | facing);
                                        world
                                            .moving_pistons
                                            .retain(|mp| !(mp.dimension == dimension && mp.pos == dst));
                                        world.moving_pistons.push(ServerMovingPiston {
                                            dimension: dimension,
                                            pos: dst,
                                            stored_state: pst,
                                            facing: facing_u8,
                                            extending: false,
                                            is_head: false,
                                            progress: 0.0,
                                            last_progress: 0.0,
                                        });
                                        moving_dests.insert(dst);
                                    }
                                    if !moving_dests.contains(&front) {
                                        broadcast_dim(
                                            players,
                                            dimension,
                                            &pkt_block_change(front, block_states::AIR),
                                        );
                                    }
                                    for &(src, _) in &cluster {
                                        if !moving_dests.contains(&src) {
                                            broadcast_dim(
                                                players,
                                                dimension,
                                                &pkt_block_change(src, block_states::AIR),
                                            );
                                        }
                                    }
                                    for &dst in &moving_dests {
                                        broadcast_dim(
                                            players,
                                            dimension,
                                            &pkt_block_change(dst, (36 << 4) | facing),
                                        );
                                    }
                                    for notify_pos in notify_positions {
                                        check_neighbor_support_in_dim(
                                            dimension,
                                            notify_pos,
                                            world,
                                            players,
                                            next_entity_id,
                                        );
                                        settle_falling_column_in_dim(
                                            dimension,
                                            notify_pos,
                                            world,
                                            players,
                                            next_entity_id,
                                        );
                                        if notify_pos.y + 1 < 256 {
                                            settle_falling_column_in_dim(
                                                dimension,
                                                BlockPos::new(notify_pos.x, notify_pos.y + 1, notify_pos.z),
                                                world,
                                                players,
                                                next_entity_id,
                                            );
                                        }
                                        enqueue_neighbor_fluids_in_dim(dimension, notify_pos, world);
                                        post_piston_propagations.push(notify_pos);
                                    }
                                    pulled_cluster = true;
                                }
                            }
                        }
                        if !pulled_cluster {
                            world.set_block_in_dim(dimension, front, block_states::AIR);
                            broadcast_dim(players, dimension, &pkt_block_change(front, block_states::AIR));
                            check_neighbor_support_in_dim(dimension, front, world, players, next_entity_id);
                            if front.y + 1 < 256 {
                                settle_falling_column_in_dim(
                                    dimension,
                                    BlockPos::new(front.x, front.y + 1, front.z),
                                    world,
                                    players,
                                    next_entity_id,
                                );
                            }
                            enqueue_neighbor_fluids_in_dim(dimension, front, world);
                            post_piston_propagations.push(front);
                        }
                    }
                    let pitch = world.rng.next_float() * 0.15 + 0.6;
                    broadcast_sound_near(
                        players,
                        dimension,
                        "tile.piston.in",
                        f64::from(cpos.x) + 0.5,
                        f64::from(cpos.y) + 0.5,
                        f64::from(cpos.z) + 0.5,
                        0.5,
                        pitch,
                    );
                }
            }
            _ => {}
        }
    }

    for pp in post_piston_propagations {
        propagate_redstone_depth_in_dim(dimension, pp, world, players, next_entity_id, depth + 1);
    }
}

/// Evaluate a scheduled Comparator (`149`/`150`) tick (`BlockRedstoneComparator.updateTick`),
/// updating the stored analog signal and the powered state independently.
pub(crate) fn evaluate_comparator_in_dim(
    dimension: i32,
    cpos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    let block_state = world.get_block_in_dim(dimension, cpos);
    let block_id = block_state >> 4;
    let meta = block_state & 0x0F;
    if block_id != 149 && block_id != 150 {
        return false;
    }
    let dim_i8 = dimension as i8;
    let (new_state, out) = comparator_state_and_signal(dimension, cpos, meta, world);
    let prev = world
        .comparator_outputs
        .insert((dim_i8, cpos), out)
        .unwrap_or(0);
    let block_changed = block_state != new_state;
    if block_changed {
        world.set_block_in_dim(dimension, cpos, new_state);
        broadcast_dim(players, dimension, &pkt_block_change(cpos, new_state));
    }
    block_changed || prev != out
}

/// Schedule 2-tick updates for any comparators reading `pos` (at distance 1 or 2),
/// including BOTH halves when `pos` is part of a Double Chest (`54`/`146`)!
pub(crate) fn update_comparators_around_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    _players: &HashMap<u64, ConnectedPlayer>,
) {
    let dim_i8 = dimension as i8;
    let origins = container_positions_in_dim(dimension, pos, world);
    for origin in origins {
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            for dist in 1..=2i32 {
                let cpos = BlockPos::new(origin.x + dx * dist, origin.y, origin.z + dz * dist);
                let block_state = world.get_block_in_dim(dimension, cpos);
                let block_id = block_state >> 4;
                if block_id != 149 && block_id != 150 {
                    continue;
                }
                let meta = block_state & 0x0F;
                let (new_state, out) = comparator_state_and_signal(dimension, cpos, meta, world);
                let prev = world
                    .comparator_outputs
                    .get(&(dim_i8, cpos))
                    .copied()
                    .unwrap_or(0);
                if prev != out || block_state != new_state {
                    let already = world
                        .scheduled_updates
                        .iter()
                        .any(|u| u.dimension == dimension && u.pos == cpos && matches!(u.expected_block_id, 149 | 150));
                    if !already {
                        let (fx, fz) = horiz_offset(((meta + 2) & 3) as u8);
                        let front_block_id =
                            world.get_block_in_dim(dimension, BlockPos::new(cpos.x + fx, cpos.y, cpos.z + fz)) >> 4;
                        let priority = if matches!(front_block_id, 93 | 94 | 149 | 150) { -1 } else { 0 };
                        world.scheduled_updates.push(ScheduledBlockUpdate {
                            due_tick: world.world_age + 2,
                            priority,
                            dimension: dimension,
                            pos: cpos,
                            expected_block_id: block_id,
                            new_state: new_state,
                            click_sound: false,
                        });
                    }
                }
            }
        }
    }
}
