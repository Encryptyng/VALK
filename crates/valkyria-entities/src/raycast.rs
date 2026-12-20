//! Exact Minecraft 1.8.9 entity raycasting (`EntityRenderer.getMouseOver` + `AxisAlignedBB.calculateIntercept`).

use glam::DVec3;
use valkyria_core::{Aabb, jmath};

#[cfg(test)]
use crate::entity::PROJECTILE_COLLISION_BORDER_SIZE;
use crate::store::EntityStore;

/// Vanilla 1.8.9 survival combat reach in blocks (`EntityRenderer.getMouseOver`).
pub const SURVIVAL_REACH: f64 = 3.0;

/// Vanilla 1.8.9 creative combat reach in blocks (`EntityRenderer.getMouseOver`).
pub const CREATIVE_REACH: f64 = 6.0;

/// Vanilla `Vec3.getIntermediateWith*Value` parallel-ray epsilon (`1.0E-7F` promoted to `f64`).
const INTERCEPT_EPS_SQ: f64 = 1.0000000116860974e-7;

/// Result of an entity raycast hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntityHit {
    pub entity_id: i32,
    pub hit_pos: [f64; 3],
    pub distance: f64,
}

/// Expand an `Aabb` symmetrically on all three axes by `amount` (`AxisAlignedBB.expand`).
#[inline]
pub fn expand_aabb(aabb: &Aabb, amount: f64) -> Aabb {
    Aabb::new(
        aabb.min_x - amount,
        aabb.min_y - amount,
        aabb.min_z - amount,
        aabb.max_x + amount,
        aabb.max_y + amount,
        aabb.max_z + amount,
    )
}

/// Strict interior test matching vanilla `AxisAlignedBB.isVecInside(Vec3)`.
#[inline]
pub fn is_vec_inside(aabb: &Aabb, p: [f64; 3]) -> bool {
    p[0] > aabb.min_x
        && p[0] < aabb.max_x
        && p[1] > aabb.min_y
        && p[1] < aabb.max_y
        && p[2] > aabb.min_z
        && p[2] < aabb.max_z
}

/// Compute vanilla 1.8.9 look direction unit vector from `(yaw, pitch)` in degrees,
/// matching `Entity.getVectorForRotation(float pitch, float yaw)`.
pub fn look_dir_from_yaw_pitch(yaw: f32, pitch: f32) -> [f64; 3] {
    const DEG_TO_RAD: f32 = 0.017453292; // (float)(Math.PI / 180.0)
    let f = jmath::cos(-yaw * DEG_TO_RAD - std::f32::consts::PI);
    let f1 = jmath::sin(-yaw * DEG_TO_RAD - std::f32::consts::PI);
    let f2 = -jmath::cos(-pitch * DEG_TO_RAD);
    let f3 = jmath::sin(-pitch * DEG_TO_RAD);
    [(f1 * f2) as f64, f3 as f64, (f * f2) as f64]
}

#[inline]
fn intermediate_with_x(start: DVec3, end: DVec3, x: f64) -> Option<DVec3> {
    let d = end - start;
    if d.x * d.x < INTERCEPT_EPS_SQ {
        return None;
    }
    let t = (x - start.x) / d.x;
    if (0.0..=1.0).contains(&t) {
        Some(start + d * t)
    } else {
        None
    }
}

#[inline]
fn intermediate_with_y(start: DVec3, end: DVec3, y: f64) -> Option<DVec3> {
    let d = end - start;
    if d.y * d.y < INTERCEPT_EPS_SQ {
        return None;
    }
    let t = (y - start.y) / d.y;
    if (0.0..=1.0).contains(&t) {
        Some(start + d * t)
    } else {
        None
    }
}

#[inline]
fn intermediate_with_z(start: DVec3, end: DVec3, z: f64) -> Option<DVec3> {
    let d = end - start;
    if d.z * d.z < INTERCEPT_EPS_SQ {
        return None;
    }
    let t = (z - start.z) / d.z;
    if (0.0..=1.0).contains(&t) {
        Some(start + d * t)
    } else {
        None
    }
}

/// Exact vanilla 1.8.9 segment-AABB intersection matching `AxisAlignedBB.calculateIntercept(Vec3, Vec3)`.
///
/// Returns the closest face intersection point along the segment `[start, end]`, or `None` if missed.
pub fn ray_aabb_intersect(start: [f64; 3], end: [f64; 3], aabb: &Aabb) -> Option<[f64; 3]> {
    let s = DVec3::from_array(start);
    let e = DVec3::from_array(end);

    let candidates = [
        intermediate_with_x(s, e, aabb.min_x)
            .filter(|v| v.y >= aabb.min_y && v.y <= aabb.max_y && v.z >= aabb.min_z && v.z <= aabb.max_z),
        intermediate_with_x(s, e, aabb.max_x)
            .filter(|v| v.y >= aabb.min_y && v.y <= aabb.max_y && v.z >= aabb.min_z && v.z <= aabb.max_z),
        intermediate_with_y(s, e, aabb.min_y)
            .filter(|v| v.x >= aabb.min_x && v.x <= aabb.max_x && v.z >= aabb.min_z && v.z <= aabb.max_z),
        intermediate_with_y(s, e, aabb.max_y)
            .filter(|v| v.x >= aabb.min_x && v.x <= aabb.max_x && v.z >= aabb.min_z && v.z <= aabb.max_z),
        intermediate_with_z(s, e, aabb.min_z)
            .filter(|v| v.x >= aabb.min_x && v.x <= aabb.max_x && v.y >= aabb.min_y && v.y <= aabb.max_y),
        intermediate_with_z(s, e, aabb.max_z)
            .filter(|v| v.x >= aabb.min_x && v.x <= aabb.max_x && v.y >= aabb.min_y && v.y <= aabb.max_y),
    ];

    let mut best: Option<(DVec3, f64)> = None;
    for candidate in candidates.into_iter().flatten() {
        let dist_sq = s.distance_squared(candidate);
        if best.is_none_or(|(_, best_sq)| dist_sq < best_sq) {
            best = Some((candidate, dist_sq));
        }
    }

    best.map(|(v, _)| v.to_array())
}

/// Exact vanilla 1.8.9 entity raycast matching `EntityRenderer.getMouseOver`.
///
/// - Skips `self_id` and non-collidable entities (`!entity.can_be_collided_with()`).
/// - Expands each entity AABB by `entity.collision_border_size()` (`0.1F` on every axis).
/// - Intersects the ray segment `[eye_pos, eye_pos + normalize(look_dir) * reach]`.
/// - Rejects hits farther than `reach` or occluded by a block at `block_hit_dist` (`dist >= block_hit_dist`).
/// - Returns the closest hit (breaking exact distance ties deterministically by lowest `entity_id`).
///
/// To pass a mounted vehicle entity ID matching vanilla `ridingEntity` semantics, use
/// [`raycast_entities_with_riding`].
pub fn raycast_entities(
    eye_pos: [f64; 3],
    look_dir: [f64; 3],
    reach: f64,
    block_hit_dist: f64,
    store: &EntityStore,
    self_id: i32,
) -> Option<EntityHit> {
    raycast_entities_with_riding(eye_pos, look_dir, reach, block_hit_dist, store, self_id, None)
}

/// Test helper skipping arbitrary entity IDs.
#[cfg(test)]
fn raycast_entities_skipping(
    eye_pos: [f64; 3],
    look_dir: [f64; 3],
    reach: f64,
    block_hit_dist: f64,
    store: &EntityStore,
    skip_entity_ids: &[i32],
) -> Option<EntityHit> {
    raycast_entities_impl(
        eye_pos,
        look_dir,
        reach,
        block_hit_dist,
        store,
        None,
        skip_entity_ids,
        None,
    )
}

/// Exact vanilla 1.8.9 `EntityRenderer.getMouseOver` (`EntityRenderer.java:359-387`) entity raycast
/// with explicit `riding_entity_id` handling:
/// - Skips `self_id` and non-collidable entities.
/// - Does NOT unconditionally skip `riding_entity_id`; instead follows vanilla lines 366-386 where
///   `ridingEntity` only wins via `isVecInside` or when `best_dist == 0.0` (never blocking closer targets).
pub fn raycast_entities_with_riding(
    eye_pos: [f64; 3],
    look_dir: [f64; 3],
    reach: f64,
    block_hit_dist: f64,
    store: &EntityStore,
    self_id: i32,
    riding_entity_id: Option<i32>,
) -> Option<EntityHit> {
    raycast_entities_impl(
        eye_pos,
        look_dir,
        reach,
        block_hit_dist,
        store,
        None,
        &[self_id],
        riding_entity_id,
    )
}

/// Exact vanilla 1.8.9 entity raycast restricting broad-phase testing to a pre-filtered list of
/// dense `EntityStore` indices (e.g. from a chunk spatial grid around `eye_pos`).
///
/// Produces bit-identical results and ascending entity-ID tie-breaking to
/// [`raycast_entities_with_riding`] whenever `candidate_dense_indices` is a superset of all
/// collidable entities within `reach` of `eye_pos`.
pub fn raycast_entities_with_riding_candidates(
    eye_pos: [f64; 3],
    look_dir: [f64; 3],
    reach: f64,
    block_hit_dist: f64,
    store: &EntityStore,
    candidate_dense_indices: &[u32],
    self_id: i32,
    riding_entity_id: Option<i32>,
) -> Option<EntityHit> {
    raycast_entities_impl(
        eye_pos,
        look_dir,
        reach,
        block_hit_dist,
        store,
        Some(candidate_dense_indices),
        &[self_id],
        riding_entity_id,
    )
}

fn raycast_entities_impl<'a>(
    eye_pos: [f64; 3],
    look_dir: [f64; 3],
    reach: f64,
    block_hit_dist: f64,
    store: &'a EntityStore,
    candidate_dense_indices: Option<&[u32]>,
    skip_entity_ids: &[i32],
    riding_entity_id: Option<i32>,
) -> Option<EntityHit> {
    if reach < 0.0 || block_hit_dist < 0.0 {
        return None;
    }

    let eye = DVec3::from_array(eye_pos);
    let raw_dir = DVec3::from_array(look_dir);
    let dir_len = raw_dir.length();
    if dir_len < 1.0e-12 {
        return None;
    }
    let dir = raw_dir / dir_len;
    let end = (eye + dir * reach).to_array();

    // Exact AABB broad-phase + zero-alloc stack candidate buffer (typically 0–4 entities within
    // `reach`, avoiding per-frame heap `Vec` allocation + sorting across 480+ distant lobby entities!)
    // while preserving 100% deterministic ascending entity-ID tie-breaking.
    let mut stack_buf: [(i32, Option<&crate::TrackedEntity>); 16] = [(0, None); 16];
    let mut stack_len = 0usize;
    let mut spill_vec: Vec<(i32, &crate::TrackedEntity)> = Vec::new();
    let mut push_candidate = |entity: &'a crate::TrackedEntity| {
        let id = entity.id;
        if !entity.is_raycast_candidate() || skip_entity_ids.contains(&id) {
            return;
        }
        // The last tail segment extends half a block past the parent and
        // can be above/below it when the dragon is climbing or diving.
        let multipart = entity.dragon.is_some();
        let max_horiz = reach + f64::from(entity.width) * 0.5 + if multipart { 1.0 } else { 0.5 };
        if (entity.x - eye_pos[0]).abs() > max_horiz || (entity.z - eye_pos[2]).abs() > max_horiz {
            return;
        }
        if !multipart && (eye_pos[1] + reach < entity.y - 0.5
            || eye_pos[1] - reach > entity.y + f64::from(entity.height) + 0.5)
        {
            return;
        }
        if spill_vec.is_empty() && stack_len < stack_buf.len() {
            stack_buf[stack_len] = (id, Some(entity));
            stack_len += 1;
        } else {
            if spill_vec.is_empty() {
                spill_vec.reserve(stack_len + 8);
                for &(sid, sent) in &stack_buf[..stack_len] {
                    if let Some(e) = sent {
                        spill_vec.push((sid, e));
                    }
                }
            }
            spill_vec.push((id, entity));
        }
    };
    if let Some(indices) = candidate_dense_indices {
        let dense = store.dense_slice();
        for &idx in indices {
            if let Some(entity) = dense.get(idx as usize) {
                push_candidate(entity);
            }
        }
    } else {
        for entity in store.dense_slice() {
            push_candidate(entity);
        }
    }
    if spill_vec.is_empty() && stack_len == 0 {
        return None;
    }

    let mut best_hit: Option<EntityHit> = None;
    let mut best_dist = block_hit_dist;

    let mut test_box = |id: i32, bounds: &Aabb, border: f64| {
        let expanded = expand_aabb(bounds, border);
        let intercept = ray_aabb_intersect(eye_pos, end, &expanded);

        // Exact vanilla 1.8.9 `EntityRenderer.getMouseOver` (lines 366-386):
        // - `isVecInside(eye)` sets `best_dist = 0.0` whenever `best_dist >= 0.0`.
        // - A later non-zero intercept overwrites when `dist < best_dist || best_dist == 0.0`,
        //   except `ridingEntity` which only assigns when `best_dist == 0.0` without updating `best_dist`.
        if is_vec_inside(&expanded, eye_pos) {
            if best_dist >= 0.0 {
                let hit_pos = intercept.unwrap_or(eye_pos);
                best_dist = 0.0;
                best_hit = Some(EntityHit {
                    entity_id: id,
                    hit_pos,
                    distance: 0.0,
                });
            }
        } else if let Some(hit_pos) = intercept {
            let dist = eye.distance(DVec3::from_array(hit_pos));
            if dist <= reach && dist < block_hit_dist && (dist < best_dist || best_dist == 0.0) {
                if riding_entity_id == Some(id) {
                    if best_dist == 0.0 {
                        best_hit = Some(EntityHit {
                            entity_id: id,
                            hit_pos,
                            distance: dist,
                        });
                    }
                } else {
                    best_dist = dist;
                    best_hit = Some(EntityHit {
                        entity_id: id,
                        hit_pos,
                        distance: dist,
                    });
                }
            }
        }
    };

    let mut test_entity = |id: i32, entity: &crate::TrackedEntity| {
        if let Some(parts) = entity.dragon_part_boxes() {
            for (index, bounds) in parts.iter().enumerate() {
                let Some(part_id) = id.checked_add(index as i32 + 1) else {
                    continue;
                };
                // A server assigning an overlapping real ID must never
                // receive an attack on that unrelated entity.
                if skip_entity_ids.contains(&part_id) || store.get(part_id).is_some() {
                    continue;
                }
                test_box(part_id, bounds, f64::from(crate::COLLISION_BORDER_SIZE));
            }
        } else {
            test_box(id, &entity.bounding_box(), f64::from(entity.collision_border_size()));
        }
    };

    if spill_vec.is_empty() {
        let slice = &mut stack_buf[..stack_len];
        if stack_len > 1 {
            slice.sort_unstable_by_key(|&(id, _)| id);
        }
        for &(id, ent_opt) in slice.iter() {
            if let Some(entity) = ent_opt {
                test_entity(id, entity);
            }
        }
    } else {
        spill_vec.sort_unstable_by_key(|&(id, _)| id);
        for (id, entity) in spill_vec {
            test_entity(id, entity);
        }
    }

    best_hit
}

/// Exact vanilla 1.8.9 entity raycast using render-interpolated entity positions for `partial_ticks`
/// in `[0.0, 1.0]`, matching `EntityRenderer.getMouseOver(float partialTicks)`.
#[cfg(test)]
fn raycast_entities_at_partial_ticks(
    eye_pos: [f64; 3],
    look_dir: [f64; 3],
    reach: f64,
    block_hit_dist: f64,
    store: &EntityStore,
    skip_entity_ids: &[i32],
    partial_ticks: f32,
) -> Option<EntityHit> {
    if reach < 0.0 || block_hit_dist < 0.0 {
        return None;
    }

    let eye = DVec3::from_array(eye_pos);
    let raw_dir = DVec3::from_array(look_dir);
    let dir_len = raw_dir.length();
    if dir_len < 1.0e-12 {
        return None;
    }
    let dir = raw_dir / dir_len;
    let end = (eye + dir * reach).to_array();

    let mut stack_buf: [(i32, Option<&crate::TrackedEntity>); 16] = [(0, None); 16];
    let mut stack_len = 0usize;
    let mut spill_vec: Vec<(i32, &crate::TrackedEntity)> = Vec::new();
    for (&id, entity) in store.iter() {
        if !entity.can_be_collided_with() || skip_entity_ids.contains(&id) {
            continue;
        }
        let max_horiz = reach + f64::from(entity.width) * 0.5 + 0.5;
        let min_x = entity.prev_x.min(entity.x);
        let max_x = entity.prev_x.max(entity.x);
        if eye_pos[0] + max_horiz < min_x || eye_pos[0] - max_horiz > max_x {
            continue;
        }
        let min_z = entity.prev_z.min(entity.z);
        let max_z = entity.prev_z.max(entity.z);
        if eye_pos[2] + max_horiz < min_z || eye_pos[2] - max_horiz > max_z {
            continue;
        }
        let min_y = entity.prev_y.min(entity.y);
        let max_y = entity.prev_y.max(entity.y);
        if eye_pos[1] + reach < min_y - 0.5
            || eye_pos[1] - reach > max_y + f64::from(entity.height) + 0.5
        {
            continue;
        }
        if spill_vec.is_empty() && stack_len < stack_buf.len() {
            stack_buf[stack_len] = (id, Some(entity));
            stack_len += 1;
        } else {
            if spill_vec.is_empty() {
                spill_vec.reserve(stack_len + 8);
                for &(sid, sent) in &stack_buf[..stack_len] {
                    if let Some(e) = sent {
                        spill_vec.push((sid, e));
                    }
                }
            }
            spill_vec.push((id, entity));
        }
    }
    if spill_vec.is_empty() && stack_len == 0 {
        return None;
    }

    let mut best_hit: Option<EntityHit> = None;
    let mut best_dist = block_hit_dist;

    let mut test_entity = |id: i32, entity: &crate::TrackedEntity| {
        let border = entity.collision_border_size() as f64;
        let pos = entity.interpolated_pos(partial_ticks);
        let expanded = expand_aabb(&entity.bounding_box_at(pos), border);
        let intercept = ray_aabb_intersect(eye_pos, end, &expanded);

        if is_vec_inside(&expanded, eye_pos) {
            if best_dist >= 0.0 {
                let hit_pos = intercept.unwrap_or(eye_pos);
                best_dist = 0.0;
                best_hit = Some(EntityHit {
                    entity_id: id,
                    hit_pos,
                    distance: 0.0,
                });
            }
        } else if let Some(hit_pos) = intercept {
            let dist = eye.distance(DVec3::from_array(hit_pos));
            if dist <= reach && dist < block_hit_dist && (dist < best_dist || best_dist == 0.0) {
                best_dist = dist;
                best_hit = Some(EntityHit {
                    entity_id: id,
                    hit_pos,
                    distance: dist,
                });
            }
        }
    };

    if spill_vec.is_empty() {
        let slice = &mut stack_buf[..stack_len];
        if stack_len > 1 {
            slice.sort_unstable_by_key(|&(id, _)| id);
        }
        for &(id, ent_opt) in slice.iter() {
            if let Some(entity) = ent_opt {
                test_entity(id, entity);
            }
        }
    } else {
        spill_vec.sort_unstable_by_key(|&(id, _)| id);
        for (id, entity) in spill_vec {
            test_entity(id, entity);
        }
    }

    best_hit
}

/// Exact vanilla 1.8.9 projectile-vs-entity segment raycast matching `EntityArrow.onUpdate`,
/// `EntityThrowable.onUpdate`, `EntityFireball.onUpdate`, and `EntityFishHook.onUpdate`.
///
/// Expands every collidable candidate entity's AABB by exact vanilla `0.3F`
/// (`PROJECTILE_COLLISION_BORDER_SIZE`), skips `projectile_id`, skips `shooter_id` while
/// `ticks_in_air < min_shooter_ticks` (`5` for arrows/throwables/fishhook, `25` for fireballs),
/// and returns the closest hit along segment `[start, end]`.
#[cfg(test)]
fn raycast_projectile_hit(
    start: [f64; 3],
    end: [f64; 3],
    store: &EntityStore,
    projectile_id: i32,
    shooter_id: Option<i32>,
    ticks_in_air: u32,
    min_shooter_ticks: u32,
) -> Option<EntityHit> {
    let s = DVec3::from_array(start);
    let border = PROJECTILE_COLLISION_BORDER_SIZE as f64;
    let mut best_hit: Option<EntityHit> = None;
    let mut best_dist_sq = f64::INFINITY;

    for (&id, entity) in store.iter() {
        if id == projectile_id || !entity.can_be_collided_with() {
            continue;
        }
        if shooter_id == Some(id) && ticks_in_air < min_shooter_ticks {
            continue;
        }

        let expanded = expand_aabb(&entity.bounding_box(), border);
        if let Some(hit_pos) = ray_aabb_intersect(start, end, &expanded) {
            let dist_sq = s.distance_squared(DVec3::from_array(hit_pos));
            let is_better = match best_hit {
                None => true,
                Some(prev) => dist_sq < best_dist_sq || (dist_sq == best_dist_sq && id < prev.entity_id),
            };
            if is_better {
                best_dist_sq = dist_sq;
                best_hit = Some(EntityHit {
                    entity_id: id,
                    hit_pos,
                    distance: dist_sq.sqrt(),
                });
            }
        }
    }

    best_hit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::FIXED_POINT_SCALE;

    fn to_fixed(v: f64) -> i32 {
        (v * FIXED_POINT_SCALE).round() as i32
    }

    #[test]
    fn raycast_applies_exact_0_1_collision_border_expansion() {
        let mut store = EntityStore::new();
        // Player at (0.0, 0.0, 2.0): base AABB is x in [-0.3, +0.3], y in [0.0, 1.8], z in [1.7, 2.3].
        // With 1.8.9 0.1F collision border: x in [-0.4, +0.4], y in [-0.1, 1.9], z in [1.6, 2.4].
        store.spawn_player(2, [2u8; 16], "Enemy".into(), 0, 0, to_fixed(2.0), 0, 0);

        // Outside base AABB (0.3) but inside expanded border (0.4): MUST HIT!
        let hit = raycast_entities([0.39, 1.0, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &store, 1)
            .expect("ray at x=0.39 must hit 0.1 collision border");
        assert_eq!(hit.entity_id, 2);
        assert!((hit.distance - 1.6).abs() < 1e-5);
        assert!((hit.hit_pos[2] - 1.6).abs() < 1e-5);

        // Outside expanded border (0.4): MUST MISS!
        assert!(
            raycast_entities([0.41, 1.0, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &store, 1)
                .is_none()
        );

        // Vertical top border (1.8 + 0.1 = 1.9) and bottom border (0.0 - 0.1 = -0.1)
        assert!(
            raycast_entities([0.0, 1.89, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &store, 1)
                .is_some()
        );
        assert!(
            raycast_entities([0.0, 1.91, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &store, 1)
                .is_none()
        );
        assert!(
            raycast_entities([0.0, -0.09, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &store, 1)
                .is_some()
        );
        assert!(
            raycast_entities([0.0, -0.11, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &store, 1)
                .is_none()
        );
    }

    #[test]
    fn raycast_enforces_exact_3_0_reach_cutoff_and_block_occlusion() {
        let mut store = EntityStore::new();
        // Player at z = 3.375 (108/32): expanded front face is at 3.375 - 0.4 = 2.975 <= 3.0 -> HIT
        store.spawn_player(10, [10u8; 16], "InReach".into(), 0, 0, 108, 0, 0);
        let hit = raycast_entities([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, 4.5, &store, 1)
            .expect("entity front face at 2.975 must hit within 3.0 reach");
        assert_eq!(hit.entity_id, 10);
        assert!((hit.distance - 2.975).abs() < 1e-5);

        // Same entity occluded by a block at distance 2.5 -> MISS
        assert!(
            raycast_entities([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, 2.5, &store, 1)
                .is_none()
        );

        // Move entity to z = 3.4375 (110/32): expanded front face is at 3.4375 - 0.4 = 3.0375 > 3.0 -> MISS
        store.destroy_entities(&[10]);
        store.spawn_player(11, [11u8; 16], "OutOfReach".into(), 0, 0, 110, 0, 0);
        assert!(
            raycast_entities([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, 4.5, &store, 1)
                .is_none()
        );
        // Same entity IS hittable with creative 6.0 reach
        let creative_hit =
            raycast_entities([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], CREATIVE_REACH, 6.0, &store, 1)
                .expect("entity at 3.0375 must hit with 6.0 creative reach");
        assert_eq!(creative_hit.entity_id, 11);
    }

    #[test]
    fn raycast_picks_closest_skips_self_and_non_collidable_and_handles_inside() {
        let mut store = EntityStore::new();
        // Local player at origin
        store.spawn_player(1, [1u8; 16], "Self".into(), 0, 0, 0, 0, 0);
        // Dropped item directly in front (non-collidable, must be ignored)
        store.spawn_object(5, 2, 0, to_fixed(1.0), to_fixed(1.0), 0, 0, 0, 0, 0);
        // Farther player at z = 2.5
        store.spawn_player(20, [20u8; 16], "Far".into(), 0, 0, to_fixed(2.5), 0, 0);
        // Closer mob at z = 2.0
        store.spawn_mob(15, 54, 0, 0, to_fixed(2.0), 0, 0, 0, 0, 0, 0);

        let hit = raycast_entities([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &store, 1)
            .expect("should hit closest collidable entity");
        assert_eq!(hit.entity_id, 15);
        assert!((hit.distance - 1.6).abs() < 1e-5);

        // Eye strictly inside entity 15's expanded AABB looking away from entity 20 returns distance 0.0
        let inside_hit =
            raycast_entities([0.0, 1.0, 2.0], [0.0, 0.0, -1.0], SURVIVAL_REACH, f64::INFINITY, &store, 1)
                .expect("eye inside AABB must hit");
        assert_eq!(inside_hit.entity_id, 15);
        assert_eq!(inside_hit.distance, 0.0);

        // Looking +Z from inside entity 15 (id=15 -> best_dist=0.0) toward later entity 20 (z=2.5, dist=0.1):
        // vanilla `EntityRenderer.java:374` (`var22 < var15 || var15 == 0.0`) lets entity 20 overwrite!
        let overwrite_hit =
            raycast_entities([0.0, 1.0, 2.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &store, 1)
                .expect("later non-zero hit must overwrite best_dist == 0.0");
        assert_eq!(overwrite_hit.entity_id, 20);
        assert!((overwrite_hit.distance - 0.1).abs() < 1e-5);
    }

    #[test]
    fn look_dir_cardinals_match_189_axes() {
        // Vanilla 1.8.9: yaw=0 -> +Z (South), yaw=90 -> -X (West), yaw=180 -> -Z (North), yaw=-90 -> +X (East)
        let south = look_dir_from_yaw_pitch(0.0, 0.0);
        assert!(south[0].abs() < 1e-3 && south[1].abs() < 1e-3 && (south[2] - 1.0).abs() < 1e-3);

        let west = look_dir_from_yaw_pitch(90.0, 0.0);
        assert!((west[0] + 1.0).abs() < 1e-3 && west[1].abs() < 1e-3 && west[2].abs() < 1e-3);

        let up = look_dir_from_yaw_pitch(0.0, -90.0);
        assert!(up[0].abs() < 1e-3 && (up[1] - 1.0).abs() < 1e-3 && up[2].abs() < 1e-3);
    }

    #[test]
    fn raycast_respects_vanilla_object_borders_and_collidability() {
        let mut store = EntityStore::new();
        // LargeFireball (63) at z=2.0: 1.0x1.0 box + 1.0F border -> x in [-1.5, +1.5]
        store.spawn_object(100, 63, 0, 0, to_fixed(2.0), 0, 0, 0, 0, 0);
        let hit = raycast_entities([1.4, 0.5, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &store, 1)
            .expect("LargeFireball must use 1.0F collision border");
        assert_eq!(hit.entity_id, 100);

        // SmallFireball (64) and WitherSkull (66) return canBeCollidedWith() == false in 1.8.9
        let mut non_collidable = EntityStore::new();
        non_collidable.spawn_object(101, 64, 0, 0, to_fixed(2.0), 0, 0, 0, 0, 0);
        non_collidable.spawn_object(102, 66, 0, 0, to_fixed(2.0), 0, 0, 0, 0, 0);
        assert!(
            raycast_entities([0.0, 0.1, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &non_collidable, 1)
                .is_none()
        );

        // ItemFrame (71) has 0.0F collision border and vanilla 12x12 px wall-aligned hanging AABB
        // centered at (0.5, 0.5, 2.03125) -> x in [0.125, 0.875], y in [0.125, 0.875], z in [2.0, 2.0625].
        let mut frame_store = EntityStore::new();
        frame_store.spawn_object(103, 71, 0, 0, to_fixed(2.0), 0, 0, 0, 0, 0);
        assert!(
            raycast_entities([0.86, 0.50, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &frame_store, 1)
                .is_some()
        );
        assert!(
            raycast_entities([0.90, 0.50, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &frame_store, 1)
                .is_none()
        );

        // Marker ArmorStand (78 with 0x0 size) is non-collidable
        let mut marker_store = EntityStore::new();
        marker_store.spawn_object(104, 78, 0, 0, to_fixed(2.0), 0, 0, 0, 0, 0);
        marker_store.sync_dimensions(104, 0.0, 0.0);
        assert!(
            raycast_entities([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], SURVIVAL_REACH, f64::INFINITY, &marker_store, 1)
                .is_none()
        );
    }

    #[test]
    fn raycast_skipping_ignores_self_and_mounted_vehicle_and_creative_reach_6_0() {
        let mut store = EntityStore::new();
        // Local player (id=1) riding a Horse (id=4, 1.4x1.6) right around the player's position
        store.spawn_player(1, [1u8; 16], "Rider".into(), 0, to_fixed(0.5), 0, 0, 0);
        // Enemy player (id=3) at z = 2.5 (expanded front face at 2.1)
        store.spawn_player(3, [3u8; 16], "Target".into(), 0, 0, to_fixed(2.5), 0, 0);
        store.spawn_mob(4, 100, 0, 0, 0, 0, 0, 0, 0, 0, 0);

        // Without skipping the mount, raycast hits the horse (id=4) at distance 0.0
        let hit_mount = raycast_entities(
            [0.0, 1.2, 0.0],
            [0.0, 0.0, 1.0],
            SURVIVAL_REACH,
            f64::INFINITY,
            &store,
            1,
        )
        .expect("without skipping mount, mount is hit");
        assert_eq!(hit_mount.entity_id, 4);

        // With raycast_entities_skipping(&[self_id, mounted_vehicle_id]), skips both and hits enemy (id=3)
        let hit_enemy = raycast_entities_skipping(
            [0.0, 1.2, 0.0],
            [0.0, 0.0, 1.0],
            SURVIVAL_REACH,
            f64::INFINITY,
            &store,
            &[1, 4],
        )
        .expect("skipping self and mount must hit enemy behind mount");
        assert_eq!(hit_enemy.entity_id, 3);
        assert!((hit_enemy.distance - 2.1).abs() < 1e-5);

        // Creative reach (6.0) with block_hit_dist = 6.0 (no block hit within 5.0):
        // Entity at z = 5.9 (188.8 -> 189/32 = 5.90625), expanded front face at 5.50625 (< 6.0) -> HIT
        let mut creative_store = EntityStore::new();
        creative_store.spawn_player(20, [20u8; 16], "MidCreative".into(), 0, 0, 189, 0, 0);
        let hit_5_5 = raycast_entities_skipping(
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            CREATIVE_REACH,
            CREATIVE_REACH,
            &creative_store,
            &[1],
        )
        .expect("entity at 5.50625 must hit in Creative with block_hit_dist = 6.0");
        assert_eq!(hit_5_5.entity_id, 20);
        assert!((hit_5_5.distance - (189.0 / 32.0 - 0.4)).abs() < 1e-5);

        // Same entity IS occluded if a block was hit at 5.0
        assert!(
            raycast_entities_skipping(
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                CREATIVE_REACH,
                5.0,
                &creative_store,
                &[1],
            )
            .is_none()
        );

        // Entity whose expanded front face is at exact 6.0 (center at z = 6.4):
        // Vanilla strict `< block_hit_dist` rejects at block_hit_dist == 6.0, accepts when block_hit_dist == INFINITY
        let mut edge_store = EntityStore::new();
        // z = 6.4 = 204.8 -> use exact 6.4 via entity position adjustment:
        // Use z = 6.375 (204/32): front face = 5.975 < 6.0 -> HIT; z = 6.4375 (206/32): front face = 6.0375 > 6.0 -> MISS
        edge_store.spawn_player(21, [21u8; 16], "JustInside6".into(), 0, 0, 204, 0, 0);
        assert_eq!(
            raycast_entities_skipping(
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                CREATIVE_REACH,
                CREATIVE_REACH,
                &edge_store,
                &[1],
            )
            .map(|h| h.entity_id),
            Some(21)
        );
        edge_store.destroy_entities(&[21]);
        edge_store.spawn_player(22, [22u8; 16], "Beyond6".into(), 0, 0, 206, 0, 0);
        assert!(
            raycast_entities_skipping(
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                CREATIVE_REACH,
                CREATIVE_REACH,
                &edge_store,
                &[1],
            )
            .is_none()
        );
    }

    #[test]
    fn raycast_skips_dead_and_spectator_entities_and_supports_projectile_0_3_border() {
        let mut store = EntityStore::new();
        // Dead zombie at z = 1.5 -> must be skipped!
        let dead_z = store.spawn_mob(10, 54, 0, 0, to_fixed(1.5), 0, 0, 0, 0, 0, 0);
        dead_z.is_dead = true;
        // Spectator player at z = 1.8 -> must be skipped!
        let spec = store.spawn_player(11, [11u8; 16], "Spec".into(), 0, 0, to_fixed(1.8), 0, 0);
        spec.is_spectator = true;
        // Alive player behind them at z = 2.2 -> MUST HIT!
        store.spawn_player(12, [12u8; 16], "Alive".into(), 0, 0, to_fixed(2.2), 0, 0);

        let hit = raycast_entities(
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            SURVIVAL_REACH,
            f64::INFINITY,
            &store,
            1,
        )
        .expect("alive target behind dead/spectator entities must be hit");
        assert_eq!(hit.entity_id, 12);

        // Projectile raycast uses exact 0.3F expansion (player half-width 0.3 + 0.3 = 0.6 -> x=0.59 hits, 0.61 misses)
        let proj_hit = raycast_projectile_hit(
            [0.59, 1.0, 0.0],
            [0.59, 1.0, 3.0],
            &store,
            99,
            Some(1),
            0,
            5,
        )
        .expect("projectile at x=0.59 must hit 0.3F expanded border");
        assert_eq!(proj_hit.entity_id, 12);
        assert!(
            raycast_projectile_hit([0.61, 1.0, 0.0], [0.61, 1.0, 3.0], &store, 99, Some(1), 0, 5)
                .is_none()
        );
        // Shooter skipped while ticks_in_air < 5, hittable at ticks_in_air >= 5
        assert!(
            raycast_projectile_hit([0.0, 1.0, 0.0], [0.0, 1.0, 3.0], &store, 99, Some(12), 4, 5)
                .is_none()
        );
        assert_eq!(
            raycast_projectile_hit([0.0, 1.0, 0.0], [0.0, 1.0, 3.0], &store, 99, Some(12), 5, 5)
                .map(|h| h.entity_id),
            Some(12)
        );
    }

    #[test]
    fn raycast_is_vec_inside_zero_dist_overwritten_by_later_nonzero_hit_189() {
        let mut store = EntityStore::new();
        // Entity 10 surrounds the eye at origin (isVecInside -> dist = 0.0)
        store.spawn_mob(10, 54, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        // Entity 20 stands ahead at z = 2.0 (expanded front face at z = 1.6)
        store.spawn_player(20, [20u8; 16], "Ahead".into(), 0, 0, to_fixed(2.0), 0, 0);

        // Vanilla EntityRenderer.java:374 (`var22 < var15 || var15 == 0.0`):
        // entity 20 overwrites entity 10's 0.0 hit when not occluded by a block
        let hit = raycast_entities(
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            SURVIVAL_REACH,
            f64::INFINITY,
            &store,
            1,
        )
        .expect("entity 20 must overwrite entity 10's 0.0 hit");
        assert_eq!(hit.entity_id, 20);
        assert!((hit.distance - 1.6).abs() < 1e-5);

        // Same via partial_ticks variant
        let hit_pt = raycast_entities_at_partial_ticks(
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            SURVIVAL_REACH,
            f64::INFINITY,
            &store,
            &[1],
            1.0,
        )
        .expect("partial_ticks raycast must also apply 0.0 overwrite rule");
        assert_eq!(hit_pt.entity_id, 20);

        // When a block at dist=1.5 occludes entity 20 (dist=1.6), entity 20 is rejected and entity 10 wins at 0.0
        let occluded = raycast_entities(
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            SURVIVAL_REACH,
            1.5,
            &store,
            1,
        )
        .expect("occluded ahead entity must leave inside entity 10");
        assert_eq!(occluded.entity_id, 10);
        assert_eq!(occluded.distance, 0.0);
    }

    #[test]
    fn raycast_with_riding_matches_vanilla_entity_renderer_366_386() {
        let mut store = EntityStore::new();
        // Local player (id=1) riding a Horse (id=4, y=0..1.6, expanded y=-0.1..1.7)
        store.spawn_player(1, [1u8; 16], "Rider".into(), 0, to_fixed(1.2), 0, 0, 0);
        store.spawn_mob(4, 100, 0, 0, 0, 0, 0, 0, 0, 0, 0);

        // Case A: Real rider eye height (y=2.82, outside horse AABB) looking straight down at mount ->
        // `var18 == ridingEntity` and `best_dist != 0.0`, so mount is NOT hit!
        assert!(
            raycast_entities_with_riding(
                [0.0, 2.82, 0.0],
                [0.0, -1.0, 0.0],
                SURVIVAL_REACH,
                f64::INFINITY,
                &store,
                1,
                Some(4),
            )
            .is_none(),
            "looking down at own riding mount from rider eye height must not hit mount"
        );

        // Case B: eye inside mount expanded AABB (y=1.5) -> isVecInside hits mount (id=4) at dist=0.0,
        // and a subsequent enemy (id=5) ahead at z=2.0 overwrites best_dist == 0.0!
        let hit_mount_inside = raycast_entities_with_riding(
            [0.0, 1.5, 0.0],
            [0.0, -1.0, 0.0],
            SURVIVAL_REACH,
            f64::INFINITY,
            &store,
            1,
            Some(4),
        )
        .expect("riding mount is still hittable via isVecInside when eye is inside its AABB");
        assert_eq!(hit_mount_inside.entity_id, 4);
        assert_eq!(hit_mount_inside.distance, 0.0);

        store.spawn_player(5, [5u8; 16], "Enemy".into(), 0, 0, to_fixed(2.0), 0, 0);
        let hit_enemy = raycast_entities_with_riding(
            [0.0, 1.5, 0.0],
            [0.0, 0.0, 1.0],
            SURVIVAL_REACH,
            f64::INFINITY,
            &store,
            1,
            Some(4),
        )
        .expect("later enemy ahead must overwrite 0.0 hit on riding mount");
        assert_eq!(hit_enemy.entity_id, 5);
        assert!((hit_enemy.distance - 1.6).abs() < 1e-5);

        // Case C: eye OUTSIDE horse AABB (y=2.2) looking down through horse (id=4) at enemy (id=5) below:
        // Horse is riding_entity_id, best_dist = INFINITY != 0.0 -> horse does NOT take hit or block enemy
        let mut store2 = EntityStore::new();
        store2.spawn_mob(4, 100, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        store2.spawn_player(5, [5u8; 16], "Below".into(), 0, to_fixed(-2.0), 0, 0, 0);
        let hit_through_mount = raycast_entities_with_riding(
            [0.0, 2.2, 0.0],
            [0.0, -1.0, 0.0],
            CREATIVE_REACH,
            f64::INFINITY,
            &store2,
            1,
            Some(4),
        )
        .expect("riding mount outside eye must not block enemy behind it");
        assert_eq!(hit_through_mount.entity_id, 5);
    }
}

