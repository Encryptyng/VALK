//! S44 updates, interpolation, interaction bounds and HUD warnings all use the same border.
use super::GameSession;
use valkyria_core::BlockPos;
use valkyria_protocol::{WorldBorderEvent, decode_world_border_tail};
use valkyria_render::client_extras::{WorldBorderParams, WorldBorderStatus};

pub(super) struct WorldBorder {
    pub(super) params: WorldBorderParams,
    warning_blocks: f64,
    warning_time: i32,
    start_diameter: f64,
    end_diameter: f64,
    start_ms: f64,
    end_ms: f64,
}

impl Default for WorldBorder {
    fn default() -> Self {
        let params = WorldBorderParams::default();
        Self {
            params,
            warning_blocks: 5.0,
            warning_time: 15,
            start_diameter: params.radius * 2.0,
            end_diameter: params.radius * 2.0,
            start_ms: 0.0,
            end_ms: 0.0,
        }
    }
}

impl WorldBorder {
    pub(super) fn apply(&mut self, event: WorldBorderEvent, now_ms: f64) {
        match event {
            WorldBorderEvent::SetSize { diameter } => self.resize(diameter, diameter, 0, now_ms),
            WorldBorderEvent::LerpSize {
                old_diameter,
                new_diameter,
                speed,
            } => {
                self.resize(old_diameter, new_diameter, speed, now_ms);
            }
            WorldBorderEvent::SetCenter { x, z } => {
                self.params.center_x = x;
                self.params.center_z = z;
            }
            WorldBorderEvent::Initialize {
                x,
                z,
                old_diameter,
                new_diameter,
                speed,
                portal_boundary,
                warning_blocks,
                warning_time,
            } => {
                self.params.center_x = x;
                self.params.center_z = z;
                self.params.world_size = portal_boundary.max(1) as f64;
                self.warning_time = warning_time.max(0);
                self.warning_blocks = warning_blocks.max(0) as f64;
                self.resize(old_diameter, new_diameter, speed, now_ms);
            }
            WorldBorderEvent::SetWarningBlocks { warning_blocks } => {
                self.warning_blocks = warning_blocks.max(0) as f64;
            }
            WorldBorderEvent::SetWarningTime { warning_time } => self.warning_time = warning_time.max(0),
        }
    }

    fn resize(&mut self, from: f64, to: f64, duration_ms: i64, now_ms: f64) {
        self.start_diameter = from.max(1.0);
        self.end_diameter = to.max(1.0);
        self.start_ms = now_ms;
        self.end_ms = now_ms + duration_ms.max(0) as f64;
        if duration_ms > 0 && (self.end_diameter - self.start_diameter).abs() > 1e-6 {
            self.params.radius = self.start_diameter * 0.5;
            self.params.status = if self.end_diameter > self.start_diameter {
                WorldBorderStatus::Growing
            } else {
                WorldBorderStatus::Shrinking
            };
        } else {
            self.params.radius = self.end_diameter * 0.5;
            self.params.status = WorldBorderStatus::Stationary;
        }
    }

    pub(super) fn tick(&mut self, now_ms: f64) {
        if self.end_ms <= self.start_ms {
            return;
        }
        if now_ms >= self.end_ms {
            self.params.radius = (self.end_diameter * 0.5).max(0.5);
            self.params.status = WorldBorderStatus::Stationary;
            self.start_diameter = self.end_diameter;
            self.start_ms = self.end_ms;
        } else {
            let frac = ((now_ms - self.start_ms) / (self.end_ms - self.start_ms)).clamp(0.0, 1.0);
            let diameter = self.start_diameter + (self.end_diameter - self.start_diameter) * frac;
            self.params.radius = (diameter * 0.5).max(0.5);
        }
    }

    /// The warning starts at the larger of the block threshold and the distance
    /// the moving border can cover in warning_time seconds.
    fn warning(&self, x: f64, z: f64) -> f32 {
        let closest = self.params.closest_distance(x, z);
        let resize_speed = if self.end_ms > self.start_ms {
            (self.start_diameter - self.end_diameter).abs() / (self.end_ms - self.start_ms)
        } else {
            0.0
        };
        let current_diameter = self.params.radius * 2.0;
        let time_warning =
            (resize_speed * self.warning_time as f64 * 1000.0).min((self.end_diameter - current_diameter).abs());
        let warning_dist = self.warning_blocks.max(time_warning);
        if warning_dist > 0.0 && closest < warning_dist {
            (1.0 - (closest.max(0.0) / warning_dist) as f32).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

impl GameSession {
    pub fn apply_world_border_packet(&mut self, action: i32, raw_tail: &[u8]) {
        if let Some(event) = decode_world_border_tail(action, raw_tail) {
            self.world_border.apply(event, self.elapsed_secs * 1000.0);
        }
    }

    pub(crate) fn compute_world_border_warning(&self) -> f32 {
        self.world_border.warning(self.physics.pos_x, self.physics.pos_z)
    }

    /// A block intersects the exact (potentially fractional) border bounds.
    #[inline]
    pub fn world_border_contains_block(&self, pos: BlockPos) -> bool {
        let border = &self.world_border.params;
        let x = f64::from(pos.x);
        let z = f64::from(pos.z);
        x + 1.0 > border.min_x() && x < border.max_x() && z + 1.0 > border.min_z() && z < border.max_z()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn border_interpolates_then_stops_and_respects_new_packets() {
        let mut border = WorldBorder::default();
        border.apply(
            WorldBorderEvent::LerpSize {
                old_diameter: 100.,
                new_diameter: 200.,
                speed: 500,
            },
            100.,
        );
        assert_eq!(border.params.status, WorldBorderStatus::Growing);
        border.tick(350.);
        assert_eq!(border.params.radius, 75.);
        border.tick(600.);
        assert_eq!(border.params.radius, 100.);
        assert_eq!(border.params.status, WorldBorderStatus::Stationary);
        border.apply(
            WorldBorderEvent::LerpSize {
                old_diameter: 200.,
                new_diameter: 120.,
                speed: 1000,
            },
            610.,
        );
        assert_eq!(border.params.status, WorldBorderStatus::Shrinking);
        border.apply(WorldBorderEvent::SetSize { diameter: 40. }, 700.);
        border.tick(1000.);
        assert_eq!(border.params.status, WorldBorderStatus::Stationary);
        assert_eq!(border.params.radius, 20.);
    }
}
