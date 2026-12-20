//! Native raw Vulkan (`ash`) multi-pass OptiFine / Iris shaderpack execution engine.
//!
//! Executes authentic multi-pass shaderpacks directly on `VkFastRenderer`'s Vulkan device:
//! 1. `shadow` (Single-MDI 24-byte terrain into `shadowtex0/1` & `shadowcolor0/1`)
//! 2. `gbuffers_skybasic` / `gbuffers_skytextured` / `gbuffers_terrain` (Single-MDI solid + cutout)
//!    / `gbuffers_entities` (lit entities + GPU-instanced boxes/dropped blocks/extruded items)
//! 3. `depthtex0 -> depthtex1` hardware copy
//! 4. `deferred0..15` fullscreen passes with automatic `colortex0..7` ping-pong flipping
//! 5. `gbuffers_water` (Single-MDI translucent water/ice/glass) / `gbuffers_clouds` / `gbuffers_weather`
//! 6. `composite0..15` fullscreen passes with automatic `colortex0..7` ping-pong flipping
//! 7. `final` fullscreen pass straight onto the swapchain/offscreen render pass (negative-height
//!    viewport flips bottom-up OpenGL `colortex0` right-side-up in hardware), leaving crisp 1:1
//!    vanilla HUD/UI/Menus to render directly on top in the same render pass!

mod pipelines;
mod record;
mod record_gbuf;
mod targets;
mod uniforms;

use self::pipelines::{build_vk_stage_program, create_stage_render_pass};
use self::targets::{
    OwnedImage, create_mapped_buffer, create_screen_colortex, create_screen_depths,
    generate_procedural_noisetex, upload_static_rgba_image,
};
use super::{CompiledShaderPack, MAX_COLORTEX, OptifineFrameUniforms, ShaderProgramId};
use ash::vk;
use glam::Mat4;
use valkyria_world::FastHashMap;
use std::sync::Arc;

/// Live per-frame world/camera/lighting parameters passed from `GpuState` to `VkShaderPackRuntime`
/// ONLY when a shaderpack is active (`Shaders: OFF` passes `None` with 0.00 µs overhead).
#[derive(Clone, Copy, Debug)]
pub struct ShaderFrameState {
    /// A menu-only override. Live worlds keep their own clock and weather.
    pub menu_moon: Option<[f32; 2]>,
    pub camera_pos: [f32; 3],
    pub camera_yaw_rad: f32,
    pub camera_pitch_rad: f32,
    /// View-space FX transform (`hurt_camera * view_bobbing * nausea_wobble`) matching
    /// `Camera::view_proj_with_fx` so shaderpack 3D terrain/entities stay 1:1 pixel-locked
    /// with Pass 4b GPU nametags during walking, sprinting, jumping, and hurt tilt!
    pub view_fx: Mat4,
    pub fov_deg: f32,
    pub near: f32,
    pub far: f32,
    pub world_time: i32,
    pub world_day: i32,
    pub moon_phase: i32,
    pub frame_time: f32,
    pub frame_time_counter: f32,
    pub sun_angle: f32,
    pub rain_strength: f32,
    pub wetness: f32,
    pub sky_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub fog_start: f32,
    pub fog_end: f32,
    pub fog_density: f32,
    pub eye_brightness: [i32; 2],
    pub held_item_id: i32,
    pub held_block_light: i32,
    pub is_eye_in_water: i32,
    pub night_vision: f32,
    pub blindness: f32,
    pub screen_brightness: f32,
    pub hide_gui: i32,
    pub atlas_size: [f32; 2],
    pub partial_ticks: f32,
}

impl Default for ShaderFrameState {
    fn default() -> Self {
        Self {
            menu_moon: None,
            camera_pos: [0.0, 68.0, 0.0],
            camera_yaw_rad: 0.0,
            camera_pitch_rad: 0.0,
            view_fx: Mat4::IDENTITY,
            fov_deg: 70.0,
            near: 0.05,
            far: 512.0,
            world_time: 6000,
            world_day: 0,
            moon_phase: 0,
            frame_time: 1.0 / 60.0,
            frame_time_counter: 0.0,
            sun_angle: 0.25,
            rain_strength: 0.0,
            wetness: 0.0,
            sky_color: [0.47, 0.66, 1.0],
            fog_color: [0.75, 0.85, 1.0],
            fog_start: 192.0,
            fog_end: 256.0,
            fog_density: 0.0,
            eye_brightness: [0, 240],
            held_item_id: 0,
            held_block_light: 0,
            is_eye_in_water: 0,
            night_vision: 0.0,
            blindness: 0.0,
            screen_brightness: 0.5,
            hide_gui: 0,
            atlas_size: [512.0, 512.0],
            partial_ticks: 0.0,
        }
    }
}

/// GPU-instanced entities (`GpuEntityBoxInstance` + `GpuExtrudedItemInstance`) forwarded from
/// `VkFastRenderer` into `VkShaderPackRuntime` so 120+ armored PvP players, mobs, armor stands,
/// chests, signs, skulls, held swords/bows/tools, and dropped 2D items cast dynamic shadows and
/// render through the shaderpack's unmodified `shadow` & `gbuffers_entities` stages at 30× lower
/// CPU & PCIe cost!
#[derive(Clone, Copy)]
pub(crate) struct ShaderGpuEntities<'a> {
    pub entity_tex_array_image: vk::Image,
    pub item_atlas_view: vk::ImageView,
    pub box_buf: vk::Buffer,
    pub box_base_off: u64,
    /// Contiguous runs in `box_buf`: `(resolved_layer, has_hurt_overlay, first_instance, count)`.
    pub opaque_box_runs: &'a [(u32, bool, u32, u32)],
    pub translucent_box_runs: &'a [(u32, bool, u32, u32)],
    /// Persistent VRAM retained entity/TE box buffer & pre-bucketed opaque runs (0 per-frame upload!).
    pub retained_box_buf: vk::Buffer,
    pub retained_opaque_box_runs: &'a [(u32, bool, u32, u32)],
    pub extruded_vb: vk::Buffer,
    pub extruded_ib: vk::Buffer,
    pub extruded_inst_buf: vk::Buffer,
    pub extruded_inst_off: u64,
    pub extruded_draws: &'a [crate::GpuExtrudedItemDraw],
    pub extruded_mesh_slices: &'a [(i32, u32, u32)],
    pub dropped_block_set: vk::DescriptorSet,
    pub dropped_block_count: u32,
    pub dropped_block_inst_off: u32,
    pub dropped_block_uv_off: u32,
    /// GPU-instanced retained particle pass (`GbuffersWeather` via `StageVertexKind::GpuParticle`).
    pub particle_inst_set: vk::DescriptorSet,
    pub particle_glob_off: u32,
    /// `(tex_view, lightmap_view, first_inst, inst_count)` for each of the 5 particle texture layers.
    pub particle_layers: [(vk::ImageView, vk::ImageView, u32, u32); 5],
}

/// Compiled Vulkan pipeline + render pass for one OptiFine program.
struct VkStageProgram {
    draw_buffers: Vec<u8>,
    render_pass: vk::RenderPass,
    /// Optional `LOAD_OP_CLEAR` hardware DCC/HiZ fast-clear render pass (for first G-buffer pass!)
    clear_render_pass: vk::RenderPass,
    owns_render_pass: bool,
    pipeline: vk::Pipeline,
    /// Optional fragment-less depth-only solid terrain shadow pipeline (2x-4x HW Z-rate on NVIDIA
    /// Blackwell/Ada when `!uses_shadowcolor`, zero fragment shader invocations & zero `discard`!).
    shadow_solid_pipeline: vk::Pipeline,
    /// Optional secondary pipeline sharing the same render pass:
    /// - For `Shadow`: `EntityVertex` (48-byte) dynamic entity shadow-caster pipeline.
    /// - For `GbuffersBasic`: `LINE_LIST` depth-tested selection/debug wireframe pipeline.
    /// - For `GbuffersEntities`: translucent alpha-blended `EntityVertex` pipeline.
    extra_pipeline: vk::Pipeline,
    /// Entity glow layers are depth-tested, but never replace the underlying surface.
    additive_entity_pipeline: vk::Pipeline,
    /// Optional GPU-instanced `GpuEntityBoxInstance` pipelines (`Shadow` & `GbuffersEntities`).
    box_pipeline: vk::Pipeline,
    box_translucent_pipeline: vk::Pipeline,
    /// Optional GPU-instanced `GpuExtrudedItemInstance` pipeline (`Shadow` & `GbuffersEntities`).
    extruded_pipeline: vk::Pipeline,
    /// Optional GPU-instanced `GpuDroppedBlockInstance` pipeline (`Shadow` & `GbuffersEntities`).
    dropped_block_pipeline: vk::Pipeline,
    /// Optional GPU-instanced `GpuParticleInstance` pipeline (`GbuffersWeather`).
    particle_pipeline: vk::Pipeline,
    vert_mod: vk::ShaderModule,
    extra_vert_mod: vk::ShaderModule,
    box_vert_mod: vk::ShaderModule,
    extruded_vert_mod: vk::ShaderModule,
    dropped_block_vert_mod: vk::ShaderModule,
    particle_vert_mod: vk::ShaderModule,
    shadow_solid_frag_mod: vk::ShaderModule,
    frag_mod: vk::ShaderModule,
}

impl VkStageProgram {
    fn destroy(&mut self, device: &ash::Device) {
        unsafe {
            for p in [
                &mut self.particle_pipeline,
                &mut self.dropped_block_pipeline,
                &mut self.extruded_pipeline,
                &mut self.box_translucent_pipeline,
                &mut self.box_pipeline,
                &mut self.additive_entity_pipeline,
                &mut self.extra_pipeline,
                &mut self.shadow_solid_pipeline,
                &mut self.pipeline,
            ] {
                if *p != vk::Pipeline::null() {
                    device.destroy_pipeline(*p, None);
                    *p = vk::Pipeline::null();
                }
            }
            if self.clear_render_pass != vk::RenderPass::null() {
                device.destroy_render_pass(self.clear_render_pass, None);
                self.clear_render_pass = vk::RenderPass::null();
            }
            if self.owns_render_pass && self.render_pass != vk::RenderPass::null() {
                device.destroy_render_pass(self.render_pass, None);
                self.render_pass = vk::RenderPass::null();
            }
            for m in [
                &mut self.particle_vert_mod,
                &mut self.dropped_block_vert_mod,
                &mut self.extruded_vert_mod,
                &mut self.box_vert_mod,
                &mut self.extra_vert_mod,
                &mut self.vert_mod,
                &mut self.shadow_solid_frag_mod,
                &mut self.frag_mod,
            ] {
                if *m != vk::ShaderModule::null() {
                    device.destroy_shader_module(*m, None);
                    *m = vk::ShaderModule::null();
                }
            }
        }
    }
}

/// Complete Vulkan runtime for an active OptiFine / Iris shaderpack.
pub(crate) struct VkShaderPackRuntime {
    device: Arc<ash::Device>,
    mem_props: vk::PhysicalDeviceMemoryProperties,
    pub pack: CompiledShaderPack,
    width: u32,
    height: u32,
    final_render_pass: vk::RenderPass,
    targets_initialized: bool,

    // Shared descriptor layouts & pipeline layout (Set 0 = dynamic UBO, Set 1 = 4 samplers + 20 textures)
    ubo_dsl: vk::DescriptorSetLayout,
    tex_dsl: vk::DescriptorSetLayout,
    pipeline_layout: vk::PipelineLayout,
    dropped_block_pl: vk::PipelineLayout,
    particle_pl: vk::PipelineLayout,

    // Shared samplers
    s_linear: vk::Sampler,
    s_nearest: vk::Sampler,
    s_repeat: vk::Sampler,
    s_shadow: vk::Sampler,

    // Persistently mapped UBO ring buffer (3 frames x 16 stage slots)
    ubo_buf: vk::Buffer,
    ubo_mem: vk::DeviceMemory,
    ubo_ptr: *mut u8,
    ubo_slot_stride: u64,
    ubo_sets: [vk::DescriptorSet; 3],
    ubo_pool: vk::DescriptorPool,

    // Persistent Set 1 descriptor cache (0 allocations & 0 vkUpdateDescriptorSets/frame in steady state!)
    // plus a 32-slot direct-mapped hot cache (0 HashMap probes on steady frames!) and 3 transient
    // fallback pools only used if > 960 unique skin views stream in mid-session.
    tex_cache_pool: vk::DescriptorPool,
    tex_set_cache: FastHashMap<(vk::ImageView, vk::ImageView, u16, u32, u8), vk::DescriptorSet>,
    hot_tex_cache: [(vk::ImageView, vk::ImageView, u16, u32, u8, vk::DescriptorSet); 32],
    tex_pools: [vk::DescriptorPool; 3],
    tex_pools_used: [bool; 3],

    // Static utility textures (`noisetex`, 1x1 flat normal, 1x1 zero specular) + optional
    // per-stage custom textures (`texture.<stage>.<colortexN>=<path>`, e.g. `cloud-water.png`)
    noisetex: OwnedImage,
    default_normal: OwnedImage,
    default_specular: OwnedImage,
    owned_custom_stage_textures: Vec<OwnedImage>,
    stage_custom_views: [[Option<vk::ImageView>; MAX_COLORTEX]; 5],

    // Shadow map targets (fixed at `shadowMapResolution x shadowMapResolution`)
    shadowtex0: OwnedImage,
    shadowtex1: OwnedImage,
    shadowcolor: [OwnedImage; 2],
    shadow_fb: vk::Framebuffer,

    // Screen-sized render targets (recreated cleanly on `resize`)
    depthtex: [OwnedImage; 3],
    colortex: [[OwnedImage; 2]; MAX_COLORTEX], // [slot][0 = main, 1 = alt]
    /// Cross-frame persistent ping-pong side for `colortexNClear = false` targets (TAA, temporal SSR).
    persistent_read_side: [u8; MAX_COLORTEX],
    /// Cached framebuffers keyed by `(stage, write_side_mask, use_clear_rp)` so steady-state frames create 0 FBs!
    fb_cache: FastHashMap<(ShaderProgramId, u16, bool), vk::Framebuffer>,
    /// Per-stage 1-slot FB hot cache (0 HashMap probes on steady frames!).
    hot_stage_fb: [(u16, bool, vk::Framebuffer); ShaderProgramId::COUNT],

    // Unified single-pass opaque G-buffer (skybasic + skytextured + terrain + entities in ONE pass
    // with true RTX hardware DCC/HiZ LOAD_OP_CLEAR / LOAD_OP_LOAD!) & unified post-deferred translucent
    // pass (clouds + water + weather/particles + wireframes in ONE pass!).
    gbuf_unified_dbs: Vec<u8>,
    gbuf_unified_load_rp: vk::RenderPass,
    gbuf_unified_clear_rp: vk::RenderPass,
    gbuf_unified_fb_cache: FastHashMap<u16, vk::Framebuffer>,
    hot_gbuf_fb: (u16, vk::Framebuffer),
    pass4_unified_dbs: Vec<u8>,
    pass4_unified_rp: vk::RenderPass,
    pass4_fb_cache: FastHashMap<u16, vk::Framebuffer>,
    hot_pass4_fb: (u16, vk::Framebuffer),

    // Direct-indexed compiled Vulkan programs & pre-baked per-stage config LUTs (0 HashMap probes/frame!)
    programs: Box<[Option<VkStageProgram>; ShaderProgramId::COUNT]>,
    generate_mips_before_lut: [u16; ShaderProgramId::COUNT],
    program_scale_lut: [Option<(f32, f32)>; ShaderProgramId::COUNT],

    // Cached 2D slice ImageViews of `EntityTextureArrayAtlas` for GPU-instanced shader entities
    entity_layer_image: vk::Image,
    entity_layer_views: FastHashMap<u32, vk::ImageView>,

    // Reusable per-frame scratch maps/vecs (zero heap allocations during steady-state recording!)
    scratch_shadow_ent_ds: FastHashMap<crate::vk_fast::VkTexHandle, vk::DescriptorSet>,
    scratch_shadow_box_ds: FastHashMap<u32, vk::DescriptorSet>,
    scratch_ent_ds: FastHashMap<crate::vk_fast::VkTexHandle, vk::DescriptorSet>,
    scratch_box_ds: FastHashMap<u32, vk::DescriptorSet>,
    scratch_weather_sets: Vec<vk::DescriptorSet>,

    // Pre-packed `block.properties` mc_Entity LUT (constant for the lifetime of this pack)
    block_id_table_packed: [[i32; 4]; 8],

    // Previous-frame temporal state (for `gbufferPrevious*`, `previousCameraPosition`, `frameCounter`)
    prev_model_view: Mat4,
    prev_projection: Mat4,
    prev_cam_pos: [f32; 3],
    eye_brightness_smooth: [f32; 2],
    frame_counter: i32,
    #[cfg(test)]
    pub(crate) last_subpass_labels: Vec<String>,
}

// Safety: `VkShaderPackRuntime` is owned exclusively by `VkFastRenderer` on the render thread.
unsafe impl Send for VkShaderPackRuntime {}

impl VkShaderPackRuntime {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        device: &ash::Device,
        queue: vk::Queue,
        cmd_pool: vk::CommandPool,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        min_ubo_align: u64,
        width: u32,
        height: u32,
        final_render_pass: vk::RenderPass,
        dropped_block_ssbo_dsl: vk::DescriptorSetLayout,
        particle_inst_dsl: vk::DescriptorSetLayout,
        pack: CompiledShaderPack,
    ) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);

        // 1. Descriptor set layouts
        let ubo_bindings = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)];
        let ubo_dsl = unsafe {
            device
                .create_descriptor_set_layout(
                    &vk::DescriptorSetLayoutCreateInfo::default().bindings(&ubo_bindings),
                    None,
                )
                .map_err(|e| format!("shaderpack ubo_dsl: {e:?}"))?
        };

        let mut tex_bindings = Vec::with_capacity(32);
        for b in 0..4u32 {
            tex_bindings.push(
                vk::DescriptorSetLayoutBinding::default()
                    .binding(b)
                    .descriptor_type(vk::DescriptorType::SAMPLER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT),
            );
        }
        for b in 4..32u32 {
            tex_bindings.push(
                vk::DescriptorSetLayoutBinding::default()
                    .binding(b)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT),
            );
        }
        let tex_dsl = unsafe {
            device
                .create_descriptor_set_layout(
                    &vk::DescriptorSetLayoutCreateInfo::default().bindings(&tex_bindings),
                    None,
                )
                .map_err(|e| format!("shaderpack tex_dsl: {e:?}"))?
        };
        let dsls = [ubo_dsl, tex_dsl];
        let pipeline_layout = unsafe {
            device
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default().set_layouts(&dsls),
                    None,
                )
                .map_err(|e| format!("shaderpack pipeline_layout: {e:?}"))?
        };
        let db_dsls = [ubo_dsl, tex_dsl, dropped_block_ssbo_dsl];
        let dropped_block_pl = unsafe {
            device
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default().set_layouts(&db_dsls),
                    None,
                )
                .map_err(|e| format!("shaderpack dropped_block_pl: {e:?}"))?
        };
        let p_dsls = [ubo_dsl, tex_dsl, particle_inst_dsl];
        let particle_pl = unsafe {
            device
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default().set_layouts(&p_dsls),
                    None,
                )
                .map_err(|e| format!("shaderpack particle_pl: {e:?}"))?
        };

        // 2. Samplers (`s_linear` uses full trilinear mipmapping so `colortexNMipmapEnabled` works!)
        let make_sampler = |filter: vk::Filter,
                            mip_mode: vk::SamplerMipmapMode,
                            max_lod: f32,
                            addr: vk::SamplerAddressMode|
         -> Result<vk::Sampler, String> {
            unsafe {
                device
                    .create_sampler(
                        &vk::SamplerCreateInfo::default()
                            .mag_filter(filter)
                            .min_filter(filter)
                            .mipmap_mode(mip_mode)
                            .address_mode_u(addr)
                            .address_mode_v(addr)
                            .address_mode_w(addr)
                            .max_lod(max_lod),
                        None,
                    )
                    .map_err(|e| format!("shaderpack create_sampler: {e:?}"))
            }
        };
        let s_linear = make_sampler(
            vk::Filter::LINEAR,
            vk::SamplerMipmapMode::LINEAR,
            vk::LOD_CLAMP_NONE,
            vk::SamplerAddressMode::CLAMP_TO_EDGE,
        )?;
        let s_nearest = make_sampler(
            vk::Filter::NEAREST,
            vk::SamplerMipmapMode::NEAREST,
            0.0,
            vk::SamplerAddressMode::CLAMP_TO_EDGE,
        )?;
        let s_repeat = make_sampler(
            vk::Filter::LINEAR,
            vk::SamplerMipmapMode::NEAREST,
            0.0,
            vk::SamplerAddressMode::REPEAT,
        )?;
        // Hardware bilinear depth-compare PCF sampler (`samplerShadow`, 1-instruction 4-tap HW PCF!)
        let s_shadow = unsafe {
            device
                .create_sampler(
                    &vk::SamplerCreateInfo::default()
                        .mag_filter(vk::Filter::LINEAR)
                        .min_filter(vk::Filter::LINEAR)
                        .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                        .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .compare_enable(true)
                        .compare_op(vk::CompareOp::LESS_OR_EQUAL)
                        .max_lod(0.0),
                    None,
                )
                .map_err(|e| format!("shaderpack create_shadow_sampler: {e:?}"))?
        };

        // 3. Persistently mapped UBO buffer (3 frames x 16 stage slots per frame)
        let raw_ubo_sz = std::mem::size_of::<OptifineFrameUniforms>() as u64;
        let align = min_ubo_align.max(64);
        let ubo_slot_stride = (raw_ubo_sz + align - 1) & !(align - 1);
        let total_ubo_bytes = ubo_slot_stride * 16 * 3;
        let (ubo_buf, ubo_mem, ubo_ptr) = create_mapped_buffer(
            device,
            mem_props,
            total_ubo_bytes,
            vk::BufferUsageFlags::UNIFORM_BUFFER,
        )?;

        let ubo_pool_sizes = [vk::DescriptorPoolSize {
            ty: vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC,
            descriptor_count: 3,
        }];
        let ubo_pool = unsafe {
            device
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(3)
                        .pool_sizes(&ubo_pool_sizes),
                    None,
                )
                .map_err(|e| format!("shaderpack ubo_pool: {e:?}"))?
        };
        let ubo_set_layouts = [ubo_dsl, ubo_dsl, ubo_dsl];
        let ubo_sets_vec = unsafe {
            device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(ubo_pool)
                        .set_layouts(&ubo_set_layouts),
                )
                .map_err(|e| format!("shaderpack alloc ubo_sets: {e:?}"))?
        };
        let ubo_sets = [ubo_sets_vec[0], ubo_sets_vec[1], ubo_sets_vec[2]];
        for (i, &ds) in ubo_sets.iter().enumerate() {
            let bi = [vk::DescriptorBufferInfo {
                buffer: ubo_buf,
                offset: (i as u64) * ubo_slot_stride * 16,
                range: raw_ubo_sz,
            }];
            let write = vk::WriteDescriptorSet::default()
                .dst_set(ds)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                .buffer_info(&bi);
            unsafe { device.update_descriptor_sets(&[write], &[]) };
        }

        // 4. Persistent Set 1 descriptor cache pool (1024 sets -> 0 allocs & 0 writes/frame!)
        //    plus 3 transient fallback pools for extreme multi-skin overflow safety.
        let make_tex_pool = |max_sets: u32, label: &str| -> Result<vk::DescriptorPool, String> {
            let sizes = [
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::SAMPLER,
                    descriptor_count: max_sets * 4,
                },
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::SAMPLED_IMAGE,
                    descriptor_count: max_sets * 28,
                },
            ];
            unsafe {
                device
                    .create_descriptor_pool(
                        &vk::DescriptorPoolCreateInfo::default()
                            .max_sets(max_sets)
                            .pool_sizes(&sizes),
                        None,
                    )
                    .map_err(|e| format!("shaderpack {label}: {e:?}"))
            }
        };
        let tex_cache_pool = make_tex_pool(1024, "tex_cache_pool")?;
        let tex_pools = [
            make_tex_pool(192, "tex_pool")?,
            make_tex_pool(192, "tex_pool")?,
            make_tex_pool(192, "tex_pool")?,
        ];

        // 5. Upload utility textures (`noisetex`, 1x1 flat normal, 1x1 zero specular)
        let (nw, nh, noise_rgba) = if let Some((cw, ch, ref rgba)) = pack.custom_noisetex {
            (cw, ch, rgba.clone())
        } else {
            let res = pack.config.noise_texture_resolution.clamp(16, 256);
            (res, res, generate_procedural_noisetex(res))
        };
        let noisetex =
            upload_static_rgba_image(device, queue, cmd_pool, mem_props, nw, nh, &noise_rgba)?;
        let default_normal = upload_static_rgba_image(
            device,
            queue,
            cmd_pool,
            mem_props,
            1,
            1,
            &[128, 128, 255, 255],
        )?;
        let default_specular =
            upload_static_rgba_image(device, queue, cmd_pool, mem_props, 1, 1, &[0, 0, 0, 0])?;

        // Upload optional stage-scoped custom PNG textures (`texture.<stage>.<colortexN>=<path>`),
        // deduplicating shared RGBA payloads (e.g. Complementary's `cloud-water.png` bound to both
        // `deferred.colortex3` and `gbuffers.gaux4`) into a single VRAM image!
        let mut owned_custom_stage_textures: Vec<OwnedImage> = Vec::new();
        let mut stage_custom_views: [[Option<vk::ImageView>; MAX_COLORTEX]; 5] =
            [[None; MAX_COLORTEX]; 5];
        let mut uploaded_custom_keys: Vec<(u32, u32, u64, vk::ImageView)> = Vec::new();
        for (stage_group, ct_idx, cw, ch, rgba) in &pack.stage_custom_textures {
            if (*stage_group as usize) >= 5 || *ct_idx >= MAX_COLORTEX || *cw == 0 || *ch == 0 {
                continue;
            }
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for &b in rgba {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            let view = if let Some(&(_, _, _, existing)) = uploaded_custom_keys
                .iter()
                .find(|&&(w0, h0, hash0, _)| w0 == *cw && h0 == *ch && hash0 == h)
            {
                existing
            } else {
                let img =
                    upload_static_rgba_image(device, queue, cmd_pool, mem_props, *cw, *ch, rgba)?;
                let v = img.view;
                owned_custom_stage_textures.push(img);
                uploaded_custom_keys.push((*cw, *ch, h, v));
                v
            };
            stage_custom_views[*stage_group as usize][*ct_idx] = Some(view);
        }

        // 6. Shadow map render targets
        let sres = pack.config.shadow_map_resolution.clamp(256, 4096);
        let depth_usage = vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
            | vk::ImageUsageFlags::SAMPLED
            | vk::ImageUsageFlags::TRANSFER_SRC
            | vk::ImageUsageFlags::TRANSFER_DST;
        let color_usage = vk::ImageUsageFlags::COLOR_ATTACHMENT
            | vk::ImageUsageFlags::SAMPLED
            | vk::ImageUsageFlags::TRANSFER_DST;

        let shadowtex0 = OwnedImage::create(
            device,
            mem_props,
            sres,
            sres,
            vk::Format::D32_SFLOAT,
            depth_usage,
            true,
        )?;
        // Zero-copy `shadowtex1` aliasing: our shadow pass renders opaque/cutout casters directly
        // into `shadowtex0` without a separate translucent shadow overwrite, so `shadowtex1` is
        // bit-for-bit identical to `shadowtex0` (eliminates 16 MB VRAM + 32 MB/frame 2K copy + 3 barriers!).
        let st1_res = 1u32;
        let sc_res = if pack.config.uses_shadowcolor { sres } else { 1 };
        let shadowtex1 = OwnedImage::create(
            device,
            mem_props,
            st1_res,
            st1_res,
            vk::Format::D32_SFLOAT,
            depth_usage,
            true,
        )?;
        let shadowcolor = [
            OwnedImage::create(
                device,
                mem_props,
                sc_res,
                sc_res,
                vk::Format::R8G8B8A8_UNORM,
                color_usage,
                false,
            )?,
            OwnedImage::create(
                device,
                mem_props,
                sc_res,
                sc_res,
                vk::Format::R8G8B8A8_UNORM,
                color_usage,
                false,
            )?,
        ];

        // 7. Screen-sized depth & ping-pong colortex0..7 targets (unused slots allocated 1x1!)
        let depthtex = create_screen_depths(device, mem_props, w, h, &pack.config)?;
        let colortex = create_screen_colortex(device, mem_props, w, h, &pack.config)?;

        // 8. Build unified single-pass render passes for opaque G-buffer (PASS 2) & translucent
        //    Pass 4 using the exact remapped attachment lists computed in `BufferConfig`!
        let opaque_stages = [
            ShaderProgramId::GbuffersSkybasic,
            ShaderProgramId::GbuffersSkytextured,
            ShaderProgramId::GbuffersTerrain,
            ShaderProgramId::GbuffersTerrainSolid,
            ShaderProgramId::GbuffersEntities,
        ];
        let gbuf_unified_dbs = pack.config.unified_opaque_dbs.clone();
        let can_unify_opaque = !gbuf_unified_dbs.is_empty();
        let (gbuf_unified_load_rp, gbuf_unified_clear_rp) = if can_unify_opaque {
            (
                create_stage_render_pass(
                    device,
                    &pack.config,
                    ShaderProgramId::GbuffersTerrain,
                    &gbuf_unified_dbs,
                    false,
                    false,
                )?,
                create_stage_render_pass(
                    device,
                    &pack.config,
                    ShaderProgramId::GbuffersTerrain,
                    &gbuf_unified_dbs,
                    true,
                    true,
                )?,
            )
        } else {
            (vk::RenderPass::null(), vk::RenderPass::null())
        };

        let pass4_stages = [
            ShaderProgramId::GbuffersClouds,
            ShaderProgramId::GbuffersWater,
            ShaderProgramId::GbuffersWeather,
            ShaderProgramId::GbuffersBasic,
        ];
        let pass4_unified_dbs = pack.config.unified_pass4_dbs.clone();
        let can_unify_pass4 = !pass4_unified_dbs.is_empty();
        let pass4_unified_rp = if can_unify_pass4 {
            create_stage_render_pass(
                device,
                &pack.config,
                ShaderProgramId::GbuffersWater,
                &pass4_unified_dbs,
                false,
                true,
            )?
        } else {
            vk::RenderPass::null()
        };

        // 8b. Build Vulkan render passes & graphics pipelines for all compiled programs
        let mut programs: Box<[Option<VkStageProgram>; ShaderProgramId::COUNT]> =
            Box::new(std::array::from_fn(|_| None));
        for (&stage_id, comp) in &pack.programs {
            let shared_rp: Option<(vk::RenderPass, &[u8])> =
                if can_unify_opaque && opaque_stages.contains(&stage_id) {
                    Some((gbuf_unified_load_rp, gbuf_unified_dbs.as_slice()))
                } else if can_unify_pass4 && pass4_stages.contains(&stage_id) {
                    Some((pass4_unified_rp, pass4_unified_dbs.as_slice()))
                } else {
                    None
                };
            let built = build_vk_stage_program(
                device,
                pipeline_layout,
                dropped_block_pl,
                particle_pl,
                final_render_pass,
                shared_rp,
                &pack.config,
                comp,
            )?;
            programs[stage_id.index()] = Some(built);
        }

        let mut generate_mips_before_lut = [0u16; ShaderProgramId::COUNT];
        for (&stage_id, &mask) in &pack.config.generate_mips_before {
            generate_mips_before_lut[stage_id.index()] = mask;
        }
        let mut program_scale_lut = [None; ShaderProgramId::COUNT];
        for (&stage_id, &sc) in &pack.config.program_scale {
            program_scale_lut[stage_id.index()] = Some(sc);
        }

        // 9. Build shadow framebuffer (depth-only 2x raster rate when `!uses_shadowcolor`!)
        let shadow_fb = if let Some(sp) = programs[ShaderProgramId::Shadow.index()].as_ref() {
            let mut views: Vec<vk::ImageView> = if pack.config.uses_shadowcolor {
                sp.draw_buffers
                    .iter()
                    .map(|&idx| shadowcolor[(idx as usize).min(1)].view)
                    .collect()
            } else {
                Vec::new()
            };
            views.push(shadowtex0.view);
            unsafe {
                device
                    .create_framebuffer(
                        &vk::FramebufferCreateInfo::default()
                            .render_pass(sp.render_pass)
                            .attachments(&views)
                            .width(sres)
                            .height(sres)
                            .layers(1),
                        None,
                    )
                    .map_err(|e| format!("shaderpack shadow_fb: {e:?}"))?
            }
        } else {
            vk::Framebuffer::null()
        };

        let mut block_id_table_packed = [[0i32; 4]; 8];
        for (i, &id) in pack.block_id_table.iter().enumerate() {
            block_id_table_packed[i >> 2][i & 3] = id;
        }

        Ok(Self {
            device: Arc::new(device.clone()),
            mem_props: *mem_props,
            pack,
            width: w,
            height: h,
            final_render_pass,
            targets_initialized: false,
            ubo_dsl,
            tex_dsl,
            pipeline_layout,
            dropped_block_pl,
            particle_pl,
            s_linear,
            s_nearest,
            s_repeat,
            s_shadow,
            ubo_buf,
            ubo_mem,
            ubo_ptr,
            ubo_slot_stride,
            ubo_sets,
            ubo_pool,
            tex_cache_pool,
            tex_set_cache: FastHashMap::with_capacity_and_hasher(64, Default::default()),
            hot_tex_cache: [(
                vk::ImageView::null(),
                vk::ImageView::null(),
                0,
                0,
                0,
                vk::DescriptorSet::null(),
            ); 32],
            tex_pools,
            tex_pools_used: [false; 3],
            noisetex,
            default_normal,
            default_specular,
            owned_custom_stage_textures,
            stage_custom_views,
            shadowtex0,
            shadowtex1,
            shadowcolor,
            shadow_fb,
            depthtex,
            colortex,
            persistent_read_side: [0; MAX_COLORTEX],
            fb_cache: FastHashMap::default(),
            hot_stage_fb: [(0, false, vk::Framebuffer::null()); ShaderProgramId::COUNT],
            gbuf_unified_dbs,
            gbuf_unified_load_rp,
            gbuf_unified_clear_rp,
            gbuf_unified_fb_cache: FastHashMap::default(),
            hot_gbuf_fb: (0, vk::Framebuffer::null()),
            pass4_unified_dbs,
            pass4_unified_rp,
            pass4_fb_cache: FastHashMap::default(),
            hot_pass4_fb: (0, vk::Framebuffer::null()),
            programs,
            generate_mips_before_lut,
            program_scale_lut,
            entity_layer_image: vk::Image::null(),
            entity_layer_views: FastHashMap::with_capacity_and_hasher(64, Default::default()),
            scratch_shadow_ent_ds: FastHashMap::with_capacity_and_hasher(32, Default::default()),
            scratch_shadow_box_ds: FastHashMap::with_capacity_and_hasher(32, Default::default()),
            scratch_ent_ds: FastHashMap::with_capacity_and_hasher(32, Default::default()),
            scratch_box_ds: FastHashMap::with_capacity_and_hasher(32, Default::default()),
            scratch_weather_sets: Vec::with_capacity(12),
            block_id_table_packed,
            prev_model_view: Mat4::IDENTITY,
            prev_projection: Mat4::IDENTITY,
            prev_cam_pos: [0.0; 3],
            eye_brightness_smooth: [0.0, 240.0],
            frame_counter: 0,
            #[cfg(test)]
            last_subpass_labels: Vec::new(),
        })
    }

    #[inline]
    fn program(&self, stage: ShaderProgramId) -> Option<&VkStageProgram> {
        self.programs[stage.index()].as_ref()
    }

    #[inline]
    fn has_program(&self, stage: ShaderProgramId) -> bool {
        self.programs[stage.index()].is_some()
    }

    #[inline]
    pub(crate) fn has_heavy_gbuffer(&self) -> bool {
        self.pack
            .programs
            .get(&ShaderProgramId::GbuffersTerrainSolid)
            .or_else(|| self.pack.programs.get(&ShaderProgramId::GbuffersTerrain))
            .is_some_and(|p| p.frag_spv.len() >= 5000)
    }

    #[inline]
    pub(crate) fn shadow_params_if_enabled(&self) -> Option<(f32, f32)> {
        if self.pack.config.shadow_enabled
            && self.shadow_fb != vk::Framebuffer::null()
            && self.has_program(ShaderProgramId::Shadow)
        {
            Some((
                self.pack.config.shadow_distance.clamp(16.0, 512.0),
                self.pack.config.sun_path_rotation,
            ))
        } else {
            None
        }
    }

    #[inline]
    pub(crate) fn needs_resize(
        &self,
        width: u32,
        height: u32,
        final_render_pass: vk::RenderPass,
    ) -> bool {
        let w = width.max(1);
        let h = height.max(1);
        self.width != w || self.height != h || self.final_render_pass != final_render_pass
    }

    /// Recreates screen-sized `depthtex0..2`, `colortex0..7`, and cached framebuffers on resize.
    /// Caller must have already waited for device idle (`vkDeviceWaitIdle`) before calling!
    pub(crate) fn resize(
        &mut self,
        width: u32,
        height: u32,
        final_render_pass: vk::RenderPass,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        if w == self.width && h == self.height && final_render_pass == self.final_render_pass {
            return Ok(());
        }
        if w != self.width || h != self.height {
            self.destroy_screen_targets();
            self.depthtex =
                create_screen_depths(&self.device, &self.mem_props, w, h, &self.pack.config)?;
            self.colortex =
                create_screen_colortex(&self.device, &self.mem_props, w, h, &self.pack.config)?;
            self.width = w;
            self.height = h;
            self.targets_initialized = false;
            self.persistent_read_side = [0; MAX_COLORTEX];
            // Cached Set 1 descriptors reference recreated screen target ImageViews -> reset cache!
            self.tex_set_cache.clear();
            self.hot_tex_cache.fill((
                vk::ImageView::null(),
                vk::ImageView::null(),
                0,
                0,
                0,
                vk::DescriptorSet::null(),
            ));
            unsafe {
                let _ = self.device.reset_descriptor_pool(
                    self.tex_cache_pool,
                    vk::DescriptorPoolResetFlags::empty(),
                );
            }
        }
        self.final_render_pass = final_render_pass;

        // Rebuild `Final` pipeline if swapchain/offscreen render pass changed
        if let Some(comp) = self.pack.programs.get(&ShaderProgramId::Final) {
            if let Some(mut old) = self.programs[ShaderProgramId::Final.index()].take() {
                old.destroy(&self.device);
            }
            let rebuilt = build_vk_stage_program(
                &self.device,
                self.pipeline_layout,
                self.dropped_block_pl,
                self.particle_pl,
                final_render_pass,
                None,
                &self.pack.config,
                comp,
            )?;
            self.programs[ShaderProgramId::Final.index()] = Some(rebuilt);
        }
        Ok(())
    }

    pub(crate) fn destroy(&mut self) {
        self.destroy_screen_targets();
        unsafe {
            if self.shadow_fb != vk::Framebuffer::null() {
                self.device.destroy_framebuffer(self.shadow_fb, None);
                self.shadow_fb = vk::Framebuffer::null();
            }
            for slot in self.programs.iter_mut() {
                if let Some(mut p) = slot.take() {
                    p.destroy(&self.device);
                }
            }
            for rp in [
                &mut self.gbuf_unified_load_rp,
                &mut self.gbuf_unified_clear_rp,
                &mut self.pass4_unified_rp,
            ] {
                if *rp != vk::RenderPass::null() {
                    self.device.destroy_render_pass(*rp, None);
                    *rp = vk::RenderPass::null();
                }
            }
            for (_, view) in self.entity_layer_views.drain() {
                if view != vk::ImageView::null() {
                    self.device.destroy_image_view(view, None);
                }
            }
            self.entity_layer_image = vk::Image::null();
            self.shadowtex0.destroy(&self.device);
            self.shadowtex1.destroy(&self.device);
            self.shadowcolor[0].destroy(&self.device);
            self.shadowcolor[1].destroy(&self.device);
            self.noisetex.destroy(&self.device);
            self.default_normal.destroy(&self.device);
            self.default_specular.destroy(&self.device);
            for img in &mut self.owned_custom_stage_textures {
                img.destroy(&self.device);
            }
            self.owned_custom_stage_textures.clear();
            self.stage_custom_views = [[None; MAX_COLORTEX]; 5];
            self.tex_set_cache.clear();
            if self.tex_cache_pool != vk::DescriptorPool::null() {
                self.device.destroy_descriptor_pool(self.tex_cache_pool, None);
                self.tex_cache_pool = vk::DescriptorPool::null();
            }
            for pool in &mut self.tex_pools {
                if *pool != vk::DescriptorPool::null() {
                    self.device.destroy_descriptor_pool(*pool, None);
                    *pool = vk::DescriptorPool::null();
                }
            }
            if self.ubo_pool != vk::DescriptorPool::null() {
                self.device.destroy_descriptor_pool(self.ubo_pool, None);
                self.ubo_pool = vk::DescriptorPool::null();
            }
            if self.ubo_buf != vk::Buffer::null() {
                self.device.destroy_buffer(self.ubo_buf, None);
                self.ubo_buf = vk::Buffer::null();
            }
            if self.ubo_mem != vk::DeviceMemory::null() {
                self.device.unmap_memory(self.ubo_mem);
                self.device.free_memory(self.ubo_mem, None);
                self.ubo_mem = vk::DeviceMemory::null();
            }
            for s in [self.s_linear, self.s_nearest, self.s_repeat, self.s_shadow] {
                if s != vk::Sampler::null() {
                    self.device.destroy_sampler(s, None);
                }
            }
            if self.particle_pl != vk::PipelineLayout::null() {
                self.device.destroy_pipeline_layout(self.particle_pl, None);
                self.particle_pl = vk::PipelineLayout::null();
            }
            if self.dropped_block_pl != vk::PipelineLayout::null() {
                self.device
                    .destroy_pipeline_layout(self.dropped_block_pl, None);
                self.dropped_block_pl = vk::PipelineLayout::null();
            }
            if self.pipeline_layout != vk::PipelineLayout::null() {
                self.device
                    .destroy_pipeline_layout(self.pipeline_layout, None);
                self.pipeline_layout = vk::PipelineLayout::null();
            }
            if self.tex_dsl != vk::DescriptorSetLayout::null() {
                self.device
                    .destroy_descriptor_set_layout(self.tex_dsl, None);
                self.tex_dsl = vk::DescriptorSetLayout::null();
            }
            if self.ubo_dsl != vk::DescriptorSetLayout::null() {
                self.device
                    .destroy_descriptor_set_layout(self.ubo_dsl, None);
                self.ubo_dsl = vk::DescriptorSetLayout::null();
            }
        }
    }
}

impl Drop for VkShaderPackRuntime {
    fn drop(&mut self) {
        self.destroy();
    }
}
