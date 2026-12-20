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
        if v.uv[0] >= 0.0 {
            assert!(
                (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                "vertex {i} textured UV out of [0,1]: {:?}",
                v.uv
            );
        }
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

fn has_texture(batches: &ScreenDrawBatches, tex: ScreenTexture) -> bool {
    batches.batches.iter().any(|(t, _)| *t == tex)
}

#[test]
fn video_settings_all_controls_labels_sliders_and_clicks() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    // 1920x1080 scale 2 -> 960x540 (tall enough to fit all 8 rows without scrolling)
    let res_tall = calc_gui_scale(1920, 1080, 2);
    let s_tall = res_tall.scale_factor as f32;

    let mut vals = VideoSettingsValues::default();
    assert_eq!(format_video_option_label(VideoOption::Graphics, &vals), "Graphics: Fancy");
    assert_eq!(
        format_video_option_label(VideoOption::RenderDistance, &vals),
        "Render Distance: 12 chunks"
    );
    assert_eq!(
        format_video_option_label(VideoOption::AmbientOcclusion, &vals),
        "Smooth Lighting: Maximum"
    );
    assert_eq!(
        format_video_option_label(VideoOption::FramerateLimit, &vals),
        "Max Framerate: 120 fps"
    );
    assert_eq!(format_video_option_label(VideoOption::Anaglyph, &vals), "3D Anaglyph: OFF");
    assert_eq!(
        format_video_option_label(VideoOption::ViewBobbing, &vals),
        "View Bobbing: ON"
    );
    assert_eq!(format_video_option_label(VideoOption::GuiScale, &vals), "GUI Scale: Auto");
    assert_eq!(format_video_option_label(VideoOption::Gamma, &vals), "Brightness: Moody");
    assert_eq!(format_video_option_label(VideoOption::RenderClouds, &vals), "Clouds: Fancy");
    assert_eq!(format_video_option_label(VideoOption::Particles, &vals), "Particles: All");
    assert_eq!(
        format_video_option_label(VideoOption::UseFullscreen, &vals),
        "Fullscreen: OFF"
    );
    assert_eq!(format_video_option_label(VideoOption::EnableVsync, &vals), "Use VSync: ON");
    assert_eq!(format_video_option_label(VideoOption::MipmapLevels, &vals), "Mipmap Levels: 4");
    assert_eq!(
        format_video_option_label(VideoOption::BlockAlternatives, &vals),
        "Alternate Blocks: ON"
    );
    assert_eq!(format_video_option_label(VideoOption::UseVbo, &vals), "Use VBOs: OFF");
    assert_eq!(
        format_video_option_label(VideoOption::EntityShadows, &vals),
        "Entity Shadows: ON"
    );

    // Click Graphics -> Fast
    let (gx, gy, gw, gh) = video_option_rect(res_tall, VideoOption::Graphics);
    let act = video_settings_click_at(
        res_tall,
        &vals,
        ((gx + gw / 2) as f32) * s_tall,
        ((gy + gh / 2) as f32) * s_tall,
    )
    .unwrap();
    assert_eq!(act, VideoSettingsAction::ToggleGraphics(false));
    assert!(!vals.apply(act));
    assert_eq!(format_video_option_label(VideoOption::Graphics, &vals), "Graphics: Fast");

    // Drag Max Framerate all the way right -> 260 (Unlimited) and all the way left -> 10 fps
    let (fx, fy, fw, fh) = video_option_rect(res_tall, VideoOption::FramerateLimit);
    let act_max = video_settings_click_at(
        res_tall,
        &vals,
        ((fx + fw - 4) as f32) * s_tall,
        ((fy + fh / 2) as f32) * s_tall,
    )
    .unwrap();
    assert_eq!(act_max, VideoSettingsAction::SetMaxFramerate(260));
    vals.apply(act_max);
    assert_eq!(
        format_video_option_label(VideoOption::FramerateLimit, &vals),
        "Max Framerate: Unlimited"
    );

    let act_min = video_settings_click_at(
        res_tall,
        &vals,
        ((fx + 4) as f32) * s_tall,
        ((fy + fh / 2) as f32) * s_tall,
    )
    .unwrap();
    assert_eq!(act_min, VideoSettingsAction::SetMaxFramerate(10));
    vals.apply(act_min);
    assert_eq!(
        format_video_option_label(VideoOption::FramerateLimit, &vals),
        "Max Framerate: 10 fps"
    );

    // Brightness slider: mid -> +50%, right -> Bright
    let (bx, by, bw, bh) = video_option_rect(res_tall, VideoOption::Gamma);
    let mid_act = video_settings_click_at(
        res_tall,
        &vals,
        ((bx + bw / 2) as f32) * s_tall,
        ((by + bh / 2) as f32) * s_tall,
    )
    .unwrap();
    vals.apply(mid_act);
    assert_eq!(format_video_option_label(VideoOption::Gamma, &vals), "Brightness: +50%");

    let right_act = video_settings_click_at(
        res_tall,
        &vals,
        ((bx + bw - 4) as f32) * s_tall,
        ((by + bh / 2) as f32) * s_tall,
    )
    .unwrap();
    vals.apply(right_act);
    assert_eq!(format_video_option_label(VideoOption::Gamma, &vals), "Brightness: Bright");

    // Mipmap slider left edge -> OFF
    let (mx, my, _mw, mh) = video_option_rect(res_tall, VideoOption::MipmapLevels);
    let mip_act = video_settings_click_at(
        res_tall,
        &vals,
        ((mx + 4) as f32) * s_tall,
        ((my + mh / 2) as f32) * s_tall,
    )
    .unwrap();
    assert_eq!(mip_act, VideoSettingsAction::SetMipmapLevels(0));
    vals.apply(mip_act);
    assert_eq!(format_video_option_label(VideoOption::MipmapLevels, &vals), "Mipmap Levels: OFF");

    // Render distance edges 2..=32
    assert_eq!(ratio_to_video_render_distance(0.0), 2);
    assert_eq!(ratio_to_video_render_distance(1.0), 32);
    assert!((video_render_distance_to_ratio(17) - 0.5).abs() < 1e-5);

    // Cycle Smooth Lighting: Maximum (2) -> OFF (0) -> Minimum (1) -> Maximum (2)
    vals.apply(VideoSettingsAction::CycleAmbientOcclusion(0));
    assert_eq!(
        format_video_option_label(VideoOption::AmbientOcclusion, &vals),
        "Smooth Lighting: OFF"
    );
    vals.apply(VideoSettingsAction::CycleAmbientOcclusion(1));
    assert_eq!(
        format_video_option_label(VideoOption::AmbientOcclusion, &vals),
        "Smooth Lighting: Minimum"
    );

    // Cycle Clouds & Particles
    vals.apply(VideoSettingsAction::CycleClouds(0));
    assert_eq!(format_video_option_label(VideoOption::RenderClouds, &vals), "Clouds: OFF");
    vals.apply(VideoSettingsAction::CycleClouds(1));
    assert_eq!(format_video_option_label(VideoOption::RenderClouds, &vals), "Clouds: Fast");
    vals.apply(VideoSettingsAction::CycleParticles(1));
    assert_eq!(
        format_video_option_label(VideoOption::Particles, &vals),
        "Particles: Decreased"
    );
    vals.apply(VideoSettingsAction::CycleParticles(2));
    assert_eq!(
        format_video_option_label(VideoOption::Particles, &vals),
        "Particles: Minimal"
    );

    // Both outer rows are accessible at the minimum GUI height.
    let res_720 = calc_gui_scale(1280, 720, 0);
    let s_720 = res_720.scale_factor as f32;
    assert_eq!(video_settings_click_at(res_720, &vals, 150.0 * s_720, 10.0 * s_720), None);

    let (ex, ey, ew, eh) = video_option_rect(res_720, VideoOption::EntityShadows);
    let ent_act = video_settings_click_at(
        res_720,
        &vals,
        ((ex + ew / 2) as f32) * s_720,
        ((ey + eh / 2) as f32) * s_720,
    );
    assert_eq!(ent_act, Some(VideoSettingsAction::ToggleEntityShadows(false)));

    // Done button returns Done
    let (dx, dy, dw, dh) = video_done_button_rect(res_720);
    let done = video_settings_click_at(
        res_720,
        &vals,
        ((dx + dw / 2) as f32) * s_720,
        ((dy + dh / 2) as f32) * s_720,
    );
    assert_eq!(done, Some(VideoSettingsAction::Done));
    assert!(vals.apply(VideoSettingsAction::Done));

    // Build draw batches and verify authentic textures & valid geometry
    let batches = build_video_settings_screen(res_720, &vals, 200.0 * s_720, 100.0 * s_720);
    assert_valid_screen_batches(&batches);
    assert!(has_texture(&batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&batches, ScreenTexture::GuiWidgets));
    assert!(has_texture(&batches, ScreenTexture::FontAscii));
    assert!(has_texture(&batches, ScreenTexture::Solid));
}

#[test]
fn controls_all_33_keybinds_rebind_conflicts_reset_and_scroll() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let mut state = ControlsScreenState::default();
    assert_eq!(state.keybinds.len(), 33);
    assert_eq!(VANILLA_KEYBIND_COUNT, 33);
    assert!(!state.has_modified_keybinds());

    // Verify all 6 categories are present and sorted alphabetically with 39 total rows (33 + 6)
    let rows = state.list_rows();
    assert_eq!(rows.len(), 39);
    let categories: Vec<KeybindCategory> = rows
        .iter()
        .filter_map(|r| match *r {
            KeybindListRow::Category(c) => Some(c),
            KeybindListRow::Binding(_) => None,
        })
        .collect();
    assert_eq!(
        categories,
        vec![
            KeybindCategory::Gameplay,
            KeybindCategory::Inventory,
            KeybindCategory::Miscellaneous,
            KeybindCategory::Movement,
            KeybindCategory::Multiplayer,
            KeybindCategory::Streaming,
        ]
    );

    // Verify exact LWJGL 2 formatting
    assert_eq!(format_lwjgl_key(-100), "Button 1");
    assert_eq!(format_lwjgl_key(-99), "Button 2");
    assert_eq!(format_lwjgl_key(-98), "Button 3");
    assert_eq!(format_lwjgl_key(0), "NONE");
    assert_eq!(format_lwjgl_key(17), "W");
    assert_eq!(format_lwjgl_key(57), "SPACE");
    assert_eq!(format_lwjgl_key(42), "LSHIFT");
    assert_eq!(format_lwjgl_key(29), "LCONTROL");
    assert_eq!(format_lwjgl_key(87), "F11");

    // Sensitivity extremes & midpoint
    assert_eq!(format_controls_sensitivity_label(0.0), "Sensitivity: *yawn*");
    assert_eq!(format_controls_sensitivity_label(0.5), "Sensitivity: 100%");
    assert_eq!(format_controls_sensitivity_label(1.0), "Sensitivity: HYPERSPEED!!!");

    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;

    // Top controls: Invert Mouse, Sensitivity, Touchscreen
    let (ix, iy, iw, ih) = controls_top_option_rect(res, ControlsTopOption::InvertMouse);
    let inv_act = controls_click_at(res, &state, ((ix + iw / 2) as f32) * gui_scale, ((iy + ih / 2) as f32) * gui_scale);
    assert_eq!(inv_act, Some(ControlsAction::ToggleInvertMouse(true)));
    state.apply(inv_act.unwrap());
    assert!(state.invert_mouse);

    let (sx, sy, sw_btn, sh_btn) = controls_top_option_rect(res, ControlsTopOption::Sensitivity);
    let sens_act = controls_click_at(
        res,
        &state,
        ((sx + sw_btn - 4) as f32) * gui_scale,
        ((sy + sh_btn / 2) as f32) * gui_scale,
    );
    assert_eq!(sens_act, Some(ControlsAction::SetSensitivity(1.0)));
    state.apply(sens_act.unwrap());
    assert_eq!(format_controls_sensitivity_label(state.sensitivity), "Sensitivity: HYPERSPEED!!!");

    let (tx, ty, tw, th) = controls_top_option_rect(res, ControlsTopOption::Touchscreen);
    let touch_act = controls_click_at(res, &state, ((tx + tw / 2) as f32) * gui_scale, ((ty + th / 2) as f32) * gui_scale);
    assert_eq!(touch_act, Some(ControlsAction::ToggleTouchscreen(true)));
    state.apply(touch_act.unwrap());
    assert!(state.touchscreen);

    // Reset Keys disabled when no keybinds are modified
    let (rx, ry, rw, rh) = controls_reset_all_button_rect(res);
    assert_eq!(
        controls_click_at(res, &state, ((rx + rw / 2) as f32) * gui_scale, ((ry + rh / 2) as f32) * gui_scale),
        None
    );

    // Click first keybind row (row_idx = 1 -> Gameplay: Attack/Destroy, kb_idx = 0)
    let (btn_change, btn_reset) = controls_key_row_rects(res, 1, 0);
    // Per-row reset is disabled while default
    assert_eq!(
        controls_click_at(
            res,
            &state,
            ((btn_reset.0 + btn_reset.2 / 2) as f32) * gui_scale,
            ((btn_reset.1 + btn_reset.3 / 2) as f32) * gui_scale,
        ),
        None
    );

    // Click change button -> enters listening mode (`> Button 1 <`)
    let start = controls_click_at(
        res,
        &state,
        ((btn_change.0 + btn_change.2 / 2) as f32) * gui_scale,
        ((btn_change.1 + btn_change.3 / 2) as f32) * gui_scale,
    );
    assert_eq!(start, Some(ControlsAction::StartRebind(0)));
    state.apply(start.unwrap());
    assert_eq!(state.listening_index, Some(0));
    assert_eq!(format_keybind_button_label(&state, 0), "§f> §eButton 1§f <");

    // Rebind to key 16 ('Q', same as Drop Item -> conflict!)
    let bound = state.handle_key_press(16);
    assert_eq!(bound, Some(ControlsAction::BindKey { index: 0, key_code: 16 }));
    assert_eq!(state.listening_index, None);
    assert!(state.has_conflict(0));
    assert!(state.has_conflict(1));
    assert_eq!(format_keybind_button_label(&state, 0), "§cQ");
    assert!(state.has_modified_keybinds());

    // ESC unbinds to 0 (NONE), which clears conflict (NONE never conflicts with NONE)
    state.apply(ControlsAction::StartRebind(0));
    let esc = state.handle_key_press(1);
    assert_eq!(esc, Some(ControlsAction::BindKey { index: 0, key_code: 0 }));
    assert!(!state.has_conflict(0));
    assert_eq!(format_keybind_button_label(&state, 0), "NONE");

    // While listening, clicking anywhere binds LMB (-100)
    state.apply(ControlsAction::StartRebind(1));
    let lmb = controls_click_at(res, &state, 10.0 * gui_scale, 10.0 * gui_scale);
    assert_eq!(lmb, Some(ControlsAction::BindKey { index: 1, key_code: -100 }));
    state.apply(lmb.unwrap());

    // Per-row reset now works on row 1 (kb_idx = 0)
    let reset_one = controls_click_at(
        res,
        &state,
        ((btn_reset.0 + btn_reset.2 / 2) as f32) * gui_scale,
        ((btn_reset.1 + btn_reset.3 / 2) as f32) * gui_scale,
    );
    assert_eq!(reset_one, Some(ControlsAction::ResetKey(0)));
    state.apply(reset_one.unwrap());
    assert!(!state.keybinds[0].is_modified());
    assert!(state.has_modified_keybinds()); // kb_idx 1 still modified

    // Reset Keys now enabled & resets everything
    let reset_all = controls_click_at(
        res,
        &state,
        ((rx + rw / 2) as f32) * gui_scale,
        ((ry + rh / 2) as f32) * gui_scale,
    );
    assert_eq!(reset_all, Some(ControlsAction::ResetAllKeys));
    state.apply(reset_all.unwrap());
    assert!(!state.has_modified_keybinds());

    // Scrolling down works and clamps cleanly
    assert!(controls_max_scroll(res, &state) > 0);
    state.scroll_by(200.0, res);
    assert!(state.scroll_offset > 0.0);

    // Done button
    let (dx, dy, dw, dh) = controls_done_button_rect(res);
    assert_eq!(
        controls_click_at(res, &state, ((dx + dw / 2) as f32) * gui_scale, ((dy + dh / 2) as f32) * gui_scale),
        Some(ControlsAction::Done)
    );

    // Build draw batches
    let batches = build_controls_screen(res, &state, 200.0 * gui_scale, 120.0 * gui_scale);
    assert_valid_screen_batches(&batches);
    assert!(has_texture(&batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&batches, ScreenTexture::GuiWidgets));
    assert!(has_texture(&batches, ScreenTexture::FontAscii));
    assert!(has_texture(&batches, ScreenTexture::Solid));
}

#[test]
fn sounds_screen_master_full_width_and_8_categories() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let mut vals = SoundSettingsValues::default();

    // Master Volume is full-width 310px across both columns
    let (mx, my, mw, mh) = sound_slider_rect(res, SoundCategory::Master);
    assert_eq!(mw, 310);
    assert_eq!(mh, 20);
    assert_eq!(format_sound_label(SoundCategory::Master, 1.0), "Master Volume: 100%");
    assert_eq!(format_sound_label(SoundCategory::Master, 0.0), "Master Volume: OFF");
    assert_eq!(format_sound_label(SoundCategory::Records, 0.5), "Jukebox/Noteblocks: 50%");

    // Drag Master Volume to left edge -> 0.0 (OFF)
    let act = sounds_click_at(res, ((mx + 4) as f32) * gui_scale, ((my + mh / 2) as f32) * gui_scale).unwrap();
    assert_eq!(act, SoundSettingsAction::SetVolume(SoundCategory::Master, 0.0));
    assert!(!vals.apply(act));
    assert_eq!(vals.volume(SoundCategory::Master), 0.0);

    // Every one of the 8 sub-categories is 150x20 and hit-tests cleanly in 2 columns
    for (i, &cat) in SoundCategory::ALL[1..].iter().enumerate() {
        let (bx, by, bw, bh) = sound_slider_rect(res, cat);
        assert_eq!(bw, 150);
        assert_eq!(bh, 20);
        let expected_x = if i % 2 == 0 {
            (res.scaled_width as i32) / 2 - 155
        } else {
            (res.scaled_width as i32) / 2 + 5
        };
        assert_eq!(bx, expected_x);
        let click = sounds_click_at(res, ((bx + bw / 2) as f32) * gui_scale, ((by + bh / 2) as f32) * gui_scale);
        match click {
            Some(SoundSettingsAction::SetVolume(hit_cat, ratio)) => {
                assert_eq!(hit_cat, cat);
                assert!((ratio - 0.5).abs() < 0.02);
                vals.apply(SoundSettingsAction::SetVolume(hit_cat, ratio));
            }
            other => panic!("expected SetVolume for {cat:?}, got {other:?}"),
        }
    }

    // Done button
    let (dx, dy, dw, dh) = sounds_done_button_rect(res);
    assert_eq!(
        sounds_click_at(res, ((dx + dw / 2) as f32) * gui_scale, ((dy + dh / 2) as f32) * gui_scale),
        Some(SoundSettingsAction::Done)
    );
    assert!(vals.apply(SoundSettingsAction::Done));

    // Build draw batches (no fake solid dirt: only OptionsBackground + GuiWidgets + FontAscii)
    let batches = build_sounds_screen(res, &vals, ((mx + mw / 2) as f32) * gui_scale, ((my + mh / 2) as f32) * gui_scale);
    assert_valid_screen_batches(&batches);
    assert!(has_texture(&batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&batches, ScreenTexture::GuiWidgets));
    assert!(has_texture(&batches, ScreenTexture::FontAscii));
    assert!(!has_texture(&batches, ScreenTexture::Solid));
}

#[test]
fn chat_settings_all_10_controls_formulas_and_clicks() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let mut vals = ChatSettingsValues::default();

    // Exact vanilla 1.8.9 default formatting
    assert_eq!(format_chat_option_label(ChatSettingsOption::Visibility, &vals), "Chat: Shown");
    assert_eq!(format_chat_option_label(ChatSettingsOption::Color, &vals), "Colors: ON");
    assert_eq!(format_chat_option_label(ChatSettingsOption::Links, &vals), "Web Links: ON");
    assert_eq!(format_chat_option_label(ChatSettingsOption::Opacity, &vals), "Opacity: 100%");
    assert_eq!(
        format_chat_option_label(ChatSettingsOption::LinksPrompt, &vals),
        "Prompt on Links: ON"
    );
    assert_eq!(format_chat_option_label(ChatSettingsOption::Scale, &vals), "Scale: 100%");
    assert_eq!(
        format_chat_option_label(ChatSettingsOption::HeightFocused, &vals),
        "Focused Height: 180px"
    );
    assert_eq!(
        format_chat_option_label(ChatSettingsOption::HeightUnfocused, &vals),
        "Unfocused Height: 90px"
    );
    assert_eq!(format_chat_option_label(ChatSettingsOption::Width, &vals), "Width: 320px");
    assert_eq!(
        format_chat_option_label(ChatSettingsOption::ReducedDebugInfo, &vals),
        "Reduced Debug Info: OFF"
    );

    // Chat box pixel bounds
    assert_eq!(calculate_chatbox_width(0.0), 40);
    assert_eq!(calculate_chatbox_width(1.0), 320);
    assert_eq!(calculate_chatbox_height(0.0), 20);
    assert_eq!(calculate_chatbox_height(1.0), 180);

    // Cycle visibility: Shown -> Commands Only -> Hidden -> Shown
    let (vx, vy, vw, vh) = chat_settings_control_rect(res, ChatSettingsOption::Visibility);
    let v1 = chat_settings_click_at(res, &vals, ((vx + vw / 2) as f32) * gui_scale, ((vy + vh / 2) as f32) * gui_scale)
        .unwrap();
    assert_eq!(v1, ChatSettingsAction::CycleVisibility(ChatVisibility::System));
    vals.apply(v1);
    assert_eq!(format_chat_option_label(ChatSettingsOption::Visibility, &vals), "Chat: Commands Only");
    let v2 = chat_settings_click_at(res, &vals, ((vx + vw / 2) as f32) * gui_scale, ((vy + vh / 2) as f32) * gui_scale)
        .unwrap();
    assert_eq!(v2, ChatSettingsAction::CycleVisibility(ChatVisibility::Hidden));
    vals.apply(v2);
    assert_eq!(format_chat_option_label(ChatSettingsOption::Visibility, &vals), "Chat: Hidden");

    // Opacity left edge -> 10%
    let (ox, oy, _ow, oh) = chat_settings_control_rect(res, ChatSettingsOption::Opacity);
    let op = chat_settings_click_at(res, &vals, ((ox + 4) as f32) * gui_scale, ((oy + oh / 2) as f32) * gui_scale).unwrap();
    assert_eq!(op, ChatSettingsAction::SetOpacity(0.0));
    vals.apply(op);
    assert_eq!(format_chat_option_label(ChatSettingsOption::Opacity, &vals), "Opacity: 10%");

    // Scale left edge -> OFF
    let (scx, scy, _scw, sch) = chat_settings_control_rect(res, ChatSettingsOption::Scale);
    let sc = chat_settings_click_at(res, &vals, ((scx + 4) as f32) * gui_scale, ((scy + sch / 2) as f32) * gui_scale)
        .unwrap();
    vals.apply(sc);
    assert_eq!(format_chat_option_label(ChatSettingsOption::Scale, &vals), "Scale: OFF");

    // Done button
    let (dx, dy, dw, dh) = chat_settings_done_button_rect(res);
    assert_eq!(
        chat_settings_click_at(res, &vals, ((dx + dw / 2) as f32) * gui_scale, ((dy + dh / 2) as f32) * gui_scale),
        Some(ChatSettingsAction::Done)
    );
    assert!(vals.apply(ChatSettingsAction::Done));

    let batches = build_chat_settings_screen(res, &vals, 0.0, 0.0);
    assert_valid_screen_batches(&batches);
    assert!(has_texture(&batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&batches, ScreenTexture::GuiWidgets));
    assert!(has_texture(&batches, ScreenTexture::FontAscii));
    assert!(!has_texture(&batches, ScreenTexture::Solid));
}

#[test]
fn skin_customization_all_7_parts_bitmask_and_done() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let mut vals = SkinCustomizationValues::default();
    assert_eq!(vals.bitmask(), 0x7F);

    for part in SkinModelPart::ALL {
        assert!(vals.is_enabled(part));
        let (bx, by, bw, bh) = skin_part_button_rect(res, part);
        assert_eq!(bw, 150);
        assert_eq!(bh, 20);
        let act = skin_customization_click_at(
            res,
            &vals,
            ((bx + bw / 2) as f32) * gui_scale,
            ((by + bh / 2) as f32) * gui_scale,
        )
        .unwrap();
        assert_eq!(act, SkinCustomizationAction::TogglePart(part, false));
        assert!(!vals.apply(act));
        assert!(!vals.is_enabled(part));
        assert_eq!(format_skin_part_label(part, false), format!("{}: OFF", part.label()));
    }
    assert_eq!(vals.bitmask(), 0x00);

    // Done button sits on row 4 (`sh / 6 + 96`)
    let (dx, dy, dw, dh) = skin_done_button_rect(res);
    assert_eq!(dy, (res.scaled_height as i32) / 6 + 96);
    assert_eq!(dw, 200);
    assert_eq!(
        skin_customization_click_at(res, &vals, ((dx + dw / 2) as f32) * gui_scale, ((dy + dh / 2) as f32) * gui_scale),
        Some(SkinCustomizationAction::Done)
    );
    assert!(vals.apply(SkinCustomizationAction::Done));

    let batches = build_skin_customization_screen(
        res,
        &vals,
        ((dx + dw / 2) as f32) * gui_scale,
        ((dy + dh / 2) as f32) * gui_scale,
    );
    assert_valid_screen_batches(&batches);
    assert!(has_texture(&batches, ScreenTexture::OptionsBackground));
    assert!(has_texture(&batches, ScreenTexture::GuiWidgets));
    assert!(has_texture(&batches, ScreenTexture::FontAscii));
    assert!(!has_texture(&batches, ScreenTexture::Solid));
}

#[test]
fn hostile_nan_and_zero_resolutions_never_panic_or_emit_nans() {
    let zero = ScaledResolution {
        display_width: 0,
        display_height: 0,
        scaled_width: 0,
        scaled_height: 0,
        scaled_width_d: 0.0,
        scaled_height_d: 0.0,
        scale_factor: 0,
    };
    assert!(build_video_settings_screen(zero, &VideoSettingsValues::default(), 0.0, 0.0).is_empty());
    assert!(build_controls_screen(zero, &ControlsScreenState::default(), 0.0, 0.0).is_empty());
    assert!(build_sounds_screen(zero, &SoundSettingsValues::default(), 0.0, 0.0).is_empty());
    assert!(build_chat_settings_screen(zero, &ChatSettingsValues::default(), 0.0, 0.0).is_empty());
    assert!(build_skin_customization_screen(zero, &SkinCustomizationValues::default(), 0.0, 0.0).is_empty());

    let res = calc_gui_scale(1280, 720, 0);
    let video_nan = VideoSettingsValues {
        gamma: f32::NAN,
        ..VideoSettingsValues::default()
    };
    let controls_nan = ControlsScreenState {
        sensitivity: f32::NEG_INFINITY,
        scroll_offset: f32::NAN,
        ..ControlsScreenState::default()
    };
    let sounds_nan = SoundSettingsValues {
        volumes: [f32::NAN; SOUND_CATEGORY_COUNT],
    };
    let chat_nan = ChatSettingsValues {
        opacity: f32::NAN,
        scale: f32::INFINITY,
        height_focused: f32::NEG_INFINITY,
        height_unfocused: f32::NAN,
        width: f32::NAN,
        ..ChatSettingsValues::default()
    };

    assert_valid_screen_batches(&build_video_settings_screen(res, &video_nan, f32::NAN, f32::INFINITY));
    assert_valid_screen_batches(&build_controls_screen(res, &controls_nan, f32::NAN, 0.0));
    assert_valid_screen_batches(&build_sounds_screen(res, &sounds_nan, f32::INFINITY, f32::NAN));
    assert_valid_screen_batches(&build_chat_settings_screen(res, &chat_nan, f32::NAN, f32::NAN));
    assert_valid_screen_batches(&build_skin_customization_screen(
        res,
        &SkinCustomizationValues::from_bitmask(0xFF),
        f32::NAN,
        0.0,
    ));
}

#[test]
fn sounds_and_video_continuous_drag_helpers_only_update_sliders() {
    let res = calc_gui_scale(1920, 1080, 2); // 960x540 (all video rows visible)
    let gui_scale = res.scale_factor as f32;

    // 1. Sounds drag updates Master & sub-category sliders smoothly, never triggers Done
    let (mx, my, mw, mh) = sound_slider_rect(res, SoundCategory::Master);
    assert_eq!(
        sounds_drag_at(res, ((mx + 4) as f32) * gui_scale, ((my + mh / 2) as f32) * gui_scale),
        Some(SoundSettingsAction::SetVolume(SoundCategory::Master, 0.0))
    );
    match sounds_drag_at(res, ((mx + mw / 2) as f32) * gui_scale, ((my + mh / 2) as f32) * gui_scale) {
        Some(SoundSettingsAction::SetVolume(SoundCategory::Master, v)) => {
            assert!((v - 0.5).abs() < 0.01);
        }
        other => panic!("expected Master drag ~0.5, got {other:?}"),
    }
    assert_eq!(
        sounds_drag_at(res, ((mx + mw - 4) as f32) * gui_scale, ((my + mh / 2) as f32) * gui_scale),
        Some(SoundSettingsAction::SetVolume(SoundCategory::Master, 1.0))
    );
    // Dragging over Done returns None
    let (sdx, sdy, sdw, sdh) = sounds_done_button_rect(res);
    assert_eq!(
        sounds_drag_at(res, ((sdx + sdw / 2) as f32) * gui_scale, ((sdy + sdh / 2) as f32) * gui_scale),
        None
    );
    // Locked slider drag clamps past left/right bounds
    assert_eq!(
        sound_slider_drag_value(res, SoundCategory::Music, -100.0),
        Some(SoundSettingsAction::SetVolume(SoundCategory::Music, 0.0))
    );
    assert_eq!(
        sound_slider_drag_value(res, SoundCategory::Music, 5000.0),
        Some(SoundSettingsAction::SetVolume(SoundCategory::Music, 1.0))
    );

    // 2. Video settings drag updates sliders only, ignores toggles & Done
    let (gx, gy, gw, gh) = video_option_rect(res, VideoOption::Graphics);
    assert_eq!(
        video_settings_drag_at(res, ((gx + gw / 2) as f32) * gui_scale, ((gy + gh / 2) as f32) * gui_scale),
        None
    );
    let (vdx, vdy, vdw, vdh) = video_done_button_rect(res);
    assert_eq!(
        video_settings_drag_at(res, ((vdx + vdw / 2) as f32) * gui_scale, ((vdy + vdh / 2) as f32) * gui_scale),
        None
    );

    let (rdx, rdy, rdw, rdh) = video_option_rect(res, VideoOption::RenderDistance);
    assert_eq!(
        video_settings_drag_at(res, ((rdx + 4) as f32) * gui_scale, ((rdy + rdh / 2) as f32) * gui_scale),
        Some(VideoSettingsAction::SetRenderDistance(2))
    );
    assert_eq!(
        video_settings_drag_at(
            res,
            ((rdx + rdw - 4) as f32) * gui_scale,
            ((rdy + rdh / 2) as f32) * gui_scale
        ),
        Some(VideoSettingsAction::SetRenderDistance(32))
    );

    let (bx, by, bw, bh) = video_option_rect(res, VideoOption::Gamma);
    match video_settings_drag_at(res, ((bx + bw / 2) as f32) * gui_scale, ((by + bh / 2) as f32) * gui_scale) {
        Some(VideoSettingsAction::SetGamma(g)) => assert!((g - 0.5).abs() < 0.01),
        other => panic!("expected SetGamma ~0.5, got {other:?}"),
    }

    // Locked video slider drag clamps outside bounds and rejects non-slider options
    assert_eq!(
        video_slider_drag_value(res, VideoOption::FramerateLimit, 10_000.0),
        Some(VideoSettingsAction::SetMaxFramerate(260))
    );
    assert_eq!(
        video_slider_drag_value(res, VideoOption::Graphics, 500.0),
        None
    );
}

#[test]
fn controls_capture_key_escape_unbind_and_reset_all_keybinds() {
    let mut state = ControlsScreenState::default();
    assert_eq!(state.selected_keybind(), None);
    // Capture when nothing is armed returns None
    assert_eq!(state.capture_key("R"), None);

    // Arm keybind 0 ("key.attack") and capture winit-style "KeyR"
    state.apply(ControlsAction::StartRebind(0));
    assert_eq!(state.selected_keybind().map(|k| k.id), Some("key.attack"));
    assert_eq!(format_keybind_button_label(&state, 0), "§f> §eButton 1§f <");

    let captured = state.capture_key("KeyR");
    assert_eq!(captured, Some(("key.attack".to_string(), "R".to_string())));
    assert_eq!(state.listening_index, None);
    assert_eq!(state.keybinds[0].key_code, 19);
    assert_eq!(format_keybind_button_label(&state, 0), "R");
    assert!(state.has_modified_keybinds());

    // Arm keybind 1 ("key.drop") and capture "ShiftLeft" -> LSHIFT (42)
    state.apply(ControlsAction::StartRebind(1));
    assert_eq!(
        state.capture_key("ShiftLeft"),
        Some(("key.drop".to_string(), "LSHIFT".to_string()))
    );
    assert_eq!(state.keybinds[1].key_code, 42);

    // Arm keybind 0 and press "Escape" -> unbinds to NONE (0) and exits listening mode
    state.apply(ControlsAction::StartRebind(0));
    assert_eq!(
        state.capture_key("Escape"),
        Some(("key.attack".to_string(), "NONE".to_string()))
    );
    assert_eq!(state.listening_index, None);
    assert_eq!(state.keybinds[0].key_code, 0);
    assert_eq!(format_keybind_button_label(&state, 0), "NONE");

    // Arm keybind 2 and call reset_all_keybinds() -> restores all defaults & exits listening
    state.apply(ControlsAction::StartRebind(2));
    state.reset_all_keybinds();
    assert_eq!(state.listening_index, None);
    assert!(!state.has_modified_keybinds());
    assert_eq!(state.keybinds[0].key_code, -100);
    assert_eq!(state.keybinds[1].key_code, 16);
}
