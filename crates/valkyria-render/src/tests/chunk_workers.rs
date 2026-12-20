use super::*;

#[test]
fn background_chunk_mesh_worker_matches_sync_mesh_and_discards_stale_revisions() {
    let mut world = ClientWorld::new();
    // Build a small 2-chunk scene spanning a chunk border (x = 15 & x = 16)
    world.apply_block_change(15, 64, 4, valkyria_world::blocks::STONE);
    world.apply_block_change(16, 64, 4, valkyria_world::blocks::STONE);
    world.apply_block_change(8, 65, 8, valkyria_world::blocks::GLASS);

    let atlas = Arc::new(BlockAtlas {
        width: 16,
        height: 16,
        tile_size: 16,
        grid_cols: 1,
        rgba: vec![255u8; 16 * 16 * 4],
        tiles: HashMap::new(),
    });

    let cp = ChunkPos::new(0, 0);
    let snap = ChunkSnapshot::from_world(&world, cp, 1).expect("snapshot chunk (0,0)");
    assert_eq!(snap.column_count(), 2); // center (0,0) + east neighbor (1,0)

    let expected = crate::mesher::mesh_chunk_with_baked(&world, cp, &atlas, None);
    let mut worker = ChunkMeshWorker::spawn(atlas.clone(), None);
    assert!(worker.submit(&world, cp));

    let completed = worker
        .recv_ready_timeout(Duration::from_secs(5))
        .expect("worker should finish meshing chunk (0,0)");
    assert_eq!(completed.pos, cp);
    assert_eq!(completed.mesh.opaque_verts.len(), expected.opaque_verts.len());
    assert_eq!(completed.mesh.opaque_indices.len(), expected.opaque_indices.len());
    assert_eq!(completed.mesh.trans_verts.len(), expected.trans_verts.len());
    assert_eq!(completed.mesh.trans_indices.len(), expected.trans_indices.len());
    assert_eq!(worker.in_flight_count(), 0);

    // Superseding an in-flight chunk discards stale results cleanly
    assert!(worker.submit(&world, cp));
    worker.mark_superseded(cp);
    assert_eq!(worker.in_flight_count(), 0);
    assert!(
        worker.recv_ready_timeout(Duration::from_millis(80)).is_none(),
        "superseded mesh revision must be discarded"
    );

    // Player immediate chunk detection works across negative & positive coordinates
    assert_eq!(player_chunk_pos(DVec3::new(0.5, 64.0, 15.9)), ChunkPos::new(0, 0));
    assert_eq!(player_chunk_pos(DVec3::new(-0.1, 64.0, -16.1)), ChunkPos::new(-1, -2));
}

#[test]
fn chunk_mesh_worker_rapid_clear_three_times_never_stalls_pending_jobs_and_delivers_final_gen() {
    let mut world = ClientWorld::new();
    let mut chunk_positions = Vec::new();
    for cz in 0..12 {
        for cx in 0..16 {
            world.apply_block_change(cx * 16 + 4, 64, cz * 16 + 4, valkyria_world::blocks::STONE);
            world.apply_block_change(cx * 16 + 5, 65, cz * 16 + 5, valkyria_world::blocks::OAK_LEAVES);
            chunk_positions.push(ChunkPos::new(cx, cz));
        }
    }
    assert_eq!(chunk_positions.len(), MAX_IN_FLIGHT_MESH_JOBS);

    let atlas = Arc::new(BlockAtlas {
        width: 16,
        height: 16,
        tile_size: 16,
        grid_cols: 1,
        rgba: vec![255u8; 16 * 16 * 4],
        tiles: HashMap::new(),
    });
    let mut worker = ChunkMeshWorker::spawn_with_options(atlas, None, true, true);

    // Saturate queue and call clear() 3 times in a row (simulating rapid Fancy -> Fast -> Fancy / F3+A)
    for cycle in 0..3 {
        let fancy = cycle % 2 == 0;
        let _ = worker.set_mesh_options(fancy, fancy);
        for &cp in &chunk_positions {
            assert!(
                worker.submit(&world, cp),
                "submit must succeed immediately at start of reload cycle {cycle}"
            );
        }
        worker.clear();
        assert_eq!(
            worker.queued_job_count(),
            0,
            "clear() cycle {cycle} must reset current-generation queued_job_count to 0 immediately"
        );
        assert_eq!(worker.in_flight_count(), 0);
        assert_eq!(worker.tracked_revision_count(), 0);
    }

    // Now submit the final generation's chunks and verify every single one is delivered cleanly!
    let final_chunks = &chunk_positions[..6];
    for &cp in final_chunks {
        assert!(
            worker.submit(&world, cp),
            "final generation submit for {cp:?} must never be blocked by stale pending jobs"
        );
    }

    let mut received = HashSet::new();
    while received.len() < final_chunks.len() {
        let done = worker
            .recv_ready_timeout(Duration::from_secs(5))
            .expect("final generation chunk mesh must arrive without stalling");
        assert!(
            !done.mesh.opaque_verts.is_empty(),
            "delivered chunk {:?} should contain terrain vertices",
            done.pos
        );
        received.insert(done.pos);
    }
    assert_eq!(received.len(), final_chunks.len());
    assert_eq!(worker.in_flight_count(), 0);
    assert_eq!(worker.queued_job_count(), 0);
}

#[test]
fn multi_threaded_chunk_mesh_worker_pool_meshes_in_parallel_and_matches_sync() {
    let world = ClientWorld::generate_showcase(4); // 9×9 = 81 realistic terrain chunks
    let atlas = Arc::new(BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: vec![255u8; 64 * 64 * 4],
        tiles: HashMap::new(),
    });
    let mut worker = ChunkMeshWorker::spawn(atlas.clone(), None);
    assert!(
        worker.worker_thread_count() >= 2,
        "ChunkMeshWorker must run multi-threaded pool (>= 2 workers), got {}",
        worker.worker_thread_count()
    );

    let positions: Vec<ChunkPos> = world.chunks.keys().copied().collect();
    for &cp in &positions {
        assert!(worker.submit(&world, cp));
    }
    let mut completed = HashMap::new();
    while completed.len() < positions.len() {
        let done = worker
            .recv_ready_timeout(Duration::from_secs(10))
            .expect("multi-threaded worker pool must complete all 81 showcase chunks");
        completed.insert(done.pos, done.mesh);
    }
    assert_eq!(worker.queued_job_count(), 0);
    assert_eq!(worker.in_flight_count(), 0);

    // Verify exact bit-for-bit parity against synchronous `mesh_chunk_with_colormaps` on center chunk!
    let sync_center = mesh_chunk_with_colormaps(
        &world,
        ChunkPos::new(0, 0),
        &atlas,
        None,
        MesherOptions::default(),
        None,
    );
    let async_center = completed.get(&ChunkPos::new(0, 0)).unwrap();
    assert_eq!(async_center.opaque_verts.len(), sync_center.opaque_verts.len());
    assert_eq!(async_center.opaque_indices, sync_center.opaque_indices);
    assert_eq!(async_center.cutout_indices, sync_center.cutout_indices);
    assert_eq!(async_center.trans_indices, sync_center.trans_indices);
    for sy in 0..16 {
        assert_eq!(
            async_center.sections[sy].visibility,
            sync_center.sections[sy].visibility
        );
    }
}

#[test]
fn visgraph_bfs_occlusion_culls_sealed_underground_cave_and_behind_camera_chunks() {
    let atlas = BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: vec![255u8; 64 * 64 * 4],
        tiles: HashMap::new(),
    };
    let resources = fallback_render_resources(atlas.clone(), fallback_gui_textures());
    let mut gpu = GpuState::new_offscreen(256, 256, &resources);
    let mut world = ClientWorld::new();
    // Build a 3×3 solid world floor from y=32..64 (completely seals sections 2 and 3!)
    // plus a hollow cave room deep underground at y=16..24 (section 1) that is 100% hidden
    // from a surface player standing at y=66!
    for cz in -1i32..=1 {
        for cx in -1i32..=1 {
            for lx in 0..16 {
                for lz in 0..16 {
                    let wx = cx * 16 + lx;
                    let wz = cz * 16 + lz;
                    for y in 32..64 {
                        world.set_block(wx, y, wz, valkyria_world::blocks::STONE);
                    }
                    // Buried cave roof/floor at y=16 and y=24 inside section 1
                    world.set_block(wx, 16, wz, valkyria_world::blocks::STONE);
                    world.set_block(wx, 24, wz, valkyria_world::blocks::STONE);
                }
            }
        }
    }
    // Also add a chunk strictly behind the camera at cz = -3
    for lx in 0..16 {
        for lz in 0..16 {
            world.set_block(lx, 63, -48 + lz, valkyria_world::blocks::STONE);
        }
    }
    for &cp in world.chunks.keys() {
        let m = mesh_chunk(&world, cp, &atlas);
        gpu.upload_chunk(cp, &m);
    }

    // Camera on surface at (8, 66, 8) looking straight South (+Z, yaw_rad = FRAC_PI_2)
    let cam = Camera {
        pos: DVec3::new(8.0, 66.0, 8.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        fov_deg: 70.0,
    };
    let frustum = Frustum::from_view_proj(cam.view_proj(1.0, 512.0));
    let (vis_chunks, _) = gpu.collect_visible_terrain_sections(cam.pos.as_vec3(), &frustum, None);
    assert!(vis_chunks > 0, "surface chunks ahead of camera must be visible");

    // Behind-camera chunk (0, -3) must be 100% frustum-culled!
    let behind_slot = *gpu.chunk_slot_map.get(&ChunkPos::new(0, -3)).unwrap();
    let behind_op = gpu.chunk_slots[behind_slot as usize].as_ref().unwrap().opaque.unwrap();
    assert!(
        !gpu.slab_solid_cmds[behind_op.slab as usize]
            .iter()
            .any(|c| c.base_vertex == behind_op.vert_offset as i32),
        "chunk behind camera must be culled"
    );

    // Underground cave section 1 in center chunk (0, 0) must be 100% VisGraph-occlusion-culled!
    let center_slot = *gpu.chunk_slot_map.get(&ChunkPos::new(0, 0)).unwrap();
    let center_chunk = gpu.chunk_slots[center_slot as usize].as_ref().unwrap();
    let center_op = center_chunk.opaque.unwrap();
    let center_sec1 = center_chunk.sections[1];
    assert!(center_sec1.opaque_end > center_sec1.opaque_start);
    let sec1_start = center_op.idx_offset + center_sec1.opaque_start;
    let sec1_end = center_op.idx_offset + center_sec1.opaque_end;
    assert!(
        !gpu.slab_solid_cmds[center_op.slab as usize].iter().any(|c| {
            c.base_vertex == center_op.vert_offset as i32
                && c.first_index < sec1_end
                && (c.first_index + c.index_count) > sec1_start
        }),
        "sealed underground cave section 1 must be VisGraph-culled from surface camera!"
    );
}

#[test]
fn bfs_cull_avx2_matches_scalar_100_percent() {
    let grid_min_x = -32;
    let grid_min_z = -32;
    let grid_w = 65usize;
    let grid_d = 65usize;
    let mut scalar = vec![0u8; grid_w * grid_d];
    let mut fast = vec![0u8; grid_w * grid_d];

    for angle_idx in 0..12 {
        let yaw = (angle_idx as f32) * 0.523_598_8;
        let pitch = match angle_idx % 3 {
            0 => -0.2,
            1 => 0.35,
            _ => -0.85,
        };
        let cam = Camera {
            pos: DVec3::new(
                8.0 + (angle_idx as f64) * 3.7,
                72.5,
                8.0 - (angle_idx as f64) * 2.3,
            ),
            yaw,
            pitch,
            fov_deg: 70.0,
        };
        let frustum = Frustum::from_view_proj(cam.view_proj(16.0 / 9.0, 768.0));
        let max_dist = if angle_idx % 2 == 0 {
            Some(512.0f32 * 512.0)
        } else {
            None
        };
        frustum.classify_columns_grid_scalar(
            grid_min_x,
            grid_min_z,
            grid_w,
            grid_d,
            64.0,
            64.0,
            cam.pos.as_vec3(),
            max_dist,
            &mut scalar,
        );
        frustum.classify_columns_grid(
            grid_min_x,
            grid_min_z,
            grid_w,
            grid_d,
            64.0,
            64.0,
            cam.pos.as_vec3(),
            max_dist,
            &mut fast,
        );
        assert_eq!(
            fast, scalar,
            "AVX2 column frustum classification diverged from scalar at angle_idx={angle_idx}"
        );
    }
}
