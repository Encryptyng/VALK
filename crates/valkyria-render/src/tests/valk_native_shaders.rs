use super::*;

fn build_valk_showcase_world(radius: i32) -> ClientWorld {
    let mut world = ClientWorld::new();
    for cz in -radius..=radius {
        for cx in -radius..=radius {
            let mut col = ChunkColumn::new(ChunkPos::new(cx, cz));
            for z in 0..16 {
                for x in 0..16 {
                    let wx = cx * 16 + x as i32;
                    let wz = cz * 16 + z as i32;
                    // Gentle rolling terrain with a stepped crystal-clear water pond + sandy beach + rocky hill!
                    let dx = (wx - 8) as f32;
                    let dz = (wz - 14) as f32;
                    let pond_d = (dx * dx + dz * dz).sqrt();
                    let hill = ((wx as f32 * 0.08).sin() * (wz as f32 * 0.07).cos() * 4.0) as i32;
                    let cliff = if wx >= 18 && wz >= 14 {
                        ((wx - 17).min(9) + (wz - 13).min(7)) / 2
                    } else {
                        0
                    };
                    let surf_y = if pond_d < 8.5 {
                        if pond_d < 4.5 {
                            59
                        } else if pond_d < 6.8 {
                            61
                        } else {
                            62
                        }
                    } else {
                        (63 + hill + cliff).clamp(63, 76)
                    };

                    for y in 56..=surf_y {
                        let bid = if y < surf_y - 2 {
                            1u16 // stone
                        } else if pond_d < 9.5 && y == surf_y {
                            12u16 // sand seabed & beach!
                        } else if y == surf_y {
                            2u16 // grass
                        } else {
                            3u16 // dirt
                        };
                        col.set_block(x, y as usize, z, bid << 4);
                    }
                    // Fill water pond up to Y = 63!
                    if surf_y < 63 {
                        for y in (surf_y + 1)..=63 {
                            col.set_block(x, y as usize, z, 9 << 4);
                        }
                    }

                    // Expose glowing diamond, gold, emerald & redstone ores on the rocky cliff face!
                    if wx == 19 && wz >= 15 && wz <= 22 && surf_y >= 68 {
                        col.set_block(x, 65, z, 56 << 4); // diamond ore
                        col.set_block(x, 66, z, 14 << 4); // gold ore
                        col.set_block(x, 67, z, 129 << 4); // emerald ore
                        col.set_block(x, 68, z, 73 << 4); // redstone ore
                    }
                }
            }

            // Scenic Oak Cottage with cobblestone base, oak planks, glass windows, and glowing torches!
            if cx == 0 && cz == 1 {
                for z in 4..=10 {
                    for x in 1..=7 {
                        let wall = x == 1 || x == 7 || z == 4 || z == 10;
                        col.set_block(x, 64, z, 4 << 4); // cobble floor
                        for y in 65..=68 {
                            if wall {
                                let is_win = y == 66 && ((x == 4 && (z == 4 || z == 10)) || (z == 7 && (x == 1 || x == 7)));
                                let is_door = z == 4 && x == 4 && (y == 65 || y == 66);
                                if is_door {
                                    col.set_block(x, y, z, 0);
                                } else if is_win {
                                    col.set_block(x, y, z, 20 << 4); // glass
                                } else if y == 65 {
                                    col.set_block(x, y, z, 4 << 4); // cobble
                                } else {
                                    col.set_block(x, y, z, 5 << 4); // oak planks
                                }
                            } else {
                                col.set_block(x, y, z, 0);
                            }
                        }
                        // Pitched wooden roof
                        col.set_block(x, 69, z, 17 << 4);
                        if (2..=6).contains(&x) && (5..=9).contains(&z) {
                            col.set_block(x, 70, z, 5 << 4);
                        }
                    }
                }
                // Warm torches inside & flanking cottage door + glowstone lantern!
                col.set_block(3, 66, 3, (50 << 4) | 5);
                col.set_block(5, 66, 3, (50 << 4) | 5);
                col.set_block(4, 67, 7, (50 << 4) | 5);
                col.set_block(2, 65, 9, 89 << 4); // glowstone
                // Propagate warm block light around torches & glowstone for authentic indoor radiance!
                for z in 0..16usize {
                    for x in 0..16usize {
                        for y in 63..=71usize {
                            let d1 = (x as i32 - 3).abs() + (y as i32 - 66).abs() + (z as i32 - 3).abs();
                            let d2 = (x as i32 - 5).abs() + (y as i32 - 66).abs() + (z as i32 - 3).abs();
                            let d3 = (x as i32 - 4).abs() + (y as i32 - 67).abs() + (z as i32 - 7).abs();
                            let d4 = (x as i32 - 2).abs() + (y as i32 - 65).abs() + (z as i32 - 9).abs();
                            let bl = (14 - d1.min(d2).min(d3).min(d4)).clamp(0, 15) as u8;
                            let inside = (2..=6).contains(&x) && (5..=9).contains(&z) && (65..=68).contains(&y);
                            if bl > 0 || inside {
                                let sec = col.sections[y >> 4].get_or_insert_with(ChunkSection::new_empty);
                                if bl > 0 {
                                    sec.set_block_light(x, y & 15, z, bl);
                                }
                                if inside {
                                    sec.set_sky_light(x, y & 15, z, 2);
                                }
                            }
                        }
                    }
                }
            }

            // Oak trees + wildflowers + tall grass scattered around meadow!
            if (cx == -1 && cz == 1) || (cx == 1 && cz == 0) || (cx == 1 && cz == 1) {
                let tx = 8usize;
                let tz = 8usize;
                let base_y = 65usize;
                for y in base_y..=(base_y + 5) {
                    col.set_block(tx, y, tz, 17 << 4);
                }
                for dy in (base_y + 3)..=(base_y + 6) {
                    let r: i32 = if dy >= base_y + 6 { 1 } else { 2 };
                    for dz in -r..=r {
                        for dx in -r..=r {
                            let lx = (tx as i32 + dx) as usize;
                            let lz = (tz as i32 + dz) as usize;
                            if lx < 16 && lz < 16 && !(dx == 0 && dz == 0 && dy <= base_y + 5) {
                                col.set_block(lx, dy, lz, 18 << 4);
                            }
                        }
                    }
                }
            }
            if cx == 0 && cz == 0 {
                for &(gx, gz, b) in &[
                    (5usize, 10usize, (31u16 << 4) | 1),
                    (7, 9, (31 << 4) | 1),
                    (9, 11, (31 << 4) | 1),
                    (12, 8, (31 << 4) | 1),
                    (13, 10, 38 << 4),
                    (6, 12, 37 << 4),
                    (11, 6, 38 << 4),
                    (14, 7, 37 << 4),
                ] {
                    if col.get_block(gx, 63, gz) == (2 << 4) {
                        col.set_block(gx, 64, gz, b);
                    }
                }
            }

            world.chunks.insert(ChunkPos::new(cx, cz), col);
        }
    }
    world
}

#[test]
fn valk_native_shaders_config_presets_and_spv_compile() {
    let entry = valk_shaders::valk_native_shader_entry();
    assert!(valk_shaders::is_valk_native_pack_name(&entry.name));

    let (opts, profs, ov) = shaderpack::load_pack_options(&entry).expect("load valk options");
    assert!(opts.len() >= 12);
    assert_eq!(profs.len(), 3);
    assert_eq!(profs[0].name, "PERFORMANCE");
    assert_eq!(profs[1].name, "HIGH");
    assert_eq!(profs[2].name, "ULTRA");
    let _ = ov;

    for dim in [0i8, -1, 1] {
        let compiled =
            shaderpack::compile_shader_pack_with_overrides(&entry, dim, None, HashMap::new())
                .expect("compile Native Valk shaderpack");
        assert!(compiled.native_valk.is_some());
        assert!(compiled.report.warnings.is_empty());
        assert_eq!(compiled.dimension, dim);
    }
}

#[test]
fn gpu_valk_native_shaders_visual_audit() {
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
    let w = 1280u32;
    let h = 720u32;
    let mut gpu = GpuState::new_offscreen(w, h, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }

    let world = build_valk_showcase_world(2);
    for (&cp, _) in &world.chunks {
        let mesh = mesh_chunk(&world, cp, &atlas);
        gpu.upload_chunk(cp, &mesh);
    }

    // Hero camera overlooking meadow, crystal water pond, oak cottage, trees, cliff ores, and sky!
    let cam = Camera {
        pos: DVec3::new(9.5, 68.2, 2.5),
        yaw: std::f32::consts::FRAC_PI_2 - 0.10,
        pitch: -0.14,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];

    // Baseline Vanilla OFF screenshot before enabling Valk Native Shaders
    let (_, vanilla_before) = gpu
        .render_to_rgba_vk_fast(&cam, &FrameExtras::default(), &atlas, noon, lm_uv, &[])
        .expect("vanilla baseline");

    let entry = valk_shaders::valk_native_shader_entry();
    let dump_dir = std::env::var_os("VALK_DUMP_SCREENSHOTS").map(std::path::PathBuf::from);

    let save_if_enabled = |name: &str, rgba: &[u8]| {
        if let Some(ref dir) = dump_dir {
            let png = crate::client_extras::encode_rgba_png(w, h, rgba).expect("encode png");
            std::fs::write(dir.join(name), png).expect("write audit png");
        }
    };

    // 1. Mount High preset (Overworld)
    let compiled_ow =
        shaderpack::compile_shader_pack_with_overrides(&entry, 0, None, HashMap::new())
            .expect("compile valk overworld");
    gpu.set_shader_pack(Some(compiled_ow))
        .expect("mount valk native shaderpack");

    let render_scenario = |gpu: &mut GpuState,
                           cam_use: &Camera,
                           st_base: shaderpack::vk_pipeline::ShaderFrameState,
                           frames: u32|
     -> Vec<u8> {
        let mut last = Vec::new();
        for f in 0..frames {
            let mut ex = FrameExtras::default();
            let mut st = st_base;
            st.frame_time_counter = 2.5 + (f as f32) * 0.016;
            ex.shader_state = Some(st);
            let (_, rgba) = gpu
                .render_to_rgba_vk_fast(cam_use, &ex, &atlas, noon, lm_uv, &[])
                .expect("valk frame");
            last = rgba;
        }
        last
    };

    // Scenario A: Bright Golden Morning / Noon (sun high at ~48 deg)
    let day_rgba = render_scenario(
        &mut gpu,
        &cam,
        shaderpack::vk_pipeline::ShaderFrameState {
            sun_angle: 0.17,
            world_time: 3200,
            ..Default::default()
        },
        6,
    );
    save_if_enabled("valk_day_high.png", &day_rgba);
    let day_inv = analyze_frame_invariants(&day_rgba, w, h);
    let day_luma =
        0.2126 * day_inv.mean_rgb[0] + 0.7152 * day_inv.mean_rgb[1] + 0.0722 * day_inv.mean_rgb[2];
    assert!(
        day_inv.luminance_stddev > 12.0 && day_luma > 35.0 && day_luma < 235.0,
        "Day scene should look vivid and balanced: luma={day_luma:.1} inv={:?}",
        day_inv
    );

    // Scenario B: Golden Sunset looking toward the sun & 3D clouds!
    let sunset_cam = Camera {
        pos: DVec3::new(9.5, 68.5, 2.5),
        yaw: 0.25,
        pitch: 0.08,
        fov_deg: 70.0,
    };
    let sunset_rgba = render_scenario(
        &mut gpu,
        &sunset_cam,
        shaderpack::vk_pipeline::ShaderFrameState {
            sun_angle: 0.025,
            world_time: 12650,
            ..Default::default()
        },
        6,
    );
    save_if_enabled("valk_sunset_high.png", &sunset_rgba);

    // Scenario C: Starry Night with warm cottage torches & glowing ores!
    let night_rgba = render_scenario(
        &mut gpu,
        &cam,
        shaderpack::vk_pipeline::ShaderFrameState {
            sun_angle: 0.72,
            world_time: 18000,
            ..Default::default()
        },
        6,
    );
    save_if_enabled("valk_night_torches.png", &night_rgba);
    let night_inv = analyze_frame_invariants(&night_rgba, w, h);
    let night_luma = 0.2126 * night_inv.mean_rgb[0]
        + 0.7152 * night_inv.mean_rgb[1]
        + 0.0722 * night_inv.mean_rgb[2];
    assert!(
        night_luma < day_luma * 0.65 && night_luma > 3.0,
        "Night should be significantly darker than day yet retain starry sky & warm torches: day={day_luma:.1} night={night_luma:.1}",
    );

    // Scenario D: Rainstorm with wet glossy puddles!
    let rain_rgba = render_scenario(
        &mut gpu,
        &cam,
        shaderpack::vk_pipeline::ShaderFrameState {
            sun_angle: 0.22,
            world_time: 5000,
            rain_strength: 1.0,
            wetness: 1.0,
            ..Default::default()
        },
        6,
    );
    save_if_enabled("valk_rain_puddles.png", &rain_rgba);
    assert!(compare_frames(&day_rgba, &rain_rgba).mse > 20.0);

    // Scenario E: Nether crimson atmosphere
    let compiled_nether =
        shaderpack::compile_shader_pack_with_overrides(&entry, -1, None, HashMap::new())
            .expect("compile valk nether");
    gpu.set_shader_pack(Some(compiled_nether))
        .expect("mount valk nether");
    let nether_rgba = render_scenario(
        &mut gpu,
        &cam,
        shaderpack::vk_pipeline::ShaderFrameState::default(),
        4,
    );
    save_if_enabled("valk_nether.png", &nether_rgba);

    // Scenario F: End indigo-violet cosmic atmosphere
    let compiled_end =
        shaderpack::compile_shader_pack_with_overrides(&entry, 1, None, HashMap::new())
            .expect("compile valk end");
    gpu.set_shader_pack(Some(compiled_end))
        .expect("mount valk end");
    let end_rgba = render_scenario(
        &mut gpu,
        &cam,
        shaderpack::vk_pipeline::ShaderFrameState::default(),
        4,
    );
    save_if_enabled("valk_end.png", &end_rgba);

    // Odd-dimension resize + Performance preset stability check
    let mut perf_ov = HashMap::new();
    for (k, v) in &valk_shaders::build_valk_native_profiles()[0].overrides {
        perf_ov.insert(k.clone(), v.clone());
    }
    let compiled_perf =
        shaderpack::compile_shader_pack_with_overrides(&entry, 0, None, perf_ov)
            .expect("compile perf preset");
    gpu.set_shader_pack(Some(compiled_perf))
        .expect("mount perf preset");
    gpu.resize(PhysicalSize::new(641, 361));
    let _ = render_scenario(
        &mut gpu,
        &cam,
        shaderpack::vk_pipeline::ShaderFrameState {
            sun_angle: 0.22,
            ..Default::default()
        },
        3,
    );
    gpu.resize(PhysicalSize::new(w, h));

    // Zero-regression vanilla parity after toggling Valk Native Shaders OFF!
    gpu.set_shader_pack(None).expect("disable valk shaders");
    let (_, vanilla_after) = gpu
        .render_to_rgba_vk_fast(&cam, &FrameExtras::default(), &atlas, noon, lm_uv, &[])
        .expect("vanilla after off");
    let parity = compare_frames(&vanilla_before, &vanilla_after);
    assert_eq!(
        parity.max_abs_diff, 0,
        "Disabling Valk Native Shaders must restore bit-exact vanilla parity! diff={:?}",
        parity
    );
}

#[test]
#[ignore]
fn profile_valk_native_shaders_1440p() {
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
    let w = 2560u32;
    let h = 1440u32;
    let mut gpu = GpuState::new_offscreen(w, h, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }

    // Realistic 13x13 chunk Overworld scene (~169 chunks!)
    let world = build_valk_showcase_world(6);
    for (&cp, _) in &world.chunks {
        let mesh = mesh_chunk(&world, cp, &atlas);
        gpu.upload_chunk(cp, &mesh);
    }

    let cam = Camera {
        pos: DVec3::new(9.5, 72.0, -18.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.18,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];
    let entry = valk_shaders::valk_native_shader_entry();
    let profiles = valk_shaders::build_valk_native_profiles();

    for prof in &profiles {
        let ov: HashMap<String, String> = prof.overrides.iter().cloned().collect();
        let compiled =
            shaderpack::compile_shader_pack_with_overrides(&entry, 0, None, ov)
                .expect("compile preset");
        gpu.set_shader_pack(Some(compiled)).expect("mount preset");

        let mut ex = FrameExtras::default();
        ex.shader_state = Some(shaderpack::vk_pipeline::ShaderFrameState {
            sun_angle: 0.19,
            world_time: 3600,
            ..Default::default()
        });

        // Warmup 12 frames (populates static shadow cache, Hi-Z, TAA & volumetric history)
        for f in 0..12u32 {
            if let Some(ref mut st) = ex.shader_state {
                st.frame_time_counter = 1.0 + (f as f32) * 0.001;
            }
            let _ = gpu.render_inner(&cam, &ex, &atlas, noon, lm_uv, &[], None, false, true);
        }

        // Measure 30 steady-state frames with hardware Vulkan GPU timestamps!
        let prof_iters = 30usize;
        let mut sub_acc: Vec<(String, f64)> = Vec::new();
        gpu.vk_fast.as_mut().unwrap().gpu_prof_enabled = true;
        for f in 0..prof_iters {
            if let Some(ref mut st) = ex.shader_state {
                st.frame_time_counter = 2.0 + (f as f32) * 0.001;
            }
            let _ = gpu.render_inner(&cam, &ex, &atlas, noon, lm_uv, &[], None, false, true);
            let subs = gpu.vk_fast.as_ref().unwrap().read_shader_subpass_timestamps_us();
            if sub_acc.is_empty() {
                sub_acc = subs;
            } else if sub_acc.len() == subs.len() {
                for (a, b) in sub_acc.iter_mut().zip(subs.iter()) {
                    a.1 += b.1;
                }
            }
        }
        gpu.vk_fast.as_mut().unwrap().gpu_prof_enabled = false;

        let total_us: f64 = sub_acc.iter().map(|(_, v)| *v / prof_iters as f64).sum();
        let fps = if total_us > 1.0 { 1_000_000.0 / total_us } else { 0.0 };
        let breakdown: Vec<String> = sub_acc
            .iter()
            .map(|(k, v)| format!("{k}={:.1}us", *v / prof_iters as f64))
            .collect();
        eprintln!(
            "[VALK_1440P_BENCH] preset={} total_pre_final={:.1}us (~{:.0} FPS) | {}",
            prof.name,
            total_us,
            fps,
            breakdown.join(", ")
        );
    }
}

/// The title's lamp texture has opaque black borders. In an additive pass,
/// the border must leave the background unchanged while the core lights it.
#[test]
#[ignore = "Requires client.zip and a Vulkan device"]
fn native_glow_preserves_background_and_brightens_center() {
    use crate::types::{EntityBatchTexture, LitEntityBatch};
    use valkyria_models::EntityVertex;

    let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar, &[], None, "en_US", 0,
    ).unwrap();
    let mut gpu = crate::HeadlessRenderer::new(320, 180, RenderResources::from_reload_snapshot(&snapshot, None));
    let entry = valk_shaders::valk_native_shader_entry();
    let opts = HashMap::from([
        ("TAA_ENABLED".to_owned(), "false".to_owned()),
        ("BLOOM_ENABLED".to_owned(), "false".to_owned()),
    ]);
    let pack = shaderpack::compile_shader_pack_with_overrides(&entry, 0, None, opts).unwrap();
    gpu.set_shader_pack(Some(pack)).unwrap();
    let mut frame = FrameExtras::default();
    frame.shader_state = Some(shaderpack::vk_pipeline::ShaderFrameState {
        sun_angle: 0.75, world_time: 18000, frame_time_counter: 2., ..Default::default()
    });
    let mut render = |frame: &FrameExtras| {
        gpu.render_vk_fast_rgba([0., 64., 0.], 180., 0., 60., frame, None, [1., 1.], &[]).unwrap().1
    };
    let before = render(&frame);
    let key = u64::from_be_bytes(*b"glowTest");
    let mut tex = vec![0u8; 64 * 64 * 4];
    for (i,pixel) in tex.chunks_exact_mut(4).enumerate() {
        let v = if (25..39).contains(&(i%64)) && (25..39).contains(&(i/64)) { 255 } else { 0 };
        pixel.copy_from_slice(&[v,v,v,255]);
    }
    frame.keyed_skin_uploads.push((key,tex));
    let verts = [(0.,0.),(0.,1.),(1.,1.),(1.,0.)].into_iter().map(|(u,v)| EntityVertex {
        pos: [3.*u-1.5, 65.5-3.*v, -4.], normal:[0.,0.,1.], uv:[u,v], color:[1.,0.4,0.1,1.],
    }).collect();
    let mut glow = LitEntityBatch::opaque(
        EntityBatchTexture::CachedPlayerSkin(key), verts, vec![0,1,2,0,2,3], 15, 15,
    );
    glow.additive = true;
    glow.fullbright = true;
    glow.unshaded = true;
    frame.lit_entity_batches.push(glow);
    let after = render(&frame);
    let rgb = |buf: &[u8], x: usize, y: usize| {
        let at = (320*y+x)*4;
        buf[at..at+3].iter().map(|&v| i32::from(v)).sum::<i32>()
    };
    for x in [125, 195] {
        let original = rgb(&before, x, 90);
        let actual = rgb(&after, x, 90);
        assert!(original > 40 && (original - actual).abs() <= 9, "border {x}: {original} -> {actual}");
    }
    assert!(rgb(&after,160,90) > rgb(&before,160,90)+50, "missing glow core");
}
