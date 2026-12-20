use std::collections::{HashMap, HashSet};

use valkyria_core::BlockPos;
use valkyria_nbt::combat_and_enchants::{
    DamageSourceKind, EnchantmentId, applied_enchantment_level, unbreaking_damage_probability,
};
use valkyria_nbt::commands_and_loot::{BlockLootContext, compute_block_drops};
use valkyria_nbt::ItemStack;
use valkyria_world::wave6_mechanics::{
    anvil_fall_damage, fire_encouragement_and_flammability, next_anvil_damage_meta,
};

use crate::*;

/// Vanilla 1.8.9 `Block.isNormalCube` / solid block check for wall-mounted supports (torches, ladders, buttons, levers, signs).
#[inline]
pub(crate) fn is_solid_support_block(state: u16) -> bool {
    valkyria_world::interactions::is_normal_cube(state)
}

/// Vanilla 1.8.9 `World.doesBlockHaveSolidTopSurface`: solid full cube, upside-down slab/stair, hopper, or 7/8-layer snow.
#[inline]
pub(crate) fn is_solid_top_surface(state: u16) -> bool {
    valkyria_world::interactions::has_solid_top_surface(state)
}

/// Vanilla 1.8.9 `BlockTorch.canPlaceOn` (delegated to `valkyria-world`).
#[inline]
pub(crate) fn is_torch_top_support(state: u16) -> bool {
    valkyria_world::interactions::can_place_torch_on(state)
}

/// Vanilla 1.8.9 `BlockCactus.canBlockStay`: horizontal neighbor breaks cactus if its material is solid.
#[inline]
pub(crate) fn is_solid_material_for_cactus(block_id: u16) -> bool {
    valkyria_world::interactions::is_material_solid(block_id << 4)
}

/// Vanilla 1.8.9 `BlockPistonBase.getFacing` / `BlockPistonExtension.getFacing`:
/// maps metadata bits `0..=5` to `(dx, dy, dz)` (`0=DOWN, 1=UP, 2=NORTH, 3=SOUTH, 4=WEST, 5=EAST`).
#[inline]
pub(crate) fn piston_facing_offset(meta: u8) -> Option<(i32, i32, i32)> {
    match meta & 7 {
        0 => Some((0, -1, 0)),
        1 => Some((0, 1, 0)),
        2 => Some((0, 0, -1)),
        3 => Some((0, 0, 1)),
        4 => Some((-1, 0, 0)),
        5 => Some((1, 0, 0)),
        _ => None,
    }
}

/// Exact vanilla 1.8.9 `canBlockStay` check for plants, torches, rails, signs, ladders, buttons, levers, doors, beds, cacti, reeds, snow, carpet, redstone, etc.
pub(crate) fn can_block_stay_in_dim(dimension: i32, pos: BlockPos, state: u16, world: &mut ServerWorld) -> bool {
    let block_id = state >> 4;
    let meta = (state & 0x0F) as u8;
    let mut get = |dx: i32, dy: i32, dz: i32| -> u16 {
        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if (0..256).contains(&neighbor_pos.y) {
            world.get_block_in_dim(dimension, neighbor_pos)
        } else {
            0
        }
    };
    let below = get(0, -1, 0);
    let below_id = below >> 4;

    match block_id {
        // Sapling (6), Flowers (37, 38)
        6 | 37 | 38 => matches!(below_id, 2 | 3 | 60),
        // TallGrass (31): all variants require grass, dirt, or farmland (`BlockTallGrass` extends `BlockBush`)
        31 => matches!(below_id, 2 | 3 | 60),
        // DeadBush (32)
        32 => matches!(below_id, 3 | 12 | 159 | 172),
        // Mushrooms (39, 40): Mycelium (110) or Podzol (3:2) at any light; otherwise opaque block below & light < 13 (`BlockMushroom.java:58-71`)
        39 | 40 => {
            below_id == 110
                || below == ((3 << 4) | 2)
                || (below_id != 0
                    && valkyria_world::block_registry::block_props(below).opaque
                    && local_combined_light_at(dimension, pos, world) < 13)
        }
        // Crops (59 Wheat, 141 Carrots, 142 Potatoes): Farmland below & (light >= 8 || canSeeSky) (`BlockCrops.java:102-104`)
        59 | 141 | 142 => {
            below_id == 60
                && (local_combined_light_at(dimension, pos, world) >= 8
                    || can_pos_see_sky_in_dim(dimension, pos, world))
        }
        // Pumpkin/Melon Stems (104, 105): inherit `BlockBush.canBlockStay` (Farmland below only, `BlockBush.java:57-59`)
        104 | 105 => below_id == 60,
        // Nether Wart (115)
        115 => below_id == 88,
        // DoublePlant (175): lower half needs soil + upper half; upper half needs lower half
        175 => {
            if (meta & 8) != 0 {
                below_id == 175 && (below & 8) == 0
            } else {
                let above = get(0, 1, 0);
                matches!(below_id, 2 | 3 | 60) && (above >> 4) == 175 && (above & 8) != 0
            }
        }
        // Cactus (81): Sand or Cactus below AND all 4 horizontal neighbors non-solid
        81 => {
            matches!(below_id, 12 | 81)
                && !is_solid_material_for_cactus(get(1, 0, 0) >> 4)
                && !is_solid_material_for_cactus(get(-1, 0, 0) >> 4)
                && !is_solid_material_for_cactus(get(0, 0, 1) >> 4)
                && !is_solid_material_for_cactus(get(0, 0, -1) >> 4)
        }
        // Sugar Cane / Reeds (83): Reed below OR (Grass/Dirt/Sand with adjacent Water at y-1)
        83 => {
            below_id == 83
                || (matches!(below_id, 2 | 3 | 12)
                    && (matches!(get(1, -1, 0) >> 4, 8 | 9)
                        || matches!(get(-1, -1, 0) >> 4, 8 | 9)
                        || matches!(get(0, -1, 1) >> 4, 8 | 9)
                        || matches!(get(0, -1, -1) >> 4, 8 | 9)))
        }
        // Lily Pad (111): still water below
        111 => matches!(below_id, 8 | 9) && (below & 0x0F) == 0,
        // Torches (50, 75, 76)
        50 | 75 | 76 => match meta {
            1 => is_solid_support_block(get(-1, 0, 0)),
            2 => is_solid_support_block(get(1, 0, 0)),
            3 => is_solid_support_block(get(0, 0, -1)),
            4 => is_solid_support_block(get(0, 0, 1)),
            _ => is_torch_top_support(below),
        },
        // Ladder (65): requires full solid normal cube (`BlockLadder.java`).
        65 => match meta {
            2 => is_solid_support_block(get(0, 0, 1)),
            3 => is_solid_support_block(get(0, 0, -1)),
            4 => is_solid_support_block(get(1, 0, 0)),
            5 => is_solid_support_block(get(-1, 0, 0)),
            _ => is_solid_support_block(get(0, 0, 1)),
        },
        // Wall Sign (68) & Wall Banner (177): exact vanilla `BlockWallSign` / `BlockBannerHanging.java:144`
        // require `getMaterial().isSolid()` on the attached block (allows chests, fences, slabs, glass, etc.).
        68 | 177 => match meta {
            2 => valkyria_world::interactions::is_material_solid(get(0, 0, 1)),
            3 => valkyria_world::interactions::is_material_solid(get(0, 0, -1)),
            4 => valkyria_world::interactions::is_material_solid(get(1, 0, 0)),
            5 => valkyria_world::interactions::is_material_solid(get(-1, 0, 0)),
            _ => valkyria_world::interactions::is_material_solid(get(0, 0, 1)),
        },
        // Lever (69): 0/7 = ceiling, 1..=4 = walls, 5/6 = floor
        69 => match meta & 7 {
            0 | 7 => is_solid_support_block(get(0, 1, 0)),
            1 => is_solid_support_block(get(-1, 0, 0)),
            2 => is_solid_support_block(get(1, 0, 0)),
            3 => is_solid_support_block(get(0, 0, -1)),
            4 => is_solid_support_block(get(0, 0, 1)),
            _ => is_solid_top_surface(below),
        },
        // Buttons (77, 143)
        77 | 143 => match meta & 7 {
            0 => is_solid_support_block(get(0, 1, 0)),
            1 => is_solid_support_block(get(-1, 0, 0)),
            2 => is_solid_support_block(get(1, 0, 0)),
            3 => is_solid_support_block(get(0, 0, -1)),
            4 => is_solid_support_block(get(0, 0, 1)),
            _ => is_solid_top_surface(below),
        },
        // Tripwire Hook (131)
        131 => match meta & 3 {
            0 => is_solid_support_block(get(0, 0, -1)),
            1 => is_solid_support_block(get(1, 0, 0)),
            2 => is_solid_support_block(get(0, 0, 1)),
            _ => is_solid_support_block(get(-1, 0, 0)),
        },
        // Standing Sign (63) & Standing Banner (176): exact vanilla `BlockStandingSign` / `BlockBannerStanding.java:180`
        // check `getBlockState(pos.down()).getBlock().getMaterial().isSolid()`.
        63 | 176 => valkyria_world::interactions::is_material_solid(below),
        // Repeaters/Comparators (93, 94, 149, 150), Flower Pot (140)
        93 | 94 | 149 | 150 | 140 => is_solid_top_surface(below),
        // Pressure Plates (70, 72, 147, 148): solid top surface OR any Fence (`BlockBasePressurePlate.java:84-86`)
        70 | 72 | 147 | 148 => {
            is_solid_top_surface(below) || matches!(below_id, 85 | 113 | 188..=192)
        }
        // Rails (27, 28, 66, 157): `BlockRailBase.onNeighborBlockChange` (`BlockRailBase.java:108-120`):
        // requires solid top surface below AND, for ascending slopes (2..=5), solid top surface on the side block!
        27 | 28 | 66 | 157 => {
            if !is_solid_top_surface(below) {
                false
            } else {
                let shape = if block_id == 66 { meta & 0x0F } else { meta & 7 };
                match shape {
                    2 => is_solid_top_surface(get(1, 0, 0)),  // ASCENDING_EAST
                    3 => is_solid_top_surface(get(-1, 0, 0)), // ASCENDING_WEST
                    4 => is_solid_top_surface(get(0, 0, -1)), // ASCENDING_NORTH
                    5 => is_solid_top_surface(get(0, 0, 1)),  // ASCENDING_SOUTH
                    _ => true,
                }
            }
        }
        // Redstone Wire (55): solid top surface OR Glowstone (89) (`BlockRedstoneWire.java:85`)
        55 => is_solid_top_surface(below) || below_id == 89,
        // Snow Layer (78): opaque full block, leaves, or 7/8-layer snow (`LAYERS >= 7`, i.e. meta >= 6);
        // never Ice (79) / Packed Ice (174) (`BlockSnow.java:74-86`)
        78 => {
            !matches!(below_id, 79 | 174)
                && (valkyria_world::block_registry::block_props(below).opaque
                    || matches!(below_id, 18 | 161)
                    || (below_id == 78 && (below & 7) >= 6))
        }
        // Cake (92): any solid material below (`BlockCake.canBlockStay`)
        92 => valkyria_world::interactions::is_material_solid(below),
        // Fire (51): solid top surface below OR adjacent flammable block (`BlockFire.canPlaceBlockAt`)
        51 => {
            is_solid_top_surface(below)
                || [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)]
                    .iter()
                    .any(|&(dx, dy, dz)| {
                        let neighbor_id = get(dx, dy, dz) >> 4;
                        fire_encouragement_and_flammability(neighbor_id).0 > 0
                    })
        }
        // Trapdoors (96, 167): 1.8.9 requires attached wall support block (`BlockTrapDoor.isValidSupportBlock`)
        96 | 167 => {
            let support = match meta & 3 {
                0 => get(0, 0, 1),
                1 => get(0, 0, -1),
                2 => get(1, 0, 0),
                _ => get(-1, 0, 0),
            };
            let sbid = support >> 4;
            is_solid_support_block(support)
                || matches!(
                    sbid,
                    89 | 43 | 44 | 125 | 126 | 181 | 182 | 53 | 67 | 108 | 109 | 114 | 128
                        | 134..=136
                        | 156
                        | 163
                        | 164
                        | 180
                )
        }
        // Nether Portal (90): must remain bounded by Obsidian (49) or Portal (90) vertically & along its axis
        90 => {
            let (ux, uz) = if (meta & 3) == 2 { (0, 1) } else { (1, 0) };
            let ok = |st: u16| matches!(st >> 4, 49 | 90);
            ok(get(0, 1, 0)) && ok(get(0, -1, 0)) && ok(get(ux, 0, uz)) && ok(get(-ux, 0, -uz))
        }
        // Cocoa (127): attached to Jungle Log (17, variant 3)
        127 => {
            let support = match meta & 3 {
                0 => get(0, 0, 1),
                1 => get(-1, 0, 0),
                2 => get(0, 0, -1),
                _ => get(1, 0, 0),
            };
            (support >> 4) == 17 && (support & 3) == 3
        }
        // Vines (106): ceiling vine (`meta == 0` under valid block), attached to valid wall (`BlockVine.canPlaceOn`),
        // OR hanging below another vine with overlapping face bit (`BlockVine.java:139-179, 277-278`)
        106 => {
            let valid_wall = valkyria_world::interactions::can_place_vine_on;
            let above = get(0, 1, 0);
            if meta == 0 {
                valid_wall(above)
            } else {
                let hanging = (above >> 4) == 106 && ((above & 0x0F) as u8 & meta) != 0;
                hanging
                    || ((meta & 1) != 0 && valid_wall(get(0, 0, 1)))
                    || ((meta & 2) != 0 && valid_wall(get(-1, 0, 0)))
                    || ((meta & 4) != 0 && valid_wall(get(0, 0, -1)))
                    || ((meta & 8) != 0 && valid_wall(get(1, 0, 0)))
            }
        }
        // Carpet (171): any non-air block below
        171 => below_id != 0,
        // Doors (64, 71, 193..=197)
        64 | 71 | 193..=197 => {
            if (meta & 8) != 0 {
                below_id == block_id && (below & 8) == 0
            } else {
                let above = get(0, 1, 0);
                is_solid_top_surface(below) && (above >> 4) == block_id && (above & 8) != 0
            }
        }
        // Bed (26): requires matching partner half
        26 => {
            let (dx, dz) = match meta & 3 {
                0 => (0, 1),
                1 => (-1, 0),
                2 => (0, -1),
                _ => (1, 0),
            };
            if (meta & 8) != 0 {
                let foot = get(-dx, 0, -dz);
                (foot >> 4) == 26 && (foot & 8) == 0
            } else {
                let head = get(dx, 0, dz);
                (head >> 4) == 26 && (head & 8) != 0
            }
        }
        // Piston Head (34): requires matching extended Piston Base (29 sticky if meta&8!=0, 33 normal if meta&8==0)
        // directly behind it (`pos - dir(meta & 7)`) facing the same direction (`BlockPistonExtension.java:160-169`).
        34 => {
            if let Some((dx, dy, dz)) = piston_facing_offset(meta) {
                let back = get(-dx, -dy, -dz);
                let back_id = back >> 4;
                let back_meta = (back & 0x0F) as u8;
                let expected_base = if (meta & 8) != 0 { 29u16 } else { 33u16 };
                back_id == expected_base && (back_meta & 8) != 0 && (back_meta & 7) == (meta & 7)
            } else {
                false
            }
        }
        _ => true,
    }
}

/// BFS neighbor support pop-off (`Block.onNeighborBlockChange` / `canBlockStay`), capped at 256 checks.
/// Clears unsupported blocks, broadcasts `S23` + `S28(2001)`, spawns survival loot, and triggers falling blocks above!
pub(crate) fn check_neighbor_support_in_dim(
    dimension: i32,
    origin: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let mut queue: VecDeque<BlockPos> = VecDeque::new();
    let mut in_queue: HashSet<BlockPos> = HashSet::new();
    let dirs = [(0, 1, 0), (0, -1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)];
    for (dx, dy, dz) in dirs {
        let neighbor_pos = BlockPos::new(origin.x + dx, origin.y + dy, origin.z + dz);
        if (0..256).contains(&neighbor_pos.y) && in_queue.insert(neighbor_pos) {
            queue.push_back(neighbor_pos);
        }
    }

    let mut processed = 0usize;
    let mut falling_checks: Vec<BlockPos> = Vec::new();
    while let Some(pos) = queue.pop_front() {
        in_queue.remove(&pos);
        if processed >= 256 {
            break;
        }
        processed += 1;

        let state = world.get_block_in_dim(dimension, pos);
        let block_id = state >> 4;
        if block_id == 0 {
            continue;
        }
        // Vanilla `BlockVine.recheckGrownSides` (`BlockVine.java:139-179`): strip unsupported side bits in-place
        // without destroying remaining supported walls or ceiling-attached vines!
        if block_id == 106 {
            let above = if pos.y + 1 < 256 {
                world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y + 1, pos.z))
            } else {
                0
            };
            let old_meta = (state & 0x0F) as u8;
            let mut new_meta = 0u8;
            for (bit, dx, dz) in [(1u8, 0, 1), (2, -1, 0), (4, 0, -1), (8, 1, 0)] {
                if (old_meta & bit) != 0 {
                    let side_st =
                        world.get_block_in_dim(dimension, BlockPos::new(pos.x + dx, pos.y, pos.z + dz));
                    let kept = valkyria_world::interactions::can_place_vine_on(side_st)
                        || ((above >> 4) == 106 && ((above & 0x0F) as u8 & bit) != 0);
                    if kept {
                        new_meta |= bit;
                    }
                }
            }
            let has_ceiling = valkyria_world::interactions::can_place_vine_on(above);
            if new_meta != 0 || has_ceiling {
                if new_meta != old_meta {
                    let new_state = (106 << 4) | u16::from(new_meta);
                    world.set_block_in_dim(dimension, pos, new_state);
                    broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
                    for (dx, dy, dz) in dirs {
                        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
                        if (0..256).contains(&neighbor_pos.y) && in_queue.insert(neighbor_pos) {
                            queue.push_back(neighbor_pos);
                        }
                    }
                }
                continue;
            }
        }
        if can_block_stay_in_dim(dimension, pos, state, world) {
            continue;
        }

        // Clean up any flower pot / banner / skull TileEntity BEFORE `set_block_in_dim` wipes TileEntities
        let popped_pot = if block_id == 140 {
            world.flower_pots.remove(&(dimension as i8, pos))
        } else {
            None
        };
        let popped_banner = if matches!(block_id, 176 | 177) {
            world.banners.remove(&(dimension as i8, pos))
        } else {
            None
        };
        let popped_skull = if block_id == 144 {
            world.skulls.remove(&(dimension as i8, pos))
        } else {
            None
        };

        // Unsupported! Clear block, broadcast S23 + S28(2001), drop loot, enqueue neighbors.
        world.set_block_in_dim(dimension, pos, block_states::AIR);
        broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
        let effect_data = (i32::from(state & 0x0F) << 12) | i32::from(block_id & 0x0FFF);
        broadcast_effect_near(players, dimension, EFFECT_BLOCK_BREAK, pos, effect_data);

        if let Some((pop_id, pop_dmg)) = popped_pot
            && world.gamerules.do_tile_drops
        {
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

        // Skip duplicate item drops for upper half of double plants/doors or head half of beds
        let is_secondary_half = matches!(block_id, 26 | 64 | 71 | 175 | 193..=197) && (state & 8) != 0;
        if !is_secondary_half && world.gamerules.do_tile_drops {
            if block_id == 144 {
                let stack = skull_drop_item_stack(popped_skull.as_ref());
                spawn_dropped_item_at_in_dim(
                    dimension,
                    f64::from(pos.x) + 0.5,
                    f64::from(pos.y) + 0.5,
                    f64::from(pos.z) + 0.5,
                    stack,
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            } else {
                // Vanilla `onNeighborBlockChange` calls `Block.dropBlockAsItem` unconditionally
                // WITHOUT player harvest-tier checks (so Iron Door 71, Stone/Weighted Pressure Plates
                // 70/147/148, Rails, etc. always drop when their supporting block is removed).
                let ctx = BlockLootContext::new(block_id, (state & 0x0F) as u8).with_explosion(true);
                let drop_result = compute_block_drops(&ctx, &mut world.rng);
                for d in drop_result.items {
                    let stack = if d.item_id == 425 {
                        banner_drop_item_stack(popped_banner.as_ref())
                    } else {
                        ItemStack::new(d.item_id, d.count, d.metadata)
                    };
                    spawn_dropped_item_at_in_dim(
                        dimension,
                        f64::from(pos.x) + 0.5,
                        f64::from(pos.y) + 0.5,
                        f64::from(pos.z) + 0.5,
                        stack,
                        10,
                        world,
                        players,
                        next_entity_id,
                    );
                }
            }
        }

        if pos.y + 1 < 256 {
            falling_checks.push(BlockPos::new(pos.x, pos.y + 1, pos.z));
        }
        for (dx, dy, dz) in dirs {
            let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
            if (0..256).contains(&neighbor_pos.y) && in_queue.insert(neighbor_pos) {
                queue.push_back(neighbor_pos);
            }
        }
    }

    for fpos in falling_checks {
        settle_falling_column_in_dim(dimension, fpos, world, players, next_entity_id);
    }
}

/// Vanilla 1.8.9 `BlockFalling.canFallInto(World, BlockPos)`: true ONLY for Air, Fire, Water, Lava!
#[inline]
pub(crate) fn can_fall_into(block_id: u16) -> bool {
    matches!(block_id, 0 | 8 | 9 | 10 | 11 | 51)
}

/// Exact vanilla collision top Y for falling-block landing (`EntityFallingBlock.moveEntity`).
/// Non-colliding blocks (Torch `50`, Flower, Rail, Pressure Plate, Sign, Button, etc.) return `None`
/// so a falling block passes through them and lands at the cell containing them, dropping its item!
#[inline]
pub(crate) fn falling_block_collision_top(state: u16, pos: BlockPos) -> Option<f64> {
    let block_id = state >> 4;
    let meta = state & 0x0F;
    if block_id == 171 {
        // Carpet: 1/16 block collision box -> floor(y + 0.0625) == y -> breaks falling block into item!
        return Some(f64::from(pos.y) + 0.0625);
    }
    block_collision_box(block_id, meta, pos).map(|(_, bmax)| bmax[1])
}

/// Schedule vanilla delayed fall checks for Sand (`12`), Gravel (`13`), Anvil (`145`, 2 ticks)
/// and Dragon Egg (`122`, 5 ticks) (`BlockFalling.java:25-39, 68`, `BlockDragonEgg.java:21-33, 98`).
#[cfg(test)]
pub(crate) fn settle_falling_column(
    start_pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    settle_falling_column_in_dim(0, start_pos, world, players, next_entity_id);
}

pub(crate) fn settle_falling_column_in_dim(
    dimension: i32,
    start_pos: BlockPos,
    world: &mut ServerWorld,
    _players: &HashMap<u64, ConnectedPlayer>,
    _next_entity_id: &mut i32,
) {
    if !(0..256).contains(&start_pos.y) {
        return;
    }
    let state = world.get_block_in_dim(dimension, start_pos);
    let block_id = state >> 4;
    if !matches!(block_id, 12 | 13 | 122 | 145) {
        return;
    }
    let delay = if block_id == 122 { 5i64 } else { 2i64 };
    let already = world
        .scheduled_updates
        .iter()
        .any(|u| u.dimension == dimension && u.pos == start_pos && u.expected_block_id == block_id);
    if !already {
        world.scheduled_updates.push(ScheduledBlockUpdate {
            due_tick: world.world_age + delay,
            priority: 0,
            dimension: dimension,
            pos: start_pos,
            expected_block_id: block_id,
            new_state: state,
            click_sound: false,
        });
    }
}

/// Execute a due scheduled falling-block tick (`BlockFalling.checkFallable` / `BlockDragonEgg.checkFall`):
/// converts the block at `pos` into an `EntityFallingBlock` (`S0E obj_type=70`) if unsupported below,
/// and notifies neighbors (scheduling any falling block directly above for the next staggered tick!).
pub(crate) fn execute_falling_block_tick_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if !(0..256).contains(&pos.y) {
        return;
    }
    let state = world.get_block_in_dim(dimension, pos);
    let block_id = state >> 4;
    if !matches!(block_id, 12 | 13 | 122 | 145) {
        return;
    }
    let below_ok = pos.y > 0
        && can_fall_into(
            world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y - 1, pos.z)) >> 4,
        );
    if !below_ok {
        return;
    }
    let meta = (state & 0x0F) as u8;
    world.set_block_in_dim(dimension, pos, block_states::AIR);
    broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));

    let entity_id = *next_entity_id;
    *next_entity_id += 1;
    let fx = f64::from(pos.x) + 0.5;
    let fy = f64::from(pos.y);
    let fz = f64::from(pos.z) + 0.5;
    let data = i32::from(block_id) | (i32::from(meta) << 12);
    broadcast_dim(
        players,
        dimension,
        &pkt_spawn_object(entity_id, 70, fx, fy, fz, 0.0, 0.0, data, 0.0, 0.0, 0.0),
    );
    let falling = ActiveFallingBlock {
        entity_id: entity_id,
        dimension: dimension,
        block_id: block_id,
        meta,
        x: fx,
        y: fy,
        z: fz,
        vx: 0.0,
        vy: 0.0,
        vz: 0.0,
        fall_distance: 0.0,
        fall_time: 0,
    };
    // Notify neighbors so the next block above schedules its staggered +2/+5 tick fall!
    on_block_changed_in_dim(dimension, pos, world, players, next_entity_id);
    // Java runs entity updates after scheduled block ticks. Existing entities
    // have already moved in this loop, so advance only the new one here.
    advance_falling_blocks([falling], world, players, next_entity_id);
}

/// Advance all live `EntityFallingBlock` entities (`S0E obj_type=70`) at 20 TPS matching `EntityFallingBlock.onUpdate`:
/// supports horizontal velocity (`vx`, `vz`), Cobweb (`30`) slowdown (`0.25x XZ / 0.05x Y`), `doEntityDrops` gamerule,
/// exact vanilla `0.98³` Anvil fall damage AABB with 25% helmet reduction & durability on armored mobs + players,
/// and full `on_block_changed_in_dim` on landing!
pub(crate) fn tick_falling_blocks(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if world.falling_blocks.is_empty() {
        return;
    }
    let active = std::mem::take(&mut world.falling_blocks);
    world.falling_blocks.reserve(active.len());
    advance_falling_blocks(active, world, players, next_entity_id);
}

fn advance_falling_blocks(
    active: impl IntoIterator<Item = ActiveFallingBlock>,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    for mut fb in active {
        fb.fall_time = fb.fall_time.saturating_add(1);
        fb.vy -= 0.03999999910593033;

        // Vanilla `Entity.setInWeb` (`BlockWeb.onEntityCollidedWithBlock`): cobweb slows falling blocks
        // (`motionX *= 0.25, motionY *= 0.05, motionZ *= 0.25`, resetting `fallDistance = 0.0F`)!
        let cur_cell_x = fb.x.floor() as i32;
        let cur_cell_y = fb.y.floor() as i32;
        let cur_cell_z = fb.z.floor() as i32;
        let current_cell_block_id = if (0..256).contains(&cur_cell_y) {
            world.get_block_in_dim(fb.dimension, BlockPos::new(cur_cell_x, cur_cell_y, cur_cell_z))
                >> 4
        } else {
            0
        };
        let in_cobweb = current_cell_block_id == 30;
        let in_water = matches!(current_cell_block_id, 8 | 9);
        if in_cobweb {
            fb.vx *= 0.25;
            fb.vy *= 0.05;
            fb.vz *= 0.25;
            fb.fall_distance = 0.0;
        }
        if in_water {
            fb.fall_distance = 0.0;
        }

        // Horizontal movement with simple solid-wall collision stop (`vx`, `vz`).
        let mut next_x = fb.x + fb.vx;
        let mut next_z = fb.z + fb.vz;
        if fb.vx.abs() > 1e-6 && (0..256).contains(&cur_cell_y) {
            let check_x = (if fb.vx > 0.0 { next_x + 0.49 } else { next_x - 0.49 }).floor() as i32;
            let block_state = world.get_block_in_dim(fb.dimension, BlockPos::new(check_x, cur_cell_y, cur_cell_z));
            if block_collision_box(block_state >> 4, block_state & 0x0F, BlockPos::new(check_x, cur_cell_y, cur_cell_z))
                .is_some()
            {
                next_x = fb.x;
                fb.vx = 0.0;
            }
        }
        if fb.vz.abs() > 1e-6 && (0..256).contains(&cur_cell_y) {
            let check_z = (if fb.vz > 0.0 { next_z + 0.49 } else { next_z - 0.49 }).floor() as i32;
            let block_state = world.get_block_in_dim(
                fb.dimension,
                BlockPos::new(next_x.floor() as i32, cur_cell_y, check_z),
            );
            if block_collision_box(
                block_state >> 4,
                block_state & 0x0F,
                BlockPos::new(next_x.floor() as i32, cur_cell_y, check_z),
            )
            .is_some()
            {
                next_z = fb.z;
                fb.vz = 0.0;
            }
        }
        fb.x = next_x;
        fb.z = next_z;
        let next_y = fb.y + fb.vy;

        // Exact vanilla `Entity.onEntityUpdate`: silent void kill at `posY < -64.0` (no drop).
        if next_y < -64.0 {
            broadcast_dim(players, fb.dimension, &pkt_destroy_entities(&[fb.entity_id]));
            continue;
        }

        let bx = fb.x.floor() as i32;
        let bz = fb.z.floor() as i32;
        let start_cell = (fb.y - 1e-6).floor() as i32;
        let end_cell = (next_y - 1e-6).floor().max(0.0) as i32;

        let mut landed: Option<f64> = None;
        if fb.vy <= 0.0 {
            for cy in (end_cell..=start_cell.min(255)).rev() {
                if cy < 0 {
                    break;
                }
                let block_pos = BlockPos::new(bx, cy, bz);
                let block_state = world.get_block_in_dim(fb.dimension, block_pos);
                let top_opt = if (block_state >> 4) == 36 {
                    // Moving Piston (`BlockPistonMoving`): keep inside cell `cy` when partially extended
                    // so `dest` resolves to Block `36` matching `EntityFallingBlock.java:97`.
                    Some(if fb.y >= f64::from(cy) + 0.99 {
                        f64::from(cy) + 1.0
                    } else {
                        f64::from(cy) + 0.5
                    })
                } else {
                    falling_block_collision_top(block_state, block_pos)
                };
                if let Some(top_y) = top_opt
                    && next_y <= top_y
                    && fb.y >= top_y - 0.5
                {
                    landed = Some(top_y);
                    break;
                }
            }
        }

        if let Some(land_y) = landed {
            let dest = BlockPos::new(bx, (land_y.floor() as i32).clamp(0, 255), bz);
            if land_y < fb.y {
                fb.fall_distance += (fb.y - land_y) as f32;
            }
            // Exact vanilla `EntityFallingBlock.java:91-97`:
            // while sitting on/inside a Moving Piston (`Blocks.piston_extension`, block 36),
            // do NOT solidify or break into an item — damp velocity and keep falling entity alive!
            if (world.get_block_in_dim(fb.dimension, dest) >> 4) == 36 {
                fb.y = land_y;
                fb.vx *= 0.699999988079071;
                fb.vz *= 0.699999988079071;
                fb.vy *= -0.5;
                fb.fall_distance = 0.0;
                broadcast_dim(
                    players,
                    fb.dimension,
                    &pkt_entity_teleport(fb.entity_id, fb.x, fb.y, fb.z, 0.0, 0.0, true),
                );
                broadcast_dim(
                    players,
                    fb.dimension,
                    &pkt_entity_velocity(fb.entity_id, fb.vx, fb.vy, fb.vz),
                );
                world.falling_blocks.push(fb);
                continue;
            }
            broadcast_dim(players, fb.dimension, &pkt_destroy_entities(&[fb.entity_id]));

            let fall_blocks = fb.fall_distance.max(0.0);
            let state = (fb.block_id << 4) | u16::from(fb.meta & 0x0F);

            // Anvil fall entity damage (`EntityFallingBlock.fall`, `EntityFallingBlock.java:43, 140-164`):
            // exact vanilla `0.98³` entity AABB around `(fb.x, land_y, fb.z)`!
            let mut anvil_shattered = false;
            let mut place_state = state;
            if fb.block_id == 145 {
                let damage = anvil_fall_damage(fall_blocks);
                if damage > 0.0 {
                    let a_min = [fb.x - 0.49, land_y, fb.z - 0.49];
                    let a_max = [fb.x + 0.49, land_y + 0.98, fb.z + 0.49];

                    let hit_players: Vec<u64> = players
                        .values()
                        .filter(|p| {
                            !p.is_dead
                                && p.gamemode != 3
                                && p.dimension == fb.dimension
                                && aabb_intersects(
                                    [p.x - 0.3, p.y, p.z - 0.3],
                                    [p.x + 0.3, p.y + 1.8, p.z + 0.3],
                                    a_min,
                                    a_max,
                                )
                        })
                        .map(|p| p.conn_id)
                        .collect();
                    for cid in hit_players {
                        // Pass raw `dmg` directly to `damage_player`: `damage_player_ex` (`player.rs`)
                        // already applies exact vanilla `EntityLivingBase.attackEntityFrom` (`EntityLivingBase.java:628-631`)
                        // single helmet durability wear & `* 0.75` damage reduction before `hurtResistantTime`!
                        damage_player(
                            cid,
                            damage,
                            DamageSourceKind::Melee,
                            "was squashed by a falling anvil",
                            false,
                            world,
                            players,
                            next_entity_id,
                        );
                    }

                    // Mobs overlapping the `0.98³` Anvil AABB (with 25% helmet reduction & helmet durability damage!).
                    let hit_mobs: Vec<i32> = world
                        .mobs
                        .iter()
                        .filter(|m| {
                            if m.dimension != fb.dimension || m.hp <= 0.0 {
                                return false;
                            }
                            let slime_sz = world
                                .mob_extra
                                .get(&m.entity_id)
                                .map(|e| e.slime_size.max(1))
                                .unwrap_or(1);
                            let (mw, mh) = mob_hitbox_size(m.mob_type, m.is_baby, slime_sz);
                            let hw = mw * 0.5;
                            aabb_intersects(
                                [m.x - hw, m.y, m.z - hw],
                                [m.x + hw, m.y + mh, m.z + hw],
                                a_min,
                                a_max,
                            )
                        })
                        .map(|m| m.entity_id)
                        .collect();
                    for meid in hit_mobs {
                        let mut eff_mob_dmg = damage;
                        let mut break_mob_helmet = false;
                        if let Some(ex) = world.mob_extra.get_mut(&meid)
                            && let Some(helm) = ex.equipment[4].as_mut()
                        {
                            let max_d = max_tool_durability(helm.item_id);
                            if max_d > 0 {
                                eff_mob_dmg *= 0.75;
                                let h_dmg =
                                    (damage * 4.0 + world.rng.next_float() * damage * 2.0) as i16;
                                let unbreaking =
                                    applied_enchantment_level(helm, EnchantmentId::Unbreaking)
                                        .max(0);
                                let prob = unbreaking_damage_probability(unbreaking, true);
                                let mut applied = 0i16;
                                for _ in 0..h_dmg.max(1) {
                                    if prob >= 1.0 || world.rng.next_double() < prob {
                                        applied += 1;
                                    }
                                }
                                if applied > 0 {
                                    helm.damage = helm.damage.saturating_add(applied);
                                    if helm.damage > max_d {
                                        break_mob_helmet = true;
                                    }
                                }
                            }
                        }
                        damage_mob_by_id(
                            meid,
                            eff_mob_dmg,
                            [0.0, 0.0, 0.0],
                            0,
                            None,
                            0,
                            world,
                            players,
                            next_entity_id,
                        );
                        if break_mob_helmet {
                            if let Some(ex) = world.mob_extra.get_mut(&meid) {
                                ex.equipment[4] = None;
                            }
                            broadcast_dim(
                                players,
                                fb.dimension,
                                &pkt_entity_equipment(meid, 4, None),
                            );
                        }
                    }

                    // Armor Stands overlapping the `0.98³` Anvil AABB:
                    // Note: vanilla `EntityArmorStand.attackEntityFrom` (`EntityArmorStand.java:385-388`) ignores
                    // `"anvil"` damage, so Armor Stands survive falling anvils unharmed (verified against 1.8.9).
                }
                // Exact vanilla `EntityFallingBlock.fall` (`EntityFallingBlock.java:154`):
                // damage probability = `0.05 + (ceil(fall - 1) * 0.05)`!
                if fall_blocks > 1.0 {
                    let dmg_prob = 0.05 + ((fall_blocks - 1.0).ceil().max(0.0) as f32) * 0.05;
                    if world.rng.next_float() < dmg_prob {
                        if let Some(next_m) = next_anvil_damage_meta(fb.meta) {
                            place_state = (145 << 4) | u16::from(next_m);
                        } else {
                            anvil_shattered = true;
                        }
                    }
                }
            }

            let dest_state = world.get_block_in_dim(fb.dimension, dest);
            let below_can_fall = dest.y > 0
                && can_fall_into(
                    world.get_block_in_dim(fb.dimension, BlockPos::new(dest.x, dest.y - 1, dest.z))
                        >> 4,
                );

            if anvil_shattered {
                broadcast_effect_near(players, fb.dimension, 1020, dest, 0);
            } else if is_replaceable_block(dest_state) && !below_can_fall {
                world.set_block_in_dim(fb.dimension, dest, place_state);
                broadcast_dim(players, fb.dimension, &pkt_block_change(dest, place_state));
                if fb.block_id == 145 {
                    // Vanilla `BlockAnvil.onEndFalling` (`BlockAnvil.java:82`): `S28(1022)`!
                    broadcast_effect_near(players, fb.dimension, 1022, dest, 0);
                }
                // Full `on_block_changed_in_dim` handles farmland crushing, lava mixing, sponge, support & redstone!
                on_block_changed_in_dim(fb.dimension, dest, world, players, next_entity_id);
            } else if world.gamerules.do_entity_drops {
                // Non-replaceable block at landing cell (e.g. Torch `50`, bottom slab, carpet, rail, flower) -> drop item!
                let drop_dmg = if fb.block_id == 145 {
                    (((place_state & 0x0F) >> 2) & 3) as i16
                } else if fb.block_id == 12 {
                    i16::from(fb.meta & 1)
                } else {
                    0
                };
                spawn_dropped_item_at_in_dim(
                    fb.dimension,
                    fb.x,
                    land_y + 0.5,
                    fb.z,
                    ItemStack::new(fb.block_id as i16, 1, drop_dmg),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
            continue;
        }

        if !in_cobweb && !in_water && next_y < fb.y {
            fb.fall_distance += (fb.y - next_y) as f32;
        }
        fb.y = next_y;
        let new_block_y = fb.y.floor() as i32;
        // Exact vanilla `EntityFallingBlock.java:129-135`:
        // `(fallTime > 100 && (blockY < 1 || blockY > 256)) || fallTime > 600` -> drop item (if doEntityDrops) & setDead!
        if (fb.fall_time > 100 && !(1..=256).contains(&new_block_y)) || fb.fall_time > 600 {
            broadcast_dim(players, fb.dimension, &pkt_destroy_entities(&[fb.entity_id]));
            if world.gamerules.do_entity_drops {
                let drop_dmg = if fb.block_id == 145 {
                    i16::from((fb.meta >> 2) & 3)
                } else if fb.block_id == 12 {
                    i16::from(fb.meta & 1)
                } else {
                    0
                };
                spawn_dropped_item_at_in_dim(
                    fb.dimension,
                    fb.x,
                    fb.y + 0.5,
                    fb.z,
                    ItemStack::new(fb.block_id as i16, 1, drop_dmg),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
            continue;
        }
        fb.vx *= 0.9800000190734863;
        fb.vy *= 0.9800000190734863;
        fb.vz *= 0.9800000190734863;
        broadcast_dim(
            players,
            fb.dimension,
            &pkt_entity_teleport(fb.entity_id, fb.x, fb.y, fb.z, 0.0, 0.0, false),
        );
        broadcast_dim(
            players,
            fb.dimension,
            &pkt_entity_velocity(fb.entity_id, fb.vx, fb.vy, fb.vz),
        );
        world.falling_blocks.push(fb);
    }
}

/// Unified vanilla 1.8.9 `World.notifyNeighborsOfStateChange` hook:
/// runs cascading neighbor support pop-offs, falling sand/gravel/dragon-egg/anvil columns,
/// neighbor fluid updates, and redstone propagation after ANY block mutation!
pub(crate) fn on_block_changed_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    // Vanilla `BlockPistonExtension.onNeighborBlockChange` (`BlockPistonExtension.java:160-169`):
    // if `pos` itself is an orphaned Piston Head (`34`) whose paired extended base behind it is missing/mismatched, remove it immediately.
    let self_state = world.get_block_in_dim(dimension, pos);
    if (self_state >> 4) == 34 && !can_block_stay_in_dim(dimension, pos, self_state, world) {
        world.set_block_in_dim(dimension, pos, block_states::AIR);
        broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
    }
    // Vanilla `EntityLeashKnot.onValidSurface` (`EntityLeashKnot.java:110-112`):
    // destroy attached LeashKnot immediately when its supporting fence block is broken or replaced.
    if !matches!(self_state >> 4, 85 | 113 | 188..=192)
        && let Some(knot_eid) = world.leash_knots.remove(&(dimension as i8, pos))
    {
        let mut untied = 0usize;
        for m in &mut world.mobs {
            if m.dimension == dimension && m.leashed_to_fence == Some((pos, knot_eid)) {
                m.leashed_to_fence = None;
                broadcast_dim(players, dimension, &pkt_entity_attach(m.entity_id, -1, true));
                untied += 1;
            }
        }
        broadcast_dim(players, dimension, &pkt_destroy_entities(&[knot_eid]));
        for _ in 0..untied {
            spawn_dropped_item_at_in_dim(
                dimension,
                f64::from(pos.x) + 0.5,
                f64::from(pos.y) + 0.5,
                f64::from(pos.z) + 0.5,
                ItemStack::new(420, 1, 0),
                10,
                world,
                players,
                next_entity_id,
            );
        }
    }
    // Vanilla `BlockFarmland.onNeighborBlockChange` (`BlockFarmland.java:88-93`):
    // revert Farmland (`60`) to Dirt (`3`) whenever a solid block sits directly above it!
    if pos.y > 0 && valkyria_world::interactions::is_material_solid(self_state) {
        let below = BlockPos::new(pos.x, pos.y - 1, pos.z);
        if (world.get_block_in_dim(dimension, below) >> 4) == 60 {
            world.set_block_in_dim(dimension, below, block_states::DIRT);
            broadcast_dim(players, dimension, &pkt_block_change(below, block_states::DIRT));
        }
    }
    if (self_state >> 4) == 60 && pos.y + 1 < 256 {
        let above = BlockPos::new(pos.x, pos.y + 1, pos.z);
        if valkyria_world::interactions::is_material_solid(world.get_block_in_dim(dimension, above)) {
            world.set_block_in_dim(dimension, pos, block_states::DIRT);
            broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::DIRT));
        }
    }
    // Vanilla `BlockSponge.onBlockAdded` / `onNeighborBlockChange` (`BlockSponge.java:43-53`):
    // Dry Sponge (`19:0`) absorbs water whenever placed OR when ANY adjacent block changes (water flows/poured, piston push, /setblock)!
    if self_state == (19 << 4) {
        absorb_sponge_water(dimension, pos, world, players, next_entity_id);
    }
    // Vanilla `BlockLiquid.onNeighborBlockChange` (`BlockLiquid.java:154-156`):
    // trigger immediate Lava+Water mixing on `pos` AND on adjacent Lava neighbors (so placing Water next to Lava mixes at tick 0)!
    if matches!(self_state >> 4, 10 | 11) {
        let _ = check_lava_mixing_in_dim(dimension, pos, world, players);
    }
    super::fluids::notify_liquid_neighbors(dimension, pos, world, players, next_entity_id);
    for face in valkyria_core::Face::ALL {
        let [dx, dy, dz] = face.normal();
        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if world.get_block_in_dim(dimension, neighbor_pos) >> 4 == 138 {
            // Vanilla `BlockBeacon.onNeighborBlockChange` (`BlockBeacon.java:75-81`):
            // immediately recompute beacon pyramid levels & broadcast S35 action 3 on neighbor change!
            let _ = update_beacon_levels_in_dim(dimension, neighbor_pos, world, players);
        }
    }
    if (self_state >> 4) == 138 {
        let _ = update_beacon_levels_in_dim(dimension, pos, world, players);
    }
    check_neighbor_support_in_dim(dimension, pos, world, players, next_entity_id);
    settle_falling_column_in_dim(dimension, pos, world, players, next_entity_id);
    if pos.y + 1 < 256 {
        settle_falling_column_in_dim(
            dimension,
            BlockPos::new(pos.x, pos.y + 1, pos.z),
            world,
            players,
            next_entity_id,
        );
    }
    propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
    // Queue chunk light & cross-chunk border recomputation (deduplicated once per server tick).
    let cx = pos.x.div_euclid(16);
    let cz = pos.z.div_euclid(16);
    world.dirty_light_chunks.insert((dimension, cx, cz));
}
