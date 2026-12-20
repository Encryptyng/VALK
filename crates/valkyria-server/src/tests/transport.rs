use super::*;

#[test]
fn wave5_extra_minecarts_rails_and_leash() {
    let cfg = IntegratedServerConfig {
        world_name: "Wave 5 Carts".to_string(),
        gamemode: 1,
        difficulty: 2,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Railroader").unwrap();
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08");

    // 1. Place all 4 extra minecart types (342 Chest, 343 Furnace, 407 TNT, 408 Hopper) on Rail blocks -> exact S0E data!
    let cases = [
        (342i16, 1i32, BlockPos::new(2, 4, 0)),
        (343i16, 2i32, BlockPos::new(3, 4, 0)),
        (407i16, 3i32, BlockPos::new(4, 4, 0)),
        (408i16, 5i32, BlockPos::new(5, 4, 0)),
    ];
    let mut chest_cart_eid = 0i32;
    for (item_id, expected_data, rail_pos) in cases {
        client
            .send(ClientPacket::ChatMessage(format!(
                "/setblock {} {} {} rail",
                rail_pos.x, rail_pos.y, rail_pos.z
            )))
            .unwrap();
        let _ = recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == rail_pos && (*state_id >> 4) == 66)
        })
        .expect("rail placed");
        client
            .send(ClientPacket::CreativeInventoryAction {
                slot: 36,
                item: Some(ItemStack::new(item_id, 1, 0)),
            })
            .unwrap();
        client.send(ClientPacket::HeldItemChange(0)).unwrap();
        client
            .send(ClientPacket::PlayerBlockPlacementStack {
                pos: rail_pos,
                face: 1,
                held_item: Some(ItemStack::new(item_id, 1, 0)),
                cursor_x: 8,
                cursor_y: 16,
                cursor_z: 8,
            })
            .unwrap();
        let eid = match recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::SpawnObject { obj_type: 10, data, .. } if *data == expected_data
            )
        })
        .expect("minecart variant spawned")
        {
            ServerPacket::SpawnObject { entity_id, .. } => entity_id,
            _ => unreachable!(),
        };
        if item_id == 342 {
            chest_cart_eid = eid;
        }
    }

    // Open Chest Minecart -> S2D OpenWindow minecraft:chest!
    client
        .send(ClientPacket::UseEntity {
            target_id: chest_cart_eid,
            action: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::OpenWindow { window_type, slot_count: 27, .. } if window_type == "minecraft:chest")
        })
        .is_some(),
        "Right-clicking Chest Minecart must open 27-slot chest window"
    );

    // Powered Activator Rail (157) ignites TNT Minecart!
    client
        .send(ClientPacket::ChatMessage("/setblock 4 4 0 activator_rail 0".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/setblock 4 4 1 redstone_block".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::SoundEffect { sound_name, .. } if sound_name == "game.tnt.primed")
        })
        .is_some(),
        "Powered Activator Rail must ignite TNT Minecart"
    );

    // 2. Lead (420): leash Pig to player (`S1B leash=true`), then tie to Fence (`S0E type=77` + `S1B leash=true`)!
    client
        .send(ClientPacket::ChatMessage("/summon Pig -2 4 0".to_string()))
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
        .send(ClientPacket::CreativeInventoryAction {
            slot: 37,
            item: Some(ItemStack::new(420, 1, 0)),
        })
        .unwrap();
    client.send(ClientPacket::HeldItemChange(1)).unwrap();
    client
        .send(ClientPacket::UseEntity {
            target_id: pig_eid,
            action: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::EntityAttach { entity_id, vehicle_id, leash: true }
                    if *entity_id == pig_eid && *vehicle_id > 0
            )
        })
        .is_some(),
        "Using Lead (420) on Pig must broadcast S1B EntityAttach(leash=true)"
    );

    // Place Fence and right-click it to tie the leashed Pig to the fence!
    client
        .send(ClientPacket::ChatMessage("/setblock -1 4 0 fence".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(-1, 4, 0) && (*state_id >> 4) == 85)
    })
    .expect("fence placed");
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: BlockPos::new(-1, 4, 0),
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();
    let knot_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnObject { obj_type: 77, .. })
    })
    .expect("leash knot spawned")
    {
        ServerPacket::SpawnObject { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::EntityAttach { entity_id, vehicle_id, leash: true }
                    if *entity_id == pig_eid && *vehicle_id == knot_eid
            )
        })
        .is_some(),
        "Right-clicking Fence while holding leashed mob must attach mob to LeashKnot (S1B leash=true)"
    );

    drop(client);
    handle.shutdown();
}

#[test]
fn bug4_horse_riding_sync_chunk_streaming_and_view_distance_cap() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            difficulty: 2,
            view_distance: 6,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 10, "Rider", 0, 14.5, 4.0, 8.5);
    p1.view_distance = 6;
    p1.last_chunk = ChunkPos::new(0, 0);
    p1.yaw = -90.0; // Facing +X
    let _ = p1.enqueue_chunks_around(ChunkPos::new(0, 0));
    // Mark all initial view_distance=6 chunks (13x13 = 169) loaded
    while let Some((cx, cz)) = p1.pending_chunks.pop_front() {
        p1.loaded_chunks.insert((cx, cz));
    }
    assert_eq!(p1.loaded_chunks.len(), 169);
    players.insert(1, p1);
    let mut next_eid = 800;

    // Part A: ClientSettings view_distance 6 -> 2 -> 6 (and scaling up to 8 past initial config 6!)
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
        compression_threshold: DEFAULT_COMPRESSION_THRESHOLD,
        access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
    });
    let (ev_tx, _ev_rx) = mpsc::channel();
    let lan_ctx = LanPublishCtx {
        shared: Arc::clone(&shared),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };
    while rx1.try_recv().is_ok() {}
    handle_client_packet(
        1,
        DecodedClientPacket::ClientSettings {
            view_distance: 2,
            chat_mode: 0,
            skin_parts: 0x7F,
        },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    {
        let p = &players[&1];
        assert_eq!(p.view_distance, 2);
        assert_eq!(p.loaded_chunks.len(), 25, "view_distance=2 must keep 5x5=25 chunks loaded");
        assert!(p.pending_chunks.is_empty());
    }
    // Verify 144 unload packets were sent
    let mut unload_count = 0usize;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if wp.id == 0x21 {
            unload_count += 1;
        }
    }
    assert_eq!(unload_count, 144, "Decreasing view_distance 6->2 must unload 144 chunks");

    // Increase back 2 -> 6: all 144 unloaded chunks must re-queue cleanly!
    handle_client_packet(
        1,
        DecodedClientPacket::ClientSettings {
            view_distance: 6,
            chat_mode: 0,
            skin_parts: 0x7F,
        },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    {
        let p = &players[&1];
        assert_eq!(p.view_distance, 6);
        assert_eq!(p.loaded_chunks.len(), 25);
        assert_eq!(
            p.pending_chunks.len(),
            144,
            "Increasing view_distance 2->6 must re-enqueue all 144 unloaded chunks"
        );
    }

    // Scale up to 8 (above initial world.config.view_distance == 6, up to MAX_SERVER_VIEW_DISTANCE == 16!)
    handle_client_packet(
        1,
        DecodedClientPacket::ClientSettings {
            view_distance: 8,
            chat_mode: 0,
            skin_parts: 0x7F,
        },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    {
        let p = &players[&1];
        assert_eq!(p.view_distance, 8, "ClientSettings view_distance=8 must not be clamped to 6");
        assert_eq!(
            p.loaded_chunks.len() + p.pending_chunks.len(),
            289,
            "view_distance=8 must cover full 17x17=289 chunk area"
        );
    }

    // Part B: Horse riding sync (wander AI doesn't hijack, Y offset = mob.y + 0.85, chunk streaming across cx 0 -> 1!)
    let horse_eid =
        spawn_server_mob_in_dim(100, 0, 14.5, 4.0, 8.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(h) = world.mobs.iter_mut().find(|m| m.entity_id == horse_eid) {
        h.tamed = true;
        h.saddled = true;
        h.on_ground = true;
        h.rider_conn_id = Some(1);
        h.ai_timer = 0; // Force wander AI timer ready to verify it does NOT hijack!
        h.wander_dir = (-1.0, 0.0);
    }
    {
        let p = players.get_mut(&1).unwrap();
        p.riding_entity_id = Some(horse_eid);
        p.view_distance = 2;
        p.loaded_chunks.clear();
        p.pending_chunks.clear();
        p.last_chunk = ChunkPos::new(0, 0);
        let _ = p.enqueue_chunks_around(ChunkPos::new(0, 0));
        while let Some((cx, cz)) = p.pending_chunks.pop_front() {
            p.loaded_chunks.insert((cx, cz));
        }
    }
    while rx1.try_recv().is_ok() {}

    // Steer forward along yaw = -90 (+X) across the chunk border x = 16.0 (chunk 0 -> chunk 1)
    let mut saw_teleport = false;
    let mut saw_head_look = false;
    for _ in 0..20 {
        handle_steer_vehicle(1, 0.0, 1.0, 0, &mut world, &mut players);
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
        while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
            if wp.id == 0x18 {
                saw_teleport = true;
            } else if wp.id == 0x19 {
                saw_head_look = true;
            }
        }
    }
    let horse = world.mobs.iter().find(|m| m.entity_id == horse_eid).unwrap();
    let rider = &players[&1];
    assert!(horse.x > 16.0, "Ridden saddled horse must move across chunk border x=16, got x={}", horse.x);
    assert!(
        (horse.yaw - (-90.0)).abs() < 1e-3,
        "Wander AI must not hijack ridden horse yaw, got {}",
        horse.yaw
    );
    assert!(
        (rider.y - (horse.y + 0.85)).abs() < 1e-6,
        "Horse rider Y offset must match vanilla 0.85, got rider.y={} horse.y={}",
        rider.y,
        horse.y
    );
    assert_eq!(
        rider.last_chunk,
        ChunkPos::new(1, 0),
        "Riding a horse into a new chunk must update rider.last_chunk and stream chunks"
    );
    assert!(saw_teleport && saw_head_look, "Ridden horse movement must broadcast S18 Teleport + S19 HeadLook");
}

#[test]
fn wave4a_leash_knot_lifecycle_and_pull_physics() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 401,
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
    let (mut p1, rx1) = make_wave8_player(1, 100, "Wrangler", 0, 5.5, 4.0, 5.5);
    p1.gamemode = 0; // Survival
    p1.inventory[36] = Some(ItemStack::new(420, 8, 0)); // Leads
    p1.held_slot = 0;
    players.insert(1, p1);
    let mut next_eid = 1000i32;

    // 1. Exclude angry Wolf (95) & undead Horse (100 cat_type=3) from leashing; leash eligible Pig & Cow!
    let angry_wolf = spawn_server_mob_in_dim(95, 0, 6.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == angry_wolf).unwrap().last_attacker = Some(1);
    handle_use_entity(1, angry_wolf, 0, &mut world, &mut players, &mut next_eid);
    assert!(
        world.mobs.iter().find(|m| m.entity_id == angry_wolf).unwrap().leashed_to_player.is_none(),
        "Angry wolf must not be leashable"
    );

    let zombie_horse = spawn_server_mob_in_dim(100, 0, 6.5, 4.0, 6.5, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == zombie_horse).unwrap().cat_type = 3;
    handle_use_entity(1, zombie_horse, 0, &mut world, &mut players, &mut next_eid);
    assert!(
        world.mobs.iter().find(|m| m.entity_id == zombie_horse).unwrap().leashed_to_player.is_none(),
        "Undead horse must not be leashable"
    );

    // Place Fence at (7, 4, 5)
    let fence_pos = BlockPos::new(7, 4, 5);
    world.set_block_in_dim(0, fence_pos, 85 << 4);

    // Leash near Pig (within ±7.0) and far Cow (> 7.0 away from fence)
    let near_pig = spawn_server_mob_in_dim(90, 0, 6.0, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    let far_cow = spawn_server_mob_in_dim(92, 0, 5.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    handle_use_entity(1, near_pig, 0, &mut world, &mut players, &mut next_eid);
    handle_use_entity(1, far_cow, 0, &mut world, &mut players, &mut next_eid);
    // Move far_cow 9 blocks away from fence (7.5, 4.5, 5.5) -> outside ±7.0 radius!
    world.mobs.iter_mut().find(|m| m.entity_id == far_cow).unwrap().x = 16.5;

    // Right-click fence: ties near_pig ONLY (far_cow stays player-leashed)
    assert!(try_activate_block(1, fence_pos, &mut world, &mut players, &mut next_eid));
    let knot_eid = *world.leash_knots.get(&(0, fence_pos)).expect("LeashKnot created");
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == near_pig).unwrap().leashed_to_fence,
        Some((fence_pos, knot_eid))
    );
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == far_cow).unwrap().leashed_to_player,
        Some(1),
        "Mob outside ±7.0 radius must not be tied to fence"
    );

    // Re-leashing a mob already leashed to a fence must be rejected!
    handle_use_entity(1, near_pig, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == near_pig).unwrap().leashed_to_fence,
        Some((fence_pos, knot_eid)),
        "Mob already leashed to fence must not be re-leashed directly"
    );

    // Move far_cow within ±7.0 and right-click the LeashKnot entity (`C02 action=0`) -> ties far_cow!
    world.mobs.iter_mut().find(|m| m.entity_id == far_cow).unwrap().x = 9.0;
    handle_use_entity(1, knot_eid, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == far_cow).unwrap().leashed_to_fence,
        Some((fence_pos, knot_eid)),
        "C02 INTERACT on LeashKnot must tie nearby player-leashed mobs"
    );

    // Right-clicking LeashKnot again with no player-leashed mobs unties both, destroys knot (S13), drops 2 Leads in Survival!
    world.dropped_items.clear();
    while rx1.try_recv().is_ok() {}
    handle_use_entity(1, knot_eid, 0, &mut world, &mut players, &mut next_eid);
    assert!(!world.leash_knots.contains_key(&(0, fence_pos)));
    let lead_drops: usize = world.dropped_items.iter().filter(|d| d.stack.item_id == 420).count();
    assert_eq!(lead_drops, 2, "Survival untie on LeashKnot must drop 1 Lead per untied mob");
    let mut saw_knot_destroy = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::DestroyEntities(ids)) = ServerPacket::decode(wp.id, &wp.payload)
            && ids.contains(&knot_eid)
        {
            saw_knot_destroy = true;
        }
    }
    assert!(saw_knot_destroy, "Untying LeashKnot must broadcast S13 DestroyEntities");

    // Re-tie near_pig, then ATTACK knot in Creative (`action=1`) -> destroys knot, NO Lead drop!
    handle_use_entity(1, near_pig, 0, &mut world, &mut players, &mut next_eid);
    assert!(try_activate_block(1, fence_pos, &mut world, &mut players, &mut next_eid));
    let knot_eid2 = *world.leash_knots.get(&(0, fence_pos)).unwrap();
    players.get_mut(&1).unwrap().gamemode = 1; // Creative
    world.dropped_items.clear();
    handle_use_entity(1, knot_eid2, 1, &mut world, &mut players, &mut next_eid);
    assert!(!world.leash_knots.contains_key(&(0, fence_pos)));
    assert_eq!(
        world.dropped_items.iter().filter(|d| d.stack.item_id == 420).count(),
        0,
        "Attacking LeashKnot in Creative must NOT drop Leads"
    );

    // Re-tie near_pig, then break supporting Fence (`on_block_changed_in_dim`) -> destroys knot & drops Lead!
    players.get_mut(&1).unwrap().gamemode = 0;
    handle_use_entity(1, near_pig, 0, &mut world, &mut players, &mut next_eid);
    assert!(try_activate_block(1, fence_pos, &mut world, &mut players, &mut next_eid));
    world.dropped_items.clear();
    world.set_block_in_dim(0, fence_pos, block_states::AIR);
    on_block_changed_in_dim(0, fence_pos, &mut world, &players, &mut next_eid);
    assert!(!world.leash_knots.contains_key(&(0, fence_pos)), "Breaking fence must destroy LeashKnot");
    assert!(world.mobs.iter().find(|m| m.entity_id == near_pig).unwrap().leashed_to_fence.is_none());
    assert_eq!(
        world.dropped_items.iter().filter(|d| d.stack.item_id == 420).count(),
        1,
        "Breaking fence with attached mob must drop Lead"
    );

    // 2. 3D >10.0 snap for fence-leashed mob + sitting pet pull exemption + quadratic pull!
    world.set_block_in_dim(0, fence_pos, 85 << 4);
    handle_use_entity(1, near_pig, 0, &mut world, &mut players, &mut next_eid);
    assert!(try_activate_block(1, fence_pos, &mut world, &mut players, &mut next_eid));
    let knot_eid3 = *world.leash_knots.get(&(0, fence_pos)).unwrap();
    // Put near_pig 8 blocks along X -> quadratic pull `dx/d * |dx/d| * 0.4` (~-0.4 in X)
    {
        let m = world.mobs.iter_mut().find(|m| m.entity_id == near_pig).unwrap();
        m.x = 15.5;
        m.y = 4.5;
        m.z = 5.5;
        m.vx = 0.0;
        m.vy = 0.0;
        m.vz = 0.0;
    }
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let vx_after_pull = world.mobs.iter().find(|m| m.entity_id == near_pig).unwrap().vx;
    assert!(vx_after_pull < -0.15, "Quadratic leash pull at d=8 must pull strongly toward fence (vx={vx_after_pull})");

    // Now move near_pig 11 blocks vertically (3D dist > 10.0, horizontal dist = 0!) -> must snap & drop Lead!
    world.dropped_items.clear();
    {
        let m = world.mobs.iter_mut().find(|m| m.entity_id == near_pig).unwrap();
        m.x = 7.5;
        m.y = 16.0;
        m.z = 5.5;
    }
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert!(
        world.mobs.iter().find(|m| m.entity_id == near_pig).unwrap().leashed_to_fence.is_none(),
        "Fence-leashed mob at 3D distance > 10.0 must snap"
    );
    assert_eq!(
        world.dropped_items.iter().filter(|d| d.stack.item_id == 420).count(),
        1,
        "3D fence leash snap must drop Lead"
    );

    // Sitting tamed Wolf exempt from pull at d=8.0, but snaps at d=11.0!
    let sit_wolf = spawn_server_mob_in_dim(95, 0, 15.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let w = world.mobs.iter_mut().find(|m| m.entity_id == sit_wolf).unwrap();
        w.tamed = true;
        w.sitting = true;
        w.leashed_to_fence = Some((fence_pos, knot_eid3));
        w.vx = 0.0;
        w.vz = 0.0;
    }
    tick_mobs(&mut world, &mut players, &mut next_eid);
    {
        let w = world.mobs.iter().find(|m| m.entity_id == sit_wolf).unwrap();
        assert!(w.leashed_to_fence.is_some(), "Sitting pet at d=8 must stay leashed");
        assert!(w.vx.abs() < 0.05, "Sitting tamed pet must be exempt from leash pull (vx={})", w.vx);
    }
    world.mobs.iter_mut().find(|m| m.entity_id == sit_wolf).unwrap().x = 20.0;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert!(
        world.mobs.iter().find(|m| m.entity_id == sit_wolf).unwrap().leashed_to_fence.is_none(),
        "Sitting tamed pet at d > 10 must snap"
    );
}

#[test]
fn wave4a_horse_donkey_mule_and_pig_parity() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 402,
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
    let (mut p1, rx1) = make_wave8_player(1, 100, "Rider", 0, 5.5, 4.0, 5.5);
    p1.gamemode = 0;
    players.insert(1, p1);
    let mut next_eid = 1000i32;

    // 1. Horse Sneak+Right-Click opens GUI instead of mounting; untamed undead horse blocks mounting!
    let horse_eid = spawn_server_mob_in_dim(100, 0, 6.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let h = world.mobs.iter_mut().find(|m| m.entity_id == horse_eid).unwrap();
        h.tamed = true;
        h.saddled = true;
        h.is_baby = false;
        h.growth_ticks = 0;
        h.cat_type = 0;
        h.on_ground = true;
    }
    players.get_mut(&1).unwrap().is_sneaking = true;
    handle_use_entity(1, horse_eid, 0, &mut world, &mut players, &mut next_eid);
    assert!(
        matches!(
            players[&1].open_window.as_ref().map(|w| &w.kind),
            Some(OpenContainerKind::Horse { entity_id }) if *entity_id == horse_eid
        ),
        "Sneak + right-click on tamed adult Horse must open Horse GUI"
    );
    assert!(players[&1].riding_entity_id.is_none(), "Sneak + right-click must NOT mount Horse");

    // Horse GUI armor slot 1 restriction: Donkey (cat_type = 1) must reject Horse Armor (419)!
    let donkey_eid = spawn_server_mob_in_dim(100, 0, 7.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let d = world.mobs.iter_mut().find(|m| m.entity_id == donkey_eid).unwrap();
        d.tamed = true;
        d.is_baby = false;
        d.growth_ticks = 0;
        d.cat_type = 1;
    }
    assert!(open_horse_gui(1, donkey_eid, &mut world, &mut players));
    let dwid = players[&1].open_window.as_ref().unwrap().window_id;
    players.get_mut(&1).unwrap().cursor = Some(ItemStack::new(419, 1, 0)); // Diamond Horse Armor
    handle_click_window(1, dwid, 1, 0, 0, 0, &mut world, &mut players, &mut next_eid);
    assert!(
        world.horse_inventories.get(&donkey_eid).and_then(|v| v.get(1)).and_then(|s| s.as_ref()).is_none(),
        "Donkey GUI slot 1 must reject Horse Armor (canWearArmor is horse_type == 0 only)"
    );
    players.get_mut(&1).unwrap().cursor = None;
    handle_close_window(1, dwid, &mut world, &mut players, &mut next_eid);

    // Untamed undead horse (type 3) cannot be mounted!
    let undead_eid = spawn_server_mob_in_dim(100, 0, 6.5, 4.0, 6.5, &mut world, &players, &mut next_eid).unwrap();
    let undead = world.mobs.iter_mut().find(|m| m.entity_id == undead_eid).unwrap();
    undead.cat_type = 3;
    undead.is_baby = false;
    undead.growth_ticks = 0;
    players.get_mut(&1).unwrap().is_sneaking = false;
    handle_use_entity(1, undead_eid, 0, &mut world, &mut players, &mut next_eid);
    assert!(players[&1].riding_entity_id.is_none(), "Untamed undead horse must block mounting");

    // Use a controlled full-strength adult for the 1.0 + Jump Boost II check.
    let natural_strength = world.mob_extra[&horse_eid].horse_attributes.as_ref().unwrap().jump_strength;
    world.mob_extra.get_mut(&horse_eid).unwrap().horse_attributes.as_mut().unwrap().jump_strength = 1.0;
    handle_use_entity(1, horse_eid, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].riding_entity_id, Some(horse_eid));
    players.get_mut(&1).unwrap().yaw = 90.0; // Facing -X (-sin(90) = -1, cos(90) = 0)
    world.mob_extra.entry(horse_eid).or_default().effects.insert(
        8, // Jump Boost II (amp=1 -> +0.2 vy)
        ActivePotionEffect::new(1, 200),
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
    while rx1.try_recv().is_ok() {}
    handle_client_packet(
        1,
        DecodedClientPacket::EntityAction { action_id: 5, action_param: 100 },
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    let h_after = world.mobs.iter().find(|m| m.entity_id == horse_eid).unwrap();
    assert!((h_after.vy - 1.2).abs() < 0.01, "Jump Boost II horse jump must be 1.0 + 0.2 = 1.2, got {}", h_after.vy);
    assert!(h_after.vx < -0.35, "Horse jump must apply forward leap (-0.4*sin(90) = -0.4), got {}", h_after.vx);
    assert_eq!(world.mob_extra[&horse_eid].horse_rearing_ticks, 20, "Horse jump must set horse_rearing_ticks=20");
    let (mut saw_jump_snd, mut saw_rear_dw16) = (false, false);
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        match ServerPacket::decode(wp.id, &wp.payload) {
            Ok(ServerPacket::SoundEffect { sound_name, .. }) if sound_name == "mob.horse.jump" => saw_jump_snd = true,
            Ok(ServerPacket::EntityMetadata { entity_id, entries }) if entity_id == horse_eid => {
                if entries.iter().any(|e| e.index == 16 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Int(f) if (f & 0x40) != 0)) {
                    saw_rear_dw16 = true;
                }
            }
            _ => {}
        }
    }
    assert!(saw_jump_snd, "Horse jump must play mob.horse.jump");
    assert!(saw_rear_dw16, "Horse jump must broadcast DW 16 bit 0x40 (rearing)");
    let horse = world.mobs.iter_mut().find(|m| m.entity_id == horse_eid).unwrap();
    horse.on_ground = true;
    world.mob_extra.get_mut(&horse_eid).unwrap().horse_attributes.as_mut().unwrap().jump_strength = natural_strength;
    handle_client_packet(
        1,
        DecodedClientPacket::EntityAction { action_id: 5, action_param: 45 },
        &mut world, &mut players, &mut next_eid, &shared, &lan_ctx,
    );
    let horse = world.mobs.iter().find(|m| m.entity_id == horse_eid).unwrap();
    assert!((horse.vy - (natural_strength * 0.6 + 0.2)).abs() < 1e-6);

    // 3. Foal growth + Hay Bale temper 0 + Horse+Donkey -> untamed Mule!
    let foal_eid = spawn_server_mob_in_dim(100, 0, 5.5, 4.0, 7.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let f = world.mobs.iter_mut().find(|m| m.entity_id == foal_eid).unwrap();
        f.is_baby = true;
        f.growth_ticks = -24_000;
    }
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(170, 2, 0)); // Hay Bale
    players.get_mut(&1).unwrap().held_slot = 0;
    handle_use_entity(1, foal_eid, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == foal_eid).unwrap().growth_ticks,
        -24_000 + 180 * 20,
        "Hay Bale must accelerate foal growth by +180s (3600 ticks)"
    );
    assert_eq!(
        world.mob_extra.get(&foal_eid).map(|e| e.horse_temper).unwrap_or(0),
        0,
        "Hay Bale temper bonus must be 0"
    );

    // Horse (0) + Donkey (1) breeding -> untamed Mule (2)!
    {
        let h = world.mobs.iter_mut().find(|m| m.entity_id == horse_eid).unwrap();
        h.rider_conn_id = None;
        h.x = 12.0;
        h.y = 4.0;
        h.z = 12.0;
        h.vx = 0.0;
        h.vy = 0.0;
        h.vz = 0.0;
        h.on_ground = true;
        h.in_love_ticks = 600;
        let d = world.mobs.iter_mut().find(|m| m.entity_id == donkey_eid).unwrap();
        d.x = 12.5;
        d.y = 4.0;
        d.z = 12.0;
        d.vx = 0.0;
        d.vy = 0.0;
        d.vz = 0.0;
        d.on_ground = true;
        d.in_love_ticks = 600;
    }
    players.get_mut(&1).unwrap().riding_entity_id = None;
    for _ in 0..62 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let bred_mule = world
        .mobs
        .iter()
        .find(|m| m.mob_type == 100 && m.is_baby && m.entity_id != foal_eid)
        .expect("Horse + Donkey must breed a baby Mule");
    assert_eq!(bred_mule.cat_type, 2, "Horse + Donkey offspring must be Mule (type 2)");
    assert!(!bred_mule.tamed, "Bred Horse/Mule foal must spawn untamed");

    // 4. Pig: mob.horse.leather on saddle, exact mounted Y = mob.y + 0.325, Carrot-on-a-Stick boost gate & NBT preservation!
    let pig_eid = spawn_server_mob_in_dim(90, 0, 5.5, 4.0, 6.5, &mut world, &players, &mut next_eid).unwrap();
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(329, 1, 0));
    players.get_mut(&1).unwrap().held_slot = 0;
    while rx1.try_recv().is_ok() {}
    handle_use_entity(1, pig_eid, 0, &mut world, &mut players, &mut next_eid);
    let mut saw_saddle_snd = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::SoundEffect { sound_name, .. }) = ServerPacket::decode(wp.id, &wp.payload)
            && sound_name == "mob.horse.leather"
        {
            saw_saddle_snd = true;
        }
    }
    assert!(saw_saddle_snd, "Saddling Pig must play mob.horse.leather");
    handle_use_entity(1, pig_eid, 0, &mut world, &mut players, &mut next_eid);
    assert!((players[&1].y - 4.325).abs() < 1e-6, "Mounted Pig Y must be mob.y + 0.325");

    // Exact vanilla `ItemCarrotOnAStick.java:21-28`: requires `max_dur - damage >= 7` (`25 - 20 = 5 < 7` rejected!).
    let mut worn_cos = ItemStack::new(398, 1, 20);
    let mut nbt = NbtCompound::new();
    nbt.set_string("CustomTag", "KeepMe");
    worn_cos.nbt = Some(nbt.clone());
    players.get_mut(&1).unwrap().inventory[36] = Some(worn_cos);
    assert!(
        !handle_carrot_on_a_stick_boost(1, 36, &mut world, &mut players),
        "Carrot on a Stick with < 7 remaining durability must NOT boost (ItemCarrotOnAStick.java:21)"
    );

    let mut custom_cos = ItemStack::new(398, 1, 18); // 25 - 18 = 7 >= 7 -> boosts & wears by 7 to damage 25!
    custom_cos.nbt = Some(nbt);
    players.get_mut(&1).unwrap().inventory[36] = Some(custom_cos);
    assert!(handle_carrot_on_a_stick_boost(1, 36, &mut world, &mut players));
    let bt = world.mobs.iter().find(|m| m.entity_id == pig_eid).unwrap().boost_ticks;
    assert!((140..=980).contains(&bt), "Pig boost_ticks must be in 140..=980, got {bt}");
    // Second boost while already boosting must be rejected!
    assert!(!handle_carrot_on_a_stick_boost(1, 36, &mut world, &mut players));
    let after_boost = players[&1].inventory[36].as_ref().expect("Still held at damage 25");
    assert_eq!(after_boost.item_id, 398);
    assert_eq!(after_boost.damage, 25);
    assert_eq!(
        after_boost.nbt.as_ref().and_then(|n| n.get_string("CustomTag")),
        Some("KeepMe"),
        "Carrot on a Stick NBT must be preserved"
    );
}

#[test]
fn wave4a_minecart_and_boat_parity() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 403,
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
    let (mut p1, rx1) = make_wave8_player(1, 100, "Engineer", 0, 5.5, 4.0, 5.5);
    p1.gamemode = 0;
    players.insert(1, p1);
    let mut next_eid = 1000i32;

    // 1. All 5 Minecart items rejected off-rail; ascending rail spawns at pos.y + 0.5625!
    let grass_pos = BlockPos::new(6, 3, 5);
    for item_id in [328i16, 342, 343, 407, 408] {
        players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(item_id, 1, 0));
        players.get_mut(&1).unwrap().held_slot = 0;
        handle_block_placement(1, grass_pos, 1, Some(ItemStack::new(item_id, 1, 0)), 8, 16, 8, &mut world, &mut players, &mut next_eid);
    }
    assert!(world.vehicles.is_empty(), "No Minecart item (328/342/343/407/408) may spawn off-rail");

    let asc_rail = BlockPos::new(6, 4, 5);
    world.set_block_in_dim(0, asc_rail, (66 << 4) | 2); // Ascending east rail (meta 2)
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(328, 1, 0));
    handle_block_placement(1, asc_rail, 1, Some(ItemStack::new(328, 1, 0)), 8, 8, 8, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.vehicles.len(), 1);
    assert!(
        (world.vehicles[0].y - 4.5625).abs() < 1e-6,
        "Ascending rail minecart spawn Y must be pos.y + 0.5625, got {}",
        world.vehicles[0].y
    );

    // 2. Boat 5.0-block raycast: looking straight up into air spawns NOTHING; looking at water spawns Boat!
    players.get_mut(&1).unwrap().pitch = -80.0; // Sky
    let boat_stack = ItemStack::new(333, 2, 0);
    players.get_mut(&1).unwrap().inventory[36] = Some(boat_stack.clone());
    handle_use_item_in_air(1, 36, &boat_stack, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.vehicles.len(), 1, "Boat in mid-air must NOT spawn");

    let water_pos = BlockPos::new(5, 3, 7);
    world.set_block_in_dim(0, water_pos, 9 << 4); // Still water
    players.get_mut(&1).unwrap().yaw = 0.0; // +Z
    players.get_mut(&1).unwrap().pitch = 45.0; // Looking down at water at z=7
    handle_use_item_in_air(1, 36, &boat_stack, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.vehicles.len(), 2, "Boat raycast onto water must spawn Boat");
    assert_eq!(world.vehicles[1].kind, VehicleKind::Boat);

    // 3. Vehicle Survival damage accumulator (> 40.0 breaks) + hit wobble DW 17/18/19 + decay!
    let boat_eid = world.vehicles[1].entity_id;
    players.get_mut(&1).unwrap().inventory[36] = None; // Bare hand (1.0 dmg -> +10.0 per hit)
    while rx1.try_recv().is_ok() {}
    handle_use_entity(1, boat_eid, 1, &mut world, &mut players, &mut next_eid);
    assert!(world.vehicles.iter().any(|v| v.entity_id == boat_eid), "1 bare-hand punch (10.0) must not break Boat");
    let ex1 = &world.vehicle_extra[&boat_eid];
    assert_eq!(ex1.shaking_power, 10);
    assert_eq!(ex1.shaking_dir, -1);
    assert!((ex1.damage_taken - 10.0).abs() < 1e-4);
    let mut saw_wobble = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityMetadata { entity_id, entries }) = ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == boat_eid
            && entries.iter().any(|e| e.index == 17)
            && entries.iter().any(|e| e.index == 18)
            && entries.iter().any(|e| e.index == 19)
        {
            saw_wobble = true;
        }
    }
    assert!(saw_wobble, "Punching Boat must broadcast DW 17/18/19 wobble metadata");

    // Tick once -> shaking_power 10->9, damage_taken 10.0->9.0
    tick_vehicles(&mut world, &mut players, &mut next_eid);
    assert_eq!(world.vehicle_extra[&boat_eid].shaking_power, 9);
    assert!((world.vehicle_extra[&boat_eid].damage_taken - 9.0).abs() < 1e-4);

    // 4 more punches in same tick (9 + 40 = 49 > 40) -> breaks Boat!
    for _ in 0..4 {
        handle_use_entity(1, boat_eid, 1, &mut world, &mut players, &mut next_eid);
    }
    assert!(!world.vehicles.iter().any(|v| v.entity_id == boat_eid), "Damage > 40.0 must break Boat");

    // 4. Empty moving Rideable Minecart auto-seats colliding mob (not Iron Golem 99) & ejects on Activator Rail!
    world.vehicles.clear();
    for x in 10..=15 {
        world.set_block_in_dim(0, BlockPos::new(x, 4, 10), (66 << 4) | 1); // E-W rail
    }
    let cart_eid = spawn_server_vehicle(VehicleKind::Minecart, 0, 11.0, 4.0625, 10.5, 0.0, &mut world, &players, &mut next_eid);
    world.vehicles.iter_mut().find(|v| v.entity_id == cart_eid).unwrap().vx = 0.25;
    let golem_eid = spawn_server_mob_in_dim(99, 0, 11.2, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let pig_eid = spawn_server_mob_in_dim(90, 0, 11.3, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    tick_vehicles(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.vehicles.iter().find(|v| v.entity_id == cart_eid).unwrap().rider_mob_id,
        Some(pig_eid),
        "Moving empty Minecart must auto-seat Pig and skip Iron Golem ({golem_eid})"
    );
    // Put powered Activator Rail under cart -> ejects Pig!
    let cur_x = world.vehicles.iter().find(|v| v.entity_id == cart_eid).unwrap().x.floor() as i32;
    world.set_block_in_dim(0, BlockPos::new(cur_x, 4, 10), (157 << 4) | 9); // Powered E-W activator rail
    tick_vehicles(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.vehicles.iter().find(|v| v.entity_id == cart_eid).unwrap().rider_mob_id,
        None,
        "Powered Activator Rail must eject seated mob rider"
    );

    // 5. Furnace Minecart DW 16 = 1 on fuel start and 0 on fuel expiry!
    let fcart_eid = spawn_server_vehicle(VehicleKind::FurnaceMinecart, 0, 5.5, 4.0625, 6.5, 0.0, &mut world, &players, &mut next_eid);
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(263, 1, 0)); // Coal
    players.get_mut(&1).unwrap().held_slot = 0;
    while rx1.try_recv().is_ok() {}
    handle_use_entity(1, fcart_eid, 0, &mut world, &mut players, &mut next_eid);
    let mut saw_dw16_on = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityMetadata { entity_id, entries }) = ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == fcart_eid
            && entries.iter().any(|e| e.index == 16 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(1)))
        {
            saw_dw16_on = true;
        }
    }
    assert!(saw_dw16_on, "Fueling Furnace Minecart must broadcast DW 16 = 1");
    world.vehicles.iter_mut().find(|v| v.entity_id == fcart_eid).unwrap().fuel_ticks = 1;
    while rx1.try_recv().is_ok() {}
    tick_vehicles(&mut world, &mut players, &mut next_eid);
    let mut saw_dw16_off = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityMetadata { entity_id, entries }) = ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == fcart_eid
            && entries.iter().any(|e| e.index == 16 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(0)))
        {
            saw_dw16_off = true;
        }
    }
    assert!(saw_dw16_off, "Furnace Minecart fuel expiry must broadcast DW 16 = 0");
}

#[test]
fn stacked_minecart_collision_and_fishing_hook_tracker_cadence() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 100, "Steve", 0, 0.5, 4.0, 5.5);
    players.insert(1, p1);
    let mut next_eid = 1000;

    // 1. Lay a flat east-west rail track from x=2..=12 at y=4, z=5 and stack 3 Minecarts on x=4
    for x in 2..=12 {
        world.set_block(BlockPos::new(x, 4, 5), (66 << 4) | 1); // EAST_WEST rail
    }
    for i in 0..3 {
        let veid = spawn_server_vehicle(
            VehicleKind::Minecart,
            0,
            4.5 + (i as f64) * 0.05,
            4.0625,
            5.5,
            0.0,
            &mut world,
            &players,
            &mut next_eid,
        );
        if i == 0 {
            if let Some(v) = world.vehicles.iter_mut().find(|v| v.entity_id == veid) {
                v.vx = 0.25;
            }
        }
    }
    assert_eq!(world.vehicles.len(), 3, "Multiple minecarts must stack on one rail");
    for _ in 0..10 {
        tick_vehicles(&mut world, &mut players, &mut next_eid);
    }
    // Vanilla `EntityMinecart.applyEntityCollision` transfers velocity across colliding carts
    // so ALL stacked carts move along +X instead of cart 1 & 2 sitting motionless at x=4.5!
    for (i, v) in world.vehicles.iter().enumerate() {
        assert!(
            v.x > 5.0,
            "Stacked minecart #{i} must be boosted along the rail by applyEntityCollision (x={})",
            v.x
        );
    }

    // 2. Player walking into a stationary Minecart pushes it via `applyEntityCollision`
    world.vehicles.clear();
    spawn_server_vehicle(
        VehicleKind::Minecart,
        0,
        6.5,
        4.0625,
        5.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    players.get_mut(&1).unwrap().x = 6.0;
    players.get_mut(&1).unwrap().y = 4.0;
    players.get_mut(&1).unwrap().z = 5.5;
    tick_vehicles(&mut world, &mut players, &mut next_eid);
    assert!(
        world.vehicles[0].vx > 0.01,
        "Player colliding with minecart from -X must push cart in +X (vx={})",
        world.vehicles[0].vx
    );

    // 3. `EntityFishHook` uses vanilla `EntityTracker` 5-tick updateFrequency (no per-tick S18 spam!)
    world.vehicles.clear();
    let p = players.get_mut(&1).unwrap();
    p.x = 0.5;
    p.y = 20.0;
    p.z = 5.5;
    p.yaw = -90.0;
    p.pitch = -30.0; // Cast high into open air
    p.inventory[36] = Some(ItemStack::new(346, 1, 0));
    p.held_slot = 0;
    handle_fishing_rod_use(1, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.fishing_hooks.len(), 1);
    let hook_eid = world.fishing_hooks[0].entity_id;
    while rx1.try_recv().is_ok() {}

    let mut s18_count = 0usize;
    for _ in 0..4 {
        tick_fishing_hooks(&mut world, &mut players, &mut next_eid);
    }
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityTeleport { entity_id, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == hook_eid
        {
            s18_count += 1;
        }
    }
    assert_eq!(
        s18_count, 0,
        "Ticks 1..=4 in open air must NOT spam S18 teleports (would stall client fishPosRotationIncrements=3)"
    );
    tick_fishing_hooks(&mut world, &mut players, &mut next_eid); // Tick 5
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityTeleport { entity_id, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == hook_eid
        {
            s18_count += 1;
        }
    }
    assert_eq!(s18_count, 1, "Tick 5 must emit vanilla EntityTracker S18 sync");
}

#[test]
fn parity_189_cart_last_fuel_tick_and_rail_ledge() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players = HashMap::new();
    let mut next = 100;
    for x in 1..=15 {
        world.set_block(BlockPos::new(x, 4, 8), (66 << 4) | 1);
    }
    let id = spawn_server_vehicle(
        VehicleKind::FurnaceMinecart, 0, 8.5, 4.0625, 8.5, 0.,
        &mut world, &players, &mut next,
    );
    world.vehicles[0].fuel_ticks = 1;
    world.vehicle_extra.get_mut(&id).unwrap().push_x = 1.;
    tick_vehicles(&mut world, &mut players, &mut next);
    assert_eq!(world.vehicles[0].fuel_ticks, 0);
    assert!(world.vehicles[0].vx > 0.9);
    assert_eq!(world.vehicle_extra[&id].push_x, 0.);
    for _ in 1..16 {
        tick_vehicles(&mut world, &mut players, &mut next);
    }
    assert!((world.vehicles[0].x - 11.5).abs() < 1e-6);

    world.vehicles.clear();
    world.vehicle_extra.clear();
    for x in 1..=15 {
        world.set_block(BlockPos::new(x, 4, 8), if x <= 8 { 16 } else { 0 });
        if x <= 8 {
            world.set_block(BlockPos::new(x, 5, 8), (66 << 4) | 1);
        }
    }
    spawn_server_vehicle(VehicleKind::Minecart, 0, 8.5, 5.0625, 8.5, 0., &mut world, &players, &mut next);
    world.vehicles[0].vx = 0.31;
    for _ in 0..16 {
        tick_vehicles(&mut world, &mut players, &mut next);
    }
    let cart = &world.vehicles[0];
    assert_eq!(cart.y, 4.);
    assert!((cart.x - 10.063701774662132).abs() < 1e-6);
}
