//! Per-frame GPU upload/cull orchestration and primary `VkFastRenderer` hot path.

use super::GpuState;
use super::frame_buffers::MeshBuffers;
use super::wgpu_passes::WgpuFallbackFrame;
use crate::camera::{Camera, CameraUniform, Frustum, LineVertex, build_gui_3d_book_proj, build_paper_doll_ortho};
use crate::client_extras::write_frame_screenshot;
use crate::glint_and_fb_capture::{
    GlintUniform, LIGHTMAP_SIZE, LightmapDimension, LightmapParams, force_opaque_alpha_in_place,
};
use crate::gpu_buffers::{FpOverlayTex, compute_block_mip_count};
use crate::mesher::TerrainVertex;
use crate::perf_capture::LiveGpuPerfSample;
use crate::shaderpack;
use crate::types::{
    DEFAULT_FOG_COLOR, DEFAULT_SKY_RGB, EntityBatchTexture, ExtraEntityTexture, FrameExtras, RenderStats,
    is_armor_batch_texture,
};
use crate::ui_batcher::mob_texture_key_index;
use crate::vk_fast;
use glam::{Mat4, Vec3, Vec4};
use valkyria_assets::BlockAtlas;
use valkyria_models::{
    GpuDroppedBlockInstance, GpuEntityBoxInstance, MobTextureKey, held_item_3d::HeldItemTextureKind,
};
use valkyria_particles::ParticleVertex;
use std::time::Instant;

/// Vulkan streams these slices directly during command recording. Only wgpu
/// needs dynamic buffer writes here. Both paths use the same draw counts.
struct MeshUpload<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    use_vk_fast: bool,
}

impl MeshUpload<'_> {
    #[inline]
    fn indexed<V: bytemuck::Pod>(&self, vertices: &[V], indices: &[u32], buffers: &mut MeshBuffers) -> u32 {
        if vertices.is_empty() || indices.is_empty() {
            return 0;
        }
        if !self.use_vk_fast {
            buffers.write(self.device, self.queue, vertices, indices);
        }
        indices.len() as u32
    }
}

impl GpuState {
    pub(crate) fn lost_device(&self) -> bool {
        self.vk_fast.as_ref().is_some_and(|v| v.is_lost())
    }

    pub(super) fn sky_texture(&self, frame_extras: &FrameExtras) -> &crate::gpu_buffers::TexBindGroup {
        match (&frame_extras.panorama, &self.panorama.bg_custom) {
            (Some(current), Some((loaded, bg))) if std::sync::Arc::ptr_eq(current, loaded) => bg,
            _ => &self.end_sky_bg,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render(
        &mut self,
        camera: &Camera,
        frame_extras: &FrameExtras,
        atlas: &BlockAtlas,
        lightmap_override: Option<LightmapParams>,
        entity_light_uv: [f32; 2],
        crack_bounds: &[([f32; 6], u8)],
        prebuilt_cracks: Option<(&[TerrainVertex], &[u32])>,
    ) -> RenderStats {
        self.render_inner(
            camera,
            frame_extras,
            atlas,
            lightmap_override,
            entity_light_uv,
            crack_bounds,
            prebuilt_cracks,
            false,
            false,
        )
        .0
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_inner(
        &mut self,
        camera: &Camera,
        frame_extras: &FrameExtras,
        atlas: &BlockAtlas,
        lightmap_override: Option<LightmapParams>,
        entity_light_uv: [f32; 2],
        crack_bounds: &[([f32; 6], u8)],
        prebuilt_cracks: Option<(&[TerrainVertex], &[u32])>,
        capture_rgba_in_memory: bool,
        force_vk_fast_offscreen: bool,
    ) -> (RenderStats, Option<Vec<u8>>) {
        let t_render_start = Instant::now();
        self.vk_tex_copy_staging.clear();
        self.vk_tex_copy_ops.clear();
        self.vk_buf_copy_staging.clear();
        self.vk_buf_copy_ops.clear();

        if self.config.width == 0 || self.config.height == 0 {
            return (
                RenderStats {
                    visible_chunks: 0,
                    total_chunks: self.loaded_chunk_count(),
                    visible_tris: 0,
                },
                None,
            );
        }
        self.terrain_arena.advance_frame();
        self.quad_arena.advance_frame();
        let vk_fast_live_screenshot = frame_extras.take_screenshot
            && !capture_rgba_in_memory
            && !force_vk_fast_offscreen
            && self
                .vk_fast
                .as_ref()
                .is_some_and(|v| v.has_swapchain() && v.has_shader_pack())
            && frame_extras.main_menu_panorama_timer.is_none()
            && frame_extras.entity_batches.is_empty()
            && frame_extras.extra_entity_batches.is_empty();
        let use_vk_fast = self.vk_fast.is_some()
            && (force_vk_fast_offscreen
                || vk_fast_live_screenshot
                || (self.vk_fast.as_ref().is_some_and(|v| v.has_swapchain())
                    && !capture_rgba_in_memory
                    && !frame_extras.take_screenshot
                    && frame_extras.main_menu_panorama_timer.is_none()
                    && frame_extras.entity_batches.is_empty()
                    && frame_extras.extra_entity_batches.is_empty()));
        // Histories belong to their backend. Never resume stale trails after switching.
        if use_vk_fast {
            self.motion_history = None;
        } else if let Some(vk) = self.vk_fast.as_mut() {
            vk.trail_slot = None;
        }
        if let Some(vsync) = frame_extras.vsync {
            self.set_vsync(vsync);
        }
        if let Some(mipmap_levels) = frame_extras.mipmap_levels {
            let desired_mips = compute_block_mip_count(mipmap_levels).min(self.effective_block_mipmap_cap);
            if desired_mips != self.requested_block_mips {
                self.rebuild_block_atlas_mipmaps(atlas, desired_mips);
            }
        }
        let cam_pos = camera.pos_f32();
        let (default_fog_start, default_fog_end) = match frame_extras.fog_override {
            Some((_, fs, fe)) => (fs, fe),
            None => self.estimate_fog_bounds(cam_pos),
        };
        let aspect = self.config.width as f32 / self.config.height.max(1) as f32;
        let far_plane = (default_fog_end * 1.5).max(512.0);
        let eff_fov = frame_extras.fov_override_deg.unwrap_or(camera.fov_deg);
        let vp = camera.view_proj_with_fx(aspect, far_plane, eff_fov, frame_extras.view_fx_matrix);
        let frustum = Frustum::from_view_proj(vp);
        self.resort_nearest_translucent_chunks_ex(cam_pos.to_array(), &frustum, use_vk_fast);

        let (base_fog_rgb, _base_sky_rgb) = match frame_extras.sky {
            Some(sky) => (sky.fog_rgb, sky.sky_rgb),
            None => (
                [DEFAULT_FOG_COLOR[0], DEFAULT_FOG_COLOR[1], DEFAULT_FOG_COLOR[2]],
                DEFAULT_SKY_RGB,
            ),
        };
        let fog_density = frame_extras.fog_density.max(0.0);
        let (fog_start, fog_end, fog_color) = match frame_extras.fog_override {
            Some((rgb, fs, fe)) => (fs, fe, [rgb[0], rgb[1], rgb[2], fog_density]),
            None => (
                default_fog_start,
                default_fog_end,
                [base_fog_rgb[0], base_fog_rgb[1], base_fog_rgb[2], fog_density],
            ),
        };
        // Drive animated `§k` obfuscated font glyphs (2D UI + 3D world signs) at vanilla 20 TPS.
        let obf_tick = (self.elapsed_secs_f32() * 20.0) as u32;
        valkyria_ui::quad::set_obfuscation_tick(obf_tick);
        valkyria_models::set_sign_obfuscation_tick(obf_tick);

        // Step vanilla 20 TPS torch flicker and upload dynamic 16x16 LightmapTexture189
        let now = Instant::now();
        let render_dt = (now - self.last_render_instant).as_secs_f32().min(0.25);
        self.last_render_instant = now;
        self.torch_flicker_accum += render_dt;
        while self.torch_flicker_accum >= 0.05 {
            self.torch_flicker.tick();
            self.torch_flicker_accum -= 0.05;
        }

        let sun_brightness = frame_extras.sky.map_or(1.0, |s| s.sun_brightness);
        let lm_params = lightmap_override.unwrap_or_else(|| LightmapParams {
            dimension: LightmapDimension::Overworld,
            sun_brightness,
            torch_flicker: self.torch_flicker.value(),
            lightning_flash: false,
            gamma_setting: 0.5,
            night_vision_brightness: 0.0,
            boss_darken_sky: 0.0,
        });
        let lm_key = [
            match lm_params.dimension {
                LightmapDimension::Overworld => 0u32,
                LightmapDimension::Nether => 1u32,
                LightmapDimension::End => 2u32,
            },
            lm_params.sun_brightness.to_bits(),
            lm_params.torch_flicker.to_bits(),
            u32::from(lm_params.lightning_flash),
            lm_params.gamma_setting.to_bits(),
            lm_params.night_vision_brightness.to_bits(),
            lm_params.boss_darken_sky.to_bits(),
        ];
        let use_direct_vk_tex_copy = use_vk_fast && self.vk_tex_sync.is_some();
        if self.last_lightmap_key != Some(lm_key) {
            self.last_lightmap_key = Some(lm_key);
            self.lightmap_cpu.update(&lm_params);
            let lm_bytes = self.lightmap_cpu.as_rgba8();
            if use_direct_vk_tex_copy {
                let byte_offset = self.vk_tex_copy_staging.len();
                self.vk_tex_copy_staging.extend_from_slice(lm_bytes);
                self.vk_tex_copy_ops.push(vk_fast::VkTexCopySpec {
                    dst_image: vk_fast::extract_vk_image(&self.lightmap_texture),
                    mip_level: 0,
                    base_array_layer: 0,
                    x: 0,
                    y: 0,
                    width: LIGHTMAP_SIZE as u32,
                    height: LIGHTMAP_SIZE as u32,
                    byte_offset,
                    byte_len: lm_bytes.len(),
                });
            } else {
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.lightmap_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    lm_bytes,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(4 * LIGHTMAP_SIZE as u32),
                        rows_per_image: Some(LIGHTMAP_SIZE as u32),
                    },
                    wgpu::Extent3d {
                        width: LIGHTMAP_SIZE as u32,
                        height: LIGHTMAP_SIZE as u32,
                        depth_or_array_layers: 1,
                    },
                );
                if self.vk_tex_sync.is_some() {
                    self.pending_vk_sync_2d.push(self.lightmap_bg.bg.clone());
                }
            }
        }

        let [entity_lm_u, entity_lm_v] = entity_light_uv;
        // The cinematic lake encodes flame and reflection parameters in the entity
        // attributes. Only its dedicated material shader understands those vertices.
        let shaders_active = use_vk_fast && frame_extras.cinematic_lights.is_none()
            && self.vk_fast.as_ref().is_some_and(|v| v.has_shader_pack());
        let post = frame_extras.world_post_process(crate::hardware::weak_gpu_mode_env());
        let inline_grade = if post.inline_grade
            && frame_extras.main_menu_panorama_timer.is_none()
            && !shaders_active
        {
            Some(crate::post_process::affine_color_grade(frame_extras.world_blur))
        } else {
            None
        };
        let tile_sz = self.atlas_array_lut.tile_size.max(1) as f32;
        let world_clear_rgb = match inline_grade {
            Some((gr, gg, gb)) => crate::post_process::apply_affine_grade_rgb(
                [fog_color[0], fog_color[1], fog_color[2]],
                gr,
                gg,
                gb,
            ),
            None => [fog_color[0], fog_color[1], fog_color[2]],
        };
        let uniform = CameraUniform::new(
            vp.to_cols_array_2d(),
            [cam_pos.x, cam_pos.y, cam_pos.z, entity_lm_v],
            [fog_start, fog_end, sun_brightness, entity_lm_u],
            fog_color,
        )
        .with_tile_and_grade(tile_sz, inline_grade)
        .with_partial_ticks(frame_extras.partial_ticks)
        .with_world_min_section_y(self.world_min_section_y);
        if !use_vk_fast {
            let bytes = bytemuck::bytes_of(&uniform);
            let mut arr = [0u8; std::mem::size_of::<CameraUniform>()];
            arr.copy_from_slice(bytes);
            if self.last_camera_bytes != Some(arr) {
                self.queue.write_buffer(&self.camera_buf, 0, bytes);
                self.last_camera_bytes = Some(arr);
            }
        }

        self.upload_frame_textures(frame_extras, use_direct_vk_tex_copy);
        let upload = MeshUpload {
            device: &self.device,
            queue: &self.queue,
            use_vk_fast,
        };

        let world_border_index_count = upload.indexed(
            &frame_extras.world_border_verts,
            &frame_extras.world_border_indices,
            &mut self.buffers.world_border,
        );
        let debug_line_count = if !frame_extras.debug_line_verts.is_empty() {
            if !use_vk_fast {
                self.buffers.debug_lines.write(
                    &self.device,
                    &self.queue,
                    bytemuck::cast_slice(&frame_extras.debug_line_verts),
                );
            }
            frame_extras.debug_line_verts.len() as u32
        } else {
            0
        };

        // Upload textured sun, moon, 3D clouds, and falling weather meshes
        let sun_index_count = upload.indexed(
            &frame_extras.sun_verts,
            &frame_extras.sun_indices,
            &mut self.buffers.sun,
        );
        let moon_index_count = upload.indexed(
            &frame_extras.moon_verts,
            &frame_extras.moon_indices,
            &mut self.buffers.moon,
        );
        let mut vk_cloud_cam_uniform: Option<CameraUniform> = None;
        let (cloud_index_count, cloud_vbytes, cloud_ibytes, cloud_uses_gpu_cache) = if frame_extras.clouds_off {
            (0u32, 0u64, 0u64, false)
        } else if frame_extras.cloud_mesh_version != 0 {
            let cloud_changed = frame_extras.cloud_mesh_version != self.uploaded_cloud_version;
            if cloud_changed {
                if !frame_extras.cloud_verts.is_empty() && !frame_extras.cloud_indices.is_empty() {
                    let vb = (frame_extras.cloud_verts.len() * std::mem::size_of::<ParticleVertex>()) as u64;
                    let ib = (frame_extras.cloud_indices.len() * std::mem::size_of::<u32>()) as u64;
                    if let Some(ref mut vk) = self.vk_fast {
                        vk.update_retained_cloud(&frame_extras.cloud_verts, &frame_extras.cloud_indices);
                    }
                    // Always sync `wgpu`'s retained cloud buffer on the rare version-change
                    // frame (subsequent frames omit `cloud_verts`/`cloud_indices`!) so
                    // `wgpu` fallback frames (Inventory/PaperDoll/F2) NEVER slice past buffer end.
                    self.buffers.cloud.write(
                        &self.device,
                        &self.queue,
                        &frame_extras.cloud_verts,
                        &frame_extras.cloud_indices,
                    );
                    self.uploaded_cloud_version = frame_extras.cloud_mesh_version;
                    self.uploaded_cloud_vbytes = vb;
                    self.uploaded_cloud_ibytes = ib;
                    self.uploaded_cloud_index_count = frame_extras.cloud_indices.len() as u32;
                } else {
                    self.uploaded_cloud_version = frame_extras.cloud_mesh_version;
                    self.uploaded_cloud_vbytes = 0;
                    self.uploaded_cloud_ibytes = 0;
                    self.uploaded_cloud_index_count = 0;
                }
            }
            if self.uploaded_cloud_index_count > 0 {
                let off = frame_extras.cloud_offset;
                let tint = frame_extras.cloud_tint_rgb;
                let cloud_vp = vp * Mat4::from_translation(Vec3::new(off[0], off[1], off[2]));
                let cloud_uniform = CameraUniform::new(
                    cloud_vp.to_cols_array_2d(),
                    [cam_pos.x - off[0], cam_pos.y - off[1], cam_pos.z - off[2], tint[0]],
                    [fog_start, fog_end, tint[1], tint[2]],
                    fog_color,
                )
                .with_tile_and_grade(tile_sz, inline_grade);
                vk_cloud_cam_uniform = Some(cloud_uniform);
                if !use_vk_fast {
                    let bytes = bytemuck::bytes_of(&cloud_uniform);
                    let mut arr = [0u8; std::mem::size_of::<CameraUniform>()];
                    arr.copy_from_slice(bytes);
                    if self.last_cloud_cam_bytes != Some(arr) {
                        self.queue.write_buffer(&self.cloud_camera_buf, 0, bytes);
                        self.last_cloud_cam_bytes = Some(arr);
                    }
                }
            }
            (
                self.uploaded_cloud_index_count,
                self.uploaded_cloud_vbytes,
                self.uploaded_cloud_ibytes,
                true,
            )
        } else if !frame_extras.cloud_verts.is_empty() && !frame_extras.cloud_indices.is_empty() {
            self.uploaded_cloud_version = 0;
            if !use_vk_fast {
                self.buffers.cloud.write(
                    &self.device,
                    &self.queue,
                    &frame_extras.cloud_verts,
                    &frame_extras.cloud_indices,
                );
            }
            (
                frame_extras.cloud_indices.len() as u32,
                (frame_extras.cloud_verts.len() * std::mem::size_of::<ParticleVertex>()) as u64,
                (frame_extras.cloud_indices.len() * std::mem::size_of::<u32>()) as u64,
                false,
            )
        } else {
            (0u32, 0u64, 0u64, false)
        };
        let weather_index_count = upload.indexed(
            &frame_extras.weather_verts,
            &frame_extras.weather_indices,
            &mut self.buffers.weather,
        );
        let snow_index_count = upload.indexed(
            &frame_extras.snow_verts,
            &frame_extras.snow_indices,
            &mut self.buffers.snow,
        );
        let end_sky_index_count = upload.indexed(
            &frame_extras.end_sky_verts,
            &frame_extras.end_sky_indices,
            &mut self.buffers.end_sky,
        );
        // Upload sky backdrop (stars, sun, moon) and world sky/weather (3D clouds, rain/snow)
        let sky_backdrop_index_count = upload.indexed(
            &frame_extras.sky_backdrop_verts,
            &frame_extras.sky_backdrop_indices,
            &mut self.buffers.sky_backdrop,
        );
        self.sky_void_line_verts.clear();
        let sky_void_index_count =
            if !frame_extras.sky_void_verts.is_empty() && !frame_extras.sky_void_indices.is_empty() {
                self.sky_void_line_verts
                    .extend(frame_extras.sky_void_verts.iter().map(|v| LineVertex {
                        pos: v.pos,
                        color: v.color,
                    }));
                if !use_vk_fast {
                    self.buffers.sky_void.write(
                        &self.device,
                        &self.queue,
                        &self.sky_void_line_verts,
                        &frame_extras.sky_void_indices,
                    );
                }
                frame_extras.sky_void_indices.len() as u32
            } else {
                0
            };
        let mut vk_star_cam_uniform: Option<CameraUniform> = None;
        let (starfield_index_count, starfield_uses_static_gpu) =
            if !frame_extras.starfield_verts.is_empty() && !frame_extras.starfield_indices.is_empty() {
                if !use_vk_fast {
                    self.buffers.starfield.write(
                        &self.device,
                        &self.queue,
                        &frame_extras.starfield_verts,
                        &frame_extras.starfield_indices,
                    );
                }
                (frame_extras.starfield_indices.len() as u32, false)
            } else if let Some((celestial_angle, star_brightness)) = frame_extras.gpu_starfield
                && star_brightness > 0.0
                && self.static_star_index_count > 0
            {
                let b = star_brightness.clamp(0.0, 1.0);
                let (sin_a, cos_a) = (celestial_angle * std::f32::consts::TAU).sin_cos();
                // Exact 1:1 matrix form of `celestial_rotate`: `[-(y*sin + z*cos), y*cos - z*sin, x] + cam_pos`.
                let celestial_mat = Mat4::from_cols(
                    Vec4::new(0.0, 0.0, 1.0, 0.0),
                    Vec4::new(-sin_a, cos_a, 0.0, 0.0),
                    Vec4::new(-cos_a, -sin_a, 0.0, 0.0),
                    Vec4::new(cam_pos.x, cam_pos.y, cam_pos.z, 1.0),
                );
                let star_uniform = CameraUniform::new(
                    (vp * celestial_mat).to_cols_array_2d(),
                    [0.0; 4],
                    [1000.0, 2000.0, 1.0, 0.0],
                    [b, b, b, b],
                )
                .with_tile_and_grade(tile_sz, inline_grade);
                vk_star_cam_uniform = Some(star_uniform);
                if !use_vk_fast {
                    let bytes = bytemuck::bytes_of(&star_uniform);
                    let mut arr = [0u8; std::mem::size_of::<CameraUniform>()];
                    arr.copy_from_slice(bytes);
                    if self.last_star_cam_bytes != Some(arr) {
                        self.queue.write_buffer(&self.star_camera_buf, 0, bytes);
                        self.last_star_cam_bytes = Some(arr);
                    }
                }
                (self.static_star_index_count, true)
            } else {
                (0, false)
            };
        let sky_world_index_count = upload.indexed(
            &frame_extras.sky_world_verts,
            &frame_extras.sky_world_indices,
            &mut self.buffers.sky_world,
        );

        let crack_index_count = self.prepare_cracks(frame_extras, atlas, crack_bounds, prebuilt_cracks, use_vk_fast);
        let (gpu_particle_globals, gpu_particle_layer_ranges, gpu_particle_total_count) =
            self.prepare_particles(frame_extras, use_vk_fast);
        let upload = MeshUpload {
            device: &self.device,
            queue: &self.queue,
            use_vk_fast,
        };

        // Upload 3D billboard particles if present (exact 36-byte TerrainVertex layout)
        let particle_index_count = upload.indexed(
            &frame_extras.particle_verts,
            &frame_extras.particle_indices,
            &mut self.buffers.particle,
        );
        let particle_sheet_index_count = upload.indexed(
            &frame_extras.particle_sheet_verts,
            &frame_extras.particle_sheet_indices,
            &mut self.buffers.particle_sheet,
        );
        let particle_item_index_count = upload.indexed(
            &frame_extras.particle_item_verts,
            &frame_extras.particle_item_indices,
            &mut self.buffers.particle_item,
        );
        let particle_explosion_index_count = upload.indexed(
            &frame_extras.particle_explosion_verts,
            &frame_extras.particle_explosion_indices,
            &mut self.buffers.particle_explosion,
        );
        let particle_footstep_index_count = upload.indexed(
            &frame_extras.particle_footstep_verts,
            &frame_extras.particle_footstep_indices,
            &mut self.buffers.particle_footstep,
        );
        let shadow_index_count = upload.indexed(
            &frame_extras.shadow_verts,
            &frame_extras.shadow_indices,
            &mut self.buffers.shadow,
        );
        let super::frame_entities::EntityFrame {
            default_entity_light_slot,
            paper_doll_light_slot,
            fullbright_unshaded_light_slot,
            entity_index_count,
            extra_entity_index_count,
            lit_entity_index_count,
            total_lit_entity_index_count,
            lit_entity_total_verts,
            lit_entity_total_indices,
        } = self.prepare_entities(frame_extras, atlas, entity_light_uv, use_vk_fast);

        // Update dedicated enchantment glint uniform buffers once per frame before encoding passes
        // so Pass 3 (world armor/items), Pass 5 (first-person item), and Pass 6b (paper doll) never
        // overwrite each other's uniform buffer before `queue.submit`.
        let gpu_box_plain_count = frame_extras.gpu_entity_boxes.len() as u32;
        let gpu_box_glint_count = frame_extras.gpu_entity_glint_boxes.len() as u32;
        let retained_box_glint_count = frame_extras
            .retained_entity_boxes
            .as_ref()
            .map_or(0, |p| p.glint_count.min(p.boxes.len() as u32));
        let dropped_block_plain_count = frame_extras.gpu_dropped_blocks.len() as u32;
        let dropped_block_glint_count = frame_extras.gpu_dropped_block_glint.len() as u32;
        let dropped_block_total_count = if frame_extras.gpu_dropped_block_uvs.is_empty() {
            0
        } else {
            dropped_block_plain_count + dropped_block_glint_count
        };
        let has_extruded_items = !frame_extras.gpu_extruded_draws.is_empty()
            && !frame_extras.gpu_extruded_instances.is_empty()
            && frame_extras.gpu_extruded_mesh_snapshot.is_some();
        let has_extruded_glint = has_extruded_items
            && frame_extras
                .gpu_extruded_draws
                .iter()
                .any(|d| d.enchanted && d.instance_count > 0);
        let has_world_glint = self.lit_entity_draw_cmds.iter().any(|c| !c.translucent && c.enchanted)
            || gpu_box_glint_count > 0
            || retained_box_glint_count > 0
            || (dropped_block_total_count > 0 && dropped_block_glint_count > 0)
            || has_extruded_glint;
        let has_paper_doll_glint = frame_extras
            .effective_paper_doll_lit_batches()
            .iter()
            .any(|b| b.enchanted);
        let mut vk_glint_item_uniform: Option<[u8; GlintUniform::BYTE_SIZE]> = None;
        let mut vk_glint_world_item_uniform: Option<[u8; GlintUniform::BYTE_SIZE]> = None;
        let mut vk_glint_armor_uniform: Option<[u8; GlintUniform::BYTE_SIZE]> = None;
        let mut vk_glint_pd_armor_uniform: Option<[u8; GlintUniform::BYTE_SIZE]> = None;
        if frame_extras.first_person_glint || has_world_glint || has_paper_doll_glint {
            let raw_ms = self.elapsed_ms();
            let elapsed_ms = frame_extras
                .glint_style
                .map_or(raw_ms, |style| (raw_ms as f64 * style.speed as f64) as u64);
            let glint_key = Some((elapsed_ms, frame_extras.glint_style));
            let styled = |mut uniform: GlintUniform| {
                if let Some(style) = frame_extras.glint_style {
                    style.apply(&mut uniform);
                }
                uniform.to_bytes()
            };
            let entity_age_ticks = (elapsed_ms as f32) * 0.02;
            if frame_extras.first_person_glint || has_paper_doll_glint {
                vk_glint_item_uniform = Some(styled(GlintUniform::for_item(elapsed_ms)));
            }
            if has_world_glint {
                vk_glint_world_item_uniform = Some(styled(GlintUniform::for_world_item(elapsed_ms)));
                vk_glint_armor_uniform = Some(styled(GlintUniform::for_armor(entity_age_ticks)));
            }
            if has_paper_doll_glint {
                let mut pd_armor = GlintUniform::for_armor(entity_age_ticks);
                pd_armor.params[2] = 0.0;
                vk_glint_pd_armor_uniform = Some(styled(pd_armor));
            }
            if !use_vk_fast {
                if (frame_extras.first_person_glint || has_paper_doll_glint) && self.last_glint_item != glint_key {
                    let item_bytes = vk_glint_item_uniform.unwrap();
                    self.queue.write_buffer(&self.glint_uniform_buf, 0, &item_bytes);
                    self.last_glint_item = glint_key;
                }
                if has_world_glint && self.last_glint_world != glint_key {
                    let world_item_bytes = vk_glint_world_item_uniform.unwrap();
                    self.queue
                        .write_buffer(&self.glint_world_item_uniform_buf, 0, &world_item_bytes);
                    let armor_bytes = vk_glint_armor_uniform.unwrap();
                    self.queue.write_buffer(&self.glint_armor_uniform_buf, 0, &armor_bytes);
                    self.last_glint_world = glint_key;
                }
                if has_paper_doll_glint && self.last_glint_pd != glint_key {
                    let pd_armor_bytes = vk_glint_pd_armor_uniform.unwrap();
                    self.queue
                        .write_buffer(&self.glint_paper_doll_armor_uniform_buf, 0, &pd_armor_bytes);
                    self.last_glint_pd = glint_key;
                }
            }
        }

        let super::frame_first_person::FirstPersonFrame {
            fp_extra_index_count,
            fp_index_count,
            fp_visible_indices,
            vk_fp_cam_uniform,
            vk_fp_overlay_cam_uniform,
        } = self.prepare_first_person(frame_extras, atlas, aspect, &uniform, use_vk_fast);

        let draw_selection = self.prepare_selection(frame_extras, use_vk_fast);
        let (draw_gpu_nametags, nametag_rebuilt, vk_nametag_globals) =
            self.prepare_nametags(frame_extras, use_vk_fast, vp, eff_fov);

        let (
            gpu_box_plain_count,
            gpu_box_opaque_count,
            gpu_box_total_count,
            retained_entity_box_count,
            entity_boxes_used_staging,
        ) = self.prepare_entity_boxes(frame_extras, use_vk_fast, gpu_box_plain_count, gpu_box_glint_count);
        let dropped_blocks_used_staging = self.prepare_dropped_blocks(
            frame_extras,
            use_vk_fast,
            dropped_block_total_count,
            dropped_block_glint_count,
        );
        if has_extruded_items {
            self.prepare_extruded_items(frame_extras, use_vk_fast);
        }

        let super::frame_ui::UiFrame {
            draw_pre_hud,
            draw_hud_static,
            hud_rebuilt,
            ui_stream_dynamic_arena,
            vk_ui_uniforms,
        } = self.prepare_ui(frame_extras, use_vk_fast, obf_tick);

        // 16×16×16 sub-chunk VisGraph BFS occlusion + tight-AABB frustum + Early-Z front-to-back culling
        let t_cull_start = Instant::now();
        let perf_upload_ns = t_cull_start.duration_since(t_render_start).as_nanos() as u64;
        let total_chunks = self.loaded_chunk_count();
        let terrain_cull_dist = frame_extras
            .fog_override
            .map(|(_, _, fe)| fe)
            .filter(|&fe| fe.is_finite() && fe >= 32.0);
        let (visible_chunks, terrain_tris) = self.collect_visible_terrain_sections_conservative(
            cam_pos,
            &frustum,
            || {
                let padded_fov = (eff_fov + 2.0).min(172.0);
                let padded_vp =
                    camera.view_proj_with_fx(aspect, far_plane + 16.0, padded_fov, frame_extras.view_fx_matrix);
                Frustum::from_view_proj_padded(padded_vp, 0.50)
            },
            eff_fov,
            terrain_cull_dist,
        );
        if !use_vk_fast && self.supports_mdi && self.indirect_dirty && !self.indirect_cpu.is_empty() {
            self.buffers
                .indirect
                .write(&self.device, &self.queue, bytemuck::cast_slice(&self.indirect_cpu));
            self.indirect_dirty = false;
        }
        let t_acq_start = Instant::now();
        let perf_cull_ns = t_acq_start.duration_since(t_cull_start).as_nanos() as u64;
        let visible_tris = terrain_tris
            + ((entity_index_count
                + extra_entity_index_count
                + total_lit_entity_index_count
                + fp_index_count
                + fp_extra_index_count
                + crack_index_count
                + particle_index_count
                + particle_sheet_index_count
                + particle_item_index_count
                + particle_explosion_index_count
                + particle_footstep_index_count
                + shadow_index_count)
                / 3) as u64
            + (gpu_particle_total_count as u64) * 2;

        let stats = RenderStats {
            visible_chunks,
            total_chunks,
            visible_tris,
        };

        let has_fp_pass = fp_index_count > 0 || fp_extra_index_count > 0 || !self.fp_overlay_cmds_scratch.is_empty();

        // =========================================================================
        // Level 3 Native Raw Vulkan (`ash`) Zero-Validation Hot Path
        // =========================================================================
        if use_vk_fast {
            let t_sync_start = Instant::now();
            self.flush_pending_vk_sync();
            let perf_sync_ns = t_sync_start.elapsed().as_nanos() as u64;

            if self.vk_slab_refs_version != self.chunks_version
                || self.vk_slab_refs_scratch.len() != self.terrain_arena.slabs.len()
                || self.vk_quad_slabs_scratch.len() != self.quad_arena.slabs.len()
            {
                self.vk_slab_refs_scratch.clear();
                for slab in &self.terrain_arena.slabs {
                    self.vk_slab_refs_scratch.push(vk_fast::VkTerrainSlabRef {
                        vertex_buf: slab.vertex_buf.raw_vk,
                        index_buf: slab.index_buf.raw_vk,
                        index_type: if slab.is_u16 {
                            ash::vk::IndexType::UINT16
                        } else {
                            ash::vk::IndexType::UINT32
                        },
                    });
                }
                self.vk_quad_slabs_scratch.clear();
                for slab in &self.quad_arena.slabs {
                    self.vk_quad_slabs_scratch.push(slab.quad_buf.raw_vk);
                }
                self.vk_slab_refs_version = self.chunks_version;
            }
            self.vk_lit_cmds_scratch.clear();
            for cmd in &self.lit_entity_draw_cmds {
                let tex = self.batch_texture_bind_group(cmd.tex).vk_handle();
                self.vk_lit_cmds_scratch.push(vk_fast::VkLitDrawCmd {
                    tex,
                    index_range: cmd.index_range.clone(),
                    vertex_offset: cmd.vertex_offset,
                    is_retained: cmd.is_retained,
                    light_slot: cmd.light_slot,
                    translucent: cmd.translucent,
                    additive: cmd.additive || matches!(cmd.tex, EntityBatchTexture::Extra(e) if e.is_additive_layer()),
                    enchanted: cmd.enchanted,
                    is_armor_glint: is_armor_batch_texture(cmd.tex),
                    cull_backface: cmd.cull_backface,
                    crack_light_slot: cmd.crack_light_slot,
                });
            }
            self.vk_fp_extra_cmds_scratch.clear();
            for (tex, range) in &self.fp_extra_draw_cmds {
                let h = if *tex == ExtraEntityTexture::FilledMap
                    && let Some(map_id) = frame_extras.first_person_map_id
                {
                    self.map_cache
                        .get_bg(map_id as u32 as u64)
                        .unwrap_or(&self.filled_map_bg)
                        .vk_handle()
                } else {
                    self.extra_entity_bind_group(*tex).vk_handle()
                };
                self.vk_fp_extra_cmds_scratch.push(vk_fast::VkFpExtraDrawCmd {
                    tex: h,
                    index_range: range.clone(),
                });
            }
            self.vk_fp_overlay_cmds_scratch.clear();
            for (tex_kind, range) in &self.fp_overlay_cmds_scratch {
                let h = match tex_kind {
                    FpOverlayTex::Atlas => self.atlas_bg.vk_handle(),
                    FpOverlayTex::Underwater => self.underwater_3d_bg.vk_handle(),
                };
                self.vk_fp_overlay_cmds_scratch.push(vk_fast::VkFpOverlayDrawCmd {
                    tex: h,
                    index_range: range.clone(),
                });
            }
            if draw_gpu_nametags {
                let tag_key = (self.uploaded_nametag_version, self.uploaded_nametag_cmds.len());
                if nametag_rebuilt || self.vk_nametag_cmds_key != tag_key {
                    self.vk_nametag_cmds_scratch.clear();
                    for cmd in &self.uploaded_nametag_cmds {
                        self.vk_nametag_cmds_scratch.push(vk_fast::VkNametagDrawCmd {
                            tex: self.screen_bind_group(cmd.texture).vk_handle(),
                            index_range: cmd.index_range.clone(),
                        });
                    }
                    self.vk_nametag_cmds_key = tag_key;
                }
            }
            self.vk_pre_hud_cmds_scratch.clear();
            if draw_pre_hud {
                for cmd in &self.pre_hud_cmds {
                    self.vk_pre_hud_cmds_scratch.push(vk_fast::VkUiDrawCmd {
                        tex: self.screen_bind_group(cmd.texture).vk_handle(),
                        index_range: cmd.index_range.clone(),
                        invert_blend: cmd.invert_blend,
                    });
                }
            }
            if draw_hud_static
                && (hud_rebuilt
                    || !self.vk_hud_static_cmds_valid
                    || self.vk_hud_static_cmds_scratch.len() != self.hud_static_cmds.len())
            {
                self.vk_hud_static_cmds_scratch.clear();
                for cmd in &self.hud_static_cmds {
                    self.vk_hud_static_cmds_scratch.push(vk_fast::VkUiDrawCmd {
                        tex: self.screen_bind_group(cmd.texture).vk_handle(),
                        index_range: cmd.index_range.clone(),
                        invert_blend: cmd.invert_blend,
                    });
                }
                self.vk_hud_static_cmds_valid = true;
            }
            self.vk_ui_cmds_scratch.clear();
            for cmd in &self.ui_draw_cmds {
                self.vk_ui_cmds_scratch.push(vk_fast::VkUiDrawCmd {
                    tex: self.screen_bind_group(cmd.texture).vk_handle(),
                    index_range: cmd.index_range.clone(),
                    invert_blend: cmd.invert_blend,
                });
            }
            self.vk_paper_doll_verts_scratch.clear();
            self.vk_paper_doll_indices_scratch.clear();
            self.vk_paper_doll_cmds_scratch.clear();
            let vk_paper_doll_meta: Option<(CameraUniform, [u32; 4])> = if let Some((
                pd,
                pd_skin,
                pd_lit_batches,
            )) = frame_extras.effective_paper_doll()
                && ((!pd.verts.is_empty() && !pd.indices.is_empty())
                    || !pd.armor_batches.is_empty()
                    || !self.paper_doll_lit_slots_scratch.is_empty())
                && pd.scissor_px[2] > 0
                && pd.scissor_px[3] > 0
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
                if !pd.verts.is_empty() && !pd.indices.is_empty() {
                    let body_skin = pd_skin
                        .unwrap_or(EntityBatchTexture::Mob(MobTextureKey::Steve));
                    let body_tex = self.batch_texture_bind_group(body_skin).vk_handle();
                    self.vk_paper_doll_verts_scratch.extend_from_slice(&pd.verts);
                    self.vk_paper_doll_indices_scratch.extend_from_slice(&pd.indices);
                    self.vk_paper_doll_cmds_scratch.push(vk_fast::VkPaperDollDrawCmd {
                        tex: body_tex,
                        index_range: 0..self.vk_paper_doll_indices_scratch.len() as u32,
                        light_slot: paper_doll_light_slot,
                        enchanted: false,
                        is_armor_glint: false,
                        translucent: false,
                        additive: false,
                    });
                }
                for (tex, av, ai) in &pd.armor_batches {
                    if av.is_empty() || ai.is_empty() {
                        continue;
                    }
                    let base = self.vk_paper_doll_verts_scratch.len() as u32;
                    let start = self.vk_paper_doll_indices_scratch.len() as u32;
                    self.vk_paper_doll_verts_scratch.extend_from_slice(av);
                    self.vk_paper_doll_indices_scratch
                        .extend(ai.iter().map(|&idx| idx + base));
                    let end = self.vk_paper_doll_indices_scratch.len() as u32;
                    let h = self.extra_entity_bind_group(*tex).vk_handle();
                    self.vk_paper_doll_cmds_scratch.push(vk_fast::VkPaperDollDrawCmd {
                        tex: h,
                        index_range: start..end,
                        light_slot: paper_doll_light_slot,
                        enchanted: false,
                        is_armor_glint: false,
                        translucent: false,
                        additive: false,
                    });
                }
                let mut slot_iter = self.paper_doll_lit_slots_scratch.iter().copied();
                for batch in pd_lit_batches {
                    if batch.verts.is_empty() || batch.indices.is_empty() {
                        continue;
                    }
                    let light_slot = slot_iter.next().unwrap_or(paper_doll_light_slot);
                    let base = self.vk_paper_doll_verts_scratch.len() as u32;
                    let start = self.vk_paper_doll_indices_scratch.len() as u32;
                    self.vk_paper_doll_verts_scratch.extend_from_slice(&batch.verts);
                    self.vk_paper_doll_indices_scratch
                        .extend(batch.indices.iter().map(|&idx| idx + base));
                    let end = self.vk_paper_doll_indices_scratch.len() as u32;
                    let h = self.batch_texture_bind_group(batch.texture).vk_handle();
                    self.vk_paper_doll_cmds_scratch.push(vk_fast::VkPaperDollDrawCmd {
                        tex: h,
                        index_range: start..end,
                        light_slot,
                        enchanted: batch.enchanted,
                        is_armor_glint: is_armor_batch_texture(batch.texture),
                        translucent: batch.translucent || batch.additive,
                        additive: batch.additive,
                    });
                }
                if !self.vk_paper_doll_cmds_scratch.is_empty() {
                    Some((pd_cam, pd.scissor_px))
                } else {
                    None
                }
            } else {
                None
            };
            let vk_gui_3d_book = if let Some(book) = frame_extras.gui_3d_book.as_ref()
                && !book.verts.is_empty()
                && !book.indices.is_empty()
                && book.scissor_px[2] > 0
                && book.scissor_px[3] > 0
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
                Some(vk_fast::VkGui3dBookPass {
                    camera_uniform: book_cam,
                    scissor_px: book.scissor_px,
                    tex: self
                        .extra_entity_bind_group(ExtraEntityTexture::EnchantingBook)
                        .vk_handle(),
                    light_slot: paper_doll_light_slot,
                    verts: &book.verts,
                    indices: &book.indices,
                })
            } else {
                None
            };
            self.vk_post_doll_cmds_scratch.clear();
            for cmd in &self.post_doll_draw_cmds {
                self.vk_post_doll_cmds_scratch.push(vk_fast::VkUiDrawCmd {
                    tex: self.screen_bind_group(cmd.texture).vk_handle(),
                    index_range: cmd.index_range.clone(),
                    invert_blend: cmd.invert_blend,
                });
            }

            let fp_tex = if fp_index_count > 0 {
                if let Some(extra_tex) = frame_extras.first_person_extra_texture {
                    if extra_tex == ExtraEntityTexture::FilledMap
                        && let Some(map_id) = frame_extras.first_person_map_id
                    {
                        self.map_cache
                            .get_bg(map_id as u32 as u64)
                            .unwrap_or(&self.filled_map_bg)
                            .vk_handle()
                    } else {
                        self.extra_entity_bind_group(extra_tex).vk_handle()
                    }
                } else {
                    match frame_extras
                        .first_person_texture
                        .unwrap_or(HeldItemTextureKind::SteveArm)
                    {
                        HeldItemTextureKind::SteveArm => {
                            self.mob_skin_bgs[mob_texture_key_index(MobTextureKey::Steve)].vk_handle()
                        }
                        HeldItemTextureKind::BlockAtlas => self.atlas_bg.vk_handle(),
                        HeldItemTextureKind::ItemAtlas => self.item_atlas_3d_bg.vk_handle(),
                    }
                }
            } else {
                vk_fast::VkTexHandle::null()
            };

            let offscreen_pair = if force_vk_fast_offscreen {
                self.offscreen_color
                    .as_ref()
                    .map(|(_, _, img, view)| (*img, *view))
            } else if vk_fast_live_screenshot {
                if let Some(ref vk) = self.vk_fast {
                    vk.drain_async_present();
                }
                let need_realloc = match self.vk_fallback_color.as_ref() {
                    Some((t, _, _, _)) => t.width() != self.config.width || t.height() != self.config.height,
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
                self.vk_fallback_color.as_ref().map(|(_, _, img, view)| (*img, *view))
            } else {
                None
            };

            let vk_shader_state = if shaders_active {
                let mut st = frame_extras
                    .shader_state
                    .unwrap_or_else(|| shaderpack::vk_pipeline::ShaderFrameState {
                        frame_time: render_dt.max(1.0 / 1000.0),
                        frame_time_counter: self.elapsed_secs_f32(),
                        // Title worlds supply a sky but no live session clock.
                        sun_angle: frame_extras.sky.as_ref().map_or(0.25, |sky| {
                            (sky.celestial_angle + 0.25).rem_euclid(1.0)
                        }),
                        sky_color: _base_sky_rgb,
                        fog_color: [fog_color[0], fog_color[1], fog_color[2]],
                        fog_start,
                        fog_end,
                        fog_density,
                        ..shaderpack::vk_pipeline::ShaderFrameState::default()
                    });
                // Always lock shaderpack camera + view FX (bobbing/hurt/nausea) to the exact live
                // `camera` / `eff_fov` / `far_plane` / `view_fx_matrix` so 3D world, nametags,
                // and first-person hand can NEVER desync or bounce relative to each other!
                st.camera_pos = [cam_pos.x, cam_pos.y, cam_pos.z];
                st.camera_yaw_rad = camera.yaw;
                st.camera_pitch_rad = camera.pitch;
                st.view_fx = frame_extras.view_fx_matrix.unwrap_or(Mat4::IDENTITY);
                st.fov_deg = eff_fov.clamp(10.0, 150.0);
                st.near = 0.05;
                st.far = far_plane.max(256.0);
                st.atlas_size = [self.atlas_texture.width() as f32, self.atlas_texture.height() as f32];
                st.partial_ticks = frame_extras.partial_ticks;
                Some(st)
            } else {
                None
            };

            let shadow_cull_params = self.vk_fast.as_ref().and_then(|v| v.shader_shadow_params());
            let shadow_cull_dist = shadow_cull_params.map(|(d, _)| d);
            if let (Some((sdist, sun_path_rot)), Some(st)) = (shadow_cull_params, &vk_shader_state) {
                let sun_rad = st.sun_angle * std::f32::consts::TAU;
                let path_rot = sun_path_rot.to_radians();
                let sun_world = Vec3::new(
                    sun_rad.cos(),
                    sun_rad.sin() * path_rot.cos(),
                    -sun_rad.sin() * path_rot.sin(),
                )
                .normalize_or_zero();
                let shadow_light_world = if sun_world.y >= -0.05 { sun_world } else { -sun_world };
                self.collect_shadow_terrain_draws(
                    cam_pos,
                    &frustum,
                    sdist,
                    shadow_light_world,
                    camera.yaw,
                    camera.pitch,
                );
            }

            let (entity_boxes_slice, entity_boxes_glint_slice, entity_boxes_trans_slice): (
                &[GpuEntityBoxInstance],
                &[GpuEntityBoxInstance],
                &[GpuEntityBoxInstance],
            ) = if gpu_box_total_count == 0 {
                (&[], &[], &[])
            } else if entity_boxes_used_staging {
                (&self.entity_box_staging, &[], &[])
            } else {
                (
                    &frame_extras.gpu_entity_boxes,
                    &frame_extras.gpu_entity_glint_boxes,
                    &frame_extras.gpu_entity_translucent_boxes,
                )
            };
            let (dropped_blocks_slice, dropped_blocks_glint_slice): (
                &[GpuDroppedBlockInstance],
                &[GpuDroppedBlockInstance],
            ) = if dropped_block_total_count == 0 {
                (&[], &[])
            } else if dropped_blocks_used_staging {
                (&self.dropped_block_staging, &[])
            } else {
                (&frame_extras.gpu_dropped_blocks, &frame_extras.gpu_dropped_block_glint)
            };
            let nametag_anchors_slice: &[[f32; 4]] = if draw_gpu_nametags {
                frame_extras
                    .gpu_nametags
                    .as_ref()
                    .map(|n| n.anchors.as_slice())
                    .unwrap_or(&[])
            } else {
                &[]
            };

            let hot_frame = vk_fast::VkHotFrame {
                width: self.config.width,
                height: self.config.height,
                clear_rgb: world_clear_rgb,
                camera_uniform: uniform,
                star_camera_uniform: vk_star_cam_uniform,
                cloud_camera_uniform: vk_cloud_cam_uniform,
                fp_camera_uniform: vk_fp_cam_uniform,
                fp_overlay_camera_uniform: vk_fp_overlay_cam_uniform,
                ui_uniform: vk_ui_uniforms,
                nametag_globals: vk_nametag_globals,

                atlas_tex: self.atlas_bg.vk_handle(),
                atlas_cutout_tex: self.atlas_cutout_bg.vk_handle(),
                atlas_array_tex: self.atlas_array_bg.vk_handle(),
                atlas_array_cutout_tex: self.atlas_array_cutout_bg.vk_handle(),
                item_atlas_tex: self.item_atlas_3d_bg.vk_handle(),
                lightmap_tex: self.lightmap_bg.vk_handle(),
                fullbright_lightmap_tex: self.fullbright_lightmap_bg.vk_handle(),
                entity_tex_array: self.entity_tex_array.bg.vk_handle(),
                entity_tex_array_image: self.entity_tex_array.vk_image,
                particles_sheet_tex: self.particles_sheet_bg.vk_handle(),
                explosion_tex: self.explosion_bg.vk_handle(),
                footprint_tex: self.footprint_bg.vk_handle(),
                shadow_tex: self.shadow_bg.vk_handle(),
                sun_tex: self.sun_bg.vk_handle(),
                moon_tex: self.moon_bg.vk_handle(),
                clouds_tex: self.clouds_bg.vk_handle(),
                rain_tex: self.rain_bg.vk_handle(),
                snow_tex: self.snow_bg.vk_handle(),
                end_sky_tex: self.end_sky_bg.vk_handle(),
                custom_panorama: frame_extras.panorama.is_some(),
                forcefield_tex: self.forcefield_bg.vk_handle(),
                glint_tex: self.glint_tex_bg.vk_handle(),

                end_sky_verts: if end_sky_index_count > 0 {
                    &frame_extras.end_sky_verts
                } else {
                    &[]
                },
                end_sky_indices: if end_sky_index_count > 0 {
                    &frame_extras.end_sky_indices
                } else {
                    &[]
                },
                sky_backdrop_verts: if sky_backdrop_index_count > 0 {
                    &frame_extras.sky_backdrop_verts
                } else {
                    &[]
                },
                sky_backdrop_indices: if sky_backdrop_index_count > 0 {
                    &frame_extras.sky_backdrop_indices
                } else {
                    &[]
                },
                sun_verts: if sun_index_count > 0 {
                    &frame_extras.sun_verts
                } else {
                    &[]
                },
                sun_indices: if sun_index_count > 0 {
                    &frame_extras.sun_indices
                } else {
                    &[]
                },
                moon_verts: if moon_index_count > 0 {
                    &frame_extras.moon_verts
                } else {
                    &[]
                },
                moon_indices: if moon_index_count > 0 {
                    &frame_extras.moon_indices
                } else {
                    &[]
                },
                starfield_static_vbuf: self.static_star_vbuf.raw_vk,
                starfield_static_ibuf: self.static_star_ibuf.raw_vk,
                starfield_static_index_count: if starfield_uses_static_gpu {
                    starfield_index_count
                } else {
                    0
                },
                starfield_verts: if starfield_index_count > 0 && !starfield_uses_static_gpu {
                    &frame_extras.starfield_verts
                } else {
                    &[]
                },
                starfield_indices: if starfield_index_count > 0 && !starfield_uses_static_gpu {
                    &frame_extras.starfield_indices
                } else {
                    &[]
                },
                sky_void_verts: if sky_void_index_count > 0 {
                    &self.sky_void_line_verts
                } else {
                    &[]
                },
                sky_void_indices: if sky_void_index_count > 0 {
                    &frame_extras.sky_void_indices
                } else {
                    &[]
                },
                sky_world_verts: if sky_world_index_count > 0 {
                    &frame_extras.sky_world_verts
                } else {
                    &[]
                },
                sky_world_indices: if sky_world_index_count > 0 {
                    &frame_extras.sky_world_indices
                } else {
                    &[]
                },

                terrain_slabs: &self.vk_slab_refs_scratch,
                quad_slabs: &self.vk_quad_slabs_scratch,
                shared_quad_ibuf: self.shared_quad_ibuf.raw_vk,
                indirect_cmds: &self.indirect_cpu,
                indirect_bounds: &self.indirect_bounds_cpu,
                visible_tris: self.last_vis_tris,
                chunks_version: self.chunks_version,
                greedy_solid_slab_draws: &self.greedy_solid_slab_draws,
                greedy_solid_far_slab_draws: &self.greedy_solid_far_slab_draws,
                solid_slab_draws: &self.solid_slab_draws,
                greedy_cutout_slab_draws: &self.greedy_cutout_slab_draws,
                greedy_cutout_far_slab_draws: &self.greedy_cutout_far_slab_draws,
                cutout_slab_draws: &self.cutout_slab_draws,
                greedy_trans_slab_draws: &self.greedy_trans_slab_draws,
                trans_slab_draws: &self.trans_slab_draws,
                shadow_indirect_cmds: if shadow_cull_dist.is_some() {
                    &self.shadow_indirect_cpu
                } else {
                    &[]
                },
                shadow_solid_slab_draws: if shadow_cull_dist.is_some() {
                    &self.shadow_solid_slab_draws
                } else {
                    &[]
                },
                shadow_cutout_slab_draws: if shadow_cull_dist.is_some() {
                    &self.shadow_cutout_slab_draws
                } else {
                    &[]
                },
                supports_mdi: self.supports_mdi,

                crack_verts: if crack_index_count > 0 { &self.crack_verts } else { &[] },
                crack_indices: if crack_index_count > 0 {
                    &self.crack_indices
                } else {
                    &[]
                },

                retained_entity_box_count,
                retained_entity_box_glint_start: retained_entity_box_count
                    .saturating_sub(retained_box_glint_count),
                retained_entity_box_glint_count: retained_box_glint_count,
                entity_boxes: entity_boxes_slice,
                entity_boxes_glint: entity_boxes_glint_slice,
                entity_boxes_translucent: entity_boxes_trans_slice,
                entity_box_resolved_layers: if entity_boxes_used_staging {
                    &[]
                } else {
                    &self.entity_box_resolved_layers
                },
                gpu_box_opaque_count,
                gpu_box_glint_start: gpu_box_plain_count,
                gpu_box_glint_count,
                gpu_box_total_count,
                dropped_blocks: dropped_blocks_slice,
                dropped_blocks_glint: dropped_blocks_glint_slice,
                dropped_block_uvs: if dropped_block_total_count > 0 {
                    &frame_extras.gpu_dropped_block_uvs
                } else {
                    &[]
                },
                dropped_block_glint_start: dropped_block_plain_count,
                dropped_block_glint_count,
                dropped_block_total_count,
                extruded_draws: if has_extruded_items {
                    &frame_extras.gpu_extruded_draws
                } else {
                    &[]
                },
                extruded_instances: if has_extruded_items {
                    &frame_extras.gpu_extruded_instances
                } else {
                    &[]
                },
                lit_entity_batches: &frame_extras.lit_entity_batches,
                lit_entity_stream_plan: &self.vk_lit_stream_plan_scratch,
                lit_entity_total_verts: if lit_entity_index_count > 0 {
                    lit_entity_total_verts
                } else {
                    0
                },
                lit_entity_total_indices: if lit_entity_index_count > 0 {
                    lit_entity_total_indices
                } else {
                    0
                },
                lit_entity_cmds: &self.vk_lit_cmds_scratch,
                entity_light_bytes: &self.entity_light_uniforms.staging,
                entity_light_stride: self.entity_light_uniforms.stride,
                default_entity_light_slot,
                fullbright_unshaded_light_slot,
                glint_item_uniform: vk_glint_item_uniform,
                glint_world_item_uniform: vk_glint_world_item_uniform,
                glint_armor_uniform: vk_glint_armor_uniform,
                glint_paper_doll_armor_uniform: vk_glint_pd_armor_uniform,

                draw_clouds_before_water: cam_pos.y < 128.0,
                cloud_uses_gpu_cache,
                cloud_index_count,
                cloud_dynamic_verts: if cloud_index_count > 0 && !cloud_uses_gpu_cache {
                    &frame_extras.cloud_verts
                } else {
                    &[]
                },
                cloud_dynamic_indices: if cloud_index_count > 0 && !cloud_uses_gpu_cache {
                    &frame_extras.cloud_indices
                } else {
                    &[]
                },

                gpu_particle_globals,
                gpu_particle_layer_ranges,
                particle_verts: if particle_index_count > 0 {
                    &frame_extras.particle_verts
                } else {
                    &[]
                },
                particle_indices: if particle_index_count > 0 {
                    &frame_extras.particle_indices
                } else {
                    &[]
                },
                particle_sheet_verts: if particle_sheet_index_count > 0 {
                    &frame_extras.particle_sheet_verts
                } else {
                    &[]
                },
                particle_sheet_indices: if particle_sheet_index_count > 0 {
                    &frame_extras.particle_sheet_indices
                } else {
                    &[]
                },
                particle_item_verts: if particle_item_index_count > 0 {
                    &frame_extras.particle_item_verts
                } else {
                    &[]
                },
                particle_item_indices: if particle_item_index_count > 0 {
                    &frame_extras.particle_item_indices
                } else {
                    &[]
                },
                particle_explosion_verts: if particle_explosion_index_count > 0 {
                    &frame_extras.particle_explosion_verts
                } else {
                    &[]
                },
                particle_explosion_indices: if particle_explosion_index_count > 0 {
                    &frame_extras.particle_explosion_indices
                } else {
                    &[]
                },
                particle_footstep_verts: if particle_footstep_index_count > 0 {
                    &frame_extras.particle_footstep_verts
                } else {
                    &[]
                },
                particle_footstep_indices: if particle_footstep_index_count > 0 {
                    &frame_extras.particle_footstep_indices
                } else {
                    &[]
                },
                shadow_verts: if shadow_index_count > 0 {
                    &frame_extras.shadow_verts
                } else {
                    &[]
                },
                shadow_indices: if shadow_index_count > 0 {
                    &frame_extras.shadow_indices
                } else {
                    &[]
                },
                weather_verts: if weather_index_count > 0 {
                    &frame_extras.weather_verts
                } else {
                    &[]
                },
                weather_indices: if weather_index_count > 0 {
                    &frame_extras.weather_indices
                } else {
                    &[]
                },
                snow_verts: if snow_index_count > 0 {
                    &frame_extras.snow_verts
                } else {
                    &[]
                },
                snow_indices: if snow_index_count > 0 {
                    &frame_extras.snow_indices
                } else {
                    &[]
                },
                world_border_verts: if world_border_index_count > 0 {
                    &frame_extras.world_border_verts
                } else {
                    &[]
                },
                world_border_indices: if world_border_index_count > 0 {
                    &frame_extras.world_border_indices
                } else {
                    &[]
                },

                selection_lines: if draw_selection {
                    Some(&self.last_selection_verts)
                } else {
                    None
                },
                debug_lines: if debug_line_count > 0 {
                    &frame_extras.debug_line_verts
                } else {
                    &[]
                },

                nametag_anchors: nametag_anchors_slice,
                nametag_cmds: if draw_gpu_nametags {
                    &self.vk_nametag_cmds_scratch
                } else {
                    &[]
                },

                fp_verts: if fp_index_count > 0 {
                    &frame_extras.first_person_verts
                } else {
                    &[]
                },
                fp_indices: if fp_index_count > 0 {
                    fp_visible_indices.as_deref().unwrap_or(&frame_extras.first_person_indices)
                } else {
                    &[]
                },
                fp_tex,
                fp_glint: frame_extras.first_person_glint,
                fp_translucent: frame_extras.first_person_translucent,
                fp_extra_verts: if fp_extra_index_count > 0 {
                    &self.fp_extra_packed_verts
                } else {
                    &[]
                },
                fp_extra_indices: if fp_extra_index_count > 0 {
                    &self.fp_extra_packed_indices
                } else {
                    &[]
                },
                fp_extra_cmds: &self.vk_fp_extra_cmds_scratch,
                fp_overlay_verts: if !self.fp_overlay_cmds_scratch.is_empty() {
                    &self.fp_overlay_verts_scratch
                } else {
                    &[]
                },
                fp_overlay_indices: if !self.fp_overlay_cmds_scratch.is_empty() {
                    &self.fp_overlay_indices_scratch
                } else {
                    &[]
                },
                fp_overlay_cmds: &self.vk_fp_overlay_cmds_scratch,

                pre_hud_cmds: &self.vk_pre_hud_cmds_scratch,
                pre_hud_dynamic_verts: if draw_pre_hud { &self.pre_hud_verts } else { &[] },
                pre_hud_dynamic_indices: if draw_pre_hud { &self.pre_hud_indices } else { &[] },
                hud_static_cmds: if draw_hud_static {
                    &self.vk_hud_static_cmds_scratch
                } else {
                    &[]
                },
                ui_cmds: &self.vk_ui_cmds_scratch,
                ui_dynamic_verts: if ui_stream_dynamic_arena && !self.ui_draw_cmds.is_empty() {
                    &self.ui_packed_verts
                } else {
                    &[]
                },
                ui_dynamic_indices: if ui_stream_dynamic_arena && !self.ui_draw_cmds.is_empty() {
                    &self.ui_packed_indices
                } else {
                    &[]
                },
                paper_doll: vk_paper_doll_meta.map(|(camera_uniform, scissor_px)| vk_fast::VkPaperDollPass {
                    camera_uniform,
                    scissor_px,
                    verts: &self.vk_paper_doll_verts_scratch,
                    indices: &self.vk_paper_doll_indices_scratch,
                    cmds: &self.vk_paper_doll_cmds_scratch,
                }),
                gui_3d_book: vk_gui_3d_book,
                post_doll_cmds: &self.vk_post_doll_cmds_scratch,
                post_doll_verts: if !self.vk_post_doll_cmds_scratch.is_empty() {
                    &self.post_doll_packed_verts
                } else {
                    &[]
                },
                post_doll_indices: if !self.vk_post_doll_cmds_scratch.is_empty() {
                    &self.post_doll_packed_indices
                } else {
                    &[]
                },
                tex_copy_staging: &self.vk_tex_copy_staging,
                tex_copies: &self.vk_tex_copy_ops,
                buf_copy_staging: &self.vk_buf_copy_staging,
                buf_copies: &self.vk_buf_copy_ops,
                shader_state: vk_shader_state.as_ref(),
                world_min_section_y: self.world_min_section_y,
                menu_focus: post.menu_focus,
                motion_retention: frame_extras.motion_retention,
                world_blur: frame_extras.world_blur,
                grade_extra: frame_extras.grade_extra,
                hud_blurs: &frame_extras.hud_blurs,
                anti_aliasing: post.filter_pass && frame_extras.main_menu_panorama_timer.is_none(),
            };

            let vk = self.vk_fast.as_mut().unwrap();
            let vk_res = vk.render_hot_frame(&hot_frame, offscreen_pair);
            let mut returned_rgba: Option<Vec<u8>> = None;
            let timings = match vk_res {
                Ok(t) => {
                    if (capture_rgba_in_memory || vk_fast_live_screenshot)
                        && let Some((off_img, off_view)) = offscreen_pair
                        && let Ok(mut raw) = vk.readback_offscreen_rgba(off_img, self.config.width, self.config.height)
                    {
                        if matches!(
                            self.config.format,
                            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
                        ) {
                            for px in raw.chunks_exact_mut(4) {
                                px.swap(0, 2);
                            }
                        }
                        force_opaque_alpha_in_place(&mut raw);
                        if vk_fast_live_screenshot {
                            write_frame_screenshot(frame_extras, self.config.width, self.config.height, &raw);
                            let _ = vk.present_fallback_image(
                                off_img,
                                off_view,
                                true,
                                self.config.width,
                                self.config.height,
                            );
                        }
                        if capture_rgba_in_memory {
                            returned_rgba = Some(raw);
                        }
                    }
                    t
                }
                Err(e) => {
                    if e.contains("DEVICE_LOST") {
                        vk.mark_lost();
                    }
                    log::warn!("VkFastRenderer frame error: {e}");
                    vk_fast::VkFastTimings {
                        wait_ns: 0,
                        upload_ns: 0,
                        acquire_ns: 0,
                        encode_submit_ns: 0,
                        present_ns: 0,
                    }
                }
            };

            self.last_perf = LiveGpuPerfSample {
                upload_ns: perf_upload_ns + timings.upload_ns,
                cull_ns: perf_cull_ns,
                sync_ns: perf_sync_ns,
                wait_ns: timings.wait_ns,
                acquire_ns: timings.acquire_ns,
                encode_submit_ns: timings.encode_submit_ns,
                present_ns: timings.present_ns,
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
                ui_draws: (if draw_pre_hud { self.pre_hud_cmds.len() } else { 0 }
                    + if draw_hud_static { self.hud_static_cmds.len() } else { 0 }
                    + self.ui_draw_cmds.len()) as u32,
                solid_cmds: self
                    .solid_slab_draws
                    .iter()
                    .chain(self.greedy_solid_slab_draws.iter())
                    .chain(self.greedy_solid_far_slab_draws.iter())
                    .map(|d| d.2)
                    .sum(),
                cutout_cmds: self
                    .cutout_slab_draws
                    .iter()
                    .chain(self.greedy_cutout_slab_draws.iter())
                    .chain(self.greedy_cutout_far_slab_draws.iter())
                    .map(|d| d.2)
                    .sum(),
                trans_draws: self.trans_slab_draws.iter().map(|d| d.2).sum::<u32>()
                    + self.greedy_trans_slab_draws.iter().map(|d| d.2).sum::<u32>(),
                fp_pass: has_fp_pass,
            };
            return (stats, returned_rgba);
        }

        self.render_wgpu_fallback_pass(WgpuFallbackFrame {
            frame_extras,
            post,
            capture_rgba_in_memory,
            cam_pos,
            fog_color,
            clear_rgb: world_clear_rgb,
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
            gpu_box_glint_count: if use_vk_fast {
                gpu_box_glint_count
            } else {
                gpu_box_glint_count + retained_box_glint_count
            },
            gpu_box_opaque_count,
            gpu_box_total_count,
            dropped_block_plain_count,
            dropped_block_glint_count,
            dropped_block_total_count,
            fp_extra_index_count,
            fp_index_count,
        })
    }
}
