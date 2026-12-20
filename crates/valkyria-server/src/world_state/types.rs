use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use valkyria_core::{BlockPos, ChunkPos};
use valkyria_entities::entity::{
    hanging_center_pos, hanging_half_extents, painting_motive_pixels,
};
use valkyria_nbt::commands_and_loot::{JavaRandom, MobKind};
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};
use valkyria_region::anvil_writer::PlayerSaveData;
use valkyria_world::worldgen::{EndGenerator, NetherGenerator};

use crate::*;

// ============================================================================
// Server World & Player Simulation State
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WeatherKind {
    Clear,
    Rain,
    Thunder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProjectileKind {
    Arrow,
    Snowball,
    Egg,
    EnderPearl,
    SplashPotion,
    ExpBottle,
    EyeOfEnder,
    Fireball,
    WitherSkull,
    Firework,
}

pub(crate) struct ActiveFallingBlock {
    pub(crate) entity_id: i32,
    pub(crate) dimension: i32,
    pub(crate) block_id: u16,
    pub(crate) meta: u8,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) vx: f64,
    pub(crate) vy: f64,
    pub(crate) vz: f64,
    /// True downward accumulated fall distance (`Entity.fallDistance`, reset in water/cobweb).
    pub(crate) fall_distance: f32,
    pub(crate) fall_time: u16,
}

pub(crate) struct ActiveProjectile {
    pub(crate) entity_id: i32,
    pub(crate) kind: ProjectileKind,
    pub(crate) owner_conn_id: u64,
    pub(crate) dimension: i32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) vx: f64,
    pub(crate) vy: f64,
    pub(crate) vz: f64,
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) gravity: f64,
    pub(crate) drag: f64,
    pub(crate) age_ticks: u16,
    pub(crate) potion_damage: i16,
    pub(crate) bow_power: u8,
    pub(crate) bow_punch: u8,
    pub(crate) bow_flame: bool,
    /// `EntityEnderEye.targetX/Y/Z` computed by `moveTowards(BlockPos)`.
    pub(crate) eye_target_x: f64,
    pub(crate) eye_target_y: f64,
    pub(crate) eye_target_z: f64,
    /// `EntityEnderEye.shatterOrDrop`: `true` = drop Eye item `381` (80%), `false` = shatter with `S28(2003)` (20%).
    pub(crate) eye_drop_on_despawn: bool,
    /// Vanilla `EntityArrow.inGround` stuck state.
    pub(crate) in_ground: bool,
    /// Block position an arrow is stuck inside (`xTile/yTile/zTile`).
    pub(crate) stuck_block: Option<BlockPos>,
    /// Whether a player can pick up this stuck arrow (`EntityArrow.canBePickedUp == 1`).
    pub(crate) can_pickup: bool,
    /// Ticks spent stuck in a block (`EntityArrow.ticksInGround`, despawns at 1200).
    pub(crate) ticks_in_ground: u16,
}

pub(crate) struct DroppedItem {
    pub(crate) health: u8,
    pub(crate) entity_id: i32,
    pub(crate) dimension: i32,
    pub(crate) stack: ItemStack,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) vx: f64,
    pub(crate) vy: f64,
    pub(crate) vz: f64,
    pub(crate) pickup_delay: u16,
    pub(crate) age_ticks: u16,
}

pub(crate) struct ScheduledBlockUpdate {
    pub(crate) due_tick: i64,
    pub(crate) priority: i8,
    pub(crate) dimension: i32,
    pub(crate) pos: BlockPos,
    pub(crate) expected_block_id: u16,
    pub(crate) new_state: u16,
    pub(crate) click_sound: bool,
}

/// Server-side `TileEntityPiston` (Block `36`, `BlockPistonMoving`) state tracking 2-tick
/// sliding progress (`0.0 -> 0.5 -> 1.0`, finalizing to `stored_state` when `last_progress >= 1.0`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ServerMovingPiston {
    pub(crate) dimension: i32,
    pub(crate) pos: BlockPos,
    pub(crate) stored_state: u16,
    pub(crate) facing: u8,
    pub(crate) extending: bool,
    pub(crate) is_head: bool,
    pub(crate) progress: f32,
    pub(crate) last_progress: f32,
}

#[derive(Debug, Clone)]
pub(crate) struct GameRules {
    pub(crate) keep_inventory: bool,
    pub(crate) do_daylight_cycle: bool,
    pub(crate) do_mob_spawning: bool,
    pub(crate) do_fire_tick: bool,
    pub(crate) mob_griefing: bool,
    pub(crate) natural_regeneration: bool,
    pub(crate) do_mob_loot: bool,
    pub(crate) do_tile_drops: bool,
    pub(crate) do_entity_drops: bool,
    pub(crate) command_block_output: bool,
    pub(crate) log_admin_commands: bool,
    pub(crate) show_death_messages: bool,
    pub(crate) random_tick_speed: u32,
    pub(crate) send_command_feedback: bool,
    pub(crate) reduced_debug_info: bool,
    pub(crate) custom: HashMap<String, String>,
}

impl Default for GameRules {
    fn default() -> Self {
        Self {
            keep_inventory: false,
            do_daylight_cycle: true,
            do_mob_spawning: true,
            do_fire_tick: true,
            mob_griefing: true,
            natural_regeneration: true,
            do_mob_loot: true,
            do_tile_drops: true,
            do_entity_drops: true,
            command_block_output: true,
            log_admin_commands: true,
            show_death_messages: true,
            random_tick_speed: 3,
            send_command_feedback: true,
            reduced_debug_info: false,
            custom: HashMap::new(),
        }
    }
}

impl GameRules {
    pub(crate) fn get(&self, rule: &str) -> Option<String> {
        match rule {
            "keepInventory" => Some(self.keep_inventory.to_string()),
            "doDaylightCycle" => Some(self.do_daylight_cycle.to_string()),
            "doMobSpawning" => Some(self.do_mob_spawning.to_string()),
            "doFireTick" => Some(self.do_fire_tick.to_string()),
            "mobGriefing" => Some(self.mob_griefing.to_string()),
            "naturalRegeneration" => Some(self.natural_regeneration.to_string()),
            "doMobLoot" => Some(self.do_mob_loot.to_string()),
            "doTileDrops" => Some(self.do_tile_drops.to_string()),
            "doEntityDrops" => Some(self.do_entity_drops.to_string()),
            "commandBlockOutput" => Some(self.command_block_output.to_string()),
            "logAdminCommands" => Some(self.log_admin_commands.to_string()),
            "showDeathMessages" => Some(self.show_death_messages.to_string()),
            "randomTickSpeed" => Some(self.random_tick_speed.to_string()),
            "sendCommandFeedback" => Some(self.send_command_feedback.to_string()),
            "reducedDebugInfo" => Some(self.reduced_debug_info.to_string()),
            other => self.custom.get(other).cloned(),
        }
    }

    /// Vanilla 1.8.9 `GameRules.ValueType.BOOLEAN_VALUE` rules (`GameRules.java:14-29`).
    pub(crate) fn is_builtin_bool_rule(rule: &str) -> bool {
        matches!(
            rule,
            "keepInventory"
                | "doDaylightCycle"
                | "doMobSpawning"
                | "doFireTick"
                | "mobGriefing"
                | "naturalRegeneration"
                | "doMobLoot"
                | "doTileDrops"
                | "doEntityDrops"
                | "commandBlockOutput"
                | "logAdminCommands"
                | "showDeathMessages"
                | "sendCommandFeedback"
                | "reducedDebugInfo"
        )
    }

    /// Vanilla 1.8.9 `CommandGameRule.java:46-55`: built-in boolean rules reject values other than
    /// `"true"` / `"false"`, and `randomTickSpeed` requires a non-negative integer.
    pub(crate) fn is_valid_command_value(rule: &str, value: &str) -> Result<(), String> {
        if Self::is_builtin_bool_rule(rule) {
            if value == "true" || value == "false" {
                Ok(())
            } else {
                Err(format!("'{value}' is not true or false"))
            }
        } else if rule == "randomTickSpeed" {
            if value.trim().parse::<u32>().is_ok() {
                Ok(())
            } else {
                Err(format!("'{value}' is not a valid non-negative integer"))
            }
        } else {
            Ok(())
        }
    }

    pub(crate) fn set(&mut self, rule: &str, value: &str) {
        let truthy = matches!(value.to_ascii_lowercase().as_str(), "true" | "1" | "yes");
        match rule {
            "keepInventory" => self.keep_inventory = truthy,
            "doDaylightCycle" => self.do_daylight_cycle = truthy,
            "doMobSpawning" => self.do_mob_spawning = truthy,
            "doFireTick" => self.do_fire_tick = truthy,
            "mobGriefing" => self.mob_griefing = truthy,
            "naturalRegeneration" => self.natural_regeneration = truthy,
            "doMobLoot" => self.do_mob_loot = truthy,
            "doTileDrops" => self.do_tile_drops = truthy,
            "doEntityDrops" => self.do_entity_drops = truthy,
            "commandBlockOutput" => self.command_block_output = truthy,
            "logAdminCommands" => self.log_admin_commands = truthy,
            "showDeathMessages" => self.show_death_messages = truthy,
            "randomTickSpeed" => {
                if let Ok(v) = value.trim().parse::<u32>() {
                    self.random_tick_speed = v;
                }
            }
            "sendCommandFeedback" => self.send_command_feedback = truthy,
            "reducedDebugInfo" => self.reduced_debug_info = truthy,
            other => {
                self.custom.insert(other.to_string(), value.to_string());
            }
        }
    }

    pub(crate) fn all_names(&self) -> Vec<String> {
        let mut names = vec![
            "commandBlockOutput".to_string(),
            "doDaylightCycle".to_string(),
            "doEntityDrops".to_string(),
            "doFireTick".to_string(),
            "doMobLoot".to_string(),
            "doMobSpawning".to_string(),
            "doTileDrops".to_string(),
            "keepInventory".to_string(),
            "logAdminCommands".to_string(),
            "mobGriefing".to_string(),
            "naturalRegeneration".to_string(),
            "randomTickSpeed".to_string(),
            "reducedDebugInfo".to_string(),
            "sendCommandFeedback".to_string(),
            "showDeathMessages".to_string(),
        ];
        for k in self.custom.keys() {
            names.push(k.clone());
        }
        names.sort();
        names
    }
}

pub(crate) struct XpOrb {
    pub(crate) entity_id: i32,
    pub(crate) dimension: i32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) vx: f64,
    pub(crate) vy: f64,
    pub(crate) vz: f64,
    pub(crate) value: i16,
    pub(crate) age_ticks: u16,
}

/// Exact vanilla 1.8.9 `EntityTrackerEntry` per-mob network synchronization state
/// (`EntityTrackerEntry.java:67-101`).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MobNetTracker {
    pub(crate) initialized: bool,
    pub(crate) enc_x: i32,
    pub(crate) enc_y: i32,
    pub(crate) enc_z: i32,
    pub(crate) enc_yaw: i8,
    pub(crate) enc_pitch: i8,
    pub(crate) enc_head_yaw: i8,
    pub(crate) last_vx: f64,
    pub(crate) last_vy: f64,
    pub(crate) last_vz: f64,
    pub(crate) last_on_ground: bool,
    pub(crate) ticks_since_teleport: u16,
}

impl MobNetTracker {
    pub(crate) fn from_mob(mob: &ServerMob) -> Self {
        Self {
            initialized: true,
            enc_x: encode_fixed_pos(mob.x),
            enc_y: encode_fixed_pos(mob.y),
            enc_z: encode_fixed_pos(mob.z),
            enc_yaw: encode_angle_byte(mob.yaw),
            enc_pitch: encode_angle_byte(mob.pitch),
            enc_head_yaw: encode_angle_byte(mob.head_yaw),
            last_vx: mob.vx,
            last_vy: mob.vy,
            last_vz: mob.vz,
            last_on_ground: mob.on_ground,
            ticks_since_teleport: 0,
        }
    }

    pub(crate) fn record_teleport(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    ) {
        self.initialized = true;
        self.enc_x = encode_fixed_pos(x);
        self.enc_y = encode_fixed_pos(y);
        self.enc_z = encode_fixed_pos(z);
        self.enc_yaw = encode_angle_byte(yaw);
        self.enc_pitch = encode_angle_byte(pitch);
        self.last_on_ground = on_ground;
        self.ticks_since_teleport = 0;
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ServerMob {
    pub(crate) entity_id: i32,
    pub(crate) mob_type: u8,
    pub(crate) kind: MobKind,
    pub(crate) dimension: i32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) vx: f64,
    pub(crate) vy: f64,
    pub(crate) vz: f64,
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) head_yaw: f32,
    pub(crate) on_ground: bool,
    pub(crate) hp: f32,
    pub(crate) hurt_ticks: u8,
    pub(crate) fire_ticks: i16,
    pub(crate) attack_cooldown: u8,
    pub(crate) ai_timer: u16,
    pub(crate) wander_dir: (f64, f64),
    pub(crate) panic_ticks: u16,
    pub(crate) creeper_fuse: u8,
    pub(crate) sheep_color: u8,
    pub(crate) sheared: bool,
    pub(crate) is_baby: bool,
    pub(crate) growth_ticks: i32,
    pub(crate) in_love_ticks: u16,
    pub(crate) breed_cooldown: u16,
    pub(crate) tamed: bool,
    pub(crate) sitting: bool,
    pub(crate) owner_conn_id: Option<u64>,
    pub(crate) owner_uuid: Option<String>,
    pub(crate) collar_color: u8,
    pub(crate) custom_name: Option<String>,
    pub(crate) custom_name_visible: bool,
    pub(crate) persistent: bool,
    pub(crate) saddled: bool,
    pub(crate) rider_conn_id: Option<u64>,
    pub(crate) boost_ticks: u16,
    pub(crate) leashed_to_player: Option<u64>,
    pub(crate) leashed_to_fence: Option<(BlockPos, i32)>,
    pub(crate) path: Vec<BlockPos>,
    pub(crate) path_recalc_ticks: u8,
    pub(crate) last_attacker: Option<u64>,
    pub(crate) recently_hit_ticks: u16,
    pub(crate) age_ticks: u32,
    /// Flight history and multipart hitboxes are allocated only for EntityDragon.
    pub(crate) dragon: Option<Box<DragonState>>,
    pub(crate) dragon_death_ticks: u16,
    /// Vanilla `EntityWaterMob` / Squid breath air counter (`300` in water, suffocates at `<= 0`).
    pub(crate) air_ticks: i16,
    /// Vanilla `EntityEnderman` screaming state (DataWatcher index 18) and stared-at target player.
    pub(crate) enderman_screaming: bool,
    pub(crate) enderman_target: Option<u64>,
    /// Vanilla `EntityOcelot` tame cat skin (`0` wild, `1..=3` Tuxedo/Tabby/Siamese, DataWatcher index 18).
    pub(crate) cat_type: u8,
    /// Vanilla `EntityRabbit` skin (`0..=5` standard, `99` Killer Bunny, DataWatcher index 18).
    pub(crate) rabbit_type: u8,
    /// Tracks whether `S1C` index 0 `0x01` on-fire flag is currently synced to clients.
    pub(crate) burning_synced: bool,
    /// Exact vanilla 1.8.9 `EntityTrackerEntry` delta/velocity/teleport network sync state.
    pub(crate) net_tracker: MobNetTracker,
}

#[derive(Debug, Clone)]
pub(crate) struct EnderCrystal {
    pub(crate) entity_id: i32,
    pub(crate) dimension: i32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct ServerArmorStand {
    pub(crate) entity_id: i32,
    pub(crate) dimension: i32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) yaw: f32,
    /// Vanilla 1.8.9 `Equipment` 5 slots: `0`=hand, `1`=boots, `2`=leggings, `3`=chestplate, `4`=helmet.
    pub(crate) equipment: [Option<ItemStack>; 5],
    pub(crate) head_pose: [f32; 3],
    pub(crate) body_pose: [f32; 3],
    pub(crate) left_arm_pose: [f32; 3],
    pub(crate) right_arm_pose: [f32; 3],
    pub(crate) left_leg_pose: [f32; 3],
    pub(crate) right_leg_pose: [f32; 3],
    pub(crate) small: bool,
    pub(crate) show_arms: bool,
    pub(crate) no_base_plate: bool,
    pub(crate) marker: bool,
    pub(crate) invisible: bool,
    pub(crate) no_gravity: bool,
    pub(crate) disabled_slots: i32,
    /// World age of the last accepted survival punch. Not saved in 1.8.9.
    pub(crate) last_punch_tick: i64,
}

impl ServerArmorStand {
    /// Vanilla 1.8.9 default `EntityArmorStand` (`EntityArmorStand.java:46-51`).
    pub(crate) fn new(entity_id: i32, dimension: i32, x: f64, y: f64, z: f64, yaw: f32) -> Self {
        Self {
            entity_id,
            dimension,
            x,
            y,
            z,
            yaw,
            equipment: [None, None, None, None, None],
            head_pose: [0.0, 0.0, 0.0],
            body_pose: [0.0, 0.0, 0.0],
            left_arm_pose: [-10.0, 0.0, -10.0],
            right_arm_pose: [-15.0, 0.0, 10.0],
            left_leg_pose: [-1.0, 0.0, -1.0],
            right_leg_pose: [1.0, 0.0, 1.0],
            small: false,
            show_arms: false,
            no_base_plate: false,
            marker: false,
            invisible: false,
            no_gravity: false,
            disabled_slots: 0,
            last_punch_tick: 0,
        }
    }
}

/// All 26 vanilla 1.8.9 `EntityPainting.EnumArt` motive titles in exact declaration order (`EntityPainting.java:95-120`).
pub(crate) const VANILLA_PAINTING_MOTIVES: [&str; 26] = [
    "Kebab",
    "Aztec",
    "Alban",
    "Aztec2",
    "Bomb",
    "Plant",
    "Wasteland",
    "Pool",
    "Courbet",
    "Sea",
    "Sunset",
    "Creebet",
    "Wanderer",
    "Graham",
    "Match",
    "Bust",
    "Stage",
    "Void",
    "SkullAndRoses",
    "Wither",
    "Fighters",
    "Pointer",
    "Pigscene",
    "BurningSkull",
    "Skeleton",
    "DonkeyKong",
];

#[derive(Debug, Clone)]
pub(crate) struct ServerItemFrame {
    pub(crate) entity_id: i32,
    pub(crate) dimension: i32,
    pub(crate) hanging_pos: BlockPos,
    /// Horizontal facing (`0=South/+Z, 1=West/-X, 2=North/-Z, 3=East/+X`).
    pub(crate) facing: u8,
    pub(crate) item: Option<ItemStack>,
    /// Display rotation `0..=7`.
    pub(crate) rotation: u8,
    pub(crate) item_drop_chance: f32,
    /// Periodic 100-tick surface validation counter (`EntityHanging.tickCounter1`).
    pub(crate) check_ticks: u8,
}

impl ServerItemFrame {
    /// Vanilla 1.8.9 `EntityItemFrame.func_174866_q()`: `0` if empty, `(rotation % 8) + 1` (`1..=8`) if occupied.
    #[inline]
    pub(crate) fn comparator_output(&self) -> u8 {
        if self.item.is_some() {
            (self.rotation % 8) + 1
        } else {
            0
        }
    }

    #[inline]
    pub(crate) fn center_pos(&self) -> [f64; 3] {
        hanging_center_pos(
            self.hanging_pos.x,
            self.hanging_pos.y,
            self.hanging_pos.z,
            12,
            12,
            self.facing & 3,
        )
    }

    #[inline]
    pub(crate) fn aabb(&self) -> ([f64; 3], [f64; 3]) {
        let c = self.center_pos();
        let (hx, hy, hz) = hanging_half_extents(12, 12, self.facing & 3);
        (
            [c[0] - hx, c[1] - hy, c[2] - hz],
            [c[0] + hx, c[1] + hy, c[2] + hz],
        )
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ServerPainting {
    pub(crate) entity_id: i32,
    pub(crate) dimension: i32,
    pub(crate) hanging_pos: BlockPos,
    /// Horizontal facing (`0=South/+Z, 1=West/-X, 2=North/-Z, 3=East/+X`).
    pub(crate) facing: u8,
    pub(crate) motive: String,
    /// Periodic 100-tick surface validation counter (`EntityHanging.tickCounter1`).
    pub(crate) check_ticks: u8,
}

impl ServerPainting {
    #[inline]
    pub(crate) fn center_pos(&self) -> [f64; 3] {
        let (w_px, h_px) = painting_motive_pixels(&self.motive);
        hanging_center_pos(
            self.hanging_pos.x,
            self.hanging_pos.y,
            self.hanging_pos.z,
            w_px,
            h_px,
            self.facing & 3,
        )
    }

    #[inline]
    pub(crate) fn aabb(&self) -> ([f64; 3], [f64; 3]) {
        let (w_px, h_px) = painting_motive_pixels(&self.motive);
        let c = self.center_pos();
        let (hx, hy, hz) = hanging_half_extents(w_px, h_px, self.facing & 3);
        (
            [c[0] - hx, c[1] - hy, c[2] - hz],
            [c[0] + hx, c[1] + hy, c[2] + hz],
        )
    }
}

/// Vanilla 1.8.9 map icon (`net.minecraft.util.Vec4b` in `MapData.mapDecorations`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MapDecoration {
    /// Icon type (`0` = white player cursor, `1` = green item frame pin, `6` = off-map dot).
    pub(crate) icon_type: u8,
    pub(crate) x: i8,
    pub(crate) z: i8,
    /// Direction nibble (`0..=15`).
    pub(crate) rotation: u8,
}

impl MapDecoration {
    #[inline]
    pub(crate) fn wire_tuple(&self) -> (u8, i8, i8) {
        (
            ((self.icon_type & 0x0F) << 4) | (self.rotation & 0x0F),
            self.x,
            self.z,
        )
    }
}

/// Per-viewer dirty-rect and scan-phase state (`MapData.MapInfo`, `MapData.java:201-249`).
#[derive(Debug, Clone)]
pub(crate) struct MapViewerInfo {
    pub(crate) is_dirty: bool,
    pub(crate) min_x: u8,
    pub(crate) min_y: u8,
    pub(crate) max_x: u8,
    pub(crate) max_y: u8,
    pub(crate) icon_tick: u32,
    pub(crate) scan_step: u32,
}

impl Default for MapViewerInfo {
    fn default() -> Self {
        Self {
            is_dirty: true,
            min_x: 0,
            min_y: 0,
            max_x: 127,
            max_y: 127,
            icon_tick: 0,
            scan_step: 0,
        }
    }
}

impl MapViewerInfo {
    #[inline]
    pub(crate) fn mark_pixel_dirty(&mut self, x: u8, y: u8) {
        if self.is_dirty {
            self.min_x = self.min_x.min(x);
            self.min_y = self.min_y.min(y);
            self.max_x = self.max_x.max(x);
            self.max_y = self.max_y.max(y);
        } else {
            self.is_dirty = true;
            self.min_x = x;
            self.min_y = y;
            self.max_x = x;
            self.max_y = y;
        }
    }
}

/// Persistent vanilla 1.8.9 map state (`net.minecraft.world.storage.MapData`).
#[derive(Debug, Clone)]
pub(crate) struct ServerMapData {
    pub(crate) x_center: i32,
    pub(crate) z_center: i32,
    pub(crate) dimension: i8,
    pub(crate) scale: u8,
    /// 128×128 row-major `MapColor` bytes (`x + z * 128`).
    pub(crate) colors: Vec<u8>,
    /// Ordered decorations keyed by player name, `"frame-<eid>"`, or custom NBT ID.
    pub(crate) decorations: Vec<(String, MapDecoration)>,
    /// Active viewer dirty rects (`conn_id -> MapViewerInfo`).
    pub(crate) viewers: HashMap<u64, MapViewerInfo>,
}

impl ServerMapData {
    /// Exact vanilla 1.8.9 `MapData.calculateMapCenter(x, z, scale)` (`MapData.java:34-40`).
    #[inline]
    pub(crate) fn calculate_map_center(x: f64, z: f64, scale: u8) -> (i32, i32) {
        let s = scale.min(4);
        let step = 128i32 * (1i32 << s);
        let gx = ((x + 64.0) / f64::from(step)).floor() as i32;
        let gz = ((z + 64.0) / f64::from(step)).floor() as i32;
        (gx * step + step / 2 - 64, gz * step + step / 2 - 64)
    }

    pub(crate) fn new_centered(x: f64, z: f64, dimension: i8, scale: u8) -> Self {
        let s = scale.min(4);
        let (x_center, z_center) = Self::calculate_map_center(x, z, s);
        Self {
            x_center,
            z_center,
            dimension,
            scale: s,
            colors: vec![0u8; 16_384],
            decorations: Vec::new(),
            viewers: HashMap::new(),
        }
    }

    pub(crate) fn upsert_decoration(&mut self, key: &str, dec: MapDecoration) {
        if let Some((_, existing)) = self.decorations.iter_mut().find(|(k, _)| k == key) {
            *existing = dec;
        } else {
            self.decorations.push((key.to_string(), dec));
        }
    }

    pub(crate) fn remove_decoration(&mut self, key: &str) -> bool {
        if let Some(idx) = self.decorations.iter().position(|(k, _)| k == key) {
            self.decorations.remove(idx);
            true
        } else {
            false
        }
    }

    /// Exact vanilla 1.8.9 `MapData.updateDecorations()` (`MapData.java:134-175`).
    pub(crate) fn update_decoration(
        &mut self,
        mut icon_type: u8,
        world_time: i64,
        key: &str,
        wx: f64,
        wz: f64,
        mut yaw: f64,
    ) {
        let step = 1i32 << self.scale.min(4);
        let fx = (wx - f64::from(self.x_center)) as f32 / (step as f32);
        let fz = (wz - f64::from(self.z_center)) as f32 / (step as f32);
        let mut ix = ((f64::from(fx) * 2.0 + 0.5) as i32) as i8;
        let mut iz = ((f64::from(fz) * 2.0 + 0.5) as i32) as i8;
        const BORDER: f32 = 63.0;
        let dir: u8;
        if (-BORDER..=BORDER).contains(&fx) && (-BORDER..=BORDER).contains(&fz) {
            yaw += if yaw < 0.0 { -8.0 } else { 8.0 };
            let mut raw_dir = (((yaw * 16.0 / 360.0) as i32) & 15) as u8;
            if self.dimension < 0 {
                let t = (world_time / 10) as i32;
                raw_dir = (((t
                    .wrapping_mul(t)
                    .wrapping_mul(34_187_121)
                    .wrapping_add(t.wrapping_mul(121)))
                    >> 15)
                    & 15) as u8;
            }
            dir = raw_dir;
        } else {
            if fx.abs() >= 320.0 || fz.abs() >= 320.0 {
                self.remove_decoration(key);
                return;
            }
            icon_type = 6;
            dir = 0;
            if fx <= -BORDER {
                ix = -128i8; // Java `(byte)(63 * 2 + 2.5)` = `(byte)128` = `-128`
            }
            if fz <= -BORDER {
                iz = -128i8;
            }
            if fx >= BORDER {
                ix = 127i8; // Java `(byte)(63 * 2 + 1)` = `127`
            }
            if fz >= BORDER {
                iz = 127i8;
            }
        }
        self.upsert_decoration(
            key,
            MapDecoration {
                icon_type,
                x: ix,
                z: iz,
                rotation: dir,
            },
        );
    }

    #[inline]
    pub(crate) fn mark_pixel_dirty(&mut self, x: u8, y: u8) {
        for viewer in self.viewers.values_mut() {
            viewer.mark_pixel_dirty(x, y);
        }
    }

    #[inline]
    pub(crate) fn ensure_viewer(&mut self, conn_id: u64) -> &mut MapViewerInfo {
        self.viewers.entry(conn_id).or_default()
    }

    #[inline]
    pub(crate) fn wire_icons(&self) -> Vec<(u8, i8, i8)> {
        self.decorations
            .iter()
            .map(|(_, d)| d.wire_tuple())
            .collect()
    }

    /// Build `S34PacketMaps` for `conn_id` (`MapData.MapInfo.getPacket`, `MapData.java:215-233`).
    pub(crate) fn build_update_packet(
        &mut self,
        map_id: i16,
        conn_id: u64,
        force_icons_now: bool,
    ) -> Option<WirePacket> {
        let icons = self.wire_icons();
        let scale = self.scale as i8;
        let viewer = self.viewers.get_mut(&conn_id)?;
        if viewer.is_dirty {
            viewer.is_dirty = false;
            let min_x = viewer.min_x.min(127);
            let min_y = viewer.min_y.min(127);
            let max_x = viewer.max_x.min(127).max(min_x);
            let max_y = viewer.max_y.min(127).max(min_y);
            let cols = (max_x - min_x) + 1;
            let rows = (max_y - min_y) + 1;
            let mut patch = Vec::with_capacity(usize::from(cols) * usize::from(rows));
            for dy in 0..usize::from(rows) {
                let row_start = (usize::from(min_y) + dy) * 128 + usize::from(min_x);
                let row_end = row_start + usize::from(cols);
                if row_end <= self.colors.len() {
                    patch.extend_from_slice(&self.colors[row_start..row_end]);
                } else {
                    patch.resize(patch.len() + usize::from(cols), 0);
                }
            }
            Some(pkt_map_data(
                i32::from(map_id),
                scale,
                &icons,
                cols,
                rows,
                min_x,
                min_y,
                &patch,
            ))
        } else if force_icons_now {
            Some(pkt_map_data(
                i32::from(map_id),
                scale,
                &icons,
                0,
                0,
                0,
                0,
                &[],
            ))
        } else {
            let tick = viewer.icon_tick;
            viewer.icon_tick = tick.wrapping_add(1);
            if tick.is_multiple_of(5) {
                Some(pkt_map_data(
                    i32::from(map_id),
                    scale,
                    &icons,
                    0,
                    0,
                    0,
                    0,
                    &[],
                ))
            } else {
                None
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ScoreboardObjective {
    pub(crate) name: String,
    pub(crate) criteria: String,
    pub(crate) display_name: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ScoreboardTeam {
    pub(crate) display_name: String,
    pub(crate) prefix: String,
    pub(crate) suffix: String,
    pub(crate) friendly_fire: bool,
    pub(crate) see_friendly_invisibles: bool,
    pub(crate) name_tag_visibility: String,
    pub(crate) death_message_visibility: String,
    pub(crate) color: i8,
    pub(crate) members: HashSet<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct WorldBorderState {
    pub(crate) center_x: f64,
    pub(crate) center_z: f64,
    pub(crate) diameter: f64,
    pub(crate) lerp_start_size: f64,
    pub(crate) lerp_target_size: f64,
    pub(crate) lerp_total_ms: i64,
    pub(crate) lerp_remaining_ms: i64,
    pub(crate) damage_per_block: f64,
    pub(crate) damage_buffer: f64,
    pub(crate) warning_time: i32,
    pub(crate) warning_blocks: i32,
}

impl Default for WorldBorderState {
    fn default() -> Self {
        Self {
            center_x: 0.0,
            center_z: 0.0,
            diameter: 60_000_000.0,
            lerp_start_size: 60_000_000.0,
            lerp_target_size: 60_000_000.0,
            lerp_total_ms: 0,
            lerp_remaining_ms: 0,
            damage_per_block: 0.2,
            damage_buffer: 5.0,
            warning_time: 15,
            warning_blocks: 5,
        }
    }
}

impl WorldBorderState {
    /// Live interpolated world border diameter (matches vanilla `WorldBorder.getDiameter()`).
    pub(crate) fn current_diameter(&self) -> f64 {
        if self.lerp_remaining_ms > 0 && self.lerp_total_ms > 0 {
            let elapsed = (self.lerp_total_ms - self.lerp_remaining_ms)
                .clamp(0, self.lerp_total_ms) as f64;
            let frac = elapsed / (self.lerp_total_ms as f64);
            (self.lerp_start_size + (self.lerp_target_size - self.lerp_start_size) * frac)
                .clamp(1.0, 60_000_000.0)
        } else {
            self.diameter.clamp(1.0, 60_000_000.0)
        }
    }

    /// Target diameter of the current or completed transition (`WorldBorder.getTargetSize()`).
    pub(crate) fn target_diameter(&self) -> f64 {
        if self.lerp_remaining_ms > 0 {
            self.lerp_target_size.clamp(1.0, 60_000_000.0)
        } else {
            self.diameter.clamp(1.0, 60_000_000.0)
        }
    }

    /// Start an immediate or timed world border size transition.
    pub(crate) fn set_transition(&mut self, start_size: f64, target_size: f64, duration_ms: i64) {
        let start = start_size.clamp(1.0, 60_000_000.0);
        let target = target_size.clamp(1.0, 60_000_000.0);
        if duration_ms <= 0 {
            self.diameter = target;
            self.lerp_start_size = target;
            self.lerp_target_size = target;
            self.lerp_total_ms = 0;
            self.lerp_remaining_ms = 0;
        } else {
            self.diameter = start;
            self.lerp_start_size = start;
            self.lerp_target_size = target;
            self.lerp_total_ms = duration_ms;
            self.lerp_remaining_ms = duration_ms;
        }
    }

    /// Advance world border interpolation by 1 server tick (50 ms).
    pub(crate) fn tick(&mut self) {
        if self.lerp_remaining_ms > 0 {
            self.lerp_remaining_ms = (self.lerp_remaining_ms - 50).max(0);
            if self.lerp_remaining_ms == 0 {
                self.diameter = self.lerp_target_size.clamp(1.0, 60_000_000.0);
                self.lerp_start_size = self.diameter;
                self.lerp_total_ms = 0;
            } else {
                self.diameter = self.current_diameter();
            }
        }
    }

    /// Vanilla 1.8.9 `WorldProviderHell.getWorldBorder()` (`WorldProviderHell.java:64-75`):
    /// divides border center X/Z by `8.0` in The Nether (`dim == -1`).
    #[inline]
    pub(crate) fn center_for_dim(&self, dimension: i32) -> (f64, f64) {
        if dimension == -1 {
            (self.center_x / 8.0, self.center_z / 8.0)
        } else {
            (self.center_x, self.center_z)
        }
    }

    /// Exact vanilla 1.8.9 `WorldBorder.contains(BlockPos)` (`WorldBorder.java:46-48`):
    /// `(pos.x + 1) > minX && pos.x < maxX && (pos.z + 1) > minZ && pos.z < maxZ`.
    #[inline]
    pub(crate) fn contains_block_in_dim(&self, dimension: i32, pos: BlockPos) -> bool {
        let half = self.current_diameter() * 0.5;
        let (cx, cz) = self.center_for_dim(dimension);
        let min_x = (cx - half).max(-29_999_984.0);
        let max_x = (cx + half).min(29_999_984.0);
        let min_z = (cz - half).max(-29_999_984.0);
        let max_z = (cz + half).min(29_999_984.0);
        f64::from(pos.x + 1) > min_x
            && f64::from(pos.x) < max_x
            && f64::from(pos.z + 1) > min_z
            && f64::from(pos.z) < max_z
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FurnaceState {
    pub(crate) burn_time: i16,
    pub(crate) burn_duration: i16,
    pub(crate) cook_time: i16,
    pub(crate) total_cook_time: i16,
}

impl Default for FurnaceState {
    fn default() -> Self {
        Self {
            burn_time: 0,
            burn_duration: 0,
            cook_time: 0,
            total_cook_time: 200,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PrimedTnt {
    pub(crate) entity_id: i32,
    pub(crate) dimension: i32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) vx: f64,
    pub(crate) vy: f64,
    pub(crate) vz: f64,
    pub(crate) fuse: i16,
}

pub(crate) struct FluidUpdate {
    pub(crate) due_tick: i64,
    pub(crate) dimension: i32,
    pub(crate) pos: BlockPos,
    pub(crate) expected_block_id: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ActivePotionEffect {
    pub(crate) amplifier: u8,
    pub(crate) duration: i32,
    pub(crate) ambient: bool,
    pub(crate) show_particles: bool,
}

impl ActivePotionEffect {
    #[cfg(test)]
    pub(crate) const fn new(amplifier: u8, duration: i32) -> Self {
        Self {
            amplifier,
            duration,
            ambient: false,
            show_particles: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct BrewingStandState {
    pub(crate) brew_time: i16,
    pub(crate) ingredient_id: i16,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct BeaconState {
    pub(crate) levels: i16,
    pub(crate) primary: i32,
    pub(crate) secondary: i32,
}

/// Base entity ID for lazily-imported `.mca` `Level.Entities` so they never collide with
/// runtime `next_entity_id` (`1..`) or `world_state.dat` entity IDs (`10_000..`).
pub(crate) const MCA_ENTITY_ID_BASE: i32 = 1_000_000_000;

/// Preserved vanilla 1.8.9 `TileEntityMobSpawner` / `MobSpawnerBaseLogic` NBT state
/// (`MobSpawnerBaseLogic.java:190-256`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MobSpawnerState {
    pub(crate) entity_id: String,
    pub(crate) delay: i16,
    pub(crate) min_spawn_delay: i16,
    pub(crate) max_spawn_delay: i16,
    pub(crate) spawn_count: i16,
    pub(crate) max_nearby_entities: i16,
    pub(crate) required_player_range: i16,
    pub(crate) spawn_range: i16,
    pub(crate) spawn_data: Option<NbtCompound>,
    pub(crate) spawn_potentials: Option<Vec<NbtTag>>,
}

impl Default for MobSpawnerState {
    fn default() -> Self {
        Self {
            entity_id: "Pig".to_string(),
            delay: 20,
            min_spawn_delay: 200,
            max_spawn_delay: 800,
            spawn_count: 4,
            max_nearby_entities: 6,
            required_player_range: 16,
            spawn_range: 4,
            spawn_data: None,
            spawn_potentials: None,
        }
    }
}

/// Preserved vanilla 1.8.9 `TileEntityBanner` NBT state (`TileEntityBanner.java:47-75`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct BannerState {
    pub(crate) base_color: i32,
    pub(crate) patterns: Vec<NbtTag>,
}

/// Preserved vanilla 1.8.9 `TileEntitySkull` NBT state (`TileEntitySkull.java:19-57`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct SkullState {
    pub(crate) skull_type: i8,
    pub(crate) rot: i8,
    pub(crate) owner: Option<NbtCompound>,
    pub(crate) extra_type: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct MerchantTrade {
    pub(crate) buy_a: ItemStack,
    pub(crate) buy_b: Option<ItemStack>,
    pub(crate) sell: ItemStack,
    pub(crate) uses: i32,
    pub(crate) max_uses: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VehicleKind {
    Boat,
    Minecart,
    ChestMinecart,
    FurnaceMinecart,
    TntMinecart,
    HopperMinecart,
    CommandBlockMinecart,
}

#[derive(Debug, Clone)]
pub(crate) struct ServerVehicle {
    pub(crate) entity_id: i32,
    pub(crate) kind: VehicleKind,
    pub(crate) dimension: i32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) vx: f64,
    pub(crate) vy: f64,
    pub(crate) vz: f64,
    pub(crate) yaw: f32,
    pub(crate) rider_conn_id: Option<u64>,
    pub(crate) rider_mob_id: Option<i32>,
    pub(crate) inventory: Vec<Option<ItemStack>>,
    pub(crate) fuel_ticks: u16,
    pub(crate) tnt_fuse: i16,
    pub(crate) fall_distance: f64,
    pub(crate) hopper_cooldown: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaughtHookEntity {
    Player(u64),
    Mob(i32),
    DragonPart(i32, usize),
    Vehicle(i32),
}

#[derive(Debug, Clone)]
pub(crate) struct ActiveFishingHook {
    pub(crate) entity_id: i32,
    pub(crate) owner_conn_id: u64,
    pub(crate) dimension: i32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) vx: f64,
    pub(crate) vy: f64,
    pub(crate) vz: f64,
    pub(crate) in_water: bool,
    pub(crate) water_ticks: u16,
    pub(crate) bite_ticks: u16,
    pub(crate) bite_window_ticks: u16,
    pub(crate) bite_ready: bool,
    pub(crate) age_ticks: u16,
    pub(crate) caught_entity: Option<CaughtHookEntity>,
    pub(crate) in_ground: bool,
    pub(crate) in_ground_pos: Option<BlockPos>,
    pub(crate) in_ground_block_id: u16,
    pub(crate) ticks_in_ground: u16,
    pub(crate) ticks_in_air: u16,
    pub(crate) lure_level: u8,
}

#[derive(Debug, Clone)]
pub(crate) enum OpenContainerKind {
    Chest(Vec<BlockPos>),
    EnderChest(BlockPos),
    TileBlock(BlockPos),
    CraftingTable {
        pos: BlockPos,
        slots: Vec<Option<ItemStack>>,
    },
    EnchantingTable {
        pos: BlockPos,
        slots: Vec<Option<ItemStack>>,
        levels: [i16; 3],
        seed: i32,
    },
    Anvil {
        pos: BlockPos,
        slots: Vec<Option<ItemStack>>,
        rename_text: String,
        level_cost: i16,
    },
    Beacon {
        pos: BlockPos,
        slots: Vec<Option<ItemStack>>,
    },
    Villager {
        entity_id: i32,
        slots: Vec<Option<ItemStack>>,
        selected_trade: usize,
        offers: Vec<MerchantTrade>,
    },
    Vehicle(i32),
    Horse {
        entity_id: i32,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct OpenContainer {
    pub(crate) window_id: u8,
    pub(crate) dimension: i8,
    pub(crate) kind: OpenContainerKind,
    pub(crate) upper_len: usize,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub(crate) struct PlayerExtraState {
    pub(crate) absorption_amount: f32,
    pub(crate) last_damage: f32,
    pub(crate) respawn_invuln_ticks: i32,
    pub(crate) synced_flags: u8,
    pub(crate) synced_air: i16,
    pub(crate) last_sent_equipment: [Option<ItemStack>; 5],
    /// Snapshot before the first hotbar switch since the last player update.
    /// Some(None) means an empty hand supplied the active attributes.
    pub(crate) pending_attack_equipment: Option<Option<ItemStack>>,
    pub(crate) in_portal_ticks: u16,
    pub(crate) xp_cooldown: u8,
    pub(crate) vx: f64,
    pub(crate) vy: f64,
    pub(crate) vz: f64,
    pub(crate) arrow_count: u8,
    pub(crate) arrow_hit_timer: i32,
    /// Vanilla `EntityPlayerMP.spectatingEntity` (`EntityPlayerMP.java:121, 271-282, 914-921`):
    /// `Some(target_eid)` while a Spectator is attached to another entity's camera via `S43`.
    pub(crate) spectating_entity_id: Option<i32>,
    /// Recent PvP attacker `(killer_conn_id, ticks_remaining)` for vanilla `playerKillCount`,
    /// `totalKillCount`, `teamkill.<color>`, and `killedByTeam.<color>` scoreboard criteria.
    pub(crate) last_attacker_player: Option<(u64, u16)>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub(crate) struct VehicleExtraState {
    /// Previous moveEntity's vertical collision, carried into the next tick.
    pub(crate) on_ground: bool,
    pub(crate) hopper_blocked: bool,
    pub(crate) push_x: f64,
    pub(crate) push_z: f64,
    pub(crate) steer_forward: f32,
    pub(crate) steer_strafe: f32,
    pub(crate) damage_taken: f32,
    pub(crate) shaking_power: i32,
    pub(crate) shaking_dir: i32,
    pub(crate) furnace_powered: bool,
    pub(crate) speed_multiplier: f64,
    pub(crate) custom_display_tile: bool,
    pub(crate) display_tile: i32,
    pub(crate) display_data: i32,
    pub(crate) display_offset: i32,
    pub(crate) custom_name: Option<String>,
    pub(crate) command_block_command: String,
    pub(crate) command_block_track_output: bool,
    pub(crate) command_block_success_count: i32,
    /// Vanilla `CommandBlockLogic.lastOutput` JSON string synced via `DW 24` on `EntityMinecartCommandBlock`.
    pub(crate) command_block_last_output: String,
    /// Vanilla `EntityMinecartCommandBlock.activatorRailCooldown` (`world_age` of last trigger; 4-tick cooldown).
    pub(crate) activator_rail_last_tick: Option<i64>,
    /// Vanilla `EntityMinecartHopper.lastPosition` (`EntityMinecartHopper.java:108-111`): moving to a new block resets transfer cooldown to 0.
    pub(crate) last_hopper_block: Option<BlockPos>,
}

/// Horse attributes are per entity. Preserve them across chunk and server saves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HorseAttributes {
    pub(crate) max_health: f32,
    pub(crate) movement_speed: f64,
    pub(crate) jump_strength: f64,
    pub(crate) follow_range: f64,
}

impl HorseAttributes {
    pub(crate) fn read(tag: &NbtCompound, health: f32) -> Self {
        // Old server saves have no attribute list and used a fixed 20 HP.
        let mut stats = Self {
            max_health: health.clamp(20.0, 1024.0),
            movement_speed: f64::from(0.225f32),
            jump_strength: 0.7,
            follow_range: 16.0,
        };
        for attr in tag.get_list("Attributes").unwrap_or_default() {
            let NbtTag::Compound(row) = attr else { continue };
            let Some(value) = row.get_double("Base").filter(|v| v.is_finite()) else { continue };
            match row.get_string("Name") {
                Some("generic.maxHealth") => stats.max_health = value.clamp(1.0, 1024.0) as f32,
                Some("generic.movementSpeed") => stats.movement_speed = value.clamp(0.0, 1024.0),
                Some("horse.jumpStrength") => stats.jump_strength = value.clamp(0.0, 2.0),
                Some("generic.followRange") => {
                    let mut range = value;
                    // 1.8.9 adds an operation-one modifier on natural spawn.
                    for modifier in row.get_list("Modifiers").unwrap_or_default() {
                        if let NbtTag::Compound(entry) = modifier
                            && entry.get_string("Name") == Some("Random spawn bonus")
                            && entry.get_int("Operation") == Some(1)
                            && let Some(bonus) = entry.get_double("Amount").filter(|v| v.is_finite())
                        {
                            range += value * bonus;
                        }
                    }
                    stats.follow_range = range.clamp(0.0, 2048.0);
                }
                _ => {}
            }
        }
        stats
    }

    pub(crate) fn write(self, tag: &mut NbtCompound) {
        let attributes = [
            ("generic.maxHealth", f64::from(self.max_health)),
            ("generic.movementSpeed", self.movement_speed),
            ("horse.jumpStrength", self.jump_strength),
            ("generic.followRange", self.follow_range),
        ];
        let list = attributes.into_iter().map(|(name, base)| {
            let mut row = NbtCompound::new();
            row.set_string("Name", name);
            row.set_double("Base", base);
            NbtTag::Compound(row)
        }).collect();
        tag.set_list("Attributes", list);
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub(crate) struct MobExtraState {
    pub(crate) idle_ticks: u32,
    pub(crate) death_ticks: u8,
    pub(crate) last_damage: f32,
    pub(crate) slime_size: u8,
    pub(crate) creeper_swelling: bool,
    pub(crate) creeper_charged: bool,
    pub(crate) creeper_max_fuse: i16,
    pub(crate) creeper_ignited: bool,
    pub(crate) wolf_angry: bool,
    pub(crate) wither_invuln: i32,
    pub(crate) wither_block_break_timer: u8,
    pub(crate) blaze_burst_left: u8,
    pub(crate) blaze_charge_ticks: u8,
    pub(crate) guardian_beam_ticks: u8,
    pub(crate) horse_temper: i32,
    pub(crate) horse_attributes: Option<Box<HorseAttributes>>,
    pub(crate) horse_variant: i32,
    pub(crate) horse_armor: i32,
    pub(crate) horse_rearing_ticks: u8,
    pub(crate) horse_eating_ticks: u8,
    pub(crate) horse_mouth_ticks: u8,
    pub(crate) pigzombie_anger: i32,
    pub(crate) chicken_egg_timer: i32,
    pub(crate) mating_ticks: u8,
    pub(crate) mate_id: Option<i32>,
    pub(crate) is_wither_skeleton: bool,
    pub(crate) skeleton_type_explicit: bool,
    pub(crate) active_crystal_eid: Option<i32>,
    pub(crate) last_attacker_mob_eid: Option<i32>,
    pub(crate) last_attacker_mob_type: Option<u8>,
    pub(crate) is_zombie_villager: bool,
    pub(crate) effects: HashMap<u8, ActivePotionEffect>,
    pub(crate) equipment: [Option<ItemStack>; 5],
    pub(crate) drop_chances: Option<[f32; 5]>,
    pub(crate) can_pick_up_loot: bool,
    pub(crate) fall_distance: f32,
    pub(crate) conversion_ticks: i32,
    pub(crate) is_elder: bool,
    pub(crate) guardian_moving: bool,
    pub(crate) guardian_curse_ticks: u16,
    pub(crate) witch_drink_ticks: u8,
    pub(crate) witch_drink_potion: i16,
    pub(crate) ghast_charge_ticks: i8,
    pub(crate) wither_side_targets: [i32; 2],
    pub(crate) wither_side_cooldowns: [u16; 2],
    pub(crate) wither_idle_ticks: [u8; 2],
    pub(crate) player_created: bool,
    pub(crate) villager_career_id: u8,
    pub(crate) villager_career_level: u8,
    pub(crate) villager_riches: i32,
    pub(crate) villager_offers: Vec<MerchantTrade>,
    pub(crate) villager_time_until_reset: i32,
    pub(crate) villager_needs_init: bool,
    pub(crate) villager_last_buyer: Option<String>,
    pub(crate) villager_willing_to_mate: bool,
    pub(crate) killed_by_charged_creeper: bool,
    /// Exact vanilla 1.8.9 `EntitySquid` jet-pulse swimming state (`EntitySquid.java:18-34`).
    pub(crate) squid_initialized: bool,
    pub(crate) squid_rotation: f32,
    pub(crate) squid_rot_vel: f32,
    pub(crate) squid_motion_speed: f32,
    pub(crate) squid_motion_vec: [f32; 3],
    pub(crate) squid_age_idle: u16,
    pub(crate) arrow_count: u8,
    pub(crate) arrow_hit_timer: i32,
    /// Potion 22 (Absorption) temporary shield pool on mobs (`EntityLivingBase.getAbsorptionAmount`).
    pub(crate) absorption_amount: f32,
    /// Spider / Cave Spider (`52 | 59`) wall-climbing state synced via DW 16 bit 0 (`EntitySpider.java:129-142`).
    pub(crate) spider_climbing: bool,
    /// Mob-rides-mob server link (`EntitySpider` Spider Jockey, `EntityZombie` Chicken Jockey).
    pub(crate) riding_mob_id: Option<i32>,
    /// Enderman (`58`) carried block `(block_id, meta)` persisted in NBT (`carried`/`carriedData`) & synced on join DW 16/17.
    pub(crate) enderman_carried_block: Option<(u16, u8)>,
    /// Enderman 5-tick stare lock-on countdown & candidate player (`EntityEnderman.AIFindPlayer`).
    pub(crate) enderman_stare_ticks: u8,
    pub(crate) enderman_stare_candidate: Option<u64>,
    /// Enderman far-range teleport counter (`field_179451_i >= 30`, `EntityEnderman.java:430`).
    pub(crate) enderman_teleport_timer: u8,
    /// Zombie (`54`) Hard-mode door-breaking capability (`CanBreakDoors`, `EntityZombie.java:432`).
    pub(crate) can_break_doors: bool,
    /// Zombie (`54`) per-entity reinforcement probability (`reinforcementChance`, decays `-0.05` on caller/callee).
    pub(crate) reinforcement_chance: f32,
    /// Zombie Pigman (`57`) `randomSoundDelay` (`0..40`) before playing `"mob.zombiepig.zpigangry"`.
    pub(crate) pigzombie_sound_delay: u8,
    /// Silverfish (`60`) 20-tick `AISummonSilverfish` reinforcement timer (`EntitySilverfish.java:188-236`).
    pub(crate) silverfish_summon_ticks: u8,
    /// Skeleton (`51`) `EntityAIArrowAttack` `rangedAttackTime = -1` initial draw delay initialized flag.
    pub(crate) skeleton_draw_initialized: bool,
    /// Last broadcast `DW 0` entity flags byte (`0x01` fire | `0x20` invisible) so fire never clobbers invisibility.
    pub(crate) entity_flags_synced: u8,
    /// Vanilla `EntityChicken.chickenJockey` (`IsChickenJockey` NBT): no egg laying, can despawn when unridden, 10 XP.
    pub(crate) is_chicken_jockey: bool,
    /// Vanilla `EntityEndermite.playerSpawned` (`PlayerSpawned` NBT): Endermen only target player-spawned Endermites (`EntityEnderman.java:53-59`).
    pub(crate) endermite_player_spawned: bool,
}

pub(crate) struct ServerWorld {
    pub(crate) config: IntegratedServerConfig,
    pub(crate) chunk_provider: Arc<dyn ChunkProvider>,
    pub(crate) nether_gen: NetherGenerator,
    pub(crate) end_gen: EndGenerator,
    /// Lazily-cached `OverworldGenerator` for exact structure spawner/chest classification.
    pub(crate) overworld_gen: Option<OverworldGenerator>,
    /// Stronghold starts discovered by the chunk provider in this session,
    /// ordered like MapGenStructure's three-entry map for distance ties.
    pub(crate) stronghold_targets: Vec<(usize, BlockPos)>,
    pub(crate) save_dir: Option<PathBuf>,
    pub(crate) session_lock_ts: Option<i64>,
    pub(crate) generator_name: String,
    pub(crate) generator_options: String,
    pub(crate) hardcore: bool,
    pub(crate) map_features: bool,
    pub(crate) bonus_chest: bool,
    pub(crate) level_dat_player: Option<PlayerSaveData>,
    pub(crate) end_dragon_spawned: bool,
    pub(crate) end_exit_portal_y: Option<i32>,
    pub(crate) chunks: HashMap<(i32, i32), ChunkColumnData>,
    pub(crate) nether_chunks: HashMap<(i32, i32), ChunkColumnData>,
    pub(crate) end_chunks: HashMap<(i32, i32), ChunkColumnData>,
    pub(crate) dirty_chunks: HashSet<(i8, i32, i32)>,
    pub(crate) dirty_light_chunks: HashSet<(i32, i32, i32)>,
    pub(crate) chunk_inhabited_time: HashMap<(i8, i32, i32), i64>,
    pub(crate) dirty_inhabited_chunks: HashSet<(i8, i32, i32)>,
    pub(crate) tile_inventories: HashMap<(i8, BlockPos), Vec<Option<ItemStack>>>,
    /// Positions of chests/dispensers already populated (or player/command-placed / loaded from disk),
    /// so mutating nearby blocks (`dirty_chunks`) never wipes unlooted structure containers!
    pub(crate) populated_structure_containers: HashSet<(i8, BlockPos)>,
    pub(crate) tile_custom_names: HashMap<(i8, BlockPos), String>,
    pub(crate) tile_locks: HashMap<(i8, BlockPos), String>,
    pub(crate) chest_viewers: HashMap<(i8, BlockPos), u8>,
    pub(crate) furnaces: HashMap<(i8, BlockPos), FurnaceState>,
    pub(crate) brewing_stands: HashMap<(i8, BlockPos), BrewingStandState>,
    pub(crate) hopper_positions: HashSet<(i8, BlockPos)>,
    pub(crate) hopper_cooldowns: HashMap<(i8, BlockPos), u8>,
    pub(crate) beacons: HashMap<(i8, BlockPos), BeaconState>,
    pub(crate) jukeboxes: HashMap<(i8, BlockPos), i16>,
    pub(crate) jukebox_record_items: HashMap<(i8, BlockPos), ItemStack>,
    pub(crate) flower_pots: HashMap<(i8, BlockPos), (i16, i16)>,
    pub(crate) mob_spawners: HashMap<(i8, BlockPos), MobSpawnerState>,
    pub(crate) banners: HashMap<(i8, BlockPos), BannerState>,
    pub(crate) skulls: HashMap<(i8, BlockPos), SkullState>,
    pub(crate) weighted_plates: HashSet<(i8, BlockPos)>,
    pub(crate) tripwire_hooks: HashSet<(i8, BlockPos)>,
    pub(crate) command_blocks: HashMap<(i8, BlockPos), (String, bool)>,
    pub(crate) command_block_meta: HashMap<(i8, BlockPos), (i32, String)>,
    pub(crate) note_pitches: HashMap<(i8, BlockPos), u8>,
    pub(crate) sign_lines: HashMap<(i8, BlockPos), [String; 4]>,
    /// Vanilla 1.8.9 `TileEntitySign.isEditable` + `player` (`NetHandlerPlayServer.java:918-921`):
    /// maps `(dim, sign_pos) -> conn_id` of the player who just placed the sign and may submit one `C12`.
    pub(crate) sign_editors: HashMap<(i8, BlockPos), u64>,
    pub(crate) comparator_outputs: HashMap<(i8, BlockPos), u8>,
    pub(crate) daylight_detectors: HashSet<(i8, BlockPos)>,
    pub(crate) note_block_powered: HashSet<(i8, BlockPos)>,
    pub(crate) command_block_powered: HashSet<(i8, BlockPos)>,
    pub(crate) pending_command_blocks: VecDeque<(i8, BlockPos, String)>,
    /// Vanilla `EntityMinecartCommandBlock.onActivatorRailPass` queued minecart executions `(entity_id, dim, pos, cmd)`.
    pub(crate) pending_minecart_commands: VecDeque<(i32, i8, BlockPos, String)>,
    /// Vanilla 1.8.9 `TileEntitySign.executeCommand` (`TileEntitySign.java:147-210`) queued `run_command` clickEvents.
    pub(crate) pending_sign_commands: VecDeque<(u64, i8, BlockPos, String)>,
    pub(crate) active_detector_rails: HashSet<(i8, BlockPos)>,
    pub(crate) villager_trade_uses: HashMap<i32, Vec<i32>>,
    pub(crate) horse_inventories: HashMap<i32, Vec<Option<ItemStack>>>,
    pub(crate) ender_crystals: Vec<EnderCrystal>,
    pub(crate) armor_stands: Vec<ServerArmorStand>,
    pub(crate) item_frames: Vec<ServerItemFrame>,
    pub(crate) paintings: Vec<ServerPainting>,
    pub(crate) maps: HashMap<i16, ServerMapData>,
    pub(crate) next_map_id: i16,
    pub(crate) leash_knots: HashMap<(i8, BlockPos), i32>,
    pub(crate) objectives: HashMap<String, ScoreboardObjective>,
    pub(crate) scores: HashMap<(String, String), i32>,
    pub(crate) display_slots: [Option<String>; 19],
    pub(crate) teams: HashMap<String, ScoreboardTeam>,
    pub(crate) enabled_triggers: HashSet<(String, String)>,
    pub(crate) world_border: WorldBorderState,
    pub(crate) command_stats: HashMap<String, (String, String)>,
    pub(crate) last_command_success_count: i32,
    pub(crate) last_command_affected_blocks: i32,
    pub(crate) last_command_affected_entities: i32,
    pub(crate) last_command_affected_items: i32,
    pub(crate) last_command_query_result: i32,
    pub(crate) projectiles: Vec<ActiveProjectile>,
    pub(crate) falling_blocks: Vec<ActiveFallingBlock>,
    pub(crate) dropped_items: Vec<DroppedItem>,
    pub(crate) xp_orbs: Vec<XpOrb>,
    pub(crate) mobs: Vec<ServerMob>,
    pub(crate) vehicles: Vec<ServerVehicle>,
    pub(crate) fishing_hooks: Vec<ActiveFishingHook>,
    pub(crate) primed_tnts: Vec<PrimedTnt>,
    pub(crate) fluid_queue: FluidTickQueue,
    pub(crate) scheduled_updates: Vec<ScheduledBlockUpdate>,
    pub(crate) moving_pistons: Vec<ServerMovingPiston>,
    /// Active lightning bolts pending their vanilla tick-2 entity strike (`EntityLightningBolt.java:69-83`).
    pub(crate) pending_lightning_bolts: Vec<(i32, f64, f64, f64)>,
    pub(crate) gamerules: GameRules,
    pub(crate) rng: JavaRandom,
    pub(crate) default_gamemode: u8,
    pub(crate) spawn_pos: BlockPos,
    pub(crate) world_age: i64,
    pub(crate) time_of_day: i64,
    pub(crate) weather: WeatherKind,
    pub(crate) clear_weather_time: i32,
    pub(crate) rain_time: i32,
    pub(crate) thunder_time: i32,
    pub(crate) difficulty_locked: bool,
    pub(crate) cave_ambience_countdown: i32,
    #[allow(dead_code)]
    pub(crate) player_extra: HashMap<u64, PlayerExtraState>,
    #[allow(dead_code)]
    pub(crate) vehicle_extra: HashMap<i32, VehicleExtraState>,
    #[allow(dead_code)]
    pub(crate) mob_extra: HashMap<i32, MobExtraState>,
    pub(crate) mob_ai: HashMap<i32, MobAiController>,
    pub(crate) village_collection: VanillaVillageCollection,
    pub(crate) projectile_shooters: HashMap<i32, (i32, u8)>,
    pub(crate) projectile_critical: HashSet<i32>,
    /// Arrows with `EntityArrow.canBePickedUp == 2` (Creative-fired or Infinity-fired):
    /// Creative players pick up & destroy them without adding an arrow item to inventory (`EntityArrow.java:434-445`).
    pub(crate) projectile_creative_pickup: HashSet<i32>,
    /// Per-arrow `EntityArrow.arrowShake` countdown (starts at `7` on block stick, blocks pickup while `> 0`).
    pub(crate) projectile_arrow_shake: HashMap<i32, u8>,
    /// Exact full block state (`id << 4 | meta`) an arrow is embedded in (`EntityArrow.inTile`/`inData`).
    pub(crate) projectile_stuck_state: HashMap<i32, u16>,
    pub(crate) projectile_custom_potions:
        HashMap<i32, Vec<valkyria_nbt::combat_and_enchants::CustomPotionEffect>>,
    /// Per-entity Firework Rocket lifetime & ItemStack (with `Fireworks` NBT) (`EntityFireworkRocket`).
    pub(crate) projectile_firework_meta: HashMap<i32, (u16, ItemStack)>,
    /// Per-world Redstone Torch burnout toggle timestamps (`BlockRedstoneTorch.java`, last 60 ticks).
    pub(crate) redstone_torch_burnout: HashMap<(i32, BlockPos), VecDeque<i64>>,
    pub(crate) blue_wither_skulls: HashSet<i32>,
    pub(crate) no_despawn_items: HashSet<i32>,
    /// Vanilla `EntityItem.thrower` username keyed by dropped-item `entity_id` for `"achievement.diamondsToYou"` (`EntityItem.java:267-271`).
    pub(crate) dropped_item_throwers: HashMap<i32, String>,
    pub(crate) player_last_hurt_by_mob: HashMap<u64, (VanillaAiTarget, u16)>,
    pub(crate) player_last_attacked_mob: HashMap<u64, (VanillaAiTarget, u16)>,
    pub(crate) next_mca_entity_id: i32,
    pub(crate) mca_entities_imported_chunks: HashSet<(i8, i32, i32)>,
    pub(crate) state_dat_mob_chunks: HashSet<(i8, i32, i32)>,
    pub(crate) state_dat_crystal_chunks: HashSet<(i8, i32, i32)>,
    pub(crate) state_dat_item_frame_chunks: HashSet<(i8, i32, i32)>,
    pub(crate) state_dat_painting_chunks: HashSet<(i8, i32, i32)>,
    pub(crate) access_control: Arc<Mutex<ServerAccessControl>>,
}


pub(crate) struct ConnectedPlayer {
    pub(crate) conn_id: u64,
    pub(crate) entity_id: i32,
    pub(crate) username: String,
    pub(crate) uuid_str: String,
    pub(crate) uuid_bytes: [u8; 16],
    pub(crate) tx: mpsc::Sender<WriterCmd>,
    pub(crate) gamemode: u8,
    pub(crate) dimension: i32,
    pub(crate) portal_cooldown: u16,
    pub(crate) riding_entity_id: Option<i32>,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) on_ground: bool,
    pub(crate) is_flying: bool,
    pub(crate) is_sneaking: bool,
    pub(crate) is_sprinting: bool,
    pub(crate) sleeping: bool,
    pub(crate) sleep_timer: u8,
    pub(crate) sleep_bed_pos: Option<BlockPos>,
    pub(crate) last_xp_sound_tick: i32,
    pub(crate) health: f32,
    pub(crate) food: i32,
    pub(crate) saturation: f32,
    pub(crate) fall_distance: f32,
    pub(crate) air_ticks: i16,
    pub(crate) fire_ticks: i16,
    pub(crate) hurt_resistant_ticks: u8,
    pub(crate) food_exhaustion: f32,
    pub(crate) food_tick_timer: i32,
    pub(crate) xp_level: i32,
    pub(crate) xp_total: i32,
    pub(crate) xp_bar: f32,
    pub(crate) spawn_point: Option<BlockPos>,
    pub(crate) spawn_forced: bool,
    pub(crate) enchant_xp_seed: i32,
    pub(crate) effects: HashMap<u8, ActivePotionEffect>,
    pub(crate) is_dead: bool,
    pub(crate) held_slot: u8,
    pub(crate) inventory: Vec<Option<ItemStack>>,
    pub(crate) cursor: Option<ItemStack>,
    pub(crate) drag_mode: Option<i8>,
    pub(crate) drag_slots: Vec<usize>,
    pub(crate) open_window: Option<OpenContainer>,
    /// Whether `open_window` incremented `world.chest_viewers` (always `false` for Spectators per `TileEntityChest.java:310`).
    pub(crate) counted_as_chest_viewer: bool,
    pub(crate) next_window_id: u8,
    pub(crate) ender_chest: Vec<Option<ItemStack>>,
    pub(crate) item_use_start_tick: Option<i64>,
    pub(crate) view_distance: i32,
    pub(crate) last_chunk: ChunkPos,
    pub(crate) loaded_chunks: HashSet<(i32, i32)>,
    pub(crate) pending_chunks: VecDeque<(i32, i32)>,
    pub(crate) ping_ms: i32,
    pub(crate) last_keep_alive_id: i32,
    pub(crate) last_keep_alive_sent: Instant,
    pub(crate) last_rx_tick: u64,
    pub(crate) last_keep_alive_ack_tick: u64,
    pub(crate) keep_alive_pending: bool,
    pub(crate) chat_mode: i8,
    pub(crate) skin_parts: u8,
    pub(crate) blocks_broken: i32,
    pub(crate) blocks_placed: i32,
    pub(crate) walk_cm: i32,
    pub(crate) ticks_played: i32,
    pub(crate) score: i32,
    pub(crate) fly_speed: f32,
    pub(crate) walk_speed: f32,
    pub(crate) stats_mine_block: HashMap<u16, i32>,
    pub(crate) stats_use_item: HashMap<i16, i32>,
    pub(crate) stats_craft_item: HashMap<i16, i32>,
    pub(crate) stats_break_item: HashMap<i16, i32>,
    pub(crate) stats_kill_entity: HashMap<String, i32>,
    pub(crate) stats_killed_by: HashMap<String, i32>,
    pub(crate) stats_general: HashMap<String, i32>,
    pub(crate) achievements: HashMap<String, i32>,
}

impl ConnectedPlayer {
    pub(crate) fn send(&self, pkt: WirePacket) {
        let _ = self.tx.send(WriterCmd::Send(pkt));
    }

    pub(crate) fn held_item(&self) -> Option<&ItemStack> {
        let slot = 36 + (self.held_slot as usize).min(8);
        self.inventory.get(slot).and_then(|s| s.as_ref())
    }

    /// Exact vanilla 1.8.9 `EntityPlayer.getEyeHeight()` (`EntityPlayer.java:1644-1655`):
    /// `0.2` sleeping, `1.54` sneaking, `1.62` standing.
    pub(crate) fn eye_height(&self) -> f64 {
        if self.sleeping {
            0.2
        } else if self.is_sneaking {
            1.54
        } else {
            1.62
        }
    }

    /// Exact vanilla 1.8.9 `FoodStats.addExhaustion(float)` (`FoodStats.java:87`):
    /// accumulates exhaustion and clamps at `40.0F`.
    #[inline]
    pub(crate) fn add_exhaustion(&mut self, amount: f32) {
        self.food_exhaustion = (self.food_exhaustion + amount).min(40.0);
    }

    /// Increment a vanilla 1.8.9 general statistic (`StatList.java:27-115`), e.g. `stat.deaths`,
    /// `stat.leaveGame`, `stat.timeSinceDeath`, `stat.damageDealt`, `stat.chestOpened`.
    #[inline]
    pub(crate) fn add_stat(&mut self, stat_key: &str, amount: i32) {
        if amount <= 0 {
            return;
        }
        let entry = self.stats_general.entry(stat_key.to_string()).or_insert(0);
        *entry = entry.saturating_add(amount);
    }

    pub(crate) fn allocate_window_id(&mut self) -> u8 {
        self.next_window_id = (self.next_window_id % 100) + 1;
        self.next_window_id
    }

    pub(crate) fn enqueue_chunks_around(&mut self, center: ChunkPos) -> Vec<(i32, i32)> {
        let radius = self.view_distance.clamp(1, 16);
        let mut desired = HashSet::new();
        let mut spiral = Vec::new();

        // Spiral / Chebyshev rings from 0..=radius so closest chunks load first.
        for ring in 0..=radius {
            for dz in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs().max(dz.abs()) != ring {
                        continue;
                    }
                    let key = (center.x + dx, center.z + dz);
                    desired.insert(key);
                    if !self.loaded_chunks.contains(&key) {
                        spiral.push(key);
                    }
                }
            }
        }

        // Unload chunks that moved out of view distance.
        let mut to_unload = Vec::new();
        self.loaded_chunks.retain(|&key| {
            if desired.contains(&key) {
                true
            } else {
                to_unload.push(key);
                false
            }
        });
        self.pending_chunks.retain(|key| desired.contains(key));

        for key in spiral {
            if !self.pending_chunks.contains(&key) {
                self.pending_chunks.push_back(key);
            }
        }

        to_unload
    }
}
