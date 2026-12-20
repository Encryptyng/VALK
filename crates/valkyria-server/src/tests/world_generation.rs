use super::*;

mod structure_loot;
mod stronghold_eye;

#[test]
fn structure_queries_use_the_same_generator_as_chunk_delivery() {
    use valkyria_world::worldgen::{OverworldGenerator, OverworldWorldType};
    let seed = 0;
    // The village at (-53,-16) would otherwise appear in a world whose
    // provider explicitly disabled map features.
    assert!(OverworldGenerator::new(seed).village_origin(-53,-16).is_some());
    let provider = Arc::new(DefaultOverworldChunkProvider {
        seed,
        generator: OverworldGenerator::new_with_options(
            seed, OverworldWorldType::LargeBiomes, "", false,
        ),
    });
    let config = IntegratedServerConfig { seed, superflat:false, ..Default::default() };
    let mut world = ServerWorld::new(config, provider.clone(), None);
    assert!(std::ptr::eq(world.overworld_gen(), &provider.generator));
    assert!(world.overworld_gen().village_origin(-53,-16).is_none());
    assert!(world.overworld_gen().village_initial_villagers(-53,-16).is_empty());
    assert!(world.overworld_gen().mineshaft_chest_minecarts(10,32).is_empty());
}

#[test]
fn overworld_terrain_is_deterministic_and_contains_expected_features() {
    let provider = DefaultOverworldChunkProvider::new(42);
    let c_a = provider.generate_chunk(0, 0);
    let c_b = provider.generate_chunk(0, 0);
    assert_eq!(c_a.encode_s21(true), c_b.encode_s21(true));

    let spawn = provider.spawn_position();
    let scx = spawn.x.div_euclid(16);
    let scz = spawn.z.div_euclid(16);

    let mut saw_bedrock = false;
    let mut saw_stone = false;
    let mut saw_dirt = false;
    let mut saw_grass = false;
    let mut saw_water = false;
    let mut saw_tree = false;

    'scan: for cz in (scz - 6)..=(scz + 6) {
        for cx in (scx - 6)..=(scx + 6) {
            let col = provider.generate_chunk(cx, cz);
            for sec_idx in 0..CHUNK_SECTIONS {
                if let Some(sec) = &col.sections[sec_idx] {
                    for &s in sec.states.iter() {
                        match s >> 4 {
                            7 => saw_bedrock = true,
                            1 => saw_stone = true,
                            3 => saw_dirt = true,
                            2 => saw_grass = true,
                            8 | 9 => saw_water = true,
                            17 | 162 => saw_tree = true,
                            _ => {}
                        }
                    }
                }
            }
            if saw_bedrock && saw_stone && saw_dirt && saw_grass && saw_water && saw_tree {
                break 'scan;
            }
        }
    }

    assert!(saw_bedrock, "expected bedrock");
    assert!(saw_stone, "expected stone");
    assert!(saw_dirt, "expected dirt");
    assert!(saw_grass, "expected grass");
    assert!(saw_water, "expected water");
    assert!(saw_tree, "expected overworld tree log");
}

#[test]
fn wave5_structure_chest_loot_and_full_world_state_persistence() {
    // 1. Structure Chest Loot Auto-Population: generated chunk contains Chest (54) at (2, 4, 2)
    struct StructureChestProvider;
    impl ChunkProvider for StructureChestProvider {
        fn generate_chunk(&self, cx: i32, cz: i32) -> ChunkColumnData {
            let mut col = SuperflatChunkProvider.generate_chunk(cx, cz);
            if cx == 0 && cz == 0 {
                col.set_block(2, 4, 2, (54 << 4) | 2); // Structure Chest!
            }
            col
        }
    }

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let save_dir = std::env::temp_dir().join(format!("valkyria_wave5_persist_{unique}"));
    let _ = std::fs::remove_dir_all(&save_dir);

    let cfg = IntegratedServerConfig {
        world_name: "Wave 5 Persist".to_string(),
        seed: 987654,
        gamemode: 1,
        difficulty: 2,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };

    // Session 1: open generated structure chest -> verify loot auto-populated,
    // place custom chest + diamond, sign, command block, and summon a Sheep, then save & shutdown!
    {
        let handle = IntegratedServer::start_with_save_dir(
            cfg.clone(),
            Arc::new(StructureChestProvider),
            save_dir.clone(),
        )
        .unwrap();
        let (client, _login) =
            ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Explorer").unwrap();
        let _ = recv_matching(&client, Duration::from_secs(3), |p| {
            matches!(p, ServerPacket::PlayerPosLook { .. })
        })
        .expect("S08");

        // Open generated structure chest at (2, 4, 2)
        client
            .send(ClientPacket::PlayerBlockPlacementStack {
                pos: BlockPos::new(2, 4, 2),
                face: 1,
                held_item: None,
                cursor_x: 8,
                cursor_y: 8,
                cursor_z: 8,
            })
            .unwrap();
        let loot_items = match recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::WindowItems { window_id, .. } if *window_id > 0)
        })
        .expect("structure chest WindowItems")
        {
            ServerPacket::WindowItems { items, .. } => items,
            _ => unreachable!(),
        };
        let non_empty = loot_items.iter().take(27).filter(|s| s.is_some()).count();
        assert!(
            (4..=8).contains(&non_empty),
            "Generated structure chest must auto-populate 4..=8 weighted loot stacks, got {non_empty}"
        );

        // Create custom Chest at (0, 4, 3) with Diamond (264), Sign at (1, 4, 3), Command Block at (2, 4, 3), and Sheep!
        for cmd in [
            "/setblock 0 4 3 chest",
            "/replaceitem block 0 4 3 0 diamond 7",
            "/setblock 1 4 3 standing_sign",
            r#"/blockdata 1 4 3 {Text1:"PERSIST_SIGN_OK"}"#,
            "/setblock 2 4 3 command_block",
            r#"/blockdata 2 4 3 {Command:"say PERSIST_CMDBLOCK_OK"}"#,
            "/summon Sheep 1 4 -2",
        ] {
            client.send(ClientPacket::ChatMessage(cmd.to_string())).unwrap();
        }
        let _ = recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::SpawnMob { mob_type: 91, .. })
        })
        .expect("sheep spawned");

        handle.save_world_now();
        thread::sleep(Duration::from_millis(120));
        drop(client);
        handle.shutdown();
    }

    assert!(
        save_dir.join("world_state.dat").is_file(),
        "save_world_state must write world_state.dat sidecar NBT"
    );

    // Session 2: reload world from save_dir -> verify Chest inventory, Sign text, Command Block & Sheep survived!
    {
        let handle = IntegratedServer::start_with_save_dir(
            cfg,
            Arc::new(StructureChestProvider),
            save_dir.clone(),
        )
        .unwrap();
        let (client, _login) =
            ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Explorer").unwrap();

        let mut saw_persisted_sheep = false;
        let mut saw_persisted_sign = false;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && !(saw_persisted_sheep && saw_persisted_sign) {
            if let Some(pkt) = client.try_recv() {
                match pkt {
                    ServerPacket::SpawnMob { mob_type: 91, .. } => {
                        saw_persisted_sheep = true;
                    }
                    ServerPacket::UpdateSign { lines_json, .. }
                        if lines_json[0].contains("PERSIST_SIGN_OK") =>
                    {
                        saw_persisted_sign = true;
                    }
                    _ => {}
                }
            }
        }
        assert!(saw_persisted_sheep, "Persisted Sheep must respawn on world reload");
        assert!(saw_persisted_sign, "Persisted Sign text must survive world reload");

        // Open persisted Chest at (0, 4, 3) -> verify 7 Diamonds still in slot 0!
        client
            .send(ClientPacket::PlayerBlockPlacementStack {
                pos: BlockPos::new(0, 4, 3),
                face: 1,
                held_item: None,
                cursor_x: 8,
                cursor_y: 8,
                cursor_z: 8,
            })
            .unwrap();
        assert!(
            recv_matching(&client, Duration::from_secs(2), |p| {
                matches!(
                    p,
                    ServerPacket::WindowItems { window_id, items }
                        if *window_id > 0
                            && items.first().and_then(|s| s.as_ref()).is_some_and(|st| st.item_id == 264 && st.count == 7)
                )
            })
            .is_some(),
            "Persisted Chest inventory (7 Diamonds) must survive world save & reload"
        );

        // Power persisted Command Block at (2, 4, 3) -> executes "say PERSIST_CMDBLOCK_OK"!
        client
            .send(ClientPacket::ChatMessage(
                "/setblock 2 4 4 redstone_block".to_string(),
            ))
            .unwrap();
        assert!(
            recv_matching(&client, Duration::from_secs(2), |p| {
                matches!(p, ServerPacket::Chat { json, .. } if json.contains("PERSIST_CMDBLOCK_OK"))
            })
            .is_some(),
            "Persisted Command Block command must survive world save & reload"
        );

        drop(client);
        handle.shutdown();
    }

    let _ = std::fs::remove_dir_all(&save_dir);
}

#[test]
fn wave10_part_c_structure_spawners_flower_pots_loot_and_lighting() {
    // 1. P1-7: `ensure_section_for_lighting` initializes sky_light=0x00 when `!has_sky` (Nether/End)
    //    and 0xFF when `has_sky` (Overworld)!
    let mut col = ChunkColumnData::new(0, 0);
    let nether_sec = col.ensure_section_for_lighting(5, false);
    assert!(
        nether_sec.sky_light.iter().all(|&b| b == 0x00),
        "Nether/End newly allocated lighting section must initialize sky_light=0x00"
    );
    let ow_sec = col.ensure_section_for_lighting(6, true);
    assert!(
        ow_sec.sky_light.iter().all(|&b| b == 0xFF),
        "Overworld newly allocated lighting section must initialize sky_light=0xFF"
    );

    // 2. P0-1: Generated Structure Mob Spawners (`bid == 52`) auto-register into `world.mob_spawners`
    //    (Stronghold -> Silverfish, Nether Fortress -> Blaze) & Witch Hut `flower_pots` -> Red Mushroom!
    let seed: i64 = 123456789;
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed,
            superflat: false,
            ..Default::default()
        },
        Arc::new(DefaultOverworldChunkProvider::new(seed)),
        None,
    );

    // Stronghold End Portal Room Silverfish spawner!
    let [px, _py, pz] = world.overworld_gen().stronghold_portal_room_origin(0);
    let pcx = px.div_euclid(16);
    let pcz = pz.div_euclid(16);
    for dcx in -1..=1 {
        for dcz in -1..=1 {
            let _ = world.get_or_generate_chunk_in_dim(0, pcx + dcx, pcz + dcz);
        }
    }
    assert!(
        world.mob_spawners.iter().any(|(&(d, _), st)| d == 0 && st.entity_id == "Silverfish"),
        "Generating Stronghold Portal Room chunks must auto-register Silverfish spawner in world.mob_spawners"
    );

    // Nether Fortress Blaze spawner!
    let mut found_blaze_spawner = false;
    'nf: for r in 0..=16i32 {
        for cx in -r..=r {
            for cz in -r..=r {
                if let Some([fx, _fy, fz]) = world.nether_gen.nether_fortress_origin(cx, cz) {
                    let fcx = fx.div_euclid(16);
                    let fcz = fz.div_euclid(16);
                    for dcx in -2..=4 {
                        for dcz in -2..=4 {
                            let _ = world.get_or_generate_chunk_in_dim(-1, fcx + dcx, fcz + dcz);
                        }
                    }
                    if world.mob_spawners.iter().any(|(&(d, _), st)| d == -1 && st.entity_id == "Blaze") {
                        found_blaze_spawner = true;
                        break 'nf;
                    }
                }
            }
        }
    }
    assert!(
        found_blaze_spawner,
        "Generating Nether Fortress chunks must auto-register Blaze spawner in world.mob_spawners"
    );

    // Witch Hut Red Mushroom Flower Pot!
    let mut found_witch_pot = false;
    'wh: for rx in -6..=6i32 {
        for rz in -6..=6i32 {
            let cx = rx * 32;
            let cz = rz * 32;
            for dx in 0..24 {
                for dz in 0..24 {
                    if let Some([x, y, z]) = world.overworld_gen().witch_hut_flower_pot(cx + dx, cz + dz) {
                        let pot_pos = BlockPos::new(x, y, z);
                        let _ = world.get_or_generate_chunk_in_dim(
                            0,
                            pot_pos.x.div_euclid(16),
                            pot_pos.z.div_euclid(16),
                        );
                        if world.flower_pots.get(&(0, pot_pos)) == Some(&(40, 0)) {
                            let [wx, wy, wz] = world.overworld_gen().witch_hut_spawn(cx + dx, cz + dz).unwrap();
                            assert!(world.mobs.iter().any(|m| m.mob_type == 66 && m.dimension == 0
                                && (m.x, m.y, m.z) == (wx as f64 + 0.5, wy as f64, wz as f64 + 0.5)));
                            found_witch_pot = true;
                            break 'wh;
                        }
                    }
                }
            }
        }
    }
    assert!(
        found_witch_pot,
        "Generating Witch Hut chunk must copy Red Mushroom (40,0) flower pot into world.flower_pots"
    );

    // 3. P0-3: Structure Chest Loot survives `dirty_chunks` (disarming trap / mining nearby)
    //    while player-placed chest gets NO loot!
    let sh_chests = world.overworld_gen().stronghold_chests(0);
    assert!(!sh_chests.is_empty(), "Stronghold must have deterministic structure chests");
    let ([chx, chy, chz], _kind) = sh_chests[0];
    let chest_pos = BlockPos::new(chx, chy, chz);
    let ch_cx = chx.div_euclid(16);
    let ch_cz = chz.div_euclid(16);
    let _ = world.get_or_generate_chunk_in_dim(0, ch_cx, ch_cz);
    // Simulate player mining a nearby block in the SAME chunk (marks `dirty_chunks`) BEFORE opening chest!
    let nearby = BlockPos::new(chx + 1, chy, chz);
    world.set_block_in_dim(0, nearby, 0);
    assert!(world.dirty_chunks.contains(&(0, ch_cx, ch_cz)));
    populate_structure_chest_loot(0, chest_pos, &mut world);
    let chest_inv = world.tile_inventories.get(&(0, chest_pos)).expect("Stronghold chest populated despite dirty_chunks");
    assert!(
        chest_inv.iter().any(Option::is_some),
        "Structure chest loot MUST survive dirty_chunks mutations in the same chunk"
    );
    // Player-placed chest via `set_block_in_dim` MUST NOT get structure loot!
    let placed_chest = BlockPos::new(chx + 2, chy, chz);
    world.set_block_in_dim(0, placed_chest, 54 << 4);
    populate_structure_chest_loot(0, placed_chest, &mut world);
    assert!(
        world.tile_inventories[&(0, placed_chest)].iter().all(Option::is_none),
        "Player-placed chest must remain empty even inside structure bounds"
    );

    // 4. P0-3: Jungle Temple Dispenser (`23`) populates Arrows (`262`) on first open/fire!
    let mut found_jungle_dispenser = false;
    'jt: for rx in -8..=8i32 {
        for rz in -8..=8i32 {
            let base_cx = rx * 32;
            let base_cz = rz * 32;
            for dx in 0..24 {
                for dz in 0..24 {
                    if let Some([_, _, [x1, y1, z1], [x2, y2, z2]]) =
                        world.overworld_gen().jungle_pyramid_containers(base_cx + dx, base_cz + dz)
                    {
                        let disp1 = BlockPos::new(x1, y1, z1);
                        let disp2 = BlockPos::new(x2, y2, z2);
                        let _ = world.get_or_generate_chunk_in_dim(0, disp1.x.div_euclid(16), disp1.z.div_euclid(16));
                        let _ = world.get_or_generate_chunk_in_dim(0, disp2.x.div_euclid(16), disp2.z.div_euclid(16));
                        // First dispenser: populate on open (`populate_structure_dispenser_loot`)
                        populate_structure_dispenser_loot(0, disp1, &mut world);
                        let d1_inv = world.tile_inventories.get(&(0, disp1)).expect("Jungle dispenser 1 populated");
                        assert!(
                            d1_inv.iter().flatten().any(|st| st.item_id == 262),
                            "Jungle Temple dispenser 1 must populate Arrows (262)"
                        );
                        // Second dispenser: populate on first redstone fire (`dispense_from_block`)!
                        let mut players = HashMap::new();
                        let mut next_eid = 200i32;
                        dispense_from_block(0, disp2, 23, 2, &mut world, &mut players, &mut next_eid);
                        assert!(
                            world.projectiles.iter().any(|p| p.kind == ProjectileKind::Arrow),
                            "Jungle Temple dispenser 2 must populate and fire an Arrow on first trigger"
                        );
                        found_jungle_dispenser = true;
                        break 'jt;
                    }
                }
            }
        }
    }
    assert!(found_jungle_dispenser, "Must locate Jungle Temple dispensers and populate arrows");
}

#[test]
fn pass26_structures_enchanted_book_elder_guardians_and_village_villagers_parity() {
    let seed = 2026_189i64;
    let mut cfg = IntegratedServerConfig::default();
    cfg.seed = seed;
    cfg.superflat = false;
    let mut world = ServerWorld::new(
        cfg,
        Arc::new(DefaultOverworldChunkProvider::new(seed)),
        None,
    );

    // 1. Ocean Monument chunk generation spawns all 3 persistent Elder Guardians (80 HP, is_elder = true).
    let mut monument_orig = None;
    'find_mon: for cz in -300..=300 {
        for cx in -300..=300 {
            if cx % 4 != 0 || cz % 4 != 0 {
                continue;
            }
            if let Some(orig) = world.overworld_gen().ocean_monument_origin(cx, cz) {
                monument_orig = Some(orig);
                break 'find_mon;
            }
        }
    }
    let [ox, _oy, oz] = monument_orig.expect("must find an Ocean Monument");
    let mc_x = ox.div_euclid(16);
    let mc_z = oz.div_euclid(16);
    for dcz in -2..=2 {
        for dcx in -2..=2 {
            let _ = world.get_or_generate_chunk_in_dim(0, mc_x + dcx, mc_z + dcz);
        }
    }
    let elders: Vec<_> = world
        .mobs
        .iter()
        .filter(|m| {
            m.dimension == 0
                && m.mob_type == 68
                && world.mob_extra.get(&m.entity_id).is_some_and(|e| e.is_elder)
                && (m.x - f64::from(ox)).abs() <= 24.0
                && (m.z - f64::from(oz)).abs() <= 24.0
        })
        .collect();
    assert_eq!(elders.len(), 3, "Ocean Monument must spawn exact 3 Elder Guardians");
    assert!(elders.iter().all(|e| e.persistent && (e.hp - 80.0).abs() < 1e-4));

    // 2. Village chunk generation spawns initial persistent Villagers with building-specific professions.
    let mut village_orig = None;
    'find_vil: for cz in -200..=200 {
        for cx in -200..=200 {
            if cx % 8 != 0 || cz % 8 != 0 {
                continue;
            }
            if let Some(orig) = world.overworld_gen().village_origin(cx, cz) {
                village_orig = Some(orig);
                break 'find_vil;
            }
        }
    }
    let [vx, _vy, vz] = village_orig.expect("must find a Village");
    let vc_x = vx.div_euclid(16);
    let vc_z = vz.div_euclid(16);
    for dcz in -5..=5 {
        for dcx in -5..=5 {
            let _ = world.get_or_generate_chunk_in_dim(0, vc_x + dcx, vc_z + dcz);
        }
    }
    let villagers: Vec<_> = world
        .mobs
        .iter()
        .filter(|m| {
            m.dimension == 0
                && m.mob_type == 120
                && (m.x - f64::from(vx)).abs() <= 80.0
                && (m.z - f64::from(vz)).abs() <= 80.0
        })
        .collect();
    assert!(
        villagers.len() >= 4,
        "Village must spawn initial Villagers across buildings, got {}",
        villagers.len()
    );
    assert!(villagers.iter().all(|v| v.persistent));
    let profs: std::collections::HashSet<i32> = villagers
        .iter()
        .map(|v| villager_profession(&world, v.entity_id))
        .collect();
    assert!(
        profs.contains(&3) || profs.contains(&1) || profs.contains(&2),
        "Village buildings must assign authentic professions (Librarian/Priest/Blacksmith), got {profs:?}"
    );

    // 3. Chest Enchanted Books (403) use vanilla `build_enchantment_list(..., 340, 30)`,
    //    so level-30 multi-enchantment books appear across Stronghold Library chests.
    let mut saw_book = false;
    let mut saw_multi_enchant_book = false;
    for i in 0..80i32 {
        let pos = BlockPos::new(1000 + i * 7, 30, -1000 - i * 5);
        // Force a Stronghold Library chest via surrounding bookshelves
        let _ = world.get_or_generate_chunk_in_dim(0, pos.x.div_euclid(16), pos.z.div_euclid(16));
        world.set_block(BlockPos::new(pos.x + 1, pos.y, pos.z), 47 << 4);
        world.set_block(BlockPos::new(pos.x - 1, pos.y, pos.z), 47 << 4);
        populate_structure_chest_loot(0, pos, &mut world);
        if let Some(inv) = world.tile_inventories.get(&(0, pos)) {
            for stack in inv.iter().flatten() {
                if stack.item_id == 403 {
                    saw_book = true;
                    let count = stack
                        .nbt
                        .as_ref()
                        .and_then(|t| t.get_list("StoredEnchantments"))
                        .map_or(0, |l| l.len());
                    assert!(count >= 1, "Enchanted Book must have >= 1 StoredEnchantments entry");
                    if count >= 2 {
                        saw_multi_enchant_book = true;
                    }
                }
            }
        }
    }
    assert!(saw_book, "Stronghold Library chests must generate Enchanted Books");
    assert!(
        saw_multi_enchant_book,
        "Vanilla level-30 `build_enchantment_list` must produce multi-enchantment books in chest loot"
    );

    // 4. Bonus chest near spawn classifies as BonusChest even without adjacent torches.
    world.bonus_chest = true;
    let bc_pos = BlockPos::new(world.spawn_pos.x + 2, world.spawn_pos.y.max(64), world.spawn_pos.z + 2);
    assert_eq!(
        classify_structure_chest_loot(0, bc_pos, &mut world),
        valkyria_world::loot_tables::LootTableKind::BonusChest
    );

    // 5. Stronghold spawner classification narrows Silverfish strictly to EndPortalRoom.
    let [px, py, pz] = world.overworld_gen().stronghold_portal_room_origin(0);
    assert_eq!(world.overworld_gen().spawner_entity_at(px, py, pz), "Silverfish");
    let (sx, sz) = world.overworld_gen().stronghold_origins()[0];
    let sy = world.overworld_gen().stronghold_base_y_for(0);
    // Spiral staircase hub is inside stronghold union bbox, NOT EndPortalRoom -> Dungeon spawner!
    assert_ne!(world.overworld_gen().spawner_entity_at(sx, sy, sz), "Silverfish");
}

#[test]
fn pass27_spawner_teleporter_commandblock_lock_spectator_sign_village_parity() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            allow_cheats: true,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players = HashMap::new();
    let (mut p1, rx) = make_wave8_player(1, 10, "Pass27Tester", 0, 0.5, 4.0, 0.5);
    p1.gamemode = 1;
    players.insert(1, p1);
    let mut next_eid = 4000;
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(1000),
        online_players: AtomicUsize::new(1),
        max_players: AtomicUsize::new(8),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Pass27".into()),
        player_names_snapshot: Mutex::new(Vec::new()),
        compression_threshold: DEFAULT_COMPRESSION_THRESHOLD,
        access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
    });
    let (ev_tx, _ev_rx) = mpsc::channel();
    let lan = LanPublishCtx {
        shared: Arc::clone(&shared),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };

    // 1. MobSpawnerBaseLogic: delay == 1 decrements to 0 without spawning; blocked spawner keeps delay == 0;
    //    unblocked spawner spawns, emits S28(2004), and resets delay to [min, max).
    let sp_pos = BlockPos::new(2, 6, 2);
    world.set_block(sp_pos, 52 << 4);
    // Encase 9x3x9 around spawner in stone so all spawn attempts fail initially!
    for x in -3..=7 {
        for y in 4..=8 {
            for z in -3..=7 {
                let p = BlockPos::new(x, y, z);
                if p != sp_pos {
                    world.set_block(p, 1 << 4);
                }
            }
        }
    }
    world.mob_spawners.insert(
        (0, sp_pos),
        MobSpawnerState {
            entity_id: "Zombie".to_string(),
            delay: 1,
            min_spawn_delay: 200,
            max_spawn_delay: 800,
            spawn_count: 4,
            max_nearby_entities: 6,
            required_player_range: 16,
            spawn_range: 4,
            spawn_data: None,
            spawn_potentials: None,
        },
    );
    tick_mob_spawners(&mut world, &players, &mut next_eid);
    assert_eq!(world.mob_spawners[&(0, sp_pos)].delay, 0, "delay == 1 must decrement to 0 without spawning");
    assert!(world.mobs.is_empty());
    // Next tick while blocked: all attempts fail -> delay MUST stay 0 (no premature resetTimer)!
    tick_mob_spawners(&mut world, &players, &mut next_eid);
    assert_eq!(world.mob_spawners[&(0, sp_pos)].delay, 0, "Blocked spawner must keep delay == 0 to retry next tick");
    // Clear space around spawner -> spawns immediately on very next tick & emits S28(2004)!
    for x in -3..=7 {
        for y in 4..=8 {
            for z in -3..=7 {
                let p = BlockPos::new(x, y, z);
                if p != sp_pos {
                    world.set_block(p, 0);
                }
            }
        }
    }
    while rx.try_recv().is_ok() {}
    tick_mob_spawners(&mut world, &players, &mut next_eid);
    assert!(!world.mobs.is_empty(), "Unblocked spawner with delay==0 must spawn immediately");
    assert!(
        world.mob_spawners[&(0, sp_pos)].delay >= 200,
        "Spawner must resetTimer() after spawning"
    );
    let mut saw_2004 = false;
    while let Ok(WriterCmd::Send(pkt)) = rx.try_recv() {
        if pkt.id == 0x28 && pkt.payload.len() >= 4 {
            let eff_id = i32::from_be_bytes([
                pkt.payload[0],
                pkt.payload[1],
                pkt.payload[2],
                pkt.payload[3],
            ]);
            if eff_id == 2004 {
                saw_2004 = true;
            }
        }
    }
    assert!(saw_2004, "MobSpawnerBaseLogic must emit AuxSFX 2004 on spawn");

    // 2. Teleporter 3D portal search selects closest portal in Y, not arbitrary 2D match.
    let low_p = BlockPos::new(30, 20, 30);
    let high_p = BlockPos::new(30, 100, 30);
    world.set_block_in_dim(-1, low_p, (90 << 4) | 1);
    world.set_block_in_dim(-1, high_p, (90 << 4) | 1);
    assert_eq!(find_existing_nether_portal_3d(-1, 30, 95, 30, 128, &world), Some(high_p));
    assert_eq!(find_existing_nether_portal_3d(-1, 30, 25, 30, 128, &world), Some(low_p));

    // 3. BlockCommandBlock: TRIGGERED metadata bit & empty-command trigger resets SuccessCount.
    let cb_pos = BlockPos::new(10, 4, 10);
    world.set_block(cb_pos, 137 << 4);
    world.command_blocks.insert((0, cb_pos), (String::new(), true));
    world.command_block_meta.insert((0, cb_pos), (5, r#"{"text":"old"}"#.to_string()));
    // Power adjacent redstone block
    let r_pos = BlockPos::new(11, 4, 10);
    world.set_block(r_pos, 152 << 4);
    propagate_redstone_in_dim(0, r_pos, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(cb_pos) & 1,
        1,
        "Powered Command Block must set TRIGGERED metadata bit (1)"
    );
    drain_pending_command_blocks(&mut world, &mut players, &mut next_eid, &shared, &lan);
    assert_eq!(
        world.command_block_meta.get(&(0, cb_pos)).map(|m| m.0),
        Some(0),
        "Triggering empty Command Block must reset SuccessCount to 0"
    );
    world.set_block(r_pos, 0);
    propagate_redstone_in_dim(0, r_pos, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(cb_pos) & 1,
        0,
        "Unpowered Command Block must clear TRIGGERED metadata bit (0)"
    );

    // 4. TileEntityLockable lock rejection plays `random.door_close` & Spectator opens chest silently.
    let ch_pos = BlockPos::new(4, 4, 4);
    world.set_block(ch_pos, (54 << 4) | 2);
    world.tile_locks.insert((0, ch_pos), "SecretKey".to_string());
    players.get_mut(&1).unwrap().gamemode = 0; // Survival
    while rx.try_recv().is_ok() {}
    open_container_for_player_with_eid(1, ch_pos, 54, &mut world, &mut players, Some(&mut next_eid));
    assert!(players[&1].open_window.is_none(), "Locked chest must refuse Survival player without key");
    let mut saw_door_close = false;
    while let Ok(WriterCmd::Send(pkt)) = rx.try_recv() {
        if pkt.id == 0x29 && pkt.payload.windows(17).any(|w| w == b"random.door_close") {
            saw_door_close = true;
        }
    }
    assert!(saw_door_close, "Locked container rejection must send random.door_close sound");
    // Spectator opens locked chest silently (no chest_viewers increment, no lid open)!
    players.get_mut(&1).unwrap().gamemode = 3;
    open_container_for_player_with_eid(1, ch_pos, 54, &mut world, &mut players, Some(&mut next_eid));
    assert!(players[&1].open_window.is_some(), "Spectator must bypass container Lock");
    assert_eq!(
        world.chest_viewers.get(&(0, ch_pos)).copied().unwrap_or(0),
        0,
        "Spectator opening chest must NOT increment chest_viewers (TileEntityChest.java:310)"
    );

    // 5. BlockSign.onBlockActivated -> TileEntitySign.executeCommand runs JSON clickEvent `run_command`!
    let sign_pos = BlockPos::new(6, 4, 6);
    world.set_block(sign_pos, 63 << 4);
    world.sign_lines.insert(
        (0, sign_pos),
        [
            r#"{"text":"Noon","clickEvent":{"action":"run_command","value":"/time set 6000"}}"#.to_string(),
            String::new(),
            String::new(),
            String::new(),
        ],
    );
    world.time_of_day = 1000;
    assert!(try_activate_block(1, sign_pos, &mut world, &mut players, &mut next_eid));
    drain_pending_command_blocks(&mut world, &mut players, &mut next_eid, &shared, &lan);
    assert_eq!(world.time_of_day, 6000, "Clicking sign with run_command clickEvent must execute command");

    // 6. onBlockPlacedBy preserves renamed Chest display.Name in `tile_custom_names`!
    players.get_mut(&1).unwrap().gamemode = 1;
    let mut named_chest = ItemStack::new(54, 1, 0);
    let mut disp = NbtCompound::new();
    disp.set_string("Name", "LootVault");
    let mut root = NbtCompound::new();
    root.set_compound("display", disp);
    named_chest.nbt = Some(root);
    players.get_mut(&1).unwrap().inventory[36] = Some(named_chest);
    players.get_mut(&1).unwrap().held_slot = 0;
    let place_base = BlockPos::new(3, 3, 3);
    let placed_chest = BlockPos::new(3, 4, 3);
    world.set_block(place_base, 1 << 4);
    world.set_block(placed_chest, 0);
    handle_block_placement(
        1,
        place_base,
        1, // Top face
        players[&1].inventory[36].clone(),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(world.get_block(placed_chest) >> 4, 54);
    assert_eq!(
        world.tile_custom_names.get(&(0, placed_chest)).map(String::as_str),
        Some("LootVault"),
        "Placing renamed container item must persist display.Name in tile_custom_names"
    );
}
