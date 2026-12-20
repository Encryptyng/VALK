use super::*;

#[test]
fn status_ping_returns_valid_189_json_and_pong() {
    let cfg = IntegratedServerConfig {
        world_name: "Valkyria Test World".to_string(),
        view_distance: 2,
        superflat: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    assert!(handle.port() > 0);

    let status = ping_server("127.0.0.1", handle.port(), Duration::from_secs(3)).unwrap();
    assert!(status.json.contains(r#""name":"1.8.9""#));
    assert!(status.json.contains(r#""protocol":47"#));
    assert!(status.json.contains("Valkyria Test World"));

    handle.shutdown();
    assert!(!handle.is_running());
}

#[test]
fn end_to_end_play_session_blocks_commands_and_tab_complete() {
    let cfg = IntegratedServerConfig {
        world_name: "Survival Valley".to_string(),
        seed: 123456789,
        gamemode: 0,
        difficulty: 2,
        view_distance: 2,
        superflat: false,
        allow_cheats: true,
        paused: false,
    };
    let handle = IntegratedServer::start(cfg).unwrap();

    // Connect a REAL ProtocolClient::connect_offline with zero modifications!
    let (client, info) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
    assert_eq!(info.username, "Steve");
    assert_eq!(info.uuid, offline_uuid("Steve"));

    // 1. Verify initial join packet sequence: JoinGame + SpawnPosition + Abilities +
    //    TimeUpdate + UpdateHealth + WindowItems + ChunkData + PlayerPosLook.
    let initial = drain_until(&client, Duration::from_secs(5), |pkts| {
        pkts.iter().any(|p| matches!(p, ServerPacket::PlayerPosLook { .. }))
    });

    assert!(initial.iter().any(|p| matches!(
        p,
        ServerPacket::JoinGame {
            gamemode: 0,
            dimension: 0,
            difficulty: 2,
            level_type,
            ..
        } if level_type == "default"
    )));
    assert!(initial.iter().any(|p| matches!(p, ServerPacket::SpawnPosition(_))));
    assert!(initial.iter().any(|p| matches!(p, ServerPacket::PlayerAbilities { .. })));
    assert!(initial.iter().any(|p| matches!(p, ServerPacket::TimeUpdate { .. })));
    assert!(initial.iter().any(|p| matches!(
        p,
        ServerPacket::UpdateHealth { health, food: 20, .. } if (*health - 20.0).abs() < 0.01
    )));
    assert!(initial.iter().any(|p| matches!(
        p,
        ServerPacket::WindowItems { window_id: 0, items } if items.len() == PLAYER_INVENTORY_SLOTS
    )));

    let mut saw_bulk_chunk_pkt = false;
    let mut chunk_packets: Vec<(i32, i32, u16, usize)> = Vec::new();
    for p in &initial {
        match p {
            ServerPacket::ChunkData {
                chunk_x,
                chunk_z,
                ground_up: true,
                bitmask,
                data,
            } => chunk_packets.push((*chunk_x, *chunk_z, *bitmask, data.len())),
            ServerPacket::MapChunkBulk { has_sky, chunks } => {
                assert!(*has_sky, "Overworld S26 MapChunkBulk must have has_sky=true");
                assert!(
                    chunks.len() >= 2 && chunks.len() <= 10,
                    "vanilla S26 batch size must be 2..=10, got {}",
                    chunks.len()
                );
                saw_bulk_chunk_pkt = true;
                for c in chunks {
                    chunk_packets.push((c.chunk_x, c.chunk_z, c.bitmask, c.data.len()));
                }
            }
            _ => {}
        }
    }
    assert!(
        saw_bulk_chunk_pkt,
        "expected batched S26MapChunkBulk packets on join"
    );
    assert!(
        !chunk_packets.is_empty(),
        "expected chunk column packets on join"
    );
    // Verify exact S21/S26 wire byte length for every received chunk!
    for &(_cx, _cz, bitmask, len) in &chunk_packets {
        assert_ne!(bitmask, 0);
        assert_eq!(
            len,
            chunk_data_byte_len(bitmask.count_ones() as usize, true, true)
        );
    }

    let spawn_pos = initial
        .iter()
        .find_map(|p| match p {
            ServerPacket::SpawnPosition(pos) => Some(*pos),
            _ => None,
        })
        .unwrap();

    // 2. Give cobblestone in survival, verify AABB rejects placing inside Steve's body,
    //    then place cobblestone 2 blocks away on top of the surface using C08 PlayerBlockPlacement.
    client
        .send(ClientPacket::ChatMessage("/give 4 64".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::SetSlot {
                window_id: 0,
                slot: 36,
                item: Some(stack)
            } if stack.item_id == 4 && stack.count == 64
        ))
        .is_some(),
        "expected /give 4 64 to populate hotbar slot 36"
    );

    let self_ground = BlockPos::new(spawn_pos.x, spawn_pos.y - 1, spawn_pos.z);
    client
        .send(ClientPacket::PlayerBlockPlacement {
            pos: self_ground,
            face: 1, // Up -> targets spawn_pos where Steve stands!
            held_item_id: 4,
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id: 0 } if *pos == spawn_pos
        ))
        .is_some(),
        "expected AABB collision protection to reject placing solid block inside Steve"
    );

    let ground_pos = BlockPos::new(spawn_pos.x + 2, spawn_pos.y - 1, spawn_pos.z);
    let placed_pos = BlockPos::new(spawn_pos.x + 2, spawn_pos.y, spawn_pos.z);
    // Ensure `placed_pos` is air (Overworld seed terrain may overhang leaves/foliage nearby).
    client
        .send(ClientPacket::ChatMessage(format!(
            "/setblock {} {} {} 0",
            placed_pos.x, placed_pos.y, placed_pos.z
        )))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id: 0 } if *pos == placed_pos
        ))
        .is_some()
    );
    client
        .send(ClientPacket::PlayerBlockPlacement {
            pos: ground_pos,
            face: 1, // Up
            held_item_id: 4, // Cobblestone
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();

    let placed_pkt = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(
            p,
            ServerPacket::BlockChange { pos, state_id }
                if *pos == placed_pos && *state_id == block_states::COBBLESTONE
        )
    });
    assert!(
        placed_pkt.is_some(),
        "expected S23BlockChange for placed cobblestone"
    );

    // 3. Break that block using C07 PlayerDigging (status 2 = finish digging in survival)
    //    -> expect S23BlockChange(AIR) (S28(2001) is broadcast only to OTHER players).
    client
        .send(ClientPacket::PlayerDigging {
            status: 2,
            pos: placed_pos,
            face: 1,
        })
        .unwrap();

    assert!(
        recv_matching(&client, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id: 0 } if *pos == placed_pos
        ))
        .is_some(),
        "expected S23BlockChange(AIR) for broken cobblestone"
    );

    // 4. Run `/time set 18000` -> expect S03TimeUpdate with time_of_day >= 18000.
    client
        .send(ClientPacket::ChatMessage("/time set 18000".to_string()))
        .unwrap();
    let time_pkt = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::TimeUpdate { time_of_day, .. } if *time_of_day >= 18000)
    });
    assert!(time_pkt.is_some(), "expected S03TimeUpdate for /time set 18000");
    assert!(handle.world_time() >= 18000);

    // 5. Run `/gamemode 1` -> expect S2BChangeGameState(3, 1.0) & Creative S39PlayerAbilities.
    client
        .send(ClientPacket::ChatMessage("/gamemode 1".to_string()))
        .unwrap();
    let gm_pkts = drain_until(&client, Duration::from_secs(3), |pkts| {
        let saw_state = pkts.iter().any(|p| {
            matches!(
                p,
                ServerPacket::ChangeGameState { reason: 3, value } if (*value - 1.0).abs() < 0.01
            )
        });
        let saw_abilities = pkts.iter().any(|p| {
            matches!(p, ServerPacket::PlayerAbilities { flags, .. } if (*flags & 0x08) != 0)
        });
        saw_state && saw_abilities
    });
    assert!(gm_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::ChangeGameState { reason: 3, value } if (*value - 1.0).abs() < 0.01
    )));
    assert!(gm_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::PlayerAbilities { flags, .. } if (*flags & 0x08) != 0
    )));

    // 6. Test Creative instant-break (status 0) and C10 CreativeInventoryAction + /give.
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(45, 64, 0)), // Brick
        })
        .unwrap();
    let set_slot = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(
            p,
            ServerPacket::SetSlot {
                window_id: 0,
                slot: 36,
                item: Some(stack)
            } if stack.item_id == 45 && stack.count == 64
        )
    });
    assert!(set_slot.is_some());

    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: ground_pos,
            face: 1,
            held_item: Some(ItemStack::new(45, 64, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id }
                if *pos == placed_pos && *state_id == block_states::BRICK
        ))
        .is_some()
    );
    client
        .send(ClientPacket::PlayerDigging {
            status: 0,
            pos: placed_pos,
            face: 1,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id: 0 } if *pos == placed_pos
        ))
        .is_some()
    );

    // 7. Test C14 TabComplete -> S3A TabComplete.
    client
        .send(ClientPacket::TabComplete {
            text: "/g".to_string(),
            looked_at_block: None,
        })
        .unwrap();
    let tab_pkt = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::TabComplete(_))
    });
    assert_eq!(
        tab_pkt,
        Some(ServerPacket::TabComplete(vec![
            "/gamemode".to_string(),
            "/gamerule".to_string(),
            "/give".to_string(),
        ]))
    );

    // 8. Test C16 ClientStatus(1) -> S37 Statistics.
    client.send(ClientPacket::ClientStatus(1)).unwrap();
    let stats_pkt = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::Statistics(entries) if !entries.is_empty())
    });
    assert!(stats_pkt.is_some());

    // 9. Test moving into a new chunk streams fresh chunks!
    client
        .send(ClientPacket::PlayerPosition {
            x: 64.5,
            y: 80.0,
            z: 0.5,
            on_ground: false,
        })
        .unwrap();
    let new_chunk = recv_matching(&client, Duration::from_secs(8), |p| match p {
        ServerPacket::ChunkData {
            chunk_x: 4,
            chunk_z: 0,
            ground_up: true,
            bitmask,
            ..
        } => *bitmask != 0,
        ServerPacket::MapChunkBulk { chunks, .. } => chunks
            .iter()
            .any(|c| c.chunk_x == 4 && c.chunk_z == 0 && c.bitmask != 0),
        _ => false,
    });
    assert!(new_chunk.is_some(), "expected new chunk (4, 0) after moving");

    // 10. Clean shutdown sends S40Disconnect and joins server thread.
    handle.shutdown();
    let disc = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::Disconnect(_))
    });
    assert!(disc.is_some(), "expected S40Disconnect on server shutdown");
    assert!(!handle.is_running());
}

#[test]
fn singleplayer_pause_halts_ticks_and_world_time() {
    let cfg = IntegratedServerConfig {
        world_name: "Pause Test".to_string(),
        view_distance: 1,
        superflat: true,
        paused: false,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();

    // Wait for at least 3 unpaused ticks.
    let start = Instant::now();
    while handle.tick_count() < 3 && start.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(handle.tick_count() >= 3);

    // Pause the integrated server (exact vanilla Esc pause).
    handle.set_paused(true);
    assert!(handle.is_paused());
    thread::sleep(Duration::from_millis(80));
    let frozen_ticks = handle.tick_count();
    let frozen_time = handle.world_time();
    thread::sleep(Duration::from_millis(180));
    assert_eq!(handle.tick_count(), frozen_ticks);
    assert_eq!(handle.world_time(), frozen_time);

    // Unpause and verify ticks resume.
    handle.set_paused(false);
    let resume_start = Instant::now();
    while handle.tick_count() <= frozen_ticks && resume_start.elapsed() < Duration::from_secs(2)
    {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(handle.tick_count() > frozen_ticks);
    assert!(handle.world_time() > frozen_time);

    handle.shutdown();
}

#[test]
fn pluggable_chunk_provider_and_lan_publish_work() {
    let custom_provider = Arc::new(FnChunkProvider(|cx, cz| {
        let mut col = ChunkColumnData::new(cx, cz);
        for z in 0..16 {
            for x in 0..16 {
                col.set_block(x, 0, z, block_states::BEDROCK);
                col.set_block(x, 1, z, block_states::GLOWSTONE);
            }
        }
        col.recompute_lighting();
        col
    }));

    let cfg = IntegratedServerConfig {
        world_name: "Custom World".to_string(),
        view_distance: 1,
        ..Default::default()
    };
    let handle = IntegratedServer::start_with_provider(cfg, custom_provider).unwrap();
    let lan_port = handle.share_to_lan(None, 1, true).unwrap();
    assert_eq!(handle.lan_port(), Some(lan_port));
    assert_ne!(lan_port, handle.port());

    // Connect over the published LAN port!
    let (client, info) =
        ProtocolClient::connect_offline("127.0.0.1", lan_port, "Alex").unwrap();
    assert_eq!(info.username, "Alex");

    let chunk_pkt = recv_matching(&client, Duration::from_secs(3), |p| match p {
        ServerPacket::ChunkData {
            chunk_x: 0,
            chunk_z: 0,
            bitmask: 0x0001,
            ..
        } => true,
        ServerPacket::MapChunkBulk { chunks, .. } => chunks
            .iter()
            .any(|c| c.chunk_x == 0 && c.chunk_z == 0 && c.bitmask == 0x0001),
        _ => false,
    });
    let data = match chunk_pkt {
        Some(ServerPacket::ChunkData { data, .. }) => data,
        Some(ServerPacket::MapChunkBulk { chunks, .. }) => chunks
            .into_iter()
            .find(|c| c.chunk_x == 0 && c.chunk_z == 0)
            .map(|c| c.data)
            .expect("chunk (0, 0) in bulk packet"),
        _ => panic!("expected custom provider chunk (0, 0)"),
    };
    // Verify y=0 is BEDROCK and y=1 is GLOWSTONE in the S21 wire payload!
    let state_y0 = u16::from_le_bytes([data[0], data[1]]);
    let idx_y1 = ChunkSectionData::index(0, 1, 0) * 2;
    let state_y1 = u16::from_le_bytes([data[idx_y1], data[idx_y1 + 1]]);
    assert_eq!(state_y0, block_states::BEDROCK);
    assert_eq!(state_y1, block_states::GLOWSTONE);

    // Verify /seed, /weather, /tp, /give, /help commands all work over LAN too.
    client
        .send(ClientPacket::ChatMessage("/weather thunder".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::ChangeGameState { reason: 8, value } if (*value - 1.0).abs() < 0.01
        ))
        .is_some()
    );

    client
        .send(ClientPacket::ChatMessage("/give 276 1".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::SetSlot {
                window_id: 0,
                item: Some(stack),
                ..
            } if stack.item_id == 276 && stack.count == 1
        ))
        .is_some()
    );

    client
        .send(ClientPacket::ChatMessage("/tp 10 20 30".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::PlayerPosLook { x, y, z, .. }
                if (*x - 10.5).abs() < 0.01 && (*y - 20.0).abs() < 0.01 && (*z - 30.5).abs() < 0.01
        ))
        .is_some()
    );

    drop(client);
    handle.shutdown();
}

#[test]
fn respawn_cheats_guard_and_multiplayer_lan_broadcast() {
    let cfg = IntegratedServerConfig {
        world_name: "LAN Co-op".to_string(),
        seed: -987654321,
        gamemode: 0,
        difficulty: 1,
        view_distance: 1,
        superflat: true,
        allow_cheats: false,
        paused: false,
    };
    let handle = IntegratedServer::start(cfg).unwrap();

    let (c1, _) = ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
    let (c2, _) = ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Alex").unwrap();

    // Wait for both clients to finish initial join.
    assert!(recv_matching(&c1, Duration::from_secs(3), |p| matches!(p, ServerPacket::PlayerPosLook { .. })).is_some());
    assert!(recv_matching(&c2, Duration::from_secs(3), |p| matches!(p, ServerPacket::PlayerPosLook { .. })).is_some());

    // /seed and /help work even when allow_cheats == false.
    c1.send(ClientPacket::ChatMessage("/seed".to_string())).unwrap();
    assert!(recv_matching(&c1, Duration::from_secs(3), |p| matches!(
        p,
        ServerPacket::Chat { json, .. } if json.contains("-987654321")
    )).is_some());

    c1.send(ClientPacket::ChatMessage("/help".to_string())).unwrap();
    assert!(recv_matching(&c1, Duration::from_secs(3), |p| matches!(
        p,
        ServerPacket::Chat { json, .. } if json.contains("/gamemode")
    )).is_some());

    // /gamemode 1 is rejected when allow_cheats == false.
    c1.send(ClientPacket::ChatMessage("/gamemode 1".to_string())).unwrap();
    assert!(recv_matching(&c1, Duration::from_secs(3), |p| matches!(
        p,
        ServerPacket::Chat { json, .. } if json.contains("do not have permission")
    )).is_some());

    // Plain chat + animation + block change from Steve are broadcast to Alex
    // using exact vanilla 1.8.9 `chat.type.text` translation JSON!
    c1.send(ClientPacket::ChatMessage("hello alex!".to_string())).unwrap();
    assert!(recv_matching(&c2, Duration::from_secs(3), |p| matches!(
        p,
        ServerPacket::Chat { json, position: 0 }
            if json.contains(r#""translate":"chat.type.text""#)
                && json.contains(r#""text":"Steve""#)
                && json.contains(r#""insertion":"Steve""#)
                && json.contains(r#""action":"suggest_command""#)
                && json.contains(r#""value":"/msg Steve ""#)
                && json.contains(r#""action":"show_entity""#)
                && json.contains(r#""hello alex!""#)
    )).is_some());

    c1.send(ClientPacket::Animation).unwrap();
    assert!(recv_matching(&c2, Duration::from_secs(3), |p| matches!(
        p,
        ServerPacket::EntityAnimation { animation: 0, .. }
    )).is_some());

    // Block break from Steve broadcasts S23(AIR) and vanilla-packed S28(2001) to Alex.
    let dig_pos = BlockPos::new(2, 3, 2); // Grass (id=2, meta=0) on superflat
    c1.send(ClientPacket::PlayerDigging {
        status: 2,
        pos: dig_pos,
        face: 1,
    }).unwrap();
    let c2_break_pkts = drain_until(&c2, Duration::from_secs(3), |pkts| {
        let saw_air = pkts.iter().any(|p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id: 0 } if *pos == dig_pos
        ));
        let saw_fx = pkts.iter().any(|p| matches!(
            p,
            ServerPacket::Effect {
                effect_id: EFFECT_BLOCK_BREAK,
                pos,
                data: 2, // (meta=0 << 12) | block_id=2
                ..
            } if *pos == dig_pos
        ));
        saw_air && saw_fx
    });
    assert!(c2_break_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id: 0 } if *pos == dig_pos
    )));
    assert!(c2_break_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::Effect {
            effect_id: EFFECT_BLOCK_BREAK,
            pos,
            data: 2,
            ..
        } if *pos == dig_pos
    )));

    // Bogus C16 ClientStatus(0) while ALIVE in Overworld must be ignored (K-P0-4).
    c1.send(ClientPacket::ClientStatus(0)).unwrap();
    assert!(
        recv_matching(&c1, Duration::from_millis(150), |p| matches!(
            p,
            ServerPacket::Respawn { .. }
        ))
        .is_none(),
        "Alive player in Overworld must NOT trigger Respawn on bogus C16(0)"
    );

    // Fatal fall kills c1 -> THEN C16 ClientStatus(0) sends S07Respawn + fresh chunks + S08PlayerPosLook.
    // Vanilla 1.8.9 `Entity.updateFallState` only accumulates `-dy` on airborne (`on_ground=false`) ticks!
    c1.send(ClientPacket::PlayerPosition {
        x: 0.5,
        y: 40.0,
        z: 0.5,
        on_ground: false,
    })
    .unwrap();
    c1.send(ClientPacket::PlayerPosition {
        x: 0.5,
        y: 4.0,
        z: 0.5,
        on_ground: false,
    })
    .unwrap();
    c1.send(ClientPacket::PlayerPosition {
        x: 0.5,
        y: 4.0,
        z: 0.5,
        on_ground: true,
    })
    .unwrap();
    assert!(
        recv_matching(&c1, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::UpdateHealth { health, .. } if *health <= 0.0
        ))
        .is_some(),
        "Fatal fall must reduce c1 health to 0"
    );
    c1.send(ClientPacket::ClientStatus(0)).unwrap();
    assert!(recv_matching(&c1, Duration::from_secs(3), |p| matches!(
        p,
        ServerPacket::Respawn { dimension: 0, difficulty: 1, gamemode: 0, .. }
    )).is_some());

    drop(c1);
    drop(c2);
    handle.shutdown();
}

#[test]
fn pass32_integrated_server_set_difficulty_without_cheats_broadcasts_s41() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            allow_cheats: false,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let mut next_eid = 100;
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(0),
        online_players: AtomicUsize::new(0),
        max_players: AtomicUsize::new(8),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Pass32".to_string()),
        player_names_snapshot: Mutex::new(Vec::new()),
        compression_threshold: DEFAULT_COMPRESSION_THRESHOLD,
        access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
    });
    let (ev_tx, _ev_rx) = mpsc::channel();
    let lan_ctx = LanPublishCtx {
        shared: Arc::clone(&shared),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };
    let (tx, rx) = mpsc::channel();
    let uuid_str = offline_uuid("Pass32Player");
    handle_server_event(
        ServerEvent::PlayerJoined {
            conn_id: 1,
            username: "Pass32Player".to_string(),
            uuid_bytes: parse_uuid_bytes(&uuid_str),
            uuid_str,
            tx,
        },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    while rx.try_recv().is_ok() {}

    // GuiOptions difficulty change works even when allow_cheats == false!
    handle_server_event(
        ServerEvent::SetDifficulty(0),
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    assert_eq!(world.config.difficulty, 0);
    let mut saw_s41_peaceful = false;
    while let Ok(WriterCmd::Send(pkt)) = rx.try_recv() {
        if pkt.id == 0x41 && pkt.payload == [0u8] {
            saw_s41_peaceful = true;
        }
    }
    assert!(
        saw_s41_peaceful,
        "ServerEvent::SetDifficulty must broadcast S41PacketServerDifficulty even when allow_cheats=false"
    );
}

#[test]
fn pass44_dedicated_player_list_access_control_and_admin_commands() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 1,
            allow_cheats: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 10, "Admin", 0, 0.5, 4.0, 0.5);
    players.insert(1, p1);
    let mut next_eid = 100;
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(0),
        online_players: AtomicUsize::new(1),
        max_players: AtomicUsize::new(20),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Pass44".to_string()),
        player_names_snapshot: Mutex::new(Vec::new()),
        compression_threshold: -1,
        access_control: Arc::clone(&world.access_control),
    });
    let (ev_tx, _ev_rx) = mpsc::channel::<ServerEvent>();
    let lan_ctx = LanPublishCtx {
        shared: Arc::clone(&shared),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };

    // 1. `/op`, `/whitelist on`, `/whitelist add`, `/ban`, `/pardon`, & `DedicatedPlayerList` checks
    handle_chat_message(1, "/op Admin", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/whitelist on", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/whitelist add Guest", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/ban Griefer TNT spam", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    {
        let ac = world.access_control.lock().unwrap();
        // Op bypasses whitelist AND bypasses full server player limit (`DedicatedPlayerList.java:136, 145`)
        assert!(ac.check_login_allowed("Admin", false, 20, 20).is_ok());
        // Whitelisted non-op allowed when space available, rejected when server full
        assert!(ac.check_login_allowed("Guest", false, 5, 20).is_ok());
        assert_eq!(
            ac.check_login_allowed("Guest", false, 20, 20),
            Err("The server is full!".to_string())
        );
        // Non-whitelisted non-op rejected
        assert_eq!(
            ac.check_login_allowed("Stranger", false, 1, 20),
            Err("You are not white-listed on this server!".to_string())
        );
        // Banned player rejected with reason
        let ban_err = ac.check_login_allowed("Griefer", false, 1, 20).unwrap_err();
        assert!(ban_err.contains("banned") && ban_err.contains("TNT spam"));
    }
    handle_chat_message(1, "/pardon Griefer", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/whitelist off", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(
        world
            .access_control
            .lock()
            .unwrap()
            .check_login_allowed("Griefer", false, 1, 20)
            .is_ok()
    );

    // 2. `/list uuids` includes `(uuid)` per online player (`CommandListPlayers.java:29`)
    while rx1.try_recv().is_ok() {}
    handle_chat_message(1, "/list uuids", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let mut saw_uuid_list = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::Chat { json, .. }) = ServerPacket::decode(wp.id, &wp.payload)
            && json.contains("Admin (")
        {
            saw_uuid_list = true;
        }
    }
    assert!(saw_uuid_list, "/list uuids must output 'Name (uuid)'");
}
