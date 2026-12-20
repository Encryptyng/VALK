//! OptiFine / Iris GLSL (`120`/`130`/`150`/`330`/`400`/`450`) -> Vulkan GLSL `450` -> SPIR-V
//! transpiler & disk binary cache backed by `naga::front::glsl` + `naga::back::spv`.

use super::{BufferConfig, ShaderProgramId};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// Bump whenever transpiler codegen, vertex layout, or UBO layout changes so stale disk `.spv` caches auto-rebuild.
const COMPILER_CACHE_VERSION: u64 = 25;

/// Vertex input layout expected by each shader stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StageVertexKind {
    Terrain,         // GpuTerrainVertex (16 B + 27-bit first_instance)
    Entity,          // EntityVertex (48 B)
    Particle,        // ParticleVertex (36 B) — Skytextured, Clouds, Weather
    Line,            // LineVertex (28 B) — Skybasic, Basic
    Fullscreen,      // 0 vertex buffers (gl_VertexIndex 0..3) — Deferred, Composite, Final
    GpuEntityBox,    // GpuEntityBoxInstance (64 B per-instance, gl_VertexIndex 0..36)
    GpuExtrudedItem, // ExtrudedVertexIn (24 B per-vertex) + GpuExtrudedItemInstance (96 B per-instance)
    GpuDroppedBlock, // GpuDroppedBlockInstance (32 B SSBO) + GpuDroppedBlockUvSet (128 B SSBO), 0 VBs
    GpuParticle,     // Retained GpuParticleInstance (80 B SSBO) + ParticleGlobals (32 B UBO), 0 VBs
}

impl StageVertexKind {
    fn for_stage(stage: ShaderProgramId) -> Self {
        match stage {
            ShaderProgramId::Shadow
            | ShaderProgramId::GbuffersTerrain
            | ShaderProgramId::GbuffersTerrainSolid
            | ShaderProgramId::GbuffersWater => Self::Terrain,
            ShaderProgramId::GbuffersEntities
            | ShaderProgramId::GbuffersBlock
            | ShaderProgramId::GbuffersHand => Self::Entity,
            ShaderProgramId::GbuffersSkytextured
            | ShaderProgramId::GbuffersClouds
            | ShaderProgramId::GbuffersWeather => Self::Particle,
            ShaderProgramId::GbuffersBasic | ShaderProgramId::GbuffersSkybasic => Self::Line,
            ShaderProgramId::Deferred(_)
            | ShaderProgramId::Composite(_)
            | ShaderProgramId::Final => Self::Fullscreen,
        }
    }
}

#[derive(Clone, Debug)]
struct VaryingDecl {
    interp: String, // "", "flat", "noperspective", "smooth"
    ty: String,     // "vec2", "vec3", "vec4", "float", "int", "mat3", ...
    name: String,
    array_suffix: String, // "" or "[N]"
    location: u32,
}

/// Compiles an OptiFine/Iris `(vsh, fsh)` pair to validated Vulkan SPIR-V bytecode (with optional
/// disk SPIR-V binary cache under `.local/shader_cache/`).
#[allow(clippy::too_many_arguments)]
pub fn compile_optifine_program(
    stage: ShaderProgramId,
    stem: &str,
    pp_vsh: &str,
    pp_fsh: &str,
    draw_buffers: &[u8],
    frag_out_locs: &[u32],
    config: &BufferConfig,
    pack_hash: u64,
    options_hash: u64,
    cache_dir: Option<&Path>,
) -> Result<(Vec<u32>, Vec<u32>, bool), String> {
    let vkind = StageVertexKind::for_stage(stage);
    let custom_mask = config.stage_custom_colortex_mask[stage.custom_texture_stage_group() as usize];
    let alpha_test = config.effective_alpha_test(stage);
    let cache_key = compute_program_cache_key(
        pack_hash,
        options_hash,
        stem,
        vkind as u8,
        draw_buffers,
        frag_out_locs,
        config.shadow_hw_filtering,
        custom_mask,
        alpha_test,
    );
    if let Some(dir) = cache_dir
        && let Some((vs, fs)) = try_load_cached_spv(dir, cache_key)
    {
        return Ok((vs, fs, true));
    }

    let (vk_vsh, vk_fsh) = transpile_pair_to_vulkan_glsl450(
        stage,
        vkind,
        pp_vsh,
        pp_fsh,
        draw_buffers,
        frag_out_locs,
        config,
    );

    let vert_spv = compile_glsl450_to_spv(&vk_vsh, naga::ShaderStage::Vertex)
        .map_err(|e| format!("VS compile failed: {e}"))?;
    let frag_spv = compile_glsl450_to_spv(&vk_fsh, naga::ShaderStage::Fragment)
        .map_err(|e| format!("FS compile failed: {e}"))?;

    if let Some(dir) = cache_dir {
        let _ = store_cached_spv(dir, cache_key, &vert_spv, &frag_spv);
    }
    Ok((vert_spv, frag_spv, false))
}

/// Compiles the `EntityVertex` (48-byte) vertex-shader variant of `shadow.vsh` so players, mobs,
/// and block-entities cast real dynamic shadows into `shadowtex0` using the pack's own `shadow.fsh`.
#[allow(clippy::too_many_arguments)]
pub fn compile_optifine_shadow_entity_vs(
    stem: &str,
    pp_vsh: &str,
    pp_fsh: &str,
    draw_buffers: &[u8],
    config: &BufferConfig,
    pack_hash: u64,
    options_hash: u64,
    cache_dir: Option<&Path>,
) -> Result<(Vec<u32>, bool), String> {
    let vkind = StageVertexKind::Entity;
    let custom_mask =
        config.stage_custom_colortex_mask[ShaderProgramId::Shadow.custom_texture_stage_group() as usize];
    let cache_key = compute_program_cache_key(
        pack_hash,
        options_hash,
        stem,
        (vkind as u8) | 0x80,
        draw_buffers,
        &[],
        config.shadow_hw_filtering,
        custom_mask,
        0.0,
    );
    if let Some(dir) = cache_dir
        && let Some((vs, _)) = try_load_cached_spv(dir, cache_key)
        && !vs.is_empty()
    {
        return Ok((vs, true));
    }

    let (vk_vsh, _vk_fsh) = transpile_pair_to_vulkan_glsl450(
        ShaderProgramId::Shadow,
        vkind,
        pp_vsh,
        pp_fsh,
        draw_buffers,
        &[],
        config,
    );
    let vert_spv = compile_glsl450_to_spv(&vk_vsh, naga::ShaderStage::Vertex)
        .map_err(|e| format!("shadow-entity VS compile failed: {e}"))?;

    if let Some(dir) = cache_dir {
        let _ = store_cached_spv(dir, cache_key, &vert_spv, &[]);
    }
    Ok((vert_spv, false))
}

/// Compiles a GPU-instanced `GpuEntityBoxInstance` (64-byte per-instance, zero vertex/index buffer)
/// vertex-shader variant of `shadow.vsh` or `gbuffers_entities.vsh` running the shaderpack's exact
/// unmodified user `main()` so 120+ players, armor, mobs, chests, signs, skulls, and armor stands
/// render at 30× lower CPU & PCIe cost under ANY OptiFine/Iris shaderpack!
#[allow(clippy::too_many_arguments)]
pub fn compile_optifine_gpu_entity_box_vs(
    stage: ShaderProgramId,
    stem: &str,
    pp_vsh: &str,
    pp_fsh: &str,
    draw_buffers: &[u8],
    config: &BufferConfig,
    pack_hash: u64,
    options_hash: u64,
    cache_dir: Option<&Path>,
) -> Result<(Vec<u32>, bool), String> {
    let vkind = StageVertexKind::GpuEntityBox;
    let stage_bit = if stage == ShaderProgramId::Shadow { 0x40 } else { 0x20 };
    let custom_mask = config.stage_custom_colortex_mask[stage.custom_texture_stage_group() as usize];
    let cache_key = compute_program_cache_key(
        pack_hash,
        options_hash,
        stem,
        (vkind as u8) | stage_bit,
        draw_buffers,
        &[],
        config.shadow_hw_filtering,
        custom_mask,
        0.0,
    );
    if let Some(dir) = cache_dir
        && let Some((vs, _)) = try_load_cached_spv(dir, cache_key)
        && !vs.is_empty()
    {
        return Ok((vs, true));
    }

    let (vk_vsh, _vk_fsh) =
        transpile_pair_to_vulkan_glsl450(stage, vkind, pp_vsh, pp_fsh, draw_buffers, &[], config);
    let vert_spv = compile_glsl450_to_spv(&vk_vsh, naga::ShaderStage::Vertex)
        .map_err(|e| format!("gpu-entity-box VS compile failed ({stage:?}): {e}"))?;

    if let Some(dir) = cache_dir {
        let _ = store_cached_spv(dir, cache_key, &vert_spv, &[]);
    }
    Ok((vert_spv, false))
}

/// Compiles a GPU-instanced `GpuExtrudedItemInstance` (24-byte static sprite mesh + 96-byte
/// per-instance transform) vertex-shader variant of `shadow.vsh` or `gbuffers_entities.vsh` so
/// held swords, bows, tools, and dropped flat items cast real shadows and render GPU-instanced!
#[allow(clippy::too_many_arguments)]
pub fn compile_optifine_gpu_extruded_item_vs(
    stage: ShaderProgramId,
    stem: &str,
    pp_vsh: &str,
    pp_fsh: &str,
    draw_buffers: &[u8],
    config: &BufferConfig,
    pack_hash: u64,
    options_hash: u64,
    cache_dir: Option<&Path>,
) -> Result<(Vec<u32>, bool), String> {
    let vkind = StageVertexKind::GpuExtrudedItem;
    let stage_bit = if stage == ShaderProgramId::Shadow { 0x40 } else { 0x20 };
    let custom_mask = config.stage_custom_colortex_mask[stage.custom_texture_stage_group() as usize];
    let cache_key = compute_program_cache_key(
        pack_hash,
        options_hash,
        stem,
        (vkind as u8) | stage_bit,
        draw_buffers,
        &[],
        config.shadow_hw_filtering,
        custom_mask,
        0.0,
    );
    if let Some(dir) = cache_dir
        && let Some((vs, _)) = try_load_cached_spv(dir, cache_key)
        && !vs.is_empty()
    {
        return Ok((vs, true));
    }

    let (vk_vsh, _vk_fsh) =
        transpile_pair_to_vulkan_glsl450(stage, vkind, pp_vsh, pp_fsh, draw_buffers, &[], config);
    let vert_spv = compile_glsl450_to_spv(&vk_vsh, naga::ShaderStage::Vertex)
        .map_err(|e| format!("gpu-extruded-item VS compile failed ({stage:?}): {e}"))?;

    if let Some(dir) = cache_dir {
        let _ = store_cached_spv(dir, cache_key, &vert_spv, &[]);
    }
    Ok((vert_spv, false))
}

/// Compiles a GPU-instanced `GpuDroppedBlockInstance` (32-byte SSBO + 128-byte UV-set SSBO, zero
/// vertex/index buffers) vertex-shader variant of `shadow.vsh` or `gbuffers_entities.vsh` so 1,500+
/// TNT crater dropped blocks cast real 3D dynamic shadows and render in ONE single instanced draw
/// call under ANY OptiFine/Iris shaderpack!
#[allow(clippy::too_many_arguments)]
pub(super) fn compile_optifine_gpu_dropped_block_vs(
    stage: ShaderProgramId,
    stem: &str,
    pp_vsh: &str,
    pp_fsh: &str,
    draw_buffers: &[u8],
    config: &BufferConfig,
    pack_hash: u64,
    options_hash: u64,
    cache_dir: Option<&Path>,
) -> Result<(Vec<u32>, bool), String> {
    let vkind = StageVertexKind::GpuDroppedBlock;
    let stage_bit = if stage == ShaderProgramId::Shadow { 0x40 } else { 0x20 };
    let custom_mask = config.stage_custom_colortex_mask[stage.custom_texture_stage_group() as usize];
    let cache_key = compute_program_cache_key(
        pack_hash,
        options_hash,
        stem,
        (vkind as u8) | stage_bit,
        draw_buffers,
        &[],
        config.shadow_hw_filtering,
        custom_mask,
        0.0,
    );
    if let Some(dir) = cache_dir
        && let Some((vs, _)) = try_load_cached_spv(dir, cache_key)
        && !vs.is_empty()
    {
        return Ok((vs, true));
    }

    let (vk_vsh, _vk_fsh) =
        transpile_pair_to_vulkan_glsl450(stage, vkind, pp_vsh, pp_fsh, draw_buffers, &[], config);
    let vert_spv = compile_glsl450_to_spv(&vk_vsh, naga::ShaderStage::Vertex)
        .map_err(|e| format!("gpu-dropped-block VS compile failed ({stage:?}): {e}"))?;

    if let Some(dir) = cache_dir {
        let _ = store_cached_spv(dir, cache_key, &vert_spv, &[]);
    }
    Ok((vert_spv, false))
}

/// Compiles a zero-discard Early-Z solid-terrain fragment-shader variant of `shadow.fsh` for
/// colored-shadow packs (`uses_shadowcolor == true`, e.g. Complementary Reimagined) when every
/// active `discard` in `shadow.fsh` is provably dead on opaque solid terrain (`entityId == 0`
/// and `alpha == 1.0`).
#[allow(clippy::too_many_arguments)]
pub(super) fn compile_optifine_shadow_solid_fs(
    stem: &str,
    pp_vsh: &str,
    pp_fsh: &str,
    draw_buffers: &[u8],
    config: &BufferConfig,
    pack_hash: u64,
    options_hash: u64,
    cache_dir: Option<&Path>,
) -> Result<Option<Vec<u32>>, String> {
    let Some(stripped_fsh) = synthesize_shadow_terrain_no_discard_fsh(pp_fsh, config) else {
        return Ok(None);
    };
    let custom_mask = config.stage_custom_colortex_mask
        [ShaderProgramId::Shadow.custom_texture_stage_group() as usize];
    let cache_key = compute_program_cache_key(
        pack_hash,
        options_hash,
        stem,
        (StageVertexKind::Terrain as u8) | 0x90,
        draw_buffers,
        &[],
        config.shadow_hw_filtering,
        custom_mask,
        0.0,
    );
    if let Some(dir) = cache_dir
        && let Some((_, fs)) = try_load_cached_spv(dir, cache_key)
        && !fs.is_empty()
    {
        return Ok(Some(fs));
    }
    let (_vk_vsh, vk_fsh) = transpile_pair_to_vulkan_glsl450(
        ShaderProgramId::Shadow,
        StageVertexKind::Terrain,
        pp_vsh,
        &stripped_fsh,
        draw_buffers,
        &[],
        config,
    );
    let frag_spv = compile_glsl450_to_spv(&vk_fsh, naga::ShaderStage::Fragment)
        .map_err(|e| format!("shadow-solid FS compile failed: {e}"))?;
    if let Some(dir) = cache_dir {
        let _ = store_cached_spv(dir, cache_key, &[], &frag_spv);
    }
    Ok(Some(frag_spv))
}

/// Compiles a GPU-instanced `GpuParticleInstance` (80-byte retained SSBO + 32-byte `ParticleGlobals`
/// UBO, zero vertex/index buffers) vertex-shader variant of `gbuffers_weather.vsh` so 1,000+
/// particles render with 0.3 µs CPU under ANY OptiFine/Iris shaderpack!
#[allow(clippy::too_many_arguments)]
pub(super) fn compile_optifine_gpu_particle_vs(
    stem: &str,
    pp_vsh: &str,
    pp_fsh: &str,
    draw_buffers: &[u8],
    config: &BufferConfig,
    pack_hash: u64,
    options_hash: u64,
    cache_dir: Option<&Path>,
) -> Result<(Vec<u32>, bool), String> {
    let vkind = StageVertexKind::GpuParticle;
    let custom_mask = config.stage_custom_colortex_mask
        [ShaderProgramId::GbuffersWeather.custom_texture_stage_group() as usize];
    let cache_key = compute_program_cache_key(
        pack_hash,
        options_hash,
        stem,
        (vkind as u8) | 0x20,
        draw_buffers,
        &[],
        config.shadow_hw_filtering,
        custom_mask,
        0.0,
    );
    if let Some(dir) = cache_dir
        && let Some((vs, _)) = try_load_cached_spv(dir, cache_key)
        && !vs.is_empty()
    {
        return Ok((vs, true));
    }
    let (vk_vsh, _vk_fsh) = transpile_pair_to_vulkan_glsl450(
        ShaderProgramId::GbuffersWeather,
        vkind,
        pp_vsh,
        pp_fsh,
        draw_buffers,
        &[],
        config,
    );
    let vert_spv = compile_glsl450_to_spv(&vk_vsh, naga::ShaderStage::Vertex)
        .map_err(|e| format!("gpu-particle VS compile failed: {e}"))?;
    if let Some(dir) = cache_dir {
        let _ = store_cached_spv(dir, cache_key, &vert_spv, &[]);
    }
    Ok((vert_spv, false))
}

/// Transpiles an OptiFine/Iris GLSL (`120`/`130`/`150`/`330`/`400`/`450`) `(vsh, fsh)` pair into
/// valid Vulkan GLSL `450` compatible with `naga::front::glsl` and our unified descriptor layout.
fn transpile_pair_to_vulkan_glsl450(
    stage: ShaderProgramId,
    vkind: StageVertexKind,
    pp_vsh: &str,
    pp_fsh: &str,
    draw_buffers: &[u8],
    frag_out_locs: &[u32],
    config: &BufferConfig,
) -> (String, String) {
    let v_raw = strip_block_comments_preserve_newlines(pp_vsh);
    let f_raw = strip_block_comments_preserve_newlines(pp_fsh);
    let preamble_vs = build_shared_preamble(stage, config, true);
    let preamble_fs = build_shared_preamble(stage, config, false);
    let v_preamble_macros = collect_defined_macro_names(&preamble_vs);
    let f_preamble_macros = collect_defined_macro_names(&preamble_fs);
    let v_macro_refs: Vec<&str> = v_preamble_macros.iter().map(String::as_str).collect();
    let f_macro_refs: Vec<&str> = f_preamble_macros.iter().map(String::as_str).collect();
    let v_clean = super::preprocess::evaluate_pp_conditionals_and_redefines(&v_raw, &v_macro_refs);
    let f_clean = super::preprocess::evaluate_pp_conditionals_and_redefines(&f_raw, &f_macro_refs);

    // 1. Collect all varyings (`varying` / top-level VS `out` / FS `in`) across both stages so
    //    both sides get identical `layout(location = N)` assignments.
    let mut varyings: BTreeMap<String, VaryingDecl> = BTreeMap::new();
    let v_explicit_outs = collect_varyings(&v_clean, true, &mut varyings);
    let f_explicit_ins = collect_varyings(&f_clean, false, &mut varyings);

    let mut next_loc = 0u32;
    for decl in varyings.values_mut() {
        decl.location = next_loc;
        next_loc += type_location_slots(&decl.ty, &decl.array_suffix);
    }

    // Legacy built-in varyings (`gl_FogFragCoord`, `gl_FrontColor`/`gl_Color`, `gl_TexCoord[0..2]`)
    let uses_fog_frag = v_clean.contains("gl_FogFragCoord") || f_clean.contains("gl_FogFragCoord");
    let uses_legacy_color =
        v_clean.contains("gl_FrontColor") || f_clean.contains("gl_Color");
    let uses_legacy_tc0 = v_clean.contains("gl_TexCoord") || f_clean.contains("gl_TexCoord");

    let fog_loc = next_loc;
    if uses_fog_frag {
        next_loc += 1;
    }
    let col_loc = next_loc;
    if uses_legacy_color {
        next_loc += 1;
    }
    let tc0_loc = next_loc;
    let tc1_loc = next_loc + 1;
    if uses_legacy_tc0 {
        next_loc += 2;
    }

    // GLSL 330/450 `out BlockName { ... } vout;` / `in BlockName { ... } vin;` interface blocks
    let mut iface_blocks: BTreeMap<String, u32> = BTreeMap::new();
    collect_interface_blocks(&v_clean, true, &mut iface_blocks, &mut next_loc);
    collect_interface_blocks(&f_clean, false, &mut iface_blocks, &mut next_loc);

    // 2. Determine fragment output count (`gl_FragData[k]` max index vs `DRAWBUFFERS` count).
    let has_explicit_frag_outs = has_explicit_layout_out(&f_clean);
    let max_frag_data = find_max_frag_data_index(&f_clean);
    let frag_out_count = draw_buffers.len().max(max_frag_data + 1).clamp(1, 8);

    // 3. Emit Vulkan GLSL 450 vertex shader
    let mut vs_out = String::with_capacity(v_clean.len() + 6144);
    vs_out.push_str("#version 450 core\n");
    vs_out.push_str(&preamble_vs);
    vs_out.push_str(&build_uniform_type_overrides(&v_clean));
    vs_out.push_str(&build_saturate_helper_if_needed(&v_clean));
    vs_out.push_str(&build_modf_helper_if_needed(&v_clean));
    vs_out.push_str(&build_vertex_inputs_preamble(vkind, &v_clean));
    vs_out.push_str(&build_attribute_type_overrides(&v_clean));

    // Emit matched varyings as VS `out`
    for decl in varyings.values() {
        let interp = if decl.interp.is_empty() {
            String::new()
        } else {
            format!("{} ", decl.interp)
        };
        vs_out.push_str(&format!(
            "layout(location = {}) {}out {} {}{};\n",
            decl.location, interp, decl.ty, decl.name, decl.array_suffix
        ));
    }
    if uses_fog_frag {
        vs_out.push_str(&format!(
            "layout(location = {fog_loc}) out float _of_v_fog_frag_coord;\n"
        ));
    }
    if uses_legacy_color {
        vs_out.push_str(&format!(
            "layout(location = {col_loc}) out vec4 _of_v_front_color;\n"
        ));
    }
    if uses_legacy_tc0 {
        vs_out.push_str(&format!(
            "layout(location = {tc0_loc}) out vec4 _of_v_texcoord0;\n\
             layout(location = {tc1_loc}) out vec4 _of_v_texcoord1;\n"
        ));
    }

    // Emit user attributes that aren't built-ins as local globals initialized to zero
    let stage_custom_mask =
        config.stage_custom_colortex_mask[stage.custom_texture_stage_group() as usize];
    let non_mip_colortex_mask = !(config.colortex_mip_alloc_mask | stage_custom_mask);
    let (v_body, v_ginit_count) = rewrite_stage_body(
        &v_clean,
        stage,
        true,
        &varyings,
        &iface_blocks,
        &v_explicit_outs,
        frag_out_count,
        has_explicit_frag_outs,
        uses_fog_frag,
        uses_legacy_color,
        uses_legacy_tc0,
        config.shadow_hw_filtering,
        stage_custom_mask,
        non_mip_colortex_mask,
    );
    vs_out.push_str(&v_body);
    vs_out.push_str("\nvoid main() {\n");
    vs_out.push_str("    _of_init_vertex_inputs();\n");
    // Zero-initialize any varying that FS reads but VS might not write
    for decl in varyings.values() {
        if !v_explicit_outs.contains(&decl.name) && decl.array_suffix.is_empty() {
            vs_out.push_str(&format!("    {} = {}(0);\n", decl.name, decl.ty));
        }
    }
    if uses_fog_frag {
        vs_out.push_str("    _of_v_fog_frag_coord = 0.0;\n");
    }
    if uses_legacy_color {
        vs_out.push_str("    _of_v_front_color = _of_gl_Color;\n");
    }
    if uses_legacy_tc0 {
        vs_out.push_str("    _of_v_texcoord0 = _of_gl_MultiTexCoord0;\n");
        vs_out.push_str("    _of_v_texcoord1 = _of_gl_MultiTexCoord1;\n");
    }
    for k in 0..v_ginit_count {
        vs_out.push_str(&format!("    _of_ginit_{k}();\n"));
    }
    vs_out.push_str("    _of_user_main();\n");
    // Exact OpenGL NDC Z [-w, +w] -> Vulkan NDC Z [0, +w] conversion!
    vs_out.push_str("    gl_Position.z = gl_Position.z * 0.5 + gl_Position.w * 0.5;\n");
    vs_out.push_str("}\n");

    // 4. Emit Vulkan GLSL 450 fragment shader
    let mut fs_out = String::with_capacity(f_clean.len() + 6144);
    fs_out.push_str("#version 450 core\n");
    fs_out.push_str(&preamble_fs);
    fs_out.push_str(&build_uniform_type_overrides(&f_clean));
    fs_out.push_str(&build_saturate_helper_if_needed(&f_clean));
    fs_out.push_str(&build_modf_helper_if_needed(&f_clean));

    for decl in varyings.values() {
        let interp = if decl.interp.is_empty() {
            String::new()
        } else {
            format!("{} ", decl.interp)
        };
        fs_out.push_str(&format!(
            "layout(location = {}) {}in {} {}{};\n",
            decl.location, interp, decl.ty, decl.name, decl.array_suffix
        ));
    }
    if uses_fog_frag {
        fs_out.push_str(&format!(
            "layout(location = {fog_loc}) in float _of_v_fog_frag_coord;\n"
        ));
    }
    if uses_legacy_color {
        fs_out.push_str(&format!(
            "layout(location = {col_loc}) in vec4 _of_v_front_color;\n"
        ));
    }
    if uses_legacy_tc0 {
        fs_out.push_str(&format!(
            "layout(location = {tc0_loc}) in vec4 _of_v_texcoord0;\n\
             layout(location = {tc1_loc}) in vec4 _of_v_texcoord1;\n"
        ));
    }
    if !has_explicit_frag_outs {
        let mut used_locs: HashSet<u32> = HashSet::new();
        for i in 0..frag_out_count {
            let loc = if let Some(&mapped) = frag_out_locs.get(i) {
                used_locs.insert(mapped);
                mapped
            } else {
                let mut cand = i as u32;
                while used_locs.contains(&cand) {
                    cand += 1;
                }
                used_locs.insert(cand);
                cand
            };
            fs_out.push_str(&format!(
                "layout(location = {loc}) out vec4 _of_frag_out_{i};\n"
            ));
        }
    }

    let (f_body, f_ginit_count) = rewrite_stage_body(
        &f_clean,
        stage,
        false,
        &varyings,
        &iface_blocks,
        &f_explicit_ins,
        frag_out_count,
        has_explicit_frag_outs,
        uses_fog_frag,
        uses_legacy_color,
        uses_legacy_tc0,
        config.shadow_hw_filtering,
        stage_custom_mask,
        non_mip_colortex_mask,
    );
    fs_out.push_str(&f_body);
    fs_out.push_str("\nvoid main() {\n");
    if !has_explicit_frag_outs {
        for i in 0..frag_out_count {
            fs_out.push_str(&format!("    _of_frag_out_{i} = vec4(0.0, 0.0, 0.0, 1.0);\n"));
        }
    }
    for k in 0..f_ginit_count {
        fs_out.push_str(&format!("    _of_ginit_{k}();\n"));
    }
    fs_out.push_str("    _of_user_main();\n");
    let alpha_test = config.effective_alpha_test(stage);
    if !has_explicit_frag_outs && alpha_test > 0.0 && !stage.is_fullscreen() && !stage.is_shadow() {
        fs_out.push_str(&format!(
            "    if (_of_frag_out_0.a <= {alpha_test:.6}) {{ discard; }}\n"
        ));
    }
    fs_out.push_str("}\n");

    (vs_out, fs_out)
}

fn build_shared_preamble(
    stage: ShaderProgramId,
    config: &BufferConfig,
    is_vertex: bool,
) -> String {
    let mut s = String::with_capacity(4096);
    s.push_str(
        r#"
#define MC_VERSION 10809
#define MC_GL_VERSION 450
#define MC_GLSL_VERSION 450
#define MC_OS_WINDOWS
#define MC_RENDER_QUALITY 1.0
#define MC_SHADOW_QUALITY 1.0
#define gl_MaxDrawBuffers 8
// Standard OptiFine / Iris texture format constants (`const int colortexNFormat = RGBA16F;`)
#define R8 0
#define RG8 1
#define RGB8 2
#define RGBA 3
#define RGBA8 3
#define R16 4
#define RG16 5
#define RGB16 6
#define RGBA16 7
#define R16F 8
#define RG16F 9
#define RGB16F 10
#define RGBA16F 11
#define R32F 12
#define RG32F 13
#define RGB32F 14
#define RGBA32F 15
#define R11F_G11F_B10F 16
#define RGB10_A2 17
#define RGB10_A2UI 18
#define RGBA8_SNORM 19
#define RGB8_SNORM 28
#define RG8_SNORM 29
#define R8_SNORM 30
#define R16_SNORM 31
#define RG16_SNORM 32
#define RGB16_SNORM 20
#define RGBA16_SNORM 21
#define R32I 22
#define R32UI 23
#define RG32I 24
#define RG32UI 25
#define RGBA32I 26
#define RGBA32UI 27

layout(set = 0, binding = 0) uniform OptifineUniforms {
    mat4 u_gbufferModelView;
    mat4 u_gbufferModelViewInverse;
    mat4 u_gbufferProjection;
    mat4 u_gbufferProjectionInverse;
    mat4 u_gbufferPreviousModelView;
    mat4 u_gbufferPreviousProjection;
    mat4 u_shadowModelView;
    mat4 u_shadowModelViewInverse;
    mat4 u_shadowProjection;
    mat4 u_shadowProjectionInverse;
    mat4 u_gl_ModelViewMatrix;
    mat4 u_gl_ProjectionMatrix;
    mat4 u_gl_ModelViewProjectionMatrix;
    mat4 u_gl_NormalMatrix;
    mat4 u_gbufferViewProj;
    mat4 u_shadowViewProj;
    vec4 u_cameraPosition;
    vec4 u_previousCameraPosition;
    vec4 u_sunPosition;
    vec4 u_moonPosition;
    vec4 u_shadowLightPosition;
    vec4 u_upPosition;
    vec4 u_skyColor;
    vec4 u_fogColor;
    vec4 u_fogAndClip;
    vec4 u_viewportAndDt;
    vec4 u_timeAndFx;
    vec4 u_entityColor;
    vec4 u_atlasAndShadow;
    ivec4 u_timeInts;
    ivec4 u_eyeBrightness;
    ivec4 u_heldItems;
    ivec4 u_stateInts;
    ivec4 u_stageInts;
    ivec4 u_blockIdTable[8];
    vec4 u_animParams;
} of_u;

layout(set = 1, binding = 0) uniform sampler _of_s_linear;
layout(set = 1, binding = 1) uniform sampler _of_s_nearest;
layout(set = 1, binding = 2) uniform sampler _of_s_repeat;
layout(set = 1, binding = 3) uniform samplerShadow _of_s_shadow;
layout(set = 1, binding = 4) uniform texture2D _of_t_gtexture;
layout(set = 1, binding = 5) uniform texture2D _of_t_lightmap;
layout(set = 1, binding = 6) uniform texture2D _of_t_normals;
layout(set = 1, binding = 7) uniform texture2D _of_t_specular;
layout(set = 1, binding = 8) uniform texture2D _of_t_noisetex;
layout(set = 1, binding = 9) uniform texture2D _of_t_shadowtex0;
layout(set = 1, binding = 10) uniform texture2D _of_t_shadowtex1;
layout(set = 1, binding = 11) uniform texture2D _of_t_shadowcolor0;
layout(set = 1, binding = 12) uniform texture2D _of_t_shadowcolor1;
layout(set = 1, binding = 13) uniform texture2D _of_t_depthtex0;
layout(set = 1, binding = 14) uniform texture2D _of_t_depthtex1;
layout(set = 1, binding = 15) uniform texture2D _of_t_depthtex2;
layout(set = 1, binding = 16) uniform texture2D _of_t_colortex0;
layout(set = 1, binding = 17) uniform texture2D _of_t_colortex1;
layout(set = 1, binding = 18) uniform texture2D _of_t_colortex2;
layout(set = 1, binding = 19) uniform texture2D _of_t_colortex3;
layout(set = 1, binding = 20) uniform texture2D _of_t_colortex4;
layout(set = 1, binding = 21) uniform texture2D _of_t_colortex5;
layout(set = 1, binding = 22) uniform texture2D _of_t_colortex6;
layout(set = 1, binding = 23) uniform texture2D _of_t_colortex7;
layout(set = 1, binding = 24) uniform texture2D _of_t_colortex8;
layout(set = 1, binding = 25) uniform texture2D _of_t_colortex9;
layout(set = 1, binding = 26) uniform texture2D _of_t_colortex10;
layout(set = 1, binding = 27) uniform texture2D _of_t_colortex11;
layout(set = 1, binding = 28) uniform texture2D _of_t_colortex12;
layout(set = 1, binding = 29) uniform texture2D _of_t_colortex13;
layout(set = 1, binding = 30) uniform texture2D _of_t_colortex14;
layout(set = 1, binding = 31) uniform texture2D _of_t_colortex15;

// Standard OptiFine / Iris uniform macros (redirect transparently into OptifineUniforms UBO)
#define gbufferModelView of_u.u_gbufferModelView
#define gbufferModelViewInverse of_u.u_gbufferModelViewInverse
#define gbufferProjection of_u.u_gbufferProjection
#define gbufferProjectionInverse of_u.u_gbufferProjectionInverse
#define gbufferPreviousModelView of_u.u_gbufferPreviousModelView
#define gbufferPreviousProjection of_u.u_gbufferPreviousProjection
#define shadowModelView of_u.u_shadowModelView
#define shadowModelViewInverse of_u.u_shadowModelViewInverse
#define shadowProjection of_u.u_shadowProjection
#define shadowProjectionInverse of_u.u_shadowProjectionInverse
#define gl_ModelViewMatrix of_u.u_gl_ModelViewMatrix
#define gl_ProjectionMatrix of_u.u_gl_ProjectionMatrix
#define gl_ModelViewProjectionMatrix of_u.u_gl_ModelViewProjectionMatrix
#define gl_NormalMatrix mat3(of_u.u_gl_NormalMatrix)
#define gl_NormalScale 1.0
#define gl_FogCoord 0.0
#define modelViewMatrix of_u.u_gl_ModelViewMatrix
#define projectionMatrix of_u.u_gl_ProjectionMatrix
#define modelViewProjectionMatrix of_u.u_gl_ModelViewProjectionMatrix
#define normalMatrix mat3(of_u.u_gl_NormalMatrix)
#define chunkOffset vec3(0.0)
#define cameraPosition (of_u.u_cameraPosition.xyz)
#define cameraPositionInt ivec3(floor(of_u.u_cameraPosition.xyz))
#define cameraPositionFract fract(of_u.u_cameraPosition.xyz)
#define eyeAltitude (of_u.u_cameraPosition.w)
#define darknessFactor 0.0
#define darknessLightFactor 0.0
#define playerMood 0.0
#define biome_precipitation 1
#define biome_category 0
#define cloudHeight 128.0
#define relativeEyePosition vec3(0.0)
#define previousCameraPosition (of_u.u_previousCameraPosition.xyz)
#define previousCameraPositionInt ivec3(floor(of_u.u_previousCameraPosition.xyz))
#define previousCameraPositionFract fract(of_u.u_previousCameraPosition.xyz)
#define centerDepthSmooth (of_u.u_previousCameraPosition.w)
#define sunPosition (of_u.u_sunPosition.xyz)
#define sunAngle (of_u.u_sunPosition.w)
#define moonPosition (of_u.u_moonPosition.xyz)
#define shadowAngle (of_u.u_moonPosition.w)
#define shadowLightPosition (of_u.u_shadowLightPosition.xyz)
#define rainStrength (of_u.u_shadowLightPosition.w)
#define thunderStrength (of_u.u_shadowLightPosition.w * 0.5)
#define upPosition (of_u.u_upPosition.xyz)
#define wetness (of_u.u_upPosition.w)
#define dryness (1.0 - of_u.u_upPosition.w)
#define skyColor (of_u.u_skyColor.rgb)
#define screenBrightness (of_u.u_skyColor.w)
#define fogColor (of_u.u_fogColor.rgb)
#define fogDensity (of_u.u_fogColor.w)
#define fogStart (of_u.u_fogAndClip.x)
#define fogEnd (of_u.u_fogAndClip.y)
#define near (of_u.u_fogAndClip.z)
#define far (of_u.u_fogAndClip.w)
#define viewWidth (of_u.u_viewportAndDt.x)
#define viewHeight (of_u.u_viewportAndDt.y)
#define aspectRatio (of_u.u_viewportAndDt.z)
#define frameTime (of_u.u_viewportAndDt.w)
#define frameTimeSmooth max(of_u.u_viewportAndDt.w, 0.0005)
#define frameTimeCounter (of_u.u_timeAndFx.x)
#define framemod2 float(of_u.u_timeInts.w % 2)
#define framemod4 float(of_u.u_timeInts.w % 4)
#define framemod8 float(of_u.u_timeInts.w % 8)
#define framemod600 float(of_u.u_timeInts.w % 600)
#define eyeBrightnessM clamp(float(of_u.u_eyeBrightness.w) / 240.0, 0.0, 1.0)
#define eyeBrightnessM2 (float(of_u.u_eyeBrightness.y) > 239.0 ? 1.0 : 0.0)
#define rainFactor (of_u.u_shadowLightPosition.w)
#define isEyeInCave ((of_u.u_stateInts.x == 0 && of_u.u_cameraPosition.w < 5.0) ? clamp(1.0 - float(of_u.u_eyeBrightness.w) / 240.0, 0.0, 1.0) : 0.0)
#define inDry 0.0
#define inRainy 1.0
#define inSnowy 0.0
#define starter clamp(of_u.u_timeAndFx.x * 0.5, 0.0, 1.0)
#define velocity length(of_u.u_cameraPosition.xyz - of_u.u_previousCameraPosition.xyz)
#define maxBlindnessDarkness (of_u.u_timeAndFx.z)
#define eyePosition (of_u.u_cameraPosition.xyz)
#define playerLookVector normalize(vec3(-of_u.u_gbufferModelView[0][2], -of_u.u_gbufferModelView[1][2], -of_u.u_gbufferModelView[2][2]))
#define lightningBoltPosition vec4(0.0)
#define currentRenderedItemId (of_u.u_heldItems.x)
#define heavyFog false
#define isElytraFlying false
#define inNetherWastes 1.0
#define inCrimsonForest 0.0
#define inWarpedForest 0.0
#define inBasaltDeltas 0.0
#define inSoulValley 0.0
#define inPaleGarden 0.0
#define inSulfurCaves 0.0
#define inIceCaves 0.0
#define nightVision (of_u.u_timeAndFx.y)
#define blindness (of_u.u_timeAndFx.z)
#define alphaTestRef (of_u.u_timeAndFx.w)
#define entityColor (of_u.u_entityColor)
#define atlasSize (ivec2(of_u.u_atlasAndShadow.xy))
#define worldTime (of_u.u_timeInts.x)
#define worldDay (of_u.u_timeInts.y)
#define moonPhase (of_u.u_timeInts.z)
#define frameCounter (of_u.u_timeInts.w)
#define eyeBrightness (of_u.u_eyeBrightness.xy)
#define eyeBrightnessSmooth (of_u.u_eyeBrightness.zw)
#define heldItemId (of_u.u_heldItems.x)
#define heldBlockLightValue (of_u.u_heldItems.y)
#define heldItemId2 (of_u.u_heldItems.z)
#define heldBlockLightValue2 (of_u.u_heldItems.w)
#define isEyeInWater (of_u.u_stateInts.x)
#define hideGUI (of_u.u_stateInts.y)
#define entityId (of_u.u_stateInts.z)
#define blockEntityId (of_u.u_stateInts.w)
#define renderStage (of_u.u_stageInts.x)
#define fogMode (of_u.u_stageInts.y)
#define fogShape 0

struct _OfGlFogParameters {
    vec4 color;
    float density;
    float start;
    float end;
    float scale;
};
_OfGlFogParameters _of_get_gl_fog() {
    _OfGlFogParameters f;
    f.color = vec4(of_u.u_fogColor.rgb, 1.0);
    f.density = of_u.u_fogColor.w;
    f.start = of_u.u_fogAndClip.x;
    f.end = of_u.u_fogAndClip.y;
    f.scale = 1.0 / max(of_u.u_fogAndClip.y - of_u.u_fogAndClip.x, 1.0);
    return f;
}
#define gl_Fog _of_get_gl_fog()

// Combined texture+sampler aliases (naga Vulkan GLSL 450 separate texture2D + sampler!)
#define gtexture sampler2D(_of_t_gtexture, _of_s_nearest)
#define tex sampler2D(_of_t_gtexture, _of_s_nearest)
#define lightmap sampler2D(_of_t_lightmap, _of_s_linear)
#define normals sampler2D(_of_t_normals, _of_s_nearest)
#define specular sampler2D(_of_t_specular, _of_s_nearest)
#define noisetex sampler2D(_of_t_noisetex, _of_s_repeat)
#define shadowtex0 sampler2D(_of_t_shadowtex0, _of_s_nearest)
#define shadowtex1 sampler2D(_of_t_shadowtex1, _of_s_nearest)
#define shadow sampler2D(_of_t_shadowtex0, _of_s_nearest)
#define watershadow sampler2D(_of_t_shadowtex1, _of_s_nearest)
#define shadowcolor0 sampler2D(_of_t_shadowcolor0, _of_s_linear)
#define shadowcolor sampler2D(_of_t_shadowcolor0, _of_s_linear)
#define shadowcolor1 sampler2D(_of_t_shadowcolor1, _of_s_linear)
#define depthtex0 sampler2D(_of_t_depthtex0, _of_s_nearest)
#define depthtex1 sampler2D(_of_t_depthtex1, _of_s_nearest)
#define depthtex2 sampler2D(_of_t_depthtex2, _of_s_nearest)
#define gdepthtex depthtex0
"#,
    );
    let custom_mask = config.stage_custom_colortex_mask[stage.custom_texture_stage_group() as usize];
    for i in 0..super::MAX_COLORTEX {
        let samp = if (custom_mask & (1u16 << i)) != 0 {
            "_of_s_repeat"
        } else {
            "_of_s_linear"
        };
        s.push_str(&format!(
            "#define colortex{i} sampler2D(_of_t_colortex{i}, {samp})\n"
        ));
    }
    s.push_str(
        r#"#define gcolor colortex0
#define gdepth colortex1
#define gnormal colortex2
#define composite colortex3
#define gaux1 colortex4
#define gaux2 colortex5
#define gaux3 colortex6
#define gaux4 colortex7

// Legacy GLSL 120 texture & shadow lookup compatibility helpers (`texture2D`/`texture3D`/`textureCube`
// function calls are rewritten token-aware so the Vulkan GLSL 450 `texture2D` type remains intact!).
#define texture2DLod textureLod
#define texture2DGradARB textureGrad
#define texture2DGrad textureGrad
#define texture2DProj textureProj
#define texture2DProjLod textureProjLod
#define texture2DProjGradARB textureProjGrad
#define texture2DProjGrad textureProjGrad
vec4 _of_shadow_cmp(float depth_sample, float ref_z) {
    return vec4(ref_z <= depth_sample ? 1.0 : 0.0);
}
"#,
    );
    if is_vertex {
        s.push_str(
            r#"
#define gl_VertexID gl_VertexIndex
#define gl_InstanceID gl_InstanceIndex
"#,
        );
    }
    if matches!(stage, ShaderProgramId::Shadow) {
        s.push_str(
            r#"
#define modelViewMatrixInverse of_u.u_shadowModelViewInverse
#define projectionMatrixInverse of_u.u_shadowProjectionInverse
#define gl_ModelViewMatrixInverse of_u.u_shadowModelViewInverse
#define gl_ModelViewMatrixInverseTranspose transpose(of_u.u_shadowModelViewInverse)
#define gl_ProjectionMatrixInverse of_u.u_shadowProjectionInverse
#define gl_ModelViewProjectionMatrixInverse (of_u.u_shadowModelViewInverse * of_u.u_shadowProjectionInverse)
"#,
        );
    } else {
        s.push_str(
            r#"
#define modelViewMatrixInverse of_u.u_gbufferModelViewInverse
#define projectionMatrixInverse of_u.u_gbufferProjectionInverse
#define gl_ModelViewMatrixInverse of_u.u_gbufferModelViewInverse
#define gl_ModelViewMatrixInverseTranspose transpose(of_u.u_gbufferModelViewInverse)
#define gl_ProjectionMatrixInverse of_u.u_gbufferProjectionInverse
#define gl_ModelViewProjectionMatrixInverse (of_u.u_gbufferModelViewInverse * of_u.u_gbufferProjectionInverse)
"#,
        );
    }
    s.push_str(
        r#"
#define shadow2D(s, p) _of_shadow_cmp(texture(s, (p).xy).r, (p).z)
#define shadow2DLod(s, p, lod) _of_shadow_cmp(textureLod(s, (p).xy, lod).r, (p).z)
#define shadow2DProj(s, p) shadow2D(s, (p).xyz / (p).w)
#define shadow2DProjLod(s, p, lod) shadow2DLod(s, (p).xyz / (p).w, lod)
"#,
    );

    // gl_TextureMatrix[0..2] helper (works in both VS and FS)
    s.push_str(
        r#"
mat4 _of_get_texture_matrix(int idx) {
    if (idx == 1) {
        // Maps gl_MultiTexCoord1 [0..240] -> exact [0.5/16 .. 15.5/16] lightmap texel center!
        return mat4(
            vec4(1.0 / 256.0, 0.0, 0.0, 0.0),
            vec4(0.0, 1.0 / 256.0, 0.0, 0.0),
            vec4(0.0, 0.0, 1.0, 0.0),
            vec4(0.5 / 16.0, 0.5 / 16.0, 0.0, 1.0)
        );
    }
    return mat4(1.0);
}
"#,
    );
    s
}

fn build_vertex_inputs_preamble(vkind: StageVertexKind, v_clean: &str) -> String {
    let mut s = String::with_capacity(2048);
    s.push_str(
        r#"
vec4 _of_gl_Vertex;
vec4 _of_gl_MultiTexCoord0;
vec4 _of_gl_MultiTexCoord1;
vec4 _of_gl_Color;
vec3 _of_gl_Normal;
vec4 _of_mc_Entity;
vec4 _of_mc_midTexCoord;
vec4 _of_at_tangent;
vec3 _of_at_midBlock;

#define gl_Vertex _of_gl_Vertex
#define gl_MultiTexCoord0 _of_gl_MultiTexCoord0
#define gl_MultiTexCoord1 _of_gl_MultiTexCoord1
#define gl_MultiTexCoord2 _of_gl_MultiTexCoord1
#define gl_Color _of_gl_Color
#define gl_Normal _of_gl_Normal
#define mc_Entity _of_mc_Entity
#define mc_midTexCoord _of_mc_midTexCoord
#define at_tangent _of_at_tangent
#define at_midBlock _of_at_midBlock
#define at_velocity vec3(0.0)
#define vaPosition (_of_gl_Vertex.xyz)
#define vaUV0 (_of_gl_MultiTexCoord0.xy)
#define vaUV1 ivec2(0, 0)
#define vaUV2 (ivec2(_of_gl_MultiTexCoord1.xy))
#define vaColor _of_gl_Color
#define vaNormal _of_gl_Normal
#define ftransform() (of_u.u_gl_ModelViewProjectionMatrix * _of_gl_Vertex)
"#,
    );

    match vkind {
        StageVertexKind::Terrain => {
            let need_normal = v_clean.contains("gl_Normal") || v_clean.contains("vaNormal");
            let need_tangent = v_clean.contains("at_tangent");
            let need_entity = v_clean.contains("mc_Entity");
            let need_mid_tex = v_clean.contains("mc_midTexCoord");
            let need_mid_block = v_clean.contains("at_midBlock");
            s.push_str(
                r#"
layout(location = 0) in uvec4 _of_in_pos_light;
layout(location = 1) in vec2 _of_in_uv;
layout(location = 2) in vec4 _of_in_color_shade;
"#,
            );
            if need_normal {
                s.push_str(
                    r#"
const vec3 _OF_TERRAIN_NORMALS[8] = vec3[8](
    vec3(0.0, 1.0, 0.0), vec3(0.0, -1.0, 0.0), vec3(0.0, 0.0, -1.0), vec3(0.0, 0.0, 1.0),
    vec3(-1.0, 0.0, 0.0), vec3(1.0, 0.0, 0.0), vec3(1.0, 0.0, 0.0), vec3(1.0, 0.0, 0.0)
);
"#,
                );
            }
            if need_tangent {
                s.push_str(
                    r#"
const vec4 _OF_TERRAIN_TANGENTS[8] = vec4[8](
    vec4(1.0, 0.0, 0.0, 1.0), vec4(1.0, 0.0, 0.0, 1.0), vec4(-1.0, 0.0, 0.0, 1.0), vec4(1.0, 0.0, 0.0, 1.0),
    vec4(0.0, 0.0, 1.0, 1.0), vec4(0.0, 0.0, -1.0, 1.0), vec4(0.0, 0.0, -1.0, 1.0), vec4(0.0, 0.0, -1.0, 1.0)
);
"#,
                );
            }
            s.push_str(
                r#"
void _of_init_vertex_inputs() {
    uint _of_inst = uint(gl_InstanceIndex);
    int _of_dx = int(_of_inst & 0x7FFu) - 1024;
    int _of_dz = int((_of_inst >> 11u) & 0x7FFu) - 1024;
    uint _of_ym = (_of_inst >> 22u) & 0x1Fu;
    float _of_cam_cx = floor(of_u.u_cameraPosition.x * 0.0625);
    float _of_cam_cz = floor(of_u.u_cameraPosition.z * 0.0625);
    float _of_wx = (_of_cam_cx + float(_of_dx)) * 16.0 + float(_of_in_pos_light.x) * (1.0 / 2048.0) - 2.0;
    float _of_wz = (_of_cam_cz + float(_of_dz)) * 16.0 + float(_of_in_pos_light.z) * (1.0 / 2048.0) - 2.0;
    float _of_wy = (_of_ym == 31u)
        ? (float(_of_in_pos_light.y) * (1.0 / 128.0) - 68.0)
        : ((float(_of_ym) + of_u.u_animParams.y) * 16.0 + float(_of_in_pos_light.y) * (1.0 / 2048.0) - 2.0);
    vec3 _of_wpos = vec3(_of_wx, _of_wy, _of_wz);
    _of_gl_Vertex = vec4(_of_wpos, 1.0);
    _of_gl_MultiTexCoord0 = vec4(_of_in_uv, 0.0, 1.0);
    _of_gl_MultiTexCoord1 = vec4(
        float(_of_in_pos_light.w & 0xFFu),
        float((_of_in_pos_light.w >> 8u) & 0xFFu),
        0.0,
        1.0
    );
    _of_gl_Color = vec4(_of_in_color_shade.rgb, 1.0);
"#,
            );
            if need_normal || need_tangent || need_entity {
                s.push_str("    uint meta = uint(_of_in_color_shade.a * 255.0 + 0.5);\n");
                if need_normal || need_tangent {
                    s.push_str("    uint nidx = meta & 7u;\n");
                }
                if need_normal {
                    s.push_str("    _of_gl_Normal = _OF_TERRAIN_NORMALS[nidx];\n");
                }
                if need_tangent {
                    s.push_str("    _of_at_tangent = _OF_TERRAIN_TANGENTS[nidx];\n");
                }
                if need_entity {
                    s.push_str(
                        "    uint cls = (meta >> 3u) & 31u;\n\
                             int block_id = of_u.u_blockIdTable[cls >> 2u][cls & 3u];\n\
                             _of_mc_Entity = vec4(float(block_id), 0.0, 0.0, 1.0);\n",
                    );
                }
            }
            if need_mid_tex {
                s.push_str(
                    "    vec2 tiles = max(of_u.u_atlasAndShadow.xy * 0.0625, vec2(1.0));\n\
                         _of_mc_midTexCoord = vec4((floor(_of_in_uv * tiles) + vec2(0.5)) / tiles, 0.0, 1.0);\n",
                );
            }
            if need_mid_block {
                s.push_str("    _of_at_midBlock = vec3(0.5) - fract(_of_wpos);\n");
            }
            s.push_str("}\n");
        }
        StageVertexKind::Entity => {
            s.push_str(
                r#"
layout(location = 0) in vec3 _of_in_pos;
layout(location = 1) in vec2 _of_in_uv;
layout(location = 2) in vec3 _of_in_normal;
layout(location = 3) in vec4 _of_in_color;

void _of_init_vertex_inputs() {
    _of_gl_Vertex = vec4(_of_in_pos, 1.0);
    _of_gl_MultiTexCoord0 = vec4(_of_in_uv, 0.0, 1.0);
    _of_gl_MultiTexCoord1 = vec4(vec2(of_u.u_eyeBrightness.xy), 0.0, 1.0);
    _of_gl_Color = _of_in_color;
    _of_gl_Normal = normalize(_of_in_normal + vec3(0.0, 1e-6, 0.0));
    _of_mc_Entity = vec4(float(of_u.u_stateInts.z), 0.0, 0.0, 1.0);
    _of_mc_midTexCoord = vec4(_of_in_uv, 0.0, 1.0);
    vec3 up_ref = abs(_of_gl_Normal.y) > 0.9 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 1.0, 0.0);
    _of_at_tangent = vec4(normalize(cross(up_ref, _of_gl_Normal)), 1.0);
    _of_at_midBlock = vec3(0.0);
}
"#,
            );
        }
        StageVertexKind::Particle => {
            s.push_str(
                r#"
layout(location = 0) in vec3 _of_in_pos;
layout(location = 1) in vec2 _of_in_uv;
layout(location = 2) in vec4 _of_in_color;

void _of_init_vertex_inputs() {
    _of_gl_Vertex = vec4(_of_in_pos, 1.0);
    _of_gl_MultiTexCoord0 = vec4(_of_in_uv, 0.0, 1.0);
    _of_gl_MultiTexCoord1 = vec4(240.0, 240.0, 0.0, 1.0);
    _of_gl_Color = _of_in_color;
    _of_gl_Normal = vec3(0.0, 1.0, 0.0);
    _of_mc_Entity = vec4(0.0);
    _of_mc_midTexCoord = vec4(_of_in_uv, 0.0, 1.0);
    _of_at_tangent = vec4(1.0, 0.0, 0.0, 1.0);
    _of_at_midBlock = vec3(0.0);
}
"#,
            );
        }
        StageVertexKind::Line => {
            s.push_str(
                r#"
layout(location = 0) in vec3 _of_in_pos;
layout(location = 1) in vec4 _of_in_color;

void _of_init_vertex_inputs() {
    _of_gl_Vertex = vec4(_of_in_pos, 1.0);
    _of_gl_MultiTexCoord0 = vec4(0.0, 0.0, 0.0, 1.0);
    _of_gl_MultiTexCoord1 = vec4(240.0, 240.0, 0.0, 1.0);
    _of_gl_Color = _of_in_color;
    _of_gl_Normal = vec3(0.0, 1.0, 0.0);
    _of_mc_Entity = vec4(0.0);
    _of_mc_midTexCoord = vec4(0.0, 0.0, 0.0, 1.0);
    _of_at_tangent = vec4(1.0, 0.0, 0.0, 1.0);
    _of_at_midBlock = vec3(0.0);
}
"#,
            );
        }
        StageVertexKind::Fullscreen => {
            s.push_str(
                r#"
void _of_init_vertex_inputs() {
    vec2 uv = vec2(0.0, 0.0);
    if (gl_VertexIndex == 1) {
        uv = vec2(2.0, 0.0);
    } else if (gl_VertexIndex == 2) {
        uv = vec2(0.0, 2.0);
    }
    vec2 ndc = uv * 2.0 - vec2(1.0);
    _of_gl_Vertex = vec4(ndc, 0.0, 1.0);
    _of_gl_MultiTexCoord0 = vec4(uv, 0.0, 1.0);
    _of_gl_MultiTexCoord1 = vec4(240.0, 240.0, 0.0, 1.0);
    _of_gl_Color = vec4(1.0);
    _of_gl_Normal = vec3(0.0, 0.0, 1.0);
    _of_mc_Entity = vec4(0.0);
    _of_mc_midTexCoord = vec4(uv, 0.0, 1.0);
    _of_at_tangent = vec4(1.0, 0.0, 0.0, 1.0);
    _of_at_midBlock = vec3(0.0);
}
"#,
            );
        }
        StageVertexKind::GpuEntityBox => {
            s.push_str(
                r#"
layout(location = 0) in vec4 _of_inst_row0;
layout(location = 1) in vec4 _of_inst_row1;
layout(location = 2) in vec4 _of_inst_row2;
layout(location = 3) in uvec4 _of_inst_meta;

const vec3 _OF_CUBE_CORNERS[8] = vec3[8](
    vec3(0.0, 0.0, 0.0),
    vec3(1.0, 0.0, 0.0),
    vec3(1.0, 1.0, 0.0),
    vec3(0.0, 1.0, 0.0),
    vec3(0.0, 0.0, 1.0),
    vec3(1.0, 0.0, 1.0),
    vec3(1.0, 1.0, 1.0),
    vec3(0.0, 1.0, 1.0)
);
const uvec4 _OF_FACE_QUADS[6] = uvec4[6](
    uvec4(5u, 1u, 2u, 6u),
    uvec4(0u, 4u, 7u, 3u),
    uvec4(5u, 4u, 0u, 1u),
    uvec4(2u, 3u, 7u, 6u),
    uvec4(1u, 0u, 3u, 2u),
    uvec4(4u, 5u, 6u, 7u)
);
const uint _OF_QUAD_TRI[6] = uint[6](0u, 1u, 2u, 0u, 2u, 3u);

void _of_init_vertex_inputs() {
    uint vid = uint(gl_VertexIndex);
    uint face = vid / 6u;
    uint tri_i = vid % 6u;
    uint uv_ps = _of_inst_meta.x;
    uint mpack = _of_inst_meta.y;
    uint cpack = _of_inst_meta.z;
    uint flags = (mpack >> 8u) & 15u;
    bool mirrored = (flags & 1u) != 0u;
    uint q_slot = _OF_QUAD_TRI[tri_i];
    if (mirrored) {
        q_slot = 3u - q_slot;
    }

    uvec4 q = _OF_FACE_QUADS[face];
    vec3 c0 = _OF_CUBE_CORNERS[q.x];
    vec3 c1 = _OF_CUBE_CORNERS[q.y];
    vec3 c2 = _OF_CUBE_CORNERS[q.z];
    uint corner_idx = (q_slot < 2u) ? ((q_slot == 1u) ? q.y : q.x) : ((q_slot == 3u) ? q.w : q.z);
    vec4 local_p = vec4(_OF_CUBE_CORNERS[corner_idx], 1.0);
    vec3 world_pos = vec3(
        dot(_of_inst_row0, local_p),
        dot(_of_inst_row1, local_p),
        dot(_of_inst_row2, local_p)
    );

    vec3 e1_local = c1 - c0;
    vec3 e2_local = c2 - c0;
    vec3 e1_w = vec3(dot(_of_inst_row0.xyz, e1_local), dot(_of_inst_row1.xyz, e1_local), dot(_of_inst_row2.xyz, e1_local));
    vec3 e2_w = vec3(dot(_of_inst_row0.xyz, e2_local), dot(_of_inst_row1.xyz, e2_local), dot(_of_inst_row2.xyz, e2_local));
    vec3 raw_n = cross(e1_w, e2_w) * (mirrored ? -1.0 : 1.0);
    float n_len_sq = dot(raw_n, raw_n);
    vec3 normal = (n_len_sq > 1e-12) ? (raw_n * inversesqrt(n_len_sq)) : vec3(0.0, 1.0, 0.0);

    float u = float(uv_ps & 255u);
    float tv = float((uv_ps >> 8u) & 255u);
    float dx = float((uv_ps >> 16u) & 255u);
    float dy = float((uv_ps >> 24u) & 255u);
    float dz = float(mpack & 255u);
    float u1 = u;
    float v1 = tv;
    float u2 = u;
    float v2 = tv;
    if (face == 0u) {
        u1 = u + dz + dx;
        v1 = tv + dz;
        u2 = u1 + dz;
        v2 = v1 + dy;
    } else if (face == 1u) {
        u1 = u;
        v1 = tv + dz;
        u2 = u + dz;
        v2 = v1 + dy;
    } else if (face == 2u) {
        u1 = u + dz;
        v1 = tv;
        u2 = u1 + dx;
        v2 = tv + dz;
    } else if (face == 3u) {
        u1 = u + dz + dx;
        v1 = tv + dz;
        u2 = u1 + dx;
        v2 = tv;
    } else if (face == 4u) {
        u1 = u + dz;
        v1 = tv + dz;
        u2 = u1 + dx;
        v2 = v1 + dy;
    } else {
        u1 = u + dz + dx + dz;
        v1 = tv + dz;
        u2 = u1 + dx;
        v2 = v1 + dy;
    }
    float uv_u = ((q_slot == 0u || q_slot == 3u) ? u2 : u1) * 0.015625;
    float uv_v = ((q_slot == 2u || q_slot == 3u) ? v2 : v1) * 0.015625;

    float bl = float((mpack >> 12u) & 15u);
    float sl = float((mpack >> 16u) & 15u);
    if ((flags & 2u) != 0u) {
        bl = 15.0;
        sl = 15.0;
    }
    vec4 col = vec4(
        float(cpack & 255u),
        float((cpack >> 8u) & 255u),
        float((cpack >> 16u) & 255u),
        float((cpack >> 24u) & 255u)
    ) * (1.0 / 255.0);

    _of_gl_Vertex = vec4(world_pos, 1.0);
    _of_gl_MultiTexCoord0 = vec4(uv_u, uv_v, 0.0, 1.0);
    _of_gl_MultiTexCoord1 = vec4(bl * 16.0, sl * 16.0, 0.0, 1.0);
    _of_gl_Color = col;
    _of_gl_Normal = normalize(normal + vec3(0.0, 1e-6, 0.0));
    _of_mc_Entity = vec4(float(of_u.u_stateInts.z), 0.0, 0.0, 1.0);
    _of_mc_midTexCoord = vec4(uv_u, uv_v, 0.0, 1.0);
    vec3 up_ref = abs(_of_gl_Normal.y) > 0.9 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 1.0, 0.0);
    _of_at_tangent = vec4(normalize(cross(up_ref, _of_gl_Normal)), 1.0);
    _of_at_midBlock = vec3(0.0);
}
"#,
            );
        }
        StageVertexKind::GpuExtrudedItem => {
            s.push_str(
                r#"
layout(location = 0) in vec3 _of_ex_pos;
layout(location = 1) in vec2 _of_ex_uv;
layout(location = 2) in uint _of_ex_nl;
layout(location = 3) in vec4 _of_ex_c0;
layout(location = 4) in vec4 _of_ex_c1;
layout(location = 5) in vec4 _of_ex_c2;
layout(location = 6) in vec4 _of_ex_base;
layout(location = 7) in vec4 _of_ex_ov;
layout(location = 8) in vec4 _of_ex_lm;

void _of_init_vertex_inputs() {
    vec3 c0 = _of_ex_c0.xyz;
    vec3 c1 = _of_ex_c1.xyz;
    vec3 c2 = _of_ex_c2.xyz;
    vec3 c3 = vec3(_of_ex_c0.w, _of_ex_c1.w, _of_ex_c2.w);
    if (_of_ex_lm.z > 0.5) {
        float age_t = _of_ex_c1.x + of_u.u_animParams.x;
        float hover = _of_ex_c0.w;
        float bob = sin(age_t * 0.1 + hover) * 0.1 + 0.1;
        float rot_y = age_t * 0.05 + hover;
        float sin_y = sin(rot_y);
        float cos_y = cos(rot_y);
        float s = _of_ex_c1.z;
        float z_off = _of_ex_c1.y;
        c0 = vec3(cos_y * s, 0.0, -sin_y * s);
        c1 = vec3(0.0, s, 0.0);
        c2 = vec3(sin_y * s, 0.0, cos_y * s);
        c3 = vec3(_of_ex_c0.x + sin_y * z_off, _of_ex_c0.y + bob + 0.25, _of_ex_c0.z + cos_y * z_off);
    }
    vec3 world_pos = c0 * _of_ex_pos.x + c1 * _of_ex_pos.y + c2 * _of_ex_pos.z + c3;

    vec3 raw_nx = cross(c1, c2);
    vec3 raw_ny = cross(c2, c0);
    vec3 raw_nz = cross(c0, c1);
    float lx = dot(raw_nx, raw_nx);
    float ly = dot(raw_ny, raw_ny);
    float lz = dot(raw_nz, raw_nz);
    vec3 nx = (lx > 1e-12) ? (raw_nx * inversesqrt(lx)) : vec3(1.0, 0.0, 0.0);
    vec3 ny = (ly > 1e-12) ? (raw_ny * inversesqrt(ly)) : vec3(0.0, 1.0, 0.0);
    vec3 nz = (lz > 1e-12) ? (raw_nz * inversesqrt(lz)) : vec3(0.0, 0.0, 1.0);

    uint ncode = _of_ex_nl & 255u;
    vec3 wn = nx;
    if (ncode == 1u) {
        wn = -nx;
    } else if (ncode == 2u) {
        wn = ny;
    } else if (ncode == 3u) {
        wn = -ny;
    } else if (ncode == 4u) {
        wn = nz;
    } else if (ncode == 5u) {
        wn = -nz;
    }
    vec4 col = ((_of_ex_nl >> 8u) != 0u) ? _of_ex_ov : _of_ex_base;

    _of_gl_Vertex = vec4(world_pos, 1.0);
    _of_gl_MultiTexCoord0 = vec4(_of_ex_uv, 0.0, 1.0);
    _of_gl_MultiTexCoord1 = vec4(_of_ex_lm.x * 16.0, _of_ex_lm.y * 16.0, 0.0, 1.0);
    _of_gl_Color = col;
    _of_gl_Normal = normalize(wn + vec3(0.0, 1e-6, 0.0));
    _of_mc_Entity = vec4(float(of_u.u_stateInts.z), 0.0, 0.0, 1.0);
    _of_mc_midTexCoord = vec4(_of_ex_uv, 0.0, 1.0);
    vec3 up_ref = abs(_of_gl_Normal.y) > 0.9 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 1.0, 0.0);
    _of_at_tangent = vec4(normalize(cross(up_ref, _of_gl_Normal)), 1.0);
    _of_at_midBlock = vec3(0.0);
}
"#,
            );
        }
        StageVertexKind::GpuDroppedBlock => {
            s.push_str(
                r#"
struct _OfDroppedBlockInst {
    vec4 pos_rot;
    uint side_tint_rgba8;
    uint top_tint_rgba8;
    uint meta_packed;
    float scale;
};
struct _OfDroppedBlockUvSet {
    vec4 face_uvs[6];
    vec4 center_pad;
    vec4 half_pad;
};
layout(std430, set = 2, binding = 0) readonly buffer _OfDroppedInstances {
    _OfDroppedBlockInst _of_db_inst[];
};
layout(std430, set = 2, binding = 1) readonly buffer _OfDroppedUvSets {
    _OfDroppedBlockUvSet _of_db_uvs[];
};

const vec3 _OF_DB_CLUSTER[5] = vec3[5](
    vec3(0.0, 0.0, 0.0),
    vec3(0.07211214304, 0.02491743676, -0.01848757267),
    vec3(-0.002575761173, 0.07685644925, 0.1363935024),
    vec3(-0.02669012733, -0.08350791782, 0.06762894988),
    vec3(-0.08549709618, 0.05365375057, 0.0770919621)
);
const vec3 _OF_DB_CORNERS[24] = vec3[24](
    vec3(-1.0,  1.0, -1.0), vec3(-1.0,  1.0,  1.0), vec3( 1.0,  1.0,  1.0), vec3( 1.0,  1.0, -1.0),
    vec3(-1.0, -1.0,  1.0), vec3(-1.0, -1.0, -1.0), vec3( 1.0, -1.0, -1.0), vec3( 1.0, -1.0,  1.0),
    vec3(-1.0,  1.0,  1.0), vec3(-1.0, -1.0,  1.0), vec3( 1.0, -1.0,  1.0), vec3( 1.0,  1.0,  1.0),
    vec3( 1.0,  1.0, -1.0), vec3( 1.0, -1.0, -1.0), vec3(-1.0, -1.0, -1.0), vec3(-1.0,  1.0, -1.0),
    vec3( 1.0,  1.0,  1.0), vec3( 1.0, -1.0,  1.0), vec3( 1.0, -1.0, -1.0), vec3( 1.0,  1.0, -1.0),
    vec3(-1.0,  1.0, -1.0), vec3(-1.0, -1.0, -1.0), vec3(-1.0, -1.0,  1.0), vec3(-1.0,  1.0,  1.0)
);
const vec3 _OF_DB_NORMALS[6] = vec3[6](
    vec3( 0.0,  1.0,  0.0),
    vec3( 0.0, -1.0,  0.0),
    vec3( 0.0,  0.0,  1.0),
    vec3( 0.0,  0.0, -1.0),
    vec3( 1.0,  0.0,  0.0),
    vec3(-1.0,  0.0,  0.0)
);
const uint _OF_DB_TRI[6] = uint[6](0u, 1u, 2u, 0u, 2u, 3u);

void _of_init_vertex_inputs() {
    uint vid = uint(gl_VertexIndex);
    uint iid = uint(gl_InstanceIndex);
    _OfDroppedBlockInst inst = _of_db_inst[iid];
    uint uv_idx = inst.meta_packed & 0xFFFFu;
    float bl = float((inst.meta_packed >> 16u) & 0xFu);
    float sl = float((inst.meta_packed >> 20u) & 0xFu);
    uint cluster_idx = min((inst.meta_packed >> 24u) & 0x7u, 4u);
    _OfDroppedBlockUvSet uv_set = _of_db_uvs[uv_idx];

    uint face = vid / 6u;
    uint q_slot = _OF_DB_TRI[vid % 6u];
    vec3 sign_v = _OF_DB_CORNERS[face * 4u + q_slot];
    vec3 elem_local = uv_set.center_pad.xyz + sign_v * uv_set.half_pad.xyz;
    bool tipped = (inst.meta_packed & 0x80000000u) != 0u;
    bool gpu_anim = (inst.meta_packed & 0x40000000u) != 0u;
    vec3 p_pre = _OF_DB_CLUSTER[cluster_idx] + elem_local * ((tipped || gpu_anim) ? 0.25 : inst.scale);
    vec3 n0 = _OF_DB_NORMALS[face];
    if (tipped) {
        float sx = sin(inst.scale), cx = cos(inst.scale);
        mat2 pitch = mat2(cx, sx, -sx, cx);
        p_pre.yz = pitch * p_pre.yz;
        n0.yz = pitch * n0.yz;
    }

    vec3 base_pos = inst.pos_rot.xyz;
    float rot_y = inst.pos_rot.w;
    if (gpu_anim) {
        float age_t = inst.scale + of_u.u_animParams.x;
        float hover = inst.pos_rot.w;
        float bob = sin(age_t * 0.1 + hover) * 0.1 + 0.1;
        base_pos.y += bob + 0.25;
        rot_y = age_t * 0.05 + hover;
    }
    float sin_y = sin(rot_y);
    float cos_y = cos(rot_y);
    vec3 world_pos = base_pos + vec3(
        p_pre.x * cos_y + p_pre.z * sin_y,
        p_pre.y,
        -p_pre.x * sin_y + p_pre.z * cos_y
    );


    vec3 wn = vec3(
        n0.x * cos_y + n0.z * sin_y,
        n0.y,
        -n0.x * sin_y + n0.z * cos_y
    );

    vec4 rect = uv_set.face_uvs[face];
    float uv_u = (q_slot == 2u || q_slot == 3u) ? rect.z : rect.x;
    float uv_v = (q_slot == 1u || q_slot == 2u) ? rect.w : rect.y;

    uint tint_p = (face == 0u) ? inst.top_tint_rgba8 : inst.side_tint_rgba8;
    vec4 col = vec4(
        float(tint_p & 0xFFu),
        float((tint_p >> 8u) & 0xFFu),
        float((tint_p >> 16u) & 0xFFu),
        float((tint_p >> 24u) & 0xFFu)
    ) * (1.0 / 255.0);

    _of_gl_Vertex = vec4(world_pos, 1.0);
    _of_gl_MultiTexCoord0 = vec4(uv_u, uv_v, 0.0, 1.0);
    _of_gl_MultiTexCoord1 = vec4(bl * 16.0, sl * 16.0, 0.0, 1.0);
    _of_gl_Color = col;
    _of_gl_Normal = normalize(wn + vec3(0.0, 1e-6, 0.0));
    _of_mc_Entity = vec4(float(of_u.u_stateInts.z), 0.0, 0.0, 1.0);
    _of_mc_midTexCoord = vec4(uv_u, uv_v, 0.0, 1.0);
    vec3 up_ref = abs(_of_gl_Normal.y) > 0.9 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 1.0, 0.0);
    _of_at_tangent = vec4(normalize(cross(up_ref, _of_gl_Normal)), 1.0);
    _of_at_midBlock = vec3(0.0);
}
"#,
            );
        }
        StageVertexKind::GpuParticle => {
            s.push_str(
                r#"
layout(std140, set = 2, binding = 0) uniform _OfParticleGlobals {
    vec4 cam_right_t;
    vec4 cam_up_pad;
} _of_pg;
struct _OfParticleInst {
    vec4 prev_pos_scale0;
    vec4 pos_scale1;
    vec4 uv_rect;
    vec4 color0;
    vec4 extra;
};
layout(std430, set = 2, binding = 1) readonly buffer _OfParticles {
    _OfParticleInst _of_p_inst[];
};

void _of_init_vertex_inputs() {
    uint vid = uint(gl_VertexIndex);
    uint iid = uint(gl_InstanceIndex);
    _OfParticleInst inst = _of_p_inst[iid];
    float t = clamp(_of_pg.cam_right_t.w, 0.0, 1.0);
    float mode = inst.extra.y;

    float sx = -1.0;
    float sy = -1.0;
    if (vid == 1u) {
        sx = 1.0;
        sy = -1.0;
    } else if (vid == 2u || vid == 4u) {
        sx = 1.0;
        sy = 1.0;
    } else if (vid == 5u) {
        sx = -1.0;
        sy = 1.0;
    }

    vec4 uv_rect = inst.uv_rect;
    vec3 world_pos = vec3(0.0);
    float alpha = mix(inst.color0.a, inst.extra.x, t);

    if (mode > 1.5) {
        uint frame = uint(((inst.uv_rect.x + t) * 15.0) / max(inst.uv_rect.y, 1.0));
        if (frame > 15u) {
            world_pos = of_u.u_cameraPosition.xyz;
            alpha = 0.0;
        } else {
            float u0 = float(frame % 4u) * 0.25;
            float v0 = float(frame / 4u) * 0.25;
            uv_rect = vec4(u0, v0, u0 + 0.24975, v0 + 0.24975);
            vec3 center = mix(inst.prev_pos_scale0.xyz, inst.pos_scale1.xyz, t);
            float half_sz = mix(inst.prev_pos_scale0.w, inst.pos_scale1.w, t);
            world_pos = center
                + _of_pg.cam_right_t.xyz * (sx * half_sz)
                + _of_pg.cam_up_pad.xyz * (sy * half_sz);
        }
    } else if (mode > 0.5) {
        vec3 p = inst.pos_scale1.xyz;
        world_pos = vec3(p.x + sx * 0.125, p.y + 0.005, p.z - sy * 0.125);
    } else {
        vec3 center = mix(inst.prev_pos_scale0.xyz, inst.pos_scale1.xyz, t);
        float half_sz = mix(inst.prev_pos_scale0.w, inst.pos_scale1.w, t);
        world_pos = center
            + _of_pg.cam_right_t.xyz * (sx * half_sz)
            + _of_pg.cam_up_pad.xyz * (sy * half_sz);
    }

    float uv_u = (sx > 0.0) ? uv_rect.z : uv_rect.x;
    float uv_v = (sy > 0.0) ? uv_rect.y : uv_rect.w;

    _of_gl_Vertex = vec4(world_pos, 1.0);
    _of_gl_MultiTexCoord0 = vec4(uv_u, uv_v, 0.0, 1.0);
    _of_gl_MultiTexCoord1 = vec4(240.0, 240.0, 0.0, 1.0);
    _of_gl_Color = vec4(inst.color0.rgb, alpha);
    _of_gl_Normal = vec3(0.0, 1.0, 0.0);
    _of_mc_Entity = vec4(0.0);
    _of_mc_midTexCoord = vec4(uv_u, uv_v, 0.0, 1.0);
    _of_at_tangent = vec4(1.0, 0.0, 0.0, 1.0);
    _of_at_midBlock = vec3(0.0);
}
"#,
            );
        }
    }
    s
}

fn strip_block_comments_preserve_newlines(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let mut in_block = false;
    while i < bytes.len() {
        if in_block {
            if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                in_block = false;
                i += 2;
                out.push(' ');
            } else {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            in_block = true;
            i += 2;
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

fn collect_varyings(
    src: &str,
    is_vertex: bool,
    varyings: &mut BTreeMap<String, VaryingDecl>,
) -> HashSet<String> {
    let mut stage_names = HashSet::new();
    let mut brace_depth = 0i32;
    for raw_line in src.lines() {
        let trimmed = raw_line.trim();
        let at_top = brace_depth == 0;
        for ch in trimmed.chars() {
            if ch == '{' {
                brace_depth += 1;
            } else if ch == '}' {
                brace_depth -= 1;
            }
        }
        if !at_top
            || trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with("layout")
            || trimmed.contains('(')
            || !trimmed.ends_with(';')
        {
            continue;
        }
        if let Some((interp, ty, names)) = parse_varying_decl_line(trimmed, is_vertex) {
            for (name, arr) in names {
                stage_names.insert(name.clone());
                varyings.entry(name.clone()).or_insert_with(|| VaryingDecl {
                    interp: interp.clone(),
                    ty: ty.clone(),
                    name,
                    array_suffix: arr,
                    location: 0,
                });
            }
        }
    }
    stage_names
}

fn parse_varying_decl_line(
    trimmed: &str,
    is_vertex: bool,
) -> Option<(String, String, Vec<(String, String)>)> {
    let body = trimmed.trim_end_matches(';').trim();
    let mut toks: Vec<&str> = body.split_whitespace().collect();
    if toks.len() < 3 {
        return None;
    }
    let mut interp = String::new();
    let mut idx = 0usize;
    while idx < toks.len()
        && matches!(
            toks[idx],
            "flat" | "noperspective" | "smooth" | "centroid" | "lowp" | "mediump" | "highp"
        )
    {
        if matches!(toks[idx], "flat" | "noperspective" | "smooth") {
            interp = toks[idx].to_string();
        }
        idx += 1;
    }
    if idx + 2 >= toks.len() {
        return None;
    }
    let qual = toks[idx];
    let is_varying = qual == "varying" || (is_vertex && qual == "out") || (!is_vertex && qual == "in");
    if !is_varying {
        return None;
    }
    idx += 1;
    while idx < toks.len() && matches!(toks[idx], "lowp" | "mediump" | "highp") {
        idx += 1;
    }
    if idx + 1 >= toks.len() {
        return None;
    }
    let ty = toks[idx].to_string();
    if !is_glsl_value_type(&ty) {
        return None;
    }
    let rest = toks.drain(idx + 1..).collect::<Vec<_>>().join(" ");
    let mut names = Vec::new();
    for part in rest.split(',') {
        let p = part.split('=').next().unwrap_or("").trim();
        if p.is_empty() {
            continue;
        }
        if let Some(br) = p.find('[') {
            let n = p[..br].trim();
            let arr = p[br..].trim();
            if is_ident(n) {
                names.push((n.to_string(), arr.to_string()));
            }
        } else if is_ident(p) {
            names.push((p.to_string(), String::new()));
        }
    }
    if names.is_empty() {
        None
    } else {
        Some((interp, ty, names))
    }
}

fn is_glsl_value_type(ty: &str) -> bool {
    matches!(
        ty,
        "float"
            | "int"
            | "uint"
            | "bool"
            | "vec2"
            | "vec3"
            | "vec4"
            | "ivec2"
            | "ivec3"
            | "ivec4"
            | "uvec2"
            | "uvec3"
            | "uvec4"
            | "bvec2"
            | "bvec3"
            | "bvec4"
            | "mat2"
            | "mat3"
            | "mat4"
    )
}

fn type_location_slots(ty: &str, arr: &str) -> u32 {
    let base = match ty {
        "mat2" => 2,
        "mat3" => 3,
        "mat4" => 4,
        _ => 1,
    };
    let count = arr
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim()
        .parse::<u32>()
        .unwrap_or(1)
        .max(1);
    base * count
}

fn is_ident(s: &str) -> bool {
    let mut b = s.bytes();
    let Some(first) = b.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == b'_')
        && b.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

/// Returns `true` if the active (post-`#ifdef`) fragment shader declares explicit `out` targets
/// rather than legacy `gl_FragColor`/`gl_FragData[N]`.
pub(super) fn fsh_has_explicit_layout_out(pp_fsh: &str) -> bool {
    let clean = super::preprocess::evaluate_pp_conditionals_and_redefines(pp_fsh, &[]);
    has_explicit_layout_out(&clean)
}

/// Returns `true` if the preprocessed vertex shader appears to sample any texture/image buffer
/// (used to narrow Vulkan subpass dependencies to `FRAGMENT_SHADER` when vertex stages never
/// sample render targets, allowing GPU vertex work to overlap with upstream fragment drain).
pub(super) fn vsh_samples_textures(pp_vsh: &str) -> bool {
    let stripped = strip_block_comments_preserve_newlines(pp_vsh);
    let clean = super::preprocess::evaluate_pp_conditionals_and_redefines(&stripped, &[]);
    for line in clean.lines() {
        let code = line.split("//").next().unwrap_or("");
        if code.contains("texture(")
            || code.contains("texture2D(")
            || code.contains("textureLod(")
            || code.contains("texture2DLod(")
            || code.contains("texelFetch(")
            || code.contains("shadow2D")
        {
            return true;
        }
    }
    false
}

/// Checks whether `cond` inside `if (<cond>) discard;` is a pure alpha-test discard (e.g.
/// `color.a <= 0.00001`, `albedo.a < 0.1`, `col.a < alphaTestRef`), which is provably dead on
/// `RenderLayer::Solid` opaque geometry where every texel has `alpha == 1.0`.
fn is_pure_alpha_test_cond(cond: &str) -> bool {
    let c = cond.trim();
    if c.is_empty() || c.contains("&&") || c.contains("||") || c.contains("dither") {
        return false;
    }
    let Some((lhs, rhs)) = c.split_once("<=").or_else(|| c.split_once('<')) else {
        return false;
    };
    let lhs = lhs.trim().trim_start_matches('(').trim_end_matches(')').trim();
    let rhs = rhs.trim().trim_start_matches('(').trim_end_matches(')').trim();
    let is_alpha_lhs = lhs.ends_with(".a") || lhs.ends_with(".w");
    if !is_alpha_lhs || rhs.is_empty() {
        return false;
    }
    // RHS must be a numeric literal <= 0.99 or `alphaTestRef` (so alpha == 1.0 can never trigger).
    if rhs == "alphaTestRef" {
        return true;
    }
    if let Ok(v) = rhs.trim_end_matches(['f', 'F']).parse::<f32>() {
        return v < 0.99;
    }
    false
}

/// Evaluates `if (mat < N)` / `if (mat == N)` / `if (entityId > 0)` scope guards while scanning
/// a preprocessed fragment shader line-by-line, returning a zero-discard variant ONLY when EVERY
/// active `discard` statement is provably unreachable on opaque solid terrain!
fn try_strip_dead_solid_discards(
    active_fsh: &str,
    block_id_table: Option<&[i32; 32]>,
    assume_entity_id_zero: bool,
) -> Option<String> {
    if !active_fsh.contains("discard") {
        return None;
    }
    #[derive(Clone, Copy, Debug)]
    enum ScopeGuard {
        Other,
        MatRange(i32, i32), // inclusive lo, exclusive hi
        EntityNonZero,
    }
    fn parse_guard_cond(cond: &str) -> ScopeGuard {
        let c = cond.trim();
        let lead = c.split("&&").next().unwrap_or(c).trim();
        if lead == "entityId > 0" || lead == "entityId != 0" || lead == "entityId >= 1" {
            return ScopeGuard::EntityNonZero;
        }
        if let Some(rest) = lead.strip_prefix("currentRenderedItemId") {
            let r = rest.trim();
            if r == "> 0"
                || r == "!= 0"
                || r == ">= 1"
                || r.strip_prefix("==")
                    .and_then(|s| s.trim().parse::<i32>().ok())
                    .is_some_and(|n| n > 0)
            {
                return ScopeGuard::EntityNonZero;
            }
        }
        if let Some(rest) = c.strip_prefix("mat") {
            let r = rest.trim();
            if let Some(num) = r.strip_prefix("<=").and_then(|s| s.trim().parse::<i32>().ok()) {
                return ScopeGuard::MatRange(i32::MIN, num.saturating_add(1));
            }
            if let Some(num) = r.strip_prefix('<').and_then(|s| s.trim().parse::<i32>().ok()) {
                return ScopeGuard::MatRange(i32::MIN, num);
            }
            if let Some(num) = r.strip_prefix("==").and_then(|s| s.trim().parse::<i32>().ok()) {
                return ScopeGuard::MatRange(num, num.saturating_add(1));
            }
            if let Some(num) = r.strip_prefix(">=").and_then(|s| s.trim().parse::<i32>().ok()) {
                return ScopeGuard::MatRange(num, i32::MAX);
            }
            if let Some(num) = r.strip_prefix('>').and_then(|s| s.trim().parse::<i32>().ok()) {
                return ScopeGuard::MatRange(num.saturating_add(1), i32::MAX);
            }
        }
        ScopeGuard::Other
    }
    fn extract_if_cond(s: &str) -> Option<&str> {
        let trimmed = s.trim_start();
        let after_if = trimmed
            .strip_prefix("else")
            .map(str::trim_start)
            .unwrap_or(trimmed)
            .strip_prefix("if")?;
        let r = after_if.trim_start();
        if !r.starts_with('(') {
            return None;
        }
        let close = find_matching_paren(r.as_bytes(), 0)?;
        Some(&r[1..close])
    }
    fn scope_is_provably_dead(
        stack: &[(ScopeGuard, i32)],
        block_id_table: Option<&[i32; 32]>,
        assume_entity_id_zero: bool,
    ) -> bool {
        let mut lo = i32::MIN;
        let mut hi = i32::MAX;
        let mut has_mat_bound = false;
        for &(g, _) in stack {
            match g {
                ScopeGuard::EntityNonZero if assume_entity_id_zero => return true,
                ScopeGuard::MatRange(a, b) => {
                    lo = lo.max(a);
                    hi = hi.min(b);
                    has_mat_bound = true;
                }
                _ => {}
            }
        }
        if has_mat_bound && let Some(tbl) = block_id_table {
            if lo >= hi {
                return true;
            }
            if !tbl.iter().any(|&id| id >= lo && id < hi) {
                return true;
            }
        }
        false
    }

    let mut out = String::with_capacity(active_fsh.len() + 64);
    let mut scope_stack: Vec<(ScopeGuard, i32)> = Vec::new();
    let mut brace_depth = 0i32;
    let mut last_closed_guard: Option<(i32, ScopeGuard)> = None;
    let mut pending_single_stmt_guard: Option<ScopeGuard> = None;
    let mut stripped_any = false;

    for raw_line in active_fsh.lines() {
        let (code, comment) = match raw_line.find("//") {
            Some(pos) => (&raw_line[..pos], &raw_line[pos..]),
            None => (raw_line, ""),
        };
        let mut trimmed = code.trim();

        // Process any leading closing braces (`} else {`, `} else if (...) {`, `}`) BEFORE
        // parsing `else`/`if` guards so same-line `} else {` gets the inverted sibling guard!
        let mut leading_closes = 0usize;
        while let Some(rest) = trimmed.strip_prefix('}') {
            if let Some((g, d)) = scope_stack.last().copied()
                && d == brace_depth
            {
                scope_stack.pop();
                last_closed_guard = Some((brace_depth - 1, g));
            }
            brace_depth -= 1;
            leading_closes += 1;
            trimmed = rest.trim_start();
        }

        // Track brace-delimited `if (...) { ... } else { ... }` guards
        let mut line_guard_pushed = false;
        if let Some(cond) = extract_if_cond(trimmed) {
            let g = parse_guard_cond(cond);
            if trimmed.contains('{') || !trimmed.contains("discard") {
                pending_single_stmt_guard = Some(g);
            }
        } else if trimmed.starts_with("else") && !trimmed.contains("if") {
            if let Some((d, prev_g)) = last_closed_guard
                && d == brace_depth
            {
                let inv = match prev_g {
                    ScopeGuard::MatRange(i32::MIN, hi) => ScopeGuard::MatRange(hi, i32::MAX),
                    ScopeGuard::MatRange(lo, i32::MAX) => ScopeGuard::MatRange(i32::MIN, lo),
                    _ => ScopeGuard::Other,
                };
                pending_single_stmt_guard = Some(inv);
            }
        }

        // Check for `discard` token in active code
        let has_discard = {
            let bytes = code.as_bytes();
            let mut found = false;
            let mut i = 0usize;
            while i + 7 <= bytes.len() {
                if &bytes[i..i + 7] == b"discard" {
                    let prev_ok = i == 0
                        || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                    let next_ok = i + 7 == bytes.len()
                        || !(bytes[i + 7].is_ascii_alphanumeric() || bytes[i + 7] == b'_');
                    if prev_ok && next_ok {
                        found = true;
                        break;
                    }
                }
                i += 1;
            }
            found
        };

        let mut emitted_line = raw_line.to_string();
        if has_discard {
            let dead_by_scope =
                scope_is_provably_dead(&scope_stack, block_id_table, assume_entity_id_zero);
            let dead_by_inline_if = extract_if_cond(trimmed).is_some_and(|c| {
                is_pure_alpha_test_cond(c)
                    || (assume_entity_id_zero
                        && matches!(parse_guard_cond(c), ScopeGuard::EntityNonZero))
            });
            if !dead_by_scope && !dead_by_inline_if {
                return None;
            }
            // Replace `discard` with empty statement `;` preserving braces/formatting!
            emitted_line = format!("{}{}", code.replace("discard;", ";").replace("discard", ""), comment);
            stripped_any = true;
        }

        // Update remaining brace depth and scope stack (skipping already-processed leading `}`)
        let mut skipped_closes = 0usize;
        for ch in code.chars() {
            if ch == '{' {
                brace_depth += 1;
                let g = pending_single_stmt_guard.take().unwrap_or(ScopeGuard::Other);
                scope_stack.push((g, brace_depth));
                line_guard_pushed = true;
            } else if ch == '}' {
                if skipped_closes < leading_closes {
                    skipped_closes += 1;
                    continue;
                }
                if let Some((g, d)) = scope_stack.last().copied()
                    && d == brace_depth
                {
                    scope_stack.pop();
                    last_closed_guard = Some((brace_depth - 1, g));
                }
                brace_depth -= 1;
            }
        }
        if !line_guard_pushed && trimmed.ends_with(';') && !trimmed.starts_with("if") && !trimmed.starts_with("else") {
            pending_single_stmt_guard = None;
        }
        out.push_str(&emitted_line);
        out.push('\n');
    }

    if stripped_any { Some(out) } else { None }
}

/// Synthesizes a zero-discard Early-Z `gbuffers_terrain_solid` fragment shader from
/// `gbuffers_terrain` when a pack does not ship an explicit `gbuffers_terrain_solid` stage
/// and every active `discard` in `gbuffers_terrain.fsh` is provably unreachable on opaque
/// `RenderLayer::Solid` geometry (restoring full HW Early-Z on Complementary, BSL, Sildur's, etc.).
pub(super) fn synthesize_solid_no_discard_fsh(
    pp_fsh: &str,
    block_id_table: &[i32; 32],
    config: &BufferConfig,
) -> Option<String> {
    let f_raw = strip_block_comments_preserve_newlines(pp_fsh);
    let preamble_fs = build_shared_preamble(ShaderProgramId::GbuffersTerrain, config, false);
    let f_preamble_macros = collect_defined_macro_names(&preamble_fs);
    let f_macro_refs: Vec<&str> = f_preamble_macros.iter().map(String::as_str).collect();
    let f_clean = super::preprocess::evaluate_pp_conditionals_and_redefines(&f_raw, &f_macro_refs);
    try_strip_dead_solid_discards(&f_clean, Some(block_id_table), true)
}

/// Synthesizes a zero-discard Early-Z solid-terrain fragment shader from `shadow.fsh` for
/// colored-shadow packs (`uses_shadowcolor == true`) when every active `discard` in `shadow.fsh`
/// is provably unreachable on opaque solid terrain (`entityId == 0`, `alpha == 1.0`).
fn synthesize_shadow_terrain_no_discard_fsh(
    pp_fsh: &str,
    config: &BufferConfig,
) -> Option<String> {
    let f_raw = strip_block_comments_preserve_newlines(pp_fsh);
    let preamble_fs = build_shared_preamble(ShaderProgramId::Shadow, config, false);
    let f_preamble_macros = collect_defined_macro_names(&preamble_fs);
    let f_macro_refs: Vec<&str> = f_preamble_macros.iter().map(String::as_str).collect();
    let f_clean = super::preprocess::evaluate_pp_conditionals_and_redefines(&f_raw, &f_macro_refs);
    try_strip_dead_solid_discards(&f_clean, None, true)
}

fn has_explicit_layout_out(fsh: &str) -> bool {
    let mut brace_depth = 0i32;
    for l in fsh.lines() {
        let t = l.trim();
        let at_top = brace_depth == 0;
        for ch in t.chars() {
            if ch == '{' {
                brace_depth += 1;
            } else if ch == '}' {
                brace_depth -= 1;
            }
        }
        if !at_top || !t.ends_with(';') {
            continue;
        }
        if t.starts_with("layout") && t.contains("location") && t.contains(" out ") {
            return true;
        }
        if !t.contains('(') && is_bare_frag_out_decl(t) {
            return true;
        }
    }
    false
}

fn is_bare_frag_out_decl(trimmed: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix("out ") else {
        return false;
    };
    let mut toks = rest.trim_end_matches(';').split_whitespace();
    let mut ty = toks.next().unwrap_or("");
    while matches!(ty, "highp" | "mediump" | "lowp") {
        ty = toks.next().unwrap_or("");
    }
    is_glsl_value_type(ty) && toks.next().is_some()
}

fn find_max_frag_data_index(fsh: &str) -> usize {
    let mut max_idx = 0usize;
    let mut cur = fsh;
    while let Some(pos) = cur.find("gl_FragData[") {
        let rest = &cur[pos + "gl_FragData[".len()..];
        if let Some(end) = rest.find(']')
            && let Ok(n) = rest[..end].trim().parse::<usize>()
        {
            max_idx = max_idx.max(n.min(7));
        }
        cur = rest;
    }
    max_idx
}

fn parse_interface_block_header(trimmed: &str, is_vertex: bool) -> Option<String> {
    if trimmed.starts_with("layout") || trimmed.contains('(') || trimmed.ends_with(';') {
        return None;
    }
    let qual = if is_vertex { "out " } else { "in " };
    let rest = trimmed.strip_prefix(qual)?;
    let block_name = rest.split(['{', ' ', '\t']).next()?.trim();
    if is_ident(block_name) && !is_glsl_value_type(block_name) {
        Some(block_name.to_string())
    } else {
        None
    }
}

fn collect_interface_blocks(
    src: &str,
    is_vertex: bool,
    blocks: &mut BTreeMap<String, u32>,
    next_loc: &mut u32,
) {
    let lines: Vec<&str> = src.lines().collect();
    let mut brace_depth = 0i32;
    let mut idx = 0usize;
    while idx < lines.len() {
        let trimmed = lines[idx].trim();
        let at_top = brace_depth == 0;
        if at_top && let Some(bname) = parse_interface_block_header(trimmed, is_vertex) {
            let has_brace = trimmed.contains('{')
                || lines
                    .get(idx + 1)
                    .is_some_and(|nl| nl.trim().starts_with('{'));
            if has_brace {
                // Count member location slots until matching `}`
                let mut slots = 0u32;
                let mut k = idx;
                let mut bd = 0i32;
                let mut entered = false;
                while k < lines.len() {
                    let lt = lines[k].trim();
                    for ch in lt.chars() {
                        if ch == '{' {
                            bd += 1;
                            entered = true;
                        } else if ch == '}' {
                            bd -= 1;
                        }
                    }
                    if entered && bd >= 1 && lt.ends_with(';') {
                        let toks: Vec<&str> = lt.trim_end_matches(';').split_whitespace().collect();
                        for &t in &toks {
                            if is_glsl_value_type(t) {
                                slots += type_location_slots(t, "");
                                break;
                            }
                        }
                    }
                    if entered && bd == 0 {
                        break;
                    }
                    k += 1;
                }
                blocks.entry(bname).or_insert_with(|| {
                    let loc = *next_loc;
                    *next_loc += slots.max(1);
                    loc
                });
            }
        }
        for ch in trimmed.chars() {
            if ch == '{' {
                brace_depth += 1;
            } else if ch == '}' {
                brace_depth -= 1;
            }
        }
        idx += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn rewrite_stage_body(
    src: &str,
    stage: ShaderProgramId,
    is_vertex: bool,
    varyings: &BTreeMap<String, VaryingDecl>,
    iface_blocks: &BTreeMap<String, u32>,
    _stage_varyings: &HashSet<String>,
    frag_out_count: usize,
    has_explicit_frag_outs: bool,
    uses_fog_frag: bool,
    uses_legacy_color: bool,
    uses_legacy_tc0: bool,
    shadow_hw_filtering: bool,
    stage_custom_mask: u16,
    non_mip_colortex_mask: u16,
) -> (String, usize) {
    let mut filtered = String::with_capacity(src.len() + 256);
    let mut brace_depth = 0i32;
    let mut next_bare_frag_out_loc = 0u32;
    let mut shadow_compare_samplers: HashSet<String> = HashSet::new();

    for raw_line in src.lines() {
        let trimmed = raw_line.trim();
        let at_top = brace_depth == 0;
        for ch in trimmed.chars() {
            if ch == '{' {
                brace_depth += 1;
            } else if ch == '}' {
                brace_depth -= 1;
            }
        }
        if trimmed.starts_with("#version") || trimmed.starts_with("#extension") {
            continue;
        }
        if at_top
            && !iface_blocks.is_empty()
            && let Some(bname) = parse_interface_block_header(trimmed, is_vertex)
            && let Some(&bloc) = iface_blocks.get(&bname)
        {
            filtered.push_str(&format!("layout(location = {bloc}) {raw_line}\n"));
            continue;
        }
        let is_layout_in_attr =
            is_vertex && trimmed.starts_with("layout") && trimmed.contains(" in ");
        if at_top && trimmed.ends_with(';') && (!trimmed.contains('(') || is_layout_in_attr) {
            // Auto-assign `layout(location = N)` to bare GLSL 330/400 fragment `out vec4 ...;`
            if !is_vertex && !trimmed.starts_with("layout") && is_bare_frag_out_decl(trimmed) {
                filtered.push_str(&format!("layout(location = {next_bare_frag_out_loc}) {trimmed}\n"));
                next_bare_frag_out_loc += 1;
                continue;
            }
            // Strip user `uniform ...;` declarations for known OptiFine/Iris uniforms & samplers
            // (already injected into `OptifineUniforms` UBO / Set 1 bindings).
            if trimmed.starts_with("uniform ") {
                // Track modern GLSL 330/450 `uniform sampler2DShadow shadowtex0/shadowtex1/shadow/watershadow;`
                // so `texture(shadowtex0, vec3)` compiles cleanly to hardware PCF `sampler2DShadow`!
                if let Some(after_u) = trimmed.strip_prefix("uniform ") {
                    let parts: Vec<&str> = after_u
                        .trim_end_matches(';')
                        .split_whitespace()
                        .filter(|p| !matches!(*p, "lowp" | "mediump" | "highp"))
                        .collect();
                    if parts.len() >= 2 && parts[0] == "sampler2DShadow" {
                        for name_part in parts[1..].join(" ").split(',') {
                            let ident = name_part.trim();
                            if matches!(ident, "shadowtex0" | "shadowtex1" | "shadow" | "watershadow")
                            {
                                shadow_compare_samplers.insert(ident.to_string());
                            }
                        }
                    }
                }
                if is_builtin_optifine_uniform_decl(trimmed) {
                    continue;
                }
                // Unknown custom scalar uniform without binding -> declare as default-zero const/global
                if let Some(fallback_decl) = convert_unknown_uniform_to_global(trimmed) {
                    filtered.push_str(&fallback_decl);
                    filtered.push('\n');
                    continue;
                }
            }
            // Strip `attribute` / VS `in` (or `layout(...) in`) declarations for known OptiFine/Iris
            // attributes (`mc_Entity`, `mc_midTexCoord`, `at_tangent`, `at_midBlock`, `vaPosition`, etc.)
            if trimmed.starts_with("attribute ")
                || (is_vertex
                    && (trimmed.starts_with("in ")
                        || (trimmed.starts_with("layout") && trimmed.contains(" in "))))
            {
                if is_builtin_optifine_attribute_decl(trimmed) {
                    continue;
                }
            }
            // Strip `varying` / top-level VS `out` / FS `in` declarations already emitted with locations
            if !trimmed.starts_with("layout")
                && let Some((_, _, names)) = parse_varying_decl_line(trimmed, is_vertex)
                && names.iter().all(|(n, _)| varyings.contains_key(n))
            {
                continue;
            }
        }
        filtered.push_str(raw_line);
        filtered.push('\n');
    }

    // Lower user-defined functions with `sampler2D` / `sampler2DShadow` parameters into Vulkan
    // GLSL 450 separate `(texture2D, sampler / samplerShadow)` parameter pairs before token/scope
    // rewrites (required by BSL, Complementary, Sildur's, SEUS, Chocapic, Solas, Photon!).
    let lowered_samplers = lower_sampler_function_params(&filtered, stage_custom_mask);

    // Protect struct fields, `.member` accesses, file-scope globals, function parameters, and local
    // variables that shadow OptiFine uniform/sampler macro names (e.g. `struct S { vec3 texture; float shadow; };`,
    // `vec3 shadow = vec3(1.0);`, `vec3 sky(float rainStrength)`, `float near = ...;`) BEFORE token rewrites!
    let sanitized = sanitize_shadowed_uniform_names(&lowered_samplers);

    // Contract exact GLSL left-associative `mat4 * mat4` uniform matrix products (`64` FMAs/vert!)
    // into precomputed CPU UBO matrices / direct player-relative subtraction (100% mathematically
    // identical across Complementary, BSL, Sildur's, SEUS, Photon, Bliss, and MakeUp!).
    let contracted = contract_known_uniform_mat_products(&sanitized, stage, is_vertex);

    // Rewrite tokens safely (word-boundary aware so substrings inside identifiers are untouched!).
    let rewritten = rewrite_glsl_tokens(
        &contracted,
        is_vertex,
        frag_out_count,
        has_explicit_frag_outs,
        uses_fog_frag,
        uses_legacy_color,
        uses_legacy_tc0,
        shadow_hw_filtering,
        &shadow_compare_samplers,
        non_mip_colortex_mask,
    );
    // Because `targets.rs` zero-copy aliases `shadowtex1` to `shadowtex0.view`, collapse
    // `_of_t_shadowtex1` onto `_of_t_shadowtex0` whenever BOTH bindings share the same Naga
    // image class (both compare-only or both sampled-only). This lets the GPU SPIR-V compiler
    // CSE identical `shadowtex0`/`shadowtex1` fetches and fold `shadow1 * 0.9999 > shadow0`
    // branches without violating Naga's single-class-per-binding rule (e.g. `composite1` mixes
    // `texelFetch(shadowtex0, ...)` with `shadow2D(shadowtex1, ...)` and keeps them separate).
    let rewritten = alias_shadowtex1_to_shadowtex0_if_compatible(&rewritten);
    // Hoist non-`const` top-level global initializers (e.g. `vec3 sunVec = GetSunVector();`,
    // `float tAlin = ... ? ... : ...;`, `ivec2 texelCoord = ivec2(gl_FragCoord.xy);`) into
    // in-place `_of_ginit_K()` functions called from `main()` right after `_of_init_vertex_inputs()`.
    // This guarantees:
    //  1) exact macro scope at each declaration site (e.g. before `#define nightVision ...`),
    //  2) vertex inputs/varyings are initialized before globals read them, and
    //  3) `naga::front::glsl` never leaks `LocalVariable` handles during global init validation!
    let (hoisted, ginit_count) = hoist_non_const_global_initializers(&rewritten);
    // Rename `void main()` -> `void _of_user_main()`
    let final_src = rename_main_function(&hoisted);
    (final_src, ginit_count)
}

/// Contracts exact left-associative GLSL `mat4 * mat4` products of constant frame matrices
/// (`shadowModelViewInverse * shadowProjectionInverse * ftransform()`, `shadowProjection * shadowModelView`,
/// `gbufferModelViewInverse * gl_ModelViewMatrix * vec`, `gl_ProjectionMatrix * gbufferModelView`,
/// `gbufferProjection * gbufferModelView`) into precomputed CPU matrices or exact camera-relative
/// subtraction (`3` SUBs instead of `96` FMAs per vertex!).
fn contract_known_uniform_mat_products(
    src: &str,
    stage: ShaderProgramId,
    is_vertex: bool,
) -> String {
    let is_shadow = stage == ShaderProgramId::Shadow;
    let is_world_gbuf = !is_shadow && !stage.is_fullscreen();
    if !src.contains("shadowProjection")
        && !src.contains("gbufferModelView")
        && !src.contains("shadowModelViewInverse")
    {
        return src.to_string();
    }
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 64);
    let mut i = 0usize;

    #[inline]
    fn skip_ws(bytes: &[u8], mut p: usize) -> usize {
        while p < bytes.len() && matches!(bytes[p], b' ' | b'\t' | b'\r' | b'\n') {
            p += 1;
        }
        p
    }
    #[inline]
    fn read_ident(src: &str, p: usize) -> Option<(&str, usize)> {
        let bytes = src.as_bytes();
        if p >= bytes.len() || !(bytes[p].is_ascii_alphabetic() || bytes[p] == b'_') {
            return None;
        }
        let mut e = p + 1;
        while e < bytes.len() && (bytes[e].is_ascii_alphanumeric() || bytes[e] == b'_') {
            e += 1;
        }
        Some((&src[p..e], e))
    }
    #[inline]
    fn prev_non_ws(bytes: &[u8], mut p: usize) -> Option<u8> {
        while p > 0 {
            p -= 1;
            if !matches!(bytes[p], b' ' | b'\t' | b'\r' | b'\n') {
                return Some(bytes[p]);
            }
        }
        None
    }

    while i < len {
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            let start = i;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            out.push_str(&src[start..i]);
            continue;
        }
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            let Some((id1, p1)) = read_ident(src, i) else {
                out.push(bytes[i] as char);
                i += 1;
                continue;
            };
            // Only contract when `id1` is NOT preceded by `*`, `/`, or `.` so GLSL left-associativity
            // guarantees `(id1 * id2)` is the exact parenthesized AST product!
            let left_ok = !matches!(prev_non_ws(bytes, start), Some(b'*' | b'/' | b'.'));
            if left_ok {
                let s1 = skip_ws(bytes, p1);
                if s1 < len && bytes[s1] == b'*' && bytes.get(s1 + 1) != Some(&b'=') {
                    let s2 = skip_ws(bytes, s1 + 1);
                    if let Some((id2, p2)) = read_ident(src, s2) {
                        // 1) Shadow: `shadowModelViewInverse * shadowProjectionInverse * ftransform()`
                        //    -> exact `vec4(_of_gl_Vertex.xyz - of_u.u_cameraPosition.xyz, 1.0)`!
                        if is_vertex
                            && is_shadow
                            && id1 == "shadowModelViewInverse"
                            && id2 == "shadowProjectionInverse"
                        {
                            let s3 = skip_ws(bytes, p2);
                            if s3 < len && bytes[s3] == b'*' && bytes.get(s3 + 1) != Some(&b'=') {
                                let s4 = skip_ws(bytes, s3 + 1);
                                if let Some((id3, p3)) = read_ident(src, s4)
                                    && id3 == "ftransform"
                                {
                                    let s5 = skip_ws(bytes, p3);
                                    if s5 < len && bytes[s5] == b'(' {
                                        let s6 = skip_ws(bytes, s5 + 1);
                                        if s6 < len && bytes[s6] == b')' {
                                            let s7 = skip_ws(bytes, s6 + 1);
                                            if !matches!(bytes.get(s7), Some(b'.' | b'[')) {
                                                out.push_str(
                                                    "vec4(_of_gl_Vertex.xyz - of_u.u_cameraPosition.xyz, 1.0)",
                                                );
                                                i = s6 + 1;
                                                continue;
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // 2) World G-buffers: `gbufferModelViewInverse * gl_ModelViewMatrix * <vec_ident>`
                        //    Since `gl_ModelViewMatrix == gbufferModelView * T(-cameraPosition)`,
                        //    the exact product is `T(-cameraPosition) * v`!
                        if is_vertex
                            && is_world_gbuf
                            && id1 == "gbufferModelViewInverse"
                            && (id2 == "gl_ModelViewMatrix" || id2 == "modelViewMatrix")
                        {
                            let s3 = skip_ws(bytes, p2);
                            if s3 < len && bytes[s3] == b'*' && bytes.get(s3 + 1) != Some(&b'=') {
                                let s4 = skip_ws(bytes, s3 + 1);
                                if let Some((id3, p3)) = read_ident(src, s4) {
                                    let s5 = skip_ws(bytes, p3);
                                    if !matches!(bytes.get(s5), Some(b'(' | b'.' | b'[')) {
                                        if id3 == "gl_Vertex" {
                                            out.push_str(
                                                "vec4(_of_gl_Vertex.xyz - of_u.u_cameraPosition.xyz, 1.0)",
                                            );
                                        } else {
                                            out.push_str("vec4((");
                                            out.push_str(id3);
                                            out.push_str(").xyz - of_u.u_cameraPosition.xyz * (");
                                            out.push_str(id3);
                                            out.push_str(").w, (");
                                            out.push_str(id3);
                                            out.push_str(").w)");
                                        }
                                        i = p3;
                                        continue;
                                    }
                                }
                            }
                        }

                        // 3) `shadowProjection * shadowModelView` -> `of_u.u_shadowViewProj`
                        if id1 == "shadowProjection" && id2 == "shadowModelView" {
                            let s3 = skip_ws(bytes, p2);
                            if !matches!(bytes.get(s3), Some(b'.' | b'[')) {
                                out.push_str("of_u.u_shadowViewProj");
                                i = p2;
                                continue;
                            }
                        }

                        // 4) `gbufferProjection * gbufferModelView` or (on world G-buffers)
                        //    `gl_ProjectionMatrix * gbufferModelView` -> `of_u.u_gbufferViewProj`
                        if id2 == "gbufferModelView"
                            && (id1 == "gbufferProjection"
                                || (is_world_gbuf
                                    && (id1 == "gl_ProjectionMatrix"
                                        || id1 == "projectionMatrix")))
                        {
                            let s3 = skip_ws(bytes, p2);
                            if !matches!(bytes.get(s3), Some(b'.' | b'[')) {
                                out.push_str("of_u.u_gbufferViewProj");
                                i = p2;
                                continue;
                            }
                        }
                    }
                }
            }
            out.push_str(id1);
            i = p1;
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn collect_ident_usage_and_mutations(
    src: &str,
) -> (HashSet<String>, std::collections::HashMap<String, usize>, HashSet<String>) {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out_param_fns: HashSet<String> = HashSet::new();

    // Pass 1: collect all user function names whose parameter list contains `out` or `inout`.
    let mut i = 0usize;
    while i < len {
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &src[start..i];
            let mut ws = i;
            while ws < len && matches!(bytes[ws], b' ' | b'\t' | b'\r' | b'\n') {
                ws += 1;
            }
            if ws < len
                && bytes[ws] == b'('
                && let Some(close_p) = find_matching_paren(bytes, ws)
            {
                let mut after = close_p + 1;
                while after < len && matches!(bytes[after], b' ' | b'\t' | b'\r' | b'\n') {
                    after += 1;
                }
                if after < len && matches!(bytes[after], b'{' | b';') {
                    let params = &src[ws + 1..close_p];
                    let has_out = params.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| w == "out" || w == "inout");
                    if has_out && !matches!(ident, "if" | "for" | "while" | "switch" | "return") {
                        out_param_fns.insert(ident.to_string());
                    }
                }
            }
            continue;
        }
        i += 1;
    }

    // Pass 2: count identifier occurrences, assignments (`=` / compound / `++` / `--`), and calls to `out_param_fns`.
    let mut assign_count: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut occ_count: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut mutated: HashSet<String> = HashSet::new();
    let mut defined_macros: HashSet<String> = HashSet::new();

    i = 0;
    let mut at_line_start = true;
    while i < len {
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            at_line_start = true;
            continue;
        }
        if at_line_start && bytes[i] == b'#' {
            let pp_start = i;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            let line = src[pp_start..i].trim();
            if let Some(rest) = line.strip_prefix("#define")
                && let Some((mname, _)) = next_ident_token(rest.trim_start())
            {
                defined_macros.insert(mname.to_string());
            }
            // Still count identifiers in `#define` body so macro-referenced globals are never treated as dead!
            let mut j = pp_start + 1;
            while j < i {
                if bytes[j].is_ascii_alphabetic() || bytes[j] == b'_' {
                    let s = j;
                    j += 1;
                    while j < i && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                        j += 1;
                    }
                    *occ_count.entry(src[s..j].to_string()).or_insert(0) += 1;
                } else {
                    j += 1;
                }
            }
            at_line_start = true;
            continue;
        }
        let b = bytes[i];
        if b == b'\n' {
            at_line_start = true;
            i += 1;
            continue;
        }
        if matches!(b, b' ' | b'\t' | b'\r') {
            i += 1;
            continue;
        }
        at_line_start = false;

        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &src[start..i];
            *occ_count.entry(ident.to_string()).or_insert(0) += 1;

            // Prefix `++id` / `--id`
            let mut prev = start;
            while prev > 0 && matches!(bytes[prev - 1], b' ' | b'\t') {
                prev -= 1;
            }
            if prev >= 2
                && ((bytes[prev - 2] == b'+' && bytes[prev - 1] == b'+')
                    || (bytes[prev - 2] == b'-' && bytes[prev - 1] == b'-'))
            {
                mutated.insert(ident.to_string());
            }

            // Skip chained `[...]` subscripts and `.field` accesses to inspect following operator
            let mut k = i;
            loop {
                while k < len && matches!(bytes[k], b' ' | b'\t' | b'\r' | b'\n') {
                    k += 1;
                }
                if k < len && bytes[k] == b'[' {
                    if let Some(cb) = find_matching_bracket(bytes, k) {
                        k = cb + 1;
                        continue;
                    }
                } else if k < len && bytes[k] == b'.' {
                    k += 1;
                    while k < len && (bytes[k].is_ascii_alphanumeric() || bytes[k] == b'_') {
                        k += 1;
                    }
                    continue;
                }
                break;
            }
            if k < len {
                let b0 = bytes[k];
                let b1 = bytes.get(k + 1).copied().unwrap_or(0);
                let b2 = bytes.get(k + 2).copied().unwrap_or(0);
                if b0 == b'=' && b1 != b'=' {
                    let c = assign_count.entry(ident.to_string()).or_insert(0);
                    *c += 1;
                    if *c > 1 || k != i {
                        mutated.insert(ident.to_string());
                    }
                } else if (matches!(b0, b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^')
                    && b1 == b'=')
                    || ((b0 == b'+' && b1 == b'+') || (b0 == b'-' && b1 == b'-'))
                    || ((b0 == b'<' && b1 == b'<' && b2 == b'=')
                        || (b0 == b'>' && b1 == b'>' && b2 == b'='))
                {
                    mutated.insert(ident.to_string());
                }
            }

            // If calling a function with `out`/`inout` params, mark bare/indexed/field arguments mutated
            let mut ws = i;
            while ws < len && matches!(bytes[ws], b' ' | b'\t' | b'\r' | b'\n') {
                ws += 1;
            }
            if ws < len
                && bytes[ws] == b'('
                && out_param_fns.contains(ident)
                && let Some(close_p) = find_matching_paren(bytes, ws)
            {
                for arg in split_top_level_commas(&src[ws + 1..close_p]) {
                    let at = arg.trim();
                    if let Some((arg_id, _)) = next_ident_token(at) {
                        mutated.insert(arg_id.to_string());
                    }
                }
            }
            continue;
        }
        i += 1;
    }
    (mutated, occ_count, defined_macros)
}

/// Returns `true` iff `expr` is guaranteed to be a pure GLSL 450 compile-time constant expression
/// accepted by `naga::front::glsl` (numeric/bool literals, GLSL type/array constructors, arithmetic
/// operators, and optional `known_consts`).
fn is_pure_glsl_const_expr(expr: &str, known_consts: Option<&HashSet<String>>) -> bool {
    let bytes = expr.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut saw_token = false;
    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if i + 1 < len && b == b'/' && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b.is_ascii_digit()
            || (b == b'.' && i + 1 < len && bytes[i + 1].is_ascii_digit())
        {
            saw_token = true;
            if b == b'0' && i + 1 < len && matches!(bytes[i + 1], b'x' | b'X') {
                i += 2;
                while i < len && bytes[i].is_ascii_hexdigit() {
                    i += 1;
                }
                if i < len && matches!(bytes[i], b'u' | b'U') {
                    i += 1;
                }
            } else {
                while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                if i < len && matches!(bytes[i], b'e' | b'E') {
                    i += 1;
                    if i < len && matches!(bytes[i], b'+' | b'-') {
                        i += 1;
                    }
                    while i < len && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if i < len && matches!(bytes[i], b'f' | b'F' | b'u' | b'U') {
                    i += 1;
                }
            }
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            saw_token = true;
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &expr[start..i];
            if matches!(ident, "true" | "false") {
                continue;
            }
            if is_glsl_value_type(ident) {
                let mut ws = i;
                while ws < len && bytes[ws].is_ascii_whitespace() {
                    ws += 1;
                }
                if ws < len && matches!(bytes[ws], b'(' | b'[') {
                    continue;
                }
                return false;
            }
            if let Some(kc) = known_consts
                && kc.contains(ident)
            {
                // Reject function calls on known_consts or member swizzles if uncertain (swizzles on const vec are valid)
                let mut ws = i;
                while ws < len && bytes[ws].is_ascii_whitespace() {
                    ws += 1;
                }
                if ws < len && bytes[ws] == b'(' {
                    return false;
                }
                continue;
            }
            return false;
        }
        if matches!(b, b'+' | b'-' | b'*' | b'/' | b'(' | b')' | b'[' | b']' | b',' | b'.') {
            i += 1;
            continue;
        }
        return false;
    }
    saw_token
}

fn try_promote_local_const_array_stmt(stmt: &str, mutated: &HashSet<String>) -> Option<String> {
    if !stmt.contains('[') || !stmt.contains('=') {
        return None;
    }
    let lead_len = stmt.len() - stmt.trim_start().len();
    let lead = &stmt[..lead_len];
    let body = stmt[lead_len..].trim_end();
    let body_no_semi = body.strip_suffix(';')?.trim_end();
    if body_no_semi.is_empty() || body_no_semi.contains('{') || body_no_semi.contains('}') {
        return None;
    }
    let (ty, after_ty) = next_ident_token(body_no_semi)?;
    if ty == "const" || !is_glsl_value_type(ty) {
        return None;
    }
    let mut ty_array_suffix = "";
    let mut rest = after_ty.trim_start();
    if rest.starts_with('[')
        && let Some(cb) = find_matching_bracket(rest.as_bytes(), 0)
    {
        ty_array_suffix = &rest[..=cb];
        rest = rest[cb + 1..].trim_start();
    }
    let (lhs, rhs) = split_top_level_assign(rest)?;
    let lhs_t = lhs.trim();
    let rhs_t = rhs.trim();
    let (var_name, var_arr_suffix) = if let Some(br) = lhs_t.find('[') {
        (lhs_t[..br].trim(), lhs_t[br..].trim())
    } else {
        (lhs_t, "")
    };
    let combined_arr = if !var_arr_suffix.is_empty() {
        var_arr_suffix
    } else {
        ty_array_suffix
    };
    if combined_arr.is_empty() || !is_ident(var_name) || mutated.contains(var_name) {
        return None;
    }
    let (resolved_arr, resolved_rhs) = if combined_arr.contains("[]") {
        let (n, sized_rhs) = infer_unsized_array_ctor(rhs_t)?;
        (format!("[{n}]"), sized_rhs)
    } else {
        (combined_arr.to_string(), rhs_t.to_string())
    };
    if !is_pure_glsl_const_expr(&resolved_rhs, None) {
        return None;
    }
    Some(format!(
        "{lead}const {ty} {var_name}{resolved_arr} = {resolved_rhs};"
    ))
}

fn hoist_non_const_global_initializers(src: &str) -> (String, usize) {
    let (mutated, occ_count, defined_macros) = collect_ident_usage_and_mutations(src);
    let mut known_consts: HashSet<String> = HashSet::new();
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 1024);
    let mut i = 0usize;
    let mut brace_depth = 0i32;
    let mut paren_depth = 0i32;
    let mut bracket_depth = 0i32;
    let mut stmt_start = 0usize;
    let mut ginit_count = 0usize;
    let mut at_line_start = true;

    while i < len {
        // Pass preprocessor lines through untouched (including `\` line continuations)
        if at_line_start && paren_depth == 0 && bracket_depth == 0 {
            let mut ws = i;
            while ws < len && matches!(bytes[ws], b' ' | b'\t') {
                ws += 1;
            }
            if ws < len && bytes[ws] == b'#' {
                if stmt_start < i {
                    out.push_str(&src[stmt_start..i]);
                }
                let pp_start = i;
                loop {
                    while i < len && bytes[i] != b'\n' {
                        i += 1;
                    }
                    let line_end = i;
                    if i < len && bytes[i] == b'\n' {
                        i += 1;
                    }
                    let trimmed_end = src[pp_start..line_end].trim_end_matches(['\r', ' ', '\t']);
                    if !trimmed_end.ends_with('\\') || i >= len {
                        break;
                    }
                }
                let pp_slice = &src[pp_start..i];
                if let Some(rest) = pp_slice.trim_start().strip_prefix("#define")
                    && let Some((mname, _)) = next_ident_token(rest.trim_start())
                {
                    known_consts.remove(mname);
                }
                out.push_str(pp_slice);
                stmt_start = i;
                at_line_start = true;
                continue;
            }
        }

        let b = bytes[i];
        match b {
            b'{' => {
                brace_depth += 1;
                if paren_depth == 0 && bracket_depth == 0 {
                    out.push_str(&src[stmt_start..=i]);
                    stmt_start = i + 1;
                }
                at_line_start = false;
            }
            b'}' => {
                brace_depth -= 1;
                at_line_start = false;
                if paren_depth == 0 && bracket_depth == 0 {
                    out.push_str(&src[stmt_start..=i]);
                    stmt_start = i + 1;
                }
            }
            b'(' => {
                paren_depth += 1;
                at_line_start = false;
            }
            b')' => {
                paren_depth -= 1;
                at_line_start = false;
            }
            b'[' => {
                bracket_depth += 1;
                at_line_start = false;
            }
            b']' => {
                bracket_depth -= 1;
                at_line_start = false;
            }
            b';' if brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 => {
                let stmt = &src[stmt_start..=i];
                if let Some((rewritten_stmt, emitted_ginit)) = try_hoist_global_decl_stmt(
                    stmt,
                    ginit_count,
                    &mutated,
                    &occ_count,
                    &defined_macros,
                    &mut known_consts,
                ) {
                    out.push_str(&rewritten_stmt);
                    if emitted_ginit {
                        ginit_count += 1;
                    }
                } else {
                    out.push_str(stmt);
                }
                stmt_start = i + 1;
                at_line_start = false;
            }
            b';' if brace_depth > 0 && paren_depth == 0 && bracket_depth == 0 => {
                let stmt = &src[stmt_start..=i];
                if let Some(promoted) = try_promote_local_const_array_stmt(stmt, &mutated) {
                    out.push_str(&promoted);
                } else {
                    out.push_str(stmt);
                }
                stmt_start = i + 1;
                at_line_start = false;
            }
            b'\n' => {
                at_line_start = true;
            }
            b' ' | b'\t' | b'\r' => {}
            _ => {
                at_line_start = false;
            }
        }
        i += 1;
    }
    if stmt_start < len {
        out.push_str(&src[stmt_start..len]);
    }
    (out, ginit_count)
}

fn try_hoist_global_decl_stmt(
    stmt: &str,
    ginit_idx: usize,
    mutated: &HashSet<String>,
    occ_count: &std::collections::HashMap<String, usize>,
    defined_macros: &HashSet<String>,
    known_consts: &mut HashSet<String>,
) -> Option<(String, bool)> {
    // Keep leading whitespace/newlines intact for line alignment
    let lead_len = stmt.len() - stmt.trim_start().len();
    let lead = &stmt[..lead_len];
    let body = stmt[lead_len..].trim_end();
    let body_no_semi = body.strip_suffix(';')?.trim_end();
    if body_no_semi.is_empty() || body_no_semi.contains('{') || body_no_semi.contains('}') {
        return None;
    }

    // Parse optional `const` + precision qualifier + type name (+ optional type-side `[N]`/`[]`)
    let mut cur = body_no_semi;
    let mut is_const = false;
    let mut prefix = String::new();
    let mut first = next_ident_token(cur)?;
    if first.0 == "const" {
        is_const = true;
        prefix.push_str("const ");
        cur = first.1.trim_start();
        first = next_ident_token(cur)?;
    }
    let (ty, mut after_ty) = if matches!(first.0, "highp" | "mediump" | "lowp") {
        prefix.push_str(first.0);
        prefix.push(' ');
        cur = first.1.trim_start();
        let second = next_ident_token(cur)?;
        (second.0, second.1)
    } else {
        (first.0, first.1)
    };

    // Never touch `uniform`, `in`, `out`, `layout`, `struct`, `void`, `precision`, etc.
    if matches!(
        ty,
        "uniform"
            | "in"
            | "out"
            | "inout"
            | "layout"
            | "varying"
            | "attribute"
            | "struct"
            | "void"
            | "precision"
            | "invariant"
            | "precise"
            | "flat"
            | "smooth"
            | "noperspective"
            | "centroid"
            | "patch"
            | "sample"
            | "buffer"
            | "shared"
            | "coherent"
            | "volatile"
            | "restrict"
            | "readonly"
            | "writeonly"
            | "subroutine"
            | "return"
    ) {
        return None;
    }

    // Optional GLSL 430+ array brackets attached to the type (`vec3[] arr = vec3[](...);`)
    let mut ty_array_suffix = "";
    let after_ty_trim = after_ty.trim_start();
    if after_ty_trim.starts_with('[')
        && let Some(close_br) = find_matching_bracket(after_ty_trim.as_bytes(), 0)
    {
        ty_array_suffix = &after_ty_trim[..=close_br];
        after_ty = &after_ty_trim[close_br + 1..];
    }

    let decl_list = after_ty.trim_start();
    if decl_list.is_empty() {
        return None;
    }
    // Skip function prototypes (`vec3 foo(...);`) — first identifier is followed immediately by `(`.
    let first_var = next_ident_token(decl_list)?;
    if first_var.1.trim_start().starts_with('(') {
        return None;
    }

    // Split top-level comma-separated declarators
    let declarators = split_top_level_commas(decl_list);
    let mut decl_parts: Vec<String> = Vec::with_capacity(declarators.len());
    let mut init_stmts: Vec<String> = Vec::new();
    let mut any_init = false;
    let mut fixed_const_parts: Vec<String> = Vec::new();
    let mut promoted_const_parts: Vec<String> = Vec::new();
    let mut dropped_dead = false;
    let value_ty = is_glsl_value_type(ty);

    for d in declarators {
        let dt = d.trim();
        if dt.is_empty() {
            continue;
        }
        if let Some((lhs, rhs)) = split_top_level_assign(dt) {
            let lhs_t = lhs.trim();
            let rhs_t = rhs.trim();
            if lhs_t.is_empty() || rhs_t.is_empty() {
                return None;
            }
            // Extract bare identifier name (stripping optional `[N]` array suffix)
            let (var_name, var_arr_suffix) = if let Some(br) = lhs_t.find('[') {
                (lhs_t[..br].trim(), lhs_t[br..].trim())
            } else {
                (lhs_t, "")
            };
            if !is_ident(var_name) {
                return None;
            }
            let combined_arr = if !var_arr_suffix.is_empty() {
                var_arr_suffix
            } else {
                ty_array_suffix
            };
            let (resolved_arr, resolved_rhs) = if combined_arr.contains("[]") {
                let (n, sized_rhs) = infer_unsized_array_ctor(rhs_t)?;
                (format!("[{n}]"), sized_rhs)
            } else {
                (combined_arr.to_string(), rhs_t.to_string())
            };
            if is_const {
                if !defined_macros.contains(var_name) && combined_arr.is_empty() {
                    known_consts.insert(var_name.to_string());
                }
                fixed_const_parts.push(format!("{var_name}{resolved_arr} = {resolved_rhs}"));
            } else if value_ty
                && !mutated.contains(var_name)
                && !defined_macros.contains(var_name)
                && is_pure_glsl_const_expr(&resolved_rhs, Some(known_consts))
            {
                // Promote read-only pure-constant global (especially LUT arrays like `quality[12]`,
                // `neighbourhoodOffsets[8]`, `weight[7]`, `jitterOffsets[8]`) to `const` so naga
                // emits `OpConstantComposite` instead of per-pixel Private local-memory spills!
                if combined_arr.is_empty() {
                    known_consts.insert(var_name.to_string());
                }
                promoted_const_parts.push(format!("{var_name}{resolved_arr} = {resolved_rhs}"));
            } else if !mutated.contains(var_name)
                && occ_count.get(var_name).copied().unwrap_or(2) <= 1
                && !resolved_rhs.contains("image")
                && !resolved_rhs.contains("atomic")
                && !resolved_rhs.contains("++")
                && !resolved_rhs.contains("--")
                && !resolved_rhs.contains('=')
            {
                // Dead global variable never referenced anywhere in this stage: skip global & `_of_ginit`!
                dropped_dead = true;
            } else {
                decl_parts.push(format!("{var_name}{resolved_arr}"));
                init_stmts.push(format!("    {var_name} = {resolved_rhs};"));
            }
            any_init = true;
        } else {
            let suffix = if !ty_array_suffix.is_empty() && !dt.contains('[') {
                ty_array_suffix
            } else {
                ""
            };
            if is_const {
                fixed_const_parts.push(format!("{dt}{suffix}"));
            } else {
                decl_parts.push(format!("{dt}{suffix}"));
            }
        }
    }

    if !any_init {
        return None;
    }

    if is_const {
        if ty_array_suffix != "[]" && !decl_list.contains("[]") {
            return None;
        }
        return Some((
            format!("{lead}{prefix}{ty} {};", fixed_const_parts.join(", ")),
            false,
        ));
    }

    if init_stmts.is_empty() && promoted_const_parts.is_empty() && decl_parts.is_empty() && dropped_dead {
        return Some((lead.to_string(), false));
    }

    let mut res = String::with_capacity(stmt.len() + 64);
    res.push_str(lead);
    if !promoted_const_parts.is_empty() {
        res.push_str("const ");
        res.push_str(&prefix);
        res.push_str(ty);
        res.push(' ');
        res.push_str(&promoted_const_parts.join(", "));
        res.push(';');
        if !decl_parts.is_empty() {
            res.push('\n');
        }
    }
    if !decl_parts.is_empty() {
        res.push_str(&prefix);
        res.push_str(ty);
        res.push(' ');
        res.push_str(&decl_parts.join(", "));
        res.push(';');
    }
    let emitted_ginit = !init_stmts.is_empty();
    if emitted_ginit {
        res.push_str("\nvoid _of_ginit_");
        res.push_str(&ginit_idx.to_string());
        res.push_str("() {\n");
        for s in init_stmts {
            res.push_str(&s);
            res.push('\n');
        }
        res.push('}');
    }
    Some((res, emitted_ginit))
}

/// Infers fixed length `N` for GLSL 430+ unsized array constructors like `vec3[](a, b, c)`
/// and rewrites them to explicit-size GLSL 450 `vec3[N](a, b, c)` required by `naga`.
fn infer_unsized_array_ctor(rhs: &str) -> Option<(usize, String)> {
    let br_pos = rhs.find("[]")?;
    let after_br = &rhs[br_pos + 2..];
    let ws = after_br.len() - after_br.trim_start().len();
    let open_p = br_pos + 2 + ws;
    if rhs.as_bytes().get(open_p) != Some(&b'(') {
        return None;
    }
    let close_p = find_matching_paren(rhs.as_bytes(), open_p)?;
    let inner = &rhs[open_p + 1..close_p];
    let elems = split_top_level_commas(inner)
        .into_iter()
        .filter(|e| !e.trim().is_empty())
        .count();
    if elems == 0 {
        return None;
    }
    let mut sized = String::with_capacity(rhs.len() + 8);
    sized.push_str(&rhs[..br_pos + 1]);
    sized.push_str(&elems.to_string());
    sized.push_str(&rhs[br_pos + 1..]);
    Some((elems, sized))
}

fn next_ident_token(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    if bytes.is_empty() || !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
        return None;
    }
    let mut i = 1usize;
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
    }
    Some((&s[..i], &s[i..]))
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (idx, &b) in bytes.iter().enumerate() {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                out.push(&s[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

fn split_top_level_assign(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    for (idx, &b) in bytes.iter().enumerate() {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'=' if depth == 0 => {
                let prev = idx.checked_sub(1).and_then(|k| bytes.get(k)).copied();
                let next = bytes.get(idx + 1).copied();
                if next != Some(b'=')
                    && !matches!(prev, Some(b'=' | b'!' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/'))
                {
                    return Some((&s[..idx], &s[idx + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

/// Emits `#undef`/`#define` type adapters when a pack declares an integer OptiFine uniform with
/// a float/vec2 type (common in GLSL 120 packs, e.g. `uniform float worldTime;`, `uniform vec2 atlasSize;`).
fn build_uniform_type_overrides(src: &str) -> String {
    let mut out = String::new();
    let mut emitted = HashSet::new();
    for raw_line in src.lines() {
        let trimmed = raw_line.trim();
        let Some(after_u) = trimmed.strip_prefix("uniform ") else {
            continue;
        };
        if !trimmed.ends_with(';') || trimmed.contains('(') {
            continue;
        }
        let body = after_u.trim_end_matches(';').trim();
        let toks: Vec<&str> = body.split_whitespace().collect();
        if toks.len() < 2 {
            continue;
        }
        let mut idx = 0usize;
        while idx < toks.len() && matches!(toks[idx], "highp" | "mediump" | "lowp") {
            idx += 1;
        }
        if idx + 1 >= toks.len() {
            continue;
        }
        let ty = toks[idx];
        let names_str = toks[idx + 1..].join(" ");
        for part in names_str.split(',') {
            let name = part.split(['=', '[']).next().unwrap_or("").trim();
            if !emitted.insert(name.to_string()) {
                continue;
            }
            let override_expr: Option<&str> = match (ty, name) {
                ("float", "worldTime") => Some("float(of_u.u_timeInts.x)"),
                ("float", "worldDay") => Some("float(of_u.u_timeInts.y)"),
                ("float", "moonPhase") => Some("float(of_u.u_timeInts.z)"),
                ("float", "frameCounter") => Some("float(of_u.u_timeInts.w)"),
                ("float", "isEyeInWater") => Some("float(of_u.u_stateInts.x)"),
                ("float", "hideGUI") => Some("float(of_u.u_stateInts.y)"),
                ("float", "entityId") => Some("float(of_u.u_stateInts.z)"),
                ("float", "blockEntityId") => Some("float(of_u.u_stateInts.w)"),
                ("float", "heldItemId") => Some("float(of_u.u_heldItems.x)"),
                ("float", "heldBlockLightValue") => Some("float(of_u.u_heldItems.y)"),
                ("float", "heldItemId2") => Some("float(of_u.u_heldItems.z)"),
                ("float", "heldBlockLightValue2") => Some("float(of_u.u_heldItems.w)"),
                ("vec2", "atlasSize") => Some("(of_u.u_atlasAndShadow.xy)"),
                ("vec2", "eyeBrightness") => Some("vec2(of_u.u_eyeBrightness.xy)"),
                ("vec2", "eyeBrightnessSmooth") => Some("vec2(of_u.u_eyeBrightness.zw)"),
                ("int", "viewWidth") => Some("int(of_u.u_viewportAndDt.x)"),
                ("int", "viewHeight") => Some("int(of_u.u_viewportAndDt.y)"),
                ("float", "shadowMapResolution") => Some("(of_u.u_atlasAndShadow.z)"),
                ("int", "shadowMapResolution") => Some("int(of_u.u_atlasAndShadow.z)"),
                ("float", "shadowDistance") => Some("(of_u.u_atlasAndShadow.w)"),
                _ => None,
            };
            if let Some(expr) = override_expr {
                out.push_str(&format!("#undef {name}\n#define {name} {expr}\n"));
            }
        }
    }
    out
}

/// Emits `#undef`/`#define` adapters when an Iris 1.6+ Core-Profile vertex shader declares a
/// built-in vertex attribute with an alternate vector width/type (e.g. `in vec2 vaUV2;`,
/// `in vec4 vaPosition;`, `in vec4 at_midBlock;`, `in vec2 mc_Entity;`).
fn build_attribute_type_overrides(src: &str) -> String {
    let mut out = String::new();
    let mut emitted = HashSet::new();
    for raw_line in src.lines() {
        let trimmed = raw_line.trim();
        if !trimmed.ends_with(';') || trimmed.contains('(') && !trimmed.starts_with("layout") {
            continue;
        }
        let body = if let Some(rest) = trimmed.strip_prefix("attribute ") {
            rest
        } else if let Some(rest) = trimmed.strip_prefix("in ") {
            rest
        } else if trimmed.starts_with("layout")
            && let Some(pos) = trimmed.find(" in ")
        {
            &trimmed[pos + 4..]
        } else {
            continue;
        };
        let toks: Vec<&str> = body.trim_end_matches(';').split_whitespace().collect();
        if toks.len() < 2 {
            continue;
        }
        let mut idx = 0usize;
        while idx < toks.len() && matches!(toks[idx], "highp" | "mediump" | "lowp") {
            idx += 1;
        }
        if idx + 1 >= toks.len() {
            continue;
        }
        let ty = toks[idx];
        let name = toks[idx + 1].split(['=', '[']).next().unwrap_or("").trim();
        if !emitted.insert(name.to_string()) {
            continue;
        }
        let override_expr: Option<&str> = match (ty, name) {
            ("vec4", "vaPosition") => Some("_of_gl_Vertex"),
            ("vec2", "vaUV2") => Some("(_of_gl_MultiTexCoord1.xy)"),
            ("vec4", "at_midBlock") => Some("vec4(_of_at_midBlock, 0.0)"),
            ("vec3", "mc_Entity") => Some("(_of_mc_Entity.xyz)"),
            ("vec2", "mc_Entity") => Some("(_of_mc_Entity.xy)"),
            ("vec2", "mc_midTexCoord") => Some("(_of_mc_midTexCoord.xy)"),
            _ => None,
        };
        if let Some(expr) = override_expr {
            out.push_str(&format!("#undef {name}\n#define {name} {expr}\n"));
        }
    }
    out
}

/// Emits overloaded `saturate(...)` helpers when a pack calls `saturate(...)` without defining it.
fn build_saturate_helper_if_needed(src: &str) -> String {
    if !src.contains("saturate(") {
        return String::new();
    }
    let defines_own = src.lines().any(|l| {
        let t = l.trim();
        t.starts_with("#define saturate")
            || t.starts_with("float saturate(")
            || t.starts_with("vec2 saturate(")
            || t.starts_with("vec3 saturate(")
            || t.starts_with("vec4 saturate(")
    });
    if defines_own {
        return String::new();
    }
    "\nfloat saturate(float x) { return clamp(x, 0.0, 1.0); }\n\
     vec2 saturate(vec2 x) { return clamp(x, vec2(0.0), vec2(1.0)); }\n\
     vec3 saturate(vec3 x) { return clamp(x, vec3(0.0), vec3(1.0)); }\n\
     vec4 saturate(vec4 x) { return clamp(x, vec4(0.0), vec4(1.0)); }\n"
        .to_string()
}

/// Emits standard GLSL 130+ `modf(x, out i)` polyfills when used (`naga::front::glsl` lacks `modf`).
fn build_modf_helper_if_needed(src: &str) -> String {
    if !src.contains("modf(") {
        return String::new();
    }
    "\nfloat modf(float x, out float i) { i = trunc(x); return x - i; }\n\
     vec2 modf(vec2 x, out vec2 i) { i = trunc(x); return x - i; }\n\
     vec3 modf(vec3 x, out vec3 i) { i = trunc(x); return x - i; }\n\
     vec4 modf(vec4 x, out vec4 i) { i = trunc(x); return x - i; }\n"
        .to_string()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TokKind {
    Ident,
    Punct,
    Other,
}

struct GlslTok {
    kind: TokKind,
    text: String,
    is_pp_line: bool,
}

fn tokenize_glsl(src: &str) -> Vec<GlslTok> {
    let bytes = src.as_bytes();
    let mut toks = Vec::with_capacity(src.len() / 3);
    let mut i = 0usize;
    let mut line_start = true;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            toks.push(GlslTok {
                kind: TokKind::Other,
                text: "\n".to_string(),
                is_pp_line: false,
            });
            i += 1;
            line_start = true;
            continue;
        }
        if line_start && (b == b' ' || b == b'\t' || b == b'\r') {
            let start = i;
            while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r') {
                i += 1;
            }
            toks.push(GlslTok {
                kind: TokKind::Other,
                text: src[start..i].to_string(),
                is_pp_line: false,
            });
            continue;
        }
        if line_start && b == b'#' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            toks.push(GlslTok {
                kind: TokKind::Other,
                text: src[start..i].to_string(),
                is_pp_line: true,
            });
            line_start = false;
            continue;
        }
        line_start = false;
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            toks.push(GlslTok {
                kind: TokKind::Ident,
                text: src[start..i].to_string(),
                is_pp_line: false,
            });
        } else if matches!(
            b,
            b'(' | b')' | b'{' | b'}' | b'[' | b']' | b';' | b',' | b'.' | b'='
        ) {
            toks.push(GlslTok {
                kind: TokKind::Punct,
                text: (b as char).to_string(),
                is_pp_line: false,
            });
            i += 1;
        } else {
            let start = i;
            i += 1;
            while i < bytes.len()
                && bytes[i] != b'\n'
                && !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_')
                && !matches!(
                    bytes[i],
                    b'(' | b')' | b'{' | b'}' | b'[' | b']' | b';' | b',' | b'.' | b'='
                )
            {
                i += 1;
            }
            toks.push(GlslTok {
                kind: TokKind::Other,
                text: src[start..i].to_string(),
                is_pp_line: false,
            });
        }
    }
    toks
}

/// Scope-aware lexical renamer that protects GLSL function parameters & local variables whose
/// names collide with OptiFine uniform/sampler macros (e.g. `float shadow = 1.0;`,
/// `vec3 evalSky(float rainStrength)`, `float near = 0.05, far = 256.0;`).
fn sanitize_shadowed_uniform_names(src: &str) -> String {
    let mut toks = tokenize_glsl(src);
    let next_sig = |toks: &[GlslTok], mut idx: usize| -> Option<usize> {
        while idx < toks.len() {
            let t = &toks[idx];
            if t.kind != TokKind::Other || (!t.is_pp_line && !t.text.trim().is_empty()) {
                return Some(idx);
            }
            idx += 1;
        }
        None
    };
    let prev_sig = |toks: &[GlslTok], mut idx: usize| -> Option<usize> {
        while idx > 0 {
            idx -= 1;
            let t = &toks[idx];
            if t.kind != TokKind::Other || (!t.is_pp_line && !t.text.trim().is_empty()) {
                return Some(idx);
            }
        }
        None
    };

    let mut scopes: Vec<std::collections::HashMap<String, String>> = vec![Default::default()];
    let mut user_struct_types: HashSet<String> = HashSet::new();
    let mut pending_fn_params: Option<std::collections::HashMap<String, String>> = None;
    let mut pending_decl_add: Vec<(String, String)> = Vec::new();
    let mut pending_struct_body = false;
    let mut struct_brace_depth: i32 = 0;
    let mut paren_depth: i32 = 0;
    let mut in_local_decl = false;
    let mut decl_expect_name = false;
    let mut decl_paren_base: i32 = 0;

    let mut i = 0usize;
    while i < toks.len() {
        if toks[i].is_pp_line {
            i += 1;
            continue;
        }
        if toks[i].kind == TokKind::Punct {
            match toks[i].text.as_str() {
                "{" => {
                    if pending_struct_body || struct_brace_depth > 0 {
                        pending_struct_body = false;
                        struct_brace_depth += 1;
                    } else {
                        let mut new_scope = pending_fn_params.take().unwrap_or_default();
                        for (k, v) in pending_decl_add.drain(..) {
                            new_scope.insert(k, v);
                        }
                        scopes.push(new_scope);
                    }
                    in_local_decl = false;
                    decl_expect_name = false;
                    i += 1;
                    continue;
                }
                "}" => {
                    if struct_brace_depth > 0 {
                        struct_brace_depth -= 1;
                    } else if scopes.len() > 1 {
                        scopes.pop();
                    }
                    pending_fn_params = None;
                    pending_decl_add.clear();
                    in_local_decl = false;
                    decl_expect_name = false;
                    i += 1;
                    continue;
                }
                ";" => {
                    if struct_brace_depth == 0 {
                        if let Some(cur) = scopes.last_mut() {
                            for (k, v) in pending_decl_add.drain(..) {
                                cur.insert(k, v);
                            }
                        }
                    } else {
                        pending_decl_add.clear();
                    }
                    pending_struct_body = false;
                    pending_fn_params = None;
                    in_local_decl = false;
                    decl_expect_name = false;
                    i += 1;
                    continue;
                }
                "," if in_local_decl && paren_depth == decl_paren_base => {
                    if struct_brace_depth == 0 {
                        if let Some(cur) = scopes.last_mut() {
                            for (k, v) in pending_decl_add.drain(..) {
                                cur.insert(k, v);
                            }
                        }
                    } else {
                        pending_decl_add.clear();
                    }
                    decl_expect_name = true;
                    i += 1;
                    continue;
                }
                "(" => {
                    // Check for top-level function parameter list: `<ret> <fnName> ( ... ) {` or `;`
                    if scopes.len() == 1 && paren_depth == 0 {
                        let is_fn_hdr = prev_sig(&toks, i)
                            .and_then(|fn_idx| {
                                if toks[fn_idx].kind == TokKind::Ident {
                                    prev_sig(&toks, fn_idx).map(|ret_idx| {
                                        toks[ret_idx].kind == TokKind::Ident
                                            && !matches!(
                                                toks[ret_idx].text.as_str(),
                                                "if" | "else"
                                                    | "for"
                                                    | "while"
                                                    | "do"
                                                    | "switch"
                                                    | "case"
                                                    | "return"
                                                    | "struct"
                                                    | "layout"
                                                    | "uniform"
                                                    | "in"
                                                    | "out"
                                                    | "inout"
                                                    | "varying"
                                                    | "attribute"
                                                    | "const"
                                            )
                                    })
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(false);
                        if is_fn_hdr {
                            // Find matching `)`
                            let mut pd = 1i32;
                            let mut close = i + 1;
                            while close < toks.len() && pd > 0 {
                                if toks[close].kind == TokKind::Punct {
                                    if toks[close].text == "(" {
                                        pd += 1;
                                    } else if toks[close].text == ")" {
                                        pd -= 1;
                                        if pd == 0 {
                                            break;
                                        }
                                    }
                                }
                                close += 1;
                            }
                            let follows_body = next_sig(&toks, close + 1)
                                .is_some_and(|ni| toks[ni].kind == TokKind::Punct && toks[ni].text == "{");
                            let follows_proto = next_sig(&toks, close + 1)
                                .is_some_and(|ni| toks[ni].kind == TokKind::Punct && toks[ni].text == ";");
                            if close < toks.len() && (follows_body || follows_proto) {
                                let mut params_map = std::collections::HashMap::new();
                                // Split param segments between `i + 1..close` by top-level `,`
                                let mut seg_start = i + 1;
                                let mut k = i + 1;
                                let mut sub_p = 0i32;
                                while k <= close {
                                    let is_sep = k == close
                                        || (sub_p == 0
                                            && toks[k].kind == TokKind::Punct
                                            && toks[k].text == ",");
                                    if k < close && toks[k].kind == TokKind::Punct {
                                        if toks[k].text == "(" || toks[k].text == "[" {
                                            sub_p += 1;
                                        } else if toks[k].text == ")" || toks[k].text == "]" {
                                            sub_p -= 1;
                                        }
                                    }
                                    if is_sep {
                                        let idents: Vec<usize> = (seg_start..k)
                                            .filter(|&ti| toks[ti].kind == TokKind::Ident)
                                            .collect();
                                        if idents.len() >= 2 {
                                            let pname_idx = *idents.last().unwrap();
                                            let pname = toks[pname_idx].text.clone();
                                            if is_known_optifine_uniform_name(&pname) {
                                                let renamed = format!("_of_loc_{pname}");
                                                toks[pname_idx].text = renamed.clone();
                                                params_map.insert(pname, renamed);
                                            }
                                        }
                                        seg_start = k + 1;
                                    }
                                    k += 1;
                                }
                                if follows_body && !params_map.is_empty() {
                                    pending_fn_params = Some(params_map);
                                }
                                i = close + 1;
                                continue;
                            }
                        }
                    }
                    paren_depth += 1;
                    i += 1;
                    continue;
                }
                ")" => {
                    paren_depth = (paren_depth - 1).max(0);
                    i += 1;
                    continue;
                }
                _ => {
                    i += 1;
                    continue;
                }
            }
        }

        if toks[i].kind == TokKind::Ident {
            // Detect `struct TypeName { ... }` definitions so field names colliding with OptiFine
            // uniform/sampler macros (`s.shadow`, `s.wetness`, `s.texture`, `s.fogColor`, ...) are
            // safely renamed to `_of_fld_<name>` without polluting lexical variable scopes!
            if toks[i].text == "struct" && paren_depth == 0 {
                if let Some(ni) = next_sig(&toks, i + 1) {
                    if toks[ni].kind == TokKind::Ident {
                        if let Some(n2) = next_sig(&toks, ni + 1)
                            && toks[n2].kind == TokKind::Punct
                            && toks[n2].text == "{"
                        {
                            user_struct_types.insert(toks[ni].text.clone());
                            pending_struct_body = true;
                        }
                    } else if toks[ni].kind == TokKind::Punct && toks[ni].text == "{" {
                        pending_struct_body = true;
                    }
                }
                i += 1;
                continue;
            }

            // Member access after `.`: rename any field name that collides with a `#define`d
            // OptiFine uniform/sampler macro (`s.shadow` -> `s._of_fld_shadow`, `s.texture` -> `s._of_fld_texture`)
            // so the GLSL preprocessor never macro-expands struct fields!
            let after_dot = prev_sig(&toks, i)
                .is_some_and(|pi| toks[pi].kind == TokKind::Punct && toks[pi].text == ".");
            if after_dot {
                if is_known_optifine_uniform_name(&toks[i].text) {
                    toks[i].text = format!("_of_fld_{}", toks[i].text);
                }
                i += 1;
                continue;
            }

            // Detect variable declarations inside struct bodies, function bodies, OR file scope
            // (excluding `uniform`/`in`/`out`/`varying`/`attribute` & function headers):
            // e.g. `float shadow = ...;`, `vec3 fogColor = ...;`, `Surface shadow;`, `struct S { float wetness; };`
            if !in_local_decl
                && (is_glsl_value_type(&toks[i].text) || user_struct_types.contains(&toks[i].text))
            {
                let prev_allows_decl = match prev_sig(&toks, i) {
                    None => true,
                    Some(pi) => {
                        (toks[pi].kind == TokKind::Punct
                            && matches!(toks[pi].text.as_str(), ";" | "{" | "}" | "("))
                            || (toks[pi].kind == TokKind::Ident
                                && matches!(
                                    toks[pi].text.as_str(),
                                    "const" | "highp" | "mediump" | "lowp"
                                ))
                    }
                };
                if prev_allows_decl
                    && let Some(ni) = next_sig(&toks, i + 1)
                    && toks[ni].kind == TokKind::Ident
                {
                    let not_call = next_sig(&toks, ni + 1)
                        .is_none_or(|n2| !(toks[n2].kind == TokKind::Punct && toks[n2].text == "("));
                    if not_call {
                        in_local_decl = true;
                        decl_expect_name = true;
                        decl_paren_base = paren_depth;
                        i += 1;
                        continue;
                    }
                }
            }

            if in_local_decl && decl_expect_name {
                decl_expect_name = false;
                let vname = toks[i].text.clone();
                if is_known_optifine_uniform_name(&vname) {
                    if struct_brace_depth > 0 {
                        toks[i].text = format!("_of_fld_{vname}");
                    } else {
                        let renamed = format!("_of_loc_{vname}");
                        toks[i].text = renamed.clone();
                        pending_decl_add.push((vname, renamed));
                    }
                }
                i += 1;
                continue;
            }

            // Replace identifier if shadowed in any active lexical scope (not inside struct decls)
            if struct_brace_depth == 0 {
                let cur_name = &toks[i].text;
                for scope in scopes.iter().rev() {
                    if let Some(renamed) = scope.get(cur_name) {
                        toks[i].text = renamed.clone();
                        break;
                    }
                }
            }
        }
        i += 1;
    }

    let mut out = String::with_capacity(src.len() + 128);
    for t in toks {
        out.push_str(&t.text);
    }
    out
}

fn optifine_sampler_tex_and_samp(
    name: &str,
    want_shadow: bool,
    stage_custom_mask: u16,
) -> (&'static str, &'static str) {
    let ct_samp = |idx: u8| {
        if (stage_custom_mask & (1u16 << idx)) != 0 {
            "_of_s_repeat"
        } else {
            "_of_s_linear"
        }
    };
    let (tex, default_samp) = match name {
        "gtexture" | "texture" | "tex" => ("_of_t_gtexture", "_of_s_nearest"),
        "lightmap" => ("_of_t_lightmap", "_of_s_linear"),
        "normals" => ("_of_t_normals", "_of_s_nearest"),
        "specular" => ("_of_t_specular", "_of_s_nearest"),
        "noisetex" => ("_of_t_noisetex", "_of_s_repeat"),
        "shadowtex0" | "shadow" => ("_of_t_shadowtex0", "_of_s_nearest"),
        "shadowtex1" | "watershadow" => ("_of_t_shadowtex1", "_of_s_nearest"),
        "shadowcolor0" | "shadowcolor" => ("_of_t_shadowcolor0", "_of_s_linear"),
        "shadowcolor1" => ("_of_t_shadowcolor1", "_of_s_linear"),
        "depthtex0" | "gdepthtex" => ("_of_t_depthtex0", "_of_s_nearest"),
        "depthtex1" => ("_of_t_depthtex1", "_of_s_nearest"),
        "depthtex2" => ("_of_t_depthtex2", "_of_s_nearest"),
        "colortex0" | "gcolor" => ("_of_t_colortex0", ct_samp(0)),
        "colortex1" | "gdepth" => ("_of_t_colortex1", ct_samp(1)),
        "colortex2" | "gnormal" => ("_of_t_colortex2", ct_samp(2)),
        "colortex3" | "composite" => ("_of_t_colortex3", ct_samp(3)),
        "colortex4" | "gaux1" => ("_of_t_colortex4", ct_samp(4)),
        "colortex5" | "gaux2" => ("_of_t_colortex5", ct_samp(5)),
        "colortex6" | "gaux3" => ("_of_t_colortex6", ct_samp(6)),
        "colortex7" | "gaux4" => ("_of_t_colortex7", ct_samp(7)),
        "colortex8" => ("_of_t_colortex8", ct_samp(8)),
        "colortex9" => ("_of_t_colortex9", ct_samp(9)),
        "colortex10" => ("_of_t_colortex10", ct_samp(10)),
        "colortex11" => ("_of_t_colortex11", ct_samp(11)),
        "colortex12" => ("_of_t_colortex12", ct_samp(12)),
        "colortex13" => ("_of_t_colortex13", ct_samp(13)),
        "colortex14" => ("_of_t_colortex14", ct_samp(14)),
        "colortex15" => ("_of_t_colortex15", ct_samp(15)),
        _ => ("_of_t_colortex0", ct_samp(0)),
    };
    let samp = if want_shadow {
        "_of_s_shadow"
    } else {
        default_samp
    };
    (tex, samp)
}

/// Lowers user-defined functions with `sampler2D` or `sampler2DShadow` parameters into separate
/// Vulkan GLSL 450 `(texture2D, sampler / samplerShadow)` parameter pairs and updates all call
/// sites (including nested/chained helper calls and parameters that shadow uniform macros like
/// `sampler2D tex` or `sampler2D shadow`).
fn lower_sampler_function_params(src: &str, stage_custom_mask: u16) -> String {
    if !src.contains("sampler2D") {
        return src.to_string();
    }
    let toks = tokenize_glsl(src);
    let next_sig = |toks: &[GlslTok], mut idx: usize| -> Option<usize> {
        while idx < toks.len() {
            let t = &toks[idx];
            if t.kind != TokKind::Other || (!t.is_pp_line && !t.text.trim().is_empty()) {
                return Some(idx);
            }
            idx += 1;
        }
        None
    };
    let prev_sig = |toks: &[GlslTok], mut idx: usize| -> Option<usize> {
        while idx > 0 {
            idx -= 1;
            let t = &toks[idx];
            if t.kind != TokKind::Other || (!t.is_pp_line && !t.text.trim().is_empty()) {
                return Some(idx);
            }
        }
        None
    };
    let find_close_paren = |toks: &[GlslTok], open_i: usize| -> Option<usize> {
        let mut pd = 1i32;
        let mut k = open_i + 1;
        while k < toks.len() {
            if !toks[k].is_pp_line && toks[k].kind == TokKind::Punct {
                if toks[k].text == "(" {
                    pd += 1;
                } else if toks[k].text == ")" {
                    pd -= 1;
                    if pd == 0 {
                        return Some(k);
                    }
                }
            }
            k += 1;
        }
        None
    };
    let split_top_commas = |toks: &[GlslTok], start: usize, end: usize| -> Vec<(usize, usize)> {
        let mut segs = Vec::new();
        let mut seg_s = start;
        let mut d = 0i32;
        let mut k = start;
        while k <= end {
            let is_sep = k == end
                || (d == 0 && !toks[k].is_pp_line && toks[k].kind == TokKind::Punct && toks[k].text == ",");
            if k < end && !toks[k].is_pp_line && toks[k].kind == TokKind::Punct {
                if toks[k].text == "(" || toks[k].text == "[" {
                    d += 1;
                } else if toks[k].text == ")" || toks[k].text == "]" {
                    d -= 1;
                }
            }
            if is_sep {
                segs.push((seg_s, k));
                seg_s = k + 1;
            }
            k += 1;
        }
        segs
    };

    // Pass 1: discover every top-level function `(name, param_count)` with sampler params.
    // Maps `(fn_name, param_count) -> Vec<(param_idx, is_shadow)>`.
    let mut fn_sigs: std::collections::HashMap<(String, usize), Vec<(usize, bool)>> =
        std::collections::HashMap::new();
    let mut brace_depth = 0i32;
    let mut paren_depth = 0i32;
    let mut i = 0usize;
    while i < toks.len() {
        if toks[i].is_pp_line {
            i += 1;
            continue;
        }
        if toks[i].kind == TokKind::Punct {
            match toks[i].text.as_str() {
                "{" => brace_depth += 1,
                "}" => brace_depth = (brace_depth - 1).max(0),
                "(" if brace_depth == 0 && paren_depth == 0 => {
                    let fn_ident = prev_sig(&toks, i).and_then(|fn_idx| {
                        if toks[fn_idx].kind == TokKind::Ident {
                            prev_sig(&toks, fn_idx).and_then(|ret_idx| {
                                if toks[ret_idx].kind == TokKind::Ident
                                    && !matches!(
                                        toks[ret_idx].text.as_str(),
                                        "if" | "else" | "for" | "while" | "return" | "struct"
                                    )
                                {
                                    Some(toks[fn_idx].text.clone())
                                } else {
                                    None
                                }
                            })
                        } else {
                            None
                        }
                    });
                    if let (Some(fn_name), Some(close)) = (fn_ident, find_close_paren(&toks, i)) {
                        let follows_hdr = next_sig(&toks, close + 1).is_some_and(|ni| {
                            toks[ni].kind == TokKind::Punct
                                && matches!(toks[ni].text.as_str(), "{" | ";")
                        });
                        if follows_hdr {
                            let segs = split_top_commas(&toks, i + 1, close);
                            let mut sp_list = Vec::new();
                            for (pi, &(s, e)) in segs.iter().enumerate() {
                                let idents: Vec<&str> = (s..e)
                                    .filter(|&ti| !toks[ti].is_pp_line && toks[ti].kind == TokKind::Ident)
                                    .map(|ti| toks[ti].text.as_str())
                                    .collect();
                                if idents.len() >= 2 {
                                    if idents.contains(&"sampler2DShadow") {
                                        sp_list.push((pi, true));
                                    } else if idents.contains(&"sampler2D") {
                                        sp_list.push((pi, false));
                                    }
                                }
                            }
                            if !sp_list.is_empty() {
                                fn_sigs.insert((fn_name, segs.len()), sp_list);
                            }
                            i = close + 1;
                            continue;
                        }
                    }
                    paren_depth += 1;
                }
                "(" => paren_depth += 1,
                ")" => paren_depth = (paren_depth - 1).max(0),
                _ => {}
            }
        }
        i += 1;
    }

    if fn_sigs.is_empty() {
        return src.to_string();
    }

    // Pass 2: rewrite headers, bodies, and call sites recursively.
    #[allow(clippy::too_many_arguments)]
    fn emit_range(
        toks: &[GlslTok],
        start: usize,
        end: usize,
        fn_sigs: &std::collections::HashMap<(String, usize), Vec<(usize, bool)>>,
        active_params: &std::collections::HashMap<String, (bool, String, String)>,
        stage_custom_mask: u16,
        out: &mut String,
    ) {
        let next_sig = |mut idx: usize| -> Option<usize> {
            while idx < end {
                let t = &toks[idx];
                if t.kind != TokKind::Other || (!t.is_pp_line && !t.text.trim().is_empty()) {
                    return Some(idx);
                }
                idx += 1;
            }
            None
        };
        let prev_sig = |mut idx: usize| -> Option<usize> {
            while idx > start {
                idx -= 1;
                let t = &toks[idx];
                if t.kind != TokKind::Other || (!t.is_pp_line && !t.text.trim().is_empty()) {
                    return Some(idx);
                }
            }
            None
        };
        let find_close = |open_i: usize| -> Option<usize> {
            let mut pd = 1i32;
            let mut k = open_i + 1;
            while k < end {
                if !toks[k].is_pp_line && toks[k].kind == TokKind::Punct {
                    if toks[k].text == "(" {
                        pd += 1;
                    } else if toks[k].text == ")" {
                        pd -= 1;
                        if pd == 0 {
                            return Some(k);
                        }
                    }
                }
                k += 1;
            }
            None
        };
        let split_commas = |s: usize, e: usize| -> Vec<(usize, usize)> {
            let mut segs = Vec::new();
            let mut seg_s = s;
            let mut d = 0i32;
            let mut k = s;
            while k <= e {
                let is_sep = k == e
                    || (d == 0
                        && !toks[k].is_pp_line
                        && toks[k].kind == TokKind::Punct
                        && toks[k].text == ",");
                if k < e && !toks[k].is_pp_line && toks[k].kind == TokKind::Punct {
                    if toks[k].text == "(" || toks[k].text == "[" {
                        d += 1;
                    } else if toks[k].text == ")" || toks[k].text == "]" {
                        d -= 1;
                    }
                }
                if is_sep {
                    segs.push((seg_s, k));
                    seg_s = k + 1;
                }
                k += 1;
            }
            segs
        };

        let mut i = start;
        while i < end {
            if toks[i].is_pp_line {
                out.push_str(&toks[i].text);
                i += 1;
                continue;
            }
            if toks[i].kind == TokKind::Ident {
                let after_dot = prev_sig(i)
                    .is_some_and(|pi| toks[pi].kind == TokKind::Punct && toks[pi].text == ".");
                if !after_dot {
                    // Check for function call `fnName(...)` targeting a lowered sampler-param function!
                    if let Some(open_i) = next_sig(i + 1)
                        && toks[open_i].kind == TokKind::Punct
                        && toks[open_i].text == "("
                        && let Some(close_i) = find_close(open_i)
                    {
                        let args = split_commas(open_i + 1, close_i);
                        if let Some(sp_list) = fn_sigs.get(&(toks[i].text.clone(), args.len())) {
                            // Emit `fnName(`
                            out.push_str(&toks[i].text);
                            out.push('(');
                            for (ai, &(as_, ae)) in args.iter().enumerate() {
                                if ai > 0 {
                                    out.push_str(", ");
                                }
                                if let Some(&(_, want_shadow)) =
                                    sp_list.iter().find(|&&(pi, _)| pi == ai)
                                {
                                    let arg_ident = (as_..ae)
                                        .filter(|&ti| !toks[ti].is_pp_line && toks[ti].kind == TokKind::Ident)
                                        .map(|ti| toks[ti].text.as_str())
                                        .next()
                                        .unwrap_or("colortex0");
                                    if let Some((_is_sh, tp, sp)) = active_params.get(arg_ident) {
                                        let sp_use = if want_shadow { "_of_s_shadow" } else { sp.as_str() };
                                        out.push_str(tp);
                                        out.push_str(", ");
                                        out.push_str(sp_use);
                                    } else {
                                        let (tex_n, samp_n) = optifine_sampler_tex_and_samp(
                                            arg_ident,
                                            want_shadow,
                                            stage_custom_mask,
                                        );
                                        out.push_str(tex_n);
                                        out.push_str(", ");
                                        out.push_str(samp_n);
                                    }
                                } else {
                                    emit_range(
                                        toks,
                                        as_,
                                        ae,
                                        fn_sigs,
                                        active_params,
                                        stage_custom_mask,
                                        out,
                                    );
                                }
                            }
                            out.push(')');
                            i = close_i + 1;
                            continue;
                        }
                    }

                    // Inside a lowered function body: expand sampler param reference -> `sampler2D(tp, sp)`
                    if let Some((is_sh, tp, sp)) = active_params.get(&toks[i].text) {
                        if *is_sh {
                            out.push_str("sampler2DShadow(");
                        } else {
                            out.push_str("sampler2D(");
                        }
                        out.push_str(tp);
                        out.push_str(", ");
                        out.push_str(sp);
                        out.push(')');
                        i += 1;
                        continue;
                    }
                }
            }
            out.push_str(&toks[i].text);
            i += 1;
        }
    }

    let mut out = String::with_capacity(src.len() + 512);
    let mut active_params: std::collections::HashMap<String, (bool, String, String)> =
        std::collections::HashMap::new();
    let mut brace_depth = 0i32;
    let mut body_end_depth: Option<i32> = None;
    i = 0;
    while i < toks.len() {
        if toks[i].is_pp_line {
            out.push_str(&toks[i].text);
            i += 1;
            continue;
        }
        // Detect top-level header of a sampler-param function and rewrite its signature + body
        if brace_depth == 0
            && toks[i].kind == TokKind::Ident
            && let Some(open_i) = next_sig(&toks, i + 1)
            && toks[open_i].kind == TokKind::Punct
            && toks[open_i].text == "("
            && let Some(close_i) = find_close_paren(&toks, open_i)
        {
            let segs = split_top_commas(&toks, open_i + 1, close_i);
            let follows = next_sig(&toks, close_i + 1);
            let is_def = follows
                .is_some_and(|ni| toks[ni].kind == TokKind::Punct && toks[ni].text == "{");
            let is_proto = follows
                .is_some_and(|ni| toks[ni].kind == TokKind::Punct && toks[ni].text == ";");
            if (is_def || is_proto)
                && let Some(sp_list) = fn_sigs.get(&(toks[i].text.clone(), segs.len()))
            {
                out.push_str(&toks[i].text);
                out.push('(');
                let mut next_body_params = std::collections::HashMap::new();
                for (pi, &(s, e)) in segs.iter().enumerate() {
                    if pi > 0 {
                        out.push_str(", ");
                    }
                    if let Some(&(_, is_sh)) = sp_list.iter().find(|&&(idx, _)| idx == pi) {
                        let pname = (s..e)
                            .filter(|&ti| !toks[ti].is_pp_line && toks[ti].kind == TokKind::Ident)
                            .last()
                            .map(|ti| toks[ti].text.as_str())
                            .unwrap_or("tex");
                        let tp = format!("_of_tp_{pname}");
                        let sp = format!("_of_sp_{pname}");
                        let sp_ty = if is_sh { "samplerShadow" } else { "sampler" };
                        out.push_str(&format!("texture2D {tp}, {sp_ty} {sp}"));
                        if is_def {
                            next_body_params.insert(pname.to_string(), (is_sh, tp, sp));
                        }
                    } else {
                        for t in &toks[s..e] {
                            out.push_str(&t.text);
                        }
                    }
                }
                out.push(')');
                if is_def {
                    let brace_open = follows.unwrap();
                    // Find matching `}` of the function body
                    let mut bd = 1i32;
                    let mut k = brace_open + 1;
                    while k < toks.len() && bd > 0 {
                        if !toks[k].is_pp_line && toks[k].kind == TokKind::Punct {
                            if toks[k].text == "{" {
                                bd += 1;
                            } else if toks[k].text == "}" {
                                bd -= 1;
                                if bd == 0 {
                                    break;
                                }
                            }
                        }
                        k += 1;
                    }
                    out.push_str(" {");
                    emit_range(
                        &toks,
                        brace_open + 1,
                        k,
                        &fn_sigs,
                        &next_body_params,
                        stage_custom_mask,
                        &mut out,
                    );
                    if k < toks.len() {
                        out.push('}');
                        i = k + 1;
                    } else {
                        i = k;
                    }
                    continue;
                } else {
                    i = close_i + 1;
                    continue;
                }
            }
        }

        // Inside any other function body (e.g., `main()` or non-sampler helpers), lower calls to
        // sampler-param functions!
        if brace_depth > 0
            && toks[i].kind == TokKind::Ident
            && let Some(open_i) = next_sig(&toks, i + 1)
            && toks[open_i].kind == TokKind::Punct
            && toks[open_i].text == "("
            && let Some(close_i) = find_close_paren(&toks, open_i)
        {
            let args = split_top_commas(&toks, open_i + 1, close_i);
            if fn_sigs.contains_key(&(toks[i].text.clone(), args.len())) {
                emit_range(
                    &toks,
                    i,
                    close_i + 1,
                    &fn_sigs,
                    &active_params,
                    stage_custom_mask,
                    &mut out,
                );
                i = close_i + 1;
                continue;
            }
        }

        if toks[i].kind == TokKind::Punct {
            if toks[i].text == "{" {
                brace_depth += 1;
            } else if toks[i].text == "}" {
                brace_depth = (brace_depth - 1).max(0);
                if body_end_depth == Some(brace_depth) {
                    active_params.clear();
                    body_end_depth = None;
                }
            }
        }
        out.push_str(&toks[i].text);
        i += 1;
    }
    out
}

fn is_builtin_optifine_uniform_decl(trimmed: &str) -> bool {
    let body = trimmed.trim_start_matches("uniform ").trim_end_matches(';').trim();
    let toks: Vec<&str> = body.split_whitespace().collect();
    let mut idx = 0usize;
    while idx < toks.len() && matches!(toks[idx], "highp" | "mediump" | "lowp") {
        idx += 1;
    }
    if idx + 1 >= toks.len() {
        return false;
    }
    let ty = toks[idx];
    if ty.starts_with("sampler") || ty.starts_with("isampler") || ty.starts_with("usampler") {
        return true;
    }
    let names_str = toks[idx + 1..].join(" ");
    names_str.split(',').all(|part| {
        let name = part
            .split(['=', '['])
            .next()
            .unwrap_or("")
            .trim();
        is_known_optifine_uniform_name(name)
    })
}

fn is_known_optifine_uniform_name(name: &str) -> bool {
    matches!(
        name,
        "gbufferModelView"
            | "gbufferModelViewInverse"
            | "gbufferProjection"
            | "gbufferProjectionInverse"
            | "gbufferPreviousModelView"
            | "gbufferPreviousProjection"
            | "shadowModelView"
            | "shadowModelViewInverse"
            | "shadowProjection"
            | "shadowProjectionInverse"
            | "modelViewMatrix"
            | "modelViewMatrixInverse"
            | "modelViewProjectionMatrix"
            | "projectionMatrix"
            | "projectionMatrixInverse"
            | "normalMatrix"
            | "chunkOffset"
            | "cameraPosition"
            | "cameraPositionInt"
            | "cameraPositionFract"
            | "previousCameraPosition"
            | "previousCameraPositionInt"
            | "previousCameraPositionFract"
            | "relativeEyePosition"
            | "cloudHeight"
            | "eyeAltitude"
            | "darknessFactor"
            | "darknessLightFactor"
            | "playerMood"
            | "biome_precipitation"
            | "biome_category"
            | "centerDepthSmooth"
            | "sunPosition"
            | "moonPosition"
            | "shadowLightPosition"
            | "upPosition"
            | "sunAngle"
            | "shadowAngle"
            | "rainStrength"
            | "thunderStrength"
            | "wetness"
            | "dryness"
            | "skyColor"
            | "fogColor"
            | "fogDensity"
            | "fogStart"
            | "fogEnd"
            | "fogMode"
            | "fogShape"
            | "near"
            | "far"
            | "viewWidth"
            | "viewHeight"
            | "aspectRatio"
            | "frameTime"
            | "frameTimeSmooth"
            | "frameTimeCounter"
            | "framemod2"
            | "framemod4"
            | "framemod8"
            | "framemod600"
            | "eyeBrightnessM"
            | "eyeBrightnessM2"
            | "rainFactor"
            | "isEyeInCave"
            | "inDry"
            | "inRainy"
            | "inSnowy"
            | "starter"
            | "velocity"
            | "maxBlindnessDarkness"
            | "eyePosition"
            | "playerLookVector"
            | "lightningBoltPosition"
            | "currentRenderedItemId"
            | "heavyFog"
            | "isElytraFlying"
            | "inNetherWastes"
            | "inCrimsonForest"
            | "inWarpedForest"
            | "inBasaltDeltas"
            | "inSoulValley"
            | "inPaleGarden"
            | "inSulfurCaves"
            | "inIceCaves"
            | "nightVision"
            | "blindness"
            | "screenBrightness"
            | "alphaTestRef"
            | "entityColor"
            | "atlasSize"
            | "worldTime"
            | "worldDay"
            | "moonPhase"
            | "frameCounter"
            | "eyeBrightness"
            | "eyeBrightnessSmooth"
            | "heldItemId"
            | "heldBlockLightValue"
            | "heldItemId2"
            | "heldBlockLightValue2"
            | "isEyeInWater"
            | "hideGUI"
            | "entityId"
            | "blockEntityId"
            | "renderStage"
            | "shadowMapResolution"
            | "shadowDistance"
            | "texture"
            | "gtexture"
            | "tex"
            | "lightmap"
            | "normals"
            | "specular"
            | "noisetex"
            | "shadowtex0"
            | "shadowtex1"
            | "shadow"
            | "watershadow"
            | "shadowcolor0"
            | "shadowcolor"
            | "shadowcolor1"
            | "depthtex0"
            | "depthtex1"
            | "depthtex2"
            | "gdepthtex"
            | "colortex0"
            | "colortex1"
            | "colortex2"
            | "colortex3"
            | "colortex4"
            | "colortex5"
            | "colortex6"
            | "colortex7"
            | "gcolor"
            | "gdepth"
            | "gnormal"
            | "composite"
            | "gaux1"
            | "gaux2"
            | "gaux3"
            | "gaux4"
    )
}

fn convert_unknown_uniform_to_global(trimmed: &str) -> Option<String> {
    let body = trimmed.trim_start_matches("uniform ").trim_end_matches(';').trim();
    let toks: Vec<&str> = body.split_whitespace().collect();
    if toks.len() < 2 {
        return None;
    }
    let mut idx = 0usize;
    while idx < toks.len() && matches!(toks[idx], "highp" | "mediump" | "lowp") {
        idx += 1;
    }
    if idx + 1 >= toks.len() {
        return None;
    }
    let ty = toks[idx];
    if !is_glsl_value_type(ty) {
        return None;
    }
    let names_str = toks[idx + 1..].join(" ");
    let mut decls = Vec::new();
    for part in names_str.split(',') {
        let name = part.split(['=', '[']).next().unwrap_or("").trim();
        if is_ident(name) && !is_known_optifine_uniform_name(name) {
            // Use non-`const` private global (preserving explicit default initializer if present)
            // so expressions like `0.06666 / customUniform` never trigger compile-time div-by-zero
            // `Float literal is infinite` errors in `naga`!
            if let Some((_, init)) = part.split_once('=')
                && !init.trim().is_empty()
            {
                decls.push(format!("{ty} {name} = {};", init.trim()));
            } else {
                decls.push(format!("{ty} {name} = {ty}(0);"));
            }
        }
    }
    if decls.is_empty() {
        None
    } else {
        Some(decls.join("\n"))
    }
}

fn is_builtin_optifine_attribute_decl(trimmed: &str) -> bool {
    let body = if let Some(rest) = trimmed.strip_prefix("attribute ") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("in ") {
        rest
    } else if trimmed.starts_with("layout")
        && let Some(pos) = trimmed.find(" in ")
    {
        &trimmed[pos + 4..]
    } else {
        trimmed
    };
    let toks: Vec<&str> = body.trim_end_matches(';').split_whitespace().collect();
    if toks.len() < 2 {
        return false;
    }
    let name = toks.last().copied().unwrap_or("");
    matches!(
        name,
        "mc_Entity"
            | "mc_midTexCoord"
            | "at_tangent"
            | "at_midBlock"
            | "at_velocity"
            | "vaPosition"
            | "vaUV0"
            | "vaUV1"
            | "vaUV2"
            | "vaColor"
            | "vaNormal"
    )
}

#[allow(clippy::too_many_arguments)]
fn rewrite_glsl_tokens(
    src: &str,
    is_vertex: bool,
    frag_out_count: usize,
    has_explicit_frag_outs: bool,
    uses_fog_frag: bool,
    uses_legacy_color: bool,
    uses_legacy_tc0: bool,
    shadow_hw_filtering: bool,
    shadow_compare_samplers: &HashSet<String>,
    non_mip_colortex_mask: u16,
) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len() + 256);
    let mut i = 0usize;
    let mut prev_non_ws: Option<u8> = None;
    let mut pending_lod_close: Vec<usize> = Vec::new();
    let is_unconditionally_1mip = |name: &str| {
        if matches!(
            name,
            "depthtex0"
                | "depthtex1"
                | "depthtex2"
                | "gdepthtex"
                | "shadowcolor"
                | "shadowcolor0"
                | "shadowcolor1"
                | "noisetex"
                | "shadowtex0"
                | "shadowtex1"
                | "shadow"
                | "watershadow"
        ) {
            return true;
        }
        let ct_idx: Option<u32> = match name {
            "colortex0" | "gcolor" => Some(0),
            "colortex1" | "gdepth" => Some(1),
            "colortex2" | "gnormal" => Some(2),
            "colortex3" | "composite" => Some(3),
            "colortex4" | "gaux1" => Some(4),
            "colortex5" | "gaux2" => Some(5),
            "colortex6" | "gaux3" => Some(6),
            "colortex7" | "gaux4" => Some(7),
            "colortex8" => Some(8),
            "colortex9" => Some(9),
            "colortex10" => Some(10),
            "colortex11" => Some(11),
            "colortex12" => Some(12),
            "colortex13" => Some(13),
            "colortex14" => Some(14),
            "colortex15" => Some(15),
            _ => None,
        };
        ct_idx.is_some_and(|idx| ((non_mip_colortex_mask >> idx) & 1) != 0)
    };
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &src[start..i];
            if prev_non_ws == Some(b'.') {
                // Member access (e.g. `s.texture`, `s.shadow`): never rewrite as a global sampler/built-in!
                out.push_str(ident);
                prev_non_ws = bytes[i - 1].into();
                continue;
            }
            // Peek next non-whitespace byte
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let next_ch = bytes.get(j).copied();

            match ident {
                // `texture` used as a sampler identifier (NOT `texture(...)` function call!)
                "texture" if next_ch != Some(b'(') => {
                    out.push_str("gtexture");
                }
                // Modern GLSL 330/450 `texture(shadowtex0, vec3)` / `textureProj` / `textureLod`
                // / `textureGrad` (and legacy `texture2D*` forms) on `uniform sampler2DShadow`
                // declarations (BSL v8.4+, Complementary Reimagined, Solas, Photon!)
                "texture"
                | "textureProj"
                | "textureLod"
                | "textureGrad"
                | "texture2D"
                | "texture2DProj"
                | "texture2DLod"
                | "texture2DGrad"
                | "texture2DGradARB"
                    if !shadow_compare_samplers.is_empty() && next_ch == Some(b'(') =>
                {
                    if let Some(close) = find_matching_paren(bytes, j)
                        && let Some((arg0, rest)) = split_top_level_two_args(&src[j + 1..close])
                        && shadow_compare_samplers.contains(arg0.trim())
                    {
                        let tex_ident = match arg0.trim() {
                            "shadowtex0" | "shadow" => Some("_of_t_shadowtex0"),
                            "shadowtex1" | "watershadow" => Some("_of_t_shadowtex1"),
                            _ => None,
                        };
                        if let Some(tname) = tex_ident {
                            let coord = if matches!(
                                ident,
                                "textureLod"
                                    | "texture2DLod"
                                    | "textureGrad"
                                    | "texture2DGrad"
                                    | "texture2DGradARB"
                            ) {
                                split_top_level_two_args(rest)
                                    .map(|(c, _)| c.trim())
                                    .unwrap_or(rest.trim())
                            } else {
                                rest.trim()
                            };
                            if matches!(ident, "textureProj" | "texture2DProj") {
                                out.push_str("textureLod(sampler2DShadow(");
                                out.push_str(tname);
                                out.push_str(", _of_s_shadow), ((");
                                out.push_str(coord);
                                out.push_str(").xyz / (");
                                out.push_str(coord);
                                out.push_str(").w), 0.0)");
                            } else {
                                out.push_str("textureLod(sampler2DShadow(");
                                out.push_str(tname);
                                out.push_str(", _of_s_shadow), (");
                                out.push_str(coord);
                                out.push_str("), 0.0)");
                            }
                            i = close + 1;
                        } else {
                            out.push_str(if matches!(ident, "texture2D" | "texture3D" | "textureCube") {
                                "texture"
                            } else {
                                ident
                            });
                        }
                    } else if matches!(ident, "texture" | "texture2D")
                        && let Some(close) = find_matching_paren(bytes, j)
                        && let Some((arg0, rest)) = split_top_level_two_args(&src[j + 1..close])
                        && split_top_level_two_args(rest).is_none()
                        && is_unconditionally_1mip(arg0.trim())
                    {
                        out.push_str("textureLod");
                        pending_lod_close.push(close);
                    } else {
                        out.push_str(if matches!(ident, "texture2D" | "texture3D" | "textureCube") {
                            "texture"
                        } else {
                            ident
                        });
                    }
                }
                // Explicit-LOD `textureLod(..., 0.0)` for strictly 1-mip built-in samplers
                // (`depthtex0..2`, `noisetex`, `shadowcolor0..1`, non-compare `shadowtex0..1`):
                // mathematically identical to `texture(...)` (mipLevels == 1) while emitting
                // `OpImageSampleExplicitLod` to avoid quad-derivative stalls inside raymarch loops!
                "texture" | "texture2D" if next_ch == Some(b'(') => {
                    if let Some(close) = find_matching_paren(bytes, j)
                        && let Some((arg0, rest)) = split_top_level_two_args(&src[j + 1..close])
                        && split_top_level_two_args(rest).is_none()
                        && is_unconditionally_1mip(arg0.trim())
                    {
                        out.push_str("textureLod");
                        pending_lod_close.push(close);
                    } else {
                        out.push_str("texture");
                    }
                }
                // Legacy GLSL 120 `texture3D(...)` / `textureCube(...)` calls
                "texture3D" | "textureCube" if next_ch == Some(b'(') => {
                    out.push_str("texture");
                }
                // `gl_TextureMatrix[expr]` -> `_of_get_texture_matrix(expr)`
                "gl_TextureMatrix" if next_ch == Some(b'[') => {
                    if let Some(close) = find_matching_bracket(bytes, j) {
                        let inner = &src[j + 1..close];
                        out.push_str("_of_get_texture_matrix(");
                        out.push_str(inner);
                        out.push(')');
                        i = close + 1;
                    } else {
                        out.push_str(ident);
                    }
                }
                // `gl_TexCoord[0]` / `gl_TexCoord[1]` -> `_of_v_texcoord0` / `_of_v_texcoord1`
                "gl_TexCoord" if uses_legacy_tc0 && next_ch == Some(b'[') => {
                    if let Some(close) = find_matching_bracket(bytes, j) {
                        let inner = src[j + 1..close].trim();
                        if inner == "1" {
                            out.push_str("_of_v_texcoord1");
                        } else {
                            out.push_str("_of_v_texcoord0");
                        }
                        i = close + 1;
                    } else {
                        out.push_str(ident);
                    }
                }
                "gl_FogFragCoord" if uses_fog_frag => {
                    out.push_str("_of_v_fog_frag_coord");
                }
                "gl_FrontColor" if uses_legacy_color => {
                    out.push_str("_of_v_front_color");
                }
                "gl_Color" if !is_vertex && uses_legacy_color => {
                    out.push_str("_of_v_front_color");
                }
                "gl_FragColor" if !is_vertex && !has_explicit_frag_outs => {
                    out.push_str("_of_frag_out_0");
                }
                "gl_FragData" if !is_vertex && !has_explicit_frag_outs && next_ch == Some(b'[') => {
                    if let Some(close) = find_matching_bracket(bytes, j) {
                        let idx = src[j + 1..close]
                            .trim()
                            .parse::<usize>()
                            .unwrap_or(0)
                            .min(frag_out_count.saturating_sub(1));
                        out.push_str(&format!("_of_frag_out_{idx}"));
                        i = close + 1;
                    } else {
                        out.push_str(ident);
                    }
                }
                // Rewrite `textureSize(shadowtex0|shadowtex1|shadow|watershadow, lod)` directly
                // to the exact shadow map resolution uniform so shaders combining `shadow2D(shadowtex0, ...)`
                // (`sampler2DShadow`) and `textureSize(shadowtex0, 0)` (`sampler2D`) never conflict in `naga`!
                "textureSize" if next_ch == Some(b'(') => {
                    if let Some(close) = find_matching_paren(bytes, j)
                        && let Some((arg0, lod)) = split_top_level_two_args(&src[j + 1..close])
                    {
                        let trimmed_arg0 = arg0.trim();
                        if matches!(
                            trimmed_arg0,
                            "shadowtex0" | "shadowtex1" | "shadow" | "watershadow"
                        ) {
                            let lod_t = lod.trim();
                            if lod_t == "0" {
                                out.push_str("ivec2(int(of_u.u_atlasAndShadow.z))");
                            } else {
                                out.push_str("max(ivec2(int(of_u.u_atlasAndShadow.z)) >> int(");
                                out.push_str(lod_t);
                                out.push_str("), ivec2(1))");
                            }
                            i = close + 1;
                        } else {
                            out.push_str(ident);
                        }
                    } else {
                        out.push_str(ident);
                    }
                }
                // True Vulkan hardware bilinear PCF (`OpImageSampleDrefImplicitLod`) for
                // `shadow2D`/`shadow2DLod`/`shadow2DProj`/`shadow2DProjLod` (also covers lowered
                // `sampler2DShadow(...)` helper parameters and `uniform sampler2DShadow` even when
                // `shadowHardwareFiltering` is false!).
                "shadow2D" | "shadow2DLod" | "shadow2DProj" | "shadow2DProjLod"
                    if !is_vertex && next_ch == Some(b'(') =>
                {
                    if let Some(close) = find_matching_paren(bytes, j)
                        && let Some((arg0, rest)) = split_top_level_two_args(&src[j + 1..close])
                    {
                        let trimmed_arg0 = arg0.trim();
                        let is_lowered_sh = trimmed_arg0.starts_with("sampler2DShadow(");
                        let is_decl_sh = shadow_compare_samplers.contains(trimmed_arg0);
                        let tex_ident = if shadow_hw_filtering || is_decl_sh {
                            match trimmed_arg0 {
                                "shadowtex0" | "shadow" => Some("_of_t_shadowtex0"),
                                "shadowtex1" | "watershadow" => Some("_of_t_shadowtex1"),
                                _ => None,
                            }
                        } else {
                            None
                        };
                        if tex_ident.is_some() || is_lowered_sh {
                            let coord = if matches!(ident, "shadow2DLod" | "shadow2DProjLod") {
                                split_top_level_two_args(rest)
                                    .map(|(c, _)| c.trim())
                                    .unwrap_or(rest.trim())
                            } else {
                                rest.trim()
                            };
                            out.push_str("vec4(textureLod(");
                            if let Some(tname) = tex_ident {
                                out.push_str("sampler2DShadow(");
                                out.push_str(tname);
                                out.push_str(", _of_s_shadow)");
                            } else {
                                out.push_str(trimmed_arg0);
                            }
                            if matches!(ident, "shadow2DProj" | "shadow2DProjLod") {
                                out.push_str(", ((");
                                out.push_str(coord);
                                out.push_str(").xyz / (");
                                out.push_str(coord);
                                out.push_str(").w), 0.0))");
                            } else {
                                out.push_str(", (");
                                out.push_str(coord);
                                out.push_str("), 0.0))");
                            }
                            i = close + 1;
                        } else {
                            out.push_str(ident);
                        }
                    } else {
                        out.push_str(ident);
                    }
                }
                _ => out.push_str(ident),
            }
            prev_non_ws = bytes[i - 1].into();
        } else {
            while pending_lod_close.last() == Some(&i) {
                pending_lod_close.pop();
                out.push_str(", 0.0");
            }
            out.push(b as char);
            if !b.is_ascii_whitespace() {
                prev_non_ws = Some(b);
            }
            i += 1;
        }
    }
    out
}

/// Because `targets.rs` zero-copy aliases `shadowtex1` directly onto `shadowtex0.view`,
/// collapse `_of_t_shadowtex1` / `shadowtex1` / `watershadow` onto `_of_t_shadowtex0` /
/// `shadowtex0` whenever BOTH bindings are used in this stage AND share the exact same
/// Naga image class (either both exclusively compare-sampled via `_of_s_shadow`, or both
/// exclusively non-compare sampled via `_of_s_nearest`).
fn alias_shadowtex1_to_shadowtex0_if_compatible(src: &str) -> String {
    if !src.contains("shadowtex1") && !src.contains("watershadow") {
        return src.to_string();
    }
    let s0_cmp = src.contains("_of_t_shadowtex0, _of_s_shadow");
    let s1_cmp = src.contains("_of_t_shadowtex1, _of_s_shadow");
    let mut s0_reg = src.contains("_of_t_shadowtex0, _of_s_nearest");
    let mut s1_reg = src.contains("_of_t_shadowtex1, _of_s_nearest");
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut prev_non_ws: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if prev_non_ws != Some(b'.') {
                match &src[start..i] {
                    "shadowtex0" | "shadow" => s0_reg = true,
                    "shadowtex1" | "watershadow" => s1_reg = true,
                    _ => {}
                }
            }
            prev_non_ws = Some(bytes[i - 1]);
        } else {
            if !b.is_ascii_whitespace() {
                prev_non_ws = Some(b);
            }
            i += 1;
        }
    }
    let uses_s0 = s0_cmp || s0_reg;
    let uses_s1 = s1_cmp || s1_reg;
    if !(uses_s0 && uses_s1) {
        return src.to_string();
    }
    let merged_cmp = s0_cmp || s1_cmp;
    let merged_reg = s0_reg || s1_reg;
    if merged_cmp && merged_reg {
        return src.to_string();
    }
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let mut prev_non_ws: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            out.push_str(&src[start..i]);
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push_str(&src[start..i]);
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &src[start..i];
            if prev_non_ws != Some(b'.') {
                match ident {
                    "_of_t_shadowtex1" => out.push_str("_of_t_shadowtex0"),
                    "shadowtex1" | "watershadow" => out.push_str("shadowtex0"),
                    _ => out.push_str(ident),
                }
            } else {
                out.push_str(ident);
            }
            prev_non_ws = Some(bytes[i - 1]);
        } else {
            out.push(b as char);
            if !b.is_ascii_whitespace() {
                prev_non_ws = Some(b);
            }
            i += 1;
        }
    }
    out
}

fn find_matching_paren(bytes: &[u8], open_idx: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut k = open_idx;
    while k < bytes.len() {
        if bytes[k] == b'(' {
            depth += 1;
        } else if bytes[k] == b')' {
            depth -= 1;
            if depth == 0 {
                return Some(k);
            }
        }
        k += 1;
    }
    None
}

fn split_top_level_two_args(inner: &str) -> Option<(&str, &str)> {
    let bytes = inner.as_bytes();
    let mut depth = 0i32;
    for (idx, &b) in bytes.iter().enumerate() {
        match b {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b',' if depth == 0 => {
                return Some((&inner[..idx], &inner[idx + 1..]));
            }
            _ => {}
        }
    }
    None
}

fn find_matching_bracket(bytes: &[u8], open_idx: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut k = open_idx;
    while k < bytes.len() {
        if bytes[k] == b'[' {
            depth += 1;
        } else if bytes[k] == b']' {
            depth -= 1;
            if depth == 0 {
                return Some(k);
            }
        }
        k += 1;
    }
    None
}

fn collect_defined_macro_names(src: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in src.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("#define") {
            let rest = rest.trim_start();
            let end = rest
                .find(|c: char| c.is_ascii_whitespace() || c == '(')
                .unwrap_or(rest.len());
            if end > 0 {
                names.push(rest[..end].to_string());
            }
        }
    }
    names
}

fn rename_main_function(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len() + 16);
    let mut i = 0usize;
    let mut brace_depth = 0i32;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            brace_depth += 1;
        } else if bytes[i] == b'}' {
            brace_depth -= 1;
        }
        if brace_depth == 0 && bytes[i..].starts_with(b"main") {
            let prev_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let after = i + 4;
            let next_ok =
                after >= bytes.len() || !(bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_');
            if prev_ok && next_ok {
                // Verify followed by `(`
                let mut j = after;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if bytes.get(j) == Some(&b'(') {
                    out.push_str("_of_user_main");
                    i = after;
                    continue;
                }
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

/// Parses Vulkan GLSL `450` via `naga::front::glsl` and compiles to validated SPIR-V bytecode.
pub fn compile_glsl450_to_spv(
    glsl_src: &str,
    stage: naga::ShaderStage,
) -> Result<Vec<u32>, String> {
    let mut frontend = naga::front::glsl::Frontend::default();
    let opts = naga::front::glsl::Options::from(stage);
    let module = frontend.parse(&opts, glsl_src).map_err(|errs| {
        let mut msg = String::new();
        for e in errs.errors.iter().take(6) {
            if !msg.is_empty() {
                msg.push_str("; ");
            }
            let loc_hint = e
                .meta
                .to_range()
                .map(|r| {
                    let start = r.start.min(glsl_src.len());
                    let end = r.end.min(glsl_src.len());
                    let line_no = glsl_src[..start].bytes().filter(|&b| b == b'\n').count() + 1;
                    let line_start = glsl_src[..start].rfind('\n').map_or(0, |p| p + 1);
                    let line_end = glsl_src[start..]
                        .find('\n')
                        .map_or(glsl_src.len(), |p| start + p);
                    let snippet: String = glsl_src[line_start..line_end].trim().chars().take(96).collect();
                    let tok = glsl_src.get(start..end).unwrap_or("");
                    format!(" [L{line_no} `{tok}` in `{snippet}`]")
                })
                .unwrap_or_default();
            msg.push_str(&format!("{:?}{}", e.kind, loc_hint));
        }
        msg
    })?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|e| format!("naga validate: {e}"))?;

    let spv_opts = naga::back::spv::Options {
        lang_version: (1, 0),
        flags: naga::back::spv::WriterFlags::FORCE_POINT_SIZE,
        bounds_check_policies: naga::proc::BoundsCheckPolicies {
            index: naga::proc::BoundsCheckPolicy::Unchecked,
            buffer: naga::proc::BoundsCheckPolicy::Unchecked,
            image_load: naga::proc::BoundsCheckPolicy::Unchecked,
            binding_array: naga::proc::BoundsCheckPolicy::Unchecked,
        },
        ..Default::default()
    };
    naga::back::spv::write_vec(&module, &info, &spv_opts, None)
        .map_err(|e| format!("naga spv write: {e}"))
}

#[allow(clippy::too_many_arguments)]
fn compute_program_cache_key(
    pack_hash: u64,
    options_hash: u64,
    stem: &str,
    vkind_tag: u8,
    draw_buffers: &[u8],
    frag_out_locs: &[u32],
    shadow_hw: bool,
    stage_custom_mask: u16,
    alpha_test: f32,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ COMPILER_CACHE_VERSION;
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(&mut h, pack_hash);
    mix(&mut h, options_hash);
    // Mix vertex & UBO struct ABI sizes directly into the cache key so any future struct layout
    // change automatically invalidates stale `.spvbin` disk binaries!
    mix(&mut h, std::mem::size_of::<crate::GpuTerrainVertex>() as u64);
    mix(&mut h, std::mem::size_of::<crate::EntityVertex>() as u64);
    mix(&mut h, std::mem::size_of::<crate::ParticleVertex>() as u64);
    mix(&mut h, std::mem::size_of::<crate::LineVertex>() as u64);
    mix(&mut h, std::mem::size_of::<super::OptifineFrameUniforms>() as u64);
    mix(&mut h, u64::from(vkind_tag));
    mix(&mut h, u64::from(shadow_hw));
    mix(&mut h, u64::from(stage_custom_mask));
    mix(&mut h, u64::from(alpha_test.to_bits()));
    for &b in stem.as_bytes() {
        mix(&mut h, u64::from(b));
    }
    mix(&mut h, 0xff);
    for &d in draw_buffers {
        mix(&mut h, u64::from(d));
    }
    mix(&mut h, 0xfe);
    for &loc in frag_out_locs {
        mix(&mut h, u64::from(loc));
    }
    h
}

fn try_load_cached_spv(cache_dir: &Path, key: u64) -> Option<(Vec<u32>, Vec<u32>)> {
    let p = cache_dir.join(format!("{key:016x}.spvbin"));
    let bytes = std::fs::read(&p).ok()?;
    if bytes.len() < 12 || &bytes[0..4] != b"HSPV" {
        return None;
    }
    let v_words = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
    let f_words = u32::from_le_bytes(bytes[8..12].try_into().ok()?) as usize;
    if bytes.len() != 12 + (v_words + f_words) * 4 {
        return None;
    }
    let mut vs = Vec::with_capacity(v_words);
    let mut off = 12usize;
    for _ in 0..v_words {
        vs.push(u32::from_le_bytes(bytes[off..off + 4].try_into().ok()?));
        off += 4;
    }
    let mut fs = Vec::with_capacity(f_words);
    for _ in 0..f_words {
        fs.push(u32::from_le_bytes(bytes[off..off + 4].try_into().ok()?));
        off += 4;
    }
    Some((vs, fs))
}

fn store_cached_spv(
    cache_dir: &Path,
    key: u64,
    vs: &[u32],
    fs: &[u32],
) -> std::io::Result<()> {
    std::fs::create_dir_all(cache_dir)?;
    let p = cache_dir.join(format!("{key:016x}.spvbin"));
    let mut buf = Vec::with_capacity(12 + (vs.len() + fs.len()) * 4);
    buf.extend_from_slice(b"HSPV");
    buf.extend_from_slice(&(vs.len() as u32).to_le_bytes());
    buf.extend_from_slice(&(fs.len() as u32).to_le_bytes());
    for &w in vs {
        buf.extend_from_slice(&w.to_le_bytes());
    }
    for &w in fs {
        buf.extend_from_slice(&w.to_le_bytes());
    }
    std::fs::write(&p, buf)
}
