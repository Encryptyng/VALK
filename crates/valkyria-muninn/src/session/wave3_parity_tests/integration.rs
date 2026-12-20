//! Scenarios spanning several client subsystems.
use super::*;

#[test]
fn pass1_and_pass2_vanilla_client_parity() {
    let (mut sess, s2c_tx, c2s_rx, _conn) = make_test_session();
    let mut world = ClientWorld::new();

    // 1. JoinGame resets has_valid_health -> first UpdateHealth(16.0) must NOT trigger hurt_time!
    let _ = s2c_tx.send(ServerPacket::JoinGame {
        entity_id: 10,
        gamemode: 2, // Adventure
        dimension: 0,
        difficulty: 1,
        max_players: 20,
        level_type: "flat".into(),
        reduced_debug_info: false,
    });
    let _ = s2c_tx.send(ServerPacket::UpdateHealth {
        health: 16.0,
        food: 20,
        saturation: 5.0,
    });
    sess.pump_packets(&mut world);
    assert_eq!(sess.camera_fx.hurt_time, 0.0, "initial UpdateHealth must not trigger hurt shake");
    assert!(!sess.capabilities.allow_edit, "Adventure JoinGame sets allow_edit=false");

    // Second UpdateHealth dropping to 12.0 MUST trigger hurt_time = 10
    let _ = s2c_tx.send(ServerPacket::UpdateHealth {
        health: 12.0,
        food: 20,
        saturation: 5.0,
    });
    sess.pump_packets(&mut world);
    assert_eq!(sess.camera_fx.hurt_time, 10.0, "subsequent health drop must trigger hurt shake");

    // 2. Adventure CanDestroy gate (`PlayerControllerMP.clickBlock`)
    let stone_pos = BlockPos::new(2, 64, 2);
    let dirt_pos = BlockPos::new(3, 64, 2);
    world.set_block(stone_pos.x, stone_pos.y, stone_pos.z, 1u16 << 4);
    world.set_block(dirt_pos.x, dirt_pos.y, dirt_pos.z, 3u16 << 4);
    assert!(
        !sess.can_destroy_block_in_gamemode(&world, stone_pos),
        "Adventure cannot destroy stone bare-handed"
    );
    let mut cd_nbt = valkyria_nbt::NbtCompound::new();
    cd_nbt.set_list(
        "CanDestroy",
        vec![valkyria_nbt::NbtTag::String("minecraft:stone".into())],
    );
    sess.inventory.slots[36] = Some(ItemStack::with_nbt(278, 1, 0, cd_nbt));
    sess.inventory.selected_hotbar = 0;
    assert!(
        sess.can_destroy_block_in_gamemode(&world, stone_pos),
        "Adventure CanDestroy allows stone"
    );
    assert!(
        !sess.can_destroy_block_in_gamemode(&world, dirt_pos),
        "Adventure CanDestroy still blocks dirt"
    );

    // 3. WorldBorder contains check (`PlayerControllerMP`)
    sess.world_border.params.center_x = 0.0;
    sess.world_border.params.center_z = 0.0;
    sess.world_border.params.radius = 10.0; // [-10, 10)
    assert!(sess.world_border_contains_block(BlockPos::new(5, 64, 5)));
    assert!(!sess.world_border_contains_block(BlockPos::new(15, 64, 5)));

    // 4. Discrete >20 CPS attacks: lmb_pressed + extra_lmb_clicks=2 -> 3 C02 Attack packets in 1 tick!
    let _ = s2c_tx.send(ServerPacket::PlayerPosLook {
        x: 0.0,
        y: 64.0,
        z: 0.0,
        yaw: 0.0,
        pitch: 0.0,
        flags: 0,
    });
    sess.pump_packets(&mut world);
    sess.gamemode = 0;
    sess.capabilities.allow_edit = true;
    sess.left_click_counter = 0;
    sess.entities.spawn_mob(77, 54, 0, 64 * 32, 2 * 32, 0, 0, 0, 0, 0, 0);
    let entity_hit = EntityHit {
        entity_id: 77,
        hit_pos: [0.0, 65.0, 1.6],
        distance: 1.6,
    };
    while c2s_rx.try_recv().is_ok() {}
    sess.tick_20tps_with_actions(
        &mut world,
        PlayerInput::default(),
        0.0,
        0.0,
        None,
        true,
        false,
        true,
        TickActions {
            lmb_pressed: true,
            extra_lmb_clicks: 2,
            ..Default::default()
        },
        None,
        Some(&entity_hit),
    );
    let attack_count = c2s_rx
        .try_iter()
        .filter(|p| {
            matches!(
                p,
                ClientPacket::UseEntity {
                    target_id: 77,
                    action: 1,
                    ..
                }
            )
        })
        .count();
    assert_eq!(attack_count, 3, "3 discrete clicks in 1 tick must emit 3 C02 Attack packets");

    // 5. Respawn into new dimension sets time_until_portal = 10 (`EntityPlayerSP.java:536-546`)
    let _ = s2c_tx.send(ServerPacket::Respawn {
        dimension: -1,
        difficulty: 1,
        gamemode: 0,
        level_type: "flat".into(),
    });
    sess.pump_packets(&mut world);
    assert_eq!(sess.time_until_portal, 10);
    assert!(!sess.has_valid_health);
}

#[test]
fn pass3_item_renderer_equip_outline_sleep_cam_and_sky_rd_parity() {
    let (mut sess, s2c_tx, _c2s_rx, _connected) = make_test_session();
    let mut world = ClientWorld::new();
    let _ = s2c_tx.send(ServerPacket::JoinGame {
        entity_id: 1,
        gamemode: 0,
        dimension: 0,
        difficulty: 2,
        max_players: 20,
        level_type: "default".into(),
        reduced_debug_info: false,
    });
    sess.pump_packets(&mut world);
    // Stone at (2, 64, 2), Chest (54) at (3, 64, 2), Bed head facing NORTH (meta=2|8=10) at (4, 64, 2)
    world.set_block(2, 64, 2, 1 << 4);
    world.set_block(3, 64, 2, 54 << 4);
    world.set_block(4, 64, 2, (26 << 4) | 10);

    // 1. `ItemRenderer.updateEquippedItem()` (`ItemRenderer.java:439-462`):
    // Put Diamond Sword (276) in slot 0, Apple (260) in slot 1.
    sess.inventory.slots[36] = Some(ItemStack::new(276, 1, 0));
    sess.inventory.slots[37] = Some(ItemStack::new(260, 1, 0));
    sess.inventory.select_hotbar(0);
    // The first update installs the sword at height 0, then raises it by 0.4 per tick.
    for tick in 0..4 {
        if tick == 1 {
            assert_eq!(sess.equip_progress, 0.0);
            assert_eq!(sess.first_person_rendered_item().map(|s| s.item_id), Some(276));
        }
        sess.tick_20tps_with_actions(
            &mut world,
            PlayerInput::default(),
            0.0,
            0.0,
            None,
            false,
            false,
            false,
            TickActions::default(),
            None,
            None,
        );
    }
    assert_eq!(sess.first_person_rendered_item().map(|s| s.item_id), Some(276));
    assert!((sess.equip_progress - 1.0).abs() < 1e-5);

    // Switch to slot 1: old sword MUST lower first (1.0 -> 0.6 -> 0.2 -> 0.0), only swapping once < 0.1!
    sess.select_hotbar(1);
    assert!((sess.equip_progress - 1.0).abs() < 1e-5, "hotbar switch must not snap equip_progress to 0");
    sess.tick_20tps_with_actions(
        &mut world,
        PlayerInput::default(),
        0.0,
        0.0,
        None,
        false,
        false,
        false,
        TickActions::default(),
        None,
        None,
    );
    assert_eq!(sess.first_person_rendered_item().map(|s| s.item_id), Some(276), "tick 1 still lowers old sword");
    assert!((sess.equip_progress - 0.6).abs() < 1e-5);
    sess.tick_20tps_with_actions(
        &mut world,
        PlayerInput::default(),
        0.0,
        0.0,
        None,
        false,
        false,
        false,
        TickActions::default(),
        None,
        None,
    );
    assert_eq!(sess.first_person_rendered_item().map(|s| s.item_id), Some(276), "tick 2 still lowers old sword");
    assert!((sess.equip_progress - 0.2).abs() < 1e-5);
    sess.tick_20tps_with_actions(
        &mut world,
        PlayerInput::default(),
        0.0,
        0.0,
        None,
        false,
        false,
        false,
        TickActions::default(),
        None,
        None,
    );
    assert_eq!(sess.first_person_rendered_item().map(|s| s.item_id), Some(260), "tick 3 drops < 0.1 and swaps to apple");
    assert!(sess.equip_progress.abs() < 1e-5);

    // 2. `EntityRenderer.isDrawBlockOutline()` (`EntityRenderer.java:963-984`):
    let stone_pos = BlockPos::new(2, 64, 2);
    let chest_pos = BlockPos::new(3, 64, 2);
    sess.gamemode = 3; // Spectator
    sess.capabilities.allow_edit = false;
    assert!(!sess.should_draw_block_outline(&world, stone_pos), "Spectator hides stone outline");
    assert!(sess.should_draw_block_outline(&world, chest_pos), "Spectator shows IInventory chest outline");

    sess.gamemode = 2; // Adventure
    sess.capabilities.allow_edit = false;
    sess.inventory.slots[37] = Some(ItemStack::new(1, 1, 0));
    assert!(!sess.should_draw_block_outline(&world, stone_pos), "Adventure without CanDestroy/CanPlaceOn hides outline");
    let mut cpo = NbtCompound::new();
    cpo.set_list("CanPlaceOn", vec![NbtTag::String("minecraft:stone".into())]);
    sess.inventory.slots[37] = Some(ItemStack::with_nbt(1, 1, 0, cpo));
    assert!(sess.should_draw_block_outline(&world, stone_pos), "Adventure CanPlaceOn shows outline");

    // 3. `EntityRenderer.orientCamera` sleeping pose (`EntityRenderer.java:491-505, 555-565`):
    let bed_pos = BlockPos::new(4, 64, 2);
    let _ = s2c_tx.send(ServerPacket::UseBed { entity_id: 1, pos: bed_pos });
    sess.pump_packets(&mut world);
    assert!(sess.sleeping);
    assert_eq!(sess.sleep_bed_pos, Some(bed_pos));
    let (cam_pos, cam_yaw, cam_pitch) = sess.sleeping_camera_pose(&world, [4.5, 64.6875, 2.5]);
    assert!((cam_pos[1] - (64.6875 + 0.9)).abs() < 1e-6);
    // Bed meta & 3 == 2 (NORTH) -> 2 * 90 - 180 = 0.0 deg (looking South toward foot)
    assert!((cam_yaw - 0.0).abs() < 1e-5, "bed north yaw={cam_yaw}");
    assert!((cam_pitch - 0.0).abs() < 1e-5);

    // 4. `EntityRenderer.java:1058-1072`: render_distance < 4 omits stars/sun/moon!
    let sky = sess.current_sky_for_view(&world, [0.0, 64.0, 0.0], 0.0, 0.0, 4, 0.0);
    let rd3 = sess.build_textured_sky_and_shadows(&world, [0.0, 64.0, 0.0], &sky, 0.0, false, false, 3);
    let rd4 = sess.build_textured_sky_and_shadows(&world, [0.0, 64.0, 0.0], &sky, 0.0, false, false, 4);
    assert!(rd3.sun_verts.is_empty() && rd3.moon_verts.is_empty() && rd3.starfield_verts.is_empty());
    assert!(!rd4.sun_verts.is_empty() && !rd4.moon_verts.is_empty());
}

#[test]
fn pass14_screens_and_input_1to1() {
    let (mut sess, s2c_tx, c2s_rx, _connected) = make_test_session();
    let mut world = ClientWorld::new();
    let res = valkyria_ui::vanilla_hud::calc_gui_scale(1280, 720, 0);
    let s = res.scale_factor as f32;
    sess.spawned = true;
    sess.self_entity_id = 1;

    // 1. Live Survival -> Creative inventory switch via S2B(3) (`GuiInventory.java:26-32`)
    sess.gamemode = 0;
    sess.set_screen(SessionScreen::Inventory);
    let _ = s2c_tx.send(ServerPacket::ChangeGameState {
        reason: 3,
        value: 1.0,
    });
    sess.pump_packets(&mut world);
    assert!(sess.screen().is_creative(), "S2B(3, 1.0) while Inventory open must switch to Creative screen");

    // 2. Creative MMB clone drag works with a 1-item cursor stack across multiple slots (`GuiContainer.java:367`)
    //    and computes `drag_splitting_remnant() == Some(max_stack)` (`GuiContainer.java:244`).
    sess.set_screen(SessionScreen::Inventory);
    sess.inventory.slots[9] = None;
    sess.inventory.slots[10] = None;
    sess.inventory.cursor = Some(ItemStack {
        item_id: 1, // Stone (max_stack 64)
        count: 1,
        damage: 0,
        nbt: None,
    });
    sess.begin_container_drag(2, Some(9));
    let (gx10, gy10) = sess.slot_gui_pos(res, 10).expect("slot 10 pos");
    sess.update_container_drag(
        res,
        ((gx10 + 8) as f32) * s,
        ((gy10 + 8) as f32) * s,
        false,
        false,
        true,
    );
    assert_eq!(
        sess.drag_slots(),
        vec![9, 10],
        "Creative MMB drag with 1-item stack must visit 2+ slots"
    );
    assert_eq!(sess.drag_splitting_remnant(), Some(64));

    // 3. LMB even-split exact remnant == 0 (`GuiContainer.java:116-123`) & alternate-button drag cancel (`GuiContainer.java:318`)
    sess.inventory.cursor = Some(ItemStack {
        item_id: 1,
        count: 2,
        damage: 0,
        nbt: None,
    });
    sess.begin_container_drag(0, Some(9));
    sess.container_drag.as_mut().unwrap().slots.push(10);
    assert_eq!(sess.drag_splitting_remnant(), Some(0));

    // 3b. Live drag-split preview (`GuiContainer.drawSlot`):
    // - Empty dragged slots receive the full preview icon + `drag_highlight = true`
    // - RMB 1-per-slot on empty slot has count=1 & `count_override = None` (NO "1" text!)
    // - RMB 1-per-slot on existing stack of 5 updates to count=6 (zero overlapping old count)
    // - LMB drag hitting max_stack (64) produces yellow `"§e64"` override!
    sess.inventory.slots[9] = None;
    sess.inventory.slots[10] = Some(ItemStack::new(5, 5, 0)); // 5 Oak Planks
    sess.inventory.slots[11] = Some(ItemStack::new(5, 60, 0)); // 60 Oak Planks
    sess.inventory.cursor = Some(ItemStack::new(5, 20, 0)); // 20 Oak Planks on cursor
    sess.begin_container_drag(1, Some(9));
    sess.container_drag.as_mut().unwrap().slots.push(10);
    let p9 = sess.drag_split_preview_for_slot(9).expect("empty slot 9 drag preview");
    assert_eq!(p9.item_id, 5);
    assert_eq!(p9.count, 1);
    assert!(p9.uv.is_some(), "empty dragged slot MUST render preview item icon UV");
    assert!(p9.drag_highlight);
    assert_eq!(p9.count_override, None, "count=1 preview must NOT force '1' text");

    let p10 = sess.drag_split_preview_for_slot(10).expect("non-empty slot 10 drag preview");
    assert_eq!(p10.item_id, 5);
    assert_eq!(p10.count, 6);
    assert!(p10.drag_highlight);
    assert_eq!(p10.count_override, None);

    // LMB split of 20 across 2 slots = +10 each -> slot 11 (60 + 10 = 70) caps at yellow §e64
    sess.begin_container_drag(0, Some(9));
    sess.container_drag.as_mut().unwrap().slots.push(11);
    let p11 = sess.drag_split_preview_for_slot(11).expect("capped slot 11 drag preview");
    assert_eq!(p11.count, 64);
    assert_eq!(p11.count_override.as_deref(), Some("§e64"));

    // Verify live `build_screen_batches_with_post_doll` emits drag-split highlight BEHIND icons
    let (inv_opt, _) = sess.build_screen_batches_with_post_doll(res, 0.0, 0.0);
    let inv = inv_opt.expect("inventory batches");
    let hl_idx = inv
        .batches
        .iter()
        .position(|(t, l)| {
            *t == valkyria_ui::ScreenTexture::Solid
                && l.vertices
                    .iter()
                    .any(|v| v.color == valkyria_ui::DRAG_SPLIT_HIGHLIGHT_COLOR)
        })
        .expect("missing drag-split highlight Solid batch");
    let icon_idx = inv
        .batches
        .iter()
        .enumerate()
        .skip(hl_idx + 1)
        .find(|(_, (t, l))| {
            matches!(
                t,
                valkyria_ui::ScreenTexture::BlockIconAtlas
                    | valkyria_ui::ScreenTexture::BlockAtlas
                    | valkyria_ui::ScreenTexture::ItemAtlas
            ) && l.quad_count() >= 2
        })
        .map(|(i, _)| i)
        .expect("missing preview icon atlas batch drawn AFTER drag-split highlight");
    assert!(
        hl_idx < icon_idx,
        "drag-split highlight must render behind preview item icons"
    );

    // Restore LMB drag cancel check
    sess.begin_container_drag(0, Some(9));
    sess.container_drag.as_mut().unwrap().slots.push(10);
    sess.handle_non_creative_slot_click(11, true, false);
    assert!(sess.container_drag.is_none(), "Pressing RMB during LMB drag must cancel drag");
    assert!(sess.drag_slots().is_empty());

    // 4. Closing ChatInput resets chat scroll (`GuiChat.java:53-56`)
    for i in 0..30 {
        let _ = s2c_tx.send(ServerPacket::Chat {
            json: format!(r#"{{"text":"line {}"}}"#, i),
            position: 0,
        });
    }
    sess.pump_packets(&mut world);
    sess.set_screen(SessionScreen::ChatInput);
    sess.chat.scroll(5, 20);
    assert!(sess.chat.scroll_pos() > 0);
    sess.close_active_screen();
    assert_eq!(sess.chat.scroll_pos(), 0, "Closing ChatInput must reset scroll to 0");

    // 5. Death (`S06 health <= 0`) closes open container, sends CloseWindow, and clears drag/sleeping state
    while c2s_rx.try_recv().is_ok() {}
    sess.set_screen(SessionScreen::from_container(OpenContainer::new(7, "minecraft:chest", "Chest", 27)));
    sess.sleeping = true;
    sess.begin_container_drag(0, Some(0));
    sess.container_drag.as_mut().unwrap().slots.push(1);
    let _ = s2c_tx.send(ServerPacket::UpdateHealth {
        health: 0.0,
        food: 20,
        saturation: 5.0,
    });
    sess.pump_packets(&mut world);
    assert!(sess.dead_screen);
    assert!(sess.open_container().is_none());
    assert!(!sess.sleeping);
    assert!(sess.container_drag.is_none());
    let mut saw_close_7 = false;
    while let Ok(pkt) = c2s_rx.try_recv() {
        if matches!(pkt, ClientPacket::CloseWindow(7)) {
            saw_close_7 = true;
        }
    }
    assert!(saw_close_7, "Dying with an open container must send CloseWindow(window_id)");
}

#[test]
fn gameplay_clicks_use_current_eye_and_preserve_distinct_button_presses() {
    use valkyria_render::{CameraState, FrameInput, LiveKeyBindings};

    for (prev_z, current_z, expected) in [(0.0, 0.25, 2), (0.25, 0.0, 0)] {
        let (mut session, tx, rx, _alive) = make_test_session();
        let mut world = ClientWorld::new();
        tx.send(ServerPacket::JoinGame {
            entity_id: 1, gamemode: 0, dimension: 0, difficulty: 2, max_players: 8,
            level_type: "flat".into(), reduced_debug_info: false,
        }).unwrap();
        tx.send(ServerPacket::PlayerPosLook {
            x: 0., y: 64., z: current_z, yaw: 0., pitch: 0., flags: 0,
        }).unwrap();
        session.pump_packets(&mut world);
        for x in -2..=2 {
            for z in -2..=5 { world.set_block(x, 63, z, 1 << 4); }
        }
        session.physics.set_position(0.,64.,current_z);
        session.physics.prev_pos_z = prev_z;
        session.physics.prev_pos_y = 64.;
        session.physics.on_ground = true;
        session.left_click_counter = 0;
        session.entities.spawn_player(10, [10; 16], "Opponent".into(), 0, 64*32, 112, 0, 0);
        while rx.try_recv().is_ok() {}
        let input = FrameInput {
            left_click_pressed: true, left_click_count: 2, left_mouse_down: true,
            mouse_grabbed: true, display_width: 854, display_height: 480,
            yaw_rad: std::f32::consts::FRAC_PI_2, ..Default::default()
        };
        let camera = CameraState {
            pos: [0.,65.62,current_z], yaw_rad: input.yaw_rad, pitch_rad: 0.,
        };
        session.update_with_app_state(
            &mut world, &camera, &input, 0.0501, 20., &mut crate::SessionInputState::default(),
            &LiveKeyBindings::default(), false, false, false, 4, false,
        );
        let packets: Vec<_> = rx.try_iter().collect();
        let attacks = packets.iter().filter(|p| matches!(
            p, ClientPacket::UseEntity { target_id: 10, action: 1 }
        )).count();
        let swings = packets.iter().filter(|p| matches!(p, ClientPacket::Animation)).count();
        assert_eq!(attacks, expected);
        // A miss starts the ordinary cooldown and suppresses the second swing.
        assert_eq!(swings, expected.max(1));
    }
}
