use super::*;

#[test]
fn wave5_astar_pathfinding_breeding_and_wolf_taming() {
    // 1. Direct bounded A* 3D pathfinding tests: wall bypass, 1-block climb, lava/drop avoidance, doors, water!
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    // Build a 3-high wall along x = 2, z = -1..=1
    for z in -1..=1 {
        for y in 4..=6 {
            world.set_block(BlockPos::new(2, y, z), block_states::STONE);
        }
    }
    let path_wall = find_path_astar(
        &mut world,
        0,
        BlockPos::new(0, 4, 0),
        BlockPos::new(4, 4, 0),
        false,
    );
    assert!(!path_wall.is_empty(), "A* must find path around solid wall");
    assert_eq!(*path_wall.last().unwrap(), BlockPos::new(4, 4, 0));
    for wp in &path_wall {
        assert!(
            !(wp.x == 2 && (-1..=1).contains(&wp.z) && wp.y == 4),
            "A* path must not walk through solid wall: {wp:?}"
        );
    }

    // 1-block climb: place single stone block at (10, 4, 0), path from (9, 4, 0) to (10, 5, 0)
    world.set_block(BlockPos::new(10, 4, 0), block_states::STONE);
    let path_step = find_path_astar(
        &mut world,
        0,
        BlockPos::new(9, 4, 0),
        BlockPos::new(10, 5, 0),
        false,
    );
    assert_eq!(
        path_step.last().copied(),
        Some(BlockPos::new(10, 5, 0)),
        "A* must climb 1-block ledge"
    );

    // Lava avoidance: put lava at (20, 4, 0)
    world.set_block(BlockPos::new(20, 4, 0), 11 << 4);
    let path_lava = find_path_astar(
        &mut world,
        0,
        BlockPos::new(19, 4, 0),
        BlockPos::new(21, 4, 0),
        false,
    );
    assert!(!path_lava.is_empty(), "A* must route around lava");
    assert!(
        !path_lava.contains(&BlockPos::new(20, 4, 0)),
        "A* must avoid lava block"
    );

    // Wooden door opening: closed wooden door at (30, 4, 0) surrounded by walls
    for z in -2..=2 {
        for y in 4..=6 {
            world.set_block(BlockPos::new(30, y, z), block_states::STONE);
        }
    }
    world.set_block(BlockPos::new(30, 4, 0), 64 << 4);
    world.set_block(BlockPos::new(30, 5, 0), (64 << 4) | 8);
    let path_door = find_path_astar(
        &mut world,
        0,
        BlockPos::new(29, 4, 0),
        BlockPos::new(31, 4, 0),
        true,
    );
    assert!(
        path_door.contains(&BlockPos::new(30, 4, 0)),
        "A* with can_open_doors=true must route through closed wooden door"
    );

    // 2. Live Breeding (`EntityAIMate`) & Wolf Taming (`EntityTameable`) over Protocol 47!
    let cfg = IntegratedServerConfig {
        world_name: "Wave 5 AI".to_string(),
        seed: 42,
        gamemode: 0,
        difficulty: 2,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Breeder").unwrap();
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08");

    // Summon 2 Cows next to each other and feed both Wheat (296) -> Baby Cow (`S1C` index 12 < 0) + XP orb!
    client
        .send(ClientPacket::ChatMessage("/summon Cow 1 4 1".to_string()))
        .unwrap();
    let cow1 = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { mob_type: 92, .. })
    })
    .expect("cow 1")
    {
        ServerPacket::SpawnMob { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };
    client
        .send(ClientPacket::ChatMessage("/summon Cow 2 4 1".to_string()))
        .unwrap();
    let cow2 = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { entity_id, mob_type: 92, .. } if *entity_id != cow1)
    })
    .expect("cow 2")
    {
        ServerPacket::SpawnMob { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };
    client
        .send(ClientPacket::ChatMessage("/give @p wheat 4".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 296)
    })
    .expect("got wheat");
    client
        .send(ClientPacket::UseEntity {
            target_id: cow1,
            action: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| matches!(
            p,
            ServerPacket::Particles { particle_id: 34, .. }
        ))
        .is_some(),
        "Feeding Cow Wheat must emit heart particles (S2A id=34)"
    );
    client
        .send(ClientPacket::UseEntity {
            target_id: cow2,
            action: 0,
        })
        .unwrap();

    let mut saw_baby_age = false;
    let mut saw_breed_xp = false;
    // Vanilla `EntityAIMate.spawnBabyDelay` requires 60 ticks (3.0s) once mates are adjacent,
    // plus approach ticks; allow 6s so parallel test load never races the 3.0s boundary.
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline && !(saw_baby_age && saw_breed_xp) {
        if let Some(pkt) = client.try_recv() {
            match pkt {
                ServerPacket::EntityMetadata { entries, .. } => {
                    if entries.iter().any(|e| {
                        e.index == 12
                            && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(v) if v < 0)
                    }) {
                        saw_baby_age = true;
                    }
                }
                ServerPacket::SpawnXpOrb { .. } => {
                    saw_breed_xp = true;
                }
                _ => {}
            }
        }
    }
    assert!(saw_baby_age, "Breeding two Cows must spawn a baby with S1C age metadata < 0");
    assert!(saw_breed_xp, "Breeding must spawn an XP orb");

    // Wolf Taming: summon Wolf (95), feed Bones (352) until S1C index 16 bit 0x04 is set,
    // then toggle sitting (0x01), then dye collar (S1C index 20)!
    client
        .send(ClientPacket::ChatMessage("/summon Wolf -1 4 1".to_string()))
        .unwrap();
    let wolf_eid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { mob_type: 95, .. })
    })
    .expect("wolf")
    {
        ServerPacket::SpawnMob { entity_id, .. } => entity_id,
        _ => unreachable!(),
    };
    client
        .send(ClientPacket::ChatMessage("/give @p bone 32".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 352)
    })
    .expect("got bones");
    client.send(ClientPacket::HeldItemChange(1)).unwrap();

    let mut tamed = false;
    for _ in 0..24 {
        client
            .send(ClientPacket::UseEntity {
                target_id: wolf_eid,
                action: 0,
            })
            .unwrap();
        if recv_matching(&client, Duration::from_millis(250), |p| {
            matches!(
                p,
                ServerPacket::EntityMetadata { entity_id, entries }
                    if *entity_id == wolf_eid
                        && entries.iter().any(|e| {
                            e.index == 16
                                && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(b) if (b & 0x04) != 0)
                        })
            )
        })
        .is_some()
        {
            tamed = true;
            break;
        }
    }
    assert!(tamed, "Right-clicking Wolf with Bones must tame it (`S1C` index 16 bit 0x04)");

    // Vanilla `EntityWolf.java:328`: newly tamed Wolf starts sitting (`0x05`); right-click toggles stand (`0x04`)!
    client.send(ClientPacket::HeldItemChange(8)).unwrap();
    client
        .send(ClientPacket::UseEntity {
            target_id: wolf_eid,
            action: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::EntityMetadata { entity_id, entries }
                    if *entity_id == wolf_eid
                        && entries.iter().any(|e| {
                            e.index == 16
                                && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(b) if (b & 0x05) == 0x04)
                        })
            )
        })
        .is_some(),
        "Right-clicking sitting tamed Wolf must toggle standing (`S1C` index 16 bit 0x01 cleared)"
    );
    // Second right-click toggles back to sitting (`0x05`)!
    client
        .send(ClientPacket::UseEntity {
            target_id: wolf_eid,
            action: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::EntityMetadata { entity_id, entries }
                    if *entity_id == wolf_eid
                        && entries.iter().any(|e| {
                            e.index == 16
                                && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(b) if (b & 0x05) == 0x05)
                        })
            )
        })
        .is_some(),
        "Right-clicking tamed Wolf must toggle sitting (`S1C` index 16 bit 0x01)"
    );

    // Dye tamed Wolf collar (351:4 = Lapis Blue -> `EntityWolf.setCollarColor` stores `getDyeDamage() == 4` in DW 20)
    client
        .send(ClientPacket::ChatMessage("/give @p dye 1 4".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 351)
    })
    .expect("got dye");
    client.send(ClientPacket::HeldItemChange(2)).unwrap();
    client
        .send(ClientPacket::UseEntity {
            target_id: wolf_eid,
            action: 0,
        })
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::EntityMetadata { entity_id, entries }
                    if *entity_id == wolf_eid
                        && entries.iter().any(|e| {
                            e.index == 20
                                && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(4))
                        })
            )
        })
        .is_some(),
        "Using Dye on tamed Wolf must update collar color (`S1C` index 20)"
    );

    drop(client);
    handle.shutdown();
}

#[test]
fn bug3_villager_jumps_up_one_block_ledge() {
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
    let (p1, _rx1) = make_wave8_player(1, 10, "Watcher", 0, 0.5, 4.0, 0.5);
    players.insert(1, p1);
    let mut next_eid = 700;

    // Place a 1-block-tall stone ledge starting at x = 11, y = 4 (so top surface is y = 5)
    for bx in 11..=14 {
        world.set_block(BlockPos::new(bx, 4, 10), 1 << 4);
    }
    let v_eid =
        spawn_server_mob_in_dim(120, 0, 10.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(v) = world.mobs.iter_mut().find(|m| m.entity_id == v_eid) {
        v.on_ground = true;
        v.yaw = -90.0; // Facing +X toward the 1-block stone step at x = 11
        v.head_yaw = -90.0;
        v.ai_timer = 100;
        v.wander_dir = (1.0, 0.0); // Walk strictly +X into the 1-block stone step at x = 11
    }

    for _ in 0..25 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }

    let v = world
        .mobs
        .iter()
        .find(|m| m.entity_id == v_eid)
        .expect("villager alive");
    assert!(
        v.y >= 4.95 && v.x >= 11.0,
        "Villager walking +X against 1-block stone step at x=11 must jump onto y+1 (5.0) and cross x>=11; got x={}, y={}, wander_dir={:?}",
        v.x,
        v.y,
        v.wander_dir
    );
}

#[test]
fn vanilla_ai_1to1_entity_ai_tasks_mutex_preemption_and_tick_rate() {
    struct MockLifecycle {
        allow_panic: bool,
        started: Vec<VanillaAiGoal>,
        reset: Vec<VanillaAiGoal>,
        updated: Vec<VanillaAiGoal>,
    }
    impl VanillaGoalLifecycle for MockLifecycle {
        fn should_execute(&mut self, goal: VanillaAiGoal) -> bool {
            match goal {
                VanillaAiGoal::Panic { .. } => self.allow_panic,
                VanillaAiGoal::Swim
                | VanillaAiGoal::Wander { .. }
                | VanillaAiGoal::WatchClosest { .. } => true,
                _ => false,
            }
        }
        fn continue_executing(&mut self, goal: VanillaAiGoal) -> bool {
            self.should_execute(goal)
        }
        fn start_executing(&mut self, goal: VanillaAiGoal) {
            self.started.push(goal);
        }
        fn reset_task(&mut self, goal: VanillaAiGoal) {
            self.reset.push(goal);
        }
        fn update_task(&mut self, goal: VanillaAiGoal) {
            self.updated.push(goal);
        }
    }

    let mut sched = VanillaTaskScheduler::new();
    assert_eq!(sched.tick_rate, 3, "Vanilla EntityAITasks tickRate must be 3");
    sched.add_task(0, VanillaAiGoal::Swim); // mutex SWIM (4)
    sched.add_task(1, VanillaAiGoal::Panic { speed_mult: 1.5 }); // mutex MOVE (1)
    sched.add_task(5, VanillaAiGoal::Wander { speed_mult: 1.0, chance: 120 }); // mutex MOVE (1)
    sched.add_task(6, VanillaAiGoal::WatchClosest { max_dist: 8.0 }); // mutex LOOK (2)

    let mut lc = MockLifecycle {
        allow_panic: false,
        started: Vec::new(),
        reset: Vec::new(),
        updated: Vec::new(),
    };

    // Tick 0 (setup): Swim (SWIM=4) + Wander (MOVE=1) + WatchClosest (LOOK=2) MUST all run concurrently!
    sched.on_update_tasks(&mut lc);
    assert!(sched.is_goal_active(|g| matches!(g, VanillaAiGoal::Swim)));
    assert!(sched.is_goal_active(|g| matches!(g, VanillaAiGoal::Wander { .. })));
    assert!(sched.is_goal_active(|g| matches!(g, VanillaAiGoal::WatchClosest { .. })));

    // Enable Panic (priority 1, mutex MOVE=1). On ticks 1 & 2 (non-setup ticks), Panic waits;
    // on tick 3 (setup tick), Panic MUST preempt lower-priority Wander (priority 5, MOVE=1)
    // while Swim (SWIM=4) & WatchClosest (LOOK=2) remain active!
    lc.allow_panic = true;
    sched.on_update_tasks(&mut lc); // tick 1
    sched.on_update_tasks(&mut lc); // tick 2
    assert!(!sched.is_goal_active(|g| matches!(g, VanillaAiGoal::Panic { .. })));
    sched.on_update_tasks(&mut lc); // tick 3 (setup!)
    assert!(sched.is_goal_active(|g| matches!(g, VanillaAiGoal::Panic { .. })));
    assert!(!sched.is_goal_active(|g| matches!(g, VanillaAiGoal::Wander { .. })));
    assert!(sched.is_goal_active(|g| matches!(g, VanillaAiGoal::Swim)));
    assert!(sched.is_goal_active(|g| matches!(g, VanillaAiGoal::WatchClosest { .. })));
    assert!(lc.reset.iter().any(|g| matches!(g, VanillaAiGoal::Wander { .. })));
}

#[test]
fn vanilla_ai_1to1_hurt_by_target_mob_infighting_and_creeper_music_disc() {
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
    let mut next_eid = 900;

    let skel_eid = spawn_server_mob_in_dim(51, 0, 10.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let creep_eid = spawn_server_mob_in_dim(50, 0, 14.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();

    // Prime AI controllers
    tick_mobs(&mut world, &mut players, &mut next_eid);

    // Fire a Skeleton-owned arrow directly into the Creeper!
    let arrow_eid = next_eid;
    next_eid += 1;
    world.projectile_shooters.insert(arrow_eid, (skel_eid, 51));
    world.projectiles.push(ActiveProjectile {
        entity_id: arrow_eid,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 0,
        dimension: 0,
        x: 13.8,
        y: 4.8,
        z: 10.5,
        vx: 1.4,
        vy: 0.0,
        vz: 0.0,
        yaw: -90.0,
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

    tick_projectiles(&mut world, &mut players, &mut next_eid);
    for _ in 0..6 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }

    // Verify Creeper retaliated against the Skeleton via EntityAIHurtByTarget!
    let creep_ai = world.mob_ai.get(&creep_eid).expect("creeper AI present");
    assert_eq!(
        creep_ai.attack_target,
        Some(VanillaAiTarget::Mob(skel_eid)),
        "Creeper shot by Skeleton must retaliate against Skeleton via EntityAIHurtByTarget"
    );

    // Lower Creeper HP and kill it with a Skeleton arrow -> MUST drop a Music Disc (2256..=2267)!
    if let Some(c) = world.mobs.iter_mut().find(|m| m.entity_id == creep_eid) {
        c.hp = 1.0;
        c.hurt_ticks = 0;
    }
    let arrow2_eid = next_eid;
    next_eid += 1;
    let (cx, cy, cz) = world
        .mobs
        .iter()
        .find(|m| m.entity_id == creep_eid)
        .map(|m| (m.x, m.y, m.z))
        .unwrap();
    world.projectile_shooters.insert(arrow2_eid, (skel_eid, 51));
    world.projectiles.push(ActiveProjectile {
        entity_id: arrow2_eid,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 0,
        dimension: 0,
        x: cx - 0.5,
        y: cy + 0.8,
        z: cz,
        vx: 1.5,
        vy: 0.0,
        vz: 0.0,
        yaw: -90.0,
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
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    // Complete 20-tick vanilla death animation
    for _ in 0..25 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        world
            .dropped_items
            .iter()
            .any(|d| (2256..=2267).contains(&d.stack.item_id)),
        "Creeper killed by Skeleton arrow must drop a vanilla Music Disc (2256..=2267)"
    );
}

#[test]
fn vanilla_ai_1to1_zombie_hunts_and_infects_villager_on_hard() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            difficulty: 3, // Hard -> 100% Zombie Villager infection!
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    world.time_of_day = 18_000; // Night so Zombie doesn't burn
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let mut next_eid = 1100;

    let z_eid = spawn_server_mob_in_dim(54, 0, 10.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let v_eid = spawn_server_mob_in_dim(120, 0, 11.8, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(v) = world.mobs.iter_mut().find(|m| m.entity_id == v_eid) {
        v.hp = 2.0; // 1 hit from Zombie on Hard kills & infects!
    }

    for _ in 0..35 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }

    assert!(
        !world.mobs.iter().any(|m| m.entity_id == v_eid),
        "Villager must be killed by Zombie"
    );
    let infected = world.mobs.iter().find(|m| {
        m.mob_type == 54
            && m.entity_id != z_eid
            && world
                .mob_extra
                .get(&m.entity_id)
                .is_some_and(|e| e.is_zombie_villager)
    });
    assert!(
        infected.is_some(),
        "Zombie killing Villager on Hard must infect it into a Zombie Villager (is_zombie_villager = true)"
    );
}

#[test]
fn vanilla_ai_1to1_aabb_collision_and_ice_slipperiness_physics() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let mut next_eid = 1300;

    // 1. Wide Horse (width = 1.4, half_w = 0.7) MUST NOT pass through a 1-block-wide doorway at x = 11, z = 10
    for by in 4..=6 {
        world.set_block(BlockPos::new(11, by, 9), 1 << 4);
        world.set_block(BlockPos::new(11, by, 11), 1 << 4);
    }
    let h_eid = spawn_server_mob_in_dim(100, 0, 9.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(h) = world.mobs.iter_mut().find(|m| m.entity_id == h_eid) {
        h.yaw = -90.0; // Facing +X
        h.vx = 0.35;
    }
    let mut opened = None;
    for _ in 0..10 {
        let mut h = world.mobs.remove(0);
        h.vx = 0.25;
        step_mob_vanilla_physics(
            &mut h, 1.4, 1.6, 0.0, 0.0, 0.0, false, false, false, false,
            false, false, false, false, &mut world, &players, &mut opened,
        );
        world.mobs.push(h);
    }
    let horse = &world.mobs[0];
    assert!(
        horse.x < 10.35,
        "1.4-wide Horse must be blocked by 1-block-wide doorway (full 3D AABB); got x={}",
        horse.x
    );

    // 2. Ice (79) slipperiness (`0.98 * 0.91 = 0.8918`) retains much more sliding momentum than Stone (`0.6 * 0.91 = 0.546`)!
    for bx in 20..=30 {
        world.set_block(BlockPos::new(bx, 3, 20), 79 << 4); // Ice floor
        world.set_block(BlockPos::new(bx, 3, 25), 1 << 4);  // Stone floor
    }
    let ice_eid = spawn_server_mob_in_dim(90, 0, 21.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
    let stone_eid = spawn_server_mob_in_dim(90, 0, 21.5, 4.0, 25.5, &mut world, &players, &mut next_eid).unwrap();
    let mut ice_mob = world.mobs.iter().find(|m| m.entity_id == ice_eid).unwrap().clone();
    let mut stone_mob = world.mobs.iter().find(|m| m.entity_id == stone_eid).unwrap().clone();
    ice_mob.vx = 0.30;
    stone_mob.vx = 0.30;
    ice_mob.on_ground = true;
    stone_mob.on_ground = true;
    for _ in 0..8 {
        step_mob_vanilla_physics(
            &mut ice_mob, 0.9, 0.9, 0.0, 0.0, 0.0, false, false, false, false,
            false, false, false, false, &mut world, &players, &mut opened,
        );
        step_mob_vanilla_physics(
            &mut stone_mob, 0.9, 0.9, 0.0, 0.0, 0.0, false, false, false, false,
            false, false, false, false, &mut world, &players, &mut opened,
        );
    }
    assert!(
        ice_mob.x > stone_mob.x + 0.8,
        "Mob sliding on Ice (slip=0.98) must slide farther than on Stone (slip=0.6): ice_x={}, stone_x={}",
        ice_mob.x,
        stone_mob.x
    );
}

#[test]
fn vanilla_ai_1to1_village_collection_and_follow_parent_and_rabbit_hop() {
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
    let mut next_eid = 1500;

    // 1. Build a roofed wooden door at (10, 4, 10) with roof on +X side -> VillageCollection must register it!
    world.set_block(BlockPos::new(10, 4, 10), 64 << 4);
    world.set_block(BlockPos::new(10, 5, 10), (64 << 4) | 8);
    for bx in 11..=14 {
        world.set_block(BlockPos::new(bx, 6, 10), 5 << 4); // Oak planks roof on +X side
    }
    let _v_eid = spawn_server_mob_in_dim(120, 0, 9.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let mut vc = std::mem::take(&mut world.village_collection);
    for _ in 0..20 {
        vc.tick(&mut world, &players, &mut next_eid);
    }
    world.village_collection = vc;
    let village = world
        .village_collection
        .nearest_village(0, BlockPos::new(10, 4, 10), 16)
        .expect("VillageCollection must detect roofed wooden door as a Village");
    assert_eq!(village.doors.len(), 1);
    assert_eq!(village.doors[0].inside_dx, 1, "Inside direction must point under roof (+X)");

    // 2. Baby Cow follows Adult Cow via EntityAIFollowParent!
    let _adult = spawn_server_mob_in_dim(92, 0, 30.5, 4.0, 30.5, &mut world, &players, &mut next_eid).unwrap();
    let baby_eid = spawn_server_mob_in_dim(92, 0, 24.5, 4.0, 30.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(b) = world.mobs.iter_mut().find(|m| m.entity_id == baby_eid) {
        b.is_baby = true;
        b.growth_ticks = -24_000;
    }
    let start_dist = 6.0;
    for _ in 0..35 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let baby = world.mobs.iter().find(|m| m.entity_id == baby_eid).unwrap();
    let adult = world.mobs.iter().find(|m| m.mob_type == 92 && !m.is_baby).unwrap();
    let end_dist = ((baby.x - adult.x).powi(2) + (baby.z - adult.z).powi(2)).sqrt();
    assert!(
        end_dist < start_dist - 1.0,
        "Baby cow must follow parent via EntityAIFollowParent (start_dist={start_dist}, end_dist={end_dist})"
    );
}

#[test]
fn vanilla_ai_1to1_diagonal_walk_string_pulling_has_zero_zigzag() {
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
    let mut next_eid = 1700;

    let cow_eid = spawn_server_mob_in_dim(92, 0, 5.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    // Pre-orient cow roughly toward (13.5, 11.5) and assign a diagonal Wander goal directly.
    let target = BlockPos::new(13, 4, 11);
    let expected_yaw = (6.0_f64.atan2(8.0).to_degrees() as f32) - 90.0; // -53.13 deg
    if let Some(c) = world.mobs.iter_mut().find(|m| m.entity_id == cow_eid) {
        c.yaw = expected_yaw;
        c.head_yaw = expected_yaw;
    }
    let mut ai = MobAiController::new_for_mob(92, false);
    ai.active_goal_pos = Some(target);
    ai.active_goal_speed = 1.0;
    ai.active_goal_timer = 150;
    for entry in &mut ai.tasks.entries {
        if matches!(entry.goal, VanillaAiGoal::Wander { .. }) {
            entry.active = true;
        }
    }
    world.mob_ai.insert(cow_eid, ai);

    let mut max_yaw_deviation = 0.0f32;
    for _ in 0..45 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
        let cow = world.mobs.iter().find(|m| m.entity_id == cow_eid).unwrap();
        let dev = wrap_deg_180(cow.yaw - expected_yaw).abs();
        if dev > max_yaw_deviation {
            max_yaw_deviation = dev;
        }
    }
    let cow = world.mobs.iter().find(|m| m.entity_id == cow_eid).unwrap();
    assert!(
        cow.x > 8.0 && cow.z > 7.2,
        "Cow must make steady diagonal progress toward (13.5, 11.5); got ({}, {})",
        cow.x,
        cow.z
    );
    assert!(
        max_yaw_deviation < 5.0,
        "PathNavigateGround string-pulling must walk straight diagonally with zero 90-degree zigzagging; max_yaw_dev={max_yaw_deviation}"
    );
}

#[test]
fn pass24_ai_tasks_and_pathfinding_1to1_parity() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            difficulty: 3,
            ..IntegratedServerConfig::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 1001, "Steve", 0, 0.5, 4.0, 0.5);
    p1.gamemode = 0;
    players.insert(1, p1);
    let mut next_eid = 8001i32;

    // 1. Exact `EntityAIBase.isInterruptible()` (`EntityAIBase.java:12-14`): always true!
    assert!(VanillaAiGoal::EatGrass.is_interruptible());
    assert!(VanillaAiGoal::LeapAtTarget { leap_y: 0.4 }.is_interruptible());

    // 2. Exact `EntityAINearestAttackableTarget.java:48-57`: sneaking (*0.8) & invisibility (*0.7*max(vis,0.1))!
    // Skeleton follow range = 16.0 -> sneaking = 12.8 -> invisible naked = 1.12!
    let sk_eid = spawn_server_mob_in_dim(51, 0, 14.5, 4.0, 0.5, &mut world, &players, &mut next_eid).unwrap();
    players.get_mut(&1).unwrap().is_sneaking = true;
    for _ in 0..4 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        world.mob_ai.get(&sk_eid).and_then(|a| a.attack_target).is_none(),
        "Skeleton (range 16) must NOT spot sneaking player at 14.0 blocks (0.8 * 16 = 12.8)"
    );
    // Move invisible naked player to 5.0 blocks -> still hidden (0.07 * 16 = 1.12 blocks)!
    players.get_mut(&1).unwrap().is_sneaking = false;
    players.get_mut(&1).unwrap().x = 9.5;
    players.get_mut(&1).unwrap().effects.insert(
        14,
        ActivePotionEffect {
            amplifier: 0,
            duration: 400,
            ambient: false,
            show_particles: false,
        },
    );
    for _ in 0..4 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        world.mob_ai.get(&sk_eid).and_then(|a| a.attack_target).is_none(),
        "Skeleton must NOT spot invisible naked player at 5.0 blocks (0.07 * 16 = 1.12)"
    );
    // Remove invisibility -> spots player immediately at 5.0 blocks!
    players.get_mut(&1).unwrap().effects.remove(&14);
    for _ in 0..4 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.mob_ai.get(&sk_eid).and_then(|a| a.attack_target),
        Some(VanillaAiTarget::Player(1))
    );
    world.mobs.clear();
    world.mob_ai.clear();
    world.mob_extra.clear();

    // 3. `EntityAIBeg` Wolf (`95`) sets DW 19 = 1 when player holds Bone within 8 blocks, clears to 0 when unequipped!
    players.get_mut(&1).unwrap().x = 20.5;
    players.get_mut(&1).unwrap().z = 20.5;
    players.get_mut(&1).unwrap().held_slot = 0;
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(352, 1, 0)); // Bone
    let wolf_eid = spawn_server_mob_in_dim(95, 0, 23.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
    while rx1.try_recv().is_ok() {}
    for _ in 0..5 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        world.mob_ai.get(&wolf_eid).is_some_and(|a| a.beg_active),
        "Untamed Wolf near player holding Bone must activate EntityAIBeg (DW 19 = 1)"
    );
    players.get_mut(&1).unwrap().inventory[36] = None;
    for _ in 0..5 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        !world.mob_ai.get(&wolf_eid).is_some_and(|a| a.beg_active),
        "Wolf must clear EntityAIBeg (DW 19 = 0) once Bone is put away"
    );

    // 4. `EntityAITradePlayer` Villager (`120`) clears path and faces trading customer!
    let vil_eid = spawn_server_mob_in_dim(120, 0, 22.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == vil_eid).unwrap().path = vec![BlockPos::new(30, 4, 20)];
    players.get_mut(&1).unwrap().open_window = Some(OpenContainer {
        window_id: 2,
        dimension: 0,
        upper_len: 3,
        kind: OpenContainerKind::Villager {
            entity_id: vil_eid,
            offers: Vec::new(),
            selected_trade: 0,
            slots: vec![None; 3],
        },
    });
    for _ in 0..4 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        world.mobs.iter().find(|m| m.entity_id == vil_eid).unwrap().path.is_empty(),
        "Trading Villager must clear path via EntityAITradePlayer"
    );
    players.get_mut(&1).unwrap().open_window = None;

    // 5. `EntityAIOcelotSit`: rejects Bed HEAD (meta & 8 != 0) & opened Chest, accepts Bed FOOT (meta & 8 == 0)!
    let bed_head = BlockPos::new(40, 4, 40);
    let bed_foot = BlockPos::new(41, 4, 40);
    let chest_pos = BlockPos::new(43, 4, 40);
    world.set_block(bed_head, (26 << 4) | 8);
    world.set_block(bed_foot, 26 << 4);
    world.set_block(chest_pos, 54 << 4);
    assert!(
        !is_valid_cat_sit_base(&mut world, &players, 0, bed_head),
        "Cat must NOT sit on Bed HEAD half"
    );
    assert!(
        is_valid_cat_sit_base(&mut world, &players, 0, bed_foot),
        "Cat MUST sit on Bed FOOT half"
    );
    assert!(
        is_valid_cat_sit_base(&mut world, &players, 0, chest_pos),
        "Cat MUST sit on unopened Chest"
    );
    players.get_mut(&1).unwrap().open_window = Some(OpenContainer {
        window_id: 3,
        dimension: 0,
        upper_len: 27,
        kind: OpenContainerKind::Chest(vec![chest_pos]),
    });
    assert!(
        !is_valid_cat_sit_base(&mut world, &players, 0, chest_pos),
        "Cat must NOT sit on an actively opened Chest (TileEntityChest.numPlayersUsing >= 1)"
    );
    players.get_mut(&1).unwrap().open_window = None;

    // 6. `EntityAIBreakDoor`: suppressed when `mobGriefing = false`!
    let dpos = BlockPos::new(51, 4, 20);
    world.set_block(dpos, 64 << 4);
    world.set_block(BlockPos::new(51, 5, 20), (64 << 4) | 8);
    let dz_eid = spawn_server_mob_in_dim(54, 0, 50.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
    world.mob_extra.entry(dz_eid).or_default().can_break_doors = true;
    {
        let ai = world.mob_ai.entry(dz_eid).or_insert_with(|| MobAiController::new_for_mob(54, false));
        ai.attack_target = Some(VanillaAiTarget::Player(1));
        ai.door_break_pos = Some(dpos);
        ai.door_break_ticks = 0;
    }
    world.gamerules.mob_griefing = false;
    for _ in 0..6 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.mob_ai.get(&dz_eid).map(|a| a.door_break_ticks).unwrap_or(99),
        0,
        "EntityAIBreakDoor must NOT advance breakingTime when mobGriefing=false"
    );
    world.gamerules.mob_griefing = true;

    // 7. `EntityAIControlledByPlayer` Pig steering: gradual <= 5 deg/tick yaw & speed ramp!
    let pig_eid = spawn_server_mob_in_dim(90, 0, 60.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == pig_eid).unwrap().saddled = true;
    world.mobs.iter_mut().find(|m| m.entity_id == pig_eid).unwrap().yaw = 0.0;
    world.mobs.iter_mut().find(|m| m.entity_id == pig_eid).unwrap().rider_conn_id = Some(1);
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 60.5;
        p.y = 4.325;
        p.z = 20.5;
        p.yaw = 90.0;
        p.riding_entity_id = Some(pig_eid);
        p.inventory[36] = Some(ItemStack::new(398, 1, 0)); // Carrot on a Stick
    }
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let pig_yaw_1 = world.mobs.iter().find(|m| m.entity_id == pig_eid).unwrap().yaw;
    assert!(
        (pig_yaw_1 - 5.0).abs() < 1e-4,
        "Pig yaw must turn gradually by at most 5 deg/tick (got {pig_yaw_1})"
    );
    assert!(
        world.mob_ai.get(&pig_eid).is_some_and(|a| a.pig_steer_speed > 0.0 && a.pig_steer_speed < 0.01),
        "Pig currentSpeed must ramp smoothly at +0.01*(0.3-v)"
    );

    // 8. `WalkNodeProcessor` passive animal `avoids_water` (Cow detours around pond, Zombie crosses)
    //    + rail blocking!
    for z in 28..=32 {
        world.set_block(BlockPos::new(72, 3, z), 9 << 4);
        world.set_block(BlockPos::new(72, 4, z), 9 << 4);
    }
    let cow_path = find_path_astar_for_mob(
        &mut world,
        0,
        BlockPos::new(70, 4, 30),
        BlockPos::new(74, 4, 30),
        false,
        92, // Cow -> avoidsWater = true
        (0.9, 1.3),
        false,
        3,
    );
    assert!(!cow_path.is_empty(), "Cow must find path around water");
    assert!(
        cow_path.iter().all(|bp| (world.get_block_in_dim(0, *bp) >> 4) != 9),
        "Cow (setAvoidsWater(true)) must detour around water blocks"
    );
    let rail_x = 82;
    for z in 28..=32 {
        world.set_block(BlockPos::new(rail_x, 4, z), 66 << 4); // Normal rail
    }
    let rail_detour = find_path_astar_for_mob(
        &mut world,
        0,
        BlockPos::new(80, 4, 30),
        BlockPos::new(84, 4, 30),
        false,
        54,
        (0.6, 1.95),
        false,
        3,
    );
    assert!(!rail_detour.is_empty());
    assert!(
        rail_detour.iter().all(|bp| (world.get_block_in_dim(0, *bp) >> 4) != 66),
        "Ground mobs must route around rail blocks unless already standing on one"
    );
}

#[test]
fn parity_189_wide_mob_centers_and_path_budget() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let start = BlockPos::new(2, 4, 7);
    let goal = BlockPos::new(12, 4, 7);
    // Two cells of headroom allow a spider through only at center z=8.
    for z in -8..=24 {
        for y in 4..=7 {
            if !(7..=8).contains(&z) || y >= 6 {
                world.set_block(BlockPos::new(7, y, z), 16);
            }
        }
    }
    let spider = find_path_astar_for_mob(&mut world, 0, start, goal, false, 52, (1.4, 0.9), false, 3);
    assert_eq!(spider.last(), Some(&goal));
    let crossing = spider.iter().find(|p| p.x == 7).expect("cross the gap");
    assert_eq!(mob_waypoint_center(*crossing, 1.4), [7., 4., 8.]);
    assert_eq!(mob_waypoint_center(start, 0.6), [2.5, 4., 7.5]);

    // Same physical path, different native follow ranges. Creeper's
    // budget stops at cost 31, while a zombie can traverse all 36 steps.
    for x in 0..=14 {
        for z in 0..=14 {
            let outer = x == 0 || z == 0 || x == 14 || z == 14;
            let turn = matches!(x, 5 | 9) && !(2..=3).contains(&z) || x == 7 && z <= 11;
            for y in 4..=7 {
                world.set_block(BlockPos::new(x, y, z), if outer || turn { 16 } else { 0 });
            }
        }
    }
    let short = find_path_astar_for_mob(&mut world, 0, start, goal, false, 50, (0.6, 1.8), false, 3);
    let long = find_path_astar_for_mob(&mut world, 0, start, goal, false, 54, (0.6, 1.95), false, 3);
    assert_eq!(short.len(), 31);
    assert_eq!(short.last(), Some(&BlockPos::new(10, 4, 4)));
    assert_eq!(long.len(), 36);
    assert_eq!(long.last(), Some(&goal));
}
