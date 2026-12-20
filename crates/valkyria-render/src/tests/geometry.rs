use super::*;

#[test]
fn vertex_layouts_match_gpu_strides_and_offsets() {
    assert_eq!(std::mem::size_of::<TerrainVertex>(), 44);
    assert_eq!(std::mem::size_of::<ParticleVertex>(), 36);
    assert_eq!(std::mem::size_of::<EntityVertex>(), 48);
    assert_eq!(std::mem::size_of::<LineVertex>(), 28);
    assert_eq!(std::mem::size_of::<UiVertex>(), 32);
    assert_eq!(std::mem::size_of::<UiUniforms>(), 16);
    assert_eq!(std::mem::size_of::<CameraUniform>(), 192);

    let entity_layout = entity_vertex_layout();
    assert_eq!(entity_layout.array_stride, 48);
    assert_eq!(entity_layout.attributes.len(), 4);
    assert_eq!(entity_layout.attributes[0].offset, 0);
    assert_eq!(entity_layout.attributes[1].offset, 12);
    assert_eq!(entity_layout.attributes[2].offset, 20);
    assert_eq!(entity_layout.attributes[3].offset, 32);

    let line_layout = LineVertex::desc();
    assert_eq!(line_layout.array_stride, 28);
    assert_eq!(line_layout.attributes[0].offset, 0);
    assert_eq!(line_layout.attributes[1].offset, 12);

    let ui_layout = ui_vertex_layout();
    assert_eq!(ui_layout.array_stride, 32);
    assert_eq!(ui_layout.attributes[0].offset, 0);
    assert_eq!(ui_layout.attributes[1].offset, 8);
    assert_eq!(ui_layout.attributes[2].offset, 16);
}

#[test]
fn mob_skin_mapping_and_entity_batch_packing_cover_all_32_skins() {
    assert_eq!(MobTextureKey::ALL.len(), 32);
    for (idx, &key) in MobTextureKey::ALL.iter().enumerate() {
        assert_eq!(mob_texture_key_index(key), idx);
        let name = mob_texture_key_name(key);
        assert!(
            valkyria_assets::VANILLA_MOB_SKIN_PATHS
                .iter()
                .any(|&(k, _)| k == name)
                || valkyria_assets::extra_textures::EXTENDED_MOB_SKIN_PATHS
                    .iter()
                    .any(|&(k, _)| k == name),
            "mob skin '{name}' not in VANILLA_MOB_SKIN_PATHS or EXTENDED_MOB_SKIN_PATHS"
        );
    }

    let dummy_vert = EntityVertex {
        pos: [0.0, 0.0, 0.0],
        uv: [0.0, 0.0],
        normal: [0.0, 1.0, 0.0],
        color: [1.0; 4],
    };
    let batches = vec![
        (MobTextureKey::Pig, vec![dummy_vert; 4], vec![0, 1, 2, 0, 2, 3]),
        (MobTextureKey::Creeper, vec![], vec![]), // empty skipped
        (MobTextureKey::Enderman, vec![dummy_vert; 4], vec![0, 1, 2, 0, 2, 3]),
    ];
    let mut out_v = Vec::new();
    let mut out_i = Vec::new();
    let mut out_c = Vec::new();
    pack_entity_batches(&batches, &mut out_v, &mut out_i, &mut out_c);

    assert_eq!(out_v.len(), 8);
    assert_eq!(out_i.len(), 12);
    assert_eq!(out_c.len(), 2);
    assert_eq!(out_c[0].skin, MobTextureKey::Pig);
    assert_eq!(out_c[0].index_range, 0..6);
    assert_eq!(out_c[1].skin, MobTextureKey::Enderman);
    assert_eq!(out_c[1].index_range, 6..12);
    assert_eq!(&out_i[6..12], &[4, 5, 6, 4, 6, 7]);
}

#[test]
fn extra_entity_textures_and_frame_extras_cover_dedicated_entities_and_sky() {
    // Default FrameExtras initializes new optional sky/snow/vsync fields empty/None.
    let extras = FrameExtras::default();
    assert!(extras.snow_verts.is_empty() && extras.snow_indices.is_empty());
    assert!(extras.end_sky_verts.is_empty() && extras.end_sky_indices.is_empty());
    assert_eq!(extras.vsync, None);

    // Every ExtraEntityTexture maps to a dedicated vanilla path (and only SkullPlayer maps to steve.png).
    assert_eq!(ExtraEntityTexture::ALL.len(), 102);
    for tex in ExtraEntityTexture::ALL {
        let path = tex.vanilla_asset_path();
        assert!(!path.is_empty());
        if tex != ExtraEntityTexture::SkullPlayer {
            assert!(
                !path.contains("steve"),
                "{tex:?} must never map to steve.png, got {path}"
            );
        }
    }
    assert_eq!(
        ExtraEntityTexture::Tnt.vanilla_asset_path(),
        "assets/minecraft/textures/blocks/tnt_side.png"
    );
    assert_eq!(
        ExtraEntityTexture::ArmorStand.vanilla_asset_path(),
        "assets/minecraft/textures/entity/armorstand/wood.png"
    );
    assert_eq!(
        ExtraEntityTexture::Arrow.vanilla_asset_path(),
        "assets/minecraft/textures/entity/arrow.png"
    );
    assert_eq!(
        ExtraEntityTexture::ExperienceOrb.vanilla_asset_path(),
        "assets/minecraft/textures/entity/experience_orb.png"
    );
    assert_eq!(
        ExtraEntityTexture::EndCrystal.vanilla_asset_path(),
        "assets/minecraft/textures/entity/endercrystal/endercrystal.png"
    );
    assert_eq!(
        ExtraEntityTexture::Paintings.vanilla_asset_path(),
        "assets/minecraft/textures/painting/paintings_kristoffer_zetterstrand.png"
    );

    // Non-Steve entities resolve dedicated textures (never falling back to steve.png).
    let mut skins = HashMap::new();
    skins.insert(
        "steve".to_owned(),
        RgbaTexture {
            width: 2,
            height: 2,
            rgba: [1u8, 2, 3, 255].repeat(4),
        },
    );
    let dummy_atlas = BlockAtlas {
        width: 16,
        height: 16,
        tile_size: 16,
        grid_cols: 1,
        rgba: [200u8, 40, 30, 255].repeat(16 * 16),
        tiles: HashMap::from([(
            "tnt_side".to_owned(),
            valkyria_assets::AtlasTile {
                u0: 0.0,
                v0: 0.0,
                u1: 1.0,
                v1: 1.0,
                tile_index: 0,
            },
        )]),
    };
    let mut resources = fallback_render_resources(dummy_atlas, fallback_gui_textures());
    resources.mob_textures = VanillaMobTextures { skins };

    let mut no_archive = None;
    let tnt_tex =
        resolve_extra_entity_texture(ExtraEntityTexture::Tnt, &resources, &mut no_archive);
    assert_eq!((tnt_tex.width, tnt_tex.height), (16, 16));
    assert_eq!(&tnt_tex.rgba[0..4], &[200, 40, 30, 255]);

    for kind in [
        ExtraEntityTexture::ArmorStand,
        ExtraEntityTexture::Arrow,
        ExtraEntityTexture::ExperienceOrb,
        ExtraEntityTexture::EndCrystal,
        ExtraEntityTexture::Paintings,
    ] {
        let resolved = resolve_extra_entity_texture(kind, &resources, &mut no_archive);
        assert!(resolved.width >= 16 && resolved.height >= 16);
        assert_ne!(
            &resolved.rgba[0..4],
            &[1, 2, 3, 255],
            "{kind:?} fell back to steve.png!"
        );
    }

    // MobTextureKey::Arrow must never fall back to steve.png even when extended_mobs is None!
    let arrow_skin = resolve_mob_skin_texture(MobTextureKey::Arrow, &resources, &mut no_archive);
    assert_ne!(&arrow_skin.rgba[0..4], &[1, 2, 3, 255]);
}

#[test]
fn wave5_extra_entity_textures_spectator_vision_live_keybinds_and_clipboard_fields() {
    // 1. New ExtraEntityTexture variants (FilledMap, SignFont, DynamicBanner, CustomPlayerSkin, CustomCape, mob layers & TE textures)
    assert_eq!(ExtraEntityTexture::ALL.len(), 102);
    for variant in [
        ExtraEntityTexture::FilledMap,
        ExtraEntityTexture::SignFont,
        ExtraEntityTexture::DynamicBanner,
        ExtraEntityTexture::CustomPlayerSkin,
    ] {
        assert!(ExtraEntityTexture::ALL.contains(&variant));
        let path = variant.vanilla_asset_path();
        assert!(!path.is_empty());
        assert!(!path.contains("steve"));
    }
    assert_eq!(
        ExtraEntityTexture::SignFont.vanilla_asset_path(),
        "assets/minecraft/textures/font/ascii.png"
    );
    assert_eq!(
        ExtraEntityTexture::FilledMap.vanilla_asset_path(),
        "assets/minecraft/textures/map/map_background.png"
    );
    assert_eq!(
        ExtraEntityTexture::DynamicBanner.vanilla_asset_path(),
        "assets/minecraft/textures/entity/banner_base.png"
    );

    let dummy_atlas = BlockAtlas {
        width: 16,
        height: 16,
        tile_size: 16,
        grid_cols: 1,
        rgba: vec![255u8; 16 * 16 * 4],
        tiles: HashMap::new(),
    };
    let resources = fallback_render_resources(dummy_atlas, fallback_gui_textures());
    let mut no_archive = None;
    let map_tex = resolve_extra_entity_texture(
        ExtraEntityTexture::FilledMap,
        &resources,
        &mut no_archive,
    );
    assert_eq!((map_tex.width, map_tex.height), (16, 16));
    let banner_tex = resolve_extra_entity_texture(
        ExtraEntityTexture::DynamicBanner,
        &resources,
        &mut no_archive,
    );
    assert_eq!((banner_tex.width, banner_tex.height), (16, 16));
    let skin_tex = resolve_extra_entity_texture(
        ExtraEntityTexture::CustomPlayerSkin,
        &resources,
        &mut no_archive,
    );
    assert_eq!((skin_tex.width, skin_tex.height), (16, 16));

    // 2. SpectatorVisionMode post-tint batch generation & Pass 6 backdrop ordering
    assert_eq!(SpectatorVisionMode::default(), SpectatorVisionMode::None);
    assert!(build_spectator_vision_batches(SpectatorVisionMode::None, 1280.0, 720.0).is_none());

    for mode in [
        SpectatorVisionMode::CreeperGreen,
        SpectatorVisionMode::EndermanInvert,
        SpectatorVisionMode::SpiderMultiEye,
    ] {
        let batches = build_spectator_vision_batches(mode, 1280.0, 720.0)
            .expect("non-None spectator mode must emit tint quads");
        let mut v = Vec::new();
        let mut i = Vec::new();
        let mut c = Vec::new();
        pack_ui_batches_with_backdrop(
            Some(&batches),
            None,
            None,
            None,
            &mut v,
            &mut i,
            &mut c,
        );
        assert!(!v.is_empty() && !i.is_empty());
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].texture, ScreenTexture::Solid);
    }

    // SpiderMultiEye emits base tint + 5 partition/border quads = 6 quads (24 verts).
    let spider =
        build_spectator_vision_batches(SpectatorVisionMode::SpiderMultiEye, 1280.0, 720.0)
            .unwrap();
    assert_eq!(spider.batches[0].1.vertices.len(), 24);

    // Pass 38: EndermanInvert emits a fullscreen pure-white quad packed with `invert_blend = true`
    // (`OneMinusDstColor, OneMinusSrcColor` => exact `1.0 - dst_rgb`, matching `shaders/post/invert.json`).
    let enderman =
        build_spectator_vision_batches(SpectatorVisionMode::EndermanInvert, 1280.0, 720.0)
            .unwrap();
    assert_eq!(enderman.batches[0].1.vertices.len(), 4);
    assert_eq!(enderman.batches[0].1.vertices[0].color, [1.0, 1.0, 1.0, 1.0]);
    let (mut ev, mut ei, mut ec) = (Vec::new(), Vec::new(), Vec::new());
    pack_ui_batches_full(
        Some(&enderman),
        true,
        None,
        None,
        None,
        None,
        &mut ev,
        &mut ei,
        &mut ec,
    );
    assert_eq!(ec.len(), 1);
    assert!(ec[0].invert_blend);

    // 3. LiveKeyBindings live KeyCode movement & player_list mapping (vanilla defaults + remaps)
    let mut binds = LiveKeyBindings::default();
    let mut held = HashSet::new();
    held.insert(KeyCode::KeyW);
    held.insert(KeyCode::ShiftRight); // default ShiftLeft also honors ShiftRight
    held.insert(KeyCode::ControlRight); // default ControlLeft also honors ControlRight
    held.insert(KeyCode::Tab);
    assert_eq!(
        binds.poll_movement_keys(&held, true),
        (true, false, false, false, false, true, true)
    );
    assert!(binds.poll_player_list_key(&held, true));
    // Screen open suppresses world movement and player list hold
    assert_eq!(
        binds.poll_movement_keys(&held, false),
        (false, false, false, false, false, false, false)
    );
    assert!(!binds.poll_player_list_key(&held, false));

    // Remapping forward -> KeyI, drop -> KeyG, toggle_perspective -> KeyR, player_list -> KeyP
    binds.forward = "KeyI".to_owned();
    binds.drop = "KeyG".to_owned();
    binds.toggle_perspective = "KeyR".to_owned();
    binds.player_list = "KeyP".to_owned();
    assert_eq!(
        binds.poll_movement_keys(&held, true),
        (false, false, false, false, false, true, true)
    );
    held.insert(KeyCode::KeyI);
    held.insert(KeyCode::KeyP);
    assert!(binds.poll_movement_keys(&held, true).0);
    assert!(binds.poll_player_list_key(&held, true));
    assert!(LiveKeyBindings::matches_keycode(KeyCode::KeyG, &binds.drop));
    assert!(!LiveKeyBindings::matches_keycode(KeyCode::KeyQ, &binds.drop));
    assert!(LiveKeyBindings::matches_keycode(
        KeyCode::KeyR,
        &binds.toggle_perspective
    ));

    // 4. FrameInput & FrameExtras Wave 5 defaults (clipboard, dynamic textures, hot-reload, overrides)
    let input = FrameInput::default();
    assert!(!input.ctrl_down);
    assert!(!input.copy_pressed);
    assert!(!input.select_all_pressed);
    assert_eq!(input.paste_text, None);

    let extras = FrameExtras::default();
    assert_eq!(extras.filled_map_rgba, None);
    assert_eq!(extras.banner_rgba, None);
    assert_eq!(extras.custom_skin_rgba, None);
    assert_eq!(extras.spectator_vision, SpectatorVisionMode::None);
    assert_eq!(extras.reload_resource_packs, None);
    assert_eq!(extras.keybind_overrides, None);
    assert_eq!(extras.set_clipboard, None);
}

#[test]
fn wave8_render_extensions_worker_pruning_and_shader_parity() {
    // 1. All 22 new ExtraEntityTexture variants resolve cleanly and never map to steve.png.
    let new_variants = [
        ExtraEntityTexture::PigSaddle,
        ExtraEntityTexture::SpiderEyes,
        ExtraEntityTexture::EndermanEyes,
        ExtraEntityTexture::EnderDragonEyes,
        ExtraEntityTexture::WitherArmor,
        ExtraEntityTexture::ZombieVillager,
        ExtraEntityTexture::SheepFur,
        ExtraEntityTexture::CreeperArmor,
        ExtraEntityTexture::WolfCollar,
        ExtraEntityTexture::PigZombie,
        ExtraEntityTexture::CaveSpider,
        ExtraEntityTexture::Mooshroom,
        ExtraEntityTexture::MagmaCube,
        ExtraEntityTexture::Endermite,
        ExtraEntityTexture::Alex,
        ExtraEntityTexture::DoubleChest,
        ExtraEntityTexture::TrappedChest,
        ExtraEntityTexture::TrappedDoubleChest,
        ExtraEntityTexture::EndPortal,
        ExtraEntityTexture::EndPortalSky,
        ExtraEntityTexture::LeadKnot,
        ExtraEntityTexture::MapBackground,
        ExtraEntityTexture::MapIcons,
        ExtraEntityTexture::CustomCape,
    ];
    assert_eq!(ExtraEntityTexture::ALL.len(), 102);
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
    for variant in new_variants {
        assert!(ExtraEntityTexture::ALL.contains(&variant));
        let tex = resolve_extra_entity_texture(variant, &resources, &mut archive);
        assert!(tex.width >= 16 && tex.height >= 16);
        assert_eq!(tex.rgba.len(), (tex.width * tex.height * 4) as usize);
    }
    assert!(ExtraEntityTexture::BeaconBeam.uses_repeat_sampler());
    assert!(ExtraEntityTexture::BeaconBeam.is_translucent_layer());
    assert!(!ExtraEntityTexture::BeaconBeam.is_additive_layer());
    assert!(ExtraEntityTexture::WitherArmor.uses_repeat_sampler());
    assert!(ExtraEntityTexture::WitherArmor.is_additive_layer());
    assert!(ExtraEntityTexture::EndPortal.uses_repeat_sampler());
    assert!(ExtraEntityTexture::EndPortal.is_translucent_layer());
    assert!(ExtraEntityTexture::EndPortal.is_additive_layer());
    assert!(ExtraEntityTexture::EndPortalSky.uses_repeat_sampler());
    assert!(!ExtraEntityTexture::EndPortalSky.is_translucent_layer());
    assert!(!ExtraEntityTexture::EndPortalSky.is_additive_layer());
    assert!(ExtraEntityTexture::EnderDragonEyes.is_additive_layer());
    assert!(ExtraEntityTexture::SpiderEyes.is_translucent_layer());
    assert!(ExtraEntityTexture::SpiderEyes.is_additive_layer());
    assert!(ExtraEntityTexture::ExperienceOrb.is_translucent_layer());
    assert!(!ExtraEntityTexture::ExperienceOrb.is_additive_layer());
    assert!(!ExtraEntityTexture::DoubleChest.is_translucent_layer());

    // 2. ChunkMeshWorker::remove_chunk and clear prune revisions to prevent unbounded memory leak.
    let mut world = ClientWorld::new();
    world.apply_block_change(4, 64, 4, valkyria_world::blocks::STONE);
    let atlas = Arc::new(BlockAtlas {
        width: 16,
        height: 16,
        tile_size: 16,
        grid_cols: 1,
        rgba: vec![255u8; 16 * 16 * 4],
        tiles: HashMap::new(),
    });
    let cp = ChunkPos::new(0, 0);
    let mut worker = ChunkMeshWorker::spawn(atlas, None);
    assert!(worker.submit(&world, cp));
    assert_eq!(worker.tracked_revision_count(), 1);
    worker.remove_chunk(cp);
    assert_eq!(worker.tracked_revision_count(), 0);
    assert_eq!(worker.in_flight_count(), 0);
    assert!(worker.recv_ready_timeout(Duration::from_millis(80)).is_none());

    // 3. Pass 6 pre_hud -> hud -> overlay -> screen painter's order + FrameInput focus_lost default.
    let input = FrameInput::default();
    assert!(!input.focus_lost);

    let mut pre = ScreenDrawBatches::new();
    pre.batch_mut(ScreenTexture::Solid)
        .push_rect(0.0, 0.0, 10.0, 10.0, [1.0, 0.0, 0.0, 0.5]);
    let mut ov = ScreenDrawBatches::new();
    ov.batch_mut(ScreenTexture::GuiIcons)
        .push_rect(0.0, 0.0, 10.0, 10.0, [1.0; 4]);
    let mut v = Vec::new();
    let mut i = Vec::new();
    let mut cmds = Vec::new();
    pack_ui_batches_full(None, false, Some(&pre), None, Some(&ov), None, &mut v, &mut i, &mut cmds);
    assert_eq!(
        cmds.iter().map(|c| c.texture).collect::<Vec<_>>(),
        vec![ScreenTexture::Solid, ScreenTexture::GuiIcons]
    );

    // 4. WGSL shaders include new Wave 8 entry points and dynamic lightmap uniforms.
    let terrain_wgsl = include_str!("../terrain.wgsl");
    assert!(terrain_wgsl.contains("vs_particle"));
    assert!(terrain_wgsl.contains("light_uv"));
    let entity_wgsl = include_str!("../entity.wgsl");
    assert!(entity_wgsl.contains("fs_translucent"));
    assert!(entity_wgsl.contains("EntityLightUniform"));
    let sky_tex_wgsl = include_str!("../sky_tex.wgsl");
    assert!(sky_tex_wgsl.contains("fs_world_fogged"));
    assert!(sky_tex_wgsl.contains("fs_world_border"));
    let line_wgsl = include_str!("../line.wgsl");
    assert!(line_wgsl.contains("fs_fogged"));
}
