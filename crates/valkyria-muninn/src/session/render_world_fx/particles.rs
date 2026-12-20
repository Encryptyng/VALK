//! CPU and instanced particle paths share atlas and lighting rules. Only the
//! CPU path interpolates footprint light between ticks.

use super::{GameSession, light_brightness_table_189};
use crate::item_icons::resolve_item_visual_uv;
use crate::session::caches::CachedGpuParticles;
use valkyria_core::{ChunkPos, Face};
use valkyria_models::held_item_3d::item_uses_item_atlas;
use valkyria_nbt::ItemStack;
#[cfg(test)]
use valkyria_particles::ParticleVertex;
use valkyria_world::{ClientWorld, blocks};
use std::sync::Arc;

/// One last-chunk lookup per sampling stream. Callers clamp Y before caching.
fn block_light_sampler(world: &ClientWorld) -> impl FnMut(i32, i32, i32) -> (u8, u8) + '_ {
    let mut cached_chunk_pos = ChunkPos::new(i32::MIN, i32::MIN);
    let mut cached_chunk = None;
    move |world_x, clamped_y, world_z| {
        let chunk_pos = ChunkPos::new(world_x >> 4, world_z >> 4);
        if chunk_pos != cached_chunk_pos {
            cached_chunk_pos = chunk_pos;
            cached_chunk = world.chunks.get(&chunk_pos);
        }
        if let Some(chunk) = cached_chunk {
            let local_x = (world_x & 15) as usize;
            let local_z = (world_z & 15) as usize;
            let local_y = clamped_y as usize;
            let block_id = blocks::block_id(chunk.get_block(local_x, local_y, local_z));
            if valkyria_mesher::smooth_light::uses_neighbor_brightness(block_id) {
                world.get_light_from_neighbors(world_x, clamped_y, world_z)
            } else {
                let sky = if world.has_sky {
                    chunk.get_sky_light(local_x, local_y, local_z)
                } else {
                    0
                };
                (chunk.get_block_light(local_x, local_y, local_z), sky)
            }
        } else {
            (0, if world.has_sky { 15 } else { 0 })
        }
    }
}

impl GameSession {
    fn particle_rgb<'a>(
        &'a self,
        world: &'a ClientWorld,
        lightmap: &'a valkyria_render::glint_and_fb_capture::LightmapTexture189,
        lightmap_key: [u32; 7],
    ) -> impl FnMut(i32, i32, i32) -> [f32; 3] + 'a {
        let mut sample_light = block_light_sampler(world);
        let mut rgb_cache_guard = self.caches.particle_light_blocks.borrow_mut();
        let rgb_world_key = (
            world as *const ClientWorld as usize,
            world.content_version,
            world.chunks.len(),
            world.has_sky,
            lightmap_key,
        );
        if rgb_cache_guard.last_key != rgb_world_key || rgb_cache_guard.gen_id == 0 {
            rgb_cache_guard.last_key = rgb_world_key;
            rgb_cache_guard.gen_id = rgb_cache_guard.gen_id.wrapping_add(1);
            if rgb_cache_guard.gen_id == 0 {
                rgb_cache_guard.gen_id = 1;
                rgb_cache_guard.entries.fill(([i32::MIN; 3], 0, [1.0; 3]));
            }
        }
        let rgb_generation = rgb_cache_guard.gen_id;
        move |world_x, world_y, world_z| {
            let rgb_cache = &mut rgb_cache_guard.entries;
            let clamped_y = world_y.clamp(0, 255);
            let block_key = [world_x, clamped_y, world_z];
            let slot = ((((world_x & 15) | ((world_z & 7) << 4)) ^ clamped_y) & 127) as usize;
            let entry = &rgb_cache[slot];
            if entry.1 == rgb_generation && entry.0 == block_key {
                return entry.2;
            }
            let (block_light, sky_light) = sample_light(world_x, clamped_y, world_z);
            let rgb = lightmap.sample_rgb(block_light, sky_light);
            rgb_cache[slot] = (block_key, rgb_generation, rgb);
            rgb
        }
    }

    fn footprint_brightness<'a>(
        &'a self,
        world: &'a ClientWorld,
        partial_ticks: f32,
    ) -> impl FnMut(f32, f32, f32) -> f32 + 'a {
        let mut sample_light = block_light_sampler(world);
        let mut skylight_sub_opt = None;
        move |fx, fy, fz| {
            let skylight_sub = *skylight_sub_opt.get_or_insert_with(|| self.current_skylight_subtracted(partial_ticks));
            let world_x = fx.floor() as i32;
            let world_y = fy.floor().clamp(0.0, 255.0) as i32;
            let world_z = fz.floor() as i32;
            let (block_light, sky_light) = sample_light(world_x, world_y, world_z);
            let effective_sky_light = if self.has_sky {
                sky_light.saturating_sub(skylight_sub)
            } else {
                0
            };
            let brightness = light_brightness_table_189(block_light.max(effective_sky_light));
            if self.dimension == -1 {
                brightness * 0.9 + 0.1
            } else {
                brightness
            }
        }
    }

    /// Both particle builders use the wire format with metadata above the 12-bit block ID.
    #[inline]
    fn cached_block_particle_tile(
        &self,
        world: &ClientWorld,
        player_block: (i32, i32, i32),
        wire_state: i32,
        cache: &mut [(i32, Option<([f32; 4], [f32; 3])>); 16],
    ) -> Option<([f32; 4], [f32; 3])> {
        let cache_slot = ((wire_state ^ (wire_state >> 4)) & 15) as usize;
        if cache[cache_slot].0 == wire_state {
            return cache[cache_slot].1;
        }
        let block_id = (wire_state & 0x0FFF) as u16;
        let block_meta = ((wire_state >> 12) & 0x0F) as u16;
        let tile = if block_id == 0 {
            None
        } else {
            let block_state = (block_id << 4) | block_meta;
            Some(self.block_particle_uv_and_tint_at(Some(world), Some(player_block), block_state, Face::Up))
        };
        cache[cache_slot] = (wire_state, tile);
        tile
    }

    #[inline]
    fn cached_item_particle_tile(
        &self,
        item_id: i32,
        meta: i32,
        cache: &mut [((i32, i32), Option<([f32; 4], bool)>); 16],
    ) -> Option<([f32; 4], bool)> {
        let item_key = (item_id, meta);
        let cache_slot = ((item_id ^ (meta << 2) ^ (item_id >> 4)) & 15) as usize;
        if cache[cache_slot].0 == item_key {
            return cache[cache_slot].1;
        }
        let tile = if item_uses_item_atlas(item_id as i16) {
            let stack = ItemStack {
                item_id: item_id as i16,
                count: 1,
                damage: meta as i16,
                nbt: None,
            };
            let (_, uv, _, _, _) = resolve_item_visual_uv(&stack, &self.block_atlas, &self.item_atlas, None);
            Some((uv, true))
        } else if (1..=255).contains(&item_id) {
            let block_state = ((item_id as u16) << 4) | ((meta as u16) & 0x0F);
            Some((self.block_particle_uv_and_tint(block_state, Face::Up).0, false))
        } else {
            None
        };
        cache[cache_slot] = (item_key, tile);
        tile
    }

    /// Single-pass unified lit builder for ALL 5 particle draw layers (`terrain`, `particles.png`
    /// sheet, `item` atlas, 4×4 `explosion.png`, and ground-aligned `footprint.png`).
    ///
    /// Replaces 4 separate builder calls (6 scans over `vanilla_particles` + 2 over `particles`)
    /// with ONE scan over each queue, ONE lightmap cache borrow, and ONE shared L1 light-RGB cache!
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn build_all_particles_into(
        &self,
        world: &ClientWorld,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        terrain_verts: &mut Vec<ParticleVertex>,
        terrain_indices: &mut Vec<u32>,
        sheet_verts: &mut Vec<ParticleVertex>,
        sheet_indices: &mut Vec<u32>,
        item_verts: &mut Vec<ParticleVertex>,
        item_indices: &mut Vec<u32>,
        exp_verts: &mut Vec<ParticleVertex>,
        exp_indices: &mut Vec<u32>,
        foot_verts: &mut Vec<ParticleVertex>,
        foot_indices: &mut Vec<u32>,
    ) {
        terrain_verts.clear();
        terrain_indices.clear();
        sheet_verts.clear();
        sheet_indices.clear();
        item_verts.clear();
        item_indices.clear();
        exp_verts.clear();
        exp_indices.clear();
        foot_verts.clear();
        foot_indices.clear();
        if self.particles.is_empty() && self.vanilla_particles.is_empty() {
            return;
        }
        let player_block = (
            self.physics.pos_x.floor() as i32,
            self.physics.pos_y.floor() as i32,
            self.physics.pos_z.floor() as i32,
        );
        self.with_cached_lightmap_cpu(|lightmap, lightmap_key| {
            let mut sample_rgb_cached = self.particle_rgb(world, lightmap, lightmap_key);
            if !self.particles.is_empty() {
                self.particles.build_both_layers_lit(
                    cam_right,
                    cam_up,
                    partial_ticks,
                    &mut sample_rgb_cached,
                    terrain_verts,
                    terrain_indices,
                    sheet_verts,
                    sheet_indices,
                );
            }
            if !self.vanilla_particles.is_empty() {
                let mut block_tile_cache: [(i32, Option<([f32; 4], [f32; 3])>); 16] = [(i32::MIN, None); 16];
                let mut item_tile_cache: [((i32, i32), Option<([f32; 4], bool)>); 16] = [((i32::MIN, 0), None); 16];
                self.vanilla_particles.build_all_layers_lit(
                    cam_right,
                    cam_up,
                    partial_ticks,
                    |wire_state| {
                        self.cached_block_particle_tile(world, player_block, wire_state, &mut block_tile_cache)
                    },
                    |item_id, meta| self.cached_item_particle_tile(item_id, meta, &mut item_tile_cache),
                    &mut sample_rgb_cached,
                    self.footprint_brightness(world, partial_ticks),
                    terrain_verts,
                    terrain_indices,
                    sheet_verts,
                    sheet_indices,
                    item_verts,
                    item_indices,
                    exp_verts,
                    exp_indices,
                    foot_verts,
                    foot_indices,
                );
            }
        });
        if let Some(style) = self.extras.particles {
            style.quads(terrain_verts, terrain_indices);
            style.quads(sheet_verts, sheet_indices);
            style.quads(item_verts, item_indices);
            style.quads(exp_verts, exp_indices);
            style.quads(foot_verts, foot_indices);
        }
    }

    /// 20 TPS cached GPU-instanced particle snapshot builder for `particle_inst.wgsl`.
    ///
    /// On 99.8% of rendered frames (between 20 TPS ticks), returns an `Arc::clone` of the
    /// resident instance buffer in ~20 ns with ZERO particle iteration, ZERO light lookups,
    /// and ZERO per-frame PCIe vertex uploads!
    pub fn build_gpu_particles_cached(
        &self,
        world: &ClientWorld,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
    ) -> Option<valkyria_render::GpuParticleFrame> {
        if self.particles.is_empty() && self.vanilla_particles.is_empty() {
            return None;
        }
        let cache_key = (
            self.particles.version(),
            self.vanilla_particles.version(),
            world as *const ClientWorld as usize,
            world.content_version,
            world.chunks.len(),
            world.has_sky,
            self.dimension,
            self.tick_count,
            self.gamma_setting.to_bits(),
            Arc::as_ptr(&self.block_atlas) as usize,
        );
        let mut cache = self.caches.gpu_particles.borrow_mut();
        if cache.last_key == cache_key && cache.version != 0 {
            if cache.instances.is_empty() {
                return None;
            }
            return Some(valkyria_render::GpuParticleFrame {
                version: cache.version,
                instances: Arc::clone(&cache.instances),
                layer_ranges: cache.layer_ranges,
                cam_right,
                cam_up,
                partial_ticks,
            });
        }

        let CachedGpuParticles {
            last_key,
            version,
            instances,
            layer_ranges,
            scratch_terrain,
            scratch_sheet,
            scratch_item,
            scratch_exp,
            scratch_foot,
        } = &mut *cache;
        scratch_terrain.clear();
        scratch_sheet.clear();
        scratch_item.clear();
        scratch_exp.clear();
        scratch_foot.clear();

        let player_block = (
            self.physics.pos_x.floor() as i32,
            self.physics.pos_y.floor() as i32,
            self.physics.pos_z.floor() as i32,
        );
        self.with_cached_lightmap_cpu(|lightmap, lightmap_key| {
            let mut sample_rgb_cached = self.particle_rgb(world, lightmap, lightmap_key);
            if !self.particles.is_empty() {
                self.particles
                    .build_both_layers_gpu_instances(&mut sample_rgb_cached, scratch_terrain, scratch_sheet);
            }
            if !self.vanilla_particles.is_empty() {
                let mut block_tile_cache: [(i32, Option<([f32; 4], [f32; 3])>); 16] = [(i32::MIN, None); 16];
                let mut item_tile_cache: [((i32, i32), Option<([f32; 4], bool)>); 16] = [((i32::MIN, 0), None); 16];
                self.vanilla_particles.build_all_layers_gpu_instances(
                    |wire_state| {
                        self.cached_block_particle_tile(world, player_block, wire_state, &mut block_tile_cache)
                    },
                    |item_id, meta| self.cached_item_particle_tile(item_id, meta, &mut item_tile_cache),
                    &mut sample_rgb_cached,
                    self.footprint_brightness(world, 0.0),
                    scratch_terrain,
                    scratch_sheet,
                    scratch_item,
                    scratch_exp,
                    scratch_foot,
                );
            }
        });

        let total =
            scratch_terrain.len() + scratch_sheet.len() + scratch_item.len() + scratch_exp.len() + scratch_foot.len();
        let mut combined = Vec::with_capacity(total);
        let mut cursor = 0u32;
        let slices: [&[valkyria_particles::GpuParticleInstance]; 5] =
            [scratch_terrain, scratch_sheet, scratch_item, scratch_exp, scratch_foot];
        let mut ranges = [(0u32, 0u32); 5];
        for (i, layer) in slices.into_iter().enumerate() {
            if let Some(style) = self.extras.particles {
                for (idx, mut particle) in layer.iter().copied().enumerate() {
                    if !style.keep(idx) {
                        continue;
                    }
                    particle.prev_pos_scale0[3] *= style.size;
                    particle.pos_scale1[3] *= style.size;
                    style.color(&mut particle.color0);
                    combined.push(particle);
                }
            } else {
                combined.extend_from_slice(layer);
            }
            ranges[i] = (cursor, combined.len() as u32 - cursor);
            cursor = combined.len() as u32;
        }
        *last_key = cache_key;
        *version = version.wrapping_add(1).max(1);
        *layer_ranges = ranges;
        *instances = Arc::new(combined);
        if cursor == 0 {
            return None;
        }
        Some(valkyria_render::GpuParticleFrame {
            version: *version,
            instances: Arc::clone(instances),
            layer_ranges: *layer_ranges,
            cam_right,
            cam_up,
            partial_ticks,
        })
    }
}
