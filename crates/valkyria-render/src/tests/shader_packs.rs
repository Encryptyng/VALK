use super::*;

#[test]
fn gpu_headless_optifine_shaderpack_multipass_and_vanilla_zero_regression() {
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
    let (w, h) = (640u32, 360u32);
    let mut gpu = GpuState::new_offscreen(w, h, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    gpu.fixed_elapsed_ms = Some(15_000);

    // Build a rich 2x2 chunk showcase world: grass plain, cobblestone tower (shadow caster),
    // oak tree (waving leaves), tall grass & flowers, still water pool, glowing glowstone/torch!
    let mut world = ClientWorld::new();
    for cz in 0..=1 {
        for cx in 0..=1 {
            let mut col = valkyria_world::ChunkColumn::new(ChunkPos::new(cx, cz));
            for z in 0..16 {
                for x in 0..16 {
                    let wx = cx * 16 + x as i32;
                    let wz = cz * 16 + z as i32;
                    col.set_block(x, 60, z, 1 << 4);
                    col.set_block(x, 61, z, 1 << 4);
                    col.set_block(x, 62, z, 3 << 4); // Dirt
                    if (10..=20).contains(&wx) && (12..=20).contains(&wz) {
                        col.set_block(x, 62, z, 12 << 4); // Sand floor under water
                        col.set_block(x, 63, z, 9 << 4); // Still Water (translucent)
                    } else {
                        col.set_block(x, 63, z, 2 << 4); // Grass (solid)
                    }
                }
            }
            // Cobblestone tower + glowstone lantern at (8..=10, 64..=72, 16..=18) to cast crisp shadows
            if cx == 0 && cz == 1 {
                for y in 64..=72 {
                    for z in 0..=2 {
                        for x in 8..=10 {
                            col.set_block(x, y, z, 4 << 4); // Cobblestone
                        }
                    }
                }
                col.set_block(9, 73, 1, 89 << 4); // Glowstone beacon on top
            }
            // Oak tree at (22, 64..=70, 15) with waving leaves + foliage
            if cx == 1 && cz == 0 {
                for y in 64..=68 {
                    col.set_block(6, y, 15, 17 << 4); // Oak log
                }
                for dy in 67..=70 {
                    let r: i32 = if dy == 70 { 1 } else { 2 };
                    for dz in -r..=0 {
                        for dx in -r..=r {
                            let lx = (6 + dx) as usize;
                            let lz = (15 + dz) as usize;
                            if lx < 16 && lz < 16 && !(dx == 0 && dz == 0 && dy <= 68) {
                                col.set_block(lx, dy, lz, 18 << 4); // Oak leaves
                            }
                        }
                    }
                }
            }
            // Tall grass & flowers in foreground
            if cx == 0 && cz == 0 {
                for &(gx, gz) in &[(12, 9), (14, 10), (15, 8), (11, 11), (13, 11)] {
                    col.set_block(gx, 64, gz, (31 << 4) | 1);
                }
                col.set_block(10, 64, 10, 38 << 4); // Poppy
                col.set_block(14, 64, 9, 37 << 4); // Dandelion
                col.set_block(9, 64, 11, 89 << 4); // Glowstone
            }
            world.chunks.insert(ChunkPos::new(cx, cz), col);
        }
    }
    for cz in 0..=1 {
        for cx in 0..=1 {
            let cp = ChunkPos::new(cx, cz);
            let mesh = mesh_chunk(&world, cp, &atlas);
            gpu.upload_chunk(cp, &mesh);
        }
    }

    let cam = Camera {
        pos: DVec3::new(15.5, 67.4, 5.2),
        yaw: std::f32::consts::FRAC_PI_2, // Look +Z toward water, tower, tree, and horizon!
        pitch: -0.14,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];
    let mut extras = FrameExtras::default();
    extras.hud = Some(VanillaHudState::default());

    // 1) Baseline: Shaders OFF -> exact 1:1 parity between wgpu and VkFast
    let (_, vanilla_wgpu) = gpu
        .render_to_rgba(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("vanilla wgpu");
    let (_, vanilla_vk) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("vanilla vk_fast");
    let off_diff = compare_frames(&vanilla_wgpu, &vanilla_vk);
    assert!(
        off_diff.mse < 0.01 && off_diff.max_abs_diff == 0,
        "Shaders: OFF baseline diverged! mse={} max={}",
        off_diff.mse,
        off_diff.max_abs_diff
    );

    // 2) Generate & compile reference OptiFine .zip shaderpack and load live on RTX 5080!
    let tmp_dir = std::env::temp_dir().join("valkyria_gpu_shaderpack_test");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let _zip_path = shaderpack::reference_pack::ensure_builtin_reference_shaderpack(&tmp_dir)
        .expect("create reference zip");
    let packs = shaderpack::discover_shader_packs(&[tmp_dir.clone()]);
    assert!(!packs.is_empty(), "reference shaderpack zip should be discovered");
    let cache_dir = tmp_dir.join("cache");
    let compiled =
        shaderpack::load_and_compile_shader_pack(&packs[0], 0, Some(cache_dir.as_path()))
            .expect("compile reference shaderpack");
    assert!(compiled.report.compiled_programs >= 10);
    let mut unsupported = compiled.clone();
    unsupported.entry.name = "unsupported".into();
    unsupported.config.unified_opaque_dbs.resize(1024, 0);
    gpu.set_shader_pack(Some(compiled))
        .expect("install shaderpack on VkFast");
    assert!(gpu.has_shader_pack());
    // Reject a switch at the hardware capability check and render the old
    // runtime below to verify its pipelines and descriptors are still usable.
    let error = gpu.set_shader_pack(Some(unsupported)).unwrap_err();
    assert!(error.contains("color attachments"), "{error}");
    assert_eq!(gpu.active_shader_pack_name(), Some(packs[0].name.as_str()));

    let make_state = |world_time: i32, sun_angle: f32, sky: [f32; 3], fog: [f32; 3], rain: f32, t: f32| {
        shaderpack::vk_pipeline::ShaderFrameState {
            menu_moon: None,
            camera_pos: [cam.pos.x as f32, cam.pos.y as f32, cam.pos.z as f32],
            camera_yaw_rad: cam.yaw,
            camera_pitch_rad: cam.pitch,
            view_fx: Mat4::IDENTITY,
            fov_deg: cam.fov_deg,
            near: 0.05,
            far: 512.0,
            world_time,
            world_day: 1,
            moon_phase: 0,
            frame_time: 1.0 / 60.0,
            frame_time_counter: t,
            sun_angle,
            rain_strength: rain,
            wetness: rain * 0.8,
            sky_color: sky,
            fog_color: fog,
            fog_start: 160.0,
            fog_end: 256.0,
            fog_density: 0.0,
            eye_brightness: [0, 240],
            held_item_id: 0,
            held_block_light: 0,
            is_eye_in_water: 0,
            night_vision: 0.0,
            blindness: 0.0,
            screen_brightness: 0.5,
            hide_gui: 0,
            atlas_size: [atlas.width as f32, atlas.height as f32],
            partial_ticks: 0.0,
        }
    };

    // Morning / Afternoon Day (sun 38 deg up on the right, throwing crisp diagonal shadows across grass & water!)
    extras.shader_state = Some(make_state(
        3200,
        0.39,
        [0.47, 0.66, 1.0],
        [0.75, 0.85, 1.0],
        0.0,
        2.5,
    ));
    let (_, shader_day) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("shaderpack day");

    // Verify Secondary Command Buffer path (identical to live windowed async present!) matches 1:1!
    gpu.vk_fast.as_mut().unwrap().test_force_secondary_offscreen = true;
    let (_, shader_day_sec) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("shaderpack day secondary");
    gpu.vk_fast.as_mut().unwrap().test_force_secondary_offscreen = false;
    let sec_diff = compare_frames(&shader_day, &shader_day_sec);
    assert!(
        sec_diff.mse < 0.05,
        "Shaderpack secondary cmdbuf diverged from primary! mse={} max={}",
        sec_diff.mse,
        sec_diff.max_abs_diff
    );

    // Sunset (golden hour — sun 14 deg above horizon casting long warm shadows!)
    extras.shader_state = Some(make_state(
        12_200,
        0.46,
        [0.52, 0.36, 0.28],
        [0.88, 0.52, 0.32],
        0.0,
        3.5,
    ));
    let (_, shader_sunset) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("shaderpack sunset");

    // Night (moonlit)
    extras.shader_state = Some(make_state(
        18_000,
        0.75,
        [0.03, 0.05, 0.12],
        [0.04, 0.06, 0.14],
        0.0,
        4.5,
    ));
    let (_, shader_night) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("shaderpack night");

    // Rainy afternoon + odd dynamic resize 641x361 -> back to 640x360!
    gpu.resize(winit::dpi::PhysicalSize::new(641, 361));
    extras.shader_state = Some(make_state(
        8_000,
        0.32,
        [0.36, 0.42, 0.50],
        [0.45, 0.49, 0.54],
        0.9,
        5.5,
    ));
    let (_, shader_rain_odd) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("shaderpack odd resize 641x361");
    assert_eq!(shader_rain_odd.len(), (641 * 361 * 4) as usize);
    gpu.resize(winit::dpi::PhysicalSize::new(w, h));

    // Analyze invariants: verify right-side-up sky (top rows brighter & bluer than ground in day),
    // rich non-black shading, distinct from vanilla, and day != sunset != night!
    let inv_day = headless::analyze_frame_invariants(&shader_day, w, h);
    let inv_sunset = headless::analyze_frame_invariants(&shader_sunset, w, h);
    let inv_night = headless::analyze_frame_invariants(&shader_night, w, h);
    let diff_vanilla_vs_day = compare_frames(&vanilla_vk, &shader_day);
    let diff_day_vs_sunset = compare_frames(&shader_day, &shader_sunset);
    let diff_day_vs_night = compare_frames(&shader_day, &shader_night);

    let mean_band_rgb = |rgba: &[u8], y0: u32, y1: u32| -> [f32; 3] {
        let mut s = [0.0f64; 3];
        let mut n = 0.0f64;
        for y in y0..y1 {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                s[0] += rgba[i] as f64;
                s[1] += rgba[i + 1] as f64;
                s[2] += rgba[i + 2] as f64;
                n += 1.0;
            }
        }
        [(s[0] / n) as f32, (s[1] / n) as f32, (s[2] / n) as f32]
    };
    let top_day = mean_band_rgb(&shader_day, 0, h / 6);
    let bot_day = mean_band_rgb(&shader_day, h * 2 / 3, h * 5 / 6);

    eprintln!(
        "SHADERPACK_GPU_VERIFY: day_mean={:?} stddev={:.1} black={:.3} top_sky={:?} bot_ground={:?} \
         sunset_mean={:?} night_mean={:?} mse(van_vs_day)={:.1} mse(day_vs_sun)={:.1} mse(day_vs_night)={:.1} sec_mse={:.4}",
        inv_day.mean_rgb,
        inv_day.luminance_stddev,
        inv_day.black_pixel_ratio,
        top_day,
        bot_day,
        inv_sunset.mean_rgb,
        inv_night.mean_rgb,
        diff_vanilla_vs_day.mse,
        diff_day_vs_sunset.mse,
        diff_day_vs_night.mse,
        sec_diff.mse
    );

    if let Ok(out_path) = std::env::var("VALKYRIA_DUMP_SHADER_SHEET") {
        let tiles = [
            headless::ContactSheetTile {
                label: "Vanilla OFF (VkFast 1:1)",
                width: w,
                height: h,
                rgba: &vanilla_vk,
            },
            headless::ContactSheetTile {
                label: "OptiFine Vibrant - Day (Noon)",
                width: w,
                height: h,
                rgba: &shader_day,
            },
            headless::ContactSheetTile {
                label: "OptiFine Vibrant - Sunset",
                width: w,
                height: h,
                rgba: &shader_sunset,
            },
            headless::ContactSheetTile {
                label: "OptiFine Vibrant - Night",
                width: w,
                height: h,
                rgba: &shader_night,
            },
        ];
        headless::stitch_contact_sheet_png(&tiles, 2, std::path::Path::new(&out_path))
            .expect("write shader contact sheet");
    }

    assert!(
        inv_day.black_pixel_ratio < 0.25 && inv_day.luminance_stddev > 12.0,
        "Shaderpack day frame looks blank/black! {:?}",
        inv_day
    );
    assert!(
        top_day[2] > top_day[0] && top_day[2] > 90.0,
        "Top sky band in Day frame should be bright blue (right-side-up)! top={:?} bot={:?}",
        top_day,
        bot_day
    );
    assert!(
        diff_vanilla_vs_day.mse > 20.0,
        "Shaderpack Day render did not visually transform scene vs vanilla! mse={}",
        diff_vanilla_vs_day.mse
    );
    assert!(
        diff_day_vs_sunset.mse > 15.0 && diff_day_vs_night.mse > 50.0,
        "Time-of-day shader lighting did not respond! sunset={} night={}",
        diff_day_vs_sunset.mse,
        diff_day_vs_night.mse
    );

    // 3) Disable shaders -> MUST immediately return to exact 1:1 vanilla parity (mse = 0.000000)!
    gpu.set_shader_pack(None).expect("disable shaderpack");
    assert!(!gpu.has_shader_pack());
    extras.shader_state = None;
    let (_, vanilla_vk_after) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("vanilla vk_fast after disable");
    let after_diff = compare_frames(&vanilla_wgpu, &vanilla_vk_after);
    eprintln!(
        "SHADERPACK_OFF_ZERO_REGRESSION: mse={:.6} max_abs_diff={}",
        after_diff.mse, after_diff.max_abs_diff
    );
    assert!(
        after_diff.mse < 0.01 && after_diff.max_abs_diff == 0,
        "Disabling shaderpack did not restore 1:1 vanilla parity! mse={} max={}",
        after_diff.mse,
        after_diff.max_abs_diff
    );
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn gpu_optifine_vibrant_worlds_and_weather_fx_visual_proof() {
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
    let (w, h) = (640u32, 360u32);
    let mut gpu = GpuState::new_offscreen(w, h, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    gpu.fixed_elapsed_ms = Some(15_000);
    // Open-air scenic showcase: sunlit grass plain, stone tower, oak tree, water pool, glowstone!
    let mut world = valkyria_world::ClientWorld::new();
    for cz in 0..=1 {
        for cx in 0..=1 {
            let mut col = valkyria_world::ChunkColumn::new(ChunkPos::new(cx, cz));
            for z in 0..16 {
                for x in 0..16 {
                    for y in 58..63 {
                        col.set_block(x, y, z, 1 << 4);
                    }
                    col.set_block(x, 63, z, 2 << 4);
                }
            }
            if cx == 0 && cz == 1 {
                for z in 1..6 {
                    for x in 10..16 {
                        col.set_block(x, 63, z, 9 << 4);
                        col.set_block(x, 62, z, 12 << 4);
                    }
                }
                for y in 64..74 {
                    for dx in 0..3 {
                        for dz in 0..3 {
                            if dx == 1 && dz == 1 && y < 73 {
                                continue;
                            }
                            col.set_block(12 + dx, y, 7 + dz, 4 << 4);
                        }
                    }
                }
                col.set_block(13, 66, 6, 89 << 4); // Glowstone lantern
            }
            if cx == 1 && cz == 1 {
                for y in 64..69 {
                    col.set_block(4, y, 4, 17 << 4);
                }
                for dy in 0..3 {
                    let r: i32 = if dy == 2 { 1 } else { 2 };
                    for dz in -r..=r {
                        for dx in -r..=r {
                            col.set_block((4 + dx) as usize, 69 + dy, (4 + dz) as usize, 18 << 4);
                        }
                    }
                }
            }
            if cx == 0 && cz == 0 {
                col.set_block(10, 64, 10, 38 << 4);
                col.set_block(14, 64, 9, 37 << 4);
                col.set_block(9, 64, 11, 89 << 4);
            }
            world.chunks.insert(ChunkPos::new(cx, cz), col);
        }
    }
    for cz in 0..=1 {
        for cx in 0..=1 {
            let cp = ChunkPos::new(cx, cz);
            let mesh = mesh_chunk(&world, cp, &atlas);
            gpu.upload_chunk(cp, &mesh);
        }
    }

    let cam = Camera {
        pos: DVec3::new(15.5, 67.4, 5.2),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.14,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];
    let mut extras = FrameExtras::default();

    let tmp = std::env::temp_dir().join(format!(
        "valkyria_vibrant_worlds_fx_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let zip_path = shaderpack::reference_pack::ensure_builtin_reference_shaderpack(&tmp)
        .expect("create vibrant zip");
    let entry = shaderpack::ShaderPackEntry {
        name: shaderpack::reference_pack::REFERENCE_PACK_FILENAME.to_string(),
        path: zip_path,
        is_zip: true,
    };
    let cache_dir = tmp.join("cache");

    // Compile Overworld (0), Nether (-1), and The End (1) dimensions from ValkyriaOptiFine_Vibrant.zip!
    let pack_ow = shaderpack::load_and_compile_shader_pack(&entry, 0, Some(&cache_dir))
        .expect("compile vibrant Overworld");
    let pack_nether = shaderpack::load_and_compile_shader_pack(&entry, -1, Some(&cache_dir))
        .expect("compile vibrant Nether");
    let pack_end = shaderpack::load_and_compile_shader_pack(&entry, 1, Some(&cache_dir))
        .expect("compile vibrant End");
    assert!(pack_ow.report.warnings.is_empty());
    assert!(pack_nether.report.warnings.is_empty());
    assert!(pack_end.report.warnings.is_empty());

    let base_state = || shaderpack::vk_pipeline::ShaderFrameState {
        menu_moon: None,
        camera_pos: [cam.pos.x as f32, cam.pos.y as f32, cam.pos.z as f32],
        camera_yaw_rad: cam.yaw,
        camera_pitch_rad: cam.pitch,
        view_fx: Mat4::IDENTITY,
        fov_deg: cam.fov_deg,
        near: 0.05,
        far: 512.0,
        world_time: 3200,
        world_day: 1,
        moon_phase: 0,
        frame_time: 1.0 / 60.0,
        frame_time_counter: 4.2,
        sun_angle: 0.39,
        rain_strength: 0.0,
        wetness: 0.0,
        sky_color: [0.47, 0.66, 1.0],
        fog_color: [0.75, 0.85, 1.0],
        fog_start: 160.0,
        fog_end: 256.0,
        fog_density: 0.0,
        eye_brightness: [0, 240],
        held_item_id: 0,
        held_block_light: 0,
        is_eye_in_water: 0,
        night_vision: 0.0,
        blindness: 0.0,
        screen_brightness: 0.5,
        hide_gui: 0,
        atlas_size: [atlas.width as f32, atlas.height as f32],
        partial_ticks: 0.0,
    };

    // 1) Overworld Dry Noon (reference) vs Rain Wetness Sheen vs Underwater Caustics
    gpu.set_shader_pack(Some(pack_ow))
        .expect("mount Overworld pack");
    extras.shader_state = Some(base_state());
    let (_, dry_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render dry noon");

    let mut st_rain = base_state();
    st_rain.rain_strength = 1.0;
    st_rain.wetness = 1.0;
    st_rain.sky_color = [0.28, 0.34, 0.42];
    st_rain.fog_color = [0.35, 0.40, 0.48];
    extras.shader_state = Some(st_rain);
    let (_, rain_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render rain wetness");

    let mut st_water = base_state();
    st_water.is_eye_in_water = 1;
    st_water.fog_color = [0.05, 0.22, 0.42];
    extras.shader_state = Some(st_water);
    let (_, water_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render underwater caustics");

    // 2) The Nether (`world-1/deferred.fsh`)
    gpu.set_shader_pack(Some(pack_nether))
        .expect("mount Nether pack");
    let mut st_nether = base_state();
    st_nether.sky_color = [0.22, 0.03, 0.02];
    st_nether.fog_color = [0.24, 0.04, 0.03];
    extras.shader_state = Some(st_nether);
    let (_, nether_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Nether");

    // 3) The End (`world1/deferred.fsh`)
    gpu.set_shader_pack(Some(pack_end))
        .expect("mount End pack");
    let mut st_end = base_state();
    st_end.sky_color = [0.06, 0.04, 0.12];
    st_end.fog_color = [0.08, 0.05, 0.16];
    extras.shader_state = Some(st_end);
    let (_, end_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render End");

    let inv_rain = headless::analyze_frame_invariants(&rain_rgba, w, h);
    let inv_water = headless::analyze_frame_invariants(&water_rgba, w, h);
    let inv_nether = headless::analyze_frame_invariants(&nether_rgba, w, h);
    let inv_end = headless::analyze_frame_invariants(&end_rgba, w, h);
    let diff_dry_rain = compare_frames(&dry_rgba, &rain_rgba);
    let diff_dry_water = compare_frames(&dry_rgba, &water_rgba);
    let diff_nether_end = compare_frames(&nether_rgba, &end_rgba);

    eprintln!(
        "VIBRANT_WORLDS_FX: rain={:?} water={:?} nether={:?} end={:?} mse(dry/rain)={:.1} mse(dry/water)={:.1} mse(nether/end)={:.1}",
        inv_rain.mean_rgb,
        inv_water.mean_rgb,
        inv_nether.mean_rgb,
        inv_end.mean_rgb,
        diff_dry_rain.mse,
        diff_dry_water.mse,
        diff_nether_end.mse
    );

    if let Ok(out_path) = std::env::var("VALKYRIA_DUMP_WORLDS_FX_SHEET") {
        let tiles = [
            headless::ContactSheetTile {
                label: "Overworld - Rain & Wetness Sheen",
                width: w,
                height: h,
                rgba: &rain_rgba,
            },
            headless::ContactSheetTile {
                label: "Underwater - Caustics & Absorption",
                width: w,
                height: h,
                rgba: &water_rgba,
            },
            headless::ContactSheetTile {
                label: "The Nether (world-1) - Volcanic Haze",
                width: w,
                height: h,
                rgba: &nether_rgba,
            },
            headless::ContactSheetTile {
                label: "The End (world1) - Cosmic Void",
                width: w,
                height: h,
                rgba: &end_rgba,
            },
        ];
        headless::stitch_contact_sheet_png(&tiles, 2, std::path::Path::new(&out_path))
            .expect("write worlds/fx contact sheet");
    }

    assert!(diff_dry_rain.mse > 25.0, "Rain wetness did not transform scene!");
    assert!(
        diff_dry_water.mse > 50.0 && inv_water.mean_rgb[2] > inv_water.mean_rgb[0],
        "Underwater caustics should be teal/blue-shifted! mean={:?}",
        inv_water.mean_rgb
    );
    assert!(
        inv_nether.mean_rgb[0] > inv_nether.mean_rgb[2] + 25.0,
        "Nether should be warm crimson! mean={:?}",
        inv_nether.mean_rgb
    );
    assert!(
        inv_end.mean_rgb[2] > inv_end.mean_rgb[1],
        "End should be cosmic violet/blue! mean={:?}",
        inv_end.mean_rgb
    );
    assert!(diff_nether_end.mse > 40.0);

    let _ = std::fs::remove_dir_all(&tmp);
}
