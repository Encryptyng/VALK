use valkyria_ui::overlay_state::{ModCategory, ModId, OverlayMode, OverlayPage, OverlayRuntime, OverlayTelemetry};
use valkyria_ui::overlay_ui::{LibraryAction, LibraryFilter};
use valkyria_ui::overlay_ui::{HitAction, OverlayInput, OverlayUiState, build_overlay_full_batches, handle_overlay_input};
use valkyria_ui::vanilla_hud::ScaledResolution;

fn draw(rt: &mut OverlayRuntime, ui: &mut OverlayUiState, res: ScaledResolution) {
    let tel = OverlayTelemetry {
        elapsed_secs: 1.0,
        ..Default::default()
    };
    let frame = build_overlay_full_batches(rt, ui, &tel, res, 0.0, 0.0, None);
    assert!(!frame.batches.is_empty());
    assert!(
        frame
            .batches
            .iter()
            .all(|(_, d)| d.vertices.iter().all(|v| v.pos.iter().all(|p| p.is_finite())))
    );
}

fn click(rt: &mut OverlayRuntime, ui: &OverlayUiState, pick: impl Fn(&HitAction) -> bool) {
    let hit = ui.hits.iter().rev().find(|h| pick(&h.action)).expect("visible control");
    let input = OverlayInput {
        mouse_x: hit.x + 0.5 * hit.w,
        mouse_y: hit.y + 0.5 * hit.h,
        left_pressed: true,
        now_secs: 1.0,
        ..Default::default()
    };
    handle_overlay_input(rt, ui, &input, "");
}

#[test]
fn right_shift_grid_click_targets_survive_scaling() {
    for (w, h) in [
        (960, 540),
        (1280, 720),
        (1920, 1080),
        (2560, 1385),
        (3440, 1440),
        (3456, 2234),
    ] {
        let res = ScaledResolution::new(w, h, 0, false);
        let mut rt = OverlayRuntime::default();
        rt.open_menu();
        let mut ui = OverlayUiState::default();
        draw(&mut rt, &mut ui, res);
        assert!(ui.max_scroll_y > 0.0);
        let toggles: Vec<_> = ui
            .hits
            .iter()
            .filter(|r| matches!(r.action, HitAction::ToggleMod(_)))
            .collect();
        assert_eq!(toggles.len(), 12);
        assert!(
            toggles
                .iter()
                .all(|r| r.x >= 0. && r.y >= 0. && r.x + r.w <= w as f32 && r.y + r.h <= h as f32)
        );
        // The catalog has three columns and four complete rows.
        for row in toggles.chunks_exact(3) {
            assert!(row.iter().all(|hit| hit.y == row[0].y));
            assert!(row.windows(2).all(|pair| pair[0].x + pair[0].w <= pair[1].x));
        }
        assert!(toggles[0].y + toggles[0].h < toggles[3].y);
        for id in ModId::ALL {
            if !ui.hits.iter().any(|r| matches!(r.action, HitAction::ToggleMod(m) if m == id)) {
                let [x, y, ..] = ui.scroll_area.unwrap();
                let input = OverlayInput { mouse_x: x + 1., mouse_y: y + 1., scroll_delta: -3, ..Default::default() };
                handle_overlay_input(&mut rt, &ui, &input, "");
                draw(&mut rt, &mut ui, res);
            }
            let before = rt.store.profile().get(id).enabled;
            click(&mut rt, &ui, |a| matches!(a, HitAction::ToggleMod(m) if *m==id));
            assert_ne!(before, rt.store.profile().get(id).enabled);
            click(&mut rt, &ui, |a| matches!(a, HitAction::OpenModSettings(m) if *m==id));
            assert_eq!(rt.active_mod_settings, Some(id));
            draw(&mut rt, &mut ui, res);
            click(&mut rt, &ui, |a| matches!(a, HitAction::BackToMods));
            assert_eq!(rt.active_mod_settings, None);
            draw(&mut rt, &mut ui, res);
        }
    }
}

#[test]
fn right_shift_tabs_and_side_navigation() {
    let res = ScaledResolution::new(1920, 1080, 0, false);
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    rt.open_menu();
    draw(&mut rt, &mut ui, res);
    for category in ModCategory::ALL {
        click(
            &mut rt,
            &ui,
            |a| matches!(a, HitAction::SelectCategory(cat) if *cat==category),
        );
        draw(&mut rt, &mut ui, res);
        assert_eq!(rt.category, category);
        let expected = ModId::ALL.iter().filter(|&&id| category.matches(id, &rt, "")).count().min(12);
        assert_eq!(
            ui.hits.iter().filter(|r| matches!(r.action, HitAction::ToggleMod(_))).count(),
            expected
        );
    }
    for page in [
        OverlayPage::Preferences,
        OverlayPage::Profiles,
        OverlayPage::Keybinds,
        OverlayPage::Mods,
    ] {
        click(&mut rt, &ui, |a| matches!(a,HitAction::NavPage(p) if *p==page));
        draw(&mut rt, &mut ui, res);
        assert_eq!(rt.page, page);
    }
    click(&mut rt, &ui, |a| matches!(a, HitAction::EnterEditor));
    assert_eq!(rt.mode, OverlayMode::HudEditor);
}

#[test]
fn compact_modal_frame_consumes_padding_and_closes_outside() {
    for (w, h) in [
        (960, 540),
        (1280, 720),
        (1920, 1080),
        (2560, 1385),
        (3440, 1440),
        (3456, 2234),
    ] {
        for age in [0.03, 0.12, 1.0] {
            let mut rt = OverlayRuntime::default();
            rt.open_menu();
            rt.opened_at = Some(1.0 - age);
            let mut ui = OverlayUiState::default();
            draw(&mut rt, &mut ui, ScaledResolution::new(w, h, 0, false));
            let frame = ui.hits.iter().find(|r| matches!(r.action, HitAction::ModalConsume)).unwrap();
            assert!((frame.x + frame.w * 0.5 - w as f32 * 0.5).abs() < 1.5);
            assert!((frame.y + frame.h * 0.5 - h as f32 * 0.5).abs() < 1.5);
            // The wide rail permits up to 94% of the viewport, with rounded insets.
            assert!(frame.w <= w as f32 * 0.94 + 1. && frame.h < h as f32 * 0.92);
            let input = OverlayInput {
                mouse_x: frame.x + 2.0,
                mouse_y: frame.y + 2.0,
                left_pressed: true,
                ..Default::default()
            };
            handle_overlay_input(&mut rt, &ui, &input, "");
            assert_eq!(rt.mode, OverlayMode::Menu);
            let outside = OverlayInput {
                mouse_x: 1.,
                mouse_y: 1.,
                ..input
            };
            handle_overlay_input(&mut rt, &ui, &outside, "");
            assert_eq!(rt.mode, OverlayMode::Closed);
        }
    }
}

#[test]
fn preferences_auto_and_manual_scale_are_persistent_and_fit_after_resize() {
    use valkyria_ui::overlay_state::{INTERFACE_SCALES, OverlayPrefs};
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    let legacy: OverlayPrefs = serde_json::from_str(r#"{"snapping":false}"#).unwrap();
    assert_eq!(legacy.interface_scale, 100);
    assert!(!legacy.snapping);
    rt.open_menu();
    rt.page = OverlayPage::Preferences;
    let qhd = ScaledResolution::new(2560, 1385, 0, false);
    draw(&mut rt, &mut ui, qhd);
    let modal_width = |ui: &OverlayUiState| {
        ui.hits
            .iter()
            .find(|r| matches!(r.action, HitAction::ModalConsume))
            .unwrap()
            .w
    };
    assert!((modal_width(&ui) - 1884.).abs() < 2.);
    let mut prev = 0.;
    let mut previous_height = 0.;
    for percent in INTERFACE_SCALES {
        click(&mut rt, &ui, |a| matches!(a,HitAction::SetInterfaceScale(p) if *p==percent));
        assert_eq!(rt.store.prefs.interface_scale, percent);
        let saved = serde_json::to_string(&rt.store.prefs).unwrap();
        assert_eq!(serde_json::from_str::<OverlayPrefs>(&saved).unwrap(), rt.store.prefs);
        draw(&mut rt, &mut ui, qhd);
        // At QHD the last two steps grow vertically with width capped at 94%.
        let frame = ui.hits.iter().find(|r| matches!(r.action, HitAction::ModalConsume)).unwrap();
        if percent >= 130 {
            assert!((frame.w - 2560. * 0.94).abs() <= 1.);
        } else {
            assert!(frame.w > prev);
        }
        assert!(frame.h > previous_height);
        previous_height = frame.h;
        prev = modal_width(&ui);
        for (w, h) in [(960, 540), (1280, 720), (3440, 1440), (3840, 2160), (2560, 1385)] {
            draw(&mut rt, &mut ui, ScaledResolution::new(w, h, 0, false));
            for r in &ui.hits {
                assert!(
                    r.x >= 0. && r.y >= 0. && r.x + r.w <= w as f32 + 0.5 && r.y + r.h <= h as f32 + 0.5,
                    "{:?}",
                    r
                );
            }
        }
    }
}

#[test]
fn editor_controls_scale_independently_of_widgets() {
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    let res = ScaledResolution::new(2560, 1385, 0, false);
    rt.enter_editor();
    rt.editing_selected = Some(ModId::Keystrokes);
    draw(&mut rt, &mut ui, res);
    let before = rt.hud_rects.clone();
    let scroll = OverlayInput {
        display_width: 2560,
        display_height: 1385,
        ctrl_down: true,
        scroll_delta: 1,
        now_secs: 2.,
        ..Default::default()
    };
    handle_overlay_input(&mut rt, &ui, &scroll, "");
    assert_eq!(rt.store.prefs.interface_scale, 115);
    draw(&mut rt, &mut ui, res);
    assert_eq!(before, rt.hud_rects);
    let scale = rt.store.profile().get(ModId::Keystrokes).scale;
    handle_overlay_input(
        &mut rt,
        &ui,
        &OverlayInput {
            ctrl_down: false,
            ..scroll
        },
        "",
    );
    assert!(rt.store.profile().get(ModId::Keystrokes).scale > scale);
    assert_eq!(rt.store.prefs.interface_scale, 115);
    let snap = rt.store.prefs.snapping;
    click(&mut rt, &ui, |a| matches!(a, HitAction::EditorToggleSnap));
    assert_ne!(snap, rt.store.prefs.snapping);
    click(&mut rt, &ui, |a| matches!(a, HitAction::EditorToolLock(ModId::Keystrokes)));
    assert!(rt.store.profile().get(ModId::Keystrokes).locked);
    click(&mut rt, &ui, |a| {
        matches!(a, HitAction::EditorToolSettings(ModId::Keystrokes))
    });
    assert_eq!(rt.mode, OverlayMode::Menu);
    assert_eq!(rt.active_mod_settings, Some(ModId::Keystrokes));
}

#[test]
fn resizing_open_menu_tracks_both_axes_and_keeps_toolbar_clickable() {
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    rt.open_menu();
    let mut previous_width = 0.;
    for (i, (w, h)) in [(1920, 1080), (1960, 1080), (1960, 1120), (2000, 1120)]
        .into_iter()
        .enumerate()
    {
        let tel = OverlayTelemetry {
            elapsed_secs: 1. + i as f64 * 0.12,
            ..Default::default()
        };
        build_overlay_full_batches(&mut rt, &mut ui, &tel, ScaledResolution::new(w, h, 0, false), 0., 0., None);
        let frame = ui.hits.iter().find(|r| matches!(r.action, HitAction::ModalConsume)).unwrap();
        assert!(frame.w > previous_width);
        previous_width = frame.w;

        let search = ui.hits.iter().find(|r| matches!(r.action, HitAction::FocusSearch)).unwrap();
        let close = ui.hits.iter().find(|r| matches!(r.action, HitAction::CloseMenu)).unwrap();
        let gear = ui
            .hits
            .iter()
            .find(|r| matches!(r.action, HitAction::NavPage(OverlayPage::Preferences)))
            .unwrap();
        assert!((search.y + search.h * 0.5 - close.y - close.h * 0.5).abs() < 0.01);
        assert!(search.y - frame.y < search.h * 0.5);
        assert!(gear.x + gear.w < search.x && search.x + search.w < close.x && close.x + close.w < frame.x + frame.w);
        assert!(
            ui.hits
                .iter()
                .filter(|r| matches!(r.action, HitAction::SelectCategory(_)))
                .all(|r| r.x == gear.x && r.w == gear.w && r.y + r.h < gear.y)
        );
        if i == 0 {
            click(&mut rt, &ui, |a| matches!(a, HitAction::FocusSearch));
        }
        assert!(rt.search_focused);
    }
    click(&mut rt, &ui, |a| matches!(a, HitAction::NavPage(OverlayPage::Preferences)));
    assert_eq!(rt.page, OverlayPage::Preferences);
    draw(&mut rt, &mut ui, ScaledResolution::new(1366, 768, 0, false));
    click(&mut rt, &ui, |a| matches!(a, HitAction::CloseMenu));
    assert_eq!(rt.mode, OverlayMode::Closed);
}

use valkyria_ui::overlay_ui::{ColorField, ColorTarget, PickerControl};

fn editor() -> (OverlayRuntime, OverlayUiState, ScaledResolution) {
    let (mut rt, mut ui) = (OverlayRuntime::default(), OverlayUiState::default());
    let res = ScaledResolution::new(1920, 1080, 0, false);
    rt.enter_editor();
    rt.editing_selected = Some(ModId::Keystrokes);
    let cfg = rt.store.profile_mut().get_mut(ModId::Keystrokes);
    cfg.enabled = true;
    cfg.x = 0.25;
    cfg.y = 0.32;
    draw(&mut rt, &mut ui, res);
    (rt, ui, res)
}

fn drag_input(rt: &mut OverlayRuntime, ui: &OverlayUiState, dx: i8, dy: i8) -> OverlayInput<'static> {
    let hit = ui
        .hits
        .iter()
        .find(|r| matches!(r.action,HitAction::ResizeHud(ModId::Keystrokes,x,y) if (x,y)==(dx,dy)))
        .unwrap();
    let mut inp = OverlayInput {
        display_width: 1920,
        display_height: 1080,
        mouse_x: hit.x + hit.w * 0.5,
        mouse_y: hit.y + hit.h * 0.5,
        left_pressed: true,
        left_down: true,
        ..Default::default()
    };
    handle_overlay_input(rt, ui, &inp, "");
    assert!(rt.resizing_hud.is_some());
    inp.left_pressed = false;
    inp
}

#[test]
fn resize_handles_keep_opposite_edges_fixed_and_persist() {
    for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (-1, 1), (1, -1), (1, 1)] {
        let (mut rt, mut ui, res) = editor();
        let rect = |rt: &OverlayRuntime| *rt.hud_rects.iter().find(|r| r.0 == ModId::Keystrokes).unwrap();
        let (_, x, y, w, h) = rect(&rt);
        let mut inp = drag_input(&mut rt, &ui, dx, dy);
        inp.mouse_x += dx as f32 * w * 0.5;
        inp.mouse_y += dy as f32 * h * 0.5;
        handle_overlay_input(&mut rt, &ui, &inp, "");
        draw(&mut rt, &mut ui, res);
        let (_, nx, ny, nw, nh) = rect(&rt);
        assert!((nw - w * if dx == 0 { 1. } else { 1.5 }).abs() < 1.);
        assert!((nh - h * if dy == 0 { 1. } else { 1.5 }).abs() < 1.);
        assert!((nx - x + if dx < 0 { nw - w } else { 0. }).abs() < 1.);
        assert!((ny - y + if dy < 0 { nh - h } else { 0. }).abs() < 1.);
        inp.left_down = false;
        inp.left_released = true;
        handle_overlay_input(&mut rt, &ui, &inp, "");
        assert!(rt.resizing_hud.is_none());
        let profile = rt.store.profile();
        let json = serde_json::to_string(profile).unwrap();
        assert_eq!(
            &serde_json::from_str::<valkyria_ui::overlay_state::OverlayProfile>(&json).unwrap(),
            profile
        );
    }
}

#[test]
fn resize_cancels_resets_and_respects_lock() {
    let (mut rt, mut ui, res) = editor();
    let cfg = rt.store.profile().get(ModId::Keystrokes).clone();
    let mut inp = drag_input(&mut rt, &ui, 1, 0);
    inp.mouse_x += 100.;
    handle_overlay_input(&mut rt, &ui, &inp, "");
    assert!(rt.store.profile().get(ModId::Keystrokes).stretch[0] > 1.);
    inp.escape_pressed = true;
    handle_overlay_input(&mut rt, &ui, &inp, "");
    assert_eq!(rt.store.profile().get(ModId::Keystrokes), &cfg);
    rt.store.profile_mut().get_mut(ModId::Keystrokes).stretch = [2., 0.6];
    draw(&mut rt, &mut ui, res);
    click(&mut rt, &ui, |a| matches!(a, HitAction::EditorToolReset(_)));
    assert_eq!(rt.store.profile().get(ModId::Keystrokes).stretch, [1.; 2]);
    click(&mut rt, &ui, |a| matches!(a, HitAction::EditorToolLock(_)));
    draw(&mut rt, &mut ui, res);
    assert!(!ui.hits.iter().any(|r| matches!(r.action, HitAction::ResizeHud(..))));
}

#[test]
fn picker_hex_preview_is_temporary_until_applied() {
    let (mut rt, mut ui, res) = editor();
    let previous = rt.store.profile().get(ModId::Keystrokes).clone();
    let open = |a: &HitAction| {
        matches!(
            a,
            HitAction::OpenColor(ColorTarget::Widget(ModId::Keystrokes, ColorField::PressColor))
        )
    };
    click(&mut rt, &ui, open);
    draw(&mut rt, &mut ui, res);
    assert!(ui.hits.iter().all(|r| matches!(r.action, HitAction::Picker(_))));
    click(&mut rt, &ui, |a| matches!(a, HitAction::Picker(PickerControl::Hex)));
    let typed = OverlayInput {
        typed_chars: &['0', '0', '0', '0', '0'],
        enter_pressed: true,
        ..Default::default()
    };
    handle_overlay_input(&mut rt, &ui, &typed, "");
    assert!(rt.color_picker.is_some());
    handle_overlay_input(
        &mut rt,
        &ui,
        &OverlayInput {
            typed_chars: &['0'],
            ..Default::default()
        },
        "",
    );
    draw(&mut rt, &mut ui, res);
    assert_eq!(&previous, rt.store.profile().get(ModId::Keystrokes));
    click(&mut rt, &ui, |a| matches!(a, HitAction::Picker(PickerControl::Apply)));
    assert_eq!(rt.store.profile().get(ModId::Keystrokes).keystrokes.press_color, [0; 3]);
    draw(&mut rt, &mut ui, res);
    click(&mut rt, &ui, open);
    draw(&mut rt, &mut ui, res);
    let paste = OverlayInput {
        paste_text: Some(" #0FaB19 "),
        ..Default::default()
    };
    handle_overlay_input(&mut rt, &ui, &paste, "");
    handle_overlay_input(
        &mut rt,
        &ui,
        &OverlayInput {
            escape_pressed: true,
            ..Default::default()
        },
        "",
    );
    assert_eq!(rt.mode, OverlayMode::HudEditor);
    assert_eq!(rt.store.profile().get(ModId::Keystrokes).keystrokes.press_color, [0; 3]);
    draw(&mut rt, &mut ui, res);
    click(&mut rt, &ui, open);
    draw(&mut rt, &mut ui, res);
    handle_overlay_input(
        &mut rt,
        &ui,
        &OverlayInput {
            enter_pressed: true,
            ..paste
        },
        "",
    );
    assert_eq!(rt.store.profile().get(ModId::Keystrokes).keystrokes.press_color, [15, 171, 25]);
}

#[test]
fn saturation_brightness_hue_rgb_and_custom_accent_work_together() {
    let (mut rt, mut ui, res) = editor();
    rt.open_menu();
    rt.page = OverlayPage::Preferences;
    draw(&mut rt, &mut ui, res);
    click(&mut rt, &ui, |a| matches!(a, HitAction::OpenColor(ColorTarget::Accent)));
    draw(&mut rt, &mut ui, res);
    let at = |rt: &mut OverlayRuntime, ctrl: PickerControl, fx: f32, fy: f32| {
        let r = ui
            .hits
            .iter()
            .find(|r| matches!(r.action,HitAction::Picker(a) if a==ctrl))
            .unwrap();
        handle_overlay_input(
            rt,
            &ui,
            &OverlayInput {
                mouse_x: r.x + fx * r.w,
                mouse_y: r.y + fy * r.h,
                left_pressed: true,
                ..Default::default()
            },
            "",
        )
    };
    at(&mut rt, PickerControl::Hue, 0., 0.5);
    at(&mut rt, PickerControl::Area, 1., 0.);
    at(&mut rt, PickerControl::Channel(2), 1., 0.5);
    assert_eq!(
        at(&mut rt, PickerControl::Copy, 0.5, 0.5).copy_to_clipboard.as_deref(),
        Some("#FF00FF")
    );
    at(&mut rt, PickerControl::Apply, 0.5, 0.5);
    assert_eq!(rt.store.accent_rgb(), [255, 0, 255]);
    draw(&mut rt, &mut ui, res);
    click(&mut rt, &ui, |a| matches!(a, HitAction::SetAccent(1)));
    assert_eq!(rt.store.prefs.custom_accent, None);
    let old: valkyria_ui::overlay_state::ModConfig = serde_json::from_str(r#"{"scale":1.5}"#).unwrap();
    assert_eq!(old.stretch, [1.; 2]);
    assert_eq!(old.style.bg_color, [0; 3]);
}

#[test]
fn menu_and_card_colors_preview_cancel_save_and_reset_independently() {
    use valkyria_ui::overlay_state::{DEFAULT_CARD_BG, DEFAULT_MENU_BG, OverlayPrefs};
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    rt.open_menu();
    rt.page = OverlayPage::Preferences;
    rt.store.prefs = serde_json::from_str(r#"{"custom_accent":[22,73,112]}"#).unwrap();
    let initial = rt.store.prefs.clone();
    assert_eq!(initial.menu_background, DEFAULT_MENU_BG);
    assert_eq!(initial.card_background, DEFAULT_CARD_BG);
    let profile = rt.store.profile().clone();
    rt.search_query = "no results".into();
    for (w, h) in [(960, 540), (1280, 720), (2560, 1385)] {
        let res = ScaledResolution::new(w, h, 0, false);
        for (target, hex, rgb) in [
            (ColorTarget::MenuBackground, "#184040", [24, 64, 64]),
            (ColorTarget::CardBackground, "#1155AB", [17, 85, 171]),
        ] {
            let before = rt.store.prefs.clone();
            for apply in [false, true] {
                draw(&mut rt, &mut ui, res);
                assert!(ui.max_scroll_y < 1.);
                click(&mut rt, &ui, |a| matches!(a,HitAction::OpenColor(t) if *t==target));
                handle_overlay_input(
                    &mut rt,
                    &ui,
                    &OverlayInput {
                        paste_text: Some(hex),
                        ..Default::default()
                    },
                    "",
                );
                let frame = build_overlay_full_batches(
                    &mut rt,
                    &mut ui,
                    &OverlayTelemetry {
                        elapsed_secs: 2.,
                        ..Default::default()
                    },
                    res,
                    0.,
                    0.,
                    None,
                );
                // Check the color sample and the live surface behind the picker.
                // Glass gradients change opacity and lighten the top edge.
                let vertices = || frame.batches.iter().flat_map(|(_, list)| &list.vertices);
                let sample = valkyria_ui::overlay_state::rgb_u8(rgb, 1.);
                assert!(vertices().any(|v| v.color == sample));
                assert!(vertices().any(|v| {
                    (0.3..0.95).contains(&v.color[3])
                        && (0..3).all(|i| (v.color[i] - sample[i]).abs() < 0.005)
                }));
                assert_eq!(rt.store.prefs, before);
                assert!(ui.hits.iter().all(|r| matches!(r.action, HitAction::Picker(_))));
                if apply {
                    click(&mut rt, &ui, |a| matches!(a, HitAction::Picker(PickerControl::Apply)));
                } else {
                    handle_overlay_input(
                        &mut rt,
                        &ui,
                        &OverlayInput {
                            escape_pressed: true,
                            ..Default::default()
                        },
                        "",
                    );
                    assert_eq!(rt.store.prefs, before);
                }
                assert_eq!(rt.page, OverlayPage::Preferences);
                assert_eq!(rt.search_query, "no results");
            }
        }
        let saved = serde_json::to_string(&rt.store.prefs).unwrap();
        let prefs: OverlayPrefs = serde_json::from_str(&saved).unwrap();
        assert_eq!(prefs.menu_background, [24, 64, 64]);
        assert_eq!(prefs.card_background, [17, 85, 171]);
        assert_eq!(prefs.custom_accent, initial.custom_accent);
        draw(&mut rt, &mut ui, res);
        use valkyria_ui::overlay_ui::Setting;
        let inherited = valkyria_ui::menus::TitleTheme::from_launcher(
            &std::env::var("VALK_MENU_THEME").unwrap_or_default(),
        ).launcher_colors();
        click(&mut rt, &ui, |a| {
            matches!(a, HitAction::ResetSetting(Setting::Color(ColorTarget::MenuBackground)))
        });
        assert_eq!(rt.store.prefs.menu_background, inherited.background);
        assert_eq!(rt.store.prefs.card_background, prefs.card_background);
        click(&mut rt, &ui, |a| {
            matches!(a, HitAction::ResetSetting(Setting::Color(ColorTarget::CardBackground)))
        });
        assert_eq!(rt.store.prefs.card_background, inherited.card);
        assert_eq!(rt.store.prefs.custom_accent, initial.custom_accent);
        assert_eq!(rt.store.profile(), &profile);
    }
}

fn open_library(rt: &mut OverlayRuntime, ui: &mut OverlayUiState, res: ScaledResolution) {
    draw(rt, ui, res);
    click(rt, ui, |a| matches!(a, HitAction::AddHud));
    assert!(rt.hud_library.is_some());
    draw(rt, ui, res);
}

fn cards(ui: &OverlayUiState) -> Vec<ModId> {
    ui.hits
        .iter()
        .filter_map(|h| match h.action {
            HitAction::Library(LibraryAction::Widget(id)) => Some(id),
            _ => None,
        })
        .collect()
}

#[test]
fn library_search_filters_and_hide_keep_the_editor_and_profile() {
    let (mut rt, mut ui, res) = editor();
    rt.search_query = "mods query".into();
    rt.store.profile_mut().get_mut(ModId::Ping).enabled = false;
    let start = rt.store.profile().get(ModId::Ping).clone();
    open_library(&mut rt, &mut ui, res);
    let list = cards(&ui);
    assert_eq!(list.len(), ModId::ALL.iter().filter(|id| id.meta().is_hud).count());
    assert!(list.iter().all(|id| id.meta().is_hud));
    click(&mut rt, &ui, |a| {
        matches!(a, HitAction::Library(LibraryAction::Filter(LibraryFilter::Disabled)))
    });
    draw(&mut rt, &mut ui, res);
    assert!(!cards(&ui).contains(&ModId::Keystrokes));
    let search = OverlayInput {
        typed_chars: &['l', 'A', 't'],
        paste_text: None,
        ..Default::default()
    };
    handle_overlay_input(&mut rt, &ui, &search, "");
    handle_overlay_input(
        &mut rt,
        &ui,
        &OverlayInput {
            paste_text: Some("ency"),
            ..Default::default()
        },
        "",
    );
    draw(&mut rt, &mut ui, res);
    assert_eq!(cards(&ui), [ModId::Ping]);
    handle_overlay_input(
        &mut rt,
        &ui,
        &OverlayInput {
            enter_pressed: true,
            ..Default::default()
        },
        "",
    );
    assert_eq!(rt.mode, OverlayMode::HudEditor);
    assert!(rt.hud_library.is_none());
    assert_eq!(rt.search_query, "mods query");
    assert_eq!(rt.editing_selected, Some(ModId::Ping));
    assert!(rt.store.profile().get(ModId::Ping).enabled);
    open_library(&mut rt, &mut ui, res);
    click(&mut rt, &ui, |a| {
        matches!(a, HitAction::Library(LibraryAction::Filter(LibraryFilter::Active)))
    });
    draw(&mut rt, &mut ui, res);
    assert!(cards(&ui).contains(&ModId::Ping));
    click(&mut rt, &ui, |a| {
        matches!(a, HitAction::Library(LibraryAction::Hide(ModId::Ping)))
    });
    draw(&mut rt, &mut ui, res);
    assert!(!cards(&ui).contains(&ModId::Ping));
    assert_eq!(&start, rt.store.profile().get(ModId::Ping));
    assert_eq!(rt.editing_selected, None);
    assert!(rt.dirty_save);
    click(&mut rt, &ui, |a| matches!(a, HitAction::Library(LibraryAction::Close)));
    assert!(rt.hud_library.is_none());
    assert_eq!(rt.mode, OverlayMode::HudEditor);
}

#[test]
fn library_drag_preserves_stretch_and_escape_discards_the_preview() {
    for cancel in [true, false] {
        let (mut rt, mut ui, res) = editor();
        let id = ModId::Keystrokes;
        let cfg = rt.store.profile_mut().get_mut(id);
        cfg.enabled = false;
        cfg.stretch = [1.73, 1.2];
        let before = cfg.clone();
        open_library(&mut rt, &mut ui, res);
        assert!(rt.hud_rects.iter().all(|r| r.0 != id));
        let card = ui
            .hits
            .iter()
            .find(|h| matches!(h.action, HitAction::Library(LibraryAction::Widget(ModId::Keystrokes))))
            .unwrap();
        let mut input = OverlayInput {
            display_width: 1920,
            display_height: 1080,
            mouse_x: card.x + 0.5 * card.w,
            mouse_y: card.y + 0.5 * card.h,
            left_pressed: true,
            left_down: true,
            now_secs: 1.1,
            ..Default::default()
        };
        handle_overlay_input(&mut rt, &ui, &input, "");
        input.left_pressed = false;
        input.mouse_x = 963.;
        // Approach from above so the screen center is closer than the title guide.
        input.mouse_y = 539.;
        handle_overlay_input(&mut rt, &ui, &input, "");
        draw(&mut rt, &mut ui, res);
        assert_eq!(&before, rt.store.profile().get(id));
        assert!(cards(&ui).is_empty() && !rt.active_guides.is_empty());
        let rect = *rt.hud_rects.iter().find(|r| r.0 == id).unwrap();
        assert!((rect.1 + rect.3 * 0.5 - 960.).abs() <= 1.);
        assert!((rect.2 + rect.4 * 0.5 - 540.).abs() <= 1., "{rect:?} {:?}", rt.active_guides);
        input.left_down = false;
        input.left_released = true;
        input.escape_pressed = cancel;
        handle_overlay_input(&mut rt, &ui, &input, "");
        draw(&mut rt, &mut ui, res);
        assert!(rt.active_guides.is_empty());
        assert_eq!(rt.hud_library.is_some(), cancel);
        if cancel {
            assert_eq!(&before, rt.store.profile().get(id));
            assert!(!rt.dirty_save);
            assert!(rt.hud_rects.iter().all(|r| r.0 != id));
            assert!(!cards(&ui).is_empty());
        } else {
            assert_eq!(rt.editing_selected, Some(id));
            assert_eq!(rt.hud_rects.iter().filter(|r| r.0 == id).count(), 1);
            assert!(rt.hud_rects.contains(&rect));
            let json = serde_json::to_string(&rt.store).unwrap();
            let saved = OverlayRuntime::new(serde_json::from_str(&json).unwrap());
            assert_eq!(saved.store.profile().get(id), rt.store.profile().get(id));
        }
    }
}

#[test]
fn library_fits_window_and_focus_does_not_leak() {
    for (width, height) in [(854, 480), (1280, 720), (2560, 1385), (1024, 1280), (3440, 1440)] {
        let (mut rt, mut ui, _) = editor();
        let res = ScaledResolution::new(width, height, 0, false);
        rt.store.prefs.interface_scale = 125;
        open_library(&mut rt, &mut ui, res);
        for h in &ui.hits {
            assert!(h.x >= 0. && h.y >= 0. && h.x + h.w <= width as f32 && h.y + h.h <= height as f32);
        }
        let before = rt.store.profile().clone();
        handle_overlay_input(
            &mut rt,
            &ui,
            &OverlayInput {
                scroll_delta: 1,
                ctrl_down: true,
                ..Default::default()
            },
            "",
        );
        assert_eq!(rt.store.prefs.interface_scale, 125);
        assert_eq!(&before, rt.store.profile());
        handle_overlay_input(
            &mut rt,
            &ui,
            &OverlayInput {
                left_pressed: true,
                ..Default::default()
            },
            "",
        );
        assert_eq!(rt.mode, OverlayMode::HudEditor);
        assert!(rt.hud_library.is_none());
        assert_eq!(rt.editing_selected, Some(ModId::Keystrokes));
    }
}

#[test]
fn editor_right_click_settings_returns_to_widget_and_sprint_hide_preserves_toggle() {
    let (mut rt, mut ui, res) = editor();
    let (_, x, y, w, h) = *rt.hud_rects.iter().find(|r| r.0 == ModId::Keystrokes).unwrap();
    let right = OverlayInput {
        right_pressed: true,
        mouse_x: x + w * 0.5,
        mouse_y: y + h * 0.5,
        ..Default::default()
    };
    for escape in [true, false] {
        handle_overlay_input(&mut rt, &ui, &right, "");
        assert_eq!(rt.active_mod_settings, Some(ModId::Keystrokes));
        draw(&mut rt, &mut ui, res);
        if escape {
            handle_overlay_input(
                &mut rt,
                &ui,
                &OverlayInput {
                    escape_pressed: true,
                    ..Default::default()
                },
                "",
            );
        } else {
            click(&mut rt, &ui, |a| matches!(a, HitAction::BackToMods));
        }
        assert_eq!(rt.mode, OverlayMode::HudEditor);
        assert_eq!(rt.editing_selected, Some(ModId::Keystrokes));
        draw(&mut rt, &mut ui, res);
    }
    open_library(&mut rt, &mut ui, res);
    click(&mut rt, &ui, |a| {
        matches!(a, HitAction::Library(LibraryAction::Hide(ModId::ToggleSprint)))
    });
    draw(&mut rt, &mut ui, res);
    assert!(rt.store.profile().get(ModId::ToggleSprint).enabled);
    assert!(!rt.store.profile().get(ModId::ToggleSprint).hud.show_status_text);
    assert!(rt.hud_rects.iter().all(|r| r.0 != ModId::ToggleSprint));
    click(&mut rt, &ui, |a| {
        matches!(a, HitAction::Library(LibraryAction::Widget(ModId::ToggleSprint)))
    });
    assert!(rt.store.profile().get(ModId::ToggleSprint).hud.show_status_text);
    assert_eq!(rt.editing_selected, Some(ModId::ToggleSprint));
}

#[test]
fn library_preserves_locks_and_clears_search_on_close() {
    let (mut rt, mut ui, res) = editor();
    rt.store.profile_mut().get_mut(ModId::Keystrokes).locked = true;
    let before = rt.store.profile().clone();
    rt.editing_selected = None;
    open_library(&mut rt, &mut ui, res);
    click(&mut rt, &ui, |a| {
        matches!(a, HitAction::Library(LibraryAction::Widget(ModId::Keystrokes)))
    });
    assert!(rt.hud_library.is_none());
    assert_eq!(rt.editing_selected, Some(ModId::Keystrokes));
    assert_eq!(rt.store.profile(), &before);
    assert!(!rt.dirty_save);
    open_library(&mut rt, &mut ui, res);
    let search = OverlayInput {
        paste_text: Some("abcdefghijklmnopqrstuvwxyz0123456789longstring"),
        ..Default::default()
    };
    handle_overlay_input(&mut rt, &ui, &search, "");
    draw(&mut rt, &mut ui, res);
    assert!(cards(&ui).is_empty());
    click(&mut rt, &ui, |a| matches!(a, HitAction::Library(LibraryAction::Clear)));
    draw(&mut rt, &mut ui, res);
    assert_eq!(cards(&ui), ModId::ALL.into_iter().filter(|id| id.meta().is_hud).collect::<Vec<_>>());
    handle_overlay_input(&mut rt, &ui, &search, "");
    rt.close();
    assert!(rt.hud_library.is_none());
    rt.enter_editor();
    open_library(&mut rt, &mut ui, res);
    assert_eq!(cards(&ui), ModId::ALL.into_iter().filter(|id| id.meta().is_hud).collect::<Vec<_>>());
}

#[test]
fn item_counter_can_be_added_and_hidden_from_the_last_row() {
    for scale in [70, 100, 150] {
        let (mut rt, mut ui, _) = editor();
        let res = ScaledResolution::new(960, 540, 2, false);
        rt.store.prefs.interface_scale = scale;
        rt.store.profile_mut().get_mut(ModId::ItemCounter).enabled = false;
        open_library(&mut rt, &mut ui, res);
        let full = ui.hits.iter().rev().find(|r| matches!(r.action, HitAction::ModalConsume)).unwrap().h;
        click(&mut rt, &ui, |a| matches!(a, HitAction::Library(LibraryAction::Widget(ModId::ItemCounter))));
        assert_eq!(rt.editing_selected, Some(ModId::ItemCounter));
        assert!(rt.store.profile().get(ModId::ItemCounter).enabled && rt.hud_library.is_none());
        open_library(&mut rt, &mut ui, res);
        click(&mut rt, &ui, |a| matches!(a, HitAction::Library(LibraryAction::Hide(ModId::ItemCounter))));
        assert!(!rt.store.profile().get(ModId::ItemCounter).enabled);
        assert!(rt.hud_library.is_some());
        handle_overlay_input(&mut rt, &ui, &OverlayInput { paste_text: Some("item counter"), ..Default::default() }, "");
        draw(&mut rt, &mut ui, res);
        assert_eq!(cards(&ui), [ModId::ItemCounter]);
        let panel = ui.hits.iter().rev().find(|r| matches!(r.action, HitAction::ModalConsume)).unwrap();
        assert!(panel.h < full);
        assert!(ui.hits.iter().filter(|r| matches!(r.action, HitAction::Library(LibraryAction::Filter(_))))
            .all(|r| r.y + r.h < panel.y + panel.h));
    }
}

#[test]
fn hud_chooser_tracks_toolbar_and_keeps_filters_on_the_left() {
    for bottom in [false, true] {
        let (mut rt, mut ui, res) = editor();
        let cfg = rt.store.profile_mut().get_mut(ModId::Keystrokes);
        cfg.x = 0.45;
        cfg.y = if bottom { 0.01 } else { 0.55 };
        draw(&mut rt, &mut ui, res);
        let add = ui.hits.iter().find(|r| matches!(r.action, HitAction::AddHud)).unwrap().clone();
        click(&mut rt, &ui, |a| matches!(a, HitAction::AddHud));
        for (w, h) in [(1920, 1080), (854, 480), (640, 360), (2560, 1385)] {
            draw(&mut rt, &mut ui, ScaledResolution::new(w, h, 0, false));
            let hit = |action| ui.hits.iter().find(|r| matches!(r.action, HitAction::Library(a) if a == action)).unwrap();
            let close = hit(LibraryAction::Close);
            if w == 1920 {
                assert_eq!((close.x, close.y, close.w, close.h), (add.x, add.y, add.w, add.h));
            }
            let search = hit(LibraryAction::Search);
            let first = hit(LibraryAction::Widget(ModId::Keystrokes));
            let last = hit(LibraryAction::Widget(ModId::ItemCounter));
            let panel = ui.hits.iter().rev().find(|r| matches!(r.action, HitAction::ModalConsume)).unwrap();
            assert!(panel.x >= 0. && panel.y >= 0.);
            assert!(panel.x + panel.w <= w as f32 && panel.y + panel.h <= h as f32);
            for item in ui.hits.iter().filter(|r| matches!(r.action, HitAction::Library(a) if a != LibraryAction::Close)) {
                assert!(item.x >= panel.x && item.y >= panel.y);
                assert!(item.x + item.w <= panel.x + panel.w && item.y + item.h <= panel.y + panel.h, "{item:?}");
            }
            if bottom {
                assert!(last.y + last.h < close.y && close.y - last.y - last.h < close.h);
            } else {
                assert!(first.y > close.y + close.h && first.y - close.y - close.h < close.h);
            }
            assert_eq!(search.y, first.y);
            let mut end = search.y + search.h;
            for filter in [LibraryFilter::All, LibraryFilter::Active, LibraryFilter::Disabled] {
                let r = hit(LibraryAction::Filter(filter));
                assert!(r.x == search.x && r.x + r.w < first.x && r.y > end);
                end = r.y + r.h;
            }
            assert!(end <= last.y + last.h);
            assert_eq!(cards(&ui), ModId::ALL.into_iter().filter(|id| id.meta().is_hud).collect::<Vec<_>>());
            assert!(!ui.hits.iter().any(|r| matches!(r.action, HitAction::ResizeHud(..) | HitAction::EditorToolSettings(_))));
        }
        let snap = rt.store.prefs.snapping;
        click(&mut rt, &ui, |a| matches!(a, HitAction::EditorToggleSnap));
        assert_ne!(rt.store.prefs.snapping, snap);
        assert!(rt.hud_library.is_some());
        click(&mut rt, &ui, |a| matches!(a, HitAction::EditorOpenMods));
        assert!(rt.hud_library.is_none());
        assert_eq!(rt.mode, OverlayMode::Menu);
    }
}

fn visible_mods(ui: &OverlayUiState) -> Vec<ModId> {
    ui.hits.iter().filter_map(|hit| match hit.action {
        HitAction::ToggleMod(id) => Some(id),
        _ => None,
    }).collect()
}

#[test]
fn favorites_are_local_persistent_and_independent_of_mod_switches() {
    use valkyria_ui::overlay_state::OverlayStore;
    let legacy: OverlayStore = serde_json::from_str(r#"{"prefs":{"snapping":false}}"#).unwrap();
    assert!(legacy.prefs.favorites.is_empty() && !legacy.prefs.snapping);
    let mut rt = OverlayRuntime::new(legacy);
    let mut ui = OverlayUiState::default();
    let res = ScaledResolution::new(1280, 720, 0, false);
    rt.open_menu();
    let profile = rt.store.profile().clone();
    let code = rt.export_active_profile_share_code().unwrap();
    draw(&mut rt, &mut ui, res);
    for id in [ModId::Clock, ModId::Cps] {
        click(&mut rt, &ui, |a| matches!(a, HitAction::ToggleFavorite(m) if *m == id));
        assert_eq!(rt.active_mod_settings, None);
        draw(&mut rt, &mut ui, res);
    }
    assert!(rt.dirty_save);
    assert_eq!(rt.store.profile(), &profile);
    assert_eq!(rt.export_active_profile_share_code().unwrap(), code);
    let json = serde_json::to_string(&rt.store).unwrap();
    let mut rt = OverlayRuntime::new(serde_json::from_str(&json).unwrap());
    rt.open_menu();
    rt.store.active_profile = "Bedwars".into();
    draw(&mut rt, &mut ui, res);
    click(&mut rt, &ui, |a| matches!(a, HitAction::SelectCategory(ModCategory::Favorites)));
    draw(&mut rt, &mut ui, res);
    assert_eq!(visible_mods(&ui), [ModId::Cps, ModId::Clock]);
    click(&mut rt, &ui, |a| matches!(a, HitAction::ToggleMod(ModId::Cps)));
    draw(&mut rt, &mut ui, res);
    assert_eq!(visible_mods(&ui), [ModId::Cps, ModId::Clock]);
    for id in [ModId::Cps, ModId::Clock] {
        click(&mut rt, &ui, |a| matches!(a, HitAction::ToggleFavorite(m) if *m == id));
        draw(&mut rt, &mut ui, res);
    }
    assert!(visible_mods(&ui).is_empty() && rt.store.prefs.favorites.is_empty());
    assert_eq!(rt.category, ModCategory::Favorites);
}

#[test]
fn star_hit_targets_do_not_open_settings_at_any_scale() {
    for (w, h) in [(854, 480), (1280, 720), (2560, 1385), (3440, 1440)] {
        let res = ScaledResolution::new(w, h, 0, false);
        let mut rt = OverlayRuntime::default();
        rt.open_menu();
        rt.opened_at = Some(0.94);
        let mut ui = OverlayUiState::default();
        for pin in [false, true] {
            rt.store.prefs.native_pin = pin;
            for scale in [70, 100, 150] {
                rt.store.prefs.interface_scale = scale;
                rt.scroll_y = 0.;
                let before = rt.store.profile().clone();
                for id in ModId::ALL {
                    // Pinning can reorder the entire grid after each click. Find the
                    // star in the freshly painted grid, including earlier rows.
                    draw(&mut rt, &mut ui, res);
                    let star = |a: &HitAction| matches!(a, HitAction::ToggleFavorite(m) if *m == id);
                    if !ui.hits.iter().any(|r| star(&r.action)) {
                        rt.scroll_y = 0.;
                        loop {
                            draw(&mut rt, &mut ui, res);
                            if ui.hits.iter().any(|r| star(&r.action)) {
                                break;
                            }
                            assert!(rt.scroll_y < ui.max_scroll_y, "missing star for {id:?}");
                            rt.scroll_y = (rt.scroll_y + ui.scroll_area.unwrap()[3] * 0.75).min(ui.max_scroll_y);
                        }
                    }
                    let on = rt.store.prefs.favorites.contains(&id);
                    click(&mut rt, &ui, star);
                    assert_ne!(rt.store.prefs.favorites.contains(&id), on);
                    assert!(rt.active_mod_settings.is_none());
                }
                assert_eq!(rt.store.profile(), &before);
            }
        }
    }
}

#[test]
fn favorites_search_and_enabled_respect_current_filter() {
    let (mut ui, mut rt) = (OverlayUiState::default(), OverlayRuntime::default());
    rt.open_menu();
    rt.store.prefs.favorites.insert(ModId::Keystrokes);
    rt.category = ModCategory::Favorites;
    rt.search_query = "cps".into();
    rt.search_focused = true;
    let res = ScaledResolution::new(1920, 1080, 0, false);
    draw(&mut rt, &mut ui, res);
    assert_eq!(visible_mods(&ui), [ModId::Keystrokes]);
    let enter = OverlayInput { enter_pressed: true, ..Default::default() };
    handle_overlay_input(&mut rt, &ui, &enter, "");
    assert_eq!(rt.active_mod_settings, Some(ModId::Keystrokes));
    draw(&mut rt, &mut ui, res);
    click(&mut rt, &ui, |a| matches!(a, HitAction::BackToMods));
    assert_eq!(rt.category, ModCategory::Favorites);
    rt.search_query.clear();
    draw(&mut rt, &mut ui, res);
    click(&mut rt, &ui, |a| matches!(a, HitAction::SelectCategory(ModCategory::Enabled)));
    draw(&mut rt, &mut ui, res);
    let id = visible_mods(&ui)[0];
    click(&mut rt, &ui, |a| matches!(a, HitAction::ToggleMod(m) if *m == id));
    draw(&mut rt, &mut ui, res);
    assert!(!visible_mods(&ui).contains(&id));
    rt.store.profile_mut().get_mut(ModId::Freelook).enabled = true;
    rt.search_focused = true;
    rt.search_query = "freelook".into();
    handle_overlay_input(&mut rt, &ui, &enter, "mc.hypixel.net");
    assert!(rt.active_mod_settings.is_none());
    handle_overlay_input(&mut rt, &ui, &enter, "localhost");
    assert_eq!(rt.active_mod_settings, Some(ModId::Freelook));
}

#[test]
fn visual_settings_survive_profile_sharing_and_reset_independently() {
    use valkyria_ui::overlay_state::SliderTarget;
    use valkyria_ui::overlay_ui::BoolField;
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    let res = ScaledResolution::new(1280, 720, 0, false);
    rt.open_menu();
    rt.category = ModCategory::Visuals;
    draw(&mut rt, &mut ui, res);
    for id in [ModId::OldAnimations, ModId::GlintCustomizer, ModId::DamageTint, ModId::HurtCam, ModId::BlockHighlight] {
        assert!(!rt.store.profile().get(id).enabled);
        click(&mut rt, &ui, |a| matches!(a, HitAction::ToggleMod(m) if *m == id));
        click(&mut rt, &ui, |a| matches!(a, HitAction::OpenModSettings(m) if *m == id));
        draw(&mut rt, &mut ui, res);
        if id == ModId::OldAnimations {
            click(&mut rt, &ui, |a| matches!(a, HitAction::ToggleField(_, BoolField::ClassicBow)));
            assert!(!rt.store.profile().get(id).animations.classic_bow);
        } else {
            if id != ModId::HurtCam {
                click(&mut rt, &ui, |a| matches!(a, HitAction::ToggleChroma(_)));
                assert!(rt.store.profile().get(id).style.chroma);
            }
            click(&mut rt, &ui, |a| matches!(a, HitAction::DragSlider(_, SliderTarget::EffectStrength, _, _)));
            assert_eq!(rt.store.profile().get(id).effects.strength, 50);
            handle_overlay_input(&mut rt, &ui, &OverlayInput::default(), "");
        }
        click(&mut rt, &ui, |a| matches!(a, HitAction::BackToMods));
        draw(&mut rt, &mut ui, res);
    }
    let code = rt.export_active_profile_share_code().unwrap();
    let mut imported = OverlayRuntime::default();
    imported.import_profile_share_code(&code, 1.).unwrap();
    assert_eq!(rt.store.profile(), imported.store.profile());
    click(&mut rt, &ui, |a| matches!(a, HitAction::OpenModSettings(ModId::DamageTint)));
    draw(&mut rt, &mut ui, res);
    click(&mut rt, &ui, |a| matches!(a, HitAction::ResetMod(ModId::DamageTint)));
    assert_eq!(rt.store.profile().get(ModId::DamageTint).effects.strength, 40);
    assert_eq!(rt.store.profile().get(ModId::HurtCam).effects.strength, 50);
}

#[test]
fn existing_profiles_keep_f11_borderless_and_can_opt_into_exclusive() {
    use valkyria_ui::overlay_state::OverlayStore;
    let mut store = OverlayStore::default();
    store.profile_mut().mods.remove(&ModId::Exclusive);
    let mut rt = OverlayRuntime::new(serde_json::from_str(&serde_json::to_string(&store).unwrap()).unwrap());
    assert!(!rt.store.profile().get(ModId::Exclusive).enabled);
    rt.open_menu();
    rt.active_mod_settings = Some(ModId::Exclusive);
    let mut ui = OverlayUiState::default();
    draw(&mut rt, &mut ui, ScaledResolution::new(1280,720,0,false));
    click(&mut rt, &ui, |a| matches!(a, HitAction::ToggleMod(ModId::Exclusive)));
    let store: OverlayStore = serde_json::from_str(&serde_json::to_string(&rt.store).unwrap()).unwrap();
    assert!(store.profile().get(ModId::Exclusive).enabled);
}

#[test]
fn long_tooltips_consume_the_wheel_and_reset_on_exit() {
    use valkyria_ui::screens::{with_tooltip_scroll, push_vanilla_tooltip, ScreenDrawBatches};
    let res = ScaledResolution::new(960,540,2,false);
    let lines: Vec<_> = (0..100).map(|n| format!("Line {n}")).collect();
    let build = || {
        let mut out = ScreenDrawBatches::new();
        push_vanilla_tooltip(&mut out,res,&lines,80,40);
        out
    };
    let (a,state) = with_tooltip_scroll(Default::default(),0,build);
    assert!(state.active);
    let (b,state) = with_tooltip_scroll(state,-5,build);
    assert!(state.active);
    assert_ne!(format!("{a:?}"),format!("{b:?}"));
    let (_,state) = with_tooltip_scroll(state,0,|| ());
    assert!(!state.active);
}

#[test]
fn customization_roundtrips_and_only_resets_one_mod() {
    use valkyria_ui::customization::SkyAction;
    let mut rt=OverlayRuntime::default();
    let mut ui=OverlayUiState::default();
    rt.open_menu();
    let res=ScaledResolution::new(1280,720,0,false);
    for id in [ModId::Viewmodel,ModId::Hotbar,ModId::CameraTweaks,ModId::Nametags,
        ModId::ColorCorrection,ModId::Skybox] {
        assert!(!rt.store.profile().get(id).enabled);
        rt.active_mod_settings=Some(id);
        draw(&mut rt,&mut ui,res);
        click(&mut rt,&ui,|a|matches!(a,HitAction::ToggleMod(m) if *m==id));
        assert!(rt.store.profile().get(id).enabled);
    }
    click(&mut rt,&ui,|a|matches!(a,HitAction::Sky(SkyAction::Import)));
    assert_eq!(rt.sky_action,Some(SkyAction::Import));
    let p=rt.store.profile_mut();
    p.get_mut(ModId::Skybox).custom.panorama="Winter.png".into();
    p.get_mut(ModId::Viewmodel).custom.rotation=[5,25,-20];
    let json=serde_json::to_string(&rt.store).unwrap();
    let mut rt=OverlayRuntime::new(serde_json::from_str(&json).unwrap());
    assert_eq!(rt.store.profile().get(ModId::Skybox).custom.panorama,"Winter.png");
    rt.open_menu();
    rt.active_mod_settings=Some(ModId::Skybox);
    draw(&mut rt,&mut ui,res);
    click(&mut rt,&ui,|a|matches!(a, HitAction::ResetMod(ModId::Skybox)));
    assert!(rt.store.profile().get(ModId::Skybox).custom.panorama.is_empty());
    assert_eq!(rt.store.profile().get(ModId::Viewmodel).custom.rotation,[5,25,-20]);
}

#[test]
fn enabled_label_is_above_the_group_surface() {
    use valkyria_ui::{ScreenTexture, modern_font::ModernFontAtlas};
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt = OverlayRuntime::default();
    rt.open_menu();
    rt.active_mod_settings = Some(ModId::LowFire);
    let mut ui = OverlayUiState::default();
    let res = ScaledResolution::new(1920, 1080, 0, false);
    let frame = build_overlay_full_batches(&mut rt, &mut ui, &Default::default(), res, 0., 0., Some(&font));
    let switch = ui.hits.iter().find(|h| matches!(h.action, HitAction::ToggleMod(ModId::LowFire))).unwrap();
    let [x, _, w, _] = ui.scroll_area.unwrap();
    let surface = frame.batches.iter().position(|(tex, batch)| *tex == ScreenTexture::Solid &&
        batch.vertices.iter().any(|v| v.color[3] == 0.86 && v.pos[0] < x)).unwrap();
    let label = frame.batches.iter().position(|(tex, batch)| matches!(tex, ScreenTexture::DynamicUiIcon(_)) &&
        batch.vertices.iter().any(|v| v.pos[0] > x && v.pos[0] < x + w * 0.3 &&
            v.pos[1] > switch.y && v.pos[1] < switch.y + switch.h)).unwrap();
    assert!(surface < label);
}

#[test]
fn counter_icons_labels_and_reorder_controls_survive_scaling() {
    use valkyria_ui::overlay_ui::{CounterAction, StudioAction};
    use valkyria_ui::{ScreenTexture, SlotItem, modern_font::ModernFontAtlas};
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    for (w, h) in [(854, 480), (1920, 1080), (2560, 1385)] {
        let mut rt = OverlayRuntime::default();
        rt.open_menu();
        rt.active_mod_settings = Some(ModId::ItemCounter);
        let mut ui = OverlayUiState::default();
        let res = ScaledResolution::new(w, h, 0, false);
        let mut tel = OverlayTelemetry::default();
        rt.populate_counter_icons(&mut tel, |id| SlotItem {
            item_id: id as u16, count: 1, uv: Some([0., 0., 1., 1.]), ..Default::default()
        });
        assert_eq!(tel.counter_catalog_icons.len(), 10);
        let frame = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
        assert!(frame.batches.iter().any(|(t, _)| *t == ScreenTexture::ItemAtlas));
        assert!(!frame.batches.iter().any(|(t, _)| *t == ScreenTexture::FontAscii));
        let wool = ui.hits.iter().find(|h| matches!(h.action, HitAction::Counter(CounterAction::Toggle(35)))).unwrap();
        let arrow = ui.hits.iter().find(|h| matches!(h.action, HitAction::Studio(StudioAction::Order(0, 1)))).unwrap();
        assert!(wool.x + wool.w <= arrow.x);
        click(&mut rt, &ui, |a| matches!(a, HitAction::Studio(StudioAction::Order(0, 1))));
        assert_eq!(rt.store.profile().get(ModId::ItemCounter).hud.counter_items, [265, 35, 266, 264, 388]);
    }
}

#[test]
fn picker_swatches_preview_and_restore_without_changing_the_profile() {
    use valkyria_ui::{ScreenTexture, modern_font::ModernFontAtlas};
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    for (w, h) in [(640, 480), (854, 480), (1920, 1080)] {
        let mut rt = OverlayRuntime::default();
        rt.open_menu();
        rt.active_mod_settings = Some(ModId::Nametags);
        let mut ui = OverlayUiState::default();
        let res = ScaledResolution::new(w, h, 0, false);
        let original = rt.store.profile().get(ModId::Nametags).style.bg_color;
        draw(&mut rt, &mut ui, res);
        click(&mut rt, &ui, |a| matches!(a, HitAction::OpenColor(_)));
        let frame = build_overlay_full_batches(&mut rt, &mut ui, &Default::default(), res, 0., 0., Some(&font));
        assert!(ui.hits.iter().all(|r| r.x >= 0. && r.y >= 0. && r.x + r.w <= w as f32 && r.y + r.h <= h as f32));
        let area = ui.hits.iter().find(|h| matches!(h.action, HitAction::Picker(PickerControl::Area))).unwrap();
        assert!(!frame.batches.iter().any(|(t,b)| *t == ScreenTexture::FontAscii &&
            b.vertices.iter().any(|v| v.pos[0] >= area.x && v.pos[0] <= area.x + area.w)));
        click(&mut rt, &ui, |a| matches!(a, HitAction::Picker(PickerControl::Swatch([255, 104, 121]))));
        assert_eq!(rt.store.profile().get(ModId::Nametags).style.bg_color, original);
        click(&mut rt, &ui, |a| matches!(a, HitAction::Picker(PickerControl::Original)));
        click(&mut rt, &ui, |a| matches!(a, HitAction::Picker(PickerControl::Apply)));
        assert_eq!(rt.store.profile().get(ModId::Nametags).style.bg_color, original);
        assert!(rt.color_picker.is_none());
    }
}

#[test]
fn picker_drag_clamps_outside_and_preserves_hue_through_black() {
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    rt.open_menu();
    rt.page = OverlayPage::Preferences;
    let res = ScaledResolution::new(1920, 1080, 0, false);
    draw(&mut rt, &mut ui, res);
    click(&mut rt, &ui, |a| matches!(a, HitAction::OpenColor(ColorTarget::Accent)));
    draw(&mut rt, &mut ui, res);
    // Cyan hue, then bottom right (black), then drag past the upper right.
    click(&mut rt, &ui, |a| matches!(a, HitAction::Picker(PickerControl::Hue)));
    let field = ui.hits.iter().find(|h| matches!(h.action, HitAction::Picker(PickerControl::Area))).unwrap();
    let down = OverlayInput {
        mouse_x: field.x + field.w - 0.01,
        mouse_y: field.y + field.h - 0.01,
        left_pressed: true,
        left_down: true,
        ..Default::default()
    };
    handle_overlay_input(&mut rt, &ui, &down, "");
    let release = OverlayInput {
        mouse_x: field.x + field.w + 250.,
        mouse_y: field.y - 100.,
        left_released: true,
        ..Default::default()
    };
    handle_overlay_input(&mut rt, &ui, &release, "");
    click(&mut rt, &ui, |a| matches!(a, HitAction::Picker(PickerControl::Apply)));
    assert_eq!(rt.store.accent_rgb(), [0, 255, 255]);
}

#[test]
fn overlay_header_stays_centered_and_clickable_during_open() {
    use valkyria_ui::modern_font::ModernFontAtlas;
    use valkyria_ui::overlay_state::INTERFACE_SCALES;
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    for (width, height) in [(640, 480), (854, 480), (1366, 768), (1920, 1080), (2560, 1440), (3840, 2160)] {
        let res = ScaledResolution::new(width, height, 0, false);
        for scale in INTERFACE_SCALES {
            let mut rt = OverlayRuntime::default();
            rt.store.prefs.interface_scale = scale;
            rt.open_menu();
            rt.opened_at = Some(0.);
            let mut ui = OverlayUiState::default();
            let mut initial = None;
            for elapsed_secs in [0.02, 0.1, 0.3] {
                let tel = OverlayTelemetry { elapsed_secs, ..Default::default() };
                build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
                let bounds = |predicate: fn(&HitAction) -> bool| {
                    let r = ui.hits.iter().find(|r| predicate(&r.action)).unwrap();
                    [r.x, r.y, r.w, r.h]
                };
                let frame = bounds(|a| matches!(a, HitAction::ModalConsume));
                let search = bounds(|a| matches!(a, HitAction::FocusSearch));
                let close = bounds(|a| matches!(a, HitAction::CloseMenu));
                let grid = bounds(|a| matches!(a, HitAction::CatalogList(false)));
                let card = bounds(|a| matches!(a, HitAction::OpenModSettings(ModId::Keystrokes)));
                let toggle = bounds(|a| matches!(a, HitAction::ToggleMod(ModId::Keystrokes)));
                let star = bounds(|a| matches!(a, HitAction::ToggleFavorite(ModId::Keystrokes)));
                let center = |r: [f32;4]| r[1] + r[3] * 0.5;
                assert!((frame[0] + frame[2] * 0.5 - width as f32 * 0.5).abs() <= 0.51);
                assert!((center(frame) - height as f32 * 0.5).abs() <= 0.51);
                assert!((center(close) - center(search)).abs() < 0.01);
                assert!((center(grid) - center(search)).abs() < 0.01);
                assert!((center(star) - center(toggle)).abs() < 0.01);
                assert!(search[0] + search[2] <= grid[0] && grid[0] + grid[2] <= close[0]);
                let geometry = [frame, search, close, grid, card, toggle, star];
                assert_eq!(*initial.get_or_insert(geometry), geometry);
            }
        }
    }
}

#[test]
fn catalog_shortcuts_are_centered_below_the_last_visible_row() {
    use valkyria_ui::modern_font::ModernFontAtlas;
    use valkyria_ui::ScreenTexture;
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    for (width, height) in [(854, 480), (1366, 768), (2560, 1440)] {
        let res = ScaledResolution::new(width, height, 0, false);
        for list in [false, true] {
            let mut rt = OverlayRuntime::default();
            rt.open_menu();
            rt.store.prefs.catalog_list = list;
            let mut ui = OverlayUiState::default();
            let out = build_overlay_full_batches(&mut rt, &mut ui, &Default::default(), res, 0., 0., Some(&font));
            let frame = ui.hits.iter().find(|h| matches!(h.action, HitAction::ModalConsume)).unwrap();
            let [x,y,_,h] = ui.scroll_area.unwrap();
            let bottom = frame.y + frame.h;
            let center = (y + h + bottom) * 0.5;
            let mut bounds = [bottom, 0f32];
            for v in out.batches.iter().filter(|(t,_)| matches!(t, ScreenTexture::DynamicUiIcon(_)))
                .flat_map(|(_,batch)| &batch.vertices)
                // Solid shapes now share the atlas draw. Measure just the glyphs.
                .filter(|v| v.uv[0] >= 0. && v.pos[0] > x && v.pos[1] > y + h && v.color[3] > 0.) {
                bounds[0] = bounds[0].min(v.pos[1]);
                bounds[1] = bounds[1].max(v.pos[1]);
            }
            assert!(bounds[0] < bounds[1] && bounds[1] < bottom);
            assert!(((bounds[0] + bounds[1]) * 0.5 - center).abs() <= 2.5);
        }
    }
}

#[test]
fn game_ram_field_handles_enter_paste_cancel_and_auto_in_every_layout() {
    use valkyria_ui::modern_font::ModernFontAtlas;
    use valkyria_ui::overlay_ui::RamEditor;
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    for (width, height) in [(640,480), (854,480), (1920,1080)] {
        for (native,glass) in [(false,true), (false,false), (true,false)] {
            let mut rt = OverlayRuntime::default();
            rt.store.prefs.native_menu = native;
            rt.store.prefs.glass_menu = glass;
            rt.ram = Some(RamEditor::default());
            rt.ram.as_mut().unwrap().applied("4".into());
            rt.open_menu();
            rt.page = OverlayPage::Preferences;
            let mut ui = OverlayUiState::default();
            let res = ScaledResolution::new(width,height,0,false);
            let draw = |rt: &mut OverlayRuntime, ui: &mut OverlayUiState| {
                build_overlay_full_batches(rt,ui,&OverlayTelemetry::default(),res,0.,0.,Some(&font));
                assert!(ui.max_scroll_y < 1.);
            };
            let press = |rt: &mut OverlayRuntime, ui: &OverlayUiState, pick: fn(&HitAction) -> bool| {
                let r = ui.hits.iter().find(|r| pick(&r.action)).unwrap();
                assert!(r.x >= 0. && r.y >= 0. && r.x+r.w <= width as f32 && r.y+r.h <= height as f32);
                handle_overlay_input(rt,ui,&OverlayInput {
                    left_pressed:true, mouse_x:r.x+r.w*0.5, mouse_y:r.y+r.h*0.5,
                    ..Default::default()
                },"").ram_limit
            };
            draw(&mut rt,&mut ui);
            assert!(press(&mut rt,&ui,|a|matches!(a,HitAction::RamEdit)).is_none());
            let submitted = handle_overlay_input(&mut rt,&ui,&OverlayInput {
                typed_chars:&['6',',','5'], enter_pressed:true, ..Default::default()
            },"");
            assert_eq!(submitted.ram_limit.as_deref(),Some("6.5"));
            rt.ram.as_mut().unwrap().applied("6.5".into());
            press(&mut rt,&ui,|a|matches!(a,HitAction::RamEdit));
            handle_overlay_input(&mut rt,&ui,&OverlayInput {paste_text:Some(" 8 "),..Default::default()},"");
            draw(&mut rt,&mut ui);
            assert_eq!(press(&mut rt,&ui,|a|matches!(a,HitAction::RamApply)).as_deref(),Some("8"));
            handle_overlay_input(&mut rt,&ui,&OverlayInput {escape_pressed:true,..Default::default()},"");
            assert_eq!(rt.mode,OverlayMode::Menu);
            assert_eq!(rt.ram.as_ref().unwrap().current,"6.5");
            assert_eq!(press(&mut rt,&ui,|a|matches!(a,HitAction::RamAuto)).as_deref(),Some(""));
            assert!(!rt.dirty_save);
        }
    }
}

#[test]
fn editor_quick_scale_tracks_limits_and_respects_lock_and_stretch() {
    let (mut rt, mut ui, res) = editor();
    let id = ModId::Keystrokes;
    rt.store.profile_mut().get_mut(id).stretch = [1.4,0.75];
    click(&mut rt,&ui,|a|matches!(a,HitAction::EditorScale(ModId::Keystrokes,1)));
    assert_eq!(rt.store.profile().get(id).scale,1.05);
    draw(&mut rt,&mut ui,res);
    click(&mut rt,&ui,|a|matches!(a,HitAction::EditorScale(ModId::Keystrokes,-1)));
    assert_eq!(rt.store.profile().get(id).scale,1.);
    assert_eq!(rt.store.profile().get(id).stretch,[1.4,0.75]);
    for (scale, direction) in [(0.4,-1), (4.,1)] {
        rt.store.profile_mut().get_mut(id).scale=scale;
        draw(&mut rt,&mut ui,res);
        assert!(!ui.hits.iter().any(|r| matches!(r.action, HitAction::EditorScale(_,dir) if dir==direction)));
    }
    click(&mut rt,&ui,|a|matches!(a,HitAction::EditorToolLock(_)));
    draw(&mut rt,&mut ui,res);
    assert!(!ui.hits.iter().any(|r| matches!(r.action, HitAction::EditorScale(..)|HitAction::ResizeHud(..))));
    click(&mut rt,&ui,|a|matches!(a,HitAction::EditorToolLock(_)));
    assert!(!rt.store.profile().get(id).locked);
}

#[test]
fn editor_actions_fit_near_screen_edges_without_overlapping() {
    use valkyria_ui::modern_font::ModernFontAtlas;
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt=OverlayRuntime::default();
    let mut ui=OverlayUiState::default();
    rt.enter_editor();
    rt.editing_selected=Some(ModId::ItemCounter);
    for (w,h) in [(640,360),(854,480),(1280,720),(1920,1080),(2560,1440)] {
        let res=ScaledResolution::new(w,h,0,false);
        for scale in [70,100,150] {
            rt.store.prefs.interface_scale=scale;
            for (x,y) in [(0.,0.),(1.,1.),(0.45,0.),(0.4,0.45),(0.85,0.9)] {
                let cfg=rt.store.profile_mut().get_mut(ModId::ItemCounter);
                cfg.enabled=true;
                cfg.scale=3.97;
                cfg.hud.counter_items=vec![388];
                cfg.x=x;
                cfg.y=y;
                build_overlay_full_batches(&mut rt,&mut ui,&OverlayTelemetry::default(),res,0.,0.,Some(&font));
                let controls:Vec<_>=ui.hits.iter().filter(|hit| !matches!(hit.action,
                    HitAction::ModalConsume | HitAction::ResizeHud(..))).collect();
                assert_eq!(controls.len(),13);
                for (i,a) in controls.iter().enumerate() {
                    assert!(a.x>=0. && a.y>=0. && a.x+a.w<=w as f32+0.1 && a.y+a.h<=h as f32+0.1,"{a:?}");
                    for b in &controls[i+1..] {
                        assert!(a.x+a.w<=b.x+0.1 || b.x+b.w<=a.x+0.1 || a.y+a.h<=b.y+0.1 || b.y+b.h<=a.y+0.1,
                            "{w}x{h}: {a:?} overlaps {b:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn editor_counter_centers_icon_and_count_without_resizing() {
    use valkyria_ui::{ScreenTexture, SlotItem, overlay_ui::build_overlay_hud_batches};
    let mut rt = OverlayRuntime::default();
    rt.enter_editor();
    for id in ModId::ALL {
        let cfg = rt.store.profile_mut().get_mut(id);
        cfg.enabled = id == ModId::ItemCounter;
        if cfg.enabled {
            cfg.scale = 3.97;
            cfg.hud.counter_items = vec![388];
            cfg.style.text_shadow = false;
            cfg.style.modern_font = false;
        }
    }
    let mut tel = OverlayTelemetry::default();
    rt.populate_counter_icons(&mut tel, |id| SlotItem {
        item_id: id as u16, count: 1, uv: Some([0.,0.,1.,1.]), ..Default::default()
    });
    assert_eq!(tel.counter_icons.len(),1);
    let res = ScaledResolution::new(1920,1080,2,false);
    let mut last = None;
    for count in [0,1,64,1000,65535] {
        tel.resource_counts[0]=count;
        let batches=build_overlay_hud_batches(&mut rt,&tel,res,None);
        let rect=rt.hud_rects[0];
        assert_eq!(*last.get_or_insert(rect),rect);
        let (_,x,_,w,_)=rect;
        let mut left = x+w;
        let mut right = x;
        for (tex,batch) in &batches.batches {
            if matches!(tex,ScreenTexture::ItemAtlas|ScreenTexture::FontAscii) {
                for vertex in &batch.vertices {
                    left=left.min(vertex.pos[0]);
                    right=right.max(vertex.pos[0]);
                }
            }
        }
        assert!(left < right && left >= x && right <= x+w);
        assert!(((left+right-w)*0.5-x).abs() <= 5., "count {count}: {left}..{right}, panel {x} + {w}");
    }
}

#[test]
fn all_mod_switches_toggle_in_isolation_and_round_trip() {
    use valkyria_ui::modern_font::ModernFontAtlas;
    use valkyria_ui::overlay_state::OverlayStore;
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    rt.open_menu();
    rt.store.prefs.native_menu = false;
    for (width, height) in [(854, 480), (1920, 1080)] {
        let res = ScaledResolution::new(width, height, 2, false);
        for id in ModId::ALL {
            rt.active_mod_settings = Some(id);
            let before = ModId::ALL.map(|m| rt.store.profile().get(m).enabled);
            for toggled in [true, false] {
                let tel = OverlayTelemetry { elapsed_secs: 2., ..Default::default() };
                build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
                click(&mut rt, &ui, |action| matches!(action, HitAction::ToggleMod(m) if *m == id));
                let mut expected = before;
                expected[id as usize] ^= toggled;
                assert_eq!(
                    ModId::ALL.map(|m| rt.store.profile().get(m).enabled), expected,
                    "{id:?} switch at {width}x{height}"
                );
                let saved = serde_json::to_vec(&rt.store).unwrap();
                let mut loaded: OverlayStore = serde_json::from_slice(&saved).unwrap();
                loaded.sanitize();
                assert_eq!(ModId::ALL.map(|m| loaded.profile().get(m).enabled), expected);
            }
        }
    }
}
