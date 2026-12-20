use super::*;
use crate::screens::{BUTTON_TEXT_DISABLED, BUTTON_TEXT_HOVERED, UV_BUTTON_DISABLED, UV_BUTTON_HOVERED};

#[test]
fn button_edges_and_slider_endpoints_use_gui_coordinates() {
    assert!(point_in_rect(4, 9, 4, 9, 101, 20));
    assert!(!point_in_rect(105, 9, 4, 9, 101, 20));
    assert!(!point_in_rect(4, 29, 4, 9, 101, 20));
    assert_eq!(buttons::slider_ratio_at(8., 4, 101), 0.);
    assert_eq!(buttons::slider_ratio_at(101., 4, 101), 1.);
    assert_eq!(buttons::slider_ratio_at(f32::NAN, 4, 101), 0.);
    assert_eq!(buttons::button_uv(false, true), UV_BUTTON_DISABLED);
    assert_eq!(buttons::button_text_color(false, true), BUTTON_TEXT_DISABLED);
    assert_eq!(buttons::button_uv(true, true), UV_BUTTON_HOVERED);
    assert_eq!(buttons::button_text_color(true, true), BUTTON_TEXT_HOVERED);
}

#[test]
fn buttons_preserve_caps_and_cover_odd_scaled_widths() {
    for (width, expected_quads) in [(101, 2), (200, 1), (310, 2), (401, 3)] {
        let mut list = UiDrawList::new();
        buttons::push_vanilla_button_bg(&mut list, 5, 6, width, 20, UV_BUTTON_HOVERED, 3.);
        assert_eq!(list.quad_count(), expected_quads);
        let mut left = 15.;
        for quad in list.vertices.chunks_exact(4) {
            assert_eq!(quad[0].pos, [left, 18.]);
            assert!(quad.iter().all(|v| v.uv.iter().all(|x| (0.0..=1.0).contains(x))));
            left = quad[2].pos[0];
        }
        assert_eq!(left, (5 + width) as f32 * 3.);
    }
}

#[test]
fn fractional_background_tiles_keep_scroll_phase_and_color() {
    let mut list = UiDrawList::new();
    background::push_scrolled_background(&mut list, 30, 2, 8, 8, 2., true, 28);
    assert_eq!(list.quad_count(), 4);
    assert_eq!(list.vertices[0].pos, [60., 4.]);
    assert_eq!(list.vertices[0].uv, [30. / 32., 30. / 32.]);
    assert_eq!(list.vertices[14].pos, [76., 20.]);
    assert_eq!(list.vertices[14].uv, [6. / 32., 6. / 32.]);
    assert!(list.vertices.iter().all(|v| v.color == background::OPTIONS_BG_RECESSED_TINT));
}

#[test]
fn skin_packet_and_settings_adapters_toggle_and_render_the_same_layers() {
    use crate::{extra_menus as packet, settings_screens as options};
    let _guard = crate::i18n_bridge::test_read_guard();
    for (width, height, scale) in [(640, 480, 2), (1280, 720, 0), (1920, 1080, 2)] {
        let res = ScaledResolution::new(width, height, scale, false);
        let mut state = packet::SkinCustomizationState::from_bitmask(0xD5);
        let mut values = options::SkinCustomizationValues::from_bitmask(0xD5);
        for part in packet::SkinPart::ALL {
            let (x, y, w, h) = packet::skin_part_rect(res, part);
            let mouse_x_px = (x + w / 2) as f32 * res.scale_factor as f32;
            let mouse_y_px = (y + h / 2) as f32 * res.scale_factor as f32;
            let action = packet::skin_customization_click_at(res, &state, mouse_x_px, mouse_y_px).unwrap();
            assert_eq!(options::skin_customization_click_at(res, &values, mouse_x_px, mouse_y_px), Some(action));
            assert_eq!(state.apply(action), values.apply(action));
            assert_eq!(state.bitmask(), values.bitmask());
        }
        let a = packet::build_skin_customization_screen(res, &state, 0., 0.);
        let b = options::build_skin_customization_screen(res, &values, 0., 0.);
        assert_eq!(a.batches.len(), b.batches.len());
        for ((ta, da), (tb, db)) in a.batches.iter().zip(&b.batches) {
            assert_eq!(ta, tb);
            assert_eq!(da.vertices, db.vertices);
            assert_eq!(da.indices, db.indices);
        }
    }
}

#[test]
fn enchantment_hover_and_activation_keep_distinct_affordability_rules() {
    use crate::{containers_ui as preview, extra_containers_ui as live};
    let res = ScaledResolution::new(1280, 720, 0, false);
    let (left, top) = live::enchanting_origin(res);
    let mut state = live::EnchantingUiState { player_level: 5, ..Default::default() };
    for row in 0..3 {
        state.options[row].level_cost = 5;
        state.lapis_count = row as u8;
        let (x, y, _, _) = live::enchanting_button_rect(row).unwrap();
        let px = (left + x + 1) as f32 * res.scale_factor as f32;
        let py = (top + y + 1) as f32 * res.scale_factor as f32;
        assert_eq!(live::enchanting_button_at(res, px, py), Some(row));
        assert_eq!(preview::enchanting_hit_at(res, px, py), Some(preview::EnchantingHit::EnchantOption(row)));
        assert_eq!(live::enchanting_click_at(res, &state, px, py), None);
        state.lapis_count += 1;
        assert_eq!(live::enchanting_click_at(res, &state, px, py), Some(live::EnchantingAction::Enchant(row)));
    }
}

#[test]
fn cursor_and_slot_use_the_same_two_layer_glint_order() {
    use crate::{ScreenDrawBatches, ScreenTexture, SlotItem, screens::ITEM_GLINT_MASKED_COLOR};
    let item = SlotItem {
        item_id: 383,
        count: 1,
        uv: Some([0., 0., 0.125, 0.125]),
        overlay_uv: Some([0.125, 0., 0.25, 0.125]),
        has_glint: true,
        ..Default::default()
    };
    let mut slots = ScreenDrawBatches::new();
    items::draw_items_in_slots(&mut slots, 10, 20, &[(1, 2)], std::slice::from_ref(&item), 2.);
    let mut cursor = ScreenDrawBatches::new();
    let res = ScaledResolution::new(1280, 720, 2, false);
    items::draw_cursor_and_tooltip(&mut cursor, res, Some(&item), None, Some((19, 30)));
    assert_eq!(cursor.batches.len(), 1);
    assert_eq!(slots.batches.len(), 1);
    assert_eq!(cursor.batches[0].0, ScreenTexture::ItemAtlas);
    let draw = &cursor.batches[0].1;
    assert_eq!(draw.quad_count(), 4);
    assert_eq!(draw.vertices, slots.batches[0].1.vertices);
    for (base, glint) in draw.vertices[..8].iter().zip(&draw.vertices[8..]) {
        assert_eq!(base.uv, glint.uv);
        assert_eq!(glint.color, ITEM_GLINT_MASKED_COLOR);
    }
}
