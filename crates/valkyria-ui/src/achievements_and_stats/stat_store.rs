//! Vanilla 1.8.9 Stat Formatters & `ClientStatStore` (`StatList` / `StatBase`)

use super::{
    AchievementDef, AchievementToast, VANILLA_189_ACHIEVEMENTS, achievement_by_key, achievement_by_stat_id,
};
use std::collections::{BTreeMap, HashMap};

/// Exact vanilla 1.8.9 `StatBase` `IStatType` formatter variants (`StatBase.java:21-64`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatFormatType {
    /// `StatBase.simpleStatType`: integer formatted with US thousands commas (`1,234`).
    Simple,
    /// `StatBase.timeStatType`: ticks (20 TPS) formatted as `s` / `m` / `h` / `d` / `y`.
    Time,
    /// `StatBase.distanceStatType`: centimeters formatted as `cm` / `m` / `km`.
    Distance,
    /// `StatBase.field_111202_k`: tenths formatted with 2 decimals (`val * 0.1`, e.g. damage).
    DivideByTen,
}

/// Formats an integer count using US thousands separators (`1234567` -> `"1,234,567"`).
pub fn format_integer_us(value: i32) -> String {
    let negative = value < 0;
    let digits = (value as i64).unsigned_abs().to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3 + usize::from(negative));
    if negative {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Formats ticks (at 20 TPS) identically to vanilla `StatBase.timeStatType` (`StatBase.java:28-46`).
pub fn format_ticks_as_time(ticks: i32) -> String {
    let seconds = (ticks as f64) / 20.0;
    let minutes = seconds / 60.0;
    let hours = minutes / 60.0;
    let days = hours / 24.0;
    let years = days / 365.0;
    if years > 0.5 {
        format!("{years:.2} y")
    } else if days > 0.5 {
        format!("{days:.2} d")
    } else if hours > 0.5 {
        format!("{hours:.2} h")
    } else if minutes > 0.5 {
        format!("{minutes:.2} m")
    } else if seconds.fract() == 0.0 {
        format!("{seconds:.1} s")
    } else {
        // Trim float noise while preserving exact tenths/hundredths (ticks / 20 is exact to 0.05).
        let rounded = (seconds * 100.0).round() / 100.0;
        let s = format!("{rounded:.2}");
        let trimmed = s.trim_end_matches('0');
        let trimmed = if trimmed.ends_with('.') {
            format!("{trimmed}0")
        } else {
            trimmed.to_string()
        };
        format!("{trimmed} s")
    }
}

/// Formats centimeters identically to vanilla `StatBase.distanceStatType` (`StatBase.java:47-58`).
pub fn format_cm_as_distance(cm: i32) -> String {
    let meters = (cm as f64) / 100.0;
    let km = meters / 1000.0;
    if km > 0.5 {
        format!("{km:.2} km")
    } else if meters > 0.5 {
        format!("{meters:.2} m")
    } else {
        format!("{cm} cm")
    }
}

/// Formats tenths (`val * 0.1`) identically to vanilla `StatBase.field_111202_k` (`StatBase.java:59-64`).
pub fn format_divide_by_ten(value: i32) -> String {
    format!("{:.2}", (value as f64) * 0.1)
}

/// Formats a raw stat integer using the specified [`StatFormatType`].
pub fn format_stat_value(format_type: StatFormatType, value: i32) -> String {
    match format_type {
        StatFormatType::Simple => format_integer_us(value),
        StatFormatType::Time => format_ticks_as_time(value),
        StatFormatType::Distance => format_cm_as_distance(value),
        StatFormatType::DivideByTen => format_divide_by_ten(value),
    }
}

/// Definition of a vanilla 1.8.9 General statistic (`StatList.generalStats`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GeneralStatDef {
    pub stat_id: &'static str,
    pub label: &'static str,
    pub format: StatFormatType,
}

/// All 48 vanilla Minecraft 1.8.9 General stats in exact `StatList.java:27-111` registration order.
pub const VANILLA_189_GENERAL_STATS: [GeneralStatDef; 48] = [
    GeneralStatDef { stat_id: "stat.leaveGame", label: "Games quit", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.playOneMinute", label: "Minutes Played", format: StatFormatType::Time },
    GeneralStatDef { stat_id: "stat.timeSinceDeath", label: "Since Last Death", format: StatFormatType::Time },
    GeneralStatDef { stat_id: "stat.walkOneCm", label: "Distance Walked", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.crouchOneCm", label: "Distance Crouched", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.sprintOneCm", label: "Distance Sprinted", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.swimOneCm", label: "Distance Swum", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.fallOneCm", label: "Distance Fallen", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.climbOneCm", label: "Distance Climbed", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.flyOneCm", label: "Distance Flown", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.diveOneCm", label: "Distance Dove", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.minecartOneCm", label: "Distance by Minecart", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.boatOneCm", label: "Distance by Boat", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.pigOneCm", label: "Distance by Pig", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.horseOneCm", label: "Distance by Horse", format: StatFormatType::Distance },
    GeneralStatDef { stat_id: "stat.jump", label: "Jumps", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.drop", label: "Items Dropped", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.damageDealt", label: "Damage Dealt", format: StatFormatType::DivideByTen },
    GeneralStatDef { stat_id: "stat.damageTaken", label: "Damage Taken", format: StatFormatType::DivideByTen },
    GeneralStatDef { stat_id: "stat.deaths", label: "Number of Deaths", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.mobKills", label: "Mob Kills", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.animalsBred", label: "Animals Bred", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.playerKills", label: "Player Kills", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.fishCaught", label: "Fish Caught", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.junkFished", label: "Junk Fished", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.treasureFished", label: "Treasure Fished", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.talkedToVillager", label: "Talked to Villagers", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.tradedWithVillager", label: "Traded with Villagers", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.cakeSlicesEaten", label: "Cake Slices Eaten", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.cauldronFilled", label: "Cauldrons Filled", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.cauldronUsed", label: "Water Taken from Cauldron", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.armorCleaned", label: "Armor Pieces Cleaned", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.bannerCleaned", label: "Banners Cleaned", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.brewingstandInteraction", label: "Interactions with Brewing Stand", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.beaconInteraction", label: "Interactions with Beacon", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.dropperInspected", label: "Droppers Searched", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.hopperInspected", label: "Hoppers Searched", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.dispenserInspected", label: "Dispensers Searched", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.noteblockPlayed", label: "Noteblocks played", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.noteblockTuned", label: "Noteblocks tuned", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.flowerPotted", label: "Plants potted", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.trappedChestTriggered", label: "Trapped Chests Triggered", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.enderchestOpened", label: "Ender Chests Opened", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.itemEnchanted", label: "Items Enchanted", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.recordPlayed", label: "Records Played", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.furnaceInteraction", label: "Interactions with Furnace", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.craftingTableInteraction", label: "Interactions with Crafting Table", format: StatFormatType::Simple },
    GeneralStatDef { stat_id: "stat.chestOpened", label: "Chests Opened", format: StatFormatType::Simple },
];

/// Formatted row for the `General` tab of `GuiStats`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneralStatRow {
    pub stat_id: &'static str,
    pub label: &'static str,
    pub raw_value: i32,
    pub formatted_value: String,
}

/// Aggregated row for the `Blocks` tab of `GuiStats` (`Crafted` / `Used` / `Mined`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockStatRow {
    pub object_key: String,
    pub display_name: String,
    pub item_id: u16,
    pub crafted: i32,
    pub used: i32,
    pub mined: i32,
}

/// Aggregated row for the `Items` tab of `GuiStats` (`Depleted` / `Crafted` / `Used`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemStatRow {
    pub object_key: String,
    pub display_name: String,
    pub item_id: u16,
    pub depleted: i32,
    pub crafted: i32,
    pub used: i32,
}

/// Aggregated row for the `Mobs` tab of `GuiStats` (`GuiStats.StatsMobsList`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MobStatRow {
    pub entity_key: String,
    pub display_name: String,
    pub killed: i32,
    pub killed_by: i32,
    pub killed_text: String,
    pub killed_by_text: String,
}

/// Client-side store for vanilla 1.8.9 statistics and achievements (`StatFileWriter` + `S37PacketStatistics`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientStatStore {
    stats: HashMap<String, i32>,
    /// Set to `true` after the first `S37PacketStatistics` packet has been received.
    pub has_received_stats: bool,
}

impl ClientStatStore {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all stored statistics and resets `has_received_stats`.
    pub fn clear(&mut self) {
        self.stats.clear();
        self.has_received_stats = false;
    }

    /// Returns the raw integer value for `stat_id`, or `0` if absent (`StatFileWriter.readStat`).
    #[inline]
    pub fn read_stat(&self, stat_id: &str) -> i32 {
        self.stats.get(stat_id).copied().unwrap_or(0)
    }

    /// Directly sets a raw stat value (mirrors `StatFileWriter.unlockAchievement`).
    #[inline]
    pub fn set_stat(&mut self, stat_id: impl Into<String>, value: i32) {
        self.stats.insert(stat_id.into(), value);
    }

    /// Returns an immutable reference to the underlying raw stat map.
    #[inline]
    pub fn raw_stats(&self) -> &HashMap<String, i32> {
        &self.stats
    }

    /// Returns `true` if the given achievement (short key or `"achievement.<key>"`) is unlocked (`> 0`).
    #[inline]
    pub fn has_achievement_unlocked(&self, key_or_stat_id: &str) -> bool {
        achievement_by_key(key_or_stat_id)
            .is_some_and(|def| self.read_stat(def.stat_id) > 0)
    }

    /// Returns `true` if `key_or_stat_id` has no parent or its parent is already unlocked
    /// (`StatFileWriter.canUnlockAchievement`).
    #[inline]
    pub fn can_unlock_achievement(&self, key_or_stat_id: &str) -> bool {
        let Some(def) = achievement_by_key(key_or_stat_id) else {
            return false;
        };
        match def.parent {
            None => true,
            Some(parent_key) => self.has_achievement_unlocked(parent_key),
        }
    }

    /// Exact port of `StatFileWriter.func_150874_c`: returns `0` if unlocked, otherwise the count
    /// of locked ancestors along the parent chain (controls opacity and tooltip visibility in
    /// `GuiAchievements`).
    pub fn missing_parent_depth(&self, key_or_stat_id: &str) -> usize {
        let Some(def) = achievement_by_key(key_or_stat_id) else {
            return usize::MAX;
        };
        if self.has_achievement_unlocked(def.key) {
            return 0;
        }
        let mut depth = 0usize;
        let mut cursor = def.parent_def();
        while let Some(parent) = cursor {
            if self.has_achievement_unlocked(parent.key) {
                break;
            }
            depth += 1;
            cursor = parent.parent_def();
        }
        depth
    }

    /// Returns how many of the 34 vanilla 1.8.9 achievements are currently unlocked.
    pub fn unlocked_achievement_count(&self) -> usize {
        VANILLA_189_ACHIEVEMENTS
            .iter()
            .filter(|a| self.read_stat(a.stat_id) > 0)
            .count()
    }

    /// Returns all currently unlocked vanilla 1.8.9 achievements in registration order.
    pub fn unlocked_achievements(&self) -> Vec<&'static AchievementDef> {
        VANILLA_189_ACHIEVEMENTS
            .iter()
            .filter(|a| self.read_stat(a.stat_id) > 0)
            .collect()
    }

    /// Applies an initial login `S37PacketStatistics` snapshot silently (no newly-earned toasts),
    /// matching `NetHandlerPlayClient.handleStatistics` when `field_147308_k == false`.
    ///
    /// Returns `true` if at least one achievement was already unlocked in the snapshot.
    pub fn apply_initial_statistics(&mut self, entries: &[(String, i32)]) -> bool {
        let mut any_achievement = false;
        for (stat_id, value) in entries {
            if achievement_by_stat_id(stat_id).is_some() && *value > 0 {
                any_achievement = true;
            }
            self.stats.insert(stat_id.clone(), *value);
        }
        self.has_received_stats = true;
        any_achievement
    }

    /// Applies an incoming `S37PacketStatistics` (`Vec<(String, i32)>` / slice) packet.
    ///
    /// Returns every vanilla 1.8.9 achievement that transitioned from locked (`<= 0`) to unlocked
    /// (`> 0`) in packet order so callers can trigger [`AchievementToast`].
    pub fn apply_statistics(&mut self, entries: &[(String, i32)]) -> Vec<&'static AchievementDef> {
        let mut newly_unlocked = Vec::new();
        for (stat_id, value) in entries {
            let prev = self.read_stat(stat_id);
            if let Some(def) = achievement_by_stat_id(stat_id)
                && *value > 0
                && prev <= 0
            {
                newly_unlocked.push(def);
            }
            self.stats.insert(stat_id.clone(), *value);
        }
        self.has_received_stats = true;
        newly_unlocked
    }

    /// Applies an incoming `S37PacketStatistics` packet and automatically enqueues any newly
    /// earned achievements onto `toast` at `now_secs`.
    pub fn apply_statistics_with_toast(
        &mut self,
        entries: &[(String, i32)],
        toast: &mut AchievementToast,
        now_secs: f64,
    ) -> Vec<&'static AchievementDef> {
        let newly_unlocked = self.apply_statistics(entries);
        for def in &newly_unlocked {
            toast.enqueue_achievement(def, now_secs);
        }
        newly_unlocked
    }

    /// Formats any known vanilla General stat (or falls back to [`StatFormatType::Simple`]).
    pub fn format_general_stat(&self, stat_id: &str) -> String {
        let val = self.read_stat(stat_id);
        let fmt = VANILLA_189_GENERAL_STATS
            .iter()
            .find(|g| g.stat_id == stat_id)
            .map_or(StatFormatType::Simple, |g| g.format);
        format_stat_value(fmt, val)
    }

    /// Builds all 48 formatted rows for the `General` tab (`GuiStats.StatsGeneral`).
    pub fn general_rows(&self) -> Vec<GeneralStatRow> {
        VANILLA_189_GENERAL_STATS
            .iter()
            .map(|def| {
                let raw_value = self.read_stat(def.stat_id);
                GeneralStatRow {
                    stat_id: def.stat_id,
                    label: def.label,
                    raw_value,
                    formatted_value: format_stat_value(def.format, raw_value),
                }
            })
            .collect()
    }

    /// Builds non-zero rows for the `Blocks` tab (`GuiStats.StatsBlock`: `Crafted`, `Used`, `Mined`).
    pub fn block_rows(&self) -> Vec<BlockStatRow> {
        let (blocks, _) = self.partition_blocks_and_items();
        blocks
    }

    /// Builds non-zero rows for the `Items` tab (`GuiStats.StatsItem`: `Depleted`, `Crafted`, `Used`).
    pub fn item_rows(&self) -> Vec<ItemStatRow> {
        let (_, items) = self.partition_blocks_and_items();
        items
    }

    /// Builds non-zero rows for the `Mobs` tab (`GuiStats.StatsMobsList`).
    pub fn mob_rows(&self) -> Vec<MobStatRow> {
        let mut by_mob: BTreeMap<String, (i32, i32)> = BTreeMap::new();
        for (stat_id, &val) in &self.stats {
            if val <= 0 {
                continue;
            }
            if let Some(mob) = stat_id.strip_prefix("stat.killEntity.") {
                by_mob.entry(mob.to_string()).or_default().0 = val;
            } else if let Some(mob) = stat_id.strip_prefix("stat.entityKilledBy.") {
                by_mob.entry(mob.to_string()).or_default().1 = val;
            }
        }

        by_mob
            .into_iter()
            .map(|(entity_key, (killed, killed_by))| {
                let display_name = mob_display_name(&entity_key);
                let killed_text = if killed > 0 {
                    format!("You killed {killed} {display_name}")
                } else {
                    format!("You have never killed {display_name}")
                };
                let killed_by_text = if killed_by > 0 {
                    format!("{display_name} killed you {killed_by} time(s)")
                } else {
                    format!("You have never been killed by {display_name}")
                };
                MobStatRow {
                    entity_key,
                    display_name,
                    killed,
                    killed_by,
                    killed_text,
                    killed_by_text,
                }
            })
            .collect()
    }

    fn partition_blocks_and_items(&self) -> (Vec<BlockStatRow>, Vec<ItemStatRow>) {
        #[derive(Default)]
        struct ObjAccum {
            mined: i32,
            crafted: i32,
            used: i32,
            depleted: i32,
            has_mine_key: bool,
            has_break_key: bool,
        }

        let mut objs: BTreeMap<String, ObjAccum> = BTreeMap::new();
        for (stat_id, &val) in &self.stats {
            if val <= 0 {
                continue;
            }
            if let Some(obj) = stat_id.strip_prefix("stat.mineBlock.") {
                let e = objs.entry(obj.to_string()).or_default();
                e.mined = val;
                e.has_mine_key = true;
            } else if let Some(obj) = stat_id.strip_prefix("stat.craftItem.") {
                objs.entry(obj.to_string()).or_default().crafted = val;
            } else if let Some(obj) = stat_id.strip_prefix("stat.useItem.") {
                objs.entry(obj.to_string()).or_default().used = val;
            } else if let Some(obj) = stat_id.strip_prefix("stat.breakItem.") {
                let e = objs.entry(obj.to_string()).or_default();
                e.depleted = val;
                e.has_break_key = true;
            }
        }

        let mut blocks = Vec::new();
        let mut items = Vec::new();
        for (object_key, acc) in objs {
            let (item_id, is_block) = classify_object_key(&object_key, acc.has_mine_key, acc.has_break_key);
            let display_name = prettify_object_name(&object_key);
            if is_block {
                blocks.push(BlockStatRow {
                    object_key,
                    display_name,
                    item_id,
                    crafted: acc.crafted,
                    used: acc.used,
                    mined: acc.mined,
                });
            } else {
                items.push(ItemStatRow {
                    object_key,
                    display_name,
                    item_id,
                    depleted: acc.depleted,
                    crafted: acc.crafted,
                    used: acc.used,
                });
            }
        }
        blocks.sort_by(|a, b| a.item_id.cmp(&b.item_id).then_with(|| a.object_key.cmp(&b.object_key)));
        items.sort_by(|a, b| a.item_id.cmp(&b.item_id).then_with(|| a.object_key.cmp(&b.object_key)));
        (blocks, items)
    }
}

/// Maps a vanilla 1.8.9 `EntityList` internal name to its localized English display name.
pub fn mob_display_name(entity_key: &str) -> String {
    match entity_key {
        "PigZombie" => "Zombie Pigman".to_string(),
        "LavaSlime" => "Magma Cube".to_string(),
        "MushroomCow" => "Mooshroom".to_string(),
        "Ozelot" => "Ocelot".to_string(),
        "EntityHorse" => "Horse".to_string(),
        "CaveSpider" => "Cave Spider".to_string(),
        "WitherBoss" => "Wither".to_string(),
        "EnderDragon" => "Ender Dragon".to_string(),
        "VillagerGolem" => "Iron Golem".to_string(),
        "SnowMan" => "Snow Golem".to_string(),
        other => other.to_string(),
    }
}

fn classify_object_key(object_key: &str, has_mine_key: bool, has_break_key: bool) -> (u16, bool) {
    // Support legacy numeric IDs (`stat.mineBlock.1`, `stat.useItem.276`).
    if let Ok(num) = object_key.parse::<u16>() {
        return (num, num < 256);
    }
    let short = object_key.strip_prefix("minecraft.").unwrap_or(object_key);
    if let Some((id, is_block)) = known_vanilla_object_id(short) {
        return (id, is_block);
    }
    if has_break_key {
        (256, false)
    } else if has_mine_key {
        (1, true)
    } else {
        (256, false)
    }
}

fn known_vanilla_object_id(short: &str) -> Option<(u16, bool)> {
    Some(match short {
        "stone" => (1, true),
        "grass" => (2, true),
        "dirt" => (3, true),
        "cobblestone" => (4, true),
        "planks" => (5, true),
        "sapling" => (6, true),
        "bedrock" => (7, true),
        "sand" => (12, true),
        "gravel" => (13, true),
        "gold_ore" => (14, true),
        "iron_ore" => (15, true),
        "coal_ore" => (16, true),
        "log" => (17, true),
        "leaves" => (18, true),
        "glass" => (20, true),
        "lapis_ore" => (21, true),
        "wool" => (35, true),
        "gold_block" => (41, true),
        "iron_block" => (42, true),
        "brick_block" => (45, true),
        "tnt" => (46, true),
        "bookshelf" => (47, true),
        "obsidian" => (49, true),
        "torch" => (50, true),
        "chest" => (54, true),
        "diamond_ore" => (56, true),
        "diamond_block" => (57, true),
        "crafting_table" => (58, true),
        "furnace" => (61, true),
        "rail" => (66, true),
        "redstone_ore" => (73, true),
        "netherrack" => (87, true),
        "soul_sand" => (88, true),
        "glowstone" => (89, true),
        "stonebrick" => (98, true),
        "enchanting_table" => (116, true),
        "end_stone" => (121, true),
        "dragon_egg" => (122, true),
        "emerald_ore" => (129, true),
        "ender_chest" => (130, true),
        "beacon" => (138, true),
        "anvil" => (145, true),
        "quartz_ore" => (153, true),
        "hopper" => (154, true),
        "iron_shovel" => (256, false),
        "iron_pickaxe" => (257, false),
        "iron_axe" => (258, false),
        "flint_and_steel" => (259, false),
        "apple" => (260, false),
        "bow" => (261, false),
        "arrow" => (262, false),
        "coal" => (263, false),
        "diamond" => (264, false),
        "iron_ingot" => (265, false),
        "gold_ingot" => (266, false),
        "iron_sword" => (267, false),
        "wooden_sword" => (268, false),
        "wooden_shovel" => (269, false),
        "wooden_pickaxe" => (270, false),
        "wooden_axe" => (271, false),
        "stone_sword" => (272, false),
        "stone_shovel" => (273, false),
        "stone_pickaxe" => (274, false),
        "stone_axe" => (275, false),
        "diamond_sword" => (276, false),
        "diamond_shovel" => (277, false),
        "diamond_pickaxe" => (278, false),
        "diamond_axe" => (279, false),
        "stick" => (280, false),
        "wooden_hoe" => (290, false),
        "wheat" => (296, false),
        "bread" => (297, false),
        "diamond_boots" => (313, false),
        "golden_apple" => (322, false),
        "saddle" => (329, false),
        "leather" => (334, false),
        "book" => (340, false),
        "fishing_rod" => (346, false),
        "cooked_fish" => (350, false),
        "bone" => (352, false),
        "cake" => (354, false),
        "ender_pearl" => (368, false),
        "blaze_rod" => (369, false),
        "ghast_tear" => (370, false),
        "potion" => (373, false),
        "ender_eye" => (381, false),
        "skull" => (397, false),
        "nether_star" => (399, false),
        _ => return None,
    })
}

fn prettify_object_name(object_key: &str) -> String {
    let short = object_key.strip_prefix("minecraft.").unwrap_or(object_key);
    short
        .split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let mut s = first.to_uppercase().to_string();
                    s.push_str(chars.as_str());
                    s
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
