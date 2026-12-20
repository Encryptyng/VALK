use super::*;
use crate::overlay_state::OverlayStore;

#[test]
fn modern_blur_group_uses_live_controls_in_both_fonts() {
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    for (width, height) in [(854, 480), (1280, 720), (2560, 1385)] {
        for pixel in [false, true] {
            let mut rt = OverlayRuntime::default();
            rt.open_menu();
            rt.active_mod_settings = Some(ModId::MotionBlur);
            rt.store.prefs.overlay_pixel_text = pixel;
            let mut ui = OverlayUiState::default();
            let tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
            let res = ScaledResolution::new(width, height, 2, false);
            build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
            let hit = ui.hits.iter().find(|r| matches!(r.action, HitAction::ToggleMod(ModId::MotionBlur))).unwrap();
            let click = |rt: &mut OverlayRuntime, x, y| {
                let inp = OverlayInput { left_pressed: true, mouse_x: x, mouse_y: y, ..Default::default() };
                handle_overlay_input(rt, &ui, &inp, "");
            };
            let before = rt.store.profile().get(ModId::MotionBlur).enabled;
            click(&mut rt, hit.x + hit.w * 0.5, hit.y + hit.h * 0.5);
            assert_ne!(rt.store.profile().get(ModId::MotionBlur).enabled, before);
            let (slider, x0, x1) = ui.hits.iter().find_map(|r| match r.action {
                HitAction::DragSlider(ModId::MotionBlur, SliderTarget::EffectStrength, x0, x1) => Some((r, x0, x1)),
                _ => None,
            }).unwrap();
            assert!(hit.y + hit.h <= slider.y);
            click(&mut rt, x0 + (x1 - x0) * 0.75, slider.y + slider.h * 0.5);
            assert_eq!(rt.store.profile().get(ModId::MotionBlur).effects.strength, 75);
            assert_eq!(ui.max_scroll_y, 0.);
        }
    }
}

#[test]
fn modern_bitmap_labels_preserve_mod_geometry_and_icon_atlas() {
    use crate::modern_font::{ModernFontAtlas, PINNED_MODERN_FONT_ATLAS_KEY};
    use crate::overlay_state::MenuStyle;
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt = OverlayRuntime::default();
    rt.store.prefs.tabbed_menu = true; // Original tabbed layout.
    rt.open_menu();
    let res = ScaledResolution::new(1280, 720, 2, false);
    let tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
    let mut ui = OverlayUiState::default();
    let mut geometry = None;
    for (style, pixel) in [(MenuStyle::Modern, false), (MenuStyle::Modern, true), (MenuStyle::Minecraft, true)] {
        rt.store.prefs.menu_style = style;
        rt.store.prefs.overlay_pixel_text = pixel;
        let batches = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
        assert!(batches.batches.iter().all(|(tex, _)| *tex != ScreenTexture::ValkLogo));
        let mods = ui.hits.iter().find(|hit| matches!(hit.action, HitAction::NavPage(OverlayPage::Mods))).unwrap();
        let all = ui.hits.iter().find(|hit| matches!(hit.action, HitAction::SelectCategory(ModCategory::All))).unwrap();
        assert_eq!((mods.y, mods.h), (all.y, all.h));
        let editor = ui.hits.iter().find(|hit| matches!(hit.action, HitAction::EnterEditor)).unwrap();
        assert_eq!(editor.y, ui.scroll_area.unwrap()[1]);
        let cards: Vec<_> = ui.hits.iter().filter(|h| matches!(h.action, HitAction::OpenModSettings(_) | HitAction::ToggleMod(_)))
            .map(|h| [h.x, h.y, h.w, h.h]).collect();
        if let Some(expected) = &geometry { assert_eq!(expected, &cards); }
        geometry = Some(cards);
        if style == MenuStyle::Modern {
            assert!(batches.batches.iter().any(|(tex,_)| matches!(tex,ScreenTexture::DynamicUiIcon(PINNED_MODERN_FONT_ATLAS_KEY))));
            assert_eq!(batches.batches.iter().any(|(tex,_)| matches!(tex,ScreenTexture::FontAscii)), pixel);
        }
    }
}

#[test]
fn search_expands_from_icon_and_collapses_without_covering_tabs() {
    let mut rt = OverlayRuntime::default();
    rt.store.prefs.tabbed_menu = true; // Original tabbed layout.
    rt.open_menu();
    let mut ui = OverlayUiState::default();
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let res = ScaledResolution::new(1280, 720, 2, false);
    let draw = |rt: &mut OverlayRuntime, ui: &mut OverlayUiState, elapsed_secs| {
        let tel = OverlayTelemetry { elapsed_secs, ..Default::default() };
        build_overlay_full_batches(rt, ui, &tel, res, 0., 0., Some(&font));
        let search = ui.hits.iter().find(|h| matches!(h.action, HitAction::FocusSearch)).unwrap();
        let exit = ui.hits.iter().find(|h| matches!(h.action, HitAction::CloseMenu)).unwrap();
        assert!(search.x + search.w < exit.x);
        assert!(ui.hits.iter().filter(|h| matches!(h.action, HitAction::SelectCategory(_)))
            .all(|h| h.x + h.w < search.x));
        search.clone()
    };
    let icon = draw(&mut rt, &mut ui, 1.);
    assert_eq!(icon.w, icon.h);
    let click = OverlayInput {
        left_pressed: true,
        mouse_x: icon.x + icon.w * 0.5,
        mouse_y: icon.y + icon.h * 0.5,
        ..Default::default()
    };
    handle_overlay_input(&mut rt, &ui, &click, "");
    assert!(rt.search_focused);
    let focused = draw(&mut rt, &mut ui, 1.1);
    assert!(focused.w > 4. * icon.w);
    let typed = OverlayInput { typed_chars: &['z', 'o', 'o', 'm'], ..Default::default() };
    handle_overlay_input(&mut rt, &ui, &typed, "");
    draw(&mut rt, &mut ui, 1.2);
    assert!(ui.hits.iter().any(|h| matches!(h.action, HitAction::ClearSearch)));
    assert!(ui.hits.iter().any(|h| matches!(h.action, HitAction::OpenModSettings(ModId::Zoom))));
    handle_overlay_input(&mut rt, &ui, &OverlayInput { escape_pressed: true, ..Default::default() }, "");
    for i in 1..=8 {
        draw(&mut rt, &mut ui, 1.2 + i as f64 * 0.1);
    }
    let collapsed = draw(&mut rt, &mut ui, 2.1);
    assert!((collapsed.w - icon.w).abs() < 0.01);
    assert!(rt.search_query.is_empty() && !rt.search_focused);
    let shortcut = OverlayInput { ctrl_down: true, last_pressed_key: Some("KeyK"), ..Default::default() };
    handle_overlay_input(&mut rt, &ui, &shortcut, "");
    assert!(rt.search_focused);
}

#[test]
fn both_layouts_respect_the_viewport_and_keep_twelve_cards() {
    use crate::overlay_state::{MenuStyle, INTERFACE_SCALES};
    for (w, h) in [(640, 480), (960, 540), (1280, 720), (2560, 1385), (3440, 1440)] {
        let res = ScaledResolution::new(w, h, 2, false);
        for scale in INTERFACE_SCALES {
            let mut original = None;
            for style in [MenuStyle::Minecraft, MenuStyle::Modern] {
                let mut rt = OverlayRuntime::default();
                rt.store.prefs.menu_style = style;
                rt.store.prefs.interface_scale = scale;
                rt.open_menu();
                let mut ui = OverlayUiState::default();
                let tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
                build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., None);
                let frame = ui.hits.iter().find(|r| matches!(r.action, HitAction::ModalConsume)).unwrap();
                assert!(frame.x >= 0. && frame.y >= 0.);
                assert!(frame.x + frame.w <= w as f32 && frame.y + frame.h <= h as f32);
                assert!((frame.x * 2. + frame.w - w as f32).abs() <= 1.01);
                let count = ui.hits.iter().filter(|hit| matches!(hit.action, HitAction::ToggleMod(_))).count();
                assert_eq!(count, 12);
                if let Some((width, height)) = original {
                    assert_eq!(frame.w, width);
                    assert_eq!(frame.h, height);
                }
                original = Some((frame.w, frame.h));
            }
        }
    }
}

#[test]
fn modern_grid_reveals_stars_on_hover_and_keeps_last_row_opaque() {
    use crate::modern_font::{PINNED_MODERN_FONT_ATLAS_KEY, Symbol};
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    let res = ScaledResolution::new(1280, 720, 2, false);
    rt.store.prefs.tabbed_menu = true; // Original tabbed layout.
    rt.open_menu();
    rt.store.prefs.favorites.insert(ModId::Cps);
    let symbol_opacity = |screen: &ScreenDrawBatches, symbol: Symbol| {
        let origins: Vec<_> = (10..=28).map(|size| {
            let [u,v,_,_] = symbol.at_size(size as f32);
            [u,v]
        }).collect();
        screen.batches.iter()
            .filter(|(texture, _)| matches!(texture, ScreenTexture::DynamicUiIcon(PINNED_MODERN_FONT_ATLAS_KEY)))
            .flat_map(|(_, list)| list.vertices.chunks_exact(4))
            .filter(|quad| origins.contains(&quad[0].uv))
            .map(|quad| quad[0].color[3])
            .fold(0., f32::max)
    };
    let mut tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
    let resting = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
    assert_eq!(symbol_opacity(&resting, Symbol::Star), 0.);
    assert_eq!(symbol_opacity(&resting, Symbol::StarFilled), 1.);
    let star = ui.hits.iter().find(|r| matches!(r.action, HitAction::ToggleFavorite(ModId::Fps))).unwrap();
    let mouse = [star.x + star.w / 2., star.y + star.h / 2.];
    tel.elapsed_secs += 0.1;
    let over = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, mouse[0], mouse[1], Some(&font));
    assert!(symbol_opacity(&over, Symbol::Star) > 0.9);
    rt.scroll_y = ui.max_scroll_y;
    let last = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
    assert_eq!(symbol_opacity(&last, Symbol::ItemCounter), 1.);
    let [_, y, _, h] = ui.scroll_area.unwrap();
    let bar = ui.hits.iter().find(|r| matches!(r.action, HitAction::ToggleMod(ModId::ItemCounter))).unwrap();
    assert!((bar.y + bar.h - y - h).abs() < 0.01);
}

#[test]
fn weather_reset_clears_its_persisted_toggle_and_keeps_other_bindings() {
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    let id = ModId::WeatherChanger;
    let slot = KeybindSlot::ModToggle(id);
    let other = KeybindSlot::ModToggle(ModId::Keystrokes);
    rt.open_menu();
    rt.active_mod_settings = Some(id);
    assert!(rt.set_keybind_value(other, "KeyV".into(), 0.));
    for while_capturing in [false, true] {
        assert!(rt.set_keybind_value(slot, "Space".into(), 0.));
        rt.store.profile_mut().get_mut(id).enabled = true;
        rt.capturing_keybind = while_capturing.then_some(slot);
        let res = ScaledResolution::new(1280, 720, 2, false);
        build_overlay_full_batches(&mut rt, &mut ui, &OverlayTelemetry::default(), res, 0., 0., None);
        let reset = ui.hits.iter().find(|r| matches!(r.action, HitAction::ResetMod(m) if m == id)).unwrap();
        let input = OverlayInput {
            left_pressed: true,
            mouse_x: reset.x + reset.w / 2.,
            mouse_y: reset.y + reset.h / 2.,
            ..Default::default()
        };
        rt.dirty_save = false;
        handle_overlay_input(&mut rt, &ui, &input, "");
        assert!(rt.dirty_save && rt.capturing_keybind.is_none());
        assert!(rt.keybind_value(slot).is_empty());
        assert!(!rt.store.keybinds.mod_toggles.contains_key(&id));
        assert_eq!(rt.keybind_value(other), "KeyV");
        let saved = serde_json::to_string(&rt.store).unwrap();
        let mut loaded = OverlayRuntime::new(serde_json::from_str(&saved).unwrap());
        loaded.handle_mod_shortcut("Space", "", 1.);
        assert!(loaded.store.profile().get(id).enabled);
    }
}

#[test]
fn grouped_keybinds_expose_all_mods_and_clip_scrolled_controls() {
    let mut rt = OverlayRuntime::default();
    rt.open_menu();
    rt.page = OverlayPage::Keybinds;
    let mut ui = OverlayUiState::default();
    let res = ScaledResolution::new(1280, 720, 2, false);
    let tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let draw = |rt: &mut OverlayRuntime, ui: &mut OverlayUiState| {
        build_overlay_full_batches(rt, ui, &tel, res, 0., 0., Some(&font));
    };
    let click = |rt: &mut OverlayRuntime, ui: &OverlayUiState, r: &HitRegion| {
        let input = OverlayInput {
            left_pressed: true,
            mouse_x: r.x + r.w * 0.5,
            mouse_y: r.y + r.h * 0.5,
            ..Default::default()
        };
        handle_overlay_input(rt, ui, &input, "");
    };
    draw(&mut rt, &mut ui);
    assert_eq!(ui.max_scroll_y, 0.);
    click(&mut rt, &ui, ui.hits.iter().find(|r| matches!(r.action, HitAction::ShowUnboundMods)).unwrap());
    assert!(rt.show_unbound_mods);
    let mut seen = std::collections::BTreeSet::new();
    loop {
        draw(&mut rt, &mut ui);
        let [_, top, _, height] = ui.scroll_area.unwrap();
        for r in &ui.hits {
            if let HitAction::StartRebind(KeybindSlot::ModToggle(id)) = r.action {
                assert!(r.y >= top && r.y + r.h <= top + height + 0.01);
                seen.insert(id);
            }
        }
        if rt.scroll_y >= ui.max_scroll_y {
            break;
        }
        rt.scroll_y = (rt.scroll_y + height * 0.8).min(ui.max_scroll_y);
    }
    assert_eq!(seen.len(), ModId::ALL.len());
    let last = KeybindSlot::ModToggle(ModId::ItemCounter);
    click(&mut rt, &ui, ui.hits.iter().find(|r| matches!(r.action, HitAction::StartRebind(slot) if slot == last)).unwrap());
    assert_eq!(rt.capturing_keybind, Some(last));
    handle_overlay_input(&mut rt, &ui, &OverlayInput { last_pressed_key: Some("KeyV"), ..Default::default() }, "");
    assert_eq!(rt.keybind_value(last), "KeyV");
    draw(&mut rt, &mut ui);
    click(&mut rt, &ui, ui.hits.iter().find(|r| matches!(r.action, HitAction::ResetKeybind(slot) if slot == last)).unwrap());
    assert!(rt.keybind_value(last).is_empty());
}

#[test]
fn mod_header_binds_cancels_clears_and_toggles_the_active_profile() {
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    let id = ModId::Keystrokes;
    let slot = KeybindSlot::ModToggle(id);
    rt.open_menu();
    rt.active_mod_settings = Some(id);
    let res = ScaledResolution::new(1280, 720, 2, false);
    let tel = OverlayTelemetry { elapsed_secs: 2., ..Default::default() };
    build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., None);
    let bind = ui.hits.iter().find(|r| matches!(r.action, HitAction::StartRebind(s) if s == slot)).unwrap();
    let click = OverlayInput {
        left_pressed: true,
        mouse_x: bind.x + bind.w / 2.,
        mouse_y: bind.y + bind.h / 2.,
        ..Default::default()
    };
    let enabled = rt.store.profile().get(id).enabled;
    handle_overlay_input(&mut rt, &ui, &click, "");
    assert_eq!(rt.capturing_keybind, Some(slot));
    handle_overlay_input(&mut rt, &ui, &OverlayInput { last_pressed_key: Some("KeyV"), ..Default::default() }, "");
    assert_eq!(rt.capturing_keybind, None);
    assert_eq!(rt.keybind_value(slot), "KeyV");
    rt.handle_mod_shortcut("KeyV", "", 2.);
    assert_eq!(rt.store.profile().get(id).enabled, enabled);
    handle_overlay_input(&mut rt, &ui, &click, "");
    handle_overlay_input(&mut rt, &ui, &OverlayInput { escape_pressed: true, ..Default::default() }, "");
    assert_eq!(rt.keybind_value(slot), "KeyV");
    assert_eq!(rt.active_mod_settings, Some(id));
    let saved = serde_json::to_string(&rt.store).unwrap();
    let mut rt = OverlayRuntime::new(serde_json::from_str(&saved).unwrap());
    assert_eq!(rt.keybind_value(slot), "KeyV");
    rt.handle_mod_shortcut("KeyV", "", 3.);
    assert_eq!(rt.store.profile().get(id).enabled, !enabled);
    assert!(rt.dirty_save);
    rt.handle_mod_shortcut("KeyV", "", 4.);
    assert_eq!(rt.store.profile().get(id).enabled, enabled);
    rt.open_menu();
    rt.active_mod_settings = Some(id);
    handle_overlay_input(&mut rt, &ui, &click, "");
    handle_overlay_input(&mut rt, &ui, &OverlayInput { backspace_pressed: true, ..Default::default() }, "");
    assert!(rt.store.keybinds.mod_toggles.is_empty());
    rt.close();
    rt.handle_mod_shortcut("KeyV", "", 5.);
    assert_eq!(rt.store.profile().get(id).enabled, enabled);
}

#[test]
fn mod_shortcuts_respect_server_rules_and_existing_binds() {
    let mut rt = OverlayRuntime::default();
    let slot = KeybindSlot::ModToggle(ModId::Freelook);
    assert!(!rt.set_keybind_value(slot, "ShiftRight".into(), 1.));
    assert!(!rt.set_keybind_value(slot, "KeyC".into(), 1.));
    assert!(rt.set_keybind_value(slot, "KeyV".into(), 1.));
    assert!(!rt.set_keybind_value(KeybindSlot::ModToggle(ModId::Zoom), "keyv".into(), 1.));
    assert!(!rt.set_keybind_value(KeybindSlot::OpenMenu, "KeyV".into(), 1.));
    let before = rt.store.profile().get(ModId::Freelook).enabled;
    rt.handle_mod_shortcut("KeyV", "mc.hypixel.net", 2.);
    assert_eq!(rt.store.profile().get(ModId::Freelook).enabled, before);
    rt.handle_mod_shortcut("KeyV", "localhost", 3.);
    assert_eq!(rt.store.profile().get(ModId::Freelook).enabled, !before);
}

#[test]
fn mod_headers_stay_above_the_scroll_clip_and_do_not_overlap() {
    let mut rt = OverlayRuntime::default();
    rt.open_menu();
    let tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
    let mut ui = OverlayUiState::default();
    for (w, h) in [(854, 480), (1280, 720), (2560, 1385)] {
        for id in ModId::ALL {
            rt.active_mod_settings = Some(id);
            rt.scroll_y = 68.;
            build_overlay_full_batches(&mut rt, &mut ui, &tel, ScaledResolution::new(w, h, 2, false), 0., 0., None);
            let mut controls: Vec<_> = ui.hits.iter().filter(|r| matches!(r.action,
                HitAction::BackToMods | HitAction::StartRebind(_) | HitAction::JumpToModInEditor(_) |
                HitAction::ResetMod(_) | HitAction::ToggleMod(_) | HitAction::CloseMenu
            )).collect();
            controls.sort_by(|a, b| a.x.total_cmp(&b.x));
            assert_eq!(controls.len(), 5 + usize::from(id.meta().is_hud), "{id:?}");
            assert!(controls.iter().all(|r| r.y + r.h <= ui.scroll_area.unwrap()[1]));
            for (i, a) in controls.iter().enumerate() {
                for b in &controls[i + 1..] {
                    assert!(a.x + a.w <= b.x || a.y + a.h <= b.y || b.y + b.h <= a.y, "{id:?}");
                }
            }
        }
    }
}

#[test]
fn modern_menu_animates_without_moving_card_hitboxes() {
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().expect("bundled Manrope");
    let mut rt = OverlayRuntime::default();
    rt.open_menu();
    let mut ui = OverlayUiState::default();
    let mut tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
    let res = ScaledResolution::new(1280, 720, 2, false);
    build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
    let card = |state: &OverlayUiState| {
        let r = state.hits.iter().find(|r| matches!(r.action, HitAction::OpenModSettings(ModId::Fps))).unwrap();
        [r.x, r.y, r.w, r.h]
    };
    let bounds = card(&ui);
    let [x, y, w, h] = bounds;
    for frame in 1..=16 {
        tel.elapsed_secs += 1. / 60.;
        let batches = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, x + w * 0.5, y + h * 0.5, Some(&font));
        assert_eq!(bounds, card(&ui));
        assert!(batches.batches.iter().all(|(_, list)| list.vertices.iter().all(|v| (0.0..=1.0).contains(&v.color[3]))));
        let preview_alpha = batches.batches.iter()
            .filter(|(texture, _)| matches!(texture, ScreenTexture::FontAscii))
            .flat_map(|(_, list)| &list.vertices)
            .filter(|v| v.pos[0] > x && v.pos[0] < x + w && v.pos[1] > y && v.pos[1] < y + h)
            .map(|v| v.color[3])
            .fold(0.0, f32::max);
        if frame == 1 {
            assert!(preview_alpha > 0. && preview_alpha < 1.);
        } else if frame == 16 {
            assert!(preview_alpha > 0.95);
        }
    }
}

#[test]
fn retired_styles_are_migrated_without_resetting_profiles() {
    use crate::overlay_state::MenuStyle;
    let legacy:OverlayStore=serde_json::from_str(r#"{"prefs":{"menu_style":"minecraft","interface_scale":85,"native_menu":true,"native_flat":true,"native_accent":2}}"#).unwrap();
    let mut rt=OverlayRuntime::new(legacy);
    rt.store.prefs.favorites.insert(ModId::Zoom);
    assert_eq!(rt.store.prefs.menu_style,MenuStyle::Modern);
    assert!(rt.store.prefs.native_menu);
    assert_eq!(rt.store.prefs.custom_accent,Some([188,159,255]));
    let saved=serde_json::to_string(&rt.store).unwrap();
    assert!(!saved.contains("native_flat"));
    let loaded=OverlayRuntime::new(serde_json::from_str(&saved).unwrap());
    assert_eq!(loaded.store.prefs.interface_scale,85);
    assert!(loaded.store.prefs.favorites.contains(&ModId::Zoom));
}

#[test]
fn both_menu_styles_keep_all_filters_above_the_grid() {
    use crate::overlay_state::MenuStyle;
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled();
    for style in [MenuStyle::Modern, MenuStyle::Minecraft] {
        for (w, h) in [(854, 480), (1280, 720), (2560, 1385)] {
            let mut rt = OverlayRuntime::default();
            rt.store.prefs.menu_style = style;
            rt.store.prefs.tabbed_menu = true; // Original tabbed layout.
            rt.open_menu();
            let mut ui = OverlayUiState::default();
            let tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
            let res = ScaledResolution::new(w, h, 2, false);
            build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., font.as_ref());
            let [x, y, width, _] = ui.scroll_area.unwrap();
            let chips: Vec<_> = ui.hits.iter().filter(|hit| matches!(hit.action, HitAction::SelectCategory(_))).collect();
            assert_eq!(chips.len(), ModCategory::ALL.len());
            let search = ui.hits.iter().find(|hit| matches!(hit.action, HitAction::FocusSearch)).unwrap();
            let last = chips.last().unwrap();
            assert!(last.x + last.w < search.x);
            assert!(search.w < width * 0.25);
            assert!(search.y >= last.y && search.y + search.h <= last.y + last.h);
            assert!(chips.iter().all(|hit| hit.y + hit.h <= y && hit.x >= x - 0.01 && hit.x + hit.w <= x + width + 0.01));
            for pair in chips.windows(2) {
                let gap = pair[1].x - (pair[0].x + pair[0].w);
                assert!(gap > 0.);
            }
        }
    }
}

#[test]
fn every_registered_mod_opens_a_settings_page() {
    let res = ScaledResolution::new(1920, 1080, 2, false);
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    rt.open_menu();
    rt.opened_at = Some(0.);
    for (index, id) in ModId::ALL.into_iter().enumerate() {
        assert_eq!(id as usize, index);
        assert_eq!(id.meta().id, id);
        assert!(!id.search_haystack().is_empty());
        rt.active_mod_settings = Some(id);
        let tel = OverlayTelemetry { elapsed_secs: 1. + index as f64, ..Default::default() };
        let screen = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., None);
        assert!(!screen.is_empty(), "{id:?}");
        assert!(ui.hits.iter().any(|r| matches!(r.action, HitAction::ResetMod(m) if m == id)), "{id:?}");
    }
}

#[test]
fn individual_reset_preserves_lock_and_global_reset_unlocks() {
    let mut rt = OverlayRuntime::default();
    let id = ModId::Fps;
    let mut output = OverlayActionOutput::default();
    let input = OverlayInput::default();
    let cfg = rt.store.profile_mut().get_mut(id);
    cfg.locked = true;
    cfg.scale = 2.;
    cfg.stretch = [1.5, 2.];
    cfg.x = 0.9;
    actions::apply(HitAction::EditorToolReset(id), &mut rt, &input, "", &mut output);
    let cfg = rt.store.profile().get(id);
    assert_eq!(cfg.stretch, [1.; 2]);
    assert_eq!(cfg.scale, 1.);
    assert_eq!([cfg.x, cfg.y], id.meta().default_pos);
    assert!(cfg.locked);
    actions::apply(HitAction::EditorResetLayout, &mut rt, &input, "", &mut output);
    assert!(!rt.store.profile().get(id).locked);
}

#[test]
fn key_capture_has_priority_over_clicks_and_escape() {
    let mut rt = OverlayRuntime::default();
    rt.open_menu();
    rt.capturing_keybind = Some(KeybindSlot::Zoom);
    let mut ui = OverlayUiState::default();
    ui.hits.push(HitRegion { x: 0., y: 0., w: 10., h: 10., action: HitAction::CloseMenu });
    let input = OverlayInput { escape_pressed: true, left_pressed: true, ..Default::default() };
    handle_overlay_input(&mut rt, &ui, &input, "");
    assert!(rt.capturing_keybind.is_none());
    assert!(rt.is_open());
    assert!(!rt.dirty_save);
}

#[test]
fn share_code_roundtrip_and_hypixel_freelook_block() {
    let mut rt = OverlayRuntime::new(OverlayStore::default());
    assert_eq!(rt.blocked_reason(ModId::Freelook, "mc.hypixel.net"), Some("hypixel.net"));
    assert_eq!(rt.blocked_reason(ModId::Freelook, "hypixel.net:25565"), Some("hypixel.net"));
    assert_eq!(rt.blocked_reason(ModId::Freelook, "play.example.com"), None);

    rt.store.profile_mut().get_mut(ModId::Fps).scale = 1.5;
    rt.store.profile_mut().get_mut(ModId::Crosshair).reticle.style = CrosshairStyle::Circle;
    let code = rt.export_active_profile_share_code().expect("encode share code");
    assert!(code.starts_with("HIL1:"));

    let mut rt2 = OverlayRuntime::new(OverlayStore::default());
    rt2.import_profile_share_code(&code, 1.0).expect("import share code");
    assert!((rt2.store.profile().get(ModId::Fps).scale - 1.5).abs() < 1e-4);
    assert_eq!(rt2.store.profile().get(ModId::Crosshair).reticle.style, CrosshairStyle::Circle);
}

#[test]
fn search_navigation_and_key_animation() {
    let mut rt = OverlayRuntime::default();
    rt.open_menu();
    rt.category = ModCategory::Pvp;
    let ui = OverlayUiState::default();
    handle_overlay_input(
        &mut rt,
        &ui,
        &OverlayInput { ctrl_down: true, last_pressed_key: Some("KeyK"), ..Default::default() },
        "",
    );
    assert!(rt.search_focused);
    assert!(rt.category == ModCategory::All);
    handle_overlay_input(
        &mut rt,
        &ui,
        &OverlayInput { typed_chars: &['c', 'p', 's'], enter_pressed: true, ..Default::default() },
        "",
    );
    assert_eq!(rt.active_mod_settings, Some(ModId::Cps));
    let mut t = OverlayTelemetry { elapsed_secs: 1.0, key_w: true, ..Default::default() };
    let press = rt.update_key_motion(&t);
    assert!(press > 0);
    t.key_w = false;
    t.elapsed_secs += 0.04;
    let fading = rt.update_key_motion(&t);
    assert!(fading > 0 && fading < press);
    t.elapsed_secs += 0.2;
    assert_eq!(rt.update_key_motion(&t), 0);
}

#[test]
fn animated_mod_grid_hitboxes_and_search_clear() {
    let mut rt = OverlayRuntime::default();
    rt.open_menu();
    rt.opened_at = Some(0.0);
    let mut ui = OverlayUiState::default();
    for (w, h) in [(960, 540), (1280, 720), (1920, 1080), (2560, 1440)] {
        let res = ScaledResolution::new(w, h, 0, false);
        for elapsed_secs in [0.09, 0.5] {
            let t = OverlayTelemetry { elapsed_secs, ..Default::default() };
            let batches = build_overlay_full_batches(&mut rt, &mut ui, &t, res, 0., 0., None);
            assert!(
                batches
                    .batches
                    .iter()
                    .all(|(_, list)| list.vertices.iter().all(|v| v.pos.iter().all(|n| n.is_finite())))
            );
            let hit = ui.hits.iter().find(|r| matches!(r.action, HitAction::ToggleMod(ModId::Keystrokes))).unwrap();
            assert!(hit.w > 0. && hit.h > 0. && hit.x >= 0. && hit.y >= 0.);
            if elapsed_secs > 0.4 {
                assert!(ui.max_scroll_y > 0. && rt.scroll_y == 0.);
            }
        }
    }
    rt.search_query = "long query".repeat(4);
    rt.search_focused = true;
    build_overlay_full_batches(
        &mut rt,
        &mut ui,
        &OverlayTelemetry::default(),
        ScaledResolution::new(1280, 720, 0, false),
        0.,
        0.,
        None,
    );
    let hit = ui.hits.iter().find(|r| matches!(r.action, HitAction::ClearSearch)).unwrap();
    handle_overlay_input(
        &mut rt,
        &ui,
        &OverlayInput { mouse_x: hit.x + 4., mouse_y: hit.y + 4., left_pressed: true, ..Default::default() },
        "",
    );
    assert!(rt.search_query.is_empty() && rt.search_focused);
}

#[test]
fn mod_cards_keep_star_toggle_and_settings_separate() {
    for (w, h) in [(960, 540), (1280, 720), (2560, 1385)] {
        let mut rt = OverlayRuntime::default();
        rt.open_menu();
        let mut ui = OverlayUiState::default();
        let res = ScaledResolution::new(w, h, 2, false);
        let mut tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
        build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., None);
        let [_, top, _, height] = ui.scroll_area.unwrap();
        let bars = ui.hits.iter().filter(|hit| matches!(hit.action, HitAction::ToggleMod(_)));
        assert_eq!(bars.clone().count(), 12);
        assert!(bars.clone().all(|hit| hit.y >= top && hit.y + hit.h <= top + height + 0.01));
        let click = |rt: &mut OverlayRuntime, ui: &OverlayUiState, hit: &HitRegion| {
            handle_overlay_input(
                rt,
                ui,
                &OverlayInput {
                    mouse_x: hit.x + hit.w * 0.5,
                    mouse_y: hit.y + hit.h * 0.5,
                    left_pressed: true,
                    ..Default::default()
                },
                "",
            );
        };
        let id = ModId::Keystrokes;
        let enabled = rt.store.profile().get(id).enabled;
        let star = ui.hits.iter().find(|r| matches!(r.action, HitAction::ToggleFavorite(m) if m == id)).unwrap();
        click(&mut rt, &ui, star);
        assert!(rt.store.prefs.favorites.contains(&id));
        assert_eq!(rt.store.profile().get(id).enabled, enabled);
        click(&mut rt, &ui, bars.clone().next().unwrap());
        assert_ne!(rt.store.profile().get(id).enabled, enabled);
        assert!(rt.active_mod_settings.is_none());
        let favorites =
            ui.hits.iter().find(|r| matches!(r.action, HitAction::SelectCategory(ModCategory::Favorites))).unwrap();
        click(&mut rt, &ui, favorites);
        tel.elapsed_secs += 0.025;
        build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., None);
        let mut previews = ui.hits.iter().filter(|r| matches!(r.action, HitAction::OpenModSettings(_)));
        click(&mut rt, &ui, previews.next().unwrap());
        assert!(previews.next().is_none());
        assert_eq!(rt.active_mod_settings, Some(id));
    }
}

#[test]
fn overlay_menu_and_hud_editor_produce_valid_draw_batches() {
    let mut rt = OverlayRuntime::new(OverlayStore::default());
    let mut ui = OverlayUiState::default();
    let res = ScaledResolution::new(1920, 1080, 0, false);
    let tel = OverlayTelemetry {
        fps: 12_450.0,
        pos_x: 128.5,
        pos_y: 71.0,
        pos_z: -342.5,
        yaw_deg: 180.0,
        ping_ms: 23,
        server_host: "mc.hypixel.net".to_owned(),
        username: "ValkyriaRust".to_owned(),
        ..Default::default()
    };

    let hud = build_overlay_hud_batches(&mut rt, &tel, res, None);
    assert!(!hud.batches.is_empty());
    assert!(!rt.hud_rects.is_empty());

    rt.open_menu();
    let menu = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 960.0, 540.0, None);
    assert!(!menu.batches.is_empty());
    assert!(!ui.hits.is_empty());

    rt.enter_editor();
    let ed = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 960.0, 540.0, None);
    assert!(!ed.batches.is_empty());
}

#[test]
fn glass_switch_in_modern_preferences_persists_without_changing_text_or_blur() {
    let store: OverlayStore = serde_json::from_str(r#"{"prefs":{"minecraft_text":true,"dim_backdrop":false}}"#).unwrap();
    let mut rt = OverlayRuntime::new(store);
    assert!(rt.store.prefs.glass_menu);
    rt.open_menu();
    rt.page = OverlayPage::Preferences;
    let mut ui = OverlayUiState::default();
    let res = ScaledResolution::new(960, 540, 2, false);
    let tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
    build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., None);
    let hit = ui.hits.iter().find(|h| matches!(h.action, HitAction::Native(NativeAction::Catalog(false)))).unwrap();
    let label = ui.hits.iter().find(|h| matches!(h.action, HitAction::TogglePref(PrefField::NativePreview))).unwrap();
    assert!(hit.y > label.y + label.h);
    handle_overlay_input(&mut rt, &ui, &OverlayInput {
        mouse_x: hit.x + hit.w * 0.5,
        mouse_y: hit.y + hit.h * 0.5,
        left_pressed: true,
        ..Default::default()
    }, "");
    assert!(rt.dirty_save);
    let saved: OverlayStore = serde_json::from_slice(&serde_json::to_vec(&rt.store).unwrap()).unwrap();
    assert!(!saved.prefs.glass_menu && saved.prefs.minecraft_text && !saved.prefs.dim_backdrop);
    let mut prefs = saved.prefs;
    prefs.glass_menu = true;
    prefs.menu_style = crate::overlay_state::MenuStyle::Minecraft;
    assert!(!Canvas::overlay(None, &prefs).glass);
}


#[test]
fn native_all_mods_render_and_allow_settings_at_each_size() {
    use crate::overlay_state::OverlayPrefs;
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt = OverlayRuntime::default();
    rt.open_menu();
    rt.store.prefs.native_menu = true;
    rt.store.prefs.minecraft_text = true;
    let tel = OverlayTelemetry {
        elapsed_secs: 3.,
        server_host: "mc.hypixel.net".into(),
        ..Default::default()
    };
    let mut ui = OverlayUiState::default();
    for sidebar in [crate::overlay_state::SidebarLayout::Compact,crate::overlay_state::SidebarLayout::Wide,crate::overlay_state::SidebarLayout::Icons] {
        rt.store.prefs.sidebar_layout=sidebar;
        for (w, h) in [(640, 480), (1280, 720), (3440, 1440)] {
            let res = ScaledResolution::new(w, h, 2, false);
            for id in ModId::ALL {
                rt.native_selected = id;
                rt.keyboard_mod = Some(id);
                let out = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
                let expect_preview = id.meta().is_hud || id == ModId::Crosshair;
                assert_eq!(native_preview_scene(&rt).is_some(), expect_preview, "{id:?}");
                assert_eq!(
                    out.batches.iter().any(|(tex, _)| matches!(tex,
                        ScreenTexture::DynamicUiIcon(key) if NATIVE_SCENES.contains(key))),
                    expect_preview, "{id:?}"
                );
                assert_eq!(ui.hits.iter().any(|h| matches!(h.action,
                    HitAction::Native(NativeAction::Next))), expect_preview, "{id:?}");
                assert_eq!(ui.hits.iter().any(|h| matches!(h.action,
                    HitAction::TogglePref(PrefField::NativePreview))), expect_preview, "{id:?}");
                assert!(out.batches.iter().all(|(_, list)| {
                    list.vertices
                        .iter()
                        .all(|v| v.pos.iter().all(|x| x.is_finite()))
                }));
                assert!(
                    ui.hits.iter().any(
                        |a| matches!(a.action,HitAction::Native(NativeAction::Choose(m)) if m==id)
                    ),
                    "{id:?}"
                );
                assert!(
                    ui.hits
                        .iter()
                        .any(|a| matches!(a.action,HitAction::OpenModSettings(m) if m==id))
                );
                assert!(ui.hits.iter().all(|a| a.x >= -0.01
                    && a.y >= -0.01
                    && a.x + a.w <= w as f32 + 0.1
                    && a.y + a.h <= h as f32 + 0.1));
                rt.active_mod_settings = Some(id);
                rt.scroll_y = 0.;
                build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
                assert!(
                    ui.hits
                        .iter()
                        .any(|a| matches!(a.action,HitAction::ResetMod(m) if m==id))
                );
                rt.active_mod_settings = None;
            }
        }
    }
    let old: OverlayPrefs = serde_json::from_str(r#"{"glass_menu":true}"#).unwrap();
    assert!(!old.native_menu && old.glass_menu && old.native_preview);
}

#[test]
fn native_switches_use_persistent_controls_without_changing_the_previous_style() {
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let res = ScaledResolution::new(1280, 720, 2, false);
    rt.open_menu();
    rt.page = OverlayPage::Preferences;
    let click = |rt: &mut OverlayRuntime, ui: &mut OverlayUiState, find: fn(&HitAction) -> bool| {
        build_overlay_full_batches(
            rt,
            ui,
            &OverlayTelemetry::default(),
            res,
            0.,
            0.,
            Some(&font),
        );
        let hit = ui.hits.iter().find(|h| find(&h.action)).unwrap();
        handle_overlay_input(
            rt,
            ui,
            &OverlayInput {
                left_pressed: true,
                mouse_x: hit.x + hit.w * 0.5,
                mouse_y: hit.y + hit.h * 0.5,
                ..Default::default()
            },
            "",
        );
    };
    click(&mut rt, &mut ui, |a| {
        matches!(a, HitAction::Native(NativeAction::SoftFlat))
    });
    assert!(rt.store.prefs.native_menu);
    assert_eq!(rt.page,OverlayPage::Preferences);
    click(&mut rt, &mut ui, |a| matches!(a,HitAction::NavPage(OverlayPage::Mods)));
    click(&mut rt, &mut ui, |a| {
        matches!(a, HitAction::Native(NativeAction::Next))
    });
    click(&mut rt, &mut ui, |a| {
        matches!(a, HitAction::TogglePref(PrefField::NativePreview))
    });
    let saved: OverlayStore =
        serde_json::from_slice(&serde_json::to_vec(&rt.store).unwrap()).unwrap();
    assert!(!saved.prefs.native_preview);
    assert_eq!(native_preview_scene(&rt), None);
    click(&mut rt, &mut ui, |a| {
        matches!(a, HitAction::TogglePref(PrefField::NativePreview))
    });
    assert!(!ui.hits.iter().any(|h| matches!(h.action, HitAction::Native(NativeAction::Next))));
    assert_eq!(native_preview_scene(&rt), Some(1));
    assert_eq!(rt.store.prefs.native_scene, 1);
    click(&mut rt, &mut ui, |a| {
        matches!(a, HitAction::ToggleFavorite(ModId::Cps))
    });
    assert!(rt.store.prefs.favorites.contains(&ModId::Cps));
    click(&mut rt, &mut ui, |a| {
        matches!(a, HitAction::Native(NativeAction::Choose(ModId::Cps)))
    });
    assert_eq!(rt.native_selected, ModId::Cps);
    rt.page=OverlayPage::Mods;
    click(&mut rt, &mut ui, |a| {
        matches!(a, HitAction::OpenModSettings(ModId::Cps))
    });
    assert_eq!(rt.active_mod_settings, Some(ModId::Cps));
    let saved: OverlayStore =
        serde_json::from_slice(&serde_json::to_vec(&rt.store).unwrap()).unwrap();
    assert!(saved.prefs.native_menu && saved.prefs.glass_menu);
    assert_eq!(saved.prefs.native_scene, 1);
    rt.active_mod_settings=None;
    rt.page=OverlayPage::Preferences;
    click(&mut rt,&mut ui,|a|matches!(a,HitAction::SetAccent(2)));
    assert_eq!(rt.store.prefs.accent_idx,2);
    let pinned = rt.store.prefs.native_pin;
    click(&mut rt, &mut ui, |a| {
        matches!(a, HitAction::TogglePref(PrefField::NativePin))
    });
    assert_ne!(rt.store.prefs.native_pin, pinned);
    click(&mut rt, &mut ui, |a| {
        matches!(a, HitAction::Native(NativeAction::Catalog(true)))
    });
    assert!(!rt.store.prefs.native_menu && rt.store.prefs.glass_menu);
}

#[test]
fn native_particle_settings_edit_the_active_profile_without_preview() {
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    rt.open_menu();
    rt.store.prefs.native_menu = true;
    rt.native_selected = ModId::Particles;
    let res = ScaledResolution::new(1179, 709, 2, false);
    let click = |rt: &mut OverlayRuntime, ui: &mut OverlayUiState, find: fn(&HitAction) -> bool| {
        build_overlay_full_batches(rt, ui, &OverlayTelemetry::default(), res, 0., 0., Some(&font));
        assert_eq!(native_preview_scene(rt), None);
        let hit = ui.hits.iter().find(|h| find(&h.action)).unwrap();
        handle_overlay_input(rt, ui, &OverlayInput {
            left_pressed: true,
            mouse_x: hit.x + hit.w * 0.5,
            mouse_y: hit.y + hit.h * 0.5,
            ..Default::default()
        }, "");
    };
    let tint = rt.store.profile().get(ModId::Particles).effects.tint_particles;
    click(&mut rt, &mut ui, |a| matches!(a,
        HitAction::ToggleField(ModId::Particles, BoolField::TintParticles)));
    click(&mut rt, &mut ui, |a| matches!(a,
        HitAction::PickColor(ModId::Particles, ColorField::Effect, [123, 228, 193])));
    click(&mut rt, &mut ui, |a| matches!(a,
        HitAction::DragSlider(ModId::Particles, SliderTarget::ParticleScale, _, _)));
    let effects = &rt.store.profile().get(ModId::Particles).effects;
    assert_ne!(effects.tint_particles, tint);
    assert_eq!(effects.color, [123, 228, 193]);
    // The midpoint falls between two 5% slider steps.
    assert!(matches!(effects.particle_scale, 110 | 115));
}

#[test]
fn switching_styles_preserves_window_and_uses_the_matching_sidebar() {
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let tel = OverlayTelemetry { elapsed_secs: 5., ..Default::default() };
    let rect = |h: &HitRegion| [h.x, h.y, h.w, h.h];
    for (width, height) in [(640,480), (1179,709), (1736,841), (3440,1440)] {
        for &scale in crate::overlay_state::INTERFACE_SCALES.iter() {
            let res = ScaledResolution::new(width, height, 2, false);
            let mut rt = OverlayRuntime::default();
            let mut ui = OverlayUiState::default();
            rt.open_menu();
            rt.page = OverlayPage::Preferences;
            rt.store.prefs.interface_scale = scale;
            rt.store.prefs.glass_opacity = 76;
            rt.store.prefs.favorites.insert(ModId::Zoom);
            let mut baseline = None;
            for index in [1,2,0,1] {
                build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
                let common: Vec<_> = ui.hits.iter().filter(|h| matches!(h.action,
                    HitAction::ModalConsume
                    | HitAction::Native(NativeAction::SoftFlat | NativeAction::Catalog(_))
                )).map(rect).collect();
                assert_eq!(common.len(), 4);
                let [left, top, w, h] = common[0];
                let buttons = &common[1..];
                let blur = ui.hits.iter().find(|r| matches!(r.action,
                    HitAction::TogglePref(PrefField::DimBackdrop))).unwrap();
                assert!(blur.y > top + 0.8*h && blur.x + blur.w < buttons[0][0]);
                assert!(buttons.iter().all(|[x,y,bw,bh]| {
                    *y > top + 0.8*h && x + bw <= left + w && y + bh <= top + h
                }));
                assert!(buttons.windows(2).all(|pair|pair[0][0]+pair[0][2] <= pair[1][0]));
                let opacity=ui.hits.iter().find(|r| matches!(r.action,HitAction::GlassOpacity));
                assert_eq!(opacity.is_some(),rt.store.prefs.catalog_layout() && rt.store.prefs.glass_menu);
                if let Some(slider)=opacity {
                    assert!(slider.x > blur.x+blur.w && slider.w>0.);
                    assert!(slider.x+slider.w < buttons[0][0]);
                    assert!(slider.y>=blur.y && slider.y+slider.h<=blur.y+blur.h);
                }
                let last=ui.hits.iter().find(|r|matches!(r.action,
                    HitAction::TogglePref(PrefField::ShowHintPill))).unwrap();
                assert!(last.y+last.h < blur.y, "overlap at {width} {height} {scale}");
                assert!(ui.max_scroll_y < 1.);
                if let Some(ref previous) = baseline {
                    let before: &Vec<[f32;4]> = previous;
                    for (a,b) in before.iter().flatten().zip(common.iter().flatten()) {
                        assert!((a-b).abs()<0.01, "{width} {height} {scale} {a} {b}");
                    }
                } else {
                    baseline = Some(common);
                }
                let hit=ui.hits.iter().filter(|h|matches!(h.action,
                    HitAction::Native(NativeAction::SoftFlat | NativeAction::Catalog(_))
                )).nth(index).unwrap();
                handle_overlay_input(&mut rt,&ui,&OverlayInput{
                    left_pressed:true, mouse_x:hit.x+hit.w*0.5, mouse_y:hit.y+hit.h*0.5,
                    ..Default::default()
                },"");
                assert_eq!(rt.store.prefs.native_menu,index>=2);
                assert_eq!(rt.store.prefs.blur_menu_backdrop(),index==0);
                assert_eq!(rt.page,OverlayPage::Preferences);
                assert_eq!(rt.store.prefs.glass_opacity,76);
                assert!(rt.store.prefs.favorites.contains(&ModId::Zoom));
            }
            rt.page=OverlayPage::Mods;
            for list in [false,true] {
                rt.store.prefs.catalog_list=list;
                for glass in [true,false] {
                    rt.store.prefs.glass_menu=glass;
                    build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
                    assert!(!ui.hits.iter().any(|h|matches!(h.action,
                        HitAction::GlassOpacity | HitAction::TogglePref(PrefField::DimBackdrop)
                        | HitAction::Native(NativeAction::SoftFlat | NativeAction::Catalog(_)))));
                    let [left,top,_,_]=ui.scroll_area.unwrap();
                    let profile=ui.hits.iter().find(|h|matches!(h.action,
                        HitAction::NavPage(OverlayPage::Profiles))).unwrap();
                    assert!(profile.y > top);
                    let filters=ui.hits.iter().filter(|h|matches!(h.action,HitAction::SelectCategory(_)));
                    assert_eq!(filters.clone().count(),ModCategory::ALL.len());
                    for h in filters {
                        if glass { assert!(h.x+h.w < left); } else { assert!(h.y+h.h < top); }
                    }
                    let cards: Vec<_> = ui.hits.iter().filter(|h| matches!(h.action,
                        HitAction::OpenModSettings(_) | HitAction::ToggleMod(_) | HitAction::ToggleFavorite(_)
                    )).map(rect).collect();
                    assert_eq!(cards.len(), if list {21} else {36});
                    assert!(cards.iter().all(|[x,y,_,_]| *x >= left - 0.1 && *y >= top - 0.1));
                }
            }
        }
    }
}

#[test]
fn glass_profile_is_at_the_bottom_and_blur_only_appears_in_preferences() {
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    rt.open_menu();
    let res = ScaledResolution::new(1280, 605, 2, false);
    let render = |rt: &mut OverlayRuntime, ui: &mut OverlayUiState| {
        build_overlay_full_batches(rt, ui, &OverlayTelemetry::default(), res, 0., 0., Some(&font));
        let count = usize::from(rt.page==OverlayPage::Preferences);
        assert_eq!(ui.hits.iter().filter(|h| matches!(h.action, HitAction::GlassOpacity)).count(), count);
        assert_eq!(ui.hits.iter().filter(|h| matches!(h.action, HitAction::TogglePref(PrefField::DimBackdrop))).count(), count);
        let profile=ui.hits.iter().find(|h|matches!(h.action,HitAction::NavPage(OverlayPage::Profiles))).unwrap();
        let prefs=ui.hits.iter().find(|h|matches!(h.action,HitAction::NavPage(OverlayPage::Preferences))).unwrap();
        assert!(profile.y >= prefs.y + prefs.h);
    };
    let click = |rt: &mut OverlayRuntime, ui: &OverlayUiState, find: fn(&HitAction) -> bool| {
        let hit = ui.hits.iter().find(|h| find(&h.action)).unwrap();
        handle_overlay_input(rt, ui, &OverlayInput {
            left_pressed: true,
            mouse_x: hit.x + hit.w * 0.5,
            mouse_y: hit.y + hit.h * 0.5,
            ..Default::default()
        }, "");
    };
    render(&mut rt, &mut ui);
    assert_eq!(rt.store.prefs.glass_opacity, 52);
    click(&mut rt, &ui, |a| matches!(a, HitAction::NavPage(OverlayPage::Profiles)));
    assert_eq!(rt.page, OverlayPage::Profiles);
    render(&mut rt, &mut ui);
    click(&mut rt, &ui, |a| matches!(a, HitAction::NavPage(OverlayPage::Preferences)));
    render(&mut rt, &mut ui);
    click(&mut rt, &ui, |a| matches!(a, HitAction::TogglePref(PrefField::DimBackdrop)));
    assert!(!rt.store.prefs.blur_menu_backdrop());
    click(&mut rt, &ui, |a| matches!(a, HitAction::SelectCategory(ModCategory::Qol)));
    render(&mut rt, &mut ui);
    assert_eq!(rt.page, OverlayPage::Mods);
    assert_eq!(rt.category, ModCategory::Qol);
    let mut cards = ui.hits.iter().filter_map(|hit| {
        if let HitAction::OpenModSettings(id) = hit.action { Some(id) } else { None }
    });
    assert_eq!(cards.next(), Some(ModId::Coordinates));
    assert_eq!(cards.next(), Some(ModId::Clock));
    assert_eq!(cards.next(), Some(ModId::ToggleSprint));
    assert_eq!(cards.count(), 9);
}

#[test]
fn modern_controls_shared_theme_and_picker_use_live_profile() {
    use crate::overlay_state::MenuStyle;
    let font=crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt=OverlayRuntime::default();
    let mut ui=OverlayUiState::default();
    rt.open_menu();
    rt.page=OverlayPage::Preferences;
    let draw=|rt:&mut OverlayRuntime,ui:&mut OverlayUiState|{
        build_overlay_full_batches(rt,ui,&OverlayTelemetry::default(),ScaledResolution::new(854,480,2,false),0.,0.,Some(&font));
    };
    let click=|rt:&mut OverlayRuntime,ui:&mut OverlayUiState,find:fn(&HitAction)->bool|{
        draw(rt,ui);
        let hit=ui.hits.iter().find(|h|find(&h.action)).unwrap();
        handle_overlay_input(rt,ui,&OverlayInput{left_pressed:true,mouse_x:hit.x+hit.w*0.5,mouse_y:hit.y+hit.h*0.5,..Default::default()},"");
    };
    assert_eq!(ColorTarget::Accent.current(&rt),catalog::DEFAULT_ACCENT);
    click(&mut rt,&mut ui,|a|matches!(a,HitAction::SetInterfaceScale(85)));
    assert_eq!(rt.store.prefs.interface_scale,85);
    click(&mut rt,&mut ui,|a|matches!(a,HitAction::SetAccent(2)));
    assert_eq!(rt.store.prefs.accent_idx,2);
    click(&mut rt,&mut ui,|a|matches!(a,HitAction::OpenColor(ColorTarget::Accent)));
    assert!(rt.color_picker.is_some());
    handle_overlay_input(&mut rt,&ui,&OverlayInput{escape_pressed:true,..Default::default()},"");
    assert!(rt.color_picker.is_none());
    click(&mut rt,&mut ui,|a|matches!(a,HitAction::SetThemeColor(ColorTarget::Sidebar,[38,27,64])));
    click(&mut rt,&mut ui,|a|matches!(a,HitAction::Native(NativeAction::SoftFlat)));
    click(&mut rt,&mut ui,|a|matches!(a,HitAction::SetSidebar(crate::overlay_state::SidebarLayout::Icons)));
    click(&mut rt,&mut ui,|a|matches!(a,HitAction::SetThemeColor(ColorTarget::CardBackground,[51,34,72])));
    click(&mut rt,&mut ui,|a|matches!(a,HitAction::Native(NativeAction::Catalog(false))));
    assert_eq!(rt.store.prefs.sidebar_background,[38,27,64]);
    assert_eq!(rt.store.prefs.card_background,[51,34,72]);
    assert_eq!(rt.store.prefs.sidebar_layout,crate::overlay_state::SidebarLayout::Icons);
    assert_eq!(rt.store.prefs.menu_style,MenuStyle::Modern);
    assert_eq!(rt.store.prefs.accent_idx,2);
}

#[test]
fn modern_controls_edit_and_reset_hotbar_without_changing_other_fields() {
    use crate::{customization::Adjustment,details::Field};
    let font=crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt=OverlayRuntime::default();
    let mut ui=OverlayUiState::default();
    rt.open_menu();
    rt.active_mod_settings=Some(ModId::Hotbar);
    let draw=|rt:&mut OverlayRuntime,ui:&mut OverlayUiState|{
        build_overlay_full_batches(rt,ui,&OverlayTelemetry::default(),ScaledResolution::new(1706,804,2,false),0.,0.,Some(&font));
    };
    let number=|rt:&mut OverlayRuntime,ui:&mut OverlayUiState,target:SliderTarget,right:bool|{
        draw(rt,ui);
        let hit=ui.hits.iter().find(|h|matches!(h.action,HitAction::EditValue(t) if t==target)).unwrap();
        handle_overlay_input(rt,ui,&OverlayInput{right_pressed:right,left_pressed:!right,mouse_x:hit.x+hit.w*0.5,mouse_y:hit.y+hit.h*0.5,..Default::default()},"");
    };
    let animation=SliderTarget::Adjust(Adjustment::Smooth);
    let size=SliderTarget::Fine(Field::SlotSize);
    let border=SliderTarget::Fine(Field::Border);
    for (target,text) in [(animation,"168"),(size,"117"),(border,"7"),(SliderTarget::BgOpacity,"80")] {
        number(&mut rt,&mut ui,target,false);
        assert!(rt.studio.value_edit.is_some());
        handle_overlay_input(&mut rt,&ui,&OverlayInput{typed_chars:&text.chars().collect::<Vec<_>>(),enter_pressed:true,..Default::default()},"");
        assert!(rt.studio.value_edit.is_none());
    }
    let cfg=rt.store.profile().get(ModId::Hotbar);
    assert_eq!((cfg.custom.smooth,cfg.val(Field::SlotSize),cfg.val(Field::Border),cfg.style.bg_opacity),(17,117,4,80));
    number(&mut rt,&mut ui,size,false);
    handle_overlay_input(&mut rt,&ui,&OverlayInput{typed_chars:&['9','0'],..Default::default()},"");
    handle_overlay_input(&mut rt,&ui,&OverlayInput{escape_pressed:true,..Default::default()},"");
    assert_eq!(rt.active_mod_settings,Some(ModId::Hotbar));
    number(&mut rt,&mut ui,animation,true);
    let cfg=rt.store.profile().get(ModId::Hotbar);
    assert_eq!((cfg.custom.smooth,cfg.val(Field::SlotSize)),(12,117));
    let before=serde_json::to_vec(&rt.store).unwrap();
    let slot=ui.hits.iter().find(|h|matches!(h.action,HitAction::TrySlot(8))).unwrap();
    handle_overlay_input(&mut rt,&ui,&OverlayInput{left_pressed:true,mouse_x:slot.x+slot.w*0.5,mouse_y:slot.y+slot.h*0.5,..Default::default()},"");
    assert_eq!(rt.studio.sample_slot,8);
    assert_eq!(before,serde_json::to_vec(&rt.store).unwrap());
    for (width,height) in [(640,480),(854,480),(1706,804),(3440,1440)] {
        for native in [true,false] {
            rt.store.prefs.native_menu=native;
            for &scale in crate::overlay_state::INTERFACE_SCALES.iter() {
                rt.store.prefs.interface_scale=scale;
                build_overlay_full_batches(&mut rt,&mut ui,&OverlayTelemetry::default(),ScaledResolution::new(width,height,2,false),0.,0.,Some(&font));
                assert_eq!(ui.hits.iter().filter(|h|matches!(h.action,HitAction::TrySlot(_))).count(),9);
                assert!(ui.max_scroll_y<1.);
                assert!(ui.hits.iter().all(|h| h.x >= -0.01 && h.x+h.w<=width as f32+0.01 && h.y>=-0.01 && h.y+h.h<=height as f32+0.01));
            }
        }
    }
}

#[test]
fn palette_layout_and_quick_settings_survive_every_style_and_save() {
    use crate::overlay_state::SidebarLayout;
    let font=crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt=OverlayRuntime::default();
    let mut ui=OverlayUiState::default();
    rt.open_menu();
    rt.page=OverlayPage::Preferences;
    let res=ScaledResolution::new(854,480,2,false);
    let draw=|rt:&mut OverlayRuntime,ui:&mut OverlayUiState|{
        build_overlay_full_batches(rt,ui,&OverlayTelemetry::default(),res,0.,0.,Some(&font));
    };
    let click=|rt:&mut OverlayRuntime,ui:&mut OverlayUiState,find:&dyn Fn(&HitAction)->bool|{
        draw(rt,ui);
        let hit=ui.hits.iter().find(|h|find(&h.action)).unwrap();
        handle_overlay_input(rt,ui,&OverlayInput{left_pressed:true,mouse_x:hit.x+hit.w*0.5,mouse_y:hit.y+hit.h*0.5,..Default::default()},"");
    };
    let colors=[
        (ColorTarget::Sidebar,[38,27,64]),
        (ColorTarget::CardBackground,[19,55,50]),
        (ColorTarget::MenuBackground,[12,21,42]),
    ];
    for (target,color) in colors {
        click(&mut rt,&mut ui,&|a|matches!(a,HitAction::SetThemeColor(t,rgb) if *t==target && *rgb==color));
    }
    click(&mut rt,&mut ui,&|a|matches!(a,HitAction::SetAccent(3)));
    let accent=catalog::accent(&rt);
    for f in [PrefField::NativePreview,PrefField::NativePin] {
        let old=f.read(&rt.store.prefs);
        click(&mut rt,&mut ui,&|a|matches!(a,HitAction::TogglePref(k) if *k==f));
        assert_ne!(f.read(&rt.store.prefs),old);
    }
    for layout in [SidebarLayout::Icons,SidebarLayout::Wide,SidebarLayout::Compact,SidebarLayout::Auto] {
        click(&mut rt,&mut ui,&|a|matches!(a,HitAction::SetSidebar(k) if *k==layout));
        for index in [2,1,0] {
            click(&mut rt,&mut ui,&|a|match a{
                HitAction::Native(NativeAction::SoftFlat)=>index==2,
                HitAction::Native(NativeAction::Catalog(glass))=>index==usize::from(!*glass),
                _=>false,
            });
            draw(&mut rt,&mut ui);
            assert_eq!(rt.store.prefs.sidebar_layout,layout);
            assert_eq!(rt.store.prefs.native_menu,index==2);
            assert_eq!(ui.hits.iter().filter(|h|matches!(h.action,HitAction::SetSidebar(_))).count(),4);
            assert_eq!(ui.hits.iter().filter(|h|matches!(h.action,HitAction::OpenColor(_))).count(),4);
            assert_eq!(ui.hits.iter().filter(|h|matches!(h.action,HitAction::Native(NativeAction::Catalog(_) | NativeAction::SoftFlat))).count(),3);
            assert!(!rt.store.prefs.native_pin && !rt.store.prefs.native_preview);
            assert_eq!(native::accent(&rt,1.),accent);
            for (target,color) in colors {assert_eq!(target.current(&rt),color);}
            rt.page=OverlayPage::Mods;
            draw(&mut rt,&mut ui);
            assert_eq!(ui.hits.iter().filter(|h|matches!(h.action,HitAction::SelectCategory(_))).count(),ModCategory::ALL.len());
            assert!(ui.hits.iter().all(|h|h.x>=-0.01 && h.y>=-0.01 && h.x+h.w<=854.1 && h.y+h.h<=480.1));
            rt.page=OverlayPage::Preferences;
        }
    }
    let old=rt.store.prefs.clone();
    let saved=serde_json::to_vec(&rt.store).unwrap();
    let mut loaded=OverlayRuntime::new(serde_json::from_slice(&saved).unwrap());
    assert_eq!(loaded.store.prefs,old);
    loaded.open_menu();
    loaded.page=OverlayPage::Preferences;
    click(&mut loaded,&mut ui,&|a|matches!(a,HitAction::OpenColor(ColorTarget::Sidebar)));
    assert!(loaded.color_picker.is_some());
}

#[test]
fn removed_library_applies_to_every_menu_and_hud_even_after_import() {
    use crate::overlay_state::ModLibrary;
    let dir = std::env::temp_dir().join(format!(
        "valk-removed-{}-{}",std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let path=dir.join("overlay_profiles.json");
    let mut library=ModLibrary::default();
    library.update(&dir,&ModId::ALL,true).unwrap();
    let mut rt=OverlayRuntime::load(&path);
    let code=OverlayRuntime::default().export_active_profile_share_code().unwrap();
    rt.import_profile_share_code(&code,0.).unwrap();
    assert_eq!(rt.library().included_count(),0);
    actions::apply(HitAction::NewProfile,&mut rt,&OverlayInput::default(),"",&mut Default::default());
    assert_eq!(rt.library().included_count(),0);
    let mut ui=OverlayUiState::default();
    let res=ScaledResolution::new(1180,740,2,false);
    let tel=OverlayTelemetry::default();
    let font=ModernFontAtlas::try_load_bundled().unwrap();
    rt.open_menu();
    for (native,glass) in [(true,false),(false,true),(false,false)] {
        rt.store.prefs.native_menu=native;
        rt.store.prefs.glass_menu=glass;
        rt.page=OverlayPage::Mods;
        build_overlay_full_batches(&mut rt,&mut ui,&tel,res,0.,0.,Some(&font));
        assert!(!ui.hits.iter().any(|r| matches!(r.action,
            HitAction::ToggleMod(_)|HitAction::OpenModSettings(_)|HitAction::Native(NativeAction::Choose(_)))));
        rt.page=OverlayPage::Keybinds;
        rt.show_unbound_mods=true;
        build_overlay_full_batches(&mut rt,&mut ui,&tel,res,0.,0.,Some(&font));
        assert!(ui.hits.iter().any(|r|matches!(r.action, HitAction::StartRebind(KeybindSlot::OpenMenu))));
        assert!(!ui.hits.iter().any(|r|matches!(r.action,HitAction::StartRebind(s) if s!=KeybindSlot::OpenMenu)));
    }
    rt.enter_editor();
    rt.hud_library=Some(HudLibrary::new(0.));
    build_overlay_full_batches(&mut rt,&mut ui,&tel,res,0.,0.,Some(&font));
    assert!(rt.hud_rects.is_empty());
    assert!(!ui.hits.iter().any(|r|matches!(r.action,HitAction::Library(LibraryAction::Widget(_)))));
    rt.store.save_atomic(&path).unwrap();
    library.update(&dir,&ModId::ALL,false).unwrap();
    let restored=OverlayRuntime::load(&path);
    assert_eq!(restored.library().included_count(),ModId::ALL.len());
    assert!(restored.store.profile().enabled_count()>0);
    std::fs::remove_dir_all(&dir).unwrap();
}


#[test]
fn reset_colors_follows_launcher_and_preserves_settings_in_all_layouts() {
    use crate::menus::TitleTheme;
    let font=crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt=OverlayRuntime::default();
    let mut ui=OverlayUiState::default();
    rt.open_menu();
    rt.page=OverlayPage::Preferences;
    let res=ScaledResolution::new(1280,720,2,false);
    rt.store.prefs.interface_scale=85;
    rt.store.prefs.glass_opacity=73;
    rt.store.prefs.favorites.insert(ModId::Zoom);
    let profiles=rt.store.profiles.clone();
    for (theme,native,glass) in [
        (TitleTheme::Black,false,true),
        (TitleTheme::Light,true,false),
        (TitleTheme::Violet,false,false),
    ] {
        rt.launcher_theme=theme;
        rt.store.prefs.native_menu=native;
        rt.store.prefs.glass_menu=glass;
        for t in [ColorTarget::Accent,ColorTarget::CardBackground,ColorTarget::Sidebar,ColorTarget::MenuBackground] {
            t.apply(&mut rt,[1,2,3],0.);
        }
        build_overlay_full_batches(&mut rt,&mut ui,&OverlayTelemetry::default(),res,0.,0.,Some(&font));
        let button=ui.hits.iter().find(|h|matches!(h.action,HitAction::ResetMenuColors)).unwrap();
        handle_overlay_input(&mut rt,&ui,&OverlayInput{
            left_pressed:true,mouse_x:button.x+button.w/2.,mouse_y:button.y+button.h/2.,..Default::default()
        },"");
        let p=theme.launcher_colors();
        assert_eq!(rt.store.accent_rgb(),p.accent);
        assert_eq!(rt.store.prefs.menu_background,p.background);
        assert_eq!(rt.store.prefs.card_background,p.card);
        assert_eq!(rt.store.prefs.sidebar_background,p.sidebar);
        assert_eq!(rt.store.prefs.interface_scale,85);
        assert_eq!(rt.store.prefs.glass_opacity,73);
        assert_eq!(rt.store.prefs.native_menu,native);
        assert!(rt.store.prefs.favorites.contains(&ModId::Zoom));
        assert_eq!(rt.store.profiles,profiles);
        assert!(rt.dirty_save);
    }
}

#[test]
fn custom_color_detaches_only_its_row_until_reset() {
    use crate::menus::TitleTheme;
    let mut rt=OverlayRuntime::default();
    rt.launcher_theme=TitleTheme::Violet;
    rt.reset_menu_colors(0.);
    ColorTarget::Sidebar.apply(&mut rt,[46,12,16],1.);
    ColorTarget::Accent.apply(&mut rt,[11,111,12],1.);
    let json=serde_json::to_string(&rt.store).unwrap();
    let mut restored: OverlayStore=serde_json::from_str(&json).unwrap();
    restored.prefs.sync_launcher_colors(TitleTheme::Black);
    let black=TitleTheme::Black.launcher_colors();
    assert_eq!(restored.prefs.sidebar_background,[46,12,16]);
    assert_eq!(restored.accent_rgb(),[11,111,12]);
    assert_eq!(restored.prefs.menu_background,black.background);
    assert_eq!(restored.prefs.card_background,black.card);
    rt.store=restored;
    rt.launcher_theme=TitleTheme::Black;
    Setting::Color(ColorTarget::Sidebar).reset(&mut rt,2.);
    assert_eq!(rt.store.prefs.sidebar_background,black.sidebar);
    assert_eq!(rt.store.accent_rgb(),[11,111,12]);
    Setting::Color(ColorTarget::Accent).reset(&mut rt,3.);
    assert_eq!(rt.store.accent_rgb(),black.accent);
    let legacy: OverlayStore=serde_json::from_str(r#"{"prefs":{"menu_background":[15,16,17],"custom_accent":[22,33,44]}}"#).unwrap();
    let loaded=OverlayRuntime::new(legacy);
    assert_eq!(loaded.store.prefs.menu_background,[15,16,17]);
    assert_eq!(loaded.store.accent_rgb(),[22,33,44]);
}

#[test]
fn glass_palette_switches_all_surfaces_and_pins_the_base_across_restarts() {
    use crate::menus::TitleTheme;
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt = OverlayRuntime::default();
    let mut ui = OverlayUiState::default();
    rt.open_menu();
    rt.page = OverlayPage::Preferences;
    rt.launcher_theme = TitleTheme::Black;
    for choice in [Some(TitleTheme::Light), Some(TitleTheme::Black), Some(TitleTheme::Violet), None] {
        let res = ScaledResolution::new(854, 480, 2, false);
        build_overlay_full_batches(&mut rt, &mut ui, &OverlayTelemetry::default(), res, 0., 0., Some(&font));
        let button = ui.hits.iter().find(|h| matches!(h.action,
            HitAction::SetMenuPalette(p) if p == choice)).unwrap();
        handle_overlay_input(&mut rt, &ui, &OverlayInput {
            left_pressed: true,
            mouse_x: button.x + button.w * 0.5,
            mouse_y: button.y + button.h * 0.5,
            ..Default::default()
        }, "");
        assert!(rt.store.prefs.glass_menu && rt.store.prefs.catalog_layout());
        let c = choice.unwrap_or(TitleTheme::Black).launcher_colors();
        assert_eq!(rt.store.prefs.menu_palette, choice);
        assert_eq!(rt.store.accent_rgb(), c.accent);
        assert_eq!(rt.store.prefs.menu_background, c.background);
        assert_eq!(rt.store.prefs.sidebar_background, c.sidebar);
        assert_eq!(rt.store.prefs.card_background, c.card);
        ColorTarget::Sidebar.apply(&mut rt, [12, 14, 16], 1.);
        let mut saved: OverlayStore = serde_json::from_slice(&serde_json::to_vec(&rt.store).unwrap()).unwrap();
        saved.prefs.sync_launcher_colors(TitleTheme::Light);
        assert_eq!(saved.prefs.sidebar_background, [12, 14, 16]);
        assert_eq!(saved.prefs.menu_background, choice.unwrap_or(TitleTheme::Light).launcher_colors().background);
        Setting::Color(ColorTarget::Sidebar).reset(&mut rt, 2.);
        assert_eq!(rt.store.prefs.sidebar_background, c.sidebar);
    }
    rt.set_menu_palette(Some(TitleTheme::Light), 3.);
    rt.reset_menu_colors(4.);
    assert_eq!(rt.store.prefs.menu_palette, None);
    assert_eq!(rt.store.prefs.menu_background, TitleTheme::Black.launcher_colors().background);
}

#[test]
fn menu_accent_fades_outside_the_same_clickable_frame_in_each_style() {
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    let tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
    for (native, glass) in [(false, false), (false, true), (true, false)] {
        let mut rt = OverlayRuntime::default();
        rt.open_menu();
        rt.page = OverlayPage::Preferences;
        rt.store.prefs.native_menu = native;
        rt.store.prefs.glass_menu = glass;
        rt.store.prefs.interface_scale = 85;
        let mut ui = OverlayUiState::default();
        for (w, h) in [(1142, 570), (2560, 1440)] {
            let res = ScaledResolution::new(w, h, 2, false);
            let mut last = None;
            for rgb in [[193, 175, 255], [85, 235, 192]] {
                ColorTarget::Accent.apply(&mut rt, rgb, tel.elapsed_secs);
                let frame = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
                let hit = ui.hits.iter().find(|r| matches!(r.action, HitAction::ModalConsume)).unwrap();
                let rect = [hit.x, hit.y, hit.w, hit.h];
                if let Some(before) = last { assert_eq!(rect, before); }
                last = Some(rect);
                let accent = catalog::accent(&rt);
                let mut sides = [false; 4];
                for v in frame.batches.iter().flat_map(|(_, l)| &l.vertices) {
                    if v.color[..3] != accent[..3] || v.color[3] <= 0. { continue; }
                    let [x, y] = v.pos;
                    for (i, gap) in [hit.x - x, x - hit.x - hit.w, hit.y - y, y - hit.y - hit.h].into_iter().enumerate() {
                        if gap > 1. {
                            assert!(gap < 33. && v.color[3] < 0.2);
                            sides[i] = true;
                        }
                    }
                }
                assert_eq!(sides, [true; 4], "{native} {glass} {w}");
            }
        }
    }
}

#[test]
fn overlay_font_and_motion_are_independent_of_existing_game_and_hud_fonts() {
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    let store: OverlayStore = serde_json::from_str(r#"{"prefs":{"minecraft_text":true}}"#).unwrap();
    let mut rt = OverlayRuntime::new(store);
    rt.open_menu();
    rt.page = OverlayPage::Preferences;
    let mut ui = OverlayUiState::default();
    let res = ScaledResolution::new(1920, 1080, 2, false);
    let mut tel = OverlayTelemetry { elapsed_secs: 1., ..Default::default() };
    let before = rt.store.profile().get(ModId::Coordinates).style.modern_font;
    let render = |rt: &mut OverlayRuntime, ui: &mut OverlayUiState, tel: &OverlayTelemetry| {
        let out = build_overlay_full_batches(rt, ui, tel, res, 0., 0., Some(&font));
        out.batches.iter().any(|(tex, _)| *tex == ScreenTexture::FontAscii)
    };
    assert!(!render(&mut rt, &mut ui, &tel));
    for field in [PrefField::OverlayPixelText, PrefField::ReduceMotion] {
        let hit = ui.hits.iter().find(|h| matches!(h.action, HitAction::TogglePref(f) if f == field)).unwrap();
        handle_overlay_input(&mut rt, &ui, &OverlayInput {
            left_pressed: true,
            mouse_x: hit.x + hit.w * 0.5,
            mouse_y: hit.y + hit.h * 0.5,
            ..Default::default()
        }, "");
        assert!(field.read(&rt.store.prefs));
    }
    rt.opened_at = Some(tel.elapsed_secs);
    tel.elapsed_secs += 0.01;
    assert!(render(&mut rt, &mut ui, &tel));
    assert_eq!(ui.motion.open, 1.);
    assert_eq!(ui.motion.nav_hover(0, true), 1.);
    assert_eq!(ui.motion.nav_hover(0, false), 0.);
    assert_eq!(ui.motion.sidebar_position(3), 3.);
    let saved: OverlayStore = serde_json::from_slice(&serde_json::to_vec(&rt.store).unwrap()).unwrap();
    assert!(saved.prefs.minecraft_text && saved.prefs.overlay_pixel_text && saved.prefs.reduce_motion);
    assert_eq!(saved.profile().get(ModId::Coordinates).style.modern_font, before);
}

#[test]
fn nametag_preview_uses_the_current_size_weight_and_background() {
    let tel = OverlayTelemetry { username: "Player".into(), elapsed_secs: 1., ..Default::default() };
    let font = ModernFontAtlas::try_load_bundled().unwrap();
    let mut rt = OverlayRuntime::default();
    rt.open_menu();
    rt.active_mod_settings = Some(ModId::Nametags);
    let mut ui = OverlayUiState::default();
    for (width, height) in [(854, 480), (1920, 1080)] {
        let res = ScaledResolution::new(width, height, 2, false);
        let mut last_width = 0.;
        for (size, mode) in [(-50, 0), (60, 0), (60, 1)] {
            let item = rt.store.profile_mut().get_mut(ModId::Nametags);
            item.custom.scale = size;
            item.mode = mode;
            item.style.bg_color = [255, 0, 0];
            item.style.bg_opacity = 75;
            let out = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
            let (mut left, mut right) = (width as f32, 0f32);
            for v in out.batches.iter().flat_map(|(_, batch)| &batch.vertices) {
                if v.color == [1., 0., 0., 0.75] {
                    left = left.min(v.pos[0]);
                    right = right.max(v.pos[0]);
                }
            }
            assert!(right - left > last_width && right < width as f32);
            last_width = right - left;
            assert_eq!(ui.max_scroll_y, 0.);
            let scene = ui.hits.iter().find(|h| matches!(h.action, HitAction::Studio(StudioAction::Scene(0)))).unwrap();
            assert!(ui.hits.iter().filter(|h| matches!(h.action, HitAction::DragSlider(..) |
                HitAction::PickColor(..) | HitAction::SetSegment(..))).all(|h| h.x + h.w < scene.x));
        }
    }
}

/// Exercise the same drawing and hit-testing paths as the client with the
/// mouse moving. Keep timings informational, never machine-dependent asserts.
#[test]
#[ignore = "local UI throughput benchmark"]
fn overlay_frame_costs() {
    let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
    let res = ScaledResolution::new(1920,1080,2,false);
    for mode in ["catalog","preferences","editor","all HUD","all settings"] {
        let mut rt = OverlayRuntime::default();
        rt.store.prefs.native_menu=false;
        rt.store.prefs.glass_menu=true;
        rt.store.prefs.overlay_pixel_text=false;
        let mut ui = OverlayUiState::default();
        let mut tel=OverlayTelemetry::default();
        for id in ModId::ALL {
            rt.store.profile_mut().get_mut(id).enabled=true;
        }
        match mode {
            "all HUD" => rt.close(),
            "editor" => rt.enter_editor(),
            "preferences" => {rt.open_menu(); rt.page=OverlayPage::Preferences;},
            _ => rt.open_menu(),
        }
        let mut runs=Vec::new();
        let mut batches=0;
        let mut vertices=0;
        for round in 0..6 {
            let start=std::time::Instant::now();
            for frame in 0..(ModId::ALL.len()*4) {
                let index=frame%ModId::ALL.len();
                tel.elapsed_secs=2.+(round*ModId::ALL.len()*4+frame) as f64/144.;
                if mode=="all settings" {rt.active_mod_settings=Some(ModId::ALL[index]);}
                let out=build_overlay_full_batches(&mut rt,&mut ui,&tel,res,
                    520.+index as f32 * 22.,440.,Some(&font));
                batches=out.batches.len();
                vertices=out.batches.iter().map(|(_,list)|list.vertices.len()).sum::<usize>();
                std::hint::black_box(out);
            }
            runs.push(start.elapsed().as_secs_f64()*1e6/(ModId::ALL.len()*4) as f64);
        }
        runs[1..].sort_by(f64::total_cmp);
        eprintln!("{mode} {:.2} us/frame, last frame {batches} batches, {vertices} vertices",runs[3]);
    }
}

#[test]
fn retained_library_tracks_mouse_inputs_and_never_freezes_a_live_preview() {
    let mut rt = OverlayRuntime::default();
    rt.open_menu();
    rt.store.prefs.native_preview = true;
    let mut ui = OverlayUiState::default();
    let mut tel=OverlayTelemetry::default();
    let size=ScaledResolution::new(1920,1080,2,false);
    let render = |rt:&mut OverlayRuntime,ui:&mut OverlayUiState,tel:&OverlayTelemetry,p| {
        build_retained_catalog(rt,ui,tel,size,p,None).unwrap()
    };
    let idle=[0.;2];
    let mut last = render(&mut rt,&mut ui,&tel,idle);
    for i in 1..=90 {
        tel.elapsed_secs=i as f64/60.;
        last=render(&mut rt,&mut ui,&tel,idle);
    }
    tel.elapsed_secs+=0.1;
    let same=render(&mut rt,&mut ui,&tel,idle);
    assert_eq!(last.0,same.0);
    assert!(std::sync::Arc::ptr_eq(&last.1,&same.1));
    let rect=ui.hits.iter().find(|r|matches!(r.action,HitAction::OpenModSettings(ModId::Keystrokes))).unwrap();
    let over=[rect.x+10.,rect.y+10.];
    tel.elapsed_secs+=0.1;
    let hovered=render(&mut rt,&mut ui,&tel,over);
    assert_ne!(same.0,hovered.0);
    tel.elapsed_secs+=1.2;
    assert_ne!(render(&mut rt,&mut ui,&tel,over).0,hovered.0);
    rt.search_focused=true;
    assert!(build_retained_catalog(&mut rt,&mut ui,&tel,size,over,None).is_none());
}
