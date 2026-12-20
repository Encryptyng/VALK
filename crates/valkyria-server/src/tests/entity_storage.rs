use super::*;

#[test]
fn wave6_s2_non_block_dirty_entities_vehicles_armor_stands_and_projectiles_roundtrip() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp_dir = std::env::temp_dir().join(format!("valkyria_w6s2_entities_{nanos}"));
    let _ = std::fs::remove_dir_all(&tmp_dir);

    {
        let mut world = ServerWorld::new(
            IntegratedServerConfig {
                world_name: "W6S2Entities".to_string(),
                seed: 6201,
                gamemode: 1,
                difficulty: 2,
                allow_cheats: true,
                view_distance: 4,
                superflat: true,
                paused: false,
            },
            Arc::new(SuperflatChunkProvider),
            Some(tmp_dir.clone()),
        );
        // Load chunk (2, 3) WITHOUT mutating any blocks (dirty_chunks stays empty!).
        let _ = world.get_or_generate_chunk(2, 3);
        world.dirty_chunks.clear();
        world.dirty_inhabited_chunks.clear();

        // 1. Vehicles in chunk (2, 3): x in [32, 48), z in [48, 64)
        world.vehicles.push(ServerVehicle {
            entity_id: 201,
            kind: VehicleKind::FurnaceMinecart,
            dimension: 0,
            x: 34.5,
            y: 4.0,
            z: 50.5,
            vx: 0.1,
            vy: 0.0,
            vz: -0.05,
            yaw: 45.0,
            rider_conn_id: None,
            rider_mob_id: None,
            inventory: Vec::new(),
            fuel_ticks: 320,
            tnt_fuse: -1,
            fall_distance: 0.0,
            hopper_cooldown: 0,
        });
        world.vehicle_extra.insert(
            201,
            VehicleExtraState {
                push_x: 0.25,
                push_z: -0.15,
                furnace_powered: true,
                custom_display_tile: true,
                display_tile: 46,
                display_data: 1,
                display_offset: 12,
                custom_name: Some("ExpressCart".to_string()),
                ..Default::default()
            },
        );
        world.vehicles.push(ServerVehicle {
            entity_id: 202,
            kind: VehicleKind::TntMinecart,
            dimension: 0,
            x: 36.5,
            y: 4.0,
            z: 50.5,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 90.0,
            rider_conn_id: None,
            rider_mob_id: None,
            inventory: Vec::new(),
            fuel_ticks: 0,
            tnt_fuse: 45,
            fall_distance: 0.0,
            hopper_cooldown: 0,
        });
        let mut hinv = vec![None; 5];
        hinv[2] = Some(ItemStack::new(264, 7, 0));
        world.vehicles.push(ServerVehicle {
            entity_id: 203,
            kind: VehicleKind::HopperMinecart,
            dimension: 0,
            x: 38.5,
            y: 4.0,
            z: 50.5,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 0.0,
            rider_conn_id: None,
            rider_mob_id: None,
            inventory: hinv,
            fuel_ticks: 0,
            tnt_fuse: -1,
            fall_distance: 0.0,
            hopper_cooldown: 6,
        });

        // 2. ArmorStand with full Pose, 5-slot Equipment, and all flags
        let mut stand = ServerArmorStand::new(204, 0, 40.5, 4.0, 52.5, 135.0);
        stand.equipment = [
            Some(ItemStack::new(276, 1, 0)),
            Some(ItemStack::new(313, 1, 0)),
            Some(ItemStack::new(312, 1, 0)),
            Some(ItemStack::new(311, 1, 0)),
            Some(ItemStack::new(310, 1, 0)),
        ];
        stand.head_pose = [10.0, 20.0, 30.0];
        stand.body_pose = [1.0, 2.0, 3.0];
        stand.left_arm_pose = [-25.0, 5.0, -15.0];
        stand.right_arm_pose = [-45.0, 10.0, 15.0];
        stand.left_leg_pose = [4.0, -2.0, 1.0];
        stand.right_leg_pose = [-4.0, 2.0, -1.0];
        stand.small = true;
        stand.show_arms = true;
        stand.no_base_plate = true;
        stand.marker = true;
        stand.invisible = true;
        stand.no_gravity = true;
        stand.disabled_slots = 31;
        world.armor_stands.push(stand);

        // 3. DroppedItem, XpOrb, PrimedTnt, and stuck critical Power/Punch/Flame Arrow
        world.dropped_items.push(DroppedItem {
            health: 3,
            entity_id: 205,
            dimension: 0,
            stack: ItemStack::new(388, 3, 0),
            x: 42.5,
            y: 4.5,
            z: 54.5,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            pickup_delay: 15,
            age_ticks: 100,
        });
        world.xp_orbs.push(XpOrb {
            entity_id: 206,
            dimension: 0,
            x: 43.5,
            y: 4.5,
            z: 54.5,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            value: 17,
            age_ticks: 50,
        });
        world.primed_tnts.push(PrimedTnt {
            entity_id: 207,
            dimension: 0,
            x: 44.5,
            y: 5.0,
            z: 54.5,
            vx: 0.0,
            vy: 0.1,
            vz: 0.0,
            fuse: 52,
        });
        world.projectile_critical.insert(208);
        world.projectiles.push(ActiveProjectile {
            entity_id: 208,
            kind: ProjectileKind::Arrow,
            owner_conn_id: 1,
            dimension: 0,
            x: 45.2,
            y: 4.1,
            z: 55.8,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 30.0,
            pitch: -15.0,
            gravity: 0.05,
            drag: 0.99,
            age_ticks: 40,
            potion_damage: 0,
            bow_power: 3,
            bow_punch: 2,
            bow_flame: true,
            eye_target_x: 0.0,
            eye_target_y: 0.0,
            eye_target_z: 0.0,
            eye_drop_on_despawn: false,
            in_ground: true,
            stuck_block: Some(BlockPos::new(45, 3, 55)),
            can_pickup: true,
            ticks_in_ground: 77,
        });

        assert!(
            world.dirty_chunks.is_empty(),
            "Test precondition: chunk (2, 3) has NO dirty blocks"
        );
        let players: HashMap<u64, ConnectedPlayer> = HashMap::new();
        save_world_state(&mut world, &players, None);
    }

    // Remove world_state.dat so reload MUST restore everything purely from `.mca`!
    let _ = std::fs::remove_file(tmp_dir.join("world_state.dat"));

    {
        let mut reloaded = ServerWorld::new(
            IntegratedServerConfig {
                world_name: "W6S2Entities".to_string(),
                seed: 6201,
                gamemode: 1,
                difficulty: 2,
                allow_cheats: true,
                view_distance: 4,
                superflat: true,
                paused: false,
            },
            Arc::new(SuperflatChunkProvider),
            Some(tmp_dir.clone()),
        );
        let _ = reloaded.get_or_generate_chunk(2, 3);

        assert_eq!(reloaded.vehicles.len(), 3, "All 3 vehicles in non-dirty chunk must survive");
        let fm = reloaded
            .vehicles
            .iter()
            .find(|v| v.kind == VehicleKind::FurnaceMinecart)
            .expect("FurnaceMinecart reloaded");
        assert_eq!(fm.fuel_ticks, 320);
        let fex = reloaded.vehicle_extra.get(&fm.entity_id).expect("FurnaceMinecart extra");
        assert!((fex.push_x - 0.25).abs() < 1e-6);
        assert!((fex.push_z - (-0.15)).abs() < 1e-6);
        assert!(fex.custom_display_tile);
        assert_eq!(fex.display_tile, 46);
        assert_eq!(fex.display_data, 1);
        assert_eq!(fex.display_offset, 12);
        assert_eq!(fex.custom_name.as_deref(), Some("ExpressCart"));

        let tm = reloaded
            .vehicles
            .iter()
            .find(|v| v.kind == VehicleKind::TntMinecart)
            .expect("TntMinecart reloaded");
        assert_eq!(tm.tnt_fuse, 45);

        let hm = reloaded
            .vehicles
            .iter()
            .find(|v| v.kind == VehicleKind::HopperMinecart)
            .expect("HopperMinecart reloaded");
        assert_eq!(hm.hopper_cooldown, 6);
        assert_eq!(hm.inventory[2].as_ref().map(|s| (s.item_id, s.count)), Some((264, 7)));

        assert_eq!(reloaded.armor_stands.len(), 1);
        let ast = &reloaded.armor_stands[0];
        assert_eq!(ast.head_pose, [10.0, 20.0, 30.0]);
        assert_eq!(ast.body_pose, [1.0, 2.0, 3.0]);
        assert_eq!(ast.left_arm_pose, [-25.0, 5.0, -15.0]);
        assert_eq!(ast.right_arm_pose, [-45.0, 10.0, 15.0]);
        assert_eq!(ast.left_leg_pose, [4.0, -2.0, 1.0]);
        assert_eq!(ast.right_leg_pose, [-4.0, 2.0, -1.0]);
        assert_eq!(ast.equipment[0].as_ref().map(|s| s.item_id), Some(276));
        assert_eq!(ast.equipment[4].as_ref().map(|s| s.item_id), Some(310));
        assert!(ast.small && ast.show_arms && ast.no_base_plate && ast.marker);
        assert!(ast.invisible && ast.no_gravity);
        assert_eq!(ast.disabled_slots, 31);

        assert_eq!(reloaded.dropped_items.len(), 1);
        assert_eq!(reloaded.dropped_items[0].stack.item_id, 388);
        assert_eq!(reloaded.dropped_items[0].stack.count, 3);
        assert_eq!(reloaded.dropped_items[0].health, 3);
        assert_eq!(reloaded.xp_orbs.len(), 1);
        assert_eq!(reloaded.xp_orbs[0].value, 17);
        assert_eq!(reloaded.primed_tnts.len(), 1);
        assert_eq!(reloaded.primed_tnts[0].fuse, 52);

        assert_eq!(reloaded.projectiles.len(), 1);
        let arrow = &reloaded.projectiles[0];
        assert_eq!(arrow.kind, ProjectileKind::Arrow);
        assert!(arrow.in_ground);
        assert_eq!(arrow.stuck_block, Some(BlockPos::new(45, 3, 55)));
        assert!(arrow.can_pickup);
        assert_eq!(arrow.ticks_in_ground, 77);
        assert_eq!(arrow.bow_power, 3);
        assert_eq!(arrow.bow_punch, 2);
        assert!(arrow.bow_flame);
        assert!(reloaded.projectile_critical.contains(&arrow.entity_id));
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn wave6_s2_complete_mob_nbt_roundtrip_mca_and_state_dat() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp_dir = std::env::temp_dir().join(format!("valkyria_w6s2_mobs_{nanos}"));
    let _ = std::fs::remove_dir_all(&tmp_dir);

    let fence_pos = BlockPos::new(6, 4, 6);
    {
        let mut world = ServerWorld::new(
            IntegratedServerConfig {
                world_name: "W6S2Mobs".to_string(),
                seed: 6202,
                gamemode: 1,
                difficulty: 2,
                allow_cheats: true,
                view_distance: 4,
                superflat: true,
                paused: false,
            },
            Arc::new(SuperflatChunkProvider),
            Some(tmp_dir.clone()),
        );
        let players: HashMap<u64, ConnectedPlayer> = HashMap::new();
        let mut next_eid = 100i32;

        // 1. Villager with offers, career, riches, willing
        let veid = spawn_server_mob_in_dim(120, 0, 2.5, 4.0, 2.5, &mut world, &players, &mut next_eid).unwrap();
        {
            let ex = world.mob_extra.entry(veid).or_default();
            ex.horse_variant = 2; // Priest
            ex.villager_career_id = 1;
            ex.villager_career_level = 3;
            ex.villager_riches = 42;
            ex.villager_willing_to_mate = true;
            ex.villager_offers = vec![MerchantTrade {
                buy_a: ItemStack::new(388, 4, 0),
                buy_b: Some(ItemStack::new(340, 1, 0)),
                sell: ItemStack::new(403, 1, 0),
                uses: 2,
                max_uses: 12,
            }];
        }

        // 2. Chested Donkey/Horse with saddle, armor, temper, variant, and 17-slot chest items
        let heid = spawn_server_mob_in_dim(100, 0, 4.5, 4.0, 2.5, &mut world, &players, &mut next_eid).unwrap();
        if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == heid) {
            m.tamed = true;
            m.saddled = true;
            m.cat_type = 1; // Donkey
            m.owner_uuid = Some("11111111-1111-1111-1111-111111111111".to_string());
        }
        {
            let ex = world.mob_extra.entry(heid).or_default();
            ex.horse_variant = 514;
            ex.horse_temper = 77;
            ex.horse_armor = 3;
        }
        let mut hinv = vec![None; 17];
        hinv[0] = Some(ItemStack::new(329, 1, 0));
        hinv[1] = Some(ItemStack::new(419, 1, 0));
        hinv[2] = Some(ItemStack::new(266, 9, 0));
        hinv[10] = Some(ItemStack::new(264, 3, 0));
        world.horse_inventories.insert(heid, hinv);

        // 3. Killer Rabbit (`rabbit_type = 99`) -> verify DW 18 on spawn packet too!
        let reid = spawn_server_mob_in_dim(101, 0, 6.5, 4.0, 2.5, &mut world, &players, &mut next_eid).unwrap();
        if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == reid) {
            m.rabbit_type = 99;
        }
        let (p_probe, rx_probe) = make_wave8_player(99, 99, "Probe", 0, 0.5, 4.0, 0.5);
        let rmob = world.mobs.iter().find(|m| m.entity_id == reid).unwrap();
        send_mob_spawn_to_player(&p_probe, rmob, &world);
        let mut saw_rabbit_dw18 = false;
        while let Ok(WriterCmd::Send(wp)) = rx_probe.try_recv() {
            if wp.id == 0x1C && wp.payload.windows(2).any(|w| w == [18u8, 99u8]) {
                saw_rabbit_dw18 = true;
            }
        }
        assert!(saw_rabbit_dw18, "Rabbit spawn sync must emit DW 18 = rabbit_type (99)");

        // 4. Leashed Sheep with CustomNameVisible, breed_cooldown, InLove, Color, Sheared
        let seid = spawn_server_mob_in_dim(91, 0, 6.5, 4.0, 6.5, &mut world, &players, &mut next_eid).unwrap();
        let knot_eid = next_eid;
        next_eid += 1;
        world.leash_knots.insert((0, fence_pos), knot_eid);
        if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == seid) {
            m.sheep_color = 6;
            m.sheared = true;
            m.breed_cooldown = 2400;
            m.in_love_ticks = 300;
            m.custom_name = Some("Fluffy".to_string());
            m.custom_name_visible = true;
            m.leashed_to_fence = Some((fence_pos, knot_eid));
        }

        // 5. Wild Angry Wolf + Creeper (charged/fuse/ignited) + Zombie Villager (converting, equipment, DropChances, ActiveEffects)
        let weid = spawn_server_mob_in_dim(95, 0, 8.5, 4.0, 2.5, &mut world, &players, &mut next_eid).unwrap();
        world.mob_extra.entry(weid).or_default().wolf_angry = true;

        let ceid = spawn_server_mob_in_dim(50, 0, 10.5, 4.0, 2.5, &mut world, &players, &mut next_eid).unwrap();
        {
            let ex = world.mob_extra.entry(ceid).or_default();
            ex.creeper_charged = true;
            ex.creeper_max_fuse = 45;
            ex.creeper_ignited = true;
        }

        let zeid = spawn_server_mob_in_dim(54, 0, 12.5, 4.0, 2.5, &mut world, &players, &mut next_eid).unwrap();
        {
            let ex = world.mob_extra.entry(zeid).or_default();
            ex.is_zombie_villager = true;
            ex.conversion_ticks = 1200;
            ex.equipment[0] = Some(ItemStack::new(267, 1, 0));
            ex.drop_chances = Some([1.0, 0.5, 0.25, 0.1, 0.0]);
            ex.effects.insert(1, ActivePotionEffect { amplifier: 1, duration: 500, ambient: false, show_particles: false });
        }

        // 6. Mob riding a Boat (`Riding` round-trip in `.mca`)
        let peid = spawn_server_mob_in_dim(90, 0, 14.5, 4.0, 2.5, &mut world, &players, &mut next_eid).unwrap();
        if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == peid) {
            m.saddled = true;
        }
        world.vehicles.push(ServerVehicle {
            entity_id: next_eid,
            kind: VehicleKind::Boat,
            dimension: 0,
            x: 14.5,
            y: 4.0,
            z: 2.5,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 0.0,
            rider_conn_id: None,
            rider_mob_id: Some(peid),
            inventory: Vec::new(),
            fuel_ticks: 0,
            tnt_fuse: -1,
            fall_distance: 0.0,
            hopper_cooldown: 0,
        });

        save_world_state(&mut world, &players, None);
    }

    // Verify BOTH `world_state.dat` reload AND `.mca`-only reload (after removing `world_state.dat`)!
    for mode in ["state_dat", "mca_only"] {
        if mode == "mca_only" {
            let _ = std::fs::remove_file(tmp_dir.join("world_state.dat"));
        }
        let mut reloaded = ServerWorld::new(
            IntegratedServerConfig {
                world_name: "W6S2Mobs".to_string(),
                seed: 6202,
                gamemode: 1,
                difficulty: 2,
                allow_cheats: true,
                view_distance: 4,
                superflat: true,
                paused: false,
            },
            Arc::new(SuperflatChunkProvider),
            Some(tmp_dir.clone()),
        );
        let _ = reloaded.get_or_generate_chunk(0, 0);

        let v = reloaded.mobs.iter().find(|m| m.mob_type == 120).expect("Villager");
        let vex = reloaded.mob_extra.get(&v.entity_id).expect("Villager extra");
        assert_eq!(vex.horse_variant, 2, "{mode}: Profession");
        assert_eq!(vex.villager_career_id, 1, "{mode}: Career");
        assert_eq!(vex.villager_career_level, 3, "{mode}: CareerLevel");
        assert_eq!(vex.villager_riches, 42, "{mode}: Riches");
        assert!(vex.villager_willing_to_mate, "{mode}: Willing");
        assert_eq!(vex.villager_offers.len(), 1, "{mode}: Offers");
        assert_eq!(vex.villager_offers[0].buy_a.count, 4);
        assert_eq!(vex.villager_offers[0].buy_b.as_ref().map(|s| s.item_id), Some(340));
        assert_eq!(vex.villager_offers[0].sell.item_id, 403);
        assert_eq!(vex.villager_offers[0].uses, 2);
        assert_eq!(vex.villager_offers[0].max_uses, 12);

        let h = reloaded.mobs.iter().find(|m| m.mob_type == 100).expect("Horse");
        assert!(h.tamed && h.saddled);
        assert_eq!(h.cat_type, 1);
        let hex = reloaded.mob_extra.get(&h.entity_id).expect("Horse extra");
        assert_eq!(hex.horse_variant, 514);
        assert_eq!(hex.horse_temper, 77);
        assert_eq!(hex.horse_armor, 3);
        let hinv = reloaded.horse_inventories.get(&h.entity_id).expect("Horse chest inventory");
        assert_eq!(hinv.len(), 17);
        assert_eq!(hinv[2].as_ref().map(|s| (s.item_id, s.count)), Some((266, 9)));
        assert_eq!(hinv[10].as_ref().map(|s| (s.item_id, s.count)), Some((264, 3)));

        let r = reloaded.mobs.iter().find(|m| m.mob_type == 101).expect("Rabbit");
        assert_eq!(r.rabbit_type, 99, "{mode}: RabbitType");

        let s = reloaded.mobs.iter().find(|m| m.mob_type == 91).expect("Sheep");
        assert_eq!(s.sheep_color, 6);
        assert!(s.sheared);
        assert_eq!(s.breed_cooldown, 2400);
        assert_eq!(s.in_love_ticks, 300);
        assert_eq!(s.custom_name.as_deref(), Some("Fluffy"));
        assert!(s.custom_name_visible);
        assert_eq!(s.leashed_to_fence.map(|(p, _)| p), Some(fence_pos));
        assert!(reloaded.leash_knots.contains_key(&(0, fence_pos)));

        let w = reloaded.mobs.iter().find(|m| m.mob_type == 95).expect("Wolf");
        assert!(reloaded.mob_extra.get(&w.entity_id).is_some_and(|e| e.wolf_angry));

        let c = reloaded.mobs.iter().find(|m| m.mob_type == 50).expect("Creeper");
        let cex = reloaded.mob_extra.get(&c.entity_id).expect("Creeper extra");
        assert!(cex.creeper_charged && cex.creeper_ignited);
        assert_eq!(cex.creeper_max_fuse, 45);

        let z = reloaded.mobs.iter().find(|m| m.mob_type == 54).expect("Zombie");
        let zex = reloaded.mob_extra.get(&z.entity_id).expect("Zombie extra");
        assert!(zex.is_zombie_villager);
        assert_eq!(zex.conversion_ticks, 1200);
        assert_eq!(zex.equipment[0].as_ref().map(|s| s.item_id), Some(267));
        assert_eq!(zex.drop_chances, Some([1.0, 0.5, 0.25, 0.1, 0.0]));
        let spd = zex.effects.get(&1).expect("Zombie ActiveEffects Speed");
        assert_eq!(spd.amplifier, 1);
        assert_eq!(spd.duration, 500);
        assert!(!spd.show_particles);

        let pig = reloaded.mobs.iter().find(|m| m.mob_type == 90).expect("Pig");
        assert!(pig.saddled);
        let boat = reloaded
            .vehicles
            .iter()
            .find(|v| v.kind == VehicleKind::Boat)
            .expect("Boat");
        assert_eq!(boat.rider_mob_id, Some(pig.entity_id), "{mode}: Riding vehicle link");
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn wave6_s2_player_effects_health_boost_ender_items_and_stats_achievements_roundtrip() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp_dir = std::env::temp_dir().join(format!("valkyria_w6s2_player_{nanos}"));
    let _ = std::fs::remove_dir_all(&tmp_dir);

    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(0),
        online_players: AtomicUsize::new(0),
        max_players: AtomicUsize::new(usize::from(DEFAULT_MAX_PLAYERS)),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("W6S2Player".to_string()),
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
    let uuid_str = "00000000-0000-0000-0000-00000000cafe".to_string();
    let uuid_bytes = [0xCAu8; 16];

    // Session 1: join, set Health Boost (> 20 HP), effects, score, absorption, motion, abilities,
    // EnderItems, stats & achievements -> disconnect -> THEN save again on shutdown with 0 players!
    {
        let mut world = ServerWorld::new(
            IntegratedServerConfig {
                world_name: "W6S2Player".to_string(),
                seed: 6203,
                gamemode: 0,
                difficulty: 2,
                allow_cheats: true,
                view_distance: 2,
                superflat: true,
                paused: false,
            },
            Arc::new(SuperflatChunkProvider),
            Some(tmp_dir.clone()),
        );
        let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
        let mut next_eid = 1i32;
        let (tx, _rx) = mpsc::channel::<WriterCmd>();
        handle_server_event(
            ServerEvent::PlayerJoined {
                conn_id: 1,
                username: "Hero".to_string(),
                uuid_str: uuid_str.clone(),
                uuid_bytes,
                tx,
            },
            &mut world,
            &mut players,
            &mut next_eid,
            &shared,
            &lan_ctx,
        );

        // C16 ClientStatus(2) grants `achievement.openInventory`
        handle_client_status(1, 2, &mut world, &mut players);
        {
            let p = players.get_mut(&1).unwrap();
            assert_eq!(p.achievements.get("achievement.openInventory"), Some(&1));
            p.effects.insert(
                21,
                ActivePotionEffect {
                    amplifier: 1, // Health Boost II -> max_hp = 28.0!
                    duration: 1200,
                    ambient: true,
                    show_particles: false,
                },
            );
            p.effects.insert(10, ActivePotionEffect::new(0, 600));
            p.health = 28.0;
            p.score = 777;
            p.fall_distance = 4.25;
            p.air_ticks = 180;
            p.fire_ticks = 60;
            p.fly_speed = 0.08;
            p.walk_speed = 0.15;
            p.walk_cm = 4500;
            p.ticks_played = 1200;
            p.stats_mine_block.insert(1, 12);
            p.stats_use_item.insert(4, 5);
            p.stats_kill_entity.insert("Zombie".to_string(), 3);
            grant_achievement(p, "achievement.mineWood");
            let mut ec_sword = ItemStack::new(276, 1, 0);
            let mut disp = NbtCompound::new();
            disp.set_string("Name", "EnderBlade");
            let mut tag = NbtCompound::new();
            tag.set_compound("display", disp);
            ec_sword.nbt = Some(tag);
            p.ender_chest[3] = Some(ec_sword);
        }
        {
            let ex = world.player_extra.entry(1).or_default();
            ex.absorption_amount = 6.0;
            ex.vx = 0.15;
            ex.vy = -0.3;
            ex.vz = -0.2;
        }

        // Disconnect player (saves player_extra absorption & motion BEFORE removing it!)
        handle_server_event(
            ServerEvent::PlayerDisconnected { conn_id: 1 },
            &mut world,
            &mut players,
            &mut next_eid,
            &shared,
            &lan_ctx,
        );
        assert!(players.is_empty());

        // Simulate server shutdown saving `level.dat` AFTER disconnect (0 connected players):
        // MUST NOT wipe `level.dat:Data.Player.EnderItems`!
        save_world_state(&mut world, &players, None);
    }

    // Verify `level.dat:Data.Player.EnderItems` survived post-disconnect shutdown!
    {
        let file = std::fs::File::open(tmp_dir.join("level.dat")).expect("level.dat");
        let root = read_gzip_nbt(std::io::BufReader::new(file)).expect("level.dat NBT");
        let pcomp = root
            .get_compound("Data")
            .and_then(|d| d.get_compound("Player"))
            .expect("Data.Player");
        let ender = pcomp.get_list("EnderItems").expect("Data.Player.EnderItems");
        assert_eq!(ender.len(), 1, "Post-disconnect shutdown must NOT wipe Data.Player.EnderItems");
    }
    assert!(
        tmp_dir.join("stats").join(format!("{uuid_str}.json")).is_file(),
        "stats/<uuid>.json must be written on save"
    );

    // Session 2: reload world, rejoin player, verify full state + S1D/S20/S39/S37 packets!
    {
        let mut world = ServerWorld::new(
            IntegratedServerConfig {
                world_name: "W6S2Player".to_string(),
                seed: 6203,
                gamemode: 0,
                difficulty: 2,
                allow_cheats: true,
                view_distance: 2,
                superflat: true,
                paused: false,
            },
            Arc::new(SuperflatChunkProvider),
            Some(tmp_dir.clone()),
        );
        let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
        let mut next_eid = 1i32;
        let (tx, rx) = mpsc::channel::<WriterCmd>();
        handle_server_event(
            ServerEvent::PlayerJoined {
                conn_id: 2,
                username: "Hero".to_string(),
                uuid_str: uuid_str.clone(),
                uuid_bytes,
                tx,
            },
            &mut world,
            &mut players,
            &mut next_eid,
            &shared,
            &lan_ctx,
        );

        let p = players.get(&2).unwrap();
        assert!((p.health - 28.0).abs() < 1e-4, "Health Boost HP 28.0 must NOT be truncated to 20.0!");
        assert_eq!(p.score, 777);
        assert!((p.fall_distance - 4.25).abs() < 1e-4);
        assert_eq!(p.air_ticks, 180);
        assert_eq!(p.fire_ticks, 60);
        assert!((p.fly_speed - 0.08).abs() < 1e-5);
        assert!((p.walk_speed - 0.15).abs() < 1e-5);
        let hb = p.effects.get(&21).expect("Health Boost effect restored");
        assert_eq!(hb.amplifier, 1);
        assert_eq!(hb.duration, 1200);
        assert!(hb.ambient);
        assert!(!hb.show_particles);
        assert!(p.effects.contains_key(&10));
        assert_eq!(p.ender_chest[3].as_ref().map(|s| s.item_id), Some(276));

        let ex = world.player_extra.get(&2).expect("player_extra restored");
        assert!((ex.absorption_amount - 6.0).abs() < 1e-4);
        assert!((ex.vx - 0.15).abs() < 1e-6);
        assert!((ex.vy - (-0.3)).abs() < 1e-6);
        assert!((ex.vz - (-0.2)).abs() < 1e-6);

        let mut saw_effect_21 = false;
        let mut saw_effect_10 = false;
        let mut saw_max_hp = false;
        while let Ok(WriterCmd::Send(wp)) = rx.try_recv() {
            match ServerPacket::decode(wp.id, &wp.payload) {
                Ok(ServerPacket::EntityEffect { effect_id: 21, amplifier: 1, duration: 1200, .. }) => {
                    saw_effect_21 = true;
                }
                Ok(ServerPacket::EntityEffect { effect_id: 10, duration: 600, .. }) => {
                    saw_effect_10 = true;
                }
                Ok(ServerPacket::EntityProperties { .. }) => saw_max_hp = true,
                _ => {}
            }
        }
        assert!(saw_effect_21 && saw_effect_10, "Join must re-send S1D EntityEffect for loaded effects");
        assert!(saw_max_hp, "Join with Health Boost must send S20 maxHealth before health");

        // C16 ClientStatus(1) -> S37 with vanilla keys restored from stats/<uuid>.json!
        handle_client_status(2, 1, &mut world, &mut players);
        let mut stats_map: HashMap<String, i32> = HashMap::new();
        while let Ok(WriterCmd::Send(wp)) = rx.try_recv() {
            if let Ok(ServerPacket::Statistics(entries)) = ServerPacket::decode(wp.id, &wp.payload) {
                for (k, v) in entries {
                    stats_map.insert(k, v);
                }
            }
        }
        assert_eq!(stats_map.get("stat.mineBlock.1"), Some(&12));
        assert_eq!(stats_map.get("stat.useItem.4"), Some(&5));
        assert_eq!(stats_map.get("stat.killEntity.Zombie"), Some(&3));
        assert_eq!(stats_map.get("stat.walkOneCm"), Some(&4500));
        assert_eq!(stats_map.get("stat.playOneMinute"), Some(&1200));
        assert_eq!(stats_map.get("achievement.openInventory"), Some(&1));
        assert_eq!(stats_map.get("achievement.mineWood"), Some(&1));
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

fn storage_fixture(path: &std::path::Path) -> ServerWorld {
    ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            seed: 189,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        Some(path.to_path_buf()),
    )
}

#[test]
fn empty_drop_chunk_is_rewritten_after_blast_pickup_move_or_merge() {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    for action in ["blast", "pickup", "move", "merge"] {
        let path = std::env::temp_dir().join(format!("valkyria_drop_{action}_{nonce}"));
        std::fs::create_dir(&path).unwrap();
        let mut world = storage_fixture(&path);
        let mut players = HashMap::new();
        let mut eid = 100;
        let mut drop_at = |x: f64, world: &mut ServerWorld| {
            spawn_dropped_item_at_in_dim(
                0, x, 4.0, 8.5, ItemStack::new(265, 1, 0), 0, world, &players, &mut eid,
            );
            let d = world.dropped_items.last_mut().unwrap();
            d.vx = 0.0;
            d.vy = 0.0;
            d.vz = 0.0;
            d.entity_id
        };
        if action == "merge" {
            drop_at(15.95, &mut world);
        }
        let id = drop_at(16.35, &mut world);
        world.dropped_item_throwers.insert(id, "Thrower".into());
        save_world_state(&mut world, &players, None);
        let saved_drops = || {
            let (_, _, entities, _) = load_chunk_from_save_dir_in_dim(&path, 0, 1, 0).unwrap();
            entities.iter().filter(|e| e.get_string("id") == Some("Item")).count()
        };
        assert_eq!(saved_drops(), 1);
        assert!(world.dirty_chunks.is_empty());
        assert!(world.dirty_inhabited_chunks.is_empty());

        if action == "blast" {
            world.no_despawn_items.insert(id);
            trigger_explosion_in_dim(0, 16.5, 4.1, 8.5, 4.0, false, &mut world, &mut players, &mut eid);
            assert!(world.dropped_items.is_empty());
            assert!(!world.dropped_item_throwers.contains_key(&id));
            assert!(!world.no_despawn_items.contains(&id));
        } else {
            if action == "pickup" {
                let (p, _rx) = make_wave8_player(1, 11, "Collector", 0, 15.0, 4.0, 8.5);
                players.insert(1, p);
            }
            if action == "move" {
                world.dropped_items[0].vx = -0.75;
            }
            tick_dropped_items(&mut world, &mut players);
            if action == "pickup" {
                assert!(world.dropped_items.is_empty());
                assert!(players[&1].inventory.iter().flatten().any(|s| s.item_id == 265 && s.count == 1));
            } else {
                assert_eq!(world.dropped_items.len(), 1);
                assert!(world.dropped_items[0].x < 16.0);
                assert_eq!(world.dropped_items[0].stack.count, if action == "merge" { 2 } else { 1 });
            }
        }
        assert!(world.dirty_chunks.contains(&(0, 1, 0)), "{action}");
        save_world_state(&mut world, &HashMap::new(), None);
        assert_eq!(saved_drops(), 0, "stale item after {action}");
        std::fs::remove_dir_all(&path).unwrap();
    }
}

#[test]
fn explicit_normal_skeleton_type_survives_world_state_reload() {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("valkyria_skeleton_{nonce}"));
    std::fs::create_dir(&path).unwrap();
    let mut tag = NbtCompound::new();
    tag.set_string("id", "Skeleton");
    tag.set_byte("SkeletonType", 0);
    tag.set_list("Pos", vec![NbtTag::Double(4.5), NbtTag::Double(4.0), NbtTag::Double(4.5)]);
    let check = |world: &ServerWorld| {
        assert_eq!(world.mobs.len(), 1);
        let mob = &world.mobs[0];
        let extra = world.mob_extra.get(&mob.entity_id);
        assert!(extra.is_some_and(|e| e.skeleton_type_explicit && !e.is_wither_skeleton));
        assert_eq!(mob_hitbox_size_for_mob(mob.mob_type, false, extra), (0.6, 1.95));
    };
    {
        let mut world = storage_fixture(&path);
        world.import_mca_entities(0, 0, 0, &[tag]);
        check(&world);
        save_world_state(&mut world, &HashMap::new(), None);
    }
    let mut loaded = storage_fixture(&path);
    check(&loaded);
    let _ = loaded.get_or_generate_chunk(0, 0);
    check(&loaded);
    std::fs::remove_dir_all(&path).unwrap();
}
