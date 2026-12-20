//! Prepare only the texture descriptors referenced by this frame, before borrowing
//! the active slot. Pool resets must finish before the first lookup.

use super::{VkFastRenderer, VkHotFrame, VkTexHandle};
use ash::vk;

pub(super) struct FrameTextures {
    pub(super) atlas: vk::DescriptorSet,
    pub(super) atlas_cutout: vk::DescriptorSet,
    pub(super) atlas_array: vk::DescriptorSet,
    pub(super) atlas_array_cutout: vk::DescriptorSet,
    pub(super) item_atlas: vk::DescriptorSet,
    pub(super) lightmap: vk::DescriptorSet,
    pub(super) fullbright_lm: vk::DescriptorSet,
    pub(super) entity_tex_arr: vk::DescriptorSet,
    pub(super) particles_sheet: vk::DescriptorSet,
    pub(super) explosion: vk::DescriptorSet,
    pub(super) footprint: vk::DescriptorSet,
    pub(super) shadow: vk::DescriptorSet,
    pub(super) sun: vk::DescriptorSet,
    pub(super) moon: vk::DescriptorSet,
    pub(super) clouds: vk::DescriptorSet,
    pub(super) rain: vk::DescriptorSet,
    pub(super) snow: vk::DescriptorSet,
    pub(super) end_sky: vk::DescriptorSet,
    pub(super) forcefield: vk::DescriptorSet,
    pub(super) glint: vk::DescriptorSet,
    pub(super) fp_tex: vk::DescriptorSet,
}

impl VkFastRenderer {
    #[inline]
    fn texture_hot(&mut self, slot: usize, texture: VkTexHandle) -> Result<vk::DescriptorSet, String> {
        let entry = self.hot_tex2d_cache[slot];
        if entry.0 == texture && entry.1 != vk::DescriptorSet::null() {
            return Ok(entry.1);
        }
        let ds = self.get_or_create_tex2d_set(texture)?;
        self.hot_tex2d_cache[slot] = (texture, ds);
        Ok(ds)
    }

    #[inline]
    fn texture_hot_if(
        &mut self,
        slot: usize,
        used: bool,
        texture: VkTexHandle,
    ) -> Result<vk::DescriptorSet, String> {
        if used {
            self.texture_hot(slot, texture)
        } else {
            Ok(vk::DescriptorSet::null())
        }
    }

    #[inline]
    fn texture_if(&mut self, used: bool, texture: VkTexHandle) -> Result<vk::DescriptorSet, String> {
        if used {
            self.get_or_create_tex2d_set(texture)
        } else {
            Ok(vk::DescriptorSet::null())
        }
    }

    #[inline]
    fn warm_ui_hot(&mut self, texture: VkTexHandle) -> Result<(), String> {
        for &(h, ds) in &self.hot_ui_cache {
            if h == texture && ds != vk::DescriptorSet::null() {
                return Ok(());
            }
        }
        let ds = self.get_or_create_ui_set(texture)?;
        let idx = self.hot_ui_cursor;
        self.hot_ui_cache[idx] = (texture, ds);
        self.hot_ui_cursor = (idx + 1) % self.hot_ui_cache.len();
        Ok(())
    }

    #[inline]
    pub(super) fn lookup_ui_set_fast(&self, texture: VkTexHandle) -> vk::DescriptorSet {
        for &(h, ds) in &self.hot_ui_cache {
            if h == texture && ds != vk::DescriptorSet::null() {
                return ds;
            }
        }
        self.ui_tex_cache[&texture]
    }

    pub(super) fn prepare_textures(&mut self, frame: &VkHotFrame<'_>) -> Result<FrameTextures, String> {
        // Reset descriptor pool ONLY at the top of a frame (never mid-pre-warm!) if approaching capacity.
        if self.tex2d_cache.len() + self.ui_tex_cache.len() >= 3200 || self.ui_tex_cache.len() >= 1500 {
            self.wait_idle();
            self.hot_tex2d_cache = [(VkTexHandle::null(), vk::DescriptorSet::null()); 17];
            self.hot_ui_cache = [(VkTexHandle::null(), vk::DescriptorSet::null()); 6];
            self.hot_ui_cursor = 0;
            self.tex2d_cache.clear();
            self.ui_tex_cache.clear();
            unsafe {
                let _ = self
                    .device
                    .reset_descriptor_pool(self.tex_desc_pool, vk::DescriptorPoolResetFlags::empty());
            }
        }
        let atlas = self.texture_hot(0, frame.atlas_tex)?;
        let atlas_cutout = self.texture_hot_if(
            6,
            !frame.cutout_slab_draws.is_empty() || frame.lit_entity_cmds.iter().any(|c| c.crack_light_slot.is_some()),
            frame.atlas_cutout_tex,
        )?;
        let atlas_array = self.texture_hot_if(
            1,
            !frame.greedy_solid_slab_draws.is_empty()
                || !frame.greedy_solid_far_slab_draws.is_empty()
                || !frame.greedy_trans_slab_draws.is_empty(),
            frame.atlas_array_tex,
        )?;
        let atlas_array_cutout = self.texture_hot_if(
            2,
            !frame.greedy_cutout_slab_draws.is_empty()
                || !frame.greedy_cutout_far_slab_draws.is_empty(),
            frame.atlas_array_cutout_tex,
        )?;
        let item_atlas = self.texture_hot_if(
            7,
            !frame.extruded_draws.is_empty()
                || !frame.particle_item_indices.is_empty()
                || frame.gpu_particle_layer_ranges[2].1 > 0,
            frame.item_atlas_tex,
        )?;
        let lightmap = self.texture_hot(3, frame.lightmap_tex)?;
        let fullbright_lm = self.texture_hot_if(
            4,
            !frame.particle_explosion_indices.is_empty()
                || frame.paper_doll.is_some()
                || frame.gui_3d_book.is_some()
                || !frame.fp_indices.is_empty()
                || !frame.fp_extra_cmds.is_empty()
                || !frame.fp_overlay_cmds.is_empty(),
            frame.fullbright_lightmap_tex,
        )?;
        let entity_tex_arr = self.texture_hot_if(
            5,
            frame.gpu_box_total_count > 0 || frame.retained_entity_box_count > 0,
            frame.entity_tex_array,
        )?;
        let particles_sheet = self.texture_hot_if(
            8,
            !frame.particle_sheet_indices.is_empty() || frame.gpu_particle_layer_ranges[1].1 > 0,
            frame.particles_sheet_tex,
        )?;
        let explosion = self.texture_hot_if(
            9,
            !frame.particle_explosion_indices.is_empty() || frame.gpu_particle_layer_ranges[3].1 > 0,
            frame.explosion_tex,
        )?;
        let footprint = self.texture_hot_if(
            10,
            !frame.particle_footstep_indices.is_empty() || frame.gpu_particle_layer_ranges[4].1 > 0,
            frame.footprint_tex,
        )?;
        let shadow = self.texture_hot_if(11, !frame.shadow_indices.is_empty(), frame.shadow_tex)?;
        let sun = self.texture_hot_if(12, !frame.sun_indices.is_empty(), frame.sun_tex)?;
        let moon = self.texture_hot_if(13, !frame.moon_indices.is_empty(), frame.moon_tex)?;
        let clouds = self.texture_hot_if(14, frame.cloud_index_count > 0, frame.clouds_tex)?;
        let rain = self.texture_if(!frame.weather_indices.is_empty(), frame.rain_tex)?;
        let snow = self.texture_if(!frame.snow_indices.is_empty(), frame.snow_tex)?;
        let end_sky = if frame.custom_panorama {
            self.panorama_set
        } else if !frame.end_sky_indices.is_empty() {
            self.get_or_create_tex2d_set(frame.end_sky_tex)?
        } else {
            vk::DescriptorSet::null()
        };
        let forcefield = self.texture_if(!frame.world_border_indices.is_empty(), frame.forcefield_tex)?;
        let glint = self.texture_hot_if(
            15,
            frame.glint_world_item_uniform.is_some()
                || frame.glint_armor_uniform.is_some()
                || frame.glint_item_uniform.is_some()
                || frame.glint_paper_doll_armor_uniform.is_some(),
            frame.glint_tex,
        )?;
        let fp_tex = self.texture_hot_if(16, !frame.fp_indices.is_empty(), frame.fp_tex)?;
        self.warm_draw_textures(frame)?;
        Ok(FrameTextures {
            atlas,
            atlas_cutout,
            atlas_array,
            atlas_array_cutout,
            item_atlas,
            lightmap,
            fullbright_lm,
            entity_tex_arr,
            particles_sheet,
            explosion,
            footprint,
            shadow,
            sun,
            moon,
            clouds,
            rain,
            snow,
            end_sky,
            forcefield,
            glint,
            fp_tex,
        })
    }

    // Adjacent commands usually share textures. Skip redundant cache lookups,
    // preserving the order of the world, UI, paper doll and tooltip passes.
    fn warm_draw_textures(&mut self, frame: &VkHotFrame<'_>) -> Result<(), String> {
        let mut prev_t2d = None;
        for tex in frame
            .lit_entity_cmds
            .iter()
            .map(|cmd| cmd.tex)
            .chain(frame.fp_extra_cmds.iter().map(|cmd| cmd.tex))
            .chain(frame.fp_overlay_cmds.iter().map(|cmd| cmd.tex))
        {
            if prev_t2d != Some(tex) {
                prev_t2d = Some(tex);
                self.get_or_create_tex2d_set(tex)?;
            }
        }
        let mut prev_ui = None;
        for tex in frame
            .nametag_cmds
            .iter()
            .map(|cmd| cmd.tex)
            .chain(frame.pre_hud_cmds.iter().map(|cmd| cmd.tex))
            .chain(frame.hud_static_cmds.iter().map(|cmd| cmd.tex))
            .chain(frame.ui_cmds.iter().map(|cmd| cmd.tex))
        {
            if prev_ui != Some(tex) {
                prev_ui = Some(tex);
                self.warm_ui_hot(tex)?;
            }
        }
        if let Some(ref pd) = frame.paper_doll {
            for cmd in pd.cmds {
                if prev_t2d != Some(cmd.tex) {
                    prev_t2d = Some(cmd.tex);
                    let _ = self.get_or_create_tex2d_set(cmd.tex)?;
                }
            }
        }
        if let Some(ref book) = frame.gui_3d_book {
            let _ = self.get_or_create_tex2d_set(book.tex)?;
        }
        for cmd in frame.post_doll_cmds {
            if prev_ui != Some(cmd.tex) {
                prev_ui = Some(cmd.tex);
                self.warm_ui_hot(cmd.tex)?;
            }
        }
        Ok(())
    }
}
