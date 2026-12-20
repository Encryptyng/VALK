//! Creative overrides, tab icons and achievement/stat entries.

use super::tooltip::{build_default_tooltip_lore_ex, format_pretty_id_name, resolve_item_rarity_code};
use super::{item_has_glint, slot_with_visual};
use valkyria_assets::{BlockAtlas, block_icons::BlockIconAtlas};
use valkyria_nbt::ItemStack;
use valkyria_ui::{
    SlotItem,
    book_and_tooltips::vanilla_item_display_name,
    containers_ui::{CREATIVE_CATALOG, CreativeInventoryState, CreativeTab},
};

/// Resolves ANY `(item_id, damage)` (including every entry in `CREATIVE_CATALOG` and every
/// `CreativeTab` icon) into a real textured [`SlotItem`] backed by 3D `BlockIconAtlas`,
/// `BlockAtlas`, or 2-layer `ItemAtlas`, complete with vanilla 1.8.9 rarity colors and tooltip lore.
#[allow(dead_code)]
pub fn resolve_catalog_slot_item(
    item_id: i16,
    damage: i16,
    block_atlas: &BlockAtlas,
    item_atlas: &BlockAtlas,
    block_icon_atlas: Option<&BlockIconAtlas>,
) -> SlotItem {
    resolve_catalog_slot_item_ex(item_id, damage, None, block_atlas, item_atlas, block_icon_atlas)
}

fn resolve_catalog_slot_item_ex(
    item_id: i16,
    damage: i16,
    enchantment: Option<(u16, i16)>,
    block_atlas: &BlockAtlas,
    item_atlas: &BlockAtlas,
    block_icon_atlas: Option<&BlockIconAtlas>,
) -> SlotItem {
    if item_id <= 0 {
        return SlotItem::default();
    }
    let nbt = enchantment.map(|(ench_id, level)| {
        let mut entry = valkyria_nbt::NbtCompound::new();
        entry.insert("id", valkyria_nbt::NbtTag::Short(ench_id as i16));
        entry.insert("lvl", valkyria_nbt::NbtTag::Short(level));
        let mut tag = valkyria_nbt::NbtCompound::new();
        let list_key = if item_id == 403 { "StoredEnchantments" } else { "ench" };
        tag.insert(list_key, valkyria_nbt::NbtTag::List(vec![valkyria_nbt::NbtTag::Compound(entry)]));
        tag
    });
    let synthetic = ItemStack { item_id, count: 1, damage, nbt };
    let is_enchanted = enchantment.is_some() || item_id == 403;
    let rarity = resolve_item_rarity_code(item_id, damage, is_enchanted);
    let raw_name = vanilla_item_display_name(item_id as u16, damage.max(0) as u16)
        .map(str::to_owned)
        .unwrap_or_else(|| format_pretty_id_name(item_id));
    let mut display_name = format!("{rarity}{raw_name}");
    if item_id == 358 {
        display_name.push_str(&format!("§r #{damage}"));
    }
    let lore = build_default_tooltip_lore_ex(&synthetic, false);
    let has_glint = item_has_glint(item_id, damage, enchantment.is_some());

    let mut slot = slot_with_visual(&synthetic, block_atlas, item_atlas, block_icon_atlas, has_glint, None);
    slot.display_name = display_name;
    slot.lore = lore;
    slot
}

/// Populates [`CreativeInventoryState::icon_overrides`] with real 3D `BlockIconAtlas` /
/// `BlockAtlas` / 2-layer `ItemAtlas` icons for every item in [`CREATIVE_CATALOG`] and
/// every [`CreativeTab`] button.
#[allow(dead_code)]
pub fn populate_creative_icon_overrides(
    state: &mut CreativeInventoryState,
    block_atlas: &BlockAtlas,
    item_atlas: &BlockAtlas,
    block_icon_atlas: Option<&BlockIconAtlas>,
) {
    state.icon_overrides.clear();
    for cat in CREATIVE_CATALOG {
        let si = resolve_catalog_slot_item_ex(
            cat.item_id as i16,
            cat.damage as i16,
            cat.enchantment,
            block_atlas,
            item_atlas,
            block_icon_atlas,
        );
        state.icon_overrides.insert((cat.item_id, cat.damage), si);
    }

    // Prefer the catalog's specific NBT when an icon is also used in a tab or statistic.
    let tabs = CreativeTab::ALL.into_iter().map(|tab| tab.icon_item_id_damage());
    let achievements = valkyria_ui::achievements_and_stats::VANILLA_189_ACHIEVEMENTS.iter().map(|a| a.icon);
    let stats = (1u16..=197).chain(256u16..=431).map(|id| (id, 0));
    for (id, damage) in tabs.chain(achievements).chain(stats) {
        state.icon_overrides.entry((id, damage)).or_insert_with(|| {
            resolve_catalog_slot_item(id as i16, damage as i16, block_atlas, item_atlas, block_icon_atlas)
        });
    }
}
