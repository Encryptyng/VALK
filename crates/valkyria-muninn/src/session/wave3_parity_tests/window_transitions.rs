//! Exercise screen selection through real incoming packets with the offline transport.
use super::*;

#[test]
fn enchanting_animation_resets_when_the_server_replaces_the_window_between_ticks() {
    let (mut session, tx, _rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    tx.send(open(8, "minecraft:enchanting_table", 0)).unwrap();
    tx.send(ServerPacket::SetSlot {
        window_id: 8,
        slot: 0,
        item: Some(ItemStack::new(340, 1, 0)),
    })
    .unwrap();
    session.pump_packets(&mut world);
    session.tick_enchanting_book();
    let window = session.screen.window().unwrap();
    assert_eq!(window.book_pose(0.0).unwrap().0, 0.0);
    assert_eq!(window.book_pose(0.5).unwrap().0, 0.1);
    assert_eq!(window.book_pose(1.0).unwrap().0, 0.2);
    tx.send(open(9, "minecraft:enchanting_table", 0)).unwrap();
    session.pump_packets(&mut world);
    assert_eq!(session.screen.window().unwrap().book_pose(1.0), Some((0.0, 0.0)));
    tx.send(open(10, "minecraft:furnace", 0)).unwrap();
    session.pump_packets(&mut world);
    assert!(session.screen.window().unwrap().book_pose(1.0).is_none());
}

#[test]
fn respawn_outside_spectator_mode_closes_the_menu() {
    let (mut session, tx, _rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    session.gamemode = 3;
    session.open_spectator_root();
    assert!(session.spectator.hud.open);
    tx.send(ServerPacket::Respawn {
        dimension: 0,
        difficulty: 2,
        gamemode: 0,
        level_type: "default".into(),
    })
    .unwrap();
    session.pump_packets(&mut world);
    assert!(!session.spectator.hud.open);
}

fn open(window_id: u8, window_type: &str, slot_count: u8) -> ServerPacket {
    ServerPacket::OpenWindow {
        window_id,
        window_type: window_type.to_owned(),
        title_json: r#"{"text":"Test window"}"#.into(),
        slot_count,
        entity_id: Some(50),
    }
}

#[test]
fn server_windows_agree_on_slot_data_hit_testing_and_rendering() {
    let (mut session, tx, _rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    session.spawned = true;
    for (name, reported, expected, upper_slots) in [
        ("minecraft:chest", 27, WindowKind::Chest, 27),
        ("custom:selector", 54, WindowKind::Chest, 54),
        ("minecraft:crafting_table", 0, WindowKind::Crafting, 10),
        ("minecraft:furnace", 0, WindowKind::Furnace, 3),
        ("minecraft:anvil", 0, WindowKind::Anvil, 3),
        ("minecraft:enchanting_table", 0, WindowKind::EnchantingTable, 2),
        ("minecraft:brewing_stand", 0, WindowKind::BrewingStand, 4),
        ("minecraft:dispenser", 9, WindowKind::Dispenser, 9),
        ("minecraft:dropper", 0, WindowKind::Dispenser, 9),
        ("minecraft:hopper", 5, WindowKind::Hopper, 5),
        ("minecraft:beacon", 0, WindowKind::Beacon, 1),
        ("minecraft:villager", 0, WindowKind::Merchant, 3),
        ("EntityHorse", 2, WindowKind::Horse, 2),
        ("EntityHorse", 17, WindowKind::Horse, 17),
    ] {
        tx.send(open(9, name, reported)).unwrap();
        session.pump_packets(&mut world);
        assert!(session.any_screen_open());
        assert_eq!(session.window_kind(), Some(expected), "{name}");
        let container = session.open_container().unwrap();
        assert_eq!(container.slot_count, upper_slots, "{name}");
        assert_eq!(container.title, "Test window");
        assert_eq!(container.window_id, 9);
        let last = (container.slots.len() - 1) as i16;
        for scale in [1, 2, 3] {
            let res = ScaledResolution::new(1280, 720, scale, false);
            let (x, y) = session.slot_gui_pos(res, last).expect(name);
            let px = ((x + 8) * res.scale_factor as i32) as f32;
            let py = ((y + 8) * res.scale_factor as i32) as f32;
            assert_eq!(
                session.container_slot_at_with_pos(res, px, py),
                Some((last, x, y)),
                "{name}"
            );
            let (immediate, cached, _) = session.build_screen_batches_cached_with_post_doll(res, px, py);
            assert!(immediate.is_some() ^ cached.is_some(), "{name}");
            let (screen, _) = session.build_screen_batches_with_post_doll(res, px, py);
            assert!(screen.is_some_and(|s| !s.is_empty()), "{name}");
        }
    }
}

#[test]
fn manual_close_is_deferred_once_and_server_close_never_echoes() {
    let (mut session, tx, rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    session.spawned = true;
    session.defer_gui_packets = true;
    let closes = || {
        rx.try_iter()
            .filter_map(|p| match p {
                ClientPacket::CloseWindow(id) => Some(id),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    tx.send(open(17, "minecraft:furnace", 0)).unwrap();
    session.pump_packets(&mut world);
    session.close_active_screen();
    session.close_active_screen();
    assert!(session.open_container().is_none());
    assert!(closes().is_empty());
    session.flush_pending_gui_packets();
    assert_eq!(closes(), vec![17]);

    for screen in [SessionScreen::Inventory, SessionScreen::Creative] {
        session.set_screen(screen);
        session.close_active_screen();
        session.flush_pending_gui_packets();
        assert_eq!(closes(), vec![0]);
    }

    tx.send(open(19, "minecraft:anvil", 0)).unwrap();
    tx.send(ServerPacket::CloseWindow(99)).unwrap();
    session.pump_packets(&mut world);
    assert!(!session.any_screen_open());
    session.flush_pending_gui_packets();
    assert!(closes().is_empty());
}

#[test]
fn server_close_while_a_dialog_is_open_keeps_chat_and_pause_intact() {
    let (mut session, tx, _rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    session.spawned = true;
    session.set_screen(SessionScreen::ChatInput);
    session.confirm_link_screen = Some(valkyria_ui::extra_menus::ConfirmLinkState::new("https://example.com/"));
    tx.send(ServerPacket::CloseWindow(1)).unwrap();
    session.pump_packets(&mut world);
    assert!(matches!(session.screen(), SessionScreen::ChatInput));
    assert!(session.confirm_link_screen.is_some());
    let res = ScaledResolution::new(1280, 720, 2, false);
    let (immediate, cached, _) = session.build_screen_batches_cached_with_post_doll(res, 0., 0.);
    assert!(immediate.is_some() && cached.is_none());
    session.confirm_link_screen = None;
    session.set_screen(SessionScreen::PauseMenu);
    tx.send(ServerPacket::CloseWindow(0)).unwrap();
    session.pump_packets(&mut world);
    assert!(session.is_pause_menu_open());
}

#[test]
fn replacing_a_window_clears_drag_and_ignores_stale_packets() {
    let (mut session, tx, rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    session.spawned = true;
    tx.send(open(2, "EntityHorse", 17)).unwrap();
    session.pump_packets(&mut world);
    session.begin_container_drag(0, Some(9));
    session.inventory.cursor = Some(ItemStack::new(1, 16, 0));
    session.shift_clicked_slot = session.inventory.cursor.clone();
    session.last_inv_click_slot = 9;
    tx.send(open(3, "minecraft:furnace", 0)).unwrap();
    tx.send(ServerPacket::SetSlot {
        window_id: 2,
        slot: 1,
        item: Some(ItemStack::new(1, 5, 0)),
    })
    .unwrap();
    session.pump_packets(&mut world);
    assert_eq!(session.window_kind(), Some(WindowKind::Furnace));
    assert_eq!(session.screen.window().unwrap().horse_entity_id, None);
    assert!(session.container_drag.is_none());
    assert!(session.inventory.cursor.is_none());
    assert!(session.shift_clicked_slot.is_none());
    assert_eq!(session.last_inv_click_slot, -1);
    assert!(session.open_container().unwrap().slots[1].is_none());
    assert!(!rx.try_iter().any(|p| matches!(p, ClientPacket::CloseWindow(_))));
}

#[test]
fn live_mode_switch_keeps_cursor_and_does_not_replace_server_windows() {
    let (mut session, tx, rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    session.spawned = true;
    session.set_screen(SessionScreen::Inventory);
    let held = Some(ItemStack::new(1, 2, 0));
    session.inventory.cursor = held.clone();
    session.begin_container_drag(1, Some(9));
    tx.send(ServerPacket::ChangeGameState { reason: 3, value: 1.0 })
        .unwrap();
    session.pump_packets(&mut world);
    assert!(matches!(session.screen(), SessionScreen::Creative));
    assert!(session.container_drag.is_none());
    assert_eq!(session.inventory.cursor, held);
    tx.send(ServerPacket::ChangeGameState { reason: 3, value: 0.0 })
        .unwrap();
    session.pump_packets(&mut world);
    assert!(matches!(session.screen(), SessionScreen::Inventory));
    assert_eq!(session.inventory.cursor, held);
    tx.send(open(2, "minecraft:chest", 27)).unwrap();
    tx.send(ServerPacket::ChangeGameState { reason: 3, value: 1.0 })
        .unwrap();
    session.pump_packets(&mut world);
    assert_eq!(session.window_kind(), Some(WindowKind::Chest));
    assert!(!rx.try_iter().any(|p| matches!(p, ClientPacket::CloseWindow(_))));
}
