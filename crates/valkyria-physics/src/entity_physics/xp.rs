//! Experience orb values, attraction and movement.

use super::{
    BlockPos, EntityAabb, EntityPhysicsWorld, JavaRandom, floor_double, move_simple_entity, push_out_of_blocks,
};

/// Spawned XP orb bounding box width (`0.5F`).
pub const XP_ORB_WIDTH: f32 = 0.5;
/// Spawned XP orb bounding box height (`0.5F`).
pub const XP_ORB_HEIGHT: f32 = 0.5;
/// XP orb per-tick gravity (`0.03F` widened to `f64`).
pub const XP_ORB_GRAVITY: f64 = 0.029999999329447746;
/// XP orb player attraction radius (`8.0` blocks).
pub const XP_ORB_MAGNET_RANGE: f64 = 8.0;
/// XP orb player attraction acceleration scale (`0.1`).
pub const XP_ORB_MAGNET_ACCEL: f64 = 0.1;
/// XP orb vertical drag (`0.98F` widened to `f64`).
pub const XP_ORB_VERTICAL_DRAG: f64 = 0.9800000190734863;
/// XP orb ground vertical bounce multiplier (`-0.9F` widened to `f64`).
pub const XP_ORB_GROUND_BOUNCE: f64 = -0.8999999761581421;
/// XP orb despawn age (`6000` ticks = 5 minutes).
pub const XP_ORB_DESPAWN_AGE: i32 = 6000;
/// Default XP orb health (`5`).
pub const XP_ORB_DEFAULT_HEALTH: i32 = 5;
/// Exact 1.8.9 `EntityXPOrb.getXPSplit` threshold table.
pub const XP_SPLIT_THRESHOLDS: [i32; 11] = [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1];
/// Exact `EntityXPOrb.getXPSplit(int expValue)` (`EntityXPOrb.java` lines 215-237).
#[inline]
pub fn get_xp_split(exp_value: i32) -> i32 {
    for &threshold in &XP_SPLIT_THRESHOLDS {
        if exp_value >= threshold {
            return threshold;
        }
    }
    1
}

/// Splits a total XP amount into the exact sequence of vanilla 1.8.9 orb values
/// (`2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1`).
pub fn xp_split_values(mut amount: i32) -> Vec<i32> {
    let mut orbs = Vec::new();
    while amount > 0 {
        let split = get_xp_split(amount);
        amount -= split;
        orbs.push(split);
    }
    orbs
}

/// Exact `EntityXPOrb.getTextureByXP()` icon tier (`0..=10`).
#[cfg(test)]
#[inline]
pub(super) fn xp_texture_index(xp_value: i32) -> u8 {
    if xp_value >= 2477 {
        10
    } else if xp_value >= 1237 {
        9
    } else if xp_value >= 617 {
        8
    } else if xp_value >= 307 {
        7
    } else if xp_value >= 149 {
        6
    } else if xp_value >= 73 {
        5
    } else if xp_value >= 37 {
        4
    } else if xp_value >= 17 {
        3
    } else if xp_value >= 7 {
        2
    } else if xp_value >= 3 {
        1
    } else {
        0
    }
}

/// Target player position snapshot for [`XpOrbEntity`] magnet attraction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XpOrbTargetPlayer {
    pub entity_id: i32,
    pub pos_x: f64,
    pub pos_y: f64,
    pub pos_z: f64,
    /// Standing eye height (`1.62F` in 1.8.9, sneaking `1.54F`).
    pub eye_height: f32,
    pub is_spectator: bool,
}

impl XpOrbTargetPlayer {
    #[inline]
    pub fn distance_sq_to(&self, x: f64, y: f64, z: f64) -> f64 {
        let dx = self.pos_x - x;
        let dy = self.pos_y - y;
        let dz = self.pos_z - z;
        dx * dx + dy * dy + dz * dz
    }
}

/// Exact Minecraft 1.8.9 `net.minecraft.entity.item.EntityXPOrb`.
#[derive(Debug, Clone)]
pub struct XpOrbEntity {
    pub entity_id: i32,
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
    pub rotation_yaw: f32,
    pub on_ground: bool,
    pub in_water: bool,
    pub is_in_web: bool,
    pub is_dead: bool,
    pub xp_color: i32,
    pub xp_target_color: i32,
    pub xp_orb_age: i32,
    pub delay_before_can_pickup: i32,
    pub xp_orb_health: i32,
    pub xp_value: i32,
    pub closest_player_id: Option<i32>,
}

impl XpOrbEntity {
    /// Spawns an XP orb matching `new EntityXPOrb(World, x, y, z, expValue)` (`0.5 x 0.5` AABB).
    pub fn new(entity_id: i32, x: f64, y: f64, z: f64, xp_value: i32, rng: &mut JavaRandom) -> Self {
        let rotation_yaw = (rng.next_double() * 360.0) as f32;
        let motion_x = (((rng.next_double() * 0.20000000298023224 - 0.10000000149011612) as f32) * 2.0_f32) as f64;
        let motion_y = (((rng.next_double() * 0.2) as f32) * 2.0_f32) as f64;
        let motion_z = (((rng.next_double() * 0.20000000298023224 - 0.10000000149011612) as f32) * 2.0_f32) as f64;
        let bb = EntityAabb::for_entity(x, y, z, XP_ORB_WIDTH, XP_ORB_HEIGHT);
        Self {
            entity_id,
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
            rotation_yaw,
            on_ground: false,
            in_water: false,
            is_in_web: false,
            is_dead: false,
            xp_color: 0,
            xp_target_color: 0,
            xp_orb_age: 0,
            delay_before_can_pickup: 0,
            xp_orb_health: XP_ORB_DEFAULT_HEALTH,
            xp_value,
            closest_player_id: None,
        }
    }

    /// Creates a deterministic stationary XP orb at `(x, y, z)`.
    pub fn new_stationary(entity_id: i32, x: f64, y: f64, z: f64, xp_value: i32) -> Self {
        let bb = EntityAabb::for_entity(x, y, z, XP_ORB_WIDTH, XP_ORB_HEIGHT);
        Self {
            entity_id,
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
            rotation_yaw: 0.0,
            on_ground: false,
            in_water: false,
            is_in_web: false,
            is_dead: false,
            xp_color: 0,
            xp_target_color: 0,
            xp_orb_age: 0,
            delay_before_can_pickup: 0,
            xp_orb_health: XP_ORB_DEFAULT_HEALTH,
            xp_value,
            closest_player_id: None,
        }
    }

    /// Applies exact `EntityXPOrb` player magnet acceleration toward `player`
    /// (`EntityXPOrb.java` lines 93-105): `(1 - d/8)^2 * 0.1` along the unit vector to eye pos.
    pub fn apply_player_magnet(&mut self, player: &XpOrbTargetPlayer) {
        if player.is_spectator {
            return;
        }
        let dx = (player.pos_x - self.pos_x) / XP_ORB_MAGNET_RANGE;
        let dy = (player.pos_y + player.eye_height as f64 - self.pos_y) / XP_ORB_MAGNET_RANGE;
        let dz = (player.pos_z - self.pos_z) / XP_ORB_MAGNET_RANGE;
        let dist_norm = (dx * dx + dy * dy + dz * dz).sqrt();
        let factor = 1.0 - dist_norm;
        if factor > 0.0 && dist_norm > 0.0 {
            let pull = factor * factor;
            self.motion_x += (dx / dist_norm) * pull * XP_ORB_MAGNET_ACCEL;
            self.motion_y += (dy / dist_norm) * pull * XP_ORB_MAGNET_ACCEL;
            self.motion_z += (dz / dist_norm) * pull * XP_ORB_MAGNET_ACCEL;
        }
    }

    /// Exact `EntityXPOrb.attackEntityFrom` (lines 146-158).
    pub fn apply_damage(&mut self, amount: f32) -> bool {
        if self.is_dead {
            return false;
        }
        self.xp_orb_health = (self.xp_orb_health as f32 - amount) as i32;
        if self.xp_orb_health <= 0 {
            self.is_dead = true;
        }
        false
    }

    /// Exact `EntityXPOrb.handleWaterMovement()` (`EntityXPOrb.java:136`):
    /// checks `self.bb` directly without the base `Entity` `-0.4` Y expansion.
    pub fn handle_water_movement(&mut self, world: &impl EntityPhysicsWorld) -> bool {
        if world.is_in_water(self.bb) {
            if let Some(accel) = world.water_flow_acceleration(self.bb) {
                self.motion_x += accel.x;
                self.motion_y += accel.y;
                self.motion_z += accel.z;
            }
            self.in_water = true;
        } else {
            self.in_water = false;
        }
        self.in_water
    }

    /// Runs one tick of exact `EntityXPOrb.onUpdate()` (`EntityXPOrb.java` lines 62-133).
    pub fn tick(&mut self, world: &impl EntityPhysicsWorld, players: &[XpOrbTargetPlayer], rng: &mut JavaRandom) {
        if self.is_dead {
            return;
        }

        // super.onUpdate() -> Entity.onEntityUpdate() -> EntityXPOrb.handleWaterMovement() (EntityXPOrb.java:63, 136)
        self.handle_water_movement(world);

        if self.delay_before_can_pickup > 0 {
            self.delay_before_can_pickup -= 1;
        }

        self.prev_pos_x = self.pos_x;
        self.prev_pos_y = self.pos_y;
        self.prev_pos_z = self.pos_z;

        // Line 71: gravity 0.03
        self.motion_y -= XP_ORB_GRAVITY;

        // Line 72-77: lava fizz bounce
        let bpos = BlockPos::from_doubles(self.pos_x, self.pos_y, self.pos_z);
        if world.is_block_lava(bpos.x, bpos.y, bpos.z) {
            self.motion_y = 0.20000000298023224;
            self.motion_x = ((rng.next_float() - rng.next_float()) * 0.2_f32) as f64;
            self.motion_z = ((rng.next_float() - rng.next_float()) * 0.2_f32) as f64;
        }

        // Line 79: pushOutOfBlocks (note: EntityXPOrb does NOT set noClip!)
        let mid_y = (self.bb.min_y + self.bb.max_y) / 2.0;
        let _ = push_out_of_blocks(
            world,
            self.bb,
            self.pos_x,
            mid_y,
            self.pos_z,
            &mut self.motion_x,
            &mut self.motion_y,
            &mut self.motion_z,
            rng,
        );

        // Line 80-91: target player search cadence
        let range_sq = XP_ORB_MAGNET_RANGE * XP_ORB_MAGNET_RANGE;
        if self.xp_target_color < self.xp_color - 20 + (self.entity_id % 100) {
            let need_retarget = match self
                .closest_player_id
                .and_then(|id| players.iter().find(|p| p.entity_id == id))
            {
                None => true,
                Some(p) => p.distance_sq_to(self.pos_x, self.pos_y, self.pos_z) > range_sq,
            };
            if need_retarget {
                let mut best_id = None;
                let mut best_dist_sq = f64::INFINITY;
                for p in players {
                    if p.is_spectator {
                        continue;
                    }
                    let d2 = p.distance_sq_to(self.pos_x, self.pos_y, self.pos_z);
                    if d2 < range_sq && d2 < best_dist_sq {
                        best_dist_sq = d2;
                        best_id = Some(p.entity_id);
                    }
                }
                self.closest_player_id = best_id;
            }
            self.xp_target_color = self.xp_color;
        }

        // Clear target if player disappeared or became spectator
        let target_player = self
            .closest_player_id
            .and_then(|id| players.iter().find(|p| p.entity_id == id))
            .copied();
        if let Some(p) = target_player {
            if p.is_spectator {
                self.closest_player_id = None;
            } else {
                // Line 93-105: magnet pull
                self.apply_player_magnet(&p);
            }
        } else {
            self.closest_player_id = None;
        }

        // Line 107: moveEntity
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

        // Line 108-126: drag & -0.9 ground bounce
        let mut drag: f32 = 0.98;
        if self.on_ground {
            let bx = floor_double(self.pos_x);
            let by = floor_double(self.bb.min_y) - 1;
            let bz = floor_double(self.pos_z);
            drag = world.block_slipperiness(bx, by, bz) * 0.98_f32;
        }
        self.motion_x *= drag as f64;
        self.motion_y *= XP_ORB_VERTICAL_DRAG;
        self.motion_z *= drag as f64;
        if self.on_ground {
            self.motion_y *= XP_ORB_GROUND_BOUNCE;
        }

        // Line 128-132: color, age, 6000-tick despawn
        self.xp_color += 1;
        self.xp_orb_age += 1;
        if self.xp_orb_age >= XP_ORB_DESPAWN_AGE {
            self.is_dead = true;
        }
    }
}
