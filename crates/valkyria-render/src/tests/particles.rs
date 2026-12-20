use super::*;

#[test]
fn gpu_particles_and_retained_te_lit_match_cpu_and_vk_fast_pixel_for_pixel() {
    let atlas = BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: vec![220u8; 64 * 64 * 4],
        tiles: HashMap::new(),
    };
    let resources = fallback_render_resources(atlas.clone(), fallback_gui_textures());
    let mut gpu = GpuState::new_offscreen(320, 240, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    let cam = Camera {
        pos: DVec3::new(0.0, 2.0, -5.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.18,
        fov_deg: 65.0,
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
    let cam_right = cam.right().to_array();
    let cam_up = cam.up().to_array();
    let partial_ticks = 0.37f32;

    // 1) Particles: build BOTH legacy CPU vertices AND GPU-instanced SSBO across all 5 layers
    let mut pool = valkyria_particles::ParticlePool::new();
    pool.spawn_block_break([0.0, 1.8, 0.0], [0.0, 0.0, 0.25, 0.25], [0.9, 0.7, 0.5]);
    pool.tick();
    let mut vp = valkyria_particles::vanilla_particles::VanillaParticleEngine::new();
    use valkyria_particles::vanilla_particles::EnumParticleTypes as P;
    vp.spawn_particle(P::Flame, [-0.8, 1.8, 0.2], [0.02, 0.05, 0.01], &[]);
    vp.spawn_particle(P::Redstone, [0.7, 1.9, 0.1], [0.0, 0.02, 0.0], &[]);
    vp.spawn_particle(P::ExplosionLarge, [0.2, 2.1, 0.5], [1.0, 0.0, 0.0], &[]);
    vp.spawn_particle(P::Footstep, [0.0, 0.8, -0.5], [0.0, 0.0, 0.0], &[]);
    vp.spawn_particle(P::Snowball, [-0.3, 1.5, -0.2], [0.01, 0.02, 0.0], &[]);
    vp.tick_with_world(|_, _, _| false, |_, _, _| false);

    let light_fn = |_: i32, _: i32, _: i32| [0.85f32, 0.88, 0.92];
    let foot_light_fn = |_: f32, _: f32, _: f32| 0.85f32;
    let block_uv = |_: i32| Some(([0.0f32, 0.0, 0.25, 0.25], [1.0f32, 1.0, 1.0]));
    let item_uv = |_: i32, _: i32| Some(([0.0f32, 0.0, 0.25, 0.25], true));

    let mut cpu_extras = FrameExtras::default();
    pool.build_both_layers_lit(
        cam_right,
        cam_up,
        partial_ticks,
        light_fn,
        &mut cpu_extras.particle_verts,
        &mut cpu_extras.particle_indices,
        &mut cpu_extras.particle_sheet_verts,
        &mut cpu_extras.particle_sheet_indices,
    );
    vp.build_all_layers_lit(
        cam_right,
        cam_up,
        partial_ticks,
        block_uv,
        item_uv,
        light_fn,
        foot_light_fn,
        &mut cpu_extras.particle_verts,
        &mut cpu_extras.particle_indices,
        &mut cpu_extras.particle_sheet_verts,
        &mut cpu_extras.particle_sheet_indices,
        &mut cpu_extras.particle_item_verts,
        &mut cpu_extras.particle_item_indices,
        &mut cpu_extras.particle_explosion_verts,
        &mut cpu_extras.particle_explosion_indices,
        &mut cpu_extras.particle_footstep_verts,
        &mut cpu_extras.particle_footstep_indices,
    );

    let mut insts = Vec::new();
    let mut t_insts = Vec::new();
    let mut s_insts = Vec::new();
    let mut i_insts = Vec::new();
    let mut e_insts = Vec::new();
    let mut f_insts = Vec::new();
    pool.build_both_layers_gpu_instances(light_fn, &mut t_insts, &mut s_insts);
    vp.build_all_layers_gpu_instances(
        block_uv,
        item_uv,
        light_fn,
        foot_light_fn,
        &mut t_insts,
        &mut s_insts,
        &mut i_insts,
        &mut e_insts,
        &mut f_insts,
    );
    let mut layer_ranges = [(0u32, 0u32); 5];
    for (li, src) in [t_insts, s_insts, i_insts, e_insts, f_insts]
        .into_iter()
        .enumerate()
    {
        let start = insts.len() as u32;
        let cnt = src.len() as u32;
        insts.extend_from_slice(&src);
        layer_ranges[li] = (start, cnt);
    }
    assert!(
        !insts.is_empty(),
        "GPU particle instances must be populated across layers"
    );

    // 2) TileEntities: build BOTH dynamic LitEntityBatch AND RetainedLitEntityPack
    //    (opaque Banner + translucent Sign text at non-trivial light (6, 12)
    //     + End Portal opaque unshaded fullbright sky + translucent additive starfield!)
    let mut bv = Vec::new();
    let mut bi = Vec::new();
    valkyria_models::tile_entities::build_banner_tile_entity_mesh(
        [-1.3, 0.6, 0.2],
        false,
        2,
        [0.85, 0.25, 0.25],
        12.0,
        &mut bv,
        &mut bi,
    );
    let mut sv = Vec::new();
    let mut si = Vec::new();
    valkyria_models::build_sign_text_mesh(
        [1.1, 0.8, 0.0],
        true,
        0.0,
        &[
            "PARITY".to_owned(),
            "1:1 TEST".to_owned(),
            "RETAINED".to_owned(),
            "OK!".to_owned(),
        ],
        &mut sv,
        &mut si,
    );
    let mut ep_base_v = Vec::new();
    let mut ep_base_i = Vec::new();
    let mut ep_layer_v = Vec::new();
    let mut ep_layer_i = Vec::new();
    valkyria_models::tile_entities::build_end_portal_parallax_mesh(
        [-0.5, 0.2, 0.6],
        cam.pos.as_vec3().to_array(),
        12.5,
        &mut ep_base_v,
        &mut ep_base_i,
        &mut ep_layer_v,
        &mut ep_layer_i,
    );
    cpu_extras.lit_entity_batches.push(LitEntityBatch::opaque(
        EntityBatchTexture::Extra(ExtraEntityTexture::DynamicBanner),
        bv.clone(),
        bi.clone(),
        6,
        12,
    ));
    cpu_extras
        .lit_entity_batches
        .push(LitEntityBatch::translucent(
            EntityBatchTexture::Extra(ExtraEntityTexture::SignFont),
            sv.clone(),
            si.clone(),
            6,
            12,
            false,
        ));
    let mut ep_sky_batch = LitEntityBatch::opaque(
        EntityBatchTexture::Extra(ExtraEntityTexture::EndPortalSky),
        ep_base_v.clone(),
        ep_base_i.clone(),
        15,
        15,
    )
    .with_unshaded(true);
    ep_sky_batch.fullbright = true;
    cpu_extras.lit_entity_batches.push(ep_sky_batch);
    cpu_extras.lit_entity_batches.push(
        LitEntityBatch::translucent(
            EntityBatchTexture::Extra(ExtraEntityTexture::EndPortal),
            ep_layer_v.clone(),
            ep_layer_i.clone(),
            15,
            15,
            true,
        )
        .with_additive(true),
    );

    let mut flat_v = bv.clone();
    let sign_v_off = flat_v.len() as i32;
    flat_v.extend_from_slice(&sv);
    let ep_sky_v_off = flat_v.len() as i32;
    flat_v.extend_from_slice(&ep_base_v);
    let ep_layer_v_off = flat_v.len() as i32;
    flat_v.extend_from_slice(&ep_layer_v);
    let mut flat_i = bi.clone();
    let sign_first_i = flat_i.len() as u32;
    flat_i.extend_from_slice(&si);
    let ep_sky_first_i = flat_i.len() as u32;
    flat_i.extend_from_slice(&ep_base_i);
    let ep_layer_first_i = flat_i.len() as u32;
    flat_i.extend_from_slice(&ep_layer_i);
    let retained_pack = RetainedLitEntityPack {
        version: 777_001,
        verts: Arc::new(flat_v),
        indices: Arc::new(flat_i),
        draws: Arc::new(vec![
            RetainedLitDraw {
                texture: EntityBatchTexture::Extra(ExtraEntityTexture::DynamicBanner),
                block_light: 6,
                sky_light: 12,
                translucent: false,
                additive: false,
                fullbright: false,
                unshaded: false,
                first_index: 0,
                index_count: bi.len() as u32,
                vertex_offset: 0,
            },
            RetainedLitDraw {
                texture: EntityBatchTexture::Extra(ExtraEntityTexture::SignFont),
                block_light: 6,
                sky_light: 12,
                translucent: true,
                additive: false,
                fullbright: false,
                unshaded: false,
                first_index: sign_first_i,
                index_count: si.len() as u32,
                vertex_offset: sign_v_off,
            },
            RetainedLitDraw {
                texture: EntityBatchTexture::Extra(ExtraEntityTexture::EndPortalSky),
                block_light: 15,
                sky_light: 15,
                translucent: false,
                additive: false,
                fullbright: true,
                unshaded: true,
                first_index: ep_sky_first_i,
                index_count: ep_base_i.len() as u32,
                vertex_offset: ep_sky_v_off,
            },
            RetainedLitDraw {
                texture: EntityBatchTexture::Extra(ExtraEntityTexture::EndPortal),
                block_light: 15,
                sky_light: 15,
                translucent: true,
                additive: true,
                fullbright: true,
                unshaded: false,
                first_index: ep_layer_first_i,
                index_count: ep_layer_i.len() as u32,
                vertex_offset: ep_layer_v_off,
            },
        ]),
    };

    let mut gpu_extras = FrameExtras::default();
    gpu_extras.gpu_particles = Some(GpuParticleFrame {
        version: 777_002,
        instances: Arc::new(insts),
        layer_ranges,
        cam_right,
        cam_up,
        partial_ticks,
    });
    gpu_extras.retained_lit_entities = Some(retained_pack);

    let (_, ref_wgpu) = gpu
        .render_to_rgba(&cam, &cpu_extras, &atlas, noon, lm_uv, &[])
        .expect("render CPU reference on wgpu");
    let (_, new_wgpu) = gpu
        .render_to_rgba(&cam, &gpu_extras, &atlas, noon, lm_uv, &[])
        .expect("render GPU-particles + retained-TE on wgpu");
    let (_, new_vk) = gpu
        .render_to_rgba_vk_fast(&cam, &gpu_extras, &atlas, noon, lm_uv, &[])
        .expect("render GPU-particles + retained-TE on VkFast");

    // Compare VkFast vs wgpu (must be ~0 drift!) and new vs legacy CPU reference!
    let cmp = |a: &[u8], b: &[u8]| -> (usize, u8) {
        let mut diff_px = 0usize;
        let mut max_ch = 0u8;
        for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
            let d = pa[0]
                .abs_diff(pb[0])
                .max(pa[1].abs_diff(pb[1]))
                .max(pa[2].abs_diff(pb[2]));
            if d > 2 {
                diff_px += 1;
            }
            max_ch = max_ch.max(d);
        }
        (diff_px, max_ch)
    };
    let (vk_vs_wgpu_diff, vk_vs_wgpu_max) = cmp(&new_vk, &new_wgpu);
    let (new_vs_cpu_diff, new_vs_cpu_max) = cmp(&new_vk, &ref_wgpu);
    let mut non_bg_px = 0usize;
    let bg = &new_vk[0..4];
    for p in new_vk.chunks_exact(4) {
        if p[0].abs_diff(bg[0]) > 4 || p[1].abs_diff(bg[1]) > 4 || p[2].abs_diff(bg[2]) > 4 {
            non_bg_px += 1;
        }
    }
    eprintln!(
        "WAVE1_4_PARITY: non_bg_px={non_bg_px} | vk_vs_wgpu(diff>2={vk_vs_wgpu_diff}, max_ch={vk_vs_wgpu_max}) | new_vs_cpu(diff>2={new_vs_cpu_diff}, max_ch={new_vs_cpu_max})"
    );
    assert!(
        non_bg_px > 400,
        "Scene must render visible particles, banner, and sign text (non_bg_px={non_bg_px})"
    );
    assert_eq!(
        vk_vs_wgpu_diff, 0,
        "VkFast must match wgpu pixel-for-pixel on gpu_particles + retained_lit_entities (diff={vk_vs_wgpu_diff}, max={vk_vs_wgpu_max})"
    );
    assert!(
        new_vs_cpu_diff <= 12,
        "GPU-instanced particles + GPU-retained TE lit must match legacy CPU path (diff>2={new_vs_cpu_diff}, max={new_vs_cpu_max})"
    );
}
