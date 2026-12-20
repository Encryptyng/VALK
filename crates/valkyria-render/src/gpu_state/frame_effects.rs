//! Block overlays, retained particle instances and nametag geometry.

use super::GpuState;
use crate::camera::{LineVertex, build_selection_box_lines, build_selection_box_lines_aabb};
use crate::mesher::{TerrainVertex, build_crack_overlay_mesh, build_crack_overlay_mesh_bounds};
use crate::types::{FrameExtras, GpuNametagVertex, NametagGlobalsUniform, ParticleGlobalsUniform};
use glam::Mat4;
use valkyria_assets::BlockAtlas;
use valkyria_particles::GpuParticleInstance;
use valkyria_ui::ScreenTexture;

const WGPU_STALE_SELECTION: u8 = 1 << 5;

impl GpuState {
    pub(super) fn prepare_cracks(
        &mut self,
        frame_extras: &FrameExtras,
        atlas: &BlockAtlas,
        crack_bounds: &[([f32; 6], u8)],
        prebuilt_cracks: Option<(&[TerrainVertex], &[u32])>,
        use_vk_fast: bool,
    ) -> u32 {
        // Build & upload block-breaking crack overlays if any (baked JSON quads or exact AABB bounds)
        self.crack_verts.clear();
        self.crack_indices.clear();
        if let Some((pv, pi)) = prebuilt_cracks {
            self.crack_verts.extend_from_slice(pv);
            self.crack_indices.extend_from_slice(pi);
        } else if !crack_bounds.is_empty() {
            for &(bounds, stage) in crack_bounds {
                let (cv, ci) = build_crack_overlay_mesh_bounds(bounds, stage, atlas);
                let base = self.crack_verts.len() as u32;
                self.crack_verts.extend_from_slice(&cv);
                self.crack_indices.extend(ci.into_iter().map(|i| i + base));
            }
        } else {
            for &(pos, stage) in &frame_extras.block_cracks {
                let (cv, ci) = if frame_extras.selected_block == Some(pos)
                    && let Some(bounds) = frame_extras.selected_block_bounds
                {
                    build_crack_overlay_mesh_bounds(bounds, stage, atlas)
                } else {
                    build_crack_overlay_mesh(pos, stage, atlas)
                };
                let base = self.crack_verts.len() as u32;
                self.crack_verts.extend_from_slice(&cv);
                self.crack_indices.extend(ci.into_iter().map(|i| i + base));
            }
        }
        if !self.crack_indices.is_empty() {
            if !use_vk_fast {
                self.buffers
                    .crack
                    .write(&self.device, &self.queue, &self.crack_verts, &self.crack_indices);
            }
            self.crack_indices.len() as u32
        } else {
            0
        }
    }

    pub(super) fn prepare_particles(
        &mut self,
        frame_extras: &FrameExtras,
        use_vk_fast: bool,
    ) -> (Option<ParticleGlobalsUniform>, [(u32, u32); 5], u32) {
        // Versioned GPU-instanced particles (`particle_inst.wgsl`): upload ONLY on 20 TPS version change!
        if let Some(pf) = frame_extras.gpu_particles.as_ref()
            && !pf.instances.is_empty()
        {
            let total_cnt = pf.instances.len();
            if pf.version != self.uploaded_gpu_particles_version {
                if let Some(ref mut vk) = self.vk_fast {
                    vk.update_retained_particles(&pf.instances);
                }
                if !use_vk_fast || self.uploaded_gpu_particles_version == 0 {
                    self.upload_particle_instances(&pf.instances);
                } else {
                    self.uploaded_gpu_particles_count = 0;
                }
                self.uploaded_gpu_particles_version = pf.version;
            } else if !use_vk_fast && self.uploaded_gpu_particles_count != total_cnt {
                self.upload_particle_instances(&pf.instances);
            }
            let glob = ParticleGlobalsUniform {
                cam_right_t: [pf.cam_right[0], pf.cam_right[1], pf.cam_right[2], pf.partial_ticks],
                cam_up_pad: [pf.cam_up[0], pf.cam_up[1], pf.cam_up[2], 0.0],
            };
            if !use_vk_fast {
                self.queue
                    .write_buffer(&self.particle_globals_buf, 0, bytemuck::bytes_of(&glob));
            }
            (Some(glob), pf.layer_ranges, total_cnt as u32)
        } else {
            (None, [(0, 0); 5], 0u32)
        }
    }

    fn upload_particle_instances(&mut self, instances: &[GpuParticleInstance]) {
        let total_cnt = instances.len();
        if total_cnt > self.particle_inst_cap {
            let new_cap = total_cnt.next_power_of_two().max(512);
            self.particle_inst_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particle-inst-ssbo"),
                size: (new_cap * std::mem::size_of::<GpuParticleInstance>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.particle_inst_cap = new_cap;
            self.particle_inst_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("particle-inst-bg"),
                layout: &self.pipelines.particle_inst_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.particle_globals_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.particle_inst_buf.as_entire_binding(),
                    },
                ],
            });
        }
        self.queue
            .write_buffer(&self.particle_inst_buf, 0, bytemuck::cast_slice(instances));
        self.uploaded_gpu_particles_count = total_cnt;
    }

    pub(super) fn prepare_selection(&mut self, frame_extras: &FrameExtras, use_vk_fast: bool) -> bool {
        if let Some(bounds) = frame_extras.selected_block_bounds {
            self.update_selection(bounds.map(f32::to_bits), use_vk_fast, || {
                build_selection_box_lines_aabb(bounds)
            });
        } else if let Some(pos) = frame_extras.selected_block {
            let key = [pos.x as u32, pos.y as u32, pos.z as u32, u32::MAX, 0, 0];
            self.update_selection(key, use_vk_fast, || build_selection_box_lines(pos));
        } else {
            return false;
        }
        true
    }

    fn update_selection(&mut self, key: [u32; 6], use_vk_fast: bool, build: impl FnOnce() -> [LineVertex; 24]) {
        if self.last_selection_key != Some(key) {
            self.last_selection_verts = build();
            self.last_selection_key = Some(key);
            self.wgpu_retained_stale |= WGPU_STALE_SELECTION;
        }
        if !use_vk_fast && (self.wgpu_retained_stale & WGPU_STALE_SELECTION) != 0 {
            self.queue
                .write_buffer(&self.line_vbuf, 0, bytemuck::cast_slice(&self.last_selection_verts));
            self.wgpu_retained_stale &= !WGPU_STALE_SELECTION;
        }
    }

    pub(super) fn prepare_nametags(
        &mut self,
        frame_extras: &FrameExtras,
        use_vk_fast: bool,
        vp: Mat4,
        eff_fov: f32,
    ) -> (bool, bool, Option<NametagGlobalsUniform>) {
        let mut nametag_rebuilt = false;
        // Upload GPU-Projected Retained 3D Nametags (`nametag.wgsl`):
        // Glyph vertices stay resident on GPU (`mesh_version` unchanged -> 0 vertex uploads!);
        // each frame updates only the tiny `[world_x, world_y, world_z, text_alpha]` anchor slice!
        let mut vk_nametag_globals: Option<NametagGlobalsUniform> = None;
        let draw_gpu_nametags = if let Some(tag_frame) = frame_extras.gpu_nametags.as_ref()
            && !tag_frame.anchors.is_empty()
        {
            if tag_frame.mesh_version != self.uploaded_nametag_version {
                nametag_rebuilt = true;
                if !tag_frame.verts.is_empty() && !tag_frame.indices.is_empty() {
                    if let Some(ref mut vk) = self.vk_fast {
                        vk.update_retained_nametag(&tag_frame.verts, &tag_frame.indices);
                    }
                    // Always sync `wgpu`'s retained nametag buffer on the rare rebuild frame
                    // (steady-state frames send empty `verts`/`indices`!) so `wgpu` fallback
                    // frames (opening Inventory/Chest/F2) NEVER slice past `nametag_vbuf.buf`!
                    self.buffers
                        .nametag
                        .write(&self.device, &self.queue, &tag_frame.verts, &tag_frame.indices);
                    self.uploaded_nametag_vbytes =
                        (tag_frame.verts.len() * std::mem::size_of::<GpuNametagVertex>()) as u64;
                    self.uploaded_nametag_ibytes = (tag_frame.indices.len() * std::mem::size_of::<u32>()) as u64;
                    self.uploaded_nametag_cmds.clear();
                    self.uploaded_nametag_cmds.extend(tag_frame.cmds.iter().cloned());
                } else if self.uploaded_nametag_cmds.is_empty() {
                    self.uploaded_nametag_vbytes = 0;
                    self.uploaded_nametag_ibytes = 0;
                    self.uploaded_nametag_cmds.clear();
                    // Do NOT advance `uploaded_nametag_version` on an empty cache-hit frame after a
                    // reset; keep waiting until the client actually sends fresh glyph geometry.
                } else {
                    self.uploaded_nametag_vbytes = 0;
                    self.uploaded_nametag_ibytes = 0;
                    self.uploaded_nametag_cmds.clear();
                    self.uploaded_nametag_version = tag_frame.mesh_version;
                }
                if !tag_frame.verts.is_empty() && !tag_frame.indices.is_empty() {
                    self.uploaded_nametag_version = tag_frame.mesh_version;
                }
                // Ensure any BMP Unicode pages used by nametags are uploaded before draw.
                self.pending_unicode_pages_scratch.clear();
                for cmd in &self.uploaded_nametag_cmds {
                    if let ScreenTexture::FontUnicodePage(page) = cmd.texture
                        && page != 0x04
                        && !self.unicode_page_cache.contains_key(&page)
                        && !self.unicode_page_missing.contains(&page)
                        && !self.pending_unicode_pages_scratch.contains(&page)
                    {
                        self.pending_unicode_pages_scratch.push(page);
                    }
                }
                if !self.pending_unicode_pages_scratch.is_empty() {
                    let pages = std::mem::take(&mut self.pending_unicode_pages_scratch);
                    for &page in &pages {
                        self.ensure_unicode_page_loaded(page);
                    }
                    self.pending_unicode_pages_scratch = pages;
                    self.pending_unicode_pages_scratch.clear();
                }
            }
            if !self.uploaded_nametag_cmds.is_empty() {
                let disp_w = self.config.width.max(1) as f32;
                let disp_h = self.config.height.max(1) as f32;
                let half_fov_tan = (eff_fov.clamp(10.0, 150.0).to_radians() * 0.5).tan().max(1e-4);
                let gui_scale = tag_frame.gui_scale.max(1.0);
                let globals = NametagGlobalsUniform {
                    view_proj: vp.to_cols_array_2d(),
                    screen_params: [
                        2.0 / disp_w,
                        2.0 / disp_h,
                        0.026_666_668 * (disp_h * 0.5) / half_fov_tan,
                        disp_w,
                    ],
                    scale_bounds: [disp_h, 0.05 * gui_scale, 8.0 * gui_scale, 0.0],
                };
                vk_nametag_globals = Some(globals);
                if !use_vk_fast {
                    if tag_frame.anchors.len() > self.nametag_anchors_cap {
                        self.nametag_anchors_cap = tag_frame.anchors.len().next_power_of_two();
                        self.nametag_anchors_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("nametag-anchors-buf"),
                            size: (self.nametag_anchors_cap * std::mem::size_of::<[f32; 4]>()) as u64,
                            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });
                        self.nametag_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("nametag-globals-bg"),
                            layout: &self.pipelines.nametag_bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: self.nametag_globals_buf.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: self.nametag_anchors_buf.as_entire_binding(),
                                },
                            ],
                        });
                        self.last_nametag_anchors_bytes.clear();
                    }
                    let anchor_bytes: &[u8] = bytemuck::cast_slice(&tag_frame.anchors);
                    if self.last_nametag_anchors_bytes.as_slice() != anchor_bytes {
                        self.queue.write_buffer(&self.nametag_anchors_buf, 0, anchor_bytes);
                        self.last_nametag_anchors_bytes.clear();
                        self.last_nametag_anchors_bytes.extend_from_slice(anchor_bytes);
                    }
                    let g_bytes = bytemuck::bytes_of(&globals);
                    let mut g_arr = [0u8; std::mem::size_of::<NametagGlobalsUniform>()];
                    g_arr.copy_from_slice(g_bytes);
                    if self.last_nametag_globals_bytes != Some(g_arr) {
                        self.queue.write_buffer(&self.nametag_globals_buf, 0, g_bytes);
                        self.last_nametag_globals_bytes = Some(g_arr);
                    }
                }
                true
            } else {
                false
            }
        } else {
            false
        };
        (draw_gpu_nametags, nametag_rebuilt, vk_nametag_globals)
    }
}
