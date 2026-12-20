use super::*;

#[test]
fn wave3_p0_weather_s2b_reasons_and_summon_vehicles_lightning() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 301,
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
    let (p1, rx1) = make_wave8_player(1, 100, "WeatherTester", 0, 10.5, 4.0, 10.5);
    players.insert(1, p1);
    let mut next_eid = 500i32;

    // 1. Verify S2B reasons 1 (Begin raining) and 2 (End raining) match `NetHandlerPlayClient.java:1041-1046`!
    let collect_s2b = |rx: &mpsc::Receiver<WriterCmd>| -> Vec<(u8, f32)> {
        let mut out = Vec::new();
        while let Ok(WriterCmd::Send(wp)) = rx.try_recv() {
            if wp.id == 0x2B
                && let Ok(ServerPacket::ChangeGameState { reason, value }) =
                    ServerPacket::decode(wp.id, &wp.payload)
            {
                out.push((reason, value));
            }
        }
        out
    };

    send_weather_to_player(&players[&1], WeatherKind::Clear);
    assert_eq!(
        collect_s2b(&rx1),
        vec![(2, 0.0), (7, 0.0), (8, 0.0)],
        "WeatherKind::Clear must emit S2B reason 2 (End raining), 7=0.0, 8=0.0"
    );
    send_weather_to_player(&players[&1], WeatherKind::Rain);
    assert_eq!(
        collect_s2b(&rx1),
        vec![(1, 0.0), (7, 1.0), (8, 0.0)],
        "WeatherKind::Rain must emit S2B reason 1 (Begin raining), 7=1.0, 8=0.0"
    );
    send_weather_to_player(&players[&1], WeatherKind::Thunder);
    assert_eq!(
        collect_s2b(&rx1),
        vec![(1, 0.0), (7, 1.0), (8, 1.0)],
        "WeatherKind::Thunder must emit S2B reason 1 (Begin raining), 7=1.0, 8=1.0"
    );

    // 2. Verify `/summon` for all vanilla vehicle names + alias `Minecart`
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(0),
        online_players: AtomicUsize::new(1),
        max_players: AtomicUsize::new(usize::from(DEFAULT_MAX_PLAYERS)),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Test".to_string()),
        player_names_snapshot: Mutex::new(Vec::new()),
        compression_threshold: -1,
        access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
    });
    let (ev_tx, _ev_rx) = mpsc::channel::<ServerEvent>();
    let lan_ctx = LanPublishCtx {
        shared: Arc::clone(&shared),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };
    let vehicle_cases = [
        ("MinecartRideable", VehicleKind::Minecart),
        ("Minecart", VehicleKind::Minecart),
        ("MinecartChest", VehicleKind::ChestMinecart),
        ("MinecartFurnace", VehicleKind::FurnaceMinecart),
        ("MinecartTNT", VehicleKind::TntMinecart),
        ("MinecartHopper", VehicleKind::HopperMinecart),
        ("Boat", VehicleKind::Boat),
    ];
    for (idx, &(name, expected_kind)) in vehicle_cases.iter().enumerate() {
        let before = world.vehicles.len();
        let cmd = format!("/summon {name} {} 4 12", 12 + idx);
        handle_chat_message(1, &cmd, &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
        assert_eq!(
            world.vehicles.len(),
            before + 1,
            "/summon {name} must spawn a vehicle"
        );
        assert_eq!(
            world.vehicles.last().unwrap().kind,
            expected_kind,
            "/summon {name} must spawn {:?}",
            expected_kind
        );
    }

    // 3. Verify `/summon LightningBolt` spawns S2C global entity & converts Pig, Creeper, and Villager!
    let pig_eid = spawn_server_mob_in_dim(90, 0, 20.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
    let creeper_eid = spawn_server_mob_in_dim(50, 0, 21.0, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
    let villager_eid = spawn_server_mob_in_dim(120, 0, 19.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
    while rx1.try_recv().is_ok() {}

    handle_chat_message(
        1,
        "/summon LightningBolt 20.5 4 20.5",
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );

    let mut saw_s2c_lightning = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if wp.id == 0x2C {
            saw_s2c_lightning = true;
        }
    }
    assert!(saw_s2c_lightning, "/summon LightningBolt must broadcast S2C global entity");
    assert!(
        world.mob_extra.get(&creeper_eid).is_some_and(|e| e.creeper_charged),
        "LightningBolt must charge nearby Creeper"
    );
    assert!(
        !world.mobs.iter().any(|m| m.entity_id == pig_eid)
            && world.mobs.iter().any(|m| m.mob_type == 57),
        "LightningBolt must convert Pig -> PigZombie (57)"
    );
    assert!(
        !world.mobs.iter().any(|m| m.entity_id == villager_eid)
            && world.mobs.iter().any(|m| m.mob_type == 66 && m.persistent),
        "LightningBolt must convert Villager -> persistent Witch (66)"
    );
}

#[test]
fn wave6_s2_worldborder_weather_brewing_te_nbt_inhabited_scoreboards_and_nether_sky() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp_dir = std::env::temp_dir().join(format!("valkyria_w6s2_world_{nanos}"));
    let _ = std::fs::remove_dir_all(&tmp_dir);

    let brew_pos = BlockPos::new(2, 4, 2);
    let chest_pos = BlockPos::new(4, 4, 2);
    let cmd_pos = BlockPos::new(6, 4, 2);
    let juke_pos = BlockPos::new(8, 4, 2);

    {
        let mut world = ServerWorld::new(
            IntegratedServerConfig {
                world_name: "W6S2World".to_string(),
                seed: 6204,
                gamemode: 1,
                difficulty: 3,
                allow_cheats: true,
                view_distance: 2,
                superflat: true,
                paused: false,
            },
            Arc::new(SuperflatChunkProvider),
            Some(tmp_dir.clone()),
        );

        // WorldBorder, Weather timers, DifficultyLocked, MapFeatures
        world.world_border.center_x = 12.5;
        world.world_border.center_z = -24.5;
        world.world_border.set_transition(250.0, 100.0, 5000);
        world.world_border.damage_buffer = 8.0;
        world.world_border.damage_per_block = 0.5;
        world.world_border.warning_blocks = 12;
        world.world_border.warning_time = 25;
        world.weather = WeatherKind::Thunder;
        world.clear_weather_time = 0;
        world.rain_time = 2400;
        world.thunder_time = 1200;
        world.map_features = false;
        world.difficulty_locked = true;

        // Chunk InhabitedTime
        world.chunk_inhabited_time.insert((0, 0, 0), 9876);
        world.dirty_inhabited_chunks.insert((0, 0, 0));

        // Mid-brew Brewing Stand
        world.set_block(brew_pos, (117 << 4) | 1);
        {
            let inv = world.get_or_init_tile_inventory(brew_pos, 4);
            inv[0] = Some(ItemStack::new(373, 1, 0)); // Water bottle
            inv[3] = Some(ItemStack::new(372, 1, 0)); // Nether Wart
        }
        world.brewing_stands.insert(
            (0, brew_pos),
            BrewingStandState {
                brew_time: 250,
                ingredient_id: 372 << 4,
            },
        );

        // Locked + CustomNamed Chest
        world.set_block(chest_pos, 54 << 4);
        world.tile_custom_names.insert((0, chest_pos), "SecretVault".to_string());
        world.tile_locks.insert((0, chest_pos), "GoldKey".to_string());

        // CommandBlock with SuccessCount + LastOutput + CustomName
        world.set_block(cmd_pos, 137 << 4);
        world.command_blocks.insert((0, cmd_pos), ("say hi".to_string(), true));
        world
            .command_block_meta
            .insert((0, cmd_pos), (5, r#"{"text":"ok"}"#.to_string()));
        world.tile_custom_names.insert((0, cmd_pos), "Bot".to_string());

        // Jukebox with custom-named RecordItem NBT
        world.set_block(juke_pos, (84 << 4) | 1);
        world.jukeboxes.insert((0, juke_pos), 2257);
        let mut disc = ItemStack::new(2257, 1, 0);
        let mut disp = NbtCompound::new();
        disp.set_string("Name", "RareCat");
        let mut dtag = NbtCompound::new();
        dtag.set_compound("display", disp);
        disc.nbt = Some(dtag);
        world.jukebox_record_items.insert((0, juke_pos), disc);

        // Scoreboards & Teams
        world.objectives.insert(
            "kills".to_string(),
            ScoreboardObjective {
                name: "kills".to_string(),
                criteria: "totalKillCount".to_string(),
                display_name: "Kills".to_string(),
            },
        );
        world.scores.insert(("Hero".to_string(), "kills".to_string()), 14);
        world.display_slots[1] = Some("kills".to_string());
        let mut members = HashSet::new();
        members.insert("Hero".to_string());
        world.teams.insert(
            "red".to_string(),
            ScoreboardTeam {
                display_name: "Red Team".to_string(),
                prefix: "[R] ".to_string(),
                suffix: "!".to_string(),
                friendly_fire: false,
                see_friendly_invisibles: true,
                name_tag_visibility: "hideForOtherTeams".to_string(),
                death_message_visibility: "always".to_string(),
                color: 12,
                members,
            },
        );
        world.enabled_triggers.insert(("Hero".to_string(), "kills".to_string()));

        // Also modify 1 Nether chunk (-1) and 1 End chunk (1) so they save to `.mca` with `has_sky = false`!
        world.set_block_in_dim(-1, BlockPos::new(2, 64, 2), 87 << 4);
        world.set_block_in_dim(1, BlockPos::new(2, 64, 2), 121 << 4);

        let players: HashMap<u64, ConnectedPlayer> = HashMap::new();
        save_world_state(&mut world, &players, None);
    }

    // Verify Nether (-1) and End (1) `.mca` chunks have 0x00 SkyLight (NOT 0xFF!)
    for dim in [-1i8, 1i8] {
        let (col, _, _, _) =
            load_chunk_from_save_dir_in_dim(&tmp_dir, dim, 0, 0).expect("saved dim chunk");
        for sec in col.sections.iter().flatten() {
            assert!(
                sec.sky_light.iter().all(|&b| b == 0),
                "Dimension {dim} saved .mca chunk must have all-zero SkyLight (has_sky=false)"
            );
        }
    }

    // Reload full world (with world_state.dat): verify level.dat extras, InhabitedTime, Scoreboards, Locks/Names
    {
        let mut reloaded = ServerWorld::new(
            IntegratedServerConfig {
                world_name: "W6S2World".to_string(),
                seed: 6204,
                gamemode: 0,
                difficulty: 2,
                allow_cheats: true,
                view_distance: 2,
                superflat: true,
                paused: false,
            },
            Arc::new(SuperflatChunkProvider),
            Some(tmp_dir.clone()),
        );
        let _ = reloaded.get_or_generate_chunk(0, 0);

        assert!((reloaded.world_border.center_x - 12.5).abs() < 1e-6);
        assert!((reloaded.world_border.center_z - (-24.5)).abs() < 1e-6);
        assert!((reloaded.world_border.diameter - 250.0).abs() < 1e-6);
        assert_eq!(reloaded.world_border.lerp_remaining_ms, 5000);
        assert!((reloaded.world_border.lerp_target_size - 100.0).abs() < 1e-6);
        assert!((reloaded.world_border.damage_buffer - 8.0).abs() < 1e-6);
        assert!((reloaded.world_border.damage_per_block - 0.5).abs() < 1e-6);
        assert_eq!(reloaded.world_border.warning_blocks, 12);
        assert_eq!(reloaded.world_border.warning_time, 25);
        assert_eq!(reloaded.weather, WeatherKind::Thunder);
        assert_eq!(reloaded.rain_time, 2400);
        assert_eq!(reloaded.thunder_time, 1200);
        assert!(!reloaded.map_features);
        assert_eq!(reloaded.config.difficulty, 3);
        assert!(reloaded.difficulty_locked);
        assert_eq!(reloaded.chunk_inhabited_time.get(&(0, 0, 0)), Some(&9876));

        // Scoreboards & Teams survived
        assert_eq!(reloaded.objectives.get("kills").map(|o| o.display_name.as_str()), Some("Kills"));
        assert_eq!(reloaded.scores.get(&("Hero".to_string(), "kills".to_string())), Some(&14));
        assert_eq!(reloaded.display_slots[1].as_deref(), Some("kills"));
        let team = reloaded.teams.get("red").expect("red team");
        assert_eq!(team.prefix, "[R] ");
        assert!(!team.friendly_fire);
        assert!(team.members.contains("Hero"));
        assert!(reloaded.enabled_triggers.contains(&("Hero".to_string(), "kills".to_string())));

        // Lockable Chest enforcement + CustomName title
        let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
        let (p1, rx1) = make_wave8_player(1, 10, "Visitor", 0, 4.5, 4.0, 3.5);
        players.insert(1, p1);
        open_container_for_player(1, chest_pos, 54, &mut reloaded, &mut players);
        assert!(players[&1].open_window.is_none(), "Locked chest must reject player without GoldKey");
        let mut key_item = ItemStack::new(280, 1, 0);
        let mut kdisp = NbtCompound::new();
        kdisp.set_string("Name", "GoldKey");
        let mut ktag = NbtCompound::new();
        ktag.set_compound("display", kdisp);
        key_item.nbt = Some(ktag);
        players.get_mut(&1).unwrap().inventory[36] = Some(key_item);
        while rx1.try_recv().is_ok() {}
        open_container_for_player(1, chest_pos, 54, &mut reloaded, &mut players);
        assert!(players[&1].open_window.is_some(), "GoldKey must unlock chest");
        let mut saw_vault_title = false;
        while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
            if let Ok(ServerPacket::OpenWindow { title_json, .. }) = ServerPacket::decode(wp.id, &wp.payload)
                && title_json.contains("SecretVault")
            {
                saw_vault_title = true;
            }
        }
        assert!(saw_vault_title, "OpenWindow must use persisted TE CustomName");

        // Natural weather timer tick: force clear + rain_time=1 -> 1 tick transitions to Rain!
        reloaded.weather = WeatherKind::Clear;
        reloaded.clear_weather_time = 0;
        reloaded.rain_time = 1;
        reloaded.thunder_time = 1000;
        let mut next_eid = 100i32;
        tick_weather(&mut reloaded, &mut players, &mut next_eid);
        assert_eq!(reloaded.weather, WeatherKind::Rain, "tick_weather must transition Clear -> Rain when rain_time hits 0");
    }

    // Reload purely from `.mca` (delete `world_state.dat`): verify BrewingStand mid-brew does NOT reset,
    // CommandBlock SuccessCount/LastOutput, and Jukebox RecordItem custom NBT survive `.mca`!
    let _ = std::fs::remove_file(tmp_dir.join("world_state.dat"));
    {
        let mut mca_world = ServerWorld::new(
            IntegratedServerConfig {
                world_name: "W6S2World".to_string(),
                seed: 6204,
                gamemode: 1,
                difficulty: 2,
                allow_cheats: true,
                view_distance: 2,
                superflat: true,
                paused: false,
            },
            Arc::new(SuperflatChunkProvider),
            Some(tmp_dir.clone()),
        );
        let _ = mca_world.get_or_generate_chunk(0, 0);

        let bst = mca_world.brewing_stands.get(&(0, brew_pos)).expect("BrewingStand from .mca");
        assert_eq!(bst.brew_time, 250);
        assert_eq!(bst.ingredient_id, 372 << 4, "BrewingStand .mca reload must restore ingredient_id from slot 3");
        let players: HashMap<u64, ConnectedPlayer> = HashMap::new();
        tick_brewing(&mut mca_world, &players);
        assert_eq!(
            mca_world.brewing_stands[&(0, brew_pos)].brew_time, 249,
            "Mid-brew stand reloaded from .mca must continue from 250 -> 249, NOT reset to 0!"
        );

        assert_eq!(
            mca_world.command_block_meta.get(&(0, cmd_pos)),
            Some(&(5, r#"{"text":"ok"}"#.to_string()))
        );
        assert_eq!(
            mca_world.tile_custom_names.get(&(0, cmd_pos)).map(String::as_str),
            Some("Bot")
        );
        let jrec = mca_world.jukebox_record_items.get(&(0, juke_pos)).expect("Jukebox RecordItem");
        assert_eq!(jrec.item_id, 2257);
        assert_eq!(
            jrec.nbt
                .as_ref()
                .and_then(|t| t.get_compound("display"))
                .and_then(|d| d.get_string("Name")),
            Some("RareCat")
        );
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn wave6_s2_lockstep_sign_s33_lightning_fire_redstone_wire_and_enchanting_0_bookshelves() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            world_name: "W6S2Lockstep".to_string(),
            seed: 189, // Exact DirectServerHarness lockstep seed!
            gamemode: 1,
            difficulty: 1,
            allow_cheats: true,
            view_distance: 4,
            superflat: true,
            paused: false,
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
        motd: Mutex::new("W6S2Lockstep".to_string()),
        player_names_snapshot: Mutex::new(Vec::new()),
        compression_threshold: -1,
        access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
    });
    let (ev_tx, _ev_rx) = mpsc::channel::<ServerEvent>();
    let lan_ctx = LanPublishCtx {
        shared: Arc::clone(&shared),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 10, "Lockstep", 0, 2.5, 4.0, 2.5);
    p1.gamemode = 1;
    p1.loaded_chunks.insert((0, 0));
    p1.inventory[36] = Some(ItemStack::new(323, 1, 0)); // Sign
    players.insert(1, p1);
    let mut next_eid = 100i32;

    // 1. Sign placement emits initial empty S33 `["\"\"","\"\"","\"\"","\"\""]`,
    //    and C12 UpdateSign emits plain JSON string literals `"\"Valkyria\""` (not `{"text":...}`)!
    handle_block_placement(
        1,
        BlockPos::new(2, 3, 2),
        1,
        Some(ItemStack::new(323, 1, 0)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    let mut init_sign_lines: Option<[String; 4]> = None;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::UpdateSign { lines_json, .. }) = ServerPacket::decode(wp.id, &wp.payload) {
            init_sign_lines = Some(lines_json);
        }
    }
    assert_eq!(
        init_sign_lines,
        Some([
            r#""""#.to_string(),
            r#""""#.to_string(),
            r#""""#.to_string(),
            r#""""#.to_string(),
        ]),
        "Placing a Sign must emit an initial empty vanilla S33"
    );

    handle_client_packet(
        1,
        DecodedClientPacket::UpdateSign {
            pos: BlockPos::new(2, 4, 2),
            lines_json: [
                r#"{"text":"Valkyria"}"#.to_string(),
                r#""§cLine 2""#.to_string(),
                r#"{"text":""}"#.to_string(),
                String::new(),
            ],
        },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    let mut updated_sign_lines: Option<[String; 4]> = None;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::UpdateSign { lines_json, .. }) = ServerPacket::decode(wp.id, &wp.payload) {
            updated_sign_lines = Some(lines_json);
        }
    }
    assert_eq!(
        updated_sign_lines,
        Some([
            r#""Valkyria""#.to_string(),
            r#""Line 2""#.to_string(),
            r#""""#.to_string(),
            r#""""#.to_string(),
        ]),
        "C12 UpdateSign must serialize lines as vanilla JSON string literals"
    );

    // 2. Lightning Fire (51): ignites air above solid block when doFireTick=true even at difficulty=1,
    //    and does NOT ignite when doFireTick=false!
    let bolt_pos = BlockPos::new(8, 4, 8);
    assert_eq!(world.get_block(bolt_pos) >> 4, 0);
    spawn_lightning_bolt_in_dim(0, 8.5, 4.0, 8.5, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(bolt_pos) >> 4,
        51,
        "Lightning strike with doFireTick=true must ignite Fire (51) at strike pos"
    );

    let no_fire_pos = BlockPos::new(12, 4, 8);
    world.gamerules.do_fire_tick = false;
    spawn_lightning_bolt_in_dim(0, 12.5, 4.0, 8.5, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(no_fire_pos) >> 4,
        0,
        "Lightning strike with doFireTick=false must NOT ignite Fire"
    );
    world.gamerules.do_fire_tick = true;

    // 3. Redstone Wire directional side-powering (`BlockRedstoneWire.java:342-399`):
    //    Lever(1,4,0) ON -> Wire(2,4,0) -> Piston(3,4,0) + perpendicular Oak Door(2,4,-1)
    let lever_pos = BlockPos::new(1, 4, 0);
    let wire_pos = BlockPos::new(2, 4, 0);
    let piston_pos = BlockPos::new(3, 4, 0);
    let door_lo = BlockPos::new(2, 4, -1);
    let door_hi = BlockPos::new(2, 5, -1);
    world.set_block(lever_pos, (69 << 4) | 5 | 8); // Ground lever ON
    world.set_block(wire_pos, 55 << 4);
    world.set_block(piston_pos, (33 << 4) | 1); // Piston facing UP
    world.set_block(door_lo, 64 << 4);
    world.set_block(door_hi, (64 << 4) | 8);
    propagate_redstone_in_dim(0, lever_pos, &mut world, &players, &mut next_eid);

    assert!(
        get_redstone_power_in_dim(0, wire_pos, piston_pos, false, &mut world) > 0,
        "East-West wire line must power East Piston"
    );
    assert_eq!(
        get_redstone_power_in_dim(0, wire_pos, door_lo, false, &mut world),
        0,
        "East-West wire line must NOT power perpendicular North Oak Door!"
    );
    assert_eq!(
        world.get_block(door_lo) & 4,
        0,
        "Perpendicular Oak Door next to straight wire line must remain CLOSED"
    );
    assert_ne!(
        world.get_block(piston_pos) & 8,
        0,
        "Inline East Piston at end of East-West wire line must EXTEND"
    );

    // Isolated wire dot (0 connections): powers all 4 horizontal sides AND below, never above!
    let dot_pos = BlockPos::new(10, 4, -6);
    world.set_block(dot_pos, (55 << 4) | 15);
    for (dx, dy, dz, expected) in [
        (1, 0, 0, true),
        (-1, 0, 0, true),
        (0, 0, 1, true),
        (0, 0, -1, true),
        (0, -1, 0, true),
        (0, 1, 0, false),
    ] {
        let dst = BlockPos::new(dot_pos.x + dx, dot_pos.y + dy, dot_pos.z + dz);
        assert_eq!(
            redstone_wire_powers_toward_in_dim(0, dot_pos, dst, &mut world),
            expected,
            "Isolated dot toward ({dx},{dy},{dz})"
        );
    }

    // 4. Each reroll is a single signed nextInt, even when a row is unavailable.
    let mut test_rng = valkyria_nbt::commands_and_loot::JavaRandom::new(189);
    let mut expected = valkyria_core::JavaRandom::new(189);
    for draw in 0..50 {
        assert_eq!(allocate_enchant_xp_seed(&mut test_rng), expected.next_i32(), "draw {draw}");
    }
    // ContainerEnchantment at zero shelves, after a book purchase. Both
    // the three valid rows and the unavailable third row occur in 1.8.9.
    for (input, seed, item, levels, clues) in [
        (1_465_673_253, 2_070_734_279, 278, [2, 3, 6], [288, 288, 290]),
        (1_254_086_078, -328_816_512, 278, [2, 5, 0], [290, 288, -1]),
        (1_913_206_781, -483_841_823, 276, [1, 5, 8], [272, 273, 528]),
        (522_970_976, 1_781_238_441, 276, [2, 4, 0], [290, 274, -1]),
    ] {
        let mut rng = valkyria_nbt::commands_and_loot::JavaRandom::new(input);
        assert_eq!(allocate_enchant_xp_seed(&mut rng), seed);
        let offers = valkyria_inventory::advanced_containers::compute_enchanting_offers(seed, item, 0);
        for (i, off) in offers.iter().enumerate() {
            assert_eq!(off.level_cost, levels[i]);
            assert_eq!(off.clue_enchant_id | (off.clue_level << 8), clues[i]);
        }
    }

    // End-to-end Enchanting Table open + place Diamond Sword at XP level 0 with 0 bookshelves
    let ench_pos = BlockPos::new(0, 4, 6);
    world.set_block(ench_pos, 116 << 4);
    players.get_mut(&1).unwrap().gamemode = 0;
    players.get_mut(&1).unwrap().xp_level = 0;
    players.get_mut(&1).unwrap().enchant_xp_seed = -483_841_823;
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(276, 1, 0));
    open_container_for_player(1, ench_pos, 116, &mut world, &mut players);
    let wid = players[&1].open_window.as_ref().unwrap().window_id;
    while rx1.try_recv().is_ok() {}
    // Shift-click Diamond Sword from hotbar slot (2 + 27 = 29) into enchanting slot 0
    handle_click_window(1, wid, 29, 0, 1, 1, &mut world, &mut players, &mut next_eid);
    let mut props: HashMap<i16, i16> = HashMap::new();
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::WindowProperty { property, value, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
        {
            props.insert(property, value);
        }
    }
    for (key, value) in [(0, 1), (1, 5), (2, 8), (3, 10464), (4, 272), (5, 273), (6, 528)] {
        assert_eq!(props.get(&key), Some(&value), "enchanting property {key}");
    }
}

#[test]
fn wave9_s1_fluids_sponge_weather_spread_and_falling_blocks() {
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
    let mut next_eid = 400;

    // P0-1: Pressure plates block water; Cocoa (127), Skull (144), Flower Pot (140) wash away cleanly; redstone propagates!
    let w_src = BlockPos::new(10, 4, 10);
    let pp_pos = BlockPos::new(11, 4, 10);
    let cocoa_pos = BlockPos::new(9, 4, 10);
    let pot_pos = BlockPos::new(10, 4, 11);
    let wire_pos = BlockPos::new(10, 4, 9);
    let lamp_pos = BlockPos::new(10, 4, 8);
    world.set_block(w_src, 9 << 4);
    world.set_block(pp_pos, 72 << 4); // Wooden Pressure Plate (must block water!)
    world.set_block(cocoa_pos, (127 << 4) | 8); // Mature Cocoa (must wash & drop)
    world.set_block(pot_pos, 140 << 4); // Flower Pot with Poppy
    world.flower_pots.insert((0, pot_pos), (38, 0));
    world.set_block(wire_pos, (55 << 4) | 15);
    world.set_block(lamp_pos, 124 << 4); // Lit Redstone Lamp powered by wire
    world.dropped_items.clear();
    enqueue_fluid_pos_in_dim(0, w_src, 0, &mut world);
    tick_fluid_queue(&mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(pp_pos) >> 4, 72, "Pressure Plate (72) must block water flow (P0-1)");
    assert_eq!(world.get_block(cocoa_pos) >> 4, 8, "Water must wash away Cocoa (127) (P0-1)");
    assert_eq!(world.get_block(pot_pos) >> 4, 8, "Water must wash away Flower Pot (140) (P0-1)");
    assert!(!world.flower_pots.contains_key(&(0, pot_pos)), "Washed Flower Pot must clear world.flower_pots");
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 38),
        "Washed Flower Pot must drop potted Poppy item (38)"
    );
    assert!(
        world.scheduled_updates.iter().any(|u| u.pos == lamp_pos && u.expected_block_id == 124),
        "Washing Redstone Wire must propagate redstone so adjacent Lamp schedules turn-off (P0-1)"
    );

    // P0-2: Fluid strengthening (`expected < level`), falling meta `level + 8`, immediate Water-next-to-Lava mix!
    let f_src = BlockPos::new(20, 4, 10);
    let f_weak = BlockPos::new(21, 4, 10);
    world.set_block(f_src, 9 << 4);
    world.set_block(f_weak, (8 << 4) | 5); // Weak flowing water
    enqueue_fluid_pos_in_dim(0, f_weak, 0, &mut world);
    tick_fluid_queue(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(f_weak),
        (8 << 4) | 1,
        "Flowing water must strengthen from level 5 -> 1 when adjacent source exists (P0-2)"
    );

    // Falling meta below level-2 water must be 2 + 8 = 10
    let fall_top = BlockPos::new(24, 6, 10);
    let fall_bot = BlockPos::new(24, 5, 10);
    world.set_block(BlockPos::new(23, 6, 10), (8 << 4) | 1);
    world.set_block(fall_top, (8 << 4) | 2);
    world.set_block(fall_bot, block_states::AIR);
    enqueue_fluid_pos_in_dim(0, fall_top, 0, &mut world);
    tick_fluid_queue(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(fall_bot),
        (8 << 4) | 10,
        "Falling water below level 2 must have meta 2+8=10 (P0-2)"
    );

    // Immediate tick-0 Water-next-to-Lava mix via `on_block_changed_in_dim`!
    let mix_w = BlockPos::new(28, 4, 10);
    let mix_l = BlockPos::new(29, 4, 10);
    world.set_block(mix_l, 11 << 4); // Static Lava source
    world.set_block(mix_w, 9 << 4); // Water placed next to Lava
    on_block_changed_in_dim(0, mix_w, &mut world, &players, &mut next_eid);
    assert_eq!(
        world.get_block(mix_l) >> 4,
        49,
        "Placing Water next to Lava must mix into Obsidian immediately on tick 0 (P0-2)"
    );

    // P0-3: Dry Sponge (19:0) absorbs water on neighbor update (`on_block_changed_in_dim`)!
    let sp_pos = BlockPos::new(35, 4, 10);
    let sp_w = BlockPos::new(36, 4, 10);
    world.set_block(sp_pos, 19 << 4); // Dry Sponge placed earlier
    world.set_block(sp_w, 9 << 4); // Water arrives beside it
    on_block_changed_in_dim(0, sp_w, &mut world, &players, &mut next_eid);
    assert_eq!(world.get_block(sp_pos), (19 << 4) | 1, "Dry Sponge must turn Wet (19:1) on neighbor water update (P0-3)");
    assert_eq!(world.get_block(sp_w), block_states::AIR, "Dry Sponge must absorb adjacent water (P0-3)");

    // P0-4: Ice Freezing, Snow Accumulation & Rain Filling Cauldrons!
    // Set chunk (3, 0) biomes: Ice Plains (12) for ice/snow, Plains (1) for rainy cauldron, Desert (2) for dry cauldron
    let ice_w = BlockPos::new(48, 4, 2); // chunk (3, 0), local (0, 2)
    let snow_base = BlockPos::new(49, 4, 2); // local (1, 2)
    let cauld_wet = BlockPos::new(50, 4, 2); // local (2, 2)
    let cauld_dry = BlockPos::new(51, 4, 2); // local (3, 2)
    world.set_block(ice_w, 9 << 4);
    world.set_block(snow_base, 1 << 4);
    world.set_block(cauld_wet, 118 << 4);
    world.set_block(cauld_dry, 118 << 4);
    if let Some(col) = world.chunks.get_mut(&(3, 0)) {
        col.biomes[(2 << 4) | 0] = 12; // Ice Plains
        col.biomes[(2 << 4) | 1] = 12; // Ice Plains
        col.biomes[(2 << 4) | 2] = 1;  // Plains (can_rain = true)
        col.biomes[(2 << 4) | 3] = 2;  // Desert (can_rain = false)
    }
    world.weather = WeatherKind::Rain;
    tick_chunk_weather_column_in_dim(0, 48, 2, &mut world, &players, &mut next_eid);
    assert_eq!(world.get_block(ice_w) >> 4, 79, "Exposed water in Ice Plains must freeze to Ice (79) (P0-4)");
    tick_chunk_weather_column_in_dim(0, 49, 2, &mut world, &players, &mut next_eid);
    assert_eq!(
        world.get_block(BlockPos::new(49, 5, 2)),
        78 << 4,
        "Cold rain in Ice Plains must accumulate Snow Layer (78:0) (P0-4)"
    );
    for _ in 0..120 {
        tick_chunk_weather_column_in_dim(0, 50, 2, &mut world, &players, &mut next_eid);
        tick_chunk_weather_column_in_dim(0, 51, 2, &mut world, &players, &mut next_eid);
    }
    assert!(
        (world.get_block(cauld_wet) & 0x0F) > 0,
        "Exposed Cauldron in Plains rain must fill (P0-4)"
    );
    assert_eq!(
        world.get_block(cauld_dry) & 0x0F,
        0,
        "Cauldron in Desert must NEVER fill in rain (P0-4)"
    );

    // P0-5: Vine (106) & Mushroom (39/40) random-tick spread!
    // Vine on South side of stone at (60, 6, 10) -> Vine at (60, 6, 11) with meta 4 (North bit -> attached to North block)
    world.set_block(BlockPos::new(60, 6, 10), 1 << 4);
    world.set_block(BlockPos::new(60, 5, 10), 1 << 4);
    let vine_p = BlockPos::new(60, 6, 11);
    world.set_block(vine_p, (106 << 4) | 4);
    for _ in 0..80 {
        apply_random_block_tick_with_drops(0, vine_p, &mut world, &players, Some(&mut next_eid));
    }
    let vine_spread = [
        BlockPos::new(60, 5, 11),
        BlockPos::new(60, 7, 11),
        BlockPos::new(59, 6, 11),
        BlockPos::new(61, 6, 11),
        BlockPos::new(60, 6, 12),
    ]
    .iter()
    .any(|&p| (world.get_block(p) >> 4) == 106);
    assert!(vine_spread, "Vine (106) must spread on random ticks (P0-5)");

    // Brown Mushroom (39) in enclosed dark room spreads onto nearby stone
    for dx in -2..=2 {
        for dz in -2..=2 {
            world.set_block(BlockPos::new(70 + dx, 4, 10 + dz), 1 << 4);
            world.set_block(BlockPos::new(70 + dx, 6, 10 + dz), 1 << 4); // Roof
        }
    }
    for dx in -2..=2 {
        world.set_block(BlockPos::new(70 + dx, 5, 8), 1 << 4);
        world.set_block(BlockPos::new(70 + dx, 5, 12), 1 << 4);
    }
    for dz in -2..=2 {
        world.set_block(BlockPos::new(68, 5, 10 + dz), 1 << 4);
        world.set_block(BlockPos::new(72, 5, 10 + dz), 1 << 4);
    }
    let mush_p = BlockPos::new(70, 5, 10);
    world.set_block(mush_p, 39 << 4);
    world.flush_dirty_light_chunks();
    for _ in 0..200 {
        apply_random_block_tick_with_drops(0, mush_p, &mut world, &players, Some(&mut next_eid));
    }
    let mut mush_count = 0;
    for dx in -1..=1 {
        for dz in -1..=1 {
            if (world.get_block(BlockPos::new(70 + dx, 5, 10 + dz)) >> 4) == 39 {
                mush_count += 1;
            }
        }
    }
    assert!(mush_count >= 2, "Brown Mushroom (39) in dark enclosure must spread on random ticks (P0-5)");

    // P0-6: Falling Blocks 2-tick delay, Cobweb slowdown, doEntityDrops, 0.98^3 Anvil AABB + Helmet 25% reduction!
    let sand_p = BlockPos::new(80, 6, 10);
    world.set_block(sand_p, 12 << 4);
    settle_falling_column(sand_p, &mut world, &players, &mut next_eid);
    assert_eq!(world.get_block(sand_p) >> 4, 12, "Sand must wait vanilla 2-tick delay before detaching (P0-6)");
    world.world_age += 2;
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(sand_p), block_states::AIR, "Sand must detach after 2 ticks");

    // Cobweb slowdown + horizontal vx movement
    world.falling_blocks.clear();
    world.set_block(BlockPos::new(84, 7, 10), 30 << 4); // Cobweb
    world.falling_blocks.push(ActiveFallingBlock {
        entity_id: next_eid,
        dimension: 0,
        block_id: 12,
        meta: 0,
        x: 84.5,
        y: 7.8,
        z: 10.5,
        vx: 0.4,
        vy: -0.5,
        vz: 0.0,
        fall_distance: 0.2,
        fall_time: 1,
    });
    next_eid += 1;
    tick_falling_blocks(&mut world, &mut players, &mut next_eid);
    let fb_web = &world.falling_blocks[0];
    assert!(fb_web.x > 84.5, "Falling block must advance horizontally by vx (P0-6)");
    assert!(
        fb_web.vy.abs() < 0.06,
        "Cobweb (30) must drastically slow FallingBlock vertical velocity (got {}) (P0-6)",
        fb_web.vy
    );

    // doEntityDrops=false suppresses falling block item drop on Torch!
    world.falling_blocks.clear();
    world.dropped_items.clear();
    world.gamerules.do_entity_drops = false;
    world.set_block(BlockPos::new(88, 4, 10), (50 << 4) | 5);
    world.set_block(BlockPos::new(88, 6, 10), 12 << 4);
    settle_falling_column(BlockPos::new(88, 6, 10), &mut world, &players, &mut next_eid);
    world.world_age += 2;
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    for _ in 0..30 {
        if world.falling_blocks.is_empty() {
            break;
        }
        tick_falling_blocks(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        world.dropped_items.is_empty(),
        "doEntityDrops=false must suppress falling sand drop on Torch (P0-6)"
    );
    world.gamerules.do_entity_drops = true;

    // Vanilla 0.98^3 Anvil AABB: adjacent cow untouched; helmeted zombie gets 25% reduction & helmet durability loss!
    let adj_cow = spawn_server_mob(92, 93.6, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let adj_cow_hp0 = world.mobs.iter().find(|m| m.entity_id == adj_cow).unwrap().hp;
    let helm_z = spawn_server_mob(54, 92.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let helm_z_hp0 = world.mobs.iter().find(|m| m.entity_id == helm_z).unwrap().hp;
    world.mob_extra.entry(helm_z).or_default().equipment[4] = Some(ItemStack::new(306, 1, 0)); // Iron Helmet
    let anv_pos = BlockPos::new(92, 10, 10); // 6-block fall -> raw (6-1)*2 = 10 -> helmet 25% off -> 7.5 before armor
    world.set_block(anv_pos, 145 << 4);
    settle_falling_column(anv_pos, &mut world, &players, &mut next_eid);
    world.world_age += 2;
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    for _ in 0..40 {
        if world.falling_blocks.is_empty() {
            break;
        }
        tick_falling_blocks(&mut world, &mut players, &mut next_eid);
    }
    let adj_cow_hp1 = world.mobs.iter().find(|m| m.entity_id == adj_cow).unwrap().hp;
    assert!(
        (adj_cow_hp1 - adj_cow_hp0).abs() < 1e-4,
        "Vanilla 0.98^3 Anvil AABB must NOT damage adjacent-block mob (before={adj_cow_hp0}, after={adj_cow_hp1}) (P0-6)"
    );
    let helm_z_hp1 = world.mobs.iter().find(|m| m.entity_id == helm_z).unwrap().hp;
    assert!(helm_z_hp1 < helm_z_hp0, "Anvil must damage mob directly below");
    let helm_dmg = world.mob_extra.get(&helm_z).unwrap().equipment[4].as_ref().unwrap().damage;
    assert!(
        helm_dmg > 0,
        "Falling Anvil must reduce worn helmet durability on armored mob (P0-6)"
    );
}
