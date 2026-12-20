//! Creative Mode Inventory (`GuiContainerCreative`)

use super::{
    CREATIVE_GRID_COLS, CREATIVE_GRID_ROWS, CREATIVE_HEIGHT, CREATIVE_SCROLL_THUMB_H, CREATIVE_SCROLL_THUMB_W,
    CREATIVE_SEARCH_MAX_LEN, CREATIVE_TAB_WIDTH, CREATIVE_VISIBLE_SLOTS, CREATIVE_WIDTH, UV_CREATIVE_BG,
    UV_CREATIVE_SCROLL_DISABLED, UV_CREATIVE_SCROLL_ENABLED, WHITE,
};
use crate::book_and_tooltips::{format_enchantment_line, item_has_glint};
use crate::components::{point_in_rect, push_scaled_rect, push_scaled_textured_rect};
use crate::components::background::push_screen_backdrop;
use crate::components::items::{draw_cursor_and_tooltip, draw_items_in_slots};
use crate::components::slots::{is_point_in_slot, item_tooltip_lines};
use crate::components::text::draw_text_input_overlay;
use crate::i18n_bridge::tr;
use crate::screens::{
    ActiveEffectCard, CONTAINER_LABEL_COLOR, ItemIconAtlas, SLOT_HOVER_COLOR, ScreenDrawBatches, ScreenTexture,
    SlotItem, draw_single_item_with_glint, mouse_to_gui, push_inventory_potion_cards, push_item_glint_textured,
    push_screen_text, push_vanilla_tooltip,
};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};
use std::collections::HashMap;
#[cfg(test)]
use super::{calc_gui_scale, CREATIVE_TAB_HEIGHT};

/// All 12 vanilla Minecraft 1.8.9 Creative Mode tabs (`CreativeTabs.java`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CreativeTab {
    BuildingBlocks,
    Decorations,
    Redstone,
    Transportation,
    Misc,
    Search,
    Food,
    Tools,
    Combat,
    Brewing,
    Materials,
    SurvivalInventory,
}

impl CreativeTab {
    /// All 12 vanilla tabs in canonical 1.8.9 index order (`0..12`).
    pub const ALL: [CreativeTab; 12] = [
        Self::BuildingBlocks,
        Self::Decorations,
        Self::Redstone,
        Self::Transportation,
        Self::Misc,
        Self::Search,
        Self::Food,
        Self::Tools,
        Self::Combat,
        Self::Brewing,
        Self::Materials,
        Self::SurvivalInventory,
    ];

    /// Zero-based vanilla tab index (`0..=11`).
    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Self::BuildingBlocks => 0,
            Self::Decorations => 1,
            Self::Redstone => 2,
            Self::Transportation => 3,
            Self::Misc => 4,
            Self::Search => 5,
            Self::Food => 6,
            Self::Tools => 7,
            Self::Combat => 8,
            Self::Brewing => 9,
            Self::Materials => 10,
            Self::SurvivalInventory => 11,
        }
    }

    /// Returns `true` for the top 6 tabs (`0..=5`) and `false` for the bottom 6 tabs (`6..=11`).
    #[inline]
    pub const fn is_top_row(self) -> bool {
        self.index() < 6
    }

    /// Column index (`0..=5`, where `5` is right-aligned: `Search` on top, `SurvivalInventory` on bottom).
    #[inline]
    pub const fn column(self) -> i32 {
        (self.index() % 6) as i32
    }

    /// Vanilla 1.8.9 display title for this tab.
    #[inline]
    pub const fn title(self) -> &'static str {
        match self {
            Self::BuildingBlocks => "Building Blocks",
            Self::Decorations => "Decoration Blocks",
            Self::Redstone => "Redstone",
            Self::Transportation => "Transportation",
            Self::Misc => "Miscellaneous",
            Self::Search => "Search Items",
            Self::Food => "Foodstuffs",
            Self::Tools => "Tools",
            Self::Combat => "Combat",
            Self::Brewing => "Brewing",
            Self::Materials => "Materials",
            Self::SurvivalInventory => "Survival Inventory",
        }
    }

    /// Vanilla 1.8.9 `.lang` translation key (`itemGroup.*`).
    #[inline]
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::BuildingBlocks => "itemGroup.buildingBlocks",
            Self::Decorations => "itemGroup.decorations",
            Self::Redstone => "itemGroup.redstone",
            Self::Transportation => "itemGroup.transportation",
            Self::Misc => "itemGroup.misc",
            Self::Search => "itemGroup.search",
            Self::Food => "itemGroup.food",
            Self::Tools => "itemGroup.tools",
            Self::Combat => "itemGroup.combat",
            Self::Brewing => "itemGroup.brewing",
            Self::Materials => "itemGroup.materials",
            Self::SurvivalInventory => "itemGroup.inventory",
        }
    }

    /// Localized display title for this tab via [`crate::i18n_bridge::tr`].
    #[inline]
    pub fn localized_title(self) -> std::borrow::Cow<'static, str> {
        tr(self.i18n_key(), self.title())
    }

    /// Exact vanilla 1.8.9 `(item_id, damage)` shown inside each Creative tab button (`CreativeTabs.java`).
    #[inline]
    pub const fn icon_item_id_damage(self) -> (u16, u16) {
        match self {
            Self::BuildingBlocks => (45, 0),    // Bricks (Blocks.brick_block)
            Self::Decorations => (175, 5),      // Peony (Blocks.double_plant, PAEONIA=5)
            Self::Redstone => (331, 0),         // Redstone Dust (Items.redstone)
            Self::Transportation => (27, 0),    // Powered Rail (Blocks.golden_rail)
            Self::Misc => (327, 0),             // Lava Bucket (Items.lava_bucket)
            Self::Search => (345, 0),           // Compass (Items.compass)
            Self::Food => (260, 0),             // Apple (Items.apple)
            Self::Tools => (258, 0),            // Iron Axe (Items.iron_axe)
            Self::Combat => (283, 0),           // Golden Sword (Items.golden_sword)
            Self::Brewing => (373, 0),          // Potion (Items.potionitem)
            Self::Materials => (280, 0),        // Stick (Items.stick)
            Self::SurvivalInventory => (54, 0), // Chest (Blocks.chest)
        }
    }
}

/// Curated Minecraft 1.8.9 item entry inside the Creative Mode catalog.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreativeCatalogItem {
    /// Vanilla 1.8.9 numeric item/block ID.
    pub item_id: u16,
    /// Vanilla 1.8.9 damage / metadata / potion / spawn-egg value.
    pub damage: u16,
    /// Vanilla 1.8.9 display name.
    pub name: &'static str,
    /// Owning Creative tab.
    pub tab: CreativeTab,
    /// Representative swatch color for untextured rendering.
    pub color: [f32; 4],
    /// `true` for placeable blocks, `false` for items.
    pub is_block: bool,
    /// Optional `(enchantment_id, level)` for Creative Enchanted Book (`403`) entries.
    pub enchantment: Option<(u16, i16)>,
}

impl CreativeCatalogItem {
    /// Converts this catalog item into a [`SlotItem`] with stack size `count`.
    ///
    /// Leaves `uv = None` with `WHITE` tint until [`CreativeInventoryState::resolve_catalog_item`]
    /// binds its real atlas UV from `icon_overrides` (never draws a fake solid-color square).
    pub fn to_slot_item(&self, count: u8) -> SlotItem {
        let mut item = SlotItem {
            item_id: self.item_id,
            count,
            uv: None,
            atlas: if self.is_block {
                ItemIconAtlas::Blocks
            } else {
                ItemIconAtlas::Items
            },
            color: WHITE,
            overlay_uv: None,
            overlay_color: WHITE,
            display_name: self.name.to_string(),
            lore: Vec::new(),
            durability_frac: None,
            has_glint: item_has_glint(
                self.item_id as i16,
                self.damage as i16,
                self.enchantment.is_some(),
            ),
            drag_highlight: false,
            count_override: None,
        };
        if let Some((ench_id, level)) = self.enchantment
            && let Some(line) = format_enchantment_line(ench_id, level)
        {
            item.lore.push(line);
        }
        item
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

const fn blk(
    item_id: u16,
    damage: u16,
    name: &'static str,
    tab: CreativeTab,
    color: [f32; 4],
) -> CreativeCatalogItem {
    CreativeCatalogItem {
        item_id,
        damage,
        name,
        tab,
        color,
        is_block: true,
        enchantment: None,
    }
}

const fn itm(
    item_id: u16,
    damage: u16,
    name: &'static str,
    tab: CreativeTab,
    color: [f32; 4],
) -> CreativeCatalogItem {
    CreativeCatalogItem {
        item_id,
        damage,
        name,
        tab,
        color,
        is_block: false,
        enchantment: None,
    }
}

const fn ench_book(ench_id: u16, level: i16, tab: CreativeTab) -> CreativeCatalogItem {
    CreativeCatalogItem {
        item_id: 403,
        damage: 0,
        name: "Enchanted Book",
        tab,
        color: rgb(168, 114, 224),
        is_block: false,
        enchantment: Some((ench_id, level)),
    }
}

/// Complete vanilla Minecraft 1.8.9 Creative Mode item catalog across all 10 item tabs.
pub const CREATIVE_CATALOG: &[CreativeCatalogItem] = &[
    // --- Building Blocks ---
    blk(1, 0, "Stone", CreativeTab::BuildingBlocks, rgb(125, 125, 125)),
    blk(1, 1, "Granite", CreativeTab::BuildingBlocks, rgb(154, 107, 89)),
    blk(1, 2, "Polished Granite", CreativeTab::BuildingBlocks, rgb(162, 113, 94)),
    blk(1, 3, "Diorite", CreativeTab::BuildingBlocks, rgb(192, 192, 194)),
    blk(1, 4, "Polished Diorite", CreativeTab::BuildingBlocks, rgb(206, 206, 208)),
    blk(1, 5, "Andesite", CreativeTab::BuildingBlocks, rgb(134, 136, 136)),
    blk(1, 6, "Polished Andesite", CreativeTab::BuildingBlocks, rgb(146, 148, 148)),
    blk(2, 0, "Grass Block", CreativeTab::BuildingBlocks, rgb(104, 168, 68)),
    blk(3, 0, "Dirt", CreativeTab::BuildingBlocks, rgb(134, 96, 67)),
    blk(3, 1, "Coarse Dirt", CreativeTab::BuildingBlocks, rgb(119, 85, 59)),
    blk(3, 2, "Podzol", CreativeTab::BuildingBlocks, rgb(122, 87, 57)),
    blk(4, 0, "Cobblestone", CreativeTab::BuildingBlocks, rgb(122, 122, 122)),
    blk(5, 0, "Oak Wood Planks", CreativeTab::BuildingBlocks, rgb(162, 130, 78)),
    blk(5, 1, "Spruce Wood Planks", CreativeTab::BuildingBlocks, rgb(114, 84, 48)),
    blk(5, 2, "Birch Wood Planks", CreativeTab::BuildingBlocks, rgb(196, 179, 123)),
    blk(5, 3, "Jungle Wood Planks", CreativeTab::BuildingBlocks, rgb(160, 115, 80)),
    blk(5, 4, "Acacia Wood Planks", CreativeTab::BuildingBlocks, rgb(169, 91, 51)),
    blk(5, 5, "Dark Oak Wood Planks", CreativeTab::BuildingBlocks, rgb(66, 43, 20)),
    blk(7, 0, "Bedrock", CreativeTab::BuildingBlocks, rgb(84, 84, 84)),
    blk(12, 0, "Sand", CreativeTab::BuildingBlocks, rgb(219, 211, 160)),
    blk(12, 1, "Red Sand", CreativeTab::BuildingBlocks, rgb(169, 88, 33)),
    blk(13, 0, "Gravel", CreativeTab::BuildingBlocks, rgb(130, 127, 126)),
    blk(14, 0, "Gold Ore", CreativeTab::BuildingBlocks, rgb(143, 140, 125)),
    blk(15, 0, "Iron Ore", CreativeTab::BuildingBlocks, rgb(136, 130, 127)),
    blk(16, 0, "Coal Ore", CreativeTab::BuildingBlocks, rgb(115, 115, 115)),
    blk(17, 0, "Oak Wood", CreativeTab::BuildingBlocks, rgb(109, 85, 50)),
    blk(17, 1, "Spruce Wood", CreativeTab::BuildingBlocks, rgb(58, 37, 16)),
    blk(17, 2, "Birch Wood", CreativeTab::BuildingBlocks, rgb(216, 215, 210)),
    blk(17, 3, "Jungle Wood", CreativeTab::BuildingBlocks, rgb(85, 67, 25)),
    blk(162, 0, "Acacia Wood", CreativeTab::BuildingBlocks, rgb(103, 97, 87)),
    blk(162, 1, "Dark Oak Wood", CreativeTab::BuildingBlocks, rgb(60, 46, 26)),
    blk(19, 0, "Sponge", CreativeTab::BuildingBlocks, rgb(195, 192, 74)),
    blk(19, 1, "Wet Sponge", CreativeTab::BuildingBlocks, rgb(171, 181, 70)),
    blk(20, 0, "Glass", CreativeTab::BuildingBlocks, rgb(192, 224, 232)),
    blk(21, 0, "Lapis Lazuli Ore", CreativeTab::BuildingBlocks, rgb(102, 112, 134)),
    blk(22, 0, "Lapis Lazuli Block", CreativeTab::BuildingBlocks, rgb(30, 67, 140)),
    blk(24, 0, "Sandstone", CreativeTab::BuildingBlocks, rgb(218, 210, 158)),
    blk(24, 1, "Chiseled Sandstone", CreativeTab::BuildingBlocks, rgb(215, 206, 154)),
    blk(24, 2, "Smooth Sandstone", CreativeTab::BuildingBlocks, rgb(222, 214, 162)),
    // All 16 Wool colors (35:0..=15)
    blk(35, 0, "White Wool", CreativeTab::BuildingBlocks, rgb(233, 236, 236)),
    blk(35, 1, "Orange Wool", CreativeTab::BuildingBlocks, rgb(240, 118, 19)),
    blk(35, 2, "Magenta Wool", CreativeTab::BuildingBlocks, rgb(189, 68, 179)),
    blk(35, 3, "Light Blue Wool", CreativeTab::BuildingBlocks, rgb(58, 175, 217)),
    blk(35, 4, "Yellow Wool", CreativeTab::BuildingBlocks, rgb(248, 198, 39)),
    blk(35, 5, "Lime Wool", CreativeTab::BuildingBlocks, rgb(112, 185, 25)),
    blk(35, 6, "Pink Wool", CreativeTab::BuildingBlocks, rgb(237, 141, 172)),
    blk(35, 7, "Gray Wool", CreativeTab::BuildingBlocks, rgb(62, 68, 71)),
    blk(35, 8, "Light Gray Wool", CreativeTab::BuildingBlocks, rgb(142, 142, 134)),
    blk(35, 9, "Cyan Wool", CreativeTab::BuildingBlocks, rgb(21, 137, 145)),
    blk(35, 10, "Purple Wool", CreativeTab::BuildingBlocks, rgb(121, 42, 172)),
    blk(35, 11, "Blue Wool", CreativeTab::BuildingBlocks, rgb(53, 57, 157)),
    blk(35, 12, "Brown Wool", CreativeTab::BuildingBlocks, rgb(114, 71, 40)),
    blk(35, 13, "Green Wool", CreativeTab::BuildingBlocks, rgb(84, 109, 27)),
    blk(35, 14, "Red Wool", CreativeTab::BuildingBlocks, rgb(161, 39, 34)),
    blk(35, 15, "Black Wool", CreativeTab::BuildingBlocks, rgb(21, 21, 26)),
    blk(41, 0, "Block of Gold", CreativeTab::BuildingBlocks, rgb(249, 236, 78)),
    blk(42, 0, "Block of Iron", CreativeTab::BuildingBlocks, rgb(220, 220, 220)),
    // Stone slabs (44:0,1,3,4,5,6,7)
    blk(44, 0, "Stone Slab", CreativeTab::BuildingBlocks, rgb(156, 156, 156)),
    blk(44, 1, "Sandstone Slab", CreativeTab::BuildingBlocks, rgb(218, 210, 158)),
    blk(44, 3, "Cobblestone Slab", CreativeTab::BuildingBlocks, rgb(122, 122, 122)),
    blk(44, 4, "Bricks Slab", CreativeTab::BuildingBlocks, rgb(150, 97, 83)),
    blk(44, 5, "Stone Bricks Slab", CreativeTab::BuildingBlocks, rgb(122, 121, 122)),
    blk(44, 6, "Nether Brick Slab", CreativeTab::BuildingBlocks, rgb(44, 22, 26)),
    blk(44, 7, "Quartz Slab", CreativeTab::BuildingBlocks, rgb(235, 229, 222)),
    blk(45, 0, "Bricks", CreativeTab::BuildingBlocks, rgb(150, 97, 83)),
    blk(47, 0, "Bookshelf", CreativeTab::BuildingBlocks, rgb(138, 108, 66)),
    blk(48, 0, "Moss Stone", CreativeTab::BuildingBlocks, rgb(104, 121, 104)),
    blk(49, 0, "Obsidian", CreativeTab::BuildingBlocks, rgb(20, 18, 29)),
    blk(53, 0, "Oak Wood Stairs", CreativeTab::BuildingBlocks, rgb(162, 130, 78)),
    blk(56, 0, "Diamond Ore", CreativeTab::BuildingBlocks, rgb(129, 140, 143)),
    blk(57, 0, "Block of Diamond", CreativeTab::BuildingBlocks, rgb(98, 237, 228)),
    blk(67, 0, "Cobblestone Stairs", CreativeTab::BuildingBlocks, rgb(122, 122, 122)),
    blk(73, 0, "Redstone Ore", CreativeTab::BuildingBlocks, rgb(140, 110, 110)),
    blk(79, 0, "Ice", CreativeTab::BuildingBlocks, rgb(145, 183, 253)),
    blk(80, 0, "Snow", CreativeTab::BuildingBlocks, rgb(240, 251, 251)),
    blk(82, 0, "Clay", CreativeTab::BuildingBlocks, rgb(160, 166, 179)),
    blk(86, 0, "Pumpkin", CreativeTab::BuildingBlocks, rgb(198, 118, 24)),
    blk(87, 0, "Netherrack", CreativeTab::BuildingBlocks, rgb(111, 54, 52)),
    blk(88, 0, "Soul Sand", CreativeTab::BuildingBlocks, rgb(81, 62, 50)),
    blk(89, 0, "Glowstone", CreativeTab::BuildingBlocks, rgb(171, 131, 84)),
    blk(91, 0, "Jack o'Lantern", CreativeTab::BuildingBlocks, rgb(214, 138, 36)),
    // All 16 Stained Glass (95:0..=15)
    blk(95, 0, "White Stained Glass", CreativeTab::BuildingBlocks, rgb(233, 236, 236)),
    blk(95, 1, "Orange Stained Glass", CreativeTab::BuildingBlocks, rgb(240, 118, 19)),
    blk(95, 2, "Magenta Stained Glass", CreativeTab::BuildingBlocks, rgb(189, 68, 179)),
    blk(95, 3, "Light Blue Stained Glass", CreativeTab::BuildingBlocks, rgb(58, 175, 217)),
    blk(95, 4, "Yellow Stained Glass", CreativeTab::BuildingBlocks, rgb(248, 198, 39)),
    blk(95, 5, "Lime Stained Glass", CreativeTab::BuildingBlocks, rgb(112, 185, 25)),
    blk(95, 6, "Pink Stained Glass", CreativeTab::BuildingBlocks, rgb(237, 141, 172)),
    blk(95, 7, "Gray Stained Glass", CreativeTab::BuildingBlocks, rgb(62, 68, 71)),
    blk(95, 8, "Light Gray Stained Glass", CreativeTab::BuildingBlocks, rgb(142, 142, 134)),
    blk(95, 9, "Cyan Stained Glass", CreativeTab::BuildingBlocks, rgb(21, 137, 145)),
    blk(95, 10, "Purple Stained Glass", CreativeTab::BuildingBlocks, rgb(121, 42, 172)),
    blk(95, 11, "Blue Stained Glass", CreativeTab::BuildingBlocks, rgb(53, 57, 157)),
    blk(95, 12, "Brown Stained Glass", CreativeTab::BuildingBlocks, rgb(114, 71, 40)),
    blk(95, 13, "Green Stained Glass", CreativeTab::BuildingBlocks, rgb(84, 109, 27)),
    blk(95, 14, "Red Stained Glass", CreativeTab::BuildingBlocks, rgb(161, 39, 34)),
    blk(95, 15, "Black Stained Glass", CreativeTab::BuildingBlocks, rgb(21, 21, 26)),
    blk(98, 0, "Stone Bricks", CreativeTab::BuildingBlocks, rgb(122, 121, 122)),
    blk(98, 1, "Mossy Stone Bricks", CreativeTab::BuildingBlocks, rgb(115, 121, 105)),
    blk(98, 2, "Cracked Stone Bricks", CreativeTab::BuildingBlocks, rgb(118, 117, 118)),
    blk(98, 3, "Chiseled Stone Bricks", CreativeTab::BuildingBlocks, rgb(119, 118, 119)),
    blk(103, 0, "Melon", CreativeTab::BuildingBlocks, rgb(114, 146, 30)),
    blk(108, 0, "Brick Stairs", CreativeTab::BuildingBlocks, rgb(150, 97, 83)),
    blk(109, 0, "Stone Brick Stairs", CreativeTab::BuildingBlocks, rgb(122, 121, 122)),
    blk(110, 0, "Mycelium", CreativeTab::BuildingBlocks, rgb(111, 98, 101)),
    blk(112, 0, "Nether Brick", CreativeTab::BuildingBlocks, rgb(44, 22, 26)),
    blk(114, 0, "Nether Brick Stairs", CreativeTab::BuildingBlocks, rgb(44, 22, 26)),
    blk(121, 0, "End Stone", CreativeTab::BuildingBlocks, rgb(221, 223, 165)),
    // All 6 Wood Slabs (126:0..=5)
    blk(126, 0, "Oak Wood Slab", CreativeTab::BuildingBlocks, rgb(162, 130, 78)),
    blk(126, 1, "Spruce Wood Slab", CreativeTab::BuildingBlocks, rgb(114, 84, 48)),
    blk(126, 2, "Birch Wood Slab", CreativeTab::BuildingBlocks, rgb(196, 179, 123)),
    blk(126, 3, "Jungle Wood Slab", CreativeTab::BuildingBlocks, rgb(160, 115, 80)),
    blk(126, 4, "Acacia Wood Slab", CreativeTab::BuildingBlocks, rgb(169, 91, 51)),
    blk(126, 5, "Dark Oak Wood Slab", CreativeTab::BuildingBlocks, rgb(66, 43, 20)),
    blk(128, 0, "Sandstone Stairs", CreativeTab::BuildingBlocks, rgb(218, 210, 158)),
    blk(129, 0, "Emerald Ore", CreativeTab::BuildingBlocks, rgb(106, 142, 114)),
    blk(133, 0, "Block of Emerald", CreativeTab::BuildingBlocks, rgb(42, 203, 87)),
    blk(134, 0, "Spruce Wood Stairs", CreativeTab::BuildingBlocks, rgb(114, 84, 48)),
    blk(135, 0, "Birch Wood Stairs", CreativeTab::BuildingBlocks, rgb(196, 179, 123)),
    blk(136, 0, "Jungle Wood Stairs", CreativeTab::BuildingBlocks, rgb(160, 115, 80)),
    blk(139, 0, "Cobblestone Wall", CreativeTab::BuildingBlocks, rgb(118, 118, 118)),
    blk(139, 1, "Mossy Cobblestone Wall", CreativeTab::BuildingBlocks, rgb(104, 121, 104)),
    blk(153, 0, "Nether Quartz Ore", CreativeTab::BuildingBlocks, rgb(138, 86, 82)),
    blk(155, 0, "Block of Quartz", CreativeTab::BuildingBlocks, rgb(235, 229, 222)),
    blk(155, 1, "Chiseled Quartz Block", CreativeTab::BuildingBlocks, rgb(231, 226, 218)),
    blk(155, 2, "Pillar Quartz Block", CreativeTab::BuildingBlocks, rgb(235, 230, 224)),
    blk(156, 0, "Quartz Stairs", CreativeTab::BuildingBlocks, rgb(235, 229, 222)),
    // All 16 Stained Clay (159:0..=15)
    blk(159, 0, "White Stained Clay", CreativeTab::BuildingBlocks, rgb(209, 177, 161)),
    blk(159, 1, "Orange Stained Clay", CreativeTab::BuildingBlocks, rgb(161, 83, 37)),
    blk(159, 2, "Magenta Stained Clay", CreativeTab::BuildingBlocks, rgb(149, 88, 108)),
    blk(159, 3, "Light Blue Stained Clay", CreativeTab::BuildingBlocks, rgb(113, 108, 137)),
    blk(159, 4, "Yellow Stained Clay", CreativeTab::BuildingBlocks, rgb(186, 133, 35)),
    blk(159, 5, "Lime Stained Clay", CreativeTab::BuildingBlocks, rgb(103, 117, 52)),
    blk(159, 6, "Pink Stained Clay", CreativeTab::BuildingBlocks, rgb(161, 78, 78)),
    blk(159, 7, "Gray Stained Clay", CreativeTab::BuildingBlocks, rgb(57, 42, 35)),
    blk(159, 8, "Light Gray Stained Clay", CreativeTab::BuildingBlocks, rgb(135, 106, 97)),
    blk(159, 9, "Cyan Stained Clay", CreativeTab::BuildingBlocks, rgb(86, 91, 91)),
    blk(159, 10, "Purple Stained Clay", CreativeTab::BuildingBlocks, rgb(118, 70, 86)),
    blk(159, 11, "Blue Stained Clay", CreativeTab::BuildingBlocks, rgb(74, 59, 91)),
    blk(159, 12, "Brown Stained Clay", CreativeTab::BuildingBlocks, rgb(77, 51, 35)),
    blk(159, 13, "Green Stained Clay", CreativeTab::BuildingBlocks, rgb(76, 83, 42)),
    blk(159, 14, "Red Stained Clay", CreativeTab::BuildingBlocks, rgb(143, 61, 46)),
    blk(159, 15, "Black Stained Clay", CreativeTab::BuildingBlocks, rgb(37, 22, 16)),
    blk(163, 0, "Acacia Wood Stairs", CreativeTab::BuildingBlocks, rgb(169, 91, 51)),
    blk(164, 0, "Dark Oak Wood Stairs", CreativeTab::BuildingBlocks, rgb(66, 43, 20)),
    blk(168, 0, "Prismarine", CreativeTab::BuildingBlocks, rgb(99, 156, 151)),
    blk(168, 1, "Prismarine Bricks", CreativeTab::BuildingBlocks, rgb(99, 171, 158)),
    blk(168, 2, "Dark Prismarine", CreativeTab::BuildingBlocks, rgb(51, 91, 75)),
    blk(169, 0, "Sea Lantern", CreativeTab::BuildingBlocks, rgb(172, 199, 190)),
    blk(170, 0, "Hay Bale", CreativeTab::BuildingBlocks, rgb(166, 139, 12)),
    blk(172, 0, "Hardened Clay", CreativeTab::BuildingBlocks, rgb(152, 94, 67)),
    blk(173, 0, "Block of Coal", CreativeTab::BuildingBlocks, rgb(22, 22, 22)),
    blk(174, 0, "Packed Ice", CreativeTab::BuildingBlocks, rgb(141, 180, 250)),
    blk(179, 0, "Red Sandstone", CreativeTab::BuildingBlocks, rgb(186, 99, 29)),
    blk(179, 1, "Chiseled Red Sandstone", CreativeTab::BuildingBlocks, rgb(183, 96, 27)),
    blk(179, 2, "Smooth Red Sandstone", CreativeTab::BuildingBlocks, rgb(189, 102, 32)),
    blk(180, 0, "Red Sandstone Stairs", CreativeTab::BuildingBlocks, rgb(186, 99, 29)),
    blk(182, 0, "Red Sandstone Slab", CreativeTab::BuildingBlocks, rgb(186, 99, 29)),

    // --- Decoration Blocks ---
    blk(6, 0, "Oak Sapling", CreativeTab::Decorations, rgb(78, 126, 46)),
    blk(6, 1, "Spruce Sapling", CreativeTab::Decorations, rgb(54, 86, 54)),
    blk(6, 2, "Birch Sapling", CreativeTab::Decorations, rgb(112, 152, 74)),
    blk(6, 3, "Jungle Sapling", CreativeTab::Decorations, rgb(70, 122, 34)),
    blk(6, 4, "Acacia Sapling", CreativeTab::Decorations, rgb(118, 118, 42)),
    blk(6, 5, "Dark Oak Sapling", CreativeTab::Decorations, rgb(56, 86, 32)),
    blk(18, 0, "Oak Leaves", CreativeTab::Decorations, rgb(72, 148, 46)),
    blk(18, 1, "Spruce Leaves", CreativeTab::Decorations, rgb(58, 94, 58)),
    blk(18, 2, "Birch Leaves", CreativeTab::Decorations, rgb(96, 146, 68)),
    blk(18, 3, "Jungle Leaves", CreativeTab::Decorations, rgb(64, 142, 38)),
    blk(161, 0, "Acacia Leaves", CreativeTab::Decorations, rgb(86, 138, 42)),
    blk(161, 1, "Dark Oak Leaves", CreativeTab::Decorations, rgb(56, 118, 32)),
    blk(30, 0, "Cobweb", CreativeTab::Decorations, rgb(224, 228, 228)),
    blk(31, 1, "Tall Grass", CreativeTab::Decorations, rgb(92, 154, 56)),
    blk(31, 2, "Fern", CreativeTab::Decorations, rgb(78, 140, 48)),
    blk(32, 0, "Dead Bush", CreativeTab::Decorations, rgb(148, 100, 40)),
    blk(37, 0, "Dandelion", CreativeTab::Decorations, rgb(246, 224, 48)),
    blk(38, 0, "Poppy", CreativeTab::Decorations, rgb(216, 44, 38)),
    blk(38, 1, "Blue Orchid", CreativeTab::Decorations, rgb(56, 188, 224)),
    blk(38, 2, "Allium", CreativeTab::Decorations, rgb(184, 116, 228)),
    blk(38, 3, "Azure Bluet", CreativeTab::Decorations, rgb(214, 222, 232)),
    blk(38, 4, "Red Tulip", CreativeTab::Decorations, rgb(218, 46, 38)),
    blk(38, 5, "Orange Tulip", CreativeTab::Decorations, rgb(236, 134, 32)),
    blk(38, 6, "White Tulip", CreativeTab::Decorations, rgb(236, 236, 240)),
    blk(38, 7, "Pink Tulip", CreativeTab::Decorations, rgb(238, 158, 198)),
    blk(38, 8, "Oxeye Daisy", CreativeTab::Decorations, rgb(238, 234, 210)),
    blk(39, 0, "Brown Mushroom", CreativeTab::Decorations, rgb(146, 112, 84)),
    blk(40, 0, "Red Mushroom", CreativeTab::Decorations, rgb(210, 44, 44)),
    blk(50, 0, "Torch", CreativeTab::Decorations, rgb(245, 198, 66)),
    blk(54, 0, "Chest", CreativeTab::Decorations, rgb(164, 114, 44)),
    blk(58, 0, "Crafting Table", CreativeTab::Decorations, rgb(146, 100, 56)),
    blk(61, 0, "Furnace", CreativeTab::Decorations, rgb(120, 120, 120)),
    blk(65, 0, "Ladder", CreativeTab::Decorations, rgb(156, 124, 72)),
    blk(78, 0, "Snow", CreativeTab::Decorations, rgb(240, 251, 251)),
    blk(81, 0, "Cactus", CreativeTab::Decorations, rgb(82, 134, 50)),
    blk(84, 0, "Jukebox", CreativeTab::Decorations, rgb(118, 76, 52)),
    blk(85, 0, "Oak Fence", CreativeTab::Decorations, rgb(154, 122, 72)),
    blk(97, 0, "Stone Monster Egg", CreativeTab::Decorations, rgb(125, 125, 125)),
    blk(97, 1, "Cobblestone Monster Egg", CreativeTab::Decorations, rgb(122, 122, 122)),
    blk(97, 2, "Stone Brick Monster Egg", CreativeTab::Decorations, rgb(122, 121, 122)),
    blk(97, 3, "Mossy Stone Brick Monster Egg", CreativeTab::Decorations, rgb(115, 121, 105)),
    blk(97, 4, "Cracked Stone Brick Monster Egg", CreativeTab::Decorations, rgb(118, 117, 118)),
    blk(97, 5, "Chiseled Stone Brick Monster Egg", CreativeTab::Decorations, rgb(119, 118, 119)),
    blk(101, 0, "Iron Bars", CreativeTab::Decorations, rgb(136, 140, 142)),
    blk(102, 0, "Glass Pane", CreativeTab::Decorations, rgb(186, 218, 226)),
    blk(106, 0, "Vines", CreativeTab::Decorations, rgb(64, 128, 42)),
    blk(111, 0, "Lily Pad", CreativeTab::Decorations, rgb(42, 114, 46)),
    blk(113, 0, "Nether Brick Fence", CreativeTab::Decorations, rgb(44, 22, 26)),
    blk(116, 0, "Enchantment Table", CreativeTab::Decorations, rgb(112, 46, 72)),
    blk(120, 0, "End Portal Frame", CreativeTab::Decorations, rgb(92, 126, 108)),
    blk(130, 0, "Ender Chest", CreativeTab::Decorations, rgb(38, 62, 64)),
    blk(145, 0, "Anvil", CreativeTab::Decorations, rgb(76, 76, 80)),
    blk(145, 1, "Slightly Damaged Anvil", CreativeTab::Decorations, rgb(72, 72, 76)),
    blk(145, 2, "Very Damaged Anvil", CreativeTab::Decorations, rgb(66, 66, 70)),
    blk(146, 0, "Trapped Chest", CreativeTab::Decorations, rgb(168, 112, 46)),
    // All 16 Stained Glass Panes (160:0..=15)
    blk(160, 0, "White Stained Glass Pane", CreativeTab::Decorations, rgb(233, 236, 236)),
    blk(160, 1, "Orange Stained Glass Pane", CreativeTab::Decorations, rgb(240, 118, 19)),
    blk(160, 2, "Magenta Stained Glass Pane", CreativeTab::Decorations, rgb(189, 68, 179)),
    blk(160, 3, "Light Blue Stained Glass Pane", CreativeTab::Decorations, rgb(58, 175, 217)),
    blk(160, 4, "Yellow Stained Glass Pane", CreativeTab::Decorations, rgb(248, 198, 39)),
    blk(160, 5, "Lime Stained Glass Pane", CreativeTab::Decorations, rgb(112, 185, 25)),
    blk(160, 6, "Pink Stained Glass Pane", CreativeTab::Decorations, rgb(237, 141, 172)),
    blk(160, 7, "Gray Stained Glass Pane", CreativeTab::Decorations, rgb(62, 68, 71)),
    blk(160, 8, "Light Gray Stained Glass Pane", CreativeTab::Decorations, rgb(142, 142, 134)),
    blk(160, 9, "Cyan Stained Glass Pane", CreativeTab::Decorations, rgb(21, 137, 145)),
    blk(160, 10, "Purple Stained Glass Pane", CreativeTab::Decorations, rgb(121, 42, 172)),
    blk(160, 11, "Blue Stained Glass Pane", CreativeTab::Decorations, rgb(53, 57, 157)),
    blk(160, 12, "Brown Stained Glass Pane", CreativeTab::Decorations, rgb(114, 71, 40)),
    blk(160, 13, "Green Stained Glass Pane", CreativeTab::Decorations, rgb(84, 109, 27)),
    blk(160, 14, "Red Stained Glass Pane", CreativeTab::Decorations, rgb(161, 39, 34)),
    blk(160, 15, "Black Stained Glass Pane", CreativeTab::Decorations, rgb(21, 21, 26)),
    blk(165, 0, "Slime Block", CreativeTab::Decorations, rgb(118, 200, 96)),
    // All 16 Carpets (171:0..=15)
    blk(171, 0, "White Carpet", CreativeTab::Decorations, rgb(233, 236, 236)),
    blk(171, 1, "Orange Carpet", CreativeTab::Decorations, rgb(240, 118, 19)),
    blk(171, 2, "Magenta Carpet", CreativeTab::Decorations, rgb(189, 68, 179)),
    blk(171, 3, "Light Blue Carpet", CreativeTab::Decorations, rgb(58, 175, 217)),
    blk(171, 4, "Yellow Carpet", CreativeTab::Decorations, rgb(248, 198, 39)),
    blk(171, 5, "Lime Carpet", CreativeTab::Decorations, rgb(112, 185, 25)),
    blk(171, 6, "Pink Carpet", CreativeTab::Decorations, rgb(237, 141, 172)),
    blk(171, 7, "Gray Carpet", CreativeTab::Decorations, rgb(62, 68, 71)),
    blk(171, 8, "Light Gray Carpet", CreativeTab::Decorations, rgb(142, 142, 134)),
    blk(171, 9, "Cyan Carpet", CreativeTab::Decorations, rgb(21, 137, 145)),
    blk(171, 10, "Purple Carpet", CreativeTab::Decorations, rgb(121, 42, 172)),
    blk(171, 11, "Blue Carpet", CreativeTab::Decorations, rgb(53, 57, 157)),
    blk(171, 12, "Brown Carpet", CreativeTab::Decorations, rgb(114, 71, 40)),
    blk(171, 13, "Green Carpet", CreativeTab::Decorations, rgb(84, 109, 27)),
    blk(171, 14, "Red Carpet", CreativeTab::Decorations, rgb(161, 39, 34)),
    blk(171, 15, "Black Carpet", CreativeTab::Decorations, rgb(21, 21, 26)),
    // All 6 Double Plants (175:0..=5)
    blk(175, 0, "Sunflower", CreativeTab::Decorations, rgb(246, 208, 36)),
    blk(175, 1, "Lilac", CreativeTab::Decorations, rgb(206, 148, 212)),
    blk(175, 2, "Double Tallgrass", CreativeTab::Decorations, rgb(88, 150, 52)),
    blk(175, 3, "Large Fern", CreativeTab::Decorations, rgb(76, 138, 46)),
    blk(175, 4, "Rose Bush", CreativeTab::Decorations, rgb(198, 34, 34)),
    blk(175, 5, "Peony", CreativeTab::Decorations, rgb(228, 134, 186)),
    blk(188, 0, "Spruce Fence", CreativeTab::Decorations, rgb(114, 84, 48)),
    blk(189, 0, "Birch Fence", CreativeTab::Decorations, rgb(196, 179, 123)),
    blk(190, 0, "Jungle Fence", CreativeTab::Decorations, rgb(160, 115, 80)),
    blk(191, 0, "Dark Oak Fence", CreativeTab::Decorations, rgb(66, 43, 20)),
    blk(192, 0, "Acacia Fence", CreativeTab::Decorations, rgb(169, 91, 51)),
    itm(321, 0, "Painting", CreativeTab::Decorations, rgb(156, 116, 74)),
    itm(323, 0, "Sign", CreativeTab::Decorations, rgb(168, 134, 82)),
    itm(355, 0, "Bed", CreativeTab::Decorations, rgb(186, 40, 40)),
    itm(389, 0, "Item Frame", CreativeTab::Decorations, rgb(146, 98, 58)),
    itm(390, 0, "Flower Pot", CreativeTab::Decorations, rgb(138, 74, 56)),
    // All 5 Skulls (397:0..=4)
    itm(397, 0, "Skeleton Skull", CreativeTab::Decorations, rgb(212, 212, 206)),
    itm(397, 1, "Wither Skeleton Skull", CreativeTab::Decorations, rgb(42, 42, 44)),
    itm(397, 2, "Zombie Head", CreativeTab::Decorations, rgb(78, 138, 68)),
    itm(397, 3, "Head", CreativeTab::Decorations, rgb(210, 166, 128)),
    itm(397, 4, "Creeper Head", CreativeTab::Decorations, rgb(66, 181, 66)),
    itm(416, 0, "Armor Stand", CreativeTab::Decorations, rgb(162, 132, 86)),
    // All 16 Banners (425:0..=15 in EnumDyeColor dye-damage order)
    itm(425, 0, "Black Banner", CreativeTab::Decorations, rgb(25, 25, 25)),
    itm(425, 1, "Red Banner", CreativeTab::Decorations, rgb(153, 51, 51)),
    itm(425, 2, "Green Banner", CreativeTab::Decorations, rgb(102, 127, 51)),
    itm(425, 3, "Brown Banner", CreativeTab::Decorations, rgb(102, 76, 51)),
    itm(425, 4, "Blue Banner", CreativeTab::Decorations, rgb(51, 76, 178)),
    itm(425, 5, "Purple Banner", CreativeTab::Decorations, rgb(127, 63, 178)),
    itm(425, 6, "Cyan Banner", CreativeTab::Decorations, rgb(76, 127, 153)),
    itm(425, 7, "Light Gray Banner", CreativeTab::Decorations, rgb(153, 153, 153)),
    itm(425, 8, "Gray Banner", CreativeTab::Decorations, rgb(76, 76, 76)),
    itm(425, 9, "Pink Banner", CreativeTab::Decorations, rgb(242, 127, 165)),
    itm(425, 10, "Lime Banner", CreativeTab::Decorations, rgb(127, 204, 25)),
    itm(425, 11, "Yellow Banner", CreativeTab::Decorations, rgb(229, 229, 51)),
    itm(425, 12, "Light Blue Banner", CreativeTab::Decorations, rgb(102, 153, 216)),
    itm(425, 13, "Magenta Banner", CreativeTab::Decorations, rgb(178, 76, 216)),
    itm(425, 14, "Orange Banner", CreativeTab::Decorations, rgb(216, 127, 51)),
    itm(425, 15, "White Banner", CreativeTab::Decorations, rgb(236, 236, 236)),

    // --- Redstone ---
    blk(23, 0, "Dispenser", CreativeTab::Redstone, rgb(124, 124, 124)),
    blk(25, 0, "Note Block", CreativeTab::Redstone, rgb(104, 68, 48)),
    blk(29, 0, "Sticky Piston", CreativeTab::Redstone, rgb(116, 166, 84)),
    blk(33, 0, "Piston", CreativeTab::Redstone, rgb(162, 132, 84)),
    blk(46, 0, "TNT", CreativeTab::Redstone, rgb(214, 52, 42)),
    blk(69, 0, "Lever", CreativeTab::Redstone, rgb(128, 112, 88)),
    blk(70, 0, "Stone Pressure Plate", CreativeTab::Redstone, rgb(132, 132, 132)),
    blk(72, 0, "Wooden Pressure Plate", CreativeTab::Redstone, rgb(162, 130, 78)),
    blk(76, 0, "Redstone Torch", CreativeTab::Redstone, rgb(236, 42, 32)),
    blk(77, 0, "Stone Button", CreativeTab::Redstone, rgb(134, 134, 134)),
    blk(96, 0, "Wooden Trapdoor", CreativeTab::Redstone, rgb(138, 104, 58)),
    blk(107, 0, "Oak Fence Gate", CreativeTab::Redstone, rgb(156, 122, 74)),
    blk(123, 0, "Redstone Lamp", CreativeTab::Redstone, rgb(138, 86, 48)),
    blk(131, 0, "Tripwire Hook", CreativeTab::Redstone, rgb(150, 142, 128)),
    blk(143, 0, "Wooden Button", CreativeTab::Redstone, rgb(162, 130, 78)),
    blk(147, 0, "Weighted Pressure Plate (Light)", CreativeTab::Redstone, rgb(242, 224, 72)),
    blk(148, 0, "Weighted Pressure Plate (Heavy)", CreativeTab::Redstone, rgb(216, 216, 216)),
    blk(151, 0, "Daylight Sensor", CreativeTab::Redstone, rgb(186, 174, 146)),
    blk(152, 0, "Block of Redstone", CreativeTab::Redstone, rgb(182, 26, 16)),
    blk(154, 0, "Hopper", CreativeTab::Redstone, rgb(76, 76, 80)),
    blk(158, 0, "Dropper", CreativeTab::Redstone, rgb(120, 120, 122)),
    blk(167, 0, "Iron Trapdoor", CreativeTab::Redstone, rgb(212, 212, 214)),
    blk(183, 0, "Spruce Fence Gate", CreativeTab::Redstone, rgb(114, 84, 48)),
    blk(184, 0, "Birch Fence Gate", CreativeTab::Redstone, rgb(196, 179, 123)),
    blk(185, 0, "Jungle Fence Gate", CreativeTab::Redstone, rgb(160, 115, 80)),
    blk(186, 0, "Dark Oak Fence Gate", CreativeTab::Redstone, rgb(66, 43, 20)),
    blk(187, 0, "Acacia Fence Gate", CreativeTab::Redstone, rgb(169, 91, 51)),
    itm(324, 0, "Oak Door", CreativeTab::Redstone, rgb(152, 116, 66)),
    itm(330, 0, "Iron Door", CreativeTab::Redstone, rgb(216, 216, 218)),
    itm(331, 0, "Redstone", CreativeTab::Redstone, rgb(224, 24, 16)),
    itm(356, 0, "Redstone Repeater", CreativeTab::Redstone, rgb(172, 164, 164)),
    itm(404, 0, "Redstone Comparator", CreativeTab::Redstone, rgb(168, 156, 156)),
    itm(427, 0, "Spruce Door", CreativeTab::Redstone, rgb(114, 84, 48)),
    itm(428, 0, "Birch Door", CreativeTab::Redstone, rgb(196, 179, 123)),
    itm(429, 0, "Jungle Door", CreativeTab::Redstone, rgb(160, 115, 80)),
    itm(430, 0, "Acacia Door", CreativeTab::Redstone, rgb(169, 91, 51)),
    itm(431, 0, "Dark Oak Door", CreativeTab::Redstone, rgb(66, 43, 20)),

    // --- Transportation ---
    blk(27, 0, "Powered Rail", CreativeTab::Transportation, rgb(214, 168, 48)),
    blk(28, 0, "Detector Rail", CreativeTab::Transportation, rgb(166, 98, 92)),
    blk(66, 0, "Rail", CreativeTab::Transportation, rgb(148, 142, 132)),
    blk(157, 0, "Activator Rail", CreativeTab::Transportation, rgb(176, 74, 62)),
    itm(328, 0, "Minecart", CreativeTab::Transportation, rgb(146, 150, 156)),
    itm(329, 0, "Saddle", CreativeTab::Transportation, rgb(146, 78, 38)),
    itm(333, 0, "Boat", CreativeTab::Transportation, rgb(154, 118, 68)),
    itm(342, 0, "Minecart with Chest", CreativeTab::Transportation, rgb(156, 122, 72)),
    itm(343, 0, "Minecart with Furnace", CreativeTab::Transportation, rgb(124, 124, 128)),
    itm(398, 0, "Carrot on a Stick", CreativeTab::Transportation, rgb(228, 132, 36)),
    itm(407, 0, "Minecart with TNT", CreativeTab::Transportation, rgb(198, 62, 54)),
    itm(408, 0, "Minecart with Hopper", CreativeTab::Transportation, rgb(92, 94, 98)),

    // --- Miscellaneous ---
    blk(138, 0, "Beacon", CreativeTab::Misc, rgb(122, 232, 224)),
    itm(325, 0, "Bucket", CreativeTab::Misc, rgb(188, 192, 198)),
    itm(326, 0, "Water Bucket", CreativeTab::Misc, rgb(56, 114, 232)),
    itm(327, 0, "Lava Bucket", CreativeTab::Misc, rgb(238, 112, 24)),
    itm(332, 0, "Snowball", CreativeTab::Misc, rgb(238, 248, 250)),
    itm(335, 0, "Milk", CreativeTab::Misc, rgb(246, 246, 246)),
    itm(339, 0, "Paper", CreativeTab::Misc, rgb(238, 238, 232)),
    itm(340, 0, "Book", CreativeTab::Misc, rgb(134, 88, 48)),
    itm(341, 0, "Slimeball", CreativeTab::Misc, rgb(122, 198, 98)),
    itm(352, 0, "Bone", CreativeTab::Misc, rgb(228, 224, 206)),
    itm(368, 0, "Ender Pearl", CreativeTab::Misc, rgb(32, 138, 118)),
    itm(381, 0, "Eye of Ender", CreativeTab::Misc, rgb(86, 192, 126)),
    // All 27 vanilla 1.8.9 Spawn Eggs
    itm(383, 50, "Spawn Creeper", CreativeTab::Misc, rgb(24, 168, 24)),
    itm(383, 51, "Spawn Skeleton", CreativeTab::Misc, rgb(193, 193, 193)),
    itm(383, 52, "Spawn Spider", CreativeTab::Misc, rgb(52, 45, 39)),
    itm(383, 54, "Spawn Zombie", CreativeTab::Misc, rgb(0, 175, 175)),
    itm(383, 55, "Spawn Slime", CreativeTab::Misc, rgb(81, 160, 62)),
    itm(383, 56, "Spawn Ghast", CreativeTab::Misc, rgb(249, 249, 249)),
    itm(383, 57, "Spawn Zombie Pigman", CreativeTab::Misc, rgb(234, 147, 147)),
    itm(383, 58, "Spawn Enderman", CreativeTab::Misc, rgb(22, 22, 22)),
    itm(383, 59, "Spawn Cave Spider", CreativeTab::Misc, rgb(12, 66, 78)),
    itm(383, 60, "Spawn Silverfish", CreativeTab::Misc, rgb(110, 110, 110)),
    itm(383, 61, "Spawn Blaze", CreativeTab::Misc, rgb(246, 178, 1)),
    itm(383, 62, "Spawn Magma Cube", CreativeTab::Misc, rgb(52, 0, 0)),
    itm(383, 65, "Spawn Bat", CreativeTab::Misc, rgb(76, 62, 48)),
    itm(383, 66, "Spawn Witch", CreativeTab::Misc, rgb(52, 0, 0)),
    itm(383, 67, "Spawn Endermite", CreativeTab::Misc, rgb(22, 22, 22)),
    itm(383, 68, "Spawn Guardian", CreativeTab::Misc, rgb(90, 130, 114)),
    itm(383, 90, "Spawn Pig", CreativeTab::Misc, rgb(240, 165, 162)),
    itm(383, 91, "Spawn Sheep", CreativeTab::Misc, rgb(231, 231, 231)),
    itm(383, 92, "Spawn Cow", CreativeTab::Misc, rgb(68, 54, 38)),
    itm(383, 93, "Spawn Chicken", CreativeTab::Misc, rgb(161, 161, 161)),
    itm(383, 94, "Spawn Squid", CreativeTab::Misc, rgb(34, 59, 77)),
    itm(383, 95, "Spawn Wolf", CreativeTab::Misc, rgb(215, 211, 211)),
    itm(383, 96, "Spawn Mooshroom", CreativeTab::Misc, rgb(160, 15, 16)),
    itm(383, 98, "Spawn Ocelot", CreativeTab::Misc, rgb(239, 222, 125)),
    itm(383, 100, "Spawn Horse", CreativeTab::Misc, rgb(192, 158, 125)),
    itm(383, 101, "Spawn Rabbit", CreativeTab::Misc, rgb(153, 95, 64)),
    itm(383, 120, "Spawn Villager", CreativeTab::Misc, rgb(86, 60, 51)),
    itm(384, 0, "Bottle o' Enchanting", CreativeTab::Misc, rgb(168, 236, 98)),
    itm(385, 0, "Fire Charge", CreativeTab::Misc, rgb(234, 108, 28)),
    itm(386, 0, "Book and Quill", CreativeTab::Misc, rgb(146, 102, 62)),
    itm(395, 0, "Empty Map", CreativeTab::Misc, rgb(214, 196, 152)),
    itm(402, 0, "Firework Star", CreativeTab::Misc, rgb(138, 138, 138)),
    itm(417, 0, "Iron Horse Armor", CreativeTab::Misc, rgb(206, 208, 212)),
    itm(418, 0, "Gold Horse Armor", CreativeTab::Misc, rgb(244, 214, 68)),
    itm(419, 0, "Diamond Horse Armor", CreativeTab::Misc, rgb(92, 232, 222)),
    // All 12 Music Discs (2256..=2267)
    itm(2256, 0, "Music Disc - 13", CreativeTab::Misc, rgb(228, 206, 68)),
    itm(2257, 0, "Music Disc - cat", CreativeTab::Misc, rgb(76, 198, 72)),
    itm(2258, 0, "Music Disc - blocks", CreativeTab::Misc, rgb(218, 118, 66)),
    itm(2259, 0, "Music Disc - chirp", CreativeTab::Misc, rgb(198, 42, 42)),
    itm(2260, 0, "Music Disc - far", CreativeTab::Misc, rgb(136, 218, 106)),
    itm(2261, 0, "Music Disc - mall", CreativeTab::Misc, rgb(156, 108, 212)),
    itm(2262, 0, "Music Disc - mellohi", CreativeTab::Misc, rgb(186, 84, 216)),
    itm(2263, 0, "Music Disc - stal", CreativeTab::Misc, rgb(36, 36, 40)),
    itm(2264, 0, "Music Disc - strad", CreativeTab::Misc, rgb(236, 236, 232)),
    itm(2265, 0, "Music Disc - ward", CreativeTab::Misc, rgb(42, 136, 86)),
    itm(2266, 0, "Music Disc - 11", CreativeTab::Misc, rgb(48, 48, 52)),
    itm(2267, 0, "Music Disc - wait", CreativeTab::Misc, rgb(104, 166, 228)),

    // --- Foodstuffs ---
    itm(260, 0, "Apple", CreativeTab::Food, rgb(222, 42, 42)),
    itm(282, 0, "Mushroom Stew", CreativeTab::Food, rgb(186, 124, 92)),
    itm(297, 0, "Bread", CreativeTab::Food, rgb(198, 146, 62)),
    itm(319, 0, "Raw Porkchop", CreativeTab::Food, rgb(236, 148, 146)),
    itm(320, 0, "Cooked Porkchop", CreativeTab::Food, rgb(194, 134, 86)),
    itm(322, 0, "Golden Apple", CreativeTab::Food, rgb(248, 218, 62)),
    itm(322, 1, "Enchanted Golden Apple", CreativeTab::Food, rgb(234, 178, 248)),
    itm(349, 0, "Raw Fish", CreativeTab::Food, rgb(116, 168, 178)),
    itm(349, 1, "Raw Salmon", CreativeTab::Food, rgb(196, 86, 78)),
    itm(349, 2, "Clownfish", CreativeTab::Food, rgb(238, 128, 42)),
    itm(349, 3, "Pufferfish", CreativeTab::Food, rgb(232, 198, 76)),
    itm(350, 0, "Cooked Fish", CreativeTab::Food, rgb(162, 144, 114)),
    itm(350, 1, "Cooked Salmon", CreativeTab::Food, rgb(198, 108, 72)),
    itm(354, 0, "Cake", CreativeTab::Food, rgb(244, 236, 224)),
    itm(357, 0, "Cookie", CreativeTab::Food, rgb(194, 128, 56)),
    itm(360, 0, "Melon", CreativeTab::Food, rgb(212, 62, 54)),
    itm(363, 0, "Raw Beef", CreativeTab::Food, rgb(206, 66, 62)),
    itm(364, 0, "Steak", CreativeTab::Food, rgb(124, 64, 42)),
    itm(365, 0, "Raw Chicken", CreativeTab::Food, rgb(236, 184, 172)),
    itm(366, 0, "Cooked Chicken", CreativeTab::Food, rgb(194, 126, 64)),
    itm(367, 0, "Rotten Flesh", CreativeTab::Food, rgb(146, 98, 52)),
    itm(375, 0, "Spider Eye", CreativeTab::Food, rgb(146, 32, 64)),
    itm(391, 0, "Carrot", CreativeTab::Food, rgb(236, 132, 32)),
    itm(392, 0, "Potato", CreativeTab::Food, rgb(206, 162, 92)),
    itm(393, 0, "Baked Potato", CreativeTab::Food, rgb(188, 134, 62)),
    itm(394, 0, "Poisonous Potato", CreativeTab::Food, rgb(142, 158, 72)),
    itm(400, 0, "Pumpkin Pie", CreativeTab::Food, rgb(212, 126, 52)),
    itm(411, 0, "Raw Rabbit", CreativeTab::Food, rgb(224, 166, 148)),
    itm(412, 0, "Cooked Rabbit", CreativeTab::Food, rgb(186, 118, 68)),
    itm(413, 0, "Rabbit Stew", CreativeTab::Food, rgb(196, 128, 68)),
    itm(423, 0, "Raw Mutton", CreativeTab::Food, rgb(218, 92, 86)),
    itm(424, 0, "Cooked Mutton", CreativeTab::Food, rgb(142, 76, 54)),

    // --- Tools ---
    itm(256, 0, "Iron Shovel", CreativeTab::Tools, rgb(210, 212, 216)),
    itm(257, 0, "Iron Pickaxe", CreativeTab::Tools, rgb(210, 212, 216)),
    itm(258, 0, "Iron Axe", CreativeTab::Tools, rgb(210, 212, 216)),
    itm(259, 0, "Flint and Steel", CreativeTab::Tools, rgb(168, 172, 178)),
    itm(269, 0, "Wooden Shovel", CreativeTab::Tools, rgb(156, 122, 68)),
    itm(270, 0, "Wooden Pickaxe", CreativeTab::Tools, rgb(156, 122, 68)),
    itm(271, 0, "Wooden Axe", CreativeTab::Tools, rgb(156, 122, 68)),
    itm(273, 0, "Stone Shovel", CreativeTab::Tools, rgb(134, 134, 134)),
    itm(274, 0, "Stone Pickaxe", CreativeTab::Tools, rgb(134, 134, 134)),
    itm(275, 0, "Stone Axe", CreativeTab::Tools, rgb(134, 134, 134)),
    itm(277, 0, "Diamond Shovel", CreativeTab::Tools, rgb(76, 226, 218)),
    itm(278, 0, "Diamond Pickaxe", CreativeTab::Tools, rgb(76, 226, 218)),
    itm(279, 0, "Diamond Axe", CreativeTab::Tools, rgb(76, 226, 218)),
    itm(284, 0, "Golden Shovel", CreativeTab::Tools, rgb(246, 218, 68)),
    itm(285, 0, "Golden Pickaxe", CreativeTab::Tools, rgb(246, 218, 68)),
    itm(286, 0, "Golden Axe", CreativeTab::Tools, rgb(246, 218, 68)),
    itm(290, 0, "Wooden Hoe", CreativeTab::Tools, rgb(156, 122, 68)),
    itm(291, 0, "Stone Hoe", CreativeTab::Tools, rgb(134, 134, 134)),
    itm(292, 0, "Iron Hoe", CreativeTab::Tools, rgb(210, 212, 216)),
    itm(293, 0, "Diamond Hoe", CreativeTab::Tools, rgb(76, 226, 218)),
    itm(294, 0, "Golden Hoe", CreativeTab::Tools, rgb(246, 218, 68)),
    itm(345, 0, "Compass", CreativeTab::Tools, rgb(186, 192, 198)),
    itm(346, 0, "Fishing Rod", CreativeTab::Tools, rgb(158, 124, 76)),
    itm(347, 0, "Clock", CreativeTab::Tools, rgb(242, 212, 64)),
    itm(359, 0, "Shears", CreativeTab::Tools, rgb(198, 200, 206)),
    itm(420, 0, "Lead", CreativeTab::Tools, rgb(174, 144, 98)),
    itm(421, 0, "Name Tag", CreativeTab::Tools, rgb(198, 184, 150)),
    // Max-level Tool Enchanted Books (`CreativeTabs.tabTools`: DIGGER, BREAKABLE, FISHING_ROD)
    ench_book(32, 5, CreativeTab::Tools), // Efficiency V
    ench_book(33, 1, CreativeTab::Tools), // Silk Touch I
    ench_book(34, 3, CreativeTab::Tools), // Unbreaking III
    ench_book(35, 3, CreativeTab::Tools), // Fortune III
    ench_book(61, 3, CreativeTab::Tools), // Luck of the Sea III
    ench_book(62, 3, CreativeTab::Tools), // Lure III

    // --- Combat ---
    itm(261, 0, "Bow", CreativeTab::Combat, rgb(158, 122, 72)),
    itm(262, 0, "Arrow", CreativeTab::Combat, rgb(198, 186, 162)),
    itm(267, 0, "Iron Sword", CreativeTab::Combat, rgb(212, 214, 218)),
    itm(268, 0, "Wooden Sword", CreativeTab::Combat, rgb(156, 122, 68)),
    itm(272, 0, "Stone Sword", CreativeTab::Combat, rgb(136, 136, 136)),
    itm(276, 0, "Diamond Sword", CreativeTab::Combat, rgb(76, 226, 218)),
    itm(283, 0, "Golden Sword", CreativeTab::Combat, rgb(246, 218, 68)),
    itm(298, 0, "Leather Cap", CreativeTab::Combat, rgb(160, 101, 64)),
    itm(299, 0, "Leather Tunic", CreativeTab::Combat, rgb(160, 101, 64)),
    itm(300, 0, "Leather Pants", CreativeTab::Combat, rgb(160, 101, 64)),
    itm(301, 0, "Leather Boots", CreativeTab::Combat, rgb(160, 101, 64)),
    itm(302, 0, "Chain Helmet", CreativeTab::Combat, rgb(146, 150, 156)),
    itm(303, 0, "Chain Chestplate", CreativeTab::Combat, rgb(146, 150, 156)),
    itm(304, 0, "Chain Leggings", CreativeTab::Combat, rgb(146, 150, 156)),
    itm(305, 0, "Chain Boots", CreativeTab::Combat, rgb(146, 150, 156)),
    itm(306, 0, "Iron Helmet", CreativeTab::Combat, rgb(214, 216, 220)),
    itm(307, 0, "Iron Chestplate", CreativeTab::Combat, rgb(214, 216, 220)),
    itm(308, 0, "Iron Leggings", CreativeTab::Combat, rgb(214, 216, 220)),
    itm(309, 0, "Iron Boots", CreativeTab::Combat, rgb(214, 216, 220)),
    itm(310, 0, "Diamond Helmet", CreativeTab::Combat, rgb(76, 226, 218)),
    itm(311, 0, "Diamond Chestplate", CreativeTab::Combat, rgb(76, 226, 218)),
    itm(312, 0, "Diamond Leggings", CreativeTab::Combat, rgb(76, 226, 218)),
    itm(313, 0, "Diamond Boots", CreativeTab::Combat, rgb(76, 226, 218)),
    itm(314, 0, "Golden Helmet", CreativeTab::Combat, rgb(246, 218, 68)),
    itm(315, 0, "Golden Chestplate", CreativeTab::Combat, rgb(246, 218, 68)),
    itm(316, 0, "Golden Leggings", CreativeTab::Combat, rgb(246, 218, 68)),
    itm(317, 0, "Golden Boots", CreativeTab::Combat, rgb(246, 218, 68)),
    // Max-level Combat Enchanted Books (`CreativeTabs.tabCombat`: ARMOR*, WEAPON, BOW)
    ench_book(0, 4, CreativeTab::Combat),  // Protection IV
    ench_book(1, 4, CreativeTab::Combat),  // Fire Protection IV
    ench_book(2, 4, CreativeTab::Combat),  // Feather Falling IV
    ench_book(3, 4, CreativeTab::Combat),  // Blast Protection IV
    ench_book(4, 4, CreativeTab::Combat),  // Projectile Protection IV
    ench_book(5, 3, CreativeTab::Combat),  // Respiration III
    ench_book(6, 1, CreativeTab::Combat),  // Aqua Affinity I
    ench_book(7, 3, CreativeTab::Combat),  // Thorns III
    ench_book(8, 3, CreativeTab::Combat),  // Depth Strider III
    ench_book(16, 5, CreativeTab::Combat), // Sharpness V
    ench_book(17, 5, CreativeTab::Combat), // Smite V
    ench_book(18, 5, CreativeTab::Combat), // Bane of Arthropods V
    ench_book(19, 2, CreativeTab::Combat), // Knockback II
    ench_book(20, 2, CreativeTab::Combat), // Fire Aspect II
    ench_book(21, 3, CreativeTab::Combat), // Looting III
    ench_book(48, 5, CreativeTab::Combat), // Power V
    ench_book(49, 2, CreativeTab::Combat), // Punch II
    ench_book(50, 1, CreativeTab::Combat), // Flame I
    ench_book(51, 1, CreativeTab::Combat), // Infinity I

    // --- Brewing (Complete vanilla 1.8.9 drinkable + splash normal/tier-II/extended potions + ingredients) ---
    itm(370, 0, "Ghast Tear", CreativeTab::Brewing, rgb(218, 232, 236)),
    itm(373, 0, "Water Bottle", CreativeTab::Brewing, rgb(56, 93, 198)),
    // Regeneration (0x01)
    itm(373, 8193, "Potion of Regeneration", CreativeTab::Brewing, rgb(205, 92, 171)),
    itm(373, 8225, "Potion of Regeneration II", CreativeTab::Brewing, rgb(205, 92, 171)),
    itm(373, 8257, "Potion of Regeneration (Extended)", CreativeTab::Brewing, rgb(205, 92, 171)),
    itm(373, 16385, "Splash Potion of Regeneration", CreativeTab::Brewing, rgb(205, 92, 171)),
    itm(373, 16417, "Splash Potion of Regeneration II", CreativeTab::Brewing, rgb(205, 92, 171)),
    itm(373, 16449, "Splash Potion of Regeneration (Extended)", CreativeTab::Brewing, rgb(205, 92, 171)),
    // Swiftness (0x02)
    itm(373, 8194, "Potion of Swiftness", CreativeTab::Brewing, rgb(124, 175, 198)),
    itm(373, 8226, "Potion of Swiftness II", CreativeTab::Brewing, rgb(124, 175, 198)),
    itm(373, 8258, "Potion of Swiftness (Extended)", CreativeTab::Brewing, rgb(124, 175, 198)),
    itm(373, 16386, "Splash Potion of Swiftness", CreativeTab::Brewing, rgb(124, 175, 198)),
    itm(373, 16418, "Splash Potion of Swiftness II", CreativeTab::Brewing, rgb(124, 175, 198)),
    itm(373, 16450, "Splash Potion of Swiftness (Extended)", CreativeTab::Brewing, rgb(124, 175, 198)),
    // Fire Resistance (0x03)
    itm(373, 8195, "Potion of Fire Resistance", CreativeTab::Brewing, rgb(228, 154, 58)),
    itm(373, 8259, "Potion of Fire Resistance (Extended)", CreativeTab::Brewing, rgb(228, 154, 58)),
    itm(373, 16387, "Splash Potion of Fire Resistance", CreativeTab::Brewing, rgb(228, 154, 58)),
    itm(373, 16451, "Splash Potion of Fire Resistance (Extended)", CreativeTab::Brewing, rgb(228, 154, 58)),
    // Poison (0x04)
    itm(373, 8196, "Potion of Poison", CreativeTab::Brewing, rgb(78, 147, 49)),
    itm(373, 8228, "Potion of Poison II", CreativeTab::Brewing, rgb(78, 147, 49)),
    itm(373, 8260, "Potion of Poison (Extended)", CreativeTab::Brewing, rgb(78, 147, 49)),
    itm(373, 16388, "Splash Potion of Poison", CreativeTab::Brewing, rgb(78, 147, 49)),
    itm(373, 16420, "Splash Potion of Poison II", CreativeTab::Brewing, rgb(78, 147, 49)),
    itm(373, 16452, "Splash Potion of Poison (Extended)", CreativeTab::Brewing, rgb(78, 147, 49)),
    // Healing (0x05)
    itm(373, 8197, "Potion of Healing", CreativeTab::Brewing, rgb(248, 36, 35)),
    itm(373, 8229, "Potion of Healing II", CreativeTab::Brewing, rgb(248, 36, 35)),
    itm(373, 16389, "Splash Potion of Healing", CreativeTab::Brewing, rgb(248, 36, 35)),
    itm(373, 16421, "Splash Potion of Healing II", CreativeTab::Brewing, rgb(248, 36, 35)),
    // Night Vision (0x06)
    itm(373, 8198, "Potion of Night Vision", CreativeTab::Brewing, rgb(31, 31, 161)),
    itm(373, 8262, "Potion of Night Vision (Extended)", CreativeTab::Brewing, rgb(31, 31, 161)),
    itm(373, 16390, "Splash Potion of Night Vision", CreativeTab::Brewing, rgb(31, 31, 161)),
    itm(373, 16454, "Splash Potion of Night Vision (Extended)", CreativeTab::Brewing, rgb(31, 31, 161)),
    // Weakness (0x08)
    itm(373, 8200, "Potion of Weakness", CreativeTab::Brewing, rgb(72, 77, 72)),
    itm(373, 8264, "Potion of Weakness (Extended)", CreativeTab::Brewing, rgb(72, 77, 72)),
    itm(373, 16392, "Splash Potion of Weakness", CreativeTab::Brewing, rgb(72, 77, 72)),
    itm(373, 16456, "Splash Potion of Weakness (Extended)", CreativeTab::Brewing, rgb(72, 77, 72)),
    // Strength (0x09)
    itm(373, 8201, "Potion of Strength", CreativeTab::Brewing, rgb(147, 36, 35)),
    itm(373, 8233, "Potion of Strength II", CreativeTab::Brewing, rgb(147, 36, 35)),
    itm(373, 8265, "Potion of Strength (Extended)", CreativeTab::Brewing, rgb(147, 36, 35)),
    itm(373, 16393, "Splash Potion of Strength", CreativeTab::Brewing, rgb(147, 36, 35)),
    itm(373, 16425, "Splash Potion of Strength II", CreativeTab::Brewing, rgb(147, 36, 35)),
    itm(373, 16457, "Splash Potion of Strength (Extended)", CreativeTab::Brewing, rgb(147, 36, 35)),
    // Slowness (0x0A)
    itm(373, 8202, "Potion of Slowness", CreativeTab::Brewing, rgb(90, 108, 129)),
    itm(373, 8266, "Potion of Slowness (Extended)", CreativeTab::Brewing, rgb(90, 108, 129)),
    itm(373, 16394, "Splash Potion of Slowness", CreativeTab::Brewing, rgb(90, 108, 129)),
    itm(373, 16458, "Splash Potion of Slowness (Extended)", CreativeTab::Brewing, rgb(90, 108, 129)),
    // Leaping (0x0B)
    itm(373, 8203, "Potion of Leaping", CreativeTab::Brewing, rgb(34, 255, 76)),
    itm(373, 8235, "Potion of Leaping II", CreativeTab::Brewing, rgb(34, 255, 76)),
    itm(373, 8267, "Potion of Leaping (Extended)", CreativeTab::Brewing, rgb(34, 255, 76)),
    itm(373, 16395, "Splash Potion of Leaping", CreativeTab::Brewing, rgb(34, 255, 76)),
    itm(373, 16427, "Splash Potion of Leaping II", CreativeTab::Brewing, rgb(34, 255, 76)),
    itm(373, 16459, "Splash Potion of Leaping (Extended)", CreativeTab::Brewing, rgb(34, 255, 76)),
    // Harming (0x0C)
    itm(373, 8204, "Potion of Harming", CreativeTab::Brewing, rgb(67, 10, 9)),
    itm(373, 8236, "Potion of Harming II", CreativeTab::Brewing, rgb(67, 10, 9)),
    itm(373, 16396, "Splash Potion of Harming", CreativeTab::Brewing, rgb(67, 10, 9)),
    itm(373, 16428, "Splash Potion of Harming II", CreativeTab::Brewing, rgb(67, 10, 9)),
    // Water Breathing (0x0D)
    itm(373, 8205, "Potion of Water Breathing", CreativeTab::Brewing, rgb(46, 82, 153)),
    itm(373, 8269, "Potion of Water Breathing (Extended)", CreativeTab::Brewing, rgb(46, 82, 153)),
    itm(373, 16397, "Splash Potion of Water Breathing", CreativeTab::Brewing, rgb(46, 82, 153)),
    itm(373, 16461, "Splash Potion of Water Breathing (Extended)", CreativeTab::Brewing, rgb(46, 82, 153)),
    // Invisibility (0x0E)
    itm(373, 8206, "Potion of Invisibility", CreativeTab::Brewing, rgb(127, 131, 146)),
    itm(373, 8270, "Potion of Invisibility (Extended)", CreativeTab::Brewing, rgb(127, 131, 146)),
    itm(373, 16398, "Splash Potion of Invisibility", CreativeTab::Brewing, rgb(127, 131, 146)),
    itm(373, 16462, "Splash Potion of Invisibility (Extended)", CreativeTab::Brewing, rgb(127, 131, 146)),
    // Brewing ingredients & apparatus
    itm(374, 0, "Glass Bottle", CreativeTab::Brewing, rgb(198, 218, 224)),
    itm(376, 0, "Fermented Spider Eye", CreativeTab::Brewing, rgb(124, 52, 66)),
    itm(377, 0, "Blaze Powder", CreativeTab::Brewing, rgb(246, 174, 34)),
    itm(378, 0, "Magma Cream", CreativeTab::Brewing, rgb(216, 118, 34)),
    itm(379, 0, "Brewing Stand", CreativeTab::Brewing, rgb(172, 158, 122)),
    itm(380, 0, "Cauldron", CreativeTab::Brewing, rgb(74, 74, 78)),
    itm(382, 0, "Glistering Melon", CreativeTab::Brewing, rgb(236, 174, 58)),
    itm(396, 0, "Golden Carrot", CreativeTab::Brewing, rgb(242, 198, 56)),
    itm(414, 0, "Rabbit's Foot", CreativeTab::Brewing, rgb(198, 166, 128)),

    // --- Materials ---
    itm(263, 0, "Coal", CreativeTab::Materials, rgb(36, 36, 38)),
    itm(263, 1, "Charcoal", CreativeTab::Materials, rgb(52, 46, 42)),
    itm(264, 0, "Diamond", CreativeTab::Materials, rgb(78, 232, 224)),
    itm(265, 0, "Iron Ingot", CreativeTab::Materials, rgb(216, 218, 222)),
    itm(266, 0, "Gold Ingot", CreativeTab::Materials, rgb(246, 216, 66)),
    itm(280, 0, "Stick", CreativeTab::Materials, rgb(138, 102, 54)),
    itm(281, 0, "Bowl", CreativeTab::Materials, rgb(146, 106, 58)),
    itm(287, 0, "String", CreativeTab::Materials, rgb(236, 236, 236)),
    itm(288, 0, "Feather", CreativeTab::Materials, rgb(242, 242, 246)),
    itm(289, 0, "Gunpowder", CreativeTab::Materials, rgb(104, 104, 104)),
    itm(295, 0, "Wheat Seeds", CreativeTab::Materials, rgb(132, 168, 66)),
    itm(296, 0, "Wheat", CreativeTab::Materials, rgb(216, 186, 86)),
    itm(318, 0, "Flint", CreativeTab::Materials, rgb(64, 64, 68)),
    itm(334, 0, "Leather", CreativeTab::Materials, rgb(164, 96, 56)),
    itm(336, 0, "Brick", CreativeTab::Materials, rgb(158, 92, 74)),
    itm(337, 0, "Clay", CreativeTab::Materials, rgb(162, 168, 180)),
    itm(338, 0, "Sugar Canes", CreativeTab::Materials, rgb(136, 198, 96)),
    itm(344, 0, "Egg", CreativeTab::Materials, rgb(226, 212, 178)),
    itm(348, 0, "Glowstone Dust", CreativeTab::Materials, rgb(242, 208, 72)),
    // All 16 Dyes (351:0..=15)
    itm(351, 0, "Ink Sac", CreativeTab::Materials, rgb(32, 32, 42)),
    itm(351, 1, "Rose Red", CreativeTab::Materials, rgb(161, 39, 34)),
    itm(351, 2, "Cactus Green", CreativeTab::Materials, rgb(84, 109, 27)),
    itm(351, 3, "Cocoa Beans", CreativeTab::Materials, rgb(114, 71, 40)),
    itm(351, 4, "Lapis Lazuli", CreativeTab::Materials, rgb(38, 76, 182)),
    itm(351, 5, "Purple Dye", CreativeTab::Materials, rgb(121, 42, 172)),
    itm(351, 6, "Cyan Dye", CreativeTab::Materials, rgb(21, 137, 145)),
    itm(351, 7, "Light Gray Dye", CreativeTab::Materials, rgb(153, 153, 153)),
    itm(351, 8, "Gray Dye", CreativeTab::Materials, rgb(76, 76, 76)),
    itm(351, 9, "Pink Dye", CreativeTab::Materials, rgb(242, 127, 165)),
    itm(351, 10, "Lime Dye", CreativeTab::Materials, rgb(127, 204, 25)),
    itm(351, 11, "Dandelion Yellow", CreativeTab::Materials, rgb(229, 229, 51)),
    itm(351, 12, "Light Blue Dye", CreativeTab::Materials, rgb(102, 153, 216)),
    itm(351, 13, "Magenta Dye", CreativeTab::Materials, rgb(178, 76, 216)),
    itm(351, 14, "Orange Dye", CreativeTab::Materials, rgb(216, 127, 51)),
    itm(351, 15, "Bone Meal", CreativeTab::Materials, rgb(238, 238, 232)),
    itm(353, 0, "Sugar", CreativeTab::Materials, rgb(246, 246, 248)),
    itm(361, 0, "Pumpkin Seeds", CreativeTab::Materials, rgb(218, 198, 126)),
    itm(362, 0, "Melon Seeds", CreativeTab::Materials, rgb(92, 82, 54)),
    itm(369, 0, "Blaze Rod", CreativeTab::Materials, rgb(246, 192, 44)),
    itm(371, 0, "Gold Nugget", CreativeTab::Materials, rgb(242, 212, 64)),
    itm(372, 0, "Nether Wart", CreativeTab::Materials, rgb(156, 36, 44)),
    itm(388, 0, "Emerald", CreativeTab::Materials, rgb(42, 214, 96)),
    itm(399, 0, "Nether Star", CreativeTab::Materials, rgb(236, 246, 255)),
    itm(405, 0, "Nether Brick", CreativeTab::Materials, rgb(68, 42, 48)),
    itm(406, 0, "Nether Quartz", CreativeTab::Materials, rgb(232, 224, 216)),
    itm(409, 0, "Prismarine Shard", CreativeTab::Materials, rgb(112, 178, 168)),
    itm(410, 0, "Prismarine Crystals", CreativeTab::Materials, rgb(172, 216, 208)),
    itm(415, 0, "Rabbit Hide", CreativeTab::Materials, rgb(198, 158, 114)),
];

/// Returns all catalog items belonging to `tab` (or filtered across all tabs when `tab == Search`).
pub fn creative_catalog_for_tab(
    tab: CreativeTab,
    search_query: &str,
) -> Vec<&'static CreativeCatalogItem> {
    match tab {
        CreativeTab::SurvivalInventory => Vec::new(),
        CreativeTab::Search => {
            let trimmed = search_query.trim().to_ascii_lowercase();
            if trimmed.is_empty() {
                CREATIVE_CATALOG.iter().collect()
            } else {
                let parsed_id = trimmed.parse::<u16>().ok();
                CREATIVE_CATALOG
                    .iter()
                    .filter(|item| {
                        item.name.to_ascii_lowercase().contains(&trimmed)
                            || item.tab.title().to_ascii_lowercase().contains(&trimmed)
                            || parsed_id == Some(item.item_id)
                            || item.enchantment.is_some_and(|(eid, lvl)| {
                                format_enchantment_line(eid, lvl)
                                    .is_some_and(|line| line.to_ascii_lowercase().contains(&trimmed))
                            })
                    })
                    .collect()
            }
        }
        other => CREATIVE_CATALOG
            .iter()
            .filter(|item| item.tab == other)
            .collect(),
    }
}

/// Interactive state for the vanilla 1.8.9 Creative Mode Inventory (`GuiContainerCreative`).
#[derive(Clone, Debug)]
pub struct CreativeInventoryState {
    pub active_tab: CreativeTab,
    /// Scrollbar position normalized to `0.0..=1.0`.
    pub scroll_ratio: f32,
    /// Active text filter used on [`CreativeTab::Search`].
    pub search_query: String,
    /// Whether the search input box currently has keyboard focus.
    pub search_focused: bool,
    /// Vanilla `GuiContainerCreative.clearSearch` (`field_147057_D`): clears `search_query` on the
    /// next typed character when the Search tab was entered via hotkey.
    pub clear_search_on_next_type: bool,
    /// Bottom 9-slot player hotbar (`0..9`).
    pub hotbar: [SlotItem; 9],
    /// Optional 45-slot survival inventory mirror shown on [`CreativeTab::SurvivalInventory`].
    pub survival_slots: Vec<SlotItem>,
    /// Optional real `BlockAtlas`/`ItemAtlas` icon overrides keyed by `(item_id, damage)`
    /// for all Creative catalog entries and tab button icons.
    pub icon_overrides: HashMap<(u16, u16), SlotItem>,
    /// Optional authentic vanilla `empty_armor_slot_*` (`helmet`, `chestplate`, `leggings`, `boots`)
    /// `ItemAtlas` UV rectangles rendered in empty armor slots `5..=8` on [`CreativeTab::SurvivalInventory`].
    pub empty_armor_uvs: Option<[[f32; 4]; 4]>,
}

impl Default for CreativeInventoryState {
    fn default() -> Self {
        Self {
            active_tab: CreativeTab::BuildingBlocks,
            scroll_ratio: 0.0,
            search_query: String::new(),
            search_focused: false,
            clear_search_on_next_type: false,
            hotbar: std::array::from_fn(|_| SlotItem::default()),
            survival_slots: vec![SlotItem::default(); 45],
            icon_overrides: HashMap::new(),
            empty_armor_uvs: None,
        }
    }
}

impl CreativeInventoryState {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Switches to `tab`, resetting scroll offset to top, clearing search query when entering
    /// `Search` (`GuiContainerCreative.java:382`), and focusing search on the `Search` tab.
    pub fn select_tab(&mut self, tab: CreativeTab) {
        self.active_tab = tab;
        self.scroll_ratio = 0.0;
        self.search_focused = tab == CreativeTab::Search;
        if tab == CreativeTab::Search {
            self.search_query.clear();
            self.clear_search_on_next_type = false;
        }
    }

    /// Clamps and sets the normalized scrollbar ratio (`0.0..=1.0`, NaN-safe).
    pub fn set_scroll_ratio(&mut self, ratio: f32) {
        self.scroll_ratio = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    /// Appends a printable character to the search filter and resets scroll to top.
    pub fn push_search_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        if self.clear_search_on_next_type {
            self.search_query.clear();
            self.clear_search_on_next_type = false;
        }
        if self.search_query.chars().count() >= CREATIVE_SEARCH_MAX_LEN {
            return;
        }
        self.search_query.push(ch);
        self.scroll_ratio = 0.0;
    }

    /// Deletes the last character from the search filter and resets scroll to top.
    pub fn backspace_search(&mut self) {
        if self.clear_search_on_next_type {
            self.search_query.clear();
            self.clear_search_on_next_type = false;
        } else {
            self.search_query.pop();
        }
        self.scroll_ratio = 0.0;
    }

    /// Clears the search filter string and resets scroll to top.
    pub fn clear_search(&mut self) {
        self.search_query.clear();
        self.clear_search_on_next_type = false;
        self.scroll_ratio = 0.0;
    }

    /// Clears all 9 hotbar slots (triggered by clicking the Trash / Destroy Item slot).
    pub fn clear_hotbar(&mut self) {
        for slot in &mut self.hotbar {
            *slot = SlotItem::default();
        }
    }

    /// Returns the active catalog list for `self.active_tab` and `self.search_query`.
    pub fn filtered_items(&self) -> Vec<&'static CreativeCatalogItem> {
        creative_catalog_for_tab(self.active_tab, &self.search_query)
    }

    /// Total number of 9-column rows in the current filtered catalog.
    pub fn total_rows(&self) -> usize {
        self.filtered_items().len().div_ceil(CREATIVE_GRID_COLS)
    }

    /// Maximum top-row scroll index (`0` when all items fit in 5 rows).
    pub fn max_scroll_rows(&self) -> usize {
        self.total_rows().saturating_sub(CREATIVE_GRID_ROWS)
    }

    /// Current top visible row index, matching vanilla `ContainerCreative.scrollTo`.
    pub fn top_row(&self) -> usize {
        let max_rows = self.max_scroll_rows();
        if max_rows == 0 || !self.scroll_ratio.is_finite() {
            return 0;
        }
        let clamped = self.scroll_ratio.clamp(0.0, 1.0);
        (((clamped * (max_rows as f32)) + 0.5).floor() as usize).min(max_rows)
    }

    /// Scrolls the catalog by `delta_rows` (positive scrolls down, negative scrolls up).
    pub fn scroll_by_rows(&mut self, delta_rows: i32) {
        let max_rows = self.max_scroll_rows();
        if max_rows == 0 {
            self.scroll_ratio = 0.0;
            return;
        }
        let next_row = (self.top_row() as i32 + delta_rows).clamp(0, max_rows as i32) as usize;
        self.scroll_ratio = (next_row as f32) / (max_rows as f32);
    }

    /// Resolves a [`CreativeCatalogItem`] into a [`SlotItem`], applying real `BlockAtlas` /
    /// `ItemAtlas` UVs from [`Self::icon_overrides`] when populated.
    pub fn resolve_catalog_item(&self, cat: &CreativeCatalogItem, count: u8) -> SlotItem {
        let mut item = cat.to_slot_item(count);
        if let Some(over) = self.icon_overrides.get(&(cat.item_id, cat.damage))
            && over.uv.is_some()
        {
            item.atlas = over.atlas;
            item.uv = over.uv;
            item.color = over.color;
            item.overlay_uv = over.overlay_uv;
            item.overlay_color = over.overlay_color;
        }
        item
    }

    /// Resolves the catalog item currently displayed in visible grid slot `0..45`.
    pub fn visible_item_at(&self, grid_slot: usize) -> Option<&'static CreativeCatalogItem> {
        if grid_slot >= CREATIVE_VISIBLE_SLOTS || self.active_tab == CreativeTab::SurvivalInventory
        {
            return None;
        }
        let items = self.filtered_items();
        let idx = self.top_row() * CREATIVE_GRID_COLS + grid_slot;
        items.get(idx).copied()
    }
}

/// Interactive click outcome returned by [`creative_click_at_with_origin`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CreativeClickAction {
    /// Clicked one of the 12 Creative tabs.
    SelectTab(CreativeTab),
    /// Clicked a populated item in the 9×5 scrollable catalog grid.
    PickCatalogItem { item_id: u16, damage: u16 },
    /// Clicked an empty cell (`0..45`) in the 9×5 scrollable catalog grid (deletes held cursor item).
    ClickEmptyCatalogSlot,
    /// Clicked outside the `195×136` Creative panel and outside all 12 tab hitboxes (drop cursor item).
    ClickOutside,
    /// Clicked one of the 9 bottom hotbar slots (`0..9`).
    ClickHotbarSlot(usize),
    /// Clicked the Trash / Destroy Item slot `(173, 112)` on [`CreativeTab::SurvivalInventory`].
    ClearHotbar,
    /// Clicked or dragged on the scrollbar track, yielding normalized scroll ratio `0.0..=1.0`.
    DragScrollbar(f32),
    /// Clicked the search text input box while on [`CreativeTab::Search`].
    FocusSearchBar,
    /// Clicked an armor (`5..=8`) or main inventory (`9..=35`) slot on [`CreativeTab::SurvivalInventory`].
    ClickSurvivalSlot(usize),
}

/// Returns `(gui_left, gui_top)` for the centered 195×136 `GuiContainerCreative` panel.
#[inline]
pub const fn creative_origin(res: ScaledResolution) -> (i32, i32) {
    (
        (res.scaled_width as i32 - CREATIVE_WIDTH) / 2,
        (res.scaled_height as i32 - CREATIVE_HEIGHT) / 2,
    )
}

/// Returns `(rel_x, rel_y, w, h)` relative to `(gui_left, gui_top)` for a Creative tab's
/// click/hover hitbox matching the drawn `tabs.png` tab geometry:
/// - Column 5 (rightmost: Search / Survival) is flush-right at `167` (`195 - 28`)
/// - Top row spans `y = -32..=0` (`h = 33`), bottom row spans `y = 136..=168` (`h = 33`).
#[inline]
pub const fn creative_tab_click_rect(tab: CreativeTab) -> (i32, i32, i32, i32) {
    let col = tab.column();
    let x = if col == 5 {
        CREATIVE_WIDTH - CREATIVE_TAB_WIDTH
    } else {
        col * (CREATIVE_TAB_WIDTH + 1)
    };
    let y = if tab.is_top_row() {
        -32
    } else {
        CREATIVE_HEIGHT
    };
    (x, y, CREATIVE_TAB_WIDTH, 33)
}

/// Returns `(rel_x, rel_y, w, h)` relative to `(gui_left, gui_top)` for a Creative tab's hit box.
///
/// Exact 1.8.9 `GuiContainerCreative`: 6 top tabs (`y = -28..0`) and 6 bottom tabs (`y = 136..164`),
/// with columns `0..=4` spaced by `29px` (`28px` wide + `1px` gap) and column `5` flush-right at `167`.
#[cfg(test)]
#[inline]
pub(super) const fn creative_tab_rect(tab: CreativeTab) -> (i32, i32, i32, i32) {
    let col = tab.column();
    let x = if col == 5 {
        CREATIVE_WIDTH - CREATIVE_TAB_WIDTH
    } else {
        col * (CREATIVE_TAB_WIDTH + 1)
    };
    let y = if tab.is_top_row() {
        -CREATIVE_TAB_HEIGHT
    } else {
        CREATIVE_HEIGHT
    };
    (x, y, CREATIVE_TAB_WIDTH, CREATIVE_TAB_HEIGHT)
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a 9×5 Creative catalog slot (`0..45`).
#[inline]
pub const fn creative_catalog_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < CREATIVE_VISIBLE_SLOTS {
        let row = (slot / CREATIVE_GRID_COLS) as i32;
        let col = (slot % CREATIVE_GRID_COLS) as i32;
        Some((9 + col * 18, 18 + row * 18))
    } else {
        None
    }
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a bottom Creative hotbar slot (`0..9`).
#[inline]
pub const fn creative_hotbar_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < 9 {
        Some((9 + (slot as i32) * 18, 112))
    } else {
        None
    }
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for the Creative Trash / Destroy Item slot.
#[inline]
pub const fn creative_trash_slot_pos() -> (i32, i32) {
    (173, 112)
}

/// Returns `(x, y, w, h)` relative to `(gui_left, gui_top)` for the Creative scrollbar track.
///
/// Exact vanilla 1.8.9 `GuiContainerCreative.java:420-423`: `(175, 18, 14, 112)`
/// (knob travel `112 - 17 = 95px` on all non-Survival tabs).
#[inline]
pub const fn creative_scrollbar_rect() -> (i32, i32, i32, i32) {
    (175, 18, 14, 112)
}

/// Smoothly updates `state.scroll_ratio` from physical display `mouse_y_px` while holding LMB
/// on the Creative scrollbar thumb, matching exact vanilla `GuiContainerCreative.drawScreen`.
pub fn creative_scrollbar_set_from_res_mouse_y(
    state: &mut CreativeInventoryState,
    res: ScaledResolution,
    mouse_y_px: f32,
) {
    if state.active_tab == CreativeTab::SurvivalInventory
        || state.max_scroll_rows() == 0
        || res.scale_factor == 0
        || !mouse_y_px.is_finite()
    {
        return;
    }
    let (_, gui_top) = creative_origin(res);
    let (_, sb_y, _, sb_h) = creative_scrollbar_rect();
    let mouse_gui_y = mouse_y_px / (res.scale_factor as f32);
    let track_top = (gui_top + sb_y) as f32;
    let travel = (sb_h - CREATIVE_SCROLL_THUMB_H).max(1) as f32;
    let ratio = ((mouse_gui_y - track_top - (CREATIVE_SCROLL_THUMB_H as f32) * 0.5) / travel)
        .clamp(0.0, 1.0);
    state.set_scroll_ratio(ratio);
}

/// Smoothly updates `state.scroll_ratio` from `(screen_w, screen_h, mouse_y)` while holding LMB
/// on the Creative scrollbar thumb. Works identically for both physical display coordinates (auto-scaled
/// via `calc_gui_scale(..., 0)`) and already-scaled GUI coordinates (`< 640×480` -> scale 1).
#[cfg(test)]
pub(super) fn creative_scrollbar_set_from_mouse_y(
    state: &mut CreativeInventoryState,
    screen_w: f32,
    screen_h: f32,
    mouse_y: f32,
) {
    if !screen_w.is_finite()
        || !screen_h.is_finite()
        || screen_w <= 0.0
        || screen_h <= 0.0
        || !mouse_y.is_finite()
    {
        return;
    }
    let res = calc_gui_scale(screen_w.round() as u32, screen_h.round() as u32, 0);
    creative_scrollbar_set_from_res_mouse_y(state, res, mouse_y);
}

/// Returns the full [`CreativeCatalogItem`] under display pixel `(mouse_x_px, mouse_y_px)` if
/// hovering a populated catalog grid cell (`0..45`), using an explicit `(gui_left, gui_top)` origin.
pub fn creative_catalog_item_at_with_origin(
    res: ScaledResolution,
    gui_left: i32,
    gui_top: i32,
    state: &CreativeInventoryState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<&'static CreativeCatalogItem> {
    if state.active_tab == CreativeTab::SurvivalInventory {
        return None;
    }
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let rel_x = mouse_gui_x - gui_left;
    let rel_y = mouse_gui_y - gui_top;
    for grid_slot in 0..CREATIVE_VISIBLE_SLOTS {
        if let Some((sx, sy)) = creative_catalog_slot_pos(grid_slot)
            && is_point_in_slot(rel_x, rel_y, sx, sy)
        {
            return state.visible_item_at(grid_slot);
        }
    }
    None
}

/// Returns `(x, y, w, h)` relative to `(gui_left, gui_top)` for the Creative Search input box
/// (`GuiContainerCreative.java:194`: `(82, 6, 89, fontRendererObj.FONT_HEIGHT = 9)`).
#[inline]
pub const fn creative_search_box_rect() -> (i32, i32, i32, i32) {
    (82, 6, 89, 9)
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a Survival-tab armor or main inv slot.
///
/// Matches `GuiContainerCreative.setCurrentCreativeTab` (`5..=8` armor, `9..=35` main inventory).
#[inline]
pub const fn creative_survival_slot_pos(slot: usize) -> Option<(i32, i32)> {
    match slot {
        5 => Some((9, 6)),
        6 => Some((9, 33)),
        7 => Some((63, 6)),
        8 => Some((63, 33)),
        9..=35 => {
            let rel = slot - 9;
            let row = (rel / 9) as i32;
            let col = (rel % 9) as i32;
            Some((9 + col * 18, 54 + row * 18))
        }
        _ => None,
    }
}

/// Hit-tests the 1.8.9 Creative Mode Inventory at display pixel `(mouse_x_px, mouse_y_px)`
/// using an explicit `(gui_left, gui_top)` origin.
pub fn creative_click_at_with_origin(
    res: ScaledResolution,
    gui_left: i32,
    gui_top: i32,
    state: &CreativeInventoryState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<CreativeClickAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let rel_x = mouse_gui_x - gui_left;
    let rel_y = mouse_gui_y - gui_top;

    // 1. All 12 top & bottom tabs (strictly outside main panel [0, 195) x [0, 136))
    for tab in CreativeTab::ALL {
        let (tx, ty, tw, th) = creative_tab_click_rect(tab);
        if point_in_rect(rel_x, rel_y, tx, ty, tw, th) {
            return Some(CreativeClickAction::SelectTab(tab));
        }
    }

    // 2. Outside the 195x136 panel AND outside all 12 tabs -> ClickOutside (drop cursor item)
    if rel_x < 0 || rel_y < 0 || rel_x >= CREATIVE_WIDTH || rel_y >= CREATIVE_HEIGHT {
        return Some(CreativeClickAction::ClickOutside);
    }

    // 3. Search input box (only active on Search tab)
    if state.active_tab == CreativeTab::Search {
        let (sx, sy, sw, sh) = creative_search_box_rect();
        if point_in_rect(rel_x, rel_y, sx, sy, sw, sh) {
            return Some(CreativeClickAction::FocusSearchBar);
        }
    }

    // 4. Bottom 9 hotbar slots
    for slot in 0..9 {
        if let Some((sx, sy)) = creative_hotbar_slot_pos(slot)
            && is_point_in_slot(rel_x, rel_y, sx, sy)
        {
            return Some(CreativeClickAction::ClickHotbarSlot(slot));
        }
    }

    // 5. Tab-specific interior: SurvivalInventory (Trash + Armor/Main Inv) vs Catalog + Scrollbar
    if state.active_tab == CreativeTab::SurvivalInventory {
        // Trash / Destroy Item slot exists exclusively on SurvivalInventory (`GuiContainerCreative.java:370`)
        let (trash_x, trash_y) = creative_trash_slot_pos();
        if is_point_in_slot(rel_x, rel_y, trash_x, trash_y) {
            return Some(CreativeClickAction::ClearHotbar);
        }
        for slot in 5..=35 {
            if let Some((sx, sy)) = creative_survival_slot_pos(slot)
                && is_point_in_slot(rel_x, rel_y, sx, sy)
            {
                return Some(CreativeClickAction::ClickSurvivalSlot(slot));
            }
        }
        return None;
    }

    // 6. Scrollbar track (175, 18, 14, 112) on scrollable non-Survival tabs
    let (sb_x, sb_y, sb_w, sb_h) = creative_scrollbar_rect();
    if state.max_scroll_rows() > 0 && point_in_rect(rel_x, rel_y, sb_x, sb_y, sb_w, sb_h) {
        let travel = (sb_h - CREATIVE_SCROLL_THUMB_H).max(1) as f32;
        let ratio = (((rel_y - sb_y) as f32 - (CREATIVE_SCROLL_THUMB_H as f32) * 0.5) / travel)
            .clamp(0.0, 1.0);
        return Some(CreativeClickAction::DragScrollbar(ratio));
    }

    // 7. 9x5 catalog grid (`0..45`): populated item -> PickCatalogItem, empty cell -> ClickEmptyCatalogSlot
    for grid_slot in 0..CREATIVE_VISIBLE_SLOTS {
        if let Some((sx, sy)) = creative_catalog_slot_pos(grid_slot)
            && is_point_in_slot(rel_x, rel_y, sx, sy)
        {
            return match state.visible_item_at(grid_slot) {
                Some(item) => Some(CreativeClickAction::PickCatalogItem {
                    item_id: item.item_id,
                    damage: item.damage,
                }),
                None => Some(CreativeClickAction::ClickEmptyCatalogSlot),
            };
        }
    }

    None
}

/// Hit-tests the 1.8.9 Creative Mode Inventory at display pixel `(mouse_x_px, mouse_y_px)`.
#[cfg(test)]
pub(super) fn creative_click_at(
    res: ScaledResolution,
    state: &CreativeInventoryState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<CreativeClickAction> {
    let (gui_left, gui_top) = creative_origin(res);
    creative_click_at_with_origin(res, gui_left, gui_top, state, mouse_x_px, mouse_y_px)
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiContainerCreative` draw batches.
#[cfg(test)]
pub(super) fn build_creative_screen(
    res: ScaledResolution,
    state: &CreativeInventoryState,
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
    time_secs: f64,
) -> ScreenDrawBatches {
    build_creative_screen_with_effects(
        res,
        state,
        cursor_item,
        mouse_x_px,
        mouse_y_px,
        time_secs,
        &[],
        false,
    )
    .0
}

/// Builds the centered creative inventory with:
/// - Potion effect cards rendered behind slots, cursor, and tooltips
/// - When `split_post_doll` is `true` (Survival tab with 3D Paper Doll), cursor item & tooltips
///   are returned in the second `Option<ScreenDrawBatches>` for Pass 6c (`post_doll_batches`).
#[allow(clippy::too_many_arguments)]
pub fn build_creative_screen_with_effects(
    res: ScaledResolution,
    state: &CreativeInventoryState,
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
    time_secs: f64,
    effects: &[ActiveEffectCard],
    split_post_doll: bool,
) -> (ScreenDrawBatches, Option<ScreenDrawBatches>) {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0 || res.display_height == 0 || res.scale_factor == 0 {
        return (out, None);
    }

    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = creative_origin(res);
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);

    // 1. Backdrop
    push_screen_backdrop(&mut out, res);

    // 1b. Potion effect cards drawn BEHIND tabs/panel/slots/cursor/tooltips
    if !effects.is_empty() {
        push_inventory_potion_cards(&mut out, res, gui_left, gui_top, effects);
    }

    // 2. Unselected tabs behind the main panel (exact `GuiContainerCreative.java:500-505` using `tabs.png`)
    for tab in CreativeTab::ALL {
        if tab != state.active_tab {
            draw_creative_tab(&mut out, state, gui_left, gui_top, tab, false, gui_scale);
        }
    }

    // 3. Main 195x136 vanilla panel PNG (`tab_items.png`, `tab_item_search.png`, or `tab_inventory.png`)
    let panel_tex = match state.active_tab {
        CreativeTab::Search => ScreenTexture::CreativeSearch,
        CreativeTab::SurvivalInventory => ScreenTexture::CreativeInventory,
        _ => ScreenTexture::CreativeItems,
    };
    push_scaled_textured_rect(
        out.batch_mut(panel_tex),
        gui_left,
        gui_top,
        CREATIVE_WIDTH,
        CREATIVE_HEIGHT,
        UV_CREATIVE_BG,
        WHITE,
        gui_scale,
    );

    // 4. Scrollbar knob on non-Survival tabs (`GuiContainerCreative.java:511-517` using `tabs.png`)
    if state.active_tab != CreativeTab::SurvivalInventory {
        let (sb_x, sb_y, _sb_w, sb_h) = creative_scrollbar_rect();
        let scrollable = state.max_scroll_rows() > 0;
        // Exact vanilla thumb travel: (var11 - var10 - 17) = 112 - 17 = 95px
        let thumb_travel = (sb_h - 17).max(0) as f32;
        let clamped_ratio = if scrollable && state.scroll_ratio.is_finite() {
            state.scroll_ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let thumb_y = sb_y + (thumb_travel * clamped_ratio) as i32;
        let knob_uv = if scrollable {
            UV_CREATIVE_SCROLL_ENABLED
        } else {
            UV_CREATIVE_SCROLL_DISABLED
        };
        push_scaled_textured_rect(
            out.batch_mut(ScreenTexture::CreativeTabs),
            gui_left + sb_x,
            gui_top + thumb_y,
            CREATIVE_SCROLL_THUMB_W,
            CREATIVE_SCROLL_THUMB_H,
            knob_uv,
            WHITE,
            gui_scale,
        );
    }

    // 5. Selected tab on top, seamlessly merged into the panel border (`GuiContainerCreative.java:519`)
    draw_creative_tab(&mut out, state, gui_left, gui_top, state.active_tab, true, gui_scale);

    // 6. Tab header label & optional Search text inside `tab_item_search.png`'s recessed box
    if state.active_tab != CreativeTab::SurvivalInventory {
        let tab_title = state.active_tab.localized_title();
        push_screen_text(
            &mut out,
            ((gui_left + 8) as f32) * gui_scale,
            ((gui_top + 6) as f32) * gui_scale,
            gui_scale,
            &tab_title,
            CONTAINER_LABEL_COLOR,
            false,
        );
    }

    if state.active_tab == CreativeTab::Search {
        let (bx, by, bw, bh) = creative_search_box_rect();
        draw_text_input_overlay(
            &mut out,
            gui_left + bx,
            gui_top + by,
            bw,
            bh,
            &state.search_query,
            "",
            true,
            state.search_focused,
            time_secs,
            gui_scale,
        );
    }

    // 7. Slot contents & hover detection (all slot frames come from the vanilla PNG!)
    let mut tooltip_lines: Option<Vec<String>> = None;
    let mut hovered_rect: Option<(i32, i32)> = None;

    if state.active_tab == CreativeTab::SurvivalInventory {
        let armor_positions = [
            creative_survival_slot_pos(5).unwrap(),
            creative_survival_slot_pos(6).unwrap(),
            creative_survival_slot_pos(7).unwrap(),
            creative_survival_slot_pos(8).unwrap(),
        ];
        crate::screens::push_empty_armor_icons(
            &mut out,
            gui_left,
            gui_top,
            &armor_positions,
            &state.survival_slots,
            state.empty_armor_uvs,
            gui_scale,
        );
        let mut slot_positions = Vec::with_capacity(31);
        let mut slot_items = Vec::with_capacity(31);
        for slot in 5..=35 {
            if let Some(pos) = creative_survival_slot_pos(slot) {
                slot_positions.push(pos);
                slot_items.push(state.survival_slots.get(slot).cloned().unwrap_or_default());
            }
        }
        draw_items_in_slots(&mut out, gui_left, gui_top, &slot_positions, &slot_items, gui_scale);

        if let Some((mouse_gui_x, mouse_gui_y)) = mouse_gui {
            let rel_x = mouse_gui_x - gui_left;
            let rel_y = mouse_gui_y - gui_top;
            for (idx, &(sx, sy)) in slot_positions.iter().enumerate() {
                if is_point_in_slot(rel_x, rel_y, sx, sy) {
                    hovered_rect = Some((sx, sy));
                    if !slot_items[idx].is_empty() {
                        tooltip_lines = Some(item_tooltip_lines(&slot_items[idx]));
                    }
                    break;
                }
            }
        }
    } else {
        // 9x5 catalog slots with real BlockAtlas / ItemAtlas icons via `state.icon_overrides`
        let filtered = state.filtered_items();
        let top_row = state.top_row();
        let mut positions = Vec::with_capacity(CREATIVE_VISIBLE_SLOTS);
        let mut items = Vec::with_capacity(CREATIVE_VISIBLE_SLOTS);

        for grid_slot in 0..CREATIVE_VISIBLE_SLOTS {
            if let Some(pos) = creative_catalog_slot_pos(grid_slot) {
                positions.push(pos);
                let item = filtered
                    .get(top_row * CREATIVE_GRID_COLS + grid_slot)
                    .map(|cat| state.resolve_catalog_item(cat, 1))
                    .unwrap_or_default();
                items.push(item);
            }
        }
        draw_items_in_slots(&mut out, gui_left, gui_top, &positions, &items, gui_scale);

        if let Some((mouse_gui_x, mouse_gui_y)) = mouse_gui {
            let rel_x = mouse_gui_x - gui_left;
            let rel_y = mouse_gui_y - gui_top;
            for (idx, &(sx, sy)) in positions.iter().enumerate() {
                if is_point_in_slot(rel_x, rel_y, sx, sy) {
                    hovered_rect = Some((sx, sy));
                    if !items[idx].is_empty() {
                        let mut lines = item_tooltip_lines(&items[idx]);
                        if state.active_tab == CreativeTab::Search
                            && let Some(cat) = filtered.get(top_row * CREATIVE_GRID_COLS + idx)
                        {
                            // Exact `GuiContainerCreative.java:458-488`: bold blue tab category on line 2
                            lines.insert(1, format!("§l§9{}", cat.tab.localized_title()));
                        }
                        tooltip_lines = Some(lines);
                    }
                    break;
                }
            }
        }
    }

    // 8. Bottom 9 hotbar slots
    let mut hotbar_positions = Vec::with_capacity(9);
    for slot in 0..9 {
        if let Some(pos) = creative_hotbar_slot_pos(slot) {
            hotbar_positions.push(pos);
        }
    }
    draw_items_in_slots(&mut out, gui_left, gui_top, &hotbar_positions, &state.hotbar, gui_scale);

    // Trash / Destroy Item slot position (painted into the vanilla GUI PNG on Survival tab)
    let (trash_x, trash_y) = creative_trash_slot_pos();

    // Check hotbar, trash, and tab hovers
    let mut always_show_tooltip = false;
    if let Some((mouse_gui_x, mouse_gui_y)) = mouse_gui {
        let rel_x = mouse_gui_x - gui_left;
        let rel_y = mouse_gui_y - gui_top;
        if hovered_rect.is_none() {
            for (idx, &(sx, sy)) in hotbar_positions.iter().enumerate() {
                if is_point_in_slot(rel_x, rel_y, sx, sy) {
                    hovered_rect = Some((sx, sy));
                    if !state.hotbar[idx].is_empty() {
                        tooltip_lines = Some(item_tooltip_lines(&state.hotbar[idx]));
                    }
                    break;
                }
            }
        }
        if state.active_tab == CreativeTab::SurvivalInventory
            && hovered_rect.is_none()
            && is_point_in_slot(rel_x, rel_y, trash_x, trash_y)
        {
            hovered_rect = Some((trash_x, trash_y));
            tooltip_lines = Some(vec![tr("inventory.binSlot", "Destroy Item").into_owned()]);
            always_show_tooltip = true;
        }
        if tooltip_lines.is_none() {
            for tab in CreativeTab::ALL {
                let (tx, ty, tw, th) = creative_tab_click_rect(tab);
                if point_in_rect(rel_x, rel_y, tx, ty, tw, th) {
                    tooltip_lines = Some(vec![tab.localized_title().into_owned()]);
                    always_show_tooltip = true;
                    break;
                }
            }
        }
    }

    // 9. Hovered slot highlight
    if let Some((hx, hy)) = hovered_rect {
        push_scaled_rect(
            out.batch_mut(ScreenTexture::Solid),
            gui_left + hx,
            gui_top + hy,
            16,
            16,
            SLOT_HOVER_COLOR,
            gui_scale,
        );
    }

    // 10. Cursor item & tooltip (GuiContainerCreative.java:417, 424-451: Trash & Tab tooltips stay visible even when holding cursor item)
    if split_post_doll {
        out.prune_empty();
        let mut post_doll = ScreenDrawBatches::new();
        if let Some(cursor) = cursor_item
            && !cursor.is_empty()
            && let Some((mouse_gui_x, mouse_gui_y)) = mouse_gui
        {
            draw_single_item_with_glint(&mut post_doll, mouse_gui_x - 8, mouse_gui_y - 8, cursor, gui_scale);
            if always_show_tooltip && let Some(lines) = tooltip_lines.as_deref() {
                push_vanilla_tooltip(&mut post_doll, res, lines, mouse_gui_x, mouse_gui_y);
            }
        } else if let (Some(lines), Some((mouse_gui_x, mouse_gui_y))) = (tooltip_lines.as_deref(), mouse_gui) {
            push_vanilla_tooltip(&mut post_doll, res, lines, mouse_gui_x, mouse_gui_y);
        }
        post_doll.prune_empty();
        let post_opt = if post_doll.batches.is_empty() {
            None
        } else {
            Some(post_doll)
        };
        return (out, post_opt);
    }

    draw_cursor_and_tooltip(&mut out, res, cursor_item, tooltip_lines.as_deref(), mouse_gui);
    if always_show_tooltip
        && cursor_item.is_some_and(|item| !item.is_empty())
        && let (Some(lines), Some((mouse_gui_x, mouse_gui_y))) = (tooltip_lines.as_deref(), mouse_gui)
    {
        push_vanilla_tooltip(&mut out, res, lines, mouse_gui_x, mouse_gui_y);
    }

    out.prune_empty();
    (out, None)
}

fn draw_creative_tab(
    out: &mut ScreenDrawBatches,
    state: &CreativeInventoryState,
    gui_left: i32,
    gui_top: i32,
    tab: CreativeTab,
    selected: bool,
    gui_scale: f32,
) {
    // Exact `GuiContainerCreative.func_147051_a` (`tabs.png`, 256x256):
    // u = col * 28, v = (selected ? 32 : 0) + (top ? 0 : 64), size = 28x32.
    let col = tab.column();
    let is_top = tab.is_top_row();
    let u = (col as u32) * 28;
    let v = (if selected { 32 } else { 0 }) + (if is_top { 0 } else { 64 });

    let gx = gui_left
        + if col == 5 {
            CREATIVE_WIDTH - CREATIVE_TAB_WIDTH
        } else {
            col * (CREATIVE_TAB_WIDTH + 1)
        };
    let gy = if is_top {
        gui_top - 28
    } else {
        gui_top + CREATIVE_HEIGHT - 4
    };

    push_scaled_textured_rect(
        out.batch_mut(ScreenTexture::CreativeTabs),
        gx,
        gy,
        28,
        32,
        sprite_uv(u, v, 28, 32),
        WHITE,
        gui_scale,
    );

    // Exact vanilla tab icon offset (`GuiContainerCreative.java:598-599`):
    // icon_x = tab_x + 6, icon_y = tab_y + 8 + (top ? 1 : -1)
    let icon_x = gx + 6;
    let icon_y = gy + 8 + if is_top { 1 } else { -1 };

    let icon_key = tab.icon_item_id_damage();
    if let Some(icon) = state.icon_overrides.get(&icon_key)
        && let Some(uv) = icon.uv
    {
        let batch = out.batch_mut(icon.atlas.screen_texture());
        push_scaled_textured_rect(batch, icon_x, icon_y, 16, 16, uv, icon.color, gui_scale);
        if let Some(ouv) = icon.overlay_uv {
            push_scaled_textured_rect(batch, icon_x, icon_y, 16, 16, ouv, icon.overlay_color, gui_scale);
        }
        if icon.has_glint {
            push_item_glint_textured(batch, icon_x, icon_y, uv, gui_scale);
            if let Some(ouv) = icon.overlay_uv {
                push_item_glint_textured(batch, icon_x, icon_y, ouv, gui_scale);
            }
        }
    }
}
