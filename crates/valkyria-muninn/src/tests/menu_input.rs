use super::*;

#[test]
fn lwjgl_winit_keybind_bidirectional_mapping() {
    for ch in 'A'..='Z' {
        let lwjgl = ch.to_string();
        let winit = format!("Key{ch}");
        assert_eq!(lwjgl_name_to_winit_code(&lwjgl), winit);
        assert_eq!(winit_code_to_lwjgl_name(&winit), lwjgl);
    }
    for d in '0'..='9' {
        let lwjgl = d.to_string();
        let winit = format!("Digit{d}");
        assert_eq!(lwjgl_name_to_winit_code(&lwjgl), winit);
        assert_eq!(winit_code_to_lwjgl_name(&winit), lwjgl);
    }
    for (lwjgl, winit) in [
        ("LSHIFT", "ShiftLeft"),
        ("RSHIFT", "ShiftRight"),
        ("LCONTROL", "ControlLeft"),
        ("RCONTROL", "ControlRight"),
        ("SPACE", "Space"),
        ("TAB", "Tab"),
        ("ESCAPE", "Escape"),
        ("SLASH", "Slash"),
        ("F1", "F1"),
        ("F5", "F5"),
        ("F12", "F12"),
        ("Button 1", "Mouse0"),
        ("Button 2", "Mouse1"),
        ("Button 3", "Mouse2"),
    ] {
        assert_eq!(lwjgl_name_to_winit_code(lwjgl), winit);
        assert_eq!(winit_code_to_lwjgl_name(winit), lwjgl);
    }
    assert_eq!(lwjgl_name_to_winit_code("NONE"), "");
    assert_eq!(winit_code_to_lwjgl_name(""), "NONE");
    assert_eq!(lwjgl_keycode_to_winit_code(17), "KeyW");
    assert_eq!(lwjgl_keycode_to_winit_code(42), "ShiftLeft");
    assert_eq!(lwjgl_keycode_to_winit_code(-100), "Mouse0");
    assert_eq!(lwjgl_keycode_to_winit_code(0), "");
}

#[test]
fn flat_and_customize_world_serialization_preserves_edits() {
    let mut flat = FlatWorldState::default();
    assert_eq!(
        serialize_flat_world_preset(&flat),
        "3;minecraft:bedrock,2*minecraft:dirt,minecraft:grass;1;"
    );
    flat.apply_preset(FlatPreset::RedstoneReady);
    assert_eq!(
        serialize_flat_world_preset(&flat),
        "3;minecraft:bedrock,3*minecraft:stone,52*minecraft:sandstone;2;"
    );
    flat.biome_name = "Hell".to_owned();
    assert_eq!(
        serialize_flat_world_preset(&flat),
        "3;minecraft:bedrock,3*minecraft:stone,52*minecraft:sandstone;8;"
    );

    let mut cust = CustomizeWorldState::new();
    cust.sea_level = 90;
    cust.caves = false;
    cust.lava_oceans = true;
    let json = serialize_customize_world_json(&cust);
    assert!(json.contains("\"seaLevel\":90"));
    assert!(json.contains("\"useCaves\":false"));
    assert!(json.contains("\"useLavaOceans\":true"));
}

#[test]
fn gui_text_field_full_editing_and_clipboard() {
    let mut field = GuiTextField::new(0, 0, 0, 200, 20);
    field.set_focused(true);
    let mut input = FrameInput::default();
    input.paste_text = Some("HelloWorld".to_owned());
    let (mutated, _) = apply_gui_text_field_input(&mut field, &input);
    assert!(mutated);
    assert_eq!(field.text(), "HelloWorld");

    // Home + Delete removes 'H'
    let mut nav = FrameInput::default();
    nav.home_pressed = true;
    nav.delete_pressed = true;
    let (mutated, _) = apply_gui_text_field_input(&mut field, &nav);
    assert!(mutated);
    assert_eq!(field.text(), "elloWorld");

    // SelectAll + Copy copies full text
    let mut sel_copy = FrameInput::default();
    sel_copy.select_all_pressed = true;
    sel_copy.copy_pressed = true;
    let (_, copied) = apply_gui_text_field_input(&mut field, &sel_copy);
    assert_eq!(copied.as_deref(), Some("elloWorld"));

    // End + Left + Backspace removes 'l' before 'd'
    let mut end_left_bs = FrameInput::default();
    end_left_bs.end_pressed = true;
    end_left_bs.arrow_left_pressed = true;
    end_left_bs.backspace_pressed = true;
    let (mutated, _) = apply_gui_text_field_input(&mut field, &end_left_bs);
    assert!(mutated);
    assert_eq!(field.text(), "elloWord");
}

#[test]
fn scrollbar_thumb_and_drag_math_clamps_cleanly() {
    let thumb = compute_slot_scrollbar_thumb(32, 200, 400, 0, 236);
    assert!(thumb.is_some());
    let (ty, th) = thumb.unwrap();
    assert_eq!(ty, 32);
    assert!(th >= 32);

    let res = ScaledResolution::new(854, 480, 2, false);
    let top_off = scrollbar_drag_scroll_offset(res, 0.0, 32, 200, th, 0, 236);
    assert_eq!(top_off, 0.0);
    let bot_off = scrollbar_drag_scroll_offset(res, 480.0, 32, 200, th, 0, 236);
    assert!((bot_off - 236.0).abs() < 0.01);
}

#[test]
fn wave8_chat_word_jump_and_multiplayer_play_icon_hit() {
    // Ctrl+Left / Ctrl+Right word jump matches `GuiTextField.getNthWordFromCursor`
    let text = "/tp   Alex   Steve";
    assert_eq!(chat_input_word_jump_left(text, text.chars().count()), 13); // start of "Steve"
    assert_eq!(chat_input_word_jump_left(text, 13), 6); // start of "Alex"
    assert_eq!(chat_input_word_jump_left(text, 6), 0); // start of "/tp"
    assert_eq!(chat_input_word_jump_left(text, 0), 0);

    assert_eq!(chat_input_word_jump_right(text, 0), 6); // start of "Alex"
    assert_eq!(chat_input_word_jump_right(text, 6), 13); // start of "Steve"
    assert_eq!(
        chat_input_word_jump_right(text, 13),
        text.chars().count()
    );

    // Multiplayer Play triangle icon hit-test matches `build_multiplayer_menu_scrolled_ex`
    let res = ScaledResolution::new(854, 480, 2, false);
    let s = res.scale_factor as f32;
    let (list_left, top, _, _) = multiplayer_list_bounds(res);
    let icon_x = list_left + 2;
    let row0_y = top + 4;
    let row1_y = top + 4 + 36;
    // Clicking the Play triangle on row 0 icon hits row 0
    assert_eq!(
        multiplayer_row_icon_play_hit(
            res,
            2,
            0,
            ((icon_x + 24) as f32) * s,
            ((row0_y + 16) as f32) * s
        ),
        Some(0)
    );
    // Clicking the Play triangle on row 1 icon hits row 1
    assert_eq!(
        multiplayer_row_icon_play_hit(
            res,
            2,
            0,
            ((icon_x + 20) as f32) * s,
            ((row1_y + 16) as f32) * s
        ),
        Some(1)
    );
    // Clicking to the right of the 32x32 icon (server name text area) does NOT trigger icon play
    assert_eq!(
        multiplayer_row_icon_play_hit(
            res,
            2,
            0,
            ((icon_x + 48) as f32) * s,
            ((row0_y + 16) as f32) * s
        ),
        None
    );
}

#[test]
fn wave10_client_settings_and_dynamic_language_catalog_wiring() {
    let mut opts = VanillaOptions::default();
    opts.lang = "ja_JP".to_owned();
    opts.render_distance = 14;
    opts.chat_visibility = 1;
    opts.chat_colors = false;
    let cs = client_settings_from_vanilla_options(&opts);
    assert_eq!(cs.locale, "ja_JP");
    assert_eq!(cs.view_distance, 14);
    assert_eq!(cs.chat_mode, 1);
    assert!(!cs.chat_colors);
    assert_eq!(cs.displayed_skin_parts, opts.model_parts_bitmask());

    // Dynamic language list conversion feeds LanguageScreenState::from_languages cleanly
    let infos = vec![
        LanguageInfo::new("en_US", "English", "US", false),
        LanguageInfo::new("ja_JP", "日本語", "日本", false),
        LanguageInfo::new("ar_SA", "العربية", "العالم العربي", true),
    ];
    let ui_entries = language_infos_to_ui(&infos);
    let state = LanguageScreenState::from_languages(&ui_entries, "ja_JP", false);
    assert_eq!(state.languages.len(), 3);
    assert_eq!(state.selected_code, "ja_JP");
    assert_eq!(state.selected_index(), Some(1));
}

#[test]
fn pass40_vanilla_main_cli_flags_parsing() {
    let args: Vec<String> = [
        "valkyria-muninn",
        "--username",
        "Notch",
        "--server",
        "mc.hypixel.net",
        "--port",
        "25566",
        "--assetsDir",
        "C:/mc/assets",
        "--resourcePackDir",
        "C:/mc/packs",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let parsed = parse_vanilla_cli_args(&args);
    assert_eq!(parsed.explicit_user.as_deref(), Some("Notch"));
    assert_eq!(
        parsed.server_target,
        Some(("mc.hypixel.net".to_owned(), 25566))
    );
    let resolved = crate::paths::from_args(&args).unwrap();
    let cwd = std::env::current_dir().unwrap();
    assert_eq!(resolved.assets, cwd.join("C:/mc/assets"));
    assert_eq!(resolved.packs, cwd.join("C:/mc/packs"));

    // Default port 25565 when `--server` is given without `--port` (`Main.java:30`).
    let default_port_args: Vec<String> = ["valkyria-muninn", "--server", "play.example.com"]
        .into_iter()
        .map(String::from)
        .collect();
    let dp = parse_vanilla_cli_args(&default_port_args);
    assert_eq!(
        dp.server_target,
        Some(("play.example.com".to_owned(), 25565))
    );

    let auth_args: Vec<String> = [
        "valkyria-muninn",
        "--online",
        "--account",
        "069a79f4-44e9-4726-a5be-fca90e38aaf5",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let ap = parse_vanilla_cli_args(&auth_args);
    assert!(ap.online_requested);
    assert!(!ap.offline_forced);
    assert_eq!(
        ap.account_uuid.as_deref(),
        Some("069a79f4-44e9-4726-a5be-fca90e38aaf5")
    );

    let off_args: Vec<String> = ["valkyria-muninn", "--offline", "--user", "LocalHero"]
        .into_iter()
        .map(String::from)
        .collect();
    let op = parse_vanilla_cli_args(&off_args);
    assert!(op.offline_forced);
    assert_eq!(op.explicit_user.as_deref(), Some("LocalHero"));
}
