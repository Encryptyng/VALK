//! Packet dispatch, player respawn and network synchronization.
use super::*;

#[test]
fn wave10_p0_8_p1_19_p2_4_respawn_entities_actionbar_clear_and_proxy_switch() {
    let (mut sess, s2c_tx, _c2s_rx, _conn) = make_test_session();
    let mut world = ClientWorld::new();
    sess.dimension = 0;
    sess.self_entity_id = 1;

    // Seed nearby mob entity, tab header/footer, title, and active actionbar
    sess.entities
        .spawn_mob(77, 54, 5 * 32, 64 * 32, 5 * 32, 0, 0, 0, 0, 0, 0);
    sess.tab_header = Some("Lobby Header".to_owned());
    sess.tab_footer = Some("Lobby Footer".to_owned());
    sess.titles.show_title("Welcome", "Lobby");
    sess.titles.show_action_bar("Old Actionbar");

    // 1. Empty S02(position == 2) clears active actionbar immediately (`GuiIngame.java:868-872`)
    let _ = s2c_tx.send(ServerPacket::Chat {
        json: r#"{"text":""}"#.to_owned(),
        position: 2,
    });
    sess.pump_packets(&mut world);
    assert!(
        sess.titles.action_bar.is_empty(),
        "empty S02(pos=2) must clear active actionbar, got {:?}",
        sess.titles.action_bar
    );

    // 2. Same-dimension S07 Respawn preserves nearby entities, tab header/footer, & titles
    //    (`NetHandlerPlayClient.java:807-827` + `Minecraft.java:1775-1780`), and updates has_sky!
    let _ = s2c_tx.send(ServerPacket::Respawn {
        dimension: 0,
        difficulty: 2,
        gamemode: 0,
        level_type: "default".to_owned(),
    });
    sess.pump_packets(&mut world);
    assert!(
        sess.entities.get(77).is_some(),
        "same-dimension S07 Respawn must preserve nearby entities"
    );
    assert_eq!(sess.tab_header.as_deref(), Some("Lobby Header"));
    assert_eq!(sess.tab_footer.as_deref(), Some("Lobby Footer"));
    assert_eq!(sess.titles.title, "Welcome");
    assert_eq!(world.get_light(0, 64, 0), (0, 15));

    // 3. Cross-dimension S07 Respawn (-1 Nether) clears entities and sets has_sky = false
    let _ = s2c_tx.send(ServerPacket::Respawn {
        dimension: -1,
        difficulty: 2,
        gamemode: 0,
        level_type: "default".to_owned(),
    });
    sess.pump_packets(&mut world);
    assert!(
        sess.entities.get(77).is_none(),
        "cross-dimension S07 Respawn must clear old-dimension entities"
    );
    assert_eq!(world.get_light(0, 64, 0), (0, 0));

    // 4. Mid-session S01 JoinGame (proxy switch) clears stale tab/titles and updates has_sky
    sess.tab_header = Some("Nether Header".to_owned());
    sess.tab_footer = Some("Nether Footer".to_owned());
    sess.titles.show_title("Nether", "Title");
    sess.titles.show_action_bar("Nether Actionbar");
    let _ = s2c_tx.send(ServerPacket::JoinGame {
        entity_id: 200,
        gamemode: 0,
        dimension: 0,
        difficulty: 2,
        max_players: 20,
        level_type: "default".to_owned(),
        reduced_debug_info: false,
    });
    sess.pump_packets(&mut world);
    assert!(sess.tab_header.is_none());
    assert!(sess.tab_footer.is_none());
    assert!(sess.titles.title.is_empty());
    assert!(sess.titles.action_bar.is_empty());
    assert_eq!(world.get_light(0, 64, 0), (0, 15));
}

#[test]
fn wave10_p1_13_world_border_warning_time_and_world_size_clamp() {
    let (mut sess, _s2c_tx, _c2s_rx, _conn) = make_test_session();

    // 1. Shrinking border with warning_blocks = 0 and warning_time = 15s triggers vignette
    //    Start diam 200 -> End diam 100 over 10_000 ms => resize_speed = 0.01 blocks/ms.
    //    time_warning = min(0.01 * 15 * 1000, |100 - 200|) = min(150, 100) = 100 blocks!
    sess.world_border.apply(valkyria_protocol::WorldBorderEvent::Initialize {
        x: 0.0,
        z: 0.0,
        old_diameter: 200.0,
        new_diameter: 100.0,
        speed: 10_000,
        warning_time: 15,
        warning_blocks: 0,
        portal_boundary: 29_999_984,
    }, 0.0);
    sess.physics.pos_x = 50.0; // closest_distance = 100 - 50 = 50 blocks (< 100 warning_dist)
    sess.physics.pos_z = 0.0;
    let warn = sess.compute_world_border_warning();
    assert!(
        (warn - 0.5).abs() < 1e-4,
        "expected 0.5 red warning vignette from warning_time, got {warn}"
    );

    // 2. Clamping border bounds to wb_world_size (WorldBorder.java:58-92):
    //    Huge diameter (60M) clamped to world_size = 100; player at x = 97 is 3 blocks from edge!
    sess.world_border.apply(valkyria_protocol::WorldBorderEvent::Initialize {
        x: 0.0,
        z: 0.0,
        old_diameter: 60_000_000.0,
        new_diameter: 60_000_000.0,
        speed: 0,
        warning_time: 15,
        warning_blocks: 10,
        portal_boundary: 100,
    }, 0.0);
    sess.physics.pos_x = 97.0;
    sess.physics.pos_z = 0.0;
    let clamped_warn = sess.compute_world_border_warning();
    assert!(
        (clamped_warn - 0.7).abs() < 1e-4,
        "expected 0.7 warning clamped to wb_world_size=100, got {clamped_warn}"
    );
}

#[test]
fn pass4_net_handler_play_client_1to1_parity() {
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

    // 1. S1D EntityEffect `hide_particles = false` means `show_particles = true`, and duration=32767 keeps `**:**`!
    let _ = s2c_tx.send(ServerPacket::EntityEffect {
        entity_id: 1,
        effect_id: 1,
        amplifier: 0,
        duration: 32767,
        hide_particles: false,
    });
    let _ = s2c_tx.send(ServerPacket::EntityEffect {
        entity_id: 1,
        effect_id: 16,
        amplifier: 0,
        duration: 400,
        hide_particles: true,
    });
    sess.pump_packets(&mut world);
    assert!(sess.potions.get(1).unwrap().show_particles, "hide_particles=false -> show_particles=true");
    assert!(!sess.potions.get(16).unwrap().show_particles, "hide_particles=true -> show_particles=false");
    assert!(sess.potions.get(1).unwrap().is_duration_max);

    // 2. WorldClient weather: S2B(1) + S2B(7, 1.0) + S2B(8, 1.0) does NOT decay after 100 client ticks!
    let _ = s2c_tx.send(ServerPacket::ChangeGameState { reason: 1, value: 0.0 });
    let _ = s2c_tx.send(ServerPacket::ChangeGameState { reason: 7, value: 1.0 });
    let _ = s2c_tx.send(ServerPacket::ChangeGameState { reason: 8, value: 1.0 });
    sess.pump_packets(&mut world);
    for _ in 0..10 {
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
    assert_eq!(sess.weather.thunder_strength, 1.0, "Client must not decay server thunderstorm");
    assert_eq!(sess.weather.rain_strength, 1.0);
    // Max duration potion STILL reports 32767 ("**:**") in HUD list after 10 ticks!
    let ui_pots = sess.active_potion_cards();
    assert_eq!(ui_pots.iter().find(|p| p.effect_id == 1).unwrap().duration_ticks, 32767);

    // 3. S07 Respawn preserves Tab Header/Footer & Titles (`NetHandlerPlayClient.java:807-827`)
    let _ = s2c_tx.send(ServerPacket::PlayerListHeaderFooter {
        header_json: r#"{"text":"Hypixel"}"#.into(),
        footer_json: r#"{"text":"Footer"}"#.into(),
    });
    let _ = s2c_tx.send(ServerPacket::Respawn {
        dimension: 0,
        difficulty: 2,
        gamemode: 0,
        level_type: "default".into(),
    });
    sess.pump_packets(&mut world);
    assert_eq!(sess.tab_header.as_deref(), Some("Hypixel"));
    assert_eq!(sess.tab_footer.as_deref(), Some("Footer"));

    // 4. S2B reason 0 invalid bed chat + reason 3 unknown gamemode maps to 0 (Survival)
    let before_chat = sess.chat.messages().len();
    let _ = s2c_tx.send(ServerPacket::ChangeGameState { reason: 0, value: 0.0 });
    let _ = s2c_tx.send(ServerPacket::ChangeGameState { reason: 3, value: 99.0 });
    sess.pump_packets(&mut world);
    assert!(sess.chat.messages().len() > before_chat, "S2B reason 0 must push tile.bed.notValid chat");
    assert_eq!(sess.gamemode, 0, "S2B reason 3 unknown ID must map to Survival 0, not Spectator 3");

    // 5. S43 Camera ignores missing entity IDs (`NetHandlerPlayClient.java:1182-1188`)
    let _ = s2c_tx.send(ServerPacket::Camera(9999));
    sess.pump_packets(&mut world);
    assert_eq!(sess.camera_entity_id, None, "S43 must ignore unknown entity IDs");
    sess.entities.spawn_mob(55, 54, 0, 64 * 32, 0, 0, 0, 0, 0, 0, 0);
    let _ = s2c_tx.send(ServerPacket::Camera(55));
    sess.pump_packets(&mut world);
    assert_eq!(sess.camera_entity_id, Some(55));

    // 6. S3F MC|Brand decodes multi-byte VarInt (>= 128 bytes) & MC|BOpen ignores writable_book (386)
    let long_brand = "A".repeat(140);
    let mut brand_bytes = vec![(140u8 & 0x7F) | 0x80, (140u16 >> 7) as u8];
    brand_bytes.extend_from_slice(long_brand.as_bytes());
    let _ = s2c_tx.send(ServerPacket::CustomPayload {
        channel: "MC|Brand".into(),
        data: brand_bytes,
    });
    sess.inventory.slots[36] = Some(ItemStack::new(386, 1, 0));
    sess.inventory.select_hotbar(0);
    let _ = s2c_tx.send(ServerPacket::CustomPayload {
        channel: "MC|BOpen".into(),
        data: Vec::new(),
    });
    sess.pump_packets(&mut world);
    assert_eq!(sess.server_brand.as_deref(), Some(long_brand.as_str()));
    assert!(sess.book_screen.is_none(), "MC|BOpen must only open written_book (387), not 386");

    // 7. S2F SetSlot hotbar pop_ticks = 5 & Creative non-inventory tab guard
    let _ = s2c_tx.send(ServerPacket::SetSlot {
        window_id: 0,
        slot: 37,
        item: Some(ItemStack::new(264, 3, 0)),
    });
    sess.pump_packets(&mut world);
    assert_eq!(sess.hotbar_pop_ticks[1], 5);

    sess.set_screen(SessionScreen::Creative);
    sess.creative_state.select_tab(CreativeTab::BuildingBlocks);
    let _ = s2c_tx.send(ServerPacket::SetSlot {
        window_id: 0,
        slot: 9,
        item: Some(ItemStack::new(1, 64, 0)),
    });
    sess.pump_packets(&mut world);
    assert!(sess.inventory.slots[9].is_none(), "Creative non-inventory tab must ignore wid=0 non-hotbar S2F");

    // 8. S37 Statistics empty initial sync sets stats_initialized = true
    let _ = s2c_tx.send(ServerPacket::Statistics(Vec::new()));
    sess.pump_packets(&mut world);
    assert!(sess.stats_initialized);
}

#[test]
fn pass37_s20_attribute_modifier_uuid_dedup_and_op_filtering() {
    use valkyria_protocol::packets::EntityAttributeModifier;
    let uuid_a = [1u8; 16];
    let uuid_b = [2u8; 16];
    let uuid_c = [3u8; 16];
    let mods = vec![
        // First value for uuid_a should be replaced by the duplicate uuid_a below
        EntityAttributeModifier {
            uuid: uuid_a,
            amount: 100.0,
            operation: 0,
        },
        EntityAttributeModifier {
            uuid: uuid_a,
            amount: 4.0,
            operation: 0,
        },
        // Valid op 1 (+50% of op0 sum)
        EntityAttributeModifier {
            uuid: uuid_b,
            amount: 0.5,
            operation: 1,
        },
        // Valid op 2 (* 1.25)
        EntityAttributeModifier {
            uuid: uuid_c,
            amount: 0.25,
            operation: 2,
        },
        // Invalid op 3 and NaN amount must be ignored
        EntityAttributeModifier {
            uuid: [4u8; 16],
            amount: 999.0,
            operation: 3,
        },
        EntityAttributeModifier {
            uuid: [5u8; 16],
            amount: f64::NAN,
            operation: 0,
        },
    ];
    let dedup = GameSession::dedup_entity_attribute_modifiers(&mods);
    assert_eq!(dedup.len(), 3);
    // Base 20 + 4 = 24; op1: 24 + 24*0.5 = 36; op2: 36 * 1.25 = 45.0
    let val = GameSession::compute_vanilla_attribute_value(20.0, &dedup);
    assert!((val - 45.0).abs() < 1e-9, "expected 45.0, got {val}");

    // Default Alex/Steve slim skin detection (`DefaultPlayerSkin.java:23`)
    let alex_uuid = "00000000-0000-0000-0000-000000000001";
    let steve_uuid = "00000000-0000-0000-0000-000000000000";
    assert!(parse_uuid_str(alex_uuid).is_some_and(is_slim_skin));
    assert!(!parse_uuid_str(steve_uuid).is_some_and(is_slim_skin));
}

#[test]
fn blocksmc_multiplayer_s0f30_holograms_s34_map_isolation_and_s38_remove_preserves_npc_names() {
    let (mut sess, s2c_tx, _c2s_rx, _closed) = make_test_session();
    let mut world = ClientWorld::new();
    sess.physics.pos_x = 0.0;
    sess.physics.pos_y = 64.0;
    sess.physics.pos_z = 0.0;

    // 1. Spawn invisible marker ArmorStand hologram via S0F SpawnMob(mob_type = 30)
    //    with metadata DW0=0x20 (invisible), DW2="§e§lBedWars", DW3=1 (always visible),
    //    DW10=0x11 (is_small | is_marker), AND mark it ridden (stacked hologram)!
    let meta = vec![
        valkyria_protocol::EntityMetadataEntry {
            index: 0,
            value: valkyria_protocol::EntityMetadataValue::Byte(0x20),
        },
        valkyria_protocol::EntityMetadataEntry {
            index: 2,
            value: valkyria_protocol::EntityMetadataValue::String("§e§lBedWars".to_owned()),
        },
        valkyria_protocol::EntityMetadataEntry {
            index: 3,
            value: valkyria_protocol::EntityMetadataValue::Byte(1),
        },
        valkyria_protocol::EntityMetadataEntry {
            index: 10,
            value: valkyria_protocol::EntityMetadataValue::Byte(0x11),
        },
    ];

    let _ = s2c_tx.send(ServerPacket::SpawnMob {
        entity_id: 5001,
        mob_type: 30,
        x_fixed: 0,
        y_fixed: 65 * 32,
        z_fixed: 4 * 32,
        yaw: 0,
        pitch: 0,
        head_pitch: 0,
        vx: 0,
        vy: 0,
        vz: 0,
        metadata: meta,
    });
    sess.pump_packets(&mut world);
    let holo = sess.entities.get_mut(5001).expect("hologram armor stand");
    assert_eq!(holo.kind, EntityKind::Object(78));
    assert!(holo.invisible);
    holo.is_ridden = true; // stacked hologram ridden by upper line!

    let res = ScaledResolution::new(1280, 720, 2, false);
    let tag_batches = sess.build_gpu_nametag_frame(&world, res, [0.0, 65.62, 0.0], None, 0.0);
    assert!(
        tag_batches.is_some(),
        "S0F(30) invisible ridden ArmorStand hologram MUST render its nametag!"
    );

    // 2. S34 background map update (map_id = 99) must NOT clobber `pending_filled_map_rgba`
    //    when player is NOT holding map 99, AND an item frame holding unreceived map_id = 100
    //    must NOT render map 99 or `ExtraEntityTexture::FilledMap`!
    let mut s34_tail = vec![0u8]; // 0 icons
    s34_tail.extend_from_slice(&[1, 1, 0, 0, 1, 4 * 4 + 2]); // 1x1 red pixel
    let _ = s2c_tx.send(ServerPacket::MapData {
        map_id: 99,
        scale: 0,
        raw_tail: s34_tail,
    });
    let _ = s2c_tx.send(ServerPacket::SpawnObject {
        entity_id: 6001,
        obj_type: 71,
        x_fixed: 0,
        y_fixed: 65 * 32,
        z_fixed: 5 * 32,
        pitch: 0,
        yaw: 0,
        data: 2, // North-facing
        vx: 0,
        vy: 0,
        vz: 0,
    });
    sess.pump_packets(&mut world);
    assert!(
        sess.pending_filled_map_rgba.is_none(),
        "Background S34 map update must not overwrite held map fallback texture"
    );
    assert!(sess.uploaded_map_ids.contains(&99));
    assert!(!sess.uploaded_map_ids.contains(&100));

    // Mount unreceived map_id=100 in frame 6001 -> must emit border ONLY (no FilledMap batch!)
    sess.extended_entities.apply_metadata(
        6001,
        &[MetadataEntry {
            index: 8,
            value: MetadataValue::ItemStack(Some(ItemStack::new(358, 1, 100))),
        }],
    );
    let batches_unreceived = sess.build_lit_entity_batches(
        &world,
        0.0,
        false,
        0.0,
        0.0,
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    );
    assert!(
        !batches_unreceived.iter().any(|b| matches!(
            b.texture,
            EntityBatchTexture::Extra(ExtraEntityTexture::FilledMap)
                | EntityBatchTexture::CachedFilledMap(_)
        )),
        "Item frame with unreceived map_id=100 must NOT draw an unrelated map!"
    );

    // Mount received map_id=99 in frame 6001 -> must emit unshaded CachedFilledMap(99)!
    sess.extended_entities.apply_metadata(
        6001,
        &[MetadataEntry {
            index: 8,
            value: MetadataValue::ItemStack(Some(ItemStack::new(358, 1, 99))),
        }],
    );
    let batches_received = sess.build_lit_entity_batches(
        &world,
        0.0,
        false,
        0.0,
        0.0,
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    );
    assert!(
        batches_received
            .iter()
            .any(|b| b.texture == EntityBatchTexture::CachedFilledMap(99) && b.unshaded),
        "Item frame with received map_id=99 must emit unshaded CachedFilledMap(99)"
    );

    // 3. S38 AddPlayer -> S38 RemovePlayer -> delayed S0C SpawnPlayer preserves NPC name!
    let npc_uuid = [0xAB; 16];
    let _ = s2c_tx.send(ServerPacket::PlayerListUpdate {
        action: 0,
        entries: vec![valkyria_protocol::packets::PlayerListEntry {
            uuid: npc_uuid,
            name: Some("SkyWarsNPC".to_owned()),
            properties: vec![],
            gamemode: Some(0),
            ping: Some(10),
            display_name: None,
        }],
    });
    let _ = s2c_tx.send(ServerPacket::PlayerListUpdate {
        action: 4,
        entries: vec![valkyria_protocol::packets::PlayerListEntry {
            uuid: npc_uuid,
            name: None,
            properties: vec![],
            gamemode: None,
            ping: None,
            display_name: None,
        }],
    });
    let _ = s2c_tx.send(ServerPacket::SpawnPlayer {
        entity_id: 7001,
        uuid: npc_uuid,
        x_fixed: 0,
        y_fixed: 64 * 32,
        z_fixed: 3 * 32,
        yaw: 0,
        pitch: 0,
        current_item: 0,
        metadata: vec![],
    });
    sess.pump_packets(&mut world);
    assert!(!sess.tab_players.contains_key(&npc_uuid));
    let npc = sess.entities.get(7001).expect("spawned NPC player");
    assert_eq!(
        npc.kind,
        EntityKind::Player {
            uuid: npc_uuid,
            name: "SkyWarsNPC".to_owned(),
        }
    );
}

#[test]
fn sprint_flags_and_speed_attributes_follow_their_own_packets() {
    let (mut sess, s2c_tx, c2s_rx, _conn) = make_test_session();
    let mut world = ClientWorld::new();
    for cx in -1..=1 {
        for cz in -1..=1 {
            let mut col = valkyria_world::ChunkColumn::new(ChunkPos::new(cx, cz));
            for x in 0..16 {
                for z in 0..16 {
                    col.set_block(x, 63, z, 1 << 4);
                }
            }
            world.chunks.insert(ChunkPos::new(cx, cz), col);
        }
    }
    sess.spawned = true;
    sess.self_entity_id = 42;
    sess.physics.set_position(0.5, 64.0, 0.5);
    sess.physics.on_ground = true;

    // 1. Start sprinting via W + Ctrl -> sends C0B START_SPRINTING, ai_move_speed = 0.13
    let sprint_in = PlayerInput {
        forward: true,
        sprint: true,
        ..Default::default()
    };
    sess.tick_20tps(&mut world, sprint_in, 0.0, 0.0, None, false, false);
    assert!(sess.physics.sprinting);
    assert!(sess.physics.server_sprint_state);
    assert!((sess.physics.ai_move_speed() - 0.13).abs() < 1e-4);
    while c2s_rx.try_recv().is_ok() {}

    // 2. Server clears sprint on mob attack via S1C(flags=0) + S20(no sprint modifier)
    let _ = s2c_tx.send(ServerPacket::EntityMetadata {
        entity_id: 42,
        entries: vec![EntityMetadataEntry {
            index: 0,
            value: EntityMetadataValue::Byte(0),
        }],
    });
    let _ = s2c_tx.send(ServerPacket::EntityProperties {
        entity_id: 42,
        properties: vec![valkyria_protocol::packets::EntityProperty {
            key: "generic.movementSpeed".to_owned(),
            base_value: 0.10000000149011612,
            modifiers: vec![],
        }],
    });
    sess.pump_packets(&mut world);
    assert!(
        !sess.physics.sprinting,
        "S1C(flags & 0x08 == 0) must clear local physics.sprinting"
    );
    assert!((sess.physics.ai_move_speed() - 0.10).abs() < 1e-4);

    // Next tick walking forward WITHOUT Ctrl must send C0B STOP_SPRINTING so GrimAC agrees on 0.10!
    sess.tick_20tps(
        &mut world,
        PlayerInput {
            forward: true,
            ..Default::default()
        },
        0.0,
        0.0,
        None,
        false,
        false,
    );
    let mut saw_stop_sprint = false;
    while let Ok(pkt) = c2s_rx.try_recv() {
        if matches!(
            pkt,
            ClientPacket::EntityAction {
                entity_id: 42,
                action_id: 4,
                ..
            }
        ) {
            saw_stop_sprint = true;
        }
    }
    assert!(
        saw_stop_sprint,
        "Clearing sprint via S1C must emit C0B STOP_SPRINTING on next tick"
    );
    assert!(!sess.physics.server_sprint_state);

    // 3. An S20 modifier changes speed independently of the metadata sprint flag.
    let _ = s2c_tx.send(ServerPacket::EntityProperties {
        entity_id: 42,
        properties: vec![valkyria_protocol::packets::EntityProperty {
            key: "generic.movementSpeed".to_owned(),
            base_value: 0.10000000149011612,
            modifiers: vec![valkyria_protocol::packets::EntityAttributeModifier {
                uuid: PlayerPhysicsState::SPRINT_SPEED_UUID,
                amount: 0.30000001192092896,
                operation: 2,
            }],
        }],
    });
    sess.pump_packets(&mut world);
    assert!(!sess.physics.sprinting);
    assert!(
        (sess.physics.ai_move_speed() - 0.13).abs() < 1e-4,
        "S20 must retain the supplied sprint modifier until superseded, got {}",
        sess.physics.ai_move_speed()
    );

    // 4. Swiftness II alone replaces the full attribute but leaves the sprint flag.
    sess.physics.set_sprinting(true);
    let _ = s2c_tx.send(ServerPacket::EntityProperties {
        entity_id: 42,
        properties: vec![valkyria_protocol::packets::EntityProperty {
            key: "generic.movementSpeed".to_owned(),
            base_value: 0.10000000149011612,
            modifiers: vec![valkyria_protocol::packets::EntityAttributeModifier {
                uuid: PlayerPhysicsState::SPEED_POTION_UUID,
                amount: 0.4,
                operation: 2,
            }],
        }],
    });
    sess.pump_packets(&mut world);
    assert!(sess.physics.sprinting);
    assert!(
        (sess.physics.ai_move_speed() - 0.14).abs() < 1e-4,
        "S20 carrying only Swiftness II must result in 0.14, got {}",
        sess.physics.ai_move_speed()
    );
}
