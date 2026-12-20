//! Exact Minecraft 1.8.9 client item-use state machine, fluid raycast, and
//! projectile ballistics.
//!
//! All constants, operation orders, `f32`/`f64` casts, sound names/pitches,
//! particle spawns, and packet triggers are derived directly from the
//! decompiled vanilla 1.8.9 client:
//! - `net.minecraft.entity.player.EntityPlayer` (`onUpdate`, `updateItemUse`, `onItemUseFinish`, `setItemInUse`, `stopUsingItem`, `canEat`)
//! - `net.minecraft.client.entity.EntityPlayerSP` (`onLivingUpdate` 0.2x movement slowdown)
//! - `net.minecraft.client.multiplayer.PlayerControllerMP` (`sendUseItem`, `onPlayerRightClick`, `onStoppedUsingItem`)
//! - `net.minecraft.item.Item` (`getMovingObjectPositionFromPlayer`, `registerItems`)
//! - `net.minecraft.item.ItemBow`, `ItemFood`, `ItemSoup`, `ItemAppleGold`, `ItemFishFood`, `ItemSeedFood`
//! - `net.minecraft.item.ItemPotion`, `ItemBucketMilk`, `ItemSword`
//! - `net.minecraft.item.ItemSnowball`, `ItemEgg`, `ItemEnderPearl`, `ItemEnderEye`, `ItemExpBottle`
//! - `net.minecraft.item.ItemFishingRod`, `ItemFlintAndSteel`, `ItemBucket`, `ItemBoat`, `ItemFirework`
//! - `net.minecraft.entity.projectile.EntityArrow`, `EntityThrowable`, `EntityPotion`, `EntityFishHook`
//! - `net.minecraft.entity.item.EntityExpBottle`, `EntityEnderEye`, `EntityFireworkRocket`
//! - `net.minecraft.world.World` (`rayTraceBlocks`)

use std::sync::OnceLock;

use crate::aabb::Aabb;

// ============================================================================
// 1. Vanilla 1.8.9 Item IDs & Constants
// ============================================================================

/// Flint and Steel (`Items.flint_and_steel`).
pub const ITEM_FLINT_AND_STEEL: i16 = 259;
/// Apple (`Items.apple`).
pub const ITEM_APPLE: i16 = 260;
/// Bow (`Items.bow`).
pub const ITEM_BOW: i16 = 261;
/// Arrow (`Items.arrow`).
pub const ITEM_ARROW: i16 = 262;
/// Iron Sword (`Items.iron_sword`).
pub const ITEM_IRON_SWORD: i16 = 267;
/// Wooden Sword (`Items.wooden_sword`).
pub const ITEM_WOODEN_SWORD: i16 = 268;
/// Stone Sword (`Items.stone_sword`).
pub const ITEM_STONE_SWORD: i16 = 272;
/// Diamond Sword (`Items.diamond_sword`).
pub const ITEM_DIAMOND_SWORD: i16 = 276;
/// Bowl (`Items.bowl`).
pub const ITEM_BOWL: i16 = 281;
/// Mushroom Stew (`Items.mushroom_stew`).
pub const ITEM_MUSHROOM_STEW: i16 = 282;
/// Golden Sword (`Items.golden_sword`).
pub const ITEM_GOLDEN_SWORD: i16 = 283;
/// Bread (`Items.bread`).
pub const ITEM_BREAD: i16 = 297;
/// Raw Porkchop (`Items.porkchop`).
pub const ITEM_PORKCHOP: i16 = 319;
/// Cooked Porkchop (`Items.cooked_porkchop`).
pub const ITEM_COOKED_PORKCHOP: i16 = 320;
/// Golden Apple (`Items.golden_apple`, meta 0 = normal, meta 1 = enchanted).
pub const ITEM_GOLDEN_APPLE: i16 = 322;
/// Empty Bucket (`Items.bucket`).
pub const ITEM_BUCKET: i16 = 325;
/// Water Bucket (`Items.water_bucket`).
pub const ITEM_WATER_BUCKET: i16 = 326;
/// Lava Bucket (`Items.lava_bucket`).
pub const ITEM_LAVA_BUCKET: i16 = 327;
/// Snowball (`Items.snowball`).
pub const ITEM_SNOWBALL: i16 = 332;
/// Boat (`Items.boat`).
pub const ITEM_BOAT: i16 = 333;
/// Milk Bucket (`Items.milk_bucket`).
pub const ITEM_MILK_BUCKET: i16 = 335;
/// Egg (`Items.egg`).
pub const ITEM_EGG: i16 = 344;
/// Fishing Rod (`Items.fishing_rod`).
pub const ITEM_FISHING_ROD: i16 = 346;
/// Raw Fish (`Items.fish`, meta 0 = cod, 1 = salmon, 2 = clownfish, 3 = pufferfish).
pub const ITEM_FISH: i16 = 349;
/// Cooked Fish (`Items.cooked_fish`, meta 0 = cod, 1 = salmon).
pub const ITEM_COOKED_FISH: i16 = 350;
/// Cookie (`Items.cookie`).
pub const ITEM_COOKIE: i16 = 357;
/// Melon Slice (`Items.melon`).
pub const ITEM_MELON: i16 = 360;
/// Raw Beef (`Items.beef`).
pub const ITEM_BEEF: i16 = 363;
/// Steak (`Items.cooked_beef`).
pub const ITEM_COOKED_BEEF: i16 = 364;
/// Raw Chicken (`Items.chicken`).
pub const ITEM_CHICKEN: i16 = 365;
/// Cooked Chicken (`Items.cooked_chicken`).
pub const ITEM_COOKED_CHICKEN: i16 = 366;
/// Rotten Flesh (`Items.rotten_flesh`).
pub const ITEM_ROTTEN_FLESH: i16 = 367;
/// Ender Pearl (`Items.ender_pearl`).
pub const ITEM_ENDER_PEARL: i16 = 368;
/// Potion (`Items.potionitem`, splash bit `0x4000`).
pub const ITEM_POTION: i16 = 373;
/// Glass Bottle (`Items.glass_bottle`).
pub const ITEM_GLASS_BOTTLE: i16 = 374;
/// Spider Eye (`Items.spider_eye`).
pub const ITEM_SPIDER_EYE: i16 = 375;
/// Eye of Ender (`Items.ender_eye`).
pub const ITEM_ENDER_EYE: i16 = 381;
/// Bottle o' Enchanting (`Items.experience_bottle`).
pub const ITEM_EXPERIENCE_BOTTLE: i16 = 384;
/// Carrot (`Items.carrot`).
pub const ITEM_CARROT: i16 = 391;
/// Potato (`Items.potato`).
pub const ITEM_POTATO: i16 = 392;
/// Baked Potato (`Items.baked_potato`).
pub const ITEM_BAKED_POTATO: i16 = 393;
/// Poisonous Potato (`Items.poisonous_potato`).
pub const ITEM_POISONOUS_POTATO: i16 = 394;
/// Golden Carrot (`Items.golden_carrot`).
pub const ITEM_GOLDEN_CARROT: i16 = 396;
/// Pumpkin Pie (`Items.pumpkin_pie`).
pub const ITEM_PUMPKIN_PIE: i16 = 400;
/// Firework Rocket (`Items.fireworks`).
pub const ITEM_FIREWORKS: i16 = 401;
/// Raw Rabbit (`Items.rabbit`).
pub const ITEM_RABBIT: i16 = 411;
/// Cooked Rabbit (`Items.cooked_rabbit`).
pub const ITEM_COOKED_RABBIT: i16 = 412;
/// Rabbit Stew (`Items.rabbit_stew`).
pub const ITEM_RABBIT_STEW: i16 = 413;
/// Raw Mutton (`Items.mutton`).
pub const ITEM_MUTTON: i16 = 423;
/// Cooked Mutton (`Items.cooked_mutton`).
pub const ITEM_COOKED_MUTTON: i16 = 424;

/// Splash potion metadata flag bit (`ItemPotion.isSplash`: `(meta & 16384) != 0`).
pub const SPLASH_POTION_META_BIT: i16 = 16384;
/// Snow Layer block ID (`Blocks.snow_layer`, checked by `ItemBoat.onItemRightClick`).
pub const BLOCK_SNOW_LAYER: u16 = 78;
/// End Portal Frame block ID (`Blocks.end_portal_frame`, checked by `ItemEnderEye`).
pub const BLOCK_END_PORTAL_FRAME: u16 = 120;
/// End Portal Frame `EYE` metadata flag bit (`BlockEndPortalFrame.getStateFromMeta`: `(meta & 4) != 0`).
pub const END_PORTAL_FRAME_EYE_BIT: u8 = 4;

/// Standard consume use duration for food, drinkable potions, and milk (`32` ticks).
pub const CONSUME_USE_DURATION: i32 = 32;
/// Standard continuous use duration for bows and sword blocking (`72000` ticks).
pub const CONTINUOUS_USE_DURATION: i32 = 72_000;
/// `EntityPlayer.onUpdate` threshold below which chewing/drinking sounds & crumbs fire.
pub const ITEM_USE_EFFECT_THRESHOLD: i32 = 25;
/// `EntityPlayer.onUpdate` cadence for chewing/drinking sounds & crumbs (`itemInUseCount % 4 == 0`).
pub const ITEM_USE_EFFECT_INTERVAL: i32 = 4;
/// `EntityPlayerSP.onLivingUpdate` strafe & forward movement scale while using an item (`0.2F`).
pub const ITEM_USE_MOVEMENT_MULTIPLIER: f32 = 0.2;
/// `ItemBow.onPlayerStoppedUsing` minimum charge threshold (`if (var7 < 0.1) return;`).
pub const MIN_BOW_CHARGE: f64 = 0.1;
/// `Minecraft.rightClickMouse` repeat delay (`this.rightClickDelayTimer = 4`).
pub const RIGHT_CLICK_DELAY_TICKS: u8 = 4;
/// `Item.getMovingObjectPositionFromPlayer` reach (`double var20 = 5.0`).
pub const ITEM_RAYCAST_REACH: f64 = 5.0;
/// `C07PacketPlayerDigging.Action.RELEASE_USE_ITEM` wire status ID (`5`).
pub const C07_STATUS_RELEASE_USE_ITEM: u8 = 5;
/// `C08PacketPlayerBlockPlacement` face byte for non-block item use (`255`).
pub const C08_USE_ITEM_FACE: u8 = 255;
/// `C08PacketPlayerBlockPlacement` position sentinel for non-block item use `(-1, -1, -1)`.
pub const C08_USE_ITEM_POS: [i32; 3] = [-1, -1, -1];
/// `S19PacketEntityStatus` status byte triggering `EntityPlayer.onItemUseFinish()` (`9`).
pub const S19_STATUS_FINISH_ITEM_USE: u8 = 9;

/// Float-precision PI literal used in vanilla 1.8.9 (`3.1415927F`).
const PI_F32: f32 = 3.1415927_f32;
/// Widened float-precision PI literal used in `EntityArrow` / `EntityThrowable` / `EntityFishHook`
/// (`3.1415927410125732` = `3.1415927F` promoted to `double`).
const PI_F32_AS_F64: f64 = 3.1415927410125732_f64;
/// Degree-to-radian `f32` constant used in `Item.getMovingObjectPositionFromPlayer` (`0.017453292F`).
const DEG_TO_RAD_F32: f32 = 0.017453292_f32;
/// `0.1F` widened to `f64` (`0.10000000149011612`), projectile spawn Y offset below eye height.
const SPAWN_Y_OFFSET: f64 = 0.10000000149011612_f64;
/// Gaussian projectile inaccuracy scale (`0.007499999832361937` = `0.0075F` as `f64`).
const GAUSSIAN_SPREAD_SCALE: f64 = 0.007499999832361937_f64;
/// Arrow backoff distance on block hit (`0.05000000074505806` = `0.05F` as `f64`).
const ARROW_HIT_BACKOFF: f64 = 0.05000000074505806_f64;
/// `EntityFishHook` vertical buoyancy/gravity constant (`0.03999999910593033` = `0.04F` as `f64`).
const FISH_HOOK_BUOYANCY_ACCEL: f64 = 0.03999999910593033_f64;

// ============================================================================
// 2. Exact Vanilla MathHelper & Java Random
// ============================================================================

/// Returns the lazily initialized 65536-entry `MathHelper.SIN_TABLE`.
fn sin_table() -> &'static [f32; 65536] {
    static TABLE: OnceLock<Box<[f32; 65536]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut arr = Box::new([0.0_f32; 65536]);
        for (i, slot) in arr.iter_mut().enumerate() {
            *slot = ((i as f64) * std::f64::consts::PI * 2.0 / 65536.0).sin() as f32;
        }
        arr
    })
}

/// Exact `MathHelper.sin(float)` using the 65536-entry lookup table.
#[inline]
pub fn mc_sin(rad: f32) -> f32 {
    let idx = ((rad * 10430.378_f32) as i32) & 65535;
    sin_table()[idx as usize]
}

/// Exact `MathHelper.cos(float)` using the 65536-entry lookup table.
#[inline]
pub fn mc_cos(rad: f32) -> f32 {
    let idx = ((rad * 10430.378_f32 + 16384.0_f32) as i32) & 65535;
    sin_table()[idx as usize]
}

/// Exact `MathHelper.floor_double(double)`.
#[inline]
pub fn mc_floor_double(v: f64) -> i32 {
    let i = v as i32;
    if v < (i as f64) { i - 1 } else { i }
}

/// Exact `MathHelper.sqrt_double(double)` returning `f32`.
#[inline]
pub fn mc_sqrt_double(v: f64) -> f32 {
    v.sqrt() as f32
}

/// Lazily initialized 257-entry `MathHelper.field_181164_e` (`asin`) and
/// `MathHelper.field_181165_f` (`cos(asin)`) lookup tables (`MathHelper.java:398-406`).
fn atan2_tables() -> &'static ([f64; 257], [f64; 257]) {
    static TABLES: OnceLock<([f64; 257], [f64; 257])> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut asin_tbl = [0.0_f64; 257];
        let mut cos_tbl = [0.0_f64; 257];
        for i in 0..257 {
            let v = (i as f64) / 256.0;
            let a = v.asin();
            asin_tbl[i] = a;
            cos_tbl[i] = a.cos();
        }
        (asin_tbl, cos_tbl)
    })
}

/// Exact `MathHelper.func_181161_i(double)` fast inverse square root (`MathHelper.java:331-337`).
#[inline]
fn mc_fast_inv_sqrt(mut v: f64) -> f64 {
    let half = 0.5 * v;
    let bits = v.to_bits() as i64;
    let approx = 6910469410427058090_i64.wrapping_sub(bits >> 1);
    v = f64::from_bits(approx as u64);
    v * (1.5 - half * v * v)
}

/// Exact 1-to-1 port of vanilla 1.8.9 `MathHelper.atan2(double y, double x)`
/// (`MathHelper.java:282-329`).
pub fn mc_atan2(mut y: f64, mut x: f64) -> f64 {
    const BIAS: f64 = f64::from_bits(4805340802404319232_u64);
    let r2 = x * x + y * y;
    if r2.is_nan() {
        return f64::NAN;
    }
    let neg_y = y < 0.0;
    if neg_y {
        y = -y;
    }
    let neg_x = x < 0.0;
    if neg_x {
        x = -x;
    }
    let swap = y > x;
    if swap {
        std::mem::swap(&mut x, &mut y);
    }
    let inv_r = mc_fast_inv_sqrt(r2);
    x *= inv_r;
    y *= inv_r;
    let biased = BIAS + y;
    let idx = (biased.to_bits() as i32) as usize;
    if idx >= 257 {
        return f64::NAN;
    }
    let (asin_tbl, cos_tbl) = atan2_tables();
    let asin_v = asin_tbl[idx];
    let cos_v = cos_tbl[idx];
    let dy = biased - BIAS;
    let delta = y * cos_v - x * dy;
    let corr = (6.0 + delta * delta) * delta * 0.16666666666666666;
    let mut res = asin_v + corr;
    if swap {
        res = 1.5707963267948966 - res;
    }
    if neg_x {
        res = 3.141592653589793 - res;
    }
    if neg_y {
        res = -res;
    }
    res
}

/// Exact `java.util.Random` 48-bit LCG wrapper delegating to [`valkyria_core::JavaRandom`]
/// with `u64` seed and `u32` bound signatures for projectile dispersion simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(transparent)]
pub struct JavaRandom(valkyria_core::JavaRandom);

impl JavaRandom {
    /// Creates a new `JavaRandom` seeded identically to `new java.util.Random(seed)`.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self(valkyria_core::JavaRandom::from_u64(seed))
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

    /// Equivalent to `Random.nextInt(bound)` for `bound > 0`.
    #[inline]
    pub fn next_int(&mut self, bound: u32) -> u32 {
        self.0.next_int(bound as i32) as u32
    }

    /// Equivalent to `Random.nextGaussian()` (Marsaglia polar method).
    #[inline]
    pub fn next_gaussian(&mut self) -> f64 {
        self.0.next_gaussian()
    }
}

impl Default for JavaRandom {
    fn default() -> Self {
        Self::new(0x189_189_189)
    }
}

// ============================================================================
// 3. Complete 1.8.9 Food Catalog (All 32 Vanilla Foods) & Item Classification
// ============================================================================

/// Exact 1.8.9 properties of an `ItemFood` entry (`Item.java`, `ItemFood.java`,
/// `ItemSoup.java`, `ItemAppleGold.java`, `ItemFishFood.java`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoodProperties {
    /// Numeric 1.8.9 item ID.
    pub item_id: i16,
    /// Specific subtype metadata (`0` for non-subtype foods).
    pub metadata: i16,
    /// Vanilla identifier/variant name.
    pub name: &'static str,
    /// Hunger points restored (`ItemFood.healAmount`).
    pub heal_amount: i32,
    /// Saturation modifier (`ItemFood.saturationModifier`).
    /// Actual saturation added is `heal_amount * saturation_modifier * 2.0`.
    pub saturation_modifier: f32,
    /// Whether wolves can eat this meat (`ItemFood.isWolfsFavoriteMeat`).
    pub is_wolfs_favorite_meat: bool,
    /// Whether edible at full hunger (`ItemFood.alwaysEdible`, true for golden apples).
    pub always_edible: bool,
    /// Whether `Item.getHasSubtypes()` is true (controls `ITEM_CRACK` particle metadata).
    pub has_subtypes: bool,
    /// Container item returned upon finishing (`Some(281)` bowl for soups).
    pub return_item_id: Option<i16>,
    /// Post-eat potion effects `(effect_id, duration_ticks, amplifier, probability)`
    /// (`ItemFood.java:41-45`, `ItemAppleGold.java:27-41`, `ItemFishFood.java:39-48`).
    pub potion_effects: &'static [(u8, i32, u8, f32)],
}

/// All 32 edible food items/variants in Minecraft 1.8.9 (27 item IDs expanding
/// `golden_apple` x2, `fish` x4, and `cooked_fish` x2).
pub const ALL_FOODS: [FoodProperties; 32] = [
    FoodProperties { item_id: ITEM_APPLE, metadata: 0, name: "apple", heal_amount: 4, saturation_modifier: 0.3, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_MUSHROOM_STEW, metadata: 0, name: "mushroom_stew", heal_amount: 6, saturation_modifier: 0.6, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: Some(ITEM_BOWL), potion_effects: &[] },
    FoodProperties { item_id: ITEM_BREAD, metadata: 0, name: "bread", heal_amount: 5, saturation_modifier: 0.6, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_PORKCHOP, metadata: 0, name: "porkchop", heal_amount: 3, saturation_modifier: 0.3, is_wolfs_favorite_meat: true, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_COOKED_PORKCHOP, metadata: 0, name: "cooked_porkchop", heal_amount: 8, saturation_modifier: 0.8, is_wolfs_favorite_meat: true, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_GOLDEN_APPLE, metadata: 0, name: "golden_apple", heal_amount: 4, saturation_modifier: 1.2, is_wolfs_favorite_meat: false, always_edible: true, has_subtypes: true, return_item_id: None, potion_effects: &[(10, 100, 1, 1.0), (22, 2400, 0, 1.0)] },
    FoodProperties { item_id: ITEM_GOLDEN_APPLE, metadata: 1, name: "enchanted_golden_apple", heal_amount: 4, saturation_modifier: 1.2, is_wolfs_favorite_meat: false, always_edible: true, has_subtypes: true, return_item_id: None, potion_effects: &[(10, 600, 4, 1.0), (11, 6000, 0, 1.0), (12, 6000, 0, 1.0), (22, 2400, 0, 1.0)] },
    FoodProperties { item_id: ITEM_FISH, metadata: 0, name: "fish_cod", heal_amount: 2, saturation_modifier: 0.1, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: true, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_FISH, metadata: 1, name: "fish_salmon", heal_amount: 2, saturation_modifier: 0.1, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: true, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_FISH, metadata: 2, name: "fish_clownfish", heal_amount: 1, saturation_modifier: 0.1, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: true, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_FISH, metadata: 3, name: "fish_pufferfish", heal_amount: 1, saturation_modifier: 0.1, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: true, return_item_id: None, potion_effects: &[(19, 1200, 3, 1.0), (17, 300, 2, 1.0), (9, 300, 1, 1.0)] },
    FoodProperties { item_id: ITEM_COOKED_FISH, metadata: 0, name: "cooked_fish_cod", heal_amount: 5, saturation_modifier: 0.6, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: true, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_COOKED_FISH, metadata: 1, name: "cooked_fish_salmon", heal_amount: 6, saturation_modifier: 0.8, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: true, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_COOKIE, metadata: 0, name: "cookie", heal_amount: 2, saturation_modifier: 0.1, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_MELON, metadata: 0, name: "melon", heal_amount: 2, saturation_modifier: 0.3, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_BEEF, metadata: 0, name: "beef", heal_amount: 3, saturation_modifier: 0.3, is_wolfs_favorite_meat: true, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_COOKED_BEEF, metadata: 0, name: "cooked_beef", heal_amount: 8, saturation_modifier: 0.8, is_wolfs_favorite_meat: true, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_CHICKEN, metadata: 0, name: "chicken", heal_amount: 2, saturation_modifier: 0.3, is_wolfs_favorite_meat: true, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[(17, 600, 0, 0.3)] },
    FoodProperties { item_id: ITEM_COOKED_CHICKEN, metadata: 0, name: "cooked_chicken", heal_amount: 6, saturation_modifier: 0.6, is_wolfs_favorite_meat: true, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_ROTTEN_FLESH, metadata: 0, name: "rotten_flesh", heal_amount: 4, saturation_modifier: 0.1, is_wolfs_favorite_meat: true, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[(17, 600, 0, 0.8)] },
    FoodProperties { item_id: ITEM_SPIDER_EYE, metadata: 0, name: "spider_eye", heal_amount: 2, saturation_modifier: 0.8, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[(19, 100, 0, 1.0)] },
    FoodProperties { item_id: ITEM_CARROT, metadata: 0, name: "carrot", heal_amount: 3, saturation_modifier: 0.6, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_POTATO, metadata: 0, name: "potato", heal_amount: 1, saturation_modifier: 0.3, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_BAKED_POTATO, metadata: 0, name: "baked_potato", heal_amount: 5, saturation_modifier: 0.6, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_POISONOUS_POTATO, metadata: 0, name: "poisonous_potato", heal_amount: 2, saturation_modifier: 0.3, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[(19, 100, 0, 0.6)] },
    FoodProperties { item_id: ITEM_GOLDEN_CARROT, metadata: 0, name: "golden_carrot", heal_amount: 6, saturation_modifier: 1.2, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_PUMPKIN_PIE, metadata: 0, name: "pumpkin_pie", heal_amount: 8, saturation_modifier: 0.3, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_RABBIT, metadata: 0, name: "rabbit", heal_amount: 3, saturation_modifier: 0.3, is_wolfs_favorite_meat: true, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_COOKED_RABBIT, metadata: 0, name: "cooked_rabbit", heal_amount: 5, saturation_modifier: 0.6, is_wolfs_favorite_meat: true, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_RABBIT_STEW, metadata: 0, name: "rabbit_stew", heal_amount: 10, saturation_modifier: 0.6, is_wolfs_favorite_meat: false, always_edible: false, has_subtypes: false, return_item_id: Some(ITEM_BOWL), potion_effects: &[] },
    FoodProperties { item_id: ITEM_MUTTON, metadata: 0, name: "mutton", heal_amount: 2, saturation_modifier: 0.3, is_wolfs_favorite_meat: true, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
    FoodProperties { item_id: ITEM_COOKED_MUTTON, metadata: 0, name: "cooked_mutton", heal_amount: 6, saturation_modifier: 0.8, is_wolfs_favorite_meat: true, always_edible: false, has_subtypes: false, return_item_id: None, potion_effects: &[] },
];

/// Looks up the exact 1.8.9 `FoodProperties` for `(item_id, damage)`.
///
/// Mirrors vanilla fallback behavior for subtypes:
/// - `322` (`ItemAppleGold`): `damage > 0` maps to enchanted golden apple (meta 1).
/// - `349` (`ItemFishFood(false)`): unknown meta falls back to cod (meta 0).
/// - `350` (`ItemFishFood(true)`): meta 0 = cooked cod, meta 1 = cooked salmon;
///   meta 2/3 (`canCook() == false`) fall back to uncooked clownfish/pufferfish stats;
///   other meta falls back to cooked cod.
pub fn food_properties(item_id: i16, damage: i16) -> Option<FoodProperties> {
    match item_id {
        ITEM_GOLDEN_APPLE => {
            let idx = if damage > 0 { 6 } else { 5 };
            Some(ALL_FOODS[idx])
        }
        ITEM_FISH => {
            let idx = match damage {
                1 => 8,
                2 => 9,
                3 => 10,
                _ => 7,
            };
            Some(ALL_FOODS[idx])
        }
        ITEM_COOKED_FISH => {
            let idx = match damage {
                1 => 12,
                2 => 9,
                3 => 10,
                _ => 11,
            };
            Some(ALL_FOODS[idx])
        }
        _ => ALL_FOODS.iter().copied().find(|f| f.item_id == item_id),
    }
}

/// Returns `true` if `item_id` is any of the 1.8.9 `ItemFood` items.
#[inline]
pub fn is_food_item(item_id: i16) -> bool {
    food_properties(item_id, 0).is_some()
}

/// Returns `true` if `item_id` is one of the five 1.8.9 swords (`267, 268, 272, 276, 283`).
#[inline]
pub const fn is_sword(item_id: i16) -> bool {
    matches!(
        item_id,
        ITEM_IRON_SWORD
            | ITEM_WOODEN_SWORD
            | ITEM_STONE_SWORD
            | ITEM_DIAMOND_SWORD
            | ITEM_GOLDEN_SWORD
    )
}

/// Returns `true` if `(item_id, damage)` is a splash potion (`ItemPotion.isSplash`).
#[inline]
pub const fn is_splash_potion(item_id: i16, damage: i16) -> bool {
    item_id == ITEM_POTION && (damage & SPLASH_POTION_META_BIT) != 0
}

/// Returns `true` if `(item_id, damage)` is a drinkable potion (`373` without splash bit).
#[inline]
pub const fn is_drinkable_potion(item_id: i16, damage: i16) -> bool {
    item_id == ITEM_POTION && (damage & SPLASH_POTION_META_BIT) == 0
}

/// Returns `true` if `item_id` is an empty, water, or lava bucket (`325, 326, 327`).
#[inline]
pub const fn is_bucket(item_id: i16) -> bool {
    matches!(item_id, ITEM_BUCKET | ITEM_WATER_BUCKET | ITEM_LAVA_BUCKET)
}

/// High-level right-click usability classification for a 1.8.9 item stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsableItemCategory {
    /// Bow (`261`): continuous draw up to 72000 ticks, fires on release if charge >= 0.1.
    Bow,
    /// Any of the 32 foods: 32-tick eating countdown with crumbs & burp.
    Food,
    /// Drinkable potion (`373`, non-splash): 32-tick drinking countdown, returns glass bottle.
    DrinkablePotion,
    /// Milk bucket (`335`): 32-tick drinking countdown, returns empty bucket.
    MilkBucket,
    /// Sword (`267, 268, 272, 276, 283`): continuous blocking pose, 0.2x movement speed.
    SwordBlock,
    /// Instant throwable (`332, 344, 368, 384`, splash `373`).
    InstantThrowable(ProjectileKind),
    /// Eye of Ender (`381`): inserts into empty End Portal Frame (`120`, `meta & 4 == 0`),
    /// or throws `EntityEnderEye` into air when not targeting an End Portal Frame.
    EnderEye,
    /// Fishing rod (`346`): instant cast / reel toggle.
    FishingRod,
    /// Flint and steel (`259`): ignites air adjacent to targeted block face.
    FlintAndSteel,
    /// Empty (`325`), Water (`326`), or Lava (`327`) bucket.
    Bucket,
    /// Boat (`333`): places `EntityBoat` on raycasted water/block surface.
    Boat,
    /// Firework rocket (`401`): launches `EntityFireworkRocket` on block use.
    Firework,
    /// Non-usable / generic item.
    Other,
}

/// Classifies a 1.8.9 `(item_id, damage)` into its right-click behavior category.
pub fn classify_usable_item(item_id: i16, damage: i16) -> UsableItemCategory {
    if item_id == ITEM_BOW {
        UsableItemCategory::Bow
    } else if is_sword(item_id) {
        UsableItemCategory::SwordBlock
    } else if item_id == ITEM_MILK_BUCKET {
        UsableItemCategory::MilkBucket
    } else if is_drinkable_potion(item_id, damage) {
        UsableItemCategory::DrinkablePotion
    } else if is_splash_potion(item_id, damage) {
        UsableItemCategory::InstantThrowable(ProjectileKind::SplashPotion)
    } else if item_id == ITEM_SNOWBALL {
        UsableItemCategory::InstantThrowable(ProjectileKind::Snowball)
    } else if item_id == ITEM_EGG {
        UsableItemCategory::InstantThrowable(ProjectileKind::Egg)
    } else if item_id == ITEM_ENDER_PEARL {
        UsableItemCategory::InstantThrowable(ProjectileKind::EnderPearl)
    } else if item_id == ITEM_ENDER_EYE {
        UsableItemCategory::EnderEye
    } else if item_id == ITEM_EXPERIENCE_BOTTLE {
        UsableItemCategory::InstantThrowable(ProjectileKind::ExpBottle)
    } else if item_id == ITEM_FISHING_ROD {
        UsableItemCategory::FishingRod
    } else if item_id == ITEM_FLINT_AND_STEEL {
        UsableItemCategory::FlintAndSteel
    } else if is_bucket(item_id) {
        UsableItemCategory::Bucket
    } else if item_id == ITEM_BOAT {
        UsableItemCategory::Boat
    } else if item_id == ITEM_FIREWORKS {
        UsableItemCategory::Firework
    } else if is_food_item(item_id) {
        UsableItemCategory::Food
    } else {
        UsableItemCategory::Other
    }
}

// ============================================================================
// 4. Exact 1.8.9 Fluid & Block Raycast (`World.rayTraceBlocks`)
// ============================================================================

/// Block face enum with exact `EnumFacing.getIndex()` wire indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BlockFace {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl BlockFace {
    /// Returns the wire/protocol face index (`0..=5`).
    #[inline]
    pub const fn index(self) -> u8 {
        self as u8
    }

    /// Offsets a block coordinate by 1 block in this face's direction (`BlockPos.offset`).
    #[inline]
    pub const fn offset(self, pos: [i32; 3]) -> [i32; 3] {
        match self {
            BlockFace::Down => [pos[0], pos[1] - 1, pos[2]],
            BlockFace::Up => [pos[0], pos[1] + 1, pos[2]],
            BlockFace::North => [pos[0], pos[1], pos[2] - 1],
            BlockFace::South => [pos[0], pos[1], pos[2] + 1],
            BlockFace::West => [pos[0] - 1, pos[1], pos[2]],
            BlockFace::East => [pos[0] + 1, pos[1], pos[2]],
        }
    }
}

/// Block classification needed by `World.rayTraceBlocks`, `ItemBucket`,
/// `ItemFlintAndSteel`, and projectile collision/buoyancy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RaycastBlockKind {
    /// Air (`Material.air`): non-collidable, non-solid.
    Air,
    /// Full solid collidable block (stone, dirt, etc.).
    Solid,
    /// Non-solid block with selection bounds but no collision bounding box
    /// (e.g., tallgrass, flowers, torch, fire): ignored when
    /// `ignore_block_without_bounding_box == true`.
    NonSolidSelectable,
    /// Still/source water (`Material.water`, `BlockLiquid.LEVEL == 0`).
    WaterSource,
    /// Flowing water (`Material.water`, `BlockLiquid.LEVEL > 0`).
    WaterFlowing,
    /// Still/source lava (`Material.lava`, `BlockLiquid.LEVEL == 0`).
    LavaSource,
    /// Flowing lava (`Material.lava`, `BlockLiquid.LEVEL > 0`).
    LavaFlowing,
}

impl RaycastBlockKind {
    /// Returns `true` if this block is water (source or flowing).
    #[inline]
    pub const fn is_water(self) -> bool {
        matches!(self, RaycastBlockKind::WaterSource | RaycastBlockKind::WaterFlowing)
    }

    /// Returns `true` if this block is lava (source or flowing).
    #[inline]
    pub const fn is_lava(self) -> bool {
        matches!(self, RaycastBlockKind::LavaSource | RaycastBlockKind::LavaFlowing)
    }

    /// Returns `true` if this block is any liquid.
    #[inline]
    pub const fn is_liquid(self) -> bool {
        self.is_water() || self.is_lava()
    }

    /// Returns `true` if `Block.getCollisionBoundingBox(...) != null`.
    #[inline]
    pub const fn has_collision_box(self) -> bool {
        matches!(self, RaycastBlockKind::Solid)
    }

    /// Exact `Block.canCollideCheck(state, hitIfLiquid)` & `BlockLiquid.canCollideCheck`:
    /// liquids only collide when `stop_on_liquid == true && level == 0`.
    #[inline]
    pub const fn can_collide_check(self, stop_on_liquid: bool) -> bool {
        match self {
            RaycastBlockKind::Air => false,
            RaycastBlockKind::Solid | RaycastBlockKind::NonSolidSelectable => true,
            RaycastBlockKind::WaterSource | RaycastBlockKind::LavaSource => stop_on_liquid,
            RaycastBlockKind::WaterFlowing | RaycastBlockKind::LavaFlowing => false,
        }
    }
}

/// Read-only world block query trait for fluid/block raycasts and projectile simulation.
pub trait RaycastWorld {
    /// Returns the block kind at integer voxel coordinates `(x, y, z)`.
    fn block_at(&self, x: i32, y: i32, z: i32) -> RaycastBlockKind;

    /// Optional raw `(block_id, metadata)` lookup for block-specific item interactions
    /// (`ItemEnderEye` End Portal Frame `120` + `meta & 4`, `ItemBoat` snow layer `78`).
    ///
    /// Defaults to `None` for backwards compatibility with existing implementors.
    fn block_id_and_meta(&self, _x: i32, _y: i32, _z: i32) -> Option<(u16, u8)> {
        None
    }

    /// Returns `Some(true)` if `(x, y, z)` is a filled End Portal Frame (`120`, `meta & 4 != 0`),
    /// `Some(false)` if it is an empty End Portal Frame (`120`, `meta & 4 == 0`),
    /// or `None` if it is not an End Portal Frame (or block IDs are unavailable).
    fn end_portal_frame_has_eye(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        let (block_id, meta) = self.block_id_and_meta(x, y, z)?;
        if block_id == BLOCK_END_PORTAL_FRAME {
            Some((meta & END_PORTAL_FRAME_EYE_BIT) != 0)
        } else {
            None
        }
    }

    /// Returns `true` if `(x, y, z)` is `Blocks.snow_layer` (`78`), used by `ItemBoat.onItemRightClick`.
    fn is_snow_layer(&self, x: i32, y: i32, z: i32) -> bool {
        self.block_id_and_meta(x, y, z)
            .is_some_and(|(block_id, _)| block_id == BLOCK_SNOW_LAYER)
    }
}

/// Empty air world for open-air trajectory prediction and unit testing.
#[derive(Debug, Clone, Copy, Default)]
pub struct EmptyRaycastWorld;

impl RaycastWorld for EmptyRaycastWorld {
    #[inline]
    fn block_at(&self, _x: i32, _y: i32, _z: i32) -> RaycastBlockKind {
        RaycastBlockKind::Air
    }
}

/// Result of a block/fluid raycast (`MovingObjectPosition` for `BLOCK` hits).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RaycastHit {
    /// Hit block coordinates.
    pub block_pos: [i32; 3],
    /// Face of the block struck by the ray.
    pub face: BlockFace,
    /// Exact world-space impact point on the block's bounding face.
    pub hit_vec: [f64; 3],
    /// Classification of the block struck.
    pub block_kind: RaycastBlockKind,
}

/// Exact `Vec3.getIntermediateWithXValue`.
fn intermediate_x(a: [f64; 3], b: [f64; 3], x: f64) -> Option<[f64; 3]> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    if dx * dx < 1.0e-7 {
        return None;
    }
    let t = (x - a[0]) / dx;
    if (0.0..=1.0).contains(&t) {
        Some([a[0] + dx * t, a[1] + dy * t, a[2] + dz * t])
    } else {
        None
    }
}

/// Exact `Vec3.getIntermediateWithYValue`.
fn intermediate_y(a: [f64; 3], b: [f64; 3], y: f64) -> Option<[f64; 3]> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    if dy * dy < 1.0e-7 {
        return None;
    }
    let t = (y - a[1]) / dy;
    if (0.0..=1.0).contains(&t) {
        Some([a[0] + dx * t, a[1] + dy * t, a[2] + dz * t])
    } else {
        None
    }
}

/// Exact `Vec3.getIntermediateWithZValue`.
fn intermediate_z(a: [f64; 3], b: [f64; 3], z: f64) -> Option<[f64; 3]> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    if dz * dz < 1.0e-7 {
        return None;
    }
    let t = (z - a[2]) / dz;
    if (0.0..=1.0).contains(&t) {
        Some([a[0] + dx * t, a[1] + dy * t, a[2] + dz * t])
    } else {
        None
    }
}

#[inline]
fn sq_dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

/// Exact `Block.collisionRayTrace` against a full `[0, 1]^3` unit block at `block_pos`.
fn unit_block_ray_trace(
    block_pos: [i32; 3],
    block_kind: RaycastBlockKind,
    start: [f64; 3],
    end: [f64; 3],
) -> Option<RaycastHit> {
    let a = [
        start[0] - block_pos[0] as f64,
        start[1] - block_pos[1] as f64,
        start[2] - block_pos[2] as f64,
    ];
    let b = [
        end[0] - block_pos[0] as f64,
        end[1] - block_pos[1] as f64,
        end[2] - block_pos[2] as f64,
    ];

    let v_west = intermediate_x(a, b, 0.0)
        .filter(|v| v[1] >= 0.0 && v[1] <= 1.0 && v[2] >= 0.0 && v[2] <= 1.0);
    let v_east = intermediate_x(a, b, 1.0)
        .filter(|v| v[1] >= 0.0 && v[1] <= 1.0 && v[2] >= 0.0 && v[2] <= 1.0);
    let v_down = intermediate_y(a, b, 0.0)
        .filter(|v| v[0] >= 0.0 && v[0] <= 1.0 && v[2] >= 0.0 && v[2] <= 1.0);
    let v_up = intermediate_y(a, b, 1.0)
        .filter(|v| v[0] >= 0.0 && v[0] <= 1.0 && v[2] >= 0.0 && v[2] <= 1.0);
    let v_north = intermediate_z(a, b, 0.0)
        .filter(|v| v[0] >= 0.0 && v[0] <= 1.0 && v[1] >= 0.0 && v[1] <= 1.0);
    let v_south = intermediate_z(a, b, 1.0)
        .filter(|v| v[0] >= 0.0 && v[0] <= 1.0 && v[1] >= 0.0 && v[1] <= 1.0);

    let candidates: [(Option<[f64; 3]>, BlockFace); 6] = [
        (v_west, BlockFace::West),
        (v_east, BlockFace::East),
        (v_down, BlockFace::Down),
        (v_up, BlockFace::Up),
        (v_north, BlockFace::North),
        (v_south, BlockFace::South),
    ];

    let mut best: Option<([f64; 3], BlockFace, f64)> = None;
    for (cand, face) in candidates {
        if let Some(v) = cand {
            let d = sq_dist(a, v);
            if best.is_none_or(|(_, _, best_d)| d < best_d) {
                best = Some((v, face, d));
            }
        }
    }

    best.map(|(v, face, _)| RaycastHit {
        block_pos,
        face,
        hit_vec: [
            v[0] + block_pos[0] as f64,
            v[1] + block_pos[1] as f64,
            v[2] + block_pos[2] as f64,
        ],
        block_kind,
    })
}

/// Exact 1-to-1 port of `World.rayTraceBlocks(Vec3, Vec3, boolean stopOnLiquid,
/// boolean ignoreBlockWithoutBoundingBox, false)`.
///
/// Used by:
/// - `ItemBucket.onItemRightClick` via `Item.getMovingObjectPositionFromPlayer`
///   (`stop_on_liquid = true, ignore_block_without_bounding_box = false` for empty bucket;
///    `stop_on_liquid = false, ignore_block_without_bounding_box = true` for full bucket)
/// - `EntityArrow.onUpdate` (`stop_on_liquid = false, ignore_block_without_bounding_box = true`)
/// - `EntityThrowable.onUpdate` & `EntityFishHook.onUpdate` (`false, false`)
pub fn raycast_blocks_with_liquids(
    world: &impl RaycastWorld,
    mut start: [f64; 3],
    end: [f64; 3],
    stop_on_liquid: bool,
    ignore_block_without_bounding_box: bool,
) -> Option<RaycastHit> {
    if start[0].is_nan()
        || start[1].is_nan()
        || start[2].is_nan()
        || end[0].is_nan()
        || end[1].is_nan()
        || end[2].is_nan()
    {
        return None;
    }

    let end_x = mc_floor_double(end[0]);
    let end_y = mc_floor_double(end[1]);
    let end_z = mc_floor_double(end[2]);

    let mut cur_x = mc_floor_double(start[0]);
    let mut cur_y = mc_floor_double(start[1]);
    let mut cur_z = mc_floor_double(start[2]);

    let start_kind = world.block_at(cur_x, cur_y, cur_z);
    if (!ignore_block_without_bounding_box || start_kind.has_collision_box())
        && start_kind.can_collide_check(stop_on_liquid)
        && let Some(hit) = unit_block_ray_trace([cur_x, cur_y, cur_z], start_kind, start, end)
    {
        return Some(hit);
    }

    let mut steps = 200_i32;
    while steps >= 0 {
        steps -= 1;
        if start[0].is_nan() || start[1].is_nan() || start[2].is_nan() {
            return None;
        }
        if cur_x == end_x && cur_y == end_y && cur_z == end_z {
            return None;
        }

        let mut step_x = true;
        let mut step_y = true;
        let mut step_z = true;
        let mut next_x = 999.0_f64;
        let mut next_y = 999.0_f64;
        let mut next_z = 999.0_f64;

        if end_x > cur_x {
            next_x = cur_x as f64 + 1.0;
        } else if end_x < cur_x {
            next_x = cur_x as f64;
        } else {
            step_x = false;
        }

        if end_y > cur_y {
            next_y = cur_y as f64 + 1.0;
        } else if end_y < cur_y {
            next_y = cur_y as f64;
        } else {
            step_y = false;
        }

        if end_z > cur_z {
            next_z = cur_z as f64 + 1.0;
        } else if end_z < cur_z {
            next_z = cur_z as f64;
        } else {
            step_z = false;
        }

        let mut tx = 999.0_f64;
        let mut ty = 999.0_f64;
        let mut tz = 999.0_f64;
        let dx = end[0] - start[0];
        let dy = end[1] - start[1];
        let dz = end[2] - start[2];

        if step_x {
            tx = (next_x - start[0]) / dx;
        }
        if step_y {
            ty = (next_y - start[1]) / dy;
        }
        if step_z {
            tz = (next_z - start[2]) / dz;
        }

        // Exact vanilla IEEE 0.0 / -0.0 guard (World.java lines 687-697:
        // Java `var == -0.0` is true for BOTH `+0.0` and `-0.0`).
        if tx == 0.0 {
            tx = -1.0e-4;
        }
        if ty == 0.0 {
            ty = -1.0e-4;
        }
        if tz == 0.0 {
            tz = -1.0e-4;
        }

        let face = if tx < ty && tx < tz {
            let f = if end_x > cur_x {
                BlockFace::West
            } else {
                BlockFace::East
            };
            start = [next_x, start[1] + dy * tx, start[2] + dz * tx];
            f
        } else if ty < tz {
            let f = if end_y > cur_y {
                BlockFace::Down
            } else {
                BlockFace::Up
            };
            start = [start[0] + dx * ty, next_y, start[2] + dz * ty];
            f
        } else {
            let f = if end_z > cur_z {
                BlockFace::North
            } else {
                BlockFace::South
            };
            start = [start[0] + dx * tz, start[1] + dy * tz, next_z];
            f
        };

        cur_x = mc_floor_double(start[0]) - if face == BlockFace::East { 1 } else { 0 };
        cur_y = mc_floor_double(start[1]) - if face == BlockFace::Up { 1 } else { 0 };
        cur_z = mc_floor_double(start[2]) - if face == BlockFace::South { 1 } else { 0 };

        let kind = world.block_at(cur_x, cur_y, cur_z);
        if (!ignore_block_without_bounding_box || kind.has_collision_box())
            && kind.can_collide_check(stop_on_liquid)
            && let Some(hit) = unit_block_ray_trace([cur_x, cur_y, cur_z], kind, start, end)
        {
            return Some(hit);
        }
    }

    None
}

/// Exact `Item.getMovingObjectPositionFromPlayer(World, EntityPlayer, boolean useLiquids)`.
///
/// Casts a `5.0`-block look ray from `eye_pos` along `(yaw, pitch)` with
/// `stop_on_liquid = use_liquids` and `ignore_block_without_bounding_box = !use_liquids`.
pub fn player_item_raycast(
    world: &impl RaycastWorld,
    eye_pos: [f64; 3],
    yaw: f32,
    pitch: f32,
    use_liquids: bool,
) -> Option<RaycastHit> {
    let f2 = mc_cos(-yaw * DEG_TO_RAD_F32 - PI_F32);
    let f3 = mc_sin(-yaw * DEG_TO_RAD_F32 - PI_F32);
    let f4 = -mc_cos(-pitch * DEG_TO_RAD_F32);
    let f5 = mc_sin(-pitch * DEG_TO_RAD_F32);
    let vx = (f3 * f4) as f64;
    let vy = f5 as f64;
    let vz = (f2 * f4) as f64;
    let end = [
        eye_pos[0] + vx * ITEM_RAYCAST_REACH,
        eye_pos[1] + vy * ITEM_RAYCAST_REACH,
        eye_pos[2] + vz * ITEM_RAYCAST_REACH,
    ];
    raycast_blocks_with_liquids(world, eye_pos, end, use_liquids, !use_liquids)
}

// ============================================================================
// 5. 1-to-1 Client Projectile Ballistics (`ProjectileKind`, `ProjectileState`)
// ============================================================================

/// All vanilla 1.8.9 player-fired/thrown projectile types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectileKind {
    /// `EntityArrow` (fired from `ItemBow`).
    Arrow,
    /// `EntitySnowball` (thrown from `ItemSnowball`).
    Snowball,
    /// `EntityEgg` (thrown from `ItemEgg`).
    Egg,
    /// `EntityEnderPearl` (thrown from `ItemEnderPearl`).
    EnderPearl,
    /// `EntityEnderEye` (thrown from `ItemEnderEye`, flies through blocks toward Stronghold).
    EnderEye,
    /// `EntityPotion` (thrown from splash `ItemPotion`).
    SplashPotion,
    /// `EntityExpBottle` (thrown from `ItemExpBottle`).
    ExpBottle,
    /// `EntityFishHook` (cast from `ItemFishingRod`).
    FishingBobber,
}

impl ProjectileKind {
    /// Bounding-box width & height (`setSize(w, h)`).
    #[inline]
    pub const fn hitbox_size(self) -> f32 {
        match self {
            ProjectileKind::Arrow => 0.5,
            ProjectileKind::Snowball
            | ProjectileKind::Egg
            | ProjectileKind::EnderPearl
            | ProjectileKind::EnderEye
            | ProjectileKind::SplashPotion
            | ProjectileKind::ExpBottle
            | ProjectileKind::FishingBobber => 0.25,
        }
    }

    /// Per-tick air drag scalar.
    ///
    /// - `EntityArrow` & `EntityThrowable`: `0.99F`
    /// - `EntityFishHook`: `0.92F` (`EntityFishHook.java` line 306)
    /// - `EntityEnderEye`: `1.0F` (no drag in `EntityEnderEye.onUpdate`)
    #[inline]
    pub const fn air_drag(self) -> f32 {
        match self {
            ProjectileKind::FishingBobber => 0.92,
            ProjectileKind::EnderEye => 1.0,
            ProjectileKind::Arrow
            | ProjectileKind::Snowball
            | ProjectileKind::Egg
            | ProjectileKind::EnderPearl
            | ProjectileKind::SplashPotion
            | ProjectileKind::ExpBottle => 0.99,
        }
    }

    /// Per-tick water drag scalar.
    ///
    /// - `EntityArrow`: `0.6F`
    /// - `EntityThrowable` subclasses: `0.8F`
    /// - `EntityFishHook`: `0.92F * 0.9 = 0.828F` (plus extra `0.8` factor on `motionY`)
    /// - `EntityEnderEye`: `1.0F` (no water drag in `EntityEnderEye.onUpdate`)
    #[inline]
    pub const fn water_drag(self) -> f32 {
        match self {
            ProjectileKind::Arrow => 0.6,
            ProjectileKind::EnderEye => 1.0,
            ProjectileKind::Snowball
            | ProjectileKind::Egg
            | ProjectileKind::EnderPearl
            | ProjectileKind::SplashPotion
            | ProjectileKind::ExpBottle => 0.8,
            ProjectileKind::FishingBobber => 0.92 * 0.9,
        }
    }

    /// Per-tick downward gravity acceleration (`getGravityVelocity()` / `EntityArrow` `0.05F`).
    ///
    /// Note for `FishingBobber`: in decompiled 1.8.9 `EntityFishHook.java` (line 432),
    /// vertical acceleration is `0.03999999910593033 * (submerged * 2.0 - 1.0)` applied
    /// before `0.92F` drag (effective air drop `-0.04F`, buoyant `+0.04F` in water).
    /// This getter returns `0.04` for `FishingBobber` to match decompiled 1.8.9.
    #[inline]
    pub const fn gravity(self) -> f32 {
        match self {
            ProjectileKind::Arrow | ProjectileKind::SplashPotion => 0.05,
            ProjectileKind::Snowball | ProjectileKind::Egg | ProjectileKind::EnderPearl => 0.03,
            ProjectileKind::EnderEye => 0.0,
            ProjectileKind::ExpBottle => 0.07,
            ProjectileKind::FishingBobber => 0.04,
        }
    }

    /// Base throw/launch velocity scalar passed to `setThrowableHeading` / `handleHookCasting`.
    /// For `Arrow`, this is the max-charge launch speed (`1.0 * 2.0 * 1.5 = 3.0`).
    #[inline]
    pub const fn default_launch_velocity(self) -> f32 {
        match self {
            ProjectileKind::Arrow => 3.0,
            ProjectileKind::Snowball
            | ProjectileKind::Egg
            | ProjectileKind::EnderPearl
            | ProjectileKind::FishingBobber => 1.5,
            ProjectileKind::EnderEye => 0.0,
            ProjectileKind::SplashPotion => 0.5,
            ProjectileKind::ExpBottle => 0.7,
        }
    }

    /// Pitch offset in degrees (`EntityThrowable.getInaccuracy()`, `-20.0F` for
    /// splash potions and XP bottles so they arc upward when thrown level).
    #[inline]
    pub const fn pitch_offset(self) -> f32 {
        match self {
            ProjectileKind::SplashPotion | ProjectileKind::ExpBottle => -20.0,
            ProjectileKind::Arrow
            | ProjectileKind::Snowball
            | ProjectileKind::Egg
            | ProjectileKind::EnderPearl
            | ProjectileKind::EnderEye
            | ProjectileKind::FishingBobber => 0.0,
        }
    }
}

/// Outcome of advancing a `ProjectileState` by one 50ms game tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectileTickResult {
    /// Block struck during this tick, if any.
    pub impact: Option<RaycastHit>,
    /// Whether the projectile was immersed in water on this tick.
    pub in_water: bool,
    /// Optional impact sound (e.g., `"random.bowhit"` when an arrow embeds in a block).
    pub sound: Option<ItemUseSound>,
    /// Number of water bubble particles spawned this tick (`4` for moving arrow/throwable in water).
    pub water_bubble_particles: u8,
    /// Number of crit trail particles spawned this tick (`4` for critical arrow in flight).
    pub crit_particles: u8,
}

/// Complete client-side 1.8.9 projectile simulation state (`EntityArrow`,
/// `EntityThrowable`, `EntityFishHook`).
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectileState {
    pub kind: ProjectileKind,
    pub pos: [f64; 3],
    pub prev_pos: [f64; 3],
    pub motion: [f64; 3],
    pub yaw: f32,
    pub prev_yaw: f32,
    pub pitch: f32,
    pub prev_pitch: f32,
    pub in_ground: bool,
    pub in_tile: Option<[i32; 3]>,
    pub ticks_in_air: u32,
    pub ticks_in_ground: u32,
    pub arrow_shake: u8,
    pub is_critical: bool,
    pub on_fire: bool,
    pub on_ground: bool,
    pub collided_horizontally: bool,
    pub alive: bool,
}

impl ProjectileState {
    /// Spawns an arrow from a player's bow release (`new EntityArrow(world, player, charge * 2.0F)`).
    ///
    /// Pass `rng = Some(...)` for vanilla Gaussian dispersion (`inaccuracy = 1.0`),
    /// or `rng = None` for exact zero-spread trajectory prediction.
    pub fn from_bow_shot(
        eye_pos: [f64; 3],
        player_yaw: f32,
        player_pitch: f32,
        charge: f32,
        rng: Option<&mut JavaRandom>,
    ) -> Self {
        let spawn = Self::compute_spawn_pos(eye_pos, player_yaw);
        let rad_yaw = player_yaw / 180.0_f32 * PI_F32;
        let rad_pitch = player_pitch / 180.0_f32 * PI_F32;
        let dx = (-mc_sin(rad_yaw) * mc_cos(rad_pitch)) as f64;
        let dz = (mc_cos(rad_yaw) * mc_cos(rad_pitch)) as f64;
        let dy = (-mc_sin(rad_pitch)) as f64;

        let mut state = Self::new_raw(ProjectileKind::Arrow, spawn);
        state.is_critical = charge == 1.0_f32;
        let inaccuracy = if rng.is_some() { 1.0_f32 } else { 0.0_f32 };
        // EntityArrow(world, shooter, charge * 2.0F) calls setThrowableHeading(..., var3 * 1.5F, 1.0F)
        state.set_throwable_heading(dx, dy, dz, (charge * 2.0_f32) * 1.5_f32, inaccuracy, rng);
        state
    }

    /// Spawns a throwable (`Snowball`, `Egg`, `EnderPearl`, `SplashPotion`, `ExpBottle`)
    /// or `FishingBobber` from a player (`EntityThrowable(world, shooter)` /
    /// `EntityFishHook(world, angler)`).
    ///
    /// Pass `rng = Some(...)` for vanilla Gaussian dispersion (`inaccuracy = 1.0`),
    /// or `rng = None` for exact zero-spread trajectory prediction.
    pub fn from_player_throw(
        kind: ProjectileKind,
        eye_pos: [f64; 3],
        player_yaw: f32,
        player_pitch: f32,
        rng: Option<&mut JavaRandom>,
    ) -> Self {
        if kind == ProjectileKind::Arrow {
            return Self::from_bow_shot(eye_pos, player_yaw, player_pitch, 1.0, rng);
        }
        if kind == ProjectileKind::EnderEye {
            return Self::from_ender_eye(eye_pos);
        }
        let spawn = Self::compute_spawn_pos(eye_pos, player_yaw);
        let rad_yaw = player_yaw / 180.0_f32 * PI_F32;
        let rad_pitch = player_pitch / 180.0_f32 * PI_F32;
        let rad_pitch_y = (player_pitch + kind.pitch_offset()) / 180.0_f32 * PI_F32;
        let scale = 0.4_f32;
        let dx = (-mc_sin(rad_yaw) * mc_cos(rad_pitch) * scale) as f64;
        let dz = (mc_cos(rad_yaw) * mc_cos(rad_pitch) * scale) as f64;
        let dy = (-mc_sin(rad_pitch_y) * scale) as f64;

        let mut state = Self::new_raw(kind, spawn);
        let inaccuracy = if rng.is_some() { 1.0_f32 } else { 0.0_f32 };
        state.set_throwable_heading(dx, dy, dz, kind.default_launch_velocity(), inaccuracy, rng);
        state
    }

    /// Spawns an Eye of Ender entity at the player's position (`new EntityEnderEye(world, player.posX, player.posY, player.posZ)`).
    pub fn from_ender_eye(player_pos: [f64; 3]) -> Self {
        Self::new_raw(ProjectileKind::EnderEye, player_pos)
    }

    /// Constructs a projectile directly from world position and velocity (e.g., from `S0E` + `S12`).
    pub fn from_pos_and_velocity(kind: ProjectileKind, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let mut state = Self::new_raw(kind, pos);
        state.set_velocity(motion[0], motion[1], motion[2]);
        state
    }

    fn new_raw(kind: ProjectileKind, pos: [f64; 3]) -> Self {
        Self {
            kind,
            pos,
            prev_pos: pos,
            motion: [0.0; 3],
            yaw: 0.0,
            prev_yaw: 0.0,
            pitch: 0.0,
            prev_pitch: 0.0,
            in_ground: false,
            in_tile: None,
            ticks_in_air: 0,
            ticks_in_ground: 0,
            arrow_shake: 0,
            is_critical: false,
            on_fire: false,
            on_ground: false,
            collided_horizontally: false,
            alive: true,
        }
    }

    /// Exact initial spawn offset shared by `EntityArrow`, `EntityThrowable`, and `EntityFishHook`.
    #[inline]
    pub fn compute_spawn_pos(eye_pos: [f64; 3], player_yaw: f32) -> [f64; 3] {
        let rad = player_yaw / 180.0_f32 * PI_F32;
        [
            eye_pos[0] - (mc_cos(rad) * 0.16_f32) as f64,
            eye_pos[1] - SPAWN_Y_OFFSET,
            eye_pos[2] - (mc_sin(rad) * 0.16_f32) as f64,
        ]
    }

    /// Exact `IProjectile.setThrowableHeading` / `EntityFishHook.handleHookCasting`.
    pub fn set_throwable_heading(
        &mut self,
        mut x: f64,
        mut y: f64,
        mut z: f64,
        velocity: f32,
        inaccuracy: f32,
        mut rng: Option<&mut JavaRandom>,
    ) {
        let len = mc_sqrt_double(x * x + y * y + z * z) as f64;
        if len > 0.0 {
            x /= len;
            y /= len;
            z /= len;
        }
        if inaccuracy > 0.0
            && let Some(r) = rng.as_deref_mut()
        {
            if self.kind == ProjectileKind::Arrow {
                // EntityArrow lines 111-113 multiply nextGaussian() by (nextBoolean() ? -1 : 1)
                let sx = if r.next_boolean() { -1.0 } else { 1.0 };
                x += r.next_gaussian() * sx * GAUSSIAN_SPREAD_SCALE * inaccuracy as f64;
                let sy = if r.next_boolean() { -1.0 } else { 1.0 };
                y += r.next_gaussian() * sy * GAUSSIAN_SPREAD_SCALE * inaccuracy as f64;
                let sz = if r.next_boolean() { -1.0 } else { 1.0 };
                z += r.next_gaussian() * sz * GAUSSIAN_SPREAD_SCALE * inaccuracy as f64;
            } else {
                x += r.next_gaussian() * GAUSSIAN_SPREAD_SCALE * inaccuracy as f64;
                y += r.next_gaussian() * GAUSSIAN_SPREAD_SCALE * inaccuracy as f64;
                z += r.next_gaussian() * GAUSSIAN_SPREAD_SCALE * inaccuracy as f64;
            }
        }
        let vel = velocity as f64;
        x *= vel;
        y *= vel;
        z *= vel;
        self.motion = [x, y, z];
        let (yaw, pitch) = Self::orientation_from_motion(x, y, z);
        self.prev_yaw = yaw;
        self.yaw = yaw;
        self.prev_pitch = pitch;
        self.pitch = pitch;
        self.ticks_in_ground = 0;
    }

    /// Exact `EntityArrow.setVelocity` / `EntityThrowable.setVelocity`.
    pub fn set_velocity(&mut self, vx: f64, vy: f64, vz: f64) {
        self.motion = [vx, vy, vz];
        if self.prev_pitch == 0.0 && self.prev_yaw == 0.0 {
            let (yaw, pitch) = Self::orientation_from_motion(vx, vy, vz);
            self.prev_yaw = yaw;
            self.yaw = yaw;
            self.prev_pitch = pitch;
            self.pitch = pitch;
            self.ticks_in_ground = 0;
        }
    }

    /// Exact 1.8.9 `MathHelper.atan2` flight yaw & pitch computation:
    /// ```text
    /// horiz = MathHelper.sqrt_double(motionX^2 + motionZ^2)
    /// yaw   = (float)(MathHelper.atan2(motionX, motionZ) * 180.0 / 3.1415927410125732)
    /// pitch = (float)(MathHelper.atan2(motionY, horiz)   * 180.0 / 3.1415927410125732)
    /// ```
    #[inline]
    pub fn orientation_from_motion(vx: f64, vy: f64, vz: f64) -> (f32, f32) {
        let horiz = mc_sqrt_double(vx * vx + vz * vz) as f64;
        let yaw = (mc_atan2(vx, vz) * 180.0 / PI_F32_AS_F64) as f32;
        let pitch = (mc_atan2(vy, horiz) * 180.0 / PI_F32_AS_F64) as f32;
        (yaw, pitch)
    }

    /// Applies exact 1.8.9 wrapped `0.2F` interpolation toward the velocity vector's
    /// `(yaw, pitch)` (`EntityArrow` lines 336-357, `EntityThrowable` lines 196-217,
    /// `EntityFishHook` lines 284-305).
    fn update_flight_orientation(&mut self) {
        let (target_yaw, target_pitch) =
            Self::orientation_from_motion(self.motion[0], self.motion[1], self.motion[2]);

        while target_pitch - self.prev_pitch < -180.0_f32 {
            self.prev_pitch -= 360.0_f32;
        }
        while target_pitch - self.prev_pitch >= 180.0_f32 {
            self.prev_pitch += 360.0_f32;
        }
        while target_yaw - self.prev_yaw < -180.0_f32 {
            self.prev_yaw -= 360.0_f32;
        }
        while target_yaw - self.prev_yaw >= 180.0_f32 {
            self.prev_yaw += 360.0_f32;
        }

        self.pitch = self.prev_pitch + (target_pitch - self.prev_pitch) * 0.2_f32;
        self.yaw = self.prev_yaw + (target_yaw - self.prev_yaw) * 0.2_f32;
    }

    /// Checks whether the projectile's AABB overlaps any water block (`Entity.handleWaterMovement`,
    /// `Entity.java:301, 750-764`), evaluated BEFORE advancing position.
    fn is_aabb_in_water(&self, world: &impl RaycastWorld) -> bool {
        let size = self.kind.hitbox_size();
        let water_bb = Aabb::for_entity(self.pos[0], self.pos[1], self.pos[2], size, size)
            .expand(0.0, -0.4000000059604645, 0.0)
            .contract(0.001, 0.001, 0.001);
        let min_x = mc_floor_double(water_bb.min_x);
        let max_x = mc_floor_double(water_bb.max_x + 1.0);
        let min_y = mc_floor_double(water_bb.min_y);
        let max_y = mc_floor_double(water_bb.max_y + 1.0);
        let min_z = mc_floor_double(water_bb.min_z);
        let max_z = mc_floor_double(water_bb.max_z + 1.0);
        for bx in min_x..max_x {
            for by in min_y..max_y {
                for bz in min_z..max_z {
                    if world.block_at(bx, by, bz).is_water() {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Exact Y -> X -> Z AABB collision movement for `EntityFishHook` (`EntityFishHook.java:279` ->
    /// `Entity.moveEntity`), updating `self.pos`, `self.on_ground`, `self.collided_horizontally`,
    /// and zeroing collided velocity components.
    fn move_bobber_aabb(&mut self, world: &impl RaycastWorld) {
        let half_w = (self.kind.hitbox_size() as f64) * 0.5;
        let h = self.kind.hitbox_size() as f64;
        let mut bb = Aabb::new(
            self.pos[0] - half_w,
            self.pos[1],
            self.pos[2] - half_w,
            self.pos[0] + half_w,
            self.pos[1] + h,
            self.pos[2] + half_w,
        );

        let orig_x = self.motion[0];
        let orig_y = self.motion[1];
        let orig_z = self.motion[2];
        let mut dx = orig_x;
        let mut dy = orig_y;
        let mut dz = orig_z;

        let query = bb.add_coord(dx, dy, dz);
        let min_bx = mc_floor_double(query.min_x);
        let max_bx = mc_floor_double(query.max_x);
        let min_by = mc_floor_double(query.min_y);
        let max_by = mc_floor_double(query.max_y);
        let min_bz = mc_floor_double(query.min_z);
        let max_bz = mc_floor_double(query.max_z);

        let mut boxes = Vec::new();
        for bx in min_bx..=max_bx {
            for by in min_by..=max_by {
                for bz in min_bz..=max_bz {
                    if world.block_at(bx, by, bz).has_collision_box() {
                        let unit = Aabb::new(
                            bx as f64,
                            by as f64,
                            bz as f64,
                            (bx + 1) as f64,
                            (by + 1) as f64,
                            (bz + 1) as f64,
                        );
                        if unit.intersects(&query) {
                            boxes.push(unit);
                        }
                    }
                }
            }
        }

        for b in &boxes {
            dy = b.calculate_y_offset(&bb, dy);
        }
        bb = bb.offset(0.0, dy, 0.0);

        for b in &boxes {
            dx = b.calculate_x_offset(&bb, dx);
        }
        bb = bb.offset(dx, 0.0, 0.0);

        for b in &boxes {
            dz = b.calculate_z_offset(&bb, dz);
        }
        bb = bb.offset(0.0, 0.0, dz);

        self.pos = [
            (bb.min_x + bb.max_x) * 0.5,
            bb.min_y,
            (bb.min_z + bb.max_z) * 0.5,
        ];
        self.collided_horizontally = orig_x != dx || orig_z != dz;
        let collided_vertically = orig_y != dy;
        self.on_ground = collided_vertically && orig_y < 0.0;

        if orig_x != dx {
            self.motion[0] = 0.0;
        }
        if orig_y != dy {
            self.motion[1] = 0.0;
        }
        if orig_z != dz {
            self.motion[2] = 0.0;
        }
    }

    /// Computes water submersion fraction across 5 vertical slices of a `0.25 x 0.25`
    /// fishing bobber AABB (`EntityFishHook.java` lines 311-323).
    fn fish_hook_water_submersion(&self, world: &impl RaycastWorld) -> f64 {
        let half_w = (self.kind.hitbox_size() as f64) * 0.5;
        let h = self.kind.hitbox_size() as f64;
        let min_x = mc_floor_double(self.pos[0] - half_w);
        let max_x = mc_floor_double(self.pos[0] + half_w);
        let min_z = mc_floor_double(self.pos[2] - half_w);
        let max_z = mc_floor_double(self.pos[2] + half_w);
        let base_y = self.pos[1];

        let slices = 5_i32;
        let mut submersion = 0.0_f64;
        for i in 0..slices {
            let sy0 = base_y + h * (i as f64) / (slices as f64);
            let sy1 = base_y + h * ((i + 1) as f64) / (slices as f64);
            let y0 = mc_floor_double(sy0);
            let y1 = mc_floor_double(sy1);
            'slice: for bx in min_x..=max_x {
                for by in y0..=y1 {
                    for bz in min_z..=max_z {
                        if world.block_at(bx, by, bz).is_water() {
                            submersion += 1.0 / (slices as f64);
                            break 'slice;
                        }
                    }
                }
            }
        }
        submersion
    }

    /// Advances the projectile by one 50ms vanilla 1.8.9 client tick (`onUpdate`).
    pub fn tick(
        &mut self,
        world: &impl RaycastWorld,
        mut rng: Option<&mut JavaRandom>,
    ) -> ProjectileTickResult {
        let mut res = ProjectileTickResult {
            impact: None,
            in_water: false,
            sound: None,
            water_bubble_particles: 0,
            crit_particles: 0,
        };

        if !self.alive {
            return res;
        }

        self.prev_pos = self.pos;
        self.prev_yaw = self.yaw;
        self.prev_pitch = self.pitch;

        // Entity.java:301 (super.onUpdate() -> handleWaterMovement()): detect AABB water overlap
        // BEFORE advancing position.
        let in_water_before_move = self.is_aabb_in_water(world);

        if self.kind == ProjectileKind::Arrow && self.prev_pitch == 0.0 && self.prev_yaw == 0.0 {
            let (yaw, pitch) =
                Self::orientation_from_motion(self.motion[0], self.motion[1], self.motion[2]);
            self.prev_yaw = yaw;
            self.yaw = yaw;
            self.prev_pitch = pitch;
            self.pitch = pitch;
        }

        if self.arrow_shake > 0 {
            self.arrow_shake -= 1;
        }

        if self.in_ground {
            let still_supported = self
                .in_tile
                .is_some_and(|[tx, ty, tz]| world.block_at(tx, ty, tz).has_collision_box());
            if still_supported {
                self.ticks_in_ground += 1;
                if self.ticks_in_ground >= 1200 {
                    self.alive = false;
                }
                return res;
            }
            // Supporting block was broken: release projectile with 0..0.2x random velocity
            self.in_ground = false;
            self.in_tile = None;
            let (rx, ry, rz) = if let Some(r) = rng.as_deref_mut() {
                (
                    (r.next_float() * 0.2_f32) as f64,
                    (r.next_float() * 0.2_f32) as f64,
                    (r.next_float() * 0.2_f32) as f64,
                )
            } else {
                (0.1, 0.1, 0.1)
            };
            self.motion[0] *= rx;
            self.motion[1] *= ry;
            self.motion[2] *= rz;
            self.ticks_in_ground = 0;
            self.ticks_in_air = 0;
        }

        self.ticks_in_air += 1;

        // EntityEnderEye.onUpdate() flies straight through blocks with no drag/gravity
        if self.kind == ProjectileKind::EnderEye {
            self.pos[0] += self.motion[0];
            self.pos[1] += self.motion[1];
            self.pos[2] += self.motion[2];
            self.update_flight_orientation();
            res.in_water = in_water_before_move;
            if in_water_before_move {
                res.water_bubble_particles = 4;
            }
            return res;
        }

        let next_pos = [
            self.pos[0] + self.motion[0],
            self.pos[1] + self.motion[1],
            self.pos[2] + self.motion[2],
        ];
        let ignore_no_bb = self.kind == ProjectileKind::Arrow;
        let hit = raycast_blocks_with_liquids(world, self.pos, next_pos, false, ignore_no_bb);

        if let Some(hit) = hit {
            res.impact = Some(hit);
            match self.kind {
                ProjectileKind::Arrow => {
                    self.in_tile = Some(hit.block_pos);
                    self.motion[0] = (hit.hit_vec[0] - self.pos[0]) as f32 as f64;
                    self.motion[1] = (hit.hit_vec[1] - self.pos[1]) as f32 as f64;
                    self.motion[2] = (hit.hit_vec[2] - self.pos[2]) as f32 as f64;
                    let dist = mc_sqrt_double(
                        self.motion[0] * self.motion[0]
                            + self.motion[1] * self.motion[1]
                            + self.motion[2] * self.motion[2],
                    ) as f64;
                    if dist > 0.0 {
                        self.pos[0] -= self.motion[0] / dist * ARROW_HIT_BACKOFF;
                        self.pos[1] -= self.motion[1] / dist * ARROW_HIT_BACKOFF;
                        self.pos[2] -= self.motion[2] / dist * ARROW_HIT_BACKOFF;
                    }
                    let rf = rng.as_deref_mut().map_or(0.5_f32, JavaRandom::next_float);
                    res.sound = Some(ItemUseSound {
                        name: "random.bowhit",
                        volume: 1.0,
                        pitch: 1.2_f32 / (rf * 0.2_f32 + 0.9_f32),
                        position: Some(self.pos),
                    });
                    self.in_ground = true;
                    self.arrow_shake = 7;
                    self.is_critical = false;
                    // EntityArrow.java:333-387: NO early return — execution continues into
                    // pos += motion, orientation update, water drag, and gravity!
                }
                ProjectileKind::FishingBobber => {
                    // EntityFishHook.java:278: sets inGround = true without setting inTile/xTile/yTile/zTile
                    // (vanilla leaves inTile = null), so on the next tick the inGround check releases the bobber.
                    self.in_ground = true;
                    return res;
                }
                ProjectileKind::Snowball
                | ProjectileKind::Egg
                | ProjectileKind::EnderPearl
                | ProjectileKind::EnderEye
                | ProjectileKind::SplashPotion
                | ProjectileKind::ExpBottle => {
                    // EntityThrowable.java:185-242: onImpact() marks entity dead (setDead())
                    // and does NOT snap pos or early-return — execution continues into
                    // pos += motion, orientation update, water/air drag, and gravity!
                    self.alive = false;
                }
            }
        }

        if self.kind == ProjectileKind::Arrow && self.is_critical {
            res.crit_particles = 4;
        }

        // Advance position: EntityFishHook uses AABB moveEntity (EntityFishHook.java:279);
        // other projectiles advance pos += motion directly.
        if self.kind == ProjectileKind::FishingBobber {
            self.move_bobber_aabb(world);
        } else {
            self.pos[0] += self.motion[0];
            self.pos[1] += self.motion[1];
            self.pos[2] += self.motion[2];
        }

        // Update flight pitch/yaw orientation via atan2 + 0.2F wrapped lerp
        self.update_flight_orientation();

        // Apply drag and gravity
        match self.kind {
            ProjectileKind::FishingBobber => {
                let mut drag = if self.on_ground || self.collided_horizontally {
                    0.5_f32
                } else {
                    0.92_f32
                };
                let submerged = self.fish_hook_water_submersion(world);
                res.in_water = submerged > 0.0;
                let buoyancy = submerged * 2.0 - 1.0;
                self.motion[1] += FISH_HOOK_BUOYANCY_ACCEL * buoyancy;
                if submerged > 0.0 {
                    drag = ((drag as f64) * 0.9) as f32;
                    self.motion[1] *= 0.8;
                }
                let d = drag as f64;
                self.motion[0] *= d;
                self.motion[1] *= d;
                self.motion[2] *= d;
            }
            _ => {
                let in_water = in_water_before_move;
                res.in_water = in_water;

                let drag = if in_water {
                    res.water_bubble_particles = 4;
                    if self.kind == ProjectileKind::Arrow {
                        self.on_fire = false;
                    }
                    self.kind.water_drag()
                } else {
                    self.kind.air_drag()
                };

                let d = drag as f64;
                self.motion[0] *= d;
                self.motion[1] *= d;
                self.motion[2] *= d;
                self.motion[1] -= self.kind.gravity() as f64;
            }
        }

        res
    }
}

/// A single sampled tick along a predicted projectile arc.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrajectoryPoint {
    pub tick: u32,
    pub pos: [f64; 3],
    pub motion: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub in_water: bool,
}

/// Deterministic client trajectory prediction result.
#[derive(Debug, Clone, PartialEq)]
pub struct TrajectoryPrediction {
    /// Sampled points starting at tick `0` (launch position) through impact or `max_ticks`.
    pub points: Vec<TrajectoryPoint>,
    /// First block hit along the trajectory, if any.
    pub impact: Option<RaycastHit>,
    /// Tick index on which impact occurred, if any.
    pub impact_tick: Option<u32>,
}

/// Predicts the deterministic trajectory of `initial` through `world` for up to `max_ticks`.
#[cfg(test)]
fn predict_trajectory(
    mut state: ProjectileState,
    world: &impl RaycastWorld,
    max_ticks: u32,
) -> TrajectoryPrediction {
    let mut points = Vec::with_capacity((max_ticks as usize).min(256) + 1);
    points.push(TrajectoryPoint {
        tick: 0,
        pos: state.pos,
        motion: state.motion,
        yaw: state.yaw,
        pitch: state.pitch,
        in_water: false,
    });

    let mut impact = None;
    let mut impact_tick = None;

    for tick in 1..=max_ticks {
        let step = state.tick(world, None);
        points.push(TrajectoryPoint {
            tick,
            pos: state.pos,
            motion: state.motion,
            yaw: state.yaw,
            pitch: state.pitch,
            in_water: step.in_water,
        });
        if let Some(hit) = step.impact {
            impact = Some(hit);
            impact_tick = Some(tick);
            break;
        }
        if !state.alive || state.in_ground {
            break;
        }
    }

    TrajectoryPrediction {
        points,
        impact,
        impact_tick,
    }
}

/// Convenience trajectory predictor directly from a player's pose, projectile kind,
/// and optional bow charge (`0.1..=1.0`, ignored for non-arrows).
#[cfg(test)]
fn predict_player_trajectory(
    world: &impl RaycastWorld,
    kind: ProjectileKind,
    eye_pos: [f64; 3],
    player_yaw: f32,
    player_pitch: f32,
    bow_charge: f32,
    max_ticks: u32,
) -> TrajectoryPrediction {
    let initial = match kind {
        ProjectileKind::Arrow => {
            ProjectileState::from_bow_shot(eye_pos, player_yaw, player_pitch, bow_charge, None)
        }
        other => ProjectileState::from_player_throw(other, eye_pos, player_yaw, player_pitch, None),
    };
    predict_trajectory(initial, world, max_ticks)
}

// ============================================================================
// 6. Full Client Item-Use State Machine (`UsableItemController`)
// ============================================================================

/// Exact `net.minecraft.item.EnumAction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ItemUseAction {
    #[default]
    None,
    Eat,
    Drink,
    Block,
    Bow,
}

/// Minimal held item stack snapshot passed into `UsableItemController`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldItemStack {
    pub slot: u8,
    pub item_id: i16,
    pub damage: i16,
    pub count: u8,
}

impl HeldItemStack {
    pub const fn new(slot: u8, item_id: i16, damage: i16, count: u8) -> Self {
        Self {
            slot,
            item_id,
            damage,
            count,
        }
    }
}

/// Player state snapshot needed for 1-to-1 item-use decisions, sounds, particles, and raycasts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerUseContext {
    pub pos: [f64; 3],
    pub eye_height: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub food_level: i32,
    pub disable_damage: bool,
    pub is_creative_mode: bool,
    pub is_spectator: bool,
    pub can_edit_blocks: bool,
    pub has_arrows: bool,
    pub has_infinity: bool,
    pub in_nether: bool,
}

impl Default for PlayerUseContext {
    fn default() -> Self {
        Self {
            pos: [0.0, 64.0, 0.0],
            eye_height: 1.62,
            yaw: 0.0,
            pitch: 0.0,
            food_level: 20,
            disable_damage: false,
            is_creative_mode: false,
            is_spectator: false,
            can_edit_blocks: true,
            has_arrows: true,
            has_infinity: false,
            in_nether: false,
        }
    }
}

impl PlayerUseContext {
    /// Returns the player's eye position `(posX, posY + eyeHeight, posZ)`.
    #[inline]
    pub fn eye_pos(&self) -> [f64; 3] {
        [self.pos[0], self.pos[1] + self.eye_height as f64, self.pos[2]]
    }

    /// Exact `EntityPlayer.canEat(boolean ignoreHunger)`.
    #[inline]
    pub const fn can_eat(&self, always_edible: bool) -> bool {
        (always_edible || self.food_level < 20) && !self.disable_damage
    }
}

/// Outbound 1.8.9 client packets emitted by `UsableItemController`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ItemUsePacket {
    /// `C08PacketPlayerBlockPlacement(heldItem)` — sentinel `(-1, -1, -1)`, face `255`.
    UseItem {
        slot: u8,
        item_id: i16,
        damage: i16,
        count: u8,
    },
    /// `C08PacketPlayerBlockPlacement(pos, face, heldItem, hitX, hitY, hitZ)`.
    UseItemOnBlock {
        pos: [i32; 3],
        face: BlockFace,
        cursor: [f32; 3],
        slot: u8,
        item_id: i16,
        damage: i16,
        count: u8,
    },
    /// `C07PacketPlayerDigging(RELEASE_USE_ITEM (5), (0, 0, 0), DOWN (0))`.
    ReleaseUseItem {
        status: u8,
        pos: [i32; 3],
        face: BlockFace,
    },
    /// `C0APacketAnimation` client hand swing.
    SwingArm,
}

impl ItemUsePacket {
    /// Constructs the exact vanilla `C07PacketPlayerDigging.Action.RELEASE_USE_ITEM` packet.
    #[inline]
    pub const fn release_use_item() -> Self {
        Self::ReleaseUseItem {
            status: C07_STATUS_RELEASE_USE_ITEM,
            pos: [0, 0, 0],
            face: BlockFace::Down,
        }
    }
}

/// Client sound event emitted during item use (`World.playSoundAtEntity` / `playSoundEffect`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemUseSound {
    pub name: &'static str,
    pub volume: f32,
    pub pitch: f32,
    /// `None` = entity-centered (`playSoundAtEntity`), `Some([x, y, z])` = world position.
    pub position: Option<[f64; 3]>,
}

/// Exact `EnumParticleTypes.ITEM_CRACK` eating crumb particle (`EntityPlayer.updateItemUse`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemCrackParticle {
    pub pos: [f64; 3],
    pub velocity: [f64; 3],
    pub item_id: i16,
    /// Present only when `Item.getHasSubtypes()` is true (`golden_apple`, `fish`, `cooked_fish`).
    pub metadata: Option<i16>,
}

/// Summary of a bow release (`ItemBow.onPlayerStoppedUsing`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BowReleaseInfo {
    pub ticks_drawn: i32,
    pub charge: f32,
    pub is_critical: bool,
    pub fired: bool,
}

/// Exact 1-to-1 port of `EntityEnderEye` server homing & despawn state
/// (`EntityEnderEye.java` lines 12-169).
#[derive(Debug, Clone, PartialEq)]
pub struct EnderEyeHomingState {
    pub pos: [f64; 3],
    pub prev_pos: [f64; 3],
    pub motion: [f64; 3],
    pub yaw: f32,
    pub prev_yaw: f32,
    pub pitch: f32,
    pub prev_pitch: f32,
    pub target_x: f64,
    pub target_y: f64,
    pub target_z: f64,
    pub despawn_timer: i32,
    /// `true` = drops `Items.ender_eye` (`4/5 = 80%`); `false` = shatters with auxSFX `2003` (`1/5 = 20%`).
    pub shatter_or_drop: bool,
    pub alive: bool,
}

impl EnderEyeHomingState {
    /// Constructs a new `EntityEnderEye` at `(player.posX, player.posY, player.posZ)`
    /// and initializes its homing target via `EntityEnderEye.moveTowards(BlockPos)`.
    pub fn spawn_towards(
        player_pos: [f64; 3],
        stronghold_pos: [i32; 3],
        rng: &mut JavaRandom,
    ) -> Self {
        let mut state = Self {
            pos: player_pos,
            prev_pos: player_pos,
            motion: [0.0; 3],
            yaw: 0.0,
            prev_yaw: 0.0,
            pitch: 0.0,
            prev_pitch: 0.0,
            target_x: 0.0,
            target_y: 0.0,
            target_z: 0.0,
            despawn_timer: 0,
            shatter_or_drop: true,
            alive: true,
        };
        state.move_towards(stronghold_pos, rng);
        state
    }

    /// Exact `EntityEnderEye.moveTowards(BlockPos)` (`EntityEnderEye.java` lines 46-65).
    pub fn move_towards(&mut self, stronghold_pos: [i32; 3], rng: &mut JavaRandom) {
        let tx = stronghold_pos[0] as f64;
        let ty = stronghold_pos[1] as f64;
        let tz = stronghold_pos[2] as f64;
        let dx = tx - self.pos[0];
        let dz = tz - self.pos[2];
        let dist = mc_sqrt_double(dx * dx + dz * dz);
        if dist > 12.0_f32 {
            let d = dist as f64;
            self.target_x = self.pos[0] + dx / d * 12.0;
            self.target_z = self.pos[2] + dz / d * 12.0;
            self.target_y = self.pos[1] + 8.0;
        } else {
            self.target_x = tx;
            self.target_y = ty;
            self.target_z = tz;
        }
        self.despawn_timer = 0;
        self.shatter_or_drop = rng.next_int(5) > 0;
    }

    /// Exact `EntityEnderEye.onUpdate()` server homing tick (`EntityEnderEye.java` lines 80-169).
    /// Returns `Some(true)` if it despawned dropping an Eye of Ender, `Some(false)` if it
    /// shattered (`auxSFX 2003`), or `None` while still flying.
    pub fn tick_homing(&mut self) -> Option<bool> {
        if !self.alive {
            return None;
        }
        self.prev_pos = self.pos;
        self.prev_yaw = self.yaw;
        self.prev_pitch = self.pitch;

        self.pos[0] += self.motion[0];
        self.pos[1] += self.motion[1];
        self.pos[2] += self.motion[2];

        let horiz = mc_sqrt_double(self.motion[0] * self.motion[0] + self.motion[2] * self.motion[2]);
        let target_yaw = (mc_atan2(self.motion[0], self.motion[2]) * 180.0 / PI_F32_AS_F64) as f32;
        let target_pitch = (mc_atan2(self.motion[1], horiz as f64) * 180.0 / PI_F32_AS_F64) as f32;

        while target_pitch - self.prev_pitch < -180.0_f32 {
            self.prev_pitch -= 360.0_f32;
        }
        while target_pitch - self.prev_pitch >= 180.0_f32 {
            self.prev_pitch += 360.0_f32;
        }
        while target_yaw - self.prev_yaw < -180.0_f32 {
            self.prev_yaw -= 360.0_f32;
        }
        while target_yaw - self.prev_yaw >= 180.0_f32 {
            self.prev_yaw += 360.0_f32;
        }
        self.pitch = self.prev_pitch + (target_pitch - self.prev_pitch) * 0.2_f32;
        self.yaw = self.prev_yaw + (target_yaw - self.prev_yaw) * 0.2_f32;

        let dx = self.target_x - self.pos[0];
        let dz = self.target_z - self.pos[2];
        let dist = (dx * dx + dz * dz).sqrt() as f32;
        let angle = (mc_atan2(dz, dx) as f32) as f64;
        let mut speed = (horiz as f64) + ((dist as f64) - (horiz as f64)) * 0.0025;
        if dist < 1.0_f32 {
            speed *= 0.8;
            self.motion[1] *= 0.8;
        }
        self.motion[0] = angle.cos() * speed;
        self.motion[2] = angle.sin() * speed;
        if self.pos[1] < self.target_y {
            self.motion[1] += (1.0 - self.motion[1]) * 0.014999999664723873;
        } else {
            self.motion[1] += (-1.0 - self.motion[1]) * 0.014999999664723873;
        }

        self.despawn_timer += 1;
        if self.despawn_timer > 80 {
            self.alive = false;
            return Some(self.shatter_or_drop);
        }
        None
    }
}

/// Client-predicted boat placement result (`ItemBoat.onItemRightClick`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedBoatInfo {
    /// Spawn position `(x + 0.5, y + 1.0, z + 0.5)`.
    pub pos: [f64; 3],
    /// Quantized cardinal boat yaw `(((floor(yaw * 4 / 360 + 0.5) & 3) - 1) * 90)`.
    pub yaw: f32,
}

/// Client-predicted bucket interaction outcome (`ItemBucket.onItemRightClick`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BucketAction {
    ScoopedWater([i32; 3]),
    ScoopedLava([i32; 3]),
    PlacedWater([i32; 3]),
    PlacedLava([i32; 3]),
    VaporizedWater([i32; 3]),
}

/// Aggregated effects emitted by one right-click, tick, release, or completion step.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItemUseOutput {
    pub packets: Vec<ItemUsePacket>,
    pub sounds: Vec<ItemUseSound>,
    pub particles: Vec<ItemCrackParticle>,
    pub swing_arm: bool,
    pub spawned_projectile: Option<ProjectileState>,
    pub consumed_one: bool,
    /// `true` when firing a bow in Survival without Infinity (`ItemBow.onPlayerStoppedUsing`
    /// calls `inventory.consumeInventoryItem(Items.arrow)` instead of decrementing the bow).
    pub consumed_arrow: bool,
    pub replacement_item: Option<HeldItemStack>,
    pub bow_release: Option<BowReleaseInfo>,
    pub bucket_action: Option<BucketAction>,
    pub ignited_block: Option<[i32; 3]>,
    /// Set when `ItemEnderEye.onItemUse` inserts an Eye of Ender into an empty End Portal Frame (`120`).
    pub inserted_ender_eye: Option<[i32; 3]>,
    /// Set when `ItemBoat.onItemRightClick` places a boat onto water or a block surface.
    pub placed_boat: Option<PlacedBoatInfo>,
    /// Set when `ItemFirework.onItemUse` launches a firework rocket at `(hit_pos + cursor)`.
    pub launched_firework: Option<[f64; 3]>,
    pub finished_consume: bool,
}

/// Exact 1-to-1 `ItemBow.onPlayerStoppedUsing` charge curve:
/// ```text
/// f = ticks_drawn / 20.0
/// f = (f * f + f * 2.0) / 3.0
/// min(f, 1.0)
/// ```
#[inline]
fn bow_charge_from_ticks(ticks_drawn: i32) -> f32 {
    let f = (ticks_drawn.max(0) as f32) / 20.0_f32;
    let charge = (f * f + f * 2.0_f32) / 3.0_f32;
    if charge > 1.0_f32 { 1.0_f32 } else { charge }
}

/// Exact `Vec3.rotatePitch(float)` used in `EntityPlayer.updateItemUse`.
#[inline]
fn rotate_vec_pitch(v: [f64; 3], pitch_rad: f32) -> [f64; 3] {
    let c = mc_cos(pitch_rad) as f64;
    let s = mc_sin(pitch_rad) as f64;
    [v[0], v[1] * c + v[2] * s, v[2] * c - v[1] * s]
}

/// Exact `Vec3.rotateYaw(float)` used in `EntityPlayer.updateItemUse`.
#[inline]
fn rotate_vec_yaw(v: [f64; 3], yaw_rad: f32) -> [f64; 3] {
    let c = mc_cos(yaw_rad) as f64;
    let s = mc_sin(yaw_rad) as f64;
    [v[0] * c + v[2] * s, v[1], v[2] * c - v[0] * s]
}

/// Complete 1.8.9 client item-use state machine (`EntityPlayer` item-in-use +
/// `PlayerControllerMP` right-click/release + `Item*` client-side effects).
#[derive(Debug, Clone, PartialEq)]
pub struct UsableItemController {
    /// Active item currently held in use (`EntityPlayer.itemInUse`).
    active_item: Option<HeldItemStack>,
    /// Current `EnumAction` (`Eat`, `Drink`, `Block`, `Bow`, or `None`).
    action: ItemUseAction,
    /// Maximum duration for the active item (`32` or `72000`).
    max_use_duration: i32,
    /// Remaining countdown ticks (`EntityPlayer.itemInUseCount`).
    remaining_ticks: i32,
    /// Client fishing bobber cast state (`EntityPlayer.fishEntity != null`).
    fishing_bobber_active: bool,
    /// Vanilla 4-tick right-click repeat delay (`Minecraft.rightClickDelayTimer`).
    right_click_delay_timer: u8,
    /// Whether reaching `remaining_ticks == 0` completes locally (true for standalone
    /// client simulation; set false if waiting strictly for server `S19` status `9`).
    pub finish_locally_on_zero: bool,
    /// Deterministic RNG matching vanilla `itemRand` / `Entity.rand`.
    pub rng: JavaRandom,
}

impl Default for UsableItemController {
    fn default() -> Self {
        Self::new()
    }
}

impl UsableItemController {
    /// Creates a fresh idle `UsableItemController`.
    pub fn new() -> Self {
        Self {
            active_item: None,
            action: ItemUseAction::None,
            max_use_duration: 0,
            remaining_ticks: 0,
            fishing_bobber_active: false,
            right_click_delay_timer: 0,
            finish_locally_on_zero: false,
            rng: JavaRandom::default(),
        }
    }

    /// Creates a `UsableItemController` with an explicit RNG seed.
    pub fn with_seed(seed: u64) -> Self {
        Self {
            rng: JavaRandom::new(seed),
            ..Self::new()
        }
    }

    /// Returns `true` when an item is actively held in use (`EntityPlayer.isUsingItem()`).
    #[inline]
    pub const fn is_using_item(&self) -> bool {
        self.active_item.is_some()
    }

    /// Returns `true` when actively blocking with a sword (`EntityPlayer.isBlocking()`).
    #[inline]
    pub const fn is_blocking(&self) -> bool {
        self.active_item.is_some() && matches!(self.action, ItemUseAction::Block)
    }

    /// Returns the active `ItemUseAction`.
    #[inline]
    pub const fn active_action(&self) -> ItemUseAction {
        self.action
    }

    /// Returns the active item stack being used, if any.
    #[inline]
    pub const fn active_item(&self) -> Option<HeldItemStack> {
        self.active_item
    }

    /// Returns `EntityPlayer.itemInUseCount` (remaining ticks).
    #[inline]
    pub const fn remaining_ticks(&self) -> i32 {
        self.remaining_ticks
    }

    /// Returns `EntityPlayer.getItemInUseDuration()` (`max_use_duration - remaining_ticks`).
    #[inline]
    pub const fn ticks_used(&self) -> i32 {
        if self.active_item.is_some() {
            self.max_use_duration - self.remaining_ticks
        } else {
            0
        }
    }

    /// Returns the current bow charge in `[0.0, 1.0]`, or `0.0` if not drawing a bow.
    #[inline]
    pub fn current_bow_charge(&self) -> f32 {
        if self.active_item.is_some() && self.action == ItemUseAction::Bow {
            bow_charge_from_ticks(self.ticks_used())
        } else {
            0.0
        }
    }

    /// Exact `EntityPlayerSP.onLivingUpdate` movement multiplier: `0.2` while
    /// `is_using_item()` (and not riding), otherwise `1.0`.
    #[inline]
    pub const fn movement_speed_multiplier(&self, is_riding: bool) -> f32 {
        if self.is_using_item() && !is_riding {
            ITEM_USE_MOVEMENT_MULTIPLIER
        } else {
            1.0
        }
    }

    /// Returns whether a fishing bobber is currently cast out.
    #[inline]
    pub const fn is_fishing_bobber_active(&self) -> bool {
        self.fishing_bobber_active
    }

    /// Synchronizes fishing bobber state from server entity spawn/despawn.
    #[inline]
    pub fn set_fishing_bobber_active(&mut self, active: bool) {
        self.fishing_bobber_active = active;
    }

    /// Returns the remaining `Minecraft.rightClickDelayTimer` ticks.
    #[inline]
    pub const fn right_click_delay_timer(&self) -> u8 {
        self.right_click_delay_timer
    }

    /// Clears active item-use state (`EntityPlayer.clearItemInUse()`).
    pub fn clear_item_use(&mut self) {
        self.active_item = None;
        self.action = ItemUseAction::None;
        self.max_use_duration = 0;
        self.remaining_ticks = 0;
    }

    /// Handles a right-click on a targeted block face (`Minecraft.rightClickMouse`
    /// `BLOCK` branch -> `PlayerControllerMP.onPlayerRightClick`).
    ///
    /// Specifically implements `ItemFlintAndSteel.onItemUse`:
    /// - Emits `C08` (`UseItemOnBlock`) + `SwingArm`.
    /// - If `world.block_at(hit_pos.offset(face)) == Air` and `ctx.can_edit_blocks`,
    ///   emits `"fire.ignite"` at block center `(x + 0.5, y + 0.5, z + 0.5)` with
    ///   volume `1.0` and pitch `rand.nextFloat() * 0.4 + 0.8`.
    pub fn on_right_click_block(
        &mut self,
        held: HeldItemStack,
        hit_pos: [i32; 3],
        face: BlockFace,
        cursor: [f32; 3],
        ctx: &PlayerUseContext,
        world: &impl RaycastWorld,
    ) -> ItemUseOutput {
        let mut out = ItemUseOutput::default();
        if ctx.is_spectator {
            return out;
        }
        self.right_click_delay_timer = RIGHT_CLICK_DELAY_TICKS;

        if held.item_id == ITEM_FLINT_AND_STEEL {
            out.packets.push(ItemUsePacket::UseItemOnBlock {
                pos: hit_pos,
                face,
                cursor,
                slot: held.slot,
                item_id: held.item_id,
                damage: held.damage,
                count: held.count,
            });
            let target = face.offset(hit_pos);
            if ctx.can_edit_blocks {
                if world.block_at(target[0], target[1], target[2]) == RaycastBlockKind::Air {
                    let pitch = self.rng.next_float() * 0.4_f32 + 0.8_f32;
                    out.sounds.push(ItemUseSound {
                        name: "fire.ignite",
                        volume: 1.0,
                        pitch,
                        position: Some([
                            target[0] as f64 + 0.5,
                            target[1] as f64 + 0.5,
                            target[2] as f64 + 0.5,
                        ]),
                    });
                    out.ignited_block = Some(target);
                }
                out.swing_arm = true;
                out.packets.push(ItemUsePacket::SwingArm);
            }
            return out;
        }

        // ItemEnderEye.onItemUse (ItemEnderEye.java lines 22-106):
        // Clicking an empty End Portal Frame (120, meta & 4 == 0) inserts the eye into the frame
        // (returning true -> C08 UseItemOnBlock + C0A SwingArm) and does NOT throw into the air!
        // Clicking an already-filled End Portal Frame (120, meta & 4 != 0) does NOT insert AND
        // onItemRightClick guards against throwing when looking at Blocks.end_portal_frame.
        if held.item_id == ITEM_ENDER_EYE {
            if let Some(has_eye) = world.end_portal_frame_has_eye(hit_pos[0], hit_pos[1], hit_pos[2])
            {
                out.packets.push(ItemUsePacket::UseItemOnBlock {
                    pos: hit_pos,
                    face,
                    cursor,
                    slot: held.slot,
                    item_id: held.item_id,
                    damage: held.damage,
                    count: held.count,
                });
                if !has_eye && ctx.can_edit_blocks && held.count > 0 {
                    out.inserted_ender_eye = Some(hit_pos);
                    if !ctx.is_creative_mode {
                        out.consumed_one = true;
                    }
                    out.swing_arm = true;
                    out.packets.push(ItemUsePacket::SwingArm);
                }
                return out;
            }
            // Non-EndPortalFrame block: onItemUse returns false -> falls through to sendUseItem ->
            // ItemEnderEye.onItemRightClick throws EntityEnderEye into the air!
            return self.on_right_click_item(held, ctx, world);
        }

        // ItemFirework.onItemUse (ItemFirework.java lines 17-29):
        // Spawns EntityFireworkRocket at (pos + cursor) on server, decrements stack in Survival
        // (never Creative), and returns false on client (world.isRemote) -> ZERO C0A SwingArm!
        if held.item_id == ITEM_FIREWORKS {
            out.packets.push(ItemUsePacket::UseItemOnBlock {
                pos: hit_pos,
                face,
                cursor,
                slot: held.slot,
                item_id: held.item_id,
                damage: held.damage,
                count: held.count,
            });
            if held.count > 0 {
                out.launched_firework = Some([
                    hit_pos[0] as f64 + cursor[0] as f64,
                    hit_pos[1] as f64 + cursor[1] as f64,
                    hit_pos[2] as f64 + cursor[2] as f64,
                ]);
                if !ctx.is_creative_mode {
                    out.consumed_one = true;
                }
            }
            return out;
        }

        // For non-block-special items, fall back to standard item right-click
        self.on_right_click_item(held, ctx, world)
    }

    /// Handles a right-click item use (`PlayerControllerMP.sendUseItem` +
    /// `Item.onItemRightClick`).
    ///
    /// Covers bows, all 32 foods, drinkable & splash potions, milk buckets,
    /// sword blocking, instant throwables, fishing rod cast/reel toggle, and
    /// empty/water/lava buckets with `raycast_blocks_with_liquids`.
    pub fn on_right_click_item(
        &mut self,
        held: HeldItemStack,
        ctx: &PlayerUseContext,
        world: &impl RaycastWorld,
    ) -> ItemUseOutput {
        let mut out = ItemUseOutput::default();
        if ctx.is_spectator || held.count == 0 {
            return out;
        }

        self.right_click_delay_timer = RIGHT_CLICK_DELAY_TICKS;

        // PlayerControllerMP.sendUseItem always queues C08(-1, -1, -1, face=255, held)
        out.packets.push(ItemUsePacket::UseItem {
            slot: held.slot,
            item_id: held.item_id,
            damage: held.damage,
            count: held.count,
        });

        match classify_usable_item(held.item_id, held.damage) {
            UsableItemCategory::Bow => {
                if ctx.is_creative_mode || ctx.has_arrows {
                    self.start_using(held, ItemUseAction::Bow, CONTINUOUS_USE_DURATION);
                }
            }
            UsableItemCategory::Food => {
                if let Some(food) = food_properties(held.item_id, held.damage)
                    && ctx.can_eat(food.always_edible)
                {
                    self.start_using(held, ItemUseAction::Eat, CONSUME_USE_DURATION);
                }
            }
            UsableItemCategory::DrinkablePotion | UsableItemCategory::MilkBucket => {
                self.start_using(held, ItemUseAction::Drink, CONSUME_USE_DURATION);
            }
            UsableItemCategory::SwordBlock => {
                self.start_using(held, ItemUseAction::Block, CONTINUOUS_USE_DURATION);
            }
            UsableItemCategory::InstantThrowable(proj_kind) => {
                // ItemEnderPearl.onItemRightClick returns early in creative mode!
                if proj_kind == ProjectileKind::EnderPearl && ctx.is_creative_mode {
                    return out;
                }
                if !ctx.is_creative_mode {
                    out.consumed_one = true;
                }
                let pitch = 0.4_f32 / (self.rng.next_float() * 0.4_f32 + 0.8_f32);
                out.sounds.push(ItemUseSound {
                    name: "random.bow",
                    volume: 0.5,
                    pitch,
                    position: None,
                });
                // Vanilla ItemSnowball / ItemEgg / ItemEnderPearl / ItemPotion / ItemExpBottle
                // do NOT call player.swingItem() -> emit ZERO C0A packets.
                out.spawned_projectile = Some(ProjectileState::from_player_throw(
                    proj_kind,
                    ctx.eye_pos(),
                    ctx.yaw,
                    ctx.pitch,
                    Some(&mut self.rng),
                ));
            }
            UsableItemCategory::EnderEye => {
                // ItemEnderEye.onItemRightClick (ItemEnderEye.java lines 109-134):
                // First raycasts with useLiquids = false; if targeting ANY End Portal Frame (120),
                // returns early without throwing into the air!
                if let Some(hit) = player_item_raycast(world, ctx.eye_pos(), ctx.yaw, ctx.pitch, false)
                    && world
                        .end_portal_frame_has_eye(hit.block_pos[0], hit.block_pos[1], hit.block_pos[2])
                        .is_some()
                {
                    return out;
                }
                if !ctx.is_creative_mode {
                    out.consumed_one = true;
                }
                let pitch = 0.4_f32 / (self.rng.next_float() * 0.4_f32 + 0.8_f32);
                out.sounds.push(ItemUseSound {
                    name: "random.bow",
                    volume: 0.5,
                    pitch,
                    position: None,
                });
                // Vanilla ItemEnderEye.onItemRightClick does NOT call player.swingItem() -> ZERO C0A.
                out.spawned_projectile = Some(ProjectileState::from_ender_eye(ctx.pos));
            }
            UsableItemCategory::FishingRod => {
                if self.fishing_bobber_active {
                    // Reel in: single C0A SwingArm AFTER C08, no bow sound (ItemFishingRod.java lines 28-31)
                    self.fishing_bobber_active = false;
                    out.swing_arm = true;
                    out.packets.push(ItemUsePacket::SwingArm);
                } else {
                    // Cast out: random.bow + single C0A SwingArm AFTER C08 + spawn bobber (lines 33-38)
                    self.fishing_bobber_active = true;
                    let pitch = 0.4_f32 / (self.rng.next_float() * 0.4_f32 + 0.8_f32);
                    out.sounds.push(ItemUseSound {
                        name: "random.bow",
                        volume: 0.5,
                        pitch,
                        position: None,
                    });
                    out.swing_arm = true;
                    out.packets.push(ItemUsePacket::SwingArm);
                    out.spawned_projectile = Some(ProjectileState::from_player_throw(
                        ProjectileKind::FishingBobber,
                        ctx.eye_pos(),
                        ctx.yaw,
                        ctx.pitch,
                        Some(&mut self.rng),
                    ));
                }
            }
            UsableItemCategory::Bucket => {
                self.handle_bucket_right_click(held, ctx, world, &mut out);
            }
            UsableItemCategory::Boat => {
                self.handle_boat_right_click(ctx, world, &mut out);
            }
            UsableItemCategory::FlintAndSteel
            | UsableItemCategory::Firework
            | UsableItemCategory::Other => {}
        }

        out
    }

    fn start_using(&mut self, held: HeldItemStack, action: ItemUseAction, max_duration: i32) {
        // EntityPlayer.setItemInUse: only starts if not already using this exact stack
        if self.active_item == Some(held) {
            return;
        }
        self.active_item = Some(held);
        self.action = action;
        self.max_use_duration = max_duration;
        self.remaining_ticks = max_duration;
    }

    fn handle_bucket_right_click(
        &mut self,
        held: HeldItemStack,
        ctx: &PlayerUseContext,
        world: &impl RaycastWorld,
        out: &mut ItemUseOutput,
    ) {
        let is_empty = held.item_id == ITEM_BUCKET;
        let Some(hit) = player_item_raycast(world, ctx.eye_pos(), ctx.yaw, ctx.pitch, is_empty)
        else {
            return;
        };

        if !ctx.can_edit_blocks {
            return;
        }

        if is_empty {
            match hit.block_kind {
                RaycastBlockKind::WaterSource => {
                    out.bucket_action = Some(BucketAction::ScoopedWater(hit.block_pos));
                    if !ctx.is_creative_mode {
                        out.consumed_one = true;
                        // ItemBucket.fillBucket (ItemBucket.java lines 81-89):
                        // only replace the held slot when the last empty bucket is consumed;
                        // stacked empty buckets (count > 1) decrement stackSize and add to inventory.
                        if held.count <= 1 {
                            out.replacement_item =
                                Some(HeldItemStack::new(held.slot, ITEM_WATER_BUCKET, 0, 1));
                        }
                    }
                }
                RaycastBlockKind::LavaSource => {
                    out.bucket_action = Some(BucketAction::ScoopedLava(hit.block_pos));
                    if !ctx.is_creative_mode {
                        out.consumed_one = true;
                        if held.count <= 1 {
                            out.replacement_item =
                                Some(HeldItemStack::new(held.slot, ITEM_LAVA_BUCKET, 0, 1));
                        }
                    }
                }
                _ => {}
            }
        } else {
            let place_pos = hit.face.offset(hit.block_pos);
            let target_kind = world.block_at(place_pos[0], place_pos[1], place_pos[2]);
            // ItemBucket.tryPlaceContainedLiquid: requires air or non-solid block
            if target_kind == RaycastBlockKind::Solid {
                return;
            }
            if held.item_id == ITEM_WATER_BUCKET && ctx.in_nether {
                let pitch = 2.6_f32 + (self.rng.next_float() - self.rng.next_float()) * 0.8_f32;
                out.sounds.push(ItemUseSound {
                    name: "random.fizz",
                    volume: 0.5,
                    pitch,
                    position: Some([
                        place_pos[0] as f64 + 0.5,
                        place_pos[1] as f64 + 0.5,
                        place_pos[2] as f64 + 0.5,
                    ]),
                });
                out.bucket_action = Some(BucketAction::VaporizedWater(place_pos));
            } else if held.item_id == ITEM_WATER_BUCKET {
                out.bucket_action = Some(BucketAction::PlacedWater(place_pos));
            } else if held.item_id == ITEM_LAVA_BUCKET {
                out.bucket_action = Some(BucketAction::PlacedLava(place_pos));
            }
            if !ctx.is_creative_mode {
                out.consumed_one = true;
                out.replacement_item = Some(HeldItemStack::new(held.slot, ITEM_BUCKET, 0, 1));
            }
        }
    }

    /// Exact 1-to-1 `ItemBoat.onItemRightClick` (`ItemBoat.java` lines 24-91).
    ///
    /// - Raycasts 5.0 blocks with `stop_on_liquid = true, ignore_block_without_bounding_box = false`
    /// - Lowers target Y by 1 if the hit block is `Blocks.snow_layer` (`78`)
    /// - Spawns at `(pos.x + 0.5, pos.y + 1.0, pos.z + 0.5)` with yaw
    ///   `(((floor(yaw * 4.0F / 360.0F + 0.5) & 3) - 1) * 90)`
    /// - Rejects placement if the boat AABB contracted by `0.1` (`1.3 x 0.4 x 1.3`)
    ///   collides with any solid block
    /// - Consumes 1 boat in Survival (never in Creative); emits ZERO `C0A` SwingArm
    fn handle_boat_right_click(
        &mut self,
        ctx: &PlayerUseContext,
        world: &impl RaycastWorld,
        out: &mut ItemUseOutput,
    ) {
        let Some(hit) = player_item_raycast(world, ctx.eye_pos(), ctx.yaw, ctx.pitch, true) else {
            return;
        };

        let mut bp = hit.block_pos;
        if world.is_snow_layer(bp[0], bp[1], bp[2]) {
            bp[1] -= 1;
        }

        let boat_pos = [bp[0] as f64 + 0.5, bp[1] as f64 + 1.0, bp[2] as f64 + 0.5];
        let boat_yaw =
            (((mc_floor_double((ctx.yaw * 4.0_f32 / 360.0_f32) as f64 + 0.5) & 3) - 1) * 90)
                as f32;

        // EntityBoat AABB (1.5 x 0.6 x 1.5) expanded by (-0.1, -0.1, -0.1) -> half_w = 0.65, y in [+0.1, +0.5]
        let min_x = boat_pos[0] - 0.65;
        let max_x = boat_pos[0] + 0.65;
        let min_y = boat_pos[1] + 0.1;
        let max_y = boat_pos[1] + 0.5;
        let min_z = boat_pos[2] - 0.65;
        let max_z = boat_pos[2] + 0.65;

        let bx0 = mc_floor_double(min_x);
        let bx1 = mc_floor_double(max_x);
        let by0 = mc_floor_double(min_y);
        let by1 = mc_floor_double(max_y);
        let bz0 = mc_floor_double(min_z);
        let bz1 = mc_floor_double(max_z);

        for vx in bx0..=bx1 {
            for vy in by0..=by1 {
                for vz in bz0..=bz1 {
                    if world.block_at(vx, vy, vz).has_collision_box()
                        && (vx as f64) < max_x
                        && ((vx + 1) as f64) > min_x
                        && (vy as f64) < max_y
                        && ((vy + 1) as f64) > min_y
                        && (vz as f64) < max_z
                        && ((vz + 1) as f64) > min_z
                    {
                        return;
                    }
                }
            }
        }

        out.placed_boat = Some(PlacedBoatInfo {
            pos: boat_pos,
            yaw: boat_yaw,
        });
        if !ctx.is_creative_mode {
            out.consumed_one = true;
        }
    }

    /// Advances active item-use by one 50ms tick (`Minecraft.runTick` release check +
    /// `EntityPlayer.onUpdate` item-use countdown & `updateItemUse` effects).
    pub fn tick(
        &mut self,
        holding_rmb: bool,
        current_held: Option<HeldItemStack>,
        ctx: &PlayerUseContext,
    ) -> ItemUseOutput {
        let mut out = ItemUseOutput::default();

        if self.right_click_delay_timer > 0 {
            self.right_click_delay_timer -= 1;
        }

        // Auto-clear fishing bobber if player unequipped the fishing rod
        if self.fishing_bobber_active
            && current_held.is_none_or(|h| h.item_id != ITEM_FISHING_ROD)
        {
            self.fishing_bobber_active = false;
        }

        let Some(active) = self.active_item else {
            return out;
        };

        // A switch never fires the old bow. Minecraft.runTick still sends a
        // release packet when the use key was released in this input tick.
        let still_holding_same = current_held.is_some_and(|h| {
            h.slot == active.slot && h.item_id == active.item_id && h.damage == active.damage
        });
        if !still_holding_same {
            if !holding_rmb {
                out.packets.push(ItemUsePacket::release_use_item());
            }
            self.clear_item_use();
            return out;
        }

        // Minecraft.runTick lines 1586-1589: releasing RMB stops item use before entity tick
        if !holding_rmb {
            return self.release_use_item(ctx);
        }

        // EntityPlayer.onUpdate lines 191-193: check BEFORE decrementing itemInUseCount
        if self.remaining_ticks <= ITEM_USE_EFFECT_THRESHOLD
            && self.remaining_ticks % ITEM_USE_EFFECT_INTERVAL == 0
        {
            self.emit_update_item_use(active, 5, ctx, &mut out);
        }

        // EntityPlayer.onUpdate line 195: --this.itemInUseCount == 0
        self.remaining_ticks -= 1;
        if self.remaining_ticks == 0 && self.finish_locally_on_zero {
            self.complete_item_use(ctx, &mut out);
        }

        out
    }

    /// Handles releasing RMB (`PlayerControllerMP.onStoppedUsingItem` ->
    /// `C07(RELEASE_USE_ITEM)` + `EntityPlayer.stopUsingItem`).
    pub fn release_use_item(&mut self, ctx: &PlayerUseContext) -> ItemUseOutput {
        let mut out = ItemUseOutput::default();
        let Some(active) = self.active_item else {
            return out;
        };

        out.packets.push(ItemUsePacket::release_use_item());

        if self.action == ItemUseAction::Bow && active.item_id == ITEM_BOW {
            let can_shoot = ctx.is_creative_mode || ctx.has_infinity || ctx.has_arrows;
            let ticks_drawn = self.max_use_duration - self.remaining_ticks;
            let raw_f = (ticks_drawn.max(0) as f32) / 20.0_f32;
            let mut charge = (raw_f * raw_f + raw_f * 2.0_f32) / 3.0_f32;
            // Exact ItemBow.java line 28 check: `if ((double)var7 < 0.1D) return;`
            let meets_threshold = (charge as f64) >= MIN_BOW_CHARGE;
            if charge > 1.0_f32 {
                charge = 1.0_f32;
            }

            let fired = can_shoot && meets_threshold;
            let is_critical = fired && charge == 1.0_f32;
            out.bow_release = Some(BowReleaseInfo {
                ticks_drawn,
                charge,
                is_critical,
                fired,
            });

            if fired {
                let pitch = 1.0_f32 / (self.rng.next_float() * 0.4_f32 + 1.2_f32) + charge * 0.5_f32;
                out.sounds.push(ItemUseSound {
                    name: "random.bow",
                    volume: 1.0,
                    pitch,
                    position: None,
                });
                if !(ctx.is_creative_mode || ctx.has_infinity) {
                    out.consumed_arrow = true;
                }
                out.spawned_projectile = Some(ProjectileState::from_bow_shot(
                    ctx.eye_pos(),
                    ctx.yaw,
                    ctx.pitch,
                    charge,
                    Some(&mut self.rng),
                ));
            }
        }

        self.clear_item_use();
        out
    }

    /// Handles server `S19PacketEntityStatus` byte `9` (`EntityPlayer.handleStatusUpdate(9)`
    /// -> `EntityPlayer.onItemUseFinish()`).
    pub fn handle_entity_status_finish(&mut self, ctx: &PlayerUseContext) -> ItemUseOutput {
        let mut out = ItemUseOutput::default();
        if self.active_item.is_some() {
            self.complete_item_use(ctx, &mut out);
        }
        out
    }

    /// Exact `EntityPlayer.updateItemUse(ItemStack, int particleCount)` (lines 316-361).
    fn emit_update_item_use(
        &mut self,
        item: HeldItemStack,
        particle_count: usize,
        ctx: &PlayerUseContext,
        out: &mut ItemUseOutput,
    ) {
        match self.action {
            ItemUseAction::Drink => {
                let pitch = self.rng.next_float() * 0.1_f32 + 0.9_f32;
                out.sounds.push(ItemUseSound {
                    name: "random.drink",
                    volume: 0.5,
                    pitch,
                    position: None,
                });
            }
            ItemUseAction::Eat => {
                let has_subtypes = food_properties(item.item_id, item.damage)
                    .is_some_and(|f| f.has_subtypes);
                let pitch_rad = -ctx.pitch * PI_F32 / 180.0_f32;
                let yaw_rad = -ctx.yaw * PI_F32 / 180.0_f32;
                let eye = ctx.eye_pos();

                for _ in 0..particle_count {
                    let vx = (self.rng.next_float() as f64 - 0.5) * 0.1;
                    let vy = self.rng.next_double() * 0.1 + 0.1;
                    let mut vel = rotate_vec_pitch([vx, vy, 0.0], pitch_rad);
                    vel = rotate_vec_yaw(vel, yaw_rad);
                    vel[1] += 0.05;

                    let py_off = -(self.rng.next_float() as f64) * 0.6 - 0.3;
                    let px_off = (self.rng.next_float() as f64 - 0.5) * 0.3;
                    let mut pos = rotate_vec_pitch([px_off, py_off, 0.6], pitch_rad);
                    pos = rotate_vec_yaw(pos, yaw_rad);
                    pos[0] += eye[0];
                    pos[1] += eye[1];
                    pos[2] += eye[2];

                    out.particles.push(ItemCrackParticle {
                        pos,
                        velocity: vel,
                        item_id: item.item_id,
                        metadata: if has_subtypes { Some(item.damage) } else { None },
                    });
                }

                let vol = 0.5_f32 + 0.5_f32 * (self.rng.next_int(2) as f32);
                let pitch = (self.rng.next_float() - self.rng.next_float()) * 0.2_f32 + 1.0_f32;
                out.sounds.push(ItemUseSound {
                    name: "random.eat",
                    volume: vol,
                    pitch,
                    position: None,
                });
            }
            ItemUseAction::None | ItemUseAction::Block | ItemUseAction::Bow => {}
        }
    }

    /// Exact `EntityPlayer.onItemUseFinish()` (lines 363-377) + `ItemFood` / `ItemSoup` /
    /// `ItemPotion` / `ItemBucketMilk` `onItemUseFinish()`.
    fn complete_item_use(&mut self, ctx: &PlayerUseContext, out: &mut ItemUseOutput) {
        let Some(active) = self.active_item else {
            return;
        };

        // EntityPlayer.onItemUseFinish line 365: burst of 16 particles + eat/drink sound
        self.emit_update_item_use(active, 16, ctx, out);

        match classify_usable_item(active.item_id, active.damage) {
            UsableItemCategory::Food => {
                // ItemFood.onItemUseFinish line 35: random.burp
                let burp_pitch = self.rng.next_float() * 0.1_f32 + 0.9_f32;
                out.sounds.push(ItemUseSound {
                    name: "random.burp",
                    volume: 0.5,
                    pitch: burp_pitch,
                    position: None,
                });
                out.consumed_one = true;
                out.finished_consume = true;
                if let Some(food) = food_properties(active.item_id, active.damage)
                    && let Some(ret_id) = food.return_item_id
                {
                    out.replacement_item = Some(HeldItemStack::new(active.slot, ret_id, 0, 1));
                }
            }
            UsableItemCategory::DrinkablePotion => {
                out.finished_consume = true;
                if !ctx.is_creative_mode {
                    out.consumed_one = true;
                    if active.count <= 1 {
                        out.replacement_item =
                            Some(HeldItemStack::new(active.slot, ITEM_GLASS_BOTTLE, 0, 1));
                    }
                }
            }
            UsableItemCategory::MilkBucket => {
                out.finished_consume = true;
                if !ctx.is_creative_mode {
                    out.consumed_one = true;
                    if active.count <= 1 {
                        out.replacement_item =
                            Some(HeldItemStack::new(active.slot, ITEM_BUCKET, 0, 1));
                    }
                }
            }
            _ => {}
        }

        self.clear_item_use();
    }
}

// ============================================================================
// 7. Comprehensive 1-to-1 Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct TestWorld {
        blocks: HashMap<[i32; 3], RaycastBlockKind>,
        block_states: HashMap<[i32; 3], (u16, u8)>,
    }

    impl TestWorld {
        fn new() -> Self {
            Self {
                blocks: HashMap::new(),
                block_states: HashMap::new(),
            }
        }

        fn set(&mut self, x: i32, y: i32, z: i32, kind: RaycastBlockKind) {
            self.blocks.insert([x, y, z], kind);
        }

        fn set_block_state(&mut self, x: i32, y: i32, z: i32, kind: RaycastBlockKind, block_id: u16, meta: u8) {
            self.blocks.insert([x, y, z], kind);
            self.block_states.insert([x, y, z], (block_id, meta));
        }
    }

    impl RaycastWorld for TestWorld {
        fn block_at(&self, x: i32, y: i32, z: i32) -> RaycastBlockKind {
            self.blocks
                .get(&[x, y, z])
                .copied()
                .unwrap_or(RaycastBlockKind::Air)
        }

        fn block_id_and_meta(&self, x: i32, y: i32, z: i32) -> Option<(u16, u8)> {
            self.block_states.get(&[x, y, z]).copied()
        }
    }

    #[test]
    fn all_32_vanilla_foods_registered_with_exact_stats() {
        assert_eq!(ALL_FOODS.len(), 32);

        // Verify distinct (item_id, metadata) pairs
        let mut seen = std::collections::HashSet::new();
        for f in ALL_FOODS {
            assert!(
                seen.insert((f.item_id, f.metadata)),
                "duplicate food entry: {:?}",
                f
            );
            let looked_up = food_properties(f.item_id, f.metadata).expect("food lookup");
            assert_eq!(looked_up, f);
            assert!(is_food_item(f.item_id));
            assert_eq!(
                classify_usable_item(f.item_id, f.metadata),
                UsableItemCategory::Food
            );
        }

        // Spot-check key vanilla 1.8.9 values
        let g_apple = food_properties(ITEM_GOLDEN_APPLE, 0).unwrap();
        assert!(g_apple.always_edible);
        assert!(g_apple.has_subtypes);
        assert_eq!(g_apple.heal_amount, 4);
        assert!((g_apple.saturation_modifier - 1.2).abs() < 1e-6);

        let notch_apple = food_properties(ITEM_GOLDEN_APPLE, 1).unwrap();
        assert_eq!(notch_apple.name, "enchanted_golden_apple");
        assert!(notch_apple.always_edible);

        let stew = food_properties(ITEM_RABBIT_STEW, 0).unwrap();
        assert_eq!(stew.heal_amount, 10);
        assert_eq!(stew.return_item_id, Some(ITEM_BOWL));

        let cooked_salmon = food_properties(ITEM_COOKED_FISH, 1).unwrap();
        assert_eq!(cooked_salmon.heal_amount, 6);
        assert!((cooked_salmon.saturation_modifier - 0.8).abs() < 1e-6);
    }

    #[test]
    fn bow_draw_curve_threshold_and_release_sound_pitch() {
        // Exact curve checks: f = t/20; (f*f + 2f)/3; min(1.0)
        assert!((bow_charge_from_ticks(0) - 0.0).abs() < 1e-6);
        assert!((bow_charge_from_ticks(2) - 0.07).abs() < 1e-6); // < 0.1 -> does NOT fire
        assert!((bow_charge_from_ticks(3) - 0.1075).abs() < 1e-6); // >= 0.1 -> FIRES
        assert!((bow_charge_from_ticks(10) - 0.41666666).abs() < 1e-6);
        assert!((bow_charge_from_ticks(20) - 1.0).abs() < 1e-6);
        assert!((bow_charge_from_ticks(40) - 1.0).abs() < 1e-6);

        let world = EmptyRaycastWorld;
        let ctx = PlayerUseContext::default();
        let bow = HeldItemStack::new(0, ITEM_BOW, 0, 1);

        // Case 1: drawn only 2 ticks (charge = 0.07 < 0.1) -> emits C07 release but NO arrow/sound
        let mut ctrl = UsableItemController::with_seed(42);
        let start = ctrl.on_right_click_item(bow, &ctx, &world);
        assert_eq!(start.packets.len(), 1);
        assert!(matches!(start.packets[0], ItemUsePacket::UseItem { item_id: ITEM_BOW, .. }));
        assert_eq!(ctrl.remaining_ticks(), 72_000);
        assert!(ctrl.is_using_item());
        assert_eq!(ctrl.movement_speed_multiplier(false), 0.2);

        for _ in 0..2 {
            let _ = ctrl.tick(true, Some(bow), &ctx);
        }
        assert_eq!(ctrl.ticks_used(), 2);

        let rel_short = ctrl.tick(false, Some(bow), &ctx);
        assert!(!ctrl.is_using_item());
        assert_eq!(rel_short.packets, vec![ItemUsePacket::release_use_item()]);
        let info = rel_short.bow_release.expect("bow release info");
        assert!(!info.fired);
        assert!(rel_short.sounds.is_empty());
        assert!(rel_short.spawned_projectile.is_none());

        // Case 2: drawn full 20 ticks (charge = 1.0) -> fires crit arrow + exact random.bow pitch
        let mut ctrl2 = UsableItemController::with_seed(12345);
        let mut expected_rng = JavaRandom::new(12345);
        let _ = ctrl2.on_right_click_item(bow, &ctx, &world);
        for _ in 0..20 {
            let _ = ctrl2.tick(true, Some(bow), &ctx);
        }
        assert_eq!(ctrl2.ticks_used(), 20);
        assert!((ctrl2.current_bow_charge() - 1.0).abs() < 1e-6);

        let rel_full = ctrl2.tick(false, Some(bow), &ctx);
        assert_eq!(rel_full.packets, vec![ItemUsePacket::release_use_item()]);
        let info = rel_full.bow_release.unwrap();
        assert!(info.fired);
        assert!(info.is_critical);
        assert!((info.charge - 1.0).abs() < 1e-6);

        let expected_pitch = 1.0_f32 / (expected_rng.next_float() * 0.4_f32 + 1.2_f32) + 0.5_f32;
        assert_eq!(rel_full.sounds.len(), 1);
        assert_eq!(rel_full.sounds[0].name, "random.bow");
        assert_eq!(rel_full.sounds[0].volume, 1.0);
        assert!((rel_full.sounds[0].pitch - expected_pitch).abs() < 1e-6);
        let arrow = rel_full.spawned_projectile.expect("arrow spawned");
        assert_eq!(arrow.kind, ProjectileKind::Arrow);
        assert!(arrow.is_critical);
    }

    #[test]
    fn food_32_tick_countdown_crumbs_every_4_ticks_and_burp_on_finish() {
        let world = EmptyRaycastWorld;
        let mut ctx = PlayerUseContext {
            food_level: 14,
            ..PlayerUseContext::default()
        };
        let steak = HeldItemStack::new(1, ITEM_COOKED_BEEF, 0, 5);

        let mut ctrl = UsableItemController::with_seed(99);
        ctrl.finish_locally_on_zero = true;
        let start = ctrl.on_right_click_item(steak, &ctx, &world);
        assert!(ctrl.is_using_item());
        assert_eq!(ctrl.active_action(), ItemUseAction::Eat);
        assert_eq!(ctrl.remaining_ticks(), 32);
        assert!(matches!(start.packets[0], ItemUsePacket::UseItem { .. }));

        let mut chew_ticks = Vec::new();
        let mut finish_output = None;
        for step in 1..=32 {
            let rem_before = ctrl.remaining_ticks();
            let out = ctrl.tick(true, Some(steak), &ctx);
            if step < 32 {
                if !out.sounds.is_empty() {
                    chew_ticks.push(rem_before);
                    assert_eq!(out.sounds.len(), 1);
                    assert_eq!(out.sounds[0].name, "random.eat");
                    assert_eq!(out.particles.len(), 5);
                    assert!(out.particles.iter().all(|p| p.item_id == ITEM_COOKED_BEEF && p.metadata.is_none()));
                } else {
                    assert!(out.particles.is_empty());
                }
            } else {
                finish_output = Some(out);
            }
        }

        // Exact vanilla ticks: remaining <= 25 && remaining % 4 == 0 => 24, 20, 16, 12, 8, 4
        assert_eq!(chew_ticks, vec![24, 20, 16, 12, 8, 4]);
        assert!(!ctrl.is_using_item());

        let finish = finish_output.unwrap();
        assert!(finish.finished_consume);
        assert!(finish.consumed_one);
        assert_eq!(finish.particles.len(), 16);
        assert_eq!(finish.sounds.len(), 2);
        assert_eq!(finish.sounds[0].name, "random.eat");
        assert_eq!(finish.sounds[1].name, "random.burp");
        assert_eq!(finish.sounds[1].volume, 0.5);
        assert!((0.9..=1.0).contains(&finish.sounds[1].pitch));

        // Full hunger blocks normal food, but allows golden apple
        ctx.food_level = 20;
        let _ = ctrl.on_right_click_item(steak, &ctx, &world);
        assert!(!ctrl.is_using_item());
        let gapple = HeldItemStack::new(2, ITEM_GOLDEN_APPLE, 1, 1);
        let _ = ctrl.on_right_click_item(gapple, &ctx, &world);
        assert!(ctrl.is_using_item());
        assert_eq!(ctrl.active_action(), ItemUseAction::Eat);
    }

    #[test]
    fn drinkable_potion_and_milk_32_tick_countdown_and_containers() {
        let world = EmptyRaycastWorld;
        let ctx = PlayerUseContext::default(); // full hunger = 20 still allows drinking

        // Drinkable potion (meta 8193 = Regen, splash bit 16384 NOT set)
        let potion = HeldItemStack::new(3, ITEM_POTION, 8193, 1);
        let mut ctrl = UsableItemController::with_seed(7);
        ctrl.finish_locally_on_zero = true;
        let _ = ctrl.on_right_click_item(potion, &ctx, &world);
        assert_eq!(ctrl.active_action(), ItemUseAction::Drink);
        assert_eq!(ctrl.remaining_ticks(), 32);

        let mut drink_sound_count = 0;
        let mut finish = None;
        for step in 1..=32 {
            let out = ctrl.tick(true, Some(potion), &ctx);
            assert!(out.particles.is_empty(), "drinking never spawns food crumbs");
            drink_sound_count += out.sounds.iter().filter(|s| s.name == "random.drink").count();
            if step == 32 {
                finish = Some(out);
            }
        }
        // 6 intermediate sips (24,20,16,12,8,4) + 1 finish sip = 7
        assert_eq!(drink_sound_count, 7);
        let finish = finish.unwrap();
        assert!(finish.finished_consume);
        assert!(finish.sounds.iter().all(|s| s.name != "random.burp"));
        assert_eq!(
            finish.replacement_item,
            Some(HeldItemStack::new(3, ITEM_GLASS_BOTTLE, 0, 1))
        );

        // Milk bucket returns empty bucket
        let milk = HeldItemStack::new(4, ITEM_MILK_BUCKET, 0, 1);
        let _ = ctrl.on_right_click_item(milk, &ctx, &world);
        assert_eq!(ctrl.active_action(), ItemUseAction::Drink);
        let mut milk_finish = None;
        for _ in 0..32 {
            milk_finish = Some(ctrl.tick(true, Some(milk), &ctx));
        }
        assert_eq!(
            milk_finish.unwrap().replacement_item,
            Some(HeldItemStack::new(4, ITEM_BUCKET, 0, 1))
        );
    }

    #[test]
    fn sword_blocking_all_five_swords_c08_start_c07_release_and_0_2x_slowdown() {
        let world = EmptyRaycastWorld;
        let ctx = PlayerUseContext::default();
        for &sword_id in &[
            ITEM_IRON_SWORD,
            ITEM_WOODEN_SWORD,
            ITEM_STONE_SWORD,
            ITEM_DIAMOND_SWORD,
            ITEM_GOLDEN_SWORD,
        ] {
            assert!(is_sword(sword_id));
            let sword = HeldItemStack::new(0, sword_id, 0, 1);
            let mut ctrl = UsableItemController::new();
            let start = ctrl.on_right_click_item(sword, &ctx, &world);
            assert!(matches!(start.packets[0], ItemUsePacket::UseItem { item_id, .. } if item_id == sword_id));
            assert!(ctrl.is_using_item());
            assert!(ctrl.is_blocking());
            assert_eq!(ctrl.remaining_ticks(), 72_000);
            assert_eq!(ctrl.movement_speed_multiplier(false), 0.2);
            assert_eq!(ctrl.movement_speed_multiplier(true), 1.0);

            let hold = ctrl.tick(true, Some(sword), &ctx);
            assert!(hold.packets.is_empty());
            assert!(ctrl.is_blocking());

            let rel = ctrl.tick(false, Some(sword), &ctx);
            assert!(!ctrl.is_using_item());
            assert!(!ctrl.is_blocking());
            assert_eq!(ctrl.movement_speed_multiplier(false), 1.0);
            assert_eq!(rel.packets, vec![ItemUsePacket::release_use_item()]);
        }
    }

    #[test]
    fn instant_throwables_emit_c08_swing_sound_and_projectile() {
        let world = EmptyRaycastWorld;
        let ctx = PlayerUseContext::default();
        let cases = [
            (ITEM_SNOWBALL, 0, ProjectileKind::Snowball),
            (ITEM_EGG, 0, ProjectileKind::Egg),
            (ITEM_ENDER_PEARL, 0, ProjectileKind::EnderPearl),
            (ITEM_EXPERIENCE_BOTTLE, 0, ProjectileKind::ExpBottle),
            (ITEM_POTION, 16385, ProjectileKind::SplashPotion),
        ];

        for (item_id, damage, expected_kind) in cases {
            let mut ctrl = UsableItemController::with_seed(55);
            let stack = HeldItemStack::new(2, item_id, damage, 16);
            let out = ctrl.on_right_click_item(stack, &ctx, &world);
            assert!(!ctrl.is_using_item());
            assert!(!out.swing_arm, "throwables must not emit C0A swing_arm");
            assert!(out.consumed_one);
            assert_eq!(out.packets.len(), 1);
            assert!(matches!(out.packets[0], ItemUsePacket::UseItem { .. }));
            assert!(!out.packets.iter().any(|p| matches!(p, ItemUsePacket::SwingArm)));
            assert_eq!(out.sounds.len(), 1);
            assert_eq!(out.sounds[0].name, "random.bow");
            assert_eq!(out.sounds[0].volume, 0.5);
            let proj = out.spawned_projectile.expect("spawned throwable");
            assert_eq!(proj.kind, expected_kind);
        }

        // Creative ender pearl does not throw
        let creative = PlayerUseContext {
            is_creative_mode: true,
            ..PlayerUseContext::default()
        };
        let mut ctrl = UsableItemController::new();
        let out = ctrl.on_right_click_item(
            HeldItemStack::new(0, ITEM_ENDER_PEARL, 0, 1),
            &creative,
            &world,
        );
        assert!(out.spawned_projectile.is_none());
        assert!(out.sounds.is_empty());
    }

    #[test]
    fn fishing_rod_toggle_flint_and_steel_and_bucket_fluid_raycast() {
        let mut world = TestWorld::new();
        // Water source at (0, 64, 3), solid stone floor at (0, 63, 3)
        world.set(0, 64, 3, RaycastBlockKind::WaterSource);
        world.set(0, 63, 3, RaycastBlockKind::Solid);
        // Solid stone wall at (0, 64, 4) behind the water
        world.set(0, 64, 4, RaycastBlockKind::Solid);

        // Player at (0.5, 62.88, 0.5) => eye_y = 64.5, looking +Z (yaw = 0, pitch = 0)
        let ctx = PlayerUseContext {
            pos: [0.5, 62.88, 0.5],
            eye_height: 1.62,
            yaw: 0.0,
            pitch: 0.0,
            ..PlayerUseContext::default()
        };

        // 1. Fishing rod cast & reel toggle: single C0A AFTER C08, swing_arm == true (ItemFishingRod.java:31,38)
        let mut ctrl = UsableItemController::with_seed(11);
        let rod = HeldItemStack::new(0, ITEM_FISHING_ROD, 0, 1);
        let cast = ctrl.on_right_click_item(rod, &ctx, &world);
        assert!(ctrl.is_fishing_bobber_active());
        assert!(cast.swing_arm);
        assert_eq!(cast.packets.len(), 2);
        assert!(matches!(cast.packets[0], ItemUsePacket::UseItem { .. }));
        assert_eq!(cast.packets[1], ItemUsePacket::SwingArm);
        assert_eq!(cast.sounds.len(), 1);
        assert_eq!(cast.sounds[0].name, "random.bow");
        assert_eq!(
            cast.spawned_projectile.as_ref().map(|p| p.kind),
            Some(ProjectileKind::FishingBobber)
        );

        let reel = ctrl.on_right_click_item(rod, &ctx, &world);
        assert!(!ctrl.is_fishing_bobber_active());
        assert!(reel.swing_arm);
        assert_eq!(reel.packets.len(), 2);
        assert!(matches!(reel.packets[0], ItemUsePacket::UseItem { .. }));
        assert_eq!(reel.packets[1], ItemUsePacket::SwingArm);
        assert!(reel.sounds.is_empty());
        assert!(reel.spawned_projectile.is_none());

        // 2. Empty bucket scoops water source at (0, 64, 3) using fluid raycast (ZERO C0A)
        let empty_bucket = HeldItemStack::new(1, ITEM_BUCKET, 0, 1);
        let scoop = ctrl.on_right_click_item(empty_bucket, &ctx, &world);
        assert!(!scoop.swing_arm);
        assert!(!scoop.packets.iter().any(|p| matches!(p, ItemUsePacket::SwingArm)));
        assert_eq!(scoop.bucket_action, Some(BucketAction::ScoopedWater([0, 64, 3])));
        assert_eq!(
            scoop.replacement_item,
            Some(HeldItemStack::new(1, ITEM_WATER_BUCKET, 0, 1))
        );

        // 3. Full lava bucket ignores water source, hits solid block at (0, 64, 4) North face,
        //    and places lava into (0, 64, 3)! (ZERO C0A)
        let lava_bucket = HeldItemStack::new(1, ITEM_LAVA_BUCKET, 0, 1);
        let place = ctrl.on_right_click_item(lava_bucket, &ctx, &world);
        assert!(!place.swing_arm);
        assert!(!place.packets.iter().any(|p| matches!(p, ItemUsePacket::SwingArm)));
        assert_eq!(place.bucket_action, Some(BucketAction::PlacedLava([0, 64, 3])));
        assert_eq!(
            place.replacement_item,
            Some(HeldItemStack::new(1, ITEM_BUCKET, 0, 1))
        );

        // 4. Water bucket in Nether emits random.fizz and vaporizes (ZERO C0A)
        let nether_ctx = PlayerUseContext {
            in_nether: true,
            ..ctx
        };
        let water_bucket = HeldItemStack::new(1, ITEM_WATER_BUCKET, 0, 1);
        let fizz = ctrl.on_right_click_item(water_bucket, &nether_ctx, &world);
        assert!(!fizz.swing_arm);
        assert!(!fizz.packets.iter().any(|p| matches!(p, ItemUsePacket::SwingArm)));
        assert_eq!(fizz.bucket_action, Some(BucketAction::VaporizedWater([0, 64, 3])));
        assert_eq!(fizz.sounds[0].name, "random.fizz");

        // 5. Flint and steel ignites air above solid stone at (0, 63, 3)
        let mut fire_world = TestWorld::new();
        fire_world.set(0, 63, 3, RaycastBlockKind::Solid);
        let fas = HeldItemStack::new(2, ITEM_FLINT_AND_STEEL, 0, 1);
        let ignite = ctrl.on_right_click_block(
            fas,
            [0, 63, 3],
            BlockFace::Up,
            [0.5, 1.0, 0.5],
            &ctx,
            &fire_world,
        );
        assert_eq!(ignite.ignited_block, Some([0, 64, 3]));
        assert!(ignite.swing_arm);
        assert_eq!(ignite.sounds.len(), 1);
        assert_eq!(ignite.sounds[0].name, "fire.ignite");
        assert_eq!(ignite.sounds[0].position, Some([0.5, 64.5, 3.5]));
        assert!(matches!(ignite.packets[0], ItemUsePacket::UseItemOnBlock { .. }));
    }

    #[test]
    fn projectile_drag_gravity_water_and_atan2_orientation() {
        let air = EmptyRaycastWorld;

        // 1. Arrow in air: drag 0.99, gravity 0.05
        let mut arrow = ProjectileState::from_pos_and_velocity(
            ProjectileKind::Arrow,
            [0.0, 100.0, 0.0],
            [0.0, 0.0, 3.0],
        );
        let _ = arrow.tick(&air, None);
        assert!((arrow.pos[2] - 3.0).abs() < 1e-12);
        assert!((arrow.motion[2] - 3.0 * 0.99_f32 as f64).abs() < 1e-12);
        assert!((arrow.motion[1] - (-0.05_f32 as f64)).abs() < 1e-12);

        // 2. Arrow in water: drag 0.6, gravity 0.05, 4 bubbles, extinguishes fire
        let mut water_world = TestWorld::new();
        for z in 0..=10 {
            water_world.set(0, 100, z, RaycastBlockKind::WaterSource);
        }
        let mut water_arrow = ProjectileState::from_pos_and_velocity(
            ProjectileKind::Arrow,
            [0.5, 100.5, 0.5],
            [0.0, 0.0, 2.0],
        );
        water_arrow.on_fire = true;
        let step = water_arrow.tick(&water_world, None);
        assert!(step.in_water);
        assert_eq!(step.water_bubble_particles, 4);
        assert!(!water_arrow.on_fire);
        assert!((water_arrow.motion[2] - 2.0 * 0.6_f32 as f64).abs() < 1e-12);
        assert!((water_arrow.motion[1] - (-0.05_f32 as f64)).abs() < 1e-12);

        // 3. Throwables water drag 0.8 & distinct gravities (0.03, 0.05, 0.07)
        for (kind, g) in [
            (ProjectileKind::Snowball, 0.03_f32),
            (ProjectileKind::Egg, 0.03_f32),
            (ProjectileKind::EnderPearl, 0.03_f32),
            (ProjectileKind::SplashPotion, 0.05_f32),
            (ProjectileKind::ExpBottle, 0.07_f32),
        ] {
            let mut p = ProjectileState::from_pos_and_velocity(kind, [0.5, 100.5, 0.5], [0.0, 0.0, 1.5]);
            let s = p.tick(&water_world, None);
            assert!(s.in_water);
            assert!((p.motion[2] - 1.5 * 0.8_f32 as f64).abs() < 1e-12);
            assert!((p.motion[1] - -(g as f64)).abs() < 1e-12);
        }

        // 4. Splash potion & XP bottle upward -20 deg pitch offset
        let potion = ProjectileState::from_player_throw(
            ProjectileKind::SplashPotion,
            [0.0, 65.62, 0.0],
            0.0,
            0.0,
            None,
        );
        assert!(potion.motion[1] > 0.15, "splash potion thrown level must arc upward");
        let exp = ProjectileState::from_player_throw(
            ProjectileKind::ExpBottle,
            [0.0, 65.62, 0.0],
            0.0,
            0.0,
            None,
        );
        assert!(exp.motion[1] > 0.20, "exp bottle thrown level must arc upward");

        // 5. Fishing bobber floats upward when submerged in water
        let mut bobber = ProjectileState::from_pos_and_velocity(
            ProjectileKind::FishingBobber,
            [0.5, 100.2, 0.5],
            [0.0, 0.0, 0.0],
        );
        let b_step = bobber.tick(&water_world, None);
        assert!(b_step.in_water);
        assert!(bobber.motion[1] > 0.0, "submerged fishing bobber must experience upward buoyancy");

        // 6. atan2 flight pitch/yaw tracks downward arc smoothly
        let mut arc_arrow = ProjectileState::from_bow_shot([0.0, 100.0, 0.0], 0.0, 0.0, 1.0, None);
        let initial_pitch = arc_arrow.pitch;
        for _ in 0..10 {
            let _ = arc_arrow.tick(&air, None);
        }
        assert!(arc_arrow.pitch < initial_pitch - 3.0);
        assert!(arc_arrow.yaw.abs() < 1e-3);
    }

    #[test]
    fn trajectory_predictor_hits_wall_and_embeds_arrow() {
        let mut world = TestWorld::new();
        for y in 60..=70 {
            for x in -2..=2 {
                world.set(x, y, 10, RaycastBlockKind::Solid);
            }
        }

        let pred = predict_player_trajectory(
            &world,
            ProjectileKind::Arrow,
            [0.5, 65.62, 0.5],
            0.0,
            0.0,
            1.0,
            100,
        );
        let hit = pred.impact.expect("arrow should strike wall at z=10");
        assert_eq!(hit.block_pos[2], 10);
        assert_eq!(hit.face, BlockFace::North);
        assert!(pred.impact_tick.unwrap() <= 5);
        assert_eq!(pred.points.len(), pred.impact_tick.unwrap() as usize + 1);
    }

    #[test]
    fn slot_switch_cancels_use_and_s19_status_9_finishes_in_multiplayer_mode() {
        let world = EmptyRaycastWorld;
        let ctx = PlayerUseContext {
            food_level: 10,
            ..PlayerUseContext::default()
        };

        // Hotbar switch cancels eating without finishing or emitting burp
        let mut ctrl = UsableItemController::with_seed(1);
        let stew = HeldItemStack::new(0, ITEM_MUSHROOM_STEW, 0, 1);
        let _ = ctrl.on_right_click_item(stew, &ctx, &world);
        let _ = ctrl.tick(true, Some(stew), &ctx);
        assert!(ctrl.is_using_item());

        let switched = HeldItemStack::new(1, ITEM_DIAMOND_SWORD, 0, 1);
        let out = ctrl.tick(true, Some(switched), &ctx);
        assert!(!ctrl.is_using_item());
        assert!(!out.finished_consume);
        assert!(out.sounds.is_empty());

        // Multiplayer mode (finish_locally_on_zero = false): S19 status 9 finishes + returns bowl
        let mut mp = UsableItemController::with_seed(2);
        mp.finish_locally_on_zero = false;
        let _ = mp.on_right_click_item(stew, &ctx, &world);
        for _ in 0..32 {
            let t = mp.tick(true, Some(stew), &ctx);
            assert!(!t.finished_consume);
        }
        assert!(mp.is_using_item());
        let fin = mp.handle_entity_status_finish(&ctx);
        assert!(!mp.is_using_item());
        assert!(fin.finished_consume);
        assert_eq!(fin.replacement_item, Some(HeldItemStack::new(0, ITEM_BOWL, 0, 1)));
        assert!(fin.sounds.iter().any(|s| s.name == "random.burp"));

        // Subtype food (pufferfish meta 3) passes metadata into ItemCrackParticle
        let mut sub_ctrl = UsableItemController::with_seed(3);
        let puffer = HeldItemStack::new(0, ITEM_FISH, 3, 2);
        let _ = sub_ctrl.on_right_click_item(puffer, &ctx, &world);
        let mut saw_meta = false;
        for _ in 0..10 {
            let o = sub_ctrl.tick(true, Some(puffer), &ctx);
            for p in &o.particles {
                assert_eq!(p.item_id, ITEM_FISH);
                assert_eq!(p.metadata, Some(3));
                saw_meta = true;
            }
        }
        assert!(saw_meta);
    }

    #[test]
    fn arrow_ground_embed_unpin_despawn_and_raycast_flowing_liquid_rules() {
        let mut world = TestWorld::new();
        world.set(0, 64, 3, RaycastBlockKind::Solid);

        // Arrow embeds in (0, 64, 3), emits random.bowhit, shakes 7 ticks, unpins when block breaks
        let mut arrow = ProjectileState::from_pos_and_velocity(
            ProjectileKind::Arrow,
            [0.5, 64.5, 2.2],
            [0.0, 0.0, 2.0],
        );
        let mut rng = JavaRandom::new(77);
        let hit_step = arrow.tick(&world, Some(&mut rng));
        assert!(arrow.in_ground);
        assert_eq!(arrow.in_tile, Some([0, 64, 3]));
        assert_eq!(arrow.arrow_shake, 7);
        assert_eq!(hit_step.sound.map(|s| s.name), Some("random.bowhit"));

        // Staying pinned counts up ticks_in_ground and decrements arrow_shake
        let _ = arrow.tick(&world, Some(&mut rng));
        assert_eq!(arrow.ticks_in_ground, 1);
        assert_eq!(arrow.arrow_shake, 6);

        // Removing supporting block unpins arrow
        world.set(0, 64, 3, RaycastBlockKind::Air);
        let _ = arrow.tick(&world, Some(&mut rng));
        assert!(!arrow.in_ground);
        assert_eq!(arrow.ticks_in_ground, 0);

        // Despawns at 1200 ticks in ground
        world.set(0, 64, 3, RaycastBlockKind::Solid);
        let mut despawn_arrow = ProjectileState::from_pos_and_velocity(
            ProjectileKind::Arrow,
            [0.5, 64.5, 2.2],
            [0.0, 0.0, 2.0],
        );
        let _ = despawn_arrow.tick(&world, None);
        for _ in 0..1200 {
            let _ = despawn_arrow.tick(&world, None);
        }
        assert!(!despawn_arrow.alive);

        // Raycast rules: flowing water is NEVER hit even when stop_on_liquid=true,
        // and NonSolidSelectable is skipped when ignore_block_without_bounding_box=true
        let mut rworld = TestWorld::new();
        rworld.set(0, 64, 2, RaycastBlockKind::WaterFlowing);
        rworld.set(0, 64, 3, RaycastBlockKind::NonSolidSelectable);
        rworld.set(0, 64, 4, RaycastBlockKind::Solid);

        let hit_select = raycast_blocks_with_liquids(
            &rworld,
            [0.5, 64.5, 0.5],
            [0.5, 64.5, 5.5],
            true,
            false,
        )
        .unwrap();
        assert_eq!(hit_select.block_pos, [0, 64, 3]);

        let hit_solid = raycast_blocks_with_liquids(
            &rworld,
            [0.5, 64.5, 0.5],
            [0.5, 64.5, 5.5],
            true,
            true,
        )
        .unwrap();
        assert_eq!(hit_solid.block_pos, [0, 64, 4]);
    }

    // --- Wave 7 audit regression tests ---

    #[test]
    fn bow_release_consumes_arrow_not_bow_and_respects_creative_and_infinity() {
        // [F-P0-3] Firing a bow in Survival must NEVER set consumed_one (which deletes the bow)
        let world = EmptyRaycastWorld;
        let bow = HeldItemStack::new(0, ITEM_BOW, 0, 1);

        // Survival without Infinity: consumed_arrow == true, consumed_one == false
        let survival = PlayerUseContext {
            is_creative_mode: false,
            has_infinity: false,
            has_arrows: true,
            ..PlayerUseContext::default()
        };
        let mut ctrl = UsableItemController::with_seed(101);
        let _ = ctrl.on_right_click_item(bow, &survival, &world);
        for _ in 0..20 {
            let _ = ctrl.tick(true, Some(bow), &survival);
        }
        let rel = ctrl.tick(false, Some(bow), &survival);
        assert!(rel.bow_release.unwrap().fired);
        assert!(!rel.consumed_one, "bow release must never set consumed_one (would delete bow)");
        assert!(rel.consumed_arrow, "survival non-infinity bow shot must set consumed_arrow");
        assert!(rel.replacement_item.is_none());

        // Survival WITH Infinity: consumed_arrow == false, consumed_one == false
        let infinity = PlayerUseContext {
            is_creative_mode: false,
            has_infinity: true,
            has_arrows: true,
            ..PlayerUseContext::default()
        };
        let _ = ctrl.on_right_click_item(bow, &infinity, &world);
        for _ in 0..20 {
            let _ = ctrl.tick(true, Some(bow), &infinity);
        }
        let rel_inf = ctrl.tick(false, Some(bow), &infinity);
        assert!(rel_inf.bow_release.unwrap().fired);
        assert!(!rel_inf.consumed_one);
        assert!(!rel_inf.consumed_arrow);

        // Creative: consumed_arrow == false, consumed_one == false
        let creative = PlayerUseContext {
            is_creative_mode: true,
            has_infinity: false,
            has_arrows: false,
            ..PlayerUseContext::default()
        };
        let _ = ctrl.on_right_click_item(bow, &creative, &world);
        for _ in 0..20 {
            let _ = ctrl.tick(true, Some(bow), &creative);
        }
        let rel_cr = ctrl.tick(false, Some(bow), &creative);
        assert!(rel_cr.bow_release.unwrap().fired);
        assert!(!rel_cr.consumed_one);
        assert!(!rel_cr.consumed_arrow);
    }

    #[test]
    fn default_controller_waits_for_s19_status_9_before_completing_consume() {
        // [F-P0-10] Default finish_locally_on_zero == false for MP parity
        let world = EmptyRaycastWorld;
        let ctx = PlayerUseContext {
            food_level: 10,
            ..PlayerUseContext::default()
        };
        let apple = HeldItemStack::new(0, ITEM_APPLE, 0, 4);

        let mut ctrl = UsableItemController::new();
        assert!(
            !ctrl.finish_locally_on_zero,
            "UsableItemController::new() must default finish_locally_on_zero to false"
        );
        let _ = ctrl.on_right_click_item(apple, &ctx, &world);
        for _ in 0..35 {
            let out = ctrl.tick(true, Some(apple), &ctx);
            assert!(!out.finished_consume);
            assert!(!out.consumed_one);
        }
        assert!(ctrl.is_using_item(), "item use stays active until S19(status=9)");

        let fin = ctrl.handle_entity_status_finish(&ctx);
        assert!(fin.finished_consume);
        assert!(fin.consumed_one);
        assert!(!ctrl.is_using_item());
    }

    #[test]
    fn hotbar_switch_on_same_tick_as_rmb_release_cancels_without_firing() {
        // C09 followed by C07 clears use without firing the previous bow.
        let world = EmptyRaycastWorld;
        let ctx = PlayerUseContext::default();
        let bow = HeldItemStack::new(0, ITEM_BOW, 0, 1);
        let sword = HeldItemStack::new(1, ITEM_DIAMOND_SWORD, 0, 1);

        let mut ctrl = UsableItemController::with_seed(77);
        let _ = ctrl.on_right_click_item(bow, &ctx, &world);
        for _ in 0..20 {
            let _ = ctrl.tick(true, Some(bow), &ctx);
        }
        assert!(ctrl.is_using_item());

        // Switch from slot 0 (bow) to slot 1 (sword) on the EXACT tick RMB is released
        let out = ctrl.tick(false, Some(sword), &ctx);
        assert!(!ctrl.is_using_item());
        assert_eq!(out.packets.len(), 1);
        assert!(matches!(out.packets[0], ItemUsePacket::ReleaseUseItem { .. }));
        assert!(out.bow_release.is_none());
        assert!(out.spawned_projectile.is_none());
        assert!(out.sounds.is_empty());
        assert!(!out.consumed_arrow);
        assert!(!out.consumed_one);
    }

    // --- 1-to-1 ItemEnderEye, ItemBoat, ItemFirework & Stacked Bucket Tests ---

    #[test]
    fn item_ender_eye_air_throw_portal_frame_insert_filled_guard_and_creative() {
        assert_eq!(ITEM_ENDER_EYE, 381);
        assert_eq!(classify_usable_item(ITEM_ENDER_EYE, 0), UsableItemCategory::EnderEye);

        let air = EmptyRaycastWorld;
        let survival_ctx = PlayerUseContext {
            pos: [0.5, 64.0, 0.5],
            eye_height: 1.62,
            yaw: 0.0,
            pitch: 0.0,
            is_creative_mode: false,
            ..PlayerUseContext::default()
        };
        let eye = HeldItemStack::new(0, ITEM_ENDER_EYE, 0, 12);

        // 1. Right-click air in Survival: emits C08 UseItem (ZERO C0A), consumes 1, plays random.bow, spawns EntityEnderEye
        let mut ctrl = UsableItemController::with_seed(123);
        let mut expected_rng = JavaRandom::new(123);
        let throw_air = ctrl.on_right_click_item(eye, &survival_ctx, &air);
        assert!(!ctrl.is_using_item());
        assert_eq!(throw_air.packets.len(), 1);
        assert!(matches!(
            throw_air.packets[0],
            ItemUsePacket::UseItem { item_id: ITEM_ENDER_EYE, count: 12, .. }
        ));
        assert!(!throw_air.swing_arm);
        assert!(throw_air.consumed_one, "Survival Eye of Ender throw must decrement stack");
        assert!(throw_air.inserted_ender_eye.is_none());
        let expected_pitch = 0.4_f32 / (expected_rng.next_float() * 0.4_f32 + 0.8_f32);
        assert_eq!(throw_air.sounds.len(), 1);
        assert_eq!(throw_air.sounds[0].name, "random.bow");
        assert_eq!(throw_air.sounds[0].volume, 0.5);
        assert!((throw_air.sounds[0].pitch - expected_pitch).abs() < 1e-6);
        let proj = throw_air.spawned_projectile.expect("EntityEnderEye spawned");
        assert_eq!(proj.kind, ProjectileKind::EnderEye);
        assert_eq!(proj.pos, survival_ctx.pos);

        // 2. Right-click air in Creative: throws & plays sound, NEVER consumes stack!
        let creative_ctx = PlayerUseContext {
            is_creative_mode: true,
            ..survival_ctx
        };
        let throw_creative = ctrl.on_right_click_item(eye, &creative_ctx, &air);
        assert!(!throw_creative.consumed_one, "Creative Eye of Ender must NEVER decrement stack");
        assert_eq!(throw_creative.sounds.len(), 1);
        assert_eq!(throw_creative.sounds[0].name, "random.bow");
        assert!(throw_creative.spawned_projectile.is_some());

        // 3. Right-click empty End Portal Frame (120, meta & 4 == 0): inserts eye into frame, does NOT throw!
        let mut world = TestWorld::new();
        world.set_block_state(0, 65, 3, RaycastBlockKind::Solid, BLOCK_END_PORTAL_FRAME, 2); // empty (meta=2, bit 4=0)
        world.set_block_state(0, 65, 4, RaycastBlockKind::Solid, 1, 0); // stone
        let insert = ctrl.on_right_click_block(
            eye,
            [0, 65, 3],
            BlockFace::Up,
            [0.5, 0.8125, 0.5],
            &survival_ctx,
            &world,
        );
        assert_eq!(insert.inserted_ender_eye, Some([0, 65, 3]));
        assert!(insert.spawned_projectile.is_none(), "must NOT throw eye into air when inserting into frame");
        assert!(insert.sounds.is_empty());
        assert!(insert.consumed_one);
        assert!(insert.swing_arm);
        assert_eq!(insert.packets.len(), 2);
        assert!(matches!(insert.packets[0], ItemUsePacket::UseItemOnBlock { pos: [0, 65, 3], .. }));
        assert_eq!(insert.packets[1], ItemUsePacket::SwingArm);

        // 3b. Creative empty End Portal Frame insert does NOT consume stack
        let insert_creative = ctrl.on_right_click_block(
            eye,
            [0, 65, 3],
            BlockFace::Up,
            [0.5, 0.8125, 0.5],
            &creative_ctx,
            &world,
        );
        assert_eq!(insert_creative.inserted_ender_eye, Some([0, 65, 3]));
        assert!(!insert_creative.consumed_one);

        // 4. Right-click ALREADY-FILLED End Portal Frame (120, meta & 4 != 0): neither inserts NOR throws!
        world.set_block_state(0, 65, 3, RaycastBlockKind::Solid, BLOCK_END_PORTAL_FRAME, 6); // filled (2 | 4)
        let filled_block = ctrl.on_right_click_block(
            eye,
            [0, 65, 3],
            BlockFace::Up,
            [0.5, 0.8125, 0.5],
            &survival_ctx,
            &world,
        );
        assert!(filled_block.inserted_ender_eye.is_none());
        assert!(filled_block.spawned_projectile.is_none(), "must NOT throw when clicking filled End Portal Frame");
        assert!(!filled_block.consumed_one);
        assert!(filled_block.sounds.is_empty());

        // Also via on_right_click_item while looking directly at the End Portal Frame at (0, 65, 3)
        let filled_item = ctrl.on_right_click_item(eye, &survival_ctx, &world);
        assert!(filled_item.spawned_projectile.is_none(), "ItemEnderEye.onItemRightClick must guard against End Portal Frame");
        assert!(!filled_item.consumed_one);
        assert!(filled_item.sounds.is_empty());

        // 5. Right-click a non-EndPortalFrame block (stone): falls through and throws Eye of Ender!
        let mut stone_world = TestWorld::new();
        stone_world.set_block_state(0, 65, 3, RaycastBlockKind::Solid, 1, 0);
        let throw_stone = ctrl.on_right_click_block(
            eye,
            [0, 65, 3],
            BlockFace::North,
            [0.5, 0.5, 0.0],
            &survival_ctx,
            &stone_world,
        );
        assert!(throw_stone.inserted_ender_eye.is_none());
        assert!(throw_stone.consumed_one);
        assert_eq!(throw_stone.sounds[0].name, "random.bow");
        assert_eq!(throw_stone.spawned_projectile.as_ref().map(|p| p.kind), Some(ProjectileKind::EnderEye));
    }

    #[test]
    fn entity_ender_eye_client_passthrough_and_server_homing_despawn() {
        // Client EntityEnderEye passes straight through solid walls with zero drag & gravity
        let mut wall = TestWorld::new();
        wall.set(0, 65, 1, RaycastBlockKind::Solid);
        let mut client_eye = ProjectileState::from_pos_and_velocity(
            ProjectileKind::EnderEye,
            [0.5, 65.5, 0.5],
            [0.0, 0.1, 0.5],
        );
        let tick = client_eye.tick(&wall, None);
        assert!(tick.impact.is_none(), "EntityEnderEye must fly through solid blocks");
        assert!(client_eye.alive);
        assert!((client_eye.pos[2] - 1.0).abs() < 1e-12);
        assert!((client_eye.motion[1] - 0.1).abs() < 1e-12, "EntityEnderEye has zero gravity");
        assert!((client_eye.motion[2] - 0.5).abs() < 1e-12, "EntityEnderEye has zero drag");

        // Server homing EntityEnderEye.moveTowards clamps >12 blocks to 12 blocks + 8 Y, despawns after 80 ticks
        let mut rng = JavaRandom::new(42);
        let mut homing = EnderEyeHomingState::spawn_towards([0.0, 64.0, 0.0], [100, 32, 0], &mut rng);
        assert!((homing.target_x - 12.0).abs() < 1e-6);
        assert!((homing.target_y - 72.0).abs() < 1e-6);
        assert!(homing.target_z.abs() < 1e-6);

        let mut outcome = None;
        for _ in 0..85 {
            if let Some(dropped) = homing.tick_homing() {
                outcome = Some(dropped);
                break;
            }
        }
        assert!(outcome.is_some(), "EntityEnderEye must despawn at despawnTimer > 80");
        assert_eq!(homing.despawn_timer, 81);
        assert!(homing.pos[0] > 5.0 && homing.pos[1] > 66.0, "Eye must home toward +X and +Y");
    }

    #[test]
    fn item_boat_and_item_firework_and_stacked_empty_buckets_match_java_189() {
        assert_eq!(ITEM_BOAT, 333);
        assert_eq!(ITEM_FIREWORKS, 401);
        assert_eq!(classify_usable_item(ITEM_BOAT, 0), UsableItemCategory::Boat);
        assert_eq!(classify_usable_item(ITEM_FIREWORKS, 0), UsableItemCategory::Firework);

        // 1. ItemBoat places on water surface, snaps yaw, consumes in Survival, never Creative, ZERO C0A
        let mut world = TestWorld::new();
        world.set(0, 64, 3, RaycastBlockKind::WaterSource);
        let ctx = PlayerUseContext {
            pos: [0.5, 62.88, 0.5],
            eye_height: 1.62,
            yaw: 0.0,
            pitch: 0.0,
            is_creative_mode: false,
            ..PlayerUseContext::default()
        };
        let mut ctrl = UsableItemController::with_seed(9);
        let boat = HeldItemStack::new(0, ITEM_BOAT, 0, 1);
        let placed = ctrl.on_right_click_item(boat, &ctx, &world);
        assert!(!placed.swing_arm);
        assert_eq!(placed.packets.len(), 1);
        assert!(matches!(placed.packets[0], ItemUsePacket::UseItem { item_id: ITEM_BOAT, .. }));
        assert!(placed.consumed_one);
        assert_eq!(
            placed.placed_boat,
            Some(PlacedBoatInfo {
                pos: [0.5, 65.0, 3.5],
                yaw: -90.0,
            })
        );

        // Blocked space above water rejects boat placement
        world.set(0, 65, 3, RaycastBlockKind::Solid);
        let blocked = ctrl.on_right_click_item(boat, &ctx, &world);
        assert!(blocked.placed_boat.is_none());
        assert!(!blocked.consumed_one);

        // Snow layer lowers boat spawn Y by 1 (ItemBoat.java lines 67-69)
        let mut snow_world = TestWorld::new();
        snow_world.set_block_state(0, 64, 3, RaycastBlockKind::NonSolidSelectable, BLOCK_SNOW_LAYER, 0);
        let on_snow = ctrl.on_right_click_item(boat, &ctx, &snow_world);
        assert_eq!(
            on_snow.placed_boat,
            Some(PlacedBoatInfo {
                pos: [0.5, 64.0, 3.5],
                yaw: -90.0,
            })
        );

        // 2. ItemFirework: block use launches at (pos + cursor), Survival consumes, Creative doesn't, ZERO C0A; air does nothing
        let fw = HeldItemStack::new(1, ITEM_FIREWORKS, 0, 16);
        let fw_block = ctrl.on_right_click_block(
            fw,
            [10, 64, 20],
            BlockFace::Up,
            [0.5, 1.0, 0.25],
            &ctx,
            &world,
        );
        assert!(!fw_block.swing_arm);
        assert_eq!(fw_block.packets.len(), 1);
        assert!(matches!(fw_block.packets[0], ItemUsePacket::UseItemOnBlock { item_id: ITEM_FIREWORKS, .. }));
        assert!(fw_block.consumed_one);
        assert_eq!(fw_block.launched_firework, Some([10.5, 65.0, 20.25]));

        let creative_ctx = PlayerUseContext {
            is_creative_mode: true,
            ..ctx
        };
        let fw_creative = ctrl.on_right_click_block(
            fw,
            [10, 64, 20],
            BlockFace::Up,
            [0.5, 1.0, 0.25],
            &creative_ctx,
            &world,
        );
        assert!(!fw_creative.consumed_one);
        assert_eq!(fw_creative.launched_firework, Some([10.5, 65.0, 20.25]));

        let fw_air = ctrl.on_right_click_item(fw, &ctx, &EmptyRaycastWorld);
        assert!(fw_air.launched_firework.is_none());
        assert!(!fw_air.consumed_one);

        // 3. Stacked empty buckets (count = 4) scoop water without replacing whole stack (ItemBucket.fillBucket)
        let mut water_world = TestWorld::new();
        water_world.set(0, 64, 3, RaycastBlockKind::WaterSource);
        let stacked_buckets = HeldItemStack::new(2, ITEM_BUCKET, 0, 4);
        let scoop_stacked = ctrl.on_right_click_item(stacked_buckets, &ctx, &water_world);
        assert_eq!(scoop_stacked.bucket_action, Some(BucketAction::ScoopedWater([0, 64, 3])));
        assert!(scoop_stacked.consumed_one);
        assert!(
            scoop_stacked.replacement_item.is_none(),
            "stacked empty buckets must decrement stack instead of replacing all 4 buckets"
        );
    }

    #[test]
    fn arrow_impact_continues_drag_gravity_bobber_aabb_move_and_pre_move_water() {
        // 1. Arrow hitting a wall does NOT early-return: still applies drag/gravity on impact tick
        let mut wall_world = TestWorld::new();
        wall_world.set(0, 65, 2, RaycastBlockKind::Solid);
        let mut arrow = ProjectileState::from_pos_and_velocity(
            ProjectileKind::Arrow,
            [0.5, 65.5, 0.5],
            [0.0, 0.0, 2.0],
        );
        let res = arrow.tick(&wall_world, None);
        assert!(res.impact.is_some());
        assert!(arrow.in_ground);
        // Tip rests 0.05 blocks back from z=2.0 -> 1.95
        assert!((arrow.pos[2] - 1.95).abs() < 1e-6);
        // Gravity -0.05F still applied after impact (EntityArrow.java:333-387)
        assert!((arrow.motion[1] - (-0.05_f32 as f64)).abs() < 1e-6);

        // 2. FishingBobber does NOT snap pos = hit_vec on block hit, and uses AABB move_entity in flight
        let mut floor_world = TestWorld::new();
        floor_world.set(0, 63, 0, RaycastBlockKind::Solid);
        let mut bobber = ProjectileState::from_pos_and_velocity(
            ProjectileKind::FishingBobber,
            [0.5, 64.1, 0.5],
            [0.0, -0.05, 0.0],
        );
        // Does not cross y=64 with raycast (64.1 -> 64.05), moves via AABB
        let _ = bobber.tick(&floor_world, None);
        assert!(!bobber.in_ground);
        assert!((bobber.pos[1] - 64.05).abs() < 1e-9);

        let mut hit_bobber = ProjectileState::from_pos_and_velocity(
            ProjectileKind::FishingBobber,
            [0.5, 64.5, 0.5],
            [0.0, -1.0, 0.0],
        );
        let hit_res = hit_bobber.tick(&floor_world, None);
        assert!(hit_res.impact.is_some());
        assert!(hit_bobber.in_ground);
        assert!(
            (hit_bobber.pos[1] - 64.5).abs() < 1e-12,
            "EntityFishHook must NOT snap pos to hit_vec on block impact"
        );

        // 3. Water detection runs BEFORE advancing position (Entity.java:301)
        let mut pool_world = TestWorld::new();
        pool_world.set(0, 100, 2, RaycastBlockKind::WaterSource);
        pool_world.set(0, 100, 3, RaycastBlockKind::WaterSource);
        let mut entry_snowball = ProjectileState::from_pos_and_velocity(
            ProjectileKind::Snowball,
            [0.5, 100.5, 0.5],
            [0.0, 0.0, 2.0],
        );
        // Tick 1: starts in air (z=0.5), lands inside water (z=2.5) -> pre-move water check is false -> air drag 0.99
        let t1 = entry_snowball.tick(&pool_world, None);
        assert!(!t1.in_water);
        assert!((entry_snowball.motion[2] - 2.0 * 0.99_f32 as f64).abs() < 1e-12);
        // Tick 2: starts inside water (z=2.5) -> pre-move water check is true -> water drag 0.8
        let t2 = entry_snowball.tick(&pool_world, None);
        assert!(t2.in_water);
    }

    #[test]
    fn fish_hook_unpins_next_tick_raycast_pos_zero_and_food_potion_effects_189() {
        // 1. EntityFishHook.java:278 does not set in_tile -> pops out of in_ground on next tick
        let mut floor_world = TestWorld::new();
        floor_world.set(0, 63, 0, RaycastBlockKind::Solid);
        let mut bobber = ProjectileState::from_pos_and_velocity(
            ProjectileKind::FishingBobber,
            [0.5, 64.5, 0.5],
            [0.0, -1.0, 0.0],
        );
        let hit_tick = bobber.tick(&floor_world, None);
        assert!(hit_tick.impact.is_some());
        assert!(bobber.in_ground);
        assert!(bobber.in_tile.is_none());

        // Next tick: in_tile is None -> releases in_ground with scaled velocity instead of sticking permanently
        let mut rng = JavaRandom::new(7);
        let _ = bobber.tick(&floor_world, Some(&mut rng));
        assert!(
            !bobber.in_ground,
            "EntityFishHook must not permanently stick to ground (vanilla leaves inTile = null)"
        );

        // 2. IEEE-754 +0.0 raycast boundary (World.java:687-697): ray starting on exact integer x=1.0 going -X
        let mut ray_world = TestWorld::new();
        ray_world.set(0, 64, 0, RaycastBlockKind::Solid);
        let boundary_hit = raycast_blocks_with_liquids(
            &ray_world,
            [1.0, 64.5, 0.5],
            [-0.5, 64.5, 0.5],
            false,
            false,
        )
        .expect("ray starting on exact integer plane must hit adjacent block");
        assert_eq!(boundary_hit.block_pos, [0, 64, 0]);
        assert_eq!(boundary_hit.face, BlockFace::East);

        // 3. Exact 1.8.9 FoodProperties post-eat potion effects
        assert_eq!(
            food_properties(ITEM_GOLDEN_APPLE, 0).unwrap().potion_effects,
            &[(10, 100, 1, 1.0), (22, 2400, 0, 1.0)]
        );
        assert_eq!(
            food_properties(ITEM_GOLDEN_APPLE, 1).unwrap().potion_effects,
            &[
                (10, 600, 4, 1.0),
                (11, 6000, 0, 1.0),
                (12, 6000, 0, 1.0),
                (22, 2400, 0, 1.0),
            ]
        );
        assert_eq!(
            food_properties(ITEM_ROTTEN_FLESH, 0).unwrap().potion_effects,
            &[(17, 600, 0, 0.8)]
        );
        assert_eq!(
            food_properties(ITEM_CHICKEN, 0).unwrap().potion_effects,
            &[(17, 600, 0, 0.3)]
        );
        assert_eq!(
            food_properties(ITEM_SPIDER_EYE, 0).unwrap().potion_effects,
            &[(19, 100, 0, 1.0)]
        );
        assert_eq!(
            food_properties(ITEM_POISONOUS_POTATO, 0).unwrap().potion_effects,
            &[(19, 100, 0, 0.6)]
        );
        assert_eq!(
            food_properties(ITEM_FISH, 3).unwrap().potion_effects,
            &[(19, 1200, 3, 1.0), (17, 300, 2, 1.0), (9, 300, 1, 1.0)]
        );
        assert!(food_properties(ITEM_APPLE, 0).unwrap().potion_effects.is_empty());
    }
}
