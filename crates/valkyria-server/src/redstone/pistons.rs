use std::collections::{HashMap, HashSet};

use valkyria_core::BlockPos;

use crate::*;
/// Finalize and remove an active `ServerMovingPiston` at `(dim, pos)` immediately
/// (matches vanilla `TileEntityPiston.clearPistonTileEntity`, `TileEntityPiston.java:95-105`).
/// Returns `true` if a moving piston block `36` was finalized into its stored state.
pub(super) fn clear_moving_piston_at(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    if let Some(idx) = world
        .moving_pistons
        .iter()
        .position(|mp| mp.dimension == dimension && mp.pos == pos)
    {
        let mp = world.moving_pistons.remove(idx);
        if (world.get_block_in_dim(dimension, pos) >> 4) == 36 {
            world.set_block_in_dim(dimension, pos, mp.stored_state);
            broadcast_dim(players, dimension, &pkt_block_change(pos, mp.stored_state));
            return true;
        }
    }
    false
}

/// Collision-safe single-axis displacement for non-slime piston pushing (`Entity.moveEntity`),
/// preventing entities from clipping into solid walls.
fn clamp_piston_push_axis(
    dimension: i32,
    e_min: [f64; 3],
    e_max: [f64; 3],
    dx: i32,
    dy: i32,
    dz: i32,
    move_amount: f64,
    world: &mut ServerWorld,
) -> (f64, f64, f64) {
    let mut ox = f64::from(dx) * move_amount;
    let mut oy = f64::from(dy) * move_amount;
    let mut oz = f64::from(dz) * move_amount;
    let sweep_min = [
        e_min[0].min(e_min[0] + ox),
        e_min[1].min(e_min[1] + oy),
        e_min[2].min(e_min[2] + oz),
    ];
    let sweep_max = [
        e_max[0].max(e_max[0] + ox),
        e_max[1].max(e_max[1] + oy),
        e_max[2].max(e_max[2] + oz),
    ];
    let bx0 = (sweep_min[0].floor() as i32) - 1;
    let bx1 = (sweep_max[0].floor() as i32) + 1;
    let by0 = ((sweep_min[1].floor() as i32) - 1).max(0);
    let by1 = ((sweep_max[1].floor() as i32) + 1).min(255);
    let bz0 = (sweep_min[2].floor() as i32) - 1;
    let bz1 = (sweep_max[2].floor() as i32) + 1;
    for by in by0..=by1 {
        for bx in bx0..=bx1 {
            for bz in bz0..=bz1 {
                let block_pos = BlockPos::new(bx, by, bz);
                let block_state = world.get_block_in_dim(dimension, block_pos);
                let block_id = block_state >> 4;
                if block_id == 0 || block_id == 36 {
                    continue;
                }
                let Some((bmin, bmax)) = block_collision_box(block_id, block_state & 0x0F, block_pos) else {
                    continue;
                };
                if dx != 0
                    && e_max[1] > bmin[1]
                    && e_min[1] < bmax[1]
                    && e_max[2] > bmin[2]
                    && e_min[2] < bmax[2]
                {
                    if ox > 0.0 && e_max[0] <= bmin[0] + 1e-4 {
                        ox = ox.min((bmin[0] - e_max[0]).max(0.0));
                    } else if ox < 0.0 && e_min[0] >= bmax[0] - 1e-4 {
                        ox = ox.max((bmax[0] - e_min[0]).min(0.0));
                    }
                }
                if dy != 0
                    && e_max[0] > bmin[0]
                    && e_min[0] < bmax[0]
                    && e_max[2] > bmin[2]
                    && e_min[2] < bmax[2]
                {
                    if oy > 0.0 && e_max[1] <= bmin[1] + 1e-4 {
                        oy = oy.min((bmin[1] - e_max[1]).max(0.0));
                    } else if oy < 0.0 && e_min[1] >= bmax[1] - 1e-4 {
                        oy = oy.max((bmax[1] - e_min[1]).min(0.0));
                    }
                }
                if dz != 0
                    && e_max[0] > bmin[0]
                    && e_min[0] < bmax[0]
                    && e_max[1] > bmin[1]
                    && e_min[1] < bmax[1]
                {
                    if oz > 0.0 && e_max[2] <= bmin[2] + 1e-4 {
                        oz = oz.min((bmin[2] - e_max[2]).max(0.0));
                    } else if oz < 0.0 && e_min[2] >= bmax[2] - 1e-4 {
                        oz = oz.max((bmax[2] - e_min[2]).min(0.0));
                    }
                }
            }
        }
    }
    (ox, oy, oz)
}

/// Vanilla 1.8.9 `TileEntityPiston.launchWithSlimeBlock` (`TileEntityPiston.java:58-93`) +
/// `BlockPistonMoving.getBoundingBox` (`BlockPistonMoving.java:165-200`):
/// pushes/launches ALL overlapping entity types (players, mobs with true hitboxes, dropped items,
/// primed TNT, minecarts, boats, armor stands, projectiles, XP orbs, and falling blocks).
/// Extending Slime Blocks (`165`) set ONLY the push axis velocity to `±1.0` preserving perpendicular momentum;
/// other blocks apply collision-checked `moveEntity` displacement!
fn push_entities_for_moving_piston(
    mp: &ServerMovingPiston,
    eval_progress: f32,
    move_amount: f64,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    let Some((dx, dy, dz)) = piston_facing_offset(mp.facing) else {
        return;
    };
    let stored_block_id = mp.stored_state >> 4;
    let stored_meta = mp.stored_state & 0x0F;
    if stored_block_id == 0 || stored_block_id == 36 {
        return;
    }
    let Some((bmin, bmax)) = block_collision_box(stored_block_id, stored_meta, mp.pos) else {
        return;
    };
    let offset_t = if mp.extending {
        1.0 - f64::from(eval_progress)
    } else {
        f64::from(eval_progress) - 1.0
    };
    let fdx = f64::from(dx);
    let fdy = f64::from(dy);
    let fdz = f64::from(dz);

    let mut min_x = bmin[0];
    let mut min_y = bmin[1];
    let mut min_z = bmin[2];
    let mut max_x = bmax[0];
    let mut max_y = bmax[1];
    let mut max_z = bmax[2];
    if dx < 0 {
        min_x -= fdx * offset_t;
    } else {
        max_x -= fdx * offset_t;
    }
    if dy < 0 {
        min_y -= fdy * offset_t;
    } else {
        max_y -= fdy * offset_t;
    }
    if dz < 0 {
        min_z -= fdz * offset_t;
    } else {
        max_z -= fdz * offset_t;
    }
    if min_x > max_x {
        std::mem::swap(&mut min_x, &mut max_x);
    }
    if min_y > max_y {
        std::mem::swap(&mut min_y, &mut max_y);
    }
    if min_z > max_z {
        std::mem::swap(&mut min_z, &mut max_z);
    }
    let p_min = [min_x, min_y, min_z];
    let p_max = [max_x, max_y, max_z];
    let is_slime_launch = stored_block_id == 165 && mp.extending;

    // 1. Overlapping Players (`TileEntityPiston.java:71-88`):
    //    Slime launch sets ONLY the push axis velocity to `±1.0`, preserving perpendicular momentum!
    let mut pushed_players: Vec<(u64, i32, f64, f64, f64, f32, f32, bool)> = Vec::new();
    for p in players.values_mut() {
        if p.is_dead || p.gamemode == 3 || p.dimension != mp.dimension {
            continue;
        }
        let e_min = [p.x - 0.3, p.y, p.z - 0.3];
        let e_max = [p.x + 0.3, p.y + 1.8, p.z + 0.3];
        if aabb_intersects(e_min, e_max, p_min, p_max) {
            if is_slime_launch {
                if dy > 0 {
                    p.fall_distance = 0.0;
                    p.on_ground = false;
                }
                let pex = world.player_extra.entry(p.conn_id).or_default();
                if dx != 0 {
                    pex.vx = fdx;
                }
                if dy != 0 {
                    pex.vy = fdy;
                }
                if dz != 0 {
                    pex.vz = fdz;
                }
                let (nvx, nvy, nvz) = (pex.vx, pex.vy, pex.vz);
                p.send(pkt_entity_velocity(p.entity_id, nvx, nvy, nvz));
            } else {
                let (ox, oy, oz) = clamp_piston_push_axis(
                    mp.dimension,
                    e_min,
                    e_max,
                    dx,
                    dy,
                    dz,
                    move_amount,
                    world,
                );
                p.x += ox;
                p.y += oy;
                p.z += oz;
                p.send(pkt_entity_velocity(p.entity_id, ox, oy, oz));
                pushed_players.push((
                    p.conn_id,
                    p.entity_id,
                    p.x,
                    p.y,
                    p.z,
                    p.yaw,
                    p.pitch,
                    p.on_ground,
                ));
            }
        }
    }
    for (cid, eid, x, y, z, yaw, pitch, on_ground) in pushed_players {
        broadcast_dim_except(
            players,
            mp.dimension,
            cid,
            &pkt_entity_teleport(eid, x, y, z, yaw, pitch, on_ground),
        );
    }

    // 2. Overlapping Mobs (using true per-mob hitbox dimensions via `mob_hitbox_size`).
    let mob_boxes: Vec<(usize, [f64; 3], [f64; 3])> = world
        .mobs
        .iter()
        .enumerate()
        .filter(|(_, m)| m.dimension == mp.dimension)
        .filter_map(|(i, m)| {
            let slime_sz = world
                .mob_extra
                .get(&m.entity_id)
                .map(|e| e.slime_size.max(1))
                .unwrap_or(1);
            let (mw, mh) = mob_hitbox_size(m.mob_type, m.is_baby, slime_sz);
            let hw = mw * 0.5;
            let e_min = [m.x - hw, m.y, m.z - hw];
            let e_max = [m.x + hw, m.y + mh, m.z + hw];
            aabb_intersects(e_min, e_max, p_min, p_max).then_some((i, e_min, e_max))
        })
        .collect();
    for (idx, e_min, e_max) in mob_boxes {
        if is_slime_launch {
            let m = &mut world.mobs[idx];
            if dx != 0 {
                m.vx = fdx;
            }
            if dy != 0 {
                m.vy = fdy;
                if dy > 0 {
                    m.on_ground = false;
                }
            }
            if dz != 0 {
                m.vz = fdz;
            }
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_velocity(m.entity_id, m.vx, m.vy, m.vz),
            );
        } else {
            let (ox, oy, oz) = clamp_piston_push_axis(
                mp.dimension,
                e_min,
                e_max,
                dx,
                dy,
                dz,
                move_amount,
                world,
            );
            let m = &mut world.mobs[idx];
            m.x += ox;
            m.y += oy;
            m.z += oz;
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_teleport(m.entity_id, m.x, m.y, m.z, m.yaw, m.pitch, m.on_ground),
            );
        }
    }

    // 3. Overlapping Dropped Items.
    let item_boxes: Vec<(usize, [f64; 3], [f64; 3])> = world
        .dropped_items
        .iter()
        .enumerate()
        .filter(|(_, d)| d.dimension == mp.dimension)
        .filter_map(|(i, d)| {
            let e_min = [d.x - 0.125, d.y, d.z - 0.125];
            let e_max = [d.x + 0.125, d.y + 0.25, d.z + 0.125];
            aabb_intersects(e_min, e_max, p_min, p_max).then_some((i, e_min, e_max))
        })
        .collect();
    for (idx, e_min, e_max) in item_boxes {
        if is_slime_launch {
            let d = &mut world.dropped_items[idx];
            if dx != 0 {
                d.vx = fdx;
            }
            if dy != 0 {
                d.vy = fdy;
            }
            if dz != 0 {
                d.vz = fdz;
            }
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_velocity(d.entity_id, d.vx, d.vy, d.vz),
            );
        } else {
            let (ox, oy, oz) = clamp_piston_push_axis(
                mp.dimension,
                e_min,
                e_max,
                dx,
                dy,
                dz,
                move_amount,
                world,
            );
            let d = &mut world.dropped_items[idx];
            d.x += ox;
            d.y += oy;
            d.z += oz;
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_teleport(d.entity_id, d.x, d.y, d.z, 0.0, 0.0, false),
            );
        }
    }

    // 4. Overlapping Primed TNT (`0.98 × 0.98`, enabling vanilla slime-block TNT cannons!).
    let tnt_boxes: Vec<(usize, [f64; 3], [f64; 3])> = world
        .primed_tnts
        .iter()
        .enumerate()
        .filter(|(_, t)| t.dimension == mp.dimension)
        .filter_map(|(i, t)| {
            let e_min = [t.x - 0.49, t.y, t.z - 0.49];
            let e_max = [t.x + 0.49, t.y + 0.98, t.z + 0.49];
            aabb_intersects(e_min, e_max, p_min, p_max).then_some((i, e_min, e_max))
        })
        .collect();
    for (idx, e_min, e_max) in tnt_boxes {
        if is_slime_launch {
            let t = &mut world.primed_tnts[idx];
            if dx != 0 {
                t.vx = fdx;
            }
            if dy != 0 {
                t.vy = fdy;
            }
            if dz != 0 {
                t.vz = fdz;
            }
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_velocity(t.entity_id, t.vx, t.vy, t.vz),
            );
        } else {
            let (ox, oy, oz) = clamp_piston_push_axis(
                mp.dimension,
                e_min,
                e_max,
                dx,
                dy,
                dz,
                move_amount,
                world,
            );
            let t = &mut world.primed_tnts[idx];
            t.x += ox;
            t.y += oy;
            t.z += oz;
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_teleport(t.entity_id, t.x, t.y, t.z, 0.0, 0.0, false),
            );
        }
    }

    // 5. Overlapping Vehicles (Minecarts `0.98 × 0.7`, Boats `1.5 × 0.6`).
    let veh_boxes: Vec<(usize, [f64; 3], [f64; 3])> = world
        .vehicles
        .iter()
        .enumerate()
        .filter(|(_, v)| v.dimension == mp.dimension)
        .filter_map(|(i, v)| {
            let (hw, h) = if v.kind == VehicleKind::Boat {
                (0.75, 0.6)
            } else {
                (0.49, 0.7)
            };
            let e_min = [v.x - hw, v.y, v.z - hw];
            let e_max = [v.x + hw, v.y + h, v.z + hw];
            aabb_intersects(e_min, e_max, p_min, p_max).then_some((i, e_min, e_max))
        })
        .collect();
    for (idx, e_min, e_max) in veh_boxes {
        if is_slime_launch {
            let v = &mut world.vehicles[idx];
            if dx != 0 {
                v.vx = fdx;
            }
            if dy != 0 {
                v.vy = fdy;
            }
            if dz != 0 {
                v.vz = fdz;
            }
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_velocity(v.entity_id, v.vx, v.vy, v.vz),
            );
        } else {
            let (ox, oy, oz) = clamp_piston_push_axis(
                mp.dimension,
                e_min,
                e_max,
                dx,
                dy,
                dz,
                move_amount,
                world,
            );
            let v = &mut world.vehicles[idx];
            v.x += ox;
            v.y += oy;
            v.z += oz;
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_teleport(v.entity_id, v.x, v.y, v.z, v.yaw, 0.0, false),
            );
        }
    }

    // 6. Overlapping Armor Stands (non-marker).
    let stand_boxes: Vec<(usize, [f64; 3], [f64; 3])> = world
        .armor_stands
        .iter()
        .enumerate()
        .filter(|(_, a)| a.dimension == mp.dimension && !a.marker)
        .filter_map(|(i, a)| {
            let (hw, h) = if a.small { (0.125, 0.9875) } else { (0.25, 1.975) };
            let e_min = [a.x - hw, a.y, a.z - hw];
            let e_max = [a.x + hw, a.y + h, a.z + hw];
            aabb_intersects(e_min, e_max, p_min, p_max).then_some((i, e_min, e_max))
        })
        .collect();
    for (idx, e_min, e_max) in stand_boxes {
        if is_slime_launch {
            let a = &world.armor_stands[idx];
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_velocity(a.entity_id, fdx, fdy, fdz),
            );
        } else {
            let (ox, oy, oz) = clamp_piston_push_axis(
                mp.dimension,
                e_min,
                e_max,
                dx,
                dy,
                dz,
                move_amount,
                world,
            );
            let a = &mut world.armor_stands[idx];
            a.x += ox;
            a.y += oy;
            a.z += oz;
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_teleport(a.entity_id, a.x, a.y, a.z, a.yaw, 0.0, false),
            );
        }
    }

    // 7. Overlapping Projectiles (Arrows, Snowballs, Eggs, Fireballs, Potions, etc.).
    let proj_boxes: Vec<(usize, [f64; 3], [f64; 3])> = world
        .projectiles
        .iter()
        .enumerate()
        .filter(|(_, pr)| pr.dimension == mp.dimension)
        .filter_map(|(i, pr)| {
            let hw = if pr.kind == ProjectileKind::Arrow { 0.25 } else { 0.125 };
            let h = hw * 2.0;
            let e_min = [pr.x - hw, pr.y, pr.z - hw];
            let e_max = [pr.x + hw, pr.y + h, pr.z + hw];
            aabb_intersects(e_min, e_max, p_min, p_max).then_some((i, e_min, e_max))
        })
        .collect();
    for (idx, e_min, e_max) in proj_boxes {
        if is_slime_launch {
            let pr = &mut world.projectiles[idx];
            pr.in_ground = false;
            pr.stuck_block = None;
            if dx != 0 {
                pr.vx = fdx;
            }
            if dy != 0 {
                pr.vy = fdy;
            }
            if dz != 0 {
                pr.vz = fdz;
            }
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_velocity(pr.entity_id, pr.vx, pr.vy, pr.vz),
            );
        } else {
            let (ox, oy, oz) = clamp_piston_push_axis(
                mp.dimension,
                e_min,
                e_max,
                dx,
                dy,
                dz,
                move_amount,
                world,
            );
            let pr = &mut world.projectiles[idx];
            pr.in_ground = false;
            pr.stuck_block = None;
            pr.x += ox;
            pr.y += oy;
            pr.z += oz;
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_teleport(pr.entity_id, pr.x, pr.y, pr.z, pr.yaw, pr.pitch, false),
            );
        }
    }

    // 8. Overlapping XP Orbs (`0.5 × 0.5`).
    let orb_boxes: Vec<(usize, [f64; 3], [f64; 3])> = world
        .xp_orbs
        .iter()
        .enumerate()
        .filter(|(_, o)| o.dimension == mp.dimension)
        .filter_map(|(i, o)| {
            let e_min = [o.x - 0.25, o.y, o.z - 0.25];
            let e_max = [o.x + 0.25, o.y + 0.5, o.z + 0.25];
            aabb_intersects(e_min, e_max, p_min, p_max).then_some((i, e_min, e_max))
        })
        .collect();
    for (idx, e_min, e_max) in orb_boxes {
        if is_slime_launch {
            let o = &mut world.xp_orbs[idx];
            if dx != 0 {
                o.vx = fdx;
            }
            if dy != 0 {
                o.vy = fdy;
            }
            if dz != 0 {
                o.vz = fdz;
            }
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_velocity(o.entity_id, o.vx, o.vy, o.vz),
            );
        } else {
            let (ox, oy, oz) = clamp_piston_push_axis(
                mp.dimension,
                e_min,
                e_max,
                dx,
                dy,
                dz,
                move_amount,
                world,
            );
            let o = &mut world.xp_orbs[idx];
            o.x += ox;
            o.y += oy;
            o.z += oz;
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_teleport(o.entity_id, o.x, o.y, o.z, 0.0, 0.0, false),
            );
        }
    }

    // 9. Overlapping Falling Blocks (`0.98 × 0.98`, enabling vanilla sand/anvil slime launchers!).
    let fb_boxes: Vec<(usize, [f64; 3], [f64; 3])> = world
        .falling_blocks
        .iter()
        .enumerate()
        .filter(|(_, fb)| fb.dimension == mp.dimension)
        .filter_map(|(i, fb)| {
            let e_min = [fb.x - 0.49, fb.y, fb.z - 0.49];
            let e_max = [fb.x + 0.49, fb.y + 0.98, fb.z + 0.49];
            aabb_intersects(e_min, e_max, p_min, p_max).then_some((i, e_min, e_max))
        })
        .collect();
    for (idx, e_min, e_max) in fb_boxes {
        if is_slime_launch {
            let fb = &mut world.falling_blocks[idx];
            if dx != 0 {
                fb.vx = fdx;
            }
            if dy != 0 {
                fb.vy = fdy;
            }
            if dz != 0 {
                fb.vz = fdz;
            }
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_velocity(fb.entity_id, fb.vx, fb.vy, fb.vz),
            );
        } else {
            let (ox, oy, oz) = clamp_piston_push_axis(
                mp.dimension,
                e_min,
                e_max,
                dx,
                dy,
                dz,
                move_amount,
                world,
            );
            let fb = &mut world.falling_blocks[idx];
            fb.x += ox;
            fb.y += oy;
            fb.z += oz;
            broadcast_dim(
                players,
                mp.dimension,
                &pkt_entity_teleport(fb.entity_id, fb.x, fb.y, fb.z, 0.0, 0.0, false),
            );
        }
    }
}

/// Advance all active server-side `TileEntityPiston` (Block `36`) animations at 20 TPS
/// (`TileEntityPiston.java:108-128`): steps `progress` by `+0.5` per tick (`0.0 -> 0.5 -> 1.0`),
/// pushes/launches overlapping entities, and when `last_progress >= 1.0` finalizes Block `36`
/// to `stored_state`, broadcasts `S23 BlockChange`, and triggers `on_block_changed_in_dim`.
#[allow(dead_code)]
pub(crate) fn tick_moving_pistons(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if world.moving_pistons.is_empty() {
        return;
    }
    let active = std::mem::take(&mut world.moving_pistons);
    let mut survivors = Vec::with_capacity(active.len());
    let mut finalized: Vec<(i32, BlockPos)> = Vec::new();

    for mut mp in active {
        if (world.get_block_in_dim(mp.dimension, mp.pos) >> 4) != 36 {
            continue;
        }
        mp.last_progress = mp.progress;
        if mp.last_progress >= 1.0 {
            push_entities_for_moving_piston(&mp, 1.0, 0.25, world, players);
            if (world.get_block_in_dim(mp.dimension, mp.pos) >> 4) == 36 {
                world.set_block_in_dim(mp.dimension, mp.pos, mp.stored_state);
                broadcast_dim(
                    players,
                    mp.dimension,
                    &pkt_block_change(mp.pos, mp.stored_state),
                );
                finalized.push((mp.dimension, mp.pos));
            }
        } else {
            mp.progress = (mp.progress + 0.5).min(1.0);
            if mp.extending {
                let move_amt = f64::from(mp.progress - mp.last_progress) + 0.0625;
                push_entities_for_moving_piston(&mp, mp.progress, move_amt, world, players);
            }
            survivors.push(mp);
        }
    }

    world.moving_pistons = survivors;

    for (dim, pos) in finalized {
        on_block_changed_in_dim(dim, pos, world, players, next_entity_id);
    }
}

/// Check if a block state cannot be pushed or pulled by a Piston
/// (Obsidian, Bedrock, Anvil `145`, non-destroy TileEntities, Extended Piston).
#[inline]
pub(crate) fn is_piston_immovable(st_val: u16) -> bool {
    let block_id = st_val >> 4;
    let m = st_val & 0x0F;
    matches!(
        block_id,
        7 | 23 | 25 | 34 | 36 | 49 | 52 | 54 | 61 | 62 | 63 | 68 | 84 | 90 | 116 | 117 | 119
            | 120 | 130 | 137 | 138 | 145 | 146 | 151 | 154 | 158 | 166 | 176 | 177 | 178
    ) || ((block_id == 29 || block_id == 33) && (m & 8) != 0)
}

/// Vanilla 1.8.9 `Block.getMobilityFlag() == 1` (`EnumPushReaction.DESTROY`):
/// blocks popped/broken (dropping loot) when pushed by a Piston, and never pulled by a Sticky Piston!
/// Note: Carpet (`171`) has mobility flag 0 (`Material.carpet`) and IS pushable in vanilla 1.8.9!
#[inline]
pub(crate) fn is_piston_destroyed_block(block_id: u16) -> bool {
    matches!(
        block_id,
        6 | 8..=11
            | 18
            | 26
            | 30..=32
            | 37..=40
            | 50
            | 51
            | 55
            | 59
            | 64
            | 65
            | 69
            | 70
            | 71
            | 72
            | 75..=78
            | 81
            | 83
            | 86
            | 91..=94
            | 103..=106
            | 111
            | 115
            | 122
            | 127
            | 131
            | 132
            | 140..=144
            | 147..=150
            | 161
            | 175
            | 193..=197
    )
}

/// Vanilla 1.8.9 `BlockPistonStructureHelper` BFS: returns `(to_move, to_destroy)` for a Piston push/pull!
/// - Only Slime Blocks (`bid == 165`) pull their 6 orthogonal movable neighbors (`BlockPistonStructureHelper.java:149`);
///   pushing a regular non-slime block past a Slime Block does NOT grab the Slime Block sideways.
/// - When `allow_destroy` is `true` (extending), `is_piston_destroyed_block` blocks (including Tall Grass, Vines,
///   Snow Layers, Fire, and Fluids) are collected into `to_destroy` rather than silently overwritten!
pub(crate) fn collect_piston_plan(
    dimension: i32,
    start: BlockPos,
    dir: (i32, i32, i32),
    piston_pos: BlockPos,
    ignore_pos: Option<BlockPos>,
    allow_destroy: bool,
    world: &mut ServerWorld,
) -> Option<(Vec<(BlockPos, u16)>, Vec<(BlockPos, u16)>)> {
    if !(0..256).contains(&start.y) || !world.world_border.contains_block_in_dim(dimension, start) {
        return None;
    }
    let start_st = world.get_block_in_dim(dimension, start);
    let start_id = start_st >> 4;
    if start_id == 0 {
        return Some((Vec::new(), Vec::new()));
    }
    if is_piston_destroyed_block(start_id) {
        return if allow_destroy {
            Some((Vec::new(), vec![(start, start_st)]))
        } else {
            None
        };
    }
    if is_piston_immovable(start_st) {
        return None;
    }

    let mut visited: HashSet<BlockPos> = HashSet::new();
    let mut destroy_set: HashSet<BlockPos> = HashSet::new();
    let mut queue: VecDeque<BlockPos> = VecDeque::new();
    let mut cluster: Vec<(BlockPos, u16)> = Vec::new();
    let mut to_destroy: Vec<(BlockPos, u16)> = Vec::new();

    visited.insert(start);
    queue.push_back(start);

    while let Some(p) = queue.pop_front() {
        if !(0..256).contains(&p.y)
            || !world.world_border.contains_block_in_dim(dimension, p)
            || p == piston_pos
            || Some(p) == ignore_pos
        {
            return None;
        }
        let block_state = world.get_block_in_dim(dimension, p);
        let block_id = block_state >> 4;
        if block_id == 0 {
            continue;
        }
        if is_piston_destroyed_block(block_id) {
            if allow_destroy {
                if destroy_set.insert(p) {
                    to_destroy.push((p, block_state));
                }
                continue;
            }
            return None;
        }
        if is_piston_immovable(block_state) {
            return None;
        }
        cluster.push((p, block_state));
        if cluster.len() > 12 {
            return None;
        }

        // Block directly in front along movement direction must also move (unless air, destroyable, or ignored piston head)
        let next = BlockPos::new(p.x + dir.0, p.y + dir.1, p.z + dir.2);
        if !(0..256).contains(&next.y)
            || !world.world_border.contains_block_in_dim(dimension, next)
            || next == piston_pos
        {
            return None;
        }
        if Some(next) != ignore_pos {
            let next_st = world.get_block_in_dim(dimension, next);
            let next_id = next_st >> 4;
            if next_id != 0 {
                if is_piston_destroyed_block(next_id) {
                    if allow_destroy {
                        if destroy_set.insert(next) {
                            to_destroy.push((next, next_st));
                        }
                    } else {
                        return None;
                    }
                } else if is_piston_immovable(next_st) {
                    return None;
                } else if visited.insert(next) {
                    queue.push_back(next);
                }
            }
        }

        // Slime Block (165): ONLY Slime Blocks pull their 6 orthogonal movable neighbors (`BlockPistonStructureHelper.java:149`)!
        if block_id == 165 {
            for (ax, ay, az) in [
                (1, 0, 0),
                (-1, 0, 0),
                (0, 1, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                let adj = BlockPos::new(p.x + ax, p.y + ay, p.z + az);
                if !(0..256).contains(&adj.y) || adj == piston_pos || Some(adj) == ignore_pos {
                    continue;
                }
                let adj_st = world.get_block_in_dim(dimension, adj);
                let adj_id = adj_st >> 4;
                if adj_id == 0
                    || is_piston_immovable(adj_st)
                    || is_piston_destroyed_block(adj_id)
                {
                    continue;
                }
                if visited.insert(adj) {
                    queue.push_back(adj);
                }
            }
        }
    }

    // Verify every block's destination is inside the cluster, ignored (retracting head), destroyable, or air.
    for &(p, _) in &cluster {
        let dst = BlockPos::new(p.x + dir.0, p.y + dir.1, p.z + dir.2);
        if !(0..256).contains(&dst.y) || dst == piston_pos {
            return None;
        }
        if visited.contains(&dst) || Some(dst) == ignore_pos || destroy_set.contains(&dst) {
            continue;
        }
        let dst_st = world.get_block_in_dim(dimension, dst);
        let dst_id = dst_st >> 4;
        if dst_id != 0 {
            if allow_destroy && is_piston_destroyed_block(dst_id) {
                if destroy_set.insert(dst) {
                    to_destroy.push((dst, dst_st));
                }
            } else {
                return None;
            }
        }
    }

    Some((cluster, to_destroy))
}

/// BFS-collect connected movable blocks for Piston push/pull (legacy wrapper over `collect_piston_plan`).
#[allow(dead_code)]
pub(crate) fn collect_piston_cluster(
    dimension: i32,
    start: BlockPos,
    dir: (i32, i32, i32),
    piston_pos: BlockPos,
    ignore_pos: Option<BlockPos>,
    world: &mut ServerWorld,
) -> Option<Vec<(BlockPos, u16)>> {
    collect_piston_plan(dimension, start, dir, piston_pos, ignore_pos, true, world).map(|(c, _)| c)
}
