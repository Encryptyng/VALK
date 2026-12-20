use super::*;

#[test]
fn vk_fast_hot_path_matches_wgpu_pixel_for_pixel() {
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
    let atlas = resources.block_atlas.clone();
    let mut gpu = GpuState::new_offscreen(256, 192, &resources);
    if gpu.vk_fast.is_none() {
        // Non-Vulkan adapter (e.g. DX12/Metal/software)
        return;
    }
    gpu.fixed_elapsed_ms = Some(12_345);

    // Build a rich multi-layer 1.8.9 world chunk (solid grass/stone + cutout tall grass + translucent water!)
    let mut world = ClientWorld::new();
    let mut col = valkyria_world::ChunkColumn::new(ChunkPos::new(0, 0));
    for z in 0..16 {
        for x in 0..16 {
            col.set_block(x, 62, z, 1 << 4); // Stone
            if (6..=10).contains(&x) && (6..=10).contains(&z) {
                col.set_block(x, 63, z, 9 << 4); // Still Water (translucent)
            } else {
                col.set_block(x, 63, z, 2 << 4); // Grass (solid)
            }
        }
    }
    col.set_block(5, 64, 8, (31 << 4) | 1); // Tall grass (cutout)
    col.set_block(11, 64, 8, 38 << 4); // Poppy flower (cutout)
    world.chunks.insert(ChunkPos::new(0, 0), col);
    let chunk_mesh = mesh_chunk(&world, ChunkPos::new(0, 0), &atlas);
    gpu.upload_chunk(ChunkPos::new(0, 0), &chunk_mesh);

    // Custom remote player skin
    let mut custom_skin = vec![0u8; 64 * 64 * 4];
    for y in 0..64 {
        for x in 0..64 {
            let i = (y * 64 + x) * 4;
            custom_skin[i] = ((x * 4) & 255) as u8;
            custom_skin[i + 1] = ((y * 4) & 255) as u8;
            custom_skin[i + 2] = 200;
            custom_skin[i + 3] = 255;
        }
    }
    let skin_key = 0xCAFE_BABE_0001u64;

    let cam = Camera {
        pos: DVec3::new(8.0, 66.2, 2.0),
        yaw: 0.0,
        pitch: -0.22,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [12.5 / 16.0, 15.5 / 16.0];

    let mut extras = FrameExtras::default();
    extras.keyed_skin_uploads.push((skin_key, custom_skin));
    extras.gpu_starfield = Some((0.5, 0.8));
    extras.selected_block = Some(valkyria_core::BlockPos::new(8, 63, 7));
    extras.block_cracks.push((valkyria_core::BlockPos::new(7, 63, 7), 5));

    // 4-quad World Border wall visible in background
    let wb_params = crate::client_extras::WorldBorderParams {
        center_x: 8.0,
        center_z: 8.0,
        radius: 6.0,
        ..Default::default()
    };
    let wb = crate::client_extras::build_world_border_mesh(&wb_params, [8.0, 66.2, 2.0], 4, 12_345);
    extras.world_border_verts = wb
        .vertices
        .into_iter()
        .map(|v| ParticleVertex {
            pos: v.pos,
            uv: v.uv,
            color: v.color,
        })
        .collect();
    extras.world_border_indices = wb.indices;

    // GPU-instanced Player + Diamond Armor + ArmorStand
    let anim_base = valkyria_models::PlayerAnimState {
        limb_swing: 2.0,
        limb_swing_amount: 0.5,
        age_in_ticks: 15.0,
        body_yaw_deg: 180.0,
        head_yaw_deg: 175.0,
        ..Default::default()
    };
    let p_anim = valkyria_models::mobs::player::PlayerAnimState::from(anim_base);
    let chest = valkyria_models::armor_layers::ArmorPieceSpec::new(
        valkyria_models::armor_layers::ArmorTier::Diamond,
        valkyria_models::armor_layers::ArmorLayerSlot::Chestplate,
    );
    extras.gpu_entity_skin_keys.push(skin_key);
    let limbs = valkyria_models::mobs::player::append_player_box_instances(
        [7.2, 64.0, 8.0],
        &p_anim,
        None,
        [1.0; 4],
        [0.0; 4],
        10,
        15,
        entity_box_layers::encode_remote_skin(0, false),
        &mut extras.gpu_entity_boxes,
    );
    valkyria_models::armor_layers::append_player_armor_box_instances_from_limbs(
        &limbs,
        &chest,
        [0.0; 4],
        10,
        15,
        entity_box_layers::ARMOR_DIAMOND_1,
        None,
        64,
        &mut extras.gpu_entity_boxes,
    );
    // Also verify GPU-instanced enchanted armor (`entity_box_glint.wgsl` + `CompareOp::EQUAL`)!
    let ench_helm = valkyria_models::armor_layers::ArmorPieceSpec::new(
        valkyria_models::armor_layers::ArmorTier::Diamond,
        valkyria_models::armor_layers::ArmorLayerSlot::Helmet,
    )
    .with_glint(true);
    valkyria_models::armor_layers::append_player_armor_box_instances_from_limbs(
        &limbs,
        &ench_helm,
        [0.0; 4],
        10,
        15,
        entity_box_layers::ARMOR_DIAMOND_1,
        None,
        64,
        &mut extras.gpu_entity_glint_boxes,
    );

    // LitEntityBatch (enchanted chestplate + translucent beacon beam)
    let mut av = Vec::new();
    let mut ai = Vec::new();
    valkyria_models::armor_layers::build_armor_layer_mesh_for_wearer_ex(
        [9.5, 64.0, 8.0],
        &anim_base,
        &chest,
        valkyria_models::armor_layers::ArmorWearerKind::Player,
        false,
        0.0,
        &mut av,
        &mut ai,
    );
    let mut ench_batch = LitEntityBatch::opaque(
        EntityBatchTexture::Extra(ExtraEntityTexture::ArmorDiamond1),
        av,
        ai,
        12,
        15,
    );
    ench_batch.enchanted = true;
    extras.lit_entity_batches.push(ench_batch);

    // GPU-instanced plain + enchanted dropped blocks (`dropped_block.wgsl` + `dropped_block_glint.wgsl`)
    let db_uvs = valkyria_models::held_item_3d::HeldBlockFaceUvs::all([0.0, 0.0, 0.25, 0.25]);
    extras
        .gpu_dropped_block_uvs
        .push(GpuDroppedBlockUvSet::from_block_item(2, &db_uvs));
    extras
        .gpu_dropped_block_uvs
        .push(GpuDroppedBlockUvSet::from_block_item(44, &db_uvs));
    GpuDroppedBlockInstance::append_dropped_stack(
        [8.2, 65.0, 7.5],
        25.0,
        0.4,
        0.7,
        64,
        0,
        [1.0, 1.0, 1.0, 1.0],
        [0.55, 0.85, 0.35, 1.0],
        10,
        15,
        &mut extras.gpu_dropped_blocks,
    );
    GpuDroppedBlockInstance::append_dropped_stack(
        [8.7, 65.0, 7.5],
        12.0,
        0.25,
        1.2,
        16,
        1,
        [0.9, 0.9, 1.0, 1.0],
        [0.9, 0.9, 1.0, 1.0],
        12,
        15,
        &mut extras.gpu_dropped_block_glint,
    );

    // GPU-Projected Retained 3D Nametag
    let mut local_dl = ScreenDrawBatches::default();
    valkyria_ui::nametags_and_signs::build_single_nametag_local("VkFastParity", None, &mut local_dl);
    let mut nt_verts = Vec::new();
    let mut nt_indices = Vec::new();
    let mut nt_cmds = Vec::new();
    for want_font in [false, true] {
        let start = nt_indices.len() as u32;
        let mut cmd_tex = ScreenTexture::Solid;
        for (tex, dl) in &local_dl.batches {
            let is_font = *tex != ScreenTexture::Solid;
            if is_font != want_font || dl.indices.is_empty() {
                continue;
            }
            cmd_tex = *tex;
            let base_v = nt_verts.len() as u32;
            let tag_index = if want_font { 0x8000_0000u32 } else { 0u32 };
            for v in &dl.vertices {
                nt_verts.push(GpuNametagVertex {
                    local_px: v.pos,
                    uv: v.uv,
                    color: v.color,
                    tag_index,
                });
            }
            nt_indices.extend(dl.indices.iter().map(|&idx| idx + base_v));
        }
        if nt_indices.len() as u32 > start {
            nt_cmds.push(GpuNametagCmd {
                texture: cmd_tex,
                index_range: start..nt_indices.len() as u32,
            });
        }
    }
    extras.gpu_nametags = Some(GpuNametagFrame {
        mesh_version: 1,
        verts: nt_verts,
        indices: nt_indices,
        cmds: nt_cmds,
        anchors: vec![[7.2, 66.2, 8.0, 1.0]],
        gui_scale: 2.0,
    });

    // First-Person held arm + Vanilla 1.8.9 HUD (Hotbar + Hearts + Crosshair Invert!)
    let mut fp_v = Vec::new();
    let mut fp_i = Vec::new();
    valkyria_models::mobs::player::build_player_mesh([0.5, -0.8, -1.2], &p_anim, &mut fp_v, &mut fp_i);
    extras.first_person_verts = fp_v;
    extras.first_person_indices = fp_i;
    extras.first_person_texture = Some(HeldItemTextureKind::SteveArm);
    extras.first_person_glint = true;
    extras.hud = Some(VanillaHudState::default());

    // 1) Render through reference `wgpu` pipeline
    let (_, wgpu_rgba) = gpu
        .render_to_rgba(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("wgpu render_to_rgba");
    // Clear one-shot uploads for Frame 2 (steady-state retained buffers!)
    extras.keyed_skin_uploads.clear();
    if let Some(ref mut nt) = extras.gpu_nametags {
        nt.verts.clear();
        nt.indices.clear();
    }

    // 2) Render IDENTICAL scene through native raw Vulkan (`VkFastRenderer`)
    let (_, vk_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("vk_fast render_to_rgba_vk_fast");

    let diff = compare_frames(&wgpu_rgba, &vk_rgba);
    eprintln!(
        "VK_FAST_1TO1_PARITY (wgpu vs ash): mse={:.6} max_abs_diff={} diff_frac={:.6}",
        diff.mse, diff.max_abs_diff, diff.diff_pixel_fraction
    );
    assert!(
        diff.mse < 0.5 && diff.max_abs_diff <= 2,
        "VkFastRenderer diverged from wgpu! mse={} max_abs_diff={} diff_frac={}",
        diff.mse,
        diff.max_abs_diff,
        diff.diff_pixel_fraction
    );

    // 3) Reverse-order fallback check: mutate HUD on vk_fast, then switch back to wgpu!
    let mut hud2 = VanillaHudState::default();
    hud2.selected_slot = 4;
    extras.hud = Some(hud2);
    let (_, vk_rgba2) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("vk_fast frame 2");
    let (_, wgpu_rgba2) = gpu
        .render_to_rgba(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("wgpu fallback frame 2");
    let diff2 = compare_frames(&wgpu_rgba2, &vk_rgba2);
    eprintln!(
        "VK_FAST_FALLBACK_SYNC_PARITY (vk_fast -> wgpu): mse={:.6} max_abs_diff={} diff_frac={:.6}",
        diff2.mse, diff2.max_abs_diff, diff2.diff_pixel_fraction
    );
    assert!(
        diff2.mse < 0.5 && diff2.max_abs_diff <= 2,
        "VkFastRenderer -> wgpu retained sync diverged! mse={} max_abs_diff={}",
        diff2.mse,
        diff2.max_abs_diff
    );

    // 4) Secondary Command Buffer (`VK_COMMAND_BUFFER_LEVEL_SECONDARY` + `vkCmdExecuteCommands`)
    //    exact 1:1 parity check (same recording path used by Stage-3 `valkyria-vk-present`!).
    gpu.vk_fast.as_mut().unwrap().test_force_secondary_offscreen = true;
    let (_, vk_sec_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("vk_fast secondary cmdbuf frame");
    gpu.vk_fast.as_mut().unwrap().test_force_secondary_offscreen = false;
    let diff_sec = compare_frames(&wgpu_rgba2, &vk_sec_rgba);
    eprintln!(
        "VK_FAST_SECONDARY_CMDBUF_PARITY (wgpu vs ash secondary): mse={:.6} max_abs_diff={} diff_frac={:.6}",
        diff_sec.mse, diff_sec.max_abs_diff, diff_sec.diff_pixel_fraction
    );
    assert!(
        diff_sec.mse < 0.5 && diff_sec.max_abs_diff <= 2,
        "VkFastRenderer Secondary CommandBuffer diverged from wgpu! mse={} max_abs_diff={}",
        diff_sec.mse,
        diff_sec.max_abs_diff
    );
}

/// Wave 14A verification: proves moving across the translucent resort threshold on `VkFast`
/// streams newly sorted chunk indices via direct `vkCmdCopyBuffer` (ZERO `wgpu::Queue` flush!)
/// and matches `wgpu` 100% pixel-for-pixel (`mse = 0.000000`) through overlapping red + blue glass!
#[test]
fn vk_fast_direct_translucent_resort_matches_wgpu_pixel_for_pixel() {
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
        16,
    )
    .expect("reload snapshot");
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let atlas = Arc::clone(&snapshot.block_atlas);
    let mut world = ClientWorld::new();
    let mut col = valkyria_world::ChunkColumn::new(ChunkPos::new(0, 0));
    for z in 0..16 {
        for x in 0..16 {
            col.set_block(x, 63, z, 1 << 4);
        }
    }
    // Two overlapping colored stained-glass panes (red at z=6, blue at z=10):
    // back-to-front blend order visibly flips when walking from z=2 (+Z) to z=14 (-Z)!
    for x in 5..=10 {
        for y in 64..=68 {
            col.set_block(x, y, 6, (95 << 4) | 14); // Red stained glass
            col.set_block(x, y, 10, (95 << 4) | 11); // Blue stained glass
        }
    }
    world.chunks.insert(ChunkPos::new(0, 0), col);
    let mut gpu = GpuState::new_offscreen(320, 180, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    let mesh = mesher::mesh_chunk(&world, ChunkPos::new(0, 0), &atlas);
    gpu.upload_chunk(ChunkPos::new(0, 0), &mesh);

    let extras = FrameExtras::default();
    let lm = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5, 0.95];

    // Side A (z = 2 looking +Z: red glass in front of blue glass)
    let (yaw_pos_z, pitch0) = mc_yaw_pitch_to_camera(0.0, 0.0);
    let cam_a = Camera {
        pos: glam::DVec3::new(8.0, 66.0, 2.0),
        yaw: yaw_pos_z,
        pitch: pitch0,
        fov_deg: 70.0,
    };
    let (_, vk_a) = gpu
        .render_to_rgba_vk_fast(&cam_a, &extras, &atlas, lm, lm_uv, &[])
        .expect("VkFast side A");
    assert!(
        !gpu.pending_vk_wgpu_queue_flush,
        "Direct VkFast translucent resort must NOT trigger wgpu queue flush"
    );
    let (_, wgpu_a) = gpu
        .render_to_rgba(&cam_a, &extras, &atlas, lm, lm_uv, &[])
        .expect("wgpu side A");
    let diff_a = compare_frames(&wgpu_a, &vk_a);
    assert_eq!(
        diff_a.max_abs_diff, 0,
        "Side A VkFast vs wgpu translucent mismatch: {:?}",
        diff_a
    );

    // Side B (z = 14 looking -Z: blue glass in front of red glass — triggers direct vkCmdCopyBuffer resort!)
    let (yaw_neg_z, _) = mc_yaw_pitch_to_camera(180.0, 0.0);
    let cam_b = Camera {
        pos: glam::DVec3::new(8.0, 66.0, 14.0),
        yaw: yaw_neg_z,
        pitch: pitch0,
        fov_deg: 70.0,
    };
    let (_, vk_b) = gpu
        .render_to_rgba_vk_fast(&cam_b, &extras, &atlas, lm, lm_uv, &[])
        .expect("VkFast side B");
    assert!(
        !gpu.pending_vk_wgpu_queue_flush,
        "Direct VkFast translucent resort on camera move must NOT trigger wgpu queue flush"
    );
    let (_, wgpu_b) = gpu
        .render_to_rgba(&cam_b, &extras, &atlas, lm, lm_uv, &[])
        .expect("wgpu side B");
    let diff_b = compare_frames(&wgpu_b, &vk_b);
    assert_eq!(
        diff_b.max_abs_diff, 0,
        "Side B VkFast vs wgpu translucent mismatch: {:?}",
        diff_b
    );
    let side_flip = compare_frames(&vk_a, &vk_b);
    assert!(
        side_flip.mse > 20.0,
        "Flipping camera across red/blue stained glass must visibly flip alpha blend order (mse={:.3})",
        side_flip.mse
    );
}

#[test]
fn vulkan_fse_instance_and_device_extensions_supported_on_windows_vulkan() {
    let Some(inst) = vk_fast::try_create_vulkan_instance_with_fse_for_test() else {
        return;
    };
    let Some(adapter) = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    })) else {
        return;
    };
    if adapter.get_info().backend != wgpu::Backend::Vulkan {
        return;
    }
    let desc = wgpu::DeviceDescriptor {
        label: Some("valkyria-fse-test-device"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        memory_hints: wgpu::MemoryHints::Performance,
    };
    if let Some((device, _queue, has_dual)) =
        vk_fast::try_create_dual_queue_device_for_test(&adapter, &desc)
    {
        let (has_sc, distinct_q1) = unsafe {
            device.as_hal::<wgpu::hal::api::Vulkan, _, _>(|opt| {
                let Some(d) = opt else {
                    return (false, false);
                };
                let sc = d
                    .enabled_device_extensions()
                    .contains(&ash::khr::swapchain::NAME);
                let q0 = d.raw_queue();
                let q1 = if has_dual {
                    d.raw_device().get_device_queue(d.queue_family_index(), 1)
                } else {
                    q0
                };
                (sc, !has_dual || (q1 != ash::vk::Queue::null() && q1 != q0))
            })
        };
        assert!(has_sc, "dual-queue Vulkan device must enable VK_KHR_swapchain");
        assert!(distinct_q1, "dual-queue Vulkan device must provide a distinct Q1 present queue");
        eprintln!("VK_DUAL_QUEUE_PRESENT: VERIFIED has_dual={has_dual} distinct_q1={distinct_q1}");
    }
    if let Some((device, _queue)) = vk_fast::try_create_device_with_fse_for_test(&adapter, &desc) {
        let has_fse = unsafe {
            device.as_hal::<wgpu::hal::api::Vulkan, _, _>(|opt| {
                opt.is_some_and(|d| {
                    d.enabled_device_extensions()
                        .contains(&ash::ext::full_screen_exclusive::NAME)
                })
            })
        };
        assert!(
            has_fse,
            "try_create_device_with_fse must enable VK_EXT_full_screen_exclusive"
        );
        eprintln!("VK_EXT_FULL_SCREEN_EXCLUSIVE: VERIFIED ENABLED ON LIVE VULKAN DEVICE!");
    }
}

#[test]
fn paper_doll_book_and_post_doll_vk_fast_matches_wgpu_pixel_for_pixel() {
    let atlas = BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: vec![200u8; 64 * 64 * 4],
        tiles: HashMap::new(),
    };
    let resources = fallback_render_resources(atlas.clone(), fallback_gui_textures());
    let mut gpu = GpuState::new_offscreen(640, 360, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    let cam = Camera {
        pos: DVec3::new(0.0, 2.0, -5.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.1,
        fov_deg: 70.0,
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

    // Build PaperDoll (Steve + armor + enchanted diamond chestplate + translucent batch),
    // Enchanting Table 3D Book, AND Post-Doll hover tooltip quad drawn ON TOP of PaperDoll!
    let mut pd_verts = Vec::new();
    let mut pd_indices = Vec::new();
    let anim = valkyria_models::mobs::player::PlayerAnimState {
        body_yaw_deg: 22.0,
        head_yaw_deg: 10.0,
        head_pitch_deg: -8.0,
        ..Default::default()
    };
    valkyria_models::mobs::player::build_player_mesh(
        [0.0, 0.0, 0.0],
        &anim,
        &mut pd_verts,
        &mut pd_indices,
    );
    let mut armor_v = Vec::new();
    let mut armor_i = Vec::new();
    let armor_anim = valkyria_models::PlayerAnimState {
        body_yaw_deg: 22.0,
        head_yaw_deg: 10.0,
        head_pitch_deg: -8.0,
        ..Default::default()
    };
    let spec = valkyria_models::armor_layers::ArmorPieceSpec::from_item_id(311, None, true)
        .expect("diamond chestplate");
    let _ = valkyria_models::armor_layers::build_armor_layer_mesh_for_wearer_ex(
        [0.0, 0.0, 0.0],
        &armor_anim,
        &spec,
        valkyria_models::armor_layers::ArmorWearerKind::Player,
        false,
        0.0,
        &mut armor_v,
        &mut armor_i,
    );
    let mut book_v = Vec::new();
    let mut book_i = Vec::new();
    valkyria_models::tile_entities::build_enchanting_book_mesh_ex(
        [0.0, 0.0, 0.0],
        0.0,
        0.7,
        0.15,
        0.85,
        &mut book_v,
        &mut book_i,
    );

    let mut post_doll = ScreenDrawBatches::default();
    let mut post_list = valkyria_ui::quad::UiDrawList::new();
    post_list.push_rect(160.0, 110.0, 120.0, 60.0, [0.1, 0.02, 0.16, 0.92]);
    post_doll.push(ScreenTexture::Solid, post_list);

    let mut extras = FrameExtras::default();
    extras.hud = Some(VanillaHudState::default());
    extras.paper_doll = Some(PaperDollRender {
        feet_x_px: 200.0,
        feet_y_px: 250.0,
        scale_px: 60.0,
        scissor_px: [120, 80, 160, 190],
        verts: pd_verts,
        indices: pd_indices,
        armor_batches: Vec::new(),
        body_pitch_deg: 5.0,
    });
    extras.paper_doll_lit_batches.push(
        LitEntityBatch::opaque(
            EntityBatchTexture::Extra(ExtraEntityTexture::ArmorDiamond1),
            armor_v,
            armor_i,
            15,
            15,
        )
        .with_enchanted(true),
    );
    extras.gui_3d_book = Some(Gui3dBookRender {
        center_x_px: 460.0,
        center_y_px: 180.0,
        scale: 2.0,
        scissor_px: [360, 90, 200, 180],
        verts: book_v,
        indices: book_i,
    });
    extras.post_doll_batches = Some(post_doll);

    // Warmup so elapsed_ms glint timestamps align closely; freeze glint by disabling enchanted
    // first for deterministic 0.000000 check, then test enchanted glint too!
    extras.paper_doll_lit_batches[0].enchanted = false;
    let (_, wgpu_rgba) = gpu
        .render_to_rgba(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("wgpu paper doll");
    let (_, vk_prim) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("vk primary paper doll");
    if let Some(ref mut vk) = gpu.vk_fast {
        vk.test_force_secondary_offscreen = true;
    }
    let (_, vk_sec) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("vk secondary paper doll");
    if let Some(ref mut vk) = gpu.vk_fast {
        vk.test_force_secondary_offscreen = false;
    }
    let d_prim = compare_frames(&wgpu_rgba, &vk_prim);
    let d_sec = compare_frames(&wgpu_rgba, &vk_sec);
    eprintln!(
        "PAPER_DOLL_BOOK_POST_DOLL_PARITY: primary(mse={:.6} max={}) secondary(mse={:.6} max={})",
        d_prim.mse, d_prim.max_abs_diff, d_sec.mse, d_sec.max_abs_diff
    );
    assert!(
        d_prim.mse == 0.0 && d_prim.max_abs_diff == 0,
        "VkFast primary PaperDoll+Book+PostDoll diverged from wgpu! mse={} max={}",
        d_prim.mse,
        d_prim.max_abs_diff
    );
    assert!(
        d_sec.mse == 0.0 && d_sec.max_abs_diff == 0,
        "VkFast secondary PaperDoll+Book+PostDoll diverged from wgpu! mse={} max={}",
        d_sec.mse,
        d_sec.max_abs_diff
    );

    // Also verify enchanted PaperDoll armor glint renders visibly & matches wgpu!
    extras.paper_doll_lit_batches[0].enchanted = true;
    let (_, wgpu_g) = gpu
        .render_to_rgba(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("wgpu paper doll glint");
    let (_, vk_g) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("vk paper doll glint");
    let dg = compare_frames(&wgpu_g, &vk_g);
    let d_delta = compare_frames(&vk_prim, &vk_g);
    eprintln!(
        "PAPER_DOLL_GLINT_PARITY: wgpu_vs_vk(mse={:.6} max={}) glint_delta(mse={:.2})",
        dg.mse, dg.max_abs_diff, d_delta.mse
    );
    assert!(d_delta.mse > 0.5, "PaperDoll enchanted armor glint must be visible!");
    assert!(
        dg.mse < 0.1 && dg.max_abs_diff <= 2,
        "VkFast PaperDoll enchanted armor glint diverged from wgpu! mse={} max={}",
        dg.mse,
        dg.max_abs_diff
    );
}
