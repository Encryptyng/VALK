//! Shared per-frame command recording context, deduplicated Vulkan draw helpers,
//! Pass 1 (`shadow`), and Pass 2 (unified & fallback opaque G-buffers).

use super::targets::{image_barrier, layout_src_sync};
use super::{ShaderGpuEntities, VkShaderPackRuntime};
use crate::shaderpack::{MAX_COLORTEX, ShaderProgramId};
use ash::vk;
use valkyria_world::FastHashMap;

pub(super) type IndexedMeshVi = ((vk::Buffer, u64), (vk::Buffer, u64), u32);
pub(super) type EntityVi = ((vk::Buffer, u64), (vk::Buffer, u64));

/// Borrowed per-frame draw inputs & UBO offsets shared across all shaderpack passes,
/// eliminating 30+ argument forwarding across Pass 1..Pass 5 helpers.
pub(super) struct PassContext<'a> {
    pub cmd: vk::CommandBuffer,
    pub frame_slot: usize,
    pub sky_color: [f32; 3],
    pub atlas_view: vk::ImageView,
    pub atlas_cutout_view: vk::ImageView,
    pub lightmap_view: vk::ImageView,
    pub sun_view: vk::ImageView,
    pub moon_view: vk::ImageView,
    pub clouds_view: vk::ImageView,
    pub terrain_slabs: &'a [crate::vk_fast::VkTerrainSlabRef],
    pub indirect_loc: Option<(vk::Buffer, u64)>,
    pub indirect_cmds: &'a [crate::DrawIndexedIndirectArgs],
    /// Optional GPU Hi-Z compacted indirect draw buffers:
    /// `(dst_cmds_buf, dst_cmds_off, counts_buf, counts_off, solid_range_base, cutout_range_base)`.
    pub hiz_compact: Option<(vk::Buffer, u64, vk::Buffer, u64, u64, u64)>,
    pub solid_slab_draws: &'a [(usize, u64, u32)],
    pub cutout_slab_draws: &'a [(usize, u64, u32)],
    pub trans_slab_draws: &'a [(usize, u64, u32)],
    pub shadow_indirect_loc: Option<(vk::Buffer, u64)>,
    pub shadow_indirect_cmds: &'a [crate::DrawIndexedIndirectArgs],
    pub shadow_solid_slab_draws: &'a [(usize, u64, u32)],
    pub shadow_cutout_slab_draws: &'a [(usize, u64, u32)],
    pub supports_mdi: bool,
    pub ind_stride: u32,
    pub sky_backdrop_vi: Option<IndexedMeshVi>,
    pub sun_vi: Option<IndexedMeshVi>,
    pub moon_vi: Option<IndexedMeshVi>,
    pub lit_entity_vi: Option<EntityVi>,
    pub retained_lit_vi: Option<EntityVi>,
    pub lit_entity_cmds: &'a [crate::vk_fast::VkLitDrawCmd],
    pub gpu_ents: ShaderGpuEntities<'a>,
    pub cloud_vi: Option<(vk::Buffer, u64, vk::Buffer, u64, u32)>,
    pub weather_draws: &'a [(vk::ImageView, vk::ImageView, IndexedMeshVi)],
    pub sel_line_v: Option<(vk::Buffer, u64, u32)>,
    pub debug_line_v: Option<(vk::Buffer, u64, u32)>,
    pub ubo_set: vk::DescriptorSet,
    pub ubo_world_off: u32,
    pub ubo_shadow_off: u32,
    pub ubo_fs_off: u32,
    pub ubo_hurt_off: u32,
    pub vp_pos: vk::Viewport,
    pub sc_screen: vk::Rect2D,
}

#[derive(Clone, Copy)]
pub(super) struct EntityPresence {
    pub cpu_opaque: bool,
    pub cpu_trans: bool,
    pub gpu_box_opaque: bool,
    pub gpu_box_trans: bool,
    pub gpu_extruded: bool,
    pub gpu_dropped: bool,
}

impl EntityPresence {
    pub(super) fn detect(ctx: &PassContext<'_>) -> Self {
        let has_cpu_vi = ctx.lit_entity_vi.is_some() || ctx.retained_lit_vi.is_some();
        let has_tex_arr = ctx.gpu_ents.entity_tex_array_image != vk::Image::null();
        let has_dyn_box = has_tex_arr && ctx.gpu_ents.box_buf != vk::Buffer::null();
        let has_ret_box = has_tex_arr
            && ctx.gpu_ents.retained_box_buf != vk::Buffer::null()
            && !ctx.gpu_ents.retained_opaque_box_runs.is_empty();
        Self {
            cpu_opaque: has_cpu_vi && ctx.lit_entity_cmds.iter().any(|c| !c.translucent),
            cpu_trans: has_cpu_vi && ctx.lit_entity_cmds.iter().any(|c| c.translucent),
            gpu_box_opaque: has_ret_box || (has_dyn_box && !ctx.gpu_ents.opaque_box_runs.is_empty()),
            gpu_box_trans: has_dyn_box && !ctx.gpu_ents.translucent_box_runs.is_empty(),
            gpu_extruded: !ctx.gpu_ents.extruded_draws.is_empty()
                && ctx.gpu_ents.extruded_vb != vk::Buffer::null()
                && ctx.gpu_ents.extruded_ib != vk::Buffer::null()
                && ctx.gpu_ents.extruded_inst_buf != vk::Buffer::null(),
            gpu_dropped: ctx.gpu_ents.dropped_block_count > 0
                && ctx.gpu_ents.dropped_block_set != vk::DescriptorSet::null(),
        }
    }

    #[inline]
    pub(super) fn any(self) -> bool {
        self.cpu_opaque
            || self.cpu_trans
            || self.gpu_box_opaque
            || self.gpu_box_trans
            || self.gpu_extruded
            || self.gpu_dropped
    }

    #[inline]
    pub(super) fn any_fallback(self) -> bool {
        self.cpu_opaque
            || self.gpu_box_opaque
            || self.gpu_box_trans
            || self.gpu_extruded
            || self.gpu_dropped
    }
}

#[inline]
pub(super) unsafe fn begin_rp(
    dev: &ash::Device,
    cmd: vk::CommandBuffer,
    render_pass: vk::RenderPass,
    framebuffer: vk::Framebuffer,
    viewport: vk::Viewport,
    scissor: vk::Rect2D,
    clears: &[vk::ClearValue],
) {
    unsafe {
        let mut rp_info = vk::RenderPassBeginInfo::default()
            .render_pass(render_pass)
            .framebuffer(framebuffer)
            .render_area(scissor);
        if !clears.is_empty() {
            rp_info = rp_info.clear_values(clears);
        }
        dev.cmd_begin_render_pass(cmd, &rp_info, vk::SubpassContents::INLINE);
        dev.cmd_set_viewport(cmd, 0, &[viewport]);
        dev.cmd_set_scissor(cmd, 0, &[scissor]);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn draw_mdi_slabs(
    dev: &ash::Device,
    cmd: vk::CommandBuffer,
    slabs: &[crate::vk_fast::VkTerrainSlabRef],
    draws: &[(usize, u64, u32)],
    ind_buf: vk::Buffer,
    ind_base: u64,
    indirect_cmds: &[crate::DrawIndexedIndirectArgs],
    supports_mdi: bool,
    ind_stride: u32,
) {
    for &(slab_idx, byte_off, count) in draws {
        let slab = &slabs[slab_idx];
        unsafe {
            dev.cmd_bind_vertex_buffers(cmd, 0, &[slab.vertex_buf], &[0]);
            dev.cmd_bind_index_buffer(cmd, slab.index_buf, 0, slab.index_type);
            if supports_mdi {
                dev.cmd_draw_indexed_indirect(
                    cmd,
                    ind_buf,
                    ind_base + byte_off,
                    count,
                    ind_stride,
                );
            } else {
                let start = (byte_off / ind_stride as u64) as usize;
                for c in &indirect_cmds[start..start + count as usize] {
                    dev.cmd_draw_indexed(
                        cmd,
                        c.index_count,
                        1,
                        c.first_index,
                        c.base_vertex,
                        c.first_instance,
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn draw_mdi_slabs_opt_compact(
    dev: &ash::Device,
    cmd: vk::CommandBuffer,
    slabs: &[crate::vk_fast::VkTerrainSlabRef],
    draws: &[(usize, u64, u32)],
    ind_buf: vk::Buffer,
    ind_base: u64,
    indirect_cmds: &[crate::DrawIndexedIndirectArgs],
    supports_mdi: bool,
    ind_stride: u32,
    hiz_compact: Option<(vk::Buffer, u64, vk::Buffer, u64, u64)>,
) {
    if let Some((dst_buf, dst_off, cnt_buf, cnt_off, range_base)) = hiz_compact {
        for (i, &(slab_idx, byte_off, count)) in draws.iter().enumerate() {
            let slab = &slabs[slab_idx];
            let r_idx = range_base + i as u64;
            unsafe {
                dev.cmd_bind_vertex_buffers(cmd, 0, &[slab.vertex_buf], &[0]);
                dev.cmd_bind_index_buffer(cmd, slab.index_buf, 0, slab.index_type);
                dev.cmd_draw_indexed_indirect_count(
                    cmd,
                    dst_buf,
                    dst_off + byte_off,
                    cnt_buf,
                    cnt_off + r_idx * 4,
                    count,
                    ind_stride,
                );
            }
        }
        return;
    }
    unsafe {
        draw_mdi_slabs(
            dev,
            cmd,
            slabs,
            draws,
            ind_buf,
            ind_base,
            indirect_cmds,
            supports_mdi,
            ind_stride,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn bind_and_draw_indexed_mesh(
    dev: &ash::Device,
    cmd: vk::CommandBuffer,
    pl: vk::PipelineLayout,
    ubo_set: vk::DescriptorSet,
    tex_ds: vk::DescriptorSet,
    ubo_off: u32,
    mesh: IndexedMeshVi,
) {
    let ((vb, vo), (ib, io), idx_cnt) = mesh;
    unsafe {
        dev.cmd_bind_descriptor_sets(
            cmd,
            vk::PipelineBindPoint::GRAPHICS,
            pl,
            0,
            &[ubo_set, tex_ds],
            &[ubo_off],
        );
        dev.cmd_bind_vertex_buffers(cmd, 0, &[vb], &[vo]);
        dev.cmd_bind_index_buffer(cmd, ib, io, vk::IndexType::UINT32);
        dev.cmd_draw_indexed(cmd, idx_cnt, 1, 0, 0, 0);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn record_cpu_entity_draws(
    dev: &ash::Device,
    ctx: &PassContext<'_>,
    pl: vk::PipelineLayout,
    pipe: vk::Pipeline,
    ubo_off: u32,
    ds_by_tex: &FastHashMap<crate::vk_fast::VkTexHandle, vk::DescriptorSet>,
    fallback_ds: vk::DescriptorSet,
    additive_pipeline: Option<vk::Pipeline>,
) {
    let want_translucent = additive_pipeline.is_some();
    unsafe {
        let mut bound_pipeline = None;
        let mut bound_retained: Option<bool> = None;
        let mut bound_tex: Option<crate::vk_fast::VkTexHandle> = None;
        for c in ctx.lit_entity_cmds {
            if c.translucent != want_translucent {
                continue;
            }
            let vi = if c.is_retained {
                ctx.retained_lit_vi
            } else {
                ctx.lit_entity_vi
            };
            let Some(((vb, vo), (ib, io))) = vi else {
                continue;
            };
            let desired = if c.additive { additive_pipeline.unwrap_or(pipe) } else { pipe };
            if bound_pipeline != Some(desired) {
                dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, desired);
                bound_pipeline = Some(desired);
            }
            if bound_retained != Some(c.is_retained) {
                bound_retained = Some(c.is_retained);
                dev.cmd_bind_vertex_buffers(ctx.cmd, 0, &[vb], &[vo]);
                dev.cmd_bind_index_buffer(ctx.cmd, ib, io, vk::IndexType::UINT32);
            }
            if bound_tex != Some(c.tex) {
                bound_tex = Some(c.tex);
                let ds = ds_by_tex.get(&c.tex).copied().unwrap_or(fallback_ds);
                dev.cmd_bind_descriptor_sets(
                    ctx.cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    pl,
                    0,
                    &[ctx.ubo_set, ds],
                    &[ubo_off],
                );
            }
            dev.cmd_draw_indexed(
                ctx.cmd,
                c.index_range.end - c.index_range.start,
                1,
                c.index_range.start,
                c.vertex_offset,
                0,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn record_gpu_box_draws(
    dev: &ash::Device,
    ctx: &PassContext<'_>,
    pl: vk::PipelineLayout,
    pipe: vk::Pipeline,
    ubo_off: u32,
    ubo_hurt_off: u32,
    streams: &[(vk::Buffer, u64, &[(u32, bool, u32, u32)])],
    box_ds_by_layer: &FastHashMap<u32, vk::DescriptorSet>,
    fallback_ds: vk::DescriptorSet,
) {
    let support_hurt = ubo_hurt_off != ubo_off;
    let mut pipe_bound = false;
    let mut bound_key: Option<(u32, bool)> = None;
    unsafe {
        for &(box_buf, box_base_off, runs) in streams {
            if box_buf == vk::Buffer::null() || runs.is_empty() {
                continue;
            }
            if !pipe_bound {
                dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
                pipe_bound = true;
            }
            dev.cmd_bind_vertex_buffers(ctx.cmd, 0, &[box_buf], &[box_base_off]);
            for &(layer, is_hurt, first_inst, count) in runs {
                if count == 0 {
                    continue;
                }
                let eff_hurt = support_hurt && is_hurt;
                if bound_key != Some((layer, eff_hurt)) {
                    bound_key = Some((layer, eff_hurt));
                    let ds = box_ds_by_layer.get(&layer).copied().unwrap_or(fallback_ds);
                    let uoff = if eff_hurt { ubo_hurt_off } else { ubo_off };
                    dev.cmd_bind_descriptor_sets(
                        ctx.cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        pl,
                        0,
                        &[ctx.ubo_set, ds],
                        &[uoff],
                    );
                }
                dev.cmd_draw(ctx.cmd, 36, count, 0, first_inst);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn record_gpu_extruded_draws(
    dev: &ash::Device,
    ctx: &PassContext<'_>,
    pl: vk::PipelineLayout,
    pipe: vk::Pipeline,
    ubo_off: u32,
    block_atlas_ds: vk::DescriptorSet,
    item_atlas_ds: vk::DescriptorSet,
) {
    let ge = ctx.gpu_ents;
    unsafe {
        dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
        dev.cmd_bind_vertex_buffers(
            ctx.cmd,
            0,
            &[ge.extruded_vb, ge.extruded_inst_buf],
            &[0, ge.extruded_inst_off],
        );
        dev.cmd_bind_index_buffer(ctx.cmd, ge.extruded_ib, 0, vk::IndexType::UINT32);
        let mut bound_block: Option<bool> = None;
        for d in ge.extruded_draws {
            if d.instance_count == 0 {
                continue;
            }
            let Some(&(vtx_off, first_idx, idx_cnt)) = ge.extruded_mesh_slices.get(d.mesh_id as usize)
            else {
                continue;
            };
            if idx_cnt == 0 {
                continue;
            }
            if bound_block != Some(d.is_block_atlas) {
                bound_block = Some(d.is_block_atlas);
                let ds = if d.is_block_atlas {
                    block_atlas_ds
                } else {
                    item_atlas_ds
                };
                dev.cmd_bind_descriptor_sets(
                    ctx.cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    pl,
                    0,
                    &[ctx.ubo_set, ds],
                    &[ubo_off],
                );
            }
            dev.cmd_draw_indexed(
                ctx.cmd,
                idx_cnt,
                d.instance_count,
                first_idx,
                vtx_off,
                d.first_instance,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn record_gpu_dropped_block_draw(
    dev: &ash::Device,
    ctx: &PassContext<'_>,
    dropped_block_pl: vk::PipelineLayout,
    pipe: vk::Pipeline,
    ubo_off: u32,
    block_atlas_ds: vk::DescriptorSet,
) {
    let ge = ctx.gpu_ents;
    unsafe {
        dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
        dev.cmd_bind_descriptor_sets(
            ctx.cmd,
            vk::PipelineBindPoint::GRAPHICS,
            dropped_block_pl,
            0,
            &[ctx.ubo_set, block_atlas_ds, ge.dropped_block_set],
            &[ubo_off, ge.dropped_block_inst_off, ge.dropped_block_uv_off],
        );
        dev.cmd_draw(ctx.cmd, 36, ge.dropped_block_count, 0, 0);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn record_gbuf_entities_draws(
    dev: &ash::Device,
    ctx: &PassContext<'_>,
    pl: vk::PipelineLayout,
    dropped_block_pl: vk::PipelineLayout,
    p: &super::VkStageProgram,
    ents: EntityPresence,
    include_cpu_trans: bool,
    ds_by_tex: &FastHashMap<crate::vk_fast::VkTexHandle, vk::DescriptorSet>,
    box_ds_by_layer: &FastHashMap<u32, vk::DescriptorSet>,
    fallback_ds: vk::DescriptorSet,
    item_ds: vk::DescriptorSet,
) {
    unsafe {
        if ents.cpu_opaque {
            record_cpu_entity_draws(
                dev,
                ctx,
                pl,
                p.pipeline,
                ctx.ubo_world_off,
                ds_by_tex,
                fallback_ds,
                None,
            );
        }
        if ents.gpu_box_opaque && p.box_pipeline != vk::Pipeline::null() {
            record_gpu_box_draws(
                dev,
                ctx,
                pl,
                p.box_pipeline,
                ctx.ubo_world_off,
                ctx.ubo_hurt_off,
                &[
                    (
                        ctx.gpu_ents.retained_box_buf,
                        0,
                        ctx.gpu_ents.retained_opaque_box_runs,
                    ),
                    (
                        ctx.gpu_ents.box_buf,
                        ctx.gpu_ents.box_base_off,
                        ctx.gpu_ents.opaque_box_runs,
                    ),
                ],
                box_ds_by_layer,
                fallback_ds,
            );
        }
        if ents.gpu_extruded && p.extruded_pipeline != vk::Pipeline::null() {
            record_gpu_extruded_draws(
                dev,
                ctx,
                pl,
                p.extruded_pipeline,
                ctx.ubo_world_off,
                fallback_ds,
                item_ds,
            );
        }
        if ents.gpu_dropped && p.dropped_block_pipeline != vk::Pipeline::null() {
            record_gpu_dropped_block_draw(
                dev,
                ctx,
                dropped_block_pl,
                p.dropped_block_pipeline,
                ctx.ubo_world_off,
                fallback_ds,
            );
        }
        if ents.gpu_box_trans && p.box_translucent_pipeline != vk::Pipeline::null() {
            record_gpu_box_draws(
                dev,
                ctx,
                pl,
                p.box_translucent_pipeline,
                ctx.ubo_world_off,
                ctx.ubo_hurt_off,
                &[(
                    ctx.gpu_ents.box_buf,
                    ctx.gpu_ents.box_base_off,
                    ctx.gpu_ents.translucent_box_runs,
                )],
                box_ds_by_layer,
                fallback_ds,
            );
        }
        if include_cpu_trans && ents.cpu_trans && p.extra_pipeline != vk::Pipeline::null() {
            record_cpu_entity_draws(
                dev,
                ctx,
                pl,
                p.extra_pipeline,
                ctx.ubo_world_off,
                ds_by_tex,
                fallback_ds,
                Some(p.additive_entity_pipeline),
            );
        }
    }
}

pub(super) unsafe fn record_gpu_particle_draws(
    dev: &ash::Device,
    ctx: &PassContext<'_>,
    particle_pl: vk::PipelineLayout,
    pipe: vk::Pipeline,
    layer_sets: &[vk::DescriptorSet; 5],
) {
    let ge = ctx.gpu_ents;
    unsafe {
        dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
        for (i, &(_, _, first_inst, inst_cnt)) in ge.particle_layers.iter().enumerate() {
            if inst_cnt == 0 || layer_sets[i] == vk::DescriptorSet::null() {
                continue;
            }
            dev.cmd_bind_descriptor_sets(
                ctx.cmd,
                vk::PipelineBindPoint::GRAPHICS,
                particle_pl,
                0,
                &[ctx.ubo_set, layer_sets[i], ge.particle_inst_set],
                &[ctx.ubo_world_off, ge.particle_glob_off],
            );
            dev.cmd_draw(ctx.cmd, 6, inst_cnt, 0, first_inst);
        }
    }
}

pub(super) unsafe fn record_weather_draws(
    dev: &ash::Device,
    ctx: &PassContext<'_>,
    pl: vk::PipelineLayout,
    pipe: vk::Pipeline,
    weather_sets: &[vk::DescriptorSet],
) {
    unsafe {
        dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
        for (idx, &(_, _, mesh)) in ctx.weather_draws.iter().enumerate() {
            if mesh.2 == 0 {
                continue;
            }
            bind_and_draw_indexed_mesh(
                dev,
                ctx.cmd,
                pl,
                ctx.ubo_set,
                weather_sets[idx],
                ctx.ubo_world_off,
                mesh,
            );
        }
    }
}

pub(super) unsafe fn record_line_draws(
    dev: &ash::Device,
    ctx: &PassContext<'_>,
    pl: vk::PipelineLayout,
    pipe: vk::Pipeline,
    ds: vk::DescriptorSet,
) {
    unsafe {
        dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
        dev.cmd_bind_descriptor_sets(
            ctx.cmd,
            vk::PipelineBindPoint::GRAPHICS,
            pl,
            0,
            &[ctx.ubo_set, ds],
            &[ctx.ubo_world_off],
        );
        for line_opt in [ctx.sel_line_v, ctx.debug_line_v] {
            if let Some((vb, vo, vcnt)) = line_opt
                && vcnt > 0
            {
                dev.cmd_bind_vertex_buffers(ctx.cmd, 0, &[vb], &[vo]);
                dev.cmd_draw(ctx.cmd, vcnt, 1, 0, 0);
            }
        }
    }
}

fn build_gbuf_clear_values(
    dbs: &[u8],
    sky_color: [f32; 3],
    ct_clear_colors: &[[f32; 4]; MAX_COLORTEX],
) -> ([vk::ClearValue; 9], usize) {
    let mut clears = [vk::ClearValue::default(); 9];
    let n = dbs.len().min(8);
    for (slot, &c) in dbs.iter().take(n).enumerate() {
        let rgba = if c == 0 {
            [sky_color[0], sky_color[1], sky_color[2], 1.0]
        } else {
            ct_clear_colors[(c as usize).min(MAX_COLORTEX - 1)]
        };
        clears[slot] = vk::ClearValue {
            color: vk::ClearColorValue { float32: rgba },
        };
    }
    clears[n] = vk::ClearValue {
        depth_stencil: vk::ClearDepthStencilValue {
            depth: 1.0,
            stencil: 0,
        },
    };
    (clears, n + 1)
}

impl VkShaderPackRuntime {
    #[allow(clippy::too_many_arguments)]
    fn populate_entity_desc_map(
        &mut self,
        out: &mut FastHashMap<crate::vk_fast::VkTexHandle, vk::DescriptorSet>,
        ctx: &PassContext<'_>,
        fallback_view: vk::ImageView,
        read_side: &[u8; MAX_COLORTEX],
        read_mask: u16,
        mask_bits: u32,
        stage_group: u8,
        opaque_only: bool,
    ) {
        out.clear();
        for c in ctx.lit_entity_cmds {
            if opaque_only && c.translucent {
                continue;
            }
            if !out.contains_key(&c.tex) && out.len() < 32 {
                let view = if c.tex.view != vk::ImageView::null() {
                    c.tex.view
                } else {
                    fallback_view
                };
                if let Ok(ds) = self.get_or_alloc_tex_set(
                    ctx.frame_slot,
                    view,
                    ctx.lightmap_view,
                    read_side,
                    read_mask,
                    mask_bits,
                    stage_group,
                ) {
                    out.insert(c.tex, ds);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn populate_box_layer_desc_map(
        &mut self,
        out: &mut FastHashMap<u32, vk::DescriptorSet>,
        ctx: &PassContext<'_>,
        runs_a: &[(u32, bool, u32, u32)],
        runs_b: &[(u32, bool, u32, u32)],
        runs_c: &[(u32, bool, u32, u32)],
        read_side: &[u8; MAX_COLORTEX],
        read_mask: u16,
        mask_bits: u32,
        stage_group: u8,
    ) {
        out.clear();
        for &(layer, _, _, cnt) in runs_a.iter().chain(runs_b.iter()).chain(runs_c.iter()) {
            if cnt > 0 && !out.contains_key(&layer) {
                if let Ok(lv) =
                    self.get_or_create_entity_layer_view(ctx.gpu_ents.entity_tex_array_image, layer)
                    && let Ok(ds) = self.get_or_alloc_tex_set(
                        ctx.frame_slot,
                        lv,
                        ctx.lightmap_view,
                        read_side,
                        read_mask,
                        mask_bits,
                        stage_group,
                    )
                {
                    out.insert(layer, ds);
                }
            }
        }
    }

    /// PASS 1: Shadow Map (`shadow.vsh / shadow.fsh`) via Shadow-Culled MDI Terrain + Entities.
    /// Runs in 2x-rate depth-only mode when `!uses_shadowcolor`.
    pub(super) fn record_shadow_pass(
        &mut self,
        dev: &ash::Device,
        ctx: &PassContext<'_>,
        read_side: &[u8; MAX_COLORTEX],
        read_mask: u16,
    ) -> Result<(), String> {
        let uses_shadowcolor = self.pack.config.uses_shadowcolor;
        if !(self.pack.config.shadow_enabled
            && self.shadow_fb != vk::Framebuffer::null()
            && self.has_program(ShaderProgramId::Shadow))
        {
            return Ok(());
        }
        let sres = self.pack.config.shadow_map_resolution;
        let (
            shadow_rp,
            shadow_pipe,
            shadow_solid_pipe,
            shadow_entity_pipe,
            shadow_box_pipe,
            shadow_extruded_pipe,
            shadow_dropped_pipe,
            shadow_db_count,
        ) = {
            let sp = self.program(ShaderProgramId::Shadow).unwrap();
            (
                sp.render_pass,
                sp.pipeline,
                sp.shadow_solid_pipeline,
                sp.extra_pipeline,
                sp.box_pipeline,
                sp.extruded_pipeline,
                sp.dropped_block_pipeline,
                if uses_shadowcolor {
                    sp.draw_buffers.len()
                } else {
                    0
                },
            )
        };

        let shadow_mask_bits: u32 = 1 << 16;
        let shadow_tex_ds = self.get_or_alloc_tex_set(
            ctx.frame_slot,
            ctx.atlas_cutout_view,
            ctx.lightmap_view,
            read_side,
            read_mask,
            shadow_mask_bits,
            0,
        )?;

        let allow = self.pack.config.shadow_entities;
        let ents = EntityPresence::detect(ctx);
        let has_shadow_entities =
            allow && shadow_entity_pipe != vk::Pipeline::null() && ents.cpu_opaque;
        let has_shadow_gpu_boxes =
            allow && shadow_box_pipe != vk::Pipeline::null() && ents.gpu_box_opaque;
        let has_shadow_extruded =
            allow && shadow_extruded_pipe != vk::Pipeline::null() && ents.gpu_extruded;
        let has_shadow_dropped =
            allow && shadow_dropped_pipe != vk::Pipeline::null() && ents.gpu_dropped;

        let mut shadow_ent_ds_by_tex = std::mem::take(&mut self.scratch_shadow_ent_ds);
        if has_shadow_entities {
            self.populate_entity_desc_map(
                &mut shadow_ent_ds_by_tex,
                ctx,
                ctx.atlas_cutout_view,
                read_side,
                read_mask,
                shadow_mask_bits,
                0,
                true,
            );
        } else {
            shadow_ent_ds_by_tex.clear();
        }
        let mut shadow_box_ds_by_layer = std::mem::take(&mut self.scratch_shadow_box_ds);
        if has_shadow_gpu_boxes {
            self.populate_box_layer_desc_map(
                &mut shadow_box_ds_by_layer,
                ctx,
                ctx.gpu_ents.retained_opaque_box_runs,
                ctx.gpu_ents.opaque_box_runs,
                &[],
                read_side,
                read_mask,
                shadow_mask_bits,
                0,
            );
        } else {
            shadow_box_ds_by_layer.clear();
        }
        let shadow_item_ds =
            if has_shadow_extruded && ctx.gpu_ents.item_atlas_view != vk::ImageView::null() {
                self.get_or_alloc_tex_set(
                    ctx.frame_slot,
                    ctx.gpu_ents.item_atlas_view,
                    ctx.lightmap_view,
                    read_side,
                    read_mask,
                    shadow_mask_bits,
                    0,
                )
                .unwrap_or(shadow_tex_ds)
            } else {
                shadow_tex_ds
            };

        let (s_ind_loc, s_ind_cmds, s_solid, s_cutout) = if ctx.shadow_indirect_loc.is_some()
            && (!ctx.shadow_solid_slab_draws.is_empty() || !ctx.shadow_cutout_slab_draws.is_empty())
        {
            (
                ctx.shadow_indirect_loc,
                ctx.shadow_indirect_cmds,
                ctx.shadow_solid_slab_draws,
                ctx.shadow_cutout_slab_draws,
            )
        } else {
            (
                ctx.indirect_loc,
                ctx.indirect_cmds,
                ctx.solid_slab_draws,
                ctx.cutout_slab_draws,
            )
        };

        let mut clears_arr = [vk::ClearValue::default(); 3];
        for item in clears_arr.iter_mut().take(shadow_db_count.min(2)) {
            *item = vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: [1.0, 1.0, 1.0, 1.0],
                },
            };
        }
        let clears_len = shadow_db_count.min(2) + 1;
        clears_arr[clears_len - 1] = vk::ClearValue {
            depth_stencil: vk::ClearDepthStencilValue {
                depth: 1.0,
                stencil: 0,
            },
        };
        let vp_shadow = vk::Viewport {
            x: 0.0,
            y: 0.0,
            width: sres as f32,
            height: sres as f32,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        let sc_shadow = vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: vk::Extent2D {
                width: sres,
                height: sres,
            },
        };

        unsafe {
            begin_rp(
                dev,
                ctx.cmd,
                shadow_rp,
                self.shadow_fb,
                vp_shadow,
                sc_shadow,
                &clears_arr[..clears_len],
            );
            dev.cmd_bind_descriptor_sets(
                ctx.cmd,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline_layout,
                0,
                &[ctx.ubo_set, shadow_tex_ds],
                &[ctx.ubo_shadow_off],
            );
            if let Some((ind_buf, ind_base)) = s_ind_loc {
                if !s_solid.is_empty() {
                    let pipe_for_solid = if shadow_solid_pipe != vk::Pipeline::null() {
                        shadow_solid_pipe
                    } else {
                        shadow_pipe
                    };
                    dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe_for_solid);
                    draw_mdi_slabs(
                        dev,
                        ctx.cmd,
                        ctx.terrain_slabs,
                        s_solid,
                        ind_buf,
                        ind_base,
                        s_ind_cmds,
                        ctx.supports_mdi,
                        ctx.ind_stride,
                    );
                }
                if !s_cutout.is_empty() {
                    dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, shadow_pipe);
                    draw_mdi_slabs(
                        dev,
                        ctx.cmd,
                        ctx.terrain_slabs,
                        s_cutout,
                        ind_buf,
                        ind_base,
                        s_ind_cmds,
                        ctx.supports_mdi,
                        ctx.ind_stride,
                    );
                }
            }
            if has_shadow_entities {
                record_cpu_entity_draws(
                    dev,
                    ctx,
                    self.pipeline_layout,
                    shadow_entity_pipe,
                    ctx.ubo_shadow_off,
                    &shadow_ent_ds_by_tex,
                    shadow_tex_ds,
                    None,
                );
            }
            if has_shadow_gpu_boxes {
                record_gpu_box_draws(
                    dev,
                    ctx,
                    self.pipeline_layout,
                    shadow_box_pipe,
                    ctx.ubo_shadow_off,
                    ctx.ubo_shadow_off,
                    &[
                        (
                            ctx.gpu_ents.retained_box_buf,
                            0,
                            ctx.gpu_ents.retained_opaque_box_runs,
                        ),
                        (
                            ctx.gpu_ents.box_buf,
                            ctx.gpu_ents.box_base_off,
                            ctx.gpu_ents.opaque_box_runs,
                        ),
                    ],
                    &shadow_box_ds_by_layer,
                    shadow_tex_ds,
                );
            }
            if has_shadow_extruded {
                record_gpu_extruded_draws(
                    dev,
                    ctx,
                    self.pipeline_layout,
                    shadow_extruded_pipe,
                    ctx.ubo_shadow_off,
                    shadow_tex_ds,
                    shadow_item_ds,
                );
            }
            if has_shadow_dropped {
                record_gpu_dropped_block_draw(
                    dev,
                    ctx,
                    self.dropped_block_pl,
                    shadow_dropped_pipe,
                    ctx.ubo_shadow_off,
                    shadow_tex_ds,
                );
            }
            dev.cmd_end_render_pass(ctx.cmd);
        }
        self.scratch_shadow_ent_ds = shadow_ent_ds_by_tex;
        self.scratch_shadow_box_ds = shadow_box_ds_by_layer;

        self.shadowtex0.layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        for i in 0..shadow_db_count.min(2) {
            self.shadowcolor[i].layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        }
        Ok(())
    }

    /// Fallback explicit G-buffer color/depth clear & attachment layout transitions
    /// (only used when a pack cannot unify G-buffer render passes and no single stage covers
    /// the entire G-buffer mask for `LOAD_OP_CLEAR`).
    pub(super) fn record_opaque_gbuffer_fallback_clear(
        &mut self,
        dev: &ash::Device,
        ctx: &PassContext<'_>,
        used_ct: usize,
        gbuf_ct_mask: u16,
        read_side: &[u8; MAX_COLORTEX],
    ) {
        let clear_range_color = [vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        }];
        let mut to_clear_barriers: Vec<vk::ImageMemoryBarrier> = Vec::with_capacity(used_ct + 1);
        let mut src_stages = vk::PipelineStageFlags::empty();
        for c in 0..used_ct {
            if ((gbuf_ct_mask >> c) & 1) != 0 && self.pack.config.colortex_clear[c] {
                let s = read_side[c] as usize;
                let img = &mut self.colortex[c][s];
                if img.layout != vk::ImageLayout::TRANSFER_DST_OPTIMAL {
                    let (sa, ss) = layout_src_sync(img.layout);
                    src_stages |= ss;
                    to_clear_barriers.push(image_barrier(
                        img.image,
                        vk::ImageAspectFlags::COLOR,
                        0,
                        1,
                        img.layout,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        sa,
                        vk::AccessFlags::TRANSFER_WRITE,
                    ));
                    img.layout = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
                }
            }
        }
        if self.depthtex[0].layout != vk::ImageLayout::TRANSFER_DST_OPTIMAL {
            let (sa, ss) = layout_src_sync(self.depthtex[0].layout);
            src_stages |= ss;
            to_clear_barriers.push(image_barrier(
                self.depthtex[0].image,
                vk::ImageAspectFlags::DEPTH,
                0,
                1,
                self.depthtex[0].layout,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                sa,
                vk::AccessFlags::TRANSFER_WRITE,
            ));
            self.depthtex[0].layout = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        }
        if !to_clear_barriers.is_empty() {
            unsafe {
                dev.cmd_pipeline_barrier(
                    ctx.cmd,
                    src_stages,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &to_clear_barriers,
                );
            }
        }
        for c in 0..used_ct {
            if ((gbuf_ct_mask >> c) & 1) != 0 && self.pack.config.colortex_clear[c] {
                let s = read_side[c] as usize;
                let clear_rgba = if c == 0 {
                    [ctx.sky_color[0], ctx.sky_color[1], ctx.sky_color[2], 1.0]
                } else {
                    self.pack.config.colortex_clear_color[c]
                };
                unsafe {
                    dev.cmd_clear_color_image(
                        ctx.cmd,
                        self.colortex[c][s].image,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        &vk::ClearColorValue { float32: clear_rgba },
                        &clear_range_color,
                    );
                }
            }
        }
        unsafe {
            dev.cmd_clear_depth_stencil_image(
                ctx.cmd,
                self.depthtex[0].image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &vk::ClearDepthStencilValue {
                    depth: 1.0,
                    stencil: 0,
                },
                &[vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::DEPTH,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                }],
            );
        }

        let mut gbuf_barriers: Vec<vk::ImageMemoryBarrier> = Vec::with_capacity(used_ct + 1);
        let mut src_stages = vk::PipelineStageFlags::empty();
        for c in 0..used_ct {
            if ((gbuf_ct_mask >> c) & 1) != 0 {
                let s = read_side[c] as usize;
                let img = &mut self.colortex[c][s];
                if img.layout != vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL {
                    let (sa, ss) = layout_src_sync(img.layout);
                    src_stages |= ss;
                    gbuf_barriers.push(image_barrier(
                        img.image,
                        vk::ImageAspectFlags::COLOR,
                        0,
                        1,
                        img.layout,
                        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                        sa,
                        vk::AccessFlags::COLOR_ATTACHMENT_READ
                            | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                    ));
                    img.layout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
                }
            }
        }
        if self.depthtex[0].layout != vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL {
            let (sa, ss) = layout_src_sync(self.depthtex[0].layout);
            src_stages |= ss;
            gbuf_barriers.push(image_barrier(
                self.depthtex[0].image,
                vk::ImageAspectFlags::DEPTH,
                0,
                1,
                self.depthtex[0].layout,
                vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                sa,
                vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            ));
            self.depthtex[0].layout = vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
        }
        if !gbuf_barriers.is_empty() {
            unsafe {
                dev.cmd_pipeline_barrier(
                    ctx.cmd,
                    src_stages,
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                        | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                        | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &gbuf_barriers,
                );
            }
        }
    }

    /// PASS 2 (FAST UNIFIED PATH): Skybasic + Skytextured + Terrain + Entities
    /// inside ONE SINGLE Vulkan render pass with hardware DCC/HiZ fast-clear!
    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_unified_opaque_gbuffer(
        &mut self,
        dev: &ash::Device,
        ctx: &PassContext<'_>,
        read_side: &[u8; MAX_COLORTEX],
        write_mask_0: u16,
        gbuf_tex_mask: u32,
        skybasic_will_draw: bool,
        skytex_will_draw: bool,
        terrain_will_draw: bool,
        ents: EntityPresence,
    ) -> Result<(), String> {
        let uses_depthtex1 = self.pack.config.uses_depthtex1;
        let any_entities_to_draw =
            ents.any() && self.has_program(ShaderProgramId::GbuffersEntities);

        for i in 0..self.gbuf_unified_dbs.len() {
            let c = self.gbuf_unified_dbs[i] as usize;
            if !self.pack.config.colortex_clear[c] {
                let s = read_side[c] as usize;
                if self.colortex[c][s].layout != vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL {
                    self.colortex[c][s].transition(
                        dev,
                        ctx.cmd,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    );
                }
            }
        }
        let gbuf_fb = if self.hot_gbuf_fb.1 != vk::Framebuffer::null()
            && self.hot_gbuf_fb.0 == write_mask_0
        {
            self.hot_gbuf_fb.1
        } else if let Some(&cached) = self.gbuf_unified_fb_cache.get(&write_mask_0) {
            self.hot_gbuf_fb = (write_mask_0, cached);
            cached
        } else {
            let mut views: Vec<vk::ImageView> =
                Vec::with_capacity(self.gbuf_unified_dbs.len() + 1);
            for &c in &self.gbuf_unified_dbs {
                let s = read_side[c as usize] as usize;
                views.push(self.colortex[c as usize][s].fb_view);
            }
            views.push(self.depthtex[0].fb_view);
            let created = unsafe {
                dev.create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(self.gbuf_unified_clear_rp)
                        .attachments(&views)
                        .width(self.width)
                        .height(self.height)
                        .layers(1),
                    None,
                )
                .map_err(|e| format!("shaderpack unified gbuf fb: {e:?}"))?
            };
            self.gbuf_unified_fb_cache.insert(write_mask_0, created);
            self.hot_gbuf_fb = (write_mask_0, created);
            created
        };

        let mut opt_ds = |cond: bool, view: vk::ImageView| -> Result<Option<vk::DescriptorSet>, String> {
            if cond {
                Ok(Some(self.get_or_alloc_tex_set(
                    ctx.frame_slot,
                    view,
                    ctx.lightmap_view,
                    read_side,
                    write_mask_0,
                    gbuf_tex_mask,
                    1,
                )?))
            } else {
                Ok(None)
            }
        };
        let sky_ds = opt_ds(skybasic_will_draw, ctx.atlas_view)?;
        let sun_ds = opt_ds(skytex_will_draw && ctx.sun_vi.is_some(), ctx.sun_view)?;
        let moon_ds = opt_ds(skytex_will_draw && ctx.moon_vi.is_some(), ctx.moon_view)?;
        let solid_ds = opt_ds(terrain_will_draw && !ctx.solid_slab_draws.is_empty(), ctx.atlas_view)?;
        let cutout_ds = opt_ds(
            terrain_will_draw && !ctx.cutout_slab_draws.is_empty(),
            ctx.atlas_cutout_view,
        )?;

        let mut ds_by_tex = std::mem::take(&mut self.scratch_ent_ds);
        let mut box_ds_by_layer = std::mem::take(&mut self.scratch_box_ds);
        let mut ent_fallback_ds = vk::DescriptorSet::null();
        let mut ent_item_ds = vk::DescriptorSet::null();
        if any_entities_to_draw {
            ent_fallback_ds = self.get_or_alloc_tex_set(
                ctx.frame_slot,
                ctx.atlas_view,
                ctx.lightmap_view,
                read_side,
                write_mask_0,
                gbuf_tex_mask,
                1,
            )?;
            if ents.cpu_opaque || ents.cpu_trans {
                self.populate_entity_desc_map(
                    &mut ds_by_tex,
                    ctx,
                    ctx.atlas_view,
                    read_side,
                    write_mask_0,
                    gbuf_tex_mask,
                    1,
                    false,
                );
            } else {
                ds_by_tex.clear();
            }
            if ents.gpu_box_opaque || ents.gpu_box_trans {
                self.populate_box_layer_desc_map(
                    &mut box_ds_by_layer,
                    ctx,
                    ctx.gpu_ents.retained_opaque_box_runs,
                    ctx.gpu_ents.opaque_box_runs,
                    ctx.gpu_ents.translucent_box_runs,
                    read_side,
                    write_mask_0,
                    gbuf_tex_mask,
                    1,
                );
            } else {
                box_ds_by_layer.clear();
            }
            ent_item_ds = if ents.gpu_extruded && ctx.gpu_ents.item_atlas_view != vk::ImageView::null()
            {
                self.get_or_alloc_tex_set(
                    ctx.frame_slot,
                    ctx.gpu_ents.item_atlas_view,
                    ctx.lightmap_view,
                    read_side,
                    write_mask_0,
                    gbuf_tex_mask,
                    1,
                )
                .unwrap_or(ent_fallback_ds)
            } else {
                ent_fallback_ds
            };
        } else {
            ds_by_tex.clear();
            box_ds_by_layer.clear();
        }

        let (clears_arr, clears_len) = build_gbuf_clear_values(
            &self.gbuf_unified_dbs,
            ctx.sky_color,
            &self.pack.config.colortex_clear_color,
        );
        for &c in &self.gbuf_unified_dbs {
            let s = read_side[c as usize] as usize;
            self.colortex[c as usize][s].layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        }
        self.depthtex[0].layout = if uses_depthtex1 {
            vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL
        } else {
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
        };

        unsafe {
            begin_rp(
                dev,
                ctx.cmd,
                self.gbuf_unified_clear_rp,
                gbuf_fb,
                ctx.vp_pos,
                ctx.sc_screen,
                &clears_arr[..clears_len],
            );

            // 2a-1: gbuffers_skybasic
            if let (Some(mesh), Some(ds)) = (ctx.sky_backdrop_vi, sky_ds)
                && mesh.2 > 0
                && let Some(p) = self.program(ShaderProgramId::GbuffersSkybasic)
            {
                dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, p.pipeline);
                bind_and_draw_indexed_mesh(
                    dev,
                    ctx.cmd,
                    self.pipeline_layout,
                    ctx.ubo_set,
                    ds,
                    ctx.ubo_world_off,
                    mesh,
                );
            }

            // 2a-2: gbuffers_skytextured (sun + moon)
            if skytex_will_draw
                && let Some(p) = self.program(ShaderProgramId::GbuffersSkytextured)
            {
                dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, p.pipeline);
                for pair in [(ctx.sun_vi, sun_ds), (ctx.moon_vi, moon_ds)] {
                    if let (Some(mesh), Some(ds)) = pair {
                        bind_and_draw_indexed_mesh(
                            dev,
                            ctx.cmd,
                            self.pipeline_layout,
                            ctx.ubo_set,
                            ds,
                            ctx.ubo_world_off,
                            mesh,
                        );
                    }
                }
            }

            // 2b: gbuffers_terrain_solid (zero-discard Early-Z solid!) + gbuffers_terrain (cutout MDI)
            if terrain_will_draw
                && let Some((ind_buf, ind_base)) = ctx.indirect_loc
            {
                let solid_compact = ctx
                    .hiz_compact
                    .map(|(db, doff, cb, coff, sb, _)| (db, doff, cb, coff, sb));
                let cutout_compact = ctx
                    .hiz_compact
                    .map(|(db, doff, cb, coff, _, cb_base)| (db, doff, cb, coff, cb_base));
                if let Some(ds) = solid_ds
                    && let Some(p_solid) = self
                        .program(ShaderProgramId::GbuffersTerrainSolid)
                        .or_else(|| self.program(ShaderProgramId::GbuffersTerrain))
                {
                    dev.cmd_bind_descriptor_sets(
                        ctx.cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline_layout,
                        0,
                        &[ctx.ubo_set, ds],
                        &[ctx.ubo_world_off],
                    );
                    if p_solid.extra_pipeline != vk::Pipeline::null() {
                        dev.cmd_bind_pipeline(
                            ctx.cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            p_solid.extra_pipeline,
                        );
                        draw_mdi_slabs_opt_compact(
                            dev,
                            ctx.cmd,
                            ctx.terrain_slabs,
                            ctx.solid_slab_draws,
                            ind_buf,
                            ind_base,
                            ctx.indirect_cmds,
                            ctx.supports_mdi,
                            ctx.ind_stride,
                            solid_compact,
                        );
                    }
                    dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, p_solid.pipeline);
                    draw_mdi_slabs_opt_compact(
                        dev,
                        ctx.cmd,
                        ctx.terrain_slabs,
                        ctx.solid_slab_draws,
                        ind_buf,
                        ind_base,
                        ctx.indirect_cmds,
                        ctx.supports_mdi,
                        ctx.ind_stride,
                        solid_compact,
                    );
                }
                if let Some(ds) = cutout_ds
                    && let Some(p_cut) = self.program(ShaderProgramId::GbuffersTerrain)
                {
                    dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, p_cut.pipeline);
                    dev.cmd_bind_descriptor_sets(
                        ctx.cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline_layout,
                        0,
                        &[ctx.ubo_set, ds],
                        &[ctx.ubo_world_off],
                    );
                    draw_mdi_slabs_opt_compact(
                        dev,
                        ctx.cmd,
                        ctx.terrain_slabs,
                        ctx.cutout_slab_draws,
                        ind_buf,
                        ind_base,
                        ctx.indirect_cmds,
                        ctx.supports_mdi,
                        ctx.ind_stride,
                        cutout_compact,
                    );
                }
            }

            // 2c: gbuffers_entities
            if any_entities_to_draw
                && let Some(p) = self.program(ShaderProgramId::GbuffersEntities)
            {
                record_gbuf_entities_draws(
                    dev,
                    ctx,
                    self.pipeline_layout,
                    self.dropped_block_pl,
                    p,
                    ents,
                    true,
                    &ds_by_tex,
                    &box_ds_by_layer,
                    ent_fallback_ds,
                    ent_item_ds,
                );
            }
            dev.cmd_end_render_pass(ctx.cmd);
        }
        self.scratch_ent_ds = ds_by_tex;
        self.scratch_box_ds = box_ds_by_layer;
        Ok(())
    }

    /// PASS 2 (FALLBACK): Per-stage opaque G-buffers for exotic disjoint MRT packs.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_fallback_opaque_gbuffer(
        &mut self,
        dev: &ash::Device,
        ctx: &PassContext<'_>,
        used_ct: usize,
        gbuf_ct_mask: u16,
        read_side: &[u8; MAX_COLORTEX],
        write_mask_0: u16,
        gbuf_tex_mask: u32,
        fast_clear_stage: Option<ShaderProgramId>,
        ents: EntityPresence,
    ) -> Result<(), String> {
        let ct_clear_colors = self.pack.config.colortex_clear_color;

        // 2a-1: gbuffers_skybasic
        if let Some(mesh) = ctx.sky_backdrop_vi
            && mesh.2 > 0
            && self.has_program(ShaderProgramId::GbuffersSkybasic)
        {
            let use_clear = fast_clear_stage == Some(ShaderProgramId::GbuffersSkybasic);
            let fb = self.get_or_create_fb_ex(
                ShaderProgramId::GbuffersSkybasic,
                write_mask_0,
                true,
                use_clear,
            )?;
            let sky_ds = self.get_or_alloc_tex_set(
                ctx.frame_slot,
                ctx.atlas_view,
                ctx.lightmap_view,
                read_side,
                write_mask_0,
                gbuf_tex_mask,
                1,
            )?;
            let (rp, pipe, clears_arr, clears_len) = {
                let p = self.program(ShaderProgramId::GbuffersSkybasic).unwrap();
                let rp = if use_clear { p.clear_render_pass } else { p.render_pass };
                let (c, cl) = if use_clear {
                    build_gbuf_clear_values(&p.draw_buffers, ctx.sky_color, &ct_clear_colors)
                } else {
                    ([vk::ClearValue::default(); 9], 0)
                };
                (rp, p.pipeline, c, cl)
            };
            if use_clear {
                for c in 0..used_ct {
                    if ((gbuf_ct_mask >> c) & 1) != 0 {
                        self.colortex[c][0].layout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
                    }
                }
                self.depthtex[0].layout = vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
            }
            unsafe {
                begin_rp(dev, ctx.cmd, rp, fb, ctx.vp_pos, ctx.sc_screen, &clears_arr[..clears_len]);
                dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
                bind_and_draw_indexed_mesh(
                    dev,
                    ctx.cmd,
                    self.pipeline_layout,
                    ctx.ubo_set,
                    sky_ds,
                    ctx.ubo_world_off,
                    mesh,
                );
                dev.cmd_end_render_pass(ctx.cmd);
            }
        }

        // 2a-2: gbuffers_skytextured
        if (ctx.sun_vi.is_some() || ctx.moon_vi.is_some())
            && self.has_program(ShaderProgramId::GbuffersSkytextured)
        {
            let fb = self.get_or_create_fb(ShaderProgramId::GbuffersSkytextured, write_mask_0, true)?;
            let (rp, pipe) = {
                let p = self.program(ShaderProgramId::GbuffersSkytextured).unwrap();
                (p.render_pass, p.pipeline)
            };
            let sun_ds = if ctx.sun_vi.is_some() {
                Some(self.get_or_alloc_tex_set(
                    ctx.frame_slot,
                    ctx.sun_view,
                    ctx.lightmap_view,
                    read_side,
                    write_mask_0,
                    gbuf_tex_mask,
                    1,
                )?)
            } else {
                None
            };
            let moon_ds = if ctx.moon_vi.is_some() {
                Some(self.get_or_alloc_tex_set(
                    ctx.frame_slot,
                    ctx.moon_view,
                    ctx.lightmap_view,
                    read_side,
                    write_mask_0,
                    gbuf_tex_mask,
                    1,
                )?)
            } else {
                None
            };
            unsafe {
                begin_rp(dev, ctx.cmd, rp, fb, ctx.vp_pos, ctx.sc_screen, &[]);
                dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
                for pair in [(ctx.sun_vi, sun_ds), (ctx.moon_vi, moon_ds)] {
                    if let (Some(mesh), Some(ds)) = pair {
                        bind_and_draw_indexed_mesh(
                            dev,
                            ctx.cmd,
                            self.pipeline_layout,
                            ctx.ubo_set,
                            ds,
                            ctx.ubo_world_off,
                            mesh,
                        );
                    }
                }
                dev.cmd_end_render_pass(ctx.cmd);
            }
        }

        // 2b: gbuffers_terrain
        if (!ctx.solid_slab_draws.is_empty() || !ctx.cutout_slab_draws.is_empty())
            && let Some((ind_buf, ind_base)) = ctx.indirect_loc
            && self.has_program(ShaderProgramId::GbuffersTerrain)
        {
            let use_clear = fast_clear_stage == Some(ShaderProgramId::GbuffersTerrain);
            let fb = self.get_or_create_fb_ex(
                ShaderProgramId::GbuffersTerrain,
                write_mask_0,
                true,
                use_clear,
            )?;
            let solid_ds = self.get_or_alloc_tex_set(
                ctx.frame_slot,
                ctx.atlas_view,
                ctx.lightmap_view,
                read_side,
                write_mask_0,
                gbuf_tex_mask,
                1,
            )?;
            let cutout_ds = self.get_or_alloc_tex_set(
                ctx.frame_slot,
                ctx.atlas_cutout_view,
                ctx.lightmap_view,
                read_side,
                write_mask_0,
                gbuf_tex_mask,
                1,
            )?;
            let (rp, pipe_cutout, pipe_solid, pipe_solid_zpre, clears_arr, clears_len) = {
                let p = self.program(ShaderProgramId::GbuffersTerrain).unwrap();
                let (p_sol, p_zpre) = self
                    .program(ShaderProgramId::GbuffersTerrainSolid)
                    .map_or((p.pipeline, vk::Pipeline::null()), |ps| {
                        (ps.pipeline, ps.extra_pipeline)
                    });
                let rp = if use_clear { p.clear_render_pass } else { p.render_pass };
                let (c, cl) = if use_clear {
                    build_gbuf_clear_values(&p.draw_buffers, ctx.sky_color, &ct_clear_colors)
                } else {
                    ([vk::ClearValue::default(); 9], 0)
                };
                (rp, p.pipeline, p_sol, p_zpre, c, cl)
            };
            if use_clear {
                for c in 0..used_ct {
                    if ((gbuf_ct_mask >> c) & 1) != 0 {
                        self.colortex[c][0].layout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
                    }
                }
                self.depthtex[0].layout = vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
            }
            unsafe {
                begin_rp(dev, ctx.cmd, rp, fb, ctx.vp_pos, ctx.sc_screen, &clears_arr[..clears_len]);
                let solid_compact = ctx
                    .hiz_compact
                    .map(|(db, doff, cb, coff, sb, _)| (db, doff, cb, coff, sb));
                let cutout_compact = ctx
                    .hiz_compact
                    .map(|(db, doff, cb, coff, _, cb_base)| (db, doff, cb, coff, cb_base));
                for (draws, ds, pipe, zpre, compact) in [
                    (ctx.solid_slab_draws, solid_ds, pipe_solid, pipe_solid_zpre, solid_compact),
                    (ctx.cutout_slab_draws, cutout_ds, pipe_cutout, vk::Pipeline::null(), cutout_compact),
                ] {
                    if !draws.is_empty() {
                        dev.cmd_bind_descriptor_sets(
                            ctx.cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.pipeline_layout,
                            0,
                            &[ctx.ubo_set, ds],
                            &[ctx.ubo_world_off],
                        );
                        if zpre != vk::Pipeline::null() {
                            dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, zpre);
                            draw_mdi_slabs_opt_compact(
                                dev,
                                ctx.cmd,
                                ctx.terrain_slabs,
                                draws,
                                ind_buf,
                                ind_base,
                                ctx.indirect_cmds,
                                ctx.supports_mdi,
                                ctx.ind_stride,
                                compact,
                            );
                        }
                        dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
                        draw_mdi_slabs_opt_compact(
                            dev,
                            ctx.cmd,
                            ctx.terrain_slabs,
                            draws,
                            ind_buf,
                            ind_base,
                            ctx.indirect_cmds,
                            ctx.supports_mdi,
                            ctx.ind_stride,
                            compact,
                        );
                    }
                }
                dev.cmd_end_render_pass(ctx.cmd);
            }
        }

        // 2c: gbuffers_entities
        if ents.any_fallback() && self.has_program(ShaderProgramId::GbuffersEntities) {
            let fb = self.get_or_create_fb(ShaderProgramId::GbuffersEntities, write_mask_0, true)?;
            let (rp, has_box_pipes, has_extruded_pipe) = {
                let p = self.program(ShaderProgramId::GbuffersEntities).unwrap();
                (
                    p.render_pass,
                    (ents.gpu_box_opaque && p.box_pipeline != vk::Pipeline::null())
                        || (ents.gpu_box_trans && p.box_translucent_pipeline != vk::Pipeline::null()),
                    ents.gpu_extruded && p.extruded_pipeline != vk::Pipeline::null(),
                )
            };
            let mut ds_by_tex = std::mem::take(&mut self.scratch_ent_ds);
            if ents.cpu_opaque {
                self.populate_entity_desc_map(
                    &mut ds_by_tex,
                    ctx,
                    ctx.atlas_view,
                    read_side,
                    write_mask_0,
                    gbuf_tex_mask,
                    1,
                    true,
                );
            } else {
                ds_by_tex.clear();
            }
            let mut box_ds_by_layer = std::mem::take(&mut self.scratch_box_ds);
            if has_box_pipes {
                self.populate_box_layer_desc_map(
                    &mut box_ds_by_layer,
                    ctx,
                    ctx.gpu_ents.retained_opaque_box_runs,
                    ctx.gpu_ents.opaque_box_runs,
                    ctx.gpu_ents.translucent_box_runs,
                    read_side,
                    write_mask_0,
                    gbuf_tex_mask,
                    1,
                );
            } else {
                box_ds_by_layer.clear();
            }
            let fallback_ds = self.get_or_alloc_tex_set(
                ctx.frame_slot,
                ctx.atlas_view,
                ctx.lightmap_view,
                read_side,
                write_mask_0,
                gbuf_tex_mask,
                1,
            )?;
            let item_atlas_ds =
                if has_extruded_pipe && ctx.gpu_ents.item_atlas_view != vk::ImageView::null() {
                    self.get_or_alloc_tex_set(
                        ctx.frame_slot,
                        ctx.gpu_ents.item_atlas_view,
                        ctx.lightmap_view,
                        read_side,
                        write_mask_0,
                        gbuf_tex_mask,
                        1,
                    )
                    .unwrap_or(fallback_ds)
                } else {
                    fallback_ds
                };
            if let Some(p) = self.program(ShaderProgramId::GbuffersEntities) {
                unsafe {
                    begin_rp(dev, ctx.cmd, rp, fb, ctx.vp_pos, ctx.sc_screen, &[]);
                    record_gbuf_entities_draws(
                        dev,
                        ctx,
                        self.pipeline_layout,
                        self.dropped_block_pl,
                        p,
                        ents,
                        false,
                        &ds_by_tex,
                        &box_ds_by_layer,
                        fallback_ds,
                        item_atlas_ds,
                    );
                    dev.cmd_end_render_pass(ctx.cmd);
                }
            }
            self.scratch_ent_ds = ds_by_tex;
            self.scratch_box_ds = box_ds_by_layer;
        }
        Ok(())
    }
}
