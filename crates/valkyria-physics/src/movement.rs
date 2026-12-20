//! Travel and contact math shared by players, mounts and other moving entities.
//! Callers handle input, sneak clamping, web effects and landing responses.

use crate::{Aabb, PhysicsWorld};
use valkyria_core::jmath;

/// Rotate the input by yaw and add horizontal acceleration. Vanilla computes
/// the square root in double precision and narrows it before scaling the input.
#[inline]
pub(crate) fn accelerate(
    motion_x: &mut f64,
    motion_z: &mut f64,
    yaw: f32,
    mut strafe: f32,
    mut forward: f32,
    friction: f32,
) {
    let squared = strafe * strafe + forward * forward;
    if squared >= 1.0e-4_f32 {
        let length = ((squared as f64).sqrt() as f32).max(1.0);
        let scale = friction / length;
        strafe *= scale;
        forward *= scale;
        let yaw_rad = yaw * 3.1415927_f32 / 180.0_f32;
        let sin_yaw = jmath::sin(yaw_rad);
        let cos_yaw = jmath::cos(yaw_rad);
        *motion_x += (strafe * cos_yaw - forward * sin_yaw) as f64;
        *motion_z += (forward * cos_yaw + strafe * sin_yaw) as f64;
    }
}

/// Living entities use the same inset box to sample water. A flying
/// player still enters the water but receives no current impulse.
pub(crate) fn apply_water_current(
    bounds: Aabb,
    world: &dyn PhysicsWorld,
    pushed_by_current: bool,
    motion_x: &mut f64,
    motion_y: &mut f64,
    motion_z: &mut f64,
) -> bool {
    let water = bounds
        .expand(0.0, -0.4000000059604645, 0.0)
        .contract(0.001, 0.001, 0.001);
    if !world.is_in_water(water) {
        return false;
    }
    if pushed_by_current && let Some((fx, fy, fz)) = world.water_flow_vector_in_aabb(water) {
        let len = ((fx * fx + fy * fy + fz * fz).sqrt() as f32) as f64;
        if len >= 1.0e-4 {
            const WATER_FLOW_ACCEL: f64 = 0.014;
            *motion_x += (fx / len) * WATER_FLOW_ACCEL;
            *motion_y += (fy / len) * WATER_FLOW_ACCEL;
            *motion_z += (fz / len) * WATER_FLOW_ACCEL;
        }
    }
    true
}

#[inline]
pub(crate) fn in_lava(bounds: Aabb, world: &dyn PhysicsWorld) -> bool {
    world.is_in_lava(bounds.expand(-0.10000000149011612, -0.4000000059604645, -0.10000000149011612))
}

pub(crate) fn clear_of_blocks_and_liquid(bounds: Aabb, world: &dyn PhysicsWorld) -> bool {
    let mut boxes = Vec::new();
    world.collect_block_aabbs(bounds, &mut boxes);
    boxes.is_empty() && !world.is_any_liquid(bounds)
}

#[inline]
fn clip_y(bounds: &Aabb, mut y: f64, obstacles: &[Aabb]) -> f64 {
    for block in obstacles {
        y = block.calculate_y_offset(bounds, y);
    }
    y
}

/// All movement uses the same strict Y, X, Z order. Step candidates can
/// check headroom against a wider box but still move the original box.
#[inline]
fn resolve_with_headroom(
    bounds: &mut Aabb,
    headroom: &Aabb,
    [mut x, y, mut z]: [f64; 3],
    obstacles: &[Aabb],
) -> [f64; 3] {
    let y = clip_y(headroom, y, obstacles);
    *bounds = bounds.offset(0.0, y, 0.0);
    for block in obstacles {
        x = block.calculate_x_offset(bounds, x);
    }
    *bounds = bounds.offset(x, 0.0, 0.0);
    for block in obstacles {
        z = block.calculate_z_offset(bounds, z);
    }
    *bounds = bounds.offset(0.0, 0.0, z);
    [x, y, z]
}

#[inline]
pub(crate) fn resolve(bounds: &mut Aabb, delta: [f64; 3], obstacles: &[Aabb]) -> [f64; 3] {
    let start = *bounds;
    resolve_with_headroom(bounds, &start, delta, obstacles)
}

#[inline]
fn distance_xz_squared([x, _, z]: [f64; 3]) -> f64 {
    x * x + z * z
}

/// Compare the flat move with two step-up candidates. Vanilla breaks ties
/// in favor of the vertical-only headroom check, then the original flat move.
pub(crate) fn resolve_with_step(
    bounds: &mut Aabb,
    [x, y, z]: [f64; 3],
    step_height: f32,
    on_ground: bool,
    world: &dyn PhysicsWorld,
) -> [f64; 3] {
    let start = *bounds;
    let mut obstacles = Vec::new();
    world.collect_block_aabbs(start.add_coord(x, y, z), &mut obstacles);
    let flat = resolve(bounds, [x, y, z], &obstacles);
    let grounded = on_ground || (y != flat[1] && y < 0.0);
    let blocked = x != flat[0] || z != flat[2];
    if !(step_height > 0.0 && grounded && blocked) {
        return flat;
    }

    let step = [x, step_height as f64, z];
    obstacles.clear();
    world.collect_block_aabbs(start.add_coord(x, step[1], z), &mut obstacles);
    let mut swept_box = start;
    let swept = resolve_with_headroom(&mut swept_box, &start.add_coord(x, 0.0, z), step, &obstacles);
    let mut direct_box = start;
    let direct = resolve(&mut direct_box, step, &obstacles);

    let (candidate, [step_x, step_y, step_z]) = if distance_xz_squared(swept) > distance_xz_squared(direct) {
        (swept_box, swept)
    } else {
        (direct_box, direct)
    };
    let down = clip_y(&candidate, -step_y, &obstacles);
    let stepped = [step_x, down, step_z];
    if distance_xz_squared(flat) >= distance_xz_squared(stepped) {
        flat
    } else {
        *bounds = candidate.offset(0.0, down, 0.0);
        stepped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scene(Vec<Aabb>);

    impl PhysicsWorld for Scene {
        fn collect_block_aabbs(&self, query: Aabb, out: &mut Vec<Aabb>) {
            out.extend(self.0.iter().copied().filter(|b| b.intersects(&query)));
        }
    }

    #[test]
    fn step_returns_the_downward_clip_and_keeps_the_raised_box() {
        let start = Aabb::unit_block(0, 0, 0);
        let slab = Aabb::new(1.0, 0.0, 0.0, 2.0, 0.5, 1.0);
        let ceiling = Aabb::new(0.0, 1.25, 0.0, 2.0, 2.25, 1.0);
        let mut bounds = start;
        let delta = [1.0, 0.0, 0.0];
        let result = resolve_with_step(&mut bounds, delta, 0.75, true, &Scene(vec![slab]));
        assert_eq!(bounds, start.offset(1.0, 0.5, 0.0));
        assert_eq!(result, [1.0, -0.25, 0.0]);

        bounds = start;
        let blocked = resolve_with_step(&mut bounds, delta, 0.75, true, &Scene(vec![slab, ceiling]));
        assert_eq!(bounds, start);
        assert_eq!(blocked, [0.0; 3]);
    }

    #[test]
    fn diagonal_contact_clips_z_after_x_and_preserves_a_touching_face() {
        let obstacle = Aabb::unit_block(1, 0, 1);
        let mut bounds = Aabb::unit_block(0, 0, 0);
        let result = resolve(&mut bounds, [1.0, 0.0, 1.0], &[obstacle]);
        assert_eq!(result, [1.0, 0.0, 0.0]);
        assert_eq!(bounds, Aabb::unit_block(1, 0, 0));
        assert!(!bounds.intersects(&obstacle));
    }
}
