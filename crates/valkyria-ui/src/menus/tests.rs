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
                "vertex {i} color[{c}] out of [0,1]: {}",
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

fn quad_uvs(list: &UiDrawList, quad_idx: usize) -> [f32; 4] {
    let base = quad_idx * 4;
    [
        list.vertices[base].uv[0],
        list.vertices[base].uv[1],
        list.vertices[base + 2].uv[0],
        list.vertices[base + 2].uv[1],
    ]
}

#[test]
fn valk_mark_stays_in_the_classic_menu_footer() {
    for (width, height, scale) in [(640, 480, 0), (1280, 720, 2), (2560, 1440, 3)] {
        let res = calc_gui_scale(width, height, scale);
        let menu = build_animated_main_menu(res, "", 0., false, &MainMenuMotion { menu_style: crate::overlay_state::MenuStyle::Minecraft, ..Default::default() });
        let (_, mark) = menu.batches.iter().find(|(t, _)| *t == ScreenTexture::ValkLogo).unwrap();
        let gui_scale = res.scale_factor as f32;
        assert_eq!(mark.quad_count(), 1);
        assert_eq!(quad_uvs(mark, 0), [0., 0., 1., 1.]);
        for v in &mark.vertices {
            assert!(v.pos[0] >= 0. && v.pos[0] < 28. * gui_scale);
            assert!(v.pos[1] > height as f32 - 24. * gui_scale && v.pos[1] < height as f32);
        }
    }
}

#[test]
fn main_menu_hover_reverses_and_respects_frame_time() {
    let res = calc_gui_scale(1280, 720, 2);
    let mut one = MainMenuMotion::default();
    one.menu_style = crate::overlay_state::MenuStyle::Minecraft;
    let mut many = MainMenuMotion::default();
    many.menu_style = one.menu_style;
    let center = |action| {
        let (x, y, w, h) = main_menu_button_rect(res, action);
        [(x + w / 2) as f32, (y + h / 2) as f32].map(|v| v * res.scale_factor as f32)
    };
    let cursor = center(MainMenuAction::Singleplayer);
    one.update(res, cursor, 0.08);
    for _ in 0..8 {
        many.update(res, cursor, 0.01);
    }
    let mid = one.amount(0);
    assert!(mid > 0. && mid < 1.);
    assert!((many.amount(0) - mid).abs() < 0.00001);
    one.update(res, center(MainMenuAction::Multiplayer), 0.03);
    assert!(one.amount(0) < mid && one.amount(1) > 0.);
    one.update(res, center(MainMenuAction::Multiplayer), 1.);
    assert_eq!(one.amount(0), 0.);
    assert_eq!(one.amount(1), 1.);
    one.update(res, [0., 0.], 1.);
    assert_eq!(one.phase, [0.; 6]);
}

#[test]
fn main_menu_buttons_hit_test_hover_and_splash_pulse() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;

    for action in MAIN_MENU_ACTIONS {
        let (bx, by, bw, bh) = main_menu_button_rect(res, action);
        let expected_w = match action {
            MainMenuAction::Singleplayer | MainMenuAction::Multiplayer | MainMenuAction::Mods => BUTTON_WIDTH,
            MainMenuAction::Options | MainMenuAction::Quit => MAIN_MENU_HALF_BUTTON_WIDTH,
            MainMenuAction::Language => 20,
        };
        assert_eq!(bw, expected_w);
        assert_eq!(bh, 20);
        // Center hit
        assert_eq!(
            main_menu_button_at(res, ((bx + bw / 2) as f32) * gui_scale, ((by + bh / 2) as f32) * gui_scale),
            Some(action)
        );
        // Top-left & bottom-right interior edges
        assert_eq!(
            main_menu_button_at(res, (bx as f32) * gui_scale, (by as f32) * gui_scale),
            Some(action)
        );
        assert_eq!(
            main_menu_button_at(
                res,
                ((bx + bw - 1) as f32) * gui_scale,
                ((by + bh - 1) as f32) * gui_scale
            ),
            Some(action)
        );
    }

    assert_eq!(main_menu_button_at(res, 0.0, 0.0), None);
    assert_eq!(main_menu_button_at(res, f32::NAN, 100.0), None);

    // Hovering Multiplayer switches ONLY button #1 to UV_BUTTON_HOVERED
    let (mx, my, mw, mh) = main_menu_button_rect(res, MainMenuAction::Multiplayer);
    let batches = build_main_menu(
        res,
        ((mx + mw / 2) as f32) * gui_scale,
        ((my + mh / 2) as f32) * gui_scale,
        0.25,
    );
    assert_valid_screen_batches(&batches);

    // Vanilla `GuiMainMenu.drawScreen` emits two translucent gradient veil quads over the 3D panorama
    // (and MUST NOT emit an opaque dirt `OptionsBackground` blocking the rotating skybox!).
    assert!(
        !batches
            .batches
            .iter()
            .any(|(tex, _)| *tex == ScreenTexture::OptionsBackground),
        "main menu must not cover the 3D panorama skybox with dirt OptionsBackground"
    );
    let veil = batches
        .batches
        .iter()
        .find(|(tex, _)| *tex == ScreenTexture::Solid)
        .map(|(_, list)| list)
        .expect("main menu must emit Solid panorama gradient veils");
    assert_eq!(veil.quad_count(), 2);

    // The two title pieces must remain aligned and clear of the buttons.
    let title = batches
        .batches
        .iter()
        .find(|(tex, _)| *tex == ScreenTexture::TitleMinecraft)
        .map(|(_, list)| list)
        .expect("main menu must emit TitleMinecraft batch");
    assert_eq!(title.quad_count(), 2);
    assert_eq!(quad_uvs(title, 0), UV_TITLE_LEFT);
    assert_eq!(quad_uvs(title, 1), UV_TITLE_RIGHT);
    let (x, y, w, _) = main_menu_button_rect(res, MainMenuAction::Singleplayer);
    assert!(title.vertices.iter().all(|v| v.pos[1] >= 0. && v.pos[1] < y as f32 * gui_scale));
    let logo_center = title.vertices[0].pos[0] + 137.0 / 155.0 * (title.vertices[4].pos[0] - title.vertices[0].pos[0]);
    assert!((logo_center - (x + w / 2) as f32 * gui_scale).abs() < 0.01);

    // Widgets: 3 full 200x20 buttons (Singleplayer, Multiplayer, Minecraft Realms = 1 quad each)
    // + 2 half 98x20 buttons (Options, Quit = 2 quads each) + 1 20x20 Language globe = 8 quads
    let widgets = batches
        .batches
        .iter()
        .find(|(tex, _)| *tex == ScreenTexture::GuiWidgets)
        .map(|(_, list)| list)
        .expect("main menu must contain GuiWidgets batch");
    assert_eq!(widgets.quad_count(), 8);
    assert_eq!(quad_uvs(widgets, 0), UV_BUTTON_NORMAL);
    assert_eq!(quad_uvs(widgets, 1), UV_BUTTON_HOVERED);
    // Options & Quit buttons are 98x20 (two-half stretched, normal row v0/v1)
    assert_eq!(widgets.vertices[2 * 4].uv[1], UV_BUTTON_NORMAL[1]);
    assert_eq!(widgets.vertices[4 * 4].uv[1], UV_BUTTON_NORMAL[1]);
    // Minecraft Realms full-width 200x20 button at quad index 7 (normal when not hovered)
    assert_eq!(quad_uvs(widgets, 7), UV_BUTTON_NORMAL);

    // Yellow tilted splash glyphs must be present
    let has_yellow_splash = batches.batches.iter().any(|(tex, list)| {
        *tex == ScreenTexture::FontAscii
            && list.vertices.iter().any(|v| v.color == SPLASH_YELLOW)
    });
    assert!(has_yellow_splash, "main menu must render yellow splash text");

    // NaN time_secs stays finite and valid
    let nan_batches = build_main_menu(res, f32::NAN, f32::INFINITY, f64::NAN);
    assert_valid_screen_batches(&nan_batches);
}

#[test]
fn multiplayer_server_list_selection_disabled_join_and_ping_uvs() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;

    let rows = vec![
        MultiplayerServerRow {
            name: "Hypixel".to_string(),
            ip: "mc.hypixel.net".to_string(),
            motd: "§aHypixel Network §7[1.8-1.20]\n§eSKYBLOCK & BEDWARS".to_string(),
            players_text: "42000/200000".to_string(),
            ping_ms: 28,
            favicon_key: Some(0xFA71_C011),
        },
        MultiplayerServerRow {
            name: "Minemen Club".to_string(),
            ip: "minemen.club".to_string(),
            motd: "§bCompetitive Practice PvP".to_string(),
            players_text: "1850/5000".to_string(),
            ping_ms: 220,
            favicon_key: None,
        },
        MultiplayerServerRow {
            name: "Offline Server".to_string(),
            ip: "127.0.0.1:25565".to_string(),
            motd: "§4Can't connect to server.".to_string(),
            players_text: String::new(),
            ping_ms: -1,
            favicon_key: None,
        },
    ];

    // Exact vanilla ping icon UVs
    assert_eq!(ping_icon_uv(28), sprite_uv(0, 176, 10, 8));
    assert_eq!(ping_icon_uv(220), sprite_uv(0, 184, 10, 8));
    assert_eq!(ping_icon_uv(450), sprite_uv(0, 192, 10, 8));
    assert_eq!(ping_icon_uv(800), sprite_uv(0, 200, 10, 8));
    assert_eq!(ping_icon_uv(1200), sprite_uv(0, 208, 10, 8));
    assert_eq!(ping_icon_uv(-1), sprite_uv(0, 216, 10, 8));

    // Clicking Join Server when nothing is selected returns None
    let (jx, jy, jw, jh) = multiplayer_button_rect(res, MultiplayerAction::JoinSelected).unwrap();
    assert_eq!(
        multiplayer_action_at(
            res,
            &rows,
            None,
            ((jx + jw / 2) as f32) * gui_scale,
            ((jy + jh / 2) as f32) * gui_scale
        ),
        None
    );

    // When row 0 is selected, Join Server becomes enabled and returns JoinSelected
    assert_eq!(
        multiplayer_action_at(
            res,
            &rows,
            Some(0),
            ((jx + jw / 2) as f32) * gui_scale,
            ((jy + jh / 2) as f32) * gui_scale
        ),
        Some(MultiplayerAction::JoinSelected)
    );

    // Other footer buttons hit-test cleanly regardless of selection
    for action in [
        MultiplayerAction::DirectConnect,
        MultiplayerAction::AddServer,
        MultiplayerAction::Refresh,
        MultiplayerAction::Cancel,
    ] {
        let (bx, by, bw, bh) = multiplayer_button_rect(res, action).unwrap();
        assert_eq!(
            multiplayer_action_at(
                res,
                &rows,
                None,
                ((bx + bw / 2) as f32) * gui_scale,
                ((by + bh / 2) as f32) * gui_scale
            ),
            Some(action)
        );
    }

    // EditServer & DeleteServer require a valid selection just like JoinSelected
    for action in [MultiplayerAction::EditServer, MultiplayerAction::DeleteServer] {
        let (bx, by, bw, bh) = multiplayer_button_rect(res, action).unwrap();
        assert_eq!(
            multiplayer_action_at(
                res,
                &rows,
                None,
                ((bx + bw / 2) as f32) * gui_scale,
                ((by + bh / 2) as f32) * gui_scale
            ),
            None
        );
        assert_eq!(
            multiplayer_action_at(
                res,
                &rows,
                Some(1),
                ((bx + bw / 2) as f32) * gui_scale,
                ((by + bh / 2) as f32) * gui_scale
            ),
            Some(action)
        );
    }

    // Row hit-testing
    for idx in 0..rows.len() {
        let (rx, ry, rw, rh) = multiplayer_row_rect(res, idx).unwrap();
        assert_eq!(
            multiplayer_action_at(
                res,
                &rows,
                Some(0),
                ((rx + rw / 2) as f32) * gui_scale,
                ((ry + rh / 2) as f32) * gui_scale
            ),
            Some(MultiplayerAction::SelectRow(idx))
        );
    }

    // Build with no selection -> Join button uses disabled UV (v0 = 46/256)
    let batches_unselected = build_multiplayer_menu(res, &rows, None, 0.0, 0.0);
    assert_valid_screen_batches(&batches_unselected);
    let widgets = batches_unselected
        .batches
        .iter()
        .find(|(tex, _)| *tex == ScreenTexture::GuiWidgets)
        .map(|(_, list)| list)
        .expect("multiplayer menu must include GuiWidgets");
    // Button 0 is 150x20 (two-half stretched) -> first 2 quads have disabled v0/v1
    assert_eq!(widgets.vertices[0].uv[1], UV_BUTTON_DISABLED[1]);

    // Build with row 1 selected -> includes recessed + overlay OptionsBackground, selection frame & 3 ping bar quads
    let batches_selected = build_multiplayer_menu(res, &rows, Some(1), 0.0, 0.0);
    assert_valid_screen_batches(&batches_selected);
    let bg_batches: Vec<&UiDrawList> = batches_selected
        .batches
        .iter()
        .filter(|(tex, _)| *tex == ScreenTexture::OptionsBackground)
        .map(|(_, list)| list)
        .collect();
    assert_eq!(
        bg_batches.len(),
        2,
        "multiplayer menu must emit recessed list and header/footer OptionsBackground batches"
    );
    assert!(
        bg_batches[0]
            .vertices
            .iter()
            .all(|v| v.color == OPTIONS_BG_RECESSED_TINT)
    );
    assert!(
        bg_batches[1]
            .vertices
            .iter()
            .all(|v| v.color == OPTIONS_BG_TINT)
    );
    let icons = batches_selected
        .batches
        .iter()
        .find(|(tex, _)| *tex == ScreenTexture::GuiIcons)
        .map(|(_, list)| list)
        .expect("multiplayer menu must render ping icons in GuiIcons");
    assert_eq!(icons.quad_count(), 3);
    assert_eq!(quad_uvs(icons, 0), ping_icon_uv(28));
    assert_eq!(quad_uvs(icons, 1), ping_icon_uv(220));
    assert_eq!(quad_uvs(icons, 2), ping_icon_uv(-1));
}

#[test]
fn options_menu_slider_ratios_and_toggles() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let mut vals = OptionsSliderValues::default();

    // 1. FOV slider: left edge (+4) -> 30, middle -> 70, right edge (bw - 4) -> 110
    let (fx, fy, fw, fh) = options_control_rect(res, OptionsControl::FovSlider);
    let f_mid_y = ((fy + fh / 2) as f32) * gui_scale;
    assert_eq!(
        options_click_at(res, &vals, ((fx + 4) as f32) * gui_scale, f_mid_y),
        Some(OptionsAction::SetFov(30.0))
    );
    assert_eq!(
        options_click_at(res, &vals, ((fx + fw / 2) as f32) * gui_scale, f_mid_y),
        Some(OptionsAction::SetFov(70.0))
    );
    assert_eq!(
        options_click_at(res, &vals, ((fx + fw - 4) as f32) * gui_scale, f_mid_y),
        Some(OptionsAction::SetFov(110.0))
    );

    // 2. Main Menu mode (`OptionsDifficultyMode::Hidden`): shows Realms Notifications instead of Difficulty!
    let (rx, ry, rw, rh) = options_control_rect(res, OptionsControl::RealmsNotificationsButton);
    assert_eq!(
        options_click_at_ex(
            res,
            &vals,
            ((rx + rw / 2) as f32) * gui_scale,
            ((ry + rh / 2) as f32) * gui_scale,
            OptionsDifficultyMode::Hidden,
        ),
        Some(OptionsAction::ToggleRealmsNotifications(false))
    );

    // 3. In-game singleplayer Difficulty cycles 2 (Normal) -> 3 (Hard) -> 0 (Peaceful) -> 1 (Easy) -> 2 (Normal)
    assert_eq!(vals.difficulty, 2);
    assert_eq!(format_difficulty_label(vals.difficulty), "Difficulty: Normal");
    let (dfx, dfy, dfw, dfh) = options_control_rect(res, OptionsControl::DifficultyButton);
    assert_eq!(dfw, 130, "singleplayer difficulty button is 130px wide next to 20px lock");
    for (expected, expected_label) in [
        (3u8, "Difficulty: Hard"),
        (0u8, "Difficulty: Peaceful"),
        (1u8, "Difficulty: Easy"),
        (2u8, "Difficulty: Normal"),
    ] {
        let act = options_click_at(
            res,
            &vals,
            ((dfx + dfw / 2) as f32) * gui_scale,
            ((dfy + dfh / 2) as f32) * gui_scale,
        )
        .unwrap();
        assert_eq!(act, OptionsAction::CycleDifficulty(expected));
        assert!(!vals.apply(act));
        assert_eq!(vals.difficulty, expected);
        assert_eq!(format_difficulty_label(vals.difficulty), expected_label);
    }
    // Adjacent 20×20 Lock button (`GuiOptions.java:60-63`)
    let (lx, ly, lw, lh) = options_control_rect(res, OptionsControl::DifficultyLockButton);
    assert_eq!((lx, lw), (dfx + 130, 20));
    assert_eq!(
        options_click_at(res, &vals, ((lx + lw / 2) as f32) * gui_scale, ((ly + lh / 2) as f32) * gui_scale),
        Some(OptionsAction::LockDifficulty)
    );
    // Sub-screen navigation follows the centered control rectangles.
    let (vx, vy, vw, vh) = options_control_rect(res, OptionsControl::VideoSettingsButton);
    assert_eq!(
        options_click_at(res, &vals, ((vx + vw / 2) as f32) * gui_scale, ((vy + vh / 2) as f32) * gui_scale),
        Some(OptionsAction::OpenVideoSettings)
    );

    let (dx, dy, dw, dh) = options_control_rect(res, OptionsControl::DoneButton);
    assert_eq!(dy, res.scaled_height as i32 / 2 + 80, "Done follows the centered grid");
    let act = options_click_at(
        res,
        &vals,
        ((dx + dw / 2) as f32) * gui_scale,
        ((dy + dh / 2) as f32) * gui_scale,
    )
    .unwrap();
    assert_eq!(act, OptionsAction::Done);
    assert!(vals.apply(act));

    // Build full options menu & verify OptionsBackground + single FOV slider knob UVs exist
    let batches = build_options_menu(res, &vals, ((dx + dw / 2) as f32) * gui_scale, ((dy + dh / 2) as f32) * gui_scale);
    assert_valid_screen_batches(&batches);
    let opts_bg = batches
        .batches
        .iter()
        .find(|(tex, _)| *tex == ScreenTexture::OptionsBackground)
        .map(|(_, list)| list)
        .expect("options menu must emit OptionsBackground");
    assert_eq!(opts_bg.quad_count(), 14 * 8);
    assert!(opts_bg.vertices.iter().all(|v| v.color == OPTIONS_BG_TINT));
    let widgets = batches
        .batches
        .iter()
        .find(|(tex, _)| *tex == ScreenTexture::GuiWidgets)
        .map(|(_, list)| list)
        .expect("options menu must emit GuiWidgets");
    let knob_left_count = (0..widgets.quad_count())
        .filter(|&q| quad_uvs(widgets, q) == UV_SLIDER_KNOB_LEFT)
        .count();
    let knob_right_count = (0..widgets.quad_count())
        .filter(|&q| quad_uvs(widgets, q) == UV_SLIDER_KNOB_RIGHT)
        .count();
    assert_eq!(knob_left_count, 1, "vanilla GuiOptions has 1 slider (FOV)");
    assert_eq!(knob_right_count, 1, "vanilla GuiOptions has 1 slider (FOV)");

    // Hostile NaN inputs do not panic or produce NaN vertices
    let hostile = OptionsSliderValues {
        fov_deg: f32::NAN,
        sensitivity: f32::INFINITY,
        render_distance: 255,
        gui_scale: 99,
        vsync: false,
        bob_view: false,
        vertex_ao: false,
        difficulty: 99,
        realms_notifications: false,
        snooper_enabled: false,
    };
    assert_valid_screen_batches(&build_options_menu(res, &hostile, f32::NAN, f32::NEG_INFINITY));
}

#[test]
fn death_screen_gradient_scale_and_buttons() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;

    for action in DEATH_ACTIONS {
        let (bx, by, bw, bh) = death_button_rect(res, action);
        assert_eq!(bw, 200);
        assert_eq!(bh, 20);
        assert_eq!(
            death_action_at(res, ((bx + bw / 2) as f32) * gui_scale, ((by + bh / 2) as f32) * gui_scale),
            Some(action)
        );
    }
    assert_eq!(death_action_at(res, 0.0, 0.0), None);
    assert_eq!(death_action_at(res, f32::NAN, 0.0), None);

    // Hovering Respawn
    let (rx, ry, rw, rh) = death_button_rect(res, DeathAction::Respawn);
    let batches = build_death_screen(
        res,
        1337,
        ((rx + rw / 2) as f32) * gui_scale,
        ((ry + rh / 2) as f32) * gui_scale,
    );
    assert_valid_screen_batches(&batches);

    // Exact vanilla `#60500000` -> `#A0803030` gradient quad
    let solid = batches
        .batches
        .iter()
        .find(|(tex, _)| *tex == ScreenTexture::Solid)
        .map(|(_, list)| list)
        .expect("death screen must emit red gradient quad");
    assert_eq!(solid.quad_count(), 1);
    assert_eq!(solid.vertices[0].color, DEATH_GRADIENT_TOP);
    assert_eq!(solid.vertices[1].color, DEATH_GRADIENT_TOP);
    assert_eq!(solid.vertices[2].color, DEATH_GRADIENT_BOTTOM);
    assert_eq!(solid.vertices[3].color, DEATH_GRADIENT_BOTTOM);

    // Widgets: Respawn hovered, Title screen normal
    let widgets = batches
        .batches
        .iter()
        .find(|(tex, _)| *tex == ScreenTexture::GuiWidgets)
        .map(|(_, list)| list)
        .expect("death screen must emit GuiWidgets");
    assert_eq!(widgets.quad_count(), 2);
    assert_eq!(quad_uvs(widgets, 0), UV_BUTTON_HOVERED);
    assert_eq!(quad_uvs(widgets, 1), UV_BUTTON_NORMAL);

    // Verify `"You died!"` first glyph is rendered at 2x scale (`16 * s` glyph height)
    let font = batches
        .batches
        .iter()
        .find(|(tex, _)| *tex == ScreenTexture::FontAscii)
        .map(|(_, list)| list)
        .expect("death screen must emit FontAscii");
    let first_glyph_h = font.vertices[2].pos[1] - font.vertices[0].pos[1];
    assert!(
        (first_glyph_h - 16.0 * gui_scale).abs() < 1e-4,
        "expected 2x scaled glyph height {}, got {first_glyph_h}",
        16.0 * gui_scale
    );
}

#[test]
fn zero_resolution_returns_empty_safely() {
    let zero = ScaledResolution {
        display_width: 0,
        display_height: 0,
        scaled_width: 0,
        scaled_height: 0,
        scaled_width_d: 0.0,
        scaled_height_d: 0.0,
        scale_factor: 0,
    };
    assert!(build_main_menu(zero, 10.0, 10.0, 1.0).is_empty());
    assert!(build_multiplayer_menu(zero, &[], None, 10.0, 10.0).is_empty());
    assert!(build_options_menu(zero, &OptionsSliderValues::default(), 10.0, 10.0).is_empty());
    assert!(build_death_screen(zero, 0, 10.0, 10.0).is_empty());

    assert_eq!(main_menu_button_at(zero, 10.0, 10.0), None);
    assert_eq!(multiplayer_action_at(zero, &[], None, 10.0, 10.0), None);
    assert_eq!(
        options_click_at(zero, &OptionsSliderValues::default(), 10.0, 10.0),
        None
    );
    assert_eq!(death_action_at(zero, 10.0, 10.0), None);
    assert!(build_main_menu_with_splash(zero, "Hello!", 0.0, 0.0, 0.0).is_empty());
    assert!(build_add_server_screen(zero, &AddServerState::default(), 0.0, 0.0, 0.0).is_empty());
    assert!(build_sleep_screen(zero, 0.0, 0.0).is_empty());
    assert!(build_share_to_lan_screen(zero, &ShareToLanState::default(), 0.0, 0.0).is_empty());
}

#[test]
fn main_menu_splash_custom_text_and_pulse_curve() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let splash = MainMenuSplash::new("Written in Rust!");
    // t = 0.0 -> sin(0) = 0 -> 1.8
    assert!((MainMenuSplash::pulse_scale(0.0) - 1.8).abs() < 1e-5);
    // t = 0.25 -> sin(pi/2) = 1 -> 1.7
    assert!((MainMenuSplash::pulse_scale(0.25) - 1.7).abs() < 1e-5);
    // t = 0.5 -> sin(pi) = 0 -> 1.8
    assert!((MainMenuSplash::pulse_scale(0.5) - 1.8).abs() < 1e-5);
    // t = 0.75 -> |sin(3pi/2)| = 1 -> 1.7
    assert!((MainMenuSplash::pulse_scale(0.75) - 1.7).abs() < 1e-5);
    // Deterministic seed selection
    let seeded = MainMenuSplash::from_seed(42);
    assert!(!seeded.text.is_empty());
    assert!(splash.font_scale(res, 0.25) > 0.0);

    let batches = build_main_menu_with_splash(res, &splash.text, 0.25, 0.0, 0.0);
    assert_valid_screen_batches(&batches);
    let has_yellow = batches.batches.iter().any(|(tex, list)| {
        *tex == ScreenTexture::FontAscii && list.vertices.iter().any(|v| v.color == SPLASH_YELLOW)
    });
    assert!(has_yellow);
}

#[test]
fn add_server_screen_fields_gating_and_actions() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let mut state = AddServerState::new_server();
    assert!(!state.can_submit()); // address empty

    // Done disabled while address is empty
    let (dx, dy, dw, dh) = add_server_done_rect(res);
    assert_eq!(
        add_server_click_at(res, &mut state, ((dx + dw / 2) as f32) * gui_scale, ((dy + dh / 2) as f32) * gui_scale),
        None
    );

    // Clicking address field focuses it and unfocuses name field
    let (ax, ay, aw, ah) = add_server_address_field_rect(res);
    assert_eq!(
        add_server_click_at(res, &mut state, ((ax + aw / 2) as f32) * gui_scale, ((ay + ah / 2) as f32) * gui_scale),
        Some(AddServerAction::FocusAddressField)
    );
    assert!(state.address_field.is_focused);
    assert!(!state.name_field.is_focused);

    // Populate address -> Done becomes enabled
    state.address_field.set_text("mc.hypixel.net");
    assert!(state.can_submit());
    assert_eq!(
        add_server_click_at(res, &mut state, ((dx + dw / 2) as f32) * gui_scale, ((dy + dh / 2) as f32) * gui_scale),
        Some(AddServerAction::Done {
            name: "Minecraft Server".to_string(),
            address: "mc.hypixel.net".to_string(),
            editing_index: None,
        })
    );

    // Resource pack mode cycles Prompt -> Enabled -> Disabled -> Prompt
    let (rx, ry, rw, rh) = add_server_resource_pack_rect(res);
    assert_eq!(
        add_server_click_at(res, &mut state, ((rx + rw / 2) as f32) * gui_scale, ((ry + rh / 2) as f32) * gui_scale),
        Some(AddServerAction::CycleResourcePackMode(1))
    );
    assert_eq!(state.resource_pack_label(), "Server Resource Packs: Enabled");

    // Cancel button
    let (cx, cy, cw, ch) = add_server_cancel_rect(res);
    assert_eq!(
        add_server_click_at(res, &mut state, ((cx + cw / 2) as f32) * gui_scale, ((cy + ch / 2) as f32) * gui_scale),
        Some(AddServerAction::Cancel)
    );

    // Edit mode preserves editing_index
    let edit = AddServerState::edit_server(2, "Minemen", "minemen.club");
    assert_eq!(edit.editing_index, Some(2));
    assert!(edit.can_submit());
    assert_valid_screen_batches(&build_add_server_screen(res, &edit, 0.0, 0.0, 0.1));
}

#[test]
fn sleep_screen_and_share_to_lan_interactions_and_batches() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;

    // Sleep screen: Leave Bed button at bottom center
    let (bx, by, bw, bh) = sleep_leave_bed_rect(res);
    assert_eq!(bw, BUTTON_WIDTH);
    assert_eq!(bh, BUTTON_HEIGHT);
    assert_eq!(
        sleep_click_at(res, ((bx + bw / 2) as f32) * gui_scale, ((by + bh / 2) as f32) * gui_scale),
        Some(SleepScreenAction::LeaveBed)
    );
    assert_eq!(sleep_click_at(res, 0.0, 0.0), None);
    assert_valid_screen_batches(&build_sleep_screen(
        res,
        ((bx + bw / 2) as f32) * gui_scale,
        ((by + bh / 2) as f32) * gui_scale,
    ));

    // Share to LAN screen: cycle gamemode, toggle cheats, start LAN, cancel
    let mut lan = ShareToLanState::default();
    assert_eq!(lan.game_mode_label(), "Game Mode: Survival");
    assert_eq!(lan.allow_cheats_label(), "Allow Cheats: OFF");

    let (gx, gy, gw, gh) = share_to_lan_game_mode_rect(res);
    let gm_act =
        share_to_lan_click_at(res, &lan, ((gx + gw / 2) as f32) * gui_scale, ((gy + gh / 2) as f32) * gui_scale)
            .unwrap();
    assert_eq!(gm_act, ShareToLanAction::CycleGameMode(LanGameMode::Spectator));
    assert!(!lan.apply(gm_act));
    assert_eq!(lan.game_mode_label(), "Game Mode: Spectator");

    let (cx, cy, cw, ch) = share_to_lan_cheats_rect(res);
    let ch_act =
        share_to_lan_click_at(res, &lan, ((cx + cw / 2) as f32) * gui_scale, ((cy + ch / 2) as f32) * gui_scale)
            .unwrap();
    assert_eq!(ch_act, ShareToLanAction::ToggleAllowCheats(true));
    assert!(!lan.apply(ch_act));
    assert_eq!(lan.allow_cheats_label(), "Allow Cheats: ON");

    let (sx, sy, sw_btn, sh_btn) = share_to_lan_start_rect(res);
    let start_act = share_to_lan_click_at(
        res,
        &lan,
        ((sx + sw_btn / 2) as f32) * gui_scale,
        ((sy + sh_btn / 2) as f32) * gui_scale,
    )
    .unwrap();
    assert_eq!(
        start_act,
        ShareToLanAction::StartLanWorld {
            game_mode: LanGameMode::Spectator,
            allow_cheats: true,
        }
    );
    assert!(lan.apply(start_act));

    let (kx, ky, kw, kh) = share_to_lan_cancel_rect(res);
    assert_eq!(
        share_to_lan_click_at(res, &lan, ((kx + kw / 2) as f32) * gui_scale, ((ky + kh / 2) as f32) * gui_scale),
        Some(ShareToLanAction::Cancel)
    );

    assert_valid_screen_batches(&build_share_to_lan_screen(
        res,
        &lan,
        ((sx + sw_btn / 2) as f32) * gui_scale,
        ((sy + sh_btn / 2) as f32) * gui_scale,
    ));
}

#[test]
fn multiplayer_scrolled_hitbox_clamping_scrollbar_and_colon_only_address_guard() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // 427x240, scale 3
    let gui_scale = res.scale_factor as f32;

    let rows: Vec<MultiplayerServerRow> = (0..12)
        .map(|i| MultiplayerServerRow {
            name: format!("Server {i}"),
            ip: format!("play{i}.example.com"),
            motd: "Line 1".to_string(),
            players_text: "10/100".to_string(),
            ping_ms: 42,
            favicon_key: None,
        })
        .collect();

    let max_scroll = multiplayer_max_scroll(res, rows.len());
    assert!(max_scroll > 0);

    // Over-scrolled input must clamp identically to build_multiplayer_menu_scrolled
    let (list_left, top, list_w, bottom) = multiplayer_list_bounds(res);
    let expected_y_last = top + 4 + 11 * MULTIPLAYER_ROW_HEIGHT - max_scroll;
    assert!(expected_y_last >= top && expected_y_last + 32 <= bottom);
    assert_eq!(
        multiplayer_action_at_scrolled(
            res,
            &rows,
            Some(0),
            max_scroll + 5000,
            ((list_left + list_w / 2) as f32) * gui_scale,
            ((expected_y_last + 10) as f32) * gui_scale,
        ),
        Some(MultiplayerAction::SelectRow(11))
    );

    // Scrollbar must render when max_scroll > 0
    let batches = build_multiplayer_menu_scrolled(res, &rows, Some(11), max_scroll, 0.0, 0.0);
    assert_valid_screen_batches(&batches);
    let has_thumb_highlight = batches.batches.iter().any(|(t, list)| {
        *t == ScreenTexture::Solid
            && list
                .vertices
                .iter()
                .any(|v| v.color == [192.0 / 255.0, 192.0 / 255.0, 192.0 / 255.0, 1.0])
    });
    assert!(has_thumb_highlight, "scrollable server list must draw vanilla scrollbar thumb");

    // GuiScreenAddServer: colon-only server address must be rejected (`split(":").length == 0`)
    let mut add = AddServerState::new_server();
    add.name_field.set_text("Valid Name");
    add.address_field.set_text(":::");
    assert!(!add.can_submit());
    add.address_field.set_text("localhost:25565");
    assert!(add.can_submit());
}

#[test]
fn main_menu_realms_copyright_holiday_splashes_and_minceraft_easter_egg() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    // Exact vanilla 1.8.9 copyright string (`GuiMainMenu.java:443`)
    assert_eq!(MAIN_MENU_FOOTER_RIGHT, "Copyright Mojang AB. Do not distribute!");

    // Exact holiday splash overrides (`GuiMainMenu.java:141-149`)
    assert_eq!(holiday_splash_override(12, 24), Some("Merry X-mas!"));
    assert_eq!(holiday_splash_override(1, 1), Some("Happy new year!"));
    assert_eq!(holiday_splash_override(10, 31), Some("OOoooOOOoooo! Spooky!"));
    assert_eq!(holiday_splash_override(12, 25), None);
    assert_eq!(holiday_splash_override(7, 4), None);

    // Exact MINCERAFT 1-in-10,000 threshold (`GuiMainMenu.java:418`: roll < 1.0E-4)
    assert!(is_minceraft_easter_egg(0.0));
    assert!(is_minceraft_easter_egg(0.000099));
    assert!(!is_minceraft_easter_egg(1.0e-4));
    assert!(!is_minceraft_easter_egg(0.5));
    assert!(!is_minceraft_easter_egg(f64::NAN));
    assert!(!is_minceraft_easter_egg(-0.1));

    // Realms is the third row of the centered stack.
    let base_y = gui_height / 2 - 52;
    let (rx, ry, rw, rh) = main_menu_realms_button_rect(res);
    assert_eq!((rx, ry, rw, rh), (gui_width / 2 - 100, base_y + 48, 200, 20));
    let hover_x = ((rx + rw / 2) as f32) * gui_scale;
    let hover_y = ((ry + rh / 2) as f32) * gui_scale;
    assert!(is_main_menu_realms_hovered(res, hover_x, hover_y));
    assert!(!is_main_menu_realms_hovered(res, 0.0, 0.0));

    // Hovering Realms switches quad #7 to UV_BUTTON_HOVERED and draws 5-slice MINCERAFT logo when enabled
    let minceraft_batches =
        build_main_menu_with_options(res, "Merry X-mas!", 0.25, hover_x, hover_y, true);
    assert_valid_screen_batches(&minceraft_batches);
    let title = minceraft_batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::TitleMinecraft)
        .map(|(_, l)| l)
        .expect("title batch");
    assert_eq!(title.quad_count(), 5, "MINCERAFT easter egg emits 5 logo slices");
    let widgets = minceraft_batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::GuiWidgets)
        .map(|(_, l)| l)
        .expect("widgets batch");
    assert_eq!(widgets.quad_count(), 8);
    assert_eq!(quad_uvs(widgets, 7), UV_BUTTON_HOVERED);
}

#[test]
fn hardcore_death_screen_places_delete_world_button_at_sh_div_4_plus_96() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    // Exact vanilla `GuiGameOver.java:16, 18`: y = sh / 4 + 96 (NOT sh / 4 + 72!)
    let (bx, by, bw, bh) = death_hardcore_button_rect(res);
    assert_eq!((bx, by, bw, bh), (gui_width / 2 - 100, gui_height / 4 + 96, 200, 20));
    let cx = ((bx + bw / 2) as f32) * gui_scale;
    let cy = ((by + bh / 2) as f32) * gui_scale;
    let old_respawn_cy = ((gui_height / 4 + 72 + 10) as f32) * gui_scale;

    assert_eq!(death_hardcore_action_at(res, 19, cx, cy), None); // cooldown locked
    assert_eq!(
        death_hardcore_action_at(res, 20, cx, cy),
        Some(DeathAction::TitleScreen)
    );
    assert_eq!(death_hardcore_action_at(res, 20, cx, old_respawn_cy), None);

    let batches = build_death_screen_hardcore(res, 9001, 20, true, true, cx, cy);
    assert_valid_screen_batches(&batches);
    let widgets = batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::GuiWidgets)
        .map(|(_, l)| l)
        .expect("hardcore death widgets");
    assert_eq!(widgets.quad_count(), 1);
    assert_eq!(quad_uvs(widgets, 0), UV_BUTTON_HOVERED);
    let expected_y_px = ((gui_height / 4 + 96) as f32) * gui_scale;
    assert!(
        (widgets.vertices[0].pos[1] - expected_y_px).abs() < 1e-4,
        "hardcore Delete world button must sit at y = (sh/4 + 96)*s = {expected_y_px}, got {}",
        widgets.vertices[0].pos[1]
    );
}

#[test]
fn sleep_screen_with_chat_renders_leave_bed_and_gui_chat_input_bar() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    let (bx, by, bw, bh) = sleep_leave_bed_rect(res);
    let hover_x = ((bx + bw / 2) as f32) * gui_scale;
    let hover_y = ((by + bh / 2) as f32) * gui_scale;

    let with_cursor = build_sleep_screen_with_chat(res, hover_x, hover_y, "good night", true);
    let without_cursor = build_sleep_screen_with_chat(res, hover_x, hover_y, "good night", false);
    assert_valid_screen_batches(&with_cursor);
    assert_valid_screen_batches(&without_cursor);

    // Chat box fill quad: x = 2..sw-2, y = sh-14..sh-2, color = 0x80000000
    let solid = with_cursor
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::Solid)
        .map(|(_, l)| l)
        .expect("sleep screen with chat must emit GuiChat solid fill");
    assert_eq!(solid.quad_count(), 1);
    assert!((solid.vertices[0].pos[0] - 2.0 * gui_scale).abs() < 1e-4);
    assert!((solid.vertices[0].pos[1] - ((gui_height - 14) as f32) * gui_scale).abs() < 1e-4);
    assert!((solid.vertices[2].pos[0] - ((gui_width - 2) as f32) * gui_scale).abs() < 1e-4);
    assert!((solid.vertices[2].pos[1] - ((gui_height - 2) as f32) * gui_scale).abs() < 1e-4);
    assert_eq!(solid.vertices[0].color, crate::screens::CHAT_INPUT_BG_COLOR);

    // Leave Bed button present and hovered
    let widgets = with_cursor
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::GuiWidgets)
        .map(|(_, l)| l)
        .expect("sleep screen must emit Leave Bed button");
    assert_eq!(widgets.quad_count(), 1);
    assert_eq!(quad_uvs(widgets, 0), UV_BUTTON_HOVERED);

    // Blinking `_` cursor adds 2 shadowed glyph quads when cursor_blink == true
    assert_eq!(
        with_cursor.total_quad_count() - without_cursor.total_quad_count(),
        2
    );

    // Zero resolution returns empty safely
    let zero = ScaledResolution {
        display_width: 0,
        display_height: 0,
        scaled_width: 0,
        scaled_height: 0,
        scaled_width_d: 0.0,
        scaled_height_d: 0.0,
        scale_factor: 0,
    };
    assert!(build_sleep_screen_with_chat(zero, 0.0, 0.0, "hi", true).is_empty());
}

#[test]
fn pass32_options_difficulty_disabled_and_localized_settings_screens() {
    let _guard = crate::i18n_bridge::test_write_guard();
    let mut map = std::collections::HashMap::new();
    map.insert("options.graphics".to_string(), "Графика".to_string());
    map.insert("options.graphics.fancy".to_string(), "Детальная".to_string());
    map.insert("options.on".to_string(), "ВКЛ".to_string());
    map.insert("options.off".to_string(), "ВЫКЛ".to_string());
    map.insert("options.sensitivity".to_string(), "Чувствительность".to_string());
    map.insert("options.sensitivity.min".to_string(), "*зевок*".to_string());
    map.insert("soundCategory.master".to_string(), "Общая громкость".to_string());
    map.insert("options.modelPart.cape".to_string(), "Плащ".to_string());
    map.insert("options.chat.visibility".to_string(), "Чат".to_string());
    map.insert("options.chat.visibility.full".to_string(), "Виден".to_string());
    map.insert("gui.yes".to_string(), "Да".to_string());
    map.insert("gui.no".to_string(), "Нет".to_string());
    map.insert("selectWorld.world".to_string(), "Мир".to_string());
    map.insert("selectWorld.cheats".to_string(), "Читы".to_string());
    map.insert("gameMode.survival".to_string(), "Выживание".to_string());
    crate::i18n_bridge::set_ui_translations(map);

    // 1. Options Difficulty button is non-clickable when disabled (Multiplayer / Hardcore)
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let vals = OptionsSliderValues::default();
    let (dx, dy, dw, dh) = options_control_rect(res, OptionsControl::DifficultyButton);
    let cx = ((dx + dw / 2) as f32) * gui_scale;
    let cy = ((dy + dh / 2) as f32) * gui_scale;
    assert_eq!(
        options_click_at_ex(res, &vals, cx, cy, OptionsDifficultyMode::DisabledNoLock),
        None
    );
    assert_eq!(
        options_click_at_ex(res, &vals, cx, cy, OptionsDifficultyMode::Hidden),
        Some(OptionsAction::ToggleRealmsNotifications(false))
    );
    assert!(matches!(
        options_click_at_ex(
            res,
            &vals,
            cx,
            cy,
            OptionsDifficultyMode::SingleplayerUnlocked
        ),
        Some(OptionsAction::CycleDifficulty(3))
    ));
    let disabled_batches = build_options_menu_ex(
        res,
        &vals,
        cx,
        cy,
        OptionsDifficultyMode::DisabledNoLock,
    );
    assert_valid_screen_batches(&disabled_batches);

    // 2. Localized labels across Video, Controls, Sounds, Skin, Chat, YesNo, SelectWorld
    let vid = crate::settings_screens::VideoSettingsValues::default();
    assert_eq!(
        crate::settings_screens::format_video_option_label(
            crate::settings_screens::VideoOption::Graphics,
            &vid
        ),
        "Графика: Детальная"
    );
    assert_eq!(
        crate::settings_screens::format_controls_sensitivity_label(0.0),
        "Чувствительность: *зевок*"
    );
    assert_eq!(
        crate::settings_screens::format_sound_label(
            crate::settings_screens::SoundCategory::Master,
            0.0
        ),
        "Общая громкость: ВЫКЛ"
    );
    assert_eq!(
        crate::settings_screens::format_skin_part_label(
            crate::settings_screens::SkinModelPart::Cape,
            true
        ),
        "Плащ: ВКЛ"
    );
    let chat_opts = crate::extra_menus::ChatOptionsState::default();
    assert_eq!(
        crate::extra_menus::format_chat_option_text(
            crate::extra_menus::ChatOptionControl::Visibility,
            &chat_opts
        ),
        "Чат: Виден"
    );
    let yn = crate::resource_pack_and_lang_screens::YesNoDialogState::new("A", "B");
    assert_eq!(yn.confirm_text, "Да");
    assert_eq!(yn.cancel_text, "Нет");
    let entry = crate::world_and_server_screens::SavedWorldEntry {
        cheats_enabled: true,
        ..Default::default()
    };
    assert_eq!(entry.display_title(0), "Мир 1");
    assert_eq!(entry.metadata_line(), "Выживание, Читы");

    // Restore empty translations so subsequent tests observe default English fallbacks
    crate::i18n_bridge::set_ui_translations(std::collections::HashMap::new());
}

#[test]
fn pass42_lan_scan_spinner_and_lock_icon_uv_parity() {
    let _guard = crate::i18n_bridge::test_read_guard();
    // 1. `ServerListEntryLanScan` exact 300ms 4-phase spinner
    assert_eq!(lan_scan_spinner_frame(0), "O o o");
    assert_eq!(lan_scan_spinner_frame(300), "o O o");
    assert_eq!(lan_scan_spinner_frame(600), "o o O");
    assert_eq!(lan_scan_spinner_frame(900), "o O o");
    assert_eq!(lan_scan_spinner_frame(1200), "O o o");

    // 2. Multiplayer screen with LAN scanning footer emits extra text quads without breaking layout
    let res = calc_gui_scale(854, 480, 2);
    let without_scan = build_multiplayer_menu_with_lan_scan(res, &[], None, false, 0, 0.0, 0.0, None);
    let with_scan = build_multiplayer_menu_with_lan_scan(res, &[], None, false, 0, 0.0, 0.0, Some(600));
    assert_valid_screen_batches(&with_scan);
    let font_quads = |b: &ScreenDrawBatches| -> usize {
        b.batches
            .iter()
            .filter(|(t, _)| *t == ScreenTexture::FontAscii)
            .map(|(_, d)| d.quad_count())
            .sum()
    };
    assert!(
        font_quads(&with_scan) > font_quads(&without_scan),
        "LAN scan entry must render Scanning text + spinner quads"
    );

    // 3. `GuiLockIconButton` exact 6-state UVs in `widgets.png`
    assert_eq!(lock_icon_uv(true, true, false), sprite_uv(0, 146, 20, 20));
    assert_eq!(lock_icon_uv(true, true, true), sprite_uv(0, 166, 20, 20));
    assert_eq!(lock_icon_uv(true, false, true), sprite_uv(0, 186, 20, 20));
    assert_eq!(lock_icon_uv(false, true, false), sprite_uv(20, 146, 20, 20));
    assert_eq!(lock_icon_uv(false, true, true), sprite_uv(20, 166, 20, 20));
    assert_eq!(lock_icon_uv(false, false, false), sprite_uv(20, 186, 20, 20));
}
