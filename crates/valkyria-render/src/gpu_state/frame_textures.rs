//! Per-frame texture updates. Upload order matters for descriptor cache invalidation.
//! Resource pack loading and atlas creation live in texture_upload.

use super::GpuState;
use crate::gpu_buffers::TexBindGroup;
use crate::texture_upload::{generate_rgba_mipmaps, upload_rgba_texture_with_handle};
use crate::{FrameExtras, vk_fast};
use valkyria_assets::RgbaTexture;

impl GpuState {
    pub(super) fn upload_frame_textures(&mut self, frame_extras: &FrameExtras, use_direct_vk_tex_copy: bool) {
        self.upload_block_animation(frame_extras, use_direct_vk_tex_copy);
        self.upload_item_animation(frame_extras, use_direct_vk_tex_copy);
        self.upload_held_map(frame_extras, use_direct_vk_tex_copy);
        self.upload_banner(frame_extras, use_direct_vk_tex_copy);
        self.upload_skin(frame_extras);
        self.upload_cape(frame_extras);
        self.upload_head_tiles(frame_extras);
        self.upload_panorama(frame_extras);
        self.upload_cinematic(frame_extras);
        self.upload_keyed_textures(frame_extras);
    }

    fn upload_block_animation(&mut self, frame_extras: &FrameExtras, use_direct_vk_tex_copy: bool) {
        // Apply any 20 TPS animated flipbook sub-rectangle uploads to GPU atlases (including mip levels)
        if !frame_extras.atlas_tile_updates.is_empty() {
            let atlas_vk_img = if use_direct_vk_tex_copy {
                vk_fast::extract_vk_image(&self.atlas_texture)
            } else {
                ash::vk::Image::null()
            };
            let atlas_arr_vk_img = if use_direct_vk_tex_copy {
                vk_fast::extract_vk_image(&self.atlas_array_texture)
            } else {
                ash::vk::Image::null()
            };
            let mut updated_array_layer = false;
            for &(x_px, y_px, tile_size, ref rgba) in &frame_extras.atlas_tile_updates {
                let expected = (tile_size as usize) * (tile_size as usize) * 4;
                if tile_size > 0
                    && rgba.len() >= expected
                    && x_px + tile_size <= self.atlas_texture.width()
                    && y_px + tile_size <= self.atlas_texture.height()
                {
                    let req_mips = self.atlas_mip_levels.max(self.atlas_array_mip_levels);
                    let mips = generate_rgba_mipmaps(tile_size, tile_size, &rgba[..expected], req_mips);
                    let arr_layer = if tile_size == self.atlas_array_lut.tile_size {
                        self.atlas_array_lut.origin_px_to_layer.get(&(x_px, y_px)).copied()
                    } else {
                        None
                    };
                    for (level, (mw, mh, data)) in mips.iter().enumerate() {
                        let shift = level as u32;
                        let mut shared_off: Option<usize> = None;
                        if shift < self.atlas_mip_levels {
                            let mx = x_px >> shift;
                            let my = y_px >> shift;
                            let level_w = (self.atlas_texture.width() >> shift).max(1);
                            let level_h = (self.atlas_texture.height() >> shift).max(1);
                            if mx + *mw <= level_w && my + *mh <= level_h {
                                if use_direct_vk_tex_copy {
                                    let byte_offset = self.vk_tex_copy_staging.len();
                                    self.vk_tex_copy_staging.extend_from_slice(data);
                                    shared_off = Some(byte_offset);
                                    self.vk_tex_copy_ops.push(vk_fast::VkTexCopySpec {
                                        dst_image: atlas_vk_img,
                                        mip_level: shift,
                                        base_array_layer: 0,
                                        x: mx,
                                        y: my,
                                        width: *mw,
                                        height: *mh,
                                        byte_offset,
                                        byte_len: data.len(),
                                    });
                                } else {
                                    self.queue.write_texture(
                                        wgpu::TexelCopyTextureInfo {
                                            texture: &self.atlas_texture,
                                            mip_level: shift,
                                            origin: wgpu::Origin3d { x: mx, y: my, z: 0 },
                                            aspect: wgpu::TextureAspect::All,
                                        },
                                        data,
                                        wgpu::TexelCopyBufferLayout {
                                            offset: 0,
                                            bytes_per_row: Some(4 * *mw),
                                            rows_per_image: Some(*mh),
                                        },
                                        wgpu::Extent3d {
                                            width: *mw,
                                            height: *mh,
                                            depth_or_array_layers: 1,
                                        },
                                    );
                                }
                            }
                        }
                        if let Some(layer) = arr_layer
                            && shift < self.atlas_array_mip_levels
                        {
                            updated_array_layer = true;
                            if use_direct_vk_tex_copy {
                                let byte_offset = shared_off.unwrap_or_else(|| {
                                    let off = self.vk_tex_copy_staging.len();
                                    self.vk_tex_copy_staging.extend_from_slice(data);
                                    off
                                });
                                self.vk_tex_copy_ops.push(vk_fast::VkTexCopySpec {
                                    dst_image: atlas_arr_vk_img,
                                    mip_level: shift,
                                    base_array_layer: u32::from(layer),
                                    x: 0,
                                    y: 0,
                                    width: *mw,
                                    height: *mh,
                                    byte_offset,
                                    byte_len: data.len(),
                                });
                            } else {
                                self.queue.write_texture(
                                    wgpu::TexelCopyTextureInfo {
                                        texture: &self.atlas_array_texture,
                                        mip_level: shift,
                                        origin: wgpu::Origin3d {
                                            x: 0,
                                            y: 0,
                                            z: u32::from(layer),
                                        },
                                        aspect: wgpu::TextureAspect::All,
                                    },
                                    data,
                                    wgpu::TexelCopyBufferLayout {
                                        offset: 0,
                                        bytes_per_row: Some(4 * *mw),
                                        rows_per_image: Some(*mh),
                                    },
                                    wgpu::Extent3d {
                                        width: *mw,
                                        height: *mh,
                                        depth_or_array_layers: 1,
                                    },
                                );
                            }
                        }
                    }
                }
            }
            if !use_direct_vk_tex_copy && self.vk_tex_sync.is_some() {
                self.pending_vk_sync_2d.push(self.atlas_bg.bg.clone());
                self.pending_vk_sync_2d.push(self.atlas_cutout_bg.bg.clone());
                if updated_array_layer {
                    self.pending_vk_sync_array.push(self.atlas_array_bg.bg.clone());
                    self.pending_vk_sync_array.push(self.atlas_array_cutout_bg.bg.clone());
                }
            }
        }
    }

    fn upload_item_animation(&mut self, frame_extras: &FrameExtras, use_direct_vk_tex_copy: bool) {
        if !frame_extras.item_atlas_tile_updates.is_empty() {
            let item_atlas_vk_img = if use_direct_vk_tex_copy {
                vk_fast::extract_vk_image(&self.item_atlas_texture)
            } else {
                ash::vk::Image::null()
            };
            for &(x_px, y_px, tile_size, ref rgba) in &frame_extras.item_atlas_tile_updates {
                let expected = (tile_size as usize) * (tile_size as usize) * 4;
                if tile_size > 0
                    && rgba.len() >= expected
                    && x_px + tile_size <= self.item_atlas_texture.width()
                    && y_px + tile_size <= self.item_atlas_texture.height()
                {
                    if use_direct_vk_tex_copy {
                        let byte_offset = self.vk_tex_copy_staging.len();
                        self.vk_tex_copy_staging.extend_from_slice(&rgba[..expected]);
                        self.vk_tex_copy_ops.push(vk_fast::VkTexCopySpec {
                            dst_image: item_atlas_vk_img,
                            mip_level: 0,
                            base_array_layer: 0,
                            x: x_px,
                            y: y_px,
                            width: tile_size,
                            height: tile_size,
                            byte_offset,
                            byte_len: expected,
                        });
                    } else {
                        self.queue.write_texture(
                            wgpu::TexelCopyTextureInfo {
                                texture: &self.item_atlas_texture,
                                mip_level: 0,
                                origin: wgpu::Origin3d { x: x_px, y: y_px, z: 0 },
                                aspect: wgpu::TextureAspect::All,
                            },
                            &rgba[..expected],
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(4 * tile_size),
                                rows_per_image: Some(tile_size),
                            },
                            wgpu::Extent3d {
                                width: tile_size,
                                height: tile_size,
                                depth_or_array_layers: 1,
                            },
                        );
                    }
                }
            }
            if !use_direct_vk_tex_copy && self.vk_tex_sync.is_some() {
                self.pending_vk_sync_2d.push(self.item_atlas_3d_bg.bg.clone());
            }
        }
    }

    fn upload_held_map(&mut self, frame_extras: &FrameExtras, use_direct_vk_tex_copy: bool) {
        if let Some(ref bytes) = frame_extras.filled_map_rgba
            && bytes.len() == 128 * 128 * 4
        {
            if self.filled_map_tex.width() == 128 && self.filled_map_tex.height() == 128 {
                if use_direct_vk_tex_copy {
                    let byte_offset = self.vk_tex_copy_staging.len();
                    self.vk_tex_copy_staging.extend_from_slice(bytes);
                    self.vk_tex_copy_ops.push(vk_fast::VkTexCopySpec {
                        dst_image: vk_fast::extract_vk_image(&self.filled_map_tex),
                        mip_level: 0,
                        base_array_layer: 0,
                        x: 0,
                        y: 0,
                        width: 128,
                        height: 128,
                        byte_offset,
                        byte_len: bytes.len(),
                    });
                } else {
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.filled_map_tex,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        bytes,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(128 * 4),
                            rows_per_image: Some(128),
                        },
                        wgpu::Extent3d {
                            width: 128,
                            height: 128,
                            depth_or_array_layers: 1,
                        },
                    );
                    if self.vk_tex_sync.is_some() {
                        self.pending_vk_sync_2d.push(self.filled_map_bg.bg.clone());
                    }
                }
            } else {
                let map_tex = RgbaTexture {
                    width: 128,
                    height: 128,
                    rgba: bytes.clone(),
                };
                let (new_tex, new_view) = upload_rgba_texture_with_handle(
                    &self.device,
                    &self.queue,
                    &map_tex,
                    "mc-189-dynamic-filled-map-live",
                );
                self.filled_map_tex = new_tex;
                self.filled_map_bg = TexBindGroup::new(
                    self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("extra-entity-FilledMap-live"),
                        layout: &self.texture_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&new_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&self.nearest_sampler),
                            },
                        ],
                    }),
                    &new_view,
                    vk_fast::VkSamplerKind::NearestClamp,
                );
                if let Some(ref mut vk) = self.vk_fast {
                    vk.invalidate_texture_descriptors(
                        self.glint_tex_bg.vk_handle().view,
                        self.glint_tex_bg.vk_handle().sampler,
                    );
                }
                if self.vk_tex_sync.is_some() {
                    self.pending_vk_sync_2d.push(self.filled_map_bg.bg.clone());
                }
            }
        }
    }

    fn upload_banner(&mut self, frame_extras: &FrameExtras, use_direct_vk_tex_copy: bool) {
        if let Some(ref bytes) = frame_extras.banner_rgba
            && bytes.len() == 64 * 64 * 4
        {
            if use_direct_vk_tex_copy {
                let byte_offset = self.vk_tex_copy_staging.len();
                self.vk_tex_copy_staging.extend_from_slice(bytes);
                self.vk_tex_copy_ops.push(vk_fast::VkTexCopySpec {
                    dst_image: vk_fast::extract_vk_image(&self.dynamic_banner_tex),
                    mip_level: 0,
                    base_array_layer: 0,
                    x: 0,
                    y: 0,
                    width: 64,
                    height: 64,
                    byte_offset,
                    byte_len: bytes.len(),
                });
            } else {
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.dynamic_banner_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytes,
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
                if self.vk_tex_sync.is_some() {
                    self.pending_vk_sync_2d.push(self.dynamic_banner_bg.bg.clone());
                }
            }
        }
    }

    fn upload_skin(&mut self, frame_extras: &FrameExtras) {
        if let Some(ref bytes) = frame_extras.custom_skin_rgba
            && bytes.len() == 64 * 64 * 4
        {
            self.entity_tex_array.upload_custom_self_skin(&self.queue, bytes);
            if self.custom_skin_tex.width() == 64 && self.custom_skin_tex.height() == 64 {
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.custom_skin_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytes,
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
            } else {
                let skin_tex = RgbaTexture {
                    width: 64,
                    height: 64,
                    rgba: bytes.clone(),
                };
                let (new_tex, new_view) = upload_rgba_texture_with_handle(
                    &self.device,
                    &self.queue,
                    &skin_tex,
                    "mc-189-dynamic-custom-skin-live",
                );
                self.custom_skin_tex = new_tex;
                self.custom_skin_bg = TexBindGroup::new(
                    self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("extra-entity-CustomPlayerSkin-live"),
                        layout: &self.texture_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&new_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&self.nearest_sampler),
                            },
                        ],
                    }),
                    &new_view,
                    vk_fast::VkSamplerKind::NearestClamp,
                );
                if let Some(ref mut vk) = self.vk_fast {
                    vk.invalidate_texture_descriptors(
                        self.glint_tex_bg.vk_handle().view,
                        self.glint_tex_bg.vk_handle().sampler,
                    );
                }
            }
            if self.vk_tex_sync.is_some() {
                self.pending_vk_sync_array.push(self.entity_tex_array.bg.bg.clone());
                self.pending_vk_sync_2d.push(self.custom_skin_bg.bg.clone());
            }
        }
    }

    fn upload_cape(&mut self, frame_extras: &FrameExtras) {
        if let Some(ref bytes) = frame_extras.custom_cape_rgba
            && bytes.len() == 64 * 32 * 4
        {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.custom_cape_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(64 * 4),
                    rows_per_image: Some(32),
                },
                wgpu::Extent3d {
                    width: 64,
                    height: 32,
                    depth_or_array_layers: 1,
                },
            );
            if self.vk_tex_sync.is_some() {
                self.pending_vk_sync_2d.push(self.custom_cape_bg.bg.clone());
            }
        }
    }

    fn upload_head_tiles(&mut self, frame_extras: &FrameExtras) {
        if !frame_extras.head_tile_uploads.is_empty() {
            use valkyria_assets::block_icons::{BLOCK_ICON_TILE_SIZE as N, head_tile_origin};
            let texture = &self.block_icon_texture;
            for (slot, pixels) in &frame_extras.head_tile_uploads {
                let Some((x, y)) = head_tile_origin(texture.width(), texture.height(), *slot) else {
                    continue;
                };
                if pixels.len() != (N * N * 4) as usize {
                    continue;
                }
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x, y, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    pixels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(N * 4),
                        rows_per_image: Some(N),
                    },
                    wgpu::Extent3d {
                        width: N,
                        height: N,
                        depth_or_array_layers: 1,
                    },
                );
            }
            if self.vk_tex_sync.is_some() {
                self.pending_vk_sync_ui.push(self.ui_textures.block_icon_atlas.bg.clone());
            }
        }
    }

    // Stage textures are independent of gameplay resource reloads.
    fn upload_cinematic(&mut self, frame: &FrameExtras) {
        for (src, slot, sampler, kind) in [
            (&frame.cinematic_atlas, &mut self.cinematic, &self.nearest_sampler, vk_fast::VkSamplerKind::NearestClamp),
            (&frame.lake_map, &mut self.lake_map, &self.repeat_sampler, vk_fast::VkSamplerKind::LinearRepeat),
        ] {
            let Some(tex) = src else { continue };
            if slot.as_ref().is_some_and(|(old, _)| std::sync::Arc::ptr_eq(old, tex)) {
                continue;
            }
            if slot.is_some() && let Some(vk) = &mut self.vk_fast {
                vk.wait_idle();
                vk.invalidate_texture_descriptors(
                    self.glint_tex_bg.vk_handle().view, self.glint_tex_bg.vk_handle().sampler,
                );
            }
            let view = crate::texture_upload::upload_rgba_texture(&self.device, &self.queue, tex, "cinematic");
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cinematic"),
                layout: &self.texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                ],
            });
            if self.vk_tex_sync.is_some() {
                self.pending_vk_sync_2d.push(bg.clone());
            }
            *slot = Some((tex.clone(), TexBindGroup::new(bg, &view, kind)));
        }
    }

    fn upload_panorama(&mut self, frame_extras: &FrameExtras) {
        // A loading/Nether frame has no panorama. Keep the current allocation resident until
        // a different image is ready. Both backends choose their view from this frame's Arc.
        if let Some(tex) = &frame_extras.panorama
            && !self
                .panorama.bg_custom
                .as_ref()
                .is_some_and(|(old, _)| std::sync::Arc::ptr_eq(old, tex))
        {
            let view = crate::texture_upload::upload_rgba_texture(&self.device, &self.queue, tex, "custom-sky");
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("sky-panorama"),
                layout: &self.texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.repeat_sampler),
                    },
                ],
            });
            if self.vk_tex_sync.is_some() {
                self.pending_vk_sync_2d.push(bg.clone());
            }
            let custom = crate::gpu_buffers::TexBindGroup::new(bg, &view, vk_fast::VkSamplerKind::LinearRepeat);
            if let Some(vk) = &self.vk_fast {
                vk.set_panorama(custom.vk_handle());
            }
            self.panorama.bg_custom = Some((tex.clone(), custom));
        }
    }

    fn upload_keyed_textures(&mut self, frame_extras: &FrameExtras) {
        let mut any_vk_tex_evicted = false;
        let sync_vk = self.vk_tex_sync.is_some();
        for (key, rgba) in &frame_extras.keyed_skin_uploads {
            if self.skin_cache.would_evict(*key)
                && let Some(ref vk) = self.vk_fast
            {
                vk.wait_idle();
            }
            let (ev, bg_opt) = self.skin_cache.upload(
                &self.device,
                &self.queue,
                &self.texture_bgl,
                &self.nearest_sampler,
                "cached-player-skin",
                *key,
                rgba,
            );
            any_vk_tex_evicted |= ev;
            if sync_vk && let Some(bg) = bg_opt {
                self.pending_vk_sync_2d.push(bg);
            }
            self.entity_tex_array.upload_remote_skin(&self.queue, *key, rgba);
        }
        if sync_vk && !frame_extras.keyed_skin_uploads.is_empty() {
            self.pending_vk_sync_array.push(self.entity_tex_array.bg.bg.clone());
        }
        for (key, rgba) in &frame_extras.keyed_banner_uploads {
            if self.banner_cache.would_evict(*key)
                && let Some(ref vk) = self.vk_fast
            {
                vk.wait_idle();
            }
            let (ev, bg_opt) = self.banner_cache.upload(
                &self.device,
                &self.queue,
                &self.texture_bgl,
                &self.nearest_sampler,
                "cached-banner",
                *key,
                rgba,
            );
            any_vk_tex_evicted |= ev;
            if sync_vk && let Some(bg) = bg_opt {
                self.pending_vk_sync_2d.push(bg);
            }
        }
        for (map_id, rgba) in &frame_extras.keyed_map_uploads {
            let mkey = *map_id as u32 as u64;
            if self.map_cache.would_evict(mkey)
                && let Some(ref vk) = self.vk_fast
            {
                vk.wait_idle();
            }
            let (ev, bg_opt) = self.map_cache.upload(
                &self.device,
                &self.queue,
                &self.texture_bgl,
                &self.nearest_sampler,
                "cached-filled-map",
                mkey,
                rgba,
            );
            any_vk_tex_evicted |= ev;
            if sync_vk && let Some(bg) = bg_opt {
                self.pending_vk_sync_2d.push(bg);
            }
        }
        for (key, rgba) in &frame_extras.keyed_cape_uploads {
            if self.cape_cache.would_evict(*key)
                && let Some(ref vk) = self.vk_fast
            {
                vk.wait_idle();
            }
            let (ev, bg_opt) = self.cape_cache.upload(
                &self.device,
                &self.queue,
                &self.texture_bgl,
                &self.nearest_sampler,
                "cached-player-cape",
                *key,
                rgba,
            );
            any_vk_tex_evicted |= ev;
            if sync_vk && let Some(bg) = bg_opt {
                self.pending_vk_sync_2d.push(bg);
            }
        }
        for (key, width, height, rgba) in &frame_extras.keyed_ui_icon_uploads {
            if self.ui_icon_cache.would_evict(*key, *width, *height)
                && let Some(ref vk) = self.vk_fast
            {
                vk.wait_idle();
            }
            let (ev, bg_opt) = self.ui_icon_cache.upload(
                &self.device,
                &self.queue,
                &self.ui_bgl,
                &self.ui_uniform_buf,
                &self.nearest_sampler,
                &self.lightmap_sampler,
                &self.glint_view,
                &self.repeat_sampler,
                *key,
                *width,
                *height,
                rgba,
            );
            any_vk_tex_evicted |= ev;
            if sync_vk && let Some(bg) = bg_opt {
                self.pending_vk_sync_ui.push(bg);
            }
        }
        if any_vk_tex_evicted && let Some(ref mut vk) = self.vk_fast {
            vk.invalidate_texture_descriptors(
                self.glint_tex_bg.vk_handle().view,
                self.glint_tex_bg.vk_handle().sampler,
            );
        }
    }
}
