use super::*;

#[test]
fn blocksmc_hub_armor_stand_gpu_instancing_and_menu_caches_exact() {
    if !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip")).try_exists().unwrap() {
        eprintln!("Skipping game integration test: supply client.zip at the workspace root.");
        return;
    }
    use valkyria_protocol::{ItemStack, LoginInfo, ProtocolClient};
    use valkyria_ui::ScaledResolution;
    use valkyria_ui::tab_and_overlays::TabPlayerEntry;
    use valkyria_world::tile_entity_store::TileEntityData;

    let jar_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar_path,
        &[],
        None,
        "en_US",
        4,
    )
    .expect("load vanilla snapshot");
    let mut world = ClientWorld::generate_showcase(2);
    // Clear an open plaza at y=65..78 so every Player, ArmorStand, ItemFrame, Mob, and TileEntity
    // is 100% unobstructed in the 640x360 viewport!
    for x in 0..=16 {
        for z in 6..=20 {
            world.set_block(x, 64, z, 1 << 4);
            for y in 65..=78 {
                world.set_block(x, y, z, 0);
            }
        }
    }
    let (client, _s2c, _c2s, _conn) = ProtocolClient::in_memory_pair();
    let info = LoginInfo {
        uuid: "00000000-0000-3000-8000-000000000001".to_owned(),
        username: "Tester".to_owned(),
    };
    let mut session = GameSession::connect_with_client(
        "127.0.0.1",
        25565,
        client,
        info,
        Arc::clone(&snapshot.block_atlas),
        Arc::clone(&snapshot.item_atlas),
        Arc::clone(&snapshot.block_icon_atlas),
    )
    .expect("in-memory session");
    session.on_resources_reloaded(&snapshot);
    session.spawned = true;
    session.self_entity_id = 1;
    session.physics.pos_x = 8.5;
    session.physics.pos_y = 66.0;
    session.physics.pos_z = 8.5;
    session.physics.prev_pos_x = 8.5;
    session.physics.prev_pos_y = 66.0;
    session.physics.prev_pos_z = 8.5;
    session.gamemode = 1;

    // 1. Spawn 32 ArmorStands holding diamond swords, 16 wearing pumpkins, and 12 banners
    for i in 0..32 {
        let id = 100 + i;
        let gx = 4.0 + (i % 8) as f64 * 1.2;
        let gz = 12.0 + (i / 8) as f64 * 1.2;
        session.entities.spawn_object(
            id,
            78,
            (gx * 32.0) as i32,
            (66.0 * 32.0) as i32,
            (gz * 32.0) as i32,
            0,
            0,
            0,
            0,
            0,
        );
        session.extended_entities.set_equipment(
            id,
            0,
            Some(ItemStack { item_id: 276, count: 1, damage: 0, nbt: None }),
        );
        if i < 16 {
            session.extended_entities.set_equipment(
                id,
                4,
                Some(ItemStack { item_id: 86, count: 1, damage: 0, nbt: None }),
            );
        }
    }
    for i in 0..12 {
        let bx = 4 + (i % 6);
        let bz = 14 + (i / 6) * 2;
        world.set_block(bx, 66, bz, 176u16 << 4);
        session.tile_entities.insert(
            valkyria_core::BlockPos::new(bx, 66, bz),
            TileEntityData::Banner {
                base_color: 1,
                patterns: Vec::new(),
            },
        );
    }

    let mut gpu_opaque = Vec::new();
    let mut gpu_glint = Vec::new();
    let mut gpu_trans = Vec::new();
    let mut gpu_skin_keys = Vec::new();
    let mut gpu_ext_snap = None;
    let mut gpu_ext_draws = Vec::new();
    let mut gpu_ext_insts = Vec::new();
    let mut gpu_dropped = Vec::new();
    let mut gpu_dropped_glint = Vec::new();
    let mut gpu_dropped_uvs = Vec::new();
    let mut gpu_batches = Vec::new();
    let mut sink = session::GpuEntityBoxOut {
        opaque: &mut gpu_opaque,
        glint_armor: &mut gpu_glint,
        translucent: &mut gpu_trans,
        skin_keys: &mut gpu_skin_keys,
        dropped_block_uvs: &mut gpu_dropped_uvs,
        dropped_blocks: &mut gpu_dropped,
        dropped_block_glint: &mut gpu_dropped_glint,
        extruded_mesh_snapshot: &mut gpu_ext_snap,
        extruded_draws: &mut gpu_ext_draws,
        extruded_instances: &mut gpu_ext_insts,
        retained_lit_entities: None,
        retained_entity_boxes: None,
    };
    session.build_lit_entity_batches_into(
        &world,
        0.0,
        false,
        0.0,
        0.0,
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        None,
        Some(&mut sink),
        &mut gpu_batches,
        None,
    );
    // All 32 ArmorStand held diamond swords AND all 16 worn Carved Pumpkins must be
    // GPU-instanced in just 2 batched extruded draws (1 for swords, 1 for pumpkins)!
    assert_eq!(
        gpu_ext_insts.len(),
        48,
        "all 32 ArmorStand held swords + 16 worn pumpkins should be GPU-instanced"
    );
    assert_eq!(
        gpu_ext_draws.len(),
        2,
        "identical held swords + worn pumpkins should batch into 2 GPU extruded draws"
    );
    // Only the 12 banners remain on CPU LitEntityBatches, merged aggressively (<= 2 batches)!
    assert!(
        gpu_batches.len() <= 2,
        "only merged banner batches should remain on CPU LitEntityBatches, got {}",
        gpu_batches.len()
    );

    // 2. Verify Chest Server Selector & Pause Menu exact-equality caching + distinct namespaces
    let res = ScaledResolution::new(1280, 720, 2, false);
    let mut selector =
        valkyria_inventory::OpenContainer::new(2, "minecraft:chest", "Server Selector", 54);
    selector.slots[0] = Some(ItemStack { item_id: 276, count: 1, damage: 0, nbt: None });
    session.set_screen(SessionScreen::from_container(selector));
    let (sc1, c1, _) = session.build_screen_batches_cached_with_post_doll(res, 100.0, 100.0);
    assert!(sc1.is_none());
    let (v_chest_1, arc_chest_1) = c1.expect("Chest screen should return cached Arc");
    let (_, c2, _) = session.build_screen_batches_cached_with_post_doll(res, 100.0, 100.0);
    let (v_chest_2, arc_chest_2) = c2.expect("Chest screen steady frame should hit cache");
    assert_eq!(v_chest_1, v_chest_2);
    assert!(std::sync::Arc::ptr_eq(&arc_chest_1, &arc_chest_2));
    // Mutating a slot must invalidate the cache
    session.open_container_mut().unwrap().slots[1] =
        Some(ItemStack { item_id: 264, count: 5, damage: 0, nbt: None });
    let (_, c3, _) = session.build_screen_batches_cached_with_post_doll(res, 100.0, 100.0);
    let (v_chest_3, _) = c3.expect("Chest screen after slot change should rebuild");
    assert_ne!(v_chest_1, v_chest_3);

    // Pause menu cache + distinct version namespace from Chest and Inventory
    session.set_screen(SessionScreen::PauseMenu);
    let (_, p1, _) = session.build_screen_batches_cached_with_post_doll(res, 100.0, 100.0);
    let (v_pause_1, arc_pause_1) = p1.expect("Pause menu should return cached Arc");
    let (_, p2, _) = session.build_screen_batches_cached_with_post_doll(res, 100.0, 100.0);
    let (v_pause_2, arc_pause_2) = p2.expect("Pause menu steady frame should hit cache");
    assert_eq!(v_pause_1, v_pause_2);
    assert!(std::sync::Arc::ptr_eq(&arc_pause_1, &arc_pause_2));
    assert_ne!(v_pause_1 >> 56, v_chest_1 >> 56, "screen caches must have distinct version namespaces");

    // 3. Verify TAB list overlay caching & invalidation (O(N) skin lookup + Arc reuse)
    session.is_singleplayer = false;
    for i in 0..40u8 {
        let mut u = [0u8; 16];
        u[0] = i + 1;
        session.tab_players.insert(
            u,
            TabPlayerEntry {
                name: format!("Player_{i}"),
                display_name: None,
                ping_ms: 25,
                gamemode: 0,
                score: None,
                team_name: String::new(),
            },
        );
        session.entities.spawn_player(
            900 + i32::from(i),
            u,
            format!("Player_{i}"),
            0,
            0,
            0,
            0,
            0,
        );
    }
    let (tv1, tarc1) = session
        .build_overlay_batches_cached(res, true, false, 0.0)
        .expect("TAB overlay should build");
    let (tv2, tarc2) = session
        .build_overlay_batches_cached(res, true, false, 0.0)
        .expect("TAB overlay should hit cache");
    assert_eq!(tv1, tv2);
    assert!(std::sync::Arc::ptr_eq(&tarc1, &tarc2));
    session.tab_header = Some("§eBlocksMC".to_string());
    let (tv3, _) = session
        .build_overlay_batches_cached(res, true, false, 0.0)
        .expect("TAB overlay should rebuild after header change");
    assert_ne!(tv1, tv3);
}

#[test]
fn optifine_shaders_ui_screens_and_entity_routing_render_cleanly() {
    let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if !jar_path.exists() {
        return;
    }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        jar_path,
        &[],
        None,
        "en_US",
        0,
    )
    .expect("load vanilla snapshot");
    let resources = valkyria_render::RenderResources::from_reload_snapshot(&snapshot, None);
    let (w, h) = (854u32, 480u32);
    let mut renderer = valkyria_render::HeadlessRenderer::new(w, h, resources);
    if !renderer.has_vk_fast() {
        return;
    }
    let res = ScaledResolution::new(w, h, 2, false);

    // Prepare reference OptiFine shaderpack in temp dir
    let tmp_dir = std::env::temp_dir().join("valkyria_muninn_shaders_ui_test");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let _ = valkyria_render::shaderpack::reference_pack::ensure_builtin_reference_shaderpack(
        &tmp_dir,
    )
    .expect("ensure builtin reference zip");
    let packs = valkyria_render::shaderpack::discover_shader_packs(&[tmp_dir.clone()]);
    assert_eq!(packs.len(), 1);
    let (pack_opts, pack_profs, _) =
        valkyria_render::shaderpack::load_pack_options(&packs[0]).expect("load pack options");
    let compiled = valkyria_render::shaderpack::load_and_compile_shader_pack(
        &packs[0],
        0,
        Some(tmp_dir.join("cache").as_path()),
    )
    .expect("compile reference shaderpack");

    // 1) Render Video Settings screen (showing `Shaders...` cleanly beside `Done`)
    let vid_vals = VideoSettingsValues::default();
    let mut ex_vid = FrameExtras::default();
    ex_vid.screen_open = true;
    ex_vid.screen_batches = Some(build_video_settings_screen(res, &vid_vals, 0.0, 0.0));
    let (_, rgba_vid) = renderer
        .render_vk_fast_rgba([0.0, 70.0, 0.0], 0.0, 0.0, 70.0, &ex_vid, None, [0.5, 0.9], &[])
        .expect("render Video Settings");

    // 2) Render Shaders Pack Selector screen
    let sh_state = ShadersScreenState::new(
        vec![ShaderPackUiItem {
            id: packs[0].name.clone(),
            display_name: packs[0].name.clone(),
            kind_tag: "ZIP".to_string(),
        }],
        Some(packs[0].name.clone()),
        format!(
            "§aActive: {} ({} passes, {:.0} ms)",
            compiled.entry.name, compiled.report.compiled_programs, compiled.report.compile_ms
        ),
    );
    let mut ex_sh = FrameExtras::default();
    ex_sh.screen_open = true;
    ex_sh.screen_batches = Some(build_shaders_screen(res, &sh_state, 0.0, 0.0));
    let (_, rgba_sh) = renderer
        .render_vk_fast_rgba([0.0, 70.0, 0.0], 0.0, 0.0, 70.0, &ex_sh, None, [0.5, 0.9], &[])
        .expect("render Shaders screen");

    // 3) Render Shader Options screen
    let opt_state = ShaderOptionsScreenState {
        pack_id: packs[0].name.clone(),
        pack_display_name: packs[0].name.clone(),
        profiles: pack_profs
            .into_iter()
            .map(|p| ShaderProfileUiItem {
                name: p.name,
                display_name: p.display_name,
                overrides: p.overrides,
            })
            .collect(),
        active_profile_index: Some(2),
        options: pack_opts
            .into_iter()
            .map(|o| ShaderOptionUiItem {
                name: o.name,
                display_name: o.display_name,
                is_bool: matches!(
                    o.kind,
                    valkyria_render::shaderpack::ShaderOptionKind::BoolToggle
                ),
                default_value: o.default_value,
                current_value: o.current_value,
                allowed_values: o.values,
            })
            .collect(),
        dirty: false,
        scroll_offset: 0.0,
    };
    let mut ex_opt = FrameExtras::default();
    ex_opt.screen_open = true;
    ex_opt.screen_batches = Some(build_shader_options_screen(res, &opt_state, 0.0, 0.0));
    let (_, rgba_opt) = renderer
        .render_vk_fast_rgba([0.0, 70.0, 0.0], 0.0, 0.0, 70.0, &ex_opt, None, [0.5, 0.9], &[])
        .expect("render Shader Options");

    // 4) Verify live GameSession entity routing (Shaders OFF -> GPU boxes; Shaders ON -> lit_entity_batches -> gbuffers_entities!)
    let mut world = ClientWorld::new();
    let mut col = valkyria_world::ChunkColumn::new(valkyria_core::ChunkPos::new(0, 0));
    for z in 0..16 {
        for x in 0..16 {
            col.set_block(x, 62, z, 1 << 4);
            col.set_block(x, 63, z, 2 << 4);
        }
    }
    world.chunks.insert(valkyria_core::ChunkPos::new(0, 0), col);
    renderer.mesh_and_upload_world(&world, valkyria_render::mesher::MesherOptions::default());

    let (client, _s2c, _c2s, _conn) = valkyria_protocol::ProtocolClient::in_memory_pair();
    let info = valkyria_protocol::LoginInfo {
        uuid: "00000000-0000-3000-8000-000000000002".to_owned(),
        username: "ShaderTest".to_owned(),
    };
    let mut session = GameSession::connect_with_client(
        "127.0.0.1",
        25565,
        client,
        info,
        Arc::clone(&snapshot.block_atlas),
        Arc::clone(&snapshot.item_atlas),
        Arc::clone(&snapshot.block_icon_atlas),
    )
    .expect("in-memory session");
    session.on_resources_reloaded(&snapshot);
    session.spawned = true;
    session.self_entity_id = 1;
    session.gamemode = 1;
    session.time_of_day = 3200;
    session.physics.pos_x = 8.0;
    session.physics.pos_y = 64.0;
    session.physics.pos_z = 4.0;
    session.physics.prev_pos_x = 8.0;
    session.physics.prev_pos_y = 64.0;
    session.physics.prev_pos_z = 4.0;
    session.entities.spawn_player(
        200,
        [7u8; 16],
        "SteveShader".to_string(),
        8 * 32,
        64 * 32,
        7 * 32,
        -128,
        0,
    );

    let mut in_state = SessionInputState::default();
    let (cam_yaw_rad, cam_pitch_rad) = valkyria_render::mc_yaw_pitch_to_camera(0.0, 6.0);
    let mut fi = FrameInput::default();
    fi.display_width = w;
    fi.display_height = h;
    let kb = LiveKeyBindings::default();
    let mut cam = CameraState {
        pos: [8.0, 65.62, 4.0],
        yaw_rad: cam_yaw_rad,
        pitch_rad: cam_pitch_rad,
    };

    // OFF: entities go to GPU-instanced boxes & shader_state is None
    session.shaders_active = false;
    let mut ex_off = FrameExtras::default();
    session.update_with_app_state_into(
        &mut world, &mut cam, &fi, 1.0 / 60.0, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex_off,
    );
    assert!(ex_off.shader_state.is_none());
    assert!(
        !ex_off.gpu_entity_boxes.is_empty(),
        "Shaders OFF must keep GPU-instanced entity boxes (gpu_boxes={}, lit_batches={}, ents={}, spawned={}, cam_ov={:?}, active_screen={:?}, pos={:?})",
        ex_off.gpu_entity_boxes.len(),
        ex_off.lit_entity_batches.len(),
        session.entities.len(),
        session.spawned,
        ex_off.camera_override,
        session.screen(),
        session.entities.get(200).map(|e| (e.x, e.y, e.z, e.invisible, e.is_spectator))
    );

    // ON: players/armor/mobs stay GPU-instanced (`gpu_entity_boxes`) and draw natively through
    // `VkShaderPackRuntime`'s `shadow` + `gbuffers_entities` box pipelines, AND `shader_state` is Some!
    session.shaders_active = true;
    let mut ex_on = FrameExtras::default();
    session.update_with_app_state_into(
        &mut world, &mut cam, &fi, 1.0 / 60.0, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex_on,
    );
    assert!(ex_on.shader_state.is_some());
    assert!(
        !ex_on.gpu_entity_boxes.is_empty(),
        "Shaders ON must emit GPU-instanced entity boxes for Steve"
    );

    renderer.set_shader_pack(Some(compiled)).expect("install shaderpack");
    let (_, rgba_ent) = renderer
        .render_vk_fast_rgba(
            [8.0, 65.62, 4.0],
            0.0,
            6.0,
            70.0,
            &ex_on,
            Some(session.current_lightmap_params()),
            [0.5, 0.9],
            &[],
        )
        .expect("render live shaded entity");
    let inv_ent = valkyria_render::analyze_frame_invariants(&rgba_ent, w, h);
    assert!(inv_ent.black_pixel_ratio < 0.25 && inv_ent.luminance_stddev > 12.0);
    // Verify Steve + his dynamic shadow actually rendered by comparing against an empty-entity frame!
    ex_on.gpu_entity_boxes.clear();
    ex_on.lit_entity_batches.clear();
    let (_, rgba_no_ent) = renderer
        .render_vk_fast_rgba(
            [8.0, 65.62, 4.0],
            0.0,
            6.0,
            70.0,
            &ex_on,
            Some(session.current_lightmap_params()),
            [0.5, 0.9],
            &[],
        )
        .expect("render live shaded scene without Steve");
    let ent_diff = valkyria_render::compare_frames(&rgba_ent, &rgba_no_ent);
    assert!(
        ent_diff.mse > 50.0,
        "GPU-instanced Steve + dynamic shadow did not appear in shaded frame! mse={}",
        ent_diff.mse
    );

    if let Ok(out_path) = std::env::var("VALKYRIA_DUMP_SHADERS_UI_SHEET") {
        let tiles = [
            valkyria_render::headless::ContactSheetTile {
                label: "Video Settings (+ Shaders...)",
                width: w,
                height: h,
                rgba: &rgba_vid,
            },
            valkyria_render::headless::ContactSheetTile {
                label: "Shaders Pack Selector",
                width: w,
                height: h,
                rgba: &rgba_sh,
            },
            valkyria_render::headless::ContactSheetTile {
                label: "Shader Options & Profiles",
                width: w,
                height: h,
                rgba: &rgba_opt,
            },
            valkyria_render::headless::ContactSheetTile {
                label: "In-Game Shaded Steve (gbuffers_entities)",
                width: w,
                height: h,
                rgba: &rgba_ent,
            },
        ];
        valkyria_render::headless::stitch_contact_sheet_png(
            &tiles,
            2,
            Path::new(&out_path),
        )
        .expect("write shaders UI sheet");
    }

    // 5) Feature showcase sheet: Armored PvP Steve + Sword Shadow, Hurt Red Flash,
    //    Night WITHOUT Torch vs Night WITH Dynamic Handheld Torchlight!
    if let Ok(feat_path) = std::env::var("VALKYRIA_DUMP_SHADERS_FEATURES_SHEET") {
        let make_item = |id: i16| valkyria_protocol::ItemStack {
            item_id: id,
            count: 1,
            damage: 0,
            nbt: None,
        };
        let pin_cam = |s: &mut GameSession| {
            s.physics.pos_x = 8.0;
            s.physics.pos_y = 64.0;
            s.physics.pos_z = 4.0;
            s.physics.prev_pos_x = 8.0;
            s.physics.prev_pos_y = 64.0;
            s.physics.prev_pos_z = 4.0;
            s.physics.yaw = 0.0;
            s.physics.pitch = 6.0;
            s.physics.on_ground = true;
        };
        // Panel 1: Full Diamond Armored Steve holding Diamond Sword + spinning GPU-instanced Dropped 3D Blocks + dynamic shadows
        pin_cam(&mut session);
        session.extended_entities.set_equipment(200, 0, Some(make_item(276)));
        session.extended_entities.set_equipment(200, 1, Some(make_item(313)));
        session.extended_entities.set_equipment(200, 2, Some(make_item(312)));
        session.extended_entities.set_equipment(200, 3, Some(make_item(311)));
        session.extended_entities.set_equipment(200, 4, Some(make_item(310)));
        for &(did, item_id, gx, gz) in &[
            (201, 57i16, 6.7f64, 6.8f64), // Diamond Block
            (202, 41i16, 9.3f64, 6.8f64), // Gold Block
            (203, 46i16, 7.1f64, 6.0f64), // TNT
        ] {
            session.entities.spawn_object(
                did,
                2,
                (gx * 32.0) as i32,
                (64.1 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
                0,
                0,
                0,
            );
            session.extended_entities.apply_metadata_with_kind(
                did,
                &valkyria_entities::EntityKind::Item,
                &[valkyria_entities::living_state::MetadataEntry {
                    index: 10,
                    value: valkyria_entities::living_state::MetadataValue::ItemStack(Some(
                        make_item(item_id),
                    )),
                }],
            );
        }
        let mut ex_pvp = FrameExtras::default();
        session.update_with_app_state_into(
            &mut world, &mut cam, &fi, 0.001, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex_pvp,
        );
        assert!(!ex_pvp.gpu_entity_boxes.is_empty());
        assert!(
            ex_pvp.gpu_dropped_blocks.len() >= 3,
            "Dropped 3D blocks under shaders must stay GPU-instanced! got={}",
            ex_pvp.gpu_dropped_blocks.len()
        );
        let (_, rgba_pvp) = renderer
            .render_vk_fast_rgba(
                [8.0, 65.62, 4.0], 0.0, 6.0, 70.0, &ex_pvp,
                Some(session.current_lightmap_params()), [0.5, 0.9], &[],
            )
            .expect("render PvP Steve + GPU dropped blocks");
        // Prove GPU-instanced dropped 3D blocks visibly rendered & cast shadows under shaders!
        let saved_db = std::mem::take(&mut ex_pvp.gpu_dropped_blocks);
        let (_, rgba_pvp_no_db) = renderer
            .render_vk_fast_rgba(
                [8.0, 65.62, 4.0], 0.0, 6.0, 70.0, &ex_pvp,
                Some(session.current_lightmap_params()), [0.5, 0.9], &[],
            )
            .expect("render PvP Steve without dropped blocks");
        ex_pvp.gpu_dropped_blocks = saved_db;
        let db_diff = valkyria_render::compare_frames(&rgba_pvp, &rgba_pvp_no_db);
        assert!(
            db_diff.mse > 4.0,
            "GPU-instanced dropped 3D blocks did not visibly render under shaders! mse={}",
            db_diff.mse
        );

        // Panel 2: Hurt-flashing Red Entity (`hurt_time = 8`, `entityColor = [1, 0, 0, 0.3]`)
        pin_cam(&mut session);
        if let Some(ent) = session.entities.get_mut(200) {
            ent.hurt_time = 8;
        }
        let mut ex_hurt = FrameExtras::default();
        session.update_with_app_state_into(
            &mut world, &mut cam, &fi, 0.001, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex_hurt,
        );
        assert!(
            !ex_hurt.gpu_entity_boxes.is_empty(),
            "Hurt-flashing Steve must stay present in GPU boxes!"
        );
        let (_, rgba_hurt) = renderer
            .render_vk_fast_rgba(
                [8.0, 65.62, 4.0], 0.0, 6.0, 70.0, &ex_hurt,
                Some(session.current_lightmap_params()), [0.5, 0.9], &[],
            )
            .expect("render shaded hurt Steve");
        let hurt_diff = valkyria_render::compare_frames(&rgba_pvp, &rgba_hurt);
        assert!(
            hurt_diff.mse > 5.0,
            "Hurt-flash red overlay did not render visibly under shaders! mse={}",
            hurt_diff.mse
        );

        // Panel 3: Night WITHOUT handheld torch (with Armored Steve still standing in front!)
        pin_cam(&mut session);
        if let Some(ent) = session.entities.get_mut(200) {
            ent.hurt_time = 0;
        }
        session.time_of_day = 18_000;
        session.inventory.slots[36] = None;
        session.inventory.selected_hotbar = 0;
        let mut ex_night = FrameExtras::default();
        session.update_with_app_state_into(
            &mut world, &mut cam, &fi, 0.001, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex_night,
        );
        assert!(!ex_night.gpu_entity_boxes.is_empty());
        let (_, rgba_night) = renderer
            .render_vk_fast_rgba(
                [8.0, 65.62, 4.0], 0.0, 6.0, 70.0, &ex_night,
                Some(session.current_lightmap_params()), [0.5, 0.9], &[],
            )
            .expect("render night without torch");

        // Panel 4: Night WITH Dynamic Handheld Torch (`item_id = 50`, `heldBlockLightValue = 14`)
        pin_cam(&mut session);
        session.inventory.slots[36] = Some(make_item(50));
        let mut ex_torch = FrameExtras::default();
        session.update_with_app_state_into(
            &mut world, &mut cam, &fi, 0.001, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex_torch,
        );
        assert!(!ex_torch.gpu_entity_boxes.is_empty());
        let (_, rgba_torch) = renderer
            .render_vk_fast_rgba(
                [8.0, 65.62, 4.0], 0.0, 6.0, 70.0, &ex_torch,
                Some(session.current_lightmap_params()), [0.5, 0.9], &[],
            )
            .expect("render night with handheld torch");

        let feat_tiles = [
            valkyria_render::headless::ContactSheetTile {
                label: "Diamond PvP Steve + Sword Shadow",
                width: w,
                height: h,
                rgba: &rgba_pvp,
            },
            valkyria_render::headless::ContactSheetTile {
                label: "Hurt Red Flash (entityColor)",
                width: w,
                height: h,
                rgba: &rgba_hurt,
            },
            valkyria_render::headless::ContactSheetTile {
                label: "Night (Empty Hand)",
                width: w,
                height: h,
                rgba: &rgba_night,
            },
            valkyria_render::headless::ContactSheetTile {
                label: "Night + Dynamic Handheld Torch",
                width: w,
                height: h,
                rgba: &rgba_torch,
            },
        ];
        valkyria_render::headless::stitch_contact_sheet_png(
            &feat_tiles,
            2,
            Path::new(&feat_path),
        )
        .expect("write shaders features sheet");
    }
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

/// Wave 13A verification: proves `ClientWorld::content_version` immediately invalidates
/// cross-frame persistent `CachedGpuNametags` LOS occlusion and `CachedEntityLightBlocks` on
/// the very next frame with zero wall-clock waiting or camera motion, AND proves
/// `ensure_builtin_reference_shaderpack` self-heals zero-byte archives without overwriting edits.
#[test]
fn world_content_version_invalidates_session_caches_and_reference_pack_self_heals() {
    // 1) Self-healing check for built-in reference shaderpack
    let tmp = std::env::temp_dir().join("valkyria_wave13a_ref_heal_test");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("mkdir");
    let zip_path = tmp.join(valkyria_render::shaderpack::reference_pack::REFERENCE_PACK_FILENAME);
    std::fs::write(&zip_path, b"").expect("write 0-byte corrupt stub");
    let healed = valkyria_render::shaderpack::reference_pack::ensure_builtin_reference_shaderpack(&tmp)
        .expect("self-heal 0-byte archive");
    assert_eq!(healed, zip_path);
    assert!(
        std::fs::metadata(&zip_path).expect("stat").len() > 2048,
        "0-byte reference shaderpack zip must be automatically rewritten"
    );
    // Existing non-empty user-edited file must NOT be overwritten
    std::fs::write(&zip_path, b"USER_CUSTOM_EDIT").expect("simulate user edit");
    valkyria_render::shaderpack::reference_pack::ensure_builtin_reference_shaderpack(&tmp)
        .expect("preserve non-empty zip");
    assert_eq!(
        std::fs::read(&zip_path).expect("read"),
        b"USER_CUSTOM_EDIT",
        "Non-empty user-edited reference zip must be preserved"
    );
    let _ = std::fs::remove_dir_all(&tmp);

    // 2) Live GameSession world.content_version cache invalidation check
    let mut world = ClientWorld::new();
    let mut col = valkyria_world::ChunkColumn::new(valkyria_core::ChunkPos::new(0, 0));
    for z in 0..16 {
        for x in 0..16 {
            col.set_block(x, 63, z, 1 << 4);
        }
    }
    // Populate section 4 (y=64..79) with dark block light and full sky light
    let mut sec4 = valkyria_world::ChunkSection::new_empty();
    for z in 0..16 {
        for x in 0..16 {
            for y in 0..16 {
                sec4.set_sky_light(x, y, z, 15);
                sec4.set_block_light(x, y, z, 0);
            }
        }
    }
    col.sections[4] = Some(sec4);
    world.chunks.insert(valkyria_core::ChunkPos::new(0, 0), col);
    world.bump_content_version();

    let dummy_atlas = Arc::new(valkyria_assets::BlockAtlas {
        width: 16,
        height: 16,
        tile_size: 16,
        grid_cols: 1,
        rgba: vec![255; 16 * 16 * 4],
        tiles: std::collections::HashMap::new(),
    });
    let dummy_icons = Arc::new(valkyria_assets::block_icons::BlockIconAtlas::empty());
    let (client, _s2c, _c2s, _conn) = valkyria_protocol::ProtocolClient::in_memory_pair();
    let info = valkyria_protocol::LoginInfo {
        uuid: "00000000-0000-3000-8000-000000000013".to_owned(),
        username: "CacheTester".to_owned(),
    };
    let mut session = GameSession::connect_with_client(
        "127.0.0.1",
        25565,
        client,
        info,
        Arc::clone(&dummy_atlas),
        Arc::clone(&dummy_atlas),
        dummy_icons,
    )
    .expect("in-memory session");
    session.spawned = true;
    session.self_entity_id = 1;
    session.gamemode = 1;
    session.physics.pos_x = 8.5;
    session.physics.pos_y = 64.0;
    session.physics.pos_z = 4.5;
    session.physics.prev_pos_x = 8.5;
    session.physics.prev_pos_y = 64.0;
    session.physics.prev_pos_z = 4.5;
    session.entities.spawn_player(
        300,
        [9u8; 16],
        "WallTarget".to_owned(),
        8 * 32 + 16,
        64 * 32,
        10 * 32 + 16,
        0,
        0,
    );

    let mut in_state = SessionInputState::default();
    let (cam_yaw_rad, cam_pitch_rad) = valkyria_render::mc_yaw_pitch_to_camera(0.0, 0.0);
    let mut fi = FrameInput::default();
    fi.display_width = 1280;
    fi.display_height = 720;
    fi.yaw_rad = cam_yaw_rad;
    fi.pitch_rad = cam_pitch_rad;
    let kb = LiveKeyBindings::default();
    let mut cam = CameraState {
        pos: [8.5, 65.62, 4.5],
        yaw_rad: cam_yaw_rad,
        pitch_rad: cam_pitch_rad,
    };
    let mut ex = FrameExtras::default();

    // Frame 1: clear LOS -> nametag text_alpha > 0.85, entity block_light == 0
    session.update_with_app_state_into(
        &mut world, &mut cam, &fi, 1.0 / 60.0, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex,
    );
    let alpha_open = ex
        .gpu_nametags
        .as_ref()
        .and_then(|nt| nt.anchors.first())
        .map(|a| a[3])
        .expect("WallTarget nametag anchor must exist");
    assert!(
        alpha_open > 0.85,
        "Unoccluded nametag should have high alpha, got {alpha_open}"
    );
    let light_dark_bl = (ex
        .gpu_entity_boxes
        .first()
        .expect("WallTarget GPU boxes must exist")
        .meta_packed
        >> 12)
        & 0xF;
    assert_eq!(light_dark_bl, 0, "Expected dark block light initially");

    // Place solid stone wall directly between camera (z=4.5) and WallTarget (z=10.5)
    world.set_block(8, 65, 7, 1 << 4);
    world.set_block(8, 66, 7, 1 << 4);
    world.set_block(8, 67, 7, 1 << 4);

    // Frame 2 (same camera, same player, 0 ms elapsed): LOS cache MUST invalidate immediately!
    session.update_with_app_state_into(
        &mut world, &mut cam, &fi, 1.0 / 60.0, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex,
    );
    let alpha_blocked = ex
        .gpu_nametags
        .as_ref()
        .and_then(|nt| nt.anchors.first())
        .map(|a| a[3])
        .expect("occluded nametag anchor");
    assert!(
        alpha_blocked > 0.0 && alpha_blocked < 0.45,
        "Occluded nametag must immediately dim when world.set_block places a wall! open={alpha_open} blocked={alpha_blocked}"
    );

    // Remove wall AND inject bright block light (15) at WallTarget's position via chunk light update
    world.set_block(8, 65, 7, 0);
    world.set_block(8, 66, 7, 0);
    world.set_block(8, 67, 7, 0);
    if let Some(c) = world.chunks.get_mut(&valkyria_core::ChunkPos::new(0, 0))
        && let Some(sec) = c.sections[4].as_mut()
    {
        for y in 0..4 {
            sec.set_block_light(8, y, 10, 15);
        }
    }
    world.bump_content_version();

    // Frame 3: LOS immediately un-dims AND entity block light immediately jumps to 15!
    session.update_with_app_state_into(
        &mut world, &mut cam, &fi, 1.0 / 60.0, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex,
    );
    let alpha_restored = ex
        .gpu_nametags
        .as_ref()
        .and_then(|nt| nt.anchors.first())
        .map(|a| a[3])
        .expect("restored nametag anchor");
    assert!(
        alpha_restored > 0.85,
        "Nametag must immediately restore full alpha when wall is broken! got {alpha_restored}"
    );
    let light_bright_bl = (ex
        .gpu_entity_boxes
        .first()
        .expect("WallTarget GPU boxes")
        .meta_packed
        >> 12)
        & 0xF;
    assert_eq!(
        light_bright_bl, 15,
        "Entity light cache must immediately reflect new block light! dark={light_dark_bl} bright={light_bright_bl}"
    );

    // Wave 15A verification: Scoreboard team prefix + ArmorStand `is_small` metadata hit
    // zero-compare fast path when steady AND immediately invalidate on S3E / S1C mutations!
    let stand_ent = session.entities.spawn_object(
        301,
        78,
        8 * 32 + 16,
        64 * 32,
        9 * 32 + 16,
        0,
        0,
        0,
        0,
        0,
    );
    stand_ent.custom_name = Some("§eHUB HOLO".to_owned());
    stand_ent.custom_name_visible = true;
    stand_ent.height = 1.975;
    session.scoreboard.create_team(
        "vip",
        valkyria_chat::scoreboard::TeamInfo {
            display_name: "VIP".to_owned(),
            prefix: "§a[VIP] ".to_owned(),
            suffix: String::new(),
            friendly_flags: 0,
            name_tag_visibility: valkyria_chat::scoreboard::NameTagVisibility::Always,
            color: None,
        },
        ["WallTarget"],
    );
    session.update_with_app_state_into(
        &mut world, &mut cam, &fi, 1.0 / 60.0, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex,
    );
    let v_vip = ex.gpu_nametags.as_ref().expect("vip nametags").mesh_version;
    let stand_y_tall = ex.gpu_nametags.as_ref().unwrap().anchors[1][1];
    // Steady frame with active Scoreboard team MUST hit fast path (mesh_version unchanged, 0 verts rebuilt)!
    session.update_with_app_state_into(
        &mut world, &mut cam, &fi, 1.0 / 60.0, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex,
    );
    let nt_steady = ex.gpu_nametags.as_ref().expect("steady nametags");
    assert_eq!(nt_steady.mesh_version, v_vip);
    assert!(nt_steady.verts.is_empty(), "steady frame with teams must hit GPU nametag cache!");
    // Mutating team prefix via S3E must immediately bump mesh_version!
    session.scoreboard.update_team(
        "vip",
        valkyria_chat::scoreboard::TeamInfo {
            display_name: "MVP".to_owned(),
            prefix: "§b[MVP] ".to_owned(),
            suffix: String::new(),
            friendly_flags: 0,
            name_tag_visibility: valkyria_chat::scoreboard::NameTagVisibility::Always,
            color: None,
        },
    );
    session.update_with_app_state_into(
        &mut world, &mut cam, &fi, 1.0 / 60.0, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex,
    );
    let v_mvp = ex.gpu_nametags.as_ref().expect("mvp nametags").mesh_version;
    assert!(v_mvp > v_vip, "Scoreboard team update must immediately invalidate nametag mesh!");
    // Toggling ArmorStand `is_small` via S1C must immediately lower the hologram Y anchor!
    session.extended_entities.apply_metadata_with_kind(
        301,
        &valkyria_entities::EntityKind::Object(78),
        &[valkyria_entities::living_state::MetadataEntry {
            index: 10,
            value: valkyria_entities::living_state::MetadataValue::Byte(0x01),
        }],
    );
    session.update_with_app_state_into(
        &mut world, &mut cam, &fi, 1.0 / 60.0, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex,
    );
    let stand_y_small = ex.gpu_nametags.as_ref().unwrap().anchors[1][1];
    assert!(
        stand_y_small < stand_y_tall - 0.5,
        "Small ArmorStand S1C flag must immediately lower hologram Y anchor! tall={stand_y_tall} small={stand_y_small}"
    );
}

#[test]
fn steady_entities_retained_boxes_and_glint_match_uncached_pixel_for_pixel() {
    let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if !jar_path.exists() {
        return;
    }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        jar_path,
        &[],
        None,
        "en_US",
        0,
    )
    .expect("build reload snapshot");
    let mut world = ClientWorld::generate_showcase(2);
    // Clear an open plaza at y=65..78 so every Player, ArmorStand, ItemFrame, Mob, and TileEntity
    // is 100% unobstructed in the 640x360 viewport!
    for x in 0..=16 {
        for z in 6..=20 {
            world.set_block(x, 64, z, 1 << 4);
            for y in 65..=78 {
                world.set_block(x, y, z, 0);
            }
        }
    }
    let (client, _s2c, _c2s, _conn) = valkyria_protocol::ProtocolClient::in_memory_pair();
    let info = valkyria_protocol::LoginInfo {
        uuid: "00000000-0000-3000-8000-000000000099".to_owned(),
        username: "ParityPlayer".to_owned(),
    };
    let mut session = GameSession::connect_with_client(
        "127.0.0.1",
        25565,
        client,
        info,
        Arc::clone(&snapshot.block_atlas),
        Arc::clone(&snapshot.item_atlas),
        Arc::clone(&snapshot.block_icon_atlas),
    )
    .expect("in-memory session");
    session.spawned = true;
    session.self_entity_id = 1;
    session.gamemode = 1;
    session.physics.pos_x = 8.0;
    session.physics.pos_y = 65.0;
    session.physics.pos_z = 8.0;
    session.physics.prev_pos_x = 8.0;
    session.physics.prev_pos_y = 65.0;
    session.physics.prev_pos_z = 8.0;
    session.physics.yaw = 0.0;
    session.physics.pitch = 10.0;

    let make_ench = |id: i16| {
        let mut nbt = valkyria_nbt::NbtCompound::new();
        nbt.insert("ench", valkyria_nbt::NbtTag::List(vec![]));
        valkyria_protocol::ItemStack {
            item_id: id,
            count: 1,
            damage: 0,
            nbt: Some(nbt),
        }
    };
    let mut nid = 500i32;
    // 4 enchanted diamond-armored Players holding enchanted diamond swords
    for i in 0..4 {
        let id = nid;
        nid += 1;
        let mut uuid = [0u8; 16];
        uuid[0] = (i + 1) as u8;
        session.entities.spawn_player(
            id,
            uuid,
            format!("P{i}"),
            ((5.0 + i as f64 * 2.0) * 32.0) as i32,
            (65.0 * 32.0) as i32,
            (13.0 * 32.0) as i32,
            0,
            0,
        );
        for &(slot, item) in &[(0i16, 276i16), (1, 313), (2, 312), (3, 311), (4, 310)] {
            session.extended_entities.set_equipment(id, slot, Some(make_ench(item)));
        }
    }
    // 4 ArmorStands (2 visible w/ skull, 2 invisible holograms)
    for i in 0..4 {
        let id = nid;
        nid += 1;
        let ent = session.entities.spawn_object(
            id,
            78,
            ((5.0 + i as f64 * 1.8) * 32.0) as i32,
            (65.0 * 32.0) as i32,
            (16.0 * 32.0) as i32,
            0,
            0,
            0,
            0,
            0,
        );
        if i >= 2 {
            ent.invisible = true;
        } else {
            session.extended_entities.set_equipment(
                id,
                4,
                Some(valkyria_protocol::ItemStack {
                    item_id: 397,
                    count: 1,
                    damage: 3,
                    nbt: None,
                }),
            );
        }
    }
    // 4 ItemFrames w/ swords & maps
    for i in 0..4 {
        let id = nid;
        nid += 1;
        session.entities.spawn_object_with_data(
            id,
            71,
            ((6.0 + i as f64) * 32.0) as i32,
            (66.0 * 32.0) as i32,
            (18.0 * 32.0) as i32,
            0,
            0,
            0,
            0,
            0,
            0,
        );
        session.extended_entities.apply_metadata_with_kind(
            id,
            &valkyria_entities::EntityKind::Object(71),
            &[valkyria_entities::living_state::MetadataEntry {
                index: 8,
                value: valkyria_entities::living_state::MetadataValue::ItemStack(Some(
                    valkyria_protocol::ItemStack {
                        item_id: if i < 2 { 358 } else { 276 },
                        count: 1,
                        damage: 0,
                        nbt: None,
                    },
                )),
            }],
        );
    }
    // 6 Mobs including Zombie (54) & Skeleton (51)
    for (i, &mid) in [54u8, 51, 50, 52, 90, 120].iter().enumerate() {
        let id = nid;
        nid += 1;
        session.entities.spawn_mob(
            id,
            mid,
            ((4.0 + i as f64 * 1.5) * 32.0) as i32,
            (65.0 * 32.0) as i32,
            (14.5 * 32.0) as i32,
            0,
            0,
            0,
            0,
            0,
            0,
        );
    }
    // 2 TileEntities (Chest + Sign) to also test merged TE + steady entity retained packs!
    let bp_chest = valkyria_core::BlockPos::new(6, 65, 11);
    world.set_block(bp_chest.x, bp_chest.y, bp_chest.z, (54 << 4) | 2);
    session.tile_entities.insert(
        bp_chest,
        valkyria_world::tile_entity_store::TileEntityData::from_block_id(54).unwrap(),
    );
    let bp_sign = valkyria_core::BlockPos::new(10, 65, 11);
    world.set_block(bp_sign.x, bp_sign.y, bp_sign.z, (63 << 4) | 8);
    session.tile_entities.insert(
        bp_sign,
        valkyria_world::tile_entity_store::TileEntityData::Sign {
            lines: ["Steady".into(), "Parity".into(), "Check".into(), "1.8.9".into()],
        },
    );

    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let mut renderer = valkyria_render::HeadlessRenderer::new(640, 360, resources);
    renderer.mesh_and_upload_world(&world, valkyria_render::mesher::MesherOptions::default());

    let (yr, pr) = valkyria_render::mc_yaw_pitch_to_camera(0.0, 10.0);
    let mut cam = CameraState {
        pos: [8.0, 66.62, 8.0],
        yaw_rad: yr,
        pitch_rad: pr,
    };
    let mut fi = FrameInput::default();
    fi.display_width = 640;
    fi.display_height = 360;
    fi.yaw_rad = yr;
    fi.pitch_rad = pr;
    fi.camera_right = [1.0, 0.0, 0.0];
    fi.camera_up = [0.0, 1.0, 0.0];
    let mut in_state = SessionInputState::default();
    let kb = LiveKeyBindings::default();
    let freeze_glint = Some(valkyria_render::glint_and_fb_capture::GlintStyle {
        rgba: [0.5, 0.25, 0.8, 1.0],
        speed: 0.0,
    });

    // Frame 1: uncached full per-entity loop (`dt = 0.0` keeps `partial_ticks == 0.0` identical!)
    let mut ex1 = FrameExtras::default();
    session.update_with_app_state_into(
        &mut world, &mut cam, &fi, 0.0, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex1,
    );
    ex1.glint_style = freeze_glint;
    let (_, rgba_f1) = renderer
        .render_vk_fast_rgba(
            cam.pos, 0.0, 10.0, 70.0, &ex1, Some(session.current_lightmap_params()), [0.5, 0.9], &[],
        )
        .expect("vk_fast frame 1");

    // Frame 2 builds `CachedSteadyEntities`; Frame 3 hits steady snapshot & merged GPU VRAM packs!
    let mut ex3 = FrameExtras::default();
    for _ in 0..2 {
        ex3.clear_for_reuse();
        session.update_with_app_state_into(
            &mut world, &mut cam, &fi, 0.0, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex3,
        );
    }
    ex3.glint_style = freeze_glint;
    let (ret_boxes_len, ret_glint_count) = {
        let ret_pack = ex3
            .retained_entity_boxes
            .as_ref()
            .expect("steady frame must populate merged RetainedEntityBoxPack");
        (ret_pack.boxes.len(), ret_pack.glint_count)
    };
    assert!(
        ret_glint_count > 0,
        "enchanted armor on steady players must be retained in VRAM! glint_count={}",
        ret_glint_count
    );
    let (_, rgba_f3_vk) = renderer
        .render_vk_fast_rgba(
            cam.pos, 0.0, 10.0, 70.0, &ex3, Some(session.current_lightmap_params()), [0.5, 0.9], &[],
        )
        .expect("vk_fast frame 3");
    let (_, rgba_f3_wgpu) = renderer
        .render_rgba(
            cam.pos, 0.0, 10.0, 70.0, &ex3, Some(session.current_lightmap_params()), [0.5, 0.9], &[],
        )
        .expect("wgpu frame 3");

    let diff_steady = valkyria_render::compare_frames(&rgba_f1, &rgba_f3_vk);
    let diff_backends = valkyria_render::compare_frames(&rgba_f3_vk, &rgba_f3_wgpu);
    // Confirm the retained entities are visibly rendered in the viewport (non-trivial scene)!
    ex3.retained_entity_boxes = None;
    ex3.gpu_entity_boxes.clear();
    ex3.gpu_entity_glint_boxes.clear();
    let (_, rgba_no_ents) = renderer
        .render_vk_fast_rgba(
            cam.pos, 0.0, 10.0, 70.0, &ex3, Some(session.current_lightmap_params()), [0.5, 0.9], &[],
        )
        .expect("vk_fast without entities");
    let ent_vis = valkyria_render::compare_frames(&rgba_f3_vk, &rgba_no_ents);
    eprintln!(
        "STEADY_ENTITY_PARITY: uncached_vs_steady(max={}, frac={:.6}) vk_vs_wgpu(max={}, frac={:.6}) ent_vis_mse={:.1} retained_boxes={} retained_glint={}",
        diff_steady.max_abs_diff,
        diff_steady.diff_pixel_fraction,
        diff_backends.max_abs_diff,
        diff_backends.diff_pixel_fraction,
        ent_vis.mse,
        ret_boxes_len,
        ret_glint_count,
    );
    assert!(
        ent_vis.mse > 20.0,
        "Test entities must be visibly rendered in the plaza viewport! mse={}",
        ent_vis.mse
    );
    assert_eq!(
        diff_steady.max_abs_diff, 0,
        "CachedSteadyEntities must be 100% pixel-identical to full per-entity loop!"
    );
    assert_eq!(
        diff_backends.max_abs_diff, 0,
        "RetainedEntityBoxPack w/ glint must match bit-for-bit between VkFast and wgpu!"
    );

    // Moving 1 player (`S18` teleport + 3 vanilla interp ticks) must immediately invalidate snapshot!
    session.entities.apply_teleport(
        500,
        (8.0 * 32.0) as i32,
        (65.0 * 32.0) as i32,
        (10.0 * 32.0) as i32,
        0,
        0,
        true,
    );
    for _ in 0..3 {
        session.entities.tick_all();
    }
    ex3.clear_for_reuse();
    session.update_with_app_state_into(
        &mut world, &mut cam, &fi, 0.025, 60.0, &mut in_state, &kb, false, false, false, 8, true, &mut ex3,
    );
    ex3.glint_style = freeze_glint;
    let (_, rgba_moved) = renderer
        .render_vk_fast_rgba(
            cam.pos, 0.0, 10.0, 70.0, &ex3, Some(session.current_lightmap_params()), [0.5, 0.9], &[],
        )
        .expect("vk_fast after player teleport");
    let diff_moved = valkyria_render::compare_frames(&rgba_f3_vk, &rgba_moved);
    eprintln!(
        "STEADY_ENTITY_INVALIDATE: moved_max={} moved_mse={:.2}",
        diff_moved.max_abs_diff, diff_moved.mse
    );
    assert!(
        diff_moved.max_abs_diff > 20 && diff_moved.mse > 2.0,
        "Teleporting a steady player must immediately invalidate snapshot and update frame! max={} mse={}",
        diff_moved.max_abs_diff,
        diff_moved.mse
    );
}
