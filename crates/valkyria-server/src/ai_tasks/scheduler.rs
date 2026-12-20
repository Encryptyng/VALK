use valkyria_entities::mob_ai::{
    MOB_ID_CHICKEN, MOB_ID_COW, MOB_ID_CREEPER, MOB_ID_ENDERMAN, MOB_ID_PIG, MOB_ID_SHEEP,
    MOB_ID_SKELETON, MOB_ID_SPIDER, MOB_ID_VILLAGER, MOB_ID_ZOMBIE,
};
// ============================================================================
// 1. Vanilla EntityAITasks Scheduler (1-to-1 `EntityAITasks.java`)
// ============================================================================

/// Vanilla 1.8.9 `EntityAIBase` mutex bitmask constants.
pub(crate) mod ai_mutex {
    pub(crate) const NONE: u8 = 0;
    pub(crate) const MOVE: u8 = 1;
    pub(crate) const LOOK: u8 = 2;
    pub(crate) const SWIM: u8 = 4;
    pub(crate) const TARGET: u8 = 1;
    pub(crate) const MOVE_LOOK: u8 = MOVE | LOOK;
    pub(crate) const MOVE_SWIM: u8 = MOVE | SWIM;
    pub(crate) const ALL: u8 = MOVE | LOOK | SWIM;
}

/// Active combat target (`EntityLiving.attackTarget`): either a Player or another Mob!
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VanillaAiTarget {
    Player(u64),
    Mob(i32),
}

/// Which entity class `EntityAIAvoidEntity` flees from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AvoidKind {
    /// Creeper fleeing Ocelots (98).
    Ocelot,
    /// Villager fleeing Zombies (54).
    Zombie,
    /// Wild Ocelot fleeing Players (unless sneaking/holding fish).
    PlayerScare,
    /// Rabbit fleeing Players (1.9+; unused in 1.8.9).
    #[allow(dead_code)]
    Player,
    /// Rabbit / Skeleton fleeing Wolves (95).
    Wolf,
    /// Rabbit fleeing Hostile mobs (1.9+; unused in 1.8.9).
    #[allow(dead_code)]
    Hostile,
}

/// Exact vanilla 1.8.9 `EntityAIBase` goal catalogue (both `tasks` and `targetTasks`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum VanillaAiGoal {
    // ---- targetTasks (mutex = TARGET = 1) ----
    /// `EntityAIHurtByTarget`: retaliates against any player OR mob that damaged this entity.
    HurtByTarget { call_for_help: bool },
    /// `EntityAIOwnerHurtByTarget`: tamed Wolf attacks whatever damaged its owner.
    OwnerHurtByTarget,
    /// `EntityAIOwnerHurtTarget`: tamed Wolf attacks whatever its owner attacked.
    OwnerHurtTarget,
    /// `EntityAINearestAttackableTarget(EntityPlayer)`: hostile player acquisition.
    NearestAttackablePlayer,
    /// `EntityAINearestAttackableTarget(EntityVillager)`: Zombie hunts Villagers.
    NearestAttackableVillager,
    /// `EntityAINearestAttackableTarget(IMob)`: Iron Golem / Snow Golem / Tamed Wolf defense.
    NearestAttackableHostile { exclude_creeper: bool },
    /// `EntityAITargetNonTamed`: untamed Wolf hunts Sheep/Rabbit; wild Ocelot hunts Chicken.
    NearestAttackablePrey,
    /// `EntityAINearestAttackableTarget(specific mob)`: Skeleton->IronGolem(99), Enderman->Endermite(67), Guardian->Squid(94).
    NearestAttackableMob { mob_type: u8 },
    /// `EntityWither`: targets any non-undead living mob within range.
    NearestAttackableNonUndead,
    /// `EntityAIDefendVillage`: village-spawned Iron Golem defends against village aggressors & low-rep players.
    DefendVillage,

    // ---- tasks (exact vanilla mutexBits) ----
    /// `EntityAISwimming` (mutex `SWIM = 4`).
    Swim,
    /// `EntityAISit` (mutex `MOVE | SWIM = 5`).
    Sit,
    /// `EntityAIPanic` (mutex `MOVE = 1`): seeks water when burning or random safe point via A*.
    Panic { speed_mult: f64 },
    /// `EntityAIFleeSun` (mutex `MOVE = 1`): Zombie/Skeleton seeks shade or water under daylight.
    FleeSun { speed_mult: f64 },
    /// `EntityAIAvoidEntity` (mutex `MOVE = 1`): Creeper->Ocelot, Villager->Zombie, Ocelot->Player, Rabbit->Player/Wolf/Hostile.
    AvoidEntity {
        kind: AvoidKind,
        radius: f64,
        far_speed: f64,
        near_speed: f64,
    },
    /// `EntityAICreeperSwell` (mutex `MOVE = 1`).
    CreeperSwell,
    /// `EntityAILeapAtTarget` (mutex `MOVE | SWIM = 5`).
    LeapAtTarget { leap_y: f64 },
    /// `EntityAIBreakDoor` (mutex `MOVE = 1`, Hard-mode Zombie).
    BreakDoor,
    /// `EntityAIAttackOnCollide` (mutex `MOVE | LOOK = 3`, supports Player & Mob targets).
    AttackOnCollide { speed_mult: f64 },
    /// `EntityAIArrowAttack` / ranged combat (mutex `MOVE | LOOK = 3`, supports Player & Mob targets).
    ArrowAttack { speed_mult: f64, max_range: f64 },
    /// `EntityAIMate` (mutex `MOVE | LOOK = 3`).
    Mate { speed_mult: f64 },
    /// `EntityAITempt` (mutex `MOVE | LOOK = 3`).
    Tempt {
        speed_mult: f64,
        scared_by_movement: bool,
    },
    /// `EntityAIFollowParent` (mutex `MOVE = 1`): baby follows nearest same-species adult.
    FollowParent { speed_mult: f64 },
    /// `EntityAIFollowOwner` (mutex `MOVE | LOOK = 3`): tamed Wolf / Ocelot.
    FollowOwner {
        speed_mult: f64,
        min_dist: f64,
        max_dist: f64,
    },
    /// `EntityAIOcelotSit` (mutex `MOVE = 1`): tamed Cat sits on Chest/Lit Furnace/Bed.
    OcelotSit { speed_mult: f64 },
    /// `EntityAIMoveIndoors` (mutex `MOVE = 1`): Villager seeks indoor Village door at night/rain.
    MoveIndoors,
    /// `EntityAIHarvestFarmland` (mutex `MOVE = 1`): Farmer Villager harvests/replants mature crops.
    HarvestFarmland { speed_mult: f64 },
    /// `EntityRabbit.AIRaidFarm` (mutex `MOVE = 1`): Rabbit eats mature Carrots.
    RaidGarden { speed_mult: f64 },
    /// `EntityAIEatGrass` (mutex `MOVE | LOOK | SWIM = 7`): Sheep grass-eating & wool regrowth.
    EatGrass,
    /// `EntityEnderman.AITakeBlock` + `AIPlaceBlock` (mutex `NONE = 0`).
    EndermanBlockCarry,
    /// `EntityBat` ceiling roosting (`DW 16 = 1`) + 3D flight (mutex `MOVE | SWIM = 5`).
    BatRoost,
    /// `EntitySlime` / `EntityMagmaCube` hopping controller (mutex `ALL = 7`).
    SlimeHop,
    /// `EntitySilverfish.AISummonSilverfish`: wakes nearby Monster Eggs after entity/magic damage (mutex `NONE = 0`).
    SilverfishSummon,
    /// `EntitySilverfish.AIHideInStone`: hides in adjacent Stone/Cobble/StoneBrick or wanders (mutex `MOVE = 1`).
    SilverfishHideInStone,
    /// `EntityAIWander` (mutex `MOVE = 1`, vanilla `chance = 120`).
    Wander { speed_mult: f64, chance: u32 },
    /// `EntityAIBeg` (mutex `LOOK = 2`, Wolf DW 19 head-tilt when player holds bone/meat).
    Beg { min_dist: f64 },
    /// `EntityAITradePlayer` + `EntityAILookAtTradePlayer` (mutex `MOVE | SWIM = 5`, Villager freezes & faces trader).
    TradePlayer,
    /// `EntityAIWatchClosest` (mutex `LOOK = 2`).
    WatchClosest { max_dist: f64 },
    /// `EntityAILookIdle` (mutex `MOVE | LOOK = 3`).
    LookIdle,
}

impl VanillaAiGoal {
    /// Exact vanilla 1.8.9 `EntityAIBase.getMutexBits()`.
    #[inline]
    pub(crate) const fn mutex_bits(&self) -> u8 {
        match *self {
            Self::HurtByTarget { .. }
            | Self::OwnerHurtByTarget
            | Self::OwnerHurtTarget
            | Self::NearestAttackablePlayer
            | Self::NearestAttackableVillager
            | Self::NearestAttackableHostile { .. }
            | Self::NearestAttackablePrey
            | Self::NearestAttackableMob { .. }
            | Self::NearestAttackableNonUndead
            | Self::DefendVillage => ai_mutex::TARGET,
            Self::Swim => ai_mutex::SWIM,
            Self::Sit | Self::TradePlayer => ai_mutex::MOVE_SWIM,
            Self::Panic { .. }
            | Self::FleeSun { .. }
            | Self::AvoidEntity { .. }
            | Self::CreeperSwell
            | Self::BreakDoor
            | Self::FollowParent { .. }
            | Self::OcelotSit { .. }
            | Self::MoveIndoors
            | Self::HarvestFarmland { .. }
            | Self::RaidGarden { .. }
            | Self::SilverfishHideInStone
            | Self::Wander { .. } => ai_mutex::MOVE,
            Self::LeapAtTarget { .. } | Self::BatRoost => ai_mutex::MOVE_SWIM,
            Self::AttackOnCollide { .. }
            | Self::ArrowAttack { .. }
            | Self::Mate { .. }
            | Self::Tempt { .. }
            | Self::FollowOwner { .. }
            | Self::LookIdle => ai_mutex::MOVE_LOOK,
            Self::EatGrass | Self::SlimeHop => ai_mutex::ALL,
            Self::EndermanBlockCarry | Self::SilverfishSummon => ai_mutex::NONE,
            Self::Beg { .. } | Self::WatchClosest { .. } => ai_mutex::LOOK,
        }
    }

    /// Exact vanilla 1.8.9 `EntityAIBase.isInterruptible()` (`EntityAIBase.java:12-14`):
    /// no `EntityAI*` subclass in 1.8.9 overrides `isInterruptible()` to return `false`.
    #[inline]
    pub(crate) const fn is_interruptible(&self) -> bool {
        true
    }
}

#[derive(Debug, Clone)]
pub(crate) struct VanillaTaskEntry {
    pub(crate) priority: i32,
    pub(crate) goal: VanillaAiGoal,
    pub(crate) mutex_bits: u8,
    pub(crate) interruptible: bool,
    pub(crate) active: bool,
}

impl VanillaTaskEntry {
    pub(crate) const fn new(priority: i32, goal: VanillaAiGoal) -> Self {
        Self {
            priority,
            mutex_bits: goal.mutex_bits(),
            interruptible: goal.is_interruptible(),
            goal,
            active: false,
        }
    }
}

/// Lifecycle callbacks matching `net.minecraft.entity.ai.EntityAIBase`.
pub(crate) trait VanillaGoalLifecycle {
    fn should_execute(&mut self, goal: VanillaAiGoal) -> bool;
    fn continue_executing(&mut self, goal: VanillaAiGoal) -> bool;
    fn start_executing(&mut self, goal: VanillaAiGoal);
    fn reset_task(&mut self, goal: VanillaAiGoal);
    fn update_task(&mut self, goal: VanillaAiGoal);
}

/// Exact 1-to-1 `net.minecraft.entity.ai.EntityAITasks`.
#[derive(Debug, Clone)]
pub(crate) struct VanillaTaskScheduler {
    pub(crate) entries: Vec<VanillaTaskEntry>,
    pub(crate) tick_count: u64,
    /// Vanilla 1.8.9 default: `3` ticks between full `shouldExecute` sweeps.
    pub(crate) tick_rate: u64,
}

impl Default for VanillaTaskScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl VanillaTaskScheduler {
    pub(crate) fn new() -> Self {
        Self {
            entries: Vec::new(),
            tick_count: 0,
            tick_rate: 3,
        }
    }

    /// Add task stably sorted by `priority` (lower number = higher priority, exact vanilla order).
    pub(crate) fn add_task(&mut self, priority: i32, goal: VanillaAiGoal) {
        let entry = VanillaTaskEntry::new(priority, goal);
        let pos = self
            .entries
            .iter()
            .position(|e| e.priority > priority)
            .unwrap_or(self.entries.len());
        self.entries.insert(pos, entry);
    }

    /// Exact vanilla `EntityAITasks.areTasksCompatible` (delegated to `valkyria-entities`).
    #[inline]
    pub(crate) const fn are_tasks_compatible(a: u8, b: u8) -> bool {
        valkyria_entities::mob_ai::EntityAiTasks::are_tasks_compatible(a, b)
    }

    /// Exact vanilla `EntityAITasks.canUse(taskEntry)`.
    pub(crate) fn can_use(&self, idx: usize) -> bool {
        let Some(entry) = self.entries.get(idx) else {
            return false;
        };
        for (oidx, other) in self.entries.iter().enumerate() {
            if oidx == idx || !other.active {
                continue;
            }
            if entry.priority >= other.priority {
                if !Self::are_tasks_compatible(entry.mutex_bits, other.mutex_bits) {
                    return false;
                }
            } else if !other.interruptible {
                return false;
            }
        }
        true
    }

    /// Exact vanilla `EntityAITasks.onUpdateTasks()`.
    ///
    /// Handles preemption when a higher-priority task starts and collides with a lower-priority
    /// active task's `mutexBits` (exact vanilla `EntityAITasks.java:75-120`).
    pub(crate) fn on_update_tasks(&mut self, lc: &mut dyn VanillaGoalLifecycle) {
        let rate = self.tick_rate.max(1);
        let setup_tick = self.tick_count.is_multiple_of(rate);
        self.tick_count = self.tick_count.wrapping_add(1);

        if setup_tick {
            let len = self.entries.len();
            for idx in 0..len {
                let goal = self.entries[idx].goal;
                if self.entries[idx].active {
                    if self.can_use(idx) && lc.continue_executing(goal) {
                        continue;
                    }
                    lc.reset_task(goal);
                    self.entries[idx].active = false;
                }
                if self.can_use(idx) && lc.should_execute(goal) {
                    // Preempt any lower-priority active tasks whose mutexBits collide!
                    let prio = self.entries[idx].priority;
                    let mb = self.entries[idx].mutex_bits;
                    for oidx in 0..len {
                        if oidx != idx
                            && self.entries[oidx].active
                            && self.entries[oidx].priority > prio
                            && !Self::are_tasks_compatible(mb, self.entries[oidx].mutex_bits)
                        {
                            let ogoal = self.entries[oidx].goal;
                            lc.reset_task(ogoal);
                            self.entries[oidx].active = false;
                        }
                    }
                    lc.start_executing(goal);
                    self.entries[idx].active = true;
                }
            }
        } else {
            let len = self.entries.len();
            for idx in 0..len {
                if !self.entries[idx].active {
                    continue;
                }
                let goal = self.entries[idx].goal;
                if !lc.continue_executing(goal) {
                    lc.reset_task(goal);
                    self.entries[idx].active = false;
                }
            }
        }

        let len = self.entries.len();
        for idx in 0..len {
            if self.entries[idx].active {
                let goal = self.entries[idx].goal;
                lc.update_task(goal);
            }
        }
    }

    #[allow(dead_code)]
    pub(crate) fn is_goal_active(&self, pred: impl Fn(VanillaAiGoal) -> bool) -> bool {
        self.entries.iter().any(|e| e.active && pred(e.goal))
    }
}

/// Build the exact vanilla 1.8.9 `tasks` and `targetTasks` lists for a mob type!
pub(crate) fn build_vanilla_tasks_for_mob(
    mob_type: u8,
    is_wither_skeleton: bool,
) -> (VanillaTaskScheduler, VanillaTaskScheduler) {
    let mut tasks = VanillaTaskScheduler::new();
    let mut targets = VanillaTaskScheduler::new();

    match mob_type {
        // EntityZombie.java:91-118 (Zombies do NOT flee sun in vanilla 1.8.9 — only Skeletons do!)
        MOB_ID_ZOMBIE => {
            tasks.add_task(0, VanillaAiGoal::Swim);
            tasks.add_task(1, VanillaAiGoal::BreakDoor);
            tasks.add_task(2, VanillaAiGoal::AttackOnCollide { speed_mult: 1.0 });
            tasks.add_task(7, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(8, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(8, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::HurtByTarget { call_for_help: true });
            targets.add_task(2, VanillaAiGoal::NearestAttackablePlayer);
            targets.add_task(2, VanillaAiGoal::NearestAttackableVillager);
            targets.add_task(3, VanillaAiGoal::NearestAttackableMob { mob_type: 99 });
        }
        // EntitySkeleton.java:63-74, 240-249 (`setCombatTask`: Bow -> ArrowAttack, else AttackOnCollide 1.2)
        MOB_ID_SKELETON => {
            tasks.add_task(1, VanillaAiGoal::Swim);
            if !is_wither_skeleton {
                tasks.add_task(2, VanillaAiGoal::FleeSun { speed_mult: 1.0 });
            }
            tasks.add_task(
                3,
                VanillaAiGoal::AvoidEntity {
                    kind: AvoidKind::Wolf,
                    radius: 6.0,
                    far_speed: 1.0,
                    near_speed: 1.2,
                },
            );
            if is_wither_skeleton {
                tasks.add_task(4, VanillaAiGoal::AttackOnCollide { speed_mult: 1.2 });
            } else {
                tasks.add_task(
                    4,
                    VanillaAiGoal::ArrowAttack {
                        speed_mult: 1.0,
                        max_range: 15.0,
                    },
                );
                tasks.add_task(4, VanillaAiGoal::AttackOnCollide { speed_mult: 1.2 });
            }
            tasks.add_task(5, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(6, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(6, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::HurtByTarget { call_for_help: false });
            targets.add_task(2, VanillaAiGoal::NearestAttackablePlayer);
            targets.add_task(3, VanillaAiGoal::NearestAttackableMob { mob_type: 99 });
        }
        // EntityCreeper.java:46-56
        MOB_ID_CREEPER => {
            tasks.add_task(1, VanillaAiGoal::Swim);
            tasks.add_task(2, VanillaAiGoal::CreeperSwell);
            tasks.add_task(
                3,
                VanillaAiGoal::AvoidEntity {
                    kind: AvoidKind::Ocelot,
                    radius: 6.0,
                    far_speed: 1.0,
                    near_speed: 1.2,
                },
            );
            tasks.add_task(4, VanillaAiGoal::AttackOnCollide { speed_mult: 1.0 });
            tasks.add_task(5, VanillaAiGoal::Wander { speed_mult: 0.8, chance: 120 });
            tasks.add_task(6, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(6, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::NearestAttackablePlayer);
            targets.add_task(2, VanillaAiGoal::HurtByTarget { call_for_help: false });
        }
        // EntitySpider.java:44-53 & EntityCaveSpider
        MOB_ID_SPIDER | 59 => {
            tasks.add_task(1, VanillaAiGoal::Swim);
            tasks.add_task(3, VanillaAiGoal::LeapAtTarget { leap_y: 0.4 });
            tasks.add_task(4, VanillaAiGoal::AttackOnCollide { speed_mult: 1.0 });
            tasks.add_task(5, VanillaAiGoal::Wander { speed_mult: 0.8, chance: 120 });
            tasks.add_task(6, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(6, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::HurtByTarget { call_for_help: false });
            targets.add_task(2, VanillaAiGoal::NearestAttackablePlayer);
            targets.add_task(3, VanillaAiGoal::NearestAttackableMob { mob_type: 99 });
        }
        // EntityEnderman.java:53-65
        MOB_ID_ENDERMAN => {
            tasks.add_task(0, VanillaAiGoal::Swim);
            tasks.add_task(2, VanillaAiGoal::AttackOnCollide { speed_mult: 1.0 });
            tasks.add_task(7, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(8, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(8, VanillaAiGoal::LookIdle);
            tasks.add_task(10, VanillaAiGoal::EndermanBlockCarry);

            targets.add_task(1, VanillaAiGoal::HurtByTarget { call_for_help: false });
            targets.add_task(2, VanillaAiGoal::NearestAttackablePlayer);
            targets.add_task(3, VanillaAiGoal::NearestAttackableMob { mob_type: 67 });
        }
        // EntityPigZombie (57) (`EntityPigZombie.java:25, 52-75`: speed_mult 1.0 + `+0.05` attribute boost when adult & angry)
        57 => {
            tasks.add_task(0, VanillaAiGoal::Swim);
            tasks.add_task(2, VanillaAiGoal::AttackOnCollide { speed_mult: 1.0 });
            tasks.add_task(7, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(8, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(8, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::HurtByTarget { call_for_help: true });
            targets.add_task(2, VanillaAiGoal::NearestAttackablePlayer);
        }
        // EntitySlime (55) / EntityMagmaCube (62) (`EntitySlime.java:59-61`: Player + Iron Golem!)
        55 | 62 => {
            tasks.add_task(1, VanillaAiGoal::SlimeHop);
            targets.add_task(1, VanillaAiGoal::NearestAttackablePlayer);
            targets.add_task(3, VanillaAiGoal::NearestAttackableMob { mob_type: 99 });
        }
        // EntityGhast (56)
        56 => {
            tasks.add_task(
                2,
                VanillaAiGoal::ArrowAttack {
                    speed_mult: 1.0,
                    max_range: 64.0,
                },
            );
            tasks.add_task(5, VanillaAiGoal::Wander { speed_mult: 0.7, chance: 100 });
            targets.add_task(1, VanillaAiGoal::NearestAttackablePlayer);
        }
        // EntityBlaze (61)
        61 => {
            tasks.add_task(
                4,
                VanillaAiGoal::ArrowAttack {
                    speed_mult: 1.0,
                    max_range: 48.0,
                },
            );
            tasks.add_task(7, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(8, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(8, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::HurtByTarget { call_for_help: true });
            targets.add_task(2, VanillaAiGoal::NearestAttackablePlayer);
        }
        // EntityWither (64)
        64 => {
            tasks.add_task(
                2,
                VanillaAiGoal::ArrowAttack {
                    speed_mult: 1.0,
                    max_range: 20.0,
                },
            );
            tasks.add_task(5, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(6, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(7, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::HurtByTarget { call_for_help: false });
            // The center head polls EntityLiving, which excludes players.
            // Retaliation and the side heads can still pick player targets.
            targets.add_task(2, VanillaAiGoal::NearestAttackableNonUndead);
        }
        // EntityWitch (66)
        66 => {
            tasks.add_task(1, VanillaAiGoal::Swim);
            tasks.add_task(
                2,
                VanillaAiGoal::ArrowAttack {
                    speed_mult: 1.0,
                    max_range: 10.0,
                },
            );
            tasks.add_task(3, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(4, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(4, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::HurtByTarget { call_for_help: false });
            targets.add_task(2, VanillaAiGoal::NearestAttackablePlayer);
            targets.add_task(3, VanillaAiGoal::NearestAttackableMob { mob_type: 99 });
        }
        // EntityGuardian (68)
        68 => {
            tasks.add_task(
                4,
                VanillaAiGoal::ArrowAttack {
                    speed_mult: 1.0,
                    max_range: 14.0,
                },
            );
            tasks.add_task(7, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 80 });
            tasks.add_task(8, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(9, VanillaAiGoal::LookIdle);

            // GuardianTargetSelector ranks players and squid together.
            targets.add_task(1, VanillaAiGoal::NearestAttackablePlayer);
        }
        // EntitySilverfish (60) (`EntitySilverfish.java:31-36`: Swim, AISummonSilverfish, AttackOnCollide, AIHideInStone)
        60 => {
            tasks.add_task(1, VanillaAiGoal::Swim);
            tasks.add_task(3, VanillaAiGoal::SilverfishSummon);
            tasks.add_task(4, VanillaAiGoal::AttackOnCollide { speed_mult: 1.0 });
            tasks.add_task(5, VanillaAiGoal::SilverfishHideInStone);

            targets.add_task(1, VanillaAiGoal::HurtByTarget { call_for_help: true });
            targets.add_task(2, VanillaAiGoal::NearestAttackablePlayer);
        }
        // EntityEndermite (67)
        67 => {
            tasks.add_task(1, VanillaAiGoal::Swim);
            tasks.add_task(2, VanillaAiGoal::AttackOnCollide { speed_mult: 1.0 });
            tasks.add_task(3, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(7, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(8, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::HurtByTarget { call_for_help: true });
            targets.add_task(2, VanillaAiGoal::NearestAttackablePlayer);
        }
        // EntityBat (65)
        65 => {
            tasks.add_task(1, VanillaAiGoal::BatRoost);
        }
        // EntityVillager.java:81-97
        MOB_ID_VILLAGER => {
            tasks.add_task(0, VanillaAiGoal::Swim);
            tasks.add_task(
                1,
                VanillaAiGoal::AvoidEntity {
                    kind: AvoidKind::Zombie,
                    radius: 8.0,
                    far_speed: 0.6,
                    near_speed: 0.8,
                },
            );
            tasks.add_task(1, VanillaAiGoal::TradePlayer);
            tasks.add_task(2, VanillaAiGoal::MoveIndoors);
            tasks.add_task(6, VanillaAiGoal::HarvestFarmland { speed_mult: 0.6 });
            tasks.add_task(9, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(9, VanillaAiGoal::Wander { speed_mult: 0.6, chance: 120 });
            tasks.add_task(10, VanillaAiGoal::LookIdle);
        }
        // EntityWolf.java:53-70
        95 => {
            tasks.add_task(1, VanillaAiGoal::Swim);
            tasks.add_task(2, VanillaAiGoal::Sit);
            tasks.add_task(3, VanillaAiGoal::LeapAtTarget { leap_y: 0.4 });
            tasks.add_task(4, VanillaAiGoal::AttackOnCollide { speed_mult: 1.0 });
            tasks.add_task(
                5,
                VanillaAiGoal::FollowOwner {
                    speed_mult: 1.0,
                    min_dist: 10.0,
                    max_dist: 2.0,
                },
            );
            tasks.add_task(6, VanillaAiGoal::Mate { speed_mult: 1.0 });
            tasks.add_task(7, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(8, VanillaAiGoal::Beg { min_dist: 8.0 });
            tasks.add_task(9, VanillaAiGoal::WatchClosest { max_dist: 8.0 });
            tasks.add_task(9, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::OwnerHurtByTarget);
            targets.add_task(2, VanillaAiGoal::OwnerHurtTarget);
            targets.add_task(3, VanillaAiGoal::HurtByTarget { call_for_help: true });
            targets.add_task(4, VanillaAiGoal::NearestAttackablePrey);
            targets.add_task(5, VanillaAiGoal::NearestAttackableHostile { exclude_creeper: true });
        }
        // EntityOcelot.java:40-56
        98 => {
            tasks.add_task(1, VanillaAiGoal::Swim);
            tasks.add_task(2, VanillaAiGoal::Sit);
            tasks.add_task(
                3,
                VanillaAiGoal::Tempt {
                    speed_mult: 0.6,
                    scared_by_movement: true,
                },
            );
            tasks.add_task(
                4,
                VanillaAiGoal::AvoidEntity {
                    kind: AvoidKind::PlayerScare,
                    radius: 16.0,
                    far_speed: 0.8,
                    near_speed: 1.33,
                },
            );
            tasks.add_task(
                5,
                VanillaAiGoal::FollowOwner {
                    speed_mult: 1.0,
                    min_dist: 10.0,
                    max_dist: 5.0,
                },
            );
            tasks.add_task(6, VanillaAiGoal::OcelotSit { speed_mult: 0.8 });
            tasks.add_task(7, VanillaAiGoal::LeapAtTarget { leap_y: 0.3 });
            tasks.add_task(8, VanillaAiGoal::AttackOnCollide { speed_mult: 1.0 });
            tasks.add_task(9, VanillaAiGoal::Mate { speed_mult: 0.8 });
            tasks.add_task(10, VanillaAiGoal::Wander { speed_mult: 0.8, chance: 120 });
            tasks.add_task(11, VanillaAiGoal::WatchClosest { max_dist: 10.0 });

            targets.add_task(1, VanillaAiGoal::NearestAttackablePrey);
        }
        // EntityIronGolem.java:43-58 (`DefendVillage`, `HurtByTarget`, `NearestAttackableHostile`)
        99 => {
            tasks.add_task(1, VanillaAiGoal::AttackOnCollide { speed_mult: 1.0 });
            tasks.add_task(6, VanillaAiGoal::Wander { speed_mult: 0.6, chance: 120 });
            tasks.add_task(7, VanillaAiGoal::WatchClosest { max_dist: 6.0 });
            tasks.add_task(8, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::DefendVillage);
            targets.add_task(2, VanillaAiGoal::HurtByTarget { call_for_help: false });
            targets.add_task(3, VanillaAiGoal::NearestAttackableHostile { exclude_creeper: true });
        }
        // EntitySnowman.java:32-39
        97 => {
            tasks.add_task(
                1,
                VanillaAiGoal::ArrowAttack {
                    speed_mult: 1.25,
                    max_range: 10.0,
                },
            );
            tasks.add_task(2, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(3, VanillaAiGoal::WatchClosest { max_dist: 6.0 });
            tasks.add_task(4, VanillaAiGoal::LookIdle);

            targets.add_task(1, VanillaAiGoal::NearestAttackableHostile { exclude_creeper: false });
        }
        // EntitySheep.java:46-57
        MOB_ID_SHEEP => {
            tasks.add_task(0, VanillaAiGoal::Swim);
            tasks.add_task(1, VanillaAiGoal::Panic { speed_mult: 1.25 });
            tasks.add_task(2, VanillaAiGoal::Mate { speed_mult: 1.0 });
            tasks.add_task(
                3,
                VanillaAiGoal::Tempt {
                    speed_mult: 1.1,
                    scared_by_movement: false,
                },
            );
            tasks.add_task(4, VanillaAiGoal::FollowParent { speed_mult: 1.1 });
            tasks.add_task(5, VanillaAiGoal::EatGrass);
            tasks.add_task(6, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(7, VanillaAiGoal::WatchClosest { max_dist: 6.0 });
            tasks.add_task(8, VanillaAiGoal::LookIdle);
        }
        // EntityRabbit.java:59-70, 318-331:
        // Normal rabbits avoid ONLY Wolves in 1.8.9; Killer Bunny (`rabbit_type == 99`) suppresses Avoid/Panic/RaidGarden
        // and enables `AttackOnCollide(1.4)` + `HurtByTarget` + `NearestAttackablePlayer` + `NearestAttackableMob(Wolf 95)`.
        101 => {
            tasks.add_task(1, VanillaAiGoal::Swim);
            tasks.add_task(1, VanillaAiGoal::Panic { speed_mult: 1.33 });
            tasks.add_task(
                2,
                VanillaAiGoal::Tempt {
                    speed_mult: 1.0,
                    scared_by_movement: false,
                },
            );
            tasks.add_task(3, VanillaAiGoal::Mate { speed_mult: 0.8 });
            tasks.add_task(4, VanillaAiGoal::AttackOnCollide { speed_mult: 1.4 });
            tasks.add_task(
                4,
                VanillaAiGoal::AvoidEntity {
                    kind: AvoidKind::Wolf,
                    radius: 16.0,
                    far_speed: 1.33,
                    near_speed: 1.33,
                },
            );
            tasks.add_task(5, VanillaAiGoal::RaidGarden { speed_mult: 0.7 });
            tasks.add_task(5, VanillaAiGoal::Wander { speed_mult: 0.6, chance: 120 });
            tasks.add_task(6, VanillaAiGoal::FollowParent { speed_mult: 1.0 });
            tasks.add_task(11, VanillaAiGoal::WatchClosest { max_dist: 10.0 });

            targets.add_task(1, VanillaAiGoal::HurtByTarget { call_for_help: false });
            targets.add_task(2, VanillaAiGoal::NearestAttackablePlayer);
            targets.add_task(2, VanillaAiGoal::NearestAttackableMob { mob_type: 95 });
        }
        // EntityHorse.java:105-115
        100 => {
            tasks.add_task(0, VanillaAiGoal::Swim);
            tasks.add_task(1, VanillaAiGoal::Panic { speed_mult: 1.2 });
            tasks.add_task(2, VanillaAiGoal::Mate { speed_mult: 1.0 });
            tasks.add_task(4, VanillaAiGoal::FollowParent { speed_mult: 1.0 });
            tasks.add_task(6, VanillaAiGoal::Wander { speed_mult: 0.7, chance: 120 });
            tasks.add_task(7, VanillaAiGoal::WatchClosest { max_dist: 6.0 });
            tasks.add_task(8, VanillaAiGoal::LookIdle);
        }
        // EntityPig (`EntityPig.java:36-45`): Panic 1.25, Tempt 1.2, FollowParent 1.1
        // EntityCow / EntityMooshroom (`EntityCow.java:32-40`): Panic 2.0, Tempt 1.25, FollowParent 1.25
        // EntityChicken (`EntityChicken.java:37-45`): Panic 1.4, Tempt 1.0, FollowParent 1.1
        _ => {
            let (panic_spd, tempt_spd, follow_spd) = match mob_type {
                MOB_ID_COW | 96 => (2.0, 1.25, 1.25),
                MOB_ID_CHICKEN => (1.4, 1.0, 1.1),
                MOB_ID_PIG => (1.25, 1.2, 1.1),
                _ => (1.25, 1.2, 1.1),
            };
            tasks.add_task(0, VanillaAiGoal::Swim);
            tasks.add_task(1, VanillaAiGoal::Panic { speed_mult: panic_spd });
            tasks.add_task(2, VanillaAiGoal::Mate { speed_mult: 1.0 });
            tasks.add_task(
                3,
                VanillaAiGoal::Tempt {
                    speed_mult: tempt_spd,
                    scared_by_movement: false,
                },
            );
            tasks.add_task(4, VanillaAiGoal::FollowParent { speed_mult: follow_spd });
            tasks.add_task(5, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 });
            tasks.add_task(6, VanillaAiGoal::WatchClosest { max_dist: 6.0 });
            tasks.add_task(7, VanillaAiGoal::LookIdle);
        }
    }

    (tasks, targets)
}
