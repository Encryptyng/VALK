use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_nbt::combat_and_enchants::{
    DamageSourceKind, EnchantmentId, applied_enchantment_level,
    compute_punch_impulse_vanilla_arrow,
};
use valkyria_nbt::ItemStack;
use valkyria_physics::entity_physics::ITEM_DEFAULT_PICKUP_DELAY;
use valkyria_physics::vehicles::floor_double;

use super::projectile_impacts::{
    compute_arrow_hit_damage, is_projectile_blocking_at, player_held_looting,
    projectile_friendly_fire_blocked, trigger_egg_impact,
    trigger_ender_pearl_impact, trigger_exp_bottle_impact, trigger_snowball_impact,
    wither_skull_effect_duration,
};
use crate::*;

enum ProjectileTarget {
    Player(u64),
    Mob(Option<usize>),
    Other,
    Fireball,
}

struct ProjectileContact {
    target: ProjectileTarget,
    entity_id: i32,
    position: [f64; 3],
    distance_sq: f64,
}

/// Trace the current tick up to the nearest solid hit. The entity filter must
/// run after choosing the closest intercept for creative and friendly arrows.
fn trace_projectile_entities(
    world: &ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    proj: &ActiveProjectile,
    end: [f64; 3],
    large_fireballs: &[(i32, i32, f64, f64, f64)],
) -> Option<ProjectileContact> {
    use valkyria_entities::raycast::ray_aabb_intersect;
    use valkyria_physics::Aabb;
    let start = [proj.x, proj.y, proj.z];
    let mut best: Option<ProjectileContact> = None;
    let mut consider = |target, entity_id, position: [f64; 3]| {
        let distance_sq =
            (position[0] - proj.x).powi(2) + (position[1] - proj.y).powi(2) + (position[2] - proj.z).powi(2);
        if best.as_ref().is_none_or(|old| {
            distance_sq < old.distance_sq || (distance_sq == old.distance_sq && entity_id < old.entity_id)
        }) {
            best = Some(ProjectileContact {
                target,
                entity_id,
                position,
                distance_sq,
            });
        }
    };
    for mob in &world.mobs {
        if let Some(dragon) = mob.dragon.as_ref()
            && mob.dimension == proj.dimension
            && mob.dragon_death_ticks == 0
            && let Some((part, _, position)) = dragon.trace(start, end, true)
        {
            consider(ProjectileTarget::Mob(Some(part)), mob.entity_id, position);
        }
    }
    let r = f64::from(0.3f32);
    let sweep = Aabb::new(start[0], start[1], start[2], end[0], end[1], end[2]);
    let mut test = |target, entity_id, bounds: Aabb| {
        let b = bounds.expand(r, r, r);
        if b.max_x < sweep.min_x || b.min_x > sweep.max_x
            || b.max_y < sweep.min_y || b.min_y > sweep.max_y
            || b.max_z < sweep.min_z || b.min_z > sweep.max_z
        {
            return;
        }
        if let Some(position) = ray_aabb_intersect(start, end, &b.into()) {
            consider(target, entity_id, position);
        }
    };
    let grace = if matches!(proj.kind, ProjectileKind::Fireball | ProjectileKind::WitherSkull) { 25 } else { 5 };
    for p in players.values() {
        if p.is_dead || p.gamemode == 3 || p.dimension != proj.dimension
            || (proj.owner_conn_id == p.conn_id && proj.age_ticks < grace)
        {
            continue;
        }
        test(
            ProjectileTarget::Player(p.conn_id), p.entity_id,
            Aabb::for_entity(p.x, p.y, p.z, 0.6, 1.8),
        );
    }
    let shooter = world.projectile_shooters.get(&proj.entity_id).map(|&(id, _)| id);
    for m in &world.mobs {
        if m.dimension != proj.dimension || m.hp <= 0.0 || m.mob_type == 63
            || (shooter == Some(m.entity_id) && proj.age_ticks < grace)
        {
            continue;
        }
        let (width, height) = mob_hitbox_size_for_mob(m.mob_type, m.is_baby, world.mob_extra.get(&m.entity_id));
        test(
            ProjectileTarget::Mob(None), m.entity_id,
            Aabb::for_entity(m.x, m.y, m.z, width as f32, height as f32),
        );
    }
    for c in &world.ender_crystals {
        if c.dimension == proj.dimension {
            test(ProjectileTarget::Other, c.entity_id, Aabb::for_entity(c.x, c.y, c.z, 2.0, 2.0));
        }
    }
    for v in &world.vehicles {
        if v.dimension == proj.dimension {
            let (width, height) = if v.kind == VehicleKind::Boat { (1.5, 0.6) } else { (0.98, 0.7) };
            test(ProjectileTarget::Other, v.entity_id, Aabb::for_entity(v.x, v.y, v.z, width, height));
        }
    }
    for a in &world.armor_stands {
        if a.dimension == proj.dimension && !a.marker {
            let scale = if a.small { 0.5 } else { 1.0 };
            test(
                ProjectileTarget::Other, a.entity_id,
                Aabb::for_entity(a.x, a.y, a.z, 0.5 * scale, 1.975 * scale),
            );
        }
    }
    for frame in &world.item_frames {
        if frame.dimension == proj.dimension {
            let (lo, hi) = frame.aabb();
            test(ProjectileTarget::Other, frame.entity_id, Aabb::new(lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]));
        }
    }
    for painting in &world.paintings {
        if painting.dimension == proj.dimension {
            let (lo, hi) = painting.aabb();
            test(ProjectileTarget::Other, painting.entity_id, Aabb::new(lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]));
        }
    }
    if proj.owner_conn_id != 0
        && matches!(proj.kind, ProjectileKind::Arrow | ProjectileKind::Snowball | ProjectileKind::Egg)
    {
        for &(id, dim, x, y, z) in large_fireballs {
            if id != proj.entity_id && dim == proj.dimension {
                test(ProjectileTarget::Fireball, id, Aabb::for_entity(x, y, z, 1.0, 1.0));
            }
        }
    }
    best
}

fn update_projectile_flight(
    proj: &mut ActiveProjectile,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    // A just-rebounded arrow has already advanced its yaw by 180 degrees
    // and reset ticksInAir. Leave that heading intact until the next tick.
    let horiz = (proj.vx * proj.vx + proj.vz * proj.vz).sqrt();
    if proj.age_ticks != 0 && (horiz > 1e-6 || proj.vy.abs() > 1e-6) {
        proj.yaw = (proj.vx.atan2(proj.vz) * 180.0 / std::f64::consts::PI) as f32;
        proj.pitch = (proj.vy.atan2(horiz) * 180.0 / std::f64::consts::PI) as f32;
    }

    // Exact vanilla water drag (`0.6` for Arrow, `0.8` for Throwable) vs air drag (`0.99`), then gravity.
    let cur_bp = BlockPos::new(
        proj.x.floor() as i32,
        proj.y.floor() as i32,
        proj.z.floor() as i32,
    );
    let current_block_id = world.get_block_in_dim(proj.dimension, cur_bp) >> 4;
    let in_water = current_block_id == 8 || current_block_id == 9;
    // Extinguish flaming arrows entering water (`EntityArrow.onUpdate` / `Entity.handleWaterMovement`).
    if in_water && proj.kind == ProjectileKind::Arrow && proj.bow_flame {
        proj.bow_flame = false;
    }
    let eff_drag = if in_water {
        if proj.kind == ProjectileKind::Arrow { 0.6 } else { 0.8 }
    } else {
        proj.drag
    };
    proj.vx *= eff_drag;
    proj.vy *= eff_drag;
    proj.vz *= eff_drag;
    proj.vy -= proj.gravity;

    let tp = pkt_entity_teleport(
        proj.entity_id,
        proj.x,
        proj.y,
        proj.z,
        proj.yaw,
        proj.pitch,
        false,
    );
    let vel = pkt_entity_velocity(proj.entity_id, proj.vx, proj.vy, proj.vz);
    broadcast_dim(players, proj.dimension, &tp);
    broadcast_dim(players, proj.dimension, &vel);
}

fn bounce_arrow(
    proj: &mut ActiveProjectile,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    // EntityArrow reverses velocity before the same tick's position/drag
    // update. It retains its critical flag until a successful or block hit.
    proj.vx *= -f64::from(0.1f32);
    proj.vy *= -f64::from(0.1f32);
    proj.vz *= -f64::from(0.1f32);
    proj.x += proj.vx;
    proj.y += proj.vy;
    proj.z += proj.vz;
    proj.yaw += 180.0;
    proj.age_ticks = 0;
    update_projectile_flight(proj, world, players);
}

pub(crate) fn tick_projectiles(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if world.projectiles.is_empty() {
        return;
    }
    let mut active = std::mem::take(&mut world.projectiles);
    let mut survivors = Vec::with_capacity(active.len());
    // Snapshot Large Fireballs so player Arrows / Snowballs / Eggs can deflect them (`EntityFireball.java:238-263`)!
    let large_fireballs: Vec<(i32, i32, f64, f64, f64)> = active
        .iter()
        .filter(|p| p.kind == ProjectileKind::Fireball && p.bow_power > 0)
        .map(|p| (p.entity_id, p.dimension, p.x, p.y, p.z))
        .collect();
    let mut pending_fireball_deflects: HashMap<i32, (u64, f64, f64, f64)> = HashMap::new();

    for mut proj in active.drain(..) {
        proj.age_ticks = proj.age_ticks.saturating_add(1);
        let prev_x = proj.x;
        let prev_y = proj.y;
        let prev_z = proj.z;

        // Exact vanilla `EntityEnderPearl.onUpdate` (`EntityEnderPearl.java:82-89`):
        // if thrower died while pearl is in flight, destroy pearl immediately without teleporting!
        if proj.kind == ProjectileKind::EnderPearl
            && proj.owner_conn_id != 0
            && players
                .get(&proj.owner_conn_id)
                .is_none_or(|owner| owner.is_dead)
        {
            world.projectile_shooters.remove(&proj.entity_id);
            broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
            continue;
        }

        // Firework Rocket (`EntityFireworkRocket.java:70-120`, S0E type=76):
        // accelerates vx/vz *= 1.15, vy += 0.04, lifetime 20..=35 ticks, explodes with S19(17), S2A(3), fireworks.blast.
        if proj.kind == ProjectileKind::Firework {
            proj.vx *= 1.15;
            proj.vz *= 1.15;
            proj.vy += 0.04;
            proj.x += proj.vx;
            proj.y += proj.vy;
            proj.z += proj.vz;
            let lifetime = world
                .projectile_firework_meta
                .get(&proj.entity_id)
                .map(|(lt, _)| *lt)
                .unwrap_or_else(|| 20 + ((proj.entity_id.unsigned_abs() % 16) as u16));
            if proj.age_ticks > lifetime {
                world.projectile_firework_meta.remove(&proj.entity_id);
                broadcast_dim(players, proj.dimension, &pkt_entity_status(proj.entity_id, 17));
                broadcast_dim(
                    players,
                    proj.dimension,
                    &pkt_particles(
                        3, // FIREWORKS_SPARK
                        true,
                        proj.x as f32,
                        proj.y as f32,
                        proj.z as f32,
                        0.5,
                        0.5,
                        0.5,
                        0.15,
                        32,
                        &[],
                    ),
                );
                broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
                continue;
            }
            broadcast_dim(
                players,
                proj.dimension,
                &pkt_entity_teleport(proj.entity_id, proj.x, proj.y, proj.z, proj.yaw, proj.pitch, false),
            );
            broadcast_dim(
                players,
                proj.dimension,
                &pkt_entity_velocity(proj.entity_id, proj.vx, proj.vy, proj.vz),
            );
            survivors.push(proj);
            continue;
        }

        // Exact 1-to-1 port of `EntityEnderEye.onUpdate()` (`EntityEnderEye.java:57-146`):
        // integrates velocity, homes toward `(eye_target_x, eye_target_y, eye_target_z)`,
        // emits `PORTAL (24)` / `WATER_BUBBLE (4)` particles, and when `despawnTimer > 80`
        // either drops Eye of Ender item `381` (80%) or shatters with `S28(2003)` (20%).
        if proj.kind == ProjectileKind::EyeOfEnder {
            proj.x += proj.vx;
            proj.y += proj.vy;
            proj.z += proj.vz;

            let horiz_speed = (proj.vx * proj.vx + proj.vz * proj.vz).sqrt() as f32;
            let new_yaw = (proj.vx.atan2(proj.vz) * 180.0 / std::f64::consts::PI) as f32;
            let new_pitch = (proj.vy.atan2(f64::from(horiz_speed)) * 180.0 / std::f64::consts::PI) as f32;
            let mut prev_pitch = proj.pitch;
            let mut prev_yaw = proj.yaw;
            while new_pitch - prev_pitch < -180.0 {
                prev_pitch -= 360.0;
            }
            while new_pitch - prev_pitch >= 180.0 {
                prev_pitch += 360.0;
            }
            while new_yaw - prev_yaw < -180.0 {
                prev_yaw -= 360.0;
            }
            while new_yaw - prev_yaw >= 180.0 {
                prev_yaw += 360.0;
            }
            proj.pitch = prev_pitch + (new_pitch - prev_pitch) * 0.2;
            proj.yaw = prev_yaw + (new_yaw - prev_yaw) * 0.2;

            let dx = proj.eye_target_x - proj.x;
            let dz = proj.eye_target_z - proj.z;
            let dist = (dx * dx + dz * dz).sqrt() as f32;
            let angle = dz.atan2(dx) as f32;
            let mut speed = f64::from(horiz_speed) + (f64::from(dist) - f64::from(horiz_speed)) * 0.0025;
            if dist < 1.0 {
                speed *= 0.8;
                proj.vy *= 0.8;
            }
            proj.vx = f64::from(angle.cos()) * speed;
            proj.vz = f64::from(angle.sin()) * speed;
            if proj.y < proj.eye_target_y {
                proj.vy += (1.0 - proj.vy) * 0.014999999664723873;
            } else {
                proj.vy += (-1.0 - proj.vy) * 0.014999999664723873;
            }

            let cur_bp = BlockPos::new(
                proj.x.floor() as i32,
                proj.y.floor() as i32,
                proj.z.floor() as i32,
            );
            let current_block_id = world.get_block_in_dim(proj.dimension, cur_bp) >> 4;
            let trail = 0.25f64;
            if current_block_id == 8 || current_block_id == 9 {
                broadcast_dim(
                    players,
                    proj.dimension,
                    &pkt_particles(
                        4, // EnumParticleTypes.WATER_BUBBLE
                        false,
                        (proj.x - proj.vx * trail) as f32,
                        (proj.y - proj.vy * trail) as f32,
                        (proj.z - proj.vz * trail) as f32,
                        proj.vx as f32,
                        proj.vy as f32,
                        proj.vz as f32,
                        1.0,
                        0,
                        &[],
                    ),
                );
            } else {
                let rx = world.rng.next_double() * 0.6 - 0.3;
                let rz = world.rng.next_double() * 0.6 - 0.3;
                broadcast_dim(
                    players,
                    proj.dimension,
                    &pkt_particles(
                        24, // EnumParticleTypes.PORTAL
                        false,
                        (proj.x - proj.vx * trail + rx) as f32,
                        (proj.y - proj.vy * trail - 0.5) as f32,
                        (proj.z - proj.vz * trail + rz) as f32,
                        proj.vx as f32,
                        proj.vy as f32,
                        proj.vz as f32,
                        1.0,
                        0,
                        &[],
                    ),
                );
            }

            if proj.age_ticks > 80 {
                broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
                if proj.eye_drop_on_despawn {
                    spawn_dropped_item_at_in_dim(
                        proj.dimension,
                        proj.x,
                        proj.y,
                        proj.z,
                        ItemStack::new(381, 1, 0),
                        ITEM_DEFAULT_PICKUP_DELAY as u16,
                        world,
                        players,
                        next_entity_id,
                    );
                } else {
                    broadcast_effect_near(players, proj.dimension, 2003, cur_bp, 0);
                }
                continue;
            }
            broadcast_dim(
                players,
                proj.dimension,
                &pkt_entity_teleport(proj.entity_id, proj.x, proj.y, proj.z, proj.yaw, proj.pitch, false),
            );
            broadcast_dim(
                players,
                proj.dimension,
                &pkt_entity_velocity(proj.entity_id, proj.vx, proj.vy, proj.vz),
            );
            survivors.push(proj);
            continue;
        }

        // Decrement `EntityArrow.arrowShake` every tick (`EntityArrow.java:162-164`).
        if let Some(shake) = world.projectile_arrow_shake.get_mut(&proj.entity_id) {
            if *shake > 0 {
                *shake -= 1;
            }
            if *shake == 0 {
                world.projectile_arrow_shake.remove(&proj.entity_id);
            }
        }

        // Stuck arrows (`EntityArrow.inGround`): unstick if host block/meta changes, allow pickup when arrowShake == 0, despawn at 1200 ticks!
        if proj.in_ground {
            let still_supported = proj.stuck_block.is_some_and(|block_pos| {
                if !(0..256).contains(&block_pos.y) {
                    return false;
                }
                if let Some(&expected_st) = world.projectile_stuck_state.get(&proj.entity_id) {
                    world.get_block_in_dim(proj.dimension, block_pos) == expected_st
                } else {
                    is_projectile_blocking_at(world, proj.dimension, block_pos)
                }
            });
            if !still_supported {
                proj.in_ground = false;
                proj.stuck_block = None;
                world.projectile_stuck_state.remove(&proj.entity_id);
                proj.ticks_in_ground = 0;
                proj.age_ticks = 0;
                // Exact `EntityArrow.java:186-188`: scale residual velocity by `rand.nextFloat() * 0.2F`.
                proj.vx *= f64::from(world.rng.next_float() * 0.2);
                proj.vy *= f64::from(world.rng.next_float() * 0.2);
                proj.vz *= f64::from(world.rng.next_float() * 0.2);
            } else {
                proj.ticks_in_ground = proj.ticks_in_ground.saturating_add(1);
                if proj.ticks_in_ground >= 1200 {
                    world.projectile_critical.remove(&proj.entity_id);
                    world.projectile_creative_pickup.remove(&proj.entity_id);
                    world.projectile_arrow_shake.remove(&proj.entity_id);
                    world.projectile_stuck_state.remove(&proj.entity_id);
                    broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
                    continue;
                }
                let shake_ready = world
                    .projectile_arrow_shake
                    .get(&proj.entity_id)
                    .copied()
                    .unwrap_or(0)
                    == 0;
                let creative_only_pickup = world.projectile_creative_pickup.contains(&proj.entity_id);
                if shake_ready && (proj.can_pickup || creative_only_pickup) {
                    let picker = players.values().find_map(|p| {
                        if !p.is_dead
                            && p.gamemode != 3
                            && p.dimension == proj.dimension
                            && (proj.can_pickup || (creative_only_pickup && p.gamemode == 1))
                        {
                            let dx = p.x - proj.x;
                            let dy = (p.y + 0.5) - proj.y;
                            let dz = p.z - proj.z;
                            if dx * dx + dy * dy + dz * dz <= 1.2 * 1.2 {
                                return Some((p.conn_id, p.entity_id));
                            }
                        }
                        None
                    });
                    if let Some((pconn, peid)) = picker {
                        // Exact `EntityArrow.java:435-445`:
                        // `canBePickedUp == 1` (`proj.can_pickup`) adds 1 arrow to inventory (even in Creative);
                        // `canBePickedUp == 2` (`creative_only_pickup`) lets Creative players pick up without adding an item.
                        let mut picked = false;
                        if proj.can_pickup {
                            let mut arrow_stack = ItemStack::new(262, 1, 0);
                            if let Some(p) = players.get_mut(&pconn) {
                                let modified = try_insert_into_player_inventory(p, &mut arrow_stack);
                                if arrow_stack.count == 0 {
                                    for slot in modified {
                                        let st = p.inventory[slot].clone();
                                        p.send(pkt_set_slot(0, slot as i16, st.as_ref()));
                                    }
                                    picked = true;
                                }
                            }
                        } else if creative_only_pickup {
                            picked = players.get(&pconn).is_some_and(|p| p.gamemode == 1);
                        }
                        if picked {
                            world.projectile_critical.remove(&proj.entity_id);
                            world.projectile_creative_pickup.remove(&proj.entity_id);
                            world.projectile_arrow_shake.remove(&proj.entity_id);
                            world.projectile_stuck_state.remove(&proj.entity_id);
                            let pop_pitch =
                                ((world.rng.next_float() - world.rng.next_float()) * 0.7 + 1.0)
                                    * 2.0;
                            broadcast_sound_near(
                                players,
                                proj.dimension,
                                "random.pop",
                                proj.x,
                                proj.y,
                                proj.z,
                                0.2,
                                pop_pitch,
                            );
                            broadcast_dim(
                                players,
                                proj.dimension,
                                &pkt_collect_item(proj.entity_id, peid),
                            );
                            broadcast_dim(
                                players,
                                proj.dimension,
                                &pkt_destroy_entities(&[proj.entity_id]),
                            );
                            continue;
                        }
                    }
                }
                survivors.push(proj);
                continue;
            }
        }

        // EntityArrow requests ignoreBlockWithoutBoundingBox. Throwable
        // projectiles use the ordinary selection ray (e.g. they can hit webs).
        let start = [prev_x, prev_y, prev_z];
        let end = [prev_x + proj.vx, prev_y + proj.vy, prev_z + proj.vz];
        let block = if proj.kind == ProjectileKind::Arrow {
            use valkyria_world::physics_bridge::{BlockRayMode, raycast_blocks_with_mode};
            let speed = (proj.vx * proj.vx + proj.vy * proj.vy + proj.vz * proj.vz).sqrt();
            raycast_blocks_with_mode(
                &server_block_lookup(world, proj.dimension),
                start,
                [proj.vx, proj.vy, proj.vz],
                speed,
                BlockRayMode::CollisionOnly,
            )
        } else {
            raycast_server_blocks(world, proj.dimension, start, end)
        };
        let entity = trace_projectile_entities(
            world, players, &proj, block.as_ref().map_or(end, |b| b.hit_pos), &large_fireballs,
        );
        let mut hit_non_mob = None;
        let mut hit_mob = None;
        let mut hit_player = None;
        let mut dragon_part = None;
        let mut contact = end;
        let mut hit_pos = BlockPos::new(floor_double(end[0]), floor_double(end[1]), floor_double(end[2]));
        let mut hit = false;
        let mut hit_void = false;
        if let Some(impact) = entity {
            contact = impact.position;
            match impact.target {
                ProjectileTarget::Player(id) => {
                    let reject_arrow = proj.kind == ProjectileKind::Arrow
                        && (players[&id].gamemode == 1
                            || projectile_friendly_fire_blocked(world, players, proj.owner_conn_id, id));
                    // A rejected intercept cancels the entire hit this tick. Do
                    // not look through the ally and hit a second player.
                    if reject_arrow || (proj.kind == ProjectileKind::EnderPearl && id == proj.owner_conn_id) {
                        contact = end;
                    } else {
                        hit_player = Some(id);
                    }
                }
                ProjectileTarget::Mob(part) => {
                    hit_mob = Some(impact.entity_id);
                    dragon_part = part;
                }
                ProjectileTarget::Other => hit_non_mob = Some(impact.entity_id),
                ProjectileTarget::Fireball => {
                    let (dx, dy, dz) = if let Some(p) = players.get(&proj.owner_conn_id) {
                        look_direction(p.yaw, p.pitch)
                    } else {
                        let speed = (proj.vx * proj.vx + proj.vy * proj.vy + proj.vz * proj.vz).sqrt().max(1e-4);
                        (proj.vx / speed, proj.vy / speed, proj.vz / speed)
                    };
                    pending_fireball_deflects.insert(impact.entity_id, (proj.owner_conn_id, dx, dy, dz));
                    hit_non_mob = Some(-impact.entity_id);
                }
            }
        } else if let Some(b) = block {
            hit = true;
            hit_pos = b.pos;
            contact = b.hit_pos;
            // Keep the embedded arrow 0.05 blocks in front of the hit face.
            // Fireballs likewise need the outside voxel for fire placement.
            let inset = if proj.kind == ProjectileKind::Arrow { f64::from(0.05f32) } else { 1e-7 };
            if b.distance > 0.0 {
                for axis in 0..3 {
                    contact[axis] -= (b.hit_pos[axis] - start[axis]) * (inset / b.distance);
                }
            }
        } else if end[1] < -64.0 {
            hit = true;
            hit_void = true;
        }

        // EntityThrowable calls onImpact before it advances its position. The
        // teleport destination and the centre of splash falloff use that origin.
        if (hit || hit_non_mob.is_some() || hit_player.is_some() || hit_mob.is_some())
            && matches!(proj.kind, ProjectileKind::Snowball | ProjectileKind::Egg
                | ProjectileKind::EnderPearl | ProjectileKind::SplashPotion | ProjectileKind::ExpBottle)
        {
            contact = start;
            hit_pos = BlockPos::new(floor_double(prev_x), floor_double(prev_y), floor_double(prev_z));
        }
        let [safe_x, safe_y, safe_z] = contact;

        // 1. Handle non-mob entity hit (Ender Crystal, Vehicle, Armor Stand, or deflected Large Fireball!).
        if let Some(target_eid) = hit_non_mob {
            broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
            if target_eid < 0 {
                // Deflected a Ghast Large Fireball — projectile consumed!
                if proj.kind == ProjectileKind::Snowball {
                    trigger_snowball_impact(&proj, safe_x, safe_y, safe_z, players);
                } else if proj.kind == ProjectileKind::Egg {
                    trigger_egg_impact(&proj, safe_x, safe_y, safe_z, world, players, next_entity_id);
                }
                continue;
            }
            match proj.kind {
                ProjectileKind::EnderPearl => {
                    trigger_ender_pearl_impact(&proj, safe_x, safe_y, safe_z, world, players, next_entity_id);
                }
                ProjectileKind::SplashPotion => {
                    let shooter_eid = world.projectile_shooters.remove(&proj.entity_id).map(|(e, _)| e);
                    trigger_splash_potion_impact(&proj, hit_pos, safe_x, safe_y, safe_z, None, None, shooter_eid, world, players, next_entity_id);
                }
                ProjectileKind::ExpBottle => {
                    trigger_exp_bottle_impact(&proj, hit_pos, safe_x, safe_y, safe_z, world, players, next_entity_id);
                }
                _ => {
                    // Exact vanilla `EntityMinecartTNT.attackEntityFrom` (`EntityMinecartTNT.java:53-59`):
                    // a burning arrow hitting a TNT minecart immediately detonates it using the arrow's 3D speed^2!
                    let burning_arrow_tnt = if proj.kind == ProjectileKind::Arrow && proj.bow_flame {
                        world.vehicles.iter().position(|v| {
                            v.entity_id == target_eid && v.kind == VehicleKind::TntMinecart
                        })
                    } else {
                        None
                    };
                    if let Some(tnt_idx) = burning_arrow_tnt {
                        let v = world.vehicles.remove(tnt_idx);
                        world.vehicle_extra.remove(&v.entity_id);
                        broadcast_dim(players, v.dimension, &pkt_destroy_entities(&[v.entity_id]));
                        let speed_sq =
                            proj.vx * proj.vx + proj.vy * proj.vy + proj.vz * proj.vz;
                        let speed = speed_sq.sqrt().min(5.0);
                        let radius = (4.0 + world.rng.next_double() * 1.5 * speed) as f32;
                        trigger_explosion_in_dim(
                            v.dimension,
                            v.x,
                            v.y + 0.5,
                            v.z,
                            radius,
                            true,
                            world,
                            players,
                            next_entity_id,
                        );
                    } else {
                        let _ = destroy_non_mob_entity_in_dim(
                            target_eid,
                            (proj.owner_conn_id != 0).then_some(proj.owner_conn_id),
                            world,
                            players,
                            next_entity_id,
                        );
                    }
                    if proj.kind == ProjectileKind::Snowball {
                        trigger_snowball_impact(&proj, safe_x, safe_y, safe_z, players);
                    } else if proj.kind == ProjectileKind::Egg {
                        trigger_egg_impact(&proj, safe_x, safe_y, safe_z, world, players, next_entity_id);
                    } else if proj.kind == ProjectileKind::WitherSkull {
                        let is_blue = world.blue_wither_skulls.remove(&proj.entity_id);
                        trigger_explosion_full_in_dim(
                            proj.dimension,
                            safe_x,
                            safe_y,
                            safe_z,
                            1.0,
                            world.gamerules.mob_griefing,
                            false,
                            false,
                            is_blue,
                            world,
                            players,
                            next_entity_id,
                        );
                    }
                }
            }
            continue;
        }

        // 2. Handle mob entity hit (player-owned OR mob-owned projectiles!).
        if let Some(mob_eid) = hit_mob {
            let shooter_info = world.projectile_shooters.remove(&proj.entity_id);
            let proj_looting = player_held_looting(proj.owner_conn_id, players);
            // Splash potions are resolved per effect, including healing.
            if proj.kind != ProjectileKind::SplashPotion
                && let Some(eidx) = world
                    .mobs
                    .iter()
                    .position(|m| m.entity_id == mob_eid && m.mob_type == 58)
            {
                let mut emob = world.mobs.remove(eidx);
                teleport_enderman_randomly(&mut emob, world, players);
                world.mobs.insert(eidx, emob);
                if proj.kind == ProjectileKind::Arrow {
                    if let Some(shooter) = shooter_info {
                        world.projectile_shooters.insert(proj.entity_id, shooter);
                    }
                    bounce_arrow(&mut proj, world, players);
                    survivors.push(proj);
                    continue;
                }
                broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
                if proj.kind == ProjectileKind::EnderPearl {
                    trigger_ender_pearl_impact(&proj, safe_x, safe_y, safe_z, world, players, next_entity_id);
                }
                continue;
            }
            // Wither Boss (64) enters armored shield phase at <= max_hp / 2.0: immune to arrows (bounces arrow)!
            let wither_arrow_immune = proj.kind == ProjectileKind::Arrow
                && world.mobs.iter().any(|m| {
                    m.entity_id == mob_eid
                        && m.mob_type == 64
                        && m.hp <= effective_mob_max_hp(m, world.mob_extra.get(&m.entity_id)) * 0.5
                });
            if wither_arrow_immune {
                if let Some(shooter) = shooter_info {
                    world.projectile_shooters.insert(proj.entity_id, shooter);
                }
                bounce_arrow(&mut proj, world, players);
                survivors.push(proj);
                continue;
            }

            let target_mob_type = world
                .mobs
                .iter()
                .find(|m| m.entity_id == mob_eid)
                .map(|m| m.mob_type)
                .unwrap_or(0);

            match proj.kind {
                ProjectileKind::EnderPearl => {
                    broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
                    if let Some(part) = dragon_part {
                        hit_dragon_part(mob_eid,part,0.0,DamageSourceKind::Projectile,
                            (proj.owner_conn_id != 0).then_some(proj.owner_conn_id),proj_looting,world,players,next_entity_id);
                    } else {
                        damage_mob_by_id(
                            mob_eid,
                            0.0,
                            [proj.vx * 0.25, 0.25, proj.vz * 0.25],
                            0,
                            Some(proj.owner_conn_id),
                            proj_looting,
                            world,
                            players,
                            next_entity_id,
                        );
                    }
                    trigger_ender_pearl_impact(&proj, safe_x, safe_y, safe_z, world, players, next_entity_id);
                }
                ProjectileKind::SplashPotion => {
                    broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
                    trigger_splash_potion_impact(
                        &proj,
                        hit_pos,
                        safe_x,
                        safe_y,
                        safe_z,
                        None,
                        Some(mob_eid),
                        shooter_info.map(|(e, _)| e),
                        world,
                        players,
                        next_entity_id,
                    );
                }
                ProjectileKind::ExpBottle => {
                    broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
                    trigger_exp_bottle_impact(&proj, hit_pos, safe_x, safe_y, safe_z, world, players, next_entity_id);
                }
                _ => {
                    let (dmg, flame_ticks, src_kind) = match proj.kind {
                        ProjectileKind::Arrow => {
                            let (d, f) = compute_arrow_hit_damage(&proj, world);
                            (d, f, DamageSourceKind::Projectile)
                        }
                        // Vanilla `EntitySnowball.onImpact`: 3.0 vs Blaze (61), 0.0 vs all others!
                        ProjectileKind::Snowball => (
                            if target_mob_type == 61 { 3.0 } else { 0.0 },
                            0,
                            DamageSourceKind::Projectile,
                        ),
                        ProjectileKind::Egg => (0.0, 0, DamageSourceKind::Projectile),
                        ProjectileKind::Fireball => {
                            if proj.bow_power > 0 {
                                // Vanilla `EntityLargeFireball.onImpact` (6.0) + `EntityGhast.attackEntityFrom` (1000.0 reflected instant-kill!)
                                let fd = if target_mob_type == 56 && proj.owner_conn_id != 0 {
                                    1000.0
                                } else {
                                    6.0
                                };
                                (fd, 0, DamageSourceKind::FireProjectile)
                            } else {
                                (5.0, 100, DamageSourceKind::FireProjectile)
                            }
                        }
                        // Exact vanilla `EntityWitherSkull.java:52-62`: Melee 8.0 when shooter exists, Magic 5.0 when null!
                        ProjectileKind::WitherSkull => {
                            if shooter_info.is_some() {
                                (8.0, 0, DamageSourceKind::Melee)
                            } else {
                                (5.0, 0, DamageSourceKind::Magic)
                            }
                        }
                        _ => (0.0, 0, DamageSourceKind::Projectile),
                    };
                    let hlen = (proj.vx * proj.vx + proj.vz * proj.vz).sqrt().max(1e-4);
                    let kb = if proj.kind == ProjectileKind::Arrow {
                        [(proj.vx / hlen) * 0.4, 0.4, (proj.vz / hlen) * 0.4]
                    } else {
                        [proj.vx * 0.25, 0.25, proj.vz * 0.25]
                    };
                    let punch_extra = if proj.kind == ProjectileKind::Arrow && proj.bow_punch > 0 {
                        compute_punch_impulse_vanilla_arrow(
                            proj.vx,
                            proj.vz,
                            i16::from(proj.bow_punch),
                        )
                    } else {
                        [0.0, 0.0, 0.0]
                    };
                    let attacker_player = (proj.owner_conn_id != 0).then_some(proj.owner_conn_id);
                    if let Some((shooter_eid, shooter_mtype)) = shooter_info {
                        let extra = world.mob_extra.entry(mob_eid).or_default();
                        extra.last_attacker_mob_eid = Some(shooter_eid);
                        extra.last_attacker_mob_type = Some(shooter_mtype);
                        if let Some(ai) = world.mob_ai.get_mut(&mob_eid) {
                            ai.revenge_target = Some(VanillaAiTarget::Mob(shooter_eid));
                            ai.revenge_ticks = 100;
                        }
                    }
                    let did_hit_mob = if let Some(part) = dragon_part {
                        hit_dragon_part(
                            mob_eid,
                            part,
                            dmg,
                            src_kind,
                            attacker_player,
                            proj_looting,
                            world,
                            players,
                            next_entity_id,
                        )
                    } else {
                        damage_mob_by_id_with_extra_kb(
                            mob_eid,
                            dmg,
                            kb,
                            punch_extra,
                            src_kind,
                            flame_ticks,
                            attacker_player,
                            shooter_info.map(|(e, _)| e),
                            proj_looting,
                            world,
                            players,
                            next_entity_id,
                        )
                    };
                    if proj.kind == ProjectileKind::Arrow && !did_hit_mob {
                        if let Some(shooter) = shooter_info {
                            world.projectile_shooters.insert(proj.entity_id, shooter);
                        }
                        bounce_arrow(&mut proj, world, players);
                        survivors.push(proj);
                        continue;
                    }
                    world.projectile_critical.remove(&proj.entity_id);
                    broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
                    // P0-1: Grant `"achievement.ghast"` (*Return to Sender*) when a deflected Ghast fireball kills a Ghast (`EntityGhast.java:61`)!
                    if proj.kind == ProjectileKind::Fireball
                        && proj.bow_power > 0
                        && target_mob_type == 56
                        && proj.owner_conn_id != 0
                        && did_hit_mob
                        && let Some(p) = players.get_mut(&proj.owner_conn_id)
                    {
                        grant_achievement(p, "achievement.ghast");
                    }
                    // Vanilla `EntityArrow.java:231, 259`: arrow hit sound (`random.bowhit`) + DW 9 stuck arrow count!
                    if proj.kind == ProjectileKind::Arrow && did_hit_mob {
                        let pitch = 1.2 / (world.rng.next_float() * 0.2 + 0.9);
                        broadcast_sound_near(
                            players,
                            proj.dimension,
                            "random.bowhit",
                            safe_x,
                            safe_y,
                            safe_z,
                            1.0,
                            pitch,
                        );
                    }
                    if proj.kind == ProjectileKind::Arrow && did_hit_mob && !matches!(target_mob_type, 58 | 63) {
                        let new_ac = {
                            let ex = world.mob_extra.entry(mob_eid).or_default();
                            ex.arrow_count = ex.arrow_count.saturating_add(1).min(127);
                            ex.arrow_count
                        };
                        broadcast_dim(
                            players,
                            proj.dimension,
                            &pkt_entity_metadata_byte(mob_eid, 9, new_ac),
                        );
                    }
                    if proj.kind == ProjectileKind::Snowball {
                        trigger_snowball_impact(&proj, safe_x, safe_y, safe_z, players);
                    } else if proj.kind == ProjectileKind::Egg {
                        trigger_egg_impact(&proj, safe_x, safe_y, safe_z, world, players, next_entity_id);
                    } else if proj.kind == ProjectileKind::Fireball && proj.bow_power > 0 {
                        let mob_griefing = world.gamerules.mob_griefing;
                        trigger_explosion_ex_in_dim(
                            proj.dimension,
                            safe_x,
                            safe_y,
                            safe_z,
                            f32::from(proj.bow_power),
                            mob_griefing,
                            mob_griefing,
                            world,
                            players,
                            next_entity_id,
                        );
                    } else if proj.kind == ProjectileKind::WitherSkull {
                        if did_hit_mob {
                            let target_dead = !world.mobs.iter().any(|m| m.entity_id == mob_eid && m.hp > 0.0)
                                || world.mob_extra.get(&mob_eid).is_some_and(|e| e.death_ticks > 0);
                            if target_dead {
                                // Vanilla `EntityWitherSkull.java:53-58`: Wither heals +5.0 HP on skull kill!
                                if let Some((seid, 64)) = shooter_info
                                    && let Some(wm) = world.mobs.iter_mut().find(|m| m.entity_id == seid && m.hp > 0.0)
                                {
                                    wm.hp = (wm.hp + 5.0).min(300.0);
                                    let nhp = wm.hp;
                                    let wdim = wm.dimension;
                                    broadcast_dim(players, wdim, &pkt_entity_metadata_health(seid, nhp));
                                }
                            } else if target_mob_type != 63 {
                                let dur = wither_skull_effect_duration(world.config.difficulty);
                                if dur > 0 {
                                    let (eamp, edur) = combine_potion_effect(
                                        &mut world.mob_extra.entry(mob_eid).or_default().effects,
                                        20,
                                        1,
                                        dur,
                                    );
                                    broadcast_dim(
                                        players,
                                        proj.dimension,
                                        &pkt_entity_effect(mob_eid, 20, eamp as i8, edur, false),
                                    );
                                }
                            }
                        }
                        let is_blue = world.blue_wither_skulls.remove(&proj.entity_id);
                        trigger_explosion_full_in_dim(
                            proj.dimension,
                            safe_x,
                            safe_y,
                            safe_z,
                            1.0,
                            world.gamerules.mob_griefing,
                            false,
                            false,
                            is_blue,
                            world,
                            players,
                            next_entity_id,
                        );
                    }
                }
            }
            continue;
        }

        // 3. Handle player hit (mob-fired AND player-fired PvP!).
        if let Some(pconn) = hit_player {
            let shooter_info = world.projectile_shooters.remove(&proj.entity_id);
            match proj.kind {
                ProjectileKind::EnderPearl => {
                    // Zero damage is rejected by EntityPlayer before hurt timers or knockback.
                    broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
                    trigger_ender_pearl_impact(&proj, safe_x, safe_y, safe_z, world, players, next_entity_id);
                }
                ProjectileKind::SplashPotion => {
                    broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
                    trigger_splash_potion_impact(
                        &proj,
                        hit_pos,
                        safe_x,
                        safe_y,
                        safe_z,
                        Some(pconn),
                        None,
                        shooter_info.map(|(e, _)| e),
                        world,
                        players,
                        next_entity_id,
                    );
                }
                ProjectileKind::ExpBottle => {
                    broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));
                    trigger_exp_bottle_impact(&proj, hit_pos, safe_x, safe_y, safe_z, world, players, next_entity_id);
                }
                _ => {
                    let is_creative = players
                        .get(&pconn)
                        .is_some_and(|p| p.gamemode == 1 || p.gamemode == 3);
                    let (dmg, flame_ticks, reason, src) = match proj.kind {
                        ProjectileKind::Fireball => (
                            if proj.bow_power > 0 { 6.0 } else { 5.0 },
                            if proj.bow_power > 0 { 0i16 } else { 100i16 },
                            "was fireballed",
                            DamageSourceKind::FireProjectile,
                        ),
                        // Exact vanilla `EntityWitherSkull.java:52-62`: Melee 8.0 when shooter exists, Magic 5.0 when null!
                        ProjectileKind::WitherSkull => {
                            if shooter_info.is_some() {
                                (
                                    scale_mob_damage(8.0, world.config.difficulty),
                                    0i16,
                                    "was shot by Wither",
                                    DamageSourceKind::Melee,
                                )
                            } else {
                                (5.0, 0i16, "was killed by magic", DamageSourceKind::Magic)
                            }
                        }
                        ProjectileKind::Snowball => (0.0, 0i16, "was pummeled", DamageSourceKind::Projectile),
                        ProjectileKind::Egg => (0.0, 0i16, "was pummeled", DamageSourceKind::Projectile),
                        ProjectileKind::Arrow if proj.owner_conn_id != 0 => {
                            let (admg, ft) = compute_arrow_hit_damage(&proj, world);
                            (admg, ft, "was shot by a player", DamageSourceKind::Projectile)
                        }
                        _ => {
                            // Exact vanilla `EntitySkeleton.attackEntityWithRangedAttack` (`EntitySkeleton.java:256`) + `EntityArrow.onUpdate`:
                            // Peaceful = 0.0; else `ceil(speed * (distance_scaled_base + power))`.
                            let skel_dmg = if world.config.difficulty == 0 {
                                0.0
                            } else {
                                let spd = (proj.vx * proj.vx + proj.vy * proj.vy + proj.vz * proj.vz).sqrt();
                                let power_bonus = if proj.bow_power > 0 {
                                    f64::from(proj.bow_power) * 0.5 + 0.5
                                } else {
                                    0.0
                                };
                                let dist_base = if proj.eye_target_x > 0.0 {
                                    proj.eye_target_x
                                } else {
                                    2.0 + f64::from(world.config.difficulty) * 0.11
                                };
                                (spd * (dist_base + power_bonus)).ceil() as f32
                            };
                            (
                                skel_dmg,
                                if proj.bow_flame { 100 } else { 0 },
                                "was shot by Skeleton",
                                DamageSourceKind::Projectile,
                            )
                        }
                    };

                    let mut arrow_was_hurt = false;
                    if !is_creative {
                        // A burning arrow sets fire before attackEntityFrom can reject
                        // the hit during the hurt-resistance window.
                        if proj.kind == ProjectileKind::Arrow && flame_ticks > 0
                            && let Some(p) = players.get_mut(&pconn)
                        {
                            let protection = p.inventory[5..=8].iter().flatten()
                                .map(|st| applied_enchantment_level(st, EnchantmentId::FireProtection))
                                .max()
                                .unwrap_or(0);
                            let ticks = valkyria_nbt::combat_and_enchants::fire_protection_burn_ticks(
                                i32::from(flame_ticks), protection,
                            ) as i16;
                            p.fire_ticks = p.fire_ticks.max(ticks);
                        }
                        let mut was_hurt = false;
                        let mut play_hurt = false;
                        // Determine vanilla `var1.getEntity()` (shooter/thrower position) for base `knockBack` direction!
                        let attacker_xz: Option<(f64, f64)> = if let Some((seid, _)) = shooter_info {
                            world
                                .mobs
                                .iter()
                                .find(|m| m.entity_id == seid)
                                .map(|m| (m.x, m.z))
                        } else if proj.owner_conn_id != 0 {
                            players.get(&proj.owner_conn_id).map(|sp| (sp.x, sp.z))
                        } else {
                            None
                        };
                        if dmg > 0.0 {
                            let prev_attacker = world
                                .player_extra
                                .get(&pconn)
                                .and_then(|ex| ex.last_attacker_player);
                            if proj.owner_conn_id != 0 && proj.owner_conn_id != pconn {
                                world
                                    .player_extra
                                    .entry(pconn)
                                    .or_default()
                                    .last_attacker_player = Some((proj.owner_conn_id, 100));
                            }
                            let res = damage_player_ex(
                                pconn,
                                dmg,
                                src,
                                reason,
                                false,
                                world,
                                players,
                                next_entity_id,
                            );
                            was_hurt = res.0;
                            play_hurt = res.1;
                            if !was_hurt && proj.owner_conn_id != 0 && proj.owner_conn_id != pconn {
                                if let Some(ex) = world.player_extra.get_mut(&pconn) {
                                    ex.last_attacker_player = prev_attacker;
                                }
                            }
                        }
                        arrow_was_hurt = was_hurt;
                        // P0-7: Record ranged mob / PvP projectile attacker for tamed Wolf owner-defense!
                        if was_hurt {
                            if let Some((seid, _)) = shooter_info {
                                world
                                    .player_last_hurt_by_mob
                                    .insert(pconn, (VanillaAiTarget::Mob(seid), 100));
                            } else if proj.owner_conn_id != 0 && proj.owner_conn_id != pconn {
                                world
                                    .player_last_hurt_by_mob
                                    .insert(pconn, (VanillaAiTarget::Player(proj.owner_conn_id), 100));
                                world
                                    .player_last_attacked_mob
                                    .insert(proj.owner_conn_id, (VanillaAiTarget::Player(pconn), 100));
                            }
                        }
                        // Vanilla `EntitySmallFireball.java:31-37` & `EntityWitherSkull.java:53-58`:
                        // Fire ignition and Wither effect ONLY apply when `attackEntityFrom` returned `true` (`was_hurt`)!
                        if was_hurt {
                            if proj.kind == ProjectileKind::WitherSkull {
                                let target_dead = players.get(&pconn).is_some_and(|p| p.is_dead);
                                if target_dead {
                                    if let Some((seid, 64)) = shooter_info
                                        && let Some(wm) = world.mobs.iter_mut().find(|m| m.entity_id == seid && m.hp > 0.0)
                                    {
                                        wm.hp = (wm.hp + 5.0).min(300.0);
                                        let nhp = wm.hp;
                                        let wdim = wm.dimension;
                                        broadcast_dim(players, wdim, &pkt_entity_metadata_health(seid, nhp));
                                    }
                                } else {
                                    let dur = wither_skull_effect_duration(world.config.difficulty);
                                    if dur > 0
                                        && let Some(p) = players.get_mut(&pconn)
                                    {
                                        let (eamp, edur) = combine_potion_effect(&mut p.effects, 20, 1, dur);
                                        let peid = p.entity_id;
                                        broadcast_dim(players, proj.dimension, &pkt_entity_effect(peid, 20, eamp as i8, edur, false));
                                    }
                                }
                            } else if proj.kind != ProjectileKind::Arrow && flame_ticks > 0
                                && let Some(p) = players.get_mut(&pconn)
                                && !p.effects.contains_key(&12)
                            {
                                let max_fire_prot = (5..=8usize)
                                    .filter_map(|si| p.inventory.get(si).and_then(|s| s.as_ref()))
                                    .map(|st| applied_enchantment_level(st, EnchantmentId::FireProtection))
                                    .max()
                                    .unwrap_or(0);
                                let reduced = valkyria_nbt::combat_and_enchants::fire_protection_burn_ticks(
                                    i32::from(flame_ticks.max(0)),
                                    max_fire_prot,
                                ) as i16;
                                p.fire_ticks = p.fire_ticks.max(reduced);
                            }
                            // Vanilla `EntityArrow.java:246-249`, `EntityLargeFireball.java:25`,
                            // `EntitySmallFireball.java:33`, `EntityWitherSkull.java:57`:
                            // Trigger defender's Thorns armor against projectile shooter!
                            if matches!(
                                proj.kind,
                                ProjectileKind::Arrow
                                    | ProjectileKind::Fireball
                                    | ProjectileKind::WitherSkull
                            ) {
                                let att_player = (proj.owner_conn_id != 0 && proj.owner_conn_id != pconn)
                                    .then_some(proj.owner_conn_id);
                                apply_player_thorns(
                                    pconn,
                                    shooter_info.map(|(e, _)| e),
                                    att_player,
                                    world,
                                    players,
                                    next_entity_id,
                                );
                            }
                            // Vanilla `EntityArrow.java:231, 251-259`: arrow hit sound, PvP bow ding `S2B(6, 0.0)`
                            // to shooter, and DW 9 stuck arrow count on player hit!
                            if proj.kind == ProjectileKind::Arrow {
                                let pitch = 1.2 / (world.rng.next_float() * 0.2 + 0.9);
                                broadcast_sound_near(
                                    players,
                                    proj.dimension,
                                    "random.bowhit",
                                    safe_x,
                                    safe_y,
                                    safe_z,
                                    1.0,
                                    pitch,
                                );
                                if proj.owner_conn_id != 0
                                    && proj.owner_conn_id != pconn
                                    && let Some(shooter) = players.get(&proj.owner_conn_id)
                                {
                                    shooter.send(pkt_change_game_state(6, 0.0));
                                }
                            }
                            if proj.kind == ProjectileKind::Arrow
                                && let Some(p) = players.get(&pconn)
                                && !p.is_dead
                            {
                                let peid = p.entity_id;
                                let new_ac = {
                                    let ex = world.player_extra.entry(pconn).or_default();
                                    ex.arrow_count = ex.arrow_count.saturating_add(1).min(127);
                                    ex.arrow_count
                                };
                                broadcast_dim(
                                    players,
                                    proj.dimension,
                                    &pkt_entity_metadata_byte(peid, 9, new_ac),
                                );
                            }
                        }
                        // Wave 9D B7 (`EntityArrow.java:227-244`, `EntityLivingBase.java:765-780`):
                        // Halve existing victim velocity on `play_hurt` base KB, AND apply Punch whenever `was_hurt`!
                        if was_hurt
                            && proj.kind == ProjectileKind::Arrow
                            && let Some(p) = players.get(&pconn)
                            && !p.is_dead
                        {
                            let peid = p.entity_id;
                            let (pvx, pvy, pvz) = world
                                .player_extra
                                .get(&pconn)
                                .map(|ex| (ex.vx, ex.vy, ex.vz))
                                .unwrap_or((0.0, 0.0, 0.0));
                            let punch_imp = if proj.bow_punch > 0 {
                                compute_punch_impulse_vanilla_arrow(
                                    proj.vx,
                                    proj.vz,
                                    i16::from(proj.bow_punch),
                                )
                            } else {
                                [0.0, 0.0, 0.0]
                            };
                            if play_hurt {
                                // Exact vanilla `EntityLivingBase.knockBack` (`EntityLivingBase.java:676-684`):
                                // base KB pushes away from the shooter's position; ONLY Punch uses arrow `(vx, vz)`!
                                let (ux, uz) = if let Some((ax, az)) = attacker_xz {
                                    knockback_unit_xz(p.x - ax, p.z - az, &mut world.rng)
                                } else {
                                    knockback_unit_xz(proj.vx, proj.vz, &mut world.rng)
                                };
                                let kx = pvx * 0.5 + ux * 0.4 + punch_imp[0];
                                let ky =
                                    (pvy * 0.5 + 0.4).min(0.4000000059604645) + punch_imp[1];
                                let kz = pvz * 0.5 + uz * 0.4 + punch_imp[2];
                                broadcast_dim(
                                    players,
                                    proj.dimension,
                                    &pkt_entity_velocity(peid, kx, ky, kz),
                                );
                            } else if proj.bow_punch > 0 {
                                broadcast_dim(
                                    players,
                                    proj.dimension,
                                    &pkt_entity_velocity(
                                        peid,
                                        pvx + punch_imp[0],
                                        pvy + punch_imp[1],
                                        pvz + punch_imp[2],
                                    ),
                                );
                            }
                        }
                    }

                    if proj.kind == ProjectileKind::Arrow && !arrow_was_hurt {
                        if let Some(shooter) = shooter_info {
                            world.projectile_shooters.insert(proj.entity_id, shooter);
                        }
                        bounce_arrow(&mut proj, world, players);
                        survivors.push(proj);
                        continue;
                    }
                    world.projectile_critical.remove(&proj.entity_id);
                    broadcast_dim(players, proj.dimension, &pkt_destroy_entities(&[proj.entity_id]));

                    if proj.kind == ProjectileKind::Snowball {
                        trigger_snowball_impact(&proj, safe_x, safe_y, safe_z, players);
                    } else if proj.kind == ProjectileKind::Egg {
                        trigger_egg_impact(&proj, safe_x, safe_y, safe_z, world, players, next_entity_id);
                    } else if proj.kind == ProjectileKind::Fireball && proj.bow_power > 0 {
                        // Vanilla `EntityLargeFireball.onImpact`: flaming explosion AFTER direct 6.0 hit!
                        let mob_griefing = world.gamerules.mob_griefing;
                        trigger_explosion_ex_in_dim(
                            proj.dimension,
                            safe_x,
                            safe_y,
                            safe_z,
                            f32::from(proj.bow_power),
                            mob_griefing,
                            mob_griefing,
                            world,
                            players,
                            next_entity_id,
                        );
                    } else if proj.kind == ProjectileKind::WitherSkull {
                        // Vanilla `EntityWitherSkull.onImpact`: explodes on entity/player hit too!
                        let is_blue = world.blue_wither_skulls.remove(&proj.entity_id);
                        trigger_explosion_full_in_dim(
                            proj.dimension,
                            safe_x,
                            safe_y,
                            safe_z,
                            1.0,
                            world.gamerules.mob_griefing,
                            false,
                            false,
                            is_blue,
                            world,
                            players,
                            next_entity_id,
                        );
                    }
                }
            }
            continue;
        }

        // Arrow hitting a solid block sticks (`in_ground = true`) instead of vanishing!
        // Vanilla `BlockTNT.onEntityCollidedWithBlock` (`BlockTNT.java:91-104`): flaming arrow ignites TNT (46)!
        // Vanilla `EntityArrow.java:294-315`: records `inTile`/`inData`, sets `arrowShake = 7`, clears `isCritical` (DW 16=0)!
        if hit && !hit_void && proj.kind == ProjectileKind::Arrow {
            let hit_block_state = world.get_block_in_dim(proj.dimension, hit_pos);
            if proj.bow_flame && (hit_block_state >> 4) == 46 {
                world.set_block_in_dim(proj.dimension, hit_pos, block_states::AIR);
                broadcast_dim(
                    players,
                    proj.dimension,
                    &pkt_block_change(hit_pos, block_states::AIR),
                );
                spawn_primed_tnt_in_dim(
                    proj.dimension,
                    hit_pos,
                    80,
                    world,
                    players,
                    next_entity_id,
                );
                on_block_changed_in_dim(proj.dimension, hit_pos, world, players, next_entity_id);
            }
            proj.x = safe_x;
            proj.y = safe_y;
            proj.z = safe_z;
            proj.vx = 0.0;
            proj.vy = 0.0;
            proj.vz = 0.0;
            proj.in_ground = true;
            proj.stuck_block = Some(hit_pos);
            proj.ticks_in_ground = 0;
            let stuck_state_now = world.get_block_in_dim(proj.dimension, hit_pos);
            world.projectile_arrow_shake.insert(proj.entity_id, 7);
            world
                .projectile_stuck_state
                .insert(proj.entity_id, stuck_state_now);
            if world.projectile_critical.remove(&proj.entity_id) {
                broadcast_dim(
                    players,
                    proj.dimension,
                    &pkt_entity_metadata_byte(proj.entity_id, 16, 0),
                );
            }
            // Vanilla `BlockButton.onEntityCollidedWithBlock`: arrow embedded in/adjacent to a Wooden Button (143) presses it!
            let safe_pos = BlockPos::new(floor_double(safe_x), floor_double(safe_y), floor_double(safe_z));
            for btn_pos in [hit_pos, safe_pos] {
                if (0..256).contains(&btn_pos.y) {
                    let block_state = world.get_block_in_dim(proj.dimension, btn_pos);
                    if (block_state >> 4) == 143 && (block_state & 8) == 0 {
                        let pressed = block_state | 8;
                        world.set_block_in_dim(proj.dimension, btn_pos, pressed);
                        broadcast_dim(players, proj.dimension, &pkt_block_change(btn_pos, pressed));
                        broadcast_sound_near(
                            players,
                            proj.dimension,
                            "random.click",
                            f64::from(btn_pos.x) + 0.5,
                            f64::from(btn_pos.y) + 0.5,
                            f64::from(btn_pos.z) + 0.5,
                            0.3,
                            0.6,
                        );
                        world.scheduled_updates.push(ScheduledBlockUpdate {
                            due_tick: world.world_age + 30,
                            priority: 0,
                            dimension: proj.dimension,
                            pos: btn_pos,
                            expected_block_id: 143,
                            new_state: block_state & !8,
                            click_sound: true,
                        });
                        propagate_redstone_in_dim(
                            proj.dimension,
                            btn_pos,
                            world,
                            players,
                            next_entity_id,
                        );
                        break;
                    }
                }
            }
            let bowhit_pitch = 1.2 / (world.rng.next_float() * 0.2 + 0.9);
            broadcast_sound_near(
                players,
                proj.dimension,
                "random.bowhit",
                proj.x,
                proj.y,
                proj.z,
                1.0,
                bowhit_pitch,
            );
            broadcast_dim(
                players,
                proj.dimension,
                &pkt_entity_teleport(proj.entity_id, proj.x, proj.y, proj.z, proj.yaw, proj.pitch, true),
            );
            broadcast_dim(
                players,
                proj.dimension,
                &pkt_entity_velocity(proj.entity_id, 0.0, 0.0, 0.0),
            );
            survivors.push(proj);
            continue;
        }

        if hit || proj.age_ticks >= 6000 || proj.y < -64.0 {
            let destroy_pkt = pkt_destroy_entities(&[proj.entity_id]);
            broadcast_dim(players, proj.dimension, &destroy_pkt);

            match proj.kind {
                ProjectileKind::EnderPearl if hit && !hit_void => {
                    trigger_ender_pearl_impact(&proj, safe_x, safe_y, safe_z, world, players, next_entity_id);
                }
                ProjectileKind::SplashPotion if hit && !hit_void => {
                    let shooter_eid = world.projectile_shooters.remove(&proj.entity_id).map(|(e, _)| e);
                    trigger_splash_potion_impact(&proj, hit_pos, safe_x, safe_y, safe_z, None, None, shooter_eid, world, players, next_entity_id);
                }
                ProjectileKind::ExpBottle if hit && !hit_void => {
                    trigger_exp_bottle_impact(&proj, hit_pos, safe_x, safe_y, safe_z, world, players, next_entity_id);
                }
                ProjectileKind::Snowball if hit && !hit_void => {
                    trigger_snowball_impact(&proj, safe_x, safe_y, safe_z, players);
                }
                ProjectileKind::Egg if hit && !hit_void => {
                    trigger_egg_impact(&proj, safe_x, safe_y, safe_z, world, players, next_entity_id);
                }
                ProjectileKind::Fireball if hit && !hit_void => {
                    if proj.bow_power > 0 {
                        // Vanilla `EntityLargeFireball.onImpact`: flaming explosion (`radius = explosionPower`, default 1.0)
                        let mob_griefing = world.gamerules.mob_griefing;
                        trigger_explosion_ex_in_dim(
                            proj.dimension,
                            safe_x,
                            safe_y,
                            safe_z,
                            f32::from(proj.bow_power),
                            mob_griefing,
                            mob_griefing,
                            world,
                            players,
                            next_entity_id,
                        );
                    } else {
                        // Vanilla `EntitySmallFireball.onImpact` (Blaze / Dispenser Fire Charge):
                        // ignite directly struck TNT, otherwise place Fire at impact air cell and schedule fire tick.
                        let struck_bp = BlockPos::new(
                            hit_pos.x,
                            hit_pos.y,
                            hit_pos.z,
                        );
                        let allow_fire = world.gamerules.mob_griefing
                            || !world.projectile_shooters.contains_key(&proj.entity_id);
                        if allow_fire
                            && (0..256).contains(&struck_bp.y)
                            && (world.get_block_in_dim(proj.dimension, struck_bp) >> 4) == 46
                        {
                            world.set_block_in_dim(proj.dimension, struck_bp, block_states::AIR);
                            broadcast_dim(
                                players,
                                proj.dimension,
                                &pkt_block_change(struck_bp, block_states::AIR),
                            );
                            spawn_primed_tnt_in_dim(
                                proj.dimension,
                                struck_bp,
                                80,
                                world,
                                players,
                                next_entity_id,
                            );
                            on_block_changed_in_dim(
                                proj.dimension,
                                struck_bp,
                                world,
                                players,
                                next_entity_id,
                            );
                        } else if allow_fire {
                            let fire_pos = BlockPos::new(
                                safe_x.floor() as i32,
                                safe_y.floor() as i32,
                                safe_z.floor() as i32,
                            );
                            // Exact vanilla `EntitySmallFireball.onImpact` (`EntitySmallFireball.java:46`):
                            // strictly `worldObj.isAirBlock(var2)` so fire is never placed inside water/lava!
                            if (0..256).contains(&fire_pos.y)
                                && (world.get_block_in_dim(proj.dimension, fire_pos) >> 4) == 0
                            {
                                world.set_block_in_dim(proj.dimension, fire_pos, 51 << 4);
                                broadcast_dim(
                                    players,
                                    proj.dimension,
                                    &pkt_block_change(fire_pos, 51 << 4),
                                );
                                schedule_fire_update_in_dim(proj.dimension, fire_pos, world);
                            }
                        }
                    }
                }
                ProjectileKind::WitherSkull if hit && !hit_void => {
                    let is_blue = world.blue_wither_skulls.remove(&proj.entity_id);
                    trigger_explosion_full_in_dim(
                        proj.dimension,
                        safe_x,
                        safe_y,
                        safe_z,
                        1.0,
                        world.gamerules.mob_griefing,
                        false,
                        false,
                        is_blue,
                        world,
                        players,
                        next_entity_id,
                    );
                }
                _ => {}
            }
            continue;
        }

        proj.x = safe_x;
        proj.y = safe_y;
        proj.z = safe_z;

        update_projectile_flight(&mut proj, world, players);
        survivors.push(proj);
    }

    // Apply any Large Fireball reflections triggered by player Arrows / Snowballs / Eggs this tick!
    for (fb_eid, (new_owner, nvx, nvy, nvz)) in pending_fireball_deflects {
        if let Some(fb) = survivors.iter_mut().find(|p| p.entity_id == fb_eid) {
            fb.owner_conn_id = new_owner;
            fb.vx = nvx;
            fb.vy = nvy;
            fb.vz = nvz;
            world.projectile_shooters.remove(&fb_eid);
            broadcast_dim(
                players,
                fb.dimension,
                &pkt_entity_velocity(fb_eid, nvx, nvy, nvz),
            );
        }
    }

    world.projectiles = survivors;
}
