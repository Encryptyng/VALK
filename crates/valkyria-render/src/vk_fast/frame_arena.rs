//! Size the upload ring before writing anything that references its Vulkan buffer.
//! All dynamic vertex and index offsets use the same 16-byte alignment.

use super::retained::{FrameLinearArena, write_frame_slot_descriptors};
use super::{
    MAX_DROPPED_BLOCK_SSBO_WINDOW, MAX_DROPPED_UV_SSBO_WINDOW, MAX_ENTITY_BOX_SSBO_WINDOW, MAX_NAMETAG_SSBO_WINDOW,
    VkFastRenderer, VkHotFrame,
};
use crate::{EntityVertex, ParticleGlobalsUniform};
use ash::vk;

type BufferOffset = (vk::Buffer, u64);

impl FrameLinearArena {
    #[inline]
    pub(super) fn alloc_mesh<V: bytemuck::Pod>(
        &mut self,
        vertices: &[V],
        indices: &[u32],
    ) -> Option<(BufferOffset, BufferOffset)> {
        if vertices.is_empty() || indices.is_empty() {
            return None;
        }
        let v = self.alloc_slice(vertices, 16).expect("reserved vertex buffer space");
        let i = self.alloc_slice(indices, 16).expect("reserved index buffer space");
        Some((v, i))
    }
}

fn frame_bytes(frame: &VkHotFrame<'_>) -> u64 {
    let mut box_and_tag_bytes = 0u64;
    if frame.gpu_box_total_count > 0 {
        box_and_tag_bytes += std::mem::size_of_val(frame.entity_boxes) as u64
            + std::mem::size_of_val(frame.entity_boxes_glint) as u64
            + std::mem::size_of_val(frame.entity_boxes_translucent) as u64;
    }
    if frame.dropped_block_total_count > 0 {
        box_and_tag_bytes += std::mem::size_of_val(frame.dropped_blocks) as u64
            + std::mem::size_of_val(frame.dropped_blocks_glint) as u64;
        box_and_tag_bytes += std::mem::size_of_val(frame.dropped_block_uvs) as u64;
    }
    if !frame.extruded_instances.is_empty() {
        box_and_tag_bytes += std::mem::size_of_val(frame.extruded_instances) as u64;
    }
    if !frame.nametag_anchors.is_empty() {
        box_and_tag_bytes += std::mem::size_of_val(frame.nametag_anchors) as u64;
    }
    // Guarantee `dynamicOffset + MAX_*_SSBO_WINDOW <= arena.capacity` for strict Vulkan spec compliance.
    256 * 1024
        + box_and_tag_bytes
        + (std::mem::size_of_val(frame.indirect_cmds) as u64) * 2
        + 256
        + std::mem::size_of_val(frame.indirect_bounds) as u64
        + std::mem::size_of_val(frame.end_sky_verts) as u64
        + std::mem::size_of_val(frame.end_sky_indices) as u64
        + std::mem::size_of_val(frame.sky_backdrop_verts) as u64
        + std::mem::size_of_val(frame.sky_backdrop_indices) as u64
        + std::mem::size_of_val(frame.sun_verts) as u64
        + std::mem::size_of_val(frame.sun_indices) as u64
        + std::mem::size_of_val(frame.moon_verts) as u64
        + std::mem::size_of_val(frame.moon_indices) as u64
        + std::mem::size_of_val(frame.starfield_verts) as u64
        + std::mem::size_of_val(frame.starfield_indices) as u64
        + std::mem::size_of_val(frame.sky_void_verts) as u64
        + std::mem::size_of_val(frame.sky_void_indices) as u64
        + std::mem::size_of_val(frame.sky_world_verts) as u64
        + std::mem::size_of_val(frame.sky_world_indices) as u64
        + std::mem::size_of_val(frame.crack_verts) as u64
        + std::mem::size_of_val(frame.crack_indices) as u64
        + (frame.lit_entity_total_verts * std::mem::size_of::<EntityVertex>()) as u64
        + (frame.lit_entity_total_indices * std::mem::size_of::<u32>()) as u64
        + frame.entity_light_bytes.len() as u64
        + std::mem::size_of_val(frame.cloud_dynamic_verts) as u64
        + std::mem::size_of_val(frame.cloud_dynamic_indices) as u64
        + std::mem::size_of_val(frame.particle_verts) as u64
        + std::mem::size_of_val(frame.particle_indices) as u64
        + std::mem::size_of_val(frame.particle_sheet_verts) as u64
        + std::mem::size_of_val(frame.particle_sheet_indices) as u64
        + std::mem::size_of_val(frame.particle_item_verts) as u64
        + std::mem::size_of_val(frame.particle_item_indices) as u64
        + std::mem::size_of_val(frame.particle_explosion_verts) as u64
        + std::mem::size_of_val(frame.particle_explosion_indices) as u64
        + std::mem::size_of_val(frame.particle_footstep_verts) as u64
        + std::mem::size_of_val(frame.particle_footstep_indices) as u64
        + std::mem::size_of_val(frame.shadow_verts) as u64
        + std::mem::size_of_val(frame.shadow_indices) as u64
        + std::mem::size_of_val(frame.weather_verts) as u64
        + std::mem::size_of_val(frame.weather_indices) as u64
        + std::mem::size_of_val(frame.snow_verts) as u64
        + std::mem::size_of_val(frame.snow_indices) as u64
        + std::mem::size_of_val(frame.world_border_verts) as u64
        + std::mem::size_of_val(frame.world_border_indices) as u64
        + std::mem::size_of_val(frame.debug_lines) as u64
        + std::mem::size_of_val(frame.fp_verts) as u64
        + std::mem::size_of_val(frame.fp_indices) as u64
        + std::mem::size_of_val(frame.fp_extra_verts) as u64
        + std::mem::size_of_val(frame.fp_extra_indices) as u64
        + std::mem::size_of_val(frame.fp_overlay_verts) as u64
        + std::mem::size_of_val(frame.fp_overlay_indices) as u64
        + std::mem::size_of_val(frame.pre_hud_dynamic_verts) as u64
        + std::mem::size_of_val(frame.pre_hud_dynamic_indices) as u64
        + std::mem::size_of_val(frame.ui_dynamic_verts) as u64
        + std::mem::size_of_val(frame.ui_dynamic_indices) as u64
        + frame.paper_doll.as_ref().map_or(0, |pd| {
            std::mem::size_of_val(pd.verts) as u64 + std::mem::size_of_val(pd.indices) as u64
        })
        + frame.gui_3d_book.as_ref().map_or(0, |bk| {
            std::mem::size_of_val(bk.verts) as u64 + std::mem::size_of_val(bk.indices) as u64
        })
        + std::mem::size_of_val(frame.post_doll_verts) as u64
        + std::mem::size_of_val(frame.post_doll_indices) as u64
        + frame.tex_copy_staging.len() as u64
        + (frame.tex_copies.len() as u64) * 16
        + MAX_ENTITY_BOX_SSBO_WINDOW
        + MAX_DROPPED_BLOCK_SSBO_WINDOW
        + MAX_DROPPED_UV_SSBO_WINDOW
        + MAX_NAMETAG_SSBO_WINDOW
}

impl VkFastRenderer {
    pub(super) fn reserve_frame_arena(&mut self, slot_idx: usize, frame: &VkHotFrame<'_>) -> Result<(), String> {
        let est_bytes = frame_bytes(frame);
        if est_bytes > self.frames[slot_idx].arena.capacity {
            let new_cap = est_bytes.next_power_of_two();
            let new_arena = FrameLinearArena::new(&self.device, &self.mem_props, new_cap)?;
            let slot = &mut self.frames[slot_idx];
            slot.arena = new_arena;
            write_frame_slot_descriptors(
                &self.device,
                slot.arena.buffer,
                slot.camera_set,
                slot.entity_light_set,
                slot.glint_set,
                slot.entity_box_set,
                slot.dropped_block_set,
                slot.nametag_set,
            );
            let g_info = [vk::DescriptorBufferInfo::default()
                .buffer(slot.arena.buffer)
                .offset(0)
                .range(std::mem::size_of::<ParticleGlobalsUniform>() as u64)];
            for &pset in &slot.particle_inst_sets {
                let write = [vk::WriteDescriptorSet::default()
                    .dst_set(pset)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                    .buffer_info(&g_info)];
                unsafe {
                    self.device.update_descriptor_sets(&write, &[]);
                }
            }
        }
        Ok(())
    }
}
