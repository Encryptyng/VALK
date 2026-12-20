use super::*;

#[test]
fn gpu_complementary_reimagined_and_nametag_view_fx_verify() {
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

    // Build rich Overworld scene (grass, pond, cobble tower, glowstone, oak tree, tall grass, flowers)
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
                    col.set_block(x, 62, z, 3 << 4);
                    if (10..=20).contains(&wx) && (12..=20).contains(&wz) {
                        col.set_block(x, 62, z, 12 << 4);
                        col.set_block(x, 63, z, 9 << 4);
                    } else {
                        col.set_block(x, 63, z, 2 << 4);
                    }
                }
            }
            if cx == 0 && cz == 1 {
                for y in 64..=72 {
                    for z in 0..=2 {
                        for x in 8..=10 {
                            col.set_block(x, y, z, 4 << 4);
                        }
                    }
                }
                col.set_block(9, 73, 1, 89 << 4);
            }
            if cx == 1 && cz == 0 {
                for y in 64..=68 {
                    col.set_block(6, y, 15, 17 << 4);
                }
                for dy in 67..=70 {
                    let r: i32 = if dy == 70 { 1 } else { 2 };
                    for dz in -r..=0 {
                        for dx in -r..=r {
                            let lx = (6 + dx) as usize;
                            let lz = (15 + dz) as usize;
                            if lx < 16 && lz < 16 && !(dx == 0 && dz == 0 && dy <= 68) {
                                col.set_block(lx, dy, lz, 18 << 4);
                            }
                        }
                    }
                }
            }
            if cx == 0 && cz == 0 {
                for &(gx, gz) in &[(12, 9), (14, 10), (15, 8), (11, 11), (13, 11)] {
                    col.set_block(gx, 64, gz, (31 << 4) | 1);
                }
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

    // 1) Nametag + Shaderpack `view_fx_matrix` lock test:
    //    Verify that applying strong view bobbing + hurt tilt shifts the shaderpack 3D world
    //    (so nametags & entities NEVER jump relative to each other when walking/sprinting!).
    let tmp_ref = std::env::temp_dir().join("valkyria_nametag_viewfx_test");
    let _ = std::fs::remove_dir_all(&tmp_ref);
    let _ = shaderpack::reference_pack::ensure_builtin_reference_shaderpack(&tmp_ref)
        .expect("create reference zip");
    let ref_packs = shaderpack::discover_shader_packs(&[tmp_ref.clone()]);
    let ref_compiled = shaderpack::load_and_compile_shader_pack(&ref_packs[0], 0, None)
        .expect("compile reference pack");
    gpu.set_shader_pack(Some(ref_compiled))
        .expect("mount reference pack");
    let mut ex_no_fx = FrameExtras::default();
    ex_no_fx.shader_state = Some(shaderpack::vk_pipeline::ShaderFrameState {
        sun_angle: 0.39,
        world_time: 3200,
        ..Default::default()
    });
    let (_, img_no_fx) = gpu
        .render_to_rgba_vk_fast(&cam, &ex_no_fx, &atlas, noon, lm_uv, &[])
        .expect("shaderpack no view_fx");
    let mut ex_with_fx = FrameExtras::default();
    ex_with_fx.shader_state = ex_no_fx.shader_state;
    ex_with_fx.view_fx_matrix = Some(
        Mat4::from_translation(Vec3::new(0.18, -0.14, 0.0))
            * Mat4::from_rotation_z(6.0_f32.to_radians()),
    );
    let (_, img_with_fx) = gpu
        .render_to_rgba_vk_fast(&cam, &ex_with_fx, &atlas, noon, lm_uv, &[])
        .expect("shaderpack with view_fx");
    let fx_diff = compare_frames(&img_no_fx, &img_with_fx);
    assert!(
        fx_diff.mse > 25.0,
        "Shaderpack 3D world MUST apply view_fx_matrix (bobbing/hurt tilt) identically to nametag vp! mse={}",
        fx_diff.mse
    );
    let _ = std::fs::remove_dir_all(&tmp_ref);

    // 2) Real ComplementaryReimagined_r5.10.1.zip RTX 5080 verification (if present locally)
    let comp_zip = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join(".local")
        .join("shaderpacks")
        .join("ComplementaryReimagined_r5.10.1.zip");
    if !comp_zip.is_file() {
        return;
    }
    let comp_entry = shaderpack::ShaderPackEntry {
        name: "ComplementaryReimagined_r5.10.1.zip".to_string(),
        path: comp_zip,
        is_zip: true,
    };
    for (dim, label) in [(0i8, "Overworld"), (-1i8, "Nether"), (1i8, "End")] {
        let compiled = shaderpack::load_and_compile_shader_pack(&comp_entry, dim, None)
            .unwrap_or_else(|e| panic!("ComplementaryReimagined {label} failed: {e}"));
        eprintln!(
            "ComplementaryReimagined {label}: {} programs ({:.1}ms), warnings={:?}",
            compiled.report.compiled_programs,
            compiled.report.compile_ms,
            compiled.report.warnings
        );
        assert!(
            compiled.report.warnings.is_empty(),
            "ComplementaryReimagined {label} had warnings: {:?}",
            compiled.report.warnings
        );
        if dim == 0 {
            gpu.set_shader_pack(Some(compiled))
                .expect("mount ComplementaryReimagined on RTX 5080 VkFast");
            let mut ex = FrameExtras::default();
            ex.shader_state = Some(shaderpack::vk_pipeline::ShaderFrameState {
                world_time: 3200,
                world_day: 1,
                sun_angle: 0.39,
                frame_time: 1.0 / 60.0,
                frame_time_counter: 5.0,
                sky_color: [0.47, 0.66, 1.0],
                fog_color: [0.75, 0.85, 1.0],
                fog_start: 160.0,
                fog_end: 256.0,
                eye_brightness: [0, 240],
                ..Default::default()
            });
            // Warmup 3 frames (for TAA/previous-frame matrices) then read back!
            for f in 0..3 {
                if let Some(ref mut st) = ex.shader_state {
                    st.frame_time_counter = 5.0 + f as f32 * 0.016;
                }
                let _ = gpu.render_offscreen_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[]);
            }
            let (_, rgba) = gpu
                .render_to_rgba_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[])
                .expect("ComplementaryReimagined RTX 5080 readback");
            let mut sum_r = 0u64;
            let mut sum_g = 0u64;
            let mut sum_b = 0u64;
            let mut non_black = 0u64;
            let px_count = (rgba.len() / 4) as u64;
            for px in rgba.chunks_exact(4) {
                sum_r += u64::from(px[0]);
                sum_g += u64::from(px[1]);
                sum_b += u64::from(px[2]);
                if px[0] > 4 || px[1] > 4 || px[2] > 4 {
                    non_black += 1;
                }
            }
            let mean_r = sum_r as f64 / px_count as f64;
            let mean_g = sum_g as f64 / px_count as f64;
            let mean_b = sum_b as f64 / px_count as f64;
            let lit_pct = (non_black as f64 * 100.0) / px_count as f64;
            eprintln!(
                "ComplementaryReimagined RTX 5080 640x360: mean_rgb=({mean_r:.1}, {mean_g:.1}, {mean_b:.1}), non_black={lit_pct:.1}%"
            );
            if let Ok(out_png) = std::env::var("VALKYRIA_SAVE_COMPLEMENTARY_PNG") {
                let img = image::RgbaImage::from_raw(640, 360, rgba.clone())
                    .expect("build rgba image");
                img.save(&out_png).expect("save ComplementaryReimagined PNG");
            }
            assert!(
                lit_pct > 75.0 && (mean_r + mean_g + mean_b) > 40.0,
                "ComplementaryReimagined rendered blank/black! mean=({mean_r:.1},{mean_g:.1},{mean_b:.1}) lit={lit_pct:.1}%"
            );
            // Measure RTX 5080 steady-state offscreen FPS (200 frames)
            let t0 = Instant::now();
            let n = 200u32;
            for _ in 0..n {
                let _ = gpu.render_offscreen_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[]);
            }
            if let Some(ref vk) = gpu.vk_fast {
                vk.wait_idle();
            }
            let dt_s = t0.elapsed().as_secs_f64();
            eprintln!(
                "ComplementaryReimagined RTX 5080 640x360 offscreen bench: {} frames in {:.3}s = {:.0} FPS ({:.3} ms/frame)",
                n,
                dt_s,
                f64::from(n) / dt_s,
                (dt_s * 1000.0) / f64::from(n)
            );
            // Also measure native 2560x1440 (1440p) Complementary Reimagined RTX 5080 FPS!
            gpu.resize(PhysicalSize::new(2560, 1440));
            for _ in 0..4 {
                let _ = gpu.render_offscreen_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[]);
            }
            if let Some(ref vk) = gpu.vk_fast {
                vk.wait_idle();
            }
            let t1440 = Instant::now();
            let n1440 = 100u32;
            for _ in 0..n1440 {
                let _ = gpu.render_offscreen_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[]);
            }
            if let Some(ref vk) = gpu.vk_fast {
                vk.wait_idle();
            }
            let dt1440 = t1440.elapsed().as_secs_f64();
            eprintln!(
                "ComplementaryReimagined RTX 5080 2560x1440 (1440p) offscreen bench: {} frames in {:.3}s = {:.0} FPS ({:.3} ms/frame)",
                n1440,
                dt1440,
                f64::from(n1440) / dt1440,
                (dt1440 * 1000.0) / f64::from(n1440)
            );
            gpu.resize(PhysicalSize::new(640, 360));
        }
    }
}

#[test]
#[ignore = "RTX 5080 visual verification of ComplementaryReimagined additive sun (no black square) + 1:1 vanilla 1.8.9 village overview"]
fn gpu_complementary_sun_and_village_1to1_verify() {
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
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let atlas = resources.block_atlas.clone();

    // 1) Find a deterministic Plains village from `OverworldGenerator::new(1337_189)` and render aerial overview.
    let worldgen = valkyria_world::worldgen::OverworldGenerator::new(1337_189);
    let mut v_orig = None;
    'fv: for cz in -96..=96i32 {
        for cx in -96..=96i32 {
            if let Some(orig) = worldgen.village_origin(cx, cz)
                && worldgen.select_biome(orig[0], orig[2]) == valkyria_world::worldgen::biomes::PLAINS
            {
                v_orig = Some(orig);
                break 'fv;
            }
        }
    }
    let [vx, vy, vz] = v_orig.expect("deterministic Plains village");
    let vcx = vx.div_euclid(16);
    let vcz = vz.div_euclid(16);
    let mut world = ClientWorld::new();
    for cz in (vcz - 3)..=(vcz + 3) {
        for cx in (vcx - 3)..=(vcx + 3) {
            world.chunks.insert(ChunkPos::new(cx, cz), worldgen.generate_chunk(cx, cz));
        }
    }
    let opts = MesherOptions {
        fancy_leaves: true,
        ao_enabled: true,
        block_alternatives: true,
        greedy_enabled: true,
    };
    let (w, h) = (1280u32, 720u32);
    let mut gpu = GpuState::new_offscreen(w, h, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    gpu.fixed_elapsed_ms = Some(10_000);
    for cz in (vcz - 2)..=(vcz + 2) {
        for cx in (vcx - 2)..=(vcx + 2) {
            let cp = ChunkPos::new(cx, cz);
            let mesh = mesher::mesh_chunk_with_settings(&world, cp, &atlas, None, opts);
            gpu.upload_chunk(cp, &mesh);
        }
    }

    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];
    let village_cam = Camera {
        pos: DVec3::new(vx as f64 - 22.0, vy as f64 + 26.0, vz as f64 - 22.0),
        yaw: std::f32::consts::FRAC_PI_4,
        pitch: -0.62,
        fov_deg: 75.0,
    };
    let mut ex_v = FrameExtras::default();
    ex_v.anti_aliasing = true;
    let (_, village_rgba) = gpu
        .render_to_rgba_vk_fast(&village_cam, &ex_v, &atlas, noon, lm_uv, &[])
        .expect("render 1:1 village overview");

    if let Ok(dir) = std::env::var("VALKYRIA_VILLAGE_DUMP_DIR") {
        let p = std::path::PathBuf::from(&dir).join("village_1to1_overview.png");
        image::RgbaImage::from_raw(w, h, village_rgba)
            .expect("village rgba")
            .save(&p)
            .expect("save village_1to1_overview.png");
    }

    // 2) ComplementaryReimagined sun additive blend check (looking directly at sun quad -> ZERO black square!).
    let comp_zip = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join(".local")
        .join("shaderpacks")
        .join("ComplementaryReimagined_r5.10.1.zip");
    if !comp_zip.is_file() {
        return;
    }
    let comp_entry = shaderpack::ShaderPackEntry {
        name: "ComplementaryReimagined_r5.10.1.zip".to_string(),
        path: comp_zip,
        is_zip: true,
    };
    let compiled = shaderpack::load_and_compile_shader_pack(&comp_entry, 0, None)
        .expect("compile ComplementaryReimagined");
    gpu.set_shader_pack(Some(compiled))
        .expect("mount ComplementaryReimagined");

    // `celestial_angle = 0.14` puts the sun ~40 deg above horizon; place camera above cloud deck
    // (`y = 260`) and aim dead-center at the exact sun quad centroid!
    let cel_angle = 0.14_f32;
    let sun_cam_pos = DVec3::new(vx as f64, 260.0, vz as f64);
    let mut sun_verts = Vec::new();
    let mut sun_indices = Vec::new();
    valkyria_particles::sky_mesh::build_sun_mesh_with_alpha(
        [sun_cam_pos.x as f32, sun_cam_pos.y as f32, sun_cam_pos.z as f32],
        cel_angle,
        1.0,
        &mut sun_verts,
        &mut sun_indices,
    );
    let mut center = Vec3::ZERO;
    for v in &sun_verts {
        center += Vec3::from_array(v.pos)
            - Vec3::new(sun_cam_pos.x as f32, sun_cam_pos.y as f32, sun_cam_pos.z as f32);
    }
    let sun_dir = (center / (sun_verts.len().max(1) as f32)).normalize();
    // `Camera::forward()` is `(-sin(yaw)*cos(pitch), sin(pitch), cos(yaw)*cos(pitch))`
    // (verify exact convention via `Camera::forward`: `yaw = atan2(sun_dir.x, sun_dir.z)` or `-x`)!
    let sun_cam = Camera {
        pos: sun_cam_pos,
        yaw: sun_dir.z.atan2(sun_dir.x),
        pitch: sun_dir.y.clamp(-0.99, 0.99).asin(),
        fov_deg: 70.0,
    };
    let mut ex_sun = FrameExtras::default();
    ex_sun.sun_verts = sun_verts;
    ex_sun.sun_indices = sun_indices;
    ex_sun.shader_state = Some(shaderpack::vk_pipeline::ShaderFrameState {
        world_time: 4000,
        world_day: 1,
        sun_angle: ((0.25 - cel_angle).rem_euclid(1.0)),
        frame_time: 1.0 / 60.0,
        frame_time_counter: 10.0,
        sky_color: [0.47, 0.66, 1.0],
        fog_color: [0.75, 0.85, 1.0],
        fog_start: 160.0,
        fog_end: 256.0,
        eye_brightness: [0, 240],
        ..Default::default()
    });
    for f in 0..3 {
        if let Some(ref mut st) = ex_sun.shader_state {
            st.frame_time_counter = 10.0 + f as f32 * 0.016;
        }
        let _ = gpu.render_offscreen_vk_fast(&sun_cam, &ex_sun, &atlas, noon, lm_uv, &[]);
    }
    let (_, sun_rgba) = gpu
        .render_to_rgba_vk_fast(&sun_cam, &ex_sun, &atlas, noon, lm_uv, &[])
        .expect("render ComplementaryReimagined sun");

    // Verify ZERO dark/black square pixels around the sun quad (previously RGBA ~(25,20,15) black box!).
    let mut dark_sky_px = 0usize;
    let mut bright_sun_px = 0usize;
    for px in sun_rgba.chunks_exact(4) {
        let luma = (u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2])) / 3;
        if luma < 45 {
            dark_sky_px += 1;
        }
        if px[0] > 235 && px[1] > 200 {
            bright_sun_px += 1;
        }
    }
    eprintln!(
        "COMPLEMENTARY_SUN_VERIFY: bright_sun_px={bright_sun_px} dark_sky_px={dark_sky_px}"
    );
    if let Ok(dir) = std::env::var("VALKYRIA_VILLAGE_DUMP_DIR") {
        let p = std::path::PathBuf::from(&dir).join("complementary_sun_verify.png");
        image::RgbaImage::from_raw(w, h, sun_rgba)
            .expect("sun rgba")
            .save(&p)
            .expect("save complementary_sun_verify.png");
    }
    assert_eq!(
        dark_sky_px, 0,
        "ComplementaryReimagined sun must NOT draw a black square around the sun (dark_sky_px={dark_sky_px})!"
    );
    assert!(
        bright_sun_px > 500,
        "ComplementaryReimagined sun disc must be visible (bright_sun_px={bright_sun_px})"
    );
}
