//! GPU vertex layouts, packed 16-byte terrain vertices, mega-buffer arena, bind-group sync, and dynamic buffers.

use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};
use glam::{Vec3, Vec4};
use valkyria_core::ChunkPos;
use valkyria_models::EntityVertex;
use valkyria_particles::ParticleVertex;
use valkyria_ui::UiVertex;

use crate::camera::Frustum;
use crate::mesher::{GpuQuadAtom, MAX_TERRAIN_SECTIONS, SectionDrawMeta, TerrainVertex};
use crate::vk_fast;

pub(crate) const ENTITY_VERTEX_ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Float32x2,
    2 => Float32x3,
    3 => Float32x4
];

pub(crate) const PARTICLE_VERTEX_ATTRS: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Float32x2,
    2 => Float32x4
];

pub(crate) fn particle_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<ParticleVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &PARTICLE_VERTEX_ATTRS,
    }
}

pub(crate) fn entity_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<EntityVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ENTITY_VERTEX_ATTRS,
    }
}

pub(crate) const UI_VERTEX_ATTRS: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![
    0 => Float32x2,
    1 => Float32x2,
    2 => Float32x4
];

pub(crate) fn ui_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<UiVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &UI_VERTEX_ATTRS,
    }
}

/// Compact 16-byte GPU terrain vertex (33.3% smaller than 24B, 63.6% smaller than 44B `TerrainVertex`).
///
/// Layout (all 4-byte aligned, core Vulkan / wgpu formats):
/// - `@location(0)` `pos_light: [u16; 4]` (`Uint16x4`): section/column-local quantized `(x, y, z)`
///   plus lossless `(block_light_240 | (sky_light_240 << 8))` (`0..=240`).
/// - `@location(1)` `uv: [u16; 2]` (`Unorm16x2`): atlas `(u, v)`.
/// - `@location(2)` `color_shade: [u8; 4]` (`Unorm8x4`): `(r, g, b, normal_3b | block_class_5b)`.
///
/// Chunk/section origin `(dx, dz, y_mode)` is packed into `DrawIndexedIndirectArgs::first_instance`
/// (27 bits), eliminating per-vertex float positions across both vanilla and OptiFine shaderpacks!
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuTerrainVertex {
    pub(crate) pos_light: [u16; 4],
    pub(crate) uv: [u16; 2],
    pub(crate) color_shade: [u8; 4],
}

const _: () = assert!(std::mem::size_of::<GpuTerrainVertex>() == 16);

impl GpuTerrainVertex {
    pub(crate) const ATTRS: [wgpu::VertexAttribute; 3] = [
        wgpu::VertexAttribute {
            offset: 0,
            shader_location: 0,
            format: wgpu::VertexFormat::Uint16x4,
        },
        wgpu::VertexAttribute {
            offset: 8,
            shader_location: 1,
            format: wgpu::VertexFormat::Unorm16x2,
        },
        wgpu::VertexAttribute {
            offset: 12,
            shader_location: 2,
            format: wgpu::VertexFormat::Unorm8x4,
        },
    ];

    pub(crate) fn desc() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRS,
        }
    }
}

/// Maximum quads per single indexed draw supported by the shared L2-resident `u16` quad index
/// buffer (`16,383 × 4 = 65,532 < 0xFFFF`, avoiding primitive-restart sentinel `0xFFFF`).
pub(crate) const SHARED_QUAD_IBUF_MAX_QUADS: u32 = 16_383;

/// Create the single global immutable `u16` quad index buffer (`192 KB`, permanently L2-resident)
/// shared by every `GpuQuadAtom` terrain draw across the entire engine (`[0,1,2, 0,2,3, ...]`).
pub(crate) fn create_shared_quad_index_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> (vk_fast::VkSharedBuffer, bool) {
    let mut indices = Vec::with_capacity((SHARED_QUAD_IBUF_MAX_QUADS as usize) * 6);
    for q in 0..SHARED_QUAD_IBUF_MAX_QUADS {
        let base = (q * 4) as u16;
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let byte_len = (indices.len() * std::mem::size_of::<u16>()) as u64;
    let buf = vk_fast::VkSharedBuffer::new(
        device,
        byte_len,
        wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        "shared-quad-atom-ibuf",
    );
    let used_wgpu = buf.write(queue, 0, bytemuck::cast_slice(&indices));
    (buf, used_wgpu)
}

/// Bit-exact chunk coordinate matching WGSL/GLSL `floor(v * 0.0625)`.
#[inline(always)]
pub(crate) fn chunk_coord_f32(v: f32) -> i32 {
    (v * 0.0625).floor() as i32
}

/// 5-bit `y_mode` sentinel in `DrawIndexedIndirectArgs::first_instance` (`bits 22..27`)
/// selecting column-local `1/128`-block Y quantization (`Y = -68..+444`) instead of
/// section-local `1/2048`-block Y quantization (`y_mode = 0..MAX_TERRAIN_SECTIONS`).
pub(crate) const Y_MODE_COLUMN_LOCAL: u8 = 31;

/// Pack camera-relative chunk offset `(dx, dz)` (±1024 chunks) and `y_mode` (`0..=23` section-local,
/// `31` column-local) into 27-bit `DrawIndexedIndirectArgs::first_instance`.
#[inline(always)]
pub(crate) fn pack_terrain_instance(cx: i32, cz: i32, cam_cx: i32, cam_cz: i32, y_mode: u8) -> u32 {
    let dx = ((cx - cam_cx) + 1024).clamp(0, 2047) as u32;
    let dz = ((cz - cam_cz) + 1024).clamp(0, 2047) as u32;
    dx | (dz << 11) | ((u32::from(y_mode) & 0x1F) << 22)
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn pack_terrain_verts(
    chunk_pos: ChunkPos,
    min_section_y: i32,
    section_ranges: Option<&[(u8, u32, u32)]>,
    src: &[TerrainVertex],
    indices: &[u32],
    classes: &[u8],
    dst: &mut Vec<GpuTerrainVertex>,
    vert_sy_scratch: &mut Vec<u8>,
) {
    dst.clear();
    dst.reserve(src.len());
    if let Some(ranges) = section_ranges {
        vert_sy_scratch.clear();
        vert_sy_scratch.resize(src.len(), Y_MODE_COLUMN_LOCAL);
        for &(sy, start, end) in ranges {
            let s = (start as usize).min(indices.len());
            let e = (end as usize).min(indices.len());
            for &idx in &indices[s..e] {
                let vi = idx as usize;
                if vi < vert_sy_scratch.len() {
                    vert_sy_scratch[vi] = sy;
                }
            }
        }
    }
    let base_x = (chunk_pos.x * 16) as f32;
    let base_z = (chunk_pos.z * 16) as f32;
    for (vi, v) in src.iter().enumerate() {
        let cls = classes.get(vi).copied().unwrap_or(0);
        // Sentinel `nidx = 7` marks unassigned so the FIRST triangle referencing a vertex (e.g.
        // water's upward-facing top quad before its flipped underside quad) locks its normal!
        let meta = crate::shaderpack::block_class::pack_meta(7, cls);
        let px = ((v.pos[0] - base_x + 2.0) * 2048.0 + 0.5).clamp(0.0, 65535.0) as u16;
        let pz = ((v.pos[2] - base_z + 2.0) * 2048.0 + 0.5).clamp(0.0, 65535.0) as u16;
        let sy = if section_ranges.is_some() {
            vert_sy_scratch[vi]
        } else {
            Y_MODE_COLUMN_LOCAL
        };
        let py = if sy < Y_MODE_COLUMN_LOCAL {
            let world_sec_y = ((sy as i32) + min_section_y) * 16;
            ((v.pos[1] - world_sec_y as f32 + 2.0) * 2048.0 + 0.5).clamp(0.0, 65535.0) as u16
        } else {
            ((v.pos[1] + 68.0) * 128.0 + 0.5).clamp(0.0, 65535.0) as u16
        };
        // Exact lossless 0..=240 vanilla lightmap encoding (flat `L*16` and 4-corner smooth `4*k`
        // are exact integers in `0..=240`).
        let bl = (v.light_uv[0].clamp(0.0, 1.0) * 240.0 + 0.5) as u16;
        let sl = (v.light_uv[1].clamp(0.0, 1.0) * 240.0 + 0.5) as u16;
        let packed_light = (bl & 0xFF) | ((sl & 0xFF) << 8);
        dst.push(GpuTerrainVertex {
            pos_light: [px, py, pz, packed_light],
            uv: [
                (v.uv[0].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16,
                (v.uv[1].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16,
            ],
            color_shade: [
                (v.color_shade[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                (v.color_shade[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                (v.color_shade[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                meta,
            ],
        });
    }
    // Derive exact per-triangle geometric face normal (`0..=5`) and pack into `color_shade[3]`
    // bits `0..3` so OptiFine/Iris shaderpacks get real `gl_Normal` + `at_tangent` with ZERO
    // extra bytes in the 16-byte `GpuTerrainVertex` mega-buffer!
    for tri in indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 < src.len() && i1 < src.len() && i2 < src.len() {
            let p0 = src[i0].pos;
            let p1 = src[i1].pos;
            let p2 = src[i2].pos;
            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let n = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let nidx = crate::shaderpack::block_class::normal_to_idx(n);
            for idx in [i0, i1, i2] {
                if (dst[idx].color_shade[3] & 7) == 7 {
                    let cls = dst[idx].color_shade[3] >> 3;
                    dst[idx].color_shade[3] = crate::shaderpack::block_class::pack_meta(nidx, cls);
                }
            }
        }
    }
    for v in dst.iter_mut() {
        if (v.color_shade[3] & 7) == 7 {
            let cls = v.color_shade[3] >> 3;
            v.color_shade[3] = crate::shaderpack::block_class::pack_meta(0, cls);
        }
    }
}

/// Exact 20-byte Vulkan/DX12/WGPU `DrawIndexedIndirectArgs` layout for `multi_draw_indexed_indirect`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct DrawIndexedIndirectArgs {
    pub(crate) index_count: u32,
    pub(crate) instance_count: u32,
    pub(crate) first_index: u32,
    pub(crate) base_vertex: i32,
    pub(crate) first_instance: u32,
}

/// Sub-allocated vertex/index slice inside [`TerrainGpuArena`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct ArenaSlice {
    pub(crate) slab: u16,
    pub(crate) vert_offset: u32,
    pub(crate) vert_count: u32,
    pub(crate) idx_offset: u32,
    pub(crate) idx_count: u32,
}

/// Sub-allocated 16-byte `GpuQuadAtom` slice inside [`QuadAtomGpuArena`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct QuadArenaSlice {
    pub(crate) slab: u16,
    pub(crate) quad_offset: u32,
    pub(crate) quad_count: u32,
}

/// Shared texture bind-group wrapper holding the `wgpu::BindGroup`, a live `wgpu::TextureView`
/// clone, and its raw Vulkan `(vk::ImageView, VkSamplerKind)` handle for `VkFastRenderer`.
///
/// Implements `Deref<Target = wgpu::BindGroup>` so all existing `wgpu` pass code works unchanged.
pub(crate) struct TexBindGroup {
    pub(crate) bg: wgpu::BindGroup,
    pub(crate) _view: wgpu::TextureView,
    pub(crate) vk: vk_fast::VkTexHandle,
}

impl TexBindGroup {
    #[inline]
    pub(crate) fn new(
        bg: wgpu::BindGroup,
        view: &wgpu::TextureView,
        sampler: vk_fast::VkSamplerKind,
    ) -> Self {
        Self {
            bg,
            _view: view.clone(),
            vk: vk_fast::VkTexHandle {
                view: vk_fast::extract_vk_image_view(view),
                sampler,
            },
        }
    }

    #[inline]
    pub(crate) fn vk_handle(&self) -> vk_fast::VkTexHandle {
        self.vk
    }
}

impl std::ops::Deref for TexBindGroup {
    type Target = wgpu::BindGroup;
    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.bg
    }
}

impl<'a> From<&'a TexBindGroup> for Option<&'a wgpu::BindGroup> {
    #[inline]
    fn from(t: &'a TexBindGroup) -> Self {
        Some(&t.bg)
    }
}

#[inline]
pub(crate) fn classify_sampler(
    s: &wgpu::Sampler,
    nearest_repeat: &wgpu::Sampler,
    lightmap: &wgpu::Sampler,
    repeat: &wgpu::Sampler,
    atlas_mipmap: &wgpu::Sampler,
) -> vk_fast::VkSamplerKind {
    let p = s as *const wgpu::Sampler;
    if std::ptr::eq(p, nearest_repeat) {
        vk_fast::VkSamplerKind::NearestRepeat
    } else if std::ptr::eq(p, lightmap) {
        vk_fast::VkSamplerKind::LinearClamp
    } else if std::ptr::eq(p, repeat) {
        vk_fast::VkSamplerKind::LinearRepeat
    } else if std::ptr::eq(p, atlas_mipmap) {
        vk_fast::VkSamplerKind::AtlasMipmap
    } else {
        vk_fast::VkSamplerKind::NearestClamp
    }
}

/// 1×1 dummy `wgpu` pass that transitions freshly `write_texture`-uploaded textures cleanly from
/// `COPY_DST` -> `TextureUses::RESOURCE` (`VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL`) inside BOTH
/// GPU hardware and `wgpu-core`'s tracker so `VkFastRenderer` and `wgpu` fallback frames stay 100%
/// Vulkan-spec synchronized with zero duplicate VRAM!
pub(crate) struct VkTexLayoutSyncer {
    pub(crate) dummy_view: wgpu::TextureView,
    pub(crate) pipe_2d: wgpu::RenderPipeline,
    pub(crate) pipe_array: wgpu::RenderPipeline,
    pub(crate) pipe_ui: wgpu::RenderPipeline,
}

impl VkTexLayoutSyncer {
    pub(crate) fn new(
        device: &wgpu::Device,
        texture_bgl: &wgpu::BindGroupLayout,
        entity_box_tex_bgl: &wgpu::BindGroupLayout,
        ui_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let dummy_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vk-tex-sync-dummy"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let dummy_view = dummy_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let make_pipe = |label: &str, bgl: &wgpu::BindGroupLayout, wgsl: &str| {
            let sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            });
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[bgl],
                push_constant_ranges: &[],
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &sm,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &sm,
                    entry_point: Some("fs"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        let pipe_2d = make_pipe(
            "vk-tex-sync-2d",
            texture_bgl,
            r#"
            @group(0) @binding(0) var t: texture_2d<f32>;
            @group(0) @binding(1) var s: sampler;
            @vertex fn vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
            @fragment fn fs() -> @location(0) vec4<f32> { return textureSample(t, s, vec2<f32>(0.0)); }
            "#,
        );
        let pipe_array = make_pipe(
            "vk-tex-sync-array",
            entity_box_tex_bgl,
            r#"
            @group(0) @binding(0) var t: texture_2d_array<f32>;
            @group(0) @binding(1) var s: sampler;
            @vertex fn vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
            @fragment fn fs() -> @location(0) vec4<f32> { return textureSample(t, s, vec2<f32>(0.0), 0); }
            "#,
        );
        let pipe_ui = make_pipe(
            "vk-tex-sync-ui",
            ui_bgl,
            r#"
            struct U { a: vec4<f32> };
            @group(0) @binding(0) var<uniform> u: U;
            @group(0) @binding(1) var t: texture_2d<f32>;
            @group(0) @binding(2) var s: sampler;
            @group(0) @binding(3) var g: texture_2d<f32>;
            @group(0) @binding(4) var gs: sampler;
            @vertex fn vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
            @fragment fn fs() -> @location(0) vec4<f32> { return textureSample(t, s, vec2<f32>(0.0)) + textureSample(g, gs, vec2<f32>(0.0)) + u.a * 0.0; }
            "#,
        );
        Self {
            dummy_view,
            pipe_2d,
            pipe_array,
            pipe_ui,
        }
    }

    pub(crate) fn flush(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgs_2d: &[wgpu::BindGroup],
        bgs_array: &[wgpu::BindGroup],
        bgs_ui: &[wgpu::BindGroup],
    ) {
        if bgs_2d.is_empty() && bgs_array.is_empty() && bgs_ui.is_empty() {
            return;
        }
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vk-tex-layout-sync"),
        });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vk-tex-layout-sync-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.dummy_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if !bgs_2d.is_empty() {
                pass.set_pipeline(&self.pipe_2d);
                for bg in bgs_2d {
                    pass.set_bind_group(0, bg, &[]);
                    pass.draw(0..1, 0..1);
                }
            }
            if !bgs_array.is_empty() {
                pass.set_pipeline(&self.pipe_array);
                for bg in bgs_array {
                    pass.set_bind_group(0, bg, &[]);
                    pass.draw(0..1, 0..1);
                }
            }
            if !bgs_ui.is_empty() {
                pass.set_pipeline(&self.pipe_ui);
                for bg in bgs_ui {
                    pass.set_bind_group(0, bg, &[]);
                    pass.draw(0..1, 0..1);
                }
            }
        }
        queue.submit(std::iter::once(enc.finish()));
    }
}

pub(crate) struct TerrainArenaSlab {
    pub(crate) vertex_buf: vk_fast::VkSharedBuffer,
    pub(crate) index_buf: vk_fast::VkSharedBuffer,
    pub(crate) is_u16: bool,
    pub(crate) free_verts: Vec<(u32, u32)>,
    pub(crate) free_indices: Vec<(u32, u32)>,
}

/// Multi-slab free-list GPU mega-buffer allocator for chunk terrain geometry.
///
/// Packs hundreds of chunk columns into large contiguous vertex & index slabs (`u16` indices for
/// standard chunks <= 65,535 verts cutting index VRAM & L2 fetch bandwidth in half, with automatic
/// `u32` slab fallback for massive synthetic chunks) so terrain streaming performs zero per-chunk
/// `device.create_buffer` / `vkAllocateMemory` calls, and Pass 1 Solid & Cutout draw the entire
/// visible world in 1-4 `multi_draw_indexed_indirect` calls!
pub(crate) struct TerrainGpuArena {
    pub(crate) slabs: Vec<TerrainArenaSlab>,
    pub(crate) u16_scratch: Vec<u16>,
    /// Monotonic render frame counter used to defer VRAM span recycling until all
    /// in-flight GPU frames (`MAX_FRAMES_IN_FLIGHT = 3` + pipelined async present)
    /// have retired, preventing ReBAR persistently-mapped VRAM use-after-free faults.
    pub(crate) frame_seq: u64,
    pub(crate) deferred_frees: std::collections::VecDeque<(u64, ArenaSlice)>,
    pub(crate) first_slab_verts: u32,
    pub(crate) first_slab_indices: u32,
    pub(crate) big_slab_verts: u32,
    pub(crate) big_slab_indices: u32,
}

impl TerrainGpuArena {
    /// Hold freed VRAM spans for 6 rendered frames before returning them to the slab free lists
    /// (safely exceeding `MAX_FRAMES_IN_FLIGHT = 3` + dual-queue/async-present overlap).
    pub(crate) const DEFERRED_FREE_FRAMES: u64 = 6;

    pub(crate) fn with_capacities((first_v, first_i, big_v, big_i): (u32, u32, u32, u32)) -> Self {
        Self {
            slabs: Vec::with_capacity(8),
            u16_scratch: Vec::with_capacity(16_384),
            frame_seq: 0,
            deferred_frees: std::collections::VecDeque::with_capacity(256),
            first_slab_verts: first_v,
            first_slab_indices: first_i,
            big_slab_verts: big_v,
            big_slab_indices: big_i,
        }
    }

    #[inline]
    pub(crate) fn can_alloc(free: &[(u32, u32)], count: u32) -> bool {
        free.iter().any(|&(_, len)| len >= count)
    }

    #[inline]
    pub(crate) fn take_from_free(free: &mut Vec<(u32, u32)>, count: u32) -> u32 {
        for i in 0..free.len() {
            let (start, len) = free[i];
            if len >= count {
                if len == count {
                    free.remove(i);
                } else {
                    free[i] = (start + count, len - count);
                }
                return start;
            }
        }
        unreachable!("can_alloc verified free span availability")
    }

    pub(crate) fn return_to_free(free: &mut Vec<(u32, u32)>, offset: u32, count: u32) {
        if count == 0 {
            return;
        }
        let pos = free.partition_point(|&(s, _)| s < offset);
        let new_start = offset;
        let mut new_len = count;
        if pos < free.len() && new_start + new_len == free[pos].0 {
            new_len += free[pos].1;
            free.remove(pos);
        }
        if pos > 0 {
            let prev = &mut free[pos - 1];
            if prev.0 + prev.1 == new_start {
                prev.1 += new_len;
                return;
            }
        }
        free.insert(pos, (new_start, new_len));
    }

    pub(crate) fn allocate(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        packed_verts: &[GpuTerrainVertex],
        indices: &[u32],
    ) -> (Option<ArenaSlice>, bool) {
        if packed_verts.is_empty() || indices.is_empty() {
            return (None, false);
        }
        let vc = packed_verts.len() as u32;
        let ic = indices.len() as u32;
        let want_u16 = vc <= u16::MAX as u32;
        let slab_idx = if let Some(idx) = self.slabs.iter().position(|s| {
            s.is_u16 == want_u16
                && Self::can_alloc(&s.free_verts, vc)
                && Self::can_alloc(&s.free_indices, ic)
        }) {
            idx
        } else {
            let (base_v, base_i) = if self.slabs.is_empty() {
                (self.first_slab_verts, self.first_slab_indices)
            } else {
                (self.big_slab_verts, self.big_slab_indices)
            };
            let v_cap = base_v.max(vc.next_power_of_two());
            let i_cap = base_i.max(ic.next_power_of_two());
            let idx_elem_bytes = if want_u16 { 2u64 } else { 4u64 };
            let vertex_buf = vk_fast::VkSharedBuffer::new(
                device,
                (v_cap as u64) * (std::mem::size_of::<GpuTerrainVertex>() as u64),
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                "terrain-arena-vbuf",
            );
            let index_buf = vk_fast::VkSharedBuffer::new(
                device,
                (i_cap as u64) * idx_elem_bytes,
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                "terrain-arena-ibuf",
            );
            self.slabs.push(TerrainArenaSlab {
                vertex_buf,
                index_buf,
                is_u16: want_u16,
                free_verts: vec![(0, v_cap)],
                free_indices: vec![(0, i_cap)],
            });
            self.slabs.len() - 1
        };

        let slab = &mut self.slabs[slab_idx];
        let vert_offset = Self::take_from_free(&mut slab.free_verts, vc);
        let idx_offset = Self::take_from_free(&mut slab.free_indices, ic);
        let w1 = slab.vertex_buf.write(
            queue,
            (vert_offset as u64) * (std::mem::size_of::<GpuTerrainVertex>() as u64),
            bytemuck::cast_slice(packed_verts),
        );
        let w2 = if slab.is_u16 {
            self.u16_scratch.clear();
            self.u16_scratch.extend(indices.iter().map(|&i| i as u16));
            slab.index_buf.write(
                queue,
                (idx_offset as u64) * 2,
                bytemuck::cast_slice(&self.u16_scratch),
            )
        } else {
            slab.index_buf.write(
                queue,
                (idx_offset as u64) * 4,
                bytemuck::cast_slice(indices),
            )
        };
        (
            Some(ArenaSlice {
                slab: slab_idx as u16,
                vert_offset,
                vert_count: vc,
                idx_offset,
                idx_count: ic,
            }),
            w1 || w2,
        )
    }

    /// Defer returning a freed slice to the slab free lists until `DEFERRED_FREE_FRAMES`
    /// frames have elapsed so in-flight GPU frames never read overwritten ReBAR VRAM.
    pub(crate) fn free(&mut self, slice: ArenaSlice) {
        self.deferred_frees.push_back((self.frame_seq, slice));
    }

    #[inline]
    pub(crate) fn return_slice_now(&mut self, slice: ArenaSlice) {
        if let Some(slab) = self.slabs.get_mut(slice.slab as usize) {
            Self::return_to_free(&mut slab.free_verts, slice.vert_offset, slice.vert_count);
            Self::return_to_free(&mut slab.free_indices, slice.idx_offset, slice.idx_count);
        }
    }

    /// Advance frame sequence and reclaim deferred frees whose GPU frames are guaranteed retired.
    pub(crate) fn advance_frame(&mut self) {
        self.frame_seq = self.frame_seq.wrapping_add(1);
        while let Some(&(freed_seq, slice)) = self.deferred_frees.front() {
            if self.frame_seq.saturating_sub(freed_seq) >= Self::DEFERRED_FREE_FRAMES {
                self.deferred_frees.pop_front();
                self.return_slice_now(slice);
            } else {
                break;
            }
        }
    }

    /// Immediately reclaim all deferred frees; caller MUST ensure the GPU is completely idle first.
    pub(crate) fn reclaim_all_after_gpu_idle(&mut self) {
        while let Some((_, slice)) = self.deferred_frees.pop_front() {
            self.return_slice_now(slice);
        }
    }

    #[inline]
    pub(crate) fn update_indices(&mut self, queue: &wgpu::Queue, slice: ArenaSlice, indices: &[u32]) -> bool {
        if let Some(slab) = self.slabs.get(slice.slab as usize)
            && indices.len() as u32 <= slice.idx_count
        {
            if slab.is_u16 {
                self.u16_scratch.clear();
                self.u16_scratch.extend(indices.iter().map(|&i| i as u16));
                slab.index_buf.write(
                    queue,
                    (slice.idx_offset as u64) * 2,
                    bytemuck::cast_slice(&self.u16_scratch),
                )
            } else {
                slab.index_buf.write(
                    queue,
                    (slice.idx_offset as u64) * 4,
                    bytemuck::cast_slice(indices),
                )
            }
        } else {
            false
        }
    }
}

/// Single mega-SSBO slab of 16-byte `GpuQuadAtom` entries (zero vertex/index buffers!).
pub(crate) struct QuadAtomSlab {
    pub(crate) quad_buf: vk_fast::VkSharedBuffer,
    pub(crate) wgpu_bg: wgpu::BindGroup,
    pub(crate) free_quads: Vec<(u32, u32)>,
}

/// Multi-slab free-list GPU mega-SSBO allocator for 16-byte `GpuQuadAtom` greedy terrain quads.
///
/// Packs up to 1,048,576 quads (2M+ triangles) into a single 16 MB slab — **4.75× smaller VRAM**
/// than `4 × 16 B` vertices + `6 × 2 B` indices, with zero per-chunk index buffers and zero CPU
/// vertex re-packing on upload!
pub(crate) struct QuadAtomGpuArena {
    pub(crate) slabs: Vec<QuadAtomSlab>,
    pub(crate) frame_seq: u64,
    pub(crate) deferred_frees: std::collections::VecDeque<(u64, QuadArenaSlice)>,
    pub(crate) first_slab_quads: u32,
    pub(crate) big_slab_quads: u32,
}

impl QuadAtomGpuArena {
    pub(crate) const DEFERRED_FREE_FRAMES: u64 = TerrainGpuArena::DEFERRED_FREE_FRAMES;

    pub(crate) fn new(first_slab_quads: u32, big_slab_quads: u32) -> Self {
        Self {
            slabs: Vec::with_capacity(4),
            frame_seq: 0,
            deferred_frees: std::collections::VecDeque::with_capacity(256),
            first_slab_quads,
            big_slab_quads,
        }
    }

    pub(crate) fn allocate(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
        quads: &[GpuQuadAtom],
    ) -> (Option<QuadArenaSlice>, bool) {
        if quads.is_empty() {
            return (None, false);
        }
        let qc = quads.len() as u32;
        let slab_idx = if let Some(idx) = self
            .slabs
            .iter()
            .position(|s| TerrainGpuArena::can_alloc(&s.free_quads, qc))
        {
            idx
        } else {
            let base_q = if self.slabs.is_empty() {
                self.first_slab_quads
            } else {
                self.big_slab_quads
            };
            let cap = base_q.max(qc.next_power_of_two());
            let quad_buf = vk_fast::VkSharedBuffer::new(
                device,
                (cap as u64) * (std::mem::size_of::<GpuQuadAtom>() as u64),
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                "quad-atom-arena-ssbo",
            );
            let wgpu_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("quad-atom-arena-bg"),
                layout: bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: quad_buf.wgpu_buf.as_entire_binding(),
                }],
            });
            self.slabs.push(QuadAtomSlab {
                quad_buf,
                wgpu_bg,
                free_quads: vec![(0, cap)],
            });
            self.slabs.len() - 1
        };

        let slab = &mut self.slabs[slab_idx];
        let quad_offset = TerrainGpuArena::take_from_free(&mut slab.free_quads, qc);
        let used_wgpu = slab.quad_buf.write(
            queue,
            (quad_offset as u64) * (std::mem::size_of::<GpuQuadAtom>() as u64),
            bytemuck::cast_slice(quads),
        );
        (
            Some(QuadArenaSlice {
                slab: slab_idx as u16,
                quad_offset,
                quad_count: qc,
            }),
            used_wgpu,
        )
    }

    pub(crate) fn free(&mut self, slice: QuadArenaSlice) {
        self.deferred_frees.push_back((self.frame_seq, slice));
    }

    #[inline]
    pub(crate) fn return_slice_now(&mut self, slice: QuadArenaSlice) {
        if let Some(slab) = self.slabs.get_mut(slice.slab as usize) {
            TerrainGpuArena::return_to_free(
                &mut slab.free_quads,
                slice.quad_offset,
                slice.quad_count,
            );
        }
    }

    pub(crate) fn advance_frame(&mut self) {
        self.frame_seq = self.frame_seq.wrapping_add(1);
        while let Some(&(freed_seq, slice)) = self.deferred_frees.front() {
            if self.frame_seq.saturating_sub(freed_seq) >= Self::DEFERRED_FREE_FRAMES {
                self.deferred_frees.pop_front();
                self.return_slice_now(slice);
            } else {
                break;
            }
        }
    }

    pub(crate) fn reclaim_all_after_gpu_idle(&mut self) {
        while let Some((_, slice)) = self.deferred_frees.pop_front() {
            self.return_slice_now(slice);
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct VisibilityCacheKey {
    pub(crate) chunks_version: u64,
    pub(crate) cam_sec: [i32; 3],
    pub(crate) cam_pos: [f32; 3],
    pub(crate) cam_bits: [u32; 3],
    pub(crate) ref_planes: [Vec4; 6],
    pub(crate) plane_bits: [[u32; 4]; 6],
    pub(crate) cull_dist_bits: u32,
    pub(crate) z_far_bits: u32,
    pub(crate) eff_fov: f32,
    pub(crate) padded: bool,
}

impl VisibilityCacheKey {
    #[inline]
    pub(crate) fn matches_exact(&self, other: &Self) -> bool {
        !self.padded
            && self.chunks_version == other.chunks_version
            && self.cull_dist_bits == other.cull_dist_bits
            && self.z_far_bits == other.z_far_bits
            && self.cam_bits == other.cam_bits
            && self.plane_bits == other.plane_bits
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn matches_conservative(
        &self,
        chunks_version: u64,
        cam_sec: [i32; 3],
        cam_pos: Vec3,
        planes: &[Vec4; 6],
        cull_dist_bits: u32,
        z_far_bits: u32,
        eff_fov: f32,
    ) -> bool {
        if !self.padded
            || self.eff_fov >= 168.0
            || self.chunks_version != chunks_version
            || self.cull_dist_bits != cull_dist_bits
            || self.z_far_bits != z_far_bits
            || self.cam_sec != cam_sec
            || (eff_fov - self.eff_fov).abs() > 0.45
            || (cam_pos.x - self.cam_pos[0]).abs() > 0.18
            || (cam_pos.y - self.cam_pos[1]).abs() > 0.18
            || (cam_pos.z - self.cam_pos[2]).abs() > 0.18
        {
            return false;
        }
        // Padded cull frustum widened FOV by +2.0° (+1.0° half-angle, sin(1°) = 0.01745) and
        // shifted planes +0.50 blocks outward, so <= 0.69° (0.012 rad) normal drift + <= 0.18
        // block translation is a strict mathematical subset of the cached visible chunks!
        const MAX_N_DELTA_SQ: f32 = 0.012 * 0.012;
        for i in 0..6 {
            let d = planes[i].truncate() - self.ref_planes[i].truncate();
            if d.length_squared() > MAX_N_DELTA_SQ {
                return false;
            }
        }
        true
    }
}

#[derive(Clone, Copy)]
pub(crate) enum FpOverlayTex {
    Atlas,
    Underwater,
}

pub(crate) struct TranslucentCpuCache {
    /// Precomputed per-quad `(centroid, [i0..i5])` pairs (4.2× smaller than storing `TerrainVertex`
    /// and 20× faster to re-sort on camera motion with zero vertex indirection or dedup loops).
    pub(crate) quads: Vec<([f32; 3], [u32; 6])>,
    pub(crate) indices: Vec<u32>,
    /// `true` when uploaded before any camera position was known (`last_trans_sort_cam_pos == None`)
    /// so the very next rendered frame sorts this chunk against the live camera regardless of
    /// distance (`RenderChunk.java:250-255`).
    pub(crate) needs_initial_sort: bool,
}

pub(crate) struct ChunkGpuMesh {
    pub(crate) pos: ChunkPos,
    pub(crate) opaque: Option<ArenaSlice>,
    pub(crate) cutout: Option<ArenaSlice>,
    pub(crate) greedy_opaque: Option<QuadArenaSlice>,
    pub(crate) greedy_cutout: Option<QuadArenaSlice>,
    pub(crate) greedy_trans: Option<QuadArenaSlice>,
    pub(crate) translucent: Option<ArenaSlice>,
    pub(crate) translucent_cpu: Option<TranslucentCpuCache>,
    /// Per-`16×16×16` sub-chunk section index ranges, tight AABB, and `VisGraph` occlusion mask.
    pub(crate) sections: [SectionDrawMeta; MAX_TERRAIN_SECTIONS],
    /// Highest `0..MAX_TERRAIN_SECTIONS` sub-chunk section index in this column containing any geometry (`-1` if empty).
    pub(crate) max_nonempty_sy: i32,
    /// Lowest `0..MAX_TERRAIN_SECTIONS` sub-chunk section index in this column containing any geometry (`MAX_TERRAIN_SECTIONS` if empty).
    pub(crate) min_nonempty_sy: i32,
    /// `true` if opaque/cutout vertices were quantized per `16×16×16` section (`y_mode = sy`),
    /// `false` for synthetic test meshes packed with column-local `y_mode = Y_MODE_COLUMN_LOCAL`.
    pub(crate) has_populated_sections: bool,
}

/// Convert vanilla 1.8.9 `mipmap_levels` setting (`0..=4`) into total GPU mipmap count
/// (`1 + mipmap_levels.min(4)`, i.e. `1..=5`).
#[inline]
pub const fn compute_block_mip_count(mipmap_levels: u32) -> u32 {
    1 + if mipmap_levels > 4 { 4 } else { mipmap_levels }
}

/// Cleanly pace the end of a frame to `max_fps` (`1..260`) using `Instant` without stalling VSync.
/// Values `0` or `>= 260` mean Unlimited (no sleep).
pub(crate) fn pace_frame_to_max_fps(frame_start: Instant, max_fps: u32, vsync_enabled: bool) {
    if vsync_enabled || max_fps == 0 || max_fps >= 260 {
        return;
    }
    let target = Duration::from_secs_f64(1.0 / max_fps as f64);
    let elapsed = frame_start.elapsed();
    if elapsed >= target {
        return;
    }
    let remaining = target - elapsed;
    // Sleep the bulk of the remaining interval leaving ~1.5ms margin for OS timer jitter,
    // then lightly yield for the remaining fraction.
    if remaining > Duration::from_micros(2_000) {
        std::thread::sleep(remaining - Duration::from_micros(1_500));
    }
    while frame_start.elapsed() < target {
        std::thread::yield_now();
    }
}

/// Returns `true` when the client is on a static menu (`screen_open` with zero loaded world chunks)
/// and should sleep ~4ms before requesting the next redraw to avoid 100% GPU power draw.
#[inline]
pub(crate) fn should_throttle_static_menu(screen_open: bool, loaded_chunk_count: usize) -> bool {
    screen_open && loaded_chunk_count == 0
}

/// Returns `true` when the camera moved farther than `threshold_sq` blocks squared since `last`.
#[inline]
pub(crate) fn camera_moved_past_threshold(
    last: Option<[f32; 3]>,
    current: [f32; 3],
    threshold_sq: f32,
) -> bool {
    match last {
        None => true,
        Some(prev) => {
            let dx = current[0] - prev[0];
            let dy = current[1] - prev[1];
            let dz = current[2] - prev[2];
            dx * dx + dy * dy + dz * dz > threshold_sq
        }
    }
}

/// Pack `LitEntityBatch` `(fullbright, no_fog)` into `EntityLightUniform.params.z` bitmask float:
/// bit 0 (`1.0`) = fullbright, bit 1 (`2.0`) = no_fog.
#[inline]
pub(crate) fn pack_entity_light_flags(fullbright: bool, no_fog: bool) -> f32 {
    (if fullbright { 1.0 } else { 0.0 }) + (if no_fog { 2.0 } else { 0.0 })
}

/// Select up to `max_count` chunk positions closest to `cam_pos` (by horizontal chunk-center
/// distance squared) for cached translucent per-quad re-sorting.
pub(crate) fn select_nearest_translucent_chunks(
    positions: impl Iterator<Item = ChunkPos>,
    cam_pos: [f32; 3],
    max_count: usize,
) -> Vec<ChunkPos> {
    if max_count == 0 {
        return Vec::new();
    }
    let mut scored: Vec<(f32, ChunkPos)> = positions
        .map(|cp| {
            let cx = cp.x as f32 * 16.0 + 8.0 - cam_pos[0];
            let cz = cp.z as f32 * 16.0 + 8.0 - cam_pos[2];
            (cx * cx + cz * cz, cp)
        })
        .collect();
    scored.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    scored.truncate(max_count);
    scored.into_iter().map(|(_, cp)| cp).collect()
}

/// Frustum-filtered variant matching `RenderGlobal.java:867-870`: prefers frustum-visible
/// translucent chunks closest to `cam_pos` (up to `max_count`, vanilla `15`).
pub(crate) fn select_nearest_visible_translucent_chunks_in_y_range(
    positions: impl Iterator<Item = ChunkPos>,
    cam_pos: [f32; 3],
    frustum: &Frustum,
    max_count: usize,
    world_min_y: f32,
    world_max_y: f32,
) -> Vec<ChunkPos> {
    select_nearest_translucent_chunks(
        positions.filter(|cp| {
            let min = Vec3::new((cp.x * 16) as f32, world_min_y, (cp.z * 16) as f32);
            let max = Vec3::new((cp.x * 16 + 16) as f32, world_max_y, (cp.z * 16 + 16) as f32);
            frustum.intersects_aabb(min, max)
        }),
        cam_pos,
        max_count,
    )
}

#[cfg(test)]
pub(crate) fn select_nearest_visible_translucent_chunks(
    positions: impl Iterator<Item = ChunkPos>,
    cam_pos: [f32; 3],
    frustum: &Frustum,
    max_count: usize,
) -> Vec<ChunkPos> {
    select_nearest_visible_translucent_chunks_in_y_range(
        positions,
        cam_pos,
        frustum,
        max_count,
        0.0,
        256.0,
    )
}

/// Grow-only reusable GPU buffer for dynamic per-frame geometry (entities and 2D HUD)
/// with exact byte-diff upload elision (skips `queue.write_buffer` staging + barriers when unchanged).
pub(crate) struct DynamicBuffer {
    pub(crate) buf: wgpu::Buffer,
    pub(crate) capacity: usize,
    pub(crate) usage: wgpu::BufferUsages,
    pub(crate) label: &'static str,
    pub(crate) last_bytes: Vec<u8>,
}

impl DynamicBuffer {
    pub(crate) const MAX_DIFF_CACHE_BYTES: usize = 512 * 1024;

    pub(crate) fn new(
        device: &wgpu::Device,
        initial_bytes: usize,
        usage: wgpu::BufferUsages,
        label: &'static str,
    ) -> Self {
        let capacity = initial_bytes.max(256).next_power_of_two();
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: capacity as u64,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            buf,
            capacity,
            usage,
            label,
            last_bytes: Vec::new(),
        }
    }

    pub(crate) fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if bytes.len() <= Self::MAX_DIFF_CACHE_BYTES && self.last_bytes.as_slice() == bytes {
            return;
        }
        if bytes.len() > self.capacity {
            let new_cap = bytes.len().next_power_of_two().max(256);
            self.buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: new_cap as u64,
                usage: self.usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.capacity = new_cap;
        }
        queue.write_buffer(&self.buf, 0, bytes);
        if bytes.len() <= Self::MAX_DIFF_CACHE_BYTES {
            self.last_bytes.clear();
            self.last_bytes.extend_from_slice(bytes);
        } else {
            self.last_bytes.clear();
        }
    }
}
