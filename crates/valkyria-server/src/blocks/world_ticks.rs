use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_entities::entity::{
    hanging_center_pos, hanging_half_extents, painting_motive_pixels,
};
use valkyria_nbt::ItemStack;

use crate::*;

// ============================================================================
// Wave 4B: Hanging Entities (`EntityHanging`, `EntityItemFrame`, `EntityPainting`)
// ============================================================================

/// Compute exact vanilla 1.8.9 `EntityHanging` AABB `(min, max)` from integer `hanging_pos`,
/// pixel dimensions `(width_px, height_px)`, and horizontal facing `0..=3`.
#[inline]
pub(crate) fn hanging_aabb(
    hanging_pos: BlockPos,
    width_px: u32,
    height_px: u32,
    facing: u8,
) -> ([f64; 3], [f64; 3]) {
    let c = hanging_center_pos(
        hanging_pos.x,
        hanging_pos.y,
        hanging_pos.z,
        width_px,
        height_px,
        facing & 3,
    );
    let (hx, hy, hz) = hanging_half_extents(width_px, height_px, facing & 3);
    (
        [c[0] - hx, c[1] - hy, c[2] - hz],
        [c[0] + hx, c[1] + hy, c[2] + hz],
    )
}

/// Vanilla 1.8.9 `EntityHanging.onValidSurface()` wall support check (`EntityHanging.java:105`):
/// solid block material OR redstone diode (`93 | 94 | 149 | 150`).
#[inline]
pub(crate) fn is_hanging_support_block(state: u16) -> bool {
    valkyria_world::interactions::is_material_solid(state)
        || matches!(state >> 4, 93 | 94 | 149 | 150)
}

/// Exact vanilla 1.8.9 `EntityHanging.onValidSurface()` (`EntityHanging.java:92-119`):
/// 1. AABB must not intersect any solid colliding block.
/// 2. Support wall grid `(w_blk x h_blk)` behind `hanging_pos` along `rotateYCCW()` and `+Y`
///    must all satisfy `is_hanging_support_block`.
/// 3. AABB must not overlap any other hanging entity (`item_frames` or `paintings`) in `dim`.
pub(crate) fn hanging_on_valid_surface(
    dimension: i32,
    hanging_pos: BlockPos,
    width_px: u32,
    height_px: u32,
    facing: u8,
    ignore_eid: Option<i32>,
    world: &mut ServerWorld,
) -> bool {
    if !(0..256).contains(&hanging_pos.y) {
        return false;
    }
    let dir = facing & 3;
    let (a_min, a_max) = hanging_aabb(hanging_pos, width_px, height_px, dir);

    // 1. No colliding block AABB intersects the hanging AABB (`World.getCollidingBoundingBoxes`).
    let min_bx = a_min[0].floor() as i32;
    let max_bx = (a_max[0] + 1.0).floor() as i32;
    let min_by = (a_min[1].floor() as i32).max(0);
    let max_by = ((a_max[1] + 1.0).floor() as i32).min(256);
    let min_bz = a_min[2].floor() as i32;
    let max_bz = (a_max[2] + 1.0).floor() as i32;
    for bx in min_bx..max_bx {
        for by in min_by..max_by {
            for bz in min_bz..max_bz {
                let block_pos = BlockPos::new(bx, by, bz);
                let block_state = world.get_block_in_dim(dimension, block_pos);
                if let Some((bmin, bmax)) = block_collision_box(block_state >> 4, block_state & 0x0F, block_pos)
                    && aabb_intersects(a_min, a_max, bmin, bmax)
                {
                    return false;
                }
            }
        }
    }

    // 2. Support wall grid behind `hanging_pos`.
    let w_blk = (width_px / 16).max(1) as i32;
    let h_blk = (height_px / 16).max(1) as i32;
    let (fx, fz) = horiz_offset(dir);
    let behind = BlockPos::new(hanging_pos.x - fx, hanging_pos.y, hanging_pos.z - fz);
    let (ccw_x, ccw_z) = match dir {
        0 => (1, 0),  // South -> East
        1 => (0, 1),  // West -> South
        2 => (-1, 0), // North -> West
        _ => (0, -1), // East -> North
    };
    for ix in 0..w_blk {
        for iy in 0..h_blk {
            let sp = BlockPos::new(
                behind.x + ccw_x * ix,
                behind.y + iy,
                behind.z + ccw_z * ix,
            );
            let block_state = world.get_block_in_dim(dimension, sp);
            if !is_hanging_support_block(block_state) {
                return false;
            }
        }
    }

    // 3. No overlap with any other hanging entity in the same dimension.
    for frame in &world.item_frames {
        if frame.dimension == dimension && Some(frame.entity_id) != ignore_eid {
            let (fmin, fmax) = frame.aabb();
            if aabb_intersects(a_min, a_max, fmin, fmax) {
                return false;
            }
        }
    }
    for painting in &world.paintings {
        if painting.dimension == dimension && Some(painting.entity_id) != ignore_eid {
            let (pmin, pmax) = painting.aabb();
            if aabb_intersects(a_min, a_max, pmin, pmax) {
                return false;
            }
        }
    }

    true
}

/// Send `S0E(71)` (with raw integer `hanging_pos`, matching `EntityTrackerEntry.java:471-478`)
/// followed by `S1C` ItemFrame metadata (`DW 8` item + `DW 9` rotation) to `player`.
pub(crate) fn send_item_frame_spawn_to_player(player: &ConnectedPlayer, frame: &ServerItemFrame) {
    let dir = frame.facing & 3;
    player.send(pkt_spawn_object(
        frame.entity_id,
        71,
        f64::from(frame.hanging_pos.x),
        f64::from(frame.hanging_pos.y),
        f64::from(frame.hanging_pos.z),
        0.0,
        f32::from(dir) * 90.0,
        i32::from(dir),
        0.0,
        0.0,
        0.0,
    ));
    player.send(pkt_entity_metadata_item_frame(
        frame.entity_id,
        frame.item.as_ref(),
        frame.rotation,
    ));
}

/// Remove `"frame-<eid>"` marker from `world.maps` when a filled map (`358`) leaves an ItemFrame
/// (`EntityItemFrame.removeFrameFromMap`, `EntityItemFrame.java:94-103`).
pub(crate) fn remove_item_frame_from_map(
    frame_eid: i32,
    displayed: Option<&ItemStack>,
    world: &mut ServerWorld,
) {
    if let Some(st) = displayed
        && st.item_id == 358
        && let Some(map) = world.maps.get_mut(&st.damage)
    {
        map.remove_decoration(&format!("frame-{frame_eid}"));
    }
}

/// Destroy an ItemFrame by entity ID (used by empty-frame attack, explosions, 100-tick support failure, and `/kill`).
pub(crate) fn break_item_frame_by_id(
    entity_id: i32,
    breaker_conn: Option<u64>,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    let Some(idx) = world
        .item_frames
        .iter()
        .position(|f| f.entity_id == entity_id)
    else {
        return false;
    };
    let frame = world.item_frames.remove(idx);
    world.dirty_chunks.insert((
        frame.dimension as i8,
        frame.hanging_pos.x >> 4,
        frame.hanging_pos.z >> 4,
    ));
    broadcast_dim(
        players,
        frame.dimension,
        &pkt_destroy_entities(&[frame.entity_id]),
    );
    remove_item_frame_from_map(frame.entity_id, frame.item.as_ref(), world);

    let is_creative = breaker_conn
        .and_then(|cid| players.get(&cid))
        .is_some_and(|p| p.gamemode == 1);
    let do_drops = world.gamerules.do_entity_drops;
    if !is_creative && do_drops {
        let c = frame.center_pos();
        spawn_dropped_item_at_in_dim(
            frame.dimension,
            c[0],
            c[1],
            c[2],
            ItemStack::new(389, 1, 0),
            10,
            world,
            players,
            next_entity_id,
        );
        if let Some(st) = frame.item
            && world.rng.next_float() < frame.item_drop_chance
        {
            spawn_dropped_item_at_in_dim(
                frame.dimension,
                c[0],
                c[1],
                c[2],
                st,
                10,
                world,
                players,
                next_entity_id,
            );
        }
    }
    update_comparators_around_in_dim(frame.dimension, frame.hanging_pos, world, players);
    true
}

/// Destroy a Painting by entity ID (used by attack, explosions, 100-tick support failure, and `/kill`).
pub(crate) fn break_painting_by_id(
    entity_id: i32,
    breaker_conn: Option<u64>,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    let Some(idx) = world
        .paintings
        .iter()
        .position(|p| p.entity_id == entity_id)
    else {
        return false;
    };
    let painting = world.paintings.remove(idx);
    world.dirty_chunks.insert((
        painting.dimension as i8,
        painting.hanging_pos.x >> 4,
        painting.hanging_pos.z >> 4,
    ));
    broadcast_dim(
        players,
        painting.dimension,
        &pkt_destroy_entities(&[painting.entity_id]),
    );

    let is_creative = breaker_conn
        .and_then(|cid| players.get(&cid))
        .is_some_and(|p| p.gamemode == 1);
    let do_drops = world.gamerules.do_entity_drops;
    if !is_creative && do_drops {
        let c = painting.center_pos();
        spawn_dropped_item_at_in_dim(
            painting.dimension,
            c[0],
            c[1],
            c[2],
            ItemStack::new(321, 1, 0),
            10,
            world,
            players,
            next_entity_id,
        );
    }
    true
}

/// Periodic 100-tick `EntityHanging.onUpdate()` (`EntityHanging.java:83-89`) support check
/// for all loaded `ServerItemFrame` and `ServerPainting` entities.
pub(crate) fn tick_hanging_entities(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if world.item_frames.is_empty() && world.paintings.is_empty() {
        return;
    }

    let mut due_frames: Vec<(i32, i32, BlockPos, u8)> = Vec::new();
    for i in 0..world.item_frames.len() {
        let (dim, pos) = (
            world.item_frames[i].dimension,
            world.item_frames[i].hanging_pos,
        );
        if !is_chunk_loaded_in_dim(world, dim, pos.x >> 4, pos.z >> 4) {
            continue;
        }
        world.item_frames[i].check_ticks = world.item_frames[i].check_ticks.wrapping_add(1);
        if world.item_frames[i].check_ticks >= 100 {
            world.item_frames[i].check_ticks = 0;
            due_frames.push((
                world.item_frames[i].entity_id,
                dim,
                pos,
                world.item_frames[i].facing,
            ));
        }
    }
    for (eid, dim, pos, facing) in due_frames {
        if !hanging_on_valid_surface(dim, pos, 12, 12, facing, Some(eid), world) {
            let _ = break_item_frame_by_id(eid, None, world, players, next_entity_id);
        }
    }

    let mut due_paintings: Vec<(i32, i32, BlockPos, u8, u32, u32)> = Vec::new();
    for i in 0..world.paintings.len() {
        let (dim, pos) = (
            world.paintings[i].dimension,
            world.paintings[i].hanging_pos,
        );
        if !is_chunk_loaded_in_dim(world, dim, pos.x >> 4, pos.z >> 4) {
            continue;
        }
        world.paintings[i].check_ticks = world.paintings[i].check_ticks.wrapping_add(1);
        if world.paintings[i].check_ticks >= 100 {
            world.paintings[i].check_ticks = 0;
            let (w_px, h_px) = painting_motive_pixels(&world.paintings[i].motive);
            due_paintings.push((
                world.paintings[i].entity_id,
                dim,
                pos,
                world.paintings[i].facing,
                w_px,
                h_px,
            ));
        }
    }
    for (eid, dim, pos, facing, w_px, h_px) in due_paintings {
        if !hanging_on_valid_surface(dim, pos, w_px, h_px, facing, Some(eid), world) {
            let _ = break_painting_by_id(eid, None, world, players, next_entity_id);
        }
    }
}

/// Exact vanilla 1.8.9 `EntityEnderCrystal.onUpdate` (`EntityEnderCrystal.java:49-51`):
/// in The End (`dimension == 1`), continuously re-ignite fire (`51`) at the crystal's base block.
pub(crate) fn tick_ender_crystals(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    if world.ender_crystals.is_empty() {
        return;
    }
    let positions: Vec<(i32, BlockPos)> = world
        .ender_crystals
        .iter()
        .filter(|c| c.dimension == 1)
        .map(|c| {
            (
                c.dimension,
                BlockPos::new(c.x.floor() as i32, c.y.floor() as i32, c.z.floor() as i32),
            )
        })
        .collect();
    for (dim, pos) in positions {
        if (0..256).contains(&pos.y)
            && is_chunk_loaded_in_dim(world, dim, pos.x >> 4, pos.z >> 4)
            && (world.get_block_in_dim(dim, pos) >> 4) != 51
        {
            world.set_block_in_dim(dim, pos, 51 << 4);
            broadcast_dim(players, dim, &pkt_block_change(pos, 51 << 4));
        }
    }
}


