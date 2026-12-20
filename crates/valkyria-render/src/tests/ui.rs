use super::*;

#[test]
fn hud_and_screen_packing_preserves_painters_order_and_crisp_ndc_bounds() {
    let mut hud = VanillaHudState::default();
    hud.xp_level = 12;
    hud.armor = 10;
    hud.scoreboard.title = "§eDUELS".to_string();
    hud.scoreboard.lines = vec!["§fPing: 20ms".to_string()];

    let res = ScaledResolution::new(1280, 720, 0, false);
    let mut batches = VanillaHudBatches::with_capacity();
    build_vanilla_hud_into(&mut batches, res, &hud);

    let mut screen = ScreenDrawBatches::new();
    screen
        .batch_mut(ScreenTexture::GuiInventory)
        .push_textured_rect(10.0, 10.0, 100.0, 100.0, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    screen
        .batch_mut(ScreenTexture::ItemAtlas)
        .push_textured_rect(20.0, 20.0, 32.0, 32.0, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    screen
        .batch_mut(ScreenTexture::BlockAtlas)
        .push_textured_rect(60.0, 20.0, 32.0, 32.0, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);

    let mut verts = Vec::new();
    let mut indices = Vec::new();
    let mut cmds = Vec::new();
    pack_ui_batches(Some(&batches), Some(&screen), &mut verts, &mut indices, &mut cmds);

    // HUD buckets first (with dedicated crosshair invert_blend command), followed by interactive screen batches
    let textures: Vec<(ScreenTexture, bool)> =
        cmds.iter().map(|c| (c.texture, c.invert_blend)).collect();
    assert_eq!(
        textures,
        vec![
            (ScreenTexture::GuiWidgets, false),
            (ScreenTexture::GuiIcons, false),
            (ScreenTexture::GuiIcons, true),
            (ScreenTexture::Solid, false),
            (ScreenTexture::FontAscii, false),
            (ScreenTexture::GuiInventory, false),
            (ScreenTexture::ItemAtlas, false),
            (ScreenTexture::BlockAtlas, false),
        ]
    );

    // Every index is in bounds and covers contiguous ranges
    let mut expected_start = 0u32;
    for cmd in &cmds {
        assert_eq!(cmd.index_range.start, expected_start);
        assert!(cmd.index_range.end > cmd.index_range.start);
        expected_start = cmd.index_range.end;
    }
    assert_eq!(expected_start as usize, indices.len());
    for &idx in &indices {
        assert!((idx as usize) < verts.len());
    }

    // Verify hotbar bottom edge maps cleanly to NDC y = -1.0 when screen_size = (1280, 720)
    let ui_uniforms = UiUniforms::new(1280.0, 720.0);
    let hotbar_bottom_px = batches.widgets.vertices[2].pos[1];
    let ndc_y = 1.0 - (hotbar_bottom_px / ui_uniforms.screen_size[1]) * 2.0;
    assert!(
        (ndc_y - (-1.0)).abs() < 1e-5,
        "hotbar bottom should sit flush at NDC -1.0, got {ndc_y}"
    );
}

#[test]
fn static_menu_throttle_and_nearest_9_translucent_resort_helpers() {
    // Static menu throttle fires ONLY when screen_open && 0 chunks loaded.
    assert!(should_throttle_static_menu(true, 0));
    assert!(!should_throttle_static_menu(true, 1));
    assert!(!should_throttle_static_menu(false, 0));
    assert!(!should_throttle_static_menu(false, 42));

    // Camera move threshold (> 1.0 block) triggers translucent re-sort cache invalidation.
    assert!(camera_moved_past_threshold(None, [0.0, 64.0, 0.0], TRANSLUCENT_RESORT_DIST_SQ));
    assert!(!camera_moved_past_threshold(
        Some([0.0, 64.0, 0.0]),
        [0.5, 64.0, 0.5],
        TRANSLUCENT_RESORT_DIST_SQ
    ));
    assert!(camera_moved_past_threshold(
        Some([0.0, 64.0, 0.0]),
        [1.1, 64.0, 0.0],
        TRANSLUCENT_RESORT_DIST_SQ
    ));

    // Nearest-15 chunk selector (`MAX_RESORT_TRANSLUCENT_CHUNKS == 15` per `RenderGlobal.java:868`)
    // picks the 15 chunks closest to camera out of a 5×5 grid, including the full 3×3 core.
    let mut grid = Vec::new();
    for z in -2..=2 {
        for x in -2..=2 {
            grid.push(ChunkPos::new(x, z));
        }
    }
    let nearest = select_nearest_translucent_chunks(
        grid.into_iter(),
        [8.0, 64.0, 8.0],
        MAX_RESORT_TRANSLUCENT_CHUNKS,
    );
    assert_eq!(nearest.len(), 15);
    assert_eq!(nearest[0], ChunkPos::new(0, 0));
    assert!(
        nearest[..9]
            .iter()
            .all(|cp| (-1..=1).contains(&cp.x) && (-1..=1).contains(&cp.z)),
        "expected exact 3x3 core first around (0,0), got {nearest:?}"
    );
}

#[test]
fn cyrillic_font_unicode04_texture_resolution_and_ui_packing() {
    // Fallback resolution with no archive returns vanilla's 16x16 missing texture
    let mut no_archive = None;
    let fb = resolve_unicode_page_04_texture(&mut no_archive);
    assert_eq!((fb.width, fb.height), (16, 16));
    assert_eq!(fb.rgba.len(), 16 * 16 * 4);

    // If client.zip exists on disk, loads the real vanilla 256x256 unicode_page_04.png
    let mut real_archive = try_open_vanilla_archive();
    if real_archive.is_some() {
        let real = resolve_unicode_page_04_texture(&mut real_archive);
        assert_eq!((real.width, real.height), (256, 256));
        assert!(real.rgba.iter().any(|&b| b != 0));
    }

    // Packing ScreenDrawBatches with mixed ASCII + Cyrillic preserves FontUnicode04 command
    let mut screen = ScreenDrawBatches::new();
    valkyria_ui::screens::push_screen_text(
        &mut screen,
        4.0,
        8.0,
        2.0,
        "Hi §nПривет",
        [1.0; 4],
        false,
    );
    let mut verts = Vec::new();
    let mut indices = Vec::new();
    let mut cmds = Vec::new();
    pack_ui_batches(None, Some(&screen), &mut verts, &mut indices, &mut cmds);
    let textures: Vec<ScreenTexture> = cmds.iter().map(|c| c.texture).collect();
    assert_eq!(
        textures,
        vec![
            ScreenTexture::FontAscii,
            ScreenTexture::FontUnicode04,
            ScreenTexture::Solid,
        ]
    );
}

#[test]
fn frame_input_chat_editing_keys_and_live_keybindings_capture_rebind() {
    let mut input = FrameInput::default();
    assert!(!input.arrow_left_pressed);
    assert!(!input.arrow_right_pressed);
    assert!(!input.home_pressed);
    assert!(!input.end_pressed);
    assert!(!input.delete_pressed);
    assert_eq!(input.last_pressed_key_name, None);
    assert!(input.held_key_names.is_empty());

    // KeyCode Debug name helper matches canonical winit names
    assert_eq!(keycode_name(KeyCode::KeyW), "KeyW");
    assert_eq!(keycode_name(KeyCode::KeyE), "KeyE");
    assert_eq!(keycode_name(KeyCode::Space), "Space");

    // LiveKeyBindings default movement & live rebinding
    let mut binds = LiveKeyBindings::default();
    input.held_key_names = vec!["KeyW".to_owned(), "Space".to_owned()];
    assert_eq!(
        binds.movement_state(&input),
        (true, false, false, false, true, false, false)
    );

    // Rebind "forward" to "KeyI" via last_pressed_key_name
    input.last_pressed_key_name = Some("KeyI".to_owned());
    assert!(binds.capture_rebind("forward", &input));
    assert_eq!(binds.forward, "KeyI");
    input.held_key_names = vec!["KeyI".to_owned()];
    assert_eq!(
        binds.movement_state(&input),
        (true, false, false, false, false, false, false)
    );

    // Pressing Escape clears the binding (vanilla Controls screen unbind behavior)
    input.last_pressed_key_name = Some("Escape".to_owned());
    assert!(binds.capture_rebind("forward", &input));
    assert_eq!(binds.forward, "");
    assert_eq!(
        binds.movement_state(&input),
        (false, false, false, false, false, false, false)
    );
}

#[test]
fn ui_glint_shader_and_invariant_position_parity() {
    // 1. UI shader binds enchanted_item_glint.png at @binding(3)/(4) and alpha-masks negative alpha quads.
    assert!(RENDER_UI_SHADER_WGSL.contains("@group(0) @binding(3)"));
    assert!(RENDER_UI_SHADER_WGSL.contains("@group(0) @binding(4)"));
    assert!(RENDER_UI_SHADER_WGSL.contains("in.color.a < 0.0"));
    assert!(RENDER_UI_SHADER_WGSL.contains("sampled.a < 0.1"));
    assert!(RENDER_UI_SHADER_WGSL.contains("u_ui._pad.x"));
    assert!(RENDER_UI_SHADER_WGSL.contains("3.0"));
    assert!(RENDER_UI_SHADER_WGSL.contains("4.873"));

    // 2. Both entity.wgsl and GLINT_SHADER_WGSL mark @invariant @builtin(position) for CompareFunction::Equal.
    let entity_wgsl = include_str!("../entity.wgsl");
    assert!(entity_wgsl.contains("@invariant @builtin(position)"));
    assert!(GLINT_SHADER_WGSL.contains("@invariant @builtin(position)"));
}

#[test]
fn main_menu_panorama_cube_and_camera_are_valid_and_rotate() {
    let (verts, indices) = build_main_menu_panorama_mesh();
    assert_eq!(verts.len(), 24);
    assert_eq!(indices.len(), 36);
    for v in &verts {
        assert!(v.pos.iter().all(|c| c.is_finite() && c.abs() == 1.0));
        assert!(v.uv.iter().all(|c| (0.0..=1.0).contains(c)));
        assert_eq!(v.color, [1.0, 1.0, 1.0, 1.0]);
    }
    assert!(indices.iter().all(|&i| (i as usize) < verts.len()));
    // Verify seam continuity between panorama_0 (-Z right edge) and panorama_1 (+X left edge)
    assert_eq!(verts[1].pos, verts[4].pos); // TR of face 0 == TL of face 1
    assert_eq!(verts[2].pos, verts[7].pos); // BR of face 0 == BL of face 1

    let vp0 = build_main_menu_panorama_view_proj(0.0, 16.0 / 9.0);
    let vp1 = build_main_menu_panorama_view_proj(600.0, 16.0 / 9.0);
    assert!(vp0.to_cols_array().iter().all(|c| c.is_finite()));
    assert!(vp1.to_cols_array().iter().all(|c| c.is_finite()));
    assert_ne!(vp0, vp1, "panorama camera must rotate over time");

    let vp_nan = build_main_menu_panorama_view_proj(f32::NAN, f32::NAN);
    assert!(vp_nan.to_cols_array().iter().all(|c| c.is_finite()));
}

#[test]
fn vanilla_panorama_blur_crop_and_hud_unicode_page_packing() {
    // 1. Vanilla 1.8.9 `GuiMainMenu.drawPanorama` cube VP uses 120° FOV, aspect 1.0 (`GuiMainMenu.java:274`)
    let vp_cube = build_main_menu_panorama_view_proj(0.0, 1.0);
    let tan60 = 60.0_f32.to_radians().tan();
    assert!(
        (vp_cube.x_axis.length() - 1.0 / tan60).abs() < 1e-4,
        "120 deg FOV aspect 1.0 projection scale must equal 1/tan(60°)"
    );

    // 2. Vanilla 1.8.9 `GuiMainMenu.renderSkybox` fullscreen crop (`120 / max(w, h)`)
    let [cu, cv] = compute_main_menu_panorama_crop_uv(1920, 1080);
    assert!((cu - 120.0 / 256.0).abs() < 1e-5, "cu={cu}");
    assert!((cv - 67.5 / 256.0).abs() < 1e-5, "cv={cv}");
    let [pu, pv] = compute_main_menu_panorama_crop_uv(720, 1280);
    assert!((pv - 120.0 / 256.0).abs() < 1e-5, "pv={pv}");
    assert!((pu - (720.0 * (120.0 / 1280.0)) / 256.0).abs() < 1e-5, "pu={pu}");

    // 3. `sky_tex.wgsl` contains panorama blur & fullscreen present entrypoints
    let wgsl = include_str!("../sky_tex.wgsl");
    assert!(wgsl.contains("vs_panorama_fullscreen"));
    assert!(wgsl.contains("fs_panorama_blur"));
    assert!(wgsl.contains("fs_panorama_present"));

    // 4. `pack_ui_batches_full` emits `FontUnicodePage(0x26)` for HUD chat Unicode symbols (`★`)
    let mut hud_state = VanillaHudState::default();
    hud_state.chat_lines.push(valkyria_ui::ChatMessage {
        text: "★ BlocksMC Привет".to_owned(),
        age_secs: 0.0,
    });
    let res = ScaledResolution::new(1280, 720, 3, false);
    let mut hud_batches = VanillaHudBatches::with_capacity();
    build_vanilla_hud_into(&mut hud_batches, res, &hud_state);
    let mut verts = Vec::new();
    let mut indices = Vec::new();
    let mut cmds = Vec::new();
    pack_ui_batches_full(
        None,
        false,
        None,
        Some(&hud_batches),
        None,
        None,
        &mut verts,
        &mut indices,
        &mut cmds,
    );
    assert!(
        cmds.iter().any(|c| c.texture == ScreenTexture::FontUnicode04),
        "Cyrillic HUD chat must emit FontUnicode04"
    );
    assert!(
        cmds.iter()
            .any(|c| c.texture == ScreenTexture::FontUnicodePage(0x26)),
        "Star symbol '★' (U+2605) in HUD chat must emit FontUnicodePage(0x26)"
    );

    // 5. Live GPU verification of the 256x256 cube + 7-pass ping-pong blur + fullscreen crop pass
    let jar_path =
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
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
    let res_gpu = RenderResources::from_reload_snapshot(&snapshot, None);
    let mut renderer = HeadlessRenderer::new(128, 72, res_gpu);
    let lm_uv = [15.5 / 16.0; 2];
    let extras0 = FrameExtras {
        main_menu_panorama_timer: Some(0.0),
        ..FrameExtras::default()
    };
    let extras1 = FrameExtras {
        main_menu_panorama_timer: Some(900.0),
        ..FrameExtras::default()
    };
    let (_, rgba0) = renderer
        .render_rgba([0.0, 64.0, 0.0], 0.0, 0.0, 70.0, &extras0, Some(LightmapParams::default()), lm_uv, &[])
        .expect("render blurred main menu panorama t=0");
    let (_, rgba1) = renderer
        .render_rgba([0.0, 64.0, 0.0], 0.0, 0.0, 70.0, &extras1, Some(LightmapParams::default()), lm_uv, &[])
        .expect("render blurred main menu panorama t=900");
    let inv0 = analyze_frame_invariants(&rgba0, 128, 72);
    assert!(
        inv0.black_pixel_ratio < 0.05 && inv0.mean_rgb[2] > 50.0,
        "Blurred panorama must render non-black bright sky/terrain pixels, got black_ratio={} mean={:?}",
        inv0.black_pixel_ratio,
        inv0.mean_rgb
    );
    assert_ne!(
        rgba0, rgba1,
        "Blurred panorama output must visibly rotate between t=0 and t=900"
    );
}

#[test]
fn dynamic_cache_capacities_and_pinned_tab_head_eviction_preserve_steve_alex_and_billboards() {
    // High capacities prevent multiplayer hub billboards (20-100+ maps) and lobby NPCs (64+ skins)
    // from thrashing and falling back to unrelated maps or unknown_pack.png.
    assert!(MAX_MAP_CACHE_ENTRIES >= 1024);
    assert!(MAX_SKIN_CACHE_ENTRIES >= 512);
    assert!(MAX_UI_ICON_CACHE_ENTRIES >= 512);

    // Pinned Steve & Alex tab-head sentinel keys are NEVER selected for LRU eviction even
    // when they sit at the very front of the queue (uploaded first at session startup).
    let mut pinned = HashSet::new();
    pinned.insert(PINNED_TAB_HEAD_STEVE_ICON_KEY);
    pinned.insert(PINNED_TAB_HEAD_ALEX_ICON_KEY);

    let mut order = VecDeque::new();
    order.push_back(PINNED_TAB_HEAD_STEVE_ICON_KEY);
    order.push_back(PINNED_TAB_HEAD_ALEX_ICON_KEY);
    order.push_back(1001);
    order.push_back(1002);
    order.push_back(1003);

    assert_eq!(pop_oldest_unpinned_key(&mut order, &pinned), Some(1001));
    assert_eq!(pop_oldest_unpinned_key(&mut order, &pinned), Some(1002));
    assert_eq!(pop_oldest_unpinned_key(&mut order, &pinned), Some(1003));
    assert_eq!(pop_oldest_unpinned_key(&mut order, &pinned), None);
    assert_eq!(order.len(), 2);
    assert!(order.contains(&PINNED_TAB_HEAD_STEVE_ICON_KEY));
    assert!(order.contains(&PINNED_TAB_HEAD_ALEX_ICON_KEY));
}
