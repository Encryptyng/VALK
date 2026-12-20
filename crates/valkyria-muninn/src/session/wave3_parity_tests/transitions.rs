//! Cross-packet invariants for the session dispatcher.
use super::*;
use valkyria_protocol::packets::BlockChangeRecord;

#[test]
fn tick_suppresses_movement_until_loaded_and_sends_one_update_while_sleeping() {
    let (mut session, _tx, rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    session.spawned = true;
    session.physics.set_position(0.5, 64.0, 0.5);
    let movements = || {
        rx.try_iter()
            .filter(|packet| {
                matches!(
                    packet,
                    ClientPacket::PlayerOnGround(_)
                        | ClientPacket::PlayerLook { .. }
                        | ClientPacket::PlayerPosition { .. }
                        | ClientPacket::PlayerPosLook { .. }
                )
            })
            .count()
    };
    session.tick_20tps(&mut world, PlayerInput::default(), 0., 0., None, false, false);
    assert_eq!(movements(), 0);
    world.set_block(0, 63, 0, 1 << 4);
    session.sleeping = true;
    session.camera_fx.camera_yaw = 0.1;
    session.tick_20tps(&mut world, PlayerInput::default(), 10., 0., None, false, false);
    assert_eq!(movements(), 1);
    assert!((session.camera_fx.camera_yaw - 0.06).abs() < 1e-5);
    session.sleeping = false;
    session.tick_20tps(&mut world, PlayerInput::default(), 20., 0., None, false, false);
    assert_eq!(movements(), 1);
}

#[test]
fn pack_worker_completion_is_applied_and_acknowledged_once() {
    let (mut session, _tx, rx, _connection) = make_test_session();
    let (worker, result) = std::sync::mpsc::channel();
    session.server_pack_rx = Some((session.server_pack_gen, result));
    session.poll_resource_pack_download();
    assert!(session.server_pack_rx.is_some());
    worker
        .send(Ok((PathBuf::from("pack.zip"), "pack_hash".to_owned())))
        .unwrap();
    session.poll_resource_pack_download();
    session.poll_resource_pack_download();
    assert!(session.server_pack_rx.is_none());
    assert_eq!(
        session.take_pending_server_pack_apply(),
        Some(PathBuf::from("pack.zip"))
    );
    assert!(session.take_pending_server_pack_apply().is_none());
    let acknowledgments = rx
        .try_iter()
        .filter(|packet| matches!(packet, ClientPacket::ResourcePackStatus { hash, result: 0 } if hash == "pack_hash"));
    assert_eq!(acknowledgments.count(), 1);
}

#[test]
fn game_mode_updates_keep_flight_and_edit_permissions_consistent() {
    let (mut session, tx, _rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    tx.send(ServerPacket::JoinGame {
        entity_id: 7,
        gamemode: 0x08 | 3,
        dimension: 0,
        difficulty: 2,
        max_players: 12,
        level_type: "default".into(),
        reduced_debug_info: false,
    })
    .unwrap();
    session.pump_packets(&mut world);
    assert!(session.is_hardcore);
    assert!(session.physics.is_spectator && session.physics.is_flying);
    assert!(!session.capabilities.allow_edit);

    // Transitioning to Creative while in flight preserves flight.
    tx.send(ServerPacket::ChangeGameState { reason: 3, value: 1.0 })
        .unwrap();
    session.pump_packets(&mut world);
    assert!(session.physics.is_flying && session.physics.allow_flying);
    assert!(session.capabilities.is_creative_mode && session.capabilities.allow_edit);

    tx.send(ServerPacket::Respawn {
        dimension: 0,
        difficulty: 2,
        gamemode: 2,
        level_type: "default".into(),
    })
    .unwrap();
    session.pump_packets(&mut world);
    assert!(!session.physics.is_spectator && !session.physics.is_flying);
    assert!(!session.capabilities.allow_edit && !session.capabilities.allow_flying);

    tx.send(ServerPacket::ChangeGameState { reason: 3, value: 99.0 })
        .unwrap();
    session.pump_packets(&mut world);
    assert_eq!(session.gamemode, 0);
    assert!(session.capabilities.allow_edit && !session.capabilities.disable_damage);
}

#[test]
fn same_dimension_keeps_chunks_while_dimension_change_unloads_them() {
    let (mut session, tx, _rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    let pos = BlockPos::new(-1, 64, 15);
    world.set_block(pos.x, pos.y, pos.z, 16);
    session.spawned = true;
    session.dimension = 0;
    session.set_screen(SessionScreen::Inventory);
    session.begin_container_drag(0, None);
    session.inventory.cursor = Some(ItemStack::new(1, 2, 0));
    session.potions.add_effect(ActivePotionEffect::new(1, 0, 100, false));
    let respawn = |dimension| ServerPacket::Respawn {
        dimension,
        difficulty: 2,
        gamemode: 0,
        level_type: "default".into(),
    };
    tx.send(respawn(0)).unwrap();
    session.pump_packets(&mut world);
    assert!(session.spawned);
    assert!(session.inventory.cursor.is_none() && session.container_drag.is_none());
    assert!(session.potions.is_empty());
    assert!(matches!(session.screen(), SessionScreen::None));
    assert_eq!(world.get_block(pos.x, pos.y, pos.z), 16);
    assert!(world.take_unloaded_chunks().is_empty());
    assert_eq!(session.time_until_portal, 0);

    tx.send(respawn(-1)).unwrap();
    session.pump_packets(&mut world);
    assert!(!session.spawned);
    assert_eq!(session.time_until_portal, 10);
    assert!(world.chunks.is_empty() && world.dirty_chunks.is_empty());
    assert_eq!(world.take_unloaded_chunks(), vec![pos.chunk_pos()]);
}

#[test]
fn single_and_multi_block_changes_share_portal_tracking_at_negative_coordinates() {
    let (mut session, tx, _rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    let pos = BlockPos::new(-1, 64, -17);
    let portal = 119 << 4;
    for (multi, state_id) in [(true, portal), (false, 0), (false, portal), (true, 0)] {
        tx.send(if multi {
            ServerPacket::MultiBlockChange {
                chunk_x: -1,
                chunk_z: -2,
                records: vec![BlockChangeRecord {
                    local_x: 15,
                    local_z: 15,
                    y: 64,
                    state_id,
                }],
            }
        } else {
            ServerPacket::BlockChange { pos, state_id }
        })
        .unwrap();
        session.pump_packets(&mut world);
        assert_eq!(world.get_block(pos.x, pos.y, pos.z), state_id);
        assert_eq!(session.end_portals.contains(&pos), state_id == portal);
    }
}

#[test]
fn invalid_correction_does_not_discard_last_valid_teleport_or_later_packets() {
    let (mut session, tx, rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    for x in [1.0, 2.0, f64::NAN] {
        tx.send(ServerPacket::PlayerPosLook {
            x,
            y: 64.,
            z: -3.,
            yaw: 90.,
            pitch: 10.,
            flags: 0,
        })
        .unwrap();
    }
    tx.send(ServerPacket::ServerDifficulty(3)).unwrap();
    let (x, _, z, yaw, pitch) = session.pump_packets(&mut world).unwrap();
    assert_eq!((x, z, yaw, pitch), (2., -3., 90., 10.));
    assert_eq!(session.difficulty, 3);
    let acknowledged = rx
        .try_iter()
        .filter(|p| matches!(p, ClientPacket::PlayerPosLook { .. }))
        .count();
    assert_eq!(acknowledged, 2);
}
