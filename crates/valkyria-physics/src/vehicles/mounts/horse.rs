use crate::vehicles::RidingController;
use crate::{Aabb, PhysicsWorld};
use valkyria_core::jmath;

/// Vanilla 1.8.9 `EntityHorse` bounding-box width (`1.4F`).
pub const HORSE_WIDTH: f32 = 1.4;
/// Vanilla 1.8.9 `EntityHorse` bounding-box height (`1.6F`).
pub const HORSE_HEIGHT: f32 = 1.6;
/// Vanilla 1.8.9 `EntityHorse` step height while ridden & saddled (`1.0F`).
pub const HORSE_RIDDEN_STEP_HEIGHT: f32 = 1.0;
/// Vanilla 1.8.9 `EntityHorse` step height when unmounted/unsaddled (`0.5F`).
pub const HORSE_UNMOUNTED_STEP_HEIGHT: f32 = 0.5;
/// Representative vanilla `EntityHorse` base movement speed attribute (`0.225`).
pub const HORSE_DEFAULT_SPEED: f64 = 0.225;
/// Representative vanilla `EntityHorse` base `horse.jumpStrength` attribute (`0.7`).
pub const HORSE_DEFAULT_JUMP_STRENGTH: f64 = 0.7;

/// Rider steering state read by `EntityHorse.moveEntityWithHeading`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HorseRiderInput {
    pub yaw: f32,
    pub pitch: f32,
    /// Post-`0.98F` rider `moveStrafing` (scaled by `0.5F` inside `EntityHorse`).
    pub move_strafing: f32,
    /// Post-`0.98F` rider `moveForward` (scaled by `0.25F` when `<= 0.0F`).
    pub move_forward: f32,
}

/// Exact vanilla 1.8.9 `EntityHorse` physics and jump state.
///
/// Matches `net.minecraft.entity.passive.EntityHorse` (`onUpdate`, `onLivingUpdate`,
/// `moveEntityWithHeading`, `setJumpPower`, `isMovementBlocked`) and reuses
/// [`RidingController::horse_jump_velocity_scale`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HorsePhysicsState {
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

    /// Horse attributes & flags.
    pub tamed: bool,
    pub saddled: bool,
    pub horse_type: i32,
    /// `SharedMonsterAttributes.movementSpeed` attribute value.
    pub movement_speed: f64,
    /// `EntityHorse.horseJumpStrength` attribute value.
    pub jump_strength: f64,
    /// `EntityLivingBase.landMovementFactor` (`getAIMoveSpeed()`), initialized to `0.0F`.
    pub ai_move_speed: f32,
    /// `EntityLivingBase.jumpMovementFactor`, initialized to `0.02F`.
    pub jump_movement_factor: f32,

    /// Pending charged jump velocity scale set by [`Self::set_jump_power`] (`0.0` or `0.4..=1.0`).
    pub jump_power: f32,
    /// Exact `EntityHorse.horseJumping` flag.
    pub horse_jumping: bool,
    /// Jump Boost potion level (`0` = none, `1` = Jump Boost I, ...).
    pub jump_boost_level: i32,
    /// Exact `EntityHorse.isRearing()` state.
    pub is_rearing: bool,
    /// Exact `EntityHorse.field_110294_bI` (`allowStandSliding`) flag set in `setJumpPower`.
    pub allow_stand_sliding: bool,
    /// Exact `EntityHorse.jumpRearingCounter` (`1..=20` while rearing).
    pub jump_rearing_counter: i32,
    /// Exact `EntityHorse.isEatingHaystack()`.
    pub is_eating_haystack: bool,

    /// `EntityLivingBase` travel inputs (when unmounted).
    pub move_strafing: f32,
    pub move_forward: f32,
    pub is_jumping: bool,
    pub jump_ticks: i32,
}

impl HorsePhysicsState {
    /// Creates a new `EntityHorse` at `(x, y, z)` with vanilla 1.8.9 defaults
    /// (`width = 1.4F`, `height = 1.6F`, `stepHeight = 0.6F` before first move,
    /// `movementSpeed = 0.225`, `jumpStrength = 0.7`, `tamed = true`, `saddled = true`).
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        let bb = Aabb::for_entity(x, y, z, HORSE_WIDTH, HORSE_HEIGHT);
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
            width: HORSE_WIDTH,
            height: HORSE_HEIGHT,
            step_height: 0.6_f32,
            on_ground: false,
            is_collided_horizontally: false,
            is_collided_vertically: false,
            is_collided: false,
            is_air_borne: false,
            in_water: false,
            is_in_web: false,
            fall_distance: 0.0,
            tamed: true,
            saddled: true,
            horse_type: 0,
            movement_speed: HORSE_DEFAULT_SPEED,
            jump_strength: HORSE_DEFAULT_JUMP_STRENGTH,
            ai_move_speed: 0.0_f32,
            jump_movement_factor: 0.02_f32,
            jump_power: 0.0_f32,
            horse_jumping: false,
            jump_boost_level: 0,
            is_rearing: false,
            allow_stand_sliding: false,
            jump_rearing_counter: 0,
            is_eating_haystack: false,
            move_strafing: 0.0_f32,
            move_forward: 0.0_f32,
            is_jumping: false,
            jump_ticks: 0,
        }
    }

    /// Sets horse world position and updates its bounding box (`Entity.setPosition`).
    pub fn set_position(&mut self, x: f64, y: f64, z: f64) {
        self.pos_x = x;
        self.pos_y = y;
        self.pos_z = z;
        self.bb = Aabb::for_entity(x, y, z, self.width, self.height);
    }

    /// Sets horse rotation modulo `360.0F` (`Entity.setRotation`).
    pub fn set_rotation(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw % 360.0_f32;
        self.pitch = pitch % 360.0_f32;
    }

    /// Exact `EntityHorse.setJumpPower(int)` (`EntityHorse.java:1230-1245`),
    /// delegating the power curve to [`RidingController::horse_jump_velocity_scale`].
    pub fn set_jump_power(&mut self, action_param: i32) {
        if self.saddled {
            if action_param >= 0 {
                self.allow_stand_sliding = true;
                self.jump_rearing_counter = 1;
                self.is_rearing = true;
            }
            self.jump_power = RidingController::horse_jump_velocity_scale(action_param);
        }
    }

    /// Returns `EntityHorse.isHorseJumping()`.
    #[inline]
    pub const fn is_horse_jumping(&self) -> bool {
        self.horse_jumping
    }

    /// Advances the horse simulation by one vanilla 1.8.9 server tick
    /// (`EntityHorse.onUpdate` -> `EntityLivingBase.onLivingUpdate` -> `EntityHorse.moveEntityWithHeading`).
    pub fn tick(&mut self, rider: Option<HorseRiderInput>, world: &dyn PhysicsWorld) {
        let mut body = self.to_body();

        body.begin_tick(world, &mut self.jump_ticks);

        let movement_blocked = (rider.is_some() && self.saddled) || self.is_eating_haystack || self.is_rearing;
        if movement_blocked {
            self.is_jumping = false;
            self.move_strafing = 0.0;
            self.move_forward = 0.0;
        }

        if self.is_jumping {
            if body.in_water || body.is_in_lava(world) {
                body.motion_y += 0.03999999910593033;
            } else if body.on_ground && self.jump_ticks == 0 {
                body.motion_y = 0.42_f32 as f64;
                if self.jump_boost_level != 0 {
                    body.motion_y += ((self.jump_boost_level as f32) * 0.1_f32) as f64;
                }
                body.is_air_borne = true;
                self.jump_ticks = 10;
            }
        } else {
            self.jump_ticks = 0;
        }

        self.move_strafing *= 0.98_f32;
        self.move_forward *= 0.98_f32;

        // EntityHorse.moveEntityWithHeading(float var1, float var2) (lines 948-1012)
        if let Some(r) = rider
            && self.saddled
        {
            body.yaw = r.yaw;
            body.prev_yaw = r.yaw;
            body.pitch = r.pitch * 0.5_f32;
            body.set_rotation(body.yaw, body.pitch);

            let mut strafe = r.move_strafing * 0.5_f32;
            let mut forward = r.move_forward;
            if forward <= 0.0_f32 {
                forward *= 0.25_f32;
            }

            if body.on_ground && self.jump_power == 0.0_f32 && self.is_rearing && !self.allow_stand_sliding {
                strafe = 0.0;
                forward = 0.0;
            }

            if self.jump_power > 0.0_f32 && !self.horse_jumping && body.on_ground {
                body.motion_y = self.jump_strength * (self.jump_power as f64);
                if self.jump_boost_level != 0 {
                    body.motion_y += ((self.jump_boost_level as f32) * 0.1_f32) as f64;
                }
                self.horse_jumping = true;
                body.is_air_borne = true;
                if forward > 0.0_f32 {
                    let s = jmath::sin(body.yaw * 3.1415927_f32 / 180.0_f32);
                    let c = jmath::cos(body.yaw * 3.1415927_f32 / 180.0_f32);
                    body.motion_x += (-0.4_f32 * s * self.jump_power) as f64;
                    body.motion_z += (0.4_f32 * c * self.jump_power) as f64;
                }
                self.jump_power = 0.0_f32;
            }

            body.step_height = HORSE_RIDDEN_STEP_HEIGHT;
            // Exact vanilla order: jumpMovementFactor reads previous tick's landMovementFactor
            // BEFORE setAIMoveSpeed updates it!
            body.jump_movement_factor = body.ai_move_speed * 0.1_f32;
            body.ai_move_speed = self.movement_speed as f32;
            body.move_entity_with_heading(strafe, forward, world);

            if body.on_ground {
                self.jump_power = 0.0_f32;
                self.horse_jumping = false;
            }
        } else {
            body.step_height = HORSE_UNMOUNTED_STEP_HEIGHT;
            body.jump_movement_factor = 0.02_f32;
            body.move_entity_with_heading(self.move_strafing, self.move_forward, world);
        }

        // EntityHorse.onUpdate() post-super rearing decay (lines 818-860)
        if self.jump_rearing_counter > 0 {
            self.jump_rearing_counter += 1;
            if self.jump_rearing_counter > 20 {
                self.jump_rearing_counter = 0;
                self.is_rearing = false;
            }
        }
        if !self.is_rearing {
            self.allow_stand_sliding = false;
        }

        self.apply_body(&body);
    }
}
