use std::collections::{HashMap, HashSet, VecDeque};

use valkyria_core::BlockPos;
use valkyria_nbt::ItemStack;

use crate::*;

/// Locate the northwest `(min_x, min_z)` corner of a `2×2` sapling square of `species` containing `pos`.
fn find_2x2_sapling_origin(
    dimension: i32,
    pos: BlockPos,
    species: u16,
    world: &mut ServerWorld,
) -> Option<BlockPos> {
    let sp = species & 7;
    for (ox, oz) in [(0, 0), (-1, 0), (0, -1), (-1, -1)] {
        let base = BlockPos::new(pos.x + ox, pos.y, pos.z + oz);
        let mut all_match = true;
        'square: for ix in 0..=1 {
            for iz in 0..=1 {
                let block_state = world.get_block_in_dim(
                    dimension,
                    BlockPos::new(base.x + ix, base.y, base.z + iz),
                );
                if (block_state >> 4) != 6 || (block_state & 7) != sp {
                    all_match = false;
                    break 'square;
                }
            }
        }
        if all_match {
            return Some(base);
        }
    }
    None
}

/// Grow a sapling at `pos` into its exact vanilla 1.8.9 species tree:
/// Oak (`17:0`/`18:0`), Spruce (`17:1`/`18:1`, including `2×2` Mega Spruce with podzol),
/// Birch (`17:2`/`18:2`), Jungle (`17:3`/`18:3`, including `2×2` Giant Jungle with vines & branches),
/// Acacia (`162:0`/`161:0` bent trunk), and `2×2`-only Dark Oak (`162:1`/`161:1`).
pub(crate) fn grow_sapling_tree(
    dimension: i32,
    pos: BlockPos,
    species: u16,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let sp = species & 7;
    let (log_state, leaf_state) = match sp {
        0 => (17 << 4, 18 << 4),              // Oak
        1 => ((17 << 4) | 1, (18 << 4) | 1),  // Spruce
        2 => ((17 << 4) | 2, (18 << 4) | 2),  // Birch
        3 => ((17 << 4) | 3, (18 << 4) | 3),  // Jungle
        4 => (162 << 4, 161 << 4),            // Acacia (`log2:0`, `leaves2:0`)
        _ => ((162 << 4) | 1, (161 << 4) | 1), // Dark Oak (`log2:1`, `leaves2:1`)
    };

    let can_replace = |block_id: u16| matches!(block_id, 0 | 6 | 18 | 106 | 161);
    // Vanilla `WorldGenTrees.generate`: verify vertical trunk clearance above the sapling before growing!
    let min_clearance = if sp == 5 { 6 } else { 4 };
    if pos.y + min_clearance + 1 >= 256 {
        return;
    }
    for dy in 1..=min_clearance {
        let check_block_id = world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y + dy, pos.z)) >> 4;
        if !can_replace(check_block_id) {
            return;
        }
    }

    let place_if_replaceable = |world: &mut ServerWorld, block_pos: BlockPos, state: u16| {
        if (0..256).contains(&block_pos.y) && can_replace(world.get_block_in_dim(dimension, block_pos) >> 4) {
            world.set_block_in_dim(dimension, block_pos, state);
            broadcast_dim(players, dimension, &pkt_block_change(block_pos, state));
        }
    };

    let clear_2x2_saplings = |world: &mut ServerWorld, origin: BlockPos| {
        for ix in 0..=1 {
            for iz in 0..=1 {
                let sp_pos = BlockPos::new(origin.x + ix, origin.y, origin.z + iz);
                world.set_block_in_dim(dimension, sp_pos, block_states::AIR);
                broadcast_dim(players, dimension, &pkt_block_change(sp_pos, block_states::AIR));
            }
        }
    };

    // Exact `WorldGenAbstractTree.func_175921_a` (`WorldGenAbstractTree.java:30-34`):
    // convert the soil block directly under the trunk to `Blocks.dirt` if not already `Blocks.dirt`.
    let set_dirt_at = |world: &mut ServerWorld, block_pos: BlockPos| {
        if (0..256).contains(&block_pos.y) && (world.get_block_in_dim(dimension, block_pos) >> 4) != 3 {
            world.set_block_in_dim(dimension, block_pos, 3 << 4);
            broadcast_dim(players, dimension, &pkt_block_change(block_pos, 3 << 4));
        }
    };
    let set_2x2_dirt_below = |world: &mut ServerWorld, origin: BlockPos| {
        for ix in 0..=1 {
            for iz in 0..=1 {
                set_dirt_at(world, BlockPos::new(origin.x + ix, origin.y - 1, origin.z + iz));
            }
        }
    };

    match sp {
        // Spruce: 2x2 Mega Spruce (`WorldGenMegaPineTree`) if in a 2x2 sapling square, else 1x1 Spruce
        1 => {
            if let Some(origin) = find_2x2_sapling_origin(dimension, pos, 1, world) {
                let trunk_height = 15 + (world.rng.next_int(14) as i32); // 15..=28
                if origin.y + trunk_height + 2 >= 256 {
                    return;
                }
                set_2x2_dirt_below(world, origin);
                clear_2x2_saplings(world, origin);
                // 2x2 spruce trunk
                for dy in 0..trunk_height {
                    for ix in 0..=1 {
                        for iz in 0..=1 {
                            let tp = BlockPos::new(origin.x + ix, origin.y + dy, origin.z + iz);
                            place_if_replaceable(world, tp, log_state);
                        }
                    }
                }
                // Tapered conical needle crown (`WorldGenMegaPineTree.createCrown`)
                let top_y = origin.y + trunk_height;
                let crown_depth = 5 + (world.rng.next_int(6) as i32); // 5..=10 layers
                let mut prev_radius = -1i32;
                for y in (top_y - crown_depth..=top_y + 1).rev() {
                    let from_top = (top_y + 1) - y;
                    let radius = if from_top == 0 {
                        0
                    } else if from_top == 1 {
                        1
                    } else {
                        let base = (from_top / 2 + 1).min(3);
                        if prev_radius >= base {
                            (base - 1).max(1)
                        } else {
                            base
                        }
                    };
                    prev_radius = radius;
                    for dx in -radius..=(radius + 1) {
                        for dz in -radius..=(radius + 1) {
                            // Distance from 2x2 core `(0..=1, 0..=1)`
                            let cx = if dx < 0 { -dx } else if dx > 1 { dx - 1 } else { 0 };
                            let cz = if dz < 0 { -dz } else if dz > 1 { dz - 1 } else { 0 };
                            // Exact `WorldGenHugeTrees.func_175925_a` (`WorldGenHugeTrees.java:78-97`): `cx*cx + cz*cz <= radius*radius`
                            if radius > 0 && cx * cx + cz * cz > radius * radius {
                                continue;
                            }
                            let lp = BlockPos::new(origin.x + dx, y, origin.z + dz);
                            place_if_replaceable(world, lp, leaf_state);
                        }
                    }
                }
                // Podzol (`dirt:2`) conversion around the 2x2 base (`WorldGenMegaPineTree.placePodzolCircle`)
                let podzol = (3 << 4) | 2;
                for dx in -4..=5 {
                    for dz in -4..=5 {
                        let cx = if dx < 0 { -dx } else if dx > 1 { dx - 1 } else { 0 };
                        let cz = if dz < 0 { -dz } else if dz > 1 { dz - 1 } else { 0 };
                        if cx * cx + cz * cz > 18 {
                            continue;
                        }
                        for dy in (-2..=1).rev() {
                            let gp = BlockPos::new(origin.x + dx, origin.y + dy, origin.z + dz);
                            if !(0..255).contains(&gp.y) {
                                continue;
                            }
                            let gst = world.get_block_in_dim(dimension, gp);
                            let gbid = gst >> 4;
                            let above_block_id = world
                                .get_block_in_dim(dimension, BlockPos::new(gp.x, gp.y + 1, gp.z))
                                >> 4;
                            if (gbid == 2 || (gbid == 3 && (gst & 0x0F) == 0))
                                && block_light_opacity(above_block_id) < 15
                            {
                                world.set_block_in_dim(dimension, gp, podzol);
                                broadcast_dim(players, dimension, &pkt_block_change(gp, podzol));
                                break;
                            }
                        }
                    }
                }
                return;
            }

            // 1x1 Spruce: taller conical pine canopy
            let trunk_height = 6 + (world.rng.next_int(4) as i32);
            if pos.y + trunk_height + 2 >= 256 {
                return;
            }
            set_dirt_at(world, BlockPos::new(pos.x, pos.y - 1, pos.z));
            for dy in 0..trunk_height {
                let tp = BlockPos::new(pos.x, pos.y + dy, pos.z);
                if dy == 0 {
                    world.set_block_in_dim(dimension, tp, log_state);
                    broadcast_dim(players, dimension, &pkt_block_change(tp, log_state));
                } else {
                    place_if_replaceable(world, tp, log_state);
                }
            }
            let top_y = pos.y + trunk_height;
            let layers: &[(i32, i32)] = &[(-3, 2), (-2, 1), (-1, 2), (0, 1), (1, 0)];
            for &(dy, radius) in layers {
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        if radius > 0 && dx.abs() == radius && dz.abs() == radius {
                            continue;
                        }
                        let lp = BlockPos::new(pos.x + dx, top_y + dy, pos.z + dz);
                        place_if_replaceable(world, lp, leaf_state);
                    }
                }
            }
        }
        // Jungle: 2x2 Giant Jungle (`WorldGenMegaJungle`) if in a 2x2 sapling square, else 1x1 Jungle
        3 => {
            if let Some(origin) = find_2x2_sapling_origin(dimension, pos, 3, world) {
                let trunk_height = 14 + (world.rng.next_int(15) as i32); // 14..=28
                if origin.y + trunk_height + 3 >= 256 {
                    return;
                }
                set_2x2_dirt_below(world, origin);
                clear_2x2_saplings(world, origin);
                // 2x2 jungle trunk
                for dy in 0..trunk_height {
                    for ix in 0..=1 {
                        for iz in 0..=1 {
                            let tp = BlockPos::new(origin.x + ix, origin.y + dy, origin.z + iz);
                            place_if_replaceable(world, tp, log_state);
                        }
                    }
                }
                // Wide top canopy around 2x2 center (`WorldGenHugeTrees.func_175925_a`: `cx*cx + cz*cz <= radius*radius`)
                let top_y = origin.y + trunk_height;
                for &(dy, radius) in &[(-2i32, 4i32), (-1, 4), (0, 3), (1, 2)] {
                    for dx in -radius..=(radius + 1) {
                        for dz in -radius..=(radius + 1) {
                            let cx = if dx < 0 { -dx } else if dx > 1 { dx - 1 } else { 0 };
                            let cz = if dz < 0 { -dz } else if dz > 1 { dz - 1 } else { 0 };
                            if cx * cx + cz * cz > radius * radius {
                                continue;
                            }
                            let lp = BlockPos::new(origin.x + dx, top_y + dy, origin.z + dz);
                            place_if_replaceable(world, lp, leaf_state);
                        }
                    }
                }
                // Side branches with small leaf crowns (`WorldGenMegaJungle.java`)
                let mut branch_y = origin.y + trunk_height - 2 - (world.rng.next_int(4) as i32);
                let min_branch_y = origin.y + trunk_height / 2;
                while branch_y > min_branch_y {
                    let angle = world.rng.next_double() * std::f64::consts::TAU;
                    let dir_x = angle.cos();
                    let dir_z = angle.sin();
                    let mut bx = origin.x;
                    let mut bz = origin.z;
                    let mut by = branch_y;
                    let branch_len = 3 + (world.rng.next_int(3) as i32);
                    for step in 1..=branch_len {
                        bx = origin.x + (0.5 + dir_x * f64::from(step)).floor() as i32;
                        bz = origin.z + (0.5 + dir_z * f64::from(step)).floor() as i32;
                        by = branch_y + step / 2;
                        place_if_replaceable(world, BlockPos::new(bx, by, bz), log_state);
                    }
                    // Branch tip leaf cluster
                    for ldy in 0..=1i32 {
                        let lr = if ldy == 0 { 2i32 } else { 1i32 };
                        for ldx in -lr..=lr {
                            for ldz in -lr..=lr {
                                if ldx.abs() == lr && ldz.abs() == lr {
                                    continue;
                                }
                                place_if_replaceable(
                                    world,
                                    BlockPos::new(bx + ldx, by + ldy, bz + ldz),
                                    leaf_state,
                                );
                            }
                        }
                    }
                    branch_y -= 2 + (world.rng.next_int(4) as i32);
                }
                // Vines (`106`) along all 8 outer sides of the 2x2 trunk (`meta` bits: 1=S, 2=W, 4=N, 8=E wall)
                let vine_offsets: [(i32, i32, u16); 8] = [
                    (0, -1, 1),  // North of NW log -> attached to South (+Z)
                    (1, -1, 1),  // North of NE log -> attached to South (+Z)
                    (2, 0, 2),   // East of NE log -> attached to West (-X)
                    (2, 1, 2),   // East of SE log -> attached to West (-X)
                    (0, 2, 4),   // South of SW log -> attached to North (-Z)
                    (1, 2, 4),   // South of SE log -> attached to North (-Z)
                    (-1, 0, 8),  // West of NW log -> attached to East (+X)
                    (-1, 1, 8),  // West of SW log -> attached to East (+X)
                ];
                for dy in 1..trunk_height {
                    for &(vx, vz, vmeta) in &vine_offsets {
                        if world.rng.next_int(3) != 0 {
                            continue;
                        }
                        let vp = BlockPos::new(origin.x + vx, origin.y + dy, origin.z + vz);
                        if (0..256).contains(&vp.y) && (world.get_block_in_dim(dimension, vp) >> 4) == 0 {
                            let vst = (106 << 4) | vmeta;
                            world.set_block_in_dim(dimension, vp, vst);
                            broadcast_dim(players, dimension, &pkt_block_change(vp, vst));
                        }
                    }
                }
                return;
            }

            // 1x1 Jungle fallback
            let trunk_height = 4 + (world.rng.next_int(7) as i32);
            if pos.y + trunk_height + 2 >= 256 {
                return;
            }
            set_dirt_at(world, BlockPos::new(pos.x, pos.y - 1, pos.z));
            for dy in 0..trunk_height {
                let tp = BlockPos::new(pos.x, pos.y + dy, pos.z);
                if dy == 0 {
                    world.set_block_in_dim(dimension, tp, log_state);
                    broadcast_dim(players, dimension, &pkt_block_change(tp, log_state));
                } else {
                    place_if_replaceable(world, tp, log_state);
                }
            }
            let top_y = pos.y + trunk_height;
            for dy in -2..=1i32 {
                let radius: i32 = if dy <= -1 { 2 } else { 1 };
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        if dy == 1 && dx.abs() == 1 && dz.abs() == 1 {
                            continue;
                        }
                        let lp = BlockPos::new(pos.x + dx, top_y + dy, pos.z + dz);
                        place_if_replaceable(world, lp, leaf_state);
                    }
                }
            }
        }
        // Acacia: bent/diagonal trunk + flat wide canopy (`log2:0`, `leaves2:0`)
        4 => {
            let trunk_height = 5 + (world.rng.next_int(3) as i32);
            if pos.y + trunk_height + 2 >= 256 {
                return;
            }
            let (bend_dx, bend_dz) = match world.rng.next_int(4) {
                0 => (1, 0),
                1 => (-1, 0),
                2 => (0, 1),
                _ => (0, -1),
            };
            let bend_y = trunk_height / 2;
            let mut cur_x = pos.x;
            let mut cur_z = pos.z;
            set_dirt_at(world, BlockPos::new(pos.x, pos.y - 1, pos.z));
            for dy in 0..trunk_height {
                if dy >= bend_y {
                    cur_x += bend_dx;
                    cur_z += bend_dz;
                }
                let tp = BlockPos::new(cur_x, pos.y + dy, cur_z);
                if dy == 0 {
                    world.set_block_in_dim(dimension, tp, log_state);
                    broadcast_dim(players, dimension, &pkt_block_change(tp, log_state));
                } else {
                    place_if_replaceable(world, tp, log_state);
                }
            }
            let top_y = pos.y + trunk_height;
            for (dy, radius) in [(0i32, 3i32), (1, 1)] {
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        if dx.abs() == radius && dz.abs() == radius {
                            continue;
                        }
                        let lp = BlockPos::new(cur_x + dx, top_y + dy, cur_z + dz);
                        place_if_replaceable(world, lp, leaf_state);
                    }
                }
            }
        }
        // Dark Oak (`WorldGenCanopyTree`): REQUIRES a 2x2 square of Dark Oak saplings; single sapling NEVER grows!
        5 => {
            let Some(origin) = find_2x2_sapling_origin(dimension, pos, 5, world) else {
                return;
            };
            let trunk_height = 6 + (world.rng.next_int(4) as i32); // 6..=9
            if origin.y + trunk_height + 3 >= 256 {
                return;
            }
            set_2x2_dirt_below(world, origin);
            clear_2x2_saplings(world, origin);

            let (bend_dx, bend_dz) = match world.rng.next_int(4) {
                0 => (1, 0),
                1 => (-1, 0),
                2 => (0, 1),
                _ => (0, -1),
            };
            let bend_start = (trunk_height - 1 - (world.rng.next_int(3) as i32)).max(2);
            let mut cur_x = origin.x;
            let mut cur_z = origin.z;
            let mut bends_remaining = 2u8;
            for dy in 0..trunk_height {
                if dy >= bend_start && bends_remaining > 0 {
                    cur_x += bend_dx;
                    cur_z += bend_dz;
                    bends_remaining -= 1;
                }
                for ix in 0..=1 {
                    for iz in 0..=1 {
                        let tp = BlockPos::new(cur_x + ix, origin.y + dy, cur_z + iz);
                        place_if_replaceable(world, tp, log_state);
                    }
                }
            }

            // Wide dense 5x5..7x7 canopy centered over the curved upper 2x2 trunk
            let top_y = origin.y + trunk_height;
            // Short under-canopy branch logs extending outward from upper trunk
            for &(bx, bz) in &[(-1, 0), (2, 0), (0, -1), (1, 2)] {
                if world.rng.next_int(2) == 0 {
                    place_if_replaceable(
                        world,
                        BlockPos::new(cur_x + bx, top_y - 2, cur_z + bz),
                        log_state,
                    );
                }
            }
            for &(dy, min_off, max_off, trim_corners) in &[
                (-2i32, -2i32, 3i32, true),  // 6x6 lower rim
                (-1i32, -3i32, 4i32, true),  // wide dense 7x7..8x8 main skirt
                (0i32, -2i32, 3i32, true),   // dense 6x6 upper layer
                (1i32, -1i32, 2i32, false),  // dense 4x4 crown cap
            ] {
                for dx in min_off..=max_off {
                    for dz in min_off..=max_off {
                        if trim_corners
                            && (dx == min_off || dx == max_off)
                            && (dz == min_off || dz == max_off)
                        {
                            continue;
                        }
                        let lp = BlockPos::new(cur_x + dx, top_y + dy, cur_z + dz);
                        place_if_replaceable(world, lp, leaf_state);
                    }
                }
            }
        }
        // Oak (0) & Birch (2)
        _ => {
            let trunk_height = match sp {
                2 => 5 + (world.rng.next_int(3) as i32),
                _ => 4 + (world.rng.next_int(3) as i32),
            };
            if pos.y + trunk_height + 2 >= 256 {
                return;
            }
            set_dirt_at(world, BlockPos::new(pos.x, pos.y - 1, pos.z));
            for dy in 0..trunk_height {
                let tp = BlockPos::new(pos.x, pos.y + dy, pos.z);
                if dy == 0 {
                    world.set_block_in_dim(dimension, tp, log_state);
                    broadcast_dim(players, dimension, &pkt_block_change(tp, log_state));
                } else {
                    place_if_replaceable(world, tp, log_state);
                }
            }
            let top_y = pos.y + trunk_height;
            for dy in -2..=1i32 {
                let radius: i32 = if dy <= -1 { 2 } else { 1 };
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        if dy == 1 && dx.abs() == 1 && dz.abs() == 1 {
                            continue;
                        }
                        let lp = BlockPos::new(pos.x + dx, top_y + dy, pos.z + dz);
                        place_if_replaceable(world, lp, leaf_state);
                    }
                }
            }
        }
    }
}

/// Exact vanilla 1.8.9 `WorldGenBigMushroom.generate` (`WorldGenBigMushroom.java:24-164`)
/// for Brown (`99`) and Red (`100`) Huge Mushrooms.
fn grow_huge_mushroom(
    dimension: i32,
    pos: BlockPos,
    is_red: bool,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    let height = (world.rng.next_int(3) + 4) as i32;
    if pos.y < 1 || pos.y + height + 1 >= 256 {
        return false;
    }
    let below_id = world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y - 1, pos.z)) >> 4;
    if !matches!(below_id, 2 | 3 | 110) {
        return false;
    }
    // Space check: only Air (0) or Leaves (18/161) allowed in trunk & cap volume (excluding the mushroom itself at `pos`).
    for y in pos.y..=(pos.y + 1 + height) {
        let r = if y <= pos.y + 3 { 0 } else { 3 };
        for x in (pos.x - r)..=(pos.x + r) {
            for z in (pos.z - r)..=(pos.z + r) {
                let block_pos = BlockPos::new(x, y, z);
                if block_pos == pos {
                    continue;
                }
                let block_id = world.get_block_in_dim(dimension, block_pos) >> 4;
                if !matches!(block_id, 0 | 18 | 161) {
                    return false;
                }
            }
        }
    }

    let m_bid: u16 = if is_red { 100 } else { 99 };
    world.set_block_in_dim(dimension, pos, block_states::AIR);
    let cap_start_y = if is_red {
        pos.y + height - 3
    } else {
        pos.y + height
    };

    for y in cap_start_y..=(pos.y + height) {
        let r = if !is_red {
            3
        } else if y < pos.y + height {
            2
        } else {
            1
        };
        let min_x = pos.x - r;
        let max_x = pos.x + r;
        let min_z = pos.z - r;
        let max_z = pos.z + r;
        for x in min_x..=max_x {
            for z in min_z..=max_z {
                let mut meta: u16 = 5;
                if x == min_x {
                    meta -= 1;
                } else if x == max_x {
                    meta += 1;
                }
                if z == min_z {
                    meta -= 3;
                } else if z == max_z {
                    meta += 3;
                }
                if !is_red || y < pos.y + height {
                    if (x == min_x || x == max_x) && (z == min_z || z == max_z) {
                        continue;
                    }
                    if (x == pos.x - (r - 1) && z == min_z) || (x == min_x && z == pos.z - (r - 1)) {
                        meta = 1; // NORTH_WEST
                    }
                    if (x == pos.x + (r - 1) && z == min_z) || (x == max_x && z == pos.z - (r - 1)) {
                        meta = 3; // NORTH_EAST
                    }
                    if (x == pos.x - (r - 1) && z == max_z) || (x == min_x && z == pos.z + (r - 1)) {
                        meta = 7; // SOUTH_WEST
                    }
                    if (x == pos.x + (r - 1) && z == max_z) || (x == max_x && z == pos.z + (r - 1)) {
                        meta = 9; // SOUTH_EAST
                    }
                }
                if meta == 5 && y < pos.y + height {
                    meta = 0; // ALL_INSIDE
                }
                if meta != 0 {
                    let bp = BlockPos::new(x, y, z);
                    if !valkyria_world::interactions::is_normal_cube(world.get_block_in_dim(dimension, bp)) {
                        let st = (m_bid << 4) | meta;
                        world.set_block_in_dim(dimension, bp, st);
                        broadcast_dim(players, dimension, &pkt_block_change(bp, st));
                    }
                }
            }
        }
    }
    for dy in 0..height {
        let bp = BlockPos::new(pos.x, pos.y + dy, pos.z);
        if !valkyria_world::interactions::is_normal_cube(world.get_block_in_dim(dimension, bp)) {
            let st = (m_bid << 4) | 10; // STEM
            world.set_block_in_dim(dimension, bp, st);
            broadcast_dim(players, dimension, &pkt_block_change(bp, st));
        }
    }
    true
}

/// Apply Bone Meal (`351:15`) to crops, saplings, stems, cocoa, mushrooms, tallgrass/fern, double flowers, or grass blocks.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn apply_bone_meal(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    apply_bone_meal_with_drops(dimension, pos, world, players, None)
}

pub(crate) fn apply_bone_meal_with_drops(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: Option<&mut i32>,
) -> bool {
    let block_state = world.get_block_in_dim(dimension, pos);
    let block_id = block_state >> 4;
    let meta = block_state & 0x0F;
    match block_id {
        // Wheat (59), Carrots (141), Potatoes (142), Stems (104, 105)
        59 | 104 | 105 | 141 | 142 if meta < 7 => {
            let growth = 2 + (world.rng.next_int(4) as u16);
            let new_meta = (meta + growth).min(7);
            let new_state = (block_id << 4) | new_meta;
            world.set_block_in_dim(dimension, pos, new_state);
            broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
            broadcast_effect_near(players, dimension, 2005, pos, 0);
            true
        }
        // Cocoa (127): advance growth stage `0 -> 1 -> 2` (`meta += 4`, `BlockCocoa.grow`)
        127 if (meta >> 2) < 2 => {
            let new_state = (127 << 4) | (meta + 4);
            world.set_block_in_dim(dimension, pos, new_state);
            broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
            broadcast_effect_near(players, dimension, 2005, pos, 0);
            true
        }
        // Sapling (6) -> vanilla 45% bonemeal success (`BlockSapling.canUseBonemeal`), stage `0 -> 8 -> tree`!
        6 => {
            broadcast_effect_near(players, dimension, 2005, pos, 0);
            if world.rng.next_double() < 0.45 {
                if (meta & 8) == 0 {
                    let new_state = (6 << 4) | (meta | 8);
                    world.set_block_in_dim(dimension, pos, new_state);
                } else {
                    grow_sapling_tree(dimension, pos, meta & 7, world, players);
                }
            }
            true
        }
        // Brown (39) & Red (40) Mushrooms -> vanilla 40% bonemeal chance to grow Huge Mushroom (`BlockMushroom.java:96-103`)!
        39 | 40 => {
            broadcast_effect_near(players, dimension, 2005, pos, 0);
            if world.rng.next_float() < 0.4 {
                let _ = grow_huge_mushroom(dimension, pos, block_id == 40, world, players);
            }
            true
        }
        // Tall Grass (`31:1`) -> Double Tallgrass (`175:2`), Fern (`31:2`) -> Large Fern (`175:3`) (`BlockTallGrass.java:66-85`)!
        31 if matches!(meta, 1 | 2) => {
            let above = BlockPos::new(pos.x, pos.y + 1, pos.z);
            if above.y < 256 && is_replaceable_block(world.get_block_in_dim(dimension, above)) {
                let variant = if meta == 2 { 3u16 } else { 2u16 };
                let lower_st = (175 << 4) | variant;
                let upper_st = (175 << 4) | 8;
                world.set_block_in_dim(dimension, pos, lower_st);
                world.set_block_in_dim(dimension, above, upper_st);
                broadcast_dim(players, dimension, &pkt_block_change(pos, lower_st));
                broadcast_dim(players, dimension, &pkt_block_change(above, upper_st));
            }
            broadcast_effect_near(players, dimension, 2005, pos, 0);
            true
        }
        // Double Flowers (`175:0/1/4/5`: Sunflower, Lilac, Rose Bush, Peony) -> drop 1 flower item (`BlockDoublePlant.java:195-208`)!
        175 => {
            let variant = if (meta & 8) != 0 && pos.y > 0 {
                let below = world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y - 1, pos.z));
                if (below >> 4) == 175 {
                    below & 7
                } else {
                    return false;
                }
            } else {
                meta & 7
            };
            if matches!(variant, 0 | 1 | 4 | 5) {
                if let Some(neid) = next_entity_id {
                    spawn_dropped_item_at_in_dim(
                        dimension,
                        f64::from(pos.x) + 0.5,
                        f64::from(pos.y) + 0.5,
                        f64::from(pos.z) + 0.5,
                        ItemStack::new(175, 1, variant as i16),
                        10,
                        world,
                        players,
                        neid,
                    );
                }
                broadcast_effect_near(players, dimension, 2005, pos, 0);
                true
            } else {
                false
            }
        }
        // Grass Block (2) -> exact vanilla 1.8.9 128-attempt random walk (`BlockGrass.java:70-100`),
        // ALWAYS consumes bonemeal & emits `S28(2005)` on valid Grass Block!
        2 => {
            let start = BlockPos::new(pos.x, pos.y + 1, pos.z);
            'attempt: for i in 0..128i32 {
                let mut cur = start;
                for _ in 0..(i / 16) {
                    let dx = (world.rng.next_int(3) as i32) - 1;
                    let dy = ((world.rng.next_int(3) as i32) - 1) * (world.rng.next_int(3) as i32) / 2;
                    let dz = (world.rng.next_int(3) as i32) - 1;
                    cur = BlockPos::new(cur.x + dx, cur.y + dy, cur.z + dz);
                    if !(1..256).contains(&cur.y)
                        || (world.get_block_in_dim(dimension, BlockPos::new(cur.x, cur.y - 1, cur.z)) >> 4) != 2
                        || valkyria_world::interactions::is_normal_cube(world.get_block_in_dim(dimension, cur))
                    {
                        continue 'attempt;
                    }
                }
                if (1..256).contains(&cur.y)
                    && (world.get_block_in_dim(dimension, cur) >> 4) == 0
                    && (world.get_block_in_dim(dimension, BlockPos::new(cur.x, cur.y - 1, cur.z)) >> 4) == 2
                {
                    let plant = if world.rng.next_int(8) == 0 {
                        if world.rng.next_int(2) == 0 {
                            block_states::DANDELION
                        } else {
                            block_states::POPPY
                        }
                    } else {
                        block_states::TALL_GRASS
                    };
                    world.set_block_in_dim(dimension, cur, plant);
                    broadcast_dim(players, dimension, &pkt_block_change(cur, plant));
                }
            }
            broadcast_effect_near(players, dimension, 2005, pos, 0);
            true
        }
        _ => false,
    }
}

/// Dry Sponge (19:0) absorbs water (8/9) within 7-block Manhattan BFS (`BlockSponge.java:56-90`:
/// checks `> 64` after finishing all 6 faces of the dequeued node) -> Wet Sponge (19:1) + `S28(2001, origin, 9)`
/// and runs full `on_block_changed_in_dim` around every absorbed block!
pub(crate) fn absorb_sponge_water(
    dimension: i32,
    origin: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if world.get_block_in_dim(dimension, origin) != (19 << 4) {
        return;
    }
    let mut queue: VecDeque<(BlockPos, u8)> = VecDeque::new();
    let mut visited: HashSet<BlockPos> = HashSet::new();
    let mut absorbed_positions: Vec<BlockPos> = Vec::new();
    queue.push_back((origin, 0));
    visited.insert(origin);

    while let Some((p, dist)) = queue.pop_front() {
        // EnumFacing.values() order affects the last cells absorbed at the limit.
        for face in valkyria_core::Face::ALL {
            let [dx, dy, dz] = face.normal();
            let neighbor_pos = BlockPos::new(p.x + dx, p.y + dy, p.z + dz);
            if !(0..256).contains(&neighbor_pos.y) || !visited.insert(neighbor_pos) {
                continue;
            }
            let block_id = world.get_block_in_dim(dimension, neighbor_pos) >> 4;
            if block_id == 8 || block_id == 9 {
                world.set_block_in_dim(dimension, neighbor_pos, block_states::AIR);
                broadcast_dim(players, dimension, &pkt_block_change(neighbor_pos, block_states::AIR));
                absorbed_positions.push(neighbor_pos);
                if dist < 6 {
                    queue.push_back((neighbor_pos, dist + 1));
                }
            }
        }
        if absorbed_positions.len() > 64 {
            break;
        }
    }
    if !absorbed_positions.is_empty() {
        let wet = (19 << 4) | 1;
        world.set_block_in_dim(dimension, origin, wet);
        broadcast_dim(players, dimension, &pkt_block_change(origin, wet));
        broadcast_effect_near(players, dimension, EFFECT_BLOCK_BREAK, origin, 9);
        for ap in absorbed_positions {
            on_block_changed_in_dim(dimension, ap, world, players, next_entity_id);
        }
    }
}
