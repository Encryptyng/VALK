use std::collections::{HashMap, HashSet};

use valkyria_core::BlockPos;
use valkyria_nbt::commands_and_loot::{BlockLootContext, compute_block_drops};
use valkyria_nbt::ItemStack;
use valkyria_world::wave6_mechanics::{
    fire_encouragement_and_flammability, is_farmland_hydrated,
};

use crate::*;

/// Schedule a vanilla 1.8.9 `BlockFire` update in `30 + rng.next_int(10)` ticks (deduplicated).
pub(crate) fn schedule_fire_update_in_dim(dimension: i32, pos: BlockPos, world: &mut ServerWorld) {
    if world
        .scheduled_updates
        .iter()
        .any(|u| u.dimension == dimension && u.pos == pos && u.expected_block_id == 51)
    {
        return;
    }
    let delay = 30 + i64::from(world.rng.next_int(10));
    world.scheduled_updates.push(ScheduledBlockUpdate {
        due_tick: world.world_age + delay,
        priority: 0,
        dimension: dimension,
        pos,
        expected_block_id: 51,
        new_state: 51 << 4,
        click_sound: false,
    });
}

/// Process due scheduled Fire (`51`) updates every tick (before generic `tick_scheduled_updates`),
/// allowing fire to burn TNT into `PrimedTnt` and re-schedule itself every `30..40` ticks!
pub(super) fn tick_scheduled_fire_updates(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let world_age = world.world_age;
    let mut due_fires: Vec<(i32, BlockPos)> = Vec::new();
    let mut idx = 0;
    while idx < world.scheduled_updates.len() {
        if world.scheduled_updates[idx].expected_block_id == 51
            && world.scheduled_updates[idx].due_tick <= world_age
        {
            let upd = world.scheduled_updates.swap_remove(idx);
            due_fires.push((upd.dimension, upd.pos));
        } else {
            idx += 1;
        }
    }
    for (dim, pos) in due_fires {
        if (world.get_block_in_dim(dim, pos) >> 4) == 51 {
            tick_fire_block_in_dim(dim, pos, world, players, Some(next_entity_id));
        }
    }
}


/// Get the shared climate record without loading world-generation settings.
pub(crate) fn biome_info_at_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
) -> &'static valkyria_core::biomes::Biome {
    use valkyria_core::biomes::{biome, ids};

    let id = match dimension {
        -1 => ids::HELL,
        1 => ids::SKY,
        _ => {
            let chunk_pos = pos.chunk_pos();
            let lx = pos.x.rem_euclid(16) as usize;
            let lz = pos.z.rem_euclid(16) as usize;
            world.get_or_generate_chunk_in_dim(0, chunk_pos.x, chunk_pos.z).biomes[(lz << 4) | lx]
        }
    };
    biome(id)
}

/// Exact vanilla `Chunk.getPrecipitationHeight`: lowest Y strictly above the highest block whose
/// material either blocks movement OR is a liquid (`8..=11`).
pub(crate) fn precipitation_height_at_in_dim(
    dimension: i32,
    x: i32,
    z: i32,
    world: &mut ServerWorld,
) -> i32 {
    for y in (0..256).rev() {
        let block_state = world.get_block_in_dim(dimension, BlockPos::new(x, y, z));
        let block_id = block_state >> 4;
        if block_id != 0
            && (matches!(block_id, 8..=11)
                || valkyria_world::interactions::is_material_blocks_movement(block_state))
        {
            return y + 1;
        }
    }
    0
}

/// Exact vanilla `World.isRainingAt(BlockPos)` (`World.java:2276-2290`):
/// Overworld raining/thundering, `pos.y >= precipitationHeight`, `biome.canRain()`, and `temp >= 0.15F`.
pub(crate) fn is_raining_at_in_dim(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> bool {
    if dimension != 0 || world.weather == WeatherKind::Clear || !(0..256).contains(&pos.y) {
        return false;
    }
    if pos.y < precipitation_height_at_in_dim(dimension, pos.x, pos.z, world) {
        return false;
    }
    let info = biome_info_at_in_dim(dimension, pos, world);
    info.can_rain() && info.temperature_at_height(pos.y) >= 0.15
}

/// Exact vanilla `BlockFire.canDie(World, BlockPos)` (`BlockFire.java:227-233`):
/// true if rain is hitting `pos` OR any of its 4 horizontal neighbors!
fn can_fire_die_in_rain_in_dim(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> bool {
    is_raining_at_in_dim(dimension, pos, world)
        || is_raining_at_in_dim(dimension, BlockPos::new(pos.x - 1, pos.y, pos.z), world)
        || is_raining_at_in_dim(dimension, BlockPos::new(pos.x + 1, pos.y, pos.z), world)
        || is_raining_at_in_dim(dimension, BlockPos::new(pos.x, pos.y, pos.z - 1), world)
        || is_raining_at_in_dim(dimension, BlockPos::new(pos.x, pos.y, pos.z + 1), world)
}

/// Execute one vanilla 1.8.9 `BlockFire.updateTick` (`BlockFire.java:145-269`) at `pos` in `dim`:
/// validates `canPlaceBlockAt`, checks `canDie` rain + `biome.canRain()` across `pos` & 4 horizontal neighbors,
/// applies high-humidity modifier (`-50` burn denominator, `/2` spread chance), blocks flame/spread in rain,
/// ignites TNT into `PrimedTnt`, calls `on_block_changed_in_dim` when burning blocks away, and re-schedules in `30..40` ticks!
fn tick_fire_block_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    mut next_entity_id: Option<&mut i32>,
) {
    if !world.gamerules.do_fire_tick {
        return;
    }
    let block_state = world.get_block_in_dim(dimension, pos);
    if (block_state >> 4) != 51 {
        return;
    }
    let age = block_state & 0x0F;

    let below_state = if pos.y > 0 {
        world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y - 1, pos.z))
    } else {
        0
    };
    let below_id = below_state >> 4;
    let solid_top_below = pos.y > 0 && is_solid_top_surface(below_state);
    let below_is_flammable = fire_encouragement_and_flammability(below_id).0 > 0;
    // Vanilla `BlockFire.java:150-153`: Netherrack everywhere, AND Bedrock in The End (`dim == 1`)!
    let infinite_burn = below_id == 87 || (dimension == 1 && below_id == 7);

    let mut has_flammable_neighbor = false;
    for (dx, dy, dz) in [
        (1, 0, 0),
        (-1, 0, 0),
        (0, 1, 0),
        (0, -1, 0),
        (0, 0, 1),
        (0, 0, -1),
    ] {
        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if (0..256).contains(&neighbor_pos.y) {
            let neighbor_id = world.get_block_in_dim(dimension, neighbor_pos) >> 4;
            if fire_encouragement_and_flammability(neighbor_id).0 > 0 {
                has_flammable_neighbor = true;
                break;
            }
        }
    }

    // Vanilla `BlockFire.java:145-147`: `canPlaceBlockAt` check at start of `updateTick`.
    if !solid_top_below && !has_flammable_neighbor {
        world.set_block_in_dim(dimension, pos, block_states::AIR);
        broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
        return;
    }

    // Vanilla `BlockFire.java:155`: extinguish non-infinite fire when `canDie` (rain at `pos` or 4 horizontal neighbors, respecting `biome.canRain()`!).
    if !infinite_burn && can_fire_die_in_rain_in_dim(dimension, pos, world) {
        world.set_block_in_dim(dimension, pos, block_states::AIR);
        broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
        return;
    }

    // Vanilla `BlockFire.java:158-164`: age fire by `nextInt(3) / 2` (capped at 15) and re-schedule.
    if age < 15 {
        let next_age = (age + (world.rng.next_int(3) / 2) as u16).min(15);
        let new_state = (51 << 4) | next_age;
        world.set_block_in_dim(dimension, pos, new_state);
    }

    // Vanilla `BlockFire.java:165-178`: early extinguish when no flammable neighbors or age == 15.
    if !infinite_burn {
        if !has_flammable_neighbor {
            if !solid_top_below || age > 3 {
                world.set_block_in_dim(dimension, pos, block_states::AIR);
                broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
            } else {
                schedule_fire_update_in_dim(dimension, pos, world);
            }
            return;
        }
        if !below_is_flammable && age == 15 && world.rng.next_int(4) == 0 {
            world.set_block_in_dim(dimension, pos, block_states::AIR);
            broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
            return;
        }
    }

    schedule_fire_update_in_dim(dimension, pos, world);

    // High-humidity biome modifier (`BlockFire.java:180-191, 206-208`): `-50` burn denominator, `/2` spread chance!
    let high_humidity = biome_info_at_in_dim(dimension, pos, world).is_high_humidity();
    let humidity_adj: i32 = if high_humidity { -50 } else { 0 };

    // 1. Try burning adjacent flammable blocks directly (`BlockFire.catchOnFire`, `BlockFire.java:186-191, 250-269`).
    for (dx, dy, dz) in [
        (1, 0, 0),
        (-1, 0, 0),
        (0, -1, 0),
        (0, 1, 0),
        (0, 0, -1),
        (0, 0, 1),
    ] {
        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if !(0..256).contains(&neighbor_pos.y) {
            continue;
        }
        let neighbor_id = world.get_block_in_dim(dimension, neighbor_pos) >> 4;
        let (_, flam) = fire_encouragement_and_flammability(neighbor_id);
        if flam > 0 {
            let base_chance = if dy != 0 { 250 } else { 300 };
            let chance = (base_chance + humidity_adj).max(1) as u32;
            if world.rng.next_int(chance) < u32::from(flam) {
                // Exact vanilla `BlockFire.catchOnFire` (`BlockFire.java:254-267`):
                // first roll Fire-vs-Air replacement (even for TNT!), THEN spawn PrimedTnt if `nbid == 46`!
                let next_st = if world.rng.next_int(u32::from(age) + 10) < 5
                    && !is_raining_at_in_dim(dimension, neighbor_pos, world)
                {
                    (51 << 4) | (age + (world.rng.next_int(5) as u16) / 4).min(15)
                } else {
                    block_states::AIR
                };
                world.set_block_in_dim(dimension, neighbor_pos, next_st);
                broadcast_dim(players, dimension, &pkt_block_change(neighbor_pos, next_st));
                if (next_st >> 4) == 51 {
                    schedule_fire_update_in_dim(dimension, neighbor_pos, world);
                }
                if let Some(ref mut neid) = next_entity_id {
                    if neighbor_id == 46 {
                        spawn_primed_tnt_in_dim(dimension, neighbor_pos, 80, world, players, neid);
                    }
                    on_block_changed_in_dim(dimension, neighbor_pos, world, players, neid);
                }
            }
        }
    }

    // 2. Spread fire into nearby air blocks touching flammable blocks (`BlockFire.java:193-222`).
    for dx in -1..=1 {
        for dz in -1..=1 {
            for dy in -1..=4 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                let var13: u32 = if dy > 1 {
                    100 + ((dy - 1) as u32) * 100
                } else {
                    100
                };
                let tp = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
                if !(1..255).contains(&tp.y) || (world.get_block_in_dim(dimension, tp) >> 4) != 0 {
                    continue;
                }
                let mut max_enc = 0u8;
                for (ax, ay, az) in [
                    (1, 0, 0),
                    (-1, 0, 0),
                    (0, 1, 0),
                    (0, -1, 0),
                    (0, 0, 1),
                    (0, 0, -1),
                ] {
                    let ap = BlockPos::new(tp.x + ax, tp.y + ay, tp.z + az);
                    if (0..256).contains(&ap.y) {
                        let abid = world.get_block_in_dim(dimension, ap) >> 4;
                        let (enc, _) = fire_encouragement_and_flammability(abid);
                        max_enc = max_enc.max(enc);
                    }
                }
                if max_enc > 0 {
                    let mut spread_chance =
                        (u32::from(max_enc) + 40 + u32::from(world.config.difficulty) * 7)
                            / (u32::from(age) + 30);
                    if high_humidity {
                        spread_chance /= 2;
                    }
                    if spread_chance > 0
                        && world.rng.next_int(var13) <= spread_chance
                        && !can_fire_die_in_rain_in_dim(dimension, tp, world)
                    {
                        let fire_age = (age + (world.rng.next_int(5) as u16) / 4).min(15);
                        let fs = (51 << 4) | fire_age;
                        world.set_block_in_dim(dimension, tp, fs);
                        broadcast_dim(players, dimension, &pkt_block_change(tp, fs));
                        schedule_fire_update_in_dim(dimension, tp, world);
                    }
                }
            }
        }
    }
}

/// Vanilla 1.8.9 `BlockCrops.getGrowthChance` (`BlockCrops.java:57-99`), shared by Wheat,
/// Carrots, Potatoes, Pumpkin Stem, and Melon Stem.
fn crop_growth_chance_in_dim(
    dimension: i32,
    crop_bid: u16,
    pos: BlockPos,
    world: &mut ServerWorld,
) -> f32 {
    let mut chance: f32 = 1.0;
    let below_y = pos.y - 1;
    if below_y >= 0 {
        for dx in -1..=1 {
            for dz in -1..=1 {
                let mut f: f32 = 0.0;
                let block_state = world.get_block_in_dim(dimension, BlockPos::new(pos.x + dx, below_y, pos.z + dz));
                if (block_state >> 4) == 60 {
                    f = 1.0;
                    if (block_state & 0x0F) > 0 {
                        f = 3.0;
                    }
                }
                if dx != 0 || dz != 0 {
                    f /= 4.0;
                }
                chance += f;
            }
        }
    }

    let north = BlockPos::new(pos.x, pos.y, pos.z - 1);
    let south = BlockPos::new(pos.x, pos.y, pos.z + 1);
    let west = BlockPos::new(pos.x - 1, pos.y, pos.z);
    let east = BlockPos::new(pos.x + 1, pos.y, pos.z);
    let same_ew = (world.get_block_in_dim(dimension, west) >> 4) == crop_bid
        || (world.get_block_in_dim(dimension, east) >> 4) == crop_bid;
    let same_ns = (world.get_block_in_dim(dimension, north) >> 4) == crop_bid
        || (world.get_block_in_dim(dimension, south) >> 4) == crop_bid;
    if same_ew && same_ns {
        chance /= 2.0;
    } else {
        let same_diag =
            (world.get_block_in_dim(dimension, BlockPos::new(pos.x - 1, pos.y, pos.z - 1)) >> 4)
                == crop_bid
                || (world.get_block_in_dim(dimension, BlockPos::new(pos.x + 1, pos.y, pos.z - 1)) >> 4)
                    == crop_bid
                || (world.get_block_in_dim(dimension, BlockPos::new(pos.x + 1, pos.y, pos.z + 1)) >> 4)
                    == crop_bid
                || (world.get_block_in_dim(dimension, BlockPos::new(pos.x - 1, pos.y, pos.z + 1)) >> 4)
                    == crop_bid;
        if same_diag {
            chance /= 2.0;
        }
    }

    chance
}

/// A loaded crop may have lost its support while its chunk was inactive.
/// Use ordinary block drops and the same neighbour notification as a broken plant.
fn drop_unsupported_plant(
    dimension: i32,
    pos: BlockPos,
    state: u16,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: Option<&mut i32>,
) {
    let block = state >> 4;
    let ctx = BlockLootContext::new(block, (state & 15) as u8).with_explosion(true);
    // BlockStem calls the base drop chance roll before its three seed rolls.
    // These consume RNG even when doTileDrops prevents spawning item entities.
    if matches!(block, 104 | 105) {
        world.rng.next_float();
    }
    let drops = compute_block_drops(&ctx, &mut world.rng);
    world.set_block_in_dim(dimension, pos, block_states::AIR);
    broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
    if let Some(next) = next_entity_id {
        if world.gamerules.do_tile_drops {
            for drop in drops.items {
                spawn_dropped_item_at_in_dim(
                    dimension,
                    f64::from(pos.x) + 0.5,
                    f64::from(pos.y) + 0.5,
                    f64::from(pos.z) + 0.5,
                    ItemStack::new(drop.item_id, drop.count, drop.metadata),
                    10,
                    world,
                    players,
                    next,
                );
            }
        }
        on_block_changed_in_dim(dimension, pos, world, players, next);
    }
}

/// Apply one vanilla random block tick to `pos` in `dim` (crops, reeds, cactus, saplings, leaves decay,
/// ice/snow melt, lit redstone ore un-lighting, static lava ignition, grass/mycelium spread & death).
#[cfg(test)]
pub(crate) fn apply_random_block_tick(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    apply_random_block_tick_with_drops(dimension, pos, world, players, None);
}

pub(crate) fn apply_random_block_tick_with_drops(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    mut next_entity_id: Option<&mut i32>,
) {
    let st = world.get_block_in_dim(dimension, pos);
    let block_id = st >> 4;
    let meta = st & 0x0F;
    if matches!(block_id, 59 | 83 | 104 | 105 | 127 | 141 | 142)
        && !can_block_stay_in_dim(dimension, pos, st, world)
    {
        drop_unsupported_plant(dimension, pos, st, world, players, next_entity_id.as_deref_mut());
        // BlockStem still executes its growth roll on the original state after
        // BlockBush.checkAndDropBlock, even if the stem has just been removed.
        if !matches!(block_id, 104 | 105) {
            return;
        }
    }
    match block_id {
        // Wheat (59), Carrots (141), Potatoes (142): `BlockBush.checkAndDropBlock` + growth when light >= 9 above (`BlockCrops.updateTick`)
        59 | 141 | 142 => {
            if meta < 7 {
                let above = BlockPos::new(pos.x, pos.y + 1, pos.z);
                if local_combined_light_at(dimension, above, world) >= 9 {
                    let chance = crop_growth_chance_in_dim(dimension, block_id, pos, world);
                    if world.rng.next_int((25.0 / chance) as u32 + 1) == 0 {
                        let ns = (block_id << 4) | (meta + 1);
                        world.set_block_in_dim(dimension, pos, ns);
                        broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                    }
                }
            }
        }
        // Pumpkin Stem (104) & Melon Stem (105): grow age `0..7` and spawn adjacent Pumpkin (86) / Melon (103) (`BlockStem.updateTick`)!
        104 | 105 => {
            let above = BlockPos::new(pos.x, pos.y + 1, pos.z);
            if local_combined_light_at(dimension, above, world) >= 9 {
                let chance = crop_growth_chance_in_dim(dimension, block_id, pos, world);
                if world.rng.next_int((25.0 / chance) as u32 + 1) == 0 {
                    if meta < 7 {
                        let ns = (block_id << 4) | (meta + 1);
                        world.set_block_in_dim(dimension, pos, ns);
                        broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                    } else {
                        let fruit_id = if block_id == 104 { 86u16 } else { 103u16 };
                        // EnumFacing.Plane.HORIZONTAL.random indexes north, east, south, west.
                        let dirs = [(0, -1), (1, 0), (0, 1), (-1, 0)];
                        let already_has_fruit = dirs.iter().any(|&(dx, dz)| {
                            let neighbor_pos = BlockPos::new(pos.x + dx, pos.y, pos.z + dz);
                            (world.get_block_in_dim(dimension, neighbor_pos) >> 4) == fruit_id
                        });
                        if !already_has_fruit {
                            let (dx, dz) = dirs[world.rng.next_int(4) as usize];
                            let target = BlockPos::new(pos.x + dx, pos.y, pos.z + dz);
                            let below = BlockPos::new(target.x, target.y - 1, target.z);
                            if target.y > 0
                                && (world.get_block_in_dim(dimension, target) >> 4) == 0
                                && matches!(world.get_block_in_dim(dimension, below) >> 4, 2 | 3 | 60)
                            {
                                // A naturally grown pumpkin uses BlockPumpkin's north-facing default.
                                let fruit_st = (fruit_id << 4) | if fruit_id == 86 { 2 } else { 0 };
                                world.set_block_in_dim(dimension, target, fruit_st);
                                broadcast_dim(players, dimension, &pkt_block_change(target, fruit_st));
                                // Revert Farmland (`60`) below fruit to Dirt (`3`) (`BlockFarmland.onNeighborBlockChange`)!
                                if (world.get_block_in_dim(dimension, below) >> 4) == 60 {
                                    world.set_block_in_dim(dimension, below, block_states::DIRT);
                                    broadcast_dim(players, dimension, &pkt_block_change(below, block_states::DIRT));
                                }
                                if let Some(ref mut neid) = next_entity_id {
                                    on_block_changed_in_dim(dimension, target, world, players, neid);
                                }
                            }
                        }
                    }
                }
            }
        }
        // Cocoa (127): grow stage `0 -> 1 -> 2` (`BlockCocoa.updateTick`: 1/5 chance per random tick)
        127 if (meta >> 2) < 2 => {
            if world.rng.next_int(5) == 0 {
                let ns = (127 << 4) | (meta + 4);
                world.set_block_in_dim(dimension, pos, ns);
                broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
            }
        }
        // Nether Wart (115): `BlockNetherWart.updateTick` (`rng.nextInt(10) == 0`)
        115 => {
            // BlockNetherWart checks the soil after potentially maturing.
            let mut current = st;
            if meta < 3 && world.rng.next_int(10) == 0 {
                current = (115 << 4) | (meta + 1);
                world.set_block_in_dim(dimension, pos, current);
                broadcast_dim(players, dimension, &pkt_block_change(pos, current));
            }
            if !can_block_stay_in_dim(dimension, pos, current, world) {
                drop_unsupported_plant(dimension, pos, current, world, players, next_entity_id);
            }
        }
        // Sugar Cane (83) & Cactus (81) grow up to 3 blocks tall
        83 | 81 => {
            let above = BlockPos::new(pos.x, pos.y + 1, pos.z);
            if above.y < 256 && (world.get_block_in_dim(dimension, above) >> 4) == 0 {
                let mut height = 1;
                while height < 3
                    && pos.y >= height
                    && (world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y - height, pos.z))
                        >> 4)
                        == block_id
                {
                    height += 1;
                }
                if height < 3 {
                    if meta >= 15 {
                        let ns_above = block_id << 4;
                        let ns_cur = block_id << 4;
                        world.set_block_in_dim(dimension, pos, ns_cur);
                        broadcast_dim(players, dimension, &pkt_block_change(pos, ns_cur));
                        if block_id == 81 && !can_block_stay_in_dim(dimension, above, ns_above, world) {
                            // Cactus grew next to solid block -> pops immediately & drops cactus item + notifies neighbors (`BlockCactus.updateTick`)!
                            broadcast_effect_near(players, dimension, EFFECT_BLOCK_BREAK, above, 81);
                            if let Some(ref mut neid) = next_entity_id {
                                if world.gamerules.do_tile_drops {
                                    spawn_dropped_item_at_in_dim(
                                        dimension,
                                        f64::from(above.x) + 0.5,
                                        f64::from(above.y) + 0.5,
                                        f64::from(above.z) + 0.5,
                                        ItemStack::new(81, 1, 0),
                                        10,
                                        world,
                                        players,
                                        neid,
                                    );
                                }
                                on_block_changed_in_dim(dimension, above, world, players, neid);
                            }
                        } else {
                            world.set_block_in_dim(dimension, above, ns_above);
                            broadcast_dim(players, dimension, &pkt_block_change(above, ns_above));
                        }
                    } else {
                        let ns = (block_id << 4) | (meta + 1);
                        world.set_block_in_dim(dimension, pos, ns);
                        world.mark_chunk_dirty_at(dimension as i8, pos);
                    }
                }
            }
        }
        // Sapling (6) -> stage bit 8 -> grow species tree (requires light >= 9 above, `BlockSapling.updateTick`)!
        6 => {
            let above = BlockPos::new(pos.x, pos.y + 1, pos.z);
            if local_combined_light_at(dimension, above, world) >= 9 && world.rng.next_int(7) == 0 {
                if (meta & 8) == 0 {
                    let ns = (6 << 4) | (meta | 8);
                    world.set_block_in_dim(dimension, pos, ns);
                } else {
                    grow_sapling_tree(dimension, pos, meta & 7, world, players);
                }
            }
        }
        // Leaves (18, 161) Decay (`BlockLeaves.updateTick`, `BlockLeaves.java:51-129`):
        // only checks when `DECAYABLE` (`meta & 4 == 0`) AND `CHECK_DECAY` (`meta & 8 != 0`);
        // if a Log (`17 | 162`) is reachable within 4 leaf steps, silently clears `CHECK_DECAY` (`flag 4`),
        // otherwise decays, drops saplings/apples, and `set_block_in_dim` marks `±1` neighbor leaves `CHECK_DECAY`!
        18 | 161 if (meta & 4) == 0 && (meta & 8) != 0 => {
            let mut visited: HashSet<BlockPos> = HashSet::new();
            let mut q: VecDeque<(BlockPos, u8)> = VecDeque::new();
            visited.insert(pos);
            q.push_back((pos, 0));
            let mut found_log = false;
            while let Some((cur, d)) = q.pop_front() {
                if d >= 4 {
                    continue;
                }
                for (dx, dy, dz) in [
                    (1, 0, 0),
                    (-1, 0, 0),
                    (0, 1, 0),
                    (0, -1, 0),
                    (0, 0, 1),
                    (0, 0, -1),
                ] {
                    let neighbor_pos = BlockPos::new(cur.x + dx, cur.y + dy, cur.z + dz);
                    if !(0..256).contains(&neighbor_pos.y) || !visited.insert(neighbor_pos) {
                        continue;
                    }
                    let neighbor_id = world.get_block_in_dim(dimension, neighbor_pos) >> 4;
                    if neighbor_id == 17 || neighbor_id == 162 {
                        found_log = true;
                        break;
                    } else if neighbor_id == 18 || neighbor_id == 161 {
                        q.push_back((neighbor_pos, d + 1));
                    }
                }
                if found_log {
                    break;
                }
            }
            if found_log {
                world.set_block_in_dim(dimension, pos, (block_id << 4) | (meta & !8));
            } else {
                world.set_block_in_dim(dimension, pos, block_states::AIR);
                broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
                if let Some(ref mut neid) = next_entity_id {
                    if world.gamerules.do_tile_drops {
                        let ctx = BlockLootContext::new(block_id, meta as u8);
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
                                neid,
                            );
                        }
                    }
                    on_block_changed_in_dim(dimension, pos, world, players, neid);
                }
            }
        }
        // Ice (79) melt under block light (`BlockIce.updateTick`: block_light > 11 - lightOpacity(3) = 8)
        79 => {
            if local_block_light_at(dimension, pos, world) > 8 {
                let ns = if dimension == -1 {
                    block_states::AIR
                } else {
                    9 << 4
                };
                world.set_block_in_dim(dimension, pos, ns);
                broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                if ns != block_states::AIR {
                    enqueue_fluid_pos_in_dim(dimension, pos, 5, world);
                }
            }
        }
        // Snow Layer (78) melt under block light (`BlockSnow.updateTick`: block_light > 11)
        78 => {
            if local_block_light_at(dimension, pos, world) > 11 {
                world.set_block_in_dim(dimension, pos, block_states::AIR);
                broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
            }
        }
        // Lit Redstone Ore (74 -> 73) un-lighting (`BlockRedstoneOre.updateTick`)
        74 => {
            let ns = 73 << 4;
            world.set_block_in_dim(dimension, pos, ns);
            broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
        }
        // Static Lava (11) random-tick fire ignition (`BlockStaticLiquid.java:30-77`)
        11 => {
            if world.gamerules.do_fire_tick {
                let steps = world.rng.next_int(3);
                if steps > 0 {
                    let mut cur = pos;
                    for _ in 0..steps {
                        let nx = cur.x + (world.rng.next_int(3) as i32) - 1;
                        let ny = cur.y + 1;
                        let nz = cur.z + (world.rng.next_int(3) as i32) - 1;
                        cur = BlockPos::new(nx, ny, nz);
                        if !(1..255).contains(&cur.y) {
                            break;
                        }
                        let cbid = world.get_block_in_dim(dimension, cur) >> 4;
                        if cbid == 0 {
                            let has_flam = [
                                (1, 0, 0),
                                (-1, 0, 0),
                                (0, 1, 0),
                                (0, -1, 0),
                                (0, 0, 1),
                                (0, 0, -1),
                            ]
                            .iter()
                            .any(|&(ax, ay, az)| {
                                let ap = BlockPos::new(cur.x + ax, cur.y + ay, cur.z + az);
                                (0..256).contains(&ap.y)
                                    && fire_encouragement_and_flammability(
                                        world.get_block_in_dim(dimension, ap) >> 4,
                                    )
                                    .0 > 0
                            });
                            if has_flam {
                                let fs = 51 << 4;
                                world.set_block_in_dim(dimension, cur, fs);
                                broadcast_dim(players, dimension, &pkt_block_change(cur, fs));
                                schedule_fire_update_in_dim(dimension, cur, world);
                                break;
                            }
                        } else if valkyria_world::interactions::is_material_blocks_movement(
                            cbid << 4,
                        ) {
                            break;
                        }
                    }
                } else {
                    for _ in 0..3 {
                        let nx = pos.x + (world.rng.next_int(3) as i32) - 1;
                        let nz = pos.z + (world.rng.next_int(3) as i32) - 1;
                        let side = BlockPos::new(nx, pos.y, nz);
                        let above = BlockPos::new(nx, pos.y + 1, nz);
                        if (1..255).contains(&above.y)
                            && (world.get_block_in_dim(dimension, above) >> 4) == 0
                            && fire_encouragement_and_flammability(
                                world.get_block_in_dim(dimension, side) >> 4,
                            )
                            .0 > 0
                        {
                            let fs = 51 << 4;
                            world.set_block_in_dim(dimension, above, fs);
                            broadcast_dim(players, dimension, &pkt_block_change(above, fs));
                            schedule_fire_update_in_dim(dimension, above, world);
                        }
                    }
                }
            }
        }
        // Farmland (60): hydrate `0 -> 7` if water nearby (`is_farmland_hydrated`) OR raining & `biome.canRain()`
        // (`BlockFarmland.java:46`), else dry out / revert unplanted to Dirt (`3`)!
        60 => {
            let rain_hydrated = pos.y + 1 < 256
                && is_raining_at_in_dim(dimension, BlockPos::new(pos.x, pos.y + 1, pos.z), world);
            if rain_hydrated || is_farmland_hydrated(pos, |p| world.get_block_in_dim(dimension, p)) {
                if meta < 7 {
                    let ns = (60 << 4) | 7;
                    world.set_block_in_dim(dimension, pos, ns);
                    broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                }
            } else if meta > 0 {
                let ns = (60 << 4) | (meta - 1);
                world.set_block_in_dim(dimension, pos, ns);
                broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
            } else {
                let above_id = if pos.y + 1 < 256 {
                    world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y + 1, pos.z)) >> 4
                } else {
                    0
                };
                if !matches!(above_id, 59 | 104 | 105 | 141 | 142) {
                    world.set_block_in_dim(dimension, pos, block_states::DIRT);
                    broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::DIRT));
                    if let Some(neid) = next_entity_id {
                        on_block_changed_in_dim(dimension, pos, world, players, neid);
                    }
                }
            }
        }
        // Fire (51)
        51 => {
            tick_fire_block_in_dim(dimension, pos, world, players, next_entity_id.as_deref_mut());
        }
        // Grass (2) & Mycelium (110): die to Dirt under dark opaque blocks (`light < 4 && opacity > 2`),
        // or spread to adjacent Dirt (`3:0`) when light above >= 9 using true chunk light nibbles!
        2 | 110 => {
            let above_pos = BlockPos::new(pos.x, pos.y + 1, pos.z);
            let above_id = if above_pos.y < 256 {
                world.get_block_in_dim(dimension, above_pos) >> 4
            } else {
                0
            };
            let above_light = local_combined_light_at(dimension, above_pos, world);
            if above_light < 4 && block_light_opacity(above_id) > 2 {
                world.set_block_in_dim(dimension, pos, block_states::DIRT);
                broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::DIRT));
                return;
            }
            if above_light >= 9 {
                for _ in 0..4 {
                    let dx = (world.rng.next_int(3) as i32) - 1;
                    let dy = (world.rng.next_int(5) as i32) - 3;
                    let dz = (world.rng.next_int(3) as i32) - 1;
                    let tp = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
                    if !(0..255).contains(&tp.y) {
                        continue;
                    }
                    let tst = world.get_block_in_dim(dimension, tp);
                    if tst == block_states::DIRT {
                        let t_above = BlockPos::new(tp.x, tp.y + 1, tp.z);
                        let t_above_id = world.get_block_in_dim(dimension, t_above) >> 4;
                        if block_light_opacity(t_above_id) <= 2
                            && local_combined_light_at(dimension, t_above, world) >= 4
                        {
                            let spread_st = block_id << 4;
                            world.set_block_in_dim(dimension, tp, spread_st);
                            broadcast_dim(players, dimension, &pkt_block_change(tp, spread_st));
                        }
                    }
                }
            }
        }
        // Vine (106): exact vanilla `BlockVine.updateTick` (`BlockVine.java:190-285`)
        // Meta bits: SOUTH(1, +Z), WEST(2, -X), NORTH(4, -Z), EAST(8, +X).
        106 => {
            if world.rng.next_int(4) == 0 {
                let mut limit = 5i32;
                let mut crowded = false;
                'vine_count: for dx in -4..=4 {
                    for dz in -4..=4 {
                        for dy in -1..=1 {
                            let candidate_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
                            if (0..256).contains(&candidate_pos.y)
                                && (world.get_block_in_dim(dimension, candidate_pos) >> 4) == 106
                            {
                                limit -= 1;
                                if limit <= 0 {
                                    crowded = true;
                                    break 'vine_count;
                                }
                            }
                        }
                    }
                }
                let vine_can_place_on = |st: u16| -> bool {
                    let b = st >> 4;
                    b != 0
                        && (is_solid_support_block(st) || matches!(b, 18 | 161))
                        && valkyria_world::interactions::is_material_blocks_movement(st)
                };
                // Horizontal facing table: (meta_bit, dx, dz, rotate_y_idx, rotate_y_ccw_idx, opp_bit)
                // Index: 0=SOUTH(+Z, bit 1), 1=WEST(-X, bit 2), 2=NORTH(-Z, bit 4), 3=EAST(+X, bit 8)
                const H_DIRS: [(u16, i32, i32, usize, usize, u16); 4] = [
                    (1, 0, 1, 1, 3, 4),  // SOUTH: rotY=WEST(1), rotYCCW=EAST(3), opp=NORTH(4)
                    (2, -1, 0, 2, 0, 8), // WEST:  rotY=NORTH(2), rotYCCW=SOUTH(0), opp=EAST(8)
                    (4, 0, -1, 3, 1, 1), // NORTH: rotY=EAST(3), rotYCCW=WEST(1), opp=SOUTH(1)
                    (8, 1, 0, 0, 2, 2),  // EAST:  rotY=SOUTH(0), rotYCCW=NORTH(2), opp=WEST(2)
                ];
                // Vanilla `EnumFacing.random(rand)` picks uniformly from 6 directions: 0=DOWN, 1=UP, 2=NORTH, 3=SOUTH, 4=WEST, 5=EAST
                let dir_idx = world.rng.next_int(6);
                let above = BlockPos::new(pos.x, pos.y + 1, pos.z);
                if dir_idx == 1 && pos.y < 255 && (world.get_block_in_dim(dimension, above) >> 4) == 0 {
                    if !crowded {
                        let mut new_meta = meta;
                        for &(bit, dx, dz, _, _, _) in &H_DIRS {
                            let adj = BlockPos::new(above.x + dx, above.y, above.z + dz);
                            let adj_st = world.get_block_in_dim(dimension, adj);
                            if world.rng.next_int(2) == 0 || !vine_can_place_on(adj_st) {
                                new_meta &= !bit;
                            }
                        }
                        if (new_meta & 0x0F) != 0 {
                            let ns = (106 << 4) | (new_meta & 0x0F);
                            world.set_block_in_dim(dimension, above, ns);
                            broadcast_dim(players, dimension, &pkt_block_change(above, ns));
                        }
                    }
                } else {
                    let horiz_opt: Option<usize> = match dir_idx {
                        3 => Some(0), // SOUTH
                        4 => Some(1), // WEST
                        2 => Some(2), // NORTH
                        5 => Some(3), // EAST
                        _ => None,    // DOWN or UP (already handled UP if air above)
                    };
                    let spread_down = match horiz_opt {
                        None => true,
                        Some(hi) => (meta & H_DIRS[hi].0) != 0,
                    };
                    if spread_down {
                        if pos.y > 1 {
                            let below = BlockPos::new(pos.x, pos.y - 1, pos.z);
                            let below_state = world.get_block_in_dim(dimension, below);
                            let below_id = below_state >> 4;
                            if below_id == 0 {
                                let mut new_meta = meta;
                                for &(bit, _, _, _, _, _) in &H_DIRS {
                                    if world.rng.next_int(2) == 0 {
                                        new_meta &= !bit;
                                    }
                                }
                                if (new_meta & 0x0F) != 0 {
                                    let ns = (106 << 4) | (new_meta & 0x0F);
                                    world.set_block_in_dim(dimension, below, ns);
                                    broadcast_dim(players, dimension, &pkt_block_change(below, ns));
                                }
                            } else if below_id == 106 {
                                let mut new_meta = below_state & 0x0F;
                                for &(bit, _, _, _, _, _) in &H_DIRS {
                                    if world.rng.next_int(2) == 0 && (meta & bit) != 0 {
                                        new_meta |= bit;
                                    }
                                }
                                if (new_meta & 0x0F) != 0 {
                                    let ns = (106 << 4) | (new_meta & 0x0F);
                                    if ns != below_state {
                                        world.set_block_in_dim(dimension, below, ns);
                                        broadcast_dim(players, dimension, &pkt_block_change(below, ns));
                                    }
                                }
                            }
                        }
                    } else if !crowded
                        && let Some(hi) = horiz_opt
                    {
                        let (bit, dx, dz, rot_y_idx, rot_ccw_idx, opp_bit) = H_DIRS[hi];
                        let target = BlockPos::new(pos.x + dx, pos.y, pos.z + dz);
                        let tst = world.get_block_in_dim(dimension, target);
                        let tbid = tst >> 4;
                        if tbid == 0 {
                            let (ry_bit, rydx, rydz, _, _, _) = H_DIRS[rot_y_idx];
                            let (ccw_bit, ccwdx, ccwdz, _, _, _) = H_DIRS[rot_ccw_idx];
                            let has_ry = (meta & ry_bit) != 0;
                            let has_ccw = (meta & ccw_bit) != 0;
                            let p_ry = BlockPos::new(target.x + rydx, target.y, target.z + rydz);
                            let p_ccw = BlockPos::new(target.x + ccwdx, target.y, target.z + ccwdz);
                            if has_ry && vine_can_place_on(world.get_block_in_dim(dimension, p_ry)) {
                                let ns = (106 << 4) | ry_bit;
                                world.set_block_in_dim(dimension, target, ns);
                                broadcast_dim(players, dimension, &pkt_block_change(target, ns));
                            } else if has_ccw && vine_can_place_on(world.get_block_in_dim(dimension, p_ccw)) {
                                let ns = (106 << 4) | ccw_bit;
                                world.set_block_in_dim(dimension, target, ns);
                                broadcast_dim(players, dimension, &pkt_block_change(target, ns));
                            } else if has_ry
                                && (world.get_block_in_dim(dimension, p_ry) >> 4) == 0
                                && vine_can_place_on(world.get_block_in_dim(
                                    dimension,
                                    BlockPos::new(pos.x + rydx, pos.y, pos.z + rydz),
                                ))
                            {
                                let ns = (106 << 4) | opp_bit;
                                world.set_block_in_dim(dimension, p_ry, ns);
                                broadcast_dim(players, dimension, &pkt_block_change(p_ry, ns));
                            } else if has_ccw
                                && (world.get_block_in_dim(dimension, p_ccw) >> 4) == 0
                                && vine_can_place_on(world.get_block_in_dim(
                                    dimension,
                                    BlockPos::new(pos.x + ccwdx, pos.y, pos.z + ccwdz),
                                ))
                            {
                                let ns = (106 << 4) | opp_bit;
                                world.set_block_in_dim(dimension, p_ccw, ns);
                                broadcast_dim(players, dimension, &pkt_block_change(p_ccw, ns));
                            } else if target.y + 1 < 256
                                && vine_can_place_on(world.get_block_in_dim(
                                    dimension,
                                    BlockPos::new(target.x, target.y + 1, target.z),
                                ))
                            {
                                let ns = 106 << 4;
                                world.set_block_in_dim(dimension, target, ns);
                                broadcast_dim(players, dimension, &pkt_block_change(target, ns));
                            }
                        } else if vine_can_place_on(tst) {
                            let ns = (106 << 4) | ((meta | bit) & 0x0F);
                            if ns != st {
                                world.set_block_in_dim(dimension, pos, ns);
                                broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                            }
                        }
                    }
                }
            }
        }
        // Brown Mushroom (39) & Red Mushroom (40): `BlockBush.checkAndDropBlock` + `BlockMushroom.updateTick` (`BlockMushroom.java:18-45`)!
        39 | 40 => {
            if !can_block_stay_in_dim(dimension, pos, st, world) {
                world.set_block_in_dim(dimension, pos, block_states::AIR);
                broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
                if let Some(ref mut neid) = next_entity_id {
                    if world.gamerules.do_tile_drops {
                        let ctx = BlockLootContext::new(block_id, meta as u8).with_explosion(true);
                        let drop_result = compute_block_drops(&ctx, &mut world.rng);
                        for d in drop_result.items {
                            spawn_dropped_item_at_in_dim(
                                dimension,
                                f64::from(pos.x) + 0.5,
                                f64::from(pos.y) + 0.5,
                                f64::from(pos.z) + 0.5,
                                ItemStack::new(d.item_id, d.count, d.metadata),
                                10,
                                world,
                                players,
                                neid,
                            );
                        }
                    }
                    on_block_changed_in_dim(dimension, pos, world, players, neid);
                }
                return;
            }
            if world.rng.next_int(25) == 0 {
                let mut limit = 5i32;
                for dx in -4..=4 {
                    for dy in -1..=1 {
                        for dz in -4..=4 {
                            let candidate_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
                            if (0..256).contains(&candidate_pos.y)
                                && (world.get_block_in_dim(dimension, candidate_pos) >> 4) == block_id
                            {
                                limit -= 1;
                                if limit <= 0 {
                                    return;
                                }
                            }
                        }
                    }
                }
                let can_mushroom_stay = |world: &mut ServerWorld, mp: BlockPos| -> bool {
                    if !(1..256).contains(&mp.y) {
                        return false;
                    }
                    let below_st = world.get_block_in_dim(dimension, BlockPos::new(mp.x, mp.y - 1, mp.z));
                    let below_block_id = below_st >> 4;
                    if below_block_id == 110 || below_st == ((3 << 4) | 2) {
                        // Mycelium or Podzol: grows regardless of light!
                        return true;
                    }
                    local_combined_light_at(dimension, mp, world) < 13 && is_solid_support_block(below_st)
                };
                let mut cur = pos;
                let mut target = BlockPos::new(
                    cur.x + (world.rng.next_int(3) as i32) - 1,
                    cur.y + (world.rng.next_int(2) as i32) - (world.rng.next_int(2) as i32),
                    cur.z + (world.rng.next_int(3) as i32) - 1,
                );
                for _ in 0..4 {
                    if (1..256).contains(&target.y)
                        && (world.get_block_in_dim(dimension, target) >> 4) == 0
                        && can_mushroom_stay(world, target)
                    {
                        cur = target;
                    }
                    target = BlockPos::new(
                        cur.x + (world.rng.next_int(3) as i32) - 1,
                        cur.y + (world.rng.next_int(2) as i32) - (world.rng.next_int(2) as i32),
                        cur.z + (world.rng.next_int(3) as i32) - 1,
                    );
                }
                if (1..256).contains(&target.y)
                    && (world.get_block_in_dim(dimension, target) >> 4) == 0
                    && can_mushroom_stay(world, target)
                {
                    let ns = block_id << 4;
                    world.set_block_in_dim(dimension, target, ns);
                    broadcast_dim(players, dimension, &pkt_block_change(target, ns));
                }
            }
        }
        // Nether Portal (90): Overworld random-tick PigZombie (`57`) spawn (`BlockPortal.java:70-89`)
        90 => {
            if dimension == 0
                && world.gamerules.do_mob_spawning
                && world.config.difficulty > 0
                && world.rng.next_int(2000) < u32::from(world.config.difficulty)
                && let Some(ref mut neid) = next_entity_id
            {
                let mut floor_y = pos.y;
                while floor_y > 0
                    && !is_solid_top_surface(
                        world.get_block_in_dim(0, BlockPos::new(pos.x, floor_y, pos.z)),
                    )
                {
                    floor_y -= 1;
                }
                if floor_y > 0 && floor_y < 254 {
                    let floor_pos = BlockPos::new(pos.x, floor_y, pos.z);
                    let spawn_pos = BlockPos::new(pos.x, floor_y + 1, pos.z);
                    if is_solid_top_surface(world.get_block_in_dim(0, floor_pos))
                        && !is_solid_support_block(world.get_block_in_dim(0, spawn_pos))
                    {
                        let _ = spawn_server_mob_in_dim(
                            57,
                            0,
                            f64::from(spawn_pos.x) + 0.5,
                            f64::from(spawn_pos.y),
                            f64::from(spawn_pos.z) + 0.5,
                            world,
                            players,
                            neid,
                        );
                    }
                }
            }
        }
        _ => {}
    }
}

/// Vanilla 1.8.9 per-chunk 1/16 precipitation/freeze column tick (`WorldServer.java:297-313`):
/// 1. `canBlockFreezeNoWater(precip.down())` -> freeze exposed water source to Ice (`79`) in cold biomes (`temp <= 0.15`, `block_light < 10`, adjacent non-water).
/// 2. `isRaining() && canSnowAt(precip, true)` -> accumulate `snow_layer` (`78:0`) in cold rain/snowfall.
/// 3. `isRaining() && biome.canRain()` -> `BlockCauldron.fillWithRain` (1/20 chance to increment Cauldron `118` level `< 3`).
pub(crate) fn tick_chunk_weather_column_in_dim(
    dimension: i32,
    wx: i32,
    wz: i32,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if dimension != 0 {
        return;
    }
    let precip_y = precipitation_height_at_in_dim(dimension, wx, wz, world);
    let precip_pos = BlockPos::new(wx, precip_y, wz);
    let below_pos = BlockPos::new(wx, precip_y - 1, wz);
    let info = biome_info_at_in_dim(dimension, below_pos, world);

    // 1. Ice Freezing (`World.canBlockFreezeNoWater`, `World.java:1701-1728`)
    if (0..256).contains(&below_pos.y)
        && info.temperature_at_height(below_pos.y) <= 0.15
        && local_block_light_at(dimension, below_pos, world) < 10
    {
        let below_state = world.get_block_in_dim(dimension, below_pos);
        let below_id = below_state >> 4;
        if (below_id == 8 || below_id == 9) && (below_state & 0x0F) == 0 {
            let all_water_around = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().all(|&(dx, dz)| {
                let neighbor_pos = BlockPos::new(below_pos.x + dx, below_pos.y, below_pos.z + dz);
                matches!(world.get_block_in_dim(dimension, neighbor_pos) >> 4, 8 | 9)
            });
            if !all_water_around {
                let ice_st = 79 << 4;
                world.set_block_in_dim(dimension, below_pos, ice_st);
                broadcast_dim(players, dimension, &pkt_block_change(below_pos, ice_st));
                on_block_changed_in_dim(dimension, below_pos, world, players, next_entity_id);
            }
        }
    }

    if world.weather != WeatherKind::Clear {
        // 2. Snow Accumulation (`World.canSnowAt(precip, true)`, `World.java:1734-1751`)
        if (1..256).contains(&precip_pos.y)
            && info.temperature_at_height(precip_pos.y) <= 0.15
            && local_block_light_at(dimension, precip_pos, world) < 10
            && (world.get_block_in_dim(dimension, precip_pos) >> 4) == 0
        {
            let support_st = world.get_block_in_dim(dimension, below_pos);
            let support_block_id = support_st >> 4;
            let can_snow_on = support_block_id != 79
                && support_block_id != 174
                && (is_solid_support_block(support_st)
                    || matches!(support_block_id, 18 | 161)
                    || (support_block_id == 78 && (support_st & 7) >= 6));
            if can_snow_on {
                let snow_st = 78 << 4;
                world.set_block_in_dim(dimension, precip_pos, snow_st);
                broadcast_dim(players, dimension, &pkt_block_change(precip_pos, snow_st));
                on_block_changed_in_dim(dimension, precip_pos, world, players, next_entity_id);
            }
        }

        // 3. Rain Filling Cauldrons (`BlockCauldron.fillWithRain`, `WorldServer.java:310-312`, `BlockCauldron.java:168-175`)
        if (0..256).contains(&below_pos.y)
            && info.can_rain()
            && info.temperature_at_height(below_pos.y) >= 0.15
        {
            let below_state = world.get_block_in_dim(dimension, below_pos);
            if (below_state >> 4) == 118 {
                let lvl = below_state & 0x0F;
                if lvl < 3 && world.rng.next_int(20) == 1 {
                    let new_state = (118 << 4) | (lvl + 1);
                    world.set_block_in_dim(dimension, below_pos, new_state);
                    broadcast_dim(players, dimension, &pkt_block_change(below_pos, new_state));
                    update_comparators_around_in_dim(dimension, below_pos, world, players);
                }
            }
        }
    }
}

/// Vanilla 1.8.9 random block ticks + 1/16 per-chunk ice/snow/cauldron weather ticks
#[inline(always)]
fn is_random_tickable_state(st: u16) -> bool {
    let id = st >> 4;
    let meta = st & 0x0F;
    match id {
        2 | 6 | 11 | 39 | 40 | 51 | 59 | 60 | 74 | 78 | 79 | 81 | 83 | 90 | 104 | 105 | 106 | 110
        | 141 | 142 => true,
        18 | 161 => (meta & 4) == 0 && (meta & 8) != 0,
        115 => meta < 3,
        127 => (meta >> 2) < 2,
        _ => false,
    }
}

/// Vanilla 1.8.9 random block tick loop
/// (`WorldServer.updateBlocks`: `±7` chunks = 15×15 around each alive player,
/// respecting `randomTickSpeed` default `3` per loaded non-empty 16×16×16 section).
pub(crate) fn tick_random_blocks(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let speed = world.gamerules.random_tick_speed.min(256);
    if players.is_empty() {
        return;
    }

    // Fast path for singleplayer / single online player: avoid HashSet + Vec heap allocations
    // completely since `(pcx + dx, pcz + dz)` over `-7..=7` is already strictly unique.
    let mut single_buf = [(0i32, 0i32, 0i32); 225];
    let mut single_len = 0usize;
    let mut multi_buf: Vec<(i32, i32, i32)> = Vec::new();
    let active_slice: &[(i32, i32, i32)] = if players.len() == 1 {
        if let Some(p) = players.values().next()
            && !p.is_dead
        {
            let dim = p.dimension;
            let pcx = p.last_chunk.x;
            let pcz = p.last_chunk.z;
            let cmap = dim_chunks(world, dim);
            for dx in -7..=7 {
                for dz in -7..=7 {
                    let cx = pcx + dx;
                    let cz = pcz + dz;
                    if cmap.contains_key(&(cx, cz)) {
                        single_buf[single_len] = (dim, cx, cz);
                        single_len += 1;
                    }
                }
            }
        }
        &single_buf[..single_len]
    } else {
        let mut seen: HashSet<(i32, i32, i32)> = HashSet::with_capacity(players.len() * 225);
        for p in players.values() {
            if p.is_dead {
                continue;
            }
            let dim = p.dimension;
            let pcx = p.last_chunk.x;
            let pcz = p.last_chunk.z;
            let cmap = dim_chunks(world, dim);
            for dx in -7..=7 {
                for dz in -7..=7 {
                    let cx = pcx + dx;
                    let cz = pcz + dz;
                    if cmap.contains_key(&(cx, cz)) && seen.insert((dim, cx, cz)) {
                        multi_buf.push((dim, cx, cz));
                    }
                }
            }
        }
        &multi_buf
    };

    for &(dim, cx, cz) in active_slice {
        // Exact vanilla `WorldServer.java:297-313`: 1/16 per-chunk ice/snow/cauldron tick runs even if `randomTickSpeed == 0`!
        if dim == 0 && world.rng.next_int(16) == 0 {
            let lx = world.rng.next_int(16) as i32;
            let lz = world.rng.next_int(16) as i32;
            tick_chunk_weather_column_in_dim(
                dim,
                cx * 16 + lx,
                cz * 16 + lz,
                world,
                players,
                next_entity_id,
            );
        }
        if speed == 0 {
            continue;
        }
        let mut sec_mask = 0u16;
        {
            let Some(chunk) = dim_chunks(world, dim).get(&(cx, cz)) else {
                continue;
            };
            for (i, s) in chunk.sections.iter().enumerate() {
                if s.as_ref().is_some_and(|sec| sec.non_air_count > 0) {
                    sec_mask |= 1u16 << i;
                }
            }
        }
        if sec_mask == 0 {
            continue;
        }
        let base_x = cx * 16;
        let base_z = cz * 16;
        let mut rem_mask = sec_mask;
        while rem_mask != 0 {
            let sec_idx = rem_mask.trailing_zeros() as usize;
            rem_mask &= rem_mask - 1;
            let base_y = (sec_idx as i32) * 16;
            let mut step = 0u32;
            while step < speed {
                // Fast direct-section scan: borrow chunk map & RNG disjointly to skip the ~98.5%
                // of non-random-tickable blocks (air, stone, dirt, ore, water, non-decaying leaves)
                // with zero HashMap lookups while preserving bit-exact RNG consumption order!
                let mut hit_pos: Option<BlockPos> = None;
                {
                    let chunks_map = match dim {
                        -1 => &world.nether_chunks,
                        1 => &world.end_chunks,
                        _ => &world.chunks,
                    };
                    let rng = &mut world.rng;
                    if let Some(sec) = chunks_map
                        .get(&(cx, cz))
                        .and_then(|c| c.sections[sec_idx].as_ref())
                    {
                        while step < speed {
                            let lx = rng.next_int(16) as usize;
                            let ly = rng.next_int(16) as usize;
                            let lz = rng.next_int(16) as usize;
                            step += 1;
                            let st = sec.states[ChunkSectionData::index(lx, ly, lz)];
                            if is_random_tickable_state(st) {
                                hit_pos = Some(BlockPos::new(
                                    base_x + lx as i32,
                                    base_y + ly as i32,
                                    base_z + lz as i32,
                                ));
                                break;
                            }
                        }
                    } else {
                        while step < speed {
                            let _ = rng.next_int(16);
                            let _ = rng.next_int(16);
                            let _ = rng.next_int(16);
                            step += 1;
                        }
                    }
                }
                if let Some(block_pos) = hit_pos {
                    apply_random_block_tick_with_drops(
                        dim,
                        block_pos,
                        world,
                        players,
                        Some(next_entity_id),
                    );
                }
            }
        }
    }
}
