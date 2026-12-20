//! Names and tints from item IDs and metadata, before resource-pack lookups.

use super::{WHITE, colormaps::*, hex_rgb};
use valkyria_assets::block_icons::banner_icon_key;
use valkyria_core::Face;
use valkyria_ui::ItemIconAtlas;
use valkyria_world::{TintKind, face_texture_and_tint};

/// Vanilla default dyed leather armor brown (`#A06540`).
pub(super) const LEATHER_DEFAULT_TINT: [f32; 4] = [160.0 / 255.0, 101.0 / 255.0, 64.0 / 255.0, 1.0];

/// Base and overlay colors by entity ID. Pairs follow the same order as the icon layers.
const fn spawn_egg_colors(entity_id: i16) -> ([f32; 4], [f32; 4]) {
    let (base, spots) = match entity_id {
        50 => (0x0DA70B, 0x000000),  // Creeper
        51 => (0xC1C1C1, 0x494949),  // Skeleton
        52 => (0x342D27, 0xA80E0E),  // Spider
        54 => (0x00AFAF, 0x799C65),  // Zombie
        55 => (0x51A03E, 0x7EBF6E),  // Slime
        56 => (0xF9F9F9, 0xBCBCBC),  // Ghast
        57 => (0xEA9393, 0x4C7129),  // Zombie Pigman
        58 => (0x161616, 0x000000),  // Enderman
        59 => (0x0C424E, 0xA80E0E),  // Cave Spider
        60 => (0x6E6E6E, 0x303030),  // Silverfish
        61 => (0xF6B201, 0xFFF87E),  // Blaze
        62 => (0x340000, 0xFCFC00),  // Magma Cube
        65 => (0x4C3E30, 0x0F0F0F),  // Bat
        66 => (0x340000, 0x51A03E),  // Witch
        67 => (0x161616, 0x6E6E6E),  // Endermite
        68 => (0x5A8272, 0xF17D30),  // Guardian
        90 => (0xF0A5A2, 0xDB635F),  // Pig
        91 => (0xE7E7E7, 0xFFB5B5),  // Sheep
        92 => (0x443626, 0xA1A1A1),  // Cow
        93 => (0xA1A1A1, 0xFF0000),  // Chicken
        94 => (0x223B4D, 0x708899),  // Squid
        95 => (0xD7D3D3, 0xCEAF96),  // Wolf
        96 => (0xA00F10, 0xB7B7B7),  // Mooshroom
        98 => (0xEFDE7D, 0x564434),  // Ocelot
        100 => (0xC09E7D, 0xEEE500), // Horse
        101 => (0x995F40, 0x734831), // Rabbit
        120 => (0x563C33, 0xBD8B72), // Villager

        _ => return (WHITE, WHITE),
    };
    (hex_rgb(base), hex_rgb(spots))
}

/// Default vanilla 1.8.9 Firework Star overlay tint (`9079434` = `0x8A8A8A`, `ItemFireworkCharge.java:18`).
const FIREWORK_CHARGE_DEFAULT_TINT: [f32; 4] = hex_rgb(0x8A8A8A);

/// Optional second sprite layer (e.g. untinted potion glass over colored liquid, spawn egg spots,
/// untinted leather armor trim overlay, firework star color overlay, banner dye cloth overlay).
pub(super) fn resolve_icon_overlay(item_id: i16, damage: i16) -> Option<(&'static str, [f32; 4])> {
    match item_id {
        176 | 177 | 425 => Some(("banner_overlay", dye_damage_tint(damage))),
        298 => Some(("leather_helmet_overlay", WHITE)),
        299 => Some(("leather_chestplate_overlay", WHITE)),
        300 => Some(("leather_leggings_overlay", WHITE)),
        301 => Some(("leather_boots_overlay", WHITE)),
        373 => {
            let bottle = if (damage & 0x4000) != 0 { "potion_bottle_splash" } else { "potion_bottle_drinkable" };
            Some((bottle, WHITE))
        }
        383 => Some(("spawn_egg_overlay", spawn_egg_colors(damage).1)),
        402 => Some(("fireworks_charge_overlay", FIREWORK_CHARGE_DEFAULT_TINT)),
        _ => None,
    }
}

/// Exact vanilla 1.8.9 `Potion.java` liquid tint for potion damage bits (`item_id == 373`).
pub const fn potion_tint(damage: i16) -> [f32; 4] {
    if damage == 0 {
        return hex_rgb(0x385DC6); // Water Bottle
    }
    match damage & 0x0F {
        1 => hex_rgb(0xCD5CAB),  // Regeneration
        2 => hex_rgb(0x7CAFC6),  // Swiftness
        3 => hex_rgb(0xE49A3A),  // Fire Resistance
        4 => hex_rgb(0x4E9331),  // Poison
        5 => hex_rgb(0xF82423),  // Healing
        6 => hex_rgb(0x1F1FA1),  // Night Vision
        8 => hex_rgb(0x484D48),  // Weakness
        9 => hex_rgb(0x932423),  // Strength
        10 => hex_rgb(0x5A6C81), // Slowness
        11 => hex_rgb(0x22FF4C), // Leaping
        12 => hex_rgb(0x430A09), // Harming
        13 => hex_rgb(0x2E5299), // Water Breathing
        14 => hex_rgb(0x7F8392), // Invisibility
        _ => hex_rgb(0x385DC6),  // Mundane / Awkward / Thick
    }
}

/// Exact vanilla 1.8.9 `EnumDyeColor.byDyeDamage` color tint (used for banners `425`).
pub(super) const fn dye_damage_tint(damage: i16) -> [f32; 4] {
    match damage & 0x0F {
        0 => hex_rgb(0x191919),  // Black
        1 => hex_rgb(0x993333),  // Red
        2 => hex_rgb(0x667F33),  // Green
        3 => hex_rgb(0x664C33),  // Brown
        4 => hex_rgb(0x334CB2),  // Blue
        5 => hex_rgb(0x7F3FB2),  // Purple
        6 => hex_rgb(0x4C7F99),  // Cyan
        7 => hex_rgb(0x999999),  // Light Gray
        8 => hex_rgb(0x4C4C4C),  // Gray
        9 => hex_rgb(0xF27FA5),  // Pink
        10 => hex_rgb(0x7FCC19), // Lime
        11 => hex_rgb(0xE5E533), // Yellow
        12 => hex_rgb(0x6699D8), // Light Blue
        13 => hex_rgb(0xB24CD8), // Magenta
        14 => hex_rgb(0xD87F33), // Orange
        _ => WHITE,              // White (15)
    }
}

/// Exact vanilla 1.8.9 `assets/minecraft/textures/items/*.png` basename for items `256..=431`
/// and music discs `2256..=2267`.
fn item_texture_spec(id: i16, damage: i16) -> (ItemIconAtlas, &'static str, [f32; 4]) {
    match id {
        263 => (ItemIconAtlas::Items, if damage == 1 { "charcoal" } else { "coal" }, WHITE),
        298 => (ItemIconAtlas::Items, "leather_helmet", LEATHER_DEFAULT_TINT),
        299 => (ItemIconAtlas::Items, "leather_chestplate", LEATHER_DEFAULT_TINT),
        300 => (ItemIconAtlas::Items, "leather_leggings", LEATHER_DEFAULT_TINT),
        301 => (ItemIconAtlas::Items, "leather_boots", LEATHER_DEFAULT_TINT),
        349 => (
            ItemIconAtlas::Items,
            match damage {
                1 => "fish_salmon_raw",
                2 => "fish_clownfish_raw",
                3 => "fish_pufferfish_raw",
                _ => "fish_cod_raw",
            },
            WHITE,
        ),
        350 => (
            ItemIconAtlas::Items,
            match damage {
                1 => "fish_salmon_cooked",
                _ => "fish_cod_cooked",
            },
            WHITE,
        ),
        351 => (
            ItemIconAtlas::Items,
            match damage & 0x0F {
                0 => "dye_powder_black",
                1 => "dye_powder_red",
                2 => "dye_powder_green",
                3 => "dye_powder_brown",
                4 => "dye_powder_blue",
                5 => "dye_powder_purple",
                6 => "dye_powder_cyan",
                7 => "dye_powder_silver",
                8 => "dye_powder_gray",
                9 => "dye_powder_pink",
                10 => "dye_powder_lime",
                11 => "dye_powder_yellow",
                12 => "dye_powder_light_blue",
                13 => "dye_powder_magenta",
                14 => "dye_powder_orange",
                _ => "dye_powder_white",
            },
            WHITE,
        ),
        373 => (ItemIconAtlas::Items, "potion_overlay", potion_tint(damage)),
        383 => (ItemIconAtlas::Items, "spawn_egg", spawn_egg_colors(damage).0),
        397 => (
            ItemIconAtlas::BlockIcons,
            match damage {
                1 => "skull_wither",
                2 => "skull_zombie",
                3 => "skull_char",
                4 => "skull_creeper",
                _ => "skull_skeleton",
            },
            WHITE,
        ),
        425 => (ItemIconAtlas::BlockIcons, banner_icon_key((damage.max(0) as u16) & 15), WHITE),

        _ => (ItemIconAtlas::Items, sprite_name(id), WHITE),
    }
}

/// Single-layer item textures keyed by their numeric IDs.
fn sprite_name(id: i16) -> &'static str {
    match id {
        256 => "iron_shovel",
        257 => "iron_pickaxe",
        258 => "iron_axe",
        259 => "flint_and_steel",
        260 => "apple",
        261 => "bow_standby",
        262 => "arrow",
        264 => "diamond",
        265 => "iron_ingot",
        266 => "gold_ingot",
        267 => "iron_sword",
        268 => "wood_sword",
        269 => "wood_shovel",
        270 => "wood_pickaxe",
        271 => "wood_axe",
        272 => "stone_sword",
        273 => "stone_shovel",
        274 => "stone_pickaxe",
        275 => "stone_axe",
        276 => "diamond_sword",
        277 => "diamond_shovel",
        278 => "diamond_pickaxe",
        279 => "diamond_axe",
        280 => "stick",
        281 => "bowl",
        282 => "mushroom_stew",
        283 => "gold_sword",
        284 => "gold_shovel",
        285 => "gold_pickaxe",
        286 => "gold_axe",
        287 => "string",
        288 => "feather",
        289 => "gunpowder",
        290 => "wood_hoe",
        291 => "stone_hoe",
        292 => "iron_hoe",
        293 => "diamond_hoe",
        294 => "gold_hoe",
        295 => "seeds_wheat",
        296 => "wheat",
        297 => "bread",
        302 => "chainmail_helmet",
        303 => "chainmail_chestplate",
        304 => "chainmail_leggings",
        305 => "chainmail_boots",
        306 => "iron_helmet",
        307 => "iron_chestplate",
        308 => "iron_leggings",
        309 => "iron_boots",
        310 => "diamond_helmet",
        311 => "diamond_chestplate",
        312 => "diamond_leggings",
        313 => "diamond_boots",
        314 => "gold_helmet",
        315 => "gold_chestplate",
        316 => "gold_leggings",
        317 => "gold_boots",
        318 => "flint",
        319 => "porkchop_raw",
        320 => "porkchop_cooked",
        321 => "painting",
        322 => "apple_golden",
        323 => "sign",
        324 => "door_wood",
        325 => "bucket_empty",
        326 => "bucket_water",
        327 => "bucket_lava",
        328 => "minecart_normal",
        329 => "saddle",
        330 => "door_iron",
        331 => "redstone_dust",
        332 => "snowball",
        333 => "boat",
        334 => "leather",
        335 => "bucket_milk",
        336 => "brick",
        337 => "clay_ball",
        338 => "reeds",
        339 => "paper",
        340 => "book_normal",
        341 => "slimeball",
        342 => "minecart_chest",
        343 => "minecart_furnace",
        344 => "egg",
        345 => "compass",
        346 => "fishing_rod_uncast",
        347 => "clock",
        348 => "glowstone_dust",
        352 => "bone",
        353 => "sugar",
        354 => "cake",
        355 => "bed",
        356 => "repeater",
        357 => "cookie",
        358 => "map_filled",
        359 => "shears",
        360 => "melon",
        361 => "seeds_pumpkin",
        362 => "seeds_melon",
        363 => "beef_raw",
        364 => "beef_cooked",
        365 => "chicken_raw",
        366 => "chicken_cooked",
        367 => "rotten_flesh",
        368 => "ender_pearl",
        369 => "blaze_rod",
        370 => "ghast_tear",
        371 => "gold_nugget",
        372 => "nether_wart",
        374 => "potion_bottle_empty",
        375 => "spider_eye",
        376 => "spider_eye_fermented",
        377 => "blaze_powder",
        378 => "magma_cream",
        379 => "brewing_stand",
        380 => "cauldron",
        381 => "ender_eye",
        382 => "melon_speckled",
        384 => "experience_bottle",
        385 => "fireball",
        386 => "book_writable",
        387 => "book_written",
        388 => "emerald",
        389 => "item_frame",
        390 => "flower_pot",
        391 => "carrot",
        392 => "potato",
        393 => "potato_baked",
        394 => "potato_poisonous",
        395 => "map_empty",
        396 => "carrot_golden",
        398 => "carrot_on_a_stick",
        399 => "nether_star",
        400 => "pumpkin_pie",
        401 => "fireworks",
        402 => "fireworks_charge",
        403 => "book_enchanted",
        404 => "comparator",
        405 => "netherbrick",
        406 => "quartz",
        407 => "minecart_tnt",
        408 => "minecart_hopper",
        409 => "prismarine_shard",
        410 => "prismarine_crystals",
        411 => "rabbit_raw",
        412 => "rabbit_cooked",
        413 => "rabbit_stew",
        414 => "rabbit_foot",
        415 => "rabbit_hide",
        416 => "wooden_armorstand",
        417 => "iron_horse_armor",
        418 => "gold_horse_armor",
        419 => "diamond_horse_armor",
        420 => "lead",
        421 => "name_tag",
        422 => "minecart_command_block",
        423 => "mutton_raw",
        424 => "mutton_cooked",
        427 => "door_spruce",
        428 => "door_birch",
        429 => "door_jungle",
        430 => "door_acacia",
        431 => "door_dark_oak",
        // Music Discs (2256..=2267)
        2256 => "record_13",
        2257 => "record_cat",
        2258 => "record_blocks",
        2259 => "record_chirp",
        2260 => "record_far",
        2261 => "record_mall",
        2262 => "record_mellohi",
        2263 => "record_stal",
        2264 => "record_strad",
        2265 => "record_ward",
        2266 => "record_11",
        2267 => "record_wait",
        _ => "barrier",
    }
}

/// Exact vanilla 1.8.9 inventory icon atlas, PNG basename, and multiplicative tint for any
/// block ID `1..=197` (including damage subtypes and blocks whose inventory icon is an item PNG).
fn block_texture_spec(id: i16, damage: i16) -> (ItemIconAtlas, &'static str, [f32; 4]) {
    let meta = (damage as u16) & 0xF;
    match id {
        // Blocks whose vanilla inventory icon lives in `assets/minecraft/textures/items/*.png`
        26 => (ItemIconAtlas::Items, "bed", WHITE),
        63 | 68 => (ItemIconAtlas::Items, "sign", WHITE),
        64 => (ItemIconAtlas::Items, "door_wood", WHITE),
        71 => (ItemIconAtlas::Items, "door_iron", WHITE),
        83 => (ItemIconAtlas::Items, "reeds", WHITE),
        92 => (ItemIconAtlas::Items, "cake", WHITE),
        93 | 94 => (ItemIconAtlas::Items, "repeater", WHITE),
        117 => (ItemIconAtlas::Items, "brewing_stand", WHITE),
        118 => (ItemIconAtlas::Items, "cauldron", WHITE),
        140 => (ItemIconAtlas::Items, "flower_pot", WHITE),
        144 => item_texture_spec(397, damage),
        149 | 150 => (ItemIconAtlas::Items, "comparator", WHITE),
        154 => (ItemIconAtlas::Items, "hopper", WHITE),
        166 => (ItemIconAtlas::Items, "barrier", WHITE),
        176 | 177 => item_texture_spec(425, damage),
        193 => (ItemIconAtlas::Items, "door_spruce", WHITE),
        194 => (ItemIconAtlas::Items, "door_birch", WHITE),
        195 => (ItemIconAtlas::Items, "door_jungle", WHITE),
        196 => (ItemIconAtlas::Items, "door_acacia", WHITE),
        197 => (ItemIconAtlas::Items, "door_dark_oak", WHITE),

        // Iconic front/top inventory faces & biome-tinted subtypes in `BlockAtlas`
        18 => match meta & 3 {
            1 => (ItemIconAtlas::Blocks, "leaves_spruce", SPRUCE_FOLIAGE_TINT),
            2 => (ItemIconAtlas::Blocks, "leaves_birch", BIRCH_FOLIAGE_TINT),
            3 => (ItemIconAtlas::Blocks, "leaves_jungle", active_foliage_tint()),
            _ => (ItemIconAtlas::Blocks, "leaves_oak", active_foliage_tint()),
        },
        23 => (ItemIconAtlas::Blocks, "dispenser_front_horizontal", WHITE),
        29 => (ItemIconAtlas::Blocks, "piston_top_sticky", WHITE),
        33 => (ItemIconAtlas::Blocks, "piston_side", WHITE),
        54 => (ItemIconAtlas::BlockIcons, "chest", WHITE),
        146 => (ItemIconAtlas::BlockIcons, "trapped_chest", WHITE),
        58 => (ItemIconAtlas::Blocks, "crafting_table_front", WHITE),
        61 => (ItemIconAtlas::Blocks, "furnace_front_off", WHITE),
        62 => (ItemIconAtlas::Blocks, "furnace_front_on", WHITE),
        86 => (ItemIconAtlas::Blocks, "pumpkin_face_off", WHITE),
        91 => (ItemIconAtlas::Blocks, "pumpkin_face_on", WHITE),
        111 => (ItemIconAtlas::Blocks, "waterlily", LILY_PAD_ITEM_TINT),
        116 => (ItemIconAtlas::Blocks, "enchanting_table_top", WHITE),
        130 => (ItemIconAtlas::BlockIcons, "ender_chest", WHITE),
        145 => (
            ItemIconAtlas::Blocks,
            match meta & 3 {
                1 => "anvil_top_damaged_1",
                2 => "anvil_top_damaged_2",
                _ => "anvil_top_damaged_0",
            },
            WHITE,
        ),
        151 => (ItemIconAtlas::Blocks, "daylight_detector_top", WHITE),
        158 => (ItemIconAtlas::Blocks, "dropper_front_horizontal", WHITE),
        175 => match meta & 7 {
            0 => (ItemIconAtlas::Blocks, "double_plant_sunflower_front", WHITE),
            1 => (ItemIconAtlas::Blocks, "double_plant_syringa_top", WHITE),
            2 => (ItemIconAtlas::Blocks, "double_plant_grass_top", active_grass_tint()),
            3 => (ItemIconAtlas::Blocks, "double_plant_fern_top", active_grass_tint()),
            4 => (ItemIconAtlas::Blocks, "double_plant_rose_top", WHITE),
            5 => (ItemIconAtlas::Blocks, "double_plant_paeonia_top", WHITE),
            _ => (ItemIconAtlas::Blocks, "double_plant_grass_top", active_grass_tint()),
        },
        178 => (ItemIconAtlas::Blocks, "daylight_detector_inverted_top", WHITE),

        // All remaining 1.8.9 blocks (`1..=197`) via `valkyria_world::face_texture_and_tint`
        _ => {
            let state = ((id as u16) << 4) | meta;
            let (tex_name, tint) = face_texture_and_tint(state, Face::North);
            let color = match tint {
                TintKind::Grass => active_grass_tint(),
                TintKind::Foliage => active_foliage_tint(),
                TintKind::Water => WATER_TINT,
                TintKind::None => WHITE,
            };
            (ItemIconAtlas::Blocks, tex_name, color)
        }
    }
}

/// Resolves any vanilla 1.8.9 `(item_id, damage)` into `(ItemIconAtlas, tile_name, color_tint)`.
pub fn resolve_icon_spec(item_id: i16, damage: i16) -> (ItemIconAtlas, &'static str, [f32; 4]) {
    if item_id > 0 && item_id < 256 { block_texture_spec(item_id, damage) } else { item_texture_spec(item_id, damage) }
}
