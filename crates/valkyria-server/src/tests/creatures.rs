use super::*;

#[test]
fn bug1_cow_stays_submerged_in_water_pool() {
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
    let (p1, _rx1) = make_wave8_player(1, 10, "Watcher", 0, 5.5, 8.0, 5.5);
    players.insert(1, p1);
    let mut next_eid = 500;

    // Build a 9x9, 3-block-deep water pool (y = 4, 5, 6 -> water_surface = 7.0) with solid stone floor at y = 3
    // and high stone walls around the perimeter so the cow remains inside the pool for all 80 ticks.
    for bx in 6..=14 {
        for bz in 6..=14 {
            world.set_block(BlockPos::new(bx, 3, bz), 1 << 4);
            let is_wall = bx == 6 || bx == 14 || bz == 6 || bz == 14;
            for by in 4..=6 {
                world.set_block(BlockPos::new(bx, by, bz), if is_wall { 1 << 4 } else { 9 << 4 });
            }
            if is_wall {
                world.set_block(BlockPos::new(bx, 7, bz), 1 << 4);
                world.set_block(BlockPos::new(bx, 8, bz), 1 << 4);
            }
        }
    }
    let water_surface = 7.0_f64;

    // Spawn Cow (92) submerged in the 3-block-deep pool
    let cow_eid =
        spawn_server_mob_in_dim(92, 0, 10.5, 4.5, 10.5, &mut world, &players, &mut next_eid).unwrap();

    for _ in 0..80 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }

    let cow = world
        .mobs
        .iter()
        .find(|m| m.entity_id == cow_eid)
        .expect("cow should remain alive in water pool");
    assert!(
        cow.y >= water_surface - 0.85 && cow.y <= water_surface - 0.15,
        "Cow must float submerged in water ([{}, {}]), never walking on top of water_surface ({water_surface}); got y={}",
        water_surface - 0.85,
        water_surface - 0.15,
        cow.y
    );
}

#[test]
fn vanilla_189_squid_jet_pulse_s19_19_and_water_containment() {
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
    let (p1, rx1) = make_wave8_player(1, 10, "Diver", 0, 10.5, 8.0, 10.5);
    players.insert(1, p1);
    let mut next_eid = 2200;

    // Walled 9x9, 4-block-deep water tank (y = 4..=7 water, surface = 8.0, floor = 3, walls = x/z 6 or 14)
    for bx in 6..=14 {
        for bz in 6..=14 {
            world.set_block(BlockPos::new(bx, 3, bz), 1 << 4);
            let wall = bx == 6 || bx == 14 || bz == 6 || bz == 14;
            for by in 4..=7 {
                world.set_block(BlockPos::new(bx, by, bz), if wall { 1 << 4 } else { 9 << 4 });
            }
        }
    }

    let squid_eid =
        spawn_server_mob_in_dim(94, 0, 10.5, 5.5, 10.5, &mut world, &players, &mut next_eid).unwrap();
    while rx1.try_recv().is_ok() {}

    let mut saw_status_19 = false;
    let mut saw_velocity = false;
    let mut saw_rel_or_look_move = false;
    let mut saw_pulse_speed = false;

    for _ in 0..100 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
        if let Some(ex) = world.mob_extra.get(&squid_eid)
            && ex.squid_motion_speed >= 0.99
        {
            saw_pulse_speed = true;
        }
        let sq = world.mobs.iter().find(|m| m.entity_id == squid_eid).expect("squid alive");
        assert!(
            sq.x > 7.0 && sq.x < 14.0 && sq.z > 7.0 && sq.z < 14.0,
            "Squid must not clip through solid tank walls: ({}, {}, {})",
            sq.x,
            sq.y,
            sq.z
        );
        assert!(
            sq.y < 7.8,
            "Squid must stay submerged below water surface y=8.0, got y={}",
            sq.y
        );
        while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
            if wp.id == 0x1A {
                if let Ok(ServerPacket::EntityStatus { entity_id, status }) =
                    ServerPacket::decode(wp.id, &wp.payload)
                    && entity_id == squid_eid
                    && status == 19
                {
                    saw_status_19 = true;
                }
            } else if wp.id == 0x12 {
                saw_velocity = true;
            } else if matches!(wp.id, 0x15 | 0x17) {
                saw_rel_or_look_move = true;
            }
        }
    }

    assert!(saw_pulse_speed, "Squid must trigger jet-pulse speed = 1.0 when squid_rotation/PI > 0.75");
    assert!(saw_status_19, "Squid must broadcast S19(19) when squid_rotation wraps past TAU");
    assert!(saw_velocity, "Squid must broadcast S12 EntityVelocity via EntityTrackerEntry");
    assert!(saw_rel_or_look_move, "Squid must emit S15/S17 relative movement via EntityTrackerEntry");
}

#[test]
fn vanilla_189_squid_stays_in_open_pond_and_suffocates_on_grass_bank() {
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
    let (p1, _rx1) = make_wave8_player(1, 10, "ShoreWatcher", 0, 10.5, 8.0, 10.5);
    players.insert(1, p1);
    let mut next_eid = 2400;

    // Open natural 5x5 pond (`x=8..=12, z=8..=12, y=4..=5` water) flush with surrounding dry grass
    // bank (`y=4` grass, `y=5` air) — NO enclosing walls!
    for bx in 4..=16 {
        for bz in 4..=16 {
            world.set_block(BlockPos::new(bx, 3, bz), 1 << 4);
            let in_pond = (8..=12).contains(&bx) && (8..=12).contains(&bz);
            if in_pond {
                world.set_block(BlockPos::new(bx, 4, bz), 9 << 4);
                world.set_block(BlockPos::new(bx, 5, bz), 9 << 4);
                world.set_block(BlockPos::new(bx, 6, bz), 0);
            } else {
                world.set_block(BlockPos::new(bx, 4, bz), 2 << 4);
                world.set_block(BlockPos::new(bx, 5, bz), 0);
                world.set_block(BlockPos::new(bx, 6, bz), 0);
            }
        }
    }

    // Part A: Squid inside open pond must NEVER swim horizontally onto the dry grass bank!
    let pond_squid =
        spawn_server_mob_in_dim(94, 0, 10.5, 4.5, 10.5, &mut world, &players, &mut next_eid).unwrap();
    for _ in 0..160 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
        let sq = world
            .mobs
            .iter()
            .find(|m| m.entity_id == pond_squid)
            .expect("pond squid must stay alive in water");
        assert!(
            (8.0..=13.0).contains(&sq.x) && (8.0..=13.0).contains(&sq.z),
            "Squid swam out of open pond onto grass bank! pos=({:.2}, {:.2}, {:.2})",
            sq.x,
            sq.y,
            sq.z
        );
    }

    // Part B: Beached squid placed on dry grass right adjacent to the pond (x=7.5, y=5.0, z=10.5)
    // must NOT count adjacent water as `in_water`, and MUST suffocate & die!
    let beached_squid =
        spawn_server_mob_in_dim(94, 0, 7.5, 5.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let mut died = false;
    for _ in 0..460 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
        if !world.mobs.iter().any(|m| m.entity_id == beached_squid) {
            died = true;
            break;
        }
    }
    assert!(
        died,
        "Beached squid sitting on dry grass next to water must suffocate and die within 460 ticks!"
    );
}

#[test]
fn vanilla_189_body_look_move_helpers_and_swim_gating() {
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
    let mut next_eid = 2400;

    // 1. EntityBodyHelper: stationary mob updates render_yaw_offset, NEVER mutates mob.yaw!
    let cow_eid = spawn_server_mob_in_dim(92, 0, 10.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let mut mob = world.mobs.iter().find(|m| m.entity_id == cow_eid).unwrap().clone();
    mob.yaw = 0.0;
    mob.head_yaw = 120.0;
    let mut bh = EntityBodyHelper::default();
    let (sx, sz) = (mob.x, mob.z);
    for _ in 0..25 {
        bh.update_render_angles(&mut mob, sx, sz);
    }
    assert!(
        mob.yaw.abs() < 1e-6,
        "EntityBodyHelper must NEVER mutate stationary network mob.yaw, got {}",
        mob.yaw
    );
    assert!(
        wrap_deg_180(bh.render_yaw_offset - 120.0).abs() < 1.0,
        "EntityBodyHelper must align render_yaw_offset toward head_yaw when stationary, got {}",
        bh.render_yaw_offset
    );

    // 2. EntityLookHelper resets mob.pitch = 0.0 when not looking (`EntityLookHelper.java:45`)
    mob.pitch = 35.0;
    let mut lh = EntityLookHelper::default();
    lh.on_update_look(&mut mob, 1.0, bh.render_yaw_offset, false);
    assert!(
        mob.pitch.abs() < 1e-6,
        "EntityLookHelper must reset mob.pitch to 0.0 when not looking, got {}",
        mob.pitch
    );

    // 3. EntityMoveHelper: dy = pos_y - floor(y + 0.5), wants_jump when dy > 0 && horiz^2 < 1.0, no cosine align penalty
    mob.x = 10.5;
    mob.y = 4.0;
    mob.z = 10.5;
    mob.yaw = 180.0; // Facing completely opposite to +X!
    let mut mh = EntityMoveHelper::default();
    mh.set_move_to(11.1, 5.0, 10.5, 1.0);
    let (fwd, _, spd, wants_jump) = mh.on_update(&mut mob, 0.25, 1.0);
    assert!(
        (fwd - spd).abs() < 1e-6 && spd > 0.24,
        "EntityMoveHelper must return full spd without artificial cosine align penalty: fwd={fwd}, spd={spd}"
    );
    assert!(wants_jump, "EntityMoveHelper must request jump when dy > 0 and horiz^2 < 1.0");

    // 4. Water swim gating: Horse (100) has Swim and floats; Iron Golem (99) has NO Swim and sinks!
    for bx in 20..=28 {
        for bz in 20..=28 {
            world.set_block(BlockPos::new(bx, 3, bz), 1 << 4);
            let wall = bx == 20 || bx == 28 || bz == 20 || bz == 28;
            for by in 4..=7 {
                world.set_block(BlockPos::new(bx, by, bz), if wall { 1 << 4 } else { 9 << 4 });
            }
        }
    }
    let horse_eid = spawn_server_mob_in_dim(100, 0, 23.5, 4.5, 24.5, &mut world, &players, &mut next_eid).unwrap();
    let golem_eid = spawn_server_mob_in_dim(99, 0, 25.5, 6.0, 24.5, &mut world, &players, &mut next_eid).unwrap();
    for _ in 0..90 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let horse = world.mobs.iter().find(|m| m.entity_id == horse_eid).unwrap();
    let golem = world.mobs.iter().find(|m| m.entity_id == golem_eid).unwrap();
    assert!(
        horse.y >= 7.0,
        "Horse (100) has EntityAISwimming at priority 0 and must swim up to water surface (~7.5), got y={}",
        horse.y
    );
    assert!(
        golem.y <= 4.3,
        "Iron Golem (99) has NO EntityAISwimming and must sink to the pool floor (y=4.0), got pos=({}, {}, {}), vy={}",
        golem.x,
        golem.y,
        golem.z,
        golem.vy
    );
}

#[test]
fn vanilla_189_rabbit_bat_slime_magmacube_and_guardian_ai() {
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
    let (p1, rx1) = make_wave8_player(1, 10, "MobObserver", 0, 10.5, 4.0, 10.5);
    players.insert(1, p1);
    let mut next_eid = 2600;

    // 1. Rabbit (101): avoids ONLY Wolves in 1.8.9, broadcasts S19(1) + mob.rabbit.hop on hop start!
    let (rtasks, _) = build_vanilla_tasks_for_mob(101, false);
    assert!(
        rtasks.entries.iter().any(|e| matches!(
            e.goal,
            VanillaAiGoal::AvoidEntity { kind: AvoidKind::Wolf, .. }
        )),
        "1.8.9 Rabbit must avoid Wolves"
    );
    assert!(
        !rtasks.entries.iter().any(|e| matches!(
            e.goal,
            VanillaAiGoal::AvoidEntity { kind: AvoidKind::Player | AvoidKind::Hostile, .. }
        )),
        "1.8.9 Rabbit must NOT avoid Players or Hostiles"
    );
    let rabbit_eid = spawn_server_mob_in_dim(101, 0, 10.5, 4.0, 12.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(r) = world.mobs.iter_mut().find(|m| m.entity_id == rabbit_eid) {
        r.on_ground = true;
        r.yaw = -90.0;
        r.ai_timer = 40;
        r.wander_dir = (1.0, 0.0);
    }
    while rx1.try_recv().is_ok() {}
    let mut saw_rabbit_s19_1 = false;
    let mut saw_rabbit_hop_snd = false;
    for _ in 0..5 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
        while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
            if wp.id == 0x1A {
                if let Ok(ServerPacket::EntityStatus { entity_id, status }) =
                    ServerPacket::decode(wp.id, &wp.payload)
                    && entity_id == rabbit_eid
                    && status == 1
                {
                    saw_rabbit_s19_1 = true;
                }
            } else if wp.id == 0x29 {
                if let Ok(ServerPacket::SoundEffect { sound_name, .. }) =
                    ServerPacket::decode(wp.id, &wp.payload)
                    && sound_name == "mob.rabbit.hop"
                {
                    saw_rabbit_hop_snd = true;
                }
            }
        }
    }
    assert!(saw_rabbit_s19_1, "Rabbit hop start must broadcast S19(1)");
    assert!(saw_rabbit_hop_snd, "Rabbit hop start must play mob.rabbit.hop sound");

    // 2. Bat (65): hanging snaps Y to floor(y) + 1.0 - 0.9 under solid ceiling
    world.set_block(BlockPos::new(25, 10, 25), 1 << 4);
    let bat_eid = spawn_server_mob_in_dim(65, 0, 25.5, 9.4, 25.5, &mut world, &players, &mut next_eid).unwrap();
    let mut bat_ai = MobAiController::new_for_mob(65, false);
    bat_ai.bat_hanging = true;
    world.mob_ai.insert(bat_eid, bat_ai);
    world.world_age += 1;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let bat = world.mobs.iter().find(|m| m.entity_id == bat_eid).unwrap();
    assert!(
        (bat.y - 9.1).abs() < 1e-6,
        "Hanging Bat must snap to floor(y) + 1.0 - height (9.1), got y={}",
        bat.y
    );

    // 3. Slime (55) & MagmaCube (62): jump sound + MagmaCube 4x jump delay (40..120)
    let slime_eid = spawn_server_mob_in_dim(55, 0, 12.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let magma_eid = spawn_server_mob_in_dim(62, 0, 15.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    world.mob_extra.entry(slime_eid).or_default().slime_size = 4;
    world.mob_extra.entry(magma_eid).or_default().slime_size = 2;
    for eid in [slime_eid, magma_eid] {
        if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == eid) {
            m.on_ground = true;
            m.ai_timer = 0;
        }
    }
    // Keep player in creative so Slime/MagmaCube don't divide jump delay by 3 (attacking)
    players.get_mut(&1).unwrap().gamemode = 1;
    while rx1.try_recv().is_ok() {}
    let mut saw_slime_snd = false;
    let mut saw_magma_snd = false;
    world.world_age += 1;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if wp.id == 0x29
            && let Ok(ServerPacket::SoundEffect { sound_name, .. }) =
                ServerPacket::decode(wp.id, &wp.payload)
        {
            if sound_name == "mob.slime.big" {
                saw_slime_snd = true;
            } else if sound_name == "mob.magmacube.big" {
                saw_magma_snd = true;
            }
        }
    }
    assert!(saw_slime_snd, "Size-4 Slime hop must emit mob.slime.big sound");
    assert!(saw_magma_snd, "Size-2 MagmaCube hop must emit mob.magmacube.big sound");
    let magma = world.mobs.iter().find(|m| m.entity_id == magma_eid).unwrap();
    assert!(
        (40..=120).contains(&magma.ai_timer),
        "Idle MagmaCube jump delay must be 4x Slime (40..120), got {}",
        magma.ai_timer
    );

    // 4. Guardian (68): dry-land flop sets vy += 0.5 immediately + underwater idle -0.005 sink
    let guard_land = spawn_server_mob_in_dim(68, 0, 35.5, 4.0, 35.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(g) = world.mobs.iter_mut().find(|m| m.entity_id == guard_land) {
        g.on_ground = true;
        g.vy = 0.0;
    }
    world.world_age += 1;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let gl = world.mobs.iter().find(|m| m.entity_id == guard_land).unwrap();
    assert!(
        !gl.on_ground && gl.y > 4.2,
        "Dry-land Guardian must flop upward on ground tick, got y={}, on_ground={}",
        gl.y,
        gl.on_ground
    );

    // Underwater idle Guardian with no target gently sinks by -0.005/tick
    for bx in 40..=44 {
        for bz in 40..=44 {
            for by in 4..=8 {
                world.set_block(BlockPos::new(bx, by, bz), 9 << 4);
            }
        }
    }
    let guard_water = spawn_server_mob_in_dim(68, 0, 42.5, 6.0, 42.5, &mut world, &players, &mut next_eid).unwrap();
    world.mob_ai.insert(guard_water, MobAiController::new_for_mob(68, false));
    // Clear any wander goal so Guardian is strictly idle
    for _ in 0..3 {
        if let Some(ai) = world.mob_ai.get_mut(&guard_water) {
            ai.active_goal_pos = None;
            ai.attack_target = None;
        }
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let gw = world.mobs.iter().find(|m| m.entity_id == guard_water).unwrap();
    assert!(
        gw.vy < 0.0 && gw.y < 6.0,
        "Idle underwater Guardian must gently sink (-0.005/tick), got y={}, vy={}",
        gw.y,
        gw.vy
    );
}

#[test]
fn wave4a_breeding_interactions_currents_and_dragon() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 404,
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
    let (mut p1, rx1) = make_wave8_player(1, 100, "Tester", 0, 5.5, 4.0, 5.5);
    p1.gamemode = 0;
    players.insert(1, p1);
    let mut next_eid = 1000i32;

    // 1. Sheared Sheep cannot be dyed; Wolf right-click with meat does NOT toggle sitting!
    let sheep_eid = spawn_server_mob_in_dim(91, 0, 6.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    let init_sheep_color = {
        let s = world.mobs.iter_mut().find(|m| m.entity_id == sheep_eid).unwrap();
        s.sheared = true;
        s.sheep_color
    };
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(351, 2, 1)); // Rose Red dye
    players.get_mut(&1).unwrap().held_slot = 0;
    handle_use_entity(1, sheep_eid, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == sheep_eid).unwrap().sheep_color,
        init_sheep_color,
        "Sheared sheep must NOT be dyeable"
    );

    let wolf_eid = spawn_server_mob_in_dim(95, 0, 6.5, 4.0, 6.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let w = world.mobs.iter_mut().find(|m| m.entity_id == wolf_eid).unwrap();
        w.tamed = true;
        w.sitting = true;
        w.hp = 20.0;
        w.owner_conn_id = Some(1);
        w.breed_cooldown = 100; // On cooldown so breeding won't trigger
    }
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(364, 2, 0)); // Cooked Beef
    handle_use_entity(1, wolf_eid, 0, &mut world, &mut players, &mut next_eid);
    assert!(
        world.mobs.iter().find(|m| m.entity_id == wolf_eid).unwrap().sitting,
        "Right-clicking tamed Wolf with breeding food must NOT toggle sitting"
    );

    // 2. Taking damage clears in_love_ticks = 0; periodic S19(18) love hearts every 10 ticks!
    let cow_eid = spawn_server_mob_in_dim(92, 0, 5.5, 4.0, 6.5, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == cow_eid).unwrap().in_love_ticks = 11;
    while rx1.try_recv().is_ok() {}
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let mut saw_periodic_heart = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityStatus { entity_id, status: 18 }) = ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == cow_eid
        {
            saw_periodic_heart = true;
        }
    }
    assert!(saw_periodic_heart, "in_love_ticks hitting multiple of 10 must emit S19(18)");
    damage_mob_by_id(cow_eid, 1.0, [0.0; 3], 0, Some(1), 0, &mut world, &players, &mut next_eid);
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == cow_eid).unwrap().in_love_ticks,
        0,
        "Mob damage must clear in_love_ticks = 0"
    );

    // 3. Flaming arrow ignites TNT (46); water flow pushes Primed TNT!
    let tnt_pos = BlockPos::new(10, 4, 10);
    world.set_block_in_dim(0, tnt_pos, 46 << 4);
    world.projectiles.push(ActiveProjectile {
        entity_id: next_eid,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 1,
        dimension: 0,
        x: 9.5,
        y: 4.5,
        z: 10.5,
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
    assert_eq!(world.get_block_in_dim(0, tnt_pos) >> 4, 0, "Flaming arrow must ignite TNT block");
    assert!(!world.primed_tnts.is_empty(), "Flaming arrow hitting TNT must spawn Primed TNT");

    // 4. Ender Dragon: unlinked crystal (within 32 blocks, outside explosion blast) deals 0 damage,
    //    linked crystal deals exact 10.0 damage, and vanilla_xp_split splits 1000 into [617, 307, 73, 3]!
    let dragon_eid = spawn_server_mob_in_dim(63, 1, 0.0, 80.0, 0.0, &mut world, &players, &mut next_eid).unwrap();
    let unlinked_c = next_eid;
    next_eid += 1;
    world.ender_crystals.push(EnderCrystal { entity_id: unlinked_c, dimension: 1, x: 20.0, y: 80.0, z: 0.0 });
    let dhp_before = world.mobs.iter().find(|m| m.entity_id == dragon_eid).unwrap().hp;
    assert!(destroy_non_mob_entity_in_dim(unlinked_c, Some(1), &mut world, &mut players, &mut next_eid));
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let dhp_after = world.mobs.iter().find(|m| m.entity_id == dragon_eid).unwrap().hp;
    assert!((dhp_after - dhp_before).abs() < 1e-4, "Unlinked crystal must NOT damage Ender Dragon");

    let linked_c = next_eid;
    next_eid += 1;
    world.ender_crystals.push(EnderCrystal { entity_id: linked_c, dimension: 1, x: 20.0, y: 80.0, z: 0.0 });
    world.mob_extra.entry(dragon_eid).or_default().active_crystal_eid = Some(linked_c);
    assert!(destroy_non_mob_entity_in_dim(linked_c, Some(1), &mut world, &mut players, &mut next_eid));
    assert_eq!(world.mobs.iter().find(|m| m.entity_id == dragon_eid).unwrap().hp, dhp_before,
               "Linked damage waits for EntityDragon.updateDragonEnderCrystal");
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let dhp_linked = world.mobs.iter().find(|m| m.entity_id == dragon_eid).unwrap().hp;
    assert!((dhp_before - dhp_linked - 10.0).abs() < 1e-4, "Linked crystal must deal exact 10.0 damage to Dragon");
    let mut splits = Vec::new();
    let mut rem = 1000;
    while rem > 0 {
        let s = vanilla_xp_split(rem);
        rem -= s;
        splits.push(s);
    }
    assert_eq!(splits, vec![617, 307, 73, 3], "vanilla_xp_split(1000) must match EntityXPOrb.getXPSplit");
}

#[test]
fn squid_stays_submerged_and_bucket_double_c08_and_wither_armor_descent() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            difficulty: 2,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 100, "Tester", 0, 20.5, 65.0, 20.5);
    players.insert(1, p1);
    let mut next_eid = 1000i32;

    // 1. Build a 3-block deep water pool (`y = 60..=62`) with air at `y = 63` and floor at `y = 59`
    for x in 18..=22 {
        for z in 18..=22 {
            world.set_block(BlockPos::new(x, 59, z), block_states::STONE);
            for y in 60..=62 {
                world.set_block(BlockPos::new(x, y, z), 9 << 4);
            }
            world.set_block(BlockPos::new(x, 63, z), block_states::AIR);
        }
    }
    let sq_eid = spawn_server_mob_in_dim(94, 0, 20.5, 62.0, 20.5, &mut world, &players, &mut next_eid)
        .expect("squid spawn");
    world.mob_extra.entry(sq_eid).or_default().squid_motion_vec = [0.0, 0.25, 0.0];
    world.mob_extra.entry(sq_eid).or_default().squid_motion_speed = 1.0;

    for _ in 0..20 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let squid = world.mobs.iter().find(|m| m.entity_id == sq_eid).expect("squid alive");
    assert!(
        squid.y + 0.95 <= 62.88,
        "Squid top ({}) must remain submerged below 62.875 water surface (mob.y={})",
        squid.y + 0.95,
        squid.y
    );

    // 2. Survival Water Bucket: `C08(face=1)` + same-tick `C08(face=-1)` must NOT immediately re-scoop water!
    let floor_pos = BlockPos::new(30, 63, 30);
    let above_pos = BlockPos::new(30, 64, 30);
    world.set_block(floor_pos, block_states::STONE);
    world.set_block(above_pos, block_states::AIR);
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 30.5;
        p.y = 64.0;
        p.z = 28.5;
        p.yaw = 0.0;
        p.pitch = 39.0; // the five-block eye ray hits the center of the selected floor
        p.held_slot = 0;
        p.inventory[36] = Some(ItemStack::new(326, 1, 0));
    }
    handle_block_placement(
        1,
        floor_pos,
        1,
        Some(ItemStack::new(326, 1, 0)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    // Same-tick paired `face == -1` C08 packet from vanilla/client fallthrough:
    let held_after = players[&1].inventory[36].clone().unwrap();
    assert_eq!(held_after.item_id, 326, "Block activation must leave the water for the item ray");
    assert_eq!(world.get_block(above_pos), block_states::AIR);
    handle_use_item_in_air(1, 36, &held_after, &mut world, &mut players, &mut next_eid);
    assert!(
        matches!(world.get_block(above_pos) >> 4, 8 | 9),
        "Same-tick face=-1 C08 must NOT scoop back the water just placed!"
    );
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.item_id),
        Some(325),
        "Held item must remain empty bucket (325)"
    );

    // 3. Wither Boss: DW 17 clears when losing target & armored Wither (`hp <= 150`) stops hovering +5 above target!
    world.mobs.retain(|m| m.entity_id != sq_eid);
    for x in 45..=55 {
        for z in 45..=55 {
            world.set_block(BlockPos::new(x, 60, z), block_states::STONE);
            for y in 61..=80 {
                world.set_block(BlockPos::new(x, y, z), block_states::AIR);
            }
        }
    }
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 50.5;
        p.y = 61.0;
        p.z = 50.5;
        p.gamemode = 0;
    }
    let w_eid = spawn_server_mob_in_dim(64, 0, 50.5, 63.0, 54.5, &mut world, &players, &mut next_eid)
        .expect("wither spawn");
    // The center head can retaliate against a player. Its ordinary scan
    // targets EntityLiving (other mobs), independently of the side heads.
    let mut ai = MobAiController::new_for_mob(64, false);
    ai.revenge_target = Some(VanillaAiTarget::Player(1));
    ai.revenge_ticks = 100;
    world.mob_ai.insert(w_eid, ai);
    // Unarmored Wither (`hp = 300`) rises toward `ty + 5 = 66.0`
    for _ in 0..10 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let wy_unarmored = world.mobs.iter().find(|m| m.entity_id == w_eid).unwrap().y;
    assert!(
        wy_unarmored > 64.0,
        "Unarmored Wither must lift toward ty+5 (y={wy_unarmored})"
    );
    // Switch player to Creative -> Wither loses target -> must emit `DW 17 = 0`!
    players.get_mut(&1).unwrap().gamemode = 1;
    while rx1.try_recv().is_ok() {}
    for _ in 0..5 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let mut cleared_dw17 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if wp.id == 0x1C {
            if let Ok(ServerPacket::EntityMetadata { entity_id, entries }) =
                ServerPacket::decode(wp.id, &wp.payload)
                && entity_id == w_eid
                && entries
                    .iter()
                    .any(|e| e.index == 17 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Int(0)))
            {
                cleared_dw17 = true;
            }
        }
    }
    assert!(cleared_dw17, "Wither must clear DW 17 to 0 when losing target");
}

#[test]
fn parity_189_animal_food_and_mate_delay() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    world.gamerules.do_mob_spawning = false;
    let (mut owner, _) = make_wave8_player(1, 11, "Farmer", 0, 5.5, 4., 7.5);
    owner.inventory[36] = Some(ItemStack::new(296, 3, 0));
    let mut players = HashMap::from([(1, owner)]);
    let mut next = 100;
    let a = spawn_server_mob_in_dim(92, 0, 5.5, 4., 5.5, &mut world, &players, &mut next).unwrap();
    world.mobs[0].is_baby = true;
    world.mobs[0].growth_ticks = -23999;
    handle_use_entity(1, a, 0, &mut world, &mut players, &mut next);
    assert_eq!(world.mobs[0].growth_ticks, -21619);
    world.mobs[0].growth_ticks = -19;
    handle_use_entity(1, a, 0, &mut world, &mut players, &mut next);
    assert_eq!(world.mobs[0].growth_ticks, -19);
    assert_eq!(players[&1].inventory[36].as_ref().unwrap().count, 1);

    world.mobs[0].growth_ticks = 0;
    world.mobs[0].is_baby = false;
    world.mobs[0].in_love_ticks = 600;
    spawn_server_mob_in_dim(92, 0, 10.5, 4., 5.5, &mut world, &players, &mut next).unwrap();
    world.mobs[1].in_love_ticks = 600;
    players.get_mut(&1).unwrap().inventory[36] = None;
    for tick in 1..=60 {
        for parent in &mut world.mobs {
            parent.x = if parent.entity_id == a { 5.5 } else if tick < 40 { 10.5 } else { 7.5 };
            parent.y = 4.;
            parent.z = 5.5;
            (parent.vx, parent.vy, parent.vz) = (0., 0., 0.);
        }
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next);
        assert_eq!(world.mobs.iter().filter(|m| m.is_baby).count(), usize::from(tick == 60));
    }
}

#[test]
fn creatures_java189_natural_horse_attributes_and_both_save_formats() {
    fn fresh() -> ServerWorld {
        ServerWorld::new(
            IntegratedServerConfig {
                superflat: true,
                gamemode: 0,
                ..Default::default()
            },
            Arc::new(SuperflatChunkProvider),
            None,
        )
    }
    fn check_horses(world: &ServerWorld) {
        assert_eq!(world.mobs.len(), 2);
        // Initial spawn in 1.8.9 with entity seeds 1_259_904_599 and 7.
        for (kind, variant, age, max, speed, jump, follow) in [
            (0, 256, -24_000, 21.0, 0.1798874145881121, 0.7532756273613597, 16.182071736813253),
            (1, 0, 0, 27.0, 0.17499999701976776, 0.5, 16.67616485256399),
        ] {
            let horse = world.mobs.iter().find(|m| m.mob_type == 100 && m.cat_type == kind).unwrap();
            let extra = &world.mob_extra[&horse.entity_id];
            let attributes = extra.horse_attributes.as_deref().unwrap();
            assert_eq!(horse.growth_ticks, age);
            assert_eq!(horse.is_baby, age < 0);
            assert_eq!(extra.horse_variant, variant);
            assert_eq!(horse.hp, max - 3.0);
            assert_eq!(effective_mob_max_hp(horse, Some(extra)), max);
            assert!((attributes.movement_speed - speed).abs() < 1e-10);
            assert!((attributes.jump_strength - jump).abs() < 1e-10);
            assert!((attributes.follow_range - follow).abs() < 1e-10);
        }
    }

    let mut world = fresh();
    let mut next = 60;
    for (seed, x) in [(1_259_904_599, 5.5), (7, 9.5)] {
        world.rng = valkyria_nbt::commands_and_loot::JavaRandom::new(seed);
        let id = spawn_server_mob_in_dim(100, 0, x, 4.0, 5.5, &mut world, &HashMap::new(), &mut next).unwrap();
        world.mobs.iter_mut().find(|m| m.entity_id == id).unwrap().hp -= 3.0;
    }
    check_horses(&world);
    let pos = ChunkPos::new(0, 0);
    let chunk = collect_chunk_entities(0, &HashSet::from([pos]), &world);
    let tags = &chunk[&pos];
    assert!(tags.iter().all(|t| t.get_list("Attributes").is_some_and(|a| a.len() == 4)));
    let mut imported = fresh();
    imported.import_mca_entities(0, 0, 0, tags);
    check_horses(&imported);

    // Check an older horse record with no saved attributes.
    let mut legacy = tags[0].clone();
    legacy.remove("Attributes");
    legacy.set_float("HealF", 13.0);
    let mut old = fresh();
    old.import_mca_entities(0, 0, 0, &[legacy]);
    let horse = &old.mobs[0];
    assert_eq!(horse.hp, 13.0);
    assert_eq!(effective_mob_max_hp(horse, old.mob_extra.get(&horse.entity_id)), 20.0);

    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("valk-horse-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    save_world_extra_state(&dir, &world);
    let mut loaded = fresh();
    loaded.save_dir = Some(dir.clone());
    loaded.load_world_extra_state();
    std::fs::remove_file(dir.join("world_state.dat")).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    check_horses(&loaded);
}

#[test]
fn creatures_java189_stand_punch_window_and_large_magma_cube_armor() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let (p, _) = make_wave8_player(1, 10, "Attacker", 0, 5.5, 4.0, 5.5);
    let mut players = HashMap::from([(1, p)]);
    let mut next = 100;
    world.armor_stands.push(ServerArmorStand::new(88, 0, 5.5, 4.0, 6.5, 0.0));
    for (now, broken) in [(100, false), (106, false), (111, true)] {
        world.world_age = now;
        damage_non_mob_entity_in_dim(88, Some(1), 4.0, &mut world, &mut players, &mut next);
        assert_eq!(world.armor_stands.is_empty(), broken);
    }
    let id = spawn_server_mob_in_dim(62, 0, 8.5, 4.0, 8.5, &mut world, &players, &mut next).unwrap();
    world.mob_extra.entry(id).or_default().slime_size = 8;
    world.mobs.iter_mut().find(|m| m.entity_id == id).unwrap().hp = 64.0;
    damage_mob_by_id(id, 3.0, [0.0; 3], 0, Some(1), 0, &mut world, &players, &mut next);
    let hp = world.mobs.iter().find(|m| m.entity_id == id).unwrap().hp;
    assert!((hp - 63.88).abs() < 1e-5);
}
