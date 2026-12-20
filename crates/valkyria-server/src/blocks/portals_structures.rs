use std::collections::HashMap;

use valkyria_core::{BlockPos, ChunkPos};
use valkyria_nbt::{ItemStack, NbtCompound};

use crate::*;

// ============================================================================
// Wave 4 Dimensions, Portals, Stronghold Eye, Random Ticks, Bone Meal, Sponge,
// Vehicles & Fishing Rod
// ============================================================================

impl ServerWorld {
    /// MapGenBase scans the inclusive eight-chunk square on both terrain
    /// creation and recreation. Keep discoveries even after unloading a chunk.
    pub(crate) fn track_stronghold_chunk(&mut self, cx: i32, cz: i32) {
        if self.config.superflat || !self.map_features || self.stronghold_targets.len() == 3 {
            return;
        }
        let generator = self.overworld_gen();
        if !generator.stronghold_generation_enabled() {
            return;
        }
        let origins = generator.stronghold_origins();
        for (i, (x, z)) in origins.into_iter().enumerate() {
            if cx.abs_diff(x >> 4) <= 8 && cz.abs_diff(z >> 4) <= 8 {
                self.remember_stronghold(i, &origins);
            }
        }
    }

    fn remember_stronghold(&mut self, index: usize, origins: &[(i32, i32); 3]) {
        if self.stronghold_targets.iter().any(|&(i, _)| i == index) {
            return;
        }
        let [x, y, z] = self.overworld_gen().stronghold_eye_target(index);
        self.stronghold_targets.push((index, BlockPos::new(x, y, z)));
        // MapGenStructure iterates HashMap<Long, StructureStart>. Equal
        // buckets retain discovery order. There are at most three starts.
        self.stronghold_targets.sort_by_key(|&(i, _)| {
            let (x, z) = origins[i];
            let h = ((x >> 4) ^ (z >> 4)) as u32;
            (h ^ (h >> 16)) & 15
        });
    }

    /// MapGenStructure.getClosestStrongholdPos first considers generated
    /// starts only. The ungenerated ring at Y=64 is its fallback.
    pub(crate) fn nearest_stronghold_pos(&mut self, from: BlockPos) -> BlockPos {
        let origins = self.overworld_gen().stronghold_origins();
        let chunk = from.chunk_pos();
        // recursiveGenerate runs for exactly the query chunk, even when
        // normal structure placement was disabled in ChunkProviderGenerate.
        if let Some(i) = origins.iter().position(|&(x, z)| {
            (x >> 4, z >> 4) == (chunk.x, chunk.z)
        }) {
            self.remember_stronghold(i, &origins);
        }
        if self.stronghold_targets.is_empty() {
            let (x, z) = self.overworld_gen().find_nearest_stronghold(from.x, from.z);
            return BlockPos::new(x, 64, z);
        }
        let mut best = self.stronghold_targets[0].1;
        let mut distance = f64::MAX;
        for &(_, pos) in &self.stronghold_targets {
            let dx = f64::from(pos.x) - f64::from(from.x);
            let dy = f64::from(pos.y) - f64::from(from.y);
            let dz = f64::from(pos.z) - f64::from(from.z);
            let d = dx * dx + dy * dy + dz * dz;
            if d < distance {
                distance = d;
                best = pos;
            }
        }
        best
    }
}

/// Check whether `fire_pos` lies inside a valid Obsidian (49) frame (`>= 4x5`, interior `>= 2x3`)
/// along either X-axis (`meta=1`) or Z-axis (`meta=2`), and fill interior with Nether Portal (90).
pub(crate) fn try_ignite_nether_portal(
    dimension: i32,
    fire_pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    // Vanilla `BlockFire.java:318`: Nether portals cannot be ignited in The End (`dim > 0`).
    if dimension > 0 {
        return false;
    }
    for &(axis_meta, ux, uz) in &[(1u16, 1i32, 0i32), (2u16, 0i32, 1i32)] {
        let is_interior = |world: &mut ServerWorld, block_pos: BlockPos| -> bool {
            let block_id = world.get_block_in_dim(dimension, block_pos) >> 4;
            block_id == 0 || block_id == 51 || block_id == 90
        };
        if !is_interior(world, fire_pos) {
            continue;
        }
        // Scan down to bottom Obsidian floor (max 21 blocks).
        let mut bottom_y = fire_pos.y;
        while bottom_y > 1 {
            let below = BlockPos::new(fire_pos.x, bottom_y - 1, fire_pos.z);
            if !is_interior(world, below) {
                break;
            }
            bottom_y -= 1;
        }
        if (world.get_block_in_dim(dimension, BlockPos::new(fire_pos.x, bottom_y - 1, fire_pos.z)) >> 4)
            != 49
        {
            continue;
        }
        // Scan negative along axis to left Obsidian wall.
        let mut left_off = 0i32;
        while left_off > -21 {
            let p = BlockPos::new(
                fire_pos.x + ux * (left_off - 1),
                bottom_y,
                fire_pos.z + uz * (left_off - 1),
            );
            if !is_interior(world, p) {
                break;
            }
            left_off -= 1;
        }
        // Scan positive along axis to right Obsidian wall.
        let mut right_off = 0i32;
        while right_off < 21 {
            let p = BlockPos::new(
                fire_pos.x + ux * (right_off + 1),
                bottom_y,
                fire_pos.z + uz * (right_off + 1),
            );
            if !is_interior(world, p) {
                break;
            }
            right_off += 1;
        }
        let width = right_off - left_off + 1;
        if !(2..=21).contains(&width) {
            continue;
        }
        // Scan up to top Obsidian cap.
        let mut height = 0i32;
        while height < 21 && (bottom_y + height) < 255 {
            let p = BlockPos::new(
                fire_pos.x + ux * left_off,
                bottom_y + height,
                fire_pos.z + uz * left_off,
            );
            if !is_interior(world, p) {
                break;
            }
            height += 1;
        }
        if !(3..=21).contains(&height) {
            continue;
        }

        // Validate full Obsidian border (bottom, top, left, right) and clear interior.
        let mut valid = true;
        for w in 0..width {
            let off = left_off + w;
            let bot = BlockPos::new(fire_pos.x + ux * off, bottom_y - 1, fire_pos.z + uz * off);
            let top = BlockPos::new(
                fire_pos.x + ux * off,
                bottom_y + height,
                fire_pos.z + uz * off,
            );
            if (world.get_block_in_dim(dimension, bot) >> 4) != 49
                || (world.get_block_in_dim(dimension, top) >> 4) != 49
            {
                valid = false;
                break;
            }
        }
        if !valid {
            continue;
        }
        for dy in 0..height {
            let left_wall = BlockPos::new(
                fire_pos.x + ux * (left_off - 1),
                bottom_y + dy,
                fire_pos.z + uz * (left_off - 1),
            );
            let right_wall = BlockPos::new(
                fire_pos.x + ux * (right_off + 1),
                bottom_y + dy,
                fire_pos.z + uz * (right_off + 1),
            );
            if (world.get_block_in_dim(dimension, left_wall) >> 4) != 49
                || (world.get_block_in_dim(dimension, right_wall) >> 4) != 49
            {
                valid = false;
                break;
            }
            for w in 0..width {
                let off = left_off + w;
                let ip = BlockPos::new(fire_pos.x + ux * off, bottom_y + dy, fire_pos.z + uz * off);
                if !is_interior(world, ip) {
                    valid = false;
                    break;
                }
            }
            if !valid {
                break;
            }
        }
        if !valid {
            continue;
        }

        // Fill interior with Nether Portal (90:axis_meta)!
        let portal_state = (90 << 4) | axis_meta;
        for dy in 0..height {
            for w in 0..width {
                let off = left_off + w;
                let ip = BlockPos::new(fire_pos.x + ux * off, bottom_y + dy, fire_pos.z + uz * off);
                world.set_block_in_dim(dimension, ip, portal_state);
                broadcast_dim(players, dimension, &pkt_block_change(ip, portal_state));
            }
        }
        return true;
    }
    false
}

/// Exact 1-to-1 port of `ItemEnderEye.onItemUse` 3x3 End Portal ring detection
/// (`ItemEnderEye.java:43-102`, `BlockEndPortalFrame.java:71-84`):
/// checks 3 filled frames along the clicked side, 3 on the opposite side (`offset(facing, 4)`),
/// and 3 on each perpendicular side, then fills the inner 3x3 with block `119` (`End Portal`).
///
/// Checks `clicked_facing` first (vanilla 1.8.9 facing-based scan), and falls back to the
/// remaining 3 cardinal facings so `/setblock ... end_portal_frame` rings with uniform facing also open.
pub(crate) fn try_complete_end_portal(
    dimension: i32,
    frame_pos: BlockPos,
    clicked_facing: u8,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    let is_filled_frame = |world: &mut ServerWorld, block_pos: BlockPos| -> bool {
        let block_state = world.get_block_in_dim(dimension, block_pos);
        (block_state >> 4) == 120 && (block_state & 4) != 0
    };

    for rot in 0..4u8 {
        let facing = (clicked_facing + rot) & 3;
        let right = (facing + 1) & 3;
        let (fx, fz) = horiz_offset(facing);
        let (rx, rz) = horiz_offset(right);

        let mut min_off = 0i32;
        let mut max_off = 0i32;
        let mut found_first = false;
        let mut valid = true;

        for off in -2..=2i32 {
            let p = BlockPos::new(frame_pos.x + rx * off, frame_pos.y, frame_pos.z + rz * off);
            let block_state = world.get_block_in_dim(dimension, p);
            if (block_state >> 4) == 120 {
                if (block_state & 4) == 0 {
                    valid = false;
                    break;
                }
                max_off = off;
                if !found_first {
                    min_off = off;
                    found_first = true;
                }
            }
        }

        if !valid || max_off != min_off + 2 {
            continue;
        }

        // Verify all 3 frames on the clicked side are contiguous (no gap between min_off and max_off).
        for off in min_off..=max_off {
            let p = BlockPos::new(frame_pos.x + rx * off, frame_pos.y, frame_pos.z + rz * off);
            if !is_filled_frame(world, p) {
                valid = false;
                break;
            }
        }
        if !valid {
            continue;
        }

        // Opposite side: `frame_pos.offset(facing, 4).offset(right, min_off..=max_off)`
        for off in min_off..=max_off {
            let p = BlockPos::new(
                frame_pos.x + fx * 4 + rx * off,
                frame_pos.y,
                frame_pos.z + fz * 4 + rz * off,
            );
            if !is_filled_frame(world, p) {
                valid = false;
                break;
            }
        }
        if !valid {
            continue;
        }

        // Left & right sides: `offset(right, min_off - 1)` and `offset(right, max_off + 1)`, at `offset(facing, 1..=3)`
        for side_off in [min_off - 1, max_off + 1] {
            for d in 1..=3i32 {
                let p = BlockPos::new(
                    frame_pos.x + rx * side_off + fx * d,
                    frame_pos.y,
                    frame_pos.z + rz * side_off + fz * d,
                );
                if !is_filled_frame(world, p) {
                    valid = false;
                    break;
                }
            }
            if !valid {
                break;
            }
        }

        if valid {
            let end_portal_state = 119 << 4;
            for off in min_off..=max_off {
                for d in 1..=3i32 {
                    let ip = BlockPos::new(
                        frame_pos.x + rx * off + fx * d,
                        frame_pos.y,
                        frame_pos.z + rz * off + fz * d,
                    );
                    world.set_block_in_dim(dimension, ip, end_portal_state);
                    broadcast_dim(players, dimension, &pkt_block_change(ip, end_portal_state));
                }
            }
            return true;
        }
    }
    false
}

/// Search for an existing Nether Portal (`90`) within vanilla 128-block radius in `dim` (K-P0-20),
/// using exact 3D squared distance `dx^2 + dy^2 + dz^2` (`Teleporter.java:87`).
pub(crate) fn find_existing_nether_portal_3d(
    dimension: i32,
    tx: i32,
    ty: i32,
    tz: i32,
    radius: i32,
    world: &ServerWorld,
) -> Option<BlockPos> {
    let chunks_map = dim_chunks(world, dimension);
    let mut best: Option<(i64, BlockPos)> = None;
    for (&(cx, cz), chunk) in chunks_map {
        let base_x = cx * 16;
        let base_z = cz * 16;
        if (base_x + 15) < (tx - radius)
            || base_x > (tx + radius)
            || (base_z + 15) < (tz - radius)
            || base_z > (tz + radius)
        {
            continue;
        }
        for (sy, sec_opt) in chunk.sections.iter().enumerate() {
            let Some(sec) = sec_opt else { continue };
            for ly in 0..16usize {
                let wy = (sy * 16 + ly) as i32;
                let dy = wy - ty;
                for lz in 0..16usize {
                    let wz = base_z + lz as i32;
                    let dz = wz - tz;
                    if dz.abs() > radius {
                        continue;
                    }
                    for lx in 0..16usize {
                        let wx = base_x + lx as i32;
                        let dx = wx - tx;
                        if dx.abs() > radius {
                            continue;
                        }
                        let block_state = sec.get(lx, ly, lz);
                        if (block_state >> 4) == 90 {
                            // Prefer lowest portal block of the frame (floor level, `Teleporter.java:83-85`)
                            let below_is_portal =
                                wy > 0 && (chunk.get_block(lx, (wy - 1) as usize, lz) >> 4) == 90;
                            if below_is_portal {
                                continue;
                            }
                            let dist2 = i64::from(dx) * i64::from(dx)
                                + i64::from(dy) * i64::from(dy)
                                + i64::from(dz) * i64::from(dz);
                            if best.is_none_or(|(bd, _)| dist2 < bd) {
                                best = Some((dist2, BlockPos::new(wx, wy, wz)));
                            }
                        }
                    }
                }
            }
        }
    }
    best.map(|(_, pos)| pos)
}

/// Search for an existing Nether Portal (`90`) within vanilla 128-block radius in `dim` (K-P0-20).
#[cfg(test)]
pub(crate) fn find_existing_nether_portal(
    dimension: i32,
    tx: i32,
    tz: i32,
    radius: i32,
    world: &ServerWorld,
) -> Option<BlockPos> {
    find_existing_nether_portal_3d(dimension, tx, 64, tz, radius, world)
}

/// Vanilla 1.8.9 `Teleporter.makePortal` (`Teleporter.java:153-317`):
/// searches `±16` XZ for the closest solid-floor + 3×4×4 air-clearance natural site (Pass 1),
/// then closest solid-floor + 1×4×4 air-clearance site (Pass 2), and if none exists clamps `y` to
/// `70..=(actual_height - 10)` (`70..=118` in Nether, `70..=246` in Overworld) with an obsidian floor
/// platform, building the 4×5 obsidian + portal frame and returning its interior floor `BlockPos`.
pub(crate) fn make_vanilla_nether_portal(
    dimension: i32,
    tx: i32,
    ty: i32,
    tz: i32,
    world: &mut ServerWorld,
) -> BlockPos {
    let actual_height = if dimension == -1 { 128i32 } else { 256i32 };
    // Ensure chunks covering `(tx ± 16, tz ± 16)` exist before scanning terrain.
    let cx_min = (tx - 16) >> 4;
    let cx_max = (tx + 16) >> 4;
    let cz_min = (tz - 16) >> 4;
    let cz_max = (tz + 16) >> 4;
    for cx in cx_min..=cx_max {
        for cz in cz_min..=cz_max {
            let _ = world.get_or_generate_chunk_in_dim(dimension, cx, cz);
        }
    }

    let is_air = |world: &mut ServerWorld, x: i32, y: i32, z: i32| -> bool {
        (0..256).contains(&y) && (world.get_block_in_dim(dimension, BlockPos::new(x, y, z)) >> 4) == 0
    };
    let is_solid = |world: &mut ServerWorld, x: i32, y: i32, z: i32| -> bool {
        (0..256).contains(&y)
            && valkyria_world::interactions::is_material_solid(
                world.get_block_in_dim(dimension, BlockPos::new(x, y, z)),
            )
    };

    let mut best_d2: f64 = -1.0;
    let mut best_x = tx;
    let mut best_y = ty;
    let mut best_z = tz;
    let mut best_orient = 0i32;

    // Pass 1: full 3×4×4 clearance over solid floor (`Teleporter.java:166-215`)
    for px in (tx - 16)..=(tx + 16) {
        let dx = f64::from(px) + 0.5 - f64::from(tx);
        for pz in (tz - 16)..=(tz + 16) {
            let dz = f64::from(pz) + 0.5 - f64::from(tz);
            let mut py = actual_height - 1;
            while py >= 0 {
                if is_air(world, px, py, pz) {
                    while py > 0 && is_air(world, px, py - 1, pz) {
                        py -= 1;
                    }
                    let dy = f64::from(py) + 0.5 - f64::from(ty);
                    let distance_sq = dx * dx + dy * dy + dz * dz;
                    if best_d2 < 0.0 || distance_sq < best_d2 {
                        for orient in 0..4 {
                            let sx = if (orient & 1) != 0 { 1 } else { 0 };
                            let sz = 1 - sx;
                            let (sx, sz) = if orient >= 2 { (-sx, -sz) } else { (sx, sz) };
                            let mut ok = true;
                            'check1: for d_side in 0..3 {
                                for d_w in 0..4 {
                                    for d_h in -1..4 {
                                        let cx = px + (d_w - 1) * sx + d_side * sz;
                                        let cy = py + d_h;
                                        let cz = pz + (d_w - 1) * sz - d_side * sx;
                                        if (d_h < 0 && !is_solid(world, cx, cy, cz))
                                            || (d_h >= 0 && !is_air(world, cx, cy, cz))
                                        {
                                            ok = false;
                                            break 'check1;
                                        }
                                    }
                                }
                            }
                            if ok {
                                best_d2 = distance_sq;
                                best_x = px;
                                best_y = py;
                                best_z = pz;
                                best_orient = orient;
                                break;
                            }
                        }
                    }
                }
                py -= 1;
            }
        }
    }

    // Pass 2: 1×4×4 clearance over solid floor (`Teleporter.java:217-262`)
    if best_d2 < 0.0 {
        for px in (tx - 16)..=(tx + 16) {
            let dx = f64::from(px) + 0.5 - f64::from(tx);
            for pz in (tz - 16)..=(tz + 16) {
                let dz = f64::from(pz) + 0.5 - f64::from(tz);
                let mut py = actual_height - 1;
                while py >= 0 {
                    if is_air(world, px, py, pz) {
                        while py > 0 && is_air(world, px, py - 1, pz) {
                            py -= 1;
                        }
                        let dy = f64::from(py) + 0.5 - f64::from(ty);
                        let distance_sq = dx * dx + dy * dy + dz * dz;
                        if best_d2 < 0.0 || distance_sq < best_d2 {
                            for orient in 0..2 {
                                let sx = orient & 1;
                                let sz = 1 - sx;
                                let mut ok = true;
                                'check2: for d_w in 0..4 {
                                    for d_h in -1..4 {
                                        let cx = px + (d_w - 1) * sx;
                                        let cy = py + d_h;
                                        let cz = pz + (d_w - 1) * sz;
                                        if (d_h < 0 && !is_solid(world, cx, cy, cz))
                                            || (d_h >= 0 && !is_air(world, cx, cy, cz))
                                        {
                                            ok = false;
                                            break 'check2;
                                        }
                                    }
                                }
                                if ok {
                                    best_d2 = distance_sq;
                                    best_x = px;
                                    best_y = py;
                                    best_z = pz;
                                    best_orient = orient;
                                    break;
                                }
                            }
                        }
                    }
                    py -= 1;
                }
            }
        }
    }

    let mut sx = best_orient & 1;
    let mut sz = 1 - sx;
    if best_orient >= 2 {
        sx = -sx;
        sz = -sz;
    }

    // Fallback platform if no natural spot was found (`Teleporter.java:274-290`)
    if best_d2 < 0.0 {
        best_y = best_y.clamp(70, actual_height - 10);
        for d_side in -1..=1 {
            for d_w in 1..3 {
                for d_h in -1..3 {
                    let cx = best_x + (d_w - 1) * sx + d_side * sz;
                    let cy = best_y + d_h;
                    let cz = best_z + (d_w - 1) * sz - d_side * sx;
                    let st = if d_h < 0 { 49 << 4 } else { block_states::AIR };
                    world.set_block_in_dim(dimension, BlockPos::new(cx, cy, cz), st);
                }
            }
        }
    }

    // Build 4×5 Obsidian frame + Portal interior (`Teleporter.java:292-303`)
    let portal_st = (90 << 4) | if sx != 0 { 1u16 } else { 2u16 };
    for d_w in 0..4 {
        for d_h in -1..4 {
            let cx = best_x + (d_w - 1) * sx;
            let cy = best_y + d_h;
            let cz = best_z + (d_w - 1) * sz;
            let is_frame = d_w == 0 || d_w == 3 || d_h == -1 || d_h == 3;
            world.set_block_in_dim(
                dimension,
                BlockPos::new(cx, cy, cz),
                if is_frame { 49 << 4 } else { portal_st },
            );
        }
    }
    BlockPos::new(best_x, best_y, best_z)
}

/// Build a safe return Obsidian 4x5 Nether Portal + 3x3 Obsidian platform centered at `(tx, base_y, tz)`.
/// Returns the exact clamped `base_y` (`4..=120` in Nether, `10..=240` in Overworld) (K-P0-20).
#[cfg(test)]
pub(crate) fn ensure_return_nether_portal(dimension: i32, tx: i32, ty: i32, tz: i32, world: &mut ServerWorld) -> i32 {
    let base_y = if dimension == -1 {
        ty.clamp(4, 120)
    } else {
        ty.clamp(10, 240)
    };
    // 3x3 obsidian floor platform
    for dx in -1..=2 {
        for dz in -1..=1 {
            world.set_block_in_dim(dimension, BlockPos::new(tx + dx, base_y - 1, tz + dz), 49 << 4);
        }
    }
    // Clear headroom around portal
    for dy in 0..=3 {
        for dx in -1..=2 {
            for dz in -1..=1 {
                world.set_block_in_dim(dimension, BlockPos::new(tx + dx, base_y + dy, tz + dz), block_states::AIR);
            }
        }
    }
    // 4x5 Obsidian frame along X at z = tz
    for dx in -1..=2 {
        world.set_block_in_dim(dimension, BlockPos::new(tx + dx, base_y - 1, tz), 49 << 4);
        world.set_block_in_dim(dimension, BlockPos::new(tx + dx, base_y + 3, tz), 49 << 4);
    }
    for dy in 0..=2 {
        world.set_block_in_dim(dimension, BlockPos::new(tx - 1, base_y + dy, tz), 49 << 4);
        world.set_block_in_dim(dimension, BlockPos::new(tx + 2, base_y + dy, tz), 49 << 4);
        world.set_block_in_dim(dimension, BlockPos::new(tx, base_y + dy, tz), (90 << 4) | 1);
        world.set_block_in_dim(dimension, BlockPos::new(tx + 1, base_y + dy, tz), (90 << 4) | 1);
    }
    base_y
}

/// Build vanilla 1.8.9 End spawn 5x5 Obsidian platform at `(100, 48, 0)` with 3 blocks of air above.
pub(crate) fn ensure_end_spawn_platform(world: &mut ServerWorld) {
    for dx in -2..=2 {
        for dz in -2..=2 {
            world.set_block_in_dim(1, BlockPos::new(100 + dx, 48, dz), 49 << 4);
            for dy in 1..=3 {
                world.set_block_in_dim(1, BlockPos::new(100 + dx, 48 + dy, dz), block_states::AIR);
            }
        }
    }
}

/// Spawn the Ender Dragon and one crystal for each successful WorldGenSpikes attempt.
pub(crate) fn ensure_end_dragon_and_crystals(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if world.end_dragon_spawned {
        return;
    }
    world.end_dragon_spawned = true;
    // Spawn Ender Dragon (63) in dim 1 if not already present.
    if !world.mobs.iter().any(|m| m.mob_type == 63 && m.dimension == 1) {
        let _ = spawn_end_dragon(world, players, next_entity_id);
    }
    // The entity and the cap share a Y until the crystal's first server tick.
    if !world.ender_crystals.iter().any(|c| c.dimension == 1) {
        let pillars = *world.end_gen.pillars();
        for (index, [px, pz, _radius, top_y]) in pillars.into_iter().enumerate() {
            let _ = world.get_or_generate_chunk_in_dim(1, px >> 4, pz >> 4);
            let ceid = *next_entity_id;
            *next_entity_id += 1;
            let cx = f64::from(px) + 0.5;
            let cy = f64::from(top_y);
            let cz = f64::from(pz) + 0.5;
            let yaw = world.end_gen.crystal_yaws()[index];
            world.ender_crystals.push(EnderCrystal {
                entity_id: ceid,
                dimension: 1,
                x: cx,
                y: cy,
                z: cz,
            });
            broadcast_dim(
                players,
                1,
                &pkt_spawn_object(ceid, 51, cx, cy, cz, 0.0, yaw, 0, 0.0, 0.0, 0.0),
            );
        }
    }
}

/// Teleport player across dimensions (`0 <-> -1` via Nether Portal `90`, `0 -> 1` or `1 -> 0` via End Portal `119`)
/// using `S07 Respawn` + chunk stream + `S08 PlayerPosLook`!
pub(crate) fn handle_player_portal_teleport(
    conn_id: u64,
    portal_bid: u16,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let Some((cur_dim, px, py, pz, gamemode, spawn_opt)) = players
        .get(&conn_id)
        .map(|p| (p.dimension, p.x, p.y, p.z, p.gamemode, p.spawn_point))
    else {
        return;
    };

    let (target_dim, dest_x, dest_y, dest_z) = if portal_bid == 90 {
        // Nether Portal: Overworld (0) <-> Nether (-1) only (vanilla ignores Nether portals in The End!).
        if cur_dim != 0 && cur_dim != -1 {
            return;
        }
        if cur_dim == 0 {
            let nx = (px / 8.0).floor() as i32;
            let ny = py.floor() as i32;
            let nz = (pz / 8.0).floor() as i32;
            if let Some(existing) = find_existing_nether_portal_3d(-1, nx, ny, nz, 128, world) {
                (
                    -1,
                    f64::from(existing.x) + 0.5,
                    f64::from(existing.y),
                    f64::from(existing.z) + 0.5,
                )
            } else {
                let ppos = make_vanilla_nether_portal(-1, nx, ny, nz, world);
                (
                    -1,
                    f64::from(ppos.x) + 0.5,
                    f64::from(ppos.y),
                    f64::from(ppos.z) + 0.5,
                )
            }
        } else {
            let ox = (px * 8.0).floor() as i32;
            let oy = py.floor() as i32;
            let oz = (pz * 8.0).floor() as i32;
            if let Some(existing) = find_existing_nether_portal_3d(0, ox, oy, oz, 128, world) {
                (
                    0,
                    f64::from(existing.x) + 0.5,
                    f64::from(existing.y),
                    f64::from(existing.z) + 0.5,
                )
            } else {
                let ppos = make_vanilla_nether_portal(0, ox, oy, oz, world);
                (
                    0,
                    f64::from(ppos.x) + 0.5,
                    f64::from(ppos.y),
                    f64::from(ppos.z) + 0.5,
                )
            }
        }
    } else {
        // End Portal (119): Overworld/Nether -> The End (1) at `(100, 49, 0)`, or Exit Portal in The End -> S2B(4) Win Game / End Credits!
        if cur_dim != 1 {
            ensure_end_spawn_platform(world);
            ensure_end_dragon_and_crystals(world, players, next_entity_id);
            (1, 100.5, 49.0, 0.5)
        } else {
            let _ = spawn_opt;
            if let Some(p) = players.get_mut(&conn_id) {
                p.portal_cooldown = 80;
                p.send(pkt_change_game_state(4, 1.0));
            }
            return;
        }
    };

    let level_type = world.level_type().to_string();
    let difficulty = world.config.difficulty;

    // Despawn departing player from other players in `cur_dim` (`S13 DestroyEntities`)!
    if let Some(departing_eid) = players.get(&conn_id).map(|p| p.entity_id) {
        broadcast_dim_except(
            players,
            cur_dim,
            conn_id,
            &pkt_destroy_entities(&[departing_eid]),
        );
    }

    // Collect existing players already in `target_dim` so arriving player receives `S0C` + `S04` + `DW 9/10`!
    let target_dim_others = collect_dim_other_players(conn_id, target_dim, world, players);

    let mut arriving_broadcast: Option<(i32, WirePacket, [Option<ItemStack>; 5], u8)> = None;

    world.player_extra.entry(conn_id).or_default().in_portal_ticks = 0;

    if let Some(p) = players.get_mut(&conn_id) {
        p.dimension = target_dim;
        if target_dim == -1 {
            grant_achievement(p, "achievement.portal");
        } else if target_dim == 1 {
            grant_achievement(p, "achievement.theEnd");
        }
        p.portal_cooldown = 10;
        p.x = dest_x;
        p.y = dest_y;
        p.z = dest_z;
        // Vanilla `ServerConfigurationManager.transferEntityToWorld` (`ServerConfigurationManager.java:473`)
        // + `Teleporter.placeInPortal`: entering The End (`dim == 1`) faces West (`yaw = 90.0`, `pitch = 0.0`)!
        if target_dim == 1 {
            p.yaw = 90.0;
            p.pitch = 0.0;
        }
        p.fall_distance = 0.0;
        p.loaded_chunks.clear();
        p.pending_chunks.clear();
        let dest_chunk = ChunkPos::new((dest_x.floor() as i32) >> 4, (dest_z.floor() as i32) >> 4);
        p.last_chunk = dest_chunk;

        let held_id = p.held_item().map(|s| s.item_id).unwrap_or(0);
        arriving_broadcast = Some((
            p.entity_id,
            pkt_spawn_player(
                p.entity_id,
                &p.uuid_bytes,
                p.x,
                p.y,
                p.z,
                p.yaw,
                p.pitch,
                held_id,
                p.health,
            ),
            current_player_equipment(p),
            p.skin_parts,
        ));

        p.send(pkt_respawn(target_dim, difficulty, gamemode, &level_type));
        p.send(pkt_spawn_position(world.spawn_pos));
        p.send(pkt_world_border_initialize_for_dim(&world.world_border, target_dim));
        p.send(pkt_player_abilities_full(
            p.gamemode,
            p.is_flying,
            p.fly_speed,
            p.walk_speed,
        ));

        let _ = p.enqueue_chunks_around(dest_chunk);
        send_pending_chunk_batch(p, world, target_dim, 9, true, true);

        // Sync ALL target-dimension entities (players+S04+DW9/10, leash knots, mobs+S1B, vehicles,
        // dropped items, XP orbs, armor stands, crystals, item frames, paintings, framed maps)!
        sync_dimension_entities_to_player(p, target_dim, &target_dim_others, world);

        p.send(pkt_player_pos_look(dest_x, dest_y, dest_z, p.yaw, p.pitch, 0));
        p.send(pkt_time_update_with_cycle(
            world.world_age,
            world.time_of_day,
            world.gamerules.do_daylight_cycle,
        ));
        send_weather_to_player(
            p,
            if target_dim == 0 {
                world.weather
            } else {
                WeatherKind::Clear
            },
        );
        p.send(pkt_update_health(p.health, p.food, p.saturation));
        p.send(pkt_set_experience(p.xp_bar, p.xp_level, p.xp_total));
        p.send(pkt_window_items(0, &p.inventory));
        // Exact vanilla `ServerConfigurationManager.syncPlayerInventory` (`ServerConfigurationManager.java:430, 687`).
        p.send(pkt_held_item_change(p.held_slot as i8));
        // Vanilla `ServerConfigurationManager.transferPlayerToDimension` (`ServerConfigurationManager.java:427-430`):
        // S07 Respawn wipes client-side potion effects & attributes, so re-send `S1D` + `S20`!
        for (&eff_id, eff) in &p.effects {
            p.send(pkt_entity_effect(
                p.entity_id,
                eff_id as i8,
                eff.amplifier as i8,
                eff.duration,
                !eff.show_particles,
            ));
        }
        p.send(pkt_player_movement_speed(p));
        let max_hp = player_max_health(p);
        if max_hp > 20.0 {
            p.send(pkt_entity_max_health(p.entity_id, f64::from(max_hp)));
        }
    }

    // Spawn arriving player (`S0C` + `S04` + `DW 10`) to other players already in `target_dim`!
    if let Some((eid, spkt, equip, skin_parts)) = arriving_broadcast {
        broadcast_dim_except(players, target_dim, conn_id, &spkt);
        for (slot_i, eq) in equip.iter().enumerate() {
            if eq.is_some() {
                broadcast_dim_except(
                    players,
                    target_dim,
                    conn_id,
                    &pkt_entity_equipment(eid, slot_i as i16, eq.as_ref()),
                );
            }
        }
        broadcast_dim_except(
            players,
            target_dim,
            conn_id,
            &pkt_entity_metadata_byte(eid, 10, skin_parts),
        );
    }
}

/// Vanilla 1.8.9 `TileEntityBanner.setItemValues` (`TileEntityBanner.java:22-37`):
/// Extract `base_color` (`BlockEntityTag.Base` or `item.damage & 0x0F`) and `BlockEntityTag.Patterns`.
pub(crate) fn extract_banner_state_from_item(item: &ItemStack) -> BannerState {
    let mut base_color = i32::from(item.damage & 0x0F);
    let mut patterns = Vec::new();
    if let Some(ref root) = item.nbt
        && let Some(bet) = root.get_compound("BlockEntityTag")
    {
        if let Some(list) = bet.get_list("Patterns") {
            patterns = list.to_vec();
        }
        if let Some(b) = bet
            .get_int("Base")
            .or_else(|| bet.get_byte("Base").map(i32::from))
            .or_else(|| bet.get_short("Base").map(i32::from))
        {
            base_color = b;
        }
    }
    BannerState {
        base_color,
        patterns,
    }
}

/// Vanilla 1.8.9 `BlockBanner.harvestBlock` / `dropBlockAsItemWithChance` (`BlockBanner.java:75-109`):
/// Build a dropped Banner (`425`) ItemStack preserving `base_color` and `BlockEntityTag.{Base, Patterns}`.
pub(crate) fn banner_drop_item_stack(banner: Option<&BannerState>) -> ItemStack {
    let Some(b) = banner else {
        return ItemStack::new(425, 1, 0);
    };
    let mut stack = ItemStack::new(425, 1, (b.base_color & 0x0F) as i16);
    let mut bet = NbtCompound::new();
    bet.set_int("Base", b.base_color);
    if !b.patterns.is_empty() {
        bet.set_list("Patterns", b.patterns.clone());
    }
    let mut root = NbtCompound::new();
    root.set_compound("BlockEntityTag", bet);
    stack.nbt = Some(root);
    stack
}

/// Vanilla 1.8.9 `BlockSkull.breakBlock` (`BlockSkull.java:134-142`):
/// Build a dropped Skull (`397`) ItemStack preserving `skull_type` and `SkullOwner` NBT (for type 3).
pub(crate) fn skull_drop_item_stack(skull: Option<&SkullState>) -> ItemStack {
    let Some(s) = skull else {
        return ItemStack::new(397, 1, 0);
    };
    let mut stack = ItemStack::new(397, 1, i16::from(s.skull_type as u8));
    if s.skull_type == 3 {
        if let Some(ref owner) = s.owner {
            let mut root = NbtCompound::new();
            root.set_compound("SkullOwner", owner.clone());
            stack.nbt = Some(root);
        } else if let Some(ref extra) = s.extra_type
            && !extra.is_empty()
        {
            let mut root = NbtCompound::new();
            root.set_string("SkullOwner", extra);
            stack.nbt = Some(root);
        }
    }
    stack
}

/// All 12 unique 3D `(spine_dir, arm_dir)` orientations for vanilla `BlockPattern` T-shaped constructs
/// (Iron Golems and Withers: upright, upside-down, and horizontal along ±X / ±Z).
const GOLEM_WITHER_ORIENTATIONS: [((i32, i32, i32), (i32, i32, i32)); 12] = [
    // Upright vertical (head on top, body below)
    ((0, -1, 0), (1, 0, 0)),
    ((0, -1, 0), (0, 0, 1)),
    // Upside-down vertical (head on bottom, body above)
    ((0, 1, 0), (1, 0, 0)),
    ((0, 1, 0), (0, 0, 1)),
    // Horizontal along +X / -X
    ((1, 0, 0), (0, 0, 1)),
    ((1, 0, 0), (0, 1, 0)),
    ((-1, 0, 0), (0, 0, 1)),
    ((-1, 0, 0), (0, 1, 0)),
    // Horizontal along +Z / -Z
    ((0, 0, 1), (1, 0, 0)),
    ((0, 0, 1), (0, 1, 0)),
    ((0, 0, -1), (1, 0, 0)),
    ((0, 0, -1), (0, 1, 0)),
];

/// Vanilla 1.8.9 `BlockPumpkin.canDispenserPlace` (`BlockPumpkin.java:46-48`):
/// returns `true` iff placing a Pumpkin at `pos` would complete a Snow Golem (2 Snow blocks `80` in any of 6 directions)
/// OR an Iron Golem T-shape (4 Iron Blocks `42` + 4 Air corners in any of 12 3D orientations)!
pub(crate) fn can_dispenser_place_pumpkin_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
) -> bool {
    let is_block = |world: &mut ServerWorld, block_pos: BlockPos, expected_bid: u16| -> bool {
        (0..256).contains(&block_pos.y) && (world.get_block_in_dim(dimension, block_pos) >> 4) == expected_bid
    };
    let step = |base: BlockPos, d: (i32, i32, i32), k: i32| -> BlockPos {
        BlockPos::new(base.x + d.0 * k, base.y + d.1 * k, base.z + d.2 * k)
    };
    // 1. Snowman base pattern (`" "`, `"#"`, `"#"`) in all 6 directions
    for spine in [(0, -1, 0), (0, 1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)] {
        let b1 = step(pos, spine, 1);
        let b2 = step(pos, spine, 2);
        if is_block(world, b1, 80) && is_block(world, b2, 80) {
            return true;
        }
    }
    // 2. Iron Golem base pattern (`"~ ~"`, `"###"`, `"~#~"`) in all 12 3D orientations
    for (spine, arm) in GOLEM_WITHER_ORIENTATIONS {
        let b1 = step(pos, spine, 1);
        let b2 = step(pos, spine, 2);
        let arm_l = step(b1, arm, -1);
        let arm_r = step(b1, arm, 1);
        let air_tl = step(pos, arm, -1);
        let air_tr = step(pos, arm, 1);
        let air_bl = step(b2, arm, -1);
        let air_br = step(b2, arm, 1);
        if is_block(world, b1, 42)
            && is_block(world, b2, 42)
            && is_block(world, arm_l, 42)
            && is_block(world, arm_r, 42)
            && is_block(world, air_tl, 0)
            && is_block(world, air_tr, 0)
            && is_block(world, air_bl, 0)
            && is_block(world, air_br, 0)
        {
            return true;
        }
    }
    false
}

/// Vanilla 1.8.9 `BlockSkull.canDispenserPlace` (`BlockSkull.java:155-159`):
/// requires Wither Skeleton Skull (`skull_meta == 1`), `pos.y >= 2`, `difficulty != 0`, and
/// a matching Soul Sand Wither base pattern (`"   "`, `"###"`, `"~#~"`) in any 3D orientation!
pub(crate) fn can_dispenser_place_skull_in_dim(
    dimension: i32,
    pos: BlockPos,
    skull_meta: i16,
    world: &mut ServerWorld,
) -> bool {
    if skull_meta != 1 || pos.y < 2 || world.config.difficulty == 0 {
        return false;
    }
    let is_block = |world: &mut ServerWorld, block_pos: BlockPos, expected_bid: u16| -> bool {
        (0..256).contains(&block_pos.y) && (world.get_block_in_dim(dimension, block_pos) >> 4) == expected_bid
    };
    let step = |base: BlockPos, d: (i32, i32, i32), k: i32| -> BlockPos {
        BlockPos::new(base.x + d.0 * k, base.y + d.1 * k, base.z + d.2 * k)
    };
    for (spine, arm) in GOLEM_WITHER_ORIENTATIONS {
        for offset in [-1i32, 0, 1] {
            let skull_m = step(pos, arm, -offset);
            let sand_m = step(skull_m, spine, 1);
            let sand_l = step(sand_m, arm, -1);
            let sand_r = step(sand_m, arm, 1);
            let sand_b = step(skull_m, spine, 2);
            let air_bl = step(sand_b, arm, -1);
            let air_br = step(sand_b, arm, 1);
            if is_block(world, sand_l, 88)
                && is_block(world, sand_m, 88)
                && is_block(world, sand_r, 88)
                && is_block(world, sand_b, 88)
                && is_block(world, air_bl, 0)
                && is_block(world, air_br, 0)
            {
                return true;
            }
        }
    }
    false
}

/// Vanilla 1.8.9 `BlockPumpkin.trySpawnGolem` (`BlockPumpkin.java:50-111`) + `BlockPattern.match`:
/// Supports ALL 3D orientations (upright, upside-down, and horizontal along ±X / ±Z) for both
/// Snow Golems (`97`: Pumpkin + 2 Snow blocks `80`) and Iron Golems (`99`: Pumpkin + Iron T-shape + 4 air corners)!
/// Clears the matched structure, broadcasts block changes + 120 particles, spawns the mob,
/// and notifies neighbors. Returns `true` if a golem was spawned.
pub(crate) fn try_spawn_pumpkin_golem_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    if !(0..256).contains(&pos.y) || !matches!(world.get_block_in_dim(dimension, pos) >> 4, 86 | 91) {
        return false;
    }

    let is_block = |world: &mut ServerWorld, block_pos: BlockPos, expected_bid: u16| -> bool {
        (0..256).contains(&block_pos.y) && (world.get_block_in_dim(dimension, block_pos) >> 4) == expected_bid
    };
    let step = |base: BlockPos, d: (i32, i32, i32), k: i32| -> BlockPos {
        BlockPos::new(base.x + d.0 * k, base.y + d.1 * k, base.z + d.2 * k)
    };

    // 1. Snow Golem (`97`): Pumpkin (`86`/`91`) + 2 Snow blocks (`80`) in any of 6 orientations.
    for spine in [(0, -1, 0), (0, 1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)] {
        let b1 = step(pos, spine, 1);
        let b2 = step(pos, spine, 2);
        if is_block(world, b1, 80) && is_block(world, b2, 80) {
            let cleared = [pos, b1, b2];
            for &bp in &cleared {
                world.set_block_in_dim(dimension, bp, block_states::AIR);
                broadcast_dim(players, dimension, &pkt_block_change(bp, block_states::AIR));
            }
            let sx = f64::from(b2.x) + 0.5;
            let sy = f64::from(b2.y) + 0.05;
            let sz = f64::from(b2.z) + 0.5;
            let _ = spawn_server_mob_in_dim(97, dimension, sx, sy, sz, world, players, next_entity_id);
            // Vanilla `BlockPumpkin.java:63-73`: 120 SNOW_SHOVEL (32) particles.
            broadcast_dim(
                players,
                dimension,
                &pkt_particles(
                    32,
                    false,
                    sx as f32,
                    (f64::from(b2.y) + 1.25) as f32,
                    sz as f32,
                    0.35,
                    0.8,
                    0.35,
                    0.0,
                    120,
                    &[],
                ),
            );
            for &bp in &cleared {
                on_block_changed_in_dim(dimension, bp, world, players, next_entity_id);
            }
            return true;
        }
    }

    // 2. Iron Golem (`99`): T-shape of 4 Iron Blocks (`42`) + 4 air corners (`~^~`, `###`, `~#~`) in all 12 3D orientations!
    for (spine, arm) in GOLEM_WITHER_ORIENTATIONS {
        let b1 = step(pos, spine, 1);
        let b2 = step(pos, spine, 2);
        let arm_l = step(b1, arm, -1);
        let arm_r = step(b1, arm, 1);
        let air_tl = step(pos, arm, -1);
        let air_tr = step(pos, arm, 1);
        let air_bl = step(b2, arm, -1);
        let air_br = step(b2, arm, 1);
        if is_block(world, b1, 42)
            && is_block(world, b2, 42)
            && is_block(world, arm_l, 42)
            && is_block(world, arm_r, 42)
            && is_block(world, air_tl, 0)
            && is_block(world, air_tr, 0)
            && is_block(world, air_bl, 0)
            && is_block(world, air_br, 0)
        {
            let cleared = [pos, b1, b2, arm_l, arm_r];
            for &bp in &cleared {
                world.set_block_in_dim(dimension, bp, block_states::AIR);
                broadcast_dim(players, dimension, &pkt_block_change(bp, block_states::AIR));
            }
            let sx = f64::from(b2.x) + 0.5;
            let sy = f64::from(b2.y) + 0.05;
            let sz = f64::from(b2.z) + 0.5;
            if let Some(eid) =
                spawn_server_mob_in_dim(99, dimension, sx, sy, sz, world, players, next_entity_id)
            {
                world.mob_extra.entry(eid).or_default().player_created = true;
                broadcast_dim(players, dimension, &pkt_entity_metadata_byte(eid, 16, 1));
            }
            // Vanilla `BlockPumpkin.java:92-102`: 120 SNOWBALL (31) particles.
            broadcast_dim(
                players,
                dimension,
                &pkt_particles(
                    31,
                    false,
                    sx as f32,
                    (f64::from(b2.y) + 1.95) as f32,
                    sz as f32,
                    0.35,
                    1.0,
                    0.35,
                    0.0,
                    120,
                    &[],
                ),
            );
            for &bp in &cleared {
                on_block_changed_in_dim(dimension, bp, world, players, next_entity_id);
            }
            return true;
        }
    }

    false
}

/// Vanilla 1.8.9 `BlockSkull.checkWitherSpawn` (`BlockSkull.java:161-213`) + `BlockPattern.match`:
/// Matches ALL 3D orientations (upright, upside-down, and horizontal along X/Y/Z) of the
/// 3x3 Wither T-shape (`"^^^"`, `"###"`, `"~#~"`) on non-Peaceful difficulty!
/// When matched: clears all 7 blocks & `world.skulls` entries, spawns Wither (`64`) with
/// `wither_invuln = 220` & `hp = 100.0`, broadcasts `S0F`, `DW 20 = 220`, `DW 6 = 100.0`, and 120 snowball particles.
pub(crate) fn try_spawn_wither_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    let dim_i8 = dimension as i8;
    // Exact `BlockSkull.java:162`: `if (pos.getY() >= 2 && worldIn.getDifficulty() != EnumDifficulty.PEACEFUL)`
    if pos.y < 2
        || world.config.difficulty == 0
        || (world.get_block_in_dim(dimension, pos) >> 4) != 144
        || !world
            .skulls
            .get(&(dim_i8, pos))
            .is_some_and(|s| s.skull_type == 1)
    {
        return false;
    }

    let is_wither_skull = |world: &mut ServerWorld, block_pos: BlockPos| -> bool {
        (0..256).contains(&block_pos.y)
            && (world.get_block_in_dim(dimension, block_pos) >> 4) == 144
            && world.skulls
                .get(&(dim_i8, block_pos))
                .is_some_and(|s| s.skull_type == 1)
    };
    let is_block = |world: &mut ServerWorld, block_pos: BlockPos, expected_bid: u16| -> bool {
        (0..256).contains(&block_pos.y) && (world.get_block_in_dim(dimension, block_pos) >> 4) == expected_bid
    };

    // Enumerate all 12 unique 3D orientations `(spine_dir, arm_dir)`:
    // `spine_dir` points from the middle skull row toward the soul sand T-body (6 directions),
    // and `arm_dir` is either orthogonal axis for the 3-skull row (2 unordered axes per spine_dir).
    const ORIENTATIONS: [((i32, i32, i32), (i32, i32, i32)); 12] = [
        // Upright vertical (skulls on top, body below)
        ((0, -1, 0), (1, 0, 0)),
        ((0, -1, 0), (0, 0, 1)),
        // Upside-down vertical (skulls on bottom, body above)
        ((0, 1, 0), (1, 0, 0)),
        ((0, 1, 0), (0, 0, 1)),
        // Horizontal along +X / -X
        ((1, 0, 0), (0, 0, 1)),
        ((1, 0, 0), (0, 1, 0)),
        ((-1, 0, 0), (0, 0, 1)),
        ((-1, 0, 0), (0, 1, 0)),
        // Horizontal along +Z / -Z
        ((0, 0, 1), (1, 0, 0)),
        ((0, 0, 1), (0, 1, 0)),
        ((0, 0, -1), (1, 0, 0)),
        ((0, 0, -1), (0, 1, 0)),
    ];

    let step = |base: BlockPos, d: (i32, i32, i32), k: i32| -> BlockPos {
        BlockPos::new(base.x + d.0 * k, base.y + d.1 * k, base.z + d.2 * k)
    };

    for (spine, arm) in ORIENTATIONS {
        for offset in [-1i32, 0, 1] {
            let skull_m = step(pos, arm, -offset);
            let skull_l = step(skull_m, arm, -1);
            let skull_r = step(skull_m, arm, 1);
            if !is_wither_skull(world, skull_l)
                || !is_wither_skull(world, skull_m)
                || !is_wither_skull(world, skull_r)
            {
                continue;
            }

            let sand_m = step(skull_m, spine, 1);
            let sand_l = step(sand_m, arm, -1);
            let sand_r = step(sand_m, arm, 1);
            let sand_b = step(skull_m, spine, 2);
            let air_bl = step(sand_b, arm, -1);
            let air_br = step(sand_b, arm, 1);

            if is_block(world, sand_l, 88)
                && is_block(world, sand_m, 88)
                && is_block(world, sand_r, 88)
                && is_block(world, sand_b, 88)
                && is_block(world, air_bl, 0)
                && is_block(world, air_br, 0)
            {
                let cleared = [skull_l, skull_m, skull_r, sand_l, sand_m, sand_r, sand_b];
                for &bp in &cleared {
                    world.skulls.remove(&(dim_i8, bp));
                    world.set_block_in_dim(dimension, bp, block_states::AIR);
                    broadcast_dim(players, dimension, &pkt_block_change(bp, block_states::AIR));
                }

                // Exact `BlockSkull.java:180-184`: spawn at `translateOffset(1, 2, 0)` (= `sand_b`)!
                let wx = f64::from(sand_b.x) + 0.5;
                let wy = f64::from(sand_b.y) + 0.55;
                let wz = f64::from(sand_b.z) + 0.5;
                // Pattern plane normal axis X -> yaw 0.0, else 90.0.
                let normal_is_x = spine.0 == 0 && arm.0 == 0;
                let yaw = if normal_is_x { 0.0 } else { 90.0 };
                if let Some(eid) =
                    spawn_server_mob_in_dim(64, dimension, wx, wy, wz, world, players, next_entity_id)
                {
                    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == eid) {
                        m.hp = 100.0;
                        m.yaw = yaw;
                        m.head_yaw = yaw;
                    }
                    world.mob_extra.entry(eid).or_default().wither_invuln = 220;
                    broadcast_dim(players, dimension, &pkt_md_int(eid, 20, 220));
                    broadcast_dim(players, dimension, &pkt_entity_metadata_health(eid, 100.0));
                }

                // Exact `BlockSkull.java:186-192`: trigger `AchievementList.spawnWither` for all
                // players whose AABB intersects `entitywither.getEntityBoundingBox().expand(50, 50, 50)`
                // (applies to both manual skull placement and dispenser-placed skulls!).
                for p in players.values_mut() {
                    if p.dimension == dimension
                        && p.x + 0.3 > wx - 50.45
                        && p.x - 0.3 < wx + 50.45
                        && p.y + 1.8 > wy - 50.0
                        && p.y < wy + 53.5
                        && p.z + 0.3 > wz - 50.45
                        && p.z - 0.3 < wz + 50.45
                    {
                        grant_achievement(p, "achievement.spawnWither");
                    }
                }

                // Vanilla `BlockSkull.java:193-203`: 120 SNOWBALL (31) particles.
                broadcast_dim(
                    players,
                    dimension,
                    &pkt_particles(
                        31,
                        false,
                        wx as f32,
                        (f64::from(sand_b.y) + 1.95) as f32,
                        wz as f32,
                        0.35,
                        1.0,
                        0.35,
                        0.0,
                        120,
                        &[],
                    ),
                );
                for &bp in &cleared {
                    on_block_changed_in_dim(dimension, bp, world, players, next_entity_id);
                }
                return true;
            }
        }
    }

    false
}
