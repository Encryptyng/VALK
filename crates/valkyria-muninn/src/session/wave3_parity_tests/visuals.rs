//! Lighting, models, camera effects and particles.
use super::*;

#[test]
fn skull_owner_nbt_extracts_base64_texture_url_and_deterministic_uuid() {
    // Base64 of: {"textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/abc123"}}}
    let b64 = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvYWJjMTIzIn19fQ==";
    let mut tex_entry = NbtCompound::new();
    tex_entry.set_string("Value", b64);
    let mut props = NbtCompound::new();
    props.set_list("textures", vec![NbtTag::Compound(tex_entry)]);
    let mut owner = NbtCompound::new();
    owner.set_string("Id", "069a79f4-44e9-4726-a5be-fca90e38aaf5");
    owner.set_compound("Properties", props);
    let mut root = NbtCompound::new();
    root.set_compound("SkullOwner", owner);

    let (uuid, url) = extract_skull_owner_profile(Some(&root)).expect("skull profile");
    assert_eq!(
        url.as_deref(),
        Some("http://textures.minecraft.net/texture/abc123")
    );
    assert_eq!(uuid, deterministic_url_uuid("http://textures.minecraft.net/texture/abc123"));
    assert_eq!(
        parse_uuid_str("069a79f4-44e9-4726-a5be-fca90e38aaf5"),
        Some([
            0x06, 0x9a, 0x79, 0xf4, 0x44, 0xe9, 0x47, 0x26, 0xa5, 0xbe, 0xfc, 0xa9, 0x0e, 0x38,
            0xaa, 0xf5
        ])
    );
}

#[test]
fn entity_fire_overlay_renders_in_front_of_steve_with_ccw_camera_facing_winding() {
    // Camera right = +X -> camera-toward = R × Up = (1,0,0) × (0,1,0) = (0,0,+1) = +Z.
    let mut verts = Vec::new();
    let mut indices = Vec::new();
    append_entity_fire_overlay(
        [0.0, 64.0, 0.0],
        0.6,
        1.8,
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 1.0],
        [0.0, 0.0, 1.0, 1.0],
        &mut verts,
        &mut indices,
    );
    // Steve (w=0.6, h=1.8, scale=0.84, remaining_h=2.1428) -> 5 stacked layers (20 verts, 30 indices)
    assert_eq!(verts.len(), 20);
    assert_eq!(indices.len(), 30);

    // Every single flame layer must sit strictly IN FRONT OF Steve (`z > 0.0`) and step backward
    // (`z_off -= 0.03 * scale`) per layer, with exact CCW camera-facing winding (`normal = +Z`).
    let mut prev_z = f32::INFINITY;
    for layer in 0..5 {
        let v0 = glam::Vec3::from(verts[layer * 4].pos);
        let v1 = glam::Vec3::from(verts[layer * 4 + 1].pos);
        let v2 = glam::Vec3::from(verts[layer * 4 + 2].pos);
        assert!(v0.z > 0.0, "layer {layer} must sit in front of entity (z={})", v0.z);
        assert!(v0.z < prev_z, "layer {layer} must step back from previous layer");
        prev_z = v0.z;
        let tri_n = (v1 - v0).cross(v2 - v0).normalize();
        assert!(
            tri_n.z > 0.99,
            "layer {layer} triangle winding must face camera (+Z), got {tri_n:?}"
        );
    }
}

#[test]
fn first_person_lowering_stack_uses_its_own_action_after_hotbar_change() {
    for active_id in [261, 297, 335, 276] {
        let (mut session, _tx, _rx, _connection) = make_test_session();
        let mut world = ClientWorld::new();
        session.spawned = true;
        session.gamemode = 0;
        session.food = 10;
        session.inventory.slots[36] = Some(ItemStack::new(1, 1, 0));
        session.inventory.slots[37] = Some(ItemStack::new(active_id, 1, 0));
        session.inventory.slots[38] = Some(ItemStack::new(262, 1, 0));
        session.equipped_item_slot = 0;
        session.item_to_render = session.inventory.slots[36].clone();
        session.prev_equip_progress = 1.0;
        session.equip_progress = 1.0;
        session.select_hotbar(1);
        session.handle_right_click_ex(&mut world, None, None);
        session.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, true);
        assert!(session.usable_items.remaining_ticks() > 0, "active item {active_id}");
        assert_eq!(session.first_person_rendered_item().unwrap().item_id, 1);

        // A stone block should lower normally even if the player is already
        // drawing a bow, eating, drinking or blocking in the new slot.
        session.prev_swing_progress = 2.0 / 6.0;
        session.swing_progress = 3.0 / 6.0;
        let actual = session.build_first_person_pass(0.5, 0.0, 0.0);
        session.usable_items.clear_item_use();
        session.prev_swing_progress = 0.0;
        session.swing_progress = 0.0;
        let idle = session.build_first_person_pass(0.5, 0.0, 0.0);
        assert!(!actual.0.is_empty());
        assert_eq!(actual.0, idle.0, "old stone stack, active item {active_id}");
        assert_eq!(actual.1, idle.1);

        for _ in 0..2 {
            session.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, false);
        }
        assert_eq!(session.first_person_rendered_item().unwrap().item_id, active_id);
    }
}

#[test]
fn builtin_tile_entity_world_textures_cover_all_chests_skulls_and_banners() {
    assert_eq!(
        GameSession::builtin_te_world_texture(BuiltInTileEntity::Chest, 0),
        EntityBatchTexture::Mob(MobTextureKey::ChestNormal)
    );
    assert_eq!(
        GameSession::builtin_te_world_texture(BuiltInTileEntity::TrappedChest, 0),
        EntityBatchTexture::Extra(ExtraEntityTexture::TrappedChest)
    );
    assert_eq!(
        GameSession::builtin_te_world_texture(BuiltInTileEntity::EnderChest, 0),
        EntityBatchTexture::Extra(ExtraEntityTexture::ChestEnder)
    );
    assert_eq!(
        GameSession::builtin_te_world_texture(BuiltInTileEntity::Skull, 0),
        EntityBatchTexture::Mob(MobTextureKey::Skeleton)
    );
    assert_eq!(
        GameSession::builtin_te_world_texture(BuiltInTileEntity::Skull, 1),
        EntityBatchTexture::Extra(ExtraEntityTexture::WitherSkeleton)
    );
    assert_eq!(
        GameSession::builtin_te_world_texture(BuiltInTileEntity::Skull, 2),
        EntityBatchTexture::Mob(MobTextureKey::Zombie)
    );
    assert_eq!(
        GameSession::builtin_te_world_texture(BuiltInTileEntity::Skull, 3),
        EntityBatchTexture::Mob(MobTextureKey::Steve)
    );
    assert_eq!(
        GameSession::builtin_te_world_texture(BuiltInTileEntity::Skull, 4),
        EntityBatchTexture::Mob(MobTextureKey::Creeper)
    );
    assert_eq!(
        GameSession::builtin_te_world_texture(BuiltInTileEntity::Banner, 0),
        EntityBatchTexture::Extra(ExtraEntityTexture::DynamicBanner)
    );
}

#[test]
fn held_banner_nbt_reads_base_color_and_patterns() {
    let mut pat = NbtCompound::new();
    pat.set_string("Pattern", "cbo");
    pat.set_int("Color", 14);
    let mut be = NbtCompound::new();
    be.set_int("Base", 1);
    be.set_list("Patterns", vec![NbtTag::Compound(pat)]);
    let mut root = NbtCompound::new();
    root.insert("BlockEntityTag", NbtTag::Compound(be));
    let stack = ItemStack {
        item_id: 425,
        count: 1,
        damage: 15,
        nbt: Some(root),
    };
    let (base, patterns) = banner_item_base_and_patterns(&stack);
    assert_eq!(base, 1);
    assert_eq!(patterns, vec![("cbo".to_owned(), 14)]);
    assert_ne!(banner_spec_hash(base, &patterns), banner_spec_hash(base, &[]));

    let plain_banner = ItemStack {
        item_id: 425,
        count: 1,
        damage: 4,
        nbt: None,
    };
    assert_eq!(banner_item_base_and_patterns(&plain_banner), (4, Vec::new()));
}

#[test]
fn minimal_particle_filter_preserves_explosions_crits_and_breaks() {
    assert!(is_critical_particle_id(0)); // EXPLOSION_NORMAL
    assert!(is_critical_particle_id(1)); // EXPLOSION_LARGE
    assert!(is_critical_particle_id(2)); // EXPLOSION_HUGE
    assert!(is_critical_particle_id(9)); // CRIT
    assert!(is_critical_particle_id(10)); // CRIT_MAGIC
    assert!(is_critical_particle_id(37)); // BLOCK_CRACK
    assert!(!is_critical_particle_id(24)); // PORTAL
    assert!(!is_critical_particle_id(26)); // FLAME
}

#[test]
fn wave5c_boss_darken_sky_smooth_ramp_and_decay_match_entity_renderer() {
    // Exact vanilla `EntityRenderer.java:289-299`: +0.05/tick up to 1.0, -0.0125/tick down to 0.0.
    let mut m = 0.0_f32;
    for _ in 0..10 {
        m = step_boss_darken_sky(m, true);
    }
    assert!((m - 0.5).abs() < 1e-5, "10 ticks with Wither -> 0.5, got {m}");
    for _ in 0..15 {
        m = step_boss_darken_sky(m, true);
    }
    assert!((m - 1.0).abs() < 1e-6, "clamped at 1.0, got {m}");
    // Decay without Wither: 80 ticks from 1.0 -> 0.0
    for _ in 0..40 {
        m = step_boss_darken_sky(m, false);
    }
    assert!((m - 0.5).abs() < 1e-5, "40 ticks decay -> 0.5, got {m}");
    for _ in 0..45 {
        m = step_boss_darken_sky(m, false);
    }
    assert!(m.abs() < 1e-6, "clamped at 0.0, got {m}");
}

#[test]
fn wave5c_render_arm_pitch_yaw_damping_halves_error_each_tick() {
    // Exact `EntityPlayerSP.java:483-486`: `arm += (target - arm) * 0.5`.
    let mut arm_pitch = 0.0_f32;
    let mut arm_yaw = 10.0_f32;
    arm_pitch = step_render_arm_angle(arm_pitch, 40.0);
    arm_yaw = step_render_arm_angle(arm_yaw, 50.0);
    assert!((arm_pitch - 20.0).abs() < 1e-6);
    assert!((arm_yaw - 30.0).abs() < 1e-6);
    arm_pitch = step_render_arm_angle(arm_pitch, 40.0);
    arm_yaw = step_render_arm_angle(arm_yaw, 50.0);
    assert!((arm_pitch - 30.0).abs() < 1e-6);
    assert!((arm_yaw - 40.0).abs() < 1e-6);
}

#[test]
fn wave5c_block_particle_override_maps_grass_mycelium_podzol_and_tesrs() {
    // Grass (2), Farmland (60), Mycelium (110), Podzol (3:2) -> untinted `"dirt"`
    assert_eq!(block_particle_texture_override(2, 0), Some("dirt"));
    assert_eq!(block_particle_texture_override(110, 0), Some("dirt"));
    assert_eq!(block_particle_texture_override(60, 0), Some("dirt"));
    assert_eq!(block_particle_texture_override(3, 2), Some("dirt"));
    assert_eq!(block_particle_texture_override(3, 0), None);
    // TESRs -> oak planks / obsidian / soul sand
    assert_eq!(block_particle_texture_override(54, 0), Some("planks_oak"));
    assert_eq!(block_particle_texture_override(146, 0), Some("planks_oak"));
    assert_eq!(block_particle_texture_override(63, 0), Some("planks_oak"));
    assert_eq!(block_particle_texture_override(130, 0), Some("obsidian"));
    assert_eq!(block_particle_texture_override(144, 0), Some("soul_sand"));
    assert_eq!(block_particle_texture_override(1, 0), None);
}

#[test]
fn wave5c_pickup_fx_quadratic_three_tick_flight_matches_entity_pickup_fx() {
    let mut fx = PickupFx {
        start_pos: [0.0, 64.0, 0.0],
        collector_eid: 7,
        fallback_target: [3.0, 64.0, 6.0],
        y_offset: 0.5,
        age: 0,
        max_age: 3,
        visual: PickupFxVisual::XpOrb {
            xp_value: 5,
            age_ticks: 0.0,
        },
    };
    let collector = [3.0, 64.0, 6.0];
    // At age=0, partial=0 -> t=0 -> start_pos
    let p0 = fx.interpolated_pos(collector, 0.0);
    assert!((p0[0] - 0.0).abs() < 1e-5);
    assert!((p0[1] - 64.0).abs() < 1e-5);
    assert!((p0[2] - 0.0).abs() < 1e-5);

    // At age=1, partial=0.5 -> t_lin = 1.5/3.0 = 0.5 -> t = 0.25 (quadratic!)
    fx.age = 1;
    let p_mid = fx.interpolated_pos(collector, 0.5);
    assert!((p_mid[0] - 0.75).abs() < 1e-5);
    assert!((p_mid[1] - 64.125).abs() < 1e-5);
    assert!((p_mid[2] - 1.5).abs() < 1e-5);

    // At age=2, partial=1.0 -> t_lin = 1.0 -> collector + (0, 0.5, 0)
    fx.age = 2;
    let p_end = fx.interpolated_pos(collector, 1.0);
    assert!((p_end[0] - 3.0).abs() < 1e-5);
    assert!((p_end[1] - 64.5).abs() < 1e-5);
    assert!((p_end[2] - 6.0).abs() < 1e-5);
}

#[test]
fn wave5c_shadow_full_cube_and_light_brightness_table_and_invisibility_checks() {
    // Exact vanilla `WorldProvider.generateLightBrightnessTable()`
    assert!((light_brightness_table_189(0) - 0.0).abs() < 1e-6);
    assert!((light_brightness_table_189(15) - 1.0).abs() < 1e-6);
    // Non-linear curve: level 7 -> f = 8/15 -> (7/15) / (24/15 + 1) = 7 / 39 ≈ 0.179487
    assert!((light_brightness_table_189(7) - (7.0 / 39.0)).abs() < 1e-5);

    // Full cubes receive drop shadows; slabs, stairs, fences, walls, snow, carpets, chests, enchanting tables do NOT
    assert!(is_full_cube_for_shadow(1, true));   // Stone
    assert!(is_full_cube_for_shadow(2, true));   // Grass
    assert!(is_full_cube_for_shadow(43, true));  // Double stone slab
    assert!(!is_full_cube_for_shadow(44, true)); // Stone slab
    assert!(!is_full_cube_for_shadow(53, true)); // Oak stairs
    assert!(!is_full_cube_for_shadow(54, true)); // Chest
    assert!(!is_full_cube_for_shadow(78, true)); // Snow layer
    assert!(!is_full_cube_for_shadow(85, true)); // Fence
    assert!(!is_full_cube_for_shadow(116, true)); // Enchantment table
    assert!(!is_full_cube_for_shadow(130, true)); // Ender chest
    assert!(!is_full_cube_for_shadow(139, true)); // Cobblestone wall
    assert!(!is_full_cube_for_shadow(146, true)); // Trapped chest
    assert!(!is_full_cube_for_shadow(171, true)); // Carpet
    assert!(!is_full_cube_for_shadow(0, false));  // Air

    // Invisibility logic: Potion ID 14 OR metadata invisible flag
    let mut potions = PotionEffects::new();
    assert!(!potions.has_effect(14));
    potions.add_effect(ActivePotionEffect::new(14, 0, 200, true));
    assert!(potions.has_effect(14));

    // Particle 41 (`MobAppearance`) always passes critical filter even under Minimal particles
    assert!(is_critical_particle_id(41));

    // Tab head sentinel keys are distinct from each other and from salted player UUID keys
    let sample_uuid = [0x12u8; 16];
    let ukey = tab_head_ui_icon_key(sample_uuid);
    assert_ne!(TAB_HEAD_STEVE_ICON_KEY, TAB_HEAD_ALEX_ICON_KEY);
    assert_ne!(ukey, TAB_HEAD_STEVE_ICON_KEY);
    assert_ne!(ukey, TAB_HEAD_ALEX_ICON_KEY);
}

#[test]
fn wave6c2_rain_precip_height_detects_roof_vs_open_sky() {
    let mut world = ClientWorld::new();
    world.apply_block_change(0, 63, 0, 2 << 4); // Grass ground at y=63
    let (precip_open, bid_open) = column_precip_height(&world, 0, 0);
    assert_eq!((precip_open, bid_open), (64, 2));
    // Player feet at y=64 under open sky: precip_open (64) > 64 is FALSE -> outdoor!
    assert!(!(precip_open > 64));

    world.apply_block_change(0, 66, 0, 1 << 4); // Stone roof at y=66
    let (precip_roofed, bid_roofed) = column_precip_height(&world, 0, 0);
    assert_eq!((precip_roofed, bid_roofed), (67, 1));
    // Exact EntityRenderer.java:1257: hit_y = (67 - 1) + 0.1 = 66.1 > 64 + 1 && 67 > 64 -> muffled!
    let hit_y = (precip_roofed - 1) as f64 + 0.1;
    assert!(hit_y > (64 + 1) as f64 && precip_roofed > 64);
}

#[test]
fn wave9_beacon_extension_projectile_flags_xp_light_and_falling_block_zfight_guard() {
    // 1. Beacon 40-tick smooth extension ramp vs already-active chunk load default `1.0`
    let mut te_store = TileEntityStore::new();
    let loaded_active = BlockPos::new(0, 64, 0);
    let activating = BlockPos::new(10, 64, 0);
    te_store.insert(
        loaded_active,
        TileEntityData::Beacon {
            active: true,
            levels: 4,
            primary_effect: 1,
            secondary_effect: 0,
            beam_color: [1.0, 1.0, 1.0],
        },
    );
    te_store.insert(
        activating,
        TileEntityData::Beacon {
            active: false,
            levels: 0,
            primary_effect: 0,
            secondary_effect: 0,
            beam_color: [1.0, 1.0, 1.0],
        },
    );
    let mut scales = HashMap::new();
    step_beacon_beam_scales(&mut scales, &te_store);
    assert_eq!(scales.get(&loaded_active), Some(&(1.0, 1.0)));
    assert_eq!(scales.get(&activating), Some(&(0.0, 0.0)));

    // Activate second beacon and step 40 ticks: reaches exact 1.0 at tick 40!
    te_store.insert(
        activating,
        TileEntityData::Beacon {
            active: true,
            levels: 1,
            primary_effect: 1,
            secondary_effect: 0,
            beam_color: [1.0, 1.0, 1.0],
        },
    );
    step_beacon_beam_scales(&mut scales, &te_store);
    let (p1, c1) = scales[&activating];
    assert!((p1 - 0.0).abs() < 1e-6 && (c1 - 0.025).abs() < 1e-6);
    for _ in 1..40 {
        step_beacon_beam_scales(&mut scales, &te_store);
    }
    assert!((scales[&activating].1 - 1.0).abs() < 1e-5);

    // 2. Projectile fullbright (63, 64, 72) & enchantment glint (75, effect-bearing 73)
    assert_eq!(projectile_fullbright_and_glint(63, 0), (true, false));
    assert_eq!(projectile_fullbright_and_glint(64, 0), (true, false));
    assert_eq!(projectile_fullbright_and_glint(72, 0), (true, false));
    assert_eq!(projectile_fullbright_and_glint(75, 0), (false, true));
    assert_eq!(projectile_fullbright_and_glint(73, 0), (false, false)); // Splash water bottle
    assert_eq!(projectile_fullbright_and_glint(73, 16385), (false, true)); // Splash Regen potion
    assert_eq!(projectile_fullbright_and_glint(61, 0), (false, false)); // Snowball

    // 3. XP Orb world lighting (`+7` block light clamped to 15, preserves sky light)
    assert_eq!(xp_orb_render_light(0, 0), (7, 0));
    assert_eq!(xp_orb_render_light(5, 12), (12, 12));
    assert_eq!(xp_orb_render_light(11, 4), (15, 4));

    // 4. Falling Block same-block Z-fight guard (`RenderFallingBlock.java:31`)
    let mut world = ClientWorld::new();
    let sand = 12u16 << 4;
    assert!(!should_skip_falling_block_render(&world, 4.5, 64.2, 4.5, sand));
    world.set_block(4, 64, 4, sand);
    assert!(should_skip_falling_block_render(&world, 4.5, 64.2, 4.5, sand));
    assert!(!should_skip_falling_block_render(&world, 4.5, 64.2, 4.5, 13u16 << 4));
}

#[test]
fn repeated_arm_swing_keeps_last_rendered_phase_for_hands_map_and_f5() {
    fn positions(session: &GameSession, partial: f32) -> Vec<[f32; 3]> {
        let (main, _, _, _, extra) = session.build_first_person_pass(partial, 0., 0.);
        main.into_iter()
            .chain(extra.into_iter().flat_map(|(_, vertices, _)| vertices))
            .map(|v| v.pos)
            .collect()
    }
    for id in [-1, 1, 276, 358] {
        let (mut session, _tx, rx, _connection) = make_test_session();
        let mut world = ClientWorld::new();
        world.set_block(4, 63, 2, 1 << 4);
        session.spawned = true;
        session.physics = PlayerPhysicsState::new(4.5, 64., 2.5, 0., 0.);
        session.physics.on_ground = true;
        session.inventory.slots[36] = (id > 0).then(|| ItemStack::new(id, 1, 0));
        session.item_to_render = session.inventory.slots[36].clone();
        session.equipped_item_slot = 0;
        session.equip_progress = 1.;
        session.prev_equip_progress = 1.;
        let tick = |s: &mut GameSession, w: &mut ClientWorld| {
            s.tick_20tps(w, PlayerInput::default(), 0., 0., None, false, false);
        };
        session.trigger_arm_swing();
        for _ in 0..4 {
            tick(&mut session, &mut world);
        }
        let last = positions(&session, 1.);
        assert!(!last.is_empty());
        assert_eq!(session.self_interpolated_anim(1., 0., 0.).swing_progress, 0.5);

        session.trigger_arm_swing();
        assert_eq!(positions(&session, 1.), last, "pre-tick pose for {id}");
        tick(&mut session, &mut world);
        assert_eq!(positions(&session, 0.), last, "restart discontinuity for {id}");
        assert_ne!(positions(&session, 0.5), last);
        for (partial, phase) in [(0., 0.5), (0.25, 0.625), (0.5, 0.75), (0.75, 0.875), (1., 1.)] {
            assert_eq!(session.self_interpolated_anim(partial, 0., 0.).swing_progress, phase);
        }
        tick(&mut session, &mut world);
        assert!((session.interpolated_arm_swing(0.5) - 1. / 12.).abs() < 1e-6);
        for _ in 0..6 {
            tick(&mut session, &mut world);
        }
        assert_eq!(session.interpolated_arm_swing(0.5), 0.);
        assert!(!session.swing_in_progress);
        assert_eq!(rx.try_iter().filter(|p| matches!(p, ClientPacket::Animation)).count(), 2);
    }
}

#[test]
fn held_mining_restarts_swing_before_sampling_the_tick() {
    let (mut session, _tx, _rx, _connection) = make_test_session();
    let mut world = ClientWorld::new();
    let target = BlockPos::new(4, 65, 4);
    world.set_block(4, 63, 2, 1 << 4);
    world.set_block(target.x, target.y, target.z, 49 << 4);
    session.spawned = true;
    session.gamemode = 0;
    session.physics = PlayerPhysicsState::new(4.5, 64., 2.5, 0., 0.);
    session.physics.on_ground = true;
    session.left_click_counter = 0;
    // At 20 TPS the repeated six-tick swing wraps when the fourth interval ends.
    for tick in 0..17 {
        session.tick_20tps_with_click(
            &mut world, PlayerInput::default(), 0., 0., Some((target, Face::North)),
            true, false, tick == 0,
        );
        let expected = if tick == 0 { 0. } else { [0.75, 1./12., 0.25, 5./12.][tick % 4] };
        let observed = session.interpolated_arm_swing(0.5);
        assert!((observed - expected).abs() < 1e-6, "tick {tick}: {observed} vs {expected}");
    }
}

#[test]
fn changing_swing_duration_keeps_the_previous_sample() {
    let (mut session, _tx, _rx, _connection) = make_test_session();
    session.trigger_arm_swing();
    for _ in 0..3 {
        session.tick_arm_swing(0, 0);
    }
    assert_eq!(session.interpolated_arm_swing(1.), 2. / 6.);
    session.tick_arm_swing(2, 0);
    assert_eq!(session.interpolated_arm_swing(0.), 2. / 6.);
    assert_eq!(session.interpolated_arm_swing(1.), 3. / 4.);
    session.trigger_arm_swing();
    session.tick_arm_swing(0, 2);
    assert_eq!(session.interpolated_arm_swing(0.5), 0.875);
    session.tick_arm_swing(0, 2);
    assert_eq!(session.interpolated_arm_swing(1.), 0.1);
}
