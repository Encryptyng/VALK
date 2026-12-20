//! Cold `wgpu` fallback render pass (Panorama / PaperDoll / EnchantBook / F2 Screenshot / Offscreen).
//!
//! Marked `#[cold] #[inline(never)]` so the primary `VkFastRenderer` hot path in `frame_render.rs`
//! stays compact in L1 instruction cache without interleaving fallback `wgpu::RenderPass` code.

use std::ops::Range;
use std::time::Instant;

use glam::{Mat4, Vec3};
use valkyria_models::{EntityVertex, MobTextureKey, held_item_3d::HeldItemTextureKind};
use valkyria_particles::ParticleVertex;
use valkyria_ui::UiVertex;

use crate::camera::{
    CameraUniform, LineVertex, build_gui_3d_book_proj, build_paper_doll_ortho,
};
use crate::client_extras::write_frame_screenshot;
use crate::glint_and_fb_capture::{
    FramebufferCaptureLayout, force_opaque_alpha_in_place, unpad_wgpu_rgba_rows,
};
use crate::gpu_buffers::{DrawIndexedIndirectArgs, FpOverlayTex};
use crate::mesher::TerrainVertex;
use crate::perf_capture::LiveGpuPerfSample;
use crate::sky_mesh::{build_main_menu_panorama_view_proj, compute_main_menu_panorama_crop_uv};
use crate::types::{
    EntityBatchTexture, ExtraEntityTexture, FrameExtras, ParticleGlobalsUniform, RenderStats,
    is_armor_batch_texture,
};
use crate::ui_batcher::mob_texture_key_index;

use super::GpuState;

pub(crate) struct WgpuFallbackFrame<'a> {
    pub(crate) frame_extras: &'a FrameExtras,
    pub(crate) post: crate::post_process::WorldPostProcess,
    pub(crate) capture_rgba_in_memory: bool,
    pub(crate) cam_pos: Vec3,
    pub(crate) fog_color: [f32; 4],
    pub(crate) clear_rgb: [f32; 3],
    pub(crate) t_acq_start: Instant,
    pub(crate) perf_upload_ns: u64,
    pub(crate) perf_cull_ns: u64,
    pub(crate) stats: RenderStats,
    pub(crate) hud_rebuilt: bool,
    pub(crate) nametag_rebuilt: bool,
    pub(crate) has_fp_pass: bool,
    pub(crate) draw_pre_hud: bool,
    pub(crate) draw_hud_static: bool,
    pub(crate) draw_selection: bool,
    pub(crate) draw_gpu_nametags: bool,
    pub(crate) cloud_uses_gpu_cache: bool,
    pub(crate) starfield_uses_static_gpu: bool,
    pub(crate) has_extruded_items: bool,
    pub(crate) has_extruded_glint: bool,
    pub(crate) has_world_glint: bool,
    pub(crate) world_border_index_count: u32,
    pub(crate) debug_line_count: u32,
    pub(crate) sun_index_count: u32,
    pub(crate) moon_index_count: u32,
    pub(crate) cloud_index_count: u32,
    pub(crate) cloud_vbytes: u64,
    pub(crate) cloud_ibytes: u64,
    pub(crate) weather_index_count: u32,
    pub(crate) snow_index_count: u32,
    pub(crate) end_sky_index_count: u32,
    pub(crate) sky_backdrop_index_count: u32,
    pub(crate) sky_void_index_count: u32,
    pub(crate) starfield_index_count: u32,
    pub(crate) sky_world_index_count: u32,
    pub(crate) crack_index_count: u32,
    pub(crate) gpu_particle_globals: Option<ParticleGlobalsUniform>,
    pub(crate) gpu_particle_layer_ranges: [(u32, u32); 5],
    pub(crate) gpu_particle_total_count: u32,
    pub(crate) particle_index_count: u32,
    pub(crate) particle_sheet_index_count: u32,
    pub(crate) particle_item_index_count: u32,
    pub(crate) particle_explosion_index_count: u32,
    pub(crate) particle_footstep_index_count: u32,
    pub(crate) shadow_index_count: u32,
    pub(crate) default_entity_light_slot: u32,
    pub(crate) paper_doll_light_slot: u32,
    pub(crate) fullbright_unshaded_light_slot: u32,
    pub(crate) entity_index_count: u32,
    pub(crate) extra_entity_index_count: u32,
    pub(crate) lit_entity_index_count: u32,
    pub(crate) total_lit_entity_index_count: u32,
    pub(crate) gpu_box_plain_count: u32,
    pub(crate) gpu_box_glint_count: u32,
    pub(crate) gpu_box_opaque_count: u32,
    pub(crate) gpu_box_total_count: u32,
    pub(crate) dropped_block_plain_count: u32,
    pub(crate) dropped_block_glint_count: u32,
    pub(crate) dropped_block_total_count: u32,
    pub(crate) fp_extra_index_count: u32,
    pub(crate) fp_index_count: u32,
}

impl GpuState {
    fn create_world_target(&self) -> super::WorldTarget {
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("world-aa-color"),
            size: wgpu::Extent3d {
                width: self.config.width,
                height: self.config.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let tv = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world-aa-bg"),
            layout: &self.texture_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&tv),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.lightmap_sampler),
                },
            ],
        });
        super::WorldTarget {
            size: [self.config.width, self.config.height],
            view: tv,
            bind_group: bg,
        }
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn render_wgpu_fallback_pass(
        &mut self,
        f: WgpuFallbackFrame<'_>,
    ) -> (RenderStats, Option<Vec<u8>>) {
        let WgpuFallbackFrame {
            frame_extras,
            post,
            capture_rgba_in_memory,
            cam_pos,
            fog_color,
            clear_rgb,
            t_acq_start,
            perf_upload_ns,
            perf_cull_ns,
            stats,
            hud_rebuilt,
            nametag_rebuilt,
            has_fp_pass,
            draw_pre_hud,
            draw_hud_static,
            draw_selection,
            draw_gpu_nametags,
            cloud_uses_gpu_cache,
            starfield_uses_static_gpu,
            has_extruded_items,
            has_extruded_glint,
            has_world_glint,
            world_border_index_count,
            debug_line_count,
            sun_index_count,
            moon_index_count,
            cloud_index_count,
            cloud_vbytes,
            cloud_ibytes,
            weather_index_count,
            snow_index_count,
            end_sky_index_count,
            sky_backdrop_index_count,
            sky_void_index_count,
            starfield_index_count,
            sky_world_index_count,
            crack_index_count,
            gpu_particle_globals,
            gpu_particle_layer_ranges,
            gpu_particle_total_count,
            particle_index_count,
            particle_sheet_index_count,
            particle_item_index_count,
            particle_explosion_index_count,
            particle_footstep_index_count,
            shadow_index_count,
            default_entity_light_slot,
            paper_doll_light_slot,
            fullbright_unshaded_light_slot,
            entity_index_count,
            extra_entity_index_count,
            lit_entity_index_count,
            total_lit_entity_index_count,
            gpu_box_plain_count,
            gpu_box_glint_count,
            gpu_box_opaque_count,
            gpu_box_total_count,
            dropped_block_plain_count,
            dropped_block_glint_count,
            dropped_block_total_count,
            fp_extra_index_count,
            fp_index_count,
        } = f;
        // Non-hot `wgpu` fallback path (Panorama / PaperDoll / EnchantBook / F2 Screenshot / Offscreen)
        // Drain Stage-3 async present thread first so `wgpu::Queue` has exclusive `VkQueue` ownership!
        if let Some(ref vk) = self.vk_fast {
            vk.drain_async_present();
        }
        let use_vk_fallback_present =
            self.surface.is_none() && self.vk_fast.as_ref().is_some_and(|v| v.has_swapchain());
        if use_vk_fallback_present {
            let need_realloc = match self.vk_fallback_color.as_ref() {
                Some((t, _, _, _)) => {
                    t.width() != self.config.width || t.height() != self.config.height
                }
                None => true,
            };
            if need_realloc {
                self.vk_fallback_color = Some(Self::create_offscreen_color(
                    &self.device,
                    self.config.width,
                    self.config.height,
                    self.config.format,
                ));
            }
        }

        let (surface_frame, surface_view_owned): (
            Option<wgpu::SurfaceTexture>,
            Option<wgpu::TextureView>,
        ) = if let Some(ref surface) = self.surface {
            let f = match surface.get_current_texture() {
                Ok(f) => f,
                Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                    surface.configure(&self.device, &self.config);
                    return (stats, None);
                }
                Err(wgpu::SurfaceError::OutOfMemory) => panic!("GPU out of memory"),
                Err(_) => return (stats, None),
            };
            let v = f
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            (Some(f), Some(v))
        } else {
            (None, None)
        };

        let view: &wgpu::TextureView = if let Some(ref v) = surface_view_owned {
            v
        } else if use_vk_fallback_present
            && let Some((_, ref v, _, _)) = self.vk_fallback_color
        {
            v
        } else if let Some((_, ref v, _, _)) = self.offscreen_color {
            v
        } else {
            return (stats, None);
        };

        let t_enc_start = Instant::now();
        let perf_acquire_ns = t_enc_start.duration_since(t_acq_start).as_nanos() as u64;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame-encoder"),
            });

        if let Some(pano_timer) = frame_extras.main_menu_panorama_timer {
            let pano_vp = build_main_menu_panorama_view_proj(pano_timer, 1.0);
            let pano_cam = CameraUniform::new(
                pano_vp.to_cols_array_2d(),
                [0.0, 0.0, 0.0, 1.0],
                [1000.0, 2000.0, 1.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
            );
            self.queue
                .write_buffer(&self.panorama.cam_buf, 0, bytemuck::bytes_of(&pano_cam));
            let [crop_u, crop_v] =
                compute_main_menu_panorama_crop_uv(self.config.width, self.config.height);
            let present_u = CameraUniform::new(
                Mat4::IDENTITY.to_cols_array_2d(),
                [0.0; 4],
                [crop_u, crop_v, 0.0, 0.0],
                [0.0; 4],
            );
            self.queue
                .write_buffer(&self.panorama.present_buf, 0, bytemuck::bytes_of(&present_u));

            // 1. Exact vanilla `GuiMainMenu.drawPanorama`: render 6 cube faces into 256x256 at 120° FOV
            {
                let mut p_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("main-menu-panorama-cube-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.panorama.rt_a_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                p_pass.set_pipeline(&self.pipelines.panorama_cube_pipeline);
                p_pass.set_bind_group(0, &self.panorama.cam_bg, &[]);
                p_pass.set_vertex_buffer(0, self.panorama.vbuf.slice(..));
                p_pass.set_index_buffer(self.panorama.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                for (face_idx, bg) in self.panorama.bgs.iter().enumerate() {
                    let start = (face_idx as u32) * 6;
                    p_pass.set_bind_group(1, bg, &[]);
                    p_pass.draw_indexed(start..(start + 6), 0, 0..1);
                }
            }

            // 2. Exact vanilla `GuiMainMenu.rotateAndBlurSkybox` x7 alternating H/V 3-tap linear blur
            //    (`a -> b -> a -> b -> a -> b -> a -> b`, final blurred 256x256 result in `panorama_rt_b`)
            for pass_idx in 0..7usize {
                let (dst_view, src_bg, param_bg) = if pass_idx % 2 == 0 {
                    (&self.panorama.rt_b_view, &self.panorama.rt_a_bg, &self.panorama.blur_h_bg)
                } else {
                    (&self.panorama.rt_a_view, &self.panorama.rt_b_bg, &self.panorama.blur_v_bg)
                };
                let mut blur_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("main-menu-panorama-blur-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: dst_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                blur_pass.set_pipeline(&self.pipelines.panorama_blur_pipeline);
                blur_pass.set_bind_group(0, param_bg, &[]);
                blur_pass.set_bind_group(1, src_bg, &[]);
                blur_pass.draw(0..3, 0..1);
            }
        }

        // Main 3D World Render Pass (sharing world depth buffer; Discard depth on exit to avoid
        let wgpu_aa_active = (post.menu_focus || post.filter_pass)
            && frame_extras.main_menu_panorama_timer.is_none()
            && self.config.width > 0
            && self.config.height > 0;
        if wgpu_aa_active && self.world_aa_target.as_ref().is_none_or(|t| {
            t.size != [self.config.width, self.config.height]
        }) {
            self.menu_depth = None;
            self.motion_history = None;
            self.world_aa_target = Some(self.create_world_target());
        }

        // The resolve must sample the world depth while the UI pass has its
        // own depth attachment. Keep this extra target local to title scenes.
        let focus = wgpu_aa_active && post.menu_focus;
        if focus && self.menu_depth.is_none() {
            let depth = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("menu-depth"),
                size: wgpu::Extent3d {
                    width: self.config.width,
                    height: self.config.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            }).create_view(&Default::default());
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("menu-depth-bg"),
                layout: &self.pipelines.menu_focus_pipeline.get_bind_group_layout(1),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&depth),
                }],
            });
            self.menu_depth = Some((depth, bg));
        }
        // Rotate the world targets before drawing. The current attachment
        // also holds the history for the next frame.
        let mut retention = frame_extras.motion_retention.filter(|_| wgpu_aa_active && !focus);
        if retention.is_some() {
            if self.motion_history.is_none() {
                self.motion_history = Some(self.create_world_target());
                retention = Some(0.);
            }
            std::mem::swap(&mut self.world_aa_target, &mut self.motion_history);
        } else {
            self.motion_history = None;
        }
        let menu_depth = self.menu_depth.as_ref().filter(|_| focus);

        // Unified single-pass 3D + 2D, or resolve before UI for FXAA or menu focus.
        {
            let world_color_view: &wgpu::TextureView = if wgpu_aa_active
                && let Some(target) = &self.world_aa_target
            {
                &target.view
            } else {
                view
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("world-3d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: world_color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // Exact vanilla `EntityRenderer.java:1591`: clear framebuffer to fog RGB!
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear_rgb[0] as f64,
                            g: clear_rgb[1] as f64,
                            b: clear_rgb[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: menu_depth.map_or(&self.depth_view, |(view, _)| view),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: if focus { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard },
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            if frame_extras.main_menu_panorama_timer.is_some() {
                pass.set_pipeline(&self.pipelines.panorama_present_pipeline);
                pass.set_bind_group(0, &self.panorama.present_bg, &[]);
                pass.set_bind_group(1, &self.panorama.rt_b_bg, &[]);
                pass.draw(0..3, 0..1);
            }

            // Disjoint depth-range single-pass technique: when Pass 5 (first-person arm/item) is
            // active, map 3D world depth into `[0.05, 1.0]` and Pass 5 into `[0.0, 0.049]` so the
            // entire frame (Sky + Terrain + Entities + Nametags + First-Person Arm + HUD) executes
            // inside ONE SINGLE RenderPass with zero color Load/Store barrier and zero depth clipping!
            if has_fp_pass {
                pass.set_viewport(
                    0.0,
                    0.0,
                    self.config.width as f32,
                    self.config.height as f32,
                    0.05,
                    1.0,
                );
            }

            pass.set_bind_group(0, &self.camera_bg, &[]);

            // Pass 0: End dimension skybox (`end_sky.png`) + Sky backdrop (stars, dome) + Sun & Moon
            // Pass 1: Solid terrain front-to-back via GPU Mega-Buffer Arena + MULTI_DRAW_INDIRECT
            // (drawn BEFORE sky so Early-Z rejects all occluded sky/void/star/sun/moon pixels!)
            if !self.greedy_solid_slab_draws.is_empty() || !self.greedy_solid_far_slab_draws.is_empty() {
                pass.set_bind_group(1, &self.atlas_array_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_index_buffer(
                    self.shared_quad_ibuf.wgpu_buf.slice(..),
                    wgpu::IndexFormat::Uint16,
                );
                let stride = std::mem::size_of::<DrawIndexedIndirectArgs>() as u64;
                if !self.greedy_solid_slab_draws.is_empty() {
                    pass.set_pipeline(&self.pipelines.solid_greedy_pipeline);
                    for &(slab_idx, byte_offset, count) in &self.greedy_solid_slab_draws {
                        let slab = &self.quad_arena.slabs[slab_idx];
                        pass.set_bind_group(3, &slab.wgpu_bg, &[]);
                        if self.supports_mdi {
                            pass.multi_draw_indexed_indirect(&self.buffers.indirect.buf, byte_offset, count);
                        } else {
                            let start = (byte_offset / stride) as usize;
                            for cmd in &self.indirect_cpu[start..start + count as usize] {
                                pass.draw_indexed(
                                    cmd.first_index..(cmd.first_index + cmd.index_count),
                                    cmd.base_vertex,
                                    cmd.first_instance..(cmd.first_instance + 1),
                                );
                            }
                        }
                    }
                }
                if !self.greedy_solid_far_slab_draws.is_empty() {
                    pass.set_pipeline(&self.pipelines.solid_greedy_far_pipeline);
                    for &(slab_idx, byte_offset, count) in &self.greedy_solid_far_slab_draws {
                        let slab = &self.quad_arena.slabs[slab_idx];
                        pass.set_bind_group(3, &slab.wgpu_bg, &[]);
                        if self.supports_mdi {
                            pass.multi_draw_indexed_indirect(&self.buffers.indirect.buf, byte_offset, count);
                        } else {
                            let start = (byte_offset / stride) as usize;
                            for cmd in &self.indirect_cpu[start..start + count as usize] {
                                pass.draw_indexed(
                                    cmd.first_index..(cmd.first_index + cmd.index_count),
                                    cmd.base_vertex,
                                    cmd.first_instance..(cmd.first_instance + 1),
                                );
                            }
                        }
                    }
                }
            }
            if !self.solid_slab_draws.is_empty() {
                pass.set_pipeline(&self.pipelines.solid_pipeline);
                pass.set_bind_group(1, &self.atlas_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                let stride = std::mem::size_of::<DrawIndexedIndirectArgs>() as u64;
                for &(slab_idx, byte_offset, count) in &self.solid_slab_draws {
                    let slab = &self.terrain_arena.slabs[slab_idx];
                    pass.set_vertex_buffer(0, slab.vertex_buf.wgpu_buf.slice(..));
                    pass.set_index_buffer(
                        slab.index_buf.wgpu_buf.slice(..),
                        if slab.is_u16 {
                            wgpu::IndexFormat::Uint16
                        } else {
                            wgpu::IndexFormat::Uint32
                        },
                    );
                    if self.supports_mdi {
                        pass.multi_draw_indexed_indirect(&self.buffers.indirect.buf, byte_offset, count);
                    } else {
                        let start = (byte_offset / stride) as usize;
                        for cmd in &self.indirect_cpu[start..start + count as usize] {
                            pass.draw_indexed(
                                cmd.first_index..(cmd.first_index + cmd.index_count),
                                cmd.base_vertex,
                                cmd.first_instance..(cmd.first_instance + 1),
                            );
                        }
                    }
                }
            }
            if !self.greedy_cutout_slab_draws.is_empty() || !self.greedy_cutout_far_slab_draws.is_empty() {
                pass.set_bind_group(1, &self.atlas_array_cutout_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_index_buffer(
                    self.shared_quad_ibuf.wgpu_buf.slice(..),
                    wgpu::IndexFormat::Uint16,
                );
                let stride = std::mem::size_of::<DrawIndexedIndirectArgs>() as u64;
                if !self.greedy_cutout_slab_draws.is_empty() {
                    pass.set_pipeline(&self.pipelines.cutout_greedy_pipeline);
                    for &(slab_idx, byte_offset, count) in &self.greedy_cutout_slab_draws {
                        let slab = &self.quad_arena.slabs[slab_idx];
                        pass.set_bind_group(3, &slab.wgpu_bg, &[]);
                        if self.supports_mdi {
                            pass.multi_draw_indexed_indirect(&self.buffers.indirect.buf, byte_offset, count);
                        } else {
                            let start = (byte_offset / stride) as usize;
                            for cmd in &self.indirect_cpu[start..start + count as usize] {
                                pass.draw_indexed(
                                    cmd.first_index..(cmd.first_index + cmd.index_count),
                                    cmd.base_vertex,
                                    cmd.first_instance..(cmd.first_instance + 1),
                                );
                            }
                        }
                    }
                }
                if !self.greedy_cutout_far_slab_draws.is_empty() {
                    pass.set_pipeline(&self.pipelines.cutout_greedy_far_pipeline);
                    for &(slab_idx, byte_offset, count) in &self.greedy_cutout_far_slab_draws {
                        let slab = &self.quad_arena.slabs[slab_idx];
                        pass.set_bind_group(3, &slab.wgpu_bg, &[]);
                        if self.supports_mdi {
                            pass.multi_draw_indexed_indirect(&self.buffers.indirect.buf, byte_offset, count);
                        } else {
                            let start = (byte_offset / stride) as usize;
                            for cmd in &self.indirect_cpu[start..start + count as usize] {
                                pass.draw_indexed(
                                    cmd.first_index..(cmd.first_index + cmd.index_count),
                                    cmd.base_vertex,
                                    cmd.first_instance..(cmd.first_instance + 1),
                                );
                            }
                        }
                    }
                }
            }
            if !self.cutout_slab_draws.is_empty() {
                pass.set_pipeline(&self.pipelines.opaque_pipeline);
                // Vanilla `EnumWorldBlockLayer.CUTOUT`: unmipped mip-0 nearest sampler so flowers,
                // tall grass, rails, ladders, vines, torches, and redstone never dissolve at distance.
                pass.set_bind_group(1, &self.atlas_cutout_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                let stride = std::mem::size_of::<DrawIndexedIndirectArgs>() as u64;
                for &(slab_idx, byte_offset, count) in &self.cutout_slab_draws {
                    let slab = &self.terrain_arena.slabs[slab_idx];
                    pass.set_vertex_buffer(0, slab.vertex_buf.wgpu_buf.slice(..));
                    pass.set_index_buffer(
                        slab.index_buf.wgpu_buf.slice(..),
                        if slab.is_u16 {
                            wgpu::IndexFormat::Uint16
                        } else {
                            wgpu::IndexFormat::Uint32
                        },
                    );
                    if self.supports_mdi {
                        pass.multi_draw_indexed_indirect(&self.buffers.indirect.buf, byte_offset, count);
                    } else {
                        let start = (byte_offset / stride) as usize;
                        for cmd in &self.indirect_cpu[start..start + count as usize] {
                            pass.draw_indexed(
                                cmd.first_index..(cmd.first_index + cmd.index_count),
                                cmd.base_vertex,
                                cmd.first_instance..(cmd.first_instance + 1),
                            );
                        }
                    }
                }
            }

            // Pass 1b: Block-breaking crack overlays (`destroy_stage_0..9`, DstColor/SrcColor + DepthBias -3)
            if crack_index_count > 0 {
                let vbytes = (self.crack_verts.len() * std::mem::size_of::<TerrainVertex>()) as u64;
                let ibytes = (self.crack_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.crack_pipeline);
                pass.set_bind_group(1, &self.atlas_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.crack.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.crack.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..crack_index_count, 0, 0..1);
            }

            // Pass 3: Opaque 3D Entities across all 32 vanilla 1.8.9 mob/object skins + extra & per-entity-lit batches
            if gpu_box_opaque_count > 0 {
                pass.set_pipeline(&self.pipelines.entity_box_opaque_pipeline);
                pass.set_bind_group(0, &self.camera_bg, &[]);
                pass.set_bind_group(1, &self.entity_tex_array.bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_bind_group(3, &self.entity_box_bg, &[]);
                pass.draw(0..36, 0..gpu_box_opaque_count);
                if gpu_box_glint_count > 0 {
                    pass.set_pipeline(&self.pipelines.entity_box_glint_pipeline);
                    pass.set_bind_group(0, &self.camera_bg, &[]);
                    pass.set_bind_group(1, &self.glint_tex_bg, &[]);
                    pass.set_bind_group(2, &self.glint_armor_uniform_bg, &[]);
                    pass.set_bind_group(3, &self.entity_box_bg, &[]);
                    pass.draw(
                        0..36,
                        gpu_box_plain_count..(gpu_box_plain_count + gpu_box_glint_count),
                    );
                }
            }
            if dropped_block_total_count > 0 {
                pass.set_pipeline(&self.pipelines.dropped_block_pipeline);
                pass.set_bind_group(0, &self.camera_bg, &[]);
                pass.set_bind_group(1, &self.atlas_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_bind_group(3, &self.dropped_block_bg, &[]);
                pass.draw(0..36, 0..dropped_block_total_count);
                if dropped_block_glint_count > 0 {
                    pass.set_pipeline(&self.pipelines.dropped_block_glint_pipeline);
                    pass.set_bind_group(0, &self.camera_bg, &[]);
                    pass.set_bind_group(1, &self.glint_tex_bg, &[]);
                    pass.set_bind_group(2, &self.glint_world_item_uniform_bg, &[]);
                    pass.set_bind_group(3, &self.dropped_block_bg, &[]);
                    pass.draw(
                        0..36,
                        dropped_block_plain_count
                            ..(dropped_block_plain_count + dropped_block_glint_count),
                    );
                }
            }
            if has_extruded_items && !self.extruded_mesh_slices.is_empty() {
                pass.set_pipeline(&self.pipelines.extruded_item_pipeline);
                pass.set_bind_group(0, &self.camera_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_bind_group(3, &self.extruded_inst_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.extruded_mesh.vertices.buf.slice(..));
                pass.set_index_buffer(
                    self.buffers.extruded_mesh.indices.buf.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                let mut bound_block: Option<bool> = None;
                for d in &frame_extras.gpu_extruded_draws {
                    if d.instance_count == 0 {
                        continue;
                    }
                    let Some(&(vtx_off, first_idx, idx_cnt)) =
                        self.extruded_mesh_slices.get(d.mesh_id as usize)
                    else {
                        continue;
                    };
                    if idx_cnt == 0 {
                        continue;
                    }
                    if bound_block != Some(d.is_block_atlas) {
                        let tex_bg = if d.is_block_atlas {
                            &self.atlas_bg
                        } else {
                            &self.item_atlas_3d_bg
                        };
                        pass.set_bind_group(1, tex_bg, &[]);
                        bound_block = Some(d.is_block_atlas);
                    }
                    pass.draw_indexed(
                        first_idx..(first_idx + idx_cnt),
                        vtx_off,
                        d.first_instance..(d.first_instance + d.instance_count),
                    );
                }
                if has_extruded_glint {
                    pass.set_pipeline(&self.pipelines.extruded_item_glint_pipeline);
                    pass.set_bind_group(0, &self.camera_bg, &[]);
                    pass.set_bind_group(1, &self.glint_tex_bg, &[]);
                    pass.set_bind_group(2, &self.glint_world_item_uniform_bg, &[]);
                    pass.set_bind_group(3, &self.extruded_inst_bg, &[]);
                    for d in &frame_extras.gpu_extruded_draws {
                        if !d.enchanted || d.instance_count == 0 {
                            continue;
                        }
                        if let Some(&(vtx_off, first_idx, idx_cnt)) =
                            self.extruded_mesh_slices.get(d.mesh_id as usize)
                            && idx_cnt > 0
                        {
                            pass.draw_indexed(
                                first_idx..(first_idx + idx_cnt),
                                vtx_off,
                                d.first_instance..(d.first_instance + d.instance_count),
                            );
                        }
                    }
                }
            }
            let default_light_off = self
                .entity_light_uniforms
                .dynamic_offset(default_entity_light_slot);
            if entity_index_count > 0 {
                let vbytes =
                    (self.entity_packed_verts.len() * std::mem::size_of::<EntityVertex>()) as u64;
                let ibytes =
                    (self.entity_packed_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.entity_pipeline);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[default_light_off]);
                pass.set_vertex_buffer(0, self.buffers.entity.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.entity.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                for cmd in &self.entity_draw_cmds {
                    let skin_bg = &self.mob_skin_bgs[mob_texture_key_index(cmd.skin)];
                    pass.set_bind_group(1, skin_bg, &[]);
                    pass.draw_indexed(cmd.index_range.clone(), 0, 0..1);
                }
            }
            if extra_entity_index_count > 0
                && self.extra_entity_draw_cmds.iter().any(|c| !c.translucent)
            {
                let vbytes = (self.extra_entity_packed_verts.len()
                    * std::mem::size_of::<EntityVertex>()) as u64;
                let ibytes =
                    (self.extra_entity_packed_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.entity_pipeline);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[default_light_off]);
                pass.set_vertex_buffer(0, self.buffers.extra_entity.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.extra_entity.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                for cmd in &self.extra_entity_draw_cmds {
                    if cmd.translucent {
                        continue;
                    }
                    let bg = self.extra_entity_bind_group(cmd.tex);
                    pass.set_bind_group(1, bg, &[]);
                    pass.draw_indexed(cmd.index_range.clone(), 0, 0..1);
                }
            }
            if total_lit_entity_index_count > 0
                && self.lit_entity_draw_cmds.iter().any(|c| !c.translucent)
            {
                let vbytes = (self.lit_entity_packed_verts.len()
                    * std::mem::size_of::<EntityVertex>()) as u64;
                let ibytes =
                    (self.lit_entity_packed_indices.len() * std::mem::size_of::<u32>()) as u64;
                let mut cur_culled = false;
                let mut bound_tex: Option<EntityBatchTexture> = None;
                let mut bound_light_off: u32 = u32::MAX;
                let mut bound_retained: Option<bool> = None;
                pass.set_pipeline(&self.pipelines.entity_pipeline);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                for cmd in &self.lit_entity_draw_cmds {
                    if cmd.translucent {
                        continue;
                    }
                    if bound_retained != Some(cmd.is_retained) {
                        bound_retained = Some(cmd.is_retained);
                        if cmd.is_retained {
                            pass.set_vertex_buffer(
                                0,
                                self.buffers.retained_lit.vertices
                                    .buf
                                    .slice(0..self.wgpu_uploaded_retained_lit_vbytes),
                            );
                            pass.set_index_buffer(
                                self.buffers.retained_lit.indices
                                    .buf
                                    .slice(0..self.wgpu_uploaded_retained_lit_ibytes),
                                wgpu::IndexFormat::Uint32,
                            );
                        } else {
                            pass.set_vertex_buffer(0, self.buffers.lit_entity.vertices.buf.slice(0..vbytes));
                            pass.set_index_buffer(
                                self.buffers.lit_entity.indices.buf.slice(0..ibytes),
                                wgpu::IndexFormat::Uint32,
                            );
                        }
                    }
                    if cmd.cull_backface != cur_culled {
                        cur_culled = cmd.cull_backface;
                        pass.set_pipeline(if cur_culled {
                            &self.pipelines.entity_culled_pipeline
                        } else {
                            &self.pipelines.entity_pipeline
                        });
                        pass.set_bind_group(0, &self.camera_bg, &[]);
                        pass.set_bind_group(2, &self.lightmap_bg, &[]);
                        bound_tex = None;
                        bound_light_off = u32::MAX;
                    }
                    if bound_tex != Some(cmd.tex) {
                        bound_tex = Some(cmd.tex);
                        pass.set_bind_group(1, self.batch_texture_bind_group(cmd.tex), &[]);
                    }
                    let off = self.entity_light_uniforms.dynamic_offset(cmd.light_slot);
                    if bound_light_off != off {
                        bound_light_off = off;
                        pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[off]);
                    }
                    pass.draw_indexed(cmd.index_range.clone(), cmd.vertex_offset, 0..1);
                }
                // Batched enchantment glint pass (`CompareFunction::Equal`): ONE pipeline switch
                // for all enchanted world armor & items instead of 2×N ping-pong switches!
                if has_world_glint && lit_entity_index_count > 0 {
                    if bound_retained != Some(false) {
                        bound_retained = Some(false);
                        pass.set_vertex_buffer(0, self.buffers.lit_entity.vertices.buf.slice(0..vbytes));
                        pass.set_index_buffer(
                            self.buffers.lit_entity.indices.buf.slice(0..ibytes),
                            wgpu::IndexFormat::Uint32,
                        );
                    }
                    let mut bound_armor_glint: Option<bool> = None;
                    pass.set_pipeline(&self.pipelines.glint_pipeline);
                    pass.set_bind_group(0, &self.camera_bg, &[]);
                    pass.set_bind_group(1, &self.glint_tex_bg, &[]);
                    for cmd in &self.lit_entity_draw_cmds {
                        if !cmd.translucent && !cmd.is_retained && cmd.enchanted {
                            let is_armor = is_armor_batch_texture(cmd.tex);
                            if bound_armor_glint != Some(is_armor) {
                                bound_armor_glint = Some(is_armor);
                                let glint_bg = if is_armor {
                                    &self.glint_armor_uniform_bg
                                } else {
                                    &self.glint_world_item_uniform_bg
                                };
                                pass.set_bind_group(2, glint_bg, &[]);
                            }
                            pass.draw_indexed(cmd.index_range.clone(), cmd.vertex_offset, 0..1);
                        }
                    }
                }
                // Pass 3b: TESR / entity block-breaking crack overlays (`RenderGlobal.renderEntities`
                // lines 587-595) drawn right AFTER opaque entities/TESRs so breaking Chests, Ender
                // Chests, Trapped Chests, Signs, Skulls, and Banners display exact 1:1 molded cracks.
                if lit_entity_index_count > 0
                    && self
                        .lit_entity_draw_cmds
                        .iter()
                        .any(|c| !c.translucent && !c.is_retained && c.crack_light_slot.is_some())
                {
                    if bound_retained != Some(false) {
                        pass.set_vertex_buffer(0, self.buffers.lit_entity.vertices.buf.slice(0..vbytes));
                        pass.set_index_buffer(
                            self.buffers.lit_entity.indices.buf.slice(0..ibytes),
                            wgpu::IndexFormat::Uint32,
                        );
                    }
                    pass.set_pipeline(&self.pipelines.crack_entity_pipeline);
                    pass.set_bind_group(0, &self.camera_bg, &[]);
                    pass.set_bind_group(1, &self.atlas_cutout_bg, &[]);
                    pass.set_bind_group(2, &self.lightmap_bg, &[]);
                    for cmd in &self.lit_entity_draw_cmds {
                        if !cmd.translucent
                            && !cmd.is_retained
                            && let Some(crack_slot) = cmd.crack_light_slot
                        {
                            let off = self.entity_light_uniforms.dynamic_offset(crack_slot);
                            pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[off]);
                            pass.draw_indexed(cmd.index_range.clone(), cmd.vertex_offset, 0..1);
                        }
                    }
                }
            }

            // Pass 1c: Early-Z Depth-Rejected Sky (End Sky, Sky Backdrop, Sun, Moon, Starfield, Void)
            // Rendered AFTER opaque terrain & entities with `depth_compare = LessEqual` (`z = far`)
            // so Hi-Z rejects all occluded sky pixels while keeping translucent overlays 100% identical!
            pass.set_bind_group(0, &self.camera_bg, &[]);
            if end_sky_index_count > 0 {
                let vbytes =
                    (frame_extras.end_sky_verts.len() * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes = (frame_extras.end_sky_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.sky_end_pipeline);
                let sky = self.sky_texture(frame_extras);
                pass.set_bind_group(1, sky, &[]);
                pass.set_vertex_buffer(0, self.buffers.end_sky.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.end_sky.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..end_sky_index_count, 0, 0..1);
            }
            if sky_backdrop_index_count > 0 {
                let vbytes =
                    (frame_extras.sky_backdrop_verts.len() * std::mem::size_of::<LineVertex>()) as u64;
                let ibytes = (frame_extras.sky_backdrop_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.sky_backdrop_pipeline);
                pass.set_vertex_buffer(0, self.buffers.sky_backdrop.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.sky_backdrop.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..sky_backdrop_index_count, 0, 0..1);
            }
            if sun_index_count > 0 {
                let vbytes = (frame_extras.sun_verts.len() * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes = (frame_extras.sun_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.sky_celestial_pipeline);
                pass.set_bind_group(1, &self.sun_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.sun.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(self.buffers.sun.indices.buf.slice(0..ibytes), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..sun_index_count, 0, 0..1);
            }
            if moon_index_count > 0 {
                let vbytes = (frame_extras.moon_verts.len() * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes = (frame_extras.moon_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.sky_celestial_pipeline);
                pass.set_bind_group(1, &self.moon_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.moon.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(self.buffers.moon.indices.buf.slice(0..ibytes), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..moon_index_count, 0, 0..1);
            }
            if starfield_index_count > 0 {
                if starfield_uses_static_gpu {
                    pass.set_pipeline(&self.pipelines.sky_star_static_pipeline);
                    pass.set_bind_group(0, &self.star_camera_bg, &[]);
                    pass.set_vertex_buffer(0, self.static_star_vbuf.wgpu_buf.slice(..));
                    pass.set_index_buffer(
                        self.static_star_ibuf.wgpu_buf.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                    pass.draw_indexed(0..starfield_index_count, 0, 0..1);
                    pass.set_bind_group(0, &self.camera_bg, &[]);
                } else {
                    let vbytes =
                        (frame_extras.starfield_verts.len() * std::mem::size_of::<LineVertex>()) as u64;
                    let ibytes = (frame_extras.starfield_indices.len() * std::mem::size_of::<u32>()) as u64;
                    pass.set_pipeline(&self.pipelines.sky_star_pipeline);
                    pass.set_vertex_buffer(0, self.buffers.starfield.vertices.buf.slice(0..vbytes));
                    pass.set_index_buffer(
                        self.buffers.starfield.indices.buf.slice(0..ibytes),
                        wgpu::IndexFormat::Uint32,
                    );
                    pass.draw_indexed(0..starfield_index_count, 0, 0..1);
                }
            }
            if sky_void_index_count > 0 {
                let vbytes =
                    (self.sky_void_line_verts.len() * std::mem::size_of::<LineVertex>()) as u64;
                let ibytes = (frame_extras.sky_void_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.sky_backdrop_pipeline);
                pass.set_vertex_buffer(0, self.buffers.sky_void.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.sky_void.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..sky_void_index_count, 0, 0..1);
            }

            // Pass 2a (EntityRenderer.renderWorldPass): Clouds (when below Y=128), particles,
            // rain/snow, entity ground shadows, and WorldBorder render BEFORE Pass 2 translucent
            // terrain so water/stained glass properly overlays them instead of getting overwritten!
            let draw_clouds_before_water = cam_pos.y < 128.0;
            if draw_clouds_before_water && cloud_index_count > 0 {
                // Vanilla 2-pass Fancy Cloud depth prepass (`ColorWrites::empty()`, `depth_write = true`)
                pass.set_pipeline(&self.pipelines.cloud_depth_pipeline);
                if cloud_uses_gpu_cache {
                    pass.set_bind_group(0, &self.cloud_camera_bg, &[]);
                }
                pass.set_bind_group(1, &self.clouds_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.cloud.vertices.buf.slice(0..cloud_vbytes));
                pass.set_index_buffer(
                    self.buffers.cloud.indices.buf.slice(0..cloud_ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..cloud_index_count, 0, 0..1);
                // Color pass with `depth_compare = LessEqual`, `depth_write = false`
                pass.set_pipeline(if cloud_uses_gpu_cache {
                    &self.pipelines.cloud_color_pipeline
                } else {
                    &self.pipelines.sky_tex_world_pipeline
                });
                pass.draw_indexed(0..cloud_index_count, 0, 0..1);
                if cloud_uses_gpu_cache {
                    pass.set_bind_group(0, &self.camera_bg, &[]);
                }
            }
            if gpu_particle_globals.is_some() && gpu_particle_total_count > 0 {
                pass.set_pipeline(&self.pipelines.particle_inst_pipeline);
                pass.set_bind_group(2, &self.particle_inst_bg, &[]);
                let bgs = [
                    &self.atlas_bg,
                    &self.particles_sheet_bg,
                    &self.item_atlas_3d_bg,
                    &self.explosion_bg,
                    &self.footprint_bg,
                ];
                for (&(first_inst, inst_cnt), bg) in
                    gpu_particle_layer_ranges.iter().zip(bgs.into_iter())
                {
                    if inst_cnt > 0 {
                        pass.set_bind_group(1, bg, &[]);
                        pass.draw(0..6, first_inst..(first_inst + inst_cnt));
                    }
                }
            }
            if particle_index_count > 0 {
                let vbytes =
                    (frame_extras.particle_verts.len() * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes = (frame_extras.particle_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.particle_pipeline);
                pass.set_bind_group(1, &self.atlas_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.particle.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.particle.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..particle_index_count, 0, 0..1);
            }
            if particle_sheet_index_count > 0 {
                let vbytes = (frame_extras.particle_sheet_verts.len()
                    * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes =
                    (frame_extras.particle_sheet_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.particle_pipeline);
                pass.set_bind_group(1, &self.particles_sheet_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.particle_sheet.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.particle_sheet.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..particle_sheet_index_count, 0, 0..1);
            }
            if particle_item_index_count > 0 {
                let vbytes = (frame_extras.particle_item_verts.len()
                    * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes =
                    (frame_extras.particle_item_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.particle_pipeline);
                pass.set_bind_group(1, &self.item_atlas_3d_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.particle_item.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.particle_item.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..particle_item_index_count, 0, 0..1);
            }
            if particle_explosion_index_count > 0 {
                let vbytes = (frame_extras.particle_explosion_verts.len()
                    * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes = (frame_extras.particle_explosion_indices.len() * std::mem::size_of::<u32>())
                    as u64;
                pass.set_pipeline(&self.pipelines.particle_pipeline);
                pass.set_bind_group(1, &self.explosion_bg, &[]);
                pass.set_bind_group(2, &self.fullbright_lightmap_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.particle_explosion.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.particle_explosion.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..particle_explosion_index_count, 0, 0..1);
            }
            if particle_footstep_index_count > 0 {
                let vbytes = (frame_extras.particle_footstep_verts.len()
                    * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes = (frame_extras.particle_footstep_indices.len() * std::mem::size_of::<u32>())
                    as u64;
                pass.set_pipeline(&self.pipelines.particle_pipeline);
                pass.set_bind_group(1, &self.footprint_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.particle_footstep.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.particle_footstep.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..particle_footstep_index_count, 0, 0..1);
            }
            if shadow_index_count > 0 {
                let vbytes =
                    (frame_extras.shadow_verts.len() * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes = (frame_extras.shadow_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.shadow_pipeline);
                pass.set_bind_group(1, &self.shadow_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.shadow.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.shadow.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..shadow_index_count, 0, 0..1);
            }
            if sky_world_index_count > 0 {
                let vbytes =
                    (frame_extras.sky_world_verts.len() * std::mem::size_of::<LineVertex>()) as u64;
                let ibytes = (frame_extras.sky_world_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.sky_world_pipeline);
                pass.set_vertex_buffer(0, self.buffers.sky_world.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.sky_world.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..sky_world_index_count, 0, 0..1);
            }
            // Exact vanilla 1.8.9 `EntityRenderer.java:1152-1170` draw order:
            // Rain/Snow (depthMask=false) -> WorldBorder -> Pass 2 Translucent terrain (depthMask=false)
            if weather_index_count > 0 {
                let vbytes =
                    (frame_extras.weather_verts.len() * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes = (frame_extras.weather_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.sky_tex_world_pipeline);
                pass.set_bind_group(1, &self.rain_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.weather.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.weather.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..weather_index_count, 0, 0..1);
            }
            if snow_index_count > 0 {
                let vbytes =
                    (frame_extras.snow_verts.len() * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes = (frame_extras.snow_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.sky_tex_world_pipeline);
                pass.set_bind_group(1, &self.snow_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.snow.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.snow.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..snow_index_count, 0, 0..1);
            }
            if world_border_index_count > 0 {
                let vbytes = (frame_extras.world_border_verts.len()
                    * std::mem::size_of::<ParticleVertex>()) as u64;
                let ibytes = (frame_extras.world_border_indices.len() * std::mem::size_of::<u32>()) as u64;
                pass.set_pipeline(&self.pipelines.world_border_pipeline);
                pass.set_bind_group(1, &self.forcefield_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.world_border.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.world_border.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..world_border_index_count, 0, 0..1);
            }

            // Pass 2: Translucent terrain chunks back-to-front via MULTI_DRAW_INDIRECT
            // (greedy flat still water QuadAtoms first, then sorted non-flat translucent chunks!)
            if !self.greedy_trans_slab_draws.is_empty() {
                pass.set_bind_group(1, &self.atlas_array_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_index_buffer(
                    self.shared_quad_ibuf.wgpu_buf.slice(..),
                    wgpu::IndexFormat::Uint16,
                );
                let stride = std::mem::size_of::<DrawIndexedIndirectArgs>() as u64;
                let mut bound_far: Option<bool> = None;
                for &(slab_idx, byte_offset, count, is_far) in &self.greedy_trans_slab_draws {
                    if bound_far != Some(is_far) {
                        pass.set_pipeline(if is_far {
                            &self.pipelines.translucent_greedy_far_pipeline
                        } else {
                            &self.pipelines.translucent_greedy_pipeline
                        });
                        bound_far = Some(is_far);
                    }
                    let slab = &self.quad_arena.slabs[slab_idx];
                    pass.set_bind_group(3, &slab.wgpu_bg, &[]);
                    if self.supports_mdi {
                        pass.multi_draw_indexed_indirect(&self.buffers.indirect.buf, byte_offset, count);
                    } else {
                        let start = (byte_offset / stride) as usize;
                        for cmd in &self.indirect_cpu[start..start + count as usize] {
                            pass.draw_indexed(
                                cmd.first_index..(cmd.first_index + cmd.index_count),
                                cmd.base_vertex,
                                cmd.first_instance..(cmd.first_instance + 1),
                            );
                        }
                    }
                }
            }
            if !self.trans_slab_draws.is_empty() {
                pass.set_pipeline(&self.pipelines.translucent_pipeline);
                pass.set_bind_group(1, &self.atlas_bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                let stride = std::mem::size_of::<DrawIndexedIndirectArgs>() as u64;
                for &(slab_idx, byte_offset, count) in &self.trans_slab_draws {
                    let slab = &self.terrain_arena.slabs[slab_idx];
                    pass.set_vertex_buffer(0, slab.vertex_buf.wgpu_buf.slice(..));
                    pass.set_index_buffer(
                        slab.index_buf.wgpu_buf.slice(..),
                        if slab.is_u16 {
                            wgpu::IndexFormat::Uint16
                        } else {
                            wgpu::IndexFormat::Uint32
                        },
                    );
                    if self.supports_mdi {
                        pass.multi_draw_indexed_indirect(&self.buffers.indirect.buf, byte_offset, count);
                    } else {
                        let start = (byte_offset / stride) as usize;
                        for cmd in &self.indirect_cpu[start..start + count as usize] {
                            pass.draw_indexed(
                                cmd.first_index..(cmd.first_index + cmd.index_count),
                                cmd.base_vertex,
                                cmd.first_instance..(cmd.first_instance + 1),
                            );
                        }
                    }
                }
            }

            // Pass 2c (above clouds): draw clouds after translucent terrain when camera is above Y=128
            if !draw_clouds_before_water && cloud_index_count > 0 {
                pass.set_pipeline(&self.pipelines.cloud_depth_pipeline);
                if cloud_uses_gpu_cache {
                    pass.set_bind_group(0, &self.cloud_camera_bg, &[]);
                }
                pass.set_bind_group(1, &self.clouds_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.cloud.vertices.buf.slice(0..cloud_vbytes));
                pass.set_index_buffer(
                    self.buffers.cloud.indices.buf.slice(0..cloud_ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..cloud_index_count, 0, 0..1);
                pass.set_pipeline(if cloud_uses_gpu_cache {
                    &self.pipelines.cloud_color_pipeline
                } else {
                    &self.pipelines.sky_tex_world_pipeline
                });
                pass.draw_indexed(0..cloud_index_count, 0, 0..1);
                if cloud_uses_gpu_cache {
                    pass.set_bind_group(0, &self.camera_bg, &[]);
                }
            }

            // Pass 3b: Translucent 3D entities (`depth_write_enabled: false` — BeaconBeam, Slime gel,
            // Wither/Creeper aura, Lightning, EnderDragon death beams, EndPortal, glowing eyes)
            if extra_entity_index_count > 0
                && self.extra_entity_draw_cmds.iter().any(|c| c.translucent)
            {
                let vbytes = (self.extra_entity_packed_verts.len()
                    * std::mem::size_of::<EntityVertex>()) as u64;
                let ibytes =
                    (self.extra_entity_packed_indices.len() * std::mem::size_of::<u32>()) as u64;
                let glow_off = self
                    .entity_light_uniforms
                    .dynamic_offset(fullbright_unshaded_light_slot);
                let mut bound_additive = false;
                pass.set_pipeline(&self.pipelines.entity_translucent_pipeline);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[glow_off]);
                pass.set_vertex_buffer(0, self.buffers.extra_entity.vertices.buf.slice(0..vbytes));
                pass.set_index_buffer(
                    self.buffers.extra_entity.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                for cmd in &self.extra_entity_draw_cmds {
                    if !cmd.translucent {
                        continue;
                    }
                    let want_additive = cmd.tex.is_additive_layer();
                    if want_additive != bound_additive {
                        bound_additive = want_additive;
                        pass.set_pipeline(if want_additive {
                            &self.pipelines.entity_additive_pipeline
                        } else {
                            &self.pipelines.entity_translucent_pipeline
                        });
                    }
                    let is_lit_marking = matches!(
                        cmd.tex,
                        ExtraEntityTexture::HorseMarkingsWhite
                            | ExtraEntityTexture::HorseMarkingsWhitefield
                            | ExtraEntityTexture::HorseMarkingsWhitedots
                            | ExtraEntityTexture::HorseMarkingsBlackdots
                    );
                    let slot_off = if is_lit_marking {
                        default_light_off
                    } else {
                        glow_off
                    };
                    pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[slot_off]);
                    let bg = self.extra_entity_bind_group(cmd.tex);
                    pass.set_bind_group(1, bg, &[]);
                    pass.draw_indexed(cmd.index_range.clone(), 0, 0..1);
                }
            }
            if total_lit_entity_index_count > 0
                && self.lit_entity_draw_cmds.iter().any(|c| c.translucent)
            {
                let vbytes = (self.lit_entity_packed_verts.len()
                    * std::mem::size_of::<EntityVertex>()) as u64;
                let ibytes =
                    (self.lit_entity_packed_indices.len() * std::mem::size_of::<u32>()) as u64;
                let mut bound_additive = false;
                let mut bound_retained: Option<bool> = None;
                pass.set_pipeline(&self.pipelines.entity_translucent_pipeline);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                for cmd in &self.lit_entity_draw_cmds {
                    if !cmd.translucent {
                        continue;
                    }
                    if bound_retained != Some(cmd.is_retained) {
                        bound_retained = Some(cmd.is_retained);
                        if cmd.is_retained {
                            pass.set_vertex_buffer(
                                0,
                                self.buffers.retained_lit.vertices
                                    .buf
                                    .slice(0..self.wgpu_uploaded_retained_lit_vbytes),
                            );
                            pass.set_index_buffer(
                                self.buffers.retained_lit.indices
                                    .buf
                                    .slice(0..self.wgpu_uploaded_retained_lit_ibytes),
                                wgpu::IndexFormat::Uint32,
                            );
                        } else {
                            pass.set_vertex_buffer(0, self.buffers.lit_entity.vertices.buf.slice(0..vbytes));
                            pass.set_index_buffer(
                                self.buffers.lit_entity.indices.buf.slice(0..ibytes),
                                wgpu::IndexFormat::Uint32,
                            );
                        }
                    }
                    let want_additive = cmd.additive
                        || matches!(cmd.tex, EntityBatchTexture::Extra(e) if e.is_additive_layer());
                    if want_additive != bound_additive {
                        bound_additive = want_additive;
                        pass.set_pipeline(if want_additive {
                            &self.pipelines.entity_additive_pipeline
                        } else {
                            &self.pipelines.entity_translucent_pipeline
                        });
                    }
                    let off = self.entity_light_uniforms.dynamic_offset(cmd.light_slot);
                    pass.set_bind_group(1, self.batch_texture_bind_group(cmd.tex), &[]);
                    pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[off]);
                    pass.draw_indexed(cmd.index_range.clone(), cmd.vertex_offset, 0..1);
                }
            }
            if gpu_box_total_count > gpu_box_opaque_count {
                pass.set_pipeline(&self.pipelines.entity_box_translucent_pipeline);
                pass.set_bind_group(0, &self.camera_bg, &[]);
                pass.set_bind_group(1, &self.entity_tex_array.bg, &[]);
                pass.set_bind_group(2, &self.lightmap_bg, &[]);
                pass.set_bind_group(3, &self.entity_box_bg, &[]);
                pass.draw(0..36, gpu_box_opaque_count..gpu_box_total_count);
            }

            // Pass 4: Classic 1.8.9 block selection wireframe + F3+B entity hitboxes
            if draw_selection {
                pass.set_pipeline(&self.pipelines.line_pipeline);
                pass.set_vertex_buffer(0, self.line_vbuf.slice(..));
                pass.draw(0..24, 0..1);
            }
            if debug_line_count > 0 {
                let vbytes =
                    (frame_extras.debug_line_verts.len() * std::mem::size_of::<LineVertex>()) as u64;
                pass.set_pipeline(&self.pipelines.line_pipeline);
                pass.set_vertex_buffer(0, self.buffers.debug_lines.buf.slice(0..vbytes));
                pass.draw(0..debug_line_count, 0..1);
            }

            // World-Only FXAA 3.11 Resolve (after Passes 1..4, BEFORE crisp Nametags / FP / HUD!)
            if wgpu_aa_active
                && let Some(target) = &self.world_aa_target
            {
                if let Some(weight) = retention.filter(|&w| w > 0.)
                    && let Some(previous) = &self.motion_history
                {
                    pass.set_pipeline(&self.pipelines.trail_pipeline);
                    pass.set_bind_group(0, &previous.bind_group, &[]);
                    let packed = crate::post_process::pack_phosphor(weight);
                    pass.draw(0..3, packed..packed + 1);
                }
                drop(pass);
                let aa_bg = &target.bind_group;
                pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("world-fxaa-and-hud-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: fog_color[0] as f64,
                                g: fog_color[1] as f64,
                                b: fog_color[2] as f64,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                if let Some((_, depth_bg)) = menu_depth {
                    pass.set_pipeline(&self.pipelines.menu_focus_pipeline);
                    pass.set_bind_group(1, depth_bg, &[]);
                } else {
                    pass.set_pipeline(&self.pipelines.fxaa_pipeline);
                }
                pass.set_bind_group(0, aa_bg, &[]);
                let base = crate::post_process::first_vertex(menu_depth.is_some(), frame_extras.grade_extra);
                pass.draw(base..base+3, frame_extras.world_blur..frame_extras.world_blur + 1);
                if menu_depth.is_none() && !frame_extras.hud_blurs.is_empty() {
                    let size = [self.config.width, self.config.height];
                    for [x, y, w, h, blur] in crate::post_process::hud_regions(&frame_extras.hud_blurs, size, frame_extras.world_blur) {
                        pass.set_scissor_rect(x, y, w, h);
                        pass.draw(base..base + 3, blur..blur + 1);
                    }
                    pass.set_scissor_rect(0,0,self.config.width,self.config.height);
                }
            }

            // Pass 4b: GPU-Projected Retained 3D Nametags & Holograms (drawn AFTER 3D world &
            // selection box, BEFORE first-person hand & 2D HUD — exact 1:1 vanilla order, 2 draws!)
            if draw_gpu_nametags && self.uploaded_nametag_vbytes > 0 && self.uploaded_nametag_ibytes > 0 {
                pass.set_pipeline(&self.pipelines.nametag_pipeline);
                pass.set_bind_group(1, &self.nametag_bg, &[]);
                pass.set_vertex_buffer(0, self.buffers.nametag.vertices.buf.slice(0..self.uploaded_nametag_vbytes));
                pass.set_index_buffer(
                    self.buffers.nametag.indices.buf.slice(0..self.uploaded_nametag_ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                for cmd in &self.uploaded_nametag_cmds {
                    pass.set_bind_group(0, self.screen_bind_group(cmd.texture), &[]);
                    pass.draw_indexed(cmd.index_range.clone(), 0, 0..1);
                }
            }

            // Pass 5 (merged into `world-3d-pass` via disjoint depth range `[0.0, 0.049]`!):
            // View-space First-Person Right Arm / Held Item / Glint / 3D Overlays — strictly closer
            // than every world fragment (`[0.05, 1.0]`) with full 32-bit float self-depth-testing!
            if has_fp_pass {
                pass.set_viewport(
                    0.0,
                    0.0,
                    self.config.width as f32,
                    self.config.height as f32,
                    0.0,
                    0.049,
                );
                let fp_light_off = self
                    .entity_light_uniforms
                    .dynamic_offset(default_entity_light_slot);
                if fp_index_count > 0 {
                    let vbytes = (frame_extras.first_person_verts.len()
                        * std::mem::size_of::<EntityVertex>()) as u64;
                    let ibytes = u64::from(fp_index_count) * std::mem::size_of::<u32>() as u64;
                    pass.set_pipeline(if frame_extras.first_person_translucent {
                        &self.pipelines.entity_translucent_pipeline
                    } else {
                        &self.pipelines.entity_pipeline
                    });
                    pass.set_bind_group(0, &self.fp_camera_bg, &[]);
                    let fp_tex_bg = if let Some(extra_tex) = frame_extras.first_person_extra_texture {
                        if extra_tex == ExtraEntityTexture::FilledMap
                            && let Some(map_id) = frame_extras.first_person_map_id
                        {
                            self.map_cache
                                .get_bg(map_id as u32 as u64)
                                .unwrap_or(&self.filled_map_bg)
                        } else {
                            self.extra_entity_bind_group(extra_tex)
                        }
                    } else {
                        match frame_extras
                            .first_person_texture
                            .unwrap_or(HeldItemTextureKind::SteveArm)
                        {
                            HeldItemTextureKind::SteveArm => {
                                &self.mob_skin_bgs[mob_texture_key_index(MobTextureKey::Steve)]
                            }
                            HeldItemTextureKind::BlockAtlas => &self.atlas_bg,
                            HeldItemTextureKind::ItemAtlas => &self.item_atlas_3d_bg,
                        }
                    };
                    pass.set_bind_group(1, fp_tex_bg, &[]);
                    pass.set_bind_group(2, &self.lightmap_bg, &[]);
                    pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[fp_light_off]);
                    pass.set_vertex_buffer(0, self.buffers.fp.vertices.buf.slice(0..vbytes));
                    pass.set_index_buffer(
                        self.buffers.fp.indices.buf.slice(0..ibytes),
                        wgpu::IndexFormat::Uint32,
                    );
                    pass.draw_indexed(0..fp_index_count, 0, 0..1);
                    if frame_extras.first_person_glint {
                        // Exact CompareFunction::Equal depth match (depth_bias = 0.0) so glint ONLY
                        // renders on opaque item pixels and never around transparent margins.
                        pass.set_pipeline(&self.pipelines.glint_pipeline);
                        pass.set_bind_group(0, &self.fp_camera_bg, &[]);
                        pass.set_bind_group(1, &self.glint_tex_bg, &[]);
                        pass.set_bind_group(2, &self.glint_uniform_bg, &[]);
                        pass.draw_indexed(0..fp_index_count, 0, 0..1);
                    }
                }
                if fp_extra_index_count > 0 {
                    let vbytes = (self.fp_extra_packed_verts.len()
                        * std::mem::size_of::<EntityVertex>()) as u64;
                    let ibytes =
                        (self.fp_extra_packed_indices.len() * std::mem::size_of::<u32>()) as u64;
                    pass.set_pipeline(&self.pipelines.entity_pipeline);
                    pass.set_bind_group(0, &self.fp_camera_bg, &[]);
                    pass.set_bind_group(2, &self.lightmap_bg, &[]);
                    pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[fp_light_off]);
                    pass.set_vertex_buffer(0, self.buffers.fp_extra.vertices.buf.slice(0..vbytes));
                    pass.set_index_buffer(
                        self.buffers.fp_extra.indices.buf.slice(0..ibytes),
                        wgpu::IndexFormat::Uint32,
                    );
                    for (tex, range) in &self.fp_extra_draw_cmds {
                        let bg = if *tex == ExtraEntityTexture::FilledMap
                            && let Some(map_id) = frame_extras.first_person_map_id
                        {
                            self.map_cache
                                .get_bg(map_id as u32 as u64)
                                .unwrap_or(&self.filled_map_bg)
                        } else {
                            self.extra_entity_bind_group(*tex)
                        };
                        pass.set_bind_group(1, bg, &[]);
                        pass.draw_indexed(range.clone(), 0, 0..1);
                    }
                }
                if !self.fp_overlay_cmds_scratch.is_empty() {
                    let vbytes = (self.fp_overlay_verts_scratch.len()
                        * std::mem::size_of::<EntityVertex>()) as u64;
                    let ibytes =
                        (self.fp_overlay_indices_scratch.len() * std::mem::size_of::<u32>()) as u64;
                    let overlay_light_off = self
                        .entity_light_uniforms
                        .dynamic_offset(fullbright_unshaded_light_slot);
                    pass.set_pipeline(&self.pipelines.fp_overlay_pipeline);
                    pass.set_bind_group(0, &self.fp_overlay_cam_bg, &[]);
                    pass.set_bind_group(2, &self.fullbright_lightmap_bg, &[]);
                    pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[overlay_light_off]);
                    pass.set_vertex_buffer(0, self.buffers.fp_overlay.vertices.buf.slice(0..vbytes));
                    pass.set_index_buffer(
                        self.buffers.fp_overlay.indices.buf.slice(0..ibytes),
                        wgpu::IndexFormat::Uint32,
                    );
                    for (tex_kind, range) in &self.fp_overlay_cmds_scratch {
                        let bg = match tex_kind {
                            FpOverlayTex::Atlas => &self.atlas_bg,
                            FpOverlayTex::Underwater => &self.underwater_3d_bg,
                        };
                        pass.set_bind_group(1, bg, &[]);
                        pass.draw_indexed(range.clone(), 0, 0..1);
                    }
                }
                pass.set_viewport(
                    0.0,
                    0.0,
                    self.config.width as f32,
                    self.config.height as f32,
                    0.0,
                    1.0,
                );
            }

            // Merged Pass 6: 2D Pre-HUD Tints -> Static Cached HUD -> Overlays & GUI Screens
            // directly inside `world-3d-pass` (depth_compare=Always, depth_write=false) -> ONE SINGLE
            // render pass for 100% of gameplay frames!
            if draw_pre_hud || draw_hud_static || !self.ui_draw_cmds.is_empty() {
                let mut bound_invert = false;
                pass.set_pipeline(&self.pipelines.ui_depth_pipeline);
                if draw_pre_hud {
                    let vbytes =
                        (self.pre_hud_verts.len() * std::mem::size_of::<UiVertex>()) as u64;
                    let ibytes = (self.pre_hud_indices.len() * std::mem::size_of::<u32>()) as u64;
                    pass.set_vertex_buffer(0, self.buffers.pre_hud.vertices.buf.slice(0..vbytes));
                    pass.set_index_buffer(
                        self.buffers.pre_hud.indices.buf.slice(0..ibytes),
                        wgpu::IndexFormat::Uint32,
                    );
                    for cmd in &self.pre_hud_cmds {
                        if cmd.invert_blend != bound_invert {
                            bound_invert = cmd.invert_blend;
                            pass.set_pipeline(if bound_invert {
                                &self.pipelines.crosshair_invert_depth_pipeline
                            } else {
                                &self.pipelines.ui_depth_pipeline
                            });
                        }
                        pass.set_bind_group(0, self.screen_bind_group(cmd.texture), &[]);
                        pass.draw_indexed(cmd.index_range.clone(), 0, 0..1);
                    }
                }
                if draw_hud_static {
                    let vbytes =
                        (self.hud_static_verts.len() * std::mem::size_of::<UiVertex>()) as u64;
                    let ibytes =
                        (self.hud_static_indices.len() * std::mem::size_of::<u32>()) as u64;
                    pass.set_vertex_buffer(0, self.buffers.hud_static.vertices.buf.slice(0..vbytes));
                    pass.set_index_buffer(
                        self.buffers.hud_static.indices.buf.slice(0..ibytes),
                        wgpu::IndexFormat::Uint32,
                    );
                    for cmd in &self.hud_static_cmds {
                        if cmd.invert_blend != bound_invert {
                            bound_invert = cmd.invert_blend;
                            pass.set_pipeline(if bound_invert {
                                &self.pipelines.crosshair_invert_depth_pipeline
                            } else {
                                &self.pipelines.ui_depth_pipeline
                            });
                        }
                        pass.set_bind_group(0, self.screen_bind_group(cmd.texture), &[]);
                        pass.draw_indexed(cmd.index_range.clone(), 0, 0..1);
                    }
                }
                if !self.ui_draw_cmds.is_empty() {
                    let vbytes =
                        (self.ui_packed_verts.len() * std::mem::size_of::<UiVertex>()) as u64;
                    let ibytes = (self.ui_packed_indices.len() * std::mem::size_of::<u32>()) as u64;
                    pass.set_vertex_buffer(0, self.buffers.ui.vertices.buf.slice(0..vbytes));
                    pass.set_index_buffer(
                        self.buffers.ui.indices.buf.slice(0..ibytes),
                        wgpu::IndexFormat::Uint32,
                    );
                    for cmd in &self.ui_draw_cmds {
                        if cmd.invert_blend != bound_invert {
                            bound_invert = cmd.invert_blend;
                            pass.set_pipeline(if bound_invert {
                                &self.pipelines.crosshair_invert_depth_pipeline
                            } else {
                                &self.pipelines.ui_depth_pipeline
                            });
                        }
                        pass.set_bind_group(0, self.screen_bind_group(cmd.texture), &[]);
                        pass.draw_indexed(cmd.index_range.clone(), 0, 0..1);
                    }
                }
            }
        }

        // Pass 6b: 3D Inventory Player Paper Doll (`GuiInventory.drawEntityOnScreen`)
        if let Some((pd, pd_skin, pd_lit_batches)) = frame_extras.effective_paper_doll()
            && ((!pd.verts.is_empty() && !pd.indices.is_empty())
                || !pd.armor_batches.is_empty()
                || !self.paper_doll_lit_slots_scratch.is_empty())
            && pd.scissor_px[2] > 0
            && pd.scissor_px[3] > 0
            && self.config.width > 0
            && self.config.height > 0
        {
            let ortho = build_paper_doll_ortho(
                self.config.width as f32,
                self.config.height as f32,
                pd.feet_x_px,
                pd.feet_y_px,
                pd.scale_px,
            ) * Mat4::from_rotation_x(pd.body_pitch_deg.to_radians());
            let pd_cam = CameraUniform::new(
                ortho.to_cols_array_2d(),
                [0.0, 1.0, 0.0, 15.5 / 16.0],
                [1000.0, 2000.0, 1.0, 15.5 / 16.0],
                [0.0, 0.0, 0.0, 0.0],
            );
            self.queue
                .write_buffer(&self.paper_doll_cam_buf, 0, bytemuck::bytes_of(&pd_cam));

            let mut all_verts = pd.verts.clone();
            let mut all_indices = pd.indices.clone();
            let steve_end = all_indices.len() as u32;
            let mut armor_ranges: Vec<(ExtraEntityTexture, Range<u32>)> = Vec::new();
            for (tex, av, ai) in &pd.armor_batches {
                if av.is_empty() || ai.is_empty() {
                    continue;
                }
                let base = all_verts.len() as u32;
                let start = all_indices.len() as u32;
                all_verts.extend_from_slice(av);
                all_indices.extend(ai.iter().map(|&idx| idx + base));
                armor_ranges.push((*tex, start..all_indices.len() as u32));
            }
            struct PaperDollLitCmd {
                tex: EntityBatchTexture,
                range: Range<u32>,
                light_slot: u32,
                enchanted: bool,
                translucent: bool,
                additive: bool,
            }
            let mut lit_cmds: Vec<PaperDollLitCmd> =
                Vec::with_capacity(self.paper_doll_lit_slots_scratch.len());
            let mut slot_iter = self.paper_doll_lit_slots_scratch.iter().copied();
            for batch in pd_lit_batches {
                if batch.verts.is_empty() || batch.indices.is_empty() {
                    continue;
                }
                let light_slot = slot_iter.next().unwrap_or(paper_doll_light_slot);
                let base = all_verts.len() as u32;
                let start = all_indices.len() as u32;
                all_verts.extend_from_slice(&batch.verts);
                all_indices.extend(batch.indices.iter().map(|&idx| idx + base));
                lit_cmds.push(PaperDollLitCmd {
                    tex: batch.texture,
                    range: start..all_indices.len() as u32,
                    light_slot,
                    enchanted: batch.enchanted,
                    translucent: batch.translucent || batch.additive,
                    additive: batch.additive,
                });
            }

            let vbytes = (all_verts.len() * std::mem::size_of::<EntityVertex>()) as u64;
            let ibytes = (all_indices.len() * std::mem::size_of::<u32>()) as u64;
            self.buffers.paper_doll.write(&self.device, &self.queue, &all_verts, &all_indices);

            let sc_x = pd.scissor_px[0].min(self.config.width.saturating_sub(1));
            let sc_y = pd.scissor_px[1].min(self.config.height.saturating_sub(1));
            let sc_w = pd.scissor_px[2].min(self.config.width.saturating_sub(sc_x));
            let sc_h = pd.scissor_px[3].min(self.config.height.saturating_sub(sc_y));
            if sc_w > 0 && sc_h > 0 && vbytes > 0 && ibytes > 0 {
                let mut pd_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("inventory-paper-doll-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                let pd_light_off = self
                    .entity_light_uniforms
                    .dynamic_offset(paper_doll_light_slot);
                pd_pass.set_scissor_rect(sc_x, sc_y, sc_w, sc_h);
                pd_pass.set_pipeline(&self.pipelines.paper_doll_pipeline);
                pd_pass.set_bind_group(0, &self.paper_doll_cam_bg, &[]);
                pd_pass.set_bind_group(2, &self.fullbright_lightmap_bg, &[]);
                pd_pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[pd_light_off]);
                pd_pass.set_vertex_buffer(0, self.buffers.paper_doll.vertices.buf.slice(0..vbytes));
                pd_pass.set_index_buffer(
                    self.buffers.paper_doll.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                if steve_end > 0 {
                    let body_skin = pd_skin
                        .unwrap_or(EntityBatchTexture::Mob(MobTextureKey::Steve));
                    pd_pass.set_bind_group(1, self.batch_texture_bind_group(body_skin), &[]);
                    pd_pass.draw_indexed(0..steve_end, 0, 0..1);
                }
                for (tex, range) in armor_ranges {
                    pd_pass.set_bind_group(1, self.extra_entity_bind_group(tex), &[]);
                    pd_pass.draw_indexed(range, 0, 0..1);
                }
                for cmd in lit_cmds {
                    let batch_light_off =
                        self.entity_light_uniforms.dynamic_offset(cmd.light_slot);
                    if cmd.additive {
                        pd_pass.set_pipeline(&self.pipelines.entity_additive_pipeline);
                        pd_pass.set_bind_group(0, &self.paper_doll_cam_bg, &[]);
                        pd_pass.set_bind_group(2, &self.fullbright_lightmap_bg, &[]);
                    } else if cmd.translucent {
                        pd_pass.set_pipeline(&self.pipelines.entity_translucent_pipeline);
                        pd_pass.set_bind_group(0, &self.paper_doll_cam_bg, &[]);
                        pd_pass.set_bind_group(2, &self.fullbright_lightmap_bg, &[]);
                    }
                    pd_pass.set_bind_group(1, self.batch_texture_bind_group(cmd.tex), &[]);
                    pd_pass.set_bind_group(3, &self.entity_light_uniforms.bg, &[batch_light_off]);
                    pd_pass.draw_indexed(cmd.range.clone(), 0, 0..1);
                    if cmd.enchanted && !cmd.translucent {
                        let glint_bg = if is_armor_batch_texture(cmd.tex) {
                            &self.glint_paper_doll_armor_uniform_bg
                        } else {
                            &self.glint_uniform_bg
                        };
                        pd_pass.set_pipeline(&self.pipelines.glint_pipeline);
                        pd_pass.set_bind_group(0, &self.paper_doll_cam_bg, &[]);
                        pd_pass.set_bind_group(1, &self.glint_tex_bg, &[]);
                        pd_pass.set_bind_group(2, glint_bg, &[]);
                        pd_pass.draw_indexed(cmd.range, 0, 0..1);
                        pd_pass.set_pipeline(&self.pipelines.paper_doll_pipeline);
                        pd_pass.set_bind_group(0, &self.paper_doll_cam_bg, &[]);
                        pd_pass.set_bind_group(2, &self.fullbright_lightmap_bg, &[]);
                    } else if cmd.translucent {
                        pd_pass.set_pipeline(&self.pipelines.paper_doll_pipeline);
                        pd_pass.set_bind_group(0, &self.paper_doll_cam_bg, &[]);
                        pd_pass.set_bind_group(2, &self.fullbright_lightmap_bg, &[]);
                    }
                }
            }
        }

        // Pass 6b2: 3D Enchanting Table `ModelBook` (`GuiEnchantment.java:81-137`)
        if let Some(book) = frame_extras.gui_3d_book.as_ref()
            && !book.verts.is_empty()
            && !book.indices.is_empty()
            && book.scissor_px[2] > 0
            && book.scissor_px[3] > 0
            && self.config.width > 0
            && self.config.height > 0
        {
            let book_proj = build_gui_3d_book_proj(
                self.config.width as f32,
                self.config.height as f32,
                book.center_x_px,
                book.center_y_px,
                book.scale,
            );
            let book_cam = CameraUniform::new(
                book_proj.to_cols_array_2d(),
                [0.0, 0.0, 3.2, 15.5 / 16.0],
                [1000.0, 2000.0, 1.0, 15.5 / 16.0],
                [0.0, 0.0, 0.0, 0.0],
            );
            self.queue.write_buffer(
                &self.gui_book_cam_buf,
                0,
                bytemuck::bytes_of(&book_cam),
            );

            let vbytes = (book.verts.len() * std::mem::size_of::<EntityVertex>()) as u64;
            let ibytes = (book.indices.len() * std::mem::size_of::<u32>()) as u64;
            self.buffers.gui_book.write(&self.device, &self.queue, &book.verts, &book.indices);

            let sc_x = book.scissor_px[0].min(self.config.width.saturating_sub(1));
            let sc_y = book.scissor_px[1].min(self.config.height.saturating_sub(1));
            let sc_w = book.scissor_px[2].min(self.config.width.saturating_sub(sc_x));
            let sc_h = book.scissor_px[3].min(self.config.height.saturating_sub(sc_y));
            if sc_w > 0 && sc_h > 0 && vbytes > 0 && ibytes > 0 {
                let mut book_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("gui-3d-book-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                let book_light_off = self
                    .entity_light_uniforms
                    .dynamic_offset(paper_doll_light_slot);
                book_pass.set_scissor_rect(sc_x, sc_y, sc_w, sc_h);
                book_pass.set_pipeline(&self.pipelines.paper_doll_pipeline);
                book_pass.set_bind_group(0, &self.gui_book_cam_bg, &[]);
                book_pass.set_bind_group(
                    1,
                    self.extra_entity_bind_group(ExtraEntityTexture::EnchantingBook),
                    &[],
                );
                book_pass.set_bind_group(2, &self.fullbright_lightmap_bg, &[]);
                book_pass.set_bind_group(
                    3,
                    &self.entity_light_uniforms.bg,
                    &[book_light_off],
                );
                book_pass.set_vertex_buffer(0, self.buffers.gui_book.vertices.buf.slice(0..vbytes));
                book_pass.set_index_buffer(
                    self.buffers.gui_book.indices.buf.slice(0..ibytes),
                    wgpu::IndexFormat::Uint32,
                );
                book_pass.draw_indexed(0..book.indices.len() as u32, 0, 0..1);
            }
        }

        // Pass 6c: Post-Paper-Doll 2D overlay (cursor dragged item + hover tooltip drawn ON TOP of Pass 6b)
        if !self.post_doll_draw_cmds.is_empty() {
            let vbytes =
                (self.post_doll_packed_verts.len() * std::mem::size_of::<UiVertex>()) as u64;
            let ibytes = (self.post_doll_packed_indices.len() * std::mem::size_of::<u32>()) as u64;

            let mut post_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post-paper-doll-overlay-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            post_pass.set_pipeline(&self.pipelines.ui_pipeline);
            post_pass.set_vertex_buffer(0, self.buffers.post_doll.vertices.buf.slice(0..vbytes));
            post_pass.set_index_buffer(
                self.buffers.post_doll.indices.buf.slice(0..ibytes),
                wgpu::IndexFormat::Uint32,
            );

            for cmd in &self.post_doll_draw_cmds {
                post_pass.set_bind_group(0, self.screen_bind_group(cmd.texture), &[]);
                post_pass.draw_indexed(cmd.index_range.clone(), 0, 0..1);
            }
        }

        // Real GPU framebuffer PNG screenshot or in-memory headless RGBA readback!
        let want_readback = (frame_extras.take_screenshot || capture_rgba_in_memory)
            && (self.surface_copy_src || use_vk_fallback_present);
        let mut capture_buf: Option<(wgpu::Buffer, FramebufferCaptureLayout)> = None;
        if want_readback {
            let src_texture: Option<&wgpu::Texture> = if let Some(ref f) = surface_frame {
                Some(&f.texture)
            } else if use_vk_fallback_present {
                self.vk_fallback_color.as_ref().map(|(t, _, _, _)| t)
            } else {
                self.offscreen_color.as_ref().map(|(t, _, _, _)| t)
            };
            let layout = FramebufferCaptureLayout::new(self.config.width, self.config.height);
            if let Some(src_tex) = src_texture
                && layout.buffer_size > 0
            {
                let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("f2-screenshot-staging"),
                    size: layout.buffer_size,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: src_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &staging,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(layout.padded_bytes_per_row),
                            rows_per_image: Some(self.config.height),
                        },
                    },
                    wgpu::Extent3d {
                        width: self.config.width,
                        height: self.config.height,
                        depth_or_array_layers: 1,
                    },
                );
                capture_buf = Some((staging, layout));
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));

        let mut returned_rgba: Option<Vec<u8>> = None;
        if let Some((staging, layout)) = capture_buf {
            let slice = staging.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
            self.device.poll(wgpu::Maintain::Wait);
            if rx.recv().ok().and_then(Result::ok).is_some() {
                let mapped = slice.get_mapped_range();
                let is_bgra = matches!(
                    self.config.format,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
                );
                if let Ok(mut rgba) =
                    unpad_wgpu_rgba_rows(&mapped, layout.width, layout.height, is_bgra)
                {
                    force_opaque_alpha_in_place(&mut rgba);
                    if frame_extras.take_screenshot {
                        write_frame_screenshot(frame_extras, layout.width, layout.height, &rgba);
                    }
                    if capture_rgba_in_memory {
                        returned_rgba = Some(rgba);
                    }
                }
                drop(mapped);
                staging.unmap();
            }
        }

        let t_pres_start = Instant::now();
        let perf_encode_submit_ns = t_pres_start.duration_since(t_enc_start).as_nanos() as u64;
        drop(surface_view_owned);
        if let Some(frame) = surface_frame {
            frame.present();
        } else if use_vk_fallback_present
            && let Some((_, _, fb_vk_img, fb_vk_view)) = self.vk_fallback_color
            && let Some(ref mut vk) = self.vk_fast
        {
            if let Err(e) = vk.present_fallback_image(
                fb_vk_img,
                fb_vk_view,
                want_readback,
                self.config.width,
                self.config.height,
            ) {
                log::warn!("VkFastRenderer fallback present error: {e}");
            }
        }
        // Any textures uploaded via `queue.write_texture` during this `wgpu` fallback frame were
        // transitioned by `wgpu`'s pass (or wait in `pending_vk_sync_*` for the next hot frame).
        let perf_present_ns = t_pres_start.elapsed().as_nanos() as u64;
        self.last_perf = LiveGpuPerfSample {
            upload_ns: perf_upload_ns,
            cull_ns: perf_cull_ns,
            sync_ns: 0,
            wait_ns: 0,
            acquire_ns: perf_acquire_ns,
            encode_submit_ns: perf_encode_submit_ns,
            present_ns: perf_present_ns,
            hud_rebuilt,
            nametag_rebuilt,
            lit_draws: self.lit_entity_draw_cmds.len() as u32,
            lit_tris: total_lit_entity_index_count / 3,
            gpu_boxes: gpu_box_total_count,
            tag_anchors: frame_extras
                .gpu_nametags
                .as_ref()
                .map(|n| n.anchors.len() as u32)
                .unwrap_or(0),
            ui_draws: (if draw_pre_hud {
                self.pre_hud_cmds.len()
            } else {
                0
            } + if draw_hud_static {
                self.hud_static_cmds.len()
            } else {
                0
            } + self.ui_draw_cmds.len()) as u32,
            solid_cmds: self.solid_slab_draws.iter().map(|d| d.2).sum(),
            cutout_cmds: self.cutout_slab_draws.iter().map(|d| d.2).sum(),
            trans_draws: self.trans_slab_draws.iter().map(|d| d.2).sum(),
            fp_pass: has_fp_pass,
        };
        (stats, returned_rgba)
    }
}
