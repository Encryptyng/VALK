//! Protocol 47 EntityDragonPart geometry. Only the parent is announced by
//! S0F. Both ends reconstruct its seven adjacent IDs from the local tick pose.
use crate::entity::{wrap_angle_delta_f32, wrap_angle_delta_f64};
use valkyria_core::{
    Aabb,
    jmath::{cos, sin},
};
use std::f32::consts::PI;

#[cfg(test)]
mod tests;

pub const PART_COUNT: usize = 7;
pub const HEAD: usize = 0;
pub const BODY: usize = 1;
pub const WING_1: usize = 5;
pub const WING_2: usize = 6;

fn radians(degrees: f32) -> f32 {
    degrees * PI / 180.0
}

fn part_box(x: f64, y: f64, z: f64, width: f32, height: f32) -> Aabb {
    let half = f64::from(width * 0.5);
    Aabb::new(
        x - half,
        y,
        z - half,
        x + half,
        y + f64::from(height),
        z + half,
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct DragonHistory {
    history_index: i32,
    history: [(f32, f64); 64],
}

impl Default for DragonHistory {
    fn default() -> Self {
        Self {
            history_index: -1,
            history: [(0.0, 0.0); 64],
        }
    }
}

impl DragonHistory {
    pub fn index(&self) -> i32 {
        self.history_index
    }

    /// The history sample precedes client interpolation or server movement.
    pub fn remember_pose(&mut self, yaw: f32, y: f64) {
        if self.history_index < 0 {
            self.history.fill((yaw, y));
        }
        self.history_index = (self.history_index + 1) & 63;
        self.history[self.history_index as usize] = (yaw, y);
    }

    fn history(&self, age: i32) -> (f32, f64) {
        self.history[((self.history_index - age) & 63) as usize]
    }

    pub fn hitboxes(
        &self,
        [x, y, z]: [f64; 3],
        yaw: f32,
        turn: f32,
        dying: bool,
    ) -> [Aabb; PART_COUNT] {
        let mut parts = [Aabb::new(0.0, 0.0, 0.0, 0.0, 0.0, 0.0); PART_COUNT];
        // A lethal crystal hit sets partialTicks to zero for the last pose.
        let delay = i32::from(dying);
        let (old_yaw, old_y) = self.history(5 + delay);
        let pitch = (old_y - self.history(10 + delay).1) as f32 * 10.0 / 180.0 * PI;
        let horizontal = cos(pitch);
        let vertical = -sin(pitch);
        let yaw = radians(yaw);
        let (sx, cz) = (sin(yaw), cos(yaw));
        parts[BODY] = part_box(
            x + f64::from(sx * 0.5),
            y,
            z - f64::from(cz * 0.5),
            5.0,
            3.0,
        );
        parts[WING_1] = part_box(
            x + f64::from(cz * 4.5),
            y + 2.0,
            z + f64::from(sx * 4.5),
            4.0,
            2.0,
        );
        parts[WING_2] = part_box(
            x - f64::from(cz * 4.5),
            y + 2.0,
            z - f64::from(sx * 4.5),
            4.0,
            3.0,
        );
        let head_angle = yaw - turn * 0.01;
        parts[HEAD] = part_box(
            x + f64::from(sin(head_angle) * 5.5 * horizontal),
            y + (self.history(delay).1 - old_y) + f64::from(vertical * 5.5),
            z - f64::from(cos(head_angle) * 5.5 * horizontal),
            3.0,
            3.0,
        );
        for segment in 0..3 {
            let (tail_yaw, tail_y) = self.history(12 + segment * 2 + delay);
            let delta = wrap_angle_delta_f64(f64::from(tail_yaw) - f64::from(old_yaw)) as f32;
            let theta = yaw + radians(delta);
            let length = (segment + 1) as f32 * 2.0;
            parts[2 + segment as usize] = part_box(
                x - f64::from((sx * 1.5 + sin(theta) * length) * horizontal),
                y + (tail_y - old_y) - f64::from((length + 1.5) * vertical) + 1.5,
                z + f64::from((cz * 1.5 + cos(theta) * length) * horizontal),
                2.0,
                2.0,
            );
        }
        parts
    }
}

/// Keep attached parts out of the dense entity list. This prevents artificial
/// mobs from receiving movement, metadata or independent lifetime updates.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TrackedDragon {
    history: DragonHistory,
    pub(crate) boxes: [Aabb; PART_COUNT],
    pub(crate) no_ai: bool,
    pub(crate) changed: bool,
}

impl TrackedDragon {
    pub(crate) fn new(pos: [f64; 3], yaw: f32) -> Self {
        let mut history = DragonHistory::default();
        history.remember_pose(wrap_angle_delta_f32(yaw), pos[1]);
        let boxes = history.hitboxes(pos, wrap_angle_delta_f32(yaw), 0.0, false);
        // Keep the first tick's sample at index zero.
        Self {
            history: DragonHistory::default(),
            boxes,
            no_ai: false,
            changed: false,
        }
    }

    pub(crate) fn tick(&mut self, previous_yaw: f32, previous_y: f64, pos: [f64; 3], yaw: f32) {
        self.changed = false;
        if self.no_ai {
            return;
        }
        self.history
            .remember_pose(wrap_angle_delta_f32(previous_yaw), previous_y);
        // randomYawVelocity is server-only and is never synchronized to the client.
        let boxes = self.history.hitboxes(pos, yaw, 0.0, false);
        self.changed = self.boxes != boxes;
        self.boxes = boxes;
    }
}
