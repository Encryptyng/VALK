use super::*;

#[test]
fn bug5_villager_trades_vary_by_profession() {
    let farmer = villager_trades_for_profession(0);
    let librarian = villager_trades_for_profession(1);
    let priest = villager_trades_for_profession(2);
    let blacksmith = villager_trades_for_profession(3);
    let butcher = villager_trades_for_profession(4);

    for (prof, trades) in [
        (0, &farmer),
        (1, &librarian),
        (2, &priest),
        (3, &blacksmith),
        (4, &butcher),
    ] {
        assert!(
            trades.len() >= 5,
            "Profession {prof} must have at least 5 vanilla trades"
        );
        assert!(
            trades.iter().any(|t| t.sell.item_id == 388 || t.buy_a.item_id == 388),
            "Profession {prof} must trade Emeralds (388)"
        );
    }

    // Distinct trade sets across all 5 professions
    assert_ne!(farmer[0].buy_a.item_id, librarian[0].buy_a.item_id);
    assert_ne!(librarian[0].buy_a.item_id, priest[0].buy_a.item_id);
    assert_ne!(priest[0].buy_a.item_id, blacksmith[0].buy_a.item_id);
    assert_ne!(blacksmith[0].buy_a.item_id, butcher[0].buy_a.item_id);

    // Librarian must include the classic 2-item trade: 1 Book (340) + 5 Emeralds (388) -> Enchanted Book (403)
    let ench_trade = librarian
        .iter()
        .find(|t| t.sell.item_id == 403)
        .expect("Librarian must offer Enchanted Book (403)");
    assert_eq!(ench_trade.buy_a.item_id, 340);
    assert_eq!(ench_trade.buy_a.count, 1);
    let buy_b = ench_trade.buy_b.as_ref().expect("Enchanted Book trade must use 2nd trade slot (buy_b)");
    assert_eq!(buy_b.item_id, 388);
    assert_eq!(buy_b.count, 5);
    assert!(ench_trade.sell.nbt.is_some(), "Enchanted Book must include StoredEnchantments NBT");
}

#[test]
fn wave3_p1_villager_trading_s19_14_metadata_baby_zombie_breed_hearts_and_crystal_fire() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 306,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 100, "Trader1", 0, 5.5, 4.0, 5.5);
    let (p2, rx2) = make_wave8_player(2, 101, "Trader2", 0, 6.5, 4.0, 5.5);
    p1.gamemode = 0;
    players.insert(1, p1);
    players.insert(2, p2);
    let mut next_eid = 1000i32;

    // 1. Villager trading: reject concurrent second trader, spawn XP at villager with +5 bonus + mob.villager.yes,
    //    and broadcast S19(14) VillagerHappy on restock!
    let vil_eid = spawn_server_mob_in_dim(120, 0, 7.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    // Open Villager GUI for Trader1
    handle_use_entity(1, vil_eid, 0, &mut world, &mut players, &mut next_eid);
    assert!(
        matches!(
            players[&1].open_window.as_ref().map(|w| &w.kind),
            Some(OpenContainerKind::Villager { entity_id, .. }) if *entity_id == vil_eid
        ),
        "First trader must open villager GUI"
    );
    // Trader2 tries to interact with same villager -> must be rejected!
    handle_use_entity(2, vil_eid, 0, &mut world, &mut players, &mut next_eid);
    assert!(
        players[&2].open_window.is_none(),
        "Concurrent second trader must be rejected while villager is trading"
    );

    // Execute first trade via slot click on output slot 2 -> XP at villager coords (>= 8 with +5 bonus) & mob.villager.yes!
    let (wid, buy_a) = match players[&1].open_window.as_ref().unwrap() {
        OpenContainer {
            window_id,
            kind: OpenContainerKind::Villager { offers, .. },
            ..
        } => (*window_id, offers[0].buy_a.clone()),
        _ => unreachable!(),
    };
    if let Some(OpenContainer {
        kind: OpenContainerKind::Villager { slots, .. },
        ..
    }) = players.get_mut(&1).unwrap().open_window.as_mut()
    {
        slots[0] = Some(buy_a);
    }
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, wid);
    world.xp_orbs.clear();
    while rx1.try_recv().is_ok() {}
    handle_click_window(1, wid, 2, 0, 1, 0, &mut world, &mut players, &mut next_eid);
    assert!(!world.xp_orbs.is_empty(), "Villager trade must spawn XP orb(s)");
    for orb in &world.xp_orbs {
        assert!(
            (orb.x - 7.5).abs() < 0.1 && (orb.z - 5.5).abs() < 0.1,
            "Trade XP orb must spawn at villager coordinates (7.5, _, 5.5), got ({}, {}, {})",
            orb.x,
            orb.y,
            orb.z
        );
    }
    let total_trade_xp: i16 = world.xp_orbs.iter().map(|o| o.value).sum();
    assert!(
        (8..=11).contains(&total_trade_xp),
        "First trade (restock trigger) must award 3..6 + 5 bonus XP (8..=11 total), got {}",
        total_trade_xp
    );
    let mut saw_yes_sound = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::SoundEffect { sound_name, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && sound_name == "mob.villager.yes"
        {
            saw_yes_sound = true;
        }
    }
    assert!(saw_yes_sound, "Villager trade must play mob.villager.yes sound");

    // Close window & tick 40 ticks -> triggers restock & emits S19(14) VillagerHappy!
    handle_close_window(1, wid, &mut world, &mut players, &mut next_eid);
    while rx1.try_recv().is_ok() {}
    let mut saw_s19_14 = false;
    for _ in 0..42 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
        while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
            if let Ok(ServerPacket::EntityStatus { entity_id, status: 14 }) =
                ServerPacket::decode(wp.id, &wp.payload)
                && entity_id == vil_eid
            {
                saw_s19_14 = true;
            }
        }
    }
    assert!(saw_s19_14, "Villager restock must emit S19(14) VillagerHappy");

    // 2. `send_mob_spawn_to_player` metadata coverage (saddled Pig, sheared Sheep, Wolf DW 18, Zombie Villager DW 13/14, Charged Creeper DW 17, Wither DW 20)
    let pig_id = spawn_server_mob_in_dim(90, 0, 10.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == pig_id).unwrap().saddled = true;
    let sheep_id = spawn_server_mob_in_dim(91, 0, 11.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let sh = world.mobs.iter_mut().find(|m| m.entity_id == sheep_id).unwrap();
        sh.sheep_color = 4;
        sh.sheared = true;
    }
    let wolf_id = spawn_server_mob_in_dim(95, 0, 12.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == wolf_id).unwrap().hp = 16.0;
    let zom_id = spawn_server_mob_in_dim(54, 0, 13.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let ex = world.mob_extra.entry(zom_id).or_default();
        ex.is_zombie_villager = true;
        ex.conversion_ticks = 300;
    }
    let crp_id = spawn_server_mob_in_dim(50, 0, 14.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    world.mob_extra.entry(crp_id).or_default().creeper_charged = true;
    let wth_id = spawn_server_mob_in_dim(64, 0, 15.5, 8.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    world.mob_extra.entry(wth_id).or_default().wither_invuln = 180;

    while rx2.try_recv().is_ok() {}
    for &eid in &[pig_id, sheep_id, wolf_id, zom_id, crp_id, wth_id] {
        let m = world.mobs.iter().find(|m| m.entity_id == eid).unwrap();
        send_mob_spawn_to_player(&players[&2], m, &world);
    }
    let (mut pig_ok, mut sheep_ok, mut wolf_ok, mut zom13_ok, mut zom14_ok, mut crp_ok, mut wth_ok) =
        (false, false, false, false, false, false, false);
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::EntityMetadata { entity_id, entries }) =
            ServerPacket::decode(wp.id, &wp.payload)
        {
            if entity_id == pig_id
                && entries.iter().any(|e| e.index == 16 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(1)))
            {
                pig_ok = true;
            }
            if entity_id == sheep_id
                && entries.iter().any(|e| e.index == 16 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(b) if (b & 0x10) != 0))
            {
                sheep_ok = true;
            }
            if entity_id == wolf_id
                && entries.iter().any(|e| e.index == 18 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Float(v) if (v - 16.0).abs() < 0.01))
            {
                wolf_ok = true;
            }
            if entity_id == zom_id
                && entries.iter().any(|e| e.index == 13 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(1)))
            {
                zom13_ok = true;
            }
            if entity_id == zom_id
                && entries.iter().any(|e| e.index == 14 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(1)))
            {
                zom14_ok = true;
            }
            if entity_id == crp_id
                && entries.iter().any(|e| e.index == 17 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(1)))
            {
                crp_ok = true;
            }
            if entity_id == wth_id
                && entries.iter().any(|e| e.index == 20 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Int(180)))
            {
                wth_ok = true;
            }
        }
    }
    assert!(pig_ok, "send_mob_spawn_to_player must sync saddled Pig DW 16 = 1");
    assert!(sheep_ok, "send_mob_spawn_to_player must sync sheared Sheep DW 16 bit 0x10");
    assert!(wolf_ok, "send_mob_spawn_to_player must sync Wolf DW 18 health");
    assert!(zom13_ok && zom14_ok, "send_mob_spawn_to_player must sync Zombie Villager DW 13 & converting DW 14");
    assert!(crp_ok, "send_mob_spawn_to_player must sync Charged Creeper DW 17 = 1");
    assert!(wth_ok, "send_mob_spawn_to_player must sync Wither invuln DW 20");

    // 3. Baby Zombie (54) & Baby PigZombie (57) NEVER grow up
    let bz_id = spawn_server_mob_in_dim(54, 0, 20.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
    let bpz_id = spawn_server_mob_in_dim(57, 0, 21.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
    for eid in [bz_id, bpz_id] {
        let m = world.mobs.iter_mut().find(|m| m.entity_id == eid).unwrap();
        m.is_baby = true;
        m.growth_ticks = -1;
    }
    world.world_age += 1;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert!(world.mobs.iter().find(|m| m.entity_id == bz_id).unwrap().is_baby, "Baby Zombie must never grow up");
    assert!(world.mobs.iter().find(|m| m.entity_id == bpz_id).unwrap().is_baby, "Baby PigZombie must never grow up");

    // 4. Feeding Cow Wheat emits S19(18) BreedHearts!
    let cow_id = spawn_server_mob_in_dim(92, 0, 5.5, 4.0, 6.5, &mut world, &players, &mut next_eid).unwrap();
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(296, 4, 0));
    players.get_mut(&1).unwrap().held_slot = 0;
    while rx1.try_recv().is_ok() {}
    handle_use_entity(1, cow_id, 0, &mut world, &mut players, &mut next_eid);
    let mut saw_s19_18 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityStatus { entity_id, status: 18 }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == cow_id
        {
            saw_s19_18 = true;
        }
    }
    assert!(saw_s19_18, "Feeding breeding animal must emit S19(18) BreedHearts");

    // WorldGenSpikes places bedrock at the crystal's position. Its first
    // EntityEnderCrystal.onUpdate replaces that block with fire.
    ensure_end_dragon_and_crystals(&mut world, &players, &mut next_eid);
    let first_crystal = world
        .ender_crystals
        .iter()
        .find(|c| c.dimension == 1)
        .expect("End crystals spawned in dim 1");
    let base_bp = BlockPos::new(
        first_crystal.x.floor() as i32,
        first_crystal.y.floor() as i32,
        first_crystal.z.floor() as i32,
    );
    assert_eq!(world.get_block_in_dim(1, base_bp), block_states::BEDROCK);
    tick_ender_crystals(&mut world, &players);
    assert_eq!(world.get_block_in_dim(1, base_bp) >> 4, 51);
}

#[test]
fn pass10_mobs_bosses_horses_villagers_and_tameables_1to1() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 10, "Pass10Hero", 0, 0.5, 4.0, 0.5);
    let (p_end, rx_end) = make_wave8_player(2, 11, "EndWatcher", 1, 0.5, 65.0, 0.5);
    players.insert(1, p1);
    players.insert(2, p_end);
    let mut next_eid = 100;

    // 1. `EntityDragon.java:507-509`: S28(1018) dragon death broadcast fires on `deathTicks == 1` (first death tick),
    //    NOT at tick 200, and fires ONCE globally!
    let deid = spawn_server_mob_in_dim(63, 1, 0.0, 70.0, 0.0, &mut world, &players, &mut next_eid).unwrap();
    assert!(damage_mob_by_id(deid, 500.0, [0.0; 3], 0, Some(2), 0, &mut world, &players, &mut next_eid));
    while rx1.try_recv().is_ok() {}
    while rx_end.try_recv().is_ok() {}
    world.world_age += 1;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let count_1018 = |rx: &mpsc::Receiver<WriterCmd>| -> usize {
        let mut n = 0;
        while let Ok(WriterCmd::Send(wp)) = rx.try_recv() {
            if matches!(
                ServerPacket::decode(wp.id, &wp.payload),
                Ok(ServerPacket::Effect { effect_id: 1018, disable_relative_volume: true, .. })
            ) {
                n += 1;
            }
        }
        n
    };
    assert_eq!(count_1018(&rx_end), 1, "Ender Dragon must broadcast S28(1018) on deathTicks == 1 (`EntityDragon.java:507`)");
    assert_eq!(count_1018(&rx1), 1, "Ender Dragon S28(1018) must reach Overworld globally on deathTicks == 1");

    // 2. `EntityWither.java:410-435`: Wither immune to undead mob attacks, `wither_block_break_timer` NOT overwritten
    //    while active (> 0), and hit boosts both `wither_idle_ticks` by +3!
    let weid = spawn_server_mob_in_dim(64, 0, 10.0, 10.0, 10.0, &mut world, &players, &mut next_eid).unwrap();
    world.mob_extra.entry(weid).or_default().wither_invuln = 0;
    let zeid = spawn_server_mob_in_dim(54, 0, 11.0, 10.0, 10.0, &mut world, &players, &mut next_eid).unwrap();
    assert!(
        !damage_mob_by_id_with_source(
            weid,
            5.0,
            [0.0; 3],
            0.0,
            DamageSourceKind::Melee,
            0,
            None,
            Some(zeid),
            0,
            &mut world,
            &players,
            &mut next_eid,
        ),
        "Wither must ignore attacks from non-player Undead mobs (`EntityWither.java:422-427`)"
    );
    assert!(damage_mob_by_id(weid, 5.0, [0.0; 3], 0, Some(1), 0, &mut world, &players, &mut next_eid));
    assert_eq!(world.mob_extra[&weid].wither_block_break_timer, 20);
    assert_eq!(world.mob_extra[&weid].wither_idle_ticks, [3, 3]);
    // Decrement timer to 5 and clear hurt_ticks -> second hit must NOT reset timer back to 20!
    world.mob_extra.get_mut(&weid).unwrap().wither_block_break_timer = 5;
    world.mobs.iter_mut().find(|m| m.entity_id == weid).unwrap().hurt_ticks = 0;
    assert!(damage_mob_by_id(weid, 5.0, [0.0; 3], 0, Some(1), 0, &mut world, &players, &mut next_eid));
    assert_eq!(
        world.mob_extra[&weid].wither_block_break_timer,
        5,
        "Hitting Wither while blockBreakCounter > 0 must NOT reset it (`EntityWither.java:429`)"
    );
    assert_eq!(world.mob_extra[&weid].wither_idle_ticks, [6, 6]);

    // 3. `EntityHorse.java:312-315, 460-470, 947-955`: Rider cannot hurt own mount, injured horse cannot mate,
    //    and Skeleton Horse (`cat_type == 4`) drops Bone (`352`) instead of Leather!
    let heid = spawn_server_mob_in_dim(100, 0, 20.0, 4.0, 20.0, &mut world, &players, &mut next_eid).unwrap();
    let heid2 = spawn_server_mob_in_dim(100, 0, 20.5, 4.0, 20.0, &mut world, &players, &mut next_eid).unwrap();
    {
        let h1 = world.mobs.iter_mut().find(|m| m.entity_id == heid).unwrap();
        h1.tamed = true;
        h1.rider_conn_id = Some(1);
    }
    assert!(
        !damage_mob_by_id(heid, 5.0, [0.0; 3], 0, Some(1), 0, &mut world, &players, &mut next_eid),
        "Horse rider must NOT be able to damage own mount (`EntityHorse.java:312-315`)"
    );
    {
        let h1 = world.mobs.iter_mut().find(|m| m.entity_id == heid).unwrap();
        h1.rider_conn_id = None;
        // Natural spawn can yield foals. Keep both parents adult so the
        // assertion below only observes new offspring of this pair.
        h1.is_baby = false;
        h1.growth_ticks = 0;
        h1.cat_type = 0;
        h1.hp = effective_mob_max_hp(h1, world.mob_extra.get(&heid)) * 0.5;
        h1.in_love_ticks = 600;
        let h2 = world.mobs.iter_mut().find(|m| m.entity_id == heid2).unwrap();
        h2.tamed = true;
        h2.is_baby = false;
        h2.growth_ticks = 0;
        h2.cat_type = 0;
        h2.hp = effective_mob_max_hp(h2, world.mob_extra.get(&heid2));
        h2.in_love_ticks = 600;
    }
    for _ in 0..65 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        !world.mobs.iter().any(|m| m.mob_type == 100 && m.is_baby),
        "Injured Horse must NOT mate (`EntityHorse.java:947-955`)"
    );
    let skel_horse = spawn_server_mob_in_dim(100, 0, 25.0, 4.0, 25.0, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == skel_horse).unwrap().cat_type = 4;
    world.dropped_items.clear();
    let dead_sh = world.mobs.iter().find(|m| m.entity_id == skel_horse).unwrap().clone();
    // Looting 3 guarantees >= 1 drop (`0..2 + 0..3`, try deterministic loop until drop appears)
    for _ in 0..8 {
        handle_mob_death(&dead_sh, 3, &mut world, &players, &mut next_eid);
    }
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 352),
        "Skeleton Horse must drop Bone (352) (`EntityHorse.java:460-470`)"
    );
    assert!(
        !world.dropped_items.iter().any(|d| d.stack.item_id == 334),
        "Skeleton Horse must NOT drop Leather (334)"
    );

    // 4. `EntityVillager.java:481-510, 797-799`: Baby villager hurt -> -3 reputation + S19(13) angry particles;
    //    Villager death suspends village mating season; Villager picks up Wheat Seeds (295)!
    let v_center = BlockPos::new(30, 4, 30);
    world.village_collection.villages.push(VanillaVillage {
        dimension: 0,
        center: v_center,
        radius: 32,
        doors: vec![VillageDoorInfo {
            pos: v_center,
            inside_dx: 1,
            inside_dz: 0,
            last_seen_tick: 0,
        }],
        villager_count: 1,
        golem_count: 0,
        aggressor: None,
        player_reputation: HashMap::new(),
        no_mating_ticks: 0,
    });
    let baby_v = spawn_server_mob_in_dim(120, 0, 30.5, 4.0, 30.5, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == baby_v).unwrap().is_baby = true;
    while rx1.try_recv().is_ok() {}
    assert!(damage_mob_by_id(baby_v, 1.0, [0.0; 3], 0, Some(1), 0, &mut world, &players, &mut next_eid));
    assert_eq!(
        world.village_collection.villages[0].player_reputation.get("Pass10Hero").copied(),
        Some(-3),
        "Hurting a baby Villager must subtract -3 village reputation (`EntityVillager.java:486`)"
    );
    let mut saw_angry_13 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if matches!(
            ServerPacket::decode(wp.id, &wp.payload),
            Ok(ServerPacket::EntityStatus { entity_id, status: 13 }) if entity_id == baby_v
        ) {
            saw_angry_13 = true;
        }
    }
    assert!(saw_angry_13, "Hurting a Villager must broadcast S19(13) VILLAGER_ANGRY");
    world.mobs.iter_mut().find(|m| m.entity_id == baby_v).unwrap().hurt_ticks = 0;
    assert!(damage_mob_by_id(baby_v, 50.0, [0.0; 3], 0, None, 0, &mut world, &players, &mut next_eid));
    // Move player near village and kill another villager -> triggers `end_mating_season`
    let adult_v = spawn_server_mob_in_dim(120, 0, 31.5, 4.0, 30.5, &mut world, &players, &mut next_eid).unwrap();
    assert!(damage_mob_by_id_with_source(
        adult_v,
        50.0,
        [0.0; 3],
        0.0,
        DamageSourceKind::Melee,
        0,
        None,
        Some(zeid),
        0,
        &mut world,
        &players,
        &mut next_eid,
    ));
    assert!(
        !world.village_collection.villages[0].is_mating_season(world.village_collection.tick_counter),
        "Villager killed by mob must call endMatingSeason() (`EntityVillager.java:504-508`)"
    );
    // Villager picks up Wheat Seeds (295) without immediately triggering mating love hearts!
    let seed_v = spawn_server_mob_in_dim(120, 0, 35.5, 4.0, 35.5, &mut world, &players, &mut next_eid).unwrap();
    world.dropped_items.clear();
    spawn_dropped_item_at_in_dim(0, 35.5, 4.0, 35.5, ItemStack::new(295, 1, 0), 0, &mut world, &players, &mut next_eid);
    world.world_age += 1;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert!(world.dropped_items.is_empty(), "Villager must pick up Wheat Seeds (295) (`EntityVillager.java:797`)");
    assert!(
        !world.mob_extra.get(&seed_v).is_some_and(|e| e.villager_willing_to_mate),
        "Wheat Seeds alone must not mark Villager willing to mate"
    );

    // 5. `EntityTameable.java:186-195`: Named tamed Wolf death sends private chat message to owner!
    let wolf_eid = spawn_server_mob_in_dim(95, 0, 1.5, 4.0, 1.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let w = world.mobs.iter_mut().find(|m| m.entity_id == wolf_eid).unwrap();
        w.tamed = true;
        w.owner_conn_id = Some(1);
        w.custom_name = Some("GoodBoi".to_string());
    }
    while rx1.try_recv().is_ok() {}
    let dead_w = world.mobs.iter().find(|m| m.entity_id == wolf_eid).unwrap().clone();
    handle_mob_death(&dead_w, 0, &mut world, &players, &mut next_eid);
    let mut saw_pet_death_chat = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::Chat { json, .. }) = ServerPacket::decode(wp.id, &wp.payload)
            && json.contains("GoodBoi died")
        {
            saw_pet_death_chat = true;
        }
    }
    assert!(saw_pet_death_chat, "Named tamed Wolf death must notify owner in chat (`EntityTameable.java:186-195`)");
}
