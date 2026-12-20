use super::*;

const SQUID_HALF_W: f64 = 0.475;
const SQUID_H: f64 = 0.95;

fn swim_squid(world: &mut ServerWorld, mob: &mut ServerMob, sq_vec: &mut [f32; 3]) {
    // Full 3D AABB `moveEntity` sweep against solid blocks + strict horizontal water containment
    // (never let swimming squids propel out of shallow ponds onto dry grass banks!).
    let squid_center_in_water = |world: &mut ServerWorld, dimension: i32, cx: f64, cy: f64, cz: f64| -> bool {
        let bx = cx.floor() as i32;
        let bz = cz.floor() as i32;
        let by_lo = (cy + 0.25).floor().clamp(0.0, 255.0) as i32;
        let by_hi = (cy + 0.60).floor().clamp(0.0, 255.0) as i32;
        matches!(world.get_block_in_dim(dimension, BlockPos::new(bx, by_lo, bz)) >> 4, 8 | 9)
            || matches!(world.get_block_in_dim(dimension, BlockPos::new(bx, by_hi, bz)) >> 4, 8 | 9)
    };
    if mob.vx.abs() > 1e-6 {
        let cand_x = mob.x + mob.vx;
        let (hit_x, _) = aabb_collides_world(
            world,
            mob.dimension,
            cand_x - SQUID_HALF_W,
            cand_x + SQUID_HALF_W,
            mob.y,
            mob.y + SQUID_H,
            mob.z - SQUID_HALF_W,
            mob.z + SQUID_HALF_W,
        );
        if !hit_x && squid_center_in_water(world, mob.dimension, cand_x, mob.y, mob.z) {
            mob.x = cand_x;
        } else {
            mob.vx = 0.0;
            sq_vec[0] = -sq_vec[0];
        }
    }
    if mob.vz.abs() > 1e-6 {
        let cand_z = mob.z + mob.vz;
        let (hit_z, _) = aabb_collides_world(
            world,
            mob.dimension,
            mob.x - SQUID_HALF_W,
            mob.x + SQUID_HALF_W,
            mob.y,
            mob.y + SQUID_H,
            cand_z - SQUID_HALF_W,
            cand_z + SQUID_HALF_W,
        );
        if !hit_z && squid_center_in_water(world, mob.dimension, mob.x, mob.y, cand_z) {
            mob.z = cand_z;
        } else {
            mob.vz = 0.0;
            sq_vec[2] = -sq_vec[2];
        }
    }
    if mob.vy.abs() > 1e-6 {
        let cand_y = (mob.y + mob.vy).clamp(1.0, 250.0);
        let (hit_y, _) = aabb_collides_world(
            world,
            mob.dimension,
            mob.x - SQUID_HALF_W,
            mob.x + SQUID_HALF_W,
            cand_y,
            cand_y + SQUID_H,
            mob.z - SQUID_HALF_W,
            mob.z + SQUID_HALF_W,
        );
        if hit_y {
            mob.vy = 0.0;
        } else {
            let col_x = mob.x.floor() as i32;
            let col_z = mob.z.floor() as i32;
            let top_by = (cand_y + SQUID_H).floor() as i32;
            let top_is_water = matches!(
                world.get_block_in_dim(mob.dimension, BlockPos::new(col_x, top_by, col_z)) >> 4,
                8 | 9
            );
            if !top_is_water {
                // Keep the full `0.95`-tall squid submerged beneath the `0.875` water surface
                // (never poke into air above water!) and steer downward into deeper water.
                let water_surface_by = top_by - 1;
                let below_is_water = water_surface_by > 1
                    && matches!(
                        world.get_block_in_dim(mob.dimension, BlockPos::new(col_x, water_surface_by - 1, col_z),) >> 4,
                        8 | 9
                    );
                let max_submerged_y = if below_is_water {
                    f64::from(water_surface_by) + 0.85 - SQUID_H
                } else {
                    f64::from(water_surface_by)
                };
                if cand_y > max_submerged_y {
                    if mob.y > max_submerged_y {
                        // Already poking out (e.g. spawned at top water layer): gently sink back under!
                        let dive_y = (mob.y - 0.08).max(max_submerged_y);
                        let (hit_dive, _) = aabb_collides_world(
                            world,
                            mob.dimension,
                            mob.x - SQUID_HALF_W,
                            mob.x + SQUID_HALF_W,
                            dive_y,
                            dive_y + SQUID_H,
                            mob.z - SQUID_HALF_W,
                            mob.z + SQUID_HALF_W,
                        );
                        if !hit_dive {
                            mob.y = dive_y;
                        }
                    } else {
                        mob.y = max_submerged_y;
                    }
                    mob.vy = -0.05;
                    sq_vec[1] = -(sq_vec[1].abs().max(0.08));
                } else {
                    mob.y = cand_y;
                }
            } else {
                mob.y = cand_y;
            }
        }
    } else {
        // Even when vertical velocity is ~0, if squid top is poking out above a deep water column, dive!
        let col_x = mob.x.floor() as i32;
        let col_z = mob.z.floor() as i32;
        let top_by = (mob.y + SQUID_H).floor() as i32;
        if !matches!(
            world.get_block_in_dim(mob.dimension, BlockPos::new(col_x, top_by, col_z)) >> 4,
            8 | 9
        ) {
            let water_surface_by = top_by - 1;
            if water_surface_by > 1
                && matches!(
                    world.get_block_in_dim(mob.dimension, BlockPos::new(col_x, water_surface_by - 1, col_z),) >> 4,
                    8 | 9
                )
            {
                sq_vec[1] = -(sq_vec[1].abs().max(0.08));
            }
        }
    }
}

/// Squid swimming bypasses the land AI after the common breathing update.
pub(super) fn tick_squid(world: &mut ServerWorld, players: &mut Players, mob: &mut ServerMob, player_within_32: bool) {
    let in_water = environment::aquatic_body_in_water(world, mob, SQUID_H as f32);
    let (mut sq_rot, mut sq_rot_vel, mut sq_speed, mut sq_vec, sq_idle) = {
        let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
        if !mob_extra.squid_initialized {
            mob_extra.squid_initialized = true;
            mob_extra.squid_rot_vel = 1.0 / (world.rng.next_float() + 1.0) * 0.2;
        }
        mob_extra.squid_age_idle = if player_within_32 {
            0
        } else {
            mob_extra.squid_age_idle.saturating_add(1)
        };
        (
            mob_extra.squid_rotation,
            mob_extra.squid_rot_vel,
            mob_extra.squid_motion_speed,
            mob_extra.squid_motion_vec,
            mob_extra.squid_age_idle,
        )
    };

    // `EntitySquid.AIMoveRandom` (`EntitySquid.java:187-198`)
    if sq_idle > 100 {
        sq_vec = [0.0, 0.0, 0.0];
    } else if world.rng.next_int(50) == 0 || !in_water || (sq_vec[0] == 0.0 && sq_vec[1] == 0.0 && sq_vec[2] == 0.0) {
        let angle = world.rng.next_float() * std::f32::consts::TAU;
        sq_vec = [
            angle.cos() * 0.2,
            -0.1 + world.rng.next_float() * 0.2,
            angle.sin() * 0.2,
        ];
    }

    // Tentacle cycle & `S19(19)` client phase reset (`EntitySquid.java:99-111`)
    sq_rot += sq_rot_vel;
    if sq_rot > std::f32::consts::TAU {
        sq_rot -= std::f32::consts::TAU;
        if world.rng.next_int(10) == 0 {
            sq_rot_vel = 1.0 / (world.rng.next_float() + 1.0) * 0.2;
        }
        broadcast_dim(players, mob.dimension, &pkt_entity_status(mob.entity_id, 19));
    }

    if in_water {
        mob.on_ground = false;
        if sq_rot < std::f32::consts::PI {
            if sq_rot / std::f32::consts::PI > 0.75 {
                sq_speed = 1.0;
            }
        } else {
            sq_speed *= 0.9;
        }
        mob.vx = f64::from(sq_vec[0] * sq_speed);
        mob.vy = f64::from(sq_vec[1] * sq_speed);
        mob.vz = f64::from(sq_vec[2] * sq_speed);

        swim_squid(world, mob, &mut sq_vec);

        // Smooth yaw interpolation toward `-atan2(vx, vz)` (`EntitySquid.java:136-138`)
        if mob.vx * mob.vx + mob.vz * mob.vz > 1e-8 {
            let target_yaw = (-mob.vx).atan2(mob.vz).to_degrees() as f32;
            mob.yaw = wrap_deg_180(mob.yaw + wrap_deg_180(target_yaw - mob.yaw) * 0.1);
        }
        mob.head_yaw = mob.yaw;
        mob.pitch = 0.0;
    } else {
        // Out of water (`EntitySquid.java:143-148`).
        mob.vx = 0.0;
        mob.vz = 0.0;
        mob.vy = (mob.vy - 0.08) * 0.9800000190734863;
        let ny = mob.y + mob.vy;
        if mob.vy <= 0.0 {
            let (hit_down, _) = aabb_collides_world(
                world,
                mob.dimension,
                mob.x - SQUID_HALF_W,
                mob.x + SQUID_HALF_W,
                ny,
                ny + 0.25,
                mob.z - SQUID_HALF_W,
                mob.z + SQUID_HALF_W,
            );
            if hit_down {
                let land_y = f64::from(ny.floor() as i32 + 1);
                // Only snap down onto ground below the squid (never teleport UP onto an adjacent ledge!).
                if land_y <= mob.y + 0.15 {
                    mob.y = land_y;
                }
                mob.vy = 0.0;
                mob.on_ground = true;
            } else {
                mob.y = ny;
                mob.on_ground = false;
            }
        } else {
            let (hit_up, _) = aabb_collides_world(
                world,
                mob.dimension,
                mob.x - SQUID_HALF_W,
                mob.x + SQUID_HALF_W,
                ny + SQUID_H - 0.1,
                ny + SQUID_H,
                mob.z - SQUID_HALF_W,
                mob.z + SQUID_HALF_W,
            );
            if hit_up {
                mob.vy = 0.0;
            } else {
                mob.y = ny;
            }
            mob.on_ground = false;
        }
    }

    {
        let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
        mob_extra.squid_rotation = sq_rot;
        mob_extra.squid_rot_vel = sq_rot_vel;
        mob_extra.squid_motion_speed = sq_speed;
        mob_extra.squid_motion_vec = sq_vec;
    }
    sync_mob_entity_tracker(mob, players, false);
}
