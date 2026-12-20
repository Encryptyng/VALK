//! Abstract world query interface for 1.8.9 physics simulation.

use crate::aabb::Aabb;

/// Default block slipperiness in Minecraft 1.8.9 (`Block.slipperiness = 0.6F`).
pub const DEFAULT_SLIPPERINESS: f32 = 0.6;
/// Ice and packed ice slipperiness in Minecraft 1.8.9 (`BlockIce.slipperiness = 0.98F`).
pub const ICE_SLIPPERINESS: f32 = 0.98;
/// Slime block slipperiness in Minecraft 1.8.9 (`BlockSlime.slipperiness = 0.8F`).
pub const SLIME_SLIPPERINESS: f32 = 0.8;

/// Read-only view of the world required by the 1.8.9 player physics tick.
pub trait PhysicsWorld {
    /// Collect all solid block collision AABBs intersecting `query` into `out`.
    ///
    /// Matches `World.getCollidingBoundingBoxes(Entity, AxisAlignedBB)`.
    /// Callers may clear `out` before invoking; implementations should append to `out`.
    fn collect_block_aabbs(&self, query: Aabb, out: &mut Vec<Aabb>);

    /// Slipperiness of the block at `(x, y, z)`.
    ///
    /// Vanilla 1.8.9 values: default `0.6`, ice / packed ice `0.98`, slime `0.8`.
    fn block_slipperiness(&self, x: i32, y: i32, z: i32) -> f32 {
        let _ = (x, y, z);
        DEFAULT_SLIPPERINESS
    }

    /// Returns whether the chunk containing block coordinates `(x, z)` is loaded.
    ///
    /// Used in `EntityLivingBase.moveEntityWithHeading` to freeze/slow vertical motion
    /// in unloaded chunks (`-0.1` if `posY > 0.0`, else `0.0`).
    fn is_chunk_loaded(&self, x: i32, z: i32) -> bool {
        let _ = (x, z);
        true
    }

    /// Returns whether the query AABB intersects water (`Material.water`).
    ///
    /// Called with `bb.expand(0.0, -0.4000000059604645, 0.0).contract(0.001, 0.001, 0.001)`
    /// matching `Entity.handleWaterMovement()`.
    fn is_in_water(&self, bb: Aabb) -> bool {
        let _ = bb;
        false
    }

    /// Returns whether the query AABB intersects lava (`Material.lava`).
    ///
    /// Called with `bb.expand(-0.10000000149011612, -0.4000000059604645, -0.10000000149011612)`
    /// matching `Entity.isInLava()`.
    fn is_in_lava(&self, bb: Aabb) -> bool {
        let _ = bb;
        false
    }

    /// Returns whether the block at `(x, y, z)` is climbable (ladder or vine).
    ///
    /// Matches `EntityLivingBase.isOnLadder()`.
    fn is_on_ladder(&self, x: i32, y: i32, z: i32) -> bool {
        let _ = (x, y, z);
        false
    }

    /// Optional hook: returns whether `bb` intersects a cobweb block (`BlockWeb`).
    ///
    /// Called at the end of `move_entity` with `bb.contract(0.001, 0.001, 0.001)`
    /// matching `Entity.doBlockCollisions()`.
    fn is_in_web(&self, bb: Aabb) -> bool {
        let _ = bb;
        false
    }

    /// Optional hook: returns whether any liquid intersects `bb`.
    ///
    /// Used by `isOffsetPositionInLiquid` when stepping out of water/lava onto a ledge.
    fn is_any_liquid(&self, bb: Aabb) -> bool {
        self.is_in_water(bb) || self.is_in_lava(bb)
    }

    /// Optional hook: returns the accumulated water flow vector inside `bb`
    /// (`World.handleMaterialAcceleration` -> `BlockLiquid.modifyAcceleration`).
    ///
    /// `PlayerPhysicsState::handle_water_movement` normalizes this vector (if its length
    /// is `>= 1.0e-4`) and adds `0.014 * normalized_flow` to entity velocity when `!is_flying`.
    fn water_flow_vector_in_aabb(&self, _bb: Aabb) -> Option<(f64, f64, f64)> {
        None
    }

    /// Optional hook: returns `Some(true)` if the block at `(x, y, z)` is Soul Sand
    /// (`BlockSoulSand`), `Some(false)` if it is definitely not Soul Sand (such as 8-layer
    /// snow which also has an `0.875`-tall collision box), or `None` when the world does
    /// not expose block IDs (falling back to the `0.875` AABB height heuristic).
    fn is_soul_sand_at(&self, _x: i32, _y: i32, _z: i32) -> Option<bool> {
        None
    }

    /// Optional hook: returns `Some(true)` if the block at `(x, y, z)` is a normal full
    /// opaque cube (`Block.isNormalCube()`, used by `EntityPlayerSP.pushOutOfBlocks`),
    /// `Some(false)` if not, or `None` to fall back to checking whether a full `1x1x1`
    /// collision AABB covers `(x, y, z)`.
    fn is_normal_cube_at(&self, _x: i32, _y: i32, _z: i32) -> Option<bool> {
        None
    }

    /// Optional hook: returns `Some(true)` if the block at `(x, y, z)` has `Material.air`
    /// (`Entity.java:556`), `Some(false)` if non-air, or `None` to fall back to AABB inspection.
    fn is_air_at(&self, _x: i32, _y: i32, _z: i32) -> Option<bool> {
        None
    }

    /// Optional hook: returns `Some(true)` if the block at `(x, y, z)` is a fence, wall,
    /// or fence gate (`BlockFence`, `BlockWall`, `BlockFenceGate`, `Entity.java:559`),
    /// `Some(false)` if not, or `None` to fall back to checking for a `> 1.0`-tall AABB.
    fn is_fence_like_at(&self, _x: i32, _y: i32, _z: i32) -> Option<bool> {
        None
    }
}
