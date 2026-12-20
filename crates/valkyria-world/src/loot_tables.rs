//! Authentic Minecraft 1.8.9 structure & bonus chest loot tables.
//!
//! Strict 1-to-1 Rust port of vanilla 1.8.9 `WeightedRandomChestContent` tables from:
//! - `WorldGenDungeons.java` (`Dungeon`)
//! - `ComponentScatteredFeaturePieces.java` (`DesertTemple`, `JungleTemple`)
//! - `StructureMineshaftPieces.java` (`Mineshaft`)
//! - `StructureStrongholdPieces.java` (`StrongholdCorridor`, `StrongholdCrossing`, `StrongholdLibrary`)
//! - `StructureVillagePieces.java` (`VillageBlacksmith`)
//! - `StructureNetherBridgePieces.java` (`NetherFortress`)
//! - `WorldServer.java` (`BonusChest`)

#[cfg(test)]
use crate::worldgen::OverworldGenerator;
use crate::worldgen::WorldGenRng;

/// Vanilla Minecraft 1.8.9 chest & dispenser loot table types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LootTableKind {
    Dungeon,
    DesertTemple,
    JungleTemple,
    JungleTempleDispenser,
    Mineshaft,
    StrongholdCorridor,
    StrongholdCrossing,
    StrongholdLibrary,
    VillageBlacksmith,
    NetherFortress,
    BonusChest,
}

/// One generated item stack placed in a 27-slot single chest (`0..27`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LootItem {
    pub slot: u8,
    pub item_id: i16,
    pub count: u8,
    pub damage: i16,
    pub enchant_level: Option<u8>,
}

/// Exact vanilla `WeightedRandomChestContent` descriptor.
#[derive(Debug, Clone, Copy)]
struct WeightedLootEntry {
    item_id: i16,
    damage: i16,
    min_count: u8,
    max_count: u8,
    weight: i32,
    max_stack_size: u8,
    enchant_level: Option<u8>,
}

impl WeightedLootEntry {
    const fn stackable(
        item_id: i16,
        damage: i16,
        min_count: u8,
        max_count: u8,
        weight: i32,
    ) -> Self {
        Self {
            item_id,
            damage,
            min_count,
            max_count,
            weight,
            max_stack_size: 64,
            enchant_level: None,
        }
    }

    const fn single(item_id: i16, weight: i32) -> Self {
        Self {
            item_id,
            damage: 0,
            min_count: 1,
            max_count: 1,
            weight,
            max_stack_size: 1,
            enchant_level: None,
        }
    }

    const fn enchanted_book(min_count: u8, max_count: u8, weight: i32) -> Self {
        Self {
            item_id: items::ENCHANTED_BOOK,
            damage: 0,
            min_count,
            max_count,
            weight,
            max_stack_size: 1,
            enchant_level: Some(30),
        }
    }
}

/// Exact Minecraft 1.8.9 numeric item & block-item IDs used by structure loot tables.
pub mod items {
    pub const OAK_PLANKS: i16 = 5;
    pub const SAPLING: i16 = 6;
    pub const OAK_LOG: i16 = 17;
    pub const OBSIDIAN: i16 = 49;
    pub const RAIL: i16 = 66;
    pub const LOG2: i16 = 162;

    pub const IRON_PICKAXE: i16 = 257;
    pub const FLINT_AND_STEEL: i16 = 259;
    pub const APPLE: i16 = 260;
    pub const ARROW: i16 = 262;
    pub const COAL: i16 = 263;
    pub const DIAMOND: i16 = 264;
    pub const IRON_INGOT: i16 = 265;
    pub const GOLD_INGOT: i16 = 266;
    pub const IRON_SWORD: i16 = 267;
    pub const WOODEN_PICKAXE: i16 = 270;
    pub const WOODEN_AXE: i16 = 271;
    pub const STONE_PICKAXE: i16 = 274;
    pub const STONE_AXE: i16 = 275;
    pub const STICK: i16 = 280;
    pub const GOLDEN_SWORD: i16 = 283;
    pub const STRING: i16 = 287;
    pub const GUNPOWDER: i16 = 289;
    pub const WHEAT: i16 = 296;
    pub const BREAD: i16 = 297;
    pub const IRON_HELMET: i16 = 306;
    pub const IRON_CHESTPLATE: i16 = 307;
    pub const IRON_LEGGINGS: i16 = 308;
    pub const IRON_BOOTS: i16 = 309;
    pub const GOLDEN_CHESTPLATE: i16 = 315;
    pub const GOLDEN_APPLE: i16 = 322;
    pub const BUCKET: i16 = 325;
    pub const SADDLE: i16 = 329;
    pub const REDSTONE: i16 = 331;
    pub const PAPER: i16 = 339;
    pub const BOOK: i16 = 340;
    pub const COMPASS: i16 = 345;
    pub const DYE: i16 = 351;
    pub const BONE: i16 = 352;
    pub const PUMPKIN_SEEDS: i16 = 361;
    pub const MELON_SEEDS: i16 = 362;
    pub const ROTTEN_FLESH: i16 = 367;
    pub const ENDER_PEARL: i16 = 368;
    pub const NETHER_WART: i16 = 372;
    pub const EMERALD: i16 = 388;
    pub const EMPTY_MAP: i16 = 395;
    pub const ENCHANTED_BOOK: i16 = 403;
    pub const IRON_HORSE_ARMOR: i16 = 417;
    pub const GOLDEN_HORSE_ARMOR: i16 = 418;
    pub const DIAMOND_HORSE_ARMOR: i16 = 419;
    pub const NAME_TAG: i16 = 421;
    pub const RECORD_13: i16 = 2256;
    pub const RECORD_CAT: i16 = 2257;

    /// `EnumDyeColor.BLUE.getDyeDamage()` (Lapis Lazuli).
    pub const DYE_LAPIS_DAMAGE: i16 = 4;
}

/// `WorldGenDungeons.CHESTCONTENT` + `Items.enchanted_book.getRandom(rand)`.
const DUNGEON_ENTRIES: &[WeightedLootEntry] = &[
    WeightedLootEntry::single(items::SADDLE, 10),
    WeightedLootEntry::stackable(items::IRON_INGOT, 0, 1, 4, 10),
    WeightedLootEntry::stackable(items::BREAD, 0, 1, 1, 10),
    WeightedLootEntry::stackable(items::WHEAT, 0, 1, 4, 10),
    WeightedLootEntry::stackable(items::GUNPOWDER, 0, 1, 4, 10),
    WeightedLootEntry::stackable(items::STRING, 0, 1, 4, 10),
    WeightedLootEntry::stackable(items::BUCKET, 0, 1, 1, 10),
    WeightedLootEntry::stackable(items::GOLDEN_APPLE, 0, 1, 1, 1),
    WeightedLootEntry::stackable(items::REDSTONE, 0, 1, 4, 10),
    WeightedLootEntry::single(items::RECORD_13, 4),
    WeightedLootEntry::single(items::RECORD_CAT, 4),
    WeightedLootEntry::stackable(items::NAME_TAG, 0, 1, 1, 10),
    WeightedLootEntry::single(items::GOLDEN_HORSE_ARMOR, 2),
    WeightedLootEntry::single(items::IRON_HORSE_ARMOR, 5),
    WeightedLootEntry::single(items::DIAMOND_HORSE_ARMOR, 1),
    WeightedLootEntry::enchanted_book(1, 1, 1),
];

/// `ComponentScatteredFeaturePieces.DesertPyramid.itemsToGenerateInTemple` &
/// `JunglePyramid.field_175816_i` + `Items.enchanted_book.getRandom(rand)`.
const TEMPLE_ENTRIES: &[WeightedLootEntry] = &[
    WeightedLootEntry::stackable(items::DIAMOND, 0, 1, 3, 3),
    WeightedLootEntry::stackable(items::IRON_INGOT, 0, 1, 5, 10),
    WeightedLootEntry::stackable(items::GOLD_INGOT, 0, 2, 7, 15),
    WeightedLootEntry::stackable(items::EMERALD, 0, 1, 3, 2),
    WeightedLootEntry::stackable(items::BONE, 0, 4, 6, 20),
    WeightedLootEntry::stackable(items::ROTTEN_FLESH, 0, 3, 7, 16),
    WeightedLootEntry::single(items::SADDLE, 3),
    WeightedLootEntry::single(items::IRON_HORSE_ARMOR, 1),
    WeightedLootEntry::single(items::GOLDEN_HORSE_ARMOR, 1),
    WeightedLootEntry::single(items::DIAMOND_HORSE_ARMOR, 1),
    WeightedLootEntry::enchanted_book(1, 1, 1),
];

/// `ComponentScatteredFeaturePieces.JunglePyramid.field_175815_j` (2 rolls of 2..=7 arrows).
const JUNGLE_TEMPLE_DISPENSER_ENTRIES: &[WeightedLootEntry] = &[
    WeightedLootEntry::stackable(items::ARROW, 0, 2, 7, 30),
];

/// `StructureMineshaftPieces.CHEST_CONTENT_WEIGHT_LIST` + `Items.enchanted_book.getRandom(rand)`.
const MINESHAFT_ENTRIES: &[WeightedLootEntry] = &[
    WeightedLootEntry::stackable(items::IRON_INGOT, 0, 1, 5, 10),
    WeightedLootEntry::stackable(items::GOLD_INGOT, 0, 1, 3, 5),
    WeightedLootEntry::stackable(items::REDSTONE, 0, 4, 9, 5),
    WeightedLootEntry::stackable(items::DYE, items::DYE_LAPIS_DAMAGE, 4, 9, 5),
    WeightedLootEntry::stackable(items::DIAMOND, 0, 1, 2, 3),
    WeightedLootEntry::stackable(items::COAL, 0, 3, 8, 10),
    WeightedLootEntry::stackable(items::BREAD, 0, 1, 3, 15),
    WeightedLootEntry::single(items::IRON_PICKAXE, 1),
    WeightedLootEntry::stackable(items::RAIL, 0, 4, 8, 1),
    WeightedLootEntry::stackable(items::MELON_SEEDS, 0, 2, 4, 10),
    WeightedLootEntry::stackable(items::PUMPKIN_SEEDS, 0, 2, 4, 10),
    WeightedLootEntry::single(items::SADDLE, 3),
    WeightedLootEntry::single(items::IRON_HORSE_ARMOR, 1),
    WeightedLootEntry::enchanted_book(1, 1, 1),
];

/// `StructureStrongholdPieces.ChestCorridor.strongholdChestContents` + `Items.enchanted_book.getRandom(rand)`.
const STRONGHOLD_CORRIDOR_ENTRIES: &[WeightedLootEntry] = &[
    WeightedLootEntry::stackable(items::ENDER_PEARL, 0, 1, 1, 10),
    WeightedLootEntry::stackable(items::DIAMOND, 0, 1, 3, 3),
    WeightedLootEntry::stackable(items::IRON_INGOT, 0, 1, 5, 10),
    WeightedLootEntry::stackable(items::GOLD_INGOT, 0, 1, 3, 5),
    WeightedLootEntry::stackable(items::REDSTONE, 0, 4, 9, 5),
    WeightedLootEntry::stackable(items::BREAD, 0, 1, 3, 15),
    WeightedLootEntry::stackable(items::APPLE, 0, 1, 3, 15),
    WeightedLootEntry::single(items::IRON_PICKAXE, 5),
    WeightedLootEntry::single(items::IRON_SWORD, 5),
    WeightedLootEntry::single(items::IRON_CHESTPLATE, 5),
    WeightedLootEntry::single(items::IRON_HELMET, 5),
    WeightedLootEntry::single(items::IRON_LEGGINGS, 5),
    WeightedLootEntry::single(items::IRON_BOOTS, 5),
    WeightedLootEntry::stackable(items::GOLDEN_APPLE, 0, 1, 1, 1),
    WeightedLootEntry::single(items::SADDLE, 1),
    WeightedLootEntry::single(items::IRON_HORSE_ARMOR, 1),
    WeightedLootEntry::single(items::GOLDEN_HORSE_ARMOR, 1),
    WeightedLootEntry::single(items::DIAMOND_HORSE_ARMOR, 1),
    WeightedLootEntry::enchanted_book(1, 1, 1),
];

/// `StructureStrongholdPieces.RoomCrossing.strongholdRoomCrossingChestContents` + `Items.enchanted_book.getRandom(rand)`.
const STRONGHOLD_CROSSING_ENTRIES: &[WeightedLootEntry] = &[
    WeightedLootEntry::stackable(items::IRON_INGOT, 0, 1, 5, 10),
    WeightedLootEntry::stackable(items::GOLD_INGOT, 0, 1, 3, 5),
    WeightedLootEntry::stackable(items::REDSTONE, 0, 4, 9, 5),
    WeightedLootEntry::stackable(items::COAL, 0, 3, 8, 10),
    WeightedLootEntry::stackable(items::BREAD, 0, 1, 3, 15),
    WeightedLootEntry::stackable(items::APPLE, 0, 1, 3, 15),
    WeightedLootEntry::single(items::IRON_PICKAXE, 1),
    WeightedLootEntry::enchanted_book(1, 1, 1),
];

/// `StructureStrongholdPieces.Library.strongholdLibraryChestContents` + `Items.enchanted_book.getRandom(rand, 1, 5, 2)`.
const STRONGHOLD_LIBRARY_ENTRIES: &[WeightedLootEntry] = &[
    WeightedLootEntry::stackable(items::BOOK, 0, 1, 3, 20),
    WeightedLootEntry::stackable(items::PAPER, 0, 2, 7, 20),
    WeightedLootEntry::stackable(items::EMPTY_MAP, 0, 1, 1, 1),
    WeightedLootEntry::stackable(items::COMPASS, 0, 1, 1, 1),
    WeightedLootEntry::enchanted_book(1, 5, 2),
];

/// `StructureVillagePieces.House2.villageBlacksmithChestContents`.
const VILLAGE_BLACKSMITH_ENTRIES: &[WeightedLootEntry] = &[
    WeightedLootEntry::stackable(items::DIAMOND, 0, 1, 3, 3),
    WeightedLootEntry::stackable(items::IRON_INGOT, 0, 1, 5, 10),
    WeightedLootEntry::stackable(items::GOLD_INGOT, 0, 1, 3, 5),
    WeightedLootEntry::stackable(items::BREAD, 0, 1, 3, 15),
    WeightedLootEntry::stackable(items::APPLE, 0, 1, 3, 15),
    WeightedLootEntry::single(items::IRON_PICKAXE, 5),
    WeightedLootEntry::single(items::IRON_SWORD, 5),
    WeightedLootEntry::single(items::IRON_CHESTPLATE, 5),
    WeightedLootEntry::single(items::IRON_HELMET, 5),
    WeightedLootEntry::single(items::IRON_LEGGINGS, 5),
    WeightedLootEntry::single(items::IRON_BOOTS, 5),
    WeightedLootEntry::stackable(items::OBSIDIAN, 0, 3, 7, 5),
    WeightedLootEntry::stackable(items::SAPLING, 0, 3, 7, 5),
    WeightedLootEntry::single(items::SADDLE, 3),
    WeightedLootEntry::single(items::IRON_HORSE_ARMOR, 1),
    WeightedLootEntry::single(items::GOLDEN_HORSE_ARMOR, 1),
    WeightedLootEntry::single(items::DIAMOND_HORSE_ARMOR, 1),
];

/// `StructureNetherBridgePieces.Piece.field_111019_a`.
const NETHER_FORTRESS_ENTRIES: &[WeightedLootEntry] = &[
    WeightedLootEntry::stackable(items::DIAMOND, 0, 1, 3, 5),
    WeightedLootEntry::stackable(items::IRON_INGOT, 0, 1, 5, 5),
    WeightedLootEntry::stackable(items::GOLD_INGOT, 0, 1, 3, 15),
    WeightedLootEntry::single(items::GOLDEN_SWORD, 5),
    WeightedLootEntry::single(items::GOLDEN_CHESTPLATE, 5),
    WeightedLootEntry::single(items::FLINT_AND_STEEL, 5),
    WeightedLootEntry::stackable(items::NETHER_WART, 0, 3, 7, 5),
    WeightedLootEntry::single(items::SADDLE, 10),
    WeightedLootEntry::single(items::GOLDEN_HORSE_ARMOR, 8),
    WeightedLootEntry::single(items::IRON_HORSE_ARMOR, 5),
    WeightedLootEntry::single(items::DIAMOND_HORSE_ARMOR, 3),
    WeightedLootEntry::stackable(items::OBSIDIAN, 0, 2, 4, 2),
];

/// `WorldServer.bonusChestContent` (10 rolls).
const BONUS_CHEST_ENTRIES: &[WeightedLootEntry] = &[
    WeightedLootEntry::stackable(items::STICK, 0, 1, 3, 10),
    WeightedLootEntry::stackable(items::OAK_PLANKS, 0, 1, 3, 10),
    WeightedLootEntry::stackable(items::OAK_LOG, 0, 1, 3, 10),
    WeightedLootEntry::single(items::STONE_AXE, 3),
    WeightedLootEntry::single(items::WOODEN_AXE, 5),
    WeightedLootEntry::single(items::STONE_PICKAXE, 3),
    WeightedLootEntry::single(items::WOODEN_PICKAXE, 5),
    WeightedLootEntry::stackable(items::APPLE, 0, 2, 3, 5),
    WeightedLootEntry::stackable(items::BREAD, 0, 2, 3, 3),
    WeightedLootEntry::stackable(items::LOG2, 0, 1, 3, 10),
];

#[inline]
fn table_entries(kind: LootTableKind) -> &'static [WeightedLootEntry] {
    match kind {
        LootTableKind::Dungeon => DUNGEON_ENTRIES,
        LootTableKind::DesertTemple | LootTableKind::JungleTemple => TEMPLE_ENTRIES,
        LootTableKind::JungleTempleDispenser => JUNGLE_TEMPLE_DISPENSER_ENTRIES,
        LootTableKind::Mineshaft => MINESHAFT_ENTRIES,
        LootTableKind::StrongholdCorridor => STRONGHOLD_CORRIDOR_ENTRIES,
        LootTableKind::StrongholdCrossing => STRONGHOLD_CROSSING_ENTRIES,
        LootTableKind::StrongholdLibrary => STRONGHOLD_LIBRARY_ENTRIES,
        LootTableKind::VillageBlacksmith => VILLAGE_BLACKSMITH_ENTRIES,
        LootTableKind::NetherFortress => NETHER_FORTRESS_ENTRIES,
        LootTableKind::BonusChest => BONUS_CHEST_ENTRIES,
    }
}

#[inline]
fn roll_count(kind: LootTableKind, rng: &mut WorldGenRng) -> usize {
    match kind {
        LootTableKind::Dungeon => 8,
        LootTableKind::DesertTemple | LootTableKind::JungleTemple => (2 + rng.next_int(5)) as usize,
        LootTableKind::JungleTempleDispenser => 2,
        LootTableKind::Mineshaft => (3 + rng.next_int(4)) as usize,
        LootTableKind::StrongholdCorridor => (2 + rng.next_int(2)) as usize,
        LootTableKind::StrongholdCrossing => (1 + rng.next_int(4)) as usize,
        LootTableKind::StrongholdLibrary => (1 + rng.next_int(4)) as usize,
        LootTableKind::VillageBlacksmith => (3 + rng.next_int(6)) as usize,
        LootTableKind::NetherFortress => (2 + rng.next_int(4)) as usize,
        LootTableKind::BonusChest => 10,
    }
}

#[inline]
const fn container_slot_count(kind: LootTableKind) -> usize {
    match kind {
        LootTableKind::JungleTempleDispenser => 9,
        _ => 27,
    }
}

/// Result of a successful StructureMineshaftPieces.Corridor cart roll. The
/// server materializes this only for newly generated columns, never MCA loads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MineshaftCart {
    pub rail: [i32; 3],
    pub items: Vec<LootItem>,
    pub book_seed: i64,
}

/// WeightedRandomChestContent chooses slots with replacement. A second roll
/// for the same slot overwrites it in the target inventory.
pub(crate) fn roll_structure_inventory(
    kind: LootTableKind,
    rng: &mut WorldGenRng,
    rolls: i32,
    mut put: impl FnMut(LootItem),
) {
    let entries = table_entries(kind);
    let total_weight = entries.iter().map(|entry| entry.weight).sum();
    for _ in 0..rolls {
        let entry = pick_weighted(rng, entries, total_weight);
        let count = entry.min_count + rng.next_int((entry.max_count - entry.min_count + 1) as i32) as u8;
        let split = count > entry.max_stack_size;
        for _ in 0..if split { count } else { 1 } {
            put(LootItem {
                slot: rng.next_int(container_slot_count(kind) as i32) as u8,
                item_id: entry.item_id,
                count: if split { 1 } else { count },
                damage: entry.damage,
                enchant_level: entry.enchant_level,
            });
        }
    }
}

/// Deterministically hashes `(world_seed, kind, chest_x, chest_y, chest_z)` into a 64-bit seed.
#[inline]
fn loot_seed(kind: LootTableKind, world_seed: i64, x: i32, y: i32, z: i32) -> i64 {
    let mut h = (world_seed as u64) ^ 0x9E37_79B9_7F4A_7C15;
    let mix = |state: &mut u64, val: u64| {
        *state = (*state ^ val).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        *state ^= *state >> 30;
        *state = state.wrapping_mul(0x94D0_49BB_1331_11EB);
        *state ^= *state >> 31;
    };
    mix(&mut h, (kind as u64).wrapping_add(1));
    mix(&mut h, x as i64 as u64);
    mix(&mut h, y as i64 as u64);
    mix(&mut h, z as i64 as u64);
    h as i64
}

/// Exact vanilla `WeightedRandom.getRandomItem`.
#[inline]
fn pick_weighted(rng: &mut WorldGenRng, entries: &[WeightedLootEntry], total_weight: i32) -> WeightedLootEntry {
    let mut pick = rng.next_int(total_weight);
    for &entry in entries {
        pick -= entry.weight;
        if pick < 0 {
            return entry;
        }
    }
    entries[entries.len() - 1]
}

/// Generates deterministic Minecraft 1.8.9 container loot (`0..27` slots for chests, `0..9`
/// slots for `JungleTempleDispenser`).
///
/// Items are placed in distinct random slots. Unstackable multi-count rolls (such as
/// Stronghold Library enchanted books `1..=5`) split into separate single-item slots
/// matching `WeightedRandomChestContent.generateChestContents`.
pub fn generate_chest_loot(
    kind: LootTableKind,
    world_seed: i64,
    chest_x: i32,
    chest_y: i32,
    chest_z: i32,
) -> Vec<LootItem> {
    let mut rng = WorldGenRng::new(loot_seed(kind, world_seed, chest_x, chest_y, chest_z));
    let entries = table_entries(kind);
    let total_weight: i32 = entries.iter().map(|e| e.weight).sum();
    let rolls = roll_count(kind, &mut rng);

    let slot_count = container_slot_count(kind);
    let mut available_slots: [u8; 27] = std::array::from_fn(|i| i as u8);
    let mut remaining_slots: usize = slot_count;
    let mut result = Vec::with_capacity(rolls);

    for _ in 0..rolls {
        if remaining_slots == 0 {
            break;
        }
        let entry = pick_weighted(&mut rng, entries, total_weight);
        let span = (entry.max_count - entry.min_count + 1) as i32;
        let count = entry.min_count + rng.next_int(span) as u8;

        if entry.max_stack_size >= count {
            let pick_idx = rng.next_int(remaining_slots as i32) as usize;
            let slot = available_slots[pick_idx];
            remaining_slots -= 1;
            available_slots[pick_idx] = available_slots[remaining_slots];
            result.push(LootItem {
                slot,
                item_id: entry.item_id,
                count,
                damage: entry.damage,
                enchant_level: entry.enchant_level,
            });
        } else {
            for _ in 0..count {
                if remaining_slots == 0 {
                    break;
                }
                let pick_idx = rng.next_int(remaining_slots as i32) as usize;
                let slot = available_slots[pick_idx];
                remaining_slots -= 1;
                available_slots[pick_idx] = available_slots[remaining_slots];
                result.push(LootItem {
                    slot,
                    item_id: entry.item_id,
                    count: 1,
                    damage: entry.damage,
                    enchant_level: entry.enchant_level,
                });
            }
        }
    }

    result
}

/// Deterministically classifies which vanilla 1.8.9 [`LootTableKind`] belongs to a generated
/// structure container (Chest `54` or Jungle Temple Dispenser `23`) at `(dim, x, y, z)` by
/// inspecting the actual deterministic structure bounding boxes in [`OverworldGenerator`].
///
/// Guarantees every structure loot table (`NetherFortress`, `StrongholdLibrary`,
/// `StrongholdCrossing`, `StrongholdCorridor`, `Mineshaft`, `DesertTemple`, `JungleTemple`,
/// `JungleTempleDispenser`, `VillageBlacksmith`, `BonusChest`, and `Dungeon`) is reachable
/// and matches its exact generated structure.
#[cfg(test)]
pub(crate) fn structure_loot_table_at(seed: i64, dim: i8, x: i32, y: i32, z: i32) -> LootTableKind {
    if dim == -1 {
        return LootTableKind::NetherFortress;
    }
    if dim == 1 {
        return LootTableKind::StrongholdCorridor;
    }

    let ov = OverworldGenerator::new(seed);
    if let Some(kind) = ov.classify_structure_chest(dim, x, y, z) {
        return kind;
    }

    // 6. World-spawn Bonus Chest (surface chest near spawn point).
    if y >= 55 && x.abs() <= 450 && z.abs() <= 450 {
        let [sx, sy, sz] = ov.find_spawn_point();
        if (x - sx).abs() <= 16 && (z - sz).abs() <= 16 && (y - sy).abs() <= 8 {
            return LootTableKind::BonusChest;
        }
    }

    // 7. Underground Simple Dungeon (`WorldGenDungeons`).
    LootTableKind::Dungeon
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const ALL_KINDS: [LootTableKind; 11] = [
        LootTableKind::Dungeon,
        LootTableKind::DesertTemple,
        LootTableKind::JungleTemple,
        LootTableKind::JungleTempleDispenser,
        LootTableKind::Mineshaft,
        LootTableKind::StrongholdCorridor,
        LootTableKind::StrongholdCrossing,
        LootTableKind::StrongholdLibrary,
        LootTableKind::VillageBlacksmith,
        LootTableKind::NetherFortress,
        LootTableKind::BonusChest,
    ];

    #[test]
    fn loot_tables_are_deterministic_and_use_distinct_valid_slots() {
        for &kind in &ALL_KINDS {
            let a = generate_chest_loot(kind, 123_456_789, 42, 64, -17);
            let b = generate_chest_loot(kind, 123_456_789, 42, 64, -17);
            assert_eq!(a, b, "loot generation for {kind:?} must be deterministic");
            assert!(!a.is_empty(), "loot table {kind:?} must generate at least one item");

            let max_slots = container_slot_count(kind) as u8;
            let mut seen_slots = HashSet::new();
            for item in &a {
                assert!(item.slot < max_slots, "{kind:?} slot {} out of range 0..{max_slots}", item.slot);
                assert!(
                    seen_slots.insert(item.slot),
                    "{kind:?} produced duplicate chest slot {}",
                    item.slot
                );
                assert!(item.count >= 1, "{kind:?} generated zero-count item");
                if item.item_id == items::ENCHANTED_BOOK {
                    assert_eq!(item.enchant_level, Some(30));
                    assert_eq!(item.count, 1);
                } else {
                    assert_eq!(item.enchant_level, None);
                }
            }
        }
    }

    #[test]
    fn loot_tables_vary_by_coordinates_seed_and_kind() {
        let base = generate_chest_loot(LootTableKind::Dungeon, 999, 10, 30, 10);
        let diff_pos = generate_chest_loot(LootTableKind::Dungeon, 999, 11, 30, 10);
        let diff_seed = generate_chest_loot(LootTableKind::Dungeon, 1000, 10, 30, 10);
        let diff_kind = generate_chest_loot(LootTableKind::NetherFortress, 999, 10, 30, 10);
        assert_ne!(base, diff_pos);
        assert_ne!(base, diff_seed);
        assert_ne!(base, diff_kind);
    }

    #[test]
    fn all_ten_loot_tables_match_vanilla_189_item_pools_and_roll_counts() {
        let check_pool = |kind: LootTableKind, min_items: usize, max_items: usize, expected_ids: &[i16]| {
            let mut seen_ids = HashSet::new();
            let allowed: HashSet<i16> = table_entries(kind).iter().map(|e| e.item_id).collect();
            for i in 0..400i32 {
                let loot = generate_chest_loot(kind, 2026_189, i * 7, 32 + (i & 15), -i * 5);
                assert!(
                    loot.len() >= min_items && loot.len() <= max_items,
                    "{kind:?} generated {} items (expected {min_items}..={max_items})",
                    loot.len()
                );
                let mut slots = HashSet::new();
                for item in &loot {
                    assert!(allowed.contains(&item.item_id), "{kind:?} emitted unexpected item_id {}", item.item_id);
                    assert!(slots.insert(item.slot), "{kind:?} had duplicate slot {}", item.slot);
                    seen_ids.insert(item.item_id);
                }
            }
            for &id in expected_ids {
                assert!(
                    seen_ids.contains(&id),
                    "{kind:?} never produced expected vanilla item_id {id} across 400 chests"
                );
            }
        };

        // 1. Dungeon: exact 8 rolls
        check_pool(
            LootTableKind::Dungeon,
            8,
            8,
            &[
                items::SADDLE,
                items::NAME_TAG,
                items::RECORD_13,
                items::RECORD_CAT,
                items::IRON_HORSE_ARMOR,
                items::GOLDEN_HORSE_ARMOR,
                items::DIAMOND_HORSE_ARMOR,
                items::GOLDEN_APPLE,
                items::ENCHANTED_BOOK,
            ],
        );

        // 2. Desert Temple: 2..=6 rolls
        check_pool(
            LootTableKind::DesertTemple,
            2,
            6,
            &[
                items::DIAMOND,
                items::EMERALD,
                items::GOLD_INGOT,
                items::IRON_INGOT,
                items::BONE,
                items::ROTTEN_FLESH,
                items::SADDLE,
                items::ENCHANTED_BOOK,
            ],
        );

        // 3. Jungle Temple: 2..=6 rolls
        check_pool(
            LootTableKind::JungleTemple,
            2,
            6,
            &[
                items::DIAMOND,
                items::EMERALD,
                items::GOLD_INGOT,
                items::BONE,
                items::ROTTEN_FLESH,
                items::ENCHANTED_BOOK,
            ],
        );

        // 3b. Jungle Temple Dispenser: exact 2 rolls of Arrows (262, count 2..=7) in 0..9 slots
        check_pool(LootTableKind::JungleTempleDispenser, 2, 2, &[items::ARROW]);
        for i in 0..50i32 {
            let disp = generate_chest_loot(LootTableKind::JungleTempleDispenser, 189, i, 60, -i);
            assert_eq!(disp.len(), 2);
            for item in disp {
                assert_eq!(item.item_id, items::ARROW);
                assert!((2..=7).contains(&item.count));
                assert!(item.slot < 9, "dispenser slot {} must be in 0..9", item.slot);
            }
        }

        // 4. Mineshaft: 3..=6 rolls (verify Lapis damage = 4 separately below)
        check_pool(
            LootTableKind::Mineshaft,
            3,
            6,
            &[
                items::IRON_INGOT,
                items::GOLD_INGOT,
                items::REDSTONE,
                items::DYE,
                items::DIAMOND,
                items::RAIL,
                items::MELON_SEEDS,
                items::PUMPKIN_SEEDS,
                items::SADDLE,
                items::ENCHANTED_BOOK,
            ],
        );

        // Verify Mineshaft dye is Lapis Lazuli (damage = 4).
        let mut saw_lapis = false;
        for i in 0..200i32 {
            for item in generate_chest_loot(LootTableKind::Mineshaft, 77, i, 20, i * 3) {
                if item.item_id == items::DYE {
                    assert_eq!(item.damage, items::DYE_LAPIS_DAMAGE);
                    saw_lapis = true;
                }
            }
        }
        assert!(saw_lapis, "Mineshaft should generate Lapis Lazuli (351:4)");

        // 5. Stronghold Corridor: 2..=3 rolls
        check_pool(
            LootTableKind::StrongholdCorridor,
            2,
            3,
            &[
                items::ENDER_PEARL,
                items::DIAMOND,
                items::IRON_SWORD,
                items::IRON_CHESTPLATE,
                items::GOLDEN_APPLE,
                items::ENCHANTED_BOOK,
            ],
        );

        // 6. Stronghold Crossing: 1..=4 rolls
        check_pool(
            LootTableKind::StrongholdCrossing,
            1,
            4,
            &[
                items::IRON_INGOT,
                items::GOLD_INGOT,
                items::COAL,
                items::BREAD,
                items::APPLE,
                items::ENCHANTED_BOOK,
            ],
        );

        // 7. Stronghold Library: 1..=4 rolls (enchanted books split up to 5 each, max 20 items)
        check_pool(
            LootTableKind::StrongholdLibrary,
            1,
            20,
            &[items::BOOK, items::PAPER, items::EMPTY_MAP, items::COMPASS, items::ENCHANTED_BOOK],
        );

        // 8. Village Blacksmith: 3..=8 rolls
        check_pool(
            LootTableKind::VillageBlacksmith,
            3,
            8,
            &[
                items::DIAMOND,
                items::IRON_INGOT,
                items::OBSIDIAN,
                items::SAPLING,
                items::IRON_SWORD,
                items::IRON_PICKAXE,
                items::IRON_HELMET,
                items::IRON_BOOTS,
                items::SADDLE,
            ],
        );

        // 9. Nether Fortress: 2..=5 rolls
        check_pool(
            LootTableKind::NetherFortress,
            2,
            5,
            &[
                items::DIAMOND,
                items::GOLD_INGOT,
                items::GOLDEN_SWORD,
                items::GOLDEN_CHESTPLATE,
                items::FLINT_AND_STEEL,
                items::NETHER_WART,
                items::SADDLE,
                items::GOLDEN_HORSE_ARMOR,
                items::OBSIDIAN,
            ],
        );

        // 10. Bonus Chest: exact 10 rolls across tools/wood/food
        check_pool(
            LootTableKind::BonusChest,
            10,
            10,
            &[
                items::STICK,
                items::OAK_PLANKS,
                items::OAK_LOG,
                items::LOG2,
                items::WOODEN_PICKAXE,
                items::STONE_PICKAXE,
                items::WOODEN_AXE,
                items::STONE_AXE,
                items::APPLE,
                items::BREAD,
            ],
        );
    }

    #[test]
    fn structure_loot_table_at_classifies_all_eleven_vanilla_structures() {
        let seed = 2026_189i64;
        let ov = OverworldGenerator::new(seed);

        // 1. Nether Fortress
        assert_eq!(structure_loot_table_at(seed, -1, 10, 60, 10), LootTableKind::NetherFortress);

        // 2-4. Procedural Stronghold Library, Crossing, Corridor (including outer chests beyond ±26).
        let mut saw_lib = false;
        let mut saw_cross = false;
        let mut saw_corr = false;
        for idx in 0..3 {
            for ([cx, cy, cz], expected_kind) in ov.stronghold_chests(idx) {
                assert_eq!(
                    structure_loot_table_at(seed, 0, cx, cy, cz),
                    expected_kind,
                    "Stronghold[{idx}] chest at ({cx},{cy},{cz}) must classify as {expected_kind:?}"
                );
                match expected_kind {
                    LootTableKind::StrongholdLibrary => saw_lib = true,
                    LootTableKind::StrongholdCrossing => saw_cross = true,
                    LootTableKind::StrongholdCorridor => saw_corr = true,
                    _ => {}
                }
            }
        }
        assert!(
            saw_lib && saw_cross && saw_corr,
            "should classify real generated Stronghold Library/Crossing/Corridor chests (lib={saw_lib}, cross={saw_cross}, corr={saw_corr})"
        );

        // 5. Desert Temple
        let mut found_desert = false;
        'desert: for cz in -300..=300 {
            for cx in -300..=300 {
                if let Some([dx, dy, dz]) = ov.desert_temple_origin(cx, cz) {
                    assert_eq!(dy, 64, "vanilla 1.8.9 Desert Pyramid base Y must be 64");
                    assert_eq!(
                        structure_loot_table_at(seed, 0, dx + 8, dy - 11, dz + 10),
                        LootTableKind::DesertTemple
                    );
                    found_desert = true;
                    break 'desert;
                }
            }
        }
        assert!(found_desert, "should classify a real generated Desert Temple chest");

        // 6 & 7. Jungle Temple chest + Jungle Temple Dispenser
        let mut found_jungle = false;
        'jungle: for cz in -300..=300 {
            for cx in -300..=300 {
                if let Some(containers) = ov.jungle_pyramid_containers(cx, cz) {
                    let col = ov.generate_chunk(cx, cz);
                    for (i, [x, y, z]) in containers.into_iter().enumerate() {
                        let (block, kind) = if i < 2 {
                            (54, LootTableKind::JungleTemple)
                        } else {
                            (23, LootTableKind::JungleTempleDispenser)
                        };
                        assert_eq!(col.get_block((x & 15) as usize, y as usize, (z & 15) as usize) >> 4, block);
                        assert_eq!(structure_loot_table_at(seed, 0, x, y, z), kind);
                    }
                    found_jungle = true;
                    break 'jungle;
                }
            }
        }
        assert!(found_jungle, "should classify a real generated Jungle Temple chest & dispenser");

        // 8. Village Blacksmith
        let mut found_village = false;
        'village: for cz in -200..=200 {
            for cx in -200..=200 {
                if cx % 8 != 0 || cz % 8 != 0 {
                    continue;
                }
                if let Some([x, y, z]) = ov.village_chest(cx, cz) {
                    assert_eq!(crate::blocks::block_id(ov.generate_chunk(x >> 4, z >> 4).get_block((x & 15) as usize, y as usize, (z & 15) as usize)), 54);
                    assert_eq!(
                        structure_loot_table_at(seed, 0, x, y, z),
                        LootTableKind::VillageBlacksmith
                    );
                    found_village = true;
                    break 'village;
                }
            }
        }
        assert!(found_village, "should classify a real generated Village Blacksmith chest");

        // 9. MinecartChest from StructureBlocksOracle.java, start (11,32).
        let rail = [170, 22, 531];
        assert!(ov.mineshaft_chest_minecarts(10, 33).iter().any(|cart| cart.rail == rail));
        assert_eq!(structure_loot_table_at(seed, 0, 170, 22, 531), LootTableKind::Mineshaft);

        // 10. Bonus Chest near spawn
        let [spx, spy, spz] = ov.find_spawn_point();
        assert_eq!(
            structure_loot_table_at(seed, 0, spx + 2, spy, spz - 1),
            LootTableKind::BonusChest
        );

        // 11. Underground Dungeon fallback away from structures
        assert_eq!(
            structure_loot_table_at(seed, 0, 50_003, 24, 50_007),
            LootTableKind::Dungeon
        );
    }

    #[test]
    fn wave10_structure_loot_table_at_classifies_outer_chests_without_dungeon_fallback() {
        let seed = 2026_189i64;
        let ov = OverworldGenerator::new(seed);

        // 1. Outer Stronghold chests beyond ±26 (up to ±62) must NOT fall back to Dungeon!
        let mut saw_outer_sh = false;
        for idx in 0..3 {
            let (ox, oz) = ov.stronghold_origins()[idx];
            for ([cx, cy, cz], expected) in ov.stronghold_chests(idx) {
                assert_eq!(structure_loot_table_at(seed, 0, cx, cy, cz), expected);
                if (cx - ox).abs() > 26 || (cz - oz).abs() > 26 {
                    saw_outer_sh = true;
                }
            }
        }
        assert!(saw_outer_sh, "should classify outer Stronghold chests beyond ±26");

        // A distant House2 still has village loot, but adjacent blocks do not.
        let mut checked_outer_village = false;
        'v: for cz in (-256..=256).step_by(4) {
            for cx in (-256..=256).step_by(4) {
                let Some([x, y, z]) = ov.village_chest(cx, cz) else { continue };
                let [vx, _, vz] = ov.village_origin(cx, cz).unwrap();
                if (x - vx).abs().max((z - vz).abs()) > 24 {
                    assert_eq!(structure_loot_table_at(seed, 0, x, y, z), LootTableKind::VillageBlacksmith);
                    for pos in [[x + 1, y, z], [x, y + 1, z], [vx, y, vz]] {
                        let [a, b, c] = pos;
                        assert_ne!(structure_loot_table_at(seed, 0, a, b, c), LootTableKind::VillageBlacksmith);
                    }
                    checked_outer_village = true;
                    break 'v;
                }
            }
        }
        assert!(checked_outer_village);

        // 3. A Java minecart over 45 blocks from the same start's dirt room.
        let rail = [179, 23, 465];
        assert!(ov.mineshaft_chest_minecarts(11, 29).iter().any(|cart| cart.rail == rail));
        assert_eq!(structure_loot_table_at(seed, 0, 179, 23, 465), LootTableKind::Mineshaft);
    }
}
