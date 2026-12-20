use super::*;

#[test]
#[ignore]
fn bench_live_gameplay_frame_breakdown() {
    let jar_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar_path,
        &[],
        None,
        "en_US",
        4,
    )
    .expect("load snapshot");
    set_active_biome_colormaps(Some(snapshot.biome_colormaps.clone()));
    let mut session = GameSession::connect(
        "127.0.0.1",
        25566,
        "BenchProfiler",
        Arc::clone(&snapshot.block_atlas),
        Arc::clone(&snapshot.item_atlas),
        Arc::clone(&snapshot.block_icon_atlas),
    )
    .expect("connect to live 127.0.0.1:25566 server");
    session.on_resources_reloaded(&snapshot);

    let mut world = ClientWorld::new();
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        session.pump_packets(&mut world);
        if session.spawned && world.chunks.len() >= 100 {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    // Pump another 300ms so entities & tile entities finish spawning
    let settle = Instant::now() + Duration::from_millis(300);
    while Instant::now() < settle {
        session.pump_packets(&mut world);
        std::thread::sleep(Duration::from_millis(10));
    }
    eprintln!(
        "LIVE_ARENA_LOADED: spawned={} chunks={} entities={} tile_entities={} pos=({:.1},{:.1},{:.1})",
        session.spawned,
        world.chunks.len(),
        session.entities.len(),
        session.tile_entities.len(),
        session.physics.pos_x,
        session.physics.pos_y,
        session.physics.pos_z,
    );

    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let mut renderer = valkyria_render::HeadlessRenderer::new(1920, 1080, resources);
    renderer.mesh_and_upload_world(&world, valkyria_render::mesher::MesherOptions::default());

    let mut input = FrameInput::default();
    input.display_width = 1920;
    input.display_height = 1080;
    input.camera_right = [1.0, 0.0, 0.0];
    input.camera_up = [0.0, 1.0, 0.0];
    let mut state = SessionInputState::default();
    let kb = LiveKeyBindings::default();
    let res = ScaledResolution::new(1920, 1080, 0u8.into(), false);

    // Warmup 20 frames (both fast clouds and fancy clouds)
    let mut cam = CameraState {
        pos: [
            session.physics.pos_x,
            session.physics.pos_y + 1.62,
            session.physics.pos_z,
        ],
        yaw_rad: 0.0,
        pitch_rad: -0.1,
    };
    for _ in 0..5 {
        let ex = session.update_with_app_state(
            &mut world,
            &cam,
            &input,
            0.001,
            1000.0,
            &mut state,
            &kb,
            false,
            false,
            false,
            32,
            true,
        );
        let _ = renderer.render_rgba(
            cam.pos,
            0.0,
            -5.0,
            70.0,
            &ex,
            Some(session.current_lightmap_params()),
            [0.5 / 16.0, 15.5 / 16.0],
            &[],
        );
    }

    // Phase-by-phase CPU micro-breakdown across 300 frames (moving camera)
    let frames = 300usize;
    for fancy in [false, true] {
        session.fancy_clouds = fancy;
        let mut us_pump = 0.0f64;
        let mut us_raycast = 0.0f64;
        let mut us_audio = 0.0f64;
        let mut us_sky_fog = 0.0f64;
        let mut us_entities = 0.0f64;
        let mut us_fp = 0.0f64;
        let mut us_particles = 0.0f64;
        let mut us_sky_shadows = 0.0f64;
        let mut us_pre_overlay_tags = 0.0f64;
        let mut us_hud_state = 0.0f64;
        let mut us_screen = 0.0f64;
        let mut us_full_update = 0.0f64;
        let mut ent_batches_count = 0usize;
        let mut ent_tris_count = 0usize;
        let mut cloud_v_count = 0usize;
        let mut last_stats = valkyria_render::RenderStats {
            visible_chunks: 0,
            total_chunks: 0,
            visible_tris: 0,
        };

        for f in 0..frames {
            let yaw = (f as f32) * 1.2;
            let pitch = -5.0f32;
            cam.yaw_rad = yaw.to_radians();
            let eye = [
                session.physics.pos_x,
                session.physics.pos_y + 1.62,
                session.physics.pos_z,
            ];

            let t0 = Instant::now();
            let _ = session.pump_packets(&mut world);
            us_pump += t0.elapsed().as_secs_f64() * 1e6;

            let t1 = Instant::now();
            let (bh, eh) = session.raycast_target(&world, eye, yaw, pitch);
            us_raycast += t1.elapsed().as_secs_f64() * 1e6;

            let t2 = Instant::now();
            session.audio.update_listener(eye, yaw, pitch);
            us_audio += t2.elapsed().as_secs_f64() * 1e6;

            let t3 = Instant::now();
            let sky = session.current_sky_for_view(&world, eye, yaw, pitch, 32, 0.5);
            us_sky_fog += t3.elapsed().as_secs_f64() * 1e6;

            let frustum = crate::session::EntityCullFrustum::from_mc_camera(
                eye,
                yaw,
                pitch,
                70.0,
                16.0 / 9.0,
            );
            let t4 = Instant::now();
            let mut bench_gpu_boxes = Vec::with_capacity(256);
            let mut bench_gpu_glint = Vec::with_capacity(128);
            let mut bench_gpu_trans = Vec::new();
            let mut bench_gpu_keys = Vec::with_capacity(64);
            let mut bench_db_uvs = Vec::with_capacity(16);
            let mut bench_db_inst = Vec::with_capacity(64);
            let mut bench_db_glint = Vec::new();
            let mut bench_ext_snap = None;
            let mut bench_ext_draws = Vec::new();
            let mut bench_ext_insts = Vec::new();
            let mut bench_gb = crate::session::GpuEntityBoxOut {
                opaque: &mut bench_gpu_boxes,
                glint_armor: &mut bench_gpu_glint,
                translucent: &mut bench_gpu_trans,
                skin_keys: &mut bench_gpu_keys,
                dropped_block_uvs: &mut bench_db_uvs,
                dropped_blocks: &mut bench_db_inst,
                dropped_block_glint: &mut bench_db_glint,
                extruded_mesh_snapshot: &mut bench_ext_snap,
                extruded_draws: &mut bench_ext_draws,
                extruded_instances: &mut bench_ext_insts,
                retained_lit_entities: None,
                retained_entity_boxes: None,
            };
            let eb = session.build_lit_entity_batches_culled_with_gpu_boxes(
                &world,
                0.5,
                false,
                yaw,
                pitch,
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                Some(&frustum),
                Some(&mut bench_gb),
            );
            us_entities += t4.elapsed().as_secs_f64() * 1e6;
            ent_batches_count = eb.len();
            ent_tris_count = eb.iter().map(|b| b.indices.len() / 3).sum::<usize>()
                + (bench_gpu_boxes.len() + bench_gpu_glint.len() + bench_gpu_trans.len()) * 12;

            let t5 = Instant::now();
            let _fp = session.build_first_person_pass(0.5, yaw, pitch);
            us_fp += t5.elapsed().as_secs_f64() * 1e6;

            let t6 = Instant::now();
            let mut pv = Vec::new();
            let mut pi = Vec::new();
            let mut pv2 = Vec::new();
            let mut pi2 = Vec::new();
            let mut pv3 = Vec::new();
            let mut pi3 = Vec::new();
            let mut pv4 = Vec::new();
            let mut pi4 = Vec::new();
            let mut pv5 = Vec::new();
            let mut pi5 = Vec::new();
            session.build_all_particles_into(
                &world,
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                0.5,
                &mut pv,
                &mut pi,
                &mut pv2,
                &mut pi2,
                &mut pv3,
                &mut pi3,
                &mut pv4,
                &mut pi4,
                &mut pv5,
                &mut pi5,
            );
            us_particles += t6.elapsed().as_secs_f64() * 1e6;

            let t7 = Instant::now();
            let ss = session.build_textured_sky_and_shadows(
                &world,
                [eye[0] as f32, eye[1] as f32, eye[2] as f32],
                &sky,
                0.5,
                false,
                true,
                32,
            );
            us_sky_shadows += t7.elapsed().as_secs_f64() * 1e6;
            cloud_v_count = ss.cloud_verts.len();

            let t8 = Instant::now();
            let _ = session.build_pre_hud_batches(&world, res, eye, 0.5);
            let _ = session.build_overlay_batches(res, false, false, 0.5);
            let _ = session.build_gpu_nametag_frame(&world, res, eye, eh, 0.5);
            us_pre_overlay_tags += t8.elapsed().as_secs_f64() * 1e6;

            let t9 = Instant::now();
            let _hud = session.build_vanilla_hud_state_ex(
                Some(&world),
                0.5,
                false,
                false,
                eh,
                bh.as_ref().map(|b| b.pos),
            );
            us_hud_state += t9.elapsed().as_secs_f64() * 1e6;

            let t10 = Instant::now();
            let _ = session.build_screen_batches_with_post_doll(res, 0.0, 0.0);
            us_screen += t10.elapsed().as_secs_f64() * 1e6;

            // Now time the REAL full update_with_app_state end-to-end!
            let tu = Instant::now();
            let extras = session.update_with_app_state(
                &mut world,
                &cam,
                &input,
                0.001,
                1000.0,
                &mut state,
                &kb,
                false,
                false,
                false,
                32,
                true,
            );
            us_full_update += tu.elapsed().as_secs_f64() * 1e6;

            if f == frames - 1 {
                if let Ok((st, _)) = renderer.render_rgba(
                    cam.pos,
                    yaw,
                    pitch,
                    70.0,
                    &extras,
                    Some(session.current_lightmap_params()),
                    [0.5 / 16.0, 15.5 / 16.0],
                    &[],
                ) {
                    last_stats = st;
                }
            }
        }

        let d = frames as f64;
        eprintln!(
            "=== LIVE_PROFILE fancy_clouds={} (1080p, chunks={}/{}, vis_tris={}, ents={}, TEs={}, batches={}, ent_tris={}, cloud_verts={}) ===",
            fancy,
            last_stats.visible_chunks,
            world.chunks.len(),
            last_stats.visible_tris,
            session.entities.len(),
            session.tile_entities.len(),
            ent_batches_count,
            ent_tris_count,
            cloud_v_count,
        );
        eprintln!(
            "  CPU_PHASES (us): pump={:.1} raycast={:.1} audio={:.1} sky_fog={:.1} entities={:.1} fp={:.1} particles={:.1} sky_shadows={:.1} pre_ov_tags={:.1} hud_state={:.1} screen={:.1}",
            us_pump / d,
            us_raycast / d,
            us_audio / d,
            us_sky_fog / d,
            us_entities / d,
            us_fp / d,
            us_particles / d,
            us_sky_shadows / d,
            us_pre_overlay_tags / d,
            us_hud_state / d,
            us_screen / d,
        );
        eprintln!(
            "  CPU_FULL_UPDATE: {:.1} us/frame (theoretical CPU ceiling {:.0} FPS)",
            us_full_update / d,
            1e6 / (us_full_update / d),
        );
    }
}

#[test]
#[ignore = "RTX 5080 + 9950X3D 6-scenario FPS stress & fuzz baseline matrix"]
fn bench_fps_stress_matrix() {
    use valkyria_core::BlockPos;
    use valkyria_entities::{
        EntityKind,
        living_state::{MetadataEntry, MetadataValue},
    };
    use valkyria_protocol::{ItemStack, LoginInfo, ProtocolClient};
    use valkyria_world::tile_entity_store::TileEntityData;

    let jar_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar_path,
        &[],
        None,
        "en_US",
        4,
    )
    .expect("load vanilla snapshot");
    set_active_biome_colormaps(Some(snapshot.biome_colormaps.clone()));

    let make_session = || {
        let (client, _s2c, _c2s, _conn) = ProtocolClient::in_memory_pair();
        let info = LoginInfo {
            uuid: "00000000-0000-3000-8000-000000000001".to_owned(),
            username: "BenchRunner".to_owned(),
        };
        let mut session = GameSession::connect_with_client(
            "127.0.0.1",
            25565,
            client,
            info,
            Arc::clone(&snapshot.block_atlas),
            Arc::clone(&snapshot.item_atlas),
            Arc::clone(&snapshot.block_icon_atlas),
        )
        .expect("in-memory session");
        session.on_resources_reloaded(&snapshot);
        session.spawned = true;
        session.self_entity_id = 1;
        session.physics.pos_x = 8.0;
        session.physics.pos_y = 67.0;
        session.physics.pos_z = 8.0;
        session.physics.prev_pos_x = 8.0;
        session.physics.prev_pos_y = 67.0;
        session.physics.prev_pos_z = 8.0;
        session.gamemode = 1;
        session
    };

    let make_enchanted_stack = |item_id: i16| {
        let mut ench_tag = valkyria_nbt::NbtCompound::new();
        ench_tag.insert("id", valkyria_nbt::NbtTag::Short(0));
        ench_tag.insert("lvl", valkyria_nbt::NbtTag::Short(4));
        let mut root = valkyria_nbt::NbtCompound::new();
        root.insert(
            "ench",
            valkyria_nbt::NbtTag::List(vec![valkyria_nbt::NbtTag::Compound(ench_tag)]),
        );
        ItemStack {
            item_id,
            count: 1,
            damage: 0,
            nbt: Some(root),
        }
    };

    let bench_filter = std::env::var("VALKYRIA_BENCH_FILTER").ok();
    let run_scenario = |name: &str,
                        w: u32,
                        h: u32,
                        frames: usize,
                        rotate: bool,
                        world: &mut ClientWorld,
                        session: &mut GameSession,
                        renderer: &mut valkyria_render::HeadlessRenderer| {
        if let Some(ref f) = bench_filter
            && !f.split(',').any(|tok| name.contains(tok.trim()))
        {
            return;
        }
        let mut input = FrameInput::default();
        input.display_width = w;
        input.display_height = h;
        input.camera_right = [1.0, 0.0, 0.0];
        input.camera_up = [0.0, 1.0, 0.0];
        let mut state = SessionInputState::default();
        let kb = LiveKeyBindings::default();
        let (base_yaw_rad, base_pitch_rad) =
            valkyria_render::mc_yaw_pitch_to_camera(0.0, 16.0);
        input.yaw_rad = base_yaw_rad;
        input.pitch_rad = base_pitch_rad;
        let mut cam = CameraState {
            pos: [8.0, 68.62, 8.0],
            yaw_rad: base_yaw_rad,
            pitch_rad: base_pitch_rad,
        };
        let mut extras = valkyria_render::FrameExtras::default();
        // Warmup
        for _ in 0..8 {
            extras.clear_for_reuse();
            session.update_with_app_state_into(
                world, &cam, &input, 0.0001, 10000.0, &mut state, &kb, false, false, false,
                32, true, &mut extras,
            );
            let _ = renderer.render_vk_fast_bench(
                cam.pos,
                0.0,
                16.0,
                70.0,
                &extras,
                Some(session.current_lightmap_params()),
                [12.5 / 16.0, 15.5 / 16.0],
                &[],
            );
        }
        renderer.wait_vk_idle();

        let mut cpu_total_us = 0.0f64;
        let mut gpu_total_us = 0.0f64;
        let mut sum_phys = 0.0f64;
        let mut sum_ents = 0.0f64;
        let mut sum_fp_part = 0.0f64;
        let mut sum_sky_sh = 0.0f64;
        let mut sum_tags = 0.0f64;
        let mut sum_hud_ov = 0.0f64;
        let mut sum_upl = 0.0f64;
        let mut sum_cull = 0.0f64;
        let mut sum_sync = 0.0f64;
        let mut sum_wait = 0.0f64;
        let mut sum_enc = 0.0f64;
        let mut last_lit_draws = 0u32;
        let mut last_lit_tris = 0u32;
        let mut last_gpu_boxes = 0u32;
        let mut last_vis_chunks = 0usize;
        let mut last_vis_tris = 0u64;

        for f in 0..frames {
            let yaw_deg = if rotate { (f as f32) * 0.45 } else { 0.0 };
            let (yr, pr) = valkyria_render::mc_yaw_pitch_to_camera(yaw_deg, 16.0);
            cam.yaw_rad = yr;
            cam.pitch_rad = pr;
            input.yaw_rad = yr;
            input.pitch_rad = pr;
            extras.clear_for_reuse();
            let t0 = Instant::now();
            session.update_with_app_state_into(
                world, &cam, &input, 0.0001, 10000.0, &mut state, &kb, false, false, false,
                32, true, &mut extras,
            );
            cpu_total_us += t0.elapsed().as_secs_f64() * 1e6;
            if let Some(c) = extras.perf_cpu {
                sum_phys += c.phys_ns as f64 / 1000.0;
                sum_ents += c.ents_ns as f64 / 1000.0;
                sum_fp_part += c.fp_part_ns as f64 / 1000.0;
                sum_sky_sh += c.sky_sh_ns as f64 / 1000.0;
                sum_tags += c.tags_ns as f64 / 1000.0;
                sum_hud_ov += c.hud_ov_ns as f64 / 1000.0;
            }
            let t1 = Instant::now();
            let st = renderer.render_vk_fast_bench(
                cam.pos,
                yaw_deg,
                16.0,
                70.0,
                &extras,
                Some(session.current_lightmap_params()),
                [12.5 / 16.0, 15.5 / 16.0],
                &[],
            );
            gpu_total_us += t1.elapsed().as_secs_f64() * 1e6;
            let (u, cu, sy, wa, en, ld, lt, gb) = renderer.last_gpu_perf_us();
            sum_upl += u;
            sum_cull += cu;
            sum_sync += sy;
            sum_wait += wa;
            sum_enc += en;
            last_lit_draws = ld;
            last_lit_tris = lt;
            last_gpu_boxes = gb;
            last_vis_chunks = st.visible_chunks;
            last_vis_tris = st.visible_tris;
        }
        renderer.wait_vk_idle();
        let d = frames as f64;
        let cpu_avg = cpu_total_us / d;
        let gpu_avg = gpu_total_us / d;
        let pipe_us = cpu_avg.max(gpu_avg);
        eprintln!(
            "STRESS [{}] ({}x{}, chunks={}/{}, vis_tris={}, ents={}, TEs={}, gpu_boxes={}, lit_draws={}, lit_tris={}):\n  CPU={:.1}us ({:.0} FPS) [phys={:.1} ents={:.1} fp_part={:.1} sky_sh={:.1} tags={:.1} hud_ov={:.1}]\n  GPU={:.1}us ({:.0} FPS) [upl={:.1} cull={:.1} sync={:.1} wait={:.1} enc={:.1}] | PIPELINE_MAX={:.1}us ({:.0} FPS)",
            name,
            w,
            h,
            last_vis_chunks,
            world.chunks.len(),
            last_vis_tris,
            session.entities.len(),
            session.tile_entities.len(),
            last_gpu_boxes,
            last_lit_draws,
            last_lit_tris,
            cpu_avg,
            1e6 / cpu_avg.max(0.1),
            sum_phys / d,
            sum_ents / d,
            sum_fp_part / d,
            sum_sky_sh / d,
            sum_tags / d,
            sum_hud_ov / d,
            gpu_avg,
            1e6 / gpu_avg.max(0.1),
            sum_upl / d,
            sum_cull / d,
            sum_sync / d,
            sum_wait / d,
            sum_enc / d,
            pipe_us,
            1e6 / pipe_us.max(0.1),
        );
    };

    // --- Scenario S1: 480-Entity BlocksMC Hub (720p + 1440p) ---
    {
        let mut world = ClientWorld::generate_showcase(8); // 289 chunks
        let mut session = make_session();
        let mut next_id = 100i32;
        // 60 players w/ enchanted diamond armor & diamond sword
        for i in 0..60 {
            let id = next_id;
            next_id += 1;
            let gx = 8.0 + ((i % 12) as f64 - 6.0) * 2.2;
            let gz = 14.0 + (i / 12) as f64 * 2.5;
            let mut uuid = [0u8; 16];
            uuid[0] = (i + 1) as u8;
            uuid[15] = 0x42;
            session.entities.spawn_player(
                id,
                uuid,
                format!("HubPlayer{i}"),
                (gx * 32.0) as i32,
                (66.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
            );
            session
                .extended_entities
                .set_equipment(id, 0, Some(make_enchanted_stack(276)));
            session
                .extended_entities
                .set_equipment(id, 1, Some(make_enchanted_stack(313)));
            session
                .extended_entities
                .set_equipment(id, 2, Some(make_enchanted_stack(312)));
            session
                .extended_entities
                .set_equipment(id, 3, Some(make_enchanted_stack(311)));
            session
                .extended_entities
                .set_equipment(id, 4, Some(make_enchanted_stack(310)));
        }
        // 250 invisible hologram ArmorStands
        for i in 0..250 {
            let id = next_id;
            next_id += 1;
            let gx = 8.0 + ((i % 25) as f64 - 12.0) * 1.4;
            let gz = 13.0 + (i / 25) as f64 * 1.5;
            let ent = session.entities.spawn_object(
                id,
                78,
                (gx * 32.0) as i32,
                (68.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
                0,
                0,
                0,
            );
            ent.invisible = true;
            if i < 30 {
                ent.custom_name = Some(format!("§e§lHologram Line {i}"));
                ent.custom_name_visible = true;
            }
        }
        // 50 visible ArmorStands w/ skull & armor
        for i in 0..50 {
            let id = next_id;
            next_id += 1;
            let gx = 8.0 + ((i % 10) as f64 - 5.0) * 2.5;
            let gz = 18.0 + (i / 10) as f64 * 2.2;
            session.entities.spawn_object(
                id,
                78,
                (gx * 32.0) as i32,
                (66.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
                0,
                0,
                0,
            );
            session.extended_entities.set_equipment(
                id,
                4,
                Some(ItemStack {
                    item_id: 397,
                    count: 1,
                    damage: 3,
                    nbt: None,
                }),
            );
        }
        // 40 ItemFrames w/ maps/items
        for i in 0..40 {
            let id = next_id;
            next_id += 1;
            let gx = 2.0 + (i % 10) as f64;
            let gy = 67.0 + (i / 10) as f64;
            let gz = 20.0;
            session.entities.spawn_object_with_data(
                id,
                71,
                (gx * 32.0) as i32,
                (gy * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
                0,
                0,
                0,
                0,
            );
            let frame_item = ItemStack {
                item_id: if i < 20 { 358 } else { 276 },
                count: 1,
                damage: (i % 15) as i16,
                nbt: None,
            };
            session.extended_entities.apply_metadata_with_kind(
                id,
                &EntityKind::Object(71),
                &[MetadataEntry {
                    index: 8,
                    value: MetadataValue::ItemStack(Some(frame_item)),
                }],
            );
        }
        // 80 vanilla lobby mobs / pets (Zombie, Skeleton, Creeper, Spider, Pig, Cow, Sheep, Villager, IronGolem)
        let mob_ids: [u8; 9] = [54, 51, 50, 52, 90, 92, 91, 120, 99];
        for i in 0..80 {
            let id = next_id;
            next_id += 1;
            let gx = 8.0 + ((i % 16) as f64 - 8.0) * 1.9;
            let gz = 15.0 + (i / 16) as f64 * 2.5;
            session.entities.spawn_mob(
                id,
                mob_ids[i % mob_ids.len()],
                (gx * 32.0) as i32,
                (66.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
                0,
                0,
                0,
                0,
            );
        }
        // 47 TileEntities (Chests, Signs, Skulls, Banners)
        for i in 0..47i32 {
            let bp = BlockPos::new((i % 12) + 2, 66, 15 + (i / 12) * 2);
            match i % 4 {
                0 => {
                    world.set_block(bp.x, bp.y, bp.z, (54 << 4) | 2);
                    session
                        .tile_entities
                        .insert(bp, TileEntityData::from_block_id(54).unwrap());
                }
                1 => {
                    world.set_block(bp.x, bp.y, bp.z, (63 << 4) | 8);
                    session.tile_entities.insert(
                        bp,
                        TileEntityData::Sign {
                            lines: [
                                "BlocksMC".to_owned(),
                                format!("Portal #{i}"),
                                "Click to Join".to_owned(),
                                "1,234 Online".to_owned(),
                            ],
                        },
                    );
                }
                2 => {
                    world.set_block(bp.x, bp.y, bp.z, (144 << 4) | 1);
                    session.tile_entities.insert(
                        bp,
                        TileEntityData::Skull {
                            skull_type: 3,
                            rotation: (i & 15) as u8,
                            owner_name: None,
                            owner_id: None,
                            owner_textures_b64: None,
                        },
                    );
                }
                _ => {
                    world.set_block(bp.x, bp.y, bp.z, (176 << 4) | 8);
                    session.tile_entities.insert(
                        bp,
                        TileEntityData::Banner {
                            base_color: (i % 16) as u8,
                            patterns: vec![("bs".to_owned(), 15), ("ts".to_owned(), 4)],
                        },
                    );
                }
            }
        }
        let resources = RenderResources::from_reload_snapshot(&snapshot, None);
        let mut r720 = valkyria_render::HeadlessRenderer::new(1280, 720, resources);
        r720.mesh_and_upload_world(&world, valkyria_render::mesher::MesherOptions::default());
        run_scenario("S1_480_HUB_STILL", 1280, 720, 200, false, &mut world, &mut session, &mut r720);
        run_scenario("S1_480_HUB_ROTATE", 1280, 720, 200, true, &mut world, &mut session, &mut r720);
    }

    // --- Scenario S2: 1,750 TNT Dropped Blocks + 600 Explosion Particles ---
    {
        let mut world = ClientWorld::generate_showcase(6); // 169 chunks
        let mut session = make_session();
        let block_ids: [i16; 8] = [1, 2, 3, 4, 5, 12, 13, 17];
        let flat_ids: [i16; 4] = [263, 264, 265, 276];
        for i in 0..1750i32 {
            let id = 2000 + i;
            let gx = 8.0 + ((i % 35) as f64 - 17.0) * 0.35;
            let gz = 14.0 + (i / 35) as f64 * 0.35;
            session.entities.spawn_object(
                id,
                2,
                (gx * 32.0) as i32,
                (66.2 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
                0,
                0,
                0,
            );
            let stack = if i < 1500 {
                ItemStack {
                    item_id: block_ids[(i as usize) % block_ids.len()],
                    count: ((i % 5) + 1) as u8,
                    damage: 0,
                    nbt: None,
                }
            } else if i < 1700 {
                ItemStack {
                    item_id: flat_ids[(i as usize) % flat_ids.len()],
                    count: 1,
                    damage: 0,
                    nbt: None,
                }
            } else {
                make_enchanted_stack(276)
            };
            session.extended_entities.apply_metadata_with_kind(
                id,
                &EntityKind::Item,
                &[MetadataEntry {
                    index: 10,
                    value: MetadataValue::ItemStack(Some(stack)),
                }],
            );
        }
        for i in 0..15 {
            let bx = 6 + (i % 5);
            let bz = 14 + (i / 5);
            session.particles.spawn_block_break(
                [bx as f32 + 0.5, 66.5, bz as f32 + 0.5],
                [0.0, 0.0, 1.0 / 16.0, 1.0 / 16.0],
                [1.0, 1.0, 1.0],
            );
        }
        let resources = RenderResources::from_reload_snapshot(&snapshot, None);
        let mut r720 = valkyria_render::HeadlessRenderer::new(1280, 720, resources);
        r720.mesh_and_upload_world(&world, valkyria_render::mesher::MesherOptions::default());
        run_scenario("S2_1750_TNT_ITEMS", 1280, 720, 120, false, &mut world, &mut session, &mut r720);
    }

    // --- Scenario S3: 1,225-Chunk (17-chunk radius) Rotating High-Speed Flight ---
    {
        let mut world = ClientWorld::generate_showcase(17); // 35x35 = 1,225 chunks!
        let mut session = make_session();
        let resources = RenderResources::from_reload_snapshot(&snapshot, None);
        let mut r1440 = valkyria_render::HeadlessRenderer::new(2560, 1440, resources);
        r1440.mesh_and_upload_world(&world, valkyria_render::mesher::MesherOptions::default());
        run_scenario("S3_1225_CHUNKS_1440P_STILL", 2560, 1440, 200, false, &mut world, &mut session, &mut r1440);
        run_scenario("S3_1225_CHUNKS_1440P_ROTATE", 2560, 1440, 200, true, &mut world, &mut session, &mut r1440);
        // S4: F3 Open + 1440p!
        session.f3_debug_open = true;
        run_scenario("S4_1440P_F3_OPEN", 2560, 1440, 200, false, &mut world, &mut session, &mut r1440);
        session.f3_debug_open = false;
        // S6: Inventory Open + 3D Enchanted PaperDoll + PostDoll Tooltip on VkFast (1440p)!
        session.inventory.slots[5] = Some(make_enchanted_stack(310));
        session.inventory.slots[6] = Some(make_enchanted_stack(311));
        session.inventory.slots[7] = Some(make_enchanted_stack(312));
        session.inventory.slots[8] = Some(make_enchanted_stack(313));
        session.inventory.slots[36] = Some(make_enchanted_stack(276));
        session.set_screen(SessionScreen::Inventory);
        run_scenario("S6_INVENTORY_PAPERDOLL_1440P", 2560, 1440, 200, false, &mut world, &mut session, &mut r1440);
        session.set_screen(SessionScreen::None);
    }

    // --- Scenario S5: 120-Player Crowded PvP Combat (1440p) ---
    {
        let mut world = ClientWorld::generate_showcase(8);
        let mut session = make_session();
        for i in 0..120 {
            let id = 5000 + i;
            let gx = 8.0 + ((i % 15) as f64 - 7.0) * 1.8;
            let gz = 13.0 + (i / 15) as f64 * 2.0;
            let mut uuid = [0u8; 16];
            uuid[0] = (i + 10) as u8;
            uuid[1] = 0x99;
            session.entities.spawn_player(
                id,
                uuid,
                format!("PvP_{i}"),
                (gx * 32.0) as i32,
                (66.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
            );
            session
                .extended_entities
                .set_equipment(id, 0, Some(make_enchanted_stack(276)));
            session
                .extended_entities
                .set_equipment(id, 1, Some(make_enchanted_stack(313)));
            session
                .extended_entities
                .set_equipment(id, 2, Some(make_enchanted_stack(312)));
            session
                .extended_entities
                .set_equipment(id, 3, Some(make_enchanted_stack(311)));
            session
                .extended_entities
                .set_equipment(id, 4, Some(make_enchanted_stack(310)));
        }
        let resources = RenderResources::from_reload_snapshot(&snapshot, None);
        let mut r1440 = valkyria_render::HeadlessRenderer::new(2560, 1440, resources);
        r1440.mesh_and_upload_world(&world, valkyria_render::mesher::MesherOptions::default());
        run_scenario("S5_120_PVP_1440P", 2560, 1440, 200, true, &mut world, &mut session, &mut r1440);
    }

    // --- Scenario S7: BlocksMC 544-Entity Hub (120 Held-Item/Worn-Block ArmorStands + 24 Banners + 100 Players + 300 Holograms) ---
    {
        let mut world = ClientWorld::generate_showcase(8);
        let mut session = make_session();
        // 100 armored hub players
        for i in 0..100 {
            let id = 8000 + i;
            let gx = 8.0 + ((i % 20) as f64 - 9.5) * 1.6;
            let gz = 14.0 + (i / 20) as f64 * 2.0;
            let mut uuid = [0u8; 16];
            uuid[0] = (i + 1) as u8;
            uuid[1] = 0x77;
            session.entities.spawn_player(
                id,
                uuid,
                format!("HubPlayer_{i}"),
                (gx * 32.0) as i32,
                (66.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
            );
            session.extended_entities.set_equipment(id, 0, Some(make_enchanted_stack(276)));
            session.extended_entities.set_equipment(id, 4, Some(make_enchanted_stack(310)));
        }
        // 120 BlocksMC-style decorative ArmorStands holding swords/bows/blocks & wearing pumpkins/skulls/armor
        for i in 0..120 {
            let id = 8200 + i;
            let gx = 8.0 + ((i % 24) as f64 - 11.5) * 1.4;
            let gz = 12.0 + (i / 24) as f64 * 2.1;
            session.entities.spawn_object(
                id,
                78,
                (gx * 32.0) as i32,
                (66.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
                0,
                0,
                0,
            );
            let held = match i % 3 {
                0 => make_enchanted_stack(276), // enchanted diamond sword
                1 => ItemStack { item_id: 261, count: 1, damage: 0, nbt: None }, // bow
                _ => ItemStack { item_id: 1, count: 1, damage: 0, nbt: None }, // 3D stone block
            };
            session.extended_entities.set_equipment(id, 0, Some(held));
            if i % 2 == 0 {
                session.extended_entities.set_equipment(
                    id,
                    4,
                    Some(ItemStack { item_id: 86, count: 1, damage: 0, nbt: None }), // carved pumpkin
                );
            } else {
                session.extended_entities.set_equipment(id, 4, Some(make_enchanted_stack(310)));
            }
        }
        // 324 floating hologram ArmorStands (invisible with custom name)
        for i in 0..324 {
            let id = 8500 + i;
            let gx = 8.0 + ((i % 27) as f64 - 13.0) * 1.2;
            let gz = 14.0 + (i / 27) as f64 * 1.5;
            session.entities.spawn_object(
                id,
                78,
                (gx * 32.0) as i32,
                (68.5 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
                0,
                0,
                0,
            );
            if let Some(ent) = session.entities.get_mut(id) {
                ent.invisible = true;
                ent.custom_name = Some(format!("§e§lBEDWARS #{i}"));
                ent.custom_name_visible = true;
            }
        }
        // 24 standing Banners
        for i in 0..24 {
            let bx = 2 + (i % 12);
            let bz = 14 + (i / 12) * 3;
            world.set_block(bx, 66, bz, (176u16 << 4) | ((i as u16) & 15));
            session.tile_entities.insert(
                valkyria_core::BlockPos::new(bx, 66, bz),
                valkyria_world::tile_entity_store::TileEntityData::Banner {
                    base_color: (i % 16) as u8,
                    patterns: Vec::new(),
                },
            );
        }
        let resources = RenderResources::from_reload_snapshot(&snapshot, None);
        let mut r720 = valkyria_render::HeadlessRenderer::new(1280, 720, resources);
        r720.mesh_and_upload_world(&world, valkyria_render::mesher::MesherOptions::default());
        run_scenario("S7_BLOCKSMC_544_HUB_720P", 1280, 720, 150, false, &mut world, &mut session, &mut r720);

        // S8: BlocksMC 54-slot Server Selector Chest Menu open on top of the 544-entity hub!
        let mut selector = valkyria_inventory::OpenContainer::new(1, "minecraft:chest", "§6§lServer Selector", 54);
        for slot in 0..54 {
            selector.slots[slot] = Some(ItemStack {
                item_id: match slot % 4 {
                    0 => 276,
                    1 => 355,
                    2 => 368,
                    _ => 264,
                },
                count: ((slot % 16) + 1) as u8,
                damage: 0,
                nbt: None,
            });
        }
        session.set_screen(SessionScreen::from_container(selector));
        run_scenario("S8_BLOCKSMC_544_HUB_CHEST_720P", 1280, 720, 150, false, &mut world, &mut session, &mut r720);
    }

    // --- Scenarios S9 / S10 / S11: Real OptiFine / Iris Multi-Pass Shaderpacks on RTX 5080! ---
    {
        let tmp_sp = std::env::temp_dir().join(format!(
            "valkyria_bench_shaderpacks_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_sp);
        let sp_dir = tmp_sp.join("shaderpacks");
        let cache_dir = tmp_sp.join("cache");
        let zip_path =
            valkyria_render::shaderpack::reference_pack::ensure_builtin_reference_shaderpack(
                &sp_dir,
            )
            .expect("write benchmark reference shaderpack");
        let entry = valkyria_render::shaderpack::ShaderPackEntry {
            name: valkyria_render::shaderpack::reference_pack::REFERENCE_PACK_FILENAME
                .to_string(),
            path: zip_path,
            is_zip: true,
        };

        // Compile HIGH profile (2048 shadow map + 4-tap PCF + bloom + sun shafts + waving foliage)
        let mut high_ovr = std::collections::HashMap::new();
        high_ovr.insert("SHADOW_RES".to_string(), "2048".to_string());
        high_ovr.insert("SHADOW_SAMPLES".to_string(), "4".to_string());
        high_ovr.insert("BLOOM_ENABLED".to_string(), "true".to_string());
        high_ovr.insert("GODRAYS_ENABLED".to_string(), "true".to_string());
        high_ovr.insert("WAVING_PLANTS".to_string(), "true".to_string());
        valkyria_render::shaderpack::save_pack_options(&entry, &high_ovr)
            .expect("save HIGH profile");
        let pack_high = valkyria_render::shaderpack::load_and_compile_shader_pack(
            &entry,
            0,
            Some(&cache_dir),
        )
        .expect("compile Vibrant HIGH");

        // Compile LOW profile (512 shadow map + 1-tap shadow + no bloom/godrays -> max shader FPS!)
        let mut low_ovr = std::collections::HashMap::new();
        low_ovr.insert("SHADOW_RES".to_string(), "512".to_string());
        low_ovr.insert("SHADOW_SAMPLES".to_string(), "1".to_string());
        low_ovr.insert("BLOOM_ENABLED".to_string(), "false".to_string());
        low_ovr.insert("GODRAYS_ENABLED".to_string(), "false".to_string());
        low_ovr.insert("WAVING_PLANTS".to_string(), "false".to_string());
        valkyria_render::shaderpack::save_pack_options(&entry, &low_ovr)
            .expect("save LOW profile");
        let pack_low = valkyria_render::shaderpack::load_and_compile_shader_pack(
            &entry,
            0,
            Some(&cache_dir),
        )
        .expect("compile Vibrant LOW");

        // S9: 720p + 289 chunks + Vibrant HIGH
        let mut world_720 = ClientWorld::generate_showcase(8);
        let mut sess_720 = make_session();
        sess_720.shaders_active = true;
        sess_720.time_of_day = 3200;
        let res_720 = RenderResources::from_reload_snapshot(&snapshot, None);
        let mut r720 = valkyria_render::HeadlessRenderer::new(1280, 720, res_720);
        r720.mesh_and_upload_world(
            &world_720,
            valkyria_render::mesher::MesherOptions::default(),
        );
        r720.set_shader_pack(Some(pack_high.clone()))
            .expect("install Vibrant HIGH 720p");
        run_scenario(
            "S9_OPTIFINE_SHADERS_HIGH_720P",
            1280,
            720,
            150,
            true,
            &mut world_720,
            &mut sess_720,
            &mut r720,
        );
        drop(r720);

        // S10 & S11: 1440p + 1,225 chunks (RD 17) — Vibrant HIGH vs Vibrant LOW
        let mut world_1440 = ClientWorld::generate_showcase(17);
        let mut sess_1440 = make_session();
        sess_1440.shaders_active = true;
        sess_1440.time_of_day = 3200;
        let res_1440 = RenderResources::from_reload_snapshot(&snapshot, None);
        let mut r1440 = valkyria_render::HeadlessRenderer::new(2560, 1440, res_1440);
        r1440.mesh_and_upload_world(
            &world_1440,
            valkyria_render::mesher::MesherOptions::default(),
        );
        r1440
            .set_shader_pack(Some(pack_high.clone()))
            .expect("install Vibrant HIGH 1440p");
        run_scenario(
            "S10_OPTIFINE_SHADERS_HIGH_1440P",
            2560,
            1440,
            150,
            true,
            &mut world_1440,
            &mut sess_1440,
            &mut r1440,
        );
        r1440
            .set_shader_pack(Some(pack_low))
            .expect("install Vibrant LOW 1440p");
        run_scenario(
            "S11_OPTIFINE_SHADERS_LOW_1440P",
            2560,
            1440,
            150,
            true,
            &mut world_1440,
            &mut sess_1440,
            &mut r1440,
        );

        // S12: 120 Armored Enchanted PvP Players + Dynamic Entity Shadows + Vibrant HIGH (1440p)!
        let mut world_pvp_sh = ClientWorld::generate_showcase(8);
        let mut sess_pvp_sh = make_session();
        sess_pvp_sh.shaders_active = true;
        for i in 0..120 {
            let id = 9500 + i;
            let gx = 8.0 + ((i % 12) as f64 - 5.5) * 1.8;
            let gz = 14.0 + (i / 12) as f64 * 1.9;
            let mut uuid = [0u8; 16];
            uuid[0] = (i + 1) as u8;
            uuid[1] = 0x55;
            sess_pvp_sh.entities.spawn_player(
                id,
                uuid,
                format!("ShaderPvP_{i}"),
                (gx * 32.0) as i32,
                (66.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
            );
            sess_pvp_sh
                .extended_entities
                .set_equipment(id, 0, Some(make_enchanted_stack(276)));
            sess_pvp_sh
                .extended_entities
                .set_equipment(id, 1, Some(make_enchanted_stack(313)));
            sess_pvp_sh
                .extended_entities
                .set_equipment(id, 2, Some(make_enchanted_stack(312)));
            sess_pvp_sh
                .extended_entities
                .set_equipment(id, 3, Some(make_enchanted_stack(311)));
            sess_pvp_sh
                .extended_entities
                .set_equipment(id, 4, Some(make_enchanted_stack(310)));
        }
        sess_pvp_sh.time_of_day = 3200;
        let resources_pvp_sh = RenderResources::from_reload_snapshot(&snapshot, None);
        let mut r1440_pvp = valkyria_render::HeadlessRenderer::new(2560, 1440, resources_pvp_sh);
        r1440_pvp.mesh_and_upload_world(
            &world_pvp_sh,
            valkyria_render::mesher::MesherOptions::default(),
        );
        r1440_pvp
            .set_shader_pack(Some(pack_high.clone()))
            .expect("install Vibrant HIGH S12");
        run_scenario(
            "S12_OPTIFINE_SHADERS_120_PVP_1440P",
            2560,
            1440,
            120,
            false,
            &mut world_pvp_sh,
            &mut sess_pvp_sh,
            &mut r1440_pvp,
        );
        drop(r1440_pvp);

        // S13: Full 544-Entity BlocksMC Hub + 24 Banners + Dynamic Shadows + Vibrant HIGH (720p)!
        let mut world_hub_sh = ClientWorld::generate_showcase(8);
        let mut sess_hub_sh = make_session();
        sess_hub_sh.shaders_active = true;
        sess_hub_sh.time_of_day = 3200;
        for i in 0..100 {
            let id = 11000 + i;
            let gx = 8.0 + ((i % 20) as f64 - 9.5) * 1.6;
            let gz = 14.0 + (i / 20) as f64 * 2.0;
            let mut uuid = [0u8; 16];
            uuid[0] = (i + 1) as u8;
            uuid[1] = 0x77;
            sess_hub_sh.entities.spawn_player(
                id,
                uuid,
                format!("HubPlayer_{i}"),
                (gx * 32.0) as i32,
                (66.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
            );
            sess_hub_sh.extended_entities.set_equipment(id, 0, Some(make_enchanted_stack(276)));
            sess_hub_sh.extended_entities.set_equipment(id, 4, Some(make_enchanted_stack(310)));
        }
        for i in 0..120 {
            let id = 11200 + i;
            let gx = 8.0 + ((i % 24) as f64 - 11.5) * 1.4;
            let gz = 12.0 + (i / 24) as f64 * 2.1;
            sess_hub_sh.entities.spawn_object(
                id, 78,
                (gx * 32.0) as i32, (66.0 * 32.0) as i32, (gz * 32.0) as i32,
                0, 0, 0, 0, 0,
            );
            let held = match i % 3 {
                0 => make_enchanted_stack(276),
                1 => ItemStack { item_id: 261, count: 1, damage: 0, nbt: None },
                _ => ItemStack { item_id: 1, count: 1, damage: 0, nbt: None },
            };
            sess_hub_sh.extended_entities.set_equipment(id, 0, Some(held));
            if i % 2 == 0 {
                sess_hub_sh.extended_entities.set_equipment(
                    id, 4,
                    Some(ItemStack { item_id: 86, count: 1, damage: 0, nbt: None }),
                );
            } else {
                sess_hub_sh.extended_entities.set_equipment(id, 4, Some(make_enchanted_stack(310)));
            }
        }
        for i in 0..324 {
            let id = 11500 + i;
            let gx = 8.0 + ((i % 27) as f64 - 13.0) * 1.2;
            let gz = 14.0 + (i / 27) as f64 * 1.5;
            sess_hub_sh.entities.spawn_object(
                id, 78,
                (gx * 32.0) as i32, (68.5 * 32.0) as i32, (gz * 32.0) as i32,
                0, 0, 0, 0, 0,
            );
            if let Some(ent) = sess_hub_sh.entities.get_mut(id) {
                ent.invisible = true;
                ent.custom_name = Some(format!("§e§lBEDWARS #{i}"));
                ent.custom_name_visible = true;
            }
        }
        for i in 0..24 {
            let bx = 2 + (i % 12);
            let bz = 14 + (i / 12) * 3;
            world_hub_sh.set_block(bx, 66, bz, (176u16 << 4) | ((i as u16) & 15));
            sess_hub_sh.tile_entities.insert(
                valkyria_core::BlockPos::new(bx, 66, bz),
                valkyria_world::tile_entity_store::TileEntityData::Banner {
                    base_color: (i % 16) as u8,
                    patterns: Vec::new(),
                },
            );
        }
        let resources_hub_sh = RenderResources::from_reload_snapshot(&snapshot, None);
        let mut r720_hub_sh = valkyria_render::HeadlessRenderer::new(1280, 720, resources_hub_sh);
        r720_hub_sh.mesh_and_upload_world(
            &world_hub_sh,
            valkyria_render::mesher::MesherOptions::default(),
        );
        r720_hub_sh
            .set_shader_pack(Some(pack_high.clone()))
            .expect("install Vibrant HIGH S13");
        run_scenario(
            "S13_OPTIFINE_SHADERS_544_HUB_720P",
            1280,
            720,
            120,
            false,
            &mut world_hub_sh,
            &mut sess_hub_sh,
            &mut r720_hub_sh,
        );
        drop(r720_hub_sh);

        // S14: 1,750 TNT Crater Dropped Blocks/Items + 960 Particles + Dynamic Shadows + Vibrant HIGH (720p)!
        let mut world_tnt_sh = ClientWorld::generate_showcase(6);
        let mut sess_tnt_sh = make_session();
        sess_tnt_sh.shaders_active = true;
        sess_tnt_sh.time_of_day = 3200;
        let block_ids_sh = [1i16, 2, 3, 4, 5, 12, 13, 17, 18, 24, 45, 48, 49, 87, 98];
        let flat_ids_sh = [263i16, 264, 265, 266, 276, 280, 297, 322, 331, 348, 364, 388];
        for i in 0..1750 {
            let id = 14000 + i;
            let gx = 4.0 + ((i % 40) as f64) * 0.45;
            let gz = 10.0 + ((i / 40) as f64) * 0.45;
            sess_tnt_sh.entities.spawn_object(
                id,
                2,
                (gx * 32.0) as i32,
                (66.1 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
                0,
                0,
                0,
            );
            let stack = if i < 1500 {
                ItemStack {
                    item_id: block_ids_sh[(i as usize) % block_ids_sh.len()],
                    count: ((i % 5) + 1) as u8,
                    damage: 0,
                    nbt: None,
                }
            } else if i < 1700 {
                ItemStack {
                    item_id: flat_ids_sh[(i as usize) % flat_ids_sh.len()],
                    count: 1,
                    damage: 0,
                    nbt: None,
                }
            } else {
                make_enchanted_stack(276)
            };
            sess_tnt_sh.extended_entities.apply_metadata_with_kind(
                id,
                &EntityKind::Item,
                &[MetadataEntry {
                    index: 10,
                    value: MetadataValue::ItemStack(Some(stack)),
                }],
            );
        }
        for i in 0..15 {
            let bx = 6 + (i % 5);
            let bz = 14 + (i / 5);
            sess_tnt_sh.particles.spawn_block_break(
                [bx as f32 + 0.5, 66.5, bz as f32 + 0.5],
                [0.0, 0.0, 1.0 / 16.0, 1.0 / 16.0],
                [1.0, 1.0, 1.0],
            );
        }
        let resources_tnt_sh = RenderResources::from_reload_snapshot(&snapshot, None);
        let mut r720_tnt_sh = valkyria_render::HeadlessRenderer::new(1280, 720, resources_tnt_sh);
        r720_tnt_sh.mesh_and_upload_world(
            &world_tnt_sh,
            valkyria_render::mesher::MesherOptions::default(),
        );
        r720_tnt_sh
            .set_shader_pack(Some(pack_high))
            .expect("install Vibrant HIGH S14");
        run_scenario(
            "S14_OPTIFINE_SHADERS_1750_TNT_ITEMS",
            1280,
            720,
            120,
            false,
            &mut world_tnt_sh,
            &mut sess_tnt_sh,
            &mut r720_tnt_sh,
        );
        let _ = std::fs::remove_dir_all(&tmp_sp);
    }

    // --- Scenario S15: Crowded Hypixel Lobby Torture (550 ents + 775 TEs w/ custom skulls & banners + 3,000 cosmetic particles @ 1440p!) ---
    {
        let mut world = ClientWorld::generate_showcase(8);
        let mut session = make_session();
        let mut next_id = 5000i32;
        // 50 armored players
        for i in 0..50 {
            let id = next_id;
            next_id += 1;
            let gx = 8.0 + ((i % 10) as f64 - 5.0) * 2.4;
            let gz = 14.0 + (i / 10) as f64 * 2.5;
            let mut uuid = [0u8; 16];
            uuid[0] = (i + 1) as u8;
            uuid[15] = 0x77;
            session.entities.spawn_player(
                id,
                uuid,
                format!("LobbyPlayer{i}"),
                (gx * 32.0) as i32,
                (66.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
            );
            session
                .extended_entities
                .set_equipment(id, 0, Some(make_enchanted_stack(276)));
            session
                .extended_entities
                .set_equipment(id, 3, Some(make_enchanted_stack(311)));
        }
        // 500 invisible hologram ArmorStands (matching Hypixel lobby counts)
        for i in 0..500 {
            let id = next_id;
            next_id += 1;
            let gx = 8.0 + ((i % 25) as f64 - 12.0) * 1.4;
            let gz = 12.0 + (i / 25) as f64 * 1.3;
            let ent = session.entities.spawn_object(
                id,
                78,
                (gx * 32.0) as i32,
                (68.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
                0,
                0,
                0,
            );
            ent.invisible = true;
            if i < 170 {
                ent.custom_name = Some(format!("§b§lHypixel Holo #{i}"));
                ent.custom_name_visible = true;
            }
        }
        // 775 TileEntities: 300 custom-base64 skulls, 175 banners, 150 signs, 150 chests!
        for i in 0..775i32 {
            let bx = -16 + (i % 48);
            let bz = 12 + (i / 48) * 2;
            let bp = BlockPos::new(bx, 66, bz);
            match i % 5 {
                0 | 1 => {
                    world.set_block(bp.x, bp.y, bp.z, (144 << 4) | 1);
                    session.tile_entities.insert(
                        bp,
                        TileEntityData::Skull {
                            skull_type: 3,
                            rotation: (i & 15) as u8,
                            owner_name: Some(format!("Head{i}")),
                            owner_id: None,
                            owner_textures_b64: Some(
                                "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvYWFhYmJiY2NjZGRkIn19fQ=="
                                    .to_owned(),
                            ),
                        },
                    );
                }
                2 => {
                    world.set_block(bp.x, bp.y, bp.z, (176 << 4) | 8);
                    session.tile_entities.insert(
                        bp,
                        TileEntityData::Banner {
                            base_color: (i % 16) as u8,
                            patterns: vec![("bs".to_owned(), 15), ("ts".to_owned(), 4)],
                        },
                    );
                }
                3 => {
                    world.set_block(bp.x, bp.y, bp.z, (63 << 4) | 8);
                    session.tile_entities.insert(
                        bp,
                        TileEntityData::Sign {
                            lines: [
                                "HYPIXEL".to_owned(),
                                format!("Lobby #{i}"),
                                "BedWars".to_owned(),
                                "Play Now!".to_owned(),
                            ],
                        },
                    );
                }
                _ => {
                    world.set_block(bp.x, bp.y, bp.z, (54 << 4) | 3);
                    session.tile_entities.insert(
                        bp,
                        TileEntityData::Chest {
                            is_trapped: false,
                            num_players_using: 0,
                            lid_angle: 0.0,
                            prev_lid_angle: 0.0,
                        },
                    );
                }
            }
        }
        // 3,000 Hypixel lobby cosmetic particles!
        for i in 0..3000 {
            let px = 8.0 + ((i % 60) as f32 - 30.0) * 0.4;
            let py = 66.5 + ((i % 10) as f32) * 0.35;
            let pz = 14.0 + ((i / 60) as f32) * 0.4;
            let kind = match i % 3 {
                0 => valkyria_particles::vanilla_particles::EnumParticleTypes::Flame,
                1 => valkyria_particles::vanilla_particles::EnumParticleTypes::Redstone,
                _ => valkyria_particles::vanilla_particles::EnumParticleTypes::Portal,
            };
            session
                .vanilla_particles
                .spawn_particle(kind, [px, py, pz], [0.02, 0.04, 0.02], &[]);
        }
        let resources = RenderResources::from_reload_snapshot(&snapshot, None);
        let mut r1440 = valkyria_render::HeadlessRenderer::new(2560, 1440, resources);
        r1440.mesh_and_upload_world(&world, valkyria_render::mesher::MesherOptions::default());
        run_scenario(
            "S15_HYPIXEL_LOBBY_775_TES_3000_PARTICLES_1440P",
            2560,
            1440,
            200,
            false,
            &mut world,
            &mut session,
            &mut r1440,
        );
        // --- Scenario S16: Hypixel BedWars Mega-Lobby w/ 105 End Portals + 40 Custom-Head ArmorStands + Remote Block Crack @ 1440p! ---
        for i in 0..105i32 {
            let px = 2 + (i % 15);
            let pz = 18 + (i / 15);
            session.end_portals.insert(BlockPos::new(px, 66, pz));
        }
        for i in 0..40 {
            let id = next_id;
            next_id += 1;
            let gx = 4.0 + ((i % 10) as f64 - 5.0) * 1.6;
            let gz = 14.0 + (i / 10) as f64 * 1.6;
            let ent = session.entities.spawn_object(
                id,
                78,
                (gx * 32.0) as i32,
                (67.0 * 32.0) as i32,
                (gz * 32.0) as i32,
                0,
                0,
                0,
                0,
                0,
            );
            ent.invisible = true;
            let mut skull_nbt = valkyria_nbt::NbtCompound::new();
            let mut owner = valkyria_nbt::NbtCompound::new();
            owner.insert(
                "Name",
                valkyria_nbt::NbtTag::String(format!("CustomStand{i}")),
            );
            let mut props = valkyria_nbt::NbtCompound::new();
            let mut tex_entry = valkyria_nbt::NbtCompound::new();
            tex_entry.insert(
                "Value",
                valkyria_nbt::NbtTag::String(
                    "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvYWFhYmJiY2NjZGRkIn19fQ=="
                        .to_owned(),
                ),
            );
            props.insert(
                "textures",
                valkyria_nbt::NbtTag::List(vec![
                    valkyria_nbt::NbtTag::Compound(tex_entry),
                ]),
            );
            owner.insert(
                "Properties",
                valkyria_nbt::NbtTag::Compound(props),
            );
            skull_nbt.insert(
                "SkullOwner",
                valkyria_nbt::NbtTag::Compound(owner),
            );
            session.extended_entities.set_equipment(
                id,
                4,
                Some(valkyria_protocol::ItemStack {
                    item_id: 397,
                    count: 1,
                    damage: 3,
                    nbt: Some(skull_nbt),
                }),
            );
        }
        // Simulate a remote player punching a stone block in the lobby (previously busted the 775-TE snapshot!)
        session
            .remote_cracks
            .insert(999_001, (BlockPos::new(0, 64, 0), 4, 200));
        run_scenario(
            "S16_HYPIXEL_BW_LOBBY_END_PORTALS_CUSTOM_HEADS_1440P",
            2560,
            1440,
            200,
            false,
            &mut world,
            &mut session,
            &mut r1440,
        );
    }
}
