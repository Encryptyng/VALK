use super::*;

#[test]
fn wave6_rare_items_firework_nametag_empty_map_armor_stand_and_natural_spawner() {
    let cfg = IntegratedServerConfig {
        world_name: "Wave 6 Rare Items".to_string(),
        seed: 707070,
        gamemode: 1,
        difficulty: 2,
        view_distance: 2,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg.clone()).unwrap();
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Tinkerer").unwrap();
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08");

    // 1. Firework Rocket (401): spawns S0E(76), ascends 25 ticks, explodes with S19(17), S2A(3), fireworks.blast!
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(401, 2, 0)),
        })
        .unwrap();
    client.send(ClientPacket::HeldItemChange(0)).unwrap();
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(1, 3, 0),
            face: 1,
            held_item: Some(ItemStack::new(401, 2, 0)),
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();

    let firework_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnObject { obj_type: 76, .. })
    })
    .expect("Firework Rocket S0E(76) spawned")
    {
        ServerPacket::SpawnObject { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };

    let mut saw_fw_status = false;
    let mut saw_fw_sparks = false;
    let mut saw_fw_blast = false;
    let mut saw_fw_destroy = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline
        && !(saw_fw_status && saw_fw_sparks && saw_fw_destroy)
    {
        if let Some(pkt) = client.try_recv() {
            match pkt {
                ServerPacket::EntityStatus {
                    entity_id,
                    status: 17,
                } if entity_id == firework_eid => {
                    saw_fw_status = true;
                }
                ServerPacket::Particles { particle_id: 3, .. } => {
                    saw_fw_sparks = true;
                }
                ServerPacket::SoundEffect { sound_name, .. }
                    if sound_name == "fireworks.blast" =>
                {
                    saw_fw_blast = true;
                }
                ServerPacket::DestroyEntities(ids) if ids.contains(&firework_eid) => {
                    saw_fw_destroy = true;
                }
                _ => {}
            }
        }
    }
    assert!(saw_fw_status, "Firework must emit S19 status=17 after 25 ticks");
    assert!(saw_fw_sparks, "Firework must emit S2A id=3 fireworksSpark particles");
    assert!(
        !saw_fw_blast,
        "Vanilla 1.8.9 server must NOT emit client-only fireworks.blast via S29"
    );
    assert!(saw_fw_destroy, "Firework entity must be destroyed after exploding");

    // 2. Empty Map (395): replaces with Filled Map (358:0) and sends S34PacketMaps (128x128)!
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 37,
            item: Some(ItemStack::new(395, 1, 0)),
        })
        .unwrap();
    client.send(ClientPacket::HeldItemChange(1)).unwrap();
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-1, -1, -1),
            face: -1,
            held_item: Some(ItemStack::new(395, 1, 0)),
            cursor_x: 0,
            cursor_y: 0,
            cursor_z: 0,
        })
        .unwrap();

    let mut got_filled_map = false;
    let mut got_map_data = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !(got_filled_map && got_map_data) {
        if let Some(pkt) = client.try_recv() {
            match pkt {
                ServerPacket::SetSlot {
                    window_id: 0,
                    slot: 37,
                    item: Some(st),
                } if st.item_id == 358 && st.damage == 0 => {
                    got_filled_map = true;
                }
                ServerPacket::MapData {
                    map_id: 0,
                    scale: 0,
                    raw_tail,
                } if raw_tail.len() >= 16_384 => {
                    got_map_data = true;
                }
                _ => {}
            }
        }
    }
    assert!(got_filled_map, "Empty Map must turn into Filled Map (358:0)");
    assert!(got_map_data, "Empty Map must send S34PacketMaps with 128x128 color data");

    // 3. Name Tag (421), Armor Stand (416), and Carrot on a Stick (398) in Survival!
    let mut name_tag = ItemStack::new(421, 1, 0);
    let mut display = NbtCompound::new();
    display.set_string("Name", "Dinnerbone");
    let mut tag_nbt = NbtCompound::new();
    tag_nbt.set_compound("display", display);
    name_tag.nbt = Some(tag_nbt);

    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 38,
            item: Some(name_tag),
        })
        .unwrap();
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 39,
            item: Some(ItemStack::new(416, 2, 0)),
        })
        .unwrap();
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 40,
            item: Some(ItemStack::new(329, 1, 0)), // Saddle
        })
        .unwrap();
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 41,
            item: Some(ItemStack::new(398, 1, 0)), // Carrot on a Stick
        })
        .unwrap();

    // Summon Pig (90) right next to player before switching to survival.
    client
        .send(ClientPacket::ChatMessage("/summon Pig 1 4 1".to_string()))
        .unwrap();
    let pig_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { mob_type: 90, .. })
    })
    .expect("pig spawned")
    {
        ServerPacket::SpawnMob { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };

    client
        .send(ClientPacket::ChatMessage("/gamemode 0".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::ChangeGameState { reason: 3, value } if (*value - 0.0).abs() < 0.01)
    })
    .expect("survival mode");

    // 3a. Name Tag (slot 2 -> 38) right-click on Pig -> S1C index 2 ("Dinnerbone") & index 3 (0 = always_show false per ItemNameTag.java:19), tag consumed!
    client.send(ClientPacket::HeldItemChange(2)).unwrap();
    client
        .send(ClientPacket::UseEntity {
            target_id: pig_eid,
            action: 0,
        })
        .unwrap();
    let mut saw_name_meta = false;
    let mut tag_consumed = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !(saw_name_meta && tag_consumed) {
        if let Some(pkt) = client.try_recv() {
            match pkt {
                ServerPacket::EntityMetadata { entity_id, entries }
                    if entity_id == pig_eid =>
                {
                    let has_name = entries.iter().any(|e| {
                        e.index == 2
                            && matches!(&e.value, valkyria_protocol::EntityMetadataValue::String(s) if s == "Dinnerbone")
                    });
                    let has_vis = entries.iter().any(|e| {
                        e.index == 3 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(0))
                    });
                    if has_name && has_vis {
                        saw_name_meta = true;
                    }
                }
                ServerPacket::SetSlot {
                    window_id: 0,
                    slot: 38,
                    item: None,
                } => {
                    tag_consumed = true;
                }
                _ => {}
            }
        }
    }
    assert!(saw_name_meta, "Name Tag must broadcast S1C index 2 (Name) & 3 (Visible=0)");
    assert!(tag_consumed, "Name Tag must be consumed in survival");

    // 3b. Armor Stand (slot 3 -> 39) right-click on block -> S0E(78) spawned & 1 consumed!
    client.send(ClientPacket::HeldItemChange(3)).unwrap();
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(2, 3, 0),
            face: 1,
            held_item: Some(ItemStack::new(416, 2, 0)),
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();
    let mut saw_armor_stand = false;
    let mut stand_consumed = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !(saw_armor_stand && stand_consumed) {
        if let Some(pkt) = client.try_recv() {
            match pkt {
                ServerPacket::SpawnObject { obj_type: 78, .. } => {
                    saw_armor_stand = true;
                }
                ServerPacket::SetSlot {
                    window_id: 0,
                    slot: 39,
                    item: Some(st),
                } if st.item_id == 416 && st.count == 1 => {
                    stand_consumed = true;
                }
                _ => {}
            }
        }
    }
    assert!(saw_armor_stand, "Armor Stand must spawn S0E type=78");
    assert!(stand_consumed, "Armor Stand placement must consume 1 in survival");

    // 3c. Saddle Pig (slot 4 -> 40), mount Pig, then Carrot on a Stick (slot 5 -> 41) boost + damage by 1!
    client.send(ClientPacket::HeldItemChange(4)).unwrap();
    client
        .send(ClientPacket::UseEntity {
            target_id: pig_eid,
            action: 0,
        })
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { window_id: 0, slot: 40, item: None })
    })
    .expect("pig saddled");

    // Mount saddled Pig
    client
        .send(ClientPacket::UseEntity {
            target_id: pig_eid,
            action: 0,
        })
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::EntityAttach { vehicle_id, leash: false, .. } if *vehicle_id == pig_eid)
    })
    .expect("mounted saddled pig");

    // Right-click Carrot on a Stick (398) -> boosts Pig velocity & damages rod by 1!
    client.send(ClientPacket::HeldItemChange(5)).unwrap();
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-1, -1, -1),
            face: -1,
            held_item: Some(ItemStack::new(398, 1, 0)),
            cursor_x: 0,
            cursor_y: 0,
            cursor_z: 0,
        })
        .unwrap();
    let mut saw_pig_boost = false;
    let mut saw_rod_damaged = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !(saw_pig_boost && saw_rod_damaged) {
        if let Some(pkt) = client.try_recv() {
            match pkt {
                ServerPacket::EntityVelocity {
                    entity_id,
                    vx,
                    vz,
                    ..
                } if entity_id == pig_eid && (vx != 0 || vz != 0) => {
                    saw_pig_boost = true;
                }
                ServerPacket::SetSlot {
                    window_id: 0,
                    slot: 41,
                    item: Some(st),
                } if st.item_id == 398 && st.damage == 7 => {
                    saw_rod_damaged = true;
                }
                _ => {}
            }
        }
    }
    assert!(saw_pig_boost, "Carrot on a Stick must boost ridden Pig speed");
    assert!(saw_rod_damaged, "Carrot on a Stick boost must damage rod by 1");

    drop(client);
    handle.shutdown();

    // 4. Natural Mob Spawner (`pick_natural_spawns` + `should_despawn`) & Upgraded `loot_tables`!
    let mut world = ServerWorld::new(cfg, Arc::new(SuperflatChunkProvider), None);
    for cx in -5..=5 {
        for cz in -5..=5 {
            let _ = world.get_or_generate_chunk(cx, cz);
        }
    }
    let (tx, rx) = mpsc::channel::<WriterCmd>();
    let mut players_map: HashMap<u64, ConnectedPlayer> = HashMap::new();
    players_map.insert(
        1,
        ConnectedPlayer {
            conn_id: 1,
            entity_id: 1,
            username: "SpawnerTest".to_string(),
            uuid_str: "00000000-0000-0000-0000-000000000001".to_string(),
            uuid_bytes: [0u8; 16],
            tx,
            gamemode: 0,
            dimension: 0,
            portal_cooldown: 0,
            riding_entity_id: None,
            x: 0.5,
            y: 4.0,
            z: 0.5,
            yaw: 0.0,
            pitch: 0.0,
            on_ground: true,
            is_flying: false,
            is_sneaking: false,
            is_sprinting: false,
            sleeping: false,
            sleep_timer: 0,
            sleep_bed_pos: None,
            last_xp_sound_tick: -100,
            health: 20.0,
            food: 20,
            saturation: 5.0,
            fall_distance: 0.0,
            air_ticks: 300,
            fire_ticks: 0,
            hurt_resistant_ticks: 0,
            food_exhaustion: 0.0,
            food_tick_timer: 0,
            xp_level: 0,
            xp_total: 0,
            xp_bar: 0.0,
            score: 0,
            fly_speed: 0.05,
            walk_speed: 0.1,
            spawn_point: None,
            spawn_forced: false,
            enchant_xp_seed: world.rng.next_int(i32::MAX as u32) as i32,
            effects: HashMap::new(),
            is_dead: false,
            held_slot: 0,
            inventory: vec![None; PLAYER_INVENTORY_SLOTS],
            cursor: None,
            drag_mode: None,
            drag_slots: Vec::new(),
            open_window: None,
            counted_as_chest_viewer: false,
            next_window_id: 1,
            ender_chest: vec![None; 27],
            item_use_start_tick: None,
            view_distance: 4,
            last_chunk: ChunkPos::new(0, 0),
            loaded_chunks: HashSet::new(),
            pending_chunks: VecDeque::new(),
            ping_ms: 0,
            last_keep_alive_id: 0,
            last_keep_alive_sent: Instant::now(),
            last_rx_tick: 0,
            last_keep_alive_ack_tick: 0,
            keep_alive_pending: false,
            chat_mode: 0,
            skin_parts: 0x7F,
            blocks_broken: 0,
            blocks_placed: 0,
            walk_cm: 0,
            ticks_played: 0,
            stats_mine_block: HashMap::new(),
            stats_use_item: HashMap::new(),
            stats_craft_item: HashMap::new(),
            stats_break_item: HashMap::new(),
            stats_kill_entity: HashMap::new(),
            stats_killed_by: HashMap::new(),
            stats_general: HashMap::new(),
            achievements: HashMap::new(),
        },
    );
    let mut next_eid = 100i32;

    // Spawn one far non-persistent Zombie (>128 blocks -> must despawn) and one far persistent Zombie (must stay!).
    let far_temp =
        spawn_server_mob(54, 150.5, 4.0, 0.5, &mut world, &players_map, &mut next_eid).unwrap();
    let far_named =
        spawn_server_mob(54, 155.5, 4.0, 0.5, &mut world, &players_map, &mut next_eid).unwrap();
    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == far_named) {
        m.custom_name = Some("Keeper".to_string());
        m.persistent = true;
    }
    // Drain setup packets.
    while rx.try_recv().is_ok() {}

    // Trigger per-tick despawner (`tick_mobs`) and 400-tick natural passive spawner (`tick_mob_spawning`) during daytime over superflat grass!
    world.time_of_day = 6_000;
    world.world_age = 400;
    tick_mobs(&mut world, &mut players_map, &mut next_eid);
    tick_mob_spawning(&mut world, &players_map, &mut next_eid);

    assert!(
        !world.mobs.iter().any(|m| m.entity_id == far_temp),
        "Non-persistent mob > 128 blocks away must despawn via should_despawn"
    );
    assert!(
        world.mobs.iter().any(|m| m.entity_id == far_named),
        "Persistent named mob > 128 blocks away must NEVER despawn"
    );
    let spawned_natural = world
        .mobs
        .iter()
        .any(|m| m.entity_id != far_named && mob_category(m.mob_type) == valkyria_world::wave6_mechanics::MobCategory::Passive);
    assert!(
        spawned_natural,
        "tick_mob_spawning must spawn natural passive mobs on grass around player"
    );
    let mut saw_s0f = false;
    while let Ok(cmd) = rx.try_recv() {
        if let WriterCmd::Send(pkt) = cmd
            && pkt.id == 0x0F
        {
            saw_s0f = true;
        }
    }
    assert!(saw_s0f, "Natural spawner must broadcast S0F SpawnMob packets");

    // Verify upgraded structure chest loot uses `valkyria_world::loot_tables::generate_chest_loot`!
    let nether_chest = BlockPos::new(10, 50, 10);
    populate_structure_chest_loot(-1, nether_chest, &mut world);
    let nether_inv = world.tile_inventories.get(&(-1, nether_chest)).unwrap();
    let nether_items: Vec<&ItemStack> = nether_inv.iter().flatten().collect();
    assert!((2..=5).contains(&nether_items.len()), "NetherFortress table produces 2..=5 rolls");

    let surface_chest = BlockPos::new(10, 64, 10);
    populate_structure_chest_loot(0, surface_chest, &mut world);
    let surface_inv = world.tile_inventories.get(&(0, surface_chest)).unwrap();
    assert!(
        surface_inv.iter().flatten().count() >= 2,
        "Surface VillageBlacksmith/DesertTemple chest must populate loot"
    );
}

#[test]
fn pass29_items_pearl_unbreakable_bottle_lilypad_armorstand_spawnegg_carrot_blockentitytag_parity()
{
    let mut cfg = IntegratedServerConfig::default();
    cfg.allow_cheats = true;
    cfg.superflat = true;
    let provider: Arc<dyn ChunkProvider> = Arc::new(SuperflatChunkProvider);
    let mut world = ServerWorld::new(cfg, provider, None);
    let _ = world.get_or_generate_chunk(0, 0);
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 100, "Alice", 0, 8.5, 4.0, 8.5);
    players.insert(1, p1);
    let mut next_eid = 1000i32;

    // 1. ItemEnderPearl rejected in Creative (gamemode == 1), allowed & consumed in Adventure (gamemode == 2).
    players.get_mut(&1).unwrap().gamemode = 1;
    let pearl = ItemStack::new(368, 4, 0);
    players.get_mut(&1).unwrap().inventory[36] = Some(pearl.clone());
    handle_use_item_in_air(1, 36, &pearl, &mut world, &mut players, &mut next_eid);
    assert!(
        world.projectiles.is_empty(),
        "Creative player must NOT be able to throw Ender Pearls (ItemEnderPearl.java:17-19)"
    );
    players.get_mut(&1).unwrap().gamemode = 2;
    handle_use_item_in_air(1, 36, &pearl, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.projectiles.len(), 1);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.count),
        Some(3),
        "Adventure mode must consume thrown Ender Pearl (!isCreativeMode)"
    );
    assert_eq!(players[&1].stats_use_item.get(&368), Some(&1));

    // 2. Unbreakable: 1b protects held tools, armor (normal + anvil), and Carrot on a Stick.
    players.get_mut(&1).unwrap().gamemode = 0;
    let mut unb_nbt = NbtCompound::new();
    unb_nbt.set_byte("Unbreakable", 1);
    let mut unb_pick = ItemStack::new(278, 1, 0);
    unb_pick.nbt = Some(unb_nbt.clone());
    players.get_mut(&1).unwrap().inventory[36] = Some(unb_pick);
    damage_held_tool_in_survival(1, 10, &mut world, &mut players);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.damage),
        Some(0),
        "Unbreakable:1b tool must take zero durability loss (ItemStack.java:160)"
    );
    let mut unb_helm = ItemStack::new(310, 1, 0);
    unb_helm.nbt = Some(unb_nbt.clone());
    players.get_mut(&1).unwrap().inventory[5] = Some(unb_helm);
    damage_player_ex(
        1,
        8.0,
        DamageSourceKind::Melee,
        "was squashed by a falling anvil",
        false,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        players[&1].inventory[5].as_ref().map(|s| s.damage),
        Some(0),
        "Unbreakable:1b helmet must take zero durability loss from anvil/melee"
    );
    players.get_mut(&1).unwrap().health = 20.0;
    players.get_mut(&1).unwrap().hurt_resistant_ticks = 0;

    // 3. Adventure mode replace_held_item_in_survival replaces item instead of giving infinite items.
    players.get_mut(&1).unwrap().gamemode = 2;
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(335, 1, 0));
    replace_held_item_in_survival(
        1,
        36,
        ItemStack::new(325, 1, 0),
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.item_id),
        Some(325),
        "Adventure mode must replace Milk Bucket with Empty Bucket"
    );
    players.get_mut(&1).unwrap().gamemode = 0;

    // 4. Glass Bottle (374) & Lily Pad (111) air raycasts + Empty Bucket (325) wall occlusion.
    let water_pos = BlockPos::new(8, 4, 10);
    world.set_block(water_pos, 9 << 4);
    world.set_block(BlockPos::new(8, 5, 10), 0);
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 8.5;
        p.y = 4.0;
        p.z = 8.5;
        p.yaw = 0.0; // +Z
        p.pitch = 30.0; // down toward (8, 4, 10)
        p.inventory[36] = Some(ItemStack::new(374, 2, 0));
    }
    handle_use_item_in_air(
        1,
        36,
        &ItemStack::new(374, 2, 0),
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| (s.item_id, s.count)),
        Some((374, 1)),
        "Stacked Glass Bottles must decrement to 1 and add Water Bottle to inventory"
    );
    assert!(
        players[&1]
            .inventory
            .iter()
            .any(|s| s.as_ref().is_some_and(|st| st.item_id == 373 && st.damage == 0)),
        "Filling Glass Bottle on Water must grant Water Bottle (373:0)"
    );
    assert_eq!(
        world.get_block(water_pos) >> 4,
        9,
        "Glass Bottle must NOT consume the Water block (ItemGlassBottle.java:32)"
    );
    assert_eq!(players[&1].stats_use_item.get(&374), Some(&1));

    // Lily Pad air raycast places on top of Water source
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(111, 2, 0));
    handle_use_item_in_air(
        1,
        36,
        &ItemStack::new(111, 2, 0),
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.get_block(BlockPos::new(8, 5, 10)) >> 4,
        111,
        "Lily Pad air raycast on Water source must place Lily Pad above water (ItemLilyPad.java:36-44)"
    );
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| s.count), Some(1));
    assert_eq!(players[&1].stats_use_item.get(&111), Some(&1));

    // Placing the lily pad wakes the water without draining its source level.
    assert_eq!(world.get_block(water_pos), 8 << 4);
    // Empty Bucket raycast stops at solid Stone wall in front of Water
    world.set_block(BlockPos::new(8, 5, 10), 0);
    world.set_block(BlockPos::new(8, 5, 9), 1 << 4);
    world.set_block(BlockPos::new(8, 4, 9), 1 << 4);
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(325, 1, 0));
    handle_use_item_in_air(
        1,
        36,
        &ItemStack::new(325, 1, 0),
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.item_id),
        Some(325),
        "Empty Bucket must NOT scoop Water through a solid Stone wall"
    );
    assert_eq!(world.get_block(water_pos), 8 << 4);
    world.set_block(BlockPos::new(8, 5, 9), 0);
    world.set_block(BlockPos::new(8, 4, 9), 0);

    // 5. Armor Stand (416): DOWN rejected, entity overlap rejected, tall grass cleared, 45° yaw snap, EntityTag merged.
    let as_base = BlockPos::new(12, 3, 8);
    let as_pos = BlockPos::new(12, 4, 8);
    world.set_block(as_base, 1 << 4);
    world.set_block(as_pos, (31 << 4) | 1); // Tall grass (replaceable)
    world.set_block(BlockPos::new(12, 5, 8), 0);
    let mut etag = NbtCompound::new();
    etag.set_byte("Small", 1);
    etag.set_byte("ShowArms", 1);
    etag.set_byte("NoBasePlate", 1);
    let mut as_nbt = NbtCompound::new();
    as_nbt.set_compound("EntityTag", etag);
    let mut as_item = ItemStack::new(416, 2, 0);
    as_item.nbt = Some(as_nbt);
    players.get_mut(&1).unwrap().inventory[36] = Some(as_item.clone());
    players.get_mut(&1).unwrap().yaw = 20.0;
    // DOWN (face 0) rejected
    handle_block_placement(
        1,
        BlockPos::new(12, 6, 8),
        0,
        Some(as_item.clone()),
        8,
        0,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert!(world.armor_stands.is_empty(), "ArmorStand must reject face == 0 (DOWN)");
    // Valid UP placement on base clears tall grass and merges EntityTag
    handle_block_placement(
        1,
        as_base,
        1,
        Some(as_item.clone()),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(world.armor_stands.len(), 1);
    assert_eq!(world.get_block(as_pos) >> 4, 0, "ArmorStand placement must clear replaceable tall grass");
    let stand = &world.armor_stands[0];
    assert!(stand.small && stand.show_arms && stand.no_base_plate, "ArmorStand must apply EntityTag NBT");
    assert!(
        (stand.yaw % 45.0).abs() < 1e-4,
        "ArmorStand yaw must snap to nearest 45 degrees (got {})",
        stand.yaw
    );
    assert_eq!(players[&1].stats_use_item.get(&416), Some(&1));

    // Second ArmorStand at the exact same spot rejected by entity-overlap check!
    handle_block_placement(
        1,
        as_base,
        1,
        Some(as_item.clone()),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.armor_stands.len(),
        1,
        "ArmorStand placement must reject when another entity overlaps its 1x2x1 box"
    );

    // 6. Spawn Egg (383): Mob Spawner entity swap, Fence top +0.5 Y offset, custom name copy, and water raycast.
    let sp_pos = BlockPos::new(10, 4, 8);
    world.set_block(sp_pos, 52 << 4);
    world.set_block(BlockPos::new(10, 5, 8), 1 << 4); // Solid above spawner — must NOT block spawner swap!
    let mut egg_nbt = NbtCompound::new();
    let mut disp = NbtCompound::new();
    disp.set_string("Name", "Boomy");
    egg_nbt.set_compound("display", disp);
    let mut creeper_egg = ItemStack::new(383, 3, 50);
    creeper_egg.nbt = Some(egg_nbt);
    players.get_mut(&1).unwrap().inventory[36] = Some(creeper_egg.clone());
    handle_block_placement(
        1,
        sp_pos,
        1,
        Some(creeper_egg.clone()),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.mob_spawners.get(&(0, sp_pos)).map(|s| s.entity_id.as_str()),
        Some("Creeper"),
        "Right-clicking Mob Spawner with Creeper Spawn Egg must change spawner EntityId to Creeper"
    );
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| s.count), Some(2));

    // Top of Fence -> y + 0.5 + custom_name copied
    let fence_pos = BlockPos::new(6, 4, 8);
    world.set_block(fence_pos, 85 << 4);
    world.set_block(BlockPos::new(6, 5, 8), 0);
    handle_block_placement(
        1,
        fence_pos,
        1,
        Some(creeper_egg.clone()),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    let fence_mob = world.mobs.last().expect("spawned fence creeper");
    assert!(
        (fence_mob.y - 5.5).abs() < 1e-6,
        "Spawn Egg on top of Fence must add +0.5 Y offset (got {})",
        fence_mob.y
    );
    assert_eq!(fence_mob.custom_name.as_deref(), Some("Boomy"));

    // Spawn Egg air raycast on Water spawns mob in liquid
    players.get_mut(&1).unwrap().yaw = 0.0;
    players.get_mut(&1).unwrap().pitch = 30.0;
    let mobs_before = world.mobs.len();
    handle_use_item_in_air(1, 36, &creeper_egg, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mobs.len(),
        mobs_before + 1,
        "Spawn Egg air raycast onto Water must spawn mob on liquid surface (ItemMonsterPlacer.java:86-123)"
    );
    assert_eq!(world.mobs.last().unwrap().custom_name.as_deref(), Some("Boomy"));

    // 7. Renamed Minecart preserves custom_name; Boat block-click adjusts snow layer & 90° yaw.
    let rail_pos = BlockPos::new(9, 4, 7);
    world.set_block(rail_pos, 66 << 4);
    let mut cart_nbt = NbtCompound::new();
    let mut cdisp = NbtCompound::new();
    cdisp.set_string("Name", "Express");
    cart_nbt.set_compound("display", cdisp);
    let mut named_cart = ItemStack::new(328, 1, 0);
    named_cart.nbt = Some(cart_nbt);
    players.get_mut(&1).unwrap().inventory[36] = Some(named_cart.clone());
    handle_block_placement(
        1,
        rail_pos,
        1,
        Some(named_cart.clone()),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    let cart_eid = world.vehicles.last().expect("minecart").entity_id;
    assert_eq!(
        world.vehicle_extra.get(&cart_eid).and_then(|v| v.custom_name.as_deref()),
        Some("Express"),
        "Renamed Minecart item must set vehicle custom_name (ItemMinecart.java:94-96)"
    );

    let snow_pos = BlockPos::new(13, 4, 12);
    world.set_block(snow_pos, 78 << 4);
    world.set_block(BlockPos::new(13, 5, 12), 0);
    let boat_item = ItemStack::new(333, 1, 0);
    players.get_mut(&1).unwrap().inventory[36] = Some(boat_item.clone());
    players.get_mut(&1).unwrap().yaw = 35.0;
    handle_block_placement(
        1,
        snow_pos,
        1,
        Some(boat_item.clone()),
        8,
        2,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    let boat = world.vehicles.last().expect("boat");
    assert!(
        (boat.y - 4.0).abs() < 1e-6 && (boat.yaw % 90.0).abs() < 1e-4,
        "Boat placed on snow layer must apply Y-1 adjustment and 90° yaw snap (got y={}, yaw={})",
        boat.y,
        boat.yaw
    );

    // 8. Carrot on a Stick (398): requires `max_dur - damage >= 7` before boosting & respects Unbreakable.
    let pig_eid = spawn_server_mob_in_dim(90, 0, 8.5, 4.0, 8.5, &mut world, &players, &mut next_eid).unwrap();
    players.get_mut(&1).unwrap().riding_entity_id = Some(pig_eid);
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(398, 1, 19)); // 25 - 19 = 6 < 7
    assert!(
        !handle_carrot_on_a_stick_boost(1, 36, &mut world, &mut players),
        "Carrot on a Stick with < 7 remaining durability must NOT boost (ItemCarrotOnAStick.java:21)"
    );
    let mut unb_coas = ItemStack::new(398, 1, 18); // 25 - 18 = 7 >= 7
    unb_coas.nbt = Some(unb_nbt);
    players.get_mut(&1).unwrap().inventory[36] = Some(unb_coas);
    assert!(handle_carrot_on_a_stick_boost(1, 36, &mut world, &mut players));
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.damage),
        Some(18),
        "Unbreakable:1b Carrot on a Stick must keep durability after boost"
    );
    players.get_mut(&1).unwrap().riding_entity_id = None;

    // 9. ItemBlock.setTileEntityNBT (`BlockEntityTag`) on Chest & Sign (`ItemBlock.java:64-94`, `ItemSign.java:45`).
    let chest_pos = BlockPos::new(7, 4, 7);
    world.set_block(chest_pos, 0);
    let mut be_chest = NbtCompound::new();
    be_chest.set_string("Lock", "SecretKey");
    let mut item_entry = NbtCompound::new();
    item_entry.set_string("id", "minecraft:diamond");
    item_entry.set_byte("Count", 3);
    item_entry.set_short("Damage", 0);
    item_entry.set_byte("Slot", 0);
    be_chest.set_list("Items", vec![NbtTag::Compound(item_entry)]);
    let mut chest_nbt = NbtCompound::new();
    chest_nbt.set_compound("BlockEntityTag", be_chest);
    let mut chest_item = ItemStack::new(54, 1, 0);
    chest_item.nbt = Some(chest_nbt);
    players.get_mut(&1).unwrap().inventory[36] = Some(chest_item.clone());
    handle_block_placement(
        1,
        BlockPos::new(7, 3, 7),
        1,
        Some(chest_item.clone()),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.tile_locks.get(&(0, chest_pos)).map(String::as_str),
        Some("SecretKey"),
        "Chest BlockEntityTag must import Lock"
    );
    assert_eq!(
        world
            .tile_inventories
            .get(&(0, chest_pos))
            .and_then(|inv| inv[0].as_ref())
            .map(|s| (s.item_id, s.count)),
        Some((264, 3)),
        "Chest BlockEntityTag must import Items"
    );

    // Sign with BlockEntityTag: allowed when allow_cheats == true (skips S36), blocked when allow_cheats == false.
    while rx1.try_recv().is_ok() {}
    let sign_pos = BlockPos::new(6, 4, 7);
    world.set_block(sign_pos, 0);
    let mut be_sign = NbtCompound::new();
    be_sign.set_string("Text1", r#""Hello Sign""#);
    let mut sign_nbt = NbtCompound::new();
    sign_nbt.set_compound("BlockEntityTag", be_sign);
    let mut sign_item = ItemStack::new(323, 2, 0);
    sign_item.nbt = Some(sign_nbt);
    world.config.allow_cheats = true;
    players.get_mut(&1).unwrap().inventory[36] = Some(sign_item.clone());
    handle_block_placement(
        1,
        BlockPos::new(6, 3, 7),
        1,
        Some(sign_item.clone()),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.sign_lines.get(&(0, sign_pos)).map(|l| l[0].as_str()),
        Some(r#""Hello Sign""#),
        "Sign BlockEntityTag must import Text1 when allow_cheats == true"
    );
    let mut got_s36_allowed = false;
    while let Ok(cmd) = rx1.try_recv() {
        if let WriterCmd::Send(pkt) = cmd
            && pkt.id == 0x36
        {
            got_s36_allowed = true;
        }
    }
    assert!(
        !got_s36_allowed,
        "Sign placed with applied BlockEntityTag must NOT send S36 SignEditorOpen (ItemSign.java:45)"
    );

    let sign_pos2 = BlockPos::new(5, 4, 7);
    world.set_block(sign_pos2, 0);
    world.config.allow_cheats = false;
    handle_block_placement(
        1,
        BlockPos::new(5, 3, 7),
        1,
        Some(sign_item.clone()),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.sign_lines.get(&(0, sign_pos2)).map(|l| l[0].as_str()),
        Some(r#""""#),
        "Sign BlockEntityTag must be rejected when allow_cheats == false (ItemBlock.java:78-80)"
    );
}

#[test]
fn pass38_weighted_fishable_damage_chat_processor_and_particle_range() {
    // 1. `WeightedRandomFishable.getItemStack` (`WeightedRandomFishable.java:19-31`):
    // Enchanted Bow (maxDamage 384, 0.25F -> cap=96) always clamps `384 - nextInt(..)` to 96;
    // Leather Boots (maxDamage 65, 0.9F -> cap=58) stays strictly in [1, 58] skewed toward high damage.
    let mut rng = valkyria_nbt::commands_and_loot::JavaRandom::new(123456);
    let mut boots_sum = 0u64;
    for _ in 0..200 {
        assert_eq!(apply_fishable_damage(384, 0.25, &mut rng), 96);
        assert_eq!(apply_fishable_damage(64, 0.25, &mut rng), 16);
        let bd = apply_fishable_damage(65, 0.9, &mut rng);
        assert!((1..=58).contains(&bd));
        boots_sum += bd as u64;
    }
    // Double-nested `max - nextInt(nextInt(58)+1)` has mean well above uniform 29.5 (around ~48)
    assert!(
        boots_sum / 200 >= 40,
        "Leather Boots fishable damage must skew high per WeightedRandomFishable.java:21, avg={}",
        boots_sum / 200
    );

    // 2. `ChatComponentProcessor.processComponent` (`ChatComponentProcessor.java:10-65`):
    // resolves `score` with `*` / `@p` and `selector` with `@a` recursively in `/tellraw` & `/title`!
    let cfg = IntegratedServerConfig {
        world_name: "Pass38Test".to_string(),
        gamemode: 1,
        difficulty: 1,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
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
        motd: Mutex::new("Pass38".to_string()),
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
    let uuid_str = offline_uuid("Alice38");
    handle_server_event(
        ServerEvent::PlayerJoined {
            conn_id: 1,
            username: "Alice38".to_string(),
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
    world.objectives.insert(
        "pts".to_string(),
        ScoreboardObjective {
            name: "pts".to_string(),
            criteria: "dummy".to_string(),
            display_name: "Points".to_string(),
        },
    );
    world.scores.insert(("Alice38".to_string(), "pts".to_string()), 77);

    let raw = r#"{"text":"Hi ","extra":[{"selector":"@a"},{"text":"="},{"score":{"name":"*","objective":"pts"}}]}"#;
    let resolved = process_chat_component_json(
        raw,
        (0.0, 4.0, 0.0),
        0,
        Some(ResolvedEntity::Player(1)),
        Some("Alice38"),
        &mut world,
        &players,
    )
    .expect("ChatComponentProcessor must resolve selector & wildcard score");
    let parsed: serde_json::Value = serde_json::from_str(&resolved).unwrap();
    assert_eq!(parsed["extra"][0]["text"], "Alice38");
    assert_eq!(parsed["extra"][2]["score"]["name"], "Alice38");
    assert_eq!(parsed["extra"][2]["score"]["value"], "77");
}

#[test]
fn dropped_stack_must_intersect_the_expanded_pickup_box() {
    let world = ServerWorld::new(
        IntegratedServerConfig { superflat: true, ..Default::default() },
        Arc::new(SuperflatChunkProvider), None,
    );
    let (mut player, _rx) = make_wave8_player(1, 21, "Collector", 0, 5.5, 4.75, 5.5);
    // Exact boundary at the top face of a 0.25-high item is not an intersection.
    assert!(!player_reaches_drop(&player, 5.5, 4., 5.5, &world));
    player.y = 4.749;
    assert!(player_reaches_drop(&player, 5.5, 4., 5.5, &world));
    player.y = 4.;
    assert!(player_reaches_drop(&player, 6.92, 4., 5.5, &world));
    assert!(!player_reaches_drop(&player, 6.93, 4., 5.5, &world));
}
