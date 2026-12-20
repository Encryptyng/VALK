use super::*;

#[test]
fn breathing_and_wall_samples_respect_player_game_modes() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut next = 2000;
    let head = BlockPos::new(8, 65, 8);
    world.set_block(head, block_states::WATER);
    // A lateral sample touches ice, while the center of the eyes is underwater.
    world.set_block(BlockPos::new(9, 65, 8), 79 << 4);
    for mode in [0, 1, 2, 3] {
        let (mut player, _rx) = make_wave8_player(1, 10, "Diver", 0, 8.8, 64.0, 8.5);
        player.gamemode = mode;
        let mut players = HashMap::from([(1, player)]);
        tick_player_vitals(&mut world, &mut players, &mut next);
        let p = &players[&1];
        let expected = if matches!(mode, 0 | 2) { (299, 19.0) } else { (300, 20.0) };
        assert_eq!((p.air_ticks, p.health), expected, "gamemode {mode}");
    }

    // Liquid level seven rounds its upper surface to a Java float. An eye
    // exactly at the surface breathes air, while an eye just below does not.
    world.set_block(head, (8 << 4) | 7);
    let surface = f64::from(66.0_f32 - (8.0_f32 / 9.0 - 1.0_f32 / 9.0));
    assert!(!is_eye_in_water_in_dim(0, 8.5, surface, 8.5, &mut world));
    assert!(is_eye_in_water_in_dim(0, 8.5, surface - 1e-8, 8.5, &mut world));
}

#[test]
fn wave10_part_a_s20_movement_speed_fall_state_water_eye_and_vitals() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(0),
        online_players: AtomicUsize::new(1),
        max_players: AtomicUsize::new(usize::from(DEFAULT_MAX_PLAYERS)),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Wave10A".to_string()),
        player_names_snapshot: Mutex::new(Vec::new()),
        compression_threshold: DEFAULT_COMPRESSION_THRESHOLD,
        access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
    });
    let (ev_tx, _ev_rx) = mpsc::channel::<ServerEvent>();
    let lan_ctx = LanPublishCtx {
        shared: Arc::clone(&shared),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 10, "Runner", 0, 8.5, 4.0, 8.5);
    p1.loaded_chunks.insert((0, 0));
    players.insert(1, p1);
    let mut next_eid = 100i32;

    let drain_s20_speed = |rx: &mpsc::Receiver<WriterCmd>| -> Vec<valkyria_protocol::EntityProperty> {
        let mut out = Vec::new();
        while let Ok(cmd) = rx.try_recv() {
            if let WriterCmd::Send(pkt) = cmd
                && pkt.id == 0x20
                && let Ok(ServerPacket::EntityProperties { properties, .. }) =
                    ServerPacket::decode(pkt.id, &pkt.payload)
            {
                for prop in properties {
                    if prop.key == "generic.movementSpeed" {
                        out.push(prop);
                    }
                }
            }
        }
        out
    };

    // 1. P0-1: S20PacketEntityProperties (`generic.movementSpeed`) for Speed (1) & Slowness (2)
    //    on apply, refresh/stack, expiry, Milk clear, and `/effect clear`!
    world.world_age = 100;
    while rx1.try_recv().is_ok() {}
    handle_chat_message(1, "/effect @p 1 1 1", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx); // Speed II for 1s (20 ticks)
    let s20s = drain_s20_speed(&rx1);
    assert_eq!(s20s.len(), 1, "Applying Speed II must emit S20 generic.movementSpeed");
    assert!((s20s[0].base_value - 0.1).abs() < 1e-6);
    assert_eq!(s20s[0].modifiers.len(), 1);
    assert_eq!(s20s[0].modifiers[0].uuid, SPEED_MODIFIER_UUID);
    assert_eq!(s20s[0].modifiers[0].operation, 2);
    assert!((s20s[0].modifiers[0].amount - (0.2f32 as f64) * 2.0).abs() < 1e-6);

    // Stack Slowness I alongside Speed II -> both UUIDs present!
    handle_chat_message(1, "/effect @p 2 10 0", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let s20s = drain_s20_speed(&rx1);
    assert_eq!(s20s.len(), 1);
    assert_eq!(s20s[0].modifiers.len(), 2);
    assert!(s20s[0].modifiers.iter().any(|m| m.uuid == SPEED_MODIFIER_UUID && m.operation == 2));
    assert!(s20s[0].modifiers.iter().any(|m| {
        m.uuid == SLOWNESS_MODIFIER_UUID
            && m.operation == 2
            && (m.amount - (-0.15f32 as f64)).abs() < 1e-6
    }));

    // Let Speed II (20 ticks) expire via tick_player_vitals -> S20 emitted with ONLY Slowness!
    for _ in 0..21 {
        tick_player_vitals(&mut world, &mut players, &mut next_eid);
    }
    let s20s = drain_s20_speed(&rx1);
    assert!(
        s20s.iter().any(|p| p.modifiers.len() == 1 && p.modifiers[0].uuid == SLOWNESS_MODIFIER_UUID),
        "Expiring Speed must emit S20 removing SPEED_MODIFIER_UUID while keeping SLOWNESS_MODIFIER_UUID"
    );

    // Milk bucket clears Slowness -> S20 emitted with 0 modifiers!
    {
        let p = players.get_mut(&1).unwrap();
        p.inventory[36] = Some(ItemStack::new(335, 1, 0)); // Milk Bucket
        p.held_slot = 0;
        p.item_use_start_tick = Some(world.world_age - 32);
    }
    tick_player_item_use(&mut world, &mut players, &mut next_eid);
    let s20s = drain_s20_speed(&rx1);
    assert!(
        s20s.iter().any(|p| p.modifiers.is_empty()),
        "Drinking Milk must emit S20 clearing movementSpeed modifiers"
    );

    // Apply Speed I then `/effect @p clear` -> S20 emitted with 0 modifiers!
    handle_chat_message(1, "/effect @p 1 10 0", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let _ = drain_s20_speed(&rx1);
    handle_chat_message(1, "/effect @p clear", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let s20s = drain_s20_speed(&rx1);
    assert!(
        s20s.iter().any(|p| p.modifiers.is_empty()),
        "/effect clear must emit S20 clearing movementSpeed modifiers"
    );

    // 2. P0-2: Exact `Entity.updateFallState`:
    //    (a) Landing tick's `-dy` MUST NOT be added to `fall_distance`!
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 12.5;
        p.y = 10.0;
        p.z = 12.5;
        p.on_ground = false;
        p.fall_distance = 0.0;
        p.health = 20.0;
        p.hurt_resistant_ticks = 0;
    }
    // Airborne drop of 3.0m -> fall_distance = 3.0
    update_player_move(1, Some((12.5, 7.0, 12.5)), None, false, &mut world, &mut players, &mut next_eid);
    assert!((players[&1].fall_distance - 3.0).abs() < 1e-4);
    // Landing tick drops an additional 0.5m (total 3.5m if wrongly added, 3.0m in vanilla!) -> ZERO fall damage!
    update_player_move(1, Some((12.5, 6.5, 12.5)), None, true, &mut world, &mut players, &mut next_eid);
    assert!(
        (players[&1].health - 20.0).abs() < 1e-4,
        "Landing tick -dy must NOT be added before fall damage (got health={})",
        players[&1].health
    );

    //    (b) 0.6 x 1.8 AABB edge water/cobweb reset! Center is on stone at x=20, water at x=19, player at x=20.2 (min_x=19.9 -> water!)
    world.set_block_in_dim(0, BlockPos::new(19, 4, 20), 9 << 4); // Still Water at x=19
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 20.2;
        p.y = 14.0;
        p.z = 20.5;
        p.on_ground = false;
        p.fall_distance = 0.0;
        p.health = 20.0;
    }
    update_player_move(1, Some((20.2, 4.0, 20.5)), None, false, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].fall_distance, 0.0,
        "Water touching edge of 0.6x1.8 player AABB must reset fall_distance"
    );
    update_player_move(1, Some((20.2, 4.0, 20.5)), None, true, &mut world, &mut players, &mut next_eid);
    assert!((players[&1].health - 20.0).abs() < 1e-4);
    // Cobweb on AABB edge also resets fall_distance
    world.set_block_in_dim(0, BlockPos::new(19, 4, 20), 30 << 4); // Cobweb
    {
        let p = players.get_mut(&1).unwrap();
        p.y = 14.0;
        p.on_ground = false;
        p.fall_distance = 0.0;
    }
    update_player_move(1, Some((20.2, 4.0, 20.5)), None, false, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].fall_distance, 0.0, "Cobweb on AABB edge must reset fall_distance");
    world.set_block_in_dim(0, BlockPos::new(19, 4, 20), 0);

    //    (c) Signed `i8` Jump Boost amplifier (`amp = 128` -> `-128i8` -> increases fall damage!)
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 25.5;
        p.y = 9.0;
        p.z = 25.5;
        p.on_ground = false;
        p.fall_distance = 0.0;
        p.health = 20.0;
        p.hurt_resistant_ticks = 0;
        p.effects.insert(8, ActivePotionEffect::new(128, 200)); // 128u8 as i8 = -128!
    }
    update_player_move(1, Some((25.5, 4.0, 25.5)), None, false, &mut world, &mut players, &mut next_eid);
    update_player_move(1, Some((25.5, 4.0, 25.5)), None, true, &mut world, &mut players, &mut next_eid);
    assert!(
        players[&1].health <= 0.0,
        "Jump Boost amp=128 (signed -128) must massively increase fall damage, killing player (got health={})",
        players[&1].health
    );
    // Restore player alive for remaining checks
    {
        let p = players.get_mut(&1).unwrap();
        p.effects.clear();
        p.is_dead = false;
        p.health = 20.0;
        p.hurt_resistant_ticks = 0;
    }

    // 3. P0-4: Exact Water Surface Height (`is_eye_in_water_in_dim`)
    // Flowing shallow water (id=8, meta=7): liquid_height_percent(7)=8/9, surface = by + 1 - (8/9 - 1/9) = by + 2/9 ≈ by + 0.2222
    let wpos = BlockPos::new(30, 5, 30);
    world.set_block_in_dim(0, wpos, (8 << 4) | 7);
    assert!(
        !is_eye_in_water_in_dim(0, 30.5, 5.5, 30.5, &mut world),
        "Eye at y=5.5 above flowing meta=7 water surface (5.222) must NOT count as submerged"
    );
    assert!(
        is_eye_in_water_in_dim(0, 30.5, 5.1, 30.5, &mut world),
        "Eye at y=5.1 below flowing meta=7 water surface (5.222) MUST count as submerged"
    );
    // Full source water (meta=0): surface = by + 1.0 -> eye at 5.9 IS submerged
    world.set_block_in_dim(0, wpos, 9 << 4);
    assert!(is_eye_in_water_in_dim(0, 30.5, 5.9, 30.5, &mut world));

    // Player drowning check uses `is_eye_in_water_in_dim`: standing with eyes at 5.5 in meta=7 does NOT drain air!
    world.set_block_in_dim(0, wpos, (8 << 4) | 7);
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 30.5;
        p.y = 5.5 - 1.62; // eye_y = 5.5 (above 5.222)
        p.z = 30.5;
        p.air_ticks = 300;
    }
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].air_ticks, 300, "Player above shallow water surface must NOT lose air");
    // Lower player so eye_y = 5.1 (< 5.222) -> air_ticks drains to 299!
    players.get_mut(&1).unwrap().y = 5.1 - 1.62;
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].air_ticks, 299, "Player below water surface MUST lose air");

    // 4. P1-15 & P2 Vitals: Movement exhaustion (ladder=0, jump vs knockback, rounded cm),
    //    Creative cannot eat Cake or Golden/Notch Apples, Peaceful starvation with naturalRegeneration=false,
    //    `/effect` instant potions (6, 7, 23) use raw seconds and do not double-apply Saturation!
    world.set_block_in_dim(0, BlockPos::new(40, 4, 40), (65 << 4) | 2); // Ladder
    world.set_block_in_dim(0, BlockPos::new(40, 5, 40), (65 << 4) | 2);
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 40.5;
        p.y = 4.0;
        p.z = 40.5;
        p.on_ground = false;
        p.food_exhaustion = 0.0;
        p.is_sprinting = false;
    }
    update_player_move(1, Some((40.5, 5.0, 40.5)), None, false, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].food_exhaustion, 0.0, "Climbing ladder must add 0 movement exhaustion");

    // Jump exhaustion: normal jump adds 0.2, but hurt knockback (hurt_resistant_ticks >= 18) does NOT!
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 45.5;
        p.y = 4.0;
        p.z = 45.5;
        p.on_ground = true;
        p.food_exhaustion = 0.0;
        p.hurt_resistant_ticks = 20;
    }
    update_player_move(1, Some((45.5, 4.42, 45.5)), None, false, &mut world, &mut players, &mut next_eid);
    assert!(
        players[&1].food_exhaustion < 0.05,
        "Knockback lift during hurt_resistant_ticks=20 must NOT add 0.2 jump exhaustion (got {})",
        players[&1].food_exhaustion
    );
    {
        let p = players.get_mut(&1).unwrap();
        p.y = 4.0;
        p.on_ground = true;
        p.food_exhaustion = 0.0;
        p.hurt_resistant_ticks = 0;
    }
    update_player_move(1, Some((45.5, 4.42, 45.5)), None, false, &mut world, &mut players, &mut next_eid);
    assert!(
        (players[&1].food_exhaustion - 0.2).abs() < 1e-4,
        "Real jump from ground must add 0.2 exhaustion (got {})",
        players[&1].food_exhaustion
    );

    // Creative mode cannot eat Cake (92) or Golden/Notch Apples (322)!
    let cake_pos = BlockPos::new(46, 4, 45);
    world.set_block_in_dim(0, cake_pos, 92 << 4);
    {
        let p = players.get_mut(&1).unwrap();
        p.gamemode = 1; // Creative
        p.food = 10;
        p.inventory[36] = Some(ItemStack::new(322, 1, 0)); // Golden Apple
        p.held_slot = 0;
        p.item_use_start_tick = None;
    }
    let _ = try_activate_block(1, cake_pos, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block_in_dim(0, cake_pos), 92 << 4, "Creative must NOT eat Cake");
    handle_block_placement(
        1,
        BlockPos::new(-1, -1, -1),
        -1,
        Some(ItemStack::new(322, 1, 0)),
        0,
        0,
        0,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert!(
        players[&1].item_use_start_tick.is_none(),
        "Creative mode must NOT start eating Golden Apple (`!disableDamage`)"
    );

    // Peaceful starvation when `food == 0 && !natural_regeneration`!
    world.config.difficulty = 0; // Peaceful
    world.gamerules.natural_regeneration = false;
    {
        let p = players.get_mut(&1).unwrap();
        p.gamemode = 0;
        p.food = 0;
        p.saturation = 0.0;
        p.health = 15.0;
        p.food_tick_timer = 79;
        p.hurt_resistant_ticks = 0;
    }
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert!(
        (players[&1].health - 14.0).abs() < 1e-4,
        "Peaceful with food=0 and naturalRegeneration=false must starve 1 HP (got {})",
        players[&1].health
    );

    // `/effect` instant potions (6, 7, 23): `seconds` used directly (no x20), Saturation not double-applied!
    world.config.difficulty = 2;
    {
        let p = players.get_mut(&1).unwrap();
        p.effects.clear();
        p.food = 10;
        p.saturation = 0.0;
        p.health = 10.0;
    }
    handle_chat_message(1, "/effect @p 6 2 0", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(
        players[&1].effects.get(&6).map(|e| e.duration),
        Some(2),
        "Instant Health (6) `/effect @p 6 2` must use raw duration=2 ticks (NOT 40)"
    );
    handle_chat_message(1, "/effect @p 23 1 0", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(
        players[&1].effects.get(&23).map(|e| e.duration),
        Some(1),
        "Saturation (23) `/effect @p 23 1` must use raw duration=1 tick (NOT 20)"
    );
    // Before ticking vitals, food should STILL be 10 (no immediate double-application in commands.rs!);
    // after 1 tick of vitals, food becomes 11 (+1 for amp 0) and effect expires!
    assert_eq!(players[&1].food, 10, "Saturation (23) must not double-apply before vitals tick");
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].food, 11, "Saturation (23) must apply +1 food exactly once");
    assert!(!players[&1].effects.contains_key(&23));
}

#[test]
fn wave10_part_b1_scoreboards_json_validation_and_worldborder() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(0),
        online_players: AtomicUsize::new(2),
        max_players: AtomicUsize::new(usize::from(DEFAULT_MAX_PLAYERS)),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Wave10B1".to_string()),
        player_names_snapshot: Mutex::new(Vec::new()),
        compression_threshold: DEFAULT_COMPRESSION_THRESHOLD,
        access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
    });
    let (ev_tx, _ev_rx) = mpsc::channel::<ServerEvent>();
    let lan_ctx = LanPublishCtx {
        shared: Arc::clone(&shared),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 10, "Alice", 0, 0.5, 4.0, 0.5);
    let (p2, rx2) = make_wave8_player(2, 11, "NetherBob", -1, 50.0, 64.0, 50.0);
    players.insert(1, p1);
    players.insert(2, p2);
    let mut next_eid = 100i32;

    let drain_decoded = |rx: &mpsc::Receiver<WriterCmd>| -> Vec<ServerPacket> {
        let mut out = Vec::new();
        while let Ok(cmd) = rx.try_recv() {
            if let WriterCmd::Send(pkt) = cmd
                && let Ok(dec) = ServerPacket::decode(pkt.id, &pkt.payload)
            {
                out.push(dec);
            }
        }
        out
    };

    // 1. Scoreboards: health -> "hearts", duplicate reject, wire lengths, empty S3E(3) skip,
    //    19 display slots, team color suffix="§r", teams list/empty, players enable/test/operation!
    let _ = drain_decoded(&rx1);
    handle_chat_message(1, "/scoreboard objectives add hp health Health", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pkts = drain_decoded(&rx1);
    assert!(pkts.iter().any(|p| matches!(
        p,
        ServerPacket::ScoreboardObjective { name, mode: 0, render_type: Some(rt), .. }
            if name == "hp" && rt == "hearts"
    )), "health criteria must emit render_type = \"hearts\"");

    // Duplicate objective must be rejected and NOT broadcast S3B(0)!
    handle_chat_message(1, "/scoreboard objectives add hp dummy Dup", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pkts = drain_decoded(&rx1);
    assert!(!pkts.iter().any(|p| matches!(p, ServerPacket::ScoreboardObjective { .. })),
        "Duplicate objective add must NOT broadcast S3B(0)");

    // Protocol 47 wire-length validation: name > 16, display > 32, player > 40 rejected!
    handle_chat_message(1, "/scoreboard objectives add abcdefghijklmnopq dummy TooLongName", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(!world.objectives.contains_key("abcdefghijklmnopq"));
    handle_chat_message(1, "/scoreboard objectives add okobj dummy 123456789012345678901234567890123", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(!world.objectives.contains_key("okobj"));
    let long_player = "p".repeat(41);
    handle_chat_message(1, &format!("/scoreboard players set {long_player} hp 5"), &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(!world.scores.contains_key(&(long_player, "hp".to_string())));

    // 19 display slots (`sidebar.team.red` -> slot 15)
    let _ = drain_decoded(&rx1);
    handle_chat_message(1, "/scoreboard objectives setdisplay sidebar.team.red hp", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pkts = drain_decoded(&rx1);
    assert!(pkts.iter().any(|p| matches!(
        p,
        ServerPacket::DisplayScoreboard { position: 15, score_name } if score_name == "hp"
    )), "sidebar.team.red must map to Protocol 47 slot 15");
    assert_eq!(world.display_slots[15].as_deref(), Some("hp"));

    // Teams: add, duplicate reject, color sets prefix+suffix="§r", join + duplicate join skips S3E(3), list, empty!
    handle_chat_message(1, "/scoreboard teams add redteam Red", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let _ = drain_decoded(&rx1);
    handle_chat_message(1, "/scoreboard teams add redteam Dup", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pkts = drain_decoded(&rx1);
    assert!(!pkts.iter().any(|p| matches!(p, ServerPacket::Teams { .. })),
        "Duplicate team add must NOT broadcast S3E(0)");

    handle_chat_message(1, "/scoreboard teams option redteam color red", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.teams["redteam"].prefix, "§c");
    assert_eq!(world.teams["redteam"].suffix, "§r");

    handle_chat_message(1, "/scoreboard teams join redteam Alice", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let _ = drain_decoded(&rx1);
    // Re-joining Alice (already in team) -> `to_add` empty -> MUST skip broadcasting S3E(3)!
    handle_chat_message(1, "/scoreboard teams join redteam Alice", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pkts = drain_decoded(&rx1);
    assert!(!pkts.iter().any(|p| matches!(p, ServerPacket::Teams { mode: 3, .. })),
        "Joining already-present member must skip broadcasting empty S3E(3)");

    // `teams list` and `teams list redteam`
    handle_chat_message(1, "/scoreboard teams list redteam", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pkts = drain_decoded(&rx1);
    assert!(pkts.iter().any(|p| matches!(p, ServerPacket::Chat { json, .. } if json.contains("Alice"))));

    // `teams empty redteam`
    handle_chat_message(1, "/scoreboard teams empty redteam", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(world.teams["redteam"].members.is_empty());

    // `players enable` rejects non-trigger, accepts trigger
    handle_chat_message(1, "/scoreboard objectives add trig trigger", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let _ = drain_decoded(&rx1);
    handle_chat_message(1, "/scoreboard players enable Alice hp", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(!world.enabled_triggers.contains(&("Alice".to_string(), "hp".to_string())));
    handle_chat_message(1, "/scoreboard players enable Alice trig", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(world.enabled_triggers.contains(&("Alice".to_string(), "trig".to_string())));

    // `players test` & `players operation` (`+=, -=, *=, /=, %=, =, <, >, ><`)
    handle_chat_message(1, "/scoreboard objectives add math dummy", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard players set A math 10", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard players set B math 3", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let _ = drain_decoded(&rx1);
    handle_chat_message(1, "/scoreboard players test A math 5 15", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pkts = drain_decoded(&rx1);
    assert!(pkts.iter().any(|p| matches!(p, ServerPacket::Chat { json, .. } if json.contains("in range 5 to 15"))));

    handle_chat_message(1, "/scoreboard players operation A math += B math", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores[&("A".to_string(), "math".to_string())], 13);
    handle_chat_message(1, "/scoreboard players operation A math -= B math", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores[&("A".to_string(), "math".to_string())], 10);
    handle_chat_message(1, "/scoreboard players operation A math *= B math", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores[&("A".to_string(), "math".to_string())], 30);
    handle_chat_message(1, "/scoreboard players operation A math /= B math", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores[&("A".to_string(), "math".to_string())], 10);
    handle_chat_message(1, "/scoreboard players operation A math %= B math", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores[&("A".to_string(), "math".to_string())], 1);
    handle_chat_message(1, "/scoreboard players operation A math > B math", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores[&("A".to_string(), "math".to_string())], 3);
    handle_chat_message(1, "/scoreboard players set A math 20", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard players operation A math < B math", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores[&("A".to_string(), "math".to_string())], 3);
    handle_chat_message(1, "/scoreboard players set A math 7", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard players operation A math >< B math", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores[&("A".to_string(), "math".to_string())], 3);
    assert_eq!(world.scores[&("B".to_string(), "math".to_string())], 7);
    handle_chat_message(1, "/scoreboard players operation A math = B math", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores[&("A".to_string(), "math".to_string())], 7);

    // 2. `/tellraw` & `/title` JSON validation
    let _ = drain_decoded(&rx1);
    handle_chat_message(1, "/tellraw @a {not_valid_json", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pkts = drain_decoded(&rx1);
    assert!(
        !pkts.iter().any(|p| matches!(p, ServerPacket::Chat { json, .. } if json.contains("not_valid_json"))),
        "Malformed /tellraw JSON must NOT be sent raw to clients"
    );
    handle_chat_message(1, "/title @a title {broken", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pkts = drain_decoded(&rx1);
    assert!(
        !pkts.iter().any(|p| matches!(p, ServerPacket::Title { .. })),
        "Malformed /title JSON must NOT send S45"
    );
    handle_chat_message(1, r#"/tellraw @a {"text":"valid_tellraw"}"#, &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pkts = drain_decoded(&rx1);
    assert!(pkts.iter().any(|p| matches!(p, ServerPacket::Chat { json, .. } if json.contains("valid_tellraw"))));
    handle_chat_message(1, r#"/title @a title {"text":"valid_title"}"#, &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pkts = drain_decoded(&rx1);
    assert!(pkts.iter().any(|p| matches!(p, ServerPacket::Title { action: 0, text_json: Some(t), .. } if t.contains("valid_title"))));

    // 3. WorldBorder live lerping + `/worldborder center` +0.5 + `/worldborder add` honoring lerp + 1:8 Nether scaling!
    let _ = drain_decoded(&rx1);
    let _ = drain_decoded(&rx2);
    handle_chat_message(1, "/worldborder center 80 160", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!((world.world_border.center_x - 80.5).abs() < 1e-6);
    assert!((world.world_border.center_z - 160.5).abs() < 1e-6);
    // Nether player receives 1/8 scaled SET_CENTER!
    let nether_pkts = drain_decoded(&rx2);
    assert!(
        nether_pkts.iter().any(|p| matches!(
            p,
            ServerPacket::WorldBorder { action: 2, raw_tail }
                if matches!(
                    valkyria_protocol::decode_world_border_tail(2, raw_tail),
                    Some(valkyria_protocol::WorldBorderEvent::SetCenter { x, z })
                        if (x - 80.5 / 8.0).abs() < 1e-4 && (z - 160.5 / 8.0).abs() < 1e-4
                )
        )),
        "Nether player must receive 1:8 scaled WorldBorder SET_CENTER"
    );

    handle_chat_message(1, "/worldborder set 100", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/worldborder set 200 10", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    for _ in 0..100 {
        world.world_border.tick(); // 100 ticks = 5,000ms = halfway!
    }
    assert!(
        (world.world_border.current_diameter() - 150.0).abs() < 1e-4,
        "Mid-lerp current_diameter() must be 150.0 (got {})",
        world.world_border.current_diameter()
    );
    assert_eq!(world.world_border.lerp_remaining_ms, 5_000);

    // S44 INITIALIZE in Nether encodes 1:8 center + live current/target/remaining!
    let init_pkt = pkt_world_border_initialize_for_dim(&world.world_border, -1);
    let ServerPacket::WorldBorder { action: 3, raw_tail } =
        ServerPacket::decode(init_pkt.id, &init_pkt.payload).unwrap()
    else {
        panic!("expected S44 INITIALIZE");
    };
    let Some(valkyria_protocol::WorldBorderEvent::Initialize {
        x,
        z,
        old_diameter,
        new_diameter,
        speed,
        ..
    }) = valkyria_protocol::decode_world_border_tail(3, &raw_tail)
    else {
        panic!("failed to decode S44 INITIALIZE");
    };
    assert!((x - 80.5 / 8.0).abs() < 1e-4);
    assert!((z - 160.5 / 8.0).abs() < 1e-4);
    assert!((old_diameter - 150.0).abs() < 1e-4);
    assert!((new_diameter - 200.0).abs() < 1e-4);
    assert_eq!(speed, 5_000);

    // `/worldborder add 75` (0 seconds) mid-lerp matches vanilla `CommandWorldBorder.java:70-74`:
    // adds delta to live `current_diameter()` (150 + 75 = 225) over existing `lerp_remaining_ms` (5000ms)!
    handle_chat_message(1, "/worldborder add 75", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!((world.world_border.target_diameter() - 225.0).abs() < 1e-4);
    assert_eq!(world.world_border.lerp_remaining_ms, 5_000);

    // Nether out-of-border damage uses 1:8 scaled center!
    // Set center (800.0, 0.0) in Overworld -> (100.0, 0.0) in Nether, diameter = 20.0 (half = 10.0), buffer = 0.0.
    world.world_border.center_x = 800.0;
    world.world_border.center_z = 0.0;
    world.world_border.set_transition(20.0, 20.0, 0);
    world.world_border.damage_buffer = 0.0;
    world.world_border.damage_per_block = 1.0;
    {
        let p = players.get_mut(&2).unwrap();
        p.x = 120.0; // 20 blocks outside Nether center (100.0) -> outside half=10.0!
        p.z = 0.0;
        p.health = 20.0;
        p.hurt_resistant_ticks = 0;
    }
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert!(
        players[&2].health < 20.0,
        "Nether player outside 1:8-scaled WorldBorder must take border damage (got health={})",
        players[&2].health
    );
}

#[test]
fn pass31_stats_achievements_login_s37_general_stats_respawn_lift_pause_save_parity() {
    let dir = std::env::temp_dir().join(format!(
        "valkyria_pass31_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::create_dir_all(&dir);

    // 1. Initial login S37PacketStatistics (`ServerConfigurationManager.java:133-134`):
    //    even a fresh player receives S37 (`0x37`) on join so client `stats_initialized` sets to true!
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            allow_cheats: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(dir.clone()),
    );
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(0),
        online_players: AtomicUsize::new(0),
        max_players: AtomicUsize::new(8),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Pass31".to_string()),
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
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let mut next_eid = 10i32;

    let (tx1, rx1) = mpsc::channel();
    let uuid1_str = offline_uuid("Pass31Alice");
    let uuid1 = [0x31u8; 16];
    handle_server_event(
        ServerEvent::PlayerJoined {
            conn_id: 1,
            username: "Pass31Alice".to_string(),
            uuid_str: uuid1_str.clone(),
            uuid_bytes: uuid1,
            tx: tx1,
        },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    let mut saw_initial_s37 = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if pkt.id == 0x37 {
            saw_initial_s37 = true;
        }
    }
    assert!(
        saw_initial_s37,
        "PlayerJoined must send initial S37PacketStatistics (`ServerConfigurationManager.java:133-134`)"
    );

    // 2. StatList.replaceAllSimilarBlocks (`StatList.java:216-244`):
    //    mining Grass (2) records canonical Dirt (3), and Lit Redstone Ore (74) records 73!
    assert_eq!(canonical_mine_block_stat_id(2), 3);
    assert_eq!(canonical_mine_block_stat_id(60), 3);
    assert_eq!(canonical_mine_block_stat_id(62), 61);
    assert_eq!(canonical_mine_block_stat_id(74), 73);
    assert_eq!(canonical_mine_block_stat_id(124), 123);
    assert_eq!(canonical_mine_block_stat_id(94), 93);
    assert_eq!(canonical_mine_block_stat_id(150), 149);
    assert_eq!(canonical_mine_block_stat_id(75), 76);
    assert_eq!(canonical_mine_block_stat_id(91), 86);
    assert_eq!(canonical_mine_block_stat_id(43), 44);
    assert_eq!(canonical_mine_block_stat_id(125), 126);
    assert_eq!(canonical_mine_block_stat_id(181), 182);

    let grass_pos = BlockPos::new(2, 4, 2);
    world.set_block(grass_pos, 2 << 4);
    handle_player_digging_with_face(1, 2, grass_pos, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].stats_mine_block.get(&3),
        Some(&1),
        "Mining Grass (2) must increment canonical stat.mineBlock.3 (Dirt)"
    );
    assert_eq!(players[&1].stats_mine_block.get(&2), None);

    // 3. General stats: timeSinceDeath, cake, cauldron, noteblock, chest, drop, breakItem, damageTaken, deaths, entityKilledBy!
    step_world_tick(&mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(
        players[&1].stats_general.get("stat.timeSinceDeath"),
        Some(&1),
        "step_world_tick must increment stat.timeSinceDeath while alive"
    );

    // Cake slice eaten
    let cake_pos = BlockPos::new(3, 4, 2);
    world.set_block(cake_pos, 92 << 4);
    players.get_mut(&1).unwrap().food = 10;
    assert!(try_activate_block(
        1,
        cake_pos,
        &mut world,
        &mut players,
        &mut next_eid
    ));
    assert_eq!(players[&1].stats_general.get("stat.cakeSlicesEaten"), Some(&1));

    // NoteBlock tune (right-click) + play (left-click)
    let nb_pos = BlockPos::new(4, 4, 2);
    world.set_block(nb_pos, 25 << 4);
    assert!(try_activate_block(
        1,
        nb_pos,
        &mut world,
        &mut players,
        &mut next_eid
    ));
    handle_player_digging_with_face(1, 0, nb_pos, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].stats_general.get("stat.noteblockTuned"), Some(&1));
    assert_eq!(players[&1].stats_general.get("stat.noteblockPlayed"), Some(&1));

    // Chest opened
    let chest_pos = BlockPos::new(5, 4, 2);
    world.set_block(chest_pos, 54 << 4);
    assert!(try_activate_block(
        1,
        chest_pos,
        &mut world,
        &mut players,
        &mut next_eid
    ));
    assert_eq!(players[&1].stats_general.get("stat.chestOpened"), Some(&1));

    // Held tool break -> stat.breakItem.<id>
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(270, 1, 59)); // Wood Pickaxe at max durability
    damage_held_tool_in_survival(1, 1, &mut world, &mut players);
    assert_eq!(
        players[&1].stats_break_item.get(&270),
        Some(&1),
        "Breaking a tool must record stat.breakItem.<id>"
    );

    // Q item drop -> stat.drop
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(4, 5, 0));
    handle_player_digging_with_face(1, 4, BlockPos::new(0, 0, 0), 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].stats_general.get("stat.drop"), Some(&1));

    // 4. Achievement chat broadcast (`StatisticsFile.java:67-83`): green normal vs dark_purple special + taken!
    while rx1.try_recv().is_ok() {}
    handle_chat_message(
        1,
        "/achievement give achievement.overkill Pass31Alice",
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    let mut saw_normal_green = false;
    let mut saw_special_purple = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if pkt.id == 0x02 {
            let s = String::from_utf8_lossy(&pkt.payload);
            if s.contains("chat.type.achievement") && s.contains("achievement.openInventory") && s.contains("\"green\"") {
                saw_normal_green = true;
            }
            if s.contains("chat.type.achievement") && s.contains("achievement.overkill") && s.contains("\"dark_purple\"") {
                saw_special_purple = true;
            }
        }
    }
    assert!(saw_normal_green, "Normal achievement must broadcast chat.type.achievement in green");
    assert!(saw_special_purple, "Special achievement (overkill) must broadcast in dark_purple");

    // 5. Mob kill -> stat.deaths + stat.damageTaken + stat.entityKilledBy.Zombie + reset stat.timeSinceDeath!
    let z_eid = spawn_server_mob(54, 1.5, 4.0, 1.5, &mut world, &players, &mut next_eid).unwrap();
    world.player_last_hurt_by_mob.insert(1, (VanillaAiTarget::Mob(z_eid), 100));
    damage_player(
        1,
        25.0,
        DamageSourceKind::Melee,
        "was slain by Zombie",
        true,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(players[&1].stats_general.get("stat.deaths"), Some(&1));
    assert_eq!(players[&1].stats_general.get("stat.timeSinceDeath"), None, "timeSinceDeath must reset on death");
    assert_eq!(players[&1].stats_general.get("stat.damageTaken"), Some(&250));
    assert_eq!(players[&1].stats_killed_by.get("Zombie"), Some(&1));

    // 6. Respawn solid-block Y-lift (`ServerConfigurationManager.java:393-395`) + S09 HeldItemChange (`:687`)!
    let sp = world.spawn_pos;
    world.set_block(sp, 1 << 4);
    world.set_block(BlockPos::new(sp.x, sp.y + 1, sp.z), 1 << 4);
    world.set_block(BlockPos::new(sp.x, sp.y + 2, sp.z), 1 << 4);
    let previous = players.get_mut(&1).unwrap();
    previous.held_slot = 4;
    previous.is_sprinting = true;
    previous.is_sneaking = true;
    previous.item_use_start_tick = Some(world.world_age);
    let motion = world.player_extra.entry(1).or_default();
    (motion.vx, motion.vy, motion.vz) = (0.25, 0.3, -0.5);
    motion.pending_attack_equipment = Some(Some(ItemStack::new(276, 1, 0)));
    while rx1.try_recv().is_ok() {}
    handle_client_status(1, 0, &mut world, &mut players);
    let motion = &world.player_extra[&1];
    assert_eq!((motion.vx, motion.vy, motion.vz), (0., 0., 0.));
    assert!(motion.pending_attack_equipment.is_none());
    assert!(!players[&1].is_sprinting && !players[&1].is_sneaking);
    assert!(players[&1].item_use_start_tick.is_none());
    assert!(
        players[&1].y >= f64::from(sp.y + 3),
        "Respawn must lift Y above solid blocks at world spawn (got y={})",
        players[&1].y
    );
    let mut saw_respawn_s09 = false;
    let mut saw_respawn_speed = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityProperties { properties, .. }) = ServerPacket::decode(pkt.id, &pkt.payload) {
            for attr in properties.iter().filter(|v| v.key == "generic.movementSpeed") {
                assert!(attr.modifiers.is_empty(), "old sprint bonus survived respawn");
                saw_respawn_speed = true;
            }
        }
        if pkt.id == 0x09 && pkt.payload == [4] {
            saw_respawn_s09 = true;
        }
    }
    assert!(saw_respawn_speed);
    assert!(saw_respawn_s09, "Respawn must send S09 HeldItemChange (`ServerConfigurationManager.java:687`)");

    // 7. Disconnect records `stat.leaveGame` BEFORE saving `stats/<uuid>.json`, AND reload parses vanilla string keys!
    disconnect_player_cleanup(1, &mut world, &mut players, Some(&shared));
    let stats_path = dir.join("stats").join(format!("{uuid1_str}.json"));
    let raw_stats = std::fs::read_to_string(&stats_path).expect("stats json written on disconnect");
    assert!(raw_stats.contains("\"stat.leaveGame\":1"), "disconnect must persist stat.leaveGame=1: {raw_stats}");
    assert!(raw_stats.contains("\"stat.deaths\":1"), "disconnect must persist stat.deaths=1");
    assert!(raw_stats.contains("\"stat.breakItem.270\":1"), "disconnect must persist stat.breakItem.270=1");
    assert!(raw_stats.contains("\"stat.entityKilledBy.Zombie\":1"), "disconnect must persist stat.entityKilledBy.Zombie=1");

    // Write a vanilla-named key (`stat.mineBlock.minecraft.stone`) and verify loader resolves it!
    let vanilla_json = r#"{"stat.mineBlock.minecraft.stone":7,"stat.leaveGame":2,"achievement.openInventory":1}"#;
    std::fs::write(&stats_path, vanilla_json).unwrap();
    let (tx2, rx2) = mpsc::channel();
    handle_server_event(
        ServerEvent::PlayerJoined {
            conn_id: 2,
            username: "Pass31Alice".to_string(),
            uuid_str: uuid1_str.clone(),
            uuid_bytes: uuid1,
            tx: tx2,
        },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    assert_eq!(players[&2].stats_mine_block.get(&1), Some(&7), "Vanilla string stat key minecraft.stone must parse to block ID 1");
    assert_eq!(players[&2].stats_general.get("stat.leaveGame"), Some(&2));
    let mut saw_persisted_ach_s37 = false;
    while let Ok(WriterCmd::Send(pkt)) = rx2.try_recv() {
        if pkt.id == 0x37 && String::from_utf8_lossy(&pkt.payload).contains("achievement.openInventory") {
            saw_persisted_ach_s37 = true;
        }
    }
    assert!(saw_persisted_ach_s37, "Rejoin must send persisted achievements in initial S37");

    // 8. IntegratedServer save-on-pause edge (`IntegratedServer.java:135-139`)
    let pause_dir = dir.join("pause_save_world");
    let srv = IntegratedServer::start_with_save_dir(
        IntegratedServerConfig {
            superflat: true,
            world_name: "Pass31Pause".to_string(),
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        pause_dir.clone(),
    )
    .expect("start server for pause-save test");
    assert!(!pause_dir.join("level.dat").exists(), "level.dat should not exist yet before pause/save");
    srv.set_paused(true);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !pause_dir.join("level.dat").exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        pause_dir.join("level.dat").exists(),
        "Transitioning to paused (Esc) must immediately persist level.dat (`IntegratedServer.java:135-139`)"
    );
    srv.shutdown();

    let _ = std::fs::remove_dir_all(&dir);
}
