//! Live 20 TPS 1-to-1 Vanilla 1.8.9 `EntityAITasks` Goal Executor (`VanillaGoalLifecycle`).
//!
//! Executes every goal in `ai.target_tasks` and `ai.tasks` with exact vanilla 1.8.9 priorities,
//! `mutexBits`, preemption, A* pathfinding, `EntityMoveHelper`, `EntityLookHelper`,
//! `EntityBodyHelper`, `EntityJumpHelper`, and full 3D AABB physics (`step_mob_vanilla_physics`).


use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_nbt::combat_and_enchants::DamageSourceKind;

use crate::*;

mod combat_goals;
mod goal_lifecycle;
mod navigation;
mod passive_goals;

pub(crate) use navigation::*;
/// Snapshot of a connected player for fast zero-borrow-conflict AI target queries.
#[derive(Debug, Clone)]
pub(crate) struct AiPlayerSnap {
    pub(crate) conn_id: u64,
    pub(crate) entity_id: i32,
    pub(crate) dim: i32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) eye_height: f64,
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    #[allow(dead_code)]
    pub(crate) on_ground: bool,
    pub(crate) sneaking: bool,
    pub(crate) riding_entity_id: Option<i32>,
    pub(crate) gamemode: u8,
    pub(crate) is_dead: bool,
    pub(crate) wearing_pumpkin: bool,
    pub(crate) held_item_id: Option<i16>,
    pub(crate) health: f32,
    pub(crate) has_slowness: bool,
    pub(crate) has_poison: bool,
    pub(crate) has_weakness: bool,
    /// `true` when Invisibility (effect ID 14) is active (`EntityAINearestAttackableTarget.java:51`).
    pub(crate) is_invisible: bool,
    /// Fraction of armor slots `[5..=8]` occupied (`EntityPlayer.getArmorVisibility`, `0.0..=1.0`).
    pub(crate) armor_visibility: f64,
    /// Villager entity ID currently open in a trade window by this player (`EntityAITradePlayer`).
    pub(crate) trading_villager_eid: Option<i32>,
}

/// Snapshot of a living mob for mob-vs-mob AI (`HurtByTarget`, Zombie->Villager, AvoidEntity, FollowParent, Mate, Golems).
#[derive(Debug, Clone, Copy)]
pub(crate) struct AiMobSnap {
    pub(crate) entity_id: i32,
    pub(crate) mob_type: u8,
    pub(crate) dim: i32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) eye_h: f64,
    pub(crate) width: f64,
    pub(crate) hostile: bool,
    pub(crate) is_imob: bool,
    pub(crate) is_baby: bool,
    pub(crate) in_love: bool,
    pub(crate) sitting: bool,
    pub(crate) tamed: bool,
    pub(crate) owner_conn_id: Option<u64>,
}

/// A pending damage/knockback/on-hit-effect attack from a mob onto a connected player.
#[derive(Debug, Clone)]
pub(crate) struct PendingPlayerHit {
    pub(crate) conn_id: u64,
    pub(crate) damage: f32,
    pub(crate) source: DamageSourceKind,
    pub(crate) reason: String,
    pub(crate) attacker_eid: Option<i32>,
    /// Optional `(dx, dz, extra_launch_y)` for vanilla melee knockback (`0.4` XZ, `0.4 + extra_launch_y` Y).
    pub(crate) knockback: Option<(f64, f64, f64)>,
    /// Optional status effect `(dim, eff_id, amp, dur)` applied ONLY when `was_hurt == true`.
    pub(crate) on_hit_effect: Option<(i32, u8, u8, i32)>,
    /// Optional fire ignition ticks applied ONLY when `was_hurt == true`.
    pub(crate) on_hit_fire: Option<i16>,
}

/// A pending mob-vs-mob melee attack emitted by AI tasks during a single mob tick.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingMobAttack {
    pub(crate) target_eid: i32,
    pub(crate) attacker_eid: i32,
    pub(crate) attacker_mtype: u8,
    pub(crate) dmg: f32,
    pub(crate) kb: [f64; 3],
    pub(crate) post_clamp_kb_y: f64,
    pub(crate) on_hit_fire: i16,
    pub(crate) on_hit_effect: Option<(u8, u8, i32)>,
}

/// Pending side effects emitted by AI tasks during a single mob tick.
pub(crate) struct AiTickEffects<'a> {
    pub(crate) pending_player_hits: &'a mut Vec<PendingPlayerHit>,
    pub(crate) pending_player_hurt_by: &'a mut Vec<(u64, i32)>,
    #[allow(dead_code)]
    pub(crate) pending_player_effects: &'a mut Vec<(u64, i32, u8, u8, i32)>,
    #[allow(dead_code)]
    pub(crate) pending_player_fire: &'a mut Vec<(u64, i16)>,
    /// `(dim, x, y, z, radius, destroy_blocks, charged_creeper, exclude_mob_eid)`
    pub(crate) pending_explosions: &'a mut Vec<(i32, f64, f64, f64, f32, bool, bool, Option<i32>)>,
    pub(crate) pending_mob_attacks: &'a mut Vec<PendingMobAttack>,
    pub(crate) pending_mob_fall_damage: &'a mut Vec<(i32, f32)>,
    pub(crate) pending_call_for_help: &'a mut Vec<(u8, i32, f64, f64, f64, VanillaAiTarget)>,
    pub(crate) pending_silverfish_spawns: &'a mut Vec<(i32, f64, f64, f64)>,
    pub(crate) pending_pig_rod_wear: &'a mut Vec<u64>,
}

/// Encode `S1CPacketEntityMetadata` setting a single Short (type 1) DataWatcher entry (e.g. Enderman DW 16).
pub(crate) fn pkt_md_short(entity_id: i32, index: u8, value: i16) -> WirePacket {
    let mut buf = Vec::with_capacity(10);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((1u8 << 5) | (index & 0x1F)); // type 1 (Short)
    buf.extend_from_slice(&value.to_be_bytes());
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Execution context bridging a single mob's `VanillaTaskScheduler` to the live `ServerWorld`.
struct LiveMobAiCtx<'a, 'e> {
    mob: &'a mut ServerMob,
    ai: &'a mut MobAiController,
    world: &'a mut ServerWorld,
    players: &'a HashMap<u64, ConnectedPlayer>,
    player_snaps: &'a [AiPlayerSnap],
    mob_snaps: &'a [AiMobSnap],
    next_entity_id: &'a mut i32,
    spec: &'a MobSpec,
    difficulty: u8,
    daytime: i64,
    is_day: bool,
    is_raining: bool,
    open_sky: bool,
    in_water: bool,
    in_lava: bool,
    mob_griefing: bool,
    is_wither_skel: bool,
    has_helmet: bool,
    slime_size: u8,
    eff_dmg_mult: f32,
    eff_dmg_bonus: f32,
    pigzombie_anger: i32,
    can_open_doors: bool,
    is_flying_mob: bool,
    mob_width: f64,
    mob_height: f64,
    eye_h: f64,
    creeper_exploded: bool,
    nav_goal: Option<(BlockPos, f64)>,
    direct_move_dir: Option<(f64, f64, f64)>, // (dx, dz, speed_mult) for flying / swimming / strafing
    guardian_swim_target: Option<(f64, f64, f64, f64)>, // (gx, gy, gz, speed_mult) for GuardianMoveHelper
    effects: &'a mut AiTickEffects<'e>,
}

impl<'a, 'e> VanillaGoalLifecycle for LiveMobAiCtx<'a, 'e> {
    fn should_execute(&mut self, goal: VanillaAiGoal) -> bool {
        self.goal_should_execute(goal)
    }

    fn continue_executing(&mut self, goal: VanillaAiGoal) -> bool {
        self.goal_continue_executing(goal)
    }

    fn start_executing(&mut self, goal: VanillaAiGoal) {
        self.goal_start_executing(goal);
    }

    fn reset_task(&mut self, goal: VanillaAiGoal) {
        self.goal_reset_task(goal);
    }

    fn update_task(&mut self, goal: VanillaAiGoal) {
        self.goal_update_task(goal);
    }
}
