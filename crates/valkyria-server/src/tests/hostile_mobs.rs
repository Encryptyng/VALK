use super::*;

#[test]
fn wave9_s2_ghast_return_to_sender_silverfish_spider_and_jockey() {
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
    let (mut p1, rx1) = make_wave8_player(1, 10, "Sender", 0, 5.5, 4.0, 5.5);
    p1.yaw = -90.0; // Facing +X
    p1.pitch = 0.0;
    players.insert(1, p1);
    let mut next_eid = 500;

    // 1. P0-1: Deflected Ghast Large Fireball kills Ghast (1000.0) & grants `achievement.ghast`!
    let ghast_eid =
        spawn_server_mob_in_dim(56, 0, 12.5, 8.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let fb_eid = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: fb_eid,
        kind: ProjectileKind::Fireball,
        owner_conn_id: 1, // Deflected by player 1
        dimension: 0,
        x: 11.2,
        y: 9.0,
        z: 5.5,
        vx: 1.5,
        vy: 0.0,
        vz: 0.0,
        yaw: -90.0,
        pitch: 0.0,
        gravity: 0.0,
        drag: 1.0,
        age_ticks: 0,
        potion_damage: 0,
        bow_power: 1, // Large Fireball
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
    // The segment [11.2, 12.7] stays inside the expanded ghast bounds
    // [10.2, 14.8]. AxisAlignedBB.calculateIntercept requires a face crossing.
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    let fireball = world.projectiles.iter_mut().find(|p| p.entity_id == fb_eid).unwrap();
    assert!((fireball.x - 12.7).abs() < 1e-6);
    assert_eq!(world.mobs.iter().find(|m| m.entity_id == ghast_eid).unwrap().hp, 10.0);
    // Re-enter from the west and check the actual hit and achievement.
    fireball.x = 9.9;
    tick_projectiles(&mut world, &mut players, &mut next_eid);
    let ghast_hp = world
        .mobs
        .iter()
        .find(|m| m.entity_id == ghast_eid)
        .map(|m| m.hp)
        .unwrap_or(0.0);
    assert!(
        ghast_hp <= 0.0,
        "Deflected Large Fireball must deal 1000.0 instant-kill to Ghast (got hp={ghast_hp}) (P0-1)"
    );
    assert!(
        players
            .get(&1)
            .unwrap()
            .achievements
            .contains_key("achievement.ghast"),
        "Deflected Large Fireball hitting Ghast must grant achievement.ghast (P0-1)"
    );

    // P0-1: Snowball deflects incoming Ghast Large Fireball!
    let fb2_eid = next_eid;
    next_eid += 1;
    let sb_eid = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: fb2_eid,
        kind: ProjectileKind::Fireball,
        owner_conn_id: 0,
        dimension: 0,
        x: 20.0,
        y: 6.0,
        z: 5.5,
        vx: -0.5,
        vy: 0.0,
        vz: 0.0,
        yaw: 90.0,
        pitch: 0.0,
        gravity: 0.0,
        drag: 1.0,
        age_ticks: 0,
        potion_damage: 0,
        bow_power: 1,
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
    world.projectiles.push(ActiveProjectile {
        entity_id: sb_eid,
        kind: ProjectileKind::Snowball,
        owner_conn_id: 1,
        dimension: 0,
        x: 19.0, // Cross the fireball's west face at 19.2.
        y: 6.0,
        z: 5.5,
        vx: 1.2,
        vy: 0.0,
        vz: 0.0,
        yaw: -90.0,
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
    let deflected_fb = world.projectiles.iter().find(|p| p.entity_id == fb2_eid).unwrap();
    assert_eq!(deflected_fb.owner_conn_id, 1, "Player Snowball must take ownership of Large Fireball (P0-1)");
    assert!(deflected_fb.vx > 0.5, "Player Snowball must reflect Large Fireball along look vector (+X) (P0-1)");
    world.projectiles.clear();

    // P0-1: `FireProjectile` damages Blaze (61) unless Blaze has Fire Resistance (12), while `OnFire` is still blocked!
    let blaze_eid =
        spawn_server_mob_in_dim(61, 0, 30.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    assert!(
        !damage_mob_by_id_with_source(
            blaze_eid,
            5.0,
            [0.0; 3],
            0.0,
            DamageSourceKind::OnFire,
            0,
            Some(1),
            None,
            0,
            &mut world,
            &players,
            &mut next_eid,
        ),
        "Blaze innate fire immunity must still block OnFire"
    );
    assert!(
        damage_mob_by_id_with_source(
            blaze_eid,
            6.0,
            [0.0; 3],
            0.0,
            DamageSourceKind::FireProjectile,
            0,
            Some(1),
            None,
            0,
            &mut world,
            &players,
            &mut next_eid,
        ),
        "FireProjectile must damage fire-immune Blaze without Fire Resistance potion (P0-1)"
    );
    world.mob_extra.entry(blaze_eid).or_default().effects.insert(
        12,
        ActivePotionEffect {
            amplifier: 0,
            duration: 200,
            ambient: false,
            show_particles: true,
        },
    );
    world.mobs.iter_mut().find(|m| m.entity_id == blaze_eid).unwrap().hurt_ticks = 0;
    assert!(
        !damage_mob_by_id_with_source(
            blaze_eid,
            6.0,
            [0.0; 3],
            0.0,
            DamageSourceKind::FireProjectile,
            0,
            Some(1),
            None,
            0,
            &mut world,
            &players,
            &mut next_eid,
        ),
        "Fire Resistance potion (12) MUST block FireProjectile (P0-1)"
    );

    // 2. P0-2: Silverfish `AISummonSilverfish` (mobGriefing true vs false) & `AIHideInStone`!
    let egg_pos = BlockPos::new(40, 4, 20);
    world.set_block(egg_pos, 97 << 4); // Monster Egg (Stone)
    let sf_eid =
        spawn_server_mob_in_dim(60, 0, 42.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let sf_count0 = world.mobs.iter().filter(|m| m.mob_type == 60).count();
    damage_mob_by_id_with_source(
        sf_eid,
        1.0,
        [0.0; 3],
        0.0,
        DamageSourceKind::Melee,
        0,
        Some(1),
        None,
        0,
        &mut world,
        &players,
        &mut next_eid,
    );
    assert_eq!(
        world.mob_extra.get(&sf_eid).unwrap().silverfish_summon_ticks,
        20,
        "Damaging Silverfish by entity must start 20-tick AISummonSilverfish timer (P0-2)"
    );
    for _ in 0..25 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.get_block(egg_pos),
        block_states::AIR,
        "AISummonSilverfish with mobGriefing=true must crack nearby Monster Egg (P0-2)"
    );
    let sf_count1 = world.mobs.iter().filter(|m| m.mob_type == 60).count();
    assert!(
        sf_count1 > sf_count0,
        "AISummonSilverfish must spawn reinforcement Silverfish from Monster Egg (P0-2)"
    );

    // mobGriefing=false reverts Monster Egg (97:2) to Stone Brick (98:0) without spawning!
    world.gamerules.mob_griefing = false;
    let sf_now = world
        .mobs
        .iter()
        .find(|m| m.entity_id == sf_eid)
        .map(|m| BlockPos::new(m.x.floor() as i32, m.y.floor() as i32, m.z.floor() as i32))
        .unwrap();
    let egg2 = BlockPos::new(sf_now.x + 1, sf_now.y, sf_now.z);
    world.set_block(egg2, (97 << 4) | 2);
    let sf_before_ng = world.mobs.iter().filter(|m| m.mob_type == 60).count();
    world.mob_extra.entry(sf_eid).or_default().silverfish_summon_ticks = 2;
    for _ in 0..10 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.get_block(egg2),
        98 << 4,
        "AISummonSilverfish with mobGriefing=false must revert 97:2 to Stone Brick 98:0 (P0-2)"
    );
    assert_eq!(
        world.mobs.iter().filter(|m| m.mob_type == 60).count(),
        sf_before_ng,
        "mobGriefing=false must NOT spawn new Silverfish"
    );
    world.gamerules.mob_griefing = true;

    // `AIHideInStone`: surround an idle Silverfish with Stone (1:0) and tick until it hides in a block!
    let hide_sf =
        spawn_server_mob_in_dim(60, 0, 60.5, 5.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let surround = [
        BlockPos::new(60, 4, 20),
        BlockPos::new(60, 6, 20),
        BlockPos::new(61, 5, 20),
        BlockPos::new(59, 5, 20),
        BlockPos::new(60, 5, 21),
        BlockPos::new(60, 5, 19),
    ];
    for &bp in &surround {
        world.set_block(bp, 1 << 4);
    }
    for _ in 0..120 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
        if !world.mobs.iter().any(|m| m.entity_id == hide_sf) {
            break;
        }
    }
    assert!(
        !world.mobs.iter().any(|m| m.entity_id == hide_sf),
        "Idle Silverfish surrounded by Stone must hide via AIHideInStone and despawn (P0-2)"
    );
    assert!(
        surround.iter().any(|&bp| (world.get_block(bp) >> 4) == 97),
        "AIHideInStone must convert an adjacent Stone block into Monster Egg 97:0 (P0-2)"
    );

    // 3. P0-5 & P0-6: Spider unconditional wall climbing + DW 16, VANILLA_LIGHT_BRIGHTNESS_TABLE, Cave Spider neutrality!
    // Place a light-11 vs light-12 check directly via `mob_brightness_at`:
    world.time_of_day = 18_000; // Midnight (skylight_sub = 11 -> sky_light 15 becomes 4)
    let bp_dark = BlockPos::new(75, 4, 20);
    let bp_bright = BlockPos::new(76, 4, 20);
    world.set_block(bp_dark, block_states::AIR);
    world.set_block(bp_bright, block_states::AIR);
    {
        let ch = world.chunks.get_mut(&(bp_dark.x >> 4, bp_dark.z >> 4)).unwrap();
        let sec = ch.sections[0].get_or_insert_with(ChunkSectionData::new_empty);
        let set_blk_light = |sec: &mut ChunkSectionData, pos: BlockPos, val: u8| {
            let idx = ChunkSectionData::index(
                pos.x.rem_euclid(16) as usize,
                pos.y as usize & 15,
                pos.z.rem_euclid(16) as usize,
            );
            let byte = &mut sec.block_light[idx >> 1];
            if (idx & 1) == 0 {
                *byte = (*byte & 0xF0) | (val & 0x0F);
            } else {
                *byte = (*byte & 0x0F) | ((val & 0x0F) << 4);
            }
        };
        set_blk_light(sec, bp_dark, 11);
        set_blk_light(sec, bp_bright, 12);
    }
    assert!(
        mob_brightness_at(&world, 0, bp_dark) < 0.5,
        "Light 11 must have brightness < 0.5 (0.4074) via VANILLA_LIGHT_BRIGHTNESS_TABLE (P0-6)"
    );
    assert!(
        mob_brightness_at(&world, 0, bp_bright) >= 0.5,
        "Light 12 must have brightness >= 0.5 (0.5000) via VANILLA_LIGHT_BRIGHTNESS_TABLE (P0-6)"
    );

    // Cave Spider (59) at daylight brightness >= 0.5 must stay neutral even if `last_attacker` was set previously!
    world.time_of_day = 6000;
    let cs_eid =
        spawn_server_mob_in_dim(59, 0, 7.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == cs_eid).unwrap().last_attacker = Some(1);
    for _ in 0..10 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        world.mob_ai.get(&cs_eid).and_then(|a| a.attack_target).is_none(),
        "Daytime Cave Spider (59) must stay neutral without active HurtByTarget revenge (P0-6)"
    );

    // Unconditional Spider wall climbing + DW 16 broadcast (even with attack_target = None)!
    let wall_sp =
        spawn_server_mob_in_dim(52, 0, 82.0, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    for by in 4..=8 {
        world.set_block(BlockPos::new(83, by, 20), 1 << 4);
        world.set_block(BlockPos::new(83, by, 21), 1 << 4);
        world.set_block(BlockPos::new(83, by, 19), 1 << 4);
    }
    while rx1.try_recv().is_ok() {}
    if let Some(sp) = world.mobs.iter_mut().find(|m| m.entity_id == wall_sp) {
        sp.x = 82.25;
        sp.y = 4.0;
        sp.z = 20.5;
        sp.vx = 0.25; // Push directly into wall at x = 83
        sp.on_ground = true;
    }
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert!(
        world.mob_extra.get(&wall_sp).is_some_and(|e| e.spider_climbing),
        "Spider colliding with wall WITHOUT attack_target must set spider_climbing = true (P0-5)"
    );
    let sp_vy = world.mobs.iter().find(|m| m.entity_id == wall_sp).unwrap().vy;
    assert!(
        (sp_vy - 0.2).abs() < 1e-4,
        "Climbing Spider must receive upward vy = 0.2 (got {sp_vy}) (P0-5)"
    );
    let mut saw_dw16 = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        if pkt.id == 0x1C && pkt.payload.windows(2).any(|w| w == [16u8, 1u8]) {
            saw_dw16 = true;
        }
    }
    assert!(saw_dw16, "Spider climbing transition must broadcast DW 16 = 1 metadata (P0-5)");

    // 4. P0-9: Spider Jockey server-side riding link (position sync, join S1B, dismount on mount death)!
    let mount_sp =
        spawn_server_mob_in_dim(52, 0, 95.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let rider_sk =
        spawn_server_mob_in_dim(51, 0, 90.0, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(rider_sk).or_default().riding_mob_id = Some(mount_sp);
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let mpos = world.mobs.iter().find(|m| m.entity_id == mount_sp).map(|m| (m.x, m.y, m.z)).unwrap();
    let rpos = world.mobs.iter().find(|m| m.entity_id == rider_sk).map(|m| (m.x, m.y, m.z)).unwrap();
    assert!(
        (rpos.0 - mpos.0).abs() < 1e-4
            && (rpos.1 - (mpos.1 + 0.45)).abs() < 1e-4
            && (rpos.2 - mpos.2).abs() < 1e-4,
        "Spider Jockey Skeleton must stay synced to Spider at (x, y+0.45, z) (mount={mpos:?}, rider={rpos:?}) (P0-9)"
    );
    // Kill Spider mount -> rider dismounts cleanly (`riding_mob_id == None`)!
    world.mobs.retain(|m| m.entity_id != mount_sp);
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert!(
        world.mob_extra.get(&rider_sk).and_then(|e| e.riding_mob_id).is_none(),
        "Spider Jockey rider must cleanly dismount when mount dies (P0-9)"
    );
}

#[test]
fn wave9_s2_wolf_ocelot_iron_golem_and_mob_combat_ai() {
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
    let (p1, _rx1) = make_wave8_player(1, 10, "Owner", 0, 5.5, 4.0, 5.5);
    let (p2, _rx2) = make_wave8_player(2, 11, "Enemy", 0, 7.5, 4.0, 5.5);
    players.insert(1, p1);
    players.insert(2, p2);
    let mut next_eid = 600;

    // 1. P0-7: Tamed Wolf defends owner against Ranged Skeleton arrow AND PvP player!
    let wolf_eid =
        spawn_server_mob_in_dim(95, 0, 5.5, 4.0, 7.0, &mut world, &players, &mut next_eid)
            .unwrap();
    if let Some(w) = world.mobs.iter_mut().find(|m| m.entity_id == wolf_eid) {
        w.tamed = true;
        w.sitting = false;
        w.owner_conn_id = Some(1);
        w.hp = 20.0;
    }
    let skel_eid =
        spawn_server_mob_in_dim(51, 0, 14.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let arr_eid = next_eid;
    next_eid += 1;
    world.projectile_shooters.insert(arr_eid, (skel_eid, 51));
    world.projectiles.push(ActiveProjectile {
        entity_id: arr_eid,
        kind: ProjectileKind::Arrow,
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
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 0,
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
    assert_eq!(
        world.player_last_hurt_by_mob.get(&1).map(|&(t, _)| t),
        Some(VanillaAiTarget::Mob(skel_eid)),
        "Ranged Skeleton arrow hitting owner must record OwnerHurtByTarget (P0-7)"
    );
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mob_ai.get(&wolf_eid).and_then(|a| a.attack_target),
        Some(VanillaAiTarget::Mob(skel_eid)),
        "Tamed Wolf must defend owner against Skeleton archer (P0-7)"
    );

    // PvP Player 2 hits Player 1 -> Wolf targets Player 2!
    world.mobs.retain(|m| m.entity_id != skel_eid);
    world.mob_ai.get_mut(&wolf_eid).unwrap().attack_target = None;
    players.get_mut(&1).unwrap().hurt_resistant_ticks = 0;
    handle_use_entity(2, 10, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.player_last_hurt_by_mob.get(&1).map(|&(t, _)| t),
        Some(VanillaAiTarget::Player(2)),
        "PvP hit must record player attacker for tamed Wolf OwnerHurtByTarget (P0-7)"
    );
    for _ in 0..5 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        world.mob_ai.get(&wolf_eid).and_then(|a| a.attack_target),
        Some(VanillaAiTarget::Player(2)),
        "Tamed Wolf must attack PvP aggressor Player 2 (P0-7)"
    );

    // P1-16: Wolf 50% incoming damage reduction from non-player, non-arrow source: `(5.0 + 1.0) / 2.0 = 3.0`!
    let wolf_hp0 = world.mobs.iter().find(|m| m.entity_id == wolf_eid).unwrap().hp;
    damage_mob_by_id_with_source(
        wolf_eid,
        5.0,
        [0.0; 3],
        0.0,
        DamageSourceKind::Melee,
        0,
        None,
        Some(9999), // Mob attacker
        0,
        &mut world,
        &players,
        &mut next_eid,
    );
    let wolf_hp1 = world.mobs.iter().find(|m| m.entity_id == wolf_eid).unwrap().hp;
    assert!(
        ((wolf_hp0 - wolf_hp1) - 3.0).abs() < 0.01,
        "Wolf non-player/non-arrow damage must be (dmg+1)/2 = 3.0 (got {}) (P1-16)",
        wolf_hp0 - wolf_hp1
    );

    // P1-16: Leashed Wolf does NOT teleport to owner >12 blocks away!
    let fence_bp = BlockPos::new(5, 4, 7);
    world.set_block(fence_bp, 85 << 4); // Oak Fence
    world.leash_knots.insert((0, fence_bp), 9998);
    world.mobs.iter_mut().find(|m| m.entity_id == wolf_eid).unwrap().leashed_to_fence =
        Some((fence_bp, 9998));
    world.mob_ai.get_mut(&wolf_eid).unwrap().attack_target = None;
    world.player_last_hurt_by_mob.clear();
    world.player_last_attacked_mob.clear();
    players.get_mut(&1).unwrap().x = 30.5;
    for _ in 0..5 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    let wx = world.mobs.iter().find(|m| m.entity_id == wolf_eid).unwrap().x;
    assert!(wx < 15.0, "Leashed Wolf must NOT teleport to distant owner (x={wx}) (P1-16)");

    // P1-16: Wild Wolf hunts nearby Skeleton!
    let wild_wolf =
        spawn_server_mob_in_dim(95, 0, 50.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let skel2 =
        spawn_server_mob_in_dim(51, 0, 55.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mob_ai.get(&wild_wolf).and_then(|a| a.attack_target),
        Some(VanillaAiTarget::Mob(skel2)),
        "Wild Wolf must proactively hunt Skeletons (P1-16)"
    );

    // P1-16: Ocelot rejects Raw Fish taming when >3 blocks away or not tempted!
    players.get_mut(&1).unwrap().x = 70.5;
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(349, 10, 0));
    let oce =
        spawn_server_mob_in_dim(98, 0, 74.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    for _ in 0..10 {
        handle_use_entity(1, oce, 0, &mut world, &mut players, &mut next_eid);
    }
    assert!(
        !world.mobs.iter().find(|m| m.entity_id == oce).unwrap().tamed,
        "Ocelot must NOT be tameable at >3.0 blocks or without active Tempt goal (P1-16)"
    );

    // 2. P0-8: Iron Golem targets Enderman & Zombie Pigman, flings mobs upward at `0.8`, & DefendVillage!
    let ig_eid =
        spawn_server_mob_in_dim(99, 0, 90.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let em_eid =
        spawn_server_mob_in_dim(58, 0, 91.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mob_ai.get(&ig_eid).and_then(|a| a.attack_target),
        Some(VanillaAiTarget::Mob(em_eid)),
        "Iron Golem must target Enderman (58) (P0-8)"
    );
    let em_vy = world.mobs.iter().find(|m| m.entity_id == em_eid).unwrap().vy;
    assert!(
        em_vy > 0.7,
        "Iron Golem melee hit on mob must fling upward at vy ~0.8 (got {em_vy}) (P0-8)"
    );

    // DefendVillage: register a village door & villager, hit villager with Player 2 -> village Iron Golem targets Player 2!
    let vil_center = BlockPos::new(120, 4, 20);
    world.village_collection.add_or_refresh_door(0, vil_center, 1, 0);
    let v_ig =
        spawn_server_mob_in_dim(99, 0, 121.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let vill_eid =
        spawn_server_mob_in_dim(120, 0, 120.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    players.get_mut(&2).unwrap().x = 119.5;
    players.get_mut(&2).unwrap().z = 20.5;
    damage_mob_by_id_with_source(
        vill_eid,
        1.0,
        [0.0; 3],
        0.0,
        DamageSourceKind::Melee,
        0,
        Some(2),
        None,
        0,
        &mut world,
        &players,
        &mut next_eid,
    );
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mob_ai.get(&v_ig).and_then(|a| a.attack_target),
        Some(VanillaAiTarget::Player(2)),
        "Village Iron Golem must defend village against Player 2 via DefendVillage (P0-8)"
    );

    // 3. P1-6/7/8/9/10/18: Size-1 Slime Peaceful despawn, Wither Skeleton hitbox, Glass open sky,
    //    Name Tag != guaranteed gear drop, last_attacker_mob_type clear, mob-vs-mob Poison/Wither!
    assert_eq!(mob_hitbox_size_ex(51, false, 1, true), (0.72, 2.535), "Wither Skeleton hitbox must be 0.72x2.535 (P1-9)");
    assert_eq!(mob_hitbox_size(51, false, 1), (0.6, 1.95), "Normal Skeleton hitbox must be 0.6x1.95 (P1-9)");

    // Transparent Glass (20) above a Zombie still counts as open sky (`light_opacity == 0`)!
    world.set_block(BlockPos::new(10, 7, 30), 20 << 4);
    assert!(
        is_mob_open_sky(&world, 0, 10.5, 4.0, 30.5),
        "Glass (light_opacity=0) must NOT shield Zombies/Skeletons from open sky (P1-8)"
    );
    world.set_block(BlockPos::new(10, 8, 30), 1 << 4);
    assert!(
        !is_mob_open_sky(&world, 0, 10.5, 4.0, 30.5),
        "Opaque Stone above mob must block open sky (P1-8)"
    );

    // Name Tag (`persistent = true`) on Zombie with default drop_chances does NOT force 100% gear drop when killed environmentally!
    world.dropped_items.clear();
    let named_z =
        spawn_server_mob_in_dim(54, 0, 140.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == named_z) {
        m.persistent = true;
        m.custom_name = Some("Bob".to_string());
        m.recently_hit_ticks = 0;
    }
    world.mob_extra.entry(named_z).or_default().equipment[4] = Some(ItemStack::new(310, 1, 0));
    world.mob_extra.entry(named_z).or_default().drop_chances = Some([0.085; 5]);
    let dead_z = world.mobs.iter().find(|m| m.entity_id == named_z).unwrap().clone();
    handle_mob_death(&dead_z, 0, &mut world, &players, &mut next_eid);
    assert!(
        !world.dropped_items.iter().any(|d| d.stack.item_id == 310),
        "Name-tagged persistent mob with 0.085 drop chance must NOT guaranteed-drop gear on environmental death (P1-7)"
    );

    // `last_attacker_mob_type` cleared on Player hit -> no false Creeper Music Disc drop!
    let cr_eid =
        spawn_server_mob_in_dim(50, 0, 145.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(cr_eid).or_default().last_attacker_mob_type = Some(51);
    damage_mob_by_id_with_source(
        cr_eid,
        50.0,
        [0.0; 3],
        0.0,
        DamageSourceKind::Melee,
        0,
        Some(1),
        None,
        0,
        &mut world,
        &players,
        &mut next_eid,
    );
    assert_eq!(
        world.mob_extra.get(&cr_eid).and_then(|e| e.last_attacker_mob_type),
        None,
        "Player damage must clear stale last_attacker_mob_type (P1-10)"
    );

    // Peaceful despawns size-1 Slime & Magma Cube!
    let tiny_slime =
        spawn_server_mob_in_dim(55, 0, 150.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(tiny_slime).or_default().slime_size = 1;
    let tiny_mc =
        spawn_server_mob_in_dim(62, 0, 152.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(tiny_mc).or_default().slime_size = 1;
    world.config.difficulty = 0;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert!(
        !world.mobs.iter().any(|m| m.entity_id == tiny_slime || m.entity_id == tiny_mc),
        "Peaceful must despawn ALL Slimes and Magma Cubes including size == 1 (P1-6)"
    );
}

#[test]
fn wave9_s2_enderman_skeleton_witch_zombie_pigman_slime() {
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
    let (p1, rx1) = make_wave8_player(1, 10, "Hero", 0, 5.5, 4.0, 5.5);
    players.insert(1, p1);
    let mut next_eid = 700;

    // 1. P1-11: Enderman step_height = 1.0, indirect splash potion teleport, carried block join DW 16 sync!
    let em_eid =
        spawn_server_mob_in_dim(58, 0, 20.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(em_eid).or_default().enderman_carried_block = Some((2, 0)); // Grass
    while rx1.try_recv().is_ok() {}
    let em_clone = world.mobs.iter().find(|m| m.entity_id == em_eid).unwrap().clone();
    send_mob_spawn_to_player(players.get(&1).unwrap(), &em_clone, &world);
    let mut saw_carried_dw16 = false;
    while let Ok(WriterCmd::Send(pkt)) = rx1.try_recv() {
        // DW 16 type 1 (Short) -> header = (1 << 5) | 16 = 48, value = 2i16 BE = [0, 2]
        if pkt.id == 0x1C && pkt.payload.windows(3).any(|w| w == [48u8, 0u8, 2u8]) {
            saw_carried_dw16 = true;
        }
    }
    assert!(saw_carried_dw16, "Enderman join sync must emit DW 16 carried block metadata (P1-11)");

    // Indirect AoE Splash Potion of Harming (16428) 2 blocks away from Enderman -> Enderman teleports & takes 0 damage!
    let em_hp0 = world.mobs.iter().find(|m| m.entity_id == em_eid).unwrap().hp;
    let em_pos0 = world.mobs.iter().find(|m| m.entity_id == em_eid).map(|m| (m.x, m.z)).unwrap();
    let sp_eid = next_eid;
    next_eid += 1;
    world.projectiles.push(ActiveProjectile {
        entity_id: sp_eid,
        kind: ProjectileKind::SplashPotion,
        owner_conn_id: 1,
        dimension: 0,
        x: 22.0,
        y: 4.5,
        z: 20.5,
        vx: 0.0,
        vy: -1.0,
        vz: 0.0,
        yaw: 0.0,
        pitch: 90.0,
        gravity: 0.05,
        drag: 0.99,
        age_ticks: 0,
        potion_damage: 16428, // Splash Harming II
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
    let em_after = world.mobs.iter().find(|m| m.entity_id == em_eid).unwrap();
    assert_eq!(em_after.hp, em_hp0, "Enderman must take 0 damage from indirect AoE splash potion (P1-11)");
    assert!(
        (em_after.x - em_pos0.0).abs() > 0.5 || (em_after.z - em_pos0.1).abs() > 0.5,
        "Enderman hit by indirect AoE splash potion must teleport away (P1-11)"
    );

    // 2. P1-12: Skeleton initial 20..60 tick draw delay, actual bow Power/Punch/Flame, and melee fallback without bow!
    let sk_eid =
        spawn_server_mob_in_dim(51, 0, 10.5, 4.0, 5.5, &mut world, &players, &mut next_eid)
            .unwrap();
    // Give Skeleton a Flame + Power II + Punch I bow
    let mut bow = ItemStack::new(261, 1, 0);
    let mut bnbt = NbtCompound::new();
    let mk_e = |id: i16, lvl: i16| {
        let mut c = NbtCompound::new();
        c.set_short("id", id);
        c.set_short("lvl", lvl);
        NbtTag::Compound(c)
    };
    bnbt.set_list("ench", vec![mk_e(48, 2), mk_e(49, 1), mk_e(50, 1)]);
    bow.nbt = Some(bnbt);
    world.mob_extra.entry(sk_eid).or_default().equipment[0] = Some(bow);
    world.projectiles.clear();
    world.mobs.iter_mut().find(|m| m.entity_id == sk_eid).unwrap().attack_cooldown = 0;
    // Tick 1: Skeleton acquires Player 1 and MUST initialize 20..60 tick draw delay (NOT shoot on tick 1!)
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert!(
        world.projectiles.is_empty(),
        "Skeleton must wait initial 20..60 tick draw delay instead of firing on tick 1 (P1-12)"
    );
    let init_cd = world.mobs.iter().find(|m| m.entity_id == sk_eid).unwrap().attack_cooldown;
    assert!(
        (20..=60).contains(&init_cd),
        "Skeleton initial draw cooldown must be in 20..=60 (got {init_cd}) (P1-12)"
    );
    // Advance until Skeleton shoots -> arrow must carry Power 2, Punch 1, Flame = true!
    for _ in 0..65 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
        if !world.projectiles.is_empty() {
            break;
        }
    }
    let fired = world.projectiles.iter().find(|p| p.kind == ProjectileKind::Arrow).unwrap();
    assert_eq!(fired.bow_power, 2, "Skeleton arrow must inherit Power II from held bow (P1-12)");
    assert_eq!(fired.bow_punch, 1, "Skeleton arrow must inherit Punch I from held bow (P1-12)");
    assert!(fired.bow_flame, "Skeleton arrow must inherit Flame from held bow (P1-12)");
    world.projectiles.clear();

    // Remove Skeleton's bow -> switches to melee AttackOnCollide instead of firing arrows!
    world.mob_extra.entry(sk_eid).or_default().equipment[0] = None;
    if let Some(sk) = world.mobs.iter_mut().find(|m| m.entity_id == sk_eid) {
        sk.x = 6.5;
        sk.z = 5.5;
        sk.attack_cooldown = 0;
    }
    let hp_before_melee = players.get(&1).unwrap().health;
    players.get_mut(&1).unwrap().hurt_resistant_ticks = 0;
    for _ in 0..6 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        world.projectiles.is_empty(),
        "Unarmed Skeleton without bow must NOT fire arrows (P1-12)"
    );
    assert!(
        players.get(&1).unwrap().health < hp_before_melee,
        "Unarmed Skeleton must fall back to melee AttackOnCollide (P1-12)"
    );

    // 3. P1-14: Instant Villager->ZombieVillager swap preserving adult flag & NOT forcing persistent = true!
    let vill_eid =
        spawn_server_mob_in_dim(120, 0, 50.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(vill_eid).or_default().last_attacker_mob_type = Some(54);
    let z_att_eid =
        spawn_server_mob_in_dim(54, 0, 51.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    damage_mob_by_id_with_source(
        vill_eid,
        50.0,
        [0.0; 3],
        0.0,
        DamageSourceKind::Melee,
        0,
        None,
        Some(z_att_eid),
        0,
        &mut world,
        &players,
        &mut next_eid,
    );
    assert!(
        !world.mobs.iter().any(|m| m.entity_id == vill_eid),
        "Infected Villager must be swapped IMMEDIATELY on lethal Zombie hit (no 20-tick corpse delay) (P1-14)"
    );
    let zv = world
        .mobs
        .iter()
        .find(|m| {
            m.mob_type == 54
                && m.entity_id != z_att_eid
                && world.mob_extra.get(&m.entity_id).is_some_and(|e| e.is_zombie_villager)
        })
        .expect("Infected Zombie Villager must spawn immediately");
    assert!(!zv.is_baby, "Adult Villager infection must produce adult Zombie Villager (P1-14)");
    assert!(!zv.persistent, "Infected Zombie Villager must NOT be forced persistent=true (P1-14)");

    // 4. P1-15: Baby Pigman 1.5x speed & Pigman retaliates against non-player mob!
    assert!(
        (vanilla_base_move_speed(57, true) - vanilla_base_move_speed(57, false) * 1.5).abs() < 1e-6,
        "Baby Zombie Pigman must have 1.5x movement speed (P1-15)"
    );
    let pig_eid =
        spawn_server_mob_in_dim(57, 0, 70.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    let sk_att =
        spawn_server_mob_in_dim(51, 0, 74.5, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    damage_mob_by_id_with_source(
        pig_eid,
        2.0,
        [0.0; 3],
        0.0,
        DamageSourceKind::Projectile,
        0,
        None,
        Some(sk_att),
        0,
        &mut world,
        &players,
        &mut next_eid,
    );
    assert!(
        world.mob_extra.get(&pig_eid).unwrap().pigzombie_anger >= 400,
        "Pigman damaged by non-player mob must become angry (P1-15)"
    );
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mob_ai.get(&pig_eid).and_then(|a| a.attack_target),
        Some(VanillaAiTarget::Mob(sk_att)),
        "Pigman must retaliate against non-player mob attacker (P1-15)"
    );

    // 5. P1-17: Slime contact damage blocked by solid wall (LOS check)!
    players.get_mut(&1).unwrap().x = 90.5;
    players.get_mut(&1).unwrap().z = 20.5;
    players.get_mut(&1).unwrap().health = 20.0;
    players.get_mut(&1).unwrap().hurt_resistant_ticks = 0;
    for by in 4..=7 {
        world.set_block(BlockPos::new(91, by, 20), 1 << 4);
    }
    let slime_eid =
        spawn_server_mob_in_dim(55, 0, 92.2, 4.0, 20.5, &mut world, &players, &mut next_eid)
            .unwrap();
    world.mob_extra.entry(slime_eid).or_default().slime_size = 4;
    for _ in 0..5 {
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert_eq!(
        players.get(&1).unwrap().health,
        20.0,
        "Slime must NOT deal contact damage through a solid stone wall (!has_line_of_sight) (P1-17)"
    );
}

#[test]
fn pass15_remaining_mobs_1to1() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            seed: 15_001,
            gamemode: 0,
            difficulty: 3, // Hard
            allow_cheats: true,
            superflat: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    world.world_age = 3_600_000;
    world.time_of_day = 18_000; // Night
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, _rx1) = make_wave8_player(1, 50, "Pass15Hero", 0, 10.5, 4.0, 10.5);
    p1.gamemode = 0;
    p1.health = 20.0;
    players.insert(1, p1);
    let mut next_eid = 4000;

    // 1. Exact `mob_eye_height_ex` & Elder Guardian `mob_hitbox_size_for_mob` (`1.9975 x 1.9975`)
    assert!((mob_eye_height_ex(66, false, 1, false, false) - 1.62).abs() < 1e-6);
    assert!((mob_eye_height_ex(92, false, 1, false, false) - 1.3).abs() < 1e-6);
    assert!((mob_eye_height_ex(91, false, 1, false, false) - 1.235).abs() < 1e-6);
    assert!((mob_eye_height_ex(93, false, 1, false, false) - 0.7).abs() < 1e-6);
    assert!((mob_eye_height_ex(60, false, 1, false, false) - 0.1).abs() < 1e-6);
    assert!((mob_eye_height_ex(67, false, 1, false, false) - 0.1).abs() < 1e-6);
    assert!((mob_eye_height_ex(94, false, 1, false, false) - 0.475).abs() < 1e-6);
    assert!((mob_eye_height_ex(54, true, 1, false, false) - 0.93).abs() < 1e-6);
    assert!((mob_eye_height_ex(51, false, 1, true, false) - 2.535 * 0.85).abs() < 1e-6);
    assert!((mob_eye_height_ex(68, false, 1, false, true) - 1.9975 * 0.5).abs() < 1e-6);
    assert!((mob_eye_height_ex(55, false, 4, false, false) - 0.625 * 0.51 * 4.0).abs() < 1e-6);
    let elder_ex = MobExtraState {
        is_elder: true,
        ..Default::default()
    };
    assert_eq!(mob_hitbox_size_for_mob(68, false, Some(&elder_ex)), (1.9975, 1.9975));

    // 2. Killer Bunny (`rabbit_type == 99`): 8 natural armor (`17/25` damage factor) & melee attack (`8.0` -> Hard `12.0`)!
    let kb_eid = spawn_server_mob_in_dim(101, 0, 11.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let kb = world.mobs.iter_mut().find(|m| m.entity_id == kb_eid).unwrap();
        kb.rabbit_type = 99;
        kb.hp = 10.0;
        kb.on_ground = true;
    }
    damage_mob_by_id(kb_eid, 5.0, [0.0; 3], 0, None, 0, &mut world, &players, &mut next_eid);
    let kb_hp = world.mobs.iter().find(|m| m.entity_id == kb_eid).unwrap().hp;
    let expected_kb_hp = 10.0 - 5.0 * (25.0 - 8.0) / 25.0; // 6.6
    assert!(
        (kb_hp - expected_kb_hp).abs() < 0.01,
        "Killer Bunny must have 8 natural armor (expected hp={expected_kb_hp}, got {kb_hp})"
    );
    // Killer Bunny attacks Survival player within reach -> deals Hard-scaled 8.0 * 1.5 = 12.0 damage!
    players.get_mut(&1).unwrap().health = 20.0;
    players.get_mut(&1).unwrap().hurt_resistant_ticks = 0;
    for _ in 0..5 {
        world.world_age += 1;
        tick_mobs(&mut world, &mut players, &mut next_eid);
    }
    assert!(
        (players[&1].health - 8.0).abs() < 0.01,
        "Killer Bunny on Hard must deal 8.0 * 1.5 = 12.0 damage (player hp expected 8.0, got {})",
        players[&1].health
    );
    // Clean up Killer Bunny so it doesn't interfere with later checks
    world.mobs.retain(|m| m.entity_id != kb_eid);

    // 3. Guardian (`68`): flat 2.0 Thorns on Hard (NOT scaled to 3.0!) + un-double-scaled beam magic (`3.0` + `9.0` melee on Hard)!
    let g_eid = spawn_server_mob_in_dim(68, 0, 12.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    world.mob_extra.entry(g_eid).or_default().guardian_moving = false;
    players.get_mut(&1).unwrap().health = 20.0;
    players.get_mut(&1).unwrap().hurt_resistant_ticks = 0;
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(276, 1, 0)); // Diamond Sword
    players.get_mut(&1).unwrap().held_slot = 0;
    handle_use_entity(1, g_eid, 1, &mut world, &mut players, &mut next_eid);
    assert!(
        (players[&1].health - 18.0).abs() < 0.01,
        "Guardian thorns on Hard must deal flat 2.0 damage (expected hp=18.0, got {})",
        players[&1].health
    );
    world.mobs.retain(|m| m.entity_id != g_eid);

    // 4. Wild Wolf (`95`) base melee damage = `4.0` (`EntityWolf.java:72, 86`)
    assert_eq!(mob_spec(95).unwrap().melee_damage, 4.0);
    // PigZombie (`57`) followRange = `35.0` (`EntityPigZombie` inherits `EntityZombie`)
    assert_eq!(mob_follow_range(57), 35.0);

    // 5. Zombie Villager curing on Hard gives Strength I (`amp = 0`), NOT Strength II (`EntityZombie.java:486`)!
    let zv_eid = spawn_server_mob_in_dim(54, 0, 11.0, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let ex = world.mob_extra.entry(zv_eid).or_default();
        ex.is_zombie_villager = true;
        combine_potion_effect(&mut ex.effects, 18, 0, 400); // Weakness
    }
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(322, 1, 0)); // Golden Apple
    players.get_mut(&1).unwrap().held_slot = 0;
    handle_use_entity(1, zv_eid, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        world.mob_extra[&zv_eid].effects.get(&5).map(|e| e.amplifier),
        Some(0),
        "1.8.9 Zombie Villager curing on Hard must apply Strength I (amp 0)"
    );
    world.mobs.retain(|m| m.entity_id != zv_eid);

    // 6. Cow (`92`): Creative player CANNOT milk Cow (`EntityCow.java:96`), Survival CAN!
    let cow_eid = spawn_server_mob_in_dim(92, 0, 11.0, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    players.get_mut(&1).unwrap().gamemode = 1;
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(325, 1, 0)); // Empty Bucket
    handle_use_entity(1, cow_eid, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.item_id),
        Some(325),
        "Creative player must NOT milk Cow (`EntityCow.java:96`)"
    );
    // Mooshroom (`96`) single bowl converts to Mushroom Stew even in Creative (`EntityMooshroom.java:23-26`)!
    let moo_eid = spawn_server_mob_in_dim(96, 0, 11.0, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(281, 1, 0)); // 1 Bowl
    handle_use_entity(1, moo_eid, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| s.item_id),
        Some(282),
        "Single bowl on Mooshroom must convert to Mushroom Stew even in Creative (`EntityMooshroom.java:24`)"
    );

    // 7. Enderman (`58`) attacked by Creative player clears screaming & does NOT aggro (`EntityEnderman.java:299-300`)!
    let end_eid = spawn_server_mob_in_dim(58, 0, 11.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let e = world.mobs.iter_mut().find(|m| m.entity_id == end_eid).unwrap();
        e.enderman_screaming = true;
        e.enderman_target = Some(1);
    }
    damage_mob_by_id(end_eid, 2.0, [0.0; 3], 0, Some(1), 0, &mut world, &players, &mut next_eid);
    let e_after = world.mobs.iter().find(|m| m.entity_id == end_eid).unwrap();
    assert!(!e_after.enderman_screaming && e_after.enderman_target.is_none());

    // 8. Chicken Jockey (`is_chicken_jockey`): NEVER lays eggs AND drops 10 XP on player kill!
    let cj_eid = spawn_server_mob_in_dim(93, 0, 12.0, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    {
        let ex = world.mob_extra.entry(cj_eid).or_default();
        ex.is_chicken_jockey = true;
        ex.chicken_egg_timer = 1;
    }
    world.dropped_items.clear();
    world.world_age += 1;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    assert!(
        !world.dropped_items.iter().any(|d| d.stack.item_id == 344),
        "Chicken Jockey chicken must NEVER lay eggs (`EntityChicken.java:76`)"
    );
    world.xp_orbs.clear();
    let cj_dead = {
        let mut m = world.mobs.iter().find(|m| m.entity_id == cj_eid).unwrap().clone();
        m.recently_hit_ticks = 60;
        m
    };
    handle_mob_death(&cj_dead, 0, &mut world, &players, &mut next_eid);
    assert_eq!(
        world.xp_orbs.iter().map(|o| o.value).sum::<i16>(),
        10,
        "Chicken Jockey chicken must yield 10 XP (`EntityChicken.java:159`)"
    );
    world.mobs.retain(|m| m.entity_id != cj_eid);

    // 9. Non-player-created Iron Golem (`99`) death by player subtracts `-5` village reputation (`EntityIronGolem.java:229-235`)!
    let ig_v_center = BlockPos::new(10, 4, 10);
    world.village_collection.villages.push(VanillaVillage {
        dimension: 0,
        center: ig_v_center,
        radius: 32,
        doors: vec![VillageDoorInfo {
            pos: ig_v_center,
            inside_dx: 1,
            inside_dz: 0,
            last_seen_tick: 0,
        }],
        villager_count: 1,
        golem_count: 1,
        aggressor: None,
        player_reputation: HashMap::new(),
        no_mating_ticks: 0,
    });
    let ig_eid = spawn_server_mob_in_dim(99, 0, 11.0, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    world.mobs.iter_mut().find(|m| m.entity_id == ig_eid).unwrap().hp = 1.0;
    damage_mob_by_id(ig_eid, 5.0, [0.0; 3], 0, Some(1), 0, &mut world, &players, &mut next_eid);
    assert_eq!(
        world.village_collection.villages[0].player_reputation.get("Pass15Hero").copied(),
        Some(-5),
        "Killing a village Iron Golem must apply -5 reputation (`EntityIronGolem.java:234`)"
    );

    // 10. Rabbit breeding inherits parent `rabbit_type` (`EntityRabbit.java:300-307`)!
    world.mobs.clear();
    let r1 = spawn_server_mob_in_dim(101, 0, 10.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    let r2 = spawn_server_mob_in_dim(101, 0, 11.0, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    for &reid in &[r1, r2] {
        let r = world.mobs.iter_mut().find(|m| m.entity_id == reid).unwrap();
        r.rabbit_type = 4; // Gold
        r.in_love_ticks = 600;
    }
    world.mob_extra.entry(r1).or_default().mating_ticks = 59;
    world.mob_extra.entry(r2).or_default().mating_ticks = 59;
    world.world_age += 1;
    tick_mobs(&mut world, &mut players, &mut next_eid);
    let baby_r = world.mobs.iter().find(|m| m.mob_type == 101 && m.is_baby).expect("baby rabbit spawned");
    assert_eq!(
        baby_r.rabbit_type, 4,
        "Bred baby Rabbit must inherit parent rabbit_type (`EntityRabbit.java:303`)"
    );

    // 11. Sheep natural spawn includes Pink (`6`) over large sample & Spider Hard-mode spawns potion effects!
    let mut saw_pink_sheep = false;
    for _ in 0..3000 {
        let seid = spawn_server_mob_in_dim(91, 0, 20.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
        if world.mobs.iter().find(|m| m.entity_id == seid).unwrap().sheep_color == 6 {
            saw_pink_sheep = true;
            break;
        }
        world.mobs.retain(|m| m.entity_id != seid);
    }
    assert!(saw_pink_sheep, "Natural Sheep spawning must include 1/500 Pink (`EntitySheep.java:207`)");

    let mut saw_spider_buff = false;
    for _ in 0..200 {
        let spid = spawn_server_mob_in_dim(52, 0, 20.5, 4.0, 20.5, &mut world, &players, &mut next_eid).unwrap();
        if world.mob_extra.get(&spid).is_some_and(|e| !e.effects.is_empty()) {
            saw_spider_buff = true;
            break;
        }
        world.mobs.retain(|m| m.entity_id != spid);
        world.mob_extra.remove(&spid);
    }
    assert!(saw_spider_buff, "Hard-mode Spider spawning must roll infinite potion effects (`EntitySpider.java:155-167`)");
}

#[test]
fn parity_189_assigned_attack_timers_and_interrupted_charge() {
    // Capture one attack cycle with a fixed target, without projectile flight
    // or a new acquisition hiding an interruption. Ticks start at one.
    for (mob_type, elder, interrupt, expected_tick) in [
        (68, false, false, 90),
        (68, true, false, 70),
        (68, false, true, 0),
        (56, false, false, 20),
        (56, false, true, 24),
        (64, false, false, 41),
        (66, false, false, 61),
        (61, false, false, 61),
    ] {
        let mut world = ServerWorld::new(
            IntegratedServerConfig {
                seed: 189,
                superflat: true,
                difficulty: 2,
                ..Default::default()
            },
            Arc::new(SuperflatChunkProvider),
            None,
        );
        world.gamerules.do_mob_spawning = false;
        world.time_of_day = 18000;
        let (p, rx) = make_wave8_player(1, 11, "Target", 0, 12.5, 4.0, 8.5);
        let mut players = HashMap::from([(1, p)]);
        let mut eid = 100;
        let id = spawn_server_mob_in_dim(mob_type, 0, 4.5, 4., 8.5, &mut world, &players, &mut eid).unwrap();
        let extra = world.mob_extra.entry(id).or_default();
        extra.is_elder = elder;
        extra.wither_side_cooldowns = [200; 2];
        extra.wither_invuln = 0;
        let mut ai = MobAiController::new_for_mob(mob_type, false);
        ai.attack_target = Some(VanillaAiTarget::Player(1));
        ai.target_tasks = Default::default();
        world.mob_ai.insert(id, ai);
        if mob_type == 68 {
            for y in 4..=6 {
                world.set_block(BlockPos::new(4, y, 8), 9 << 4);
            }
        }
        let mut first = 0;
        let mut beam = 0;
        let wanted = pkt_md_int(id, 17, 11);
        for tick in 1..=100 {
            if interrupt && matches!(tick, 14 | 16) {
                for y in 4..=9 {
                    world.set_block(BlockPos::new(8, y, 8), if tick == 14 { 16 } else { 0 });
                }
            }
            let m = &mut world.mobs[0];
            (m.x, m.y, m.z) = (4.5, 4., 8.5);
            (m.vx, m.vy, m.vz) = (0., 0., 0.);
            (m.yaw, m.head_yaw, m.pitch) = (-90., -90., 0.);
            m.on_ground = !matches!(mob_type, 56 | 68);
            world.world_age += 1;
            tick_mobs(&mut world, &mut players, &mut eid);
            if beam == 0 && rx.try_iter().any(|cmd| {
                matches!(cmd, WriterCmd::Send(v) if v.id == wanted.id && v.payload == wanted.payload)
            }) {
                beam = tick;
            }
            if players[&1].health < 20. || !world.projectiles.is_empty() {
                first = tick;
                break;
            }
        }
        assert_eq!(first, expected_tick, "mob={mob_type}, elder={elder}, interrupted={interrupt}");
        if mob_type == 68 {
            assert_eq!(beam, 10);
        }
        if mob_type == 56 {
            let projectile = &world.projectiles[0];
            assert_eq!((projectile.x, projectile.y, projectile.z), (8.5, 6.5, 8.5));
        }
    }
}

#[test]
fn parity_189_visible_target_outside_near_wall_and_skeleton_sizes() {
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
    world.time_of_day = 18000;
    let (near, _) = make_wave8_player(1, 11, "Hidden", 0, 6.5, 4., 0.5);
    let (far, _) = make_wave8_player(2, 12, "Visible", 0, -7.5, 4., 0.5);
    let mut players = HashMap::from([(1, near), (2, far)]);
    for y in 4..=5 {
        world.set_block(BlockPos::new(2, y, 0), 16);
    }
    let mut next = 100;
    let id = spawn_server_mob_in_dim(54, 0, 0.5, 4., 0.5, &mut world, &players, &mut next).unwrap();
    tick_mobs(&mut world, &mut players, &mut next);
    assert_eq!(world.mob_ai[&id].attack_target, Some(VanillaAiTarget::Player(2)));

    let mut explicit = MobExtraState::default();
    assert_eq!(mob_hitbox_size_for_mob(51, false, Some(&explicit)), (0.6, 1.8));
    explicit.skeleton_type_explicit = true;
    assert_eq!(mob_hitbox_size_for_mob(51, false, Some(&explicit)), (0.6, 1.95));
    explicit.is_wither_skeleton = true;
    assert_eq!(mob_hitbox_size_for_mob(51, false, Some(&explicit)), (0.72, 2.535));
}
