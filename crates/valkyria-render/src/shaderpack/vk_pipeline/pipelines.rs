//! Vulkan render pass construction, vertex input layouts, and deduplicated
//! graphics pipeline builders for OptiFine / Iris shaderpack stages.

use super::VkStageProgram;
use crate::shaderpack::{BufferConfig, CompiledProgram, MAX_COLORTEX, ShaderProgramId};
use crate::{EntityVertex, GpuTerrainVertex, LineVertex, ParticleVertex};
use ash::vk;

fn create_shader_module_spv(
    device: &ash::Device,
    spv: &[u32],
    label: &str,
) -> Result<vk::ShaderModule, String> {
    unsafe {
        device
            .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(spv), None)
            .map_err(|e| format!("create {label} module: {e:?}"))
    }
}

#[inline]
fn shader_stage_info(
    stage: vk::ShaderStageFlags,
    module: vk::ShaderModule,
) -> vk::PipelineShaderStageCreateInfo<'static> {
    vk::PipelineShaderStageCreateInfo::default()
        .stage(stage)
        .module(module)
        .name(c"main")
}

/// Shared immutable Vulkan pipeline state across sibling pipelines in one shaderpack stage.
struct StagePipelineDefaults<'a> {
    viewport_state: vk::PipelineViewportStateCreateInfo<'a>,
    raster: vk::PipelineRasterizationStateCreateInfo<'a>,
    multisample: vk::PipelineMultisampleStateCreateInfo<'a>,
    dynamic_state: vk::PipelineDynamicStateCreateInfo<'a>,
    render_pass: vk::RenderPass,
}

impl<'a> StagePipelineDefaults<'a> {
    #[allow(clippy::too_many_arguments)]
    fn create(
        &self,
        device: &ash::Device,
        stages: &[vk::PipelineShaderStageCreateInfo<'_>],
        vertex_input: &vk::PipelineVertexInputStateCreateInfo<'_>,
        input_assembly: &vk::PipelineInputAssemblyStateCreateInfo<'_>,
        depth_stencil: &vk::PipelineDepthStencilStateCreateInfo<'_>,
        color_blend: &vk::PipelineColorBlendStateCreateInfo<'_>,
        layout: vk::PipelineLayout,
        label: &str,
    ) -> Result<vk::Pipeline, String> {
        let pipe_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(stages)
            .vertex_input_state(vertex_input)
            .input_assembly_state(input_assembly)
            .viewport_state(&self.viewport_state)
            .rasterization_state(&self.raster)
            .multisample_state(&self.multisample)
            .depth_stencil_state(depth_stencil)
            .color_blend_state(color_blend)
            .dynamic_state(&self.dynamic_state)
            .layout(layout)
            .render_pass(self.render_pass)
            .subpass(0)];
        unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipe_info, None)
                .map_err(|(_, e)| format!("create {label} pipeline: {e:?}"))
                .map(|v| v[0])
        }
    }
}

pub(super) fn build_vk_stage_program(
    device: &ash::Device,
    pipeline_layout: vk::PipelineLayout,
    dropped_block_pl: vk::PipelineLayout,
    particle_pl: vk::PipelineLayout,
    final_render_pass: vk::RenderPass,
    shared_render_pass: Option<(vk::RenderPass, &[u8])>,
    cfg: &BufferConfig,
    comp: &CompiledProgram,
) -> Result<VkStageProgram, String> {
    let vert_mod = create_shader_module_spv(device, &comp.vert_spv, &format!("VS ({:?})", comp.id))?;
    let frag_mod = create_shader_module_spv(device, &comp.frag_spv, &format!("FS ({:?})", comp.id))?;

    let (render_pass, clear_render_pass, owns_render_pass) = if comp.id == ShaderProgramId::Final {
        (final_render_pass, vk::RenderPass::null(), false)
    } else if let Some((shared_rp, _)) = shared_render_pass {
        (shared_rp, vk::RenderPass::null(), false)
    } else {
        let rp = create_stage_render_pass(device, cfg, comp.id, &comp.draw_buffers, false, false)?;
        let clear_rp = if matches!(
            comp.id,
            ShaderProgramId::GbuffersSkybasic | ShaderProgramId::GbuffersTerrain
        ) {
            create_stage_render_pass(device, cfg, comp.id, &comp.draw_buffers, true, false)?
        } else {
            vk::RenderPass::null()
        };
        (rp, clear_rp, true)
    };

    let stage_infos = [
        shader_stage_info(vk::ShaderStageFlags::VERTEX, vert_mod),
        shader_stage_info(vk::ShaderStageFlags::FRAGMENT, frag_mod),
    ];

    let (bindings, attrs) = vertex_input_for_stage(comp.id);
    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&bindings)
        .vertex_attribute_descriptions(&attrs);

    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);

    let (cull_mode, front_face) = match comp.id {
        ShaderProgramId::GbuffersTerrain
        | ShaderProgramId::GbuffersTerrainSolid
        | ShaderProgramId::GbuffersWater => (
            vk::CullModeFlags::BACK,
            vk::FrontFace::CLOCKWISE, // Positive-height OpenGL viewport flips winding!
        ),
        _ => (vk::CullModeFlags::NONE, vk::FrontFace::CLOCKWISE),
    };
    let dyn_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let defaults = StagePipelineDefaults {
        viewport_state: vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1),
        raster: vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(cull_mode)
            .front_face(front_face)
            .line_width(1.0),
        multisample: vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1),
        dynamic_state: vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyn_states),
        render_pass,
    };

    let (depth_test, depth_write, depth_op) = match comp.id {
        ShaderProgramId::Shadow
        | ShaderProgramId::GbuffersTerrain
        | ShaderProgramId::GbuffersTerrainSolid
        | ShaderProgramId::GbuffersEntities
        | ShaderProgramId::GbuffersBlock
        | ShaderProgramId::GbuffersHand
        | ShaderProgramId::GbuffersWater => (true, true, vk::CompareOp::LESS_OR_EQUAL),
        ShaderProgramId::GbuffersClouds | ShaderProgramId::GbuffersWeather => {
            (true, false, vk::CompareOp::LESS_OR_EQUAL)
        }
        _ => (false, false, vk::CompareOp::ALWAYS),
    };
    let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(depth_test)
        .depth_write_enable(depth_write)
        .depth_compare_op(depth_op);

    // Exact vanilla 1.8.9 `RenderGlobal.renderSky`: `sun.png` and `moon_phases.png` have opaque
    // black (`0,0,0,255`) outer padding and draw with additive `GL_SRC_ALPHA, GL_ONE` blending
    // (`GlStateManager.tryBlendFuncSeparate(770, 1, 1, 0)`) so the black square disappears cleanly!
    let additive_blend = comp.id == ShaderProgramId::GbuffersSkytextured;
    let alpha_blend = matches!(
        comp.id,
        ShaderProgramId::GbuffersWater
            | ShaderProgramId::GbuffersClouds
            | ShaderProgramId::GbuffersWeather
    );
    let blend_on = vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(true)
        .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
        .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .alpha_blend_op(vk::BlendOp::ADD)
        .color_write_mask(vk::ColorComponentFlags::RGBA);
    let blend_additive = vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(true)
        .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
        .dst_color_blend_factor(vk::BlendFactor::ONE)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(vk::BlendFactor::ZERO)
        .alpha_blend_op(vk::BlendOp::ADD)
        .color_write_mask(vk::ColorComponentFlags::RGBA);
    let blend_off = vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(false)
        .color_write_mask(vk::ColorComponentFlags::RGBA);
    let blend_skip = vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(false)
        .color_write_mask(vk::ColorComponentFlags::empty());

    let is_shadow_depth_only = comp.id == ShaderProgramId::Shadow && !cfg.uses_shadowcolor;
    let stage_written_atts = comp.draw_buffers.len().max(1);
    let blend_off_mask = cfg.stage_blend_off_mask.get(&comp.id).copied().unwrap_or(0);
    let blend_atts: Vec<vk::PipelineColorBlendAttachmentState> = if comp.id == ShaderProgramId::Final
    {
        vec![blend_off]
    } else if is_shadow_depth_only {
        Vec::new()
    } else if let Some((_, unified_dbs)) = shared_render_pass {
        // Unified remapped render pass: map each attachment `unified_dbs[i]` back to whether this
        // stage actually writes it (and whether it's primary `draw_buffers[0]` for alpha blending!).
        let primary_ct = comp.draw_buffers.first().copied().unwrap_or(0);
        unified_dbs
            .iter()
            .map(|&ct_idx| {
                if !comp.draw_buffers.contains(&ct_idx) {
                    blend_skip
                } else if comp.id == ShaderProgramId::GbuffersWeather && ct_idx != primary_ct {
                    blend_skip
                } else if additive_blend
                    && ct_idx == primary_ct
                    && ((blend_off_mask >> ct_idx) & 1) == 0
                {
                    blend_additive
                } else if alpha_blend
                    && ct_idx == primary_ct
                    && ((blend_off_mask >> ct_idx) & 1) == 0
                {
                    blend_on
                } else {
                    blend_off
                }
            })
            .collect()
    } else {
        (0..stage_written_atts)
            .map(|i| {
                let ct_idx = comp.draw_buffers.get(i).copied().unwrap_or(i as u8);
                if additive_blend && i == 0 && ((blend_off_mask >> ct_idx) & 1) == 0 {
                    blend_additive
                } else if alpha_blend && i == 0 && ((blend_off_mask >> ct_idx) & 1) == 0 {
                    blend_on
                } else if comp.id == ShaderProgramId::GbuffersWeather && i > 0 {
                    blend_skip
                } else {
                    blend_off
                }
            })
            .collect()
    };
    let color_att_count = blend_atts.len();
    let color_blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_atts);

    // Shared translucent/overlay depth + blend state (depth test ON, depth write OFF, blend att 0 only)
    let overlay_ds = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(true)
        .depth_write_enable(false)
        .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL);
    let overlay_blend_atts: Vec<vk::PipelineColorBlendAttachmentState> = (0..color_att_count)
        .map(|i| if i == 0 { blend_on } else { blend_skip })
        .collect();
    let overlay_cb =
        vk::PipelineColorBlendStateCreateInfo::default().attachments(&overlay_blend_atts);

    // Heavy forward-lit solid terrain G-buffer (e.g. Complementary, BSL, SEUS — `frag_spv >= 5000`
    // words; lightweight deferred packs like Vibrant are ~1800 words and skip Z-prepass!):
    // enable an automatic fragment-less depth-only Z-prepass (`extra_pipeline`) paired with
    // `CompareOp::EQUAL` + `depth_write = false` on the shading pass, eliminating 100% of solid
    // terrain fragment overdraw at 4x HW Z-rate with bit-exact pixel parity!
    let use_solid_z_prepass =
        comp.id == ShaderProgramId::GbuffersTerrainSolid && comp.frag_spv.len() >= 5000;
    let main_depth_stencil = if use_solid_z_prepass {
        vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(false)
            .depth_compare_op(vk::CompareOp::EQUAL)
    } else {
        depth_stencil
    };

    let pipeline = defaults.create(
        device,
        &stage_infos,
        &vertex_input,
        &input_assembly,
        &main_depth_stencil,
        &color_blend,
        pipeline_layout,
        &format!("graphics ({:?})", comp.id),
    )?;

    // Solid terrain shadow pipeline (CullModeFlags::BACK for closed opaque cubes):
    // - When `!uses_shadowcolor`: fragment-less depth-only (2x-4x HW Z-rate on RTX/RDNA!)
    // - When `uses_shadowcolor` & `extra_shadow_solid_frag_spv` is synthesized: zero-discard
    //   Early-Z colored-shadow pipeline (eliminates dead entity/alpha discards on solid terrain!).
    let mut shadow_solid_frag_mod = vk::ShaderModule::null();
    let shadow_solid_pipeline = if is_shadow_depth_only {
        let solid_defaults = StagePipelineDefaults {
            viewport_state: defaults.viewport_state,
            raster: defaults
                .raster
                .cull_mode(vk::CullModeFlags::BACK)
                .front_face(vk::FrontFace::CLOCKWISE),
            multisample: defaults.multisample,
            dynamic_state: defaults.dynamic_state,
            render_pass: defaults.render_pass,
        };
        solid_defaults.create(
            device,
            &stage_infos[..1],
            &vertex_input,
            &input_assembly,
            &depth_stencil,
            &color_blend,
            pipeline_layout,
            "shadow-solid depth-only",
        )?
    } else if comp.id == ShaderProgramId::Shadow
        && let Some(ref ssf_spv) = comp.extra_shadow_solid_frag_spv
    {
        shadow_solid_frag_mod =
            create_shader_module_spv(device, ssf_spv, "shadow-solid-color FS")?;
        let solid_stages = [
            shader_stage_info(vk::ShaderStageFlags::VERTEX, vert_mod),
            shader_stage_info(vk::ShaderStageFlags::FRAGMENT, shadow_solid_frag_mod),
        ];
        let solid_defaults = StagePipelineDefaults {
            viewport_state: defaults.viewport_state,
            raster: defaults
                .raster
                .cull_mode(vk::CullModeFlags::BACK)
                .front_face(vk::FrontFace::CLOCKWISE),
            multisample: defaults.multisample,
            dynamic_state: defaults.dynamic_state,
            render_pass: defaults.render_pass,
        };
        solid_defaults.create(
            device,
            &solid_stages,
            &vertex_input,
            &input_assembly,
            &depth_stencil,
            &color_blend,
            pipeline_layout,
            "shadow-solid early-z",
        )?
    } else {
        vk::Pipeline::null()
    };

    // Build optional secondary pipeline (`Shadow` EntityVertex caster, `GbuffersBasic` LINE_LIST,
    // or `GbuffersEntities` translucent EntityVertex alpha-blend)!
    let mut extra_vert_mod = vk::ShaderModule::null();
    let extra_pipeline = if comp.id == ShaderProgramId::Shadow
        && let Some(ref ent_spv) = comp.extra_entity_vert_spv
    {
        extra_vert_mod = create_shader_module_spv(device, ent_spv, "shadow-entity VS")?;
        let ent_stages = [
            shader_stage_info(vk::ShaderStageFlags::VERTEX, extra_vert_mod),
            shader_stage_info(vk::ShaderStageFlags::FRAGMENT, frag_mod),
        ];
        let (ebind, eattr) = vertex_input_for_stage(ShaderProgramId::GbuffersEntities);
        let ent_vi = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&ebind)
            .vertex_attribute_descriptions(&eattr);
        defaults.create(
            device,
            &ent_stages,
            &ent_vi,
            &input_assembly,
            &depth_stencil,
            &color_blend,
            pipeline_layout,
            "shadow-entity",
        )?
    } else if use_solid_z_prepass {
        let zpre_blend_atts = vec![blend_skip; color_att_count];
        let zpre_cb =
            vk::PipelineColorBlendStateCreateInfo::default().attachments(&zpre_blend_atts);
        defaults.create(
            device,
            &stage_infos[..1],
            &vertex_input,
            &input_assembly,
            &depth_stencil,
            &zpre_cb,
            pipeline_layout,
            "gbuffers_terrain_solid z-prepass",
        )?
    } else if comp.id == ShaderProgramId::GbuffersBasic {
        let line_ia = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::LINE_LIST);
        defaults.create(
            device,
            &stage_infos,
            &vertex_input,
            &line_ia,
            &overlay_ds,
            &overlay_cb,
            pipeline_layout,
            "gbuffers_basic line",
        )?
    } else if comp.id == ShaderProgramId::GbuffersEntities {
        defaults.create(
            device,
            &stage_infos,
            &vertex_input,
            &input_assembly,
            &overlay_ds,
            &overlay_cb,
            pipeline_layout,
            "gbuffers_entities translucent",
        )?
    } else {
        vk::Pipeline::null()
    };

    let additive_entity_pipeline = if comp.id == ShaderProgramId::GbuffersEntities {
        // A shared render pass can remap the main color target. Leave any
        // material, normal and auxiliary attachments completely untouched.
        let primary = comp.draw_buffers.first().copied().unwrap_or(0);
        let mut states = vec![blend_skip; color_att_count];
        let index = shared_render_pass.map_or(Some(0), |(_, attachments)| {
            attachments.iter().position(|&id| id == primary)
        });
        if let Some(state) = index.and_then(|i| states.get_mut(i)) {
            *state = blend_additive
                .src_alpha_blend_factor(vk::BlendFactor::ZERO)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE);
        }
        let additive_cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(&states);
        defaults.create(
            device, &stage_infos, &vertex_input, &input_assembly, &overlay_ds,
            &additive_cb, pipeline_layout, "gbuffers_entities additive",
        )?
    } else {
        vk::Pipeline::null()
    };

    // Build optional GPU-instanced `GpuEntityBoxInstance` pipelines (`Shadow` & `GbuffersEntities`)
    let mut box_vert_mod = vk::ShaderModule::null();
    let mut box_pipeline = vk::Pipeline::null();
    let mut box_translucent_pipeline = vk::Pipeline::null();
    if let Some(ref box_spv) = comp.extra_box_vert_spv {
        box_vert_mod =
            create_shader_module_spv(device, box_spv, &format!("gpu-box VS ({:?})", comp.id))?;
        let box_stages = [
            shader_stage_info(vk::ShaderStageFlags::VERTEX, box_vert_mod),
            shader_stage_info(vk::ShaderStageFlags::FRAGMENT, frag_mod),
        ];
        let (bbind, battr) = vertex_input_for_gpu_entity_box();
        let box_vi = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&bbind)
            .vertex_attribute_descriptions(&battr);
        box_pipeline = defaults.create(
            device,
            &box_stages,
            &box_vi,
            &input_assembly,
            &depth_stencil,
            &color_blend,
            pipeline_layout,
            &format!("gpu-box ({:?})", comp.id),
        )?;
        if comp.id == ShaderProgramId::GbuffersEntities {
            box_translucent_pipeline = defaults.create(
                device,
                &box_stages,
                &box_vi,
                &input_assembly,
                &overlay_ds,
                &overlay_cb,
                pipeline_layout,
                "gpu-box trans",
            )?;
        }
    }

    // Build optional GPU-instanced `GpuExtrudedItemInstance` pipeline (`Shadow` & `GbuffersEntities`)
    let mut extruded_vert_mod = vk::ShaderModule::null();
    let mut extruded_pipeline = vk::Pipeline::null();
    if let Some(ref ex_spv) = comp.extra_extruded_vert_spv {
        extruded_vert_mod = create_shader_module_spv(
            device,
            ex_spv,
            &format!("gpu-extruded VS ({:?})", comp.id),
        )?;
        let ex_stages = [
            shader_stage_info(vk::ShaderStageFlags::VERTEX, extruded_vert_mod),
            shader_stage_info(vk::ShaderStageFlags::FRAGMENT, frag_mod),
        ];
        let (ebind, eattr) = vertex_input_for_gpu_extruded_item();
        let ex_vi = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&ebind)
            .vertex_attribute_descriptions(&eattr);
        extruded_pipeline = defaults.create(
            device,
            &ex_stages,
            &ex_vi,
            &input_assembly,
            &depth_stencil,
            &color_blend,
            pipeline_layout,
            &format!("gpu-extruded ({:?})", comp.id),
        )?;
    }

    // Build optional GPU-instanced `GpuDroppedBlockInstance` pipeline (`Shadow` & `GbuffersEntities`)
    let mut dropped_block_vert_mod = vk::ShaderModule::null();
    let mut dropped_block_pipeline = vk::Pipeline::null();
    if let Some(ref db_spv) = comp.extra_dropped_block_vert_spv {
        dropped_block_vert_mod = create_shader_module_spv(
            device,
            db_spv,
            &format!("gpu-dropped-block VS ({:?})", comp.id),
        )?;
        let db_stages = [
            shader_stage_info(vk::ShaderStageFlags::VERTEX, dropped_block_vert_mod),
            shader_stage_info(vk::ShaderStageFlags::FRAGMENT, frag_mod),
        ];
        let db_vi = vk::PipelineVertexInputStateCreateInfo::default();
        dropped_block_pipeline = defaults.create(
            device,
            &db_stages,
            &db_vi,
            &input_assembly,
            &depth_stencil,
            &color_blend,
            dropped_block_pl,
            &format!("gpu-dropped-block ({:?})", comp.id),
        )?;
    }

    // Build optional GPU-instanced `GpuParticleInstance` pipeline (`GbuffersWeather`)
    let mut particle_vert_mod = vk::ShaderModule::null();
    let mut particle_pipeline = vk::Pipeline::null();
    if let Some(ref p_spv) = comp.extra_particle_vert_spv {
        particle_vert_mod =
            create_shader_module_spv(device, p_spv, &format!("gpu-particle VS ({:?})", comp.id))?;
        let p_stages = [
            shader_stage_info(vk::ShaderStageFlags::VERTEX, particle_vert_mod),
            shader_stage_info(vk::ShaderStageFlags::FRAGMENT, frag_mod),
        ];
        let p_vi = vk::PipelineVertexInputStateCreateInfo::default();
        particle_pipeline = defaults.create(
            device,
            &p_stages,
            &p_vi,
            &input_assembly,
            &depth_stencil,
            &color_blend,
            particle_pl,
            &format!("gpu-particle ({:?})", comp.id),
        )?;
    }

    Ok(VkStageProgram {
        draw_buffers: comp.draw_buffers.clone(),
        render_pass,
        clear_render_pass,
        owns_render_pass,
        pipeline,
        shadow_solid_pipeline,
        extra_pipeline,
        additive_entity_pipeline,
        box_pipeline,
        box_translucent_pipeline,
        extruded_pipeline,
        dropped_block_pipeline,
        particle_pipeline,
        vert_mod,
        extra_vert_mod,
        box_vert_mod,
        extruded_vert_mod,
        dropped_block_vert_mod,
        particle_vert_mod,
        shadow_solid_frag_mod,
        frag_mod,
    })
}

pub(super) fn create_stage_render_pass(
    device: &ash::Device,
    cfg: &BufferConfig,
    stage: ShaderProgramId,
    draw_buffers: &[u8],
    force_fast_clear: bool,
    unified_direct_read: bool,
) -> Result<vk::RenderPass, String> {
    let is_shadow = stage == ShaderProgramId::Shadow;
    let has_depth = is_shadow || !stage.is_fullscreen();
    let active_draw_buffers: &[u8] = if is_shadow && !cfg.uses_shadowcolor {
        &[]
    } else {
        draw_buffers
    };
    let is_fullscreen_ping_pong = stage.is_fullscreen() && stage != ShaderProgramId::Final;
    let has_prog_scale = is_fullscreen_ping_pong && cfg.program_scale.contains_key(&stage);
    let (min_db_sx, min_db_sy) = if is_fullscreen_ping_pong && active_draw_buffers.len() > 1 {
        let mut msx = f32::INFINITY;
        let mut msy = f32::INFINITY;
        for &b in active_draw_buffers {
            let (sx, sy) = cfg.colortex_scale[(b as usize).min(MAX_COLORTEX - 1)];
            msx = msx.min(sx);
            msy = msy.min(sy);
        }
        (msx, msy)
    } else {
        (f32::INFINITY, f32::INFINITY)
    };
    let is_shadow_direct = is_shadow;
    let is_unified_gbuf_clear = unified_direct_read && force_fast_clear && !is_shadow;
    let is_unified_pass4 = unified_direct_read && !force_fast_clear && !is_shadow;
    let color_final_layout =
        if is_fullscreen_ping_pong || is_shadow_direct || is_unified_gbuf_clear || is_unified_pass4
        {
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
        } else {
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
        };
    let depth_init_layout = if force_fast_clear || is_shadow {
        vk::ImageLayout::UNDEFINED
    } else if is_unified_pass4 {
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    } else {
        vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL
    };
    let depth_final_layout = if is_shadow_direct
        || is_unified_pass4
        || (is_unified_gbuf_clear && !cfg.uses_depthtex1)
    {
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    } else {
        vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL
    };

    let mut atts = Vec::with_capacity(active_draw_buffers.len() + usize::from(has_depth));
    let mut color_refs = Vec::with_capacity(active_draw_buffers.len());
    for (i, &buf_idx) in active_draw_buffers.iter().enumerate() {
        let bidx = (buf_idx as usize).min(MAX_COLORTEX - 1);
        let fmt = if is_shadow {
            vk::Format::R8G8B8A8_UNORM
        } else {
            cfg.colortex_formats[bidx].to_vk_format()
        };
        let (att_sx, att_sy) = cfg.colortex_scale[bidx];
        let att_is_subrect = has_prog_scale
            || (is_fullscreen_ping_pong
                && active_draw_buffers.len() > 1
                && (att_sx > min_db_sx + 1e-4 || att_sy > min_db_sy + 1e-4));
        let (att_load_op, att_init_layout) = if is_shadow {
            (vk::AttachmentLoadOp::CLEAR, vk::ImageLayout::UNDEFINED)
        } else if force_fast_clear {
            if cfg.colortex_clear[bidx] {
                (vk::AttachmentLoadOp::CLEAR, vk::ImageLayout::UNDEFINED)
            } else {
                (
                    vk::AttachmentLoadOp::LOAD,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                )
            }
        } else if is_fullscreen_ping_pong {
            if att_is_subrect {
                (
                    vk::AttachmentLoadOp::LOAD,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                )
            } else {
                (vk::AttachmentLoadOp::DONT_CARE, vk::ImageLayout::UNDEFINED)
            }
        } else if stage == ShaderProgramId::Final {
            (
                vk::AttachmentLoadOp::DONT_CARE,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            )
        } else if is_unified_pass4 {
            (
                vk::AttachmentLoadOp::LOAD,
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            )
        } else {
            (
                vk::AttachmentLoadOp::LOAD,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            )
        };
        atts.push(
            vk::AttachmentDescription::default()
                .format(fmt)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(att_load_op)
                .store_op(vk::AttachmentStoreOp::STORE)
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(att_init_layout)
                .final_layout(color_final_layout),
        );
        color_refs.push(
            vk::AttachmentReference::default()
                .attachment(i as u32)
                .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL),
        );
    }

    let depth_ref = vk::AttachmentReference::default()
        .attachment(active_draw_buffers.len() as u32)
        .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
    if has_depth {
        atts.push(
            vk::AttachmentDescription::default()
                .format(vk::Format::D32_SFLOAT)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(if is_shadow || force_fast_clear {
                    vk::AttachmentLoadOp::CLEAR
                } else {
                    vk::AttachmentLoadOp::LOAD
                })
                .store_op(vk::AttachmentStoreOp::STORE)
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(depth_init_layout)
                .final_layout(depth_final_layout),
        );
    }

    let mut sub = vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_refs);
    if has_depth {
        sub = sub.depth_stencil_attachment(&depth_ref);
    }
    let subpasses = [sub];
    let subpass_dep = |src_subpass: u32,
                       dst_subpass: u32,
                       src_stage: vk::PipelineStageFlags,
                       src_access: vk::AccessFlags,
                       dst_stage: vk::PipelineStageFlags,
                       dst_access: vk::AccessFlags| {
        vk::SubpassDependency::default()
            .src_subpass(src_subpass)
            .dst_subpass(dst_subpass)
            .src_stage_mask(src_stage)
            .src_access_mask(src_access)
            .dst_stage_mask(dst_stage)
            .dst_access_mask(dst_access)
    };
    let vs_tex_for_dst = if is_shadow_direct {
        cfg.vs_tex_uses_shadow
    } else if is_unified_gbuf_clear {
        cfg.stage_group_uses_vs_tex[2]
            || cfg.stage_group_uses_vs_tex[3]
            || cfg.stage_group_uses_vs_tex[4]
    } else if is_unified_pass4 {
        cfg.stage_group_uses_vs_tex[3] || cfg.stage_group_uses_vs_tex[4]
    } else if matches!(stage, ShaderProgramId::Deferred(_)) {
        cfg.stage_group_uses_vs_tex[2]
            || cfg.stage_group_uses_vs_tex[3]
            || cfg.stage_group_uses_vs_tex[4]
    } else if matches!(stage, ShaderProgramId::Composite(_)) {
        cfg.stage_group_uses_vs_tex[3] || cfg.stage_group_uses_vs_tex[4]
    } else {
        cfg.uses_vs_tex_sampling
    };
    let shader_src_stages = if cfg.uses_vs_tex_sampling {
        vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::VERTEX_SHADER
    } else {
        vk::PipelineStageFlags::FRAGMENT_SHADER
    };
    let shader_dst_stages = if vs_tex_for_dst {
        vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::VERTEX_SHADER
    } else {
        vk::PipelineStageFlags::FRAGMENT_SHADER
    };
    let depth_stages = vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
        | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
    let fs_deps = [
        subpass_dep(
            vk::SUBPASS_EXTERNAL,
            0,
            shader_src_stages
                | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                | vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE | vk::AccessFlags::TRANSFER_WRITE,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
        ),
        subpass_dep(
            0,
            vk::SUBPASS_EXTERNAL,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            shader_dst_stages
                | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                | vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::SHADER_READ
                | vk::AccessFlags::COLOR_ATTACHMENT_READ
                | vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                | vk::AccessFlags::TRANSFER_READ,
        ),
    ];
    let sh_deps = [
        subpass_dep(
            vk::SUBPASS_EXTERNAL,
            0,
            shader_src_stages
                | vk::PipelineStageFlags::TRANSFER
                | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS
                | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE
                | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            depth_stages | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE
                | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
        ),
        subpass_dep(
            0,
            vk::SUBPASS_EXTERNAL,
            depth_stages | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE
                | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            shader_dst_stages,
            vk::AccessFlags::SHADER_READ,
        ),
    ];
    let gbuf_clear_deps = [
        subpass_dep(
            vk::SUBPASS_EXTERNAL,
            0,
            shader_src_stages
                | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                | depth_stages
                | vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::SHADER_READ
                | vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE
                | vk::AccessFlags::TRANSFER_WRITE,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | depth_stages,
            vk::AccessFlags::COLOR_ATTACHMENT_READ
                | vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
        ),
        subpass_dep(
            0,
            vk::SUBPASS_EXTERNAL,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | depth_stages,
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            shader_dst_stages | vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_READ,
        ),
    ];
    let deps: &[vk::SubpassDependency] = if is_fullscreen_ping_pong {
        &fs_deps
    } else if is_shadow_direct {
        &sh_deps
    } else if is_unified_gbuf_clear || is_unified_pass4 {
        &gbuf_clear_deps
    } else if force_fast_clear {
        &gbuf_clear_deps[..1]
    } else {
        &[]
    };
    unsafe {
        device
            .create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&atts)
                    .subpasses(&subpasses)
                    .dependencies(deps),
                None,
            )
            .map_err(|e| format!("shaderpack create_render_pass({stage:?}): {e:?}"))
    }
}

#[inline]
const fn vtx_binding<T>(
    binding: u32,
    input_rate: vk::VertexInputRate,
) -> vk::VertexInputBindingDescription {
    vk::VertexInputBindingDescription {
        binding,
        stride: std::mem::size_of::<T>() as u32,
        input_rate,
    }
}

#[inline]
const fn vtx_attr(
    location: u32,
    binding: u32,
    format: vk::Format,
    offset: u32,
) -> vk::VertexInputAttributeDescription {
    vk::VertexInputAttributeDescription {
        location,
        binding,
        format,
        offset,
    }
}

fn vertex_input_for_gpu_entity_box(
) -> (Vec<vk::VertexInputBindingDescription>, Vec<vk::VertexInputAttributeDescription>) {
    (
        vec![vtx_binding::<valkyria_models::GpuEntityBoxInstance>(
            0,
            vk::VertexInputRate::INSTANCE,
        )],
        vec![
            vtx_attr(0, 0, vk::Format::R32G32B32A32_SFLOAT, 0),
            vtx_attr(1, 0, vk::Format::R32G32B32A32_SFLOAT, 16),
            vtx_attr(2, 0, vk::Format::R32G32B32A32_SFLOAT, 32),
            vtx_attr(3, 0, vk::Format::R32G32B32A32_UINT, 48),
        ],
    )
}

fn vertex_input_for_gpu_extruded_item(
) -> (Vec<vk::VertexInputBindingDescription>, Vec<vk::VertexInputAttributeDescription>) {
    (
        vec![
            vtx_binding::<valkyria_models::held_item_3d::GpuExtrudedSpriteVertex>(
                0,
                vk::VertexInputRate::VERTEX,
            ),
            vtx_binding::<valkyria_models::held_item_3d::GpuExtrudedItemInstance>(
                1,
                vk::VertexInputRate::INSTANCE,
            ),
        ],
        vec![
            vtx_attr(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
            vtx_attr(1, 0, vk::Format::R32G32_SFLOAT, 12),
            vtx_attr(2, 0, vk::Format::R32_UINT, 20),
            vtx_attr(3, 1, vk::Format::R32G32B32A32_SFLOAT, 0),
            vtx_attr(4, 1, vk::Format::R32G32B32A32_SFLOAT, 16),
            vtx_attr(5, 1, vk::Format::R32G32B32A32_SFLOAT, 32),
            vtx_attr(6, 1, vk::Format::R32G32B32A32_SFLOAT, 48),
            vtx_attr(7, 1, vk::Format::R32G32B32A32_SFLOAT, 64),
            vtx_attr(8, 1, vk::Format::R32G32B32A32_SFLOAT, 80),
        ],
    )
}

fn vertex_input_for_stage(
    stage: ShaderProgramId,
) -> (Vec<vk::VertexInputBindingDescription>, Vec<vk::VertexInputAttributeDescription>) {
    if stage.is_fullscreen() {
        return (Vec::new(), Vec::new());
    }
    if stage.is_terrain_vertex() {
        return (
            vec![vtx_binding::<GpuTerrainVertex>(0, vk::VertexInputRate::VERTEX)],
            vec![
                vtx_attr(0, 0, vk::Format::R16G16B16A16_UINT, 0),
                vtx_attr(1, 0, vk::Format::R16G16_UNORM, 8),
                vtx_attr(2, 0, vk::Format::R8G8B8A8_UNORM, 12),
            ],
        );
    }
    if stage.is_entity_vertex() {
        return (
            vec![vtx_binding::<EntityVertex>(0, vk::VertexInputRate::VERTEX)],
            vec![
                vtx_attr(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
                vtx_attr(1, 0, vk::Format::R32G32_SFLOAT, 12),
                vtx_attr(2, 0, vk::Format::R32G32B32_SFLOAT, 20),
                vtx_attr(3, 0, vk::Format::R32G32B32A32_SFLOAT, 32),
            ],
        );
    }
    if matches!(
        stage,
        ShaderProgramId::GbuffersSkytextured
            | ShaderProgramId::GbuffersClouds
            | ShaderProgramId::GbuffersWeather
    ) {
        return (
            vec![vtx_binding::<ParticleVertex>(0, vk::VertexInputRate::VERTEX)],
            vec![
                vtx_attr(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
                vtx_attr(1, 0, vk::Format::R32G32_SFLOAT, 12),
                vtx_attr(2, 0, vk::Format::R32G32B32A32_SFLOAT, 20),
            ],
        );
    }
    // LineVertex (`GbuffersBasic`, `GbuffersSkybasic`)
    (
        vec![vtx_binding::<LineVertex>(0, vk::VertexInputRate::VERTEX)],
        vec![
            vtx_attr(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
            vtx_attr(1, 0, vk::Format::R32G32B32A32_SFLOAT, 12),
        ],
    )
}
