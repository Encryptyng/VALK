use crate::vehicles::wrap_angle_to_180_float;
use crate::{Aabb, PhysicsWorld};
use valkyria_core::jmath;

/// Vanilla 1.8.9 `EntityPig` bounding-box width (`0.9F`).
pub const PIG_WIDTH: f32 = 0.9;
/// Vanilla 1.8.9 `EntityPig` bounding-box height (`0.9F`).
pub const PIG_HEIGHT: f32 = 0.9;
/// Vanilla 1.8.9 `EntityLivingBase` default step height retained by `EntityPig` (`0.6F`).
pub const PIG_STEP_HEIGHT: f32 = 0.6;
/// Vanilla 1.8.9 `EntityPig` base movement speed attribute (`0.25`).
pub const PIG_MOVEMENT_SPEED: f64 = 0.25;
/// Vanilla 1.8.9 `EntityAIControlledByPlayer` max speed for `EntityPig` (`0.3F`).
pub const PIG_CONTROLLED_MAX_SPEED: f32 = 0.3;

/// Rider state read by `EntityPig` & `EntityAIControlledByPlayer`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PigRiderInput {
    pub yaw: f32,
    pub pitch: f32,
    /// `EntityPig.canBeSteered()`: `true` only when the rider's held item is `Items.carrot_on_a_stick`.
    pub holding_carrot_on_a_stick: bool,
}

/// Exact vanilla 1.8.9 `EntityPig` + `EntityAIControlledByPlayer` physics state.
///
/// Matches `net.minecraft.entity.passive.EntityPig`, `EntityAIControlledByPlayer`,
/// `EntityMoveHelper`, and `EntityLivingBase.moveEntityWithHeading`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PigPhysicsState {
    pub pos_x: f64,
    pub pos_y: f64,
    pub pos_z: f64,
    pub prev_pos_x: f64,
    pub prev_pos_y: f64,
    pub prev_pos_z: f64,
    pub bb: Aabb,

    pub motion_x: f64,
    pub motion_y: f64,
    pub motion_z: f64,

    pub yaw: f32,
    pub pitch: f32,
    pub prev_yaw: f32,
    pub prev_pitch: f32,

    pub width: f32,
    pub height: f32,
    pub step_height: f32,

    pub on_ground: bool,
    pub is_collided_horizontally: bool,
    pub is_collided_vertically: bool,
    pub is_collided: bool,
    pub is_air_borne: bool,
    pub in_water: bool,
    pub is_in_web: bool,
    pub fall_distance: f32,

    pub saddled: bool,
    /// `SharedMonsterAttributes.movementSpeed` (`0.25`).
    pub movement_speed: f64,
    /// `EntityLivingBase.landMovementFactor` (`getAIMoveSpeed()`).
    pub ai_move_speed: f32,
    /// `EntityLivingBase.jumpMovementFactor` (`0.02F`).
    pub jump_movement_factor: f32,

    /// `EntityAIControlledByPlayer` fields (`maxSpeed = 0.3F`).
    pub max_speed: f32,
    pub current_speed: f32,
    pub speed_boosted: bool,
    pub speed_boost_time: i32,
    pub max_speed_boost_time: i32,
    pub ai_controlled_active: bool,

    pub move_strafing: f32,
    pub move_forward: f32,
    pub is_jumping: bool,
    pub jump_ticks: i32,
}

impl PigPhysicsState {
    /// Creates a new `EntityPig` at `(x, y, z)` with vanilla 1.8.9 defaults
    /// (`width = 0.9F`, `height = 0.9F`, `stepHeight = 0.6F`, `movementSpeed = 0.25`,
    /// `maxSpeed = 0.3F`, `saddled = true`).
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        let bb = Aabb::for_entity(x, y, z, PIG_WIDTH, PIG_HEIGHT);
        Self {
            pos_x: x,
            pos_y: y,
            pos_z: z,
            prev_pos_x: x,
            prev_pos_y: y,
            prev_pos_z: z,
            bb,
            motion_x: 0.0,
            motion_y: 0.0,
            motion_z: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            prev_yaw: 0.0,
            prev_pitch: 0.0,
            width: PIG_WIDTH,
            height: PIG_HEIGHT,
            step_height: PIG_STEP_HEIGHT,
            on_ground: false,
            is_collided_horizontally: false,
            is_collided_vertically: false,
            is_collided: false,
            is_air_borne: false,
            in_water: false,
            is_in_web: false,
            fall_distance: 0.0,
            saddled: true,
            movement_speed: PIG_MOVEMENT_SPEED,
            ai_move_speed: 0.0_f32,
            jump_movement_factor: 0.02_f32,
            max_speed: PIG_CONTROLLED_MAX_SPEED,
            current_speed: 0.0_f32,
            speed_boosted: false,
            speed_boost_time: 0,
            max_speed_boost_time: 0,
            ai_controlled_active: false,
            move_strafing: 0.0_f32,
            move_forward: 0.0_f32,
            is_jumping: false,
            jump_ticks: 0,
        }
    }

    /// Sets pig world position and updates its bounding box (`Entity.setPosition`).
    pub fn set_position(&mut self, x: f64, y: f64, z: f64) {
        self.pos_x = x;
        self.pos_y = y;
        self.pos_z = z;
        self.bb = Aabb::for_entity(x, y, z, self.width, self.height);
    }

    /// Sets pig rotation modulo `360.0F` (`Entity.setRotation`).
    pub fn set_rotation(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw % 360.0_f32;
        self.pitch = pitch % 360.0_f32;
    }

    /// Triggers `EntityAIControlledByPlayer.boostSpeed()` with explicit `max_boost_ticks`
    /// (`rand.nextInt(841) + 140` in vanilla).
    pub fn boost_speed(&mut self, max_boost_ticks: i32) {
        self.speed_boosted = true;
        self.speed_boost_time = 0;
        self.max_speed_boost_time = max_boost_ticks.max(1);
    }

    /// Advances the pig simulation by one vanilla 1.8.9 server tick
    /// (`EntityPig.onUpdate` -> `EntityLivingBase.onLivingUpdate` -> `EntityAIControlledByPlayer`
    /// -> `EntityLivingBase.moveEntityWithHeading`).
    pub fn tick(&mut self, rider: Option<PigRiderInput>, world: &dyn PhysicsWorld) {
        let mut body = self.to_body();

        body.begin_tick(world, &mut self.jump_ticks);

        // EntityLiving.updateEntityActionState() -> EntityAIControlledByPlayer + EntityMoveHelper
        let should_steer = rider
            .map(|r| self.speed_boosted || r.holding_carrot_on_a_stick)
            .unwrap_or(false);
        if should_steer {
            if !self.ai_controlled_active {
                self.ai_controlled_active = true;
                self.current_speed = 0.0_f32;
            }
            if let Some(r) = rider {
                let mut dyaw = wrap_angle_to_180_float(r.yaw - body.yaw) * 0.5_f32;
                if dyaw > 5.0_f32 {
                    dyaw = 5.0_f32;
                }
                if dyaw < -5.0_f32 {
                    dyaw = -5.0_f32;
                }
                body.yaw = wrap_angle_to_180_float(body.yaw + dyaw);

                if self.current_speed < self.max_speed {
                    self.current_speed += (self.max_speed - self.current_speed) * 0.01_f32;
                }
                if self.current_speed > self.max_speed {
                    self.current_speed = self.max_speed;
                }

                let mut speed = self.current_speed;
                if self.speed_boosted {
                    let prev_time = self.speed_boost_time;
                    self.speed_boost_time += 1;
                    if prev_time > self.max_speed_boost_time {
                        self.speed_boosted = false;
                    }
                    let phase = (self.speed_boost_time as f32) / (self.max_speed_boost_time.max(1) as f32);
                    speed += speed * 1.15_f32 * jmath::sin(phase * 3.1415927_f32);
                }

                // Exact EntityAIControlledByPlayer.updateTask() line 159
                body.move_entity_with_heading(0.0_f32, speed, world);
            }
        } else if self.ai_controlled_active {
            self.ai_controlled_active = false;
            self.speed_boosted = false;
            self.current_speed = 0.0_f32;
        }

        // EntityMoveHelper.onUpdateMoveHelper() clears moveForward to 0.0F when idle
        self.move_forward = 0.0_f32;

        // EntityLivingBase jump handling
        if self.is_jumping {
            if body.in_water || body.is_in_lava(world) {
                body.motion_y += 0.03999999910593033;
            } else if body.on_ground && self.jump_ticks == 0 {
                body.motion_y = 0.42_f32 as f64;
                body.is_air_borne = true;
                self.jump_ticks = 10;
            }
        } else {
            self.jump_ticks = 0;
        }

        // EntityLivingBase.onLivingUpdate() travel
        self.move_strafing *= 0.98_f32;
        self.move_forward *= 0.98_f32;
        body.move_entity_with_heading(self.move_strafing, self.move_forward, world);

        self.apply_body(&body);
    }
}
