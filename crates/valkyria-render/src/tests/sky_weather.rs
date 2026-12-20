use super::*;

#[test]
fn gpu_headless_wave5b_sky_void_fp_overlay_tesr_crack_and_paper_doll_pixels() {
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
    let mut renderer = HeadlessRenderer::new(64, 64, resources);

    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [15.5 / 16.0, 15.5 / 16.0];
    // Camera at origin looking straight +Z (`yaw_deg = 0.0, pitch_deg = 0.0`)
    let cam_pos = [0.0, 64.0, 0.0];

    // 1. Post-celestial `sky_void_verts` clips `sun_verts` drawn earlier in Pass 0.
    let cel_quad = |z: f32, col: [f32; 4]| {
        let v = vec![
            ParticleVertex { pos: [-50.0, 14.0, z], uv: [0.0, 1.0], color: col },
            ParticleVertex { pos: [50.0, 14.0, z], uv: [1.0, 1.0], color: col },
            ParticleVertex { pos: [50.0, 114.0, z], uv: [1.0, 0.0], color: col },
            ParticleVertex { pos: [-50.0, 114.0, z], uv: [0.0, 0.0], color: col },
        ];
        (v, vec![0u32, 1, 2, 0, 2, 3])
    };
    let (sun_v, sun_i) = cel_quad(20.0, [1.0, 1.0, 1.0, 1.0]);
    let (void_v, void_i) = cel_quad(20.0, [0.02, 0.03, 0.05, 1.0]);

    let extras_sun_only = FrameExtras {
        sun_verts: sun_v.clone(),
        sun_indices: sun_i.clone(),
        ..FrameExtras::default()
    };
    let (_, rgba_sun) = renderer
        .render_rgba(cam_pos, 0.0, 0.0, 70.0, &extras_sun_only, noon, lm_uv, &[])
        .expect("render sun only");

    let extras_sun_clipped = FrameExtras {
        sun_verts: sun_v,
        sun_indices: sun_i,
        sky_void_verts: void_v,
        sky_void_indices: void_i,
        ..FrameExtras::default()
    };
    let (_, rgba_void) = renderer
        .render_rgba(cam_pos, 0.0, 0.0, 70.0, &extras_sun_clipped, noon, lm_uv, &[])
        .expect("render sun + sky_void");
    let inv_sun = analyze_frame_invariants(&rgba_sun, 64, 64);
    let inv_void = analyze_frame_invariants(&rgba_void, 64, 64);
    assert!(
        inv_void.mean_rgb[0] < inv_sun.mean_rgb[0] * 0.35,
        "sky_void_verts must overwrite celestials after sun/moon/stars: sun={:?}, void={:?}",
        inv_sun.mean_rgb,
        inv_void.mean_rgb
    );

    // 2. Pass 5b First-Person Overlays (`first_person_fire`, `first_person_underwater`)
    // MUST be bit-for-bit invariant to strong `view_fx_matrix` (bobbing / hurt tilt / nausea).
    let extras_ov_clean = FrameExtras {
        first_person_fire: true,
        first_person_underwater: true,
        first_person_brightness: 1.0,
        view_fx_matrix: None,
        ..FrameExtras::default()
    };
    let extras_ov_fx = FrameExtras {
        first_person_fire: true,
        first_person_underwater: true,
        first_person_brightness: 1.0,
        view_fx_matrix: Some(
            Mat4::from_translation(Vec3::new(0.35, -0.25, 0.0))
                * Mat4::from_rotation_z(25.0_f32.to_radians()),
        ),
        ..FrameExtras::default()
    };
    let (_, rgba_ov_clean) = renderer
        .render_rgba(cam_pos, 0.0, 0.0, 70.0, &extras_ov_clean, noon, lm_uv, &[])
        .expect("render fp overlay without view_fx");
    let (_, rgba_ov_fx) = renderer
        .render_rgba(cam_pos, 0.0, 0.0, 70.0, &extras_ov_fx, noon, lm_uv, &[])
        .expect("render fp overlay with view_fx");
    let ov_diff = compare_frames(&rgba_ov_clean, &rgba_ov_fx);
    assert_eq!(
        ov_diff.max_abs_diff, 0,
        "Pass 5b overlays must NOT inherit view_fx_matrix, got diff={ov_diff:?}"
    );

    // 3. Pass 3b TESR crack pass (`LitEntityBatch::with_destroy_stage`) visibly darkens an
    // opaque chest face rendered in Pass 3 instead of getting overwritten by it.
    let chest_verts = vec![
        EntityVertex { pos: [-1.2, 62.8, 1.2], uv: [14.0 / 64.0, 47.0 / 64.0], normal: [0.0, 0.0, -1.0], color: [1.0; 4] },
        EntityVertex { pos: [1.2, 62.8, 1.2], uv: [28.0 / 64.0, 47.0 / 64.0], normal: [0.0, 0.0, -1.0], color: [1.0; 4] },
        EntityVertex { pos: [1.2, 65.2, 1.2], uv: [28.0 / 64.0, 33.0 / 64.0], normal: [0.0, 0.0, -1.0], color: [1.0; 4] },
        EntityVertex { pos: [-1.2, 65.2, 1.2], uv: [14.0 / 64.0, 33.0 / 64.0], normal: [0.0, 0.0, -1.0], color: [1.0; 4] },
    ];
    let chest_indices = vec![0u32, 1, 2, 0, 2, 3];
    let extras_chest_clean = FrameExtras {
        lit_entity_batches: vec![LitEntityBatch::opaque(
            EntityBatchTexture::Mob(MobTextureKey::ChestNormal),
            chest_verts.clone(),
            chest_indices.clone(),
            15,
            15,
        )],
        ..FrameExtras::default()
    };
    let extras_chest_cracked = FrameExtras {
        lit_entity_batches: vec![LitEntityBatch::opaque(
            EntityBatchTexture::Mob(MobTextureKey::ChestNormal),
            chest_verts,
            chest_indices,
            15,
            15,
        )
        .with_destroy_stage(Some(8))],
        ..FrameExtras::default()
    };
    let (_, rgba_chest_clean) = renderer
        .render_rgba(cam_pos, 0.0, 0.0, 70.0, &extras_chest_clean, noon, lm_uv, &[])
        .expect("render clean chest");
    let (_, rgba_chest_cracked) = renderer
        .render_rgba(cam_pos, 0.0, 0.0, 70.0, &extras_chest_cracked, noon, lm_uv, &[])
        .expect("render cracked chest");
    let chest_clean_inv = analyze_frame_invariants(&rgba_chest_clean, 64, 64);
    let chest_cracked_inv = analyze_frame_invariants(&rgba_chest_cracked, 64, 64);
    let chest_diff = compare_frames(&rgba_chest_clean, &rgba_chest_cracked);
    assert!(
        chest_cracked_inv.mean_rgb[0] < chest_clean_inv.mean_rgb[0] - 5.0
            && chest_diff.max_abs_diff > 20,
        "TESR destroy_stage=8 must visibly darken opaque chest face after Pass 3: clean={:?}, cracked={:?}, diff={:?}",
        chest_clean_inv.mean_rgb,
        chest_cracked_inv.mean_rgb,
        chest_diff
    );

    // 4. Pass 6b Paper Doll supports `paper_doll_skin = Some(Alex)` AND `paper_doll_lit_batches`
    // with empty `pd.verts` + `.overlay_color` tinting.
    let pd_quad = vec![
        EntityVertex { pos: [-0.5, 0.2, 0.0], uv: [8.0 / 64.0, 16.0 / 64.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4] },
        EntityVertex { pos: [0.5, 0.2, 0.0], uv: [16.0 / 64.0, 16.0 / 64.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4] },
        EntityVertex { pos: [0.5, 1.6, 0.0], uv: [16.0 / 64.0, 8.0 / 64.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4] },
        EntityVertex { pos: [-0.5, 1.6, 0.0], uv: [8.0 / 64.0, 8.0 / 64.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4] },
    ];
    let pd_idx = vec![0u32, 1, 2, 0, 2, 3];
    let base_pd = PaperDollRender {
        feet_x_px: 32.0,
        feet_y_px: 60.0,
        scale_px: 30.0,
        scissor_px: [0, 0, 64, 64],
        verts: pd_quad.clone(),
        indices: pd_idx.clone(),
        armor_batches: Vec::new(),
        body_pitch_deg: 0.0,
    };
    let extras_steve = FrameExtras {
        paper_doll: Some(base_pd.clone()),
        ..FrameExtras::default()
    };
    let extras_alex = FrameExtras {
        paper_doll: Some(base_pd),
        paper_doll_skin: Some(EntityBatchTexture::Extra(ExtraEntityTexture::Alex)),
        ..FrameExtras::default()
    };
    let (_, rgba_steve) = renderer
        .render_rgba(cam_pos, 0.0, 0.0, 70.0, &extras_steve, noon, lm_uv, &[])
        .expect("render steve paper doll");
    let (_, rgba_alex) = renderer
        .render_rgba(cam_pos, 0.0, 0.0, 70.0, &extras_alex, noon, lm_uv, &[])
        .expect("render alex paper doll");
    assert!(
        compare_frames(&rgba_steve, &rgba_alex).max_abs_diff > 10,
        "paper_doll_skin=Alex must bind alex.png instead of hardcoded steve.png"
    );

    // Empty `pd.verts` + `paper_doll_lit_batches` with red overlay_color still renders in Pass 6b!
    let extras_pd_lit = FrameExtras {
        paper_doll: Some(PaperDollRender {
            feet_x_px: 32.0,
            feet_y_px: 60.0,
            scale_px: 30.0,
            scissor_px: [0, 0, 64, 64],
            verts: Vec::new(),
            indices: Vec::new(),
            armor_batches: Vec::new(),
            body_pitch_deg: 0.0,
        }),
        paper_doll_lit_batches: vec![
            LitEntityBatch::opaque(
                EntityBatchTexture::Extra(ExtraEntityTexture::Alex),
                pd_quad,
                pd_idx,
                15,
                15,
            )
            .with_overlay_color([1.0, 0.0, 0.0, 0.85]),
        ],
        ..FrameExtras::default()
    };
    let (_, rgba_pd_lit) = renderer
        .render_rgba(cam_pos, 0.0, 0.0, 70.0, &extras_pd_lit, noon, lm_uv, &[])
        .expect("render paper_doll_lit_batches with overlay_color");
    let lit_inv = analyze_frame_invariants(&rgba_pd_lit, 64, 64);
    assert!(
        lit_inv.mean_rgb[0] > lit_inv.mean_rgb[1] + 15.0,
        "paper_doll_lit_batches overlay_color must tint rendered paper doll red: {:?}",
        lit_inv.mean_rgb
    );
}

#[test]
fn gpu_cached_fancy_clouds_and_static_starfield_match_vanilla_world_coords() {
    let mut cloud_rgba = vec![0u8; 32 * 32 * 4];
    for i in 0..(32 * 32) {
        cloud_rgba[i * 4] = 255;
        cloud_rgba[i * 4 + 1] = 255;
        cloud_rgba[i * 4 + 2] = 255;
        cloud_rgba[i * 4 + 3] = if (i % 7) < 3 { 255 } else { 0 };
    }
    let cam_x = 123.45_f64;
    let cam_z = -67.89_f64;
    let ticks = 4321.5_f64;
    let tint = [0.85_f32, 0.90, 0.95];
    let (direct_v, direct_i) = valkyria_particles::sky_mesh::build_fancy_clouds_mesh(
        &cloud_rgba, 32, 32, cam_x, cam_z, ticks, 128.33, tint,
    );
    let (_gx, _gz, bx, bz, off) =
        valkyria_particles::sky_mesh::fancy_cloud_grid_coords(cam_x, cam_z, ticks, 32, 32);
    let (local_v, local_i) = valkyria_particles::sky_mesh::build_fancy_clouds_mesh(
        &cloud_rgba, 32, 32, bx, bz, 0.0, 128.33, [1.0, 1.0, 1.0],
    );
    assert_eq!(direct_i, local_i);
    assert_eq!(direct_v.len(), local_v.len());
    for (dv, lv) in direct_v.iter().zip(local_v.iter()) {
        for k in 0..3 {
            assert!(
                (dv.pos[k] - (lv.pos[k] + off[k])).abs() < 1e-3,
                "axis {k}: direct={} local+off={}",
                dv.pos[k],
                lv.pos[k] + off[k]
            );
            assert!(
                (dv.color[k] - lv.color[k] * tint[k]).abs() < 1e-5,
                "color {k}: direct={} local*tint={}",
                dv.color[k],
                lv.color[k] * tint[k]
            );
        }
        assert!((dv.color[3] - lv.color[3]).abs() < 1e-6);
        assert_eq!(dv.uv, lv.uv);
    }

    // Verify `GpuState` caches cloud buffers across frames and renders static GPU starfield cleanly.
    let atlas = BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: vec![255u8; 64 * 64 * 4],
        tiles: HashMap::new(),
    };
    let resources = fallback_render_resources(atlas.clone(), fallback_gui_textures());
    let mut gpu = GpuState::new_offscreen(128, 128, &resources);
    assert!(gpu.static_star_index_count > 0);
    let cam = Camera {
        pos: DVec3::new(0.0, 70.0, 0.0),
        yaw: 0.0,
        pitch: 0.4,
        fov_deg: 70.0,
    };
    let mut extras = FrameExtras::default();
    extras.cloud_verts = local_v;
    extras.cloud_indices = local_i;
    extras.cloud_mesh_version = 42;
    extras.cloud_offset = off;
    extras.cloud_tint_rgb = tint;
    extras.gpu_starfield = Some((0.5, 1.0));
    let _ = gpu.render(&cam, &extras, &atlas, None, [0.5 / 16.0, 15.5 / 16.0], &[], None);
    assert_eq!(gpu.uploaded_cloud_version, 42);
    assert_eq!(gpu.uploaded_cloud_index_count, extras.cloud_indices.len() as u32);
    // Second frame with empty cloud vecs keeps cached GPU buffers intact!
    extras.cloud_verts.clear();
    extras.cloud_indices.clear();
    let _ = gpu.render(&cam, &extras, &atlas, None, [0.5 / 16.0, 15.5 / 16.0], &[], None);
    assert_eq!(gpu.uploaded_cloud_version, 42);
    assert!(gpu.uploaded_cloud_index_count > 0);
}

#[test]
fn vk_fast_first_frame_retained_clouds_and_nametags_survive_wgpu_fallback() {
    // Exact regression test for opening Inventory/Chest/F2 (`wgpu` fallback) AFTER Frame 1
    // ran on `VkFastRenderer` with GPU-cached clouds + 37 GPU nametags, and Frame 2+ omitted
    // `cloud_verts`/`nametag.verts` (steady-state retained mode)!
    let atlas = BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: vec![255u8; 64 * 64 * 4],
        tiles: HashMap::new(),
    };
    let resources = fallback_render_resources(atlas.clone(), fallback_gui_textures());
    let mut gpu = GpuState::new_offscreen(160, 120, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    let cam = Camera {
        pos: DVec3::new(0.0, 70.0, 0.0),
        yaw: 0.0,
        pitch: 0.0,
        fov_deg: 70.0,
    };
    let mut cloud_rgba = vec![255u8; 32 * 32 * 4];
    for i in (0..cloud_rgba.len()).step_by(8) {
        cloud_rgba[i + 3] = 0;
    }
    let (_gx, _gz, bx, bz, off) =
        valkyria_particles::sky_mesh::fancy_cloud_grid_coords(0.0, 0.0, 10.0, 32, 32);
    let (cv, ci) = valkyria_particles::sky_mesh::build_fancy_clouds_mesh(
        &cloud_rgba, 32, 32, bx, bz, 0.0, 128.33, [1.0, 1.0, 1.0],
    );
    // Build 40 GPU nametags (> 10 KB, far larger than initial 256-byte wgpu DynamicBuffer!)
    let mut nt_verts = Vec::new();
    let mut nt_indices = Vec::new();
    let mut nt_anchors = Vec::new();
    for i in 0..40u32 {
        nt_anchors.push([0.0, 72.0, 6.0 + i as f32 * 0.2, 1.0]);
        let base = nt_verts.len() as u32;
        for k in 0..4 {
            nt_verts.push(GpuNametagVertex {
                local_px: [(k & 1) as f32 * 20.0, (k >> 1) as f32 * 8.0],
                uv: [0.0, 0.0],
                color: [1.0; 4],
                tag_index: i,
            });
        }
        nt_indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let nt_cmds = vec![GpuNametagCmd {
        texture: ScreenTexture::Solid,
        index_range: 0..nt_indices.len() as u32,
    }];
    let mut extras = FrameExtras::default();
    extras.cloud_mesh_version = 1;
    extras.cloud_offset = off;
    extras.cloud_tint_rgb = [1.0, 1.0, 1.0];
    extras.cloud_verts = cv;
    extras.cloud_indices = ci;
    extras.gpu_nametags = Some(GpuNametagFrame {
        mesh_version: 1,
        verts: nt_verts,
        indices: nt_indices,
        cmds: nt_cmds,
        anchors: nt_anchors,
        gui_scale: 2.0,
    });
    extras.hud = Some(VanillaHudState::default());

    // Frame 1: runs FIRST on VkFastRenderer (initializes retained clouds + nametags)
    let _ = gpu.render_offscreen_vk_fast(&cam, &extras, &atlas, None, [0.5 / 16.0, 15.5 / 16.0], &[]);

    // Frame 2: steady-state (empty cloud_verts & nametag.verts) -> switches to wgpu fallback!
    extras.cloud_verts.clear();
    extras.cloud_indices.clear();
    if let Some(ref mut nt) = extras.gpu_nametags {
        nt.verts.clear();
        nt.indices.clear();
    }
    let (_, rgba) = gpu
        .render_to_rgba(&cam, &extras, &atlas, None, [0.5 / 16.0, 15.5 / 16.0], &[])
        .expect("wgpu fallback after VkFast retained upload must never panic");
    assert_eq!(rgba.len(), 160 * 120 * 4);
}
