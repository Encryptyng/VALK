//! Tick state and movement of primed TNT.

use super::{EntityAabb, EntityPhysicsWorld, JavaRandom, Vec3d, move_simple_entity};

/// Primed TNT bounding box width (`0.98F`).
pub const TNT_WIDTH: f32 = 0.98;
/// Primed TNT bounding box height (`0.98F`).
pub const TNT_HEIGHT: f32 = 0.98;
/// Primed TNT default fuse length (`80` ticks).
pub const TNT_DEFAULT_FUSE: i32 = 80;
/// Primed TNT per-tick gravity (`0.04F` widened to `f64`).
pub const TNT_GRAVITY: f64 = 0.03999999910593033;
/// Primed TNT per-tick drag (`0.98F` widened to `f64`).
pub const TNT_DRAG: f64 = 0.9800000190734863;
/// Primed TNT ground horizontal friction (`0.7F` widened to `f64`).
pub const TNT_GROUND_FRICTION: f64 = 0.699999988079071;
/// Primed TNT ground vertical bounce multiplier (`-0.5`).
pub const TNT_GROUND_BOUNCE: f64 = -0.5;
/// Primed TNT explosion radius/power (`4.0F`).
pub const TNT_EXPLOSION_POWER: f32 = 4.0;
/// Outcome of one [`PrimedTntEntity::tick`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TntTickResult {
    /// TNT is still ticking; emit `EXPLOSION_SMOKE` (`SMOKE_NORMAL`) at `smoke_pos`.
    Ticking { fuse_remaining: i32, smoke_pos: Vec3d },
    /// TNT detonated (`EntityTNTPrimed.explode()`): `y = pos_y + height / 16.0F`, `power = 4.0F`.
    Exploded { origin: Vec3d, power: f32 },
    /// TNT was already dead before this tick.
    Dead,
}

/// Exact Minecraft 1.8.9 `net.minecraft.entity.item.EntityTNTPrimed`.
#[derive(Debug, Clone)]
pub struct PrimedTntEntity {
    pub pos_x: f64,
    pub pos_y: f64,
    pub pos_z: f64,
    pub prev_pos_x: f64,
    pub prev_pos_y: f64,
    pub prev_pos_z: f64,
    pub bb: EntityAabb,
    pub motion_x: f64,
    pub motion_y: f64,
    pub motion_z: f64,
    pub fuse: i32,
    pub on_ground: bool,
    pub in_water: bool,
    pub is_in_web: bool,
    pub is_dead: bool,
    pub placer_entity_id: Option<i32>,
}

impl PrimedTntEntity {
    /// Spawns primed TNT matching `new EntityTNTPrimed(World, x, y, z, placer)` (`0.98 x 0.98` AABB,
    /// `80`-tick fuse, `motionY = 0.2F`, random horizontal hop `0.02F`).
    pub fn new(x: f64, y: f64, z: f64, placer_entity_id: Option<i32>, rng: &mut JavaRandom) -> Self {
        let angle = (rng.next_double() * 3.1415927410125732 * 2.0) as f32;
        let motion_x = (-((angle as f64).sin() as f32) * 0.02_f32) as f64;
        let motion_y = 0.20000000298023224;
        let motion_z = (-((angle as f64).cos() as f32) * 0.02_f32) as f64;
        let bb = EntityAabb::for_entity(x, y, z, TNT_WIDTH, TNT_HEIGHT);
        Self {
            pos_x: x,
            pos_y: y,
            pos_z: z,
            prev_pos_x: x,
            prev_pos_y: y,
            prev_pos_z: z,
            bb,
            motion_x,
            motion_y,
            motion_z,
            fuse: TNT_DEFAULT_FUSE,
            on_ground: false,
            in_water: false,
            is_in_web: false,
            is_dead: false,
            placer_entity_id,
        }
    }

    /// Creates a deterministic primed TNT with custom initial velocity and `80`-tick fuse.
    pub fn with_velocity(x: f64, y: f64, z: f64, motion_x: f64, motion_y: f64, motion_z: f64) -> Self {
        let bb = EntityAabb::for_entity(x, y, z, TNT_WIDTH, TNT_HEIGHT);
        Self {
            pos_x: x,
            pos_y: y,
            pos_z: z,
            prev_pos_x: x,
            prev_pos_y: y,
            prev_pos_z: z,
            bb,
            motion_x,
            motion_y,
            motion_z,
            fuse: TNT_DEFAULT_FUSE,
            on_ground: false,
            in_water: false,
            is_in_web: false,
            is_dead: false,
            placer_entity_id: None,
        }
    }

    /// Runs one tick of exact `EntityTNTPrimed.onUpdate()` (`EntityTNTPrimed.java` lines 48-77).
    ///
    /// Note on exact vanilla post-decrement (`if (this.fuse-- <= 0)`): starting from `fuse = 80`,
    /// after 80 ticks `fuse` reaches `0` (still ticking), and on the 81st tick `0 <= 0` triggers
    /// detonation (with `fuse = -1`, `origin.y = pos_y + 0.98F / 16.0F = pos_y + 0.06125`, `power = 4.0`).
    pub fn tick(&mut self, world: &impl EntityPhysicsWorld) -> TntTickResult {
        if self.is_dead {
            return TntTickResult::Dead;
        }

        self.prev_pos_x = self.pos_x;
        self.prev_pos_y = self.pos_y;
        self.prev_pos_z = self.pos_z;

        // Line 52: gravity 0.04
        self.motion_y -= TNT_GRAVITY;

        // Line 53: moveEntity
        let moved = move_simple_entity(
            world,
            self.bb,
            self.motion_x,
            self.motion_y,
            self.motion_z,
            false,
            self.is_in_web,
        );
        self.pos_x = moved.pos_x;
        self.pos_y = moved.pos_y;
        self.pos_z = moved.pos_z;
        self.bb = moved.bb;
        self.motion_x = moved.motion_x;
        self.motion_y = moved.motion_y;
        self.motion_z = moved.motion_z;
        self.on_ground = moved.on_ground;
        self.is_in_web = moved.is_in_web;

        // Line 54-56: 0.98 drag on all axes
        self.motion_x *= TNT_DRAG;
        self.motion_y *= TNT_DRAG;
        self.motion_z *= TNT_DRAG;

        // Line 57-61: 0.7 ground friction + -0.5 bounce
        if self.on_ground {
            self.motion_x *= TNT_GROUND_FRICTION;
            self.motion_z *= TNT_GROUND_FRICTION;
            self.motion_y *= TNT_GROUND_BOUNCE;
        }

        // Line 63-71: exact post-decrement fuse check
        let prev_fuse = self.fuse;
        self.fuse -= 1;
        if prev_fuse <= 0 {
            self.is_dead = true;
            let origin = Vec3d::new(self.pos_x, self.pos_y + (TNT_HEIGHT / 16.0_f32) as f64, self.pos_z);
            TntTickResult::Exploded {
                origin,
                power: TNT_EXPLOSION_POWER,
            }
        } else {
            // Exact Entity.handleWaterMovement() AABB:
            // bb.expand(0.0, -0.4000000059604645, 0.0).contract(0.001, 0.001, 0.001)
            let water_bb = self
                .bb
                .expand(0.0, -0.4000000059604645, 0.0)
                .contract(0.001, 0.001, 0.001);
            if world.is_in_water(water_bb) {
                if let Some(accel) = world.water_flow_acceleration(water_bb) {
                    self.motion_x += accel.x;
                    self.motion_y += accel.y;
                    self.motion_z += accel.z;
                }
                self.in_water = true;
            } else {
                self.in_water = false;
            }
            TntTickResult::Ticking {
                fuse_remaining: self.fuse,
                smoke_pos: Vec3d::new(self.pos_x, self.pos_y + 0.5, self.pos_z),
            }
        }
    }
}
