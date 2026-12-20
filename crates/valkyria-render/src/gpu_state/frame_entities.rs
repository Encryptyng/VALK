//! Dynamic, lit and retained entity geometry. Keep translucent submission order intact.

use super::GpuState;
use crate::gpu_buffers::pack_entity_light_flags;
use crate::texture_caches::{ExtraEntityDrawCmd, LitEntityDrawCmd};
use crate::types::{FrameExtras, tesr_crack_uv_scale};
use crate::ui_batcher::pack_entity_batches;
use crate::vk_fast;
use valkyria_assets::BlockAtlas;

pub(super) struct EntityFrame {
    pub(super) default_entity_light_slot: u32,
    pub(super) paper_doll_light_slot: u32,
    pub(super) fullbright_unshaded_light_slot: u32,
    pub(super) entity_index_count: u32,
    pub(super) extra_entity_index_count: u32,
    pub(super) lit_entity_index_count: u32,
    pub(super) total_lit_entity_index_count: u32,
    pub(super) lit_entity_total_verts: usize,
    pub(super) lit_entity_total_indices: usize,
}

impl GpuState {
    pub(super) fn prepare_entities(
        &mut self,
        frame_extras: &FrameExtras,
        atlas: &BlockAtlas,
        [entity_lm_u, entity_lm_v]: [f32; 2],
        use_vk_fast: bool,
    ) -> EntityFrame {
        // Populate dynamic per-entity lightmap uniform slots:
        // slot 0 = default camera/eye lightmap (used by legacy batches & Pass 5 hand)
        // slot 1 = fullbright shaded (used by Pass 6b inventory paper doll)
        // slot 2 = fullbright unshaded (used by translucent glow layers & Pass 5 overlays)
        self.entity_light_uniforms.reset();
        let default_entity_light_slot = self
            .entity_light_uniforms
            .push([entity_lm_u, entity_lm_v, 0.0, 0.0], [0.0; 4]);
        let paper_doll_light_slot = self
            .entity_light_uniforms
            .push([15.5 / 16.0, 15.5 / 16.0, 1.0, 0.0], [0.0; 4]);
        let fullbright_unshaded_light_slot = self
            .entity_light_uniforms
            .push([15.5 / 16.0, 15.5 / 16.0, 1.0, 1.0], [0.0; 4]);

        let (entity_index_count, extra_entity_index_count) = self.pack_entity_meshes(frame_extras);
        self.order_lit_batches(frame_extras, atlas, use_vk_fast);
        let (lit_entity_total_verts, lit_entity_total_indices) = self.pack_lit_batches(frame_extras, use_vk_fast);
        let retained_lit_index_count = self.prepare_retained_meshes(frame_extras, use_vk_fast);
        // The lake shader is expensive. Draw the opaque surface after the
        // foreground so depth testing rejects hidden water on both backends.
        if frame_extras.cinematic_lights.is_some()
            && let Some(lake) = self.lit_entity_draw_cmds.iter().position(|c| c.tex == crate::types::EntityBatchTexture::CinematicLake)
        {
            self.lit_entity_draw_cmds[lake..].rotate_left(1);
        }
        self.prepare_doll_lighting(frame_extras);
        let lit_entity_index_count = if lit_entity_total_indices > 0 {
            if !use_vk_fast {
                self.buffers.lit_entity.write(
                    &self.device,
                    &self.queue,
                    &self.lit_entity_packed_verts,
                    &self.lit_entity_packed_indices,
                );
            }
            lit_entity_total_indices as u32
        } else {
            0
        };
        let total_lit_entity_index_count = lit_entity_index_count.saturating_add(retained_lit_index_count);
        if !use_vk_fast {
            self.entity_light_uniforms.upload(&self.device, &self.queue);
        }
        EntityFrame {
            default_entity_light_slot,
            paper_doll_light_slot,
            fullbright_unshaded_light_slot,
            entity_index_count,
            extra_entity_index_count,
            lit_entity_index_count,
            total_lit_entity_index_count,
            lit_entity_total_verts,
            lit_entity_total_indices,
        }
    }

    fn pack_entity_meshes(&mut self, frame_extras: &FrameExtras) -> (u32, u32) {
        // Pack & upload Pass 3 (All 32 mob skins) dynamic entity geometry if present
        pack_entity_batches(
            &frame_extras.entity_batches,
            &mut self.entity_packed_verts,
            &mut self.entity_packed_indices,
            &mut self.entity_draw_cmds,
        );
        let entity_index_count = if !self.entity_draw_cmds.is_empty() {
            self.buffers.entity.write(
                &self.device,
                &self.queue,
                &self.entity_packed_verts,
                &self.entity_packed_indices,
            );
            self.entity_packed_indices.len() as u32
        } else {
            0
        };

        // Pack & upload extra 3D entity batches (armor, 3D dropped items, paintings, beacon, book, etc.)
        self.extra_entity_packed_verts.clear();
        self.extra_entity_packed_indices.clear();
        self.extra_entity_draw_cmds.clear();
        for (tex, verts, indices) in &frame_extras.extra_entity_batches {
            if verts.is_empty() || indices.is_empty() {
                continue;
            }
            let base_v = self.extra_entity_packed_verts.len() as u32;
            let start_i = self.extra_entity_packed_indices.len() as u32;
            self.extra_entity_packed_verts.extend_from_slice(verts);
            self.extra_entity_packed_indices
                .extend(indices.iter().map(|&i| i + base_v));
            let end_i = self.extra_entity_packed_indices.len() as u32;
            self.extra_entity_draw_cmds.push(ExtraEntityDrawCmd {
                tex: *tex,
                index_range: start_i..end_i,
                translucent: tex.is_translucent_layer(),
            });
        }
        let extra_entity_index_count = if !self.extra_entity_draw_cmds.is_empty() {
            self.buffers.extra_entity.write(
                &self.device,
                &self.queue,
                &self.extra_entity_packed_verts,
                &self.extra_entity_packed_indices,
            );
            self.extra_entity_packed_indices.len() as u32
        } else {
            0
        };

        (entity_index_count, extra_entity_index_count)
    }

    fn order_lit_batches(&mut self, frame_extras: &FrameExtras, atlas: &BlockAtlas, use_vk_fast: bool) {
        // Pack & coalesce per-entity-lit 3D entity batches (`FrameExtras::lit_entity_batches`):
        // - Pre-bakes exact `lightmap_cpu` `(block_light, sky_light)` RGB into vertex color and
        //   sets `fullbright = true` on `entity_light_uniforms`, so entities at 50 different light
        //   levels share ONE uniform slot and coalesce into ONE contiguous `draw_indexed` call!
        // - Groups opaque batches by `(cull_backface, enchanted, crack, texture, light_slot)` so
        //   identical mobs/armor/items/chests/signs merge into ONE draw call per texture!
        // - Preserves exact original submission order for translucent/additive batches AND merges
        //   strictly adjacent translucent draws sharing identical state (e.g. 15 SignFont texts -> 1 draw!).
        if !use_vk_fast {
            self.lit_entity_packed_verts.clear();
            self.lit_entity_packed_indices.clear();
        }
        self.vk_lit_stream_plan_scratch.clear();
        self.lit_entity_draw_cmds.clear();
        self.lit_entity_group_map.clear();
        self.lit_entity_order_scratch.clear();
        let mut opaque_count = 0usize;
        let mut next_group_id = 0u32;
        for (batch_idx, batch) in frame_extras.lit_entity_batches.iter().enumerate() {
            if batch.verts.is_empty() || batch.indices.is_empty() {
                continue;
            }
            let light_slot = self.entity_light_uniforms.push(
                [
                    15.5 / 16.0,
                    15.5 / 16.0,
                    pack_entity_light_flags(true, batch.no_fog),
                    if batch.texture == crate::types::EntityBatchTexture::CinematicLake { 2.0 }
                    else if batch.unshaded { 1.0 } else { 0.0 },
                ],
                batch.overlay_color,
            );
            let crack_light_slot = batch.destroy_stage.map(|stage| {
                let tile = atlas.destroy_stage_tile(stage);
                let [su, sv] = tesr_crack_uv_scale(batch.texture);
                self.entity_light_uniforms
                    .push([su, sv, 0.0625, 0.0625], [tile.u0, tile.v0, tile.u1, tile.v1])
            });
            let is_trans = batch.translucent || batch.additive;
            let group_id = if is_trans {
                u32::MAX
            } else {
                opaque_count += 1;
                let key = (
                    batch.texture,
                    light_slot,
                    batch.cull_backface,
                    batch.enchanted,
                    crack_light_slot,
                );
                let base_id = *self.lit_entity_group_map.entry(key).or_insert_with(|| {
                    let id = next_group_id;
                    next_group_id += 1;
                    id
                });
                // Cluster by `cull_backface` (bit 30) and `enchanted` (bit 29) to minimize pipeline switches!
                ((u32::from(batch.cull_backface)) << 30)
                    | ((u32::from(batch.enchanted)) << 29)
                    | (base_id & 0x1FFF_FFFF)
            };
            self.lit_entity_order_scratch
                .push((group_id, batch_idx, light_slot, crack_light_slot));
        }
        if opaque_count > 1 {
            // Stable partition: opaque batches sort by `group_id` first; translucent (`u32::MAX`)
            // keep their exact relative submission order at the tail.
            self.lit_entity_order_scratch.sort_by_key(|e| e.0);
        }
    }

    fn pack_lit_batches(&mut self, frame_extras: &FrameExtras, use_vk_fast: bool) -> (usize, usize) {
        let mut lit_entity_total_verts = 0usize;
        let mut lit_entity_total_indices = 0usize;
        for &(group_id, batch_idx, light_slot, crack_light_slot) in &self.lit_entity_order_scratch {
            let batch = &frame_extras.lit_entity_batches[batch_idx];
            let base_v = lit_entity_total_verts as u32;
            let start_i = lit_entity_total_indices as u32;
            let (untinted, light_mul) = if batch.fullbright {
                (true, [1.0f32; 3])
            } else {
                let [lr, lg, lb, _] = self.lightmap_cpu.sample_rgba8(batch.block_light, batch.sky_light);
                if lr == 255 && lg == 255 && lb == 255 {
                    (true, [1.0f32; 3])
                } else {
                    (
                        false,
                        [
                            f32::from(lr) * (1.0 / 255.0),
                            f32::from(lg) * (1.0 / 255.0),
                            f32::from(lb) * (1.0 / 255.0),
                        ],
                    )
                }
            };
            if use_vk_fast {
                self.vk_lit_stream_plan_scratch.push(vk_fast::VkLitStreamBatch {
                    batch_idx: batch_idx as u32,
                    base_v,
                    light_mul,
                    untinted,
                });
            } else {
                if untinted {
                    self.lit_entity_packed_verts.extend_from_slice(&batch.verts);
                } else {
                    let [r_f, g_f, b_f] = light_mul;
                    self.lit_entity_packed_verts.extend(batch.verts.iter().map(|v| {
                        let mut nv = *v;
                        nv.color[0] *= r_f;
                        nv.color[1] *= g_f;
                        nv.color[2] *= b_f;
                        nv
                    }));
                }
                if base_v == 0 {
                    self.lit_entity_packed_indices.extend_from_slice(&batch.indices);
                } else {
                    self.lit_entity_packed_indices
                        .extend(batch.indices.iter().map(|&i| i + base_v));
                }
            }
            lit_entity_total_verts += batch.verts.len();
            lit_entity_total_indices += batch.indices.len();
            let end_i = lit_entity_total_indices as u32;
            let is_trans = group_id == u32::MAX;
            if let Some(last) = self.lit_entity_draw_cmds.last_mut()
                && last.translucent == is_trans
                && last.additive == batch.additive
                && last.tex == batch.texture
                && last.light_slot == light_slot
                && last.cull_backface == batch.cull_backface
                && last.enchanted == batch.enchanted
                && last.crack_light_slot == crack_light_slot
                && last.index_range.end == start_i
            {
                last.index_range.end = end_i;
            } else {
                self.lit_entity_draw_cmds.push(LitEntityDrawCmd {
                    tex: batch.texture,
                    index_range: start_i..end_i,
                    vertex_offset: 0,
                    is_retained: false,
                    light_slot,
                    translucent: is_trans,
                    additive: batch.additive,
                    enchanted: batch.enchanted,
                    cull_backface: batch.cull_backface,
                    crack_light_slot,
                });
            }
        }
        (lit_entity_total_verts, lit_entity_total_indices)
    }

    fn prepare_retained_meshes(&mut self, frame_extras: &FrameExtras, use_vk_fast: bool) -> u32 {
        // Versioned GPU-retained static TileEntity lit meshes (Signs, 60Hz Banners, Double Chests):
        // uploads ONLY when `pack.version` changes; steady-state frames push 2-8 tiny draw cmds
        // using live hardware lightmap sampling (`fullbright = false`) and ZERO PCIe bytes!
        let mut retained_lit_index_count = 0u32;
        if let Some(pack) = frame_extras.retained_lit_entities.as_ref()
            && !pack.draws.is_empty()
            && !pack.verts.is_empty()
            && !pack.indices.is_empty()
        {
            if use_vk_fast {
                if pack.version != self.vk_uploaded_retained_lit_version {
                    if let Some(ref mut vk) = self.vk_fast {
                        vk.update_retained_lit_entities(&pack.verts, &pack.indices);
                    }
                    self.vk_uploaded_retained_lit_version = pack.version;
                }
            } else if pack.version != self.wgpu_uploaded_retained_lit_version {
                let vb_bytes = bytemuck::cast_slice(&pack.verts);
                let ib_bytes = bytemuck::cast_slice(&pack.indices);
                self.buffers
                    .retained_lit
                    .vertices
                    .write(&self.device, &self.queue, vb_bytes);
                self.buffers
                    .retained_lit
                    .indices
                    .write(&self.device, &self.queue, ib_bytes);
                self.wgpu_uploaded_retained_lit_vbytes = vb_bytes.len() as u64;
                self.wgpu_uploaded_retained_lit_ibytes = ib_bytes.len() as u64;
                self.wgpu_uploaded_retained_lit_version = pack.version;
            }
            for d in &*pack.draws {
                if d.index_count == 0 {
                    continue;
                }
                let lights = frame_extras.cinematic_lights.filter(|_| {
                    d.texture == crate::types::EntityBatchTexture::Cinematic && !d.translucent && !d.additive
                });
                let light_slot = self.entity_light_uniforms.push(
                    [
                        if d.fullbright {
                            15.5 / 16.0
                        } else {
                            (f32::from(d.block_light.min(15)) + 0.5) / 16.0
                        },
                        if d.fullbright {
                            15.5 / 16.0
                        } else {
                            (f32::from(d.sky_light.min(15)) + 0.5) / 16.0
                        },
                        pack_entity_light_flags(d.fullbright, false),
                        if lights.is_some() { 3.0 } else if d.unshaded { 1.0 } else { 0.0 },
                    ],
                    lights.unwrap_or_default(),
                );
                self.lit_entity_draw_cmds.push(LitEntityDrawCmd {
                    tex: d.texture,
                    index_range: d.first_index..(d.first_index + d.index_count),
                    vertex_offset: d.vertex_offset,
                    is_retained: true,
                    light_slot,
                    translucent: d.translucent || d.additive,
                    additive: d.additive,
                    enchanted: false,
                    cull_backface: false,
                    crack_light_slot: None,
                });
                retained_lit_index_count = retained_lit_index_count.saturating_add(d.index_count);
            }
        }
        retained_lit_index_count
    }

    fn prepare_doll_lighting(&mut self, frame_extras: &FrameExtras) {
        // Push per-batch dynamic light/overlay slots for Pass 6b `paper_doll_lit_batches` BEFORE
        // uploading `entity_light_uniforms` so Paper Doll layers honor `.overlay_color` & `.unshaded`.
        self.paper_doll_lit_slots_scratch.clear();
        for batch in frame_extras.effective_paper_doll_lit_batches() {
            if batch.verts.is_empty() || batch.indices.is_empty() {
                continue;
            }
            let slot = self.entity_light_uniforms.push(
                [
                    15.5 / 16.0,
                    15.5 / 16.0,
                    pack_entity_light_flags(true, batch.no_fog),
                    if batch.unshaded { 1.0 } else { 0.0 },
                ],
                batch.overlay_color,
            );
            self.paper_doll_lit_slots_scratch.push(slot);
        }
    }
}
