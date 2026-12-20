use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_physics::Aabb;
use valkyria_world::block_shapes::BlockStateLookup;
use valkyria_entities::mob_ai::{
    MOB_ID_CHICKEN, MOB_ID_ENDERMAN, MOB_ID_SPIDER, VANILLA_DRAG_Y, VANILLA_GRAVITY,
    VANILLA_JUMP_VELOCITY,
};

use crate::*;
// ============================================================================
// 6. Exact Vanilla 1.8.9 AABB Entity Physics & Block Slipperiness
// ============================================================================

/// Exact vanilla 1.8.9 `PathNavigateGround.isDirectPathBetweenPoints`:
/// checks whether a mob of `(mob_width, mob_height)` can walk in a dead-straight line from
/// `(from_x, from_y, from_z)` to `(to_x, to_y, to_z)` without hitting walls, cutting corners
/// into obstacles, or stepping off a ledge / into hazards.
///
/// Used by `PathNavigate.pathFollow()` to string-pull 4-connected A* staircases into smooth
/// straight diagonal paths (eliminating 90-degree left/right zigzagging!).
#[allow(clippy::too_many_arguments)]
pub(crate) fn is_direct_path_between_points(
    world: &mut ServerWorld,
    dimension: i32,
    from_x: f64,
    from_y: f64,
    from_z: f64,
    to_x: f64,
    to_y: f64,
    to_z: f64,
    mob_width: f64,
    mob_height: f64,
    in_water: bool,
) -> bool {
    let y = from_y.floor() as i32;
    let dx = to_x - from_x;
    let dz = to_z - from_z;
    let squared = dx * dx + dz * dz;
    if to_y.floor() as i32 != y || squared < 1.0e-8 {
        return false;
    }
    let inv = squared.sqrt().recip();
    let ux = dx * inv;
    let uz = dz * inv;
    let width = mob_width.ceil() as i32;
    let height = mob_height as i32 + 1;
    // Ignore cells behind the start point. The first safety test uses one
    // extra cell on each side before traversing the actual footprint.
    let mut safe = |cx: i32, cz: i32, size: i32| {
        let start_x = cx - size / 2;
        let start_z = cz - size / 2;
        for bx in start_x..start_x + size {
            for bz in start_z..start_z + size {
                if (f64::from(bx) + 0.5 - from_x) * ux + (f64::from(bz) + 0.5 - from_z) * uz < 0.0 {
                    continue;
                }
                let below = world.get_block_in_dim(dimension, BlockPos::new(bx, y - 1, bz)) >> 4;
                if matches!(below, 0 | 10 | 11) || (!in_water && matches!(below, 8 | 9)) {
                    return false;
                }
                for by in y..y + height {
                    if !is_mob_block_passable(world, dimension, BlockPos::new(bx, by, bz), false) {
                        return false;
                    }
                }
            }
        }
        true
    };
    let (mut x, mut z) = (from_x.floor() as i32, from_z.floor() as i32);
    if !safe(x, z, width + 2) {
        return false;
    }
    let (end_x, end_z) = (to_x.floor() as i32, to_z.floor() as i32);
    let step_x = if ux < 0.0 { -1 } else { 1 };
    let step_z = if uz < 0.0 { -1 } else { 1 };
    let axis = |v: f64, start: f64| {
        if v == 0.0 {
            f64::INFINITY
        } else {
            (start.floor() - start + if v >= 0.0 { 1.0 } else { 0.0 }) / v
        }
    };
    let mut next_x = axis(ux, from_x);
    let mut next_z = axis(uz, from_z);
    while (end_x - x) * step_x > 0 || (end_z - z) * step_z > 0 {
        if next_x < next_z {
            x += step_x;
            next_x += ux.abs().recip();
        } else {
            z += step_z;
            next_z += uz.abs().recip();
        }
        if !safe(x, z, width) {
            return false;
        }
    }
    true
}

/// Exact vanilla 1.8.9 `Block.slipperiness` (`0.98` Ice/Packed Ice, `0.8` Slime Block, `0.6` default).
#[inline]
pub(crate) fn vanilla_block_slipperiness(block_id: u16) -> f64 {
    match block_id {
        79 | 174 => 0.98, // Ice, Packed Ice
        165 => 0.8,       // Slime Block
        _ => 0.6,
    }
}

/// Collision result of a single full-AABB `Entity.moveEntity` step.
pub(crate) struct MobMoveResult {
    pub(crate) collided_x: bool,
    pub(crate) collided_z: bool,
    pub(crate) blocked_wooden_door: Option<BlockPos>,
    pub(crate) shoreline_hop: bool,
    pub(crate) climbable_ledge: bool,
    pub(crate) landed_fall_distance: f32,
    pub(crate) landed_on_slime: bool,
}

/// Visit the local collision boxes intersecting an entity's swept volume.
/// A tall fence can project from the block immediately under the query.
/// Common full blocks avoid a scratch allocation in the usual floor test.
fn visit_entity_obstacles(
    world: &mut ServerWorld,
    dimension: i32,
    query: Aabb,
    mut visit: impl FnMut(&Aabb, Option<BlockPos>) -> bool,
) {
    let view = server_block_lookup(world, dimension);
    let mut partial = Vec::new();
    let low = query.min_y.floor() as i32;
    for x in query.min_x.floor() as i32..query.max_x.ceil() as i32 {
        for z in query.min_z.floor() as i32..query.max_z.ceil() as i32 {
            for y in low.saturating_sub(1).max(0)..(query.max_y.ceil() as i32).min(256) {
                let state = view.lookup_block_state(x, y, z);
                let id = state >> 4;
                if id == 0 || (y < low && !matches!(id, 85 | 107 | 113 | 139 | 183..=192)) {
                    continue;
                }
                if matches!(id, 1..=5 | 7 | 12 | 13 | 20 | 35) {
                    let cube = Aabb::unit_block(x, y, z);
                    if cube.intersects(&query) && visit(&cube, None) {
                        return;
                    }
                    continue;
                }
                let door = if matches!(id, 64 | 193..=197) {
                    let by = y - i32::from(state & 8 != 0);
                    (view.lookup_block_state(x, by, z) & 4 == 0).then_some(BlockPos::new(x, by, z))
                } else {
                    None
                };
                partial.clear();
                valkyria_world::physics_bridge::push_block_collision_aabbs(
                    &view, x, y, z, state, query, &mut partial,
                );
                for bounds in &partial {
                    if visit(bounds, door) {
                        return;
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn aabb_collides_world(
    world: &mut ServerWorld,
    dimension: i32,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
    min_z: f64,
    max_z: f64,
) -> (bool, Option<BlockPos>) {
    let query = Aabb::new(min_x, min_y, min_z, max_x, max_y, max_z);
    let mut result = (false, None);
    visit_entity_obstacles(world, dimension, query, |_, door| {
        result = (true, door);
        true
    });
    result
}

fn mob_axis_offset(
    world: &mut ServerWorld,
    mob: &ServerMob,
    half_width: f64,
    height: f64,
    axis: usize,
    distance: f64,
) -> (f64, Option<BlockPos>) {
    if distance == 0.0 {
        return (0.0, None);
    }
    let body = Aabb::new(
        mob.x - half_width, mob.y, mob.z - half_width,
        mob.x + half_width, mob.y + height, mob.z + half_width,
    );
    entity_axis_offset(world, mob.dimension, body, axis, distance)
}

/// Clip a displacement against full and partial block shapes in one dimension.
pub(crate) fn entity_axis_offset(
    world: &mut ServerWorld,
    dimension: i32,
    body: Aabb,
    axis: usize,
    distance: f64,
) -> (f64, Option<BlockPos>) {
    if distance == 0.0 {
        return (0.0, None);
    }
    let mut delta = [0.0; 3];
    delta[axis] = distance;
    let query = body.add_coord(delta[0], delta[1], delta[2]);
    let mut allowed = distance;
    let mut blocked_door = None;
    visit_entity_obstacles(world, dimension, query, |block, door| {
        let clipped = match axis {
            0 => block.calculate_x_offset(&body, allowed),
            1 => block.calculate_y_offset(&body, allowed),
            _ => block.calculate_z_offset(&body, allowed),
        };
        if clipped != allowed {
            allowed = clipped;
            blocked_door = door;
        }
        allowed == 0.0
    });
    (allowed, blocked_door)
}

/// Exact vanilla 1.8.9 `EntityLivingBase.moveEntityWithHeading` + full 3D AABB `Entity.moveEntity`!
///
/// - Applies block slipperiness (`Ice = 0.98`, `Slime = 0.8`, default `0.6`), `f4 = slip * 0.91`,
///   `f5 = 0.16277136 / f4^3`, air drag `0.91`, Soul Sand (`88`) `0.4x`, Cobweb (`30`) `0.25x/0.05x`.
/// - Resolves full AABB `[x - half_w, x + half_w] x [y, y + height] x [z - half_w, z + half_w]`
///   along X, Z, and Y with 0.6-block `stepHeight` + 1-block climbable ledge detection.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_mob_vanilla_physics(
    mob: &mut ServerMob,
    mob_width: f64,
    mob_height: f64,
    move_forward: f64,
    move_strafe: f64,
    ai_move_speed: f64,
    wants_jump: bool,
    is_flying_mob: bool,
    can_open_doors: bool,
    is_hard_zombie_chasing: bool,
    cur_in_water: bool,
    body_in_water: bool,
    cur_in_lava: bool,
    body_in_lava: bool,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    opened_door: &mut Option<(BlockPos, u8)>,
) -> MobMoveResult {
    let half_w = f64::from(mob_width as f32 * 0.5);
    let mob_height = f64::from(mob_height as f32);

    // Compute Mob Depth Strider (`equipment[1]`, `EntityLivingBase.java:1176-1194`) and Jump Boost (8) bonus!
    let (depth_strider_f, jump_boost_bonus) = world
        .mob_extra
        .get(&mob.entity_id)
        .map(|ex| {
            let mut ds = ex.equipment[1]
                .as_ref()
                .map(|b| {
                    f64::from(
                        valkyria_nbt::combat_and_enchants::applied_enchantment_level(
                            b,
                            valkyria_nbt::combat_and_enchants::EnchantmentId::DepthStrider,
                        )
                        .clamp(0, 3),
                    )
                })
                .unwrap_or(0.0);
            if !mob.on_ground {
                ds *= 0.5;
            }
            let jb = ex
                .effects
                .get(&8)
                .map(|ef| 0.1 * f64::from(ef.amplifier.saturating_add(1)))
                .unwrap_or(0.0);
            (ds, jb)
        })
        .unwrap_or((0.0, 0.0));
    let (water_drag_xz, water_accel) = if depth_strider_f > 0.0 && mob.mob_type != 68 {
        let f3 = 0.8 + (0.54600006 - 0.8) * depth_strider_f / 3.0;
        let f4 = 0.02 + (ai_move_speed - 0.02) * depth_strider_f / 3.0;
        (f3, f4)
    } else if mob.mob_type == 68 {
        (0.8999999761581421, 0.1)
    } else {
        (0.8, 0.02)
    };

    // EntityLivingBase samples slipperiness before moving, including on
    // the tick a mob leaves a ledge or lands. moveFlying uses Java floats
    // for the shrunken input, normalized acceleration and yaw table.
    let mut slide = 0.91_f32;
    if mob.on_ground && !cur_in_water && !cur_in_lava && !is_flying_mob {
        let below = BlockPos::new(
            mob.x.floor() as i32, mob.y.floor() as i32 - 1, mob.z.floor() as i32,
        );
        let block = world.get_block_in_dim(mob.dimension, below) >> 4;
        slide *= vanilla_block_slipperiness(block) as f32;
    }
    let strafe = move_strafe as f32 * 0.98;
    let forward = move_forward as f32 * 0.98;
    let magnitude = strafe * strafe + forward * forward;
    if magnitude >= 1.0e-4 {
        let acceleration = if is_flying_mob {
            (ai_move_speed * 0.35) as f32
        } else if cur_in_lava {
            0.02
        } else if cur_in_water {
            world.mob_extra.entry(mob.entity_id).or_default().fall_distance = 0.0;
            water_accel as f32
        } else if mob.on_ground {
            ai_move_speed as f32 * (0.16277136_f32 / (slide * slide * slide))
        } else {
            0.02
        };
        let norm = acceleration / magnitude.sqrt().max(1.0);
        let strafe = strafe * norm;
        let forward = forward * norm;
        let angle = mob.yaw * std::f32::consts::PI / 180.0;
        let sin = valkyria_core::jmath::sin(angle);
        let cos = valkyria_core::jmath::cos(angle);
        mob.vx += f64::from(strafe * cos - forward * sin);
        mob.vz += f64::from(forward * cos + strafe * sin);
    }

    // 2. Cobweb (30) & Soul Sand (88) slowdowns (`Entity.setInWeb` / `BlockSoulSand.onEntityCollidedWithBlock`)
    let feet_pos = BlockPos::new(mob.x.floor() as i32, mob.y.floor() as i32, mob.z.floor() as i32);
    let feet_block_id = world.get_block_in_dim(mob.dimension, feet_pos) >> 4;
    let is_spider = matches!(mob.mob_type, MOB_ID_SPIDER | 59);
    if feet_block_id == 30 && !is_spider {
        mob.vx *= 0.25;
        mob.vy *= 0.05;
        mob.vz *= 0.25;
    }
    if mob.on_ground {
        let under_pos = BlockPos::new(
            mob.x.floor() as i32,
            (mob.y - 0.05).floor() as i32,
            mob.z.floor() as i32,
        );
        if (world.get_block_in_dim(mob.dimension, under_pos) >> 4) == 88 {
            mob.vx *= 0.4;
            mob.vz *= 0.4;
        }
    }

    // 3. Jump execution (`EntityLivingBase.jump`: + `0.1 * (amp + 1)` from Jump Boost 8!) before AABB horizontal move
    if wants_jump && mob.on_ground && !cur_in_water && !cur_in_lava && !is_flying_mob {
        mob.vy = if mob.mob_type == 101 && mob.vy > 0.0 {
            // Preserve Rabbit `EnumMoveType` hop impulse (`0.2` / `0.4` / `0.45` / `0.5` / `0.7`)
            mob.vy + jump_boost_bonus
        } else if mob.mob_type == 62 {
            // Exact vanilla `EntityMagmaCube.java:91`: `0.42F + size * 0.1F`
            let sz = world
                .mob_extra
                .get(&mob.entity_id)
                .map(|e| e.slime_size.max(1))
                .unwrap_or(1);
            0.42 + 0.1 * f64::from(sz) + jump_boost_bonus
        } else {
            VANILLA_JUMP_VELOCITY + jump_boost_bonus
        };
        mob.on_ground = false;
    }

    // 4. Full 3D AABB X-axis sweep
    let mut collided_x = false;
    let mut collided_z = false;
    let mut blocked_wooden_door: Option<BlockPos> = None;
    let mut shoreline_hop = false;
    let mut climbable_ledge = false;

    if mob.vx.abs() > 1e-6 {
        let cand_x = mob.x + mob.vx;
        let (allowed, door) = mob_axis_offset(world, mob, half_w, mob_height, 0, mob.vx);
        if let Some(dpos) = door {
            if can_open_doors {
                let lst = world.get_block_in_dim(mob.dimension, dpos);
                let open_st = lst | 4;
                world.set_block_in_dim(mob.dimension, dpos, open_st);
                broadcast_dim(players, mob.dimension, &pkt_block_change(dpos, open_st));
                broadcast_effect_near(players, mob.dimension, 1003, dpos, 0);
                *opened_door = Some((dpos, 20));
            } else if is_hard_zombie_chasing {
                blocked_wooden_door = Some(dpos);
            }
        }
        mob.x += allowed;
        if allowed != mob.vx {
            // Check 1-block ledge clearance (ridden Horse has `stepHeight = 1.0`, `EntityHorse.java:985`)
            let (step_hit, _) = aabb_collides_world(
                world,
                mob.dimension,
                cand_x - half_w,
                cand_x + half_w,
                mob.y + 1.0,
                mob.y + 1.0 + mob_height,
                mob.z - half_w,
                mob.z + half_w,
            );
            if !step_hit {
                if cur_in_water || cur_in_lava {
                    shoreline_hop = true;
                } else if ((mob.mob_type == 100 && mob.rider_conn_id.is_some())
                    || mob.mob_type == MOB_ID_ENDERMAN)
                    && mob.on_ground
                {
                    let (half_hit, _) = aabb_collides_world(
                        world,
                        mob.dimension,
                        cand_x - half_w,
                        cand_x + half_w,
                        mob.y + 0.5,
                        mob.y + 0.5 + mob_height,
                        mob.z - half_w,
                        mob.z + half_w,
                    );
                    mob.y += if !half_hit { 0.5 } else { 1.0 };
                    mob.x = cand_x;
                } else if mob.on_ground {
                    climbable_ledge = true;
                    mob.vy = VANILLA_JUMP_VELOCITY + jump_boost_bonus;
                    mob.on_ground = false;
                } else if mob.vy > -0.15 && mob.y >= mob.y.floor() + 0.92 {
                    mob.x = cand_x;
                    mob.y = mob.y.max(mob.y.floor() + 1.0);
                } else {
                    collided_x = true;
                    mob.vx = 0.0;
                }
            } else {
                collided_x = true;
                mob.vx = 0.0;
            }
        }
    }

    // 5. Full 3D AABB Z-axis sweep (independent of X for smooth wall sliding)
    if mob.vz.abs() > 1e-6 {
        let cand_z = mob.z + mob.vz;
        let (allowed, door) = mob_axis_offset(world, mob, half_w, mob_height, 2, mob.vz);
        if let Some(dpos) = door {
            if can_open_doors {
                let lst = world.get_block_in_dim(mob.dimension, dpos);
                let open_st = lst | 4;
                world.set_block_in_dim(mob.dimension, dpos, open_st);
                broadcast_dim(players, mob.dimension, &pkt_block_change(dpos, open_st));
                broadcast_effect_near(players, mob.dimension, 1003, dpos, 0);
                *opened_door = Some((dpos, 20));
            } else if is_hard_zombie_chasing && blocked_wooden_door.is_none() {
                blocked_wooden_door = Some(dpos);
            }
        }
        mob.z += allowed;
        if allowed != mob.vz {
            let (step_hit, _) = aabb_collides_world(
                world,
                mob.dimension,
                mob.x - half_w,
                mob.x + half_w,
                mob.y + 1.0,
                mob.y + 1.0 + mob_height,
                cand_z - half_w,
                cand_z + half_w,
            );
            if !step_hit {
                if cur_in_water || cur_in_lava {
                    shoreline_hop = true;
                } else if ((mob.mob_type == 100 && mob.rider_conn_id.is_some())
                    || mob.mob_type == MOB_ID_ENDERMAN)
                    && mob.on_ground
                {
                    let (half_hit, _) = aabb_collides_world(
                        world,
                        mob.dimension,
                        mob.x - half_w,
                        mob.x + half_w,
                        mob.y + 0.5,
                        mob.y + 0.5 + mob_height,
                        cand_z - half_w,
                        cand_z + half_w,
                    );
                    mob.y += if !half_hit { 0.5 } else { 1.0 };
                    mob.z = cand_z;
                } else if mob.on_ground {
                    climbable_ledge = true;
                    mob.vy = VANILLA_JUMP_VELOCITY + jump_boost_bonus;
                    mob.on_ground = false;
                } else if mob.vy > -0.15 && mob.y >= mob.y.floor() + 0.92 {
                    mob.z = cand_z;
                    mob.y = mob.y.max(mob.y.floor() + 1.0);
                } else {
                    collided_z = true;
                    mob.vz = 0.0;
                }
            } else {
                collided_z = true;
                mob.vz = 0.0;
            }
        }
    }

    // 6. Full 3D AABB Y-axis integration, fluid buoyancy, gravity, fall-distance tracking & vanilla ground/air friction!
    let prev_y_for_fall = mob.y;
    let mut landed_fall_distance = 0.0f32;
    let mut landed_on_slime = false;
    if is_flying_mob {
        world.mob_extra.entry(mob.entity_id).or_default().fall_distance = 0.0;
        if mob.mob_type == 65 {
            if mob.vy.abs() > 1e-6 {
                let ny = (mob.y + mob.vy).clamp(2.0, 240.0);
                let (hit_y, _) = aabb_collides_world(
                    world,
                    mob.dimension,
                    mob.x - half_w,
                    mob.x + half_w,
                    ny,
                    ny + mob_height,
                    mob.z - half_w,
                    mob.z + half_w,
                );
                if hit_y {
                    mob.vy = 0.0;
                } else {
                    mob.y = ny;
                }
            }
            // Exact vanilla `EntityBat.java:92`: `motionY *= 0.6F` + airborne `0.91` horizontal drag
            mob.vy *= 0.6000000238418579;
            mob.vx *= 0.91;
            mob.vz *= 0.91;
        } else {
            // Ghast (56) and Wither (64) also collide on Y axis with solid blocks!
            let ny = (mob.y + mob.vy).clamp(4.0, 240.0);
            let (hit_y, _) = aabb_collides_world(
                world,
                mob.dimension,
                mob.x - half_w,
                mob.x + half_w,
                ny,
                ny + mob_height,
                mob.z - half_w,
                mob.z + half_w,
            );
            if hit_y {
                mob.vy = 0.0;
            } else {
                mob.y = ny;
            }
            // Exact vanilla `EntityWither.java:108`: `motionY *= 0.6F`, airborne XZ drag `0.91` (vs Ghast `0.85`).
            if mob.mob_type == 64 {
                mob.vy *= 0.6000000238418579;
                mob.vx *= 0.91;
                mob.vz *= 0.91;
            } else {
                mob.vy *= 0.85;
                mob.vx *= 0.85;
                mob.vz *= 0.85;
            }
        }
        mob.on_ground = false;
    } else if cur_in_water {
        world.mob_extra.entry(mob.entity_id).or_default().fall_distance = 0.0;
        let mut landed_in_water = false;
        if mob.mob_type == 68 {
            // Exact vanilla `EntityGuardian.java:430-438`: moveEntity + `0.9` water drag on X/Y/Z
            let ny = (mob.y + mob.vy).clamp(1.0, 250.0);
            let (hit_y, _) = aabb_collides_world(
                world,
                mob.dimension,
                mob.x - half_w,
                mob.x + half_w,
                ny,
                ny + mob_height,
                mob.z - half_w,
                mob.z + half_w,
            );
            if hit_y {
                mob.vy = 0.0;
            } else {
                let npos = BlockPos::new(mob.x.floor() as i32, ny.floor() as i32, mob.z.floor() as i32);
                if mob.vy <= 0.0 || matches!(world.get_block_in_dim(mob.dimension, npos) >> 4, 8 | 9) {
                    mob.y = ny;
                } else {
                    mob.vy = 0.0;
                }
            }
            mob.vx *= 0.8999999761581421;
            mob.vy *= 0.8999999761581421;
            mob.vz *= 0.8999999761581421;
        } else {
            // Exact vanilla `EntityLivingBase.java:1405-1407, 1071-1073`:
            // ONLY apply upward swim thrust when `wants_jump` (`EntityAISwimming` / `AISlimeFloat`) is true!
            if wants_jump && body_in_water {
                mob.vy += 0.03999999910593033;
            }
            let next_y = (mob.y + mob.vy).clamp(1.0, 250.0);
            let (hit_y, _) = aabb_collides_world(
                world,
                mob.dimension,
                mob.x - half_w,
                mob.x + half_w,
                next_y,
                next_y + mob_height,
                mob.z - half_w,
                mob.z + half_w,
            );
            if hit_y {
                if mob.vy <= 0.0 {
                    mob.y = (next_y.floor() + 1.0).min(mob.y);
                    landed_in_water = true;
                }
                mob.vy = 0.0;
            } else {
                mob.y = next_y;
            }
            mob.vx *= water_drag_xz;
            mob.vz *= water_drag_xz;
            mob.vy *= 0.800000011920929;
            mob.vy -= 0.02;
            if shoreline_hop {
                mob.vy = 0.30000001192092896;
            }
        }
        mob.on_ground = landed_in_water;
    } else if cur_in_lava {
        if wants_jump && body_in_lava {
            if mob.mob_type == 62 {
                // Exact vanilla `EntityMagmaCube.handleJumpLava` (`EntityMagmaCube.java:96-99`)
                let sz = world
                    .mob_extra
                    .get(&mob.entity_id)
                    .map(|e| e.slime_size.max(1))
                    .unwrap_or(1);
                mob.vy = 0.22 + 0.05 * f64::from(sz);
            } else {
                mob.vy += 0.03999999910593033;
            }
        }
        let next_y = (mob.y + mob.vy).clamp(1.0, 250.0);
        let (hit_y, _) = aabb_collides_world(
            world,
            mob.dimension,
            mob.x - half_w,
            mob.x + half_w,
            next_y,
            next_y + mob_height,
            mob.z - half_w,
            mob.z + half_w,
        );
        if hit_y {
            if mob.vy <= 0.0 {
                mob.y = (next_y.floor() + 1.0).min(mob.y);
            }
            mob.vy = 0.0;
        } else {
            mob.y = next_y;
        }
        mob.vx *= 0.5;
        mob.vz *= 0.5;
        mob.vy *= 0.5;
        mob.vy -= 0.02;
        if shoreline_hop {
            mob.vy = 0.30000001192092896;
        }
        mob.on_ground = false;
    } else {
        // Exact vanilla order: integrate Y -> resolve vertical AABB -> apply gravity -> apply slipperiness friction!
        let (allowed, _) = mob_axis_offset(world, mob, half_w, mob_height, 1, mob.vy);
        let next_y = mob.y + allowed;
        if mob.vy <= 0.0 {
            if allowed != mob.vy {
                let floor_y = (next_y - 0.2).floor() as i32;
                let landed_block_id = world.get_block_in_dim(
                    mob.dimension,
                    BlockPos::new(mob.x.floor() as i32, floor_y, mob.z.floor() as i32),
                ) >> 4;
                landed_on_slime = landed_block_id == 165;
                mob.y = next_y;
                mob.vy = 0.0;
                mob.on_ground = true;
                let extra = world.mob_extra.entry(mob.entity_id).or_default();
                if prev_y_for_fall > mob.y {
                    extra.fall_distance += (prev_y_for_fall - mob.y) as f32;
                }
                if feet_block_id == 30 || feet_block_id == 65 || feet_block_id == 106 || cur_in_lava {
                    extra.fall_distance = 0.0;
                }
                if extra.fall_distance > 0.0 {
                    landed_fall_distance = extra.fall_distance;
                    extra.fall_distance = 0.0;
                }
            } else {
                mob.y = next_y;
                mob.on_ground = false;
                let extra = world.mob_extra.entry(mob.entity_id).or_default();
                if feet_block_id == 30 || feet_block_id == 65 || feet_block_id == 106 || cur_in_lava {
                    extra.fall_distance = 0.0;
                } else if prev_y_for_fall > mob.y {
                    extra.fall_distance += (prev_y_for_fall - mob.y) as f32;
                }
            }
        } else {
            mob.y = next_y;
            if allowed != mob.vy {
                mob.vy = 0.0;
            }
            mob.on_ground = false;
        }

        // A grounded mob also keeps the downward probe velocity for the
        // next move. A horizontal-only move never collides vertically.
        mob.vy = ((mob.vy - VANILLA_GRAVITY) * VANILLA_DRAG_Y).max(-2.0);
        if !mob.on_ground && matches!(mob.mob_type, MOB_ID_CHICKEN | 61) && mob.vy < 0.0 {
            mob.vy *= 0.6;
        }
        mob.vx *= f64::from(slide);
        mob.vz *= f64::from(slide);
        if mob.vx.abs() < 0.005 {
            mob.vx = 0.0;
        }
        if mob.vz.abs() < 0.005 {
            mob.vz = 0.0;
        }
    }

    MobMoveResult {
        collided_x,
        collided_z,
        blocked_wooden_door,
        shoreline_hop,
        climbable_ledge,
        landed_fall_distance,
        landed_on_slime,
    }
}
