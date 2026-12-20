use super::*;

#[test]
fn gpu_third_party_optifine_iris_pack_compatibility_suite() {
    use std::io::Write;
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
    let (w, h) = (320u32, 180u32);
    let mut gpu = GpuState::new_offscreen(w, h, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    gpu.fixed_elapsed_ms = Some(15_000);

    // Build simple scene: grass ground, stone pillar, water strip
    let mut mesh = ChunkMeshData::default();
    let push_top = |verts: &mut Vec<TerrainVertex>,
                        idxs: &mut Vec<u32>,
                        classes: &mut Vec<u8>,
                        x: f32,
                        y: f32,
                        z: f32,
                        u0: f32,
                        v0: f32,
                        cls: u8| {
        let base = verts.len() as u32;
        let u1 = u0 + 0.25;
        let v1 = v0 + 0.25;
        for (p, uv) in [
            ([x, y, z], [u0, v0]),
            ([x, y, z + 1.0], [u0, v1]),
            ([x + 1.0, y, z + 1.0], [u1, v1]),
            ([x + 1.0, y, z], [u1, v0]),
        ] {
            verts.push(TerrainVertex {
                pos: p,
                uv,
                color_shade: [1.0, 1.0, 1.0, 1.0],
                light_uv: [0.05, 0.95],
            });
            classes.push(cls);
        }
        idxs.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };
    for z in 0..16 {
        for x in 0..16 {
            let is_water = (10..=13).contains(&x);
            if is_water {
                push_top(
                    &mut mesh.trans_verts,
                    &mut mesh.trans_indices,
                    &mut mesh.trans_classes,
                    x as f32,
                    63.9,
                    z as f32,
                    0.5,
                    0.0,
                    shaderpack::block_class::WATER,
                );
            } else {
                push_top(
                    &mut mesh.opaque_verts,
                    &mut mesh.opaque_indices,
                    &mut mesh.opaque_classes,
                    x as f32,
                    64.0,
                    z as f32,
                    0.0,
                    0.0,
                    shaderpack::block_class::GRASS_BLOCK,
                );
            }
        }
    }
    // Stone caster block at (7, 65..67, 8)
    for y in 64..67 {
        let yf = y as f32;
        let base = mesh.opaque_verts.len() as u32;
        for (p, uv) in [
            ([7.0, yf, 8.0], [0.25, 0.0]),
            ([7.0, yf + 1.0, 8.0], [0.25, 0.25]),
            ([8.0, yf + 1.0, 8.0], [0.5, 0.25]),
            ([8.0, yf, 8.0], [0.5, 0.0]),
        ] {
            mesh.opaque_verts.push(TerrainVertex {
                pos: p,
                uv,
                color_shade: [0.9, 0.9, 0.9, 1.0],
                light_uv: [0.05, 0.95],
            });
            mesh.opaque_classes.push(shaderpack::block_class::STONE);
        }
        mesh.opaque_indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    gpu.upload_chunk(ChunkPos::new(0, 0), &mesh);

    let cam = Camera {
        pos: DVec3::new(3.0, 67.5, 3.0),
        yaw: 0.78,
        pitch: -0.32,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];

    let mut extras = FrameExtras::default();
    extras.selected_block = Some(valkyria_core::BlockPos::new(7, 65, 8));
    extras.debug_line_verts = vec![
        LineVertex { pos: [7.0, 64.0, 8.0], color: [1.0, 1.0, 0.0, 1.0] },
        LineVertex { pos: [8.0, 67.0, 9.0], color: [1.0, 1.0, 0.0, 1.0] },
    ];
    extras.particle_verts = vec![
        ParticleVertex { pos: [6.0, 65.0, 7.0], uv: [0.0, 0.0], color: [1.0, 1.0, 1.0, 0.9] },
        ParticleVertex { pos: [6.5, 65.0, 7.0], uv: [0.25, 0.0], color: [1.0, 1.0, 1.0, 0.9] },
        ParticleVertex { pos: [6.5, 65.5, 7.0], uv: [0.25, 0.25], color: [1.0, 1.0, 1.0, 0.9] },
    ];
    extras.particle_indices = vec![0, 1, 2];

    let (_, vanilla_before) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("vanilla baseline");

    let tmp = std::env::temp_dir().join(format!(
        "valkyria_third_party_sp_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let cache_dir = tmp.join("cache");
    std::fs::create_dir_all(&tmp).unwrap();

    // -------------------------------------------------------------------------
    // PACK 1: Legacy GLSL 120 Sildur's/Chocapic-style .zip (nested wrapper dir,
    // profile inheritance, uniform float worldTime, saturate(), 4-stage composite
    // ping-pong, AND shadowed uniform names `float rainStrength`, `float shadow`,
    // `vec4 tex`, `vec3 fogColor`, `float near`, `float far`!)
    // -------------------------------------------------------------------------
    let p1_zip = tmp.join("SildursLike_GLSL120.zip");
    {
        let f = std::fs::File::create(&p1_zip).unwrap();
        let mut zip = zip::ZipWriter::new(f);
        let opt = zip::write::SimpleFileOptions::default();
        let p1_files: &[(&str, &str)] = &[
            (
                "SildursLike_v1/shaders/shaders.properties",
                "shadow.enabled=true\n\
                 profile.LOW=SHADOW_RES=512 !EXTRA_BLOOM\n\
                 profile.HIGH=profile.LOW SHADOW_RES=1024 EXTRA_BLOOM\n",
            ),
            (
                "SildursLike_v1/shaders/lib/helper.glsl",
                "#define SHADOW_RES 512 // [512 1024]\n\
                 #define EXTRA_BLOOM // Extra bloom\n\
                 const int shadowMapResolution = SHADOW_RES;\n\
                 vec3 applyAtmo(vec3 col, float rainStrength, vec3 fogColor, float near, float far) {\n\
                     float fogMix = saturate((far - near) * 0.0005 + rainStrength * 0.25);\n\
                     return mix(col, fogColor, fogMix * 0.2);\n\
                 }\n",
            ),
            (
                "SildursLike_v1/shaders/shadow.vsh",
                "#version 120\n\
                 #include \"/lib/helper.glsl\"\n\
                 void main() {\n\
                     gl_Position = gl_ModelViewProjectionMatrix * gl_Vertex;\n\
                     gl_TexCoord[0] = gl_MultiTexCoord0;\n\
                 }\n",
            ),
            (
                "SildursLike_v1/shaders/shadow.fsh",
                "#version 120\n\
                 uniform sampler2D texture;\n\
                 void main() {\n\
                     vec4 tex = texture2D(texture, gl_TexCoord[0].st);\n\
                     if (tex.a < 0.1) discard;\n\
                     gl_FragData[0] = tex;\n\
                 }\n",
            ),
            (
                "SildursLike_v1/shaders/gbuffers_terrain.vsh",
                "#version 120\n\
                 #include \"lib/helper.glsl\"\n\
                 void main() {\n\
                     vec4 vp = gl_ModelViewMatrix * gl_Vertex;\n\
                     gl_FogFragCoord = length(vp.xyz);\n\
                     gl_Position = gl_ProjectionMatrix * vp;\n\
                     gl_TexCoord[0] = gl_MultiTexCoord0;\n\
                     gl_TexCoord[1] = gl_TextureMatrix[1] * gl_MultiTexCoord1;\n\
                     gl_FrontColor = gl_Color;\n\
                 }\n",
            ),
            (
                "SildursLike_v1/shaders/gbuffers_terrain.fsh",
                "#version 120\n\
                 #include \"/lib/helper.glsl\"\n\
                 uniform sampler2D texture;\n\
                 uniform sampler2D lightmap;\n\
                 uniform float worldTime;\n\
                 void main() {\n\
                     vec4 tex = texture2D(texture, gl_TexCoord[0].st) * gl_Color;\n\
                     tex.rgb *= texture2D(lightmap, gl_TexCoord[1].st).rgb;\n\
                     float timeTint = 0.95 + 0.05 * sin(worldTime * 0.001);\n\
                     vec3 shaded = applyAtmo(tex.rgb * timeTint, rainStrength, fogColor, near, far);\n\
                     /* DRAWBUFFERS:012 */\n\
                     gl_FragData[0] = vec4(shaded, tex.a);\n\
                     gl_FragData[1] = vec4(0.5, 1.0, 0.5, 1.0);\n\
                     gl_FragData[2] = vec4(gl_TexCoord[1].st, 0.0, 1.0);\n\
                 }\n",
            ),
            (
                "SildursLike_v1/shaders/composite.vsh",
                "#version 120\nvarying vec2 texcoord;\nvoid main() { gl_Position = ftransform(); texcoord = gl_MultiTexCoord0.xy; }\n",
            ),
            (
                "SildursLike_v1/shaders/composite.fsh",
                "#version 120\n\
                 uniform sampler2D colortex0;\n\
                 uniform sampler2D shadowtex0;\n\
                 varying vec2 texcoord;\n\
                 void main() {\n\
                     vec4 col = texture2D(colortex0, texcoord);\n\
                     float shadow = shadow2D(shadowtex0, vec3(texcoord, 0.5)).r;\n\
                     col.rgb *= mix(0.75, 1.05, shadow);\n\
                     /* DRAWBUFFERS:0 */\n\
                     gl_FragData[0] = col;\n\
                 }\n",
            ),
            (
                "SildursLike_v1/shaders/composite1.vsh",
                "#version 120\nvarying vec2 texcoord;\nvoid main() { gl_Position = ftransform(); texcoord = gl_MultiTexCoord0.xy; }\n",
            ),
            (
                "SildursLike_v1/shaders/composite1.fsh",
                "#version 120\nuniform sampler2D colortex0;\nvarying vec2 texcoord;\nvoid main() { /* DRAWBUFFERS:0 */ gl_FragData[0] = texture2D(colortex0, texcoord) * vec4(1.02, 1.01, 0.99, 1.0); }\n",
            ),
            (
                "SildursLike_v1/shaders/composite2.vsh",
                "#version 120\nvarying vec2 texcoord;\nvoid main() { gl_Position = ftransform(); texcoord = gl_MultiTexCoord0.xy; }\n",
            ),
            (
                "SildursLike_v1/shaders/composite2.fsh",
                "#version 120\nuniform sampler2D colortex0;\nvarying vec2 texcoord;\nvoid main() { /* DRAWBUFFERS:0 */ gl_FragData[0] = texture2D(colortex0, texcoord); }\n",
            ),
            (
                "SildursLike_v1/shaders/composite3.vsh",
                "#version 120\nvarying vec2 texcoord;\nvoid main() { gl_Position = ftransform(); texcoord = gl_MultiTexCoord0.xy; }\n",
            ),
            (
                "SildursLike_v1/shaders/composite3.fsh",
                "#version 120\nuniform sampler2D colortex0;\nvarying vec2 texcoord;\nvoid main() { /* DRAWBUFFERS:0 */ gl_FragData[0] = texture2D(colortex0, texcoord); }\n",
            ),
            (
                "SildursLike_v1/shaders/final.vsh",
                "#version 120\nvarying vec2 texcoord;\nvoid main() { gl_Position = ftransform(); texcoord = gl_MultiTexCoord0.xy; }\n",
            ),
            (
                "SildursLike_v1/shaders/final.fsh",
                "#version 120\nuniform sampler2D colortex0;\nvarying vec2 texcoord;\nvoid main() { gl_FragColor = vec4(saturate(texture2D(colortex0, texcoord).rgb), 1.0); }\n",
            ),
        ];
        for &(name, src) in p1_files {
            zip.start_file(name, opt).unwrap();
            zip.write_all(src.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }
    let p1_entry = shaderpack::ShaderPackEntry {
        name: "SildursLike_GLSL120.zip".to_string(),
        path: p1_zip.clone(),
        is_zip: true,
    };
    let p1_compiled = shaderpack::load_and_compile_shader_pack(&p1_entry, 0, Some(&cache_dir))
        .expect("compile Pack 1 (GLSL 120 Sildurs-like)");
    assert!(
        p1_compiled.report.warnings.is_empty(),
        "Pack 1 warnings: {:?}",
        p1_compiled.report.warnings
    );
    assert_eq!(p1_compiled.composite_passes, vec![0, 1, 2, 3]);
    // Verify profile inheritance (`profile.HIGH` inherited `SHADOW_RES=1024` + `EXTRA_BLOOM=true`)
    let high_prof = p1_compiled
        .profiles
        .iter()
        .find(|p| p.name == "HIGH")
        .expect("HIGH profile");
    assert!(high_prof
        .overrides
        .iter()
        .any(|(k, v)| k == "SHADOW_RES" && v == "1024"));
    assert!(high_prof
        .overrides
        .iter()
        .any(|(k, v)| k == "EXTRA_BLOOM" && v == "true"));

    gpu.set_shader_pack(Some(p1_compiled)).expect("mount Pack 1");
    extras.shader_state = Some(shaderpack::vk_pipeline::ShaderFrameState::default());
    let (_, p1_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 1");
    let p1_inv = headless::analyze_frame_invariants(&p1_rgba, w, h);
    assert!(
        p1_inv.black_pixel_ratio < 0.2 && p1_inv.luminance_stddev > 8.0,
        "Pack 1 rendered blank: {:?}",
        p1_inv
    );

    // -------------------------------------------------------------------------
    // PACK 2: Modern GLSL 330 Core Iris/BSL-style unpacked directory with
    // `in`/`out`, `flat out int`, `/* RENDERTARGETS : 0, 1, 2 */`, `layout(location=N) out`,
    // `texelFetch`, `textureSize`, custom 32x32 `noisetex.png`, `colortex0ClearColor`,
    // AND `world-1` Nether shader override (verifying zero dimension cache collision!)
    // -------------------------------------------------------------------------
    let p2_dir = tmp.join("IrisModern330");
    std::fs::create_dir_all(p2_dir.join("shaders/textures")).unwrap();
    std::fs::create_dir_all(p2_dir.join("shaders/world-1")).unwrap();
    let mut noise_img = image::RgbaImage::new(32, 32);
    for y in 0..32u32 {
        for x in 0..32u32 {
            noise_img.put_pixel(x, y, image::Rgba([(x * 8) as u8, (y * 8) as u8, 128, 255]));
        }
    }
    noise_img
        .save(p2_dir.join("shaders/textures/custom_noise.png"))
        .unwrap();
    std::fs::write(
        p2_dir.join("shaders/shaders.properties"),
        "shadow.enabled=false\ntexture.noise=textures/custom_noise.png\n",
    )
    .unwrap();
    std::fs::write(
        p2_dir.join("shaders/gbuffers_terrain.vsh"),
        "#version 330 compatibility\n\
         out vec2 uv;\n\
         out vec4 vcol;\n\
         flat out int matId;\n\
         void main() {\n\
             gl_Position = ftransform();\n\
             uv = gl_MultiTexCoord0.xy;\n\
             vcol = gl_Color;\n\
             matId = int(mc_Entity.x);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p2_dir.join("shaders/gbuffers_terrain.fsh"),
        "#version 330 compatibility\n\
         const vec4 colortex0ClearColor = vec4(0.15, 0.35, 0.75, 1.0);\n\
         uniform sampler2D gtexture;\n\
         in vec2 uv;\n\
         in vec4 vcol;\n\
         flat in int matId;\n\
         layout(location = 0) out vec4 outColor;\n\
         layout(location = 1) out vec4 outAux;\n\
         layout(location = 2) out vec4 outMat;\n\
         void main() {\n\
             /* RENDERTARGETS : 0, 1, 2 */\n\
             outColor = texture(gtexture, uv) * vcol;\n\
             outAux = vec4(0.5, 0.5, 1.0, 1.0);\n\
             outMat = vec4(float(matId) * 0.01, 0.0, 0.0, 1.0);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p2_dir.join("shaders/final.vsh"),
        "#version 330 compatibility\nout vec2 uv;\nvoid main() { gl_Position = ftransform(); uv = gl_MultiTexCoord0.xy; }\n",
    )
    .unwrap();
    std::fs::write(
        p2_dir.join("shaders/final.fsh"),
        "#version 330 compatibility\n\
         uniform sampler2D colortex0;\n\
         uniform sampler2D noisetex;\n\
         in vec2 uv;\n\
         layout(location = 0) out vec4 fragColor;\n\
         void main() {\n\
             ivec2 sz = textureSize(colortex0, 0);\n\
             ivec2 px = clamp(ivec2(uv * vec2(sz)), ivec2(0), sz - ivec2(1));\n\
             vec3 c = texelFetch(colortex0, px, 0).rgb;\n\
             vec3 n = texture(noisetex, uv).rgb;\n\
             fragColor = vec4(mix(c, c * vec3(0.85, 0.95, 1.15), 0.25) + n * 0.02, 1.0);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p2_dir.join("shaders/world-1/final.fsh"),
        "#version 330 compatibility\n\
         uniform sampler2D colortex0;\n\
         in vec2 uv;\n\
         layout(location = 0) out vec4 fragColor;\n\
         void main() {\n\
             vec3 c = texture(colortex0, uv).rgb;\n\
             fragColor = vec4(c * vec3(1.55, 0.42, 0.22), 1.0);\n\
         }\n",
    )
    .unwrap();
    let p2_entry = shaderpack::ShaderPackEntry {
        name: "IrisModern330".to_string(),
        path: p2_dir.clone(),
        is_zip: false,
    };
    let p2_ow = shaderpack::load_and_compile_shader_pack(&p2_entry, 0, Some(&cache_dir))
        .expect("compile Pack 2 Overworld");
    assert!(
        p2_ow.report.warnings.is_empty(),
        "Pack 2 OW warnings: {:?}",
        p2_ow.report.warnings
    );
    assert!(p2_ow.custom_noisetex.as_ref().is_some_and(|n| n.0 == 32 && n.1 == 32));
    gpu.set_shader_pack(Some(p2_ow)).expect("mount Pack 2 OW");
    let (_, p2_ow_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 2 OW");

    let p2_nether = shaderpack::load_and_compile_shader_pack(&p2_entry, -1, Some(&cache_dir))
        .expect("compile Pack 2 Nether (world-1)");
    assert!(
        p2_nether.report.warnings.is_empty(),
        "Pack 2 Nether warnings: {:?}",
        p2_nether.report.warnings
    );
    gpu.set_shader_pack(Some(p2_nether))
        .expect("mount Pack 2 Nether");
    let (_, p2_nether_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 2 Nether");
    let ow_vs_nether = compare_frames(&p2_ow_rgba, &p2_nether_rgba);
    assert!(
        ow_vs_nether.mse > 200.0,
        "world-1 Nether override did not diverge from Overworld! mse={}",
        ow_vs_nether.mse
    );

    // -------------------------------------------------------------------------
    // PACK 3: Minimalist 2-file Vanilla-Plus pack (ONLY `gbuffers_terrain`,
    // zero shadow/deferred/composite/final/basic -> synthesized `final` & `gbuffers_basic`!)
    // -------------------------------------------------------------------------
    let p3_dir = tmp.join("MinimalVanillaPlus");
    std::fs::create_dir_all(p3_dir.join("shaders")).unwrap();
    std::fs::write(
        p3_dir.join("shaders/gbuffers_terrain.vsh"),
        "#version 120\nvarying vec2 uv;\nvarying vec4 col;\nvoid main() { gl_Position = ftransform(); uv = gl_MultiTexCoord0.xy; col = gl_Color; }\n",
    )
    .unwrap();
    std::fs::write(
        p3_dir.join("shaders/gbuffers_terrain.fsh"),
        "#version 120\nuniform sampler2D texture;\nvarying vec2 uv;\nvarying vec4 col;\nvoid main() { gl_FragData[0] = texture2D(texture, uv) * col * vec4(1.08, 1.04, 0.96, 1.0); }\n",
    )
    .unwrap();
    let p3_entry = shaderpack::ShaderPackEntry {
        name: "MinimalVanillaPlus".to_string(),
        path: p3_dir.clone(),
        is_zip: false,
    };
    let p3_compiled = shaderpack::load_and_compile_shader_pack(&p3_entry, 0, Some(&cache_dir))
        .expect("compile Pack 3 Minimalist");
    assert!(p3_compiled.programs.contains_key(&shaderpack::ShaderProgramId::Final));
    assert!(p3_compiled.programs.contains_key(&shaderpack::ShaderProgramId::GbuffersBasic));
    gpu.set_shader_pack(Some(p3_compiled)).expect("mount Pack 3");
    let (_, p3_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 3");
    let p3_inv = headless::analyze_frame_invariants(&p3_rgba, w, h);
    assert!(
        p3_inv.black_pixel_ratio < 0.2 && p3_inv.luminance_stddev > 8.0,
        "Pack 3 minimalist pack rendered blank: {:?}",
        p3_inv
    );

    // -------------------------------------------------------------------------
    // PACK 4: Modern Iris 1.6+ Core-Profile (`#version 330 core`, `vaPosition`,
    // `vaUV0`, `vaUV2`, `vaColor`, `vaNormal`, `at_midBlock`, `modelViewMatrix`,
    // `projectionMatrix`, `normalMatrix`, `chunkOffset`, `layout(location=0) in`)
    // -------------------------------------------------------------------------
    let p4_dir = tmp.join("IrisCore16");
    std::fs::create_dir_all(p4_dir.join("shaders")).unwrap();
    std::fs::write(
        p4_dir.join("shaders/shaders.properties"),
        "shadow.enabled=false\n",
    )
    .unwrap();
    std::fs::write(
        p4_dir.join("shaders/gbuffers_terrain.vsh"),
        "#version 330 core\n\
         layout(location = 0) in vec3 vaPosition;\n\
         in vec2 vaUV0;\n\
         in ivec2 vaUV2;\n\
         in vec4 vaColor;\n\
         in vec3 vaNormal;\n\
         in vec3 at_midBlock;\n\
         uniform mat4 modelViewMatrix;\n\
         uniform mat4 projectionMatrix;\n\
         uniform mat3 normalMatrix;\n\
         uniform vec3 chunkOffset;\n\
         out vec2 texCoord;\n\
         out vec2 lmCoord;\n\
         out vec4 vertColor;\n\
         out vec3 viewNorm;\n\
         void main() {\n\
             vec3 pos = vaPosition + chunkOffset + at_midBlock * 0.0;\n\
             gl_Position = projectionMatrix * modelViewMatrix * vec4(pos, 1.0);\n\
             texCoord = vaUV0;\n\
             lmCoord = vec2(vaUV2) / 240.0;\n\
             vertColor = vaColor;\n\
             viewNorm = normalize(normalMatrix * vaNormal);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p4_dir.join("shaders/gbuffers_terrain.fsh"),
        "#version 330 core\n\
         uniform sampler2D gtexture;\n\
         in vec2 texCoord;\n\
         in vec2 lmCoord;\n\
         in vec4 vertColor;\n\
         in vec3 viewNorm;\n\
         out vec4 fragColor;\n\
         void main() {\n\
             vec4 col = texture2D(gtexture, texCoord, -0.5) * vertColor;\n\
             if (col.a < 0.1) discard;\n\
             float shade = 0.65 + 0.35 * max(viewNorm.y, 0.0);\n\
             fragColor = vec4(col.rgb * shade * (0.4 + 0.6 * max(lmCoord.x, lmCoord.y)), col.a);\n\
         }\n",
    )
    .unwrap();
    let p4_entry = shaderpack::ShaderPackEntry {
        name: "IrisCore16".to_string(),
        path: p4_dir.clone(),
        is_zip: false,
    };
    let p4_compiled = shaderpack::load_and_compile_shader_pack(&p4_entry, 0, Some(&cache_dir))
        .expect("compile Pack 4 Iris 1.6+ Core-Profile");
    assert!(
        p4_compiled.report.warnings.is_empty(),
        "Pack 4 Core-Profile warnings: {:?}",
        p4_compiled.report.warnings
    );
    gpu.set_shader_pack(Some(p4_compiled))
        .expect("mount Pack 4 Core-Profile");
    let (_, p4_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 4 Core-Profile");
    let p4_inv = headless::analyze_frame_invariants(&p4_rgba, w, h);
    assert!(
        p4_inv.black_pixel_ratio < 0.2 && p4_inv.luminance_stddev > 8.0,
        "Pack 4 Iris Core-Profile rendered blank: {:?}",
        p4_inv
    );

    // -------------------------------------------------------------------------
    // PACK 5: Conditional Preprocessor Directives (`#if`/`#elif`/`#else`/`#endif`),
    // commented `// /* DRAWBUFFERS:0123 */` ignore, legacy `size.buffer.gaux1=0.5`,
    // `gbuffers_terrain_solid`, `colortex8` alias, `gl_NormalScale`, `shadow2DProjLod`!
    // -------------------------------------------------------------------------
    let p5_dir = tmp.join("ConditionalBSLStyle");
    std::fs::create_dir_all(p5_dir.join("shaders")).unwrap();
    std::fs::write(
        p5_dir.join("shaders/shaders.properties"),
        "size.buffer.gaux1=0.5\n",
    )
    .unwrap();
    std::fs::write(
        p5_dir.join("shaders/shadow.vsh"),
        "#version 120\nvoid main() { gl_Position = ftransform(); }\n",
    )
    .unwrap();
    std::fs::write(
        p5_dir.join("shaders/shadow.fsh"),
        "#version 120\n\
         #define SHADOW_QUALITY 2\n\
         #if SHADOW_QUALITY == 2\n\
         const int shadowMapResolution = 2048;\n\
         #elif SHADOW_QUALITY == 1\n\
         const int shadowMapResolution = 1024;\n\
         #else\n\
         const int shadowMapResolution = 512;\n\
         #endif\n\
         void main() { gl_FragData[0] = vec4(1.0); }\n",
    )
    .unwrap();
    std::fs::write(
        p5_dir.join("shaders/gbuffers_terrain_solid.vsh"),
        "#version 120\n\
         varying vec2 uv;\n\
         varying vec4 col;\n\
         varying vec3 nrm;\n\
         void main() {\n\
             gl_Position = ftransform();\n\
             uv = gl_MultiTexCoord0.xy;\n\
             col = gl_Color;\n\
             nrm = normalize(gl_NormalMatrix * gl_Normal * gl_NormalScale);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p5_dir.join("shaders/gbuffers_terrain_solid.fsh"),
        "#version 120\n\
         #define EXTRA_BUF\n\
         uniform sampler2D texture;\n\
         varying vec2 uv;\n\
         varying vec4 col;\n\
         varying vec3 nrm;\n\
         void main() {\n\
             vec4 c = texture2D(texture, uv) * col;\n\
             // /* DRAWBUFFERS:0123 */\n\
             #ifdef EXTRA_BUF\n\
             /* DRAWBUFFERS:01 */\n\
             gl_FragData[0] = c;\n\
             gl_FragData[1] = vec4(nrm * 0.5 + 0.5, 1.0);\n\
             #else\n\
             /* DRAWBUFFERS:0 */\n\
             gl_FragData[0] = c;\n\
             #endif\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p5_dir.join("shaders/gbuffers_terrain.vsh"),
        "#version 120\nvarying vec2 uv;\nvarying vec4 col;\nvoid main() { gl_Position = ftransform(); uv = gl_MultiTexCoord0.xy; col = gl_Color; }\n",
    )
    .unwrap();
    std::fs::write(
        p5_dir.join("shaders/gbuffers_terrain.fsh"),
        "#version 120\nuniform sampler2D texture;\nvarying vec2 uv;\nvarying vec4 col;\nvoid main() { vec4 c = texture2D(texture, uv) * col; if (c.a < 0.1) discard; /* DRAWBUFFERS:01 */ gl_FragData[0] = c; gl_FragData[1] = vec4(0.5, 1.0, 0.5, 1.0); }\n",
    )
    .unwrap();
    std::fs::write(
        p5_dir.join("shaders/final.vsh"),
        "#version 120\nvarying vec2 uv;\nvoid main() { gl_Position = ftransform(); uv = gl_MultiTexCoord0.xy; }\n",
    )
    .unwrap();
    std::fs::write(
        p5_dir.join("shaders/final.fsh"),
        "#version 120\n\
         uniform sampler2D colortex0;\n\
         uniform sampler2D colortex1;\n\
         uniform sampler2D colortex8;\n\
         uniform sampler2D shadowtex0;\n\
         varying vec2 uv;\n\
         void main() {\n\
             vec3 c = texture2D(colortex0, uv).rgb;\n\
             vec3 n = texture2D(colortex1, uv).rgb;\n\
             float s = shadow2DProjLod(shadowtex0, vec4(uv, 0.5, 1.0), 0.0).r;\n\
             vec3 unused8 = texture2D(colortex8, uv).rgb;\n\
             gl_FragColor = vec4(c * (0.75 + 0.25 * n.y) * (0.85 + 0.15 * s) + unused8 * 0.0, 1.0);\n\
         }\n",
    )
    .unwrap();
    let p5_entry = shaderpack::ShaderPackEntry {
        name: "ConditionalBSLStyle".to_string(),
        path: p5_dir.clone(),
        is_zip: false,
    };
    let p5_compiled = shaderpack::load_and_compile_shader_pack(&p5_entry, 0, Some(&cache_dir))
        .expect("compile Pack 5 ConditionalBSLStyle");
    assert!(
        p5_compiled.report.warnings.is_empty(),
        "Pack 5 warnings: {:?}",
        p5_compiled.report.warnings
    );
    assert_eq!(
        p5_compiled.config.shadow_map_resolution, 2048,
        "Conditional #if SHADOW_QUALITY==2 must select 2048, not #else 512!"
    );
    assert_eq!(
        p5_compiled.config.colortex_scale[4],
        (0.5, 0.5),
        "Legacy size.buffer.gaux1=0.5 must scale colortex4 to (0.5, 0.5)"
    );
    assert_eq!(
        p5_compiled.programs[&shaderpack::ShaderProgramId::GbuffersTerrainSolid].draw_buffers,
        vec![0, 1],
        "Conditional #ifdef EXTRA_BUF must select DRAWBUFFERS:01 and ignore // comment & #else!"
    );
    gpu.set_shader_pack(Some(p5_compiled))
        .expect("mount Pack 5 ConditionalBSLStyle");
    let (_, p5_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 5 ConditionalBSLStyle");
    let p5_inv = headless::analyze_frame_invariants(&p5_rgba, w, h);
    assert!(
        p5_inv.black_pixel_ratio < 0.2 && p5_inv.luminance_stddev > 8.0,
        "Pack 5 rendered blank: {:?}",
        p5_inv
    );

    // -------------------------------------------------------------------------
    // PACK 6: Modern GLSL 330 Core `uniform sampler2DShadow shadowtex0;` +
    // `texture(shadowtex0, vec3)` + `textureProj(shadowtex0, vec4)` + `/* RENDERTARGETS: 0,1 */`
    // + `gl_Fog.start / gl_Fog.end / gl_Fog.color` (Complementary Reimagined / BSL v8.4+ style!)
    // -------------------------------------------------------------------------
    let p6_dir = tmp.join("Complementary330Shadow");
    std::fs::create_dir_all(p6_dir.join("shaders")).unwrap();
    std::fs::write(
        p6_dir.join("shaders/shadow.vsh"),
        "#version 330 core\n\
         in vec3 vaPosition;\n\
         uniform mat4 modelViewMatrix;\n\
         uniform mat4 projectionMatrix;\n\
         void main() { gl_Position = projectionMatrix * modelViewMatrix * vec4(vaPosition, 1.0); }\n",
    )
    .unwrap();
    std::fs::write(
        p6_dir.join("shaders/shadow.fsh"),
        "#version 330 core\n\
         const int shadowMapResolution = 1024;\n\
         const bool shadowHardwareFiltering = true;\n\
         layout(location = 0) out vec4 fragOut;\n\
         void main() { fragOut = vec4(1.0); }\n",
    )
    .unwrap();
    std::fs::write(
        p6_dir.join("shaders/gbuffers_terrain.vsh"),
        "#version 330 core\n\
         in vec3 vaPosition;\n\
         in vec2 vaUV0;\n\
         in vec4 vaColor;\n\
         in vec3 vaNormal;\n\
         uniform mat4 modelViewMatrix;\n\
         uniform mat4 projectionMatrix;\n\
         uniform mat3 normalMatrix;\n\
         out vec2 vUv;\n\
         out vec4 vCol;\n\
         out vec3 vNorm;\n\
         void main() {\n\
             gl_Position = projectionMatrix * modelViewMatrix * vec4(vaPosition, 1.0);\n\
             vUv = vaUV0;\n\
             vCol = vaColor;\n\
             vNorm = normalize(normalMatrix * vaNormal);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p6_dir.join("shaders/gbuffers_terrain.fsh"),
        "#version 330 core\n\
         uniform sampler2D gtexture;\n\
         in vec2 vUv;\n\
         in vec4 vCol;\n\
         in vec3 vNorm;\n\
         layout(location = 0) out vec4 outColor;\n\
         layout(location = 1) out vec4 outNormal;\n\
         void main() {\n\
             vec4 c = texture(gtexture, vUv) * vCol;\n\
             if (c.a < 0.1) discard;\n\
             /* RENDERTARGETS: 0,1 */\n\
             outColor = c;\n\
             outNormal = vec4(vNorm * 0.5 + 0.5, 1.0);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p6_dir.join("shaders/composite.vsh"),
        "#version 330 core\n\
         in vec3 vaPosition;\n\
         in vec2 vaUV0;\n\
         out vec2 vUv;\n\
         void main() {\n\
             gl_Position = vec4(vaPosition.xy, 0.0, 1.0);\n\
             vUv = vaUV0;\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p6_dir.join("shaders/composite.fsh"),
        "#version 330 core\n\
         uniform sampler2D colortex0;\n\
         uniform sampler2D colortex1;\n\
         uniform sampler2D depthtex0;\n\
         uniform sampler2DShadow shadowtex0;\n\
         uniform mat4 gbufferProjectionInverse;\n\
         uniform mat4 gbufferModelViewInverse;\n\
         uniform mat4 shadowModelView;\n\
         uniform mat4 shadowProjection;\n\
         in vec2 vUv;\n\
         layout(location = 0) out vec4 outLit;\n\
         void main() {\n\
             vec4 alb = texture(colortex0, vUv);\n\
             float d = texture(depthtex0, vUv).r;\n\
             vec4 vp = gbufferProjectionInverse * vec4(vec3(vUv, d) * 2.0 - 1.0, 1.0);\n\
             vec3 viewP = vp.xyz / vp.w;\n\
             vec4 sp = shadowProjection * shadowModelView * gbufferModelViewInverse * vec4(viewP, 1.0);\n\
             vec3 suv = sp.xyz / sp.w * 0.5 + 0.5;\n\
             float sh = texture(shadowtex0, vec3(suv.xy, suv.z - 0.002));\n\
             float shP = textureProj(shadowtex0, vec4(suv.xy, suv.z - 0.002, 1.0));\n\
             float fogF = clamp((length(viewP) - gl_Fog.start) / max(gl_Fog.end - gl_Fog.start, 1.0), 0.0, 1.0);\n\
             vec3 col = mix(alb.rgb * (0.4 + 0.6 * 0.5 * (sh + shP)), gl_Fog.color.rgb, fogF * 0.3);\n\
             /* RENDERTARGETS: 0 */\n\
             outLit = vec4(col, 1.0);\n\
         }\n",
    )
    .unwrap();
    let p6_entry = shaderpack::ShaderPackEntry {
        name: "Complementary330Shadow".to_string(),
        path: p6_dir.clone(),
        is_zip: false,
    };
    let p6_compiled = shaderpack::load_and_compile_shader_pack(&p6_entry, 0, Some(&cache_dir))
        .expect("compile Pack 6 Complementary330Shadow");
    assert!(
        p6_compiled.report.warnings.is_empty(),
        "Pack 6 Complementary330Shadow warnings: {:?}",
        p6_compiled.report.warnings
    );
    gpu.set_shader_pack(Some(p6_compiled))
        .expect("mount Pack 6 Complementary330Shadow");
    let (_, p6_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 6 Complementary330Shadow");
    let p6_inv = headless::analyze_frame_invariants(&p6_rgba, w, h);
    assert!(
        p6_inv.black_pixel_ratio < 0.2 && p6_inv.luminance_stddev > 8.0,
        "Pack 6 Complementary330Shadow rendered blank: {:?}",
        p6_inv
    );

    // -------------------------------------------------------------------------
    // PACK 7: Colored Translucent Shadows (`shadowcolor0` + `shadowtex1`) +
    // Pre-Translucent Depth (`depthtex1`) + Temporal Reprojection Uniforms
    // (`gbufferPreviousModelView`, `gbufferPreviousProjection`, `previousCameraPosition`,
    // `centerDepthSmooth`, `eyeBrightnessSmooth`, `frameCounter`) — SEUS / BSL / Photon TAA!
    // -------------------------------------------------------------------------
    let p7_dir = tmp.join("ShadowColorTemporal");
    std::fs::create_dir_all(p7_dir.join("shaders")).unwrap();
    std::fs::write(
        p7_dir.join("shaders/shadow.vsh"),
        "#version 120\n\
         varying vec2 uv;\n\
         varying vec4 col;\n\
         void main() {\n\
             gl_Position = ftransform();\n\
             uv = gl_MultiTexCoord0.xy;\n\
             col = gl_Color;\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p7_dir.join("shaders/shadow.fsh"),
        "#version 120\n\
         const int shadowMapResolution = 512;\n\
         uniform sampler2D texture;\n\
         varying vec2 uv;\n\
         varying vec4 col;\n\
         void main() {\n\
             vec4 c = texture2D(texture, uv) * col;\n\
             if (c.a < 0.1) discard;\n\
             gl_FragData[0] = vec4(c.rgb, c.a);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p7_dir.join("shaders/gbuffers_terrain.vsh"),
        "#version 120\n\
         varying vec2 uv;\n\
         varying vec4 col;\n\
         void main() {\n\
             gl_Position = ftransform();\n\
             uv = gl_MultiTexCoord0.xy;\n\
             col = gl_Color;\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p7_dir.join("shaders/gbuffers_terrain.fsh"),
        "#version 120\n\
         uniform sampler2D texture;\n\
         varying vec2 uv;\n\
         varying vec4 col;\n\
         void main() {\n\
             vec4 c = texture2D(texture, uv) * col;\n\
             if (c.a < 0.1) discard;\n\
             /* DRAWBUFFERS:0 */\n\
             gl_FragData[0] = c;\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p7_dir.join("shaders/deferred.vsh"),
        "#version 120\n\
         varying vec2 uv;\n\
         void main() { gl_Position = ftransform(); uv = gl_MultiTexCoord0.xy; }\n",
    )
    .unwrap();
    std::fs::write(
        p7_dir.join("shaders/deferred.fsh"),
        "#version 120\n\
         uniform sampler2D colortex0;\n\
         uniform sampler2D depthtex0;\n\
         uniform sampler2D depthtex1;\n\
         uniform sampler2D shadowtex0;\n\
         uniform sampler2D shadowtex1;\n\
         uniform sampler2D shadowcolor0;\n\
         uniform mat4 gbufferProjectionInverse;\n\
         uniform mat4 gbufferModelViewInverse;\n\
         uniform mat4 gbufferPreviousModelView;\n\
         uniform mat4 gbufferPreviousProjection;\n\
         uniform mat4 shadowModelView;\n\
         uniform mat4 shadowProjection;\n\
         uniform vec3 cameraPosition;\n\
         uniform vec3 previousCameraPosition;\n\
         uniform float centerDepthSmooth;\n\
         uniform ivec2 eyeBrightnessSmooth;\n\
         uniform int frameCounter;\n\
         varying vec2 uv;\n\
         void main() {\n\
             vec3 alb = texture2D(colortex0, uv).rgb;\n\
             float d0 = texture2D(depthtex0, uv).r;\n\
             float d1 = texture2D(depthtex1, uv).r;\n\
             vec4 vp = gbufferProjectionInverse * vec4(vec3(uv, d0) * 2.0 - 1.0, 1.0);\n\
             vec3 viewP = vp.xyz / vp.w;\n\
             vec3 playerP = (gbufferModelViewInverse * vec4(viewP, 1.0)).xyz;\n\
             vec4 sp = shadowProjection * shadowModelView * vec4(playerP, 1.0);\n\
             vec3 suv = sp.xyz / sp.w * 0.5 + 0.5;\n\
             float sh0 = shadow2D(shadowtex0, vec3(suv.xy, suv.z - 0.002)).r;\n\
             float sh1 = shadow2D(shadowtex1, vec3(suv.xy, suv.z - 0.002)).r;\n\
             vec3 shCol = texture2D(shadowcolor0, suv.xy).rgb;\n\
             vec3 tintLight = mix(shCol * 0.5 + 0.5, vec3(1.0), 0.5 * (sh0 + sh1));\n\
             // Temporal reprojection velocity check across camera motion\n\
             vec3 prevPlayerP = playerP + (cameraPosition - previousCameraPosition);\n\
             vec4 prevClip = gbufferPreviousProjection * gbufferPreviousModelView * vec4(prevPlayerP, 1.0);\n\
             vec2 prevUV = prevClip.xy / max(prevClip.w, 1e-4) * 0.5 + 0.5;\n\
             float vel = clamp(length(uv - prevUV) * 4.0, 0.0, 0.25);\n\
             float eyeAdapt = 0.85 + 0.15 * clamp(float(eyeBrightnessSmooth.y) / 240.0, 0.0, 1.0);\n\
             float depthDelta = abs(d1 - d0) + centerDepthSmooth * 0.0 + float(frameCounter & 1) * 0.001;\n\
             /* DRAWBUFFERS:0 */\n\
             gl_FragData[0] = vec4(alb * tintLight * eyeAdapt + vec3(vel, depthDelta, 0.0), 1.0);\n\
         }\n",
    )
    .unwrap();
    let p7_entry = shaderpack::ShaderPackEntry {
        name: "ShadowColorTemporal".to_string(),
        path: p7_dir.clone(),
        is_zip: false,
    };
    let p7_compiled = shaderpack::load_and_compile_shader_pack(&p7_entry, 0, Some(&cache_dir))
        .expect("compile Pack 7 ShadowColorTemporal");
    assert!(
        p7_compiled.report.warnings.is_empty(),
        "Pack 7 ShadowColorTemporal warnings: {:?}",
        p7_compiled.report.warnings
    );
    assert!(
        p7_compiled.config.uses_shadowcolor,
        "Pack 7 must activate uses_shadowcolor (color shadow render pass)"
    );
    assert!(
        p7_compiled.config.uses_shadowtex1,
        "Pack 7 must activate uses_shadowtex1 (shadowtex0 -> shadowtex1 copy)"
    );
    assert!(
        p7_compiled.config.uses_depthtex1,
        "Pack 7 must activate uses_depthtex1 (depthtex0 -> depthtex1 copy)"
    );
    gpu.set_shader_pack(Some(p7_compiled))
        .expect("mount Pack 7 ShadowColorTemporal");
    let (_, p7_f0) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 7 frame 0");
    let cam_shifted = Camera {
        pos: cam.pos + glam::DVec3::new(1.5, 0.0, 0.0),
        yaw: cam.yaw,
        pitch: cam.pitch,
        fov_deg: cam.fov_deg,
    };
    let saved_st = extras.shader_state.clone();
    let mut st_shifted = saved_st.clone().unwrap_or_default();
    st_shifted.camera_pos = cam_shifted.pos.as_vec3().to_array();
    extras.shader_state = Some(st_shifted);
    let (_, p7_f1) = gpu
        .render_to_rgba_vk_fast(&cam_shifted, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 7 frame 1 (reprojected)");
    extras.shader_state = saved_st;
    let p7_inv = headless::analyze_frame_invariants(&p7_f1, w, h);
    assert!(
        p7_inv.black_pixel_ratio < 0.2 && p7_inv.luminance_stddev > 8.0,
        "Pack 7 ShadowColorTemporal rendered blank: {:?}",
        p7_inv
    );
    let p7_motion_diff = headless::compare_frames(&p7_f0, &p7_f1);
    assert!(
        p7_motion_diff.mse > 2.0,
        "Pack 7 temporal camera motion should visibly change reprojected frame (mse={:.3})",
        p7_motion_diff.mse
    );

    // -------------------------------------------------------------------------
    // PACK 8: BSL / Complementary / Sildur's Extended Archetype
    // (`gdepthtex`, `gaux1`, `noisetex`, `previousCameraPositionInt/Fract`,
    // `relativeEyePosition`, `cloudHeight`, `biome_category`, `RENDERTARGETS`,
    // `colortex4Clear = false`, `sampler2DShadow` + `texture2DLod`, 3-pass composite)
    // -------------------------------------------------------------------------
    let p8_dir = tmp.join("pack8_bsl_comp_extended");
    std::fs::create_dir_all(p8_dir.join("shaders")).unwrap();
    std::fs::write(
        p8_dir.join("shaders/shaders.properties"),
        "shadow.enabled=true\nsunPathRotation=-30.0\n",
    )
    .unwrap();
    std::fs::write(
        p8_dir.join("shaders/shadow.vsh"),
        "#version 120\n\
         void main() { gl_Position = ftransform(); }\n",
    )
    .unwrap();
    std::fs::write(
        p8_dir.join("shaders/shadow.fsh"),
        "#version 120\n\
         const int shadowMapResolution = 512;\n\
         const bool shadowHardwareFiltering = true;\n\
         void main() { gl_FragData[0] = vec4(1.0); }\n",
    )
    .unwrap();
    std::fs::write(
        p8_dir.join("shaders/gbuffers_terrain.vsh"),
        "#version 120\n\
         varying vec2 uv;\n\
         varying vec4 col;\n\
         void main() {\n\
             gl_Position = ftransform();\n\
             uv = gl_MultiTexCoord0.xy;\n\
             col = gl_Color;\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p8_dir.join("shaders/gbuffers_terrain.fsh"),
        "#version 120\n\
         uniform sampler2D texture;\n\
         varying vec2 uv;\n\
         varying vec4 col;\n\
         void main() {\n\
             vec4 c = texture2D(texture, uv) * col;\n\
             if (c.a < 0.1) discard;\n\
             /* RENDERTARGETS:0 */\n\
             gl_FragData[0] = c;\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p8_dir.join("shaders/deferred.vsh"),
        "#version 120\n\
         varying vec2 uv;\n\
         void main() { gl_Position = ftransform(); uv = gl_MultiTexCoord0.xy; }\n",
    )
    .unwrap();
    std::fs::write(
        p8_dir.join("shaders/deferred.fsh"),
        "#version 120\n\
         /* colortex0Format:RGBA16F */\n\
         const bool colortex4Clear = false;\n\
         uniform sampler2D colortex0;\n\
         uniform sampler2D gdepthtex;\n\
         uniform sampler2D noisetex;\n\
         uniform sampler2DShadow shadowtex0;\n\
         uniform mat4 gbufferProjectionInverse;\n\
         uniform mat4 gbufferModelViewInverse;\n\
         uniform mat4 shadowModelView;\n\
         uniform mat4 shadowProjection;\n\
         uniform ivec3 previousCameraPositionInt;\n\
         uniform vec3 previousCameraPositionFract;\n\
         uniform vec3 relativeEyePosition;\n\
         uniform float cloudHeight;\n\
         uniform int biome_category;\n\
         varying vec2 uv;\n\
         void main() {\n\
             vec3 alb = texture2D(colortex0, uv).rgb;\n\
             float d = texture2D(gdepthtex, uv).r;\n\
             float n = texture2D(noisetex, uv * 4.0).r;\n\
             vec4 vp = gbufferProjectionInverse * vec4(vec3(uv, d) * 2.0 - 1.0, 1.0);\n\
             vec3 p = (gbufferModelViewInverse * vec4(vp.xyz / vp.w, 1.0)).xyz + relativeEyePosition;\n\
             vec4 sp = shadowProjection * shadowModelView * vec4(p, 1.0);\n\
             vec3 suv = sp.xyz / sp.w * 0.5 + 0.5;\n\
             float sh = texture2DLod(shadowtex0, vec3(suv.xy, suv.z - 0.002), 0.0);\n\
             float meta = clamp((cloudHeight * 0.001) + float(biome_category) * 0.0 + length(vec3(previousCameraPositionInt) + previousCameraPositionFract) * 0.0, 0.0, 0.2);\n\
             /* RENDERTARGETS:0,4 */\n\
             gl_FragData[0] = vec4(alb * mix(0.45, 1.15, sh) + vec3(n * 0.02), 1.0);\n\
             gl_FragData[1] = vec4(vec3(sh * 0.5 + meta), 1.0);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p8_dir.join("shaders/composite.vsh"),
        "#version 120\n\
         varying vec2 uv;\n\
         void main() { gl_Position = ftransform(); uv = gl_MultiTexCoord0.xy; }\n",
    )
    .unwrap();
    std::fs::write(
        p8_dir.join("shaders/composite.fsh"),
        "#version 120\n\
         uniform sampler2D colortex0;\n\
         uniform sampler2D gaux1;\n\
         varying vec2 uv;\n\
         void main() {\n\
             vec3 c = texture2D(colortex0, uv).rgb;\n\
             float aux = texture2D(gaux1, uv).r;\n\
             /* RENDERTARGETS:0 */\n\
             gl_FragData[0] = vec4(c * (0.92 + 0.16 * aux), 1.0);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p8_dir.join("shaders/composite1.vsh"),
        "#version 120\n\
         varying vec2 uv;\n\
         void main() { gl_Position = ftransform(); uv = gl_MultiTexCoord0.xy; }\n",
    )
    .unwrap();
    std::fs::write(
        p8_dir.join("shaders/composite1.fsh"),
        "#version 120\n\
         uniform sampler2D colortex0;\n\
         varying vec2 uv;\n\
         void main() {\n\
             vec3 c = texture2D(colortex0, uv).rgb;\n\
             /* RENDERTARGETS:0 */\n\
             gl_FragData[0] = vec4(c / (c + vec3(0.45)), 1.0);\n\
         }\n",
    )
    .unwrap();
    let p8_entry = shaderpack::ShaderPackEntry {
        name: "BslComplementaryExtended".to_string(),
        path: p8_dir.clone(),
        is_zip: false,
    };
    let p8_compiled = shaderpack::load_and_compile_shader_pack(&p8_entry, 0, Some(&cache_dir))
        .expect("compile Pack 8 BslComplementaryExtended");
    assert!(
        p8_compiled.report.warnings.is_empty(),
        "Pack 8 BslComplementaryExtended warnings: {:?}",
        p8_compiled.report.warnings
    );
    assert!(
        !p8_compiled.config.colortex_clear[4],
        "Pack 8 must parse `const bool colortex4Clear = false;`"
    );
    assert_eq!(
        p8_compiled.composite_passes,
        vec![0, 1],
        "Pack 8 must discover both composite and composite1"
    );
    gpu.set_shader_pack(Some(p8_compiled))
        .expect("mount Pack 8 BslComplementaryExtended");
    let (_, p8_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 8");
    let p8_inv = headless::analyze_frame_invariants(&p8_rgba, w, h);
    assert!(
        p8_inv.black_pixel_ratio < 0.2 && p8_inv.luminance_stddev > 8.0,
        "Pack 8 BslComplementaryExtended rendered blank: {:?}",
        p8_inv
    );

    // -------------------------------------------------------------------------
    // PACK 9: Iris 1.6+ `shaders.properties` + Mixed Half-Res MRT (`scale.colortex3=0.5`)
    //         + Struct-Returning Helper with Shadowed Uniform Params + `gl_VertexID`
    //         + `texelFetch` + `textureSize` + `textureGrad` on `sampler2DShadow`!
    // -------------------------------------------------------------------------
    let p9_dir = tmp.join("Pack9_IrisHalfResMrtAndStructs");
    std::fs::create_dir_all(p9_dir.join("shaders")).unwrap();
    std::fs::write(
        p9_dir.join("shaders/shaders.properties"),
        "colortex0.format=RGBA16F\n\
         colortex3.format=R11F_G11F_B10F\n\
         scale.colortex3=0.5 0.5\n\
         shadowMapResolution=512\n\
         shadowDistance=96.0\n\
         shadowHardwareFiltering1=true\n",
    )
    .unwrap();
    std::fs::write(
        p9_dir.join("shaders/shadow.vsh"),
        "#version 330 core\n\
         in vec3 vaPosition;\n\
         in vec2 vaUV0;\n\
         out vec2 uv;\n\
         void main() { gl_Position = modelViewProjectionMatrix * vec4(vaPosition, 1.0); uv = vaUV0; }\n",
    )
    .unwrap();
    std::fs::write(
        p9_dir.join("shaders/shadow.fsh"),
        "#version 330 core\n\
         uniform sampler2D gtexture;\n\
         in vec2 uv;\n\
         out vec4 outS;\n\
         void main() {\n\
             vec4 c = texture(gtexture, uv);\n\
             if (c.a < 0.1) discard;\n\
             outS = c;\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p9_dir.join("shaders/gbuffers_terrain.vsh"),
        "#version 330 core\n\
         in vec3 vaPosition;\n\
         in vec2 vaUV0;\n\
         in vec4 vaColor;\n\
         out vec2 uv;\n\
         out vec4 col;\n\
         void main() {\n\
             gl_Position = modelViewProjectionMatrix * vec4(vaPosition, 1.0);\n\
             uv = vaUV0;\n\
             col = vaColor;\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p9_dir.join("shaders/gbuffers_terrain.fsh"),
        "#version 330 core\n\
         uniform sampler2D gtexture;\n\
         in vec2 uv;\n\
         in vec4 col;\n\
         /* RENDERTARGETS:0 */\n\
         out vec4 fragCol;\n\
         void main() {\n\
             vec4 texel = texture(gtexture, uv);\n\
             if (texel.a < 0.1) discard;\n\
             fragCol = texel * col;\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p9_dir.join("shaders/composite.vsh"),
        "#version 330 core\n\
         out vec2 uv;\n\
         void main() {\n\
             vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);\n\
             uv = p;\n\
             gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p9_dir.join("shaders/composite.fsh"),
        "#version 330 core\n\
         uniform sampler2D colortex0;\n\
         uniform sampler2DShadow shadowtex0;\n\
         in vec2 uv;\n\
         struct GradeOut { vec3 base; vec3 glow; };\n\
         vec3 fetchScene(sampler2D tex, vec2 p) {\n\
             return texture(tex, p).rgb;\n\
         }\n\
         vec3 fetchSceneChained(sampler2D src, vec2 p) {\n\
             return fetchScene(src, p);\n\
         }\n\
         float sampleShadowHelper(sampler2DShadow sh, vec3 coord) {\n\
             return texture(sh, coord);\n\
         }\n\
         GradeOut evalGrade(vec3 c, float near, float far, float shadow) {\n\
             GradeOut g;\n\
             float k = clamp((far - near) * 0.001, 0.2, 1.0);\n\
             g.base = c * mix(0.65, 1.15, shadow) * k;\n\
             g.glow = max(c - vec3(0.45), vec3(0.0)) * 0.5;\n\
             return g;\n\
         }\n\
         /* RENDERTARGETS:0,3 */\n\
         layout(location = 0) out vec4 outScene;\n\
         layout(location = 1) out vec4 outBloom;\n\
         void main() {\n\
             ivec2 sz = textureSize(colortex0, 0);\n\
             ivec2 px = clamp(ivec2(uv * vec2(sz)), ivec2(0), sz - ivec2(1));\n\
             vec3 c = mix(texelFetch(colortex0, px, 0).rgb, fetchSceneChained(colortex0, uv), 0.5);\n\
             float sh = mix(textureGrad(shadowtex0, vec3(uv, 0.5), dFdx(uv), dFdy(uv)), sampleShadowHelper(shadowtex0, vec3(uv, 0.5)), 0.5);\n\
             GradeOut g = evalGrade(c, near, far, sh);\n\
             outScene = vec4(g.base, 1.0);\n\
             outBloom = vec4(g.glow, 1.0);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p9_dir.join("shaders/final.vsh"),
        "#version 330 core\n\
         out vec2 uv;\n\
         void main() {\n\
             vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);\n\
             uv = p;\n\
             gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p9_dir.join("shaders/final.fsh"),
        "#version 330 core\n\
         uniform sampler2D colortex0;\n\
         uniform sampler2D colortex3;\n\
         in vec2 uv;\n\
         out vec4 outColor;\n\
         void main() {\n\
             vec3 scene = texture(colortex0, uv).rgb;\n\
             vec3 bloom = texture(colortex3, uv).rgb;\n\
             outColor = vec4(scene + bloom * 0.35, 1.0);\n\
         }\n",
    )
    .unwrap();
    let p9_entry = shaderpack::ShaderPackEntry {
        name: "IrisHalfResMrtAndStructs".to_string(),
        path: p9_dir.clone(),
        is_zip: false,
    };
    let p9_compiled = shaderpack::load_and_compile_shader_pack(&p9_entry, 0, Some(&cache_dir))
        .expect("compile Pack 9 IrisHalfResMrtAndStructs");
    assert!(
        p9_compiled.report.warnings.is_empty(),
        "Pack 9 IrisHalfResMrtAndStructs warnings: {:?}",
        p9_compiled.report.warnings
    );
    assert_eq!(p9_compiled.config.shadow_map_resolution, 512);
    assert!((p9_compiled.config.colortex_scale[3].0 - 0.5).abs() < 1e-4);
    gpu.set_shader_pack(Some(p9_compiled))
        .expect("mount Pack 9 IrisHalfResMrtAndStructs");
    let (_, p9_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 9");
    let p9_inv = headless::analyze_frame_invariants(&p9_rgba, w, h);
    assert!(
        p9_inv.black_pixel_ratio < 0.2 && p9_inv.luminance_stddev > 5.0,
        "Pack 9 IrisHalfResMrtAndStructs rendered blank: {:?}",
        p9_inv
    );

    // -------------------------------------------------------------------------
    // PACK 10: Real-world struct fields & file-scope globals shadowing OptiFine macros
    //   (`struct Surface { vec3 texture; float shadow; float wetness; vec3 fogColor; };`,
    //    file-scope `vec3 shadow = vec3(1.0);`, `uniform highp sampler2D`, `uniform mediump float`,
    //    `shadow2D` on lowered `sampler2DShadow` param with `shadowHardwareFiltering = false`)
    // -------------------------------------------------------------------------
    let p10_dir = tmp.join("Pack10_StructFieldsAndGlobalShadowing");
    std::fs::create_dir_all(p10_dir.join("shaders")).unwrap();
    std::fs::write(
        p10_dir.join("shaders/gbuffers_terrain.vsh"),
        "#version 330 compatibility\n\
         out vec2 uv;\n\
         out vec4 vcol;\n\
         void main() {\n\
             uv = gl_MultiTexCoord0.xy;\n\
             vcol = gl_Color;\n\
             gl_Position = ftransform();\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p10_dir.join("shaders/gbuffers_terrain.fsh"),
        "#version 330 compatibility\n\
         uniform highp sampler2D gtexture;\n\
         in vec2 uv;\n\
         in vec4 vcol;\n\
         struct Surface {\n\
             vec3 texture;\n\
             float shadow;\n\
             float wetness;\n\
             vec3 fogColor;\n\
         };\n\
         void main() {\n\
             vec4 texSample = texture2D(gtexture, uv) * vcol;\n\
             if (texSample.a < 0.1) discard;\n\
             Surface s;\n\
             s.texture = texSample.rgb;\n\
             s.shadow = 1.0;\n\
             s.wetness = wetness;\n\
             s.fogColor = fogColor;\n\
             vec3 col = mix(s.texture * s.shadow, s.fogColor, clamp(s.wetness * 0.05, 0.0, 0.2));\n\
             /* DRAWBUFFERS:0 */\n\
             gl_FragData[0] = vec4(col, texSample.a);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p10_dir.join("shaders/shadow.vsh"),
        "#version 330 compatibility\n\
         void main() {\n\
             gl_Position = ftransform();\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p10_dir.join("shaders/shadow.fsh"),
        "#version 330 compatibility\n\
         void main() {\n\
             gl_FragData[0] = vec4(1.0);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p10_dir.join("shaders/final.vsh"),
        "#version 330 compatibility\n\
         out vec2 uv;\n\
         void main() {\n\
             uv = gl_MultiTexCoord0.xy;\n\
             gl_Position = gl_Vertex;\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        p10_dir.join("shaders/final.fsh"),
        "#version 330 compatibility\n\
         /* const int colortex1Format = RGBA16F; */\n\
         /* GAUX4FORMAT:RGBA16F */\n\
         /* GNORMALFORMAT: RGB16 */\n\
         #ifdef NONEXISTENT_OPTIONAL_FEATURE\n\
         #include \"/lib/nonexistent_optional.glsl\"\n\
         #endif\n\
         const bool shadowHardwareFiltering = false;\n\
         uniform highp sampler2D colortex0;\n\
         uniform highp sampler2DShadow shadowtex0;\n\
         uniform mediump float viewWidth;\n\
         in vec2 uv;\n\
         struct PostData {\n\
             vec3 texture;\n\
             float shadow;\n\
         };\n\
         vec3 shadow = vec3(1.0);\n\
         float sampleSh(sampler2DShadow shMap, vec3 p) {\n\
             return shadow2D(shMap, p).r;\n\
         }\n\
         void main() {\n\
             PostData d;\n\
             d.texture = texture2D(colortex0, uv).rgb;\n\
             d.shadow = 0.75 + 0.25 * sampleSh(shadowtex0, vec3(uv, 0.5));\n\
             shadow = vec3(d.shadow);\n\
             float vw = max(viewWidth, 1.0);\n\
             vec3 outCol = d.texture * shadow * (1.0 + 0.00001 * vw);\n\
             gl_FragColor = vec4(outCol, 1.0);\n\
         }\n",
    )
    .unwrap();
    let p10_entry = shaderpack::ShaderPackEntry {
        name: "StructFieldsAndGlobalShadowing".to_string(),
        path: p10_dir.clone(),
        is_zip: false,
    };
    let p10_compiled = shaderpack::load_and_compile_shader_pack(&p10_entry, 0, Some(&cache_dir))
        .expect("compile Pack 10 StructFieldsAndGlobalShadowing");
    assert!(
        p10_compiled.report.warnings.is_empty(),
        "Pack 10 StructFieldsAndGlobalShadowing warnings: {:?}",
        p10_compiled.report.warnings
    );
    assert_eq!(
        p10_compiled.config.colortex_formats[1],
        shaderpack::ColortexFormat::Rgba16F,
        "single-line block-commented `/* const int colortex1Format = RGBA16F; */` must be harvested"
    );
    assert_eq!(
        p10_compiled.config.colortex_formats[2],
        shaderpack::ColortexFormat::Rgb16F,
        "uppercase `/* GNORMALFORMAT: RGB16 */` must be harvested"
    );
    assert_eq!(
        p10_compiled.config.colortex_formats[7],
        shaderpack::ColortexFormat::Rgba16F,
        "uppercase `/* GAUX4FORMAT:RGBA16F */` must be harvested"
    );
    gpu.set_shader_pack(Some(p10_compiled))
        .expect("mount Pack 10 StructFieldsAndGlobalShadowing");
    let (_, p10_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("render Pack 10");
    let p10_inv = headless::analyze_frame_invariants(&p10_rgba, w, h);
    assert!(
        p10_inv.black_pixel_ratio < 0.2 && p10_inv.luminance_stddev > 5.0,
        "Pack 10 StructFieldsAndGlobalShadowing rendered blank: {:?}",
        p10_inv
    );

    // -------------------------------------------------------------------------
    // DYNAMIC HANDHELD TORCHLIGHT VERIFICATION (Night: holding torch vs empty hand)
    // -------------------------------------------------------------------------
    let ref_zip = tmp.join("ValkyriaOptiFine_Vibrant.zip");
    shaderpack::reference_pack::write_reference_shaderpack_zip(&ref_zip)
        .expect("write vibrant ref pack");
    let ref_entry = shaderpack::ShaderPackEntry {
        name: "ValkyriaOptiFine_Vibrant.zip".to_string(),
        path: ref_zip,
        is_zip: true,
    };
    let ref_compiled = shaderpack::load_and_compile_shader_pack(&ref_entry, 0, Some(&cache_dir))
        .expect("compile vibrant ref pack");
    gpu.set_shader_pack(Some(ref_compiled))
        .expect("mount vibrant ref pack");
    let night_lm = Some(LightmapParams {
        sun_brightness: 0.2,
        ..LightmapParams::overworld_noon(0.5)
    });
    let mut st_dark = shaderpack::vk_pipeline::ShaderFrameState::default();
    st_dark.world_time = 18_000;
    st_dark.sun_angle = 0.75;
    st_dark.held_item_id = 0;
    st_dark.held_block_light = 0;
    extras.shader_state = Some(st_dark);
    let (_, night_no_torch) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, night_lm, lm_uv, &[])
        .expect("render night without torch");
    let mut st_torch = shaderpack::vk_pipeline::ShaderFrameState::default();
    st_torch.world_time = 18_000;
    st_torch.sun_angle = 0.75;
    st_torch.held_item_id = 50;
    st_torch.held_block_light = 14;
    extras.shader_state = Some(st_torch);
    let (_, night_with_torch) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, night_lm, lm_uv, &[])
        .expect("render night with torch");
    let mean_luma = |rgba: &[u8]| -> f64 {
        let mut sum = 0.0f64;
        for px in rgba.chunks_exact(4) {
            sum += 0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64;
        }
        sum / (rgba.len() / 4) as f64
    };
    let luma_dark = mean_luma(&night_no_torch);
    let luma_torch = mean_luma(&night_with_torch);
    assert!(
        luma_torch > luma_dark + 3.0,
        "Dynamic handheld torchlight did not brighten night scene! dark={luma_dark:.2} torch={luma_torch:.2}"
    );

    // -------------------------------------------------------------------------
    // MALFORMED PACK RECOVERY -> Err cleanly, then Shaders OFF == exact 1:1 vanilla!
    // -------------------------------------------------------------------------
    let bad_dir = tmp.join("MalformedPack");
    std::fs::create_dir_all(bad_dir.join("shaders")).unwrap();
    std::fs::write(bad_dir.join("shaders/gbuffers_terrain.vsh"), "void main() { @@@ }").unwrap();
    std::fs::write(bad_dir.join("shaders/gbuffers_terrain.fsh"), "void main() { ??? }").unwrap();
    let bad_entry = shaderpack::ShaderPackEntry {
        name: "MalformedPack".to_string(),
        path: bad_dir,
        is_zip: false,
    };
    assert!(shaderpack::load_and_compile_shader_pack(&bad_entry, 0, Some(&cache_dir)).is_err());

    gpu.set_shader_pack(None).expect("disable shaders");
    extras.shader_state = None;
    let (_, vanilla_after) = gpu
        .render_to_rgba_vk_fast(&cam, &extras, &atlas, noon, lm_uv, &[])
        .expect("vanilla after 3rd-party suite");
    let diff_off = compare_frames(&vanilla_before, &vanilla_after);
    eprintln!(
        "THIRD_PARTY_SHADERPACK_COMPAT (10 packs): p1_std={:.1} p2_ow_vs_nether_mse={:.1} p3_std={:.1} p4_core_std={:.1} p7_motion_mse={:.1} p8_bsl_std={:.1} p9_iris_std={:.1} p10_struct_std={:.1} night_torch_luma={:.1}->{:.1} off_mse={:.6}",
        p1_inv.luminance_stddev,
        ow_vs_nether.mse,
        p3_inv.luminance_stddev,
        p4_inv.luminance_stddev,
        p7_motion_diff.mse,
        p8_inv.luminance_stddev,
        p9_inv.luminance_stddev,
        p10_inv.luminance_stddev,
        luma_dark,
        luma_torch,
        diff_off.mse
    );
    assert!(diff_off.mse < 0.01 && diff_off.max_abs_diff == 0);
    let _ = std::fs::remove_dir_all(&tmp);
}
