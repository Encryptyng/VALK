use super::*;

#[test]
fn gpu_wave10_entity_sign_unicode_pages_hd_skin_effective_mipmaps_and_hot_reload_cache_clear() {
    let jar_path =
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if !jar_path.exists() {
        return;
    }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        jar_path,
        &[],
        None,
        "en_US",
        4,
    )
    .expect("load vanilla snapshot");

    // Vanilla `.png.mcmeta` sampler expectations
    assert_eq!(
        sampler_kind_for_mcmeta(&snapshot.vignette_mcmeta),
        TextureSamplerKind::LinearRepeat
    );
    assert_eq!(
        sampler_kind_for_mcmeta(&snapshot.pumpkinblur_mcmeta),
        TextureSamplerKind::LinearRepeat
    );
    assert_eq!(
        sampler_kind_for_mcmeta(&snapshot.shadow_mcmeta),
        TextureSamplerKind::NearestClamp
    );
    assert_eq!(
        sampler_kind_for_mcmeta(&snapshot.glint_mcmeta),
        TextureSamplerKind::LinearRepeat
    );

    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let mut gpu = GpuState::new_offscreen(64, 64, &resources);
    let atlas = snapshot.block_atlas.clone();

    // 1. Page 0x04 routes to pre-uploaded `font_unicode04_bg`, page 0x65 lazy-decodes & caches,
    //    and absent surrogate page 0xD8 records missing & binds vanilla missing texture.
    assert!(gpu.unicode_page_cache.is_empty());
    assert!(gpu.ensure_unicode_page_loaded(0x04));
    assert!(
        !gpu.unicode_page_cache.contains_key(&0x04),
        "page 0x04 must route directly to font_unicode04_bg"
    );
    assert!(
        gpu.ensure_unicode_page_loaded(0x65),
        "vanilla CJK unicode_page_65.png must lazy-decode"
    );
    assert!(gpu.unicode_page_cache.contains_key(&0x65));
    assert!(
        !gpu.ensure_unicode_page_loaded(0xD8),
        "surrogate unicode_page_d8.png is absent and must fall back to missing_texture"
    );
    assert!(gpu.unicode_page_missing.contains(&0xD8));

    // 2. Render `ScreenTexture::EntitySign` and `ScreenTexture::FontUnicodePage(0xD8)` to pixels:
    let mut sign_batches = ScreenDrawBatches::new();
    sign_batches.batch_mut(ScreenTexture::EntitySign).push_textured_rect(
        0.0,
        0.0,
        64.0,
        64.0,
        [2.0 / 64.0, 2.0 / 32.0, 26.0 / 64.0, 14.0 / 32.0],
        [1.0; 4],
    );
    let sign_extras = FrameExtras {
        screen_batches: Some(sign_batches),
        ..FrameExtras::default()
    };
    let (_, sign_rgba) = gpu
        .render_to_rgba(
            &Camera {
                pos: DVec3::new(0.0, 64.0, 0.0),
                yaw: 0.0,
                pitch: 0.0,
                fov_deg: 70.0,
            },
            &sign_extras,
            &atlas,
            Some(LightmapParams::default()),
            [15.5 / 16.0; 2],
            &[],
        )
        .expect("render EntitySign");
    let mid = (32 * 64 + 32) * 4;
    // Oak wood sign board has warm brown pixels (R > G > B), NOT flat white or magenta missing!
    assert!(
        sign_rgba[mid] > sign_rgba[mid + 2] + 20 && !(sign_rgba[mid] >= 235 && sign_rgba[mid + 1] <= 20),
        "EntitySign must bind real textures/entity/sign.png wood board, got {:?}",
        &sign_rgba[mid..mid + 4]
    );

    let mut missing_page_batches = ScreenDrawBatches::new();
    missing_page_batches
        .batch_mut(ScreenTexture::FontUnicodePage(0xD8))
        .push_textured_rect(0.0, 0.0, 64.0, 64.0, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    let missing_extras = FrameExtras {
        screen_batches: Some(missing_page_batches),
        ..FrameExtras::default()
    };
    let (_, missing_rgba) = gpu
        .render_to_rgba(
            &Camera {
                pos: DVec3::new(0.0, 64.0, 0.0),
                yaw: 0.0,
                pitch: 0.0,
                fov_deg: 70.0,
            },
            &missing_extras,
            &atlas,
            Some(LightmapParams::default()),
            [15.5 / 16.0; 2],
            &[],
        )
        .expect("render absent FontUnicodePage");
    // Vanilla missing texture 2×2 quadrant (`TextureUtil.java:306-310`): top-left magenta #F800F8, top-right black
    let tl = (8 * 64 + 8) * 4;
    let tr = (8 * 64 + 48) * 4;
    assert!(
        missing_rgba[tl] >= 235 && missing_rgba[tl + 1] <= 20 && missing_rgba[tl + 2] >= 235,
        "absent Unicode page top-left must be missing-texture magenta #F800F8, got {:?}",
        &missing_rgba[tl..tl + 4]
    );
    assert!(
        missing_rgba[tr] <= 10 && missing_rgba[tr + 1] <= 10 && missing_rgba[tr + 2] <= 10,
        "absent Unicode page top-right must be missing-texture black, got {:?}",
        &missing_rgba[tr..tr + 4]
    );

    // 3. Populate dynamic caches (banner, skin, map), then hot-reload with HD 128×128 skin &
    //    clamped `block_effective_mipmaps = 2` -> verify caches clear, HD skin uploads, and
    //    effective mipmaps are respected even if `extras.mipmap_levels = Some(4)`!
    let populate_extras = FrameExtras {
        keyed_skin_uploads: vec![(1, vec![128u8; 64 * 64 * 4])],
        keyed_banner_uploads: vec![(2, vec![128u8; 64 * 64 * 4])],
        keyed_map_uploads: vec![(3, vec![128u8; 128 * 128 * 4])],
        ..FrameExtras::default()
    };
    let _ = gpu.render_to_rgba(
        &Camera {
            pos: DVec3::new(0.0, 64.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            fov_deg: 70.0,
        },
        &populate_extras,
        &atlas,
        Some(LightmapParams::default()),
        [15.5 / 16.0; 2],
        &[],
    );
    assert_eq!(gpu.skin_cache.len(), 1);
    assert_eq!(gpu.banner_cache.len(), 1);
    assert_eq!(gpu.map_cache.len(), 1);
    assert_eq!(gpu.unicode_page_cache.len(), 1);

    let mut reloaded = RenderResources::from_reload_snapshot(&snapshot, None);
    reloaded.block_effective_mipmaps = 2;
    reloaded.gui_textures.skin_steve = RgbaTexture {
        width: 128,
        height: 128,
        rgba: [20u8, 180, 90, 255].repeat(128 * 128),
    };
    gpu.reload_all_resources(&reloaded);

    assert_eq!(gpu.skin_cache.len(), 0, "skin_cache must clear on hot-reload");
    assert_eq!(gpu.banner_cache.len(), 0, "banner_cache must clear on hot-reload");
    assert_eq!(gpu.map_cache.len(), 0, "map_cache must clear on hot-reload");
    assert!(gpu.unicode_page_cache.is_empty(), "unicode_page_cache must clear on hot-reload");
    assert!(gpu.unicode_page_missing.is_empty());
    assert_eq!(
        (gpu.custom_skin_tex.width(), gpu.custom_skin_tex.height()),
        (128, 128),
        "custom_skin_tex must reload HD 128×128 steve.png at native resolution"
    );
    assert_eq!(
        (gpu.filled_map_tex.width(), gpu.filled_map_tex.height()),
        (128, 128)
    );
    assert_eq!(gpu.effective_block_mipmap_cap, compute_block_mip_count(2));
    assert_eq!(gpu.atlas_mip_levels, compute_block_mip_count(2));

    // Verify live `extras.mipmap_levels = Some(4)` stays clamped to `block_effective_mipmaps = 2`
    // and uploading a 64×64 `custom_skin_rgba` over a 128×128 `custom_skin_tex` succeeds cleanly!
    let clamped_mip_extras = FrameExtras {
        mipmap_levels: Some(4),
        custom_skin_rgba: Some(vec![200u8; 64 * 64 * 4]),
        ..FrameExtras::default()
    };
    let _ = gpu
        .render_to_rgba(
            &Camera {
                pos: DVec3::new(0.0, 64.0, 0.0),
                yaw: 0.0,
                pitch: 0.0,
                fov_deg: 70.0,
            },
            &clamped_mip_extras,
            &atlas,
            Some(LightmapParams::default()),
            [15.5 / 16.0; 2],
            &[],
        )
        .expect("render with clamped mipmaps & 64x64 custom skin over HD steve");
    assert_eq!(gpu.atlas_mip_levels, compute_block_mip_count(2));
    assert_eq!((gpu.custom_skin_tex.width(), gpu.custom_skin_tex.height()), (64, 64));
}

#[test]
fn gpu_headless_entity_box_instanced_matches_lit_entity_batches_pixel_for_pixel() {
    let jar_path =
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if !jar_path.exists() {
        return;
    }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        jar_path,
        &[],
        None,
        "en_US",
        0,
    )
    .expect("load vanilla snapshot");
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let mut renderer = HeadlessRenderer::new(160, 128, resources);

    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [15.5 / 16.0, 15.5 / 16.0];
    let cam_pos = [0.0_f64, 65.4, -4.0];

    // Custom synthetic 64x64 remote player skin (distinct colored quadrants)
    let mut custom_skin = vec![0u8; 64 * 64 * 4];
    for y in 0..64 {
        for x in 0..64 {
            let i = (y * 64 + x) * 4;
            custom_skin[i] = ((x * 4) & 255) as u8;
            custom_skin[i + 1] = ((y * 4) & 255) as u8;
            custom_skin[i + 2] = 180;
            custom_skin[i + 3] = 255;
        }
    }
    let skin_key = 0xDEAD_BEEF_1234_5678u64;

    let anim_base = valkyria_models::PlayerAnimState {
        limb_swing: 3.1,
        limb_swing_amount: 0.6,
        age_in_ticks: 24.0,
        head_yaw_deg: 170.0,
        head_pitch_deg: 10.0,
        body_yaw_deg: 180.0,
        swing_progress: 0.25,
        is_sneaking: false,
        held_item_right: 0,
        aimed_bow: false,
        hurt_flash: false,
    };
    let p_anim = valkyria_models::mobs::player::PlayerAnimState::from(anim_base);
    let chest = valkyria_models::armor_layers::ArmorPieceSpec::new(
        valkyria_models::armor_layers::ArmorTier::Diamond,
        valkyria_models::armor_layers::ArmorLayerSlot::Chestplate,
    );
    let helm = valkyria_models::armor_layers::ArmorPieceSpec::new(
        valkyria_models::armor_layers::ArmorTier::Leather,
        valkyria_models::armor_layers::ArmorLayerSlot::Helmet,
    )
    .with_dye_rgb(0x3399FF);
    let stand_pose = valkyria_models::map_and_banner::ArmorStandPose {
        has_arms: true,
        yaw_deg: 180.0,
        ..Default::default()
    };

    // 1) Reference render using legacy CPU-meshed `LitEntityBatch` (`entity.wgsl`)
    let mut ref_extras = FrameExtras::default();
    ref_extras.clouds_off = true;
    ref_extras
        .keyed_skin_uploads
        .push((skin_key, custom_skin.clone()));
    {
        let mut v = Vec::new();
        let mut i = Vec::new();
        valkyria_models::mobs::player::build_player_mesh(
            [-0.8, 64.0, 0.0],
            &p_anim,
            &mut v,
            &mut i,
        );
        ref_extras.lit_entity_batches.push(LitEntityBatch::opaque(
            EntityBatchTexture::CachedPlayerSkin(skin_key),
            v,
            i,
            12,
            15,
        ));
    }
    {
        let mut v = Vec::new();
        let mut i = Vec::new();
        valkyria_models::armor_layers::build_armor_layer_mesh_for_wearer_ex(
            [-0.8, 64.0, 0.0],
            &anim_base,
            &chest,
            valkyria_models::armor_layers::ArmorWearerKind::Player,
            false,
            0.0,
            &mut v,
            &mut i,
        );
        ref_extras.lit_entity_batches.push(LitEntityBatch::opaque(
            EntityBatchTexture::Extra(ExtraEntityTexture::ArmorDiamond1),
            v,
            i,
            12,
            15,
        ));
    }
    {
        let mut v = Vec::new();
        let mut i = Vec::new();
        valkyria_models::armor_layers::build_armor_layer_mesh_for_wearer_ex(
            [-0.8, 64.0, 0.0],
            &anim_base,
            &helm,
            valkyria_models::armor_layers::ArmorWearerKind::Player,
            false,
            0.0,
            &mut v,
            &mut i,
        );
        ref_extras.lit_entity_batches.push(LitEntityBatch::opaque(
            EntityBatchTexture::Extra(ExtraEntityTexture::ArmorLeather1),
            v,
            i,
            12,
            15,
        ));
        let mut ov = Vec::new();
        let mut oi = Vec::new();
        valkyria_models::armor_layers::build_leather_overlay_mesh_for_wearer_ex(
            [-0.8, 64.0, 0.0],
            &anim_base,
            helm.slot,
            false,
            valkyria_models::armor_layers::ArmorWearerKind::Player,
            false,
            0.0,
            &mut ov,
            &mut oi,
        );
        ref_extras.lit_entity_batches.push(LitEntityBatch::opaque(
            EntityBatchTexture::Extra(ExtraEntityTexture::ArmorLeather1Overlay),
            ov,
            oi,
            12,
            15,
        ));
    }
    {
        let mut v = Vec::new();
        let mut i = Vec::new();
        valkyria_models::map_and_banner::build_armor_stand_mesh(
            [0.9, 64.0, 0.0],
            &stand_pose,
            &mut v,
            &mut i,
        );
        ref_extras.lit_entity_batches.push(LitEntityBatch::opaque(
            EntityBatchTexture::Extra(ExtraEntityTexture::ArmorStand),
            v,
            i,
            10,
            14,
        ));
    }
    let (_, ref_rgba) = renderer
        .render_rgba(cam_pos, 0.0, -3.0, 70.0, &ref_extras, noon, lm_uv, &[])
        .expect("render legacy entity reference");

    // 2) New single-draw GPU-Instanced `ModelBox` render (`entity_box.wgsl` + `Texture2DArray`)
    let mut gpu_extras = FrameExtras::default();
    gpu_extras.clouds_off = true;
    gpu_extras.gpu_entity_skin_keys.push(skin_key);
    valkyria_models::mobs::player::append_player_box_instances(
        [-0.8, 64.0, 0.0],
        &p_anim,
        None,
        [1.0; 4],
        [0.0; 4],
        12,
        15,
        entity_box_layers::encode_remote_skin(0, false),
        &mut gpu_extras.gpu_entity_boxes,
    );
    valkyria_models::armor_layers::append_armor_layer_box_instances(
        [-0.8, 64.0, 0.0],
        &anim_base,
        &chest,
        valkyria_models::armor_layers::ArmorWearerKind::Player,
        false,
        0.0,
        None,
        [0.0; 4],
        12,
        15,
        entity_box_layers::ARMOR_DIAMOND_1,
        None,
        64,
        &mut gpu_extras.gpu_entity_boxes,
    );
    valkyria_models::armor_layers::append_armor_layer_box_instances(
        [-0.8, 64.0, 0.0],
        &anim_base,
        &helm,
        valkyria_models::armor_layers::ArmorWearerKind::Player,
        false,
        0.0,
        None,
        [0.0; 4],
        12,
        15,
        entity_box_layers::ARMOR_LEATHER_1,
        Some(entity_box_layers::ARMOR_LEATHER_1_OVERLAY),
        64,
        &mut gpu_extras.gpu_entity_boxes,
    );
    valkyria_models::map_and_banner::append_armor_stand_box_instances(
        [0.9, 64.0, 0.0],
        &stand_pose,
        [0.0; 4],
        10,
        14,
        entity_box_layers::ARMOR_STAND,
        &mut gpu_extras.gpu_entity_boxes,
    );
    let (_, gpu_rgba) = renderer
        .render_rgba(cam_pos, 0.0, -3.0, 70.0, &gpu_extras, noon, lm_uv, &[])
        .expect("render instanced entity boxes");

    let diff = compare_frames(&ref_rgba, &gpu_rgba);
    assert!(
        diff.mse < 0.5 && diff.diff_pixel_fraction < 0.005,
        "GPU-instanced ModelBox diverged from legacy entity.wgsl: mse={} max_abs_diff={} diff_frac={}",
        diff.mse,
        diff.max_abs_diff,
        diff.diff_pixel_fraction
    );
}

#[test]
fn gpu_instanced_mobs_skulls_and_chests_match_cpu_and_vk_fast_pixel_for_pixel() {
    let atlas = BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: vec![200u8; 64 * 64 * 4],
        tiles: HashMap::new(),
    };
    let resources = fallback_render_resources(atlas.clone(), fallback_gui_textures());
    let mut gpu = GpuState::new_offscreen(320, 240, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    let cam = Camera {
        pos: DVec3::new(0.0, 2.0, -5.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.22,
        fov_deg: 65.0,
    };
    let noon = Some(LightmapParams {
        dimension: LightmapDimension::Overworld,
        sun_brightness: 1.0,
        torch_flicker: 0.0,
        lightning_flash: false,
        gamma_setting: 0.5,
        night_vision_brightness: 0.0,
        boss_darken_sky: 0.0,
    });
    let lm_uv = [12.5 / 16.0, 15.5 / 16.0];
    let anim = valkyria_models::PlayerAnimState {
        limb_swing: 1.4,
        limb_swing_amount: 0.65,
        age_in_ticks: 42.0,
        head_yaw_deg: 25.0,
        head_pitch_deg: -10.0,
        body_yaw_deg: 15.0,
        ..Default::default()
    };
    let variant = valkyria_models::mobs::MobVariantVisual {
        is_baby: false,
        death_time: 0.0,
        sheep_sheared: true,
        ..Default::default()
    };
    let overlay = [0.0; 4];

    let specs: &[(u8, [f32; 3], EntityBatchTexture, u32)] = &[
        (54, [-2.2, 0.0, 0.0], EntityBatchTexture::Mob(MobTextureKey::Zombie), entity_box_layers::ZOMBIE),
        (51, [-1.1, 0.0, 0.0], EntityBatchTexture::Mob(MobTextureKey::Skeleton), entity_box_layers::SKELETON),
        (50, [0.0, 0.0, 0.0], EntityBatchTexture::Mob(MobTextureKey::Creeper), entity_box_layers::CREEPER),
        (90, [1.1, 0.0, 0.0], EntityBatchTexture::Mob(MobTextureKey::Pig), entity_box_layers::PIG),
        (91, [2.2, 0.0, 0.0], EntityBatchTexture::Mob(MobTextureKey::Sheep), entity_box_layers::SHEEP),
        (52, [-1.6, 0.0, 1.6], EntityBatchTexture::Mob(MobTextureKey::Spider), entity_box_layers::SPIDER),
        (120, [0.0, 0.0, 1.6], EntityBatchTexture::Mob(MobTextureKey::Villager), entity_box_layers::VILLAGER),
        (92, [1.6, 0.0, 1.6], EntityBatchTexture::Mob(MobTextureKey::Cow), entity_box_layers::COW),
    ];

    // 1) CPU reference batches (mobs + sheep wool + single chest + skull TE)
    let mut cpu_extras = FrameExtras::default();
    for &(mob_id, pos, tex, _) in specs {
        let mut v = Vec::new();
        let mut i = Vec::new();
        valkyria_models::mobs::build_mob_mesh_with_variant(
            mob_id, pos, &anim, &variant, &mut v, &mut i,
        );
        cpu_extras.lit_entity_batches.push(
            LitEntityBatch::opaque(tex, v, i, 10, 14).with_overlay_color(overlay),
        );
    }
    {
        let mut wv = Vec::new();
        let mut wi = Vec::new();
        valkyria_models::mobs::build_sheep_wool_layer_mesh_ex(
            [2.2, 0.0, 0.0], &anim, [0.9, 0.3, 0.4], false, 0.0, 0.0, &mut wv, &mut wi,
        );
        cpu_extras.lit_entity_batches.push(LitEntityBatch::opaque(
            EntityBatchTexture::Extra(ExtraEntityTexture::SheepFur), wv, wi, 10, 14,
        ));
        let mut cv = Vec::new();
        let mut ci = Vec::new();
        valkyria_models::tile_entities::build_chest_mesh_eased(
            [-1.0, 0.0, -1.2], 3, 0.35, false, &mut cv, &mut ci,
        );
        cpu_extras.lit_entity_batches.push(LitEntityBatch::opaque(
            EntityBatchTexture::Extra(ExtraEntityTexture::ChestNormal), cv, ci, 10, 14,
        ));
        let mut sv = Vec::new();
        let mut si = Vec::new();
        valkyria_models::tile_entities::build_skull_tile_entity_mesh(
            [1.0, 0.0, -1.2], 1, 5, 3, &mut sv, &mut si,
        );
        cpu_extras.lit_entity_batches.push(LitEntityBatch::opaque(
            EntityBatchTexture::Extra(ExtraEntityTexture::SkullPlayer), sv, si, 10, 14,
        ));
    }
    let (_, cpu_rgba) = gpu
        .render_to_rgba(&cam, &cpu_extras, &atlas, noon, lm_uv, &[])
        .expect("cpu mob ref");

    // 2) GPU-instanced boxes (`entity_box.wgsl`) on BOTH wgpu AND VkFast!
    let mut gpu_extras = FrameExtras::default();
    for &(mob_id, pos, _, layer) in specs {
        let ok = valkyria_models::mobs::append_mob_box_instances(
            mob_id, pos, &anim, &variant, None, overlay, 10, 14, layer,
            &mut gpu_extras.gpu_entity_boxes,
        );
        assert!(ok, "mob {mob_id} must be handled by GPU boxes");
    }
    valkyria_models::mobs::append_sheep_wool_box_instances(
        [2.2, 0.0, 0.0], &anim, [0.9, 0.3, 0.4], false, 0.0, 0.0, None, overlay, 10, 14,
        entity_box_layers::SHEEP_FUR, &mut gpu_extras.gpu_entity_boxes,
    );
    valkyria_models::tile_entities::append_single_chest_box_instances(
        [-1.0, 0.0, -1.2], 3, 0.35, 10, 14, entity_box_layers::CHEST_NORMAL,
        &mut gpu_extras.gpu_entity_boxes,
    );
    valkyria_models::tile_entities::append_skull_tile_entity_box_instances(
        [1.0, 0.0, -1.2], 1, 5, 3, 10, 14, entity_box_layers::STEVE,
        &mut gpu_extras.gpu_entity_boxes,
    );

    let (_, wgpu_rgba) = gpu
        .render_to_rgba(&cam, &gpu_extras, &atlas, noon, lm_uv, &[])
        .expect("wgpu gpu mobs");
    let (_, vk_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &gpu_extras, &atlas, noon, lm_uv, &[])
        .expect("vk gpu mobs");

    let diff_cpu_vs_gpu = compare_frames(&cpu_rgba, &vk_rgba);
    let diff_wgpu_vs_vk = compare_frames(&wgpu_rgba, &vk_rgba);
    eprintln!(
        "GPU_MOB_SKULL_CHEST_PARITY: cpu_vs_gpu(mse={:.6} max={}) wgpu_vs_vk(mse={:.6} max={})",
        diff_cpu_vs_gpu.mse,
        diff_cpu_vs_gpu.max_abs_diff,
        diff_wgpu_vs_vk.mse,
        diff_wgpu_vs_vk.max_abs_diff
    );
    assert!(
        diff_cpu_vs_gpu.mse < 0.5 && diff_cpu_vs_gpu.max_abs_diff <= 2,
        "GPU instanced mobs/skulls/chests diverged from CPU reference! mse={} max={}",
        diff_cpu_vs_gpu.mse,
        diff_cpu_vs_gpu.max_abs_diff
    );
    assert!(
        diff_wgpu_vs_vk.mse < 0.01 && diff_wgpu_vs_vk.max_abs_diff == 0,
        "VkFast instanced mobs/skulls/chests diverged from wgpu! mse={} max={}",
        diff_wgpu_vs_vk.mse,
        diff_wgpu_vs_vk.max_abs_diff
    );
}

#[test]
fn frame_extras_clear_for_reuse_resets_fields_and_preserves_capacity() {
    let mut extras = FrameExtras::default();
    extras.toggle_fullscreen = true;
    extras.screen_open = true;
    extras.reload_all_chunks = true;
    extras.first_person_glint = true;
    extras.first_person_texture = Some(HeldItemTextureKind::SteveArm);
    extras.selected_block = Some(valkyria_core::BlockPos::new(1, 2, 3));
    extras.gpu_entity_boxes.reserve(64);
    extras.gpu_entity_glint_boxes.reserve(32);
    extras.gpu_entity_translucent_boxes.reserve(16);
    extras.first_person_verts.reserve(48);
    extras.first_person_indices.reserve(72);
    extras.sky_world_verts.reserve(24);
    extras.sky_world_indices.reserve(36);
    let mut batch_v = Vec::with_capacity(40);
    batch_v.push(EntityVertex {
        pos: [0.0; 3],
        uv: [0.0; 2],
        normal: [0.0, 1.0, 0.0],
        color: [1.0; 4],
    });
    let mut batch_i = Vec::with_capacity(60);
    batch_i.push(0);
    extras.lit_entity_batches.push(LitEntityBatch::opaque(
        EntityBatchTexture::Extra(ExtraEntityTexture::ArmorDiamond1),
        batch_v,
        batch_i,
        15,
        15,
    ));
    extras.hud = Some(VanillaHudState::default());

    let box_cap = extras.gpu_entity_boxes.capacity();
    let glint_cap = extras.gpu_entity_glint_boxes.capacity();
    let fp_v_cap = extras.first_person_verts.capacity();
    let sky_cap = extras.sky_world_verts.capacity();

    extras.clear_for_reuse();

    assert!(!extras.toggle_fullscreen);
    assert!(!extras.screen_open);
    assert!(!extras.reload_all_chunks);
    assert!(!extras.first_person_glint);
    assert!(extras.first_person_texture.is_none());
    assert!(extras.selected_block.is_none());
    assert!(extras.hud.is_none());
    assert!(extras.gpu_entity_boxes.is_empty());
    assert!(extras.gpu_entity_glint_boxes.is_empty());
    assert!(extras.lit_entity_batches.is_empty());
    assert!(extras.gpu_entity_boxes.capacity() >= box_cap);
    assert!(extras.gpu_entity_glint_boxes.capacity() >= glint_cap);
    assert!(extras.first_person_verts.capacity() >= fp_v_cap);
    assert!(extras.sky_world_verts.capacity() >= sky_cap);
    assert_eq!(extras.recycled_entity_bufs.len(), 1);
    let (rv, ri) = &extras.recycled_entity_bufs[0];
    assert!(rv.is_empty() && rv.capacity() >= 40);
    assert!(ri.is_empty() && ri.capacity() >= 60);
}
