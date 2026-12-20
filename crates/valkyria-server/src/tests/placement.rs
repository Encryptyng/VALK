use super::*;

#[test]
fn s28_block_break_effect_packing_and_other_player_broadcast() {
    let cfg = IntegratedServerConfig {
        world_name: "Effect Packing".to_string(),
        gamemode: 1,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (c1, _) = ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
    let (c2, _) = ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Alex").unwrap();
    assert!(recv_matching(&c1, Duration::from_secs(3), |p| matches!(p, ServerPacket::PlayerPosLook { .. })).is_some());
    assert!(recv_matching(&c2, Duration::from_secs(3), |p| matches!(p, ServerPacket::PlayerPosLook { .. })).is_some());

    // Place Spruce Planks (block_id = 5, meta = 1 -> chunk state = (5<<4)|1 = 81).
    let pos = BlockPos::new(2, 4, 2);
    c1.send(ClientPacket::CreativeInventoryAction {
        slot: 36,
        item: Some(ItemStack::new(5, 64, 1)),
    })
    .unwrap();
    assert!(recv_matching(&c1, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());

    c1.send(ClientPacket::PlayerBlockPlacementStack {
        pos: BlockPos::new(2, 3, 2),
        face: 1,
        held_item: Some(ItemStack::new(5, 64, 1)),
        cursor_x: 8,
        cursor_y: 16,
        cursor_z: 8,
    })
    .unwrap();
    assert!(recv_matching(&c2, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos: bp, state_id } if *bp == pos && *state_id == ((5 << 4) | 1)
    )).is_some());

    // Drain c1 before breaking so we can verify c1 does NOT receive S28(2001).
    let _ = drain_until(&c1, Duration::from_millis(80), |_| false);

    // Break the Spruce Planks block.
    c1.send(ClientPacket::PlayerDigging {
        status: 0,
        pos,
        face: 1,
    })
    .unwrap();

    // c2 MUST receive S28(2001) with vanilla RenderGlobal bit-packing: (meta << 12) | block_id = (1 << 12) | 5 = 4101.
    let expected_data = (1 << 12) | 5;
    assert!(
        recv_matching(&c2, Duration::from_secs(3), |p| matches!(
            p,
            ServerPacket::Effect {
                effect_id: EFFECT_BLOCK_BREAK,
                pos: bp,
                data,
                ..
            } if *bp == pos && *data == expected_data
        ))
        .is_some(),
        "expected S28(2001) with vanilla packed data {expected_data}"
    );

    // c1 receives S23(AIR) but NOT S28(2001).
    let c1_pkts = drain_until(&c1, Duration::from_millis(150), |_| false);
    assert!(c1_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::BlockChange { pos: bp, state_id: 0 } if *bp == pos
    )));
    assert!(
        !c1_pkts.iter().any(|p| matches!(
            p,
            ServerPacket::Effect { effect_id: EFFECT_BLOCK_BREAK, .. }
        )),
        "breaking player must NOT receive S28(2001)"
    );

    drop(c1);
    drop(c2);
    handle.shutdown();
}

#[test]
fn block_placement_rotations_slabs_replaceable_and_items_ge_256() {
    let cfg = IntegratedServerConfig {
        world_name: "Placement Parity".to_string(),
        gamemode: 1,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _) = ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
    assert!(recv_matching(&client, Duration::from_secs(3), |p| matches!(p, ServerPacket::PlayerPosLook { .. })).is_some());

    // Look East (yaw = -90.0 -> horiz = 3)
    client
        .send(ClientPacket::PlayerLook {
            yaw: -90.0,
            pitch: 0.0,
            on_ground: true,
        })
        .unwrap();

    // 1. Cobblestone Slab (44:3) bottom then merge into double slab (43:3).
    let slab_pos = BlockPos::new(2, 4, 0);
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(44, 64, 3)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(2, 3, 0),
            face: 1, // Up -> bottom slab (meta = 3)
            held_item: Some(ItemStack::new(44, 64, 3)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == slab_pos && *state_id == ((44 << 4) | 3)
    )).is_some());

    // Click UP face of bottom slab -> merges into double stone slab (43:3)!
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: slab_pos,
            face: 1,
            held_item: Some(ItemStack::new(44, 64, 3)),
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == slab_pos && *state_id == ((43 << 4) | 3)
    )).is_some());

    // 2. Top slab via cursor_y = 12 (hit_y = 0.75 > 0.5) on East face of double slab -> (44 << 4) | (3 | 8).
    let top_slab_pos = BlockPos::new(3, 4, 0);
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: slab_pos,
            face: 5, // East
            held_item: Some(ItemStack::new(44, 64, 3)),
            cursor_x: 16,
            cursor_y: 12,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == top_slab_pos && *state_id == ((44 << 4) | 11)
    )).is_some());

    // 3. Upside-down Oak Stairs (53) facing East (5 - 5 = 0) | top (4) = meta 4.
    let stair_pos = BlockPos::new(2, 4, 1);
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(53, 64, 0)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: slab_pos,
            face: 3, // South -> targets (2, 4, 1)
            held_item: Some(ItemStack::new(53, 64, 0)),
            cursor_x: 8,
            cursor_y: 12, // hit_y = 0.75 > 0.5 -> upside-down
            cursor_z: 16,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == stair_pos && *state_id == ((53 << 4) | 4)
    )).is_some());

    // 4. Spruce Log (17:1) placed on East face -> X-axis (1 | 4 = 5).
    let log_pos = BlockPos::new(3, 4, 1);
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(17, 64, 1)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: stair_pos,
            face: 5, // East
            held_item: Some(ItemStack::new(17, 64, 1)),
            cursor_x: 16,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == log_pos && *state_id == ((17 << 4) | 5)
    )).is_some());

    // 5. Skull item (397:2 zombie) -> block 144 + S35 UpdateTileEntity(action=4).
    let skull_pos = BlockPos::new(2, 5, 0);
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(397, 64, 2)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: slab_pos,
            face: 1, // Up
            held_item: Some(ItemStack::new(397, 64, 2)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    let skull_pkts = drain_until(&client, Duration::from_secs(2), |pkts| {
        pkts.iter().any(|p| matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == skull_pos && (*state_id >> 4) == 144))
            && pkts.iter().any(|p| matches!(p, ServerPacket::UpdateTileEntity { pos, action: 4, nbt: Some(n) } if *pos == skull_pos && n.get_byte("SkullType") == Some(2)))
    });
    assert!(skull_pkts.iter().any(|p| matches!(p, ServerPacket::UpdateTileEntity { pos, action: 4, .. } if *pos == skull_pos)));

    // 6. Sign item (323) -> standing sign 63 + S36 SignEditorOpen.
    let sign_pos = BlockPos::new(-2, 4, 0);
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(323, 16, 0)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-2, 3, 0),
            face: 1,
            held_item: Some(ItemStack::new(323, 16, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SignEditorOpen(p_pos) if *p_pos == sign_pos
    )).is_some());

    // 7. Oak Door item (324) -> places lower (64) and upper (64 | 8).
    let door_lo = BlockPos::new(-2, 4, 2);
    let door_hi = BlockPos::new(-2, 5, 2);
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(324, 16, 0)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-2, 3, 2),
            face: 1,
            held_item: Some(ItemStack::new(324, 16, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    let door_pkts = drain_until(&client, Duration::from_secs(2), |pkts| {
        pkts.iter().any(|p| matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == door_lo && (*state_id >> 4) == 64 && (*state_id & 8) == 0))
            && pkts.iter().any(|p| matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == door_hi && (*state_id >> 4) == 64 && (*state_id & 8) != 0))
    });
    assert!(door_pkts.iter().any(|p| matches!(p, ServerPacket::BlockChange { pos, .. } if *pos == door_hi)));

    // 8. Hoe (293) turns grass -> farmland (60), then Wheat Seeds (295) plants crop (59).
    let farm_pos = BlockPos::new(0, 3, 3);
    let crop_pos = BlockPos::new(0, 4, 3);
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(293, 1, 0)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: farm_pos,
            face: 1,
            held_item: Some(ItemStack::new(293, 1, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == farm_pos && *state_id == (60 << 4)
    )).is_some());

    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(295, 64, 0)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: farm_pos,
            face: 1,
            held_item: Some(ItemStack::new(295, 64, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == crop_pos && *state_id == (59 << 4)
    )).is_some());

    // 9. Replaceable block: tallgrass (31:1) replaced IN-PLACE at `pos`, not `pos + Up`.
    let grass_pos = BlockPos::new(0, 4, -2);
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(31, 64, 1)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(0, 3, -2),
            face: 1,
            held_item: Some(ItemStack::new(31, 64, 1)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == grass_pos && *state_id == ((31 << 4) | 1)
    )).is_some());
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(4, 64, 0)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: grass_pos,
            face: 1,
            held_item: Some(ItemStack::new(4, 64, 0)),
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == grass_pos && *state_id == block_states::COBBLESTONE
    )).is_some());

    drop(client);
    handle.shutdown();
}

#[test]
fn interactive_blocks_sneak_bypass_and_containers_work() {
    let cfg = IntegratedServerConfig {
        world_name: "Interactive Test".to_string(),
        gamemode: 1,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _) = ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
    assert!(recv_matching(&client, Duration::from_secs(3), |p| matches!(p, ServerPacket::PlayerPosLook { .. })).is_some());

    // Place a Chest (54) at (2, 4, 0).
    let chest_pos = BlockPos::new(2, 4, 0);
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(54, 1, 0)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(2, 3, 0),
            face: 1,
            held_item: Some(ItemStack::new(54, 1, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == chest_pos && (*state_id >> 4) == 54
    )).is_some());

    // Hold Stone (1) in slot 36 and right-click chest WITHOUT sneaking -> opens chest (S2D + S30), does NOT place stone!
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(1, 16, 0)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: chest_pos,
            face: 1,
            held_item: Some(ItemStack::new(1, 16, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();

    let open_pkt = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::OpenWindow { window_type, slot_count: 27, .. } if window_type == "minecraft:chest")
    });
    let Some(ServerPacket::OpenWindow { window_id, .. }) = open_pkt else {
        panic!("expected S2D OpenWindow for chest");
    };
    assert!(window_id >= 1);
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::WindowItems { window_id: wid, items } if *wid == window_id && items.len() == 27 + 36
    )).is_some());

    // Shift-click hotbar slot 0 (window slot 27 + 27 = 54) into chest slot 0!
    client
        .send(ClientPacket::ClickWindow {
            window_id,
            slot: 54,
            button: 0,
            action_number: 1,
            mode: 1, // QuickMove
            clicked_item: None,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { window_id: wid, slot: 0, item: Some(s) }
            if *wid == window_id as i8 && s.item_id == 1 && s.count == 16
    )).is_some());

    // Close window (C0D) then re-open chest -> item is still persisted in chest slot 0!
    client.send(ClientPacket::CloseWindow(window_id)).unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::WindowItems { window_id: 0, .. })).is_some());

    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: chest_pos,
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    let reopen_wid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::OpenWindow { window_type, .. } if window_type == "minecraft:chest")
    }) {
        Some(ServerPacket::OpenWindow { window_id: wid, .. }) => wid,
        _ => panic!("expected reopened chest window"),
    };
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::WindowItems { window_id: wid, items }
            if *wid == reopen_wid && items[0].as_ref().is_some_and(|s| s.item_id == 1 && s.count == 16)
    )).is_some());
    client.send(ClientPacket::CloseWindow(reopen_wid)).unwrap();

    // Sneak bypass: sneak (EntityAction 0) + hold Cobblestone -> places block ON TOP of chest!
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(4, 16, 0)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(p, ServerPacket::SetSlot { slot: 36, .. })).is_some());
    client
        .send(ClientPacket::EntityAction {
            entity_id: 1,
            action_id: 0, // Start sneaking
            action_param: 0,
        })
        .unwrap();
    let above_chest = BlockPos::new(2, 5, 0);
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: chest_pos,
            face: 1,
            held_item: Some(ItemStack::new(4, 16, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == above_chest && *state_id == block_states::COBBLESTONE
    )).is_some());

    drop(client);
    handle.shutdown();
}

#[test]
fn neighbor_support_pop_off_tall_grass_torch_double_plant_and_cactus() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, _rx1) = make_wave8_player(1, 10, "Gardener", 0, 5.5, 4.0, 5.5);
    players.insert(1, p1);
    let mut next_eid = 100;

    // 1. Dirt (3) under Tall Grass (31:1) -> breaking dirt pops off tall grass!
    let dirt_pos = BlockPos::new(10, 4, 10);
    let grass_pos = BlockPos::new(10, 5, 10);
    players.get_mut(&1).unwrap().x = 9.5;
    players.get_mut(&1).unwrap().z = 9.5;
    world.set_block(dirt_pos, 3 << 4);
    world.set_block(grass_pos, (31 << 4) | 1);
    handle_player_digging(1, 2, dirt_pos, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(dirt_pos), block_states::AIR);
    assert_eq!(
        world.get_block(grass_pos),
        block_states::AIR,
        "Tall Grass (31) must pop off when Dirt below is broken"
    );

    // 2. Wall Torch (50:1 attached to x-1) -> breaking wall block pops off torch & drops torch item (50)!
    let wall_pos = BlockPos::new(14, 5, 10);
    let torch_pos = BlockPos::new(15, 5, 10);
    players.get_mut(&1).unwrap().x = 13.5;
    players.get_mut(&1).unwrap().z = 9.5;
    world.set_block(wall_pos, 1 << 4);
    world.set_block(torch_pos, (50 << 4) | 1);
    world.dropped_items.clear();
    handle_player_digging(1, 2, wall_pos, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(torch_pos), block_states::AIR, "Wall Torch must pop off");
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 50),
        "Popped Torch must drop Torch item (50)"
    );

    // 3. Double Plant (175): breaking lower half clears upper half too!
    let dp_lo = BlockPos::new(18, 4, 10);
    let dp_hi = BlockPos::new(18, 5, 10);
    players.get_mut(&1).unwrap().x = 17.5;
    players.get_mut(&1).unwrap().z = 9.5;
    world.set_block(BlockPos::new(18, 3, 10), 2 << 4);
    world.set_block(dp_lo, (175 << 4) | 0);
    world.set_block(dp_hi, (175 << 4) | 8);
    handle_player_digging(1, 0, dp_lo, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(dp_lo), block_states::AIR);
    assert_eq!(
        world.get_block(dp_hi),
        block_states::AIR,
        "Breaking lower DoublePlant must pop off upper half"
    );

    // 4. Cactus (81): placing a solid block horizontally next to Cactus pops it off!
    let cact_pos = BlockPos::new(22, 4, 10);
    world.set_block(BlockPos::new(22, 3, 10), 12 << 4); // Sand below
    world.set_block(cact_pos, 81 << 4);
    world.set_block(BlockPos::new(23, 4, 10), 1 << 4);
    on_block_changed_in_dim(0, BlockPos::new(23, 4, 10), &mut world, &players, &mut next_eid);
    assert_eq!(
        world.get_block(cact_pos),
        block_states::AIR,
        "Adjacent solid block must pop off Cactus (81)"
    );
}

#[test]
fn falling_dragon_egg_onto_torch_drops_egg_item_via_entity_falling_block() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 10, "EggHunter", 0, 5.5, 4.0, 5.5);
    players.insert(1, p1);
    let mut next_eid = 200;

    // Setup: bedrock/grass at y=3, Torch (50:5) at y=4, Stone support at y=5, Dragon Egg (122) at y=6!
    let torch_pos = BlockPos::new(8, 4, 8);
    let support_pos = BlockPos::new(8, 5, 8);
    let egg_pos = BlockPos::new(8, 6, 8);
    world.set_block(torch_pos, (50 << 4) | 5);
    world.set_block(support_pos, 1 << 4);
    world.set_block(egg_pos, 122 << 4);
    while rx1.try_recv().is_ok() {}
    world.dropped_items.clear();

    // Break the support block at y=5 -> Dragon Egg schedules vanilla 5-tick fall (`BlockDragonEgg.tickRate() == 5`),
    // then spawns EntityFallingBlock(obj_type=70, data=122)!
    handle_player_digging(1, 2, support_pos, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(egg_pos) >> 4,
        122,
        "Dragon Egg must wait vanilla 5-tick delay before detaching"
    );
    world.world_age += 4;
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(egg_pos) >> 4,
        122,
        "Dragon Egg must still wait at tick 4"
    );
    world.world_age += 1;
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(egg_pos), block_states::AIR);
    assert_eq!(
        world.falling_blocks.len(),
        1,
        "Dragon Egg above air must spawn ActiveFallingBlock after 5-tick delay"
    );
    let mut saw_falling_egg_s0e = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::SpawnObject { obj_type: 70, data, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && (data & 0x0FFF) == 122
        {
            saw_falling_egg_s0e = true;
        }
    }
    assert!(
        saw_falling_egg_s0e,
        "Falling Dragon Egg must emit S0E SpawnObject(obj_type=70, data=122)"
    );

    // Tick falling blocks until the Dragon Egg falls through the air onto the Torch and breaks into item 122!
    for _ in 0..40 {
        if world.falling_blocks.is_empty() {
            break;
        }
        tick_falling_blocks(&mut world, &mut players, &mut next_eid);
    }
    assert!(world.falling_blocks.is_empty());
    assert_eq!(
        world.get_block(torch_pos) >> 4,
        50,
        "Torch must remain intact when Dragon Egg breaks on it"
    );
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 122),
        "Dragon Egg falling onto Torch must drop Dragon Egg item (122)!"
    );

    // Contrast: Dragon Egg placed DIRECTLY on top of a Torch (no air gap) must NOT fall (`BlockFalling.canFallInto(torch) == false`)!
    let direct_torch = BlockPos::new(12, 4, 8);
    let direct_egg = BlockPos::new(12, 5, 8);
    world.set_block(direct_torch, (50 << 4) | 5);
    world.set_block(direct_egg, 122 << 4);
    settle_falling_column(direct_egg, &mut world, &players, &mut next_eid);
    world.world_age += 5;
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    assert!(
        world.falling_blocks.is_empty(),
        "Dragon Egg resting directly on Torch with no air gap must NOT start falling"
    );
    assert_eq!(world.get_block(direct_egg) >> 4, 122);
}

#[test]
fn wave6_s1_skull_break_preserves_wither_type_and_skull_owner() {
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
    let (p1, _rx1) = make_wave8_player(1, 10, "Collector", 0, 0.5, 4.0, 0.5);
    players.insert(1, p1);
    let mut next_eid = 100;

    // 1. Wither Skeleton Skull (`skull_type = 1`)
    let wpos = BlockPos::new(2, 4, 0);
    world.set_block_in_dim(0, wpos, (144 << 4) | 1);
    world.skulls.insert(
        (0, wpos),
        SkullState {
            skull_type: 1,
            rot: 0,
            owner: None,
            extra_type: None,
        },
    );
    handle_player_digging(1, 2, wpos, &mut world, &mut players, &mut next_eid);
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 397 && d.stack.damage == 1),
        "Breaking Wither Skull block (144) must drop 397:1, not 397:0"
    );

    // 2. Player Head (`skull_type = 3`, `SkullOwner = "Notch"`)
    world.dropped_items.clear();
    let ppos = BlockPos::new(3, 4, 0);
    world.set_block_in_dim(0, ppos, (144 << 4) | 1);
    world.skulls.insert(
        (0, ppos),
        SkullState {
            skull_type: 3,
            rot: 4,
            owner: None,
            extra_type: Some("Notch".to_string()),
        },
    );
    handle_player_digging(1, 2, ppos, &mut world, &mut players, &mut next_eid);
    let player_head = world
        .dropped_items
        .iter()
        .find(|d| d.stack.item_id == 397 && d.stack.damage == 3)
        .expect("Breaking Player Head (144) must drop 397:3");
    assert_eq!(
        player_head.stack.nbt.as_ref().and_then(|n| n.get_string("SkullOwner")),
        Some("Notch"),
        "Breaking Player Head must preserve SkullOwner NBT"
    );
}

#[test]
fn pass40_sapling_growth_converts_grass_to_dirt_and_preserves_solid_blocks() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig::default(),
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let players: HashMap<u64, ConnectedPlayer> = HashMap::new();

    // 1. 1x1 Birch sapling on Grass (`2`) under an Obsidian block at dy=5:
    //    - Grass beneath trunk converts to Dirt (`3:0`, `WorldGenAbstractTree.func_175921_a`).
    //    - Obsidian at dy=5 is NEVER overwritten by trunk logs (`place_if_replaceable`).
    let base = BlockPos::new(10, 4, 10);
    world.set_block_in_dim(0, BlockPos::new(10, 3, 10), 2 << 4);
    world.set_block_in_dim(0, base, (6 << 4) | 2);
    let roof = BlockPos::new(10, 9, 10);
    world.set_block_in_dim(0, roof, 49 << 4); // Obsidian at dy=5
    grow_sapling_tree(0, base, 2, &mut world, &players);
    assert_eq!(
        world.get_block_in_dim(0, BlockPos::new(10, 3, 10)),
        3 << 4,
        "WorldGenAbstractTree.func_175921_a must convert Grass under trunk to Dirt"
    );
    assert_eq!(
        world.get_block_in_dim(0, roof),
        49 << 4,
        "Growing sapling trunk must NEVER overwrite non-replaceable Obsidian"
    );

    // 2. 2x2 Dark Oak saplings on Grass convert all 4 Grass blocks below to Dirt (`WorldGenHugeTrees.func_175927_a`).
    for ix in 0..=1 {
        for iz in 0..=1 {
            world.set_block_in_dim(0, BlockPos::new(30 + ix, 3, 30 + iz), 2 << 4);
            world.set_block_in_dim(0, BlockPos::new(30 + ix, 4, 30 + iz), (6 << 4) | 5);
        }
    }
    grow_sapling_tree(0, BlockPos::new(30, 4, 30), 5, &mut world, &players);
    for ix in 0..=1 {
        for iz in 0..=1 {
            assert_eq!(
                world.get_block_in_dim(0, BlockPos::new(30 + ix, 3, 30 + iz)),
                3 << 4,
                "2x2 tree growth must convert all 4 soil blocks beneath trunk to Dirt"
            );
        }
    }
}

#[test]
fn placement_respects_occupants_pass_through_blocks_and_float_edges() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig { superflat: true, gamemode: 0, ..Default::default() },
        Arc::new(SuperflatChunkProvider), None,
    );
    let (a, _rx) = make_wave8_player(1, 21, "Builder", 0, 5.5, 4.0, 5.5);
    let mut players = HashMap::from([(1, a)]);
    let mut next = 100;
    let base = BlockPos::new(5, 3, 7);
    let cell = BlockPos::new(5, 4, 7);
    world.set_block(base, 2 << 4);
    let eid = spawn_server_mob_in_dim(92, 0, 5.5, 4., 7.5, &mut world, &players, &mut next).unwrap();
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(1, 2, 0));
    handle_block_placement(1, base, 1, None, 8, 16, 8, &mut world, &mut players, &mut next);
    assert_eq!(world.get_block(cell), 0);
    assert_eq!(players[&1].held_item().unwrap().count, 2);
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(30, 2, 0));
    handle_block_placement(1, base, 1, None, 8, 16, 8, &mut world, &mut players, &mut next);
    assert_eq!(world.get_block(cell), 30 << 4);
    assert_eq!(players[&1].held_item().unwrap().count, 1);

    world.mobs.retain(|m| m.entity_id != eid);
    let (other, _other_rx) = make_wave8_player(2, 22, "Other", 0, 6.3, 4., 7.5);
    players.insert(2, other);
    assert!(placement_blocked_by_entity(&mut world, &players, 0, 1, 0, cell));
    players.get_mut(&2).unwrap().x = 6.30001;
    assert!(!placement_blocked_by_entity(&mut world, &players, 0, 1, 0, cell));
    players.get_mut(&2).unwrap().x = 5.5;
    players.get_mut(&2).unwrap().dimension = -1;
    assert!(!placement_blocked_by_entity(&mut world, &players, 0, 1, 0, cell));
}

#[test]
fn filled_bucket_uses_eye_ray_past_web_and_fire_tool_wears_without_support() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig { superflat: true, gamemode: 0, ..Default::default() },
        Arc::new(SuperflatChunkProvider), None,
    );
    let (mut a, _rx) = make_wave8_player(1, 21, "Builder", 0, 5.5, 4.0, 5.5);
    a.inventory[36] = Some(ItemStack::new(326, 1, 0));
    let mut players = HashMap::from([(1, a)]);
    let mut next = 100;
    let front = BlockPos::new(5, 5, 7);
    let behind = BlockPos::new(5, 5, 8);
    let near = BlockPos::new(5, 5, 6);
    world.set_block(front, 30 << 4);
    world.set_block(BlockPos::new(5, 5, 9), 1 << 4);
    handle_block_placement(1, front, 2, None, 8, 9, 0, &mut world, &mut players, &mut next);
    assert_eq!(players[&1].held_item().unwrap().item_id, 326);
    handle_block_placement(1, BlockPos::new(-1,-1,-1), -1, None, 0, 0, 0, &mut world, &mut players, &mut next);
    assert_eq!(world.get_block(near), 0);
    assert_eq!(world.get_block(behind), 8 << 4);
    assert_eq!(players[&1].held_item().unwrap().item_id, 325);

    world.set_block(front, 1 << 4);
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(259, 1, 12));
    handle_block_placement(1, front, 2, None, 8, 9, 0, &mut world, &mut players, &mut next);
    assert_eq!(world.get_block(near), 0);
    assert_eq!(players[&1].held_item().unwrap().damage, 13);
}
