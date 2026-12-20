use super::*;

#[test]
fn world_and_player_persistence_save_and_reload() {
    let unique = format!(
        "valkyria_integrated_save_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let save_dir = std::env::temp_dir().join(unique);
    let _ = std::fs::remove_dir_all(&save_dir);

    // Session 1: start server with save_dir, give items, set time, place brick, move player, disconnect!
    {
        let cfg = IntegratedServerConfig {
            world_name: "Persisted Realm".to_string(),
            seed: 7777,
            gamemode: 0,
            difficulty: 2,
            view_distance: 1,
            superflat: true,
            allow_cheats: true,
            paused: false,
        };
        let handle = IntegratedServer::start_with_save_dir(
            cfg,
            Arc::new(SuperflatChunkProvider),
            save_dir.clone(),
        )
        .unwrap();
        let (client, _) =
            ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
        assert!(recv_matching(&client, Duration::from_secs(3), |p| matches!(p, ServerPacket::PlayerPosLook { .. })).is_some());

        client.send(ClientPacket::ChatMessage("/give 45 12".to_string())).unwrap();
        assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::SetSlot { slot: 36, item: Some(s), .. } if s.item_id == 45 && s.count == 12
        )).is_some());
        client.send(ClientPacket::ChatMessage("/time set 14500".to_string())).unwrap();
        assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::TimeUpdate { time_of_day, .. } if *time_of_day >= 14500
        )).is_some());

        // Place a Brick block at (2, 4, 2) -> decrements stack to 11.
        let brick_pos = BlockPos::new(2, 4, 2);
        client
            .send(ClientPacket::PlayerBlockPlacementStack {
                pos: BlockPos::new(2, 3, 2),
                face: 1,
                held_item: Some(ItemStack::new(45, 12, 0)),
                cursor_x: 8,
                cursor_y: 16,
                cursor_z: 8,
            })
            .unwrap();
        assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::BlockChange { pos, state_id } if *pos == brick_pos && *state_id == block_states::BRICK
        )).is_some());

        // Move Steve to (5.5, 4.0, 5.5).
        client
            .send(ClientPacket::PlayerPosition {
                x: 5.5,
                y: 4.0,
                z: 5.5,
                on_ground: true,
            })
            .unwrap();
        thread::sleep(Duration::from_millis(80));

        // Disconnect triggers PlayerDisconnected save; shutdown flushes everything.
        drop(client);
        thread::sleep(Duration::from_millis(120));
        handle.shutdown();
    }

    // Verify Anvil files were written on disk.
    let steve_uuid = offline_uuid("Steve");
    assert!(save_dir.join("level.dat").is_file(), "expected level.dat");
    assert!(
        save_dir.join("region").join("r.0.0.mca").is_file(),
        "expected r.0.0.mca"
    );
    assert!(
        save_dir
            .join("playerdata")
            .join(format!("{steve_uuid}.dat"))
            .is_file(),
        "expected playerdata/<uuid>.dat"
    );

    // Session 2: start a fresh server pointing at the SAME save_dir with different defaults;
    // verify level.dat + chunk + playerdata are restored!
    {
        let cfg = IntegratedServerConfig {
            world_name: "Ignored Name".to_string(),
            seed: 1,
            gamemode: 1, // should be overridden by level.dat (0)
            difficulty: 0,
            view_distance: 1,
            superflat: false, // should be overridden by level.dat generatorName="flat"
            allow_cheats: true,
            paused: false,
        };
        let handle = IntegratedServer::start_with_save_dir(
            cfg,
            Arc::new(SuperflatChunkProvider),
            save_dir.clone(),
        )
        .unwrap();
        let (client, _) =
            ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
        let initial = drain_until(&client, Duration::from_secs(3), |pkts| {
            pkts.iter().any(|p| matches!(p, ServerPacket::PlayerPosLook { .. }))
        });

        // Verify restored level_type="flat", gamemode=0, time >= 14500.
        assert!(initial.iter().any(|p| matches!(
            p,
            ServerPacket::JoinGame { gamemode: 0, level_type, .. } if level_type == "flat"
        )));
        assert!(initial.iter().any(|p| matches!(
            p,
            ServerPacket::TimeUpdate { time_of_day, .. } if *time_of_day >= 14500
        )));
        // Verify restored player position (5.5, 4.0, 5.5).
        assert!(initial.iter().any(|p| matches!(
            p,
            ServerPacket::PlayerPosLook { x, y, z, .. }
                if (*x - 5.5).abs() < 0.01 && (*y - 4.0).abs() < 0.01 && (*z - 5.5).abs() < 0.01
        )));
        // Verify restored player inventory (11 Bricks in hotbar slot 36).
        assert!(initial.iter().any(|p| matches!(
            p,
            ServerPacket::WindowItems { window_id: 0, items }
                if items[36].as_ref().is_some_and(|s| s.item_id == 45 && s.count == 11)
        )));
        // Verify restored chunk (0, 0) contains the placed Brick at (2, 4, 2)!
        let chunk00 = initial.iter().find_map(|p| match p {
            ServerPacket::ChunkData {
                chunk_x: 0,
                chunk_z: 0,
                data,
                ..
            } => Some(data),
            ServerPacket::MapChunkBulk { chunks, .. } => chunks
                .iter()
                .find(|c| c.chunk_x == 0 && c.chunk_z == 0)
                .map(|c| &c.data),
            _ => None,
        });
        let data = chunk00.expect("expected chunk (0, 0) on reload");
        let idx = ChunkSectionData::index(2, 4, 2) * 2;
        let state = u16::from_le_bytes([data[idx], data[idx + 1]]);
        assert_eq!(state, block_states::BRICK, "expected placed brick persisted in r.0.0.mca");

        drop(client);
        handle.shutdown();
    }

    let _ = std::fs::remove_dir_all(&save_dir);
}

#[test]
fn mca_vanilla_world_loading_entities_tile_entities_and_stream_sync() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "valkyria_mca_agent8_roundtrip_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let cp = ChunkPos::new(2, 3);
    let mut chunk_data = SuperflatChunkProvider.generate_chunk(cp.x, cp.z);

    // Place matching vanilla TileEntity blocks inside chunk (2, 3) (world x=32..48, z=48..64)
    let juke_item_pos = BlockPos::new(33, 5, 49);
    let juke_legacy_pos = BlockPos::new(34, 5, 49);
    let pot_pos = BlockPos::new(35, 5, 49);
    let spawner_pos = BlockPos::new(36, 5, 49);
    let banner_pos = BlockPos::new(37, 5, 49);
    let skull_pos = BlockPos::new(38, 5, 49);
    let detector_pos = BlockPos::new(39, 5, 49);
    let comparator_pos = BlockPos::new(40, 5, 49);
    let furnace_pos = BlockPos::new(41, 5, 49);
    let hopper_pos = BlockPos::new(42, 5, 49);
    let sign_pos = BlockPos::new(43, 5, 49);

    for (pos, state) in [
        (juke_item_pos, (84 << 4) | 1),
        (juke_legacy_pos, (84 << 4) | 1),
        (pot_pos, 140 << 4),
        (spawner_pos, 52 << 4),
        (banner_pos, 176 << 4),
        (skull_pos, (144 << 4) | 1),
        (detector_pos, 151 << 4),
        (comparator_pos, 149 << 4),
        (furnace_pos, 62 << 4),
        (hopper_pos, 154 << 4),
        (sign_pos, 63 << 4),
    ] {
        chunk_data.set_block(
            pos.x.rem_euclid(16) as usize,
            pos.y as usize,
            pos.z.rem_euclid(16) as usize,
            state,
        );
    }

    let make_te = |id: &str, pos: BlockPos| {
        let mut te = NbtCompound::new();
        te.set_string("id", id);
        te.set_int("x", pos.x);
        te.set_int("y", pos.y);
        te.set_int("z", pos.z);
        te
    };

    // 1. Jukebox with vanilla 1.8.9 RecordItem compound ("minecraft:record_cat" -> 2257)
    let mut te_juke_item = make_te("RecordPlayer", juke_item_pos);
    let mut rec_item = NbtCompound::new();
    rec_item.set_string("id", "minecraft:record_cat");
    rec_item.set_byte("Count", 1);
    rec_item.set_short("Damage", 0);
    te_juke_item.set_compound("RecordItem", rec_item);

    // 2. Jukebox with legacy Record int (2256 = record_13)
    let mut te_juke_legacy = make_te("RecordPlayer", juke_legacy_pos);
    te_juke_legacy.set_int("Record", 2256);

    // 3. FlowerPot ("minecraft:red_flower" = 38, Data = 4 red tulip)
    let mut te_pot = make_te("FlowerPot", pot_pos);
    te_pot.set_string("Item", "minecraft:red_flower");
    te_pot.set_int("Data", 4);

    // 4. MobSpawner (non-Pig: Blaze with custom delays & range)
    let mut te_spawner = make_te("MobSpawner", spawner_pos);
    te_spawner.set_string("EntityId", "Blaze");
    te_spawner.set_short("Delay", 45);
    te_spawner.set_short("MinSpawnDelay", 120);
    te_spawner.set_short("MaxSpawnDelay", 400);
    te_spawner.set_short("SpawnCount", 3);
    te_spawner.set_short("MaxNearbyEntities", 8);
    te_spawner.set_short("RequiredPlayerRange", 20);
    te_spawner.set_short("SpawnRange", 5);

    // 5. Banner (Base = 14, 1 pattern)
    let mut te_banner = make_te("Banner", banner_pos);
    te_banner.set_int("Base", 14);
    let mut pat = NbtCompound::new();
    pat.set_int("Color", 15);
    pat.set_string("Pattern", "sku");
    te_banner.set_list("Patterns", vec![NbtTag::Compound(pat)]);

    // 6. Skull (Player head = 3, Rot = 12, ExtraType = "Notch")
    let mut te_skull = make_te("Skull", skull_pos);
    te_skull.set_byte("SkullType", 3);
    te_skull.set_byte("Rot", 12);
    te_skull.set_string("ExtraType", "Notch");

    // 7. DLDetector
    let te_detector = make_te("DLDetector", detector_pos);

    // 8. Comparator (OutputSignal = 11)
    let mut te_comp = make_te("Comparator", comparator_pos);
    te_comp.set_int("OutputSignal", 11);

    // 9. Furnace (BurnTime = 100, fuel slot 1 = Coal -> burn_duration == 1600)
    let mut te_furn = make_te("Furnace", furnace_pos);
    te_furn.set_short("BurnTime", 100);
    te_furn.set_short("CookTime", 50);
    te_furn.set_short("CookTimeTotal", 200);
    let mut coal_slot = NbtCompound::new();
    coal_slot.set_byte("Slot", 1);
    coal_slot.set_string("id", "minecraft:coal");
    coal_slot.set_byte("Count", 2);
    coal_slot.set_short("Damage", 0);
    te_furn.set_list("Items", vec![NbtTag::Compound(coal_slot)]);

    // 10. Hopper (TransferCooldown = 6)
    let mut te_hop = make_te("Hopper", hopper_pos);
    te_hop.set_int("TransferCooldown", 6);

    // 11. Sign
    let mut te_sign = make_te("Sign", sign_pos);
    te_sign.set_string("Text1", r#"{"text":"MCA_SIGN"}"#);
    te_sign.set_string("Text2", r#"{"text":"LINE2"}"#);
    te_sign.set_string("Text3", r#"{"text":""}"#);
    te_sign.set_string("Text4", r#"{"text":""}"#);

    let mut tes_by_chunk = HashMap::new();
    tes_by_chunk.insert(
        cp,
        vec![
            te_juke_item,
            te_juke_legacy,
            te_pot,
            te_spawner,
            te_banner,
            te_skull,
            te_detector,
            te_comp,
            te_furn,
            te_hop,
            te_sign,
        ],
    );

    // Level.Entities compounds: Villager, Baby Zombie Villager, Dropped Diamond, ChestMinecart, ArmorStand, EnderCrystal
    let mut ent_villager = NbtCompound::new();
    ent_villager.set_string("id", "Villager");
    ent_villager.set_list(
        "Pos",
        vec![NbtTag::Double(35.5), NbtTag::Double(5.0), NbtTag::Double(52.5)],
    );
    ent_villager.set_list(
        "Rotation",
        vec![NbtTag::Float(45.0), NbtTag::Float(0.0)],
    );
    ent_villager.set_float("HealF", 18.0);
    ent_villager.set_int("Profession", 3);
    ent_villager.set_string("CustomName", "Smith");

    let mut ent_zombie = NbtCompound::new();
    ent_zombie.set_string("id", "Zombie");
    ent_zombie.set_list(
        "Pos",
        vec![NbtTag::Double(37.5), NbtTag::Double(5.0), NbtTag::Double(52.5)],
    );
    ent_zombie.set_float("HealF", 15.0);
    ent_zombie.set_bool("IsBaby", true);
    ent_zombie.set_bool("IsVillager", true);

    let mut ent_item = NbtCompound::new();
    ent_item.set_string("id", "Item");
    ent_item.set_list(
        "Pos",
        vec![NbtTag::Double(39.5), NbtTag::Double(5.0), NbtTag::Double(52.5)],
    );
    ent_item.set_short("Age", 40);
    ent_item.set_short("PickupDelay", 12);
    let mut dia = NbtCompound::new();
    dia.set_string("id", "minecraft:diamond");
    dia.set_byte("Count", 3);
    dia.set_short("Damage", 0);
    ent_item.set_compound("Item", dia);

    let mut ent_cart = NbtCompound::new();
    ent_cart.set_string("id", "MinecartChest");
    ent_cart.set_list(
        "Pos",
        vec![NbtTag::Double(41.5), NbtTag::Double(5.0), NbtTag::Double(52.5)],
    );
    let mut gold = NbtCompound::new();
    gold.set_byte("Slot", 0);
    gold.set_string("id", "minecraft:gold_ingot");
    gold.set_byte("Count", 5);
    gold.set_short("Damage", 0);
    ent_cart.set_list("Items", vec![NbtTag::Compound(gold)]);

    let mut ent_stand = NbtCompound::new();
    ent_stand.set_string("id", "ArmorStand");
    ent_stand.set_list(
        "Pos",
        vec![NbtTag::Double(43.5), NbtTag::Double(5.0), NbtTag::Double(52.5)],
    );
    ent_stand.set_list(
        "Rotation",
        vec![NbtTag::Float(90.0), NbtTag::Float(0.0)],
    );

    let mut ent_crystal = NbtCompound::new();
    ent_crystal.set_string("id", "EnderCrystal");
    ent_crystal.set_list(
        "Pos",
        vec![NbtTag::Double(45.5), NbtTag::Double(6.0), NbtTag::Double(52.5)],
    );

    let mut ents_by_chunk = HashMap::new();
    ents_by_chunk.insert(
        cp,
        vec![
            ent_villager,
            ent_zombie,
            ent_item,
            ent_cart,
            ent_stand,
            ent_crystal,
        ],
    );

    let col = chunk_data_to_world_column(&chunk_data);
    valkyria_region::anvil_writer::save_world_chunks_in_dim_with_extras(
        &tmp_dir,
        0,
        std::iter::once((cp, &col)),
        Some(1234),
        Some(&tes_by_chunk),
        Some(&ents_by_chunk),
    )
    .expect("write vanilla .mca chunk");

    // Session 1: lazy-load chunk (2, 3) via stream_pending_chunks (pure vanilla .mca, no world_state.dat)
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            world_name: "McaAgent8".to_string(),
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(tmp_dir.clone()),
    );
    let (mut player, rx) = make_wave8_player(1, 100, "Steve", 0, 36.5, 5.0, 50.5);
    player.pending_chunks.push_back((cp.x, cp.z));
    let mut players = HashMap::new();
    players.insert(1, player);

    stream_pending_chunks(&mut world, &mut players, 1);

    // Verify all imported TileEntities
    assert_eq!(world.jukeboxes.get(&(0, juke_item_pos)), Some(&2257));
    assert_eq!(world.jukeboxes.get(&(0, juke_legacy_pos)), Some(&2256));
    assert_eq!(world.flower_pots.get(&(0, pot_pos)), Some(&(38, 4)));
    let sp = world
        .mob_spawners
        .get(&(0, spawner_pos))
        .expect("MobSpawner imported");
    assert_eq!(sp.entity_id, "Blaze");
    assert_eq!(sp.delay, 45);
    assert_eq!(sp.min_spawn_delay, 120);
    assert_eq!(sp.max_spawn_delay, 400);
    assert_eq!(sp.spawn_count, 3);
    assert_eq!(sp.max_nearby_entities, 8);
    assert_eq!(sp.required_player_range, 20);
    assert_eq!(sp.spawn_range, 5);
    let ban = world.banners.get(&(0, banner_pos)).expect("Banner imported");
    assert_eq!(ban.base_color, 14);
    assert_eq!(ban.patterns.len(), 1);
    let sk = world.skulls.get(&(0, skull_pos)).expect("Skull imported");
    assert_eq!(sk.skull_type, 3);
    assert_eq!(sk.rot, 12);
    assert_eq!(sk.extra_type.as_deref(), Some("Notch"));
    assert!(
        world.daylight_detectors.contains(&(0, detector_pos)),
        "DLDetector must be registered in daylight_detectors"
    );
    assert_eq!(world.comparator_outputs.get(&(0, comparator_pos)), Some(&11));
    let furn = world
        .furnaces
        .get(&(0, furnace_pos))
        .expect("Furnace imported");
    assert_eq!(furn.burn_time, 100);
    assert_eq!(furn.burn_duration, 1600, "Furnace burn_duration must come from Coal fuel slot");
    assert_eq!(furn.cook_time, 50);
    assert_eq!(world.hopper_cooldowns.get(&(0, hopper_pos)), Some(&6));
    assert_eq!(
        world.sign_lines.get(&(0, sign_pos)).map(|l| l[0].as_str()),
        Some(r#"{"text":"MCA_SIGN"}"#)
    );

    // Verify all imported Level.Entities
    assert_eq!(world.mobs.len(), 2, "Villager + Zombie must be imported from Level.Entities");
    let villager = world
        .mobs
        .iter()
        .find(|m| m.mob_type == 120)
        .expect("Villager imported");
    assert_eq!(villager.custom_name.as_deref(), Some("Smith"));
    assert!((villager.hp - 18.0).abs() < 1e-4);
    assert_eq!(
        world.mob_extra.get(&villager.entity_id).map(|e| e.horse_variant),
        Some(3),
        "Villager Profession=3 must be preserved"
    );
    let zombie = world
        .mobs
        .iter()
        .find(|m| m.mob_type == 54)
        .expect("Zombie imported");
    assert!(zombie.is_baby, "Zombie IsBaby must be imported");
    assert!(
        world
            .mob_extra
            .get(&zombie.entity_id)
            .is_some_and(|e| e.is_zombie_villager),
        "Zombie IsVillager must be imported"
    );
    assert_eq!(world.dropped_items.len(), 1);
    assert_eq!(world.dropped_items[0].stack.item_id, 264);
    assert_eq!(world.dropped_items[0].stack.count, 3);
    assert_eq!(world.dropped_items[0].pickup_delay, 12);
    assert_eq!(world.vehicles.len(), 1);
    assert_eq!(world.vehicles[0].kind, VehicleKind::ChestMinecart);
    assert_eq!(
        world.vehicles[0].inventory[0].as_ref().map(|s| (s.item_id, s.count)),
        Some((266, 5))
    );
    assert_eq!(world.armor_stands.len(), 1);
    assert_eq!(world.ender_crystals.len(), 1);
    assert!(villager.entity_id >= MCA_ENTITY_ID_BASE);
    assert!(world.max_loaded_entity_id() < MCA_ENTITY_ID_BASE);

    // Verify stream_pending_chunks sent S21 ChunkData followed by S33 + S35 (actions 1, 4, 5, 6) & S0F!
    let mut saw_chunk = false;
    let mut saw_sign = false;
    let mut saw_spawner_s35 = false;
    let mut saw_skull_s35 = false;
    let mut saw_pot_s35 = false;
    let mut saw_banner_s35 = false;
    let mut saw_villager_spawn = false;
    while let Ok(WriterCmd::Send(wp)) = rx.try_recv() {
        if wp.id == 0x21 || wp.id == 0x26 {
            saw_chunk = true;
            continue;
        }
        if let Ok(pkt) = ServerPacket::decode(wp.id, &wp.payload) {
            match pkt {
                ServerPacket::UpdateSign { pos, lines_json }
                    if pos == sign_pos && lines_json[0].contains("MCA_SIGN") =>
                {
                    assert!(saw_chunk, "S33 must arrive after S21 ChunkData");
                    saw_sign = true;
                }
                ServerPacket::UpdateTileEntity {
                    pos,
                    action: 1,
                    nbt: Some(n),
                } if pos == spawner_pos && n.get_string("EntityId") == Some("Blaze") => {
                    assert!(saw_chunk);
                    saw_spawner_s35 = true;
                }
                ServerPacket::UpdateTileEntity {
                    pos,
                    action: 4,
                    nbt: Some(n),
                } if pos == skull_pos
                    && n.get_byte("SkullType") == Some(3)
                    && n.get_byte("Rot") == Some(12) =>
                {
                    assert!(saw_chunk);
                    saw_skull_s35 = true;
                }
                ServerPacket::UpdateTileEntity {
                    pos,
                    action: 5,
                    nbt: Some(n),
                } if pos == pot_pos
                    && n.get_int("Item") == Some(38)
                    && n.get_int("Data") == Some(4) =>
                {
                    assert!(saw_chunk);
                    saw_pot_s35 = true;
                }
                ServerPacket::UpdateTileEntity {
                    pos,
                    action: 6,
                    nbt: Some(n),
                } if pos == banner_pos && n.get_int("Base") == Some(14) => {
                    assert!(saw_chunk);
                    saw_banner_s35 = true;
                }
                ServerPacket::SpawnMob { mob_type: 120, .. } => {
                    saw_villager_spawn = true;
                }
                _ => {}
            }
        }
    }
    assert!(saw_chunk, "stream_pending_chunks must send S21 ChunkData");
    assert!(saw_sign, "stream_pending_chunks must send S33 UpdateSign");
    assert!(saw_spawner_s35, "stream_pending_chunks must send S35 MobSpawner (action 1)");
    assert!(saw_skull_s35, "stream_pending_chunks must send S35 Skull (action 4)");
    assert!(saw_pot_s35, "stream_pending_chunks must send S35 FlowerPot (action 5)");
    assert!(saw_banner_s35, "stream_pending_chunks must send S35 Banner (action 6)");
    assert!(saw_villager_spawn, "stream_pending_chunks must sync imported .mca Villager");

    // Mark chunk dirty and save -> verify preserved TileEntities written back to .mca (NOT Pig/0 defaults!)
    world.dirty_chunks.insert((0, cp.x, cp.z));
    save_world_state(&mut world, &players, None);

    let (_, saved_tes, saved_ents, _) =
        load_chunk_from_save_dir_in_dim(&tmp_dir, 0, cp.x, cp.z).expect("saved chunk");
    let saved_sp = saved_tes
        .iter()
        .find(|t| t.get_string("id") == Some("MobSpawner"))
        .expect("MobSpawner in saved .mca");
    assert_eq!(saved_sp.get_string("EntityId"), Some("Blaze"));
    assert_eq!(saved_sp.get_short("MinSpawnDelay"), Some(120));
    let saved_ban = saved_tes
        .iter()
        .find(|t| t.get_string("id") == Some("Banner"))
        .expect("Banner in saved .mca");
    assert_eq!(saved_ban.get_int("Base"), Some(14));
    assert_eq!(saved_ban.get_list("Patterns").map(|l| l.len()), Some(1));
    let saved_sk = saved_tes
        .iter()
        .find(|t| t.get_string("id") == Some("Skull"))
        .expect("Skull in saved .mca");
    assert_eq!(saved_sk.get_byte("SkullType"), Some(3));
    assert_eq!(saved_sk.get_byte("Rot"), Some(12));
    assert_eq!(saved_sk.get_string("ExtraType"), Some("Notch"));
    assert!(
        saved_ents.iter().any(|e| e.get_string("id") == Some("Villager")
            && e.get_int("Profession") == Some(3)),
        "Saved .mca Level.Entities must preserve Villager with Profession=3"
    );

    // Session 2: reload with BOTH world_state.dat & .mca -> verify ZERO entity duplication!
    let mut reloaded = ServerWorld::new(
        IntegratedServerConfig {
            world_name: "McaAgent8".to_string(),
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(tmp_dir.clone()),
    );
    let _ = reloaded.get_or_generate_chunk_in_dim(0, cp.x, cp.z);
    assert_eq!(
        reloaded.mobs.len(),
        2,
        "Reloading chunk with both world_state.dat and .mca must NOT duplicate mobs"
    );
    assert_eq!(
        reloaded.ender_crystals.len(),
        1,
        "Reloading chunk with both world_state.dat and .mca must NOT duplicate EnderCrystals"
    );
    assert_eq!(
        reloaded.mob_spawners.get(&(0, spawner_pos)).map(|s| s.entity_id.as_str()),
        Some("Blaze")
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn pass23_storage_level_old_fallback_session_lock_riding_jockey_and_idcounts_1to1() {
    use valkyria_region::anvil_writer::{
        check_session_lock, save_level_dat_with_patch,
    };

    let dir = std::env::temp_dir().join(format!(
        "valkyria_pass23_storage_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();

    // 1. Write a vanilla Creative level.dat WITHOUT `allowCommands`, rotate to level.dat_old,
    //    then corrupt primary level.dat -> ServerWorld must recover from level.dat_old,
    //    default allow_cheats = true (Creative), and write session.lock (`SaveHandler.java:38-110`).
    let lvl = valkyria_region::LevelDat {
        level_name: "RecoveredFlat".into(),
        seed: 12345,
        spawn_x: 8,
        spawn_y: 4,
        spawn_z: -8,
        game_type: 1, // Creative
        day_time: 6000,
    };
    save_level_dat_with_patch(&dir.join("level.dat"), &lvl, None, None, None, |d| {
        d.remove("allowCommands");
        d.set_string("generatorName", "flat");
        d.set_int("generatorVersion", 0);
    })
    .unwrap();
    std::fs::rename(dir.join("level.dat"), dir.join("level.dat_old")).unwrap();
    std::fs::write(dir.join("level.dat"), b"corrupted").unwrap();

    // Seed data/idcounts.dat with an extra non-"map" counter ("villages") to verify preservation.
    let mut idc = NbtCompound::new();
    idc.set_short("villages", 7);
    idc.set_short("map", 2);
    let mut idc_bytes = Vec::new();
    valkyria_nbt::write_root_nbt(&mut idc_bytes, &idc).unwrap();
    std::fs::write(dir.join("data").join("idcounts.dat"), &idc_bytes).unwrap();

    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: false,
            gamemode: 0,
            allow_cheats: false,
            ..IntegratedServerConfig::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(dir.clone()),
    );
    assert_eq!(world.config.world_name, "RecoveredFlat");
    assert!(world.config.superflat, "Must recover flat generatorName from level.dat_old");
    assert!(world.config.allow_cheats, "Missing allowCommands in Creative level.dat must default to true");
    assert!(dir.join("session.lock").is_file(), "Opening save dir must create session.lock");
    let lock_bytes = std::fs::read(dir.join("session.lock")).unwrap();
    assert_eq!(lock_bytes.len(), 8);
    let lock_ts = i64::from_be_bytes(lock_bytes.try_into().unwrap());
    assert!(check_session_lock(&dir, lock_ts).unwrap());
    assert_eq!(world.next_map_id, 3);

    // 2. Spider Jockey (Skeleton riding Spider) `.mca` serialization + import round-trip!
    let empty_players = HashMap::new();
    let mut next_eid = 7001i32;
    let skel_eid = spawn_server_mob_in_dim(51, 0, 5.5, 4.9, 5.5, &mut world, &empty_players, &mut next_eid).unwrap();
    let spider_eid = spawn_server_mob_in_dim(52, 0, 5.5, 4.0, 5.5, &mut world, &empty_players, &mut next_eid).unwrap();
    for m in &mut world.mobs {
        if m.entity_id == skel_eid || m.entity_id == spider_eid {
            m.persistent = true;
        }
    }
    world.mob_extra.entry(skel_eid).or_default().riding_mob_id = Some(spider_eid);

    let mut chunk_set = HashSet::new();
    chunk_set.insert(ChunkPos::new(0, 0));
    let ents_map = collect_chunk_entities(0, &chunk_set, &world);
    let ents = ents_map.get(&ChunkPos::new(0, 0)).expect("chunk entities");
    assert_eq!(
        ents.len(),
        1,
        "Ridden Spider must be embedded in Skeleton.Riding, not duplicated top-level"
    );
    assert_eq!(ents[0].get_string("id"), Some("Skeleton"));
    assert_eq!(
        ents[0].get_compound("Riding").and_then(|r| r.get_string("id")),
        Some("Spider")
    );

    // Re-import the serialized Spider Jockey into a fresh world and verify riding_mob_id!
    let mut world2 = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..IntegratedServerConfig::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    world2.import_mca_entities(0, 0, 0, ents);
    let loaded_skel = world2.mobs.iter().find(|m| m.mob_type == 51).expect("Skeleton loaded");
    let loaded_spider = world2.mobs.iter().find(|m| m.mob_type == 52).expect("Spider loaded");
    assert_eq!(
        world2.mob_extra.get(&loaded_skel.entity_id).and_then(|e| e.riding_mob_id),
        Some(loaded_spider.entity_id),
        "import_mca_entities must link mob-on-mob Riding chains (AnvilChunkLoader.java:333-341)"
    );

    // 3. save_world_state writes generatorVersion = 0 for "flat" in ONE atomic pass
    //    and save_world_maps preserves non-"map" keys ("villages") in data/idcounts.dat!
    let m_id = world.allocate_map_id();
    world.maps.insert(m_id, ServerMapData::new_centered(0.0, 0.0, 0, 0));
    let empty_players = HashMap::new();
    save_world_state(&mut world, &empty_players, None);
    let saved_lvl = valkyria_nbt::read_gzip_nbt(BufReader::new(
        std::fs::File::open(dir.join("level.dat")).unwrap(),
    ))
    .unwrap();
    let data = saved_lvl.get_compound("Data").unwrap();
    assert_eq!(data.get_string("generatorName"), Some("flat"));
    assert_eq!(data.get_int("generatorVersion"), Some(0));

    let saved_idc = valkyria_nbt::read_root_nbt(&mut BufReader::new(
        std::fs::File::open(dir.join("data").join("idcounts.dat")).unwrap(),
    ))
    .unwrap();
    assert_eq!(saved_idc.get_short("villages"), Some(7), "idcounts.dat must preserve other keys");
    assert_eq!(saved_idc.get_short("map"), Some(3));

    let _ = std::fs::remove_dir_all(&dir);
}
