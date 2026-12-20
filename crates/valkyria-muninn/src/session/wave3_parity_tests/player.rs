//! Player movement, attributes, item use and interaction.
use super::*;

#[test]
fn wave10_p0_3_eye_in_water_threshold_and_air_minus20_floor() {
    let mut world = ClientWorld::new();
    // Full still water (meta 0) at y = 64 -> pct = 1/9, surface_y = 64 + 1 - (1/9 - 1/9) = 65.0
    world.set_block(0, 64, 0, 9u16 << 4);
    // Standing eye_height = 1.62: pos_y = 63.33 -> eye_y = 64.95 (< 65.0, above old wrong 64.888!)
    assert!(
        is_eye_in_water_189(&world, 0.5, 63.33, 0.5, 1.62),
        "standing eye at 64.95 inside full water (meta=0, surface=65.0) MUST be underwater"
    );
    // Sleeping eye_height = 0.2: pos_y = 64.5 -> eye_y = 64.7 (< 65.0)
    assert!(is_eye_in_water_189(&world, 0.5, 64.5, 0.5, 0.2));
    // Flowing water (meta 1) -> pct = 2/9, surface_y = 64 + 1 - 1/9 = 64.888888...
    world.set_block(2, 64, 0, (8u16 << 4) | 1);
    assert!(is_eye_in_water_189(&world, 2.5, 63.20, 0.5, 1.62)); // eye_y = 64.82 < 64.888
    assert!(!is_eye_in_water_189(&world, 2.5, 63.30, 0.5, 1.62)); // eye_y = 64.92 > 64.888

    // S1C index 1 allows air down to -20 and connected session does NOT fight server S1C air!
    let (mut sess, s2c_tx, _c2s_rx, connected) = make_test_session();
    sess.self_entity_id = 42;
    sess.spawned = true;
    sess.physics.pos_x = 0.5;
    sess.physics.pos_y = 70.0; // out of water
    sess.physics.pos_z = 0.5;
    let _ = s2c_tx.send(ServerPacket::EntityMetadata {
        entity_id: 42,
        entries: vec![EntityMetadataEntry {
            index: 1,
            value: EntityMetadataValue::Short(-20),
        }],
    });
    sess.pump_packets(&mut world);
    assert_eq!(sess.air_ticks, -20, "S1C index 1 must preserve air down to -20");

    // Connected tick_20tps must NOT clobber server-synced air_ticks back to 300!
    sess.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, false);
    assert_eq!(
        sess.air_ticks, -20,
        "connected session must not fight server S1C index 1 air updates"
    );

    // When offline/disconnected and submerged, local fallback counts down to -20 -> 0
    connected.store(false, std::sync::atomic::Ordering::Release);
    sess.physics.pos_y = 63.0; // eye at 64.62 inside water at y=64
    sess.air_ticks = -19;
    sess.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, false);
    assert_eq!(sess.air_ticks, 0, "air hitting -20 wraps to 0 per EntityLivingBase.java:203-204");
}

#[test]
fn wave10_p1_7_haste_and_fatigue_arm_swing_durations() {
    assert_eq!(arm_swing_animation_end(0, 0), 6); // normal
    assert_eq!(arm_swing_animation_end(1, 0), 5); // Haste I
    assert_eq!(arm_swing_animation_end(2, 0), 4); // Haste II
    assert_eq!(arm_swing_animation_end(5, 0), 1); // Haste V+ clamped to 1
    assert_eq!(arm_swing_animation_end(0, 1), 8); // Mining Fatigue I
    assert_eq!(arm_swing_animation_end(0, 2), 10); // Mining Fatigue II
    assert_eq!(arm_swing_animation_end(1, 2), 5); // Haste takes precedence over Fatigue
}

#[test]
fn wave10_p1_8_strength_and_weakness_attribute_order() {
    // Fist (1.0) + Weakness II (-1.0) + Strength I (*2.3) == ((1.0 - 1.0) * 2.3).max(0.0) == 0.0!
    assert_eq!(compute_client_melee_attack_damage(1.0, 1, 2), 0.0);
    // Diamond Sword (8.0) + Weakness I (-0.5) + Strength I (*2.3) == 7.5 * 2.3 == 17.25
    assert!((compute_client_melee_attack_damage(8.0, 1, 1) - 17.25).abs() < 1e-5);
    // Fist (1.0) + Weakness III (-1.5) + Strength II (*3.6) clamps to 0.0
    assert_eq!(compute_client_melee_attack_damage(1.0, 2, 3), 0.0);
}

#[test]
fn wave10_p1_16_and_p1_17_bobbing_and_fov_zero_walk_and_riding_speed() {
    // 1. FOV with walk_speed == 0.0 yields 1.0x (NOT clamped to 0.001 -> 1.5x!)
    let (mut sess, _s2c_tx, _c2s_rx, _conn) = make_test_session();
    let mut world = ClientWorld::new();
    world.set_block(0, 63, 0, blocks::STONE);
    sess.spawned = true;
    sess.physics.pos_x = 0.5;
    sess.physics.pos_y = 64.0;
    sess.physics.pos_z = 0.5;
    sess.physics.on_ground = true;
    sess.capabilities.walk_speed = 0.0;
    sess.camera_fx.fov_modifier_hand = 1.0;
    sess.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, false);
    assert!(
        (sess.camera_fx.fov_modifier_hand - 1.0).abs() < 1e-5,
        "walk_speed == 0.0 must yield 1.0x FOV, got {}",
        sess.camera_fx.fov_modifier_hand
    );

    // 2. Riding with Speed II potion still raises FOV (AbstractClientPlayer.java:85-110)
    sess.capabilities.walk_speed = 0.1;
    sess.physics.walk_speed = 0.1;
    sess.physics.speed_potion_level = 2; // +40% -> ai_move_speed = 0.14
    sess.is_singleplayer = false;
    sess.physics.set_movement_speed_attribute(
        0.1,
        &[([1u8; 16], 0.4, 2)], // Speed II server modifier
    );
    sess.riding.on_entity_attach(
        sess.self_entity_id,
        99,
        false,
        VehicleKind::Horse { saddled: true },
    );
    sess.camera_fx.fov_modifier_hand = 1.0;
    sess.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, false);
    assert!(
        sess.camera_fx.fov_modifier_hand > 1.05,
        "riding with Speed potion must increase FOV above 1.0, got {}",
        sess.camera_fx.fov_modifier_hand
    );

    // 3. Flying view bobbing: distance_walked stays frozen while flying, but camera_pitch tilts!
    sess.riding.dismount();
    sess.capabilities.allow_flying = true;
    sess.capabilities.is_flying = true;
    sess.physics.is_flying = true;
    sess.physics.on_ground = false;
    sess.physics.pos_y = 70.0;
    sess.physics.motion_x = 0.2;
    sess.physics.motion_y = -0.5;
    sess.camera_fx.distance_walked = 3.0;
    sess.camera_fx.camera_pitch = 0.0;
    sess.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, false);
    assert!(
        (sess.camera_fx.distance_walked - 3.0).abs() < 1e-6,
        "distance_walked must NOT advance while flying"
    );
    assert!(
        sess.camera_fx.camera_pitch > 0.1,
        "camera_pitch must NOT be gated on !is_flying, got {}",
        sess.camera_fx.camera_pitch
    );
}

#[test]
fn pass5_entity_player_sleep_hitbox_fire_grace_sprint_particles_and_audio_parity() {
    let (mut sess, s2c_tx, _c2s_rx, _connected) = make_test_session();
    let mut world = ClientWorld::new();
    for x in 0..16 {
        for z in 0..16 {
            world.set_block(x, 3, z, 1 << 4); // Stone floor at y=3
        }
    }
    // Place SOUTH-facing bed head (`26`, meta 8 | 0 = 8 -> facing 0 = SOUTH) at (4, 4, 4)
    world.set_block(4, 4, 4, (26 << 4) | 8);

    sess.self_entity_id = 1;
    sess.spawned = true;
    sess.physics.set_position(2.5, 4.0, 2.5);
    sess.physics.on_ground = true;

    // 1. UseBed shrinks hitbox to 0.2x0.2 and positions at SOUTH bed-head (x+0.5, y+0.6875, z+0.9)
    let _ = s2c_tx.send(ServerPacket::UseBed {
        entity_id: 1,
        pos: BlockPos::new(4, 4, 4),
    });
    sess.pump_packets(&mut world);
    assert!(sess.sleeping && sess.physics.sleeping);
    assert!((sess.physics.width - 0.2).abs() < 1e-6);
    assert!((sess.physics.height - 0.2).abs() < 1e-6);
    assert!((sess.physics.pos_x - 4.5).abs() < 1e-6);
    assert!((sess.physics.pos_y - 4.6875).abs() < 1e-6);
    assert!((sess.physics.pos_z - 4.9).abs() < 1e-6);

    // 2. EntityAnimation(2) LEAVE_BED restores 0.6x1.8 hitbox & sets sleep_ticks=100 fadeout!
    let _ = s2c_tx.send(ServerPacket::EntityAnimation {
        entity_id: 1,
        animation: 2,
    });
    sess.pump_packets(&mut world);
    assert!(!sess.sleeping && !sess.physics.sleeping);
    assert_eq!(sess.sleep_ticks, 100);
    assert!((sess.physics.width - 0.6).abs() < 1e-6);
    assert!((sess.physics.height - 1.8).abs() < 1e-6);

    // 3. Fire 20-tick `fireResistance` grace period (`Entity.java:623-627`, `EntityPlayer.java:126`):
    // touching fire for 1 tick increments `-20 -> -19` (NOT immediately burning!),
    // and reaching tick 20 ignites to `160`!
    world.set_block(2, 4, 2, 51 << 4); // Fire block
    sess.physics.set_position(2.5, 4.0, 2.5);
    sess.fire_ticks = -20;
    sess.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, false);
    assert_eq!(sess.fire_ticks, -19, "1 tick in fire must respect 20-tick fireResistance grace");
    assert!(!sess.is_local_burning(), "Must not burn on tick 1 in fire");
    sess.fire_ticks = -1;
    sess.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, false);
    assert_eq!(sess.fire_ticks, 160, "Reaching fire == 0 in fire must ignite for 8 seconds (160 ticks)");
    assert!(sess.is_local_burning());

    // 4. S1C air == -20 while eye_in_water spawns 8 WATER_BUBBLE particles (`EntityLivingBase.java:203-214`)
    sess.eye_in_water = true;
    sess.air_ticks = -19;
    let before_particles = sess.vanilla_particles.len();
    let _ = s2c_tx.send(ServerPacket::EntityMetadata {
        entity_id: 1,
        entries: vec![EntityMetadataEntry {
            index: 1,
            value: EntityMetadataValue::Short(-20),
        }],
    });
    sess.pump_packets(&mut world);
    assert_eq!(
        sess.vanilla_particles.len(),
        before_particles + 8,
        "S1C air == -20 underwater must spawn 8 WATER_BUBBLE particles"
    );
}

#[test]
fn pass33_creative_pick_entity_variants_and_survival_guard() {
    let (mut sess, _s2c_tx, _c2s_rx, _connected) = make_test_session();
    sess.spawned = true;
    sess.self_entity_id = 1;

    // Spawn Painting, empty ItemFrame, filled ItemFrame, Minecart variants (0,1,2,3,5,6), Giant(53), Creeper(50)
    sess.entities
        .spawn_painting(101, "Kebab".to_owned(), 0, 64, 0, 0);
    sess.entities
        .spawn_object(102, 71, 0, 64 * 32, 0, 0, 0, 0, 0, 0);
    sess.extended_entities
        .register_entity(102, EntityKind::Object(71));
    sess.entities
        .spawn_object(103, 71, 0, 64 * 32, 0, 0, 0, 0, 0, 0);
    sess.extended_entities
        .register_entity(103, EntityKind::Object(71));
    sess.extended_entities.apply_metadata(
        103,
        &[MetadataEntry {
            index: 8,
            value: MetadataValue::ItemStack(Some(ItemStack {
                item_id: 276, // Diamond Sword
                count: 1,
                damage: 7,
                nbt: None,
            })),
        }],
    );
    for (eid, obj_data) in [(110, 0), (111, 1), (112, 2), (113, 3), (115, 5), (116, 6)] {
        sess.entities
            .spawn_object_with_data(eid, 10, 0, 64 * 32, 0, 0, 0, obj_data, 0, 0, 0);
    }
    sess.entities
        .spawn_mob(120, 53, 0, 64 * 32, 0, 0, 0, 0, 0, 0, 0); // Giant (no spawn egg in 1.8.9)
    sess.entities
        .spawn_mob(121, 50, 0, 64 * 32, 0, 0, 0, 0, 0, 0, 0); // Creeper

    // 1. Survival mode (`gamemode == 0`) must NOT synthesize/pick entities (`Minecraft.java:1889`)
    sess.gamemode = 0;
    for slot in 0..9 {
        sess.inventory.slots[36 + slot] = None;
    }
    sess.handle_middle_click_pick_entity(101);
    assert!(
        sess.inventory.slots[36..45].iter().all(Option::is_none),
        "Survival middle-click on entity must be a no-op"
    );

    // 2. Creative mode picks Painting(321), empty ItemFrame(389), filled ItemFrame(276:7),
    //    all Minecart subtypes (328,342,343,407,408,422), Creeper egg(383:50), and ignores Giant(53).
    sess.gamemode = 1;
    let cases: &[(i32, Option<(i16, i16)>)] = &[
        (101, Some((321, 0))),
        (102, Some((389, 0))),
        (103, Some((276, 7))),
        (110, Some((328, 0))),
        (111, Some((342, 0))),
        (112, Some((343, 0))),
        (113, Some((407, 0))),
        (115, Some((408, 0))),
        (116, Some((422, 0))),
        (120, None),
        (121, Some((383, 50))),
    ];
    for &(eid, expected) in cases {
        for slot in 0..9 {
            sess.inventory.slots[36 + slot] = None;
        }
        sess.inventory.selected_hotbar = 0;
        sess.handle_middle_click_pick_entity(eid);
        let actual = sess.inventory.slots[36].as_ref().map(|s| (s.item_id, s.damage));
        assert_eq!(actual, expected, "middle-click pick mismatch for entity {}", eid);
    }
}

#[test]
fn fishing_rod_hotbar_switch_clears_bobber_state() {
    let (mut sess, _world, _s2c_tx, _c2s_rx) = make_test_session();
    sess.inventory.slots[36] = Some(ItemStack::new(346, 1, 0)); // Fishing Rod
    sess.inventory.slots[37] = Some(ItemStack::new(276, 1, 0)); // Diamond Sword
    sess.inventory.select_hotbar(0);
    sess.local_fishing_bobber_id = Some(999);
    sess.usable_items.set_fishing_bobber_active(true);

    // Switching hotbar from Fishing Rod to Diamond Sword immediately clears bobber state
    sess.select_hotbar(1);
    assert_eq!(sess.local_fishing_bobber_id, None);
    assert!(!sess.usable_items.is_fishing_bobber_active());

    // Scrolling back to rod then away also clears bobber state cleanly
    sess.select_hotbar(0);
    sess.local_fishing_bobber_id = Some(1000);
    sess.usable_items.set_fishing_bobber_active(true);
    sess.scroll_hotbar(-1);
    assert_eq!(sess.local_fishing_bobber_id, None);
    assert!(!sess.usable_items.is_fishing_bobber_active());
}

#[test]
fn creative_splash_potion_and_water_bucket_reset_equip_progress() {
    let (mut sess, _s2c_tx, _c2s_rx, _closed) = make_test_session();
    let mut world = ClientWorld::new();
    sess.gamemode = 1; // Creative mode
    sess.capabilities.is_creative_mode = true;
    sess.capabilities.allow_edit = true;
    sess.equip_progress = 1.0;
    sess.prev_equip_progress = 1.0;

    // 1. Throwing Splash Potion of Healing (373:16421) in Creative resets equip_progress to 0.0
    sess.inventory.slots[36] = Some(ItemStack::new(373, 1, 16421));
    sess.inventory.select_hotbar(0);
    sess.handle_right_click(&mut world, None, None);
    assert!(
        sess.equip_progress.abs() < 1e-5,
        "Throwing splash potion in Creative must reset equip_progress to 0.0, got {}",
        sess.equip_progress
    );

    // 2. Placing Water Bucket (326) against a solid block in Creative resets equip_progress to 0.0
    sess.equip_progress = 1.0;
    sess.prev_equip_progress = 1.0;
    world.set_block(0, 63, 2, 1 << 4); // Stone
    sess.inventory.slots[36] = Some(ItemStack::new(326, 1, 0));
    sess.physics.pos_x = 0.5;
    sess.physics.pos_y = 64.0;
    sess.physics.pos_z = 0.5;
    sess.physics.yaw = 0.0;
    sess.physics.pitch = 30.0;
    let hit = BlockHit {
        pos: BlockPos::new(0, 63, 2),
        face: Face::Up,
        hit_pos: [0.5, 64.0, 2.5],
        distance: 2.0,
    };
    sess.handle_right_click(&mut world, Some(&hit), None);
    assert!(
        sess.equip_progress.abs() < 1e-5,
        "Placing water bucket in Creative must reset equip_progress to 0.0, got {}",
        sess.equip_progress
    );
}

#[test]
fn item_physics_world_tick_lands_without_changing_the_drop() {
    use valkyria_ui::overlay_state::{ModConfig, ModId};
    let (mut session, _tx, _rx, _running) = make_test_session();
    let mut world = ClientWorld::new();
    world.set_block(0, 64, 0, valkyria_world::blocks::STONE);
    let mut cfg = ModConfig::default_for(ModId::ItemPhysics);
    cfg.enabled = true;
    session.item_physics.configure(&cfg);
    session.entities.spawn_object(789, 2, 16, 66 * 32, 16, 0, 0, 0, 0, 0);
    let mut airborne = false;
    let mut bounced = false;
    for tick in 1..=30 {
        session.tick_count = tick;
        session.tick_world_entities_and_collisions(&world);
        let item = session.entities.get(789).unwrap();
        let pose = session.item_physics.pose(item, 0.5, 0.).unwrap();
        airborne |= !item.on_ground && pose.spin.abs() > 0.01;
        if item.on_ground {
            assert_eq!(item.y, 65.);
            bounced |= pose.bounce > 0.;
        }
    }
    let item = session.entities.get(789).unwrap();
    assert!(airborne && bounced && item.on_ground);
    let pose = session.item_physics.pose(item, 0.5, 0.).unwrap();
    assert_eq!((pose.spin, pose.airborne, pose.bounce), (0., 0., 0.));
}
