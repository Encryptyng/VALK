use super::*;

#[test]
fn wave8_p0_dupes_death_pickup_stacked_buckets_hopper_fireball_pearl() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            allow_cheats: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, _rx1) = make_wave8_player(1, 10, "Alex", 0, 5.5, 4.0, 5.5);
    // [K-P0-1] Mode 6 double-click must NOT dupe virtual crafting output slot 0!
    p1.inventory[1] = Some(ItemStack::new(17, 1, 0)); // 1 Oak Log -> 4 Planks preview in slot 0
    p1.inventory[0] = evaluate_crafting_grid(&p1.inventory[1..5], 2);
    assert_eq!(p1.inventory[0].as_ref().map(|s| (s.item_id, s.count)), Some((5, 4)));
    p1.cursor = Some(ItemStack::new(5, 1, 0)); // Hold 1 Plank on cursor and double-click (mode 6)
    players.insert(1, p1);
    let mut next_eid = 100;
    handle_click_window(1, 0, 9, 0, 1, 6, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| s.count),
        Some(1),
        "Mode 6 PickupAll MUST skip virtual 2x2 crafting output slot 0 (K-P0-1)"
    );
    assert_eq!(
        players[&1].inventory[1].as_ref().map(|s| s.item_id),
        Some(17),
        "Crafting ingredient must remain untouched"
    );

    // [K-P0-2] Death drops slots 1..=4 + 5..=44 and NEVER drops virtual slot 0!
    players.get_mut(&1).unwrap().cursor = None;
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(264, 3, 0)); // 3 Diamonds
    world.dropped_items.clear();
    damage_player(
        1,
        100.0,
        DamageSourceKind::Void,
        "fell out of the world",
        true,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert!(players[&1].is_dead);
    assert!(
        !world.dropped_items.iter().any(|d| d.stack.item_id == 5),
        "Virtual crafting preview slot 0 (Planks) MUST NEVER drop on death (K-P0-2)"
    );
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 17)
            && world.dropped_items.iter().any(|d| d.stack.item_id == 264),
        "Real crafting input (17) and hotbar item (264) must drop on death"
    );

    // [K-P0-3] Dead players must NOT pick up dropped items!
    for d in &mut world.dropped_items {
        d.pickup_delay = 0;
        d.x = players[&1].x;
        d.y = players[&1].y;
        d.z = players[&1].z;
    }
    let drop_count_before = world.dropped_items.len();
    tick_dropped_items(&mut world, &mut players);
    assert_eq!(
        world.dropped_items.len(),
        drop_count_before,
        "Dead player must NEVER pick up dropped items (K-P0-3)"
    );

    // Revive player for remaining checks
    {
        let p = players.get_mut(&1).unwrap();
        p.is_dead = false;
        p.health = 20.0;
        p.hurt_resistant_ticks = 0;
        p.inventory = vec![None; PLAYER_INVENTORY_SLOTS];
    }

    // [K-P0-13] Stacked Empty Buckets (325 x 16) scooping water decrements to 15 + adds 1 Water Bucket (326)!
    let water_pos = BlockPos::new(6, 4, 5);
    world.set_block(water_pos, 9 << 4);
    let player = players.get_mut(&1).unwrap();
    player.inventory[36] = Some(ItemStack::new(325, 16, 0));
    let (yaw, pitch) = (player.yaw, player.pitch);
    player.yaw = -90.;
    player.pitch = 48.;
    // Empty buckets target a water source via the use-in-air packet.
    handle_block_placement(
        1,
        BlockPos::new(-1, -1, -1),
        -1,
        None,
        8,
        8,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    let player = players.get_mut(&1).unwrap();
    (player.yaw, player.pitch) = (yaw, pitch);
    assert_eq!(world.get_block(water_pos), block_states::AIR);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| (s.item_id, s.count)),
        Some((325, 15)),
        "Scooping with 16 stacked empty buckets must leave 15 empty buckets (K-P0-13)"
    );
    assert!(
        players[&1].inventory.iter().flatten().any(|s| s.item_id == 326 && s.count == 1),
        "Filled water bucket (326) must be inserted into inventory"
    );

    // [K-P0-14] Full Hopper under Furnace must NOT delete furnace output item!
    let fpos = BlockPos::new(15, 5, 15);
    let hpos = BlockPos::new(15, 4, 15);
    world.set_block(fpos, 61 << 4);
    world.set_block(hpos, 154 << 4);
    world.get_or_init_tile_inventory(fpos, 3)[2] = Some(ItemStack::new(265, 1, 0)); // 1 Iron Ingot in output
    {
        let hinv = world.get_or_init_tile_inventory(hpos, 5);
        for slot in hinv.iter_mut() {
            *slot = Some(ItemStack::new(4, 64, 0)); // Completely full with cobblestone!
        }
    }
    tick_hoppers(&mut world, &players);
    assert_eq!(
        world.tile_inventories[&(0, fpos)][2].as_ref().map(|s| (s.item_id, s.count)),
        Some((265, 1)),
        "Full hopper under furnace MUST NOT delete furnace output item (K-P0-14)"
    );

    // [K-P0-15] Fireball & WitherSkull hit players and deal damage + fire/Wither effect!
    players.get_mut(&1).unwrap().health = 20.0;
    players.get_mut(&1).unwrap().hurt_resistant_ticks = 0;
    world.projectiles.push(ActiveProjectile {
        entity_id: 700,
        dimension: 0,
        kind: ProjectileKind::WitherSkull,
        owner_conn_id: 0,
        x: 4.7, // Cross the player's expanded west face at 4.9.
        y: 5.0,
        z: 5.5,
        vx: 0.6,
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
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert!(
        players[&1].health < 20.0 && players[&1].effects.contains_key(&20),
        "WitherSkull must hit player, deal damage, and apply Wither effect 20 (K-P0-15)"
    );

    // [K-P0-16] Fatal Ender Pearl damage sets is_dead = true properly!
    {
        let p = players.get_mut(&1).unwrap();
        p.health = 3.0;
        p.hurt_resistant_ticks = 0;
        p.effects.clear();
    }
    let wall = BlockPos::new(10, 5, 5);
    world.set_block(wall, 1 << 4);
    world.projectiles.push(ActiveProjectile {
        entity_id: 701,
        dimension: 0,
        kind: ProjectileKind::EnderPearl,
        owner_conn_id: 1,
        x: 9.8,
        y: 5.5,
        z: 5.5,
        vx: 0.5,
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
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert!(
        players[&1].is_dead && players[&1].health <= 0.0,
        "Fatal Ender Pearl teleport damage must properly kill player with is_dead=true (K-P0-16)"
    );
}

#[test]
fn wave8_p0_crafting_potions_milk_and_end_dragon() {
    // [K-P0-7] Verify expanded vanilla 1.8.9 crafting recipes!
    let mut grid = vec![None; 9];
    // Stone Brick Stairs (109): 6 Stone Bricks (98:0) in stair shape
    grid[0] = Some(ItemStack::new(98, 1, 0));
    grid[3] = Some(ItemStack::new(98, 1, 0));
    grid[4] = Some(ItemStack::new(98, 1, 0));
    grid[6] = Some(ItemStack::new(98, 1, 0));
    grid[7] = Some(ItemStack::new(98, 1, 0));
    grid[8] = Some(ItemStack::new(98, 1, 0));
    assert_eq!(
        evaluate_crafting_grid(&grid, 3).map(|s| (s.item_id, s.count)),
        Some((109, 4)),
        "Stone Brick Stairs recipe must craft 4x 109 (K-P0-7)"
    );
    // Redstone Repeater (356): Torch (76), Dust (331), Torch (76) over 3 Stone (1)
    let mut rep_grid = vec![None; 9];
    rep_grid[3] = Some(ItemStack::new(76, 1, 0));
    rep_grid[4] = Some(ItemStack::new(331, 1, 0));
    rep_grid[5] = Some(ItemStack::new(76, 1, 0));
    rep_grid[6] = Some(ItemStack::new(1, 1, 0));
    rep_grid[7] = Some(ItemStack::new(1, 1, 0));
    rep_grid[8] = Some(ItemStack::new(1, 1, 0));
    assert_eq!(
        evaluate_crafting_grid(&rep_grid, 3).map(|s| (s.item_id, s.count)),
        Some((356, 1)),
        "Redstone Repeater recipe must craft 356 (K-P0-7)"
    );
    // Tool Repair (RecipeRepairItem): two damaged Iron Pickaxes (257)
    let repair_grid = vec![
        Some(ItemStack::new(257, 1, 100)),
        Some(ItemStack::new(257, 1, 100)),
        None,
        None,
    ];
    let repaired = evaluate_crafting_grid(&repair_grid, 2).expect("Tool repair must succeed");
    assert_eq!(repaired.item_id, 257);
    assert!(repaired.damage < 100, "Repaired tool must restore durability + 5% bonus");

    // [K-P0-8] Drinkable Potion (Swiftness 8194), Milk Bucket (335), and Splash Potion (Harming 16396)!
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, _rx1) = make_wave8_player(1, 10, "Steve", 0, 5.5, 4.0, 5.5);
    let swift_item = ItemStack::new(373, 1, 8194);
    p1.inventory[36] = Some(swift_item.clone());
    players.insert(1, p1);
    let mut next_eid = 100;
    handle_use_item_in_air(1, 36, &swift_item, &mut world, &mut players, &mut next_eid);
    assert!(players[&1].item_use_start_tick.is_some());
    world.world_age += 33;
    tick_player_item_use(&mut world, &mut players, &mut next_eid);
    assert!(
        players[&1].effects.contains_key(&1),
        "Drinking Swiftness potion must apply Speed effect 1 (K-P0-8)"
    );
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.item_id),
        Some(374),
        "Drinking potion must leave Glass Bottle (374)"
    );

    // Milk Bucket clears all effects and leaves Empty Bucket (325)
    let milk_item = ItemStack::new(335, 1, 0);
    players.get_mut(&1).unwrap().inventory[36] = Some(milk_item.clone());
    handle_use_item_in_air(1, 36, &milk_item, &mut world, &mut players, &mut next_eid);
    world.world_age += 33;
    tick_player_item_use(&mut world, &mut players, &mut next_eid);
    assert!(
        players[&1].effects.is_empty(),
        "Drinking Milk Bucket must clear all active potion effects (K-P0-8)"
    );
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.item_id),
        Some(325),
        "Drinking Milk Bucket must leave Empty Bucket (325)"
    );

    // Splash Potion of Harming (16396 = 0x400C) damages nearby player
    world.projectiles.push(ActiveProjectile {
        entity_id: 710,
        dimension: 0,
        kind: ProjectileKind::SplashPotion,
        owner_conn_id: 0,
        x: 5.5,
        y: 4.1,
        z: 5.5,
        vx: 0.0,
        vy: -0.5,
        vz: 0.0,
        yaw: 0.0,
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
        can_pickup: false,
        ticks_in_ground: 0,
    });
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert!(
        players[&1].health < 20.0,
        "Splash Potion of Harming must damage nearby player on impact (K-P0-8)"
    );

    // [K-P0-17] Entering The End spawns Ender Dragon (63) + 10 Ender Crystals (51) in dim 1,
    // and Dragon death activates a single Exit Portal at (0, y, 0)!
    ensure_end_dragon_and_crystals(&mut world, &players, &mut next_eid);
    assert!(
        world.mobs.iter().any(|m| m.mob_type == 63 && m.dimension == 1),
        "First End visit must spawn Ender Dragon in dim 1 (K-P0-17)"
    );
    assert_eq!(
        world.ender_crystals.iter().filter(|c| c.dimension == 1).count(),
        world.end_gen.pillars().len(),
        "First End visit must spawn one Ender Crystal per obsidian pillar in dim 1 (K-P0-17)"
    );
    // Calling construct_end_exit_portal twice must reuse the exact same base_y (no stacked 2nd portal!)
    construct_end_exit_portal(1, &mut world, &players);
    let first_y = world.end_exit_portal_y.expect("exit portal y recorded");
    construct_end_exit_portal(1, &mut world, &players);
    assert_eq!(world.end_exit_portal_y, Some(first_y));
    assert_eq!(
        world.get_block_in_dim(1, BlockPos::new(1, first_y + 1, 0)) >> 4,
        119,
        "End Exit Portal must activate End Portal blocks (119) inside single bedrock basin at first_y + 1"
    );
}

#[test]
fn wave8_p0_commands_dos_and_p1_containers_worldborder() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            allow_cheats: false, // Cheats OFF!
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 10, "Steve", 0, 50.5, 4.0, 50.5);
    players.insert(1, p1);
    let mut next_eid = 100;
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
        shared: shared.clone(),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };

    // [K-P0-19] Command Block executes with cheats OFF and passes its own origin into @e[r=...]!
    let near_cow = spawn_server_mob_in_dim(92, 0, 10.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let far_cow = spawn_server_mob_in_dim(92, 0, 90.5, 4.0, 90.5, &mut world, &players, &mut next_eid).unwrap();
    let cmd_pos = BlockPos::new(10, 4, 10);
    world.pending_command_blocks.push_back((0, cmd_pos, "kill @e[type=Cow,r=5]".to_string()));
    drain_pending_command_blocks(&mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(
        !world.mobs.iter().any(|m| m.entity_id == near_cow),
        "Command block must kill Cow within r=5 of COMMAND BLOCK even with allow_cheats=false (K-P0-19)"
    );
    assert!(
        world.mobs.iter().any(|m| m.entity_id == far_cow),
        "Far cow outside r=5 of command block must survive"
    );

    // [K-P0-19] Overlapping `/clone ... move` preserves chest inventory & command block without corruption!
    world.config.allow_cheats = true;
    let c1 = BlockPos::new(20, 4, 20);
    let c2 = BlockPos::new(21, 4, 20);
    world.set_block(c1, 54 << 4);
    world.set_block(c2, 137 << 4);
    world.get_or_init_tile_inventory(c1, 27)[0] = Some(ItemStack::new(264, 7, 0));
    world.command_blocks.insert((0, c2), ("say hi".to_string(), true));
    execute_command_at(
        1,
        "clone 20 4 20 21 4 20 21 4 20 replace move",
        None,
        0,
        true,
        0,
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    assert_eq!(world.get_block(c1) >> 4, 0, "Old source non-overlapping block cleared");
    assert_eq!(world.get_block(c2) >> 4, 54, "Chest moved to (21,4,20)");
    assert_eq!(
        world.tile_inventories[&(0, c2)][0].as_ref().map(|s| (s.item_id, s.count)),
        Some((264, 7)),
        "Overlapping /clone move MUST preserve chest contents (K-P0-19)"
    );
    let c3 = BlockPos::new(22, 4, 20);
    assert_eq!(world.get_block(c3) >> 4, 137, "Command block moved to (22,4,20)");
    assert_eq!(
        world.command_blocks.get(&(0, c3)).map(|(c, _)| c.as_str()),
        Some("say hi"),
        "Overlapping /clone move MUST preserve command block text (K-P0-19)"
    );

    // [K-P0-18] DoS guards: `/testforblocks` > 32768 and `/replaceitem block` slot 999999999 rejected safely!
    execute_command_at(
        1,
        "testforblocks 0 0 0 100 100 100 0 0 0",
        None,
        0,
        true,
        0,
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    assert_eq!(world.last_command_success_count, 0);
    execute_command_at(
        1,
        "replaceitem block 21 4 20 slot.container.999999999 stone 1",
        None,
        0,
        true,
        0,
        &mut world,
        &mut players,
        &mut next_eid,
        &shared,
        &lan_ctx,
    );
    assert_eq!(world.tile_inventories[&(0, c2)].len(), 27, "Out-of-range /replaceitem slot must NOT OOM-resize");

    // [C-P1-6] Anvil: Survival cost >= 40 rejected ("Too Expensive!"), 2 Enchanted Books -> StoredEnchantments, empty rename strips Name!
    let mut book_a = ItemStack::new(403, 1, 0);
    let mut ec = NbtCompound::new();
    ec.set_short("id", 16);
    ec.set_short("lvl", 2);
    let mut tn = NbtCompound::new();
    tn.set_list("StoredEnchantments", vec![NbtTag::Compound(ec)]);
    book_a.nbt = Some(tn);
    let (combined_opt, _) = compute_anvil_result(Some(&book_a), Some(&book_a), "");
    let combined = combined_opt.expect("Combining two Enchanted Books must succeed");
    let stored = valkyria_nbt::combat_and_enchants::extract_stored_enchantments(&combined);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].level, 3, "Two Sharpness II books must merge into Sharpness III in StoredEnchantments");
    assert!(combined.nbt.as_ref().and_then(|n| n.get_list("ench")).is_none());

    let mut expensive = ItemStack::new(276, 1, 10);
    let mut enbt = NbtCompound::new();
    enbt.set_int("RepairCost", 40);
    expensive.nbt = Some(enbt);
    // Exact vanilla `ContainerRepair.java:332`: pure rename-only caps at 39, while repair/combine is >= 40 ("Too Expensive!")
    let (_, rename_only_cost) = compute_anvil_result(Some(&expensive), None, "Excalibur");
    assert_eq!(rename_only_cost, 39, "Pure rename-only on RepairCost=40 must cap at 39 per ContainerRepair.java:332");
    let diamond = ItemStack::new(264, 1, 0);
    let (_, exp_cost) = compute_anvil_result(Some(&expensive), Some(&diamond), "Excalibur");
    assert!(exp_cost >= 40, "Anvil repair/combine must NOT clamp cost at 39 (C-P1-6)");

    let mut named = ItemStack::new(276, 1, 0);
    let mut dn = NbtCompound::new();
    let mut disp = NbtCompound::new();
    disp.set_string("Name", "OldName");
    dn.set_compound("display", disp);
    named.nbt = Some(dn);
    let (stripped_opt, _) = compute_anvil_result(Some(&named), None, "");
    let stripped = stripped_opt.expect("Empty rename on named item must produce output");
    assert!(
        stripped.nbt.as_ref().and_then(|n| n.get_compound("display")).is_none(),
        "Empty rename must strip display.Name (C-P1-6)"
    );

    // [C-P1-14] Sign formatting code strip
    assert_eq!(strip_section_codes("§4Hello §lWorld"), "Hello World");

    // [W7-1] WorldBorder S44 Initialize writes warning_blocks BEFORE warning_time!
    let wb_state = WorldBorderState {
        center_x: 0.0,
        center_z: 0.0,
        diameter: 100.0,
        warning_time: 15,
        warning_blocks: 5,
        ..Default::default()
    };
    let wb_pkt = pkt_world_border_initialize(&wb_state);
    let mut cur = Cursor::new(wb_pkt.payload.as_slice());
    let action = read_varint(&mut cur).unwrap();
    assert_eq!(action, 3);
    let _ = read_f64(&mut cur).unwrap(); // x
    let _ = read_f64(&mut cur).unwrap(); // z
    let _ = read_f64(&mut cur).unwrap(); // old_d
    let _ = read_f64(&mut cur).unwrap(); // new_d
    let _ = valkyria_protocol::read_varlong(&mut cur).unwrap(); // speed
    let _ = read_varint(&mut cur).unwrap(); // portal_boundary
    let w_blocks = read_varint(&mut cur).unwrap();
    let w_time = read_varint(&mut cur).unwrap();
    assert_eq!((w_blocks, w_time), (5, 15), "S44 Initialize must encode warning_blocks BEFORE warning_time");

    // [C-P0-3] Horse Inventory packet includes trailing entity_id i32!
    let horse_pkt = pkt_open_window_horse(3, r#"{"translate":"entity.horse.name"}"#, 2, 4242);
    assert_eq!(horse_pkt.id, 0x2D);
    let tail = i32::from_be_bytes(horse_pkt.payload[horse_pkt.payload.len() - 4..].try_into().unwrap());
    assert_eq!(tail, 4242, "EntityHorse S2D must append trailing entity_id i32 (C-P0-3)");

    // [C-P1-5] Enchanting table emits S31 props 4..=6 bit-packed `id | (lvl << 8)`
    let epos = BlockPos::new(30, 4, 30);
    world.set_block(epos, 116 << 4);
    open_container_for_player(1, epos, 116, &mut world, &mut players);
    while rx1.try_recv().is_ok() {}
    let ewid = players[&1].open_window.as_ref().unwrap().window_id;
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, ewid, 0, Some(ItemStack::new(276, 1, 0)));
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, ewid);
    let mut saw_prop4 = false;
    while let Ok(cmd) = rx1.try_recv() {
        if let WriterCmd::Send(pkt) = cmd
            && pkt.id == 0x31
            && pkt.payload.len() >= 5
        {
            let prop = i16::from_be_bytes([pkt.payload[1], pkt.payload[2]]);
            let val = i16::from_be_bytes([pkt.payload[3], pkt.payload[4]]);
            if prop == 4 && val > 0 {
                saw_prop4 = true;
            }
        }
    }
    assert!(saw_prop4, "Enchanting Table must emit S31 prop 4 bit-packed clue (C-P1-5)");
}

#[test]
fn wave6_s1_banner_dupe_fix_and_anvil_default_name() {
    // 1. Renamed blank banner (no BlockEntityTag.Patterns) must NOT preserve itself when copying!
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, _rx1) = make_wave8_player(1, 10, "Crafter", 0, 0.5, 4.0, 0.5);
    let mut renamed_blank = ItemStack::new(425, 1, 15);
    let mut display = NbtCompound::new();
    display.set_string("Name", "Fake Pattern Banner");
    let mut rb_nbt = NbtCompound::new();
    rb_nbt.set_compound("display", display);
    renamed_blank.nbt = Some(rb_nbt);

    let mut patterned = ItemStack::new(425, 1, 15);
    let mut pat_entry = NbtCompound::new();
    pat_entry.set_string("Pattern", "cre");
    pat_entry.set_int("Color", 0);
    let mut bet = NbtCompound::new();
    bet.set_list("Patterns", vec![NbtTag::Compound(pat_entry)]);
    let mut pat_nbt = NbtCompound::new();
    pat_nbt.set_compound("BlockEntityTag", bet);
    patterned.nbt = Some(pat_nbt);

    let mut slots = vec![None; 10];
    slots[1] = Some(patterned);
    slots[2] = Some(renamed_blank);
    p1.open_window = Some(OpenContainer {
        window_id: 1,
        dimension: 0,
        kind: OpenContainerKind::CraftingTable {
            pos: BlockPos::new(0, 4, 0),
            slots,
        },
        upper_len: 10,
    });
    players.insert(1, p1);
    let mut next_eid = 100;
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, 1);
    assert!(
        get_window_slot(&players[&1], &world, 1, 0).is_some(),
        "Banner copy recipe should produce output"
    );
    // Take crafting output slot 0
    handle_click_window(1, 1, 0, 0, 1, 0, &mut world, &mut players, &mut next_eid);
    assert!(
        get_window_slot(&players[&1], &world, 1, 1).is_some(),
        "Patterned banner (non-empty BlockEntityTag.Patterns) must be preserved"
    );
    assert!(
        get_window_slot(&players[&1], &world, 1, 2).is_none(),
        "Renamed blank banner (no Patterns) must be consumed, preventing infinite duplication!"
    );

    // 2. Anvil default display name ("Diamond Sword") must NOT add +1 rename cost!
    let mut sword = ItemStack::new(276, 1, 100); // damaged diamond sword
    sword.damage = 100;
    let diamond = ItemStack::new(264, 1, 0);
    let (_, cost_blank) = compute_anvil_result(Some(&sword), Some(&diamond), "");
    let (_, cost_default_name) =
        compute_anvil_result(Some(&sword), Some(&diamond), "Diamond Sword");
    let (_, cost_custom_name) =
        compute_anvil_result(Some(&sword), Some(&diamond), "Excalibur");
    assert_eq!(
        cost_default_name, cost_blank,
        "Sending vanilla default display name 'Diamond Sword' must NOT charge +1 rename level"
    );
    assert_eq!(
        cost_custom_name,
        cost_blank + 1,
        "Renaming to a custom name must still charge +1 level"
    );
}

#[test]
fn pass20_crafting_maps_banners_books_fireworks_and_armor_1to1() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx1) = make_wave8_player(1, 10, "Crafter", 0, 0.5, 4.0, 0.5);
    let (p2, rx2) = make_wave8_player(2, 11, "Observer", 0, 4.5, 4.0, 0.5);
    players.insert(1, p1);
    players.insert(2, p2);
    let mut next_eid = 1000i32;

    // 1. ItemArmor.onItemRightClick (`ItemArmor.java:144-153`): auto-equips into empty armor slot + broadcasts S04!
    let d_helm = ItemStack::new(310, 1, 0);
    players.get_mut(&1).unwrap().inventory[36] = Some(d_helm.clone());
    players.get_mut(&1).unwrap().held_slot = 0;
    while rx2.try_recv().is_ok() {}
    handle_use_item_in_air(1, 36, &d_helm, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].inventory[5].as_ref().map(|s| s.item_id), Some(310));
    assert!(players[&1].inventory[36].is_none());
    let mut saw_s04 = false;
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::EntityEquipment { entity_id: 10, slot: 4, item: Some(st) }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && st.item_id == 310
        {
            saw_s04 = true;
        }
    }
    assert!(saw_s04, "Right-clicking armor in air must broadcast S04 EntityEquipment to observers");
    // Second helmet right-click when slot 5 is ALREADY occupied must NOT swap (vanilla 1.8.9 only equips if empty!)
    let i_helm = ItemStack::new(306, 1, 0);
    players.get_mut(&1).unwrap().inventory[36] = Some(i_helm.clone());
    handle_use_item_in_air(1, 36, &i_helm, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].inventory[5].as_ref().map(|s| s.item_id), Some(310));
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| s.item_id), Some(306));

    // 2. ItemFirework (`ItemFirework.java:10-23`): air right-click does NOTHING in 1.8.9; block right-click launches!
    let fw = ItemStack::new(401, 2, 0);
    players.get_mut(&1).unwrap().inventory[36] = Some(fw.clone());
    world.projectiles.clear();
    handle_use_item_in_air(1, 36, &fw, &mut world, &mut players, &mut next_eid);
    assert!(world.projectiles.is_empty(), "Firework right-click in air must NOT launch in vanilla 1.8.9");
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| s.count), Some(2));
    world.set_block(BlockPos::new(1, 3, 0), 1 << 4);
    handle_block_placement(1, BlockPos::new(1, 3, 0), 1, Some(fw), 8, 8, 8, &mut world, &mut players, &mut next_eid);
    assert!(world.projectiles.iter().any(|p| p.kind == ProjectileKind::Firework), "Firework on block must launch");
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| s.count), Some(1));

    // 3. ItemEmptyMap (`ItemEmptyMap.java:20-36`): full inventory drops overflow Filled Map + records stat.useItem.395!
    for i in 9..45 {
        players.get_mut(&1).unwrap().inventory[i] = Some(ItemStack::new(3, 64, 0));
    }
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(395, 3, 0));
    world.dropped_items.clear();
    handle_use_empty_map(1, 36, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| (s.item_id, s.count)), Some((395, 2)));
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 358 && d.stack.count == 1),
        "Full inventory must drop created Filled Map on ground (ItemEmptyMap.java:30)"
    );
    assert_eq!(players[&1].stats_use_item.get(&395), Some(&1));

    // 4. ItemMap (`ItemMap.java:96-112`): Y=0 surface block must be scanned (not skipped by y > 1 bug)!
    for y in 0..16 {
        world.set_block(BlockPos::new(80, y, 80), 0);
    }
    world.set_block(BlockPos::new(80, 0, 80), 41 << 4); // Gold Block at Y=0 -> MapColor 30
    let m_id = world.allocate_map_id();
    world.maps.insert(m_id, ServerMapData::new_centered(80.5, 80.5, 0, 0));
    scan_map_terrain(m_id, 0, 80.5, 80.5, true, 0, &mut world);
    let map_y0 = world.maps.get(&m_id).unwrap();
    let px_idx = (80 - map_y0.x_center + 64) as usize + (80 - map_y0.z_center + 64) as usize * 128;
    assert_eq!(map_y0.colors[px_idx] / 4, 30, "Y=0 Gold Block must be scanned onto map (MapColor 30)");

    // 5. TileEntityBanner.removeBannerData (`TileEntityBanner.java:94-108`):
    //    washing last pattern from banner with Base removes entire BlockEntityTag & sets nbt = None!
    let cpos = BlockPos::new(2, 4, 0);
    world.set_block(cpos, (118 << 4) | 3);
    let mut pat = NbtCompound::new();
    pat.set_string("Pattern", "bs");
    pat.set_int("Color", 1);
    let mut bet = NbtCompound::new();
    bet.set_int("Base", 15);
    bet.set_list("Patterns", vec![NbtTag::Compound(pat)]);
    let mut broot = NbtCompound::new();
    broot.set_compound("BlockEntityTag", bet);
    let patterned_banner = ItemStack::with_nbt(425, 1, 15, broot);
    players.get_mut(&1).unwrap().inventory[36] = Some(patterned_banner);
    assert!(try_activate_block(1, cpos, &mut world, &mut players, &mut next_eid));
    let washed = players[&1].inventory[36].as_ref().expect("washed banner");
    assert_eq!(washed.item_id, 425);
    assert!(
        washed.nbt.is_none(),
        "Washing last banner pattern must remove entire BlockEntityTag & set nbt = None, got {:?}",
        washed.nbt
    );

    // 6. ItemBanner (`ItemBanner.java:30`) & BlockBanner (`BlockBanner.java:144,180`):
    //    Banner CAN stand on a Fence (Material.wood isSolid) and CANNOT place on non-solid Torch!
    for i in 9..45 {
        players.get_mut(&1).unwrap().inventory[i] = None;
    }
    let fpos = BlockPos::new(3, 4, 0);
    world.set_block(fpos, 85 << 4); // Oak Fence (Material.wood -> isSolid == true!)
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(425, 2, 15));
    handle_block_placement(1, fpos, 1, Some(ItemStack::new(425, 2, 15)), 8, 16, 8, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(BlockPos::new(3, 5, 0)) >> 4, 176, "Standing Banner must be placeable on solid-material Fence");
    let torch_pos = BlockPos::new(4, 4, 0);
    world.set_block(torch_pos, 50 << 4); // Torch (Material.circuits -> isSolid == false!)
    handle_block_placement(1, torch_pos, 1, Some(ItemStack::new(425, 1, 15)), 8, 16, 8, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(BlockPos::new(4, 5, 0)) >> 4, 0, "Banner must NOT place on non-solid Torch");

    // 7. ItemEditableBook (`ItemEditableBook.java:22-31, 51-91`):
    //    MC|BSign rejects missing `author`, accepts valid 20-char title <= 32, and right-clicking resolves plain pages -> JSON + `resolved: 1b` + stat.useItem.387!
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(386, 1, 0));
    let mut no_author = ItemStack::new(387, 1, 0);
    let mut na_nbt = NbtCompound::new();
    na_nbt.set_string("title", "NoAuthorBook");
    na_nbt.set_list("pages", vec![NbtTag::String("Hello".into())]);
    no_author.nbt = Some(na_nbt);
    if let ClientPacket::CustomPayload { data, .. } = valkyria_protocol::c17_book_edit(&no_author, true) {
        handle_custom_payload(1, "MC|BSign", &data, &mut world, &mut players);
    }
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| s.item_id), Some(386), "MC|BSign without author must be rejected");
    let mut valid_sign = ItemStack::new(387, 1, 0);
    let mut vs_nbt = NbtCompound::new();
    vs_nbt.set_string("title", "My Twenty Char Title");
    vs_nbt.set_string("author", "Crafter");
    vs_nbt.set_list("pages", vec![NbtTag::String("Plain Page 1".into())]);
    valid_sign.nbt = Some(vs_nbt);
    if let ClientPacket::CustomPayload { data, .. } = valkyria_protocol::c17_book_edit(&valid_sign, true) {
        handle_custom_payload(1, "MC|BSign", &data, &mut world, &mut players);
    }
    assert_eq!(players[&1].inventory[36].as_ref().map(|s| s.item_id), Some(387), "MC|BSign with 20-char title + author must succeed");
    let signed = players[&1].inventory[36].clone().unwrap();
    while rx1.try_recv().is_ok() {}
    handle_use_item_in_air(1, 36, &signed, &mut world, &mut players, &mut next_eid);
    let resolved_nbt = players[&1].inventory[36].as_ref().unwrap().nbt.as_ref().unwrap();
    assert_eq!(resolved_nbt.get_byte("resolved"), Some(1), "Opening Written Book must set resolved: 1b");
    assert_eq!(
        resolved_nbt.get_list("pages").and_then(|l| l.first()),
        Some(&NbtTag::String("{\"text\":\"Plain Page 1\"}".to_string())),
        "resolveContents must wrap plain text page into JSON text component"
    );
    assert_eq!(players[&1].stats_use_item.get(&387), Some(&1));

    // 8. SlotCrafting (`SlotCrafting.java:53`): crafting records `stat.craftItem.<id>` AND achievements!
    players.get_mut(&1).unwrap().inventory[1] = Some(ItemStack::new(17, 1, 0)); // Oak Log -> 4 Oak Planks (5)
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, 0);
    handle_click_window(1, 0, 0, 0, 0, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].stats_craft_item.get(&5), Some(&4), "Crafting 4 planks must record stat.craftItem.5 = 4");
    let stats = collect_player_stats(&players[&1]);
    assert!(stats.iter().any(|(k, v)| k == "stat.craftItem.5" && *v == 4));
}

#[test]
fn furnace_hopper_stacks_buckets_and_nonfuel_clears_previous_duration() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let players = HashMap::new();
    let furnace = BlockPos::new(8, 6, 8);
    let hopper = BlockPos::new(7, 6, 8);
    world.set_block(furnace, (62 << 4) | 2);
    world.set_block(hopper, (154 << 4) | 5);
    world.furnaces.insert(
        (0, furnace),
        FurnaceState {
            burn_time: 1,
            burn_duration: 1600,
            cook_time: 180,
            total_cook_time: 200,
        },
    );
    let slots = world.get_or_init_tile_inventory_in_dim(0, furnace, 3);
    slots[0] = Some(ItemStack::new(15, 1, 0));
    slots[1] = Some(ItemStack::new(325, 1, 0));
    world.get_or_init_tile_inventory_in_dim(0, hopper, 5)[0] = Some(ItemStack::new(325, 16, 0));

    tick_furnaces(&mut world, &players);
    let state = world.furnaces[&(0, furnace)];
    assert_eq!(
        (state.burn_time, state.burn_duration, state.cook_time),
        (0, 0, 0)
    );
    assert_eq!(world.get_block(furnace) >> 4, 61);
    for tick in 1..=121 {
        world.world_age += 1;
        tick_hoppers(&mut world, &players);
        if matches!(tick, 1 | 8 | 9 | 113 | 121) {
            let count = |pos, slot: usize| {
                world.tile_inventories[&(0, pos)][slot]
                    .as_ref()
                    .unwrap()
                    .count
            };
            let expected = (2 + (tick - 1) / 8).min(16);
            assert_eq!(count(furnace, 1), expected);
            assert_eq!(count(hopper, 0), 17 - expected);
        }
    }
}
