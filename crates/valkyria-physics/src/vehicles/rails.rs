//! Rail shapes, minecart interpolation and render poses.

use super::{Vec3d, VehicleAabb, floor_double, wrap_angle_to_180_double, wrap_angle_to_180_float};
use std::f64::consts::PI;

/// `EntityMinecart` bounding-box width (`0.98F`).
pub const MINECART_WIDTH: f32 = 0.98;
/// `EntityMinecart` bounding-box height (`0.7F`).
pub const MINECART_HEIGHT: f32 = 0.7;
/// `EntityMinecart.getMountedYOffset()` (`0.0`).
pub const MINECART_MOUNTED_Y_OFFSET: f64 = 0.0;
/// `RenderMinecart.doRender` tangent sample half-span (`0.3F` widened to `f64`).
pub const MINECART_RAIL_SAMPLE_OFFSET: f64 = 0.30000001192092896;
/// Vertical offset above rail block floor in `EntityMinecart.func_70489_a` (`0.0625`).
pub const MINECART_RAIL_Y_OFFSET: f64 = 0.0625;
/// All 10 vanilla 1.8.9 rail shapes (`BlockRailBase.EnumRailDirection`, metadata `0..=9`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum RailShape {
    NorthSouth = 0,
    EastWest = 1,
    AscendingEast = 2,
    AscendingWest = 3,
    AscendingNorth = 4,
    AscendingSouth = 5,
    SouthEast = 6,
    SouthWest = 7,
    NorthWest = 8,
    NorthEast = 9,
}

/// Exact vanilla `EntityMinecart.matrix` (lines 36-47) indexed by `RailShape as usize`.
const RAIL_MATRIX: [[[i32; 3]; 2]; 10] = [
    [[0, 0, -1], [0, 0, 1]],  // 0: NORTH_SOUTH
    [[-1, 0, 0], [1, 0, 0]],  // 1: EAST_WEST
    [[-1, -1, 0], [1, 0, 0]], // 2: ASCENDING_EAST
    [[-1, 0, 0], [1, -1, 0]], // 3: ASCENDING_WEST
    [[0, 0, -1], [0, -1, 1]], // 4: ASCENDING_NORTH
    [[0, -1, -1], [0, 0, 1]], // 5: ASCENDING_SOUTH
    [[0, 0, 1], [1, 0, 0]],   // 6: SOUTH_EAST
    [[0, 0, 1], [-1, 0, 0]],  // 7: SOUTH_WEST
    [[0, 0, -1], [-1, 0, 0]], // 8: NORTH_WEST
    [[0, 0, -1], [1, 0, 0]],  // 9: NORTH_EAST
];

impl RailShape {
    /// All 10 vanilla 1.8.9 rail shapes in metadata order `0..=9`.
    pub const ALL: [RailShape; 10] = [
        Self::NorthSouth,
        Self::EastWest,
        Self::AscendingEast,
        Self::AscendingWest,
        Self::AscendingNorth,
        Self::AscendingSouth,
        Self::SouthEast,
        Self::SouthWest,
        Self::NorthWest,
        Self::NorthEast,
    ];

    /// Decodes a rail block metadata value (`0..=9`) into its `RailShape`.
    #[inline]
    pub const fn from_metadata(meta: u8) -> Option<Self> {
        match meta {
            0 => Some(Self::NorthSouth),
            1 => Some(Self::EastWest),
            2 => Some(Self::AscendingEast),
            3 => Some(Self::AscendingWest),
            4 => Some(Self::AscendingNorth),
            5 => Some(Self::AscendingSouth),
            6 => Some(Self::SouthEast),
            7 => Some(Self::SouthWest),
            8 => Some(Self::NorthWest),
            9 => Some(Self::NorthEast),
            _ => None,
        }
    }

    /// Metadata index `0..=9` (`EnumRailDirection.getMetadata()`).
    #[inline]
    pub const fn metadata(self) -> usize {
        self as usize
    }

    /// Returns `true` for the 4 sloped rails (`EnumRailDirection.isAscending()`).
    #[inline]
    pub const fn is_ascending(self) -> bool {
        matches!(
            self,
            Self::AscendingEast | Self::AscendingWest | Self::AscendingNorth | Self::AscendingSouth
        )
    }

    /// Returns the exact 2-endpoint offset pair from `EntityMinecart.matrix`.
    #[inline]
    pub const fn matrix_endpoints(self) -> [[i32; 3]; 2] {
        RAIL_MATRIX[self as usize]
    }
}

/// Read-only rail lookup interface for `MinecartClientState`.
pub trait RailWorld {
    /// Returns the `RailShape` if `(x, y, z)` contains any `BlockRailBase`
    /// (`rail`, `golden_rail`, `detector_rail`, `activator_rail`), or `None` otherwise.
    fn rail_shape_at(&self, x: i32, y: i32, z: i32) -> Option<RailShape>;
}

/// Rail-snapped interpolated render pose produced by `RenderMinecart.doRender`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinecartRenderPose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Rail tangent yaw in degrees (`atan2(tangent.z, tangent.x) * 180 / PI`).
    pub yaw: f32,
    /// Rail slope pitch in degrees (`atan(tangent.y) * 73.0`).
    pub pitch: f32,
    /// `true` if the minecart was snapped to a rail block at this position.
    pub snapped_to_rail: bool,
}

/// Exact 1.8.9 client-side `EntityMinecart` interpolation and rail-snapping state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinecartClientState {
    pub pos_x: f64,
    pub pos_y: f64,
    pub pos_z: f64,
    pub last_tick_pos_x: f64,
    pub last_tick_pos_y: f64,
    pub last_tick_pos_z: f64,
    pub bb: VehicleAabb,

    pub motion_x: f64,
    pub motion_y: f64,
    pub motion_z: f64,

    pub yaw: f32,
    pub pitch: f32,
    pub prev_yaw: f32,
    pub prev_pitch: f32,

    // Client interpolation targets (`EntityMinecart.setPositionAndRotation2`)
    pub turn_progress: i32,
    pub minecart_x: f64,
    pub minecart_y: f64,
    pub minecart_z: f64,
    pub minecart_yaw: f64,
    pub minecart_pitch: f64,
    pub velocity_x: f64,
    pub velocity_y: f64,
    pub velocity_z: f64,

    // Visual wobble state (`DataWatcher` 17/18/19)
    pub rolling_amplitude: i32,
    pub rolling_direction: i32,
    pub damage: f32,
}

impl MinecartClientState {
    /// Creates a new client-side minecart at `(x, y, z)` (`0.98 x 0.7` AABB).
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        let bb = VehicleAabb::for_entity(x, y, z, MINECART_WIDTH, MINECART_HEIGHT);
        Self {
            pos_x: x,
            pos_y: y,
            pos_z: z,
            last_tick_pos_x: x,
            last_tick_pos_y: y,
            last_tick_pos_z: z,
            bb,
            motion_x: 0.0,
            motion_y: 0.0,
            motion_z: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            prev_yaw: 0.0,
            prev_pitch: 0.0,
            turn_progress: 0,
            minecart_x: x,
            minecart_y: y,
            minecart_z: z,
            minecart_yaw: 0.0,
            minecart_pitch: 0.0,
            velocity_x: 0.0,
            velocity_y: 0.0,
            velocity_z: 0.0,
            rolling_amplitude: 0,
            rolling_direction: 1,
            damage: 0.0,
        }
    }

    /// Sets rotation with vanilla 1.8.9 `% 360.0F` wrap (`Entity.setRotation`, `Entity.java:222-225`).
    #[inline]
    pub fn set_rotation(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw % 360.0_f32;
        self.pitch = pitch % 360.0_f32;
    }

    /// Sets minecart position and rebuilds its `0.98 x 0.7` AABB (`EntityMinecart.setPosition`).
    #[inline]
    pub fn set_position(&mut self, x: f64, y: f64, z: f64) {
        self.pos_x = x;
        self.pos_y = y;
        self.pos_z = z;
        self.bb = VehicleAabb::for_entity(x, y, z, MINECART_WIDTH, MINECART_HEIGHT);
    }

    /// Applies an incoming `S12PacketEntityVelocity` (`EntityMinecart.setVelocity`).
    #[inline]
    pub fn set_velocity(&mut self, vx: f64, vy: f64, vz: f64) {
        self.velocity_x = vx;
        self.velocity_y = vy;
        self.velocity_z = vz;
        self.motion_x = vx;
        self.motion_y = vy;
        self.motion_z = vz;
    }

    /// Applies an incoming server position/rotation packet (`EntityMinecart.setPositionAndRotation2`,
    /// lines 737-747), setting `turn_progress = pos_rotation_increments + 2`.
    pub fn set_position_and_rotation2(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        pos_rotation_increments: i32,
    ) {
        self.minecart_x = x;
        self.minecart_y = y;
        self.minecart_z = z;
        self.minecart_yaw = yaw as f64;
        self.minecart_pitch = pitch as f64;
        self.turn_progress = pos_rotation_increments + 2;
        self.motion_x = self.velocity_x;
        self.motion_y = self.velocity_y;
        self.motion_z = self.velocity_z;
    }

    /// Advances client-side minecart interpolation by one 50ms tick
    /// (`EntityMinecart.onUpdate` `worldObj.isRemote` branch, lines 188-194, 238-252).
    pub fn tick(&mut self) {
        if self.rolling_amplitude > 0 {
            self.rolling_amplitude -= 1;
        }
        if self.damage > 0.0_f32 {
            self.damage -= 1.0_f32;
        }

        self.last_tick_pos_x = self.pos_x;
        self.last_tick_pos_y = self.pos_y;
        self.last_tick_pos_z = self.pos_z;
        self.prev_yaw = self.yaw;
        self.prev_pitch = self.pitch;

        if self.turn_progress > 0 {
            let progress = self.turn_progress as f64;
            let nx = self.pos_x + (self.minecart_x - self.pos_x) / progress;
            let ny = self.pos_y + (self.minecart_y - self.pos_y) / progress;
            let nz = self.pos_z + (self.minecart_z - self.pos_z) / progress;
            let dyaw = wrap_angle_to_180_double(self.minecart_yaw - self.yaw as f64);
            self.yaw = (self.yaw as f64 + dyaw / progress) as f32;
            self.pitch = (self.pitch as f64 + (self.minecart_pitch - self.pitch as f64) / progress) as f32;
            self.turn_progress -= 1;
            self.set_position(nx, ny, nz);
            self.set_rotation(self.yaw, self.pitch);
        } else {
            self.set_position(self.pos_x, self.pos_y, self.pos_z);
            self.set_rotation(self.yaw, self.pitch);
        }
    }

    /// Exact rider world position from `Entity.updateRiderPosition` + `EntityMinecart.getMountedYOffset` (`0.0`).
    #[inline]
    pub fn rider_position(&self, rider_y_offset: f64) -> (f64, f64, f64) {
        (
            self.pos_x,
            self.pos_y + MINECART_MOUNTED_Y_OFFSET + rider_y_offset,
            self.pos_z,
        )
    }

    /// Exact 1.8.9 `EntityMinecart.func_70489_a(double x, double y, double z)` (lines 559-608).
    ///
    /// Projects `(x, y, z)` onto the active rail chord across all 10 `RailShape` geometries
    /// (flat N/S, E/W, 4 ascending slopes, and 4 diagonal corner curves).
    pub fn snap_pos_to_rail(x: f64, y: f64, z: f64, world: &dyn RailWorld) -> Option<Vec3d> {
        let bx = floor_double(x);
        let mut by = floor_double(y);
        let bz = floor_double(z);

        if world.rail_shape_at(bx, by - 1, bz).is_some() {
            by -= 1;
        }

        let shape = world.rail_shape_at(bx, by, bz)?;
        let m = shape.matrix_endpoints();

        let x0 = (bx as f64) + 0.5 + (m[0][0] as f64) * 0.5;
        let y0 = (by as f64) + MINECART_RAIL_Y_OFFSET + (m[0][1] as f64) * 0.5;
        let z0 = (bz as f64) + 0.5 + (m[0][2] as f64) * 0.5;
        let x1 = (bx as f64) + 0.5 + (m[1][0] as f64) * 0.5;
        let y1 = (by as f64) + MINECART_RAIL_Y_OFFSET + (m[1][1] as f64) * 0.5;
        let z1 = (bz as f64) + 0.5 + (m[1][2] as f64) * 0.5;

        let dx = x1 - x0;
        let dy = (y1 - y0) * 2.0;
        let dz = z1 - z0;

        let t = if dx == 0.0 {
            z - (bz as f64)
        } else if dz == 0.0 {
            x - (bx as f64)
        } else {
            let rx = x - x0;
            let rz = z - z0;
            (rx * dx + rz * dz) * 2.0
        };

        let out_x = x0 + dx * t;
        let mut out_y = y0 + dy * t;
        let out_z = z0 + dz * t;

        if dy < 0.0 {
            out_y += 1.0;
        }
        if dy > 0.0 {
            out_y += 0.5;
        }

        Some(Vec3d::new(out_x, out_y, out_z))
    }

    /// Exact 1.8.9 `EntityMinecart.func_70495_a(double x, double y, double z, double offset)`
    /// (lines 523-557).
    ///
    /// Steps `offset` blocks along the local rail horizontal direction (adjusting `y` when
    /// crossing a sloped rail boundary) and snaps the result via [`Self::snap_pos_to_rail`].
    pub fn snap_pos_offset_along_rail(
        mut x: f64,
        y: f64,
        mut z: f64,
        offset: f64,
        world: &dyn RailWorld,
    ) -> Option<Vec3d> {
        let bx = floor_double(x);
        let mut by = floor_double(y);
        let bz = floor_double(z);

        if world.rail_shape_at(bx, by - 1, bz).is_some() {
            by -= 1;
        }

        let shape = world.rail_shape_at(bx, by, bz)?;
        let mut sample_y = if shape.is_ascending() {
            (by + 1) as f64
        } else {
            by as f64
        };

        let m = shape.matrix_endpoints();
        let mut dx = (m[1][0] - m[0][0]) as f64;
        let mut dz = (m[1][2] - m[0][2]) as f64;
        let len = (dx * dx + dz * dz).sqrt();
        dx /= len;
        dz /= len;

        x += dx * offset;
        z += dz * offset;

        if m[0][1] != 0 && floor_double(x) - bx == m[0][0] && floor_double(z) - bz == m[0][2] {
            sample_y += m[0][1] as f64;
        } else if m[1][1] != 0 && floor_double(x) - bx == m[1][0] && floor_double(z) - bz == m[1][2] {
            sample_y += m[1][1] as f64;
        }

        Self::snap_pos_to_rail(x, sample_y, z, world)
    }

    /// Computes the exact rail-snapped render position, tangent yaw, and slope pitch
    /// matching `RenderMinecart.doRender` (lines 32-58).
    pub fn compute_render_pose(&self, partial_ticks: f64, world: &dyn RailWorld) -> MinecartRenderPose {
        let interp_x = self.last_tick_pos_x + (self.pos_x - self.last_tick_pos_x) * partial_ticks;
        let interp_y = self.last_tick_pos_y + (self.pos_y - self.last_tick_pos_y) * partial_ticks;
        let interp_z = self.last_tick_pos_z + (self.pos_z - self.last_tick_pos_z) * partial_ticks;

        let yaw_delta = wrap_angle_to_180_float(self.yaw - self.prev_yaw);
        let mut yaw = self.prev_yaw + yaw_delta * (partial_ticks as f32);
        let mut pitch = self.prev_pitch + (self.pitch - self.prev_pitch) * (partial_ticks as f32);

        if let Some(center) = Self::snap_pos_to_rail(interp_x, interp_y, interp_z, world) {
            let front =
                Self::snap_pos_offset_along_rail(interp_x, interp_y, interp_z, MINECART_RAIL_SAMPLE_OFFSET, world)
                    .unwrap_or(center);
            let back =
                Self::snap_pos_offset_along_rail(interp_x, interp_y, interp_z, -MINECART_RAIL_SAMPLE_OFFSET, world)
                    .unwrap_or(center);

            let render_y = (front.y + back.y) / 2.0;
            let tx = back.x - front.x;
            let ty = back.y - front.y;
            let tz = back.z - front.z;
            let tangent_len = (tx * tx + ty * ty + tz * tz).sqrt();
            if tangent_len != 0.0 {
                let (nx, ny, nz) = if tangent_len < 1.0e-4 {
                    (0.0, 0.0, 0.0)
                } else {
                    (tx / tangent_len, ty / tangent_len, tz / tangent_len)
                };
                yaw = (nz.atan2(nx) * 180.0 / PI) as f32;
                pitch = (ny.atan() * 73.0) as f32;
            }

            MinecartRenderPose {
                x: center.x,
                y: render_y,
                z: center.z,
                yaw,
                pitch,
                snapped_to_rail: true,
            }
        } else {
            MinecartRenderPose {
                x: interp_x,
                y: interp_y,
                z: interp_z,
                yaw,
                pitch,
                snapped_to_rail: false,
            }
        }
    }
}
