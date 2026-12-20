//! Additional solid bounds and piston pushes applied to the player.

use super::PlayerPhysicsState;
use crate::{Aabb, PhysicsWorld};

impl PlayerPhysicsState {
    /// Exact vanilla 1.8.9 `TileEntityPiston.launchWithSlimeBlock` (`TileEntityPiston.java:80-115`).
    ///
    /// - If `is_slime && extending`: ONLY sets `motion[axis] = dir` (`±1.0`) without teleporting position.
    /// - Otherwise (non-slime OR retracting): pushes via collision-checked [`Self::move_entity`]
    ///   with `step = step_delta + 0.0625` so the player never clips through solid walls or ceilings.
    pub fn resolve_moving_piston_push_189<W: PhysicsWorld + ?Sized>(
        &mut self,
        world: &W,
        piston_aabb_min: [f64; 3],
        piston_aabb_max: [f64; 3],
        facing: u8,
        extending: bool,
        is_slime: bool,
        step_delta: f64,
    ) -> bool {
        let (dx, dy, dz) = match facing {
            0 => (0.0, -1.0, 0.0), // Down
            1 => (0.0, 1.0, 0.0),  // Up
            2 => (0.0, 0.0, -1.0), // North
            3 => (0.0, 0.0, 1.0),  // South
            4 => (-1.0, 0.0, 0.0), // West
            5 => (1.0, 0.0, 0.0),  // East
            _ => return false,
        };
        let piston_bb = Aabb::new(
            piston_aabb_min[0],
            piston_aabb_min[1],
            piston_aabb_min[2],
            piston_aabb_max[0],
            piston_aabb_max[1],
            piston_aabb_max[2],
        );
        if !self.bb.intersects(&piston_bb) {
            return false;
        }

        if is_slime && extending {
            match facing {
                0 | 1 => self.motion_y = dy,
                2 | 3 => self.motion_z = dz,
                4 | 5 => self.motion_x = dx,
                _ => unreachable!(),
            }
        } else {
            let step = step_delta + 0.0625;
            let wrapped = ExtraAabbWorld::new(world, &[]);
            self.move_entity(dx * step, dy * step, dz * step, &wrapped);
        }

        true
    }
}

/// Thin [`PhysicsWorld`] wrapper that appends `extra` solid AABBs (such as
/// `EntityBoat.getCollisionBoundingBox()`, `EntityBoat.java:58-60` & `World.java:1185`)
/// intersecting `query` while delegating all other world queries to `inner`.
pub struct ExtraAabbWorld<'a, W: PhysicsWorld + ?Sized> {
    pub inner: &'a W,
    pub extra: &'a [Aabb],
}

impl<'a, W: PhysicsWorld + ?Sized> ExtraAabbWorld<'a, W> {
    #[inline]
    pub fn new(inner: &'a W, extra: &'a [Aabb]) -> Self {
        Self { inner, extra }
    }
}

impl<W: PhysicsWorld + ?Sized> PhysicsWorld for ExtraAabbWorld<'_, W> {
    fn collect_block_aabbs(&self, query: Aabb, out: &mut Vec<Aabb>) {
        self.inner.collect_block_aabbs(query, out);
        for &bb in self.extra {
            if bb.intersects(&query) {
                out.push(bb);
            }
        }
    }

    #[inline]
    fn block_slipperiness(&self, x: i32, y: i32, z: i32) -> f32 {
        self.inner.block_slipperiness(x, y, z)
    }

    #[inline]
    fn is_chunk_loaded(&self, x: i32, z: i32) -> bool {
        self.inner.is_chunk_loaded(x, z)
    }

    #[inline]
    fn is_in_water(&self, bb: Aabb) -> bool {
        self.inner.is_in_water(bb)
    }

    #[inline]
    fn is_in_lava(&self, bb: Aabb) -> bool {
        self.inner.is_in_lava(bb)
    }

    #[inline]
    fn is_on_ladder(&self, x: i32, y: i32, z: i32) -> bool {
        self.inner.is_on_ladder(x, y, z)
    }

    #[inline]
    fn is_in_web(&self, bb: Aabb) -> bool {
        self.inner.is_in_web(bb)
    }

    #[inline]
    fn is_any_liquid(&self, bb: Aabb) -> bool {
        self.inner.is_any_liquid(bb)
    }

    #[inline]
    fn water_flow_vector_in_aabb(&self, bb: Aabb) -> Option<(f64, f64, f64)> {
        self.inner.water_flow_vector_in_aabb(bb)
    }

    #[inline]
    fn is_soul_sand_at(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        self.inner.is_soul_sand_at(x, y, z)
    }

    #[inline]
    fn is_normal_cube_at(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        self.inner.is_normal_cube_at(x, y, z)
    }

    #[inline]
    fn is_air_at(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        self.inner.is_air_at(x, y, z)
    }

    #[inline]
    fn is_fence_like_at(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        self.inner.is_fence_like_at(x, y, z)
    }
}

/// Solid top-standing collision AABB for `EntityBoat` at `boat_pos`
/// (`EntityBoat.java:37, 58-60`, `Entity.setPosition`: `width = 1.5F`, `height = 0.6F`).
///
/// Returns `(min, max)` as `[x - 0.75, y, z - 0.75]` to `[x + 0.75, y + 0.6F, z + 0.75]`
/// so the player can stand cleanly on top of boats just like vanilla 1.8.9.
#[inline]
pub fn boat_solid_aabb_189(boat_pos: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let half_w = (crate::vehicles::BOAT_WIDTH / 2.0_f32) as f64;
    let height = crate::vehicles::BOAT_HEIGHT as f64;
    (
        [boat_pos[0] - half_w, boat_pos[1], boat_pos[2] - half_w],
        [boat_pos[0] + half_w, boat_pos[1] + height, boat_pos[2] + half_w],
    )
}
