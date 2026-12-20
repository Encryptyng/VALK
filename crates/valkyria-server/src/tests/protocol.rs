use super::*;

#[test]
fn wire_parity_chat_type_text_bulk_chunks_and_incremental_set_slot() {
    let cfg = IntegratedServerConfig {
        world_name: "WireParity".to_string(),
        seed: 189,
        gamemode: 1,
        difficulty: 0,
        view_distance: 3,
        superflat: true,
        allow_cheats: true,
        paused: false,
    };
    let mut harness = DirectServerHarness::new(cfg);
    let pid = harness.add_player("ParityUser");
    let join_pkts = harness.drain_s2c_decoded(pid);

    // 1. Batched initial chunk streaming uses 0x26 MapChunkBulk (<= 10 columns/packet)
    let bulk_pkts: Vec<usize> = join_pkts
        .iter()
        .filter_map(|p| match p {
            ServerPacket::MapChunkBulk { has_sky, chunks } => {
                assert!(*has_sky);
                assert!((2..=10).contains(&chunks.len()));
                Some(chunks.len())
            }
            _ => None,
        })
        .collect();
    assert!(
        !bulk_pkts.is_empty(),
        "initial join must stream chunks via 0x26 MapChunkBulk"
    );

    // 2. Player chat emits exact vanilla 1.8.9 `chat.type.text` translation JSON
    harness.send_chat(pid, "wire parity test").unwrap();
    let chat_pkts = harness.drain_s2c_decoded(pid);
    let expected_uuid = offline_uuid("ParityUser");
    let expected_json = format!(
        r#"{{"translate":"chat.type.text","with":[{{"insertion":"ParityUser","clickEvent":{{"action":"suggest_command","value":"/msg ParityUser "}},"hoverEvent":{{"action":"show_entity","value":"{{id:\"{expected_uuid}\",name:\"ParityUser\"}}"}},"text":"ParityUser"}},"wire parity test"]}}"#,
    );
    assert!(
        chat_pkts.iter().any(|p| matches!(
            p,
            ServerPacket::Chat { json, position: 0 } if json == &expected_json
        )),
        "expected exact vanilla chat.type.text payload, got: {:?}",
        chat_pkts
    );

    // 3. Successful C0E ClickWindow emits S32 + incremental S2F deltas ONLY (NO S30 flood!)
    harness
        .inject_client_packet(
            pid,
            &ClientPacket::CreativeInventoryAction {
                slot: 36,
                item: Some(ItemStack::new(17, 4, 0)), // 4 Oak Logs
            },
        )
        .unwrap();
    let _ = harness.drain_s2c_decoded(pid);

    // Mode 0 right-click split slot 36 (4 -> 2 remaining, 2 in cursor)
    harness
        .inject_client_packet(
            pid,
            &ClientPacket::ClickWindow {
                window_id: 0,
                slot: 36,
                button: 1,
                action_number: 1,
                mode: 0,
                clicked_item: Some(ItemStack::new(17, 4, 0)),
            },
        )
        .unwrap();
    let split_pkts = harness.drain_s2c_decoded(pid);
    assert!(
        !split_pkts
            .iter()
            .any(|p| matches!(p, ServerPacket::WindowItems { .. })),
        "successful C0E ClickWindow must NOT flood S30 WindowItems: {:?}",
        split_pkts
    );
    assert!(split_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::ConfirmTransaction {
            window_id: 0,
            action_number: 1,
            accepted: true
        }
    )));
    assert!(split_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::SetSlot { window_id: 0, slot: 36, item: Some(s) }
            if s.item_id == 17 && s.count == 2
    )));
    assert!(split_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::SetSlot { window_id: -1, slot: -1, item: Some(s) }
            if s.item_id == 17 && s.count == 2
    )));
    // Only slot 36 + cursor changed -> exactly 2 S2F packets!
    let s2f_count = split_pkts
        .iter()
        .filter(|p| matches!(p, ServerPacket::SetSlot { .. }))
        .count();
    assert_eq!(s2f_count, 2, "expected exactly 2 incremental S2F packets");

    // Place 1 Oak Log into 2x2 craft slot 1 -> incremental S2F updates slot 0 (4 Oak Planks),
    // slot 1 (1 Oak Log), and cursor (1 Oak Log), with zero S30!
    harness
        .inject_client_packet(
            pid,
            &ClientPacket::ClickWindow {
                window_id: 0,
                slot: 1,
                button: 1,
                action_number: 2,
                mode: 0,
                clicked_item: None,
            },
        )
        .unwrap();
    let craft_pkts = harness.drain_s2c_decoded(pid);
    assert!(
        !craft_pkts
            .iter()
            .any(|p| matches!(p, ServerPacket::WindowItems { .. })),
        "crafting C0E click must NOT flood S30 WindowItems"
    );
    assert!(craft_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::SetSlot { window_id: 0, slot: 0, item: Some(s) }
            if s.item_id == 5 && s.count == 4
    )));
    assert!(craft_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::SetSlot { window_id: 0, slot: 1, item: Some(s) }
            if s.item_id == 17 && s.count == 1
    )));
    assert!(craft_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::SetSlot { window_id: -1, slot: -1, item: Some(s) }
            if s.item_id == 17 && s.count == 1
    )));

    // Rejected click on non-existent window 99 -> S32(accepted=false) + S30 resync!
    harness
        .inject_client_packet(
            pid,
            &ClientPacket::ClickWindow {
                window_id: 99,
                slot: 0,
                button: 0,
                action_number: 3,
                mode: 0,
                clicked_item: None,
            },
        )
        .unwrap();
    let rej_pkts = harness.drain_s2c_decoded(pid);
    assert!(rej_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::ConfirmTransaction {
            window_id: 99,
            action_number: 3,
            accepted: false
        }
    )));
    assert!(rej_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::WindowItems { window_id: 0, .. }
    )));
}

#[test]
fn vanilla_189_entity_tracker_entry_delta_velocity_and_zero_drift() {
    // 1. Roundtrip Protocol 47 S15 (0x15), S16 (0x16), S17 (0x17) encoders
    let p15 = pkt_entity_rel_move(42, 8, -4, 12, true);
    assert_eq!(p15.id, 0x15);
    assert_eq!(
        ServerPacket::decode(p15.id, &p15.payload).unwrap(),
        ServerPacket::EntityRelMove {
            entity_id: 42,
            dx: 8,
            dy: -4,
            dz: 12,
            on_ground: true,
        }
    );

    let p16 = pkt_entity_look(42, 90.0, -45.0, false);
    assert_eq!(p16.id, 0x16);
    assert_eq!(
        ServerPacket::decode(p16.id, &p16.payload).unwrap(),
        ServerPacket::EntityLook {
            entity_id: 42,
            yaw: encode_angle_byte(90.0),
            pitch: encode_angle_byte(-45.0),
            on_ground: false,
        }
    );

    let p17 = pkt_entity_look_move(42, -5, 2, 7, -90.0, 30.0, true);
    assert_eq!(p17.id, 0x17);
    assert_eq!(
        ServerPacket::decode(p17.id, &p17.payload).unwrap(),
        ServerPacket::EntityLookMove {
            entity_id: 42,
            dx: -5,
            dy: 2,
            dz: 7,
            yaw: encode_angle_byte(-90.0),
            pitch: encode_angle_byte(30.0),
            on_ground: true,
        }
    );

    // 2. Verify EntityTrackerEntry updateFrequency=3, zero-drift delta accumulation, S12/S15/S16/S17/S18/S19
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 10, "TrackerWatcher", 0, 10.5, 4.0, 10.5);
    players.insert(1, p1);
    let mut next_eid = 2000;

    let pig_eid = spawn_server_mob_in_dim(90, 0, 10.0, 4.0, 10.0, &mut world, &players, &mut next_eid).unwrap();
    let bat_eid = spawn_server_mob_in_dim(65, 0, 10.0, 8.0, 10.0, &mut world, &players, &mut next_eid).unwrap();
    let wither_eid = spawn_server_mob_in_dim(64, 0, 10.0, 12.0, 10.0, &mut world, &players, &mut next_eid).unwrap();
    while rx1.try_recv().is_ok() {}

    let drain_ids = |rx: &mpsc::Receiver<WriterCmd>| -> Vec<i32> {
        let mut ids = Vec::new();
        while let Ok(WriterCmd::Send(wp)) = rx.try_recv() {
            ids.push(wp.id);
        }
        ids
    };

    // Pig: move 2/32 twice (below 4/32 on first sync -> NO move packet, NO enc_x update -> zero drift!)
    {
        let pig = world.mobs.iter_mut().find(|m| m.entity_id == pig_eid).unwrap();
        pig.on_ground = true;
        pig.net_tracker.last_on_ground = true;
        pig.yaw = 0.0;
        pig.pitch = 0.0;
        pig.head_yaw = 0.0;
        pig.net_tracker.enc_yaw = 0;
        pig.net_tracker.enc_pitch = 0;
        pig.net_tracker.enc_head_yaw = 0;

        // Tick 1 & 2 (not multiple of 3): must emit NOTHING
        pig.age_ticks = 1;
        pig.x += 2.0 / 32.0;
        sync_mob_entity_tracker(pig, &players, false);
        assert!(drain_ids(&rx1).is_empty(), "Must not sync on non-multiple of 3");

        // Tick 3: delta is only 2/32 (< 4) -> must NOT emit S15 and must NOT advance enc_x!
        pig.age_ticks = 3;
        let orig_enc_x = pig.net_tracker.enc_x;
        sync_mob_entity_tracker(pig, &players, false);
        assert!(drain_ids(&rx1).is_empty(), "Delta < 4/32 must not emit S15");
        assert_eq!(pig.net_tracker.enc_x, orig_enc_x, "enc_x must NOT update when no pos packet sent (zero drift)");

        // Tick 6: another +2/32 -> cumulative delta is 4/32 -> emits S15 (0x15) with exact dx=4!
        pig.age_ticks = 6;
        pig.x += 2.0 / 32.0;
        sync_mob_entity_tracker(pig, &players, false);
        let pkts = drain_ids(&rx1);
        assert_eq!(pkts, vec![0x15], "Cumulative 4/32 delta must emit S15 RelMove");
        assert_eq!(pig.net_tracker.enc_x, orig_enc_x + 4);

        // Tick 9: rotation only (>= 4 byte-angle) -> emits S16 (0x16)
        pig.age_ticks = 9;
        pig.yaw = 45.0;
        sync_mob_entity_tracker(pig, &players, false);
        assert_eq!(drain_ids(&rx1), vec![0x16], "Rotation-only change must emit S16 Look");

        // Tick 12: move + rotate + velocity + head_yaw -> emits S12 + S17 + S19
        pig.age_ticks = 12;
        pig.x += 0.25;
        pig.yaw = 90.0;
        pig.head_yaw = 90.0;
        pig.vx = 0.15;
        sync_mob_entity_tracker(pig, &players, false);
        assert_eq!(
            drain_ids(&rx1),
            vec![0x12, 0x17, 0x19],
            "Move + rotate + velocity + head change must emit S12, S17, S19"
        );

        // Tick 15: on_ground change -> emits S18 Teleport (0x18)
        pig.age_ticks = 15;
        pig.on_ground = false;
        sync_mob_entity_tracker(pig, &players, false);
        assert_eq!(drain_ids(&rx1), vec![0x18], "on_ground transition must emit S18 Teleport");
    }

    // Bat (65) and Wither (64): must NEVER emit S12 EntityVelocity (`EntityTracker.java:95-98`)
    for eid in [bat_eid, wither_eid] {
        let m = world.mobs.iter_mut().find(|m| m.entity_id == eid).unwrap();
        m.age_ticks = 3;
        m.vx = 0.5;
        m.vy = 0.3;
        m.vz = -0.4;
        sync_mob_entity_tracker(m, &players, false);
        let ids = drain_ids(&rx1);
        assert!(
            !ids.contains(&0x12),
            "Bat/Wither (mob_type={}) must NOT send S12 EntityVelocity, got {:?}",
            m.mob_type,
            ids
        );
    }
}

#[test]
fn wave10_part_b2_multiplayer_protocol_limits_sync_and_commands() {
    // 1. Live TCP tests: max_players enforcement, duplicate login eviction, and handshake protocol mismatch!
    {
        let cfg = IntegratedServerConfig {
            world_name: "Wave10MP".to_string(),
            superflat: true,
            view_distance: 2,
            allow_cheats: true,
            ..Default::default()
        };
        let handle = IntegratedServer::start(cfg).unwrap();
        handle.set_max_players(1);

        // Connect Alice -> succeeds
        let (alice1, _) = ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Alice").unwrap();
        let _ = drain_until(&alice1, Duration::from_secs(3), |pkts| {
            pkts.iter().any(|p| matches!(p, ServerPacket::PlayerPosLook { .. }))
        });

        // Connect Bob while full -> rejected with "The server is full!"
        let bob_err = ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Bob");
        assert!(bob_err.is_err(), "Bob must be rejected when server is full (max_players=1)");

        // Connect duplicate Alice while full -> allowed through & evicts alice1!
        let (alice2, _) = ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Alice").unwrap();
        let kicked = recv_matching(&alice1, Duration::from_secs(3), |p| {
            matches!(p, ServerPacket::Disconnect(reason) if reason.contains("another location"))
        });
        assert!(kicked.is_some(), "Prior Alice session must be kicked with duplicate login reason");
        let _ = drain_until(&alice2, Duration::from_secs(3), |pkts| {
            pkts.iter().any(|p| matches!(p, ServerPacket::PlayerPosLook { .. }))
        });

        // Mismatched protocol version (46) in C00Handshake(next_state=2) disconnects immediately without C00LoginStart!
        let mut raw = TcpStream::connect(("127.0.0.1", handle.port())).unwrap();
        raw.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut hs = Vec::new();
        write_varint(&mut hs, 46).unwrap(); // Wrong protocol!
        write_string(&mut hs, "127.0.0.1").unwrap();
        hs.extend_from_slice(&handle.port().to_be_bytes());
        write_varint(&mut hs, 2).unwrap(); // Login state
        write_packet_compressed(&mut raw, 0x00, &hs, None).unwrap();
        let (disc_id, disc_payload) = read_packet(&mut raw, None).expect("immediate Login Disconnect");
        assert_eq!(disc_id, 0x00, "Protocol mismatch must immediately send S00 Login Disconnect");
        let mut cur = Cursor::new(disc_payload.as_slice());
        let disc_json = valkyria_protocol::read_string(&mut cur).unwrap();
        assert!(disc_json.contains("1.8.9"), "Disconnect must cite 1.8.9 (got {disc_json})");

        drop(alice1);
        drop(alice2);
        handle.shutdown();
    }

    // 2. Protocol 47 string length limits in `decode_client_packet` (`C01`, `C12`, `C15`, `C17`, `C19`)
    {
        let mut c01 = Vec::new();
        write_string(&mut c01, &"a".repeat(101)).unwrap();
        assert!(decode_client_packet(0x01, &c01).is_err(), "C01 > 100 chars must fail decode");

        let mut c15 = Vec::new();
        write_string(&mut c15, "en_US_TOOLONG").unwrap(); // > 7 chars
        c15.extend_from_slice(&[4, 0, 1, 0x7F]);
        assert!(decode_client_packet(0x15, &c15).is_err(), "C15 locale > 7 chars must fail decode");

        let mut c17_chan = Vec::new();
        write_string(&mut c17_chan, &"C".repeat(21)).unwrap();
        assert!(decode_client_packet(0x17, &c17_chan).is_err(), "C17 channel > 20 chars must fail decode");

        let mut c17_big = Vec::new();
        write_string(&mut c17_big, "MC|Test").unwrap();
        c17_big.extend(std::iter::repeat_n(0u8, 32_768));
        assert!(decode_client_packet(0x17, &c17_big).is_err(), "C17 payload > 32767 bytes must fail decode");

        let mut c19 = Vec::new();
        write_string(&mut c19, &"h".repeat(41)).unwrap();
        write_varint(&mut c19, 0).unwrap();
        assert!(decode_client_packet(0x19, &c19).is_err(), "C19 hash > 40 chars must fail decode");
    }

    // 3. In-memory simulation tests: chunk-scoped Sign sync, DW 10 skin sync, reducedDebugInfo,
    //    illegal position kick, KeepAlive timeout, Hardcore death, vehicle disconnect, S38 UPDATE_LATENCY,
    //    complete Respawn/Portal/Spectate sync, MC|AdvCdm mode 1, MC|ItemName, MC|BSign, Chat, Tab-Complete, Selectors!
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            difficulty: 2,
            view_distance: 2,
            allow_cheats: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    world.gamerules.reduced_debug_info = true;
    // Put Sign A inside spawn chunk (0,0) and Sign B far away in chunk (20,20)!
    let sign_near = BlockPos::new(1, 5, 1);
    let sign_far = BlockPos::new(320, 5, 320);
    world.sign_lines.insert((0, sign_near), ["Near".into(), "".into(), "".into(), "".into()]);
    world.sign_lines.insert((0, sign_far), ["Far".into(), "".into(), "".into(), "".into()]);

    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(0),
        online_players: AtomicUsize::new(0),
        max_players: AtomicUsize::new(8),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Wave10B2".to_string()),
        player_names_snapshot: Mutex::new(Vec::new()),
        compression_threshold: DEFAULT_COMPRESSION_THRESHOLD,
        access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
    });
    let (ev_tx, _ev_rx) = mpsc::channel::<ServerEvent>();
    let lan_ctx = LanPublishCtx {
        shared: Arc::clone(&shared),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let mut next_eid = 100i32;

    // Pre-insert Player 1 with custom skin_parts = 0x55 so joining Player 2 receives DW 10!
    let (mut p1, rx1) = make_wave8_player(1, 10, "Alpha", 0, 0.5, 4.0, 0.5);
    p1.skin_parts = 0x55;
    p1.loaded_chunks.insert((0, 0));
    players.insert(1, p1);

    // Join Player 2 via PlayerJoined event
    let (tx2, rx2) = mpsc::channel::<WriterCmd>();
    let keep_running = handle_server_event(
        ServerEvent::PlayerJoined {
            conn_id: 2,
            username: "Beta".to_string(),
            uuid_str: "00000000-0000-0000-0000-000000000002".to_string(),
            uuid_bytes: [2u8; 16],
            tx: tx2,
        },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    assert!(keep_running);

    let mut saw_reduced_debug = false;
    let mut saw_near_sign = false;
    let mut saw_far_sign = false;
    let mut saw_skin_dw10 = false;
    let mut saw_s20_speed = false;
    while let Ok(WriterCmd::Send(pkt)) = rx2.try_recv() {
        if let Ok(dec) = ServerPacket::decode(pkt.id, &pkt.payload) {
            match dec {
                ServerPacket::JoinGame { reduced_debug_info, .. } => {
                    saw_reduced_debug = reduced_debug_info;
                }
                ServerPacket::UpdateSign { pos, .. } => {
                    if pos == sign_near {
                        saw_near_sign = true;
                    }
                    if pos == sign_far {
                        saw_far_sign = true;
                    }
                }
                ServerPacket::EntityMetadata { entity_id: 10, entries } => {
                    if entries.iter().any(|e| e.index == 10 && e.value == valkyria_protocol::EntityMetadataValue::Byte(0x55)) {
                        saw_skin_dw10 = true;
                    }
                }
                ServerPacket::EntityProperties { properties, .. } => {
                    if properties.iter().any(|pr| pr.key == "generic.movementSpeed") {
                        saw_s20_speed = true;
                    }
                }
                _ => {}
            }
        }
    }
    assert!(saw_reduced_debug, "S01 JoinGame must carry world.gamerules.reduced_debug_info=true");
    assert!(saw_near_sign, "Chunk-scoped sign in loaded chunk (0,0) MUST be sent on join");
    assert!(!saw_far_sign, "Unloaded chunk sign at (320,5,320) MUST NOT be sent on join");
    assert!(saw_skin_dw10, "Existing player's DW 10 skin_parts (0x55) must sync to joining player");
    assert!(saw_s20_speed, "Join must emit S20 generic.movementSpeed");

    // Streaming chunk (20, 20) later sends Sign B!
    {
        let p2 = players.get_mut(&2).unwrap();
        p2.pending_chunks.clear();
        p2.pending_chunks.push_back((20, 20));
        send_pending_chunk_batch(p2, &mut world, 0, 1, false, true);
    }
    let mut saw_streamed_far_sign = false;
    while let Ok(WriterCmd::Send(pkt)) = rx2.try_recv() {
        if let Ok(ServerPacket::UpdateSign { pos, .. }) = ServerPacket::decode(pkt.id, &pkt.payload)
            && pos == sign_far
        {
            saw_streamed_far_sign = true;
        }
    }
    assert!(saw_streamed_far_sign, "Streaming chunk (20,20) must send S33 for Sign B");

    // `/gamerule reducedDebugInfo false` broadcasts S19(23) (`reducedDebugInfo=true` broadcasts S19(22))!
    while rx1.try_recv().is_ok() {}
    handle_chat_message(1, "/gamerule reducedDebugInfo false", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let mut saw_s19_23 = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityStatus { status: 23, .. }) = ServerPacket::decode(pkt.id, &pkt.payload) {
            saw_s19_23 = true;
        }
    }
    assert!(saw_s19_23, "/gamerule reducedDebugInfo false must broadcast S19(23)");

    // S38 UPDATE_LATENCY (action=2) broadcast at tick 600!
    shared.tick_count.store(599, Ordering::Release);
    while rx1.try_recv().is_ok() {}
    step_world_tick(&mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let mut saw_latency = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if let Ok(ServerPacket::PlayerListUpdate { action: 2, entries }) = ServerPacket::decode(pkt.id, &pkt.payload)
            && !entries.is_empty()
        {
            saw_latency = true;
        }
    }
    assert!(saw_latency, "Tick 600 must broadcast S38 UPDATE_LATENCY (action=2)");

    // MC|AdvCdm mode 1: CommandBlockMinecart vs regular Minecart!
    let cmd_cart_eid = spawn_server_vehicle(
        VehicleKind::CommandBlockMinecart,
        0,
        4.5,
        4.5,
        4.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    let normal_cart_eid = spawn_server_vehicle(
        VehicleKind::Minecart,
        0,
        6.5,
        4.5,
        4.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    players.get_mut(&1).unwrap().gamemode = 1;
    while rx1.try_recv().is_ok() {}
    let mut adv_buf = Vec::new();
    adv_buf.push(1u8); // mode 1 = entity
    adv_buf.extend_from_slice(&cmd_cart_eid.to_be_bytes());
    write_string(&mut adv_buf, "say hello cart").unwrap();
    adv_buf.push(1u8);
    handle_custom_payload(1, "MC|AdvCdm", &adv_buf, &mut world, &mut players);
    assert_eq!(
        world.vehicle_extra.get(&cmd_cart_eid).map(|v| v.command_block_command.as_str()),
        Some("say hello cart"),
        "MC|AdvCdm mode 1 must store command on CommandBlockMinecart vehicle_extra"
    );
    assert!(
        world.command_blocks.is_empty(),
        "MC|AdvCdm mode 1 must NOT write into world.command_blocks at block coords"
    );
    let mut saw_dw23 = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityMetadata { entity_id, entries }) = ServerPacket::decode(pkt.id, &pkt.payload)
            && entity_id == cmd_cart_eid
            && entries.iter().any(|e| e.index == 23 && e.value == valkyria_protocol::EntityMetadataValue::String("say hello cart".to_string()))
        {
            saw_dw23 = true;
        }
    }
    assert!(saw_dw23, "MC|AdvCdm mode 1 must broadcast DW 23 command string metadata");
    // Regular Minecart must be rejected!
    let mut bad_adv = Vec::new();
    bad_adv.push(1u8);
    bad_adv.extend_from_slice(&normal_cart_eid.to_be_bytes());
    write_string(&mut bad_adv, "say nope").unwrap();
    handle_custom_payload(1, "MC|AdvCdm", &bad_adv, &mut world, &mut players);
    assert!(world.vehicle_extra.get(&normal_cart_eid).is_none_or(|v| v.command_block_command.is_empty()));

    // MC|ItemName strips § & control chars; MC|BSign rejects title > 16 chars!
    players.get_mut(&1).unwrap().open_window = Some(OpenContainer {
        window_id: 2,
        dimension: 0,
        kind: OpenContainerKind::Anvil {
            pos: BlockPos::new(0, 4, 0),
            slots: vec![None; 3],
            rename_text: String::new(),
            level_cost: 0,
        },
        upper_len: 3,
    });
    let mut iname = Vec::new();
    write_string(&mut iname, "§cCool\x07Sword").unwrap();
    handle_custom_payload(1, "MC|ItemName", &iname, &mut world, &mut players);
    let OpenContainerKind::Anvil { ref rename_text, .. } =
        players[&1].open_window.as_ref().unwrap().kind
    else {
        panic!("expected Anvil open window");
    };
    assert_eq!(
        rename_text,
        "cCoolSword",
        "MC|ItemName must strip § and control chars"
    );
    players.get_mut(&1).unwrap().open_window = None;

    let mut bad_book = ItemStack::new(387, 1, 0);
    let mut bnbt = NbtCompound::new();
    bnbt.set_string("title", "ThisTitleIsDefinitelyWayOver32CharactersLong");
    bnbt.set_string("author", "NetTester");
    bnbt.set_list("pages", vec![NbtTag::String("page1".into())]);
    bad_book.nbt = Some(bnbt);
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(386, 1, 0));
    players.get_mut(&1).unwrap().held_slot = 0;
    let ClientPacket::CustomPayload { data: bsign_payload, .. } =
        valkyria_protocol::c17_book_edit(&bad_book, true)
    else {
        panic!("expected CustomPayload");
    };
    handle_custom_payload(1, "MC|BSign", &bsign_payload, &mut world, &mut players);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.item_id),
        Some(386),
        "MC|BSign with title > 32 chars must be rejected (ItemEditableBook.validBookTagContents)"
    );

    // CommandHandler single-space split (`execute_command_at` without C01 `normalizeSpace`):
    // `/say a   b` preserves internal spaces!
    while rx1.try_recv().is_ok() {}
    while rx2.try_recv().is_ok() {}
    execute_command_at(1, "say a   b", None, 0, true, 0, &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let mut saw_spaces = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if let Ok(ServerPacket::Chat { json, .. }) = ServerPacket::decode(pkt.id, &pkt.payload)
            && json.contains("a   b")
        {
            saw_spaces = true;
        }
    }
    assert!(saw_spaces, "/say must split on single space and preserve internal spaces");

    players.get_mut(&2).unwrap().chat_mode = 1; // SYSTEM only
    while rx2.try_recv().is_ok() {}
    handle_chat_message(1, "plain chat msg", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let mut beta_got_chat = false;
    while let Ok(WriterCmd::Send(pkt)) = rx2.try_recv() {
        if matches!(ServerPacket::decode(pkt.id, &pkt.payload), Ok(ServerPacket::Chat { position: 0, .. })) {
            beta_got_chat = true;
        }
    }
    assert!(!beta_got_chat, "Player with chat_mode=SYSTEM(1) must NOT receive player chat");
    players.get_mut(&2).unwrap().chat_mode = 0;

    // Tab-Complete: trailing space completes player names, looked_at_block completes `/setblock` coords,
    // and `allow_cheats=false` filters OP commands!
    while rx1.try_recv().is_ok() {}
    handle_tab_complete(1, "hello ", None, &world, &players);
    let mut tab_names = Vec::new();
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if let Ok(ServerPacket::TabComplete(list)) = ServerPacket::decode(pkt.id, &pkt.payload) {
            tab_names = list;
        }
    }
    assert!(tab_names.iter().any(|n| n == "Alpha") && tab_names.iter().any(|n| n == "Beta"),
        "Non-command trailing space must complete player names (got {tab_names:?})");

    handle_tab_complete(1, "/setblock ", Some(BlockPos::new(12, 65, -4)), &world, &players);
    let mut tab_coord = Vec::new();
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if let Ok(ServerPacket::TabComplete(list)) = ServerPacket::decode(pkt.id, &pkt.payload) {
            tab_coord = list;
        }
    }
    assert_eq!(tab_coord, vec!["12".to_string()], "/setblock with looked_at_block must complete X coord");

    world.config.allow_cheats = false;
    handle_tab_complete(1, "/ga", None, &world, &players);
    let mut tab_no_cheats = Vec::new();
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if let Ok(ServerPacket::TabComplete(list)) = ServerPacket::decode(pkt.id, &pkt.payload) {
            tab_no_cheats = list;
        }
    }
    assert!(tab_no_cheats.is_empty(), "OP commands like /gamemode must be filtered when allow_cheats=false");
    world.config.allow_cheats = true;

    // Selectors: `dx/dy/dz` half-open `[min, max)` AABB & `type=` only on `@e`/`@r`!
    let zombie_in = spawn_server_mob_in_dim(54, 0, 11.5, 4.0, 11.5, &mut world, &players, &mut next_eid).unwrap();
    let zombie_out = spawn_server_mob_in_dim(54, 0, 12.1, 4.0, 11.5, &mut world, &players, &mut next_eid).unwrap();
    // Origin (10,4,10), dx=1,dy=1,dz=1 -> half-open [10,12) x [4,6) x [10,12): includes 11.5, excludes 12.1!
    let res = resolve_target_entities(
        "@e[x=10,y=4,z=10,dx=1,dy=1,dz=1,type=Zombie]",
        (0.0, 4.0, 0.0),
        0,
        None,
        &mut world,
        &players,
    )
    .unwrap();
    assert_eq!(res, vec![ResolvedEntity::Mob(zombie_in)], "dx=1 must include 11.5 and exclude 12.1 ({zombie_out})");
    let res_a = resolve_target_entities(
        "@a[type=Zombie]",
        (0.0, 4.0, 0.0),
        0,
        None,
        &mut world,
        &players,
    )
    .unwrap();
    assert!(res_a.iter().any(|e| matches!(e, ResolvedEntity::Player(_))), "@a must ignore type= restriction");

    // Portal Teleport full sync: S05, S44, S39, S1D, S20, AND target-dim entities!
    let nether_pig = spawn_server_mob_in_dim(90, -1, 0.5, 64.0, 0.5, &mut world, &players, &mut next_eid).unwrap();
    players.get_mut(&1).unwrap().effects.insert(1, ActivePotionEffect::new(0, 400));
    while rx1.try_recv().is_ok() {}
    handle_player_portal_teleport(1, 90, &mut world, &mut players, &mut next_eid);
    let mut p_s05 = false;
    let mut p_s44 = false;
    let mut p_s39 = false;
    let mut p_s1d = false;
    let mut p_s20 = false;
    let mut p_mob = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if let Ok(dec) = ServerPacket::decode(pkt.id, &pkt.payload) {
            match dec {
                ServerPacket::SpawnPosition(_) => p_s05 = true,
                ServerPacket::WorldBorder { action: 3, .. } => p_s44 = true,
                ServerPacket::PlayerAbilities { .. } => p_s39 = true,
                ServerPacket::EntityEffect { effect_id: 1, .. } => p_s1d = true,
                ServerPacket::EntityProperties { properties, .. }
                    if properties.iter().any(|pr| pr.key == "generic.movementSpeed") => p_s20 = true,
                ServerPacket::SpawnMob { entity_id, .. } if entity_id == nether_pig => p_mob = true,
                _ => {}
            }
        }
    }
    assert!(p_s05 && p_s44 && p_s39 && p_s1d && p_s20 && p_mob,
        "Portal teleport must send S05({p_s05}), S44({p_s44}), S39({p_s39}), S1D({p_s1d}), S20({p_s20}), and target-dim mob({p_mob})");

    // Vehicle rider cleanup on disconnect!
    world.vehicles.iter_mut().find(|v| v.entity_id == normal_cart_eid).unwrap().rider_conn_id = Some(2);
    players.get_mut(&2).unwrap().riding_entity_id = Some(normal_cart_eid);
    disconnect_player_cleanup(2, &mut world, &mut players, Some(&shared));
    assert_eq!(
        world.vehicles.iter().find(|v| v.entity_id == normal_cart_eid).unwrap().rider_conn_id,
        None,
        "Disconnecting rider must clear ServerVehicle.rider_conn_id"
    );

    // Illegal position (`|x| > 3.0e7`) kicks player!
    let (p3, rx3) = make_wave8_player(3, 12, "FlyFar", 0, 0.5, 4.0, 0.5);
    players.insert(3, p3);
    handle_client_packet(
        3,
        DecodedClientPacket::PlayerPosition { x: 3.1e7, y: 4.0, z: 0.5, on_ground: true },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    assert!(!players.contains_key(&3), "|x| > 3.0e7 must disconnect player");
    let mut saw_illegal_pos = false;
    while let Ok(cmd) = rx3.try_recv() {
        if let WriterCmd::DisconnectAndClose(pkt) = cmd
            && let Ok(ServerPacket::Disconnect(r)) = ServerPacket::decode(pkt.id, &pkt.payload)
            && r.contains("Illegal position")
        {
            saw_illegal_pos = true;
        }
    }
    assert!(saw_illegal_pos, "Illegal position kick must send Disconnect(\"Illegal position\")");

    // KeepAlive timeout after 600 unpaused ticks!
    let (mut p4, rx4) = make_wave8_player(4, 13, "Stalled", 0, 0.5, 4.0, 0.5);
    p4.keep_alive_pending = true;
    p4.last_keep_alive_ack_tick = 100;
    p4.last_rx_tick = 100;
    players.insert(4, p4);
    check_keep_alive_timeouts(701, false, &mut world, &mut players, &shared);
    assert!(!players.contains_key(&4), "Player silent for >600 ticks must time out");
    let mut saw_timeout = false;
    while let Ok(cmd) = rx4.try_recv() {
        if let WriterCmd::DisconnectAndClose(pkt) = cmd
            && let Ok(ServerPacket::Disconnect(r)) = ServerPacket::decode(pkt.id, &pkt.payload)
            && r.contains("disconnect.timeout")
        {
            saw_timeout = true;
        }
    }
    assert!(saw_timeout, "KeepAlive timeout must send Disconnect(\"disconnect.timeout\")");

    // Hardcore death C16(0) disconnects player!
    world.hardcore = true;
    let (mut p5, rx5) = make_wave8_player(5, 14, "HardcoreHero", 0, 0.5, 4.0, 0.5);
    p5.is_dead = true;
    p5.health = 0.0;
    players.insert(5, p5);
    handle_client_status(5, 0, &mut world, &mut players);
    assert!(!players.contains_key(&5), "Hardcore C16(0) death must disconnect player");
    let mut saw_hc_kick = false;
    while let Ok(cmd) = rx5.try_recv() {
        if let WriterCmd::DisconnectAndClose(pkt) = cmd
            && let Ok(ServerPacket::Disconnect(r)) = ServerPacket::decode(pkt.id, &pkt.payload)
            && r.contains("Game over")
        {
            saw_hc_kick = true;
        }
    }
    assert!(saw_hc_kick, "Hardcore death must send vanilla Game over Disconnect");
}

#[test]
fn pass22_protocol_47_use_entity_at_armor_stand_sign_lock_and_utf16_1to1() {
    use valkyria_protocol::{ClientPacket, EntityMetadataValue, ServerPacket};

    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            allow_cheats: false,
            ..IntegratedServerConfig::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(1000),
        online_players: AtomicUsize::new(2),
        max_players: AtomicUsize::new(8),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Pass22".into()),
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
    let mut players = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 10, "Alice", 0, 5.5, 4.0, 5.5);
    p1.loaded_chunks.insert((0, 0));
    players.insert(1, p1);
    let (mut p2, _rx2) = make_wave8_player(2, 11, "Bob", 0, 5.5, 4.0, 5.5);
    p2.loaded_chunks.insert((0, 0));
    players.insert(2, p2);
    let mut next_eid = 100i32;

    // 1. C02 INTERACT_AT wire decode preserves exact hit_vec [x, y, z] (`C02PacketUseEntity.java:42-47`)
    let (c02_id, c02_payload) = ClientPacket::UseEntityAt {
        target_id: 200,
        hit_x: 0.25,
        hit_y: 1.75,
        hit_z: -0.125,
    }
    .encode()
    .unwrap();
    match decode_client_packet(c02_id, &c02_payload).unwrap() {
        DecodedClientPacket::UseEntity {
            target_id,
            action,
            hit_vec,
        } => {
            assert_eq!(target_id, 200);
            assert_eq!(action, 2);
            assert_eq!(hit_vec, Some([0.25, 1.75, -0.125]));
        }
        other => panic!("expected UseEntity INTERACT_AT, got {other:?}"),
    }

    // 2. Armor Stand `EntityArmorStand.interactAt` (`EntityArmorStand.java:268-358`):
    //    - Equip helmet (310) into slot 4, boots (313) into slot 1;
    //    - Hand item rejected when `!show_arms`, accepted once `show_arms == true`;
    //    - Empty hand right-click at `hit_y = 1.75` removes helmet (slot 4), at `hit_y = 0.25` removes boots (slot 1);
    //    - `disabled_slots` bitmask blocks removal/placement;
    let stand_eid = 200;
    world
        .armor_stands
        .push(ServerArmorStand::new(stand_eid, 0, 5.5, 4.0, 7.5, 0.0));
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(310, 1, 0)); // Diamond Helmet
    handle_use_entity_at(1, stand_eid, 2, Some([0.0, 1.0, 0.0]), &mut world, &mut players, &mut next_eid);
    assert_eq!(world.armor_stands[0].equipment[4].as_ref().map(|s| s.item_id), Some(310));
    assert!(players[&1].inventory[36].is_none());

    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(313, 1, 0)); // Diamond Boots
    handle_use_entity_at(1, stand_eid, 2, Some([0.0, 1.0, 0.0]), &mut world, &mut players, &mut next_eid);
    assert_eq!(world.armor_stands[0].equipment[1].as_ref().map(|s| s.item_id), Some(313));

    // Hand item rejected while show_arms == false
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(276, 1, 0)); // Diamond Sword
    handle_use_entity_at(1, stand_eid, 2, Some([0.0, 1.0, 0.0]), &mut world, &mut players, &mut next_eid);
    assert!(world.armor_stands[0].equipment[0].is_none(), "No hand placement when show_arms == false");
    world.armor_stands[0].show_arms = true;
    handle_use_entity_at(1, stand_eid, 2, Some([0.0, 1.0, 0.0]), &mut world, &mut players, &mut next_eid);
    assert_eq!(world.armor_stands[0].equipment[0].as_ref().map(|s| s.item_id), Some(276));
    assert!(players[&1].inventory[36].is_none());

    // Empty-hand click at hit_y = 1.75 removes helmet (slot 4) into player's hand!
    handle_use_entity_at(1, stand_eid, 2, Some([0.0, 1.75, 0.0]), &mut world, &mut players, &mut next_eid);
    assert!(world.armor_stands[0].equipment[4].is_none(), "hit_y=1.75 must remove helmet");
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| s.item_id), Some(310));

    // Disabled remove bit `(1 << (1 + 8))` blocks removing boots at hit_y = 0.25!
    players.get_mut(&1).unwrap().inventory[36] = None;
    world.armor_stands[0].disabled_slots = 1 << (1 + 8);
    handle_use_entity_at(1, stand_eid, 2, Some([0.0, 0.25, 0.0]), &mut world, &mut players, &mut next_eid);
    assert_eq!(world.armor_stands[0].equipment[1].as_ref().map(|s| s.item_id), Some(313), "Disabled remove bit must protect boots");
    world.armor_stands[0].disabled_slots = 0;

    // 3. `pkt_entity_metadata_armor_stand` ALWAYS emits DW index 0 (`0x20` when invisible, `0x00` when visible)
    world.armor_stands[0].invisible = false;
    let vis_pkt = pkt_entity_metadata_armor_stand(&world.armor_stands[0]);
    let ServerPacket::EntityMetadata { entries, .. } =
        ServerPacket::decode(vis_pkt.id, &vis_pkt.payload).unwrap()
    else {
        panic!("expected EntityMetadata");
    };
    assert!(
        entries.iter().any(|e| e.index == 0 && e.value == EntityMetadataValue::Byte(0x00)),
        "Visible ArmorStand metadata must explicitly emit DW index 0 = 0x00"
    );

    // 4. Armor Stand attack (`EntityArmorStand.java:367,394-410`):
    //    Invisible/Adventure blocked; Creative destroys with ZERO drops + oak planks BLOCK_DUST particles!
    world.armor_stands[0].invisible = true;
    assert!(!damage_non_mob_entity_in_dim(stand_eid, Some(1), 5.0, &mut world, &mut players, &mut next_eid));
    world.armor_stands[0].invisible = false;
    players.get_mut(&1).unwrap().gamemode = 2; // Adventure
    assert!(!damage_non_mob_entity_in_dim(stand_eid, Some(1), 5.0, &mut world, &mut players, &mut next_eid));
    players.get_mut(&1).unwrap().gamemode = 1; // Creative
    world.dropped_items.clear();
    while rx1.try_recv().is_ok() {}
    assert!(damage_non_mob_entity_in_dim(stand_eid, Some(1), 5.0, &mut world, &mut players, &mut next_eid));
    assert!(world.armor_stands.is_empty());
    assert!(world.dropped_items.is_empty(), "Creative attack on ArmorStand must drop ZERO items");
    let mut saw_wood_particles = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::Particles { particle_id: 38, extra_args, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && extra_args == vec![i32::from(block_states::OAK_PLANKS)]
        {
            saw_wood_particles = true;
        }
    }
    assert!(saw_wood_particles, "Breaking ArmorStand must emit oak planks BLOCK_DUST particles");

    // 5. `read_string_max` enforces exact vanilla Java UTF-16 length AND pre-allocation `max * 4` byte bound!
    //    51 astral emoji ("😀" = 4 UTF-8 bytes, 2 UTF-16 code units) => 51 Rust chars, 102 Java UTF-16 units (> 100)!
    let emoji_51 = "😀".repeat(51);
    let mut chat_wire = Vec::new();
    write_string(&mut chat_wire, &emoji_51).unwrap();
    assert!(
        decode_client_packet(0x01, &chat_wire).is_err(),
        "C01 chat with 102 UTF-16 code units must be rejected at vanilla max 100"
    );
    let mut huge_len_wire = Vec::new();
    write_varint(&mut huge_len_wire, 500).unwrap(); // > 100 * 4 = 400
    assert!(
        matches!(decode_client_packet(0x01, &huge_len_wire), Err(ProtoError::InvalidLength(500))),
        "C01 chat with declared byte_len > max * 4 must reject before allocation"
    );

    // 6. `C12PacketUpdateSign` enforces vanilla `TileEntitySign.isEditable` & owner (`NetHandlerPlayServer.java:918-921`):
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(323, 1, 0));
    handle_block_placement(1, BlockPos::new(6, 3, 6), 1, Some(ItemStack::new(323, 1, 0)), 8, 16, 8, &mut world, &mut players, &mut next_eid);
    let sign_pos = BlockPos::new(6, 4, 6);
    // Bob (conn 2) cannot hijack Alice's newly placed sign!
    handle_client_packet(
        2,
        DecodedClientPacket::UpdateSign {
            pos: sign_pos,
            lines_json: [r#""Hijack""#.into(), r#""""#.into(), r#""""#.into(), r#""""#.into()],
        },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    assert_eq!(world.sign_lines.get(&(0, sign_pos)).unwrap()[0], r#""""#);
    // Alice (conn 1) edits once -> succeeds and locks the sign!
    handle_client_packet(
        1,
        DecodedClientPacket::UpdateSign {
            pos: sign_pos,
            lines_json: [r#""FirstEdit""#.into(), r#""""#.into(), r#""""#.into(), r#""""#.into()],
        },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    assert_eq!(world.sign_lines.get(&(0, sign_pos)).unwrap()[0], r#""FirstEdit""#);
    // Alice's second C12 on the already-edited sign is rejected!
    handle_client_packet(
        1,
        DecodedClientPacket::UpdateSign {
            pos: sign_pos,
            lines_json: [r#""SecondEdit""#.into(), r#""""#.into(), r#""""#.into(), r#""""#.into()],
        },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    assert_eq!(world.sign_lines.get(&(0, sign_pos)).unwrap()[0], r#""FirstEdit""#);

    // 7. `MC|AdvCdm` when `!allow` sends `advMode.notAllowed` (`NetHandlerPlayServer.java:1083`)!
    while rx1.try_recv().is_ok() {}
    handle_custom_payload(1, "MC|AdvCdm", &[0u8], &mut world, &mut players);
    let mut saw_not_allowed = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::Chat { json, .. }) = ServerPacket::decode(wp.id, &wp.payload)
            && json.contains("advMode.notAllowed")
        {
            saw_not_allowed = true;
        }
    }
    assert!(saw_not_allowed, "MC|AdvCdm when cheats disabled must send advMode.notAllowed");
}
