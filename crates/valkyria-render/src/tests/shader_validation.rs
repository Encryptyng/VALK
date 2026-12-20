use super::*;

#[test]
fn wgsl_shaders_define_expected_entry_points_and_dynamic_fog() {
    let terrain_wgsl = include_str!("../terrain.wgsl");
    assert!(terrain_wgsl.contains("fn vs_main"));
    assert!(terrain_wgsl.contains("fn fs_solid"));
    assert!(terrain_wgsl.contains("fn fs_main"));
    assert!(terrain_wgsl.contains("fn fs_translucent"));
    assert!(terrain_wgsl.contains("fn fs_particle"));
    assert!(terrain_wgsl.contains("fn fs_crack"));
    assert!(terrain_wgsl.contains("lightmap_tex"));
    assert!(terrain_wgsl.contains("camera.fog_color.rgb"));

    let entity_wgsl = include_str!("../entity.wgsl");
    assert!(entity_wgsl.contains("fn vs_main"));
    assert!(entity_wgsl.contains("fn fs_main"));
    assert!(entity_wgsl.contains("fn fs_additive"));
    assert!(entity_wgsl.contains("mc_entity_shade"));
    assert!(entity_wgsl.contains("overlay_color"));
    assert!(entity_wgsl.contains("lightmap_tex"));
    assert!(entity_wgsl.contains("camera.fog_color.rgb"));

    let line_wgsl = include_str!("../line.wgsl");
    assert!(line_wgsl.contains("fn vs_main"));
    assert!(line_wgsl.contains("fn fs_main"));
    assert!(line_wgsl.contains("fog_color"));
}

#[test]
fn gpu_validates_ui_glint_entity_paper_doll_and_equal_depth_glint_pipelines() {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..Default::default()
    });
    let Some(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        return;
    };
    let Ok((device, _queue)) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("p4-shader-validation-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::default(),
        },
        None,
    )) else {
        return;
    };

    device.push_error_scope(wgpu::ErrorFilter::Validation);

    let ui_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("test-ui-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let ui_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("test-ui-wgsl"),
        source: wgpu::ShaderSource::Wgsl(RENDER_UI_SHADER_WGSL.into()),
    });
    let ui_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("test-ui-layout"),
        bind_group_layouts: &[&ui_bgl],
        push_constant_ranges: &[],
    });
    let _ui_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("test-ui-pipeline"),
        layout: Some(&ui_layout),
        vertex: wgpu::VertexState {
            module: &ui_shader,
            entry_point: Some("vs_main"),
            buffers: &[ui_vertex_layout()],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &ui_shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Bgra8UnormSrgb,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });

    let camera_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("test-cam-bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let texture_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("test-tex-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let glint_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("test-glint-bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let entity_light_uniforms = EntityLightUniformBuffer::new(&device);
    let entity_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("test-entity-layout"),
        bind_group_layouts: &[
            &camera_bgl,
            &texture_bgl,
            &texture_bgl,
            &entity_light_uniforms.bgl,
        ],
        push_constant_ranges: &[],
    });
    let entity_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("test-entity-wgsl"),
        source: wgpu::ShaderSource::Wgsl(include_str!("../entity.wgsl").into()),
    });
    let _paper_doll_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("test-paper-doll-pipeline"),
        layout: Some(&entity_layout),
        vertex: wgpu::VertexState {
            module: &entity_shader,
            entry_point: Some("vs_main"),
            buffers: &[entity_vertex_layout()],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &entity_shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Bgra8UnormSrgb,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });

    let glint_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("test-glint-wgsl"),
        source: wgpu::ShaderSource::Wgsl(GLINT_SHADER_WGSL.into()),
    });
    let glint_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("test-glint-layout"),
        bind_group_layouts: &[&camera_bgl, &texture_bgl, &glint_bgl],
        push_constant_ranges: &[],
    });
    let _glint_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("test-glint-pipeline"),
        layout: Some(&glint_layout),
        vertex: wgpu::VertexState {
            module: &glint_shader,
            entry_point: Some("vs_main"),
            buffers: &[entity_vertex_layout()],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &glint_shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Bgra8UnormSrgb,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::Equal,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });

    let validation_err = pollster::block_on(device.pop_error_scope());
    assert!(
        validation_err.is_none(),
        "wgpu validation failed: {validation_err:?}"
    );
}

#[test]
fn wave5b_sky_void_fp_overlay_tesr_cracks_and_paper_doll_skin_contracts() {
    // 1. FrameExtras Wave 5B defaults are backwards-compatible (empty/None)
    let extras = FrameExtras::default();
    assert!(extras.sky_void_verts.is_empty());
    assert!(extras.sky_void_indices.is_empty());
    assert!(extras.paper_doll_skin.is_none());

    // 2. Pass 5b First-Person Overlays MUST NOT inherit view_fx_matrix (bobbing/hurt/nausea),
    // while Pass 5a First-Person Hand/Item DOES inherit view_fx_matrix (EntityRenderer.java:651-673).
    let view_fx = Mat4::from_translation(Vec3::new(0.15, -0.08, 0.0))
        * Mat4::from_rotation_z(14.0_f32.to_radians());
    let (hand_fx, overlay_fx) = build_fp_camera_matrices(70.0, 16.0 / 9.0, Some(view_fx));
    let (hand_id, overlay_id) = build_fp_camera_matrices(70.0, 16.0 / 9.0, None);
    assert_eq!(overlay_fx, overlay_id, "Pass 5b overlay projection must ignore view_fx_matrix");
    assert_ne!(hand_fx, hand_id, "Pass 5a hand projection must apply view_fx_matrix");
    assert_eq!(hand_id, overlay_id);

    // 3. LitEntityBatch::destroy_stage defaults to None, clamps 0..=9, and TESR UV scales match vanilla 1.8.9
    let chest = LitEntityBatch::opaque(
        EntityBatchTexture::Mob(MobTextureKey::ChestNormal),
        Vec::new(),
        Vec::new(),
        12,
        15,
    );
    assert_eq!(chest.destroy_stage, None);
    let cracked = chest.with_destroy_stage(Some(14));
    assert_eq!(cracked.destroy_stage, Some(9));
    let cleared = cracked.with_destroy_stage(None);
    assert_eq!(cleared.destroy_stage, None);

    assert_eq!(
        tesr_crack_uv_scale(EntityBatchTexture::Mob(MobTextureKey::ChestNormal)),
        [4.0, 4.0]
    );
    assert_eq!(
        tesr_crack_uv_scale(EntityBatchTexture::Extra(ExtraEntityTexture::DoubleChest)),
        [8.0, 4.0]
    );
    assert_eq!(
        tesr_crack_uv_scale(EntityBatchTexture::Extra(ExtraEntityTexture::TrappedDoubleChest)),
        [8.0, 4.0]
    );
    assert_eq!(
        tesr_crack_uv_scale(EntityBatchTexture::Extra(ExtraEntityTexture::ChestEnder)),
        [4.0, 4.0]
    );
    assert_eq!(
        tesr_crack_uv_scale(EntityBatchTexture::Mob(MobTextureKey::Sign)),
        [4.0, 2.0]
    );
    assert_eq!(
        tesr_crack_uv_scale(EntityBatchTexture::Extra(ExtraEntityTexture::SkullSkeleton)),
        [4.0, 2.0]
    );
    assert_eq!(
        tesr_crack_uv_scale(EntityBatchTexture::CachedBanner(42)),
        [4.0, 4.0]
    );

    // 4. entity.wgsl contains fs_crack_entity and compiles cleanly into crack_entity_pipeline on GPU
    let entity_wgsl = include_str!("../entity.wgsl");
    assert!(entity_wgsl.contains("fn fs_crack_entity"));

    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..Default::default()
    });
    if let Some(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        && let Ok((device, _queue)) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("wave5b-crack-entity-validation"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::default(),
            },
            None,
        ))
    {
        device.push_error_scope(wgpu::ErrorFilter::Validation);
        let camera_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("test-cam-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("test-tex-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let entity_light_uniforms = EntityLightUniformBuffer::new(&device);
        let entity_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("test-crack-entity-layout"),
            bind_group_layouts: &[
                &camera_bgl,
                &texture_bgl,
                &texture_bgl,
                &entity_light_uniforms.bgl,
            ],
            push_constant_ranges: &[],
        });
        let entity_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("test-entity-crack-wgsl"),
            source: wgpu::ShaderSource::Wgsl(entity_wgsl.into()),
        });
        let _crack_entity_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("test-crack-entity-pipeline"),
                layout: Some(&entity_layout),
                vertex: wgpu::VertexState {
                    module: &entity_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[entity_vertex_layout()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &entity_shader,
                    entry_point: Some("fs_crack_entity"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8UnormSrgb,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::Dst,
                                dst_factor: wgpu::BlendFactor::Src,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::Zero,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: -3,
                        slope_scale: -3.0,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });
        let err = pollster::block_on(device.pop_error_scope());
        assert!(
            err.is_none(),
            "crack_entity_pipeline validation failed: {err:?}"
        );
    }
}

#[test]
fn wave9_beacon_no_fog_packing_frustum_translucent_budget_and_initial_sort() {
    // 1. `LitEntityBatch::with_no_fog` & `pack_entity_light_flags` bitmask encoding
    let b = LitEntityBatch::opaque(
        EntityBatchTexture::Extra(ExtraEntityTexture::BeaconBeam),
        Vec::new(),
        Vec::new(),
        15,
        15,
    );
    assert!(!b.fullbright && !b.no_fog);
    let b_nf = b.with_fullbright(true).with_unshaded(true).with_no_fog(true);
    assert!(b_nf.fullbright && b_nf.unshaded && b_nf.no_fog);
    assert_eq!(pack_entity_light_flags(false, false), 0.0);
    assert_eq!(pack_entity_light_flags(true, false), 1.0);
    assert_eq!(pack_entity_light_flags(false, true), 2.0);
    assert_eq!(pack_entity_light_flags(true, true), 3.0);
    let entity_wgsl = include_str!("../entity.wgsl");
    assert!(entity_wgsl.contains("is_entity_no_fog"));
    let terrain_wgsl = include_str!("../terrain.wgsl");
    assert!(terrain_wgsl.contains("if (texel.a < 0.1)"));

    // 2. Frustum-filtered translucent re-sort budget (`MAX_RESORT_TRANSLUCENT_CHUNKS == 15`)
    assert_eq!(MAX_RESORT_TRANSLUCENT_CHUNKS, 15);
    let cam = Camera {
        pos: DVec3::new(8.0, 64.0, 8.0),
        yaw: -std::f32::consts::FRAC_PI_2, // Looking along -Z
        pitch: 0.0,
        fov_deg: 70.0,
    };
    let frustum = Frustum::from_view_proj(cam.view_proj(16.0 / 9.0, 512.0));
    let mut all_chunks = Vec::new();
    for z in -20..=5 {
        all_chunks.push(ChunkPos::new(0, z));
    }
    let visible_nearest = select_nearest_visible_translucent_chunks(
        all_chunks.into_iter(),
        cam.pos_f32().to_array(),
        &frustum,
        MAX_RESORT_TRANSLUCENT_CHUNKS,
    );
    assert_eq!(visible_nearest.len(), 15);
    assert!(
        visible_nearest.iter().all(|cp| cp.z <= 0),
        "frustum filter must exclude behind-camera chunks (+Z > 0): {visible_nearest:?}"
    );

    // 3. Headless GPU check: uploading >15 translucent chunks before frame 1 sorts ALL of them
    //    on the first rendered frame (`needs_initial_sort` cleared for every chunk, even far ones),
    //    AND `LitEntityBatch::with_no_fog(true)` renders immune to dense colored fog in `entity.wgsl`!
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
    let mut gpu = GpuState::new_offscreen(32, 32, &resources);
    let make_trans_chunk = |cx: i32, cz: i32| -> ChunkMeshData {
        let x = (cx * 16) as f32;
        let z = (cz * 16) as f32;
        let mut m = ChunkMeshData::default();
        // Two overlapping translucent quads at z+2 and z+14
        for dz in [2.0f32, 14.0f32] {
            let b = m.trans_verts.len() as u32;
            for [ox, oy] in [[0.0, 64.0], [1.0, 64.0], [1.0, 65.0], [0.0, 65.0]] {
                m.trans_verts.push(TerrainVertex {
                    pos: [x + ox, oy, z + dz],
                    uv: [0.0, 0.0],
                    color_shade: [1.0; 4],
                    light_uv: [0.0, 1.0],
                });
            }
            m.trans_indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
        }
        m
    };
    for cz in -18..=0 {
        gpu.upload_chunk(ChunkPos::new(0, cz), &make_trans_chunk(0, cz));
    }
    assert_eq!(gpu.loaded_chunk_count(), 19);
    assert!(
        gpu.chunk_slots
            .iter()
            .flatten()
            .all(|c| c.translucent_cpu.as_ref().unwrap().needs_initial_sort)
    );
    let sorted_count = gpu.resort_nearest_translucent_chunks(cam.pos_f32().to_array(), &frustum);
    assert_eq!(sorted_count, 19, "all 19 newly uploaded translucent chunks must receive initial sort");
    assert!(
        gpu.chunk_slots
            .iter()
            .flatten()
            .all(|c| !c.translucent_cpu.as_ref().unwrap().needs_initial_sort)
    );

    // Verify `no_fog` skips dense red fog on a distant beacon quad in `entity.wgsl`:
    let beacon_quad = vec![
        EntityVertex { pos: [0.0, 56.0, -40.0], uv: [0.0, 0.0], normal: [0.0, 0.0, 1.0], color: [0.0, 1.0, 0.0, 1.0] },
        EntityVertex { pos: [16.0, 56.0, -40.0], uv: [1.0, 0.0], normal: [0.0, 0.0, 1.0], color: [0.0, 1.0, 0.0, 1.0] },
        EntityVertex { pos: [16.0, 72.0, -40.0], uv: [1.0, 1.0], normal: [0.0, 0.0, 1.0], color: [0.0, 1.0, 0.0, 1.0] },
        EntityVertex { pos: [0.0, 72.0, -40.0], uv: [0.0, 1.0], normal: [0.0, 0.0, 1.0], color: [0.0, 1.0, 0.0, 1.0] },
    ];
    let beacon_idx = vec![0u32, 1, 2, 0, 2, 3];
    let fog_extras = |no_fog: bool| FrameExtras {
        fog_override: Some(([1.0, 0.0, 0.0], 1.0, 5.0)), // solid red fog by dist=5
        lit_entity_batches: vec![
            LitEntityBatch::opaque(
                EntityBatchTexture::Extra(ExtraEntityTexture::BeaconBeam),
                beacon_quad.clone(),
                beacon_idx.clone(),
                15,
                15,
            )
            .with_fullbright(true)
            .with_unshaded(true)
            .with_no_fog(no_fog),
        ],
        ..FrameExtras::default()
    };
    let mut renderer = HeadlessRenderer::new(32, 32, resources);
    let noon = Some(LightmapParams::default());
    let (_, rgba_fogged) = renderer
        .render_rgba([8.0, 64.0, 8.0], 180.0, 0.0, 70.0, &fog_extras(false), noon, [15.5 / 16.0; 2], &[])
        .expect("render fogged beacon");
    let (_, rgba_nofog) = renderer
        .render_rgba([8.0, 64.0, 8.0], 180.0, 0.0, 70.0, &fog_extras(true), noon, [15.5 / 16.0; 2], &[])
        .expect("render no_fog beacon");
    let center_off = (16 * 32 + 16) * 4;
    assert!(
        rgba_fogged[center_off] > 200 && rgba_fogged[center_off + 1] < 30,
        "fogged quad at dist=48 must blend to red fog: {:?}",
        &rgba_fogged[center_off..center_off + 4]
    );
    assert!(
        rgba_nofog[center_off + 1] > 180 && rgba_nofog[center_off] < 40,
        "no_fog beacon quad at dist=48 must stay vivid green immune to fog: {:?}",
        &rgba_nofog[center_off..center_off + 4]
    );
}
