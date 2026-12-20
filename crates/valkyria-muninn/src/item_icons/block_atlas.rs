//! Build the isometric block icon atlas when the resource pack changes.

use super::colormaps::*;
use valkyria_assets::{
    BlockAtlas, VanillaAssets, VanillaMobTextures,
    block_icons::{BlockIconAtlas, BlockIconEntry, BlockIconShape, build_block_icon_atlas_from_models},
    extra_textures::BiomeColormaps,
};
use valkyria_core::Face;
use valkyria_ui::containers_ui::CREATIVE_CATALOG;
use valkyria_world::{BlockShape, TintKind, block_props, face_texture_and_tint};

/// Returns the isometric 3D icon shape for a vanilla 1.8.9 block ID (`1..=197`),
/// or `None` for blocks rendered as flat 2D sprites in vanilla 1.8.9 GUI slots.
pub(super) fn block_icon_shape_for(block_id: u16) -> Option<BlockIconShape> {
    if block_id == 0 || block_id > 197 {
        return None;
    }
    // Flat 2D GUI blocks in vanilla 1.8.9 (`models/item/*.json` using `builtin/generated`):
    if matches!(
        block_id,
        6 // saplings
        | 8..=11 // water/lava
        | 26 // bed
        | 27 | 28 | 66 | 157 // rails
        | 30 // web
        | 31 | 32 | 37..=40 | 175 // tall grass, deadbush, flowers, mushrooms, double plants
        | 50 | 75 | 76 // torches
        | 51 // fire
        | 55 // redstone wire
        | 59 | 104 | 105 | 115 | 141 | 142 // crops
        | 63 | 68 // signs
        | 64 | 71 | 193..=197 // doors
        | 65 // ladder
        | 69 // lever
        | 83 // sugarcane
        | 90 | 119 // portals
        | 92 // cake
        | 93 | 94 | 149 | 150 // repeater/comparator
        | 101 | 102 | 160 // iron bars, glass panes
        | 106 | 111 // vines, lily pad
        | 117 | 118 // brewing stand, cauldron
        | 131 | 132 // tripwire
        | 140 // flower pot
        | 144 // skull
        | 154 // hopper
        | 166 // barrier
        | 176 | 177 // banners
    ) {
        return None;
    }
    match block_id {
        44 | 126 | 182 => Some(BlockIconShape::Slab),
        53 | 67 | 108 | 109 | 114 | 128 | 134..=136 | 156 | 163 | 164 | 180 => Some(BlockIconShape::Stairs),
        70 | 72 | 78 | 147 | 148 | 171 => Some(BlockIconShape::ThinPlate),
        116 => Some(BlockIconShape::EnchantingTable),
        81 => Some(BlockIconShape::Cactus),
        54 | 130 | 146 => Some(BlockIconShape::Chest),
        77 | 143 => Some(BlockIconShape::Button),
        85 | 113 | 188..=192 => Some(BlockIconShape::Fence),
        139 => Some(BlockIconShape::Wall),
        _ => {
            let props = block_props(block_id << 4);
            match props.shape {
                BlockShape::Empty | BlockShape::Cross | BlockShape::Torch => None,
                BlockShape::SlabBottom => Some(BlockIconShape::Slab),
                _ => Some(BlockIconShape::Cube),
            }
        }
    }
}

fn tint_rgb_for_kind(block_id: u16, meta: u16, kind: TintKind, colormaps: Option<&BiomeColormaps>) -> [f32; 3] {
    match kind {
        TintKind::None => [1.0, 1.0, 1.0],
        TintKind::Grass => colormaps.map(|cm| cm.sample_grass(0.5, 1.0)).unwrap_or_else(active_grass_tint_rgb),
        TintKind::Foliage => {
            if block_id == 18 && (meta & 3) == 1 {
                [SPRUCE_FOLIAGE_TINT[0], SPRUCE_FOLIAGE_TINT[1], SPRUCE_FOLIAGE_TINT[2]]
            } else if block_id == 18 && (meta & 3) == 2 {
                [BIRCH_FOLIAGE_TINT[0], BIRCH_FOLIAGE_TINT[1], BIRCH_FOLIAGE_TINT[2]]
            } else if block_id == 111 {
                [LILY_PAD_ITEM_TINT[0], LILY_PAD_ITEM_TINT[1], LILY_PAD_ITEM_TINT[2]]
            } else {
                colormaps.map(|cm| cm.sample_foliage(0.5, 1.0)).unwrap_or_else(active_foliage_tint_rgb)
            }
        }
        TintKind::Water => [WATER_TINT[0], WATER_TINT[1], WATER_TINT[2]],
    }
}

/// Pre-renders all 3D vanilla 1.8.9 blocks (full cubes, slabs, stairs, fences, walls, carpets,
/// end portal frame, enchanting table, cactus, chests, buttons, and real mob-texture skulls)
/// into a single GPU-ready isometric 3D icon atlas using real vanilla JSON `IBakedModel` geometry.
pub fn build_vanilla_block_icon_atlas(
    assets: &mut VanillaAssets,
    block_atlas: &BlockAtlas,
    mob_textures: Option<&VanillaMobTextures>,
) -> BlockIconAtlas {
    let mut keys: Vec<(u16, u16)> = Vec::with_capacity(280);
    for cat in CREATIVE_CATALOG {
        if block_icon_shape_for(cat.item_id).is_some() && !keys.contains(&(cat.item_id, cat.damage)) {
            keys.push((cat.item_id, cat.damage));
        }
    }
    for id in 1u16..=197 {
        if block_icon_shape_for(id).is_some() && !keys.contains(&(id, 0)) {
            keys.push((id, 0));
        }
    }
    // Common metadata variants (stone 1..6, dirt 1..2, planks 1..5, logs 1..3, leaves 1..3, wool/glass/clay/carpet 1..15)
    for &(id, max_m) in &[
        (1u16, 6u16),
        (3, 2),
        (5, 5),
        (12, 1),
        (17, 3),
        (18, 3),
        (19, 1),
        (24, 2),
        (35, 15),
        (44, 7),
        (95, 15),
        (98, 3),
        (126, 5),
        (139, 1),
        (145, 2),
        (155, 2),
        (159, 15),
        (161, 1),
        (162, 1),
        (168, 2),
        (171, 15),
        (179, 2),
    ] {
        for m in 0..=max_m {
            if !keys.contains(&(id, m)) {
                keys.push((id, m));
            }
        }
    }

    let active_cm = active_biome_colormaps().unwrap_or_else(|| BiomeColormaps::load(assets));
    let mut entries: Vec<BlockIconEntry<'static>> = Vec::with_capacity(keys.len());
    for (id, dmg) in keys {
        let Some(shape) = block_icon_shape_for(id) else {
            continue;
        };
        let bstate = (id << 4) | (dmg & 0x0F);
        let (top_tex, top_tint_kind) = face_texture_and_tint(bstate, Face::Up);
        let (left_tex, left_tint_kind) = face_texture_and_tint(bstate, Face::South);
        let (right_tex, _) = face_texture_and_tint(bstate, Face::East);
        let top_tint = tint_rgb_for_kind(id, dmg, top_tint_kind, Some(&active_cm));
        let side_tint = tint_rgb_for_kind(id, dmg, left_tint_kind, Some(&active_cm));
        let (side_overlay_tex, side_overlay_tint) = if id == 2 {
            (Some("grass_side_overlay"), active_cm.sample_grass(0.5, 1.0))
        } else {
            (None, [1.0, 1.0, 1.0])
        };
        entries.push(BlockIconEntry {
            item_id: id,
            damage: dmg,
            shape,
            top_tex,
            left_tex,
            right_tex,
            side_overlay_tex,
            top_tint,
            side_tint,
            side_overlay_tint,
        });
    }

    build_block_icon_atlas_from_models(assets, block_atlas, mob_textures, &entries)
}
