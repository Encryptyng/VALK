//! Resource packs, profile settings and optional visual features.
use super::*;

#[test]
fn wave10_p0_4_s48_resource_pack_modes_level_and_generation_cancel() {
    let (mut sess, _s2c_tx, c2s_rx, _conn) = make_test_session();
    let drain_c19 = |rx: &std::sync::mpsc::Receiver<ClientPacket>| -> Vec<(String, i32)> {
        let mut out = Vec::new();
        while let Ok(pkt) = rx.try_recv() {
            if let ClientPacket::ResourcePackStatus { hash, result } = pkt {
                out.push((hash, result));
            }
        }
        out
    };

    // 1. Disabled -> immediately C19(DECLINED = 1), no prompt, no worker
    sess.server_resource_pack_mode = ServerResourcePackMode::Disabled;
    sess.handle_resource_pack_send_with_saves_dir(
        "https://example.com/pack.zip".to_owned(),
        "hash_disabled".to_owned(),
        Path::new("saves"),
    );
    assert_eq!(drain_c19(&c2s_rx), vec![("hash_disabled".to_owned(), 1)]);
    assert!(sess.pending_resource_pack_prompt.is_none());
    assert!(sess.server_pack_rx.is_none());

    // 2. Enabled + non-HTTP(S) URL -> FAILED_DOWNLOAD (2) WITHOUT prior ACCEPTED (3)!
    sess.server_resource_pack_mode = ServerResourcePackMode::Enabled;
    sess.handle_resource_pack_send_with_saves_dir(
        "ftp://example.com/pack.zip".to_owned(),
        "hash_ftp".to_owned(),
        Path::new("saves"),
    );
    assert_eq!(drain_c19(&c2s_rx), vec![("hash_ftp".to_owned(), 2)]);
    assert!(sess.server_pack_rx.is_none());

    // 3. level:// missing pack -> FAILED_DOWNLOAD (2) WITHOUT prior ACCEPTED (3)!
    sess.handle_resource_pack_send_with_saves_dir(
        "level://nonexistent_world/resources.zip".to_owned(),
        "hash_level_missing".to_owned(),
        Path::new("saves"),
    );
    assert_eq!(drain_c19(&c2s_rx), vec![("hash_level_missing".to_owned(), 2)]);

    // 4. Prompt mode + valid HTTPS -> opens YesNo dialog; declining sends DECLINED (1) and switches to Disabled
    sess.server_resource_pack_mode = ServerResourcePackMode::Prompt;
    sess.handle_resource_pack_send_with_saves_dir(
        "https://example.com/prompt.zip".to_owned(),
        "hash_prompt".to_owned(),
        Path::new("saves"),
    );
    assert!(sess.pending_resource_pack_prompt.is_some());
    assert!(drain_c19(&c2s_rx).is_empty());
    sess.handle_resource_pack_prompt_decision(false);
    assert!(sess.pending_resource_pack_prompt.is_none());
    assert_eq!(sess.server_resource_pack_mode, ServerResourcePackMode::Disabled);
    assert_eq!(
        sess.pending_server_pack_mode_update,
        Some(ServerResourcePackMode::Disabled)
    );
    assert_eq!(drain_c19(&c2s_rx), vec![("hash_prompt".to_owned(), 1)]);

    // 5. Superseded generation result in server_pack_rx is cleanly ignored
    let mut world = ClientWorld::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let stale_gen = sess.server_pack_gen;
    sess.server_pack_gen = stale_gen.wrapping_add(1);
    let _ = tx.send(Ok((PathBuf::from("stale.zip"), "hash_stale".to_owned())));
    sess.server_pack_rx = Some((stale_gen, rx));
    sess.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, false);
    assert!(sess.active_server_pack.is_none());
    assert!(sess.pending_server_pack_apply.is_none());
    assert!(drain_c19(&c2s_rx).is_empty());
}

#[test]
fn wave10_part_a_christmas_chests_startup_tab_heads_and_biome_particle_tints() {
    // 1. Christmas chests (Dec 24-26): non-trapped single/double use ChestChristmas*
    assert_eq!(
        chest_tile_entity_texture(false, false, true),
        EntityBatchTexture::Extra(ExtraEntityTexture::ChestChristmas)
    );
    assert_eq!(
        chest_tile_entity_texture(true, false, true),
        EntityBatchTexture::Extra(ExtraEntityTexture::ChestChristmasDouble)
    );
    assert_eq!(
        chest_tile_entity_texture(false, false, false),
        EntityBatchTexture::Mob(MobTextureKey::ChestNormal)
    );
    assert_eq!(
        chest_tile_entity_texture(true, false, false),
        EntityBatchTexture::Extra(ExtraEntityTexture::DoubleChest)
    );

    // 2. Startup apply_cached_pack_overlays refreshes TAB_HEAD_STEVE & TAB_HEAD_ALEX + biome colormaps
    let (mut sess, _s2c_tx, _c2s_rx, _conn) = make_test_session();
    let custom_steve = RgbaTexture {
        width: 64,
        height: 64,
        rgba: vec![0xAAu8; 64 * 64 * 4],
    };
    let custom_alex = RgbaTexture {
        width: 64,
        height: 64,
        rgba: vec![0xBBu8; 64 * 64 * 4],
    };
    let mut grass_rgba = vec![0u8; 256 * 256 * 4];
    let mut foliage_rgba = vec![0u8; 256 * 256 * 4];
    for px in grass_rgba.chunks_exact_mut(4) {
        px.copy_from_slice(&[100, 200, 50, 255]);
    }
    for px in foliage_rgba.chunks_exact_mut(4) {
        px.copy_from_slice(&[50, 150, 220, 255]);
    }
    let custom_cm = BiomeColormaps {
        grass: RgbaTexture {
            width: 256,
            height: 256,
            rgba: grass_rgba,
        },
        foliage: RgbaTexture {
            width: 256,
            height: 256,
            rgba: foliage_rgba,
        },
        missing_entries: Vec::new(),
    };
    let prev_global = crate::item_icons::active_biome_colormaps();
    sess.apply_cached_pack_overlays(crate::session::PackOverlays {
        biome_colormaps: Some(custom_cm),
        skin_steve: Some(custom_steve),
        skin_alex: Some(custom_alex),
        ..Default::default()
    });
    assert!(sess.uploaded_ui_icon_keys.contains(&TAB_HEAD_STEVE_ICON_KEY));
    assert!(sess.uploaded_ui_icon_keys.contains(&TAB_HEAD_ALEX_ICON_KEY));
    let steve_upload = sess
        .pending_keyed_ui_icon_uploads
        .iter()
        .find(|(k, ..)| *k == TAB_HEAD_STEVE_ICON_KEY)
        .expect("steve tab-head queued");
    assert_eq!(steve_upload.3[0], 0xAA);
    let alex_upload = sess
        .pending_keyed_ui_icon_uploads
        .iter()
        .find(|(k, ..)| *k == TAB_HEAD_ALEX_ICON_KEY)
        .expect("alex tab-head queued");
    assert_eq!(alex_upload.3[0], 0xBB);

    // 3. Block-break particles sample live world biome colormap (and Lily Pad = 0x208030)
    let mut world = ClientWorld::new();
    let leaves_oak = 18u16 << 4;
    let (_, unloaded_tint) =
        sess.block_particle_uv_and_tint_at(Some(&world), Some((4, 64, 4)), leaves_oak, Face::Up);
    assert!((unloaded_tint[0] - 50.0 / 255.0).abs() < 1e-4);
    assert!((unloaded_tint[1] - 150.0 / 255.0).abs() < 1e-4);
    assert!((unloaded_tint[2] - 220.0 / 255.0).abs() < 1e-4);

    // Lily Pad in-world particle tint = 0x208030
    let (_, lily_world_tint) =
        sess.block_particle_uv_and_tint_at(Some(&world), Some((4, 64, 4)), 111u16 << 4, Face::Up);
    assert!((lily_world_tint[0] - 0x20 as f32 / 255.0).abs() < 1e-4);
    assert!((lily_world_tint[1] - 0x80 as f32 / 255.0).abs() < 1e-4);
    assert!((lily_world_tint[2] - 0x30 as f32 / 255.0).abs() < 1e-4);

    // Loaded Swampland chunk (biome 6) overrides oak leaves to exact swamp foliage #6A7039!
    world.set_block(4, 64, 4, leaves_oak);
    if let Some(col) = world.chunks.get_mut(&ChunkPos::new(0, 0)) {
        col.biomes.fill(6);
    }
    let (_, swamp_tint) =
        sess.block_particle_uv_and_tint_at(Some(&world), Some((4, 64, 4)), leaves_oak, Face::Up);
    assert!((swamp_tint[0] - 0x6A as f32 / 255.0).abs() < 1e-3);
    assert!((swamp_tint[1] - 0x70 as f32 / 255.0).abs() < 1e-3);
    assert!((swamp_tint[2] - 0x39 as f32 / 255.0).abs() < 1e-3);

    set_active_biome_colormaps(prev_global);
}

#[test]
fn visuals_classic_actions_change_the_pose_only_on_opt_in() {
    use valkyria_models::held_item_3d::{FirstPersonHeldItemState, first_person_held_item_transform};
    for (item_id, is_blocking_sword, eat_ticks_remaining, bow_pull_progress) in [
        (276, true, 0., 0.), (260, false, 14., 0.), (261, false, 0., 0.65), (346, false, 0., 0.),
    ] {
        let mut state = FirstPersonHeldItemState {
            item_id, is_blocking_sword, eat_ticks_remaining, bow_pull_progress,
            swing_progress: 0.32, ..Default::default()
        };
        let original = first_person_held_item_transform(&state);
        state.classic_pose = true;
        let classic = first_person_held_item_transform(&state);
        assert!(classic.is_finite() && classic != original);
        state.classic_pose = false;
        assert_eq!(first_person_held_item_transform(&state), original);
    }
}

#[test]
fn visuals_shake_zero_preserves_other_camera_effects() {
    use valkyria_render::camera_fx::CameraFxState;
    let mut fx = CameraFxState {
        hurt_time: 8., max_hurt_time: 10., attacked_at_yaw: 23.,
        bob_view: true, camera_yaw: 0.1, distance_walked: 1.25, ..Default::default()
    };
    let original = fx.view_fx_matrix(0.5);
    fx.hurt_roll_scale = 0.;
    let disabled = fx.view_fx_matrix(0.5);
    assert_ne!(original, disabled);
    fx.hurt_time = 0.;
    assert_eq!(disabled, fx.view_fx_matrix(0.5));
    assert_ne!(disabled, glam::Mat4::IDENTITY);
}

#[test]
fn visuals_profile_colors_and_animation_reset_without_packets() {
    use valkyria_ui::overlay_state::{ModId, OverlayProfile};
    let (mut session, _server, _client, _connected) = make_test_session();
    let mut profile = OverlayProfile::default_profile();
    for id in [ModId::DamageTint, ModId::OldAnimations, ModId::GlintCustomizer] {
        profile.get_mut(id).enabled = true;
    }
    profile.get_mut(ModId::DamageTint).effects.color = [0, 255, 0];
    profile.get_mut(ModId::DamageTint).effects.strength = 50;
    profile.get_mut(ModId::GlintCustomizer).effects.glint_speed = 0;
    session.visuals.sync(&profile, 1., 5, true);
    assert_eq!(session.visuals.damage, Some([0., 1., 0., 0.5]));
    assert_eq!(session.visuals.glint.unwrap().speed, 0.);
    assert_eq!(session.visuals.classic.swing(8, 0., 6., 0.), 0.5);
    assert_eq!(session.swing_ticks, 0);
    session.visuals.sync(&OverlayProfile::default_profile(), 2., 6, false);
    assert!(session.visuals.damage.is_none() && session.visuals.glint.is_none());
    assert_eq!(session.visuals.classic.swing(8, 0., 6., 0.), 0.);
}

#[test]
fn profile_extras_preview_and_disconnect_stay_client_side() {
    use valkyria_ui::overlay_state::{ModId, OverlayProfile};
    use valkyria_ui::screens::{pause_button_rect, PauseAction};
    let (mut session, _server, client, _connected) = make_test_session();
    session.spawned = true;
    session.time_of_day = 24_500;
    let mut profile = OverlayProfile::default_profile();
    for id in [ModId::TimeChanger, ModId::WeatherChanger, ModId::ConfirmDisconnect] {
        profile.get_mut(id).enabled = true;
    }
    profile.get_mut(ModId::TimeChanger).mode = 2;
    profile.get_mut(ModId::WeatherChanger).mode = 1;
    session.extras.sync(&profile, 1, 0);
    assert_eq!(session.visual_time(), 42_000);
    assert_eq!(session.time_of_day, 24_500);
    assert_eq!(session.visual_rain(0.5), 1.);
    assert_eq!(session.visual_thunder(0.5), 0.);
    let res = valkyria_ui::vanilla_hud::calc_gui_scale(1280,720,0);
    for x in [40., 320.] {
        let bundle = session.build_player_preview(res,0.,0.,Some([x,120.,80.,120.])).unwrap();
        let doll = &bundle.0;
        assert_eq!(doll.feet_x_px, x + 40.);
        assert!(!doll.verts.is_empty());
    }
    session.set_screen(SessionScreen::PauseMenu);
    let (x,y,w,h) = pause_button_rect(res,PauseAction::Disconnect);
    let scale = res.scale_factor as f32;
    let click = |s: &mut GameSession| s.handle_screen_click(res,
        (x+w/2) as f32*scale,(y+h/2) as f32*scale,false,false);
    click(&mut session);
    assert!(!session.quit_requested);
    session.elapsed_secs += 5.;
    click(&mut session);
    assert!(!session.quit_requested);
    click(&mut session);
    assert!(session.quit_requested);
    assert!(client.try_recv().is_err());
}
