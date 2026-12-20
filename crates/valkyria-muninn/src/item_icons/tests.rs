use std::path::Path;

use valkyria_assets::{
    MISSING_TEXTURE_NAME, VanillaAssets, block_icons::banner_icon_key, extra_textures::BiomeColormaps,
};
use valkyria_nbt::item_name;
use valkyria_ui::containers_ui::{CREATIVE_CATALOG, CreativeInventoryState, CreativeTab};

use super::*;
use super::{
    block_atlas::block_icon_shape_for, mapping::LEATHER_DEFAULT_TINT, tooltip::potion_effect_name_and_bad,
    visual::lookup_iso_block_icon,
};

fn load_vanilla_atlases() -> Option<(BlockAtlas, BlockAtlas, BlockIconAtlas)> {
    let jar_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    if !jar_path.exists() {
        return None;
    }
    let mut assets = VanillaAssets::open(&jar_path).expect("open client.zip");
    let block_atlas = assets.build_block_atlas().expect("build block atlas");
    let item_atlas = assets.build_item_atlas().expect("build item atlas");
    let mob_textures = assets.load_mob_textures().ok();
    let iso_atlas = build_vanilla_block_icon_atlas(&mut assets, &block_atlas, mob_textures.as_ref());
    Some((block_atlas, item_atlas, iso_atlas))
}

#[test]
fn malformed_potion_overrides_still_suppress_damage_based_effects() {
    use valkyria_nbt::{NbtCompound, NbtTag};
    let mut tag = NbtCompound::new();
    tag.insert("CustomPotionEffects", NbtTag::List(vec![NbtTag::Compound(NbtCompound::new())]));
    let stack = ItemStack { item_id: 373, count: 1, damage: 0, nbt: Some(tag) };
    assert!(stack_has_glint(&stack));
    assert_eq!(build_default_tooltip_lore_ex(&stack, false), vec!["§7No Effects"]);
    let speed = ItemStack { damage: 8194, ..stack };
    assert_eq!(build_default_tooltip_lore_ex(&speed, false), vec!["§7No Effects"]);
}

#[test]
fn slot_layers_match_catalog_hotbar_and_in_world_rendering() {
    let Some((blocks, items, icons)) = load_vanilla_atlases() else {
        return;
    };
    for atlas in [Some(&icons), None] {
        for (id, damage) in [(1, 0), (298, 4), (373, 8194), (383, 50), (397, 2), (425, 5)] {
            let stack = ItemStack::new(id, 1, damage);
            let slot = to_slot_item(&stack, &blocks, &items, atlas);
            let catalog = resolve_catalog_slot_item(id, damage, &blocks, &items, atlas);
            let hotbar = to_hotbar_slot(&stack, &blocks, &items, atlas);
            let visual = resolve_item_visual_uv(&stack, &blocks, &items, atlas);
            for entry in [&slot, &catalog] {
                assert_eq!(
                    (entry.atlas, entry.uv.unwrap(), entry.color, entry.overlay_uv, entry.overlay_color),
                    visual,
                    "item {id}:{damage}"
                );
            }
            assert_eq!(hotbar.uv, slot.uv);
            assert_eq!(hotbar.color, slot.color);
            assert_eq!(hotbar.overlay_uv, slot.overlay_uv);
            assert_eq!(hotbar.overlay_color, slot.overlay_color);
            assert_eq!(hotbar.durability_frac, slot.durability_frac);
            assert_eq!(hotbar.has_glint, slot.has_glint);
            assert_eq!(catalog.durability_frac, None);
        }
    }
}

fn assert_real_tile(
    label: &str,
    item_id: i16,
    damage: i16,
    block_atlas: &BlockAtlas,
    item_atlas: &BlockAtlas,
    iso_atlas: &BlockIconAtlas,
) {
    let (atlas_kind, tex_name, _color) = resolve_icon_spec(item_id, damage);
    if atlas_kind == ItemIconAtlas::BlockIcons {
        assert!(
            lookup_iso_block_icon(Some(iso_atlas), item_id, damage).is_some(),
            "{label} ({item_id}:{damage}) mapped to BlockIcons '{tex_name}' but missing from BlockIconAtlas"
        );
        let slot = resolve_catalog_slot_item(item_id, damage, block_atlas, item_atlas, Some(iso_atlas));
        assert_eq!(slot.atlas, ItemIconAtlas::BlockIcons, "{label} ({item_id}:{damage}) must resolve to 3D BlockIcons");
        assert!(slot.uv.is_some());
        return;
    }
    let tile = match atlas_kind {
        ItemIconAtlas::Blocks | ItemIconAtlas::BlockIcons => block_atlas.get_opt(tex_name),
        ItemIconAtlas::Items => item_atlas.get_opt(tex_name),
    };
    let tile = tile.unwrap_or_else(|| {
        panic!("{label} ({item_id}:{damage}) mapped to missing texture '{tex_name}' in {atlas_kind:?}")
    });
    assert!(tile.tile_index > 0, "{label} ({item_id}:{damage}) resolved to __missing__ tile 0");
    assert_ne!(tex_name, MISSING_TEXTURE_NAME);

    let slot = resolve_catalog_slot_item(item_id, damage, block_atlas, item_atlas, Some(iso_atlas));
    assert!(slot.uv.is_some(), "{label} ({item_id}:{damage}) produced None UV (colored-square fallback!)");
    if slot.atlas != ItemIconAtlas::BlockIcons {
        let missing_uv = match slot.atlas {
            ItemIconAtlas::Blocks | ItemIconAtlas::BlockIcons => {
                let m = block_atlas.get(MISSING_TEXTURE_NAME);
                [m.u0, m.v0, m.u1, m.v1]
            }
            ItemIconAtlas::Items => {
                let m = item_atlas.get(MISSING_TEXTURE_NAME);
                [m.u0, m.v0, m.u1, m.v1]
            }
        };
        assert_ne!(slot.uv.unwrap(), missing_uv, "{label} ({item_id}:{damage}) UV matched __missing__ checkerboard!");
    }
}

#[test]
fn every_creative_catalog_and_tab_icon_resolves_to_real_client_zip_tile() {
    let Some((block_atlas, item_atlas, iso_atlas)) = load_vanilla_atlases() else {
        eprintln!("skipping client.zip atlas test: client.zip not found");
        return;
    };

    assert!(CREATIVE_CATALOG.len() >= 250, "expected complete Creative catalog, got {}", CREATIVE_CATALOG.len());

    for cat in CREATIVE_CATALOG {
        assert_real_tile(cat.name, cat.item_id as i16, cat.damage as i16, &block_atlas, &item_atlas, &iso_atlas);
    }

    for tab in CreativeTab::ALL {
        let (id, dmg) = tab.icon_item_id_damage();
        assert_real_tile(tab.title(), id as i16, dmg as i16, &block_atlas, &item_atlas, &iso_atlas);
    }

    let mut creative = CreativeInventoryState::default();
    populate_creative_icon_overrides(&mut creative, &block_atlas, &item_atlas, Some(&iso_atlas));
    for ach in valkyria_ui::achievements_and_stats::VANILLA_189_ACHIEVEMENTS {
        let slot = creative
            .icon_overrides
            .get(&ach.icon)
            .unwrap_or_else(|| panic!("missing achievement icon {:?} ({})", ach.icon, ach.key));
        assert!(slot.uv.is_some(), "achievement {} ({:?}) fell back to fake swatch!", ach.key, ach.icon);
    }

    let mut state = CreativeInventoryState::default();
    populate_creative_icon_overrides(&mut state, &block_atlas, &item_atlas, Some(&iso_atlas));
    for cat in CREATIVE_CATALOG {
        assert!(
            state.icon_overrides.contains_key(&(cat.item_id, cat.damage)),
            "missing icon_override for {} ({}:{})",
            cat.name,
            cat.item_id,
            cat.damage
        );
    }

    // Verify 3D isometric blocks + 3D chests/skulls + 2-layer potions/eggs/leather/banners/firework star
    let grass = state.icon_overrides.get(&(2, 0)).expect("grass icon");
    assert_eq!(grass.atlas, ItemIconAtlas::BlockIcons);
    assert!(grass.lore.is_empty());

    for chest_id in [54i16, 130, 146] {
        let (atlas_kind, tex_name, _) = resolve_icon_spec(chest_id, 0);
        assert_eq!(atlas_kind, ItemIconAtlas::BlockIcons);
        assert_ne!(tex_name, "planks_oak");
        assert_ne!(tex_name, "obsidian");
    }
    for skull_dmg in 0..=4 {
        let (atlas_kind, tex_name, _) = resolve_icon_spec(397, skull_dmg);
        assert_eq!(atlas_kind, ItemIconAtlas::BlockIcons);
        assert_ne!(tex_name, "dispenser_front_horizontal", "skull must never use dispenser texture");
        assert_ne!(tex_name, "soul_sand");
        assert_ne!(tex_name, "wool_colored_green");
        let skull = resolve_catalog_slot_item(397, skull_dmg, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert_eq!(skull.atlas, ItemIconAtlas::BlockIcons, "skull 397:{skull_dmg} must use 3D BlockIcons");
    }

    for banner_dmg in 0..=15 {
        let (atlas_kind, tex_name, _) = resolve_icon_spec(425, banner_dmg);
        assert_eq!(atlas_kind, ItemIconAtlas::BlockIcons);
        assert_eq!(tex_name, banner_icon_key(banner_dmg as u16));
        let banner = resolve_catalog_slot_item(425, banner_dmg, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert_eq!(
            banner.atlas,
            ItemIconAtlas::BlockIcons,
            "banner 425:{banner_dmg} must use 3D upright ModelBanner BlockIcons"
        );
        assert_eq!(banner.color, WHITE);
        assert!(
            banner.overlay_uv.is_none(),
            "3D ModelBanner icon already bakes dye color and must not draw 2D banner_overlay"
        );
    }

    let leather = resolve_catalog_slot_item(299, 0, &block_atlas, &item_atlas, Some(&iso_atlas));
    assert_eq!(leather.color, LEATHER_DEFAULT_TINT);
    assert!(leather.overlay_uv.is_some(), "leather armor must render overlay layer");

    let fw_star = resolve_catalog_slot_item(402, 0, &block_atlas, &item_atlas, Some(&iso_atlas));
    assert!(fw_star.overlay_uv.is_some(), "firework star must render overlay layer");

    let potion = resolve_catalog_slot_item(373, 16421, &block_atlas, &item_atlas, Some(&iso_atlas));
    assert!(potion.overlay_uv.is_some(), "splash potion must render 2-layer glass over liquid");
    assert_eq!(potion.overlay_color, WHITE);
    assert!(potion.has_glint, "non-water potion must have enchantment glint");

    let water = resolve_catalog_slot_item(373, 0, &block_atlas, &item_atlas, Some(&iso_atlas));
    assert!(!water.has_glint, "water bottle must not have glint");

    assert!(item_has_glint(384, 0, false));
    assert!(item_has_glint(387, 0, false));
    assert!(item_has_glint(322, 1, false));
    assert!(!item_has_glint(322, 0, false));
    assert!(item_has_glint(399, 0, false));
    assert!(item_has_glint(403, 0, false));
    assert!(item_has_glint(373, 8193, false));
    assert!(!item_has_glint(373, 0, false));
    // Vanilla 1.8.9: Awkward (16), Thick (32), Mundane (64), Extended Mundane (8192) have NO glint!
    assert!(!item_has_glint(373, 16, false));
    assert!(!item_has_glint(373, 32, false));
    assert!(!item_has_glint(373, 64, false));
    assert!(!item_has_glint(373, 8192, false));
    assert!(!item_has_glint(373, 7, false));
    assert!(!item_has_glint(373, 15, false));
    assert!(item_has_glint(276, 0, true));

    let egg = resolve_catalog_slot_item(383, 50, &block_atlas, &item_atlas, Some(&iso_atlas));
    assert!(egg.overlay_uv.is_some(), "spawn egg must render 2-layer spots");
}

#[test]
fn every_vanilla_189_block_item_and_subtype_resolves_to_real_client_zip_tile() {
    let Some((block_atlas, item_atlas, iso_atlas)) = load_vanilla_atlases() else {
        eprintln!("skipping client.zip full 1.8.9 coverage test: client.zip not found");
        return;
    };

    // All 197 vanilla 1.8.9 blocks (1..=197) + key damage subtypes
    for id in 1i16..=197 {
        assert_real_tile(item_name(id), id, 0, &block_atlas, &item_atlas, &iso_atlas);
    }
    for dmg in 0..=6 {
        assert_real_tile("stone_variant", 1, dmg, &block_atlas, &item_atlas, &iso_atlas);
    }
    for dmg in 0..=5 {
        assert_real_tile("planks", 5, dmg, &block_atlas, &item_atlas, &iso_atlas);
        assert_real_tile("sapling", 6, dmg, &block_atlas, &item_atlas, &iso_atlas);
        assert_real_tile("double_plant", 175, dmg, &block_atlas, &item_atlas, &iso_atlas);
    }
    for dmg in 0..=3 {
        assert_real_tile("log", 17, dmg, &block_atlas, &item_atlas, &iso_atlas);
        assert_real_tile("leaves", 18, dmg, &block_atlas, &item_atlas, &iso_atlas);
    }
    for dmg in 0..=15 {
        assert_real_tile("wool", 35, dmg, &block_atlas, &item_atlas, &iso_atlas);
        assert_real_tile("stained_glass", 95, dmg, &block_atlas, &item_atlas, &iso_atlas);
        assert_real_tile("stained_clay", 159, dmg, &block_atlas, &item_atlas, &iso_atlas);
        assert_real_tile("stained_glass_pane", 160, dmg, &block_atlas, &item_atlas, &iso_atlas);
        assert_real_tile("carpet", 171, dmg, &block_atlas, &item_atlas, &iso_atlas);
    }
    for dmg in 0..=8 {
        assert_real_tile("red_flower", 38, dmg, &block_atlas, &item_atlas, &iso_atlas);
    }

    // All vanilla 1.8.9 items (256..=425, 427..=431) and all 12 music discs (2256..=2267)
    for id in (256i16..=425).chain(427..=431).chain(2256..=2267) {
        assert_real_tile(item_name(id), id, 0, &block_atlas, &item_atlas, &iso_atlas);
    }

    // Item damage subtypes: coal/charcoal, golden apples, fish, cooked fish, all 16 dyes,
    // drinkable & splash potions, spawn eggs, skulls, banners
    assert_real_tile("charcoal", 263, 1, &block_atlas, &item_atlas, &iso_atlas);
    assert_real_tile("enchanted_golden_apple", 322, 1, &block_atlas, &item_atlas, &iso_atlas);
    for dmg in 0..=3 {
        assert_real_tile("raw_fish", 349, dmg, &block_atlas, &item_atlas, &iso_atlas);
    }
    for dmg in 0..=1 {
        assert_real_tile("cooked_fish", 350, dmg, &block_atlas, &item_atlas, &iso_atlas);
    }
    for dmg in 0..=15 {
        assert_real_tile("dye", 351, dmg, &block_atlas, &item_atlas, &iso_atlas);
        assert_real_tile("banner", 425, dmg, &block_atlas, &item_atlas, &iso_atlas);
    }
    for dmg in [0, 8193, 8194, 8197, 8201, 16421, 16418, 16428] {
        assert_real_tile("potion", 373, dmg, &block_atlas, &item_atlas, &iso_atlas);
    }
    for mob_id in
        [50, 51, 52, 54, 55, 56, 57, 58, 59, 60, 61, 62, 65, 66, 67, 68, 90, 91, 92, 93, 94, 95, 96, 98, 100, 101, 120]
    {
        assert_real_tile("spawn_egg", 383, mob_id, &block_atlas, &item_atlas, &iso_atlas);
    }
    for dmg in 0..=4 {
        assert_real_tile("skull", 397, dmg, &block_atlas, &item_atlas, &iso_atlas);
    }
}

#[test]
fn vanilla_firework_rarity_and_potion_tooltips_use_ui_formatters() {
    // Rarity via `resolve_item_rarity`
    let notch_apple = ItemStack { item_id: 322, count: 1, damage: 1, nbt: None };
    assert!(format_vanilla_tooltip_title(&notch_apple).starts_with("§d"));
    let golden_apple = ItemStack { item_id: 322, count: 1, damage: 0, nbt: None };
    assert!(format_vanilla_tooltip_title(&golden_apple).starts_with("§b"));

    // Potion name via `potion_display_name`
    assert_eq!(potion_effect_name_and_bad(1), ("Speed", false));
    assert_eq!(potion_effect_name_and_bad(19), ("Poison", true));

    // Firework Rocket (`401`) & Firework Star (`402`) via `format_firework_explosion_lines`
    let mut exp = valkyria_nbt::NbtCompound::new();
    exp.insert("Type", valkyria_nbt::NbtTag::Byte(2)); // Star-shaped
    exp.insert("Colors", valkyria_nbt::NbtTag::IntArray(vec![11_743_532])); // Red
    exp.insert("FadeColors", valkyria_nbt::NbtTag::IntArray(vec![15_790_320])); // White
    exp.insert("Trail", valkyria_nbt::NbtTag::Byte(1));
    exp.insert("Flicker", valkyria_nbt::NbtTag::Byte(1));

    let mut fw = valkyria_nbt::NbtCompound::new();
    fw.insert("Flight", valkyria_nbt::NbtTag::Byte(2));
    fw.insert("Explosions", valkyria_nbt::NbtTag::List(vec![valkyria_nbt::NbtTag::Compound(exp.clone())]));
    let mut rocket_nbt = valkyria_nbt::NbtCompound::new();
    rocket_nbt.insert("Fireworks", valkyria_nbt::NbtTag::Compound(fw));
    let rocket = ItemStack { item_id: 401, count: 1, damage: 0, nbt: Some(rocket_nbt) };
    let rocket_lore = build_default_tooltip_lore_ex(&rocket, false);
    assert_eq!(
        rocket_lore,
        vec!["§7Flight Duration: 2", "§7Star-shaped", "§7  Red", "§7  Fade to White", "§7  Trail", "§7  Twinkle",]
    );

    let mut star_nbt = valkyria_nbt::NbtCompound::new();
    star_nbt.insert("Explosion", valkyria_nbt::NbtTag::Compound(exp));
    let star = ItemStack { item_id: 402, count: 1, damage: 0, nbt: Some(star_nbt) };
    let star_lore = build_default_tooltip_lore_ex(&star, false);
    assert_eq!(star_lore, vec!["§7Star-shaped", "§7Red", "§7Fade to White", "§7Trail", "§7Twinkle",]);
}

#[test]
fn wave5a_vanilla_189_runtime_tooltips_and_barrier_hopper_icons() {
    // 1. Potion "When Applied:" attribute modifiers (Speed, Speed II, Slowness, Strength, Weakness, Health Boost)
    let speed_pot = ItemStack { item_id: 373, count: 1, damage: 8194, nbt: None };
    assert_eq!(
        build_default_tooltip_lore_ex(&speed_pot, false),
        vec!["§7Speed (3:00)", "", "§5When Applied:", "§9+20% Speed"]
    );

    let speed2_pot = ItemStack { item_id: 373, count: 1, damage: 8226, nbt: None };
    assert_eq!(
        build_default_tooltip_lore_ex(&speed2_pot, false),
        vec!["§7Speed II (1:30)", "", "§5When Applied:", "§9+40% Speed"]
    );

    let slow_pot = ItemStack { item_id: 373, count: 1, damage: 8202, nbt: None };
    assert_eq!(
        build_default_tooltip_lore_ex(&slow_pot, false),
        vec!["§cSlowness (1:30)", "", "§5When Applied:", "§c-15% Speed"]
    );

    let str_pot = ItemStack { item_id: 373, count: 1, damage: 8201, nbt: None };
    assert_eq!(
        build_default_tooltip_lore_ex(&str_pot, false),
        vec!["§7Strength (3:00)", "", "§5When Applied:", "§9+130% Attack Damage"]
    );

    let weak_pot = ItemStack { item_id: 373, count: 1, damage: 8200, nbt: None };
    assert_eq!(
        build_default_tooltip_lore_ex(&weak_pot, false),
        vec!["§cWeakness (1:30)", "", "§5When Applied:", "§c-0.5 Attack Damage"]
    );

    // CustomPotionEffects Health Boost II (+8 Max Health) + HideFlags & 32 suppression
    let mut hb_eff = valkyria_nbt::NbtCompound::new();
    hb_eff.insert("Id", valkyria_nbt::NbtTag::Byte(21));
    hb_eff.insert("Amplifier", valkyria_nbt::NbtTag::Byte(1));
    hb_eff.insert("Duration", valkyria_nbt::NbtTag::Int(1200));
    let mut hb_nbt = valkyria_nbt::NbtCompound::new();
    hb_nbt.insert("CustomPotionEffects", valkyria_nbt::NbtTag::List(vec![valkyria_nbt::NbtTag::Compound(hb_eff)]));
    let hb_pot = ItemStack { item_id: 373, count: 1, damage: 8192, nbt: Some(hb_nbt.clone()) };
    assert_eq!(
        build_default_tooltip_lore_ex(&hb_pot, false),
        vec!["§7Health Boost II (1:00)", "", "§5When Applied:", "§9+8 Max Health"]
    );
    hb_nbt.insert("HideFlags", valkyria_nbt::NbtTag::Int(32));
    let hb_hidden = ItemStack { item_id: 373, count: 1, damage: 8192, nbt: Some(hb_nbt) };
    assert!(build_default_tooltip_lore_ex(&hb_hidden, false).is_empty());

    // 2. Written Book (`387`): title, author, generations 0..=3, HideFlags & 32
    for (generation, expected) in
        [(0, "§7Original"), (1, "§7Copy of original"), (2, "§7Copy of a copy"), (3, "§7Tattered")]
    {
        let mut book_nbt = valkyria_nbt::NbtCompound::new();
        book_nbt.insert("title", valkyria_nbt::NbtTag::String("Chronicle".to_owned()));
        book_nbt.insert("author", valkyria_nbt::NbtTag::String("Notch".to_owned()));
        book_nbt.insert("generation", valkyria_nbt::NbtTag::Int(generation));
        let book = ItemStack { item_id: 387, count: 1, damage: 0, nbt: Some(book_nbt) };
        assert_eq!(format_vanilla_tooltip_title(&book), "§fChronicle");
        assert_eq!(build_default_tooltip_lore_ex(&book, false), vec!["§7by Notch", expected]);
    }

    // 3. All 12 Music Discs (`2256..=2267`): Rare §b + "§7C418 - <track>", HideFlags & 32
    let expected_tracks =
        ["13", "cat", "blocks", "chirp", "far", "mall", "mellohi", "stal", "strad", "ward", "11", "wait"];
    for (offset, track) in expected_tracks.iter().enumerate() {
        let disc = ItemStack { item_id: 2256 + offset as i16, count: 1, damage: 0, nbt: None };
        assert!(format_vanilla_tooltip_title(&disc).starts_with("§b"));
        assert_eq!(build_default_tooltip_lore_ex(&disc, false), vec![format!("§7C418 - {track}")]);
    }
    let mut hidden_disc_nbt = valkyria_nbt::NbtCompound::new();
    hidden_disc_nbt.insert("HideFlags", valkyria_nbt::NbtTag::Int(32));
    let hidden_disc = ItemStack { item_id: 2257, count: 1, damage: 0, nbt: Some(hidden_disc_nbt) };
    assert!(build_default_tooltip_lore_ex(&hidden_disc, false).is_empty());

    // 4. CanDestroy (`HideFlags & 8`) & CanPlaceOn (`HideFlags & 16`)
    let mut can_nbt = valkyria_nbt::NbtCompound::new();
    can_nbt.insert(
        "CanDestroy",
        valkyria_nbt::NbtTag::List(vec![
            valkyria_nbt::NbtTag::String("minecraft:stone".to_owned()),
            valkyria_nbt::NbtTag::String("bogus:invalid".to_owned()),
        ]),
    );
    can_nbt.insert(
        "CanPlaceOn",
        valkyria_nbt::NbtTag::List(vec![valkyria_nbt::NbtTag::String("minecraft:gold_block".to_owned())]),
    );
    let can_item = ItemStack { item_id: 1, count: 1, damage: 0, nbt: Some(can_nbt.clone()) };
    assert_eq!(
        build_default_tooltip_lore_ex(&can_item, false),
        vec!["", "§7Can break:", "§8Stone", "§8missingno", "", "§7Can be placed on:", "§8Block of Gold",]
    );
    can_nbt.insert("HideFlags", valkyria_nbt::NbtTag::Int(8 | 16));
    let can_hidden = ItemStack { item_id: 1, count: 1, damage: 0, nbt: Some(can_nbt) };
    assert!(build_default_tooltip_lore_ex(&can_hidden, false).is_empty());

    // 5. Custom AttributeModifiers NBT (replaces default weapon damage, respects HideFlags & 2)
    let mut attr_plus = valkyria_nbt::NbtCompound::new();
    attr_plus.insert("AttributeName", valkyria_nbt::NbtTag::String("generic.movementSpeed".to_owned()));
    attr_plus.insert("Amount", valkyria_nbt::NbtTag::Double(0.25));
    attr_plus.insert("Operation", valkyria_nbt::NbtTag::Int(1));
    let mut attr_minus = valkyria_nbt::NbtCompound::new();
    attr_minus.insert("AttributeName", valkyria_nbt::NbtTag::String("generic.maxHealth".to_owned()));
    attr_minus.insert("Amount", valkyria_nbt::NbtTag::Double(-2.0));
    attr_minus.insert("Operation", valkyria_nbt::NbtTag::Int(0));
    let mut attr_nbt = valkyria_nbt::NbtCompound::new();
    attr_nbt.insert(
        "AttributeModifiers",
        valkyria_nbt::NbtTag::List(vec![
            valkyria_nbt::NbtTag::Compound(attr_plus),
            valkyria_nbt::NbtTag::Compound(attr_minus),
        ]),
    );
    let custom_sword = ItemStack { item_id: 276, count: 1, damage: 0, nbt: Some(attr_nbt.clone()) };
    assert_eq!(build_default_tooltip_lore_ex(&custom_sword, false), vec!["", "§9+25% Speed", "§c-2 Max Health"]);
    attr_nbt.insert("HideFlags", valkyria_nbt::NbtTag::Int(2));
    let hidden_attr_sword = ItemStack { item_id: 276, count: 1, damage: 0, nbt: Some(attr_nbt) };
    assert!(build_default_tooltip_lore_ex(&hidden_attr_sword, false).is_empty());

    // 6. item_has_subtypes (`ItemStack.java:459-463`)
    for subtype_id in [1, 5, 17, 35, 44, 126, 263, 322, 351, 358, 373, 383, 397, 425] {
        assert!(item_has_subtypes(subtype_id), "id {subtype_id} must have subtypes");
    }
    for non_subtype_id in [256, 259, 261, 267, 276, 278, 298, 310, 346, 359, 387, 403, 2256] {
        assert!(!item_has_subtypes(non_subtype_id), "id {non_subtype_id} must NOT have subtypes");
    }

    // 7. Dragon Egg rarity (`§d`) & Barrier (166) / Hopper (154) item icon check
    let dragon_egg = ItemStack { item_id: 122, count: 1, damage: 0, nbt: None };
    assert_eq!(format_vanilla_tooltip_title(&dragon_egg), "§dDragon Egg");

    assert!(block_icon_shape_for(154).is_none());
    assert!(block_icon_shape_for(166).is_none());
    assert_eq!(resolve_icon_spec(154, 0), (ItemIconAtlas::Items, "hopper", WHITE));
    assert_eq!(resolve_icon_spec(166, 0), (ItemIconAtlas::Items, "barrier", WHITE));

    // 8. End-to-end F3+H & Creative catalog verification when client.zip is present
    if let Some((block_atlas, item_atlas, iso_atlas)) = load_vanilla_atlases() {
        // Renamed damaged Diamond Sword under F3+H: `§r` before ` (`, NO `/50`
        let mut disp = valkyria_nbt::NbtCompound::new();
        disp.insert("Name", valkyria_nbt::NbtTag::String("Excalibur".to_owned()));
        let mut sword_nbt = valkyria_nbt::NbtCompound::new();
        sword_nbt.insert("display", valkyria_nbt::NbtTag::Compound(disp));
        let renamed_sword = ItemStack { item_id: 276, count: 1, damage: 50, nbt: Some(sword_nbt) };
        let sword_slot = to_slot_item_with_advanced(&renamed_sword, &block_atlas, &item_atlas, Some(&iso_atlas), true);
        assert_eq!(sword_slot.display_name, "§f§oExcalibur§r (#0276)");
        assert!(sword_slot.lore.contains(&"§7Durability: 1511 / 1561".to_owned()));

        // Subtype item (Red Wool 35:14) under F3+H includes `/14`
        let red_wool = ItemStack { item_id: 35, count: 1, damage: 14, nbt: None };
        let wool_slot = to_slot_item_with_advanced(&red_wool, &block_atlas, &item_atlas, Some(&iso_atlas), true);
        assert_eq!(wool_slot.display_name, "§fRed Wool§r (#0035/14)");

        // Filled Map (358:7): `!advanced` appends `#7`, `advanced` shows `(#0358/7)` + `Unknown map`
        let map = ItemStack { item_id: 358, count: 1, damage: 7, nbt: None };
        let map_normal = to_slot_item_with_advanced(&map, &block_atlas, &item_atlas, Some(&iso_atlas), false);
        assert_eq!(map_normal.display_name, "§fMap§r #7");
        let map_adv = to_slot_item_with_advanced(&map, &block_atlas, &item_atlas, Some(&iso_atlas), true);
        assert_eq!(map_adv.display_name, "§fMap§r (#0358/7)");
        assert!(map_adv.lore.contains(&"§7Unknown map".to_owned()));

        // Creative catalog rarity + lore (`resolve_catalog_slot_item`)
        let gapple = resolve_catalog_slot_item(322, 0, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert!(gapple.display_name.starts_with("§b"));
        let egapple = resolve_catalog_slot_item(322, 1, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert!(egapple.display_name.starts_with("§d"));
        let ebook = resolve_catalog_slot_item(403, 0, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert!(ebook.display_name.starts_with("§e"));
        let nstar = resolve_catalog_slot_item(399, 0, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert!(nstar.display_name.starts_with("§e"));
        let beacon = resolve_catalog_slot_item(138, 0, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert!(beacon.display_name.starts_with("§b"));
        let degg = resolve_catalog_slot_item(122, 0, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert!(degg.display_name.starts_with("§d"));
        let disc_cat = resolve_catalog_slot_item(2257, 0, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert!(disc_cat.display_name.starts_with("§b"));
        assert_eq!(disc_cat.lore, vec!["§7C418 - cat"]);
        let cat_speed = resolve_catalog_slot_item(373, 8194, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert_eq!(cat_speed.lore, vec!["§7Speed (3:00)", "", "§5When Applied:", "§9+20% Speed"]);

        // Barrier (166) and Hopper (154) resolve cleanly to ItemAtlas tiles
        let hopper = resolve_catalog_slot_item(154, 0, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert_eq!(hopper.atlas, ItemIconAtlas::Items);
        assert!(hopper.uv.is_some());
        let barrier = resolve_catalog_slot_item(166, 0, &block_atlas, &item_atlas, Some(&iso_atlas));
        assert_eq!(barrier.atlas, ItemIconAtlas::Items);
        assert!(barrier.uv.is_some());
    }
}

#[test]
fn wave10_active_pack_biome_colormaps_drive_item_icon_tints_and_lily_pad_constants() {
    struct ColormapGuard(Option<BiomeColormaps>);
    impl Drop for ColormapGuard {
        fn drop(&mut self) {
            set_active_biome_colormaps(self.0.take());
        }
    }
    let _guard = ColormapGuard(active_biome_colormaps());

    // Solid custom resource-pack colormaps: bright magenta grass, cyan foliage
    let mut grass_rgba = vec![0u8; 256 * 256 * 4];
    let mut foliage_rgba = vec![0u8; 256 * 256 * 4];
    for px in grass_rgba.chunks_exact_mut(4) {
        px.copy_from_slice(&[204, 51, 153, 255]);
    }
    for px in foliage_rgba.chunks_exact_mut(4) {
        px.copy_from_slice(&[34, 187, 221, 255]);
    }
    let custom_cm = BiomeColormaps {
        grass: valkyria_assets::RgbaTexture { width: 256, height: 256, rgba: grass_rgba },
        foliage: valkyria_assets::RgbaTexture { width: 256, height: 256, rgba: foliage_rgba },
        missing_entries: Vec::new(),
    };
    set_active_biome_colormaps(Some(custom_cm));

    // Tall grass (31:1) and Double tall grass (175:2) sample active pack grass.png (0.5, 1.0)
    let (_, _, tall_grass_tint) = resolve_icon_spec(31, 1);
    assert!((tall_grass_tint[0] - 204.0 / 255.0).abs() < 1e-4);
    assert!((tall_grass_tint[1] - 51.0 / 255.0).abs() < 1e-4);
    assert!((tall_grass_tint[2] - 153.0 / 255.0).abs() < 1e-4);

    let (_, _, double_grass_tint) = resolve_icon_spec(175, 2);
    assert!((double_grass_tint[0] - 204.0 / 255.0).abs() < 1e-4);

    // Oak leaves (18:0) sample active pack foliage.png (0.5, 1.0)
    let (_, _, oak_tint) = resolve_icon_spec(18, 0);
    assert!((oak_tint[0] - 34.0 / 255.0).abs() < 1e-4);
    assert!((oak_tint[1] - 187.0 / 255.0).abs() < 1e-4);
    assert!((oak_tint[2] - 221.0 / 255.0).abs() < 1e-4);

    // Spruce (0x619961) and Birch (0x80A755) keep vanilla ColorizerFoliage constants
    let (_, _, spruce_tint) = resolve_icon_spec(18, 1);
    assert!((spruce_tint[0] - 0x61 as f32 / 255.0).abs() < 1e-4);
    let (_, _, birch_tint) = resolve_icon_spec(18, 2);
    assert!((birch_tint[0] - 0x80 as f32 / 255.0).abs() < 1e-4);

    // Lily Pad item icon = 0x71C35C (BlockLilyPad.getRenderColor), world tint = 0x208030
    let (_, _, lily_tint) = resolve_icon_spec(111, 0);
    assert!((lily_tint[0] - 0x71 as f32 / 255.0).abs() < 1e-4);
    assert!((lily_tint[1] - 0xC3 as f32 / 255.0).abs() < 1e-4);
    assert!((lily_tint[2] - 0x5C as f32 / 255.0).abs() < 1e-4);
    assert!((LILY_PAD_WORLD_TINT_RGB[0] - 0x20 as f32 / 255.0).abs() < 1e-4);
    assert!((LILY_PAD_WORLD_TINT_RGB[1] - 0x80 as f32 / 255.0).abs() < 1e-4);
    assert!((LILY_PAD_WORLD_TINT_RGB[2] - 0x30 as f32 / 255.0).abs() < 1e-4);
}
