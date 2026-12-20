use super::*;

#[test]
fn mipmap_generator_builds_4_alpha_weighted_levels_and_frame_input_defaults() {
    let base = vec![255u8; 16 * 16 * 4];
    let mips = generate_rgba_mipmaps(16, 16, &base, 4);
    assert_eq!(mips.len(), 4);
    assert_eq!((mips[0].0, mips[0].1), (16, 16));
    assert_eq!((mips[1].0, mips[1].1), (8, 8));
    assert_eq!((mips[2].0, mips[2].1), (4, 4));
    assert_eq!((mips[3].0, mips[3].1), (2, 2));

    let input = FrameInput::default();
    assert!(!input.left_click_released);
    assert!(!input.right_click_released);
    assert!(!input.middle_mouse_down);
    assert!(!input.middle_click_released);
}

#[test]
fn rebuild_atlases_from_empty_resource_packs_reloads_vanilla_archive_cleanly() {
    if find_vanilla_archive_path().is_some() {
        let (blocks, items, _) = rebuild_atlases_from_resource_packs(&[])
            .expect("empty resource pack list must always reload vanilla client.zip cleanly");
        assert!(blocks.width >= 16 && blocks.height >= 16 && !blocks.tiles.is_empty());
        assert!(items.width >= 16 && items.height >= 16 && !items.tiles.is_empty());
        // Run a second reload with empty list to verify enable -> disable -> enable idempotence
        let (blocks2, items2, _) = rebuild_atlases_from_resource_packs(&[])
            .expect("repeated empty resource pack reload must succeed");
        assert_eq!(blocks.tiles.len(), blocks2.tiles.len());
        assert_eq!(items.tiles.len(), items2.tiles.len());
    }
}

#[test]
fn horse_entity_textures_mipmaps_and_frame_extras_options() {
    let horse_variants = [
        ExtraEntityTexture::HorseWhite,
        ExtraEntityTexture::HorseCreamy,
        ExtraEntityTexture::HorseChestnut,
        ExtraEntityTexture::HorseBrown,
        ExtraEntityTexture::HorseBlack,
        ExtraEntityTexture::HorseGray,
        ExtraEntityTexture::HorseDarkBrown,
        ExtraEntityTexture::HorseDonkey,
        ExtraEntityTexture::HorseMule,
        ExtraEntityTexture::HorseZombie,
        ExtraEntityTexture::HorseSkeleton,
        ExtraEntityTexture::HorseMarkingsWhite,
        ExtraEntityTexture::HorseMarkingsWhitefield,
        ExtraEntityTexture::HorseMarkingsWhitedots,
        ExtraEntityTexture::HorseMarkingsBlackdots,
        ExtraEntityTexture::HorseArmorIron,
        ExtraEntityTexture::HorseArmorGold,
        ExtraEntityTexture::HorseArmorDiamond,
    ];
    let dummy_atlas = BlockAtlas {
        width: 16,
        height: 16,
        tile_size: 16,
        grid_cols: 1,
        rgba: vec![255u8; 16 * 16 * 4],
        tiles: HashMap::new(),
    };
    let resources = fallback_render_resources(dummy_atlas, fallback_gui_textures());
    let mut archive = try_open_vanilla_archive();
    for variant in horse_variants {
        assert!(ExtraEntityTexture::ALL.contains(&variant));
        assert!(variant.vanilla_asset_path().contains("entity/horse/"));
        let tex = resolve_extra_entity_texture(variant, &resources, &mut archive);
        assert!(tex.width >= 16 && tex.height >= 16);
        assert_eq!(tex.rgba.len(), (tex.width * tex.height * 4) as usize);
    }
    assert!(ExtraEntityTexture::HorseMarkingsWhite.is_translucent_layer());
    assert!(ExtraEntityTexture::HorseMarkingsWhitefield.is_translucent_layer());
    assert!(ExtraEntityTexture::HorseMarkingsWhitedots.is_translucent_layer());
    assert!(ExtraEntityTexture::HorseMarkingsBlackdots.is_translucent_layer());
    assert!(!ExtraEntityTexture::HorseBrown.is_translucent_layer());
    assert!(!ExtraEntityTexture::HorseArmorDiamond.is_translucent_layer());

    assert_eq!(compute_block_mip_count(0), 1);
    assert_eq!(compute_block_mip_count(1), 2);
    assert_eq!(compute_block_mip_count(4), 5);
    assert_eq!(compute_block_mip_count(8), 5);

    let extras = FrameExtras::default();
    assert_eq!(extras.mipmap_levels, None);
    assert_eq!(extras.max_fps, None);
    assert!(!extras.clouds_off);
    assert_eq!(extras.block_alternatives, None);
    assert_eq!(extras.main_menu_panorama_timer, None);
}

#[test]
fn gamma_mipmaps_enchanted_batches_cached_maps_and_map_icons_match_189() {
    // 1. Gamma-2.2 mipmap blending (`TextureUtil.java:81-130`):
    //    2 white + 2 black opaque texels -> ~186 (not linear 127).
    let checker = vec![
        255, 255, 255, 255, 0, 0, 0, 255, // row 0
        0, 0, 0, 255, 255, 255, 255, 255, // row 1
    ];
    let (w, h, out) = downsample_rgba_2x2(2, 2, &checker);
    assert_eq!((w, h), (1, 1));
    assert!(out[0] >= 184 && out[0] <= 188, "expected gamma-2.2 ~186, got {}", out[0]);
    assert_eq!(out[3], 255);

    //    3 transparent + 1 low-alpha texel -> blended alpha < 96 snapped to 0.
    let sparse = vec![
        0, 0, 0, 0, 0, 0, 0, 0, // row 0
        0, 0, 0, 0, 200, 200, 200, 100, // row 1
    ];
    let (_, _, sparse_out) = downsample_rgba_2x2(2, 2, &sparse);
    assert_eq!(sparse_out[3], 0, "blended alpha < 96 must snap to 0");

    // 1b. Partially-transparent leaf 2×2 block (2 opaque green + 2 transparent holes):
    //     RGB must keep full leaf brightness (140, not darkened ~102!) while alpha stays >= 96!
    let leaf_2x2 = vec![
        40, 140, 50, 255, 0, 0, 0, 0, // row 0
        0, 0, 0, 0, 40, 140, 50, 255, // row 1
    ];
    let (_, _, leaf_mip) = downsample_rgba_2x2(2, 2, &leaf_2x2);
    assert!(
        (leaf_mip[0] as i32 - 40).abs() <= 1
            && (leaf_mip[1] as i32 - 140).abs() <= 1
            && (leaf_mip[2] as i32 - 50).abs() <= 1,
        "leaf mipmap RGB must not darken when adjacent texels are transparent: got {:?}",
        leaf_mip
    );
    assert!(
        leaf_mip[3] >= 180,
        "50%-coverage leaf mipmap alpha must stay well above 0.5 cutout threshold: got {}",
        leaf_mip[3]
    );

    // 1c. Transparent RGB bleed fills (0,0,0,0) holes with neighbor leaf color while keeping a=0.
    let mut bleed_tile = leaf_2x2.clone();
    bleed_transparent_tile_rgb(2, 2, &mut bleed_tile);
    assert_eq!(&bleed_tile[4..8], &[40, 140, 50, 0]);
    assert_eq!(&bleed_tile[8..12], &[40, 140, 50, 0]);

    // 2. LitEntityBatch::with_enchanted & armor detection.
    let armor = LitEntityBatch::opaque(
        EntityBatchTexture::Extra(ExtraEntityTexture::ArmorDiamond1),
        Vec::new(),
        Vec::new(),
        0,
        15,
    )
    .with_enchanted(true);
    assert!(armor.enchanted);
    assert!(is_armor_batch_texture(armor.texture));

    let item = LitEntityBatch::opaque(
        EntityBatchTexture::Extra(ExtraEntityTexture::ItemAtlas),
        Vec::new(),
        Vec::new(),
        0,
        15,
    );
    assert!(!item.enchanted);
    assert!(!is_armor_batch_texture(item.texture));

    // 3. CachedFilledMap, MapIcons, and FrameExtras defaults.
    let map_tex = EntityBatchTexture::CachedFilledMap(42);
    assert_eq!(map_tex, EntityBatchTexture::CachedFilledMap(42));
    assert_eq!(
        ExtraEntityTexture::MapIcons.vanilla_asset_path(),
        "assets/minecraft/textures/map/map_icons.png"
    );
    let extras = FrameExtras::default();
    assert!(extras.keyed_map_uploads.is_empty());
    assert!(extras.keyed_cape_uploads.is_empty());
    assert!(extras.keyed_ui_icon_uploads.is_empty());
    assert_eq!(extras.first_person_map_id, None);
    assert!(extras.paper_doll_lit_batches.is_empty());
}

#[test]
fn zero_fake_texture_resolution_vignette_alpha_and_dynamic_caches() {
    let solid = |r: u8, g: u8, b: u8, w: u32, h: u32| RgbaTexture {
        width: w,
        height: h,
        rgba: [r, g, b, 255].repeat((w * h) as usize),
    };

    let mut resources = fallback_render_resources(
        BlockAtlas {
            width: 16,
            height: 16,
            tile_size: 16,
            grid_cols: 1,
            rgba: vec![255u8; 16 * 16 * 4],
            tiles: HashMap::new(),
        },
        fallback_gui_textures(),
    );
    resources.mob_variants = Some(MobVariantTextures {
        zombie_pigman: solid(11, 22, 33, 4, 4),
        cave_spider: solid(22, 33, 44, 4, 4),
        mooshroom: solid(33, 44, 55, 4, 4),
        magma_cube: solid(44, 55, 66, 4, 4),
        endermite: solid(55, 66, 77, 4, 4),
        sheep_fur: solid(66, 77, 88, 4, 4),
        creeper_armor: solid(77, 88, 99, 4, 4),
        wolf_collar: solid(88, 99, 110, 4, 4),
        missing_entries: Vec::new(),
    });
    resources.environment_textures = Some(EnvironmentTextures {
        particles: solid(1, 2, 3, 4, 4),
        sun: solid(4, 5, 6, 4, 4),
        moon_phases: solid(7, 8, 9, 4, 4),
        clouds: solid(10, 11, 12, 4, 4),
        rain: solid(13, 14, 15, 4, 4),
        snow: solid(16, 17, 18, 4, 4),
        end_sky: solid(99, 110, 121, 4, 4),
        panorama: std::array::from_fn(|i| solid(20 + i as u8, 30, 40, 4, 4)),
        missing_entries: Vec::new(),
    });
    let mut no_archive: Option<valkyria_assets::VanillaAssets> = None;

    // Every previously pack-bypassing mob variant & EndPortalSky must resolve from RenderResources!
    for (kind, expected_rgb) in [
        (ExtraEntityTexture::PigZombie, [11, 22, 33]),
        (ExtraEntityTexture::CaveSpider, [22, 33, 44]),
        (ExtraEntityTexture::Mooshroom, [33, 44, 55]),
        (ExtraEntityTexture::MagmaCube, [44, 55, 66]),
        (ExtraEntityTexture::Endermite, [55, 66, 77]),
        (ExtraEntityTexture::SheepFur, [66, 77, 88]),
        (ExtraEntityTexture::CreeperArmor, [77, 88, 99]),
        (ExtraEntityTexture::WolfCollar, [88, 99, 110]),
        (ExtraEntityTexture::EndPortalSky, [99, 110, 121]),
    ] {
        let tex = resolve_extra_entity_texture(kind, &resources, &mut no_archive);
        assert_eq!(
            &tex.rgba[0..3],
            &expected_rgb,
            "{kind:?} bypassed RenderResources!"
        );
    }

    // Vignette luminance-to-alpha must keep black center transparent (alpha=0) and white edge opaque (alpha=255)
    let raw_vig = RgbaTexture {
        width: 2,
        height: 1,
        rgba: vec![0, 0, 0, 255, 255, 255, 255, 255],
    };
    let converted = vignette_luminance_to_alpha(&raw_vig);
    assert_eq!(&converted.rgba[0..4], &[255, 255, 255, 0]);
    assert_eq!(&converted.rgba[4..8], &[255, 255, 255, 255]);

    // fit_rgba_to_size cleanly scales 140x140 map_background -> 128x128 & preserves 64x64 banner_base
    let map_140 = solid(210, 190, 140, 140, 140);
    let map_128 = fit_rgba_to_size(&map_140, 128, 128);
    assert_eq!((map_128.width, map_128.height), (128, 128));
    assert_eq!(map_128.rgba.len(), 128 * 128 * 4);
    assert_eq!(&map_128.rgba[0..4], &[210, 190, 140, 255]);

    // New cape & dynamic UI icon types are distinct & ergonomic
    assert_ne!(
        EntityBatchTexture::CachedPlayerCape(1),
        EntityBatchTexture::CachedPlayerCape(2)
    );
    assert_ne!(ScreenTexture::UnknownPack, ScreenTexture::DynamicUiIcon(7));

    // Backface culling flag on LitEntityBatch defaults to false and enables cleanly for
    // vanilla GL_CULL_FACE entities like RenderEnderCrystal.
    let ec_default = LitEntityBatch::opaque(
        EntityBatchTexture::Extra(ExtraEntityTexture::EndCrystal),
        Vec::new(),
        Vec::new(),
        15,
        15,
    );
    assert!(!ec_default.cull_backface);
    let ec_culled = ec_default.with_backface_culling(true);
    assert!(ec_culled.cull_backface);
}

#[test]
fn wave10_mcmeta_samplers_hd_skin_transparent_cape_colormaps_and_christmas_chests() {
    // 1. All 4 `.png.mcmeta` sampler combinations (`blur`, `clamp`) map cleanly.
    assert_eq!(
        sampler_kind_for_mcmeta(&TextureMcmeta {
            blur: false,
            clamp: false,
            mipmaps: Vec::new(),
        }),
        TextureSamplerKind::NearestRepeat
    );
    assert_eq!(
        sampler_kind_for_mcmeta(&TextureMcmeta {
            blur: false,
            clamp: true,
            mipmaps: Vec::new(),
        }),
        TextureSamplerKind::NearestClamp
    );
    assert_eq!(
        sampler_kind_for_mcmeta(&TextureMcmeta {
            blur: true,
            clamp: false,
            mipmaps: Vec::new(),
        }),
        TextureSamplerKind::LinearRepeat
    );
    assert_eq!(
        sampler_kind_for_mcmeta(&TextureMcmeta {
            blur: true,
            clamp: true,
            mipmaps: Vec::new(),
        }),
        TextureSamplerKind::LinearClamp
    );

    // 2. Custom skin init preserves HD 128×128+ skins and falls back ONLY to vanilla missing texture
    //    (NEVER synthetic peach `[196, 152, 120, 255]`).
    let hd_skin = RgbaTexture {
        width: 128,
        height: 128,
        rgba: [42u8, 130, 210, 255].repeat(128 * 128),
    };
    let resolved_hd = resolve_custom_skin_init(&hd_skin);
    assert_eq!((resolved_hd.width, resolved_hd.height), (128, 128));
    assert_eq!(&resolved_hd.rgba[0..4], &[42, 130, 210, 255]);

    let assert_tex_eq = |a: &RgbaTexture, b: &RgbaTexture| {
        assert_eq!((a.width, a.height), (b.width, b.height));
        assert_eq!(a.rgba, b.rgba);
    };
    let invalid_skin = RgbaTexture {
        width: 0,
        height: 0,
        rgba: Vec::new(),
    };
    let expected_missing = valkyria_assets::vanilla_missing_texture();
    let resolved_missing = resolve_custom_skin_init(&invalid_skin);
    assert_tex_eq(&resolved_missing, &expected_missing);
    assert_ne!(&resolved_missing.rgba[0..4], &[196, 152, 120, 255]);

    // 3. Uninitialized custom cape slot is transparent 64×32 `[0, 0, 0, 0]` (never solid crimson).
    let cape = transparent_cape_64x32();
    assert_eq!((cape.width, cape.height), (64, 32));
    assert_eq!(cape.rgba.len(), 64 * 32 * 4);
    assert!(cape.rgba.iter().all(|&b| b == 0));

    // 4. Fallback GUI & screen textures use canonical vanilla missing texture (not 1×1 white).
    let fb_gui = fallback_gui_textures();
    assert_tex_eq(&fb_gui.font_ascii, &expected_missing);
    assert_tex_eq(&fb_gui.gui_widgets, &expected_missing);
    assert_tex_eq(&fb_gui.gui_icons, &expected_missing);
    assert_tex_eq(&fb_gui.skin_steve, &expected_missing);

    let mut fb_res = fallback_render_resources(
        BlockAtlas {
            width: 16,
            height: 16,
            tile_size: 16,
            grid_cols: 1,
            rgba: expected_missing.rgba.clone(),
            tiles: HashMap::new(),
        },
        fb_gui,
    );
    assert_tex_eq(&fb_res.screen_textures.inventory, &expected_missing);
    assert_tex_eq(&fb_res.screen_textures.hopper, &expected_missing);
    assert_eq!((fb_res.item_atlas.width, fb_res.item_atlas.height), (16, 16));

    // 5. Startup biome colormaps prefer active pack `resources.biome_colormaps` over vanilla client.zip.
    let custom_grass = RgbaTexture {
        width: 256,
        height: 256,
        rgba: [12u8, 234, 56, 255].repeat(256 * 256),
    };
    let custom_foliage = RgbaTexture {
        width: 256,
        height: 256,
        rgba: [78u8, 90, 123, 255].repeat(256 * 256),
    };
    fb_res.biome_colormaps = Some(BiomeColormaps {
        grass: custom_grass,
        foliage: custom_foliage,
        missing_entries: Vec::new(),
    });
    let startup_cm = resolve_startup_biome_colormaps(&fb_res)
        .expect("active pack colormaps must resolve");
    assert_eq!(&startup_cm.grass_rgba[0..4], &[12, 234, 56, 255]);
    assert_eq!(&startup_cm.foliage_rgba[0..4], &[78, 90, 123, 255]);

    // 6. Christmas Chest variants, calendar check (Dec 24-26), paths, crack UV scale, and remapping.
    assert!(ExtraEntityTexture::ALL.contains(&ExtraEntityTexture::ChestChristmas));
    assert!(ExtraEntityTexture::ALL.contains(&ExtraEntityTexture::ChestChristmasDouble));
    assert_eq!(
        ExtraEntityTexture::ChestChristmas.vanilla_asset_path(),
        "assets/minecraft/textures/entity/chest/christmas.png"
    );
    assert_eq!(
        ExtraEntityTexture::ChestChristmasDouble.vanilla_asset_path(),
        "assets/minecraft/textures/entity/chest/christmas_double.png"
    );
    assert_eq!(
        tesr_crack_uv_scale(EntityBatchTexture::Extra(ExtraEntityTexture::ChestChristmas)),
        [4.0, 4.0]
    );
    assert_eq!(
        tesr_crack_uv_scale(EntityBatchTexture::Extra(
            ExtraEntityTexture::ChestChristmasDouble
        )),
        [8.0, 4.0]
    );

    assert!(!is_christmas_calendar_date(12, 23));
    assert!(is_christmas_calendar_date(12, 24));
    assert!(is_christmas_calendar_date(12, 25));
    assert!(is_christmas_calendar_date(12, 26));
    assert!(!is_christmas_calendar_date(12, 27));
    assert!(!is_christmas_calendar_date(11, 25));
    assert!(!is_christmas_calendar_date(1, 25));
    let _ = is_christmas_season();

    assert_eq!(
        resolve_seasonal_chest_texture(ExtraEntityTexture::ChestNormal, true),
        ExtraEntityTexture::ChestChristmas
    );
    assert_eq!(
        resolve_seasonal_chest_texture(ExtraEntityTexture::TrappedChest, true),
        ExtraEntityTexture::ChestChristmas
    );
    assert_eq!(
        resolve_seasonal_chest_texture(ExtraEntityTexture::DoubleChest, true),
        ExtraEntityTexture::ChestChristmasDouble
    );
    assert_eq!(
        resolve_seasonal_chest_texture(ExtraEntityTexture::TrappedDoubleChest, true),
        ExtraEntityTexture::ChestChristmasDouble
    );
    assert_eq!(
        resolve_seasonal_chest_texture(ExtraEntityTexture::ChestEnder, true),
        ExtraEntityTexture::ChestEnder
    );
    assert_eq!(
        resolve_seasonal_chest_texture(ExtraEntityTexture::ChestNormal, false),
        ExtraEntityTexture::ChestNormal
    );
    assert_eq!(
        resolve_seasonal_chest_texture(ExtraEntityTexture::DoubleChest, false),
        ExtraEntityTexture::DoubleChest
    );
}
