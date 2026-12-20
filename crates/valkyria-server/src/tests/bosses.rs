use super::*;

#[test]
fn wave4_villager_trade_bosses_mob_interactions_vehicles_and_fishing() {
    let cfg = IntegratedServerConfig {
        world_name: "Wave4Entities".to_string(),
        gamemode: 0, // Survival
        superflat: true,
        allow_cheats: true,
        view_distance: 2,
        ..Default::default()
    };
    let handle = IntegratedServer::start_with_provider(cfg, Arc::new(SuperflatChunkProvider))
        .expect("start server");
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Hero").expect("connect");
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08");

    // 1. Summon both Bosses: WitherBoss (64) & EnderDragon (63)
    client
        .send(ClientPacket::ChatMessage(
            "/summon WitherBoss 10 12 10".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SpawnMob { mob_type: 64, .. }
        ))
        .is_some(),
        "/summon WitherBoss must spawn Wither (mob_type=64)"
    );
    client
        .send(ClientPacket::ChatMessage(
            "/summon EnderDragon -10 18 -10".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SpawnMob { mob_type: 63, .. }
        ))
        .is_some(),
        "/summon EnderDragon must spawn EnderDragon (mob_type=63)"
    );

    // 2. Villager (120) interaction -> S2D OpenWindow("minecraft:villager") + S3F MC|TrList!
    client
        .send(ClientPacket::ChatMessage(
            "/summon Villager 2 4 0".to_string(),
        ))
        .unwrap();
    let villager_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { mob_type: 120, .. })
    })
    .expect("villager spawned")
    {
        ServerPacket::SpawnMob { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };
    client
        .send(ClientPacket::UseEntity {
            target_id: villager_eid,
            action: 0, // INTERACT
        })
        .unwrap();
    let trade_wid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::OpenWindow { window_type, .. } if window_type == "minecraft:villager")
    })
    .expect("open villager trade")
    {
        ServerPacket::OpenWindow { window_id, .. } => window_id,
        _ => unreachable!(),
    };
    let tr_pkt = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::CustomPayload { channel, .. } if channel == "MC|TrList")
    })
    .expect("S3F MC|TrList");
    if let ServerPacket::CustomPayload { data, .. } = tr_pkt {
        let (decoded_wid, offers) =
            valkyria_protocol::packets::decode_s3f_trade_list(&data).expect("valid MC|TrList wire format");
        assert_eq!(decoded_wid, i32::from(trade_wid));
        assert!(
            offers.len() >= 2 && offers.iter().any(|o| o.sell.item_id == 388 || o.buy_a.item_id == 388),
            "Villager must send real emerald tier-1 trades via S3F MC|TrList"
        );
    }
    client.send(ClientPacket::CloseWindow(trade_wid)).unwrap();

    // 3. Sheep + Shears (359) -> drops Wool (35); Cow + Bucket (325) -> Milk (335)
    client
        .send(ClientPacket::ChatMessage("/summon Sheep 1 4 1".to_string()))
        .unwrap();
    let sheep_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { mob_type: 91, .. })
    })
    .expect("sheep spawned")
    {
        ServerPacket::SpawnMob { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };
    client
        .send(ClientPacket::ChatMessage("/give @p shears 1".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 359)
    })
    .expect("got shears");
    client
        .send(ClientPacket::UseEntity {
            target_id: sheep_eid,
            action: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SpawnObject { obj_type: 2, .. } // Dropped Wool EntityItem
        ))
        .is_some(),
        "Shearing Sheep must drop Wool entity"
    );

    client
        .send(ClientPacket::ChatMessage("/summon Cow -1 4 1".to_string()))
        .unwrap();
    let cow_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { mob_type: 92, .. })
    })
    .expect("cow spawned")
    {
        ServerPacket::SpawnMob { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };
    client
        .send(ClientPacket::ChatMessage("/give @p bucket 1".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 325)
    })
    .expect("got bucket");
    client.send(ClientPacket::HeldItemChange(1)).unwrap();
    client
        .send(ClientPacket::UseEntity {
            target_id: cow_eid,
            action: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 335
        ))
        .is_some(),
        "Milking Cow with Empty Bucket must give Milk Bucket (335)"
    );

    // 4. Vehicles (`Boat` 333 + `C02` mount `S1B` + `C0C SteerVehicle`) & Fishing Rod (`S0E type=90`)
    client
        .send(ClientPacket::ChatMessage("/give @p boat 1".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 333)
    })
    .expect("got boat");
    client.send(ClientPacket::HeldItemChange(2)).unwrap();
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(1, 3, -1),
            face: 1,
            held_item: Some(ItemStack::new(333, 1, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    let boat_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnObject { obj_type: 1, .. })
    })
    .expect("boat spawned")
    {
        ServerPacket::SpawnObject { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };
    client
        .send(ClientPacket::UseEntity {
            target_id: boat_eid,
            action: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::EntityAttach { vehicle_id, leash: false, .. } if *vehicle_id == boat_eid
        ))
        .is_some(),
        "Right-clicking Boat must mount player via S1B EntityAttach"
    );
    client
        .send(ClientPacket::SteerVehicle {
            sideways: 0.0,
            forward: 1.0,
            flags: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::EntityTeleport { entity_id, .. } if *entity_id == boat_eid
        ))
        .is_some(),
        "C0C SteerVehicle must move mounted Boat"
    );
    client
        .send(ClientPacket::SteerVehicle {
            sideways: 0.0,
            forward: 0.0,
            flags: 2, // unmount
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::EntityAttach { vehicle_id: -1, leash: false, .. }
        ))
        .is_some(),
        "C0C SteerVehicle(flags=2) must dismount player via S1B(vehicle_id=-1)"
    );

    // Fishing Rod (`346`): casts bobber (`S0E type=90`)
    client
        .send(ClientPacket::ChatMessage("/give @p fishing_rod 1".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 346)
    })
    .expect("got fishing rod");
    client.send(ClientPacket::HeldItemChange(2)).unwrap();
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-1, -1, -1),
            face: -1,
            held_item: Some(ItemStack::new(346, 1, 0)),
            cursor_x: 0,
            cursor_y: 0,
            cursor_z: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SpawnObject { obj_type: 90, .. }
        ))
        .is_some(),
        "Using Fishing Rod must cast bobber (`S0E obj_type=90`)"
    );

    drop(client);
    handle.shutdown();
}

#[test]
fn wave5_boss_phases_ender_dragon_and_wither() {
    let cfg = IntegratedServerConfig {
        world_name: "Wave 5 Bosses".to_string(),
        gamemode: 1,
        difficulty: 2,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Slayer").unwrap();
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08");

    // 1. Ender Dragon + Ender Crystal healing & death exit portal + 12,000 XP + S28(1018)!
    client
        .send(ClientPacket::ChatMessage("/summon EnderCrystal 6 5 0".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnObject { obj_type: 51, .. })
    })
    .expect("ender crystal spawned");
    client
        .send(ClientPacket::ChatMessage("/summon EnderDragon 2 6 0".to_string()))
        .unwrap();
    let dragon_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { mob_type: 63, .. })
    })
    .expect("dragon spawned")
    {
        ServerPacket::SpawnMob { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };
    client
        .send(ClientPacket::ChatMessage(
            "/entitydata @e[type=EnderDragon] {HealF:180}".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::EntityMetadata { entity_id, entries }
                    if *entity_id == dragon_eid
                        && entries.iter().any(|e| {
                            e.index == 6
                                && matches!(e.value, valkyria_protocol::EntityMetadataValue::Float(hp) if hp > 180.5)
                        })
            )
        })
        .is_some(),
        "Ender Dragon within 32 blocks of EnderCrystal must heal +1 HP every 10 ticks"
    );

    // Kill Ender Dragon -> 12,000 XP orbs, End Exit Portal (7, 119, 122, 50), and S28(1018)!
    client
        .send(ClientPacket::ChatMessage("/kill @e[type=EnderDragon]".to_string()))
        .unwrap();
    let mut dragon_xp_total: i32 = 0;
    let mut saw_portal_119 = false;
    let mut saw_egg_122 = false;
    let mut saw_torch_50 = false;
    let mut saw_s28_1018 = false;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline
        && !(dragon_xp_total >= 12_000 && saw_portal_119 && saw_egg_122 && saw_torch_50 && saw_s28_1018)
    {
        if let Some(pkt) = client.try_recv() {
            match pkt {
                ServerPacket::SpawnXpOrb { count, .. } => {
                    dragon_xp_total += i32::from(count);
                }
                ServerPacket::BlockChange { state_id, .. } => match state_id >> 4 {
                    119 => saw_portal_119 = true,
                    122 => saw_egg_122 = true,
                    50 => saw_torch_50 = true,
                    _ => {}
                },
                ServerPacket::Effect { effect_id: 1018, .. } => {
                    saw_s28_1018 = true;
                }
                _ => {}
            }
        }
    }
    assert_eq!(dragon_xp_total, 12_000, "Ender Dragon death must spawn 12,000 XP");
    assert!(saw_portal_119, "Ender Dragon death must construct End Portal (119)");
    assert!(saw_egg_122, "Ender Dragon death must place Dragon Egg (122)");
    assert!(saw_torch_50, "Ender Dragon death must place 4 Torches (50)");
    assert!(saw_s28_1018, "Ender Dragon death must broadcast S28(1018)");

    // 2. Wither Boss: 3x4x3 block breaking when damaged, <= 150 HP arrow immunity, Nether Star (399) + 50 XP!
    // Clear naturally spawned mobs on superflat so Wither doesn't fly 20+ blocks away chasing a passive mob
    // during its 20-tick `blockBreakCounter` delay.
    client
        .send(ClientPacket::ChatMessage("/gamerule doMobSpawning false".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/kill @e[type=!Player]".to_string()))
        .unwrap();
    // Enclose the Wither in a hollow 3x4x3 cobblestone shaft so random `Wander` AI cannot fly
    // out of range of `(3, 4, 0)` during its vanilla 20-tick `blockBreakCounter` delay.
    client
        .send(ClientPacket::ChatMessage("/fill 1 4 -1 3 7 1 cobblestone".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/fill 2 4 0 2 7 0 air".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(2, 7, 0) && *state_id == 0)
    })
    .expect("cobblestone enclosure prepared");
    client
        .send(ClientPacket::ChatMessage("/summon WitherBoss 2.5 4 0.5".to_string()))
        .unwrap();
    let wither_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { mob_type: 64, .. })
    })
    .expect("wither spawned")
    {
        ServerPacket::SpawnMob { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };
    // Attack Wither -> destroys Cobblestone in 3x4x3!
    client
        .send(ClientPacket::UseEntity {
            target_id: wither_eid,
            action: 1,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(3, 4, 0) && *state_id == 0)
        })
        .is_some(),
        "Damaging Wither must break blocks in 3x4x3 around it"
    );

    // Verify armored shield phase (<= 150 HP) is immune to arrows directly in tick_projectiles!
    {
        let mut w = ServerWorld::new(
            IntegratedServerConfig {
                superflat: true,
                ..Default::default()
            },
            Arc::new(SuperflatChunkProvider),
            None,
        );
        let mut ps = HashMap::new();
        let mut neid = 10;
        let weid = spawn_server_mob(64, 5.0, 5.0, 5.0, &mut w, &ps, &mut neid).unwrap();
        w.mobs[0].hp = 140.0; // <= 150 HP armored shield!
        w.projectiles.push(ActiveProjectile {
            entity_id: 99,
            dimension: 0,
            kind: ProjectileKind::Arrow,
            owner_conn_id: 1,
            x: 4.5,
            y: 5.5,
            z: 5.0,
            vx: 0.6,
            vy: 0.0,
            vz: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            gravity: 0.0,
            drag: 1.0,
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
            can_pickup: false,
            ticks_in_ground: 0,
        });
        tick_projectiles(&mut w, &mut ps, &mut neid);
        assert_eq!(
            w.mobs.iter().find(|m| m.entity_id == weid).unwrap().hp,
            140.0,
            "Wither at <= 150 HP must be immune to Arrows!"
        );
    }

    // Kill Wither -> Nether Star (399) + 50 XP orb!
    client
        .send(ClientPacket::ChatMessage("/kill @e[type=WitherBoss]".to_string()))
        .unwrap();
    let mut saw_nether_star = false;
    let mut total_wither_xp = 0i32;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !(saw_nether_star && total_wither_xp >= 50) {
        if let Some(pkt) = client.try_recv() {
            match pkt {
                ServerPacket::EntityMetadata { entries, .. } => {
                    if entries.iter().any(|e| {
                        matches!(&e.value, valkyria_protocol::EntityMetadataValue::ItemStack(Some(st)) if st.item_id == 399)
                    }) {
                        saw_nether_star = true;
                    }
                }
                ServerPacket::SpawnXpOrb { count, .. } => {
                    total_wither_xp += i32::from(count);
                }
                _ => {}
            }
        }
    }
    assert!(saw_nether_star, "Wither death must drop Nether Star (399)");
    assert_eq!(total_wither_xp, 50, "Wither death must drop 50 total XP across vanilla split orbs");

    drop(client);
    handle.shutdown();
}

#[test]
fn ender_dragon_flight_crystal_explosion_and_dim1_12000_xp_death_sequence() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 4242,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 10, "DragonSlayer", 1, 0.5, 65.0, 10.5);
    players.insert(1, p1);
    let mut next_eid = 400;

    // 1. `ensure_end_dragon_and_crystals` spawns Dragon in dim 1 + crystals at exact `EndGenerator::pillars()`!
    ensure_end_dragon_and_crystals(&mut world, &players, &mut next_eid);
    let pillars = *world.end_gen.pillars();
    assert!(!pillars.is_empty(), "EndGenerator must produce at least one obsidian pillar");
    assert_eq!(world.ender_crystals.len(), pillars.len());
    for (c, &[px, pz, _, top_y]) in world.ender_crystals.iter().zip(pillars.iter()) {
        assert_eq!(c.dimension, 1);
        assert!((c.x - (f64::from(px) + 0.5)).abs() < 1e-6);
        // WorldGenSpikes.java:48-50 creates the entity at the cap's Y.
        assert!((c.y - f64::from(top_y)).abs() < 1e-6);
        assert!((c.z - (f64::from(pz) + 0.5)).abs() < 1e-6);
    }

    // 2. Dragon flies smoothly in dim 1 without falling into the void!
    let dragon_eid = world
        .mobs
        .iter()
        .find(|m| m.mob_type == 63 && m.dimension == 1)
        .expect("dragon in dim 1")
        .entity_id;
    let start_pos = {
        let d = world.mobs.iter().find(|m| m.entity_id == dragon_eid).unwrap();
        (d.x, d.y, d.z)
    };
    for _ in 0..40 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let moved_pos = {
        let d = world.mobs.iter().find(|m| m.entity_id == dragon_eid).unwrap();
        (d.x, d.y, d.z)
    };
    assert!(
        (moved_pos.0 - start_pos.0).abs() + (moved_pos.2 - start_pos.2).abs() > 1.0,
        "Ender Dragon must fly smoothly through The End"
    );
    assert!(moved_pos.1 >= 55.0, "Alive Ender Dragon must never fall into the End void");

    // 3. Destroying an active linked Ender Crystal triggers explosion (S27) AND deals 10.0 damage to Dragon (unlinked does not)!
    let near_crystal_eid = next_eid;
    next_eid += 1;
    world.ender_crystals.push(EnderCrystal {
        entity_id: near_crystal_eid,
        dimension: 1,
        x: moved_pos.0 + 4.0,
        y: moved_pos.1,
        z: moved_pos.2,
    });
    world.mob_extra.entry(dragon_eid).or_default().active_crystal_eid = Some(near_crystal_eid);
    while rx1.try_recv().is_ok() {}
    let hp_before = world.mobs.iter().find(|m| m.entity_id == dragon_eid).unwrap().hp;
    assert!(destroy_non_mob_entity_in_dim(
        near_crystal_eid,
        Some(1),
        &mut world,
        &mut players,
        &mut next_eid
    ));
    let mut saw_explosion = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::Explosion { radius, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && (radius - 6.0).abs() < 0.01
        {
            saw_explosion = true;
        }
    }
    assert!(saw_explosion, "Destroying Ender Crystal must broadcast S27 Explosion(6.0)");
    let hp_after = world.mobs.iter().find(|m| m.entity_id == dragon_eid).unwrap().hp;
    assert!(
        hp_after < hp_before,
        "Destroying crystal within 32 blocks must damage Ender Dragon (before={hp_before}, after={hp_after})"
    );

    // 4. Killing Ender Dragon enters 200-tick death sequence, drops 12,000 XP IN dim=1 (NOT dim=0!), and builds Exit Portal!
    world.xp_orbs.clear();
    {
        let d = world.mobs.iter_mut().find(|m| m.entity_id == dragon_eid).unwrap();
        d.hurt_ticks = 0;
    }
    assert!(damage_mob_by_id(
        dragon_eid,
        500.0,
        [0.0, 0.0, 0.0],
        0,
        Some(1),
        0,
        &mut world,
        &players,
        &mut next_eid
    ));
    let (death_cx, death_cz) = {
        let d = world.mobs.iter().find(|m| m.entity_id == dragon_eid).unwrap();
        (d.x.floor() as i32, d.z.floor() as i32)
    };
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == dragon_eid).unwrap().dragon_death_ticks,
        1,
        "Fatal blow on Ender Dragon must start 200-tick death animation"
    );
    for _ in 0..205 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        !world.mobs.iter().any(|m| m.entity_id == dragon_eid),
        "Ender Dragon must despawn after 200-tick death sequence"
    );
    let dim1_xp: i32 = world
        .xp_orbs
        .iter()
        .filter(|o| o.dimension == 1)
        .map(|o| i32::from(o.value))
        .sum();
    let dim0_xp: i32 = world
        .xp_orbs
        .iter()
        .filter(|o| o.dimension == 0)
        .map(|o| i32::from(o.value))
        .sum();
    assert_eq!(dim1_xp, 12_000, "Ender Dragon must drop 12,000 XP orbs in dim=1");
    assert_eq!(dim0_xp, 0, "Ender Dragon must NOT leak XP orbs into dim=0");
    let portal_y = world.end_exit_portal_y.expect("Exit Portal must be built on dragon death");
    assert_eq!(portal_y, 63, "1.8.9 EntityDragon.generatePortal floor must be at Y=63 (portal at Y=64)");
    assert_eq!(
        world.get_block_in_dim(1, BlockPos::new(death_cx, portal_y + 5, death_cz)) >> 4,
        122,
        "Dragon Egg (122) must sit atop End Exit Portal pillar at dragon death XZ"
    );
}

#[test]
fn wave3_p0_constructible_golems_wither_and_boss_immunities() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 302,
            gamemode: 1,
            difficulty: 2,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 100, "Builder", 0, 0.5, 4.0, 0.5);
    p1.gamemode = 1;
    players.insert(1, p1);
    let mut next_eid = 600i32;

    // 1. Snow Golem (97) via hand-placed Pumpkin (86) atop 2 Snow blocks (80)
    world.set_block(BlockPos::new(5, 4, 5), 80 << 4);
    world.set_block(BlockPos::new(5, 5, 5), 80 << 4);
    while rx1.try_recv().is_ok() {}
    handle_block_placement(
        1,
        BlockPos::new(5, 5, 5),
        1,
        Some(ItemStack::new(86, 1, 0)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(world.get_block(BlockPos::new(5, 4, 5)), block_states::AIR);
    assert_eq!(world.get_block(BlockPos::new(5, 5, 5)), block_states::AIR);
    assert_eq!(world.get_block(BlockPos::new(5, 6, 5)), block_states::AIR);
    assert!(
        world.mobs.iter().any(|m| m.mob_type == 97 && (m.x - 5.5).abs() < 0.1 && (m.y - 4.05).abs() < 0.1 && (m.z - 5.5).abs() < 0.1),
        "Placing Pumpkin atop 2 Snow blocks must spawn SnowMan (97) at (5.5, 4.05, 5.5)"
    );
    let mut saw_120_snow = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if wp.id == 0x2A
            && let Ok(ServerPacket::Particles { count: 120, .. }) =
                ServerPacket::decode(wp.id, &wp.payload)
        {
            saw_120_snow = true;
        }
    }
    assert!(saw_120_snow, "Snow Golem spawn must emit 120 particles");

    // 2. Iron Golem (99) via Jack-o-Lantern (91) on Z-aligned T of 4 Iron Blocks (42) + 4 air corners
    {
        let p1 = players.get_mut(&1).unwrap();
        p1.x = 8.5;
        p1.z = 10.5;
    }
    world.set_block(BlockPos::new(10, 4, 10), 42 << 4);
    world.set_block(BlockPos::new(10, 5, 10), 42 << 4);
    world.set_block(BlockPos::new(10, 5, 9), 42 << 4);
    world.set_block(BlockPos::new(10, 5, 11), 42 << 4);
    // First block one air corner -> must NOT spawn Iron Golem!
    world.set_block(BlockPos::new(10, 4, 9), 1 << 4);
    handle_block_placement(
        1,
        BlockPos::new(10, 5, 10),
        1,
        Some(ItemStack::new(91, 1, 0)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert!(
        !world.mobs.iter().any(|m| m.mob_type == 99),
        "Obstructed bottom corner must prevent Iron Golem construction"
    );
    // Clear blocked corner & pumpkin, re-place Jack-o-Lantern -> must spawn player-created Iron Golem!
    world.set_block(BlockPos::new(10, 4, 9), block_states::AIR);
    world.set_block(BlockPos::new(10, 6, 10), block_states::AIR);
    while rx1.try_recv().is_ok() {}
    handle_block_placement(
        1,
        BlockPos::new(10, 5, 10),
        1,
        Some(ItemStack::new(91, 1, 0)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    let ig_eid = world
        .mobs
        .iter()
        .find(|m| m.mob_type == 99)
        .expect("Iron Golem (99) must spawn on valid T-shape")
        .entity_id;
    assert!(
        world.mob_extra.get(&ig_eid).is_some_and(|e| e.player_created),
        "Constructed Iron Golem must have player_created = true"
    );
    for bp in [
        BlockPos::new(10, 4, 10),
        BlockPos::new(10, 5, 10),
        BlockPos::new(10, 5, 9),
        BlockPos::new(10, 5, 11),
        BlockPos::new(10, 6, 10),
    ] {
        assert_eq!(world.get_block(bp), block_states::AIR, "Iron Golem block {bp:?} must clear");
    }
    let mut saw_ig_dw16 = false;
    let mut saw_ig_120 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if wp.id == 0x1C
            && let Ok(ServerPacket::EntityMetadata { entity_id, entries }) =
                ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == ig_eid
            && entries.iter().any(|e| {
                e.index == 16 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(1))
            })
        {
            saw_ig_dw16 = true;
        } else if wp.id == 0x2A
            && let Ok(ServerPacket::Particles { particle_id: 31, count: 120, .. }) =
                ServerPacket::decode(wp.id, &wp.payload)
        {
            saw_ig_120 = true;
        }
    }
    assert!(saw_ig_dw16, "Constructed Iron Golem must broadcast DW 16 = 1");
    assert!(saw_ig_120, "Constructed Iron Golem must broadcast 120 snowball particles");

    // 3. Wither (64): 4 Soul Sand (88) + 3 Wither Skulls (397:1 -> 144), placing RIGHT skull last!
    {
        let p1 = players.get_mut(&1).unwrap();
        p1.x = 20.5;
        p1.z = 18.5;
    }
    world.set_block(BlockPos::new(20, 4, 20), 88 << 4);
    world.set_block(BlockPos::new(20, 5, 20), 88 << 4);
    world.set_block(BlockPos::new(19, 5, 20), 88 << 4);
    world.set_block(BlockPos::new(21, 5, 20), 88 << 4);
    // Place left & middle skulls via hand placement
    handle_block_placement(
        1,
        BlockPos::new(19, 5, 20),
        1,
        Some(ItemStack::new(397, 1, 1)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    handle_block_placement(
        1,
        BlockPos::new(20, 5, 20),
        1,
        Some(ItemStack::new(397, 1, 1)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.skulls.get(&(0, BlockPos::new(19, 6, 20))).map(|s| s.skull_type),
        Some(1),
        "Placed Wither Skull must persist SkullState in world.skulls"
    );
    while rx1.try_recv().is_ok() {}
    // Place right skull last -> spawns Wither!
    handle_block_placement(
        1,
        BlockPos::new(21, 5, 20),
        1,
        Some(ItemStack::new(397, 1, 1)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    let wither_eid = world
        .mobs
        .iter()
        .find(|m| m.mob_type == 64)
        .expect("3 Wither Skulls atop Soul Sand T must spawn Wither (64)")
        .entity_id;
    {
        let w = world.mobs.iter().find(|m| m.entity_id == wither_eid).unwrap();
        assert!((w.hp - 100.0).abs() < 0.01, "Spawned Wither must start at 100.0 HP");
        assert_eq!(
            world.mob_extra.get(&wither_eid).map(|e| e.wither_invuln),
            Some(220),
            "Spawned Wither must have wither_invuln = 220"
        );
    }
    assert!(
        world.skulls.is_empty(),
        "Wither construction must clear all 3 world.skulls entries"
    );
    let mut saw_wither_dw20 = false;
    let mut saw_wither_hp100 = false;
    let mut saw_wither_120 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if wp.id == 0x1C
            && let Ok(ServerPacket::EntityMetadata { entity_id, entries }) =
                ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == wither_eid
        {
            if entries.iter().any(|e| {
                e.index == 20 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Int(220))
            }) {
                saw_wither_dw20 = true;
            }
            if entries.iter().any(|e| {
                e.index == 6
                    && matches!(e.value, valkyria_protocol::EntityMetadataValue::Float(v) if (v - 100.0).abs() < 0.01)
            }) {
                saw_wither_hp100 = true;
            }
        } else if wp.id == 0x2A
            && let Ok(ServerPacket::Particles { particle_id: 31, count: 120, .. }) =
                ServerPacket::decode(wp.id, &wp.payload)
        {
            saw_wither_120 = true;
        }
    }
    assert!(saw_wither_dw20, "Wither spawn must broadcast DW 20 = 220");
    assert!(saw_wither_hp100, "Wither spawn must broadcast DW 6 = 100.0");
    assert!(saw_wither_120, "Wither spawn must broadcast 120 snowball particles");

    // 4. Wither spawn explosion self-damage exclusion & drowning immunity
    if let Some(w) = world.mobs.iter_mut().find(|m| m.entity_id == wither_eid) {
        w.hp = 300.0;
    }
    world.mob_extra.entry(wither_eid).or_default().wither_invuln = 1;
    world.world_age += 1;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let w_after_blast = world.mobs.iter().find(|m| m.entity_id == wither_eid).unwrap();
    assert!(
        (w_after_blast.hp - 300.0).abs() < 0.01,
        "Wither must NOT take self-damage from its spawn charge explosion, got hp={}",
        w_after_blast.hp
    );

    // Submerge Wither head in water for 340 ticks -> must never drown (`64` in `can_breathe_underwater`)
    for bx in 30..=32 {
        for bz in 30..=32 {
            for by in 4..=10 {
                world.set_block(BlockPos::new(bx, by, bz), 9 << 4);
            }
        }
    }
    if let Some(w) = world.mobs.iter_mut().find(|m| m.entity_id == wither_eid) {
        w.x = 31.5;
        w.y = 5.0;
        w.z = 31.5;
        w.hp = 300.0;
    }
    for _ in 0..340 {
        world.world_age += 1;
        if let Some(w) = world.mobs.iter_mut().find(|m| m.entity_id == wither_eid) {
            w.x = 31.5;
            w.y = 5.0;
            w.z = 31.5;
        }
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let w_after_water = world.mobs.iter().find(|m| m.entity_id == wither_eid).unwrap();
    // Exact vanilla `EntityLivingBase.java:201` + `EntityWither.java:410`:
    // Wither does NOT override `canBreatheUnderwater()` so `air_ticks` ticks down,
    // while `EntityWither.attackEntityFrom` rejects `DamageSource.drown` so HP stays 300.0!
    assert!(
        (w_after_water.hp - 300.0).abs() < 0.01 && w_after_water.air_ticks < 300,
        "Wither must take 0 drown damage while air_ticks ticks down, got hp={}, air={}",
        w_after_water.hp,
        w_after_water.air_ticks
    );

    // 5. Dispenser-placed Pumpkin (86) spawns Snow Golem (97) & Dispenser-placed Wither Skull (397:1) spawns Wither (64)!
    let disp_pos = BlockPos::new(40, 6, 40);
    // Facing +X (meta = 5), front = (41, 6, 40) atop 2 Snow blocks at y=4,5
    world.set_block(BlockPos::new(41, 4, 40), 80 << 4);
    world.set_block(BlockPos::new(41, 5, 40), 80 << 4);
    world.set_block(disp_pos, (23 << 4) | 5);
    world.get_or_init_tile_inventory_in_dim(0, disp_pos, 9)[0] = Some(ItemStack::new(86, 1, 0));
    let snow_before = world.mobs.iter().filter(|m| m.mob_type == 97).count();
    dispense_from_block(0, disp_pos, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mobs.iter().filter(|m| m.mob_type == 97).count(),
        snow_before + 1,
        "Dispenser placing Pumpkin atop 2 Snow blocks must construct SnowMan (97)"
    );

    // Dispenser placing 3rd Wither Skull (397:1) completes Soul Sand T -> spawns Wither (64)!
    world.set_block(BlockPos::new(41, 4, 40), 88 << 4);
    world.set_block(BlockPos::new(41, 5, 40), 88 << 4);
    world.set_block(BlockPos::new(41, 5, 39), 88 << 4);
    world.set_block(BlockPos::new(41, 5, 41), 88 << 4);
    for wz in [39, 41] {
        let sp = BlockPos::new(41, 6, wz);
        world.set_block(sp, (144 << 4) | 1);
        world.skulls.insert(
            (0, sp),
            SkullState {
                skull_type: 1,
                rot: 0,
                owner: None,
                extra_type: None,
            },
        );
    }
    world.get_or_init_tile_inventory_in_dim(0, disp_pos, 9)[0] = Some(ItemStack::new(397, 1, 1));
    let withers_before = world.mobs.iter().filter(|m| m.mob_type == 64).count();
    dispense_from_block(0, disp_pos, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mobs.iter().filter(|m| m.mob_type == 64).count(),
        withers_before + 1,
        "Dispenser placing 3rd Wither Skull atop Soul Sand T must construct Wither (64)"
    );
}

#[test]
fn wave6_s1_dragon_1018_once_global_and_wither_1013_global() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p_end, rx_end) = make_wave8_player(1, 10, "InEnd", 1, 0.5, 65.0, 0.5);
    let (p_ow, rx_ow) = make_wave8_player(2, 11, "InOverworld", 0, 0.5, 4.0, 0.5);
    players.insert(1, p_end);
    players.insert(2, p_ow);
    let mut next_eid = 100;

    let deid = spawn_server_mob_in_dim(63, 1, 0.0, 70.0, 0.0, &mut world, &players, &mut next_eid).unwrap();
    while rx_end.try_recv().is_ok() {}
    while rx_ow.try_recv().is_ok() {}

    // Kill dragon via player attack -> enters 200-tick death animation; NO 1018 at death start!
    assert!(damage_mob_by_id(
        deid,
        500.0,
        [0.0, 0.0, 0.0],
        0,
        Some(1),
        0,
        &mut world,
        &players,
        &mut next_eid
    ));
    let count_1018 = |rx: &mpsc::Receiver<WriterCmd>| -> usize {
        let mut n = 0;
        while let Ok(WriterCmd::Send(wp)) = rx.try_recv() {
            if let Ok(ServerPacket::Effect {
                effect_id: 1018,
                disable_relative_volume: true,
                ..
            }) = ServerPacket::decode(wp.id, &wp.payload)
            {
                n += 1;
            }
        }
        n
    };
    assert_eq!(count_1018(&rx_end), 0, "Dragon death start must NOT emit duplicate S28(1018)");
    assert_eq!(count_1018(&rx_ow), 0);

    for _ in 0..205 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(count_1018(&rx_end), 1, "Dragon death at tick 200 must emit S28(1018) ONCE in dim 1");
    assert_eq!(count_1018(&rx_ow), 1, "Dragon death S28(1018) must broadcast GLOBALLY to Overworld (dim 0)");

    // Wither spawn S28(1013) must also broadcast globally across ALL dimensions!
    let weid = spawn_server_mob_in_dim(64, 0, 10.0, 10.0, 10.0, &mut world, &players, &mut next_eid).unwrap();
    world.mob_extra.entry(weid).or_default().wither_invuln = 1;
    while rx_end.try_recv().is_ok() {}
    while rx_ow.try_recv().is_ok() {}
    world.world_age += 1;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let saw_1013 = |rx: &mpsc::Receiver<WriterCmd>| -> bool {
        let mut hit = false;
        while let Ok(WriterCmd::Send(wp)) = rx.try_recv() {
            if matches!(
                ServerPacket::decode(wp.id, &wp.payload),
                Ok(ServerPacket::Effect {
                    effect_id: 1013,
                    disable_relative_volume: true,
                    ..
                })
            ) {
                hit = true;
            }
        }
        hit
    };
    assert!(saw_1013(&rx_ow), "Wither spawn must emit S28(1013) in Overworld");
    assert!(saw_1013(&rx_end), "Wither spawn S28(1013) must broadcast GLOBALLY to The End (dim 1)");
}

#[test]
fn pass39_wither_spawn_y_min_and_dispenser_aabb_achievement() {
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
        motd: Mutex::new("Pass39".to_string()),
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
    let uuid_str = offline_uuid("WitherBuilder");
    handle_server_event(
        ServerEvent::PlayerJoined {
            conn_id: 1,
            username: "WitherBuilder".to_string(),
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

    // 1. `BlockSkull.java:162`: sideways Wither built with final skull at y=1 must NOT spawn!
    let low_sand = [
        BlockPos::new(2, 1, 0),
        BlockPos::new(1, 1, 0),
        BlockPos::new(1, 1, -1),
        BlockPos::new(1, 1, 1),
    ];
    for bp in low_sand {
        world.set_block_in_dim(0, bp, 88 << 4);
    }
    world.set_block_in_dim(0, BlockPos::new(2, 1, -1), 0);
    world.set_block_in_dim(0, BlockPos::new(2, 1, 1), 0);
    for z in [-1, 0, 1] {
        let sp = BlockPos::new(0, 1, z);
        world.set_block_in_dim(0, sp, (144 << 4) | 1);
        world.skulls.insert(
            (0, sp),
            SkullState {
                skull_type: 1,
                rot: 0,
                owner: None,
                extra_type: None,
            },
        );
    }
    assert!(
        !try_spawn_wither_in_dim(0, BlockPos::new(0, 1, 0), &mut world, &mut players, &mut next_eid),
        "BlockSkull.java:162 must block Wither spawning when placed skull has y < 2"
    );
    assert!(world.mobs.iter().all(|m| m.mob_type != 64));

    // 2. Upright Wither at y=10..12 spawned directly via `try_spawn_wither_in_dim` (as dispenser does)
    //    must award `achievement.spawnWither` to player inside the 50-block expanded Wither AABB
    //    (including diagonal corner dx=45, dz=45 where Euclidean dist=63.6 > 50, AABB dist=45 < 50.45!).
    if let Some(p) = players.get_mut(&1) {
        p.x = 45.0;
        p.y = 10.0;
        p.z = 45.0;
    }
    let sand_blocks = [
        BlockPos::new(0, 10, 0),
        BlockPos::new(0, 11, 0),
        BlockPos::new(-1, 11, 0),
        BlockPos::new(1, 11, 0),
    ];
    for bp in sand_blocks {
        world.set_block_in_dim(0, bp, 88 << 4);
    }
    world.set_block_in_dim(0, BlockPos::new(-1, 10, 0), 0);
    world.set_block_in_dim(0, BlockPos::new(1, 10, 0), 0);
    for x in [-1, 0, 1] {
        let sp = BlockPos::new(x, 12, 0);
        world.set_block_in_dim(0, sp, (144 << 4) | 1);
        world.skulls.insert(
            (0, sp),
            SkullState {
                skull_type: 1,
                rot: 0,
                owner: None,
                extra_type: None,
            },
        );
    }
    assert!(try_spawn_wither_in_dim(
        0,
        BlockPos::new(0, 12, 0),
        &mut world,
        &mut players,
        &mut next_eid
    ));
    assert!(world.mobs.iter().any(|m| m.mob_type == 64));
    assert!(
        players
            .get(&1)
            .is_some_and(|p| p.achievements.contains_key("achievement.spawnWither")),
        "BlockSkull.java:186-192 must award achievement.spawnWither inside expanded AABB for dispenser & manual spawns"
    );
}
