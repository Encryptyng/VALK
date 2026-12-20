//! GPU instancing for model boxes, dropped blocks and extruded sprites.

use super::GpuState;
use crate::types::{FrameExtras, entity_box_layers};
use valkyria_models::{GpuDroppedBlockInstance, GpuDroppedBlockUvSet, GpuEntityBoxInstance, GpuExtrudedItemInstance};

impl GpuState {
    pub(super) fn prepare_entity_boxes(
        &mut self,
        frame_extras: &FrameExtras,
        use_vk_fast: bool,
        gpu_box_plain_count: u32,
        gpu_box_glint_count: u32,
    ) -> (u32, u32, u32, u32, bool) {
        // Upload GPU-retained static TileEntity `ModelBox` SSBO ONLY when version or remote skin
        // atlas generation changes (zero per-frame CPU work or PCIe upload on steady frames!).
        let mut retained_box_count: u32 = 0;
        let mut retained_glint_count: u32 = 0;
        if let Some(ref pack) = frame_extras.retained_entity_boxes
            && !pack.boxes.is_empty()
        {
            retained_box_count = pack.boxes.len() as u32;
            retained_glint_count = pack.glint_count.min(retained_box_count);
            let key = (pack.version, self.entity_tex_array.dynamic_gen);
            if !use_vk_fast || key != self.vk_uploaded_retained_boxes_key {
                self.retained_box_resolved_layers.clear();
                if !pack.skin_keys.is_empty() {
                    self.retained_box_resolved_layers
                        .reserve(pack.skin_keys.len());
                    for &k in pack.skin_keys.iter() {
                        self.retained_box_resolved_layers
                            .push(self.entity_tex_array.get_skin_layer(k).unwrap_or(u32::MAX));
                    }
                }
                if use_vk_fast {
                    if let Some(ref mut vk) = self.vk_fast {
                        vk.update_retained_entity_boxes(
                            &pack.boxes,
                            retained_glint_count,
                            &self.retained_box_resolved_layers,
                        );
                    }
                    self.vk_uploaded_retained_boxes_key = key;
                }
            }
        } else {
            self.retained_box_resolved_layers.clear();
        }

        // Upload GPU-Instanced `ModelBox` entity buffer (`entity_box.wgsl` + `entity_box_glint.wgsl`):
        // Resolves `SKIN_KEY_FLAG` boxes once per frame, packs plain opaque (`0..plain`) +
        // enchanted armor (`plain..opaque`) + translucent (`opaque..total`), and streams to GPU.
        let retained_plain_count = retained_box_count - retained_glint_count;
        let eff_plain_count = if use_vk_fast {
            gpu_box_plain_count
        } else {
            retained_plain_count + gpu_box_plain_count
        };
        let eff_glint_count = if use_vk_fast {
            gpu_box_glint_count
        } else {
            retained_glint_count + gpu_box_glint_count
        };
        let gpu_box_opaque_count = eff_plain_count + eff_glint_count;
        let gpu_box_total_count = gpu_box_opaque_count + frame_extras.gpu_entity_translucent_boxes.len() as u32;
        let mut entity_boxes_used_staging = false;
        self.entity_box_resolved_layers.clear();
        if gpu_box_total_count > 0 {
            if !frame_extras.gpu_entity_skin_keys.is_empty() {
                self.entity_box_resolved_layers
                    .reserve(frame_extras.gpu_entity_skin_keys.len());
                for &key in &frame_extras.gpu_entity_skin_keys {
                    self.entity_box_resolved_layers
                        .push(self.entity_tex_array.get_skin_layer(key).unwrap_or(u32::MAX));
                }
            }
            let need_staging = !use_vk_fast
                && (retained_box_count > 0
                    || !frame_extras.gpu_entity_skin_keys.is_empty()
                    || gpu_box_glint_count > 0
                    || !frame_extras.gpu_entity_translucent_boxes.is_empty());
            if need_staging {
                entity_boxes_used_staging = true;
                self.entity_box_staging.clear();
                self.entity_box_staging.reserve(gpu_box_total_count as usize);
                let resolve_range = |buf: &mut [GpuEntityBoxInstance], resolved_layers: &[u32]| {
                    for b in buf {
                        let raw_layer = b.tex_layer();
                        if (raw_layer & entity_box_layers::SKIN_KEY_FLAG) != 0 {
                            let idx = (raw_layer & entity_box_layers::SKIN_INDEX_MASK) as usize;
                            let fallback = if (raw_layer & entity_box_layers::SKIN_FALLBACK_ALEX_FLAG) != 0 {
                                entity_box_layers::ALEX
                            } else {
                                entity_box_layers::STEVE
                            };
                            let resolved = resolved_layers.get(idx).copied().unwrap_or(u32::MAX);
                            b.set_tex_layer(if resolved != u32::MAX { resolved } else { fallback });
                        }
                    }
                };
                if retained_plain_count > 0
                    && let Some(ref pack) = frame_extras.retained_entity_boxes
                {
                    let start = self.entity_box_staging.len();
                    self.entity_box_staging
                        .extend_from_slice(&pack.boxes[..retained_plain_count as usize]);
                    if !pack.skin_keys.is_empty() {
                        resolve_range(
                            &mut self.entity_box_staging[start..],
                            &self.retained_box_resolved_layers,
                        );
                    }
                }
                let dyn_plain_start = self.entity_box_staging.len();
                self.entity_box_staging
                    .extend_from_slice(&frame_extras.gpu_entity_boxes);
                if !frame_extras.gpu_entity_skin_keys.is_empty() {
                    resolve_range(
                        &mut self.entity_box_staging[dyn_plain_start..],
                        &self.entity_box_resolved_layers,
                    );
                }
                if retained_glint_count > 0
                    && let Some(ref pack) = frame_extras.retained_entity_boxes
                {
                    let start = self.entity_box_staging.len();
                    self.entity_box_staging
                        .extend_from_slice(&pack.boxes[retained_plain_count as usize..retained_box_count as usize]);
                    if !pack.skin_keys.is_empty() {
                        resolve_range(
                            &mut self.entity_box_staging[start..],
                            &self.retained_box_resolved_layers,
                        );
                    }
                }
                self.entity_box_staging
                    .extend_from_slice(&frame_extras.gpu_entity_glint_boxes);
                let dyn_trans_start = self.entity_box_staging.len();
                self.entity_box_staging
                    .extend_from_slice(&frame_extras.gpu_entity_translucent_boxes);
                if !frame_extras.gpu_entity_skin_keys.is_empty() {
                    resolve_range(
                        &mut self.entity_box_staging[dyn_trans_start..],
                        &self.entity_box_resolved_layers,
                    );
                }
            }
            if !use_vk_fast {
                if (gpu_box_total_count as usize) > self.entity_box_cap {
                    self.entity_box_cap = (gpu_box_total_count as usize).next_power_of_two();
                    self.entity_box_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("entity-box-instance-buf"),
                        size: (self.entity_box_cap * std::mem::size_of::<GpuEntityBoxInstance>()) as u64,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    self.entity_box_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("entity-box-storage-bg"),
                        layout: &self.pipelines.entity_box_storage_bgl,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.entity_box_buf.as_entire_binding(),
                        }],
                    });
                    self.last_entity_box_bytes.clear();
                }
                const ENTITY_BOX_DIFF_MAX_BYTES: usize = 32 * 1024;
                let box_bytes: &[u8] = if entity_boxes_used_staging {
                    bytemuck::cast_slice(&self.entity_box_staging)
                } else {
                    bytemuck::cast_slice(&frame_extras.gpu_entity_boxes)
                };
                if box_bytes.len() <= ENTITY_BOX_DIFF_MAX_BYTES {
                    if self.last_entity_box_bytes.as_slice() != box_bytes {
                        self.queue.write_buffer(&self.entity_box_buf, 0, box_bytes);
                        self.last_entity_box_bytes.clear();
                        self.last_entity_box_bytes.extend_from_slice(box_bytes);
                    }
                } else {
                    self.queue.write_buffer(&self.entity_box_buf, 0, box_bytes);
                    self.last_entity_box_bytes.clear();
                }
            }
        }
        (
            eff_plain_count,
            gpu_box_opaque_count,
            gpu_box_total_count,
            retained_box_count,
            entity_boxes_used_staging,
        )
    }

    pub(super) fn prepare_dropped_blocks(
        &mut self,
        frame_extras: &FrameExtras,
        use_vk_fast: bool,
        dropped_block_total_count: u32,
        dropped_block_glint_count: u32,
    ) -> bool {
        let mut dropped_blocks_used_staging = false;
        if dropped_block_total_count > 0 {
            if !use_vk_fast && dropped_block_glint_count > 0 {
                dropped_blocks_used_staging = true;
                self.dropped_block_staging.clear();
                self.dropped_block_staging.reserve(dropped_block_total_count as usize);
                self.dropped_block_staging
                    .extend_from_slice(&frame_extras.gpu_dropped_blocks);
                self.dropped_block_staging
                    .extend_from_slice(&frame_extras.gpu_dropped_block_glint);
            }
            if !use_vk_fast {
                let mut rebind_db = false;
                if (dropped_block_total_count as usize) > self.dropped_block_inst_cap {
                    self.dropped_block_inst_cap = (dropped_block_total_count as usize).next_power_of_two();
                    self.dropped_block_inst_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("dropped-block-inst-buf"),
                        size: (self.dropped_block_inst_cap * std::mem::size_of::<GpuDroppedBlockInstance>()) as u64,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    rebind_db = true;
                }
                if frame_extras.gpu_dropped_block_uvs.len() > self.dropped_block_uv_cap {
                    self.dropped_block_uv_cap = frame_extras.gpu_dropped_block_uvs.len().next_power_of_two();
                    self.dropped_block_uv_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("dropped-block-uv-buf"),
                        size: (self.dropped_block_uv_cap * std::mem::size_of::<GpuDroppedBlockUvSet>()) as u64,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    rebind_db = true;
                }
                if rebind_db {
                    self.dropped_block_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("dropped-block-storage-bg"),
                        layout: &self.pipelines.dropped_block_storage_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: self.dropped_block_inst_buf.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: self.dropped_block_uv_buf.as_entire_binding(),
                            },
                        ],
                    });
                }
                let inst_slice: &[GpuDroppedBlockInstance] = if dropped_blocks_used_staging {
                    &self.dropped_block_staging
                } else {
                    &frame_extras.gpu_dropped_blocks
                };
                self.queue
                    .write_buffer(&self.dropped_block_inst_buf, 0, bytemuck::cast_slice(inst_slice));
                self.queue.write_buffer(
                    &self.dropped_block_uv_buf,
                    0,
                    bytemuck::cast_slice(&frame_extras.gpu_dropped_block_uvs),
                );
            }
        }
        dropped_blocks_used_staging
    }

    pub(super) fn prepare_extruded_items(&mut self, frame_extras: &FrameExtras, use_vk_fast: bool) {
        if let Some(ref snap) = frame_extras.gpu_extruded_mesh_snapshot {
            if use_vk_fast {
                if let Some(ref mut vk) = self.vk_fast {
                    vk.sync_extruded_meshes(snap.epoch, &snap.meshes);
                }
            } else {
                if self.extruded_mesh_epoch != snap.epoch || snap.meshes.len() < self.extruded_mesh_slices.len() {
                    self.extruded_mesh_epoch = snap.epoch;
                    self.extruded_mesh_slices.clear();
                    self.extruded_mesh_verts_cpu.clear();
                    self.extruded_mesh_indices_cpu.clear();
                }
                if self.extruded_mesh_slices.len() < snap.meshes.len() {
                    for m in &snap.meshes[self.extruded_mesh_slices.len()..] {
                        let vtx_off = self.extruded_mesh_verts_cpu.len() as i32;
                        let first_idx = self.extruded_mesh_indices_cpu.len() as u32;
                        self.extruded_mesh_verts_cpu.extend_from_slice(&m.verts);
                        self.extruded_mesh_indices_cpu.extend_from_slice(&m.indices);
                        self.extruded_mesh_slices
                            .push((vtx_off, first_idx, m.indices.len() as u32));
                    }
                    if !self.extruded_mesh_verts_cpu.is_empty() && !self.extruded_mesh_indices_cpu.is_empty() {
                        self.buffers.extruded_mesh.write(
                            &self.device,
                            &self.queue,
                            &self.extruded_mesh_verts_cpu,
                            &self.extruded_mesh_indices_cpu,
                        );
                    }
                }
                if frame_extras.gpu_extruded_instances.len() > self.extruded_inst_cap {
                    self.extruded_inst_cap = frame_extras.gpu_extruded_instances.len().next_power_of_two();
                    self.extruded_inst_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("extruded-inst-buf"),
                        size: (self.extruded_inst_cap * std::mem::size_of::<GpuExtrudedItemInstance>()) as u64,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    self.extruded_inst_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("extruded-inst-bg"),
                        layout: &self.pipelines.entity_box_storage_bgl,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.extruded_inst_buf.as_entire_binding(),
                        }],
                    });
                }
                self.queue.write_buffer(
                    &self.extruded_inst_buf,
                    0,
                    bytemuck::cast_slice(&frame_extras.gpu_extruded_instances),
                );
            }
        }
    }
}
