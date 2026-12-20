use super::*;

#[test]
fn throwables_bow_drops_pickup_and_window_clicks_work() {
    let cfg = IntegratedServerConfig {
        world_name: "Entities & Inventory".to_string(),
        gamemode: 0,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _) = ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
    assert!(recv_matching(&client, Duration::from_secs(3), |p| matches!(p, ServerPacket::PlayerPosLook { .. })).is_some());

    // 1. Throw Ender Pearl (368) at slight downward angle -> spawns S0E(65), decrements stack,
    //    lands on ground, despawns S13, teleports player via S08!
    client
        .send(ClientPacket::ChatMessage("/give 368 4".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { slot: 36, item: Some(s), .. } if s.item_id == 368 && s.count == 4
    )).is_some());
    client
        .send(ClientPacket::PlayerLook {
            yaw: 0.0,
            pitch: 30.0,
            on_ground: true,
        })
        .unwrap();
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-1, -1, -1),
            face: -1,
            held_item: Some(ItemStack::new(368, 4, 0)),
            cursor_x: 0,
            cursor_y: 0,
            cursor_z: 0,
        })
        .unwrap();

    let pearl_pkts = drain_until(&client, Duration::from_secs(4), |pkts| {
        let spawned = pkts.iter().any(|p| matches!(p, ServerPacket::SpawnObject { obj_type: 65, .. }));
        let dec = pkts.iter().any(|p| matches!(p, ServerPacket::SetSlot { slot: 36, item: Some(s), .. } if s.item_id == 368 && s.count == 3));
        let tp = pkts.iter().any(|p| matches!(p, ServerPacket::PlayerPosLook { .. }));
        let despawned = pkts.iter().any(|p| matches!(p, ServerPacket::DestroyEntities(_)));
        spawned && dec && tp && despawned
    });
    assert!(pearl_pkts.iter().any(|p| matches!(p, ServerPacket::SpawnObject { obj_type: 65, .. })));
    assert!(pearl_pkts.iter().any(|p| matches!(p, ServerPacket::PlayerPosLook { .. })));

    // EntityThrowable teleports from its position at the start of the impact
    // tick. This protocol-only client has no gravity, so acknowledge the initial
    // position and send the landing on the superflat surface before pickup.
    let (x, y, z) = pearl_pkts.iter().find_map(|packet| match packet {
        ServerPacket::PlayerPosLook { x, y, z, .. } => Some((*x, *y, *z)),
        _ => None,
    }).expect("pearl teleport");
    assert!((4.0..5.62).contains(&y), "unexpected pearl destination: {y}");
    client.send(ClientPacket::PlayerPosition { x, y, z, on_ground: false }).unwrap();
    client.send(ClientPacket::PlayerPosition { x, y: 4.0, z, on_ground: true }).unwrap();

    // 2. Drop 1 Ender Pearl with C07 status=4 (Q) -> spawns S0E(type=2) + S1C(EntityMetadata)
    //    and auto-collects after 40 ticks via S0D CollectItem + S2F SetSlot + S13 DestroyEntities!
    client
        .send(ClientPacket::PlayerLook {
            yaw: 0.0,
            pitch: 80.0, // drop at player's feet so it's within pickup radius
            on_ground: true,
        })
        .unwrap();
    client
        .send(ClientPacket::PlayerDigging {
            status: 4,
            pos: BlockPos::new(0, 0, 0),
            face: 0,
        })
        .unwrap();
    let drop_pkts = drain_until(&client, Duration::from_secs(4), |pkts| {
        let spawned = pkts.iter().any(|p| matches!(p, ServerPacket::SpawnObject { obj_type: 2, .. }));
        let has_meta = pkts.iter().any(|p| matches!(p, ServerPacket::EntityMetadata { .. }));
        let collected = pkts.iter().any(|p| matches!(p, ServerPacket::CollectItem { .. }));
        spawned && has_meta && collected
    });
    assert!(drop_pkts.iter().any(|p| matches!(p, ServerPacket::SpawnObject { obj_type: 2, .. })));
    assert!(drop_pkts.iter().any(|p| matches!(p, ServerPacket::EntityMetadata { .. })));
    assert!(drop_pkts.iter().any(|p| matches!(p, ServerPacket::CollectItem { .. })));

    // 3. Bow (261) + Arrow (262) -> C08 face=-1 + C07 status=5 spawns S0E(60) Arrow!
    client.send(ClientPacket::ChatMessage("/give 261 1".to_string())).unwrap();
    client.send(ClientPacket::ChatMessage("/give 262 5".to_string())).unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 262
    )).is_some());
    client.send(ClientPacket::HeldItemChange(1)).unwrap(); // slot 37 has bow
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-1, -1, -1),
            face: -1,
            held_item: Some(ItemStack::new(261, 1, 0)),
            cursor_x: 0,
            cursor_y: 0,
            cursor_z: 0,
        })
        .unwrap();
    // Vanilla 1.8.9 `ItemBow.onPlayerStoppedUsing`: requires `power >= 0.1` (>= 3 ticks / 150ms draw).
    std::thread::sleep(Duration::from_millis(200));
    client
        .send(ClientPacket::PlayerDigging {
            status: 5,
            pos: BlockPos::new(0, 0, 0),
            face: 0,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SpawnObject { obj_type: 60, .. }
    )).is_some());

    // 4. C0E ClickWindow Mode 0: pick up slot 36 into cursor, place into slot 9!
    client
        .send(ClientPacket::ClickWindow {
            window_id: 0,
            slot: 36,
            button: 0,
            action_number: 10,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { window_id: -1, slot: -1, item: Some(s) } if s.item_id == 368
    )).is_some());
    client
        .send(ClientPacket::ClickWindow {
            window_id: 0,
            slot: 9,
            button: 0,
            action_number: 11,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { window_id: 0, slot: 9, item: Some(s) } if s.item_id == 368
    )).is_some());

    drop(client);
    handle.shutdown();
}

#[test]
fn survival_vitals_fall_damage_fire_death_and_respawn() {
    let cfg = IntegratedServerConfig {
        world_name: "Survival Vitals".to_string(),
        gamemode: 0,
        difficulty: 2,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
    assert!(recv_matching(&client, Duration::from_secs(3), |p| matches!(
        p,
        ServerPacket::PlayerPosLook { .. }
    ))
    .is_some());

    // Give Cobblestone so we can verify inventory drop on death.
    client
        .send(ClientPacket::ChatMessage("/give 4 16".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { slot: 36, item: Some(s), .. } if s.item_id == 4 && s.count == 16
    ))
    .is_some());

    // 1. Fall from y=14 -> y=4 (10-block fall => 7.0 damage => health = 13.0).
    // Vanilla 1.8.9 `Entity.updateFallState` accumulates `-dy` while airborne (`on_ground=false`), then lands (`on_ground=true`).
    client
        .send(ClientPacket::PlayerPosition {
            x: 0.5,
            y: 14.0,
            z: 0.5,
            on_ground: false,
        })
        .unwrap();
    client
        .send(ClientPacket::PlayerPosition {
            x: 0.5,
            y: 4.0,
            z: 0.5,
            on_ground: false,
        })
        .unwrap();
    client
        .send(ClientPacket::PlayerPosition {
            x: 0.5,
            y: 4.0,
            z: 0.5,
            on_ground: true,
        })
        .unwrap();
    let fall_pkts = drain_until(&client, Duration::from_secs(3), |pkts| {
        let hurt_hp = pkts.iter().any(|p| {
            matches!(p, ServerPacket::UpdateHealth { health, .. } if *health < 19.5 && *health > 0.0)
        });
        let hurt_status = pkts
            .iter()
            .any(|p| matches!(p, ServerPacket::EntityStatus { status: 2, .. }));
        let hurt_snd = pkts.iter().any(|p| {
            matches!(p, ServerPacket::SoundEffect { sound_name, .. } if sound_name == "game.player.hurt")
        });
        hurt_hp && hurt_status && hurt_snd
    });
    assert!(fall_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::UpdateHealth { health, .. } if (*health - 13.0).abs() < 0.01
    )));
    assert!(fall_pkts
        .iter()
        .any(|p| matches!(p, ServerPacket::EntityStatus { status: 2, .. })));

    // 2. Lethal /kill drops inventory items (keepInventory=false) and broadcasts death chat.
    client
        .send(ClientPacket::ChatMessage("/kill".to_string()))
        .unwrap();
    let death_pkts = drain_until(&client, Duration::from_secs(3), |pkts| {
        let zero_hp = pkts
            .iter()
            .any(|p| matches!(p, ServerPacket::UpdateHealth { health, .. } if *health <= 0.01));
        let dropped = pkts
            .iter()
            .any(|p| matches!(p, ServerPacket::SpawnObject { obj_type: 2, .. }));
        let death_chat = pkts.iter().any(|p| {
            matches!(p, ServerPacket::Chat { json, .. } if json.contains("Steve fell out of the world"))
        });
        zero_hp && dropped && death_chat
    });
    assert!(death_pkts
        .iter()
        .any(|p| matches!(p, ServerPacket::UpdateHealth { health, .. } if *health <= 0.01)));
    assert!(death_pkts
        .iter()
        .any(|p| matches!(p, ServerPacket::SpawnObject { obj_type: 2, .. })));

    // 3. C16 ClientStatus(0) Respawn restores health=20, food=20, saturation=5.
    client.send(ClientPacket::ClientStatus(0)).unwrap();
    let respawn_pkts = drain_until(&client, Duration::from_secs(3), |pkts| {
        pkts.iter().any(|p| matches!(p, ServerPacket::Respawn { .. }))
            && pkts.iter().any(|p| {
                matches!(p, ServerPacket::UpdateHealth { health, food: 20, saturation }
                    if (*health - 20.0).abs() < 0.01 && (*saturation - 5.0).abs() < 0.01)
            })
    });
    assert!(respawn_pkts
        .iter()
        .any(|p| matches!(p, ServerPacket::Respawn { .. })));

    // 4. Enable keepInventory and verify items are kept on death!
    client
        .send(ClientPacket::ChatMessage(
            "/gamerule keepInventory true".to_string(),
        ))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/give diamond_sword 1".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 276
    ))
    .is_some());
    client
        .send(ClientPacket::ChatMessage("/kill".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::UpdateHealth { health, .. } if *health <= 0.01
    ))
    .is_some());
    client.send(ClientPacket::ClientStatus(0)).unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::WindowItems { window_id: 0, items }
            if items.iter().any(|s| s.as_ref().is_some_and(|st| st.item_id == 276))
    ))
    .is_some());

    drop(client);
    handle.shutdown();
}

#[test]
fn survival_block_drops_silk_touch_xp_and_tool_durability() {
    let cfg = IntegratedServerConfig {
        world_name: "Harvest & Drops".to_string(),
        gamemode: 0,
        difficulty: 2,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
    assert!(recv_matching(&client, Duration::from_secs(3), |p| matches!(
        p,
        ServerPacket::PlayerPosLook { .. }
    ))
    .is_some());

    // Place Diamond Ore (56) at (1, 4, 0) and Glass (20) at (2, 4, 0).
    client
        .send(ClientPacket::ChatMessage("/setblock 1 4 0 diamond_ore".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/setblock 2 4 0 glass".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(2, 4, 0) && (*state_id >> 4) == 20
    ))
    .is_some());

    // Give Iron Pickaxe (257) in hotbar slot 36.
    client
        .send(ClientPacket::ChatMessage("/give iron_pickaxe 1".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { slot: 36, item: Some(s), .. } if s.item_id == 257
    ))
    .is_some());

    // Break Diamond Ore -> spawns Diamond (264) drop + XP Orb (S11) + damages pickaxe (damage == 1) + collects XP (S1F)!
    client
        .send(ClientPacket::PlayerDigging {
            status: 2,
            pos: BlockPos::new(1, 4, 0),
            face: 1,
        })
        .unwrap();
    let ore_pkts = drain_until(&client, Duration::from_secs(3), |pkts| {
        let saw_drop = pkts
            .iter()
            .any(|p| matches!(p, ServerPacket::SpawnObject { obj_type: 2, .. }));
        let saw_xp_orb = pkts
            .iter()
            .any(|p| matches!(p, ServerPacket::SpawnXpOrb { count, .. } if *count > 0));
        let saw_dur = pkts.iter().any(|p| {
            matches!(p, ServerPacket::SetSlot { slot: 36, item: Some(s), .. } if s.item_id == 257 && s.damage == 1)
        });
        let saw_xp_gain = pkts
            .iter()
            .any(|p| matches!(p, ServerPacket::SetExperience { total_exp, .. } if *total_exp > 0));
        saw_drop && saw_xp_orb && saw_dur && saw_xp_gain
    });
    assert!(ore_pkts
        .iter()
        .any(|p| matches!(p, ServerPacket::SpawnXpOrb { count, .. } if *count > 0)));
    assert!(ore_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::SetSlot { slot: 36, item: Some(s), .. } if s.item_id == 257 && s.damage == 1
    )));
    assert!(ore_pkts
        .iter()
        .any(|p| matches!(p, ServerPacket::SetExperience { total_exp, .. } if *total_exp > 0)));

    // Enchant held pickaxe with Silk Touch 1 and break Glass (20) -> drops Glass (20)!
    client
        .send(ClientPacket::ChatMessage(
            "/enchant @p silk_touch 1".to_string(),
        ))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { slot: 36, item: Some(s), .. } if s.nbt.is_some()
    ))
    .is_some());
    client
        .send(ClientPacket::PlayerDigging {
            status: 2,
            pos: BlockPos::new(2, 4, 0),
            face: 1,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::EntityMetadata { entries, .. }
            if entries.iter().any(|e| matches!(&e.value, valkyria_protocol::packets::EntityMetadataValue::ItemStack(Some(st)) if st.item_id == 20))
    ))
    .is_some());

    drop(client);
    handle.shutdown();
}

#[test]
fn wave4_bed_sleep_bonemeal_crops_sponge_jukebox_cauldron_and_piston12() {
    let cfg = IntegratedServerConfig {
        world_name: "Wave4World".to_string(),
        gamemode: 1,
        superflat: true,
        allow_cheats: true,
        view_distance: 2,
        ..Default::default()
    };
    let handle = IntegratedServer::start_with_provider(cfg, Arc::new(SuperflatChunkProvider))
        .expect("start server");
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Farmer")
            .expect("connect");
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08");

    // 1. Overworld Bed Sleep at night -> S0A UseBed + time skips to morning 0!
    client
        .send(ClientPacket::ChatMessage("/time set 14000".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/setblock 2 4 0 bed 0".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/setblock 2 4 1 bed 8".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(2, 4, 1) && (*state_id >> 4) == 26)
    })
    .expect("bed placed");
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
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::UseBed { pos, .. } if *pos == BlockPos::new(2, 4, 1)
        ))
        .is_some(),
        "Sleeping in Overworld bed at night must send S0A UseBed"
    );
    assert!(
        recv_matching(&client, Duration::from_secs(7), |p| matches!(
            p,
            ServerPacket::TimeUpdate { time_of_day, .. } if time_of_day.rem_euclid(24_000) == 0
        ))
        .is_some(),
        "Sleeping in bed must skip time to morning 0 after vanilla 100-tick sleep timer"
    );

    // 2. Bone Meal on Wheat crop (59:0 -> 59:>0) + Sapling (6 -> Oak Log 17)
    client
        .send(ClientPacket::ChatMessage("/setblock -2 3 0 farmland".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/setblock -2 4 0 wheat 0".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(-2, 4, 0) && (*state_id >> 4) == 59)
    })
    .expect("wheat planted");
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-2, 4, 0),
            face: 1,
            held_item: Some(ItemStack::new(351, 1, 15)), // Bone Meal
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id }
                if *pos == BlockPos::new(-2, 4, 0) && (*state_id >> 4) == 59 && (*state_id & 0x0F) > 0
        ))
        .is_some(),
        "Bone Meal must advance Wheat growth stage"
    );

    client
        .send(ClientPacket::ChatMessage("/setblock -3 4 0 sapling 0".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(-3, 4, 0) && (*state_id >> 4) == 6)
    })
    .expect("sapling placed");
    // Vanilla `BlockSapling.canUseBonemeal` has 45% success and 2 stages (0 -> 8 -> tree): apply until grown!
    let mut tree_grew = false;
    for _ in 0..25 {
        client
            .send(ClientPacket::PlayerBlockPlacementStack {
                pos: BlockPos::new(-3, 4, 0),
                face: 1,
                held_item: Some(ItemStack::new(351, 1, 15)),
                cursor_x: 8,
                cursor_y: 16,
                cursor_z: 8,
            })
            .unwrap();
        if recv_matching(&client, Duration::from_millis(200), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id }
                if *pos == BlockPos::new(-3, 4, 0) && (*state_id >> 4) == 17
        ))
        .is_some()
        {
            tree_grew = true;
            break;
        }
    }
    assert!(
        tree_grew,
        "Bone Meal on Sapling must grow a tree (Oak Log 17)"
    );

    // 3. Dry Sponge (19:0) absorbs Water (9) -> Wet Sponge (19:1)
    client
        .send(ClientPacket::ChatMessage("/setblock 0 4 -2 water".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(0, 4, -2) && (*state_id >> 4) == 9)
    })
    .expect("water placed");
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(1, 3, -2),
            face: 1,
            held_item: Some(ItemStack::new(19, 1, 0)), // Dry Sponge
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id }
                if *pos == BlockPos::new(1, 4, -2) && *state_id == ((19 << 4) | 1)
        ))
        .is_some(),
        "Dry Sponge placed near water must turn into Wet Sponge (19:1)"
    );

    // 4. Jukebox (84) disc insert/eject (`S28 1005`) + Cauldron (118) bucket fill
    client
        .send(ClientPacket::ChatMessage("/setblock 0 4 2 jukebox".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/give @p record_13 1".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 2256)
    })
    .expect("got disc");
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(0, 4, 2),
            face: 1,
            held_item: Some(ItemStack::new(2256, 1, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::Effect { effect_id: 1005, data: 2256, .. }
        ))
        .is_some(),
        "Inserting music disc into Jukebox must emit S28(1005, disc_id)"
    );

    // 5. Multi-block Piston (up to 12 blocks): push 4 stone blocks along +X!
    client
        .send(ClientPacket::ChatMessage("/setblock 0 4 4 piston 5".to_string()))
        .unwrap();
    for x in 1..=4 {
        client
            .send(ClientPacket::ChatMessage(format!("/setblock {x} 4 4 stone")))
            .unwrap();
    }
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(4, 4, 4) && (*state_id >> 4) == 1)
    })
    .expect("4 stone blocks placed");
    client
        .send(ClientPacket::ChatMessage(
            "/setblock -1 4 4 redstone_block".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id }
                if *pos == BlockPos::new(5, 4, 4) && (*state_id >> 4) == 1
        ))
        .is_some(),
        "Piston must push a 4-block row of stone forward to x=5"
    );

    drop(client);
    handle.shutdown();
}

#[test]
fn wave6_s1_survival_instant_mining_and_creative_sword_immunity() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, _rx1) = make_wave8_player(1, 10, "Miner", 0, 0.5, 4.0, 0.5);
    p1.gamemode = 0;
    p1.on_ground = true;
    // Put Shears (359) in slot 36 (hotbar 0)
    p1.inventory[36] = Some(ItemStack::new(359, 1, 0));
    players.insert(1, p1);
    let mut next_eid = 100;

    // 1. Survival C07(status=0) with Shears on Oak Leaves (18:0) must instant-mine immediately!
    let leaf_pos = BlockPos::new(2, 4, 0);
    world.set_block_in_dim(0, leaf_pos, 18 << 4);
    handle_player_digging(1, 0, leaf_pos, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block_in_dim(0, leaf_pos),
        block_states::AIR,
        "Survival C07(status=0) with Shears on Leaves must instant-mine immediately"
    );
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 18),
        "Shearing leaves via instant-mine must drop Oak Leaves (18)"
    );

    // 2. Creative C07(status=0) holding a Sword (276) must NOT break blocks (`ItemInWorldManager.java:189`)!
    let stone_pos = BlockPos::new(3, 4, 0);
    world.set_block_in_dim(0, stone_pos, 1 << 4);
    {
        let p = players.get_mut(&1).unwrap();
        p.gamemode = 1;
        p.inventory[36] = Some(ItemStack::new(276, 1, 0)); // Diamond Sword
    }
    handle_player_digging(1, 0, stone_pos, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block_in_dim(0, stone_pos) >> 4,
        1,
        "Creative mode holding a Sword must NOT break blocks on C07(0)"
    );
    // Bare hand in Creative DOES break it
    players.get_mut(&1).unwrap().inventory[36] = None;
    handle_player_digging(1, 0, stone_pos, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block_in_dim(0, stone_pos),
        block_states::AIR,
        "Creative mode without a sword must break blocks on C07(0)"
    );
}

#[test]
fn wave6_s1_bed_100_tick_sleep_timer_morning_wake_and_monster_filter() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    world.time_of_day = 14_000; // night
    world.weather = WeatherKind::Thunder;
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 10, "Sleeper", 0, 2.5, 4.0, 0.5);
    players.insert(1, p1);
    let mut next_eid = 100;

    let foot = BlockPos::new(2, 4, 0);
    let head = BlockPos::new(2, 4, 1);
    world.set_block_in_dim(0, foot, 26 << 4);
    world.set_block_in_dim(0, head, (26 << 4) | 8);

    // PigZombie (57) is EntityMob -> blocks sleep!
    let pz_eid = spawn_server_mob_in_dim(57, 0, 5.0, 4.0, 1.0, &mut world, &players, &mut next_eid).unwrap();
    assert!(try_activate_block(1, foot, &mut world, &mut players, &mut next_eid));
    assert!(!players[&1].sleeping, "PigZombie (57) nearby must block bed sleep");
    world.mobs.retain(|m| m.entity_id != pz_eid);

    // Slime (55) is NOT EntityMob -> must NOT block sleep!
    let _slime_eid = spawn_server_mob_in_dim(55, 0, 5.0, 4.0, 1.0, &mut world, &players, &mut next_eid).unwrap();
    while rx1.try_recv().is_ok() {}
    assert!(try_activate_block(1, foot, &mut world, &mut players, &mut next_eid));
    assert!(players[&1].sleeping, "Slime (55) must NOT block bed sleep");
    assert_eq!(players[&1].sleep_timer, 0, "Bed click must start sleep_timer at 0");
    assert_eq!(world.time_of_day, 14_000, "Bed click must NOT jump to morning on tick 0");
    assert_ne!(world.get_block_in_dim(0, head) & 4, 0, "Bed head must be marked occupied");

    // Advance 99 ticks -> still sleeping at night
    for _ in 0..99 {
        tick_player_sleeping(&mut world, &mut players);
    }
    assert!(players[&1].sleeping);
    assert_eq!(players[&1].sleep_timer, 99);
    assert_eq!(world.time_of_day, 14_000);

    // Tick 100 -> morning wake, clear weather, occupied bit cleared, S0B(eid, 2) LEAVE_BED!
    while rx1.try_recv().is_ok() {}
    tick_player_sleeping(&mut world, &mut players);
    assert!(!players[&1].sleeping, "Player must wake on tick 100");
    assert_eq!(players[&1].sleep_timer, 0);
    assert_eq!(world.time_of_day.rem_euclid(24_000), 0, "Time must advance to morning 0");
    assert_eq!(world.weather, WeatherKind::Clear, "Weather must clear on morning wake");
    assert_eq!(world.get_block_in_dim(0, head) & 4, 0, "Bed occupied bit must clear on wake");
    let mut saw_leave_bed = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityAnimation { entity_id, animation: 2 }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == 10
        {
            saw_leave_bed = true;
        }
    }
    assert!(saw_leave_bed, "Morning wake must broadcast S0B(eid, 2) LEAVE_BED");
}

#[test]
fn survival_java189_final_bite_precedes_hunger_and_wither() {
    for id in [335, 297, 364] {
        let mut world = ServerWorld::new(
            IntegratedServerConfig {
                difficulty: 3,
                superflat: true,
                gamemode: 0,
                ..Default::default()
            },
            Arc::new(SuperflatChunkProvider),
            None,
        );
        let (mut p, _) = make_wave8_player(1, 11, "Survivor", 0, 5.5, 4.0, 7.5);
        p.health = 1.0;
        p.saturation = 0.0;
        if id == 335 {
            p.effects.insert(20, ActivePotionEffect::new(0, 71));
        } else if id == 297 {
            p.food = 0;
            p.food_tick_timer = 48;
        } else {
            p.food = 19;
            p.effects.insert(23, ActivePotionEffect::new(0, 1));
        }
        let held = ItemStack::new(id, 1, 0);
        p.inventory[36] = Some(held.clone());
        let mut players = HashMap::from([(1, p)]);
        let mut next = 100;
        handle_use_item_in_air(1, 36, &held, &mut world, &mut players, &mut next);
        for _ in 0..31 {
            world.world_age += 1;
            tick_player_survival(&mut world, &mut players, &mut next);
        }
        assert_eq!(players[&1].inventory[36].as_ref().unwrap().item_id, id);
        world.world_age += 1;
        tick_player_survival(&mut world, &mut players, &mut next);
        let p = &players[&1];
        assert!(!p.is_dead);
        assert_eq!(p.health, 1.0);
        assert!(p.effects.is_empty());
        match id {
            335 => assert_eq!(p.inventory[36].as_ref().unwrap().item_id, 325),
            297 => assert!(p.inventory[36].is_none() && p.food == 5 && p.food_tick_timer == 0),
            _ => {
                assert!(p.inventory[36].is_none());
                assert_eq!(p.food, 20);
                assert!((p.saturation - 14.8).abs() < 1e-5);
            }
        }
    }
}

#[test]
fn survival_java189_water_and_lava_contact_boundaries() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            difficulty: 2,
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let cell = BlockPos::new(5, 4, 7);
    world.set_block(cell, 9 << 4);
    assert!(check_player_fall_aabb(&mut world, 0, 6.2, 4.55, 7.5).0);
    assert!(!check_player_fall_aabb(&mut world, 0, 6.2, 4.65, 7.5).0);
    let mut next = 100;
    for (id, x, fire, health, burning) in [
        (9, 5.5, 100, 20.0, false),
        (11, 6.19, -20, 16.0, true),
        (11, 6.25, -20, 19.0, false),
        (11, 6.31, -20, 20.0, false),
    ] {
        world.set_block(cell, id << 4);
        let (mut p, _) = make_wave8_player(1, 11, "Swimmer", 0, x, 4.0, 7.5);
        p.fire_ticks = fire;
        let mut players = HashMap::from([(1, p)]);
        tick_player_survival(&mut world, &mut players, &mut next);
        assert_eq!(players[&1].health, health);
        assert_eq!(players[&1].fire_ticks > 0, burning);
    }
    world.set_block(cell, 0);
    world.set_block(BlockPos::new(5, 5, 7), 9 << 4);
    let (mut p, _) = make_wave8_player(1, 11, "Swimmer", 0, 5.5, 4.0, 7.5);
    p.air_ticks = -18;
    p.effects.insert(13, ActivePotionEffect::new(0, 2));
    let mut players = HashMap::from([(1, p)]);
    for expected in [-18, -18, -19, 0] {
        world.world_age += 1;
        tick_player_survival(&mut world, &mut players, &mut next);
        assert_eq!(players[&1].air_ticks, expected);
        assert_eq!(players[&1].health, if expected == 0 { 18.0 } else { 20.0 });
    }
}

#[test]
fn survival_java189_drink_overrides_and_splash_minimum() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut next = 100;
    for (splash, id, duration) in [(false, 0, 0), (false, 6, 4), (true, 1, 20), (true, 1, 21), (true, 23, 1)] {
        let (mut p, _) = make_wave8_player(1, 11, "Potion", 0, 5.5, 4.0, 7.5);
        p.health = 2.0;
        p.food = 5;
        let mut stack = ItemStack::new(373, 1, if splash { 16386 } else { 8226 });
        let mut tag = NbtCompound::new();
        let mut list = Vec::new();
        if id != 0 {
            let mut effect = NbtCompound::new();
            effect.set_byte("Id", id);
            effect.set_int("Duration", duration);
            list.push(NbtTag::Compound(effect));
        }
        tag.set_list("CustomPotionEffects", list);
        stack.nbt = Some(tag);
        p.inventory[36] = Some(stack.clone());
        let mut players = HashMap::from([(1, p)]);
        handle_use_item_in_air(1, 36, &stack, &mut world, &mut players, &mut next);
        if splash {
            let proj = world.projectiles.pop().unwrap();
            trigger_splash_potion_impact(
                &proj, BlockPos::new(5, 4, 7), 5.5, 4.0, 7.5, Some(1), None, None,
                &mut world, &mut players, &mut next,
            );
            assert_eq!(players[&1].effects.contains_key(&1), duration == 21);
            assert_eq!(players[&1].food, 5);
        } else {
            world.world_age += 32;
            for expected in [6.0, 10.0, 14.0, 18.0] {
                tick_player_survival(&mut world, &mut players, &mut next);
                assert_eq!(players[&1].health, if id == 0 { 2.0 } else { expected });
                world.world_age += 1;
            }
            assert!(players[&1].effects.is_empty());
        }
    }
}
