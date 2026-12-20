use super::*;

#[test]
#[ignore = "Phase 8D: 1,000-frame multi-pass OptiFine/Iris Vulkan shaderpack randomized fuzz & parity torture test"]
fn fuzz_optifine_shaderpack_pipeline_stability() {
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
    let mut gpu = GpuState::new_offscreen(640, 360, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    gpu.fixed_elapsed_ms = Some(15_000);

    let world = valkyria_world::ClientWorld::generate_showcase(3); // 7x7 = 49 chunks
    let chunk_meshes: Vec<(ChunkPos, ChunkMeshData)> = world
        .chunks
        .keys()
        .copied()
        .map(|cp| (cp, mesher::mesh_chunk(&world, cp, &atlas)))
        .collect();
    for (cp, m) in &chunk_meshes {
        gpu.upload_chunk(*cp, m);
    }

    // Pre-compile 4 distinct real-world shaderpacks + malformed error pack
    let tmp = std::env::temp_dir().join(format!(
        "valkyria_fuzz8a_sp_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let sp_dir = tmp.join("packs");
    let cache_dir = tmp.join("cache");
    let vib_zip = shaderpack::reference_pack::ensure_builtin_reference_shaderpack(&sp_dir)
        .expect("write vibrant zip");
    let vib_entry = shaderpack::ShaderPackEntry {
        name: shaderpack::reference_pack::REFERENCE_PACK_FILENAME.to_string(),
        path: vib_zip,
        is_zip: true,
    };
    let mut high_ovr = HashMap::new();
    high_ovr.insert("SHADOW_RES".to_string(), "1024".to_string());
    high_ovr.insert("SHADOW_SAMPLES".to_string(), "4".to_string());
    high_ovr.insert("BLOOM_ENABLED".to_string(), "true".to_string());
    high_ovr.insert("GODRAYS_ENABLED".to_string(), "true".to_string());
    shaderpack::save_pack_options(&vib_entry, &high_ovr).unwrap();
    let pack_vib_high =
        shaderpack::load_and_compile_shader_pack(&vib_entry, 0, Some(&cache_dir))
            .expect("compile vibrant HIGH");

    let mut low_ovr = HashMap::new();
    low_ovr.insert("SHADOW_RES".to_string(), "512".to_string());
    low_ovr.insert("SHADOW_SAMPLES".to_string(), "1".to_string());
    low_ovr.insert("BLOOM_ENABLED".to_string(), "false".to_string());
    low_ovr.insert("GODRAYS_ENABLED".to_string(), "false".to_string());
    shaderpack::save_pack_options(&vib_entry, &low_ovr).unwrap();
    let pack_vib_low =
        shaderpack::load_and_compile_shader_pack(&vib_entry, 0, Some(&cache_dir))
            .expect("compile vibrant LOW");
    let pack_vib_nether =
        shaderpack::load_and_compile_shader_pack(&vib_entry, -1, Some(&cache_dir))
            .expect("compile vibrant NETHER");
    let pack_vib_end =
        shaderpack::load_and_compile_shader_pack(&vib_entry, 1, Some(&cache_dir))
            .expect("compile vibrant END");

    let min_dir = sp_dir.join("MinimalFuzz");
    std::fs::create_dir_all(min_dir.join("shaders")).unwrap();
    std::fs::write(
        min_dir.join("shaders/gbuffers_terrain.vsh"),
        "#version 120\nvarying vec2 uv;\nvarying vec4 col;\nvoid main(){gl_Position=ftransform();uv=gl_MultiTexCoord0.xy;col=gl_Color;}\n",
    )
    .unwrap();
    std::fs::write(
        min_dir.join("shaders/gbuffers_terrain.fsh"),
        "#version 120\nuniform sampler2D texture;\nvarying vec2 uv;\nvarying vec4 col;\nvoid main(){gl_FragData[0]=texture2D(texture,uv)*col;}\n",
    )
    .unwrap();
    let pack_minimal = shaderpack::load_and_compile_shader_pack(
        &shaderpack::ShaderPackEntry {
            name: "MinimalFuzz".to_string(),
            path: min_dir,
            is_zip: false,
        },
        0,
        Some(&cache_dir),
    )
    .expect("compile minimal pack");

    let iris_dir = sp_dir.join("Iris330Fuzz");
    std::fs::create_dir_all(iris_dir.join("shaders")).unwrap();
    std::fs::write(
        iris_dir.join("shaders/shaders.properties"),
        "shadow.enabled=false\nsize.buffer.colortex3=0.5 0.5\n",
    )
    .unwrap();
    std::fs::write(
        iris_dir.join("shaders/gbuffers_terrain.vsh"),
        "#version 330 compatibility\nout vec2 uv;\nout vec4 col;\nvoid main(){gl_Position=ftransform();uv=gl_MultiTexCoord0.xy;col=gl_Color;}\n",
    )
    .unwrap();
    std::fs::write(
        iris_dir.join("shaders/gbuffers_terrain.fsh"),
        "#version 330 compatibility\nuniform sampler2D gtexture;\nin vec2 uv;\nin vec4 col;\nlayout(location=0) out vec4 c0;\nvoid main(){/* RENDERTARGETS: 0 */ c0=texture(gtexture,uv)*col;}\n",
    )
    .unwrap();
    std::fs::write(
        iris_dir.join("shaders/composite.vsh"),
        "#version 330 compatibility\nout vec2 uv;\nvoid main(){gl_Position=ftransform();uv=gl_MultiTexCoord0.xy;}\n",
    )
    .unwrap();
    std::fs::write(
        iris_dir.join("shaders/composite.fsh"),
        "#version 330 compatibility\nuniform sampler2D colortex0;\nin vec2 uv;\nlayout(location=0) out vec4 c3;\nvoid main(){/* RENDERTARGETS: 3 */ c3=texture(colortex0,uv)*0.5;}\n",
    )
    .unwrap();
    std::fs::write(
        iris_dir.join("shaders/final.vsh"),
        "#version 330 compatibility\nout vec2 uv;\nvoid main(){gl_Position=ftransform();uv=gl_MultiTexCoord0.xy;}\n",
    )
    .unwrap();
    std::fs::write(
        iris_dir.join("shaders/final.fsh"),
        "#version 330 compatibility\nuniform sampler2D colortex0;\nuniform sampler2D colortex3;\nin vec2 uv;\nlayout(location=0) out vec4 fc;\nvoid main(){fc=vec4(mix(texture(colortex0,uv).rgb,texture(colortex3,uv).rgb,0.2),1.0);}\n",
    )
    .unwrap();
    let pack_iris = shaderpack::load_and_compile_shader_pack(
        &shaderpack::ShaderPackEntry {
            name: "Iris330Fuzz".to_string(),
            path: iris_dir,
            is_zip: false,
        },
        0,
        Some(&cache_dir),
    )
    .expect("compile iris330 fuzz pack");

    let bad_dir = sp_dir.join("BadFuzz");
    std::fs::create_dir_all(bad_dir.join("shaders")).unwrap();
    std::fs::write(bad_dir.join("shaders/gbuffers_terrain.vsh"), "void main(){BROKEN!!!}").unwrap();
    std::fs::write(bad_dir.join("shaders/gbuffers_terrain.fsh"), "void main(){BROKEN!!!}").unwrap();
    let bad_entry = shaderpack::ShaderPackEntry {
        name: "BadFuzz".to_string(),
        path: bad_dir,
        is_zip: false,
    };

    // Pre-build a sample player entity mesh for dynamic entity shadow + gbuffers_entities fuzzing
    let mut steve_v = Vec::new();
    let mut steve_i = Vec::new();
    valkyria_models::mobs::player::build_player_mesh(
        [8.0, 66.0, 12.0],
        &valkyria_models::mobs::player::PlayerAnimState::default(),
        &mut steve_v,
        &mut steve_i,
    );
    let steve_v_render: Vec<EntityVertex> = steve_v
        .iter()
        .map(|v| EntityVertex {
            pos: v.pos,
            uv: v.uv,
            normal: v.normal,
            color: v.color,
        })
        .collect();

    let pack_variants: [Option<shaderpack::CompiledShaderPack>; 7] = [
        None,
        Some(pack_vib_high),
        Some(pack_vib_low),
        Some(pack_vib_nether),
        Some(pack_vib_end),
        Some(pack_iris),
        Some(pack_minimal),
    ];
    let stone_uv = atlas.get("stone");
    let tnt_side = atlas.get("tnt_side");
    let tnt_top = atlas.get("tnt_top");
    let fuzz_dropped_uvs = vec![
        valkyria_models::item_entities::GpuDroppedBlockUvSet::from_block_item(
            1,
            &valkyria_models::held_item_3d::HeldBlockFaceUvs::all([
                stone_uv.u0,
                stone_uv.v0,
                stone_uv.u1,
                stone_uv.v1,
            ]),
        ),
        valkyria_models::item_entities::GpuDroppedBlockUvSet::from_block_item(
            46,
            &valkyria_models::held_item_3d::HeldBlockFaceUvs {
                top: [tnt_top.u0, tnt_top.v0, tnt_top.u1, tnt_top.v1],
                bottom: [tnt_top.u0, tnt_top.v0, tnt_top.u1, tnt_top.v1],
                north: [tnt_side.u0, tnt_side.v0, tnt_side.u1, tnt_side.v1],
                south: [tnt_side.u0, tnt_side.v0, tnt_side.u1, tnt_side.v1],
                east: [tnt_side.u0, tnt_side.v0, tnt_side.u1, tnt_side.v1],
                west: [tnt_side.u0, tnt_side.v0, tnt_side.u1, tnt_side.v1],
            },
        ),
    ];
    let sizes: [(u32, u32); 6] = [
        (321, 241),
        (480, 270),
        (640, 360),
        (961, 541),
        (1280, 720),
        (2560, 1440),
    ];

    let mut rng = Rng(0x8A54_AD3E_F022_1000);
    let mut active_pack_idx = 1usize;
    gpu.set_shader_pack(pack_variants[active_pack_idx].clone())
        .expect("mount initial fuzz shaderpack");

    let total_frames = 2000usize;
    let mut pack_switches = 0usize;
    let mut resizes = 0usize;
    let mut chunk_churn = 0usize;
    let mut secondary_frames = 0usize;
    let mut readback_checks = 0usize;
    let mut off_parity_checks = 0usize;
    let mut malformed_recoveries = 0usize;
    let mut gpu_box_frames = 0usize;
    let mut gpu_dropped_frames = 0usize;
    let t0 = std::time::Instant::now();
    let box_layers = [
        entity_box_layers::STEVE,
        entity_box_layers::ALEX,
        entity_box_layers::ARMOR_DIAMOND_1,
        entity_box_layers::ARMOR_DIAMOND_2,
        entity_box_layers::ZOMBIE,
        entity_box_layers::CREEPER,
    ];

    for frame_idx in 0..total_frames {
        // Switch packs randomly (plus occasional malformed pack error recovery test!)
        if frame_idx > 0 && frame_idx % 55 == 0 {
            if rng.bool(25) {
                assert!(
                    shaderpack::load_and_compile_shader_pack(&bad_entry, 0, Some(&cache_dir))
                        .is_err()
                );
                malformed_recoveries += 1;
            }
            active_pack_idx = rng.usize(pack_variants.len());
            gpu.set_shader_pack(pack_variants[active_pack_idx].clone())
                .expect("hot-swap fuzz shaderpack");
            pack_switches += 1;
        }
        // Random odd & 1440p resizes (testing half-res odd rounding & descriptor/FB cache reset!)
        if frame_idx > 0 && frame_idx % 83 == 0 {
            let (nw, nh) = sizes[rng.usize(sizes.len())];
            gpu.resize(winit::dpi::PhysicalSize::new(nw, nh));
            resizes += 1;
        }
        // Random chunk churn (stressing collect_shadow_terrain_draws cache invalidation!)
        if frame_idx > 0 && frame_idx % 37 == 0 {
            let ci = rng.usize(chunk_meshes.len());
            let (cp, ref mesh) = chunk_meshes[ci];
            if rng.bool(50) {
                gpu.remove_chunk(cp);
            } else {
                gpu.upload_chunk(cp, mesh);
            }
            chunk_churn += 1;
        }

        let use_sec = rng.bool(40);
        if use_sec {
            secondary_frames += 1;
        }
        gpu.vk_fast.as_mut().unwrap().test_force_secondary_offscreen = use_sec;

        let cam = Camera {
            pos: DVec3::new(
                rng.f32_range(2.0, 14.0) as f64,
                rng.f32_range(67.2, 74.0) as f64,
                rng.f32_range(2.0, 10.0) as f64,
            ),
            yaw: rng.f32_range(0.0, std::f32::consts::TAU),
            pitch: rng.f32_range(-0.65, 0.35),
            fov_deg: rng.f32_range(50.0, 105.0),
        };
        let lm = Some(LightmapParams::overworld_noon(0.5));
        let lm_uv = [0.5 / 16.0, 15.5 / 16.0];
        let mut extras = FrameExtras::default();
        if rng.bool(70) {
            extras.hud = Some(VanillaHudState::default());
        }
        if rng.bool(60) {
            extras.lit_entity_batches.push(LitEntityBatch {
                texture: EntityBatchTexture::Mob(MobTextureKey::Steve),
                verts: steve_v_render.clone(),
                indices: steve_i.clone(),
                block_light: 0,
                sky_light: 15,
                fullbright: false,
                unshaded: false,
                no_fog: false,
                translucent: false,
                overlay_color: [0.0; 4],
                additive: false,
                enchanted: false,
                cull_backface: false,
                destroy_stage: None,
            });
        }
        if rng.bool(55) {
            gpu_box_frames += 1;
            let count = 1 + rng.usize(12);
            for bi in 0..count {
                let layer = box_layers[rng.usize(box_layers.len())];
                let bx = 6.0 + (bi as f32) * 0.7;
                let bz = 9.0 + ((bi % 3) as f32) * 0.8;
                let hurt = if rng.bool(20) {
                    valkyria_models::pack_rgba8_unorm([1.0, 0.0, 0.0, 0.3])
                } else {
                    0
                };
                let meta_packed =
                    4u32 | (0u32 << 8) | (12u32 << 12) | (15u32 << 16) | ((layer & 0x0FFF) << 20);
                let inst = GpuEntityBoxInstance {
                    row0: [0.5, 0.0, 0.0, bx],
                    row1: [0.0, 0.75, 0.0, 66.0],
                    row2: [0.0, 0.0, 0.5, bz],
                    uv_pos_size: (0u32) | (0u32 << 8) | (8u32 << 16) | (8u32 << 24),
                    meta_packed,
                    color_rgba8: 0xFFFF_FFFF,
                    overlay_rgba8: hurt,
                };
                if rng.bool(15) {
                    extras.gpu_entity_translucent_boxes.push(inst);
                } else {
                    extras.gpu_entity_boxes.push(inst);
                }
            }
        }
        if rng.bool(45) {
            gpu_dropped_frames += 1;
            extras.gpu_dropped_block_uvs = fuzz_dropped_uvs.clone();
            let dcnt = 1 + rng.usize(48);
            for di in 0..dcnt {
                valkyria_models::item_entities::GpuDroppedBlockInstance::append_dropped_stack_packed(
                    [
                        5.0 + (di % 8) as f32 * 0.7,
                        66.15,
                        8.0 + (di / 8) as f32 * 0.7,
                    ],
                    frame_idx as f32,
                    0.0,
                    (di as f32) * 0.5,
                    1 + (di % 4) as u8,
                    (di & 1) as u16,
                    0xFFFF_FFFF,
                    0xFFFF_FFFF,
                    10,
                    15,
                    &mut extras.gpu_dropped_blocks,
                );
            }
        }
        if rng.bool(45) {
            extras.selected_block = Some(valkyria_core::BlockPos::new(8, 65, 12));
        }
        if rng.bool(35) {
            extras.debug_line_verts = vec![
                LineVertex { pos: [7.5, 65.0, 11.5], color: [1.0, 1.0, 1.0, 1.0] },
                LineVertex { pos: [8.5, 68.0, 12.5], color: [1.0, 1.0, 1.0, 1.0] },
            ];
        }
        if rng.bool(40) {
            extras.particle_verts = vec![
                ParticleVertex { pos: [8.0, 67.5, 11.0], uv: [0.0, 0.0], color: [1.0, 1.0, 1.0, 0.85] },
                ParticleVertex { pos: [8.4, 67.5, 11.0], uv: [0.0625, 0.0], color: [1.0, 1.0, 1.0, 0.85] },
                ParticleVertex { pos: [8.4, 67.9, 11.0], uv: [0.0625, 0.0625], color: [1.0, 1.0, 1.0, 0.85] },
            ];
            extras.particle_indices = vec![0, 1, 2];
        }
        if rng.bool(25) {
            extras.weather_verts = vec![
                ParticleVertex { pos: [7.0, 66.0, 10.0], uv: [0.0, 0.0], color: [0.8, 0.85, 1.0, 0.7] },
                ParticleVertex { pos: [7.5, 66.0, 10.0], uv: [0.25, 0.0], color: [0.8, 0.85, 1.0, 0.7] },
                ParticleVertex { pos: [7.5, 70.0, 10.0], uv: [0.25, 1.0], color: [0.8, 0.85, 1.0, 0.7] },
            ];
            extras.weather_indices = vec![0, 1, 2];
        }

        if active_pack_idx != 0 {
            let wt = rng.usize(24_000) as i32;
            let sa = rng.f32_range(0.0, 1.0);
            extras.shader_state = Some(shaderpack::vk_pipeline::ShaderFrameState {
                world_time: wt,
                sun_angle: sa,
                rain_strength: if rng.bool(25) { rng.f32_range(0.2, 1.0) } else { 0.0 },
                wetness: rng.f32_range(0.0, 1.0),
                is_eye_in_water: if rng.bool(15) { 1 } else { 0 },
                night_vision: if rng.bool(10) { 1.0 } else { 0.0 },
                held_item_id: if rng.bool(35) { 50 } else { 0 },
                held_block_light: if rng.bool(35) { 14 } else { 0 },
                frame_time_counter: (frame_idx as f32) * 0.016,
                ..shaderpack::vk_pipeline::ShaderFrameState::default()
            });
        }

        if frame_idx % 50 == 0 {
            let (_, rgba) = gpu
                .render_to_rgba_vk_fast(&cam, &extras, &atlas, lm, lm_uv, &[])
                .expect("fuzz8a readback");
            let expected = (gpu.config.width * gpu.config.height * 4) as usize;
            assert_eq!(rgba.len(), expected);
            readback_checks += 1;
            if active_pack_idx == 0 {
                // Shaders: OFF MUST remain 100% bit-exact vs wgpu after all shaderpack swaps!
                let (_, wgpu_rgba) = gpu
                    .render_to_rgba(&cam, &extras, &atlas, lm, lm_uv, &[])
                    .expect("fuzz8a wgpu parity");
                let diff = compare_frames(&wgpu_rgba, &rgba);
                off_parity_checks += 1;
                assert!(
                    diff.mse == 0.0 && diff.max_abs_diff == 0,
                    "FUZZ_8A Shaders:OFF parity failure at frame {frame_idx}: mse={} max={}",
                    diff.mse,
                    diff.max_abs_diff
                );
            }
        } else {
            let _ = gpu.render_offscreen_vk_fast(&cam, &extras, &atlas, lm, lm_uv, &[]);
        }
    }

    // Final check: force Shaders: OFF and assert bit-exact vanilla parity!
    gpu.vk_fast.as_mut().unwrap().test_force_secondary_offscreen = false;
    gpu.resize(winit::dpi::PhysicalSize::new(640, 360));
    gpu.set_shader_pack(None).expect("final disable shaders");
    let cam_fin = Camera {
        pos: DVec3::new(8.0, 68.0, 4.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.2,
        fov_deg: 70.0,
    };
    let ex_fin = FrameExtras::default();
    let lm_fin = Some(LightmapParams::overworld_noon(0.5));
    let (_, w_fin) = gpu
        .render_to_rgba(&cam_fin, &ex_fin, &atlas, lm_fin, [0.5 / 16.0, 15.5 / 16.0], &[])
        .expect("final wgpu");
    let (_, v_fin) = gpu
        .render_to_rgba_vk_fast(&cam_fin, &ex_fin, &atlas, lm_fin, [0.5 / 16.0, 15.5 / 16.0], &[])
        .expect("final vk_fast");
    let fin_diff = compare_frames(&w_fin, &v_fin);
    assert!(
        fin_diff.mse == 0.0 && fin_diff.max_abs_diff == 0,
        "FUZZ_8A final OFF parity failed: mse={} max={}",
        fin_diff.mse,
        fin_diff.max_abs_diff
    );
    off_parity_checks += 1;
    if let Some(ref vk) = gpu.vk_fast {
        vk.wait_idle();
    }
    let elapsed = t0.elapsed();
    eprintln!(
        "FUZZ_8A_PASS: {} shaderpack frames in {:.2}s ({:.0} FPS) | pack_switches={} | resizes={} | chunk_churn={} | gpu_box_frames={} | gpu_dropped_frames={} | secondary_frames={} | readbacks={} | off_0_mse_checks={} | malformed_recoveries={}",
        total_frames,
        elapsed.as_secs_f64(),
        (total_frames as f64) / elapsed.as_secs_f64(),
        pack_switches,
        resizes,
        chunk_churn,
        gpu_box_frames,
        gpu_dropped_frames,
        secondary_frames,
        readback_checks,
        off_parity_checks,
        malformed_recoveries
    );
    let _ = std::fs::remove_dir_all(&tmp);
}
