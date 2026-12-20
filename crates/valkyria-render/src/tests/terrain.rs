use super::*;

#[test]
fn gpu_greedy_meshing_matches_standard_and_reduces_triangles() {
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

    // Build a rich hub-like 2x2 chunk scene: stonebrick castle wall, oak planks plaza,
    // horizontal logs (UV rotated!), grass + grass_side_overlay, Fancy oak leaves (cutout),
    // water pool (translucent), torches + AO corners + prismarine (animated flipbook!).
    let mut world = ClientWorld::new();
    for cz in 0..2 {
        for cx in 0..2 {
            let mut col = valkyria_world::ChunkColumn::new(ChunkPos::new(cx, cz));
            for z in 0..16 {
                for x in 0..16 {
                    let wx = cx * 16 + x as i32;
                    let wz = cz * 16 + z as i32;
                    col.set_block(x, 62, z, 1 << 4); // Stone sub-layer
                    if (10..=15).contains(&wx) && (10..=15).contains(&wz) {
                        col.set_block(x, 63, z, 9 << 4); // Still water (translucent)
                    } else if wx < 16 && wz < 16 {
                        col.set_block(x, 63, z, 5 << 4); // Oak planks floor
                    } else {
                        col.set_block(x, 63, z, 2 << 4); // Grass block (with side overlay!)
                    }
                    // Castle wall in stonebrick (`98:0`) + sea lantern (`169:0`) + horizontal log (`17:4`)
                    if wz == 22 && (2..=26).contains(&wx) {
                        for y in 64..74 {
                            let st = if y == 68 && (wx % 4 == 0) {
                                169 << 4 // Sea lantern (animated!)
                            } else if y == 70 {
                                (17 << 4) | 4 // X-axis horizontal oak log (rotated UV!)
                            } else {
                                98 << 4 // Stonebrick
                            };
                            col.set_block(x, y, z, st);
                        }
                    }
                    // Fancy oak leaves canopy (cutout full-cube greedy!)
                    if (18..=25).contains(&wx) && (6..=13).contains(&wz) {
                        for y in 66..69 {
                            col.set_block(x, y, z, 18 << 4);
                        }
                    }
                }
            }
            world.chunks.insert(ChunkPos::new(cx, cz), col);
        }
    }
    for wx in (4..=24).step_by(4) {
        valkyria_world::lighting::relight_at(&mut world, wx, 68, 22);
    }

    let opts_std = MesherOptions {
        fancy_leaves: true,
        ao_enabled: true,
        block_alternatives: true,
        greedy_enabled: false,
    };
    let opts_greedy = MesherOptions {
        fancy_leaves: true,
        ao_enabled: true,
        block_alternatives: true,
        greedy_enabled: true,
    };

    let mut std_op_tris = 0usize;
    let mut std_cu_tris = 0usize;
    let mut gr_op_tris = 0usize;
    let mut gr_cu_tris = 0usize;
    let mut gr_gop_tris = 0usize;
    let mut gr_gcu_tris = 0usize;
    let mut std_meshes = Vec::new();
    let mut greedy_meshes = Vec::new();
    for cz in 0..2 {
        for cx in 0..2 {
            let cp = ChunkPos::new(cx, cz);
            let m_std = mesher::mesh_chunk_with_settings(&world, cp, &atlas, None, opts_std);
            let m_gr = mesher::mesh_chunk_with_settings(&world, cp, &atlas, None, opts_greedy);
            std_op_tris += m_std.opaque_indices.len() / 3;
            std_cu_tris += m_std.cutout_indices.len() / 3;
            gr_op_tris += m_gr.opaque_indices.len() / 3;
            gr_cu_tris += m_gr.cutout_indices.len() / 3;
            gr_gop_tris += m_gr.greedy_opaque_quads.len() * 2;
            gr_gcu_tris += m_gr.greedy_cutout_quads.len() * 2;
            std_meshes.push((cp, m_std));
            greedy_meshes.push((cp, m_gr));
        }
    }
    let std_tris = std_op_tris + std_cu_tris;
    let greedy_tris = gr_op_tris + gr_cu_tris + gr_gop_tris + gr_gcu_tris;
    let reduction_pct = 100.0 * (1.0 - (greedy_tris as f64) / (std_tris.max(1) as f64));
    eprintln!(
        "GREEDY_MESH_REDUCTION: std={} (op={}, cu={}) -> greedy={} (op={}, cu={}, gop={}, gcu={}) ({:.1}% fewer tris)",
        std_tris, std_op_tris, std_cu_tris, greedy_tris, gr_op_tris, gr_cu_tris, gr_gop_tris, gr_gcu_tris, reduction_pct
    );
    assert!(
        gr_gop_tris > 0 && gr_gcu_tris > 0 && greedy_tris < std_tris,
        "Expected greedy meshing to emit greedy solid & cutout quads and reduce triangles: {} -> {}",
        std_tris,
        greedy_tris
    );

    let mut gpu = GpuState::new_offscreen(512, 320, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    gpu.fixed_elapsed_ms = Some(42_000);
    let cam = Camera {
        pos: DVec3::new(6.5, 70.5, 4.5),
        yaw: 0.42,
        pitch: -0.25,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];
    let mut ex = FrameExtras::default();

    // Render Standard (non-greedy) on VkFast
    for (cp, m) in &std_meshes {
        gpu.upload_chunk(*cp, m);
    }
    let (_, vk_std) = gpu
        .render_to_rgba_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[])
        .expect("VkFast standard render");

    // Render Greedy on BOTH VkFast and wgpu
    gpu.clear_chunks();
    for (cp, m) in &greedy_meshes {
        gpu.upload_chunk(*cp, m);
    }
    let (_, vk_greedy) = gpu
        .render_to_rgba_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[])
        .expect("VkFast greedy render");
    let (_, wgpu_greedy) = gpu
        .render_to_rgba(&cam, &ex, &atlas, noon, lm_uv, &[])
        .expect("wgpu greedy render");

    let diff_vk_vs_wgpu = compare_frames(&wgpu_greedy, &vk_greedy);
    let diff_greedy_vs_std = compare_frames(&vk_std, &vk_greedy);
    eprintln!(
        "GREEDY_VK_VS_WGPU: mse={:.6} max_abs_diff={} diff_frac={:.6}",
        diff_vk_vs_wgpu.mse, diff_vk_vs_wgpu.max_abs_diff, diff_vk_vs_wgpu.diff_pixel_fraction
    );
    let mut non_edge_diffs = 0usize;
    for py in 0..320usize {
        for px in 0..512usize {
            let i = (py * 512 + px) * 4;
            let g = &vk_greedy[i..i + 4];
            let s = &vk_std[i..i + 4];
            let ch_diff = (g[0] as i32 - s[0] as i32)
                .abs()
                .max((g[1] as i32 - s[1] as i32).abs())
                .max((g[2] as i32 - s[2] as i32).abs());
            if ch_diff > 2 {
                // Check if any 3x3 neighbor in `vk_std` matches `g` within 2 LSB (sub-texel
                // nearest-neighbor boundary shift caused by 2D atlas 0.01-texel UV inset).
                let mut matched_neighbor = false;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let nx = (px as i32 + dx).clamp(0, 511) as usize;
                        let ny = (py as i32 + dy).clamp(0, 319) as usize;
                        let ni = (ny * 512 + nx) * 4;
                        let ns = &vk_std[ni..ni + 4];
                        let nd = (g[0] as i32 - ns[0] as i32)
                            .abs()
                            .max((g[1] as i32 - ns[1] as i32).abs())
                            .max((g[2] as i32 - ns[2] as i32).abs());
                        if nd <= 3 {
                            matched_neighbor = true;
                        }
                    }
                }
                if !matched_neighbor {
                    if non_edge_diffs < 8 {
                        eprintln!(
                            "  NON_EDGE_DIFF ({px},{py}): std={s:?} greedy={g:?}"
                        );
                    }
                    non_edge_diffs += 1;
                }
            }
        }
    }
    eprintln!(
        "GREEDY_VS_STANDARD: mse={:.6} max_abs_diff={} diff_frac={:.6} non_edge_diffs={}",
        diff_greedy_vs_std.mse,
        diff_greedy_vs_std.max_abs_diff,
        diff_greedy_vs_std.diff_pixel_fraction,
        non_edge_diffs
    );
    assert_eq!(
        diff_vk_vs_wgpu.max_abs_diff, 0,
        "VkFast greedy must match wgpu greedy bit-for-bit!"
    );
    // On the wide minified view, `Texture2DArray` intentionally applies 16× Anisotropic
    // Trilinear filtering + `CUTOUT_MIPPED` leaves (eliminating distant shimmer), whereas
    // standard 2D atlas uses `NEAREST` + unmipped leaves, so close-up pixel-exact parity is
    // enforced strictly below (`close_non_edge == 0`) while the wide view bounds overall MSE.
    assert!(
        diff_greedy_vs_std.mse < 250.0,
        "Greedy Texture2DArray wide view diverged unexpectedly from standard 2D atlas: mse={:.6} frac={:.6}",
        diff_greedy_vs_std.mse,
        diff_greedy_vs_std.diff_pixel_fraction,
    );

    // Close-up view directly facing the stonebrick + horizontal log + sea lantern wall (`z = 22`)
    // (verifies exact UV orientation, horizontal log rotation, and zero non-edge divergence!):
    let (yaw_pos_z, pitch0) = mc_yaw_pitch_to_camera(0.0, 0.0);
    let cam_close = Camera {
        pos: DVec3::new(14.037, 69.031, 16.5),
        yaw: yaw_pos_z,
        pitch: pitch0,
        fov_deg: 70.0,
    };
    let (_, vk_close_greedy) = gpu
        .render_to_rgba_vk_fast(&cam_close, &ex, &atlas, noon, lm_uv, &[])
        .expect("VkFast close greedy");
    gpu.clear_chunks();
    for (cp, m) in &std_meshes {
        gpu.upload_chunk(*cp, m);
    }
    let (_, vk_close_std) = gpu
        .render_to_rgba_vk_fast(&cam_close, &ex, &atlas, noon, lm_uv, &[])
        .expect("VkFast close std");
    let close_diff = compare_frames(&vk_close_std, &vk_close_greedy);
    let mut close_non_edge = 0usize;
    for py in 0..320usize {
        for px in 0..512usize {
            let i = (py * 512 + px) * 4;
            let g = &vk_close_greedy[i..i + 4];
            let s = &vk_close_std[i..i + 4];
            let ch_diff = (g[0] as i32 - s[0] as i32)
                .abs()
                .max((g[1] as i32 - s[1] as i32).abs())
                .max((g[2] as i32 - s[2] as i32).abs());
            if ch_diff > 2 {
                let mut matched = false;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let nx = (px as i32 + dx).clamp(0, 511) as usize;
                        let ny = (py as i32 + dy).clamp(0, 319) as usize;
                        let ni = (ny * 512 + nx) * 4;
                        let ns = &vk_close_std[ni..ni + 4];
                        if (g[0] as i32 - ns[0] as i32)
                            .abs()
                            .max((g[1] as i32 - ns[1] as i32).abs())
                            .max((g[2] as i32 - ns[2] as i32).abs())
                            <= 3
                        {
                            matched = true;
                        }
                    }
                }
                if !matched {
                    if close_non_edge < 10 {
                        eprintln!("  CLOSE_NON_EDGE ({px},{py}): std={s:?} greedy={g:?}");
                    }
                    close_non_edge += 1;
                }
            }
        }
    }
    eprintln!(
        "GREEDY_CLOSEUP_WALL_LOG_LANTERN: mse={:.6} frac={:.6} non_edge={}",
        close_diff.mse, close_diff.diff_pixel_fraction, close_non_edge
    );
    assert_eq!(
        close_non_edge, 0,
        "Close-up wall + horizontal rotated log + sea lantern must have ZERO non-edge pixel diffs!"
    );

    // Re-upload greedy meshes and verify live flipbook tile upload propagates into Texture2DArray!
    gpu.clear_chunks();
    for (cp, m) in &greedy_meshes {
        gpu.upload_chunk(*cp, m);
    }

    // Verify live flipbook animation tile upload updates BOTH 2D atlas and Texture2DArray!
    if let Some((ox, oy, ts, _)) = atlas.tile_rect_px("sea_lantern") {
        let bright_green = vec![0u8, 255, 0, 255]
            .into_iter()
            .cycle()
            .take((ts * ts * 4) as usize)
            .collect::<Vec<u8>>();
        ex.atlas_tile_updates.push((ox, oy, ts, bright_green));
        let (_, vk_anim) = gpu
            .render_to_rgba_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[])
            .expect("VkFast greedy flipbook update");
        let anim_diff = compare_frames(&vk_greedy, &vk_anim);
        eprintln!(
            "GREEDY_FLIPBOOK_LIVE_UPDATE: mse={:.4} diff_frac={:.6}",
            anim_diff.mse, anim_diff.diff_pixel_fraction
        );
        assert!(
            anim_diff.mse > 0.01,
            "Flipbook tile update did not propagate into greedy Texture2DArray!"
        );
    }
}

#[test]
fn gpu_hiz_occlusion_culls_hidden_subchunks_with_zero_pixel_diff() {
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

    // Build an open-air 5×6 chunk world (sky open above so CPU VisGraph CANNOT cull behind
    // the wall!). Camera stands at (8, 66.5, 4) facing +Z toward a giant solid stonebrick
    // castle wall at z=18..=19, with colorful hidden structures in cz=2..=5 (outside camera
    // 3×3×3 always-visible box), a tall spire peeking OVER the wall, and a bright emerald
    // tower off-screen to the left/right for 0% turn-in popping verification!
    let mut world = ClientWorld::new();
    for cz in 0..=5 {
        for cx in -2..=2 {
            let mut col = valkyria_world::ChunkColumn::new(ChunkPos::new(cx, cz));
            for z in 0..16 {
                for x in 0..16 {
                    let wx = cx * 16 + x as i32;
                    let wz = cz * 16 + z as i32;
                    col.set_block(x, 62, z, 1 << 4);
                    col.set_block(x, 63, z, 2 << 4);
                    // Giant solid castle wall at z = 18..=19 spanning x = -32..=47, y = 64..95
                    if (18..=19).contains(&wz) {
                        for y in 64..96 {
                            col.set_block(x, y, z, 98 << 4); // Stonebrick
                        }
                    }
                    // Rich hidden colorful buildings behind the wall (cz = 2..=5, y = 64..77)
                    if cz >= 2 && (-1..=1).contains(&cx) && (2..=13).contains(&x) && (2..=13).contains(&z) {
                        let block_st = match (cx + cz) & 3 {
                            0 => 41 << 4, // Gold block
                            1 => 57 << 4, // Diamond block
                            2 => 45 << 4, // Bricks
                            _ => 5 << 4,  // Oak planks
                        };
                        for y in 64..76 {
                            col.set_block(x, y, z, block_st);
                        }
                    }
                    // Tall spire in (cx=0, cz=3) rising ABOVE the wall (y=64..116) -> MUST stay visible!
                    if (6..=9).contains(&wx) && (54..=57).contains(&wz) {
                        for y in 64..116 {
                            col.set_block(x, y, z, 169 << 4); // Sea lantern spire
                        }
                    }
                    // Off-screen emerald tower at (cx=2, cz=2) revealed on a 55-deg turn!
                    if cx == 2 && cz == 2 && (4..=11).contains(&x) && (4..=11).contains(&z) {
                        for y in 64..90 {
                            col.set_block(x, y, z, 133 << 4); // Emerald block
                        }
                    }
                }
            }
            world.chunks.insert(ChunkPos::new(cx, cz), col);
        }
    }

    let opts = MesherOptions {
        fancy_leaves: true,
        ao_enabled: true,
        block_alternatives: true,
        greedy_enabled: true,
    };
    let mut gpu = GpuState::new_offscreen(512, 320, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    gpu.fixed_elapsed_ms = Some(42_000);
    for cz in 0..=5 {
        for cx in -2..=2 {
            let cp = ChunkPos::new(cx, cz);
            let mesh = mesher::mesh_chunk_with_settings(&world, cp, &atlas, None, opts);
            gpu.upload_chunk(cp, &mesh);
        }
    }

    let (yaw_wall, pitch_wall) = mc_yaw_pitch_to_camera(0.0, 0.0);
    let cam_wall = Camera {
        pos: DVec3::new(8.0, 66.5, 4.0),
        yaw: yaw_wall,
        pitch: pitch_wall,
        fov_deg: 70.0,
    };
    let (yaw_turn, pitch_turn) = mc_yaw_pitch_to_camera(-55.0, 0.0);
    let cam_turn = Camera {
        pos: DVec3::new(8.0, 66.5, 4.0),
        yaw: yaw_turn,
        pitch: pitch_turn,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];
    let ex = FrameExtras::default();

    // 1. Unculled reference frames
    gpu.vk_fast.as_mut().unwrap().test_force_hiz = false;
    let (_, ref_wall) = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex, &atlas, noon, lm_uv, &[])
        .expect("ref wall");
    let (_, ref_turn) = gpu
        .render_to_rgba_vk_fast(&cam_turn, &ex, &atlas, noon, lm_uv, &[])
        .expect("ref turn");

    // 2. Enable Adaptive GPU Hi-Z (Frame 0 builds pyramid, Frame 1 culls hidden subchunks!)
    gpu.vk_fast.as_mut().unwrap().test_force_hiz = true;
    let _ = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex, &atlas, noon, lm_uv, &[])
        .expect("hiz frame 0 build");
    let (_, hiz_wall) = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex, &atlas, noon, lm_uv, &[])
        .expect("hiz frame 1 cull");
    let (total_cmds, culled_cmds) = gpu.vk_fast.as_ref().unwrap().last_hiz_culled_counts();
    let diff_wall = compare_frames(&ref_wall, &hiz_wall);
    eprintln!(
        "HIZ_PRIMARY_WALL: total_cmds={} culled_cmds={} ({:.1}%) mse={:.6} max_abs_diff={}",
        total_cmds,
        culled_cmds,
        100.0 * (culled_cmds as f64) / (total_cmds.max(1) as f64),
        diff_wall.mse,
        diff_wall.max_abs_diff
    );
    assert!(
        culled_cmds >= 4,
        "Expected GPU Hi-Z to cull >= 4 hidden subchunk draws behind wall, got {culled_cmds}/{total_cmds}"
    );
    assert_eq!(
        diff_wall.max_abs_diff, 0,
        "GPU Hi-Z culled visible pixels! mse={}",
        diff_wall.mse
    );

    // 3. Disjoint First-Person Arm depth range `[0.0, 0.049]` vs world `[0.05, 1.0]` parity:
    //    Add a large first-person quad across the right side of the screen, verify Hi-Z still
    //    culls hidden chunks behind the wall with mse=0, AND hiding the hand next frame has
    //    0 popping behind the hand!
    let mut ex_fp = FrameExtras::default();
    ex_fp.first_person_verts = vec![
        EntityVertex { pos: [0.05, -0.5, -0.8], normal: [0.0, 0.0, 1.0], uv: [0.0, 0.0], color: [1.0; 4] },
        EntityVertex { pos: [0.65, -0.5, -0.8], normal: [0.0, 0.0, 1.0], uv: [0.25, 0.0], color: [1.0; 4] },
        EntityVertex { pos: [0.65, 0.35, -0.8], normal: [0.0, 0.0, 1.0], uv: [0.25, 0.25], color: [1.0; 4] },
        EntityVertex { pos: [0.05, 0.35, -0.8], normal: [0.0, 0.0, 1.0], uv: [0.0, 0.25], color: [1.0; 4] },
    ];
    ex_fp.first_person_indices = vec![0, 1, 2, 0, 2, 3];
    gpu.vk_fast.as_mut().unwrap().test_force_hiz = false;
    let (_, ref_fp) = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex_fp, &atlas, noon, lm_uv, &[])
        .expect("ref fp");
    gpu.vk_fast.as_mut().unwrap().test_force_hiz = true;
    let _ = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex_fp, &atlas, noon, lm_uv, &[])
        .expect("hiz fp build");
    let (_, hiz_fp) = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex_fp, &atlas, noon, lm_uv, &[])
        .expect("hiz fp cull");
    let (fp_total, fp_culled) = gpu.vk_fast.as_ref().unwrap().last_hiz_culled_counts();
    let diff_fp = compare_frames(&ref_fp, &hiz_fp);
    // Now immediately hide the FP hand on the next frame (must NOT pop terrain behind arm!)
    let (_, hiz_after_fp_hide) = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex, &atlas, noon, lm_uv, &[])
        .expect("hiz after fp hide");
    let diff_after_fp = compare_frames(&ref_wall, &hiz_after_fp_hide);
    eprintln!(
        "HIZ_DISJOINT_FP_PASS: culled={}/{} fp_max_diff={} after_hide_max_diff={}",
        fp_culled, fp_total, diff_fp.max_abs_diff, diff_after_fp.max_abs_diff
    );
    assert!(fp_culled >= 4, "Expected Hi-Z to cull behind wall with FP pass active");
    assert_eq!(diff_fp.max_abs_diff, 0, "FP-pass Hi-Z mismatch!");
    assert_eq!(diff_after_fp.max_abs_diff, 0, "FP hand falsely occluded world terrain!");

    // 4. Rapid 55-deg turn in 1 single frame -> 0% turn-in popping!
    let _ = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex, &atlas, noon, lm_uv, &[])
        .expect("reprime wall");
    let (_, hiz_turn) = gpu
        .render_to_rgba_vk_fast(&cam_turn, &ex, &atlas, noon, lm_uv, &[])
        .expect("hiz rapid turn");
    let diff_turn = compare_frames(&ref_turn, &hiz_turn);
    eprintln!(
        "HIZ_RAPID_TURN_55DEG: mse={:.6} max_abs_diff={}",
        diff_turn.mse, diff_turn.max_abs_diff
    );
    assert_eq!(
        diff_turn.max_abs_diff, 0,
        "Rapid camera turn caused turn-in popping!"
    );

    // 5. Secondary command buffer + Hi-Z path verification
    gpu.vk_fast.as_mut().unwrap().test_force_secondary_offscreen = true;
    let _ = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex, &atlas, noon, lm_uv, &[])
        .expect("hiz secondary build");
    let (_, hiz_sec_wall) = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex, &atlas, noon, lm_uv, &[])
        .expect("hiz secondary cull");
    let (sec_total, sec_culled) = gpu.vk_fast.as_ref().unwrap().last_hiz_culled_counts();
    let diff_sec = compare_frames(&ref_wall, &hiz_sec_wall);
    eprintln!(
        "HIZ_SECONDARY_CMD: culled={}/{} mse={:.6} max_abs_diff={}",
        sec_culled, sec_total, diff_sec.mse, diff_sec.max_abs_diff
    );
    assert!(sec_culled >= 4, "Secondary Hi-Z failed to cull hidden subchunks!");
    assert_eq!(diff_sec.max_abs_diff, 0, "Secondary Hi-Z pixel mismatch!");
    gpu.vk_fast.as_mut().unwrap().test_force_secondary_offscreen = false;

    // 6. Break a 6×6 window right through the castle wall -> chunks_version invalidates Hi-Z
    //    so newly revealed gold/diamond structures behind the wall appear on Frame 0 (0 popping!)
    if let Some(col) = world.chunks.get_mut(&ChunkPos::new(0, 1)) {
        for z in 2..=3usize {
            for x in 5..=10usize {
                for y in 65..=70usize {
                    col.set_block(x, y, z, 0); // Carve open window
                }
            }
        }
    }
    let cp_wall = ChunkPos::new(0, 1);
    let mesh_window = mesher::mesh_chunk_with_settings(&world, cp_wall, &atlas, None, opts);
    gpu.upload_chunk(cp_wall, &mesh_window);
    // Immediate render with Hi-Z STILL ON -> must match unculled reference bit-for-bit!
    let (_, hiz_broken) = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex, &atlas, noon, lm_uv, &[])
        .expect("hiz broken wall immediate");
    gpu.vk_fast.as_mut().unwrap().test_force_hiz = false;
    let (_, ref_broken) = gpu
        .render_to_rgba_vk_fast(&cam_wall, &ex, &atlas, noon, lm_uv, &[])
        .expect("ref broken wall");
    let diff_broken = compare_frames(&ref_broken, &hiz_broken);
    let diff_wall_vs_broken = compare_frames(&ref_wall, &ref_broken);
    eprintln!(
        "HIZ_CHUNK_EDIT_WINDOW: mse={:.6} max_abs_diff={} window_visible_mse={:.4}",
        diff_broken.mse, diff_broken.max_abs_diff, diff_wall_vs_broken.mse
    );
    assert!(
        diff_wall_vs_broken.mse > 0.1,
        "Window carve did not visibly expose blocks behind wall!"
    );
    assert_eq!(
        diff_broken.max_abs_diff, 0,
        "Chunk edit caused stale Hi-Z occlusion popping!"
    );
}

#[test]
fn test_terrain_arena_deferred_free_and_rapid_hub_churn_rtx5080() {
    // Part A: Verify `TerrainGpuArena::free` holds freed VRAM slices for `DEFERRED_FREE_FRAMES`
    // (6 rendered frames) before recycling them into slab free lists, preventing ReBAR
    // persistently-mapped VRAM use-after-free faults during `/hub` and live chunk edits!
    let jar_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    if !jar_path.exists() {
        return;
    }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar_path,
        &[],
        None,
        "en_US",
        4,
    )
    .expect("load vanilla snapshot");
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let atlas = resources.block_atlas.clone();
    let mut gpu = GpuState::new_offscreen(512, 320, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    gpu.fixed_elapsed_ms = Some(42_000);

    let dummy_verts: Vec<GpuTerrainVertex> = vec![bytemuck::Zeroable::zeroed(); 128];
    let dummy_idx: Vec<u32> = (0..192).collect();
    let (s1, _) = gpu
        .terrain_arena
        .allocate(&gpu.device, &gpu.queue, &dummy_verts, &dummy_idx);
    let s1 = s1.expect("first arena slice");
    assert_eq!(s1.vert_offset, 0);
    gpu.terrain_arena.free(s1);
    assert_eq!(gpu.terrain_arena.deferred_frees.len(), 1);

    // Allocate immediately after free (before 6 frames elapse): MUST NOT reuse `vert_offset == 0`!
    let (s2, _) = gpu
        .terrain_arena
        .allocate(&gpu.device, &gpu.queue, &dummy_verts, &dummy_idx);
    let s2 = s2.expect("second arena slice");
    assert_ne!(
        s2.vert_offset, 0,
        "Freed VRAM span was immediately reused while GPU frames were still in flight!"
    );
    gpu.terrain_arena.free(s2);

    // Advance 5 frames -> still held in deferred queue; 6th frame -> reclaimed & coalesced!
    for _ in 0..5 {
        gpu.terrain_arena.advance_frame();
    }
    assert_eq!(
        gpu.terrain_arena.deferred_frees.len(),
        2,
        "Deferred slices must stay protected for all 6 in-flight frames"
    );
    gpu.terrain_arena.advance_frame();
    assert!(
        gpu.terrain_arena.deferred_frees.is_empty(),
        "Retired deferred slices should be reclaimed on frame 6"
    );
    let (s3, _) = gpu
        .terrain_arena
        .allocate(&gpu.device, &gpu.queue, &dummy_verts, &dummy_idx);
    let s3 = s3.expect("reclaimed slice");
    assert_eq!(
        s3.vert_offset, 0,
        "Reclaimed & coalesced span should reuse offset 0 once GPU frames retired"
    );
    gpu.terrain_arena.free(s3);
    gpu.clear_chunks();
    assert!(gpu.terrain_arena.deferred_frees.is_empty());

    // Part B: 20 rapid Hypixel `/hub` chunk-churn transitions (alternating Bedwars-style slab
    // arena & dense Hub lobby via BOTH mass `remove_chunk` + `upload_chunk` AND `clear_chunks`
    // + `upload_chunk`), with both secondary offscreen & Hi-Z enabled, verifying zero Vulkan
    // errors, bounded slab count (no VRAM leak), and exact pixel parity against `wgpu`!
    let mut world_bw = ClientWorld::new();
    let mut world_hub = ClientWorld::new();
    for cz in -2..=2 {
        for cx in -2..=2 {
            let mut col_bw = valkyria_world::ChunkColumn::new(ChunkPos::new(cx, cz));
            let mut col_hub = valkyria_world::ChunkColumn::new(ChunkPos::new(cx, cz));
            for z in 0..16 {
                for x in 0..16 {
                    col_bw.set_block(x, 63, z, 159 << 4);
                    if (x + z) % 3 == 0 {
                        col_bw.set_block(x, 64, z, 44 << 4);
                    }
                    col_hub.set_block(x, 62, z, 1 << 4);
                    col_hub.set_block(x, 63, z, 98 << 4);
                    if ((x + z) & 1) == 0 {
                        let h = 65 + ((x * 3 + z * 5) & 7);
                        for y in 64..h {
                            col_hub.set_block(x, y, z, if (y & 1) == 0 { 45 << 4 } else { 5 << 4 });
                        }
                    }
                }
            }
            world_bw.chunks.insert(ChunkPos::new(cx, cz), col_bw);
            world_hub.chunks.insert(ChunkPos::new(cx, cz), col_hub);
        }
    }
    let opts = MesherOptions {
        fancy_leaves: true,
        ao_enabled: false,
        block_alternatives: true,
        greedy_enabled: true,
    };
    let bw_meshes: Vec<(ChunkPos, mesher::ChunkMeshData)> = world_bw
        .chunks
        .keys()
        .map(|&cp| (cp, mesher::mesh_chunk_with_settings(&world_bw, cp, &atlas, None, opts)))
        .collect();
    let hub_meshes: Vec<(ChunkPos, mesher::ChunkMeshData)> = world_hub
        .chunks
        .keys()
        .map(|&cp| (cp, mesher::mesh_chunk_with_settings(&world_hub, cp, &atlas, None, opts)))
        .collect();

    let (yaw, pitch) = mc_yaw_pitch_to_camera(35.0, 20.0);
    let cam = Camera {
        pos: DVec3::new(0.0, 76.0, -14.0),
        yaw,
        pitch,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];
    let mut ex = FrameExtras::default();
    let sky = std::sync::Arc::new(valkyria_assets::RgbaTexture {
        width: 256, height: 128, rgba: [117,42,166,255].repeat(256*128),
    });
    for iter in 0..20usize {
        ex.clear_for_reuse();
        if iter % 3 != 0 {
            valkyria_particles::sky_mesh::build_end_skybox_mesh(cam.pos.as_vec3().to_array(),
                &mut ex.end_sky_verts, &mut ex.end_sky_indices);
            for v in &mut ex.end_sky_verts { v.color = [1.,0.,1.,2.]; }
            ex.panorama = Some(sky.clone());
        }
        let use_hub = (iter & 1) == 1;
        let use_sec = (iter & 2) != 0;
        gpu.vk_fast.as_mut().unwrap().test_force_secondary_offscreen = use_sec;
        gpu.vk_fast.as_mut().unwrap().test_force_hiz = use_hub;

        if iter % 3 == 0 {
            // Use the same reset as a real world transition, including visibility and retained streams.
            gpu.begin_world();
        } else {
            // Individual chunk-unload storm (`remove_chunk` defers frees for 6 frames!)
            for (cp, _) in &bw_meshes {
                gpu.remove_chunk(*cp);
            }
        }
        let src = if use_hub { &hub_meshes } else { &bw_meshes };
        for (cp, mesh) in src {
            gpu.upload_chunk(*cp, mesh);
        }
        for _ in 0..4 {
            let stats = gpu.render_offscreen_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[]);
            assert!(stats.visible_tris > 0, "churn iter {iter} rendered 0 tris");
            assert!(!gpu.lost_device(), "lost GPU on transition {iter}");
        }
    }
    gpu.vk_fast.as_mut().unwrap().test_force_secondary_offscreen = false;
    gpu.vk_fast.as_mut().unwrap().test_force_hiz = false;

    // Verify slab count remained tiny (deferred frees reclaimed cleanly without leaking slabs!)
    assert!(
        gpu.terrain_arena.slabs.len() <= 2,
        "Deferred free leaked slabs across 20 /hub transitions: {} slabs",
        gpu.terrain_arena.slabs.len()
    );
    // Verify exact pixel parity against `wgpu` reference after 20 rapid `/hub` transitions!
    let (_, vk_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[])
        .expect("vk_fast after 20 /hub churns");
    let (_, wgpu_rgba) = gpu
        .render_to_rgba(&cam, &ex, &atlas, noon, lm_uv, &[])
        .expect("wgpu ref after 20 /hub churns");
    let diff = compare_frames(&wgpu_rgba, &vk_rgba);
    eprintln!(
        "HUB_CHURN_20X_RTX5080_PASS: slabs={} mse={:.6} max_abs_diff={}",
        gpu.terrain_arena.slabs.len(),
        diff.mse,
        diff.max_abs_diff
    );
    assert!(
        diff.mse < 1e-4 && diff.max_abs_diff <= 1,
        "Post-churn pixel parity mismatch: mse={} max_abs_diff={}",
        diff.mse,
        diff.max_abs_diff
    );
}

#[test]
fn conservative_visibility_cache_superset_and_hits_on_micro_motion() {
    use std::collections::HashSet;
    let atlas = BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: vec![220u8; 64 * 64 * 4],
        tiles: HashMap::new(),
    };
    let resources = fallback_render_resources(atlas.clone(), fallback_gui_textures());
    let mut gpu = GpuState::new_offscreen(128, 72, &resources);
    let world = valkyria_world::ClientWorld::generate_showcase(6);
    for &cpos in world.chunks.keys() {
        let mesh = mesher::mesh_chunk_with_options(&world, cpos, &atlas, None, true);
        gpu.upload_chunk(cpos, &mesh);
    }

    let base_cam = Camera {
        pos: DVec3::new(8.5, 72.5, 8.5),
        yaw: 0.35,
        pitch: -0.15,
        fov_deg: 70.0,
    };
    let aspect = 16.0 / 9.0;
    let far = 256.0_f32;
    let base_vp = base_cam.view_proj_with_fx(aspect, far, base_cam.fov_deg, None);
    let base_frustum = Frustum::from_view_proj(base_vp);

    // Prime conservative visibility cache at base pose
    let mut padded_builds = 0usize;
    let _ = gpu.collect_visible_terrain_sections_conservative(
        base_cam.pos.as_vec3(),
        &base_frustum,
        || {
            padded_builds += 1;
            let p_vp = base_cam.view_proj_with_fx(
                aspect,
                far + 16.0,
                (base_cam.fov_deg + 2.0).min(172.0),
                None,
            );
            Frustum::from_view_proj_padded(p_vp, 0.50)
        },
        base_cam.fov_deg,
        Some(192.0),
    );
    assert_eq!(padded_builds, 1, "initial call must populate conservative cache");
    let cached_draws: HashSet<(u32, i32, u32)> = gpu
        .indirect_cpu
        .iter()
        .map(|d| (d.first_index, d.base_vertex, d.first_instance))
        .collect();
    let cached_total_tris = gpu.last_vis_tris;

    // Test 24 micro-motions within conservative tolerances (0.15 blocks, 0.55 deg, 0.35 deg FOV):
    // 1) Must HIT the cache (0 rebuilds!).
    // 2) Exact unpadded frustum at every micro-motion pose must be a strict subset of cached_draws!
    let mut exact_gpu = GpuState::new_offscreen(128, 72, &resources);
    for &cpos in world.chunks.keys() {
        let mesh = mesher::mesh_chunk_with_options(&world, cpos, &atlas, None, true);
        exact_gpu.upload_chunk(cpos, &mesh);
    }
    let offsets = [-0.15_f64, 0.0, 0.15];
    let angles = [-0.005_f32, 0.0, 0.005]; // combined sqrt(2)*0.005 + dfov ~= 0.009 < 0.012
    for &dx in &offsets {
        for &dyaw in &angles {
            for &dpitch in &angles {
                let cam = Camera {
                    pos: base_cam.pos + DVec3::new(dx, dx * 0.5, -dx),
                    yaw: base_cam.yaw + dyaw,
                    pitch: base_cam.pitch + dpitch,
                    fov_deg: base_cam.fov_deg + if dx > 0.0 { 0.20 } else { -0.20 },
                };
                let vp = cam.view_proj_with_fx(aspect, far, cam.fov_deg, None);
                let fr = Frustum::from_view_proj(vp);
                let (_, tris) = gpu.collect_visible_terrain_sections_conservative(
                    cam.pos.as_vec3(),
                    &fr,
                    || {
                        padded_builds += 1;
                        Frustum::from_view_proj_padded(vp, 0.50)
                    },
                    cam.fov_deg,
                    Some(192.0),
                );
                assert_eq!(
                    padded_builds, 1,
                    "micro-motion (dx={dx}, dyaw={dyaw}, dpitch={dpitch}) should hit conservative cache"
                );
                assert_eq!(tris, cached_total_tris);

                let _ = exact_gpu.collect_visible_terrain_sections(
                    cam.pos.as_vec3(),
                    &fr,
                    Some(192.0),
                );
                for d in &exact_gpu.indirect_cpu {
                    // Verify every exact draw range is covered by the cached draw ranges
                    let covered = gpu.indirect_cpu.iter().any(|cd| {
                        cd.base_vertex == d.base_vertex
                            && cd.first_instance == d.first_instance
                            && cd.first_index <= d.first_index
                            && cd.first_index + cd.index_count >= d.first_index + d.index_count
                    });
                    assert!(
                        covered,
                        "Zero pop-in violated at dx={dx} dyaw={dyaw} dpitch={dpitch}: exact draw ({}..{}, bv={}, inst={}) missing from cached set ({} draws)",
                        d.first_index,
                        d.first_index + d.index_count,
                        d.base_vertex,
                        d.first_instance,
                        cached_draws.len(),
                    );
                }
            }
        }
    }

    // Verify larger rotation (> 0.69 deg) properly invalidates & rebuilds the conservative cache
    let turned_cam = Camera {
        yaw: base_cam.yaw + 0.03,
        ..base_cam
    };
    let turned_vp = turned_cam.view_proj_with_fx(aspect, far, turned_cam.fov_deg, None);
    let turned_fr = Frustum::from_view_proj(turned_vp);
    let _ = gpu.collect_visible_terrain_sections_conservative(
        turned_cam.pos.as_vec3(),
        &turned_fr,
        || {
            padded_builds += 1;
            let p_vp = turned_cam.view_proj_with_fx(
                aspect,
                far + 16.0,
                (turned_cam.fov_deg + 2.0).min(172.0),
                None,
            );
            Frustum::from_view_proj_padded(p_vp, 0.50)
        },
        turned_cam.fov_deg,
        Some(192.0),
    );
    assert_eq!(
        padded_builds, 2,
        "rotation beyond conservative cone must invalidate and rebuild cache"
    );
}

/// A successful readback alone is insufficient: DX12 used to draw the sky and
/// entities but silently omit terrain submitted through multi-draw indirect.
#[test]
#[ignore = "requires client.zip and a GPU; set VALKYRIA_BACKEND to exercise a specific API"]
fn wgpu_draws_visible_terrain_over_the_empty_scene() {
    let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar, &[], None, "en_US", 0,
    ).expect("load vanilla snapshot");
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let mut gpu = GpuState::new_offscreen(256, 192, &resources);
    gpu.fixed_elapsed_ms = Some(12_345);
    let cam = Camera {
        pos: DVec3::new(8.0, 67.0, 3.0),
        yaw: 0.0,
        pitch: -0.5,
        fov_deg: 70.0,
    };
    let atlas = &resources.block_atlas;
    let render = |gpu: &mut GpuState| {
        gpu.render_to_rgba(&cam, &FrameExtras::default(), atlas,
            Some(LightmapParams::overworld_noon(0.5)), [0.5 / 16., 15.5 / 16.], &[])
            .expect("wgpu scene readback").1
    };
    let empty = render(&mut gpu);
    let mut world = ClientWorld::new();
    let pos = ChunkPos::new(0, 0);
    let mut column = valkyria_world::ChunkColumn::new(pos);
    for z in 0..16 {
        for x in 0..16 {
            column.set_block(x, 63, z, 5 << 4);
        }
    }
    world.chunks.insert(pos, column);
    gpu.upload_chunk(pos, &mesh_chunk(&world, pos, atlas));
    let terrain = render(&mut gpu);
    let changed = empty.chunks_exact(4).zip(terrain.chunks_exact(4))
        .filter(|(a, b)| a[..3] != b[..3]).count();
    eprintln!("{} terrain changed {changed} pixels", gpu.backend_name);
    assert!(changed > 256 * 192 / 10, "missing terrain on {}", gpu.backend_name);
}
