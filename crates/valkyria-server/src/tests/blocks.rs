use super::*;

#[test]
fn wave6_rare_blocks_cake_dragon_egg_flower_pot_farmland_and_fire() {
    let cfg = IntegratedServerConfig {
        world_name: "Wave 6 Rare Blocks".to_string(),
        seed: 606060,
        gamemode: 1,
        difficulty: 2,
        view_distance: 2,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg.clone()).unwrap();
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Architect").unwrap();
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08");

    // 1. Cake (92): Creative cannot eat Cake (`EntityPlayer.canEat(false)` checks `!disableDamage`),
    //    so switch to Survival, drain food via Hunger, then eat all 7 bites (meta 0..=6 -> AIR)!
    let cake_pos = BlockPos::new(1, 4, 0);
    client
        .send(ClientPacket::ChatMessage("/setblock 1 4 0 cake 0".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == cake_pos && *state_id == (92 << 4))
    })
    .expect("cake placed");

    client
        .send(ClientPacket::ChatMessage("/gamemode 0".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::ChangeGameState { reason: 3, .. })
    })
    .expect("switched to survival");
    client
        .send(ClientPacket::ChatMessage("/effect @p hunger 5 127".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(4), |p| {
        matches!(p, ServerPacket::UpdateHealth { food, .. } if *food <= 6)
    })
    .expect("hunger drained food <= 6");
    client
        .send(ClientPacket::ChatMessage("/effect @p clear".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::RemoveEntityEffect { effect_id: 17, .. })
    })
    .expect("hunger cleared");

    for expected_slice in 1u16..=7 {
        client
            .send(ClientPacket::PlayerBlockPlacementStack {
                pos: cake_pos,
                face: 1,
                held_item: None,
                cursor_x: 8,
                cursor_y: 8,
                cursor_z: 8,
            })
            .unwrap();
        let expected_state = if expected_slice < 7 {
            (92 << 4) | expected_slice
        } else {
            block_states::AIR
        };
        assert!(
            recv_matching(&client, Duration::from_secs(2), |p| {
                matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == cake_pos && *state_id == expected_state)
            })
            .is_some(),
            "Cake bite #{expected_slice} should transition to state {expected_state:#x}"
        );
    }
    client
        .send(ClientPacket::ChatMessage("/gamemode 1".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::ChangeGameState { reason: 3, .. })
    })
    .expect("switched back to creative");

    // 2. Dragon Egg (122): right-click teleports to air block + emits portal particles (`S2A id=24`)!
    let egg_pos = BlockPos::new(2, 4, 0);
    client
        .send(ClientPacket::ChatMessage("/setblock 2 4 0 dragon_egg".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == egg_pos && (*state_id >> 4) == 122)
    })
    .expect("dragon egg placed");

    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: egg_pos,
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();
    let mut egg_cleared = false;
    let mut egg_teleported_to: Option<BlockPos> = None;
    let mut saw_portal_particles = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline
        && !(egg_cleared && egg_teleported_to.is_some() && saw_portal_particles)
    {
        if let Some(pkt) = client.try_recv() {
            match pkt {
                ServerPacket::BlockChange { pos, state_id }
                    if pos == egg_pos && state_id == block_states::AIR =>
                {
                    egg_cleared = true;
                }
                ServerPacket::BlockChange { pos, state_id }
                    if pos != egg_pos && (state_id >> 4) == 122 =>
                {
                    egg_teleported_to = Some(pos);
                }
                ServerPacket::Particles {
                    particle_id: 24, ..
                } => {
                    saw_portal_particles = true;
                }
                _ => {}
            }
        }
    }
    assert!(egg_cleared, "Dragon Egg origin must become AIR");
    assert!(egg_teleported_to.is_some(), "Dragon Egg must teleport to new air BlockPos");
    assert!(saw_portal_particles, "Dragon Egg teleport must emit S2A id=24 portal particles");

    // 3. Flower Pot (140): place Poppy (38:0) in survival -> pot meta 1 + item decremented; empty hand pops Poppy back!
    let pot_pos = BlockPos::new(1, 4, 2);
    client
        .send(ClientPacket::ChatMessage("/setblock 1 4 2 flower_pot 0".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == pot_pos && *state_id == (140 << 4))
    })
    .expect("flower pot placed");

    // Switch to Survival, hold 2 Poppies in slot 0 (container slot 36).
    client
        .send(ClientPacket::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(38, 2, 0)),
        })
        .unwrap();
    client.send(ClientPacket::HeldItemChange(0)).unwrap();
    client
        .send(ClientPacket::ChatMessage("/gamemode 0".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::ChangeGameState { reason: 3, value } if (*value - 0.0).abs() < 0.01)
    })
    .expect("switched to survival");

    // Right-click pot with Poppy (38:0)
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: pot_pos,
            face: 1,
            held_item: Some(ItemStack::new(38, 2, 0)),
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();
    let mut pot_potted = false;
    let mut poppy_decremented = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !(pot_potted && poppy_decremented) {
        if let Some(pkt) = client.try_recv() {
            match pkt {
                ServerPacket::BlockChange { pos, state_id }
                    if pos == pot_pos && state_id == ((140 << 4) | 1) =>
                {
                    pot_potted = true;
                }
                ServerPacket::SetSlot {
                    window_id: 0,
                    slot: 36,
                    item: Some(st),
                } if st.item_id == 38 && st.count == 1 => {
                    poppy_decremented = true;
                }
                _ => {}
            }
        }
    }
    assert!(pot_potted, "Flower Pot must set meta=1 for Poppy (38:0)");
    assert!(poppy_decremented, "Potting Poppy in survival must decrement held stack 2 -> 1");

    // Switch to empty hotbar slot 1 and right-click pot -> pops Poppy back out & clears pot!
    client.send(ClientPacket::HeldItemChange(1)).unwrap();
    client
        .send(ClientPacket::PlayerBlockPlacementStack {
            pos: pot_pos,
            face: 1,
            held_item: None,
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        })
        .unwrap();
    let mut pot_emptied = false;
    let mut poppy_returned = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !(pot_emptied && poppy_returned) {
        if let Some(pkt) = client.try_recv() {
            match pkt {
                ServerPacket::BlockChange { pos, state_id }
                    if pos == pot_pos && state_id == (140 << 4) =>
                {
                    pot_emptied = true;
                }
                ServerPacket::SetSlot {
                    window_id: 0,
                    item: Some(st),
                    ..
                } if st.item_id == 38 && st.count == 2 => {
                    poppy_returned = true;
                }
                _ => {}
            }
        }
    }
    assert!(pot_emptied, "Empty-hand right-click must clear Flower Pot back to meta 0");
    assert!(poppy_returned, "Popping Flower Pot must return Poppy to inventory");

    drop(client);
    handle.shutdown();

    // 4. Direct deterministic verification of Farmland (60), Fire (51), Weighted Pressure Plates (147/148),
    //    Tripwire (131/132), Repeater locking (93/94), and Falling Anvil (145)!
    let mut world = ServerWorld::new(cfg, Arc::new(SuperflatChunkProvider), None);
    let mut players_map: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let mut next_eid = 100i32;

    // 4a. Farmland hydration (`0 -> 7`) with nearby water, and drying/reverting unplanted dry farmland to Dirt (`3`)!
    let wet_farm = BlockPos::new(10, 4, 10);
    world.set_block(wet_farm, 60 << 4);
    world.set_block(BlockPos::new(13, 4, 10), block_states::WATER);
    apply_random_block_tick(0, wet_farm, &mut world, &players_map);
    assert_eq!(
        world.get_block(wet_farm),
        (60 << 4) | 7,
        "Hydrated farmland must raise moisture 0 -> 7"
    );

    let dry_farm = BlockPos::new(-20, 4, -20);
    world.set_block(dry_farm, 60 << 4); // meta 0, no water, no crop above
    apply_random_block_tick(0, dry_farm, &mut world, &players_map);
    assert_eq!(
        world.get_block(dry_farm),
        block_states::DIRT,
        "Dry unplanted farmland (meta=0) must revert to Dirt (3)"
    );

    // 4b. Fire (51): spreads to adjacent flammable Wool (35) and extinguishes in Rain!
    let fire_pos = BlockPos::new(30, 5, 30);
    world.set_block(BlockPos::new(30, 4, 30), 87 << 4); // Netherrack below
    world.set_block(fire_pos, 51 << 4);
    for &(dx, dz) in &[(1, 0), (-1, 0), (0, 1), (0, -1)] {
        world.set_block(BlockPos::new(30 + dx, 5, 30 + dz), 35 << 4); // Flammable Wool (30, 60)
    }
    let mut spread_or_burned = false;
    for _ in 0..40 {
        apply_random_block_tick(0, fire_pos, &mut world, &players_map);
        for dx in -1..=1 {
            for dz in -1..=1 {
                for dy in 0..=2 {
                    let p = BlockPos::new(30 + dx, 5 + dy, 30 + dz);
                    if p != fire_pos && (world.get_block(p) >> 4) == 51 {
                        spread_or_burned = true;
                    }
                }
            }
        }
        if spread_or_burned {
            break;
        }
    }
    assert!(spread_or_burned, "Fire random block tick must spread around flammable Wool");

    let rain_fire = BlockPos::new(35, 5, 35);
    world.set_block(rain_fire, 51 << 4);
    world.weather = WeatherKind::Rain;
    apply_random_block_tick(0, rain_fire, &mut world, &players_map);
    assert_eq!(
        world.get_block(rain_fire),
        block_states::AIR,
        "Sky-exposed Fire must extinguish in rain"
    );
    world.weather = WeatherKind::Clear;

    // 4c. Weighted Pressure Plate (147 Gold) & Tripwire (131/132) redstone power evaluation!
    let plate_pos = BlockPos::new(40, 4, 40);
    world.set_block(plate_pos, 147 << 4);
    for i in 0..3 {
        spawn_dropped_item_at_in_dim(
            0,
            40.5,
            4.2,
            40.5,
            ItemStack::new(1, 1, i),
            10,
            &mut world,
            &players_map,
            &mut next_eid,
        );
    }
    tick_redstone_sensors(&mut world, &players_map, &mut next_eid);
    assert_eq!(
        world.get_block(plate_pos),
        (147 << 4) | 3,
        "Gold Weighted Pressure Plate with 3 entities must emit power 3"
    );

    let hook_a = BlockPos::new(50, 4, 50);
    let wire_1 = BlockPos::new(51, 4, 50);
    let wire_2 = BlockPos::new(52, 4, 50);
    let hook_b = BlockPos::new(53, 4, 50);
    world.set_block(hook_a, (131 << 4) | 3); // East
    world.set_block(wire_1, 132 << 4);
    world.set_block(wire_2, 132 << 4);
    world.set_block(hook_b, (131 << 4) | 1); // West
    spawn_server_mob(90, 51.5, 4.0, 50.5, &mut world, &players_map, &mut next_eid);
    tick_redstone_sensors(&mut world, &players_map, &mut next_eid);
    assert_ne!(
        world.get_block(hook_a) & 0x0C,
        0,
        "Tripwire hook A must be attached & powered when mob crosses wire"
    );
    assert_eq!(
        block_emitted_redstone_power(world.get_block(hook_a)),
        15,
        "Triggered tripwire hook must emit full redstone power 15"
    );

    // 4d. Repeater (93/94) side-locking via `is_repeater_locked`!
    let rep_pos = BlockPos::new(60, 4, 60);
    let lock_pos = BlockPos::new(61, 4, 60);
    let back_pos = BlockPos::new(60, 4, 59); // North of rep_pos (facing=2)
    world.set_block(rep_pos, (93 << 4) | 2);  // Unpowered repeater facing North (input at -Z)
    world.set_block(lock_pos, (94 << 4) | 3); // Powered repeater at +X facing East (outputs West into rep_pos!)
    world.set_block(back_pos, 152 << 4);      // Redstone block behind rep_pos
    propagate_redstone(back_pos, &mut world, &players_map, &mut next_eid);
    assert_eq!(
        world.get_block(rep_pos) >> 4,
        93,
        "Side-locked unpowered repeater must stay unpowered (93) even when rear is powered"
    );
    // Unlock by unpowering side repeater -> schedules 2-tick repeater delay, then becomes powered (94)!
    world.set_block(lock_pos, (93 << 4) | 3);
    propagate_redstone(lock_pos, &mut world, &players_map, &mut next_eid);
    assert_eq!(
        world.get_block(rep_pos) >> 4,
        93,
        "Repeater must honor 2-tick vanilla delay before turning on"
    );
    world.world_age += 2;
    tick_scheduled_updates(&mut world, &mut players_map, &mut next_eid);
    assert_eq!(
        world.get_block(rep_pos) >> 4,
        94,
        "Unlocked repeater with rear redstone block must become powered (94) after 2 ticks"
    );

    // 4e. Falling Anvil (145): 5-block drop deals `(5-1)*2 = 8.0` damage to cow below;
    // 20-block drop deterministically wears anvil (`0.05 + 19*0.05 = 1.0`, damage 0 -> 1)!
    let anvil_drop_pos = BlockPos::new(70, 9, 70);
    let victim_eid =
        spawn_server_mob(92, 70.5, 4.0, 70.5, &mut world, &players_map, &mut next_eid)
            .expect("spawn cow");
    let hp_before = world
        .mobs
        .iter()
        .find(|m| m.entity_id == victim_eid)
        .unwrap()
        .hp;
    world.set_block(anvil_drop_pos, 145 << 4);
    settle_falling_column(anvil_drop_pos, &mut world, &players_map, &mut next_eid);
    assert_eq!(
        world.get_block(anvil_drop_pos) >> 4,
        145,
        "Anvil must wait vanilla 2-tick BlockFalling delay before detaching"
    );
    world.world_age += 2;
    tick_scheduled_updates(&mut world, &mut players_map, &mut next_eid);
    for _ in 0..40 {
        if world.falling_blocks.is_empty() {
            break;
        }
        tick_falling_blocks(&mut world, &mut players_map, &mut next_eid);
    }
    let hp_after = world
        .mobs
        .iter()
        .find(|m| m.entity_id == victim_eid)
        .unwrap()
        .hp;
    assert!(
        (hp_before - hp_after - 8.0).abs() < 0.01,
        "Anvil falling 5 blocks must deal 8.0 damage (before={hp_before}, after={hp_after})"
    );
    let high_anvil_pos = BlockPos::new(72, 24, 70);
    world.set_block(high_anvil_pos, 145 << 4);
    settle_falling_column(high_anvil_pos, &mut world, &players_map, &mut next_eid);
    world.world_age += 2;
    tick_scheduled_updates(&mut world, &mut players_map, &mut next_eid);
    for _ in 0..80 {
        if world.falling_blocks.is_empty() {
            break;
        }
        tick_falling_blocks(&mut world, &mut players_map, &mut next_eid);
    }
    let landed_st = world.get_block(BlockPos::new(72, 4, 70));
    assert_eq!(
        landed_st,
        (145 << 4) | (1 << 2),
        "Anvil falling 20 blocks must land worn via next_anvil_damage_meta (damage 0 -> 1)"
    );
}

#[test]
fn wave3_p1_banner_tileentity_nbt_and_trapped_chest_redstone() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 303,
            gamemode: 0,
            difficulty: 1,
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 100, "BannerTester", 0, 5.5, 4.0, 5.5);
    p1.gamemode = 0;

    // 1. Place patterned Banner (425:1 Red + White Creeper pattern) -> persists in world.banners & emits S35(6)
    let mut pat = NbtCompound::new();
    pat.set_string("Pattern", "cre");
    pat.set_int("Color", 15);
    let mut bet = NbtCompound::new();
    bet.set_int("Base", 1);
    bet.set_list("Patterns", vec![NbtTag::Compound(pat)]);
    let mut root = NbtCompound::new();
    root.set_compound("BlockEntityTag", bet);
    let mut banner_item = ItemStack::new(425, 1, 1);
    banner_item.nbt = Some(root);
    p1.inventory[36] = Some(banner_item.clone());
    players.insert(1, p1);
    let mut next_eid = 700i32;

    let banner_pos = BlockPos::new(6, 4, 5);
    while rx1.try_recv().is_ok() {}
    handle_block_placement(
        1,
        BlockPos::new(6, 3, 5),
        1,
        Some(banner_item),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(world.get_block(banner_pos) >> 4, 176, "Standing banner must be placed");
    let saved = world.banners.get(&(0, banner_pos)).expect("BannerState must be saved");
    assert_eq!(saved.base_color, 1);
    assert_eq!(saved.patterns.len(), 1);
    let mut saw_s35_banner = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if wp.id == 0x35
            && let Ok(ServerPacket::UpdateTileEntity { pos, action: 6, .. }) =
                ServerPacket::decode(wp.id, &wp.payload)
            && pos == banner_pos
        {
            saw_s35_banner = true;
        }
    }
    assert!(saw_s35_banner, "Placing Banner must broadcast S35 action 6");

    // Break Banner in Survival -> removes world.banners & drops 425 preserving Base + Patterns NBT!
    world.dropped_items.clear();
    handle_player_digging(1, 2, banner_pos, &mut world, &mut players, &mut next_eid);
    assert!(
        !world.banners.contains_key(&(0, banner_pos)),
        "Breaking Banner must remove BannerState from world.banners"
    );
    let dropped = world
        .dropped_items
        .iter()
        .find(|d| d.stack.item_id == 425)
        .expect("Breaking Banner must drop item 425");
    assert_eq!(dropped.stack.damage, 1, "Dropped Banner must preserve base_color damage");
    let d_bet = dropped
        .stack
        .nbt
        .as_ref()
        .and_then(|n| n.get_compound("BlockEntityTag"))
        .expect("Dropped Banner must preserve BlockEntityTag");
    assert_eq!(d_bet.get_int("Base"), Some(1));
    assert_eq!(d_bet.get_list("Patterns").map(|l| l.len()), Some(1));

    // 2. Trapped Chest (146) redstone weak (all 6 sides) & strong (downward only) power!
    let tc = BlockPos::new(15, 5, 15);
    let below = BlockPos::new(15, 4, 15);
    let side = BlockPos::new(16, 5, 15);
    let wire_below_side = BlockPos::new(16, 4, 15);
    world.set_block(below, 1 << 4); // solid Stone below
    world.set_block(tc, (146 << 4) | 2);
    world.set_block(side, 55 << 4); // adjacent redstone wire
    world.set_block(wire_below_side, 55 << 4); // wire adjacent to block strongly powered below

    assert_eq!(block_emitted_power_toward_in_dim(0, tc, side, &mut world), 0);
    assert_eq!(block_strong_power_toward_in_dim(0, tc, below, false, &mut world), 0);

    world.chest_viewers.insert((0, tc), 3);
    assert_eq!(block_emitted_power_toward_in_dim(0, tc, side, &mut world), 3);
    assert_eq!(block_strong_power_toward_in_dim(0, tc, below, false, &mut world), 3);
    assert_eq!(block_strong_power_toward_in_dim(0, tc, side, false, &mut world), 0);
    propagate_redstone_in_dim(0, tc, &mut world, &players, &mut next_eid);
    assert_eq!(world.get_block(side) & 0x0F, 3, "Adjacent wire must receive Trapped Chest weak power 3");
    assert_eq!(
        world.get_block(wire_below_side) & 0x0F,
        3,
        "Wire adjacent to block below Trapped Chest must receive strong-conducted power 3"
    );

    // Viewer count > 15 clamps to 15
    world.chest_viewers.insert((0, tc), 20);
    assert_eq!(block_emitted_power_toward_in_dim(0, tc, side, &mut world), 15);
    assert_eq!(block_strong_power_toward_in_dim(0, tc, below, false, &mut world), 15);
}

#[test]
fn pass16_blocks_and_items_1to1() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 16_001,
            gamemode: 0,
            difficulty: 3, // Hard
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    world.time_of_day = 6_000; // Midday
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, _rx1) = make_wave8_player(1, 50, "Pass16Hero", 0, 10.5, 4.0, 10.5);
    p1.gamemode = 0;
    p1.health = 20.0;
    p1.food = 10;
    players.insert(1, p1);
    let mut next_eid = 5000;

    // 1. Pressure Plates (`70`, `72`, `147`, `148`) stay on Fences (`85`) (`BlockBasePressurePlate.java:84-86`)
    let fence_pos = BlockPos::new(15, 4, 10);
    let plate_pos = BlockPos::new(15, 5, 10);
    world.set_block_in_dim(0, fence_pos, 85 << 4);
    for plate_id in [70u16, 72, 147, 148] {
        assert!(
            can_block_stay_in_dim(0, plate_pos, plate_id << 4, &mut world),
            "Pressure plate {plate_id} must stay on Oak Fence"
        );
    }

    // 2. Snow Layer (`78:0`) stays on 7-layer (`78:6`) and 8-layer (`78:7`) snow, NOT 6-layer (`78:5`) (`BlockSnow.java:74-86`)
    let snow_base = BlockPos::new(16, 4, 10);
    let snow_top = BlockPos::new(16, 5, 10);
    world.set_block_in_dim(0, snow_base, (78 << 4) | 5);
    assert!(!can_block_stay_in_dim(0, snow_top, 78 << 4, &mut world));
    world.set_block_in_dim(0, snow_base, (78 << 4) | 6);
    assert!(can_block_stay_in_dim(0, snow_top, 78 << 4, &mut world));
    world.set_block_in_dim(0, snow_base, (78 << 4) | 7);
    assert!(can_block_stay_in_dim(0, snow_top, 78 << 4, &mut world));

    // 3. Mushroom (`39`) `canBlockStay`: pops in bright midday on Stone, stays on Mycelium/Podzol, stays in dark (`BlockMushroom.java:58-71`)
    let mush_soil = BlockPos::new(18, 4, 10);
    let mush_pos = BlockPos::new(18, 5, 10);
    world.set_block_in_dim(0, mush_soil, 1 << 4); // Stone
    assert!(
        !can_block_stay_in_dim(0, mush_pos, 39 << 4, &mut world),
        "Mushroom on Stone in bright midday (light=15) must NOT stay"
    );
    world.set_block_in_dim(0, mush_soil, 110 << 4); // Mycelium
    assert!(can_block_stay_in_dim(0, mush_pos, 39 << 4, &mut world));
    world.set_block_in_dim(0, mush_soil, (3 << 4) | 2); // Podzol
    assert!(can_block_stay_in_dim(0, mush_pos, 39 << 4, &mut world));

    // 4. Crops (`59`) vs Stems (`104`) light/sky checks (`BlockCrops.java:102-104`, `BlockBush.java:57-59`)
    let farm_pos = BlockPos::new(22, 4, 10);
    let crop_pos = BlockPos::new(22, 5, 10);
    world.set_block_in_dim(0, farm_pos, 60 << 4);
    world.set_block_in_dim(0, crop_pos, 59 << 4);
    // Under open sky at night (light=4 < 8, canSeeSky=true) -> wheat stays!
    world.time_of_day = 18_000;
    assert!(can_block_stay_in_dim(0, crop_pos, 59 << 4, &mut world));
    // Enclose completely in stone roof & walls with 0 sky/block light -> wheat pops on random tick, stem stays!
    for dx in -2..=2 {
        for dz in -2..=2 {
            world.set_block_in_dim(0, BlockPos::new(22 + dx, 7, 10 + dz), 1 << 4);
        }
    }
    {
        let cp = crop_pos.chunk_pos();
        if let Some(col) = world.chunks.get_mut(&(cp.x, cp.z))
            && let Some(sec) = col.sections[(crop_pos.y as usize) >> 4].as_mut()
        {
            let idx = ChunkSectionData::index(
                crop_pos.x.rem_euclid(16) as usize,
                (crop_pos.y as usize) & 15,
                crop_pos.z.rem_euclid(16) as usize,
            );
            let mask = if (idx & 1) == 0 { 0xF0 } else { 0x0F };
            sec.sky_light[idx >> 1] &= mask;
            sec.block_light[idx >> 1] &= mask;
        }
    }
    assert!(!can_block_stay_in_dim(0, crop_pos, 59 << 4, &mut world));
    assert!(can_block_stay_in_dim(0, crop_pos, 104 << 4, &mut world));
    apply_random_block_tick_with_drops(0, crop_pos, &mut world, &players, Some(&mut next_eid));
    assert_eq!(
        world.get_block_in_dim(0, crop_pos) >> 4,
        0,
        "Dark enclosed Wheat must pop off on random tick"
    );
    world.time_of_day = 6_000;

    // 5. Vines (`106`): partial-face stripping (`BlockVine.recheckGrownSides`), ceiling support, Glass rejection
    let vine_pos = BlockPos::new(30, 5, 10);
    let north_wall = BlockPos::new(30, 5, 9);
    let east_wall = BlockPos::new(31, 5, 10);
    world.set_block_in_dim(0, north_wall, 1 << 4);
    world.set_block_in_dim(0, east_wall, 1 << 4);
    world.set_block_in_dim(0, vine_pos, (106 << 4) | 4 | 8); // North + East bits
    // Remove East wall -> East bit stripped, North bit stays!
    world.set_block_in_dim(0, east_wall, block_states::AIR);
    check_neighbor_support_in_dim(0, east_wall, &mut world, &players, &mut next_eid);
    assert_eq!(
        world.get_block_in_dim(0, vine_pos),
        (106 << 4) | 4,
        "Removing one wall of corner vine must strip only that face bit"
    );
    // Ceiling vine (`meta = 0`) under Stone stays; under Glass (`20`) fails
    let ceil_vine = BlockPos::new(33, 5, 10);
    world.set_block_in_dim(0, BlockPos::new(33, 6, 10), 1 << 4);
    assert!(can_block_stay_in_dim(0, ceil_vine, 106 << 4, &mut world));
    world.set_block_in_dim(0, BlockPos::new(33, 6, 10), 20 << 4);
    assert!(!can_block_stay_in_dim(0, ceil_vine, 106 << 4, &mut world));

    // 6. Cake (`92`) Survival left-click eats a slice (`BlockCake.onBlockClicked`, `BlockCake.java:66-68`)
    let cake_pos = BlockPos::new(11, 4, 10);
    world.set_block_in_dim(0, cake_pos, 92 << 4);
    players.get_mut(&1).unwrap().food = 10;
    handle_player_digging(1, 0, cake_pos, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block_in_dim(0, cake_pos), (92 << 4) | 1);
    assert_eq!(players[&1].food, 12);

    // 7. Bed (`26`): stale OCCUPIED bit clears automatically; Overworld Hell biome (`8`) explodes!
    world.time_of_day = 18_000;
    let bed_foot = BlockPos::new(10, 4, 11);
    let bed_head = BlockPos::new(10, 4, 12);
    world.set_block_in_dim(0, bed_foot, 26 << 4); // facing South (+Z)
    world.set_block_in_dim(0, bed_head, (26 << 4) | 8 | 4); // head + stale OCCUPIED
    try_activate_block(1, bed_head, &mut world, &mut players, &mut next_eid);
    assert!(
        players[&1].sleeping,
        "Stale OCCUPIED bed with no sleeping player must clear and let player sleep (`BlockBed.java:46-55`)"
    );
    wake_player_from_bed(1, &mut world, &mut players);
    // Set Hell biome (8) at bed_head in Overworld -> explodes!
    {
        let cp = bed_head.chunk_pos();
        let lx = bed_head.x.rem_euclid(16) as usize;
        let lz = bed_head.z.rem_euclid(16) as usize;
        let _ = world.get_or_generate_chunk_in_dim(0, cp.x, cp.z);
        world.chunks.get_mut(&(cp.x, cp.z)).unwrap().biomes[(lz << 4) | lx] = 8;
    }
    try_activate_block(1, bed_head, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block_in_dim(0, bed_head) >> 4,
        0,
        "Bed in Overworld Hell biome (8) must explode (`BlockBed.java:43`)"
    );
    // Revive player after surviving the flaming Bed explosion!
    {
        let p = players.get_mut(&1).unwrap();
        p.is_dead = false;
        p.health = 20.0;
        p.fire_ticks = 0;
    }

    // 8. Cauldron (`118`): full Water Bucket no-spill, Creative bottle lowers level, Leather Armor wash, Banner wash, Fire extinguish!
    let caul_pos = BlockPos::new(25, 4, 25);
    world.set_block_in_dim(0, caul_pos, (118 << 4) | 3);
    // Creative Glass Bottle lowers level 3 -> 2 WITHOUT adding Water Bottle or consuming Glass Bottle
    players.get_mut(&1).unwrap().gamemode = 1;
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(374, 1, 0));
    players.get_mut(&1).unwrap().held_slot = 0;
    assert!(try_activate_block(1, caul_pos, &mut world, &mut players, &mut next_eid));
    assert_eq!(world.get_block_in_dim(0, caul_pos), (118 << 4) | 2);
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| s.item_id), Some(374));
    assert!(!players[&1].inventory.iter().flatten().any(|s| s.item_id == 373));

    // Dyed Leather Helmet (`298`) washed in Survival -> `display.color` removed, level 2 -> 1
    players.get_mut(&1).unwrap().gamemode = 0;
    let mut helm = ItemStack::new(298, 1, 0);
    let mut root = NbtCompound::new();
    let mut disp = NbtCompound::new();
    disp.set_int("color", 0xFF0000);
    root.set_compound("display", disp);
    helm.nbt = Some(root);
    players.get_mut(&1).unwrap().inventory[36] = Some(helm);
    assert!(try_activate_block(1, caul_pos, &mut world, &mut players, &mut next_eid));
    assert_eq!(world.get_block_in_dim(0, caul_pos), (118 << 4) | 1);
    assert!(
        players[&1].inventory[36]
            .as_ref()
            .and_then(|s| s.nbt.as_ref())
            .and_then(|n| n.get_compound("display"))
            .and_then(|d| d.get_int("color"))
            .is_none(),
        "Dyed leather armor must lose display.color on Cauldron wash"
    );

    // Patterned Banner (`425`) washed -> pops last pattern, level 1 -> 0
    let mut banner = ItemStack::new(425, 1, 15);
    let mut broot = NbtCompound::new();
    let mut be = NbtCompound::new();
    let mut pat1 = NbtCompound::new();
    pat1.set_string("Pattern", "bs");
    pat1.set_int("Color", 1);
    let mut pat2 = NbtCompound::new();
    pat2.set_string("Pattern", "cr");
    pat2.set_int("Color", 4);
    be.set_list("Patterns", vec![NbtTag::Compound(pat1), NbtTag::Compound(pat2)]);
    broot.set_compound("BlockEntityTag", be);
    banner.nbt = Some(broot);
    players.get_mut(&1).unwrap().inventory[36] = Some(banner);
    assert!(try_activate_block(1, caul_pos, &mut world, &mut players, &mut next_eid));
    assert_eq!(world.get_block_in_dim(0, caul_pos), 118 << 4);
    assert_eq!(
        players[&1].inventory[36]
            .as_ref()
            .and_then(|s| s.nbt.as_ref())
            .and_then(|n| n.get_compound("BlockEntityTag"))
            .and_then(|b| b.get_list("Patterns"))
            .map(|l| l.len()),
        Some(1),
        "Banner wash must pop exactly 1 pattern layer"
    );

    // Burning player & burning mob extinguished by water-filled Cauldron (`BlockCauldron.java:67-74`)
    world.set_block_in_dim(0, caul_pos, (118 << 4) | 3);
    {
        let p = players.get_mut(&1).unwrap();
        p.x = f64::from(caul_pos.x) + 0.5;
        p.y = f64::from(caul_pos.y) + 0.35;
        p.z = f64::from(caul_pos.z) + 0.5;
        p.fire_ticks = 100;
    }
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert!(players[&1].fire_ticks <= 0, "Burning player in water cauldron must be extinguished");
    assert_eq!(world.get_block_in_dim(0, caul_pos), (118 << 4) | 2);

    let burn_mob = spawn_server_mob_in_dim(
        90,
        0,
        f64::from(caul_pos.x) + 0.5,
        f64::from(caul_pos.y) + 0.35,
        f64::from(caul_pos.z) + 0.5,
        &mut world,
        &players,
        &mut next_eid,
    )
    .unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == burn_mob).unwrap().fire_ticks = 100;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == burn_mob).unwrap().fire_ticks,
        0,
        "Burning mob in water cauldron must be extinguished"
    );
    assert_eq!(world.get_block_in_dim(0, caul_pos), (118 << 4) | 1);
    world.mobs.retain(|m| m.entity_id != burn_mob);

    // 9. Daylight Detector (`151`) blocked from toggling in Adventure mode (`BlockDaylightDetector.java:67`)
    let dd_pos = BlockPos::new(14, 4, 12);
    world.set_block_in_dim(0, dd_pos, 151 << 4);
    players.get_mut(&1).unwrap().gamemode = 2; // Adventure
    assert!(!try_activate_block(1, dd_pos, &mut world, &mut players, &mut next_eid));
    assert_eq!(world.get_block_in_dim(0, dd_pos) >> 4, 151);
    players.get_mut(&1).unwrap().gamemode = 0;

    // 10. Chest (`54`): sitting Ocelot (`98`) blocks opening & triple-chest placement is rejected (`BlockChest.java:196, 402`)
    let c1 = BlockPos::new(10, 4, 15);
    let c2 = BlockPos::new(11, 4, 15);
    let c3 = BlockPos::new(12, 4, 15);
    world.set_block_in_dim(0, c1, (54 << 4) | 2);
    world.set_block_in_dim(0, c2, (54 << 4) | 2);
    let cat_eid = spawn_server_mob_in_dim(98, 0, 10.5, 5.0, 15.5, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == cat_eid).unwrap().sitting = true;
    players.get_mut(&1).unwrap().open_window = None;
    open_container_for_player(1, c2, 54, &mut world, &mut players);
    assert!(
        players[&1].open_window.is_none(),
        "Sitting Ocelot on one half of double chest must block opening (`BlockChest.java:420-431`)"
    );
    world.mobs.retain(|m| m.entity_id != cat_eid);
    // Attempt placing 3rd chest next to double chest -> rejected!
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 12.5;
        p.y = 4.0;
        p.z = 17.5;
        p.inventory[36] = Some(ItemStack::new(54, 1, 0));
        p.held_slot = 0;
    }
    handle_block_placement(
        1,
        BlockPos::new(12, 3, 15),
        1,
        Some(ItemStack::new(54, 1, 0)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.get_block_in_dim(0, c3) >> 4,
        0,
        "Placing a 3rd adjacent Chest must be rejected (`BlockChest.java:196-210`)"
    );

    // 11. Wooden Button (`143`) stays pressed while an Arrow intersects it (`BlockButton.java:185-235`)
    let btn_pos = BlockPos::new(20, 5, 20);
    world.set_block_in_dim(0, BlockPos::new(20, 5, 21), 1 << 4);
    world.set_block_in_dim(0, btn_pos, (143 << 4) | 4 | 8); // pressed wooden button
    world.scheduled_updates.push(ScheduledBlockUpdate {
        due_tick: world.world_age + 1,
        priority: 0,
        dimension: 0,
        pos: btn_pos,
        expected_block_id: 143,
        new_state: (143 << 4) | 4,
        click_sound: true,
    });
    let arrow_eid = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: arrow_eid,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 1,
        dimension: 0,
        x: 20.5,
        y: 5.5,
        z: 20.5,
        vx: 0.0,
        vy: 0.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 0.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 5,
        potion_damage: 0,
        bow_power: 0,
        bow_punch: 0,
        bow_flame: false,
        eye_target_x: 0.0,
        eye_target_y: 0.0,
        eye_target_z: 0.0,
        eye_drop_on_despawn: false,
        in_ground: true,
        stuck_block: Some(btn_pos),
        can_pickup: true,
        ticks_in_ground: 1,
    });
    world.world_age += 1;
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    assert_ne!(
        world.get_block_in_dim(0, btn_pos) & 8,
        0,
        "Arrow intersecting Wooden Button must keep it pressed & reschedule +30t"
    );
    world.projectiles.retain(|pr| pr.entity_id != arrow_eid);
    world.world_age += 30;
    tick_scheduled_updates(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block_in_dim(0, btn_pos) & 8,
        0,
        "Removing arrow must let Wooden Button release on rescheduled tick"
    );

    // 12. Nether Portal (`90`) Overworld random-tick spawns PigZombie (`57`) (`BlockPortal.java:70-89`)
    let np_floor = BlockPos::new(40, 4, 40);
    let np_block = BlockPos::new(40, 5, 40);
    world.set_block_in_dim(0, np_floor, 49 << 4);
    world.set_block_in_dim(0, np_block, (90 << 4) | 1);
    world.mobs.clear();
    let mut spawned_pz = false;
    for _ in 0..8000 {
        apply_random_block_tick_with_drops(0, np_block, &mut world, &players, Some(&mut next_eid));
        if world.mobs.iter().any(|m| m.mob_type == 57) {
            spawned_pz = true;
            break;
        }
    }
    assert!(spawned_pz, "Overworld Nether Portal random ticks must spawn PigZombie (`BlockPortal.java:70-89`)");
    world.mobs.clear();

    // 13. Sneaking with Music Disc (`2256`) on empty Jukebox (`84:0`) inserts the disc (`ItemRecord.java:27-40`)
    let jb_pos = BlockPos::new(12, 4, 16);
    world.set_block_in_dim(0, jb_pos, 84 << 4);
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 12.5;
        p.y = 4.0;
        p.z = 17.5;
        p.is_sneaking = true;
        p.inventory[36] = Some(ItemStack::new(2256, 1, 0));
        p.held_slot = 0;
    }
    handle_block_placement(
        1,
        jb_pos,
        1,
        Some(ItemStack::new(2256, 1, 0)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(world.get_block_in_dim(0, jb_pos), (84 << 4) | 1);
    assert_eq!(world.jukeboxes.get(&(0, jb_pos)), Some(&2256));
    players.get_mut(&1).unwrap().is_sneaking = false;

    // 14. Water Bucket in air ignores non-colliding Torch (`Item.java:365` `ignoreBlockWithoutBoundingBox=true`)
    // and washes away Torch (`50`) via `try_place_bucket_liquid_in_dim` (`ItemBucket.java:92-121`)
    let torch_pos = BlockPos::new(60, 4, 60);
    let wall_behind = BlockPos::new(60, 4, 59);
    world.set_block_in_dim(0, wall_behind, 1 << 4);
    world.set_block_in_dim(0, torch_pos, (50 << 4) | 5);
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 60.5;
        p.y = 3.0;
        p.z = 62.5;
        p.yaw = 180.0; // looking North (-Z) toward (60, 4, 59) through (60, 4, 60)
        p.pitch = 0.0;
        p.inventory[36] = Some(ItemStack::new(326, 1, 0)); // Water Bucket
        p.held_slot = 0;
    }
    handle_use_item_in_air(
        1,
        36,
        &ItemStack::new(326, 1, 0),
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.get_block_in_dim(0, torch_pos) >> 4,
        8,
        "Water bucket used in air must wash away non-solid Torch (`ItemBucket.java:110-118`)"
    );

    // 15. Mob landing on Farmland (`60`) tramples ONLY when `mobGriefing == true` (`BlockFarmland.java:61-70`)
    let tramp_farm = BlockPos::new(50, 4, 50);
    world.set_block_in_dim(0, tramp_farm, 60 << 4);
    let cow_tramp = spawn_server_mob_in_dim(92, 0, 50.5, 9.0, 50.5, &mut world, &players, &mut next_eid).unwrap();
    world.gamerules.mob_griefing = false;
    for _ in 0..30 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.get_block_in_dim(0, tramp_farm) >> 4,
        60,
        "Mob landing on Farmland with mobGriefing=false must NOT trample it"
    );
    // Now drop with mobGriefing=true from 5 blocks high (`fall_distance > 1.5` -> 100% trample!)
    world.gamerules.mob_griefing = true;
    {
        let c = world.mobs.iter_mut().find(|m| m.entity_id == cow_tramp).unwrap();
        c.x = 50.5;
        c.y = 10.0;
        c.z = 50.5;
        c.vx = 0.0;
        c.vy = 0.0;
        c.vz = 0.0;
        c.on_ground = false;
    }
    for _ in 0..35 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.get_block_in_dim(0, tramp_farm) >> 4,
        3,
        "Mob landing on Farmland from height with mobGriefing=true must trample it to Dirt"
    );
}

#[test]
fn pass30_blocks_log_decay_redstone_ore_silverfish_piston_head_quartz_hay_doubleplant_parity() {
    let mut cfg = IntegratedServerConfig::default();
    cfg.allow_cheats = true;
    cfg.superflat = true;
    let mut world = ServerWorld::new(cfg, Arc::new(SuperflatChunkProvider), None);
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 100, "BlockTester", 0, 8.5, 4.0, 8.5);
    players.insert(1, p1);
    let mut next_eid = 200;
    let _ = world.get_or_generate_chunk(0, 0);
    let _ = world.get_or_generate_chunk(1, 0);

    // 1. BlockLog.breakBlock (±4) & BlockLeaves.breakBlock (±1) CHECK_DECAY (bit 8) + updateTick!
    let log_pos = BlockPos::new(10, 5, 10);
    let leaf_near = BlockPos::new(13, 5, 10); // 3 blocks away from log (within ±4)
    let leaf_far = BlockPos::new(14, 5, 10);  // 4 blocks away from log, 1 block from leaf_near
    let leaf_keep_log = BlockPos::new(10, 5, 16);
    let leaf_keep = BlockPos::new(11, 5, 16);
    world.set_block(log_pos, 17 << 4);
    world.set_block(leaf_near, 18 << 4); // DECAYABLE, CHECK_DECAY=false
    world.set_block(leaf_far, 18 << 4);
    world.set_block(leaf_keep_log, 17 << 4);
    world.set_block(leaf_keep, (18 << 4) | 8); // CHECK_DECAY=true but connected to log
    // Untouched leaf without CHECK_DECAY does NOT decay on random tick.
    apply_random_block_tick_with_drops(0, leaf_near, &mut world, &players, Some(&mut next_eid));
    assert_eq!(world.get_block(leaf_near) >> 4, 18, "Leaf without CHECK_DECAY must not decay before log breaks");
    // Leaf with CHECK_DECAY=true next to a log clears CHECK_DECAY silently instead of decaying.
    apply_random_block_tick_with_drops(0, leaf_keep, &mut world, &players, Some(&mut next_eid));
    assert_eq!(world.get_block(leaf_keep), 18 << 4, "Connected leaf must clear CHECK_DECAY (BlockLeaves.java:123)");
    // Breaking log sets CHECK_DECAY (bit 8) on leaves within ±4!
    world.set_block(log_pos, 0);
    assert_eq!(world.get_block(leaf_near) & 8, 8, "BlockLog.breakBlock must set CHECK_DECAY on leaves within ±4");
    assert_eq!(world.get_block(leaf_far) & 8, 8, "BlockLog.breakBlock must set CHECK_DECAY at distance 4");
    // Clear leaf_far's CHECK_DECAY to verify leaf_near decay cascades CHECK_DECAY to ±1!
    world.set_block(leaf_far, 18 << 4);
    apply_random_block_tick_with_drops(0, leaf_near, &mut world, &players, Some(&mut next_eid));
    assert_eq!(world.get_block(leaf_near) >> 4, 0, "Disconnected leaf with CHECK_DECAY must decay");
    assert_eq!(world.get_block(leaf_far) & 8, 8, "BlockLeaves.breakBlock must set CHECK_DECAY on ±1 neighbor leaves");

    // 2. Adventure mode (gamemode == 2) breaking Piston Head (34) drops Piston Base (33) & Flower Pot (140) drops potted item!
    let pbase = BlockPos::new(6, 4, 6);
    let phead = BlockPos::new(7, 4, 6);
    world.set_block(pbase, (33 << 4) | 5 | 8); // Extended normal piston facing EAST
    world.set_block(phead, (34 << 4) | 5);     // Piston head facing EAST
    let mut adv_tool = ItemStack::new(278, 1, 0);
    let mut cd_nbt = NbtCompound::new();
    cd_nbt.set_list(
        "CanDestroy",
        vec![
            NbtTag::String("minecraft:piston_head".to_string()),
            NbtTag::String("minecraft:flower_pot".to_string()),
        ],
    );
    adv_tool.nbt = Some(cd_nbt);
    {
        let p = players.get_mut(&1).unwrap();
        p.gamemode = 2; // Adventure
        p.inventory[36] = Some(adv_tool);
        p.held_slot = 0;
    }
    world.dropped_items.clear();
    handle_player_digging_with_face(1, 2, phead, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(pbase) >> 4, 0, "Breaking Piston Head must clear paired Piston Base");
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 33),
        "Adventure mode breaking Piston Head must drop paired Piston Base (BlockPistonExtension.java:61-64)"
    );
    let pot_pos = BlockPos::new(8, 4, 6);
    world.set_block(pot_pos, (140 << 4) | 1);
    world.flower_pots.insert((0, pot_pos), (38, 0)); // Poppy in Flower Pot
    world.dropped_items.clear();
    handle_player_digging_with_face(1, 0, pot_pos, 1, &mut world, &mut players, &mut next_eid);
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 38),
        "Adventure mode breaking Flower Pot must drop potted plant (BlockFlowerPot.java:183-189)"
    );

    // 3. BlockPistonExtension.onNeighborBlockChange forwards neighbor update from Piston Head (34) to Piston Base (33)!
    let bud_base = BlockPos::new(15, 4, 15);
    let bud_head = BlockPos::new(16, 4, 15);
    let bud_trigger = BlockPos::new(17, 4, 15); // 2 blocks from bud_base, adjacent to bud_head!
    world.set_block(bud_base, (33 << 4) | 5 | 8); // Extended normal piston EAST, currently UNPOWERED (BUD state)
    world.set_block(bud_head, (34 << 4) | 5);
    world.set_block(bud_trigger, 1 << 4);
    propagate_redstone_in_dim(0, bud_trigger, &mut world, &players, &mut next_eid);
    assert_eq!(
        world.get_block(bud_base) >> 4,
        36,
        "Neighbor update hitting Piston Head (34) must forward to paired Piston Base and trigger retraction (BlockPistonExtension.java:166-168)"
    );

    // 4. BlockRedstoneOre (73 & 74): punch, right-click (returns false), and step emit REDSTONE (30) particles!
    let ore_pos = BlockPos::new(9, 4, 8);
    world.set_block(ore_pos, 73 << 4);
    world.set_block(BlockPos::new(9, 5, 8), 0); // exposed top face
    players.get_mut(&1).unwrap().gamemode = 0;
    while rx1.try_recv().is_ok() {}
    handle_player_digging_with_face(1, 0, ore_pos, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(ore_pos) >> 4, 74, "Punching Redstone Ore must light 73 -> 74");
    let mut redstone_particles = 0usize;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if pkt.id == 0x2A
            && pkt.payload.len() >= 4
            && i32::from_be_bytes([pkt.payload[0], pkt.payload[1], pkt.payload[2], pkt.payload[3]]) == 30
        {
            redstone_particles += 1;
        }
    }
    assert!(redstone_particles >= 1, "Punching Redstone Ore must emit REDSTONE (30) particles");
    // Right-clicking ALREADY LIT Redstone Ore (74) still emits particles AND returns false!
    while rx1.try_recv().is_ok() {}
    let consumed = try_activate_block(1, ore_pos, &mut world, &mut players, &mut next_eid);
    assert!(!consumed, "BlockRedstoneOre.onBlockActivated must return false so block placement still proceeds");
    let mut lit_click_particles = 0usize;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if pkt.id == 0x2A
            && pkt.payload.len() >= 4
            && i32::from_be_bytes([pkt.payload[0], pkt.payload[1], pkt.payload[2], pkt.payload[3]]) == 30
        {
            lit_click_particles += 1;
        }
    }
    assert!(lit_click_particles >= 1, "Right-clicking lit Redstone Ore (74) must still emit REDSTONE particles");

    // 5. BlockSilverfish (97) destroyed by explosion spawns Silverfish (60) + EXPLOSION_NORMAL (0) smoke!
    let sf_pos = BlockPos::new(20, 4, 20);
    world.set_block(sf_pos, 97 << 4);
    world.mobs.clear();
    while rx1.try_recv().is_ok() {}
    trigger_explosion_in_dim(0, 20.5, 4.5, 20.5, 4.0, true, &mut world, &mut players, &mut next_eid);
    assert!(
        world.mobs.iter().any(|m| m.mob_type == 60),
        "Explosion destroying Monster Egg (97) must spawn Silverfish (60) (BlockSilverfish.java:57-64)"
    );
    let mut smoke_cnt = 0usize;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if pkt.id == 0x2A
            && pkt.payload.len() >= 4
            && i32::from_be_bytes([pkt.payload[0], pkt.payload[1], pkt.payload[2], pkt.payload[3]]) == 0
        {
            smoke_cnt += 1;
        }
    }
    assert!(smoke_cnt >= 20, "Silverfish spawn from Monster Egg must emit 20 EXPLOSION_NORMAL (0) smoke particles");

    // 6. BlockDoublePlant.isReplaceable: upper half of Double Tall Grass (175:2) is replaceable, Sunflower (175:0) is NOT!
    let dp_low = BlockPos::new(11, 4, 8);
    let dp_up = BlockPos::new(11, 5, 8);
    world.set_block(BlockPos::new(11, 3, 8), 2 << 4);
    world.set_block(dp_low, (175 << 4) | 2); // Double Tallgrass lower
    world.set_block(dp_up, (175 << 4) | 8);  // Upper half
    assert!(
        is_replaceable_block_at_in_dim(0, dp_up, &mut world),
        "Upper half of Double Tallgrass must be replaceable (BlockDoublePlant.java:65-72)"
    );
    players.get_mut(&1).unwrap().gamemode = 1;
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(1, 64, 0));
    handle_block_placement(
        1,
        dp_up,
        1,
        Some(ItemStack::new(1, 64, 0)),
        8,
        8,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(world.get_block(dp_up) >> 4, 1, "Placing Stone on upper Double Tallgrass must replace it in-place");
    assert_eq!(world.get_block(dp_low) >> 4, 0, "Replacing upper Double Tallgrass must pop lower half");
    // Sunflower upper half must NOT be replaceable:
    let sf_low = BlockPos::new(12, 4, 8);
    let sf_up = BlockPos::new(12, 5, 8);
    world.set_block(BlockPos::new(12, 3, 8), 2 << 4);
    world.set_block(sf_low, 175 << 4);       // Sunflower lower (variant 0)
    world.set_block(sf_up, (175 << 4) | 8);  // Upper half
    assert!(
        !is_replaceable_block_at_in_dim(0, sf_up, &mut world),
        "Upper half of Sunflower must NOT be replaceable"
    );

    // 7. BlockHugeMushroom.onBlockPlaced sets ALL_OUTSIDE (meta = 14)!
    let mush_base = BlockPos::new(7, 3, 9);
    let mush_pos = BlockPos::new(7, 4, 9);
    world.set_block(mush_base, 1 << 4);
    world.set_block(mush_pos, 0);
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(100, 1, 0));
    handle_block_placement(
        1,
        mush_base,
        1,
        Some(ItemStack::new(100, 1, 0)),
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.get_block(mush_pos),
        (100 << 4) | 14,
        "Placing Huge Mushroom block must set default ALL_OUTSIDE meta 14 (BlockHugeMushroom.java:93-95)"
    );

    // 8. BlockTorch.onBlockPlaced fallback: clicking bottom of ceiling (face == 0) above solid floor places floor torch (meta = 5)!
    let ceil_pos = BlockPos::new(8, 5, 10);
    let torch_pos = BlockPos::new(8, 4, 10);
    world.set_block(BlockPos::new(8, 3, 10), 1 << 4); // Solid stone floor
    world.set_block(torch_pos, 0);
    world.set_block(ceil_pos, 1 << 4); // Ceiling block
    // Ensure all 4 horizontal walls around torch_pos are Air so fallback lands on floor (UP, meta = 5)
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        world.set_block(BlockPos::new(8 + dx, 4, 10 + dz), 0);
    }
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(50, 1, 0));
    handle_block_placement(
        1,
        ceil_pos,
        0, // DOWN face of ceiling!
        Some(ItemStack::new(50, 1, 0)),
        8,
        0,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.get_block(torch_pos),
        (50 << 4) | 5,
        "BlockTorch.onBlockPlaced must fall back to floor (meta 5) when clicking bottom of ceiling (BlockTorch.java:74-86)"
    );

    // 9. BlockBeacon.onNeighborBlockChange updates beacon pyramid level immediately without waiting for 80-tick cycle!
    let bpos = BlockPos::new(10, 5, 5);
    for dx in -1..=1 {
        for dz in -1..=1 {
            world.set_block(BlockPos::new(bpos.x + dx, bpos.y - 1, bpos.z + dz), 42 << 4); // Iron Blocks
        }
    }
    // Leave center block missing initially
    let center_pyr = BlockPos::new(bpos.x, bpos.y - 1, bpos.z);
    world.set_block(center_pyr, 1 << 4);
    world.set_block(bpos, 138 << 4);
    world.world_age = 17; // NOT divisible by 80!
    assert_eq!(world.beacons.get(&(0, bpos)).map(|b| b.levels), Some(0));
    while rx1.try_recv().is_ok() {}
    // Complete pyramid right beneath beacon and fire neighbor change!
    world.set_block(center_pyr, 42 << 4);
    on_block_changed_in_dim(0, center_pyr, &mut world, &players, &mut next_eid);
    assert_eq!(
        world.beacons.get(&(0, bpos)).map(|b| b.levels),
        Some(1),
        "BlockBeacon.onNeighborBlockChange must recompute pyramid levels immediately (BlockBeacon.java:75-81)"
    );
    let mut saw_beacon_s35 = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if pkt.id == 0x35 && pkt.payload.len() >= 9 && pkt.payload[8] == 3 {
            saw_beacon_s35 = true;
        }
    }
    assert!(saw_beacon_s35, "Immediate Beacon level update must broadcast S35 action 3");
}

fn fluid_scene() -> ServerWorld {
    ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            seed: 189,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    )
}

#[test]
fn fluid_fall_before_horizontal_spread_and_delayed_source() {
    let mut world = fluid_scene();
    let mut players = HashMap::new();
    let mut eid = 1;
    let elevated = BlockPos::new(4, 6, 4);
    let left = BlockPos::new(9, 4, 9);
    let middle = BlockPos::new(10, 4, 9);
    let right = BlockPos::new(11, 4, 9);
    world.set_block(right, 9 << 4);
    for p in [elevated, left] {
        assert!(try_place_bucket_liquid_in_dim(
            0, p, true, &mut world, &players, &mut eid
        ));
    }
    world.world_age = 5;
    tick_fluid_queue(&mut world, &mut players, &mut eid);
    assert_eq!(world.get_block(BlockPos::new(4, 5, 4)), (8 << 4) | 8);
    assert_eq!(world.get_block(BlockPos::new(5, 6, 4)), 0);
    assert_eq!(world.get_block(middle), (8 << 4) | 1);
    assert_eq!(world.get_block(right), 8 << 4);
    world.world_age = 10;
    tick_fluid_queue(&mut world, &mut players, &mut eid);
    assert_eq!(world.get_block(BlockPos::new(5, 6, 4)), (8 << 4) | 1);
    assert_eq!(world.get_block(middle), 8 << 4);
}

#[test]
fn fluid_mixing_on_first_contact_and_stale_ticks() {
    let mut world = fluid_scene();
    let mut players = HashMap::new();
    let mut eid = 1;
    let water = BlockPos::new(4, 4, 4);
    let lava = BlockPos::new(6, 4, 4);
    let replaced = BlockPos::new(11, 4, 11);
    world.set_block(lava, 11 << 4);
    assert!(try_place_bucket_liquid_in_dim(
        0, water, true, &mut world, &players, &mut eid
    ));
    world.set_block(replaced, 8 << 4);
    enqueue_fluid_pos_in_dim(0, replaced, 5, &mut world);
    world.set_block(replaced, 10 << 4);
    enqueue_fluid_pos_in_dim(0, replaced, 30, &mut world);
    let mut expected = world.rng;
    expected.next_float();
    expected.next_float();
    world.world_age = 5;
    tick_fluid_queue(&mut world, &mut players, &mut eid);
    assert_eq!(world.get_block(lava), 49 << 4);
    assert_eq!(world.rng, expected, "only the fizz pitch uses world RNG");
    assert_eq!(world.get_block(BlockPos::new(12, 4, 11)), 0);
    world.world_age = 30;
    tick_fluid_queue(&mut world, &mut players, &mut eid);
    assert_eq!(world.get_block(BlockPos::new(12, 4, 11)), (10 << 4) | 2);
}

#[test]
fn fluid_sponge_reaches_the_vanilla_last_layer() {
    let mut world = fluid_scene();
    let players = HashMap::new();
    let mut eid = 1;
    let mut pool = Vec::new();
    for x in 5..=11 {
        for z in 5..=11 {
            for y in 4..=6 {
                let p = BlockPos::new(x, y, z);
                world.set_block(p, 9 << 4);
                pool.push(p);
            }
        }
    }
    let center = BlockPos::new(8, 4, 8);
    world.set_block(center, 19 << 4);
    on_block_changed_in_dim(0, center, &mut world, &players, &mut eid);
    pool.retain(|p| matches!(world.get_block(*p) >> 4, 8 | 9));
    assert_eq!(world.get_block(center), (19 << 4) | 1);
    assert_eq!(pool.len(), 81);
    assert_eq!(pool.iter().filter(|p| p.z < 8).count(), 38);
    assert_eq!(pool.iter().filter(|p| p.z > 8).count(), 41);
}

#[test]
fn fluid_falling_block_moves_on_spawn_tick() {
    let mut world = fluid_scene();
    let mut players = HashMap::new();
    let mut eid = 1;
    for y in 4..=6 {
        world.set_block(BlockPos::new(8, y, 8), 9 << 4);
        for (x, z) in [(7, 8), (9, 8), (8, 7), (8, 9)] {
            world.set_block(BlockPos::new(x, y, z), 1 << 4);
        }
    }
    let top = BlockPos::new(8, 9, 8);
    world.set_block(top, 12 << 4);
    on_block_changed_in_dim(0, top, &mut world, &players, &mut eid);
    for tick in 1..=18 {
        world.world_age = tick;
        tick_falling_blocks(&mut world, &mut players, &mut eid);
        tick_fluid_queue(&mut world, &mut players, &mut eid);
        tick_scheduled_updates(&mut world, &mut players, &mut eid);
        if tick == 2 {
            assert_eq!(world.falling_blocks[0].fall_time, 1);
        }
        assert_eq!(
            world.get_block(BlockPos::new(8, 4, 8)) >> 4 == 12,
            tick == 18
        );
    }
    assert!(world.falling_blocks.is_empty());
}

fn blast_scene(
    x: f64,
    z: f64,
) -> (
    ServerWorld,
    HashMap<u64, ConnectedPlayer>,
    mpsc::Receiver<WriterCmd>,
) {
    let mut world = fluid_scene();
    world.config.difficulty = 2;
    world.gamerules.do_tile_drops = false;
    let (p, rx) = make_wave8_player(1, 11, "Defender", 0, x, 64.0, z);
    (world, HashMap::from([(1, p)]), rx)
}

fn blast_centers(rx: &mpsc::Receiver<WriterCmd>) -> Vec<(f32, f32)> {
    rx.try_iter()
        .filter_map(|msg| {
            let WriterCmd::Send(wire) = msg else {
                return None;
            };
            match ServerPacket::decode(wire.id, &wire.payload).ok()? {
                ServerPacket::Explosion { x, y, .. } => Some((x, y)),
                _ => None,
            }
        })
        .collect()
}

fn blast_wall(world: &mut ServerWorld, x: i32, id: u16) {
    for y in 64..=66 {
        for z in -1..=1 {
            world.set_block(BlockPos::new(x, y, z), id << 4);
        }
    }
}

#[test]
fn explosion_ray_stops_at_floored_end_in_both_directions() {
    let mut world = fluid_scene();
    let floor = BlockPos::new(0, 63, 0);
    world.set_block(floor, 1 << 4);
    let from = [5.0, 65.62, 0.5];
    let end = [0.5, 64.0, 0.5];
    assert!(raycast_server_blocks(&mut world, 0, from, end).is_none());
    assert!(raycast_server_blocks(&mut world, 0, end, from).is_none());
    assert_eq!(
        raycast_server_blocks(&mut world, 0, from, [0.5, 63.99, 0.5])
            .unwrap()
            .pos,
        floor
    );
    world.set_block(floor, 0);
    let block = BlockPos::new(0, 64, 0);
    world.set_block(block, 1 << 4);
    assert_eq!(
        raycast_server_blocks(&mut world, 0, [0.5, 62.5, 0.5], end)
            .unwrap()
            .pos,
        block
    );
}

#[test]
fn explosion_selection_shapes_and_living_source_velocity() {
    for (id, x, hp) in [(30, 1, 19.0), (85, 4, 8.0)] {
        let (mut world, mut players, _rx) = blast_scene(5.5, 0.2);
        world.set_block(BlockPos::new(x, 63, 0), 1 << 4);
        world.set_block(BlockPos::new(x, 64, 0), id << 4);
        trigger_explosion_in_dim(
            0,
            0.5,
            64.06125,
            0.5,
            4.0,
            false,
            &mut world,
            &mut players,
            &mut 100,
        );
        assert_eq!(players[&1].health, hp);
    }
    let (mut world, mut players, rx) = blast_scene(5.0, 0.5);
    world.set_block(BlockPos::new(0, 63, 0), 1 << 4);
    trigger_explosion_full_in_dim_ex(
        0,
        0.5,
        64.0,
        0.5,
        3.0,
        false,
        false,
        false,
        false,
        Some(12),
        &mut world,
        &mut players,
        &mut 100,
    );
    assert_eq!(players[&1].health, 12.0);
    let mut impulse = None;
    let mut velocity = None;
    for msg in rx.try_iter() {
        let WriterCmd::Send(wire) = msg else { continue };
        match ServerPacket::decode(wire.id, &wire.payload) {
            Ok(ServerPacket::Explosion { player_motion, .. }) => impulse = Some(player_motion),
            Ok(ServerPacket::EntityVelocity {
                entity_id: 11,
                vx,
                vy,
                ..
            }) => velocity = Some((vx, vy)),
            _ => {}
        }
    }
    assert!((impulse.unwrap()[0] - 0.23522186).abs() < 0.00001);
    assert_eq!(velocity, Some((5081, 3877)));
}

#[test]
fn explosion_cart_threshold_and_nested_packet_order() {
    for shielded in [true, false] {
        let (mut world, mut players, rx) = blast_scene(9.5, 0.5);
        let mut eid = 100;
        if shielded {
            blast_wall(&mut world, 2, 49);
        }
        let cart = spawn_server_vehicle(
            VehicleKind::TntMinecart,
            0,
            4.5,
            64.,
            0.5,
            0.,
            &mut world,
            &players,
            &mut eid,
        );
        trigger_explosion_in_dim(
            0,
            0.5,
            64.06125,
            0.5,
            4.,
            true,
            &mut world,
            &mut players,
            &mut eid,
        );
        let blasts = blast_centers(&rx);
        if shielded {
            assert_eq!(world.vehicles.len(), 1);
            assert_eq!(world.vehicle_extra[&cart].damage_taken, 10.0);
            assert_eq!(players[&1].health, 20.0);
            assert_eq!(blasts, vec![(0.5, 64.06125)]);
        } else {
            assert!(world.vehicles.is_empty());
            assert_eq!(players[&1].health, 3.0);
            assert_eq!(blasts, vec![(4.5, 64.0), (0.5, 64.06125)]);
        }
    }
}

#[test]
fn explosion_crystal_uses_cover_before_the_parent_crater() {
    let (mut world, mut players, rx) = blast_scene(10.5, 0.5);
    blast_wall(&mut world, 3, 20);
    world.ender_crystals.push(EnderCrystal {
        entity_id: 99,
        dimension: 0,
        x: 1.5,
        y: 64.,
        z: 0.5,
    });
    trigger_explosion_in_dim(
        0,
        0.5,
        64.,
        0.5,
        4.,
        true,
        &mut world,
        &mut players,
        &mut 100,
    );
    assert_eq!(players[&1].health, 19.);
    assert_eq!(blast_centers(&rx), vec![(1.5, 64.), (0.5, 64.)]);
}

#[test]
fn explosion_fuse_and_same_tick_tnt_chain() {
    for fuse in [0, 1, 2, 10, 20, 80] {
        let mut world = fluid_scene();
        let mut players = HashMap::new();
        let mut eid = 100;
        spawn_primed_tnt_in_dim(
            0,
            BlockPos::new(0, 180, 0),
            fuse,
            &mut world,
            &players,
            &mut eid,
        );
        for _ in 0..fuse {
            tick_primed_tnt(&mut world, &mut players, &mut eid);
        }
        assert_eq!(world.primed_tnts[0].fuse, 0);
        tick_primed_tnt(&mut world, &mut players, &mut eid);
        assert!(world.primed_tnts.is_empty());
    }
    let (mut world, mut players, rx) = blast_scene(8.5, 0.5);
    let mut eid = 100;
    for x in [0, 2] {
        spawn_primed_tnt_in_dim(
            0,
            BlockPos::new(x, 64, 0),
            0,
            &mut world,
            &players,
            &mut eid,
        );
        let t = world.primed_tnts.last_mut().unwrap();
        t.vx = 0.;
        t.vy = 0.;
        t.vz = 0.;
    }
    tick_primed_tnt(&mut world, &mut players, &mut eid);
    assert_eq!(players[&1].health, 5.0);
    let packets = blast_centers(&rx);
    assert_eq!(packets.len(), 2);
    assert!((packets[1].0 - 3.2499437).abs() < 0.00001);
}

#[test]
fn explosion_dropped_item_health_and_nether_star_impulse() {
    let mut world = fluid_scene();
    let mut players = HashMap::new();
    let mut eid = 100;
    blast_wall(&mut world, 2, 49);
    for id in [264, 399] {
        spawn_dropped_item_at_in_dim(
            0,
            4.5,
            64.,
            0.5,
            ItemStack::new(id, 1, 0),
            10,
            &mut world,
            &players,
            &mut eid,
        );
        world.dropped_items.last_mut().unwrap().vx = 0.;
    }
    for _ in 0..4 {
        trigger_explosion_in_dim(
            0,
            0.5,
            64.06125,
            0.5,
            4.,
            false,
            &mut world,
            &mut players,
            &mut eid,
        );
    }
    assert_eq!(world.dropped_items[0].health, 1);
    assert_eq!(world.dropped_items[1].health, 5);
    trigger_explosion_in_dim(
        0,
        0.5,
        64.06125,
        0.5,
        4.,
        false,
        &mut world,
        &mut players,
        &mut eid,
    );
    assert_eq!(world.dropped_items.len(), 1);
    blast_wall(&mut world, 2, 0);
    trigger_explosion_in_dim(
        0,
        0.5,
        64.06125,
        0.5,
        4.,
        false,
        &mut world,
        &mut players,
        &mut eid,
    );
    assert_eq!(world.dropped_items[0].stack.item_id, 399);
    assert!(world.dropped_items[0].vx > 0.49);
}

#[test]
fn streaming_natural_spring_starts_waterfall_without_player_action() {
    // Default generator seed 189. A spring in the cave wall at (66,41,-40)
    // emits a level-one flow above a 22-block drop.
    let mut world = ServerWorld::new(
        IntegratedServerConfig { seed: 189, superflat: false, ..Default::default() },
        Arc::new(DefaultOverworldChunkProvider::new(189)), None,
    );
    let (mut viewer, rx) = make_wave8_player(1, 21, "Flyer", 0, 68.5, 37., -44.5);
    viewer.gamemode = 1;
    viewer.is_flying = true;
    viewer.pending_chunks.clear();
    viewer.pending_chunks.push_back((4, -3));
    send_pending_chunk_batch(&mut viewer, &mut world, 0, 1, false, false);
    let lip = BlockPos::new(66, 41, -41);
    let below = BlockPos::new(66, 40, -41);
    assert_eq!(world.get_block(lip), (8 << 4) | 1);
    assert_eq!(world.get_block(BlockPos::new(66, 41, -40)), 8 << 4);
    assert_eq!(world.get_block(below), block_states::AIR);
    let mut players = HashMap::from([(1, viewer)]);
    let mut next = 100;
    for tick in 1..=110 {
        world.world_age += 1;
        tick_fluid_queue(&mut world, &mut players, &mut next);
        if tick == 4 {
            assert_eq!(world.get_block(below), block_states::AIR);
        }
        if tick == 5 {
            assert_eq!(world.get_block(below), (8 << 4) | 9, "first downward water update");
            assert!(rx.try_iter().any(|cmd| {
                let WriterCmd::Send(pkt) = cmd else { return false };
                pkt.id == 0x23 && matches!(
                    ServerPacket::decode(pkt.id, &pkt.payload),
                    Ok(ServerPacket::BlockChange { pos, state_id }) if pos == below && state_id == (8 << 4) | 9
                )
            }), "the flying viewer must receive the new water cell");
        }
    }
    for y in 19..41 {
        let water = world.get_block(BlockPos::new(66, y, -41));
        assert!(matches!(water >> 4, 8 | 9) && water & 8 != 0, "missing waterfall at Y={y}");
    }
}

#[test]
fn bulk_delivery_restores_dynamic_streams_but_leaves_still_water_and_lava_untouched() {
    // All coordinates are real overhanging outlets from the default generator.
    // Send at least three new columns per world to exercise parallel generation.
    for (seed, examples) in [
        (189, [(66,41,-41), (-52,16,-14), (-19,35,43)]),
        (0, [(37,27,-70), (-38,42,55), (-22,36,53)]),
        (20261219, [(82,41,-26), (-63,23,4), (-77,17,67)]),
    ] {
        let mut world = ServerWorld::new(
            IntegratedServerConfig { seed, superflat: false, ..Default::default() },
            Arc::new(DefaultOverworldChunkProvider::new(seed)), None,
        );
        let (mut viewer, _rx) = make_wave8_player(1, 21, "Flyer", 0, 0., 64., 0.);
        viewer.pending_chunks = examples.iter().map(|&(x,_,z)| (x >> 4, z >> 4)).collect();
        send_pending_chunk_batch(&mut viewer, &mut world, 0, 3, false, false);
        assert!(viewer.pending_chunks.is_empty());
        for (x,y,z) in examples {
            assert_eq!(world.get_block(BlockPos::new(x,y,z)), (8 << 4) | 1);
            assert_eq!(world.get_block(BlockPos::new(x,y-1,z)), 0);
        }
        let mut players = HashMap::from([(1,viewer)]);
        let mut next = 100;
        for _ in 0..5 {
            world.world_age += 1;
            tick_fluid_queue(&mut world, &mut players, &mut next);
        }
        for (x,y,z) in examples {
            assert_eq!(world.get_block(BlockPos::new(x,y-1,z)), (8 << 4) | 9, "seed {seed}, {x} {y} {z}");
        }
    }

    // Reading a column in preparation for a neighbouring query cannot start
    // more flow, and a second viewer cannot restart the first viewer’s timer.
    let mut world = fluid_scene();
    let mut players = HashMap::new();
    let mut next = 100;
    for (x,id) in [(2,8),(5,9),(8,10),(11,11)] {
        world.set_block(BlockPos::new(x,40,5), id << 4);
    }
    for _ in 0..31 {
        world.world_age += 1;
        tick_fluid_queue(&mut world, &mut players, &mut next);
    }
    for x in [2,5,8,11] {
        assert_eq!(world.get_block(BlockPos::new(x,39,5)), 0);
    }
    activate_chunk_liquids(&mut world, 0, 0, 0);
    for step in 1..=30 {
        if step == 4 { activate_chunk_liquids(&mut world, 0, 0, 0); }
        world.world_age += 1;
        tick_fluid_queue(&mut world, &mut players, &mut next);
        if step == 4 { assert_eq!(world.get_block(BlockPos::new(2,39,5)), 0); }
        if step == 5 { assert_eq!(world.get_block(BlockPos::new(2,39,5)), (8 << 4) | 8); }
        if step == 29 { assert_eq!(world.get_block(BlockPos::new(8,39,5)), 0); }
    }
    assert_eq!(world.get_block(BlockPos::new(8,39,5)), (10 << 4) | 8);
    assert_eq!(world.get_block(BlockPos::new(5,39,5)), 0);
    assert_eq!(world.get_block(BlockPos::new(11,39,5)), 0);
}

#[test]
fn saved_spring_across_chunk_boundary_resumes_after_unload() {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("valk-waterfall-{nonce}"));
    std::fs::create_dir(&dir).unwrap();
    let scene = || ServerWorld::new(
        IntegratedServerConfig { seed: 189, superflat: true, ..Default::default() },
        Arc::new(SuperflatChunkProvider), Some(dir.clone()),
    );
    let (x, y, z) = (32 * 16, 20, -32 * 16 + 6);
    let border = BlockPos::new(x, y, z);
    let inlet = BlockPos::new(x - 1, y, z);
    let first = BlockPos::new(x, y - 1, z);
    let second = BlockPos::new(x, y - 2, z);
    {
        let mut old = scene();
        for (dx,dy,dz) in [(-2,0,0),(-1,1,0),(-1,-1,0),(-1,0,1),(-1,0,-1)] {
            old.set_block(BlockPos::new(x+dx,y+dy,z+dz), block_states::STONE);
        }
        old.set_block(inlet, 8 << 4);
        old.set_block(border, (8 << 4) | 1);
        save_world_state(&mut old, &HashMap::new(), None);
        assert!(load_chunk_from_save_dir_in_dim(&dir,0,32,-32).is_some());
    }
    let mut world = scene();
    let (mut viewer, _rx) = make_wave8_player(1,21,"Flyer",0,x as f64,10.,z as f64);
    viewer.pending_chunks = VecDeque::from([(32,-32),(31,-32),(30,-32)]);
    send_pending_chunk_batch(&mut viewer,&mut world,0,3,false,false);
    assert_eq!(world.get_block(inlet),8 << 4);
    assert_eq!(world.get_block(border),(8 << 4)|1);
    let mut next = 100;
    let tick = |w: &mut ServerWorld, next: &mut i32| {
        w.world_age += 1;
        tick_fluid_queue(w,&mut HashMap::new(),next);
    };
    for _ in 0..5 { tick(&mut world,&mut next); }
    assert_eq!(world.get_block(first),(8 << 4)|9);
    assert_eq!(world.get_block(second),0);
    world.unload_distant_chunks(&HashMap::new());
    assert!(world.get_loaded_chunk_in_dim(0,32,-32).is_none());
    for _ in 0..6 { tick(&mut world,&mut next); }
    assert!(world.get_loaded_chunk_in_dim(0,32,-32).is_none(), "a pending tick reloaded a distant chunk");
    viewer.loaded_chunks.clear();
    viewer.pending_chunks.push_back((32,-32));
    send_pending_chunk_batch(&mut viewer,&mut world,0,1,false,true);
    assert_eq!(world.get_block(first),(8 << 4)|9);
    for _ in 0..5 { tick(&mut world,&mut next); }
    assert_eq!(world.get_block(second),(8 << 4)|9);
    drop(world);
    std::fs::remove_dir_all(&dir).unwrap();
}
