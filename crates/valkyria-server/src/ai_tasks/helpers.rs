use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_entities::mob_ai::{
    MOB_ID_CHICKEN, MOB_ID_COW, MOB_ID_CREEPER, MOB_ID_ENDERMAN, MOB_ID_PIG, MOB_ID_SHEEP,
    MOB_ID_SKELETON, MOB_ID_SPIDER, MOB_ID_VILLAGER, MOB_ID_ZOMBIE,
};

use crate::*;
// ============================================================================
// 2. Vanilla Helpers: MoveHelper, LookHelper, BodyHelper, JumpHelper
// ============================================================================

/// Exact vanilla 1.8.9 `SharedMonsterAttributes.movementSpeed` base values!
#[inline]
pub(crate) fn vanilla_base_move_speed(mob_type: u8, is_baby: bool) -> f64 {
    let base = match mob_type {
        MOB_ID_ZOMBIE => 0.23000000417232513,
        MOB_ID_SKELETON => 0.25,
        MOB_ID_CREEPER => 0.25,
        MOB_ID_SPIDER | 59 => 0.30000001192092896,
        53 => 0.5, // Giant
        MOB_ID_ENDERMAN => 0.30000001192092896,
        57 => 0.23000000417232513, // Zombie Pigman
        55 | 62 => 0.25,
        56 => 0.22,
        60 | 67 => 0.25,
        61 => 0.23000000417232513,
        64 => 0.6000000238418579,
        65 => 0.28,
        66 => 0.25,
        68 => 0.5,
        MOB_ID_PIG => 0.25,
        MOB_ID_SHEEP => 0.23000000417232513,
        MOB_ID_COW | 96 => 0.20000000298023224,
        MOB_ID_CHICKEN => 0.25,
        95 => 0.30000001192092896, // Wolf
        97 => 0.20000000298023224, // Snow Golem
        98 => 0.30000001192092896, // Ocelot
        99 => 0.25,                // Iron Golem
        100 => 0.225,              // Horse
        101 => 0.30000001192092896, // Rabbit
        MOB_ID_VILLAGER => 0.5,
        _ => 0.25,
    };
    if is_baby && matches!(mob_type, MOB_ID_ZOMBIE | 57) {
        base * 1.5
    } else {
        base
    }
}

#[inline]
pub(crate) fn wrap_deg_180(mut deg: f32) -> f32 {
    deg %= 360.0;
    if deg >= 180.0 {
        deg -= 360.0;
    } else if deg < -180.0 {
        deg += 360.0;
    }
    deg
}

/// Exact vanilla `EntityMoveHelper.limitAngle(float source, float target, float maxDelta)`.
#[inline]
pub(crate) fn limit_angle(source: f32, target: f32, max_delta: f32) -> f32 {
    let diff = wrap_deg_180(target - source).clamp(-max_delta, max_delta);
    wrap_deg_180(source + diff)
}

/// Vanilla `EntityMoveHelper` (`EntityMoveHelper.java`).
#[derive(Debug, Clone, Default)]
pub(crate) struct EntityMoveHelper {
    pub(crate) pos_x: f64,
    pub(crate) pos_y: f64,
    pub(crate) pos_z: f64,
    pub(crate) speed_mult: f64,
    pub(crate) updating: bool,
    /// Optional strafe vector override (used by Skeleton bow strafing).
    pub(crate) strafe_forward: f64,
    pub(crate) strafe_right: f64,
    pub(crate) strafing: bool,
}

impl EntityMoveHelper {
    pub(crate) fn set_move_to(&mut self, x: f64, y: f64, z: f64, speed_mult: f64) {
        self.pos_x = x;
        self.pos_y = y;
        self.pos_z = z;
        self.speed_mult = speed_mult;
        self.updating = true;
        self.strafing = false;
    }

    #[allow(dead_code)]
    pub(crate) fn set_strafe(&mut self, forward: f64, right: f64, speed_mult: f64) {
        self.strafe_forward = forward;
        self.strafe_right = right;
        self.speed_mult = speed_mult;
        self.strafing = true;
        self.updating = false;
    }

    pub(crate) fn clear(&mut self) {
        self.updating = false;
        self.strafing = false;
        self.speed_mult = 0.0;
    }

    /// Exact `EntityMoveHelper.onUpdateMoveHelper()`: returns `(move_forward, move_strafe, ai_move_speed, wants_jump)`.
    pub(crate) fn on_update(
        &mut self,
        mob: &mut ServerMob,
        base_speed: f64,
        eff_speed_mult: f64,
    ) -> (f64, f64, f64, bool) {
        if self.strafing {
            self.strafing = false;
            let spd = base_speed * self.speed_mult * eff_speed_mult;
            return (self.strafe_forward * spd, self.strafe_right * spd, spd, false);
        }
        if !self.updating {
            return (0.0, 0.0, 0.0, false);
        }
        self.updating = false;
        let dx = self.pos_x - mob.x;
        let dz = self.pos_z - mob.z;
        let dy = self.pos_y - (mob.y + 0.5).floor();
        let distance_sq = dx * dx + dy * dy + dz * dz;
        if distance_sq < 2.500000277905201e-7 {
            return (0.0, 0.0, 0.0, false);
        }
        // A mounted pig already turned via EntityAIControlledByPlayer.
        if mob.mob_type != MOB_ID_PIG || mob.rider_conn_id.is_none() {
            let angle = valkyria_physics::projectiles_and_items::mc_atan2(dz, dx);
            let target_yaw = (angle * 180.0 / f64::from(std::f32::consts::PI)) as f32 - 90.0;
            let turn = wrap_deg_180(target_yaw - mob.yaw).clamp(-30.0, 30.0);
            mob.yaw = (mob.yaw + turn).rem_euclid(360.0);
        }
        let spd = f64::from((base_speed * self.speed_mult * eff_speed_mult) as f32);
        let wants_jump = dy > 0.0 && (dx * dx + dz * dz) < 1.0;
        // Exact vanilla `EntityLiving.setAIMoveSpeed`: sets BOTH `landMovementFactor = spd` AND `moveForward = spd`!
        (spd, 0.0, spd, wants_jump)
    }
}

/// Vanilla `EntityLookHelper` (`EntityLookHelper.java`).
#[derive(Debug, Clone, Default)]
pub(crate) struct EntityLookHelper {
    pub(crate) pos_x: f64,
    pub(crate) pos_y: f64,
    pub(crate) pos_z: f64,
    pub(crate) delta_yaw: f32,
    pub(crate) delta_pitch: f32,
    pub(crate) is_looking: bool,
}

impl EntityLookHelper {
    pub(crate) fn set_look_position(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        delta_yaw: f32,
        delta_pitch: f32,
    ) {
        self.pos_x = x;
        self.pos_y = y;
        self.pos_z = z;
        self.delta_yaw = delta_yaw;
        self.delta_pitch = delta_pitch;
        self.is_looking = true;
    }

    /// Exact `EntityLookHelper.onUpdateLook()` (`EntityLookHelper.java:44-70`)!
    pub(crate) fn on_update_look(
        &mut self,
        mob: &mut ServerMob,
        eye_height: f64,
        render_yaw_offset: f32,
        is_navigating: bool,
    ) {
        mob.pitch = 0.0;
        if self.is_looking {
            self.is_looking = false;
            let dx = self.pos_x - mob.x;
            let dy = self.pos_y - (mob.y + eye_height);
            let dz = self.pos_z - mob.z;
            let horiz = (dx * dx + dz * dz).sqrt().max(1e-6);
            let target_yaw = (dz.atan2(dx).to_degrees() as f32) - 90.0;
            let target_pitch = (-(dy.atan2(horiz).to_degrees()) as f32).clamp(-89.0, 89.0);
            mob.pitch = limit_angle(mob.pitch, target_pitch, self.delta_pitch);
            mob.head_yaw = limit_angle(mob.head_yaw, target_yaw, self.delta_yaw);
        } else {
            mob.head_yaw = limit_angle(mob.head_yaw, render_yaw_offset, 10.0);
        }

        // Exact vanilla clamp: if navigating, clamp head_yaw within ±75° of renderYawOffset!
        let diff = wrap_deg_180(mob.head_yaw - render_yaw_offset);
        if is_navigating {
            if diff < -75.0 {
                mob.head_yaw = wrap_deg_180(render_yaw_offset - 75.0);
            } else if diff > 75.0 {
                mob.head_yaw = wrap_deg_180(render_yaw_offset + 75.0);
            }
        }
    }
}

/// Exact vanilla `EntityBodyHelper` (`EntityBodyHelper.java:14-50`).
/// Maintains `render_yaw_offset` separately from network `mob.yaw` (`rotationYaw`) —
/// NEVER mutates `mob.yaw` while stationary!
#[derive(Debug, Clone, Default)]
pub(crate) struct EntityBodyHelper {
    pub(crate) initialized: bool,
    pub(crate) render_yaw_offset: f32,
    pub(crate) rotation_tick_counter: u16,
    pub(crate) prev_head_yaw: f32,
}

impl EntityBodyHelper {
    #[inline]
    fn compute_angle_with_bound(target: f32, current: f32, bound: f32) -> f32 {
        let diff = wrap_deg_180(target - current).clamp(-bound, bound);
        wrap_deg_180(target - diff)
    }

    pub(crate) fn update_render_angles(&mut self, mob: &mut ServerMob, prev_x: f64, prev_z: f64) {
        if !self.initialized {
            self.render_yaw_offset = mob.yaw;
            self.prev_head_yaw = mob.head_yaw;
            self.initialized = true;
        }
        let dx = mob.x - prev_x;
        let dz = mob.z - prev_z;
        if dx * dx + dz * dz > 2.500000277905201e-7 {
            // Exact vanilla `EntityBodyHelper.java:17-21`: while moving, `renderYawOffset` tracks
            // `rotationYaw` (`mob.yaw`) and `rotationYawHead` is clamped within ±75°.
            self.render_yaw_offset = mob.yaw;
            mob.head_yaw = Self::compute_angle_with_bound(self.render_yaw_offset, mob.head_yaw, 75.0);
            self.prev_head_yaw = mob.head_yaw;
            self.rotation_tick_counter = 0;
        } else {
            let mut max_diff = 75.0f32;
            if wrap_deg_180(mob.head_yaw - self.prev_head_yaw).abs() > 15.0 {
                self.rotation_tick_counter = 0;
                self.prev_head_yaw = mob.head_yaw;
            } else {
                self.rotation_tick_counter = self.rotation_tick_counter.saturating_add(1);
                if self.rotation_tick_counter > 10 {
                    let decay = ((self.rotation_tick_counter - 10) as f32 / 10.0).min(1.0);
                    max_diff = (1.0 - decay) * 75.0;
                }
            }
            self.render_yaw_offset =
                Self::compute_angle_with_bound(mob.head_yaw, self.render_yaw_offset, max_diff);
        }
    }
}

/// Vanilla 1.8.9 `EntityRabbit.EnumMoveType` (`EntityRabbit.java:500-534`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum RabbitMoveType {
    #[allow(dead_code)]
    None,
    #[default]
    Hop,
    Step,
    Sprint,
    Attack,
}

impl RabbitMoveType {
    #[inline]
    pub(crate) const fn speed(self) -> f64 {
        match self {
            Self::None => 0.0,
            Self::Hop => 0.8,
            Self::Step => 1.0,
            Self::Sprint => 1.75,
            Self::Attack => 2.0,
        }
    }

    #[inline]
    pub(crate) const fn jump_vy(self) -> f64 {
        match self {
            Self::None => 0.0,
            Self::Hop => 0.2,
            Self::Step => 0.45,
            Self::Sprint => 0.4,
            Self::Attack => 0.7,
        }
    }

    #[inline]
    pub(crate) const fn duration(self) -> u8 {
        match self {
            Self::None => 30,
            Self::Hop => 20,
            Self::Step => 14,
            Self::Sprint => 1,
            Self::Attack => 7,
        }
    }
}

/// Vanilla `EntityJumpHelper` (`EntityJumpHelper.java`).
#[derive(Debug, Clone, Default)]
pub(crate) struct EntityJumpHelper {
    pub(crate) is_jumping: bool,
}

impl EntityJumpHelper {
    #[inline]
    pub(crate) fn set_jumping(&mut self) {
        self.is_jumping = true;
    }

    #[inline]
    pub(crate) fn take_jumping(&mut self) -> bool {
        let v = self.is_jumping;
        self.is_jumping = false;
        v
    }
}

// ============================================================================
// 3. Per-Mob 1-to-1 AI Controller State (`MobAiController`)
// ============================================================================

#[derive(Debug, Clone)]
pub(crate) struct MobAiController {
    pub(crate) tasks: VanillaTaskScheduler,
    pub(crate) target_tasks: VanillaTaskScheduler,
    pub(crate) move_helper: EntityMoveHelper,
    pub(crate) look_helper: EntityLookHelper,
    pub(crate) body_helper: EntityBodyHelper,
    pub(crate) jump_helper: EntityJumpHelper,
    /// Current `EntityLiving.attackTarget` (`Player` or `Mob`).
    pub(crate) attack_target: Option<VanillaAiTarget>,
    /// Candidate retained between shouldExecute and startExecuting.
    pub(crate) pending_attack_target: Option<VanillaAiTarget>,
    pub(crate) parent_target: Option<i32>,
    /// Last attacker (`EntityLivingBase.entityLivingToAttack`) & remaining revenge ticks (`100` vanilla).
    pub(crate) revenge_target: Option<VanillaAiTarget>,
    pub(crate) revenge_ticks: u16,
    /// Ambient living sound timer (`EntityLiving.livingSoundTime`).
    pub(crate) living_sound_timer: i16,
    /// Last goal passed to A* navigator (prevents unnecessary 10-tick recalculation on static Wander goals).
    pub(crate) last_nav_goal: Option<BlockPos>,
    /// Current starting corner, so repeated requests for the same path
    /// retain the cursor already advanced by the navigator.
    pub(crate) last_nav_start: Option<BlockPos>,
    pub(crate) request_repath: bool,
    pub(crate) last_melee_target_pos: Option<[f64; 3]>,
    pub(crate) melee_repath_delay: u8,
    /// Active A* destination for movement goals (`Wander`, `Panic`, `FleeSun`, `AvoidEntity`, `MoveIndoors`, etc.).
    pub(crate) active_goal_pos: Option<BlockPos>,
    pub(crate) active_goal_speed: f64,
    pub(crate) active_goal_timer: u16,
    /// Idle head-glance state (`EntityAILookIdle`).
    pub(crate) look_idle_ticks: u16,
    pub(crate) look_idle_dx: f64,
    pub(crate) look_idle_dz: f64,
    /// WatchClosest duration & target (`EntityAIWatchClosest`).
    pub(crate) watch_ticks: u16,
    /// Sheep `EntityAIEatGrass` 40-tick countdown.
    pub(crate) sheep_eat_ticks: u8,
    /// Ticks left before a fixed-interval ranged attack. A negative value
    /// starts the first interval on the first update of the current goal.
    pub(crate) ranged_attack_time: i16,
    /// Skeleton strafe direction and consecutive visible ticks.
    #[allow(dead_code)]
    pub(crate) strafe_clockwise: bool,
    pub(crate) strafe_timer: u8,
    /// Zombie Hard-mode `EntityAIBreakDoor` target & progress (`0..200`).
    pub(crate) door_break_pos: Option<BlockPos>,
    pub(crate) door_break_ticks: u16,
    /// Villager recently opened door (`EntityAIOpenDoor`) & auto-close timer.
    pub(crate) opened_door: Option<(BlockPos, u8)>,
    /// Spider/Wolf `EntityAILeapAtTarget` cooldown.
    pub(crate) leap_cooldown: u8,
    /// Rabbit hop delay (`EntityRabbit.currentMoveTypeDuration`), move type & airborne tracking.
    pub(crate) rabbit_hop_delay: u8,
    pub(crate) rabbit_move_type: RabbitMoveType,
    pub(crate) rabbit_in_air: bool,
    /// Bat ceiling-hanging state (`EntityBat.getIsBatHanging`, DW 16 bit 0) & 3D `spawnPosition` target.
    pub(crate) bat_hanging: bool,
    pub(crate) bat_spawn_pos: Option<BlockPos>,
    /// Guardian smooth `GuardianMoveHelper` AI swim speed (`EntityGuardian.java:539`).
    pub(crate) guardian_ai_speed: f64,
    /// Slime `AISlimeFaceRandom` facing angle & countdown timer (`EntitySlime.java:360-363`).
    pub(crate) slime_face_timer: u16,
    pub(crate) slime_target_yaw: f32,
    /// Enderman carried block `(block_id, meta)` synced via DW 16 (Short) & DW 17 (Byte).
    pub(crate) enderman_carried_block: Option<(u16, u8)>,
    /// Ocelot/Cat sitting on Chest/Furnace/Bed (`EntityAIOcelotSit`).
    pub(crate) cat_sit_target: Option<BlockPos>,
    pub(crate) cat_sit_ticks: u16,
    pub(crate) cat_perch_sitting: bool,
    /// Villager breeding cooldown (`EntityVillager`).
    pub(crate) villager_breed_cooldown: u16,
    /// `EntityAITempt` 100-tick reset cooldown & Ocelot movement-scare tracking (`EntityAITempt.java:37-92`).
    pub(crate) tempt_delay: u16,
    pub(crate) tempt_target_conn: Option<u64>,
    pub(crate) tempt_last_pos: [f64; 3],
    pub(crate) tempt_last_rot: [f32; 2],
    /// `EntityAIBeg` Wolf head-tilt timer & synced DW 19 flag (`EntityAIBeg.java:1-70`).
    pub(crate) beg_ticks: u16,
    pub(crate) beg_active: bool,
    /// `EntityAITarget.targetUnseenTicks` (`> 60` consecutive unseen ticks drops target).
    pub(crate) target_unseen_ticks: u16,
    /// `EntityAIControlledByPlayer` Pig steering speed ramp & boost max duration (`EntityAIControlledByPlayer.java`).
    pub(crate) pig_steer_speed: f32,
    pub(crate) pig_boost_max_ticks: u16,
    /// Consecutive ticks a navigating mob made negligible horizontal progress or collided with a wall.
    pub(crate) stuck_ticks: u8,
    /// Last broadcast Wither main-head watched target ID (`DW 17`) so losing a target cleanly resets to `0`.
    pub(crate) wither_main_target: i32,
}

impl MobAiController {
    /// EntityAIArrowAttack decrements before checking for zero. If an
    /// attempted shot is blocked, the next update starts a fresh interval.
    pub(crate) fn advance_ranged_attack(&mut self, interval: i16, can_fire: bool) -> bool {
        self.ranged_attack_time -= 1;
        if self.ranged_attack_time == 0 && can_fire {
            self.ranged_attack_time = interval;
            return true;
        }
        if self.ranged_attack_time < 0 {
            self.ranged_attack_time = interval;
        }
        false
    }

    pub(crate) fn new_for_mob(mob_type: u8, is_wither_skeleton: bool) -> Self {
        let (tasks, target_tasks) = build_vanilla_tasks_for_mob(mob_type, is_wither_skeleton);
        Self {
            tasks,
            target_tasks,
            move_helper: EntityMoveHelper::default(),
            look_helper: EntityLookHelper::default(),
            body_helper: EntityBodyHelper::default(),
            jump_helper: EntityJumpHelper::default(),
            attack_target: None,
            pending_attack_target: None,
            parent_target: None,
            revenge_target: None,
            revenge_ticks: 0,
            living_sound_timer: 0,
            last_nav_goal: None,
            last_nav_start: None,
            request_repath: false,
            last_melee_target_pos: None,
            melee_repath_delay: 0,
            active_goal_pos: None,
            active_goal_speed: 1.0,
            active_goal_timer: 0,
            look_idle_ticks: 0,
            look_idle_dx: 0.0,
            look_idle_dz: 1.0,
            watch_ticks: 0,
            sheep_eat_ticks: 0,
            ranged_attack_time: -1,
            strafe_clockwise: false,
            strafe_timer: 0,
            door_break_pos: None,
            door_break_ticks: 0,
            opened_door: None,
            leap_cooldown: 0,
            rabbit_hop_delay: 0,
            rabbit_move_type: RabbitMoveType::Hop,
            rabbit_in_air: false,
            bat_hanging: false,
            bat_spawn_pos: None,
            guardian_ai_speed: 0.0,
            slime_face_timer: 0,
            slime_target_yaw: 0.0,
            enderman_carried_block: None,
            cat_sit_target: None,
            cat_sit_ticks: 0,
            cat_perch_sitting: false,
            villager_breed_cooldown: 0,
            tempt_delay: 0,
            tempt_target_conn: None,
            tempt_last_pos: [0.0; 3],
            tempt_last_rot: [0.0; 2],
            beg_ticks: 0,
            beg_active: false,
            target_unseen_ticks: 0,
            pig_steer_speed: 0.0,
            pig_boost_max_ticks: 0,
            stuck_ticks: 0,
            wither_main_target: 0,
        }
    }
}

// ============================================================================
// 4. Vanilla `RandomPositionGenerator` (1-to-1 `RandomPositionGenerator.java`)
// ============================================================================

/// Exact vanilla `RandomPositionGenerator.findRandomTarget(entity, xzRange, yRange)`.
pub(crate) fn random_position_target(
    world: &mut ServerWorld,
    dimension: i32,
    ox: f64,
    oy: f64,
    oz: f64,
    xz_range: i32,
    y_range: i32,
    away_from: Option<(f64, f64)>,
    can_open_doors: bool,
) -> Option<BlockPos> {
    let bx = ox.floor() as i32;
    let by = oy.floor() as i32;
    let bz = oz.floor() as i32;
    let mut best: Option<(f64, BlockPos)> = None;

    for _ in 0..10 {
        let rx = world.rng.next_int((2 * xz_range + 1) as u32) as i32 - xz_range;
        let ry = world.rng.next_int((2 * y_range + 1) as u32) as i32 - y_range;
        let rz = world.rng.next_int((2 * xz_range + 1) as u32) as i32 - xz_range;

        if let Some((ax, az)) = away_from {
            let dot = f64::from(rx) * (ox - ax) + f64::from(rz) * (oz - az);
            if dot < 0.0 {
                continue;
            }
        }

        let tx = bx + rx;
        let tz = bz + rz;
        if !is_chunk_loaded_in_dim(world, dimension, tx >> 4, tz >> 4) {
            continue;
        }
        let mut ty = (by + ry).clamp(2, 250);
        // Settle onto walkable ground: if candidate landed inside solid terrain (hillside/tree base),
        // climb up to 4 blocks to find the surface; otherwise drop down up to 6 blocks to land on ground.
        if !is_mob_block_passable(world, dimension, BlockPos::new(tx, ty, tz), can_open_doors) {
            for _ in 0..4 {
                if ty >= 250 {
                    break;
                }
                ty += 1;
                if is_mob_block_passable(world, dimension, BlockPos::new(tx, ty, tz), can_open_doors) {
                    break;
                }
            }
        } else {
            for _ in 0..6 {
                let below = BlockPos::new(tx, ty - 1, tz);
                if is_projectile_blocking(world.get_block_in_dim(dimension, below) >> 4) {
                    break;
                }
                if ty <= 2 {
                    break;
                }
                ty -= 1;
            }
        }

        let feet = BlockPos::new(tx, ty, tz);
        let head = BlockPos::new(tx, ty + 1, tz);
        let below = BlockPos::new(tx, ty - 1, tz);
        let feet_block_id = world.get_block_in_dim(dimension, feet) >> 4;
        let below_block_id = world.get_block_in_dim(dimension, below) >> 4;

        if is_projectile_blocking(below_block_id)
            && !matches!(below_block_id, 10 | 11 | 51 | 81)
            && !matches!(feet_block_id, 8 | 9 | 10 | 11 | 51 | 81)
            && is_mob_block_passable(world, dimension, feet, can_open_doors)
            && is_mob_block_passable(world, dimension, head, can_open_doors)
        {
            // Score: prefer grass/solid terrain, and when fleeing prefer farther distance
            let weight = if let Some((ax, az)) = away_from {
                (f64::from(tx) - ax).powi(2) + (f64::from(tz) - az).powi(2)
            } else if below_block_id == 2 {
                10.0
            } else {
                1.0
            };
            if best.is_none_or(|(bw, _)| weight > bw) {
                best = Some((weight, feet));
            }
        }
    }

    best.map(|(_, pos)| pos)
}

/// Vanilla `EntityAIPanic.getRandPos`: search nearest water block within ±5 XZ / ±4 Y when burning!
pub(crate) fn find_nearest_water_pos(
    world: &mut ServerWorld,
    dimension: i32,
    origin: BlockPos,
) -> Option<BlockPos> {
    let mut best: Option<(i32, BlockPos)> = None;
    for dx in -5..=5 {
        let bx = origin.x + dx;
        for dz in -5..=5 {
            let bz = origin.z + dz;
            if !is_chunk_loaded_in_dim(world, dimension, bx >> 4, bz >> 4) {
                continue;
            }
            for dy in -4..=4 {
                let by = origin.y + dy;
                if !(1..255).contains(&by) {
                    continue;
                }
                let block_pos = BlockPos::new(bx, by, bz);
                if matches!(world.get_block_in_dim(dimension, block_pos) >> 4, 8 | 9) {
                    let distance_sq = dx * dx + dy * dy + dz * dz;
                    if best.is_none_or(|(bd2, _)| distance_sq < bd2) {
                        best = Some((distance_sq, block_pos));
                    }
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Vanilla `EntityAIFleeSun.findPossibleShelter`: find shaded or water block within ±10 XZ / ±3 Y!
pub(crate) fn find_shade_shelter_pos(
    world: &mut ServerWorld,
    dimension: i32,
    origin: BlockPos,
) -> Option<BlockPos> {
    for _ in 0..10 {
        let tx = origin.x + (world.rng.next_int(20) as i32 - 10);
        let ty = (origin.y + (world.rng.next_int(6) as i32 - 3)).clamp(2, 250);
        let tz = origin.z + (world.rng.next_int(20) as i32 - 10);
        if !is_chunk_loaded_in_dim(world, dimension, tx >> 4, tz >> 4) {
            continue;
        }
        let feet = BlockPos::new(tx, ty, tz);
        let head = BlockPos::new(tx, ty + 1, tz);
        let below = BlockPos::new(tx, ty - 1, tz);
        let fbid = world.get_block_in_dim(dimension, feet) >> 4;
        let below_id = world.get_block_in_dim(dimension, below) >> 4;
        let is_water = matches!(fbid, 8 | 9);
        let has_cover = !is_open_sky_at(world, dimension, tx, ty, tz);
        if (is_water || has_cover)
            && (is_water
                || (is_projectile_blocking(below_id)
                    && !matches!(below_id, 10 | 11 | 51 | 81)
                    && is_mob_block_passable(world, dimension, feet, false)
                    && is_mob_block_passable(world, dimension, head, false)))
        {
            return Some(feet);
        }
    }
    None
}

/// Exact vanilla `EntityAIOcelotSit.shouldMoveTo` (`EntityAIOcelotSit.java:53-77`):
/// air directly above AND base block is an UNOPENED Chest (`54`, `numPlayersUsing < 1`),
/// Lit Furnace (`62`), or Bed FOOT (`26`, `(meta & 8) == 0`).
pub(crate) fn is_valid_cat_sit_base(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    block_pos: BlockPos,
) -> bool {
    if !(1..254).contains(&block_pos.y) {
        return false;
    }
    let above = BlockPos::new(block_pos.x, block_pos.y + 1, block_pos.z);
    if (world.get_block_in_dim(dimension, above) >> 4) != 0 {
        return false;
    }
    let block_state = world.get_block_in_dim(dimension, block_pos);
    let block_id = block_state >> 4;
    if block_id == 54 {
        let chest_in_use = players.values().any(|p| {
            p.dimension == dimension
                && matches!(
                    p.open_window.as_ref().map(|w| &w.kind),
                    Some(OpenContainerKind::Chest(bps)) if bps.contains(&block_pos)
                )
        });
        !chest_in_use
    } else if block_id == 62 {
        true
    } else if block_id == 26 {
        (block_state & 8) == 0
    } else {
        false
    }
}

/// Vanilla `EntityAIOcelotSit`: find nearby unopened Chest (54), Lit Furnace (62), or Bed FOOT (26, meta&8==0) within ±8 XZ / ±1 Y!
pub(crate) fn find_cat_sit_block(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    origin: BlockPos,
) -> Option<BlockPos> {
    let mut best: Option<(i32, BlockPos)> = None;
    for dx in -8..=8 {
        let bx = origin.x + dx;
        for dz in -8..=8 {
            let bz = origin.z + dz;
            if !is_chunk_loaded_in_dim(world, dimension, bx >> 4, bz >> 4) {
                continue;
            }
            for dy in -1..=1 {
                let by = origin.y + dy;
                if !(1..254).contains(&by) {
                    continue;
                }
                let block_pos = BlockPos::new(bx, by, bz);
                if is_valid_cat_sit_base(world, players, dimension, block_pos) {
                    let distance_sq = dx * dx + dy * dy + dz * dz;
                    if best.is_none_or(|(bd2, _)| distance_sq < bd2) {
                        best = Some((distance_sq, BlockPos::new(bx, by + 1, bz)));
                    }
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Exact vanilla `EntityEnderman.carriableBlocks` set!
#[inline]
pub(crate) fn is_enderman_carriable(block_id: u16) -> bool {
    matches!(
        block_id,
        2 | 3 | 12 | 13 | 37 | 38 | 39 | 40 | 46 | 81 | 82 | 86 | 103 | 110
    )
}

#[inline]
pub(crate) fn is_open_sky_at(world: &mut ServerWorld, dimension: i32, bx: i32, by: i32, bz: i32) -> bool {
    if !is_chunk_loaded_in_dim(world, dimension, bx >> 4, bz >> 4) {
        return true;
    }
    for y in (by + 1).max(0)..256 {
        let block_id = world.get_block_in_dim(dimension, BlockPos::new(bx, y, bz)) >> 4;
        if block_id != 0 && !matches!(block_id, 20 | 95 | 102 | 160 | 50 | 75 | 76) {
            return false;
        }
    }
    true
}
