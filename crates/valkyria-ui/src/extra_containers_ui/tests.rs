use super::*;
use crate::quad::SOLID_UV;
use crate::screens::TOOLTIP_BG_COLOR;
use crate::vanilla_hud::calc_gui_scale;

fn assert_valid_batches(batches: &ScreenDrawBatches, allow_item_atlases: bool) {
    assert!(!batches.is_empty(), "screen batches should not be empty");
    for (tex, list) in &batches.batches {
        match tex {
            ScreenTexture::Anvil
            | ScreenTexture::EnchantingTable
            | ScreenTexture::BrewingStand
            | ScreenTexture::Dispenser
            | ScreenTexture::Hopper
            | ScreenTexture::Villager
            | ScreenTexture::Beacon
            | ScreenTexture::Horse
            | ScreenTexture::GuiInventory
            | ScreenTexture::GuiWidgets
            | ScreenTexture::FontAscii
            | ScreenTexture::FontSga
            | ScreenTexture::FontUnicode04
            | ScreenTexture::FontUnicodePage(_)
            | ScreenTexture::Solid => {}
            ScreenTexture::ItemAtlas
            | ScreenTexture::BlockAtlas
            | ScreenTexture::BlockIconAtlas
                if allow_item_atlases => {}
            other => panic!("unexpected ScreenTexture emitted: {other:?}"),
        }

        assert!(!list.is_empty(), "batch for {tex:?} should not be empty");
        assert_eq!(list.vertices.len() % 4, 0);
        assert_eq!(list.indices.len() % 6, 0);
        assert_eq!(list.vertices.len(), list.quad_count() * 4);

        let vlen = list.vertices.len() as u32;
        for &idx in &list.indices {
            assert!(idx < vlen, "index {idx} out of bounds ({vlen})");
        }

        for q in 0..list.quad_count() {
            let base = q * 4;
            let v0 = list.vertices[base];
            let v2 = list.vertices[base + 2];
            for k in 0..4 {
                let v = list.vertices[base + k];
                assert!(v.pos[0].is_finite() && v.pos[1].is_finite());
                assert!(v.uv[0].is_finite() && v.uv[1].is_finite());
                for (ci, c) in v.color.into_iter().enumerate() {
                    assert!(c.is_finite());
                    let valid_alpha_glint =
                        ci == 3 && *tex != ScreenTexture::Solid && (c + 1.0).abs() < 1e-6;
                    assert!(
                        (0.0..=1.0).contains(&c) || valid_alpha_glint,
                        "color[{ci}] out of range for {tex:?}: {c}"
                    );
                }
            }
            if *tex == ScreenTexture::Solid {
                assert_eq!(v0.uv, SOLID_UV);
            } else {
                assert!(
                    (0.0..=1.0).contains(&v0.uv[0])
                        && (0.0..=1.0).contains(&v0.uv[1])
                        && (0.0..=1.0).contains(&v2.uv[0])
                        && (0.0..=1.0).contains(&v2.uv[1]),
                    "UV out of [0, 1] for {tex:?}: [{}, {}, {}, {}]",
                    v0.uv[0],
                    v0.uv[1],
                    v2.uv[0],
                    v2.uv[1]
                );
                assert!(v0.uv[0] <= v2.uv[0] && v0.uv[1] <= v2.uv[1]);
            }
        }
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

fn assert_all_slots_hit_test(
    res: ScaledResolution,
    origin: (i32, i32),
    width: i32,
    height: i32,
    positions: &[(i32, i32)],
    slot_at: fn(ScaledResolution, f32, f32) -> Option<i16>,
) {
    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = origin;

    for (idx, &(sx, sy)) in positions.iter().enumerate() {
        let cx = ((gui_left + sx + 8) as f32) * gui_scale;
        let cy = ((gui_top + sy + 8) as f32) * gui_scale;
        assert_eq!(slot_at(res, cx, cy), Some(idx as i16), "slot {idx} center");

        let min_x = ((gui_left + sx - 1) as f32) * gui_scale;
        let min_y = ((gui_top + sy - 1) as f32) * gui_scale;
        assert_eq!(slot_at(res, min_x, min_y), Some(idx as i16), "slot {idx} min edge");

        let max_x = ((gui_left + sx + 16) as f32) * gui_scale;
        let max_y = ((gui_top + sy + 16) as f32) * gui_scale;
        assert_eq!(slot_at(res, max_x, max_y), Some(idx as i16), "slot {idx} max edge");
    }

    // Outside all 4 edges -> -999
    assert_eq!(
        slot_at(res, ((gui_left - 1) as f32) * gui_scale, ((gui_top + 20) as f32) * gui_scale),
        Some(OUTSIDE_CONTAINER_SLOT)
    );
    assert_eq!(
        slot_at(res, ((gui_left + width) as f32) * gui_scale, ((gui_top + 20) as f32) * gui_scale),
        Some(OUTSIDE_CONTAINER_SLOT)
    );
    assert_eq!(
        slot_at(res, ((gui_left + 20) as f32) * gui_scale, ((gui_top - 1) as f32) * gui_scale),
        Some(OUTSIDE_CONTAINER_SLOT)
    );
    assert_eq!(
        slot_at(res, ((gui_left + 20) as f32) * gui_scale, ((gui_top + height) as f32) * gui_scale),
        Some(OUTSIDE_CONTAINER_SLOT)
    );

    // NaN safety
    assert_eq!(slot_at(res, f32::NAN, 10.0), None);
}

#[test]
fn anvil_layout_hit_testing_cost_and_red_cross() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = anvil_origin(res);

    assert_eq!(anvil_slot_pos(0), Some((27, 47)));
    assert_eq!(anvil_slot_pos(1), Some((76, 47)));
    assert_eq!(anvil_slot_pos(2), Some((134, 47)));
    assert_eq!(anvil_slot_pos(3), Some((8, 84)));
    assert_eq!(anvil_slot_pos(30), Some((8, 142)));
    assert_eq!(anvil_slot_pos(38), Some((152, 142)));
    assert_eq!(anvil_slot_pos(39), None);

    assert_all_slots_hit_test(
        res,
        (gui_left, gui_top),
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &ANVIL_SLOT_POSITIONS,
        anvil_slot_at,
    );

    // Click rename bar vs slot vs outside
    assert_eq!(
        anvil_click_at(res, ((gui_left + 70) as f32) * gui_scale, ((gui_top + 28) as f32) * gui_scale),
        Some(AnvilAction::FocusRenameField)
    );
    assert_eq!(
        anvil_click_at(res, ((gui_left + 27 + 8) as f32) * gui_scale, ((gui_top + 47 + 8) as f32) * gui_scale),
        Some(AnvilAction::ClickSlot(0))
    );
    assert_eq!(
        anvil_click_at(res, ((gui_left - 5) as f32) * gui_scale, ((gui_top + 20) as f32) * gui_scale),
        Some(AnvilAction::ClickOutside)
    );

    let mut state = AnvilUiState::new();
    let mut slots = vec![SlotItem::default(); ANVIL_SLOT_COUNT];
    slots[0] = SlotItem::swatch(276, 1, [0.3, 0.9, 0.9, 1.0], "Diamond Sword");
    state.sync_input_slot(slots.first());
    assert!(state.name_field.enabled);
    assert_eq!(state.name_field.text(), "Diamond Sword");

    // Handle click focuses rename field
    assert_eq!(
        state.handle_mouse_click(res, ((gui_left + 70) as f32) * gui_scale, ((gui_top + 28) as f32) * gui_scale, 0),
        Some(AnvilAction::FocusRenameField)
    );
    assert!(state.name_field.is_focused);

    // Input present but no output -> red crossed arrow drawn, cost hidden when < 40
    state.maximum_cost = 12;
    state.player_level = 30;
    assert!(state.should_draw_invalid_cross(&slots));
    assert_eq!(state.cost_display(&slots), None);

    let invalid_batches = build_anvil_screen(res, &state, &slots, None, 0.0, 0.0, 0.1);
    assert_valid_batches(&invalid_batches, false);
    let anvil_list = invalid_batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::Anvil)
        .map(|(_, l)| l)
        .expect("missing Anvil batch");
    assert_eq!(anvil_list.quad_count(), 3);
    assert_eq!(quad_uvs(anvil_list, 0), UV_CONTAINER_176X166);
    assert_eq!(quad_uvs(anvil_list, 1), UV_ANVIL_INPUT_ENABLED);
    assert_eq!(quad_uvs(anvil_list, 2), UV_ANVIL_CROSS);

    // Too Expensive! (>= 40 in survival shows red even without output)
    state.maximum_cost = 40;
    assert_eq!(
        state.cost_display(&slots),
        Some(("Too Expensive!".to_string(), ANVIL_COST_ERR_COLOR))
    );

    // Valid output: green when affordable, red when unaffordable, green in creative even at 45
    slots[2] = SlotItem::swatch(276, 1, [0.3, 0.9, 0.9, 1.0], "Excalibur");
    state.maximum_cost = 15;
    state.player_level = 20;
    assert!(!state.should_draw_invalid_cross(&slots));
    assert_eq!(
        state.cost_display(&slots),
        Some(("Enchantment Cost: 15".to_string(), ANVIL_COST_OK_COLOR))
    );
    state.player_level = 5;
    assert_eq!(
        state.cost_display(&slots),
        Some(("Enchantment Cost: 15".to_string(), ANVIL_COST_ERR_COLOR))
    );
    state.maximum_cost = 45;
    state.creative_mode = true;
    assert_eq!(
        state.cost_display(&slots),
        Some(("Enchantment Cost: 45".to_string(), ANVIL_COST_OK_COLOR))
    );

    let valid_batches = build_anvil_screen(res, &state, &slots, None, 0.0, 0.0, 0.1);
    assert_valid_batches(&valid_batches, false);
}

#[test]
fn enchanting_layout_buttons_actions_and_clue_tooltip() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = enchanting_origin(res);

    assert_eq!(enchanting_slot_pos(0), Some((15, 47)));
    assert_eq!(enchanting_slot_pos(1), Some((35, 47)));
    assert_eq!(enchanting_slot_pos(2), Some((8, 84)));
    assert_eq!(enchanting_slot_pos(37), Some((152, 142)));
    assert_eq!(enchanting_slot_pos(38), None);

    assert_all_slots_hit_test(
        res,
        (gui_left, gui_top),
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &ENCHANTING_SLOT_POSITIONS,
        enchanting_slot_at,
    );

    let mut state = EnchantingUiState {
        title: "Enchant".to_string(),
        options: [
            EnchantmentOption {
                level_cost: 7,
                lapis_cost: 1,
                rune_text: "elder scrolls".to_string(),
                clue_name: Some("Sharpness I".to_string()),
            },
            EnchantmentOption {
                level_cost: 15,
                lapis_cost: 2,
                rune_text: "klaatu berata".to_string(),
                clue_name: Some("Unbreaking II".to_string()),
            },
            EnchantmentOption {
                level_cost: 30,
                lapis_cost: 3,
                rune_text: "xyzzy light".to_string(),
                clue_name: Some("Sharpness IV".to_string()),
            },
        ],
        player_level: 20,
        lapis_count: 2,
        creative_mode: false,
        xp_seed: 12345,
    };

    assert!(state.is_option_selectable(0));
    assert!(state.is_option_selectable(1));
    assert!(!state.is_option_selectable(2)); // needs lvl 30 & 3 lapis

    // Clicking row 1 succeeds; clicking unaffordable row 2 returns None
    let (b1x, b1y, _, _) = enchanting_button_rect(1).unwrap();
    let (b2x, b2y, _, _) = enchanting_button_rect(2).unwrap();
    assert_eq!(
        enchanting_click_at(
            res,
            &state,
            ((gui_left + b1x + 10) as f32) * gui_scale,
            ((gui_top + b1y + 9) as f32) * gui_scale
        ),
        Some(EnchantingAction::Enchant(1))
    );
    assert_eq!(
        enchanting_click_at(
            res,
            &state,
            ((gui_left + b2x + 10) as f32) * gui_scale,
            ((gui_top + b2y + 9) as f32) * gui_scale
        ),
        None
    );

    // Hover row 1 triggers hovered UV and clue tooltip
    let slots = vec![SlotItem::default(); ENCHANTING_SLOT_COUNT];
    let batches = build_enchanting_screen(
        res,
        &state,
        &slots,
        None,
        ((gui_left + b1x + 10) as f32) * gui_scale,
        ((gui_top + b1y + 9) as f32) * gui_scale,
    );
    assert_valid_batches(&batches, false);
    let ench_list = batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::EnchantingTable)
        .map(|(_, l)| l)
        .expect("missing EnchantingTable batch");
    // Panel + 3*(button + orb) = 7 quads
    assert_eq!(ench_list.quad_count(), 7);
    assert_eq!(quad_uvs(ench_list, 1), UV_ENCHANT_BUTTON_NORMAL);
    assert_eq!(quad_uvs(ench_list, 3), UV_ENCHANT_BUTTON_HOVERED);
    assert_eq!(quad_uvs(ench_list, 5), UV_ENCHANT_BUTTON_DISABLED);

    let has_tooltip = batches.batches.iter().any(|(t, list)| {
        *t == ScreenTexture::Solid && list.vertices.iter().any(|v| v.color == TOOLTIP_BG_COLOR)
    });
    assert!(has_tooltip, "hovering populated enchantment option must draw clue tooltip");

    // Creative mode unlocks row 2
    state.creative_mode = true;
    assert_eq!(
        enchanting_click_at(
            res,
            &state,
            ((gui_left + b2x + 10) as f32) * gui_scale,
            ((gui_top + b2y + 9) as f32) * gui_scale
        ),
        Some(EnchantingAction::Enchant(2))
    );
}

#[test]
fn brewing_stand_slots_arrow_and_bubble_animation() {
    let res = calc_gui_scale(1920, 1080, 0);
    let (gui_left, gui_top) = brewing_origin(res);

    assert_eq!(brewing_slot_pos(0), Some((56, 46)));
    assert_eq!(brewing_slot_pos(1), Some((79, 53)));
    assert_eq!(brewing_slot_pos(2), Some((102, 46)));
    assert_eq!(brewing_slot_pos(3), Some((79, 17)));
    assert_eq!(brewing_slot_pos(4), Some((8, 84)));
    assert_eq!(brewing_slot_pos(39), Some((152, 142)));
    assert_eq!(brewing_slot_pos(40), None);

    assert_all_slots_hit_test(
        res,
        (gui_left, gui_top),
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &BREWING_SLOT_POSITIONS,
        brewing_slot_at,
    );

    let slots = vec![SlotItem::default(); BREWING_SLOT_COUNT];

    // Idle (brew_time == 0): only base panel quad
    let idle = BrewingUiState::default();
    assert_eq!(idle.arrow_height_px(), 0);
    assert_eq!(idle.bubble_height_px(), 0);
    let idle_batches = build_brewing_screen(res, &idle, &slots, None, 0.0, 0.0);
    assert_valid_batches(&idle_batches, false);
    let idle_tex = idle_batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::BrewingStand)
        .map(|(_, l)| l)
        .unwrap();
    assert_eq!(idle_tex.quad_count(), 1);

    // Mid-brew (brew_time == 200): arrow = 14px, bubble = BREWING_BUBBLE_LENGTHS[100 % 7 = 2] = 20px
    let active = BrewingUiState {
        title: "Brewing Stand".to_string(),
        brew_time: 200,
    };
    assert_eq!(active.arrow_height_px(), 14);
    assert_eq!(active.bubble_height_px(), 20);
    let active_batches = build_brewing_screen(res, &active, &slots, None, 0.0, 0.0);
    assert_valid_batches(&active_batches, false);
    let active_tex = active_batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::BrewingStand)
        .map(|(_, l)| l)
        .unwrap();
    assert_eq!(active_tex.quad_count(), 3);
    assert_eq!(quad_uvs(active_tex, 1), sprite_uv(176, 0, 9, 14));
    assert_eq!(quad_uvs(active_tex, 2), sprite_uv(185, 9, 12, 20));
}

#[test]
fn dispenser_and_hopper_exact_layouts_and_hit_testing() {
    let res = calc_gui_scale(1280, 720, 0);

    // Dispenser 3x3 starting at (62, 17)
    assert_eq!(dispenser_slot_pos(0), Some((62, 17)));
    assert_eq!(dispenser_slot_pos(4), Some((80, 35)));
    assert_eq!(dispenser_slot_pos(8), Some((98, 53)));
    assert_eq!(dispenser_slot_pos(9), Some((8, 84)));
    assert_eq!(dispenser_slot_pos(44), Some((152, 142)));
    assert_all_slots_hit_test(
        res,
        dispenser_origin(res),
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &DISPENSER_SLOT_POSITIONS,
        dispenser_slot_at,
    );
    let disp_batches = build_dispenser_screen(
        res,
        "Dropper",
        &vec![SlotItem::default(); DISPENSER_SLOT_COUNT],
        None,
        0.0,
        0.0,
    );
    assert_valid_batches(&disp_batches, false);

    // Hopper 176x133: 5 slots starting at (44, 20), player slots at y=51 / 109
    assert_eq!(hopper_slot_pos(0), Some((44, 20)));
    assert_eq!(hopper_slot_pos(4), Some((116, 20)));
    assert_eq!(hopper_slot_pos(5), Some((8, 51)));
    assert_eq!(hopper_slot_pos(32), Some((8, 109)));
    assert_eq!(hopper_slot_pos(40), Some((152, 109)));
    assert_all_slots_hit_test(
        res,
        hopper_origin(res),
        CONTAINER_WIDTH,
        HOPPER_HEIGHT,
        &HOPPER_SLOT_POSITIONS,
        hopper_slot_at,
    );
    let hop_batches = build_hopper_screen(
        res,
        "",
        &vec![SlotItem::default(); HOPPER_SLOT_COUNT],
        None,
        0.0,
        0.0,
    );
    assert_valid_batches(&hop_batches, false);
    let hop_tex = hop_batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::Hopper)
        .map(|(_, l)| l)
        .unwrap();
    assert_eq!(quad_uvs(hop_tex, 0), UV_HOPPER_BG);
}

#[test]
fn beacon_tiers_buttons_slots_and_confirm_gating() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = beacon_origin(res);

    assert_eq!(beacon_slot_pos(0), Some((136, 110)));
    assert_eq!(beacon_slot_pos(1), Some((36, 137)));
    assert_eq!(beacon_slot_pos(28), Some((36, 195)));
    assert_eq!(beacon_slot_pos(36), Some((180, 195)));

    assert_all_slots_hit_test(
        res,
        (gui_left, gui_top),
        BEACON_WIDTH,
        BEACON_HEIGHT,
        &BEACON_SLOT_POSITIONS,
        beacon_slot_at,
    );

    let mut state = BeaconUiState {
        levels: 4,
        primary_effect: 0,
        secondary_effect: 0,
        has_payment: false,
        payment_hint_icons: [None, None, None, None],
    };

    // Confirm disabled without payment & primary effect
    assert_eq!(
        beacon_click_at(res, &state, ((gui_left + 164 + 10) as f32) * gui_scale, ((gui_top + 107 + 10) as f32) * gui_scale),
        None
    );
    // Cancel always enabled
    assert_eq!(
        beacon_click_at(res, &state, ((gui_left + 190 + 10) as f32) * gui_scale, ((gui_top + 107 + 10) as f32) * gui_scale),
        Some(BeaconAction::Cancel)
    );
    // Select Speed (53, 22)
    let action = beacon_click_at(
        res,
        &state,
        ((gui_left + 53 + 10) as f32) * gui_scale,
        ((gui_top + 22 + 10) as f32) * gui_scale,
    );
    assert_eq!(action, Some(BeaconAction::SelectPrimary(BEACON_EFFECT_SPEED)));
    state.apply_action(action.unwrap());

    // Select Speed II secondary (168, 47) now that primary is Speed and levels == 4
    let sec_action = beacon_click_at(
        res,
        &state,
        ((gui_left + 168 + 10) as f32) * gui_scale,
        ((gui_top + 47 + 10) as f32) * gui_scale,
    );
    assert_eq!(sec_action, Some(BeaconAction::SelectSecondary(BEACON_EFFECT_SPEED)));
    state.apply_action(sec_action.unwrap());

    // With payment present, confirm is enabled
    state.has_payment = true;
    assert_eq!(
        beacon_click_at(res, &state, ((gui_left + 164 + 10) as f32) * gui_scale, ((gui_top + 107 + 10) as f32) * gui_scale),
        Some(BeaconAction::Confirm {
            primary_effect: BEACON_EFFECT_SPEED,
            secondary_effect: BEACON_EFFECT_SPEED,
        })
    );

    let slots = vec![SlotItem::default(); BEACON_SLOT_COUNT];
    let batches = build_beacon_screen(
        res,
        &state,
        &slots,
        None,
        ((gui_left + 168 + 10) as f32) * gui_scale,
        ((gui_top + 47 + 10) as f32) * gui_scale,
    );
    assert_valid_batches(&batches, false);
}

#[test]
fn merchant_recipes_arrows_locked_cross_and_slots() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = merchant_origin(res);

    assert_eq!(merchant_slot_pos(0), Some((36, 53)));
    assert_eq!(merchant_slot_pos(1), Some((62, 53)));
    assert_eq!(merchant_slot_pos(2), Some((120, 53)));
    assert_eq!(merchant_slot_pos(3), Some((8, 84)));
    assert_eq!(merchant_slot_pos(38), Some((152, 142)));

    assert_all_slots_hit_test(
        res,
        (gui_left, gui_top),
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &MERCHANT_SLOT_POSITIONS,
        merchant_slot_at,
    );

    let mut state = MerchantUiState {
        title: "Librarian".to_string(),
        recipes: vec![
            MerchantRecipeUi {
                buy_first: SlotItem::swatch(388, 12, [0.1, 0.8, 0.3, 1.0], "Emerald"),
                buy_second: Some(SlotItem::swatch(340, 1, [0.5, 0.3, 0.2, 1.0], "Book")),
                sell: SlotItem::swatch(403, 1, [0.7, 0.4, 0.9, 1.0], "Enchanted Book"),
                uses: 0,
                max_uses: 7,
                is_disabled: false,
            },
            MerchantRecipeUi {
                buy_first: SlotItem::swatch(339, 24, [0.9, 0.9, 0.9, 1.0], "Paper"),
                buy_second: None,
                sell: SlotItem::swatch(388, 1, [0.1, 0.8, 0.3, 1.0], "Emerald"),
                uses: 7,
                max_uses: 7,
                is_disabled: true,
            },
        ],
        selected_recipe: 0,
    };

    // On recipe 0: Prev disabled, Next enabled
    assert_eq!(
        merchant_click_at(res, &state, ((gui_left + 17 + 6) as f32) * gui_scale, ((gui_top + 23 + 9) as f32) * gui_scale),
        None
    );
    assert_eq!(
        merchant_click_at(res, &state, ((gui_left + 147 + 6) as f32) * gui_scale, ((gui_top + 23 + 9) as f32) * gui_scale),
        Some(MerchantAction::NextRecipe)
    );
    state.apply_action(MerchantAction::NextRecipe);
    assert_eq!(state.selected_recipe, 1);

    // On recipe 1 (locked): Prev enabled, Next disabled, double red X emitted from Anvil sheet
    assert_eq!(
        merchant_click_at(res, &state, ((gui_left + 17 + 6) as f32) * gui_scale, ((gui_top + 23 + 9) as f32) * gui_scale),
        Some(MerchantAction::PreviousRecipe)
    );
    assert_eq!(
        merchant_click_at(res, &state, ((gui_left + 147 + 6) as f32) * gui_scale, ((gui_top + 23 + 9) as f32) * gui_scale),
        None
    );

    let slots = vec![SlotItem::default(); MERCHANT_SLOT_COUNT];
    let locked_batches = build_merchant_screen(
        res,
        &state,
        &slots,
        None,
        ((gui_left + 83 + 10) as f32) * gui_scale,
        ((gui_top + 21 + 10) as f32) * gui_scale,
    );
    assert_valid_batches(&locked_batches, false);
    let villager_list = locked_batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::Villager)
        .map(|(_, l)| l)
        .expect("locked villager recipe must render on ScreenTexture::Villager");
    // 1 panel + 2 prev/next arrows + 2 locked red X crosses = 5 quads on Villager
    assert_eq!(villager_list.quad_count(), 5);
    let uv_villager_cross = sprite_uv(212, 0, 28, 21);
    assert_eq!(quad_uvs(villager_list, 3), uv_villager_cross);
    assert_eq!(quad_uvs(villager_list, 4), uv_villager_cross);

    let has_locked_tooltip = locked_batches.batches.iter().any(|(t, list)| {
        *t == ScreenTexture::Solid && list.vertices.iter().any(|v| v.color == TOOLTIP_BG_COLOR)
    });
    assert!(has_locked_tooltip, "hovering locked red X must draw vanilla tooltip");
}

#[test]
fn brewing_bubble_cycle_and_uv_bounds_across_full_range() {
    let res = calc_gui_scale(1280, 720, 0);
    let slots = vec![SlotItem::default(); BREWING_SLOT_COUNT];
    let expected_bubbles = [29, 24, 20, 16, 11, 6, 0];

    for step in 0..7u16 {
        let brew_time = 2 + step * 2;
        let state = BrewingUiState {
            title: "Brewing Stand".to_string(),
            brew_time,
        };
        assert_eq!(state.bubble_height_px(), expected_bubbles[((brew_time / 2) % 7) as usize]);
        let batches = build_brewing_screen(res, &state, &slots, None, 0.0, 0.0);
        assert_valid_batches(&batches, false);
    }

    // Clamped above 400 and boundary at 1 tick remaining (arrow = 27px)
    let almost_done = BrewingUiState {
        title: String::new(),
        brew_time: 1,
    };
    assert_eq!(almost_done.arrow_height_px(), 27);
    let overflow = BrewingUiState {
        title: String::new(),
        brew_time: 999,
    };
    assert_eq!(overflow.arrow_height_px(), 0);
    assert_valid_batches(&build_brewing_screen(res, &overflow, &slots, None, 0.0, 0.0), false);
}

#[test]
fn anvil_rename_field_editing_and_beacon_tier_progression() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;

    // Anvil rename field enforces 30-char limit and clears when slot 0 empties
    let mut anvil = AnvilUiState::new();
    let sword = SlotItem::swatch(276, 1, [0.3, 0.9, 0.9, 1.0], "Sword");
    anvil.sync_input_slot(Some(&sword));
    anvil.name_field.set_focused(true);
    for _ in 0..50 {
        anvil.name_field.handle_char('x');
    }
    assert_eq!(anvil.name_field.char_len(), ANVIL_RENAME_MAX_LEN);
    anvil.sync_input_slot(None);
    assert!(!anvil.name_field.enabled);
    // Exact vanilla `GuiRepair.java:41, 147-154`: `canLoseFocus = false`, focus stays true while disabled.
    assert!(anvil.name_field.is_focused);
    assert_eq!(anvil.name_field.text(), "");

    // Pass 14 1:1 checks:
    // 1. Enchanting Table row 2 (requires 3 lapis) with level_cost=2, player_level=2, lapis=3 MUST be selectable
    //    even though player_level (2) < lapis_req (3) (`ContainerEnchantment.java:193`, `GuiEnchantment.java:158`).
    let mut ench = EnchantingUiState::default();
    ench.player_level = 2;
    ench.options[2].level_cost = 2;
    ench.options[2].clue_name = Some("Sharpness I".to_string());
    assert!(ench.is_option_selectable_with_lapis(2, 3));
    let tip = ench.option_tooltip_lines_with_lapis(2, 3).expect("expected tooltip lines");
    assert!(
        tip.iter().any(|l| l.starts_with("§7") && l.contains("Enchantment Levels")),
        "expected gray Enchantment Levels line when player_level >= level_cost, got {:?}",
        tip
    );
    // 2. Beacon button tooltip still renders when holding an item on cursor (`GuiBeacon.java:142-147`)
    let beacon_state = BeaconUiState {
        levels: 1,
        primary_effect: BEACON_EFFECT_SPEED,
        ..BeaconUiState::default()
    };
    let (beacon_left, beacon_top) = beacon_origin(res);
    let speed_x = ((beacon_left + 53 + 10) as f32) * gui_scale;
    let speed_y = ((beacon_top + 22 + 10) as f32) * gui_scale;
    let held = SlotItem::swatch(264, 1, [0.2, 0.9, 0.9, 1.0], "Diamond");
    let batches_no_cursor = build_beacon_screen(res, &beacon_state, &[], None, speed_x, speed_y);
    let batches_with_cursor =
        build_beacon_screen(res, &beacon_state, &[], Some(&held), speed_x, speed_y);
    assert!(
        batches_with_cursor.total_quad_count() >= batches_no_cursor.total_quad_count(),
        "Beacon button tooltip must still render while holding cursor item"
    );

    // Beacon tier progression: tier 0 unlocks at levels>=1, tier 1 at >=2, tier 2 at >=3, secondary at >=4
    let (gui_left, gui_top) = beacon_origin(res);
    let tier_probes = [
        (1u8, 53, 22, BeaconAction::SelectPrimary(BEACON_EFFECT_SPEED)),
        (2u8, 53, 47, BeaconAction::SelectPrimary(BEACON_EFFECT_RESISTANCE)),
        (3u8, 65, 72, BeaconAction::SelectPrimary(BEACON_EFFECT_STRENGTH)),
        (4u8, 144, 47, BeaconAction::SelectSecondary(BEACON_EFFECT_REGENERATION)),
    ];
    for (req_lvl, bx, by, expected) in tier_probes {
        let locked = BeaconUiState {
            levels: req_lvl - 1,
            ..BeaconUiState::default()
        };
        assert_eq!(
            beacon_click_at(
                res,
                &locked,
                ((gui_left + bx + 10) as f32) * gui_scale,
                ((gui_top + by + 10) as f32) * gui_scale
            ),
            None
        );
        let unlocked = BeaconUiState {
            levels: req_lvl,
            ..BeaconUiState::default()
        };
        assert_eq!(
            beacon_click_at(
                res,
                &unlocked,
                ((gui_left + bx + 10) as f32) * gui_scale,
                ((gui_top + by + 10) as f32) * gui_scale
            ),
            Some(expected)
        );
    }
}

#[test]
fn textured_items_cursor_item_and_zero_resolution_safety() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let zero = ScaledResolution {
        display_width: 0,
        display_height: 0,
        scaled_width: 0,
        scaled_height: 0,
        scaled_width_d: 0.0,
        scaled_height_d: 0.0,
        scale_factor: 0,
    };

    assert!(build_anvil_screen(zero, &AnvilUiState::default(), &[], None, 0.0, 0.0, 0.0).is_empty());
    assert!(build_enchanting_screen(zero, &EnchantingUiState::default(), &[], None, 0.0, 0.0).is_empty());
    assert!(build_brewing_screen(zero, &BrewingUiState::default(), &[], None, 0.0, 0.0).is_empty());
    assert!(build_dispenser_screen(zero, "Dispenser", &[], None, 0.0, 0.0).is_empty());
    assert!(build_hopper_screen(zero, "Item Hopper", &[], None, 0.0, 0.0).is_empty());
    assert!(build_beacon_screen(zero, &BeaconUiState::default(), &[], None, 0.0, 0.0).is_empty());
    assert!(build_merchant_screen(zero, &MerchantUiState::default(), &[], None, 0.0, 0.0).is_empty());

    let mut slots = vec![SlotItem::default(); DISPENSER_SLOT_COUNT];
    slots[0] = SlotItem::textured(
        262,
        64,
        ItemIconAtlas::Items,
        [0.0, 0.0, 0.0625, 0.0625],
        "Arrow",
    );
    slots[1] = SlotItem::textured(
        46,
        16,
        ItemIconAtlas::Blocks,
        [0.0625, 0.0, 0.125, 0.0625],
        "TNT",
    );
    let cursor = SlotItem::textured(
        264,
        3,
        ItemIconAtlas::Items,
        [0.125, 0.0, 0.1875, 0.0625],
        "Diamond",
    );

    let (gui_left, gui_top) = dispenser_origin(res);
    let batches = build_dispenser_screen(
        res,
        "Dispenser",
        &slots,
        Some(&cursor),
        ((gui_left + 62 + 8) as f32) * gui_scale,
        ((gui_top + 17 + 8) as f32) * gui_scale,
    );
    assert_valid_batches(&batches, true);
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::ItemAtlas));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::BlockAtlas));
}

#[test]
fn anvil_click_name_field_focuses_inside_and_unfocuses_outside() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = anvil_origin(res);
    let mut state = AnvilUiState::new();
    // Exact `GuiRepair.java:41`: `nameField.setCanLoseFocus(false); nameField.setFocused(true);`
    assert!(state.name_field.is_focused);
    assert!(!state.name_field.can_lose_focus);
    let sword = SlotItem::swatch(276, 1, [0.3, 0.9, 0.9, 1.0], "Diamond Sword");
    state.sync_input_slot(Some(&sword));
    assert!(state.name_field.enabled);
    assert!(state.name_field.is_focused);

    // Inside (62, 24, 103, 12) -> focuses & returns true
    assert!(anvil_click_name_field(
        res,
        &mut state,
        ((gui_left + 62) as f32) * gui_scale,
        ((gui_top + 24) as f32) * gui_scale
    ));
    assert!(state.name_field.is_focused);

    // Far right interior edge (62 + 102, 24 + 11) -> stays focused & returns true
    assert!(anvil_click_name_field(
        res,
        &mut state,
        ((gui_left + 164) as f32) * gui_scale,
        ((gui_top + 35) as f32) * gui_scale
    ));
    assert!(state.name_field.is_focused);

    // Outside the text box -> returns false, but stays focused per `can_lose_focus == false`!
    assert!(!anvil_click_name_field(
        res,
        &mut state,
        ((gui_left + 165) as f32) * gui_scale,
        ((gui_top + 28) as f32) * gui_scale
    ));
    assert!(state.name_field.is_focused);

    // NaN coords return false safely without panicking
    assert!(!anvil_click_name_field(res, &mut state, f32::NAN, 10.0));
    assert!(state.name_field.is_focused);

    // If a caller explicitly enables `can_lose_focus = true`, clicking outside unfocuses.
    state.name_field.can_lose_focus = true;
    assert!(!anvil_click_name_field(
        res,
        &mut state,
        ((gui_left + 165) as f32) * gui_scale,
        ((gui_top + 28) as f32) * gui_scale
    ));
    assert!(!state.name_field.is_focused);
}

#[test]
fn horse_inventory_regular_and_chested_donkey_slots_and_batches() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = horse_origin(res);

    // 1. Standard horse (38 slots: saddle, armor, 27 main, 9 hotbar)
    let horse = HorseInventoryState::new();
    assert_eq!(horse.slot_count(), HORSE_BASE_SLOT_COUNT);
    assert_eq!(horse_slot_pos(false, 0), Some((8, 18)));
    assert_eq!(horse_slot_pos(false, 1), Some((8, 36)));
    assert_eq!(horse_slot_pos(false, 2), Some((8, 84)));
    assert_eq!(horse_slot_pos(false, 29), Some((8, 142)));
    assert_eq!(horse_slot_pos(false, 37), Some((152, 142)));
    assert_eq!(horse_slot_pos(false, 38), None);

    for slot in 0..HORSE_BASE_SLOT_COUNT {
        let (sx, sy) = horse_slot_pos(false, slot).unwrap();
        assert_eq!(
            horse_slot_at(res, &horse, ((gui_left + sx + 8) as f32) * gui_scale, ((gui_top + sy + 8) as f32) * gui_scale),
            Some(slot as i16),
            "horse slot {slot}"
        );
    }
    assert_eq!(
        horse_slot_at(res, &horse, ((gui_left - 2) as f32) * gui_scale, ((gui_top + 20) as f32) * gui_scale),
        Some(OUTSIDE_CONTAINER_SLOT)
    );
    // Chest area empty on regular horse -> None
    assert_eq!(
        horse_slot_at(res, &horse, ((gui_left + 88) as f32) * gui_scale, ((gui_top + 26) as f32) * gui_scale),
        None
    );

    let horse_slots = vec![SlotItem::default(); HORSE_BASE_SLOT_COUNT];
    let horse_batches = build_horse_inventory_screen(res, &horse, &horse_slots, None, 0.0, 0.0);
    assert_valid_batches(&horse_batches, false);

    // 2. Chested donkey (53 slots: saddle, inactive armor slot 1, 3x5 chest at (80, 18), inv, hotbar)
    let donkey = HorseInventoryState::donkey(true);
    assert_eq!(donkey.slot_count(), HORSE_CHESTED_SLOT_COUNT);
    assert_eq!(horse_slot_pos(true, 2), Some((80, 18)));
    assert_eq!(horse_slot_pos(true, 16), Some((152, 54)));
    assert_eq!(horse_slot_pos(true, 17), Some((8, 84)));
    assert_eq!(horse_slot_pos(true, 44), Some((8, 142)));
    assert_eq!(horse_slot_pos(true, 52), Some((152, 142)));
    assert_eq!(horse_slot_pos(true, 53), None);

    // Armor slot (8, 36) is disabled on donkey -> None
    assert_eq!(
        horse_slot_at(res, &donkey, ((gui_left + 8 + 8) as f32) * gui_scale, ((gui_top + 36 + 8) as f32) * gui_scale),
        None
    );
    // All chest & player slots hit-test accurately
    for slot in (0..HORSE_CHESTED_SLOT_COUNT).filter(|&i| i != 1) {
        let (sx, sy) = horse_slot_pos(true, slot).unwrap();
        assert_eq!(
            horse_slot_at(res, &donkey, ((gui_left + sx + 8) as f32) * gui_scale, ((gui_top + sy + 8) as f32) * gui_scale),
            Some(slot as i16),
            "donkey slot {slot}"
        );
    }

    let mut donkey_slots = vec![SlotItem::default(); HORSE_CHESTED_SLOT_COUNT];
    donkey_slots[0] = SlotItem::swatch(329, 1, [0.55, 0.3, 0.15, 1.0], "Saddle");
    donkey_slots[2] = SlotItem::swatch(264, 5, [0.3, 0.9, 0.9, 1.0], "Diamond");
    let donkey_batches = build_horse_inventory_screen(
        res,
        &donkey,
        &donkey_slots,
        None,
        ((gui_left + 80 + 8) as f32) * gui_scale,
        ((gui_top + 18 + 8) as f32) * gui_scale,
    );
    assert_valid_batches(&donkey_batches, false);
}

#[test]
fn command_block_screen_clicks_toggle_and_batches() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let mut state = CommandBlockScreenState::new("/say hi", "Last run ok", true);
    assert_eq!(state.output_toggle_label(), "O");
    assert!(state.command_field.is_focused);

    // Clicking output toggle switches "O" -> "X" and unfocuses command field
    let (ox, oy, ow, oh) = command_block_output_toggle_rect(res);
    let act = command_block_click_at(
        res,
        &mut state,
        ((ox + ow / 2) as f32) * gui_scale,
        ((oy + oh / 2) as f32) * gui_scale,
    );
    assert_eq!(act, Some(CommandBlockAction::ToggleTrackOutput(false)));
    assert_eq!(state.output_toggle_label(), "X");
    assert!(!state.command_field.is_focused);

    // Clicking command field refocuses it
    let (fx, fy, fw, fh) = command_block_field_rect(res);
    assert_eq!(
        command_block_click_at(
            res,
            &mut state,
            ((fx + fw / 2) as f32) * gui_scale,
            ((fy + fh / 2) as f32) * gui_scale,
        ),
        Some(CommandBlockAction::FocusCommandField)
    );
    assert!(state.command_field.is_focused);

    // Done and Cancel buttons
    let (dx, dy, dw, dh) = command_block_done_rect(res);
    assert_eq!(
        command_block_click_at(
            res,
            &mut state,
            ((dx + dw / 2) as f32) * gui_scale,
            ((dy + dh / 2) as f32) * gui_scale,
        ),
        Some(CommandBlockAction::Done)
    );
    let (cx, cy, cw, ch) = command_block_cancel_rect(res);
    assert_eq!(
        command_block_click_at(
            res,
            &mut state,
            ((cx + cw / 2) as f32) * gui_scale,
            ((cy + ch / 2) as f32) * gui_scale,
        ),
        Some(CommandBlockAction::Cancel)
    );

    let batches = build_command_block_screen(
        res,
        &state,
        ((dx + dw / 2) as f32) * gui_scale,
        ((dy + dh / 2) as f32) * gui_scale,
        0.25,
    );
    assert_valid_batches(&batches, false);
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::GuiWidgets));
    assert!(batches.batches.iter().any(|(t, _)| *t == ScreenTexture::FontAscii));

    // Blank command disables Done button (`GuiCommandBlock.java:48, 85`) and displays "-" output
    let mut blank_cb = CommandBlockScreenState::new("   ", "", false);
    assert!(!blank_cb.is_done_enabled());
    assert_eq!(blank_cb.displayed_previous_output(), "-");
    assert_eq!(
        command_block_click_at(
            res,
            &mut blank_cb,
            ((dx + dw / 2) as f32) * gui_scale,
            ((dy + dh / 2) as f32) * gui_scale,
        ),
        None
    );
}

#[test]
fn extra_containers_alpha_masked_glint_beacon_icons_and_sga_rng() {
    let res = calc_gui_scale(1280, 720, 0);

    // 1. Enchanted item uses alpha-masked glint in ItemAtlas (never a solid purple square)
    let mut slots = vec![SlotItem::default(); DISPENSER_SLOT_COUNT];
    let mut sword = SlotItem::textured(
        276,
        1,
        ItemIconAtlas::Items,
        [0.0, 0.0, 0.0625, 0.0625],
        "Diamond Sword",
    );
    sword.has_glint = true;
    sword.durability_frac = Some(0.5);
    slots[0] = sword;

    let batches = build_dispenser_screen(res, "Dispenser", &slots, None, 0.0, 0.0);
    assert_valid_batches(&batches, true);
    let item_batch = batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::ItemAtlas)
        .map(|(_, l)| l)
        .expect("expected ItemAtlas batch");
    assert_eq!(item_batch.quad_count(), 2, "base icon + alpha-masked glint quad");
    assert_eq!(quad_uvs(item_batch, 0), quad_uvs(item_batch, 1));
    assert_eq!(item_batch.vertices[4].color, ITEM_GLINT_ALPHA_MASKED_COLOR);

    // 2. Beacon emits exact vanilla `inventory.png` 18x18 potion icons
    let beacon_state = BeaconUiState {
        levels: 4,
        primary_effect: BEACON_EFFECT_SPEED,
        secondary_effect: BEACON_EFFECT_REGENERATION,
        has_payment: true,
        payment_hint_icons: [None, None, None, None],
    };
    let beacon_batches = build_beacon_screen(
        res,
        &beacon_state,
        &vec![SlotItem::default(); BEACON_SLOT_COUNT],
        None,
        0.0,
        0.0,
    );
    assert_valid_batches(&beacon_batches, false);
    let icon_batch = beacon_batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::GuiInventory)
        .map(|(_, l)| l)
        .expect("expected GuiInventory batch for beacon potion icons");
    // 5 primary + 2 secondary (Regeneration + Speed II) = 7 potion icons
    assert_eq!(icon_batch.quad_count(), 7);
    assert_eq!(quad_uvs(icon_batch, 0), sprite_uv(0, 198, 18, 18)); // Speed
    assert_eq!(quad_uvs(icon_batch, 1), sprite_uv(36, 198, 18, 18)); // Haste
    assert_eq!(quad_uvs(icon_batch, 2), sprite_uv(108, 216, 18, 18)); // Resistance
    assert_eq!(quad_uvs(icon_batch, 3), sprite_uv(36, 216, 18, 18)); // Jump Boost
    assert_eq!(quad_uvs(icon_batch, 4), sprite_uv(72, 198, 18, 18)); // Strength
    assert_eq!(quad_uvs(icon_batch, 5), sprite_uv(126, 198, 18, 18)); // Regeneration
    assert_eq!(quad_uvs(icon_batch, 6), sprite_uv(0, 198, 18, 18)); // Speed II

    // 3. JavaLcg / EnchantmentNameParts produces deterministic 3-4 word phrases
    let mut rng_a = valkyria_core::JavaLcg::new(12345);
    let mut rng_b = valkyria_core::JavaLcg::new(12345);
    for _ in 0..3 {
        let a = generate_enchant_rune_phrase_from_rng(&mut rng_a);
        let b = generate_enchant_rune_phrase_from_rng(&mut rng_b);
        assert_eq!(a, b);
        let wc = a.split_whitespace().count();
        assert!((3..=4).contains(&wc));
    }
}

#[test]
fn enchanting_translates_container_keys_renders_sga_runes_bounded_and_book_sprite() {
    let _guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = enchanting_origin(res);

    // 1. Raw vanilla translation keys resolve cleanly instead of leaking "container.*" / "entity.*"
    assert_eq!(resolve_container_title("container.enchant", "container.enchant", "Enchant"), "Enchant");
    assert_eq!(resolve_container_title("container.furnace", "container.furnace", "Furnace"), "Furnace");
    assert_eq!(resolve_container_title("container.repair", "container.repair", "Repair & Name"), "Repair & Name");
    assert_eq!(resolve_container_title("container.brewing", "container.brewing", "Brewing Stand"), "Brewing Stand");
    assert_eq!(resolve_container_title("container.dispenser", "container.dispenser", "Dispenser"), "Dispenser");
    assert_eq!(resolve_container_title("container.dropper", "container.dropper", "Dropper"), "Dropper");
    assert_eq!(resolve_container_title("container.hopper", "container.hopper", "Item Hopper"), "Item Hopper");
    assert_eq!(resolve_container_title("container.beacon", "container.beacon", "Beacon"), "Beacon");
    assert_eq!(resolve_container_title("container.chest", "container.chest", "Chest"), "Chest");
    assert_eq!(resolve_container_title("container.chestDouble", "container.chestDouble", "Large Chest"), "Large Chest");
    assert_eq!(resolve_container_title("container.crafting", "container.crafting", "Crafting"), "Crafting");
    assert_eq!(resolve_container_title("entity.Villager.name", "entity.Villager.name", "Villager"), "Villager");
    assert_eq!(resolve_container_title("entity.horse.name", "entity.horse.name", "Horse"), "Horse");
    assert_eq!(resolve_container_title("My Custom Anvil", "container.repair", "Repair & Name"), "My Custom Anvil");

    // 2. Enchanting table with raw "container.enchant" title + 3 long rune offers
    let state = EnchantingUiState {
        title: "container.enchant".to_string(),
        options: [
            EnchantmentOption {
                level_cost: 6,
                lapis_cost: 1,
                rune_text: "fiddle of water scrolls".to_string(),
                clue_name: Some("Sharpness I".to_string()),
            },
            EnchantmentOption {
                level_cost: 17,
                lapis_cost: 2,
                rune_text: "xyzzy earth enchant galvanize".to_string(),
                clue_name: Some("Unbreaking II".to_string()),
            },
            EnchantmentOption {
                level_cost: 30,
                lapis_cost: 3,
                rune_text: "embiggen galvanize elemental humanoid".to_string(),
                clue_name: Some("Efficiency IV".to_string()),
            },
        ],
        player_level: 20,
        lapis_count: 2,
        creative_mode: false,
        xp_seed: 42,
    };
    let (b1x, b1y, _, _) = enchanting_button_rect(1).unwrap();
    let slots = vec![SlotItem::default(); ENCHANTING_SLOT_COUNT];
    let batches = build_enchanting_screen(
        res,
        &state,
        &slots,
        None,
        ((gui_left + b1x + 10) as f32) * gui_scale,
        ((gui_top + b1y + 9) as f32) * gui_scale,
    );
    assert_valid_batches(&batches, false);

    // Level costs ("6", "17", "30") are in FontAscii (5 digits * 2 shadow+fg = 10 quads)
    // merged with "Enchant" (7) + "Inventory" (9) = 26 quads (zero English rune words in FontAscii!).
    let first_font_quads = batches
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::FontAscii)
        .map(|(_, l)| l.quad_count())
        .expect("missing FontAscii batch");
    assert_eq!(
        first_font_quads,
        10 + 7 + 9,
        "FontAscii must contain only level numbers + translated 'Enchant'/'Inventory' labels, never English rune words"
    );

    // SGA runes (in textured `FontSga` batch right after EnchantingTable) must contain all 3 vanilla rune colors
    // and stay strictly bounded inside each 108x19 button box & clear of the right level cost badge!
    let ench_idx = batches
        .batches
        .iter()
        .position(|(t, _)| *t == ScreenTexture::EnchantingTable)
        .expect("missing EnchantingTable batch");
    let (sga_tex, sga_book_list) = &batches.batches[ench_idx + 1];
    assert_eq!(*sga_tex, ScreenTexture::FontSga);

    let mut saw_normal = false;
    let mut saw_hover = false;
    let mut saw_disabled = false;
    let mut non_rune_quads = 0usize;

    for q in 0..sga_book_list.quad_count() {
        let base = q * 4;
        let v0 = sga_book_list.vertices[base];
        let v2 = sga_book_list.vertices[base + 2];
        let c = v0.color;
        let gx0 = v0.pos[0] / gui_scale - (gui_left as f32);
        let gy0 = v0.pos[1] / gui_scale - (gui_top as f32);
        let gx1 = v2.pos[0] / gui_scale - (gui_left as f32);
        let gy1 = v2.pos[1] / gui_scale - (gui_top as f32);

        if c == ENCHANT_RUNE_NORMAL_COLOR
            || c == ENCHANT_RUNE_HOVER_COLOR
            || c == ENCHANT_RUNE_DISABLED_COLOR
        {
            if c == ENCHANT_RUNE_NORMAL_COLOR {
                saw_normal = true;
            } else if c == ENCHANT_RUNE_HOVER_COLOR {
                saw_hover = true;
            } else {
                saw_disabled = true;
            }
            assert!(gx0 >= 80.0 - 1e-3 && gx1 <= 166.0 + 1e-3, "SGA rune x [{gx0}, {gx1}] out of [80, 166]");
            assert!(gy0 >= 14.0 - 1e-3 && gy1 <= 71.0 + 1e-3, "SGA rune y [{gy0}, {gy1}] out of button column");
        } else {
            non_rune_quads += 1;
        }
    }
    assert!(saw_normal && saw_hover && saw_disabled, "expected normal, hovered, and disabled SGA rune colors");
    assert_eq!(non_rune_quads, 0, "no fake 2D pixel-art enchanting book quads may be drawn (rendered in 3D via Gui3dBookRender)");

    // With no offers populated, no SGA rune or fake 2D book Solid batch is emitted after EnchantingTable
    let empty_state = EnchantingUiState::default();
    let empty_batches = build_enchanting_screen(res, &empty_state, &slots, None, 0.0, 0.0);
    assert_valid_batches(&empty_batches, false);
    let empty_ench_idx = empty_batches
        .batches
        .iter()
        .position(|(t, _)| *t == ScreenTexture::EnchantingTable)
        .unwrap();
    assert_ne!(
        empty_batches.batches.get(empty_ench_idx + 1).map(|(t, _)| *t),
        Some(ScreenTexture::Solid),
        "empty enchanting table must not emit any fake 2D book solid quads"
    );
}

#[test]
fn enchanting_screen_emits_direct_font_sga_and_respects_live_sga_advances() {
    let res = calc_gui_scale(1280, 720, 0);
    let mut state = EnchantingUiState::default();
    state.player_level = 30;
    state.lapis_count = 3;
    state.options[0] = EnchantmentOption {
        level_cost: 5,
        lapis_cost: 1,
        rune_text: "iiiiii".to_string(),
        clue_name: None,
    };
    let slots = vec![SlotItem::default(); ENCHANTING_SLOT_COUNT];

    // Directly calling `build_enchanting_screen` MUST emit `FontSga` without any post-pass,
    // and MUST emit zero procedural `Solid` SGA quads (only the 1 backdrop gradient quad).
    let batches_default = build_enchanting_screen(res, &state, &slots, None, 0.0, 0.0);
    assert_valid_batches(&batches_default, false);
    let solid_quads: usize = batches_default
        .batches
        .iter()
        .filter(|(t, _)| *t == ScreenTexture::Solid)
        .map(|(_, l)| l.quad_count())
        .sum();
    assert_eq!(solid_quads, 1, "only backdrop gradient should be in Solid (0 procedural SGA rects)");
    let sga_list_default = batches_default
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::FontSga)
        .map(|(_, l)| l)
        .expect("build_enchanting_screen must directly emit ScreenTexture::FontSga");
    assert_eq!(sga_list_default.quad_count(), 6);
    let default_span = sga_list_default.vertices[5 * 4].pos[0] - sga_list_default.vertices[0].pos[0];

    // Installing live custom `ascii_sga.png` advances widens 'i' from 2px -> 7px directly in layout!
    let mut custom_sga = [6.0_f32; 256];
    custom_sga[b'i' as usize] = 7.0;
    crate::quad::set_sga_glyph_advances(&custom_sga);
    let batches_custom = build_enchanting_screen(res, &state, &slots, None, 0.0, 0.0);
    crate::quad::clear_sga_glyph_advances();
    assert_valid_batches(&batches_custom, false);
    let sga_list_custom = batches_custom
        .batches
        .iter()
        .find(|(t, _)| *t == ScreenTexture::FontSga)
        .map(|(_, l)| l)
        .expect("custom SGA batch missing");
    let custom_span = sga_list_custom.vertices[5 * 4].pos[0] - sga_list_custom.vertices[0].pos[0];
    assert!(
        custom_span > default_span * 2.5,
        "live SGA advances must widen glyph spacing directly (default={default_span}, custom={custom_span})"
    );
}
