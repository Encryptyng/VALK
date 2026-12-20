use super::*;
use crate::vanilla_hud::calc_gui_scale;

fn assert_valid_batches(batches: &ScreenDrawBatches) {
    assert!(!batches.is_empty(), "screen draw batches must not be empty");
    for (idx, (tex, list)) in batches.batches.iter().enumerate() {
        assert!(!list.is_empty(), "batch {idx} ({tex:?}) should not be empty");
        assert_eq!(list.vertices.len() % 4, 0);
        assert_eq!(list.indices.len() % 6, 0);
        assert_eq!(list.vertices.len(), list.quad_count() * 4);

        let vlen = list.vertices.len() as u32;
        for &i in &list.indices {
            assert!(i < vlen, "batch {idx} index {i} out of bounds ({vlen})");
        }
        for v in &list.vertices {
            assert!(v.pos[0].is_finite() && v.pos[1].is_finite());
            assert!(v.uv[0].is_finite() && v.uv[1].is_finite());
            for c in v.color {
                assert!(c.is_finite() && (0.0..=1.0).contains(&c));
            }
            if *tex == ScreenTexture::OptionsBackground {
                assert!(
                    (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                    "OptionsBackground UVs must stay strictly inside [0, 1] for ClampToEdge, got {:?}",
                    v.uv
                );
            }
        }
    }
}

fn has_texture(batches: &ScreenDrawBatches, tex: ScreenTexture) -> bool {
    batches.batches.iter().any(|(t, _)| *t == tex)
}

fn sample_worlds(count: usize) -> Vec<SavedWorldEntry> {
    (0..count)
        .map(|i| SavedWorldEntry {
            world_name: format!("Survival World {}", i + 1),
            folder_name: format!("survival_{}", i + 1),
            last_played: "12/06/26 5:30 PM".to_string(),
            gamemode: match i % 5 {
                0 => WorldGameMode::Survival,
                1 => WorldGameMode::Hardcore,
                2 => WorldGameMode::Creative,
                3 => WorldGameMode::Adventure,
                _ => WorldGameMode::Spectator,
            },
            cheats_enabled: i % 2 == 1,
            requires_conversion: false,
            version: Some("1.8.9".to_string()),
        })
        .collect()
}

#[test]
fn select_world_layout_hit_testing_scrolling_and_double_click() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let mut state = SelectWorldState::new(sample_worlds(12));

    // Initial state: no selection -> Play/Rename/Delete/Recreate disabled, Create/Cancel enabled.
    assert!(!state.is_button_enabled(SelectWorldButton::PlaySelected));
    assert!(state.is_button_enabled(SelectWorldButton::CreateNewWorld));
    assert!(!state.is_button_enabled(SelectWorldButton::Rename));
    assert!(!state.is_button_enabled(SelectWorldButton::Delete));
    assert!(!state.is_button_enabled(SelectWorldButton::Recreate));
    assert!(state.is_button_enabled(SelectWorldButton::Cancel));

    // Clicking disabled Play button does nothing.
    let (px, py, pw, ph) = select_world_button_rect(res, SelectWorldButton::PlaySelected);
    assert_eq!((pw, ph), (150, 20));
    assert_eq!(
        state.handle_mouse_click(res, ((px + pw / 2) as f32) * gui_scale, ((py + ph / 2) as f32) * gui_scale, 1.0),
        None
    );

    // Verify exact 2-row button widths & non-overlapping positions.
    for (btn, expected_w, expected_y) in [
        (SelectWorldButton::PlaySelected, 150, 240 - 52),
        (SelectWorldButton::CreateNewWorld, 150, 240 - 52),
        (SelectWorldButton::Rename, 72, 240 - 28),
        (SelectWorldButton::Delete, 72, 240 - 28),
        (SelectWorldButton::Recreate, 72, 240 - 28),
        (SelectWorldButton::Cancel, 72, 240 - 28),
    ] {
        let (bx, by, bw, bh) = select_world_button_rect(res, btn);
        assert_eq!(bw, expected_w);
        assert_eq!(bh, 20);
        assert_eq!(by, expected_y);
        assert_eq!(
            select_world_button_at(res, ((bx + bw / 2) as f32) * gui_scale, ((by + bh / 2) as f32) * gui_scale),
            Some(btn)
        );
    }

    // Single-click row 1 selects it and enables selection-dependent buttons.
    let (list_left, top, list_w, _) = select_world_list_bounds(res);
    assert_eq!(list_w, 220);
    let row1_x = ((list_left + 40) as f32) * gui_scale;
    let row1_y = ((top + 4 + 36 + 10) as f32) * gui_scale;
    assert_eq!(
        state.handle_mouse_click(res, row1_x, row1_y, 1.00),
        Some(SelectWorldAction::SelectRow(1))
    );
    assert_eq!(state.selected_index, Some(1));
    assert!(state.is_button_enabled(SelectWorldButton::PlaySelected));
    assert!(state.is_button_enabled(SelectWorldButton::Rename));
    assert!(state.is_button_enabled(SelectWorldButton::Delete));
    assert!(state.is_button_enabled(SelectWorldButton::Recreate));

    // Double-click within 250ms launches PlaySelected(1).
    assert_eq!(
        state.handle_mouse_click(res, row1_x, row1_y, 1.15),
        Some(SelectWorldAction::PlaySelected(1))
    );

    // Mouse wheel scrolling advances by 18px per notch and clamps to max_scroll.
    assert!(state.max_scroll(res) > 0.0);
    assert!(state.scrollbar_thumb_rect(res).is_some());
    state.handle_mouse_wheel(res, -1.0);
    assert!((state.scroll_amount - 18.0).abs() < 1e-4);
    state.handle_mouse_wheel(res, -100.0);
    assert!((state.scroll_amount - state.max_scroll(res)).abs() < 1e-4);

    // Metadata line formatting checks.
    assert_eq!(
        state.worlds[0].metadata_line(),
        "Survival Mode, 1.8.9"
    );
    assert_eq!(
        state.worlds[1].metadata_line(),
        "§4Hardcore Mode!§r, Cheats, 1.8.9"
    );
    assert_eq!(
        state.worlds[0].subtitle_line(),
        "survival_1 (12/06/26 5:30 PM)"
    );

    // Render uses real OptionsBackground (recessed + overlays), GuiWidgets, FontAscii, Solid.
    let batches = build_select_world_screen(res, &state, row1_x, row1_y);
    assert_valid_batches(&batches);
    assert!(has_texture(&batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&batches, ScreenTexture::GuiWidgets));
    assert!(has_texture(&batches, ScreenTexture::FontAscii));
    assert!(has_texture(&batches, ScreenTexture::Solid));

    // Verify both recessed (32/255) and cap (64/255) tints are present in OptionsBackground batches.
    let mut saw_recessed = false;
    let mut saw_cap = false;
    for (tex, list) in &batches.batches {
        if *tex == ScreenTexture::OptionsBackground {
            for v in &list.vertices {
                if v.color == OPTIONS_BG_RECESSED_TINT {
                    saw_recessed = true;
                }
                if v.color == OPTIONS_BG_TINT {
                    saw_cap = true;
                }
            }
        }
    }
    assert!(saw_recessed, "Select World list must use recessed OptionsBackground tint");
    assert!(saw_cap, "Select World header/footer must use normal OptionsBackground tint");
}

#[test]
fn create_world_gamemode_cycle_more_options_and_save_dir_sanitization() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let mut state = CreateWorldState::new();
    state.sync_layout(res);

    // Exact vanilla save-dir sanitization & Windows reserved name wrapping.
    assert_eq!(sanitize_save_dir_name("My/World:1", &[]), "My_World_1");
    assert_eq!(sanitize_save_dir_name("CON", &[]), "_CON_");
    assert_eq!(sanitize_save_dir_name("   ", &[]), "World");
    assert_eq!(
        sanitize_save_dir_name("New World", &["New World", "New World-"]),
        "New World--"
    );
    assert_eq!(parse_world_seed(""), None);
    assert_eq!(parse_world_seed("123456789"), Some(123456789));
    assert_eq!(parse_world_seed("0"), None);
    assert_eq!(parse_world_seed("notch"), Some(105_008_760)); // Exact Java "notch".hashCode()

    // Main view: GameMode visible; More World Options controls hidden.
    assert!(state.is_button_visible(CreateWorldButton::GameMode));
    assert!(!state.is_button_visible(CreateWorldButton::GenerateStructures));
    assert!(!state.is_button_visible(CreateWorldButton::WorldType));
    assert!(!state.is_button_visible(CreateWorldButton::AllowCheats));
    assert!(!state.is_button_visible(CreateWorldButton::BonusChest));

    // Click GameMode: Survival -> Hardcore -> Creative -> Survival.
    let (gx, gy, gw, gh) = create_world_button_rect(res, CreateWorldButton::GameMode);
    let gm_cx = ((gx + gw / 2) as f32) * gui_scale;
    let gm_cy = ((gy + gh / 2) as f32) * gui_scale;
    assert_eq!(
        state.handle_mouse_click(res, gm_cx, gm_cy),
        Some(CreateWorldAction::CycleGameMode(CreateWorldGameMode::Hardcore))
    );
    assert!(state.is_hardcore());

    // Toggle "More World Options..." -> reveals seed & advanced buttons; Hardcore disables Cheats & Bonus Chest.
    let (mx, my, mw, mh) = create_world_button_rect(res, CreateWorldButton::MoreWorldOptions);
    assert_eq!(
        state.handle_mouse_click(res, ((mx + mw / 2) as f32) * gui_scale, ((my + mh / 2) as f32) * gui_scale),
        Some(CreateWorldAction::ToggleMoreOptions(true))
    );
    assert!(state.in_more_world_options);
    assert_eq!(state.button_label(CreateWorldButton::MoreWorldOptions), "Done");
    assert!(state.is_button_visible(CreateWorldButton::GenerateStructures));
    assert!(!state.is_button_enabled(CreateWorldButton::AllowCheats));
    assert!(!state.is_button_enabled(CreateWorldButton::BonusChest));

    // Type seed into focused world_seed_field.
    for ch in "404".chars() {
        assert!(state.handle_char(ch, &[]));
    }
    assert_eq!(state.world_seed_field.text(), "404");

    // Cycle WorldType: Default -> Superflat -> LargeBiomes -> Amplified.
    let (wx, wy, ww, wh) = create_world_button_rect(res, CreateWorldButton::WorldType);
    let wt_cx = ((wx + ww / 2) as f32) * gui_scale;
    let wt_cy = ((wy + wh / 2) as f32) * gui_scale;
    assert_eq!(
        state.handle_mouse_click(res, wt_cx, wt_cy),
        Some(CreateWorldAction::CycleWorldType(CreateWorldType::Superflat))
    );
    assert!(state.is_button_visible(CreateWorldButton::CustomizeType));
    assert_eq!(
        state.handle_mouse_click(res, wt_cx, wt_cy),
        Some(CreateWorldAction::CycleWorldType(CreateWorldType::LargeBiomes))
    );
    assert_eq!(
        state.handle_mouse_click(res, wt_cx, wt_cy),
        Some(CreateWorldAction::CycleWorldType(CreateWorldType::Amplified))
    );

    // Render More World Options view (with Amplified wrapped notice).
    let more_batches = build_create_world_screen(res, &state, wt_cx, wt_cy, 0.1);
    assert_valid_batches(&more_batches);
    assert!(has_texture(&more_batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&more_batches, ScreenTexture::GuiWidgets));
    assert!(has_texture(&more_batches, ScreenTexture::FontAscii));
    assert!(has_texture(&more_batches, ScreenTexture::Solid));

    // Return to main view, cycle Hardcore -> Creative (auto-enables cheats!), then create world.
    state.toggle_more_world_options();
    assert_eq!(
        state.handle_mouse_click(res, gm_cx, gm_cy),
        Some(CreateWorldAction::CycleGameMode(CreateWorldGameMode::Creative))
    );
    assert!(state.allow_cheats);

    let main_batches = build_create_world_screen(res, &state, gm_cx, gm_cy, 0.2);
    assert_valid_batches(&main_batches);

    let Some(CreateWorldAction::CreateWorld(cfg)) = state.handle_enter() else {
        panic!("Enter must emit CreateWorld action when world name is non-empty");
    };
    assert_eq!(cfg.world_name, "New World");
    assert_eq!(cfg.parsed_seed, Some(404));
    assert_eq!(cfg.game_mode, CreateWorldGameMode::Creative);
    assert_eq!(cfg.world_type, CreateWorldType::Amplified);
    assert!(cfg.allow_cheats);
}

#[test]
fn direct_connect_and_add_server_validation_tab_and_rendering() {
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;

    // 1. Direct Connect (`GuiScreenServerList`)
    let mut dc = DirectConnectState::new("");
    assert!(!dc.is_join_enabled());
    assert_eq!(dc.handle_enter(), None);

    // Colon-only address stays disabled (matches Java `":".split(":").length == 0`).
    dc.handle_char(':');
    assert!(!dc.is_join_enabled());
    dc.handle_key(TextFieldKey::Backspace, false, false);

    for ch in "mc.hypixel.net".chars() {
        assert!(dc.handle_char(ch));
    }
    assert!(dc.is_join_enabled());
    assert_eq!(
        dc.handle_enter(),
        Some(DirectConnectAction::JoinServer("mc.hypixel.net".to_string()))
    );

    let (jx, jy, jw, jh) = direct_connect_button_rect(res, DirectConnectButton::JoinServer);
    assert_eq!(
        dc.handle_mouse_click(res, ((jx + jw / 2) as f32) * gui_scale, ((jy + jh / 2) as f32) * gui_scale),
        Some(DirectConnectAction::JoinServer("mc.hypixel.net".to_string()))
    );
    let dc_batches = build_direct_connect_screen(res, &dc, 0.0, 0.0, 0.1);
    assert_valid_batches(&dc_batches);
    assert!(has_texture(&dc_batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&dc_batches, ScreenTexture::GuiWidgets));
    assert!(has_texture(&dc_batches, ScreenTexture::FontAscii));
    assert!(has_texture(&dc_batches, ScreenTexture::Solid));

    // 2. Add/Edit Server (`GuiScreenAddServer`)
    let mut add = AddServerState::default();
    assert_eq!(add.server_name_field.text(), "Minecraft Server");
    assert!(add.server_name_field.is_focused);
    assert!(!add.server_ip_field.is_focused);
    assert!(!add.is_done_enabled()); // IP empty -> Done disabled

    // Tab switches focus to Server Address field.
    add.handle_tab();
    assert!(!add.server_name_field.is_focused);
    assert!(add.server_ip_field.is_focused);

    for ch in "play.minemen.club:25565".chars() {
        assert!(add.handle_char(ch));
    }
    assert!(add.is_done_enabled());

    // Cycle Server Resource Packs: Prompt -> Enabled -> Disabled -> Prompt.
    let (rx, ry, rw, rh) = add_server_button_rect(res, AddServerButton::ResourcePacks);
    let rp_cx = ((rx + rw / 2) as f32) * gui_scale;
    let rp_cy = ((ry + rh / 2) as f32) * gui_scale;
    assert_eq!(
        add.button_label(AddServerButton::ResourcePacks),
        "Server Resource Packs: Prompt"
    );
    assert_eq!(
        add.handle_mouse_click(res, rp_cx, rp_cy),
        Some(AddServerAction::CycleResourcePacks(
            ServerResourcePackMode::Enabled
        ))
    );
    assert_eq!(
        add.handle_mouse_click(res, rp_cx, rp_cy),
        Some(AddServerAction::CycleResourcePacks(
            ServerResourcePackMode::Disabled
        ))
    );
    assert_eq!(
        add.handle_mouse_click(res, rp_cx, rp_cy),
        Some(AddServerAction::CycleResourcePacks(
            ServerResourcePackMode::Prompt
        ))
    );

    let (dx, dy, dw, dh) = add_server_button_rect(res, AddServerButton::Done);
    assert_eq!(
        add.handle_mouse_click(res, ((dx + dw / 2) as f32) * gui_scale, ((dy + dh / 2) as f32) * gui_scale),
        Some(AddServerAction::Save {
            name: "Minecraft Server".to_string(),
            address: "play.minemen.club:25565".to_string(),
            resource_packs: ServerResourcePackMode::Prompt,
        })
    );

    let add_batches = build_add_server_screen(res, &add, rp_cx, rp_cy, 0.2);
    assert_valid_batches(&add_batches);
    assert!(has_texture(&add_batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&add_batches, ScreenTexture::GuiWidgets));
    assert!(has_texture(&add_batches, ScreenTexture::FontAscii));
    assert!(has_texture(&add_batches, ScreenTexture::Solid));
}

#[test]
fn connecting_downloading_terrain_and_disconnected_screens() {
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;

    // 1. Connecting (`GuiConnecting`)
    let mut conn = ConnectingState::new(ConnectingPhase::Connecting);
    assert_eq!(conn.display_status(), "Connecting to the server...");
    conn.phase = ConnectingPhase::LoggingIn;
    assert_eq!(conn.display_status(), "Logging in...");

    let (cx, cy, cw, ch) = connecting_cancel_button_rect(res);
    assert_eq!((cw, ch), (200, 20));
    assert_eq!(
        connecting_action_at(res, ((cx + cw / 2) as f32) * gui_scale, ((cy + ch / 2) as f32) * gui_scale),
        Some(ConnectingAction::Cancel)
    );
    assert_eq!(connecting_action_at(res, 0.0, 0.0), None);

    let conn_batches = build_connecting_screen(
        res,
        &conn,
        ((cx + cw / 2) as f32) * gui_scale,
        ((cy + ch / 2) as f32) * gui_scale,
    );
    assert_valid_batches(&conn_batches);
    assert!(has_texture(&conn_batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&conn_batches, ScreenTexture::GuiWidgets));
    assert!(has_texture(&conn_batches, ScreenTexture::FontAscii));

    // 2. Downloading Terrain (`GuiDownloadTerrain`): background + centered text, no buttons.
    let dl_state = DownloadingTerrainState::default();
    assert_eq!(dl_state.message, "Downloading terrain");
    let dl_batches = build_downloading_terrain_screen(res, &dl_state);
    assert_valid_batches(&dl_batches);
    assert!(has_texture(&dl_batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&dl_batches, ScreenTexture::FontAscii));
    assert!(!has_texture(&dl_batches, ScreenTexture::GuiWidgets));

    // 3. Disconnected (`GuiDisconnected`): wrapped multi-line colored kick reason + button.
    let kick_reason = "§cYou have been disconnected from the server!\n§7Reason: Timed out waiting for keep-alive response after a very long network hiccup on hypixel.net";
    let disc = DisconnectedState::connection_lost(kick_reason);
    let wrapped = disconnected_wrapped_lines(res, &disc.reason);
    assert!(
        wrapped.len() >= 2,
        "expected multi-line wrapped kick reason, got {wrapped:?}"
    );
    // Wrapped continuation line preserves §7 color code
    if wrapped.len() >= 3 {
        assert!(
            wrapped[2].starts_with("§7"),
            "wrapped continuation should preserve §7 formatting, got {:?}",
            wrapped[2]
        );
    }

    let (bx, by, bw, bh) = disconnected_button_rect(res, &disc);
    assert_eq!((bw, bh), (200, 20));
    assert_eq!(
        by,
        240 / 2 + ((wrapped.len() as i32) * FONT_LINE_HEIGHT) / 2 + FONT_LINE_HEIGHT
    );
    assert_eq!(
        disconnected_action_at(res, &disc, ((bx + bw / 2) as f32) * gui_scale, ((by + bh / 2) as f32) * gui_scale),
        Some(DisconnectedAction::BackToServerList)
    );

    let disc_batches = build_disconnected_screen(
        res,
        &disc,
        ((bx + bw / 2) as f32) * gui_scale,
        ((by + bh / 2) as f32) * gui_scale,
    );
    assert_valid_batches(&disc_batches);
    assert!(has_texture(&disc_batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&disc_batches, ScreenTexture::GuiWidgets));
    assert!(has_texture(&disc_batches, ScreenTexture::FontAscii));
}

#[test]
fn word_wrapping_handles_long_unbroken_tokens_and_invalid_resolutions() {
    let long_token = "https://example.com/very/long/unbroken/kick/reason/url/that/exceeds/width";
    let lines = wrap_text_to_width(long_token, 80);
    assert!(lines.len() >= 4);
    for line in &lines {
        assert!(
            measure_unicode_text(1.0, line) <= 80.0,
            "wrapped line exceeded max_width 80: {line:?}"
        );
    }

    // Zero-sized ScaledResolution must produce empty batches cleanly without panicking.
    let zero_res = ScaledResolution {
        display_width: 0,
        display_height: 0,
        scale_factor: 0,
        scaled_width: 0,
        scaled_height: 0,
        scaled_width_d: 0.0,
        scaled_height_d: 0.0,
    };
    assert!(build_select_world_screen(zero_res, &SelectWorldState::default(), 0.0, 0.0).is_empty());
    assert!(
        build_create_world_screen(zero_res, &CreateWorldState::default(), 0.0, 0.0, 0.0)
            .is_empty()
    );
    assert!(
        build_direct_connect_screen(zero_res, &DirectConnectState::default(), 0.0, 0.0, 0.0)
            .is_empty()
    );
    assert!(
        build_add_server_screen(zero_res, &AddServerState::default(), 0.0, 0.0, 0.0).is_empty()
    );
    assert!(
        build_connecting_screen(zero_res, &ConnectingState::default(), 0.0, 0.0).is_empty()
    );
    assert!(
        build_downloading_terrain_screen(zero_res, &DownloadingTerrainState::default())
            .is_empty()
    );
    assert!(
        build_disconnected_screen(zero_res, &DisconnectedState::default(), 0.0, 0.0).is_empty()
    );
}

#[test]
fn select_world_scrollbar_drag_and_entry_fallbacks() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let mut worlds = sample_worlds(10);
    worlds[0].world_name.clear();
    worlds[0].last_played.clear();
    worlds[0].requires_conversion = true;

    assert_eq!(worlds[0].display_title(0), "World 1");
    assert_eq!(worlds[0].subtitle_line(), "survival_1");
    assert_eq!(worlds[0].metadata_line(), "Must be converted!");

    let mut state = SelectWorldState::new(worlds);
    let (sb_x, thumb_y, sb_w, thumb_h) = state
        .scrollbar_thumb_rect(res)
        .expect("10 worlds must require a scrollbar at 240px height");
    assert_eq!(sb_w, SLOT_SCROLLBAR_WIDTH);
    assert!(thumb_h >= SLOT_SCROLLBAR_MIN_THUMB_HEIGHT);

    // Press scrollbar thumb and drag downward -> scroll_amount increases cleanly.
    assert_eq!(
        state.handle_mouse_click(
            res,
            ((sb_x + 2) as f32) * gui_scale,
            ((thumb_y + 4) as f32) * gui_scale,
            1.0
        ),
        Some(SelectWorldAction::ScrollbarPressed)
    );
    assert!(state.is_dragging_scrollbar);
    state.handle_mouse_drag(res, ((thumb_y + 50) as f32) * gui_scale);
    assert!(state.scroll_amount > 0.0);
    assert!(state.scroll_amount <= state.max_scroll(res));
    state.handle_mouse_release();
    assert!(!state.is_dragging_scrollbar);

    // Scrolled rendering keeps all OptionsBackground UVs inside [0.0, 1.0].
    let batches = build_select_world_screen(res, &state, 0.0, 0.0);
    assert_valid_batches(&batches);
}

#[test]
fn empty_fields_disable_submit_buttons_and_connect_failed_helper() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;

    // CreateWorld: clearing name disables "Create New World".
    let mut cw = CreateWorldState::new();
    cw.world_name_field.set_text("");
    assert!(!cw.is_button_enabled(CreateWorldButton::CreateWorld));
    assert_eq!(cw.handle_enter(), None);
    let (cx, cy, cw_w, cw_h) = create_world_button_rect(res, CreateWorldButton::CreateWorld);
    assert_eq!(
        cw.handle_mouse_click(res, ((cx + cw_w / 2) as f32) * gui_scale, ((cy + cw_h / 2) as f32) * gui_scale),
        None
    );

    // AddServer: empty name with valid IP keeps "Done" disabled.
    let mut add = AddServerState::new("", "mc.hypixel.net", ServerResourcePackMode::Enabled);
    assert!(!add.is_done_enabled());
    assert_eq!(add.handle_enter(), None);
    let (dx, dy, dw, dh) = add_server_button_rect(res, AddServerButton::Done);
    assert_eq!(
        add.handle_mouse_click(res, ((dx + dw / 2) as f32) * gui_scale, ((dy + dh / 2) as f32) * gui_scale),
        None
    );

    // DisconnectedState::connect_failed produces valid batches with exact vanilla title.
    let failed = DisconnectedState::connect_failed("Unknown host");
    assert_eq!(failed.title, "Failed to connect to the server");
    let batches = build_disconnected_screen(res, &failed, 0.0, 0.0);
    assert_valid_batches(&batches);
}

#[test]
fn select_world_long_folder_subtitle_fits_within_220px_frame() {
    let fitted = fit_world_subtitle_to_width(
        "New World-------------------------",
        "12/9/26 3:52 PM",
        212.0,
    );
    assert!(
        fitted.ends_with("(12/9/26 3:52 PM)"),
        "timestamp suffix must stay intact: got {fitted:?}"
    );
    assert!(
        measure_unicode_text(1.0, &fitted) <= 212.0,
        "subtitle width {} must fit inside 212px interior of 220px selection box",
        measure_unicode_text(1.0, &fitted)
    );
    assert!(
        fitted.contains("..."),
        "overflowing folder name must be ellipsized: got {fitted:?}"
    );
}
