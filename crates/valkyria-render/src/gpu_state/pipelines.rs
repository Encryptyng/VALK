//! Deduplicated `wgpu` bind-group-layout and render-pipeline builder helpers for `GpuState`.

use valkyria_models::GpuExtrudedSpriteVertex;
use valkyria_particles::GpuParticleInstance;

use crate::camera::LineVertex;
use crate::glint_and_fb_capture::GLINT_SHADER_WGSL;
use crate::gpu_buffers::{
    GpuTerrainVertex, entity_vertex_layout, particle_vertex_layout, ui_vertex_layout,
};
use crate::mesher::TerrainVertex;
use crate::types::{GpuNametagVertex, ParticleGlobalsUniform};
use crate::{
    DROPPED_BLOCK_GLINT_SHADER_WGSL, DROPPED_BLOCK_SHADER_WGSL, ENTITY_BOX_GLINT_SHADER_WGSL,
    ENTITY_BOX_SHADER_WGSL, EXTRUDED_ITEM_GLINT_SHADER_WGSL, EXTRUDED_ITEM_SHADER_WGSL,
    RENDER_UI_SHADER_WGSL,
};

const BLEND_ADDITIVE_ONE_OVER: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent::OVER,
};

const BLEND_GLINT_INST: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

const BLEND_ADDITIVE_SRC_ALPHA: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent::OVER,
};

const BLEND_CRACK_MUL: wgpu::BlendState = wgpu::BlendState {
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
};

const BLEND_CROSSHAIR_INVERT: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::OneMinusDst,
        dst_factor: wgpu::BlendFactor::OneMinusSrc,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

const CRACK_DEPTH_BIAS: wgpu::DepthBiasState = wgpu::DepthBiasState {
    constant: -3,
    slope_scale: -3.0,
    clamp: 0.0,
};

#[inline]
const fn depth_state(
    write: bool,
    compare: wgpu::CompareFunction,
    bias: wgpu::DepthBiasState,
) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: wgpu::TextureFormat::Depth32Float,
        depth_write_enabled: write,
        depth_compare: compare,
        stencil: wgpu::StencilState {
            front: wgpu::StencilFaceState::IGNORE,
            back: wgpu::StencilFaceState::IGNORE,
            read_mask: 0,
            write_mask: 0,
        },
        bias,
    }
}

const DEPTH_WRITE_LE: Option<wgpu::DepthStencilState> = Some(depth_state(
    true,
    wgpu::CompareFunction::LessEqual,
    wgpu::DepthBiasState {
        constant: 0,
        slope_scale: 0.0,
        clamp: 0.0,
    },
));
const DEPTH_WRITE_LT: Option<wgpu::DepthStencilState> = Some(depth_state(
    true,
    wgpu::CompareFunction::Less,
    wgpu::DepthBiasState {
        constant: 0,
        slope_scale: 0.0,
        clamp: 0.0,
    },
));
const DEPTH_READ_LT: Option<wgpu::DepthStencilState> = Some(depth_state(
    false,
    wgpu::CompareFunction::Less,
    wgpu::DepthBiasState {
        constant: 0,
        slope_scale: 0.0,
        clamp: 0.0,
    },
));
const DEPTH_READ_LE: Option<wgpu::DepthStencilState> = Some(depth_state(
    false,
    wgpu::CompareFunction::LessEqual,
    wgpu::DepthBiasState {
        constant: 0,
        slope_scale: 0.0,
        clamp: 0.0,
    },
));
const DEPTH_READ_LE_BIASED: Option<wgpu::DepthStencilState> = Some(depth_state(
    false,
    wgpu::CompareFunction::LessEqual,
    CRACK_DEPTH_BIAS,
));
const DEPTH_READ_EQ: Option<wgpu::DepthStencilState> = Some(depth_state(
    false,
    wgpu::CompareFunction::Equal,
    wgpu::DepthBiasState {
        constant: 0,
        slope_scale: 0.0,
        clamp: 0.0,
    },
));
const DEPTH_ALWAYS: Option<wgpu::DepthStencilState> = Some(depth_state(
    false,
    wgpu::CompareFunction::Always,
    wgpu::DepthBiasState {
        constant: 0,
        slope_scale: 0.0,
        clamp: 0.0,
    },
));

#[inline]
pub(crate) fn create_uniform_bgl(
    device: &wgpu::Device,
    label: &str,
    visibility: wgpu::ShaderStages,
) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

#[inline]
pub(crate) fn create_tex_sampler_bgl(
    device: &wgpu::Device,
    label: &str,
    view_dimension: wgpu::TextureViewDimension,
) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

#[inline]
fn create_wgsl_module(device: &wgpu::Device, label: &str, src: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    })
}

#[inline]
fn create_pipeline_layout(
    device: &wgpu::Device,
    label: &str,
    bind_group_layouts: &[&wgpu::BindGroupLayout],
) -> wgpu::PipelineLayout {
    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts,
        push_constant_ranges: &[],
    })
}

#[inline]
const fn buf_bgl_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    ty: wgpu::BufferBindingType,
    min_binding_size: Option<std::num::NonZeroU64>,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size,
        },
        count: None,
    }
}

struct PipelineSpec<'a> {
    label: &'a str,
    layout: &'a wgpu::PipelineLayout,
    shader: &'a wgpu::ShaderModule,
    vs: &'a str,
    fs: &'a str,
    buffers: &'a [wgpu::VertexBufferLayout<'a>],
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    write_mask: wgpu::ColorWrites,
    topology: wgpu::PrimitiveTopology,
    cull_mode: Option<wgpu::Face>,
    depth_stencil: Option<wgpu::DepthStencilState>,
}

fn build_pipeline(device: &wgpu::Device, s: PipelineSpec<'_>) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(s.label),
        layout: Some(s.layout),
        vertex: wgpu::VertexState {
            module: s.shader,
            entry_point: Some(s.vs),
            buffers: s.buffers,
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: s.shader,
            entry_point: Some(s.fs),
            targets: &[Some(wgpu::ColorTargetState {
                format: s.format,
                blend: s.blend,
                write_mask: s.write_mask,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: s.topology,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: s.cull_mode,
            ..Default::default()
        },
        depth_stencil: s.depth_stencil,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

pub(crate) struct WgpuPipelineSet {
    pub(crate) particle_inst_bgl: wgpu::BindGroupLayout,
    pub(crate) entity_box_tex_bgl: wgpu::BindGroupLayout,
    pub(crate) entity_box_storage_bgl: wgpu::BindGroupLayout,
    pub(crate) dropped_block_storage_bgl: wgpu::BindGroupLayout,
    pub(crate) nametag_bgl: wgpu::BindGroupLayout,

    pub(crate) glint_pipeline: wgpu::RenderPipeline,
    pub(crate) solid_pipeline: wgpu::RenderPipeline,
    pub(crate) opaque_pipeline: wgpu::RenderPipeline,
    pub(crate) solid_greedy_pipeline: wgpu::RenderPipeline,
    pub(crate) solid_greedy_far_pipeline: wgpu::RenderPipeline,
    pub(crate) cutout_greedy_pipeline: wgpu::RenderPipeline,
    pub(crate) cutout_greedy_far_pipeline: wgpu::RenderPipeline,
    pub(crate) translucent_greedy_pipeline: wgpu::RenderPipeline,
    pub(crate) translucent_greedy_far_pipeline: wgpu::RenderPipeline,
    pub(crate) translucent_pipeline: wgpu::RenderPipeline,
    pub(crate) crack_pipeline: wgpu::RenderPipeline,
    pub(crate) particle_pipeline: wgpu::RenderPipeline,
    pub(crate) particle_inst_pipeline: wgpu::RenderPipeline,
    pub(crate) entity_pipeline: wgpu::RenderPipeline,
    pub(crate) entity_culled_pipeline: wgpu::RenderPipeline,
    pub(crate) paper_doll_pipeline: wgpu::RenderPipeline,
    pub(crate) entity_translucent_pipeline: wgpu::RenderPipeline,
    pub(crate) entity_additive_pipeline: wgpu::RenderPipeline,
    pub(crate) crack_entity_pipeline: wgpu::RenderPipeline,
    pub(crate) fp_overlay_pipeline: wgpu::RenderPipeline,
    pub(crate) entity_box_opaque_pipeline: wgpu::RenderPipeline,
    pub(crate) entity_box_glint_pipeline: wgpu::RenderPipeline,
    pub(crate) entity_box_translucent_pipeline: wgpu::RenderPipeline,
    pub(crate) dropped_block_pipeline: wgpu::RenderPipeline,
    pub(crate) dropped_block_glint_pipeline: wgpu::RenderPipeline,
    pub(crate) extruded_item_pipeline: wgpu::RenderPipeline,
    pub(crate) extruded_item_glint_pipeline: wgpu::RenderPipeline,
    pub(crate) line_pipeline: wgpu::RenderPipeline,
    pub(crate) sky_backdrop_pipeline: wgpu::RenderPipeline,
    pub(crate) sky_star_pipeline: wgpu::RenderPipeline,
    pub(crate) sky_star_static_pipeline: wgpu::RenderPipeline,
    pub(crate) sky_world_pipeline: wgpu::RenderPipeline,
    pub(crate) sky_celestial_pipeline: wgpu::RenderPipeline,
    pub(crate) sky_end_pipeline: wgpu::RenderPipeline,
    pub(crate) panorama_cube_pipeline: wgpu::RenderPipeline,
    pub(crate) panorama_blur_pipeline: wgpu::RenderPipeline,
    pub(crate) panorama_present_pipeline: wgpu::RenderPipeline,
    pub(crate) sky_tex_world_pipeline: wgpu::RenderPipeline,
    pub(crate) cloud_depth_pipeline: wgpu::RenderPipeline,
    pub(crate) cloud_color_pipeline: wgpu::RenderPipeline,
    pub(crate) shadow_pipeline: wgpu::RenderPipeline,
    pub(crate) world_border_pipeline: wgpu::RenderPipeline,
    pub(crate) ui_pipeline: wgpu::RenderPipeline,
    pub(crate) ui_depth_pipeline: wgpu::RenderPipeline,
    pub(crate) crosshair_invert_depth_pipeline: wgpu::RenderPipeline,
    pub(crate) trail_pipeline: wgpu::RenderPipeline,
    pub(crate) fxaa_pipeline: wgpu::RenderPipeline,
    pub(crate) menu_focus_pipeline: wgpu::RenderPipeline,
    pub(crate) nametag_pipeline: wgpu::RenderPipeline,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_wgpu_pipelines(
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
    camera_bgl: &wgpu::BindGroupLayout,
    texture_bgl: &wgpu::BindGroupLayout,
    ui_bgl: &wgpu::BindGroupLayout,
    glint_bgl: &wgpu::BindGroupLayout,
    entity_light_bgl: &wgpu::BindGroupLayout,
) -> WgpuPipelineSet {
    let ro_storage = wgpu::BufferBindingType::Storage { read_only: true };
    let vtx = wgpu::ShaderStages::VERTEX;
    let tri = wgpu::PrimitiveTopology::TriangleList;
    let all = wgpu::ColorWrites::ALL;
    let rep = Some(wgpu::BlendState::REPLACE);
    let alpha = Some(wgpu::BlendState::ALPHA_BLENDING);
    let premult = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);

    let particle_inst_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("particle-inst-bgl"),
        entries: &[
            buf_bgl_entry(
                0,
                vtx,
                wgpu::BufferBindingType::Uniform,
                std::num::NonZeroU64::new(std::mem::size_of::<ParticleGlobalsUniform>() as u64),
            ),
            buf_bgl_entry(
                1,
                vtx,
                ro_storage,
                std::num::NonZeroU64::new(std::mem::size_of::<GpuParticleInstance>() as u64),
            ),
        ],
    });
    let entity_box_tex_bgl = create_tex_sampler_bgl(
        device,
        "entity-box-tex-array-bgl",
        wgpu::TextureViewDimension::D2Array,
    );
    let entity_box_storage_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("entity-box-storage-bgl"),
        entries: &[buf_bgl_entry(0, vtx, ro_storage, None)],
    });
    let dropped_block_storage_bgl =
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("dropped-block-storage-bgl"),
            entries: &[
                buf_bgl_entry(0, vtx, ro_storage, None),
                buf_bgl_entry(1, vtx, ro_storage, None),
            ],
        });
    let nametag_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("nametag-globals-bgl"),
        entries: &[
            buf_bgl_entry(0, vtx, wgpu::BufferBindingType::Uniform, None),
            buf_bgl_entry(1, vtx, ro_storage, None),
        ],
    });

    // Pipeline layouts
    let glint_layout = create_pipeline_layout(device, "glint-pipeline-layout", &[camera_bgl, texture_bgl, glint_bgl]);
    let terrain_layout = create_pipeline_layout(device, "terrain-pipeline-layout", &[camera_bgl, texture_bgl, texture_bgl]);
    let sky_tex_layout = create_pipeline_layout(device, "sky-tex-pipeline-layout", &[camera_bgl, texture_bgl]);
    let entity_layout = create_pipeline_layout(device, "entity-pipeline-layout", &[camera_bgl, texture_bgl, texture_bgl, entity_light_bgl]);
    let particle_inst_layout = create_pipeline_layout(device, "particle-inst-pipeline-layout", &[camera_bgl, texture_bgl, &particle_inst_bgl]);
    let terrain_array_layout = create_pipeline_layout(device, "terrain-array-pipeline-layout", &[camera_bgl, &entity_box_tex_bgl, texture_bgl, &entity_box_storage_bgl]);
    let entity_box_layout = create_pipeline_layout(device, "entity-box-pipeline-layout", &[camera_bgl, &entity_box_tex_bgl, texture_bgl, &entity_box_storage_bgl]);
    let entity_box_glint_layout = create_pipeline_layout(device, "entity-box-glint-pipeline-layout", &[camera_bgl, texture_bgl, glint_bgl, &entity_box_storage_bgl]);
    let dropped_block_layout = create_pipeline_layout(device, "dropped-block-pipeline-layout", &[camera_bgl, texture_bgl, texture_bgl, &dropped_block_storage_bgl]);
    let dropped_block_glint_layout = create_pipeline_layout(device, "dropped-block-glint-pipeline-layout", &[camera_bgl, texture_bgl, glint_bgl, &dropped_block_storage_bgl]);
    let extruded_item_layout = create_pipeline_layout(device, "extruded-item-pipeline-layout", &[camera_bgl, texture_bgl, texture_bgl, &entity_box_storage_bgl]);
    let extruded_item_glint_layout = create_pipeline_layout(device, "extruded-item-glint-pipeline-layout", &[camera_bgl, texture_bgl, glint_bgl, &entity_box_storage_bgl]);
    let line_layout = create_pipeline_layout(device, "line-pipeline-layout", &[camera_bgl]);
    let ui_layout = create_pipeline_layout(device, "ui-pipeline-layout", &[ui_bgl]);
    let nametag_layout = create_pipeline_layout(device, "nametag-pipeline-layout", &[ui_bgl, &nametag_bgl]);
    let menu_depth = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("menu-depth"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    });
    let focus_layout = create_pipeline_layout(device, "menu-focus-layout", &[texture_bgl, &menu_depth]);
    let fxaa_layout = create_pipeline_layout(device, "fxaa-pipeline-layout", &[texture_bgl]);

    // Shader modules
    let glint_shader = create_wgsl_module(device, "glint-wgsl", GLINT_SHADER_WGSL);
    let terrain_shader = create_wgsl_module(device, "terrain-wgsl", include_str!("../terrain.wgsl"));
    let particle_inst_shader = create_wgsl_module(device, "particle-inst-wgsl", include_str!("../particle_inst.wgsl"));
    let entity_shader = create_wgsl_module(device, "entity-wgsl", include_str!("../entity.wgsl"));
    let terrain_array_shader = create_wgsl_module(device, "terrain-array-wgsl", include_str!("../terrain_array.wgsl"));
    let entity_box_shader = create_wgsl_module(device, "entity-box-wgsl", ENTITY_BOX_SHADER_WGSL);
    let entity_box_glint_shader = create_wgsl_module(device, "entity-box-glint-wgsl", ENTITY_BOX_GLINT_SHADER_WGSL);
    let dropped_block_shader = create_wgsl_module(device, "dropped-block-wgsl", DROPPED_BLOCK_SHADER_WGSL);
    let dropped_block_glint_shader = create_wgsl_module(device, "dropped-block-glint-wgsl", DROPPED_BLOCK_GLINT_SHADER_WGSL);
    let extruded_item_shader = create_wgsl_module(device, "extruded-item-wgsl", EXTRUDED_ITEM_SHADER_WGSL);
    let extruded_item_glint_shader = create_wgsl_module(device, "extruded-item-glint-wgsl", EXTRUDED_ITEM_GLINT_SHADER_WGSL);
    let line_shader = create_wgsl_module(device, "line-wgsl", include_str!("../line.wgsl"));
    let sky_tex_shader = create_wgsl_module(device, "sky-tex-wgsl", include_str!("../sky_tex.wgsl"));
    let ui_shader = create_wgsl_module(device, "ui-wgsl", RENDER_UI_SHADER_WGSL);
    let nametag_shader = create_wgsl_module(device, "nametag-wgsl", include_str!("../nametag.wgsl"));
    let focus_shader = create_wgsl_module(device, "menu-focus", include_str!("../menu_focus.wgsl"));
    let fxaa_shader = create_wgsl_module(device, "fxaa-shader", include_str!("../fxaa.wgsl"));

    // Shared vertex buffer layouts
    let vtx_terrain = [GpuTerrainVertex::desc()];
    let vtx_crack = [TerrainVertex::desc()];
    let vtx_particle = [particle_vertex_layout()];
    let vtx_entity = [entity_vertex_layout()];
    let vtx_line = [LineVertex::desc()];
    let vtx_ui = [ui_vertex_layout()];
    let extruded_attrs = [
        wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
        wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Float32x2 },
        wgpu::VertexAttribute { offset: 20, shader_location: 2, format: wgpu::VertexFormat::Uint32 },
    ];
    let vtx_extruded = [wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuExtrudedSpriteVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &extruded_attrs,
    }];
    let nametag_attrs = [
        wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x2 },
        wgpu::VertexAttribute { offset: 8, shader_location: 1, format: wgpu::VertexFormat::Float32x2 },
        wgpu::VertexAttribute { offset: 16, shader_location: 2, format: wgpu::VertexFormat::Float32x4 },
        wgpu::VertexAttribute { offset: 32, shader_location: 3, format: wgpu::VertexFormat::Uint32 },
    ];
    let vtx_nametag = [wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuNametagVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &nametag_attrs,
    }];

    macro_rules! pipe {
        ($label:expr, $layout:expr, $shader:expr, $vs:expr, $fs:expr, $bufs:expr, $blend:expr, $cull:expr, $depth:expr) => {
            build_pipeline(
                device,
                PipelineSpec {
                    label: $label,
                    layout: $layout,
                    shader: $shader,
                    vs: $vs,
                    fs: $fs,
                    buffers: $bufs,
                    format: surface_format,
                    blend: $blend,
                    write_mask: all,
                    topology: tri,
                    cull_mode: $cull,
                    depth_stencil: $depth,
                },
            )
        };
    }

    let back = Some(wgpu::Face::Back);
    let glint_pipeline = pipe!("enchantment-glint-pipeline", &glint_layout, &glint_shader, "vs_main", "fs_main", &vtx_entity, Some(BLEND_ADDITIVE_ONE_OVER), None, DEPTH_READ_EQ);
    let solid_pipeline = pipe!("terrain-solid-pipeline", &terrain_layout, &terrain_shader, "vs_main", "fs_solid", &vtx_terrain, rep, back, DEPTH_WRITE_LE);
    let opaque_pipeline = pipe!("terrain-cutout-pipeline", &terrain_layout, &terrain_shader, "vs_main", "fs_main", &vtx_terrain, rep, back, DEPTH_WRITE_LE);
    let solid_greedy_pipeline = pipe!("terrain-solid-greedy-pipeline", &terrain_array_layout, &terrain_array_shader, "vs_main", "fs_solid", &[], rep, back, DEPTH_WRITE_LE);
    let solid_greedy_far_pipeline = pipe!("terrain-solid-greedy-far-pipeline", &terrain_array_layout, &terrain_array_shader, "vs_main", "fs_solid_far", &[], rep, back, DEPTH_WRITE_LE);
    let cutout_greedy_pipeline = pipe!("terrain-cutout-greedy-pipeline", &terrain_array_layout, &terrain_array_shader, "vs_main", "fs_cutout", &[], rep, back, DEPTH_WRITE_LE);
    let cutout_greedy_far_pipeline = pipe!("terrain-cutout-greedy-far-pipeline", &terrain_array_layout, &terrain_array_shader, "vs_main", "fs_cutout_far", &[], rep, back, DEPTH_WRITE_LE);
    let translucent_greedy_pipeline = pipe!("terrain-translucent-greedy-pipeline", &terrain_array_layout, &terrain_array_shader, "vs_translucent", "fs_translucent", &[], alpha, back, DEPTH_READ_LT);
    let translucent_greedy_far_pipeline = pipe!("terrain-translucent-greedy-far-pipeline", &terrain_array_layout, &terrain_array_shader, "vs_translucent", "fs_translucent_far", &[], alpha, back, DEPTH_READ_LT);
    let translucent_pipeline = pipe!("terrain-translucent-pipeline", &terrain_layout, &terrain_shader, "vs_main", "fs_translucent", &vtx_terrain, alpha, back, DEPTH_READ_LT);
    let crack_pipeline = pipe!("terrain-crack-pipeline", &terrain_layout, &terrain_shader, "vs_crack", "fs_crack", &vtx_crack, Some(BLEND_CRACK_MUL), back, DEPTH_READ_LE_BIASED);
    let particle_pipeline = pipe!("particle-billboard-pipeline", &terrain_layout, &terrain_shader, "vs_particle", "fs_particle", &vtx_particle, alpha, None, DEPTH_READ_LT);
    let particle_inst_pipeline = pipe!("particle-inst-pipeline", &particle_inst_layout, &particle_inst_shader, "vs_main", "fs_main", &[], alpha, None, DEPTH_READ_LT);

    let entity_pipeline = pipe!("entity-pipeline", &entity_layout, &entity_shader, "vs_main", "fs_main", &vtx_entity, rep, None, DEPTH_WRITE_LT);
    let entity_culled_pipeline = pipe!("entity-culled-pipeline", &entity_layout, &entity_shader, "vs_main", "fs_main", &vtx_entity, rep, back, DEPTH_WRITE_LT);
    let paper_doll_pipeline = pipe!("paper-doll-pipeline", &entity_layout, &entity_shader, "vs_main", "fs_main", &vtx_entity, alpha, None, DEPTH_WRITE_LT);
    let entity_translucent_pipeline = pipe!("entity-translucent-pipeline", &entity_layout, &entity_shader, "vs_main", "fs_translucent", &vtx_entity, alpha, None, DEPTH_READ_LE);
    let entity_additive_pipeline = pipe!("entity-additive-pipeline", &entity_layout, &entity_shader, "vs_main", "fs_additive", &vtx_entity, Some(BLEND_ADDITIVE_ONE_OVER), None, DEPTH_READ_LE);
    let crack_entity_pipeline = pipe!("entity-crack-pipeline", &entity_layout, &entity_shader, "vs_main", "fs_crack_entity", &vtx_entity, Some(BLEND_CRACK_MUL), None, DEPTH_READ_LE_BIASED);
    let fp_overlay_pipeline = pipe!("fp-overlay-pipeline", &entity_layout, &entity_shader, "vs_main", "fs_translucent", &vtx_entity, alpha, None, DEPTH_ALWAYS);

    let entity_box_opaque_pipeline = pipe!("entity-box-opaque-pipeline", &entity_box_layout, &entity_box_shader, "vs_main", "fs_opaque", &[], rep, None, DEPTH_WRITE_LT);
    let entity_box_glint_pipeline = pipe!("entity-box-glint-pipeline", &entity_box_glint_layout, &entity_box_glint_shader, "vs_main", "fs_main", &[], Some(BLEND_GLINT_INST), None, DEPTH_READ_EQ);
    let entity_box_translucent_pipeline = pipe!("entity-box-translucent-pipeline", &entity_box_layout, &entity_box_shader, "vs_main", "fs_translucent", &[], alpha, None, DEPTH_READ_LE);
    let dropped_block_pipeline = pipe!("dropped-block-pipeline", &dropped_block_layout, &dropped_block_shader, "vs_main", "fs_main", &[], rep, None, DEPTH_WRITE_LT);
    let dropped_block_glint_pipeline = pipe!("dropped-block-glint-pipeline", &dropped_block_glint_layout, &dropped_block_glint_shader, "vs_main", "fs_main", &[], Some(BLEND_GLINT_INST), None, DEPTH_READ_EQ);
    let extruded_item_pipeline = pipe!("extruded-item-pipeline", &extruded_item_layout, &extruded_item_shader, "vs_main", "fs_main", &vtx_extruded, rep, None, DEPTH_WRITE_LT);
    let extruded_item_glint_pipeline = pipe!("extruded-item-glint-pipeline", &extruded_item_glint_layout, &extruded_item_glint_shader, "vs_main", "fs_main", &vtx_extruded, Some(BLEND_GLINT_INST), None, DEPTH_READ_EQ);

    let line_pipeline = build_pipeline(
        device,
        PipelineSpec {
            label: "selection-line-pipeline",
            layout: &line_layout,
            shader: &line_shader,
            vs: "vs_main",
            fs: "fs_fogged",
            buffers: &vtx_line,
            format: surface_format,
            blend: alpha,
            write_mask: all,
            topology: wgpu::PrimitiveTopology::LineList,
            cull_mode: None,
            depth_stencil: DEPTH_READ_LE,
        },
    );
    let sky_backdrop_pipeline = pipe!("sky-backdrop-pipeline", &line_layout, &line_shader, "vs_sky_far", "fs_main", &vtx_line, alpha, None, DEPTH_READ_LE);
    let sky_star_pipeline = pipe!("sky-star-pipeline", &line_layout, &line_shader, "vs_sky_far", "fs_star_dyn", &vtx_line, Some(BLEND_ADDITIVE_SRC_ALPHA), None, DEPTH_READ_LE);
    let sky_star_static_pipeline = pipe!("sky-star-static-pipeline", &line_layout, &line_shader, "vs_sky_far", "fs_star", &vtx_line, Some(BLEND_ADDITIVE_SRC_ALPHA), None, DEPTH_READ_LE);
    let sky_world_pipeline = pipe!("sky-world-pipeline", &line_layout, &line_shader, "vs_main", "fs_fogged", &vtx_line, alpha, None, DEPTH_READ_LE);

    let sky_celestial_pipeline = pipe!("sky-celestial-pipeline", &sky_tex_layout, &sky_tex_shader, "vs_sky_far", "fs_celestial", &vtx_particle, Some(BLEND_ADDITIVE_SRC_ALPHA), None, DEPTH_READ_LE);
    let sky_end_pipeline = pipe!("sky-end-pipeline", &sky_tex_layout, &sky_tex_shader, "vs_sky_far", "fs_main", &vtx_particle, alpha, None, DEPTH_READ_LE);
    let panorama_cube_pipeline = build_pipeline(
        device,
        PipelineSpec {
            label: "main-menu-panorama-cube-pipeline",
            layout: &sky_tex_layout,
            shader: &sky_tex_shader,
            vs: "vs_main",
            fs: "fs_main",
            buffers: &vtx_particle,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            blend: rep,
            write_mask: all,
            topology: tri,
            cull_mode: None,
            depth_stencil: None,
        },
    );
    let panorama_blur_pipeline = build_pipeline(
        device,
        PipelineSpec {
            label: "main-menu-panorama-blur-pipeline",
            layout: &sky_tex_layout,
            shader: &sky_tex_shader,
            vs: "vs_panorama_fullscreen",
            fs: "fs_panorama_blur",
            buffers: &[],
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            blend: rep,
            write_mask: all,
            topology: tri,
            cull_mode: None,
            depth_stencil: None,
        },
    );
    let panorama_present_pipeline = pipe!("main-menu-panorama-present-pipeline", &sky_tex_layout, &sky_tex_shader, "vs_panorama_fullscreen", "fs_panorama_present", &[], rep, None, DEPTH_ALWAYS);
    let sky_tex_world_pipeline = pipe!("sky-tex-world-pipeline", &sky_tex_layout, &sky_tex_shader, "vs_main", "fs_world_fogged", &vtx_particle, alpha, None, DEPTH_READ_LE);
    let cloud_depth_pipeline = build_pipeline(
        device,
        PipelineSpec {
            label: "cloud-depth-prepass-pipeline",
            layout: &sky_tex_layout,
            shader: &sky_tex_shader,
            vs: "vs_main",
            fs: "fs_world_fogged",
            buffers: &vtx_particle,
            format: surface_format,
            blend: None,
            write_mask: wgpu::ColorWrites::empty(),
            topology: tri,
            cull_mode: None,
            depth_stencil: DEPTH_WRITE_LE,
        },
    );
    let cloud_color_pipeline = pipe!("cloud-color-cached-pipeline", &sky_tex_layout, &sky_tex_shader, "vs_main", "fs_clouds_fogged", &vtx_particle, alpha, None, DEPTH_READ_LE);
    let shadow_pipeline = pipe!("entity-shadow-pipeline", &sky_tex_layout, &sky_tex_shader, "vs_main", "fs_world_fogged", &vtx_particle, alpha, None, DEPTH_READ_LE_BIASED);
    let world_border_pipeline = pipe!("world-border-pipeline", &sky_tex_layout, &sky_tex_shader, "vs_main", "fs_world_border", &vtx_particle, Some(BLEND_ADDITIVE_SRC_ALPHA), None, DEPTH_READ_LE_BIASED);

    let ui_pipeline = pipe!("vanilla-hud-pipeline", &ui_layout, &ui_shader, "vs_main", "fs_main", &vtx_ui, premult, None, None);
    let ui_depth_pipeline = pipe!("vanilla-ui-depth-pipeline", &ui_layout, &ui_shader, "vs_main", "fs_main", &vtx_ui, premult, None, DEPTH_ALWAYS);
    let crosshair_invert_depth_pipeline = pipe!("vanilla-crosshair-invert-depth-pipeline", &ui_layout, &ui_shader, "vs_main", "fs_main", &vtx_ui, Some(BLEND_CROSSHAIR_INVERT), None, DEPTH_ALWAYS);
    let menu_focus_pipeline = pipe!("menu-focus", &focus_layout, &focus_shader, "vs_main", "fs_main", &[], None, None, DEPTH_ALWAYS);
    let trail_shader = create_wgsl_module(device, "motion-history", include_str!("../motion_history.wgsl"));
    let phosphor = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Max,
        },
        alpha: wgpu::BlendComponent::REPLACE,
    };
    let trail_pipeline = pipe!("motion-history", &fxaa_layout, &trail_shader, "vs_main", "fs_main", &[], Some(phosphor), None, DEPTH_ALWAYS);
    let fxaa_pipeline = pipe!("world-fxaa-pipeline", &fxaa_layout, &fxaa_shader, "vs_main", "fs_main", &[], None, None, DEPTH_ALWAYS);
    let nametag_pipeline = pipe!("gpu-nametag-pipeline", &nametag_layout, &nametag_shader, "vs_main", "fs_main", &vtx_nametag, premult, None, DEPTH_ALWAYS);

    WgpuPipelineSet {
        particle_inst_bgl,
        entity_box_tex_bgl,
        entity_box_storage_bgl,
        dropped_block_storage_bgl,
        nametag_bgl,
        glint_pipeline,
        solid_pipeline,
        opaque_pipeline,
        solid_greedy_pipeline,
        solid_greedy_far_pipeline,
        cutout_greedy_pipeline,
        cutout_greedy_far_pipeline,
        translucent_greedy_pipeline,
        translucent_greedy_far_pipeline,
        translucent_pipeline,
        crack_pipeline,
        particle_pipeline,
        particle_inst_pipeline,
        entity_pipeline,
        entity_culled_pipeline,
        paper_doll_pipeline,
        entity_translucent_pipeline,
        entity_additive_pipeline,
        crack_entity_pipeline,
        fp_overlay_pipeline,
        entity_box_opaque_pipeline,
        entity_box_glint_pipeline,
        entity_box_translucent_pipeline,
        dropped_block_pipeline,
        dropped_block_glint_pipeline,
        extruded_item_pipeline,
        extruded_item_glint_pipeline,
        line_pipeline,
        sky_backdrop_pipeline,
        sky_star_pipeline,
        sky_star_static_pipeline,
        sky_world_pipeline,
        sky_celestial_pipeline,
        sky_end_pipeline,
        panorama_cube_pipeline,
        panorama_blur_pipeline,
        panorama_present_pipeline,
        sky_tex_world_pipeline,
        cloud_depth_pipeline,
        cloud_color_pipeline,
        shadow_pipeline,
        world_border_pipeline,
        ui_pipeline,
        ui_depth_pipeline,
        crosshair_invert_depth_pipeline,
        trail_pipeline,
        fxaa_pipeline,
        menu_focus_pipeline,
        nametag_pipeline,
    }
}
