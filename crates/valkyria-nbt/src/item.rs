//! Minecraft 1.8.9 `ItemStack` wire codec and NBT metadata helpers.
//!
//! Wire format matches `net.minecraft.network.PacketBuffer`:
//! - `readItemStackFromBuffer` / `writeItemStackToBuffer`
//!   - Empty slot: `item_id = -1i16` (2 bytes big-endian)
//!   - Present slot (`item_id >= 0`):
//!     - `item_id: i16` (big-endian)
//!     - `count: u8`
//!     - `damage: i16` (big-endian; item damage or metadata subtype)
//!     - `nbt`: optional root `TAG_Compound` (`0x00` if absent, otherwise `0x0A 0x00 0x00 ... 0x00`)

use std::io::{Read, Write};

use crate::item_registry;
use crate::nbt::{NbtCompound, NbtError, NbtTag, read_optional_nbt, write_optional_nbt};

/// A Minecraft 1.8.9 enchantment entry extracted from `ench` or `StoredEnchantments`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Enchantment {
    /// Vanilla 1.8.9 enchantment ID (`Enchantment.effectId`).
    pub id: i16,
    /// Enchantment level (`lvl`, typically 1..=5, up to `i16::MAX` on custom servers).
    pub level: i16,
}

impl Enchantment {
    // Vanilla 1.8.9 enchantment IDs (`net.minecraft.enchantment.Enchantment`).
    pub const PROTECTION: i16 = 0;
    pub const FIRE_PROTECTION: i16 = 1;
    pub const FEATHER_FALLING: i16 = 2;
    pub const BLAST_PROTECTION: i16 = 3;
    pub const PROJECTILE_PROTECTION: i16 = 4;
    pub const RESPIRATION: i16 = 5;
    pub const AQUA_AFFINITY: i16 = 6;
    pub const THORNS: i16 = 7;
    pub const DEPTH_STRIDER: i16 = 8;

    pub const SHARPNESS: i16 = 16;
    pub const SMITE: i16 = 17;
    pub const BANE_OF_ARTHROPODS: i16 = 18;
    pub const KNOCKBACK: i16 = 19;
    pub const FIRE_ASPECT: i16 = 20;
    pub const LOOTING: i16 = 21;

    pub const EFFICIENCY: i16 = 32;
    pub const SILK_TOUCH: i16 = 33;
    pub const UNBREAKING: i16 = 34;
    pub const FORTUNE: i16 = 35;

    pub const POWER: i16 = 48;
    pub const PUNCH: i16 = 49;
    pub const FLAME: i16 = 50;
    pub const INFINITY: i16 = 51;

    pub const LUCK_OF_THE_SEA: i16 = 61;
    pub const LURE: i16 = 62;

    /// Construct a new [`Enchantment`] entry.
    pub const fn new(id: i16, level: i16) -> Self {
        Self { id, level }
    }

    /// Return the canonical 1.8.9 resource name for this enchantment ID (or `"unknown"`).
    pub fn name(&self) -> &'static str {
        enchantment_name(self.id)
    }
}

/// Map a vanilla 1.8.9 enchantment ID (`Enchantment.effectId`) to its canonical name.
pub fn enchantment_name(id: i16) -> &'static str {
    match id {
        0 => "protection",
        1 => "fire_protection",
        2 => "feather_falling",
        3 => "blast_protection",
        4 => "projectile_protection",
        5 => "respiration",
        6 => "aqua_affinity",
        7 => "thorns",
        8 => "depth_strider",
        16 => "sharpness",
        17 => "smite",
        18 => "bane_of_arthropods",
        19 => "knockback",
        20 => "fire_aspect",
        21 => "looting",
        32 => "efficiency",
        33 => "silk_touch",
        34 => "unbreaking",
        35 => "fortune",
        48 => "power",
        49 => "punch",
        50 => "flame",
        51 => "infinity",
        61 => "luck_of_the_sea",
        62 => "lure",
        _ => "unknown",
    }
}

/// A Minecraft 1.8.9 item stack (`net.minecraft.item.ItemStack`).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemStack {
    /// Numeric item/block ID (`>= 0` for valid items).
    pub item_id: i16,
    /// Stack count (`stackSize`).
    pub count: u8,
    /// Item damage / metadata value (`itemDamage`).
    pub damage: i16,
    /// Optional root NBT compound (`stackTagCompound`).
    pub nbt: Option<NbtCompound>,
}

impl ItemStack {
    /// Create a new `ItemStack` with no NBT tag.
    pub const fn new(item_id: i16, count: u8, damage: i16) -> Self {
        Self {
            item_id,
            count,
            damage,
            nbt: None,
        }
    }

    /// Create a new `ItemStack` with an attached root NBT compound.
    pub const fn with_nbt(item_id: i16, count: u8, damage: i16, nbt: NbtCompound) -> Self {
        Self {
            item_id,
            count,
            damage,
            nbt: Some(nbt),
        }
    }

    /// Read an `ItemStack` from the 1.8.9 protocol wire format (`PacketBuffer.readItemStackFromBuffer`).
    pub fn read_from<R: Read>(reader: &mut R) -> Result<Option<Self>, NbtError> {
        read_item_stack(reader)
    }

    /// Write an optional `ItemStack` to the 1.8.9 protocol wire format (`PacketBuffer.writeItemStackToBuffer`).
    pub fn write_to<W: Write>(stack: Option<&Self>, writer: &mut W) -> Result<(), NbtError> {
        write_item_stack(writer, stack)
    }

    /// Return `true` if this stack is effectively empty (`item_id < 0` or `count == 0`).
    pub const fn is_empty(&self) -> bool {
        self.item_id < 0 || self.count == 0
    }

    /// Return the vanilla 1.8.9 registry name for `self.item_id`.
    pub fn item_name(&self) -> &'static str {
        item_registry::item_name(self.item_id)
    }

    /// Return the vanilla 1.8.9 maximum stack size for `self.item_id`.
    pub fn max_stack_size(&self) -> u8 {
        item_registry::max_stack_size(self.item_id)
    }

    /// Extract all enchantments from both `ench` (applied enchantments) and
    /// `StoredEnchantments` (enchanted books).
    pub fn enchantments(&self) -> Vec<Enchantment> {
        let Some(nbt) = self.nbt.as_ref() else {
            return Vec::new();
        };
        let mut out = extract_enchantment_list(nbt, "ench");
        out.extend(extract_enchantment_list(nbt, "StoredEnchantments"));
        out
    }

    /// Extract enchantments strictly from the `ench` NBT list.
    pub fn applied_enchantments(&self) -> Vec<Enchantment> {
        self.nbt
            .as_ref()
            .map(|nbt| extract_enchantment_list(nbt, "ench"))
            .unwrap_or_default()
    }

    /// Extract enchantments strictly from the `StoredEnchantments` NBT list (used by enchanted books).
    pub fn stored_enchantments(&self) -> Vec<Enchantment> {
        self.nbt
            .as_ref()
            .map(|nbt| extract_enchantment_list(nbt, "StoredEnchantments"))
            .unwrap_or_default()
    }

    /// Return the highest level of enchantment `id` present on this stack, if any.
    pub fn enchantment_level(&self, id: i16) -> Option<i16> {
        self.enchantments()
            .into_iter()
            .filter(|e| e.id == id)
            .map(|e| e.level)
            .max()
    }

    /// Return `true` if this stack has any enchantment in `ench` or `StoredEnchantments`.
    pub fn is_enchanted(&self) -> bool {
        !self.enchantments().is_empty()
    }

    /// Extract custom display name from `display.Name`, if present.
    pub fn display_name(&self) -> Option<&str> {
        self.nbt
            .as_ref()?
            .get_compound("display")?
            .get_string("Name")
    }

    /// Extract lore lines from `display.Lore`, returning an empty `Vec` if absent.
    pub fn lore(&self) -> Vec<&str> {
        let Some(list) = self
            .nbt
            .as_ref()
            .and_then(|nbt| nbt.get_compound("display"))
            .and_then(|display| display.get_list("Lore"))
        else {
            return Vec::new();
        };

        list.iter()
            .filter_map(|tag| match tag {
                NbtTag::String(line) => Some(line.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Return `true` if the NBT `Unbreakable` flag is set and non-zero.
    pub fn is_unbreakable(&self) -> bool {
        self.nbt
            .as_ref()
            .and_then(|nbt| nbt.get("Unbreakable"))
            .and_then(NbtTag::as_i32_lossy)
            .is_some_and(|v| v != 0)
    }

    /// Return the `HideFlags` bitmask (default `0`).
    pub fn hide_flags(&self) -> i32 {
        self.nbt
            .as_ref()
            .and_then(|nbt| nbt.get("HideFlags"))
            .and_then(NbtTag::as_i32_lossy)
            .unwrap_or(0)
    }

    /// Return `true` if this item has tool/armor/weapon durability and is NOT `Unbreakable`
    /// (`ItemStack.isItemStackDamageable`, `ItemStack.java:164-170`).
    pub fn is_damageable(&self) -> bool {
        let has_max_damage = item_registry::is_sword(self.item_id)
            || item_registry::is_bow(self.item_id)
            || item_registry::is_tool(self.item_id)
            || item_registry::is_armor(self.item_id)
            || self.item_id == 398; // carrot_on_a_stick
        has_max_damage && !self.is_unbreakable()
    }

    /// Return `true` if this stack's `CanDestroy` NBT string list includes `block_id`
    /// (`ItemStack.canDestroy(Block)` in vanilla 1.8.9, supporting both `"stone"` and `"minecraft:stone"`).
    pub fn can_destroy_block(&self, block_id: u16) -> bool {
        self.block_id_in_nbt_string_list("CanDestroy", block_id)
    }

    /// Return `true` if this stack's `CanPlaceOn` NBT string list includes `block_id`
    /// (`ItemStack.canPlaceOn(Block)` in vanilla 1.8.9, supporting both `"stone"` and `"minecraft:stone"`).
    pub fn can_place_on_block(&self, block_id: u16) -> bool {
        self.block_id_in_nbt_string_list("CanPlaceOn", block_id)
    }

    fn block_id_in_nbt_string_list(&self, key: &str, block_id: u16) -> bool {
        let target_name = item_registry::item_name(block_id as i16);
        if target_name == "unknown" {
            return false;
        }
        let Some(list) = self.nbt.as_ref().and_then(|nbt| nbt.get_list(key)) else {
            return false;
        };
        list.iter().any(|tag| match tag {
            NbtTag::String(raw) => {
                let stripped = raw.strip_prefix("minecraft:").unwrap_or(raw.as_str());
                stripped == target_name
            }
            _ => false,
        })
    }
}

/// Read an optional 1.8.9 `ItemStack` from a protocol stream (`PacketBuffer.readItemStackFromBuffer`).
///
/// Reads `item_id: i16` (BE). If `item_id < 0`, returns `Ok(None)`.
/// Otherwise reads `count: u8`, `damage: i16` (BE), and optional root NBT (`0x00` = `None`).
pub fn read_item_stack<R: Read>(reader: &mut R) -> Result<Option<ItemStack>, NbtError> {
    let mut id_buf = [0u8; 2];
    reader.read_exact(&mut id_buf)?;
    let item_id = i16::from_be_bytes(id_buf);
    if item_id < 0 {
        return Ok(None);
    }

    let mut count_buf = [0u8; 1];
    reader.read_exact(&mut count_buf)?;
    let count = count_buf[0];

    let mut dmg_buf = [0u8; 2];
    reader.read_exact(&mut dmg_buf)?;
    let damage = i16::from_be_bytes(dmg_buf);

    let nbt = read_optional_nbt(reader)?;
    Ok(Some(ItemStack {
        item_id,
        count,
        damage,
        nbt,
    }))
}

/// Write an optional 1.8.9 `ItemStack` to a protocol stream (`PacketBuffer.writeItemStackToBuffer`).
///
/// Writes `-1i16` (`0xFF 0xFF`) for `None` (or if `stack.item_id < 0`).
/// Otherwise writes `item_id: i16` (BE), `count: u8`, `damage: i16` (BE), and optional root NBT.
pub fn write_item_stack<W: Write>(
    writer: &mut W,
    stack: Option<&ItemStack>,
) -> Result<(), NbtError> {
    match stack {
        None => {
            writer.write_all(&(-1i16).to_be_bytes())?;
            Ok(())
        }
        Some(s) if s.item_id < 0 => {
            writer.write_all(&(-1i16).to_be_bytes())?;
            Ok(())
        }
        Some(s) => {
            writer.write_all(&s.item_id.to_be_bytes())?;
            writer.write_all(&[s.count])?;
            writer.write_all(&s.damage.to_be_bytes())?;
            write_optional_nbt(writer, s.nbt.as_ref())
        }
    }
}

fn extract_enchantment_list(nbt: &NbtCompound, key: &str) -> Vec<Enchantment> {
    let Some(list) = nbt.get_list(key) else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(list.len());
    for tag in list {
        if let NbtTag::Compound(entry) = tag {
            let id = entry
                .get("id")
                .and_then(NbtTag::as_i16_lossy)
                .unwrap_or(0);
            let level = entry
                .get("lvl")
                .and_then(NbtTag::as_i16_lossy)
                .unwrap_or(0);
            out.push(Enchantment { id, level });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn roundtrip_empty_item_stack() {
        let mut wire = Vec::new();
        write_item_stack(&mut wire, None).expect("write empty slot");
        assert_eq!(wire, vec![0xFF, 0xFF]);

        let decoded = read_item_stack(&mut Cursor::new(&wire)).expect("read empty slot");
        assert_eq!(decoded, None);
    }

    #[test]
    fn roundtrip_plain_item_stack_without_nbt() {
        let stack = ItemStack::new(260, 16, 0); // 16 apples
        let mut wire = Vec::new();
        write_item_stack(&mut wire, Some(&stack)).expect("write plain item");

        // item_id=260 (0x01, 0x04), count=16 (0x10), damage=0 (0x00, 0x00), null NBT (0x00)
        assert_eq!(wire, vec![0x01, 0x04, 0x10, 0x00, 0x00, 0x00]);

        let decoded = read_item_stack(&mut Cursor::new(&wire))
            .expect("read plain item")
            .expect("slot present");
        assert_eq!(decoded, stack);
        assert_eq!(decoded.item_name(), "apple");
        assert_eq!(decoded.display_name(), None);
        assert!(decoded.lore().is_empty());
        assert!(decoded.enchantments().is_empty());
    }

    #[test]
    fn roundtrip_enchanted_diamond_sword_with_display_and_lore() {
        let mut sharp = NbtCompound::new();
        sharp.set_short("id", Enchantment::SHARPNESS);
        sharp.set_short("lvl", 5);

        let mut fire = NbtCompound::new();
        fire.set_short("id", Enchantment::FIRE_ASPECT);
        fire.set_short("lvl", 2);

        let mut display = NbtCompound::new();
        display.set_string("Name", "§bExcalibur");
        display.set_list(
            "Lore",
            vec![
                NbtTag::String("§7Forged in 1.8.9".to_owned()),
                NbtTag::String("§6Legendary Blade".to_owned()),
            ],
        );

        let mut nbt = NbtCompound::new();
        nbt.set_list("ench", vec![NbtTag::Compound(sharp), NbtTag::Compound(fire)]);
        nbt.set_compound("display", display);
        nbt.set_bool("Unbreakable", true);
        nbt.set_int("HideFlags", 4);

        let sword = ItemStack::with_nbt(276, 1, 12, nbt);
        let mut wire = Vec::new();
        write_item_stack(&mut wire, Some(&sword)).expect("write enchanted sword");

        let mut cursor = Cursor::new(&wire);
        let decoded = read_item_stack(&mut cursor)
            .expect("read enchanted sword")
            .expect("sword present");
        assert_eq!(cursor.position() as usize, wire.len());
        assert_eq!(decoded, sword);

        assert_eq!(decoded.item_name(), "diamond_sword");
        assert_eq!(decoded.max_stack_size(), 1);
        assert_eq!(decoded.display_name(), Some("§bExcalibur"));
        assert_eq!(
            decoded.lore(),
            vec!["§7Forged in 1.8.9", "§6Legendary Blade"]
        );
        assert!(decoded.is_unbreakable());
        assert_eq!(decoded.hide_flags(), 4);
        assert!(decoded.is_enchanted());
        assert_eq!(
            decoded.enchantments(),
            vec![
                Enchantment::new(Enchantment::SHARPNESS, 5),
                Enchantment::new(Enchantment::FIRE_ASPECT, 2),
            ]
        );
        assert_eq!(decoded.enchantment_level(Enchantment::SHARPNESS), Some(5));
        assert_eq!(decoded.enchantment_level(Enchantment::KNOCKBACK), None);
        assert_eq!(decoded.enchantments()[0].name(), "sharpness");
    }

    #[test]
    fn enchanted_book_stored_enchantments() {
        let mut prot = NbtCompound::new();
        prot.set_short("id", Enchantment::PROTECTION);
        prot.set_short("lvl", 4);

        let mut unb = NbtCompound::new();
        unb.set_int("id", Enchantment::UNBREAKING as i32); // test numeric coercion like vanilla NBTPrimitive
        unb.set_byte("lvl", 3);

        let mut nbt = NbtCompound::new();
        nbt.set_list(
            "StoredEnchantments",
            vec![NbtTag::Compound(prot), NbtTag::Compound(unb)],
        );

        let book = ItemStack::with_nbt(403, 1, 0, nbt);
        let mut wire = Vec::new();
        write_item_stack(&mut wire, Some(&book)).expect("write enchanted book");
        let decoded = read_item_stack(&mut Cursor::new(&wire))
            .expect("read enchanted book")
            .expect("book present");

        assert_eq!(decoded.item_name(), "enchanted_book");
        assert!(decoded.applied_enchantments().is_empty());
        assert_eq!(
            decoded.stored_enchantments(),
            vec![
                Enchantment::new(Enchantment::PROTECTION, 4),
                Enchantment::new(Enchantment::UNBREAKING, 3),
            ]
        );
        assert_eq!(decoded.enchantments(), decoded.stored_enchantments());
    }

    #[test]
    fn pass1_is_damageable_and_can_destroy_block_nbt() {
        // Diamond pickaxe (278) is damageable, stone (1) is not
        assert!(ItemStack::new(278, 1, 0).is_damageable());
        assert!(!ItemStack::new(1, 1, 0).is_damageable());

        // Unbreakable diamond pickaxe is NOT damageable in vanilla `ItemStack.isItemStackDamageable`
        let mut unb_tag = NbtCompound::new();
        unb_tag.set_byte("Unbreakable", 1);
        assert!(!ItemStack::with_nbt(278, 1, 0, unb_tag).is_damageable());

        // Adventure CanDestroy supports both "minecraft:stone" and bare "cobblestone"
        let mut cd_tag = NbtCompound::new();
        cd_tag.set_list(
            "CanDestroy",
            vec![
                NbtTag::String("minecraft:stone".into()),
                NbtTag::String("cobblestone".into()),
            ],
        );
        let pick = ItemStack::with_nbt(278, 1, 0, cd_tag);
        assert!(pick.can_destroy_block(1)); // stone
        assert!(pick.can_destroy_block(4)); // cobblestone
        assert!(!pick.can_destroy_block(3)); // dirt
        assert!(!ItemStack::new(278, 1, 0).can_destroy_block(1));
    }

    #[test]
    fn pass3_can_place_on_block_nbt() {
        let mut cpo_tag = NbtCompound::new();
        cpo_tag.set_list(
            "CanPlaceOn",
            vec![
                NbtTag::String("minecraft:grass".into()),
                NbtTag::String("obsidian".into()),
            ],
        );
        let stone = ItemStack::with_nbt(1, 16, 0, cpo_tag);
        assert!(stone.can_place_on_block(2)); // grass
        assert!(stone.can_place_on_block(49)); // obsidian
        assert!(!stone.can_place_on_block(1)); // stone
        assert!(!ItemStack::new(1, 16, 0).can_place_on_block(2));
    }
}
