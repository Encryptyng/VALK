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
            let valid = if c == 3 && v.uv[0] >= 0.0 {
                (0.0..=1.0).contains(&v.color[c]) || v.color[c] == -1.0
            } else {
                (0.0..=1.0).contains(&v.color[c])
            };
            assert!(
                valid,
                "vertex {i} color[{c}] out of valid range: {}",
                v.color[c]
            );
        }
    }
}

fn assert_valid_batches(batches: &ScreenDrawBatches) {
    assert!(!batches.is_empty(), "screen batches must not be empty");
    for (i, (_, list)) in batches.batches.iter().enumerate() {
        assert!(!list.is_empty(), "batch {i} should be pruned if empty");
        assert_valid_draw_list(list);
    }
}

fn assert_non_overlapping_slots(name: &str, positions: &[(i32, i32)], width: i32, height: i32) {
    for (i, &(x1, y1)) in positions.iter().enumerate() {
        assert!(
            x1 >= 1 && x1 + 17 <= width && y1 >= 1 && y1 + 17 <= height,
            "{name} slot {i} at ({x1}, {y1}) exceeds panel {width}x{height}"
        );
        for (j, &(x2, y2)) in positions.iter().enumerate().skip(i + 1) {
            let disjoint = (x1 - x2).abs() >= 18 || (y1 - y2).abs() >= 18;
            assert!(
                disjoint,
                "{name} slots {i} ({x1},{y1}) and {j} ({x2},{y2}) overlap!"
            );
        }
    }
}

fn assert_every_slot_hit_tests<F>(
    name: &str,
    res: ScaledResolution,
    gui_left: i32,
    gui_top: i32,
    width: i32,
    height: i32,
    positions: &[(i32, i32)],
    hit_fn: F,
) where
    F: Fn(ScaledResolution, f32, f32) -> Option<i16>,
{
    let gui_scale = res.scale_factor as f32;
    for (slot, &(sx, sy)) in positions.iter().enumerate() {
        // Center, top-left edge (sx - 1, sy - 1), bottom-right edge (sx + 16, sy + 16)
        for (dx, dy) in [(8, 8), (-1, -1), (16, 16)] {
            let mx = ((gui_left + sx + dx) as f32) * gui_scale;
            let my = ((gui_top + sy + dy) as f32) * gui_scale;
            assert_eq!(
                hit_fn(res, mx, my),
                Some(slot as i16),
                "{name} slot {slot} failed hit-test at offset ({dx},{dy})"
            );
        }
    }
    // Outside all 4 sides -> Some(-999)
    assert_eq!(
        hit_fn(res, ((gui_left - 1) as f32) * gui_scale, ((gui_top + 20) as f32) * gui_scale),
        Some(OUTSIDE_CONTAINER_SLOT)
    );
    assert_eq!(
        hit_fn(res, ((gui_left + width) as f32) * gui_scale, ((gui_top + 20) as f32) * gui_scale),
        Some(OUTSIDE_CONTAINER_SLOT)
    );
    assert_eq!(
        hit_fn(res, ((gui_left + 20) as f32) * gui_scale, ((gui_top - 1) as f32) * gui_scale),
        Some(OUTSIDE_CONTAINER_SLOT)
    );
    assert_eq!(
        hit_fn(res, ((gui_left + 20) as f32) * gui_scale, ((gui_top + height) as f32) * gui_scale),
        Some(OUTSIDE_CONTAINER_SLOT)
    );
    // NaN mouse -> None safely
    assert_eq!(hit_fn(res, f32::NAN, 50.0), None);
}

#[test]
fn creative_inventory_tabs_catalog_search_and_scrollbar_bounds() {
    // 1. All 12 tabs exist, have non-overlapping hit rects, and every item tab is populated
    assert_eq!(CreativeTab::ALL.len(), 12);
    for (i, &tab_a) in CreativeTab::ALL.iter().enumerate() {
        let (ax, ay, aw, ah) = creative_tab_rect(tab_a);
        assert_eq!(aw, CREATIVE_TAB_WIDTH);
        assert_eq!(ah, CREATIVE_TAB_HEIGHT);
        for &tab_b in CreativeTab::ALL.iter().skip(i + 1) {
            let (bx, by, bw, bh) = creative_tab_rect(tab_b);
            let disjoint = ax + aw <= bx || bx + bw <= ax || ay + ah <= by || by + bh <= ay;
            assert!(disjoint, "Creative tabs {tab_a:?} and {tab_b:?} overlap");
        }
        if tab_a != CreativeTab::SurvivalInventory {
            let items = creative_catalog_for_tab(tab_a, "");
            assert!(!items.is_empty(), "Creative tab {tab_a:?} must not be empty");
        }
    }

    // BuildingBlocks must have > 45 items so scrollbar scrolling is exercised
    let mut state = CreativeInventoryState::new();
    assert_eq!(state.active_tab, CreativeTab::BuildingBlocks);
    assert!(
        state.filtered_items().len() > CREATIVE_VISIBLE_SLOTS,
        "BuildingBlocks should exceed 45 slots to exercise scrolling"
    );
    let max_rows = state.max_scroll_rows();
    assert!(max_rows > 0);
    assert_eq!(state.top_row(), 0);

    // Scrollbar clamping & NaN safety
    state.set_scroll_ratio(-5.0);
    assert_eq!(state.scroll_ratio, 0.0);
    assert_eq!(state.top_row(), 0);

    state.set_scroll_ratio(99.0);
    assert_eq!(state.scroll_ratio, 1.0);
    assert_eq!(state.top_row(), max_rows);

    state.set_scroll_ratio(f32::NAN);
    assert_eq!(state.scroll_ratio, 0.0);
    assert_eq!(state.top_row(), 0);

    // Row-by-row scrolling advances visible items and clamps cleanly at bounds
    let first_item_top = state.visible_item_at(0).unwrap();
    state.scroll_by_rows(1);
    assert_eq!(state.top_row(), 1);
    let first_item_row1 = state.visible_item_at(0).unwrap();
    assert_ne!(first_item_top, first_item_row1);
    assert_eq!(first_item_row1, state.filtered_items()[9]);
    state.scroll_by_rows(999);
    assert_eq!(state.top_row(), max_rows);
    state.scroll_by_rows(-999);
    assert_eq!(state.top_row(), 0);

    // Search tab filters case-insensitively across all tabs by name or numeric ID
    state.select_tab(CreativeTab::Search);
    assert!(state.search_focused);
    assert_eq!(state.filtered_items().len(), CREATIVE_CATALOG.len());

    for ch in "diamond sword".chars() {
        state.push_search_char(ch);
    }
    let sword_matches = state.filtered_items();
    assert!(sword_matches.iter().any(|i| i.item_id == 276 && i.name == "Diamond Sword"));
    assert!(sword_matches.len() < 5);

    state.clear_search();
    for ch in "383".chars() {
        state.push_search_char(ch);
    }
    let egg_matches = state.filtered_items();
    assert!(egg_matches.len() >= 10, "numeric ID 383 search must find spawn eggs");
    assert!(egg_matches.iter().all(|i| i.item_id == 383));

    // Non-overlapping hit-testing across tabs, 45 catalog slots, 9 hotbar slots, trash, scrollbar, search box
    state.clear_search();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = creative_origin(res);

    // All 12 tabs hit-test cleanly
    for tab in CreativeTab::ALL {
        let (tx, ty, tw, th) = creative_tab_rect(tab);
        let mx = ((gui_left + tx + tw / 2) as f32) * gui_scale;
        let my = ((gui_top + ty + th / 2) as f32) * gui_scale;
        assert_eq!(
            creative_click_at(res, &state, mx, my),
            Some(CreativeClickAction::SelectTab(tab))
        );
    }

    // Search box hit-tests when on Search tab
    let (sx, sy, sw, sh) = creative_search_box_rect();
    assert_eq!(
        creative_click_at(
            res,
            &state,
            ((gui_left + sx + sw / 2) as f32) * gui_scale,
            ((gui_top + sy + sh / 2) as f32) * gui_scale
        ),
        Some(CreativeClickAction::FocusSearchBar)
    );

    // All 45 visible catalog slots hit-test to their exact item_id & damage
    for slot in 0..CREATIVE_VISIBLE_SLOTS {
        let (cx, cy) = creative_catalog_slot_pos(slot).unwrap();
        let expected = state.visible_item_at(slot).unwrap();
        assert_eq!(
            creative_click_at(res, &state, ((gui_left + cx + 8) as f32) * gui_scale, ((gui_top + cy + 8) as f32) * gui_scale),
            Some(CreativeClickAction::PickCatalogItem {
                item_id: expected.item_id,
                damage: expected.damage,
            })
        );
    }

    // All 9 hotbar slots hit-test cleanly
    for hb in 0..9 {
        let (hx, hy) = creative_hotbar_slot_pos(hb).unwrap();
        assert_eq!(
            creative_click_at(res, &state, ((gui_left + hx + 8) as f32) * gui_scale, ((gui_top + hy + 8) as f32) * gui_scale),
            Some(CreativeClickAction::ClickHotbarSlot(hb))
        );
    }

    // Trash slot does NOT trigger on Search tab (exclusive to SurvivalInventory!)
    let (trx, try_) = creative_trash_slot_pos();
    assert_ne!(
        creative_click_at(res, &state, ((gui_left + trx + 8) as f32) * gui_scale, ((gui_top + try_ + 8) as f32) * gui_scale),
        Some(CreativeClickAction::ClearHotbar)
    );

    // Scrollbar exact vanilla rect (175, 18, 14, 112); top and bottom yield [0.0, 1.0]
    assert_eq!(creative_scrollbar_rect(), (175, 18, 14, 112));
    let (sbx, sby, sbw, sbh) = creative_scrollbar_rect();
    let top_act = creative_click_at(
        res,
        &state,
        ((gui_left + sbx + sbw / 2) as f32) * gui_scale,
        ((gui_top + sby) as f32) * gui_scale,
    );
    let bot_act = creative_click_at(
        res,
        &state,
        ((gui_left + sbx + sbw / 2) as f32) * gui_scale,
        ((gui_top + sby + sbh - 1) as f32) * gui_scale,
    );
    assert_eq!(top_act, Some(CreativeClickAction::DragScrollbar(0.0)));
    assert_eq!(bot_act, Some(CreativeClickAction::DragScrollbar(1.0)));

    // Smooth scrollbar dragging helper (`creative_scrollbar_set_from_mouse_y`)
    creative_scrollbar_set_from_mouse_y(
        &mut state,
        res.display_width as f32,
        res.display_height as f32,
        ((gui_top + sby + sbh / 2) as f32) * gui_scale,
    );
    assert!(state.scroll_ratio > 0.35 && state.scroll_ratio < 0.65);

    // Clicking outside 195x136 panel AND outside all 12 tabs yields ClickOutside
    assert_eq!(
        creative_click_at(res, &state, ((gui_left - 10) as f32) * gui_scale, ((gui_top + 50) as f32) * gui_scale),
        Some(CreativeClickAction::ClickOutside)
    );
    assert_eq!(
        creative_click_at(
            res,
            &state,
            ((gui_left + CREATIVE_WIDTH + 5) as f32) * gui_scale,
            ((gui_top + 50) as f32) * gui_scale
        ),
        Some(CreativeClickAction::ClickOutside)
    );

    // Clicking an empty catalog slot (`0..45`) yields ClickEmptyCatalogSlot
    state.select_tab(CreativeTab::Transportation); // 12 items -> slot 12..44 are empty
    let (empty_x, empty_y) = creative_catalog_slot_pos(20).unwrap();
    assert_eq!(
        creative_click_at(
            res,
            &state,
            ((gui_left + empty_x + 8) as f32) * gui_scale,
            ((gui_top + empty_y + 8) as f32) * gui_scale
        ),
        Some(CreativeClickAction::ClickEmptyCatalogSlot)
    );

    // Search max len is 15 & select_tab(Search) clears previous query
    assert_eq!(CREATIVE_SEARCH_MAX_LEN, 15);
    state.select_tab(CreativeTab::Search);
    for _ in 0..25 {
        state.push_search_char('a');
    }
    assert_eq!(state.search_query.len(), 15);
    state.select_tab(CreativeTab::BuildingBlocks);
    state.select_tab(CreativeTab::Search);
    assert!(state.search_query.is_empty());

    // Verify complete catalog count >= 600 & all 7 fixed Creative tab assignments
    assert!(
        CREATIVE_CATALOG.len() >= 600,
        "expected complete 1.8.9 Creative catalog (>= 600), got {}",
        CREATIVE_CATALOG.len()
    );
    let tab_of = |id: u16, dmg: u16| {
        CREATIVE_CATALOG
            .iter()
            .find(|c| c.item_id == id && c.damage == dmg)
            .map(|c| c.tab)
    };
    assert_eq!(tab_of(139, 0), Some(CreativeTab::BuildingBlocks));
    assert_eq!(tab_of(139, 1), Some(CreativeTab::BuildingBlocks));
    assert_eq!(tab_of(146, 0), Some(CreativeTab::Decorations));
    assert_eq!(tab_of(165, 0), Some(CreativeTab::Decorations));
    assert_eq!(tab_of(344, 0), Some(CreativeTab::Materials));
    assert_eq!(tab_of(420, 0), Some(CreativeTab::Tools));
    assert_eq!(tab_of(421, 0), Some(CreativeTab::Tools));
    assert_eq!(tab_of(401, 0), None);
    assert_eq!(tab_of(402, 0), Some(CreativeTab::Misc));

    // Survival tab hit-tests armor + main inv + hotbar + trash without overlap
    state.select_tab(CreativeTab::SurvivalInventory);
    assert_eq!(
        creative_click_at(res, &state, ((gui_left + trx + 8) as f32) * gui_scale, ((gui_top + try_ + 8) as f32) * gui_scale),
        Some(CreativeClickAction::ClearHotbar)
    );
    let mut surv_positions = Vec::new();
    for slot in 5..=35 {
        let pos = creative_survival_slot_pos(slot).unwrap();
        surv_positions.push(pos);
        assert_eq!(
            creative_click_at(
                res,
                &state,
                ((gui_left + pos.0 + 8) as f32) * gui_scale,
                ((gui_top + pos.1 + 8) as f32) * gui_scale
            ),
            Some(CreativeClickAction::ClickSurvivalSlot(slot))
        );
    }
    for hb in 0..9 {
        surv_positions.push(creative_hotbar_slot_pos(hb).unwrap());
    }
    surv_positions.push(creative_trash_slot_pos());
    assert_non_overlapping_slots(
        "CreativeSurvival",
        &surv_positions,
        CREATIVE_WIDTH,
        CREATIVE_HEIGHT,
    );

    // Draw batches for both catalog tab, Search tab, and SurvivalInventory tab are valid & finite
    state.hotbar[0] = SlotItem::swatch(276, 1, [0.3, 0.9, 0.9, 1.0], "Diamond Sword");
    for tab in [
        CreativeTab::BuildingBlocks,
        CreativeTab::Search,
        CreativeTab::Brewing,
        CreativeTab::SurvivalInventory,
    ] {
        state.select_tab(tab);
        let batches = build_creative_screen(
            res,
            &state,
            None,
            ((gui_left + 17) as f32) * gui_scale,
            ((gui_top + 26) as f32) * gui_scale,
            1.2,
        );
        assert_valid_batches(&batches);
    }
}

#[test]
fn crafting_table_3x3_geometry_hit_testing_and_batches() {
    let res = calc_gui_scale(1280, 720, 0);
    let (gui_left, gui_top) = crafting_origin(res);
    assert_eq!(crafting_slot_pos(0), Some((124, 35)));
    assert_eq!(crafting_slot_pos(1), Some((30, 17)));
    assert_eq!(crafting_slot_pos(5), Some((48, 35)));
    assert_eq!(crafting_slot_pos(9), Some((66, 53)));
    assert_eq!(crafting_slot_pos(10), Some((8, 84)));
    assert_eq!(crafting_slot_pos(36), Some((152, 120)));
    assert_eq!(crafting_slot_pos(37), Some((8, 142)));
    assert_eq!(crafting_slot_pos(45), Some((152, 142)));
    assert_eq!(crafting_slot_pos(46), None);

    assert_non_overlapping_slots(
        "CraftingTable",
        &CRAFTING_SLOT_POSITIONS,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
    );
    assert_every_slot_hit_tests(
        "CraftingTable",
        res,
        gui_left,
        gui_top,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &CRAFTING_SLOT_POSITIONS,
        crafting_slot_at,
    );

    let mut slots = vec![SlotItem::default(); CRAFTING_SLOT_COUNT];
    slots[0] = SlotItem::swatch(276, 1, [0.3, 0.9, 0.9, 1.0], "Diamond Sword");
    slots[2] = SlotItem::swatch(264, 1, [0.3, 0.9, 0.9, 1.0], "Diamond");
    slots[5] = SlotItem::swatch(264, 1, [0.3, 0.9, 0.9, 1.0], "Diamond");
    slots[8] = SlotItem::swatch(280, 1, [0.6, 0.4, 0.2, 1.0], "Stick");
    let gui_scale = res.scale_factor as f32;
    let batches = build_crafting_screen(
        res,
        &slots,
        None,
        ((gui_left + 124 + 8) as f32) * gui_scale,
        ((gui_top + 35 + 8) as f32) * gui_scale,
    );
    assert_valid_batches(&batches);
}

#[test]
fn furnace_geometry_animations_hit_testing_and_batches() {
    let res = calc_gui_scale(1920, 1080, 0);
    let (gui_left, gui_top) = furnace_origin(res);
    assert_eq!(furnace_slot_pos(0), Some((56, 17)));
    assert_eq!(furnace_slot_pos(1), Some((56, 53)));
    assert_eq!(furnace_slot_pos(2), Some((116, 35)));
    assert_eq!(furnace_slot_pos(3), Some((8, 84)));
    assert_eq!(furnace_slot_pos(38), Some((152, 142)));
    assert_eq!(furnace_slot_pos(39), None);

    assert_non_overlapping_slots(
        "Furnace",
        &FURNACE_SLOT_POSITIONS,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
    );
    assert_every_slot_hit_tests(
        "Furnace",
        res,
        gui_left,
        gui_top,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &FURNACE_SLOT_POSITIONS,
        furnace_slot_at,
    );

    let idle = FurnaceState::default();
    assert_eq!(idle.burn_flame_px(), 0);
    assert_eq!(idle.cook_arrow_px(), 0);

    let smelting = FurnaceState {
        title: "Furnace".to_string(),
        burn_time: 800,
        burn_duration: 1600,
        cook_time: 100,
        total_cook_time: 200,
    };
    assert!((smelting.burn_ratio() - 0.5).abs() < 1e-4);
    assert!((smelting.cook_ratio() - 0.5).abs() < 1e-4);
    assert_eq!(smelting.burn_flame_px(), 7);
    assert_eq!(smelting.cook_arrow_px(), 12);

    let mut slots = vec![SlotItem::default(); FURNACE_SLOT_COUNT];
    slots[0] = SlotItem::swatch(15, 32, [0.55, 0.5, 0.48, 1.0], "Iron Ore");
    slots[1] = SlotItem::swatch(263, 16, [0.15, 0.15, 0.16, 1.0], "Coal");
    slots[2] = SlotItem::swatch(265, 12, [0.85, 0.85, 0.88, 1.0], "Iron Ingot");
    let gui_scale = res.scale_factor as f32;
    let idle_batches = build_furnace_screen(res, &idle, &slots, None, 0.0, 0.0);
    let active_batches = build_furnace_screen(
        res,
        &smelting,
        &slots,
        None,
        ((gui_left + 116 + 8) as f32) * gui_scale,
        ((gui_top + 35 + 8) as f32) * gui_scale,
    );
    assert_valid_batches(&idle_batches);
    assert_valid_batches(&active_batches);
    assert!(
        active_batches.total_quad_count() > idle_batches.total_quad_count(),
        "active furnace must draw flame & cook progress quads"
    );
}

#[test]
fn anvil_geometry_cost_colors_rename_box_and_batches() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = anvil_origin(res);
    assert_eq!(anvil_slot_pos(0), Some((27, 47)));
    assert_eq!(anvil_slot_pos(1), Some((76, 47)));
    assert_eq!(anvil_slot_pos(2), Some((134, 47)));
    assert_eq!(anvil_rename_box_rect(), (62, 24, 103, 12));

    assert_non_overlapping_slots(
        "Anvil",
        &ANVIL_SLOT_POSITIONS,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
    );
    assert_every_slot_hit_tests(
        "Anvil",
        res,
        gui_left,
        gui_top,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &ANVIL_SLOT_POSITIONS,
        anvil_slot_at,
    );

    // Rename box hit-testing does not collide with any slot
    let (rx, ry, rw, rh) = anvil_rename_box_rect();
    assert_eq!(
        anvil_hit_at(res, ((gui_left + rx + rw / 2) as f32) * gui_scale, ((gui_top + ry + rh / 2) as f32) * gui_scale),
        Some(AnvilHit::RenameBox)
    );
    assert_eq!(
        anvil_hit_at(res, ((gui_left + 27 + 8) as f32) * gui_scale, ((gui_top + 47 + 8) as f32) * gui_scale),
        Some(AnvilHit::Slot(0))
    );
    assert_eq!(anvil_hit_at(res, 0.0, 0.0), Some(AnvilHit::Outside));

    // Green affordable vs red unaffordable vs "Too Expensive!"
    let mut st = AnvilState {
        rename_text: "Excalibur".to_string(),
        rename_focused: true,
        rename_enabled: true,
        repair_cost: 7,
        player_level: 10,
        creative_mode: false,
        has_invalid_output: false,
    };
    assert_eq!(
        st.cost_display(),
        Some(("Enchantment Cost: 7".to_string(), ENCHANT_COST_OK_COLOR))
    );

    st.player_level = 3;
    assert_eq!(
        st.cost_display(),
        Some(("Enchantment Cost: 7".to_string(), ANVIL_COST_ERR_COLOR))
    );

    st.repair_cost = 40;
    st.player_level = 100;
    assert_eq!(
        st.cost_display(),
        Some(("Too Expensive!".to_string(), ANVIL_COST_ERR_COLOR))
    );

    st.creative_mode = true;
    assert_eq!(
        st.cost_display(),
        Some(("Enchantment Cost: 40".to_string(), ENCHANT_COST_OK_COLOR))
    );

    // Build batches with both valid green cost & invalid red X output
    st.creative_mode = false;
    st.repair_cost = 5;
    st.player_level = 30;
    let mut slots = vec![SlotItem::default(); ANVIL_SLOT_COUNT];
    slots[0] = SlotItem::swatch(276, 1, [0.3, 0.9, 0.9, 1.0], "Diamond Sword");
    slots[2] = SlotItem::swatch(276, 1, [0.3, 0.9, 0.9, 1.0], "Excalibur");
    let ok_batches = build_anvil_screen(res, &st, &slots, None, 0.0, 0.0, 0.5);
    assert_valid_batches(&ok_batches);

    st.has_invalid_output = true;
    let err_batches = build_anvil_screen(res, &st, &slots, None, 0.0, 0.0, 0.5);
    assert_valid_batches(&err_batches);
    assert!(err_batches.total_quad_count() > ok_batches.total_quad_count());
}

#[test]
fn enchanting_table_slots_options_hit_testing_and_batches() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = enchanting_origin(res);
    assert_eq!(enchanting_slot_pos(0), Some((15, 47)));
    assert_eq!(enchanting_slot_pos(1), Some((35, 47)));
    assert_eq!(enchanting_slot_pos(2), Some((8, 84)));
    assert_eq!(enchanting_slot_pos(37), Some((152, 142)));

    assert_non_overlapping_slots(
        "EnchantingTable",
        &ENCHANTING_SLOT_POSITIONS,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
    );
    assert_every_slot_hit_tests(
        "EnchantingTable",
        res,
        gui_left,
        gui_top,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &ENCHANTING_SLOT_POSITIONS,
        enchanting_slot_at,
    );

    // Verify all 3 option rows (60, 14 + i*19, 108, 19) are disjoint from slots and hit-test accurately
    for row in 0..ENCHANTING_OPTION_COUNT {
        let (rx, ry, rw, rh) = enchanting_option_rect(row).unwrap();
        assert_eq!((rx, ry, rw, rh), (60, 14 + (row as i32) * 19, 108, 19));
        assert_eq!(
            enchanting_hit_at(
                res,
                ((gui_left + rx + rw / 2) as f32) * gui_scale,
                ((gui_top + ry + rh / 2) as f32) * gui_scale
            ),
            Some(EnchantingHit::EnchantOption(row))
        );
        // Option row must not intersect any slot hitbox
        for &(sx, sy) in &ENCHANTING_SLOT_POSITIONS {
            let disjoint = rx + rw <= sx - 1 || sx + 17 <= rx || ry + rh <= sy - 1 || sy + 17 <= ry;
            assert!(disjoint, "Enchanting option row {row} overlaps slot ({sx},{sy})");
        }
    }
    assert_eq!(enchanting_hit_at(res, 0.0, 0.0), Some(EnchantingHit::Outside));

    let state = EnchantingState {
        title: "Enchant".to_string(),
        options: [
            EnchantingOption {
                level_cost: 7,
                rune_text: "water spirit".to_string(),
                clue_name: Some("Sharpness I".to_string()),
            },
            EnchantingOption {
                level_cost: 15,
                rune_text: "elder scrolls".to_string(),
                clue_name: Some("Unbreaking II".to_string()),
            },
            EnchantingOption {
                level_cost: 30,
                rune_text: "klaatu berata".to_string(),
                clue_name: Some("Sharpness IV".to_string()),
            },
        ],
        player_level: 20,
        lapis_count: 3,
        creative_mode: false,
    };
    assert!(state.is_option_selectable(0));
    assert!(state.is_option_selectable(1));
    assert!(!state.is_option_selectable(2));

    let mut slots = vec![SlotItem::default(); ENCHANTING_SLOT_COUNT];
    slots[0] = SlotItem::swatch(276, 1, [0.3, 0.9, 0.9, 1.0], "Diamond Sword");
    slots[1] = SlotItem::swatch(351, 3, [0.15, 0.3, 0.72, 1.0], "Lapis Lazuli");

    // Hover option row 1 to exercise hover highlight & clue tooltip
    let (rx, ry, rw, rh) = enchanting_option_rect(1).unwrap();
    let batches = build_enchanting_screen(
        res,
        &state,
        &slots,
        None,
        ((gui_left + rx + rw / 2) as f32) * gui_scale,
        ((gui_top + ry + rh / 2) as f32) * gui_scale,
    );
    assert_valid_batches(&batches);
}

#[test]
fn brewing_dispenser_and_hopper_geometry_hit_testing_and_batches() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;

    // 1. Brewing Stand
    let (brewing_left, brewing_top) = brewing_origin(res);
    assert_eq!(brewing_slot_pos(0), Some((56, 46)));
    assert_eq!(brewing_slot_pos(1), Some((79, 53)));
    assert_eq!(brewing_slot_pos(2), Some((102, 46)));
    assert_eq!(brewing_slot_pos(3), Some((79, 17)));
    assert_non_overlapping_slots(
        "BrewingStand",
        &BREWING_SLOT_POSITIONS,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
    );
    assert_every_slot_hit_tests(
        "BrewingStand",
        res,
        brewing_left,
        brewing_top,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &BREWING_SLOT_POSITIONS,
        brewing_slot_at,
    );
    let brew_state = BrewingStandState {
        title: "Brewing Stand".to_string(),
        brew_time: 200,
    };
    assert_eq!(brew_state.arrow_height_px(), 14);
    assert!(brew_state.bubble_height_px() > 0);
    let mut brew_slots = vec![SlotItem::default(); BREWING_SLOT_COUNT];
    brew_slots[3] = SlotItem::swatch(372, 8, [0.62, 0.14, 0.18, 1.0], "Nether Wart");
    let brew_batches = build_brewing_screen(
        res,
        &brew_state,
        &brew_slots,
        None,
        ((brewing_left + 79 + 8) as f32) * gui_scale,
        ((brewing_top + 17 + 8) as f32) * gui_scale,
    );
    assert_valid_batches(&brew_batches);

    // 2. Dispenser / Dropper 3x3
    let (dispenser_left, dispenser_top) = dispenser_origin(res);
    assert_eq!(dispenser_slot_pos(0), Some((62, 17)));
    assert_eq!(dispenser_slot_pos(4), Some((80, 35)));
    assert_eq!(dispenser_slot_pos(8), Some((98, 53)));
    assert_eq!(dispenser_slot_pos(9), Some((8, 84)));
    assert_eq!(dispenser_slot_pos(44), Some((152, 142)));
    assert_non_overlapping_slots(
        "Dispenser",
        &DISPENSER_SLOT_POSITIONS,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
    );
    assert_every_slot_hit_tests(
        "Dispenser",
        res,
        dispenser_left,
        dispenser_top,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        &DISPENSER_SLOT_POSITIONS,
        dispenser_slot_at,
    );
    let mut disp_slots = vec![SlotItem::default(); DISPENSER_SLOT_COUNT];
    disp_slots[4] = SlotItem::swatch(262, 64, [0.78, 0.72, 0.62, 1.0], "Arrow");
    let disp_batches = build_dispenser_screen(
        res,
        "Dropper",
        &disp_slots,
        None,
        ((dispenser_left + 80 + 8) as f32) * gui_scale,
        ((dispenser_top + 35 + 8) as f32) * gui_scale,
    );
    assert_valid_batches(&disp_batches);

    // 3. Hopper 5-slot (176x133)
    let (hopper_left, hopper_top) = hopper_origin(res);
    assert_eq!(hopper_slot_pos(0), Some((44, 20)));
    assert_eq!(hopper_slot_pos(4), Some((116, 20)));
    assert_eq!(hopper_slot_pos(5), Some((8, 51)));
    assert_eq!(hopper_slot_pos(31), Some((152, 87)));
    assert_eq!(hopper_slot_pos(32), Some((8, 109)));
    assert_eq!(hopper_slot_pos(40), Some((152, 109)));
    assert_non_overlapping_slots(
        "Hopper",
        &HOPPER_SLOT_POSITIONS,
        CONTAINER_WIDTH,
        HOPPER_HEIGHT,
    );
    assert_every_slot_hit_tests(
        "Hopper",
        res,
        hopper_left,
        hopper_top,
        CONTAINER_WIDTH,
        HOPPER_HEIGHT,
        &HOPPER_SLOT_POSITIONS,
        hopper_slot_at,
    );
    let mut hop_slots = vec![SlotItem::default(); HOPPER_SLOT_COUNT];
    hop_slots[0] = SlotItem::swatch(4, 64, [0.5, 0.5, 0.5, 1.0], "Cobblestone");
    let hop_batches = build_hopper_screen(
        res,
        "Item Hopper",
        &hop_slots,
        None,
        ((hopper_left + 44 + 8) as f32) * gui_scale,
        ((hopper_top + 20 + 8) as f32) * gui_scale,
    );
    assert_valid_batches(&hop_batches);
}

#[test]
fn all_containers_use_real_vanilla_png_textures_and_creative_icon_overrides() {
    let res = calc_gui_scale(1280, 720, 0);
    let has_tex = |b: &ScreenDrawBatches, t: ScreenTexture| {
        b.batches.iter().any(|(tex, list)| *tex == t && !list.is_empty())
    };

    // 1. Creative: CreativeItems, CreativeSearch, GuiInventory, CreativeTabs + icon_overrides
    let mut cstate = CreativeInventoryState::new();
    for cat in CREATIVE_CATALOG {
        let atlas = if cat.is_block {
            ItemIconAtlas::Blocks
        } else {
            ItemIconAtlas::Items
        };
        cstate.icon_overrides.insert(
            (cat.item_id, cat.damage),
            SlotItem::textured(cat.item_id, 1, atlas, [0.0, 0.0, 0.0625, 0.0625], cat.name),
        );
    }
    for tab in CreativeTab::ALL {
        let (id, dmg) = tab.icon_item_id_damage();
        let atlas = if id < 256 {
            ItemIconAtlas::Blocks
        } else {
            ItemIconAtlas::Items
        };
        cstate.icon_overrides.entry((id, dmg)).or_insert_with(|| {
            SlotItem::textured(id, 1, atlas, [0.0625, 0.0, 0.125, 0.0625], tab.title())
        });
    }

    cstate.select_tab(CreativeTab::BuildingBlocks);
    let b_blocks = build_creative_screen(res, &cstate, None, 0.0, 0.0, 0.0);
    assert!(has_tex(&b_blocks, ScreenTexture::CreativeItems));
    assert!(has_tex(&b_blocks, ScreenTexture::CreativeTabs));
    assert!(has_tex(&b_blocks, ScreenTexture::BlockAtlas));
    assert!(has_tex(&b_blocks, ScreenTexture::ItemAtlas));
    // Only the 1 fullscreen backdrop quad should be Solid when icon_overrides is populated!
    let solid_quads: usize = b_blocks
        .batches
        .iter()
        .filter(|(t, _)| *t == ScreenTexture::Solid)
        .map(|(_, l)| l.quad_count())
        .sum();
    assert_eq!(solid_quads, 1, "Creative screen must not draw solid placeholder squares when icon_overrides are set");

    cstate.select_tab(CreativeTab::Search);
    let b_search = build_creative_screen(res, &cstate, None, 0.0, 0.0, 0.0);
    assert!(has_tex(&b_search, ScreenTexture::CreativeSearch));
    assert!(has_tex(&b_search, ScreenTexture::CreativeTabs));

    cstate.select_tab(CreativeTab::SurvivalInventory);
    let b_surv = build_creative_screen(res, &cstate, None, 0.0, 0.0, 0.0);
    assert!(has_tex(&b_surv, ScreenTexture::CreativeInventory));
    assert!(has_tex(&b_surv, ScreenTexture::CreativeTabs));

    // Brewing tab potions (with glint!) must NEVER emit solid purple squares into ScreenTexture::Solid;
    // every enchanted potion emits alpha-masked glint quads (color.a == -1.0) in ItemAtlas!
    cstate.select_tab(CreativeTab::Brewing);
    let b_brew_tab = build_creative_screen(res, &cstate, None, 0.0, 0.0, 0.0);
    assert_valid_batches(&b_brew_tab);
    let brewing_solid_quads: usize = b_brew_tab
        .batches
        .iter()
        .filter(|(t, _)| *t == ScreenTexture::Solid)
        .map(|(_, l)| l.quad_count())
        .sum();
    assert_eq!(
        brewing_solid_quads, 1,
        "Brewing tab potions must not emit solid purple square glint quads into Solid"
    );
    let brewing_glint_quads: usize = b_brew_tab
        .batches
        .iter()
        .filter(|(t, _)| *t == ScreenTexture::ItemAtlas)
        .map(|(_, l)| {
            l.vertices
                .chunks_exact(4)
                .filter(|q| q[0].color == crate::screens::ITEM_GLINT_MASKED_COLOR)
                .count()
        })
        .sum();
    assert!(
        brewing_glint_quads >= 10,
        "Brewing tab potions must emit alpha-masked glint quads in ItemAtlas, got {brewing_glint_quads}"
    );

    // 2. Crafting Table
    let b_craft = build_crafting_screen(res, &[], None, 0.0, 0.0);
    assert!(has_tex(&b_craft, ScreenTexture::CraftingTable));

    // 3. Furnace
    let fstate = FurnaceState {
        burn_time: 100,
        burn_duration: 200,
        cook_time: 100,
        total_cook_time: 200,
        ..FurnaceState::default()
    };
    let b_furn = build_furnace_screen(res, &fstate, &[], None, 0.0, 0.0);
    assert!(has_tex(&b_furn, ScreenTexture::Furnace));

    // 4. Anvil
    let astate = AnvilState {
        rename_enabled: true,
        has_invalid_output: true,
        ..AnvilState::default()
    };
    let b_anvil = build_anvil_screen(res, &astate, &[], None, 0.0, 0.0, 0.0);
    assert!(has_tex(&b_anvil, ScreenTexture::Anvil));

    // 5. Enchanting Table
    let estate = EnchantingState {
        options: [
            EnchantingOption { level_cost: 5, ..Default::default() },
            EnchantingOption::default(),
            EnchantingOption::default(),
        ],
        player_level: 30,
        lapis_count: 3,
        ..EnchantingState::default()
    };
    let b_ench = build_enchanting_screen(res, &estate, &[], None, 0.0, 0.0);
    assert!(has_tex(&b_ench, ScreenTexture::EnchantingTable));

    // 6. Brewing Stand
    let brstate = BrewingStandState { brew_time: 200, ..Default::default() };
    let b_brew = build_brewing_screen(res, &brstate, &[], None, 0.0, 0.0);
    assert!(has_tex(&b_brew, ScreenTexture::BrewingStand));

    // 7. Dispenser
    let b_disp = build_dispenser_screen(res, "Dispenser", &[], None, 0.0, 0.0);
    assert!(has_tex(&b_disp, ScreenTexture::Dispenser));

    // 8. Hopper
    let b_hop = build_hopper_screen(res, "Item Hopper", &[], None, 0.0, 0.0);
    assert!(has_tex(&b_hop, ScreenTexture::Hopper));
}

#[test]
fn creative_survival_tab_renders_empty_armor_slot_icons_only_when_uvs_supplied() {
    let res = calc_gui_scale(1280, 720, 0);
    let mut state = CreativeInventoryState::new();
    state.select_tab(CreativeTab::SurvivalInventory);

    let no_uvs = build_creative_screen(res, &state, None, 0.0, 0.0, 0.0);
    let item_quads_none: usize = no_uvs
        .batches
        .iter()
        .filter(|(t, _)| *t == ScreenTexture::ItemAtlas)
        .map(|(_, l)| l.quad_count())
        .sum();
    assert_eq!(item_quads_none, 0);

    let armor_uvs = [
        [0.0, 0.0, 0.0625, 0.0625],
        [0.0625, 0.0, 0.125, 0.0625],
        [0.125, 0.0, 0.1875, 0.0625],
        [0.1875, 0.0, 0.25, 0.0625],
    ];
    state.empty_armor_uvs = Some(armor_uvs);
    let with_uvs = build_creative_screen(res, &state, None, 0.0, 0.0, 0.0);
    let item_quads_some: usize = with_uvs
        .batches
        .iter()
        .filter(|(t, _)| *t == ScreenTexture::ItemAtlas)
        .map(|(_, l)| l.quad_count())
        .sum();
    assert_eq!(item_quads_some, 4, "4 empty armor slots must emit 4 ItemAtlas quads");

    // Equip helmet (slot 5) -> only 3 empty armor icon quads remain
    state.survival_slots[5] = SlotItem::swatch(310, 1, [0.3, 0.8, 0.9, 1.0], "Diamond Helmet");
    let with_helm = build_creative_screen(res, &state, None, 0.0, 0.0, 0.0);
    let item_quads_three: usize = with_helm
        .batches
        .iter()
        .filter(|(t, _)| *t == ScreenTexture::ItemAtlas)
        .map(|(_, l)| l.quad_count())
        .sum();
    assert_eq!(item_quads_three, 3, "equipped helmet slot must suppress its empty armor icon");
}
