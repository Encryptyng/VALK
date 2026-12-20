use super::*;

#[test]
fn wave3_p1_combat_s0b_4_5_pvp_kb_mob_kb_resistance_and_snowball_iframes() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 305,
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
    let (mut p1, rx1) = make_wave8_player(1, 100, "Attacker", 0, 5.5, 5.0, 5.5);
    p1.gamemode = 0;
    p1.yaw = 0.0; // Facing +Z
    p1.on_ground = false;
    p1.fall_distance = 1.0; // Qualifies for crit!
    p1.is_sprinting = true;
    // Sharpness V + Knockback I Diamond Sword (276)
    let mut sword = ItemStack::new(276, 1, 0);
    let mut ench_sharp = NbtCompound::new();
    ench_sharp.set_short("id", 16);
    ench_sharp.set_short("lvl", 5);
    let mut ench_kb = NbtCompound::new();
    ench_kb.set_short("id", 19);
    ench_kb.set_short("lvl", 1);
    let mut snbt = NbtCompound::new();
    snbt.set_list("ench", vec![NbtTag::Compound(ench_sharp), NbtTag::Compound(ench_kb)]);
    sword.nbt = Some(snbt);
    p1.inventory[36] = Some(sword);

    let (mut p2, rx2) = make_wave8_player(2, 101, "Victim", 0, 5.5, 4.0, 7.5);
    p2.gamemode = 0;
    players.insert(1, p1);
    players.insert(2, p2);
    world.player_extra.entry(2).or_default().vx = 0.4;
    world.player_extra.entry(2).or_default().vy = 0.42;
    world.player_extra.entry(2).or_default().vz = 0.0;
    let mut next_eid = 900i32;

    // 1. PvP crit + Sharpness hit -> emits S0B(4) + S0B(5), NO S2A crit particle, and exact vanilla KB!
    handle_use_entity(1, 101, 1, &mut world, &mut players, &mut next_eid);
    let mut saw_pvp_anim4 = false;
    let mut saw_pvp_anim5 = false;
    let mut saw_pvp_s2a_crit = false;
    let mut pvp_vel: Option<(i16, i16, i16)> = None;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        match ServerPacket::decode(wp.id, &wp.payload) {
            Ok(ServerPacket::EntityAnimation { entity_id: 101, animation: 4 }) => saw_pvp_anim4 = true,
            Ok(ServerPacket::EntityAnimation { entity_id: 101, animation: 5 }) => saw_pvp_anim5 = true,
            Ok(ServerPacket::Particles { particle_id: 9, .. }) => saw_pvp_s2a_crit = true,
            Ok(ServerPacket::EntityVelocity { entity_id: 101, .. }) => {
                panic!("immediate S12 for a PvP hit must go to the victim only");
            }
            _ => {}
        }
    }
    assert!(saw_pvp_anim4, "PvP crit must emit S0B(4)");
    assert!(saw_pvp_anim5, "PvP Sharpness hit must emit S0B(5)");
    assert!(!saw_pvp_s2a_crit, "PvP crit must use S0B(4), not S2A(9)");
    // Victim existing vx=0.4 -> halved 0.2; base_ky = min(0.42*0.5 + 0.4, 0.4000000059604645) + 0.1 = 0.5000000059604645 -> 4000
    // base_kz = 0.4 + sprint+KB1 (level=2 -> 2*0.5 = 1.0) = 1.4 -> 11200
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::EntityVelocity { entity_id: 101, vx, vy, vz }) =
            ServerPacket::decode(wp.id, &wp.payload)
        {
            assert!(pvp_vel.replace((vx, vy, vz)).is_none(), "duplicate PvP S12");
        }
    }
    let (kvx, kvy, kvz) = pvp_vel.expect("PvP knockback S12");
    assert!((kvx - 1600).abs() <= 2, "Halved victim vx=0.2 expected 1600, got {kvx}");
    assert!((kvy - 4000).abs() <= 2, "Capped base Y + 0.1 sprint expected 4000, got {kvy}");
    assert!((kvz - 11200).abs() <= 2, "Base 0.4 + KB/sprint 1.0 expected 11200, got {kvz}");

    // 2. PvE crit + Sharpness on Iron Golem (kb_resistance = 1.0):
    // S0B(4) + S0B(5), sprint flag immediately cleared via S1C, and extra KB applies OUTSIDE knockBack() resistance!
    let ig_eid = spawn_server_mob_in_dim(99, 0, 5.5, 4.0, 7.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let p1 = players.get_mut(&1).unwrap();
        p1.is_sprinting = true;
        p1.on_ground = false;
        p1.fall_distance = 1.0;
    }
    world.player_extra.entry(1).or_default().synced_flags = 0x08;
    while rx1.try_recv().is_ok() {}
    while rx2.try_recv().is_ok() {}
    handle_use_entity(1, ig_eid, 1, &mut world, &mut players, &mut next_eid);
    let mut saw_pve_anim4 = false;
    let mut saw_pve_anim5 = false;
    let mut saw_sprint_clear_s1c = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        match ServerPacket::decode(wp.id, &wp.payload) {
            Ok(ServerPacket::EntityAnimation { entity_id, animation: 4 }) if entity_id == ig_eid => saw_pve_anim4 = true,
            Ok(ServerPacket::EntityAnimation { entity_id, animation: 5 }) if entity_id == ig_eid => saw_pve_anim5 = true,
            _ => {}
        }
    }
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::EntityMetadata { entity_id: 100, entries }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && entries.iter().any(|e| {
                e.index == 0 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(b) if (b & 0x08) == 0)
            })
        {
            saw_sprint_clear_s1c = true;
        }
    }
    assert!(saw_pve_anim4, "PvE crit must emit S0B(4)");
    assert!(saw_pve_anim5, "PvE Sharpness hit must emit S0B(5)");
    assert!(saw_sprint_clear_s1c, "PvE sprint attack must immediately sync cleared sprint flag via S1C");
    let ig = world.mobs.iter().find(|m| m.entity_id == ig_eid).unwrap();
    assert!(
        ig.vz > 0.8 && (ig.vy - 0.1).abs() < 0.01,
        "Sprint/KB addVelocity must bypass Iron Golem 1.0 knockBack resistance, got vx={}, vy={}, vz={}",
        ig.vx,
        ig.vy,
        ig.vz
    );

    // 3. C07(5) release must sync cleared 0x10 using-item flag immediately!
    players.get_mut(&1).unwrap().item_use_start_tick = Some(world.world_age);
    world.player_extra.entry(1).or_default().synced_flags = 0x10;
    while rx2.try_recv().is_ok() {}
    handle_player_digging(1, 5, BlockPos::new(0, 0, 0), &mut world, &mut players, &mut next_eid);
    let mut saw_use_clear_s1c = false;
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::EntityMetadata { entity_id: 100, entries }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && entries.iter().any(|e| {
                e.index == 0 && matches!(e.value, valkyria_protocol::EntityMetadataValue::Byte(b) if (b & 0x10) == 0)
            })
        {
            saw_use_clear_s1c = true;
        }
    }
    assert!(saw_use_clear_s1c, "C07(5) release must immediately broadcast cleared 0x10 flag via S1C");

    // 4. A snowball collides but EntityPlayer rejects zero damage even at 10 ticks.
    players.get_mut(&2).unwrap().hurt_resistant_ticks = 10;
    while rx2.try_recv().is_ok() {}
    let sb_eid = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: sb_eid,
        kind: ProjectileKind::Snowball,
        owner_conn_id: 1,
        dimension: 0,
        x: 5.5,
        y: 4.8,
        z: 6.75,
        vx: 0.0,
        vy: 0.0,
        vz: 1.0,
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
    let mut sb_vel_y: Option<i16> = None;
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::EntityVelocity { entity_id: 101, vy, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
        {
            sb_vel_y = Some(vy);
        }
    }
    assert!(world.projectiles.iter().all(|proj| proj.entity_id != sb_eid));
    assert_eq!(sb_vel_y, None, "A rejected zero-damage hit must not knock a player back");
    assert_eq!(players[&2].hurt_resistant_ticks, 10);
}

#[test]
fn pass2_vanilla_server_combat_los_nonmob_and_kb_parity() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 189,
            superflat: true,
            gamemode: 0,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let (mut attacker, rx_a) = make_wave8_player(1, 100, "Attacker", 0, 0.5, 4.0, 0.5);
    attacker.inventory[36] = Some(ItemStack::new(276, 1, 0)); // Diamond Sword
    let (victim, rx_v) = make_wave8_player(2, 101, "Victim", 0, 4.5, 4.0, 0.5);
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    players.insert(1, attacker);
    players.insert(2, victim);
    let mut next_eid = 500;

    // 1. Solid opaque stone wall at x=2, y=4..6 blocks LOS for attack at distance 4.0 (>= 3.0)!
    for y in 4..=6 {
        world.set_block_in_dim(0, BlockPos::new(2, y, 0), 1 << 4);
    }
    handle_use_entity(1, 101, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&2].health, 20.0,
        "Attack at 4.0 blocks through solid opaque wall must be rejected (max 3.0 without LOS)"
    );

    // Removing wall restores LOS -> attack at 4.0 blocks (< 6.0) succeeds,
    // sends S19(2) to victim and broadcasts game.player.hurt S29 to nearby players (attacker)!
    for y in 4..=6 {
        world.set_block_in_dim(0, BlockPos::new(2, y, 0), 0);
    }
    while rx_a.try_recv().is_ok() {}
    while rx_v.try_recv().is_ok() {}
    handle_use_entity(1, 101, 1, &mut world, &mut players, &mut next_eid);
    assert!(
        players[&2].health < 20.0,
        "Attack at 4.0 blocks with clear LOS must land"
    );
    let mut saw_hurt_sound = false;
    while let Ok(WriterCmd::Send(wp)) = rx_a.try_recv() {
        if let Ok(ServerPacket::SoundEffect { sound_name, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && sound_name == "game.player.hurt"
        {
            saw_hurt_sound = true;
        }
    }
    let mut saw_hurt_status = false;
    while let Ok(WriterCmd::Send(wp)) = rx_v.try_recv() {
        if let Ok(ServerPacket::EntityStatus { entity_id: 101, status: 2 }) =
            ServerPacket::decode(wp.id, &wp.payload)
        {
            saw_hurt_status = true;
        }
    }
    assert!(saw_hurt_sound, "Non-lethal player hurt must broadcast game.player.hurt S29 to nearby players");
    assert!(saw_hurt_status, "Non-lethal player hurt must send S19(2) to victim");

    // 2. Dead or Spectator attacker must NOT break EnderCrystal / ArmorStand!
    let crystal_eid = next_eid;
    next_eid += 1;
    world.ender_crystals.push(EnderCrystal {
        entity_id: crystal_eid,
        dimension: 0,
        x: 1.5,
        y: 4.0,
        z: 0.5,
    });
    players.get_mut(&1).unwrap().is_dead = true;
    handle_use_entity(1, crystal_eid, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.ender_crystals.len(),
        1,
        "Dead player must NOT detonate EnderCrystal"
    );
    players.get_mut(&1).unwrap().is_dead = false;
    players.get_mut(&1).unwrap().gamemode = 3; // Spectator
    handle_use_entity(1, crystal_eid, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.ender_crystals.len(),
        1,
        "Spectator must NOT detonate EnderCrystal"
    );

    // 3. Anvil falling-block damage applies 25% helmet reduction & damages helmet (`EntityLivingBase.java:628-631`)!
    let v = players.get_mut(&2).unwrap();
    v.health = 20.0;
    v.hurt_resistant_ticks = 0;
    v.inventory[5] = Some(ItemStack::new(306, 1, 0)); // Iron Helmet (slot 5)
    let _ = damage_player(
        2,
        10.0,
        DamageSourceKind::Melee,
        "was squashed by a falling anvil",
        false,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    let v_after = &players[&2];
    assert!(
        v_after.inventory[5].as_ref().is_some_and(|h| h.damage > 0),
        "Anvil damage must wear helmet durability"
    );
    // 10.0 * 0.75 = 7.5 raw -> 2 armor points (Iron Helmet) reduces by 8% -> 6.9 damage -> health = 13.1
    assert!(
        (v_after.health - 13.1).abs() < 0.05,
        "Anvil helmet 25% reduction expected health ~13.1, got {}",
        v_after.health
    );
}

#[test]
fn pass5_entity_living_player_hurt_single_sleep_dismount_fall_dust_and_eat_cadence() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 189,
            superflat: true,
            gamemode: 0,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let (mut p1, rx1) = make_wave8_player(1, 100, "Player1", 0, 2.5, 4.0, 2.5);
    p1.fire_ticks = -20;
    let (p2, rx2) = make_wave8_player(2, 101, "Player2", 0, 4.5, 4.0, 2.5);
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    players.insert(1, p1);
    players.insert(2, p2);
    let mut next_eid = 500;

    // 1. Non-lethal damage_player must broadcast `game.player.hurt` ONCE (never twice!) to nearby player
    while rx2.try_recv().is_ok() {}
    let _ = damage_player(
        1,
        2.0,
        DamageSourceKind::Melee,
        "was slain",
        false,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    let mut hurt_count = 0usize;
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::SoundEffect { sound_name, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && sound_name == "game.player.hurt"
        {
            hurt_count += 1;
        }
    }
    assert_eq!(
        hurt_count, 1,
        "Non-lethal damage must broadcast game.player.hurt exactly ONCE, got {hurt_count}"
    );

    // 2. Sleeping player has eye_height == 0.2, never suffocates in wall (`EntityPlayer.java:1221`),
    //    and wake_player_from_bed teleports to safe exit (`EntityPlayer.java:1174-1180`)!
    let bed_head = BlockPos::new(6, 4, 6);
    let bed_foot = BlockPos::new(6, 4, 5);
    world.set_block_in_dim(0, bed_foot, 26 << 4);
    world.set_block_in_dim(0, bed_head, (26 << 4) | 8 | 4); // head + occupied
    // Place solid stone above bed head to verify sleeping skips suffocation!
    world.set_block_in_dim(0, BlockPos::new(6, 5, 6), 1 << 4);
    {
        let p = players.get_mut(&1).unwrap();
        p.sleeping = true;
        p.sleep_bed_pos = Some(bed_head);
        p.x = 6.5;
        p.y = 4.6875;
        p.z = 6.9;
        p.health = 20.0;
        p.hurt_resistant_ticks = 0;
        assert!((p.eye_height() - 0.2).abs() < 1e-6);
    }
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].health, 20.0,
        "Sleeping player must NEVER take suffocation damage"
    );
    while rx1.try_recv().is_ok() {}
    wake_player_from_bed(1, &mut world, &mut players);
    assert!(!players[&1].sleeping);
    assert_eq!(
        world.get_block_in_dim(0, bed_head) & 4,
        0,
        "wake_player_from_bed must clear OCCUPIED bit"
    );
    let mut saw_wake_s08 = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::PlayerPosLook { .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
        {
            saw_wake_s08 = true;
        }
    }
    assert!(saw_wake_s08, "wake_player_from_bed must send S08 safe exit position");

    // 3. High fall (> 3.0) broadcasts S2A BLOCK_DUST (38) (`EntityLivingBase.java:154-168`)
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 2.5;
        p.y = 10.0;
        p.z = 2.5;
        p.on_ground = false;
        p.fall_distance = 6.0;
        p.hurt_resistant_ticks = 0;
    }
    while rx1.try_recv().is_ok() {}
    update_player_move(1, Some((2.5, 4.0, 2.5)), None, true, &mut world, &mut players, &mut next_eid);
    let mut saw_block_dust = false;
    while let Ok(WriterCmd::Send(wp)) = rx1.try_recv() {
        if let Ok(ServerPacket::Particles { particle_id: 38, count, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && count > 0
        {
            saw_block_dust = true;
        }
    }
    assert!(saw_block_dust, "Landing after fall > 3.0 must emit S2A BLOCK_DUST (38)");

    // 4. Underwater living mount forces dismount (`EntityLivingBase.java:220-222`)
    let pig_eid =
        spawn_server_mob(90, 10.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    if let Some(pig) = world.mobs.iter_mut().find(|m| m.entity_id == pig_eid) {
        pig.saddled = true;
        pig.rider_conn_id = Some(1);
    }
    world.set_block_in_dim(0, BlockPos::new(10, 4, 10), 9 << 4);
    world.set_block_in_dim(0, BlockPos::new(10, 5, 10), 9 << 4);
    {
        let p = players.get_mut(&1).unwrap();
        p.riding_entity_id = Some(pig_eid);
        p.x = 10.5;
        p.y = 4.0;
        p.z = 10.5;
    }
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].riding_entity_id, None,
        "Eyes submerged in water while riding living mount (Pig) must force dismount"
    );

    // 5. Eating sound cadence (`EntityPlayer.java:191-193`): silent at elapsed=4 (rem=28), sounds at elapsed=8 (rem=24)!
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 2.5;
        p.y = 4.0;
        p.z = 2.5;
        p.held_slot = 0;
        p.inventory[36] = Some(ItemStack::new(260, 4, 0)); // Apple
        p.item_use_start_tick = Some(100);
    }
    world.world_age = 104; // elapsed = 4, rem = 28 (> 25 -> silent!)
    while rx2.try_recv().is_ok() {}
    tick_player_item_use(&mut world, &mut players, &mut next_eid);
    let mut saw_early_eat = false;
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::SoundEffect { sound_name, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && sound_name == "random.eat"
        {
            saw_early_eat = true;
        }
    }
    assert!(!saw_early_eat, "Eating must be silent during first 7 ticks (rem > 25)");

    world.world_age = 108; // elapsed = 8, rem = 24 (<= 25 && % 4 == 0 -> sound!)
    tick_player_item_use(&mut world, &mut players, &mut next_eid);
    let mut saw_valid_eat = false;
    while let Ok(WriterCmd::Send(wp)) = rx2.try_recv() {
        if let Ok(ServerPacket::SoundEffect { sound_name, .. }) =
            ServerPacket::decode(wp.id, &wp.payload)
            && sound_name == "random.eat"
        {
            saw_valid_eat = true;
        }
    }
    assert!(saw_valid_eat, "Eating must emit random.eat at rem == 24 (elapsed == 8)");
}

#[test]
fn pass13_combat_potions_enchants_and_world_1to1() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (p1, rx) = make_wave8_player(1, 100, "Steve", 0, 10.5, 10.0, 10.5);
    players.insert(1, p1);
    let mut next_eid = 200;

    for x in 0..=40 {
        for z in 0..=40 {
            world.set_block(BlockPos::new(x, 9, z), 1 << 4);
        }
    }

    // 1. `EntityLivingBase.java:628-631`: Falling Anvil onto a helmeted player applies `0.75x`
    //    damage ONCE (not `0.5625x` twice) and wears the helmet ONCE (exact range `[4*dmg, 6*dmg]`)!
    {
        let p = players.get_mut(&1).unwrap();
        p.health = 20.0;
        p.gamemode = 0;
        // Diamond Helmet (310, 3 armor points = 12% reduction, max_d = 363)
        p.inventory[5] = Some(ItemStack::new(310, 1, 0));
    }
    world.falling_blocks.push(ActiveFallingBlock {
        entity_id: next_eid,
        dimension: 0,
        block_id: 145,
        meta: 0,
        x: 10.5,
        y: 10.1,
        z: 10.5,
        vx: 0.0,
        vy: -0.5,
        vz: 0.0,
        fall_distance: 6.0, // lands with fall_dist=6.1 -> ceil(5.1)*2 = 12.0 raw -> 0.75x = 9.0 -> 3 armor (12%) = 7.92
        fall_time: 10,
    });
    next_eid += 1;
    tick_falling_blocks(&mut world, &mut players, &mut next_eid);
    let hp_after_anvil = players[&1].health;
    // Single 0.75x + 3 armor points (12%): 20.0 - 7.92 = 12.08 (double 0.75x would have been 20.0 - 5.94 = 14.06!)
    assert!(
        (hp_after_anvil - 12.08).abs() < 0.05,
        "Falling anvil must apply 0.75x helmet reduction ONCE (expected ~12.08 HP, got {hp_after_anvil})"
    );
    let helm_wear = players[&1].inventory[5].as_ref().map(|h| h.damage).unwrap_or(999);
    assert!(
        (48..=72).contains(&helm_wear),
        "Falling anvil (raw dmg=12.0) must wear helmet ONCE by [48..72] (got {helm_wear})"
    );

    // 2. `CommandEffect.java:78-81` + `PotionEffect.combine`: `/effect` must NOT downgrade Speed II -> Speed I
    //    or shorten duration or overwrite higher Absorption!
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(0),
        world_time: AtomicI64::new(0),
        online_players: AtomicUsize::new(1),
        max_players: AtomicUsize::new(usize::from(DEFAULT_MAX_PLAYERS)),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Pass13".to_string()),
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
    players.get_mut(&1).unwrap().effects.clear();
    handle_chat_message(1, "/effect Steve 1 60 1", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(players[&1].effects[&1].amplifier, 1);
    assert_eq!(players[&1].effects[&1].duration, 1200);
    // Applying weaker Speed I for 10s must preserve Speed II (1200t)
    handle_chat_message(1, "/effect Steve 1 10 0", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(players[&1].effects[&1].amplifier, 1, "/effect must combine, not downgrade Speed II -> I");
    assert_eq!(players[&1].effects[&1].duration, 1200, "/effect must combine, not shorten duration");
    // Absorption IV (16.0) followed by Absorption I must keep amplifier=3 & 16.0 absorption
    handle_chat_message(1, "/effect Steve 22 60 3", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!((world.player_extra[&1].absorption_amount - 16.0).abs() < 1e-4);
    handle_chat_message(1, "/effect Steve 22 10 0", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(players[&1].effects[&22].amplifier, 3);
    assert!(
        (world.player_extra[&1].absorption_amount - 16.0).abs() < 1e-4,
        "/effect Absorption I must not shrink active Absorption IV hearts"
    );

    // 3. `PotionEffect.java:46-55` + `TileEntityBeacon`: ambient flag flips `true -> false` when
    //    non-ambient combines onto Beacon ambient, and Beacon NEVER flips `false -> true`!
    let mut effs = HashMap::new();
    let beacon_eff = combine_potion_effect_ex(&mut effs, 1, 1, 180, true, true);
    assert!(beacon_eff.ambient && beacon_eff.show_particles);
    // Non-ambient weaker Speed I (100t) flips `ambient` to `false` AND updates `show_particles = false`!
    let merged = combine_potion_effect_ex(&mut effs, 1, 0, 100, false, false);
    assert_eq!(merged.amplifier, 1);
    assert_eq!(merged.duration, 180);
    assert!(!merged.ambient, "Non-ambient effect combining onto Beacon ambient must clear ambient");
    assert!(!merged.show_particles, "PotionEffect.combine must always update showParticles");
    // Subsequent Beacon refresh (`ambient = true`, longer 240t) must NOT turn `ambient` back to `true`!
    let after_beacon = combine_potion_effect_ex(&mut effs, 1, 1, 240, true, true);
    assert!(!after_beacon.ambient, "Beacon ambient refresh must NOT overwrite non-ambient=false");
    assert_eq!(after_beacon.duration, 240);
    assert!(after_beacon.show_particles);

    // 4. EntityPotion constructs a fresh timed effect with default display flags.
    players.get_mut(&1).unwrap().effects.clear();
    let sp_eid = next_eid;
    next_eid += 1;
    world.projectile_custom_potions.insert(
        sp_eid,
        vec![valkyria_nbt::combat_and_enchants::CustomPotionEffect {
            id: 1,
            amplifier: 0,
            duration_ticks: 400,
            ambient: true,
            show_particles: false,
        }],
    );
    let proj = ActiveProjectile {
        entity_id: sp_eid,
        kind: ProjectileKind::SplashPotion,
        owner_conn_id: 1,
        dimension: 0,
        x: 10.5,
        y: 10.5,
        z: 10.5,
        vx: 0.0,
        vy: 0.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 0.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 0,
        potion_damage: 16384,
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
    trigger_splash_potion_impact(
        &proj,
        BlockPos::new(10, 10, 10),
        10.5,
        10.5,
        10.5,
        Some(1),
        None,
        None,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    let sp_eff = players[&1].effects.get(&1).expect("Splash custom potion applied");
    assert_eq!((sp_eff.amplifier, sp_eff.duration), (0, 400));
    assert!(!sp_eff.ambient);
    assert!(sp_eff.show_particles);

    // 5. `Potion.isReady` (`Potion.java:149-165`): Java 32-bit `>>` wraps amplifier `& 31` (`amp=32` == `amp=0`: interval 50)!
    {
        let p = players.get_mut(&1).unwrap();
        p.effects.clear();
        p.health = 10.0;
        p.food = 10; // disable natural regen
        p.effects.insert(10, ActivePotionEffect::new(32, 49)); // 49 % 50 != 0 -> must NOT heal!
    }
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert!(
        (players[&1].health - 10.0).abs() < 1e-4,
        "Regen amp=32 wraps & 31 to interval=50; duration=49 must NOT tick regen (hp={})",
        players[&1].health
    );
    players.get_mut(&1).unwrap().effects.insert(10, ActivePotionEffect::new(32, 50)); // 50 % 50 == 0 -> heals +1!
    tick_player_vitals(&mut world, &mut players, &mut next_eid);
    assert!(
        (players[&1].health - 11.0).abs() < 1e-4,
        "Regen amp=32 at duration=50 must heal +1.0 HP (hp={})",
        players[&1].health
    );

    // 6. `EnchantmentHelper.java:181-187, 213-215`: Aqua Affinity on boots (slot 8) speeds underwater digging!
    {
        let p = players.get_mut(&1).unwrap();
        p.inventory[5] = None;
        let mut boots = ItemStack::new(313, 1, 0); // Diamond Boots with Aqua Affinity I (ench id 6)
        let mut tag = valkyria_nbt::NbtCompound::new();
        let mut ench = valkyria_nbt::NbtCompound::new();
        ench.set_short("id", 6);
        ench.set_short("lvl", 1);
        tag.set_list("ench", vec![valkyria_nbt::NbtTag::Compound(ench)]);
        boots.nbt = Some(tag);
        p.inventory[8] = Some(boots);
        p.inventory[36] = Some(ItemStack::new(278, 1, 0)); // Diamond Pickaxe
        p.held_slot = 0;
        p.on_ground = true;
        p.effects.clear();
        p.effects.insert(3, ActivePotionEffect::new(1, 200)); // Haste II
    }
    // Put player head underwater at (10, 11, 10) and verify Aqua Affinity on boots works!
    world.set_block(BlockPos::new(10, 11, 10), 9 << 4);
    let insta_pos = BlockPos::new(11, 10, 10);
    world.set_block(insta_pos, 4 << 4); // Cobblestone (hardness 2.0): with Diamond Pick + Haste II + AquaAffinity on ground underwater = 8*1.4/2/30 < 1, test Netherrack (87, hardness 0.4): without AA underwater = 8*1.4/0.4/30/5 = 0.187 < 1; WITH AA = 0.933 -> with Efficiency II (+5): (8+5)*1.4/0.4/30 = 1.51 >= 1, without AA = 0.30 < 1!
    world.set_block(insta_pos, 87 << 4); // Netherrack
    {
        let mut pick = ItemStack::new(278, 1, 0);
        let mut tag = valkyria_nbt::NbtCompound::new();
        let mut ench = valkyria_nbt::NbtCompound::new();
        ench.set_short("id", 32); // Efficiency II
        ench.set_short("lvl", 2);
        tag.set_list("ench", vec![valkyria_nbt::NbtTag::Compound(ench)]);
        pick.nbt = Some(tag);
        players.get_mut(&1).unwrap().inventory[36] = Some(pick);
    }
    handle_player_digging(1, 0, insta_pos, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.get_block(insta_pos),
        block_states::AIR,
        "Aqua Affinity on boots (slot 8) must enable full-speed underwater insta-mining (`EnchantmentHelper.java:213`)"
    );
    world.set_block(BlockPos::new(10, 11, 10), block_states::AIR);

    // 7. `EnchantmentThorns.java:38-53`: `apply_player_thorns` must damage ONLY armor slots (never held item),
    //    and play `"random.break"` when a Thorns armor piece breaks!
    while rx.try_recv().is_ok() {}
    {
        let p = players.get_mut(&1).unwrap();
        p.gamemode = 0;
        for si in 5..=8 {
            p.inventory[si] = None;
        }
        // Nearly-broken Leather Chestplate (299, max_d=80, damage=80) with Thorns III
        let mut chest = ItemStack::new(299, 1, 80);
        let mut ctag = valkyria_nbt::NbtCompound::new();
        let mut cench = valkyria_nbt::NbtCompound::new();
        cench.set_short("id", 7);
        cench.set_short("lvl", 3);
        ctag.set_list("ench", vec![valkyria_nbt::NbtTag::Compound(cench)]);
        chest.nbt = Some(ctag);
        p.inventory[6] = Some(chest);
        // Held Diamond Sword with Thorns III (damage=0) — must NEVER be worn by player Thorns!
        let mut sword = ItemStack::new(276, 1, 0);
        let mut stag = valkyria_nbt::NbtCompound::new();
        let mut sench = valkyria_nbt::NbtCompound::new();
        sench.set_short("id", 7);
        sench.set_short("lvl", 3);
        stag.set_list("ench", vec![valkyria_nbt::NbtTag::Compound(sench)]);
        sword.nbt = Some(stag);
        p.inventory[36] = Some(sword);
        p.held_slot = 0;
    }
    let att_mob = spawn_server_mob_in_dim(54, 0, 10.5, 10.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    apply_player_thorns(1, Some(att_mob), None, &mut world, &mut players, &mut next_eid);
    assert!(
        players[&1].inventory[6].is_none(),
        "Nearly-broken Thorns chestplate must break on Thorns trigger/miss"
    );
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.damage),
        Some(0),
        "Held item with Thorns must NOT be worn by `apply_player_thorns` (`EntityPlayer.getInventory()` = armor only)"
    );
    let mut saw_break_sound = false;
    while let Ok(WriterCmd::Send(pkt)) = rx.try_recv() {
        if pkt.id == 0x29
            && pkt
                .payload
                .windows(b"random.break".len())
                .any(|w| w == b"random.break")
        {
            saw_break_sound = true;
        }
    }
    assert!(
        saw_break_sound,
        "Breaking Thorns armor must emit `random.break` sound (`EntityLivingBase.renderBrokenItemStack`)"
    );

    // 8. `World.canBlockBePlaced` (`World.java:2043-2045`): Anvil (145) can be placed replacing `Material.circuits` (Torch 50)!
    let torch_pos = BlockPos::new(15, 10, 10);
    world.set_block(torch_pos, (50 << 4) | 5); // Floor Torch
    {
        let p = players.get_mut(&1).unwrap();
        p.x = 15.5;
        p.y = 10.0;
        p.z = 13.5;
        p.inventory[36] = Some(ItemStack::new(145, 1, 0)); // Anvil
        p.held_slot = 0;
    }
    // Click top face of stone at (15, 9, 10) -> target is (15, 10, 10) which holds a Torch (`Material.circuits`)!
    handle_block_placement(
        1,
        BlockPos::new(15, 9, 10),
        1,
        None,
        8,
        16,
        8,
        &mut world,
        &mut players,
        &mut next_eid,
    );
    assert_eq!(
        world.get_block(torch_pos) >> 4,
        145,
        "Anvil (145) must be allowed to replace Material.circuits Torch (`World.java:2043-2045`)"
    );
}

fn protected_piece(id: i16, damage: i16, enchantment: i16, level: i16) -> ItemStack {
    let mut piece = ItemStack::new(id, 1, damage);
    let mut effect = NbtCompound::new();
    effect.set_short("id", enchantment);
    effect.set_short("lvl", level);
    let mut tag = NbtCompound::new();
    tag.set_list("ench", vec![NbtTag::Compound(effect)]);
    piece.nbt = Some(tag);
    piece
}

fn defend_once(
    armor: [Option<ItemStack>; 4],
    health: f32,
    incoming: f32,
    reason: &str,
) -> ConnectedPlayer {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 189,
            gamemode: 0,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    world.gamerules.keep_inventory = true;
    world.rng = valkyria_nbt::commands_and_loot::JavaRandom::new(189);
    let (mut p, _rx) = make_wave8_player(1, 100, "Defender", 0, 5.5, 4.0, 7.5);
    p.health = health;
    p.inventory[5..=8].clone_from_slice(&armor);
    let mut players = HashMap::from([(1, p)]);
    let mut eid = 200;
    assert!(damage_player(
        1,
        incoming,
        DamageSourceKind::Melee,
        reason,
        false,
        &mut world,
        &mut players,
        &mut eid,
    ));
    players.remove(&1).unwrap()
}

#[test]
fn defense_broken_protection_loses_enchantment_but_keeps_base_armor() {
    // At 8 raw damage a helmet loses two durability. A surviving piece at
    // exactly max damage keeps Protection I. A broken one does not.
    for (damage, broken) in [(361, false), (362, true), (363, true)] {
        let gear = [Some(protected_piece(310, damage, 0, 1)), None, None, None];
        let p = defend_once(gear, 7.0, 8.0, "was slain");
        assert_eq!(p.is_dead, broken);
        assert_eq!(p.inventory[5].is_none(), broken);
        if broken {
            assert_eq!(p.stats_break_item.get(&310), Some(&1));
            assert_eq!(p.stats_general.get("stat.damageTaken"), Some(&70));
        } else {
            assert_eq!(p.inventory[5].as_ref().unwrap().damage, 363);
            assert!((p.health - 0.2416).abs() < 0.00001);
        }
    }
}

#[test]
fn defense_anvil_breaks_helmet_before_normal_wear() {
    for damage in [0, 363] {
        let mut gear = std::array::from_fn(|i| Some(ItemStack::new(310 + i as i16, 1, 0)));
        gear[0].as_mut().unwrap().damage = damage;
        let p = defend_once(gear, 2.0, 12.0, "was squashed by a falling anvil");
        assert!(!p.is_dead);
        assert!((p.health - 0.2).abs() < 0.00001);
        assert_eq!(p.inventory[5].is_none(), damage == 363);
        for slot in 6..=8 {
            assert_eq!(p.inventory[slot].as_ref().unwrap().damage, 2);
        }
    }
}

#[test]
fn defense_seeded_unbreaking_and_protection_draws() {
    let unbreaking = [Some(protected_piece(310, 0, 34, 2)), None, None, None];
    let p = defend_once(unbreaking, 20.0, 8.0, "was slain");
    assert_eq!(p.inventory[5].as_ref().unwrap().damage, 1);

    let protection = std::array::from_fn(|i| Some(protected_piece(310 + i as i16, 0, 0, 4)));
    let p = defend_once(protection, 20.0, 10.0, "was slain");
    assert!((p.health - 18.8).abs() < 0.00001);
    assert_eq!(p.stats_general.get("stat.damageTaken"), Some(&12));
}

#[test]
fn sword_attributes_wait_for_c03_and_packet_motion_does_not_inflate_knockback() {
    for (before, after, update, hp) in [(346, 276, false, 19.0), (276, 346, false, 12.0),
                                        (346, 276, true, 12.0), (276, 346, true, 19.0)] {
        let mut world = ServerWorld::new(
            IntegratedServerConfig { superflat: true, gamemode: 0, ..Default::default() },
            Arc::new(SuperflatChunkProvider), None,
        );
        let (mut a, _ra) = make_wave8_player(1, 100, "A", 0, 5.5, 4., 5.5);
        let (b, rb) = make_wave8_player(2, 101, "B", 0, 5.5, 4., 7.25);
        a.inventory[36] = Some(ItemStack::new(before, 1, 0));
        a.inventory[37] = Some(ItemStack::new(after, 1, 0));
        let mut players = HashMap::from([(1, a),(2, b)]);
        let mut next = 900;
        update_player_move(1, None, None, true, &mut world, &mut players, &mut next);
        select_player_hotbar(1, 1, &mut world, &mut players);
        if update {
            update_player_move(1, None, None, true, &mut world, &mut players, &mut next);
        }
        update_player_move(2, Some((5.5, 4., 7.5)), None, true, &mut world, &mut players, &mut next);
        handle_use_entity(1, 101, 1, &mut world, &mut players, &mut next);
        assert_eq!(players[&2].health, hp);
        let impulses: Vec<_> = rb.try_iter().filter_map(|msg| {
            let WriterCmd::Send(pkt) = msg else { return None };
            match ServerPacket::decode(pkt.id, &pkt.payload).ok()? {
                ServerPacket::EntityVelocity { entity_id: 101, vx, vy, vz } => Some((vx,vy,vz)),
                _ => None,
            }
        }).collect();
        assert_eq!(impulses, [(0, 2886, 3200)]);
    }
}

#[test]
fn swapping_inventory_stack_ends_use_before_the_next_meal_tick() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig { superflat: true, gamemode: 0, ..Default::default() },
        Arc::new(SuperflatChunkProvider), None,
    );
    let (mut player, _rx) = make_wave8_player(1, 100, "A", 0, 5.5, 4., 5.5);
    player.inventory[36] = Some(ItemStack::new(276, 1, 0));
    player.inventory[9] = Some(ItemStack::new(322, 1, 0));
    world.world_age = 100;
    player.item_use_start_tick = Some(68);
    let mut players = HashMap::from([(1, player)]);
    let mut next = 900;
    handle_click_window(1, 0, 9, 0, 1, 2, &mut world, &mut players, &mut next);
    assert_eq!(players[&1].held_item().unwrap().item_id, 322);
    assert!(players[&1].item_use_start_tick.is_none());
    tick_player_item_use(&mut world, &mut players, &mut next);
    assert_eq!(players[&1].held_item().unwrap().item_id, 322);
    assert!(!players[&1].effects.contains_key(&22));
    players.get_mut(&1).unwrap().item_use_start_tick = Some(world.world_age);
    handle_click_window(1, 0, 9, 0, 2, 2, &mut world, &mut players, &mut next);
    assert_eq!(players[&1].held_item().unwrap().item_id, 276);
    assert!(players[&1].item_use_start_tick.is_none());
}

#[test]
fn jump_packet_impulse_and_pvp_velocity_after_stationary_ticks() {
    // Measured via C03/C04/C0B/C02 against the local Java server. The first
    // position before a standing update behaves differently from later jumps.
    let mut world = ServerWorld::new(
        IntegratedServerConfig { superflat: true, gamemode: 0, ..Default::default() },
        Arc::new(SuperflatChunkProvider), None,
    );
    let mut next = 900;
    for kind in ["jump", "next", "rise", "flat"] {
        for standing in [0, 1, 2, 5] {
            for sprint in [false, true] {
                for boost in 0..=2u8 {
                    for yaw in [0.0, 90.0] {
                        world.player_extra.clear();
                        let (a, _ra) = make_wave8_player(1, 100, "A", 0, 8.5, 4., 8.5);
                        let (mut b, rb) = make_wave8_player(2, 101, "B", 0, 10.5, 4., 8.5);
                        b.yaw = yaw;
                        if boost > 0 {
                            b.effects.insert(8, ActivePotionEffect::new(boost - 1, 200));
                        }
                        let mut ps = HashMap::from([(1, a), (2, b)]);
                        for _ in 0..standing {
                            update_player_move(2, None, None, true, &mut world, &mut ps, &mut next);
                        }
                        ps.get_mut(&2).unwrap().is_sprinting = sprint;
                        let jump = f64::from(0.42_f32) + f64::from(f32::from(boost) * 0.1);
                        let dy = match kind { "flat" => 0., "rise" => 0.01, _ => jump };
                        update_player_move(2, Some((10.5, 4. + dy, 8.5)), None, kind == "flat", &mut world, &mut ps, &mut next);
                        if kind == "next" {
                            update_player_move(2, Some((10.5, 4. + dy + 0.32, 8.5)), None, false, &mut world, &mut ps, &mut next);
                        }
                        let upward = standing > 0 && kind != "flat";
                        let expected_y = match (upward, kind == "next") {
                            (true, false) => jump,
                            (true, true) => (jump - 0.08) * f64::from(0.98_f32),
                            (false, true) => -0.1552320045166016,
                            (false, false) => -0.0784000015258789,
                        };
                        let extra = &world.player_extra[&2];
                        assert!((extra.vy - expected_y).abs() < 1e-10);
                        let initial = (extra.vx, extra.vy, extra.vz);
                        handle_use_entity(1, 101, 1, &mut world, &mut ps, &mut next);
                        let impulse = rb.try_iter().find_map(|msg| {
                            let WriterCmd::Send(pkt) = msg else { return None };
                            match ServerPacket::decode(pkt.id, &pkt.payload).ok()? {
                                ServerPacket::EntityVelocity { entity_id: 101, vx, vy, vz } => Some((vx,vy,vz)),
                                _ => None,
                            }
                        });
                        let horizontal = if !upward || !sprint { 0 } else if kind == "next" { 728 } else { 800 };
                        let vertical = if upward { 3200 } else if kind == "next" { 2579 } else { 2886 };
                        let expected = if yaw == 0.0 { (3200,vertical,horizontal) } else { (3200-horizontal,vertical,0) };
                        assert_eq!(impulse, Some(expected), "{kind} {standing} {sprint} {boost} {yaw}");
                        let extra = &world.player_extra[&2];
                        assert_eq!((extra.vx, extra.vy, extra.vz), initial);
                        assert_eq!(ps[&2].health, 19.0);
                    }
                }
            }
        }
    }
}

#[test]
fn server_motion_follows_the_whole_player_box_at_edges_walls_and_ceilings() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig { superflat: true, gamemode: 0, ..Default::default() },
        Arc::new(SuperflatChunkProvider), None,
    );
    for x in 7..10 {
        world.set_block(BlockPos::new(x,7,8), 1 << 4);
    }
    let mut next = 900;
    // The last 0.01 block of support still clips the motion of the body.
    for x in [9.5, 9.95, 10.05, 10.2, 10.29] {
        for standing in [0, 1, 2, 5, 12, 30, 60] {
            for sprint in [false, true] {
                for jump in [false, true] {
                    world.player_extra.clear();
                    let (a, _ra) = make_wave8_player(1, 100, "A", 0, x-2., 8., 8.5);
                    let (b, rb) = make_wave8_player(2, 101, "B", 0, x, 8., 8.5);
                    let mut ps = HashMap::from([(1, a), (2, b)]);
                    for _ in 0..standing {
                        update_player_move(2, None, None, true, &mut world, &mut ps, &mut next);
                    }
                    ps.get_mut(&2).unwrap().is_sprinting = sprint;
                    let dy = if jump { f64::from(0.42_f32) } else { 0. };
                    update_player_move(2, Some((x,8.+dy,8.5)), None, !jump, &mut world, &mut ps, &mut next);
                    handle_use_entity(1, 101, 1, &mut world, &mut ps, &mut next);
                    let launched = standing > 0 && jump;
                    let impulse = rb.try_iter().find_map(|msg| {
                        let WriterCmd::Send(pkt) = msg else { return None };
                        match ServerPacket::decode(pkt.id, &pkt.payload).ok()? {
                            ServerPacket::EntityVelocity { entity_id: 101, vx, vy, vz } => Some((vx,vy,vz)),
                            _ => None,
                        }
                    });
                    assert_eq!(impulse, Some((3200, if launched {3200} else {2886},
                        if launched && sprint {800} else {0})), "x={x} standing={standing} jump={jump}");
                }
            }
        }
    }

    for obstacle in ["open", "wall", "ceiling"] {
        let wall = obstacle == "wall";
        let ceiling = obstacle == "ceiling";
        for y in 4..=6 {
            world.set_block(BlockPos::new(10,y,9), if wall {16} else {0});
        }
        world.set_block(BlockPos::new(10,6,8), if ceiling {16} else {0});
        for standing in [1,5] {
            for sprint in [false,true] {
                for boost in [0u8,2] {
                    for second in [false,true] {
                        world.player_extra.clear();
                        let z = if wall { 8.65 } else { 8.5 };
                        let (mut b, _rb) = make_wave8_player(2, 101, "B", 0, 10.5, 4., z);
                        if boost > 0 {
                            b.effects.insert(8, ActivePotionEffect::new(boost - 1, 200));
                        }
                        let mut ps = HashMap::from([(2,b)]);
                        for _ in 0..standing {
                            update_player_move(2, None, None, true, &mut world, &mut ps, &mut next);
                        }
                        ps.get_mut(&2).unwrap().is_sprinting = sprint;
                        let jump = f64::from(0.42_f32) + f64::from(f32::from(boost) * 0.1);
                        let y = if ceiling { 4.2 } else { 4. + jump };
                        update_player_move(2, Some((10.5,y,z)), None, false, &mut world, &mut ps, &mut next);
                        if second {
                            let next_y = if ceiling { y } else { y + 0.32 };
                            update_player_move(2, Some((10.5,next_y,z)), None, false, &mut world, &mut ps, &mut next);
                        }
                        let expected_y = match (second, ceiling) {
                            (false, _) => jump,
                            (true, false) => (jump-0.08)*f64::from(0.98_f32),
                            (true, true) => -0.0784000015258789,
                        };
                        let expected_z = match (sprint, second, wall) {
                            (false, _, _) | (true, true, true) => 0.,
                            (true, true, false) => 0.18200000795722016,
                            _ => f64::from(0.2_f32),
                        };
                        let extra = &world.player_extra[&2];
                        assert!((extra.vy - expected_y).abs() < 1e-10, "{obstacle} vertical {}",extra.vy);
                        assert!((extra.vz - expected_z).abs() < 1e-10, "{obstacle} horizontal {}",extra.vz);
                    }
                }
            }
        }
    }
}
