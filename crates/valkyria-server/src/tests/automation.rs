use super::*;

#[test]
fn wave9_s1_dispensers_and_droppers_vanilla_189_parity() {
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
    let (p1, rx1) = make_wave8_player(1, 10, "P1", 0, 5.5, 4.0, 5.5);
    players.insert(1, p1);
    let mut next_eid = 100;

    // P0-1: Firework Rocket (401) with Fireworks.Flight = 3 NBT
    let disp_fw = BlockPos::new(10, 5, 10);
    world.set_block(disp_fw, (23 << 4) | 5); // Facing East (+X)
    let mut fw_nbt = NbtCompound::new();
    let mut fw_tag = NbtCompound::new();
    fw_tag.set_byte("Flight", 3);
    fw_nbt.set_compound("Fireworks", fw_tag);
    let mut fw_item = ItemStack::new(401, 2, 0);
    fw_item.nbt = Some(fw_nbt);
    {
        let inv = world.get_or_init_tile_inventory_in_dim(0, disp_fw, 9);
        inv[0] = Some(fw_item);
    }
    while rx1.try_recv().is_ok() {}
    dispense_from_block(0, disp_fw, 23, 5, &mut world, &mut players, &mut next_eid);
    let fw_proj = world
        .projectiles
        .iter()
        .find(|p| p.kind == ProjectileKind::Firework)
        .expect("Dispenser must spawn Firework Rocket projectile (P0-1)");
    assert!(
        (fw_proj.x - 11.5).abs() < 0.01 && (fw_proj.y - 5.2).abs() < 0.01,
        "Firework must spawn at (x+0.5+dx, y+0.2, z+0.5+dz), got ({},{},{})",
        fw_proj.x,
        fw_proj.y,
        fw_proj.z
    );
    let (fw_life, fw_meta_item) = world
        .projectile_firework_meta
        .get(&fw_proj.entity_id)
        .expect("Firework Rocket must record NBT lifetime & ItemStack");
    assert!(
        (40..=51).contains(fw_life),
        "Flight=3 firework lifetime must be in 40..=51, got {fw_life}"
    );
    assert_eq!(fw_meta_item.item_id, 401);
    let mut saw_fw_dw8 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::EntityMetadata { entity_id, entries }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == fw_proj.entity_id
            && entries.iter().any(|e| e.index == 8)
        {
            saw_fw_dw8 = true;
        }
    }
    assert!(saw_fw_dw8, "Dispensed Firework Rocket must broadcast S1C DW index 8 item metadata");

    // P0-2: Pumpkin (86) & Mob Skull (397) strict canDispenserPlace + 3D golem orientations + skull rot
    let disp_p = BlockPos::new(20, 6, 10);
    let front_p = BlockPos::new(21, 6, 10);
    world.set_block(disp_p, (23 << 4) | 5); // East
    world.get_or_init_tile_inventory_in_dim(0, disp_p, 9)[0] = Some(ItemStack::new(86, 1, 0));
    while rx1.try_recv().is_ok() {}
    dispense_from_block(0, disp_p, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(front_p),
        block_states::AIR,
        "Dispenser must NOT place Pumpkin without a Snow/Iron Golem base (P0-2)"
    );
    assert_eq!(
        world.get_or_init_tile_inventory_in_dim(0, disp_p, 9)[0]
            .as_ref()
            .map(|s| s.count),
        Some(1),
        "Failed Pumpkin dispense must NOT consume item"
    );
    let mut saw_fail_1001 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::Effect { effect_id: 1001, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
        {
            saw_fail_1001 = true;
        }
    }
    assert!(saw_fail_1001, "Failed Pumpkin dispense must emit S28(1001)");

    // Horizontal Snow Golem base extending East from front_p: (22,6,10) & (23,6,10) Snow Blocks (80)
    world.set_block(BlockPos::new(22, 6, 10), 80 << 4);
    world.set_block(BlockPos::new(23, 6, 10), 80 << 4);
    let mobs_before = world.mobs.len();
    dispense_from_block(0, disp_p, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.mobs.len(), mobs_before + 1, "Dispenser must spawn horizontal Snow Golem (P0-2)");
    assert_eq!(world.mobs.last().unwrap().mob_type, 97);
    assert!(world.get_or_init_tile_inventory_in_dim(0, disp_p, 9)[0].is_none());

    // Upside-down Iron Golem via pumpkin placement
    let ig_head = BlockPos::new(26, 5, 10);
    world.set_block(BlockPos::new(26, 6, 10), 42 << 4);
    world.set_block(BlockPos::new(26, 7, 10), 42 << 4);
    world.set_block(BlockPos::new(25, 6, 10), 42 << 4);
    world.set_block(BlockPos::new(27, 6, 10), 42 << 4);
    world.set_block(ig_head, 86 << 4);
    assert!(
        try_spawn_pumpkin_golem_in_dim(0, ig_head, &mut world, &players, &mut next_eid),
        "Upside-down Iron Golem pattern must spawn Iron Golem (P0-2)"
    );
    assert_eq!(world.mobs.last().unwrap().mob_type, 99);

    // Wither Skull (397:1) without base -> fail; with Soul Sand T-base & Skeleton Skull (397:0) -> fail;
    // with Soul Sand T-base & Wither Skull in Peaceful -> fail; in Normal -> place with rot = 4 (East facing -> opp West horiz 1 * 4)!
    let disp_sk = BlockPos::new(30, 6, 10);
    let front_sk = BlockPos::new(31, 6, 10);
    world.set_block(disp_sk, (23 << 4) | 5); // East
    world.get_or_init_tile_inventory_in_dim(0, disp_sk, 9)[0] = Some(ItemStack::new(397, 1, 1));
    dispense_from_block(0, disp_sk, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(front_sk), block_states::AIR, "Wither Skull without Soul Sand base must fail");

    // Build Soul Sand T-base directly below front_sk
    world.set_block(BlockPos::new(31, 5, 9), 88 << 4);
    world.set_block(BlockPos::new(31, 5, 10), 88 << 4);
    world.set_block(BlockPos::new(31, 5, 11), 88 << 4);
    world.set_block(BlockPos::new(31, 4, 10), 88 << 4);
    // Non-Wither skull (meta 0) must still fail
    world.get_or_init_tile_inventory_in_dim(0, disp_sk, 9)[0] = Some(ItemStack::new(397, 1, 0));
    dispense_from_block(0, disp_sk, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(front_sk), block_states::AIR, "Skeleton Skull (meta 0) must fail Wither check");
    // Peaceful (difficulty 0) must fail
    world.config.difficulty = 0;
    world.get_or_init_tile_inventory_in_dim(0, disp_sk, 9)[0] = Some(ItemStack::new(397, 1, 1));
    dispense_from_block(0, disp_sk, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(front_sk), block_states::AIR, "Wither Skull in Peaceful must fail");
    // Normal (difficulty 2) must place skull with exact rot = facing.opposite().horizontalIndex * 4 == 4
    world.config.difficulty = 2;
    dispense_from_block(0, disp_sk, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(front_sk) >> 4, 144, "Valid Wither Skull must place skull block");
    assert_eq!(
        world.skulls.get(&(0, front_sk)).map(|s| (s.skull_type, s.rot)),
        Some((1, 4)),
        "Dispensed skull rotation must be facing.opposite().horizontalIndex() * 4 (East -> 4)"
    );

    // P0-3: Dispenser Armor Equip on ArmorStand + can_pick_up_loot Mob (drop_chance = 2.0)
    let disp_ar = BlockPos::new(40, 4, 10);
    world.set_block(disp_ar, (23 << 4) | 5); // East -> front (41, 4, 10)
    let stand_eid = next_eid;
    next_eid += 1;
    world.armor_stands.push(ServerArmorStand::new(stand_eid, 0, 41.5, 4.0, 10.5, 0.0));
    world.get_or_init_tile_inventory_in_dim(0, disp_ar, 9)[0] = Some(ItemStack::new(310, 1, 0)); // Diamond Helmet
    dispense_from_block(0, disp_ar, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.armor_stands[0].equipment[4].as_ref().map(|s| s.item_id),
        Some(310),
        "Dispenser must equip Diamond Helmet onto ArmorStand (P0-3)"
    );
    world.armor_stands.clear();

    // Zombie with can_pick_up_loot == false must NOT be equipped (helmet ejected as dropped item)
    let z_eid = spawn_server_mob(54, 41.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    world.mob_extra.entry(z_eid).or_default().can_pick_up_loot = false;
    world.dropped_items.clear();
    world.get_or_init_tile_inventory_in_dim(0, disp_ar, 9)[0] = Some(ItemStack::new(306, 1, 0)); // Iron Helmet
    dispense_from_block(0, disp_ar, 23, 5, &mut world, &mut players, &mut next_eid);
    assert!(
        world.mob_extra.get(&z_eid).and_then(|e| e.equipment[4].as_ref()).is_none(),
        "Mob with can_pick_up_loot=false must NOT be equipped by Dispenser (P0-3)"
    );
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 306 && d.vx > 0.05),
        "Unequipped armor must eject as directional dropped item along East (+X) (P1)"
    );
    // Zombie with can_pick_up_loot == true MUST be equipped AND drop_chances[4] == 2.0!
    world.mob_extra.entry(z_eid).or_default().can_pick_up_loot = true;
    world.get_or_init_tile_inventory_in_dim(0, disp_ar, 9)[0] = Some(ItemStack::new(306, 1, 0));
    dispense_from_block(0, disp_ar, 23, 5, &mut world, &mut players, &mut next_eid);
    let z_ex = world.mob_extra.get(&z_eid).unwrap();
    assert_eq!(z_ex.equipment[4].as_ref().map(|s| s.item_id), Some(306));
    assert!(
        (z_ex.drop_chances.unwrap()[4] - 2.0).abs() < 1e-4,
        "Dispenser-equipped mob armor must set drop_chances[slot] = 2.0 (P0-3)"
    );

    // P0-4: Dropper (158) into ChestMinecart is SILENT (no 1000/2000), and upward Dropper inserts into Furnace & Brewing Stand!
    let drop_pos = BlockPos::new(50, 4, 10);
    world.set_block(drop_pos, (158 << 4) | 5); // East -> (51, 4, 10)
    let cm_eid = spawn_server_vehicle(
        VehicleKind::ChestMinecart,
        0,
        51.5,
        4.5,
        10.5,
        0.0,
        &mut world,
        &players,
        &mut next_eid,
    );
    world.get_or_init_tile_inventory_in_dim(0, drop_pos, 9)[0] = Some(ItemStack::new(264, 1, 0));
    while rx1.try_recv().is_ok() {}
    dispense_from_block(0, drop_pos, 158, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.vehicles.iter().find(|v| v.entity_id == cm_eid).unwrap().inventory[0]
            .as_ref()
            .map(|s| s.item_id),
        Some(264),
        "Dropper must insert into ChestMinecart (P0-4)"
    );
    let mut saw_dropper_fx = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::Effect { effect_id, .. }) = ServerPacket::decode(wp.id, &wp.payload)
            && matches!(effect_id, 1000 | 2000)
        {
            saw_dropper_fx = true;
        }
    }
    assert!(!saw_dropper_fx, "Dropper transferring into inventory must be SILENT (P0-4)");

    // Upward Dropper (`facing = 1` -> `insert_face = 0`) into Furnace slot 1 (coal) & Brewing Stand slot 0 (bottle)
    let drop_f = BlockPos::new(52, 4, 10);
    let furn_pos = BlockPos::new(52, 5, 10);
    world.set_block(drop_f, (158 << 4) | 1);
    world.set_block(furn_pos, (61 << 4) | 2);
    world.get_or_init_tile_inventory_in_dim(0, drop_f, 9)[0] = Some(ItemStack::new(263, 1, 0)); // Coal
    dispense_from_block(0, drop_f, 158, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_or_init_tile_inventory_in_dim(0, furn_pos, 3)[1]
            .as_ref()
            .map(|s| s.item_id),
        Some(263),
        "Upward Dropper (insert_face=0) must insert fuel into Furnace slot 1 (P0-4)"
    );
    let drop_b = BlockPos::new(54, 4, 10);
    let brew_pos = BlockPos::new(54, 5, 10);
    world.set_block(drop_b, (158 << 4) | 1);
    world.set_block(brew_pos, 117 << 4);
    world.get_or_init_tile_inventory_in_dim(0, drop_b, 9)[0] = Some(ItemStack::new(374, 1, 0)); // Glass Bottle
    dispense_from_block(0, drop_b, 158, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_or_init_tile_inventory_in_dim(0, brew_pos, 4)[0]
            .as_ref()
            .map(|s| s.item_id),
        Some(374),
        "Upward Dropper (insert_face=0) must insert bottle into Brewing Stand slot 0 (P0-4)"
    );

    // P0-5: Water Bucket (326) breaks & drops non-solid Torch (50), mixes adjacent Lava immediately!
    let disp_wb = BlockPos::new(60, 4, 10);
    let wb_front = BlockPos::new(61, 4, 10);
    let wb_lava = BlockPos::new(62, 4, 10);
    world.set_block(disp_wb, (23 << 4) | 5);
    world.set_block(wb_front, (50 << 4) | 5); // Standing Torch
    world.set_block(wb_lava, 11 << 4); // Static Lava source next to front
    world.dropped_items.clear();
    world.get_or_init_tile_inventory_in_dim(0, disp_wb, 9)[0] = Some(ItemStack::new(326, 1, 0));
    dispense_from_block(0, disp_wb, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(wb_front) >> 4, 8, "Water bucket must replace Torch with flowing water (P0-5)");
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 50),
        "Water bucket must break & drop Torch item (P0-5)"
    );
    assert_eq!(
        world.get_block(wb_lava) >> 4,
        49,
        "Water placed next to static Lava must immediately mix into Obsidian (49) (P0-5)"
    );
    assert_eq!(
        world.get_or_init_tile_inventory_in_dim(0, disp_wb, 9)[0]
            .as_ref()
            .map(|s| s.item_id),
        Some(325),
        "Water bucket must turn into empty bucket (325)"
    );

    // P0-6: Flint & Steel (259) requires strict front == AIR & schedules fire tick (51)
    let disp_fs = BlockPos::new(65, 4, 10);
    let fs_front = BlockPos::new(66, 4, 10);
    world.set_block(disp_fs, (23 << 4) | 5);
    world.set_block(fs_front, (31 << 4) | 1); // Tall Grass (not AIR!)
    world.get_or_init_tile_inventory_in_dim(0, disp_fs, 9)[0] = Some(ItemStack::new(259, 1, 0));
    dispense_from_block(0, disp_fs, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(fs_front) >> 4,
        31,
        "Dispenser Flint & Steel must require strict front == AIR (not Tall Grass) (P0-6)"
    );
    world.set_block(fs_front, block_states::AIR);
    world.scheduled_updates.clear();
    dispense_from_block(0, disp_fs, 23, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block(fs_front) >> 4, 51, "Flint & Steel into AIR must place Fire (51)");
    assert!(
        world.scheduled_updates.iter().any(|u| u.pos == fs_front && u.expected_block_id == 51),
        "Dispenser Flint & Steel must schedule fire tick update (P0-6)"
    );

    // P0-7: Boat (333) requires water else ejects; CommandBlockMinecart (422) on ascending rail + custom name
    let disp_bt = BlockPos::new(70, 4, 10);
    let bt_front = BlockPos::new(71, 4, 10);
    world.set_block(disp_bt, (23 << 4) | 5);
    world.set_block(bt_front, block_states::AIR);
    world.vehicles.clear();
    world.dropped_items.clear();
    world.get_or_init_tile_inventory_in_dim(0, disp_bt, 9)[0] = Some(ItemStack::new(333, 1, 0));
    dispense_from_block(0, disp_bt, 23, 5, &mut world, &mut players, &mut next_eid);
    assert!(world.vehicles.is_empty(), "Boat dispenser without water must NOT spawn Boat (P0-7)");
    assert!(world.dropped_items.iter().any(|d| d.stack.item_id == 333));

    world.set_block(bt_front, 9 << 4); // Water at front -> spawns Boat at y + 1.0
    world.get_or_init_tile_inventory_in_dim(0, disp_bt, 9)[0] = Some(ItemStack::new(333, 1, 0));
    dispense_from_block(0, disp_bt, 23, 5, &mut world, &mut players, &mut next_eid);
    let boat = world.vehicles.iter().find(|v| v.kind == VehicleKind::Boat).expect("Boat must spawn over water");
    assert!(
        (boat.y - 5.5).abs() < 0.01,
        "Boat over front water must spawn at source_y(4.5)+1.0=5.5, got {}",
        boat.y
    );

    let disp_mc = BlockPos::new(75, 4, 10);
    let mc_rail = BlockPos::new(76, 4, 10);
    world.set_block(disp_mc, (23 << 4) | 5);
    world.set_block(mc_rail, (66 << 4) | 2); // Ascending rail meta=2 -> +0.6 Y offset
    let mut mc_item = ItemStack::new(422, 1, 0);
    let mut disp_tag = NbtCompound::new();
    disp_tag.set_string("Name", "RunnerCart");
    let mut root_tag = NbtCompound::new();
    root_tag.set_compound("display", disp_tag);
    mc_item.nbt = Some(root_tag);
    world.get_or_init_tile_inventory_in_dim(0, disp_mc, 9)[0] = Some(mc_item);
    dispense_from_block(0, disp_mc, 23, 5, &mut world, &mut players, &mut next_eid);
    let cmc = world
        .vehicles
        .iter()
        .find(|v| v.kind == VehicleKind::CommandBlockMinecart)
        .expect("Dispenser must spawn CommandBlockMinecart (422) (P0-7)");
    assert!((cmc.y - 4.6).abs() < 0.01, "Ascending rail minecart must spawn at y+0.6, got {}", cmc.y);
    assert_eq!(
        world
            .vehicle_extra
            .get(&cmc.entity_id)
            .and_then(|v| v.custom_name.as_deref()),
        Some("RunnerCart")
    );

    // P1: Splash Potion speed ~1.375, sound 1002, S12 velocity
    let disp_sp = BlockPos::new(80, 5, 10);
    world.set_block(disp_sp, (23 << 4) | 5);
    world.get_or_init_tile_inventory_in_dim(0, disp_sp, 9)[0] = Some(ItemStack::new(373, 1, 16389));
    world.projectiles.clear();
    while rx1.try_recv().is_ok() {}
    dispense_from_block(0, disp_sp, 23, 5, &mut world, &mut players, &mut next_eid);
    let sp = world.projectiles.iter().find(|p| p.kind == ProjectileKind::SplashPotion).unwrap();
    let sp_speed = (sp.vx * sp.vx + sp.vy * sp.vy + sp.vz * sp.vz).sqrt();
    assert!(
        sp_speed > 1.1 && sp_speed < 1.65,
        "Splash Potion speed must be ~1.375 (got {sp_speed})"
    );
}

#[test]
fn pass6_net_handler_play_server_item_in_world_manager_and_player_mp_parity() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 189,
            superflat: true,
            gamemode: 2, // Adventure
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let (mut p1, rx1) = make_wave8_player(1, 100, "Player1", 0, 2.5, 4.0, 2.5);
    p1.gamemode = 2; // Adventure mode
    let (p2, rx2) = make_wave8_player(2, 101, "Player2", 0, 4.5, 4.0, 2.5);
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    players.insert(1, p1);
    players.insert(2, p2);
    let mut next_eid = 500;
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(0),
        online_players: AtomicUsize::new(2),
        max_players: AtomicUsize::new(8),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Test".to_string()),
        player_names_snapshot: Mutex::new(Vec::new()),
        compression_threshold: -1,
        access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
    });
    let (ev_tx, _ev_rx) = mpsc::channel();
    let lan_ctx = LanPublishCtx {
        shared: shared.clone(),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };

    // 1. Adventure CanDestroy NBT digging (`ItemInWorldManager.java:108-115`) + reach <= 36.0 + ABORT_DESTROY_BLOCK S23
    let stone_pos = BlockPos::new(3, 4, 2);
    let dirt_pos = BlockPos::new(2, 4, 3);
    let far_pos = BlockPos::new(20, 4, 2);
    world.set_block_in_dim(0, stone_pos, 1 << 4);
    world.set_block_in_dim(0, dirt_pos, 3 << 4);
    world.set_block_in_dim(0, far_pos, 1 << 4);
    let mut pick_nbt = NbtCompound::new();
    pick_nbt.set_list("CanDestroy", vec![NbtTag::String("minecraft:stone".to_string())]);
    let mut pick = ItemStack::new(278, 1, 0);
    pick.nbt = Some(pick_nbt);
    players.get_mut(&1).unwrap().inventory[36] = Some(pick);
    players.get_mut(&1).unwrap().held_slot = 0;

    // Disallowed block (dirt) stays intact in Adventure
    handle_player_digging_with_face(1, 2, dirt_pos, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block_in_dim(0, dirt_pos) >> 4, 3, "Adventure must block breaking non-CanDestroy block");

    // Out-of-reach block (> 6 blocks) rejected
    handle_player_digging_with_face(1, 2, far_pos, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block_in_dim(0, far_pos) >> 4, 1, "Digging > 6 blocks away must be rejected");

    // Allowed CanDestroy block (stone) breaks in Adventure!
    handle_player_digging_with_face(1, 2, stone_pos, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block_in_dim(0, stone_pos) >> 4, 0, "Adventure CanDestroy block must break");

    // ABORT_DESTROY_BLOCK (status=1) sends S23 resync
    while rx1.try_recv().is_ok() {}
    handle_player_digging_with_face(1, 1, dirt_pos, 1, &mut world, &mut players, &mut next_eid);
    let mut saw_abort_s23 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::BlockChange { pos, .. }) = ServerPacket::decode(wp.id, &wp.payload)
            && pos == dirt_pos
        {
            saw_abort_s23 = true;
        }
    }
    assert!(saw_abort_s23, "ABORT_DESTROY_BLOCK (status=1) must resync S23");

    // 2. Adventure CanPlaceOn NBT placement + build.tooHigh at y=255 face=1 (`NetHandlerPlayServer.java:536-546`)
    let mut can_place_nbt = NbtCompound::new();
    can_place_nbt.set_list("CanPlaceOn", vec![NbtTag::String("minecraft:dirt".to_string())]);
    let mut cobble = ItemStack::new(4, 10, 0);
    cobble.nbt = Some(can_place_nbt);
    players.get_mut(&1).unwrap().inventory[36] = Some(cobble.clone());
    // On grass (block 2) -> rejected
    handle_block_placement(1, BlockPos::new(1, 3, 2), 1, Some(cobble.clone()), 8, 16, 8, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block_in_dim(0, BlockPos::new(1, 4, 2)) >> 4, 0, "Adventure must block CanPlaceOn mismatch");
    // On dirt (block 3 at dirt_pos) -> succeeds!
    handle_block_placement(1, dirt_pos, 1, Some(cobble.clone()), 8, 16, 8, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.get_block_in_dim(0, BlockPos::new(2, 5, 3)) >> 4, 4, "Adventure CanPlaceOn matching target must place");

    // build.tooHigh at y=255 face=1
    players.get_mut(&1).unwrap().gamemode = 1;
    players.get_mut(&1).unwrap().y = 254.0;
    let top_pos = BlockPos::new(2, 255, 2);
    world.set_block_in_dim(0, top_pos, 1 << 4);
    while rx1.try_recv().is_ok() {}
    handle_block_placement(1, top_pos, 1, Some(ItemStack::new(4, 1, 0)), 8, 16, 8, &mut world, &mut players, &mut next_eid);
    let mut saw_too_high = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::Chat { json, position: 1 }) = ServerPacket::decode(wp.id, &wp.payload)
            && json.contains("build.tooHigh")
        {
            saw_too_high = true;
        }
    }
    assert!(saw_too_high, "Placing above y=255 must emit build.tooHigh system message (type=1)");

    // 3. Spectator (3): invisible flag 0x20, read-only Chest peek, camera attach + sneak auto-detach (S43(self_eid))
    players.get_mut(&1).unwrap().y = 4.0;
    players.get_mut(&1).unwrap().gamemode = 3;
    assert_ne!(
        compute_player_flags(&players[&1], false, false) & 0x20,
        0,
        "Spectator must always carry invisible flag 0x20"
    );
    let chest_pos = BlockPos::new(3, 4, 3);
    world.set_block_in_dim(0, chest_pos, 54 << 4);
    while rx1.try_recv().is_ok() {}
    handle_block_placement(1, chest_pos, 1, None, 8, 16, 8, &mut world, &mut players, &mut next_eid);
    let mut saw_spectator_chest = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::OpenWindow { .. }) = ServerPacket::decode(wp.id, &wp.payload) {
            saw_spectator_chest = true;
        }
    }
    assert!(saw_spectator_chest, "Spectator must be able to peek Chest container");

    let cow_eid = spawn_server_mob(92, 5.5, 4.0, 5.5, &mut world, &players, &mut next_eid).unwrap();
    handle_use_entity(1, cow_eid, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.player_extra.get(&1).and_then(|e| e.spectating_entity_id),
        Some(cow_eid),
        "Spectator left-click on entity must record spectating_entity_id"
    );
    // Sneaking detaches spectator camera and sends S43(self_eid)
    players.get_mut(&1).unwrap().is_sneaking = true;
    while rx1.try_recv().is_ok() {}
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.player_extra.get(&1).and_then(|e| e.spectating_entity_id),
        None,
        "Sneaking while spectating must detach spectator camera"
    );
    let mut saw_detach_s43 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::Camera(entity_id)) = ServerPacket::decode(wp.id, &wp.payload)
            && entity_id == 100
        {
            saw_detach_s43 = true;
        }
    }
    assert!(saw_detach_s43, "Detaching spectator camera must send S43(self_eid)");

    // 4. Written Book (387) sends S3F("MC|BOpen"), food air use broadcasts S0B(eid, 3)
    players.get_mut(&1).unwrap().gamemode = 0;
    players.get_mut(&1).unwrap().is_sneaking = false;
    players.get_mut(&1).unwrap().food = 10;
    let book = ItemStack::new(387, 1, 0);
    players.get_mut(&1).unwrap().inventory[36] = Some(book.clone());
    while rx1.try_recv().is_ok() {}
    handle_use_item_in_air(1, 36, &book, &mut world, &mut players, &mut next_eid);
    let mut saw_bopen = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::CustomPayload { channel, .. }) = ServerPacket::decode(wp.id, &wp.payload)
            && channel == "MC|BOpen"
        {
            saw_bopen = true;
        }
    }
    assert!(saw_bopen, "Using Written Book (387) must send S3F MC|BOpen");

    let apple = ItemStack::new(260, 4, 0);
    players.get_mut(&1).unwrap().inventory[36] = Some(apple.clone());
    while rx2.try_recv().is_ok() {}
    handle_use_item_in_air(1, 36, &apple, &mut world, &mut players, &mut next_eid);
    let mut saw_eat_anim = false;
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::EntityAnimation { entity_id: 100, animation: 3 }) =
            ServerPacket::decode(wp.id, &wp.payload)
        {
            saw_eat_anim = true;
        }
    }
    assert!(saw_eat_anim, "Starting to eat food must broadcast S0B(eid, 3)");

    // 5. Chat normalizes consecutive whitespace (`NetHandlerPlayServer.java:657`)
    while rx2.try_recv().is_ok() {}
    handle_chat_message(1, "  hello    vanilla   1.8.9  ", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let mut saw_norm_chat = false;
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::Chat { json, .. }) = ServerPacket::decode(wp.id, &wp.payload)
            && json.contains("hello vanilla 1.8.9")
        {
            saw_norm_chat = true;
        }
    }
    assert!(saw_norm_chat, "Chat must normalize whitespace via StringUtils.normalizeSpace");

    // 6. Creative Ctrl+PickBlock BlockEntityTag.{x,y,z} copies server TileEntity stripping x/y/z
    let sign_pos = BlockPos::new(1, 4, 1);
    world.sign_lines.insert(
        (0, sign_pos),
        [
            r#"{"text":"Pass6"}"#.to_string(),
            r#"{"text":""}"#.to_string(),
            r#"{"text":""}"#.to_string(),
            r#"{"text":""}"#.to_string(),
        ],
    );
    players.get_mut(&1).unwrap().gamemode = 1;
    let mut bet = NbtCompound::new();
    bet.set_int("x", sign_pos.x);
    bet.set_int("y", sign_pos.y);
    bet.set_int("z", sign_pos.z);
    let mut tag = NbtCompound::new();
    tag.set_compound("BlockEntityTag", bet);
    let mut sign_item = ItemStack::new(323, 1, 0);
    sign_item.nbt = Some(tag);
    handle_creative_inventory_action(1, 36, Some(sign_item), &mut world, &mut players, &mut next_eid);
    let copied_bet = players[&1].inventory[36]
        .as_ref()
        .and_then(|s| s.nbt.as_ref())
        .and_then(|t| t.get_compound("BlockEntityTag"))
        .expect("Creative Ctrl+PickBlock must populate BlockEntityTag");
    assert_eq!(copied_bet.get_string("id"), Some("Sign"));
    assert_eq!(copied_bet.get_string("Text1"), Some(r#"{"text":"Pass6"}"#));
    assert!(copied_bet.get_int("x").is_none(), "BlockEntityTag must strip x/y/z");

    // 7. Sleeping player ignores incoming C04/C06 position coords (`NetHandlerPlayServer.java:257-263`)
    {
        let p = players.get_mut(&1).unwrap();
        p.sleeping = true;
        p.x = 6.5;
        p.y = 4.6875;
        p.z = 6.9;
    }
    update_player_move(1, Some((99.0, 20.0, -50.0)), Some((123.0, 10.0)), true, &mut world, &mut players, &mut next_eid);
    assert!((players[&1].x - 6.5).abs() < 1e-6, "Sleeping player must ignore C04/C06 X coord");
    assert!((players[&1].yaw - 123.0).abs() < 1e-4, "Sleeping player still accepts yaw/pitch");
}

#[test]
fn pass37_double_chest_partner_blocked_lock_propagation_and_inventory_helper_split() {
    let cfg = IntegratedServerConfig {
        world_name: "Pass37Test".to_string(),
        gamemode: 0,
        difficulty: 1,
        view_distance: 1,
        superflat: true,
        allow_cheats: false,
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
        motd: Mutex::new("Pass37".to_string()),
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
    let uuid_str = offline_uuid("Pass37Tester");
    handle_server_event(
        ServerEvent::PlayerJoined {
            conn_id: 1,
            username: "Pass37Tester".to_string(),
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

    // 1. Double chest at (1, 4, 0) and (2, 4, 0) with stone blocking ONLY partner half (2, 5, 0)
    // (`BlockChest.java:371-376`): clicking unblocked half (1, 4, 0) MUST NOT open chest!
    let left_pos = BlockPos::new(1, 4, 0);
    let right_pos = BlockPos::new(2, 4, 0);
    let block_above_right = BlockPos::new(2, 5, 0);
    world.set_block_in_dim(0, left_pos, (54 << 4) | 2);
    world.set_block_in_dim(0, right_pos, (54 << 4) | 2);
    world.set_block_in_dim(0, block_above_right, 1 << 4); // Stone above partner half
    open_container_for_player(1, left_pos, 54, &mut world, &mut players);
    assert!(
        players.get(&1).unwrap().open_window.is_none(),
        "Double chest must not open when partner half is blocked from above"
    );

    // 2. Unblock partner half, lock ONLY left half, then click right half ->
    // lock propagates to partner half (`InventoryLargeChest.java:29-33`) AND blocks opening!
    world.set_block_in_dim(0, block_above_right, 0);
    world
        .tile_locks
        .insert((0i8, left_pos), "SecretKey".to_string());
    open_container_for_player(1, right_pos, 54, &mut world, &mut players);
    assert!(
        players.get(&1).unwrap().open_window.is_none(),
        "Locked double chest must refuse opening without matching key"
    );
    assert_eq!(
        world.tile_locks.get(&(0i8, right_pos)).map(String::as_str),
        Some("SecretKey"),
        "InventoryLargeChest must propagate lock code to partner half"
    );

    // 3. `InventoryHelper.spawnItemStack` (`InventoryHelper.java:31-54`):
    // dropping a 64-stack splits into multiple chunks of 10..=30 summing to 64 inside [pos+0.1, pos+0.9].
    let drop_pos = BlockPos::new(5, 4, 5);
    world.dropped_items.clear();
    spawn_inventory_helper_stack_in_dim(
        0,
        drop_pos,
        ItemStack::new(4, 64, 0),
        &mut world,
        &players,
        &mut next_eid,
    );
    assert!(
        world.dropped_items.len() >= 3,
        "64-stack must split into >=3 chunks of 10..=30, got {}",
        world.dropped_items.len()
    );
    let total: u32 = world.dropped_items.iter().map(|d| u32::from(d.stack.count)).sum();
    assert_eq!(total, 64);
    for d in &world.dropped_items {
        assert!(d.stack.count >= 1 && d.stack.count <= 30);
        assert!(d.x >= 5.1 && d.x <= 5.9);
        assert!(d.y >= 4.1 && d.y <= 4.9);
        assert!(d.z >= 5.1 && d.z <= 5.9);
    }
}
