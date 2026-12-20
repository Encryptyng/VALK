use super::*;

#[test]
fn gpu_dropped_blocks_match_cpu_reference_and_direct_vk_tex_copy() {
    check_dropped_blocks(None);
}

#[test]
fn item_physics_showcase() {
    use valkyria_models::item_entities::{DropMotion, DroppedItemState, build_dropped_item_entity_mesh_with_rgba};
    let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    if !jar.exists() { return; }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar, &[], None, "en_US", 4,
    ).unwrap();
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let atlas = &resources.block_atlas;
    let items = &resources.item_atlas;
    let (w,h) = (1280,720);
    let mut gpu = GpuState::new_offscreen(w, h, &resources);
    if gpu.vk_fast.is_none() { return; }
    let mut world = ClientWorld::generate_showcase(1);
    for x in -4..=4 {
        for z in -4..=4 {
            world.set_block(x, 71, z, valkyria_world::blocks::GRASS);
            for y in 72..80 { world.set_block(x, y, z, 0); }
        }
    }
    let opts = MesherOptions {
        fancy_leaves: true, ao_enabled: true, block_alternatives: false, greedy_enabled: true,
    };
    for &cp in world.chunks.keys() {
        let mesh = mesher::mesh_chunk_with_settings(&world, cp, atlas, None, opts);
        gpu.upload_chunk(cp, &mesh);
    }
    let (yaw, pitch) = mc_yaw_pitch_to_camera(0., 40.);
    let cam = Camera { pos: DVec3::new(0., 73.35, -1.55), yaw, pitch, fov_deg: 47. };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm = [0.5 / 16.0, 15.5 / 16.0];
    for (tag, airborne) in [("flight", true), ("rest", false)] {
        let mut frame = FrameExtras::default();
        let (mut verts, mut inds) = (Vec::new(), Vec::new());
        for (id, name, x, z, yaw, stack_size) in [
            (278, "diamond_pickaxe", 0.94, 0.12, 2.85, 1),
            (260, "apple", 0.31, -0.37, 3.42, 1),
            (264, "diamond", -0.35, 0.22, 3.10, 4),
            (340, "book_normal", -0.88, -0.11, 3.80, 1),
        ] {
            assert!(items.tiles.contains_key(name), "missing item texture {name}");
            let tile = items.get(name);
            let motion = DropMotion {
                yaw, spin: if airborne { yaw - 2.15 } else { 0. },
                bounce: 0., airborne: if airborne { 1. } else { 0. },
            };
            let state = DroppedItemState {
                item_id: id, stack_size, motion: Some(motion),
                item_uv: [tile.u0, tile.v0, tile.u1, tile.v1], ..Default::default()
            };
            build_dropped_item_entity_mesh_with_rgba(
                [x, if airborne { 72.16 } else { 72. }, z], &state,
                Some((&items.rgba, items.width as usize, items.height as usize)), &mut verts, &mut inds,
            ).unwrap();
        }
        frame.lit_entity_batches.push(LitEntityBatch::opaque(
            EntityBatchTexture::Extra(ExtraEntityTexture::ItemAtlas), verts, inds, 12, 15,
        ));
        let (_, vk) = gpu.render_to_rgba_vk_fast(&cam, &frame, atlas, noon, lm, &[]).unwrap();
        let (_, reference) = gpu.render_to_rgba(&cam, &frame, atlas, noon, lm, &[]).unwrap();
        let diff = compare_frames(&vk, &reference);
        assert!(diff.mse < 1e-4 && diff.max_abs_diff <= 2);
        if let Some(dir) = std::env::var_os("VALKYRIA_DUMP_OVERLAY_DIR") {
            let path = std::path::PathBuf::from(dir).join(format!("item_physics_{tag}.png"));
            image::RgbaImage::from_raw(w, h, vk.to_vec()).unwrap().save(path).unwrap();
        }
    }
}

#[test]
fn item_physics_gpu_parity() {
    let pose = valkyria_models::item_entities::DropMotion {
        yaw: 0.6,
        spin: -0.95,
        airborne: 1.0,
        bounce: 0.0,
    };
    check_dropped_blocks(Some(pose));
    check_extruded_items(Some(pose));
}

fn check_dropped_blocks(motion: Option<valkyria_models::item_entities::DropMotion>) {
    let mut atlas_rgba = vec![255u8; 64 * 64 * 4];
    for y in 0..64usize {
        for x in 0..64usize {
            let idx = (y * 64 + x) * 4;
            let tx = x / 16;
            let ty = y / 16;
            atlas_rgba[idx] = ((tx * 60 + (x % 16) * 4 + 30) & 255) as u8;
            atlas_rgba[idx + 1] = ((ty * 60 + (y % 16) * 4 + 40) & 255) as u8;
            atlas_rgba[idx + 2] = (((tx + ty) * 45 + 70) & 255) as u8;
            atlas_rgba[idx + 3] = 255;
        }
    }
    let atlas = BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: atlas_rgba,
        tiles: HashMap::new(),
    };
    let resources = fallback_render_resources(atlas.clone(), fallback_gui_textures());
    let mut gpu = GpuState::new_offscreen(256, 192, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    let cam = Camera {
        pos: DVec3::new(0.0, 1.2, -2.5),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.25,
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

    let face_uvs = valkyria_models::held_item_3d::HeldBlockFaceUvs {
        top: [0.0, 0.0, 0.25, 0.25],
        bottom: [0.25, 0.0, 0.5, 0.25],
        north: [0.5, 0.0, 0.75, 0.25],
        south: [0.75, 0.0, 1.0, 0.25],
        west: [0.0, 0.25, 0.25, 0.5],
        east: [0.25, 0.25, 0.5, 0.5],
    };
    let side_tint = [0.95, 0.90, 0.85, 1.0];
    let top_tint = [0.45, 0.88, 0.30, 1.0];

    // 1) Reference CPU LitEntityBatch (5-stack grass block + 3-stack stone slab)
    let mut cpu_extras = FrameExtras::default();
    for &(item_id, pos, stack_size, age, hover) in &[
        (2i16, [-0.6f32, 0.0, 0.5], 64u8, 37.0f32, 0.85f32),
        (44i16, [0.6f32, 0.0, 0.5], 24u8, 19.0f32, 2.15f32),
    ] {
        let mut v = Vec::new();
        let mut i = Vec::new();
        let dropped = valkyria_models::item_entities::DroppedItemState {
            item_id,
            stack_size,
            age,
            partial_ticks: 0.35,
            hover_start: hover,
            motion,
            block_uvs: face_uvs,
            tint: side_tint,
            top_face_tint: Some(top_tint),
            ..Default::default()
        };
        let _ = valkyria_models::item_entities::build_dropped_item_entity_mesh_with_rgba(
            pos, &dropped, None, &mut v, &mut i,
        );
        cpu_extras.lit_entity_batches.push(LitEntityBatch::opaque(
            EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas),
            v,
            i,
            10,
            14,
        ));
    }
    let (_, cpu_rgba) = gpu
        .render_to_rgba(&cam, &cpu_extras, &atlas, noon, lm_uv, &[])
        .expect("cpu reference render");

    // 2) GPU-Instanced dropped blocks (`dropped_block.wgsl`) on BOTH wgpu AND VkFast!
    let mut gpu_extras = FrameExtras::default();
    gpu_extras
        .gpu_dropped_block_uvs
        .push(GpuDroppedBlockUvSet::from_block_item(2, &face_uvs));
    gpu_extras
        .gpu_dropped_block_uvs
        .push(GpuDroppedBlockUvSet::from_block_item(44, &face_uvs));
    for &(uv_idx, pos, stack_size, age, hover) in &[
        (0u16, [-0.6f32, 0.0, 0.5], 64u8, 37.0f32, 0.85f32),
        (1u16, [0.6f32, 0.0, 0.5], 24u8, 19.0f32, 2.15f32),
    ] {
        let first = gpu_extras.gpu_dropped_blocks.len();
        GpuDroppedBlockInstance::append_dropped_stack(
            pos,
            age,
            0.35,
            hover,
            stack_size,
            uv_idx,
            side_tint,
            top_tint,
            10,
            14,
            &mut gpu_extras.gpu_dropped_blocks,
        );
        if let Some(pose) = motion {
            pose.pose_blocks(pos, &mut gpu_extras.gpu_dropped_blocks[first..]);
        }
    }
    let (_, wgpu_inst_rgba) = gpu
        .render_to_rgba(&cam, &gpu_extras, &atlas, noon, lm_uv, &[])
        .expect("wgpu gpu_dropped_blocks");
    let (_, vk_inst_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &gpu_extras, &atlas, noon, lm_uv, &[])
        .expect("vk_fast gpu_dropped_blocks");

    let diff_cpu_vs_gpu = compare_frames(&cpu_rgba, &vk_inst_rgba);
    let diff_wgpu_vs_vk = compare_frames(&wgpu_inst_rgba, &vk_inst_rgba);
    eprintln!(
        "DROPPED_BLOCK_PARITY: cpu_vs_gpu(mse={:.6} max={}) wgpu_vs_vk(mse={:.6} max={})",
        diff_cpu_vs_gpu.mse,
        diff_cpu_vs_gpu.max_abs_diff,
        diff_wgpu_vs_vk.mse,
        diff_wgpu_vs_vk.max_abs_diff
    );
    assert!(
        diff_cpu_vs_gpu.mse < 0.5 && diff_cpu_vs_gpu.max_abs_diff <= 2,
        "GPU dropped blocks diverged from CPU reference! mse={} max={}",
        diff_cpu_vs_gpu.mse,
        diff_cpu_vs_gpu.max_abs_diff
    );
    assert!(
        diff_wgpu_vs_vk.mse < 0.01 && diff_wgpu_vs_vk.max_abs_diff == 0,
        "VkFast dropped blocks diverged from wgpu! mse={} max={}",
        diff_wgpu_vs_vk.mse,
        diff_wgpu_vs_vk.max_abs_diff
    );

    // 2b) GPU-animated dropped blocks (`DROPPED_BLOCK_GPU_ANIM_BIT` + `partial_ticks = 0.35`)
    //     must match both CPU-animated `append_dropped_stack` and `wgpu == VkFast` pixel-for-pixel!
    if motion.is_none() {
        let mut anim_extras = FrameExtras::default();
        anim_extras.partial_ticks = 0.35;
        anim_extras.gpu_dropped_block_uvs = gpu_extras.gpu_dropped_block_uvs.clone();
        let side_rgba8 = valkyria_models::pack_rgba8_unorm(side_tint);
        let top_rgba8 = valkyria_models::pack_rgba8_unorm(top_tint);
        for &(uv_idx, pos, stack_size, age, hover) in &[
            (0u16, [-0.6f32, 0.0, 0.5], 64u8, 37.0f32, 0.85f32),
            (1u16, [0.6f32, 0.0, 0.5], 24u8, 19.0f32, 2.15f32),
        ] {
            GpuDroppedBlockInstance::append_dropped_stack_gpu_anim(
                pos,
                age,
                hover,
                stack_size,
                uv_idx,
                side_rgba8,
                top_rgba8,
                10,
                14,
                &mut anim_extras.gpu_dropped_blocks,
            );
        }
        let (_, wgpu_anim) = gpu
            .render_to_rgba(&cam, &anim_extras, &atlas, noon, lm_uv, &[])
            .expect("wgpu gpu_anim dropped blocks");
        let (_, vk_anim) = gpu
            .render_to_rgba_vk_fast(&cam, &anim_extras, &atlas, noon, lm_uv, &[])
            .expect("vk_fast gpu_anim dropped blocks");
        let diff_anim_vs_ref = compare_frames(&vk_inst_rgba, &vk_anim);
        let diff_anim_vk_wgpu = compare_frames(&wgpu_anim, &vk_anim);
        eprintln!(
            "DROPPED_BLOCK_GPU_ANIM_PARITY: vs_cpu_anim(mse={:.6} max={}) wgpu_vs_vk(mse={:.6} max={})",
            diff_anim_vs_ref.mse,
            diff_anim_vs_ref.max_abs_diff,
            diff_anim_vk_wgpu.mse,
            diff_anim_vk_wgpu.max_abs_diff
        );
        assert!(
            diff_anim_vs_ref.mse < 0.05 && diff_anim_vs_ref.max_abs_diff <= 1,
            "GPU-animated dropped blocks diverged from CPU-animated! mse={} max={}",
            diff_anim_vs_ref.mse,
            diff_anim_vs_ref.max_abs_diff
        );
        assert_eq!(
            diff_anim_vk_wgpu.max_abs_diff, 0,
            "VkFast vs wgpu GPU-animated dropped blocks diverged!"
        );
    }

    // 3) Direct raw-Vulkan pipelined texture copy parity (20 Hz lightmap + animated atlas tile):
    //    mutate lightmap & tile [0,0,16x16] on VkFast, then immediately verify wgpu fallback matches 1:1!
    let night_lm = Some(LightmapParams {
        dimension: LightmapDimension::Nether,
        sun_brightness: 0.2,
        torch_flicker: 0.05,
        lightning_flash: false,
        gamma_setting: 0.5,
        night_vision_brightness: 0.0,
        boss_darken_sky: 0.0,
    });
    let mut tile_rgba = vec![0u8; 16 * 16 * 4];
    for px in tile_rgba.chunks_exact_mut(4) {
        px.copy_from_slice(&[240, 40, 220, 255]);
    }
    gpu_extras.atlas_tile_updates.push((0, 0, 16, tile_rgba));
    let (_, vk_tex_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &gpu_extras, &atlas, night_lm, lm_uv, &[])
        .expect("vk_fast direct tex copy");
    gpu_extras.atlas_tile_updates.clear();
    let (_, wgpu_after_vk_rgba) = gpu
        .render_to_rgba(&cam, &gpu_extras, &atlas, night_lm, lm_uv, &[])
        .expect("wgpu after vk_fast direct tex copy");
    let diff_tex = compare_frames(&vk_tex_rgba, &wgpu_after_vk_rgba);
    let diff_before_after = compare_frames(&vk_inst_rgba, &vk_tex_rgba);
    eprintln!(
        "DIRECT_VK_TEX_COPY_PARITY: vk_vs_wgpu_after(mse={:.6} max={}) delta_from_prev(mse={:.2})",
        diff_tex.mse, diff_tex.max_abs_diff, diff_before_after.mse
    );
    assert!(
        diff_before_after.mse > 5.0,
        "direct Vulkan lightmap + atlas tile copy must visibly update rendered pixels!"
    );
    assert!(
        diff_tex.mse < 0.01 && diff_tex.max_abs_diff == 0,
        "direct Vulkan tex copy diverged from wgpu! mse={} max={}",
        diff_tex.mse,
        diff_tex.max_abs_diff
    );
}

#[test]
fn gpu_extruded_items_match_cpu_and_vk_fast_pixel_for_pixel() {
    check_extruded_items(None);
}

fn check_extruded_items(motion: Option<valkyria_models::item_entities::DropMotion>) {
    let mut item_rgba = vec![0u8; 64 * 64 * 4];
    for y in 0..16usize {
        for x in 0..16usize {
            let is_blade = (x == y && (3..=13).contains(&x))
                || (x + 1 == y && (4..=12).contains(&x))
                || (x + y == 11 && (2..=8).contains(&x));
            if is_blade {
                let off = (y * 64 + x) * 4;
                item_rgba[off] = 60 + (x as u8) * 12;
                item_rgba[off + 1] = 200;
                item_rgba[off + 2] = 220;
                item_rgba[off + 3] = 255;
            }
        }
    }
    let atlas = BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: item_rgba,
        tiles: HashMap::new(),
    };
    let mut resources = fallback_render_resources(atlas.clone(), fallback_gui_textures());
    resources.item_atlas = atlas.clone();
    let item_uv = [0.0, 0.0, 16.0 / 64.0, 16.0 / 64.0];
    let cached = valkyria_models::held_item_3d::CachedExtrudedSpriteMesh::build_from_rgba(
        &atlas.rgba,
        64,
        64,
        item_uv,
        None,
    );
    let gpu_mesh = std::sync::Arc::new(cached.to_gpu_mesh_data());

    let mut gpu = GpuState::new_offscreen(256, 256, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    let cam = Camera {
        pos: DVec3::new(0.0, 0.4, -2.4),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.05,
        fov_deg: 60.0,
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
    let base_color = [0.92, 0.96, 1.0, 1.0];
    let ov_color = [1.0, 1.0, 1.0, 1.0];

    // 1) CPU reference: 1 held sword (with reflection/rotation) + 1 dropped 5-stack flat item
    let held_mat = Mat4::from_translation(Vec3::new(-0.6, 0.3, 0.2))
        * Mat4::from_rotation_y(0.55)
        * Mat4::from_rotation_z(-0.4)
        * Mat4::from_scale(Vec3::new(-0.85, 0.85, 0.85));
    let mut cpu_v = Vec::new();
    let mut cpu_i = Vec::new();
    cached.append_transformed(held_mat, base_color, ov_color, &mut cpu_v, &mut cpu_i);
    let dropped = valkyria_models::item_entities::DroppedItemState {
        item_id: 276,
        stack_size: 48,
        age: 29.0,
        partial_ticks: 0.4,
        hover_start: 1.25,
        motion,
        item_uv,
        tint: base_color,
        overlay_tint: ov_color,
        ..Default::default()
    };
    let _ = valkyria_models::item_entities::build_dropped_item_entity_mesh_cached(
        [0.6, 0.0, 0.2],
        &dropped,
        Some(&cached),
        &mut cpu_v,
        &mut cpu_i,
    );
    let mut cpu_extras = FrameExtras::default();
    cpu_extras.lit_entity_batches.push(LitEntityBatch::opaque(
        EntityBatchTexture::Extra(ExtraEntityTexture::ItemAtlas),
        cpu_v,
        cpu_i,
        11,
        14,
    ));
    let (_, cpu_rgba) = gpu
        .render_to_rgba(&cam, &cpu_extras, &atlas, noon, lm_uv, &[])
        .expect("cpu extruded ref");

    // 2) GPU instanced (`extruded_item.wgsl`) on BOTH wgpu AND VkFast (plain + enchanted test!)
    let mut gpu_extras = FrameExtras::default();
    gpu_extras.gpu_extruded_mesh_snapshot = Some(std::sync::Arc::new(GpuExtrudedMeshSnapshot {
        epoch: 1,
        meshes: vec![gpu_mesh],
    }));
    gpu_extras
        .gpu_extruded_instances
        .push(GpuExtrudedItemInstance::from_transform(
            held_mat, base_color, ov_color, 11, 14,
        ));
    if let Some(pose) = motion {
        pose.append_flat([0.6, 0.0, 0.2], 48, base_color, ov_color, [11, 14], &mut gpu_extras.gpu_extruded_instances);
    } else {
        GpuExtrudedItemInstance::append_dropped_flat_stack(
            [0.6, 0.0, 0.2], 29.0, 0.4, 1.25, 48, base_color, ov_color, 11, 14,
            &mut gpu_extras.gpu_extruded_instances,
        );
    }
    gpu_extras.gpu_extruded_draws.push(GpuExtrudedItemDraw {
        mesh_id: 0,
        is_block_atlas: false,
        enchanted: false,
        first_instance: 0,
        instance_count: gpu_extras.gpu_extruded_instances.len() as u32,
    });
    let (_, wgpu_rgba) = gpu
        .render_to_rgba(&cam, &gpu_extras, &atlas, noon, lm_uv, &[])
        .expect("wgpu extruded");
    let (_, vk_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &gpu_extras, &atlas, noon, lm_uv, &[])
        .expect("vk extruded");
    let diff_cpu_vs_gpu = compare_frames(&cpu_rgba, &vk_rgba);
    let diff_wgpu_vs_vk = compare_frames(&wgpu_rgba, &vk_rgba);
    eprintln!(
        "EXTRUDED_ITEM_PARITY: cpu_vs_gpu(mse={:.6} max={}) wgpu_vs_vk(mse={:.6} max={})",
        diff_cpu_vs_gpu.mse,
        diff_cpu_vs_gpu.max_abs_diff,
        diff_wgpu_vs_vk.mse,
        diff_wgpu_vs_vk.max_abs_diff
    );
    assert!(
        diff_cpu_vs_gpu.mse < 0.5 && diff_cpu_vs_gpu.max_abs_diff <= 2,
        "GPU extruded items diverged from CPU reference! mse={} max={}",
        diff_cpu_vs_gpu.mse,
        diff_cpu_vs_gpu.max_abs_diff
    );
    assert!(
        diff_wgpu_vs_vk.mse < 0.01 && diff_wgpu_vs_vk.max_abs_diff == 0,
        "VkFast extruded items diverged from wgpu! mse={} max={}",
        diff_wgpu_vs_vk.mse,
        diff_wgpu_vs_vk.max_abs_diff
    );

    // 2b) GPU-animated dropped flat items (`light_meta.z = 1.0` + `partial_ticks = 0.4`)!
    if motion.is_none() {
        let mut anim_extras = FrameExtras::default();
        anim_extras.partial_ticks = 0.4;
        anim_extras.gpu_extruded_mesh_snapshot = gpu_extras.gpu_extruded_mesh_snapshot.clone();
        anim_extras
            .gpu_extruded_instances
            .push(GpuExtrudedItemInstance::from_transform(
                held_mat, base_color, ov_color, 11, 14,
            ));
        GpuExtrudedItemInstance::append_dropped_flat_stack_gpu_anim(
            [0.6, 0.0, 0.2],
            29.0,
            1.25,
            48,
            base_color,
            ov_color,
            11,
            14,
            &mut anim_extras.gpu_extruded_instances,
        );
        anim_extras.gpu_extruded_draws = gpu_extras.gpu_extruded_draws.clone();
        let (_, wgpu_anim) = gpu
            .render_to_rgba(&cam, &anim_extras, &atlas, noon, lm_uv, &[])
            .expect("wgpu gpu_anim extruded");
        let (_, vk_anim) = gpu
            .render_to_rgba_vk_fast(&cam, &anim_extras, &atlas, noon, lm_uv, &[])
            .expect("vk_fast gpu_anim extruded");
        let diff_anim_vs_ref = compare_frames(&vk_rgba, &vk_anim);
        let diff_anim_vk_wgpu = compare_frames(&wgpu_anim, &vk_anim);
        eprintln!(
            "EXTRUDED_ITEM_GPU_ANIM_PARITY: vs_cpu_anim(mse={:.6} max={}) wgpu_vs_vk(mse={:.6} max={})",
            diff_anim_vs_ref.mse,
            diff_anim_vs_ref.max_abs_diff,
            diff_anim_vk_wgpu.mse,
            diff_anim_vk_wgpu.max_abs_diff
        );
        assert!(
            diff_anim_vs_ref.mse < 0.05 && diff_anim_vs_ref.max_abs_diff <= 1,
            "GPU-animated extruded flat items diverged from CPU-animated! mse={} max={}",
            diff_anim_vs_ref.mse,
            diff_anim_vs_ref.max_abs_diff
        );
        assert_eq!(
            diff_anim_vk_wgpu.max_abs_diff, 0,
            "VkFast vs wgpu GPU-animated extruded items diverged!"
        );
    }

    // 3) Enchanted glint parity (`extruded_item_glint.wgsl`): wgpu vs VkFast!
    gpu_extras.gpu_extruded_draws[0].enchanted = true;
    let (_, wgpu_glint) = gpu
        .render_to_rgba(&cam, &gpu_extras, &atlas, noon, lm_uv, &[])
        .expect("wgpu extruded glint");
    let (_, vk_glint) = gpu
        .render_to_rgba_vk_fast(&cam, &gpu_extras, &atlas, noon, lm_uv, &[])
        .expect("vk extruded glint");
    let diff_glint = compare_frames(&wgpu_glint, &vk_glint);
    let diff_glint_delta = compare_frames(&vk_rgba, &vk_glint);
    eprintln!(
        "EXTRUDED_ITEM_GLINT_PARITY: wgpu_vs_vk(mse={:.6} max={}) glint_delta(mse={:.2})",
        diff_glint.mse, diff_glint.max_abs_diff, diff_glint_delta.mse
    );
    assert!(
        diff_glint_delta.mse > 1.0,
        "enchanted extruded item must visibly render glint!"
    );
    assert!(
        diff_glint.mse < 0.05 && diff_glint.max_abs_diff <= 1,
        "VkFast extruded glint diverged from wgpu! mse={} max={}",
        diff_glint.mse,
        diff_glint.max_abs_diff
    );
    // Frozen glint must still react to a tint change and to intensity zero.
    for rgba in [[0.1, 1., 0.3, 0.8], [1., 0., 0., 0.]] {
        gpu_extras.glint_style = Some(crate::glint_and_fb_capture::GlintStyle { rgba, speed: 0. });
        let (_, styled) = gpu.render_to_rgba(&cam, &gpu_extras, &atlas, noon, lm_uv, &[]).unwrap();
        let (_, fast) = gpu.render_to_rgba_vk_fast(&cam, &gpu_extras, &atlas, noon, lm_uv, &[]).unwrap();
        assert!(compare_frames(&styled, &fast).max_abs_diff <= 1);
        assert!(compare_frames(&styled, &vk_glint).mse > 1.);
        if rgba[3] == 0. {
            assert_eq!(compare_frames(&styled, &wgpu_rgba).max_abs_diff, 0);
        }
    }
}
