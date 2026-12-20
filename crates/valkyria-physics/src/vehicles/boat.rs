//! Boat buoyancy, steering and client interpolation.

use super::{VehicleAabb, floor_double, wrap_angle_to_180_double};
use std::f64::consts::PI;

/// `EntityBoat` bounding-box width (`1.5F`).
pub const BOAT_WIDTH: f32 = 1.5;
/// `EntityBoat` bounding-box height (`0.6F`).
pub const BOAT_HEIGHT: f32 = 0.6;
/// `EntityBoat.getMountedYOffset()` (`-0.3`).
pub const BOAT_MOUNTED_Y_OFFSET: f64 = -0.3;
/// `EntityBoat.updateRiderPosition()` forward offset along boat yaw (`0.4`).
pub const BOAT_RIDER_FORWARD_OFFSET: f64 = 0.4;
/// Minimum `EntityBoat.speedMultiplier` (`0.07`).
pub const BOAT_MIN_SPEED_MULTIPLIER: f64 = 0.07;
/// Maximum `EntityBoat.speedMultiplier` (`0.35`).
pub const BOAT_MAX_SPEED_MULTIPLIER: f64 = 0.35;
/// Maximum horizontal speed cap in `EntityBoat.onUpdate()` (`0.35`).
pub const BOAT_MAX_HORIZONTAL_SPEED: f64 = 0.35;
/// Speed threshold for splash particles & high-speed wall break in `EntityBoat.onUpdate()` (`0.2975`).
pub const BOAT_SPLASH_CRASH_SPEED: f64 = 0.2975;
/// Water horizontal drag in `EntityBoat.onUpdate()` (`0.99F` widened to `f64`).
pub const BOAT_WATER_DRAG_XZ: f64 = 0.9900000095367432;
/// Vertical drag in `EntityBoat.onUpdate()` (`0.95F` widened to `f64`).
pub const BOAT_WATER_DRAG_Y: f64 = 0.949999988079071;
/// Ground drag multiplier applied before `moveEntity` when `onGround` (`0.5`).
pub const BOAT_LAND_DRAG: f64 = 0.5;
/// Number of vertical slices sampled in `EntityBoat.onUpdate()` for water buoyancy (`5`).
pub const BOAT_SUBMERSION_SLICES: usize = 5;
/// Boat buoyancy/gravity acceleration constant when `submersion < 1.0` (`0.04F` widened to `f64`).
const BOAT_BUOYANCY_ACCEL: f64 = 0.03999999910593033;
/// Boat upward lift when fully submerged (`submersion >= 1.0`, `0.007F` widened to `f64`).
pub(super) const BOAT_SUBMERGED_LIFT: f64 = 0.007000000216066837;
/// Rider steering impulse factor in `EntityBoat.onUpdate()` (`0.05F` widened to `f64`).
const BOAT_STEER_ACCEL: f64 = 0.05000000074505806;
/// Maximum per-tick yaw turn rate in degrees in `EntityBoat.onUpdate()` (`20.0`).
const BOAT_MAX_YAW_STEP: f64 = 20.0;
/// Read-only world query interface for 1.8.9 `EntityBoat` client physics.
pub trait BoatWorld {
    /// Returns `true` if `bb` overlaps any `Material.water` block
    /// (`World.isAABBInMaterial(bb, Material.water)`).
    fn is_aabb_in_water(&self, bb: VehicleAabb) -> bool;

    /// Appends all solid collision AABBs overlapping `query` into `out`
    /// (`World.getCollidingBoundingBoxes(boat, query)`).
    fn collect_block_aabbs(&self, query: VehicleAabb, out: &mut Vec<VehicleAabb>);

    /// Optional hook for `Blocks.snow_layer` / `Blocks.waterlily` in `EntityBoat.onUpdate`
    /// (lines 294-300), which clear `is_collided_horizontally` when brushed by a boat.
    fn is_fragile_boat_obstacle(&self, _x: i32, _y: i32, _z: i32) -> bool {
        false
    }
}

/// Rider state read by `EntityBoat.onUpdate` (lines 259-264).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BoatRiderInput {
    /// Rider `rotationYaw` in degrees.
    pub yaw: f32,
    /// Rider `moveStrafing` (post-`0.98F`, `+0.98` left, `-0.98` right).
    pub move_strafing: f32,
    /// Rider `moveForward` (post-`0.98F`, `+0.98` forward, `-0.98` backward).
    pub move_forward: f32,
}

/// Exact 1.8.9 client-side `EntityBoat` physics and interpolation state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoatPhysicsState {
    pub pos_x: f64,
    pub pos_y: f64,
    pub pos_z: f64,
    pub prev_pos_x: f64,
    pub prev_pos_y: f64,
    pub prev_pos_z: f64,
    pub bb: VehicleAabb,

    pub motion_x: f64,
    pub motion_y: f64,
    pub motion_z: f64,

    pub yaw: f32,
    pub pitch: f32,
    pub prev_yaw: f32,
    pub prev_pitch: f32,

    /// Vanilla `EntityBoat.isBoatEmpty` (`false` when the local player is riding it).
    pub is_boat_empty: bool,
    /// Dynamic speed multiplier clamped to `[0.07, 0.35]`.
    pub speed_multiplier: f64,

    // Client interpolation targets (`setPositionAndRotation2` / `setVelocity`)
    pub boat_pos_rotation_increments: i32,
    pub boat_x: f64,
    pub boat_y: f64,
    pub boat_z: f64,
    pub boat_yaw: f64,
    pub boat_pitch: f64,
    pub velocity_x: f64,
    pub velocity_y: f64,
    pub velocity_z: f64,

    // Collision flags
    pub on_ground: bool,
    pub is_collided_horizontally: bool,
    pub is_collided_vertically: bool,
    pub is_collided: bool,

    // Visual/damage wobble state (`DataWatcher` 17/18/19)
    pub time_since_hit: i32,
    pub forward_direction: i32,
    pub damage_taken: f32,

    // Per-tick diagnostics
    /// Water submersion fraction from the 5-slice check (`0.0, 0.2, 0.4, 0.6, 0.8, or 1.0`).
    pub last_submersion: f64,
    /// `true` when horizontal speed exceeded `0.2975` (splash particle threshold).
    pub splash_active: bool,
    /// `true` when `is_collided_horizontally && horiz_speed_before > 0.2975`
    /// (would break into 3 planks + 2 sticks server-side; client stays gentle).
    pub would_crash_on_impact: bool,
}

impl BoatPhysicsState {
    /// Creates a new `EntityBoat` at `(x, y, z)` with vanilla defaults
    /// (`width = 1.5F`, `height = 0.6F`, `speedMultiplier = 0.07`, `isBoatEmpty = true`).
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        let bb = VehicleAabb::for_entity(x, y, z, BOAT_WIDTH, BOAT_HEIGHT);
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
            is_boat_empty: true,
            speed_multiplier: BOAT_MIN_SPEED_MULTIPLIER,
            boat_pos_rotation_increments: 0,
            boat_x: x,
            boat_y: y,
            boat_z: z,
            boat_yaw: 0.0,
            boat_pitch: 0.0,
            velocity_x: 0.0,
            velocity_y: 0.0,
            velocity_z: 0.0,
            on_ground: false,
            is_collided_horizontally: false,
            is_collided_vertically: false,
            is_collided: false,
            time_since_hit: 0,
            forward_direction: 1,
            damage_taken: 0.0,
            last_submersion: 0.0,
            splash_active: false,
            would_crash_on_impact: false,
        }
    }

    /// Sets rotation with vanilla 1.8.9 `% 360.0F` wrap (`Entity.setRotation`, `Entity.java:222-225`).
    #[inline]
    pub fn set_rotation(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw % 360.0_f32;
        self.pitch = pitch % 360.0_f32;
    }

    /// Sets boat position and rebuilds its `1.5 x 0.6` AABB (`Entity.setPosition`).
    #[inline]
    pub fn set_position(&mut self, x: f64, y: f64, z: f64) {
        self.pos_x = x;
        self.pos_y = y;
        self.pos_z = z;
        self.bb = VehicleAabb::for_entity(x, y, z, BOAT_WIDTH, BOAT_HEIGHT);
    }

    /// Recomputes `(pos_x, pos_y, pos_z)` from the current AABB (`Entity.resetPositionToBB`).
    #[inline]
    fn reset_position_to_bb(&mut self) {
        self.pos_x = (self.bb.min_x + self.bb.max_x) / 2.0;
        self.pos_y = self.bb.min_y;
        self.pos_z = (self.bb.min_z + self.bb.max_z) / 2.0;
    }

    /// Sets `isBoatEmpty` (`false` when local player mounts via `S1B`, `true` otherwise).
    #[inline]
    pub fn set_is_boat_empty(&mut self, empty: bool) {
        self.is_boat_empty = empty;
    }

    /// Applies an incoming `S12PacketEntityVelocity` (`EntityBoat.setVelocity`).
    #[inline]
    pub fn set_velocity(&mut self, vx: f64, vy: f64, vz: f64) {
        self.velocity_x = vx;
        self.velocity_y = vy;
        self.velocity_z = vz;
        self.motion_x = vx;
        self.motion_y = vy;
        self.motion_z = vz;
    }

    /// Applies an incoming server position/rotation update (`EntityBoat.setPositionAndRotation2`,
    /// lines 128-164).
    #[allow(clippy::too_many_arguments)]
    pub fn set_position_and_rotation2(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        pos_rotation_increments: i32,
        teleport: bool,
        has_rider: bool,
    ) {
        if teleport && has_rider {
            self.prev_pos_x = x;
            self.prev_pos_y = y;
            self.prev_pos_z = z;
            self.set_rotation(yaw, pitch);
            self.boat_pos_rotation_increments = 0;
            self.set_position(x, y, z);
            self.motion_x = 0.0;
            self.motion_y = 0.0;
            self.motion_z = 0.0;
            self.velocity_x = 0.0;
            self.velocity_y = 0.0;
            self.velocity_z = 0.0;
        } else {
            if self.is_boat_empty {
                self.boat_pos_rotation_increments = pos_rotation_increments + 5;
            } else {
                let dx = x - self.pos_x;
                let dy = y - self.pos_y;
                let dz = z - self.pos_z;
                let dist_sq = dx * dx + dy * dy + dz * dz;
                if !(dist_sq > 1.0) {
                    return;
                }
                self.boat_pos_rotation_increments = 3;
            }

            self.boat_x = x;
            self.boat_y = y;
            self.boat_z = z;
            self.boat_yaw = yaw as f64;
            self.boat_pitch = pitch as f64;
            self.motion_x = self.velocity_x;
            self.motion_y = self.velocity_y;
            self.motion_z = self.velocity_z;
        }
    }

    /// Exact 5-slice vertical water submersion check from `EntityBoat.onUpdate` (lines 187-199).
    ///
    /// Samples 5 equal horizontal slabs spanning `[bb.min_y - 0.125, bb.max_y - 0.125]`
    /// and accumulates `0.2` per submerged slice (`0.0..=1.0`).
    pub fn compute_water_submersion(&self, world: &dyn BoatWorld) -> f64 {
        let mut submersion = 0.0;
        let slices = BOAT_SUBMERSION_SLICES as f64;
        let height = self.bb.max_y - self.bb.min_y;

        for i in 0..BOAT_SUBMERSION_SLICES {
            let min_y = self.bb.min_y + height * (i as f64) / slices - 0.125;
            let max_y = self.bb.min_y + height * ((i + 1) as f64) / slices - 0.125;
            let slice_bb = VehicleAabb::new(self.bb.min_x, min_y, self.bb.min_z, self.bb.max_x, max_y, self.bb.max_z);
            if world.is_aabb_in_water(slice_bb) {
                submersion += 1.0 / slices;
            }
        }
        submersion
    }

    /// Exact rider world position from `EntityBoat.updateRiderPosition` (lines 367-373).
    #[inline]
    pub fn rider_position(&self, rider_y_offset: f64) -> (f64, f64, f64) {
        let rad = (self.yaw as f64) * PI / 180.0;
        let ox = rad.cos() * BOAT_RIDER_FORWARD_OFFSET;
        let oz = rad.sin() * BOAT_RIDER_FORWARD_OFFSET;
        (
            self.pos_x + ox,
            self.pos_y + BOAT_MOUNTED_Y_OFFSET + rider_y_offset,
            self.pos_z + oz,
        )
    }

    /// Linearly interpolated render position for `partial_ticks` in `[0.0, 1.0]`.
    #[inline]
    pub fn interpolated_position(&self, partial_ticks: f64) -> (f64, f64, f64) {
        (
            self.prev_pos_x + (self.pos_x - self.prev_pos_x) * partial_ticks,
            self.prev_pos_y + (self.pos_y - self.prev_pos_y) * partial_ticks,
            self.prev_pos_z + (self.pos_z - self.prev_pos_z) * partial_ticks,
        )
    }

    /// Resolves Y -> X -> Z AABB collision for the boat (`Entity.moveEntity` with `stepHeight = 0`).
    fn move_entity(&mut self, mut dx: f64, mut dy: f64, mut dz: f64, world: &dyn BoatWorld) {
        let orig_x = dx;
        let orig_y = dy;
        let orig_z = dz;

        let mut boxes = Vec::new();
        world.collect_block_aabbs(self.bb.add_coord(dx, dy, dz), &mut boxes);

        [dx, dy, dz] = crate::movement::resolve(&mut self.bb, [dx, dy, dz], &boxes);

        self.reset_position_to_bb();
        self.is_collided_horizontally = orig_x != dx || orig_z != dz;
        self.is_collided_vertically = orig_y != dy;
        self.on_ground = self.is_collided_vertically && orig_y < 0.0;
        self.is_collided = self.is_collided_horizontally || self.is_collided_vertically;

        if orig_x != dx {
            self.motion_x = 0.0;
        }
        if orig_y != dy {
            self.motion_y = 0.0;
        }
        if orig_z != dz {
            self.motion_z = 0.0;
        }
    }

    /// Advances boat physics by one 50ms tick matching `EntityBoat.onUpdate()` (lines 174-346).
    ///
    /// - When `self.is_boat_empty` is `true`, runs the vanilla client interpolation/drift path.
    /// - When `self.is_boat_empty` is `false` (local player riding), runs full 5-slice buoyancy,
    ///   rider yaw+strafe steering, `0.07..=0.35` speed multiplier ramp, `0.5` ground drag,
    ///   Y->X->Z AABB wall collision, `0.99`/`0.95` drag, and `±20°/tick` smooth yaw steering.
    pub fn tick(&mut self, rider: Option<BoatRiderInput>, world: &dyn BoatWorld) {
        if self.time_since_hit > 0 {
            self.time_since_hit -= 1;
        }
        if self.damage_taken > 0.0_f32 {
            self.damage_taken -= 1.0_f32;
        }

        self.prev_pos_x = self.pos_x;
        self.prev_pos_y = self.pos_y;
        self.prev_pos_z = self.pos_z;
        self.prev_yaw = self.yaw;
        self.prev_pitch = self.pitch;

        let submersion = self.compute_water_submersion(world);
        self.last_submersion = submersion;

        let horiz_speed_before = (self.motion_x * self.motion_x + self.motion_z * self.motion_z).sqrt();
        self.splash_active = horiz_speed_before > BOAT_SPLASH_CRASH_SPEED;
        self.would_crash_on_impact = false;

        if self.is_boat_empty {
            // Client empty-boat interpolation / coasting branch (lines 221-246)
            if self.boat_pos_rotation_increments > 0 {
                let inc = self.boat_pos_rotation_increments as f64;
                let nx = self.pos_x + (self.boat_x - self.pos_x) / inc;
                let ny = self.pos_y + (self.boat_y - self.pos_y) / inc;
                let nz = self.pos_z + (self.boat_z - self.pos_z) / inc;
                let dyaw = wrap_angle_to_180_double(self.boat_yaw - self.yaw as f64);
                self.yaw = (self.yaw as f64 + dyaw / inc) as f32;
                self.pitch = (self.pitch as f64 + (self.boat_pitch - self.pitch as f64) / inc) as f32;
                self.boat_pos_rotation_increments -= 1;
                self.set_position(nx, ny, nz);
                self.set_rotation(self.yaw, self.pitch);
            } else {
                let nx = self.pos_x + self.motion_x;
                let ny = self.pos_y + self.motion_y;
                let nz = self.pos_z + self.motion_z;
                self.set_position(nx, ny, nz);
                if self.on_ground {
                    self.motion_x *= BOAT_LAND_DRAG;
                    self.motion_y *= BOAT_LAND_DRAG;
                    self.motion_z *= BOAT_LAND_DRAG;
                }
                self.motion_x *= BOAT_WATER_DRAG_XZ;
                self.motion_y *= BOAT_WATER_DRAG_Y;
                self.motion_z *= BOAT_WATER_DRAG_XZ;
            }
            return;
        }

        // Piloted boat physics branch (lines 247-346)
        // 1. Water buoyancy / gravity (lines 248-257)
        if submersion < 1.0 {
            let buoyancy = submersion * 2.0 - 1.0;
            self.motion_y += BOAT_BUOYANCY_ACCEL * buoyancy;
        } else {
            if self.motion_y < 0.0 {
                self.motion_y /= 2.0;
            }
            self.motion_y += BOAT_SUBMERGED_LIFT;
        }

        // 2. Rider thrust & yaw/strafe steering (lines 259-264)
        if let Some(r) = rider {
            let steer_deg = r.yaw + -r.move_strafing * 90.0_f32;
            let steer_rad = (steer_deg * 3.1415927_f32 / 180.0_f32) as f64;
            let fwd = r.move_forward as f64;
            self.motion_x += -steer_rad.sin() * self.speed_multiplier * fwd * BOAT_STEER_ACCEL;
            self.motion_z += steer_rad.cos() * self.speed_multiplier * fwd * BOAT_STEER_ACCEL;
        }

        // 3. Horizontal speed cap at 0.35 (lines 266-272)
        let mut horiz_speed = (self.motion_x * self.motion_x + self.motion_z * self.motion_z).sqrt();
        if horiz_speed > BOAT_MAX_HORIZONTAL_SPEED {
            let scale = BOAT_MAX_HORIZONTAL_SPEED / horiz_speed;
            self.motion_x *= scale;
            self.motion_z *= scale;
            horiz_speed = BOAT_MAX_HORIZONTAL_SPEED;
        }

        // 4. Speed multiplier acceleration/decay in [0.07, 0.35] (lines 274-284)
        if horiz_speed > horiz_speed_before && self.speed_multiplier < BOAT_MAX_SPEED_MULTIPLIER {
            self.speed_multiplier += (BOAT_MAX_SPEED_MULTIPLIER - self.speed_multiplier) / 35.0;
            if self.speed_multiplier > BOAT_MAX_SPEED_MULTIPLIER {
                self.speed_multiplier = BOAT_MAX_SPEED_MULTIPLIER;
            }
        } else {
            self.speed_multiplier -= (self.speed_multiplier - BOAT_MIN_SPEED_MULTIPLIER) / 35.0;
            if self.speed_multiplier < BOAT_MIN_SPEED_MULTIPLIER {
                self.speed_multiplier = BOAT_MIN_SPEED_MULTIPLIER;
            }
        }

        // 5. Snow layer / lily pad pass-through check (lines 286-302)
        for corner in 0..4 {
            let bx = floor_double(self.pos_x + ((corner % 2) as f64 - 0.5) * 0.8);
            let bz = floor_double(self.pos_z + ((corner / 2) as f64 - 0.5) * 0.8);
            for dy_off in 0..2 {
                let by = floor_double(self.pos_y) + dy_off;
                if world.is_fragile_boat_obstacle(bx, by, bz) {
                    self.is_collided_horizontally = false;
                }
            }
        }

        // 6. Ground drag before movement (lines 304-308)
        if self.on_ground {
            self.motion_x *= BOAT_LAND_DRAG;
            self.motion_y *= BOAT_LAND_DRAG;
            self.motion_z *= BOAT_LAND_DRAG;
        }

        // 7. AABB movement & wall collision (line 310)
        self.move_entity(self.motion_x, self.motion_y, self.motion_z, world);

        // 8. Water/air drag & crash threshold check (lines 311-315)
        if !self.is_collided_horizontally || !(horiz_speed_before > BOAT_SPLASH_CRASH_SPEED) {
            self.motion_x *= BOAT_WATER_DRAG_XZ;
            self.motion_y *= BOAT_WATER_DRAG_Y;
            self.motion_z *= BOAT_WATER_DRAG_XZ;
        } else {
            self.would_crash_on_impact = true;
        }

        // 9. Smooth yaw alignment toward travel vector, clamped to ±20 deg/tick (lines 328-346)
        self.pitch = 0.0_f32;
        let mut target_yaw = self.yaw as f64;
        let dx = self.prev_pos_x - self.pos_x;
        let dz = self.prev_pos_z - self.pos_z;
        if dx * dx + dz * dz > 0.001 {
            target_yaw = ((crate::projectiles_and_items::mc_atan2(dz, dx) * 180.0 / PI) as f32) as f64;
        }

        let mut delta_yaw = wrap_angle_to_180_double(target_yaw - self.yaw as f64);
        if delta_yaw > BOAT_MAX_YAW_STEP {
            delta_yaw = BOAT_MAX_YAW_STEP;
        }
        if delta_yaw < -BOAT_MAX_YAW_STEP {
            delta_yaw = -BOAT_MAX_YAW_STEP;
        }

        self.yaw = (self.yaw as f64 + delta_yaw) as f32;
        self.set_rotation(self.yaw, self.pitch);
    }
}
