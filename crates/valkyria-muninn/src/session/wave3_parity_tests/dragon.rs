//! Offline protocol 47. Exercise the live cursor, click handler, C02 encoder,
//! integrated server decoder and S1C health reply without a renderer or socket.
use super::*;
use valkyria_core::jmath::{cos, sin};
use valkyria_server::{DirectServerHarness, IntegratedServerConfig};

#[test]
fn dragon_cursor_to_c02_and_server_health() {
    for crowd in [0, 40] {
        for offset in 1..=7 {
            let expected_hp = if offset == 1 { 199.0 } else { 198.75 };
            let mut srv = DirectServerHarness::new(IntegratedServerConfig {
                seed: 189,
                superflat: true,
                gamemode: 0,
                difficulty: 2,
                allow_cheats: true,
                view_distance: 1,
                ..Default::default()
            });
            let cid = srv.add_player("TestPlayer");
            let (mut session, tx, rx, _alive) = make_test_session();
            let mut world = ClientWorld::new();
            for packet in srv.drain_s2c_decoded(cid) {
                if matches!(packet, ServerPacket::JoinGame { .. }) {
                    tx.send(packet).unwrap();
                }
            }
            srv.send_chat(cid, "/summon EnderDragon 0 80 0").unwrap();
            let spawn = srv
                .drain_s2c_decoded(cid)
                .into_iter()
                .find(|p| matches!(p, ServerPacket::SpawnMob { mob_type: 63, .. }))
                .unwrap();
            let ServerPacket::SpawnMob {
                entity_id: parent,
                yaw,
                x_fixed,
                y_fixed,
                z_fixed,
                ..
            } = spawn
            else {
                unreachable!()
            };
            tx.send(spawn).unwrap();
            session.pump_packets(&mut world);
            srv.step_tick();
            srv.drain_s2c_raw(cid);
            session.entities.tick_all();

            // The straight pose on the first frame uses the S0F yaw. Look
            // vertically down on the selected extremity, away from the torso.
            let (x, y, z) = (
                f64::from(x_fixed) / 32.0,
                f64::from(y_fixed) / 32.0,
                f64::from(z_fixed) / 32.0,
            );
            let angle = valkyria_entities::angle_byte_to_deg(yaw) * std::f32::consts::PI / 180.0;
            let (s, c) = (sin(angle), cos(angle));
            let eye = match offset {
                1 => [x + f64::from(s * 5.5), y + 5.0, z - f64::from(c * 5.5)],
                2 => [x + f64::from(s * 0.5), y + 5.0, z - f64::from(c * 0.5)],
                3..=5 => {
                    let length = 1.5 + 2.0 * (offset - 2) as f32;
                    [
                        x - f64::from(s * length),
                        y + 5.5,
                        z + f64::from(c * length),
                    ]
                }
                6 => [x + f64::from(c * 4.5), y + 6.0, z + f64::from(s * 4.5)],
                7 => [x - f64::from(c * 4.5), y + 7.0, z - f64::from(s * 4.5)],
                _ => unreachable!(),
            };
            let feet = eye[1] - f64::from(session.physics.eye_height());
            srv.send_chat(
                cid,
                &format!(
                    "/tp TestPlayer {:.12} {feet:.12} {:.12} 0 90",
                    eye[0], eye[2]
                ),
            )
            .unwrap();
            for packet in srv.drain_s2c_decoded(cid) {
                if matches!(packet, ServerPacket::PlayerPosLook { .. }) {
                    tx.send(packet).unwrap();
                }
            }
            session.pump_packets(&mut world);
            let pos = srv.player_pos(cid).unwrap();
            assert!(
                (pos[1] - feet).abs() < 1e-6,
                "player teleport failed at {pos:?}"
            );
            for i in 0..crowd {
                session
                    .entities
                    .spawn_mob(1000 + i, 92, 6400, 2560, 6400, 0, 0, 0, 0, 0, 0);
            }
            let actual_eye = [
                session.physics.pos_x,
                session.physics.pos_y + f64::from(session.physics.eye_height()),
                session.physics.pos_z,
            ];
            let far = [actual_eye[0], actual_eye[1] + 1.5, actual_eye[2]];
            assert!(
                session
                    .raycast_target_ex(&world, far, 0.0, 90.0)
                    .1
                    .is_none()
            );
            session.gamemode = 1;
            assert_eq!(
                session
                    .raycast_target_ex(&world, far, 0.0, 90.0)
                    .1
                    .unwrap()
                    .entity_id,
                parent + offset
            );
            session.gamemode = 0;
            let [bx, by, bz] = actual_eye.map(|a| a.floor() as i32);
            world.set_block(bx, by - 1, bz, 1 << 4);
            let (obstacle, hidden) = session.raycast_target_ex(&world, actual_eye, 0.0, 90.0);
            assert!(
                obstacle.is_some() && hidden.is_none(),
                "occluded part {offset}"
            );
            world.set_block(bx, by - 1, bz, 0);
            let (block, entity) = session.raycast_target_ex(&world, actual_eye, 0.0, 90.0);
            assert!(block.is_none());
            let hit = entity.unwrap_or_else(|| {
                panic!("no dragon part for offset={offset} crowd={crowd} eye={actual_eye:?}")
            });
            assert_eq!(hit.entity_id, parent + offset);
            assert!((hit.distance - 1.9).abs() < 1e-5);
            while rx.try_recv().is_ok() {}
            session.tick_20tps_with_actions(
                &mut world,
                PlayerInput::default(),
                0.0,
                90.0,
                None,
                true,
                false,
                true,
                TickActions {
                    lmb_pressed: true,
                    ..Default::default()
                },
                None,
                Some(&hit),
            );
            let attack = rx
                .try_iter()
                .find(|p| matches!(p, ClientPacket::UseEntity { action: 1, .. }))
                .expect("C02 attack");
            assert!(
                matches!(attack,ClientPacket::UseEntity{target_id,action:1} if target_id==parent+offset)
            );
            let (id, bytes) = attack.encode().unwrap();
            assert_eq!(id, 0x02);
            // The first ID after the final wing must not alias any part.
            srv.inject_client_packet(
                cid,
                &ClientPacket::UseEntity {
                    target_id: parent + 8,
                    action: 1,
                },
            )
            .unwrap();
            assert!(!srv.drain_s2c_decoded(cid).iter().any(
                |p| matches!(p,ServerPacket::EntityMetadata{entity_id,..} if *entity_id==parent)
            ));
            srv.inject_raw_c2s(cid, id, &bytes).unwrap();
            let hp = srv
                .drain_s2c_decoded(cid)
                .into_iter()
                .find_map(|p| match p {
                    ServerPacket::EntityMetadata { entity_id, entries } if entity_id == parent => {
                        entries.into_iter().find_map(|entry| match entry.value {
                            EntityMetadataValue::Float(hp) if entry.index == 6 => Some(hp),
                            _ => None,
                        })
                    }
                    _ => None,
                });
            assert_eq!(
                hp,
                Some(expected_hp),
                "C02 parent={parent} offset={offset} crowd={crowd}"
            );
            println!(
                "crowd={crowd} parent={parent} cursor={} C02={bytes:?} S1C={hp:?}",
                hit.entity_id
            );
        }
    }
}

#[test]
fn dragon_cursor_cache_tracks_turns_despawn_and_empty_space() {
    let (mut session, _, _, _alive) = make_test_session();
    let world = ClientWorld::new();
    session.gamemode = 0;
    session
        .entities
        .spawn_mob(200, 63, 0, 80 * 32, 0, 0, 0, 0, 0, 0, 0);
    for i in 0..35 {
        session
            .entities
            .spawn_mob(1000 + i, 92, 6400, 2560, 6400, 0, 0, 0, 0, 0, 0);
    }
    let eye = [0.0, 85.0, -5.5];
    let pick = |s: &GameSession, eye| {
        s.raycast_target_ex(&world, eye, 0.0, 90.0)
            .1
            .map(|h| h.entity_id)
    };
    assert_eq!(pick(&session, eye), Some(201));
    assert_eq!(pick(&session, [6.0, 85.0, 6.0]), None);
    session.entities.apply_look(200, 64, 0, false);
    session.entities.tick_all();
    assert_eq!(pick(&session, eye), None);
    session.entities.tick_all();
    session.entities.tick_all();
    let new_eye = [5.5, 85.0, 0.0];
    assert_eq!(pick(&session, new_eye), Some(201));
    session.entities.destroy_entities(&[200]);
    assert_eq!(pick(&session, new_eye), None);
}
