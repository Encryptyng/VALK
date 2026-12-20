//! Minecart simulation and rail block decoding.

use super::{
    MINECART_HEIGHT, MINECART_RAIL_Y_OFFSET, MINECART_WIDTH, RailShape, Vec3d, VehicleAabb, floor_double,
    wrap_angle_to_180_float,
};
use std::f64::consts::PI;

/// Vanilla 1.8.9 `EntityMinecart.getMaximumSpeed()` (`0.4`).
pub const MINECART_MAX_SPEED: f64 = 0.4;
/// Vanilla 1.8.9 `EntityMinecartFurnace.getMaximumSpeed()` (`0.2`).
pub const MINECART_FURNACE_MAX_SPEED: f64 = 0.2;
/// Vanilla 1.8.9 slope gravity in `EntityMinecart.func_180460_a` (`0.0078125 = 1/128`).
pub const MINECART_SLOPE_GRAVITY: f64 = 0.0078125;
/// Vanilla 1.8.9 gravity per tick (`0.04F` widened to `f64`).
pub const MINECART_GRAVITY: f64 = 0.03999999910593033;
/// Vanilla 1.8.9 rider move speed factor on rails (`0.75`).
pub const MINECART_RIDER_MOVE_FACTOR: f64 = 0.75;
/// Vanilla 1.8.9 off-rail ground drag (`0.5`).
pub const MINECART_DERAILED_GROUND_DRAG: f64 = 0.5;
/// Vanilla 1.8.9 off-rail airborne drag (`0.95F` widened to `f64`).
pub const MINECART_DERAILED_AIR_DRAG: f64 = 0.949999988079071;
/// Vanilla 1.8.9 on-rail ridden drag (`0.997F` widened to `f64`).
pub const MINECART_RAIL_RIDDEN_DRAG: f64 = 0.996999979019165;
/// Vanilla 1.8.9 on-rail empty drag (`0.96F` widened to `f64`).
pub const MINECART_RAIL_EMPTY_DRAG: f64 = 0.9599999785423279;
/// Vanilla 1.8.9 powered rail boost acceleration (`0.06`).
pub const MINECART_POWERED_RAIL_BOOST: f64 = 0.06;
/// Vanilla 1.8.9 powered rail backstop launch speed (`0.02`).
pub const MINECART_POWERED_RAIL_LAUNCH: f64 = 0.02;
/// Vanilla 1.8.9 void kill Y threshold (`-64.0`).
pub const MINECART_VOID_KILL_Y: f64 = -64.0;

/// Vanilla 1.8.9 block IDs for rail blocks (`BlockRailBase` subclasses).
pub const BLOCK_ID_GOLDEN_RAIL: u16 = 27;
pub const BLOCK_ID_DETECTOR_RAIL: u16 = 28;
pub const BLOCK_ID_RAIL: u16 = 66;
pub const BLOCK_ID_ACTIVATOR_RAIL: u16 = 157;

/// Decodes a `(block_id, meta)` pair into `(RailShape, is_powered)` if the block is a rail.
#[inline]
pub const fn decode_rail_block(block_id: u16, meta: u8) -> Option<(RailShape, bool)> {
    match block_id {
        BLOCK_ID_RAIL => match RailShape::from_metadata(meta & 0x0F) {
            Some(shape) => Some((shape, false)),
            None => None,
        },
        BLOCK_ID_GOLDEN_RAIL | BLOCK_ID_DETECTOR_RAIL | BLOCK_ID_ACTIVATOR_RAIL => {
            match RailShape::from_metadata(meta & 0x07) {
                Some(shape) => Some((shape, (meta & 0x08) != 0)),
                None => None,
            }
        }
        _ => None,
    }
}

/// Events and flags produced by one server-side [`MinecartPhysicsState::tick_on_world`] step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MinecartTickResult {
    /// `true` if the minecart was on a rail block during this tick.
    pub on_rail: bool,
    /// `Some(powered)` when the minecart passes over an activator rail (block ID `157`).
    pub activator_rail_powered: Option<bool>,
    /// `Some((x, y, z))` when the minecart is on a detector rail (block ID `28`).
    pub detector_rail_pos: Option<(i32, i32, i32)>,
    /// `true` if `pos_y < -64.0` (`Entity.kill()` void death).
    pub killed_in_void: bool,
}

/// Server-grade 1-to-1 Minecraft 1.8.9 `EntityMinecart` physics state
/// (`EntityMinecart.java:244-562`: `onUpdate`, `moveDerailedMinecart`,
/// `func_180460_a`, `applyDrag`, and `func_70489_a`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinecartPhysicsState {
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

    pub is_in_reverse: bool,
    pub on_ground: bool,
    pub is_collided_horizontally: bool,
    pub is_collided_vertically: bool,
    pub is_collided: bool,
    pub fall_distance: f32,
    pub is_dead: bool,

    pub rolling_amplitude: i32,
    pub rolling_direction: i32,
    pub damage: f32,
}

impl MinecartPhysicsState {
    /// Creates a new server-side `EntityMinecart` at `(x, y, z)` (`0.98 x 0.7` AABB).
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        let bb = VehicleAabb::for_entity(x, y, z, MINECART_WIDTH, MINECART_HEIGHT);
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
            is_in_reverse: false,
            on_ground: false,
            is_collided_horizontally: false,
            is_collided_vertically: false,
            is_collided: false,
            fall_distance: 0.0,
            is_dead: false,
            rolling_amplitude: 0,
            rolling_direction: 1,
            damage: 0.0,
        }
    }

    /// Sets minecart position and rebuilds its `0.98 x 0.7` AABB (`EntityMinecart.setPosition`).
    #[inline]
    pub fn set_position(&mut self, x: f64, y: f64, z: f64) {
        self.pos_x = x;
        self.pos_y = y;
        self.pos_z = z;
        self.bb = VehicleAabb::for_entity(x, y, z, MINECART_WIDTH, MINECART_HEIGHT);
    }

    /// Recomputes `(pos_x, pos_y, pos_z)` from the current AABB (`Entity.resetPositionToBB`).
    #[inline]
    fn reset_position_to_bb(&mut self) {
        self.pos_x = (self.bb.min_x + self.bb.max_x) / 2.0;
        self.pos_y = self.bb.min_y;
        self.pos_z = (self.bb.min_z + self.bb.max_z) / 2.0;
    }

    /// Sets rotation with vanilla 1.8.9 `% 360.0F` wrap (`Entity.setRotation`, `Entity.java:222-225`).
    #[inline]
    pub fn set_rotation(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw % 360.0_f32;
        self.pitch = pitch % 360.0_f32;
    }

    /// Exact vanilla `EntityMinecart.getMaximumSpeed()` (`0.4`, or `0.2` for `EntityMinecartFurnace`).
    #[inline]
    pub const fn max_speed(is_furnace: bool) -> f64 {
        if is_furnace {
            MINECART_FURNACE_MAX_SPEED
        } else {
            MINECART_MAX_SPEED
        }
    }

    /// Exact 1.8.9 `EntityMinecart.func_70489_a(double x, double y, double z)` using a closure lookup.
    pub fn snap_pos_to_rail_fn<F>(x: f64, y: f64, z: f64, block_at: &F) -> Option<Vec3d>
    where
        F: Fn(i32, i32, i32) -> (u16, u8),
    {
        let bx = floor_double(x);
        let mut by = floor_double(y);
        let bz = floor_double(z);

        let (below_id, below_meta) = block_at(bx, by - 1, bz);
        if decode_rail_block(below_id, below_meta).is_some() {
            by -= 1;
        }

        let (id, meta) = block_at(bx, by, bz);
        let (shape, _) = decode_rail_block(id, meta)?;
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

    /// Resolves Y -> X -> Z AABB collision against all `is_normal_cube` unit blocks.
    fn move_entity<G>(&mut self, mut dx: f64, mut dy: f64, mut dz: f64, is_normal_cube: &G)
    where
        G: Fn(i32, i32, i32) -> bool,
    {
        let orig_x = dx;
        let orig_y = dy;
        let orig_z = dz;

        let query = self.bb.add_coord(dx, dy, dz);
        let min_bx = floor_double(query.min_x);
        let max_bx = floor_double(query.max_x);
        let min_by = floor_double(query.min_y);
        let max_by = floor_double(query.max_y);
        let min_bz = floor_double(query.min_z);
        let max_bz = floor_double(query.max_z);

        let mut boxes = Vec::new();
        for bx in min_bx..=max_bx {
            for by in min_by..=max_by {
                for bz in min_bz..=max_bz {
                    if is_normal_cube(bx, by, bz) {
                        let unit = VehicleAabb::unit_block(bx, by, bz);
                        if unit.intersects(&query) {
                            boxes.push(unit);
                        }
                    }
                }
            }
        }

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

    /// Exact 1.8.9 `EntityMinecart.moveDerailedMinecart()` (`EntityMinecart.java:369-396`).
    ///
    /// Notice: ZERO off-rail WASD steering! Off-rail ground drag is `0.5` before `move_entity`
    /// and airborne drag is `0.95` (`0.949999988079071`) after `move_entity`.
    fn move_derailed_minecart<G>(&mut self, is_furnace: bool, is_normal_cube: &G)
    where
        G: Fn(i32, i32, i32) -> bool,
    {
        let max_s = Self::max_speed(is_furnace);
        self.motion_x = self.motion_x.clamp(-max_s, max_s);
        self.motion_z = self.motion_z.clamp(-max_s, max_s);

        if self.on_ground {
            self.motion_x *= MINECART_DERAILED_GROUND_DRAG;
            self.motion_y *= MINECART_DERAILED_GROUND_DRAG;
            self.motion_z *= MINECART_DERAILED_GROUND_DRAG;
        }

        self.move_entity(self.motion_x, self.motion_y, self.motion_z, is_normal_cube);

        if !self.on_ground {
            self.motion_x *= MINECART_DERAILED_AIR_DRAG;
            self.motion_y *= MINECART_DERAILED_AIR_DRAG;
            self.motion_z *= MINECART_DERAILED_AIR_DRAG;
        }
    }

    /// Exact 1.8.9 `EntityMinecart.applyDrag()` (`EntityMinecart.java:556-573`),
    /// `EntityMinecartFurnace.applyDrag()` (`EntityMinecartFurnace.java:93-114`), and
    /// `EntityMinecartContainer.applyDrag()` (`EntityMinecartContainer.java:167-173`).
    fn apply_drag(
        &mut self,
        has_rider: bool,
        is_furnace: bool,
        push_x: f64,
        push_z: f64,
        container_redstone_level: Option<u8>,
    ) {
        if let Some(level) = container_redstone_level {
            let inv_level = 15_i32 - i32::from(level.min(15));
            let drag = f64::from(0.98_f32 + (inv_level as f32) * 0.001_f32);
            self.motion_x *= drag;
            self.motion_y *= 0.0;
            self.motion_z *= drag;
            return;
        }

        if is_furnace {
            let push_sq = push_x * push_x + push_z * push_z;
            if push_sq > 1.0e-4 {
                let len = push_sq.sqrt();
                let px = push_x / len;
                let pz = push_z / len;
                self.motion_x *= 0.800000011920929;
                self.motion_y *= 0.0;
                self.motion_z *= 0.800000011920929;
                self.motion_x += px;
                self.motion_z += pz;
            } else {
                self.motion_x *= 0.9800000190734863;
                self.motion_y *= 0.0;
                self.motion_z *= 0.9800000190734863;
            }
        }

        if has_rider {
            self.motion_x *= MINECART_RAIL_RIDDEN_DRAG;
            self.motion_y *= 0.0;
            self.motion_z *= MINECART_RAIL_RIDDEN_DRAG;
        } else {
            self.motion_x *= MINECART_RAIL_EMPTY_DRAG;
            self.motion_y *= 0.0;
            self.motion_z *= MINECART_RAIL_EMPTY_DRAG;
        }
    }

    /// Exact 1.8.9 `EntityMinecart.func_180460_a` (`EntityMinecart.java:398-547`).
    #[allow(clippy::too_many_arguments)]
    fn move_on_track<F, G>(
        &mut self,
        bx: i32,
        by: i32,
        bz: i32,
        block_id: u16,
        shape: RailShape,
        powered: bool,
        block_at: &F,
        is_normal_cube: &G,
        rider_forward: f32,
        rider_yaw_deg: f32,
        has_rider: bool,
        is_furnace: bool,
        push_x: f64,
        push_z: f64,
        container_redstone_level: Option<u8>,
    ) where
        F: Fn(i32, i32, i32) -> (u16, u8),
        G: Fn(i32, i32, i32) -> bool,
    {
        self.fall_distance = 0.0;
        let before_snap = Self::snap_pos_to_rail_fn(self.pos_x, self.pos_y, self.pos_z, block_at);
        self.pos_y = by as f64;

        let is_golden_rail = block_id == BLOCK_ID_GOLDEN_RAIL;
        let boost = is_golden_rail && powered;
        let mut brake = is_golden_rail && !powered;

        // Slope gravity + elevation (lines 415-437)
        match shape {
            RailShape::AscendingEast => {
                self.motion_x -= MINECART_SLOPE_GRAVITY;
                self.pos_y += 1.0;
            }
            RailShape::AscendingWest => {
                self.motion_x += MINECART_SLOPE_GRAVITY;
                self.pos_y += 1.0;
            }
            RailShape::AscendingNorth => {
                self.motion_z += MINECART_SLOPE_GRAVITY;
                self.pos_y += 1.0;
            }
            RailShape::AscendingSouth => {
                self.motion_z -= MINECART_SLOPE_GRAVITY;
                self.pos_y += 1.0;
            }
            _ => {}
        }

        let m = shape.matrix_endpoints();
        let mut d1 = (m[1][0] - m[0][0]) as f64;
        let mut d2 = (m[1][2] - m[0][2]) as f64;
        let d3 = (d1 * d1 + d2 * d2).sqrt();
        let d4 = self.motion_x * d1 + self.motion_z * d2;
        if d4 < 0.0 {
            d1 = -d1;
            d2 = -d2;
        }

        let mut speed = (self.motion_x * self.motion_x + self.motion_z * self.motion_z).sqrt();
        if speed > 2.0 {
            speed = 2.0;
        }
        self.motion_x = speed * d1 / d3;
        self.motion_z = speed * d2 / d3;

        // Rider starter push ONLY on rail when rider_forward > 0 and speed^2 < 0.01 (lines 456-470)
        if has_rider && rider_forward > 0.0_f32 {
            let yaw_rad = (rider_yaw_deg * (std::f32::consts::PI / 180.0_f32)) as f64;
            let rx = -yaw_rad.sin();
            let rz = yaw_rad.cos();
            let speed_sq = self.motion_x * self.motion_x + self.motion_z * self.motion_z;
            if speed_sq < 0.01 {
                self.motion_x += rx * 0.1;
                self.motion_z += rz * 0.1;
                brake = false;
            }
        }

        // Unpowered golden rail braking (`EntityMinecart.java:392-403`: preserves IEEE-754 `-0.0` via `*= 0.0`)
        if brake {
            let cur_speed = (self.motion_x * self.motion_x + self.motion_z * self.motion_z).sqrt();
            if cur_speed < 0.03 {
                self.motion_x *= 0.0;
                self.motion_y *= 0.0;
                self.motion_z *= 0.0;
            } else {
                self.motion_x *= 0.5;
                self.motion_y *= 0.0;
                self.motion_z *= 0.5;
            }
        }

        // Project onto rail chord (lines 487-513)
        let x0 = (bx as f64) + 0.5 + (m[0][0] as f64) * 0.5;
        let z0 = (bz as f64) + 0.5 + (m[0][2] as f64) * 0.5;
        let x1 = (bx as f64) + 0.5 + (m[1][0] as f64) * 0.5;
        let z1 = (bz as f64) + 0.5 + (m[1][2] as f64) * 0.5;
        d1 = x1 - x0;
        d2 = z1 - z0;

        let t = if d1 == 0.0 {
            self.pos_x = (bx as f64) + 0.5;
            self.pos_z - (bz as f64)
        } else if d2 == 0.0 {
            self.pos_z = (bz as f64) + 0.5;
            self.pos_x - (bx as f64)
        } else {
            let rx = self.pos_x - x0;
            let rz = self.pos_z - z0;
            (rx * d1 + rz * d2) * 2.0
        };

        self.pos_x = x0 + d1 * t;
        self.pos_z = z0 + d2 * t;
        self.set_position(self.pos_x, self.pos_y, self.pos_z);

        // Move along track with rider factor 0.75 and max speed clamp (lines 515-529)
        let mut move_x = self.motion_x;
        let mut move_z = self.motion_z;
        if has_rider {
            move_x *= MINECART_RIDER_MOVE_FACTOR;
            move_z *= MINECART_RIDER_MOVE_FACTOR;
        }
        let max_s = Self::max_speed(is_furnace);
        move_x = move_x.clamp(-max_s, max_s);
        move_z = move_z.clamp(-max_s, max_s);
        self.move_entity(move_x, 0.0, move_z, is_normal_cube);

        // Slope endpoint vertical adjustment (lines 531-538)
        if m[0][1] != 0 && floor_double(self.pos_x) - bx == m[0][0] && floor_double(self.pos_z) - bz == m[0][2] {
            self.set_position(self.pos_x, self.pos_y + (m[0][1] as f64), self.pos_z);
        } else if m[1][1] != 0 && floor_double(self.pos_x) - bx == m[1][0] && floor_double(self.pos_z) - bz == m[1][2] {
            self.set_position(self.pos_x, self.pos_y + (m[1][1] as f64), self.pos_z);
        }

        // Apply on-rail drag (line 540)
        self.apply_drag(has_rider, is_furnace, push_x, push_z, container_redstone_level);

        // Slope Y-delta speed adjustment & Y snap (lines 542-554)
        let after_snap = Self::snap_pos_to_rail_fn(self.pos_x, self.pos_y, self.pos_z, block_at);
        if let (Some(after), Some(before)) = (after_snap, before_snap) {
            let dy_slope = (before.y - after.y) * 0.05;
            let cur_speed = (self.motion_x * self.motion_x + self.motion_z * self.motion_z).sqrt();
            if cur_speed > 0.0 {
                self.motion_x = self.motion_x / cur_speed * (cur_speed + dy_slope);
                self.motion_z = self.motion_z / cur_speed * (cur_speed + dy_slope);
            }
            self.set_position(self.pos_x, after.y, self.pos_z);
        }

        // Block-boundary crossing velocity alignment (lines 556-565)
        let new_bx = floor_double(self.pos_x);
        let new_bz = floor_double(self.pos_z);
        if new_bx != bx || new_bz != bz {
            let cur_speed = (self.motion_x * self.motion_x + self.motion_z * self.motion_z).sqrt();
            self.motion_x = cur_speed * ((new_bx - bx) as f64);
            self.motion_z = cur_speed * ((new_bz - bz) as f64);
        }

        // Powered rail boost & solid-backstop launch (lines 567-600)
        if boost {
            let cur_speed = (self.motion_x * self.motion_x + self.motion_z * self.motion_z).sqrt();
            if cur_speed > 0.01 {
                self.motion_x += self.motion_x / cur_speed * MINECART_POWERED_RAIL_BOOST;
                self.motion_z += self.motion_z / cur_speed * MINECART_POWERED_RAIL_BOOST;
            } else if shape == RailShape::EastWest {
                if is_normal_cube(bx - 1, by, bz) {
                    self.motion_x = MINECART_POWERED_RAIL_LAUNCH;
                } else if is_normal_cube(bx + 1, by, bz) {
                    self.motion_x = -MINECART_POWERED_RAIL_LAUNCH;
                }
            } else if shape == RailShape::NorthSouth {
                if is_normal_cube(bx, by, bz - 1) {
                    self.motion_z = MINECART_POWERED_RAIL_LAUNCH;
                } else if is_normal_cube(bx, by, bz + 1) {
                    self.motion_z = -MINECART_POWERED_RAIL_LAUNCH;
                }
            }
        }
    }

    /// Advances server-side minecart physics by one 50ms tick (`EntityMinecart.onUpdate`,
    /// `EntityMinecart.java:244-330`).
    #[allow(clippy::too_many_arguments)]
    pub fn tick_on_world<F, G>(
        &mut self,
        block_at: F,
        is_normal_cube: G,
        rider_forward: f32,
        rider_yaw_deg: f32,
        has_rider: bool,
        is_furnace: bool,
        push_x: f64,
        push_z: f64,
    ) -> MinecartTickResult
    where
        F: Fn(i32, i32, i32) -> (u16, u8),
        G: Fn(i32, i32, i32) -> bool,
    {
        self.tick_on_world_ex(
            block_at,
            is_normal_cube,
            rider_forward,
            rider_yaw_deg,
            has_rider,
            is_furnace,
            push_x,
            push_z,
            None,
        )
    }

    /// Extended server-side minecart tick supporting `EntityMinecartContainer.applyDrag()`
    /// cargo-weight drag (`0.98F + (15 - redstone_level) * 0.001F`).
    #[allow(clippy::too_many_arguments)]
    pub fn tick_on_world_ex<F, G>(
        &mut self,
        block_at: F,
        is_normal_cube: G,
        rider_forward: f32,
        rider_yaw_deg: f32,
        has_rider: bool,
        is_furnace: bool,
        push_x: f64,
        push_z: f64,
        container_redstone_level: Option<u8>,
    ) -> MinecartTickResult
    where
        F: Fn(i32, i32, i32) -> (u16, u8),
        G: Fn(i32, i32, i32) -> bool,
    {
        let mut result = MinecartTickResult::default();

        if self.rolling_amplitude > 0 {
            self.rolling_amplitude -= 1;
        }
        if self.damage > 0.0_f32 {
            self.damage -= 1.0_f32;
        }
        if self.pos_y < MINECART_VOID_KILL_Y {
            self.is_dead = true;
            result.killed_in_void = true;
            return result;
        }

        self.prev_pos_x = self.pos_x;
        self.prev_pos_y = self.pos_y;
        self.prev_pos_z = self.pos_z;
        self.prev_yaw = self.yaw;
        self.prev_pitch = self.pitch;

        self.motion_y -= MINECART_GRAVITY;

        let bx = floor_double(self.pos_x);
        let mut by = floor_double(self.pos_y);
        let bz = floor_double(self.pos_z);

        let (below_id, below_meta) = block_at(bx, by - 1, bz);
        if decode_rail_block(below_id, below_meta).is_some() {
            by -= 1;
        }

        let (id, meta) = block_at(bx, by, bz);
        if let Some((shape, powered)) = decode_rail_block(id, meta) {
            result.on_rail = true;
            self.move_on_track(
                bx,
                by,
                bz,
                id,
                shape,
                powered,
                &block_at,
                &is_normal_cube,
                rider_forward,
                rider_yaw_deg,
                has_rider,
                is_furnace,
                push_x,
                push_z,
                container_redstone_level,
            );
            if id == BLOCK_ID_ACTIVATOR_RAIL {
                result.activator_rail_powered = Some(powered);
            } else if id == BLOCK_ID_DETECTOR_RAIL {
                result.detector_rail_pos = Some((bx, by, bz));
            }
        } else {
            self.move_derailed_minecart(is_furnace, &is_normal_cube);
        }

        // Yaw & reverse orientation update (`EntityMinecart.java:267-283`)
        self.pitch = 0.0_f32;
        let dx = self.prev_pos_x - self.pos_x;
        let dz = self.prev_pos_z - self.pos_z;
        if dx * dx + dz * dz > 0.001 {
            self.yaw = (crate::projectiles_and_items::mc_atan2(dz, dx) * 180.0 / PI) as f32;
            if self.is_in_reverse {
                self.yaw += 180.0_f32;
            }
        }

        let dyaw = wrap_angle_to_180_float(self.yaw - self.prev_yaw) as f64;
        if !(-170.0..170.0).contains(&dyaw) {
            self.yaw += 180.0_f32;
            self.is_in_reverse = !self.is_in_reverse;
        }
        self.set_rotation(self.yaw, self.pitch);

        result
    }
}
