use super::*;
use crate::vanilla_hud::calc_gui_scale;
use std::collections::HashSet;

fn assert_valid_draw_list(draw: &UiDrawList) {
    assert_eq!(draw.indices.len() % 6, 0);
    assert_eq!(draw.vertices.len() % 4, 0);
    assert_eq!(draw.vertices.len(), draw.quad_count() * 4);
    let vert_count = draw.vertices.len() as u32;
    for &idx in &draw.indices {
        assert!(idx < vert_count, "index {idx} out of bounds ({vert_count})");
    }
    for (i, v) in draw.vertices.iter().enumerate() {
        assert!(v.pos[0].is_finite() && v.pos[1].is_finite(), "vertex {i} non-finite pos");
        assert!(v.uv[0].is_finite() && v.uv[1].is_finite(), "vertex {i} non-finite uv");
        for c in 0..4 {
            assert!(
                v.color[c].is_finite() && (0.0..=1.0).contains(&v.color[c]),
                "vertex {i} invalid color[{c}] = {}",
                v.color[c]
            );
        }
    }
}

fn assert_valid_batches(batches: &ScreenDrawBatches) {
    for (i, (_, list)) in batches.batches.iter().enumerate() {
        assert!(!list.is_empty(), "batch {i} should be pruned if empty");
        assert_valid_draw_list(list);
    }
}

#[test]
fn all_34_vanilla_189_achievements_match_achievement_list_and_lang() {
    assert_eq!(VANILLA_189_ACHIEVEMENTS.len(), 34);

    let expected_keys = [
        "openInventory",
        "mineWood",
        "buildWorkBench",
        "buildPickaxe",
        "buildFurnace",
        "acquireIron",
        "buildHoe",
        "makeBread",
        "bakeCake",
        "buildBetterPickaxe",
        "cookFish",
        "onARail",
        "buildSword",
        "killEnemy",
        "killCow",
        "flyPig",
        "snipeSkeleton",
        "diamonds",
        "diamondsToYou",
        "portal",
        "ghast",
        "blazeRod",
        "potion",
        "theEnd",
        "theEnd2",
        "enchantments",
        "overkill",
        "bookcase",
        "exploreAllBiomes",
        "spawnWither",
        "killWither",
        "fullBeacon",
        "breedCow",
        "overpowered",
    ];

    let mut seen_keys = HashSet::new();
    let mut seen_stat_ids = HashSet::new();
    let mut min_col = i32::MAX;
    let mut max_col = i32::MIN;
    let mut min_row = i32::MAX;
    let mut max_row = i32::MIN;
    let mut special_keys = Vec::new();

    for ach in &VANILLA_189_ACHIEVEMENTS {
        assert!(seen_keys.insert(ach.key), "duplicate key {}", ach.key);
        assert!(
            seen_stat_ids.insert(ach.stat_id),
            "duplicate stat_id {}",
            ach.stat_id
        );
        assert_eq!(ach.stat_id, format!("achievement.{}", ach.key));
        assert!(!ach.title.is_empty());
        assert!(!ach.description.is_empty());
        assert!(ach.icon.0 > 0);
        min_col = min_col.min(ach.col);
        max_col = max_col.max(ach.col);
        min_row = min_row.min(ach.row);
        max_row = max_row.max(ach.row);
        if ach.is_special {
            special_keys.push(ach.key);
        }
        // Verify parent DAG is valid and acyclic
        if ach.key == "openInventory" {
            assert!(ach.parent.is_none());
            assert!(ach.is_independent);
        } else {
            let parent = ach.parent_def().expect("non-root achievement must have valid parent");
            assert_ne!(parent.key, ach.key);
            let mut cur = Some(parent);
            let mut steps = 0;
            while let Some(p) = cur {
                steps += 1;
                assert!(steps <= 34, "cycle detected in achievement tree at {}", ach.key);
                cur = p.parent_def();
            }
        }
    }

    for k in expected_keys {
        assert!(
            achievement_by_key(k).is_some(),
            "missing vanilla 1.8.9 achievement {k}"
        );
    }

    assert_eq!(min_col, ACHIEVEMENT_MIN_COL);
    assert_eq!(max_col, ACHIEVEMENT_MAX_COL);
    assert_eq!(min_row, ACHIEVEMENT_MIN_ROW);
    assert_eq!(max_row, ACHIEVEMENT_MAX_ROW);

    // Exact 10 special spiky achievements in 1.8.9
    assert_eq!(
        special_keys,
        vec![
            "onARail",
            "flyPig",
            "snipeSkeleton",
            "ghast",
            "theEnd",
            "theEnd2",
            "overkill",
            "fullBeacon",
            "exploreAllBiomes",
            "overpowered",
        ]
    );

    // Spot-check key icon metadata & coordinates from AchievementList.java
    let wither = achievement_by_key("spawnWither").unwrap();
    assert_eq!((wither.col, wither.row), (7, 12));
    assert_eq!(wither.icon, (397, 1)); // Wither Skeleton Skull damage = 1
    assert_eq!(wither.parent, Some("theEnd2"));
    assert_eq!(wither.title, "The Beginning?");

    let op = achievement_by_key("overpowered").unwrap();
    assert_eq!((op.col, op.row), (6, 4));
    assert_eq!(op.icon, (322, 1)); // Notch apple damage = 1
    assert_eq!(op.parent, Some("buildBetterPickaxe"));
    assert!(op.is_special);
    assert_eq!(op.description, "Build a Notch apple");

    let open_inv = achievement_by_key("achievement.openInventory").unwrap();
    assert_eq!(
        open_inv.formatted_description("TAB"),
        "Press 'TAB' to open your inventory."
    );
}

#[test]
fn stat_formatters_match_vanilla_189_stat_base_thresholds() {
    // Simple US integer formatting
    assert_eq!(format_stat_value(StatFormatType::Simple, 0), "0");
    assert_eq!(format_stat_value(StatFormatType::Simple, 999), "999");
    assert_eq!(format_stat_value(StatFormatType::Simple, 1_234), "1,234");
    assert_eq!(format_stat_value(StatFormatType::Simple, 12_345_678), "12,345,678");
    assert_eq!(format_stat_value(StatFormatType::Simple, -42_000), "-42,000");

    // Time formatting (`StatBase.timeStatType`: 20 ticks/sec, > 0.5 thresholds)
    assert_eq!(format_ticks_as_time(0), "0.0 s");
    assert_eq!(format_ticks_as_time(20), "1.0 s");
    assert_eq!(format_ticks_as_time(30), "1.5 s");
    assert_eq!(format_ticks_as_time(600), "30.0 s"); // 0.50 m is NOT > 0.5
    assert_eq!(format_ticks_as_time(601), "0.50 m"); // > 0.5 m -> minutes
    assert_eq!(format_ticks_as_time(36_000), "30.00 m"); // 0.50 h is NOT > 0.5
    assert_eq!(format_ticks_as_time(36_020), "0.50 h");
    assert_eq!(format_ticks_as_time(864_020), "0.50 d");
    assert_eq!(format_ticks_as_time(315_360_020), "0.50 y");

    // Distance formatting (`StatBase.distanceStatType`: > 0.5 thresholds)
    assert_eq!(format_cm_as_distance(0), "0 cm");
    assert_eq!(format_cm_as_distance(50), "50 cm"); // 0.50 m is NOT > 0.5
    assert_eq!(format_cm_as_distance(51), "0.51 m");
    assert_eq!(format_cm_as_distance(50_000), "500.00 m"); // 0.50 km is NOT > 0.5
    assert_eq!(format_cm_as_distance(50_001), "0.50 km");
    assert_eq!(format_cm_as_distance(125_000), "1.25 km");

    // DivideByTen (`StatBase.field_111202_k`)
    assert_eq!(format_divide_by_ten(0), "0.00");
    assert_eq!(format_divide_by_ten(25), "2.50");
    assert_eq!(format_divide_by_ten(185), "18.50");
}

#[test]
fn client_stat_store_ingests_s37_tracks_tree_and_triggers_toasts() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let mut store = ClientStatStore::new();
    let mut toast = AchievementToast::new();

    // Initial login sync populates baseline silently without firing toast
    let initial = vec![
        ("achievement.openInventory".to_string(), 1),
        ("stat.playOneMinute".to_string(), 72_000), // 1.00 h
        ("stat.walkOneCm".to_string(), 150_000),    // 1.50 km
        ("stat.jump".to_string(), 1_420),
        ("stat.damageDealt".to_string(), 345),      // 34.50
        ("stat.mineBlock.minecraft.stone".to_string(), 64),
        ("stat.useItem.minecraft.stone".to_string(), 12),
        ("stat.craftItem.minecraft.crafting_table".to_string(), 2),
        ("stat.useItem.minecraft.diamond_sword".to_string(), 85),
        ("stat.breakItem.minecraft.wooden_pickaxe".to_string(), 1),
        ("stat.killEntity.Zombie".to_string(), 17),
        ("stat.entityKilledBy.Creeper".to_string(), 2),
        ("stat.killEntity.PigZombie".to_string(), 3),
    ];
    assert!(store.apply_initial_statistics(&initial));
    assert!(store.has_received_stats);
    assert!(toast.active.is_none());

    // Achievement parent chain checks (`StatFileWriter`)
    assert!(store.has_achievement_unlocked("openInventory"));
    assert!(!store.has_achievement_unlocked("mineWood"));
    assert!(store.can_unlock_achievement("mineWood"));
    assert!(!store.can_unlock_achievement("buildWorkBench"));
    assert_eq!(store.missing_parent_depth("openInventory"), 0);
    assert_eq!(store.missing_parent_depth("mineWood"), 0);
    assert_eq!(store.missing_parent_depth("buildWorkBench"), 1);
    assert_eq!(store.missing_parent_depth("buildPickaxe"), 2);
    assert_eq!(store.missing_parent_depth("buildFurnace"), 3);
    assert_eq!(store.missing_parent_depth("acquireIron"), 4);
    assert_eq!(store.missing_parent_depth("diamonds"), 5);

    // Live S37PacketStatistics unlocks `mineWood` and `buildWorkBench` -> triggers toast + queues 2nd
    let delta = vec![
        ("achievement.openInventory".to_string(), 1), // already unlocked -> must NOT re-trigger
        ("achievement.mineWood".to_string(), 1),
        ("achievement.buildWorkBench".to_string(), 1),
    ];
    let earned = store.apply_statistics_with_toast(&delta, &mut toast, 10.0);
    assert_eq!(earned.len(), 2);
    assert_eq!(earned[0].key, "mineWood");
    assert_eq!(earned[1].key, "buildWorkBench");
    assert_eq!(store.unlocked_achievement_count(), 3);
    assert_eq!(toast.active.unwrap().key, "mineWood");
    assert_eq!(toast.header, "Achievement get!");
    assert_eq!(toast.description, "Getting Wood");
    assert_eq!(toast.queue.len(), 1);

    // After 3.01s, `update` drains queue and starts `buildWorkBench`
    toast.update(13.05);
    assert_eq!(toast.active.unwrap().key, "buildWorkBench");
    assert_eq!(toast.description, "Benchmarking");
    assert!(toast.queue.is_empty());

    // Verify General / Blocks / Items / Mobs formatted outputs
    assert_eq!(store.format_general_stat("stat.playOneMinute"), "1.00 h");
    assert_eq!(store.format_general_stat("stat.walkOneCm"), "1.50 km");
    assert_eq!(store.format_general_stat("stat.jump"), "1,420");
    assert_eq!(store.format_general_stat("stat.damageDealt"), "34.50");
    assert_eq!(store.general_rows().len(), 48);

    let blocks = store.block_rows();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].display_name, "Stone");
    assert_eq!((blocks[0].mined, blocks[0].used, blocks[0].crafted), (64, 12, 0));
    assert_eq!(blocks[1].display_name, "Crafting Table");
    assert_eq!(blocks[1].crafted, 2);

    let items = store.item_rows();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].display_name, "Wooden Pickaxe");
    assert_eq!(items[0].depleted, 1);
    assert_eq!(items[1].display_name, "Diamond Sword");
    assert_eq!(items[1].used, 85);

    let mobs = store.mob_rows();
    assert_eq!(mobs.len(), 3);
    let creeper = mobs.iter().find(|m| m.entity_key == "Creeper").unwrap();
    assert_eq!(creeper.killed_text, "You have never killed Creeper");
    assert_eq!(creeper.killed_by_text, "Creeper killed you 2 time(s)");
    let pigman = mobs.iter().find(|m| m.entity_key == "PigZombie").unwrap();
    assert_eq!(pigman.display_name, "Zombie Pigman");
    assert_eq!(pigman.killed_text, "You killed 3 Zombie Pigman");
    assert_eq!(pigman.killed_by_text, "You have never been killed by Zombie Pigman");
}

#[test]
fn achievement_toast_exact_3s_slide_curve_and_geometry() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let icons = HashMap::new();
    let mut toast = AchievementToast::new();
    let diamonds = achievement_by_key("diamonds").unwrap();

    // Exact vanilla GuiAchievement slide curve checkpoints
    assert_eq!(achievement_toast_slide_y(0.0), -36);
    assert!(achievement_toast_slide_y(0.0625) < 0 && achievement_toast_slide_y(0.0625) > -36);
    assert_eq!(achievement_toast_slide_y(0.125), 0);
    assert_eq!(achievement_toast_slide_y(0.5), 0);
    assert_eq!(achievement_toast_slide_y(0.875), 0);
    assert_eq!(
        achievement_toast_slide_y(0.0625),
        achievement_toast_slide_y(0.9375)
    );
    assert_eq!(achievement_toast_slide_y(1.0), -36);

    toast.display_achievement(diamonds, 5.0);
    assert_eq!(toast.current_y(5.0), Some(-36));
    assert_eq!(toast.current_y(5.375), Some(0));
    assert_eq!(toast.current_y(6.5), Some(0));
    assert_eq!(toast.current_y(7.625), Some(0));
    assert_eq!(toast.current_y(8.0), Some(-36));
    assert_eq!(toast.current_y(8.01), None);

    // Render at peak hold (t = 6.5s -> y = 0)
    let batches = build_achievement_toast(res, &toast, 6.5, &icons);
    assert!(!batches.is_empty());
    assert_valid_batches(&batches);
    // Must emit yellow `#FFFF00` header text quads in FontAscii
    let has_yellow_header = batches.batches.iter().any(|(tex, list)| {
        *tex == ScreenTexture::FontAscii
            && list.vertices.iter().any(|v| v.color == TOAST_HEADER_YELLOW)
    });
    assert!(has_yellow_header, "toast must render yellow 'Achievement get!' header");

    // Expired toast produces empty draw batches
    assert!(build_achievement_toast(res, &toast, 9.0, &icons).is_empty());

    // Permanent tutorial hint stays pinned at y = 0 indefinitely
    let open_inv = achievement_by_key("openInventory").unwrap();
    toast.display_unformatted_achievement(open_inv, "E", 10.0);
    assert_eq!(toast.current_y(100.0), Some(0));
    let hint_batches = build_achievement_toast(res, &toast, 100.0, &icons);
    assert!(!hint_batches.is_empty());
    assert_valid_batches(&hint_batches);
}

#[test]
fn gui_achievements_panning_zoom_hover_tooltip_and_done_button() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let icons = HashMap::new();
    let mut store = ClientStatStore::new();
    store.apply_initial_statistics(&[
        ("achievement.openInventory".to_string(), 1),
        ("achievement.mineWood".to_string(), 1),
    ]);

    let mut screen = AchievementsScreenState::new();
    assert_eq!(screen.drag_x, -82.0);
    assert_eq!(screen.drag_y, -70.0);

    // Pan viewport by dragging 20 GUI px right and 15 GUI px down
    let (gui_left, gui_top) = achievements_window_origin(res);
    let start_x = ((gui_left + 40) as f32) * gui_scale;
    let start_y = ((gui_top + 40) as f32) * gui_scale;
    assert_eq!(
        screen.mouse_down(res, start_x, start_y, 0),
        AchievementsAction::StartedDrag
    );
    screen.mouse_drag(res, start_x + 20.0 * gui_scale, start_y + 15.0 * gui_scale);
    assert_eq!(screen.drag_x, -102.0);
    assert_eq!(screen.drag_y, -85.0);
    screen.mouse_up();
    assert!(!screen.is_dragging);

    // Zoom out via scroll wheel clamps cleanly to [1.0, 2.0]
    screen.handle_mouse_wheel(-1.0);
    assert!((screen.zoom - 1.25).abs() < 1e-6);
    for _ in 0..10 {
        screen.handle_mouse_wheel(-1.0);
    }
    assert!((screen.zoom - 2.0).abs() < 1e-6);
    for _ in 0..10 {
        screen.handle_mouse_wheel(1.0);
    }
    assert!((screen.zoom - 1.0).abs() < 1e-6);

    // Reset center to openInventory (0, 0) and hover directly over openInventory node
    screen = AchievementsScreenState::new();
    let vp_x = gui_left + ACHIEVEMENTS_CONTENT_OFFSET_X;
    let vp_y = gui_top + ACHIEVEMENTS_CONTENT_OFFSET_Y;
    let open_inv_mx = ((vp_x + (0 - (-82)) + 10) as f32) * gui_scale;
    let open_inv_my = ((vp_y + (0 - (-70)) + 10) as f32) * gui_scale;
    let hovered = screen.hovered_achievement(res, &store, open_inv_mx, open_inv_my);
    assert_eq!(hovered.map(|a| a.key), Some("openInventory"));

    let batches = build_achievements_screen(res, &screen, &store, &icons, open_inv_mx, open_inv_my, 1.0);
    assert!(!batches.is_empty());
    assert_valid_batches(&batches);
    // Hovering an unlocked achievement renders `"Taken!"` in ACHIEVEMENT_TAKEN_COLOR
    let has_taken = batches.batches.iter().any(|(tex, list)| {
        *tex == ScreenTexture::FontAscii
            && list.vertices.iter().any(|v| v.color == ACHIEVEMENT_TAKEN_COLOR)
    });
    assert!(has_taken, "unlocked hovered achievement must render 'Taken!' tooltip line");

    // Clicking "Done" button returns CloseDone
    let (dx, dy, dw, dh) = achievements_done_button_rect(res);
    assert_eq!(
        screen.mouse_down(res, ((dx + dw / 2) as f32) * gui_scale, ((dy + dh / 2) as f32) * gui_scale, 0),
        AchievementsAction::CloseDone
    );

    // Loading screen builds finite valid geometry
    let loading_screen = AchievementsScreenState::new_loading();
    let loading_batches =
        build_achievements_screen(res, &loading_screen, &store, &icons, 0.0, 0.0, 0.45);
    assert!(!loading_batches.is_empty());
    assert_valid_batches(&loading_batches);
}

#[test]
fn gui_stats_all_four_tabs_sorting_scrolling_and_done_button() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let icons = HashMap::new();

    let mut store = ClientStatStore::new();
    store.apply_initial_statistics(&[
        ("stat.playOneMinute".to_string(), 3_600),
        ("stat.jump".to_string(), 55),
        ("stat.mineBlock.minecraft.stone".to_string(), 200),
        ("stat.mineBlock.minecraft.dirt".to_string(), 40),
        ("stat.craftItem.minecraft.dirt".to_string(), 5),
        ("stat.useItem.minecraft.diamond_sword".to_string(), 120),
        ("stat.breakItem.minecraft.wooden_pickaxe".to_string(), 3),
        ("stat.killEntity.Skeleton".to_string(), 9),
        ("stat.entityKilledBy.Zombie".to_string(), 1),
    ]);

    // Empty store disables Blocks/Items/Mobs tabs while keeping General enabled
    let empty_store = ClientStatStore::new();
    let mut stats_ui = StatsScreenState::new_loading();
    stats_ui.done_loading(&empty_store);
    assert!(!stats_ui.loading);
    assert!(stats_ui.is_tab_enabled(StatsTab::General));
    assert!(!stats_ui.is_tab_enabled(StatsTab::Blocks));
    assert!(!stats_ui.is_tab_enabled(StatsTab::Items));
    assert!(!stats_ui.is_tab_enabled(StatsTab::Mobs));
    assert!(!stats_ui.select_tab(StatsTab::Blocks));

    // Populated store enables all 4 tabs
    stats_ui.sync_from_store(&store);
    for tab in [StatsTab::General, StatsTab::Blocks, StatsTab::Items, StatsTab::Mobs] {
        assert!(stats_ui.is_tab_enabled(tab));
        let (bx, by, bw, bh) = stats_button_rect(res, StatsButton::Tab(tab));
        let act = stats_ui.mouse_clicked(
            res,
            ((bx + bw / 2) as f32) * gui_scale,
            ((by + bh / 2) as f32) * gui_scale,
            0,
            1.0,
        );
        assert_eq!(act, StatsAction::SwitchedTab(tab));
        assert_eq!(stats_ui.active_tab, tab);

        // Scroll wheel moves scroll offset on long tabs (General has 48 rows)
        if tab == StatsTab::General {
            stats_ui.handle_mouse_wheel(-3.0);
            assert!(stats_ui.list.scroll_amount > 0.0);
        }

        let batches = build_stats_screen(res, &stats_ui, &store, &icons, 0.0, 0.0, 2.0);
        assert!(!batches.is_empty());
        assert_valid_batches(&batches);
    }

    // Blocks column sorting cycles Descending -> Ascending -> None
    assert!(stats_ui.select_tab(StatsTab::Blocks));
    stats_ui.toggle_sort_column(2); // Mined descending: stone(200) before dirt(40)
    assert_eq!(stats_ui.sort_order, StatsSortOrder::Descending);
    assert_eq!(stats_ui.block_rows[0].mined, 200);
    stats_ui.toggle_sort_column(2); // Mined ascending: dirt(40) before stone(200)
    assert_eq!(stats_ui.sort_order, StatsSortOrder::Ascending);
    assert_eq!(stats_ui.block_rows[0].mined, 40);
    stats_ui.toggle_sort_column(2); // Unsorted (by block ID): stone(1) before dirt(3)
    assert_eq!(stats_ui.sort_order, StatsSortOrder::None);
    assert_eq!(stats_ui.block_rows[0].item_id, 1);

    // Clicking Done closes the screen
    let (dx, dy, dw, dh) = stats_button_rect(res, StatsButton::Done);
    assert_eq!(
        stats_ui.mouse_clicked(res, ((dx + dw / 2) as f32) * gui_scale, ((dy + dh / 2) as f32) * gui_scale, 0, 2.0),
        StatsAction::CloseDone
    );

    // Hostile NaN inputs do not panic or emit NaN vertices
    let hostile_batches =
        build_stats_screen(res, &stats_ui, &store, &icons, f32::NAN, f32::INFINITY, f64::NAN);
    assert_valid_batches(&hostile_batches);
}

#[test]
fn gui_achievements_connectors_spiky_frames_locked_tooltips_and_inertia() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let icons = HashMap::new();
    let (gui_left, gui_top) = achievements_window_origin(res);
    let vp_x = gui_left + ACHIEVEMENTS_CONTENT_OFFSET_X;
    let vp_y = gui_top + ACHIEVEMENTS_CONTENT_OFFSET_Y;

    // Unlock chain up to `acquireIron` so `onARail` (col=2, row=3, special=true) is unlockable (green connector!)
    // and `mineWood` is unlocked (gray connector), while `diamonds` -> `diamondsToYou` is locked (black connector).
    let mut store = ClientStatStore::new();
    store.apply_initial_statistics(&[
        ("achievement.openInventory".to_string(), 1),
        ("achievement.mineWood".to_string(), 1),
        ("achievement.buildWorkBench".to_string(), 1),
        ("achievement.buildPickaxe".to_string(), 1),
        ("achievement.buildFurnace".to_string(), 1),
        ("achievement.acquireIron".to_string(), 1),
    ]);

    let mut screen = AchievementsScreenState::new();
    // Smooth inertia tick moves drag toward target
    screen.target_x = -20.0;
    screen.target_y = 20.0;
    screen.tick();
    assert!(screen.drag_x > -82.0 && screen.drag_x < -20.0);
    for _ in 0..20 {
        screen.tick();
    }
    assert_eq!(screen.drag_x, -20.0);
    assert_eq!(screen.drag_y, 20.0);

    // Extreme pan clamp checks
    screen.target_x = -9999.0;
    screen.target_y = 9999.0;
    screen.drag_x = -9999.0;
    screen.drag_y = 9999.0;
    screen.clamp_pan();
    assert_eq!(screen.drag_x, ACHIEVEMENT_PAN_MIN_X as f64);
    assert_eq!(screen.drag_y, (ACHIEVEMENT_PAN_MAX_Y - 1) as f64);

    // Center near `onARail` (col=2, row=3 -> world (48, 72)) and render
    screen = AchievementsScreenState::new();
    screen.drag_x = -40.0;
    screen.prev_drag_x = -40.0;
    screen.target_x = -40.0;
    screen.drag_y = -10.0;
    screen.prev_drag_y = -10.0;
    screen.target_y = -10.0;

    let batches = build_achievements_screen(res, &screen, &store, &icons, 0.0, 0.0, 1.0);
    assert_valid_batches(&batches);
    let solid_has_color = |target: [f32; 4]| {
        batches.batches.iter().any(|(tex, list)| {
            *tex == ScreenTexture::Solid
                && list.vertices.iter().any(|v| v.color == target)
        })
    };
    assert!(solid_has_color(CONNECTOR_UNLOCKED_COLOR), "missing unlocked gray connector");
    assert!(solid_has_color(CONNECTOR_UNLOCKABLE_COLOR), "missing unlockable green connector");
    assert!(solid_has_color(CONNECTOR_LOCKED_COLOR), "missing locked black connector");

    // Verify locked depth==3 tooltip renders `"???"` and `ACHIEVEMENT_REQUIRES_COLOR`
    let mut minimal_store = ClientStatStore::new();
    minimal_store.apply_initial_statistics(&[("achievement.openInventory".to_string(), 1)]);
    // `buildFurnace` is at (col=3, row=4) -> world (72, 96), missing_parent_depth == 3
    assert_eq!(minimal_store.missing_parent_depth("buildFurnace"), 3);
    let furnace_mx = ((vp_x + (72 - (-40)) + 10) as f32) * gui_scale;
    let furnace_my = ((vp_y + (96 - (-10)) + 10) as f32) * gui_scale;
    assert_eq!(
        screen
            .hovered_achievement(res, &minimal_store, furnace_mx, furnace_my)
            .map(|a| a.key),
        Some("buildFurnace")
    );
    let tip_batches = build_achievements_screen(
        res,
        &screen,
        &minimal_store,
        &icons,
        furnace_mx,
        furnace_my,
        1.0,
    );
    assert_valid_batches(&tip_batches);
    let has_requires_color = tip_batches.batches.iter().any(|(tex, list)| {
        *tex == ScreenTexture::FontAscii
            && list.vertices.iter().any(|v| v.color == ACHIEVEMENT_REQUIRES_COLOR)
    });
    assert!(has_requires_color, "locked achievement tooltip must render 'Requires' line");

    // Verify exact UV constants & index lookup
    assert_eq!(achievement_index_by_key("openInventory"), Some(0));
    assert_eq!(achievement_index_by_key("achievement.overpowered"), Some(33));
    assert_eq!(UV_ACHIEVEMENT_TOAST, sprite_uv(96, 202, 160, 32));
    assert_eq!(UV_ACHIEVEMENT_FRAME_SPECIAL, sprite_uv(26, 202, 26, 26));
    assert_eq!(UV_STAT_ICON_MINED, stats_icon_uv(54, 18, 18, 18));
}

#[test]
fn gui_stats_header_click_sort_and_hover_tooltips() {
    let _i18n_guard = crate::i18n_bridge::test_read_guard();
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let icons = HashMap::new();

    let mut store = ClientStatStore::new();
    store.apply_initial_statistics(&[
        ("stat.useItem.minecraft.diamond_sword".to_string(), 90),
        ("stat.useItem.minecraft.bow".to_string(), 25),
        ("stat.breakItem.minecraft.bow".to_string(), 2),
    ]);

    let mut ui = StatsScreenState::new();
    ui.sync_from_store(&store);
    ui.resize_for_resolution(res);
    assert!(ui.select_tab(StatsTab::Items));

    // Click column 0 (`Depleted`) header inside `GuiStats` list header
    let list_left = ui.list.list_left();
    let header_x = ((list_left + 100) as f32) * gui_scale;
    let header_y = ((ui.list.top + 10) as f32) * gui_scale;
    assert_eq!(
        ui.mouse_clicked(res, header_x, header_y, 0, 1.0),
        StatsAction::SortedColumn(0)
    );
    assert_eq!(ui.item_rows[0].display_name, "Bow");

    // Hover over header emits tooltip box; hover over row 0 icon emits item name tooltip
    let tip_header = build_stats_screen(res, &ui, &store, &icons, header_x, header_y, 1.0);
    assert_valid_batches(&tip_header);
    assert!(tip_header.batches.iter().any(|(tex, list)| {
        *tex == ScreenTexture::Solid && list.vertices.iter().any(|v| v.color == ACHIEVEMENT_TOOLTIP_BG)
    }));

    let icon_x = ((list_left + 48) as f32) * gui_scale;
    let icon_y = ((ui.list.top + 4 + 20 + 8) as f32) * gui_scale;
    let tip_item = build_stats_screen(res, &ui, &store, &icons, icon_x, icon_y, 1.0);
    assert_valid_batches(&tip_item);
    assert!(tip_item.batches.iter().any(|(tex, list)| {
        *tex == ScreenTexture::Solid && list.vertices.iter().any(|v| v.color == ACHIEVEMENT_TOOLTIP_BG)
    }));
}

#[test]
fn missing_icon_overrides_emit_zero_fake_solid_swatches() {
    use crate::screens::ItemIconAtlas;

    let res = calc_gui_scale(1280, 720, 0);
    let empty_icons: HashMap<(u16, u16), SlotItem> = HashMap::new();

    // 1. Achievement toast with empty icon_overrides must emit 0 Solid quads (only AchievementBackground + text).
    let mut toast = AchievementToast::new();
    toast.display_achievement(achievement_by_key("openInventory").unwrap(), 0.0);
    let toast_empty = build_achievement_toast(res, &toast, 1.0, &empty_icons);
    assert_valid_batches(&toast_empty);
    assert!(
        !toast_empty.batches.iter().any(|(t, _)| *t == ScreenTexture::Solid),
        "achievement toast without icon override must never emit fake solid-color swatch squares"
    );

    // With a real ItemAtlas override, the toast emits a real textured ItemAtlas quad.
    let mut icons = HashMap::new();
    icons.insert(
        (340, 0),
        SlotItem::textured(340, 1, ItemIconAtlas::Items, [0.0, 0.0, 0.0625, 0.0625], "Book"),
    );
    let toast_textured = build_achievement_toast(res, &toast, 1.0, &icons);
    assert!(
        toast_textured
            .batches
            .iter()
            .any(|(t, l)| *t == ScreenTexture::ItemAtlas && l.quad_count() == 1)
    );

    // 2. Stats Blocks tab with empty icon_overrides draws authentic `StatsIcons` slot frames
    //    and ZERO fake colored swatch squares in `Solid` (only shadow/scrollbar solids).
    let mut store = ClientStatStore::new();
    store.apply_initial_statistics(&[("stat.mineBlock.1".to_string(), 42)]);
    let mut stats_ui = StatsScreenState::new();
    stats_ui.sync_from_store(&store);
    assert!(stats_ui.select_tab(StatsTab::Blocks));
    let stats_empty = build_stats_screen(res, &stats_ui, &store, &empty_icons, 0.0, 0.0, 1.0);
    let mut stats_icons = HashMap::new();
    stats_icons.insert(
        (1, 0),
        SlotItem::textured(1, 1, ItemIconAtlas::Blocks, [0.0, 0.0, 0.0625, 0.0625], "Stone"),
    );
    let stats_textured = build_stats_screen(res, &stats_ui, &store, &stats_icons, 0.0, 0.0, 1.0);
    let solid_quads = |b: &ScreenDrawBatches| -> usize {
        b.batches
            .iter()
            .filter(|(t, _)| *t == ScreenTexture::Solid)
            .map(|(_, l)| l.quad_count())
            .sum()
    };
    assert_eq!(
        solid_quads(&stats_empty),
        solid_quads(&stats_textured),
        "missing stat icon must not emit any extra fake Solid swatch quads"
    );
    assert!(
        stats_textured
            .batches
            .iter()
            .any(|(t, l)| *t == ScreenTexture::BlockAtlas && l.quad_count() == 1)
    );

    // 3. Achievements tree with empty vs textured icon overrides emits the exact same Solid count
    //    (only backdrop + tree connectors, ZERO fake colored achievement swatch quads).
    let ach_screen = AchievementsScreenState::new();
    let ach_empty = build_achievements_screen(res, &ach_screen, &store, &empty_icons, 0.0, 0.0, 1.0);
    let ach_textured = build_achievements_screen(res, &ach_screen, &store, &icons, 0.0, 0.0, 1.0);
    assert_eq!(
        solid_quads(&ach_empty),
        solid_quads(&ach_textured),
        "missing achievement icon must not emit any fake Solid swatch quads"
    );
    assert!(
        ach_textured
            .batches
            .iter()
            .any(|(t, l)| *t == ScreenTexture::ItemAtlas && !l.is_empty())
    );
}

#[test]
fn pass33_achievements_toast_stats_and_scaled_resolution_unicode_parity() {
    let _guard = crate::i18n_bridge::test_write_guard();
    let mut map = HashMap::new();
    map.insert("achievement.get".to_string(), "Достижение получено!".to_string());
    map.insert("achievement.openInventory".to_string(), "Открыть инвентарь".to_string());
    map.insert("gui.achievements".to_string(), "Достижения".to_string());
    map.insert("gui.stats".to_string(), "Статистика".to_string());
    map.insert("gui.done".to_string(), "Готово".to_string());
    map.insert("stat.generalButton".to_string(), "Общее".to_string());
    crate::i18n_bridge::set_ui_translations(map);

    // 1. ScaledResolution odd-scale decrement when Unicode font is active (`ScaledResolution.java:27-29`)
    let res_ascii = ScaledResolution::new(1280, 720, 0, false);
    let res_unicode = ScaledResolution::new(1280, 720, 0, true);
    assert_eq!(res_ascii.scale_factor, 3);
    assert_eq!(res_unicode.scale_factor, 2);

    // 2. AchievementToast uses localized header & title and renders Cyrillic via FontUnicode04!
    let mut toast = AchievementToast::new();
    let ach = achievement_by_key("openInventory").unwrap();
    toast.display_achievement(ach, 0.0);
    assert_eq!(toast.header, "Достижение получено!");
    assert_eq!(toast.description, "Открыть инвентарь");
    let toast_batches = build_achievement_toast(res_unicode, &toast, 1.0, &HashMap::new());
    assert!(
        toast_batches
            .batches
            .iter()
            .any(|(t, l)| *t == ScreenTexture::FontUnicode04 && !l.is_empty()),
        "Localized Cyrillic achievement toast must route glyphs to FontUnicode04"
    );

    // 3. GuiAchievements & GuiStats render localized Cyrillic headers via FontUnicode04!
    let store = ClientStatStore::new();
    let ach_state = AchievementsScreenState::new();
    let ach_batches = build_achievements_screen(
        res_unicode,
        &ach_state,
        &store,
        &HashMap::new(),
        0.0,
        0.0,
        1.0,
    );
    assert!(
        ach_batches
            .batches
            .iter()
            .any(|(t, l)| *t == ScreenTexture::FontUnicode04 && !l.is_empty()),
        "Localized Cyrillic GuiAchievements must route text to FontUnicode04"
    );
    let stats_state = StatsScreenState::new();
    let stats_batches = build_stats_screen(
        res_unicode,
        &stats_state,
        &store,
        &HashMap::new(),
        0.0,
        0.0,
        1.0,
    );
    assert!(
        stats_batches
            .batches
            .iter()
            .any(|(t, l)| *t == ScreenTexture::FontUnicode04 && !l.is_empty()),
        "Localized Cyrillic GuiStats must route text to FontUnicode04"
    );

    crate::i18n_bridge::set_ui_translations(HashMap::new());
}
