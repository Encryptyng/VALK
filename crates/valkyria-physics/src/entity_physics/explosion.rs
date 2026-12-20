//! Block density, ray traversal and explosion results.

use super::{BlockPos, EntityAabb, JavaRandom, Vec3d, floor_double, sqrt_double};
use std::collections::BTreeSet;

/// Explosion ray grid side length (`16`, giving `16^3 - 14^3 = 1352` perimeter rays).
pub const EXPLOSION_GRID_SIZE: i32 = 16;
/// Total number of perimeter rays cast by `Explosion.doExplosionA` (`1352`).
pub const EXPLOSION_RAY_COUNT: usize = 1352;
/// Ray step length (`0.3F` widened to `f64`).
pub const EXPLOSION_RAY_STEP: f64 = 0.30000001192092896;
/// Per-step free-space ray attenuation (`0.3F * 0.75F = 0.22500001F`).
pub const EXPLOSION_STEP_ATTENUATION: f32 = 0.22500001;

// Vanilla 1.8.9 `Block.blockResistance` values (`setResistance(r)` -> `r * 3.0`,
// `setHardness(h)` -> `max(res, h * 5.0)`; divided by `5.0` in `getExplosionResistance`).
/// Dirt / Grass block `blockResistance` (`0.5 * 5.0 = 2.5`).
pub const BLAST_RESISTANCE_DIRT: f32 = 2.5;
/// Wooden planks `blockResistance` (`5.0 * 3.0 = 15.0`).
pub const BLAST_RESISTANCE_PLANKS: f32 = 15.0;
/// Stone / Cobblestone `blockResistance` (`10.0 * 3.0 = 30.0`).
pub const BLAST_RESISTANCE_STONE: f32 = 30.0;
/// End Stone `blockResistance` (`15.0 * 3.0 = 45.0`).
pub const BLAST_RESISTANCE_END_STONE: f32 = 45.0;
/// Water / Lava `blockResistance` (`100.0 * 5.0 = 500.0`).
pub const BLAST_RESISTANCE_LIQUID: f32 = 500.0;
/// Obsidian `blockResistance` (`2000.0 * 3.0 = 6000.0`).
pub const BLAST_RESISTANCE_OBSIDIAN: f32 = 6000.0;
/// Bedrock `blockResistance` (`6000000.0 * 3.0 = 18000000.0`).
pub const BLAST_RESISTANCE_BEDROCK: f32 = 18_000_000.0;
/// Read-only world interface required by [`compute_explosion`] and [`get_block_density`].
pub trait ExplosionWorld {
    /// Returns `Some(block_resistance)` for non-air blocks (`Block.blockResistance`, e.g.,
    /// Stone `30.0`, Water `500.0`, Obsidian `6000.0`, Bedrock `18_000_000.0`), or `None` for air.
    ///
    /// Matches `Explosion.doExplosionA` lines 82-87 where `Block.getExplosionResistance` divides
    /// `blockResistance` by `5.0F` and subtracts `((resistance / 5.0) + 0.3) * 0.3`.
    fn block_blast_resistance(&self, x: i32, y: i32, z: i32) -> Option<f32>;

    /// Optional entity-specific verification (`Entity.verifyExplosion`), defaulting to `true`.
    fn verify_explosion_block(&self, x: i32, y: i32, z: i32, remaining_power: f32) -> bool {
        let _ = (x, y, z, remaining_power);
        true
    }

    /// Block bounding box (in world coordinates) for `World.rayTraceBlocks(..., false, false, false)`
    /// used inside `World.getBlockDensity`.
    ///
    /// Return `None` for air and liquids (because `stopOnLiquid = false` in `getBlockDensity`),
    /// and `Some(aabb)` for solid/collidable blocks. Default returns `Some(unit_block)` whenever
    /// `block_blast_resistance` is `Some(_)`.
    fn block_raytrace_aabb(&self, x: i32, y: i32, z: i32) -> Option<EntityAabb> {
        if self.block_blast_resistance(x, y, z).is_some() {
            Some(EntityAabb::unit_block(x, y, z))
        } else {
            None
        }
    }

    /// Trace a density sample from the entity toward the blast. A world with
    /// exact selection shapes can override the default single-AABB trace.
    fn explosion_ray_clear(&self, start: Vec3d, end: Vec3d) -> bool
    where
        Self: Sized,
    {
        !ray_trace_blocks_hits(self, start, end)
    }

    /// Whether the block at `(x, y, z)` is a full block (used for `is_flaming` fire placement).
    fn is_full_block(&self, x: i32, y: i32, z: i32) -> bool {
        self.block_raytrace_aabb(x, y, z).is_some()
    }
}

/// Entity input descriptor for [`compute_explosion`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExplosionEntity {
    pub entity_id: i32,
    pub pos_x: f64,
    pub pos_y: f64,
    pub pos_z: f64,
    pub eye_height: f32,
    pub bb: EntityAabb,
    /// `Entity.isImmuneToExplosions()` (e.g. Wither/item frames if applicable).
    pub immune_to_explosions: bool,
    /// Highest Blast Protection enchantment level across worn armor (`0..=4` in survival).
    pub max_blast_protection_level: i32,
    /// Whether this entity is a non-invulnerable player (`!capabilities.disableDamage`).
    pub is_damageable_player: bool,
}

impl ExplosionEntity {
    /// Exact `Entity.getDistance(x, y, z)` (`Entity.java` line 938-943).
    #[inline]
    pub fn distance_to(&self, x: f64, y: f64, z: f64) -> f64 {
        let dx = self.pos_x - x;
        let dy = self.pos_y - y;
        let dz = self.pos_z - z;
        sqrt_double(dx * dx + dy * dy + dz * dz) as f64
    }
}

/// Per-entity impact computed by [`compute_explosion`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExplosionEntityHit {
    pub entity_id: i32,
    /// Ray-cast exposure fraction from `World.getBlockDensity` (`0.0..=1.0`).
    pub exposure: f32,
    /// Combined impact `(1.0 - dist / double_size) * exposure`.
    pub impact: f64,
    /// Raw explosion damage `((impact*impact + impact)/2 * 8 * double_size + 1) as i32 as f32`
    /// passed to `attackEntityFrom(DamageSource::explosion(), damage)`.
    pub raw_damage: f32,
    /// Velocity delta applied to `entity.motion_{x,y,z}` (uses `EnchantmentProtection.func_92092_a`).
    pub knockback_velocity: Vec3d,
    /// Player knockback map entry (`Explosion.playerKnockbackMap`, sent in `S27PacketExplosion`)
    /// if `is_damageable_player == true`.
    pub player_knockback_packet: Option<Vec3d>,
}

/// Complete result of [`compute_explosion`].
#[derive(Debug, Clone, PartialEq)]
pub struct ExplosionResult {
    pub origin: Vec3d,
    pub size: f32,
    /// Unique non-air block positions destroyed by the explosion (`f > 0` during `doExplosionA`).
    pub affected_blocks: Vec<BlockPos>,
    /// Fire placement positions if `is_flaming == true` (`Explosion.doExplosionB` lines 201-209).
    pub fire_blocks: Vec<BlockPos>,
    /// Damage and knockback impacts for all affected entities.
    pub entity_hits: Vec<ExplosionEntityHit>,
}

/// `Vec3.getIntermediateWithXValue(Vec3, double)`.
#[inline]
fn vec3_intermediate_with_x(start: Vec3d, end: Vec3d, target_x: f64) -> Option<Vec3d> {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let dz = end.z - start.z;
    if dx * dx < 1.0000000116860974e-7 {
        return None;
    }
    let t = (target_x - start.x) / dx;
    if (0.0..=1.0).contains(&t) {
        Some(Vec3d::new(start.x + dx * t, start.y + dy * t, start.z + dz * t))
    } else {
        None
    }
}

/// `Vec3.getIntermediateWithYValue(Vec3, double)`.
#[inline]
fn vec3_intermediate_with_y(start: Vec3d, end: Vec3d, target_y: f64) -> Option<Vec3d> {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let dz = end.z - start.z;
    if dy * dy < 1.0000000116860974e-7 {
        return None;
    }
    let t = (target_y - start.y) / dy;
    if (0.0..=1.0).contains(&t) {
        Some(Vec3d::new(start.x + dx * t, start.y + dy * t, start.z + dz * t))
    } else {
        None
    }
}

/// `Vec3.getIntermediateWithZValue(Vec3, double)`.
#[inline]
fn vec3_intermediate_with_z(start: Vec3d, end: Vec3d, target_z: f64) -> Option<Vec3d> {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let dz = end.z - start.z;
    if dz * dz < 1.0000000116860974e-7 {
        return None;
    }
    let t = (target_z - start.z) / dz;
    if (0.0..=1.0).contains(&t) {
        Some(Vec3d::new(start.x + dx * t, start.y + dy * t, start.z + dz * t))
    } else {
        None
    }
}

/// Exact `Block.collisionRayTrace` intersection test against a block AABB (`Block.java` lines 456-516).
fn block_aabb_ray_intersects(aabb: EntityAabb, start: Vec3d, end: Vec3d) -> bool {
    let is_in_yz = |v: Vec3d| v.y >= aabb.min_y && v.y <= aabb.max_y && v.z >= aabb.min_z && v.z <= aabb.max_z;
    let is_in_xz = |v: Vec3d| v.x >= aabb.min_x && v.x <= aabb.max_x && v.z >= aabb.min_z && v.z <= aabb.max_z;
    let is_in_xy = |v: Vec3d| v.x >= aabb.min_x && v.x <= aabb.max_x && v.y >= aabb.min_y && v.y <= aabb.max_y;

    if let Some(v) = vec3_intermediate_with_x(start, end, aabb.min_x)
        && is_in_yz(v)
    {
        return true;
    }
    if let Some(v) = vec3_intermediate_with_x(start, end, aabb.max_x)
        && is_in_yz(v)
    {
        return true;
    }
    if let Some(v) = vec3_intermediate_with_y(start, end, aabb.min_y)
        && is_in_xz(v)
    {
        return true;
    }
    if let Some(v) = vec3_intermediate_with_y(start, end, aabb.max_y)
        && is_in_xz(v)
    {
        return true;
    }
    if let Some(v) = vec3_intermediate_with_z(start, end, aabb.min_z)
        && is_in_xy(v)
    {
        return true;
    }
    if let Some(v) = vec3_intermediate_with_z(start, end, aabb.max_z)
        && is_in_xy(v)
    {
        return true;
    }
    false
}

/// Exact `World.rayTraceBlocks(Vec3 start, Vec3 end, false, false, false) != null`
/// (`World.java` lines 607-733).
fn ray_trace_blocks_hits(world: &impl ExplosionWorld, mut start: Vec3d, end: Vec3d) -> bool {
    if start.x.is_nan() || start.y.is_nan() || start.z.is_nan() || end.x.is_nan() || end.y.is_nan() || end.z.is_nan() {
        return false;
    }

    let end_x = floor_double(end.x);
    let end_y = floor_double(end.y);
    let end_z = floor_double(end.z);
    let mut cur_x = floor_double(start.x);
    let mut cur_y = floor_double(start.y);
    let mut cur_z = floor_double(start.z);

    if let Some(aabb) = world.block_raytrace_aabb(cur_x, cur_y, cur_z)
        && block_aabb_ray_intersects(aabb, start, end)
    {
        return true;
    }

    let mut steps = 200_i32;
    while steps >= 0 {
        steps -= 1;
        if start.x.is_nan() || start.y.is_nan() || start.z.is_nan() {
            return false;
        }
        if cur_x == end_x && cur_y == end_y && cur_z == end_z {
            return false;
        }

        let mut step_x = true;
        let mut step_y = true;
        let mut step_z = true;
        let mut next_x = 999.0_f64;
        let mut next_y = 999.0_f64;
        let mut next_z = 999.0_f64;

        if end_x > cur_x {
            next_x = cur_x as f64 + 1.0;
        } else if end_x < cur_x {
            next_x = cur_x as f64;
        } else {
            step_x = false;
        }

        if end_y > cur_y {
            next_y = cur_y as f64 + 1.0;
        } else if end_y < cur_y {
            next_y = cur_y as f64;
        } else {
            step_y = false;
        }

        if end_z > cur_z {
            next_z = cur_z as f64 + 1.0;
        } else if end_z < cur_z {
            next_z = cur_z as f64;
        } else {
            step_z = false;
        }

        let mut t_x = 999.0_f64;
        let mut t_y = 999.0_f64;
        let mut t_z = 999.0_f64;
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        let dz = end.z - start.z;

        if step_x {
            t_x = (next_x - start.x) / dx;
        }
        if step_y {
            t_y = (next_y - start.y) / dy;
        }
        if step_z {
            t_z = (next_z - start.z) / dz;
        }

        if t_x == -0.0 {
            t_x = -1.0e-4;
        }
        if t_y == -0.0 {
            t_y = -1.0e-4;
        }
        if t_z == -0.0 {
            t_z = -1.0e-4;
        }

        let (sub_x, sub_y, sub_z) = if t_x < t_y && t_x < t_z {
            start = Vec3d::new(next_x, start.y + dy * t_x, start.z + dz * t_x);
            (if end_x > cur_x { 0 } else { 1 }, 0, 0)
        } else if t_y < t_z {
            start = Vec3d::new(start.x + dx * t_y, next_y, start.z + dz * t_y);
            (0, if end_y > cur_y { 0 } else { 1 }, 0)
        } else {
            start = Vec3d::new(start.x + dx * t_z, start.y + dy * t_z, next_z);
            (0, 0, if end_z > cur_z { 0 } else { 1 })
        };

        cur_x = floor_double(start.x) - sub_x;
        cur_y = floor_double(start.y) - sub_y;
        cur_z = floor_double(start.z) - sub_z;

        if let Some(aabb) = world.block_raytrace_aabb(cur_x, cur_y, cur_z)
            && block_aabb_ray_intersects(aabb, start, end)
        {
            return true;
        }
    }

    false
}

/// Exact `World.getBlockDensity(Vec3 vec, AxisAlignedBB bb)` (`World.java` lines 1562-1591).
///
/// Samples a grid over `bb` and casts rays toward `origin`, returning the unobstructed fraction.
fn get_block_density(world: &impl ExplosionWorld, origin: Vec3d, bb: EntityAabb) -> f32 {
    let step_x = 1.0 / ((bb.max_x - bb.min_x) * 2.0 + 1.0);
    let step_y = 1.0 / ((bb.max_y - bb.min_y) * 2.0 + 1.0);
    let step_z = 1.0 / ((bb.max_z - bb.min_z) * 2.0 + 1.0);
    let offset_x = (1.0 - (1.0 / step_x).floor() * step_x) / 2.0;
    let offset_z = (1.0 - (1.0 / step_z).floor() * step_z) / 2.0;

    if step_x < 0.0 || step_y < 0.0 || step_z < 0.0 {
        return 0.0;
    }

    let mut clear_rays = 0_i32;
    let mut total_rays = 0_i32;

    let mut fx = 0.0_f32;
    while fx <= 1.0_f32 {
        let mut fy = 0.0_f32;
        while fy <= 1.0_f32 {
            let mut fz = 0.0_f32;
            while fz <= 1.0_f32 {
                let sx = bb.min_x + (bb.max_x - bb.min_x) * fx as f64;
                let sy = bb.min_y + (bb.max_y - bb.min_y) * fy as f64;
                let sz = bb.min_z + (bb.max_z - bb.min_z) * fz as f64;
                if world.explosion_ray_clear(Vec3d::new(sx + offset_x, sy, sz + offset_z), origin) {
                    clear_rays += 1;
                }
                total_rays += 1;
                fz = (fz as f64 + step_z) as f32;
            }
            fy = (fy as f64 + step_y) as f32;
        }
        fx = (fx as f64 + step_x) as f32;
    }

    clear_rays as f32 / total_rays as f32
}

/// Exact 1.8.9 `EnchantmentProtection.func_92092_a(Entity, double impact)`
/// (`EnchantmentProtection.java` lines 82-89).
///
/// Preserves the exact 1.8.9 `MathHelper.floor_double(impact * (level * 0.15F))` formula
/// (vanilla quirk MC-72882: for `impact <= 1.0` and survival levels `1..=4`, `level * 0.15 <= 0.6`
/// floors to `0`, whereas higher levels or amplified impacts subtract integer chunks).
#[inline]
pub(super) fn blast_protection_knockback_scale(impact: f64, max_blast_protection_level: i32) -> f64 {
    if max_blast_protection_level > 0 {
        impact - floor_double(impact * (max_blast_protection_level as f32 * 0.15_f32) as f64) as f64
    } else {
        impact
    }
}

/// Resolve the entity phase alone, before the server applies block changes.
/// Multipart mobs use the same exposure and impulse math as ordinary entities.
pub fn compute_explosion_entity_hits(
    world: &impl ExplosionWorld,
    origin: Vec3d,
    size: f32,
    exploder_entity_id: Option<i32>,
    entities: &[ExplosionEntity],
) -> Vec<ExplosionEntityHit> {
    let double_size = size * 2.0_f32;
    let search_bb = EntityAabb::new(
        floor_double(origin.x - double_size as f64 - 1.0) as f64,
        floor_double(origin.y - double_size as f64 - 1.0) as f64,
        floor_double(origin.z - double_size as f64 - 1.0) as f64,
        floor_double(origin.x + double_size as f64 + 1.0) as f64,
        floor_double(origin.y + double_size as f64 + 1.0) as f64,
        floor_double(origin.z + double_size as f64 + 1.0) as f64,
    );

    let mut entity_hits = Vec::new();
    for entity in entities {
        if exploder_entity_id == Some(entity.entity_id) || entity.immune_to_explosions {
            continue;
        }
        if !search_bb.intersects(&entity.bb) {
            continue;
        }

        let dist_frac = entity.distance_to(origin.x, origin.y, origin.z) / double_size as f64;
        if dist_frac <= 1.0 {
            let mut dx = entity.pos_x - origin.x;
            let mut dy = entity.pos_y + entity.eye_height as f64 - origin.y;
            let mut dz = entity.pos_z - origin.z;
            let eye_dist = sqrt_double(dx * dx + dy * dy + dz * dz) as f64;
            if eye_dist != 0.0 {
                dx /= eye_dist;
                dy /= eye_dist;
                dz /= eye_dist;

                let exposure = get_block_density(world, origin, entity.bb);
                let impact = (1.0 - dist_frac) * exposure as f64;
                let raw_damage = ((impact * impact + impact) / 2.0 * 8.0 * double_size as f64 + 1.0) as i32 as f32;

                let kb_scale = blast_protection_knockback_scale(impact, entity.max_blast_protection_level);
                let knockback_velocity = Vec3d::new(dx * kb_scale, dy * kb_scale, dz * kb_scale);
                let player_knockback_packet = if entity.is_damageable_player {
                    Some(Vec3d::new(dx * impact, dy * impact, dz * impact))
                } else {
                    None
                };

                entity_hits.push(ExplosionEntityHit {
                    entity_id: entity.entity_id,
                    exposure,
                    impact,
                    raw_damage,
                    knockback_velocity,
                    player_knockback_packet,
                });
            }
        }
    }
    entity_hits
}

/// Exact 1.8.9 `Explosion.doExplosionA` (+ optional `is_flaming` fire selection from `doExplosionB`).
///
/// - Casts the `16 x 16 x 16` perimeter ray grid (`1352` rays), stepping `0.3` blocks per iteration.
/// - Initial ray power: `size * (0.7 + rng.next_float() * 0.6)`.
/// - Non-air block attenuation: `((block_resistance / 5.0) + 0.3) * 0.3`, plus `0.22500001` per step.
/// - Entity damage: `((impact * impact + impact) / 2.0 * 8.0 * double_size + 1.0) as i32 as f32`.
/// - Entity knockback: unit vector from explosion origin to entity eye position scaled by
///   `EnchantmentProtection.func_92092_a(entity, impact)`.
pub fn compute_explosion(
    world: &impl ExplosionWorld,
    origin: Vec3d,
    size: f32,
    is_flaming: bool,
    exploder_entity_id: Option<i32>,
    entities: &[ExplosionEntity],
    rng: &mut JavaRandom,
) -> ExplosionResult {
    let mut destroyed_blocks: BTreeSet<(i32, i32, i32)> = BTreeSet::new();
    let mut all_visited_blocks: BTreeSet<(i32, i32, i32)> = BTreeSet::new();

    // 1. 16x16x16 perimeter ray grid (1352 rays) — `Explosion.doExplosionA` lines 63-100
    for j in 0..EXPLOSION_GRID_SIZE {
        for k in 0..EXPLOSION_GRID_SIZE {
            for l in 0..EXPLOSION_GRID_SIZE {
                if j == 0
                    || j == EXPLOSION_GRID_SIZE - 1
                    || k == 0
                    || k == EXPLOSION_GRID_SIZE - 1
                    || l == 0
                    || l == EXPLOSION_GRID_SIZE - 1
                {
                    let mut dx = ((j as f32 / 15.0_f32) * 2.0_f32 - 1.0_f32) as f64;
                    let mut dy = ((k as f32 / 15.0_f32) * 2.0_f32 - 1.0_f32) as f64;
                    let mut dz = ((l as f32 / 15.0_f32) * 2.0_f32 - 1.0_f32) as f64;
                    let len = (dx * dx + dy * dy + dz * dz).sqrt();
                    dx /= len;
                    dy /= len;
                    dz /= len;

                    let mut power = size * (0.7_f32 + rng.next_float() * 0.6_f32);
                    let mut rx = origin.x;
                    let mut ry = origin.y;
                    let mut rz = origin.z;

                    while power > 0.0_f32 {
                        let bpos = BlockPos::from_doubles(rx, ry, rz);
                        let res_opt = world.block_blast_resistance(bpos.x, bpos.y, bpos.z);
                        if let Some(block_resistance) = res_opt {
                            let explosion_res = block_resistance / 5.0_f32;
                            power -= (explosion_res + 0.3_f32) * 0.3_f32;
                        }

                        if power > 0.0_f32 && world.verify_explosion_block(bpos.x, bpos.y, bpos.z, power) {
                            if res_opt.is_some() {
                                destroyed_blocks.insert((bpos.x, bpos.y, bpos.z));
                            }
                            if is_flaming {
                                all_visited_blocks.insert((bpos.x, bpos.y, bpos.z));
                            }
                        }

                        rx += dx * EXPLOSION_RAY_STEP;
                        ry += dy * EXPLOSION_RAY_STEP;
                        rz += dz * EXPLOSION_RAY_STEP;
                        power -= EXPLOSION_STEP_ATTENUATION;
                    }
                }
            }
        }
    }

    // 2. Entity exposure, damage & knockback — `Explosion.doExplosionA` lines 103-139
    let entity_hits = compute_explosion_entity_hits(world, origin, size, exploder_entity_id, entities);

    // 3. Optional fire placement (`Explosion.doExplosionB` lines 201-209)
    let mut fire_blocks = Vec::new();
    if is_flaming {
        for (px, py, pz) in all_visited_blocks {
            let pos = BlockPos::new(px, py, pz);
            let down = pos.down();
            let is_air_after = world.block_blast_resistance(pos.x, pos.y, pos.z).is_none()
                || destroyed_blocks.contains(&(pos.x, pos.y, pos.z));
            let down_full_after =
                world.is_full_block(down.x, down.y, down.z) && !destroyed_blocks.contains(&(down.x, down.y, down.z));
            if is_air_after && down_full_after && rng.next_int(3) == 0 {
                fire_blocks.push(pos);
            }
        }
    }

    ExplosionResult {
        origin,
        size,
        affected_blocks: destroyed_blocks
            .into_iter()
            .map(|(x, y, z)| BlockPos::new(x, y, z))
            .collect(),
        fire_blocks,
        entity_hits,
    }
}
