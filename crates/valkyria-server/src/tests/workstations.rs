use super::*;

#[test]
fn wave4_server_crafting_3x3_enchanting_c11_and_anvil_rename() {
    let cfg = IntegratedServerConfig {
        world_name: "Wave4Containers".to_string(),
        gamemode: 0, // Survival
        superflat: true,
        allow_cheats: true,
        view_distance: 2,
        ..Default::default()
    };
    let handle = IntegratedServer::start_with_provider(cfg, Arc::new(SuperflatChunkProvider))
        .expect("start server");
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Crafter")
            .expect("connect");

    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08 initial pos");

    // 1. Crafting Table 3x3: craft Diamond Pickaxe (278) from 3 Diamonds (264) + 2 Sticks (280)
    client
        .send(ClientPacket::ChatMessage(
            "/setblock 2 4 0 crafting_table".to_string(),
        ))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(2, 4, 0) && (*state_id >> 4) == 58)
    })
    .expect("crafting table placed");

    client
        .send(ClientPacket::ChatMessage("/give @p diamond 3".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 264)
    })
    .expect("got diamonds");

    client
        .send(ClientPacket::ChatMessage("/give @p stick 2".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 280)
    })
    .expect("got sticks");

    // Open crafting table at (2, 4, 0)
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(2, 4, 0),
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    let craft_wid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::OpenWindow { window_type, .. } if window_type == "minecraft:crafting_table")
    })
    .expect("open crafting table")
    {
        ServerPacket::OpenWindow { window_id, .. } => window_id,
        _ => unreachable!(),
    };

    // In CraftingTable (upper_len=10), hotbar slots 0..9 map to window slots 37..46 (10+27+i).
    // Hotbar 0 (slot 37) = 3 Diamonds, Hotbar 1 (slot 38) = 2 Sticks.
    let mut act = 1i16;
    // Pick up 3 Diamonds from slot 37, right-click (button=1) 1 each into slots 1, 2, 3
    for &(slot, btn) in &[(37i16, 0i8), (1, 1), (2, 1), (3, 1)] {
        client
            .send(ClientPacket::ClickWindow {
                window_id: craft_wid,
                slot,
                button: btn,
                action_number: act,
                mode: 0,
                clicked_item: None,
            })
            .unwrap();
        act += 1;
    }
    // Pick up 2 Sticks from slot 38, right-click 1 each into slots 5, 8
    for &(slot, btn) in &[(38i16, 0i8), (5, 1), (8, 1)] {
        client
            .send(ClientPacket::ClickWindow {
                window_id: craft_wid,
                slot,
                button: btn,
                action_number: act,
                mode: 0,
                clicked_item: None,
            })
            .unwrap();
        act += 1;
    }
    // Verify slot 0 contains Diamond Pickaxe (278) via incremental S2F SetSlot!
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SetSlot { window_id, slot: 0, item: Some(s) }
                if *window_id == craft_wid as i8 && s.item_id == 278 && s.count == 1
        ))
        .is_some(),
        "3x3 crafting grid must compute Diamond Pickaxe (278) in slot 0"
    );

    // Take crafted output from slot 0 -> cursor gets 278 and ingredients consumed!
    client
        .send(ClientPacket::ClickWindow {
            window_id: craft_wid,
            slot: 0,
            button: 0,
            action_number: act,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    act += 1;
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SetSlot { window_id: -1, slot: -1, item: Some(s) }
                if s.item_id == 278
        ))
        .is_some(),
        "cursor must receive crafted Diamond Pickaxe"
    );
    // Place crafted pickaxe into hotbar slot 37 and close window
    client
        .send(ClientPacket::ClickWindow {
            window_id: craft_wid,
            slot: 37,
            button: 0,
            action_number: act,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    act += 1;
    client.send(ClientPacket::CloseWindow(craft_wid)).unwrap();

    // 2. Enchanting Table (`0x11 EnchantItem`): place table + bookshelves, enchant Pickaxe!
    client
        .send(ClientPacket::ChatMessage(
            "/setblock 0 4 3 enchanting_table".to_string(),
        ))
        .unwrap();
    for &(bx, bz) in &[(-2, 3), (2, 3), (0, 5), (-2, 5), (2, 5)] {
        client
            .send(ClientPacket::ChatMessage(format!(
                "/setblock {bx} 4 {bz} bookshelf"
            )))
            .unwrap();
    }
    client
        .send(ClientPacket::ChatMessage("/xp 30L @p".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetExperience { level, .. } if *level >= 30)
    })
    .expect("received 30 XP levels");
    client
        .send(ClientPacket::ChatMessage("/give @p dye 5 4".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 351 && s.damage == 4)
    })
    .expect("received lapis");

    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(0, 4, 3),
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    let ench_wid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::OpenWindow { window_type, .. } if window_type == "minecraft:enchanting_table")
    })
    .expect("open enchanting table")
    {
        ServerPacket::OpenWindow { window_id, .. } => window_id,
        _ => unreachable!(),
    };

    // In EnchantingTable (upper_len=2), hotbar 0 = slot 29 (2+27+0), hotbar 1 = slot 30 (lapis).
    for &(s, d) in &[(29i16, 0i16), (30i16, 1i16)] {
        client
            .send(ClientPacket::ClickWindow {
                window_id: ench_wid,
                slot: s,
                button: 0,
                action_number: act,
                mode: 0,
                clicked_item: None,
            })
            .unwrap();
        act += 1;
        client
            .send(ClientPacket::ClickWindow {
                window_id: ench_wid,
                slot: d,
                button: 0,
                action_number: act,
                mode: 0,
                clicked_item: None,
            })
            .unwrap();
        act += 1;
    }
    // Wait for S31 WindowProperty prop 2 > 0 (bookshelf-boosted cost)
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::WindowProperty { window_id, property: 2, value }
                if *window_id == ench_wid && *value >= 10
        ))
        .is_some(),
        "Enchanting Table must send S31 bookshelf-scaled XP cost"
    );

    // Send C11 EnchantItem(slot=0) -> applies `ench` NBT, deducts 1 level & 1 lapis!
    client
        .send(ClientPacket::EnchantItem {
            window_id: ench_wid,
            enchantment: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SetExperience { level, .. } if *level == 29
        ))
        .is_some(),
        "C11 EnchantItem(0) must deduct 1 XP level via S1F"
    );
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::WindowItems { window_id, items }
                if *window_id == ench_wid
                    && items.first().and_then(|s| s.as_ref()).is_some_and(|s| {
                        s.item_id == 278 && !extract_enchantments(s).is_empty()
                    })
                    && items.get(1).and_then(|s| s.as_ref()).is_some_and(|l| l.count == 4)
        ))
        .is_some(),
        "C11 EnchantItem must apply real ench NBT and consume lapis"
    );
    // Move enchanted pickaxe back to hotbar 0 (slot 29) and close
    for &slot in &[0i16, 29] {
        client
            .send(ClientPacket::ClickWindow {
                window_id: ench_wid,
                slot,
                button: 0,
                action_number: act,
                mode: 0,
                clicked_item: None,
            })
            .unwrap();
        act += 1;
    }
    client.send(ClientPacket::CloseWindow(ench_wid)).unwrap();

    // 3. Anvil (`C17 MC|ItemName`): rename enchanted pickaxe to "WorldBreaker"
    client
        .send(ClientPacket::ChatMessage("/setblock -2 4 0 anvil".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(-2, 4, 0) && (*state_id >> 4) == 145)
    })
    .expect("anvil placed");
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-2, 4, 0),
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    let anvil_wid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::OpenWindow { window_type, .. } if window_type == "minecraft:anvil")
    })
    .expect("open anvil")
    {
        ServerPacket::OpenWindow { window_id, .. } => window_id,
        _ => unreachable!(),
    };
    // In Anvil (upper_len=3), hotbar 0 = slot 30 (3+27+0). Move pickaxe into slot 0.
    for &slot in &[30i16, 0] {
        client
            .send(ClientPacket::ClickWindow {
                window_id: anvil_wid,
                slot,
                button: 0,
                action_number: act,
                mode: 0,
                clicked_item: None,
            })
            .unwrap();
        act += 1;
    }
    client
        .send(valkyria_protocol::packets::c17_item_name("WorldBreaker"))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SetSlot { window_id, slot: 2, item: Some(s) }
                if *window_id == anvil_wid as i8
                    && s.nbt.as_ref()
                        .and_then(|n| n.get_compound("display"))
                        .and_then(|d| d.get_string("Name"))
                        == Some("WorldBreaker")
        ))
        .is_some(),
        "Anvil MC|ItemName must produce renamed output in slot 2"
    );
    // Take output from slot 2 -> verify XP cost deducted & renamed item in cursor!
    client
        .send(ClientPacket::ClickWindow {
            window_id: anvil_wid,
            slot: 2,
            button: 0,
            action_number: act,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SetSlot { window_id: -1, slot: -1, item: Some(s) }
                if s.item_id == 278
                    && s.nbt.as_ref()
                        .and_then(|n| n.get_compound("display"))
                        .and_then(|d| d.get_string("Name"))
                        == Some("WorldBreaker")
        ))
        .is_some(),
        "Taking Anvil output must place renamed item onto cursor"
    );

    drop(client);
    handle.shutdown();
}

#[test]
fn wave4_brewing_hopper_beacon_and_dispenser() {
    // 1. Direct 400-tick Brewing Stand state machine test (Water -> Awkward -> Swiftness -> Splash Swiftness)
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let players_empty: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let bpos = BlockPos::new(1, 5, 1);
    world.set_block(bpos, 117 << 4);
    {
        let inv = world.get_or_init_tile_inventory(bpos, 4);
        inv[0] = Some(ItemStack::new(373, 1, 0)); // Water Bottle
        inv[3] = Some(ItemStack::new(372, 1, 0)); // Nether Wart
    }
    for _ in 0..401 {
        tick_brewing(&mut world, &players_empty);
    }
    assert_eq!(
        world.tile_inventories[&(0, bpos)][0].as_ref().map(|s| s.damage),
        Some(16),
        "Water + Nether Wart must brew Awkward Potion (373:16)"
    );
    // Step 2: Awkward + Sugar (353) -> Swiftness (8194)
    world.get_or_init_tile_inventory(bpos, 4)[3] = Some(ItemStack::new(353, 1, 0));
    for _ in 0..401 {
        tick_brewing(&mut world, &players_empty);
    }
    assert_eq!(
        world.tile_inventories[&(0, bpos)][0].as_ref().map(|s| s.damage),
        Some(8194),
        "Awkward + Sugar must brew Swiftness (373:8194)"
    );
    // Step 3: Swiftness + Gunpowder (289) -> Splash Swiftness (16386)
    world.get_or_init_tile_inventory(bpos, 4)[3] = Some(ItemStack::new(289, 1, 0));
    for _ in 0..401 {
        tick_brewing(&mut world, &players_empty);
    }
    assert_eq!(
        world.tile_inventories[&(0, bpos)][0].as_ref().map(|s| s.damage),
        Some(16386),
        "Swiftness + Gunpowder must brew Splash Swiftness (373:16386)"
    );

    // 2. Beacon Pyramid validation (levels 1..=4)
    let beacon_pos = BlockPos::new(10, 8, 10);
    world.set_block(beacon_pos, 138 << 4);
    for dx in -1..=1 {
        for dz in -1..=1 {
            world.set_block(BlockPos::new(10 + dx, 7, 10 + dz), 42 << 4); // Iron Block
        }
    }
    assert_eq!(compute_beacon_pyramid_levels(0, beacon_pos, &mut world), 1);

    // 3. Live integrated server test: Hopper pull/push + Dispenser Arrow + Beacon MC|Beacon S1D!
    let cfg = IntegratedServerConfig {
        world_name: "Wave4Machines".to_string(),
        gamemode: 1,
        superflat: true,
        allow_cheats: true,
        view_distance: 2,
        ..Default::default()
    };
    let handle = IntegratedServer::start_with_provider(cfg, Arc::new(SuperflatChunkProvider))
        .expect("start server");
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Engineer")
            .expect("connect");
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08 initial pos");

    // Setup: Chest(2,6,0) -> Hopper(2,5,0 meta=0 down) -> Chest(2,4,0)
    for cmd in [
        "/setblock 2 4 0 chest",
        "/setblock 2 5 0 hopper 0",
        "/setblock 2 6 0 chest",
        "/give @p diamond 2",
    ] {
        client
            .send(ClientPacket::ChatMessage(cmd.to_string()))
            .unwrap();
    }
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 264)
    })
    .expect("got diamond");

    // Open top chest (2,6,0) and put diamond into slot 0
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(2, 6, 0),
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    let top_wid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::OpenWindow { window_type, .. } if window_type == "minecraft:chest")
    })
    .expect("open top chest")
    {
        ServerPacket::OpenWindow { window_id, .. } => window_id,
        _ => unreachable!(),
    };
    // In single chest (upper_len=27), hotbar 0 = slot 54 (27+27+0).
    client
        .send(ClientPacket::ClickWindow {
            window_id: top_wid,
            slot: 54,
            button: 0,
            action_number: 1,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    client
        .send(ClientPacket::ClickWindow {
            window_id: top_wid,
            slot: 0,
            button: 0,
            action_number: 2,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    client.send(ClientPacket::CloseWindow(top_wid)).unwrap();

    // Wait ~1.1s for hopper (8-tick cadence) to pull from top chest and push to bottom chest!
    thread::sleep(Duration::from_millis(1100));
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(2, 4, 0),
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    let bot_wid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::OpenWindow { window_type, .. } if window_type == "minecraft:chest")
    })
    .expect("open bottom chest")
    {
        ServerPacket::OpenWindow { window_id, .. } => window_id,
        _ => unreachable!(),
    };
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::WindowItems { window_id, items }
                if *window_id == bot_wid
                    && items[..27].iter().any(|s| s.as_ref().is_some_and(|i| i.item_id == 264))
        ))
        .is_some(),
        "Hopper must transfer Diamond from top chest to bottom chest"
    );
    client.send(ClientPacket::CloseWindow(bot_wid)).unwrap();

    // Dispenser firing Arrow on redstone power
    client
        .send(ClientPacket::ChatMessage(
            "/setblock -2 4 0 dispenser 5".to_string(),
        ))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/give @p arrow 4".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 262)
    })
    .expect("got arrows");
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-2, 4, 0),
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    let disp_wid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::OpenWindow { window_type, .. } if window_type == "minecraft:dispenser")
    })
    .expect("open dispenser")
    {
        ServerPacket::OpenWindow { window_id, .. } => window_id,
        _ => unreachable!(),
    };
    // Dispenser upper_len=9 -> hotbar 0 = slot 36 (9+27+0).
    client
        .send(ClientPacket::ClickWindow {
            window_id: disp_wid,
            slot: 36,
            button: 0,
            action_number: 3,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    client
        .send(ClientPacket::ClickWindow {
            window_id: disp_wid,
            slot: 0,
            button: 0,
            action_number: 4,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    client.send(ClientPacket::CloseWindow(disp_wid)).unwrap();
    client
        .send(ClientPacket::ChatMessage(
            "/setblock -3 4 0 redstone_block".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SpawnObject { obj_type: 60, .. }
        ))
        .is_some(),
        "Powered Dispenser must shoot Arrow (`S0E obj_type=60`)"
    );

    drop(client);
    handle.shutdown();
}

#[test]
fn wave12b_brewing_enchanting_c10_villager_reach_shiftclick_achievements() {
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
    let (p1, rx1) = make_wave8_player(1, 10, "ParityTester", 0, 0.5, 4.0, 0.5);
    players.insert(1, p1);
    let mut next_eid = 100;

    // 1. Brewing Stand:
    //    (a) Shift-click stacked Glass Bottles (374 x 16) -> whole stack moves into slot 0!
    //    (b) Every-tick S31(prop=0, brew_time) emitted while brewing!
    //    (c) Right-click & Q in slots 0..4 take/drop FULL stack!
    //    (d) Taking brewed potion (373:16) from slot 0 grants `achievement.potion`!
    let bpos = BlockPos::new(1, 4, 0);
    world.set_block(bpos, 117 << 4);
    open_container_for_player(1, bpos, 117, &mut world, &mut players);
    let bwid = players[&1].open_window.as_ref().unwrap().window_id;
    // Hotbar 0 in Brewing Stand (upper_len=4) is slot 4 + 27 = 31
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, bwid, 31, Some(ItemStack::new(374, 16, 0)));
    handle_click_window(1, bwid, 31, 0, 1, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        get_window_slot(&players[&1], &world, bwid, 0).map(|s| (s.item_id, s.count)),
        Some((374, 16)),
        "Shift-clicking stacked Glass Bottles must move whole stack into Brewing Stand slot 0"
    );
    // Right-click (button=1) on stacked Glass Bottles in slot 0 takes FULL stack (16, not 8)!
    handle_click_window(1, bwid, 0, 1, 2, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| (s.item_id, s.count)),
        Some((374, 16)),
        "Brewing Stand right-click must take FULL stack per TileEntityBrewingStand.decrStackSize"
    );
    assert!(get_window_slot(&players[&1], &world, bwid, 0).is_none());
    players.get_mut(&1).unwrap().cursor = None;

    // Mode 4 `Q` (button=0) on stacked Nether Wart in slot 3 drops FULL stack!
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, bwid, 3, Some(ItemStack::new(372, 10, 0)));
    world.dropped_items.clear();
    handle_click_window(1, bwid, 3, 0, 3, 4, &mut world, &mut players, &mut next_eid);
    assert!(get_window_slot(&players[&1], &world, bwid, 3).is_none());
    assert_eq!(
        world.dropped_items.last().map(|d| (d.stack.item_id, d.stack.count)),
        Some((372, 10)),
        "Brewing Stand Q drop must drop FULL stack per TileEntityBrewingStand.decrStackSize"
    );

    // Mode 2 hotbar swap of stacked Glass Bottles (374 x 12) into empty Brewing Stand slot 0 succeeds (ignoring slot_limit=1)!
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, bwid, 31, Some(ItemStack::new(374, 12, 0)));
    handle_click_window(1, bwid, 0, 0, 4, 2, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        get_window_slot(&players[&1], &world, bwid, 0).map(|s| (s.item_id, s.count)),
        Some((374, 12)),
        "Mode 2 hotbar swap must not reject by slot_limit when slot accepts item"
    );

    // Every-tick S31(prop=0, brew_time) + achievement.potion on taking brewed potion!
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, bwid, 0, Some(ItemStack::new(373, 1, 0))); // Water Bottle
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, bwid, 3, Some(ItemStack::new(372, 1, 0))); // Nether Wart
    while rx1.try_recv().is_ok() {}
    for _ in 0..5 {
        tick_brewing(&mut world, &players);
    }
    let mut brew_props: Vec<i16> = Vec::new();
    while let Ok(cmd) = rx1.try_recv() {
        if let WriterCmd::Send(pkt) = cmd
            && pkt.id == 0x31
            && pkt.payload.len() >= 5
            && pkt.payload[0] == bwid
        {
            let val = i16::from_be_bytes([pkt.payload[3], pkt.payload[4]]);
            brew_props.push(val);
        }
    }
    assert_eq!(
        brew_props,
        vec![400, 399, 398, 397, 396],
        "Brewing Stand must emit S31(prop=0, brew_time) EVERY tick while brewing"
    );
    // Finish brewing -> Awkward Potion (373:16) -> take out -> achievement.potion!
    for _ in 0..396 {
        tick_brewing(&mut world, &players);
    }
    assert_eq!(get_window_slot(&players[&1], &world, bwid, 0).map(|s| s.damage), Some(16));
    handle_click_window(1, bwid, 0, 0, 5, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].achievements.get("achievement.potion"),
        Some(&1),
        "Taking a brewed potion from Brewing Stand slot 0..3 must grant achievement.potion"
    );
    handle_close_window(1, bwid, &mut world, &mut players, &mut next_eid);

    // 2. Player inventory:
    //    (a) Pumpkin (86) & Skull (397) do NOT auto-equip to helmet slot 5 on shift-click!
    //    (b) Mode 1 `slot == -999` drops cursor stack!
    //    (c) Mode 2 bumped hotbar item merges into existing partial stack first!
    {
        let p = players.get_mut(&1).unwrap();
        p.inventory = vec![None; PLAYER_INVENTORY_SLOTS];
        p.cursor = None;
        p.inventory[36] = Some(ItemStack::new(86, 1, 0)); // Pumpkin
        p.inventory[37] = Some(ItemStack::new(397, 1, 0)); // Skull
    }
    handle_click_window(1, 0, 36, 0, 6, 1, &mut world, &mut players, &mut next_eid);
    assert!(players[&1].inventory[5].is_none(), "Shift-clicking Pumpkin MUST NOT auto-equip to slot 5");
    assert_eq!(players[&1].inventory[9].as_ref().map(|s| s.item_id), Some(86));
    handle_click_window(1, 0, 37, 0, 7, 1, &mut world, &mut players, &mut next_eid);
    assert!(players[&1].inventory[5].is_none(), "Shift-clicking Skull MUST NOT auto-equip to slot 5");
    assert_eq!(players[&1].inventory[10].as_ref().map(|s| s.item_id), Some(397));

    // Mode 1 `slot == -999` drops cursor stack
    players.get_mut(&1).unwrap().cursor = Some(ItemStack::new(264, 4, 0));
    world.dropped_items.clear();
    handle_click_window(1, 0, -999, 0, 8, 1, &mut world, &mut players, &mut next_eid);
    assert!(players[&1].cursor.is_none());
    assert_eq!(
        world.dropped_items.last().map(|d| (d.stack.item_id, d.stack.count)),
        Some((264, 4)),
        "Mode 1 slot == -999 must drop cursor stack"
    );

    // Mode 2 bumped hotbar item merges into existing partial stack before empty slot!
    let cpos = BlockPos::new(2, 4, 0);
    world.set_block(cpos, 54 << 4);
    open_container_for_player(1, cpos, 54, &mut world, &mut players);
    let cwid = players[&1].open_window.as_ref().unwrap().window_id;
    {
        let p = players.get_mut(&1).unwrap();
        p.inventory = vec![None; PLAYER_INVENTORY_SLOTS];
        p.inventory[36] = Some(ItemStack::new(1, 5, 0)); // Hotbar 0: Stone x5
        p.inventory[37] = Some(ItemStack::new(1, 10, 0)); // Hotbar 1: Stone x10 (partial!)
    }
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, cwid, 0, Some(ItemStack::new(264, 1, 0))); // Diamond in chest slot 0
    handle_click_window(1, cwid, 0, 0, 9, 2, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| s.item_id), Some(264));
    assert_eq!(
        players[&1].inventory[37].as_ref().map(|s| (s.item_id, s.count)),
        Some((1, 15)),
        "Mode 2 bumped hotbar stack must merge into existing partial stack before empty slot"
    );
    handle_close_window(1, cwid, &mut world, &mut players, &mut next_eid);

    // 3. Unchested Horse (upper_len == 2): shift-click non-saddle/non-armor item is NO-OP!
    let heid = 777;
    world.horse_inventories.insert(heid, vec![None; 2]);
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(4, 16, 0)); // Cobblestone in hotbar 0
    players.get_mut(&1).unwrap().open_window = Some(OpenContainer {
        window_id: 11,
        dimension: 0,
        kind: OpenContainerKind::Horse { entity_id: heid },
        upper_len: 2,
    });
    // Hotbar 0 in Horse (upper_len=2) is slot 2 + 27 = 29
    handle_click_window(1, 11, 29, 0, 10, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| (s.item_id, s.count)),
        Some((4, 16)),
        "Unchested Horse shift-click must be a no-op (NOT main<->hotbar fallback)"
    );
    handle_close_window(1, 11, &mut world, &mut players, &mut next_eid);

    // 4. Enchanting Table:
    //    (a) Stacked Books (340 x 2) cannot be enchanted!
    //    (b) Shift-clicking named `count > 1` item into slot 0 strips NBT!
    //    (c) Creative enchanting STILL deducts XP levels!
    let epos = BlockPos::new(3, 4, 0);
    world.set_block(epos, 116 << 4);
    open_container_for_player(1, epos, 116, &mut world, &mut players);
    let ewid = players[&1].open_window.as_ref().unwrap().window_id;
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, ewid, 0, Some(ItemStack::new(340, 2, 0)));
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, ewid);
    if let Some(ref win) = players[&1].open_window
        && let OpenContainerKind::EnchantingTable { levels, .. } = win.kind
    {
        assert_eq!(levels, [0, 0, 0], "Stacked Books (count > 1) must produce zero enchanting offers");
    }
    // Shift-click named stack of 2 Books into empty slot 0 -> strips NBT!
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, ewid, 0, None);
    let mut named_books = ItemStack::new(340, 2, 0);
    let mut disp = NbtCompound::new();
    disp.set_string("Name", "Tome");
    let mut bn = NbtCompound::new();
    bn.set_compound("display", disp);
    named_books.nbt = Some(bn);
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, ewid, 29, Some(named_books));
    handle_click_window(1, ewid, 29, 0, 11, 1, &mut world, &mut players, &mut next_eid);
    let shifted = get_window_slot(&players[&1], &world, ewid, 0).expect("1 book placed in slot 0");
    assert_eq!((shifted.item_id, shifted.count), (340, 1));
    assert!(shifted.nbt.is_none(), "Shift-clicking count > 1 item into Enchanting slot 0 must strip NBT");

    // Creative enchanting deducts XP levels!
    players.get_mut(&1).unwrap().gamemode = 1;
    players.get_mut(&1).unwrap().xp_level = 30;
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, ewid, 0, Some(ItemStack::new(276, 1, 0)));
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, ewid);
    handle_enchant_item(1, ewid, 0, &mut world, &mut players);
    assert_eq!(
        players[&1].xp_level, 29,
        "Enchanting in Creative mode must still deduct button+1 XP levels per ContainerEnchantment.java:185"
    );
    handle_close_window(1, ewid, &mut world, &mut players, &mut next_eid);

    // 5. C10 CreativeInventoryAction validation, 4800-tick creative drop age, and 2x2 craft refresh!
    players.get_mut(&1).unwrap().gamemode = 1;
    players.get_mut(&1).unwrap().inventory = vec![None; PLAYER_INVENTORY_SLOTS];
    // Reject negative damage, 0 count, >64 count
    handle_creative_inventory_action(1, 36, Some(ItemStack::new(1, 1, -1)), &mut world, &mut players, &mut next_eid);
    handle_creative_inventory_action(1, 36, Some(ItemStack::new(1, 0, 0)), &mut world, &mut players, &mut next_eid);
    handle_creative_inventory_action(1, 36, Some(ItemStack::new(1, 65, 0)), &mut world, &mut players, &mut next_eid);
    assert!(players[&1].inventory[36].is_none(), "C10 must reject invalid damage/count");
    // Drop via slot < 0 sets age_ticks == 4800
    world.dropped_items.clear();
    handle_creative_inventory_action(1, -1, Some(ItemStack::new(1, 4, 0)), &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.dropped_items.last().map(|d| d.age_ticks),
        Some(4800),
        "C10 slot < 0 creative drop must set age_ticks = 4800"
    );
    // Setting 2x2 slot 1 refreshes slot 0 (1 Oak Log -> 4 Oak Planks)
    handle_creative_inventory_action(1, 1, Some(ItemStack::new(17, 1, 0)), &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].inventory[0].as_ref().map(|s| (s.item_id, s.count)),
        Some((5, 4)),
        "C10 setting 2x2 craft slot 1..=4 must refresh craft output slot 0"
    );

    // 6. Crafting Table reach & block validation (`tick_validate_open_windows`)
    let ct_pos = BlockPos::new(2, 4, 0);
    world.set_block(ct_pos, 58 << 4);
    open_container_for_player(1, ct_pos, 58, &mut world, &mut players);
    tick_validate_open_windows(&mut world, &mut players, &mut next_eid);
    assert!(players[&1].open_window.is_some(), "Crafting Table within 8 blocks & block==58 stays open");
    // Move > 8 blocks away -> auto-closed!
    players.get_mut(&1).unwrap().x = 20.0;
    tick_validate_open_windows(&mut world, &mut players, &mut next_eid);
    assert!(players[&1].open_window.is_none(), "Crafting Table > 8 blocks away must auto-close");
    // Break Crafting Table block -> auto-closed!
    players.get_mut(&1).unwrap().x = 0.5;
    open_container_for_player(1, ct_pos, 58, &mut world, &mut players);
    world.set_block(ct_pos, 0);
    tick_validate_open_windows(&mut world, &mut players, &mut next_eid);
    assert!(players[&1].open_window.is_none(), "Broken Crafting Table block must auto-close");

    // 7. Villager Trade Matching:
    //    (a) Single-item trade (`buy_b == None`) rejects non-empty second input slot!
    //    (b) Required NBT checked via subset match!
    //    (c) `selected_trade == 0` scans ALL offers (matches offer index 1 & increments offers[1].uses)!
    let mut req_named_emerald = ItemStack::new(388, 1, 0);
    let mut edisp = NbtCompound::new();
    edisp.set_string("Name", "Royal");
    let mut enbt = NbtCompound::new();
    enbt.set_compound("display", edisp);
    req_named_emerald.nbt = Some(enbt);

    let v_offers = vec![
        MerchantTrade {
            buy_a: req_named_emerald.clone(),
            buy_b: None,
            sell: ItemStack::new(264, 1, 0),
            uses: 0,
            max_uses: 7,
        },
        MerchantTrade {
            buy_a: ItemStack::new(296, 10, 0), // 10 Wheat -> 1 Emerald
            buy_b: None,
            sell: ItemStack::new(388, 1, 0),
            uses: 0,
            max_uses: 7,
        },
    ];
    players.get_mut(&1).unwrap().open_window = Some(OpenContainer {
        window_id: 14,
        dimension: 0,
        kind: OpenContainerKind::Villager {
            entity_id: 900,
            slots: vec![Some(ItemStack::new(296, 10, 0)), Some(ItemStack::new(3, 1, 0)), None],
            selected_trade: 0,
            offers: v_offers,
        },
        upper_len: 3,
    });
    // Extra Dirt in slot 1 rejects single-item trade!
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, 14);
    assert!(
        get_window_slot(&players[&1], &world, 14, 2).is_none(),
        "Single-item Villager trade (buy_b == None) MUST reject non-empty second input slot"
    );
    // Clear slot 1 -> selected_trade==0 scans all offers and matches offer[1] (10 Wheat -> 1 Emerald)!
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, 14, 1, None);
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, 14);
    assert_eq!(
        get_window_slot(&players[&1], &world, 14, 2).map(|s| s.item_id),
        Some(388),
        "selected_trade == 0 must scan all offers and match offer index 1"
    );
    // Take trade output -> increments offers[1].uses (NOT offers[0].uses!)
    players.get_mut(&1).unwrap().cursor = None;
    handle_click_window(1, 14, 2, 0, 12, 0, &mut world, &mut players, &mut next_eid);
    if let Some(ref win) = players[&1].open_window
        && let OpenContainerKind::Villager { ref offers, .. } = win.kind
    {
        assert_eq!((offers[0].uses, offers[1].uses), (0, 1));
    }
    // Required NBT on offer[0]: plain emerald rejected, matching-NBT emerald accepted!
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, 14, 0, Some(ItemStack::new(388, 1, 0)));
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, 14);
    assert!(
        get_window_slot(&players[&1], &world, 14, 2).is_none(),
        "Villager trade requiring NBT must reject plain item"
    );
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, 14, 0, Some(req_named_emerald));
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, 14);
    assert_eq!(get_window_slot(&players[&1], &world, 14, 2).map(|s| s.item_id), Some(264));
    handle_close_window(1, 14, &mut world, &mut players, &mut next_eid);

    // 8. Furnace `cookFish` (not `diamonds`) & Crafting achievements!
    let fpos = BlockPos::new(4, 4, 0);
    world.set_block(fpos, 61 << 4);
    open_container_for_player(1, fpos, 61, &mut world, &mut players);
    let fwid = players[&1].open_window.as_ref().unwrap().window_id;
    players.get_mut(&1).unwrap().cursor = None;
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, fwid, 2, Some(ItemStack::new(350, 1, 0))); // Cooked Fish
    handle_click_window(1, fwid, 2, 0, 13, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].achievements.get("achievement.cookFish"), Some(&1));
    players.get_mut(&1).unwrap().cursor = None;
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, fwid, 2, Some(ItemStack::new(264, 1, 0))); // Diamond
    handle_click_window(1, fwid, 2, 0, 14, 0, &mut world, &mut players, &mut next_eid);
    assert!(
        !players[&1].achievements.contains_key("achievement.diamonds"),
        "Furnace output must NOT grant achievement.diamonds"
    );
    // Crafting achievements helper check:
    let p_ach = players.get_mut(&1).unwrap();
    p_ach.achievements.clear();
    grant_crafted_item_achievement(p_ach, 290, 0, 1); // Wooden Hoe
    grant_crafted_item_achievement(p_ach, 297, 0, 1); // Bread
    grant_crafted_item_achievement(p_ach, 274, 0, 1); // Stone Pickaxe -> buildPickaxe + buildBetterPickaxe
    grant_crafted_item_achievement(p_ach, 268, 0, 1); // Wooden Sword
    grant_crafted_item_achievement(p_ach, 116, 0, 1); // Enchanting Table
    grant_crafted_item_achievement(p_ach, 47, 0, 1); // Bookshelf
    grant_crafted_item_achievement(p_ach, 322, 1, 1); // Enchanted Golden Apple
    for ach in [
        "achievement.buildHoe",
        "achievement.makeBread",
        "achievement.buildPickaxe",
        "achievement.buildBetterPickaxe",
        "achievement.buildSword",
        "achievement.enchantments",
        "achievement.bookcase",
        "achievement.overpowered",
    ] {
        assert_eq!(p_ach.achievements.get(ach), Some(&1), "Missing crafting achievement {ach}");
    }
}

#[test]
fn pass11_containers_furnace_brewing_beacon_enchant_and_merchant_1to1() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, _rx1) = make_wave8_player(1, 10, "Pass11Crafter", 0, 10.5, 10.0, 10.5);
    players.insert(1, p1);
    let mut next_eid = 100;

    // 1. `TileEntityFurnace.java:172-200`: Unlit furnace with Empty Bucket (325) in slot 1 + input in slot 0
    //    resets `cook_time = 0` immediately instead of decaying -2; empty slot 1 decays by -2!
    let fpos = BlockPos::new(5, 4, 5);
    world.set_block(fpos, (61 << 4) | 2);
    {
        let inv = world.get_or_init_tile_inventory_in_dim(0, fpos, 3);
        inv[0] = Some(ItemStack::new(15, 1, 0)); // Iron Ore
        inv[1] = None;
    }
    world.furnaces.insert((0, fpos), FurnaceState {
        burn_time: 0,
        burn_duration: 200,
        cook_time: 50,
        total_cook_time: 200,
    });
    tick_furnaces(&mut world, &players);
    assert_eq!(
        world.furnaces[&(0, fpos)].cook_time,
        48,
        "Unlit furnace with empty fuel slot must decay cook_time by -2 (`TileEntityFurnace.java:199`)"
    );
    // Put non-fuel Empty Bucket (325) into slot 1 while input slot 0 is present -> resets cook_time to 0!
    world.get_or_init_tile_inventory_in_dim(0, fpos, 3)[1] = Some(ItemStack::new(325, 1, 0));
    tick_furnaces(&mut world, &players);
    assert_eq!(
        world.furnaces[&(0, fpos)].cook_time,
        0,
        "Unlit furnace with both slot 0 & slot 1 occupied by non-fuel must reset cook_time to 0 (`TileEntityFurnace.java:172-197`)"
    );

    // 2. `TileEntityBrewingStand.java:51-85`: Brewing Stand only in `tile_inventories` (never opened via GUI)
    //    still brews AND updates `HAS_BOTTLE` block metadata bits (`0x01`) on tick!
    let bpos = BlockPos::new(6, 4, 5);
    world.set_block(bpos, 117 << 4);
    world.brewing_stands.remove(&(0, bpos)); // Simulate hopper-fed / loaded stand not yet in `brewing_stands`
    {
        let inv = world.get_or_init_tile_inventory_in_dim(0, bpos, 4);
        inv[0] = Some(ItemStack::new(373, 1, 0)); // Water Bottle
        inv[3] = Some(ItemStack::new(372, 1, 0)); // Nether Wart
    }
    tick_brewing(&mut world, &players);
    assert_eq!(
        world.brewing_stands.get(&(0, bpos)).map(|s| s.brew_time),
        Some(400),
        "Brewing Stand in tile_inventories must start brewing even if never opened via GUI"
    );
    assert_eq!(
        world.get_block(bpos) & 0x0F,
        1,
        "tick_brewing must sync HAS_BOTTLE block metadata bit 0 (`TileEntityBrewingStand.java:70-83`)"
    );

    // 3. `TileEntityBeacon.java:71, 158-163`: Full tier-4 pyramid grants `achievement.fullBeacon` AND sets `ambient = true`!
    let beacon_pos = BlockPos::new(10, 9, 10);
    for layer in 1..=4i32 {
        for dx in -layer..=layer {
            for dz in -layer..=layer {
                world.set_block(
                    BlockPos::new(beacon_pos.x + dx, beacon_pos.y - layer, beacon_pos.z + dz),
                    42 << 4, // Iron Block
                );
            }
        }
    }
    world.set_block(beacon_pos, 138 << 4);
    world.beacons.insert((0, beacon_pos), BeaconState {
        levels: 0,
        primary: 1, // Speed
        secondary: 10, // Regeneration
    });
    world.world_age = 80;
    tick_beacons(&mut world, &mut players);
    assert!(
        players[&1].achievements.contains_key("achievement.fullBeacon"),
        "Tier-4 Beacon must grant achievement.fullBeacon (`TileEntityBeacon.java:158-163`)"
    );
    assert!(
        players[&1].effects.get(&1).is_some_and(|e| e.ambient && e.duration == 180),
        "Beacon primary effect must have ambient = true and 180-tick duration (`TileEntityBeacon.java:71`)"
    );
    assert!(
        players[&1].effects.get(&10).is_some_and(|e| e.ambient && e.duration == 180),
        "Beacon secondary effect must have ambient = true and 180-tick duration (`TileEntityBeacon.java:76`)"
    );

    // 4. `ContainerMerchant.java:58-60` & `ContainerHorseInventory.java:51`: Dying Villager / Horse auto-closes open GUI!
    let veid = spawn_server_mob_in_dim(120, 0, 10.5, 10.0, 11.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let p = players.get_mut(&1).unwrap();
        p.open_window = Some(OpenContainer {
            window_id: 5,
            dimension: 0,
            kind: OpenContainerKind::Villager {
                entity_id: veid,
                slots: vec![None; 3],
                selected_trade: 0,
                offers: Vec::new(),
            },
            upper_len: 3,
        });
    }
    world.mobs.iter_mut().find(|m| m.entity_id == veid).unwrap().hp = 0.0;
    tick_validate_open_windows(&mut world, &mut players, &mut next_eid);
    assert!(
        players[&1].open_window.is_none(),
        "Open Villager window must close immediately when Villager dies (`ContainerMerchant.java:59`)"
    );

    // 5. `ContainerEnchantment.java:102`: Stacked swords (`count > 1`) must NOT produce enchanting offers!
    let epos = BlockPos::new(12, 10, 10);
    world.set_block(epos, 116 << 4);
    {
        let p = players.get_mut(&1).unwrap();
        p.open_window = Some(OpenContainer {
            window_id: 6,
            dimension: 0,
            kind: OpenContainerKind::EnchantingTable {
                pos: epos,
                slots: vec![Some(ItemStack::new(276, 2, 0)), None], // Stacked 2 Diamond Swords!
                levels: [0, 0, 0],
                seed: 12345,
            },
            upper_len: 2,
        });
        refresh_window_logic(p, &mut world, 6);
        if let Some(OpenContainer {
            kind: OpenContainerKind::EnchantingTable { levels, .. },
            ..
        }) = p.open_window
        {
            assert_eq!(levels, [0, 0, 0], "Stacked items (count != 1) must NOT be enchantable");
        } else {
            panic!("Expected EnchantingTable open window");
        }
    }
}

#[test]
fn trading_java189_fixed_book_level_and_career_sequence() {
    // A one-level librarian book skips the random level draw.
    let mut rng = valkyria_nbt::commands_and_loot::JavaRandom::new(250_711_228);
    let list = villager_trades_for_career(1, 0, 5, &mut rng);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].buy_b.as_ref().unwrap().count, 15);
    assert_eq!(list[0].sell.item_id, 403);
    let books = list[0].sell.nbt.as_ref().unwrap().get_list("StoredEnchantments").unwrap();
    let NbtTag::Compound(first) = &books[0] else { panic!("missing book enchantment") };
    assert_eq!(first.get_short("id"), Some(50));
    assert_eq!(first.get_short("lvl"), Some(1));

    // The following two items draw from one stream, including all their enchants.
    let mut rng = valkyria_nbt::commands_and_loot::JavaRandom::new(1_807_966_518);
    let list = villager_trades_for_career(3, 1, 3, &mut rng);
    assert_eq!(list.len(), 3);
    for (index, item, price, required) in [
        (1, 276, 15, [(17, 1), (34, 1)]),
        (2, 279, 12, [(34, 2), (32, 2)]),
    ] {
        let offer = &list[index];
        assert_eq!(offer.sell.item_id, item);
        assert_eq!(offer.buy_a.count, price);
        let ench = offer.sell.nbt.as_ref().unwrap().get_list("ench").unwrap();
        assert_eq!(ench.len(), required.len());
        for (entry, (id, level)) in ench.iter().zip(required) {
            let NbtTag::Compound(c) = entry else { panic!("bad enchantment") };
            assert_eq!(c.get_short("id"), Some(id));
            assert_eq!(c.get_short("lvl"), Some(level));
        }
    }
}

#[test]
fn trading_java189_one_xp_orb_per_exchange_and_limit() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let (mut p, _) = make_wave8_player(1, 11, "Trade", 0, 8.5, 4.0, 5.5);
    p.open_window = Some(OpenContainer {
        window_id: 14,
        dimension: 0,
        upper_len: 3,
        kind: OpenContainerKind::Villager {
            entity_id: 900,
            slots: vec![Some(ItemStack::new(265, 42, 0)), None, None],
            selected_trade: 0,
            offers: vec![MerchantTrade {
                buy_a: ItemStack::new(265, 9, 0),
                buy_b: None,
                sell: ItemStack::new(388, 1, 0),
                uses: 0,
                max_uses: 1,
            }],
        },
    });
    let mut players = HashMap::from([(1, p)]);
    let mut next = 100;
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, 14);
    for n in 1..=2 {
        handle_click_window(1, 14, 2, 0, n, 0, &mut world, &mut players, &mut next);
        assert_eq!(world.xp_orbs.len(), 1);
        assert!((8..=11).contains(&world.xp_orbs[0].value));
        assert_eq!(world.villager_trade_uses[&900], vec![1]);
        assert_eq!(players[&1].cursor.as_ref().unwrap().count, 1);
        assert_eq!(get_window_slot(&players[&1], &world, 14, 0).unwrap().count, 33);
        assert!(get_window_slot(&players[&1], &world, 14, 2).is_none());
    }
}
