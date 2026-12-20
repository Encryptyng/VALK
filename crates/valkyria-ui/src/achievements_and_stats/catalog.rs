//! All 34 Vanilla 1.8.9 Achievements (`AchievementList.java` + `en_US.lang`)

use super::VANILLA_189_ACHIEVEMENT_COUNT;

/// Complete 1-to-1 definition of a vanilla Minecraft 1.8.9 achievement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AchievementDef {
    /// Full stat identifier sent over the wire in `S37PacketStatistics` (e.g. `"achievement.openInventory"`).
    pub stat_id: &'static str,
    /// Short vanilla key matching `AchievementList` field name (e.g. `"openInventory"`).
    pub key: &'static str,
    /// Horizontal grid column (`Achievement.displayColumn`, stride 24px).
    pub col: i32,
    /// Vertical grid row (`Achievement.displayRow`, stride 24px).
    pub row: i32,
    /// Parent achievement short key (`None` only for `openInventory`).
    pub parent: Option<&'static str>,
    /// `true` for the 10 special achievements rendered with the golden spiky frame (`Achievement.setSpecial()`).
    pub is_special: bool,
    /// `true` for client-independent stats (`openInventory.initIndependentStat()`).
    pub is_independent: bool,
    /// Display icon `(item_id, damage)` matching `Achievement.theItemStack`.
    pub icon: (u16, u16),
    /// Localized English display title (`en_US.lang`).
    pub title: &'static str,
    /// Localized English description (`en_US.lang`; uses default `'E'` for `openInventory`).
    pub description: &'static str,
}

impl AchievementDef {
    /// Returns the parent [`AchievementDef`], if any.
    #[inline]
    pub fn parent_def(&self) -> Option<&'static AchievementDef> {
        self.parent.and_then(achievement_by_key)
    }

    /// Formats the achievement description, substituting the player's inventory keybind for `openInventory`.
    pub fn formatted_description(&self, inventory_key_name: &str) -> String {
        if self.key == "openInventory" {
            let key = if inventory_key_name.is_empty() {
                "E"
            } else {
                inventory_key_name
            };
            format!("Press '{key}' to open your inventory.")
        } else {
            self.description.to_string()
        }
    }
}

/// All 34 vanilla Minecraft 1.8.9 achievements in exact `AchievementList.java` registration order.
pub const VANILLA_189_ACHIEVEMENTS: [AchievementDef; VANILLA_189_ACHIEVEMENT_COUNT] = [
    AchievementDef {
        stat_id: "achievement.openInventory",
        key: "openInventory",
        col: 0,
        row: 0,
        parent: None,
        is_special: false,
        is_independent: true,
        icon: (340, 0), // Items.book
        title: "Taking Inventory",
        description: "Press 'E' to open your inventory.",
    },
    AchievementDef {
        stat_id: "achievement.mineWood",
        key: "mineWood",
        col: 2,
        row: 1,
        parent: Some("openInventory"),
        is_special: false,
        is_independent: false,
        icon: (17, 0), // Blocks.log
        title: "Getting Wood",
        description: "Attack a tree until a block of wood pops out",
    },
    AchievementDef {
        stat_id: "achievement.buildWorkBench",
        key: "buildWorkBench",
        col: 4,
        row: -1,
        parent: Some("mineWood"),
        is_special: false,
        is_independent: false,
        icon: (58, 0), // Blocks.crafting_table
        title: "Benchmarking",
        description: "Craft a workbench with four blocks of planks",
    },
    AchievementDef {
        stat_id: "achievement.buildPickaxe",
        key: "buildPickaxe",
        col: 4,
        row: 2,
        parent: Some("buildWorkBench"),
        is_special: false,
        is_independent: false,
        icon: (270, 0), // Items.wooden_pickaxe
        title: "Time to Mine!",
        description: "Use planks and sticks to make a pickaxe",
    },
    AchievementDef {
        stat_id: "achievement.buildFurnace",
        key: "buildFurnace",
        col: 3,
        row: 4,
        parent: Some("buildPickaxe"),
        is_special: false,
        is_independent: false,
        icon: (61, 0), // Blocks.furnace
        title: "Hot Topic",
        description: "Construct a furnace out of eight stone blocks",
    },
    AchievementDef {
        stat_id: "achievement.acquireIron",
        key: "acquireIron",
        col: 1,
        row: 4,
        parent: Some("buildFurnace"),
        is_special: false,
        is_independent: false,
        icon: (265, 0), // Items.iron_ingot
        title: "Acquire Hardware",
        description: "Smelt an iron ingot",
    },
    AchievementDef {
        stat_id: "achievement.buildHoe",
        key: "buildHoe",
        col: 2,
        row: -3,
        parent: Some("buildWorkBench"),
        is_special: false,
        is_independent: false,
        icon: (290, 0), // Items.wooden_hoe
        title: "Time to Farm!",
        description: "Use planks and sticks to make a hoe",
    },
    AchievementDef {
        stat_id: "achievement.makeBread",
        key: "makeBread",
        col: -1,
        row: -3,
        parent: Some("buildHoe"),
        is_special: false,
        is_independent: false,
        icon: (297, 0), // Items.bread
        title: "Bake Bread",
        description: "Turn wheat into bread",
    },
    AchievementDef {
        stat_id: "achievement.bakeCake",
        key: "bakeCake",
        col: 0,
        row: -5,
        parent: Some("buildHoe"),
        is_special: false,
        is_independent: false,
        icon: (354, 0), // Items.cake
        title: "The Lie",
        description: "Wheat, sugar, milk and eggs!",
    },
    AchievementDef {
        stat_id: "achievement.buildBetterPickaxe",
        key: "buildBetterPickaxe",
        col: 6,
        row: 2,
        parent: Some("buildPickaxe"),
        is_special: false,
        is_independent: false,
        icon: (274, 0), // Items.stone_pickaxe
        title: "Getting an Upgrade",
        description: "Construct a better pickaxe",
    },
    AchievementDef {
        stat_id: "achievement.cookFish",
        key: "cookFish",
        col: 2,
        row: 6,
        parent: Some("buildFurnace"),
        is_special: false,
        is_independent: false,
        icon: (350, 0), // Items.cooked_fish
        title: "Delicious Fish",
        description: "Catch and cook fish!",
    },
    AchievementDef {
        stat_id: "achievement.onARail",
        key: "onARail",
        col: 2,
        row: 3,
        parent: Some("acquireIron"),
        is_special: true,
        is_independent: false,
        icon: (66, 0), // Blocks.rail
        title: "On A Rail",
        description: "Travel by minecart at least 1 km from where you started",
    },
    AchievementDef {
        stat_id: "achievement.buildSword",
        key: "buildSword",
        col: 6,
        row: -1,
        parent: Some("buildWorkBench"),
        is_special: false,
        is_independent: false,
        icon: (268, 0), // Items.wooden_sword
        title: "Time to Strike!",
        description: "Use planks and sticks to make a sword",
    },
    AchievementDef {
        stat_id: "achievement.killEnemy",
        key: "killEnemy",
        col: 8,
        row: -1,
        parent: Some("buildSword"),
        is_special: false,
        is_independent: false,
        icon: (352, 0), // Items.bone
        title: "Monster Hunter",
        description: "Attack and destroy a monster",
    },
    AchievementDef {
        stat_id: "achievement.killCow",
        key: "killCow",
        col: 7,
        row: -3,
        parent: Some("buildSword"),
        is_special: false,
        is_independent: false,
        icon: (334, 0), // Items.leather
        title: "Cow Tipper",
        description: "Harvest some leather",
    },
    AchievementDef {
        stat_id: "achievement.flyPig",
        key: "flyPig",
        col: 9,
        row: -3,
        parent: Some("killCow"),
        is_special: true,
        is_independent: false,
        icon: (329, 0), // Items.saddle
        title: "When Pigs Fly",
        description: "Fly a pig off a cliff",
    },
    AchievementDef {
        stat_id: "achievement.snipeSkeleton",
        key: "snipeSkeleton",
        col: 7,
        row: 0,
        parent: Some("killEnemy"),
        is_special: true,
        is_independent: false,
        icon: (261, 0), // Items.bow
        title: "Sniper Duel",
        description: "Kill a skeleton with an arrow from more than 50 meters",
    },
    AchievementDef {
        stat_id: "achievement.diamonds",
        key: "diamonds",
        col: -1,
        row: 5,
        parent: Some("acquireIron"),
        is_special: false,
        is_independent: false,
        icon: (56, 0), // Blocks.diamond_ore
        title: "DIAMONDS!",
        description: "Acquire diamonds with your iron tools",
    },
    AchievementDef {
        stat_id: "achievement.diamondsToYou",
        key: "diamondsToYou",
        col: -1,
        row: 2,
        parent: Some("diamonds"),
        is_special: false,
        is_independent: false,
        icon: (264, 0), // Items.diamond
        title: "Diamonds to you!",
        description: "Throw diamonds at another player.",
    },
    AchievementDef {
        stat_id: "achievement.portal",
        key: "portal",
        col: -1,
        row: 7,
        parent: Some("diamonds"),
        is_special: false,
        is_independent: false,
        icon: (49, 0), // Blocks.obsidian
        title: "We Need to Go Deeper",
        description: "Build a portal to the Nether",
    },
    AchievementDef {
        stat_id: "achievement.ghast",
        key: "ghast",
        col: -4,
        row: 8,
        parent: Some("portal"),
        is_special: true,
        is_independent: false,
        icon: (370, 0), // Items.ghast_tear
        title: "Return to Sender",
        description: "Destroy a Ghast with a fireball",
    },
    AchievementDef {
        stat_id: "achievement.blazeRod",
        key: "blazeRod",
        col: 0,
        row: 9,
        parent: Some("portal"),
        is_special: false,
        is_independent: false,
        icon: (369, 0), // Items.blaze_rod
        title: "Into Fire",
        description: "Relieve a Blaze of its rod",
    },
    AchievementDef {
        stat_id: "achievement.potion",
        key: "potion",
        col: 2,
        row: 8,
        parent: Some("blazeRod"),
        is_special: false,
        is_independent: false,
        icon: (373, 0), // Items.potionitem
        title: "Local Brewery",
        description: "Brew a potion",
    },
    AchievementDef {
        stat_id: "achievement.theEnd",
        key: "theEnd",
        col: 3,
        row: 10,
        parent: Some("blazeRod"),
        is_special: true,
        is_independent: false,
        icon: (381, 0), // Items.ender_eye
        title: "The End?",
        description: "Locate the End",
    },
    AchievementDef {
        stat_id: "achievement.theEnd2",
        key: "theEnd2",
        col: 4,
        row: 13,
        parent: Some("theEnd"),
        is_special: true,
        is_independent: false,
        icon: (122, 0), // Blocks.dragon_egg
        title: "The End.",
        description: "Defeat the Ender Dragon",
    },
    AchievementDef {
        stat_id: "achievement.enchantments",
        key: "enchantments",
        col: -4,
        row: 4,
        parent: Some("diamonds"),
        is_special: false,
        is_independent: false,
        icon: (116, 0), // Blocks.enchanting_table
        title: "Enchanter",
        description: "Use a book, obsidian and diamonds to construct an enchantment table",
    },
    AchievementDef {
        stat_id: "achievement.overkill",
        key: "overkill",
        col: -4,
        row: 1,
        parent: Some("enchantments"),
        is_special: true,
        is_independent: false,
        icon: (276, 0), // Items.diamond_sword
        title: "Overkill",
        description: "Deal nine hearts of damage in a single hit",
    },
    AchievementDef {
        stat_id: "achievement.bookcase",
        key: "bookcase",
        col: -3,
        row: 6,
        parent: Some("enchantments"),
        is_special: false,
        is_independent: false,
        icon: (47, 0), // Blocks.bookshelf
        title: "Librarian",
        description: "Build some bookshelves to improve your enchantment table",
    },
    AchievementDef {
        stat_id: "achievement.breedCow",
        key: "breedCow",
        col: 7,
        row: -5,
        parent: Some("killCow"),
        is_special: false,
        is_independent: false,
        icon: (296, 0), // Items.wheat
        title: "Repopulation",
        description: "Breed two cows with wheat",
    },
    AchievementDef {
        stat_id: "achievement.spawnWither",
        key: "spawnWither",
        col: 7,
        row: 12,
        parent: Some("theEnd2"),
        is_special: false,
        is_independent: false,
        icon: (397, 1), // new ItemStack(Items.skull, 1, 1) -> Wither Skeleton Skull
        title: "The Beginning?",
        description: "Spawn the Wither",
    },
    AchievementDef {
        stat_id: "achievement.killWither",
        key: "killWither",
        col: 7,
        row: 10,
        parent: Some("spawnWither"),
        is_special: false,
        is_independent: false,
        icon: (399, 0), // Items.nether_star
        title: "The Beginning.",
        description: "Kill the Wither",
    },
    AchievementDef {
        stat_id: "achievement.fullBeacon",
        key: "fullBeacon",
        col: 7,
        row: 8,
        parent: Some("killWither"),
        is_special: true,
        is_independent: false,
        icon: (138, 0), // Blocks.beacon
        title: "Beaconator",
        description: "Create a full beacon",
    },
    AchievementDef {
        stat_id: "achievement.exploreAllBiomes",
        key: "exploreAllBiomes",
        col: 4,
        row: 8,
        parent: Some("theEnd"),
        is_special: true,
        is_independent: false,
        icon: (313, 0), // Items.diamond_boots
        title: "Adventuring Time",
        description: "Discover all biomes",
    },
    AchievementDef {
        stat_id: "achievement.overpowered",
        key: "overpowered",
        col: 6,
        row: 4,
        parent: Some("buildBetterPickaxe"),
        is_special: true,
        is_independent: false,
        icon: (322, 1), // new ItemStack(Items.golden_apple, 1, 1) -> Enchanted Golden Apple
        title: "Overpowered",
        description: "Build a Notch apple",
    },
];

/// Looks up a vanilla 1.8.9 achievement by either short key (`"mineWood"`) or full `stat_id`
/// (`"achievement.mineWood"`).
#[inline]
pub fn achievement_by_key(key_or_stat_id: &str) -> Option<&'static AchievementDef> {
    let key = key_or_stat_id
        .strip_prefix("achievement.")
        .unwrap_or(key_or_stat_id);
    VANILLA_189_ACHIEVEMENTS.iter().find(|a| a.key == key)
}

/// Looks up a vanilla 1.8.9 achievement strictly by wire `stat_id` (`"achievement.<key>"`).
#[inline]
pub fn achievement_by_stat_id(stat_id: &str) -> Option<&'static AchievementDef> {
    VANILLA_189_ACHIEVEMENTS
        .iter()
        .find(|a| a.stat_id == stat_id)
}

/// Returns the index (`0..34`) in [`VANILLA_189_ACHIEVEMENTS`] for a short key or full `stat_id`.
#[cfg(test)]
#[inline]
pub(super) fn achievement_index_by_key(key_or_stat_id: &str) -> Option<usize> {
    let key = key_or_stat_id
        .strip_prefix("achievement.")
        .unwrap_or(key_or_stat_id);
    VANILLA_189_ACHIEVEMENTS.iter().position(|a| a.key == key)
}
