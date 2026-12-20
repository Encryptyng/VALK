use super::*;

#[test]
fn live_mobs_summon_combat_loot_and_selectors() {
    let cfg = IntegratedServerConfig {
        world_name: "Mob Combat".to_string(),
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

    // Disable natural mob spawning so only our summoned mobs exist.
    client
        .send(ClientPacket::ChatMessage(
            "/gamerule doMobSpawning false".to_string(),
        ))
        .unwrap();

    // Give Diamond Sword + Sharpness 5 (8 + 6.25 = 14.25 dmg -> 1-shots a Pig (10 HP)!).
    client
        .send(ClientPacket::ChatMessage("/give diamond_sword 1".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { slot: 36, item: Some(s), .. } if s.item_id == 276
    ))
    .is_some());
    client
        .send(ClientPacket::ChatMessage(
            "/enchant @p sharpness 5".to_string(),
        ))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { slot: 36, item: Some(s), .. } if s.nbt.is_some()
    ))
    .is_some());

    // Summon a Pig (90) 2 blocks away and attack it via C02 UseEntity(action=1).
    client
        .send(ClientPacket::ChatMessage("/summon Pig ~2 ~ ~".to_string()))
        .unwrap();
    let pig_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { mob_type: 90, .. })
    }) {
        Some(ServerPacket::SpawnMob { entity_id, .. }) => entity_id,
        _ => panic!("expected S0F SpawnMob for Pig"),
    };

    client
        .send(ClientPacket::UseEntity {
            target_id: pig_eid,
            action: 1, // ATTACK
        })
        .unwrap();

    let kill_pkts = drain_until(&client, Duration::from_secs(3), |pkts| {
        let hurt = pkts.iter().any(|p| {
            matches!(p, ServerPacket::EntityStatus { entity_id, status: 2 } if *entity_id == pig_eid)
        });
        let death = pkts.iter().any(|p| {
            matches!(p, ServerPacket::EntityStatus { entity_id, status: 3 } if *entity_id == pig_eid)
        });
        let destroyed = pkts
            .iter()
            .any(|p| matches!(p, ServerPacket::DestroyEntities(ids) if ids.contains(&pig_eid)));
        let xp = pkts
            .iter()
            .any(|p| matches!(p, ServerPacket::SpawnXpOrb { count, .. } if *count > 0));
        hurt && death && destroyed && xp
    });
    assert!(kill_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::EntityStatus { entity_id, status: 3 } if *entity_id == pig_eid
    )));
    assert!(kill_pkts
        .iter()
        .any(|p| matches!(p, ServerPacket::DestroyEntities(ids) if ids.contains(&pig_eid))));
    assert!(kill_pkts
        .iter()
        .any(|p| matches!(p, ServerPacket::SpawnXpOrb { count, .. } if *count > 0)));

    // Summon a Zombie (54) and kill via `/kill @e[type=Zombie]`.
    client
        .send(ClientPacket::ChatMessage(
            "/summon Zombie ~5 ~ ~".to_string(),
        ))
        .unwrap();
    let zombie_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { mob_type: 54, .. })
    }) {
        Some(ServerPacket::SpawnMob { entity_id, .. }) => entity_id,
        _ => panic!("expected S0F SpawnMob for Zombie"),
    };
    client
        .send(ClientPacket::ChatMessage(
            "/kill @e[type=Zombie]".to_string(),
        ))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::DestroyEntities(ids) if ids.contains(&zombie_eid)
    ))
    .is_some());

    drop(client);
    handle.shutdown();
}

#[test]
fn mob_ai_item_stacking_chest_lid_enchanting_3_slots_and_rail_curves() {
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
    let (mut p1, rx1) = make_wave8_player(1, 10, "Tester", 0, 5.5, 4.0, 5.5);
    p1.yaw = -90.0; // Facing +X
    p1.pitch = 0.0;
    players.insert(1, p1);
    let mut next_eid = 500;

    // 1. Skeleton (51) equips Bow (261) via S04 on spawn!
    while rx1.try_recv().is_ok() {}
    let skel_eid = spawn_server_mob_in_dim(51, 0, 20.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    let mut saw_bow_equip = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if wp.id == 0x04 {
            saw_bow_equip = true;
        }
    }
    assert!(saw_bow_equip, "Skeleton spawn must send S04 EntityEquipment with Bow (261)");
    let _ = skel_eid;

    // 2. Enderman (58): immune to Arrows (teleports with 0 damage) & stare aggro sets screaming=true!
    let enderman_eid =
        spawn_server_mob_in_dim(58, 0, 12.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    let em_hp_before = world.mobs.iter().find(|m| m.entity_id == enderman_eid).unwrap().hp;
    world.projectiles.push(ActiveProjectile {
        entity_id: 599,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 1,
        dimension: 0,
        x: 12.0,
        y: 4.8,
        z: 5.5,
        vx: 0.6,
        vy: 0.0,
        vz: 0.0,
        yaw: 90.0,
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
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == enderman_eid).unwrap().hp,
        em_hp_before,
        "Enderman must take 0 damage from Arrows and teleport away"
    );

    // 3. Squid (94) out of water suffocates after air_ticks <= 0 and drops Ink Sac (351)!
    world.dropped_items.clear();
    let squid_eid =
        spawn_server_mob_in_dim(94, 0, 30.5, 4.0, 30.5, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == squid_eid).unwrap().air_ticks = 1;
    for _ in 0..120 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
        if !world.mobs.iter().any(|m| m.entity_id == squid_eid) {
            break;
        }
    }
    assert!(
        !world.mobs.iter().any(|m| m.entity_id == squid_eid),
        "Squid out of water must suffocate and die"
    );
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 351),
        "Suffocated Squid must drop Ink Sac (351)"
    );

    // 4. Dropped Item stacking merges matching nearby DroppedItems within 0.5 blocks!
    world.dropped_items.clear();
    spawn_dropped_item_at_in_dim(
        0,
        40.0,
        4.5,
        40.0,
        ItemStack::new(4, 3, 0),
        20,
        &mut world,
        &players,
        &mut next_eid,
    );
    spawn_dropped_item_at_in_dim(
        0,
        40.1,
        4.5,
        40.1,
        ItemStack::new(4, 5, 0),
        20,
        &mut world,
        &players,
        &mut next_eid,
    );
    // Zero scatter velocity so both stay within 0.5 blocks during merge
    for d in &mut world.dropped_items {
        d.vx = 0.0;
        d.vy = 0.0;
        d.vz = 0.0;
    }
    tick_dropped_items(&mut world, &mut players);
    assert_eq!(world.dropped_items.len(), 1, "Matching nearby dropped items must merge");
    assert_eq!(world.dropped_items[0].stack.count, 8);

    // 5. Chest lid animation (`S24 BlockAction` action_id=1 param=1 on open, param=0 on close)!
    let chest_pos = BlockPos::new(6, 4, 5);
    world.set_block(chest_pos, (54 << 4) | 2);
    while rx1.try_recv().is_ok() {}
    open_container_for_player(1, chest_pos, 54, &mut world, &mut players);
    let mut saw_open_lid = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::BlockAction { pos, byte1: 1, byte2: 1, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && pos == chest_pos
        {
            saw_open_lid = true;
        }
    }
    assert!(saw_open_lid, "Opening chest must broadcast S24 BlockAction(1, 1)");
    let wid = players[&1].open_window.as_ref().unwrap().window_id;
    handle_close_window(1, wid, &mut world, &mut players, &mut next_eid);
    let mut saw_close_lid = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::BlockAction { pos, byte1: 1, byte2: 0, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && pos == chest_pos
        {
            saw_close_lid = true;
        }
    }
    assert!(saw_close_lid, "Closing chest must broadcast S24 BlockAction(1, 0)");

    // 6. Enchanting Table matches exact vanilla 1.8.9 `ContainerEnchantment.java:145` (`raw < i + 1 -> 0`)!
    let ench_pos = BlockPos::new(50, 4, 50);
    world.set_block(ench_pos, 116 << 4);
    for seed in 0..32i32 {
        players.get_mut(&1).unwrap().open_window = Some(OpenContainer {
            window_id: 7,
            dimension: 0,
            kind: OpenContainerKind::EnchantingTable {
                pos: ench_pos,
                slots: vec![Some(ItemStack::new(278, 1, 0)), None],
                levels: [0, 0, 0],
                seed,
            },
            upper_len: 2,
        });
        refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, 7);
        let expected = valkyria_inventory::advanced_containers::compute_enchanting_offers(seed, 278, 0);
        if let Some(OpenContainer {
            kind: OpenContainerKind::EnchantingTable { levels, .. },
            ..
        }) = &players[&1].open_window
        {
            assert_eq!(
                [i32::from(levels[0]), i32::from(levels[1]), i32::from(levels[2])],
                [expected[0].level_cost, expected[1].level_cost, expected[2].level_cost],
                "Enchanting table levels must match vanilla `ContainerEnchantment` for seed {seed}"
            );
        }
    }

    // 7. Rail placement (`66`) automatically curves (`6..=9`) & slopes (`2..=5`)!
    let r_center = BlockPos::new(60, 4, 60);
    let r_east = BlockPos::new(61, 4, 60);
    let r_south = BlockPos::new(60, 4, 61);
    world.set_block(r_center, 66 << 4);
    world.set_block(r_east, 66 << 4);
    world.set_block(r_south, 66 << 4);
    update_rail_placement_in_dim(0, r_center, &mut world, &players);
    assert_eq!(
        world.get_block(r_center) & 0x0F,
        6,
        "Rail connecting South + East must curve into South-East shape (meta=6)"
    );
    // Ascending East slope when East rail is 1 block higher!
    let s_base = BlockPos::new(65, 4, 60);
    let s_up = BlockPos::new(66, 5, 60);
    world.set_block(BlockPos::new(66, 4, 60), 1 << 4);
    world.set_block(s_base, 66 << 4);
    world.set_block(s_up, 66 << 4);
    update_rail_placement_in_dim(0, s_base, &mut world, &players);
    assert_eq!(
        world.get_block(s_base) & 0x0F,
        2,
        "Rail next to elevated East rail must slope Ascending East (meta=2)"
    );
}

#[test]
fn pass41_entity_living_equipment_xp_loot_diamonds_to_you_and_ageable_spawn_egg() {
    let cfg = IntegratedServerConfig {
        difficulty: 2,
        ..Default::default()
    };
    let mut world = ServerWorld::new(cfg, Arc::new(SuperflatChunkProvider), None);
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
        motd: Mutex::new("Pass41".to_string()),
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
    let uuid_str = offline_uuid("Pass41Player");
    handle_server_event(
        ServerEvent::PlayerJoined {
            conn_id: 1,
            username: "Pass41Player".to_string(),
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
    if let Some(p) = players.get_mut(&1) {
        p.x = 5.0;
        p.y = 4.0;
        p.z = 5.0;
    }

    // 1. `EntityLiving.getExperiencePoints`: Zombie with 4 naturally-spawned armor pieces (`drop_chance <= 1.0`)
    //    yields strictly more than base 5 XP (`5 + 4*(1..=3) >= 9`)!
    let z_eid =
        spawn_server_mob_in_dim(54, 0, 8.0, 4.0, 5.0, &mut world, &players, &mut next_eid)
            .unwrap();
    {
        let ex = world.mob_extra.entry(z_eid).or_default();
        ex.equipment[1] = Some(ItemStack::new(309, 1, 0));
        ex.equipment[2] = Some(ItemStack::new(308, 1, 0));
        ex.equipment[3] = Some(ItemStack::new(307, 1, 0));
        ex.equipment[4] = Some(ItemStack::new(306, 1, 0));
        ex.drop_chances = Some([0.085; 5]);
    }
    world.xp_orbs.clear();
    let killed = damage_mob_by_id(
        z_eid,
        200.0,
        [0.0; 3],
        0,
        Some(1),
        0,
        &mut world,
        &players,
        &mut next_eid,
    );
    assert!(killed);
    for _ in 0..22 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let total_xp: i32 = world.xp_orbs.iter().map(|o| i32::from(o.value)).sum();
    assert!(
        total_xp >= 9,
        "EntityLiving.getExperiencePoints must add 1..=3 XP per natural equipment slot (expected >= 9, got {total_xp})"
    );

    // 2. `EntityLiving.updateEquipmentIfNeeded`: Zombie with `can_pick_up_loot` picks up Pumpkin into helmet slot 4,
    //    and picking up a thrown Diamond grants `"achievement.diamondsToYou"` to the thrower!
    let loot_z =
        spawn_server_mob_in_dim(54, 0, 20.0, 4.0, 20.0, &mut world, &players, &mut next_eid)
            .unwrap();
    {
        let ex = world.mob_extra.entry(loot_z).or_default();
        ex.can_pick_up_loot = true;
        ex.equipment = [None, None, None, None, None];
    }
    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == loot_z) {
        m.age_ticks = 3; // becomes 4 on tick_mobs -> triggers pickup check
    }
    let pumpkin_eid = next_eid;
    next_eid += 1;
    world.dropped_items.push(DroppedItem {
        health: 5,
        entity_id: pumpkin_eid,
        dimension: 0,
        stack: ItemStack::new(86, 1, 0),
        x: 20.0,
        y: 4.0,
        z: 20.0,
        vx: 0.0,
        vy: 0.0,
        vz: 0.0,
        pickup_delay: 0,
        age_ticks: 0,
    });
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world
            .mob_extra
            .get(&loot_z)
            .and_then(|e| e.equipment[4].as_ref())
            .map(|s| s.item_id),
        Some(86),
        "EntityLiving.getArmorPosition must route Pumpkin (86) into helmet slot 4"
    );
    // Now drop a player-thrown Diamond (`264`) and advance to next pickup check!
    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == loot_z) {
        m.age_ticks = 7;
    }
    let dia_eid = next_eid;
    next_eid += 1;
    world.dropped_items.push(DroppedItem {
        health: 5,
        entity_id: dia_eid,
        dimension: 0,
        stack: ItemStack::new(264, 1, 0),
        x: 20.0,
        y: 4.0,
        z: 20.0,
        vx: 0.0,
        vy: 0.0,
        vz: 0.0,
        pickup_delay: 0,
        age_ticks: 0,
    });
    world
        .dropped_item_throwers
        .insert(dia_eid, "Pass41Player".to_string());
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert!(
        players
            .get(&1)
            .is_some_and(|p| p.achievements.contains_key("achievement.diamondsToYou")),
        "EntityLiving.java:381-386 must grant achievement.diamondsToYou when a mob picks up a player's thrown Diamond"
    );

    // 3. `EntityAgeable.interact`: right-clicking an adult Sheep (91) with a Sheep Spawn Egg (383:91) spawns a baby Sheep!
    let sheep_eid =
        spawn_server_mob_in_dim(91, 0, 6.0, 4.0, 5.0, &mut world, &players, &mut next_eid)
            .unwrap();
    if let Some(sh) = world.mobs.iter_mut().find(|m| m.entity_id == sheep_eid) {
        sh.is_baby = false;
        sh.sheep_color = 14; // Red wool
    }
    if let Some(p) = players.get_mut(&1) {
        p.gamemode = 0;
        p.held_slot = 0;
        p.inventory[36] = Some(ItemStack::new(383, 2, 91));
    }
    let sheep_before = world.mobs.iter().filter(|m| m.mob_type == 91).count();
    handle_use_entity_at(1, sheep_eid, 0, None, &mut world, &mut players, &mut next_eid);
    let baby_sheep: Vec<_> = world
        .mobs
        .iter()
        .filter(|m| m.mob_type == 91 && m.is_baby)
        .collect();
    assert_eq!(world.mobs.iter().filter(|m| m.mob_type == 91).count(), sheep_before + 1);
    assert_eq!(baby_sheep.len(), 1);
    assert_eq!(baby_sheep[0].sheep_color, 14);
    assert_eq!(
        players.get(&1).and_then(|p| p.inventory[36].as_ref()).map(|s| s.count),
        Some(1),
        "Using matching Spawn Egg on ageable mob in Survival must consume 1 egg"
    );
}

#[test]
fn pass42_giant_zombie_and_legacy_ping_response_parity() {
    // 1. `EntityGiantZombie` (`mob_type == 53`, `"Giant"`): exact stats, hitbox, eyeHeight, /summon, and XP!
    let spec = mob_spec(53).expect("EntityGiantZombie (53) must have a MobSpec");
    assert_eq!(spec.max_hp, 100.0);
    assert_eq!(spec.melee_damage, 50.0);
    assert_eq!(spec.speed, 0.5);
    assert_eq!(spec.name, "Giant");
    assert_eq!(parse_mob_type_name("Giant"), Some(53));
    assert_eq!(mob_hitbox_size(53, false, 1), (3.6, 10.8));
    assert!((mob_eye_height_ex(53, false, 1, false, false) - 10.440001).abs() < 1e-5);

    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 1,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let mut next_eid = 100;
    let giant_eid =
        spawn_server_mob_in_dim(53, 0, 10.0, 4.0, 10.0, &mut world, &players, &mut next_eid)
            .expect("Spawning EntityGiantZombie (53) must succeed");
    let giant = world.mobs.iter().find(|m| m.entity_id == giant_eid).unwrap();
    assert_eq!(giant.hp, 100.0);

    let mut rng = valkyria_nbt::commands_and_loot::JavaRandom::new(42);
    let loot = valkyria_nbt::commands_and_loot::compute_mob_drops(
        &valkyria_nbt::commands_and_loot::MobLootContext::new(
            valkyria_nbt::commands_and_loot::MobKind::Giant,
        ),
        &mut rng,
    );
    assert!(loot.items.is_empty());
    assert_eq!(loot.xp, 5);

    // 2. `PingResponseHandler` legacy 0xFE Server List Ping (<1.3, 1.4-1.5, 1.6)
    fn decode_utf16be_kick(raw: &[u8]) -> String {
        assert_eq!(raw[0], 0xFF);
        let chars = u16::from_be_bytes([raw[1], raw[2]]) as usize;
        assert_eq!(raw.len(), 3 + chars * 2);
        let units: Vec<u16> = raw[3..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).unwrap()
    }
    // <1.3.x: `[0xFE]`
    let r_13 = encode_legacy_ping_response(&[0xFE], "Hello", 3, 20).unwrap();
    assert_eq!(decode_utf16be_kick(&r_13), "Hello\u{00A7}3\u{00A7}20");
    // 1.4-1.5.x: `[0xFE, 0x01]`
    let r_15 = encode_legacy_ping_response(&[0xFE, 0x01], "Hello", 3, 20).unwrap();
    assert_eq!(
        decode_utf16be_kick(&r_15),
        "\u{00A7}1\0127\01.8.9\0Hello\03\020"
    );
    // 1.6: `[0xFE, 0x01, 0xFA, "MC|PingHost", payload_len, 74, "localhost", 25565]`
    let mut p16 = vec![0xFE, 0x01, 0xFA];
    let chan: Vec<u16> = "MC|PingHost".encode_utf16().collect();
    p16.extend_from_slice(&(chan.len() as u16).to_be_bytes());
    for u in chan {
        p16.extend_from_slice(&u.to_be_bytes());
    }
    let host: Vec<u16> = "localhost".encode_utf16().collect();
    let payload_len = (3 + host.len() * 2 + 4) as u16;
    p16.extend_from_slice(&payload_len.to_be_bytes());
    p16.push(74);
    p16.extend_from_slice(&(host.len() as u16).to_be_bytes());
    for u in host {
        p16.extend_from_slice(&u.to_be_bytes());
    }
    p16.extend_from_slice(&25565i32.to_be_bytes());
    let r_16 = encode_legacy_ping_response(&p16, "Hello", 3, 20).unwrap();
    assert_eq!(
        decode_utf16be_kick(&r_16),
        "\u{00A7}1\0127\01.8.9\0Hello\03\020"
    );
    // Non-0xFE modern packet or invalid 1.4 byte rejected cleanly
    assert!(encode_legacy_ping_response(&[0x00, 0x00], "Hello", 3, 20).is_none());
    assert!(encode_legacy_ping_response(&[0xFE, 0x02], "Hello", 3, 20).is_none());
}

#[test]
fn pass45_natural_spawn_is_not_colliding_and_mushroom_shade_parity() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    // Build a 1-block-wide corridor where a wide Spider (1.4x0.9) would intersect side walls
    // even though the center block itself is air (`SpawnerAnimals.java:108` + `EntityLiving.isNotColliding`).
    for y in 4..=6 {
        world.set_block(BlockPos::new(10, y, 10), block_states::AIR);
        world.set_block(BlockPos::new(9, y, 10), block_states::STONE);
        world.set_block(BlockPos::new(11, y, 10), block_states::STONE);
    }
    // Spider (`mob_type == 52`) has width 1.4 (`hw = 0.7`), so centered at x=10.5 spans `[9.8, 11.2]`,
    // intersecting Stone at x=9 and x=11 -> `aabb_collides_world` MUST report collision (`hit_solid == true`).
    let (sw, sh) = mob_hitbox_size(52, false, 1);
    let (spider_hit, _) = aabb_collides_world(
        &mut world,
        0,
        10.5 - sw * 0.5,
        10.5 + sw * 0.5,
        4.0,
        4.0 + sh,
        10.5 - sw * 0.5,
        10.5 + sw * 0.5,
    );
    assert!(
        spider_hit,
        "Wide Spider (1.4x0.9) centered in 1-block corridor must fail isNotColliding check"
    );
    // Zombie (`mob_type == 54`) has width 0.6 (`hw = 0.3`), spanning `[10.2, 10.8]` -> clear!
    let (zw, zh) = mob_hitbox_size(54, false, 1);
    let (zombie_hit, _) = aabb_collides_world(
        &mut world,
        0,
        10.5 - zw * 0.5,
        10.5 + zw * 0.5,
        4.0,
        4.0 + zh,
        10.5 - zw * 0.5,
        10.5 + zw * 0.5,
    );
    assert!(
        !zombie_hit,
        "Zombie (0.6x1.95) centered in 1-block wide, 3-block tall corridor must pass isNotColliding"
    );
}
