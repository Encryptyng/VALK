use super::*;

#[test]
fn arrow_parabolic_yaw_pitch_ground_stick_unstick_and_pickup() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, _rx1) = make_wave8_player(1, 10, "Archer", 0, 5.5, 4.0, 5.5);
    p1.yaw = -90.0; // Facing +X
    p1.pitch = -35.0; // Aiming upward
    p1.inventory[36] = Some(ItemStack::new(261, 1, 0));
    players.insert(1, p1);
    let mut next_eid = 300;

    spawn_projectile_from_player(
        1,
        ProjectileKind::Arrow,
        2.5,
        0.0,
        0.05,
        0.99,
        0,
        &mut world,
        &players,
        &mut next_eid,
    );
    assert_eq!(world.projectiles.len(), 1);
    assert!(world.projectiles[0].can_pickup);
    let initial_pitch = world.projectiles[0].pitch;
    assert!(
        initial_pitch > 20.0,
        "Arrow fired upward (player pitch -35) must have positive EntityArrow pitch, got {initial_pitch}"
    );

    // Place a solid stone wall ahead so the arrow flies a clear parabolic arc and sticks into it!
    for y in 4..24 {
        for z in 2..9 {
            world.set_block(BlockPos::new(20, y, z), 1 << 4);
        }
    }
    let mut pitch_dropped = false;
    for _ in 0..30 {
        tick_projectiles(&mut world, &mut players, &mut next_eid);
        if let Some(a) = world.projectiles.first() {
            if a.pitch < initial_pitch - 1.0 {
                pitch_dropped = true;
            }
            if a.in_ground {
                break;
            }
        }
    }
    assert!(pitch_dropped, "Arrow pitch must decrease parabolically under gravity 0.05");
    assert!(
        world.projectiles.len() == 1 && world.projectiles[0].in_ground,
        "Arrow hitting solid wall must stick with in_ground = true"
    );
    let stuck_pos = world.projectiles[0].stuck_block.expect("stuck block recorded");

    // Move player right next to the stuck arrow (wait out vanilla `arrowShake = 7` ticks) -> player picks up Arrow (262)!
    let ax = world.projectiles[0].x;
    let ay = world.projectiles[0].y;
    let az = world.projectiles[0].z;
    {
        let p = players.get_mut(&1).unwrap();
        p.x = ax;
        p.y = ay - 0.5;
        p.z = az;
    }
    for _ in 0..7 {
        tick_projectiles(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        world.projectiles.is_empty(),
        "Walking into a pickable stuck arrow must collect and remove it"
    );
    assert!(
        players[&1]
            .inventory
            .iter()
            .flatten()
            .any(|s| s.item_id == 262 && s.count >= 1),
        "Player must receive Arrow (262) in inventory on pickup"
    );

    // Verify unsticking when host block breaks!
    let _ = stuck_pos;
    let host = BlockPos::new(20, 6, 5);
    world.set_block(host, 1 << 4);
    world.projectiles.push(ActiveProjectile {
        entity_id: 350,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 1,
        dimension: 0,
        x: 19.9,
        y: 6.5,
        z: 5.5,
        vx: 0.0,
        vy: 0.0,
        vz: 0.0,
        yaw: 90.0,
        pitch: 0.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 10,
        potion_damage: 0,
        bow_power: 0,
        bow_punch: 0,
        bow_flame: false,
        eye_target_x: 0.0,
        eye_target_y: 0.0,
        eye_target_z: 0.0,
        eye_drop_on_despawn: false,
        in_ground: true,
        stuck_block: Some(host),
        can_pickup: false,
        ticks_in_ground: 5,
    });
    world.set_block(host, block_states::AIR);
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert!(
        world.projectiles.len() == 1 && !world.projectiles[0].in_ground,
        "Breaking host block must unstick arrow so it falls again"
    );
}

#[test]
fn wave4a_fishing_hook_dw9_arrows_and_multiplayer_respawn() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 405,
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
    let (mut p1, _rx1) = make_wave8_player(1, 100, "Angler", 0, 5.5, 4.0, 5.5);
    let (mut p2, rx2) = make_wave8_player(2, 101, "Target", 0, 5.5, 4.0, 8.5);
    p1.gamemode = 0;
    p2.gamemode = 0;
    p1.yaw = 0.0; // Facing +Z toward Target at z=8.5
    p1.pitch = 0.0;
    p1.inventory[36] = Some(ItemStack::new(346, 1, 0)); // Fishing Rod
    p1.held_slot = 0;
    players.insert(1, p1);
    players.insert(2, p2);
    let mut next_eid = 1000i32;

    // 1. A player rejects the hook's zero damage. Reeling an unattached hook costs nothing.
    handle_fishing_rod_use(1, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.fishing_hooks.len(), 1);
    while rx2.try_recv().is_ok() {}
    for _ in 0..5 {
        tick_fishing_hooks(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(world.fishing_hooks[0].caught_entity, None);
    assert!(world.fishing_hooks[0].z > players[&2].z, "hook should pass the target");
    assert_eq!(players[&2].hurt_resistant_ticks, 0);
    let (mut saw_hurt, mut saw_kb) = (false, false);
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        match ServerPacket::decode(wp.id, &wp.payload) {
            Ok(ServerPacket::EntityStatus { entity_id: 101, status: 2 }) => saw_hurt = true,
            Ok(ServerPacket::EntityVelocity { entity_id: 101, vy, .. }) if vy > 0 => saw_kb = true,
            _ => {}
        }
    }
    assert!(!saw_hurt && !saw_kb, "Player contact must not emit S19(2) or knockback");
    while rx2.try_recv().is_ok() {}
    handle_fishing_rod_use(1, &mut world, &mut players, &mut next_eid);
    assert!(world.fishing_hooks.is_empty());
    assert_eq!(
        players[&1].inventory[36].as_ref().unwrap().damage,
        0,
        "Rejected hook contact must leave durability unchanged"
    );
    let mut saw_pull = false;
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::EntityVelocity { entity_id: 101, vz, vy, .. }) = ServerPacket::decode(wp.id, &wp.payload)
            && vz < 0
            && vy > 0
        {
            saw_pull = true;
        }
    }
    assert!(!saw_pull, "Reeling an unattached hook must not move the player");

    // Empty air reel-in costs 0 durability!
    players.get_mut(&1).unwrap().pitch = -70.0; // Up into empty air
    handle_fishing_rod_use(1, &mut world, &mut players, &mut next_eid);
    handle_fishing_rod_use(1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].inventory[36].as_ref().unwrap().damage,
        0,
        "Reeling in empty Fishing Rod must cost 0 durability"
    );

    // 2. DW 9 stuck arrows on mob & player (excluding Enderman 58) + decay every 20 * (30 - count) ticks!
    let pig_eid = spawn_server_mob_in_dim(90, 0, 12.5, 4.0, 12.5, &mut world, &players, &mut next_eid).unwrap();
    let eman_eid = spawn_server_mob_in_dim(58, 0, 16.5, 4.0, 12.5, &mut world, &players, &mut next_eid).unwrap();
    world.projectiles.push(ActiveProjectile {
        entity_id: next_eid,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 1,
        dimension: 0,
        x: 11.5, // Enter the expanded pig hitbox (west face x=11.75).
        y: 4.4,
        z: 12.5,
        vx: 1.0,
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
    next_eid += 1;
    while rx2.try_recv().is_ok() {}
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert_eq!(world.mob_extra[&pig_eid].arrow_count, 1, "Arrow hit on Pig must increment arrow_count to 1");
    let mut saw_dw9_1 = false;
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::EntityMetadata { entity_id, entries }) = ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == pig_eid
            && entries.iter().any(|e| e.index == 9 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(1)))
        {
            saw_dw9_1 = true;
        }
    }
    assert!(saw_dw9_1, "Arrow hit on Pig must broadcast DW 9 = 1");

    // Verify Enderman (58) does NOT accumulate stuck arrows & Pig decays after 20*(30-1) = 580 ticks!
    assert_eq!(world.mob_extra.get(&eman_eid).map(|e| e.arrow_count).unwrap_or(0), 0);
    for _ in 0..580 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.mob_extra[&pig_eid].arrow_count,
        0,
        "Stuck arrow count 1 must decay to 0 after 20 * (30 - 1) = 580 ticks"
    );

    // 3. Multiplayer Respawn: S13 despawn in old dim + S0C SpawnPlayer in Overworld + DW 9 reset!
    world.player_extra.entry(1).or_default().arrow_count = 3;
    players.get_mut(&1).unwrap().is_dead = true;
    players.get_mut(&1).unwrap().health = 0.0;
    players.get_mut(&1).unwrap().dimension = 0;
    while rx2.try_recv().is_ok() {}
    handle_client_status(1, 0, &mut world, &mut players);
    assert_eq!(world.player_extra[&1].arrow_count, 0, "Respawn must reset player DW 9 arrow_count to 0");
    let (mut saw_despawn_p1, mut saw_spawn_p1) = (false, false);
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        match ServerPacket::decode(wp.id, &wp.payload) {
            Ok(ServerPacket::DestroyEntities(ids)) if ids.contains(&100) => saw_despawn_p1 = true,
            Ok(ServerPacket::SpawnPlayer { entity_id: 100, .. }) => saw_spawn_p1 = true,
            _ => {}
        }
    }
    assert!(saw_despawn_p1, "Multiplayer respawn must broadcast S13 DestroyEntities in old dim");
    assert!(saw_spawn_p1, "Multiplayer respawn must broadcast S0C SpawnPlayer to other Overworld players");
}

#[test]
fn wave6_s1_arrow_pvp_ding_bowhit_and_self_sound_exclusion() {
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
    let (p_shooter, rx_shooter) = make_wave8_player(1, 10, "Archer", 0, 0.5, 4.0, 0.5);
    let (p_victim, rx_victim) = make_wave8_player(2, 11, "Target", 0, 4.5, 4.0, 0.5);
    players.insert(1, p_shooter);
    players.insert(2, p_victim);
    let mut next_eid = 100;

    // Spawn arrow aimed directly at Target
    world.projectiles.push(ActiveProjectile {
        entity_id: 99,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 1,
        dimension: 0,
        x: 3.5,
        y: 5.0,
        z: 0.5,
        vx: 2.0,
        vy: 0.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 0.0,
        gravity: 0.0,
        drag: 1.0,
        age_ticks: 3,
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
    tick_projectiles(&mut world, &mut players, &mut next_eid);

    let mut shooter_saw_ding = false;
    let mut shooter_saw_bowhit = false;
    let mut shooter_saw_victim_hurt = false;
    while let Ok(WriterCmd::Send(wp)) = rx_shooter.try_recv() {
        match ServerPacket::decode(wp.id, &wp.payload) {
            Ok(ServerPacket::ChangeGameState { reason: 6, .. }) => shooter_saw_ding = true,
            Ok(ServerPacket::SoundEffect { sound_name, .. }) if sound_name == "random.bowhit" => {
                shooter_saw_bowhit = true;
            }
            Ok(ServerPacket::SoundEffect { sound_name, .. }) if sound_name == "game.player.hurt" => {
                shooter_saw_victim_hurt = true;
            }
            _ => {}
        }
    }
    let mut victim_saw_bowhit = false;
    let mut victim_saw_self_hurt = false;
    while let Ok(WriterCmd::Send(wp)) = rx_victim.try_recv() {
        match ServerPacket::decode(wp.id, &wp.payload) {
            Ok(ServerPacket::SoundEffect { sound_name, .. }) if sound_name == "random.bowhit" => {
                victim_saw_bowhit = true;
            }
            Ok(ServerPacket::SoundEffect { sound_name, .. }) if sound_name == "game.player.hurt" => {
                victim_saw_self_hurt = true;
            }
            _ => {}
        }
    }
    assert!(shooter_saw_ding, "PvP arrow hit must send S2B(6, 0.0) bow ding to shooter");
    assert!(shooter_saw_bowhit && victim_saw_bowhit, "Arrow hit must emit random.bowhit to nearby players");
    assert!(shooter_saw_victim_hurt, "Other nearby players must hear victim's game.player.hurt");
    assert!(
        !victim_saw_self_hurt,
        "Victim must NOT receive duplicate S29(game.player.hurt) for self-damage"
    );

    // Silent mobs on hurt/death: Witch (66), Squid (94), Snowman (97)
    for silent_type in [66u8, 94, 97] {
        let eid = spawn_server_mob_in_dim(silent_type, 0, 8.0, 4.0, 8.0, &mut world, &players, &mut next_eid).unwrap();
        let mob = world.mobs.iter().find(|m| m.entity_id == eid).unwrap();
        assert_eq!(mob_hurt_sound_for(mob, false, None), None, "mob {silent_type} hurt must be silent");
        assert_eq!(mob_death_sound_for(mob, false, None), None, "mob {silent_type} death must be silent");
    }
}

#[test]
fn pass28_non_mob_entities_minecarts_pearl_item_crystal_fireball_parity() {
    let mut cfg = IntegratedServerConfig::default();
    cfg.allow_cheats = true;
    cfg.superflat = true;
    let provider: Arc<dyn ChunkProvider> = Arc::new(SuperflatChunkProvider);
    let mut world = ServerWorld::new(cfg, provider, None);
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(1000),
        online_players: AtomicUsize::new(2),
        max_players: AtomicUsize::new(8),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Pass28".into()),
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
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 100, "Alice", 0, 0.5, 4.0, 0.5);
    let (p2, _rx2) = make_wave8_player(2, 101, "Bob", 0, 10.5, 4.0, 0.5);
    players.insert(1, p1);
    players.insert(2, p2);
    let mut next_eid = 200;

    // Ensure chunks around origin are loaded.
    let _ = world.get_or_generate_chunk(0, 0);
    let _ = world.get_or_generate_chunk(1, 0);

    // 1. EntityMinecartCommandBlock.onActivatorRailPass (4-tick cooldown + execution + DW 24 + SuccessCount).
    let act_pos = BlockPos::new(4, 4, 4);
    world.set_block(BlockPos::new(4, 3, 4), 1 << 4);
    world.set_block(act_pos, (157 << 4) | 8); // Powered Activator Rail (NS)
    let cmd_cart_eid = spawn_server_vehicle(
        VehicleKind::CommandBlockMinecart,
        0,
        4.5,
        4.0625,
        4.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    {
        let vex = world.vehicle_extra.entry(cmd_cart_eid).or_default();
        vex.command_block_command = "/time set 7777".to_string();
        vex.command_block_track_output = true;
    }
    world.time_of_day = 100;
    world.world_age = 10;
    tick_vehicles(&mut world, &mut players, &mut next_eid);
    drain_pending_command_blocks(&mut world, &mut players, &mut next_eid, &shared, &lan);
    assert_eq!(world.time_of_day, 7777, "Powered Activator Rail must trigger CommandBlockMinecart");
    assert_eq!(
        world.vehicle_extra[&cmd_cart_eid].command_block_success_count,
        1
    );
    // Within 4-tick cooldown (world_age = 12 -> delta 2 < 4): must NOT re-trigger!
    world.time_of_day = 200;
    world.world_age = 12;
    tick_vehicles(&mut world, &mut players, &mut next_eid);
    drain_pending_command_blocks(&mut world, &mut players, &mut next_eid, &shared, &lan);
    assert_eq!(world.time_of_day, 200, "CommandBlockMinecart must enforce 4-tick activator cooldown");
    // After 4-tick cooldown (world_age = 14 -> delta 4 >= 4): triggers again!
    world.world_age = 14;
    tick_vehicles(&mut world, &mut players, &mut next_eid);
    drain_pending_command_blocks(&mut world, &mut players, &mut next_eid, &shared, &lan);
    assert_eq!(world.time_of_day, 7777, "CommandBlockMinecart must trigger again once 4 ticks pass");
    let _ = destroy_non_mob_entity_in_dim(cmd_cart_eid, None, &mut world, &mut players, &mut next_eid);

    // 2. EntityMinecartContainer.applyDrag cargo-weight drag (empty 0.995 vs full 0.980).
    for x in 0..10 {
        world.set_block(BlockPos::new(x, 3, 8), 1 << 4);
        world.set_block(BlockPos::new(x, 4, 8), (66 << 4) | 1); // E-W rail
        world.set_block(BlockPos::new(x, 3, 10), 1 << 4);
        world.set_block(BlockPos::new(x, 4, 10), (66 << 4) | 1);
    }
    let empty_cart = spawn_server_vehicle(
        VehicleKind::ChestMinecart,
        0,
        2.5,
        4.0625,
        8.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    let full_cart = spawn_server_vehicle(
        VehicleKind::ChestMinecart,
        0,
        2.5,
        4.0625,
        10.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    for v in &mut world.vehicles {
        if v.entity_id == empty_cart {
            v.vx = 0.4;
        } else if v.entity_id == full_cart {
            v.vx = 0.4;
            v.inventory = vec![Some(ItemStack::new(1, 64, 0)); 27];
        }
    }
    tick_vehicles(&mut world, &mut players, &mut next_eid);
    let empty_vx = world.vehicles.iter().find(|v| v.entity_id == empty_cart).unwrap().vx;
    let full_vx = world.vehicles.iter().find(|v| v.entity_id == full_cart).unwrap().vx;
    assert!(
        empty_vx > full_vx + 0.004,
        "Empty ChestMinecart (drag 0.995 -> {empty_vx}) must retain more speed than full ChestMinecart (drag 0.980 -> {full_vx})"
    );
    let _ = destroy_non_mob_entity_in_dim(empty_cart, None, &mut world, &mut players, &mut next_eid);
    let _ = destroy_non_mob_entity_in_dim(full_cart, None, &mut world, &mut players, &mut next_eid);

    // 3. EntityMinecartFurnace.interactFirst without coal updates pushX/pushZ.
    let furn_cart = spawn_server_vehicle(
        VehicleKind::FurnaceMinecart,
        0,
        3.5,
        4.0625,
        0.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    world.vehicles.iter_mut().find(|v| v.entity_id == furn_cart).unwrap().fuel_ticks = 100;
    players.get_mut(&1).unwrap().inventory[36] = None; // Empty hand
    players.get_mut(&1).unwrap().held_slot = 0;
    handle_use_entity_at(1, furn_cart, 0, None, &mut world, &mut players, &mut next_eid);
    let fex = &world.vehicle_extra[&furn_cart];
    assert!(
        fex.push_x > 2.0,
        "Right-clicking FurnaceMinecart without coal must still update push_x away from player (got {})",
        fex.push_x
    );
    // Explosion kill of FurnaceMinecart drops ONLY Minecart (328), NOT Furnace (61)!
    world.dropped_items.clear();
    assert!(destroy_non_mob_entity_by_explosion_in_dim(
        furn_cart,
        &mut world,
        &mut players,
        &mut next_eid,
    ));
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 328),
        "Explosion kill of FurnaceMinecart must still drop Minecart (328)"
    );
    assert!(
        !world.dropped_items.iter().any(|d| d.stack.item_id == 61),
        "Explosion kill of FurnaceMinecart must NOT drop Furnace block (61)"
    );

    // 4. EntityMinecartHopper block-change resets hopper_cooldown to 0.
    let hop_cart = spawn_server_vehicle(
        VehicleKind::HopperMinecart,
        0,
        2.5,
        4.0625,
        8.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    world.vehicle_extra.entry(hop_cart).or_default().last_hopper_block = Some(BlockPos::new(1, 4, 8));
    world.vehicles.iter_mut().find(|v| v.entity_id == hop_cart).unwrap().hopper_cooldown = 4;
    tick_vehicles(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.vehicles.iter().find(|v| v.entity_id == hop_cart).unwrap().hopper_cooldown,
        0,
        "HopperMinecart entering a new block must reset transfer cooldown to 0"
    );
    let _ = destroy_non_mob_entity_in_dim(hop_cart, None, &mut world, &mut players, &mut next_eid);

    // 5. EntityMinecartTNT burning-arrow instant detonation & fuse SMOKE_NORMAL particles.
    let tnt_cart = spawn_server_vehicle(
        VehicleKind::TntMinecart,
        0,
        5.5,
        4.0625,
        8.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    world.vehicles.iter_mut().find(|v| v.entity_id == tnt_cart).unwrap().tnt_fuse = 5;
    while rx1.try_recv().is_ok() {}
    tick_vehicles(&mut world, &mut players, &mut next_eid);
    let mut saw_smoke = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if pkt.id == 0x2A && pkt.payload.len() >= 4 && i32::from_be_bytes([pkt.payload[0], pkt.payload[1], pkt.payload[2], pkt.payload[3]]) == 11 {
            saw_smoke = true;
        }
    }
    assert!(saw_smoke, "Primed TntMinecart must emit SMOKE_NORMAL (11) while fuse > 0");
    // Burning arrow hits TntMinecart -> instant explosion destroys it!
    world.set_block(BlockPos::new(5, 4, 8), 0);
    world.set_block(BlockPos::new(5, 5, 8), 1 << 4); // Stone block that blast will destroy
    world.projectiles.push(ActiveProjectile {
        entity_id: next_eid,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 1,
        dimension: 0,
        x: 4.5, // Enter the expanded cart hitbox instead of starting inside.
        y: 4.3,
        z: 8.5,
        vx: 1.0,
        vy: 0.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 0.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 0,
        potion_damage: 0,
        bow_power: 0,
        bow_punch: 0,
        bow_flame: true,
        eye_target_x: 0.0,
        eye_target_y: 0.0,
        eye_target_z: 0.0,
        eye_drop_on_despawn: false,
        in_ground: false,
        stuck_block: None,
        can_pickup: false,
        ticks_in_ground: 0,
    });
    next_eid += 1;
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert!(
        !world.vehicles.iter().any(|v| v.entity_id == tnt_cart),
        "Burning arrow hitting TntMinecart must immediately detonate and destroy it"
    );

    // 6. Dead and sleeping throwers cannot teleport. A pearl cannot hurt the struck player.
    players.get_mut(&1).unwrap().is_dead = true;
    let dead_pearl_eid = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: dead_pearl_eid,
        kind: ProjectileKind::EnderPearl,
        owner_conn_id: 1,
        dimension: 0,
        x: 1.0,
        y: 6.0,
        z: 1.0,
        vx: 0.5,
        vy: 0.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 0.0,
        gravity: 0.03,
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
        can_pickup: false,
        ticks_in_ground: 0,
    });
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert!(
        world.projectiles.is_empty(),
        "EnderPearl must immediately vanish when thrower is dead (EntityEnderPearl.java:83-85)"
    );
    // Sleeping thrower does not teleport on pearl impact!
    players.get_mut(&1).unwrap().is_dead = false;
    players.get_mut(&1).unwrap().sleeping = true;
    players.get_mut(&1).unwrap().x = 0.5;
    let sleep_pearl = ActiveProjectile {
        entity_id: next_eid,
        kind: ProjectileKind::EnderPearl,
        owner_conn_id: 1,
        dimension: 0,
        x: 12.0,
        y: 5.0,
        z: 0.5,
        vx: 0.0,
        vy: -1.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 0.0,
        gravity: 0.03,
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
        can_pickup: false,
        ticks_in_ground: 0,
    };
    next_eid += 1;
    world.projectiles.push(sleep_pearl);
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert!(
        (players[&1].x - 0.5).abs() < 1e-6,
        "Sleeping player must NOT be teleported by EnderPearl (EntityEnderPearl.java:56)"
    );
    players.get_mut(&1).unwrap().sleeping = false;
    // Pearl enters Bob's expanded hitbox this tick. Alice teleports to its pre-move origin.
    players.get_mut(&2).unwrap().hurt_resistant_ticks = 0;
    let pvp_pearl = ActiveProjectile {
        entity_id: next_eid,
        kind: ProjectileKind::EnderPearl,
        owner_conn_id: 1,
        dimension: 0,
        x: 9.5,
        y: 5.0,
        z: 0.5,
        vx: 1.0,
        vy: 0.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 0.0,
        gravity: 0.03,
        drag: 0.99,
        age_ticks: 1,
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
    };
    next_eid += 1;
    world.projectiles.push(pvp_pearl);
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert_eq!(players[&2].hurt_resistant_ticks, 0);
    assert_eq!((players[&1].x, players[&1].y), (9.5, 5.0));

    // 7. EntityItem: Blaze Rod -> achievement.blazeRod, thrown Diamond -> achievement.diamondsToYou, pickup_delay=32767 infinite & no-merge.
    world.dropped_items.clear();
    players.get_mut(&1).unwrap().x = 2.0;
    players.get_mut(&1).unwrap().y = 4.0;
    players.get_mut(&1).unwrap().z = 2.0;
    players.get_mut(&2).unwrap().x = 2.0;
    players.get_mut(&2).unwrap().y = 4.0;
    players.get_mut(&2).unwrap().z = 2.0;
    spawn_dropped_item_from_player(1, ItemStack::new(264, 1, 0), &mut world, &players, &mut next_eid);
    // Move thrown diamond onto Bob & zero pickup delay so Bob picks up Alice's diamond!
    let thrown_diamond = world.dropped_items.last_mut().unwrap();
    thrown_diamond.x = 2.0;
    thrown_diamond.y = 4.5;
    thrown_diamond.z = 2.0;
    thrown_diamond.pickup_delay = 0;
    players.get_mut(&1).unwrap().x = 20.0; // Move Alice away so Bob collects it
    spawn_dropped_item_at_in_dim(0, 2.0, 4.5, 2.0, ItemStack::new(369, 1, 0), 0, &mut world, &players, &mut next_eid);
    // Infinite pickup delay (32767) item must NOT decrement or merge!
    spawn_dropped_item_at_in_dim(0, 25.0, 4.5, 25.0, ItemStack::new(4, 1, 0), 32767, &mut world, &players, &mut next_eid);
    spawn_dropped_item_at_in_dim(0, 25.0, 4.5, 25.0, ItemStack::new(4, 1, 0), 0, &mut world, &players, &mut next_eid);
    tick_dropped_items(&mut world, &mut players);
    assert_eq!(
        players[&2].achievements.get("achievement.blazeRod").copied(),
        Some(1),
        "Picking up Blaze Rod must grant achievement.blazeRod (EntityItem.java:272-274)"
    );
    assert_eq!(
        players[&1].achievements.get("achievement.diamondsToYou").copied(),
        Some(1),
        "Another player picking up Alice's thrown Diamond must grant Alice achievement.diamondsToYou"
    );
    let inf_items: Vec<_> = world.dropped_items.iter().filter(|d| d.stack.item_id == 4).collect();
    assert_eq!(inf_items.len(), 2, "Item with pickup_delay == 32767 must NOT merge");
    assert!(
        inf_items.iter().any(|d| d.pickup_delay == 32767),
        "pickup_delay == 32767 (infinite) must NEVER decrement"
    );

    // 8. EntitySmallFireball.onImpact strictly checks air (not water!).
    world.set_block(BlockPos::new(14, 4, 14), 9 << 4); // Water
    world.set_block(BlockPos::new(15, 4, 14), 1 << 4); // Solid Stone wall
    world.projectiles.push(ActiveProjectile {
        entity_id: next_eid,
        kind: ProjectileKind::Fireball,
        owner_conn_id: 0,
        dimension: 0,
        x: 14.5,
        y: 4.5,
        z: 14.5,
        vx: 1.0,
        vy: 0.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 0.0,
        gravity: 0.0,
        drag: 0.95,
        age_ticks: 0,
        potion_damage: 0,
        bow_power: 0, // SmallFireball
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
    next_eid += 1;
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(BlockPos::new(14, 4, 14)) >> 4,
        9,
        "SmallFireball must strictly check isAirBlock and NEVER overwrite Water with Fire (EntitySmallFireball.java:46)"
    );

    // 9. EntityEnderCrystal.onUpdate continuously re-ignites fire in The End (dimension == 1).
    let _ = world.get_or_generate_chunk_in_dim(1, 0, 0);
    let cpos = BlockPos::new(2, 65, 2);
    world.set_block_in_dim(1, cpos, 0);
    world.ender_crystals.push(EnderCrystal {
        entity_id: next_eid,
        dimension: 1,
        x: 2.5,
        y: 65.0,
        z: 2.5,
    });
    tick_ender_crystals(&mut world, &players);
    assert_eq!(
        world.get_block_in_dim(1, cpos) >> 4,
        51,
        "EnderCrystal in The End must continuously re-ignite fire at its base block (EntityEnderCrystal.java:49-51)"
    );
}

fn ranged_fixture_projectile(kind: ProjectileKind, id: i32, x: f64, vx: f64) -> ActiveProjectile {
    ActiveProjectile {
        entity_id: id,
        kind,
        owner_conn_id: 1,
        dimension: 0,
        x,
        y: 65.0,
        z: 0.5,
        vx,
        vy: 0.0,
        vz: 0.0,
        yaw: -90.0,
        pitch: 0.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 0,
        potion_damage: 16396,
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
    }
}

#[test]
fn ranged_java189_ally_intercept_and_splash_center() {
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
    let (a, _) = make_wave8_player(1, 10, "Archer", 0, 0.5, 64.0, 0.5);
    let (b, rx) = make_wave8_player(2, 11, "Ally", 0, 4.5, 64.0, 0.5);
    let (c, _) = make_wave8_player(3, 12, "Enemy", 0, 6.5, 64.0, 0.5);
    let mut players = HashMap::from([(1, a), (2, b), (3, c)]);
    let mut next = 500;
    world.teams.insert(
        "blue".into(),
        ScoreboardTeam {
            display_name: "blue".into(),
            prefix: String::new(),
            suffix: String::new(),
            friendly_fire: false,
            see_friendly_invisibles: true,
            name_tag_visibility: "always".into(),
            death_message_visibility: "always".into(),
            color: -1,
            members: HashSet::from(["Archer".to_string(), "Ally".to_string()]),
        },
    );
    world.projectiles.push(ranged_fixture_projectile(ProjectileKind::Arrow, 40, 3.5, 3.0));
    tick_projectiles(&mut world, &mut players, &mut next);
    assert_eq!(players[&2].health, 20.0);
    assert_eq!(players[&3].health, 20.0);
    assert_eq!(world.projectiles[0].x, 6.5);
    world.projectiles.clear();

    world.projectiles.push(ranged_fixture_projectile(ProjectileKind::SplashPotion, 41, 3.5, 0.5));
    tick_projectiles(&mut world, &mut players, &mut next);
    assert_eq!(players[&2].health, 20.0);
    assert_eq!(players[&3].health, 19.0);
    assert!(world.projectiles.is_empty());
    world.teams.get_mut("blue").unwrap().friendly_fire = true;
    while rx.try_recv().is_ok() {}
    world.projectiles.push(ranged_fixture_projectile(ProjectileKind::SplashPotion, 42, 3.5, 0.5));
    tick_projectiles(&mut world, &mut players, &mut next);
    assert_eq!(players[&2].health, 14.0);
    assert!(rx.try_iter().any(|cmd| {
        let WriterCmd::Send(pkt) = cmd else { return false };
        matches!(
            ServerPacket::decode(pkt.id, &pkt.payload),
            Ok(ServerPacket::EntityVelocity { entity_id: 11, vx: 3200, vy: 3200, .. })
        )
    }));
}

#[test]
fn ranged_java189_burning_arrow_rebound_and_thin_cover() {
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
    let (a, _) = make_wave8_player(1, 10, "Archer", 0, 0.5, 64.0, 0.5);
    let (mut b, _) = make_wave8_player(2, 11, "Target", 0, 4.5, 64.0, 0.5);
    b.health = 9.0;
    b.hurt_resistant_ticks = 20;
    let mut players = HashMap::from([(1, a), (2, b)]);
    let mut next = 500;
    world.player_extra.entry(2).or_default().last_damage = 11.0;
    let mut arrow = ranged_fixture_projectile(ProjectileKind::Arrow, 45, 3.5, 2.0);
    arrow.bow_flame = true;
    world.projectiles.push(arrow);
    world.projectile_critical.insert(45);
    tick_projectiles(&mut world, &mut players, &mut next);
    assert_eq!(players[&2].health, 9.0);
    assert!(players[&2].fire_ticks > 0);
    assert!(world.projectile_critical.contains(&45));
    let bounced = &world.projectiles[0];
    assert!((bounced.x - 3.3).abs() < 1e-6);
    assert!((bounced.vx + 0.198).abs() < 1e-6);
    assert!((bounced.vy + 0.05).abs() < 1e-6);

    players.remove(&2);
    world.projectiles.clear();
    world.set_block(BlockPos::new(4, 64, 0), 44 << 4);
    for (id, y, stuck) in [(46, 64.75, false), (47, 64.25, true)] {
        let mut arrow = ranged_fixture_projectile(ProjectileKind::Arrow, id, 3.5, 2.0);
        arrow.y = y;
        world.projectiles.push(arrow);
        tick_projectiles(&mut world, &mut players, &mut next);
        let arrow = world.projectiles.pop().unwrap();
        assert_eq!(arrow.in_ground, stuck);
        assert!((arrow.x - if stuck { 3.95 } else { 5.5 }).abs() < 1e-6);
    }
}

#[test]
fn ranged_java189_infinity_needs_arrow_at_draw_not_release() {
    for (available, infinity, fires) in [(false, true, false), (true, false, false), (true, true, true)] {
        let mut world = ServerWorld::new(
            IntegratedServerConfig {
                superflat: true,
                gamemode: 0,
                ..Default::default()
            },
            Arc::new(SuperflatChunkProvider),
            None,
        );
        let (mut p, _) = make_wave8_player(1, 10, "Archer", 0, 0.5, 64.0, 0.5);
        let mut bow = ItemStack::new(261, 1, 0);
        if infinity {
            let mut effect = NbtCompound::new();
            effect.set_short("id", 51);
            effect.set_short("lvl", 1);
            let mut tag = NbtCompound::new();
            tag.set_list("ench", vec![NbtTag::Compound(effect)]);
            bow.nbt = Some(tag);
        }
        p.inventory[36] = Some(bow.clone());
        p.inventory[37] = available.then(|| ItemStack::new(262, 1, 0));
        let mut players = HashMap::from([(1, p)]);
        let mut next = 100;
        handle_use_item_in_air(1, 36, &bow, &mut world, &mut players, &mut next);
        assert_eq!(players[&1].item_use_start_tick.is_some(), available);
        players.get_mut(&1).unwrap().inventory[37] = None;
        world.world_age += 20;
        handle_player_digging(1, 5, BlockPos::new(0, 0, 0), &mut world, &mut players, &mut next);
        assert_eq!(!world.projectiles.is_empty(), fires);
        assert_eq!(players[&1].inventory[36].as_ref().unwrap().damage, i16::from(fires));
        assert_eq!(players[&1].stats_use_item.get(&261).copied().unwrap_or(0), i32::from(fires));
    }
}

#[test]
fn creatures_java189_splash_healing_and_status_reach_endermen_and_dragons() {
    for mob_type in [58, 63] {
        let mut world = ServerWorld::new(
            IntegratedServerConfig {
                superflat: true,
                gamemode: 0,
                ..Default::default()
            },
            Arc::new(SuperflatChunkProvider),
            None,
        );
        let mut players = HashMap::new();
        let mut next = 100;
        let id = spawn_server_mob_in_dim(mob_type, 0, 5.5, 4.0, 5.5, &mut world, &players, &mut next).unwrap();
        world.mobs.iter_mut().find(|m| m.entity_id == id).unwrap().hp = 12.0;
        for (effect, ticks) in [(6, 1), (5, 800), (7, 1)] {
            let mut proj = ranged_fixture_projectile(ProjectileKind::SplashPotion, 80, 5.5, 0.0);
            proj.y = 4.0;
            proj.z = 5.5;
            proj.owner_conn_id = 0;
            world.projectile_custom_potions.insert(80, vec![valkyria_nbt::combat_and_enchants::CustomPotionEffect {
                id: effect,
                amplifier: 0,
                duration_ticks: ticks,
                ambient: false,
                show_particles: true,
            }]);
            trigger_splash_potion_impact(
                &proj, BlockPos::new(5, 4, 5), 5.5, 4.0, 5.5, None, Some(id), None,
                &mut world, &mut players, &mut next,
            );
            let mob = world.mobs.iter().find(|m| m.entity_id == id).unwrap();
            assert_eq!(mob.hp, 16.0);
            if effect == 5 {
                assert_eq!(world.mob_extra[&id].effects[&5].duration, 800);
                assert_eq!((mob.x, mob.z), (5.5, 5.5));
            }
        }
    }
}
