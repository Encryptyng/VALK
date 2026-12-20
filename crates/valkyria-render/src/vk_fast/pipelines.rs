//! Vulkan render pass, sampler, descriptor-set layout, SPIR-V shader, and graphics pipeline builders.

use std::ffi::CStr;

use ash::vk;

use crate::{
    EntityVertex, GpuExtrudedSpriteVertex, GpuNametagVertex, GpuTerrainVertex, LineVertex,
    ParticleVertex, TerrainVertex, UiVertex,
};

use super::retained::find_memory_type;

pub(super) struct VkBuiltPipelines {
    pub(super) camera_dsl: vk::DescriptorSetLayout,
    pub(super) tex2d_dsl: vk::DescriptorSetLayout,
    pub(super) entity_light_dsl: vk::DescriptorSetLayout,
    pub(super) glint_ubo_dsl: vk::DescriptorSetLayout,
    pub(super) entity_box_ssbo_dsl: vk::DescriptorSetLayout,
    pub(super) dropped_block_ssbo_dsl: vk::DescriptorSetLayout,
    pub(super) ui_dsl: vk::DescriptorSetLayout,
    pub(super) nametag_dsl: vk::DescriptorSetLayout,
    pub(super) particle_inst_dsl: vk::DescriptorSetLayout,
    pub(super) quad_ssbo_dsl: vk::DescriptorSetLayout,

    pub(super) terrain_pl: vk::PipelineLayout,
    pub(super) terrain_array_pl: vk::PipelineLayout,
    pub(super) sky_tex_pl: vk::PipelineLayout,
    pub(super) line_pl: vk::PipelineLayout,
    pub(super) entity_pl: vk::PipelineLayout,
    pub(super) entity_box_pl: vk::PipelineLayout,
    pub(super) entity_box_glint_pl: vk::PipelineLayout,
    pub(super) dropped_block_pl: vk::PipelineLayout,
    pub(super) dropped_block_glint_pl: vk::PipelineLayout,
    pub(super) glint_pl: vk::PipelineLayout,
    pub(super) ui_pl: vk::PipelineLayout,
    pub(super) nametag_pl: vk::PipelineLayout,
    pub(super) particle_inst_pl: vk::PipelineLayout,
    pub(super) fallback_blit_pl: vk::PipelineLayout,

    pub(super) p_solid: vk::Pipeline,
    pub(super) p_solid_exp: vk::Pipeline,
    pub(super) p_cutout: vk::Pipeline,
    pub(super) p_cutout_exp: vk::Pipeline,
    pub(super) p_solid_greedy: vk::Pipeline,
    pub(super) p_solid_greedy_grade: vk::Pipeline,
    pub(super) p_solid_greedy_far: vk::Pipeline,
    pub(super) p_solid_greedy_far_grade: vk::Pipeline,
    pub(super) p_solid_greedy_exp: vk::Pipeline,
    pub(super) p_solid_greedy_far_exp: vk::Pipeline,
    pub(super) p_cutout_greedy: vk::Pipeline,
    pub(super) p_cutout_greedy_grade: vk::Pipeline,
    pub(super) p_cutout_greedy_far: vk::Pipeline,
    pub(super) p_cutout_greedy_far_grade: vk::Pipeline,
    pub(super) p_cutout_greedy_exp: vk::Pipeline,
    pub(super) p_cutout_greedy_far_exp: vk::Pipeline,
    pub(super) p_translucent_greedy: vk::Pipeline,
    pub(super) p_translucent_greedy_grade: vk::Pipeline,
    pub(super) p_translucent_greedy_far: vk::Pipeline,
    pub(super) p_translucent_greedy_far_grade: vk::Pipeline,
    pub(super) p_translucent_greedy_exp: vk::Pipeline,
    pub(super) p_translucent_greedy_far_exp: vk::Pipeline,
    pub(super) p_translucent: vk::Pipeline,
    pub(super) p_translucent_exp: vk::Pipeline,
    pub(super) p_crack: vk::Pipeline,
    pub(super) p_particle: vk::Pipeline,
    pub(super) p_particle_inst: vk::Pipeline,
    pub(super) p_entity: vk::Pipeline,
    pub(super) p_entity_culled: vk::Pipeline,
    pub(super) p_paper_doll: vk::Pipeline,
    pub(super) p_entity_translucent: vk::Pipeline,
    pub(super) p_entity_additive: vk::Pipeline,
    pub(super) p_entity_crack: vk::Pipeline,
    pub(super) p_fp_overlay: vk::Pipeline,
    pub(super) p_entity_box_opaque: vk::Pipeline,
    pub(super) p_entity_box_glint: vk::Pipeline,
    pub(super) p_entity_box_translucent: vk::Pipeline,
    pub(super) p_dropped_block: vk::Pipeline,
    pub(super) p_dropped_block_glint: vk::Pipeline,
    pub(super) p_extruded_item: vk::Pipeline,
    pub(super) p_extruded_item_glint: vk::Pipeline,
    pub(super) p_glint: vk::Pipeline,
    pub(super) p_line: vk::Pipeline,
    pub(super) p_sky_backdrop: vk::Pipeline,
    pub(super) p_sky_star: vk::Pipeline,
    pub(super) p_sky_star_static: vk::Pipeline,
    pub(super) p_sky_world: vk::Pipeline,
    pub(super) p_sky_celestial: vk::Pipeline,
    pub(super) p_sky_end: vk::Pipeline,
    pub(super) p_sky_tex_world: vk::Pipeline,
    pub(super) p_cloud_depth: vk::Pipeline,
    pub(super) p_cloud_color: vk::Pipeline,
    pub(super) p_shadow: vk::Pipeline,
    pub(super) p_world_border: vk::Pipeline,
    pub(super) p_ui_depth: vk::Pipeline,
    pub(super) p_crosshair_invert_depth: vk::Pipeline,
    pub(super) p_nametag: vk::Pipeline,
    pub(super) p_fallback_blit: vk::Pipeline,
    pub(super) p_fxaa: vk::Pipeline,
    pub(super) p_trails: vk::Pipeline,
    pub(super) p_copy_world: vk::Pipeline,
    pub(super) p_menu_focus: vk::Pipeline,
    pub(super) menu_focus_pl: vk::PipelineLayout,
}

pub(super) fn build_all_vk_pipelines(
    device: &ash::Device,
    render_pass_present: vk::RenderPass,
) -> Result<VkBuiltPipelines, String> {
        let dsl_binding = |binding, ty, stages| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(ty)
                .descriptor_count(1)
                .stage_flags(stages)
        };
        let vf = vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT;
        let vtx = vk::ShaderStageFlags::VERTEX;
        let frag = vk::ShaderStageFlags::FRAGMENT;
        let ubo_dyn = vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC;
        let ssbo_dyn = vk::DescriptorType::STORAGE_BUFFER_DYNAMIC;
        let img = vk::DescriptorType::SAMPLED_IMAGE;
        let samp = vk::DescriptorType::SAMPLER;

        // Descriptor set layouts
        let camera_dsl = create_dsl(device, &[dsl_binding(0, ubo_dyn, vf)])?;
        let tex2d_dsl = create_dsl(device, &[dsl_binding(0, img, vf), dsl_binding(1, samp, vf)])?;
        let entity_light_dsl = create_dsl(device, &[dsl_binding(0, ubo_dyn, vf)])?;
        let glint_ubo_dsl = create_dsl(device, &[dsl_binding(0, ubo_dyn, vf)])?;
        let entity_box_ssbo_dsl = create_dsl(device, &[dsl_binding(0, ssbo_dyn, vtx)])?;
        let dropped_block_ssbo_dsl = create_dsl(
            device,
            &[dsl_binding(0, ssbo_dyn, vtx), dsl_binding(1, ssbo_dyn, vtx)],
        )?;
        let ui_dsl = create_dsl(
            device,
            &[
                dsl_binding(0, ubo_dyn, vf),
                dsl_binding(1, img, frag),
                dsl_binding(2, samp, frag),
                dsl_binding(3, img, frag),
                dsl_binding(4, samp, frag),
            ],
        )?;
        let nametag_dsl = create_dsl(
            device,
            &[dsl_binding(0, ubo_dyn, vtx), dsl_binding(1, ssbo_dyn, vtx)],
        )?;
        let particle_inst_dsl = create_dsl(
            device,
            &[
                dsl_binding(0, ubo_dyn, vtx),
                dsl_binding(1, vk::DescriptorType::STORAGE_BUFFER, vtx),
            ],
        )?;
        let quad_ssbo_dsl =
            create_dsl(device, &[dsl_binding(0, vk::DescriptorType::STORAGE_BUFFER, vtx)])?;

        // Pipeline layouts
        let terrain_pl = create_pl(device, &[camera_dsl, tex2d_dsl, tex2d_dsl])?;
        let terrain_array_pl =
            create_pl(device, &[camera_dsl, tex2d_dsl, tex2d_dsl, quad_ssbo_dsl])?;
        let sky_tex_pl = create_pl(device, &[camera_dsl, tex2d_dsl])?;
        let line_pl = create_pl(device, &[camera_dsl])?;
        let entity_pl = create_pl(device, &[camera_dsl, tex2d_dsl, tex2d_dsl, entity_light_dsl])?;
        let entity_box_pl =
            create_pl(device, &[camera_dsl, tex2d_dsl, tex2d_dsl, entity_box_ssbo_dsl])?;
        let entity_box_glint_pl =
            create_pl(device, &[camera_dsl, tex2d_dsl, glint_ubo_dsl, entity_box_ssbo_dsl])?;
        let dropped_block_pl =
            create_pl(device, &[camera_dsl, tex2d_dsl, tex2d_dsl, dropped_block_ssbo_dsl])?;
        let dropped_block_glint_pl =
            create_pl(device, &[camera_dsl, tex2d_dsl, glint_ubo_dsl, dropped_block_ssbo_dsl])?;
        let glint_pl = create_pl(device, &[camera_dsl, tex2d_dsl, glint_ubo_dsl])?;
        let ui_pl = create_pl(device, &[ui_dsl])?;
        let nametag_pl = create_pl(device, &[ui_dsl, nametag_dsl])?;
        let particle_inst_pl = create_pl(device, &[camera_dsl, tex2d_dsl, particle_inst_dsl])?;
        let fallback_blit_pl = create_pl(device, &[tex2d_dsl])?;
        let menu_focus_pl = create_pl(device, &[tex2d_dsl, tex2d_dsl])?;

        // Compile all WGSL shaders to SPIR-V once via naga (matching wgpu-hal 1:1)
        const FALLBACK_BLIT_WGSL: &str = r#"
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_samp: sampler;
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};
@vertex fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let u = select(0.0, 2.0, vid == 1u);
    let v = select(0.0, 2.0, vid == 2u);
    return VsOut(vec4<f32>(u * 2.0 - 1.0, 1.0 - v * 2.0, 0.0, 1.0), vec2<f32>(u, v));
}
@fragment fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return textureSampleLevel(src_tex, src_samp, in.uv, 0.0);
}
"#;
        let mod_fallback_blit = compile_wgsl_module(device, FALLBACK_BLIT_WGSL)?;
        let mod_focus = compile_wgsl_module(device, include_str!("../menu_focus.wgsl"))?;
        let mod_trails = compile_wgsl_module(device, include_str!("../motion_history.wgsl"))?;
        let mod_fxaa = compile_wgsl_module(device, include_str!("../fxaa.wgsl"))?;
        let mod_terrain = compile_wgsl_module(device, include_str!("../terrain.wgsl"))?;
        let mod_terrain_array = compile_wgsl_module(device, include_str!("../terrain_array.wgsl"))?;
        let mod_entity = compile_wgsl_module(device, include_str!("../entity.wgsl"))?;
        let mod_entity_box = compile_wgsl_module(device, crate::ENTITY_BOX_SHADER_WGSL)?;
        let mod_entity_box_glint =
            compile_wgsl_module(device, crate::ENTITY_BOX_GLINT_SHADER_WGSL)?;
        let mod_dropped_block = compile_wgsl_module(device, crate::DROPPED_BLOCK_SHADER_WGSL)?;
        let mod_dropped_block_glint =
            compile_wgsl_module(device, crate::DROPPED_BLOCK_GLINT_SHADER_WGSL)?;
        let mod_extruded_item = compile_wgsl_module(device, crate::EXTRUDED_ITEM_SHADER_WGSL)?;
        let mod_extruded_item_glint =
            compile_wgsl_module(device, crate::EXTRUDED_ITEM_GLINT_SHADER_WGSL)?;
        let mod_glint = compile_wgsl_module(device, crate::GLINT_SHADER_WGSL)?;
        let mod_line = compile_wgsl_module(device, include_str!("../line.wgsl"))?;
        let mod_sky_tex = compile_wgsl_module(device, include_str!("../sky_tex.wgsl"))?;
        let mod_ui = compile_wgsl_module(device, crate::RENDER_UI_SHADER_WGSL)?;
        let mod_nametag = compile_wgsl_module(device, include_str!("../nametag.wgsl"))?;
        let mod_particle_inst = compile_wgsl_module(device, include_str!("../particle_inst.wgsl"))?;

        // All pipelines compatible with both render_pass_present & render_pass_offscreen
        // (Vulkan spec: render passes differing only in finalLayout are render-pass compatible!).
        let rp = render_pass_present;

        let gpu_terrain_vtx = VertexLayoutDesc {
            stride: std::mem::size_of::<GpuTerrainVertex>() as u32,
            attrs: &[
                (0, 0, vk::Format::R16G16B16A16_UINT),
                (1, 8, vk::Format::R16G16_UNORM),
                (2, 12, vk::Format::R8G8B8A8_UNORM),
            ],
        };
        let full_terrain_vtx = VertexLayoutDesc {
            stride: std::mem::size_of::<TerrainVertex>() as u32,
            attrs: &[
                (0, 0, vk::Format::R32G32B32_SFLOAT),
                (1, 12, vk::Format::R32G32_SFLOAT),
                (2, 20, vk::Format::R32G32B32A32_SFLOAT),
                (3, 36, vk::Format::R32G32_SFLOAT),
            ],
        };
        let particle_vtx = VertexLayoutDesc {
            stride: std::mem::size_of::<ParticleVertex>() as u32,
            attrs: &[
                (0, 0, vk::Format::R32G32B32_SFLOAT),
                (1, 12, vk::Format::R32G32_SFLOAT),
                (2, 20, vk::Format::R32G32B32A32_SFLOAT),
            ],
        };
        let entity_vtx = VertexLayoutDesc {
            stride: std::mem::size_of::<EntityVertex>() as u32,
            attrs: &[
                (0, 0, vk::Format::R32G32B32_SFLOAT),
                (1, 12, vk::Format::R32G32_SFLOAT),
                (2, 20, vk::Format::R32G32B32_SFLOAT),
                (3, 32, vk::Format::R32G32B32A32_SFLOAT),
            ],
        };
        let line_vtx = VertexLayoutDesc {
            stride: std::mem::size_of::<LineVertex>() as u32,
            attrs: &[
                (0, 0, vk::Format::R32G32B32_SFLOAT),
                (1, 12, vk::Format::R32G32B32A32_SFLOAT),
            ],
        };
        let ui_vtx = VertexLayoutDesc {
            stride: std::mem::size_of::<UiVertex>() as u32,
            attrs: &[
                (0, 0, vk::Format::R32G32_SFLOAT),
                (1, 8, vk::Format::R32G32_SFLOAT),
                (2, 16, vk::Format::R32G32B32A32_SFLOAT),
            ],
        };
        let nametag_vtx = VertexLayoutDesc {
            stride: std::mem::size_of::<GpuNametagVertex>() as u32,
            attrs: &[
                (0, 0, vk::Format::R32G32_SFLOAT),
                (1, 8, vk::Format::R32G32_SFLOAT),
                (2, 16, vk::Format::R32G32B32A32_SFLOAT),
                (3, 32, vk::Format::R32_UINT),
            ],
        };
        let empty_vtx = VertexLayoutDesc {
            stride: 0,
            attrs: &[],
        };
        let extruded_item_vtx = VertexLayoutDesc {
            stride: std::mem::size_of::<GpuExtrudedSpriteVertex>() as u32,
            attrs: &[
                (0, 0, vk::Format::R32G32B32_SFLOAT),
                (1, 12, vk::Format::R32G32_SFLOAT),
                (2, 20, vk::Format::R32_UINT),
            ],
        };

        let p_solid = build_pipeline(
            device, rp, terrain_pl, mod_terrain, c"vs_main", mod_terrain, c"fs_solid_linear",
            gpu_terrain_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_solid_exp = build_pipeline(
            device, rp, terrain_pl, mod_terrain, c"vs_main", mod_terrain, c"fs_solid",
            gpu_terrain_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_cutout = build_pipeline(
            device, rp, terrain_pl, mod_terrain, c"vs_main", mod_terrain, c"fs_cutout_linear",
            gpu_terrain_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_cutout_exp = build_pipeline(
            device, rp, terrain_pl, mod_terrain, c"vs_main", mod_terrain, c"fs_main",
            gpu_terrain_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_solid_greedy = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_solid_linear_nograde",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_solid_greedy_grade = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_solid_linear",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_solid_greedy_far = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_solid_linear_far_nograde",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_solid_greedy_far_grade = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_solid_linear_far",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_solid_greedy_exp = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_solid",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_solid_greedy_far_exp = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_solid_far",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_cutout_greedy = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_cutout_linear_nograde",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_cutout_greedy_grade = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_cutout_linear",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_cutout_greedy_far = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_cutout_linear_far_nograde",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_cutout_greedy_far_grade = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_cutout_linear_far",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_cutout_greedy_exp = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_cutout",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_cutout_greedy_far_exp = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_main", mod_terrain_array, c"fs_cutout_far",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Replace,
        )?;
        let p_translucent_greedy = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_translucent", mod_terrain_array, c"fs_translucent_linear_nograde",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            false, vk::CompareOp::LESS, None, BlendPreset::Alpha,
        )?;
        let p_translucent_greedy_grade = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_translucent", mod_terrain_array, c"fs_translucent_linear",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            false, vk::CompareOp::LESS, None, BlendPreset::Alpha,
        )?;
        let p_translucent_greedy_far = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_translucent", mod_terrain_array, c"fs_translucent_linear_far_nograde",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            false, vk::CompareOp::LESS, None, BlendPreset::Alpha,
        )?;
        let p_translucent_greedy_far_grade = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_translucent", mod_terrain_array, c"fs_translucent_linear_far",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            false, vk::CompareOp::LESS, None, BlendPreset::Alpha,
        )?;
        let p_translucent_greedy_exp = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_translucent", mod_terrain_array, c"fs_translucent",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            false, vk::CompareOp::LESS, None, BlendPreset::Alpha,
        )?;
        let p_translucent_greedy_far_exp = build_pipeline(
            device, rp, terrain_array_pl, mod_terrain_array, c"vs_translucent", mod_terrain_array, c"fs_translucent_far",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            false, vk::CompareOp::LESS, None, BlendPreset::Alpha,
        )?;
        let p_translucent = build_pipeline(
            device, rp, terrain_pl, mod_terrain, c"vs_main", mod_terrain, c"fs_translucent_linear",
            gpu_terrain_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            false, vk::CompareOp::LESS, None, BlendPreset::Alpha,
        )?;
        let p_translucent_exp = build_pipeline(
            device, rp, terrain_pl, mod_terrain, c"vs_main", mod_terrain, c"fs_translucent",
            gpu_terrain_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            false, vk::CompareOp::LESS, None, BlendPreset::Alpha,
        )?;
        let p_crack = build_pipeline(
            device, rp, terrain_pl, mod_terrain, c"vs_crack", mod_terrain, c"fs_crack",
            full_terrain_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            false, vk::CompareOp::LESS_OR_EQUAL, Some((-3.0, -3.0)), BlendPreset::CrackMul,
        )?;
        let p_particle = build_pipeline(
            device, rp, terrain_pl, mod_terrain, c"vs_particle", mod_terrain, c"fs_particle",
            particle_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS, None, BlendPreset::Alpha,
        )?;
        let p_particle_inst = build_pipeline(
            device, rp, particle_inst_pl, mod_particle_inst, c"vs_main", mod_particle_inst, c"fs_main",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS, None, BlendPreset::Alpha,
        )?;
        let p_entity = build_pipeline(
            device, rp, entity_pl, mod_entity, c"vs_main", mod_entity, c"fs_main",
            entity_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            true, vk::CompareOp::LESS, None, BlendPreset::Replace,
        )?;
        let p_entity_culled = build_pipeline(
            device, rp, entity_pl, mod_entity, c"vs_main", mod_entity, c"fs_main",
            entity_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::BACK,
            true, vk::CompareOp::LESS, None, BlendPreset::Replace,
        )?;
        let p_paper_doll = build_pipeline(
            device, rp, entity_pl, mod_entity, c"vs_main", mod_entity, c"fs_main",
            entity_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            true, vk::CompareOp::LESS, None, BlendPreset::Alpha,
        )?;
        let p_entity_translucent = build_pipeline(
            device, rp, entity_pl, mod_entity, c"vs_main", mod_entity, c"fs_translucent",
            entity_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Alpha,
        )?;
        let p_entity_additive = build_pipeline(
            device, rp, entity_pl, mod_entity, c"vs_main", mod_entity, c"fs_additive",
            entity_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::OneOne,
        )?;
        let p_entity_crack = build_pipeline(
            device, rp, entity_pl, mod_entity, c"vs_main", mod_entity, c"fs_crack_entity",
            entity_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, Some((-3.0, -3.0)), BlendPreset::CrackMul,
        )?;
        let p_fp_overlay = build_pipeline(
            device, rp, entity_pl, mod_entity, c"vs_main", mod_entity, c"fs_translucent",
            entity_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::ALWAYS, None, BlendPreset::Alpha,
        )?;
        let p_entity_box_opaque = build_pipeline(
            device, rp, entity_box_pl, mod_entity_box, c"vs_main", mod_entity_box, c"fs_opaque",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            true, vk::CompareOp::LESS, None, BlendPreset::Replace,
        )?;
        let p_entity_box_glint = build_pipeline(
            device, rp, entity_box_glint_pl, mod_entity_box_glint, c"vs_main", mod_entity_box_glint, c"fs_main",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::EQUAL, None, BlendPreset::OneOne,
        )?;
        let p_entity_box_translucent = build_pipeline(
            device, rp, entity_box_pl, mod_entity_box, c"vs_main", mod_entity_box, c"fs_translucent",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Alpha,
        )?;
        let p_dropped_block = build_pipeline(
            device, rp, dropped_block_pl, mod_dropped_block, c"vs_main", mod_dropped_block, c"fs_main",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            true, vk::CompareOp::LESS, None, BlendPreset::Replace,
        )?;
        let p_dropped_block_glint = build_pipeline(
            device, rp, dropped_block_glint_pl, mod_dropped_block_glint, c"vs_main", mod_dropped_block_glint, c"fs_main",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::EQUAL, None, BlendPreset::OneOne,
        )?;
        let p_extruded_item = build_pipeline(
            device, rp, entity_box_pl, mod_extruded_item, c"vs_main", mod_extruded_item, c"fs_main",
            extruded_item_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            true, vk::CompareOp::LESS, None, BlendPreset::Replace,
        )?;
        let p_extruded_item_glint = build_pipeline(
            device, rp, entity_box_glint_pl, mod_extruded_item_glint, c"vs_main", mod_extruded_item_glint, c"fs_main",
            extruded_item_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::EQUAL, None, BlendPreset::OneOne,
        )?;
        let p_glint = build_pipeline(
            device, rp, glint_pl, mod_glint, c"vs_main", mod_glint, c"fs_main",
            entity_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::EQUAL, None, BlendPreset::OneOne,
        )?;
        let p_line = build_pipeline(
            device, rp, line_pl, mod_line, c"vs_main", mod_line, c"fs_fogged",
            line_vtx, vk::PrimitiveTopology::LINE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Alpha,
        )?;
        let p_sky_backdrop = build_pipeline(
            device, rp, line_pl, mod_line, c"vs_sky_far", mod_line, c"fs_main",
            line_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Alpha,
        )?;
        let p_sky_star = build_pipeline(
            device, rp, line_pl, mod_line, c"vs_sky_far", mod_line, c"fs_star_dyn",
            line_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::SrcAlphaOne,
        )?;
        let p_sky_star_static = build_pipeline(
            device, rp, line_pl, mod_line, c"vs_sky_far", mod_line, c"fs_star",
            line_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::SrcAlphaOne,
        )?;
        let p_sky_world = build_pipeline(
            device, rp, line_pl, mod_line, c"vs_main", mod_line, c"fs_fogged",
            line_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Alpha,
        )?;
        let p_sky_celestial = build_pipeline(
            device, rp, sky_tex_pl, mod_sky_tex, c"vs_sky_far", mod_sky_tex, c"fs_celestial",
            particle_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::SrcAlphaOne,
        )?;
        let p_sky_end = build_pipeline(
            device, rp, sky_tex_pl, mod_sky_tex, c"vs_sky_far", mod_sky_tex, c"fs_main",
            particle_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Alpha,
        )?;
        let p_sky_tex_world = build_pipeline(
            device, rp, sky_tex_pl, mod_sky_tex, c"vs_main", mod_sky_tex, c"fs_world_fogged",
            particle_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Alpha,
        )?;
        let p_cloud_depth = build_pipeline(
            device, rp, sky_tex_pl, mod_sky_tex, c"vs_main", mod_sky_tex, c"fs_world_fogged",
            particle_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            true, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::DepthOnly,
        )?;
        let p_cloud_color = build_pipeline(
            device, rp, sky_tex_pl, mod_sky_tex, c"vs_main", mod_sky_tex, c"fs_clouds_fogged",
            particle_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, None, BlendPreset::Alpha,
        )?;
        let p_shadow = build_pipeline(
            device, rp, sky_tex_pl, mod_sky_tex, c"vs_main", mod_sky_tex, c"fs_world_fogged",
            particle_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, Some((-3.0, -3.0)), BlendPreset::Alpha,
        )?;
        let p_world_border = build_pipeline(
            device, rp, sky_tex_pl, mod_sky_tex, c"vs_main", mod_sky_tex, c"fs_world_border",
            particle_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::LESS_OR_EQUAL, Some((-3.0, -3.0)), BlendPreset::SrcAlphaOne,
        )?;
        let p_ui_depth = build_pipeline(
            device, rp, ui_pl, mod_ui, c"vs_main", mod_ui, c"fs_main",
            ui_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::ALWAYS, None, BlendPreset::PremultAlpha,
        )?;
        let p_crosshair_invert_depth = build_pipeline(
            device, rp, ui_pl, mod_ui, c"vs_main", mod_ui, c"fs_main",
            ui_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::ALWAYS, None, BlendPreset::CrosshairInvert,
        )?;
        let p_nametag = build_pipeline(
            device, rp, nametag_pl, mod_nametag, c"vs_main", mod_nametag, c"fs_main",
            nametag_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::ALWAYS, None, BlendPreset::PremultAlpha,
        )?;
        let p_fallback_blit = build_pipeline(
            device, rp, fallback_blit_pl, mod_fallback_blit, c"vs_main", mod_fallback_blit, c"fs_main",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::ALWAYS, None, BlendPreset::Replace,
        )?;
        let p_menu_focus = build_pipeline(
            device, rp, menu_focus_pl, mod_focus, c"vs_main", mod_focus, c"fs_main",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::ALWAYS, None, BlendPreset::Replace,
        )?;
        let p_trails = build_pipeline(
            device, rp, fallback_blit_pl, mod_trails, c"vs_main", mod_trails, c"fs_main",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::ALWAYS, None, BlendPreset::Phosphor,
        )?;
        let p_copy_world = build_pipeline(
            device, rp, fallback_blit_pl, mod_trails, c"vs_main", mod_trails, c"fs_copy",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::ALWAYS, None, BlendPreset::Replace,
        )?;
        let p_fxaa = build_pipeline(
            device, rp, fallback_blit_pl, mod_fxaa, c"vs_main", mod_fxaa, c"fs_main",
            empty_vtx, vk::PrimitiveTopology::TRIANGLE_LIST, vk::CullModeFlags::NONE,
            false, vk::CompareOp::ALWAYS, None, BlendPreset::Replace,
        )?;

        unsafe {
            for m in [
                mod_terrain, mod_terrain_array, mod_entity, mod_entity_box, mod_entity_box_glint, mod_dropped_block,
                mod_dropped_block_glint, mod_extruded_item, mod_extruded_item_glint, mod_glint,
                mod_line, mod_sky_tex, mod_ui, mod_nametag, mod_particle_inst, mod_fallback_blit, mod_fxaa, mod_focus, mod_trails,
            ] {
                device.destroy_shader_module(m, None);
            }
        }

    Ok(VkBuiltPipelines {
        camera_dsl,
        tex2d_dsl,
        entity_light_dsl,
        glint_ubo_dsl,
        entity_box_ssbo_dsl,
        dropped_block_ssbo_dsl,
        ui_dsl,
        nametag_dsl,
        particle_inst_dsl,
        quad_ssbo_dsl,
        terrain_pl,
        terrain_array_pl,
        sky_tex_pl,
        line_pl,
        entity_pl,
        entity_box_pl,
        entity_box_glint_pl,
        dropped_block_pl,
        dropped_block_glint_pl,
        glint_pl,
        ui_pl,
        nametag_pl,
        particle_inst_pl,
        fallback_blit_pl,
        p_solid,
        p_solid_exp,
        p_cutout,
        p_cutout_exp,
        p_solid_greedy,
        p_solid_greedy_grade,
        p_solid_greedy_far,
        p_solid_greedy_far_grade,
        p_solid_greedy_exp,
        p_solid_greedy_far_exp,
        p_cutout_greedy,
        p_cutout_greedy_grade,
        p_cutout_greedy_far,
        p_cutout_greedy_far_grade,
        p_cutout_greedy_exp,
        p_cutout_greedy_far_exp,
        p_translucent_greedy,
        p_translucent_greedy_grade,
        p_translucent_greedy_far,
        p_translucent_greedy_far_grade,
        p_translucent_greedy_exp,
        p_translucent_greedy_far_exp,
        p_translucent,
        p_translucent_exp,
        p_crack,
        p_particle,
        p_particle_inst,
        p_entity,
        p_entity_culled,
        p_paper_doll,
        p_entity_translucent,
        p_entity_additive,
        p_entity_crack,
        p_fp_overlay,
        p_entity_box_opaque,
        p_entity_box_glint,
        p_entity_box_translucent,
        p_dropped_block,
        p_dropped_block_glint,
        p_extruded_item,
        p_extruded_item_glint,
        p_glint,
        p_line,
        p_sky_backdrop,
        p_sky_star,
        p_sky_star_static,
        p_sky_world,
        p_sky_celestial,
        p_sky_end,
        p_sky_tex_world,
        p_cloud_depth,
        p_cloud_color,
        p_shadow,
        p_world_border,
        p_ui_depth,
        p_crosshair_invert_depth,
        p_nametag,
        p_fallback_blit,
        p_fxaa,
        p_trails,
        p_copy_world,
        p_menu_focus,
        menu_focus_pl,
    })
}

/// Probes optimal depth attachment format (`D32_SFLOAT` -> `D32_SFLOAT_S8_UINT` -> `D24_UNORM_S8_UINT`)
/// and checks whether depth sampling + `R32_SFLOAT` storage images are supported for Hi-Z culling.
pub(super) fn choose_vk_depth_format(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
) -> Result<(vk::Format, bool, bool), String> {
    let candidates = [
        vk::Format::D32_SFLOAT,
        vk::Format::D32_SFLOAT_S8_UINT,
        vk::Format::D24_UNORM_S8_UINT,
    ];
    let r32f_ok = unsafe {
        instance
            .get_physical_device_format_properties(physical_device, vk::Format::R32_SFLOAT)
            .optimal_tiling_features
            .contains(
                vk::FormatFeatureFlags::STORAGE_IMAGE | vk::FormatFeatureFlags::SAMPLED_IMAGE,
            )
    };
    for fmt in candidates {
        let props = unsafe { instance.get_physical_device_format_properties(physical_device, fmt) };
        if props
            .optimal_tiling_features
            .contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT)
        {
            let depth_sampled = props
                .optimal_tiling_features
                .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE);
            let hiz_ok = depth_sampled && r32f_ok;
            return Ok((fmt, depth_sampled, hiz_ok));
        }
    }
    Err("no supported Vulkan depth format (D32_SFLOAT / D32_SFLOAT_S8_UINT / D24_UNORM_S8_UINT)".to_string())
}

pub(super) fn map_wgpu_format_to_vk(fmt: wgpu::TextureFormat) -> Option<vk::Format> {
    match fmt {
        wgpu::TextureFormat::Bgra8Unorm => Some(vk::Format::B8G8R8A8_UNORM),
        wgpu::TextureFormat::Bgra8UnormSrgb => Some(vk::Format::B8G8R8A8_SRGB),
        wgpu::TextureFormat::Rgba8Unorm => Some(vk::Format::R8G8B8A8_UNORM),
        wgpu::TextureFormat::Rgba8UnormSrgb => Some(vk::Format::R8G8B8A8_SRGB),
        _ => None,
    }
}

pub(super) fn create_render_pass(
    device: &ash::Device,
    color_format: vk::Format,
    depth_format: vk::Format,
    final_layout: vk::ImageLayout,
    store_depth: bool,
) -> Result<vk::RenderPass, String> {
    create_render_pass_ex(device, color_format, depth_format, final_layout, store_depth, true, true)
}

pub(super) fn create_render_pass_ex(
    device: &ash::Device,
    color_format: vk::Format,
    depth_format: vk::Format,
    final_layout: vk::ImageLayout,
    store_depth: bool,
    clear_color: bool,
    clear_depth: bool,
) -> Result<vk::RenderPass, String> {
    let attachments = [
        vk::AttachmentDescription::default()
            .format(color_format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(if clear_color {
                vk::AttachmentLoadOp::CLEAR
            } else {
                vk::AttachmentLoadOp::DONT_CARE
            })
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(final_layout),
        vk::AttachmentDescription::default()
            .format(depth_format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(if clear_depth {
                vk::AttachmentLoadOp::CLEAR
            } else {
                vk::AttachmentLoadOp::DONT_CARE
            })
            .store_op(if store_depth {
                vk::AttachmentStoreOp::STORE
            } else {
                vk::AttachmentStoreOp::DONT_CARE
            })
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(if store_depth {
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
            } else {
                vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL
            }),
    ];
    let color_ref = [vk::AttachmentReference::default()
        .attachment(0)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
    let depth_ref = vk::AttachmentReference::default()
        .attachment(1)
        .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
    let subpasses = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_ref)
        .depth_stencil_attachment(&depth_ref)];
    let use_depth = clear_depth || store_depth;
    let (src_stage, src_access, dst_stage, dst_access) = if store_depth {
        (
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                | vk::PipelineStageFlags::COMPUTE_SHADER,
            vk::AccessFlags::SHADER_READ,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
        )
    } else if use_depth {
        (
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
            vk::AccessFlags::empty(),
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
        )
    } else {
        (
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags::empty(),
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
        )
    };
    let deps = [vk::SubpassDependency::default()
        .src_subpass(vk::SUBPASS_EXTERNAL)
        .dst_subpass(0)
        .src_stage_mask(src_stage)
        .dst_stage_mask(dst_stage)
        .src_access_mask(src_access)
        .dst_access_mask(dst_access)];
    unsafe {
        device
            .create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(&subpasses)
                    .dependencies(&deps),
                None,
            )
            .map_err(|e| format!("create_render_pass: {e:?}"))
    }
}

pub(super) fn create_render_pass_world_aa(
    device: &ash::Device,
    color_format: vk::Format,
    depth_format: vk::Format,
    store_depth: bool,
) -> Result<vk::RenderPass, String> {
    let attachments = [
        vk::AttachmentDescription::default()
            .format(color_format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL),
        vk::AttachmentDescription::default()
            .format(depth_format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(if store_depth {
                vk::AttachmentStoreOp::STORE
            } else {
                vk::AttachmentStoreOp::DONT_CARE
            })
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(if store_depth {
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
            } else {
                vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL
            }),
    ];
    let color_ref = [vk::AttachmentReference::default()
        .attachment(0)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
    let depth_ref = vk::AttachmentReference::default()
        .attachment(1)
        .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
    let subpasses = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_ref)
        .depth_stencil_attachment(&depth_ref)];
    // Each `world_aa[slot_idx]` target is private to its in-flight slot and fence-synchronized
    // before reuse (`initial_layout = UNDEFINED`, `load_op = CLEAR`), so `SUBPASS_EXTERNAL -> 0`
    // only needs `TOP_OF_PIPE` — allowing Frame N's world pass to overlap with Frame N-1's
    // post-process/HUD resolve on GPU instead of serializing frames on `FRAGMENT_SHADER`!
    let deps = [
        vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::TOP_OF_PIPE)
            .dst_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
            )
            .src_access_mask(vk::AccessFlags::empty())
            .dst_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            ),
        vk::SubpassDependency::default()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(if store_depth {
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS
            } else {
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
            })
            .dst_stage_mask(if store_depth {
                vk::PipelineStageFlags::FRAGMENT_SHADER
                    | vk::PipelineStageFlags::COMPUTE_SHADER
            } else {
                vk::PipelineStageFlags::FRAGMENT_SHADER
            })
            .src_access_mask(if store_depth {
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE
            } else {
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
            })
            .dst_access_mask(vk::AccessFlags::SHADER_READ),
    ];
    unsafe {
        device
            .create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(&subpasses)
                    .dependencies(&deps),
                None,
            )
            .map_err(|e| format!("create_render_pass_world_aa: {e:?}"))
    }
}

pub(super) fn create_depth_attachment(
    device: &ash::Device,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    width: u32,
    height: u32,
    depth_format: vk::Format,
    depth_sampled: bool,
) -> Result<(vk::Image, vk::DeviceMemory, vk::ImageView), String> {
    let depth_usage = if depth_sampled {
        vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED
    } else {
        vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
    };
    let img_info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(depth_format)
        .extent(vk::Extent3D {
            width: width.max(1),
            height: height.max(1),
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(depth_usage)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED);
    let image = unsafe {
        device
            .create_image(&img_info, None)
            .map_err(|e| format!("create depth image: {e:?}"))?
    };
    let req = unsafe { device.get_image_memory_requirements(image) };
    let mem_type = find_memory_type(mem_props, req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)
        .or_else(|| find_memory_type(mem_props, req.memory_type_bits, vk::MemoryPropertyFlags::empty()))
        .ok_or_else(|| "no compatible memory type for depth".to_string())?;
    let memory = unsafe {
        device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(mem_type),
                None,
            )
            .map_err(|e| format!("alloc depth mem: {e:?}"))?
    };
    unsafe {
        device
            .bind_image_memory(image, memory, 0)
            .map_err(|e| format!("bind depth mem: {e:?}"))?;
    }
    let view = unsafe {
        device
            .create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(depth_format)
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::DEPTH,
                        base_mip_level: 0,
                        level_count: 1,
                        base_array_layer: 0,
                        layer_count: 1,
                    }),
                None,
            )
            .map_err(|e| format!("create depth view: {e:?}"))?
    };
    Ok((image, memory, view))
}

pub(super) fn create_six_samplers(
    device: &ash::Device,
    max_anisotropy: f32,
) -> Result<[vk::Sampler; 6], String> {
    let make = |mag: vk::Filter,
                min: vk::Filter,
                mip: vk::SamplerMipmapMode,
                addr: vk::SamplerAddressMode,
                aniso: f32| {
        let mut info = vk::SamplerCreateInfo::default()
            .mag_filter(mag)
            .min_filter(min)
            .mipmap_mode(mip)
            .address_mode_u(addr)
            .address_mode_v(addr)
            .address_mode_w(addr)
            .min_lod(0.0)
            .max_lod(vk::LOD_CLAMP_NONE);
        if aniso > 1.0 {
            info = info.anisotropy_enable(true).max_anisotropy(aniso);
        }
        unsafe {
            device
                .create_sampler(&info, None)
                .map_err(|e| format!("create_sampler: {e:?}"))
        }
    };
    Ok([
        make(vk::Filter::NEAREST, vk::Filter::NEAREST, vk::SamplerMipmapMode::NEAREST, vk::SamplerAddressMode::CLAMP_TO_EDGE, 1.0)?,
        make(vk::Filter::NEAREST, vk::Filter::NEAREST, vk::SamplerMipmapMode::NEAREST, vk::SamplerAddressMode::REPEAT, 1.0)?,
        make(vk::Filter::LINEAR, vk::Filter::LINEAR, vk::SamplerMipmapMode::NEAREST, vk::SamplerAddressMode::CLAMP_TO_EDGE, 1.0)?,
        make(vk::Filter::LINEAR, vk::Filter::LINEAR, vk::SamplerMipmapMode::NEAREST, vk::SamplerAddressMode::REPEAT, 1.0)?,
        make(vk::Filter::NEAREST, vk::Filter::NEAREST, vk::SamplerMipmapMode::LINEAR, vk::SamplerAddressMode::CLAMP_TO_EDGE, 1.0)?,
        // `VkSamplerKind::AtlasMipmapRepeat`: anisotropic trilinear on `Texture2DArray` terrain & `CUTOUT_MIPPED` leaves
        // (matching `wgpu`'s `atlas_array_mipmap_sampler` 1:1; `terrain_array.wgsl` fast-paths magnified texels via 1-tap `textureLoad`!).
        make(vk::Filter::LINEAR, vk::Filter::LINEAR, vk::SamplerMipmapMode::LINEAR, vk::SamplerAddressMode::REPEAT, max_anisotropy)?,
    ])
}

pub(super) fn create_dsl(
    device: &ash::Device,
    bindings: &[vk::DescriptorSetLayoutBinding<'_>],
) -> Result<vk::DescriptorSetLayout, String> {
    unsafe {
        device
            .create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(bindings),
                None,
            )
            .map_err(|e| format!("create_dsl: {e:?}"))
    }
}

pub(super) fn create_pl(
    device: &ash::Device,
    layouts: &[vk::DescriptorSetLayout],
) -> Result<vk::PipelineLayout, String> {
    unsafe {
        device
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(layouts),
                None,
            )
            .map_err(|e| format!("create_pl: {e:?}"))
    }
}

pub(crate) fn compile_wgsl_module(device: &ash::Device, wgsl: &str) -> Result<vk::ShaderModule, String> {
    let module = naga::front::wgsl::parse_str(wgsl)
        .map_err(|e| format!("naga wgsl parse: {}", e.emit_to_string(wgsl)))?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|e| format!("naga validate: {e}"))?;
    let options = naga::back::spv::Options {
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
    let spv = naga::back::spv::write_vec(&module, &info, &options, None)
        .map_err(|e| format!("naga spv write: {e}"))?;
    unsafe {
        device
            .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&spv), None)
            .map_err(|e| format!("create_shader_module: {e:?}"))
    }
}

#[derive(Clone, Copy)]
pub(super) struct VertexLayoutDesc<'a> {
    pub(super) stride: u32,
    pub(super) attrs: &'a [(u32, u32, vk::Format)],
}

#[derive(Clone, Copy)]
pub(super) enum BlendPreset {
    Replace,
    Phosphor,
    Alpha,
    PremultAlpha,
    OneOne,
    SrcAlphaOne,
    CrackMul,
    CrosshairInvert,
    DepthOnly,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_pipeline(
    device: &ash::Device,
    render_pass: vk::RenderPass,
    layout: vk::PipelineLayout,
    vs_mod: vk::ShaderModule,
    vs_entry: &CStr,
    fs_mod: vk::ShaderModule,
    fs_entry: &CStr,
    vtx: VertexLayoutDesc<'_>,
    topology: vk::PrimitiveTopology,
    cull_mode: vk::CullModeFlags,
    depth_write: bool,
    depth_compare: vk::CompareOp,
    depth_bias: Option<(f32, f32)>,
    blend: BlendPreset,
) -> Result<vk::Pipeline, String> {
    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vs_mod)
            .name(vs_entry),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(fs_mod)
            .name(fs_entry),
    ];

    let bindings = if vtx.stride > 0 {
        vec![vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(vtx.stride)
            .input_rate(vk::VertexInputRate::VERTEX)]
    } else {
        Vec::new()
    };
    let attrs: Vec<vk::VertexInputAttributeDescription> = vtx
        .attrs
        .iter()
        .map(|&(loc, off, fmt)| {
            vk::VertexInputAttributeDescription::default()
                .binding(0)
                .location(loc)
                .offset(off)
                .format(fmt)
        })
        .collect();
    let vtx_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&bindings)
        .vertex_attribute_descriptions(&attrs);

    let input_asm = vk::PipelineInputAssemblyStateCreateInfo::default().topology(topology);
    let viewport_state = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let mut raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(cull_mode)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    if let Some((constant, slope)) = depth_bias {
        raster = raster
            .depth_bias_enable(true)
            .depth_bias_constant_factor(constant)
            .depth_bias_slope_factor(slope)
            .depth_bias_clamp(0.0);
    }
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(true)
        .depth_write_enable(depth_write)
        .depth_compare_op(depth_compare);

    let all_rgba = vk::ColorComponentFlags::RGBA;
    let blend_att = |src_c, dst_c, src_a, dst_a| {
        vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(src_c)
            .dst_color_blend_factor(dst_c)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(src_a)
            .dst_alpha_blend_factor(dst_a)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(all_rgba)
    };
    let color_att = match blend {
        BlendPreset::Replace => vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(all_rgba),
        BlendPreset::DepthOnly => vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::empty()),
        BlendPreset::Phosphor => blend_att(
            vk::BlendFactor::ONE,
            vk::BlendFactor::ONE,
            vk::BlendFactor::ONE,
            vk::BlendFactor::ZERO,
        ).color_blend_op(vk::BlendOp::MAX),
        BlendPreset::Alpha => blend_att(
            vk::BlendFactor::SRC_ALPHA,
            vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
            vk::BlendFactor::ONE,
            vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
        ),
        BlendPreset::PremultAlpha => blend_att(
            vk::BlendFactor::ONE,
            vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
            vk::BlendFactor::ONE,
            vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
        ),
        BlendPreset::OneOne => blend_att(
            vk::BlendFactor::ONE,
            vk::BlendFactor::ONE,
            vk::BlendFactor::ONE,
            vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
        ),
        BlendPreset::SrcAlphaOne => blend_att(
            vk::BlendFactor::SRC_ALPHA,
            vk::BlendFactor::ONE,
            vk::BlendFactor::ONE,
            vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
        ),
        BlendPreset::CrackMul => blend_att(
            vk::BlendFactor::DST_COLOR,
            vk::BlendFactor::SRC_COLOR,
            vk::BlendFactor::ONE,
            vk::BlendFactor::ZERO,
        ),
        BlendPreset::CrosshairInvert => blend_att(
            vk::BlendFactor::ONE_MINUS_DST_COLOR,
            vk::BlendFactor::ONE_MINUS_SRC_COLOR,
            vk::BlendFactor::ZERO,
            vk::BlendFactor::ONE,
        ),
    };
    let color_atts = [color_att];
    let color_blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&color_atts);
    let dyn_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dyn_info = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyn_states);

    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vtx_input)
        .input_assembly_state(&input_asm)
        .viewport_state(&viewport_state)
        .rasterization_state(&raster)
        .multisample_state(&multisample)
        .depth_stencil_state(&depth_stencil)
        .color_blend_state(&color_blend)
        .dynamic_state(&dyn_info)
        .layout(layout)
        .render_pass(render_pass)
        .subpass(0);

    unsafe {
        device
            .create_graphics_pipelines(vk::PipelineCache::null(), &[info], None)
            .map(|v| v[0])
            .map_err(|(_, e)| format!("create_graphics_pipelines: {e:?}"))
    }
}
