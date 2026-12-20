use valkyria_inventory::advanced_containers::build_enchantment_list;
use valkyria_nbt::combat_and_enchants::EnchantmentId;
use valkyria_nbt::commands_and_loot::JavaRandom;
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};

use crate::*;

/// Vanilla 1.8.9 `EntityVillager.PriceInfo.getPrice(Random)` (`EntityVillager.java:960-968`).
#[inline]
fn villager_price_info(first: i32, second: i32, rng: &mut JavaRandom) -> i32 {
    if first >= second {
        first
    } else {
        first + rng.next_int((second - first + 1) as u32) as i32
    }
}

/// Vanilla 1.8.9 `EntityVillager.getDisplayName()` career translation key (`EntityVillager.java:647-686`).
pub(crate) fn villager_career_title_json(prof: i32, career_id: u8) -> &'static str {
    match prof.rem_euclid(5) {
        0 => match career_id % 4 {
            0 => r#"{"translate":"entity.Villager.farmer"}"#,
            1 => r#"{"translate":"entity.Villager.fisherman"}"#,
            2 => r#"{"translate":"entity.Villager.shepherd"}"#,
            _ => r#"{"translate":"entity.Villager.fletcher"}"#,
        },
        1 => r#"{"translate":"entity.Villager.librarian"}"#,
        2 => r#"{"translate":"entity.Villager.cleric"}"#,
        3 => match career_id % 3 {
            0 => r#"{"translate":"entity.Villager.armor"}"#,
            1 => r#"{"translate":"entity.Villager.weapon"}"#,
            _ => r#"{"translate":"entity.Villager.tool"}"#,
        },
        4 => match career_id % 2 {
            0 => r#"{"translate":"entity.Villager.butcher"}"#,
            _ => r#"{"translate":"entity.Villager.leather"}"#,
        },
        _ => r#"{"translate":"entity.Villager.name"}"#,
    }
}

/// Vanilla 1.8.9 `EntityVillager.DEFAULT_TRADE_LIST_MAP` (`EntityVillager.java:80-258, 825-968`):
/// returns the randomized `PriceInfo` trades for a single 1-based `career_level` across all 11 careers:
/// - Profession 0: `0` Farmer (4 tiers), `1` Fisherman (2 tiers), `2` Shepherd (2 tiers), `3` Fletcher (2 tiers)
/// - Profession 1: `0` Librarian (6 tiers, with randomized Enchanted Books)
/// - Profession 2: `0` Cleric (4 tiers)
/// - Profession 3: `0` Armorer (4 tiers), `1` Weapon Smith (3 tiers), `2` Tool Smith (3 tiers)
/// - Profession 4: `0` Butcher (2 tiers), `1` Leatherworker (3 tiers)
pub(crate) fn villager_trades_for_career(
    prof: i32,
    career_id: u8,
    career_level: u8,
    rng: &mut JavaRandom,
) -> Vec<MerchantTrade> {
    let make_trade = |buy_a: ItemStack, buy_b: Option<ItemStack>, sell: ItemStack| MerchantTrade {
        buy_a,
        buy_b,
        sell,
        uses: 0,
        max_uses: 7,
    };
    let emerald_for_items = |item_id: i16, first: i32, second: i32, rng: &mut JavaRandom| {
        let count = villager_price_info(first, second, rng).clamp(1, 64) as u8;
        make_trade(
            ItemStack::new(item_id, count, 0),
            None,
            ItemStack::new(388, 1, 0),
        )
    };
    let item_for_emeralds =
        |item_id: i16, meta: i16, first: i32, second: i32, rng: &mut JavaRandom| {
            let p = villager_price_info(first, second, rng);
            if p < 0 {
                make_trade(
                    ItemStack::new(388, 1, 0),
                    None,
                    ItemStack::new(item_id, (-p).clamp(1, 64) as u8, meta),
                )
            } else {
                make_trade(
                    ItemStack::new(388, p.clamp(1, 64) as u8, 0),
                    None,
                    ItemStack::new(item_id, 1, meta),
                )
            }
        };
    let item_and_emerald_to_item = |buy_id: i16,
                                    buy_first: i32,
                                    buy_second: i32,
                                    sell_id: i16,
                                    sell_first: i32,
                                    sell_second: i32,
                                    rng: &mut JavaRandom| {
        let buy_cnt = villager_price_info(buy_first, buy_second, rng).clamp(1, 64) as u8;
        let sell_cnt = villager_price_info(sell_first, sell_second, rng).clamp(1, 64) as u8;
        make_trade(
            ItemStack::new(buy_id, buy_cnt, 0),
            Some(ItemStack::new(388, 1, 0)),
            ItemStack::new(sell_id, sell_cnt, 0),
        )
    };
    let enchanted_book_for_emeralds = |rng: &mut JavaRandom| {
        let ench = EnchantmentId::ALL[rng.next_int(EnchantmentId::ALL.len() as u32) as usize];
        let max_lvl = ench.max_level().max(1) as u32;
        // A fixed level consumes no random draw in MathHelper.getRandomIntegerInRange.
        let lvl = rng.next_int_range(1, max_lvl) as i16;
        let price =
            (2 + rng.next_int((5 + i32::from(lvl) * 10) as u32) as i32 + 3 * i32::from(lvl))
                .min(64) as u8;
        let mut ench_book = ItemStack::new(403, 1, 0);
        let mut ec = NbtCompound::new();
        ec.set_short("id", ench.id());
        ec.set_short("lvl", lvl);
        let mut tag = NbtCompound::new();
        tag.set_list("StoredEnchantments", vec![NbtTag::Compound(ec)]);
        ench_book.nbt = Some(tag);
        make_trade(
            ItemStack::new(340, 1, 0),
            Some(ItemStack::new(388, price, 0)),
            ench_book,
        )
    };
    let enchanted_item_for_emeralds =
        |item_id: i16, first: i32, second: i32, rng: &mut JavaRandom| {
            let price = villager_price_info(first, second, rng).clamp(1, 64) as u8;
            let mut sell = ItemStack::new(item_id, 1, 0);
            let ench_level = 5 + rng.next_int(15) as i32;
            let rolled = build_enchantment_list(rng, item_id, ench_level);
            if !rolled.is_empty() {
                let mut list = Vec::with_capacity(rolled.len());
                for (eid, lvl) in rolled {
                    let mut ec = NbtCompound::new();
                    ec.set_short("id", eid as i16);
                    ec.set_short("lvl", lvl);
                    list.push(NbtTag::Compound(ec));
                }
                let mut tag = NbtCompound::new();
                tag.set_list("ench", list);
                sell.nbt = Some(tag);
            }
            make_trade(ItemStack::new(388, price, 0), None, sell)
        };

    match prof.rem_euclid(5) {
        // Profession 0: Farmer (0), Fisherman (1), Shepherd (2), Fletcher (3)
        0 => match (career_id % 4, career_level) {
            // Career 0: Farmer (4 tiers)
            (0, 1) => vec![
                emerald_for_items(296, 18, 22, rng), // Wheat -> Emerald
                emerald_for_items(392, 15, 19, rng), // Potato -> Emerald
                emerald_for_items(391, 15, 19, rng), // Carrot -> Emerald
                item_for_emeralds(297, 0, -4, -2, rng), // Emerald -> 2..=4 Bread
            ],
            (0, 2) => vec![
                emerald_for_items(86, 8, 13, rng),      // Pumpkin -> Emerald
                item_for_emeralds(400, 0, -3, -2, rng), // Emerald -> 2..=3 Pumpkin Pie
            ],
            (0, 3) => vec![
                emerald_for_items(103, 7, 12, rng),     // Melon Block -> Emerald
                item_for_emeralds(260, 0, -5, -7, rng), // Emerald -> 5 Apple (vanilla PriceInfo(-5, -7))
            ],
            (0, 4) => vec![
                item_for_emeralds(357, 0, -6, -10, rng), // Emerald -> 6 Cookie (vanilla PriceInfo(-6, -10))
                item_for_emeralds(354, 0, 1, 1, rng),    // 1 Emerald -> 1 Cake
            ],
            // Career 1: Fisherman (2 tiers)
            (1, 1) => vec![
                emerald_for_items(287, 15, 20, rng),                 // String -> Emerald
                emerald_for_items(263, 16, 24, rng),                 // Coal -> Emerald
                item_and_emerald_to_item(349, 6, 6, 350, 6, 6, rng), // 6 Fish + 1 Emerald -> 6 Cooked Fish
            ],
            (1, 2) => vec![
                enchanted_item_for_emeralds(346, 7, 8, rng), // 7..=8 Emeralds -> Enchanted Fishing Rod
            ],
            // Career 2: Shepherd (2 tiers)
            (2, 1) => vec![
                emerald_for_items(35, 16, 22, rng),   // Wool -> Emerald
                item_for_emeralds(359, 0, 3, 4, rng), // 3..=4 Emeralds -> Shears
            ],
            (2, 2) => (0..16i16)
                .map(|color| item_for_emeralds(35, color, 1, 2, rng))
                .collect(),
            // Career 3: Fletcher (2 tiers)
            (3, 1) => vec![
                emerald_for_items(287, 15, 20, rng),     // String -> Emerald
                item_for_emeralds(262, 0, -12, -8, rng), // Emerald -> 8..=12 Arrow
            ],
            (3, 2) => vec![
                item_for_emeralds(261, 0, 2, 3, rng),                 // 2..=3 Emeralds -> Bow
                item_and_emerald_to_item(13, 10, 10, 318, 6, 10, rng), // 10 Gravel + 1 Emerald -> 6..=10 Flint
            ],
            _ => Vec::new(),
        },
        // Profession 1: Librarian (0, 6 tiers)
        1 => match career_level {
            1 => vec![
                emerald_for_items(339, 24, 36, rng), // Paper -> Emerald
                enchanted_book_for_emeralds(rng),    // Book + Emeralds -> Enchanted Book
            ],
            2 => vec![
                emerald_for_items(340, 8, 10, rng),     // Book -> Emerald
                item_for_emeralds(345, 0, 10, 12, rng), // 10..=12 Emeralds -> Compass
                item_for_emeralds(47, 0, 3, 4, rng),    // 3..=4 Emeralds -> Bookshelf
            ],
            3 => vec![
                emerald_for_items(387, 2, 2, rng),      // 2 Written Books -> Emerald
                item_for_emeralds(347, 0, 10, 12, rng), // 10..=12 Emeralds -> Clock
                item_for_emeralds(20, 0, -5, -3, rng),  // Emerald -> 3..=5 Glass
            ],
            4 => vec![enchanted_book_for_emeralds(rng)],
            5 => vec![enchanted_book_for_emeralds(rng)],
            6 => vec![item_for_emeralds(421, 0, 20, 22, rng)], // 20..=22 Emeralds -> Name Tag
            _ => Vec::new(),
        },
        // Profession 2: Cleric (0, 4 tiers)
        2 => match career_level {
            1 => vec![
                emerald_for_items(367, 36, 40, rng), // Rotten Flesh -> Emerald
                emerald_for_items(266, 8, 10, rng),  // Gold Ingot -> Emerald
            ],
            2 => vec![
                item_for_emeralds(331, 0, -4, -1, rng), // Emerald -> 1..=4 Redstone
                item_for_emeralds(351, 4, -2, -1, rng), // Emerald -> 1..=2 Lapis Lazuli
            ],
            3 => vec![
                item_for_emeralds(381, 0, 7, 11, rng), // 7..=11 Emeralds -> Eye of Ender
                item_for_emeralds(89, 0, -3, -1, rng), // Emerald -> 1..=3 Glowstone
            ],
            4 => vec![item_for_emeralds(384, 0, 3, 11, rng)], // 3..=11 Emeralds -> Bottle o' Enchanting
            _ => Vec::new(),
        },
        // Profession 3: Armorer (0), Weapon Smith (1), Tool Smith (2)
        3 => match (career_id % 3, career_level) {
            // Career 0: Armorer (4 tiers)
            (0, 1) => vec![
                emerald_for_items(263, 16, 24, rng),  // Coal -> Emerald
                item_for_emeralds(306, 0, 4, 6, rng), // 4..=6 Emeralds -> Iron Helmet
            ],
            (0, 2) => vec![
                emerald_for_items(265, 7, 9, rng),      // Iron Ingot -> Emerald
                item_for_emeralds(307, 0, 10, 14, rng), // 10..=14 Emeralds -> Iron Chestplate
            ],
            (0, 3) => vec![
                emerald_for_items(264, 3, 4, rng),            // Diamond -> Emerald
                enchanted_item_for_emeralds(311, 16, 19, rng), // 16..=19 Emeralds -> Enchanted Diamond Chestplate
            ],
            (0, 4) => vec![
                item_for_emeralds(305, 0, 5, 7, rng),   // Chainmail Boots
                item_for_emeralds(304, 0, 9, 11, rng),  // Chainmail Leggings
                item_for_emeralds(302, 0, 5, 7, rng),   // Chainmail Helmet
                item_for_emeralds(303, 0, 11, 15, rng), // Chainmail Chestplate
            ],
            // Career 1: Weapon Smith (3 tiers)
            (1, 1) => vec![
                emerald_for_items(263, 16, 24, rng),  // Coal -> Emerald
                item_for_emeralds(258, 0, 6, 8, rng), // 6..=8 Emeralds -> Iron Axe
            ],
            (1, 2) => vec![
                emerald_for_items(265, 7, 9, rng),            // Iron Ingot -> Emerald
                enchanted_item_for_emeralds(267, 9, 10, rng), // 9..=10 Emeralds -> Enchanted Iron Sword
            ],
            (1, 3) => vec![
                emerald_for_items(264, 3, 4, rng),            // Diamond -> Emerald
                enchanted_item_for_emeralds(276, 12, 15, rng), // 12..=15 Emeralds -> Enchanted Diamond Sword
                enchanted_item_for_emeralds(279, 9, 12, rng),  // 9..=12 Emeralds -> Enchanted Diamond Axe
            ],
            // Career 2: Tool Smith (3 tiers)
            (2, 1) => vec![
                emerald_for_items(263, 16, 24, rng),          // Coal -> Emerald
                enchanted_item_for_emeralds(256, 5, 7, rng), // 5..=7 Emeralds -> Enchanted Iron Shovel
            ],
            (2, 2) => vec![
                emerald_for_items(265, 7, 9, rng),            // Iron Ingot -> Emerald
                enchanted_item_for_emeralds(257, 9, 11, rng), // 9..=11 Emeralds -> Enchanted Iron Pickaxe
            ],
            (2, 3) => vec![
                emerald_for_items(264, 3, 4, rng),            // Diamond -> Emerald
                enchanted_item_for_emeralds(278, 12, 15, rng), // 12..=15 Emeralds -> Enchanted Diamond Pickaxe
            ],
            _ => Vec::new(),
        },
        // Profession 4: Butcher (0), Leatherworker (1)
        _ => match (career_id % 2, career_level) {
            // Career 0: Butcher (2 tiers)
            (0, 1) => vec![
                emerald_for_items(319, 14, 18, rng), // Raw Porkchop -> Emerald
                emerald_for_items(365, 14, 18, rng), // Raw Chicken -> Emerald
            ],
            (0, 2) => vec![
                emerald_for_items(263, 16, 24, rng),    // Coal -> Emerald
                item_for_emeralds(320, 0, -7, -5, rng), // Emerald -> 5..=7 Cooked Porkchop
                item_for_emeralds(366, 0, -8, -6, rng), // Emerald -> 6..=8 Cooked Chicken
            ],
            // Career 1: Leatherworker (3 tiers)
            (1, 1) => vec![
                emerald_for_items(334, 9, 12, rng),   // Leather -> Emerald
                item_for_emeralds(300, 0, 2, 4, rng), // 2..=4 Emeralds -> Leather Leggings
            ],
            (1, 2) => vec![
                enchanted_item_for_emeralds(299, 7, 12, rng), // 7..=12 Emeralds -> Enchanted Leather Chestplate
            ],
            (1, 3) => vec![
                item_for_emeralds(329, 0, 8, 10, rng), // 8..=10 Emeralds -> Saddle
            ],
            _ => Vec::new(),
        },
    }
}

/// Vanilla 1.8.9 profession-specific Villager trade tables (`EntityVillager.DEFAULT_TRADE_LIST_MAP`).
/// Returns all tiers for career `0` of `profession` (`0` Farmer, `1` Librarian, `2` Cleric, `3` Armorer, `4` Butcher).
#[cfg(test)]
pub(crate) fn villager_trades_for_profession(profession: i32) -> Vec<MerchantTrade> {
    let mut rng = JavaRandom::new(10);
    let mut all = Vec::new();
    for tier in 1..=6u8 {
        let trades = villager_trades_for_career(profession, 0, tier, &mut rng);
        if trades.is_empty() {
            break;
        }
        all.extend(trades);
    }
    all
}
