//! High-level frame recording orchestrator (`record_pre_final_passes`) plus
//! post-G-buffer depth copy, Pass 3 (`deferred*`), Pass 4 (translucent G-buffers),
//! Pass 5 (`composite*`), and Pass 6 (`final`) handoff.

use super::record_gbuf::{
    EntityPresence, EntityVi, IndexedMeshVi, PassContext, begin_rp, bind_and_draw_indexed_mesh,
    draw_mdi_slabs, record_gpu_particle_draws, record_line_draws, record_weather_draws,
};
use super::targets::{copy_image_2d, image_barrier, layout_src_sync};
use super::{ShaderFrameState, ShaderGpuEntities, VkShaderPackRuntime};
use crate::shaderpack::{MAX_COLORTEX, ShaderProgramId};
use ash::vk;
use glam::{Mat4, Vec3};
use std::sync::Arc;

impl VkShaderPackRuntime {
    /// ONE batched transition of G-buffer `colortex` -> `SHADER_READ_ONLY_OPTIMAL`,
    /// plus optional `depthtex0 -> depthtex1` copy ONLY when pack samples `depthtex1`
    /// AND translucent water actually draws.
    fn record_post_gbuffer_transitions_and_depth1_copy(
        &mut self,
        dev: &ash::Device,
        cmd: vk::CommandBuffer,
        used_ct: usize,
        read_side: &[u8; MAX_COLORTEX],
        need_depth1_copy: bool,
        need_hiz_compute_read: bool,
    ) {
        let mut post_gbuf_barriers = [vk::ImageMemoryBarrier::default(); MAX_COLORTEX + 1];
        let mut post_gbuf_n = 0usize;
        for c in 0..used_ct {
            let s = read_side[c] as usize;
            let img = &mut self.colortex[c][s];
            if img.layout == vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL {
                post_gbuf_barriers[post_gbuf_n] = image_barrier(
                    img.image,
                    vk::ImageAspectFlags::COLOR,
                    0,
                    1,
                    vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                    vk::AccessFlags::SHADER_READ,
                );
                post_gbuf_n += 1;
                img.layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
            }
        }
        if !need_depth1_copy && self.depthtex[0].layout != vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
        {
            post_gbuf_barriers[post_gbuf_n] = image_barrier(
                self.depthtex[0].image,
                vk::ImageAspectFlags::DEPTH,
                0,
                1,
                self.depthtex[0].layout,
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
                vk::AccessFlags::SHADER_READ,
            );
            post_gbuf_n += 1;
            self.depthtex[0].layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        }
        let mut shader_read_dst = if self.pack.config.stage_group_uses_vs_tex[2]
            || self.pack.config.stage_group_uses_vs_tex[3]
            || self.pack.config.stage_group_uses_vs_tex[4]
        {
            vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::VERTEX_SHADER
        } else {
            vk::PipelineStageFlags::FRAGMENT_SHADER
        };
        if need_hiz_compute_read {
            shader_read_dst |= vk::PipelineStageFlags::COMPUTE_SHADER;
        }
        if post_gbuf_n > 0 {
            unsafe {
                dev.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                        | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                    shader_read_dst,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &post_gbuf_barriers[..post_gbuf_n],
                );
            }
        }
        if need_depth1_copy {
            let (sa0, ss0) = layout_src_sync(self.depthtex[0].layout);
            let (sa1, ss1) = layout_src_sync(self.depthtex[1].layout);
            let pre_cp = [
                image_barrier(
                    self.depthtex[0].image,
                    vk::ImageAspectFlags::DEPTH,
                    0,
                    1,
                    self.depthtex[0].layout,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    sa0,
                    vk::AccessFlags::TRANSFER_READ,
                ),
                image_barrier(
                    self.depthtex[1].image,
                    vk::ImageAspectFlags::DEPTH,
                    0,
                    1,
                    vk::ImageLayout::UNDEFINED,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    sa1,
                    vk::AccessFlags::TRANSFER_WRITE,
                ),
            ];
            unsafe {
                dev.cmd_pipeline_barrier(
                    cmd,
                    ss0 | ss1,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &pre_cp,
                );
            }
            self.depthtex[0].layout = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
            self.depthtex[1].layout = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
            copy_image_2d(dev, cmd, &self.depthtex[0], &self.depthtex[1]);
            let post_cp = [
                image_barrier(
                    self.depthtex[0].image,
                    vk::ImageAspectFlags::DEPTH,
                    0,
                    1,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::TRANSFER_READ,
                    vk::AccessFlags::SHADER_READ,
                ),
                image_barrier(
                    self.depthtex[1].image,
                    vk::ImageAspectFlags::DEPTH,
                    0,
                    1,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::AccessFlags::SHADER_READ,
                ),
            ];
            unsafe {
                dev.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    shader_read_dst,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &post_cp,
                );
            }
            self.depthtex[0].layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
            self.depthtex[1].layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        }
    }

    /// PASS 4: Translucent Gbuffers (`gbuffers_clouds`, `gbuffers_water`,
    /// `gbuffers_weather` particles/rain/snow/cracks, `gbuffers_basic` wireframes).
    #[allow(clippy::too_many_arguments)]
    fn record_translucent_pass4(
        &mut self,
        dev: &ash::Device,
        ctx: &PassContext<'_>,
        read_side: &[u8; MAX_COLORTEX],
        cur_mask: u16,
        p4_clouds: bool,
        p4_water: bool,
        p4_weather: bool,
        p4_lines: bool,
    ) -> Result<(), String> {
        let mut pass4_touched_ct_mask = 0u16;

        if self.pass4_unified_rp != vk::RenderPass::null() {
            let p4_len = self.pass4_unified_dbs.len().min(8);
            let mut p4_dbs_arr = [0u8; 8];
            p4_dbs_arr[..p4_len].copy_from_slice(&self.pass4_unified_dbs[..p4_len]);
            let p4_dbs = &p4_dbs_arr[..p4_len];
            // `pass4_unified_rp` bakes `initial_layout = SHADER_READ_ONLY_OPTIMAL` and
            // `final_layout = SHADER_READ_ONLY_OPTIMAL` with full subpass dependencies,
            // eliminating BOTH `pre4` AND `post4` explicit barriers in steady state!
            if self.depthtex[0].layout != vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL {
                self.depthtex[0].transition(dev, ctx.cmd, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
            }
            for &c in p4_dbs {
                pass4_touched_ct_mask |= 1u16 << c;
                let s = read_side[c as usize] as usize;
                if self.colortex[c as usize][s].layout != vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
                {
                    self.colortex[c as usize][s].transition(
                        dev,
                        ctx.cmd,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    );
                }
            }
            let fb = if self.hot_pass4_fb.1 != vk::Framebuffer::null()
                && self.hot_pass4_fb.0 == cur_mask
            {
                self.hot_pass4_fb.1
            } else if let Some(&cached) = self.pass4_fb_cache.get(&cur_mask) {
                self.hot_pass4_fb = (cur_mask, cached);
                cached
            } else {
                let mut views: Vec<vk::ImageView> = Vec::with_capacity(p4_dbs.len() + 1);
                for &c in p4_dbs {
                    let s = ((cur_mask >> c) & 1) as usize;
                    views.push(self.colortex[c as usize][s].fb_view);
                }
                views.push(self.depthtex[0].fb_view);
                let created = unsafe {
                    dev.create_framebuffer(
                        &vk::FramebufferCreateInfo::default()
                            .render_pass(self.pass4_unified_rp)
                            .attachments(&views)
                            .width(self.width)
                            .height(self.height)
                            .layers(1),
                        None,
                    )
                    .map_err(|e| format!("shaderpack unified pass4 fb: {e:?}"))?
                };
                self.pass4_fb_cache.insert(cur_mask, created);
                self.hot_pass4_fb = (cur_mask, created);
                created
            };
            let p4_mask: u32 = (1 << 17) | u32::from(pass4_touched_ct_mask);
            let clouds_ds = if p4_clouds {
                Some(self.get_or_alloc_tex_set(
                    ctx.frame_slot,
                    ctx.clouds_view,
                    ctx.lightmap_view,
                    read_side,
                    cur_mask,
                    p4_mask,
                    1,
                )?)
            } else {
                None
            };
            let atlas_p4_ds = if p4_water || p4_lines {
                Some(self.get_or_alloc_tex_set(
                    ctx.frame_slot,
                    ctx.atlas_view,
                    ctx.lightmap_view,
                    read_side,
                    cur_mask,
                    p4_mask,
                    1,
                )?)
            } else {
                None
            };
            let mut weather_sets = std::mem::take(&mut self.scratch_weather_sets);
            weather_sets.clear();
            let mut gpu_p_sets = [vk::DescriptorSet::null(); 5];
            let has_gpu_p = ctx.gpu_ents.particle_inst_set != vk::DescriptorSet::null()
                && ctx.gpu_ents.particle_layers.iter().any(|l| l.3 > 0);
            if p4_weather {
                for &(tex_view, lm_view, _) in ctx.weather_draws {
                    weather_sets.push(self.get_or_alloc_tex_set(
                        ctx.frame_slot,
                        tex_view,
                        lm_view,
                        read_side,
                        cur_mask,
                        p4_mask,
                        1,
                    )?);
                }
                if has_gpu_p {
                    for (i, &(tex_view, lm_view, _, cnt)) in
                        ctx.gpu_ents.particle_layers.iter().enumerate()
                    {
                        if cnt > 0 {
                            gpu_p_sets[i] = self.get_or_alloc_tex_set(
                                ctx.frame_slot,
                                tex_view,
                                lm_view,
                                read_side,
                                cur_mask,
                                p4_mask,
                                1,
                            )?;
                        }
                    }
                }
            }
            unsafe {
                begin_rp(dev, ctx.cmd, self.pass4_unified_rp, fb, ctx.vp_pos, ctx.sc_screen, &[]);
                if let (Some((vb, vo, ib, io, cnt)), Some(ds)) = (ctx.cloud_vi, clouds_ds)
                    && let Some(p) = self.program(ShaderProgramId::GbuffersClouds)
                {
                    dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, p.pipeline);
                    bind_and_draw_indexed_mesh(
                        dev,
                        ctx.cmd,
                        self.pipeline_layout,
                        ctx.ubo_set,
                        ds,
                        ctx.ubo_world_off,
                        ((vb, vo), (ib, io), cnt),
                    );
                }
                if p4_water
                    && let (Some((ind_buf, ind_base)), Some(ds)) = (ctx.indirect_loc, atlas_p4_ds)
                    && let Some(p) = self.program(ShaderProgramId::GbuffersWater)
                {
                    dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, p.pipeline);
                    dev.cmd_bind_descriptor_sets(
                        ctx.cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline_layout,
                        0,
                        &[ctx.ubo_set, ds],
                        &[ctx.ubo_world_off],
                    );
                    draw_mdi_slabs(
                        dev,
                        ctx.cmd,
                        ctx.terrain_slabs,
                        ctx.trans_slab_draws,
                        ind_buf,
                        ind_base,
                        ctx.indirect_cmds,
                        ctx.supports_mdi,
                        ctx.ind_stride,
                    );
                }
                if p4_weather
                    && let Some(p) = self.program(ShaderProgramId::GbuffersWeather)
                {
                    if has_gpu_p && p.particle_pipeline != vk::Pipeline::null() {
                        record_gpu_particle_draws(
                            dev,
                            ctx,
                            self.particle_pl,
                            p.particle_pipeline,
                            &gpu_p_sets,
                        );
                    }
                    if !ctx.weather_draws.is_empty() {
                        record_weather_draws(dev, ctx, self.pipeline_layout, p.pipeline, &weather_sets);
                    }
                }
                if p4_lines
                    && let Some(ds) = atlas_p4_ds
                    && let Some(p) = self.program(ShaderProgramId::GbuffersBasic)
                {
                    record_line_draws(dev, ctx, self.pipeline_layout, p.extra_pipeline, ds);
                }
                dev.cmd_end_render_pass(ctx.cmd);
            }
            self.scratch_weather_sets = weather_sets;
        } else {
            self.depthtex[0].transition(
                dev,
                ctx.cmd,
                vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
            );
            let transition_p4_dbs = |rt: &mut Self, dbs: &[u8], touched: &mut u16| {
                for &c in dbs {
                    *touched |= 1u16 << c;
                    let s = read_side[c as usize] as usize;
                    rt.colortex[c as usize][s].transition(
                        dev,
                        ctx.cmd,
                        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                    );
                }
            };

            if p4_clouds
                && let Some((vb, vo, ib, io, cnt)) = ctx.cloud_vi
                && cnt > 0
                && self.has_program(ShaderProgramId::GbuffersClouds)
            {
                let fb = self.get_or_create_fb(ShaderProgramId::GbuffersClouds, cur_mask, true)?;
                let (rp, pipe, dbs) = {
                    let p = self.program(ShaderProgramId::GbuffersClouds).unwrap();
                    (p.render_pass, p.pipeline, p.draw_buffers.clone())
                };
                transition_p4_dbs(self, &dbs, &mut pass4_touched_ct_mask);
                let ds = self.get_or_alloc_tex_set(
                    ctx.frame_slot,
                    ctx.clouds_view,
                    ctx.lightmap_view,
                    read_side,
                    cur_mask,
                    (1 << 17) | u32::from(pass4_touched_ct_mask),
                    1,
                )?;
                unsafe {
                    begin_rp(dev, ctx.cmd, rp, fb, ctx.vp_pos, ctx.sc_screen, &[]);
                    dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
                    bind_and_draw_indexed_mesh(
                        dev,
                        ctx.cmd,
                        self.pipeline_layout,
                        ctx.ubo_set,
                        ds,
                        ctx.ubo_world_off,
                        ((vb, vo), (ib, io), cnt),
                    );
                    dev.cmd_end_render_pass(ctx.cmd);
                }
            }

            if !ctx.trans_slab_draws.is_empty()
                && let Some((ind_buf, ind_base)) = ctx.indirect_loc
                && self.has_program(ShaderProgramId::GbuffersWater)
            {
                let fb = self.get_or_create_fb(ShaderProgramId::GbuffersWater, cur_mask, true)?;
                let (rp, pipe, dbs) = {
                    let p = self.program(ShaderProgramId::GbuffersWater).unwrap();
                    (p.render_pass, p.pipeline, p.draw_buffers.clone())
                };
                transition_p4_dbs(self, &dbs, &mut pass4_touched_ct_mask);
                let ds = self.get_or_alloc_tex_set(
                    ctx.frame_slot,
                    ctx.atlas_view,
                    ctx.lightmap_view,
                    read_side,
                    cur_mask,
                    (1 << 17) | u32::from(pass4_touched_ct_mask),
                    1,
                )?;
                unsafe {
                    begin_rp(dev, ctx.cmd, rp, fb, ctx.vp_pos, ctx.sc_screen, &[]);
                    dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
                    dev.cmd_bind_descriptor_sets(
                        ctx.cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline_layout,
                        0,
                        &[ctx.ubo_set, ds],
                        &[ctx.ubo_world_off],
                    );
                    draw_mdi_slabs(
                        dev,
                        ctx.cmd,
                        ctx.terrain_slabs,
                        ctx.trans_slab_draws,
                        ind_buf,
                        ind_base,
                        ctx.indirect_cmds,
                        ctx.supports_mdi,
                        ctx.ind_stride,
                    );
                    dev.cmd_end_render_pass(ctx.cmd);
                }
            }

            let has_gpu_p_fb = ctx.gpu_ents.particle_inst_set != vk::DescriptorSet::null()
                && ctx.gpu_ents.particle_layers.iter().any(|l| l.3 > 0);
            if (!ctx.weather_draws.is_empty() || has_gpu_p_fb)
                && self.has_program(ShaderProgramId::GbuffersWeather)
            {
                let fb = self.get_or_create_fb(ShaderProgramId::GbuffersWeather, cur_mask, true)?;
                let (rp, pipe, p_pipe, dbs) = {
                    let p = self.program(ShaderProgramId::GbuffersWeather).unwrap();
                    (p.render_pass, p.pipeline, p.particle_pipeline, p.draw_buffers.clone())
                };
                transition_p4_dbs(self, &dbs, &mut pass4_touched_ct_mask);
                let wmask: u32 = (1 << 17) | u32::from(pass4_touched_ct_mask);
                let mut draw_sets = std::mem::take(&mut self.scratch_weather_sets);
                draw_sets.clear();
                for &(tex_view, lm_view, _) in ctx.weather_draws {
                    draw_sets.push(self.get_or_alloc_tex_set(
                        ctx.frame_slot,
                        tex_view,
                        lm_view,
                        read_side,
                        cur_mask,
                        wmask,
                        1,
                    )?);
                }
                let mut gpu_p_sets = [vk::DescriptorSet::null(); 5];
                if has_gpu_p_fb && p_pipe != vk::Pipeline::null() {
                    for (i, &(tex_view, lm_view, _, cnt)) in
                        ctx.gpu_ents.particle_layers.iter().enumerate()
                    {
                        if cnt > 0 {
                            gpu_p_sets[i] = self.get_or_alloc_tex_set(
                                ctx.frame_slot,
                                tex_view,
                                lm_view,
                                read_side,
                                cur_mask,
                                wmask,
                                1,
                            )?;
                        }
                    }
                }
                unsafe {
                    begin_rp(dev, ctx.cmd, rp, fb, ctx.vp_pos, ctx.sc_screen, &[]);
                    if has_gpu_p_fb && p_pipe != vk::Pipeline::null() {
                        record_gpu_particle_draws(dev, ctx, self.particle_pl, p_pipe, &gpu_p_sets);
                    }
                    if !ctx.weather_draws.is_empty() {
                        record_weather_draws(dev, ctx, self.pipeline_layout, pipe, &draw_sets);
                    }
                    dev.cmd_end_render_pass(ctx.cmd);
                }
                self.scratch_weather_sets = draw_sets;
            }

            if (ctx.sel_line_v.is_some() || ctx.debug_line_v.is_some())
                && self
                    .program(ShaderProgramId::GbuffersBasic)
                    .is_some_and(|p| p.extra_pipeline != vk::Pipeline::null())
            {
                let fb = self.get_or_create_fb(ShaderProgramId::GbuffersBasic, cur_mask, true)?;
                let (rp, line_pipe, dbs) = {
                    let p = self.program(ShaderProgramId::GbuffersBasic).unwrap();
                    (p.render_pass, p.extra_pipeline, p.draw_buffers.clone())
                };
                transition_p4_dbs(self, &dbs, &mut pass4_touched_ct_mask);
                let line_ds = self.get_or_alloc_tex_set(
                    ctx.frame_slot,
                    ctx.atlas_view,
                    ctx.lightmap_view,
                    read_side,
                    cur_mask,
                    (1 << 17) | u32::from(pass4_touched_ct_mask),
                    1,
                )?;
                unsafe {
                    begin_rp(dev, ctx.cmd, rp, fb, ctx.vp_pos, ctx.sc_screen, &[]);
                    record_line_draws(dev, ctx, self.pipeline_layout, line_pipe, line_ds);
                    dev.cmd_end_render_pass(ctx.cmd);
                }
            }
        }

        // ONE batched transition of all PASS 4 color targets + depthtex0 -> SHADER_READ_ONLY!
        let mut post4 = [vk::ImageMemoryBarrier::default(); MAX_COLORTEX + 1];
        let mut post4_n = 0usize;
        for c in 0..MAX_COLORTEX {
            if ((pass4_touched_ct_mask >> c) & 1) != 0 {
                let s = read_side[c] as usize;
                let img = &mut self.colortex[c][s];
                if img.layout == vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL {
                    post4[post4_n] = image_barrier(
                        img.image,
                        vk::ImageAspectFlags::COLOR,
                        0,
                        1,
                        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                        vk::AccessFlags::SHADER_READ,
                    );
                    post4_n += 1;
                    img.layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
                }
            }
        }
        if self.depthtex[0].layout != vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL {
            post4[post4_n] = image_barrier(
                self.depthtex[0].image,
                vk::ImageAspectFlags::DEPTH,
                0,
                1,
                self.depthtex[0].layout,
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
                vk::AccessFlags::SHADER_READ,
            );
            post4_n += 1;
            self.depthtex[0].layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        }
        if post4_n > 0 {
            let shader_read_dst = if self.pack.config.stage_group_uses_vs_tex[3]
                || self.pack.config.stage_group_uses_vs_tex[4]
            {
                vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::VERTEX_SHADER
            } else {
                vk::PipelineStageFlags::FRAGMENT_SHADER
            };
            unsafe {
                dev.cmd_pipeline_barrier(
                    ctx.cmd,
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                        | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                    shader_read_dst,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &post4[..post4_n],
                );
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn run_fullscreen_ping_pong_pass(
        &mut self,
        dev: &ash::Device,
        ctx: &PassContext<'_>,
        stage: ShaderProgramId,
        read_side: &mut [u8; MAX_COLORTEX],
        read_mask: &mut u16,
        extra_mask_bits: u32,
        #[cfg(test)] sub_prof: Option<(vk::QueryPool, &mut u32, u32)>,
    ) -> Result<(), String> {
        let sidx = stage.index();
        let Some(prog) = self.programs[sidx].as_ref() else {
            return Ok(());
        };
        let rp = prog.render_pass;
        let pipe = prog.pipeline;
        let dbs_len = prog.draw_buffers.len().min(8);
        let mut dbs_arr = [0u8; 8];
        dbs_arr[..dbs_len].copy_from_slice(&prog.draw_buffers[..dbs_len]);
        let dbs = &dbs_arr[..dbs_len];

        // Exact OptiFine/Iris per-program mipmap generation: generate mipmaps ONLY right BEFORE
        // the consuming stage that requested `colortexNMipmapEnabled = true`!
        #[cfg(test)]
        let mut sub_prof = sub_prof;
        let pre_mip_mask = self.generate_mips_before_lut[sidx];
        if pre_mip_mask != 0 {
            #[cfg(test)]
            let mip_q = if let Some((pool, next_q, q_end)) = sub_prof.as_mut()
                && **next_q + 2 <= *q_end
            {
                let q = **next_q;
                **next_q += 2;
                self.last_subpass_labels.push(format!("mip({})", stage.file_stem()));
                unsafe {
                    dev.cmd_write_timestamp(ctx.cmd, vk::PipelineStageFlags::BOTTOM_OF_PIPE, *pool, q);
                }
                Some((*pool, q + 1))
            } else {
                None
            };
            let sg_idx = (stage.custom_texture_stage_group() as usize).min(4);
            let mip_dst = if self.pack.config.stage_group_uses_vs_tex[sg_idx] {
                vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::VERTEX_SHADER
            } else {
                vk::PipelineStageFlags::FRAGMENT_SHADER
            };
            super::targets::generate_mipmaps_batch(
                &mut self.colortex,
                read_side,
                pre_mip_mask,
                dev,
                ctx.cmd,
                mip_dst,
            );
            #[cfg(test)]
            if let Some((pool, q_end_idx)) = mip_q {
                unsafe {
                    dev.cmd_write_timestamp(ctx.cmd, vk::PipelineStageFlags::BOTTOM_OF_PIPE, pool, q_end_idx);
                }
            }
        }

        // Write to the OPPOSITE side (`1 - read_side[c]`) of every buffer in `dbs` so shader reads
        // and writes NEVER alias the same VkImage!
        let mut write_mask = 0u16;
        for &c in dbs {
            let ws = 1 - (read_side[c as usize] & 1);
            write_mask |= u16::from(ws) << c;
        }
        let fb = self.get_or_create_fb(stage, write_mask, false)?;
        let ds = self.get_or_alloc_tex_set(
            ctx.frame_slot,
            ctx.atlas_view,
            ctx.lightmap_view,
            read_side,
            *read_mask,
            extra_mask_bits,
            stage.custom_texture_stage_group(),
        )?;

        // Honor custom `size.buffer.colortexN` / `scale.colortexN` AND per-program `scale.<pass>`.
        // Any attachment larger than the effective render area (`prog_scale` or mixed-scale MRTs
        // like Complementary `composite` `[colortex7(1.0), colortex1(0.5)]`) uses `LOAD_OP_LOAD` +
        // `initialLayout = SHADER_READ_ONLY_OPTIMAL` so pixels outside the subrect stay preserved.
        let prog_scale = self.program_scale_lut[sidx];
        let (pass_vp, pass_sc) = {
            let mut fb_w = self.width;
            let mut fb_h = self.height;
            for (i, &c) in dbs.iter().enumerate() {
                let ws = ((write_mask >> c) & 1) as usize;
                let img = &self.colortex[c as usize][ws];
                if i == 0 {
                    fb_w = img.width;
                    fb_h = img.height;
                } else {
                    fb_w = fb_w.min(img.width);
                    fb_h = fb_h.min(img.height);
                }
            }
            let (vw, vh) = if let Some((psx, psy)) = prog_scale {
                (
                    ((fb_w as f32) * psx).ceil().clamp(1.0, fb_w as f32) as u32,
                    ((fb_h as f32) * psy).ceil().clamp(1.0, fb_h as f32) as u32,
                )
            } else {
                (fb_w, fb_h)
            };
            for &c in dbs {
                let ws = ((write_mask >> c) & 1) as usize;
                let img = &mut self.colortex[c as usize][ws];
                if (prog_scale.is_some() || img.width != vw || img.height != vh)
                    && img.layout != vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
                {
                    img.transition(dev, ctx.cmd, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
                }
            }
            if vw != self.width || vh != self.height {
                (
                    vk::Viewport {
                        x: 0.0,
                        y: 0.0,
                        width: vw as f32,
                        height: vh as f32,
                        min_depth: 0.0,
                        max_depth: 1.0,
                    },
                    vk::Rect2D {
                        offset: vk::Offset2D { x: 0, y: 0 },
                        extent: vk::Extent2D {
                            width: vw,
                            height: vh,
                        },
                    },
                )
            } else {
                (ctx.vp_pos, ctx.sc_screen)
            }
        };

        #[cfg(test)]
        let pass_q = if let Some((pool, next_q, q_end)) = sub_prof.as_mut()
            && **next_q + 2 <= *q_end
        {
            let q = **next_q;
            **next_q += 2;
            self.last_subpass_labels.push(format!(
                "{}({}x{})",
                stage.file_stem(),
                pass_sc.extent.width,
                pass_sc.extent.height
            ));
            unsafe {
                dev.cmd_write_timestamp(ctx.cmd, vk::PipelineStageFlags::BOTTOM_OF_PIPE, *pool, q);
            }
            Some((*pool, q + 1))
        } else {
            None
        };
        unsafe {
            begin_rp(dev, ctx.cmd, rp, fb, pass_vp, pass_sc, &[]);
            dev.cmd_bind_pipeline(ctx.cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
            dev.cmd_bind_descriptor_sets(
                ctx.cmd,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline_layout,
                0,
                &[ctx.ubo_set, ds],
                &[ctx.ubo_fs_off],
            );
            dev.cmd_draw(ctx.cmd, 3, 1, 0, 0);
            dev.cmd_end_render_pass(ctx.cmd);
        }
        #[cfg(test)]
        if let Some((pool, q_end_idx)) = pass_q {
            unsafe {
                dev.cmd_write_timestamp(ctx.cmd, vk::PipelineStageFlags::BOTTOM_OF_PIPE, pool, q_end_idx);
            }
        }
        for &c in dbs {
            let ws = ((write_mask >> c) & 1) as usize;
            let img = &mut self.colortex[c as usize][ws];
            img.layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
            read_side[c as usize] = ws as u8;
            *read_mask = (*read_mask & !(1u16 << c)) | ((ws as u16) << c);
        }
        Ok(())
    }

    /// Records the entire OptiFine / Iris pre-final pipeline (`shadow`, `gbuffers_*`, `deferred*`,
    /// `gbuffers_water`, `composite*`) into `cmd`, leaving `colortex0..7`, `depthtex0..2`, and
    /// `shadowtex0..1` ready in `SHADER_READ_ONLY_OPTIMAL` for the swapchain `final` pass!
    ///
    /// Returns `(final_ubo_offset, final_tex_descriptor_set, final_pipeline, pipeline_layout, ubo_set)`
    /// so `VkFastRenderer` can draw `final` + all crisp 1:1 vanilla HUD/UI inside the swapchain pass!
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_pre_final_passes(
        &mut self,
        cmd: vk::CommandBuffer,
        frame_slot: usize,
        shader_state: &ShaderFrameState,
        min_section_y: i32,
        atlas_view: vk::ImageView,
        atlas_cutout_view: vk::ImageView,
        lightmap_view: vk::ImageView,
        sun_view: vk::ImageView,
        moon_view: vk::ImageView,
        clouds_view: vk::ImageView,
        terrain_slabs: &[crate::vk_fast::VkTerrainSlabRef],
        indirect_loc: Option<(vk::Buffer, u64)>,
        indirect_cmds: &[crate::DrawIndexedIndirectArgs],
        hiz_compact: Option<(vk::Buffer, u64, vk::Buffer, u64, u64, u64)>,
        mut hiz_runner: Option<(
            &mut crate::hiz::HizGpuState,
            vk::Queue,
            vk::Extent2D,
            &crate::hiz::HizFrameJob,
        )>,
        solid_slab_draws: &[(usize, u64, u32)],
        cutout_slab_draws: &[(usize, u64, u32)],
        trans_slab_draws: &[(usize, u64, u32)],
        shadow_indirect_loc: Option<(vk::Buffer, u64)>,
        shadow_indirect_cmds: &[crate::DrawIndexedIndirectArgs],
        shadow_solid_slab_draws: &[(usize, u64, u32)],
        shadow_cutout_slab_draws: &[(usize, u64, u32)],
        supports_mdi: bool,
        sky_backdrop_vi: Option<IndexedMeshVi>,
        sun_vi: Option<IndexedMeshVi>,
        moon_vi: Option<IndexedMeshVi>,
        lit_entity_vi: Option<EntityVi>,
        retained_lit_vi: Option<EntityVi>,
        lit_entity_cmds: &[crate::vk_fast::VkLitDrawCmd],
        gpu_ents: ShaderGpuEntities<'_>,
        cloud_vi: Option<(vk::Buffer, u64, vk::Buffer, u64, u32)>,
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
    >
    {
        let dev = Arc::clone(&self.device);
        let sun_vi = if self.pack.config.render_sun { sun_vi } else { None };
        let moon_vi = if self.pack.config.render_moon { moon_vi } else { None };
        if self.tex_pools_used[frame_slot] {
            unsafe {
                dev.reset_descriptor_pool(
                    self.tex_pools[frame_slot],
                    vk::DescriptorPoolResetFlags::empty(),
                )
                .map_err(|e| format!("shaderpack reset_descriptor_pool: {e:?}"))?;
            }
            self.tex_pools_used[frame_slot] = false;
        }

        let (mut ubo, shadow_mv, shadow_proj) =
            self.build_frame_uniforms(shader_state, min_section_y);
        // Compute exact Hi-Z reprojection matrix matching positive-height `vp_pos` + Vulkan [0,1] Z:
        // negate row 1 (`v = 0.5 - (-ndc_y)*0.5 = 0.5 + ndc_y*0.5`) and map row 2 `[-w,+w] -> [0,+w]`.
        let mut sp_hiz_vp = ubo.gl_model_view_projection_matrix;
        for col in &mut sp_hiz_vp {
            col[1] = -col[1];
            col[2] = 0.5 * col[2] + 0.5 * col[3];
        }
        let ubo_world_off = self.write_ubo_slot(frame_slot, 0, &ubo);
        let any_hurt_box = gpu_ents.opaque_box_runs.iter().any(|r| r.1)
            || gpu_ents.translucent_box_runs.iter().any(|r| r.1);
        let ubo_hurt_off = if any_hurt_box {
            ubo.entity_color = [1.0, 0.0, 0.0, 0.3];
            let off = self.write_ubo_slot(frame_slot, 3, &ubo);
            ubo.entity_color = [0.0, 0.0, 0.0, 0.0];
            off
        } else {
            ubo_world_off
        };

        let cam_pos = Vec3::from(shader_state.camera_pos);
        let shadow_world_mv = shadow_mv * Mat4::from_translation(-cam_pos);
        let shadow_world_mvp = shadow_proj * shadow_world_mv;
        ubo.gl_model_view_matrix = shadow_world_mv.to_cols_array_2d();
        ubo.gl_projection_matrix = shadow_proj.to_cols_array_2d();
        ubo.gl_model_view_projection_matrix = shadow_world_mvp.to_cols_array_2d();
        let ubo_shadow_off = self.write_ubo_slot(frame_slot, 1, &ubo);

        let id_mat = Mat4::IDENTITY.to_cols_array_2d();
        ubo.gl_model_view_matrix = id_mat;
        ubo.gl_projection_matrix = id_mat;
        ubo.gl_model_view_projection_matrix = id_mat;
        ubo.stage_ints[2] = 0;
        let ubo_fs_off = self.write_ubo_slot(frame_slot, 2, &ubo);

        self.init_targets_if_needed(&dev, cmd);

        let ctx = PassContext {
            cmd,
            frame_slot,
            sky_color: shader_state.sky_color,
            atlas_view,
            atlas_cutout_view,
            lightmap_view,
            sun_view,
            moon_view,
            clouds_view,
            terrain_slabs,
            indirect_loc,
            indirect_cmds,
            hiz_compact,
            solid_slab_draws,
            cutout_slab_draws,
            trans_slab_draws,
            shadow_indirect_loc,
            shadow_indirect_cmds,
            shadow_solid_slab_draws,
            shadow_cutout_slab_draws,
            supports_mdi,
            ind_stride: std::mem::size_of::<crate::DrawIndexedIndirectArgs>() as u32,
            sky_backdrop_vi,
            sun_vi,
            moon_vi,
            lit_entity_vi,
            retained_lit_vi,
            lit_entity_cmds,
            gpu_ents,
            cloud_vi,
            weather_draws,
            sel_line_v,
            debug_line_v,
            ubo_set: self.ubo_sets[frame_slot],
            ubo_world_off,
            ubo_shadow_off,
            ubo_fs_off,
            ubo_hurt_off,
            vp_pos: vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: self.width as f32,
                height: self.height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            },
            sc_screen: vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: vk::Extent2D {
                    width: self.width,
                    height: self.height,
                },
            },
        };

        // Preserve cross-frame ping-pong side for persistent (`colortexNClear = false`) targets
        let mut read_side = [0u8; MAX_COLORTEX];
        let mut read_mask = 0u16;
        for c in 0..MAX_COLORTEX {
            if !self.pack.config.colortex_clear[c] {
                let s = self.persistent_read_side[c] & 1;
                read_side[c] = s;
                read_mask |= u16::from(s) << c;
            }
        }
        let uses_depthtex1 = self.pack.config.uses_depthtex1;
        let gbuf_ct_mask = self.pack.config.gbuffers_colortex_mask;

        // PASS 1: Optional GPU Hi-Z Occlusion Cull + Shadow Map
        #[cfg(test)]
        if let Some((pool, qbase)) = gpu_prof {
            unsafe {
                dev.cmd_write_timestamp(cmd, vk::PipelineStageFlags::TOP_OF_PIPE, pool, qbase);
            }
        }
        if let Some((ref mut hiz, _, hiz_ext, hj)) = hiz_runner {
            unsafe {
                hiz.record_cull(cmd, hiz_ext, hj);
            }
        }
        self.record_shadow_pass(&dev, &ctx, &read_side, read_mask)?;
        #[cfg(test)]
        if let Some((pool, qbase)) = gpu_prof {
            unsafe {
                dev.cmd_write_timestamp(
                    cmd,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    pool,
                    qbase + 1,
                );
            }
        }

        // PASS 2: Hardware DCC/HiZ Fast-Clear & Opaque G-Buffers
        let used_ct = self.pack.config.colortex_used_count.clamp(1, MAX_COLORTEX);
        let all_gbuf_cleared = (0..used_ct)
            .filter(|&c| ((gbuf_ct_mask >> c) & 1) != 0)
            .all(|c| self.pack.config.colortex_clear[c]);
        let skybasic_will_draw = sky_backdrop_vi.is_some_and(|(_, _, cnt)| cnt > 0)
            && self.has_program(ShaderProgramId::GbuffersSkybasic);
        let skytex_will_draw = (sun_vi.is_some() || moon_vi.is_some())
            && self.has_program(ShaderProgramId::GbuffersSkytextured);
        let terrain_will_draw = (!solid_slab_draws.is_empty() || !cutout_slab_draws.is_empty())
            && indirect_loc.is_some()
            && self.has_program(ShaderProgramId::GbuffersTerrain);

        let stage_covers_gbuf_mask = |stage: ShaderProgramId| -> bool {
            let Some(p) = self.program(stage) else {
                return false;
            };
            if p.clear_render_pass == vk::RenderPass::null() {
                return false;
            }
            let mut m = 0u16;
            for &b in &p.draw_buffers {
                if (b as usize) < MAX_COLORTEX {
                    m |= 1u16 << b;
                }
            }
            (m & gbuf_ct_mask) == gbuf_ct_mask
        };
        let fast_clear_stage: Option<ShaderProgramId> = if all_gbuf_cleared {
            if skybasic_will_draw && stage_covers_gbuf_mask(ShaderProgramId::GbuffersSkybasic) {
                Some(ShaderProgramId::GbuffersSkybasic)
            } else if !skybasic_will_draw
                && !skytex_will_draw
                && terrain_will_draw
                && stage_covers_gbuf_mask(ShaderProgramId::GbuffersTerrain)
            {
                Some(ShaderProgramId::GbuffersTerrain)
            } else {
                None
            }
        } else {
            None
        };

        let use_unified_gbuf = self.gbuf_unified_clear_rp != vk::RenderPass::null();
        if !use_unified_gbuf && fast_clear_stage.is_none() {
            self.record_opaque_gbuffer_fallback_clear(&dev, &ctx, used_ct, gbuf_ct_mask, &read_side);
        }

        let write_mask_0 = read_mask;
        let gbuf_tex_mask: u32 = u32::from(gbuf_ct_mask) | (1 << 17);
        let ents = EntityPresence::detect(&ctx);

        if use_unified_gbuf {
            self.record_unified_opaque_gbuffer(
                &dev,
                &ctx,
                &read_side,
                write_mask_0,
                gbuf_tex_mask,
                skybasic_will_draw,
                skytex_will_draw,
                terrain_will_draw,
                ents,
            )?;
        } else {
            self.record_fallback_opaque_gbuffer(
                &dev,
                &ctx,
                used_ct,
                gbuf_ct_mask,
                &read_side,
                write_mask_0,
                gbuf_tex_mask,
                fast_clear_stage,
                ents,
            )?;
        }
        #[cfg(test)]
        if let Some((pool, qbase)) = gpu_prof {
            unsafe {
                dev.cmd_write_timestamp(
                    cmd,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    pool,
                    qbase + 2,
                );
            }
        }

        // Compute PASS 4 presence early so we can skip the `depthtex0 -> depthtex1` copy
        // completely on frames with no translucent water/glass draws (`depthtex0 === depthtex1`!)
        let p4_clouds = self.pack.config.render_clouds
            && cloud_vi.is_some_and(|(_, _, _, _, cnt)| cnt > 0)
            && self.has_program(ShaderProgramId::GbuffersClouds);
        let p4_water = !trans_slab_draws.is_empty()
            && indirect_loc.is_some()
            && self.has_program(ShaderProgramId::GbuffersWater);
        let has_gpu_particles = ctx.gpu_ents.particle_inst_set != vk::DescriptorSet::null()
            && ctx.gpu_ents.particle_layers.iter().any(|l| l.3 > 0);
        let p4_weather = (!weather_draws.is_empty() || has_gpu_particles)
            && self.has_program(ShaderProgramId::GbuffersWeather);
        let p4_lines = (sel_line_v.is_some_and(|(_, _, cnt)| cnt > 0)
            || debug_line_v.is_some_and(|(_, _, cnt)| cnt > 0))
            && self
                .program(ShaderProgramId::GbuffersBasic)
                .is_some_and(|p| p.extra_pipeline != vk::Pipeline::null());
        let need_depth1_copy = uses_depthtex1 && p4_water;
        let fs_depth_mask: u32 = if uses_depthtex1 && !need_depth1_copy {
            1 << 18
        } else {
            0
        };

        let need_hiz_build = hiz_runner.is_some();
        self.record_post_gbuffer_transitions_and_depth1_copy(
            &dev,
            cmd,
            used_ct,
            &read_side,
            need_depth1_copy,
            need_hiz_build,
        );
        // Build next-frame Hi-Z pyramid from pure opaque depth (BEFORE Pass 4 translucent water!).
        // When `depthtex1` was copied, read `depthtex1` (never written by Pass 4 -> 0 WAR barrier!).
        let mut hiz_read_depth0 = false;
        if let Some((hiz, hiz_queue, hiz_ext, hj)) = hiz_runner {
            let depth_view = if need_depth1_copy {
                self.depthtex[1].view
            } else {
                hiz_read_depth0 = true;
                self.depthtex[0].view
            };
            unsafe {
                hiz.record_build(cmd, hiz_queue, hiz_ext, depth_view, hj.slot_idx);
            }
        }
        #[cfg(test)]
        if let Some((pool, qbase)) = gpu_prof {
            unsafe {
                dev.cmd_write_timestamp(
                    cmd,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    pool,
                    qbase + 3,
                );
            }
        }

        // PASS 3: `deferred0..deferred15` Fullscreen Passes (with Ping-Pong Flip!)
        #[cfg(test)]
        let mut sub_q_next = gpu_prof.map_or(0, |(_, qb)| qb + 10);
        #[cfg(test)]
        let sub_q_end = gpu_prof.map_or(0, |(_, qb)| qb + 32);
        #[cfg(test)]
        if gpu_prof.is_some() {
            self.last_subpass_labels.clear();
        }
        for di in 0..self.pack.deferred_passes.len() {
            let stage = ShaderProgramId::Deferred(self.pack.deferred_passes[di]);
            self.run_fullscreen_ping_pong_pass(
                &dev,
                &ctx,
                stage,
                &mut read_side,
                &mut read_mask,
                fs_depth_mask,
                #[cfg(test)]
                gpu_prof.map(|(pool, _)| (pool, &mut sub_q_next, sub_q_end)),
            )?;
        }
        #[cfg(test)]
        if let Some((pool, qbase)) = gpu_prof {
            unsafe {
                dev.cmd_write_timestamp(
                    cmd,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    pool,
                    qbase + 4,
                );
            }
        }

        // PASS 4: Translucent Gbuffers
        if p4_clouds || p4_water || p4_weather || p4_lines {
            if hiz_read_depth0 {
                // Execution-only WAR barrier: ensure Hi-Z compute finished reading `depthtex0`
                // before Pass 4 writes translucent depth into `depthtex0`.
                unsafe {
                    dev.cmd_pipeline_barrier(
                        cmd,
                        vk::PipelineStageFlags::COMPUTE_SHADER,
                        vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
                        vk::DependencyFlags::empty(),
                        &[],
                        &[],
                        &[],
                    );
                }
            }
            self.record_translucent_pass4(
                &dev,
                &ctx,
                &read_side,
                read_mask,
                p4_clouds,
                p4_water,
                p4_weather,
                p4_lines,
            )?;
        }
        #[cfg(test)]
        if let Some((pool, qbase)) = gpu_prof {
            unsafe {
                dev.cmd_write_timestamp(
                    cmd,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    pool,
                    qbase + 5,
                );
            }
        }

        // PASS 5: `composite0..composite15` Fullscreen Passes (with Ping-Pong Flip!)
        for ci in 0..self.pack.composite_passes.len() {
            let stage = ShaderProgramId::Composite(self.pack.composite_passes[ci]);
            self.run_fullscreen_ping_pong_pass(
                &dev,
                &ctx,
                stage,
                &mut read_side,
                &mut read_mask,
                fs_depth_mask,
                #[cfg(test)]
                gpu_prof.map(|(pool, _)| (pool, &mut sub_q_next, sub_q_end)),
            )?;
        }
        #[cfg(test)]
        if let Some((pool, qbase)) = gpu_prof {
            unsafe {
                dev.cmd_write_timestamp(
                    cmd,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    pool,
                    qbase + 6,
                );
            }
        }

        // PASS 6 HANDOFF: Prepare `final` DescriptorSet & Pipeline for Swapchain Pass
        let final_mip_mask = self.generate_mips_before_lut[ShaderProgramId::Final.index()];
        if final_mip_mask != 0 {
            let mip_dst = if self.pack.config.stage_group_uses_vs_tex[4] {
                vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::VERTEX_SHADER
            } else {
                vk::PipelineStageFlags::FRAGMENT_SHADER
            };
            super::targets::generate_mipmaps_batch(
                &mut self.colortex,
                &read_side,
                final_mip_mask,
                &dev,
                cmd,
                mip_dst,
            );
        }
        self.persistent_read_side = read_side;
        #[cfg(test)]
        if let Some((pool, qbase)) = gpu_prof {
            unsafe {
                dev.cmd_write_timestamp(
                    cmd,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    pool,
                    qbase + 7,
                );
            }
        }
        let final_ds = self.get_or_alloc_tex_set(
            frame_slot,
            atlas_view,
            lightmap_view,
            &read_side,
            read_mask,
            fs_depth_mask,
            4,
        )?;
        let final_pipe = self
            .program(ShaderProgramId::Final)
            .map(|p| p.pipeline)
            .ok_or_else(|| "missing compiled Final shader pipeline".to_string())?;
        Ok((
            ubo_fs_off,
            final_ds,
            final_pipe,
            self.pipeline_layout,
            ctx.ubo_set,
            sp_hiz_vp,
        ))
    }
}
