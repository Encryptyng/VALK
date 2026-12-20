//! Cached WGSL -> SPIR-V compilation (`OnceLock`), Vulkan render passes, descriptor set
//! layouts, and graphics + compute pipeline builders for the Native Valk Next-Gen Shaderpack.

use std::ffi::CStr;
use std::sync::OnceLock;

use ash::vk;

use crate::{EntityVertex, GpuTerrainVertex, LineVertex, ParticleVertex};

const SHADOW_WGSL: &str = include_str!("shaders/shadow.wgsl");
const GBUFFER_WGSL: &str = include_str!("shaders/gbuffer.wgsl");
const DROPPED_BLOCK_WGSL: &str = include_str!("shaders/dropped_block.wgsl");
const VOLUMETRICS_WGSL: &str = include_str!("shaders/volumetrics.wgsl");
const LIGHTING_WGSL: &str = include_str!("shaders/lighting.wgsl");
const WATER_WGSL: &str = include_str!("shaders/water.wgsl");
const WATER_PARTICLE_INST_WGSL: &str = include_str!("shaders/water_particle_inst.wgsl");
const BLOOM_WGSL: &str = include_str!("shaders/bloom.wgsl");
const TAA_WGSL: &str = include_str!("shaders/taa.wgsl");
const FINAL_WGSL: &str = include_str!("shaders/final_pass.wgsl");

/// Process-wide cached SPIR-V words compiled once from our clean-room WGSL shaders.
/// Preset switches, option edits, and dimension changes incur **0 ms** shader recompilation!
pub(super) struct ValkSpirvCache {
    pub shadow: Vec<u32>,
    pub gbuffer: Vec<u32>,
    pub dropped_block: Vec<u32>,
    pub volumetrics: Vec<u32>,
    pub lighting: Vec<u32>,
    pub water: Vec<u32>,
    pub water_particle_inst: Vec<u32>,
    pub bloom: Vec<u32>,
    pub taa: Vec<u32>,
    pub final_pass: Vec<u32>,
}

fn compile_wgsl_to_spv(wgsl: &str, name: &str) -> Result<Vec<u32>, String> {
    let module = naga::front::wgsl::parse_str(wgsl)
        .map_err(|e| format!("valk wgsl parse ({name}): {}", e.emit_to_string(wgsl)))?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|e| format!("valk wgsl validate ({name}): {e}"))?;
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
    naga::back::spv::write_vec(&module, &info, &options, None)
        .map_err(|e| format!("valk spv write ({name}): {e}"))
}

pub(super) fn get_or_compile_valk_spv() -> Result<&'static ValkSpirvCache, String> {
    static CACHE: OnceLock<Result<ValkSpirvCache, String>> = OnceLock::new();
    match CACHE.get_or_init(|| {
        Ok(ValkSpirvCache {
            shadow: compile_wgsl_to_spv(SHADOW_WGSL, "shadow")?,
            gbuffer: compile_wgsl_to_spv(GBUFFER_WGSL, "gbuffer")?,
            dropped_block: compile_wgsl_to_spv(DROPPED_BLOCK_WGSL, "dropped_block")?,
            volumetrics: compile_wgsl_to_spv(VOLUMETRICS_WGSL, "volumetrics")?,
            lighting: compile_wgsl_to_spv(LIGHTING_WGSL, "lighting")?,
            water: compile_wgsl_to_spv(WATER_WGSL, "water")?,
            water_particle_inst: compile_wgsl_to_spv(WATER_PARTICLE_INST_WGSL, "water_particle_inst")?,
            bloom: compile_wgsl_to_spv(BLOOM_WGSL, "bloom")?,
            taa: compile_wgsl_to_spv(TAA_WGSL, "taa")?,
            final_pass: compile_wgsl_to_spv(FINAL_WGSL, "final_pass")?,
        })
    }) {
        Ok(c) => Ok(c),
        Err(e) => Err(e.clone()),
    }
}

pub(super) struct ValkPipelines {
    pub rp_shadow: vk::RenderPass,
    pub rp_gbuffer: vk::RenderPass,
    pub rp_water: vk::RenderPass,

    // Descriptor set layouts
    pub ubo_dsl: vk::DescriptorSetLayout,
    pub tex2d_dsl: vk::DescriptorSetLayout,
    pub water_env_dsl: vk::DescriptorSetLayout,
    pub vol_dsl: vk::DescriptorSetLayout,
    pub lighting_dsl: vk::DescriptorSetLayout,
    pub bloom_dsl: vk::DescriptorSetLayout,
    pub taa_dsl: vk::DescriptorSetLayout,
    pub final_dsl: vk::DescriptorSetLayout,

    // Pipeline layouts
    pub raster_pl: vk::PipelineLayout,
    pub dropped_pl: vk::PipelineLayout,
    pub water_pl: vk::PipelineLayout,
    pub particle_inst_pl: vk::PipelineLayout,
    pub vol_pl: vk::PipelineLayout,
    pub lighting_pl: vk::PipelineLayout,
    pub bloom_pl: vk::PipelineLayout,
    pub taa_pl: vk::PipelineLayout,
    pub final_pl: vk::PipelineLayout,

    // Shadow graphics pipelines
    pub p_shadow_solid: vk::Pipeline,
    pub p_shadow_cutout: vk::Pipeline,
    pub p_shadow_entity: vk::Pipeline,
    pub p_shadow_box: vk::Pipeline,
    pub p_shadow_extruded: vk::Pipeline,
    pub p_shadow_dropped: vk::Pipeline,

    // G-Buffer graphics pipelines
    pub p_gbuf_solid: vk::Pipeline,
    pub p_gbuf_cutout: vk::Pipeline,
    pub p_gbuf_entity: vk::Pipeline,
    pub p_gbuf_box: vk::Pipeline,
    pub p_gbuf_extruded: vk::Pipeline,
    pub p_gbuf_dropped: vk::Pipeline,
    pub p_gbuf_line: vk::Pipeline,

    // Translucent water / glass / particles graphics pipelines
    pub p_water_terrain: vk::Pipeline,
    pub p_water_entity: vk::Pipeline,
    pub p_additive_entity: vk::Pipeline,
    pub p_water_box: vk::Pipeline,
    pub p_water_particle: vk::Pipeline,
    pub p_water_particle_inst: vk::Pipeline,

    // Compute pipelines
    pub p_volumetrics: vk::Pipeline,
    pub p_lighting: vk::Pipeline,
    pub p_bloom_prefilter: vk::Pipeline,
    pub p_bloom_down: vk::Pipeline,
    pub p_bloom_up: vk::Pipeline,
    pub p_taa: vk::Pipeline,

    // Final fullscreen pipeline (rebuilt if swapchain/offscreen render_pass changes)
    pub final_rp_compat: vk::RenderPass,
    pub p_final: vk::Pipeline,
}

#[inline]
const fn dsl_b(
    binding: u32,
    ty: vk::DescriptorType,
    stages: vk::ShaderStageFlags,
) -> vk::DescriptorSetLayoutBinding<'static> {
    vk::DescriptorSetLayoutBinding {
        binding,
        descriptor_type: ty,
        descriptor_count: 1,
        stage_flags: stages,
        p_immutable_samplers: std::ptr::null(),
        _marker: std::marker::PhantomData,
    }
}

#[inline]
const fn vtx_b<T>(binding: u32, rate: vk::VertexInputRate) -> vk::VertexInputBindingDescription {
    vk::VertexInputBindingDescription {
        binding,
        stride: std::mem::size_of::<T>() as u32,
        input_rate: rate,
    }
}

#[inline]
const fn vtx_a(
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

fn mk_shader_mod(device: &ash::Device, spv: &[u32], label: &str) -> Result<vk::ShaderModule, String> {
    unsafe {
        device
            .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(spv), None)
            .map_err(|e| format!("valk create_shader_module {label}: {e:?}"))
    }
}

fn mk_dsl(
    device: &ash::Device,
    bindings: &[vk::DescriptorSetLayoutBinding<'_>],
    label: &str,
) -> Result<vk::DescriptorSetLayout, String> {
    unsafe {
        device
            .create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(bindings),
                None,
            )
            .map_err(|e| format!("valk create_dsl {label}: {e:?}"))
    }
}

fn mk_pl(
    device: &ash::Device,
    layouts: &[vk::DescriptorSetLayout],
    label: &str,
) -> Result<vk::PipelineLayout, String> {
    unsafe {
        device
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(layouts),
                None,
            )
            .map_err(|e| format!("valk create_pl {label}: {e:?}"))
    }
}

fn mk_compute(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    module: vk::ShaderModule,
    entry: &CStr,
    label: &str,
) -> Result<vk::Pipeline, String> {
    let stage = vk::PipelineShaderStageCreateInfo::default()
        .stage(vk::ShaderStageFlags::COMPUTE)
        .module(module)
        .name(entry);
    let info = [vk::ComputePipelineCreateInfo::default()
        .stage(stage)
        .layout(layout)];
    unsafe {
        device
            .create_compute_pipelines(vk::PipelineCache::null(), &info, None)
            .map_err(|(_, e)| format!("valk create_compute {label}: {e:?}"))
            .map(|v| v[0])
    }
}

#[allow(clippy::too_many_arguments)]
fn mk_gfx(
    device: &ash::Device,
    render_pass: vk::RenderPass,
    layout: vk::PipelineLayout,
    vs_mod: vk::ShaderModule,
    vs_entry: &CStr,
    fs_opt: Option<(vk::ShaderModule, &CStr)>,
    bindings: &[vk::VertexInputBindingDescription],
    attrs: &[vk::VertexInputAttributeDescription],
    topology: vk::PrimitiveTopology,
    cull_mode: vk::CullModeFlags,
    depth_test: bool,
    depth_write: bool,
    depth_bias: bool,
    blend_atts: &[vk::PipelineColorBlendAttachmentState],
    label: &str,
) -> Result<vk::Pipeline, String> {
    let mut stages = Vec::with_capacity(2);
    stages.push(
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vs_mod)
            .name(vs_entry),
    );
    if let Some((fm, fe)) = fs_opt {
        stages.push(
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(fm)
                .name(fe),
        );
    }
    let vi = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(bindings)
        .vertex_attribute_descriptions(attrs);
    let ia = vk::PipelineInputAssemblyStateCreateInfo::default().topology(topology);
    let vp = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(cull_mode)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE) // Negative-height Vulkan viewport!
        .depth_bias_enable(depth_bias)
        .depth_bias_constant_factor(if depth_bias { 1.25 } else { 0.0 })
        .depth_bias_slope_factor(if depth_bias { 1.75 } else { 0.0 })
        .line_width(1.0);
    let ms = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let ds = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(depth_test)
        .depth_write_enable(depth_write)
        .depth_compare_op(if depth_test {
            vk::CompareOp::LESS_OR_EQUAL
        } else {
            vk::CompareOp::ALWAYS
        });
    let cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(blend_atts);
    let dyn_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dyn_st = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyn_states);
    let info = [vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vi)
        .input_assembly_state(&ia)
        .viewport_state(&vp)
        .rasterization_state(&raster)
        .multisample_state(&ms)
        .depth_stencil_state(&ds)
        .color_blend_state(&cb)
        .dynamic_state(&dyn_st)
        .layout(layout)
        .render_pass(render_pass)
        .subpass(0)];
    unsafe {
        device
            .create_graphics_pipelines(vk::PipelineCache::null(), &info, None)
            .map_err(|(_, e)| format!("valk create_gfx {label}: {e:?}"))
            .map(|v| v[0])
    }
}

fn create_rp_shadow(device: &ash::Device) -> Result<vk::RenderPass, String> {
    let atts = [vk::AttachmentDescription::default()
        .format(vk::Format::D32_SFLOAT)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
    let depth_ref = vk::AttachmentReference {
        attachment: 0,
        layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
    };
    let subpasses = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .depth_stencil_attachment(&depth_ref)];
    let depth_stages =
        vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
    let deps = [
        vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::COMPUTE_SHADER | depth_stages)
            .dst_stage_mask(depth_stages)
            .src_access_mask(
                vk::AccessFlags::SHADER_READ | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            )
            .dst_access_mask(
                vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            ),
        vk::SubpassDependency::default()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(depth_stages)
            .dst_stage_mask(vk::PipelineStageFlags::COMPUTE_SHADER)
            .src_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ),
    ];
    unsafe {
        device
            .create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&atts)
                    .subpasses(&subpasses)
                    .dependencies(&deps),
                None,
            )
            .map_err(|e| format!("valk create rp_shadow: {e:?}"))
    }
}

fn create_rp_gbuffer(device: &ash::Device) -> Result<vk::RenderPass, String> {
    let color_att = vk::AttachmentDescription::default()
        .format(vk::Format::R8G8B8A8_UNORM)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    let depth_att = vk::AttachmentDescription::default()
        .format(vk::Format::D32_SFLOAT)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    let atts = [color_att, color_att, depth_att];
    let color_refs = [
        vk::AttachmentReference {
            attachment: 0,
            layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
        },
        vk::AttachmentReference {
            attachment: 1,
            layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
        },
    ];
    let depth_ref = vk::AttachmentReference {
        attachment: 2,
        layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
    };
    let subpasses = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_refs)
        .depth_stencil_attachment(&depth_ref)];
    let depth_stages =
        vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
    let deps = [
        vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(
                vk::PipelineStageFlags::COMPUTE_SHADER
                    | vk::PipelineStageFlags::FRAGMENT_SHADER
                    | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | depth_stages,
            )
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | depth_stages)
            .src_access_mask(
                vk::AccessFlags::SHADER_READ
                    | vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            )
            .dst_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            ),
        vk::SubpassDependency::default()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | depth_stages)
            .dst_stage_mask(
                vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER,
            )
            .src_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            )
            .dst_access_mask(vk::AccessFlags::SHADER_READ),
    ];
    unsafe {
        device
            .create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&atts)
                    .subpasses(&subpasses)
                    .dependencies(&deps),
                None,
            )
            .map_err(|e| format!("valk create rp_gbuffer: {e:?}"))
    }
}

fn create_rp_water(device: &ash::Device) -> Result<vk::RenderPass, String> {
    let hdr_att = vk::AttachmentDescription::default()
        .format(vk::Format::R16G16B16A16_SFLOAT)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::LOAD)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
        .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    // Read-only depth attachment (`DEPTH_STENCIL_READ_ONLY_OPTIMAL`) allows simultaneous hardware
    // depth testing AND `textureLoad(depth_opaque, ...)` in `water.wgsl` with ZERO copy!
    let depth_att = vk::AttachmentDescription::default()
        .format(vk::Format::D32_SFLOAT)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::LOAD)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
        .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    let atts = [hdr_att, depth_att];
    let color_refs = [vk::AttachmentReference {
        attachment: 0,
        layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
    }];
    let depth_ref = vk::AttachmentReference {
        attachment: 1,
        layout: vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL,
    };
    let subpasses = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_refs)
        .depth_stencil_attachment(&depth_ref)];
    let depth_stages =
        vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
    let deps = [
        vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::COMPUTE_SHADER)
            .dst_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | depth_stages
                    | vk::PipelineStageFlags::FRAGMENT_SHADER,
            )
            .src_access_mask(vk::AccessFlags::SHADER_WRITE | vk::AccessFlags::SHADER_READ)
            .dst_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_READ
                    | vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                    | vk::AccessFlags::SHADER_READ,
            ),
        vk::SubpassDependency::default()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(
                vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER,
            )
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ),
    ];
    unsafe {
        device
            .create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&atts)
                    .subpasses(&subpasses)
                    .dependencies(&deps),
                None,
            )
            .map_err(|e| format!("valk create rp_water: {e:?}"))
    }
}

impl ValkPipelines {
    pub fn create(
        device: &ash::Device,
        final_rp: vk::RenderPass,
        dropped_block_ssbo_dsl: vk::DescriptorSetLayout,
        particle_inst_dsl: vk::DescriptorSetLayout,
    ) -> Result<Self, String> {
        let spv = get_or_compile_valk_spv()?;

        let rp_shadow = create_rp_shadow(device)?;
        let rp_gbuffer = create_rp_gbuffer(device)?;
        let rp_water = create_rp_water(device)?;

        let all_stages = vk::ShaderStageFlags::VERTEX
            | vk::ShaderStageFlags::FRAGMENT
            | vk::ShaderStageFlags::COMPUTE;
        let frag = vk::ShaderStageFlags::FRAGMENT;
        let comp = vk::ShaderStageFlags::COMPUTE;

        let ubo_dsl = mk_dsl(
            device,
            &[dsl_b(0, vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC, all_stages)],
            "ubo",
        )?;
        let tex2d_dsl = mk_dsl(
            device,
            &[
                dsl_b(0, vk::DescriptorType::SAMPLED_IMAGE, frag),
                dsl_b(1, vk::DescriptorType::SAMPLER, frag),
            ],
            "tex2d",
        )?;
        let water_env_dsl = mk_dsl(
            device,
            &[
                dsl_b(0, vk::DescriptorType::SAMPLED_IMAGE, frag),
                dsl_b(1, vk::DescriptorType::SAMPLED_IMAGE, frag),
                dsl_b(2, vk::DescriptorType::SAMPLER, frag),
            ],
            "water_env",
        )?;
        let vol_dsl = mk_dsl(
            device,
            &[
                dsl_b(0, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(1, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(2, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(3, vk::DescriptorType::STORAGE_IMAGE, comp),
                dsl_b(4, vk::DescriptorType::SAMPLER, comp),
                dsl_b(5, vk::DescriptorType::SAMPLER, comp),
            ],
            "vol",
        )?;
        let lighting_dsl = mk_dsl(
            device,
            &[
                dsl_b(0, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(1, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(2, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(3, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(4, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(5, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(6, vk::DescriptorType::STORAGE_IMAGE, comp),
                dsl_b(7, vk::DescriptorType::SAMPLER, comp),
                dsl_b(8, vk::DescriptorType::SAMPLER, comp),
            ],
            "lighting",
        )?;
        let bloom_dsl = mk_dsl(
            device,
            &[
                dsl_b(0, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(1, vk::DescriptorType::STORAGE_IMAGE, comp),
                dsl_b(2, vk::DescriptorType::SAMPLER, comp),
                dsl_b(3, vk::DescriptorType::SAMPLED_IMAGE, comp),
            ],
            "bloom",
        )?;
        let taa_dsl = mk_dsl(
            device,
            &[
                dsl_b(0, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(1, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(2, vk::DescriptorType::SAMPLED_IMAGE, comp),
                dsl_b(3, vk::DescriptorType::STORAGE_IMAGE, comp),
                dsl_b(4, vk::DescriptorType::SAMPLER, comp),
            ],
            "taa",
        )?;
        let final_dsl = mk_dsl(
            device,
            &[
                dsl_b(0, vk::DescriptorType::SAMPLED_IMAGE, frag),
                dsl_b(1, vk::DescriptorType::SAMPLED_IMAGE, frag),
                dsl_b(2, vk::DescriptorType::SAMPLER, frag),
            ],
            "final",
        )?;

        let raster_pl = mk_pl(device, &[ubo_dsl, tex2d_dsl], "raster")?;
        let dropped_pl = mk_pl(device, &[ubo_dsl, tex2d_dsl, dropped_block_ssbo_dsl], "dropped")?;
        let water_pl = mk_pl(device, &[ubo_dsl, tex2d_dsl, water_env_dsl], "water")?;
        let particle_inst_pl = mk_pl(device, &[ubo_dsl, tex2d_dsl, particle_inst_dsl], "particle_inst")?;
        let vol_pl = mk_pl(device, &[ubo_dsl, vol_dsl], "vol")?;
        let lighting_pl = mk_pl(device, &[ubo_dsl, lighting_dsl], "lighting")?;
        let bloom_pl = mk_pl(device, &[bloom_dsl], "bloom")?;
        let taa_pl = mk_pl(device, &[ubo_dsl, taa_dsl], "taa")?;
        let final_pl = mk_pl(device, &[ubo_dsl, final_dsl], "final")?;

        // Compile temporary Vulkan ShaderModules (destroyed immediately after pipeline creation)
        let m_shadow = mk_shader_mod(device, &spv.shadow, "shadow")?;
        let m_gbuf = mk_shader_mod(device, &spv.gbuffer, "gbuffer")?;
        let m_dropped = mk_shader_mod(device, &spv.dropped_block, "dropped_block")?;
        let m_vol = mk_shader_mod(device, &spv.volumetrics, "volumetrics")?;
        let m_light = mk_shader_mod(device, &spv.lighting, "lighting")?;
        let m_water = mk_shader_mod(device, &spv.water, "water")?;
        let m_pinst = mk_shader_mod(device, &spv.water_particle_inst, "water_particle_inst")?;
        let m_bloom = mk_shader_mod(device, &spv.bloom, "bloom")?;
        let m_taa = mk_shader_mod(device, &spv.taa, "taa")?;
        let m_final = mk_shader_mod(device, &spv.final_pass, "final")?;

        // Vertex input descriptions
        let terrain_b = [vtx_b::<GpuTerrainVertex>(0, vk::VertexInputRate::VERTEX)];
        let terrain_a = [
            vtx_a(0, 0, vk::Format::R16G16B16A16_UINT, 0),
            vtx_a(1, 0, vk::Format::R16G16_UNORM, 8),
            vtx_a(2, 0, vk::Format::R8G8B8A8_UNORM, 12),
        ];
        let entity_b = [vtx_b::<EntityVertex>(0, vk::VertexInputRate::VERTEX)];
        let entity_a = [
            vtx_a(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
            vtx_a(1, 0, vk::Format::R32G32_SFLOAT, 12),
            vtx_a(2, 0, vk::Format::R32G32B32_SFLOAT, 20),
            vtx_a(3, 0, vk::Format::R32G32B32A32_SFLOAT, 32),
        ];
        let box_b = [vtx_b::<valkyria_models::GpuEntityBoxInstance>(0, vk::VertexInputRate::INSTANCE)];
        let box_a = [
            vtx_a(0, 0, vk::Format::R32G32B32A32_SFLOAT, 0),
            vtx_a(1, 0, vk::Format::R32G32B32A32_SFLOAT, 16),
            vtx_a(2, 0, vk::Format::R32G32B32A32_SFLOAT, 32),
            vtx_a(3, 0, vk::Format::R32G32B32A32_UINT, 48),
        ];
        let extr_b = [
            vtx_b::<valkyria_models::held_item_3d::GpuExtrudedSpriteVertex>(0, vk::VertexInputRate::VERTEX),
            vtx_b::<valkyria_models::held_item_3d::GpuExtrudedItemInstance>(1, vk::VertexInputRate::INSTANCE),
        ];
        let extr_a = [
            vtx_a(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
            vtx_a(1, 0, vk::Format::R32G32_SFLOAT, 12),
            vtx_a(2, 0, vk::Format::R32_UINT, 20),
            vtx_a(3, 1, vk::Format::R32G32B32A32_SFLOAT, 0),
            vtx_a(4, 1, vk::Format::R32G32B32A32_SFLOAT, 16),
            vtx_a(5, 1, vk::Format::R32G32B32A32_SFLOAT, 32),
            vtx_a(6, 1, vk::Format::R32G32B32A32_SFLOAT, 48),
            vtx_a(7, 1, vk::Format::R32G32B32A32_SFLOAT, 64),
            vtx_a(8, 1, vk::Format::R32G32B32A32_SFLOAT, 80),
        ];
        let part_b = [vtx_b::<ParticleVertex>(0, vk::VertexInputRate::VERTEX)];
        let part_a = [
            vtx_a(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
            vtx_a(1, 0, vk::Format::R32G32_SFLOAT, 12),
            vtx_a(2, 0, vk::Format::R32G32B32A32_SFLOAT, 20),
        ];
        let line_b = [vtx_b::<LineVertex>(0, vk::VertexInputRate::VERTEX)];
        let line_a = [
            vtx_a(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
            vtx_a(1, 0, vk::Format::R32G32B32A32_SFLOAT, 12),
        ];

        let no_blend = vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::RGBA);
        let alpha_blend = vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA);
        let gbuf_blends = [no_blend, no_blend];
        let water_blends = [alpha_blend];
        // Glow sprites carry their falloff in RGB. Preserve the scene and its HDR alpha.
        let additive_blends = [alpha_blend
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(vk::BlendFactor::ONE)
            .src_alpha_blend_factor(vk::BlendFactor::ZERO)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE)];
        let final_blends = [no_blend];

        let tri = vk::PrimitiveTopology::TRIANGLE_LIST;
        let line = vk::PrimitiveTopology::LINE_LIST;

        // Shadow pipelines (depth-only!)
        let p_shadow_solid = mk_gfx(
            device, rp_shadow, raster_pl, m_shadow, c"vs_terrain_solid", None,
            &terrain_b, &terrain_a, tri, vk::CullModeFlags::NONE, true, true, true, &[], "shadow_solid",
        )?;
        let p_shadow_cutout = mk_gfx(
            device, rp_shadow, raster_pl, m_shadow, c"vs_terrain_cutout", Some((m_shadow, c"fs_cutout")),
            &terrain_b, &terrain_a, tri, vk::CullModeFlags::NONE, true, true, true, &[], "shadow_cutout",
        )?;
        let p_shadow_entity = mk_gfx(
            device, rp_shadow, raster_pl, m_shadow, c"vs_entity", Some((m_shadow, c"fs_cutout")),
            &entity_b, &entity_a, tri, vk::CullModeFlags::NONE, true, true, true, &[], "shadow_entity",
        )?;
        let p_shadow_box = mk_gfx(
            device, rp_shadow, raster_pl, m_shadow, c"vs_box", Some((m_shadow, c"fs_cutout")),
            &box_b, &box_a, tri, vk::CullModeFlags::NONE, true, true, true, &[], "shadow_box",
        )?;
        let p_shadow_extruded = mk_gfx(
            device, rp_shadow, raster_pl, m_shadow, c"vs_extruded", Some((m_shadow, c"fs_cutout")),
            &extr_b, &extr_a, tri, vk::CullModeFlags::NONE, true, true, true, &[], "shadow_extruded",
        )?;
        let p_shadow_dropped = mk_gfx(
            device, rp_shadow, dropped_pl, m_dropped, c"vs_shadow", Some((m_dropped, c"fs_shadow")),
            &[], &[], tri, vk::CullModeFlags::NONE, true, true, true, &[], "shadow_dropped",
        )?;

        // G-Buffer pipelines (2-RT RGBA8 + D32F!)
        let p_gbuf_solid = mk_gfx(
            device, rp_gbuffer, raster_pl, m_gbuf, c"vs_terrain", Some((m_gbuf, c"fs_solid")),
            &terrain_b, &terrain_a, tri, vk::CullModeFlags::BACK, true, true, false, &gbuf_blends, "gbuf_solid",
        )?;
        let p_gbuf_cutout = mk_gfx(
            device, rp_gbuffer, raster_pl, m_gbuf, c"vs_terrain", Some((m_gbuf, c"fs_cutout")),
            &terrain_b, &terrain_a, tri, vk::CullModeFlags::NONE, true, true, false, &gbuf_blends, "gbuf_cutout",
        )?;
        let p_gbuf_entity = mk_gfx(
            device, rp_gbuffer, raster_pl, m_gbuf, c"vs_entity", Some((m_gbuf, c"fs_cutout")),
            &entity_b, &entity_a, tri, vk::CullModeFlags::NONE, true, true, false, &gbuf_blends, "gbuf_entity",
        )?;
        let p_gbuf_box = mk_gfx(
            device, rp_gbuffer, raster_pl, m_gbuf, c"vs_box", Some((m_gbuf, c"fs_cutout")),
            &box_b, &box_a, tri, vk::CullModeFlags::NONE, true, true, false, &gbuf_blends, "gbuf_box",
        )?;
        let p_gbuf_extruded = mk_gfx(
            device, rp_gbuffer, raster_pl, m_gbuf, c"vs_extruded", Some((m_gbuf, c"fs_cutout")),
            &extr_b, &extr_a, tri, vk::CullModeFlags::NONE, true, true, false, &gbuf_blends, "gbuf_extruded",
        )?;
        let p_gbuf_dropped = mk_gfx(
            device, rp_gbuffer, dropped_pl, m_dropped, c"vs_gbuf", Some((m_dropped, c"fs_gbuf")),
            &[], &[], tri, vk::CullModeFlags::NONE, true, true, false, &gbuf_blends, "gbuf_dropped",
        )?;
        let p_gbuf_line = mk_gfx(
            device, rp_gbuffer, raster_pl, m_gbuf, c"vs_line", Some((m_gbuf, c"fs_line")),
            &line_b, &line_a, line, vk::CullModeFlags::NONE, true, false, false, &gbuf_blends, "gbuf_line",
        )?;

        // Translucent Water / Glass / Particles pipelines (read-only depth test, alpha blend onto hdr_lit)
        let p_water_terrain = mk_gfx(
            device, rp_water, water_pl, m_water, c"vs_terrain_trans", Some((m_water, c"fs_water")),
            &terrain_b, &terrain_a, tri, vk::CullModeFlags::BACK, true, false, false, &water_blends, "water_terrain",
        )?;
        let p_water_entity = mk_gfx(
            device, rp_water, water_pl, m_water, c"vs_entity_trans", Some((m_water, c"fs_water")),
            &entity_b, &entity_a, tri, vk::CullModeFlags::NONE, true, false, false, &water_blends, "water_entity",
        )?;
        let p_additive_entity = mk_gfx(
            device, rp_water, water_pl, m_water, c"vs_entity_trans", Some((m_water, c"fs_additive")),
            &entity_b, &entity_a, tri, vk::CullModeFlags::NONE, true, false, false, &additive_blends, "additive_entity",
        )?;
        let p_water_box = mk_gfx(
            device, rp_water, water_pl, m_water, c"vs_box_trans", Some((m_water, c"fs_water")),
            &box_b, &box_a, tri, vk::CullModeFlags::NONE, true, false, false, &water_blends, "water_box",
        )?;
        let p_water_particle = mk_gfx(
            device, rp_water, water_pl, m_water, c"vs_particle", Some((m_water, c"fs_water")),
            &part_b, &part_a, tri, vk::CullModeFlags::NONE, true, false, false, &water_blends, "water_particle",
        )?;
        let p_water_particle_inst = mk_gfx(
            device, rp_water, particle_inst_pl, m_pinst, c"vs_particle_inst", Some((m_pinst, c"fs_particle_inst")),
            &[], &[], tri, vk::CullModeFlags::NONE, true, false, false, &water_blends, "water_pinst",
        )?;

        // Compute pipelines
        let p_volumetrics = mk_compute(device, vol_pl, m_vol, c"cs_volumetrics", "volumetrics")?;
        let p_lighting = mk_compute(device, lighting_pl, m_light, c"cs_lighting", "lighting")?;
        let p_bloom_prefilter = mk_compute(device, bloom_pl, m_bloom, c"cs_prefilter", "bloom_prefilter")?;
        let p_bloom_down = mk_compute(device, bloom_pl, m_bloom, c"cs_downsample", "bloom_down")?;
        let p_bloom_up = mk_compute(device, bloom_pl, m_bloom, c"cs_upsample", "bloom_up")?;
        let p_taa = mk_compute(device, taa_pl, m_taa, c"cs_taa", "taa")?;

        // Final fullscreen filmic tonemap pipeline
        let p_final = mk_gfx(
            device, final_rp, final_pl, m_final, c"vs_final", Some((m_final, c"fs_final")),
            &[], &[], tri, vk::CullModeFlags::NONE, false, false, false, &final_blends, "final",
        )?;

        unsafe {
            for m in [
                m_shadow, m_gbuf, m_dropped, m_vol, m_light, m_water, m_pinst, m_bloom, m_taa,
                m_final,
            ] {
                device.destroy_shader_module(m, None);
            }
        }

        Ok(Self {
            rp_shadow,
            rp_gbuffer,
            rp_water,
            ubo_dsl,
            tex2d_dsl,
            water_env_dsl,
            vol_dsl,
            lighting_dsl,
            bloom_dsl,
            taa_dsl,
            final_dsl,
            raster_pl,
            dropped_pl,
            water_pl,
            particle_inst_pl,
            vol_pl,
            lighting_pl,
            bloom_pl,
            taa_pl,
            final_pl,
            p_shadow_solid,
            p_shadow_cutout,
            p_shadow_entity,
            p_shadow_box,
            p_shadow_extruded,
            p_shadow_dropped,
            p_gbuf_solid,
            p_gbuf_cutout,
            p_gbuf_entity,
            p_gbuf_box,
            p_gbuf_extruded,
            p_gbuf_dropped,
            p_gbuf_line,
            p_water_terrain,
            p_water_entity,
            p_additive_entity,
            p_water_box,
            p_water_particle,
            p_water_particle_inst,
            p_volumetrics,
            p_lighting,
            p_bloom_prefilter,
            p_bloom_down,
            p_bloom_up,
            p_taa,
            final_rp_compat: final_rp,
            p_final,
        })
    }

    /// Rebuilds ONLY `p_final` when switching between swapchain and offscreen render passes.
    pub fn rebuild_final_pipeline(
        &mut self,
        device: &ash::Device,
        final_rp: vk::RenderPass,
    ) -> Result<(), String> {
        if self.final_rp_compat == final_rp {
            return Ok(());
        }
        let spv = get_or_compile_valk_spv()?;
        let m_final = mk_shader_mod(device, &spv.final_pass, "final_rebuild")?;
        let no_blend = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let new_pipe = mk_gfx(
            device,
            final_rp,
            self.final_pl,
            m_final,
            c"vs_final",
            Some((m_final, c"fs_final")),
            &[],
            &[],
            vk::PrimitiveTopology::TRIANGLE_LIST,
            vk::CullModeFlags::NONE,
            false,
            false,
            false,
            &no_blend,
            "final_rebuild",
        );
        unsafe {
            device.destroy_shader_module(m_final, None);
        }
        let new_pipe = new_pipe?;
        unsafe {
            if self.p_final != vk::Pipeline::null() {
                device.destroy_pipeline(self.p_final, None);
            }
        }
        self.p_final = new_pipe;
        self.final_rp_compat = final_rp;
        Ok(())
    }

    pub unsafe fn destroy(&mut self, device: &ash::Device) {
        unsafe {
            for p in [
                self.p_shadow_solid,
                self.p_shadow_cutout,
                self.p_shadow_entity,
                self.p_shadow_box,
                self.p_shadow_extruded,
                self.p_shadow_dropped,
                self.p_gbuf_solid,
                self.p_gbuf_cutout,
                self.p_gbuf_entity,
                self.p_gbuf_box,
                self.p_gbuf_extruded,
                self.p_gbuf_dropped,
                self.p_gbuf_line,
                self.p_water_terrain,
                self.p_water_entity,
                self.p_additive_entity,
                self.p_water_box,
                self.p_water_particle,
                self.p_water_particle_inst,
                self.p_volumetrics,
                self.p_lighting,
                self.p_bloom_prefilter,
                self.p_bloom_down,
                self.p_bloom_up,
                self.p_taa,
                self.p_final,
            ] {
                if p != vk::Pipeline::null() {
                    device.destroy_pipeline(p, None);
                }
            }
            for pl in [
                self.raster_pl,
                self.dropped_pl,
                self.water_pl,
                self.particle_inst_pl,
                self.vol_pl,
                self.lighting_pl,
                self.bloom_pl,
                self.taa_pl,
                self.final_pl,
            ] {
                if pl != vk::PipelineLayout::null() {
                    device.destroy_pipeline_layout(pl, None);
                }
            }
            for dsl in [
                self.ubo_dsl,
                self.tex2d_dsl,
                self.water_env_dsl,
                self.vol_dsl,
                self.lighting_dsl,
                self.bloom_dsl,
                self.taa_dsl,
                self.final_dsl,
            ] {
                if dsl != vk::DescriptorSetLayout::null() {
                    device.destroy_descriptor_set_layout(dsl, None);
                }
            }
            for rp in [self.rp_shadow, self.rp_gbuffer, self.rp_water] {
                if rp != vk::RenderPass::null() {
                    device.destroy_render_pass(rp, None);
                }
            }
        }
    }
}
