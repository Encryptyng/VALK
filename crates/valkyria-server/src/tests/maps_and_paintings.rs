use super::*;

#[test]
fn wave4b_item_frame_place_interact_rotate_pop_comparator_destroy_and_persistence() {
    let save_dir = std::env::temp_dir().join(format!(
        "valkyria_wave4b_item_frame_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&save_dir);

    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 4401,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(save_dir.clone()),
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 100, "FrameBuilder", 0, 10.5, 4.0, 13.5);
    p1.gamemode = 0;
    p1.held_slot = 0;
    p1.inventory[36] = Some(ItemStack::new(389, 5, 0)); // 5 Item Frames
    p1.inventory[37] = Some(ItemStack::new(264, 3, 0)); // 3 Diamonds
    players.insert(1, p1);
    let mut next_eid = 2000i32;

    // Build stone wall at (10, 5, 10) and Comparator at (10, 5, 9) facing South (0) toward wall.
    let wall_pos = BlockPos::new(10, 5, 10);
    let comp_pos = BlockPos::new(10, 5, 9);
    let hang_pos = BlockPos::new(10, 5, 11);
    world.set_block_in_dim(0, wall_pos, 1 << 4); // Stone
    world.set_block_in_dim(0, comp_pos, 149 << 4); // Comparator facing South (meta = 0)

    // 1. Reject UP (face=1) and DOWN (face=0) placement without consuming item.
    handle_block_placement(1, wall_pos, 1, None, 8, 16, 8, &mut world, &mut players, &mut next_eid);
    handle_block_placement(1, wall_pos, 0, None, 8, 0, 8, &mut world, &mut players, &mut next_eid);
    assert!(world.item_frames.is_empty(), "UP/DOWN faces must not place ItemFrame");
    assert_eq!(players[&1].inventory[36].as_ref().unwrap().count, 5);

    // 2. Place ItemFrame on South face (face=3 -> facing=0) of wall_pos -> hanging_pos = (10, 5, 11).
    while rx1.try_recv().is_ok() {}
    handle_block_placement(1, wall_pos, 3, None, 8, 8, 16, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.item_frames.len(), 1);
    let feid = world.item_frames[0].entity_id;
    assert_eq!(world.item_frames[0].hanging_pos, hang_pos);
    assert_eq!(world.item_frames[0].facing, 0);
    assert!(world.item_frames[0].item.is_none());
    assert_eq!(world.item_frames[0].rotation, 0);
    assert_eq!(players[&1].inventory[36].as_ref().unwrap().count, 4, "Survival placement must consume 1 ItemFrame");

    let (mut saw_s0e, mut saw_s1c) = (false, false);
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        match ServerPacket::decode(wp.id, &wp.payload) {
            Ok(ServerPacket::SpawnObject {
                entity_id,
                obj_type: 71,
                x_fixed,
                y_fixed,
                z_fixed,
                data: 0,
                ..
            }) if entity_id == feid => {
                assert_eq!(x_fixed, 10 * 32, "S0E(71) must send raw integer hanging_pos.x * 32");
                assert_eq!(y_fixed, 5 * 32, "S0E(71) must send raw integer hanging_pos.y * 32");
                assert_eq!(z_fixed, 11 * 32, "S0E(71) must send raw integer hanging_pos.z * 32");
                saw_s0e = true;
            }
            Ok(ServerPacket::EntityMetadata { entity_id, entries }) if entity_id == feid => {
                let has_dw8_none = entries.iter().any(|e| {
                    e.index == 8 && matches!(e.value, valkyria_protocol::EntityMetadataValue::ItemStack(None))
                });
                let has_dw9_zero = entries.iter().any(|e| {
                    e.index == 9 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(0))
                });
                if has_dw8_none && has_dw9_zero {
                    saw_s1c = true;
                }
            }
            _ => {}
        }
    }
    assert!(saw_s0e, "ItemFrame placement must emit S0E(71) with raw integer BlockPos");
    assert!(saw_s1c, "ItemFrame placement must emit S1C with DW 8=None & DW 9=0");

    // 3. Reject overlapping ItemFrame on same face/position.
    handle_block_placement(1, wall_pos, 3, None, 8, 8, 16, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.item_frames.len(), 1, "Overlapping ItemFrame must be rejected");
    assert_eq!(players[&1].inventory[36].as_ref().unwrap().count, 4);

    // 4. Empty ItemFrame comparator output == 0; insert Diamond (264) -> output == 1 & consumes 1 Diamond!
    assert_eq!(compute_comparator_output(0, comp_pos, 0, &mut world), 0);
    players.get_mut(&1).unwrap().held_slot = 1; // Diamond x3
    while rx1.try_recv().is_ok() {}
    handle_use_entity(1, feid, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.item_frames[0].item.as_ref().map(|s| (s.item_id, s.count)), Some((264, 1)));
    assert_eq!(players[&1].inventory[37].as_ref().unwrap().count, 2);
    assert_eq!(compute_comparator_output(0, comp_pos, 0, &mut world), 1);

    // 5. Rotate 7 times -> rotations 1..=7, comparator output 2..=8; 8th click wraps to 0 -> output 1!
    for expected_rot in 1..=7u8 {
        handle_use_entity(1, feid, 0, &mut world, &mut players, &mut next_eid);
        assert_eq!(world.item_frames[0].rotation, expected_rot);
        assert_eq!(
            compute_comparator_output(0, comp_pos, 0, &mut world),
            expected_rot + 1,
            "ItemFrame comparator output must equal (rotation % 8) + 1"
        );
    }
    handle_use_entity(1, feid, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.item_frames[0].rotation, 0);
    assert_eq!(compute_comparator_output(0, comp_pos, 0, &mut world), 1);

    // 6. Save & reload persistence roundtrip (`world_state.dat` + `.mca` dedup + `.mca`-only fallback)!
    save_world_state(&mut world, &players, None);
    let mut reloaded = ServerWorld::new(
        IntegratedServerConfig {
            seed: 4401,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(save_dir.clone()),
    );
    let _ = reloaded.get_or_generate_chunk_in_dim(0, 0, 0);
    assert_eq!(reloaded.item_frames.len(), 1, "Reloaded world must restore ItemFrame without .mca duplication");
    assert_eq!(reloaded.item_frames[0].hanging_pos, hang_pos);
    assert_eq!(reloaded.item_frames[0].facing, 0);
    assert_eq!(reloaded.item_frames[0].item.as_ref().map(|s| s.item_id), Some(264));
    assert_eq!(reloaded.item_frames[0].rotation, 0);

    // Also test vanilla `.mca`-only load when `world_state.dat` is absent!
    let _ = std::fs::remove_file(save_dir.join("world_state.dat"));
    let mut mca_only = ServerWorld::new(
        IntegratedServerConfig {
            seed: 4401,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(save_dir.clone()),
    );
    let _ = mca_only.get_or_generate_chunk_in_dim(0, 0, 0);
    assert_eq!(mca_only.item_frames.len(), 1, "Vanilla .mca import must restore ItemFrame");
    assert_eq!(mca_only.item_frames[0].hanging_pos, hang_pos);
    assert_eq!(mca_only.item_frames[0].item.as_ref().map(|s| s.item_id), Some(264));

    // 7. Attack occupied ItemFrame (`action == 1`): pops Diamond ONLY, frame survives, comparator drops to 0!
    world.dropped_items.clear();
    handle_use_entity(1, feid, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.item_frames.len(), 1, "Attacking occupied ItemFrame must leave frame alive");
    assert!(world.item_frames[0].item.is_none());
    assert!(world.dropped_items.iter().any(|d| d.stack.item_id == 264));
    assert_eq!(compute_comparator_output(0, comp_pos, 0, &mut world), 0);

    // 8. Attack empty ItemFrame (`action == 1`): destroys frame, broadcasts S13, drops ItemFrame (389)!
    world.dropped_items.clear();
    while rx1.try_recv().is_ok() {}
    handle_use_entity(1, feid, 1, &mut world, &mut players, &mut next_eid);
    assert!(world.item_frames.is_empty(), "Attacking empty ItemFrame must destroy it");
    assert!(world.dropped_items.iter().any(|d| d.stack.item_id == 389));
    let mut saw_s13 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::DestroyEntities(ids)) = ServerPacket::decode(wp.id, &wp.payload)
            && ids.contains(&feid)
        {
            saw_s13 = true;
        }
    }
    assert!(saw_s13, "Destroying ItemFrame must broadcast S13 DestroyEntities");

    // 9. Periodic 100-tick support validation & explosion breaking occupied ItemFrame!
    players.get_mut(&1).unwrap().held_slot = 0; // ItemFrames
    handle_block_placement(1, wall_pos, 3, None, 8, 8, 16, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.item_frames.len(), 1);
    let feid2 = world.item_frames[0].entity_id;
    players.get_mut(&1).unwrap().held_slot = 1; // Diamond
    handle_use_entity(1, feid2, 0, &mut world, &mut players, &mut next_eid);
    world.set_block_in_dim(0, wall_pos, block_states::AIR); // Remove wall behind frame
    world.dropped_items.clear();
    for _ in 0..99 {
        tick_hanging_entities(&mut world, &players, &mut next_eid);
    }
    assert_eq!(world.item_frames.len(), 1, "Frame must not break before tick 100");
    tick_hanging_entities(&mut world, &players, &mut next_eid);
    assert!(world.item_frames.is_empty(), "Frame must break on tick 100 when wall is gone");
    assert!(world.dropped_items.iter().any(|d| d.stack.item_id == 389));
    assert!(world.dropped_items.iter().any(|d| d.stack.item_id == 264));

    // Explosion breaks occupied ItemFrame in one blast!
    world.set_block_in_dim(0, wall_pos, 1 << 4);
    players.get_mut(&1).unwrap().held_slot = 0;
    handle_block_placement(1, wall_pos, 3, None, 8, 8, 16, &mut world, &mut players, &mut next_eid);
    let feid3 = world.item_frames[0].entity_id;
    players.get_mut(&1).unwrap().held_slot = 1;
    handle_use_entity(1, feid3, 0, &mut world, &mut players, &mut next_eid);
    world.dropped_items.clear();
    trigger_explosion_in_dim(0, 10.5, 5.5, 12.0, 3.0, false, &mut world, &mut players, &mut next_eid);
    assert!(world.item_frames.is_empty(), "Explosion must break occupied ItemFrame in one blast");
    assert!(world.dropped_items.iter().any(|d| d.stack.item_id == 389));
    assert!(world.dropped_items.iter().any(|d| d.stack.item_id == 264));

    let _ = std::fs::remove_dir_all(&save_dir);
}

#[test]
fn wave4b_painting_place_s10_motives_validation_destroy_and_persistence() {
    let save_dir = std::env::temp_dir().join(format!(
        "valkyria_wave4b_painting_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&save_dir);

    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 4402,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(save_dir.clone()),
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 100, "Artist", 0, 20.5, 4.0, 23.5);
    p1.gamemode = 0;
    p1.held_slot = 0;
    p1.inventory[36] = Some(ItemStack::new(321, 10, 0)); // 10 Paintings
    players.insert(1, p1);
    let mut next_eid = 3000i32;

    assert_eq!(VANILLA_PAINTING_MOTIVES.len(), 26, "Must have all 26 vanilla 1.8.9 EnumArt motives");

    // 1. Single isolated 1x1 stone block at (20, 6, 20): ONLY 16x16 motives can fit!
    let pillar = BlockPos::new(20, 6, 20);
    world.set_block_in_dim(0, pillar, 1 << 4);
    // UP/DOWN faces rejected
    handle_block_placement(1, pillar, 1, None, 8, 16, 8, &mut world, &mut players, &mut next_eid);
    handle_block_placement(1, pillar, 0, None, 8, 0, 8, &mut world, &mut players, &mut next_eid);
    assert!(world.paintings.is_empty());

    while rx1.try_recv().is_ok() {}
    handle_block_placement(1, pillar, 3, None, 8, 8, 16, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.paintings.len(), 1);
    let peid = world.paintings[0].entity_id;
    let motive = world.paintings[0].motive.clone();
    assert_eq!(
        valkyria_entities::entity::painting_motive_pixels(&motive),
        (16, 16),
        "1x1 wall must only select a 16x16 EnumArt motive, got {motive}"
    );
    assert_eq!(world.paintings[0].hanging_pos, BlockPos::new(20, 6, 21));
    assert_eq!(world.paintings[0].facing, 0);
    assert_eq!(players[&1].inventory[36].as_ref().unwrap().count, 9);

    let mut saw_s10 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::SpawnPainting {
            entity_id,
            title,
            pos,
            direction,
        }) = ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == peid
        {
            assert_eq!(title, motive);
            assert_eq!(pos, BlockPos::new(20, 6, 21));
            assert_eq!(direction, 0);
            saw_s10 = true;
        }
    }
    assert!(saw_s10, "Painting placement must broadcast S10PacketSpawnPainting");

    // 2. Overlap rejection on same spot
    handle_block_placement(1, pillar, 3, None, 8, 8, 16, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.paintings.len(), 1, "Overlapping Painting must be rejected");
    assert_eq!(players[&1].inventory[36].as_ref().unwrap().count, 9);

    // 3. Persistence roundtrip (`world_state.dat` + `.mca` dedup + `.mca`-only fallback)
    save_world_state(&mut world, &players, None);
    let mut reloaded = ServerWorld::new(
        IntegratedServerConfig {
            seed: 4402,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(save_dir.clone()),
    );
    let _ = reloaded.get_or_generate_chunk_in_dim(0, 1, 1);
    assert_eq!(reloaded.paintings.len(), 1, "Reloaded world must restore Painting without .mca duplication");
    assert_eq!(reloaded.paintings[0].motive, motive);
    assert_eq!(reloaded.paintings[0].hanging_pos, BlockPos::new(20, 6, 21));
    assert_eq!(reloaded.paintings[0].facing, 0);

    let _ = std::fs::remove_file(save_dir.join("world_state.dat"));
    let mut mca_only = ServerWorld::new(
        IntegratedServerConfig {
            seed: 4402,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(save_dir.clone()),
    );
    let _ = mca_only.get_or_generate_chunk_in_dim(0, 1, 1);
    assert_eq!(mca_only.paintings.len(), 1, "Vanilla .mca import must restore Painting");
    assert_eq!(mca_only.paintings[0].motive, motive);
    assert_eq!(mca_only.paintings[0].hanging_pos, BlockPos::new(20, 6, 21));

    // 4. Attack Painting (`action == 1`): removes Painting, emits S13, drops 321!
    world.dropped_items.clear();
    while rx1.try_recv().is_ok() {}
    handle_use_entity(1, peid, 1, &mut world, &mut players, &mut next_eid);
    assert!(world.paintings.is_empty());
    assert!(world.dropped_items.iter().any(|d| d.stack.item_id == 321));
    let mut saw_s13 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::DestroyEntities(ids)) = ServerPacket::decode(wp.id, &wp.payload)
            && ids.contains(&peid)
        {
            saw_s13 = true;
        }
    }
    assert!(saw_s13, "Attacking Painting must broadcast S13");

    // 5. Large 4x4 wall can fit larger multi-block motives; breaking support wall breaks on tick 100!
    for x in 20..24 {
        for y in 6..10 {
            world.set_block_in_dim(0, BlockPos::new(x, y, 20), 1 << 4);
        }
    }
    let mut saw_multi_block = false;
    for _ in 0..20 {
        players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(321, 5, 0));
        handle_block_placement(1, pillar, 3, None, 8, 8, 16, &mut world, &mut players, &mut next_eid);
        assert_eq!(world.paintings.len(), 1);
        let (w, h) = valkyria_entities::entity::painting_motive_pixels(&world.paintings[0].motive);
        if w > 16 || h > 16 {
            saw_multi_block = true;
            break;
        }
        let eid_rm = world.paintings[0].entity_id;
        let _ = break_painting_by_id(eid_rm, Some(1), &mut world, &players, &mut next_eid);
    }
    assert!(saw_multi_block, "4x4 stone wall must allow selecting >16x16 vanilla EnumArt motives");

    world.set_block_in_dim(0, pillar, block_states::AIR);
    world.dropped_items.clear();
    for _ in 0..100 {
        tick_hanging_entities(&mut world, &players, &mut next_eid);
    }
    assert!(world.paintings.is_empty(), "Breaking wall behind Painting must drop it at tick 100");
    assert!(world.dropped_items.iter().any(|d| d.stack.item_id == 321));

    let _ = std::fs::remove_dir_all(&save_dir);
}

#[test]
fn wave4b_live_map_persistence_cursor_frame_pin_and_scaling() {
    let save_dir = std::env::temp_dir().join(format!(
        "valkyria_wave4b_maps_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&save_dir);

    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 4403,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(save_dir.clone()),
    );
    // Generate spawn area chunks and create terrain features (elevated grass hill + deep/shallow water pond)
    for cx in -2..=2 {
        for cz in -2..=2 {
            let _ = world.get_or_generate_chunk_in_dim(0, cx, cz);
        }
    }
    // Grass hill at (2, 10, 2) -> height delta creates bright/dark shading
    for y in 4..=10 {
        world.set_block_in_dim(0, BlockPos::new(2, y, 2), 2 << 4);
    }
    // Shallow water at (4, 3, 2) and deep water at (5, 1..=3, 2)
    world.set_block_in_dim(0, BlockPos::new(4, 3, 2), 9 << 4);
    world.set_block_in_dim(0, BlockPos::new(4, 2, 2), 1 << 4);
    for y in 1..=3 {
        world.set_block_in_dim(0, BlockPos::new(5, y, 2), 9 << 4);
    }

    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 100, "Cartographer", 0, 0.5, 4.0, 0.5);
    p1.gamemode = 0;
    p1.held_slot = 0;
    p1.yaw = 90.0; // West -> dir nibble 4
    p1.inventory[36] = Some(ItemStack::new(395, 1, 0)); // Empty Map
    players.insert(1, p1);
    let mut next_eid = 4000i32;

    // 1. Center snapping formula verification (`MapData.java:34-40`)
    assert_eq!(ServerMapData::calculate_map_center(0.5, 0.5, 0), (0, 0));
    assert_eq!(ServerMapData::calculate_map_center(100.0, -100.0, 0), (128, -128));
    assert_eq!(ServerMapData::calculate_map_center(0.0, 0.0, 1), (64, 64));

    // 2. Right-click Empty Map (395) -> creates ServerMapData(id=0, scale=0), scans terrain, sends immediate 128x128 S34!
    while rx1.try_recv().is_ok() {}
    handle_use_empty_map(1, 36, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| (s.item_id, s.damage)), Some((358, 0)));
    let map0 = world.maps.get(&0).expect("map_0 must exist in world.maps");
    assert_eq!(map0.scale, 0);
    assert_eq!((map0.x_center, map0.z_center), (0, 0));
    assert_eq!(map0.colors.len(), 16_384);
    // Verify terrain colors were populated (hill pixel has grass color index 1; water pixels have color index 12)
    let hill_color = map0.colors[(64 + 2) + (64 + 2) * 128];
    let shallow_water = map0.colors[(64 + 4) + (64 + 2) * 128];
    let deep_water = map0.colors[(64 + 5) + (64 + 2) * 128];
    assert_eq!(hill_color / 4, 1, "Hill pixel must use grass MapColor index 1, got byte {hill_color}");
    assert_eq!(hill_color % 4, 2, "Elevated hill pixel must get bright shade 2");
    assert_eq!(shallow_water / 4, 12, "Shallow water must use water MapColor index 12");
    assert_eq!(deep_water / 4, 12, "Deep water must use water MapColor index 12");

    let mut got_initial_full_s34 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::MapData { map_id: 0, scale: 0, raw_tail }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && let Some(tail) = valkyria_protocol::decode_s34_maps_tail(&raw_tail)
        {
            assert_eq!(tail.columns, 128);
            assert_eq!(tail.rows, 128);
            assert_eq!(tail.data.len(), 16_384);
            assert_eq!(tail.icons.len(), 1);
            assert_eq!(tail.icons[0].icon_type, 0);
            assert_eq!(tail.icons[0].direction, 4); // yaw 90 deg -> 4
            got_initial_full_s34 = true;
        }
    }
    assert!(got_initial_full_s34, "Empty Map use must emit immediate 128x128 S34PacketMaps with player cursor");

    // 3. Cursor tracking + off-map dot (icon_type = 6) + icon-only S34 every 5 ticks!
    players.get_mut(&1).unwrap().x = 120.0; // outside ±63 map units, within 320 -> off-map dot (type 6, x=127)!
    players.get_mut(&1).unwrap().z = 0.0;
    players.get_mut(&1).unwrap().held_slot = 1; // Not actively holding map (still in slot 36 -> cursor tracks without terrain scan!)
    while rx1.try_recv().is_ok() {}
    let mut icon_only_packets = 0usize;
    let mut saw_offmap_dot = false;
    for _ in 0..10 {
        world.world_age += 1;
        tick_maps(&mut world, &players);
        while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
            if let Ok(ServerPacket::MapData { map_id: 0, raw_tail, .. }) =
                ServerPacket::decode(wp.id, &wp.payload)
                && let Some(tail) = valkyria_protocol::decode_s34_maps_tail(&raw_tail)
                && tail.columns == 0
            {
                icon_only_packets += 1;
                if tail.icons.iter().any(|ic| ic.icon_type == 6 && ic.x == 127) {
                    saw_offmap_dot = true;
                }
            }
        }
    }
    assert_eq!(icon_only_packets, 2, "10 ticks without dirty pixels must emit exactly 2 icon-only S34 packets (every 5 ticks)");
    assert!(saw_offmap_dot, "Player beyond ±63 map units must become icon_type=6 off-map dot clamped to 127");

    // Verify Nether spinning cursor (`dim < 0`)
    let mut nether_map = ServerMapData::new_centered(0.0, 0.0, -1, 0);
    nether_map.update_decoration(0, 100, "P", 0.0, 0.0, 0.0);
    let dir_a = nether_map.decorations[0].1.rotation;
    nether_map.update_decoration(0, 200, "P", 0.0, 0.0, 0.0);
    let dir_b = nether_map.decorations[0].1.rotation;
    assert_ne!(dir_a, dir_b, "Nether map cursor must spin with world time hash");

    // 4. ItemFrame `"frame-<eid>"` green pin (icon_type = 1) attach, 10-tick update, and removal on pop!
    players.get_mut(&1).unwrap().x = 1.5;
    players.get_mut(&1).unwrap().z = 1.5;
    let wall = BlockPos::new(0, 5, 0);
    world.set_block_in_dim(0, wall, 1 << 4);
    players.get_mut(&1).unwrap().inventory[37] = Some(ItemStack::new(389, 1, 0));
    players.get_mut(&1).unwrap().held_slot = 1;
    // Place ItemFrame on East face (face=5 -> facing=3 -> yaw 270 -> dir 12)
    handle_block_placement(1, wall, 5, None, 16, 8, 8, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.item_frames.len(), 1);
    let feid = world.item_frames[0].entity_id;
    assert_eq!(world.item_frames[0].facing, 3);
    // Insert map 0 into ItemFrame
    players.get_mut(&1).unwrap().held_slot = 0; // Filled Map 358:0
    while rx1.try_recv().is_ok() {}
    handle_use_entity(1, feid, 0, &mut world, &mut players, &mut next_eid);
    let frame_key = format!("frame-{feid}");
    let pin = world.maps[&0]
        .decorations
        .iter()
        .find(|(k, _)| k == &frame_key)
        .map(|(_, d)| *d)
        .expect("Inserting map into ItemFrame must attach frame-<eid> pin");
    assert_eq!(pin.icon_type, 1, "ItemFrame pin must be icon_type 1 (green)");
    assert_eq!(pin.rotation, 12, "East-facing ItemFrame (dir=3 -> 270 deg) must have pin rotation 12");

    let mut saw_frame_pin_s34 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::MapData { map_id: 0, raw_tail, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && let Some(tail) = valkyria_protocol::decode_s34_maps_tail(&raw_tail)
            && tail.icons.iter().any(|ic| ic.icon_type == 1 && ic.direction == 12)
        {
            saw_frame_pin_s34 = true;
        }
    }
    assert!(saw_frame_pin_s34, "Inserting map into ItemFrame must send S34 containing green frame pin");

    // Pop map from ItemFrame in Creative -> pin must STILL be removed (`EntityItemFrame.java:77`)!
    players.get_mut(&1).unwrap().gamemode = 1;
    handle_use_entity(1, feid, 1, &mut world, &mut players, &mut next_eid);
    assert!(
        !world.maps[&0].decorations.iter().any(|(k, _)| k == &frame_key),
        "Popping map from ItemFrame must remove frame-<eid> decoration even in Creative"
    );
    players.get_mut(&1).unwrap().gamemode = 0;

    // 5. Crafted `map_is_scaling` scaling (0 -> 1 -> ... -> 4, and rejecting 4 -> 5)!
    let mut cur_map_id = 0i16;
    for expected_scale in 1..=4u8 {
        let mut craft_slots = vec![None; 10];
        for idx in 1..=9 {
            craft_slots[idx] = Some(ItemStack::new(339, 1, 0)); // Paper
        }
        craft_slots[5] = Some(ItemStack::new(358, 1, cur_map_id)); // Center Filled Map
        players.get_mut(&1).unwrap().open_window = Some(OpenContainer {
            window_id: 1,
            dimension: 0,
            kind: OpenContainerKind::CraftingTable {
                pos: BlockPos::new(0, 4, 0),
                slots: craft_slots,
            },
            upper_len: 10,
        });
        players.get_mut(&1).unwrap().cursor = None;
        refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, 1);
        let preview = get_window_slot(&players[&1], &world, 1, 0)
            .expect("RecipesMapExtending must match when scale < 4");
        assert!(is_map_scaling_stack(&preview));

        handle_click_window(1, 1, 0, 0, 1, 0, &mut world, &mut players, &mut next_eid);
        let taken = players[&1].cursor.clone().expect("Scaled map must land on cursor");
        assert_eq!(taken.item_id, 358);
        assert_ne!(taken.damage, cur_map_id, "Scaled map must allocate a brand-new map_id");
        assert!(!is_map_scaling_stack(&taken), "Internal map_is_scaling marker must be cleared after crafting");
        let new_map = world.maps.get(&taken.damage).expect("Scaled map ServerMapData must exist");
        assert_eq!(new_map.scale, expected_scale);
        cur_map_id = taken.damage;
    }
    // At scale == 4, crafting 8 Paper around it must NOT produce an output!
    {
        let mut craft_slots = vec![None; 10];
        for idx in 1..=9 {
            craft_slots[idx] = Some(ItemStack::new(339, 1, 0));
        }
        craft_slots[5] = Some(ItemStack::new(358, 1, cur_map_id));
        players.get_mut(&1).unwrap().open_window = Some(OpenContainer {
            window_id: 1,
            dimension: 0,
            kind: OpenContainerKind::CraftingTable {
                pos: BlockPos::new(0, 4, 0),
                slots: craft_slots,
            },
            upper_len: 10,
        });
        refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, 1);
        assert!(
            get_window_slot(&players[&1], &world, 1, 0).is_none(),
            "Cannot extend a map already at max scale 4"
        );
    }

    // 6. Save & reload `<save_dir>/data/map_<id>.dat` (gzipped) & `idcounts.dat` (uncompressed)!
    save_world_state(&mut world, &players, None);
    let idcounts_path = save_dir.join("data").join("idcounts.dat");
    let map0_path = save_dir.join("data").join("map_0.dat");
    assert!(idcounts_path.is_file(), "idcounts.dat must be written under <save_dir>/data/");
    assert!(map0_path.is_file(), "map_0.dat must be written under <save_dir>/data/");

    // Verify idcounts.dat is uncompressed NBT with `"map" == cur_map_id`
    let idcounts_nbt = valkyria_nbt::read_root_nbt(&mut std::io::BufReader::new(
        std::fs::File::open(&idcounts_path).unwrap(),
    ))
    .expect("idcounts.dat must be valid uncompressed NBT");
    assert_eq!(idcounts_nbt.get_short("map"), Some(cur_map_id));

    // Verify map_0.dat is gzipped NBT with `data.{dimension, xCenter, zCenter, scale, width, height, colors}`
    let map0_nbt = read_gzip_nbt(std::io::BufReader::new(
        std::fs::File::open(&map0_path).unwrap(),
    ))
    .expect("map_0.dat must be valid gzipped NBT");
    let data_comp = map0_nbt.get_compound("data").expect("map_0.dat must have root 'data' compound");
    assert_eq!(data_comp.get_short("width"), Some(128));
    assert_eq!(data_comp.get_short("height"), Some(128));
    assert_eq!(data_comp.get_byte_array("colors").map(|a| a.len()), Some(16_384));

    // Remove `world_state.dat` to verify maps STILL load cleanly from vanilla `data/` directory!
    let _ = std::fs::remove_file(save_dir.join("world_state.dat"));
    let reloaded = ServerWorld::new(
        IntegratedServerConfig {
            seed: 4403,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(save_dir.clone()),
    );
    assert_eq!(reloaded.next_map_id, cur_map_id + 1, "Reloaded next_map_id must continue past idcounts.dat");
    let rmap0 = reloaded.maps.get(&0).expect("Reloaded world must load map_0.dat");
    assert_eq!(rmap0.colors, world.maps[&0].colors, "Reloaded map_0 pixels must match saved colors byte-for-byte");
    assert_eq!(reloaded.maps.get(&cur_map_id).map(|m| m.scale), Some(4));

    let _ = std::fs::remove_dir_all(&save_dir);
}
