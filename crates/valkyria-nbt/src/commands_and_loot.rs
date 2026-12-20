//! Minecraft 1.8.9 1-to-1 block harvest loot tables, mob death loot & XP drops,
//! and vanilla command + target selector parser.
//!
//! All formulas, drop tables, harvest-level requirements, metadata bitfields,
//! and command syntax rules are verified directly against decompiled vanilla
//! Minecraft 1.8.9 (`net.minecraft.block.Block*`, `net.minecraft.item.Item*`,
//! `net.minecraft.entity.{monster,passive,boss}.*`, `net.minecraft.command.*`).

use std::fmt;

// ============================================================================
// 0. Exact `java.util.Random` 48-bit LCG
// ============================================================================

/// Exact 48-bit Linear Congruential Generator matching `java.util.Random`
/// (backed by canonical [`valkyria_core::JavaLcg`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct JavaRandom(valkyria_core::JavaLcg);

impl JavaRandom {
    /// Creates a new RNG seeded identically to `new java.util.Random(seed)`.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self(valkyria_core::JavaLcg::from_u64(seed))
    }

    /// Equivalent to Java's unbounded, signed Random.nextInt().
    #[inline]
    pub fn next_i32(&mut self) -> i32 {
        self.0.next_i32()
    }

    /// Equivalent to `Random.nextInt(bound)` for `bound > 0`.
    #[inline]
    pub fn next_int(&mut self, bound: u32) -> u32 {
        assert!(bound > 0, "JavaRandom::next_int bound must be positive");
        self.0.next_int(bound as i32) as u32
    }

    /// Equivalent to `MathHelper.getRandomIntegerInRange(rand, min, max)` (inclusive).
    #[inline]
    pub fn next_int_range(&mut self, min: u32, max: u32) -> u32 {
        self.0.next_int_range(min, max)
    }

    /// Equivalent to `Random.nextFloat()` in `[0.0, 1.0)`.
    #[inline]
    pub fn next_float(&mut self) -> f32 {
        self.0.next_float()
    }

    /// Equivalent to `Random.nextDouble()` in `[0.0, 1.0)`.
    #[inline]
    pub fn next_double(&mut self) -> f64 {
        self.0.next_double()
    }

    /// Equivalent to `Random.nextBoolean()`.
    #[inline]
    pub fn next_boolean(&mut self) -> bool {
        self.0.next_boolean()
    }

    /// Marsaglia polar Gaussian draw backed by [`valkyria_core::JavaLcg::next_gaussian_stateless`].
    #[inline]
    pub fn next_gaussian(&mut self) -> f64 {
        self.0.next_gaussian_stateless()
    }
}

// ============================================================================
// Shared Drop Item Representation & Vanilla 1.8.9 Numeric IDs
// ============================================================================

/// A single dropped item stack produced by block harvesting or mob death.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DropItem {
    /// Vanilla 1.8.9 numeric item/block ID.
    pub item_id: i16,
    /// Stack count (`>= 1`).
    pub count: u8,
    /// Item damage / metadata value.
    pub metadata: i16,
}

impl DropItem {
    #[inline]
    pub const fn new(item_id: i16, count: u8, metadata: i16) -> Self {
        Self {
            item_id,
            count,
            metadata,
        }
    }
}

// Vanilla 1.8.9 Block IDs (0..=197)
const BLOCK_AIR: u16 = 0;
const BLOCK_STONE: u16 = 1;
const BLOCK_GRASS: u16 = 2;
const BLOCK_DIRT: u16 = 3;
const BLOCK_COBBLESTONE: u16 = 4;
const BLOCK_PLANKS: u16 = 5;
const BLOCK_SAPLING: u16 = 6;
const BLOCK_BEDROCK: u16 = 7;
const BLOCK_FLOWING_WATER: u16 = 8;
const BLOCK_WATER: u16 = 9;
const BLOCK_FLOWING_LAVA: u16 = 10;
const BLOCK_LAVA: u16 = 11;
const BLOCK_SAND: u16 = 12;
const BLOCK_GRAVEL: u16 = 13;
const BLOCK_GOLD_ORE: u16 = 14;
const BLOCK_IRON_ORE: u16 = 15;
const BLOCK_COAL_ORE: u16 = 16;
const BLOCK_LOG: u16 = 17;
const BLOCK_LEAVES: u16 = 18;
const BLOCK_SPONGE: u16 = 19;
const BLOCK_GLASS: u16 = 20;
const BLOCK_LAPIS_ORE: u16 = 21;
const BLOCK_LAPIS_BLOCK: u16 = 22;
const BLOCK_DISPENSER: u16 = 23;
const BLOCK_SANDSTONE: u16 = 24;
const BLOCK_BED: u16 = 26;
const BLOCK_WEB: u16 = 30;
const BLOCK_TALLGRASS: u16 = 31;
const BLOCK_DEADBUSH: u16 = 32;
const BLOCK_PISTON_HEAD: u16 = 34;
const BLOCK_WOOL: u16 = 35;
const BLOCK_PISTON_EXTENSION: u16 = 36;
const BLOCK_RED_FLOWER: u16 = 38;
const BLOCK_BROWN_MUSHROOM: u16 = 39;
const BLOCK_RED_MUSHROOM: u16 = 40;
const BLOCK_GOLD_BLOCK: u16 = 41;
const BLOCK_IRON_BLOCK: u16 = 42;
const BLOCK_DOUBLE_STONE_SLAB: u16 = 43;
const BLOCK_STONE_SLAB: u16 = 44;
const BLOCK_BRICK_BLOCK: u16 = 45;
const BLOCK_BOOKSHELF: u16 = 47;
const BLOCK_MOSSY_COBBLESTONE: u16 = 48;
const BLOCK_OBSIDIAN: u16 = 49;
const BLOCK_FIRE: u16 = 51;
const BLOCK_MOB_SPAWNER: u16 = 52;
const BLOCK_REDSTONE_WIRE: u16 = 55;
const BLOCK_DIAMOND_ORE: u16 = 56;
const BLOCK_DIAMOND_BLOCK: u16 = 57;
const BLOCK_WHEAT: u16 = 59;
const BLOCK_FARMLAND: u16 = 60;
const BLOCK_FURNACE: u16 = 61;
const BLOCK_LIT_FURNACE: u16 = 62;
const BLOCK_STANDING_SIGN: u16 = 63;
const BLOCK_WOODEN_DOOR: u16 = 64;
const BLOCK_STONE_STAIRS: u16 = 67;
const BLOCK_WALL_SIGN: u16 = 68;
const BLOCK_STONE_PRESSURE_PLATE: u16 = 70;
const BLOCK_IRON_DOOR: u16 = 71;
const BLOCK_REDSTONE_ORE: u16 = 73;
const BLOCK_LIT_REDSTONE_ORE: u16 = 74;
const BLOCK_UNLIT_REDSTONE_TORCH: u16 = 75;
const BLOCK_REDSTONE_TORCH: u16 = 76;
const BLOCK_SNOW_LAYER: u16 = 78;
const BLOCK_ICE: u16 = 79;
const BLOCK_SNOW: u16 = 80;
const BLOCK_CLAY: u16 = 82;
const BLOCK_REEDS: u16 = 83;
const BLOCK_NETHERRACK: u16 = 87;
const BLOCK_GLOWSTONE: u16 = 89;
const BLOCK_PORTAL: u16 = 90;
const BLOCK_CAKE: u16 = 92;
const BLOCK_UNPOWERED_REPEATER: u16 = 93;
const BLOCK_POWERED_REPEATER: u16 = 94;
const BLOCK_STAINED_GLASS: u16 = 95;
const BLOCK_MONSTER_EGG: u16 = 97;
const BLOCK_STONEBRICK: u16 = 98;
const BLOCK_BROWN_MUSHROOM_BLOCK: u16 = 99;
const BLOCK_RED_MUSHROOM_BLOCK: u16 = 100;
const BLOCK_IRON_BARS: u16 = 101;
const BLOCK_GLASS_PANE: u16 = 102;
const BLOCK_MELON_BLOCK: u16 = 103;
const BLOCK_PUMPKIN_STEM: u16 = 104;
const BLOCK_MELON_STEM: u16 = 105;
const BLOCK_VINE: u16 = 106;
const BLOCK_BRICK_STAIRS: u16 = 108;
const BLOCK_STONE_BRICK_STAIRS: u16 = 109;
const BLOCK_MYCELIUM: u16 = 110;
const BLOCK_NETHER_BRICK: u16 = 112;
const BLOCK_NETHER_BRICK_FENCE: u16 = 113;
const BLOCK_NETHER_BRICK_STAIRS: u16 = 114;
const BLOCK_NETHER_WART: u16 = 115;
const BLOCK_ENCHANTING_TABLE: u16 = 116;
const BLOCK_BREWING_STAND: u16 = 117;
const BLOCK_CAULDRON: u16 = 118;
const BLOCK_END_PORTAL: u16 = 119;
const BLOCK_END_PORTAL_FRAME: u16 = 120;
const BLOCK_END_STONE: u16 = 121;
const BLOCK_REDSTONE_LAMP: u16 = 123;
const BLOCK_LIT_REDSTONE_LAMP: u16 = 124;
const BLOCK_DOUBLE_WOODEN_SLAB: u16 = 125;
const BLOCK_WOODEN_SLAB: u16 = 126;
const BLOCK_COCOA: u16 = 127;
const BLOCK_SANDSTONE_STAIRS: u16 = 128;
const BLOCK_EMERALD_ORE: u16 = 129;
const BLOCK_ENDER_CHEST: u16 = 130;
const BLOCK_TRIPWIRE: u16 = 132;
const BLOCK_EMERALD_BLOCK: u16 = 133;
const BLOCK_COMMAND_BLOCK: u16 = 137;
const BLOCK_COBBLESTONE_WALL: u16 = 139;
const BLOCK_FLOWER_POT: u16 = 140;
const BLOCK_CARROTS: u16 = 141;
const BLOCK_POTATOES: u16 = 142;
const BLOCK_SKULL: u16 = 144;
const BLOCK_ANVIL: u16 = 145;
const BLOCK_LIGHT_WEIGHTED_PRESSURE_PLATE: u16 = 147;
const BLOCK_HEAVY_WEIGHTED_PRESSURE_PLATE: u16 = 148;
const BLOCK_UNPOWERED_COMPARATOR: u16 = 149;
const BLOCK_POWERED_COMPARATOR: u16 = 150;
const BLOCK_DAYLIGHT_DETECTOR: u16 = 151;
const BLOCK_REDSTONE_BLOCK: u16 = 152;
const BLOCK_QUARTZ_ORE: u16 = 153;
const BLOCK_HOPPER: u16 = 154;
const BLOCK_QUARTZ_BLOCK: u16 = 155;
const BLOCK_QUARTZ_STAIRS: u16 = 156;
const BLOCK_DROPPER: u16 = 158;
const BLOCK_STAINED_HARDENED_CLAY: u16 = 159;
const BLOCK_STAINED_GLASS_PANE: u16 = 160;
const BLOCK_LEAVES2: u16 = 161;
const BLOCK_LOG2: u16 = 162;
const BLOCK_BARRIER: u16 = 166;
const BLOCK_IRON_TRAPDOOR: u16 = 167;
const BLOCK_PRISMARINE: u16 = 168;
const BLOCK_SEA_LANTERN: u16 = 169;
const BLOCK_CARPET: u16 = 171;
const BLOCK_HARDENED_CLAY: u16 = 172;
const BLOCK_COAL_BLOCK: u16 = 173;
const BLOCK_PACKED_ICE: u16 = 174;
const BLOCK_DOUBLE_PLANT: u16 = 175;
const BLOCK_STANDING_BANNER: u16 = 176;
const BLOCK_WALL_BANNER: u16 = 177;
const BLOCK_DAYLIGHT_DETECTOR_INVERTED: u16 = 178;
const BLOCK_RED_SANDSTONE: u16 = 179;
const BLOCK_RED_SANDSTONE_STAIRS: u16 = 180;
const BLOCK_DOUBLE_STONE_SLAB2: u16 = 181;
const BLOCK_STONE_SLAB2: u16 = 182;
const BLOCK_SPRUCE_DOOR: u16 = 193;
const BLOCK_BIRCH_DOOR: u16 = 194;
const BLOCK_JUNGLE_DOOR: u16 = 195;
const BLOCK_ACACIA_DOOR: u16 = 196;
const BLOCK_DARK_OAK_DOOR: u16 = 197;

// Vanilla 1.8.9 Item IDs (256..=431)
const ITEM_IRON_SHOVEL: i16 = 256;
const ITEM_IRON_PICKAXE: i16 = 257;
const ITEM_APPLE: i16 = 260;
const ITEM_ARROW: i16 = 262;
const ITEM_COAL: i16 = 263;
const ITEM_DIAMOND: i16 = 264;
const ITEM_IRON_INGOT: i16 = 265;
const ITEM_GOLD_INGOT: i16 = 266;
const ITEM_WOODEN_SHOVEL: i16 = 269;
const ITEM_WOODEN_PICKAXE: i16 = 270;
const ITEM_STONE_SHOVEL: i16 = 273;
const ITEM_STONE_PICKAXE: i16 = 274;
#[cfg(test)]
const ITEM_DIAMOND_SWORD: i16 = 276;
const ITEM_DIAMOND_SHOVEL: i16 = 277;
const ITEM_DIAMOND_PICKAXE: i16 = 278;
const ITEM_STICK: i16 = 280;
const ITEM_GOLDEN_SHOVEL: i16 = 284;
const ITEM_GOLDEN_PICKAXE: i16 = 285;
const ITEM_STRING: i16 = 287;
const ITEM_FEATHER: i16 = 288;
const ITEM_GUNPOWDER: i16 = 289;
const ITEM_WHEAT_SEEDS: i16 = 295;
const ITEM_WHEAT: i16 = 296;
const ITEM_FLINT: i16 = 318;
const ITEM_PORKCHOP: i16 = 319;
const ITEM_COOKED_PORKCHOP: i16 = 320;
const ITEM_SIGN: i16 = 323;
const ITEM_WOODEN_DOOR: i16 = 324;
const ITEM_SADDLE: i16 = 329;
const ITEM_IRON_DOOR: i16 = 330;
const ITEM_REDSTONE: i16 = 331;
const ITEM_SNOWBALL: i16 = 332;
const ITEM_LEATHER: i16 = 334;
const ITEM_CLAY_BALL: i16 = 337;
const ITEM_REEDS: i16 = 338;
const ITEM_BOOK: i16 = 340;
const ITEM_SLIME_BALL: i16 = 341;
const ITEM_GLOWSTONE_DUST: i16 = 348;
const ITEM_FISH: i16 = 349;
const ITEM_DYE: i16 = 351;
const ITEM_BONE: i16 = 352;
const ITEM_SUGAR: i16 = 353;
const ITEM_BED: i16 = 355;
const ITEM_REPEATER: i16 = 356;
const ITEM_SHEARS: i16 = 359;
const ITEM_MELON: i16 = 360;
const ITEM_PUMPKIN_SEEDS: i16 = 361;
const ITEM_MELON_SEEDS: i16 = 362;
const ITEM_BEEF: i16 = 363;
const ITEM_COOKED_BEEF: i16 = 364;
const ITEM_CHICKEN: i16 = 365;
const ITEM_COOKED_CHICKEN: i16 = 366;
const ITEM_ROTTEN_FLESH: i16 = 367;
const ITEM_ENDER_PEARL: i16 = 368;
const ITEM_BLAZE_ROD: i16 = 369;
const ITEM_GHAST_TEAR: i16 = 370;
const ITEM_GOLD_NUGGET: i16 = 371;
const ITEM_NETHER_WART: i16 = 372;
const ITEM_GLASS_BOTTLE: i16 = 374;
const ITEM_SPIDER_EYE: i16 = 375;
const ITEM_MAGMA_CREAM: i16 = 378;
const ITEM_BREWING_STAND: i16 = 379;
const ITEM_CAULDRON: i16 = 380;
const ITEM_EMERALD: i16 = 388;
const ITEM_FLOWER_POT: i16 = 390;
const ITEM_CARROT: i16 = 391;
const ITEM_POTATO: i16 = 392;
const ITEM_POISONOUS_POTATO: i16 = 394;
const ITEM_SKULL: i16 = 397;
const ITEM_NETHER_STAR: i16 = 399;
const ITEM_COMPARATOR: i16 = 404;
const ITEM_QUARTZ: i16 = 406;
const ITEM_PRISMARINE_SHARD: i16 = 409;
const ITEM_PRISMARINE_CRYSTALS: i16 = 410;
const ITEM_RABBIT: i16 = 411;
const ITEM_COOKED_RABBIT: i16 = 412;
const ITEM_RABBIT_FOOT: i16 = 414;
const ITEM_RABBIT_HIDE: i16 = 415;
const ITEM_MUTTON: i16 = 423;
const ITEM_COOKED_MUTTON: i16 = 424;
const ITEM_BANNER: i16 = 425;
const ITEM_SPRUCE_DOOR: i16 = 427;
const ITEM_BIRCH_DOOR: i16 = 428;
const ITEM_JUNGLE_DOOR: i16 = 429;
const ITEM_ACACIA_DOOR: i16 = 430;
const ITEM_DARK_OAK_DOOR: i16 = 431;

// ============================================================================
// 1. Exact 1.8.9 Block Harvest Drops
// ============================================================================

/// Context for harvesting a vanilla 1.8.9 block (`0..=197`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockLootContext {
    /// Vanilla 1.8.9 block ID (`0..=197`).
    pub block_id: u16,
    /// Block state metadata (`0..=15`).
    pub metadata: u8,
    /// Equipped tool item ID (`None` for bare hand, e.g. `Some(278)` for diamond pickaxe).
    pub tool_id: Option<i16>,
    /// Whether the tool has Silk Touch (`Enchantment.silkTouch`, id 33).
    pub silk_touch: bool,
    /// Fortune enchantment level (`0..=3` in survival; higher values handled identically to vanilla).
    pub fortune: u8,
    /// Whether shears are used (also automatically true if `tool_id == Some(359)`).
    pub shears: bool,
    /// When `true` (`Explosion.doExplosionB`), bypasses `can_harvest_block` tool-tier gating so
    /// explosions drop Cobblestone, Ores, Bricks, Netherrack, Furnaces, etc.
    pub from_explosion: bool,
}

impl BlockLootContext {
    /// Creates a bare-hand harvest context for `(block_id, metadata)`.
    #[inline]
    pub const fn new(block_id: u16, metadata: u8) -> Self {
        Self {
            block_id,
            metadata,
            tool_id: None,
            silk_touch: false,
            fortune: 0,
            shears: false,
            from_explosion: false,
        }
    }

    #[inline]
    pub const fn with_explosion(mut self, from_explosion: bool) -> Self {
        self.from_explosion = from_explosion;
        self
    }

    #[inline]
    pub const fn with_tool(mut self, tool_id: i16) -> Self {
        self.tool_id = Some(tool_id);
        if tool_id == ITEM_SHEARS {
            self.shears = true;
        }
        self
    }

    #[inline]
    pub const fn with_silk_touch(mut self, silk_touch: bool) -> Self {
        self.silk_touch = silk_touch;
        self
    }

    #[inline]
    pub const fn with_fortune(mut self, fortune: u8) -> Self {
        self.fortune = fortune;
        self
    }

    #[inline]
    pub const fn with_shears(mut self, shears: bool) -> Self {
        self.shears = shears;
        self
    }

    #[inline]
    const fn is_shears(&self) -> bool {
        self.shears || matches!(self.tool_id, Some(ITEM_SHEARS))
    }
}

/// Output of harvesting a block: dropped item stacks and XP orb total.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlockDropResult {
    pub items: Vec<DropItem>,
    pub xp: u32,
}

impl BlockDropResult {
    #[inline]
    pub fn empty() -> Self {
        Self {
            items: Vec::new(),
            xp: 0,
        }
    }

    /// Sums the total count of items matching `item_id` (and optionally `metadata`).
    pub fn total_count(&self, item_id: i16, metadata: Option<i16>) -> u32 {
        self.items
            .iter()
            .filter(|d| d.item_id == item_id && metadata.is_none_or(|m| d.metadata == m))
            .map(|d| d.count as u32)
            .sum()
    }
}

/// Returns the vanilla 1.8.9 pickaxe harvest level (`Item.ToolMaterial.getHarvestLevel()`),
/// or `None` if `tool_id` is not a pickaxe.
///
/// - Wooden (270) / Golden (285) => `Some(0)`
/// - Stone (274) => `Some(1)`
/// - Iron (257) => `Some(2)`
/// - Diamond (278) => `Some(3)`
#[inline]
pub const fn pickaxe_harvest_level(tool_id: Option<i16>) -> Option<u8> {
    match tool_id {
        Some(ITEM_WOODEN_PICKAXE | ITEM_GOLDEN_PICKAXE) => Some(0),
        Some(ITEM_STONE_PICKAXE) => Some(1),
        Some(ITEM_IRON_PICKAXE) => Some(2),
        Some(ITEM_DIAMOND_PICKAXE) => Some(3),
        _ => None,
    }
}

/// Returns `true` if `tool_id` is a vanilla 1.8.9 shovel (`ItemSpade`).
#[inline]
pub const fn is_shovel(tool_id: Option<i16>) -> bool {
    matches!(
        tool_id,
        Some(
            ITEM_IRON_SHOVEL
                | ITEM_WOODEN_SHOVEL
                | ITEM_STONE_SHOVEL
                | ITEM_DIAMOND_SHOVEL
                | ITEM_GOLDEN_SHOVEL
        )
    )
}

/// Returns `true` if `tool_id` is a vanilla 1.8.9 sword (`ItemSword`).
#[inline]
pub const fn is_sword(tool_id: Option<i16>) -> bool {
    match tool_id {
        Some(id) => crate::item_registry::is_sword(id),
        None => false,
    }
}

/// Exact vanilla 1.8.9 `EntityPlayer.canHarvestBlock(Block)` check combining
/// `Material.isToolNotRequired()`, `ItemPickaxe.canHarvestBlock`, `ItemSpade.canHarvestBlock`,
/// `ItemShears.canHarvestBlock`, and `ItemSword.canHarvestBlock`.
pub const fn can_harvest_block(block_id: u16, tool_id: Option<i16>, shears: bool) -> bool {
    let is_shears = shears || matches!(tool_id, Some(ITEM_SHEARS));
    match block_id {
        // Obsidian requires Diamond pickaxe (harvestLevel == 3)
        BLOCK_OBSIDIAN => matches!(pickaxe_harvest_level(tool_id), Some(3)),

        // Diamond, Emerald, Gold, Redstone ores/blocks require Iron+ pickaxe (harvestLevel >= 2)
        BLOCK_DIAMOND_ORE
        | BLOCK_DIAMOND_BLOCK
        | BLOCK_EMERALD_ORE
        | BLOCK_EMERALD_BLOCK
        | BLOCK_GOLD_ORE
        | BLOCK_GOLD_BLOCK
        | BLOCK_REDSTONE_ORE
        | BLOCK_LIT_REDSTONE_ORE => matches!(pickaxe_harvest_level(tool_id), Some(2..=3)),

        // Iron & Lapis ores/blocks require Stone+ pickaxe (harvestLevel >= 1)
        BLOCK_IRON_ORE | BLOCK_IRON_BLOCK | BLOCK_LAPIS_ORE | BLOCK_LAPIS_BLOCK => {
            matches!(pickaxe_harvest_level(tool_id), Some(1..=3))
        }

        // All other Material.rock, Material.iron, and Material.anvil blocks require any pickaxe (harvestLevel >= 0)
        BLOCK_STONE
        | BLOCK_COBBLESTONE
        | BLOCK_BEDROCK
        | BLOCK_COAL_ORE
        | BLOCK_DISPENSER
        | BLOCK_SANDSTONE
        | BLOCK_DOUBLE_STONE_SLAB
        | BLOCK_STONE_SLAB
        | BLOCK_BRICK_BLOCK
        | BLOCK_MOSSY_COBBLESTONE
        | BLOCK_MOB_SPAWNER
        | BLOCK_FURNACE
        | BLOCK_LIT_FURNACE
        | BLOCK_STONE_STAIRS
        | BLOCK_STONE_PRESSURE_PLATE
        | BLOCK_IRON_DOOR
        | BLOCK_NETHERRACK
        | BLOCK_STONEBRICK
        | BLOCK_IRON_BARS
        | BLOCK_BRICK_STAIRS
        | BLOCK_STONE_BRICK_STAIRS
        | BLOCK_NETHER_BRICK
        | BLOCK_NETHER_BRICK_FENCE
        | BLOCK_NETHER_BRICK_STAIRS
        | BLOCK_ENCHANTING_TABLE
        | BLOCK_BREWING_STAND
        | BLOCK_CAULDRON
        | BLOCK_END_PORTAL_FRAME
        | BLOCK_END_STONE
        | BLOCK_SANDSTONE_STAIRS
        | BLOCK_ENDER_CHEST
        | BLOCK_COMMAND_BLOCK
        | BLOCK_COBBLESTONE_WALL
        | BLOCK_ANVIL
        | BLOCK_LIGHT_WEIGHTED_PRESSURE_PLATE
        | BLOCK_HEAVY_WEIGHTED_PRESSURE_PLATE
        | BLOCK_REDSTONE_BLOCK
        | BLOCK_QUARTZ_ORE
        | BLOCK_HOPPER
        | BLOCK_QUARTZ_BLOCK
        | BLOCK_QUARTZ_STAIRS
        | BLOCK_DROPPER
        | BLOCK_STAINED_HARDENED_CLAY
        | BLOCK_IRON_TRAPDOOR
        | BLOCK_PRISMARINE
        | BLOCK_HARDENED_CLAY
        | BLOCK_COAL_BLOCK
        | BLOCK_RED_SANDSTONE
        | BLOCK_RED_SANDSTONE_STAIRS
        | BLOCK_DOUBLE_STONE_SLAB2
        | BLOCK_STONE_SLAB2 => pickaxe_harvest_level(tool_id).is_some(),

        // Material.snow and Material.craftedSnow require a shovel (`ItemSpade`)
        BLOCK_SNOW_LAYER | BLOCK_SNOW => is_shovel(tool_id),

        // Material.web requires Shears or Sword (`ItemShears` / `ItemSword`)
        BLOCK_WEB => is_shears || is_sword(tool_id),

        // Material.barrier requires a tool (and never drops anything)
        BLOCK_BARRIER => false,

        // All other blocks have `Material.isToolNotRequired() == true`
        0..=197 => true,
        _ => false,
    }
}

/// Vanilla `BlockOre.quantityDroppedWithBonus` multiplier for ore drops.
///
/// Exact 1.8.9 formula:
/// ```java
/// if (fortune > 0) {
///     int i = rand.nextInt(fortune + 2) - 1;
///     if (i < 0) i = 0;
///     return baseQty * (i + 1);
/// }
/// ```
#[inline]
fn ore_fortune_quantity(base_qty: u32, fortune: u8, rng: &mut JavaRandom) -> u32 {
    if fortune > 0 {
        let bonus = (rng.next_int((fortune as u32) + 2) as i32) - 1;
        let mult = if bonus < 0 { 1 } else { (bonus as u32) + 1 };
        base_qty * mult
    } else {
        base_qty
    }
}

/// Pushes `count` items into `out`, splitting into stacks of at most 64 if needed.
fn push_item(out: &mut Vec<DropItem>, item_id: i16, mut count: u32, metadata: i16) {
    while count > 0 {
        let take = count.min(64) as u8;
        out.push(DropItem::new(item_id, take, metadata));
        count -= take as u32;
    }
}

/// Computes exact Minecraft 1.8.9 block harvest drops and XP for any vanilla block (`0..=197`).
///
/// Matches `Block.harvestBlock`, `Block.dropBlockAsItemWithChance`,
/// `Block.quantityDroppedWithBonus`, `Block.getItemDropped`, `Block.damageDropped`,
/// `Block.canSilkHarvest`, and `Block.createStackedBlock`.
pub fn compute_block_drops(ctx: &BlockLootContext, rng: &mut JavaRandom) -> BlockDropResult {
    let id = ctx.block_id;
    let meta = ctx.metadata & 0x0F;
    let fortune = ctx.fortune;
    let silk = ctx.silk_touch;
    let shears = ctx.is_shears();

    if id > 197 {
        return BlockDropResult::empty();
    }

    if !ctx.from_explosion && !can_harvest_block(id, ctx.tool_id, shears) {
        return BlockDropResult::empty();
    }

    let mut result = BlockDropResult::empty();

    match id {
        // --- Blocks that NEVER drop items ---
        BLOCK_AIR
        | BLOCK_BEDROCK
        | BLOCK_FLOWING_WATER
        | BLOCK_WATER
        | BLOCK_FLOWING_LAVA
        | BLOCK_LAVA
        | BLOCK_PISTON_HEAD
        | BLOCK_PISTON_EXTENSION
        | BLOCK_FIRE
        | BLOCK_PORTAL
        | BLOCK_CAKE
        | BLOCK_END_PORTAL
        | BLOCK_END_PORTAL_FRAME
        | BLOCK_COMMAND_BLOCK
        | BLOCK_BARRIER => {}

        // --- Mob Spawner (52): no Silk Touch (isBlockContainer), drops 15..=43 XP ---
        BLOCK_MOB_SPAWNER => {
            result.xp = 15 + rng.next_int(15) + rng.next_int(15);
        }

        // --- Stone (1): meta 0 -> Cobblestone (Silk -> Stone:0); meta 1..=6 -> Stone:meta ---
        BLOCK_STONE => {
            if meta == 0 {
                if silk {
                    push_item(&mut result.items, BLOCK_STONE as i16, 1, 0);
                } else {
                    push_item(&mut result.items, BLOCK_COBBLESTONE as i16, 1, 0);
                }
            } else {
                push_item(&mut result.items, BLOCK_STONE as i16, 1, meta as i16);
            }
        }

        // --- Grass (2) & Mycelium (110) -> Dirt:0 (Silk -> self) ---
        BLOCK_GRASS | BLOCK_MYCELIUM => {
            if silk {
                push_item(&mut result.items, id as i16, 1, 0);
            } else {
                push_item(&mut result.items, BLOCK_DIRT as i16, 1, 0);
            }
        }

        // --- Dirt (3): meta 2 (Podzol) -> Dirt:0 unless Silk Touch -> Dirt:2 ---
        BLOCK_DIRT => {
            let drop_meta = if meta == 2 && !silk { 0 } else { meta.min(2) };
            push_item(&mut result.items, BLOCK_DIRT as i16, 1, drop_meta as i16);
        }

        // --- Farmland (60): isFullCube == false, always drops Dirt:0 even with Silk Touch ---
        BLOCK_FARMLAND => {
            push_item(&mut result.items, BLOCK_DIRT as i16, 1, 0);
        }

        // --- Gravel (13): Silk -> Gravel; else Fortune 0..=3 -> 10%, 14.3%, 25%, 100% Flint ---
        BLOCK_GRAVEL => {
            if silk {
                push_item(&mut result.items, BLOCK_GRAVEL as i16, 1, 0);
            } else {
                let f = fortune.min(3) as u32;
                let denom = 10 - f * 3; // 10, 7, 4, 1
                if rng.next_int(denom) == 0 {
                    push_item(&mut result.items, ITEM_FLINT, 1, 0);
                } else {
                    push_item(&mut result.items, BLOCK_GRAVEL as i16, 1, 0);
                }
            }
        }

        // --- Glass (20), Glass Pane (102), Ice (79), Packed Ice (174): Silk only ---
        BLOCK_GLASS | BLOCK_GLASS_PANE | BLOCK_ICE | BLOCK_PACKED_ICE => {
            if silk {
                push_item(&mut result.items, id as i16, 1, 0);
            }
        }

        // --- Stained Glass (95) & Stained Glass Pane (160): Silk only (preserves color) ---
        BLOCK_STAINED_GLASS | BLOCK_STAINED_GLASS_PANE => {
            if silk {
                push_item(&mut result.items, id as i16, 1, meta as i16);
            }
        }

        // --- Coal Ore (16): Silk -> ore; else Coal * fortune + XP 0..=2 ---
        BLOCK_COAL_ORE => {
            if silk {
                push_item(&mut result.items, BLOCK_COAL_ORE as i16, 1, 0);
            } else {
                let qty = ore_fortune_quantity(1, fortune, rng);
                push_item(&mut result.items, ITEM_COAL, qty, 0);
                result.xp = rng.next_int_range(0, 2);
            }
        }

        // --- Diamond Ore (56): Silk -> ore; else Diamond * fortune + XP 3..=7 ---
        BLOCK_DIAMOND_ORE => {
            if silk {
                push_item(&mut result.items, BLOCK_DIAMOND_ORE as i16, 1, 0);
            } else {
                let qty = ore_fortune_quantity(1, fortune, rng);
                push_item(&mut result.items, ITEM_DIAMOND, qty, 0);
                result.xp = rng.next_int_range(3, 7);
            }
        }

        // --- Emerald Ore (129): Silk -> ore; else Emerald * fortune + XP 3..=7 ---
        BLOCK_EMERALD_ORE => {
            if silk {
                push_item(&mut result.items, BLOCK_EMERALD_ORE as i16, 1, 0);
            } else {
                let qty = ore_fortune_quantity(1, fortune, rng);
                push_item(&mut result.items, ITEM_EMERALD, qty, 0);
                result.xp = rng.next_int_range(3, 7);
            }
        }

        // --- Quartz Ore (153): Silk -> ore; else Quartz * fortune + XP 2..=5 ---
        BLOCK_QUARTZ_ORE => {
            if silk {
                push_item(&mut result.items, BLOCK_QUARTZ_ORE as i16, 1, 0);
            } else {
                let qty = ore_fortune_quantity(1, fortune, rng);
                push_item(&mut result.items, ITEM_QUARTZ, qty, 0);
                result.xp = rng.next_int_range(2, 5);
            }
        }

        // --- Lapis Ore (21): Silk -> ore; else (4 + nextInt(5)) * fortune of Dye:4 + XP 2..=5 ---
        BLOCK_LAPIS_ORE => {
            if silk {
                push_item(&mut result.items, BLOCK_LAPIS_ORE as i16, 1, 0);
            } else {
                let qty = if fortune > 0 {
                    // Exact call order in BlockOre.quantityDroppedWithBonus:
                    // first nextInt(fortune + 2) - 1, then quantityDropped(rand)
                    let bonus = (rng.next_int((fortune as u32) + 2) as i32) - 1;
                    let mult = if bonus < 0 { 1 } else { (bonus as u32) + 1 };
                    let base = 4 + rng.next_int(5);
                    base * mult
                } else {
                    4 + rng.next_int(5)
                };
                push_item(&mut result.items, ITEM_DYE, qty, 4);
                result.xp = rng.next_int_range(2, 5);
            }
        }

        // --- Redstone Ore (73) & Lit Redstone Ore (74): Silk -> redstone_ore; else 4..=5 + nextInt(f+1) + XP 1..=5 ---
        BLOCK_REDSTONE_ORE | BLOCK_LIT_REDSTONE_ORE => {
            if silk {
                push_item(&mut result.items, BLOCK_REDSTONE_ORE as i16, 1, 0);
            } else {
                let qty = 4 + rng.next_int(2) + rng.next_int((fortune as u32) + 1);
                push_item(&mut result.items, ITEM_REDSTONE, qty, 0);
                result.xp = 1 + rng.next_int(5);
            }
        }

        // --- Leaves (18: Oak=0, Spruce=1, Birch=2, Jungle=3) & Leaves2 (161: Acacia=0, Dark Oak=1) ---
        BLOCK_LEAVES | BLOCK_LEAVES2 => {
            let variant = if id == BLOCK_LEAVES {
                meta & 3
            } else {
                meta & 1
            };
            if shears || silk {
                push_item(&mut result.items, id as i16, 1, variant as i16);
            } else {
                let mut sapling_chance: i32 = if id == BLOCK_LEAVES && variant == 3 {
                    40 // Jungle leaves have 1/40 base sapling chance
                } else {
                    20
                };
                if fortune > 0 {
                    let shift = (fortune as u32).min(30);
                    sapling_chance -= 2 << shift;
                    if sapling_chance < 10 {
                        sapling_chance = 10;
                    }
                }
                if rng.next_int(sapling_chance as u32) == 0 {
                    let sapling_meta = if id == BLOCK_LEAVES {
                        variant as i16
                    } else {
                        (variant + 4) as i16
                    };
                    push_item(&mut result.items, BLOCK_SAPLING as i16, 1, sapling_meta);
                }

                // Oak (leaves:0) and Dark Oak (leaves2:1) can drop Apples
                let mut apple_chance: i32 = 200;
                if fortune > 0 {
                    let shift = (fortune as u32).min(30);
                    apple_chance -= 10 << shift;
                    if apple_chance < 40 {
                        apple_chance = 40;
                    }
                }
                let drops_apples =
                    (id == BLOCK_LEAVES && variant == 0) || (id == BLOCK_LEAVES2 && variant == 1);
                if drops_apples && rng.next_int(apple_chance as u32) == 0 {
                    push_item(&mut result.items, ITEM_APPLE, 1, 0);
                }
            }
        }

        // --- Tall Grass (31): Shears -> self:meta; else 1 + nextInt(fortune*2 + 1) rolls of 1/8 wheat_seeds ---
        BLOCK_TALLGRASS => {
            if shears {
                push_item(&mut result.items, BLOCK_TALLGRASS as i16, 1, (meta & 3) as i16);
            } else {
                let rolls = 1 + rng.next_int((fortune as u32) * 2 + 1);
                let mut seeds = 0_u32;
                for _ in 0..rolls {
                    if rng.next_int(8) == 0 {
                        seeds += 1;
                    }
                }
                if seeds > 0 {
                    push_item(&mut result.items, ITEM_WHEAT_SEEDS, seeds, 0);
                }
            }
        }

        // --- Dead Bush (32) & Vine (106): Shears -> self; else nothing ---
        BLOCK_DEADBUSH | BLOCK_VINE => {
            if shears {
                push_item(&mut result.items, id as i16, 1, 0);
            }
        }

        // --- Double Plant (175) ---
        BLOCK_DOUBLE_PLANT => {
            let is_upper = (meta & 8) != 0;
            if !is_upper {
                let variant = meta & 7;
                match variant {
                    // Double Tallgrass (2)
                    2 => {
                        if shears {
                            push_item(&mut result.items, BLOCK_TALLGRASS as i16, 2, 1);
                        } else if rng.next_int(8) == 0 {
                            push_item(&mut result.items, ITEM_WHEAT_SEEDS, 1, 0);
                        }
                    }
                    // Large Fern (3)
                    3 => {
                        if shears {
                            push_item(&mut result.items, BLOCK_TALLGRASS as i16, 2, 2);
                        }
                    }
                    // Sunflower (0), Lilac (1), Rose Bush (4), Peony (5)
                    _ => {
                        push_item(&mut result.items, BLOCK_DOUBLE_PLANT as i16, 1, variant as i16);
                    }
                }
            }
        }

        // --- Cobweb (30): Silk -> Web; else String (requires shears or sword) ---
        BLOCK_WEB => {
            if silk {
                push_item(&mut result.items, BLOCK_WEB as i16, 1, 0);
            } else {
                push_item(&mut result.items, ITEM_STRING, 1, 0);
            }
        }

        // --- Crops: Wheat (59), Carrots (141), Potatoes (142) ---
        BLOCK_WHEAT => {
            let age = (meta & 7) as u32;
            if age == 7 {
                push_item(&mut result.items, ITEM_WHEAT, 1, 0);
                let mut seeds = 0_u32;
                for _ in 0..(3 + fortune as u32) {
                    if rng.next_int(15) <= age {
                        seeds += 1;
                    }
                }
                if seeds > 0 {
                    push_item(&mut result.items, ITEM_WHEAT_SEEDS, seeds, 0);
                }
            } else {
                push_item(&mut result.items, ITEM_WHEAT_SEEDS, 1, 0);
            }
        }
        BLOCK_CARROTS => {
            let age = (meta & 7) as u32;
            let mut count = 1_u32;
            if age >= 7 {
                for _ in 0..(3 + fortune as u32) {
                    if rng.next_int(15) <= age {
                        count += 1;
                    }
                }
            }
            push_item(&mut result.items, ITEM_CARROT, count, 0);
        }
        BLOCK_POTATOES => {
            let age = (meta & 7) as u32;
            let mut count = 1_u32;
            if age >= 7 {
                for _ in 0..(3 + fortune as u32) {
                    if rng.next_int(15) <= age {
                        count += 1;
                    }
                }
            }
            push_item(&mut result.items, ITEM_POTATO, count, 0);
            if age >= 7 && rng.next_int(50) == 0 {
                push_item(&mut result.items, ITEM_POISONOUS_POTATO, 1, 0);
            }
        }

        // --- Nether Wart (115): age >= 3 -> 2..=4 + (0..=fortune if f>0); else 1 ---
        BLOCK_NETHER_WART => {
            let age = meta & 3;
            let mut qty = 1_u32;
            if age >= 3 {
                qty = 2 + rng.next_int(3);
                if fortune > 0 {
                    qty += rng.next_int((fortune as u32) + 1);
                }
            }
            push_item(&mut result.items, ITEM_NETHER_WART, qty, 0);
        }

        // --- Melon Block (103): Silk -> Melon Block; else min(9, 3 + nextInt(5) + nextInt(1 + fortune)) ---
        BLOCK_MELON_BLOCK => {
            if silk {
                push_item(&mut result.items, BLOCK_MELON_BLOCK as i16, 1, 0);
            } else {
                let qty = (3 + rng.next_int(5) + rng.next_int(1 + fortune as u32)).min(9);
                push_item(&mut result.items, ITEM_MELON, qty, 0);
            }
        }

        // --- Pumpkin Stem (104) & Melon Stem (105): 3 rolls of nextInt(15) <= age ---
        BLOCK_PUMPKIN_STEM | BLOCK_MELON_STEM => {
            let age = (meta & 7) as u32;
            let seed_id = if id == BLOCK_PUMPKIN_STEM {
                ITEM_PUMPKIN_SEEDS
            } else {
                ITEM_MELON_SEEDS
            };
            let mut count = 0_u32;
            for _ in 0..3 {
                if rng.next_int(15) <= age {
                    count += 1;
                }
            }
            if count > 0 {
                push_item(&mut result.items, seed_id, count, 0);
            }
        }

        // --- Cocoa (127): age = (meta >> 2) & 3; age >= 2 -> 3 cocoa beans (dye:3), else 1 ---
        BLOCK_COCOA => {
            let age = (meta >> 2) & 3;
            let qty = if age >= 2 { 3 } else { 1 };
            push_item(&mut result.items, ITEM_DYE, qty, 3);
        }

        // --- Glowstone (89): Silk -> Glowstone; else clamp(2 + nextInt(3) + nextInt(f+1), 1, 4) ---
        BLOCK_GLOWSTONE => {
            if silk {
                push_item(&mut result.items, BLOCK_GLOWSTONE as i16, 1, 0);
            } else {
                let qty = (2 + rng.next_int(3) + rng.next_int((fortune as u32) + 1)).clamp(1, 4);
                push_item(&mut result.items, ITEM_GLOWSTONE_DUST, qty, 0);
            }
        }

        // --- Sea Lantern (169): Silk -> Sea Lantern; else clamp(2 + nextInt(2) + nextInt(f+1), 1, 5) ---
        BLOCK_SEA_LANTERN => {
            if silk {
                push_item(&mut result.items, BLOCK_SEA_LANTERN as i16, 1, 0);
            } else {
                let qty = (2 + rng.next_int(2) + rng.next_int((fortune as u32) + 1)).clamp(1, 5);
                push_item(&mut result.items, ITEM_PRISMARINE_CRYSTALS, qty, 0);
            }
        }

        // --- Bookshelf (47): Silk -> Bookshelf; else 3 Books ---
        BLOCK_BOOKSHELF => {
            if silk {
                push_item(&mut result.items, BLOCK_BOOKSHELF as i16, 1, 0);
            } else {
                push_item(&mut result.items, ITEM_BOOK, 3, 0);
            }
        }

        // --- Clay (82): Silk -> Clay; else 4 Clay Balls ---
        BLOCK_CLAY => {
            if silk {
                push_item(&mut result.items, BLOCK_CLAY as i16, 1, 0);
            } else {
                push_item(&mut result.items, ITEM_CLAY_BALL, 4, 0);
            }
        }

        // --- Snow Layer (78): `BlockSnow.java:105, 130`: `LAYERS = (meta & 7) + 1` (`1..=8`),
        //     `harvestBlock` drops `LAYERS + 1` = `(meta & 7) + 2` (`2..=9`) snowballs, requires shovel, no Silk Touch ---
        BLOCK_SNOW_LAYER => {
            let layers = ((meta & 7) + 1) as u32;
            push_item(&mut result.items, ITEM_SNOWBALL, layers + 1, 0);
        }

        // --- Snow Block (80): Silk -> Snow Block; else 4 Snowballs (requires shovel) ---
        BLOCK_SNOW => {
            if silk {
                push_item(&mut result.items, BLOCK_SNOW as i16, 1, 0);
            } else {
                push_item(&mut result.items, ITEM_SNOWBALL, 4, 0);
            }
        }

        // --- Double Slabs (43, 125, 181): 2 single slabs (no Silk Touch in 1.8.9) ---
        BLOCK_DOUBLE_STONE_SLAB => {
            push_item(&mut result.items, BLOCK_STONE_SLAB as i16, 2, (meta & 7) as i16);
        }
        BLOCK_DOUBLE_WOODEN_SLAB => {
            push_item(&mut result.items, BLOCK_WOODEN_SLAB as i16, 2, (meta & 7) as i16);
        }
        BLOCK_DOUBLE_STONE_SLAB2 => {
            push_item(&mut result.items, BLOCK_STONE_SLAB2 as i16, 2, (meta & 7) as i16);
        }

        // --- Single Slabs (44, 126, 182): 1 slab preserving variant (`meta & 7`) ---
        BLOCK_STONE_SLAB | BLOCK_WOODEN_SLAB | BLOCK_STONE_SLAB2 => {
            push_item(&mut result.items, id as i16, 1, (meta & 7) as i16);
        }

        // --- Ender Chest (130): Silk -> Ender Chest; else 8 Obsidian ---
        BLOCK_ENDER_CHEST => {
            if silk {
                push_item(&mut result.items, BLOCK_ENDER_CHEST as i16, 1, 0);
            } else {
                push_item(&mut result.items, BLOCK_OBSIDIAN as i16, 8, 0);
            }
        }

        // --- Huge Mushroom Blocks (99, 100): Silk -> self; else max(0, nextInt(10) - 7) small mushrooms ---
        BLOCK_BROWN_MUSHROOM_BLOCK | BLOCK_RED_MUSHROOM_BLOCK => {
            if silk {
                push_item(&mut result.items, id as i16, 1, 0);
            } else {
                let small_id = if id == BLOCK_BROWN_MUSHROOM_BLOCK {
                    BLOCK_BROWN_MUSHROOM as i16
                } else {
                    BLOCK_RED_MUSHROOM as i16
                };
                let roll = (rng.next_int(10) as i32) - 7;
                if roll > 0 {
                    push_item(&mut result.items, small_id, roll as u32, 0);
                }
            }
        }

        // --- Monster Egg / Silverfish Stone (97): Silk -> disguised stone block; else nothing ---
        BLOCK_MONSTER_EGG => {
            if silk {
                let (drop_id, drop_meta) = match meta {
                    1 => (BLOCK_COBBLESTONE as i16, 0),
                    2 => (BLOCK_STONEBRICK as i16, 0),
                    3 => (BLOCK_STONEBRICK as i16, 1),
                    4 => (BLOCK_STONEBRICK as i16, 2),
                    5 => (BLOCK_STONEBRICK as i16, 3),
                    _ => (BLOCK_STONE as i16, 0),
                };
                push_item(&mut result.items, drop_id, 1, drop_meta);
            }
        }

        // --- Blocks that drop a dedicated Item instead of a BlockItem ---
        BLOCK_BED => {
            // Only foot part (bit 3 == 0) drops bed item
            if (meta & 8) == 0 {
                push_item(&mut result.items, ITEM_BED, 1, 0);
            }
        }
        BLOCK_REDSTONE_WIRE => push_item(&mut result.items, ITEM_REDSTONE, 1, 0),
        BLOCK_LIT_FURNACE => push_item(&mut result.items, BLOCK_FURNACE as i16, 1, 0),
        BLOCK_STANDING_SIGN | BLOCK_WALL_SIGN => push_item(&mut result.items, ITEM_SIGN, 1, 0),
        BLOCK_WOODEN_DOOR => {
            if (meta & 8) == 0 {
                push_item(&mut result.items, ITEM_WOODEN_DOOR, 1, 0);
            }
        }
        BLOCK_IRON_DOOR => {
            if (meta & 8) == 0 {
                push_item(&mut result.items, ITEM_IRON_DOOR, 1, 0);
            }
        }
        BLOCK_SPRUCE_DOOR => {
            if (meta & 8) == 0 {
                push_item(&mut result.items, ITEM_SPRUCE_DOOR, 1, 0);
            }
        }
        BLOCK_BIRCH_DOOR => {
            if (meta & 8) == 0 {
                push_item(&mut result.items, ITEM_BIRCH_DOOR, 1, 0);
            }
        }
        BLOCK_JUNGLE_DOOR => {
            if (meta & 8) == 0 {
                push_item(&mut result.items, ITEM_JUNGLE_DOOR, 1, 0);
            }
        }
        BLOCK_ACACIA_DOOR => {
            if (meta & 8) == 0 {
                push_item(&mut result.items, ITEM_ACACIA_DOOR, 1, 0);
            }
        }
        BLOCK_DARK_OAK_DOOR => {
            if (meta & 8) == 0 {
                push_item(&mut result.items, ITEM_DARK_OAK_DOOR, 1, 0);
            }
        }
        BLOCK_UNLIT_REDSTONE_TORCH => {
            push_item(&mut result.items, BLOCK_REDSTONE_TORCH as i16, 1, 0);
        }
        BLOCK_REEDS => push_item(&mut result.items, ITEM_REEDS, 1, 0),
        BLOCK_UNPOWERED_REPEATER | BLOCK_POWERED_REPEATER => {
            push_item(&mut result.items, ITEM_REPEATER, 1, 0);
        }
        BLOCK_BREWING_STAND => push_item(&mut result.items, ITEM_BREWING_STAND, 1, 0),
        BLOCK_CAULDRON => push_item(&mut result.items, ITEM_CAULDRON, 1, 0),
        BLOCK_LIT_REDSTONE_LAMP => {
            push_item(&mut result.items, BLOCK_REDSTONE_LAMP as i16, 1, 0);
        }
        BLOCK_TRIPWIRE => push_item(&mut result.items, ITEM_STRING, 1, 0),
        BLOCK_FLOWER_POT => push_item(&mut result.items, ITEM_FLOWER_POT, 1, 0),
        BLOCK_SKULL => push_item(&mut result.items, ITEM_SKULL, 1, 0),
        BLOCK_UNPOWERED_COMPARATOR | BLOCK_POWERED_COMPARATOR => {
            push_item(&mut result.items, ITEM_COMPARATOR, 1, 0);
        }
        BLOCK_STANDING_BANNER | BLOCK_WALL_BANNER => {
            push_item(&mut result.items, ITEM_BANNER, 1, 0);
        }
        BLOCK_DAYLIGHT_DETECTOR_INVERTED => {
            push_item(&mut result.items, BLOCK_DAYLIGHT_DETECTOR as i16, 1, 0);
        }

        // --- Blocks that drop themselves while preserving specific metadata bits ---
        BLOCK_PLANKS | BLOCK_SAPLING => {
            push_item(&mut result.items, id as i16, 1, (meta & 7) as i16);
        }
        BLOCK_SAND | BLOCK_SPONGE | BLOCK_COBBLESTONE_WALL => {
            push_item(&mut result.items, id as i16, 1, (meta & 1) as i16);
        }
        BLOCK_LOG | BLOCK_SANDSTONE | BLOCK_STONEBRICK | BLOCK_PRISMARINE | BLOCK_RED_SANDSTONE => {
            push_item(&mut result.items, id as i16, 1, (meta & 3) as i16);
        }
        BLOCK_LOG2 => {
            push_item(&mut result.items, id as i16, 1, (meta & 1) as i16);
        }
        BLOCK_WOOL | BLOCK_RED_FLOWER | BLOCK_STAINED_HARDENED_CLAY | BLOCK_CARPET => {
            push_item(&mut result.items, id as i16, 1, meta as i16);
        }
        BLOCK_ANVIL => {
            let damage = (meta >> 2) & 3;
            push_item(&mut result.items, BLOCK_ANVIL as i16, 1, damage.min(2) as i16);
        }
        BLOCK_QUARTZ_BLOCK => {
            // LINES_X (3) and LINES_Z (4) drop as LINES_Y (2)
            let drop_meta = match meta {
                0 => 0,
                1 => 1,
                _ => 2,
            };
            push_item(&mut result.items, BLOCK_QUARTZ_BLOCK as i16, 1, drop_meta);
        }

        // --- All remaining standard blocks (0..=197): drop 1 of self with metadata 0 ---
        _ => {
            push_item(&mut result.items, id as i16, 1, 0);
        }
    }

    result
}

// ============================================================================
// 2. Exact 1.8.9 Mob Loot & XP Drops
// ============================================================================

/// Vanilla 1.8.9 mob types with exact `dropFewItems`, `addRandomDrop`, and XP formulas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MobKind {
    // Hostile mobs
    Giant,
    Zombie,
    Skeleton,
    Creeper,
    Spider,
    CaveSpider,
    Enderman,
    Blaze,
    Ghast,
    Slime,
    MagmaCube,
    Witch,
    WitherSkeleton,
    ZombiePigman,
    Guardian,
    ElderGuardian,
    Silverfish,
    Endermite,
    // Passive & neutral mobs
    Pig,
    Cow,
    Mooshroom,
    Sheep,
    Chicken,
    Squid,
    Rabbit,
    IronGolem,
    SnowGolem,
    Horse,
    Bat,
    Villager,
    Wolf,
    Ocelot,
    // Bosses
    Wither,
    EnderDragon,
}

/// Context for computing mob death loot & experience drops in vanilla 1.8.9.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MobLootContext {
    /// Mob species.
    pub mob: MobKind,
    /// Looting enchantment level (`0..=3` in survival).
    pub looting: u8,
    /// Whether the mob was burning on death (e.g. Fire Aspect, Flame, lava) -> cooked meat.
    pub on_fire: bool,
    /// Whether the mob was recently damaged/killed by a player (`recentlyHit > 0`).
    pub killed_by_player: bool,
    /// Slime / Magma Cube size (`1` = tiny, `2` = small, `4` = large).
    pub slime_size: u8,
    /// Sheep wool color metadata (`0..=15`, default `0` = white).
    pub sheep_color: u8,
    /// Whether the sheep was already sheared.
    pub sheep_sheared: bool,
    /// Whether the pig was wearing a saddle.
    pub pig_saddled: bool,
    /// Whether the mob is a baby (baby animals drop no loot/XP; baby zombies drop 12 XP).
    pub is_baby: bool,
}

impl MobLootContext {
    /// Creates a default player-kill context for `mob`.
    #[inline]
    pub const fn new(mob: MobKind) -> Self {
        let default_slime_size = match mob {
            MobKind::MagmaCube => 2,
            _ => 1,
        };
        Self {
            mob,
            looting: 0,
            on_fire: false,
            killed_by_player: true,
            slime_size: default_slime_size,
            sheep_color: 0,
            sheep_sheared: false,
            pig_saddled: false,
            is_baby: false,
        }
    }

    #[inline]
    pub const fn with_looting(mut self, looting: u8) -> Self {
        self.looting = looting;
        self
    }

    #[inline]
    pub const fn with_fire(mut self, on_fire: bool) -> Self {
        self.on_fire = on_fire;
        self
    }

    #[inline]
    pub const fn with_killed_by_player(mut self, killed_by_player: bool) -> Self {
        self.killed_by_player = killed_by_player;
        self
    }

    #[inline]
    pub const fn with_slime_size(mut self, size: u8) -> Self {
        self.slime_size = size;
        self
    }

    #[inline]
    pub const fn with_sheep_color(mut self, color: u8, sheared: bool) -> Self {
        self.sheep_color = color & 0x0F;
        self.sheep_sheared = sheared;
        self
    }

    #[inline]
    pub const fn with_pig_saddled(mut self, saddled: bool) -> Self {
        self.pig_saddled = saddled;
        self
    }

    #[inline]
    pub const fn with_baby(mut self, is_baby: bool) -> Self {
        self.is_baby = is_baby;
        self
    }
}

/// Output of a mob death: dropped item stacks and experience orb total.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MobDropResult {
    pub items: Vec<DropItem>,
    pub xp: u32,
}

impl MobDropResult {
    #[inline]
    pub fn empty() -> Self {
        Self {
            items: Vec::new(),
            xp: 0,
        }
    }

    /// Sums the total count of items matching `item_id` (and optionally `metadata`).
    pub fn total_count(&self, item_id: i16, metadata: Option<i16>) -> u32 {
        self.items
            .iter()
            .filter(|d| d.item_id == item_id && metadata.is_none_or(|m| d.metadata == m))
            .map(|d| d.count as u32)
            .sum()
    }
}

/// Default `EntityLiving.dropFewItems` formula: `nextInt(3) + (nextInt(looting + 1) if looting > 0)`.
#[inline]
fn default_entity_living_qty(looting: u8, rng: &mut JavaRandom) -> u32 {
    let mut qty = rng.next_int(3);
    if looting > 0 {
        qty += rng.next_int((looting as u32) + 1);
    }
    qty
}

/// Vanilla `EntityLivingBase.onDeath` rare drop roll (`addRandomDrop`):
/// `recentlyHit > 0 && rand.nextFloat() < 0.025F + looting * 0.01F`.
#[inline]
fn roll_rare_drop(killed_by_player: bool, looting: u8, rng: &mut JavaRandom) -> bool {
    killed_by_player && rng.next_float() < (0.025_f32 + (looting as f32) * 0.01_f32)
}

/// Vanilla 1.8.9 `EntityWitch.witchDrops` 8-element table (stick appears twice).
const WITCH_DROPS: [i16; 8] = [
    ITEM_GLOWSTONE_DUST,
    ITEM_SUGAR,
    ITEM_REDSTONE,
    ITEM_SPIDER_EYE,
    ITEM_GLASS_BOTTLE,
    ITEM_GUNPOWDER,
    ITEM_STICK,
    ITEM_STICK,
];

/// Computes exact Minecraft 1.8.9 mob loot & XP drops (`EntityLivingBase.onDeath`,
/// `dropFewItems`, `addRandomDrop`, and `getExperiencePoints`).
pub fn compute_mob_drops(ctx: &MobLootContext, rng: &mut JavaRandom) -> MobDropResult {
    let looting = ctx.looting as u32;
    let mut result = MobDropResult::empty();

    // Baby passive animals do not drop loot or XP (`EntityAgeable.isChild()` -> `!canDropLoot()`).
    let is_passive_ageable = matches!(
        ctx.mob,
        MobKind::Pig
            | MobKind::Cow
            | MobKind::Mooshroom
            | MobKind::Sheep
            | MobKind::Chicken
            | MobKind::Rabbit
            | MobKind::Horse
            | MobKind::Villager
            | MobKind::Wolf
            | MobKind::Ocelot
    );
    if ctx.is_baby && is_passive_ageable {
        return result;
    }

    match ctx.mob {
        MobKind::Giant => {
            // EntityGiantZombie extends EntityMob: drops 0 items and 5 XP when killed by a player.
            if ctx.killed_by_player {
                result.xp = 5;
            }
        }

        MobKind::Zombie => {
            let flesh = default_entity_living_qty(ctx.looting, rng);
            if flesh > 0 {
                push_item(&mut result.items, ITEM_ROTTEN_FLESH, flesh, 0);
            }
            if roll_rare_drop(ctx.killed_by_player, ctx.looting, rng) {
                let rare = match rng.next_int(3) {
                    0 => ITEM_IRON_INGOT,
                    1 => ITEM_CARROT,
                    _ => ITEM_POTATO,
                };
                push_item(&mut result.items, rare, 1, 0);
            }
            if ctx.killed_by_player {
                result.xp = if ctx.is_baby { 12 } else { 5 };
            }
        }

        MobKind::ZombiePigman => {
            let flesh = rng.next_int(2 + looting);
            if flesh > 0 {
                push_item(&mut result.items, ITEM_ROTTEN_FLESH, flesh, 0);
            }
            let nuggets = rng.next_int(2 + looting);
            if nuggets > 0 {
                push_item(&mut result.items, ITEM_GOLD_NUGGET, nuggets, 0);
            }
            if roll_rare_drop(ctx.killed_by_player, ctx.looting, rng) {
                push_item(&mut result.items, ITEM_GOLD_INGOT, 1, 0);
            }
            if ctx.killed_by_player {
                result.xp = if ctx.is_baby { 12 } else { 5 };
            }
        }

        MobKind::Skeleton => {
            let arrows = rng.next_int(3 + looting);
            if arrows > 0 {
                push_item(&mut result.items, ITEM_ARROW, arrows, 0);
            }
            let bones = rng.next_int(3 + looting);
            if bones > 0 {
                push_item(&mut result.items, ITEM_BONE, bones, 0);
            }
            if ctx.killed_by_player {
                result.xp = 5;
            }
        }

        MobKind::WitherSkeleton => {
            let coal_roll = (rng.next_int(3 + looting) as i32) - 1;
            if coal_roll > 0 {
                push_item(&mut result.items, ITEM_COAL, coal_roll as u32, 0);
            }
            let bones = rng.next_int(3 + looting);
            if bones > 0 {
                push_item(&mut result.items, ITEM_BONE, bones, 0);
            }
            if roll_rare_drop(ctx.killed_by_player, ctx.looting, rng) {
                // Wither Skeleton Skull = skull (397) meta 1
                push_item(&mut result.items, ITEM_SKULL, 1, 1);
            }
            if ctx.killed_by_player {
                result.xp = 5;
            }
        }

        MobKind::Creeper => {
            let gunpowder = default_entity_living_qty(ctx.looting, rng);
            if gunpowder > 0 {
                push_item(&mut result.items, ITEM_GUNPOWDER, gunpowder, 0);
            }
            if ctx.killed_by_player {
                result.xp = 5;
            }
        }

        MobKind::Spider | MobKind::CaveSpider => {
            let string = default_entity_living_qty(ctx.looting, rng);
            if string > 0 {
                push_item(&mut result.items, ITEM_STRING, string, 0);
            }
            if ctx.killed_by_player
                && (rng.next_int(3) == 0 || rng.next_int(1 + looting) > 0)
            {
                push_item(&mut result.items, ITEM_SPIDER_EYE, 1, 0);
            }
            if ctx.killed_by_player {
                result.xp = 5;
            }
        }

        MobKind::Enderman => {
            let pearls = rng.next_int(2 + looting);
            if pearls > 0 {
                push_item(&mut result.items, ITEM_ENDER_PEARL, pearls, 0);
            }
            if ctx.killed_by_player {
                result.xp = 5;
            }
        }

        MobKind::Blaze => {
            if ctx.killed_by_player {
                let rods = rng.next_int(2 + looting);
                if rods > 0 {
                    push_item(&mut result.items, ITEM_BLAZE_ROD, rods, 0);
                }
                result.xp = 10;
            }
        }

        MobKind::Ghast => {
            let tears = rng.next_int(2) + rng.next_int(1 + looting);
            if tears > 0 {
                push_item(&mut result.items, ITEM_GHAST_TEAR, tears, 0);
            }
            let gunpowder = rng.next_int(3) + rng.next_int(1 + looting);
            if gunpowder > 0 {
                push_item(&mut result.items, ITEM_GUNPOWDER, gunpowder, 0);
            }
            if ctx.killed_by_player {
                result.xp = 5;
            }
        }

        MobKind::Slime => {
            let size = ctx.slime_size.max(1);
            if size == 1 {
                let balls = default_entity_living_qty(ctx.looting, rng);
                if balls > 0 {
                    push_item(&mut result.items, ITEM_SLIME_BALL, balls, 0);
                }
            }
            if ctx.killed_by_player {
                result.xp = size as u32;
            }
        }

        MobKind::MagmaCube => {
            let size = ctx.slime_size.max(1);
            if size > 1 {
                let mut cream = (rng.next_int(4) as i32) - 2;
                if looting > 0 {
                    cream += rng.next_int(looting + 1) as i32;
                }
                if cream > 0 {
                    push_item(&mut result.items, ITEM_MAGMA_CREAM, cream as u32, 0);
                }
            }
            if ctx.killed_by_player {
                result.xp = size as u32;
            }
        }

        MobKind::Witch => {
            let rolls = rng.next_int(3) + 1;
            for _ in 0..rolls {
                let mut qty = rng.next_int(3);
                let item_id = WITCH_DROPS[rng.next_int(WITCH_DROPS.len() as u32) as usize];
                if looting > 0 {
                    qty += rng.next_int(looting + 1);
                }
                if qty > 0 {
                    push_item(&mut result.items, item_id, qty, 0);
                }
            }
            if ctx.killed_by_player {
                result.xp = 5;
            }
        }

        MobKind::Guardian | MobKind::ElderGuardian => {
            let shards = rng.next_int(3) + rng.next_int(looting + 1);
            if shards > 0 {
                push_item(&mut result.items, ITEM_PRISMARINE_SHARD, shards, 0);
            }
            if rng.next_int(3 + looting) > 1 {
                push_item(&mut result.items, ITEM_FISH, 1, 0);
            } else if rng.next_int(3 + looting) > 1 {
                push_item(&mut result.items, ITEM_PRISMARINE_CRYSTALS, 1, 0);
            }
            if ctx.killed_by_player && ctx.mob == MobKind::ElderGuardian {
                // Wet Sponge = sponge (19) meta 1
                push_item(&mut result.items, BLOCK_SPONGE as i16, 1, 1);
            }
            if roll_rare_drop(ctx.killed_by_player, ctx.looting, rng) {
                // WeightedRandomFishable FISH table: cod 60, salmon 25, clownfish 2, pufferfish 13 (total 100)
                let w = rng.next_int(100);
                let fish_meta = if w < 60 {
                    0
                } else if w < 85 {
                    1
                } else if w < 87 {
                    2
                } else {
                    3
                };
                push_item(&mut result.items, ITEM_FISH, 1, fish_meta);
            }
            if ctx.killed_by_player {
                result.xp = 10;
            }
        }

        MobKind::Silverfish => {
            if ctx.killed_by_player {
                result.xp = 5;
            }
        }

        MobKind::Endermite => {
            if ctx.killed_by_player {
                result.xp = 3;
            }
        }

        MobKind::Pig => {
            let meat_qty = rng.next_int(3) + 1 + rng.next_int(1 + looting);
            let meat_id = if ctx.on_fire {
                ITEM_COOKED_PORKCHOP
            } else {
                ITEM_PORKCHOP
            };
            push_item(&mut result.items, meat_id, meat_qty, 0);
            if ctx.pig_saddled {
                push_item(&mut result.items, ITEM_SADDLE, 1, 0);
            }
            if ctx.killed_by_player {
                result.xp = 1 + rng.next_int(3);
            }
        }

        MobKind::Cow | MobKind::Mooshroom => {
            let leather = rng.next_int(3) + rng.next_int(1 + looting);
            if leather > 0 {
                push_item(&mut result.items, ITEM_LEATHER, leather, 0);
            }
            let beef_qty = rng.next_int(3) + 1 + rng.next_int(1 + looting);
            let beef_id = if ctx.on_fire {
                ITEM_COOKED_BEEF
            } else {
                ITEM_BEEF
            };
            push_item(&mut result.items, beef_id, beef_qty, 0);
            if ctx.killed_by_player {
                result.xp = 1 + rng.next_int(3);
            }
        }

        MobKind::Sheep => {
            if !ctx.sheep_sheared {
                push_item(
                    &mut result.items,
                    BLOCK_WOOL as i16,
                    1,
                    (ctx.sheep_color & 0x0F) as i16,
                );
            }
            let mutton_qty = rng.next_int(2) + 1 + rng.next_int(1 + looting);
            let mutton_id = if ctx.on_fire {
                ITEM_COOKED_MUTTON
            } else {
                ITEM_MUTTON
            };
            push_item(&mut result.items, mutton_id, mutton_qty, 0);
            if ctx.killed_by_player {
                result.xp = 1 + rng.next_int(3);
            }
        }

        MobKind::Chicken => {
            let feathers = rng.next_int(3) + rng.next_int(1 + looting);
            if feathers > 0 {
                push_item(&mut result.items, ITEM_FEATHER, feathers, 0);
            }
            let meat_id = if ctx.on_fire {
                ITEM_COOKED_CHICKEN
            } else {
                ITEM_CHICKEN
            };
            push_item(&mut result.items, meat_id, 1, 0);
            if ctx.killed_by_player {
                result.xp = 1 + rng.next_int(3);
            }
        }

        MobKind::Squid => {
            let ink = rng.next_int(3 + looting) + 1;
            push_item(&mut result.items, ITEM_DYE, ink, 0);
            if ctx.killed_by_player {
                result.xp = 1 + rng.next_int(3);
            }
        }

        MobKind::Rabbit => {
            let hide = rng.next_int(2) + rng.next_int(1 + looting);
            if hide > 0 {
                push_item(&mut result.items, ITEM_RABBIT_HIDE, hide, 0);
            }
            let meat_qty = rng.next_int(2);
            if meat_qty > 0 {
                let meat_id = if ctx.on_fire {
                    ITEM_COOKED_RABBIT
                } else {
                    ITEM_RABBIT
                };
                push_item(&mut result.items, meat_id, meat_qty, 0);
            }
            if roll_rare_drop(ctx.killed_by_player, ctx.looting, rng) {
                push_item(&mut result.items, ITEM_RABBIT_FOOT, 1, 0);
            }
            if ctx.killed_by_player {
                result.xp = 1 + rng.next_int(3);
            }
        }

        MobKind::IronGolem => {
            let poppies = rng.next_int(3);
            if poppies > 0 {
                push_item(&mut result.items, BLOCK_RED_FLOWER as i16, poppies, 0);
            }
            let iron = 3 + rng.next_int(3);
            push_item(&mut result.items, ITEM_IRON_INGOT, iron, 0);
            // Iron Golems drop 0 XP in 1.8.9
        }

        MobKind::SnowGolem => {
            let snowballs = rng.next_int(16);
            if snowballs > 0 {
                push_item(&mut result.items, ITEM_SNOWBALL, snowballs, 0);
            }
            // Snow Golems drop 0 XP in 1.8.9
        }

        MobKind::Horse => {
            let leather = default_entity_living_qty(ctx.looting, rng);
            if leather > 0 {
                push_item(&mut result.items, ITEM_LEATHER, leather, 0);
            }
            if ctx.killed_by_player {
                result.xp = 1 + rng.next_int(3);
            }
        }

        MobKind::Wolf | MobKind::Ocelot => {
            if ctx.killed_by_player {
                result.xp = 1 + rng.next_int(3);
            }
        }

        MobKind::Bat | MobKind::Villager => {
            // Drop nothing and 0 XP in 1.8.9
        }

        MobKind::Wither => {
            push_item(&mut result.items, ITEM_NETHER_STAR, 1, 0);
            if ctx.killed_by_player {
                result.xp = 50;
            }
        }

        MobKind::EnderDragon => {
            // EntityDragon.onDeathUpdate drops 10 * 1000 + 2000 = 12000 XP (regardless of killer)
            result.xp = 12_000;
        }
    }

    result
}

// ============================================================================
// 3. Exact 1.8.9 Command & Target Selector Parser
// ============================================================================

/// Error returned when parsing a vanilla 1.8.9 command, coordinate, or target selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandParseError {
    EmptyCommand,
    UnknownCommand(String),
    WrongUsage(&'static str),
    InvalidCoordinate(String),
    InvalidNumber {
        value: String,
        min: Option<i64>,
        max: Option<i64>,
    },
    InvalidSelector(String),
    InvalidArgument {
        field: &'static str,
        value: String,
    },
}

impl fmt::Display for CommandParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCommand => write!(f, "empty command"),
            Self::UnknownCommand(cmd) => write!(f, "unknown command: /{cmd}"),
            Self::WrongUsage(usage) => write!(f, "usage: {usage}"),
            Self::InvalidCoordinate(s) => write!(f, "invalid coordinate: '{s}'"),
            Self::InvalidNumber { value, min, max } => {
                write!(f, "invalid number '{value}'")?;
                if let (Some(lo), Some(hi)) = (min, max) {
                    write!(f, " (expected {lo}..={hi})")?;
                } else if let Some(lo) = min {
                    write!(f, " (expected >= {lo})")?;
                }
                Ok(())
            }
            Self::InvalidSelector(s) => write!(f, "invalid target selector: '{s}'"),
            Self::InvalidArgument { field, value } => {
                write!(f, "invalid {field}: '{value}'")
            }
        }
    }
}

impl std::error::Error for CommandParseError {}

/// Exact vanilla 1.8.9 coordinate specification (`CommandBase.parseCoordinate`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CoordSpec {
    /// Absolute coordinate (e.g. `10`, `-42.5`).
    Absolute(f64),
    /// Relative coordinate offset (e.g. `~` => `0.0`, `~1.5` => `1.5`, `~-3` => `-3.0`).
    Relative(f64),
}

impl CoordSpec {
    /// Parses a coordinate token without block-center adjustment (`centerBlock = false`).
    pub fn parse(token: &str) -> Result<Self, CommandParseError> {
        Self::parse_with_center(token, false)
    }

    /// Parses a coordinate token with optional vanilla 1.8.9 `+0.5` centering
    /// (`CommandBase.parseCoordinate(..., centerBlock)`): if `center_block` is true and the
    /// coordinate is absolute with no decimal point, `+0.5` is added.
    pub fn parse_with_center(token: &str, center_block: bool) -> Result<Self, CommandParseError> {
        if token.is_empty() {
            return Err(CommandParseError::InvalidCoordinate(token.to_string()));
        }
        if let Some(rest) = token.strip_prefix('~') {
            if rest.is_empty() {
                return Ok(Self::Relative(0.0));
            }
            let val: f64 = rest
                .parse()
                .map_err(|_| CommandParseError::InvalidCoordinate(token.to_string()))?;
            if !val.is_finite() {
                return Err(CommandParseError::InvalidCoordinate(token.to_string()));
            }
            Ok(Self::Relative(val))
        } else {
            let has_dot = token.contains('.');
            let mut val: f64 = token
                .parse()
                .map_err(|_| CommandParseError::InvalidCoordinate(token.to_string()))?;
            if !val.is_finite() {
                return Err(CommandParseError::InvalidCoordinate(token.to_string()));
            }
            if center_block && !has_dot {
                val += 0.5;
            }
            Ok(Self::Absolute(val))
        }
    }

    /// Resolves this coordinate relative to `origin`.
    #[inline]
    pub fn resolve(self, origin: f64) -> f64 {
        match self {
            Self::Absolute(v) => v,
            Self::Relative(delta) => origin + delta,
        }
    }

    /// Resolves this coordinate to a block integer coordinate (`floor`).
    #[inline]
    pub fn resolve_block(self, origin: i32) -> i32 {
        self.resolve(origin as f64).floor() as i32
    }

    /// Returns `true` if this is a relative (`~`) coordinate.
    #[inline]
    pub const fn is_relative(self) -> bool {
        matches!(self, Self::Relative(_))
    }
}

/// Vanilla 1.8.9 target selector base variable (`@p`, `@a`, `@r`, `@e`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SelectorKind {
    /// `@p` — nearest player
    NearestPlayer,
    /// `@a` — all players
    AllPlayers,
    /// `@r` — random player (or random entity if `type=` specified)
    RandomPlayer,
    /// `@e` — all entities
    AllEntities,
}

/// Parsed vanilla 1.8.9 target selector (`net.minecraft.command.PlayerSelector`).
///
/// Supports both key-value filters (`[x=,y=,z=,dx=,dy=,dz=,r=,rm=,c=,m=,l=,lm=,rx=,rxm=,ry=,rym=,name=,type=,team=,score_*=]`)
/// and 1.8.9 positional shorthand (`@p[10,64,-20,5]` -> `x=10, y=64, z=-20, r=5`), as well as `!` negation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSelector {
    pub kind: SelectorKind,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub z: Option<i32>,
    pub dx: Option<i32>,
    pub dy: Option<i32>,
    pub dz: Option<i32>,
    pub r: Option<i32>,
    pub rm: Option<i32>,
    pub c: Option<i32>,
    pub m: Option<i32>,
    pub m_negated: bool,
    pub l: Option<i32>,
    pub lm: Option<i32>,
    pub rx: Option<i32>,
    pub rxm: Option<i32>,
    pub ry: Option<i32>,
    pub rym: Option<i32>,
    pub name: Option<String>,
    pub name_negated: bool,
    pub entity_type: Option<String>,
    pub entity_type_negated: bool,
    pub team: Option<String>,
    pub team_negated: bool,
    pub scores: Vec<(String, i32)>,
}

impl TargetSelector {
    /// Creates an empty selector of `kind` with no filters.
    pub const fn new(kind: SelectorKind) -> Self {
        Self {
            kind,
            x: None,
            y: None,
            z: None,
            dx: None,
            dy: None,
            dz: None,
            r: None,
            rm: None,
            c: None,
            m: None,
            m_negated: false,
            l: None,
            lm: None,
            rx: None,
            rxm: None,
            ry: None,
            rym: None,
            name: None,
            name_negated: false,
            entity_type: None,
            entity_type_negated: false,
            team: None,
            team_negated: false,
            scores: Vec::new(),
        }
    }

    /// Parses a vanilla 1.8.9 target selector string (`^@([pare])(?:\[([\w=,!-]*)\])?$`).
    pub fn parse(input: &str) -> Result<Self, CommandParseError> {
        let rest = input
            .strip_prefix('@')
            .ok_or_else(|| CommandParseError::InvalidSelector(input.to_string()))?;
        let mut chars = rest.chars();
        let kind = match chars.next() {
            Some('p') => SelectorKind::NearestPlayer,
            Some('a') => SelectorKind::AllPlayers,
            Some('r') => SelectorKind::RandomPlayer,
            Some('e') => SelectorKind::AllEntities,
            _ => return Err(CommandParseError::InvalidSelector(input.to_string())),
        };
        let mut sel = Self::new(kind);
        let tail = chars.as_str();
        if tail.is_empty() {
            return Ok(sel);
        }
        let inner = tail
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .ok_or_else(|| CommandParseError::InvalidSelector(input.to_string()))?;
        if inner.is_empty() {
            return Ok(sel);
        }

        let mut positional_idx = 0_usize;
        let mut seen_kv = false;
        for part in inner.split(',') {
            if part.is_empty() {
                if !seen_kv {
                    positional_idx += 1;
                }
                continue;
            }
            if let Some((key, raw_val)) = part.split_once('=') {
                seen_kv = true;
                if key.is_empty() {
                    return Err(CommandParseError::InvalidSelector(input.to_string()));
                }
                sel.apply_kv(key, raw_val, input)?;
            } else {
                if seen_kv {
                    return Err(CommandParseError::InvalidSelector(input.to_string()));
                }
                let key = match positional_idx {
                    0 => "x",
                    1 => "y",
                    2 => "z",
                    3 => "r",
                    _ => return Err(CommandParseError::InvalidSelector(input.to_string())),
                };
                positional_idx += 1;
                sel.apply_kv(key, part, input)?;
            }
        }

        Ok(sel)
    }

    fn apply_kv(
        &mut self,
        key: &str,
        raw_val: &str,
        full_input: &str,
    ) -> Result<(), CommandParseError> {
        let parse_i32 = |s: &str| {
            s.parse::<i32>()
                .map_err(|_| CommandParseError::InvalidSelector(full_input.to_string()))
        };
        match key {
            "x" => self.x = Some(parse_i32(raw_val)?),
            "y" => self.y = Some(parse_i32(raw_val)?),
            "z" => self.z = Some(parse_i32(raw_val)?),
            "dx" => self.dx = Some(parse_i32(raw_val)?),
            "dy" => self.dy = Some(parse_i32(raw_val)?),
            "dz" => self.dz = Some(parse_i32(raw_val)?),
            "r" => self.r = Some(parse_i32(raw_val)?),
            "rm" => self.rm = Some(parse_i32(raw_val)?),
            "c" => self.c = Some(parse_i32(raw_val)?),
            "m" => {
                if let Some(stripped) = raw_val.strip_prefix('!') {
                    self.m = Some(parse_i32(stripped)?);
                    self.m_negated = true;
                } else {
                    self.m = Some(parse_i32(raw_val)?);
                    self.m_negated = false;
                }
            }
            "l" => self.l = Some(parse_i32(raw_val)?),
            "lm" => self.lm = Some(parse_i32(raw_val)?),
            "rx" => self.rx = Some(parse_i32(raw_val)?),
            "rxm" => self.rxm = Some(parse_i32(raw_val)?),
            "ry" => self.ry = Some(parse_i32(raw_val)?),
            "rym" => self.rym = Some(parse_i32(raw_val)?),
            "name" => {
                if let Some(stripped) = raw_val.strip_prefix('!') {
                    self.name = Some(stripped.to_string());
                    self.name_negated = true;
                } else {
                    self.name = Some(raw_val.to_string());
                    self.name_negated = false;
                }
            }
            "type" => {
                if let Some(stripped) = raw_val.strip_prefix('!') {
                    self.entity_type = Some(stripped.to_string());
                    self.entity_type_negated = true;
                } else {
                    self.entity_type = Some(raw_val.to_string());
                    self.entity_type_negated = false;
                }
            }
            "team" => {
                if let Some(stripped) = raw_val.strip_prefix('!') {
                    self.team = Some(stripped.to_string());
                    self.team_negated = true;
                } else {
                    self.team = Some(raw_val.to_string());
                    self.team_negated = false;
                }
            }
            other if other.starts_with("score_") && other.len() > "score_".len() => {
                let score_key = other["score_".len()..].to_string();
                let val = parse_i32(raw_val)?;
                self.scores.push((score_key, val));
            }
            // Vanilla 1.8.9 `PlayerSelector.getArgumentMap` stores and silently ignores
            // unknown selector keys rather than rejecting the selector.
            _ => {}
        }
        Ok(())
    }

    /// Mirrors `PlayerSelector.matchesMultiplePlayers`: returns `true` if the selector
    /// can match more than one entity.
    pub fn matches_multiple(&self) -> bool {
        let default_c = match self.kind {
            SelectorKind::AllPlayers | SelectorKind::AllEntities => 0,
            SelectorKind::NearestPlayer | SelectorKind::RandomPlayer => 1,
        };
        self.c.unwrap_or(default_c) != 1
    }
}

/// Target of a command: either a literal player/entity name or a `@...` selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityTarget {
    PlayerName(String),
    Selector(TargetSelector),
}

impl EntityTarget {
    /// Parses a target token as a [`TargetSelector`] if it starts with `@`, otherwise as a player name.
    pub fn parse(token: &str) -> Result<Self, CommandParseError> {
        if token.is_empty() {
            return Err(CommandParseError::InvalidArgument {
                field: "target",
                value: String::new(),
            });
        }
        if token.starts_with('@') {
            Ok(Self::Selector(TargetSelector::parse(token)?))
        } else {
            Ok(Self::PlayerName(token.to_string()))
        }
    }
}

/// Vanilla 1.8.9 `WorldSettings.GameType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GameMode {
    Survival = 0,
    Creative = 1,
    Adventure = 2,
    Spectator = 3,
}

impl GameMode {
    /// Parses a 1.8.9 gamemode argument (`survival|s|0`, `creative|c|1`, `adventure|a|2`, `spectator|sp|3`).
    pub fn parse(token: &str) -> Result<Self, CommandParseError> {
        match token.to_ascii_lowercase().as_str() {
            "survival" | "s" | "0" => Ok(Self::Survival),
            "creative" | "c" | "1" => Ok(Self::Creative),
            "adventure" | "a" | "2" => Ok(Self::Adventure),
            "spectator" | "sp" | "3" => Ok(Self::Spectator),
            _ => Err(CommandParseError::InvalidArgument {
                field: "gamemode",
                value: token.to_string(),
            }),
        }
    }
}

/// Vanilla 1.8.9 `EnumDifficulty`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Difficulty {
    Peaceful = 0,
    Easy = 1,
    Normal = 2,
    Hard = 3,
}

impl Difficulty {
    /// Parses a 1.8.9 difficulty argument (`peaceful|p|0`, `easy|e|1`, `normal|n|2`, `hard|h|3`).
    pub fn parse(token: &str) -> Result<Self, CommandParseError> {
        match token.to_ascii_lowercase().as_str() {
            "peaceful" | "p" | "0" => Ok(Self::Peaceful),
            "easy" | "e" | "1" => Ok(Self::Easy),
            "normal" | "n" | "2" => Ok(Self::Normal),
            "hard" | "h" | "3" => Ok(Self::Hard),
            _ => Err(CommandParseError::InvalidArgument {
                field: "difficulty",
                value: token.to_string(),
            }),
        }
    }
}

/// Vanilla 1.8.9 `/weather` state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WeatherKind {
    Clear,
    Rain,
    Thunder,
}

/// Vanilla 1.8.9 `/time` action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeAction {
    /// `/time set <day|night|ticks>` (`day` => `1000`, `night` => `13000`)
    Set(i32),
    /// `/time add <ticks>`
    Add(i32),
    /// `/time query daytime`
    QueryDaytime,
    /// `/time query gametime`
    QueryGametime,
}

/// Vanilla 1.8.9 `/tp` destination.
#[derive(Debug, Clone, PartialEq)]
pub enum TpDestination {
    Entity(EntityTarget),
    Coords {
        x: CoordSpec,
        y: CoordSpec,
        z: CoordSpec,
        yaw: Option<CoordSpec>,
        pitch: Option<CoordSpec>,
    },
}

/// Vanilla 1.8.9 `/effect` sub-action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectAction {
    Clear,
    Apply {
        effect: String,
        duration_seconds: u32,
        amplifier: u8,
        hide_particles: bool,
    },
}

/// Vanilla 1.8.9 `/setblock` old-block handling mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetBlockHandling {
    Replace,
    Destroy,
    Keep,
}

/// Vanilla 1.8.9 `/fill` old-block handling mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FillHandling {
    Replace {
        filter_block: Option<String>,
        filter_data: Option<i32>,
    },
    Destroy,
    Keep,
    Hollow,
    Outline,
}

/// Vanilla 1.8.9 `/gamerule` action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameRuleAction {
    List,
    Query(String),
    Set { rule: String, value: String },
}

/// All 19 parsed vanilla Minecraft 1.8.9 commands.
#[derive(Debug, Clone, PartialEq)]
pub enum ParsedCommand {
    GameMode {
        mode: GameMode,
        target: Option<EntityTarget>,
    },
    Time {
        action: TimeAction,
    },
    Tp {
        target: Option<EntityTarget>,
        destination: TpDestination,
    },
    Give {
        target: EntityTarget,
        item: String,
        amount: u8,
        data: i32,
        data_tag: Option<String>,
    },
    Weather {
        kind: WeatherKind,
        duration_seconds: Option<u32>,
    },
    Effect {
        target: EntityTarget,
        action: EffectAction,
    },
    Enchant {
        target: EntityTarget,
        enchantment: String,
        level: u8,
    },
    Summon {
        entity_name: String,
        x: Option<CoordSpec>,
        y: Option<CoordSpec>,
        z: Option<CoordSpec>,
        data_tag: Option<String>,
    },
    SetBlock {
        x: CoordSpec,
        y: CoordSpec,
        z: CoordSpec,
        block: String,
        data: u8,
        handling: SetBlockHandling,
        data_tag: Option<String>,
    },
    Fill {
        x1: CoordSpec,
        y1: CoordSpec,
        z1: CoordSpec,
        x2: CoordSpec,
        y2: CoordSpec,
        z2: CoordSpec,
        block: String,
        data: u8,
        handling: FillHandling,
        data_tag: Option<String>,
    },
    Clear {
        target: Option<EntityTarget>,
        item: Option<String>,
        data: Option<i32>,
        max_count: Option<i32>,
        data_tag: Option<String>,
    },
    Kill {
        target: Option<EntityTarget>,
    },
    Seed,
    Say {
        message: String,
    },
    Me {
        action: String,
    },
    Tell {
        target: EntityTarget,
        message: String,
    },
    Xp {
        amount: i32,
        is_levels: bool,
        target: Option<EntityTarget>,
    },
    Difficulty {
        difficulty: Difficulty,
    },
    GameRule {
        action: GameRuleAction,
    },
}

#[cfg(test)]
fn parse_i32_bounds(
    s: &str,
    min: Option<i32>,
    max: Option<i32>,
) -> Result<i32, CommandParseError> {
    let val: i32 = s.parse().map_err(|_| CommandParseError::InvalidNumber {
        value: s.to_string(),
        min: min.map(|v| v as i64),
        max: max.map(|v| v as i64),
    })?;
    if let Some(lo) = min
        && val < lo
    {
        return Err(CommandParseError::InvalidNumber {
            value: s.to_string(),
            min: min.map(|v| v as i64),
            max: max.map(|v| v as i64),
        });
    }
    if let Some(hi) = max
        && val > hi
    {
        return Err(CommandParseError::InvalidNumber {
            value: s.to_string(),
            min: min.map(|v| v as i64),
            max: max.map(|v| v as i64),
        });
    }
    Ok(val)
}

/// Parses a Minecraft 1.8.9 vanilla command string (with or without a leading `/`).
///
/// Supports all 19 core 1.8.9 commands (`/gamemode`, `/time`, `/tp`, `/give`, `/weather`,
/// `/effect`, `/enchant`, `/summon`, `/setblock`, `/fill`, `/clear`, `/kill`, `/seed`,
/// `/say`, `/me`, `/tell` + aliases `/w` and `/msg`, `/xp`, `/difficulty`, `/gamerule`).
#[cfg(test)]
fn parse_vanilla_command(input: &str) -> Result<ParsedCommand, CommandParseError> {
    let trimmed = input.trim();
    let without_slash = trimmed.strip_prefix('/').unwrap_or(trimmed).trim();
    if without_slash.is_empty() {
        return Err(CommandParseError::EmptyCommand);
    }

    let tokens: Vec<&str> = without_slash.split_whitespace().collect();
    let cmd = tokens[0].to_ascii_lowercase();
    let args = &tokens[1..];

    match cmd.as_str() {
        "gamemode" => parse_gamemode(args),
        "time" => parse_time(args),
        "tp" => parse_tp(args),
        "give" => parse_give(args),
        "weather" => parse_weather(args),
        "effect" => parse_effect(args),
        "enchant" => parse_enchant(args),
        "summon" => parse_summon(args),
        "setblock" => parse_setblock(args),
        "fill" => parse_fill(args),
        "clear" => parse_clear(args),
        "kill" => parse_kill(args),
        "seed" => Ok(ParsedCommand::Seed),
        "say" => parse_say(args),
        "me" => parse_me(args),
        "tell" | "w" | "msg" => parse_tell(args),
        "xp" => parse_xp(args),
        "difficulty" => parse_difficulty(args),
        "gamerule" => parse_gamerule(args),
        _ => Err(CommandParseError::UnknownCommand(tokens[0].to_string())),
    }
}

#[cfg(test)]
fn parse_gamemode(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.is_empty() || args.len() > 2 {
        return Err(CommandParseError::WrongUsage("/gamemode <mode> [player]"));
    }
    let mode = GameMode::parse(args[0])?;
    let target = if args.len() == 2 {
        Some(EntityTarget::parse(args[1])?)
    } else {
        None
    };
    Ok(ParsedCommand::GameMode { mode, target })
}

#[cfg(test)]
fn parse_time(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.len() != 2 {
        return Err(CommandParseError::WrongUsage(
            "/time <set|add|query> <value>",
        ));
    }
    let action = match args[0] {
        "set" => {
            let ticks = match args[1] {
                "day" => 1000,
                "night" => 13000,
                other => parse_i32_bounds(other, Some(0), None)?,
            };
            TimeAction::Set(ticks)
        }
        "add" => {
            let ticks = parse_i32_bounds(args[1], Some(0), None)?;
            TimeAction::Add(ticks)
        }
        "query" => match args[1] {
            "daytime" => TimeAction::QueryDaytime,
            "gametime" => TimeAction::QueryGametime,
            _ => {
                return Err(CommandParseError::WrongUsage(
                    "/time query <daytime|gametime>",
                ));
            }
        },
        _ => {
            return Err(CommandParseError::WrongUsage(
                "/time <set|add|query> <value>",
            ));
        }
    };
    Ok(ParsedCommand::Time { action })
}

#[cfg(test)]
fn parse_tp(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    // Exact 1.8.9 CommandTeleport arity rules:
    // 1: <destEntity>
    // 2: <targetEntity> <destEntity>
    // 3: <x> <y> <z>
    // 4: <targetEntity> <x> <y> <z>
    // 5: <x> <y> <z> <yaw> <pitch>
    // 6: <targetEntity> <x> <y> <z> <yaw> <pitch>
    match args.len() {
        1 => Ok(ParsedCommand::Tp {
            target: None,
            destination: TpDestination::Entity(EntityTarget::parse(args[0])?),
        }),
        2 => Ok(ParsedCommand::Tp {
            target: Some(EntityTarget::parse(args[0])?),
            destination: TpDestination::Entity(EntityTarget::parse(args[1])?),
        }),
        3 | 4 | 5 | 6 => {
            let has_target = args.len() == 4 || args.len() == 6;
            let (target, offset) = if has_target {
                (Some(EntityTarget::parse(args[0])?), 1)
            } else {
                (None, 0)
            };
            let x = CoordSpec::parse_with_center(args[offset], true)?;
            let y = CoordSpec::parse_with_center(args[offset + 1], false)?;
            let z = CoordSpec::parse_with_center(args[offset + 2], true)?;
            let (yaw, pitch) = if args.len() > offset + 3 {
                (
                    Some(CoordSpec::parse(args[offset + 3])?),
                    Some(CoordSpec::parse(args[offset + 4])?),
                )
            } else {
                (None, None)
            };
            Ok(ParsedCommand::Tp {
                target,
                destination: TpDestination::Coords {
                    x,
                    y,
                    z,
                    yaw,
                    pitch,
                },
            })
        }
        _ => Err(CommandParseError::WrongUsage(
            "/tp [target player] <destination player> OR /tp [target player] <x> <y> <z> [<y-rot> <x-rot>]",
        )),
    }
}

#[cfg(test)]
fn parse_give(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.len() < 2 {
        return Err(CommandParseError::WrongUsage(
            "/give <player> <item> [amount] [data] [dataTag]",
        ));
    }
    let target = EntityTarget::parse(args[0])?;
    let item = args[1].to_string();
    let amount = if args.len() >= 3 {
        parse_i32_bounds(args[2], Some(1), Some(64))? as u8
    } else {
        1
    };
    let data = if args.len() >= 4 {
        parse_i32_bounds(args[3], None, None)?
    } else {
        0
    };
    let data_tag = if args.len() >= 5 {
        Some(args[4..].join(" "))
    } else {
        None
    };
    Ok(ParsedCommand::Give {
        target,
        item,
        amount,
        data,
        data_tag,
    })
}

#[cfg(test)]
fn parse_weather(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.is_empty() || args.len() > 2 {
        return Err(CommandParseError::WrongUsage(
            "/weather <clear|rain|thunder> [duration in seconds]",
        ));
    }
    let kind = match args[0].to_ascii_lowercase().as_str() {
        "clear" => WeatherKind::Clear,
        "rain" => WeatherKind::Rain,
        "thunder" => WeatherKind::Thunder,
        _ => {
            return Err(CommandParseError::WrongUsage(
                "/weather <clear|rain|thunder> [duration in seconds]",
            ));
        }
    };
    let duration_seconds = if args.len() == 2 {
        Some(parse_i32_bounds(args[1], Some(1), Some(1_000_000))? as u32)
    } else {
        None
    };
    Ok(ParsedCommand::Weather {
        kind,
        duration_seconds,
    })
}

#[cfg(test)]
fn parse_effect(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.len() < 2 {
        return Err(CommandParseError::WrongUsage(
            "/effect <player> <effect|clear> [seconds] [amplifier] [hideParticles]",
        ));
    }
    let target = EntityTarget::parse(args[0])?;
    if args[1] == "clear" {
        return Ok(ParsedCommand::Effect {
            target,
            action: EffectAction::Clear,
        });
    }
    let effect = args[1].to_string();
    let duration_seconds = if args.len() >= 3 {
        parse_i32_bounds(args[2], Some(0), Some(1_000_000))? as u32
    } else {
        30
    };
    let amplifier = if args.len() >= 4 {
        parse_i32_bounds(args[3], Some(0), Some(255))? as u8
    } else {
        0
    };
    let hide_particles = if args.len() >= 5 {
        args[4].eq_ignore_ascii_case("true")
    } else {
        false
    };
    Ok(ParsedCommand::Effect {
        target,
        action: EffectAction::Apply {
            effect,
            duration_seconds,
            amplifier,
            hide_particles,
        },
    })
}

#[cfg(test)]
fn parse_enchant(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.len() < 2 || args.len() > 3 {
        return Err(CommandParseError::WrongUsage(
            "/enchant <player> <enchantment ID> [level]",
        ));
    }
    let target = EntityTarget::parse(args[0])?;
    let enchantment = args[1].to_string();

    // Resolve vanilla 1.8.9 enchantment by numeric ID or resource name (CommandEnchant.java:35-60)
    // to validate level against `1..=ench.max_level()`.
    let stripped = args[1].strip_prefix("minecraft:").unwrap_or(args[1]);
    let resolved_ench = args[1]
        .parse::<i16>()
        .ok()
        .and_then(crate::combat_and_enchants::EnchantmentId::from_id)
        .or_else(|| {
            crate::combat_and_enchants::EnchantmentId::ALL
                .iter()
                .copied()
                .find(|e| e.resource_name().eq_ignore_ascii_case(stripped))
        });

    let Some(ench) = resolved_ench else {
        return Err(CommandParseError::InvalidArgument {
            field: "enchantment",
            value: enchantment,
        });
    };

    let level = if args.len() == 3 {
        parse_i32_bounds(args[2], Some(1), Some(i32::from(ench.max_level())))? as u8
    } else {
        1
    };
    Ok(ParsedCommand::Enchant {
        target,
        enchantment,
        level,
    })
}

#[cfg(test)]
fn parse_summon(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.is_empty() || args.len() == 2 || args.len() == 3 {
        return Err(CommandParseError::WrongUsage(
            "/summon <EntityName> [x] [y] [z] [dataTag]",
        ));
    }
    let entity_name = args[0].to_string();
    let (x, y, z) = if args.len() >= 4 {
        (
            Some(CoordSpec::parse_with_center(args[1], true)?),
            Some(CoordSpec::parse_with_center(args[2], false)?),
            Some(CoordSpec::parse_with_center(args[3], true)?),
        )
    } else {
        (None, None, None)
    };
    let data_tag = if args.len() >= 5 {
        Some(args[4..].join(" "))
    } else {
        None
    };
    Ok(ParsedCommand::Summon {
        entity_name,
        x,
        y,
        z,
        data_tag,
    })
}

#[cfg(test)]
fn parse_setblock(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.len() < 4 {
        return Err(CommandParseError::WrongUsage(
            "/setblock <x> <y> <z> <TileName> [dataValue] [oldBlockHandling] [dataTag]",
        ));
    }
    let x = CoordSpec::parse(args[0])?;
    let y = CoordSpec::parse(args[1])?;
    let z = CoordSpec::parse(args[2])?;
    let block = args[3].to_string();
    let data = if args.len() >= 5 {
        parse_i32_bounds(args[4], Some(0), Some(15))? as u8
    } else {
        0
    };
    let handling = if args.len() >= 6 {
        match args[5] {
            "replace" => SetBlockHandling::Replace,
            "destroy" => SetBlockHandling::Destroy,
            "keep" => SetBlockHandling::Keep,
            other => {
                return Err(CommandParseError::InvalidArgument {
                    field: "oldBlockHandling",
                    value: other.to_string(),
                });
            }
        }
    } else {
        SetBlockHandling::Replace
    };
    let data_tag = if args.len() >= 7 {
        Some(args[6..].join(" "))
    } else {
        None
    };
    Ok(ParsedCommand::SetBlock {
        x,
        y,
        z,
        block,
        data,
        handling,
        data_tag,
    })
}

#[cfg(test)]
fn parse_fill(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.len() < 7 {
        return Err(CommandParseError::WrongUsage(
            "/fill <x1> <y1> <z1> <x2> <y2> <z2> <TileName> [dataValue] [oldBlockHandling] [dataTag]",
        ));
    }
    let x1 = CoordSpec::parse(args[0])?;
    let y1 = CoordSpec::parse(args[1])?;
    let z1 = CoordSpec::parse(args[2])?;
    let x2 = CoordSpec::parse(args[3])?;
    let y2 = CoordSpec::parse(args[4])?;
    let z2 = CoordSpec::parse(args[5])?;
    let block = args[6].to_string();
    let data = if args.len() >= 8 {
        parse_i32_bounds(args[7], Some(0), Some(15))? as u8
    } else {
        0
    };

    let mut data_tag = None;
    let handling = if args.len() >= 9 {
        match args[8] {
            "replace" => {
                if args.len() >= 10 && args[9].starts_with('{') {
                    data_tag = Some(args[9..].join(" "));
                    FillHandling::Replace {
                        filter_block: None,
                        filter_data: None,
                    }
                } else {
                    let filter_block = args.get(9).map(|s| (*s).to_string());
                    let filter_data = if args.len() >= 11 {
                        Some(parse_i32_bounds(args[10], Some(-1), Some(15))?)
                    } else {
                        None
                    };
                    FillHandling::Replace {
                        filter_block,
                        filter_data,
                    }
                }
            }
            "destroy" => {
                if args.len() >= 10 {
                    data_tag = Some(args[9..].join(" "));
                }
                FillHandling::Destroy
            }
            "keep" => {
                if args.len() >= 10 {
                    data_tag = Some(args[9..].join(" "));
                }
                FillHandling::Keep
            }
            "hollow" => {
                if args.len() >= 10 {
                    data_tag = Some(args[9..].join(" "));
                }
                FillHandling::Hollow
            }
            "outline" => {
                if args.len() >= 10 {
                    data_tag = Some(args[9..].join(" "));
                }
                FillHandling::Outline
            }
            other => {
                return Err(CommandParseError::InvalidArgument {
                    field: "oldBlockHandling",
                    value: other.to_string(),
                });
            }
        }
    } else {
        FillHandling::Replace {
            filter_block: None,
            filter_data: None,
        }
    };

    Ok(ParsedCommand::Fill {
        x1,
        y1,
        z1,
        x2,
        y2,
        z2,
        block,
        data,
        handling,
        data_tag,
    })
}

#[cfg(test)]
fn parse_clear(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    let target = if !args.is_empty() {
        Some(EntityTarget::parse(args[0])?)
    } else {
        None
    };
    let item = args.get(1).map(|s| (*s).to_string());
    let data = if args.len() >= 3 {
        Some(parse_i32_bounds(args[2], Some(-1), None)?)
    } else {
        None
    };
    let max_count = if args.len() >= 4 {
        Some(parse_i32_bounds(args[3], Some(-1), None)?)
    } else {
        None
    };
    let data_tag = if args.len() >= 5 {
        Some(args[4..].join(" "))
    } else {
        None
    };
    Ok(ParsedCommand::Clear {
        target,
        item,
        data,
        max_count,
        data_tag,
    })
}

#[cfg(test)]
fn parse_kill(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.len() > 1 {
        return Err(CommandParseError::WrongUsage("/kill [player|entity]"));
    }
    let target = if args.len() == 1 {
        Some(EntityTarget::parse(args[0])?)
    } else {
        None
    };
    Ok(ParsedCommand::Kill { target })
}

#[cfg(test)]
fn parse_say(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.is_empty() {
        return Err(CommandParseError::WrongUsage("/say <message ...>"));
    }
    Ok(ParsedCommand::Say {
        message: args.join(" "),
    })
}

#[cfg(test)]
fn parse_me(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.is_empty() {
        return Err(CommandParseError::WrongUsage("/me <action ...>"));
    }
    Ok(ParsedCommand::Me {
        action: args.join(" "),
    })
}

#[cfg(test)]
fn parse_tell(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.len() < 2 {
        return Err(CommandParseError::WrongUsage(
            "/tell <player> <private message ...>",
        ));
    }
    let target = EntityTarget::parse(args[0])?;
    Ok(ParsedCommand::Tell {
        target,
        message: args[1..].join(" "),
    })
}

#[cfg(test)]
fn parse_xp(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.is_empty() || args.len() > 2 {
        return Err(CommandParseError::WrongUsage(
            "/xp <amount[L]> [player]",
        ));
    }
    let raw = args[0];
    let is_levels = raw.len() > 1 && (raw.ends_with('l') || raw.ends_with('L'));
    let num_str = if is_levels {
        &raw[..raw.len() - 1]
    } else {
        raw
    };
    let amount = parse_i32_bounds(num_str, None, None)?;
    if !is_levels && amount < 0 {
        return Err(CommandParseError::InvalidArgument {
            field: "xp",
            value: raw.to_string(),
        });
    }
    let target = if args.len() == 2 {
        Some(EntityTarget::parse(args[1])?)
    } else {
        None
    };
    Ok(ParsedCommand::Xp {
        amount,
        is_levels,
        target,
    })
}

#[cfg(test)]
fn parse_difficulty(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    if args.len() != 1 {
        return Err(CommandParseError::WrongUsage(
            "/difficulty <new difficulty>",
        ));
    }
    Ok(ParsedCommand::Difficulty {
        difficulty: Difficulty::parse(args[0])?,
    })
}

#[cfg(test)]
fn parse_gamerule(args: &[&str]) -> Result<ParsedCommand, CommandParseError> {
    let action = match args.len() {
        0 => GameRuleAction::List,
        1 => GameRuleAction::Query(args[0].to_string()),
        _ => GameRuleAction::Set {
            rule: args[0].to_string(),
            value: args[1..].join(" "),
        },
    };
    Ok(ParsedCommand::GameRule { action })
}

// ============================================================================
// 4. Comprehensive Verification Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_198_blocks_never_panic() {
        let mut rng = JavaRandom::new(189);
        for block_id in 0..=197_u16 {
            for meta in 0..=15_u8 {
                let ctx = BlockLootContext::new(block_id, meta).with_tool(ITEM_DIAMOND_PICKAXE);
                let _ = compute_block_drops(&ctx, &mut rng);
                let ctx_silk = ctx.with_silk_touch(true);
                let _ = compute_block_drops(&ctx_silk, &mut rng);
                let ctx_shears = BlockLootContext::new(block_id, meta).with_shears(true);
                let _ = compute_block_drops(&ctx_shears, &mut rng);
            }
        }
    }

    #[test]
    fn test_stone_grass_mycelium_glass_ice_silk_touch() {
        let mut rng = JavaRandom::new(42);

        // Stone by bare hand -> nothing
        let hand_stone = compute_block_drops(&BlockLootContext::new(BLOCK_STONE, 0), &mut rng);
        assert!(hand_stone.items.is_empty());

        // Stone with pickaxe -> cobblestone; with Silk Touch -> stone
        let pick_stone = compute_block_drops(
            &BlockLootContext::new(BLOCK_STONE, 0).with_tool(ITEM_WOODEN_PICKAXE),
            &mut rng,
        );
        assert_eq!(pick_stone.items, vec![DropItem::new(BLOCK_COBBLESTONE as i16, 1, 0)]);

        let silk_stone = compute_block_drops(
            &BlockLootContext::new(BLOCK_STONE, 0)
                .with_tool(ITEM_DIAMOND_PICKAXE)
                .with_silk_touch(true),
            &mut rng,
        );
        assert_eq!(silk_stone.items, vec![DropItem::new(BLOCK_STONE as i16, 1, 0)]);

        // Granite (stone:1) drops granite even without silk touch
        let granite = compute_block_drops(
            &BlockLootContext::new(BLOCK_STONE, 1).with_tool(ITEM_WOODEN_PICKAXE),
            &mut rng,
        );
        assert_eq!(granite.items, vec![DropItem::new(BLOCK_STONE as i16, 1, 1)]);

        // Grass & Mycelium -> Dirt without silk, self with silk
        for block in [BLOCK_GRASS, BLOCK_MYCELIUM] {
            let normal = compute_block_drops(&BlockLootContext::new(block, 0), &mut rng);
            assert_eq!(normal.items, vec![DropItem::new(BLOCK_DIRT as i16, 1, 0)]);
            let silk = compute_block_drops(
                &BlockLootContext::new(block, 0).with_silk_touch(true),
                &mut rng,
            );
            assert_eq!(silk.items, vec![DropItem::new(block as i16, 1, 0)]);
        }

        // Glass, Ice, Packed Ice -> nothing without Silk Touch, self with Silk Touch
        for block in [BLOCK_GLASS, BLOCK_ICE, BLOCK_PACKED_ICE, BLOCK_GLASS_PANE] {
            let normal = compute_block_drops(&BlockLootContext::new(block, 0), &mut rng);
            assert!(normal.items.is_empty(), "block {block} should drop nothing without silk");
            let silk = compute_block_drops(
                &BlockLootContext::new(block, 0).with_silk_touch(true),
                &mut rng,
            );
            assert_eq!(silk.items, vec![DropItem::new(block as i16, 1, 0)]);
        }
    }

    #[test]
    fn test_ores_harvest_levels_fortune_and_xp_ranges() {
        let mut rng = JavaRandom::new(1337);

        // Diamond ore requires Iron+ pickaxe (stone pickaxe drops nothing)
        let stone_pick = compute_block_drops(
            &BlockLootContext::new(BLOCK_DIAMOND_ORE, 0).with_tool(ITEM_STONE_PICKAXE),
            &mut rng,
        );
        assert!(stone_pick.items.is_empty());
        assert_eq!(stone_pick.xp, 0);

        // Silk Touch on Diamond Ore drops ore block and 0 XP
        let silk_diamond = compute_block_drops(
            &BlockLootContext::new(BLOCK_DIAMOND_ORE, 0)
                .with_tool(ITEM_DIAMOND_PICKAXE)
                .with_silk_touch(true),
            &mut rng,
        );
        assert_eq!(silk_diamond.items, vec![DropItem::new(BLOCK_DIAMOND_ORE as i16, 1, 0)]);
        assert_eq!(silk_diamond.xp, 0);

        // Verify XP ranges and Fortune III multipliers across 500 trials per ore
        let cases: &[(u16, i16, i16, u32, u32, u32, u32)] = &[
            // (block_id, drop_id, meta, min_xp, max_xp, min_f3, max_f3)
            (BLOCK_COAL_ORE, ITEM_COAL, 0, 0, 2, 1, 4),
            (BLOCK_DIAMOND_ORE, ITEM_DIAMOND, 0, 3, 7, 1, 4),
            (BLOCK_EMERALD_ORE, ITEM_EMERALD, 0, 3, 7, 1, 4),
            (BLOCK_QUARTZ_ORE, ITEM_QUARTZ, 0, 2, 5, 1, 4),
            (BLOCK_LAPIS_ORE, ITEM_DYE, 4, 2, 5, 4, 32),
            (BLOCK_REDSTONE_ORE, ITEM_REDSTONE, 0, 1, 5, 4, 8),
        ];

        for &(block_id, drop_id, meta, min_xp, max_xp, min_f3, max_f3) in cases {
            let mut seen_max_xp = 0;
            let mut seen_min_xp = u32::MAX;
            let mut seen_max_qty = 0;
            for _ in 0..500 {
                let res = compute_block_drops(
                    &BlockLootContext::new(block_id, 0)
                        .with_tool(ITEM_DIAMOND_PICKAXE)
                        .with_fortune(3),
                    &mut rng,
                );
                let qty = res.total_count(drop_id, Some(meta));
                assert!(
                    (min_f3..=max_f3).contains(&qty),
                    "block {block_id}: qty {qty} outside {min_f3}..={max_f3}"
                );
                assert!(
                    (min_xp..=max_xp).contains(&res.xp),
                    "block {block_id}: xp {} outside {min_xp}..={max_xp}",
                    res.xp
                );
                seen_max_xp = seen_max_xp.max(res.xp);
                seen_min_xp = seen_min_xp.min(res.xp);
                seen_max_qty = seen_max_qty.max(qty);
            }
            assert_eq!(seen_min_xp, min_xp, "block {block_id} never hit min xp");
            assert_eq!(seen_max_xp, max_xp, "block {block_id} never hit max xp");
            assert!(seen_max_qty > min_f3, "block {block_id} fortune III never boosted drops");
        }
    }

    #[test]
    fn test_gravel_flint_probabilities_fortune_0_to_3() {
        let mut rng = JavaRandom::new(9999);
        let trials = 10_000;

        // Fortune 3: 100% flint
        for _ in 0..100 {
            let res = compute_block_drops(
                &BlockLootContext::new(BLOCK_GRAVEL, 0).with_fortune(3),
                &mut rng,
            );
            assert_eq!(res.items, vec![DropItem::new(ITEM_FLINT, 1, 0)]);
        }

        // Fortune 0 (~10%), 1 (~14.3%), 2 (~25%)
        for (fortune, expected_rate) in [(0_u8, 0.10_f64), (1, 1.0 / 7.0), (2, 0.25)] {
            let mut flints = 0_u32;
            for _ in 0..trials {
                let res = compute_block_drops(
                    &BlockLootContext::new(BLOCK_GRAVEL, 0).with_fortune(fortune),
                    &mut rng,
                );
                if res.total_count(ITEM_FLINT, Some(0)) == 1 {
                    flints += 1;
                }
            }
            let rate = flints as f64 / trials as f64;
            assert!(
                (rate - expected_rate).abs() < 0.02,
                "fortune {fortune}: expected ~{expected_rate:.3}, got {rate:.3}"
            );
        }
    }

    #[test]
    fn test_leaves_tallgrass_crops_and_special_blocks() {
        let mut rng = JavaRandom::new(2025);

        // Oak & Dark Oak leaves with shears drop leaf block; without shears drop saplings + apples
        let sheared_oak = compute_block_drops(
            &BlockLootContext::new(BLOCK_LEAVES, 0).with_shears(true),
            &mut rng,
        );
        assert_eq!(sheared_oak.items, vec![DropItem::new(BLOCK_LEAVES as i16, 1, 0)]);

        let mut oak_saplings = 0;
        let mut oak_apples = 0;
        let mut dark_oak_apples = 0;
        let mut spruce_apples = 0;
        for _ in 0..4000 {
            let r_oak = compute_block_drops(&BlockLootContext::new(BLOCK_LEAVES, 0), &mut rng);
            oak_saplings += r_oak.total_count(BLOCK_SAPLING as i16, Some(0));
            oak_apples += r_oak.total_count(ITEM_APPLE, Some(0));

            let r_dark = compute_block_drops(&BlockLootContext::new(BLOCK_LEAVES2, 1), &mut rng);
            dark_oak_apples += r_dark.total_count(ITEM_APPLE, Some(0));

            let r_spruce = compute_block_drops(&BlockLootContext::new(BLOCK_LEAVES, 1), &mut rng);
            spruce_apples += r_spruce.total_count(ITEM_APPLE, Some(0));
        }
        assert!(oak_saplings > 120 && oak_saplings < 280);
        assert!(oak_apples > 5 && oak_apples < 45);
        assert!(dark_oak_apples > 5 && dark_oak_apples < 45);
        assert_eq!(spruce_apples, 0);

        // Tall Grass: shears -> tallgrass; normal -> ~1/8 wheat seeds
        let sheared_grass = compute_block_drops(
            &BlockLootContext::new(BLOCK_TALLGRASS, 1).with_shears(true),
            &mut rng,
        );
        assert_eq!(sheared_grass.items, vec![DropItem::new(BLOCK_TALLGRASS as i16, 1, 1)]);

        let mut seeds = 0;
        for _ in 0..2000 {
            let r = compute_block_drops(&BlockLootContext::new(BLOCK_TALLGRASS, 1), &mut rng);
            seeds += r.total_count(ITEM_WHEAT_SEEDS, Some(0));
        }
        assert!(seeds > 180 && seeds < 320);

        // Mature wheat (age 7) always drops 1 wheat + 0..=3 seeds
        let wheat = compute_block_drops(&BlockLootContext::new(BLOCK_WHEAT, 7), &mut rng);
        assert_eq!(wheat.total_count(ITEM_WHEAT, Some(0)), 1);

        // Cocoa age 2 (meta 8) drops 3 cocoa beans (dye:3)
        let cocoa = compute_block_drops(&BlockLootContext::new(BLOCK_COCOA, 8), &mut rng);
        assert_eq!(cocoa.items, vec![DropItem::new(ITEM_DYE, 3, 3)]);

        // Glowstone capped at 4 even with Fortune III
        for _ in 0..200 {
            let gs = compute_block_drops(
                &BlockLootContext::new(BLOCK_GLOWSTONE, 0).with_fortune(3),
                &mut rng,
            );
            let qty = gs.total_count(ITEM_GLOWSTONE_DUST, Some(0));
            assert!((2..=4).contains(&qty));
        }

        // Bookshelf -> 3 books; Clay -> 4 balls; Snow layers -> `layers + 1` (`2..=9`) snowballs (requires shovel)
        assert_eq!(
            compute_block_drops(&BlockLootContext::new(BLOCK_BOOKSHELF, 0), &mut rng).items,
            vec![DropItem::new(ITEM_BOOK, 3, 0)]
        );
        assert_eq!(
            compute_block_drops(&BlockLootContext::new(BLOCK_CLAY, 0), &mut rng).items,
            vec![DropItem::new(ITEM_CLAY_BALL, 4, 0)]
        );
        assert!(
            compute_block_drops(&BlockLootContext::new(BLOCK_SNOW_LAYER, 7), &mut rng)
                .items
                .is_empty()
        );
        assert_eq!(
            compute_block_drops(
                &BlockLootContext::new(BLOCK_SNOW_LAYER, 7).with_tool(ITEM_DIAMOND_SHOVEL),
                &mut rng
            )
            .items,
            vec![DropItem::new(ITEM_SNOWBALL, 9, 0)]
        );

        // Double slabs -> 2 slabs; Ender Chest -> 8 obsidian (or self with Silk Touch)
        assert_eq!(
            compute_block_drops(
                &BlockLootContext::new(BLOCK_DOUBLE_STONE_SLAB, 3).with_tool(ITEM_WOODEN_PICKAXE),
                &mut rng
            )
            .items,
            vec![DropItem::new(BLOCK_STONE_SLAB as i16, 2, 3)]
        );
        assert_eq!(
            compute_block_drops(
                &BlockLootContext::new(BLOCK_ENDER_CHEST, 0).with_tool(ITEM_WOODEN_PICKAXE),
                &mut rng
            )
            .items,
            vec![DropItem::new(BLOCK_OBSIDIAN as i16, 8, 0)]
        );
        assert_eq!(
            compute_block_drops(
                &BlockLootContext::new(BLOCK_ENDER_CHEST, 0)
                    .with_tool(ITEM_DIAMOND_PICKAXE)
                    .with_silk_touch(true),
                &mut rng
            )
            .items,
            vec![DropItem::new(BLOCK_ENDER_CHEST as i16, 1, 0)]
        );
    }

    #[test]
    fn test_mob_drops_looting_fire_aspect_and_xp() {
        let mut rng = JavaRandom::new(777);

        // Fire Aspect cooked meats
        let pig_fire = compute_mob_drops(
            &MobLootContext::new(MobKind::Pig).with_fire(true).with_looting(3),
            &mut rng,
        );
        assert!(pig_fire.total_count(ITEM_COOKED_PORKCHOP, Some(0)) >= 1);
        assert_eq!(pig_fire.total_count(ITEM_PORKCHOP, Some(0)), 0);
        assert!((1..=3).contains(&pig_fire.xp));

        let cow_fire = compute_mob_drops(
            &MobLootContext::new(MobKind::Cow).with_fire(true),
            &mut rng,
        );
        assert!(cow_fire.total_count(ITEM_COOKED_BEEF, Some(0)) >= 1);
        assert_eq!(cow_fire.total_count(ITEM_BEEF, Some(0)), 0);

        let chicken_fire = compute_mob_drops(
            &MobLootContext::new(MobKind::Chicken).with_fire(true),
            &mut rng,
        );
        assert_eq!(chicken_fire.total_count(ITEM_COOKED_CHICKEN, Some(0)), 1);

        let sheep_fire = compute_mob_drops(
            &MobLootContext::new(MobKind::Sheep)
                .with_fire(true)
                .with_sheep_color(14, false),
            &mut rng,
        );
        assert_eq!(sheep_fire.total_count(BLOCK_WOOL as i16, Some(14)), 1);
        assert!(sheep_fire.total_count(ITEM_COOKED_MUTTON, Some(0)) >= 1);

        let mut seen_cooked_rabbit = false;
        for _ in 0..50 {
            let rab = compute_mob_drops(
                &MobLootContext::new(MobKind::Rabbit).with_fire(true),
                &mut rng,
            );
            assert_eq!(rab.total_count(ITEM_RABBIT, Some(0)), 0);
            if rab.total_count(ITEM_COOKED_RABBIT, Some(0)) > 0 {
                seen_cooked_rabbit = true;
            }
        }
        assert!(seen_cooked_rabbit);

        // Exact XP values across core mobs
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::Zombie), &mut rng).xp, 5);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::Skeleton), &mut rng).xp, 5);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::Creeper), &mut rng).xp, 5);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::Spider), &mut rng).xp, 5);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::Enderman), &mut rng).xp, 5);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::Ghast), &mut rng).xp, 5);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::Witch), &mut rng).xp, 5);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::WitherSkeleton), &mut rng).xp, 5);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::Blaze), &mut rng).xp, 10);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::Guardian), &mut rng).xp, 10);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::Wither), &mut rng).xp, 50);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::EnderDragon), &mut rng).xp, 12_000);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::IronGolem), &mut rng).xp, 0);
        assert_eq!(compute_mob_drops(&MobLootContext::new(MobKind::SnowGolem), &mut rng).xp, 0);

        // Wither always drops 1 Nether Star
        let wither = compute_mob_drops(&MobLootContext::new(MobKind::Wither), &mut rng);
        assert_eq!(wither.items, vec![DropItem::new(ITEM_NETHER_STAR, 1, 0)]);

        // Looting III increases Blaze rod cap from 1 to 4
        let mut max_l0 = 0;
        let mut max_l3 = 0;
        for _ in 0..200 {
            max_l0 = max_l0.max(
                compute_mob_drops(&MobLootContext::new(MobKind::Blaze), &mut rng)
                    .total_count(ITEM_BLAZE_ROD, Some(0)),
            );
            max_l3 = max_l3.max(
                compute_mob_drops(&MobLootContext::new(MobKind::Blaze).with_looting(3), &mut rng)
                    .total_count(ITEM_BLAZE_ROD, Some(0)),
            );
        }
        assert_eq!(max_l0, 1);
        assert_eq!(max_l3, 4);

        // Wither Skeleton rare skull drop at Looting III (5.5% chance)
        let mut skulls = 0;
        for _ in 0..2000 {
            let r = compute_mob_drops(
                &MobLootContext::new(MobKind::WitherSkeleton).with_looting(3),
                &mut rng,
            );
            skulls += r.total_count(ITEM_SKULL, Some(1));
        }
        assert!(skulls > 60 && skulls < 170, "expected ~110 skulls, got {skulls}");
    }

    #[test]
    fn test_coord_spec_and_target_selectors() {
        assert_eq!(CoordSpec::parse("~").unwrap(), CoordSpec::Relative(0.0));
        assert_eq!(CoordSpec::parse("~1.5").unwrap(), CoordSpec::Relative(1.5));
        assert_eq!(CoordSpec::parse("~-3.25").unwrap(), CoordSpec::Relative(-3.25));
        assert_eq!(CoordSpec::parse("42").unwrap(), CoordSpec::Absolute(42.0));
        assert_eq!(CoordSpec::parse_with_center("42", true).unwrap(), CoordSpec::Absolute(42.5));
        assert_eq!(CoordSpec::parse_with_center("42.0", true).unwrap(), CoordSpec::Absolute(42.0));

        assert_eq!(CoordSpec::Relative(1.5).resolve(10.0), 11.5);
        assert_eq!(CoordSpec::Absolute(100.0).resolve(10.0), 100.0);
        assert_eq!(CoordSpec::Relative(-2.0).resolve_block(10), 8);

        // Key-value selector with all required 1.8.9 args
        let sel = TargetSelector::parse(
            "@e[x=10,y=64,z=-20,r=15,rm=2,c=5,m=0,name=!Steve,type=Zombie]",
        )
        .unwrap();
        assert_eq!(sel.kind, SelectorKind::AllEntities);
        assert_eq!(sel.x, Some(10));
        assert_eq!(sel.y, Some(64));
        assert_eq!(sel.z, Some(-20));
        assert_eq!(sel.r, Some(15));
        assert_eq!(sel.rm, Some(2));
        assert_eq!(sel.c, Some(5));
        assert_eq!(sel.m, Some(0));
        assert_eq!(sel.name.as_deref(), Some("Steve"));
        assert!(sel.name_negated);
        assert_eq!(sel.entity_type.as_deref(), Some("Zombie"));
        assert!(!sel.entity_type_negated);
        assert!(sel.matches_multiple());

        // Positional shorthand @p[1,2,3,10]
        let pos = TargetSelector::parse("@p[1,2,3,10]").unwrap();
        assert_eq!(pos.kind, SelectorKind::NearestPlayer);
        assert_eq!((pos.x, pos.y, pos.z, pos.r), (Some(1), Some(2), Some(3), Some(10)));
        assert!(!pos.matches_multiple());

        assert!(TargetSelector::parse("@x").is_err());
        // Vanilla 1.8.9 `PlayerSelector.getArgumentMap` silently ignores unknown keys.
        assert!(TargetSelector::parse("@p[bogus=1]").is_ok());
        assert!(TargetSelector::parse("@p[r=notanumber]").is_err());
    }

    #[test]
    fn test_all_19_vanilla_commands() {
        // 1. /gamemode
        assert_eq!(
            parse_vanilla_command("/gamemode c @p").unwrap(),
            ParsedCommand::GameMode {
                mode: GameMode::Creative,
                target: Some(EntityTarget::Selector(TargetSelector::new(
                    SelectorKind::NearestPlayer
                ))),
            }
        );

        // 2. /time
        assert_eq!(
            parse_vanilla_command("/time set day").unwrap(),
            ParsedCommand::Time {
                action: TimeAction::Set(1000)
            }
        );
        assert_eq!(
            parse_vanilla_command("/time set night").unwrap(),
            ParsedCommand::Time {
                action: TimeAction::Set(13000)
            }
        );
        assert_eq!(
            parse_vanilla_command("/time add 500").unwrap(),
            ParsedCommand::Time {
                action: TimeAction::Add(500)
            }
        );
        assert_eq!(
            parse_vanilla_command("/time query daytime").unwrap(),
            ParsedCommand::Time {
                action: TimeAction::QueryDaytime
            }
        );

        // 3. /tp
        assert_eq!(
            parse_vanilla_command("/tp @p ~ ~1.5 ~-2 90 0").unwrap(),
            ParsedCommand::Tp {
                target: Some(EntityTarget::Selector(TargetSelector::new(
                    SelectorKind::NearestPlayer
                ))),
                destination: TpDestination::Coords {
                    x: CoordSpec::Relative(0.0),
                    y: CoordSpec::Relative(1.5),
                    z: CoordSpec::Relative(-2.0),
                    yaw: Some(CoordSpec::Absolute(90.0)),
                    pitch: Some(CoordSpec::Absolute(0.0)),
                },
            }
        );

        // 4. /give
        assert_eq!(
            parse_vanilla_command("/give @a minecraft:diamond_sword 1 0 {Unbreakable:1}").unwrap(),
            ParsedCommand::Give {
                target: EntityTarget::Selector(TargetSelector::new(SelectorKind::AllPlayers)),
                item: "minecraft:diamond_sword".to_string(),
                amount: 1,
                data: 0,
                data_tag: Some("{Unbreakable:1}".to_string()),
            }
        );

        // 5. /weather
        assert_eq!(
            parse_vanilla_command("/weather thunder 600").unwrap(),
            ParsedCommand::Weather {
                kind: WeatherKind::Thunder,
                duration_seconds: Some(600),
            }
        );

        // 6. /effect
        assert_eq!(
            parse_vanilla_command("/effect Steve minecraft:speed 120 2 true").unwrap(),
            ParsedCommand::Effect {
                target: EntityTarget::PlayerName("Steve".to_string()),
                action: EffectAction::Apply {
                    effect: "minecraft:speed".to_string(),
                    duration_seconds: 120,
                    amplifier: 2,
                    hide_particles: true,
                },
            }
        );
        assert_eq!(
            parse_vanilla_command("/effect @p clear").unwrap(),
            ParsedCommand::Effect {
                target: EntityTarget::Selector(TargetSelector::new(SelectorKind::NearestPlayer)),
                action: EffectAction::Clear,
            }
        );

        // 7. /enchant
        assert_eq!(
            parse_vanilla_command("/enchant @p sharpness 5").unwrap(),
            ParsedCommand::Enchant {
                target: EntityTarget::Selector(TargetSelector::new(SelectorKind::NearestPlayer)),
                enchantment: "sharpness".to_string(),
                level: 5,
            }
        );

        // 8. /summon
        assert_eq!(
            parse_vanilla_command("/summon Creeper ~ ~1 ~ {powered:1}").unwrap(),
            ParsedCommand::Summon {
                entity_name: "Creeper".to_string(),
                x: Some(CoordSpec::Relative(0.0)),
                y: Some(CoordSpec::Relative(1.0)),
                z: Some(CoordSpec::Relative(0.0)),
                data_tag: Some("{powered:1}".to_string()),
            }
        );

        // 9. /setblock
        assert_eq!(
            parse_vanilla_command("/setblock ~1 64 ~-1 minecraft:wool 14 destroy").unwrap(),
            ParsedCommand::SetBlock {
                x: CoordSpec::Relative(1.0),
                y: CoordSpec::Absolute(64.0),
                z: CoordSpec::Relative(-1.0),
                block: "minecraft:wool".to_string(),
                data: 14,
                handling: SetBlockHandling::Destroy,
                data_tag: None,
            }
        );

        // 10. /fill
        assert_eq!(
            parse_vanilla_command("/fill 0 60 0 10 70 10 minecraft:stone 0 replace minecraft:dirt 0")
                .unwrap(),
            ParsedCommand::Fill {
                x1: CoordSpec::Absolute(0.0),
                y1: CoordSpec::Absolute(60.0),
                z1: CoordSpec::Absolute(0.0),
                x2: CoordSpec::Absolute(10.0),
                y2: CoordSpec::Absolute(70.0),
                z2: CoordSpec::Absolute(10.0),
                block: "minecraft:stone".to_string(),
                data: 0,
                handling: FillHandling::Replace {
                    filter_block: Some("minecraft:dirt".to_string()),
                    filter_data: Some(0),
                },
                data_tag: None,
            }
        );

        // 11. /clear
        assert_eq!(
            parse_vanilla_command("/clear @p minecraft:stone 0 32").unwrap(),
            ParsedCommand::Clear {
                target: Some(EntityTarget::Selector(TargetSelector::new(
                    SelectorKind::NearestPlayer
                ))),
                item: Some("minecraft:stone".to_string()),
                data: Some(0),
                max_count: Some(32),
                data_tag: None,
            }
        );

        // 12. /kill
        assert_eq!(
            parse_vanilla_command("/kill @e[type=Zombie]").unwrap(),
            ParsedCommand::Kill {
                target: Some(EntityTarget::Selector(
                    TargetSelector::parse("@e[type=Zombie]").unwrap()
                )),
            }
        );

        // 13. /seed
        assert_eq!(parse_vanilla_command("/seed").unwrap(), ParsedCommand::Seed);

        // 14. /say
        assert_eq!(
            parse_vanilla_command("/say Hello Minecraft 1.8.9!").unwrap(),
            ParsedCommand::Say {
                message: "Hello Minecraft 1.8.9!".to_string()
            }
        );

        // 15. /me
        assert_eq!(
            parse_vanilla_command("/me mines diamonds").unwrap(),
            ParsedCommand::Me {
                action: "mines diamonds".to_string()
            }
        );

        // 16. /tell (+ /w, /msg aliases)
        assert_eq!(
            parse_vanilla_command("/tell Alex meet at spawn").unwrap(),
            ParsedCommand::Tell {
                target: EntityTarget::PlayerName("Alex".to_string()),
                message: "meet at spawn".to_string(),
            }
        );
        assert_eq!(
            parse_vanilla_command("/msg Alex hi").unwrap(),
            ParsedCommand::Tell {
                target: EntityTarget::PlayerName("Alex".to_string()),
                message: "hi".to_string(),
            }
        );

        // 17. /xp
        assert_eq!(
            parse_vanilla_command("/xp -5L @p").unwrap(),
            ParsedCommand::Xp {
                amount: -5,
                is_levels: true,
                target: Some(EntityTarget::Selector(TargetSelector::new(
                    SelectorKind::NearestPlayer
                ))),
            }
        );
        assert!(parse_vanilla_command("/xp -50 @p").is_err());

        // 18. /difficulty
        assert_eq!(
            parse_vanilla_command("/difficulty hard").unwrap(),
            ParsedCommand::Difficulty {
                difficulty: Difficulty::Hard
            }
        );
        assert_eq!(
            parse_vanilla_command("/difficulty 0").unwrap(),
            ParsedCommand::Difficulty {
                difficulty: Difficulty::Peaceful
            }
        );

        // 19. /gamerule
        assert_eq!(
            parse_vanilla_command("/gamerule keepInventory true").unwrap(),
            ParsedCommand::GameRule {
                action: GameRuleAction::Set {
                    rule: "keepInventory".to_string(),
                    value: "true".to_string(),
                },
            }
        );
        assert_eq!(
            parse_vanilla_command("/gamerule doDaylightCycle").unwrap(),
            ParsedCommand::GameRule {
                action: GameRuleAction::Query("doDaylightCycle".to_string()),
            }
        );
        assert_eq!(
            parse_vanilla_command("/gamerule").unwrap(),
            ParsedCommand::GameRule {
                action: GameRuleAction::List,
            }
        );
    }

    #[test]
    fn test_crops_web_double_plant_spawner_and_metadata_blocks() {
        let mut rng = JavaRandom::new(54321);

        // Carrots mature (age 7) -> 1..=4 carrots at fortune 0; immature -> 1 carrot
        let young_carrot = compute_block_drops(&BlockLootContext::new(BLOCK_CARROTS, 3), &mut rng);
        assert_eq!(young_carrot.items, vec![DropItem::new(ITEM_CARROT, 1, 0)]);

        let mut max_carrots = 0;
        for _ in 0..200 {
            let r = compute_block_drops(
                &BlockLootContext::new(BLOCK_CARROTS, 7).with_fortune(3),
                &mut rng,
            );
            let c = r.total_count(ITEM_CARROT, Some(0));
            assert!((1..=7).contains(&c));
            max_carrots = max_carrots.max(c);
        }
        assert!(max_carrots >= 5);

        // Potatoes mature (age 7): 1/50 poisonous potato
        let mut poison = 0;
        for _ in 0..1000 {
            let r = compute_block_drops(&BlockLootContext::new(BLOCK_POTATOES, 7), &mut rng);
            assert!(r.total_count(ITEM_POTATO, Some(0)) >= 1);
            poison += r.total_count(ITEM_POISONOUS_POTATO, Some(0));
        }
        assert!(poison > 5 && poison < 45);

        // Nether Wart mature (age 3) with Fortune III -> 2..=7; immature -> 1
        assert_eq!(
            compute_block_drops(&BlockLootContext::new(BLOCK_NETHER_WART, 1), &mut rng).items,
            vec![DropItem::new(ITEM_NETHER_WART, 1, 0)]
        );
        let mut max_wart = 0;
        for _ in 0..200 {
            let r = compute_block_drops(
                &BlockLootContext::new(BLOCK_NETHER_WART, 3).with_fortune(3),
                &mut rng,
            );
            let c = r.total_count(ITEM_NETHER_WART, Some(0));
            assert!((2..=7).contains(&c));
            max_wart = max_wart.max(c);
        }
        assert_eq!(max_wart, 7);

        // Melon block capped at 9 slices even with Fortune III; Silk Touch drops melon block
        for _ in 0..200 {
            let r = compute_block_drops(
                &BlockLootContext::new(BLOCK_MELON_BLOCK, 0).with_fortune(3),
                &mut rng,
            );
            let c = r.total_count(ITEM_MELON, Some(0));
            assert!((3..=9).contains(&c));
        }
        assert_eq!(
            compute_block_drops(
                &BlockLootContext::new(BLOCK_MELON_BLOCK, 0).with_silk_touch(true),
                &mut rng
            )
            .items,
            vec![DropItem::new(BLOCK_MELON_BLOCK as i16, 1, 0)]
        );

        // Cobweb: hand -> nothing, sword/shears -> string, shears+silk -> cobweb
        assert!(compute_block_drops(&BlockLootContext::new(BLOCK_WEB, 0), &mut rng).items.is_empty());
        assert_eq!(
            compute_block_drops(
                &BlockLootContext::new(BLOCK_WEB, 0).with_tool(ITEM_DIAMOND_SWORD),
                &mut rng
            )
            .items,
            vec![DropItem::new(ITEM_STRING, 1, 0)]
        );
        assert_eq!(
            compute_block_drops(
                &BlockLootContext::new(BLOCK_WEB, 0)
                    .with_shears(true)
                    .with_silk_touch(true),
                &mut rng
            )
            .items,
            vec![DropItem::new(BLOCK_WEB as i16, 1, 0)]
        );

        // Double tallgrass sheared -> 2x tallgrass:1; upper half -> nothing
        assert_eq!(
            compute_block_drops(
                &BlockLootContext::new(BLOCK_DOUBLE_PLANT, 2).with_shears(true),
                &mut rng
            )
            .items,
            vec![DropItem::new(BLOCK_TALLGRASS as i16, 2, 1)]
        );
        assert!(
            compute_block_drops(
                &BlockLootContext::new(BLOCK_DOUBLE_PLANT, 8 | 2).with_shears(true),
                &mut rng
            )
            .items
            .is_empty()
        );

        // Mob spawner -> 0 items, 15..=43 XP even with Silk Touch
        let spawner = compute_block_drops(
            &BlockLootContext::new(BLOCK_MOB_SPAWNER, 0)
                .with_tool(ITEM_DIAMOND_PICKAXE)
                .with_silk_touch(true),
            &mut rng,
        );
        assert!(spawner.items.is_empty());
        assert!((15..=43).contains(&spawner.xp));

        // Anvil preserves damage bits ((meta >> 2) & 3) and strips facing bits
        let anvil = compute_block_drops(
            &BlockLootContext::new(BLOCK_ANVIL, (2 << 2) | 3).with_tool(ITEM_WOODEN_PICKAXE),
            &mut rng,
        );
        assert_eq!(anvil.items, vec![DropItem::new(BLOCK_ANVIL as i16, 1, 2)]);

        // Quartz pillar X/Z drops as Y pillar (meta 2)
        let quartz_x = compute_block_drops(
            &BlockLootContext::new(BLOCK_QUARTZ_BLOCK, 3).with_tool(ITEM_WOODEN_PICKAXE),
            &mut rng,
        );
        assert_eq!(quartz_x.items, vec![DropItem::new(BLOCK_QUARTZ_BLOCK as i16, 1, 2)]);

        // Monster egg Silk Touch drops disguised block
        let egg = compute_block_drops(
            &BlockLootContext::new(BLOCK_MONSTER_EGG, 3).with_silk_touch(true),
            &mut rng,
        );
        assert_eq!(egg.items, vec![DropItem::new(BLOCK_STONEBRICK as i16, 1, 1)]);
    }

    #[test]
    fn test_all_core_mobs_and_edge_cases() {
        let mut rng = JavaRandom::new(8888);

        // Slime: size 1 drops slime_ball & 1 XP; size 4 drops nothing & 4 XP
        let mut got_slime = false;
        for _ in 0..30 {
            let r = compute_mob_drops(
                &MobLootContext::new(MobKind::Slime).with_slime_size(1),
                &mut rng,
            );
            assert_eq!(r.xp, 1);
            if r.total_count(ITEM_SLIME_BALL, Some(0)) > 0 {
                got_slime = true;
            }
        }
        assert!(got_slime);
        let big_slime = compute_mob_drops(
            &MobLootContext::new(MobKind::Slime).with_slime_size(4),
            &mut rng,
        );
        assert!(big_slime.items.is_empty());
        assert_eq!(big_slime.xp, 4);

        // Magma Cube: size 1 drops nothing; size 4 drops magma_cream
        let tiny_mc = compute_mob_drops(
            &MobLootContext::new(MobKind::MagmaCube).with_slime_size(1),
            &mut rng,
        );
        assert!(tiny_mc.items.is_empty());
        assert_eq!(tiny_mc.xp, 1);
        let mut got_cream = false;
        for _ in 0..30 {
            let r = compute_mob_drops(
                &MobLootContext::new(MobKind::MagmaCube)
                    .with_slime_size(4)
                    .with_looting(2),
                &mut rng,
            );
            assert_eq!(r.xp, 4);
            if r.total_count(ITEM_MAGMA_CREAM, Some(0)) > 0 {
                got_cream = true;
            }
        }
        assert!(got_cream);

        // Iron Golem: 3..=5 iron ingots + 0..=2 poppies, 0 XP
        for _ in 0..50 {
            let r = compute_mob_drops(&MobLootContext::new(MobKind::IronGolem), &mut rng);
            let iron = r.total_count(ITEM_IRON_INGOT, Some(0));
            let poppy = r.total_count(BLOCK_RED_FLOWER as i16, Some(0));
            assert!((3..=5).contains(&iron));
            assert!(poppy <= 2);
            assert_eq!(r.xp, 0);
        }

        // Snow Golem: 0..=15 snowballs, 0 XP
        for _ in 0..50 {
            let r = compute_mob_drops(&MobLootContext::new(MobKind::SnowGolem), &mut rng);
            assert!(r.total_count(ITEM_SNOWBALL, Some(0)) <= 15);
            assert_eq!(r.xp, 0);
        }

        // Squid: 1..=(3 + looting) ink sacs (dye:0)
        for _ in 0..50 {
            let r = compute_mob_drops(
                &MobLootContext::new(MobKind::Squid).with_looting(3),
                &mut rng,
            );
            let ink = r.total_count(ITEM_DYE, Some(0));
            assert!((1..=6).contains(&ink));
            assert!((1..=3).contains(&r.xp));
        }

        // Elder Guardian drops wet sponge (19:1) when killed by player
        let elder = compute_mob_drops(&MobLootContext::new(MobKind::ElderGuardian), &mut rng);
        assert_eq!(elder.total_count(BLOCK_SPONGE as i16, Some(1)), 1);
        assert_eq!(elder.xp, 10);

        // Baby passive animals drop nothing; baby zombie drops 12 XP
        let baby_pig = compute_mob_drops(&MobLootContext::new(MobKind::Pig).with_baby(true), &mut rng);
        assert!(baby_pig.items.is_empty());
        assert_eq!(baby_pig.xp, 0);
        let baby_zombie = compute_mob_drops(&MobLootContext::new(MobKind::Zombie).with_baby(true), &mut rng);
        assert_eq!(baby_zombie.xp, 12);

        // Witch drops only items from WITCH_DROPS
        for _ in 0..50 {
            let w = compute_mob_drops(&MobLootContext::new(MobKind::Witch), &mut rng);
            for item in &w.items {
                assert!(WITCH_DROPS.contains(&item.item_id));
            }
            assert_eq!(w.xp, 5);
        }
    }

    #[test]
    fn test_command_parser_arities_and_errors() {
        // /tp 1, 2, 3, 4, 5, 6 arg forms
        assert!(matches!(
            parse_vanilla_command("/tp Alex").unwrap(),
            ParsedCommand::Tp {
                target: None,
                destination: TpDestination::Entity(EntityTarget::PlayerName(_))
            }
        ));
        assert!(matches!(
            parse_vanilla_command("/tp Steve Alex").unwrap(),
            ParsedCommand::Tp {
                target: Some(EntityTarget::PlayerName(_)),
                destination: TpDestination::Entity(EntityTarget::PlayerName(_))
            }
        ));
        assert!(matches!(
            parse_vanilla_command("/tp 10 64 -10").unwrap(),
            ParsedCommand::Tp {
                target: None,
                destination: TpDestination::Coords {
                    x: CoordSpec::Absolute(10.5),
                    y: CoordSpec::Absolute(64.0),
                    z: CoordSpec::Absolute(-9.5),
                    yaw: None,
                    pitch: None,
                }
            }
        ));
        assert!(matches!(
            parse_vanilla_command("/tp @p 10 64 -10").unwrap(),
            ParsedCommand::Tp {
                target: Some(_),
                destination: TpDestination::Coords { yaw: None, pitch: None, .. }
            }
        ));
        assert!(matches!(
            parse_vanilla_command("/tp ~ ~5 ~ 180 -45").unwrap(),
            ParsedCommand::Tp {
                target: None,
                destination: TpDestination::Coords { yaw: Some(_), pitch: Some(_), .. }
            }
        ));

        // Leading slash is optional
        assert_eq!(parse_vanilla_command("seed").unwrap(), ParsedCommand::Seed);

        // Error handling
        assert_eq!(parse_vanilla_command("   "), Err(CommandParseError::EmptyCommand));
        assert!(matches!(
            parse_vanilla_command("/notacommand 1 2"),
            Err(CommandParseError::UnknownCommand(_))
        ));
        assert!(parse_vanilla_command("/give @p stone 65").is_err());
        assert!(parse_vanilla_command("/setblock 0 64 0 stone 16").is_err());
        assert!(parse_vanilla_command("/weather tornado").is_err());
        assert!(parse_vanilla_command("/gamemode 9").is_err());
        // /enchant validates level against 1..=ench.max_level() (CommandEnchant.java:59)
        assert!(parse_vanilla_command("/enchant @p sharpness 5").is_ok());
        assert!(parse_vanilla_command("/enchant @p sharpness 6").is_err());
        assert!(parse_vanilla_command("/enchant @p silk_touch 1").is_ok());
        assert!(parse_vanilla_command("/enchant @p silk_touch 2").is_err());
        assert!(parse_vanilla_command("/enchant @p 16 5").is_ok());
        assert!(parse_vanilla_command("/enchant @p 16 6").is_err());
    }

    #[test]
    fn wave6b1_snow_layer_drops_layers_plus_one_snowballs() {
        // Exact vanilla 1.8.9 `BlockSnow.java:105, 130`:
        // `LAYERS = (meta & 7) + 1` (`1..=8`), `harvestBlock` spawns `LAYERS + 1` (`2..=9`) snowballs.
        let mut rng = JavaRandom::new(0x189_540);
        for meta in 0u8..=7 {
            let expected = meta + 2; // (meta & 7) + 2 == layers + 1
            assert!(
                compute_block_drops(&BlockLootContext::new(BLOCK_SNOW_LAYER, meta), &mut rng)
                    .items
                    .is_empty(),
                "bare hand must drop nothing for snow layer meta={meta}"
            );
            assert_eq!(
                compute_block_drops(
                    &BlockLootContext::new(BLOCK_SNOW_LAYER, meta).with_tool(ITEM_DIAMOND_SHOVEL),
                    &mut rng
                )
                .items,
                vec![DropItem::new(ITEM_SNOWBALL, expected, 0)],
                "shovel must drop layers+1={expected} snowballs for meta={meta}"
            );
            assert_eq!(
                compute_block_drops(
                    &BlockLootContext::new(BLOCK_SNOW_LAYER, meta)
                        .with_tool(ITEM_DIAMOND_SHOVEL)
                        .with_silk_touch(true),
                    &mut rng
                )
                .items,
                vec![DropItem::new(ITEM_SNOWBALL, expected, 0)],
                "BlockSnow.harvestBlock overrides super without Silk Touch in 1.8.9"
            );
        }
    }
}
