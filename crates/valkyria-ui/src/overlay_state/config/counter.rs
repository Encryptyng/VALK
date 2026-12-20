//! Catalog and initial selections for the custom item counter.
use std::collections::BTreeSet;

pub const COUNTER_LIMIT: usize = 8;
pub const BEDWARS_ITEMS: &[i16] = &[35, 265, 266, 264, 388];
pub const SKYWARS_ITEMS: &[i16] = &[368, 262, 322, 332, 344];

/// One entry per numeric ID. Variants (including all wool colors) share a total.
pub fn counter_catalog() -> &'static [(i16, &'static str)] {
    static CATALOG: std::sync::OnceLock<Vec<(i16, &'static str)>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut items = Vec::new();
        let mut seen = BTreeSet::new();
        let popular = BEDWARS_ITEMS
            .iter()
            .chain(SKYWARS_ITEMS)
            .chain(&[46, 1, 5, 24, 49, 161, 364, 30, 20, 4]);
        let catalog = crate::containers_ui::CREATIVE_CATALOG;
        for entry in popular
            .filter_map(|&id| catalog.iter().find(|c| c.item_id as i16 == id))
            .chain(catalog.iter())
        {
            let id = entry.item_id as i16;
            if seen.insert(id) {
                let name = match id {
                    35 => "Wool",
                    5 => "Wood Planks",
                    17 => "Wood",
                    95 => "Stained Glass",
                    159 => "Stained Clay",
                    171 => "Carpet",
                    373 => "Potions",
                    383 => "Spawn Eggs",
                    403 => "Enchanted Books",
                    _ => entry.name,
                };
                items.push((id, name));
            }
        }
        items
    })
}
