//! GPU chunk arena uploads, texture layout sync, mipmap rebuilds, unicode page loading, and hot-reload.

use valkyria_assets::{
    BlockAtlas, RgbaTexture, TextureMcmeta,
    extra_textures::{UnicodeFontAssets, load_texture_mcmeta_from_assets},
};
use valkyria_core::ChunkPos;
use valkyria_models::MobTextureKey;

use crate::glint_and_fb_capture::ENCHANTED_ITEM_GLINT_TEXTURE_PATH;
use crate::gpu_buffers::{
    ArenaSlice, ChunkGpuMesh, QuadArenaSlice, TexBindGroup, TranslucentCpuCache, classify_sampler,
    compute_block_mip_count, pack_terrain_verts,
};
use crate::mesher::{
    self, ChunkMeshData, GpuQuadAtom, MAX_TERRAIN_SECTIONS, SectionDrawMeta, SectionVisibility,
    TerrainVertex,
};
use crate::texture_upload::{
    build_block_atlas_array_resources, fit_rgba_to_size, resolve_custom_skin_init,
    resolve_extra_entity_texture, resolve_mob_skin_texture, select_sampler_for_mcmeta,
    sync_font_metrics_from_resources, try_open_vanilla_archive, upload_rgba_texture,
    upload_rgba_texture_with_handle, upload_rgba_texture_with_mipmaps, vignette_luminance_to_alpha,
    white_1x1,
};
use crate::types::{ExtraEntityTexture, RenderResources};
use crate::ui_batcher::mob_texture_key_name;
use crate::vk_fast;

use super::GpuState;

impl GpuState {
    /// Transition every static/reloaded `wgpu::Texture` into `SHADER_READ_ONLY_OPTIMAL` via a
    /// single 1×1 dummy `wgpu` pass so BOTH GPU hardware and `wgpu-core`'s tracker stay 100% synced.
    pub(crate) fn sync_all_gpu_textures(&mut self) {
        if let Some(ref vk) = self.vk_fast {
            vk.drain_async_present();
        }
        let Some(ref syncer) = self.vk_tex_sync else {
            return;
        };
        let mut bgs_2d: Vec<wgpu::BindGroup> = Vec::with_capacity(160);
        for bg in [
            &self.atlas_bg,
            &self.atlas_cutout_bg,
            &self.item_atlas_3d_bg,
            &self.particles_sheet_bg,
            &self.explosion_bg,
            &self.footprint_bg,
            &self.shadow_bg,
            &self.underwater_3d_bg,
            &self.lightmap_bg,
            &self.fullbright_lightmap_bg,
            &self.sun_bg,
            &self.moon_bg,
            &self.clouds_bg,
            &self.rain_bg,
            &self.snow_bg,
            &self.end_sky_bg,
            &self.forcefield_bg,
            &self.glint_tex_bg,
            &self.filled_map_bg,
            &self.blank_map_bg,
            &self.sign_font_bg,
            &self.dynamic_banner_bg,
            &self.custom_skin_bg,
            &self.custom_cape_bg,
        ] {
            bgs_2d.push(bg.bg.clone());
        }
        if let Some((_, custom)) = &self.panorama.bg_custom {
            bgs_2d.push(custom.bg.clone());
        }
        for bg in &self.panorama.bgs {
            bgs_2d.push(bg.bg.clone());
        }
        for bg in &self.mob_skin_bgs {
            bgs_2d.push(bg.bg.clone());
        }
        for bg in self.extra_entity_bgs.values() {
            bgs_2d.push(bg.bg.clone());
        }
        let bgs_array = [
            self.entity_tex_array.bg.bg.clone(),
            self.atlas_array_bg.bg.clone(),
            self.atlas_array_cutout_bg.bg.clone(),
        ];
        let bgs_ui = self.ui_textures.bind_groups();
        syncer.flush(&self.device, &self.queue, &bgs_2d, &bgs_array, &bgs_ui);
        self.pending_vk_sync_2d.clear();
        self.pending_vk_sync_array.clear();
        self.pending_vk_sync_ui.clear();
        self.pending_vk_wgpu_queue_flush = false;
    }

    pub(crate) fn flush_pending_vk_sync(&mut self) {
        if !self.pending_vk_sync_2d.is_empty()
            || !self.pending_vk_sync_array.is_empty()
            || !self.pending_vk_sync_ui.is_empty()
        {
            if let Some(ref vk) = self.vk_fast {
                vk.drain_async_present();
            }
            if let Some(ref syncer) = self.vk_tex_sync {
                syncer.flush(
                    &self.device,
                    &self.queue,
                    &self.pending_vk_sync_2d,
                    &self.pending_vk_sync_array,
                    &self.pending_vk_sync_ui,
                );
            }
            self.pending_vk_sync_2d.clear();
            self.pending_vk_sync_array.clear();
            self.pending_vk_sync_ui.clear();
            self.pending_vk_wgpu_queue_flush = false;
        } else if self.pending_vk_wgpu_queue_flush {
            if let Some(ref vk) = self.vk_fast {
                vk.drain_async_present();
            }
            self.queue.submit(std::iter::empty());
            self.pending_vk_wgpu_queue_flush = false;
        }
    }

    pub(crate) fn upload_arena_layer(
        &mut self,
        chunk_pos: ChunkPos,
        section_ranges: Option<&[(u8, u32, u32)]>,
        verts: &[TerrainVertex],
        indices: &[u32],
        classes: &[u8],
    ) -> Option<ArenaSlice> {
        if verts.is_empty() || indices.is_empty() {
            return None;
        }
        pack_terrain_verts(
            chunk_pos,
            self.world_min_section_y,
            section_ranges,
            verts,
            indices,
            classes,
            &mut self.upload_pack_verts,
            &mut self.upload_vert_sy_scratch,
        );
        let (slice, used_wgpu) = self.terrain_arena.allocate(
            &self.device,
            &self.queue,
            &self.upload_pack_verts,
            indices,
        );
        if used_wgpu {
            self.pending_vk_wgpu_queue_flush = true;
        }
        slice
    }

    pub(crate) fn upload_quad_atom_layer(&mut self, quads: &[GpuQuadAtom]) -> Option<QuadArenaSlice> {
        if quads.is_empty() {
            return None;
        }
        let (slice, used_wgpu) = self.quad_arena.allocate(
            &self.device,
            &self.queue,
            &self.pipelines.entity_box_storage_bgl,
            quads,
        );
        if used_wgpu {
            self.pending_vk_wgpu_queue_flush = true;
        }
        slice
    }

    #[inline]
    pub(crate) fn loaded_chunk_count(&self) -> usize {
        self.chunk_slot_map.len()
    }

    pub(crate) fn upload_chunk(&mut self, chunk_pos: ChunkPos, mesh: &ChunkMeshData) {
        if mesh.is_empty() {
            self.remove_chunk(chunk_pos);
            return;
        }
        // Free previous GPU arena spans for this chunk BEFORE allocating replacements so
        // rapid block edits reuse the exact same slab space with zero VRAM growth.
        let existing_slot = self.chunk_slot_map.get(&chunk_pos).copied();
        if let Some(slot) = existing_slot
            && let Some(old) = self.chunk_slots[slot as usize].take()
        {
            if let Some(s) = old.opaque {
                self.terrain_arena.free(s);
            }
            if let Some(s) = old.cutout {
                self.terrain_arena.free(s);
            }
            if let Some(s) = old.greedy_opaque {
                self.quad_arena.free(s);
            }
            if let Some(s) = old.greedy_cutout {
                self.quad_arena.free(s);
            }
            if let Some(s) = old.greedy_trans {
                self.quad_arena.free(s);
            }
            if let Some(s) = old.translucent {
                self.terrain_arena.free(s);
            }
        }

        let has_populated_sections = mesh.sections.iter().any(|s| s.has_geometry);
        let mut op_ranges = [(0u8, 0u32, 0u32); MAX_TERRAIN_SECTIONS];
        let mut op_len = 0usize;
        let mut cu_ranges = [(0u8, 0u32, 0u32); MAX_TERRAIN_SECTIONS];
        let mut cu_len = 0usize;
        if has_populated_sections {
            for (sy, sec) in mesh.sections.iter().enumerate() {
                if sec.opaque_end > sec.opaque_start {
                    op_ranges[op_len] = (sy as u8, sec.opaque_start, sec.opaque_end);
                    op_len += 1;
                }
                if sec.cutout_end > sec.cutout_start {
                    cu_ranges[cu_len] = (sy as u8, sec.cutout_start, sec.cutout_end);
                    cu_len += 1;
                }
            }
        }
        let opaque = self.upload_arena_layer(
            chunk_pos,
            has_populated_sections.then_some(&op_ranges[..op_len]),
            &mesh.opaque_verts,
            &mesh.opaque_indices,
            &mesh.opaque_classes,
        );
        let cutout = self.upload_arena_layer(
            chunk_pos,
            has_populated_sections.then_some(&cu_ranges[..cu_len]),
            &mesh.cutout_verts,
            &mesh.cutout_indices,
            &mesh.cutout_classes,
        );
        let greedy_opaque = self.upload_quad_atom_layer(&mesh.greedy_opaque_quads);
        let greedy_cutout = self.upload_quad_atom_layer(&mesh.greedy_cutout_quads);
        let greedy_trans = self.upload_quad_atom_layer(&mesh.greedy_trans_quads);
        let (translucent, translucent_cpu) =
            if !mesh.trans_verts.is_empty() && !mesh.trans_indices.is_empty() {
                let mut sorted_indices = mesh.trans_indices.clone();
                let mut quads = mesher::build_translucent_quad_centroids(
                    &mesh.trans_verts,
                    &sorted_indices,
                );
                let needs_initial_sort = if let Some(cam_pos) = self.last_trans_sort_cam_pos {
                    let _ = mesher::sort_translucent_quads_by_camera(
                        &mut quads,
                        &mut sorted_indices,
                        cam_pos,
                        &mut self.trans_sort_order_scratch,
                        &mut self.trans_sort_reorder_scratch,
                    );
                    false
                } else {
                    true
                };
                if needs_initial_sort {
                    self.has_unsorted_translucent = true;
                }
                let gpu_slice = self.upload_arena_layer(
                    chunk_pos,
                    None,
                    &mesh.trans_verts,
                    &sorted_indices,
                    &mesh.trans_classes,
                );
                let cpu_cache = TranslucentCpuCache {
                    quads,
                    indices: sorted_indices,
                    needs_initial_sort,
                };
                (gpu_slice, Some(cpu_cache))
            } else {
                (None, None)
            };

        let mut sections = mesh.sections;
        if !has_populated_sections {
            // Synthesize fallback draw metadata for manually constructed test `ChunkMeshData`.
            let bx = (chunk_pos.x * 16) as f32;
            let bz = (chunk_pos.z * 16) as f32;
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for v in mesh
                .opaque_verts
                .iter()
                .chain(mesh.cutout_verts.iter())
                .chain(mesh.trans_verts.iter())
            {
                min_y = min_y.min(v.pos[1]);
                max_y = max_y.max(v.pos[1]);
            }
            let world_min_y = (self.world_min_section_y * 16) as f32;
            let world_max_y =
                ((self.world_min_section_y + MAX_TERRAIN_SECTIONS as i32) * 16) as f32;
            let (y0, y1) = if min_y.is_finite() && max_y.is_finite() {
                (
                    min_y.floor().clamp(world_min_y, world_max_y - 1.0),
                    (max_y.ceil() + 1.0).clamp(world_min_y + 1.0, world_max_y),
                )
            } else {
                (world_min_y, world_max_y)
            };
            let target_sy = ((((y0 + y1) * 0.5).floor() as i32 >> 4) - self.world_min_section_y)
                .clamp(0, (MAX_TERRAIN_SECTIONS - 1) as i32) as usize;
            let op_end = mesh.opaque_indices.len() as u32;
            let cu_end = mesh.cutout_indices.len() as u32;
            sections[target_sy] = SectionDrawMeta {
                opaque_start: 0,
                opaque_end: op_end,
                opaque_dir_bounds: [0, 0, 0, 0, op_end, op_end, op_end, op_end],
                cutout_start: 0,
                cutout_end: cu_end,
                cutout_dir_bounds: [0, 0, 0, 0, cu_end, cu_end, cu_end, cu_end],
                trans_start: 0,
                trans_end: mesh.trans_indices.len() as u32,
                visibility: SectionVisibility::ALL,
                bounds_min: [bx, y0, bz],
                bounds_max: [bx + 16.0, y1, bz + 16.0],
                has_geometry: true,
                ..SectionDrawMeta::default()
            };
        }

        let mut max_nonempty_sy = -1i32;
        let mut min_nonempty_sy = MAX_TERRAIN_SECTIONS as i32;
        for (sy, sec) in sections.iter().enumerate() {
            if sec.has_geometry {
                let sy_i = sy as i32;
                if sy_i < min_nonempty_sy {
                    min_nonempty_sy = sy_i;
                }
                max_nonempty_sy = sy_i;
            }
        }

        let entry = ChunkGpuMesh {
            pos: chunk_pos,
            opaque,
            cutout,
            greedy_opaque,
            greedy_cutout,
            greedy_trans,
            translucent,
            translucent_cpu,
            sections,
            max_nonempty_sy,
            min_nonempty_sy,
            has_populated_sections,
        };
        if let Some(slot) = existing_slot {
            self.chunk_slots[slot as usize] = Some(entry);
        } else if let Some(slot) = self.free_chunk_slots.pop() {
            self.chunk_slots[slot as usize] = Some(entry);
            self.chunk_slot_map.insert(chunk_pos, slot);
        } else {
            let slot = self.chunk_slots.len() as u32;
            self.chunk_slots.push(Some(entry));
            self.chunk_slot_map.insert(chunk_pos, slot);
        }
        self.chunks_version = self.chunks_version.wrapping_add(1);
        self.last_vis_cache = None;
    }

    pub(crate) fn remove_chunk(&mut self, chunk_pos: ChunkPos) -> bool {
        if let Some(slot) = self.chunk_slot_map.remove(&chunk_pos) {
            if let Some(old) = self.chunk_slots[slot as usize].take() {
                if let Some(s) = old.opaque {
                    self.terrain_arena.free(s);
                }
                if let Some(s) = old.cutout {
                    self.terrain_arena.free(s);
                }
                if let Some(s) = old.greedy_opaque {
                    self.quad_arena.free(s);
                }
                if let Some(s) = old.greedy_cutout {
                    self.quad_arena.free(s);
                }
                if let Some(s) = old.greedy_trans {
                    self.quad_arena.free(s);
                }
                if let Some(s) = old.translucent {
                    self.terrain_arena.free(s);
                }
            }
            self.free_chunk_slots.push(slot);
            self.chunks_version = self.chunks_version.wrapping_add(1);
            self.last_vis_cache = None;
            true
        } else {
            false
        }
    }

    pub(crate) fn begin_world(&mut self) {
        if let Some(vk) = &mut self.vk_fast { vk.reset_world(); }
        self.clear_chunks();
        // Mesh versions are local to the session. A new world can start at version 1 again.
        self.uploaded_cloud_version = 0;
        self.uploaded_cloud_index_count = 0;
        self.uploaded_nametag_version = 0;
        self.uploaded_nametag_cmds.clear();
        self.uploaded_gpu_particles_version = 0;
        self.last_hud_version_key = None;
        self.last_hud_cache_key = None;
        self.last_ui_overlay_version = None;
        self.ui_retained_synced = false;
    }

    pub(crate) fn clear_chunks(&mut self) {
        // Wait for all in-flight GPU frames to retire BEFORE reclaiming the terrain arena on
        // full world resets (`/hub`, dimension transfer, server reconnect) so persistently mapped
        // ReBAR slabs can be cleanly recycled without any GPU use-after-free page faults!
        if !self.chunk_slots.is_empty()
            || !self.terrain_arena.deferred_frees.is_empty()
            || !self.quad_arena.deferred_frees.is_empty()
        {
            if let Some(ref vk) = self.vk_fast {
                vk.wait_idle();
            } else {
                let _ = self.device.poll(wgpu::Maintain::Wait);
            }
        }
        for slot in &mut self.chunk_slots {
            if let Some(old) = slot.take() {
                if let Some(s) = old.opaque {
                    self.terrain_arena.free(s);
                }
                if let Some(s) = old.cutout {
                    self.terrain_arena.free(s);
                }
                if let Some(s) = old.greedy_opaque {
                    self.quad_arena.free(s);
                }
                if let Some(s) = old.greedy_cutout {
                    self.quad_arena.free(s);
                }
                if let Some(s) = old.greedy_trans {
                    self.quad_arena.free(s);
                }
                if let Some(s) = old.translucent {
                    self.terrain_arena.free(s);
                }
            }
        }
        self.terrain_arena.reclaim_all_after_gpu_idle();
        self.quad_arena.reclaim_all_after_gpu_idle();
        self.chunk_slots.clear();
        self.free_chunk_slots.clear();
        self.chunk_slot_map.clear();
        self.translucent_slots.clear();
        self.has_unsorted_translucent = false;
        if let Some(ref mut vk) = self.vk_fast {
            vk.reset_hiz_backoff();
        }
        self.chunks_version = self.chunks_version.wrapping_add(1);
        self.last_vis_cache = None;
    }

    /// Rebuild the GPU block atlas texture + bind groups with `desired_mips` mipmap levels (`1..=5`).
    pub(crate) fn rebuild_block_atlas_mipmaps(&mut self, block_atlas: &BlockAtlas, desired_mips: u32) {
        if let Some(ref vk) = self.vk_fast {
            vk.wait_idle();
        }
        let clamped_mips = desired_mips.clamp(1, 5);
        let block_rgba = RgbaTexture {
            width: block_atlas.width,
            height: block_atlas.height,
            rgba: block_atlas.rgba.clone(),
        };
        let (new_atlas_tex, new_atlas_view, new_mips) = upload_rgba_texture_with_mipmaps(
            &self.device,
            &self.queue,
            &block_rgba,
            clamped_mips,
            "mc-189-block-atlas-reloaded",
        );
        self.atlas_texture = new_atlas_tex;
        self.atlas_mip_levels = new_mips;
        self.requested_block_mips = clamped_mips;
        self.atlas_bg = TexBindGroup::new(
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("atlas-bg-reloaded"),
                layout: &self.texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&new_atlas_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.atlas_mipmap_sampler),
                    },
                ],
            }),
            &new_atlas_view,
            vk_fast::VkSamplerKind::AtlasMipmap,
        );
        let new_atlas_mip0_view = self.atlas_texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("mc-189-block-atlas-mip0-view-reloaded"),
            base_mip_level: 0,
            mip_level_count: Some(1),
            ..Default::default()
        });
        self.atlas_cutout_bg = TexBindGroup::new(
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("atlas-cutout-bg-reloaded"),
                layout: &self.texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&new_atlas_mip0_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.nearest_sampler),
                    },
                ],
            }),
            &new_atlas_mip0_view,
            vk_fast::VkSamplerKind::NearestClamp,
        );
        self.ui_textures.block_atlas = TexBindGroup::new(
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ui-bg-block-atlas-reloaded"),
                layout: &self.ui_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.ui_uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&new_atlas_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.nearest_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&self.glint_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.repeat_sampler),
                    },
                ],
            }),
            &new_atlas_view,
            vk_fast::VkSamplerKind::NearestClamp,
        );
        let (new_arr_tex, new_arr_bg, new_arr_cutout_bg, new_arr_lut, new_arr_mips) =
            build_block_atlas_array_resources(
                &self.device,
                &self.queue,
                block_atlas,
                clamped_mips,
                &self.pipelines.entity_box_tex_bgl,
                &self.atlas_array_mipmap_sampler,
            );
        self.atlas_array_texture = new_arr_tex;
        self.atlas_array_bg = new_arr_bg;
        self.atlas_array_cutout_bg = new_arr_cutout_bg;
        self.atlas_array_lut = new_arr_lut;
        self.atlas_array_mip_levels = new_arr_mips;
        if self.vk_tex_sync.is_some() {
            self.pending_vk_sync_2d.push(self.atlas_bg.bg.clone());
            self.pending_vk_sync_2d.push(self.atlas_cutout_bg.bg.clone());
            self.pending_vk_sync_array
                .push(self.atlas_array_bg.bg.clone());
            self.pending_vk_sync_array
                .push(self.atlas_array_cutout_bg.bg.clone());
        }
        if let Some(ref mut vk) = self.vk_fast {
            vk.invalidate_texture_descriptors(
                self.glint_tex_bg.vk_handle().view,
                self.glint_tex_bg.vk_handle().sampler,
            );
        }
    }

    /// Hot-reload the GPU block and item texture atlases (with live mipmap levels) and refresh
    /// both 3D world and 2D UI bind groups without recreating pipelines.
    pub(crate) fn reload_atlases(&mut self, block_atlas: &BlockAtlas, item_atlas: &BlockAtlas) {
        if let Some(ref vk) = self.vk_fast {
            vk.wait_idle();
        }
        self.rebuild_block_atlas_mipmaps(block_atlas, self.requested_block_mips);

        let item_rgba = RgbaTexture {
            width: item_atlas.width,
            height: item_atlas.height,
            rgba: item_atlas.rgba.clone(),
        };
        let (new_item_tex, new_item_view) = upload_rgba_texture_with_handle(
            &self.device,
            &self.queue,
            &item_rgba,
            "mc-189-item-atlas-reloaded",
        );
        self.item_atlas_texture = new_item_tex;
        self.item_atlas_3d_bg = TexBindGroup::new(
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("item-atlas-3d-bg-reloaded"),
                layout: &self.texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&new_item_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.nearest_sampler),
                    },
                ],
            }),
            &new_item_view,
            vk_fast::VkSamplerKind::NearestClamp,
        );
        self.ui_textures.item_atlas = TexBindGroup::new(
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ui-bg-item-atlas-reloaded"),
                layout: &self.ui_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.ui_uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&new_item_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.nearest_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&self.glint_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.repeat_sampler),
                    },
                ],
            }),
            &new_item_view,
            vk_fast::VkSamplerKind::NearestClamp,
        );
        if self.vk_tex_sync.is_some() {
            self.pending_vk_sync_2d.push(self.item_atlas_3d_bg.bg.clone());
        }
    }

    /// Lazy-decode and upload a BMP Unicode font sheet (`unicode_page_XX.png`) on first use.
    ///
    /// Page `0x04` is pre-uploaded in `font_unicode04_bg`; all other pages `0x00..=0xFF` decode
    /// on demand from `unicode_page_pngs` and cache into `unicode_page_cache`. Returns `true`
    /// when a valid page bind group is ready, or `false` when genuinely absent (falls back to
    /// `ui_bg_missing`).
    pub(crate) fn ensure_unicode_page_loaded(&mut self, page: u8) -> bool {
        if page == 0x04 {
            return true;
        }
        if self.unicode_page_cache.contains_key(&page) {
            return true;
        }
        if self.unicode_page_missing.contains(&page) {
            return false;
        }
        let Some(png_bytes) = self.unicode_page_pngs.get(&page) else {
            self.unicode_page_missing.insert(page);
            return false;
        };
        let Some(decoded) = valkyria_assets::reload_snapshot::decode_png_rgba(png_bytes) else {
            self.unicode_page_missing.insert(page);
            return false;
        };
        let tex_label = format!("mc-189-font-unicode-{page:02x}");
        let bg_label = format!("ui-bg-font-unicode-{page:02x}");
        let view = upload_rgba_texture(&self.device, &self.queue, &decoded, &tex_label);
        let glint_sampler = select_sampler_for_mcmeta(
            &self.glint_mcmeta,
            &self.nearest_repeat_sampler,
            &self.nearest_sampler,
            &self.repeat_sampler,
            &self.lightmap_sampler,
        );
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&bg_label),
            layout: &self.ui_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.ui_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.nearest_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.glint_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(glint_sampler),
                },
            ],
        });
        let tbg = TexBindGroup::new(bg, &view, vk_fast::VkSamplerKind::NearestClamp);
        if self.vk_tex_sync.is_some() {
            self.pending_vk_sync_ui.push(tbg.bg.clone());
        }
        self.unicode_page_cache.insert(page, tbg);
        true
    }

    /// Hot-reload ALL GPU textures & bind groups (atlases, 3D block icon atlas, 37 GUI/screen sheets,
    /// fonts, 32 mob skins, 102 extra entity textures incl. armor/chests/signs, environment sky/weather,
    /// particles, and enchantment glint) from a fresh [`RenderResources`] without recreating pipelines.
    pub(crate) fn reload_all_resources(&mut self, resources: &RenderResources) {
        if let Some(ref vk) = self.vk_fast {
            vk.wait_idle();
        }
        let effective_cap = compute_block_mip_count(resources.block_effective_mipmaps);
        self.effective_block_mipmap_cap = effective_cap;
        self.requested_block_mips = effective_cap;
        self.reload_atlases(&resources.block_atlas, &resources.item_atlas);
        sync_font_metrics_from_resources(resources);

        // Clear dynamic GPU caches on pack reload; `session.rs::apply_resource_reload_snapshot`
        // immediately re-queues cached maps & resolved skins so live multiplayer visuals stay crisp.
        self.banner_cache.clear();
        self.skin_cache.clear();
        self.map_cache.clear();
        self.unicode_page_cache.clear();
        self.unicode_page_missing.clear();
        self.last_hud_cache_key = None;
        self.last_hud_version_key = None;
        self.last_ui_overlay_version = None;
        self.ui_retained_synced = false;
        self.ui_overlay_stable_frames = 0;
        self.last_ui_pack_was_hud_only = false;
        self.hud_static_cmds.clear();
        self.vk_hud_static_cmds_valid = false;
        self.vk_hud_static_cmds_scratch.clear();
        self.pre_hud_cmds.clear();
        self.last_pre_hud_verts_bytes.clear();
        self.last_pre_hud_indices_bytes.clear();
        self.uploaded_nametag_version = 0;
        self.uploaded_nametag_cmds.clear();
        self.vk_nametag_cmds_key = (u64::MAX, 0);
        self.vk_nametag_cmds_scratch.clear();

        let mut vanilla_archive = try_open_vanilla_archive();

        // Reload enchantment glint texture + `.png.mcmeta` sampler (`blur`/`clamp`)
        let new_glint_mcmeta = resources.glint_mcmeta.clone().unwrap_or_else(|| {
            vanilla_archive
                .as_mut()
                .map(|a| load_texture_mcmeta_from_assets(a, ENCHANTED_ITEM_GLINT_TEXTURE_PATH))
                .unwrap_or(TextureMcmeta {
                    blur: true,
                    clamp: false,
                    mipmaps: Vec::new(),
                })
        });
        self.glint_mcmeta = new_glint_mcmeta;

        let make_tex_bg = |label: &str, view: &wgpu::TextureView, sampler: &wgpu::Sampler| {
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            });
            let sk = classify_sampler(
                sampler,
                &self.nearest_repeat_sampler,
                &self.lightmap_sampler,
                &self.repeat_sampler,
                &self.atlas_mipmap_sampler,
            );
            TexBindGroup::new(bg, view, sk)
        };
        let glint_sampler_r = select_sampler_for_mcmeta(
            &self.glint_mcmeta,
            &self.nearest_repeat_sampler,
            &self.nearest_sampler,
            &self.repeat_sampler,
            &self.lightmap_sampler,
        );
        let make_ui_bg_with_sampler = |label: &str,
                                       view: &wgpu::TextureView,
                                       tex_sampler: &wgpu::Sampler,
                                       glint: &wgpu::TextureView| {
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.ui_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.ui_uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(tex_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(glint),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(glint_sampler_r),
                    },
                ],
            });
            let sk = classify_sampler(
                tex_sampler,
                &self.nearest_repeat_sampler,
                &self.lightmap_sampler,
                &self.repeat_sampler,
                &self.atlas_mipmap_sampler,
            );
            TexBindGroup::new(bg, view, sk)
        };
        let make_ui_bg = |label: &str, view: &wgpu::TextureView, glint: &wgpu::TextureView| {
            make_ui_bg_with_sampler(label, view, &self.nearest_sampler, glint)
        };

        if let Some(ref extra) = resources.extra_entity_assets {
            let new_glint_view = upload_rgba_texture(
                &self.device,
                &self.queue,
                &extra.special_world.enchanted_item_glint,
                "mc-189-glint-reloaded",
            );
            self.glint_tex_bg = make_tex_bg("glint-tex-bg-reloaded", &new_glint_view, glint_sampler_r);
            self.glint_view = new_glint_view;
        }
        let glint_v = self.glint_view.clone();
        self.ui_icon_cache.rebuild_bind_groups(
            &self.device,
            &self.ui_bgl,
            &self.ui_uniform_buf,
            &self.nearest_sampler,
            &self.lightmap_sampler,
            &glint_v,
            glint_sampler_r,
        );

        // Refresh solid white (ScreenTexture::Solid only) and canonical missing UI bind groups
        let white_v = upload_rgba_texture(&self.device, &self.queue, &white_1x1(), "ui-white-1x1-r");
        self.ui_textures.solid = make_ui_bg("ui-bg-solid-r", &white_v, &glint_v);
        let missing_v = upload_rgba_texture(
            &self.device,
            &self.queue,
            &valkyria_assets::vanilla_missing_texture(),
            "ui-missing-r",
        );
        self.ui_textures.missing = make_ui_bg("ui-bg-missing-r", &missing_v, &glint_v);

        // Reload `ScreenTexture::EntitySign` (`textures/entity/sign.png`)
        let entity_sign_tex =
            resolve_mob_skin_texture(MobTextureKey::Sign, resources, &mut vanilla_archive);
        let entity_sign_v = upload_rgba_texture(
            &self.device,
            &self.queue,
            &entity_sign_tex,
            "ui-entity-sign-r",
        );
        self.ui_textures.entity_sign = make_ui_bg("ui-bg-entity-sign-r", &entity_sign_v, &glint_v);

        // Refresh UI block & item atlas bindings so glint_view stays in sync too
        let block_view = self
            .atlas_texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let item_view = self
            .item_atlas_texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.ui_textures.block_atlas = make_ui_bg("ui-bg-block-atlas-r", &block_view, &glint_v);
        self.ui_textures.item_atlas = make_ui_bg("ui-bg-item-atlas-r", &item_view, &glint_v);

        if let Some(ref icon_tex) = resources.block_icon_atlas {
            let (texture, v) = upload_rgba_texture_with_handle(&self.device, &self.queue, icon_tex, "mc-189-block-icon-r");
            self.block_icon_texture = texture;
            self.ui_textures.block_icon_atlas = make_ui_bg("ui-bg-block-icon-r", &v, &glint_v);
        }

        // Core GUI sheets & fonts + custom skin slot (`textures/entity/steve.png`, HD-capable)
        let widgets_v = upload_rgba_texture(&self.device, &self.queue, &resources.gui_textures.gui_widgets, "gui-widgets-r");
        let icons_v = upload_rgba_texture(&self.device, &self.queue, &resources.gui_textures.gui_icons, "gui-icons-r");
        let font_v = upload_rgba_texture(&self.device, &self.queue, &resources.gui_textures.font_ascii, "font-ascii-r");
        self.ui_textures.widgets = make_ui_bg("ui-bg-widgets-r", &widgets_v, &glint_v);
        self.ui_textures.icons = make_ui_bg("ui-bg-icons-r", &icons_v, &glint_v);
        self.ui_textures.font = make_ui_bg("ui-bg-font-r", &font_v, &glint_v);
        self.sign_font_bg = make_tex_bg("sign-font-bg-r", &font_v, &self.nearest_sampler);

        let custom_skin_init = resolve_custom_skin_init(&resources.gui_textures.skin_steve);
        let (new_custom_skin_tex, new_custom_skin_view) = upload_rgba_texture_with_handle(
            &self.device,
            &self.queue,
            &custom_skin_init,
            "mc-189-dynamic-custom-skin-r",
        );
        self.custom_skin_tex = new_custom_skin_tex;
        self.custom_skin_bg = make_tex_bg(
            "extra-entity-CustomPlayerSkin-r",
            &new_custom_skin_view,
            &self.nearest_sampler,
        );

        if let Some(ref uni) = resources.unicode_font {
            let v = upload_rgba_texture(
                &self.device,
                &self.queue,
                &uni.unicode_page_04,
                "font-unicode04-r",
            );
            self.ui_textures.unicode04 = make_ui_bg("ui-bg-font-u04-r", &v, &glint_v);
            self.unicode_page_pngs = uni.unicode_page_pngs.clone();
        } else {
            if let Some(uni_tex) = resources
                .extra_entity_assets
                .as_ref()
                .and_then(|e| e.extra_gui.get("unicode_page_04"))
            {
                let v = upload_rgba_texture(&self.device, &self.queue, uni_tex, "font-unicode04-r");
                self.ui_textures.unicode04 = make_ui_bg("ui-bg-font-u04-r", &v, &glint_v);
            }
            self.unicode_page_pngs = vanilla_archive
                .as_mut()
                .map(|a| UnicodeFontAssets::load(a).unicode_page_pngs)
                .unwrap_or_default();
        }

        // Core container & menu screens
        let st = &resources.screen_textures;
        let inv_v = upload_rgba_texture(&self.device, &self.queue, &st.inventory, "scr-inv-r");
        let gen54_v = upload_rgba_texture(&self.device, &self.queue, &st.generic_54, "scr-gen54-r");
        let opt_v = upload_rgba_texture(&self.device, &self.queue, &st.options_background, "scr-opt-r");
        let title_v = upload_rgba_texture(&self.device, &self.queue, &st.title_minecraft, "scr-title-r");
        let craft_v = upload_rgba_texture(&self.device, &self.queue, &st.crafting_table, "scr-craft-r");
        let furn_v = upload_rgba_texture(&self.device, &self.queue, &st.furnace, "scr-furn-r");
        let ci_v = upload_rgba_texture(&self.device, &self.queue, &st.creative_items, "scr-ci-r");
        let cs_v = upload_rgba_texture(&self.device, &self.queue, &st.creative_search, "scr-cs-r");
        let ct_v = upload_rgba_texture(&self.device, &self.queue, &st.creative_tabs, "scr-ct-r");
        let cinv_v = upload_rgba_texture(&self.device, &self.queue, &st.creative_inventory, "scr-cinv-r");
        let anvil_v = upload_rgba_texture(&self.device, &self.queue, &st.anvil, "scr-anvil-r");
        let ench_v = upload_rgba_texture(&self.device, &self.queue, &st.enchanting_table, "scr-ench-r");
        let brew_v = upload_rgba_texture(&self.device, &self.queue, &st.brewing_stand, "scr-brew-r");
        let disp_v = upload_rgba_texture(&self.device, &self.queue, &st.dispenser, "scr-disp-r");
        let hop_v = upload_rgba_texture(&self.device, &self.queue, &st.hopper, "scr-hop-r");

        self.ui_textures.inventory = make_ui_bg("ui-bg-inventory-r", &inv_v, &glint_v);
        self.ui_textures.generic_54 = make_ui_bg("ui-bg-generic-54-r", &gen54_v, &glint_v);
        self.ui_textures.options_bg = make_ui_bg("ui-bg-options-bg-r", &opt_v, &glint_v);
        self.ui_textures.title_minecraft = make_ui_bg("ui-bg-title-minecraft-r", &title_v, &glint_v);
        self.ui_textures.crafting_table = make_ui_bg("ui-bg-crafting-table-r", &craft_v, &glint_v);
        self.ui_textures.furnace = make_ui_bg("ui-bg-furnace-r", &furn_v, &glint_v);
        self.ui_textures.creative_items = make_ui_bg("ui-bg-creative-items-r", &ci_v, &glint_v);
        self.ui_textures.creative_search = make_ui_bg("ui-bg-creative-search-r", &cs_v, &glint_v);
        self.ui_textures.creative_tabs = make_ui_bg("ui-bg-creative-tabs-r", &ct_v, &glint_v);
        self.ui_textures.creative_inventory = make_ui_bg("ui-bg-creative-inventory-r", &cinv_v, &glint_v);
        self.ui_textures.anvil = make_ui_bg("ui-bg-anvil-r", &anvil_v, &glint_v);
        self.ui_textures.enchanting_table = make_ui_bg("ui-bg-enchanting-table-r", &ench_v, &glint_v);
        self.ui_textures.brewing_stand = make_ui_bg("ui-bg-brewing-stand-r", &brew_v, &glint_v);
        self.ui_textures.dispenser = make_ui_bg("ui-bg-dispenser-r", &disp_v, &glint_v);
        self.ui_textures.hopper = make_ui_bg("ui-bg-hopper-r", &hop_v, &glint_v);

        // Extra GUI / overlay textures from extra_entity_assets.extra_gui + special_world
        if let Some(ref extra) = resources.extra_entity_assets {
            let reload_extra = |key: &str, dst: &mut TexBindGroup, lbl: &str| {
                if let Some(tex) = extra.extra_gui.get(key) {
                    let v = upload_rgba_texture(&self.device, &self.queue, tex, lbl);
                    *dst = make_ui_bg(lbl, &v, &glint_v);
                }
            };
            reload_extra("villager", &mut self.ui_textures.villager, "ui-bg-villager-r");
            reload_extra("beacon", &mut self.ui_textures.beacon, "ui-bg-beacon-r");
            reload_extra("horse", &mut self.ui_textures.horse, "ui-bg-horse-r");
            reload_extra("book", &mut self.ui_textures.book, "ui-bg-book-r");
            reload_extra("achievement_background", &mut self.ui_textures.achievement_bg, "ui-bg-ach-r");
            reload_extra("stats_icons", &mut self.ui_textures.stats_icons, "ui-bg-stats-r");
            reload_extra("resource_packs", &mut self.ui_textures.resource_packs, "ui-bg-rp-r");
            reload_extra("server_selection", &mut self.ui_textures.server_selection, "ui-bg-ss-r");

            // WorldBorder forcefield, default FilledMap background, and default DynamicBanner base texture
            let ff_v = upload_rgba_texture(
                &self.device,
                &self.queue,
                &extra.special_world.forcefield,
                "mc-189-forcefield-r",
            );
            self.forcefield_bg = make_tex_bg("forcefield-bg-r", &ff_v, &self.repeat_sampler);

            let filled_map_128 = fit_rgba_to_size(&extra.special_world.map_background, 128, 128);
            let (new_filled_map_tex, new_filled_map_view) = upload_rgba_texture_with_handle(
                &self.device,
                &self.queue,
                &filled_map_128,
                "mc-189-dynamic-filled-map-r",
            );
            self.filled_map_tex = new_filled_map_tex;
            self.filled_map_bg = make_tex_bg(
                "extra-entity-FilledMap-r",
                &new_filled_map_view,
                &self.nearest_sampler,
            );

            let banner_base_64 = fit_rgba_to_size(&extra.special_world.banner_base, 64, 64);
            if banner_base_64.width == 64
                && banner_base_64.height == 64
                && banner_base_64.rgba.len() == 64 * 64 * 4
            {
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.dynamic_banner_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &banner_base_64.rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(64 * 4),
                        rows_per_image: Some(64),
                    },
                    wgpu::Extent3d {
                        width: 64,
                        height: 64,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }

        // Misc HUD, font, explosion, footprint, shadow, underwater, unknown_server/pack,
        // spectator_widgets, pumpkinblur, and vignette (WITH luminance-to-alpha!)
        if let Some(ref misc) = resources.misc_hud_textures {
            let exp_v =
                upload_rgba_texture(&self.device, &self.queue, &misc.explosion, "explosion-r");
            self.explosion_bg = make_tex_bg("explosion-bg-r", &exp_v, &self.nearest_sampler);

            let fp_v =
                upload_rgba_texture(&self.device, &self.queue, &misc.footprint, "footprint-r");
            self.footprint_bg = make_tex_bg("footprint-bg-r", &fp_v, &self.nearest_sampler);

            let shadow_sampler_r = select_sampler_for_mcmeta(
                &misc.shadow_mcmeta,
                &self.nearest_repeat_sampler,
                &self.nearest_sampler,
                &self.repeat_sampler,
                &self.lightmap_sampler,
            );
            let sh_v = upload_rgba_texture(&self.device, &self.queue, &misc.shadow, "shadow-r");
            self.shadow_bg = make_tex_bg("shadow-bg-r", &sh_v, shadow_sampler_r);

            let uw_v =
                upload_rgba_texture(&self.device, &self.queue, &misc.underwater, "underwater-r");
            self.underwater_3d_bg = make_tex_bg("uw-3d-bg-r", &uw_v, &self.repeat_sampler);
            self.ui_textures.underwater = make_ui_bg("ui-bg-uw-r", &uw_v, &glint_v);

            let unk_srv_v = upload_rgba_texture(
                &self.device,
                &self.queue,
                &misc.unknown_server,
                "unknown-server-r",
            );
            self.ui_textures.unknown_server = make_ui_bg("ui-bg-unk-srv-r", &unk_srv_v, &glint_v);

            let unk_pack_v = upload_rgba_texture(
                &self.device,
                &self.queue,
                &misc.unknown_pack,
                "unknown-pack-r",
            );
            self.ui_textures.unknown_pack = make_ui_bg("ui-bg-unk-pack-r", &unk_pack_v, &glint_v);

            let spec_v = upload_rgba_texture(
                &self.device,
                &self.queue,
                &misc.spectator_widgets,
                "spectator-widgets-r",
            );
            self.ui_textures.spectator_widgets = make_ui_bg("ui-bg-spec-r", &spec_v, &glint_v);

            let pblur_sampler_r = select_sampler_for_mcmeta(
                &misc.pumpkinblur_mcmeta,
                &self.nearest_repeat_sampler,
                &self.nearest_sampler,
                &self.repeat_sampler,
                &self.lightmap_sampler,
            );
            let pblur_v = upload_rgba_texture(
                &self.device,
                &self.queue,
                &misc.pumpkinblur,
                "pumpkinblur-r",
            );
            self.ui_textures.pumpkin_blur =
                make_ui_bg_with_sampler("ui-bg-pblur-r", &pblur_v, pblur_sampler_r, &glint_v);

            // CRITICAL: always apply luminance-to-alpha so hot-reloading a pack never makes vignette opaque!
            let vig_sampler_r = select_sampler_for_mcmeta(
                &misc.vignette_mcmeta,
                &self.nearest_repeat_sampler,
                &self.nearest_sampler,
                &self.repeat_sampler,
                &self.lightmap_sampler,
            );
            let vig_alpha = vignette_luminance_to_alpha(&misc.vignette);
            let vig_v = upload_rgba_texture(&self.device, &self.queue, &vig_alpha, "vignette-r");
            self.ui_textures.vignette =
                make_ui_bg_with_sampler("ui-bg-vig-r", &vig_v, vig_sampler_r, &glint_v);

            let sga_v =
                upload_rgba_texture(&self.device, &self.queue, &misc.ascii_sga, "font-sga-r");
            self.ui_textures.font_sga = make_ui_bg("ui-bg-sga-r", &sga_v, &glint_v);
        }

        // Particles sheet
        if let Some(pt) = resources
            .particles_texture
            .as_ref()
            .or_else(|| resources.environment_textures.as_ref().map(|e| &e.particles))
        {
            let v = upload_rgba_texture(&self.device, &self.queue, pt, "particles-r");
            self.particles_sheet_bg = make_tex_bg("particles-bg-r", &v, &self.nearest_sampler);
        }

        // Environment textures (sun, moon, clouds, rain, snow, end_sky, and all 6 panorama faces)
        if let Some(ref env) = resources.environment_textures {
            let sun_v = upload_rgba_texture(&self.device, &self.queue, &env.sun, "sun-r");
            let moon_v = upload_rgba_texture(&self.device, &self.queue, &env.moon_phases, "moon-r");
            let clouds_v = upload_rgba_texture(&self.device, &self.queue, &env.clouds, "clouds-r");
            let rain_v = upload_rgba_texture(&self.device, &self.queue, &env.rain, "rain-r");
            let snow_v = upload_rgba_texture(&self.device, &self.queue, &env.snow, "snow-r");
            let end_sky_v =
                upload_rgba_texture(&self.device, &self.queue, &env.end_sky, "end-sky-r");
            self.sun_bg = make_tex_bg("sun-bg-r", &sun_v, &self.nearest_sampler);
            self.moon_bg = make_tex_bg("moon-bg-r", &moon_v, &self.nearest_sampler);
            self.clouds_bg = make_tex_bg("clouds-bg-r", &clouds_v, &self.nearest_repeat_sampler);
            self.rain_bg = make_tex_bg("rain-bg-r", &rain_v, &self.nearest_repeat_sampler);
            self.snow_bg = make_tex_bg("snow-bg-r", &snow_v, &self.nearest_repeat_sampler);
            self.end_sky_bg = make_tex_bg("end-sky-bg-r", &end_sky_v, &self.nearest_repeat_sampler);
            self.panorama.bgs = std::array::from_fn(|face_idx| {
                let v = upload_rgba_texture(
                    &self.device,
                    &self.queue,
                    &env.panorama[face_idx],
                    &format!("mc-189-panorama-{face_idx}-r"),
                );
                make_tex_bg(
                    &format!("panorama-bg-{face_idx}-r"),
                    &v,
                    &self.lightmap_sampler,
                )
            });
        }

        // All 32 mob skins
        self.mob_skin_bgs = std::array::from_fn(|idx| {
            let key = MobTextureKey::ALL[idx];
            let name = mob_texture_key_name(key);
            let tex = resolve_mob_skin_texture(key, resources, &mut vanilla_archive);
            let v = upload_rgba_texture(&self.device, &self.queue, &tex, &format!("mob-{name}-r"));
            make_tex_bg(&format!("mob-bg-{name}-r"), &v, &self.nearest_sampler)
        });

        // All 100 ExtraEntityTexture bind groups (12 armor layers, chests, signs, banners, etc.)
        for key in ExtraEntityTexture::ALL {
            if matches!(
                key,
                ExtraEntityTexture::FilledMap
                    | ExtraEntityTexture::DynamicBanner
                    | ExtraEntityTexture::CustomPlayerSkin
                    | ExtraEntityTexture::CustomCape
                    | ExtraEntityTexture::SignFont
                    | ExtraEntityTexture::BlockAtlas
                    | ExtraEntityTexture::ItemAtlas
            ) {
                continue;
            }
            let tex = resolve_extra_entity_texture(key, resources, &mut vanilla_archive);
            let v = upload_rgba_texture(&self.device, &self.queue, &tex, "extra-ent-r");
            let sampler = if key.uses_repeat_sampler() {
                &self.nearest_repeat_sampler
            } else {
                &self.nearest_sampler
            };
            self.extra_entity_bgs
                .insert(key, make_tex_bg("extra-ent-bg-r", &v, sampler));
        }

        // Reload fixed Texture2DArray layers (Steve, Alex, CustomSelfSkin, ArmorStand, 12 armor layers)
        // and reset dynamic remote player skin slots for the new resource pack stack.
        let reloaded_custom_skin_init = resolve_custom_skin_init(&resources.gui_textures.skin_steve);
        self.entity_tex_array.reload_fixed_layers(
            &self.device,
            &self.queue,
            &self.pipelines.entity_box_tex_bgl,
            &self.nearest_sampler,
            resources,
            &mut vanilla_archive,
            &reloaded_custom_skin_init,
        );
        if self.vk_tex_sync.is_some() {
            self.sync_all_gpu_textures();
        }
        if let Some(ref mut vk) = self.vk_fast {
            vk.invalidate_texture_descriptors(
                self.glint_tex_bg.vk_handle().view,
                self.glint_tex_bg.vk_handle().sampler,
            );
        }
    }
}
