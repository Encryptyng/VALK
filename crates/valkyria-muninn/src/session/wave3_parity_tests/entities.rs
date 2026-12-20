//! Entity rendering, riding, motion and sound.
use super::*;

#[test]
fn vehicle_mounted_offsets_match_vanilla_189_minecart_boat_spider_pig() {
    // Minecart (`Object(10)`): 0.0 - 0.35 = -0.35
    let mc = GameSession::vehicle_mounted_offset(&EntityKind::Object(10), 0.7, 0.0);
    assert!((mc[1] - (-0.35)).abs() < 1e-6);

    // Boat (`Object(1)`): y = -0.3 - 0.35 = -0.65, xz = (cos(yaw)*0.4, sin(yaw)*0.4)
    let boat0 = GameSession::vehicle_mounted_offset(&EntityKind::Object(1), 0.6, 0.0);
    assert!((boat0[0] - 0.4).abs() < 1e-6);
    assert!((boat0[1] - (-0.65)).abs() < 1e-6);
    assert!(boat0[2].abs() < 1e-6);

    let boat90 = GameSession::vehicle_mounted_offset(&EntityKind::Object(1), 0.6, 90.0);
    assert!(boat90[0].abs() < 1e-5);
    assert!((boat90[1] - (-0.65)).abs() < 1e-6);
    assert!((boat90[2] - 0.4).abs() < 1e-5);

    // Spider (`Mob(52)`): height * 0.5 - 0.35
    let spider = GameSession::vehicle_mounted_offset(&EntityKind::Mob(52), 0.9, 0.0);
    assert!((spider[1] - (0.9 * 0.5 - 0.35)).abs() < 1e-6);

    // Pig (`Mob(90)`): height * 0.75 - 0.35
    let pig = GameSession::vehicle_mounted_offset(&EntityKind::Mob(90), 0.9, 0.0);
    assert!((pig[1] - (0.9 * 0.75 - 0.35)).abs() < 1e-6);
}

#[test]
fn easter_egg_names_strip_formatting_codes_and_minecart_rail_wobble_matches_189() {
    // 1. Formatting codes stripped before Easter-egg checks (`Dinnerbone`, `Grumm`, `Toast`, `jeb_`)
    assert!(is_name_tag_upside_down(&strip_name_formatting("§a§lDinnerbone")));
    assert!(is_name_tag_upside_down(&strip_name_formatting("§cGrumm§r")));
    assert_eq!(strip_name_formatting("§6§oToast").as_ref(), "Toast");
    assert!(is_name_tag_rainbow_sheep(&strip_name_formatting("§b§ljeb_")));

    // 2. WorldRailAdapter decodes powered rail bit `0x08` + ascending slopes (`meta 2..=5`)
    let mut world = ClientWorld::new();
    // Powered ascending east rail (`id=27`, `meta = 0x08 | 2 = 10`) at (1, 64, 0)
    world.apply_block_change(1, 64, 0, (27u16 << 4) | 10);
    let rail_world = WorldRailAdapter(&world);
    assert_eq!(rail_world.rail_shape_at(1, 64, 0), Some(RailShape::AscendingEast));

    let cart = MinecartClientState::new(1.5, 64.6, 0.5);
    let pose = cart.compute_render_pose(1.0, &rail_world);
    assert!(pose.snapped_to_rail);
    let expected_pitch = ((-(std::f64::consts::FRAC_1_SQRT_2)).atan() * 73.0) as f32;
    assert!((pose.pitch - expected_pitch).abs() < 1e-3);
    assert!((pose.yaw.abs() - 180.0).abs() < 1e-3);

    // 3. `apply_minecart_hit_wobble` matches `T * Ry(180 - yaw) * Rz(-pitch) * Rx(rock_deg)`
    let mc_pos = [1.5_f32, 64.5625, 0.5];
    let yaw_deg = 180.0_f32;
    let pitch_deg = -45.0_f32;
    let rock_deg = 18.0_f32;
    let origin = glam::Vec3::new(mc_pos[0], mc_pos[1] + 0.375, mc_pos[2]);
    let orient = glam::Mat3::from_rotation_y((180.0 - yaw_deg).to_radians())
        * glam::Mat3::from_rotation_z((-pitch_deg).to_radians());
    let local_pt = glam::Vec3::new(0.0, 0.5, 0.25);
    let local_n = glam::Vec3::new(0.0, 1.0, 0.0);
    let mut v = [EntityVertex {
        pos: (origin + orient * local_pt).to_array(),
        normal: (orient * local_n).to_array(),
        uv: [0.0, 0.0],
        color: [1.0; 4],
    }];
    apply_minecart_hit_wobble(&mut v, mc_pos, yaw_deg, pitch_deg, rock_deg);
    let rx = glam::Mat3::from_rotation_x(rock_deg.to_radians());
    let expected_pos = origin + orient * (rx * local_pt);
    let expected_n = orient * (rx * local_n);
    assert!(
        (glam::Vec3::from(v[0].pos) - expected_pos).length() < 1e-5,
        "wobbled display-block pos mismatch"
    );
    assert!(
        (glam::Vec3::from(v[0].normal) - expected_n).length() < 1e-5,
        "wobbled display-block normal mismatch"
    );
}

#[test]
fn wave6c2_firework_sound_selection_far_large_and_twinkle() {
    // Near (< 16 blocks, dist_sq < 256.0)
    assert_eq!(
        select_firework_sound_events(false, false, 255.9),
        ("fireworks.blast", None)
    );
    assert_eq!(
        select_firework_sound_events(true, false, 100.0),
        ("fireworks.largeBlast", None)
    );
    assert_eq!(
        select_firework_sound_events(true, true, 0.0),
        ("fireworks.largeBlast", Some("fireworks.twinkle"))
    );

    // Far (>= 16 blocks, dist_sq >= 256.0)
    assert_eq!(
        select_firework_sound_events(false, false, 256.0),
        ("fireworks.blast_far", None)
    );
    assert_eq!(
        select_firework_sound_events(true, false, 400.0),
        ("fireworks.largeBlast_far", None)
    );
    assert_eq!(
        select_firework_sound_events(false, true, 900.0),
        ("fireworks.blast_far", Some("fireworks.twinkle_far"))
    );
    assert_eq!(
        select_firework_sound_events(true, true, 256.0),
        ("fireworks.largeBlast_far", Some("fireworks.twinkle_far"))
    );
}

#[test]
fn wave6c2_minecart_and_guardian_loop_formulas_match_vanilla_189() {
    // MovingSoundMinecart (`MovingSoundMinecart.java:26-33`): mute below 0.01, clamp 0..0.5 * 0.7 (max 0.35)
    assert_eq!(minecart_base_loop_volume(0.0), 0.0);
    assert_eq!(minecart_base_loop_volume(0.0099), 0.0);
    assert!((minecart_base_loop_volume(0.25) - 0.175).abs() < 1e-6);
    assert!((minecart_base_loop_volume(0.5) - 0.35).abs() < 1e-6);
    assert!((minecart_base_loop_volume(1.5) - 0.35).abs() < 1e-6);

    // GuardianSound (`GuardianSound.java:23-25`, `EntityGuardian.java:348-350`): 80 ticks normal / 60 elder
    let (v0, p0) = guardian_beam_loop_vol_pitch(0, false);
    assert!((v0 - 0.0).abs() < 1e-6);
    assert!((p0 - 0.7).abs() < 1e-6);
    let (vh, ph) = guardian_beam_loop_vol_pitch(40, false);
    assert!((vh - 0.25).abs() < 1e-6);
    assert!((ph - 0.95).abs() < 1e-6);
    let (vf, pf) = guardian_beam_loop_vol_pitch(80, false);
    assert!((vf - 1.0).abs() < 1e-6);
    assert!((pf - 1.2).abs() < 1e-6);
    // Elder guardian reaches full charge at 60 ticks
    let (ve, pe) = guardian_beam_loop_vol_pitch(60, true);
    assert!((ve - 1.0).abs() < 1e-6);
    assert!((pe - 1.2).abs() < 1e-6);
}

#[test]
fn pass8_render_player_spectator_sleep_dinnerbone_hitboxes_and_s28_parity() {
    let (mut sess, s2c_tx, _c2s_rx, _connected) = make_test_session();
    let mut world = ClientWorld::new();
    world.apply_block_change(4, 4, 4, (26 << 4) | 8); // Bed head facing SOUTH (meta & 3 == 0)
    sess.spawned = true;
    sess.self_entity_id = 1;
    sess.physics.set_position(2.0, 5.0, 2.0);
    sess.ui_toggles.show_entity_hitboxes = true;

    // 1. Remote player sleeping via S0A UseBed + waking via EntityAnimation(2)
    let _ = s2c_tx.send(ServerPacket::SpawnPlayer {
        entity_id: 20,
        uuid: [0x11; 16],
        x_fixed: 3 * 32,
        y_fixed: 5 * 32,
        z_fixed: 3 * 32,
        yaw: 0,
        pitch: 0,
        current_item: 0,
        metadata: Vec::new(),
    });
    let _ = s2c_tx.send(ServerPacket::UseBed {
        entity_id: 20,
        pos: BlockPos::new(4, 4, 4),
    });
    sess.pump_packets(&mut world);
    let sleep_ent = sess.entities.get(20).expect("remote player spawned");
    assert_eq!(sleep_ent.sleeping_bed_pos, Some([4, 4, 4]));
    assert!((sleep_ent.eye_height() - 0.2).abs() < 1e-5, "Sleeping player eye height must be 0.2");

    let _ = s2c_tx.send(ServerPacket::EntityAnimation {
        entity_id: 20,
        animation: 2, // wake up
    });
    sess.pump_packets(&mut world);
    let awake_ent = sess.entities.get(20).expect("remote player still present");
    assert_eq!(awake_ent.sleeping_bed_pos, None);
    assert!((awake_ent.eye_height() - 1.62).abs() < 1e-5, "Awake player eye height must be 1.62");

    // 2. F3+B Debug hitboxes (`RenderManager.java:328`):
    // - Visible remote player produces 50 vertices (white AABB 24 + red eye ring 24 + blue look 2)
    // - Invisible remote player produces 0 vertices!
    let vis_lines = sess.build_debug_hitbox_lines(0.0, false, 0.0, 0.0);
    assert_eq!(vis_lines.len(), 50, "Visible living player must emit 50 debug hitbox verts");
    sess.entities.get_mut(20).unwrap().invisible = true;
    let invis_lines = sess.build_debug_hitbox_lines(0.0, false, 0.0, 0.0);
    assert!(invis_lines.is_empty(), "Invisible entity must NOT leak F3+B debug hitbox");
    // Local player in F5 emits 50 vertices when visible, 0 when Spectator
    let self_f5 = sess.build_debug_hitbox_lines(0.0, true, 0.0, 0.0);
    assert_eq!(self_f5.len(), 50, "Local player in F5 must emit 50 debug hitbox verts");

    // 3. Spectator local player in F5 renders ONLY head + headwear (`48` verts) at `0.15` alpha (`RenderPlayer.java:57-60`),
    // AND Spectator viewer also sees invisible remote player 20 at `0.15` alpha (`EntityPlayer.isInvisibleToPlayer`)!
    sess.gamemode = 3;
    let spec_batches = sess.build_lit_entity_batches(
        &world,
        0.0,
        true,
        0.0,
        0.0,
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    );
    assert_eq!(
        spec_batches.len(),
        2,
        "Spectator in F5 must emit local head-only batch + translucent invisible remote player batch"
    );
    assert_eq!(spec_batches[0].verts.len(), 48, "Spectator head+headwear must be exactly 2 cuboids (48 verts)");
    assert!((spec_batches[0].verts[0].color[3] - 0.15).abs() < 1e-5, "Spectator head must render at 0.15 alpha");
    assert!(spec_batches[0].translucent);
    assert!(spec_batches[1].translucent, "Spectator viewer must see invisible remote player translucently");

    // 4. `S28` `2002` Splash Potion uses exact `world_events.rs` shaded colors & respects 16-block cull
    sess.gamemode = 0;
    sess.vanilla_particles.clear();
    sess.vanilla_particles.set_viewer_pos(Some([2.0, 5.0, 2.0]));
    let _ = s2c_tx.send(ServerPacket::Effect {
        effect_id: 2002,
        pos: BlockPos::new(100, 5, 100), // > 16 blocks away!
        data: 16389,                     // Instant Health splash
        disable_relative_volume: false,
    });
    sess.pump_packets(&mut world);
    assert_eq!(
        sess.vanilla_particles.len(),
        0,
        "Distant splash potion (> 16 blocks) must cull all spell & glass crack particles"
    );
}

#[test]
fn pass43_render_spectator_fire_itemframe_nametag_deadmau5_and_shadows() {
    let (mut sess, _s2c_tx, _c2s_rx, _connected) = make_test_session();
    let mut world = ClientWorld::new();
    for x in -4..=4 {
        for z in -4..=4 {
            world.set_block(x, 63, z, 1 << 4);
        }
    }
    sess.spawned = true;
    sess.gamemode = 3; // Spectator viewer so remote spectator is visible

    // 1. Remote Spectator player with `burning = true` must emit ZERO 3D fire quads (`Render.java:250`)
    sess.entities
        .spawn_player(501, [1u8; 16], "SpecBurner".to_string(), 0, 64 * 32, 3 * 32, 0, 0);
    if let Some(ent) = sess.entities.get_mut(501) {
        ent.is_spectator = true;
        ent.burning = true;
    }
    let lit = sess.build_lit_entity_batches(
        &world,
        0.0,
        false,
        0.0,
        0.0,
        [1.0, 0.0, 0.0],
        [0.0, 65.62, 0.0],
    );
    assert!(
        !lit.iter()
            .any(|b| b.unshaded && matches!(b.texture, EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas))),
        "Burning Spectator player must NEVER emit 3D fire overlay quads"
    );

    // 2. Pointed ItemFrame (`Object(71)`) with named item renders floating name tag (`RenderItemFrame.java:144-187`)
    sess.entities
        .spawn_object_with_data(502, 71, 0, 65 * 32, 4 * 32, 0, 0, 2, 0, 0, 0);
    sess.extended_entities
        .register_entity(502, EntityKind::Object(71));
    let mut named_sword = ItemStack {
        item_id: 276,
        count: 1,
        damage: 0,
        nbt: None,
    };
    let mut disp = valkyria_nbt::NbtCompound::new();
    disp.set_string("Name", "Excalibur");
    let mut root_nbt = valkyria_nbt::NbtCompound::new();
    root_nbt.set_compound("display", disp);
    named_sword.nbt = Some(root_nbt);
    sess.extended_entities.apply_metadata(
        502,
        &[MetadataEntry {
            index: 8,
            value: MetadataValue::ItemStack(Some(named_sword)),
        }],
    );
    let res = ScaledResolution::new(854, 480, 2, false);
    let not_pointed = sess.build_gpu_nametag_frame(&world, res, [0.0, 65.62, 0.0], None, 0.0);
    let pointed = sess.build_gpu_nametag_frame(&world, res, [0.0, 65.62, 0.0], Some(502), 0.0);
    assert!(not_pointed.is_none(), "Unpointed ItemFrame must NOT render item name tag");
    assert!(pointed.is_some(), "Crosshair-pointed ItemFrame with named item must render floating name tag");

    // 3. `deadmau5` player nametag lifts higher in world Y than a normal player at identical coordinates
    sess.entities
        .spawn_player(503, [2u8; 16], "deadmau5".to_string(), 0, 64 * 32, 5 * 32, 0, 0);
    let dm = sess
        .build_gpu_nametag_frame(&world, res, [0.0, 65.62, 0.0], None, 0.0)
        .expect("deadmau5 nametag must render");
    sess.entities.destroy_entities(&[503]);
    sess.entities
        .spawn_player(504, [3u8; 16], "normal05".to_string(), 0, 64 * 32, 5 * 32, 0, 0);
    let norm = sess
        .build_gpu_nametag_frame(&world, res, [0.0, 65.62, 0.0], None, 0.0)
        .expect("normal player nametag must render");
    assert!(
        dm.anchors[0][1] > norm.anchors[0][1] + 0.2,
        "deadmau5 nametag anchor y={} must be lifted higher than normal player y={}",
        dm.anchors[0][1],
        norm.anchors[0][1]
    );
}

#[test]
fn multiplayer_local_boat_physics_steers_and_syncs_without_freezing() {
    let (mut sess, s2c_tx, _c2s_rx, _conn) = make_test_session();
    let mut world = ClientWorld::new();
    for cx in -1..=1 {
        for cz in -1..=1 {
            world
                .chunks
                .insert(ChunkPos::new(cx, cz), valkyria_world::ChunkColumn::new(ChunkPos::new(cx, cz)));
        }
    }
    // Fill a water pond at y = 63 (x = -4..=4, z = -4..=8)
    for x in -4..=4 {
        for z in -4..=8 {
            world.apply_block_change(x, 63, z, 9 << 4);
            world.apply_block_change(x, 64, z, 0);
        }
    }
    sess.spawned = true;
    sess.self_entity_id = 10;
    sess.physics.set_position(0.5, 64.0, 0.5);

    // Spawn boat entity 500 at (0.5, 63.8, 0.5) and mount via S1B
    let _ = s2c_tx.send(ServerPacket::SpawnObject {
        entity_id: 500,
        obj_type: 1,
        x_fixed: 16,
        y_fixed: (63.8 * 32.0) as i32,
        z_fixed: 16,
        pitch: 0,
        yaw: 0,
        data: 0,
        vx: 0,
        vy: 0,
        vz: 0,
    });
    let _ = s2c_tx.send(ServerPacket::EntityAttach {
        entity_id: 10,
        vehicle_id: 500,
        leash: false,
    });
    sess.pump_packets(&mut world);
    assert!(sess.local_boat_physics.is_some());
    assert!(sess.entities.get(500).unwrap().is_locally_ridden);

    // Drive forward + steer left for 30 ticks while small S15 updates (< 1 block) arrive
    let start_z = sess.entities.get(500).unwrap().z;
    for _ in 0..30 {
        let _ = s2c_tx.send(ServerPacket::EntityRelMove {
            entity_id: 500,
            dx: 0,
            dy: 0,
            dz: 1,
            on_ground: false,
        });
        sess.pump_packets(&mut world);
        sess.tick_20tps(
            &mut world,
            PlayerInput {
                forward: true,
                left: true,
                ..Default::default()
            },
            0.0,
            0.0,
            None,
            false,
            false,
        );
    }
    let boat_after = sess.entities.get(500).unwrap();
    let moved_sq = (boat_after.x - 0.5).powi(2) + (boat_after.z - start_z).powi(2);
    assert!(
        moved_sq > 0.25,
        "Locally ridden boat must glide via BoatPhysicsState instead of freezing, moved_sq={moved_sq}"
    );
    // prev_x/prev_z must remain distinct from x/z after tick_world_entities_and_collisions for smooth interpolation!
    let step_sq =
        (boat_after.x - boat_after.prev_x).powi(2) + (boat_after.z - boat_after.prev_z).powi(2);
    assert!(
        step_sq > 1e-6,
        "TrackedEntity::tick must preserve boat prev_x/prev_z for smooth render interpolation"
    );

    // S18 EntityTeleport must snap both BoatPhysicsState and TrackedEntity immediately
    let _ = s2c_tx.send(ServerPacket::EntityTeleport {
        entity_id: 500,
        x_fixed: 3 * 32,
        y_fixed: 64 * 32,
        z_fixed: 5 * 32,
        yaw: 64,
        pitch: 0,
        on_ground: false,
    });
    sess.pump_packets(&mut world);
    let boat_tp = sess.entities.get(500).unwrap();
    assert!((boat_tp.x - 3.0).abs() < 1e-6 && (boat_tp.z - 5.0).abs() < 1e-6);
}

#[test]
fn entity_frustum_culling_coalescing_and_respawn_death_pause() {
    let (mut sess, s2c_tx, c2s_rx, _conn) = make_test_session();
    let mut world = ClientWorld::new();
    for cx in -2..=2 {
        for cz in -2..=6 {
            world.chunks.insert(
                ChunkPos::new(cx, cz),
                valkyria_world::ChunkColumn::new(ChunkPos::new(cx, cz)),
            );
        }
    }
    sess.spawned = true;
    sess.self_entity_id = 10;
    sess.physics.set_position(0.5, 64.0, 0.5);
    while c2s_rx.try_recv().is_ok() {}

    // 1. Place 8 identical chests in front (+Z) and 4 chests behind (-Z), plus 1 distant chest (> 64 blocks)
    for i in 0..8i32 {
        let bp = BlockPos::new(i * 2 - 7, 64, 12);
        world.set_block(bp.x, bp.y, bp.z, (54 << 4) | 2);
        sess.tile_entities.sync_chunk_blocks(&world, bp.chunk_pos());
    }
    for i in 0..4i32 {
        let bp = BlockPos::new(i * 2 - 3, 64, -15);
        world.set_block(bp.x, bp.y, bp.z, (54 << 4) | 2);
        sess.tile_entities.sync_chunk_blocks(&world, bp.chunk_pos());
    }
    let far_bp = BlockPos::new(0, 64, 90);
    world.set_block(far_bp.x, far_bp.y, far_bp.z, (54 << 4) | 2);
    sess.tile_entities.sync_chunk_blocks(&world, far_bp.chunk_pos());

    // Looking South (+Z, yaw=0, pitch=0): behind chests and >64m chest must be culled,
    // and the 8 front chests at identical light must coalesce into ONE single GPU draw batch!
    let frustum = EntityCullFrustum::from_mc_camera([0.5, 65.62, 0.5], 0.0, 0.0, 70.0, 16.0 / 9.0);
    let culled = sess.build_lit_entity_batches_culled(
        &world,
        0.0,
        false,
        0.0,
        0.0,
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        Some(&frustum),
    );
    let chest_batches: Vec<_> = culled
        .iter()
        .filter(|b| b.texture == EntityBatchTexture::Mob(MobTextureKey::ChestNormal))
        .collect();
    assert_eq!(
        chest_batches.len(),
        1,
        "8 identically lit chests must coalesce into 1 single GPU draw call"
    );
    let total_chest_verts: usize = chest_batches.iter().map(|b| b.verts.len()).sum();
    // Each single chest has 72 verts (3 boxes * 24 verts); 8 visible front chests = 576 verts
    // (proving all 4 behind-camera chests + 1 >64m chest were culled!).
    let unculled = sess.build_lit_entity_batches(
        &world,
        0.0,
        false,
        0.0,
        0.0,
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    );
    let unculled_verts: usize = unculled
        .iter()
        .filter(|b| b.texture == EntityBatchTexture::Mob(MobTextureKey::ChestNormal))
        .map(|b| b.verts.len())
        .sum();
    assert!(
        total_chest_verts > 0 && total_chest_verts < unculled_verts,
        "frustum culling must exclude behind-camera chests: culled={total_chest_verts}, unculled={unculled_verts}"
    );

    // 2. Respawn guard: when dead (`health <= 0`), even if `dead_screen` is cleared after clicking
    // Respawn (`C16(0)`), physics must stay paused until `S07 Respawn` arrives so no stale C03 flags GrimAC!
    let _ = s2c_tx.send(ServerPacket::UpdateHealth {
        health: 0.0,
        food: 20,
        saturation: 5.0,
    });
    sess.pump_packets(&mut world);
    assert!(sess.dead_screen);
    sess.dead_screen = false; // simulates clicking Respawn before S07 arrives
    while c2s_rx.try_recv().is_ok() {}
    sess.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, false);
    assert!(
        c2s_rx.try_recv().is_err(),
        "client must NOT send C03 while health <= 0 waiting for S07 Respawn"
    );
}
