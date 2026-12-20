use super::*;

#[test]
fn wave5_redstone_comparator_daylight_noteblock_cmdblock_and_slime_piston() {
    let cfg = IntegratedServerConfig {
        world_name: "Wave 5 Redstone".to_string(),
        gamemode: 1,
        difficulty: 2,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Engineer").unwrap();
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08");

    // 1. Comparator reading Chest fullness + Subtract mode toggle!
    // Chest at (0, 4, 2), Comparator at (0, 4, 1) meta=0 (back=+Z=Chest, front=-Z=Wire), Wire at (0, 4, 0)
    for cmd in [
        "/setblock 0 4 2 chest",
        "/setblock 0 4 1 unpowered_comparator 0",
        "/setblock 0 4 0 redstone_wire",
        "/replaceitem block 0 4 2 0 stone 64",
    ] {
        client.send(ClientPacket::ChatMessage(cmd.to_string())).unwrap();
    }
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::BlockChange { pos, state_id }
                    if *pos == BlockPos::new(0, 4, 0) && (*state_id >> 4) == 55 && (*state_id & 0x0F) > 0
            )
        })
        .is_some(),
        "Comparator must read Chest fullness and power front redstone wire"
    );
    // Right-click comparator -> toggle Subtract mode (meta & 4 != 0), then place side redstone_wire powered by redstone_block -> output becomes 0!
    // (Vanilla `BlockCompressedPowered`: Redstone Block directly on a comparator side emits weak power only and does NOT power the side!)
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(0, 4, 1),
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();
    client
        .send(ClientPacket::ChatMessage(
            "/setblock 1 4 1 redstone_wire".to_string(),
        ))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage(
            "/setblock 2 4 1 redstone_block".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::BlockChange { pos, state_id }
                    if *pos == BlockPos::new(0, 4, 1) && (*state_id >> 4) == 149 && (*state_id & 4) != 0
            )
        })
        .is_some(),
        "Comparator in Subtract mode with strength-15 side input must drop to unpowered (149)"
    );

    // 2. Daylight Detector (151 <-> 178) reacting to time_of_day & right-click inversion!
    client
        .send(ClientPacket::ChatMessage("/time set noon".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/setblock 3 4 0 daylight_detector".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::BlockChange { pos, state_id }
                    if *pos == BlockPos::new(3, 4, 0) && (*state_id >> 4) == 151 && (*state_id & 0x0F) == 15
            )
        })
        .is_some(),
        "Daylight Detector must emit power 15 at noon"
    );
    client
        .send(ClientPacket::ChatMessage("/time set midnight".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::BlockChange { pos, state_id }
                    if *pos == BlockPos::new(3, 4, 0) && (*state_id >> 4) == 151 && (*state_id & 0x0F) == 0
            )
        })
        .is_some(),
        "Daylight Detector must emit power 0 at midnight"
    );
    // Right-click to invert to 178 -> emits power 15 at midnight!
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(3, 4, 0),
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::BlockChange { pos, state_id }
                    if *pos == BlockPos::new(3, 4, 0) && (*state_id >> 4) == 178 && (*state_id & 0x0F) == 15
            )
        })
        .is_some(),
        "Inverted Daylight Detector (178) must emit power 15 at midnight"
    );

    // 3. Note Block (25): Oak Planks below -> note.bass + S24 + S2A(23) on right-click & redstone rising edge!
    client
        .send(ClientPacket::ChatMessage("/setblock 5 3 0 oak_planks".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/setblock 5 4 0 noteblock".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(5, 4, 0) && (*state_id >> 4) == 25)
    })
    .expect("noteblock placed");
    client
        .send(ClientPacket::ChatMessage("/setblock 5 4 1 redstone_block".to_string()))
        .unwrap();
    let mut saw_note_action = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !saw_note_action {
        if let Some(pkt) = client.try_recv() {
            if let ServerPacket::BlockAction {
                pos,
                byte1: 4, // Wood -> note.bassattack (instrument 4)
                block_id: 25,
                ..
            } = pkt
                && pos == BlockPos::new(5, 4, 0)
            {
                saw_note_action = true;
            }
        }
    }
    assert!(
        saw_note_action,
        "Note Block above Wood must emit S24 BlockAction(inst=4, block_id=25) on rising-edge redstone"
    );

    // 4. Command Block (137): MC|AdvCdm sets command & rising-edge redstone executes it!
    client
        .send(ClientPacket::ChatMessage("/setblock 7 4 0 command_block".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(7, 4, 0) && (*state_id >> 4) == 137)
    })
    .expect("command block placed");
    let mut adv_data = Vec::new();
    adv_data.push(0u8); // mode 0 = Block
    adv_data.extend_from_slice(&7i32.to_be_bytes());
    adv_data.extend_from_slice(&4i32.to_be_bytes());
    adv_data.extend_from_slice(&0i32.to_be_bytes());
    let _ = write_string(&mut adv_data, "say WAVE5_CMDBLOCK_OK");
    adv_data.push(1u8); // track_output = true
    client
        .send(ClientPacket::CustomPayload {
            channel: "MC|AdvCdm".to_string(),
            data: adv_data,
        })
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::Chat { json, .. } if json.contains("Command set"))
    })
    .expect("command set ack");
    client
        .send(ClientPacket::ChatMessage("/setblock 7 4 1 redstone_block".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::Chat { json, .. } if json.contains("WAVE5_CMDBLOCK_OK"))
        })
        .is_some(),
        "Command Block must execute stored command on redstone rising edge"
    );

    // 5. Slime Block (165) Connected Piston Push & Sticky Pull (elevated above grass floor + Obsidian stop check)!
    // Sticky Piston (29, facing East meta=5) at (10,5,0), Slime (165) at (11,5,0), Gold Block (41) stuck on top at (11,6,0),
    // and Obsidian (49) underneath at (11,4,0) to verify Slime Block slides past immovable Obsidian!
    for cmd in [
        "/setblock 11 4 0 obsidian",
        "/setblock 10 5 0 sticky_piston 5",
        "/setblock 11 5 0 slime",
        "/setblock 11 6 0 gold_block",
        "/setblock 9 5 0 redstone_block",
    ] {
        client.send(ClientPacket::ChatMessage(cmd.to_string())).unwrap();
    }
    let mut slime_pushed = false;
    let mut gold_pushed = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !(slime_pushed && gold_pushed) {
        if let Some(ServerPacket::BlockChange { pos, state_id }) = client.try_recv() {
            if pos == BlockPos::new(12, 5, 0) && (state_id >> 4) == 165 {
                slime_pushed = true;
            }
            if pos == BlockPos::new(12, 6, 0) && (state_id >> 4) == 41 {
                gold_pushed = true;
            }
        }
    }
    assert!(slime_pushed, "Piston must push Slime Block from (11,5,0) to (12,5,0)");
    assert!(gold_pushed, "Slime Block must carry attached Gold Block from (11,6,0) to (12,6,0)");

    // Retract sticky piston -> pulls BOTH Slime Block and attached Gold Block back!
    client
        .send(ClientPacket::ChatMessage("/setblock 9 5 0 air".to_string()))
        .unwrap();
    let mut slime_pulled = false;
    let mut gold_pulled = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !(slime_pulled && gold_pulled) {
        if let Some(ServerPacket::BlockChange { pos, state_id }) = client.try_recv() {
            if pos == BlockPos::new(11, 5, 0) && (state_id >> 4) == 165 {
                slime_pulled = true;
            }
            if pos == BlockPos::new(11, 6, 0) && (state_id >> 4) == 41 {
                gold_pulled = true;
            }
        }
    }
    assert!(slime_pulled, "Sticky Piston must pull Slime Block back to (11,5,0)");
    assert!(gold_pulled, "Slime Block must pull attached Gold Block back to (11,6,0)");

    drop(client);
    handle.shutdown();
}

#[test]
fn wave6_s1_note_block_s29_broadcast_and_exact_instruments() {
    // Verify all updated instrument mappings
    for rock_bid in [52u16, 70, 120, 128, 139, 173] {
        assert_eq!(note_block_instrument(rock_bid), (1, "note.bd"), "bid {rock_bid} must be note.bd");
    }
    for wood_bid in [176u16, 177] {
        assert_eq!(note_block_instrument(wood_bid), (4, "note.bassattack"), "bid {wood_bid} must be note.bassattack");
    }
    assert_eq!(note_block_instrument(97), (0, "note.harp"), "Monster Egg (97) is Material.clay -> harp");
    assert_eq!(note_block_instrument(145), (0, "note.harp"), "Anvil (145) is Material.anvil -> harp");

    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p_near, rx_near) = make_wave8_player(1, 10, "Near", 0, 5.0, 5.0, 5.0);
    let (p_far, rx_far) = make_wave8_player(2, 11, "Far", 0, 80.0, 5.0, 5.0); // > 48 blocks
    players.insert(1, p_near);
    players.insert(2, p_far);

    let nb_pos = BlockPos::new(5, 5, 5);
    world.set_block_in_dim(0, BlockPos::new(5, 4, 5), 173 << 4); // Coal Block -> note.bd
    world.set_block_in_dim(0, nb_pos, 25 << 4);
    world.set_block_in_dim(0, BlockPos::new(5, 6, 5), block_states::AIR);
    world.note_pitches.insert((0, nb_pos), 12); // pitch = 2^0 = 1.0

    play_note_block(0, nb_pos, &mut world, &players);
    let mut near_s29 = false;
    let mut near_s24 = false;
    while let Ok(WriterCmd::Send(wp)) = rx_near.try_recv() {
        match ServerPacket::decode(wp.id, &wp.payload) {
            Ok(ServerPacket::SoundEffect {
                sound_name,
                volume,
                pitch,
                ..
            }) if sound_name == "note.bd"
                && (volume - 3.0).abs() < 0.01
                && (i32::from(pitch) - 63).abs() <= 1 =>
            {
                near_s29 = true;
            }
            Ok(ServerPacket::BlockAction {
                byte1: 1,
                byte2: 12,
                block_id: 25,
                ..
            }) => near_s24 = true,
            _ => {}
        }
    }
    let mut far_s29 = false;
    while let Ok(WriterCmd::Send(wp)) = rx_far.try_recv() {
        if matches!(
            ServerPacket::decode(wp.id, &wp.payload),
            Ok(ServerPacket::SoundEffect { .. })
        ) {
            far_s29 = true;
        }
    }
    assert!(near_s24, "Note block must send S24 BlockAction");
    assert!(near_s29, "Note block must emit S29 SoundEffect(note.bd, vol=3.0) to nearby players");
    assert!(!far_s29, "Note block S29 must be distance-culled beyond 48 blocks");
}

#[test]
fn wave9_s1_pistons_and_slime_blocks_vanilla_189_parity() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, _rx1) = make_wave8_player(1, 10, "P1", 0, 50.5, 4.0, 50.5);
    players.insert(1, p1);
    let mut next_eid = 200;

    // P0-1: Anvil (145) is immovable & Carpet (171) is pushable!
    assert!(is_piston_immovable(145 << 4), "Anvil (145) must be piston-immovable (P0-1)");
    assert!(!is_piston_destroyed_block(171), "Carpet (171) must be pushable, NOT destroyed (P0-1)");

    let pist_a = BlockPos::new(10, 4, 10);
    let anvil_p = BlockPos::new(11, 4, 10);
    let pwr_a = BlockPos::new(9, 4, 10);
    world.set_block(pist_a, (33 << 4) | 5); // East Piston
    world.set_block(anvil_p, 145 << 4);
    world.set_block(pwr_a, 152 << 4);
    propagate_redstone(pwr_a, &mut world, &players, &mut next_eid);
    assert_eq!(world.get_block(pist_a) & 8, 0, "Piston must NOT extend into Anvil (145)");
    assert_eq!(world.get_block(anvil_p) >> 4, 145, "Anvil must remain unmoved");

    let pist_c = BlockPos::new(10, 4, 14);
    let carpet_p = BlockPos::new(11, 4, 14);
    let carpet_dst = BlockPos::new(12, 4, 14);
    let pwr_c = BlockPos::new(9, 4, 14);
    world.set_block(pist_c, (33 << 4) | 5); // East Piston
    world.set_block(carpet_p, (171 << 4) | 14); // Red Carpet
    world.set_block(pwr_c, 152 << 4);
    propagate_redstone(pwr_c, &mut world, &players, &mut next_eid);
    for _ in 0..3 {
        tick_moving_pistons(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.get_block(carpet_dst),
        (171 << 4) | 14,
        "Piston must push Red Carpet (171:14) intact to destination (P0-1)"
    );

    // P0-2 & P0-3: Upward Slime Block Piston launches ALL entity types & preserves perpendicular momentum!
    let pist_s = BlockPos::new(20, 4, 10);
    let slime_p = BlockPos::new(20, 5, 10);
    let pwr_s = BlockPos::new(19, 4, 10);
    world.set_block(pist_s, (29 << 4) | 1); // Upward Sticky Piston
    world.set_block(slime_p, 165 << 4); // Slime Block at y=5 -> moves to y=6!

    // Spawn Primed TNT, Minecart, Boat, Falling Block, XP Orb, Arrow, and Mob on top of Slime Block (y=6.0)
    // with non-zero horizontal vx=0.3, vz=-0.2 to verify perpendicular velocity preservation!
    let tnt_eid = next_eid;
    next_eid += 1;
    world.primed_tnts.push(PrimedTnt {
        entity_id: tnt_eid,
        dimension: 0,
        x: 20.5,
        y: 6.05,
        z: 10.5,
        vx: 0.3,
        vy: 0.0,
        vz: -0.2,
        fuse: 80,
    });
    let mc_eid = spawn_server_vehicle(
        VehicleKind::Minecart,
        0,
        20.5,
        6.05,
        10.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    world.vehicles.last_mut().unwrap().vx = 0.25;
    world.vehicles.last_mut().unwrap().vz = -0.15;
    let fb_eid = next_eid;
    next_eid += 1;
    world.falling_blocks.push(ActiveFallingBlock {
        entity_id: fb_eid,
        dimension: 0,
        block_id: 12,
        meta: 0,
        x: 20.5,
        y: 6.05,
        z: 10.5,
        vx: 0.2,
        vy: 0.0,
        vz: 0.1,
        fall_distance: 0.0,
        fall_time: 1,
    });
    let xp_eid = next_eid;
    next_eid += 1;
    world.xp_orbs.push(XpOrb {
        entity_id: xp_eid,
        dimension: 0,
        x: 20.5,
        y: 6.05,
        z: 10.5,
        vx: 0.18,
        vy: 0.0,
        vz: -0.12,
        value: 5,
        age_ticks: 0,
    });
    let arr_eid = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: arr_eid,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 1,
        dimension: 0,
        x: 20.5,
        y: 6.05,
        z: 10.5,
        vx: 0.4,
        vy: 0.0,
        vz: 0.05,
        yaw: 0.0,
        pitch: 0.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 0,
        potion_damage: 0,
        bow_power: 0,
        bow_punch: 0,
        bow_flame: false,
        eye_target_x: 0.0,
        eye_target_y: 0.0,
        eye_target_z: 0.0,
        eye_drop_on_despawn: false,
        in_ground: false,
        stuck_block: None,
        can_pickup: true,
        ticks_in_ground: 0,
    });
    let cow_eid = spawn_server_mob(92, 20.5, 6.05, 10.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == cow_eid) {
        m.vx = 0.22;
        m.vz = -0.11;
    }

    world.set_block(pwr_s, 152 << 4);
    propagate_redstone(pwr_s, &mut world, &players, &mut next_eid);
    tick_moving_pistons(&mut world, &mut players, &mut next_eid);

    let tnt = world.primed_tnts.iter().find(|t| t.entity_id == tnt_eid).unwrap();
    assert!((tnt.vy - 1.0).abs() < 0.01, "Slime piston must launch Primed TNT upward vy=1.0 (got {})", tnt.vy);
    assert!((tnt.vx - 0.3).abs() < 0.01 && (tnt.vz - (-0.2)).abs() < 0.01, "Slime launch must preserve TNT vx/vz (P0-3)");

    let mc = world.vehicles.iter().find(|v| v.entity_id == mc_eid).unwrap();
    assert!((mc.vy - 1.0).abs() < 0.01, "Slime piston must launch Minecart upward vy=1.0 (got {})", mc.vy);
    assert!((mc.vx - 0.25).abs() < 0.01, "Slime launch must preserve Minecart vx");

    let fb = world.falling_blocks.iter().find(|f| f.entity_id == fb_eid).unwrap();
    assert!((fb.vy - 1.0).abs() < 0.01, "Slime piston must launch FallingBlock upward vy=1.0 (got {})", fb.vy);
    assert!((fb.vx - 0.2).abs() < 0.01, "Slime launch must preserve FallingBlock vx");

    let xp = world.xp_orbs.iter().find(|x| x.entity_id == xp_eid).unwrap();
    assert!((xp.vy - 1.0).abs() < 0.01, "Slime piston must launch XP Orb upward vy=1.0");
    assert!((xp.vx - 0.18).abs() < 0.01, "Slime launch must preserve XP Orb vx");

    let arr = world.projectiles.iter().find(|p| p.entity_id == arr_eid).unwrap();
    assert!((arr.vy - 1.0).abs() < 0.01, "Slime piston must launch Projectile upward vy=1.0");
    assert!((arr.vx - 0.4).abs() < 0.01, "Slime launch must preserve Projectile vx");

    let cow = world.mobs.iter().find(|m| m.entity_id == cow_eid).unwrap();
    assert!((cow.vy - 1.0).abs() < 0.01, "Slime piston must launch Mob upward vy=1.0");
    assert!((cow.vx - 0.22).abs() < 0.01, "Slime launch must preserve Mob vx");

    // P0-4: 1-tick Sticky Piston spit at `front2` notifies neighbors & powers adjacent Lamp immediately!
    let sp_pos = BlockPos::new(30, 4, 10);
    let sp_front = BlockPos::new(31, 4, 10);
    let sp_front2 = BlockPos::new(32, 4, 10);
    let lamp_pos = BlockPos::new(33, 4, 10);
    let pwr_sp = BlockPos::new(29, 4, 10);
    world.set_block(sp_pos, (29 << 4) | 5); // East Sticky Piston
    world.set_block(sp_front, 152 << 4); // Redstone Block to spit
    world.set_block(lamp_pos, 123 << 4); // Unlit Redstone Lamp next to front2
    // Power -> extends (places Block 36 at front2 with stored Redstone Block)
    world.set_block(pwr_sp, 152 << 4);
    propagate_redstone(pwr_sp, &mut world, &players, &mut next_eid);
    assert_eq!(world.get_block(sp_front2) >> 4, 36, "Extending sticky piston places Block 36 at front2");
    // Immediately unpower within 1 tick -> 1-tick spit finalizes Redstone Block at front2 & notifies neighbors!
    world.set_block(pwr_sp, block_states::AIR);
    propagate_redstone(pwr_sp, &mut world, &players, &mut next_eid);
    assert_eq!(world.get_block(sp_front2) >> 4, 152, "1-tick Sticky Piston must spit Redstone Block at front2");
    assert_eq!(
        world.get_block(lamp_pos) >> 4,
        124,
        "Spat Redstone Block at front2 must immediately propagate power to adjacent Redstone Lamp (P0-4)"
    );
}

#[test]
fn wave9_s1_redstone_components_and_hoppers_vanilla_189_parity() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, _rx1) = make_wave8_player(1, 10, "P1", 0, 5.5, 4.0, 5.5);
    players.insert(1, p1);
    let mut next_eid = 300;

    // P0-1: Redstone Torch `isSidePowered` eliminates double-solid-block weak conduction!
    let base_a = BlockPos::new(10, 4, 10);
    let torch_a = BlockPos::new(10, 5, 10);
    let rblk_a = BlockPos::new(11, 4, 10);
    world.set_block(base_a, 1 << 4);
    world.set_block(torch_a, (76 << 4) | 5);
    world.set_block(rblk_a, 152 << 4); // Weak-only Redstone Block next to solid Stone
    propagate_redstone(rblk_a, &mut world, &players, &mut next_eid);
    world.world_age += 4;
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(torch_a) >> 4,
        76,
        "Redstone Block beside Stone must NOT weakly turn off Torch on top of Stone (P0-1)"
    );
    // Contrast: Torch mounted DIRECTLY on Redstone Block (152) DOES turn off!
    let torch_direct = BlockPos::new(11, 5, 10);
    world.set_block(torch_direct, (76 << 4) | 5);
    propagate_redstone(torch_direct, &mut world, &players, &mut next_eid);
    world.world_age += 2;
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(torch_direct) >> 4,
        75,
        "Redstone Torch mounted directly on Redstone Block (152) MUST turn off (P0-1)"
    );

    // P0-2: Per-world non-locking Redstone Torch burnout!
    let bo_base = BlockPos::new(15, 4, 10);
    let bo_torch = BlockPos::new(15, 5, 10);
    let bo_lever = BlockPos::new(16, 4, 10);
    world.set_block(bo_base, 1 << 4);
    world.set_block(bo_torch, (76 << 4) | 5);
    for _ in 0..8 {
        world.set_block(bo_lever, (69 << 4) | 1 | 8);
        world.world_age += 2;
        evaluate_redstone_torch_in_dim(0, bo_torch, &mut world, &players);
        world.set_block(bo_lever, (69 << 4) | 1);
        world.world_age += 2;
        evaluate_redstone_torch_in_dim(0, bo_torch, &mut world, &players);
    }
    assert_eq!(
        world.get_block(bo_torch) >> 4,
        75,
        "Torch with 8 toggles in <60 ticks must burn out (stay 75)"
    );
    // Second independent ServerWorld at identical coordinates is unaffected (no global thread_local bleed!)
    let mut world2 = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    world2.world_age = world.world_age;
    world2.set_block(bo_base, 1 << 4);
    world2.set_block(bo_torch, (75 << 4) | 5);
    world2.set_block(bo_lever, (69 << 4) | 1);
    evaluate_redstone_torch_in_dim(0, bo_torch, &mut world2, &players);
    assert_eq!(
        world2.get_block(bo_torch) >> 4,
        76,
        "Burnout must be per-world (ServerWorld 2 unaffected at identical pos) (P0-2)"
    );
    // Non-locking: after 61 ticks (well below old 160-tick hard lock!), neighbor update re-ignites immediately!
    world.world_age += 61;
    evaluate_redstone_torch_in_dim(0, bo_torch, &mut world, &players);
    assert_eq!(
        world.get_block(bo_torch) >> 4,
        76,
        "Burned-out torch must re-ignite after 61 ticks on update without 160-tick hard lockout (P0-2)"
    );

    // P0-3: Comparator reads Command Block (137) & Detector Rail (28) (ChestMinecart & CommandBlockMinecart)
    let cmd_pos = BlockPos::new(20, 4, 10);
    world.set_block(cmd_pos, 137 << 4);
    world.command_block_meta.entry((0, cmd_pos)).or_default().0 = 7;
    assert_eq!(
        compute_container_redstone_level(0, cmd_pos, &mut world),
        Some(7),
        "Comparator must read Command Block success_count (P0-3)"
    );
    world.command_block_meta.entry((0, cmd_pos)).or_default().0 = 25;
    assert_eq!(
        compute_container_redstone_level(0, cmd_pos, &mut world),
        Some(15),
        "Command Block comparator signal must clamp to 15"
    );

    let dr_pos = BlockPos::new(22, 4, 10);
    world.set_block(dr_pos, (28 << 4) | 8); // Powered Detector Rail
    let cm_eid = spawn_server_vehicle(
        VehicleKind::ChestMinecart,
        0,
        22.5,
        4.2,
        10.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    world
        .vehicles
        .iter_mut()
        .find(|v| v.entity_id == cm_eid)
        .unwrap()
        .inventory[0] = Some(ItemStack::new(1, 64, 0));
    assert_eq!(
        compute_container_redstone_level(0, dr_pos, &mut world),
        Some(1),
        "Comparator must read ChestMinecart on Detector Rail (P0-3)"
    );
    world.vehicles.retain(|v| v.entity_id != cm_eid);
    let cb_eid = spawn_server_vehicle(
        VehicleKind::CommandBlockMinecart,
        0,
        22.5,
        4.2,
        10.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    world.vehicle_extra.entry(cb_eid).or_default().command_block_success_count = 5;
    assert_eq!(
        compute_container_redstone_level(0, dr_pos, &mut world),
        Some(5),
        "Comparator must read CommandBlockMinecart success_count on Detector Rail (P0-3)"
    );

    // P0-4: Daylight Sensor (151/178) 0.2F compression + weather skylight_subtracted + real chunk sky_light nibble!
    let ds_open = BlockPos::new(30, 4, 10);
    let ds_shade = BlockPos::new(34, 4, 10);
    let ds_inv = BlockPos::new(38, 4, 10);
    world.set_block(ds_open, 151 << 4);
    world.set_block(ds_shade, 151 << 4);
    world.set_block(BlockPos::new(34, 6, 10), 1 << 4); // Single stone block overhead -> horizontal skylight = 14!
    world.set_block(ds_inv, 178 << 4);
    world.time_of_day = 6000; // Noon
    world.weather = WeatherKind::Clear;
    tick_daylight_detectors(&mut world, &players, &mut next_eid);
    let noon_open = world.get_block(ds_open) & 0x0F;
    let noon_shade = world.get_block(ds_shade) & 0x0F;
    assert_eq!(noon_open, 15, "Open Daylight Sensor at noon must output 15");
    assert!(
        noon_shade >= 13,
        "Daylight Sensor under a single stone block outdoors must use real diffused chunk sky_light (~14), got {noon_shade} (P0-4)"
    );
    // Rain lowers skylight_subtracted -> output decreases at noon
    world.weather = WeatherKind::Rain;
    tick_daylight_detectors(&mut world, &players, &mut next_eid);
    let rain_open = world.get_block(ds_open) & 0x0F;
    assert!(
        rain_open < noon_open,
        "Rain must reduce Daylight Sensor output via world_skylight_subtracted (clear={noon_open}, rain={rain_open}) (P0-4)"
    );
    // Night -> inverted sensor (178) outputs strong power!
    world.weather = WeatherKind::Clear;
    world.time_of_day = 18000;
    tick_daylight_detectors(&mut world, &players, &mut next_eid);
    let night_open = world.get_block(ds_open) & 0x0F;
    let night_inv = world.get_block(ds_inv) & 0x0F;
    assert_eq!(night_open, 0);
    assert_eq!(night_inv, 15, "Inverted Daylight Sensor (178) must output 15 at midnight (P0-4)");

    // P0-5 & P0-6: Hopper extracts Water Bucket (326) from Furnace slot 1 & loops ALL dropped items in suction AABB!
    let f_pos = BlockPos::new(40, 5, 10);
    let h_below = BlockPos::new(40, 4, 10);
    world.set_block(f_pos, (61 << 4) | 2);
    world.set_block(h_below, 154 << 4);
    world.get_or_init_tile_inventory_in_dim(0, f_pos, 3)[1] = Some(ItemStack::new(326, 1, 0)); // Water Bucket
    tick_hoppers(&mut world, &players);
    assert_eq!(
        world.get_or_init_tile_inventory_in_dim(0, h_below, 5)[0]
            .as_ref()
            .map(|s| s.item_id),
        Some(326),
        "Hopper below Furnace must extract Water Bucket (326) from fuel slot 1 (P0-5)"
    );

    // Filter Hopper: all 5 slots pre-filled with Iron Ingots (265); Dirt dropped FIRST, Iron Ingot SECOND -> sucks Iron Ingot!
    let h_filt = BlockPos::new(44, 4, 10);
    world.set_block(h_filt, 154 << 4);
    {
        let inv = world.get_or_init_tile_inventory_in_dim(0, h_filt, 5);
        for slot in inv.iter_mut() {
            *slot = Some(ItemStack::new(265, 1, 0));
        }
    }
    world.dropped_items.clear();
    spawn_dropped_item_at_in_dim(0, 44.5, 5.2, 10.5, ItemStack::new(3, 1, 0), 0, &mut world, &players, &mut next_eid);
    spawn_dropped_item_at_in_dim(0, 44.5, 5.2, 10.5, ItemStack::new(265, 1, 0), 0, &mut world, &players, &mut next_eid);
    tick_hoppers(&mut world, &players);
    assert_eq!(
        world.get_or_init_tile_inventory_in_dim(0, h_filt, 5)[0]
            .as_ref()
            .map(|s| s.count),
        Some(2),
        "Filter Hopper must skip non-matching Dirt and suck matching Iron Ingot behind it (P0-6)"
    );
    assert_eq!(world.dropped_items.len(), 1);
    assert_eq!(world.dropped_items[0].stack.item_id, 3);

    // P1: Blocked Chest (solid block or sitting Ocelot above) returns 0 to Comparator & blocks Hopper!
    let ch_pos = BlockPos::new(48, 5, 10);
    let h_ch = BlockPos::new(48, 4, 10);
    world.set_block(ch_pos, (54 << 4) | 2);
    world.set_block(h_ch, 154 << 4);
    world.get_or_init_tile_inventory_in_dim(0, ch_pos, 27)[0] = Some(ItemStack::new(1, 64, 0));
    world.set_block(BlockPos::new(48, 6, 10), 1 << 4); // Solid Stone blocking chest
    assert_eq!(
        compute_container_redstone_level(0, ch_pos, &mut world),
        Some(0),
        "Blocked Chest (solid block above) must return 0 to Comparator (P1)"
    );
    tick_hoppers(&mut world, &players);
    assert!(
        world.get_or_init_tile_inventory_in_dim(0, h_ch, 5)[0].is_none(),
        "Blocked Chest must prevent Hopper from pulling items (P1)"
    );
    // Remove stone, place sitting Ocelot on chest -> STILL blocked!
    world.set_block(BlockPos::new(48, 6, 10), block_states::AIR);
    let cat_eid = spawn_server_mob(98, 48.5, 6.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == cat_eid) {
        m.tamed = true;
        m.sitting = true;
    }
    assert_eq!(
        compute_container_redstone_level(0, ch_pos, &mut world),
        Some(0),
        "Chest with sitting Ocelot on top must return 0 to Comparator (P1)"
    );

    // P1: Repeater side-locking on powered `149` Comparator (`meta & 8 != 0`)
    let rep_pos = BlockPos::new(55, 4, 10);
    let cmp_side = BlockPos::new(56, 4, 10); // East (+X, side=3) of South/North repeater, input facing East (meta&3 == 3) -> outputs West into rep_pos!
    world.set_block(rep_pos, 93 << 4); // Repeater (meta=0, input South, outputs North)
    world.set_block(cmp_side, (149 << 4) | 3 | 8); // Powered Comparator (149 with bit 8) outputting West into Repeater
    assert!(
        valkyria_world::wave6_mechanics::is_repeater_locked(rep_pos, 0, |p| world.get_block(p)),
        "Repeater must be side-locked by powered 149 Comparator (P1)"
    );
}

#[test]
fn pass12_redstone_rails_falling_tnt_and_fire_1to1() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx) = make_wave8_player(1, 100, "Steve", 0, 20.5, 10.0, 20.5);
    players.insert(1, p1);
    let mut next_eid = 200;

    // Solid stone platform at y=9
    for x in 0..=60 {
        for z in 0..=40 {
            world.set_block(BlockPos::new(x, 9, z), 1 << 4);
        }
    }

    // 1. `BlockRail.java:19-23`: Normal Rail (66) T-junction switches direction on Redstone power!
    let tj = BlockPos::new(10, 10, 10);
    world.set_block(BlockPos::new(10, 10, 9), 66 << 4);  // North
    world.set_block(BlockPos::new(10, 10, 11), 66 << 4); // South
    world.set_block(BlockPos::new(11, 10, 10), (66 << 4) | 1); // East
    world.set_block(tj, (66 << 4) | 6); // Initially SOUTH_EAST (6)
    update_rail_placement_in_dim(0, tj, &mut world, &players);
    let unpowered_shape = world.get_block(tj) & 0x0F;
    // Power T-junction from West via Redstone Block (152) at (9, 10, 10)
    world.set_block(BlockPos::new(9, 10, 10), 152 << 4);
    propagate_redstone_in_dim(0, BlockPos::new(9, 10, 10), &mut world, &players, &mut next_eid);
    let powered_shape = world.get_block(tj) & 0x0F;
    assert_ne!(
        unpowered_shape, powered_shape,
        "Redstone power must switch a 3-neighbor T-junction Rail (66) (`BlockRail.java:19-23`)"
    );
    // Unpower T-junction -> must flip back!
    world.set_block(BlockPos::new(9, 10, 10), block_states::AIR);
    propagate_redstone_in_dim(0, BlockPos::new(9, 10, 10), &mut world, &players, &mut next_eid);
    assert_eq!(
        world.get_block(tj) & 0x0F,
        unpowered_shape,
        "Removing Redstone power must flip T-junction Rail (66) back"
    );

    // 2. `BlockRailBase.java:113-118`: Ascending rail pops when ascending-side block is removed!
    let asc_pos = BlockPos::new(20, 10, 10);
    let side_pos = BlockPos::new(21, 10, 10);
    world.set_block(side_pos, 1 << 4);
    world.set_block(asc_pos, (66 << 4) | 2); // ASCENDING_EAST (+X)
    assert!(
        can_block_stay_in_dim(0, asc_pos, (66 << 4) | 2, &mut world),
        "Ascending-east rail must stay while +X solid top block exists"
    );
    world.set_block(side_pos, block_states::AIR);
    on_block_changed_in_dim(0, side_pos, &mut world, &players, &mut next_eid);
    assert_eq!(
        world.get_block(asc_pos),
        block_states::AIR,
        "Removing +X support block of ASCENDING_EAST rail must pop the rail (`BlockRailBase.java:113-118`)"
    );

    // 3. `BlockRailDetector.java:118-121, 149-152`: exact AABB + immediate power on placement under Minecart!
    let det_pos = BlockPos::new(25, 10, 10);
    // Cart floating at y=11.2 (above y+0.8) must NOT trigger detector rail at y=10
    let high_cart = spawn_server_vehicle(
        VehicleKind::Minecart,
        0,
        25.5,
        11.2,
        10.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    assert!(
        !detector_rail_has_minecart(0, det_pos, &world),
        "Minecart at y=11.2 must NOT intersect detector rail box [10.0..10.8]"
    );
    world.vehicles.retain(|v| v.entity_id != high_cart);
    // Cart sitting on (25.5, 10.06, 10.5) MUST immediately power a newly placed Detector Rail!
    let _low_cart = spawn_server_vehicle(
        VehicleKind::Minecart,
        0,
        25.5,
        10.06,
        10.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 25.5;
        p.y = 10.0;
        p.z = 12.5;
        p.inventory[36] = Some(ItemStack::new(28, 1, 0));
        p.held_slot = 0;
    }
    handle_block_placement(
        1,
        BlockPos::new(25, 9, 10),
        1,
        None,
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    let det_st = world.get_block(det_pos);
    assert_eq!(det_st >> 4, 28);
    assert_ne!(
        det_st & 8,
        0,
        "Placing Detector Rail under existing Minecart must power it immediately (`BlockRailDetector.java:118-121`)"
    );

    // 4. `EntityFallingBlock.java:97`: Falling block landing inside Moving Piston (36) stays alive!
    world.falling_blocks.clear();
    let mp_pos = BlockPos::new(30, 10, 10);
    world.set_block(mp_pos, 36 << 4);
    world.falling_blocks.push(ActiveFallingBlock {
        entity_id: next_eid,
        dimension: 0,
        block_id: 12,
        meta: 0,
        x: 30.5,
        y: 10.6,
        z: 10.5,
        vx: 0.2,
        vy: -0.2,
        vz: 0.0,
        fall_distance: 2.0,
        fall_time: 5,
    });
    next_eid += 1;
    tick_falling_blocks(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.falling_blocks.len(),
        1,
        "FallingBlock on Moving Piston (36) must stay alive instead of breaking (`EntityFallingBlock.java:97`)"
    );
    assert!(world.falling_blocks[0].vy > 0.0, "FallingBlock on Block 36 must bounce with vy *= -0.5");

    // 5. `EntityFallingBlock.java:129-135`: fallTime > 100 at y < 1 drops item; y < -64 kills silently!
    world.falling_blocks.clear();
    world.dropped_items.clear();
    world.falling_blocks.push(ActiveFallingBlock {
        entity_id: next_eid,
        dimension: 0,
        block_id: 12,
        meta: 1, // Red Sand
        x: 32.5,
        y: 0.5,
        z: 10.5,
        vx: 0.0,
        vy: -0.04,
        vz: 0.0,
        fall_distance: 5.0,
        fall_time: 100, // becomes 101 -> drops item!
    });
    next_eid += 1;
    tick_falling_blocks(&mut world, &mut players, &mut next_eid);
    assert!(world.falling_blocks.is_empty());
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 12 && d.stack.damage == 1),
        "FallingBlock with fallTime > 100 at y < 1 must drop its item (`EntityFallingBlock.java:129-135`)"
    );

    // 6. `EntityFallingBlock.java:141-163`: Upward-launched Anvil tracks true apex-to-land fall_distance!
    world.falling_blocks.clear();
    let victim = spawn_server_mob(92, 35.5, 10.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let hp_before = world.mobs.iter().find(|m| m.entity_id == victim).unwrap().hp;
    world.falling_blocks.push(ActiveFallingBlock {
        entity_id: next_eid,
        dimension: 0,
        block_id: 145,
        meta: 0,
        x: 35.5,
        y: 10.1,
        z: 10.5,
        vx: 0.0,
        vy: 0.75, // Slime launch upward from y=10.1 -> rises ~6 blocks, then falls ~6 blocks onto cow at y=10!
        vz: 0.0,
        fall_distance: 0.0,
        fall_time: 0,
    });
    next_eid += 1;
    for _ in 0..80 {
        if world.falling_blocks.is_empty() {
            break;
        }
        tick_falling_blocks(&mut world, &mut players, &mut next_eid);
    }
    let hp_after = world
        .mobs
        .iter()
        .find(|m| m.entity_id == victim)
        .map(|m| m.hp)
        .unwrap_or(0.0);
    assert!(
        hp_after < hp_before,
        "Anvil launched upward from ground level must deal apex-to-ground fall damage (before={hp_before}, after={hp_after})"
    );

    // 7. `BlockTNT.java:47-53`: Chain-ignited TNT must NOT emit `game.tnt.primed`, while redstone-ignited TNT notifies neighbors!
    while rx.try_recv().is_ok() {}
    let chain_tnt_pos = BlockPos::new(40, 10, 10);
    world.set_block(chain_tnt_pos, 46 << 4);
    trigger_explosion_in_dim(0, 41.5, 10.5, 10.5, 4.0, true, &mut world, &mut players, &mut next_eid);
    let mut saw_tnt_primed_sound = false;
    while let Ok(WriterCmd::Send(pkt)) = rx.try_recv() {
        if pkt.id == 0x29
            && pkt
                .payload
                .windows(b"game.tnt.primed".len())
                .any(|w| w == b"game.tnt.primed")
        {
            saw_tnt_primed_sound = true;
        }
    }
    assert!(
        !saw_tnt_primed_sound,
        "Explosion chain-ignited TNT must NOT play game.tnt.primed (`BlockTNT.java:47-53`)"
    );

    // Redstone-ignited TNT with a Torch on top must pop the Torch via neighbor update!
    let rtnt = BlockPos::new(45, 10, 10);
    let torch_above = BlockPos::new(45, 11, 10);
    world.set_block(rtnt, 46 << 4);
    world.set_block(torch_above, (50 << 4) | 5);
    world.set_block(BlockPos::new(44, 10, 10), 152 << 4);
    propagate_redstone_in_dim(0, BlockPos::new(44, 10, 10), &mut world, &players, &mut next_eid);
    assert_eq!(world.get_block(rtnt), block_states::AIR);
    assert_eq!(
        world.get_block(torch_above),
        block_states::AIR,
        "Torch resting on redstone-ignited TNT must pop immediately via neighbor notification"
    );

    // 8. `BlockRedstoneDiode.java:46`: Repeater 1-tick pulse turn-off uses priority -1!
    world.scheduled_updates.clear();
    let rep_pos = BlockPos::new(50, 10, 10);
    world.set_block(rep_pos, 93 << 4); // unpowered 1-tick repeater facing North
    world.scheduled_updates.push(ScheduledBlockUpdate {
        due_tick: world.world_age,
        priority: -1,
        dimension: 0,
        pos: rep_pos,
        expected_block_id: 93,
        new_state: 94 << 4,
        click_sound: false,
    });
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(rep_pos) >> 4, 94, "Repeater must pulse ON");
    let turn_off = world
        .scheduled_updates
        .iter()
        .find(|u| u.pos == rep_pos && u.expected_block_id == 94)
        .expect("Repeater must schedule turn-off update");
    assert_eq!(
        turn_off.priority, -1,
        "Repeater pulse turn-off update must use vanilla priority -1 (`BlockRedstoneDiode.java:46`)"
    );
}

fn redstone_fixture() -> ServerWorld {
    ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            seed: 189,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    )
}

#[test]
fn redstone_wire_branch_carries_power_without_emitting_to_its_arms() {
    let mut world = redstone_fixture();
    let mut players = HashMap::new();
    let mut eid = 1;
    let at = |x, z| BlockPos::new(x, 4, z);
    world.set_block(at(2, 8), (69 << 4) | 5);
    for x in 3..=6 {
        world.set_block(at(x, 8), 55 << 4);
    }
    world.set_block(at(4, 7), 55 << 4);
    world.set_block(at(4, 9), 55 << 4);
    world.set_block(at(7, 8), 123 << 4);
    assert!(try_activate_block(
        1,
        at(2, 8),
        &mut world,
        &mut players,
        &mut eid
    ));
    let center = at(4, 8);
    assert_eq!(world.get_block(center) & 15, 14);
    for neighbor in [at(3, 8), at(5, 8), at(4, 7), at(4, 9)] {
        assert_eq!(
            get_redstone_power_in_dim(0, center, neighbor, false, &mut world),
            0
        );
        assert_eq!(
            block_strong_power_toward_in_dim(0, center, neighbor, false, &mut world),
            0
        );
    }
    assert_eq!(
        get_redstone_power_in_dim(0, center, BlockPos::new(4, 3, 8), false, &mut world),
        14
    );
    assert_eq!(
        get_redstone_power_in_dim(0, at(6, 8), at(5, 8), false, &mut world),
        0
    );
    assert_eq!(
        get_redstone_power_in_dim(0, at(6, 8), at(7, 8), false, &mut world),
        12
    );
    assert_eq!(world.get_block(at(7, 8)) >> 4, 124);
}

#[test]
fn redstone_lamp_rechecks_power_on_original_due_tick() {
    // First pulse covers [0,2), then a second starts at t3. The original
    // t6 check still runs and samples whatever power is present then.
    for (second_end, expected_dark) in [(4, 6), (7, 11)] {
        let mut world = redstone_fixture();
        let mut players = HashMap::new();
        let mut eid = 1;
        let lever = BlockPos::new(2, 4, 8);
        let lamp = BlockPos::new(7, 4, 8);
        world.set_block(lever, (69 << 4) | 5);
        for x in 3..=6 {
            world.set_block(BlockPos::new(x, 4, 8), 55 << 4);
        }
        world.set_block(lamp, 123 << 4);
        assert!(try_activate_block(
            1,
            lever,
            &mut world,
            &mut players,
            &mut eid
        ));
        for tick in 1..=12 {
            world.world_age = tick;
            tick_scheduled_updates(&mut world, &mut players, &mut eid);
            if [2, 3, second_end].contains(&tick) {
                assert!(try_activate_block(
                    1,
                    lever,
                    &mut world,
                    &mut players,
                    &mut eid
                ));
            }
            assert_eq!(
                world.get_block(lamp) >> 4 == 124,
                tick < expected_dark,
                "tick {tick}, pulse ending {second_end}"
            );
        }
    }
}

#[test]
fn redstone_comparator_remembers_rear_signal_without_leaking_it() {
    let mut world = redstone_fixture();
    let players = HashMap::new();
    let center = BlockPos::new(8, 4, 8);
    let front = BlockPos::new(8, 4, 7);
    let back = BlockPos::new(8, 4, 9);
    let lateral = BlockPos::new(9, 4, 8);
    for subtract in [false, true] {
        world.set_block(center, (149 << 4) | if subtract { 4 } else { 0 });
        for rear in 0..=15u16 {
            world.set_block(back, (147 << 4) | rear);
            for side in 0..=15u16 {
                world.set_block(lateral, (55 << 4) | side);
                evaluate_comparator_in_dim(0, center, &mut world, &players);
                let stored = if subtract {
                    rear.saturating_sub(side)
                } else {
                    rear
                } as u8;
                let output = if rear >= side { stored } else { 0 };
                assert_eq!(world.comparator_outputs[&(0, center)], stored);
                assert_eq!(world.get_block(center) >> 4, 149);
                assert_eq!(
                    get_redstone_power_in_dim(0, center, front, false, &mut world),
                    output
                );
                assert_eq!(
                    block_strong_power_toward_in_dim(0, center, front, false, &mut world),
                    output
                );
                assert_eq!(
                    get_redstone_power_in_dim(0, center, back, false, &mut world),
                    0
                );
            }
        }
    }
}

#[test]
fn redstone_comparators_load_legacy_and_vanilla_mca_states() {
    // Exercise the real region codec using a private, freshly created chunk.
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("valkyria_comparators_{nonce}"));
    std::fs::create_dir(&dir).unwrap();
    let mut world = redstone_fixture();
    world.save_dir = Some(dir.clone());
    let fixtures = [
        (2, 150 << 4, 7, 7),
        (5, (150 << 4) | 8, 9, 9),
        (8, (149 << 4) | 8, 11, 11),
        (11, 149 << 4, 12, 0),
    ];
    for (x, state, stored, _) in fixtures {
        let pos = BlockPos::new(x, 4, 8);
        world.set_block(pos, state);
        world.comparator_outputs.insert((0, pos), stored);
    }
    save_world_state(&mut world, &HashMap::new(), None);
    let (chunk, tiles, _, _) =
        load_chunk_from_save_dir_in_dim(&dir, 0, 0, 0).expect("saved comparator chunk");
    std::fs::remove_dir_all(&dir).unwrap();
    let mut loaded = redstone_fixture();
    loaded.chunks.insert((0, 0), chunk);
    loaded.import_mca_tile_entities(0, &tiles);
    for (x, state, stored, expected) in fixtures {
        let pos = BlockPos::new(x, 4, 8);
        let dest = BlockPos::new(x, 4, 7);
        assert_eq!(loaded.get_block(pos), state);
        assert_eq!(loaded.comparator_outputs[&(0, pos)], stored);
        assert_eq!(
            get_redstone_power_in_dim(0, pos, dest, false, &mut loaded),
            expected
        );
        assert_eq!(
            block_strong_power_toward_in_dim(0, pos, dest, false, &mut loaded),
            expected
        );
    }
}
