use super::*;

#[test]
fn furnace_smelting_sand_tnt_fluids_and_redstone() {
    let cfg = IntegratedServerConfig {
        world_name: "World Simulation".to_string(),
        gamemode: 1,
        difficulty: 2,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
    assert!(recv_matching(&client, Duration::from_secs(3), |p| matches!(
        p,
        ServerPacket::PlayerPosLook { .. }
    ))
    .is_some());

    // 1. Falling Sand (12): place in mid-air at (4, 10, 0) -> drops to (4, 4, 0)!
    client
        .send(ClientPacket::ChatMessage("/setblock 4 10 0 sand".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id }
            if *pos == BlockPos::new(4, 4, 0) && (*state_id >> 4) == 12
    ))
    .is_some());

    // 2. Redstone: place Redstone Lamp (123) at (3, 4, 2) and Lever (69) at (2, 4, 2); toggle lever!
    let lamp_pos = BlockPos::new(3, 4, 2);
    let lever_pos = BlockPos::new(2, 4, 2);
    client
        .send(ClientPacket::ChatMessage(
            "/setblock 3 4 2 redstone_lamp".to_string(),
        ))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/setblock 2 4 2 lever".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == lever_pos && (*state_id >> 4) == 69
    ))
    .is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: lever_pos,
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == lamp_pos && (*state_id >> 4) == 124
    ))
    .is_some());

    // 3. TNT ignition with Flint & Steel (259) -> spawns S0E PrimedTnt (type 50).
    let tnt_pos = BlockPos::new(-3, 4, 0);
    client
        .send(ClientPacket::ChatMessage("/setblock -3 4 0 tnt".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == tnt_pos && (*state_id >> 4) == 46
    ))
    .is_some());
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(259, 1, 0)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { slot: 36, .. }
    ))
    .is_some());
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: tnt_pos,
            face: 1,
            held_item: Some(ItemStack::new(259, 1, 0)),
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SpawnObject { obj_type: 50, .. }
    ))
    .is_some());

    // 4. Water fluid spread: place Water (8) at (0, 4, -4) -> spreads to (1, 4, -4)!
    client
        .send(ClientPacket::ChatMessage(
            "/setblock 0 4 -4 flowing_water".to_string(),
        ))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(3), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id }
            if *pos == BlockPos::new(1, 4, -4) && (*state_id >> 4) == 8 && (*state_id & 0x0F) == 1
    ))
    .is_some());

    // 5. Furnace smelting: place Furnace (61) at (2, 4, 0), put Iron Ore (15) & Coal (263) in it -> lit furnace (62) + S31 WindowProperty!
    let furn_pos = BlockPos::new(2, 4, 0);
    client
        .send(ClientPacket::ChatMessage("/setblock 2 4 0 furnace".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == furn_pos && (*state_id >> 4) == 61
    ))
    .is_some());
    // Put Iron Ore in hotbar slot 36 and Coal in hotbar slot 37.
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(15, 4, 0)),
        })
        .unwrap();
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 37,
            item: Some(ItemStack::new(263, 4, 0)),
        })
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { slot: 37, .. }
    ))
    .is_some());
    // Open furnace (sneak=false, right-click furnace).
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: furn_pos,
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 16,
            cursor_z: 8,
        })
        .unwrap();
    let furn_wid = match recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::OpenWindow { window_type, .. } if window_type == "minecraft:furnace")
    }) {
        Some(ServerPacket::OpenWindow { window_id, .. }) => window_id,
        _ => panic!("expected furnace OpenWindow"),
    };
    // Move hotbar slot 0 (window slot 3 + 27 = 30) to furnace slot 0 (input)
    // and hotbar slot 1 (window slot 3 + 28 = 31) to furnace slot 1 (fuel).
    client
        .send(ClientPacket::ClickWindow {
            window_id: furn_wid,
            slot: 30,
            button: 0,
            action_number: 1,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    client
        .send(ClientPacket::ClickWindow {
            window_id: furn_wid,
            slot: 0,
            button: 0,
            action_number: 2,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    client
        .send(ClientPacket::ClickWindow {
            window_id: furn_wid,
            slot: 31,
            button: 0,
            action_number: 3,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();
    client
        .send(ClientPacket::ClickWindow {
            window_id: furn_wid,
            slot: 1,
            button: 0,
            action_number: 4,
            mode: 0,
            clicked_item: None,
        })
        .unwrap();

    let furn_pkts = drain_until(&client, Duration::from_secs(3), |pkts| {
        let lit = pkts.iter().any(|p| {
            matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == furn_pos && (*state_id >> 4) == 62)
        });
        let burn_prop = pkts.iter().any(|p| {
            matches!(p, ServerPacket::WindowProperty { window_id, property: 0, value } if *window_id == furn_wid && *value > 0)
        });
        let cook_prop = pkts.iter().any(|p| {
            matches!(p, ServerPacket::WindowProperty { window_id, property: 2, value } if *window_id == furn_wid && *value > 0)
        });
        lit && burn_prop && cook_prop
    });
    assert!(furn_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id } if *pos == furn_pos && (*state_id >> 4) == 62
    )));
    assert!(furn_pkts.iter().any(|p| matches!(
        p,
        ServerPacket::WindowProperty { window_id, property: 2, value } if *window_id == furn_wid && *value > 0
    )));

    drop(client);
    handle.shutdown();
}

#[test]
fn wave8_p1_redstone_fluids_combat_mobs_and_lan() {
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
    let mut next_eid = 100;

    // [K-P1-2] Redstone Torch turns OFF (76 -> 75) after vanilla 2-tick scheduled delay (`BlockRedstoneTorch.java:52-54`)!
    let base = BlockPos::new(10, 4, 10);
    let torch = BlockPos::new(10, 5, 10);
    let lever = BlockPos::new(11, 4, 10);
    world.set_block(base, 1 << 4);
    world.set_block(torch, (76 << 4) | 5); // Standing lit torch
    world.set_block(lever, (69 << 4) | 1 | 8); // Active lever attached to East face strongly powering `base`
    propagate_redstone(lever, &mut world, &players, &mut next_eid);
    assert_eq!(
        world.get_block(torch) >> 4,
        76,
        "Redstone torch must NOT toggle instantaneously at 0 ticks"
    );
    world.world_age += 2;
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(torch) >> 4,
        75,
        "Redstone torch MUST turn off (75) after vanilla 2-tick delay when its attached block is strongly powered (K-P1-2)"
    );

    // [K-P1-2] Wood Pressure Plate (72) activates when player stands on it!
    let plate = BlockPos::new(5, 4, 5);
    world.set_block(plate, 72 << 4);
    tick_redstone_sensors(&mut world, &players, &mut next_eid);
    assert_eq!(
        world.get_block(plate) & 0x0F,
        1,
        "Wooden pressure plate (72) must activate (meta=1) when player stands on it (K-P1-2)"
    );

    // [K-P1-3] Infinite water source (2 adjacent sources -> middle becomes source 9:0) & draining!
    let w1 = BlockPos::new(20, 4, 20);
    let wmid = BlockPos::new(21, 4, 20);
    let w2 = BlockPos::new(22, 4, 20);
    world.set_block(w1, 9 << 4);
    world.set_block(wmid, (8 << 4) | 1);
    world.set_block(w2, 9 << 4);
    enqueue_fluid_pos_in_dim(0, wmid, 0, &mut world);
    tick_fluid_queue(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(wmid),
        8 << 4,
        "Two adjacent water sources must promote flowing middle block to level-0 source (8:0) on first fluid tick"
    );
    world.world_age += 5;
    tick_fluid_queue(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(wmid),
        9 << 4,
        "Settled infinite water source must convert to static water (9:0) on next fluid tick (K-P1-3)"
    );
    // Remove all sources -> isolated flowing water drains to AIR!
    let flow = BlockPos::new(30, 4, 30);
    world.set_block(flow, (8 << 4) | 3);
    enqueue_fluid_pos_in_dim(0, flow, 0, &mut world);
    for _ in 0..8 {
        world.world_age += 5;
        tick_fluid_queue(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.get_block(flow) >> 4,
        0,
        "Isolated flowing water without a source must drain to AIR (K-P1-3)"
    );

    // [K-P1-5] Sword blocking reduces melee damage & Armor loses durability!
    {
        let p = players.get_mut(&1).unwrap();
        p.health = 20.0;
        p.hurt_resistant_ticks = 0;
        p.inventory[36] = Some(ItemStack::new(276, 1, 0)); // Diamond Sword
        p.inventory[6] = Some(ItemStack::new(307, 1, 0));  // Iron Chestplate
        p.item_use_start_tick = Some(world.world_age);     // Blocking!
    }
    damage_player(1, 8.0, DamageSourceKind::Melee, "was slain", false, &mut world, &mut players, &mut next_eid);
    let dmg_blocking = 20.0 - players[&1].health;
    assert!(
        players[&1].inventory[6].as_ref().unwrap().damage > 0,
        "Worn Iron Chestplate must take durability damage on melee hit (K-P1-5)"
    );
    {
        let p = players.get_mut(&1).unwrap();
        p.health = 20.0;
        p.hurt_resistant_ticks = 0;
        p.item_use_start_tick = None; // Not blocking
    }
    damage_player(1, 8.0, DamageSourceKind::Melee, "was slain", false, &mut world, &mut players, &mut next_eid);
    let dmg_unblocked = 20.0 - players[&1].health;
    assert!(
        dmg_blocking < dmg_unblocked,
        "Sword blocking must reduce damage ({dmg_blocking} < {dmg_unblocked}) (K-P1-5)"
    );

    // [K-P1-7] Mobs walk through open doors (including upper half check) & ignore players in other dimensions!
    let door_lo = BlockPos::new(40, 4, 40);
    let door_hi = BlockPos::new(40, 5, 40);
    world.set_block(door_lo, (64 << 4) | 4); // Open lower door half
    world.set_block(door_hi, (64 << 4) | 8); // Upper door half (no bit 4!)
    assert!(
        is_mob_block_passable(&mut world, 0, door_lo, false)
            && is_mob_block_passable(&mut world, 0, door_hi, false),
        "Both lower and upper halves of an open door MUST be passable for mobs (K-P1-7)"
    );
    // Nether zombie at (5.5, 4.0, 5.5) must NOT attack Overworld player at (5.5, 4.0, 5.5)!
    let _nz = spawn_server_mob_in_dim(54, -1, 5.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    let hp_before = players[&1].health;
    players.get_mut(&1).unwrap().hurt_resistant_ticks = 0;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].health, hp_before,
        "Nether Zombie MUST NOT attack Overworld player at same coordinates (K-P1-7)"
    );
}

#[test]
fn phase5_piston_slime_destroy_hopper_validation_and_stem_cocoa_growth() {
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

    // 1. Slime Block piston adhesion (`BlockPistonStructureHelper.java:149`):
    //    Pushing Stone at (2, 5, 0) along +X past an adjacent Slime Block at (2, 6, 0)
    //    must ONLY move Stone — NOT pull the Slime Block sideways!
    let piston_pos = BlockPos::new(1, 5, 0);
    let stone_pos = BlockPos::new(2, 5, 0);
    let slime_above = BlockPos::new(2, 6, 0);
    world.set_block_in_dim(0, piston_pos, (33 << 4) | 5); // East
    world.set_block_in_dim(0, stone_pos, block_states::STONE);
    world.set_block_in_dim(0, slime_above, 165 << 4);
    let (moved, destroyed) =
        collect_piston_plan(0, stone_pos, (1, 0, 0), piston_pos, None, true, &mut world)
            .expect("stone push plan");
    assert_eq!(moved.len(), 1, "pushing Stone past Slime must NOT pull Slime sideways");
    assert_eq!(moved[0].0, stone_pos);
    assert!(destroyed.is_empty());

    // 2. Piston push-destroy (`EnumPushReaction.DESTROY`):
    //    Pushing a Melon (103) breaks it & collects it in `to_destroy` (and sticky retract does NOT pull it).
    let melon_pos = BlockPos::new(3, 5, 0);
    world.set_block_in_dim(0, melon_pos, 103 << 4);
    let (moved2, destroyed2) =
        collect_piston_plan(0, stone_pos, (1, 0, 0), piston_pos, None, true, &mut world)
            .expect("stone into melon push plan");
    assert_eq!(moved2.len(), 1);
    assert_eq!(destroyed2.len(), 1);
    assert_eq!(destroyed2[0].0, melon_pos);
    assert!(
        collect_piston_plan(0, melon_pos, (-1, 0, 0), piston_pos, None, false, &mut world)
            .is_none(),
        "sticky piston retract must NOT pull DESTROY block (Melon)"
    );

    // 3. Hopper/Dropper side-insertion validation for Furnace fuel & Brewing Stand:
    let furnace_pos = BlockPos::new(10, 5, 0);
    world.set_block_in_dim(0, furnace_pos, 61 << 4);
    assert!(
        !try_insert_one_into_container_side_in_dim(
            0,
            furnace_pos,
            2,
            &ItemStack::new(1, 1, 0), // Stone is NOT fuel
            &mut world
        ),
        "Furnace side insertion must reject non-fuel items"
    );
    assert!(
        try_insert_one_into_container_side_in_dim(
            0,
            furnace_pos,
            2,
            &ItemStack::new(263, 1, 0), // Coal IS fuel
            &mut world
        ),
        "Furnace side insertion must accept fuel (Coal)"
    );
    let brew_pos = BlockPos::new(12, 5, 0);
    world.set_block_in_dim(0, brew_pos, 117 << 4);
    assert!(
        !try_insert_one_into_container_side_in_dim(
            0,
            brew_pos,
            1,
            &ItemStack::new(1, 1, 0), // Stone is NOT a potion ingredient
            &mut world
        ),
        "Brewing Stand top insertion must reject non-ingredient items"
    );
    assert!(
        try_insert_one_into_container_side_in_dim(
            0,
            brew_pos,
            1,
            &ItemStack::new(372, 1, 0), // Nether Wart IS a potion ingredient
            &mut world
        ),
        "Brewing Stand top insertion must accept Nether Wart"
    );
    // Side insertion into Brewing Stand caps each bottle slot to 1 glass bottle (3 slots max = 3 total, 4th fails).
    for _ in 0..3 {
        assert!(try_insert_one_into_container_side_in_dim(
            0,
            brew_pos,
            2,
            &ItemStack::new(374, 1, 0),
            &mut world
        ));
    }
    assert!(
        !try_insert_one_into_container_side_in_dim(
            0,
            brew_pos,
            2,
            &ItemStack::new(374, 1, 0),
            &mut world
        ),
        "Brewing Stand bottle slots must hold at most 1 bottle each"
    );

    // 4. Pumpkin Stem (104:7) spawns Pumpkin (86) on random tick & Cocoa (127) grows on Bone Meal + random tick:
    let stem_pos = BlockPos::new(20, 4, 0);
    world.set_block_in_dim(0, BlockPos::new(20, 3, 0), 60 << 4); // Farmland
    world.set_block_in_dim(0, stem_pos, (104 << 4) | 7); // Mature pumpkin stem
    for _ in 0..40 {
        apply_random_block_tick(0, stem_pos, &mut world, &players);
    }
    let spawned_pumpkin = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dz)| {
        (world.get_block_in_dim(0, BlockPos::new(stem_pos.x + dx, stem_pos.y, stem_pos.z + dz))
            >> 4)
            == 86
    });
    assert!(spawned_pumpkin, "Mature Pumpkin Stem must spawn adjacent Pumpkin (86)");

    let cocoa_pos = BlockPos::new(25, 5, 0);
    world.set_block_in_dim(0, BlockPos::new(25, 5, 1), (17 << 4) | 3); // Jungle log
    world.set_block_in_dim(0, cocoa_pos, 127 << 4); // Cocoa stage 0
    assert!(apply_bone_meal(0, cocoa_pos, &mut world, &players));
    assert_eq!(
        (world.get_block_in_dim(0, cocoa_pos) & 0x0F) >> 2,
        1,
        "Bone Meal must advance Cocoa from stage 0 to stage 1"
    );
    for _ in 0..40 {
        apply_random_block_tick(0, cocoa_pos, &mut world, &players);
    }
    assert_eq!(
        (world.get_block_in_dim(0, cocoa_pos) & 0x0F) >> 2,
        2,
        "Random ticks must advance Cocoa from stage 1 to stage 2"
    );
}

#[test]
fn fire_charge_ignites_tnt_and_places_fire_and_tnt_explosion_matches_vanilla_crater_and_knockback() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 189,
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let (mut p, rx) = make_wave8_player(1, 100, "Steve", 0, 0.5, 4.0, 0.5);
    p.inventory[36] = Some(ItemStack::new(385, 4, 0)); // 4 Fire Charges in hotbar slot 0
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    players.insert(1, p);
    let mut next_eid = 500;

    // 1. Right-click TNT (46) with Fire Charge (385) -> clears TNT, spawns 80-tick PrimedTnt, consumes 1 Fire Charge
    let tnt_pos = BlockPos::new(2, 4, 0);
    world.set_block_in_dim(0, tnt_pos, 46 << 4);
    handle_block_placement(
        1,
        tnt_pos,
        1,
        Some(ItemStack::new(385, 4, 0)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.get_block_in_dim(0, tnt_pos) >> 4,
        0,
        "Fire Charge right-click on TNT must remove TNT block (no ghost block!)"
    );
    assert_eq!(world.primed_tnts.len(), 1, "Fire Charge must spawn PrimedTnt");
    assert_eq!(world.primed_tnts[0].fuse, 80);
    assert_eq!(
        players.get(&1).unwrap().inventory[36].as_ref().unwrap().count,
        3,
        "Fire Charge must consume 1 item in survival"
    );

    // 2. Right-click grass block with Fire Charge (385) -> places Fire (51), plays item.fireCharge.use, consumes 1
    let grass_pos = BlockPos::new(-2, 3, 0);
    handle_block_placement(
        1,
        grass_pos,
        1,
        Some(ItemStack::new(385, 3, 0)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.get_block_in_dim(0, BlockPos::new(-2, 4, 0)) >> 4,
        51,
        "Fire Charge right-click on grass top must place Fire (51)"
    );
    assert_eq!(
        players.get(&1).unwrap().inventory[36].as_ref().unwrap().count,
        2
    );
    let mut saw_fire_charge_sound = false;
    while let Ok(WriterCmd::Send(wp)) = rx.try_recv() {
        if let Ok(ServerPacket::SoundEffect { sound_name, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && sound_name == "item.fireCharge.use"
        {
            saw_fire_charge_sound = true;
        }
    }
    assert!(
        saw_fire_charge_sound,
        "Fire Charge fire placement must play item.fireCharge.use"
    );

    // 3. TNT Explosion at negative coordinates (-5.5, 4.06125, -5.5) on Superflat:
    //    - destroys vanilla-sized crater (>= 45 blocks across grass+dirt, bedrock spared)
    //    - sends S27 Explosion with `(int)` truncated base (NOT floor!) so client offsets match exact destroyed blocks
    //    - knocks back a second nearby PrimedTnt outward (TNT cannon / chain scatter!)
    world.primed_tnts.clear();
    let peer_tnt_eid = spawn_primed_tnt_in_dim(
        0,
        BlockPos::new(-3, 4, -6),
        80,
        &mut world,
        &players,
        &mut next_eid,
    );
    let vx_before = world.primed_tnts[0].vx;
    while rx.try_recv().is_ok() {}

    trigger_explosion_in_dim(
        0,
        -5.5,
        4.06125,
        -5.5,
        4.0,
        true,
        &mut world,
        &mut players,
        &mut next_eid,
    );

    let mut s27_offsets = None;
    while let Ok(WriterCmd::Send(wp)) = rx.try_recv() {
        if let Ok(ServerPacket::Explosion {
            x,
            y,
            z,
            radius,
            affected_blocks,
            ..
        }) = ServerPacket::decode(wp.id, &wp.payload)
        {
            assert!((radius - 4.0).abs() < 1e-4);
            s27_offsets = Some((x as i32, y as i32, z as i32, affected_blocks));
        }
    }
    let (bx, by, bz, offsets) = s27_offsets.expect("TNT must broadcast S27 Explosion");
    assert!(
        offsets.len() >= 45,
        "Vanilla TNT (power 4.0) on superflat grass/dirt must carve >= 45 blocks, got {}",
        offsets.len()
    );
    for (dx, dy, dz) in &offsets {
        let wx = bx + i32::from(*dx);
        let wy = by + i32::from(*dy);
        let wz = bz + i32::from(*dz);
        assert_eq!(
            world.get_block_in_dim(0, BlockPos::new(wx, wy, wz)) >> 4,
            0,
            "Every S27 affected_blocks offset using (int) truncation must map to cleared AIR block at ({wx},{wy},{wz})"
        );
        assert!(wy >= 1, "Bedrock at y=0 must survive TNT");
    }
    let peer_tnt = world
        .primed_tnts
        .iter()
        .find(|t| t.entity_id == peer_tnt_eid)
        .expect("peer PrimedTnt still alive");
    assert!(
        peer_tnt.vx > vx_before + 0.1,
        "TNT explosion must knock back nearby PrimedTnt outward (+X): before={vx_before}, after={}",
        peer_tnt.vx
    );
}

#[test]
fn pass9_projectiles_boats_pistons_fluids_hoppers_and_fishing_1to1() {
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
    p1.gamemode = 1; // Creative
    players.insert(1, p1);
    let mut next_eid = 900;

    // 1. `EntityFishHook.java:33-45`: 1.8.9 JUNK table has weight 83 and NEVER rolls Lily Pad (111)!
    //    With LuckOfTheSea=-100 (or Lure=5, Luck=0 where treasure=0.0 and junk=0.05), force JUNK-only via Lure=5!
    let mut frng = valkyria_nbt::commands_and_loot::JavaRandom::new(7777);
    let mut junk_lily_pads = 0usize;
    let mut junk_items = 0usize;
    for _ in 0..4000 {
        let item = roll_fishing_loot(0, 5, &mut frng); // treasure_chance = 0.0, junk_chance = 0.05!
        if item.item_id == 111 {
            junk_lily_pads += 1;
        }
        if matches!(item.item_id, 301 | 334 | 352 | 373 | 287 | 346 | 281 | 280 | 351 | 131 | 367) {
            junk_items += 1;
        }
    }
    assert_eq!(junk_lily_pads, 0, "1.8.9 JUNK fishing table must NEVER produce Lily Pad (111)!");
    assert!(junk_items > 100, "Must roll vanilla 1.8.9 JUNK items (got {junk_items})");

    // 2. `EntityArrow.java:310-311, 434-445`: Creative arrow (`canBePickedUp = 2`), clears critical on stick,
    //    waits `arrowShake = 7` ticks before pickup, and vanishes into Creative player without adding an item!
    let wall = BlockPos::new(7, 5, 5);
    world.set_block(wall, 1 << 4); // Stone
    players.get_mut(&1).unwrap().yaw = -90.0; // Facing +X
    players.get_mut(&1).unwrap().pitch = 0.0;
    spawn_projectile_from_player(1, ProjectileKind::Arrow, 3.0, 0.0, 0.05, 0.99, 0, &mut world, &mut players, &mut next_eid);
    let arr_eid = world.projectiles.last().unwrap().entity_id;
    assert!(world.projectile_critical.contains(&arr_eid), "Full-charge arrow starts critical");
    assert!(world.projectile_creative_pickup.contains(&arr_eid), "Creative arrow has canBePickedUp == 2");
    assert!(!world.projectiles.last().unwrap().can_pickup);
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert!(world.projectiles.iter().any(|p| p.entity_id == arr_eid && p.in_ground), "Arrow must stick in stone wall");
    assert!(!world.projectile_critical.contains(&arr_eid), "Sticking in block must clear isCritical (`EntityArrow.java:311`)");
    // Move Creative player right next to the stuck arrow: while `arrowShake > 0` it must NOT be picked up!
    players.get_mut(&1).unwrap().x = 6.8;
    players.get_mut(&1).unwrap().y = 4.5;
    players.get_mut(&1).unwrap().z = 5.5;
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert!(world.projectiles.iter().any(|p| p.entity_id == arr_eid), "Arrow must NOT be picked up while arrowShake > 0");
    // Tick 7 more times -> arrowShake reaches 0 -> Creative player picks it up WITHOUT gaining an Arrow item!
    for _ in 0..7 {
        tick_projectiles(&mut world, &mut players, &mut next_eid);
    }
    assert!(!world.projectiles.iter().any(|p| p.entity_id == arr_eid), "Creative player must pick up canBePickedUp==2 arrow");
    assert!(
        players[&1].inventory.iter().all(|s| s.as_ref().is_none_or(|st| st.item_id != 262)),
        "canBePickedUp==2 pickup must NOT add an Arrow item to Creative inventory"
    );

    // 3. `EntityBoat.java:317`: Boat crash respects `doEntityDrops = false`!
    world.gamerules.do_entity_drops = false;
    world.dropped_items.clear();
    let boat_eid = next_eid;
    next_eid += 1;
    world.vehicles.push(ServerVehicle {
        entity_id: boat_eid,
        kind: VehicleKind::Boat,
        dimension: 0,
        x: 10.5,
        y: 12.0,
        z: 10.5,
        vx: 0.0,
        vy: -1.0,
        vz: 0.0,
        yaw: 0.0,
        rider_conn_id: None,
        rider_mob_id: None,
        inventory: Vec::new(),
        fuel_ticks: 0,
        tnt_fuse: -1,
        hopper_cooldown: 0,
        fall_distance: 6.0,
    });
    for _ in 0..40 {
        if !world.vehicles.iter().any(|v| v.entity_id == boat_eid) {
            break;
        }
        tick_vehicles(&mut world, &mut players, &mut next_eid);
    }
    assert!(!world.vehicles.iter().any(|v| v.entity_id == boat_eid), "Boat falling >3 blocks must break");
    assert!(world.dropped_items.is_empty(), "Boat crash must drop 0 items when doEntityDrops == false");
    world.gamerules.do_entity_drops = true;

    // 4. `BlockPistonBase.java:250`: Piston cannot push blocks outside WorldBorder!
    world.world_border.center_x = 0.0;
    world.world_border.center_z = 0.0;
    world.world_border.set_transition(20.0, 20.0, 0); // [-10, +10]
    let p_in = BlockPos::new(9, 5, 0);
    let p_base = BlockPos::new(8, 5, 0);
    world.set_block(p_in, 1 << 4);
    assert!(
        collect_piston_plan(0, p_in, (1, 0, 0), p_base, None, true, &mut world).is_none(),
        "Piston must NOT push block across WorldBorder (`BlockPistonBase.java:250`)"
    );
    world.world_border.set_transition(60_000_000.0, 60_000_000.0, 0);

    // 5. `BlockDynamicLiquid.java:98`: Non-source water over water source below does NOT spread horizontally!
    let lake_y = 5;
    for lx in 29..=31 {
        for lz in 29..=31 {
            world.set_block(BlockPos::new(lx, lake_y, lz), 9 << 4); // Water source lake
        }
    }
    let falling_above = BlockPos::new(30, lake_y + 1, 30);
    world.set_block(falling_above, (8 << 4) | 8); // Falling water (meta=8) above water lake
    world.set_block(BlockPos::new(30, lake_y + 2, 30), 9 << 4); // Source feeding it from y+2
    world.fluid_queue.clear();
    enqueue_fluid_pos_in_dim(0, falling_above, 0, &mut world);
    tick_fluid_queue(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(BlockPos::new(31, lake_y + 1, 30)) >> 4,
        0,
        "Falling water hitting water lake below must NOT spread horizontally (`BlockDynamicLiquid.java:98`)"
    );

    // 6. `TileEntityHopper.java:322-326, 355-362, 441-445`: Hopper partial-suck keeps scanning & skips items below y+1!
    let h_pos = BlockPos::new(40, 4, 20);
    world.set_block(h_pos, 154 << 4);
    {
        let inv = world.get_or_init_tile_inventory_in_dim(0, h_pos, 5);
        inv[0] = Some(ItemStack::new(1, 63, 0)); // Space for 1 more Stone
        inv[1] = Some(ItemStack::new(4, 63, 0)); // Space for 1 more Cobble
        inv[2] = Some(ItemStack::new(3, 64, 0));
        inv[3] = Some(ItemStack::new(3, 64, 0));
        inv[4] = Some(ItemStack::new(3, 64, 0));
    }
    world.dropped_items.clear();
    // Item BELOW hopper top (`y = 4.5`, maxY = 4.75 < 5.0) must NOT be sucked!
    spawn_dropped_item_at_in_dim(0, 40.5, 4.5, 20.5, ItemStack::new(1, 1, 0), 0, &mut world, &players, &mut next_eid);
    tick_hoppers(&mut world, &players);
    assert_eq!(
        world.get_or_init_tile_inventory_in_dim(0, h_pos, 5)[0].as_ref().unwrap().count,
        63,
        "Hopper must NOT suck item below y+1.0 (`TileEntityHopper.java:443`)"
    );
    // Drop 2 Stone (partially sucked: 1 of 2!) FIRST, and 1 Cobble (fully sucked!) SECOND -> BOTH get processed in one tick!
    world.dropped_items.clear();
    spawn_dropped_item_at_in_dim(0, 40.5, 5.05, 20.5, ItemStack::new(1, 2, 0), 0, &mut world, &players, &mut next_eid);
    spawn_dropped_item_at_in_dim(0, 40.5, 5.05, 20.5, ItemStack::new(4, 1, 0), 0, &mut world, &players, &mut next_eid);
    tick_hoppers(&mut world, &players);
    assert_eq!(world.get_or_init_tile_inventory_in_dim(0, h_pos, 5)[0].as_ref().unwrap().count, 64);
    assert_eq!(
        world.get_or_init_tile_inventory_in_dim(0, h_pos, 5)[1].as_ref().unwrap().count,
        64,
        "Hopper partial stack suck must continue scanning subsequent EntityItems (`TileEntityHopper.java:322-326, 355-362`)"
    );
    assert_eq!(world.dropped_items.len(), 1);
    assert_eq!(world.dropped_items[0].stack.count, 1);
}

#[test]
fn farming_java189_requires_air_over_soil_and_beside_jungle_logs() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let (p, _) = make_wave8_player(1, 11, "Farmer", 0, 8.5, 5.0, 5.5);
    let mut players = HashMap::from([(1, p)]);
    let mut next = 100;
    let plant = BlockPos::new(8, 6, 8);
    for (item, expected) in [(295, 59), (361, 104), (362, 105), (391, 141), (392, 142), (372, 115), (351, 127)] {
        let cocoa = item == 351;
        let (clicked, face, support) = if cocoa {
            (BlockPos::new(8, 6, 7), 3, (17 << 4) | 3)
        } else {
            (BlockPos::new(8, 5, 8), 1, (if item == 372 { 88 } else { 60 }) << 4)
        };
        world.set_block(clicked, support);
        let held = ItemStack::new(item, 2, if cocoa { 3 } else { 0 });
        players.get_mut(&1).unwrap().inventory[36] = Some(held.clone());
        for occupant in [9 << 4, (31 << 4) | 1, 0] {
            world.set_block(plant, occupant);
            handle_block_placement(
                1, clicked, face, Some(held.clone()), 8, 16, 8,
                &mut world, &mut players, &mut next,
            );
            let count = players[&1].inventory[36].as_ref().unwrap().count;
            if occupant != 0 {
                assert_eq!(world.get_block(plant), occupant, "item {item}");
                assert_eq!(count, 2);
            } else {
                assert_eq!(world.get_block(plant) >> 4, expected, "item {item}");
                assert_eq!(count, 1);
            }
        }
        world.set_block(plant, 0);
        world.set_block(clicked, 0);
    }
}

#[test]
fn farming_java189_stem_direction_and_lost_support() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    world.time_of_day = 6000;
    world.gamerules.do_tile_drops = false;
    let players = HashMap::new();
    let pos = BlockPos::new(8, 6, 8);
    let dry = 60 << 4;
    let moist = dry | 7;
    // The rows below vary Z first. A mature stem selects west in this plot.
    for (x, row) in [
        (7, [dry, dry, moist]),
        (8, [3 << 4, dry | 1, moist]),
        (9, [dry, moist, 2 << 4]),
    ] {
        for (z, soil) in (7..=9).zip(row) {
            world.set_block(BlockPos::new(x, 5, z), soil);
        }
    }
    world.set_block(pos, (104 << 4) | 7);
    world.rng = valkyria_nbt::commands_and_loot::JavaRandom::new(1_297_406_167);
    apply_random_block_tick(0, pos, &mut world, &players);
    assert_eq!(world.get_block(BlockPos::new(7, 6, 8)), (86 << 4) | 2);
    assert_eq!(world.get_block(BlockPos::new(7, 5, 8)), 3 << 4);
    assert_eq!(world.get_block(BlockPos::new(8, 6, 7)), 0);

    let loose = BlockPos::new(10, 4, 10);
    for block in [83, 104, 105, 115, 127] {
        world.set_block(loose, block << 4);
        world.rng = valkyria_nbt::commands_and_loot::JavaRandom::new(407_284_242);
        apply_random_block_tick(0, loose, &mut world, &players);
        assert_eq!(world.get_block(loose), 0, "unsupported block {block}");
    }
}
