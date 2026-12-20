use super::*;

#[test]
#[ignore = "Phase 7A-1: 2,500-frame multi-pass Vulkan/wgpu randomized fuzz & pixel-parity torture test"]
fn fuzz_vk_fast_and_wgpu_all_passes_stability() {
    // Deterministic SplitMix64 PRNG so any discovered bug is 100% reproducible!
    struct Rng(u64);
    impl Rng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        fn usize(&mut self, bound: usize) -> usize {
            (self.next_u64() as usize) % bound.max(1)
        }
        fn bool(&mut self, pct: usize) -> bool {
            self.usize(100) < pct
        }
        fn f32_range(&mut self, lo: f32, hi: f32) -> f32 {
            let u = ((self.next_u64() >> 40) as f32) * (1.0 / ((1u32 << 24) as f32));
            lo + u * (hi - lo)
        }
    }

    let mut rng = Rng(0x5A17_F022_7A01_2500);
    let mut atlas_rgba = vec![0u8; 64 * 64 * 4];
    for y in 0..64usize {
        for x in 0..64usize {
            let i = (y * 64 + x) * 4;
            let border = (x % 16 == 0) || (y % 16 == 0);
            atlas_rgba[i] = if border { 60 } else { ((x * 4) & 255) as u8 };
            atlas_rgba[i + 1] = if border { 180 } else { ((y * 4) & 255) as u8 };
            atlas_rgba[i + 2] = (((x + y) * 3) & 255) as u8;
            atlas_rgba[i + 3] = 255;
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
    let mut gpu = GpuState::new_offscreen(640, 360, &resources);
    assert!(
        gpu.vk_fast.is_some(),
        "VkFast must initialize on RTX 5080 for fuzz torture test"
    );

    // Pre-mesh a 5x5 chunk grid (`ClientWorld::generate_showcase(2)`) for dynamic chunk churn.
    let world = valkyria_world::ClientWorld::generate_showcase(2);
    let chunk_positions: Vec<ChunkPos> = world.chunks.keys().copied().collect();
    let chunk_meshes: Vec<(ChunkPos, ChunkMeshData)> = chunk_positions
        .iter()
        .map(|&cp| (cp, mesher::mesh_chunk(&world, cp, &atlas)))
        .collect();
    for (cp, m) in &chunk_meshes {
        gpu.upload_chunk(*cp, m);
    }

    // Reusable static sample meshes (PaperDoll, EnchantBook, Box, Extruded sprites)
    let mut pd_verts = Vec::new();
    let mut pd_indices = Vec::new();
    let pd_anim = valkyria_models::mobs::player::PlayerAnimState::default();
    valkyria_models::mobs::player::build_player_mesh(
        [0.0, 0.0, 0.0],
        &pd_anim,
        &mut pd_verts,
        &mut pd_indices,
    );
    let mut pd_armor_v = Vec::new();
    let mut pd_armor_i = Vec::new();
    let armor_spec =
        valkyria_models::armor_layers::ArmorPieceSpec::from_item_id(311, None, false)
            .expect("diamond chest");
    let _ = valkyria_models::armor_layers::build_armor_layer_mesh_for_wearer_ex(
        [0.0, 0.0, 0.0],
        &valkyria_models::PlayerAnimState::default(),
        &armor_spec,
        valkyria_models::armor_layers::ArmorWearerKind::Player,
        false,
        0.0,
        &mut pd_armor_v,
        &mut pd_armor_i,
    );
    let mut book_v = Vec::new();
    let mut book_i = Vec::new();
    valkyria_models::tile_entities::build_enchanting_book_mesh_ex(
        [0.0, 0.0, 0.0],
        0.0,
        0.65,
        0.2,
        0.8,
        &mut book_v,
        &mut book_i,
    );
    let mut mob_v = Vec::new();
    let mut mob_i = Vec::new();
    valkyria_models::mobs::build_mob_mesh(
        54,
        [8.0, 66.0, 12.0],
        &valkyria_models::PlayerAnimState::default(),
        &mut mob_v,
        &mut mob_i,
    );

    let make_extruded_sprite =
        |seed: u8| -> std::sync::Arc<valkyria_models::held_item_3d::GpuExtrudedSpriteMeshData> {
            let mut rgba = vec![0u8; 16 * 16 * 4];
            for y in 3..13usize {
                for x in 4..12usize {
                    let idx = (y * 16 + x) * 4;
                    rgba[idx] = seed.wrapping_mul(37).wrapping_add(x as u8 * 12);
                    rgba[idx + 1] = 200;
                    rgba[idx + 2] = 120u8.wrapping_add(y as u8 * 8);
                    rgba[idx + 3] = 255;
                }
            }
            std::sync::Arc::new(
                valkyria_models::held_item_3d::CachedExtrudedSpriteMesh::build_from_rgba(
                    &rgba,
                    16,
                    16,
                    [0.0, 0.0, 1.0, 1.0],
                    None,
                )
                .to_gpu_mesh_data(),
            )
        };

    let mut ext_epoch = 1u64;
    let mut ext_meshes = vec![make_extruded_sprite(1), make_extruded_sprite(2)];
    let mut ext_snapshot = std::sync::Arc::new(GpuExtrudedMeshSnapshot {
        epoch: ext_epoch,
        meshes: ext_meshes.clone(),
    });

    let mut overlay_ver = 1u64;
    let mut hud_ver = 1u64;
    let mut cached_ov_arc = {
        let mut sb = ScreenDrawBatches::default();
        let mut ul = valkyria_ui::quad::UiDrawList::new();
        ul.push_rect(8.0, 8.0, 140.0, 48.0, [0.0, 0.0, 0.0, 0.45]);
        sb.push(ScreenTexture::Solid, ul);
        std::sync::Arc::new(sb)
    };
    let mut cached_hud_arc = std::sync::Arc::new(VanillaHudState::default());

    let viewports: [(u32, u32); 5] = [
        (640, 360),
        (320, 240),
        (641, 361),
        (800, 450),
        (960, 540),
    ];

    let mut exact_parity_checks = 0usize;
    let mut glint_parity_checks = 0usize;
    let mut secondary_frames = 0usize;
    let mut resizes_done = 0usize;
    let mut chunk_churn_ops = 0usize;

    let t_start = std::time::Instant::now();
    let total_frames = 2500usize;
    let mut extras = FrameExtras::default();

    for frame_idx in 0..total_frames {
        extras.clear_for_reuse();

        // Periodic viewport resize (including odd dimensions like 641x361!)
        if frame_idx > 0 && frame_idx % 350 == 0 {
            let (w, h) = viewports[(frame_idx / 350) % viewports.len()];
            gpu.resize(winit::dpi::PhysicalSize::new(w, h));
            resizes_done += 1;
        }

        // Periodic dynamic terrain chunk remove / re-upload churn
        if frame_idx % 17 == 0 && !chunk_meshes.is_empty() {
            let idx = rng.usize(chunk_meshes.len());
            let (cp, ref m) = chunk_meshes[idx];
            if rng.bool(40) {
                let _ = gpu.remove_chunk(cp);
            } else {
                gpu.upload_chunk(cp, m);
            }
            chunk_churn_ops += 1;
        }

        // Periodically append new extruded meshes (testing append-only VB/IB) and test 1 epoch reload!
        if frame_idx % 180 == 90 && ext_meshes.len() < 16 {
            ext_meshes.push(make_extruded_sprite((ext_meshes.len() + 3) as u8));
            ext_snapshot = std::sync::Arc::new(GpuExtrudedMeshSnapshot {
                epoch: ext_epoch,
                meshes: ext_meshes.clone(),
            });
        } else if frame_idx == 1250 {
            ext_epoch += 1;
            ext_meshes.truncate(3);
            ext_snapshot = std::sync::Arc::new(GpuExtrudedMeshSnapshot {
                epoch: ext_epoch,
                meshes: ext_meshes.clone(),
            });
        }

        let is_parity_frame = frame_idx % 100 == 50;
        let force_no_glint = is_parity_frame && ((frame_idx / 100) % 2 == 0);

        // Toggle Primary vs Secondary CmdBuf path randomly
        let use_secondary = rng.bool(40);
        if let Some(ref mut vk) = gpu.vk_fast {
            vk.test_force_secondary_offscreen = use_secondary;
        }
        if use_secondary {
            secondary_frames += 1;
        }

        let cam = Camera {
            pos: DVec3::new(
                rng.f32_range(-8.0, 24.0) as f64,
                rng.f32_range(64.5, 76.0) as f64,
                rng.f32_range(-8.0, 24.0) as f64,
            ),
            yaw: rng.f32_range(-std::f32::consts::PI, std::f32::consts::PI),
            pitch: rng.f32_range(-1.35, 1.35),
            fov_deg: rng.f32_range(45.0, 105.0),
        };

        let lm = Some(LightmapParams {
            dimension: match rng.usize(10) {
                0 => LightmapDimension::Nether,
                1 => LightmapDimension::End,
                _ => LightmapDimension::Overworld,
            },
            sun_brightness: rng.f32_range(0.2, 1.0),
            torch_flicker: rng.f32_range(-0.04, 0.04),
            lightning_flash: rng.bool(5),
            gamma_setting: rng.f32_range(0.0, 1.0),
            night_vision_brightness: if rng.bool(15) { 1.0 } else { 0.0 },
            boss_darken_sky: if rng.bool(10) { 0.4 } else { 0.0 },
        });
        let lm_uv = [
            (rng.usize(16) as f32 + 0.5) / 16.0,
            (rng.usize(16) as f32 + 0.5) / 16.0,
        ];

        // Dynamic keyed texture uploads (skins, maps, banners)
        if rng.bool(20) {
            let skin_key = (rng.usize(12) + 1) as u64;
            let mut rgba = vec![0u8; 64 * 64 * 4];
            for p in rgba.chunks_exact_mut(4) {
                p[0] = (skin_key * 29) as u8;
                p[1] = 160;
                p[2] = 210;
                p[3] = 255;
            }
            extras.keyed_skin_uploads.push((skin_key, rgba));
        }
        if rng.bool(15) {
            let mid = (rng.usize(8) + 1) as i32;
            let rgba = vec![((mid * 31) & 255) as u8; 128 * 128 * 4];
            extras.keyed_map_uploads.push((mid, rgba));
        }
        if rng.bool(15) {
            let bh = (rng.usize(8) + 100) as u64;
            let rgba = vec![((bh * 19) & 255) as u8; 64 * 64 * 4];
            extras.keyed_banner_uploads.push((bh, rgba));
        }

        // 1. GPU-instanced Entity Boxes (covering plain=0/glint>0, trans-only, skin keys, & mixed!)
        let box_mode = rng.usize(6);
        if box_mode != 0 {
            let n_plain = if box_mode == 2 { 0 } else { rng.usize(120) };
            let n_glint = if force_no_glint || box_mode == 3 {
                0
            } else {
                rng.usize(40)
            };
            let n_trans = if box_mode == 4 { 0 } else { rng.usize(24) };
            let use_remote_skin = rng.bool(50);
            if use_remote_skin {
                extras.gpu_entity_skin_keys.push((rng.usize(12) + 1) as u64);
            }
            let dummy_anim = valkyria_models::mobs::player::PlayerAnimState::default();
            let mut box_model = valkyria_models::mobs::player::ModelPlayer::new(false);
            box_model.set_rotation_angles(&dummy_anim);
            for k in 0..(n_plain / 12).max(usize::from(n_plain > 0)) {
                let layer = if use_remote_skin && k % 2 == 0 {
                    entity_box_layers::encode_remote_skin(0, false)
                } else {
                    entity_box_layers::STEVE
                };
                box_model.append_box_instances(
                    [
                        cam.pos.x as f32 + rng.f32_range(-8.0, 8.0),
                        66.0,
                        cam.pos.z as f32 + rng.f32_range(-8.0, 8.0),
                    ],
                    &dummy_anim,
                    None,
                    [1.0; 4],
                    [0.0; 4],
                    12,
                    15,
                    layer,
                    &mut extras.gpu_entity_boxes,
                );
            }
            for _ in 0..(n_glint / 12).max(usize::from(n_glint > 0)) {
                box_model.append_box_instances(
                    [
                        cam.pos.x as f32 + rng.f32_range(-6.0, 6.0),
                        66.0,
                        cam.pos.z as f32 + rng.f32_range(-6.0, 6.0),
                    ],
                    &dummy_anim,
                    None,
                    [1.0; 4],
                    [0.0; 4],
                    12,
                    15,
                    entity_box_layers::ARMOR_DIAMOND_1,
                    &mut extras.gpu_entity_glint_boxes,
                );
            }
            for _ in 0..(n_trans / 12).max(usize::from(n_trans > 0)) {
                box_model.append_box_instances(
                    [
                        cam.pos.x as f32 + rng.f32_range(-6.0, 6.0),
                        66.0,
                        cam.pos.z as f32 + rng.f32_range(-6.0, 6.0),
                    ],
                    &dummy_anim,
                    None,
                    [1.0, 1.0, 1.0, 0.25],
                    [0.0; 4],
                    12,
                    15,
                    entity_box_layers::SLIME,
                    &mut extras.gpu_entity_translucent_boxes,
                );
            }
        }

        // 2. GPU-instanced Dropped Blocks (plain-only, glint-only, and mixed!)
        let db_mode = rng.usize(5);
        if db_mode != 0 {
            let palette_len = 1 + rng.usize(6);
            for u in 0..palette_len {
                let u0 = (u % 4) as f32 * 0.25;
                let v0 = ((u / 4) % 4) as f32 * 0.25;
                let rect = [u0, v0, u0 + 0.25, v0 + 0.25];
                let uvs = valkyria_models::held_item_3d::HeldBlockFaceUvs::all(rect);
                extras.gpu_dropped_block_uvs.push(
                    valkyria_models::item_entities::GpuDroppedBlockUvSet::from_block_item(
                        1, &uvs,
                    ),
                );
            }
            let n_db_plain = if db_mode == 2 { 0 } else { rng.usize(60) };
            let n_db_glint = if force_no_glint || db_mode == 3 {
                0
            } else {
                rng.usize(20)
            };
            for i in 0..n_db_plain {
                valkyria_models::item_entities::GpuDroppedBlockInstance::append_dropped_stack(
                    [
                        cam.pos.x as f32 + rng.f32_range(-7.0, 7.0),
                        66.2,
                        cam.pos.z as f32 + rng.f32_range(-7.0, 7.0),
                    ],
                    frame_idx as f32 * 0.1,
                    0.5,
                    (i as f32) * 0.3,
                    ((i % 5) + 1) as u8,
                    (i % palette_len) as u16,
                    [1.0; 4],
                    [1.0; 4],
                    10,
                    15,
                    &mut extras.gpu_dropped_blocks,
                );
            }
            for i in 0..n_db_glint {
                valkyria_models::item_entities::GpuDroppedBlockInstance::append_dropped_stack(
                    [
                        cam.pos.x as f32 + rng.f32_range(-7.0, 7.0),
                        66.5,
                        cam.pos.z as f32 + rng.f32_range(-7.0, 7.0),
                    ],
                    frame_idx as f32 * 0.1,
                    0.5,
                    (i as f32) * 0.5,
                    2,
                    (i % palette_len) as u16,
                    [1.0; 4],
                    [1.0; 4],
                    15,
                    15,
                    &mut extras.gpu_dropped_block_glint,
                );
            }
        }

        // 3. GPU-instanced Extruded 2D Items (block/item atlas, plain/enchanted)
        if rng.bool(70) {
            extras.gpu_extruded_mesh_snapshot = Some(std::sync::Arc::clone(&ext_snapshot));
            let draw_count = 1 + rng.usize(4);
            for _ in 0..draw_count {
                let mesh_id = rng.usize(ext_meshes.len()) as u32;
                let is_block = rng.bool(30);
                let ench = !force_no_glint && rng.bool(40);
                let first = extras.gpu_extruded_instances.len() as u32;
                let n = 1 + rng.usize(10);
                for j in 0..n {
                    valkyria_models::held_item_3d::GpuExtrudedItemInstance::append_dropped_flat_stack(
                        [
                            cam.pos.x as f32 + rng.f32_range(-6.0, 6.0),
                            66.3,
                            cam.pos.z as f32 + rng.f32_range(-6.0, 6.0),
                        ],
                        (frame_idx + j) as f32 * 0.05,
                        0.25,
                        0.5,
                        1,
                        [1.0; 4],
                        [1.0; 4],
                        12,
                        15,
                        &mut extras.gpu_extruded_instances,
                    );
                }
                let count = extras.gpu_extruded_instances.len() as u32 - first;
                extras.gpu_extruded_draws.push(GpuExtrudedItemDraw {
                    mesh_id,
                    is_block_atlas: is_block,
                    enchanted: ench,
                    first_instance: first,
                    instance_count: count,
                });
            }
        }

        // 4. LitEntityBatches (opaque, translucent, additive, enchanted, crack stage, overlay)
        if rng.bool(65) {
            let mut b = LitEntityBatch::opaque(
                EntityBatchTexture::Mob(MobTextureKey::Zombie),
                mob_v.clone(),
                mob_i.clone(),
                10,
                15,
            );
            if rng.bool(35) {
                b = b.with_overlay_color([1.0, 0.0, 0.0, 0.3]);
            }
            if !force_no_glint && rng.bool(30) {
                b = b.with_enchanted(true);
            }
            if rng.bool(20) {
                b = b.with_destroy_stage(Some(rng.usize(10) as u8));
            }
            extras.lit_entity_batches.push(b);
            if rng.bool(40) {
                extras.lit_entity_batches.push(
                    LitEntityBatch::translucent(
                        EntityBatchTexture::Extra(ExtraEntityTexture::SpiderEyes),
                        mob_v.clone(),
                        mob_i.clone(),
                        15,
                        15,
                        true,
                    )
                    .with_additive(rng.bool(50)),
                );
            }
        }

        // 5. Shadows, Particles, First-Person hand
        if rng.bool(60) {
            let cx = cam.pos.x as f32;
            let cz = cam.pos.z as f32;
            extras.shadow_verts.extend_from_slice(&[
                ParticleVertex { pos: [cx - 0.5, 66.01, cz - 0.5], uv: [0.0, 0.0], color: [1.0, 1.0, 1.0, 0.5] },
                ParticleVertex { pos: [cx - 0.5, 66.01, cz + 0.5], uv: [0.0, 1.0], color: [1.0, 1.0, 1.0, 0.5] },
                ParticleVertex { pos: [cx + 0.5, 66.01, cz + 0.5], uv: [1.0, 1.0], color: [1.0, 1.0, 1.0, 0.5] },
                ParticleVertex { pos: [cx + 0.5, 66.01, cz - 0.5], uv: [1.0, 0.0], color: [1.0, 1.0, 1.0, 0.5] },
            ]);
            extras.shadow_indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        }
        if rng.bool(45) {
            let px = cam.pos.x as f32 + 2.0;
            let py = 67.5;
            let pz = cam.pos.z as f32 + 2.0;
            extras.particle_verts.extend_from_slice(&[
                ParticleVertex { pos: [px - 0.2, py - 0.2, pz], uv: [0.0, 0.0], color: [1.0; 4] },
                ParticleVertex { pos: [px + 0.2, py - 0.2, pz], uv: [0.25, 0.0], color: [1.0; 4] },
                ParticleVertex { pos: [px + 0.2, py + 0.2, pz], uv: [0.25, 0.25], color: [1.0; 4] },
                ParticleVertex { pos: [px - 0.2, py + 0.2, pz], uv: [0.0, 0.25], color: [1.0; 4] },
            ]);
            extras.particle_indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        }
        if rng.bool(50) {
            extras.first_person_verts = pd_verts.clone();
            extras.first_person_indices = pd_indices.clone();
            extras.first_person_glint = !force_no_glint && rng.bool(35);
            extras.first_person_fire = rng.bool(15);
            extras.first_person_underwater = !is_parity_frame && rng.bool(15);
        }

        // 6. Pass 6 / 6b / 6b2 / 6c: Pre-HUD, HUD, Overlay (bursts of rapid changes + static holds!),
        //    PaperDoll (plain + enchanted), Gui3dBook, and PostDoll!
        if rng.bool(30) {
            let mut pre = ScreenDrawBatches::default();
            let mut ul = valkyria_ui::quad::UiDrawList::new();
            ul.push_rect(0.0, 0.0, 120.0, 80.0, [0.2, 0.0, 0.0, 0.15]);
            pre.push(ScreenTexture::Solid, ul);
            extras.pre_hud_batches = Some(pre);
        }
        if rng.bool(80) {
            if rng.bool(15) {
                hud_ver += 1;
                let mut h = VanillaHudState::default();
                h.selected_slot = rng.usize(9) as u8;
                h.health = rng.f32_range(2.0, 20.0);
                cached_hud_arc = std::sync::Arc::new(h);
            }
            extras.hud_cached = Some((hud_ver, std::sync::Arc::clone(&cached_hud_arc)));
        }
        // Alternate bursts of rapidly-changing overlay_cached (12 frames) & static holds (10 frames)
        // to torture-test our 4-frame FrameLinearArena -> VkRetainedBuf promotion!
        let cycle = frame_idx % 22;
        if cycle < 18 {
            if cycle < 10 {
                overlay_ver += 1;
                let mut sb = ScreenDrawBatches::default();
                let mut ul = valkyria_ui::quad::UiDrawList::new();
                ul.push_rect(
                    8.0,
                    8.0,
                    100.0 + (cycle as f32) * 4.0,
                    40.0,
                    [0.0, 0.0, 0.0, 0.45],
                );
                sb.push(ScreenTexture::Solid, ul);
                cached_ov_arc = std::sync::Arc::new(sb);
            }
            extras.overlay_cached = Some((overlay_ver, std::sync::Arc::clone(&cached_ov_arc)));
        }
        if rng.bool(35) {
            let mut scr = ScreenDrawBatches::default();
            let mut ul = valkyria_ui::quad::UiDrawList::new();
            ul.push_rect(40.0, 30.0, 200.0, 140.0, [0.1, 0.1, 0.1, 0.7]);
            scr.push(ScreenTexture::Solid, ul);
            extras.screen_batches = Some(scr);
        }
        if rng.bool(35) {
            let w_px = gpu.config.width;
            let h_px = gpu.config.height;
            let sx = rng.usize((w_px as usize).saturating_sub(80).max(1)) as u32;
            let sy = rng.usize((h_px as usize).saturating_sub(80).max(1)) as u32;
            extras.paper_doll = Some(PaperDollRender {
                feet_x_px: (sx + 40) as f32,
                feet_y_px: (sy + 70) as f32,
                scale_px: 35.0,
                scissor_px: [sx, sy, 80, 80],
                verts: pd_verts.clone(),
                indices: pd_indices.clone(),
                armor_batches: Vec::new(),
                body_pitch_deg: rng.f32_range(-15.0, 15.0),
            });
            extras.paper_doll_lit_batches.push(
                LitEntityBatch::opaque(
                    EntityBatchTexture::Extra(ExtraEntityTexture::ArmorDiamond1),
                    pd_armor_v.clone(),
                    pd_armor_i.clone(),
                    15,
                    15,
                )
                .with_enchanted(!force_no_glint && rng.bool(50)),
            );
        }
        if rng.bool(25) {
            extras.gui_3d_book = Some(Gui3dBookRender {
                center_x_px: 200.0,
                center_y_px: 120.0,
                scale: 2.0,
                scissor_px: [120, 60, 160, 120],
                verts: book_v.clone(),
                indices: book_i.clone(),
            });
        }
        if rng.bool(35) {
            let mut post = ScreenDrawBatches::default();
            let mut ul = valkyria_ui::quad::UiDrawList::new();
            ul.push_rect(90.0, 70.0, 90.0, 40.0, [0.15, 0.02, 0.2, 0.9]);
            post.push(ScreenTexture::Solid, ul);
            extras.post_doll_batches = Some(post);
        }

        if is_parity_frame {
            // Full wgpu vs VkFast pixel-parity oracle every 100th frame!
            let (_, wgpu_rgba) = gpu
                .render_to_rgba(&cam, &extras, &atlas, lm, lm_uv, &[])
                .expect("wgpu parity frame");
            let (_, vk_rgba) = gpu
                .render_to_rgba_vk_fast(&cam, &extras, &atlas, lm, lm_uv, &[])
                .expect("vk_fast parity frame");
            let diff = compare_frames(&wgpu_rgba, &vk_rgba);
            if force_no_glint {
                exact_parity_checks += 1;
                assert!(
                    diff.mse == 0.0 && diff.max_abs_diff == 0,
                    "FUZZ PARITY FAILURE (non-glint) at frame={frame_idx} ({}x{}, sec={use_secondary}): mse={:.6} max={}",
                    gpu.config.width,
                    gpu.config.height,
                    diff.mse,
                    diff.max_abs_diff
                );
            } else {
                glint_parity_checks += 1;
                assert!(
                    diff.mse < 0.25 && diff.max_abs_diff <= 4,
                    "FUZZ PARITY FAILURE (glint) at frame={frame_idx} ({}x{}, sec={use_secondary}): mse={:.6} max={}",
                    gpu.config.width,
                    gpu.config.height,
                    diff.mse,
                    diff.max_abs_diff
                );
            }
        } else {
            // High-speed VkFast offscreen execution (no CPU readback stall)
            let _ = gpu.render_offscreen_vk_fast(&cam, &extras, &atlas, lm, lm_uv, &[]);
        }
    }
    if let Some(ref vk) = gpu.vk_fast {
        vk.wait_idle();
    }
    let elapsed = t_start.elapsed();
    eprintln!(
        "FUZZ_7A1_PASS: {} frames in {:.2}s ({:.0} FPS) | exact_0_mse_checks={} | glint_checks={} | secondary_frames={} | resizes={} | chunk_churn_ops={}",
        total_frames,
        elapsed.as_secs_f64(),
        (total_frames as f64) / elapsed.as_secs_f64(),
        exact_parity_checks,
        glint_parity_checks,
        secondary_frames,
        resizes_done,
        chunk_churn_ops,
    );
}
