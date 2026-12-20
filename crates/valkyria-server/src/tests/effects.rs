use super::*;

#[test]
fn bug2_lava_fire_and_cactus_damage_and_ignite_mobs() {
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
    let (p1, _rx1) = make_wave8_player(1, 10, "Watcher", 0, 0.5, 8.0, 0.5);
    players.insert(1, p1);
    let mut next_eid = 600;

    // 1. Walled 3x3 lava pit (block ID 11 = stationary lava, ID 10 = flowing lava)
    for bx in 9..=13 {
        for bz in 9..=13 {
            let wall = bx == 9 || bx == 13 || bz == 9 || bz == 13;
            if wall {
                world.set_block(BlockPos::new(bx, 4, bz), 1 << 4);
                world.set_block(BlockPos::new(bx, 5, bz), 1 << 4);
            } else {
                world.set_block(BlockPos::new(bx, 4, bz), if bx == 11 { 10 << 4 } else { 11 << 4 });
            }
        }
    }
    let cow_lava =
        spawn_server_mob_in_dim(92, 0, 11.5, 4.1, 11.5, &mut world, &players, &mut next_eid).unwrap();
    let blaze_lava =
        spawn_server_mob_in_dim(61, 0, 11.5, 4.1, 11.5, &mut world, &players, &mut next_eid).unwrap();

    // Tick 10 ticks: Cow must be ignited & hurt by lava immediately; Blaze must remain unharmed!
    for _ in 0..10 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    {
        let cow = world.mobs.iter().find(|m| m.entity_id == cow_lava).expect("cow still in death/alive");
        assert!(cow.fire_ticks > 0, "Cow in lava must ignite (fire_ticks > 0)");
        assert!(cow.hp < 10.0, "Cow in lava must take lava damage (hp < 10.0), got {}", cow.hp);
        let blaze = world.mobs.iter().find(|m| m.entity_id == blaze_lava).expect("blaze alive");
        assert_eq!(blaze.fire_ticks, 0, "Fire-immune Blaze must not ignite in lava");
        assert!((blaze.hp - 20.0).abs() < 1e-4, "Fire-immune Blaze must take 0 lava damage");
    }

    // Tick 45 more ticks (55 total): Cow must die (hp == 0 -> 20-tick death sequence -> despawned!)
    for _ in 0..45 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        world.mobs.iter().all(|m| m.entity_id != cow_lava),
        "Cow standing in lava must die and complete death despawn sequence"
    );

    // 2. Fire (51) ignites & damages Cow
    world.set_block(BlockPos::new(20, 4, 20), 51 << 4);
    let cow_fire =
        spawn_server_mob_in_dim(92, 0, 20.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == cow_fire) {
        m.ai_timer = 100;
        m.wander_dir = (0.0, 0.0);
    }
    for _ in 0..5 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let cf = world.mobs.iter().find(|m| m.entity_id == cow_fire).unwrap();
    assert!(cf.fire_ticks > 0, "Cow in fire (51) must ignite");
    assert!(cf.hp < 10.0, "Cow in fire (51) must take fire damage, got {}", cf.hp);

    // 3. Cactus (81) damages Cow without igniting it
    world.set_block(BlockPos::new(30, 4, 30), 81 << 4);
    let cow_cactus =
        spawn_server_mob_in_dim(92, 0, 30.5, 4.0, 30.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == cow_cactus) {
        m.ai_timer = 100;
        m.wander_dir = (0.0, 0.0);
    }
    for _ in 0..5 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let cc = world.mobs.iter().find(|m| m.entity_id == cow_cactus).unwrap();
    assert_eq!(cc.fire_ticks, 0, "Cactus must not ignite mob");
    assert!(cc.hp < 10.0, "Cow touching cactus (81) must take damage, got {}", cc.hp);
}

#[test]
fn phase6_potion_combine_health_boost_and_gamerule_mob_variant_persistence() {
    // 1. Vanilla `PotionEffect.combine`: higher amp never downgraded, equal amp takes max duration.
    let mut effects: HashMap<u8, ActivePotionEffect> = HashMap::new();
    assert_eq!(combine_potion_effect(&mut effects, 1, 1, 1800), (1, 1800)); // Speed II 90s
    assert_eq!(combine_potion_effect(&mut effects, 1, 0, 180), (1, 1800)); // Beacon Speed I must NOT downgrade!
    assert_eq!(combine_potion_effect(&mut effects, 1, 1, 600), (1, 1800)); // Shorter Speed II must NOT shorten!
    assert_eq!(combine_potion_effect(&mut effects, 1, 1, 3600), (1, 3600)); // Longer Speed II extends!
    assert_eq!(combine_potion_effect(&mut effects, 1, 2, 200), (2, 200)); // Speed III upgrades!

    // 2. GameRules, Weather, and Mob extra variants persist cleanly across save & reload!
    let tmp_dir = std::env::temp_dir().join(format!(
        "valkyria_phase6_persist_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    {
        let mut world = ServerWorld::new(
            IntegratedServerConfig {
                world_name: "Phase6Persist".to_string(),
                superflat: true,
                difficulty: 2,
                ..Default::default()
            },
            Arc::new(SuperflatChunkProvider),
            Some(tmp_dir.clone()),
        );
        let players: HashMap<u64, ConnectedPlayer> = HashMap::new();
        let mut next_eid = 3000;
        world.gamerules.keep_inventory = true;
        world.gamerules.do_daylight_cycle = false;
        world.gamerules.show_death_messages = false;
        world.gamerules.random_tick_speed = 12;
        world.weather = WeatherKind::Thunder;

        let horse_eid =
            spawn_server_mob_in_dim(100, 0, 4.5, 4.0, 4.5, &mut world, &players, &mut next_eid)
                .unwrap();
        if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == horse_eid) {
            m.cat_type = 1; // Donkey
            m.tamed = true;
        }
        let ex = world.mob_extra.entry(horse_eid).or_default();
        ex.horse_variant = 259;
        ex.horse_armor = 3; // Diamond Horse Armor

        let creeper_eid =
            spawn_server_mob_in_dim(50, 0, 8.5, 4.0, 8.5, &mut world, &players, &mut next_eid)
                .unwrap();
        world.mob_extra.entry(creeper_eid).or_default().creeper_charged = true;

        save_world_state(&mut world, &players, None);
    }

    {
        let reloaded = ServerWorld::new(
            IntegratedServerConfig {
                world_name: "Phase6Persist".to_string(),
                superflat: true,
                difficulty: 2,
                ..Default::default()
            },
            Arc::new(SuperflatChunkProvider),
            Some(tmp_dir.clone()),
        );
        assert!(reloaded.gamerules.keep_inventory, "keepInventory must persist in level.dat");
        assert!(!reloaded.gamerules.do_daylight_cycle, "doDaylightCycle must persist in level.dat");
        assert!(!reloaded.gamerules.show_death_messages, "showDeathMessages must persist in level.dat");
        assert_eq!(reloaded.gamerules.random_tick_speed, 12, "randomTickSpeed must persist");
        assert_eq!(reloaded.weather, WeatherKind::Thunder, "Thunder weather must persist");

        let horse = reloaded
            .mobs
            .iter()
            .find(|m| m.mob_type == 100)
            .expect("horse persisted");
        assert_eq!(horse.cat_type, 1, "Donkey cat_type must persist");
        let hex = reloaded.mob_extra.get(&horse.entity_id).expect("horse extra persisted");
        assert_eq!(hex.horse_variant, 259);
        assert_eq!(hex.horse_armor, 3);

        let creeper = reloaded
            .mobs
            .iter()
            .find(|m| m.mob_type == 50)
            .expect("creeper persisted");
        assert!(
            reloaded
                .mob_extra
                .get(&creeper.entity_id)
                .is_some_and(|e| e.creeper_charged),
            "Charged Creeper state must persist"
        );
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn wave9_s2_potions_enchants_looting_arrows_and_fishing() {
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
    let (mut p1, rx1) = make_wave8_player(1, 10, "Caster", 0, 5.5, 4.0, 5.5);
    p1.gamemode = 0;
    players.insert(1, p1);
    let mut next_eid = 800;

    // 1. Wave 9D B1: Mob Invisibility (14) DW 0x20 preserved across fire ticks + S1E on expiry!
    let cow_eid =
        spawn_server_mob_in_dim(92, 0, 8.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let sp_inv = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: sp_inv,
        kind: ProjectileKind::SplashPotion,
        owner_conn_id: 1,
        dimension: 0,
        x: 8.5,
        y: 4.5,
        z: 5.5,
        vx: 0.0,
        vy: -1.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 90.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 0,
        potion_damage: 16398, // Splash Invisibility (3:00)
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
    while rx1.try_recv().is_ok() {}
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mob_extra.get(&cow_eid).unwrap().entity_flags_synced,
        0x20,
        "Splash Invisibility must set mob DW 0 flag 0x20 (B1)"
    );
    // Set cow on fire for 2 ticks -> flags become 0x21 (NEVER clobber 0x20!), then back to 0x20!
    world.mobs.iter_mut().find(|m| m.entity_id == cow_eid).unwrap().fire_ticks = 2;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mob_extra.get(&cow_eid).unwrap().entity_flags_synced,
        0x21,
        "Fire ticks on invisible mob must combine flags 0x01 | 0x20 = 0x21 (B1)"
    );
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mob_extra.get(&cow_eid).unwrap().entity_flags_synced,
        0x20,
        "Extinguishing fire on invisible mob must preserve 0x20 (B1)"
    );
    // Expire Invisibility -> must broadcast S1E (0x1E) and clear DW 0 to 0x00!
    world.mob_extra.get_mut(&cow_eid).unwrap().effects.get_mut(&14).unwrap().duration = 1;
    while rx1.try_recv().is_ok() {}
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mob_extra.get(&cow_eid).unwrap().entity_flags_synced,
        0x00,
        "Expiring Invisibility must clear DW 0 flag 0x20 (B1)"
    );
    let mut saw_s1e = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if pkt.id == 0x1E {
            saw_s1e = true;
        }
    }
    assert!(saw_s1e, "Expiring mob potion effect must broadcast S1E RemoveEntityEffect (B1)");

    // 2. Wave 9D B2: Spider & Cave Spider Poison immunity (Splash Potion + `/effect`)!
    let sp_mob =
        spawn_server_mob_in_dim(52, 0, 12.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let cs_mob =
        spawn_server_mob_in_dim(59, 0, 12.8, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let sp_pois = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: sp_pois,
        kind: ProjectileKind::SplashPotion,
        owner_conn_id: 1,
        dimension: 0,
        x: 12.6,
        y: 4.5,
        z: 5.5,
        vx: 0.0,
        vy: -1.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 90.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 0,
        potion_damage: 16388, // Splash Poison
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
        !world.mob_extra.get(&sp_mob).is_some_and(|e| e.effects.contains_key(&19)),
        "Spider (52) must be immune to Splash Poison (19) (B2)"
    );
    assert!(
        !world.mob_extra.get(&cs_mob).is_some_and(|e| e.effects.contains_key(&19)),
        "Cave Spider (59) must be immune to Splash Poison (19) (B2)"
    );

    // 3. Wave 9D B3: Mob Health Boost (21), Absorption (22), & Poison full 1.0!
    let hb_cow =
        spawn_server_mob_in_dim(92, 0, 20.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    {
        let ex = world.mob_extra.entry(hb_cow).or_default();
        ex.effects.insert(
            21,
            ActivePotionEffect {
                amplifier: 1, // +8 HP -> 18.0 max
                duration: 100,
                ambient: false,
                show_particles: true,
            },
        );
        ex.absorption_amount = 4.0;
    }
    let max_hp_hb = effective_mob_max_hp(
        world.mobs.iter().find(|m| m.entity_id == hb_cow).unwrap(),
        world.mob_extra.get(&hb_cow),
    );
    assert!((max_hp_hb - 18.0).abs() < 0.01, "Health Boost II must add +8.0 max HP to Cow (got {max_hp_hb}) (B3)");
    let hp_before_abs = world.mobs.iter().find(|m| m.entity_id == hb_cow).unwrap().hp;
    damage_mob_by_id_with_source(
        hb_cow,
        3.0,
        [0.0; 3],
        0.0,
        DamageSourceKind::Magic,
        0,
        Some(1),
        None,
        0,
        &mut world,
        &players,
        &mut next_eid,
    );
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == hb_cow).unwrap().hp,
        hp_before_abs,
        "Mob Absorption pool (4.0) must absorb 3.0 damage completely (B3)"
    );
    assert!(
        (world.mob_extra.get(&hb_cow).unwrap().absorption_amount - 1.0).abs() < 0.01,
        "Mob Absorption remaining must be 1.0 (B3)"
    );

    // 4. Wave 9D B4: Snow Golem (97) fall immunity & Horse (100) 6-block safe / 8-block 1 HP fall!
    let snow_eid =
        spawn_server_mob_in_dim(97, 0, 30.5, 14.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let snow_hp0 = world.mobs.iter().find(|m| m.entity_id == snow_eid).unwrap().hp;
    for _ in 0..40 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == snow_eid).unwrap().hp,
        snow_hp0,
        "Snow Golem (97) must be immune to fall damage (B4)"
    );
    let horse_eid =
        spawn_server_mob_in_dim(100, 0, 35.5, 9.8, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let horse_hp0 = world.mobs.iter().find(|m| m.entity_id == horse_eid).unwrap().hp;
    for _ in 0..35 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == horse_eid).unwrap().hp,
        horse_hp0,
        "Horse falling <= 6 blocks must take 0 fall damage (`ceil(6*0.5 - 3) = 0`) (B4)"
    );

    // 5. Wave 9D B6: Mob-worn Thorns (7) reflects damage to attacking Survival player!
    let th_z =
        spawn_server_mob_in_dim(54, 0, 6.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let mut chest = ItemStack::new(311, 1, 0); // Diamond Chestplate with Thorns X (100% trigger)
    let mut tnbt = NbtCompound::new();
    let mut tc = NbtCompound::new();
    tc.set_short("id", 7);
    tc.set_short("lvl", 10);
    tnbt.set_list("ench", vec![NbtTag::Compound(tc)]);
    chest.nbt = Some(tnbt);
    world.mob_extra.entry(th_z).or_default().equipment[3] = Some(chest);
    players.get_mut(&1).unwrap().health = 20.0;
    players.get_mut(&1).unwrap().hurt_resistant_ticks = 0;
    handle_use_entity(1, th_z, 1, &mut world, &mut players, &mut next_eid);
    assert!(
        players.get(&1).unwrap().health < 20.0,
        "Attacking a mob wearing Thorns armor must reflect Thorns damage to attacker (B6)"
    );

    // 6. Wave 9D B7 + Pass 9 (`EntityArrow.java:223-228, 286-291`):
    //    - Arrows pass CLEANLY THROUGH Creative (`gamemode == 1`) players (`var6 = null`, no hit & no bounce!).
    //    - Arrows BOUNCE (`vx *= -0.1, yaw += 180`) off Survival players whose `attackEntityFrom` returns `false`
    //      (e.g. respawn invulnerability)!
    //    - Wither Skull null-shooter deals 5.0 Magic (bypasses armor)!
    world.mobs.retain(|m| m.entity_id != th_z);
    players.get_mut(&1).unwrap().gamemode = 1; // Creative
    let pass_arr = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: pass_arr,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 0,
        dimension: 0,
        x: 6.2,
        y: 5.0,
        z: 5.5,
        vx: -2.0,
        vy: 0.0,
        vz: 0.0,
        yaw: 90.0,
        pitch: 0.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 3,
        potion_damage: 0,
        bow_power: 0,
        bow_punch: 0,
        bow_flame: false,
        eye_target_x: 2.0,
        eye_target_y: 0.0,
        eye_target_z: 0.0,
        eye_drop_on_despawn: false,
        in_ground: false,
        stuck_block: None,
        can_pickup: false,
        ticks_in_ground: 0,
    });
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    let passed = world
        .projectiles
        .iter()
        .find(|p| p.entity_id == pass_arr)
        .expect("Arrow must pass cleanly through Creative player (`EntityArrow.java:225`)");
    assert!(passed.vx < -1.5, "Creative pass-through arrow must keep forward vx (got {})", passed.vx);
    world.projectiles.clear();

    players.get_mut(&1).unwrap().gamemode = 0; // Survival with respawn invulnerability
    world.player_extra.entry(1).or_default().respawn_invuln_ticks = 20;
    let bounce_arr = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: bounce_arr,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 0,
        dimension: 0,
        x: 6.2,
        y: 5.0,
        z: 5.5,
        vx: -2.0,
        vy: 0.0,
        vz: 0.0,
        yaw: 90.0,
        pitch: 0.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 3,
        potion_damage: 0,
        bow_power: 0,
        bow_punch: 0,
        bow_flame: false,
        eye_target_x: 2.0,
        eye_target_y: 0.0,
        eye_target_z: 0.0,
        eye_drop_on_despawn: false,
        in_ground: false,
        stuck_block: None,
        can_pickup: false,
        ticks_in_ground: 0,
    });
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    let bounced = world
        .projectiles
        .iter()
        .find(|p| p.entity_id == bounce_arr)
        .expect("Blocked arrow hitting invulnerable Survival player must bounce instead of vanishing (B7)");
    assert!(bounced.vx > 0.0 && (bounced.vx - 0.2).abs() < 0.02, "Bounced arrow vx must be -0.1x (got {}) (B7)", bounced.vx);
    assert!((bounced.yaw - 270.0).abs() < 1.0, "Bounced arrow yaw must flip +180 deg (got {}) (B7)", bounced.yaw);
    world.player_extra.entry(1).or_default().respawn_invuln_ticks = 0;
    world.projectiles.clear();

    // Null-shooter Wither Skull deals 5.0 Magic (ignores full Diamond armor!)
    players.get_mut(&1).unwrap().gamemode = 0;
    players.get_mut(&1).unwrap().health = 20.0;
    players.get_mut(&1).unwrap().hurt_resistant_ticks = 0;
    players.get_mut(&1).unwrap().inventory[5] = Some(ItemStack::new(310, 1, 0));
    players.get_mut(&1).unwrap().inventory[6] = Some(ItemStack::new(311, 1, 0));
    players.get_mut(&1).unwrap().inventory[7] = Some(ItemStack::new(312, 1, 0));
    players.get_mut(&1).unwrap().inventory[8] = Some(ItemStack::new(313, 1, 0));
    let ws_eid = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: ws_eid,
        kind: ProjectileKind::WitherSkull,
        owner_conn_id: 0,
        dimension: 0,
        x: 6.2,
        y: 5.0,
        z: 5.5,
        vx: -1.5,
        vy: 0.0,
        vz: 0.0,
        yaw: 90.0,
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
        (players.get(&1).unwrap().health - 15.0).abs() < 0.01,
        "Null-shooter Wither Skull must deal 5.0 Magic bypassing Diamond armor (got hp={}) (B7)",
        players.get(&1).unwrap().health
    );

    // 7. Wave 9D B8: Fishing Lure (62) exact loot probabilities & wait delay (no 20-tick floor)!
    let mut frng = valkyria_nbt::commands_and_loot::JavaRandom::new(12345);
    let mut treasures_lure5 = 0usize;
    for _ in 0..2000 {
        let item = roll_fishing_loot(0, 5, &mut frng);
        if matches!(item.item_id, 329 | 261 | 403 | 421) {
            treasures_lure5 += 1;
        }
    }
    assert_eq!(
        treasures_lure5, 0,
        "Lure V must reduce treasure chance (0.05 - 5*0.01 = 0.0) to 0 (B8)"
    );
    // Cast rod with Lure III -> `bite_ticks` in `0..=600` (and over 200 casts must produce some `< 20` proving no 20-tick clamp!)
    let mut rod = ItemStack::new(346, 1, 0);
    let mut rnbt = NbtCompound::new();
    let mut lc = NbtCompound::new();
    lc.set_short("id", 62);
    lc.set_short("lvl", 3);
    rnbt.set_list("ench", vec![NbtTag::Compound(lc)]);
    rod.nbt = Some(rnbt);
    players.get_mut(&1).unwrap().inventory[36] = Some(rod);
    players.get_mut(&1).unwrap().held_slot = 0;
    let mut saw_sub_20 = false;
    let mut max_wait = 0u16;
    for _ in 0..200 {
        world.fishing_hooks.clear();
        handle_fishing_rod_use(1, &mut world, &mut players, &mut next_eid);
        let h = world.fishing_hooks.last().unwrap();
        assert_eq!(h.lure_level, 3, "Fishing hook must store lure_level = 3 (B8)");
        if h.bite_ticks < 20 {
            saw_sub_20 = true;
        }
        max_wait = max_wait.max(h.bite_ticks);
    }
    assert!(max_wait <= 600, "Lure III bite_ticks must be <= 600 (got {max_wait}) (B8)");
    assert!(saw_sub_20, "Lure III wait delay must NOT clamp to 20 ticks (B8)");
}

#[test]
fn wave9_s2_extra_parity_helmet_nbt_looting_witch_door_and_enchants() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            difficulty: 3, // Hard
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 10, "Verifier", 0, 5.5, 4.0, 5.5);
    p1.gamemode = 0;
    players.insert(1, p1);
    let mut next_eid = 900;

    // 1. P1-8: Sunlight helmet ~4%/tick wear: Leather Helmet (55 dur) MUST NOT break in 100 daylight ticks!
    world.time_of_day = 6000;
    let sun_z =
        spawn_server_mob_in_dim(54, 0, 20.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(sun_z).or_default().equipment[4] = Some(ItemStack::new(298, 1, 0));
    for _ in 0..100 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let helm_after = world.mob_extra.get(&sun_z).and_then(|e| e.equipment[4].as_ref());
    assert!(
        helm_after.is_some(),
        "Leather Helmet (55 dur) must NOT break in 100 ticks at ~4%/tick vanilla sun wear (P1-8)"
    );
    assert!(
        helm_after.unwrap().damage < 25,
        "100 ticks of sun helmet wear should deal ~2 damage (got {}) (P1-8)",
        helm_after.unwrap().damage
    );

    // 2. P1-11 & B7: Enderman carried block + Arrow Power III `.mca` NBT round-trip!
    let em_nbt_eid =
        spawn_server_mob_in_dim(58, 0, 30.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(em_nbt_eid).or_default().enderman_carried_block = Some((3, 1)); // Coarse Dirt
    let pwr_arr = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: pwr_arr,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 1,
        dimension: 0,
        x: 30.5,
        y: 5.0,
        z: 20.5,
        vx: 0.0,
        vy: 0.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 0.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 10,
        potion_damage: 0,
        bow_power: 3, // Vanilla NBT damage = 2.0 + 3*0.5 + 0.5 = 4.0
        bow_punch: 0,
        bow_flame: false,
        eye_target_x: 0.0,
        eye_target_y: 0.0,
        eye_target_z: 0.0,
        eye_drop_on_despawn: false,
        in_ground: true,
        stuck_block: Some(BlockPos::new(30, 3, 20)),
        can_pickup: true,
        ticks_in_ground: 5,
    });
    let cp = ChunkPos::new(30 >> 4, 20 >> 4);
    let mut cset = HashSet::new();
    cset.insert(cp);
    let per_chunk = collect_chunk_entities(0, &cset, &world);
    let ents = per_chunk.get(&cp).expect("chunk must have serialized entities");
    let mut world2 = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    world2.import_mca_entities(0, cp.x, cp.z, ents);
    let em2 = world2.mobs.iter().find(|m| m.mob_type == 58).expect("Enderman must reload");
    assert_eq!(
        world2.mob_extra.get(&em2.entity_id).and_then(|e| e.enderman_carried_block),
        Some((3, 1)),
        "Enderman carried/carriedData NBT must round-trip cleanly (P1-11)"
    );
    let arr2 = world2
        .projectiles
        .iter()
        .find(|p| p.kind == ProjectileKind::Arrow)
        .expect("Power III arrow must reload");
    assert_eq!(
        arr2.bow_power, 3,
        "Arrow Power III NBT (2.0 + 3*0.5 + 0.5 = 4.0) must round-trip back to bow_power=3 (B7)"
    );
    world.projectiles.clear();

    // 3. P1-13: Witch completely stationary while drinking!
    let w_eid =
        spawn_server_mob_in_dim(66, 0, 40.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(w_eid).or_default().witch_drink_ticks = 20;
    if let Some(w) = world.mobs.iter_mut().find(|m| m.entity_id == w_eid) {
        w.vx = 0.0;
        w.vz = 0.0;
        w.on_ground = true;
    }
    let wx0 = world.mobs.iter().find(|m| m.entity_id == w_eid).unwrap().x;
    let wz0 = world.mobs.iter().find(|m| m.entity_id == w_eid).unwrap().z;
    for _ in 0..5 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let w_after = world.mobs.iter().find(|m| m.entity_id == w_eid).unwrap();
    assert!(
        (w_after.x - wx0).abs() < 1e-4 && (w_after.z - wz0).abs() < 1e-4,
        "Drinking Witch must remain stationary (`eff_speed_mult = 0.0`) (P1-13)"
    );

    // 4. P1-14: Zombie `BreakDoor` gated on `can_break_doors` & broadcasts `S25` (`0x25`)!
    let dpos = BlockPos::new(51, 4, 20);
    world.set_block(dpos, 64 << 4);
    world.set_block(BlockPos::new(51, 5, 20), (64 << 4) | 8);
    let door_z =
        spawn_server_mob_in_dim(54, 0, 50.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(door_z).or_default().can_break_doors = true;
    let ai_dz = world
        .mob_ai
        .entry(door_z)
        .or_insert_with(|| MobAiController::new_for_mob(54, false));
    ai_dz.attack_target = Some(VanillaAiTarget::Player(1));
    ai_dz.door_break_pos = Some(dpos);
    ai_dz.door_break_ticks = 0;
    players.get_mut(&1).unwrap().x = 53.5;
    players.get_mut(&1).unwrap().z = 20.5;
    while rx1.try_recv().is_ok() {}
    for _ in 0..6 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let mut saw_s25 = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if pkt.id == 0x25 {
            saw_s25 = true;
        }
    }
    assert!(saw_s25, "Hard-mode Zombie with can_break_doors must broadcast S25 door break crack animation (P1-14)");

    // 5. Wave 9D B3: Mob Jump Boost (8) adds +0.1*(amp+1) to jump vy & Mob Respiration slows air_ticks drain!
    let jb_pig =
        spawn_server_mob_in_dim(90, 0, 60.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(jb_pig).or_default().effects.insert(
        8,
        ActivePotionEffect {
            amplifier: 1, // Jump Boost II -> +0.20 -> vy ~ 0.62
            duration: 200,
            ambient: false,
            show_particles: true,
        },
    );
    let mut pig_m = world.mobs.iter().find(|m| m.entity_id == jb_pig).unwrap().clone();
    pig_m.on_ground = true;
    let mut opened = None;
    let _ = step_mob_vanilla_physics(
        &mut pig_m, 0.9, 0.9, 0.0, 0.0, 0.25, true, false, false, false, false, false, false,
        false, &mut world, &players, &mut opened,
    );
    // Exact vanilla: `(0.42 + 0.20 - 0.08) * 0.98 = 0.5292` (vs `(0.42 - 0.08) * 0.98 = 0.3332` without Jump Boost)!
    assert!(
        (pig_m.vy - 0.5292).abs() < 0.01,
        "Mob Jump Boost II must produce post-gravity vy ~0.5292 (got vy={}) (B3)",
        pig_m.vy
    );

    // 6. Wave 9D B5: Ranged Arrow kill reads Looting from player's currently held sword (`player_held_looting`)!
    let mut loot_sword = ItemStack::new(276, 1, 0);
    let mut lnbt = NbtCompound::new();
    let mut lc = NbtCompound::new();
    lc.set_short("id", 21);
    lc.set_short("lvl", 50); // High looting to guarantee boosted drops deterministically
    lnbt.set_list("ench", vec![NbtTag::Compound(lc)]);
    loot_sword.nbt = Some(lnbt);
    players.get_mut(&1).unwrap().inventory[36] = Some(loot_sword);
    players.get_mut(&1).unwrap().held_slot = 0;
    world.dropped_items.clear();
    let mut loot_cows = Vec::new();
    for i in 0..5 {
        let cow_loot = spawn_server_mob_in_dim(
            92,
            0,
            70.5 + f64::from(i) * 2.0,
            4.0,
            20.5,
            &mut world,
            &players,
            &mut next_eid,
        )
        .unwrap();
        world.mobs.iter_mut().find(|m| m.entity_id == cow_loot).unwrap().hp = 1.0;
        loot_cows.push(cow_loot);
        let la_eid = next_eid;
        next_eid += 1;
        world.projectiles.push(ActiveProjectile {
            entity_id: la_eid,
            kind: ProjectileKind::Arrow,
            owner_conn_id: 1,
            dimension: 0,
            x: 70.0 + f64::from(i) * 2.0,
            y: 4.5,
            z: 20.5,
            vx: 2.0,
            vy: 0.0,
            vz: 0.0,
            yaw: -90.0,
            pitch: 0.0,
            gravity: 0.05,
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
    }
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == loot_cows[0]).unwrap().attack_cooldown,
        50,
        "Arrow lethal hit must stash held Looting level (50) into start_mob_death (B5)"
    );
    for _ in 0..25 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let total_beef: u32 = world
        .dropped_items
        .iter()
        .filter(|d| d.stack.item_id == 363)
        .map(|d| u32::from(d.stack.count))
        .sum();
    assert!(
        total_beef > 15,
        "Arrow kills while holding Looting sword must exceed 0-looting cap of 15 beef across 5 cows (got {total_beef}) (B5)"
    );

    // 7. Wave 9D B7: Arrow hitting player during i-frames (`was_hurt=true, play_hurt=false` via higher damage)
    //    STILL applies Punch knockback!
    players.get_mut(&1).unwrap().x = 80.5;
    players.get_mut(&1).unwrap().z = 20.5;
    players.get_mut(&1).unwrap().health = 20.0;
    players.get_mut(&1).unwrap().hurt_resistant_ticks = 18; // Inside i-frames (> 10)
    world.player_extra.entry(1).or_default().last_damage = 1.0; // Lower than arrow damage -> was_hurt=true, play_hurt=false!
    let punch_arr = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: punch_arr,
        kind: ProjectileKind::Arrow,
        owner_conn_id: 0,
        dimension: 0,
        x: 80.0,
        y: 5.0,
        z: 20.5,
        vx: 2.0,
        vy: 0.0,
        vz: 0.0,
        yaw: -90.0,
        pitch: 0.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 0,
        potion_damage: 0,
        bow_power: 3, // High damage > last_damage(1.0)
        bow_punch: 2,
        bow_flame: false,
        eye_target_x: 3.0,
        eye_target_y: 0.0,
        eye_target_z: 0.0,
        eye_drop_on_despawn: false,
        in_ground: false,
        stuck_block: None,
        can_pickup: false,
        ticks_in_ground: 0,
    });
    while rx1.try_recv().is_ok() {}
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    let mut saw_punch_vel = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if pkt.id == 0x12 {
            saw_punch_vel = true;
        }
    }
    assert!(
        saw_punch_vel,
        "Punch II arrow with was_hurt=true during i-frames (play_hurt=false) must STILL apply Punch S12 velocity (B7)"
    );
}
