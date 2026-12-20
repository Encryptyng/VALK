use super::*;
use crate::screens::UV_BUTTON_DISABLED;
use crate::vanilla_hud::calc_gui_scale;

fn assert_valid_authentic_batches(batches: &ScreenDrawBatches) {
    assert!(!batches.is_empty(), "screen batches must not be empty");
    for (idx, (tex, list)) in batches.batches.iter().enumerate() {
        assert!(
            matches!(
                tex,
                ScreenTexture::OptionsBackground
                    | ScreenTexture::GuiWidgets
                    | ScreenTexture::ResourcePacks
                    | ScreenTexture::UnknownPack
                    | ScreenTexture::DynamicUiIcon(_)
                    | ScreenTexture::FontAscii
                    | ScreenTexture::FontUnicode04
                    | ScreenTexture::FontUnicodePage(_)
                    | ScreenTexture::Solid
            ),
            "batch {idx} used disallowed texture {tex:?}"
        );
        assert!(!list.is_empty(), "batch {idx} ({tex:?}) must not be empty");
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
        }
    }
}

fn slot_click_px(
    res: ScaledResolution,
    column: ResourcePackColumn,
    slot_idx: usize,
    rel_x: i32,
    rel_y: i32,
    scroll: i32,
) -> (f32, f32) {
    let (left, top, _, _) = resource_pack_list_bounds(res, column);
    let gui_scale = res.scale_factor as f32;
    let gx = left + 2 + rel_x;
    let gy = top + 4 - scroll + RESOURCE_PACK_HEADER_PADDING
        + (slot_idx as i32) * RESOURCE_PACK_SLOT_HEIGHT
        + rel_y;
    ((gx as f32 + 0.5) * gui_scale, (gy as f32 + 0.5) * gui_scale)
}

#[test]
fn resource_packs_select_deselect_reorder_and_default_pinning() {
    let res = calc_gui_scale(1280, 720, 0); // scale 3 -> 427x240
    let gui_scale = res.scale_factor as f32;

    // Verify exact 1.8.9 list bounds (`sw/2 - 204` and `sw/2 + 4`, top 32, bottom sh - 51)
    let (al, at, aw, ab) = resource_pack_list_bounds(res, ResourcePackColumn::Available);
    let (sl, st, sw, sb) = resource_pack_list_bounds(res, ResourcePackColumn::Selected);
    assert_eq!((al, at, aw, ab), (427 / 2 - 204, 32, 200, 240 - 51));
    assert_eq!((sl, st, sw, sb), (427 / 2 + 4, 32, 200, 240 - 51));

    let pack_a = ResourcePackEntryUi::new("pack_a.zip", "Faithful 32x", "Crisp 32x textures", 1)
        .with_icon_key(Some(0xA11CE));
    let pack_b = ResourcePackEntryUi::new("pack_b.zip", "PvP Short Swords", "Low fire & short swords", 1);
    let mut state = ResourcePacksScreenState::new(vec![pack_a, pack_b], vec![]);

    // Default pack is automatically pinned at the bottom of Selected
    assert_eq!(state.available.len(), 2);
    assert_eq!(state.selected.len(), 1);
    assert!(state.selected[0].is_default);
    assert!(!state.changed);

    // Clicking Default pack's left/up/down arrows must do nothing (pinned & unremovable)
    for (rx, ry) in [(8, 16), (24, 8), (24, 24)] {
        let (px, py) = slot_click_px(res, ResourcePackColumn::Selected, 0, rx, ry, 0);
        assert_eq!(resource_packs_click_at(res, &mut state, px, py), None);
    }
    assert_eq!(state.selected.len(), 1);
    assert!(state.selected[0].is_default);
    assert!(!state.changed);

    // 1. Exact vanilla ResourcePackListEntry.mousePressed: clicking body outside 0..=32 icon does nothing;
    // clicking the 0..=32 icon moves Pack A to top of Selected: [pack_a, default].
    let (px_body, py_body) = slot_click_px(res, ResourcePackColumn::Available, 0, 100, 16, 0);
    assert_eq!(
        resource_packs_click_at(res, &mut state, px_body, py_body),
        None
    );
    let (px, py) = slot_click_px(res, ResourcePackColumn::Available, 0, 16, 16, 0);
    assert_eq!(
        resource_packs_click_at(res, &mut state, px, py),
        Some(ResourcePacksAction::Changed)
    );
    assert!(state.changed);
    assert_eq!(state.available.len(), 1);
    assert_eq!(state.selected.len(), 2);
    assert_eq!(state.selected[0].id, "pack_a.zip");
    assert!(state.selected[1].is_default);

    // 2. Click Pack B in Available -> moves to top of Selected: [pack_b, pack_a, default]
    let (px, py) = slot_click_px(res, ResourcePackColumn::Available, 0, 12, 16, 0);
    assert_eq!(
        resource_packs_click_at(res, &mut state, px, py),
        Some(ResourcePacksAction::Changed)
    );
    assert_eq!(state.available.len(), 0);
    assert_eq!(
        state.selected.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        vec!["pack_b.zip", "pack_a.zip", "default"]
    );

    // Cannot move pack_a (index 1) down past Default (index 2)
    assert!(!state.can_move_down(1));
    let (px, py) = slot_click_px(res, ResourcePackColumn::Selected, 1, 24, 24, 0);
    assert_eq!(resource_packs_click_at(res, &mut state, px, py), None);
    assert!(state.selected[2].is_default);

    // 3. Click down arrow on pack_b (index 0) -> swaps to [pack_a, pack_b, default]
    assert!(state.can_move_down(0));
    let (px, py) = slot_click_px(res, ResourcePackColumn::Selected, 0, 24, 24, 0);
    assert_eq!(
        resource_packs_click_at(res, &mut state, px, py),
        Some(ResourcePacksAction::Changed)
    );
    assert_eq!(
        state.selected.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        vec!["pack_a.zip", "pack_b.zip", "default"]
    );

    // 4. Click up arrow on pack_b (index 1) -> swaps back to [pack_b, pack_a, default]
    assert!(state.can_move_up(1));
    let (px, py) = slot_click_px(res, ResourcePackColumn::Selected, 1, 24, 8, 0);
    assert_eq!(
        resource_packs_click_at(res, &mut state, px, py),
        Some(ResourcePacksAction::Changed)
    );
    assert_eq!(
        state.selected.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        vec!["pack_b.zip", "pack_a.zip", "default"]
    );
    assert_eq!(state.selected_pack_ids(), vec!["pack_b.zip", "pack_a.zip"]);
    assert_eq!(
        state.selected_pack_ids_load_order(),
        vec!["pack_a.zip", "pack_b.zip"]
    );

    // 5. Click left arrow (rel_x < 16) on pack_b -> removes back to Available
    let (px, py) = slot_click_px(res, ResourcePackColumn::Selected, 0, 8, 16, 0);
    assert_eq!(
        resource_packs_click_at(res, &mut state, px, py),
        Some(ResourcePacksAction::Changed)
    );
    assert_eq!(state.available.len(), 1);
    assert_eq!(state.available[0].id, "pack_b.zip");
    assert_eq!(state.selected_pack_ids(), vec!["pack_a.zip"]);

    // 6. Click "Open resource pack folder" & "Done" buttons
    let (ox, oy, ow, oh) = resource_packs_button_rect(res, ResourcePacksButton::OpenFolder);
    assert_eq!(
        resource_packs_click_at(
            res,
            &mut state,
            ((ox + ow / 2) as f32) * gui_scale,
            ((oy + oh / 2) as f32) * gui_scale
        ),
        Some(ResourcePacksAction::OpenFolder)
    );

    let (dx, dy, dw, dh) = resource_packs_button_rect(res, ResourcePacksButton::Done);
    assert_eq!(
        resource_packs_click_at(
            res,
            &mut state,
            ((dx + dw / 2) as f32) * gui_scale,
            ((dy + dh / 2) as f32) * gui_scale
        ),
        Some(ResourcePacksAction::Done(vec!["pack_a.zip".to_string()]))
    );

    // Verify draw batches are valid and strictly use authentic ScreenTexture variants
    let (hover_x, hover_y) = slot_click_px(res, ResourcePackColumn::Selected, 0, 24, 8, 0);
    let batches = build_resource_packs_screen(res, &state, hover_x, hover_y);
    assert_valid_authentic_batches(&batches);
    assert!(
        batches
            .batches
            .iter()
            .any(|(t, _)| *t == ScreenTexture::DynamicUiIcon(0xA11CE)),
        "pack with icon_key must render using ScreenTexture::DynamicUiIcon(key)"
    );
    assert!(
        batches
            .batches
            .iter()
            .any(|(t, _)| *t == ScreenTexture::UnknownPack),
        "pack without icon_key must fall back to ScreenTexture::UnknownPack"
    );
}

#[test]
fn resource_packs_incompatibility_warnings_and_red_backdrop() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let old_pack = ResourcePackEntryUi::new("beta.zip", "Old Beta Pack", "Ancient", 0);
    let compat_pack = ResourcePackEntryUi::new("v189.zip", "Vanilla+", "For 1.8.9", 1);
    let new_pack = ResourcePackEntryUi::new("v120.zip", "Modern Pack", "For 1.20+", 15);

    assert!(!old_pack.is_compatible());
    assert_eq!(
        old_pack.incompatibility_banner(),
        Some("Incompatible (Made for an older version of Minecraft)")
    );
    assert!(old_pack.incompatibility_confirm_dialog().is_some());

    assert!(compat_pack.is_compatible());
    assert_eq!(compat_pack.incompatibility_warning(), None);
    assert_eq!(compat_pack.incompatibility_confirm_dialog(), None);

    assert!(!new_pack.is_compatible());
    assert_eq!(
        new_pack.incompatibility_banner(),
        Some("Incompatible (Made for a newer version of Minecraft)")
    );
    let confirm = new_pack.incompatibility_confirm_dialog().unwrap();
    assert!(confirm.message_line2.contains("newer version"));

    let state = ResourcePacksScreenState::new(vec![old_pack, new_pack], vec![compat_pack]);
    let batches = build_resource_packs_screen(res, &state, 0.0, 0.0);
    assert_valid_authentic_batches(&batches);

    // Must emit the exact vanilla 0xFF770000 crimson backdrop for incompatible packs
    let has_red_bg = batches.batches.iter().any(|(tex, list)| {
        *tex == ScreenTexture::Solid
            && list
                .vertices
                .iter()
                .any(|v| v.color == INCOMPATIBLE_PACK_BG_COLOR)
    });
    assert!(has_red_bg, "incompatible packs must render 0xFF770000 red backdrop");

    // Must emit red warning text glyphs (`#FF5555`)
    let has_red_warning_text = batches.batches.iter().any(|(tex, list)| {
        *tex == ScreenTexture::FontAscii
            && list.vertices.iter().any(|v| v.color == WARNING_RED_COLOR)
    });
    assert!(has_red_warning_text, "incompatible packs must render red warning text");
}

#[test]
fn resource_packs_scrolling_clamps_independently_per_column() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let many_packs: Vec<_> = (0..12)
        .map(|i| ResourcePackEntryUi::new(format!("p{i}.zip"), format!("Pack {i}"), "Desc", 1))
        .collect();
    let mut state = ResourcePacksScreenState::new(many_packs, vec![]);

    assert!(state.max_scroll(res, ResourcePackColumn::Available) > 0.0);
    assert_eq!(state.max_scroll(res, ResourcePackColumn::Selected), 0.0);
    assert!(state.scrollbar_thumb_rect(res, ResourcePackColumn::Available).is_some());
    assert!(state.scrollbar_thumb_rect(res, ResourcePackColumn::Selected).is_none());

    // Scroll down over Available column
    let (al, at, aw, ab) = resource_pack_list_bounds(res, ResourcePackColumn::Available);
    state.handle_mouse_wheel(
        res,
        ((al + aw / 2) as f32) * gui_scale,
        ((at + (ab - at) / 2) as f32) * gui_scale,
        -2.0,
    );
    assert_eq!(state.available_scroll, 36.0);
    assert_eq!(state.selected_scroll, 0.0);

    // Scrolling past top clamps to 0.0
    state.handle_mouse_wheel(
        res,
        ((al + aw / 2) as f32) * gui_scale,
        ((at + (ab - at) / 2) as f32) * gui_scale,
        100.0,
    );
    assert_eq!(state.available_scroll, 0.0);
}

#[test]
fn language_screen_catalog_selection_scrolling_and_unicode_toggle() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3 -> 427x240
    let gui_scale = res.scale_factor as f32;

    // Representative vanilla 1.8.9 languages must all be present and sorted by code
    for required in [
        "en_US", "ru_RU", "de_DE", "fr_FR", "es_ES", "ja_JP", "zh_CN", "ko_KR", "pt_BR",
        "uk_UA", "pl_PL",
    ] {
        assert!(
            find_vanilla_language(required).is_some(),
            "missing required vanilla 1.8.9 language {required}"
        );
    }
    assert!(find_vanilla_language("ar_SA").unwrap().bidirectional);
    assert!(!find_vanilla_language("en_US").unwrap().bidirectional);
    assert_eq!(
        find_vanilla_language("en_US").unwrap().display_label(),
        "English (US)"
    );
    assert!(
        VANILLA_189_LANGUAGES
            .windows(2)
            .all(|w| w[0].code < w[1].code),
        "VANILLA_189_LANGUAGES must be sorted by language code"
    );

    let mut state = LanguageScreenState::default();
    assert_eq!(state.selected_code, "en_US");
    assert!(!state.force_unicode_font);
    assert_eq!(state.force_unicode_label(), "Force Unicode Font: OFF");
    assert!(state.max_scroll(res) > 0.0);
    assert!(state.scrollbar_thumb_rect(res).is_some());

    // Click first visible row (index 0 = "ar_SA")
    let (list_left, top, list_w, _) = language_list_bounds(res);
    let row0_x = ((list_left + list_w / 2) as f32) * gui_scale;
    let row0_y = ((top + 4 + 9) as f32) * gui_scale;
    assert_eq!(
        language_click_at(res, &mut state, row0_x, row0_y),
        Some(LanguageAction::SelectLanguage("ar_SA".to_string()))
    );
    assert_eq!(state.selected_code, "ar_SA");

    // Scroll down by 4 wheel notches (4 * 9 = 36px = 2 rows) and click top visible row -> index 2 ("da_DK")
    state.handle_mouse_wheel(res, -4.0);
    assert_eq!(state.scroll_amount, 36.0);
    assert_eq!(
        language_click_at(res, &mut state, row0_x, row0_y),
        Some(LanguageAction::SelectLanguage(
            VANILLA_189_LANGUAGES[2].code.to_string()
        ))
    );

    // Click "Force Unicode Font" button twice
    let (fx, fy, fw, fh) = language_button_rect(res, LanguageButton::ForceUnicodeFont);
    assert_eq!(
        language_click_at(
            res,
            &mut state,
            ((fx + fw / 2) as f32) * gui_scale,
            ((fy + fh / 2) as f32) * gui_scale
        ),
        Some(LanguageAction::ToggleForceUnicode(true))
    );
    assert_eq!(state.force_unicode_label(), "Force Unicode Font: ON");

    // Click "Done" button
    let (dx, dy, dw, dh) = language_button_rect(res, LanguageButton::Done);
    assert_eq!(
        language_click_at(
            res,
            &mut state,
            ((dx + dw / 2) as f32) * gui_scale,
            ((dy + dh / 2) as f32) * gui_scale
        ),
        Some(LanguageAction::Done)
    );

    // Build draw batches and verify authentic textures & non-empty geometry
    let batches = build_language_screen(res, &state, row0_x, row0_y);
    assert_valid_authentic_batches(&batches);
}

#[test]
fn yes_no_dialog_delay_tick_lockout_and_hit_testing() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3 -> 427x240
    let gui_scale = res.scale_factor as f32;

    // Verify exact vanilla GuiYesNo button positions (`sw/2 - 155` & `sw/2 + 5`, `sh/6 + 96`)
    let (yx, yy, yw, yh) = yes_no_button_rect(res, YesNoAction::Yes);
    let (nx, ny, nw, nh) = yes_no_button_rect(res, YesNoAction::No);
    assert_eq!((yx, yy, yw, yh), (427 / 2 - 155, 240 / 6 + 96, 150, 20));
    assert_eq!((nx, ny, nw, nh), (427 / 2 + 5, 240 / 6 + 96, 150, 20));

    let yes_px = (((yx + yw / 2) as f32) * gui_scale, ((yy + yh / 2) as f32) * gui_scale);
    let no_px = (((nx + nw / 2) as f32) * gui_scale, ((ny + nh / 2) as f32) * gui_scale);

    let mut dialog = YesNoDialogState::delete_world("Survival 1.8.9").with_delay(2);
    assert!(!dialog.buttons_enabled());
    assert_eq!(dialog.confirm_text, "Delete");
    assert_eq!(dialog.cancel_text, "Cancel");

    // While delayed, clicking either button must return None and render disabled UV
    assert_eq!(yes_no_click_at(res, &dialog, yes_px.0, yes_px.1), None);
    assert_eq!(yes_no_click_at(res, &dialog, no_px.0, no_px.1), None);
    let disabled_batches = build_yes_no_screen(res, &dialog, yes_px.0, yes_px.1);
    assert_valid_authentic_batches(&disabled_batches);
    let has_disabled_uv = disabled_batches.batches.iter().any(|(tex, list)| {
        *tex == ScreenTexture::GuiWidgets
            && list.vertices.iter().any(|v| v.uv[1] == UV_BUTTON_DISABLED[1])
    });
    assert!(has_disabled_uv, "delayed GuiYesNo must render disabled button UVs");

    // Tick 1 -> still 1 tick remaining (disabled)
    dialog.tick();
    assert_eq!(dialog.disable_ticks_remaining, 1);
    assert_eq!(yes_no_click_at(res, &dialog, yes_px.0, yes_px.1), None);

    // Tick 2 -> 0 ticks remaining (enabled!)
    dialog.tick();
    assert!(dialog.buttons_enabled());
    assert_eq!(
        yes_no_click_at(res, &dialog, yes_px.0, yes_px.1),
        Some(YesNoAction::Yes)
    );
    assert_eq!(
        yes_no_click_at(res, &dialog, no_px.0, no_px.1),
        Some(YesNoAction::No)
    );
    assert_eq!(yes_no_click_at(res, &dialog, 0.0, 0.0), None);

    // Verify extra ticks saturate cleanly at 0
    dialog.tick();
    assert_eq!(dialog.disable_ticks_remaining, 0);

    // Test in-world prompt (server resource pack & chat URL) renders Solid backdrop gradient
    let srv_prompt = YesNoDialogState::server_resource_pack();
    assert!(srv_prompt.in_world);
    let srv_batches = build_yes_no_screen(res, &srv_prompt, yes_px.0, yes_px.1);
    assert_valid_authentic_batches(&srv_batches);
    assert!(
        srv_batches.batches.iter().any(|(t, _)| *t == ScreenTexture::Solid),
        "in-world GuiYesNo should draw translucent Solid gradient backdrop"
    );

    let url_prompt = YesNoDialogState::open_chat_url("https://minecraft.net/en-us/");
    let url_batches = build_yes_no_screen(res, &url_prompt, 0.0, 0.0);
    assert_valid_authentic_batches(&url_batches);
}

#[test]
fn scrollbar_dragging_wrapping_and_hostile_inputs_are_safe() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;

    // 1. Language scrollbar drag & release
    let mut lang = LanguageScreenState::default();
    let (sb_x, thumb_y, _, _) = lang.scrollbar_thumb_rect(res).unwrap();
    assert_eq!(
        language_click_at(res, &mut lang, ((sb_x + 2) as f32) * gui_scale, ((thumb_y + 4) as f32) * gui_scale),
        None
    );
    assert!(lang.is_dragging_scrollbar);
    lang.handle_mouse_drag(res, 600.0);
    assert!(lang.scroll_amount > 0.0);
    assert!(lang.scroll_amount <= lang.max_scroll(res));
    lang.handle_mouse_release();
    assert!(!lang.is_dragging_scrollbar);

    // 2. Resource packs scrollbar drag & release + long title trimming
    let mut packs: Vec<_> = (0..10)
        .map(|i| {
            ResourcePackEntryUi::new(
                format!("pack_{i}"),
                format!("Super Ultra Mega Hyper Long Resource Pack Title Number {i}"),
                "§eA very long description that definitely wraps cleanly across multiple lines in the 157px column",
                1,
            )
        })
        .collect();
    let mut rp = ResourcePacksScreenState::new(packs.drain(..).collect(), vec![]);
    let (rsb_x, rthumb_y, _, _) = rp
        .scrollbar_thumb_rect(res, ResourcePackColumn::Available)
        .unwrap();
    assert_eq!(
        resource_packs_click_at(
            res,
            &mut rp,
            ((rsb_x + 2) as f32) * gui_scale,
            ((rthumb_y + 2) as f32) * gui_scale
        ),
        None
    );
    assert!(rp.dragging_available_scrollbar);
    rp.handle_mouse_drag(res, 500.0);
    assert!(rp.available_scroll > 0.0);
    rp.handle_mouse_release();
    assert!(!rp.dragging_available_scrollbar);

    let trimmed = trim_text_with_ellipsis(
        "Super Ultra Mega Hyper Long Resource Pack Title Number 0",
        RESOURCE_PACK_TEXT_MAX_WIDTH,
    );
    assert!(trimmed.ends_with("..."));
    assert!(measure_unicode_text(1.0, &trimmed) <= RESOURCE_PACK_TEXT_MAX_WIDTH as f32);

    // 3. Wrapped GuiYesNo line2 propagates Minecraft color codes across lines
    let wrapped = yes_no_wrapped_line2(
        res,
        "§cThis is a deliberately long confirmation message that should wrap cleanly onto more than one centered line on 1280x720 at GUI scale 3.",
    );
    assert!(wrapped.len() >= 2);
    assert!(wrapped[1].starts_with("§c"));

    // 4. Hostile NaN/Inf/zero-resolution inputs never panic or emit NaNs
    rp.available_scroll = f32::NAN;
    rp.selected_scroll = f32::INFINITY;
    lang.scroll_amount = f32::NEG_INFINITY;
    assert_valid_authentic_batches(&build_resource_packs_screen(res, &rp, f32::NAN, f32::INFINITY));
    assert_valid_authentic_batches(&build_language_screen(res, &lang, f32::NAN, 0.0));
    assert_valid_authentic_batches(&build_yes_no_screen(
        res,
        &YesNoDialogState::default(),
        f32::INFINITY,
        f32::NAN,
    ));

    let zero_res = ScaledResolution {
        display_width: 0,
        display_height: 0,
        scaled_width: 0,
        scaled_height: 0,
        scaled_width_d: 0.0,
        scaled_height_d: 0.0,
        scale_factor: 0,
    };
    assert!(build_resource_packs_screen(zero_res, &rp, 0.0, 0.0).is_empty());
    assert!(build_language_screen(zero_res, &lang, 0.0, 0.0).is_empty());
    assert!(build_yes_no_screen(zero_res, &YesNoDialogState::default(), 0.0, 0.0).is_empty());
}

#[test]
fn resource_pack_screen_renders_cyrillic_and_unicode_titles_via_push_screen_text() {
    let res = calc_gui_scale(1280, 720, 0);
    let cyrillic_pack = ResourcePackEntryUi::new(
        "ru_pack.zip",
        "§bРусский Пак 16x",
        "§7Красивые текстуры и 日本語 шрифт",
        1,
    );
    let state = ResourcePacksScreenState::new(vec![cyrillic_pack], vec![]);
    let batches = build_resource_packs_screen(res, &state, 0.0, 0.0);
    assert_valid_authentic_batches(&batches);

    // Cyrillic pack title/description MUST route to `FontUnicode04`, never `'?'` in `FontAscii`.
    assert!(
        batches
            .batches
            .iter()
            .any(|(t, l)| *t == ScreenTexture::FontUnicode04 && !l.is_empty()),
        "Cyrillic resource pack title/description must emit FontUnicode04 quads"
    );
    // Japanese '日'/'本'/'語' MUST route to their real Unicode BMP pages (`0x65`, `0x67`, `0x8A`).
    assert!(
        batches
            .batches
            .iter()
            .any(|(t, l)| *t == ScreenTexture::FontUnicodePage(0x65) && !l.is_empty()),
        "CJK resource pack description must emit FontUnicodePage(0x65) quads"
    );
}

#[test]
fn language_screen_supports_dynamic_91_languages_and_unicode_pages() {
    let res = calc_gui_scale(1280, 720, 0);

    // Fallback catalog must contain all core i18n.rs languages including bg_BG, sk_SK, th_TH, no_NO.
    for code in ["ar_SA", "bg_BG", "en_US", "he_IL", "ja_JP", "ko_KR", "no_NO", "ru_RU", "sk_SK", "th_TH", "uk_UA"] {
        assert!(
            find_vanilla_language(code).is_some(),
            "VANILLA_189_LANGUAGES missing aligned fallback language {code}"
        );
    }

    // Simulate loading all 91 vanilla 1.8.9 languages dynamically from `pack.mcmeta` as owned Strings.
    let mut dynamic_91: Vec<LanguageEntry> = (0..91)
        .map(|i| match i {
            0 => LanguageEntry::new(String::from("ar_SA"), String::from("العربية"), String::from("العالم العربي"), true),
            1 => LanguageEntry::new(String::from("ru_RU"), String::from("Русский"), String::from("Россия"), false),
            2 => LanguageEntry::new(String::from("ja_JP"), String::from("日本語"), String::from("日本"), false),
            _ => LanguageEntry::new(
                format!("lang_{i:02}"),
                format!("Language {i}"),
                format!("Region {i}"),
                false,
            ),
        })
        .collect();
    let mut state = LanguageScreenState::from_languages(&dynamic_91, "RU_ru", false);
    assert_eq!(state.languages.len(), 91);
    assert_eq!(state.selected_index(), Some(1));
    assert_eq!(state.selected_language().unwrap().display_label(), "Русский (Россия)");

    // Rendering the top rows emits Arabic page 0x06, Cyrillic FontUnicode04, and Japanese page 0x65!
    let batches = build_language_screen(res, &state, 0.0, 0.0);
    assert_valid_authentic_batches(&batches);
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::FontUnicodePage(0x06)));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::FontUnicode04));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::FontUnicodePage(0x65)));

    // `set_languages` dynamically swaps the list while resetting scroll cleanly.
    dynamic_91.truncate(10);
    state.scroll_amount = 90.0;
    state.set_languages(&dynamic_91);
    assert_eq!(state.languages.len(), 10);
    assert_eq!(state.scroll_amount, 0.0);
}
