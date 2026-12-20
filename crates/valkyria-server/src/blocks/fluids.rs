use std::collections::{HashMap, VecDeque};

use valkyria_core::BlockPos;
use valkyria_nbt::commands_and_loot::{BlockLootContext, compute_block_drops};
use valkyria_nbt::ItemStack;

use super::fire_crops::tick_scheduled_fire_updates;
use crate::*;

/// Trigger vanilla `BlockLiquid.triggerMixEffects` (`"random.fizz"` + 8 `SMOKE_LARGE` particles).
fn trigger_fluid_mix_effects(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let pitch = 2.6 + (world.rng.next_float() - world.rng.next_float()) * 0.8;
    broadcast_sound_near(
        players,
        dimension,
        "random.fizz",
        f64::from(pos.x) + 0.5,
        f64::from(pos.y) + 0.5,
        f64::from(pos.z) + 0.5,
        0.5,
        pitch,
    );
    // BlockLiquid uses Math.random for smoke. A local copy avoids advancing
    // the world's simulation RNG and changing the next lava delay.
    let mut particles = world.rng;
    for _ in 0..8 {
        let px = f64::from(pos.x) + particles.next_double();
        let py = f64::from(pos.y) + 1.2;
        let pz = f64::from(pos.z) + particles.next_double();
        broadcast_dim(
            players,
            dimension,
            &pkt_particles(
                12, // SMOKE_LARGE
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
}

/// Vanilla `BlockLiquid.checkForMixing`: Lava (`10|11`) adjacent (UP/N/S/E/W) to Water (`8|9`)
/// converts source -> Obsidian (`49`), flowing -> Cobblestone (`4`) + fizz & smoke.
pub(crate) fn check_lava_mixing_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    let block_state = world.get_block_in_dim(dimension, pos);
    let block_id = block_state >> 4;
    if block_id != 10 && block_id != 11 {
        return false;
    }
    let touches_water = [(0, 1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)]
        .iter()
        .any(|&(dx, dy, dz)| {
            let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
            (0..256).contains(&neighbor_pos.y) && matches!(world.get_block_in_dim(dimension, neighbor_pos) >> 4, 8 | 9)
        });
    if !touches_water {
        return false;
    }
    let meta = block_state & 0x0F;
    let res = if meta == 0 {
        49 << 4 // Obsidian
    } else if meta <= 4 {
        4 << 4 // Cobblestone
    } else {
        return false;
    };
    world.set_block_in_dim(dimension, pos, res);
    broadcast_dim(players, dimension, &pkt_block_change(pos, res));
    trigger_fluid_mix_effects(dimension, pos, world, players);
    true
}

type LiquidChunk = (i32, i32, i32);

/// The per-tick budget is the same for new flows and restored flows. A set
/// keeps duplicate scheduling constant-time when several chunks arrive at once.
#[derive(Default)]
pub(crate) struct FluidTickQueue {
    by_tick: std::collections::BTreeMap<i64, VecDeque<FluidUpdate>>,
    scheduled: std::collections::HashSet<(i32, BlockPos, u16)>,
    activated: std::collections::HashSet<LiquidChunk>,
    deferred: VecDeque<(LiquidChunk, usize)>,
}

impl FluidTickQueue {
    // Leave space for interactions and the next step of a running flow.
    const SCAN_LIMIT: usize = 32_768;

    #[cfg(test)]
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    fn schedule(&mut self, update: FluidUpdate) {
        if self.scheduled.insert((update.dimension, update.pos, update.expected_block_id)) {
            self.by_tick.entry(update.due_tick).or_default().push_back(update);
        }
    }

    fn take_ready(&mut self, now: i64) -> Vec<FluidUpdate> {
        let mut ready = Vec::with_capacity(self.scheduled.len().min(1000));
        while ready.len() < 1000 {
            let Some(mut bucket) = self.by_tick.first_entry() else { break };
            if *bucket.key() > now { break; }
            let n = bucket.get().len().min(1000 - ready.len());
            for event in bucket.get_mut().drain(..n) {
                self.scheduled.remove(&(event.dimension, event.pos, event.expected_block_id));
                ready.push(event);
            }
            if bucket.get().is_empty() {
                bucket.remove();
            }
        }
        ready
    }

    pub(crate) fn forget_column(&mut self, dim: i32, cx: i32, cz: i32) {
        self.activated.remove(&(dim, cx, cz));
        // Pending updates are discarded when due if the chunk is absent.
        // Never generate a previously unloaded chunk just to run its timer.
    }

    fn scan(&mut self, key: LiquidChunk, chunk: &ChunkColumnData, start: usize, now: i64) {
        let (dimension, cx, cz) = key;
        for (index, section) in chunk.sections.iter().enumerate().skip(start >> 12) {
            let Some(section) = section else { continue };
            if section.non_air_count == 0 { continue; }
            let first = start.saturating_sub(index << 12);
            for (offset, &state) in section.states.iter().enumerate().skip(first) {
                let id = state >> 4;
                // WorldGenLiquids runs only the first step of a spring. The
                // source and its outlet are dynamic; still oceans are 9/11.
                if !matches!(id, 8 | 10) { continue; }
                if self.scheduled.len() >= Self::SCAN_LIMIT {
                    self.deferred.push_back((key, (index << 12) + offset));
                    return;
                }
                let pos = BlockPos::new(
                    (cx << 4) + (offset & 15) as i32,
                    ((index << 4) + (offset >> 8)) as i32,
                    (cz << 4) + ((offset >> 4) & 15) as i32,
                );
                self.schedule(FluidUpdate {
                    due_tick: now + liquid_delay(dimension, id == 8),
                    dimension,
                    pos,
                    expected_block_id: id,
                });
            }
        }
    }
}

/// Activate a column on first delivery to a player. Generation for a neighbour
/// lookup or lighting pass must not start another simulation area.
pub(crate) fn activate_chunk_liquids(world: &mut ServerWorld, dim: i32, cx: i32, cz: i32) {
    let key = (dim, cx, cz);
    if world.fluid_queue.activated.insert(key) {
        scan_loaded_liquids(world, key, 0);
    }
}

fn scan_loaded_liquids(world: &mut ServerWorld, key: LiquidChunk, start: usize) {
    let (dim, cx, cz) = key;
    let columns = match dim {
        -1 => &world.nether_chunks,
        1 => &world.end_chunks,
        _ => &world.chunks,
    };
    if let Some(chunk) = columns.get(&(cx, cz)) {
        world.fluid_queue.scan(key, chunk, start, world.world_age);
    } else {
        world.fluid_queue.activated.remove(&key);
    }
}

pub(crate) fn enqueue_fluid_pos_in_dim(dimension: i32, pos: BlockPos, delay: i64, world: &mut ServerWorld) {
    let expected_block_id = world.get_block_in_dim(dimension, pos) >> 4;
    if !matches!(expected_block_id, 8..=11) || world.fluid_queue.scheduled.len() >= 65_536 {
        return;
    }
    world.fluid_queue.schedule(FluidUpdate {
        due_tick: world.world_age + delay,
        dimension,
        pos,
        expected_block_id,
    });
}

// World.notifyNeighborsOfStateChange order determines the order of tied ticks.
const LIQUID_NEIGHBORS: [(i32, i32, i32); 6] = [
    (-1, 0, 0),
    (1, 0, 0),
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
];

fn liquid_delay(dimension: i32, water: bool) -> i64 {
    if water { 5 } else if dimension == -1 { 10 } else { 30 }
}

fn wake_still_liquid(
    dimension: i32,
    pos: BlockPos,
    state: u16,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    if !matches!(state >> 4, 9 | 11) {
        return;
    }
    let flowing = state - (1 << 4);
    world.set_block_in_dim(dimension, pos, flowing);
    broadcast_dim(players, dimension, &pkt_block_change(pos, flowing));
    enqueue_fluid_pos_in_dim(dimension, pos, liquid_delay(dimension, state >> 4 == 9), world);
}

/// A neighboring change wakes still liquids. Flowing cells keep their existing
/// schedule, including the occasional longer delay for weakening lava.
pub(super) fn notify_liquid_neighbors(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    for (dx, dy, dz) in LIQUID_NEIGHBORS {
        let neighbor = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        let state = world.get_block_in_dim(dimension, neighbor);
        if state == 19 << 4 {
            absorb_sponge_water(dimension, neighbor, world, players, next_entity_id);
            continue;
        }
        if matches!(state >> 4, 10 | 11)
            && check_lava_mixing_in_dim(dimension, neighbor, world, players)
        {
            // Newly formed stone also wakes any still liquids touching it.
            for (dx, dy, dz) in LIQUID_NEIGHBORS {
                let adjacent = BlockPos::new(neighbor.x + dx, neighbor.y + dy, neighbor.z + dz);
                let state = world.get_block_in_dim(dimension, adjacent);
                wake_still_liquid(dimension, adjacent, state, world, players);
            }
            continue;
        }
        wake_still_liquid(dimension, neighbor, state, world, players);
    }
}

pub(crate) fn enqueue_neighbor_fluids_in_dim(dimension: i32, pos: BlockPos, world: &mut ServerWorld) {
    for (dx, dy, dz) in LIQUID_NEIGHBORS {
        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if !(0..256).contains(&neighbor_pos.y) {
            continue;
        }
        let id = world.get_block_in_dim(dimension, neighbor_pos) >> 4;
        if matches!(id, 9 | 11) {
            enqueue_fluid_pos_in_dim(dimension, neighbor_pos, liquid_delay(dimension, id == 9), world);
        }
    }
}

/// Vanilla 1.8.9 `BlockDynamicLiquid` washable / non-blocking blocks (`BlockDynamicLiquid.java:183-190`):
/// excludes Pressure Plates (`70|72|147|148` whose materials block movement!), doors, signs, ladders, reeds, portals, full blocks;
/// includes Cocoa (`127`) and Skulls (`144`)!
pub(crate) fn is_fluid_replaceable(block_id: u16) -> bool {
    matches!(
        block_id,
        0 | 6 | 27 | 28 | 30 | 31 | 32 | 37 | 38 | 39 | 40 | 50 | 51 | 55 | 59 | 66 | 69
            | 75 | 76 | 77 | 78 | 93 | 94 | 104 | 105 | 106 | 111 | 115 | 127 | 131 | 132 | 140
            | 141 | 142 | 143 | 144 | 149 | 150 | 157 | 171 | 175
    )
}

/// Drop loot and clean up tile state (`flower_pots`, `skulls`) when fluid washes away a replaceable block.
/// Returns `true` if the washed block was a redstone component requiring `propagate_redstone_in_dim`.
pub(super) fn wash_away_block_for_fluid(
    dimension: i32,
    pos: BlockPos,
    old_state: u16,
    is_water: bool,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    let block_id = old_state >> 4;
    if block_id == 0 {
        return false;
    }
    let meta = (old_state & 0x0F) as u8;
    let popped_pot = if block_id == 140 {
        world.flower_pots.remove(&(dimension as i8, pos))
    } else {
        None
    };
    let popped_skull = if block_id == 144 {
        world.skulls.remove(&(dimension as i8, pos))
    } else {
        None
    };
    if !is_water {
        // Vanilla: Lava destroys plants/torches/crops WITHOUT dropping items!
        trigger_fluid_mix_effects(dimension, pos, world, players);
    } else if world.gamerules.do_tile_drops {
        if let Some((pop_id, pop_dmg)) = popped_pot {
            spawn_dropped_item_at_in_dim(
                dimension,
                f64::from(pos.x) + 0.5,
                f64::from(pos.y) + 0.5,
                f64::from(pos.z) + 0.5,
                ItemStack::new(pop_id, 1, pop_dmg),
                10,
                world,
                players,
                next_entity_id,
            );
        }
        if block_id == 144 {
            let skull_item = skull_drop_item_stack(popped_skull.as_ref());
            spawn_dropped_item_at_in_dim(
                dimension,
                f64::from(pos.x) + 0.5,
                f64::from(pos.y) + 0.5,
                f64::from(pos.z) + 0.5,
                skull_item,
                10,
                world,
                players,
                next_entity_id,
            );
        } else {
            let is_secondary_half = block_id == 175 && (meta & 8) != 0;
            if !is_secondary_half {
                let ctx = BlockLootContext::new(block_id, meta);
                let drops = compute_block_drops(&ctx, &mut world.rng);
                for d in drops.items {
                    spawn_dropped_item_at_in_dim(
                        dimension,
                        f64::from(pos.x) + 0.5,
                        f64::from(pos.y) + 0.5,
                        f64::from(pos.z) + 0.5,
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
    matches!(
        block_id,
        27 | 28 | 55 | 69 | 75 | 76 | 77 | 93 | 94 | 131 | 132 | 143 | 149 | 150 | 157
    )
}

fn is_fluid_blocked(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> bool {
    if !(0..256).contains(&pos.y) {
        return true;
    }
    let block_id = world.get_block_in_dim(dimension, pos) >> 4;
    if block_id == 0 || matches!(block_id, 8..=11) || is_fluid_replaceable(block_id) {
        return false;
    }
    true
}

/// Exact vanilla `BlockDynamicLiquid.func_176374_a` recursive shortest-path slope search (`<= 4` blocks).
fn fluid_slope_distance(
    dimension: i32,
    pos: BlockPos,
    dist: i32,
    from_dir: (i32, i32),
    is_water: bool,
    world: &mut ServerWorld,
) -> i32 {
    let mut best = 1000;
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        if (dx, dz) == from_dir {
            continue;
        }
        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y, pos.z + dz);
        if is_fluid_blocked(dimension, neighbor_pos, world) {
            continue;
        }
        let nst = world.get_block_in_dim(dimension, neighbor_pos);
        let neighbor_id = nst >> 4;
        let same_src = if is_water {
            (neighbor_id == 8 || neighbor_id == 9) && (nst & 0x0F) == 0
        } else {
            (neighbor_id == 10 || neighbor_id == 11) && (nst & 0x0F) == 0
        };
        if same_src {
            continue;
        }
        let below = BlockPos::new(neighbor_pos.x, neighbor_pos.y - 1, neighbor_pos.z);
        if !is_fluid_blocked(dimension, below, world) {
            return dist;
        }
        if dist < 4 {
            let sub = fluid_slope_distance(dimension, neighbor_pos, dist + 1, (-dx, -dz), is_water, world);
            if sub < best {
                best = sub;
            }
        }
    }
    best
}

/// Vanilla `BlockDynamicLiquid.getPossibleFlowDirections`: prefer shortest horizontal path to a drop-off (`<= 4` blocks).
fn get_possible_fluid_flow_dirs(
    dimension: i32,
    pos: BlockPos,
    is_water: bool,
    world: &mut ServerWorld,
) -> Vec<(i32, i32)> {
    let mut best_cost = 1000;
    let mut dirs = Vec::with_capacity(4);
    // The chosen horizontal faces are iterated through EnumSet in declaration order.
    for (dx, dz) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y, pos.z + dz);
        if is_fluid_blocked(dimension, neighbor_pos, world) {
            continue;
        }
        let nst = world.get_block_in_dim(dimension, neighbor_pos);
        let neighbor_id = nst >> 4;
        let same_src = if is_water {
            (neighbor_id == 8 || neighbor_id == 9) && (nst & 0x0F) == 0
        } else {
            (neighbor_id == 10 || neighbor_id == 11) && (nst & 0x0F) == 0
        };
        if same_src {
            continue;
        }
        let below = BlockPos::new(neighbor_pos.x, neighbor_pos.y - 1, neighbor_pos.z);
        let cost = if is_fluid_blocked(dimension, below, world) {
            fluid_slope_distance(dimension, neighbor_pos, 1, (-dx, -dz), is_water, world)
        } else {
            0
        };
        if cost < best_cost {
            dirs.clear();
        }
        if cost <= best_cost {
            dirs.push((dx, dz));
            best_cost = cost;
        }
    }
    dirs
}

/// BlockDynamicLiquid.tryFlowInto: a neighboring stream of the same
/// material changes its own level on its next scheduled tick.
fn flow_into_cell(
    dimension: i32,
    pos: BlockPos,
    flow_id: u16,
    level: u16,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let old = world.get_block_in_dim(dimension, pos);
    let id = old >> 4;
    let water = flow_id == 8;
    if !is_fluid_replaceable(id) && (water || !matches!(id, 8 | 9)) {
        return;
    }
    let redstone = wash_away_block_for_fluid(dimension, pos, old, water, world, players, next_entity_id);
    let state = (flow_id << 4) | level;
    world.set_block_in_dim(dimension, pos, state);
    broadcast_dim(players, dimension, &pkt_block_change(pos, state));
    if water || !check_lava_mixing_in_dim(dimension, pos, world, players) {
        enqueue_fluid_pos_in_dim(dimension, pos, liquid_delay(dimension, water), world);
    }
    notify_liquid_neighbors(dimension, pos, world, players, next_entity_id);
    if id != 0 {
        check_neighbor_support_in_dim(dimension, pos, world, players, next_entity_id);
        if redstone {
            propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
        }
    }
}

pub(crate) fn tick_fluid_queue(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    // Also process due scheduled Fire (`51`) updates every tick!
    tick_scheduled_fire_updates(world, players, next_entity_id);

    // Resume dense columns without stalling a frame or dropping a spring.
    for _ in 0..4 {
        if world.fluid_queue.scheduled.len() >= FluidTickQueue::SCAN_LIMIT { break; }
        let Some((key, start)) = world.fluid_queue.deferred.pop_front() else { break };
        if world.fluid_queue.activated.contains(&key) {
            scan_loaded_liquids(world, key, start);
        }
    }
    if world.fluid_queue.by_tick.is_empty() {
        return;
    }
    let ready = world.fluid_queue.take_ready(world.world_age);
    for upd in ready {
        let dimension = upd.dimension;
        let state = get_loaded_block_in_dim(world, dimension, upd.pos.x, upd.pos.y, upd.pos.z);
        let block_id = state >> 4;
        if block_id != upd.expected_block_id {
            continue;
        }
        let meta = state & 0x0F;

        let is_water = matches!(block_id, 8 | 9);
        let flow_id = if is_water { 8 } else { 10 };
        let static_id = flow_id + 1;
        let step = if is_water || dimension == -1 { 1u16 } else { 2u16 };
        let max_level = 7u16;
        let delay = liquid_delay(dimension, is_water);

        let is_same_fluid = |other_bid: u16| -> bool {
            if is_water {
                other_bid == 8 || other_bid == 9
            } else {
                other_bid == 10 || other_bid == 11
            }
        };

        let mut raw_level: i32 = i32::from(meta);

        // 0. Exact vanilla `BlockDynamicLiquid.updateTick` (`BlockDynamicLiquid.java:29-83`):
        //    updates on ANY `expected != raw_level` (BOTH strengthening `expected < raw_level` AND weakening `expected > raw_level`),
        //    converts settled dynamic fluid (`8`/`10`) -> static (`9`/`11`), and uses `Material.isSolid()` for infinite water!
        if raw_level > 0 {
            let mut adjacent_sources = 0u8;
            let mut min_neighbor: Option<i32> = None;
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let neighbor_pos = BlockPos::new(upd.pos.x + dx, upd.pos.y, upd.pos.z + dz);
                let nst = world.get_block_in_dim(dimension, neighbor_pos);
                let neighbor_id = nst >> 4;
                let nmeta = i32::from(nst & 0x0F);
                if is_same_fluid(neighbor_id) {
                    if nmeta == 0 {
                        adjacent_sources += 1;
                    }
                    let n_lvl = if nmeta >= 8 { 0 } else { nmeta };
                    min_neighbor = Some(min_neighbor.map_or(n_lvl, |m| m.min(n_lvl)));
                }
            }
            let mut expected: i32 = match min_neighbor {
                Some(m) if m + i32::from(step) <= i32::from(max_level) => m + i32::from(step),
                _ => -1,
            };
            if upd.pos.y + 1 < 256 {
                let above_st =
                    world.get_block_in_dim(dimension, BlockPos::new(upd.pos.x, upd.pos.y + 1, upd.pos.z));
                if is_same_fluid(above_st >> 4) {
                    let above_meta = i32::from(above_st & 0x0F);
                    expected = if above_meta >= 8 {
                        above_meta
                    } else {
                        above_meta + 8
                    };
                }
            }
            let below_supports_source = upd.pos.y == 0 || {
                let bpos = BlockPos::new(upd.pos.x, upd.pos.y - 1, upd.pos.z);
                let block_state = world.get_block_in_dim(dimension, bpos);
                let bbid = block_state >> 4;
                valkyria_world::interactions::is_material_solid(block_state)
                    || (is_water && (bbid == 8 || bbid == 9) && (block_state & 0x0F) == 0)
            };
            if is_water && adjacent_sources >= 2 && below_supports_source {
                expected = 0;
            }

            // Vanilla `BlockDynamicLiquid.java:64-66`: receding non-falling lava slows by 4x on 3/4 ticks.
            let sched_delay = if !is_water
                && raw_level < 8
                && expected < 8
                && expected > raw_level
                && world.rng.next_int(4) != 0
            {
                delay * 4
            } else {
                delay
            };

            if expected != raw_level {
                raw_level = expected;
                if expected < 0 {
                    world.set_block_in_dim(dimension, upd.pos, block_states::AIR);
                    broadcast_dim(players, dimension, &pkt_block_change(upd.pos, block_states::AIR));
                } else {
                    let state = (flow_id << 4) | expected as u16;
                    world.set_block_in_dim(dimension, upd.pos, state);
                    broadcast_dim(players, dimension, &pkt_block_change(upd.pos, state));
                    enqueue_fluid_pos_in_dim(dimension, upd.pos, sched_delay, world);
                }
                notify_liquid_neighbors(dimension, upd.pos, world, players, next_entity_id);
            }
        }

        // A settled flowing cell becomes still without notifying its neighbors.
        if block_id == flow_id && raw_level == i32::from(meta) {
            let state = (static_id << 4) | meta;
            world.set_block_in_dim(dimension, upd.pos, state);
            broadcast_dim(players, dimension, &pkt_block_change(upd.pos, state));
            if !is_water && check_lava_mixing_in_dim(dimension, upd.pos, world, players) {
                notify_liquid_neighbors(dimension, upd.pos, world, players, next_entity_id);
            }
        }

        // Downward flow wins, even for a source. The first horizontal spread
        // above a falling column can begin on a later update of the source.
        let below = BlockPos::new(upd.pos.x, upd.pos.y - 1, upd.pos.z);
        let below_id = world.get_block_in_dim(dimension, below) >> 4;
        if !is_water && matches!(below_id, 8 | 9) {
            world.set_block_in_dim(dimension, below, block_states::STONE);
            broadcast_dim(players, dimension, &pkt_block_change(below, block_states::STONE));
            trigger_fluid_mix_effects(dimension, below, world, players);
            notify_liquid_neighbors(dimension, below, world, players, next_entity_id);
            continue;
        }
        if is_fluid_replaceable(below_id) {
            if below.y >= 0 {
                // In 1.8.9 a drained cell still runs the downward check at
                // level -1, so an open cell beneath it receives level 7.
                let level = if raw_level >= 8 { raw_level } else { raw_level + 8 };
                flow_into_cell(dimension, below, flow_id, level as u16, world, players, next_entity_id);
            }
            continue;
        }
        if raw_level < 0 || (raw_level > 0 && !is_fluid_blocked(dimension, below, world)) {
            continue;
        }
        let next = if raw_level >= 8 { 1 } else { raw_level as u16 + step };
        if next <= max_level {
            for (dx, dz) in get_possible_fluid_flow_dirs(dimension, upd.pos, is_water, world) {
                let target = BlockPos::new(upd.pos.x + dx, upd.pos.y, upd.pos.z + dz);
                flow_into_cell(dimension, target, flow_id, next, world, players, next_entity_id);
            }
        }
    }
}

#[cfg(test)]
mod activation_tests {
    use super::*;

    #[test]
    fn dense_chunk_defers_the_remainder_and_preserves_pending_deadlines() {
        let mut column = ChunkColumnData::new(-1, 2);
        let count = FluidTickQueue::SCAN_LIMIT + 11;
        for i in 0..count {
            column.set_block(i & 15, i >> 8, (i >> 4) & 15, (8 << 4) | 1);
        }
        let mut queue = FluidTickQueue::default();
        let key = (0, -1, 2);
        queue.scan(key, &column, 0, 100);
        assert!(queue.take_ready(104).is_empty());
        assert_eq!(queue.scheduled.len(), FluidTickQueue::SCAN_LIMIT);
        let (chunk, resume) = queue.deferred.pop_front().unwrap();
        assert_eq!(chunk, key);
        assert_eq!(resume, FluidTickQueue::SCAN_LIMIT);
        let first = queue.take_ready(105);
        assert_eq!(first.len(), 1000);
        assert_eq!(first[0].pos, BlockPos::new(-16, 0, 32));
        queue.scan(chunk, &column, resume, 105);
        assert!(queue.deferred.is_empty());
        assert_eq!(queue.scheduled.len(), count - first.len());
        let mut consumed = first.len();
        loop {
            let ready = queue.take_ready(109);
            if ready.is_empty() { break; }
            assert!(ready.len() <= 1000);
            consumed += ready.len();
        }
        assert_eq!(consumed, FluidTickQueue::SCAN_LIMIT);
        assert_eq!(queue.take_ready(110).len(), 11);
        assert!(queue.scheduled.is_empty() && queue.by_tick.is_empty());
    }
}
