use super::*;
use crate::vanilla_hud::calc_gui_scale;

fn assert_valid_draw_list(draw: &UiDrawList) {
    assert_eq!(draw.indices.len() % 6, 0, "indices must be multiples of 6");
    assert_eq!(draw.vertices.len() % 4, 0, "vertices must be multiples of 4");
    assert_eq!(draw.vertices.len(), draw.quad_count() * 4);
    let vert_count = draw.vertices.len() as u32;
    for &idx in &draw.indices {
        assert!(idx < vert_count, "index {idx} out of bounds ({vert_count})");
    }
    for (i, v) in draw.vertices.iter().enumerate() {
        assert!(v.pos[0].is_finite(), "vertex {i} pos.x non-finite");
        assert!(v.pos[1].is_finite(), "vertex {i} pos.y non-finite");
        assert!(v.uv[0].is_finite(), "vertex {i} uv.x non-finite");
        assert!(v.uv[1].is_finite(), "vertex {i} uv.y non-finite");
        for c in 0..4 {
            assert!(v.color[c].is_finite(), "vertex {i} color[{c}] non-finite");
            assert!(
                (0.0..=1.0).contains(&v.color[c]),
                "vertex {i} color[{c}] out of [0, 1]: {}",
                v.color[c]
            );
        }
    }
}

fn assert_valid_screen_batches(batches: &ScreenDrawBatches) {
    assert!(!batches.is_empty(), "expected non-empty ScreenDrawBatches");
    for (i, (_, list)) in batches.batches.iter().enumerate() {
        assert!(!list.is_empty(), "batch {i} should be pruned if empty");
        assert_valid_draw_list(list);
    }
}

fn center_px(rect: (i32, i32, i32, i32), gui_scale: f32) -> (f32, f32) {
    (
        ((rect.0 + rect.2 / 2) as f32) * gui_scale,
        ((rect.1 + rect.3 / 2) as f32) * gui_scale,
    )
}

#[test]
fn skin_customization_bitmask_clicks_and_render() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;

    // Verify exact C15 ClientSettings displayed_skin_parts bitmasks
    assert_eq!(SkinPart::Cape.bitmask(), 0x01);
    assert_eq!(SkinPart::Jacket.bitmask(), 0x02);
    assert_eq!(SkinPart::LeftSleeve.bitmask(), 0x04);
    assert_eq!(SkinPart::RightSleeve.bitmask(), 0x08);
    assert_eq!(SkinPart::LeftPants.bitmask(), 0x10);
    assert_eq!(SkinPart::RightPants.bitmask(), 0x20);
    assert_eq!(SkinPart::Hat.bitmask(), 0x40);

    let mut state = SkinCustomizationState::default();
    assert_eq!(state.displayed_skin_parts, 0x7F);
    assert_eq!(SkinCustomizationState::from_bitmask(0xFF).bitmask(), 0x7F);

    // Clicking each of the 7 parts toggles its bit off one by one -> reaches 0x00
    for part in SkinPart::ALL {
        let (mx, my) = center_px(skin_part_rect(res, part), gui_scale);
        let act = skin_customization_click_at(res, &state, mx, my);
        assert_eq!(act, Some(SkinCustomizationAction::TogglePart(part, false)));
        assert!(!state.apply(act.unwrap()));
        assert!(!state.is_enabled(part));
    }
    assert_eq!(state.displayed_skin_parts, 0x00);

    // Clicking Cape again enables bit 0x01
    let (cx, cy) = center_px(skin_part_rect(res, SkinPart::Cape), gui_scale);
    let act = skin_customization_click_at(res, &state, cx, cy).unwrap();
    assert_eq!(act, SkinCustomizationAction::TogglePart(SkinPart::Cape, true));
    state.apply(act);
    assert_eq!(state.displayed_skin_parts, SKIN_PART_CAPE);

    // Clicking Done returns Done
    let (dx, dy) = center_px(skin_done_rect(res), gui_scale);
    let done = skin_customization_click_at(res, &state, dx, dy).unwrap();
    assert_eq!(done, SkinCustomizationAction::Done);
    assert!(state.apply(done));
    assert_eq!(skin_customization_click_at(res, &state, 0.0, 0.0), None);

    let batches = build_skin_customization_screen(res, &state, dx, dy);
    assert_valid_screen_batches(&batches);
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::OptionsBackground));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::GuiWidgets));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::FontAscii));
}

#[test]
fn chat_options_all_ten_controls_and_render() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;

    let mut state = ChatOptionsState::default();
    assert_eq!(state.visibility, ChatVisibility::Full);
    assert_eq!(state.width_px(), 320);
    assert_eq!(state.focused_height_px(), 180);
    assert_eq!(state.unfocused_height_px(), 90);

    // Cycle visibility Full -> System -> Hidden -> Full
    let (vx, vy) = center_px(chat_option_rect(res, ChatOptionControl::Visibility), gui_scale);
    let a1 = chat_options_click_at(res, &state, vx, vy).unwrap();
    assert_eq!(a1, ChatOptionsAction::CycleVisibility(ChatVisibility::System));
    state.apply(a1);
    assert_eq!(format_chat_option_text(ChatOptionControl::Visibility, &state), "Chat: Commands Only");

    let a2 = chat_options_click_at(res, &state, vx, vy).unwrap();
    assert_eq!(a2, ChatOptionsAction::CycleVisibility(ChatVisibility::Hidden));
    state.apply(a2);
    assert_eq!(format_chat_option_text(ChatOptionControl::Visibility, &state), "Chat: Hidden");

    // Toggle booleans
    for (ctrl, check) in [
        (ChatOptionControl::Colors, ChatOptionsAction::ToggleColors(false)),
        (ChatOptionControl::WebLinks, ChatOptionsAction::ToggleWebLinks(false)),
        (ChatOptionControl::PromptLinks, ChatOptionsAction::TogglePromptLinks(false)),
        (ChatOptionControl::ReducedDebugInfo, ChatOptionsAction::ToggleReducedDebugInfo(true)),
    ] {
        let (mx, my) = center_px(chat_option_rect(res, ctrl), gui_scale);
        let act = chat_options_click_at(res, &state, mx, my).unwrap();
        assert_eq!(act, check);
        assert!(!state.apply(act));
    }

    // Click midpoint of every slider
    for ctrl in [
        ChatOptionControl::Opacity,
        ChatOptionControl::Scale,
        ChatOptionControl::FocusedHeight,
        ChatOptionControl::UnfocusedHeight,
        ChatOptionControl::Width,
    ] {
        let (mx, my) = center_px(chat_option_rect(res, ctrl), gui_scale);
        let act = chat_options_click_at(res, &state, mx, my).unwrap();
        assert!(!state.apply(act));
    }
    assert!((state.opacity - 0.5).abs() < 0.05);
    assert!((state.scale - 0.5).abs() < 0.05);
    assert!((state.focused_height - 0.5).abs() < 0.05);
    assert!((state.unfocused_height - 0.5).abs() < 0.05);
    assert!((state.width - 0.5).abs() < 0.05);

    // Done button
    let (dx, dy) = center_px(chat_options_done_rect(res), gui_scale);
    let done = chat_options_click_at(res, &state, dx, dy).unwrap();
    assert_eq!(done, ChatOptionsAction::Done);
    assert!(state.apply(done));

    let batches = build_chat_options_screen(res, &state, dx, dy);
    assert_valid_screen_batches(&batches);
}

#[test]
fn flat_world_layers_removal_and_all_eight_vanilla_189_presets() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;

    // Verify all 8 vanilla 1.8.9 presets exist (`GuiFlatPresets.java:141-221`; no 1.9+ "The Void")
    assert_eq!(FlatPreset::ALL.len(), 8);
    let expected_names = [
        "Classic Flat",
        "Tunnelers' Dream",
        "Water World",
        "Overworld",
        "Snowy Kingdom",
        "Bottomless Pit",
        "Desert",
        "Redstone Ready",
    ];
    for (preset, name) in FlatPreset::ALL.iter().zip(expected_names.iter()) {
        assert_eq!(preset.name(), *name);
        assert!(!preset.layers().is_empty());
        assert!(preset.preset_code().starts_with("3;"));
    }
    assert!(
        FlatPreset::TunnelersDream.preset_code().contains("dungeon"),
        "Tunnelers' Dream must include vanilla `dungeon` feature (`GuiFlatPresets.java:155`)"
    );

    let mut state = FlatWorldState::new();
    assert_eq!(state.layers.len(), 3);
    assert_eq!(state.total_height(), 4);
    assert!(!state.can_remove_layer());

    // Remove Layer is disabled until a layer is selected
    let (rx, ry) = center_px(flat_remove_layer_rect(res), gui_scale);
    assert_eq!(flat_world_click_at(res, &state, rx, ry), None);

    // Click first layer row in viewport
    let row0_x = ((res.scaled_width as i32) / 2) as f32 * gui_scale;
    let row0_y = ((FLAT_LIST_TOP + 12) as f32) * gui_scale;
    let sel = flat_world_click_at(res, &state, row0_x, row0_y).unwrap();
    assert_eq!(sel, FlatWorldAction::SelectLayer(0));
    state.apply(sel);
    assert!(state.can_remove_layer());

    // Now Remove Layer removes the top grass layer
    let rem = flat_world_click_at(res, &state, rx, ry).unwrap();
    assert_eq!(rem, FlatWorldAction::RemoveLayer);
    state.apply(rem);
    assert_eq!(state.layers.len(), 2);
    assert_eq!(state.total_height(), 3);

    // Open Presets sub-screen
    let (px, py) = center_px(flat_presets_button_rect(res), gui_scale);
    let open = flat_world_click_at(res, &state, px, py).unwrap();
    assert_eq!(open, FlatWorldAction::OpenPresets);
    state.apply(open);
    assert!(state.showing_presets);

    // Render Presets screen
    let presets_batches = build_flat_world_screen(res, &state, px, py, 0.2);
    assert_valid_screen_batches(&presets_batches);

    // Select Tunnelers' Dream (row 1) and click Use Preset
    let preset_row1_y = ((FLAT_PRESETS_LIST_TOP + 4 + FLAT_PRESETS_ROW_HEIGHT + 8) as f32) * gui_scale;
    let pick = flat_world_click_at(res, &state, row0_x, preset_row1_y).unwrap();
    assert_eq!(pick, FlatWorldAction::SelectPreset(FlatPreset::TunnelersDream));
    state.apply(pick);

    let (ux, uy) = center_px(flat_use_preset_rect(res), gui_scale);
    let use_act = flat_world_click_at(res, &state, ux, uy).unwrap();
    assert_eq!(use_act, FlatWorldAction::UsePreset(FlatPreset::TunnelersDream));
    state.apply(use_act);
    assert!(!state.showing_presets);
    assert_eq!(state.total_height(), 237);

    let main_batches = build_flat_world_screen(res, &state, 0.0, 0.0, 0.5);
    assert_valid_screen_batches(&main_batches);

    // Done and Cancel buttons
    let (dx, dy) = center_px(flat_done_button_rect(res), gui_scale);
    assert_eq!(flat_world_click_at(res, &state, dx, dy), Some(FlatWorldAction::Done));
    let (cx, cy) = center_px(flat_cancel_button_rect(res), gui_scale);
    assert_eq!(flat_world_click_at(res, &state, cx, cy), Some(FlatWorldAction::Cancel));
}

#[test]
fn rename_world_field_validation_clicks_and_render() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;

    let mut state = RenameWorldState::new("MyWorld", "Survival World");
    assert!(state.can_rename());

    // Clicking field emits FocusField
    let (fx, fy) = center_px(rename_world_field_rect(res), gui_scale);
    assert_eq!(rename_world_click_at(res, &state, fx, fy), Some(RenameWorldAction::FocusField));

    // Clicking Rename emits Rename("Survival World")
    let (rx, ry) = center_px(rename_world_confirm_rect(res), gui_scale);
    assert_eq!(
        rename_world_click_at(res, &state, rx, ry),
        Some(RenameWorldAction::Rename("Survival World".to_string()))
    );

    // Blank name disables Rename button
    state.name_field.set_text("   ");
    assert!(!state.can_rename());
    assert_eq!(rename_world_click_at(res, &state, rx, ry), None);

    // Cancel always works
    let (cx, cy) = center_px(rename_world_cancel_rect(res), gui_scale);
    assert_eq!(rename_world_click_at(res, &state, cx, cy), Some(RenameWorldAction::Cancel));

    let batches = build_rename_world_screen(res, &state, cx, cy, 0.1);
    assert_valid_screen_batches(&batches);
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::OptionsBackground));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::GuiWidgets));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::FontAscii));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::Solid));
}

#[test]
fn spectator_hud_wheel_slots_fade_and_render() {
    let res = calc_gui_scale(1280, 720, 0);

    let mut state = SpectatorHudState::new();
    // Closed -> empty draw batches
    assert!(build_spectator_hud(res, &state).is_empty());

    state.open_root();
    assert!(state.open);
    assert_eq!(state.category, SpectatorMenuCategory::Root);
    assert_eq!(state.selected_item().unwrap().name, "Teleport to player");

    // Scroll cycling wraps cleanly across all 9 slots
    state.scroll_slot(-1);
    assert_eq!(state.selected_slot, 8);
    assert!(state.selected_item().unwrap().is_close);
    state.scroll_slot(1);
    assert_eq!(state.selected_slot, 0);

    // Exact vanilla prompts & Close menu label (`BaseSpectatorGroup.java:25`, `SpectatorMenu.java:123`)
    assert_eq!(
        SpectatorMenuCategory::Root.prompt(),
        "Press a key to select a command, and again to use it."
    );
    assert_eq!(
        SpectatorMenuCategory::TeleportToPlayer.prompt(),
        "Select a player to teleport to"
    );
    assert_eq!(
        SpectatorMenuCategory::TeleportToTeam.prompt(),
        "Select a team to teleport to"
    );
    assert_eq!(SpectatorMenuItem::close_menu().name, "Close menu");

    let batches = build_spectator_hud(res, &state);
    assert_valid_screen_batches(&batches);
    let widgets = batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::GuiWidgets)
        .map(|(_, l)| l)
        .expect("spectator HUD must emit GuiWidgets hotbar");
    assert_eq!(widgets.quad_count(), 2);

    // Zero alpha emits empty batches
    state.alpha = 0.0;
    assert!(build_spectator_hud(res, &state).is_empty());
}

#[test]
fn win_game_end_credits_tick_and_render() {
    let res = calc_gui_scale(1280, 720, 0);

    let mut credits = EndCreditsState::new("Steve");
    assert_eq!(credits.scroll_y, 0.0);
    assert!(!credits.finished);
    assert!(credits.lines.iter().any(|l| l.contains("Steve")));
    assert!(credits.lines.iter().any(|l| l.contains("§2") || l.contains("§3")));

    credits.tick();
    assert!((credits.scroll_y - WIN_GAME_DEFAULT_SPEED).abs() < 1e-5);

    credits.fast_forward = true;
    credits.tick();
    assert!((credits.scroll_y - WIN_GAME_DEFAULT_SPEED * 6.0).abs() < 1e-5);

    // Advance into the poem so both title & text lines appear on screen
    credits.scroll_y = 180.0;
    let batches = build_win_game_screen(res, &credits);
    assert_valid_screen_batches(&batches);
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::OptionsBackground));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::TitleMinecraft));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::FontAscii));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::Solid));

    // Fast-forwarding past the end sets finished = true
    credits.scroll_y = credits.total_height() + 500.0;
    credits.tick();
    assert!(credits.finished);
    credits.reset();
    assert_eq!(credits.scroll_y, 0.0);
    assert!(!credits.finished);
}

#[test]
fn win_game_from_vanilla_texts_substitutes_playername_glitch_tabs_and_wraps_274px() {
    let end_txt = "\u{FEFF}§2I see the player you mean.\n§3PLAYERNAME?\n§2It can read our thoughts §f§k§a§b§2 and remember this very long poetic sentence that must definitely wrap cleanly within the two hundred and seventy four pixel vanilla GuiWinGame column width.";
    let credits_txt = "[C]§f===============\n[C]§eMinecraft Credits\n\t§7Created for PLAYERNAME";

    let state = EndCreditsState::from_vanilla_texts(end_txt, credits_txt, "Alex");

    // PLAYERNAME substituted in both end.txt and credits.txt
    assert!(state.lines.iter().any(|l| l == "§3Alex?"));
    assert!(state.lines.iter().any(|l| l.contains("    §7Created for Alex")));
    assert!(state.lines.iter().all(|l| !l.contains("PLAYERNAME")));

    // `§f§k§a§b` glitch sequence expanded to `§f§k` + 3..=6 'X' chars
    assert!(state.lines.iter().all(|l| !l.contains("§f§k§a§b")));
    let glitch_line = state
        .lines
        .iter()
        .find(|l| l.contains("§f§kXXX"))
        .expect("expanded obfuscated glitch placeholder");
    assert!(glitch_line.contains("§f§kXXX"));

    // Every wrapped non-[C] line obeys vanilla 274px max width
    for line in &state.lines {
        let check_str = line.strip_prefix("[C]").unwrap_or(line.as_str());
        let w = measure_text(1.0, check_str);
        assert!(
            w <= 274.0,
            "wrapped End Poem line `{line}` exceeded 274px: {w}"
        );
    }

    // At least 8 consecutive blank lines separate end.txt and credits.txt
    let mut max_blank_run = 0usize;
    let mut cur_run = 0usize;
    for line in &state.lines {
        if line.is_empty() {
            cur_run += 1;
            max_blank_run = max_blank_run.max(cur_run);
        } else {
            cur_run = 0;
        }
    }
    assert!(max_blank_run >= 8, "expected >= 8 blank separator lines, got {max_blank_run}");

    // Centered `[C]` headers render without literal `[C]` prefix and stay valid
    let res = calc_gui_scale(1280, 720, 0);
    let mut render_state = state;
    render_state.scroll_y = 260.0;
    let batches = build_win_game_screen(res, &render_state);
    assert_valid_screen_batches(&batches);
}

#[test]
fn confirm_open_link_actions_and_render() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;

    let state = ConfirmLinkState::new("https://minecraft.net");
    for action in CONFIRM_LINK_ACTIONS {
        let (mx, my) = center_px(confirm_link_button_rect(res, action), gui_scale);
        assert_eq!(confirm_link_click_at(res, mx, my), Some(action));
    }
    assert_eq!(confirm_link_click_at(res, 0.0, 0.0), None);
    assert_eq!(confirm_link_click_at(res, f32::NAN, 100.0), None);

    let (ox, oy) = center_px(confirm_link_button_rect(res, ConfirmLinkAction::Open), gui_scale);
    let batches = build_confirm_link_screen(res, &state, ox, oy);
    assert_valid_screen_batches(&batches);
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::OptionsBackground));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::GuiWidgets));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::FontAscii));
}

#[test]
fn download_terrain_screen_renders_centered_over_options_background() {
    let res = calc_gui_scale(1280, 720, 0);
    let batches = build_download_terrain_screen(res);
    assert_valid_screen_batches(&batches);
    assert_eq!(batches.batches.len(), 2);
    assert_eq!(batches.batches[0].0, ScreenTexture::OptionsBackground);
    assert_eq!(batches.batches[1].0, ScreenTexture::FontAscii);

    // Zero display size returns empty safely
    let zero = ScaledResolution::new(0, 0, 0, false);
    assert!(build_download_terrain_screen(zero).is_empty());
}

#[test]
fn customize_world_screen_sea_level_toggles_reset_and_render() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;

    let mut state = CustomizeWorldState::default();
    assert_eq!(state.sea_level, 63);
    assert!(state.caves);
    assert!(state.strongholds);
    assert!(state.villages);
    assert!(state.mineshafts);
    assert!(state.temples);
    assert!(state.monuments);
    assert!(state.ravines);
    assert!(state.dungeons);
    assert!(state.water_lakes);
    assert!(state.lava_lakes);
    assert!(!state.lava_oceans);

    // Adjust sea level slider to midpoint (~128)
    let (sx, sy) = center_px(customize_world_option_rect(res, CustomizeWorldOption::SeaLevel), gui_scale);
    let sl_act = customize_world_click_at(res, &state, sx, sy).unwrap();
    assert!(!state.apply(sl_act));
    assert!((state.sea_level - 128).abs() <= 2);

    // Toggle every boolean option
    for opt in CUSTOMIZE_WORLD_OPTIONS.iter().skip(1) {
        let (mx, my) = center_px(customize_world_option_rect(res, *opt), gui_scale);
        let act = customize_world_click_at(res, &state, mx, my).unwrap();
        assert!(!state.apply(act));
    }
    assert!(!state.caves);
    assert!(!state.strongholds);
    assert!(!state.villages);
    assert!(!state.mineshafts);
    assert!(!state.temples);
    assert!(!state.monuments);
    assert!(!state.ravines);
    assert!(!state.dungeons);
    assert!(!state.water_lakes);
    assert!(!state.lava_lakes);
    assert!(state.lava_oceans);

    // Defaults button restores everything back to vanilla defaults
    let (dx, dy) = center_px(customize_world_defaults_rect(res), gui_scale);
    let def_act = customize_world_click_at(res, &state, dx, dy).unwrap();
    assert_eq!(def_act, CustomizeWorldAction::Defaults);
    assert!(!state.apply(def_act));
    assert_eq!(state, CustomizeWorldState::new());

    // Done and Cancel buttons
    let (ox, oy) = center_px(customize_world_done_rect(res), gui_scale);
    let done_act = customize_world_click_at(res, &state, ox, oy).unwrap();
    assert_eq!(done_act, CustomizeWorldAction::Done);
    assert!(state.apply(done_act));

    let (cx, cy) = center_px(customize_world_cancel_rect(res), gui_scale);
    let cancel_act = customize_world_click_at(res, &state, cx, cy).unwrap();
    assert_eq!(cancel_act, CustomizeWorldAction::Cancel);
    assert!(state.apply(cancel_act));

    let batches = build_customize_world_screen(res, &state, ox, oy);
    assert_valid_screen_batches(&batches);
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::OptionsBackground));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::GuiWidgets));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::FontAscii));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::Solid));
}

#[test]
fn short_viewport_scrollbar_does_not_panic_and_clipped_customize_world_clicks_rejected() {
    // 1. Very short window where FlatPresets viewport height < 32px must never panic in clamp()
    let tiny_res = calc_gui_scale(320, 150, 1);
    let mut flat = FlatWorldState::default();
    flat.showing_presets = true;
    let batches = build_flat_world_screen(tiny_res, &flat, 0.0, 0.0, 0.0);
    assert_valid_screen_batches(&batches);

    // 2. CustomizeWorldScreen option clipped behind the bottom dirt cap (`my >= sh - 32`)
    //    must NOT be clickable
    let short_res = calc_gui_scale(427, 180, 1);
    let cw = CustomizeWorldState::default();
    // LavaOceans is on row 5 -> y = 38 + 24*5 = 158..178, while bottom clip is 180 - 32 = 148
    let (lx, ly, lw, lh) = customize_world_option_rect(short_res, CustomizeWorldOption::LavaOceans);
    assert!(ly >= 180 - 32);
    // Click inside LavaOceans rect but NOT on a footer button (footer is y = 153..173, x = sw/2-155..sw/2+155)
    // Row 5 y = 175 is below footer (153..173) and inside LavaOceans (158..178), strictly behind bottom dirt cap
    let click_x = (lx + lw / 2) as f32;
    let click_y = (ly + lh - 2) as f32;
    assert_eq!(
        customize_world_click_at(short_res, &cw, click_x, click_y),
        None,
        "options clipped behind bottom dirt cap must reject clicks"
    );
}

#[test]
fn pass42_customize_world_presets_match_vanilla_189() {
    let _guard = crate::i18n_bridge::test_read_guard();
    assert_eq!(CustomizeWorldPreset::ALL.len(), 7);
    assert_eq!(CustomizeWorldPreset::WaterWorld.name(), "Water World");
    assert_eq!(CustomizeWorldPreset::IsleLand.name(), "Isle Land");
    assert_eq!(CustomizeWorldPreset::CaversDelight.name(), "Caver's Delight");
    assert_eq!(CustomizeWorldPreset::MountainMadness.name(), "Mountain Madness");
    assert_eq!(CustomizeWorldPreset::Drought.name(), "Drought");
    assert_eq!(CustomizeWorldPreset::CavesOfChaos.name(), "Caves of Chaos");
    assert_eq!(CustomizeWorldPreset::GoodLuck.name(), "Good Luck");

    assert_eq!(CustomizeWorldState::from_preset(CustomizeWorldPreset::WaterWorld).sea_level, 255);
    assert_eq!(CustomizeWorldState::from_preset(CustomizeWorldPreset::Drought).sea_level, 20);
    assert_eq!(CustomizeWorldState::from_preset(CustomizeWorldPreset::CavesOfChaos).sea_level, 6);
    let good_luck = CustomizeWorldState::from_preset(CustomizeWorldPreset::GoodLuck);
    assert_eq!(good_luck.sea_level, 40);
    assert!(good_luck.lava_oceans);
    for preset in CustomizeWorldPreset::ALL {
        assert!(preset.preset_json().contains("\"seaLevel\":"));
        assert!(preset.texture_path().starts_with("textures/gui/presets/"));
    }
}
