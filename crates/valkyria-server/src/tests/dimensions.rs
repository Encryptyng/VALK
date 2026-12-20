use super::*;

#[test]
fn wave4_nether_and_end_portals_plus_eye_of_ender() {
    let cfg = IntegratedServerConfig {
        world_name: "Wave4Portals".to_string(),
        gamemode: 1,
        superflat: false,
        allow_cheats: true,
        view_distance: 2,
        ..Default::default()
    };
    let handle = IntegratedServer::start_with_provider(cfg, Arc::new(SuperflatChunkProvider))
        .expect("start server");
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Explorer")
            .expect("connect");
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08 initial pos");

    // 1. Eye of Ender in air -> S0E SpawnObject(obj_type = 72)
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-1, -1, -1),
            face: -1,
            held_item: Some(ItemStack::new(381, 1, 0)),
            cursor_x: 0,
            cursor_y: 0,
            cursor_z: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SpawnObject { obj_type: 72, .. }
        ))
        .is_some(),
        "Eye of Ender in air must launch floating Eye (`S0E obj_type=72`)"
    );

    // 2. Build 4x5 Obsidian frame at z=3, x=0..=3, y=4..=8 and ignite with Flint & Steel!
    for x in 0..=3 {
        client
            .send(ClientPacket::ChatMessage(format!("/setblock {x} 4 3 obsidian")))
            .unwrap();
        client
            .send(ClientPacket::ChatMessage(format!("/setblock {x} 8 3 obsidian")))
            .unwrap();
    }
    for y in 5..=7 {
        client
            .send(ClientPacket::ChatMessage(format!("/setblock 0 {y} 3 obsidian")))
            .unwrap();
        client
            .send(ClientPacket::ChatMessage(format!("/setblock 1 {y} 3 air")))
            .unwrap();
        client
            .send(ClientPacket::ChatMessage(format!("/setblock 2 {y} 3 air")))
            .unwrap();
        client
            .send(ClientPacket::ChatMessage(format!("/setblock 3 {y} 3 obsidian")))
            .unwrap();
    }
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(3, 7, 3) && (*state_id >> 4) == 49)
    })
    .expect("obsidian frame built");

    // Ignite bottom obsidian (1, 4, 3) top face with Flint & Steel (259)
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(1, 4, 3),
            face: 1,
            held_item: Some(ItemStack::new(259, 1, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id }
                if *pos == BlockPos::new(1, 5, 3) && (*state_id >> 4) == 90
        ))
        .is_some(),
        "Flint & Steel inside Obsidian frame must fill interior with Nether Portal (90)"
    );

    // Step into Nether Portal (1.5, 5.0, 3.5) -> S07 Respawn(dim = -1) + S08!
    client
        .send(ClientPacket::PlayerPosition {
            x: 1.5,
            y: 5.0,
            z: 3.5,
            on_ground: true,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::Respawn { dimension: -1, .. }
        ))
        .is_some(),
        "Stepping into Nether Portal must send S07 Respawn(dimension=-1)"
    );
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("Nether S08 PlayerPosLook");

    // 3. Bed explosion in Nether (`power = 5.0`)!
    // Place bed near player in Nether
    client
        .send(ClientPacket::ChatMessage("/setblock 0 40 2 bed 0".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/setblock 0 40 3 bed 8".to_string()))
        .unwrap();
    client
        .send(ClientPacket::PlayerPosition {
            x: 0.5,
            y: 40.0,
            z: 0.5,
            on_ground: true,
        })
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(0, 40, 3) && (*state_id >> 4) == 26)
    })
    .expect("bed placed in Nether");
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(0, 40, 2),
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::Explosion { radius, .. } if (*radius - 5.0).abs() < 0.01
        ))
        .is_some(),
        "Right-clicking Bed in Nether must explode with power 5.0"
    );

    // 4. Build 5x5 ring of 12 End Portal Frames (11 pre-filled meta=4, 1 empty meta=0) and insert final Eye of Ender!
    let ring = [
        (-1, -2),
        (0, -2),
        (1, -2),
        (-1, 2),
        (0, 2),
        (1, 2),
        (-2, -1),
        (-2, 0),
        (-2, 1),
        (2, -1),
        (2, 0),
        (2, 1),
    ];
    for (i, &(ox, oz)) in ring.iter().enumerate() {
        let meta = if i == 11 { 0 } else { 4 };
        client
            .send(ClientPacket::ChatMessage(format!(
                "/setblock {} 40 {} end_portal_frame {meta}",
                ox, oz
            )))
            .unwrap();
    }
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(2, 40, 1) && (*state_id >> 4) == 120)
    })
    .expect("end portal ring placed");
    // Insert 12th Eye of Ender at (2, 40, 1)
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(2, 40, 1),
            face: 1,
            held_item: Some(ItemStack::new(381, 1, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id }
                if *pos == BlockPos::new(0, 40, 0) && (*state_id >> 4) == 119
        ))
        .is_some(),
        "Completing 12 End Portal Frames must fill 3x3 interior with End Portal (119)"
    );

    // Wait for portal cooldown to clear (or reconnect/test teleport via direct call),
    // let's connect a fresh client directly onto an End Portal in Overworld so no 4s cooldown wait!
    let (client2, _login2) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "EndWalker")
            .expect("connect2");
    let _ = recv_matching(&client2, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("client2 S08");
    client2
        .send(ClientPacket::ChatMessage(
            "/setblock 0 4 2 end_portal".to_string(),
        ))
        .unwrap();
    let _ = recv_matching(&client2, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(0, 4, 2) && (*state_id >> 4) == 119)
    })
    .expect("end portal placed");
    client2
        .send(ClientPacket::PlayerPosition {
            x: 0.5,
            y: 4.0,
            z: 2.5,
            on_ground: true,
        })
        .unwrap();
    assert!(
        recv_matching(&client2, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::Respawn { dimension: 1, .. }
        ))
        .is_some(),
        "Stepping into End Portal (119) must send S07 Respawn(dimension=1)"
    );
    assert!(
        recv_matching(&client2, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::PlayerPosLook { x, y, z, .. }
                if (*x - 100.5).abs() < 0.5 && (*y - 49.0).abs() < 0.5 && (*z - 0.5).abs() < 0.5
        ))
        .is_some(),
        "Entering The End must land on obsidian platform (100, 49, 0)"
    );

    drop(client2);
    drop(client);
    handle.shutdown();
}

#[test]
fn wave8_p0_dimensions_respawn_persistence_and_nether_portals() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "valkyria_wave8_persist_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);

    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            world_name: "Wave8Persist".to_string(),
            allow_cheats: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(tmp_dir.clone()),
    );
    world.hardcore = true;
    world.bonus_chest = true;

    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 10, "Explorer", -1, 10.5, 64.0, 10.5);
    p1.ender_chest[0] = Some(ItemStack::new(264, 5, 0));
    p1.spawn_point = Some(BlockPos::new(30, 5, 30));
    p1.spawn_forced = true;
    players.insert(1, p1);

    // [K-P0-5] Placing a block in Nether (-1) MUST NOT modify Overworld (0) at the same coords!
    let pos = BlockPos::new(10, 64, 10);
    world.set_block_in_dim(0, pos, 1 << 4);  // Overworld Stone
    world.set_block_in_dim(-1, pos, 87 << 4); // Nether Netherrack
    world.set_block_in_dim(1, pos, 121 << 4); // End Stone
    // Same BlockPos chests in Overworld vs Nether must NOT collide!
    world.get_or_init_tile_inventory_in_dim(0, pos, 27)[0] = Some(ItemStack::new(265, 1, 0));
    world.get_or_init_tile_inventory_in_dim(-1, pos, 27)[0] = Some(ItemStack::new(266, 2, 0));
    assert_eq!(world.get_block_in_dim(0, pos) >> 4, 1);
    assert_eq!(world.get_block_in_dim(-1, pos) >> 4, 87);
    assert_eq!(world.get_block_in_dim(1, pos) >> 4, 121);
    assert_eq!(world.tile_inventories[&(0, pos)][0].as_ref().map(|s| s.item_id), Some(265));
    assert_eq!(world.tile_inventories[&(-1, pos)][0].as_ref().map(|s| s.item_id), Some(266));

    // [K-P0-6] `/tp` in Nether sends chunk data with has_sky=false (not dim 0 sky!)
    while rx1.try_recv().is_ok() {}
    teleport_player_to(1, 40.5, 64.0, 40.5, None, None, &mut world, &mut players);
    let mut saw_nether_chunk = false;
    while let Ok(cmd) = rx1.try_recv() {
        if let WriterCmd::Send(pkt) = cmd {
            if pkt.id == 0x21 {
                saw_nether_chunk = true;
            } else if pkt.id == 0x26 {
                if let Ok(ServerPacket::MapChunkBulk { has_sky, chunks }) =
                    ServerPacket::decode(pkt.id, &pkt.payload)
                {
                    assert!(!has_sky, "Nether S26 MapChunkBulk must set has_sky=false");
                    assert!(!chunks.is_empty());
                    saw_nether_chunk = true;
                }
            }
        }
    }
    assert!(saw_nether_chunk, "/tp in Nether must stream chunks from dim -1 (K-P0-6)");

    // [K-P0-9..12] Save & reload all 3 dimensions + TileEntities + level.dat generatorName="flat" + Data.Player!
    save_world_state(&mut world, &players, None);
    let gz_bytes = std::fs::read(tmp_dir.join("level.dat")).expect("level.dat written");
    let root_nbt = read_gzip_nbt(gz_bytes.as_slice()).expect("valid gzipped level.dat");
    let data_nbt = root_nbt.get_compound("Data").expect("Data compound in level.dat");
    assert_eq!(data_nbt.get_string("generatorName"), Some("flat"), "Superflat generatorName must be preserved!");
    assert_eq!(data_nbt.get_byte("hardcore"), Some(1), "Hardcore flag must be preserved!");
    assert!(data_nbt.get_compound("Player").is_some(), "Data.Player must be preserved in level.dat!");
    assert!(tmp_dir.join("DIM-1").join("region").exists(), "Nether DIM-1/region must be saved!");
    assert!(tmp_dir.join("DIM1").join("region").exists(), "End DIM1/region must be saved!");

    // Reload fresh ServerWorld from same save_dir and verify Nether/End blocks & per-dim TileEntities!
    let mut reloaded = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            world_name: "Wave8Persist".to_string(),
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(tmp_dir.clone()),
    );
    assert_eq!(reloaded.get_block_in_dim(0, pos) >> 4, 1);
    assert_eq!(reloaded.get_block_in_dim(-1, pos) >> 4, 87);
    assert_eq!(reloaded.get_block_in_dim(1, pos) >> 4, 121);
    assert_eq!(reloaded.tile_inventories[&(0, pos)][0].as_ref().map(|s| s.item_id), Some(265));
    assert_eq!(reloaded.tile_inventories[&(-1, pos)][0].as_ref().map(|s| s.item_id), Some(266));

    // [K-P0-4] Dying in Nether (non-hardcore) and performing respawn resets dimension=0, clears loaded_chunks, moves to forced spawn!
    world.hardcore = false;
    players.get_mut(&1).unwrap().is_dead = true;
    players.get_mut(&1).unwrap().health = 0.0;
    handle_client_status(1, 0, &mut world, &mut players);
    assert_eq!(players[&1].dimension, 0, "Respawn from Nether must reset to Overworld dim 0 (K-P0-4)");
    assert!(!players[&1].is_dead);
    assert_eq!(players[&1].x.floor() as i32, 30);

    // [K-P0-20] Nether return portal reuses existing portal within 128-block radius!
    let base_y = ensure_return_nether_portal(-1, 20, 70, 20, &mut world);
    assert!((4..=120).contains(&base_y));
    let found = find_existing_nether_portal(-1, 50, 50, 128, &mut world);
    assert!(
        found.is_some_and(|p| (p.x - 20).abs() <= 2 && (p.z - 20).abs() <= 2),
        "find_existing_nether_portal must locate existing portal within 128 blocks (K-P0-20)"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn p14_eye_of_ender_physics_stronghold_homing_drop_and_shatter() {
    let seed = 2026_189i64;
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed,
            superflat: false,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 10, "Steve", 0, 0.5, 64.0, 0.5);
    p1.gamemode = 0; // survival -> must consume 1 eye
    let eye_item = ItemStack::new(381, 4, 0);
    p1.inventory[36] = Some(eye_item.clone());
    players.insert(1, p1);
    let mut next_eid = 500;

    // 1. Throw Eye of Ender in Overworld -> S0E(72) + S12 + S29 + S28(1002), targets exact OverworldGenerator stronghold!
    let expected_sh = OverworldGenerator::new(seed).find_nearest_stronghold(0, 0);
    handle_use_item_in_air(1, 36, &eye_item, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.count),
        Some(3),
        "Throwing Eye of Ender in Survival must decrement held stack"
    );
    assert_eq!(world.projectiles.len(), 1);
    let eye_eid = world.projectiles[0].entity_id;

    // Drain initial spawn packets and verify S0E(72) + S12 velocity
    let mut saw_s0e_72 = false;
    let mut saw_s12 = false;
    let mut saw_s28_1002 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        let pkt = ServerPacket::decode(wp.id, &wp.payload).unwrap();
        match pkt {
            ServerPacket::SpawnObject {
                entity_id,
                obj_type: 72,
                data: 0,
                ..
            } if entity_id == eye_eid => saw_s0e_72 = true,
            ServerPacket::EntityVelocity { entity_id, .. } if entity_id == eye_eid => {
                saw_s12 = true
            }
            ServerPacket::Effect {
                effect_id: 1002, ..
            } => saw_s28_1002 = true,
            _ => {}
        }
    }
    assert!(saw_s0e_72, "Eye of Ender must spawn S0E type=72 data=0");
    assert!(saw_s12, "Eye of Ender must emit S12 EntityVelocity");
    assert!(saw_s28_1002, "Eye of Ender throw must emit S28(1002) aux SFX");

    // Force drop outcome for first flight and tick 81 ticks (`despawnTimer > 80`)
    world.projectiles[0].eye_drop_on_despawn = true;
    let start_x = world.projectiles[0].x;
    let start_z = world.projectiles[0].z;
    let mut saw_portal_particle = false;
    let mut saw_teleport = false;
    for _ in 0..40 {
        tick_projectiles(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(world.projectiles.len(), 1, "Eye must remain alive through tick 40");
    // Verify Eye moved toward the OverworldGenerator stronghold (positive dot product!)
    let move_dx = world.projectiles[0].x - start_x;
    let move_dz = world.projectiles[0].z - start_z;
    let sh_dx = f64::from(expected_sh.0) - start_x;
    let sh_dz = f64::from(expected_sh.1) - start_z;
    assert!(
        move_dx * sh_dx + move_dz * sh_dz > 0.0,
        "Eye of Ender must home toward OverworldGenerator stronghold ({expected_sh:?}), moved ({move_dx:.2}, {move_dz:.2})"
    );
    // Complete remaining ticks through despawnTimer > 80
    for _ in 0..41 {
        tick_projectiles(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        world.projectiles.is_empty(),
        "Eye of Ender must despawn when despawnTimer > 80"
    );
    assert!(
        world
            .dropped_items
            .iter()
            .any(|d| d.stack.item_id == 381 && d.stack.count == 1),
        "Eye with eye_drop_on_despawn=true must drop ItemStack(381, 1, 0)"
    );
    let mut saw_destroy = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        let pkt = ServerPacket::decode(wp.id, &wp.payload).unwrap();
        match pkt {
            ServerPacket::Particles {
                particle_id: 24, ..
            } => saw_portal_particle = true,
            ServerPacket::EntityTeleport { entity_id, .. } if entity_id == eye_eid => {
                saw_teleport = true
            }
            ServerPacket::DestroyEntities(ids) if ids.contains(&eye_eid) => {
                saw_destroy = true
            }
            _ => {}
        }
    }
    assert!(saw_portal_particle, "Flying Eye of Ender must emit S2A PORTAL (24) particles");
    assert!(saw_teleport, "Flying Eye of Ender must emit S18 EntityTeleport");
    assert!(saw_destroy, "Despawning Eye of Ender must emit S13 DestroyEntities");

    // 2. Test shatter path (`eye_drop_on_despawn = false`): must emit S28(2003) and NOT drop item!
    world.dropped_items.clear();
    handle_use_item_in_air(1, 36, &eye_item, &mut world, &mut players, &mut next_eid);
    world.projectiles[0].eye_drop_on_despawn = false;
    let shatter_eid = world.projectiles[0].entity_id;
    for _ in 0..81 {
        tick_projectiles(&mut world, &mut players, &mut next_eid);
    }
    assert!(world.projectiles.is_empty());
    assert!(
        world.dropped_items.is_empty(),
        "Shattering Eye of Ender must NOT drop an item"
    );
    let mut saw_s28_2003 = false;
    let mut saw_shatter_destroy = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        let pkt = ServerPacket::decode(wp.id, &wp.payload).unwrap();
        match pkt {
            ServerPacket::Effect {
                effect_id: 2003, ..
            } => saw_s28_2003 = true,
            ServerPacket::DestroyEntities(ids) if ids.contains(&shatter_eid) => {
                saw_shatter_destroy = true
            }
            _ => {}
        }
    }
    assert!(saw_s28_2003, "Shattering Eye of Ender must emit S28(2003) break effect");
    assert!(saw_shatter_destroy, "Shattering Eye of Ender must emit S13 DestroyEntities");
}

#[test]
fn p14_end_portal_frame_12th_eye_opens_3x3_portal_and_throwables_s0e_s12() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 10, "Builder", 0, 0.5, 4.0, 0.5);
    p1.gamemode = 0; // Survival
    players.insert(1, p1);
    let mut next_eid = 600;

    // 1. Place a vanilla inward-facing 12-frame End Portal ring centered at (0, 4, 0)
    // North side (z=-2): facing SOUTH (0); South side (z=2): facing NORTH (2)
    // West side (x=-2): facing EAST (3); East side (x=2): facing WEST (1)
    let frames: [(i32, i32, u16); 12] = [
        (-1, -2, 0),
        (0, -2, 0),
        (1, -2, 0),
        (-1, 2, 2),
        (0, 2, 2),
        (1, 2, 2),
        (-2, -1, 3),
        (-2, 0, 3),
        (-2, 1, 3),
        (2, -1, 1),
        (2, 0, 1),
        (2, 1, 1),
    ];
    // Pre-fill first 10 frames (`meta | 4`), leave last 2 empty
    for (i, &(x, z, facing)) in frames.iter().enumerate() {
        let meta = if i < 10 { facing | 4 } else { facing };
        world.set_block(BlockPos::new(x, 4, z), (120 << 4) | meta);
    }

    // Insert 11th eye at (2, 4, 0): MUST set `meta |= 4` and decrement Eye, but MUST NOT open portal yet!
    let eye_stack = ItemStack::new(381, 2, 0);
    players.get_mut(&1).unwrap().inventory[36] = Some(eye_stack.clone());
    handle_block_placement(
        1,
        BlockPos::new(2, 4, 0),
        1,
        Some(eye_stack.clone()),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(world.get_block(BlockPos::new(2, 4, 0)), (120 << 4) | (1 | 4));
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| s.count), Some(1));
    assert_eq!(
        world.get_block(BlockPos::new(0, 4, 0)) >> 4,
        0,
        "11 filled End Portal Frames must NOT open End Portal yet"
    );

    // Insert 12th eye at (2, 4, 1): MUST fill ALL 9 inner 3x3 blocks with End Portal (119)!
    let last_eye = ItemStack::new(381, 1, 0);
    handle_block_placement(
        1,
        BlockPos::new(2, 4, 1),
        1,
        Some(last_eye),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(world.get_block(BlockPos::new(2, 4, 1)), (120 << 4) | (1 | 4));
    assert!(
        players[&1].inventory[36].is_none(),
        "12th Eye of Ender must be consumed in Survival"
    );
    for ix in -1..=1 {
        for iz in -1..=1 {
            assert_eq!(
                world.get_block(BlockPos::new(ix, 4, iz)) >> 4,
                119,
                "Inner portal block ({ix}, 4, {iz}) must be End Portal (119)"
            );
        }
    }

    // 2. Verify ALL throwables spawn exact S0E object type IDs AND emit S12 EntityVelocity!
    while rx1.try_recv().is_ok() {}
    let throwables: &[(i16, i16, u8)] = &[
        (332, 0, 61),      // Snowball -> 61
        (344, 0, 62),      // Egg -> 62
        (368, 0, 65),      // EnderPearl -> 65
        (373, 16385, 73),  // Splash Potion -> 73
        (384, 0, 75),      // ExpBottle -> 75
    ];
    for &(item_id, damage, expected_obj_type) in throwables {
        let stack = ItemStack::new(item_id, 2, damage);
        players.get_mut(&1).unwrap().inventory[36] = Some(stack.clone());
        handle_use_item_in_air(1, 36, &stack, &mut world, &mut players, &mut next_eid);
        let mut spawned_eid: Option<i32> = None;
        let mut saw_vel = false;
        while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
            let pkt = ServerPacket::decode(wp.id, &wp.payload).unwrap();
            match pkt {
                ServerPacket::SpawnObject {
                    entity_id,
                    obj_type,
                    ..
                } if obj_type == expected_obj_type => {
                    spawned_eid = Some(entity_id);
                }
                ServerPacket::EntityVelocity { entity_id, .. }
                    if Some(entity_id) == spawned_eid =>
                {
                    saw_vel = true;
                }
                _ => {}
            }
        }
        assert!(
            spawned_eid.is_some(),
            "Throwable item {item_id} must emit S0E SpawnObject with obj_type={expected_obj_type}"
        );
        assert!(
            saw_vel,
            "Throwable item {item_id} (obj_type={expected_obj_type}) must emit S12 EntityVelocity"
        );
    }
}

#[test]
fn wave3_p1_nether_portal_80_tick_survival_delay_and_exit_cooldown() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 304,
            gamemode: 0,
            difficulty: 1,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, _rx1) = make_wave8_player(1, 100, "PortalWalker", 0, 8.5, 5.0, 8.5);
    p1.gamemode = 0;
    players.insert(1, p1);
    let mut next_eid = 800i32;

    // Place Nether Portal block (90) at player's feet (8, 5, 8)
    world.set_block(BlockPos::new(8, 5, 8), (90 << 4) | 1);
    world.set_block(BlockPos::new(8, 6, 8), (90 << 4) | 1);

    // 1. Stepping into portal in Survival does NOT teleport immediately!
    update_player_move(1, Some((8.5, 5.0, 8.5)), None, true, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].dimension, 0, "Survival player must NOT teleport immediately on entry");

    // 79 ticks in portal -> still Overworld, `in_portal_ticks == 79`
    for _ in 0..79 {
        world.world_age += 1;
        tick_player_vitals(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(players[&1].dimension, 0, "Must still be in Overworld after 79 ticks");
    assert_eq!(world.player_extra.get(&1).map(|e| e.in_portal_ticks), Some(79));

    // Stepping out resets `in_portal_ticks` to 0
    players.get_mut(&1).unwrap().x = 12.5;
    world.world_age += 1;
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert_eq!(world.player_extra.get(&1).map(|e| e.in_portal_ticks), Some(0));

    // Re-enter and stand for full 80 ticks -> teleports to Nether (-1) with `portal_cooldown = 10`!
    players.get_mut(&1).unwrap().x = 8.5;
    for _ in 0..80 {
        world.world_age += 1;
        tick_player_vitals(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(players[&1].dimension, -1, "Survival player must teleport to Nether at tick 80");
    assert_eq!(players[&1].portal_cooldown, 10);

    // Standing inside arrival portal in Nether for 150 ticks must keep `portal_cooldown = 10` refreshed and NOT bounce back!
    for _ in 0..150 {
        world.world_age += 1;
        tick_player_vitals(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        players[&1].dimension, -1,
        "Standing in arrival portal must NOT involuntarily bounce player back to Overworld"
    );
    assert_eq!(
        players[&1].portal_cooldown, 10,
        "portal_cooldown must remain refreshed at 10 while standing inside block 90"
    );

    // Stepping out of arrival portal decrements `portal_cooldown` to 0 after 10 ticks!
    players.get_mut(&1).unwrap().x += 5.0;
    for _ in 0..10 {
        world.world_age += 1;
        tick_player_vitals(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(players[&1].portal_cooldown, 0, "portal_cooldown must reach 0 after 10 ticks outside portal");
}

#[test]
fn wave6_s1_portal_travel_resends_potion_effects_and_end_yaw_90() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 10, "Traveler", 0, 0.5, 4.0, 0.5);
    p1.health = 14.0;
    p1.food = 12;
    p1.saturation = 3.0;
    p1.effects.insert(
        1, // Speed II
        ActivePotionEffect::new(1, 600),
    );
    players.insert(1, p1);
    let mut next_eid = 100;

    // 1. Overworld -> End Portal (119): must set yaw = 90.0 and re-send S1D EntityEffect after S07!
    handle_player_portal_teleport(1, 119, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].dimension, 1);
    assert!((players[&1].yaw - 90.0).abs() < 1e-4, "Entering The End must face West (yaw=90.0)");
    let mut saw_respawn = false;
    let mut saw_effect_after_respawn = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        match ServerPacket::decode(wp.id, &wp.payload) {
            Ok(ServerPacket::Respawn { dimension: 1, .. }) => saw_respawn = true,
            Ok(ServerPacket::EntityEffect {
                entity_id: 10,
                effect_id: 1,
                amplifier: 1,
                duration: 600,
                ..
            }) if saw_respawn => saw_effect_after_respawn = true,
            _ => {}
        }
    }
    assert!(saw_respawn, "Portal travel must send S07 Respawn");
    assert!(
        saw_effect_after_respawn,
        "Portal travel must re-send S1D EntityEffect for active potions after S07 Respawn"
    );

    // 2. Alive End-exit (`handle_client_status(0)` while !is_dead && dim == 1) preserves vitals & effects!
    handle_client_status(1, 0, &mut world, &mut players);
    assert_eq!(players[&1].dimension, 0);
    assert!((players[&1].health - 14.0).abs() < 1e-4, "Alive End-exit must preserve health");
    assert_eq!(players[&1].food, 12, "Alive End-exit must preserve food");
    assert!((players[&1].saturation - 3.0).abs() < 1e-4, "Alive End-exit must preserve saturation");
    assert!(players[&1].effects.contains_key(&1), "Alive End-exit must preserve active effects");
}
