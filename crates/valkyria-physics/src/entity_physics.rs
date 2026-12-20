//! Exact Minecraft 1.8.9 entity physics, explosions, and damage/fall formulas.
//!
//! All constants, operation orders, `f32`/`f64` casts, and edge-case behaviors
//! are derived line-by-line from the decompiled vanilla 1.8.9 client:
//! - `net.minecraft.entity.item.EntityItem` (`onUpdate`, `combineItems`, `searchForOtherItemsNearby`, `attackEntityFrom`, `onCollideWithPlayer`)
//! - `net.minecraft.entity.player.EntityPlayer` (`dropItem`, `fall`)
//! - `net.minecraft.entity.item.EntityXPOrb` (`onUpdate`, `getXPSplit`, `getTextureByXP`)
//! - `net.minecraft.entity.item.EntityTNTPrimed` (`<init>`, `onUpdate`, `explode`)
//! - `net.minecraft.entity.Entity` (`moveEntity`, `pushOutOfBlocks`, `getDistance`)
//! - `net.minecraft.world.Explosion` (`doExplosionA`, `doExplosionB`)
//! - `net.minecraft.world.World` (`getBlockDensity`, `rayTraceBlocks`)
//! - `net.minecraft.block.Block` (`setHardness`, `setResistance`, `getExplosionResistance`, `collisionRayTrace`, `onFallenUpon`, `onLanded`)
//! - `net.minecraft.block.BlockSlime` (`onFallenUpon`, `onLanded`)
//! - `net.minecraft.block.BlockHay` (verified: no fall damage reduction in 1.8.9)
//! - `net.minecraft.block.BlockWeb` (`onEntityCollidedWithBlock`)
//! - `net.minecraft.entity.EntityLivingBase` (`attackEntityFrom`, `applyArmorCalculations`, `applyPotionDamageCalculations`, `fall`)
//! - `net.minecraft.enchantment.EnchantmentHelper` (`getEnchantmentModifierDamage`)
//! - `net.minecraft.enchantment.EnchantmentProtection` (`calcModifierDamage`, `func_92092_a`)
//! - `net.minecraft.util.DamageSource`

mod damage;
mod explosion;
mod items;
mod primed_tnt;
#[cfg(test)]
mod tests;
mod xp;

pub use damage::*;
pub use explosion::*;
pub use items::*;
pub use primed_tnt::*;
pub use xp::*;

pub use crate::aabb::Aabb as EntityAabb;
pub use crate::world_view::{DEFAULT_SLIPPERINESS, ICE_SLIPPERINESS, SLIME_SLIPPERINESS};
pub use valkyria_core::{BlockPos, JavaRandom, Vec3d, jmath::floor_double};

/// Exact vanilla `MathHelper.ceiling_float_int(float)`.
#[inline]
pub fn ceiling_float_int(value: f32) -> i32 {
    let i = value as i32;
    if value > i as f32 { i + 1 } else { i }
}

/// Exact vanilla `MathHelper.sqrt_double(double)` (note the `f32` return cast!).
#[inline]
fn sqrt_double(value: f64) -> f32 {
    value.sqrt() as f32
}

/// Read-only world view required by `DroppedItemEntity`, `XpOrbEntity`, and `PrimedTntEntity`.
pub trait EntityPhysicsWorld {
    /// Appends all solid collision AABBs overlapping `query` into `out`
    /// (`World.getCollidingBoundingBoxes`).
    fn collect_block_aabbs(&self, query: EntityAabb, out: &mut Vec<EntityAabb>);

    /// Slipperiness of block at `(x, y, z)` (`Block.slipperiness`: `0.6`, ice `0.98`, slime `0.8`).
    fn block_slipperiness(&self, x: i32, y: i32, z: i32) -> f32 {
        let _ = (x, y, z);
        DEFAULT_SLIPPERINESS
    }

    /// Returns whether the block at `(x, y, z)` is a full cube (`World.isBlockFullCube`),
    /// used by `Entity.pushOutOfBlocks`.
    fn is_block_full_cube(&self, x: i32, y: i32, z: i32) -> bool {
        let _ = (x, y, z);
        false
    }

    /// Returns whether the block at `(x, y, z)` has `Material.lava`.
    fn is_block_lava(&self, x: i32, y: i32, z: i32) -> bool {
        let _ = (x, y, z);
        false
    }

    /// Returns whether the block at `(x, y, z)` is a Slime Block (`BlockSlime.onLanded`).
    fn is_block_slime(&self, x: i32, y: i32, z: i32) -> bool {
        let _ = (x, y, z);
        false
    }

    /// Returns whether `bb` intersects `Material.water` (`handleWaterMovement`).
    fn is_in_water(&self, bb: EntityAabb) -> bool {
        let _ = bb;
        false
    }

    /// Optional water flow acceleration vector (`World.handleMaterialAcceleration`).
    ///
    /// Vanilla normalizes the flow vector and multiplies by `0.014`.
    fn water_flow_acceleration(&self, bb: EntityAabb) -> Option<Vec3d> {
        let _ = bb;
        None
    }

    /// Returns whether `bb` intersects a cobweb (`BlockWeb`).
    fn is_in_web(&self, bb: EntityAabb) -> bool {
        let _ = bb;
        false
    }
}

/// Shared `Entity.moveEntity` helper for non-player entities with `stepHeight = 0`.
struct MoveResult {
    pos_x: f64,
    pos_y: f64,
    pos_z: f64,
    bb: EntityAabb,
    motion_x: f64,
    motion_y: f64,
    motion_z: f64,
    on_ground: bool,
    is_collided_horizontally: bool,
    is_collided_vertically: bool,
    is_collided: bool,
    is_in_web: bool,
}

#[allow(clippy::too_many_arguments)]
fn move_simple_entity(
    world: &impl EntityPhysicsWorld,
    mut bb: EntityAabb,
    mut motion_x: f64,
    mut motion_y: f64,
    mut motion_z: f64,
    no_clip: bool,
    mut is_in_web: bool,
) -> MoveResult {
    let mut dx = motion_x;
    let mut dy = motion_y;
    let mut dz = motion_z;

    if no_clip {
        bb = bb.offset(dx, dy, dz);
        return MoveResult {
            pos_x: (bb.min_x + bb.max_x) / 2.0,
            pos_y: bb.min_y,
            pos_z: (bb.min_z + bb.max_z) / 2.0,
            bb,
            motion_x,
            motion_y,
            motion_z,
            on_ground: false,
            is_collided_horizontally: false,
            is_collided_vertically: false,
            is_collided: false,
            is_in_web,
        };
    }

    if is_in_web {
        is_in_web = false;
        dx *= 0.25;
        dy *= 0.05000000074505806;
        dz *= 0.25;
        motion_x = 0.0;
        motion_y = 0.0;
        motion_z = 0.0;
    }

    let orig_dx = dx;
    let orig_dy = dy;
    let orig_dz = dz;

    let mut boxes = Vec::new();
    world.collect_block_aabbs(bb.add_coord(dx, dy, dz), &mut boxes);

    [dx, dy, dz] = crate::movement::resolve(&mut bb, [dx, dy, dz], &boxes);

    let pos_x = (bb.min_x + bb.max_x) / 2.0;
    let pos_y = bb.min_y;
    let pos_z = (bb.min_z + bb.max_z) / 2.0;

    let is_collided_horizontally = orig_dx != dx || orig_dz != dz;
    let is_collided_vertically = orig_dy != dy;
    let on_ground = is_collided_vertically && orig_dy < 0.0;
    let is_collided = is_collided_horizontally || is_collided_vertically;

    if orig_dx != dx {
        motion_x = 0.0;
    }
    if orig_dz != dz {
        motion_z = 0.0;
    }
    if orig_dy != dy {
        // `Block.onLanded` (`Entity.java` line 573-575)
        let bx = floor_double(pos_x);
        let by = floor_double(pos_y - 0.20000000298023224);
        let bz = floor_double(pos_z);
        if world.is_block_slime(bx, by, bz) {
            if motion_y < 0.0 {
                motion_y = -motion_y;
            }
        } else {
            motion_y = 0.0;
        }
    }

    // `Entity.doBlockCollisions` cobweb check (`bb.contract(0.001, 0.001, 0.001)`)
    if world.is_in_web(bb.contract(0.001, 0.001, 0.001)) {
        is_in_web = true;
    }

    MoveResult {
        pos_x,
        pos_y,
        pos_z,
        bb,
        motion_x,
        motion_y,
        motion_z,
        on_ground,
        is_collided_horizontally,
        is_collided_vertically,
        is_collided,
        is_in_web,
    }
}

/// Exact `Entity.pushOutOfBlocks(double x, double y, double z)` (`Entity.java` lines 1534-1593).
fn push_out_of_blocks(
    world: &impl EntityPhysicsWorld,
    bb: EntityAabb,
    x: f64,
    y: f64,
    z: f64,
    motion_x: &mut f64,
    motion_y: &mut f64,
    motion_z: &mut f64,
    rng: &mut JavaRandom,
) -> bool {
    let pos = BlockPos::from_doubles(x, y, z);
    let dx = x - pos.x as f64;
    let dy = y - pos.y as f64;
    let dz = z - pos.z as f64;

    let mut boxes = Vec::new();
    world.collect_block_aabbs(bb, &mut boxes);
    if boxes.is_empty() && !world.is_block_full_cube(pos.x, pos.y, pos.z) {
        return false;
    }

    let mut dir: u8 = 3; // UP default
    let mut best_dist = 9999.0_f64;

    let w = pos.west();
    if !world.is_block_full_cube(w.x, w.y, w.z) && dx < best_dist {
        best_dist = dx;
        dir = 0;
    }
    let e = pos.east();
    if !world.is_block_full_cube(e.x, e.y, e.z) && 1.0 - dx < best_dist {
        best_dist = 1.0 - dx;
        dir = 1;
    }
    let u = pos.up();
    if !world.is_block_full_cube(u.x, u.y, u.z) && 1.0 - dy < best_dist {
        best_dist = 1.0 - dy;
        dir = 3;
    }
    let n = pos.north();
    if !world.is_block_full_cube(n.x, n.y, n.z) && dz < best_dist {
        best_dist = dz;
        dir = 4;
    }
    let s = pos.south();
    if !world.is_block_full_cube(s.x, s.y, s.z) && 1.0 - dz < best_dist {
        dir = 5;
    }

    let speed = (rng.next_float() * 0.2_f32 + 0.1_f32) as f64;
    match dir {
        0 => *motion_x = -speed,
        1 => *motion_x = speed,
        3 => *motion_y = speed,
        4 => *motion_z = -speed,
        5 => *motion_z = speed,
        _ => {}
    }
    true
}
