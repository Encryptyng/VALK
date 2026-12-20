//! Per-frame Vulkan command recording for the 8-pass Native Valk Next-Gen Shaderpack.

use ash::vk;
use valkyria_world::FastHashMap;

use super::VkValkShaderRuntime;
use super::targets::{BLOOM_MIPS, DYN_SHADOW_RES, img_barrier};
use super::uniforms::build_valk_frame_uniforms;
use crate::shaderpack::vk_pipeline::{ShaderFrameState, ShaderGpuEntities};

type IndexedMeshVi = ((vk::Buffer, u64), (vk::Buffer, u64), u32);
type EntityVi = ((vk::Buffer, u64), (vk::Buffer, u64));

#[inline]
unsafe fn draw_slabs(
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
            unsafe {
                dev.cmd_bind_vertex_buffers(cmd, 0, &[slab.vertex_buf], &[0]);
                dev.cmd_bind_index_buffer(cmd, slab.index_buf, 0, slab.index_type);
                dev.cmd_draw_indexed_indirect_count(
                    cmd,
                    dst_buf,
                    dst_off + byte_off,
                    cnt_buf,
                    cnt_off + (range_base + i as u64) * 4,
                    count,
                    ind_stride,
                );
            }
        }
        return;
    }
    for &(slab_idx, byte_off, count) in draws {
        let slab = &slabs[slab_idx];
        unsafe {
            dev.cmd_bind_vertex_buffers(cmd, 0, &[slab.vertex_buf], &[0]);
            dev.cmd_bind_index_buffer(cmd, slab.index_buf, 0, slab.index_type);
            if supports_mdi {
                dev.cmd_draw_indexed_indirect(cmd, ind_buf, ind_base + byte_off, count, ind_stride);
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

impl VkValkShaderRuntime {
    /// Records Passes 1..7 (Cached Shadows, Hi-Z, 2-RT G-Buffer, Half-Res Volumetrics & 3D Clouds,
    /// Full-Res Compute Lighting + GTAO, Crystal Water & Translucent, 5-Level Compute Bloom,
    /// Variance-Clipped Compute TAA) and returns Pass 8 (`final`) bind handles + `hiz_vp`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_pre_final_passes(
        &mut self,
        cmd: vk::CommandBuffer,
        frame_slot: usize,
        chunks_version: u64,
        st: &ShaderFrameState,
        min_section_y: i32,
        atlas_view: vk::ImageView,
        atlas_cutout_view: vk::ImageView,
        terrain_slabs: &[crate::vk_fast::VkTerrainSlabRef],
        indirect_loc: Option<(vk::Buffer, u64)>,
        indirect_cmds: &[crate::DrawIndexedIndirectArgs],
        hiz_compact: Option<(vk::Buffer, u64, vk::Buffer, u64, u64, u64)>,
        hiz_runner: Option<(&mut crate::hiz::HizGpuState, vk::Queue, vk::Extent2D, &crate::hiz::HizFrameJob)>,
        solid_slab_draws: &[(usize, u64, u32)],
        cutout_slab_draws: &[(usize, u64, u32)],
        trans_slab_draws: &[(usize, u64, u32)],
        shadow_indirect_loc: Option<(vk::Buffer, u64)>,
        shadow_indirect_cmds: &[crate::DrawIndexedIndirectArgs],
        shadow_solid_slab_draws: &[(usize, u64, u32)],
        shadow_cutout_slab_draws: &[(usize, u64, u32)],
        supports_mdi: bool,
        lit_entity_vi: Option<EntityVi>,
        retained_lit_vi: Option<EntityVi>,
        lit_entity_cmds: &[crate::vk_fast::VkLitDrawCmd],
        gpu_ents: ShaderGpuEntities<'_>,
        weather_draws: &[(vk::ImageView, vk::ImageView, IndexedMeshVi)],
        sel_line_v: Option<(vk::Buffer, u64, u32)>,
        debug_line_v: Option<(vk::Buffer, u64, u32)>,
        #[cfg(test)] gpu_prof: Option<(vk::QueryPool, u32)>,
    ) -> Result<
        (
            u32,
            vk::DescriptorSet,
            vk::Pipeline,
            vk::PipelineLayout,
            vk::DescriptorSet,
            [[f32; 4]; 4],
        ),
        String,
    > {
        let has_cpu_opaque = (lit_entity_vi.is_some() || retained_lit_vi.is_some())
            && lit_entity_cmds.iter().any(|c| !c.translucent);
        let has_cpu_trans = (lit_entity_vi.is_some() || retained_lit_vi.is_some())
            && lit_entity_cmds.iter().any(|c| c.translucent);
        let has_tex_arr = gpu_ents.entity_tex_array_image != vk::Image::null();
        let has_ret_box = has_tex_arr
            && gpu_ents.retained_box_buf != vk::Buffer::null()
            && !gpu_ents.retained_opaque_box_runs.is_empty();
        let has_dyn_box_opaque =
            has_tex_arr && gpu_ents.box_buf != vk::Buffer::null() && !gpu_ents.opaque_box_runs.is_empty();
        let has_dyn_box_trans = has_tex_arr
            && gpu_ents.box_buf != vk::Buffer::null()
            && !gpu_ents.translucent_box_runs.is_empty();
        let has_extruded = !gpu_ents.extruded_draws.is_empty()
            && gpu_ents.extruded_vb != vk::Buffer::null()
            && gpu_ents.extruded_ib != vk::Buffer::null()
            && gpu_ents.extruded_inst_buf != vk::Buffer::null();
        let has_dropped = gpu_ents.dropped_block_count > 0
            && gpu_ents.dropped_block_set != vk::DescriptorSet::null();
        let has_dyn_shadow =
            has_cpu_opaque || has_ret_box || has_dyn_box_opaque || has_extruded || has_dropped;

        let built = build_valk_frame_uniforms(
            &mut self.temporal,
            &self.config,
            self.dimension,
            st,
            min_section_y,
            self.targets.width,
            self.targets.height,
            chunks_version,
            has_dyn_shadow,
        );
        let cur_idx = (built.ubo.flags0[0] & 1) as usize;

        // Write UBO sub-slot 0 (normal) & sub-slot 1 (red hurt overlay for hit entities)
        let ubo_off = self.ubo_ring.write(frame_slot, 0, &built.ubo);
        let mut hurt_ubo = built.ubo;
        hurt_ubo.entity_tint = [1.0, 0.0, 0.0, 0.4];
        let ubo_hurt_off = self.ubo_ring.write(frame_slot, 1, &hurt_ubo);

        // Pre-resolve descriptor sets for atlas, cutout, item atlas, entity textures & layers, weather
        let atlas_ds = self.get_or_alloc_tex_set(atlas_view, true)?;
        let atlas_cutout_ds = self.get_or_alloc_tex_set(atlas_cutout_view, false)?;
        let item_atlas_ds = if gpu_ents.item_atlas_view != vk::ImageView::null() {
            self.get_or_alloc_tex_set(gpu_ents.item_atlas_view, false)?
        } else {
            atlas_cutout_ds
        };

        let mut cpu_ent_ds: FastHashMap<u64, vk::DescriptorSet> = FastHashMap::default();
        for c in lit_entity_cmds {
            let raw = vk::Handle::as_raw(c.tex.view);
            if !cpu_ent_ds.contains_key(&raw) && c.tex.view != vk::ImageView::null() {
                cpu_ent_ds.insert(raw, self.get_or_alloc_tex_set(c.tex.view, false)?);
            }
        }
        let mut box_layer_ds: FastHashMap<u32, vk::DescriptorSet> = FastHashMap::default();
        if has_tex_arr {
            for &(layer, _, _, cnt) in gpu_ents
                .retained_opaque_box_runs
                .iter()
                .chain(gpu_ents.opaque_box_runs.iter())
                .chain(gpu_ents.translucent_box_runs.iter())
            {
                if cnt > 0 && !box_layer_ds.contains_key(&layer) {
                    let lv = self.get_or_create_entity_layer_view(gpu_ents.entity_tex_array_image, layer)?;
                    box_layer_ds.insert(layer, self.get_or_alloc_tex_set(lv, false)?);
                }
            }
        }
        let mut weather_ds_list: Vec<vk::DescriptorSet> = Vec::with_capacity(weather_draws.len());
        for &(tv, _, _) in weather_draws {
            weather_ds_list.push(self.get_or_alloc_tex_set(tv, false)?);
        }
        let mut pinst_ds_list: [vk::DescriptorSet; 5] = [vk::DescriptorSet::null(); 5];
        if gpu_ents.particle_inst_set != vk::DescriptorSet::null() {
            for (i, &(tv, _, _, cnt)) in gpu_ents.particle_layers.iter().enumerate() {
                if cnt > 0 && tv != vk::ImageView::null() {
                    pinst_ds_list[i] = self.get_or_alloc_tex_set(tv, false)?;
                }
            }
        }

        let dev = &self.device;
        let w = self.targets.width;
        let h = self.targets.height;
        let hw = ((w + 1) / 2).max(1);
        let hh = ((h + 1) / 2).max(1);
        let ind_stride = std::mem::size_of::<crate::DrawIndexedIndirectArgs>() as u32;

        #[cfg(test)]
        #[allow(unused_assignments)]
        let mut ts_idx = 0u32;
        #[cfg(test)]
        {
            self.last_subpass_labels.clear();
        }
        #[cfg(test)]
        macro_rules! ts_begin {
            ($label:expr) => {
                if let Some((pool, qbase)) = gpu_prof {
                    if ts_idx < 11 {
                        self.last_subpass_labels.push($label.to_string());
                        dev.cmd_write_timestamp(
                            cmd,
                            vk::PipelineStageFlags::TOP_OF_PIPE,
                            pool,
                            qbase + 10 + ts_idx * 2,
                        );
                    }
                }
            };
        }
        #[cfg(test)]
        macro_rules! ts_end {
            () => {
                if let Some((pool, qbase)) = gpu_prof {
                    if ts_idx < 11 {
                        dev.cmd_write_timestamp(
                            cmd,
                            vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                            pool,
                            qbase + 10 + ts_idx * 2 + 1,
                        );
                        ts_idx += 1;
                    }
                }
            };
        }
        #[cfg(not(test))]
        macro_rules! ts_begin { ($label:expr) => {}; }
        #[cfg(not(test))]
        macro_rules! ts_end { () => {}; }

        unsafe {
            // =====================================================================
            // PASS 1a: Split Cached Static Terrain Shadow Map (skipped on ~95%+ frames!)
            // =====================================================================
            if built.render_static_shadow {
                ts_begin!("valk_static_shadow");
                let sres = self.targets.shadow_res;
                let s_vp = vk::Viewport {
                    x: 0.0,
                    y: sres as f32,
                    width: sres as f32,
                    height: -(sres as f32),
                    min_depth: 0.0,
                    max_depth: 1.0,
                };
                let s_sc = vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: vk::Extent2D { width: sres, height: sres },
                };
                let clear_d = [vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 },
                }];
                dev.cmd_begin_render_pass(
                    cmd,
                    &vk::RenderPassBeginInfo::default()
                        .render_pass(self.pipelines.rp_shadow)
                        .framebuffer(self.targets.fb_static_shadow)
                        .render_area(s_sc)
                        .clear_values(&clear_d),
                    vk::SubpassContents::INLINE,
                );
                dev.cmd_set_viewport(cmd, 0, &[s_vp]);
                dev.cmd_set_scissor(cmd, 0, &[s_sc]);
                if let Some((sh_ibuf, sh_ibase)) = shadow_indirect_loc {
                    if !shadow_solid_slab_draws.is_empty() {
                        dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_shadow_solid);
                        dev.cmd_bind_descriptor_sets(
                            cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.raster_pl, 0,
                            &[self.ubo_set, atlas_ds], &[ubo_off],
                        );
                        draw_slabs(
                            dev, cmd, terrain_slabs, shadow_solid_slab_draws, sh_ibuf, sh_ibase,
                            shadow_indirect_cmds, supports_mdi, ind_stride, None,
                        );
                    }
                    if !shadow_cutout_slab_draws.is_empty() {
                        dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_shadow_cutout);
                        dev.cmd_bind_descriptor_sets(
                            cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.raster_pl, 0,
                            &[self.ubo_set, atlas_cutout_ds], &[ubo_off],
                        );
                        draw_slabs(
                            dev, cmd, terrain_slabs, shadow_cutout_slab_draws, sh_ibuf, sh_ibase,
                            shadow_indirect_cmds, supports_mdi, ind_stride, None,
                        );
                    }
                }
                dev.cmd_end_render_pass(cmd);
                ts_end!();
            }

            // =====================================================================
            // PASS 1b: Dynamic Entity Shadow Map (512x512, only when entities exist)
            // =====================================================================
            if has_dyn_shadow && self.dimension == 0 {
                ts_begin!("valk_dyn_shadow");
                let ds_vp = vk::Viewport {
                    x: 0.0,
                    y: DYN_SHADOW_RES as f32,
                    width: DYN_SHADOW_RES as f32,
                    height: -(DYN_SHADOW_RES as f32),
                    min_depth: 0.0,
                    max_depth: 1.0,
                };
                let ds_sc = vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: vk::Extent2D { width: DYN_SHADOW_RES, height: DYN_SHADOW_RES },
                };
                let clear_d = [vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 },
                }];
                dev.cmd_begin_render_pass(
                    cmd,
                    &vk::RenderPassBeginInfo::default()
                        .render_pass(self.pipelines.rp_shadow)
                        .framebuffer(self.targets.fb_dyn_shadow)
                        .render_area(ds_sc)
                        .clear_values(&clear_d),
                    vk::SubpassContents::INLINE,
                );
                dev.cmd_set_viewport(cmd, 0, &[ds_vp]);
                dev.cmd_set_scissor(cmd, 0, &[ds_sc]);

                if has_cpu_opaque {
                    dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_shadow_entity);
                    let mut bound_ret: Option<bool> = None;
                    for c in lit_entity_cmds {
                        if c.translucent {
                            continue;
                        }
                        let vi = if c.is_retained { retained_lit_vi } else { lit_entity_vi };
                        let Some(((vb, vo), (ib, io))) = vi else { continue };
                        if bound_ret != Some(c.is_retained) {
                            bound_ret = Some(c.is_retained);
                            dev.cmd_bind_vertex_buffers(cmd, 0, &[vb], &[vo]);
                            dev.cmd_bind_index_buffer(cmd, ib, io, vk::IndexType::UINT32);
                        }
                        let ds = cpu_ent_ds
                            .get(&vk::Handle::as_raw(c.tex.view))
                            .copied()
                            .unwrap_or(atlas_cutout_ds);
                        dev.cmd_bind_descriptor_sets(
                            cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.raster_pl, 0,
                            &[self.ubo_set, ds], &[ubo_off],
                        );
                        dev.cmd_draw_indexed(cmd, c.index_range.end - c.index_range.start, 1, c.index_range.start, c.vertex_offset, 0);
                    }
                }
                if has_ret_box || has_dyn_box_opaque {
                    dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_shadow_box);
                    for (buf, off, runs) in [
                        (gpu_ents.retained_box_buf, 0u64, gpu_ents.retained_opaque_box_runs),
                        (gpu_ents.box_buf, gpu_ents.box_base_off, gpu_ents.opaque_box_runs),
                    ] {
                        if buf == vk::Buffer::null() || runs.is_empty() {
                            continue;
                        }
                        dev.cmd_bind_vertex_buffers(cmd, 0, &[buf], &[off]);
                        for &(layer, _, first, count) in runs {
                            if count == 0 { continue; }
                            if let Some(&ds) = box_layer_ds.get(&layer) {
                                dev.cmd_bind_descriptor_sets(
                                    cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.raster_pl, 0,
                                    &[self.ubo_set, ds], &[ubo_off],
                                );
                                dev.cmd_draw(cmd, 36, count, 0, first);
                            }
                        }
                    }
                }
                if has_extruded {
                    dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_shadow_extruded);
                    dev.cmd_bind_descriptor_sets(
                        cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.raster_pl, 0,
                        &[self.ubo_set, item_atlas_ds], &[ubo_off],
                    );
                    dev.cmd_bind_vertex_buffers(
                        cmd, 0, &[gpu_ents.extruded_vb, gpu_ents.extruded_inst_buf], &[0, gpu_ents.extruded_inst_off],
                    );
                    dev.cmd_bind_index_buffer(cmd, gpu_ents.extruded_ib, 0, vk::IndexType::UINT32);
                    for d in gpu_ents.extruded_draws {
                        if let Some(&(base_v, first_idx, idx_cnt)) = gpu_ents.extruded_mesh_slices.get(d.mesh_id as usize) {
                            if idx_cnt > 0 && d.instance_count > 0 {
                                dev.cmd_draw_indexed(cmd, idx_cnt, d.instance_count, first_idx, base_v, d.first_instance);
                            }
                        }
                    }
                }
                if has_dropped {
                    dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_shadow_dropped);
                    dev.cmd_bind_descriptor_sets(
                        cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.dropped_pl, 0,
                        &[self.ubo_set, atlas_ds, gpu_ents.dropped_block_set],
                        &[ubo_off, gpu_ents.dropped_block_inst_off, gpu_ents.dropped_block_uv_off],
                    );
                    dev.cmd_draw(cmd, 36, gpu_ents.dropped_block_count, 0, 0);
                }
                dev.cmd_end_render_pass(cmd);
                ts_end!();
            }

            // =====================================================================
            // Optional Auto Hi-Z Occlusion Cull before G-Buffer
            // =====================================================================
            let mut hiz_runner = hiz_runner;
            if let Some((hiz, _q, ext, hj)) = hiz_runner.as_mut() {
                hiz.record_cull(cmd, *ext, hj);
            }

            // =====================================================================
            // PASS 2: Ultra-Compact 2-RT G-Buffer (RGBA8 x 2 + D32F, full HW DCC!)
            // =====================================================================
            ts_begin!("valk_gbuffer");
            let vp_full = vk::Viewport {
                x: 0.0,
                y: h as f32,
                width: w as f32,
                height: -(h as f32),
                min_depth: 0.0,
                max_depth: 1.0,
            };
            let sc_full = vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: vk::Extent2D { width: w, height: h },
            };
            let gbuf_clears = [
                vk::ClearValue { color: vk::ClearColorValue { float32: [0.0, 0.0, 0.0, 0.0] } },
                vk::ClearValue { color: vk::ClearColorValue { float32: [0.5, 0.5, 0.0, 1.0] } },
                vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 } },
            ];
            dev.cmd_begin_render_pass(
                cmd,
                &vk::RenderPassBeginInfo::default()
                    .render_pass(self.pipelines.rp_gbuffer)
                    .framebuffer(self.targets.fb_gbuffer)
                    .render_area(sc_full)
                    .clear_values(&gbuf_clears),
                vk::SubpassContents::INLINE,
            );
            dev.cmd_set_viewport(cmd, 0, &[vp_full]);
            dev.cmd_set_scissor(cmd, 0, &[sc_full]);

            if let Some((ind_buf, ind_base)) = indirect_loc {
                if !solid_slab_draws.is_empty() {
                    dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_gbuf_solid);
                    dev.cmd_bind_descriptor_sets(
                        cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.raster_pl, 0,
                        &[self.ubo_set, atlas_ds], &[ubo_off],
                    );
                    let solid_cmp = hiz_compact.map(|(db, doff, cb, coff, sbase, _)| (db, doff, cb, coff, sbase));
                    draw_slabs(
                        dev, cmd, terrain_slabs, solid_slab_draws, ind_buf, ind_base,
                        indirect_cmds, supports_mdi, ind_stride, solid_cmp,
                    );
                }
                if !cutout_slab_draws.is_empty() {
                    dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_gbuf_cutout);
                    dev.cmd_bind_descriptor_sets(
                        cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.raster_pl, 0,
                        &[self.ubo_set, atlas_cutout_ds], &[ubo_off],
                    );
                    let cut_cmp = hiz_compact.map(|(db, doff, cb, coff, _, cbase)| (db, doff, cb, coff, cbase));
                    draw_slabs(
                        dev, cmd, terrain_slabs, cutout_slab_draws, ind_buf, ind_base,
                        indirect_cmds, supports_mdi, ind_stride, cut_cmp,
                    );
                }
            }

            if has_cpu_opaque {
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_gbuf_entity);
                let mut bound_ret: Option<bool> = None;
                for c in lit_entity_cmds {
                    if c.translucent { continue; }
                    let vi = if c.is_retained { retained_lit_vi } else { lit_entity_vi };
                    let Some(((vb, vo), (ib, io))) = vi else { continue };
                    if bound_ret != Some(c.is_retained) {
                        bound_ret = Some(c.is_retained);
                        dev.cmd_bind_vertex_buffers(cmd, 0, &[vb], &[vo]);
                        dev.cmd_bind_index_buffer(cmd, ib, io, vk::IndexType::UINT32);
                    }
                    let ds = cpu_ent_ds
                        .get(&vk::Handle::as_raw(c.tex.view))
                        .copied()
                        .unwrap_or(atlas_cutout_ds);
                    dev.cmd_bind_descriptor_sets(
                        cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.raster_pl, 0,
                        &[self.ubo_set, ds], &[ubo_off],
                    );
                    dev.cmd_draw_indexed(cmd, c.index_range.end - c.index_range.start, 1, c.index_range.start, c.vertex_offset, 0);
                }
            }
            if has_ret_box || has_dyn_box_opaque {
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_gbuf_box);
                for (buf, off, runs) in [
                    (gpu_ents.retained_box_buf, 0u64, gpu_ents.retained_opaque_box_runs),
                    (gpu_ents.box_buf, gpu_ents.box_base_off, gpu_ents.opaque_box_runs),
                ] {
                    if buf == vk::Buffer::null() || runs.is_empty() { continue; }
                    dev.cmd_bind_vertex_buffers(cmd, 0, &[buf], &[off]);
                    for &(layer, hurt, first, count) in runs {
                        if count == 0 { continue; }
                        if let Some(&ds) = box_layer_ds.get(&layer) {
                            let u_off = if hurt { ubo_hurt_off } else { ubo_off };
                            dev.cmd_bind_descriptor_sets(
                                cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.raster_pl, 0,
                                &[self.ubo_set, ds], &[u_off],
                            );
                            dev.cmd_draw(cmd, 36, count, 0, first);
                        }
                    }
                }
            }
            if has_extruded {
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_gbuf_extruded);
                dev.cmd_bind_descriptor_sets(
                    cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.raster_pl, 0,
                    &[self.ubo_set, item_atlas_ds], &[ubo_off],
                );
                dev.cmd_bind_vertex_buffers(
                    cmd, 0, &[gpu_ents.extruded_vb, gpu_ents.extruded_inst_buf], &[0, gpu_ents.extruded_inst_off],
                );
                dev.cmd_bind_index_buffer(cmd, gpu_ents.extruded_ib, 0, vk::IndexType::UINT32);
                for d in gpu_ents.extruded_draws {
                    if let Some(&(base_v, first_idx, idx_cnt)) = gpu_ents.extruded_mesh_slices.get(d.mesh_id as usize) {
                        if idx_cnt > 0 && d.instance_count > 0 {
                            dev.cmd_draw_indexed(cmd, idx_cnt, d.instance_count, first_idx, base_v, d.first_instance);
                        }
                    }
                }
            }
            if has_dropped {
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_gbuf_dropped);
                dev.cmd_bind_descriptor_sets(
                    cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.dropped_pl, 0,
                    &[self.ubo_set, atlas_ds, gpu_ents.dropped_block_set],
                    &[ubo_off, gpu_ents.dropped_block_inst_off, gpu_ents.dropped_block_uv_off],
                );
                dev.cmd_draw(cmd, 36, gpu_ents.dropped_block_count, 0, 0);
            }
            if sel_line_v.is_some() || debug_line_v.is_some() {
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_gbuf_line);
                dev.cmd_bind_descriptor_sets(
                    cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.raster_pl, 0,
                    &[self.ubo_set, atlas_ds], &[ubo_off],
                );
                for line_opt in [sel_line_v, debug_line_v] {
                    if let Some((vb, vo, vcnt)) = line_opt && vcnt > 0 {
                        dev.cmd_bind_vertex_buffers(cmd, 0, &[vb], &[vo]);
                        dev.cmd_draw(cmd, vcnt, 1, 0, 0);
                    }
                }
            }
            dev.cmd_end_render_pass(cmd);
            ts_end!();

            // Build Hi-Z depth pyramid directly from `depth_opaque` (already in SHADER_READ_ONLY_OPTIMAL!)
            if let Some((hiz, q, ext, _hj)) = hiz_runner {
                hiz.record_build(cmd, q, ext, self.targets.depth_opaque.view, frame_slot);
            }

            // =====================================================================
            // PASS 3: Half-Res Compute Volumetric 3D Clouds & Sun Shafts
            // =====================================================================
            ts_begin!("valk_volumetrics");
            let vol_to_gen = [img_barrier(
                self.targets.vol_ping[cur_idx].image,
                false,
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                vk::ImageLayout::GENERAL,
                vk::AccessFlags::SHADER_READ,
                vk::AccessFlags::SHADER_WRITE,
            )];
            dev.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &vol_to_gen,
            );
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipelines.p_volumetrics);
            dev.cmd_bind_descriptor_sets(
                cmd, vk::PipelineBindPoint::COMPUTE, self.pipelines.vol_pl, 0,
                &[self.ubo_set, self.vol_sets[cur_idx]], &[ubo_off],
            );
            dev.cmd_dispatch(cmd, (hw + 7) / 8, (hh + 7) / 8, 1);
            ts_end!();

            // =====================================================================
            // PASS 4: Full-Res Compute Deferred Lighting + 4-Tap Horizon GTAO
            // =====================================================================
            ts_begin!("valk_lighting");
            let pre_light = [
                img_barrier(
                    self.targets.vol_ping[cur_idx].image,
                    false,
                    vk::ImageLayout::GENERAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::SHADER_WRITE,
                    vk::AccessFlags::SHADER_READ,
                ),
                img_barrier(
                    self.targets.hdr_lit.image,
                    false,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::ImageLayout::GENERAL,
                    vk::AccessFlags::SHADER_READ,
                    vk::AccessFlags::SHADER_WRITE,
                ),
            ];
            dev.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &pre_light,
            );
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipelines.p_lighting);
            dev.cmd_bind_descriptor_sets(
                cmd, vk::PipelineBindPoint::COMPUTE, self.pipelines.lighting_pl, 0,
                &[self.ubo_set, self.lighting_sets[cur_idx]], &[ubo_off],
            );
            dev.cmd_dispatch(cmd, (w + 7) / 8, (h + 7) / 8, 1);
            ts_end!();

            // =====================================================================
            // PASS 5: Crystal Water, Ice, Stained Glass, Translucent Entities & Particles
            // =====================================================================
            let has_pinst_any = gpu_ents.particle_inst_set != vk::DescriptorSet::null()
                && gpu_ents.particle_layers.iter().any(|l| l.3 > 0);
            let has_translucent = (!trans_slab_draws.is_empty() && indirect_loc.is_some())
                || has_cpu_trans
                || has_dyn_box_trans
                || has_pinst_any
                || !weather_draws.is_empty();
            if has_translucent {
            ts_begin!("valk_water_trans");
            let hdr_to_color = [img_barrier(
                self.targets.hdr_lit.image,
                false,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::AccessFlags::SHADER_WRITE,
                vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            )];
            dev.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &hdr_to_color,
            );
            dev.cmd_begin_render_pass(
                cmd,
                &vk::RenderPassBeginInfo::default()
                    .render_pass(self.pipelines.rp_water)
                    .framebuffer(self.targets.fb_water)
                    .render_area(sc_full),
                vk::SubpassContents::INLINE,
            );
            dev.cmd_set_viewport(cmd, 0, &[vp_full]);
            dev.cmd_set_scissor(cmd, 0, &[sc_full]);

            if !trans_slab_draws.is_empty() && let Some((ind_buf, ind_base)) = indirect_loc {
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_water_terrain);
                dev.cmd_bind_descriptor_sets(
                    cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.water_pl, 0,
                    &[self.ubo_set, atlas_ds, self.water_env_sets[cur_idx]], &[ubo_off],
                );
                draw_slabs(
                    dev, cmd, terrain_slabs, trans_slab_draws, ind_buf, ind_base,
                    indirect_cmds, supports_mdi, ind_stride, None,
                );
            }
            if has_cpu_trans {
                let mut bound_additive = None;
                let mut bound_ret: Option<bool> = None;
                for c in lit_entity_cmds {
                    if !c.translucent { continue; }
                    let vi = if c.is_retained { retained_lit_vi } else { lit_entity_vi };
                    let Some(((vb, vo), (ib, io))) = vi else { continue };
                    // Keep the original order when halos, glass and particles interleave.
                    if bound_additive != Some(c.additive) {
                        let pipeline = if c.additive {
                            self.pipelines.p_additive_entity
                        } else {
                            self.pipelines.p_water_entity
                        };
                        dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                        bound_additive = Some(c.additive);
                    }
                    if bound_ret != Some(c.is_retained) {
                        bound_ret = Some(c.is_retained);
                        dev.cmd_bind_vertex_buffers(cmd, 0, &[vb], &[vo]);
                        dev.cmd_bind_index_buffer(cmd, ib, io, vk::IndexType::UINT32);
                    }
                    let ds = cpu_ent_ds
                        .get(&vk::Handle::as_raw(c.tex.view))
                        .copied()
                        .unwrap_or(atlas_cutout_ds);
                    dev.cmd_bind_descriptor_sets(
                        cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.water_pl, 0,
                        &[self.ubo_set, ds, self.water_env_sets[cur_idx]], &[ubo_off],
                    );
                    dev.cmd_draw_indexed(cmd, c.index_range.end - c.index_range.start, 1, c.index_range.start, c.vertex_offset, 0);
                }
            }
            if has_dyn_box_trans {
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_water_box);
                dev.cmd_bind_vertex_buffers(cmd, 0, &[gpu_ents.box_buf], &[gpu_ents.box_base_off]);
                for &(layer, _, first, count) in gpu_ents.translucent_box_runs {
                    if count == 0 { continue; }
                    if let Some(&ds) = box_layer_ds.get(&layer) {
                        dev.cmd_bind_descriptor_sets(
                            cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.water_pl, 0,
                            &[self.ubo_set, ds, self.water_env_sets[cur_idx]], &[ubo_off],
                        );
                        dev.cmd_draw(cmd, 36, count, 0, first);
                    }
                }
            }
            if has_pinst_any {
                let mut bound = false;
                for (i, &(_, _, first_inst, inst_cnt)) in gpu_ents.particle_layers.iter().enumerate() {
                    if inst_cnt == 0 || pinst_ds_list[i] == vk::DescriptorSet::null() {
                        continue;
                    }
                    if !bound {
                        dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_water_particle_inst);
                        bound = true;
                    }
                    dev.cmd_bind_descriptor_sets(
                        cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.particle_inst_pl, 0,
                        &[self.ubo_set, pinst_ds_list[i], gpu_ents.particle_inst_set],
                        &[ubo_off, gpu_ents.particle_glob_off],
                    );
                    dev.cmd_draw(cmd, 6, inst_cnt, 0, first_inst);
                }
            }
            if !weather_draws.is_empty() {
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.p_water_particle);
                for (i, &(_, _, ((vb, vo), (ib, io), idx_cnt))) in weather_draws.iter().enumerate() {
                    if idx_cnt == 0 { continue; }
                    dev.cmd_bind_descriptor_sets(
                        cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.water_pl, 0,
                        &[self.ubo_set, weather_ds_list[i], self.water_env_sets[cur_idx]], &[ubo_off],
                    );
                    dev.cmd_bind_vertex_buffers(cmd, 0, &[vb], &[vo]);
                    dev.cmd_bind_index_buffer(cmd, ib, io, vk::IndexType::UINT32);
                    dev.cmd_draw_indexed(cmd, idx_cnt, 1, 0, 0, 0);
                }
            }
            dev.cmd_end_render_pass(cmd);
            ts_end!();
            } else {
                let hdr_to_ro = [img_barrier(
                    self.targets.hdr_lit.image,
                    false,
                    vk::ImageLayout::GENERAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::SHADER_WRITE,
                    vk::AccessFlags::SHADER_READ,
                )];
                dev.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &hdr_to_ro,
                );
            }

            // =====================================================================
            // PASS 6: 5-Level Firefly-Safe Dual-Kawase Compute Bloom
            // =====================================================================
            if self.config.bloom_enabled {
                ts_begin!("valk_bloom");
                for i in 0..BLOOM_MIPS {
                    let mip = &self.targets.bloom_mips[i];
                    let to_gen = [img_barrier(
                        mip.image, false,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, vk::ImageLayout::GENERAL,
                        vk::AccessFlags::SHADER_READ, vk::AccessFlags::SHADER_WRITE,
                    )];
                    dev.cmd_pipeline_barrier(
                        cmd,
                        vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::PipelineStageFlags::COMPUTE_SHADER,
                        vk::DependencyFlags::empty(), &[], &[], &to_gen,
                    );
                    let pipe = if i == 0 { self.pipelines.p_bloom_prefilter } else { self.pipelines.p_bloom_down };
                    dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipe);
                    dev.cmd_bind_descriptor_sets(
                        cmd, vk::PipelineBindPoint::COMPUTE, self.pipelines.bloom_pl, 0,
                        &[self.bloom_down_sets[i]], &[],
                    );
                    dev.cmd_dispatch(cmd, (mip.width + 7) / 8, (mip.height + 7) / 8, 1);
                    let to_ro = [img_barrier(
                        mip.image, false,
                        vk::ImageLayout::GENERAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        vk::AccessFlags::SHADER_WRITE, vk::AccessFlags::SHADER_READ,
                    )];
                    dev.cmd_pipeline_barrier(
                        cmd,
                        vk::PipelineStageFlags::COMPUTE_SHADER,
                        vk::PipelineStageFlags::COMPUTE_SHADER,
                        vk::DependencyFlags::empty(), &[], &[], &to_ro,
                    );
                }
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipelines.p_bloom_up);
                for i in (0..(BLOOM_MIPS - 1)).rev() {
                    let up = &self.targets.bloom_up[i];
                    let to_gen = [img_barrier(
                        up.image, false,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, vk::ImageLayout::GENERAL,
                        vk::AccessFlags::SHADER_READ, vk::AccessFlags::SHADER_WRITE,
                    )];
                    dev.cmd_pipeline_barrier(
                        cmd,
                        vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::PipelineStageFlags::COMPUTE_SHADER,
                        vk::DependencyFlags::empty(), &[], &[], &to_gen,
                    );
                    dev.cmd_bind_descriptor_sets(
                        cmd, vk::PipelineBindPoint::COMPUTE, self.pipelines.bloom_pl, 0,
                        &[self.bloom_up_sets[i]], &[],
                    );
                    dev.cmd_dispatch(cmd, (up.width + 7) / 8, (up.height + 7) / 8, 1);
                    let to_ro = [img_barrier(
                        up.image, false,
                        vk::ImageLayout::GENERAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        vk::AccessFlags::SHADER_WRITE, vk::AccessFlags::SHADER_READ,
                    )];
                    dev.cmd_pipeline_barrier(
                        cmd,
                        vk::PipelineStageFlags::COMPUTE_SHADER,
                        if i == 0 {
                            vk::PipelineStageFlags::FRAGMENT_SHADER
                        } else {
                            vk::PipelineStageFlags::COMPUTE_SHADER
                        },
                        vk::DependencyFlags::empty(), &[], &[], &to_ro,
                    );
                }
                ts_end!();
            }

            // =====================================================================
            // PASS 7: Variance-Clipped Compute TAA
            // =====================================================================
            let final_ds = if self.config.taa_enabled {
                ts_begin!("valk_taa");
                let dst_taa = self.targets.taa_history[cur_idx].image;
                let to_gen = [img_barrier(
                    dst_taa, false,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, vk::ImageLayout::GENERAL,
                    vk::AccessFlags::SHADER_READ, vk::AccessFlags::SHADER_WRITE,
                )];
                dev.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::DependencyFlags::empty(), &[], &[], &to_gen,
                );
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipelines.p_taa);
                dev.cmd_bind_descriptor_sets(
                    cmd, vk::PipelineBindPoint::COMPUTE, self.pipelines.taa_pl, 0,
                    &[self.ubo_set, self.taa_sets[cur_idx]], &[ubo_off],
                );
                dev.cmd_dispatch(cmd, (w + 7) / 8, (h + 7) / 8, 1);
                let to_ro = [img_barrier(
                    dst_taa, false,
                    vk::ImageLayout::GENERAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::SHADER_WRITE, vk::AccessFlags::SHADER_READ,
                )];
                dev.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::PipelineStageFlags::FRAGMENT_SHADER,
                    vk::DependencyFlags::empty(), &[], &[], &to_ro,
                );
                ts_end!();
                self.temporal.taa_history_valid = true;
                self.final_sets[cur_idx]
            } else {
                self.temporal.taa_history_valid = false;
                self.final_sets[2]
            };

            self.temporal.vol_history_valid = true;

            #[cfg(test)]
            let _ = ts_idx;

            Ok((
                ubo_off,
                final_ds,
                self.pipelines.p_final,
                self.pipelines.final_pl,
                self.ubo_set,
                built.hiz_vp,
            ))
        }
    }
}
