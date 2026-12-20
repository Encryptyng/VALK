//! Shared travel body and tick preparation for living mounts.

use crate::{Aabb, PhysicsWorld, SLIME_SLIPPERINESS};
use valkyria_core::jmath;

mod horse;
mod pig;
pub use horse::*;
pub use pig::*;

/// Exact `EntityLivingBase` velocity deadzone threshold (`0.005`).
const LIVING_VELOCITY_DEADZONE: f64 = 0.005;
/// Exact `EntityLivingBase` vertical air drag (`0.98F` widened to `f64`).
pub(super) const LIVING_GRAVITY_DRAG: f64 = 0.9800000190734863;

/// Shared exact vanilla 1.8.9 `Entity` + `EntityLivingBase` collision/travel body used by
/// `HorsePhysicsState` and `PigPhysicsState`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LivingBody {
    pos_x: f64,
    pos_y: f64,
    pos_z: f64,
    prev_pos_x: f64,
    prev_pos_y: f64,
    prev_pos_z: f64,
    bb: Aabb,
    motion_x: f64,
    motion_y: f64,
    motion_z: f64,
    yaw: f32,
    pitch: f32,
    prev_yaw: f32,
    prev_pitch: f32,
    width: f32,
    height: f32,
    step_height: f32,
    on_ground: bool,
    is_collided_horizontally: bool,
    is_collided_vertically: bool,
    is_collided: bool,
    is_air_borne: bool,
    in_water: bool,
    is_in_web: bool,
    fall_distance: f32,
    ai_move_speed: f32,
    jump_movement_factor: f32,
}

impl LivingBody {
    fn begin_tick(&mut self, world: &dyn PhysicsWorld, jump_ticks: &mut i32) {
        // Entity.onEntityUpdate()
        self.prev_pos_x = self.pos_x;
        self.prev_pos_y = self.pos_y;
        self.prev_pos_z = self.pos_z;
        self.prev_yaw = self.yaw;
        self.prev_pitch = self.pitch;
        self.handle_water_movement(world);
        if self.is_in_lava(world) {
            self.fall_distance *= 0.5_f32;
        }

        // EntityLivingBase.onLivingUpdate()
        if *jump_ticks > 0 {
            *jump_ticks -= 1;
        }
        if self.motion_x.abs() < LIVING_VELOCITY_DEADZONE {
            self.motion_x = 0.0;
        }
        if self.motion_y.abs() < LIVING_VELOCITY_DEADZONE {
            self.motion_y = 0.0;
        }
        if self.motion_z.abs() < LIVING_VELOCITY_DEADZONE {
            self.motion_z = 0.0;
        }
    }

    #[inline]
    fn set_rotation(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw % 360.0_f32;
        self.pitch = pitch % 360.0_f32;
    }

    #[inline]
    fn reset_position_to_bb(&mut self) {
        self.pos_x = (self.bb.min_x + self.bb.max_x) / 2.0;
        self.pos_y = self.bb.min_y;
        self.pos_z = (self.bb.min_z + self.bb.max_z) / 2.0;
    }

    #[inline]
    fn is_in_lava(&self, world: &dyn PhysicsWorld) -> bool {
        crate::movement::in_lava(self.bb, world)
    }

    #[inline]
    fn is_on_ladder(&self, world: &dyn PhysicsWorld) -> bool {
        let x = jmath::floor_double(self.pos_x);
        let y = jmath::floor_double(self.bb.min_y);
        let z = jmath::floor_double(self.pos_z);
        world.is_on_ladder(x, y, z)
    }

    fn handle_water_movement(&mut self, world: &dyn PhysicsWorld) {
        self.in_water = crate::movement::apply_water_current(
            self.bb,
            world,
            true,
            &mut self.motion_x,
            &mut self.motion_y,
            &mut self.motion_z,
        );
        if self.in_water {
            self.fall_distance = 0.0;
        }
    }

    fn is_offset_position_in_liquid(&self, dx: f64, dy: f64, dz: f64, world: &dyn PhysicsWorld) -> bool {
        crate::movement::clear_of_blocks_and_liquid(self.bb.offset(dx, dy, dz), world)
    }

    /// Exact `Entity.moveFlying(float strafe, float forward, float friction)`.
    fn move_flying(&mut self, strafe: f32, forward: f32, friction: f32) {
        crate::movement::accelerate(
            &mut self.motion_x,
            &mut self.motion_z,
            self.yaw,
            strafe,
            forward,
            friction,
        );
    }

    /// Exact `Entity.moveEntity(double x, double y, double z)` with strict Y -> X -> Z
    /// resolution, full two-path `stepHeight` climb, cobweb/soul-sand/slime interactions.
    fn move_entity(&mut self, mut x: f64, mut y: f64, mut z: f64, world: &dyn PhysicsWorld) {
        if self.is_in_web {
            self.is_in_web = false;
            x *= 0.25;
            y *= 0.05000000074505806;
            z *= 0.25;
            self.motion_x = 0.0;
            self.motion_y = 0.0;
            self.motion_z = 0.0;
        }

        let orig_x = x;
        let orig_y = y;
        let orig_z = z;

        [x, y, z] =
            crate::movement::resolve_with_step(&mut self.bb, [x, y, z], self.step_height, self.on_ground, world);

        self.reset_position_to_bb();
        self.is_collided_horizontally = orig_x != x || orig_z != z;
        self.is_collided_vertically = orig_y != y;
        self.on_ground = self.is_collided_vertically && orig_y < 0.0;
        self.is_collided = self.is_collided_horizontally || self.is_collided_vertically;

        let under_x = jmath::floor_double(self.pos_x);
        let mut under_y = jmath::floor_double(self.pos_y - 0.20000000298023224);
        let under_z = jmath::floor_double(self.pos_z);
        if world.is_air_at(under_x, under_y, under_z).unwrap_or(false)
            && world.is_fence_like_at(under_x, under_y - 1, under_z).unwrap_or(false)
        {
            under_y -= 1;
        }
        let on_slime = world.block_slipperiness(under_x, under_y, under_z) == SLIME_SLIPPERINESS;

        if !self.in_water {
            self.handle_water_movement(world);
        }
        if self.on_ground {
            if self.fall_distance > 0.0_f32 {
                self.fall_distance = 0.0;
            }
        } else if y < 0.0 {
            self.fall_distance = (self.fall_distance as f64 - y) as f32;
        }

        if orig_x != x {
            self.motion_x = 0.0;
        }
        if orig_z != z {
            self.motion_z = 0.0;
        }
        if orig_y != y {
            if on_slime && self.motion_y < 0.0 {
                self.motion_y = -self.motion_y;
            } else {
                self.motion_y = 0.0;
            }
        }

        // Entity.doBlockCollisions() — cobweb & soul sand
        let min_x = jmath::floor_double(self.bb.min_x + 0.001);
        let min_y = jmath::floor_double(self.bb.min_y + 0.001);
        let min_z = jmath::floor_double(self.bb.min_z + 0.001);
        let max_x = jmath::floor_double(self.bb.max_x - 0.001);
        let max_y = jmath::floor_double(self.bb.max_y - 0.001);
        let max_z = jmath::floor_double(self.bb.max_z - 0.001);
        if world.is_in_web(self.bb.contract(0.001, 0.001, 0.001)) {
            self.is_in_web = true;
            self.fall_distance = 0.0;
        }
        for bx in min_x..=max_x {
            for by in min_y..=max_y {
                for bz in min_z..=max_z {
                    if world.is_soul_sand_at(bx, by, bz).unwrap_or(false) {
                        self.motion_x *= 0.4;
                        self.motion_z *= 0.4;
                    }
                }
            }
        }
    }

    /// Exact server-side `EntityLivingBase.moveEntityWithHeading(float strafe, float forward)`.
    fn move_entity_with_heading(&mut self, strafe: f32, forward: f32, world: &dyn PhysicsWorld) {
        if !self.in_water {
            if !self.is_in_lava(world) {
                let mut friction: f32 = 0.91;
                if self.on_ground {
                    friction = world.block_slipperiness(
                        jmath::floor_double(self.pos_x),
                        jmath::floor_double(self.bb.min_y) - 1,
                        jmath::floor_double(self.pos_z),
                    ) * 0.91_f32;
                }

                let f = 0.16277136_f32 / (friction * friction * friction);
                let accel = if self.on_ground {
                    self.ai_move_speed * f
                } else {
                    self.jump_movement_factor
                };

                self.move_flying(strafe, forward, accel);

                friction = 0.91;
                if self.on_ground {
                    friction = world.block_slipperiness(
                        jmath::floor_double(self.pos_x),
                        jmath::floor_double(self.bb.min_y) - 1,
                        jmath::floor_double(self.pos_z),
                    ) * 0.91_f32;
                }

                if self.is_on_ladder(world) {
                    let max_speed = 0.15_f32 as f64;
                    self.motion_x = self.motion_x.clamp(-max_speed, max_speed);
                    self.motion_z = self.motion_z.clamp(-max_speed, max_speed);
                    self.fall_distance = 0.0;
                    if self.motion_y < -0.15 {
                        self.motion_y = -0.15;
                    }
                }

                self.move_entity(self.motion_x, self.motion_y, self.motion_z, world);

                if self.is_collided_horizontally && self.is_on_ladder(world) {
                    self.motion_y = 0.2;
                }

                self.motion_y -= 0.08;
                self.motion_y *= LIVING_GRAVITY_DRAG;
                self.motion_x *= friction as f64;
                self.motion_z *= friction as f64;
            } else {
                let start_y = self.pos_y;
                self.move_flying(strafe, forward, 0.02_f32);
                self.move_entity(self.motion_x, self.motion_y, self.motion_z, world);
                self.motion_x *= 0.5;
                self.motion_y *= 0.5;
                self.motion_z *= 0.5;
                self.motion_y -= 0.02;
                if self.is_collided_horizontally
                    && self.is_offset_position_in_liquid(
                        self.motion_x,
                        self.motion_y + 0.6000000238418579 - self.pos_y + start_y,
                        self.motion_z,
                        world,
                    )
                {
                    self.motion_y = 0.30000001192092896;
                }
            }
        } else {
            let start_y = self.pos_y;
            let water_drag: f32 = 0.8;
            let water_accel: f32 = 0.02;
            self.move_flying(strafe, forward, water_accel);
            self.move_entity(self.motion_x, self.motion_y, self.motion_z, world);
            self.motion_x *= water_drag as f64;
            self.motion_y *= 0.800000011920929;
            self.motion_z *= water_drag as f64;
            self.motion_y -= 0.02;
            if self.is_collided_horizontally
                && self.is_offset_position_in_liquid(
                    self.motion_x,
                    self.motion_y + 0.6000000238418579 - self.pos_y + start_y,
                    self.motion_z,
                    world,
                )
            {
                self.motion_y = 0.30000001192092896;
            }
        }
    }
}

// The public mount states expose flat fields. Keep one adapter for both
// to ensure a movement field is copied the same way after either tick.
// Dimensions are read-only during movement.
macro_rules! impl_mount_body {
    ($mount:ty) => {
        impl $mount {
            fn to_body(&self) -> LivingBody {
                LivingBody {
                    pos_x: self.pos_x,
                    pos_y: self.pos_y,
                    pos_z: self.pos_z,
                    prev_pos_x: self.prev_pos_x,
                    prev_pos_y: self.prev_pos_y,
                    prev_pos_z: self.prev_pos_z,
                    bb: self.bb,
                    motion_x: self.motion_x,
                    motion_y: self.motion_y,
                    motion_z: self.motion_z,
                    yaw: self.yaw,
                    pitch: self.pitch,
                    prev_yaw: self.prev_yaw,
                    prev_pitch: self.prev_pitch,
                    width: self.width,
                    height: self.height,
                    step_height: self.step_height,
                    on_ground: self.on_ground,
                    is_collided_horizontally: self.is_collided_horizontally,
                    is_collided_vertically: self.is_collided_vertically,
                    is_collided: self.is_collided,
                    is_air_borne: self.is_air_borne,
                    in_water: self.in_water,
                    is_in_web: self.is_in_web,
                    fall_distance: self.fall_distance,
                    ai_move_speed: self.ai_move_speed,
                    jump_movement_factor: self.jump_movement_factor,
                }
            }

            fn apply_body(&mut self, b: &LivingBody) {
                self.pos_x = b.pos_x;
                self.pos_y = b.pos_y;
                self.pos_z = b.pos_z;
                self.prev_pos_x = b.prev_pos_x;
                self.prev_pos_y = b.prev_pos_y;
                self.prev_pos_z = b.prev_pos_z;
                self.bb = b.bb;
                self.motion_x = b.motion_x;
                self.motion_y = b.motion_y;
                self.motion_z = b.motion_z;
                self.yaw = b.yaw;
                self.pitch = b.pitch;
                self.prev_yaw = b.prev_yaw;
                self.prev_pitch = b.prev_pitch;
                self.step_height = b.step_height;
                self.on_ground = b.on_ground;
                self.is_collided_horizontally = b.is_collided_horizontally;
                self.is_collided_vertically = b.is_collided_vertically;
                self.is_collided = b.is_collided;
                self.is_air_borne = b.is_air_borne;
                self.in_water = b.in_water;
                self.is_in_web = b.is_in_web;
                self.fall_distance = b.fall_distance;
                self.ai_move_speed = b.ai_move_speed;
                self.jump_movement_factor = b.jump_movement_factor;
            }
        }
    };
}

impl_mount_body!(HorsePhysicsState);
impl_mount_body!(PigPhysicsState);
