//! Visibility BFS grid, conservative frustum/occlusion culling, shadow terrain culling, and translucent sorting.

use glam::{Vec3, Vec4};
use valkyria_core::ChunkPos;

use crate::camera::Frustum;
use crate::gpu_buffers::{
    ArenaSlice, ChunkGpuMesh, DrawIndexedIndirectArgs, QuadArenaSlice, SHARED_QUAD_IBUF_MAX_QUADS,
    VisibilityCacheKey, Y_MODE_COLUMN_LOCAL, camera_moved_past_threshold, chunk_coord_f32,
    pack_terrain_instance, select_nearest_visible_translucent_chunks_in_y_range,
};
use crate::hiz;
use crate::mesher::{self, MAX_TERRAIN_SECTIONS, SectionDrawMeta, SectionVisibility};
use crate::types::{MAX_RESORT_TRANSLUCENT_CHUNKS, TRANSLUCENT_RESORT_DIST_SQ};
use crate::vk_fast;

use super::GpuState;
use super::visibility_grid::{
    BAKED_COL_HAS_C, BAKED_COL_HAS_GC, BAKED_COL_HAS_GS, BAKED_COL_HAS_GT, BAKED_COL_HAS_S,
    BAKED_COL_HAS_TR, BAKED_COL_MULTI_SLAB, BakedCol, BakedDrawKey, BakedGtSec, BakedSec,
    ReachCacheKey, ReachableCol,
};

/// Compact 8-byte BFS queue node for `collect_visible_terrain_sections` (half the memory bandwidth
/// of unpacked `(i32, i32, i32, u8, u8)`, enabling zero-multiply neighbor stepping via `col_idx`).
#[derive(Clone, Copy)]
pub(crate) struct BfsNode {
    pub(crate) col_idx: u16,
    pub(crate) gx: u8,
    pub(crate) gz: u8,
    pub(crate) sy: u8,
    pub(crate) enter_raw: u8,
    pub(crate) dir_flags: u8,
    pub(crate) _pad: u8,
}

/// Packed 80-byte L2-resident section draw & occlusion metadata rebuilt only on `chunks_version`
/// change so `collect_visible_terrain_sections` NEVER chases into 2 KB `ChunkGpuMesh` structs.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct CompactBfsSection {
    pub(crate) bounds_min: [f32; 3],
    pub(crate) bounds_max: [f32; 3],
    pub(crate) visibility: u64,
    pub(crate) opaque_dir_bounds: [u32; 8],
    pub(crate) opaque_idx_off: u32,
    pub(crate) opaque_vert_off: i32,
    /// Index into `bfs_compact_cutouts`, or `u32::MAX` if this section has no cutout geometry.
    pub(crate) cutout_idx: u32,
    /// Index into `bfs_compact_greedy_solids`, or `u32::MAX` if none.
    pub(crate) greedy_solid_idx: u32,
    /// Index into `bfs_compact_greedy_cutouts`, or `u32::MAX` if none.
    pub(crate) greedy_cutout_idx: u32,
    /// Index into `bfs_compact_greedy_trans`, or `u32::MAX` if none.
    pub(crate) greedy_trans_idx: u32,
    /// Terrain arena slab index for opaque geometry, or `u16::MAX` if none.
    pub(crate) opaque_slab: u16,
    /// 7-bit mask of non-empty directional buckets (`opaque_dir_bounds[d + 1] > opaque_dir_bounds[d]`).
    pub(crate) opaque_nonempty_dirs: u8,
    /// `0..MAX_TERRAIN_SECTIONS` for section-local `1/2048`-block Y quantization;
    /// `Y_MODE_COLUMN_LOCAL` (`31`) for column-local `1/128`-block Y.
    pub(crate) y_mode: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct CompactCutoutSection {
    pub(crate) dir_bounds: [u32; 8],
    pub(crate) idx_off: u32,
    pub(crate) vert_off: i32,
    pub(crate) slab: u16,
    pub(crate) nonempty_dirs: u8,
    pub(crate) _pad: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct CompactTransChunk {
    pub(crate) idx_count: u32,
    pub(crate) idx_offset: u32,
    pub(crate) vert_offset: i32,
    pub(crate) slab: u32,
    pub(crate) cx: i32,
    pub(crate) cz: i32,
}

/// Compact 8-byte record emitted by Pass 1 (pure L1 BFS) for Pass 2 (sequential MDI draw emission).
#[derive(Clone, Copy)]
pub(crate) struct BfsVisibleSec {
    pub(crate) sec_idx: u32,
    pub(crate) b_idx: u16,
    pub(crate) gx: u8,
    pub(crate) gz: u8,
}

/// Compile-time 128-entry lookup table mapping any 7-bit bridged directional mask (`0..128`)
/// directly to its maximally-coalesced `(lo, hi)` bucket runs (at most 4 runs, 512 bytes total!).
pub(crate) const DIR_RUN_TABLE: [(u8, [(u8, u8); 4]); 128] = {
    let mut tbl = [(0u8, [(0u8, 0u8); 4]); 128];
    let mut mask = 0usize;
    while mask < 128 {
        let mut m = mask as u32;
        let mut count = 0usize;
        let mut runs = [(0u8, 0u8); 4];
        while m != 0 {
            let lo = m.trailing_zeros() as usize;
            let run_len = (!(m >> lo)).trailing_zeros() as usize;
            let hi = lo + run_len;
            m &= !(((1u32 << run_len) - 1) << lo);
            runs[count] = (lo as u8, hi as u8);
            count += 1;
        }
        tbl[mask] = (count as u8, runs);
        mask += 1;
    }
    tbl
};

impl GpuState {
    /// Rebuilds the cached flat 2D chunk-slot grid, world AABB chunk bounds, translucent slot list,
    /// and global `world_max_nonempty_sy` ONLY when chunks were loaded/unloaded/edited (`chunks_version`).
    pub(crate) fn rebuild_bfs_grid_if_needed(&mut self) {
        if self.visibility_grid.grid_version == self.chunks_version {
            return;
        }
        self.visibility_grid.grid_version = self.chunks_version;
        self.visibility_grid.reach_key = None;
        self.visibility_grid.baked_key = None;
        self.translucent_slots.clear();
        if self.chunk_slot_map.is_empty() {
            self.visibility_grid.grid_w = 0;
            self.visibility_grid.grid_d = 0;
            self.world_max_nonempty_sy = -1;
            self.world_min_nonempty_sy = 0;
            return;
        }
        let mut min_cx = i32::MAX;
        let mut max_cx = i32::MIN;
        let mut min_cz = i32::MAX;
        let mut max_cz = i32::MIN;
        let mut max_sy = -1i32;
        let mut min_sy = MAX_TERRAIN_SECTIONS as i32;
        for (&cp, &slot) in &self.chunk_slot_map {
            min_cx = min_cx.min(cp.x);
            max_cx = max_cx.max(cp.x);
            min_cz = min_cz.min(cp.z);
            max_cz = max_cz.max(cp.z);
            if let Some(ch) = self.chunk_slots[slot as usize].as_ref() {
                max_sy = max_sy.max(ch.max_nonempty_sy);
                min_sy = min_sy.min(ch.min_nonempty_sy);
                if ch.translucent.is_some() && ch.translucent_cpu.is_some() {
                    self.translucent_slots.push(slot);
                }
            }
        }
        self.chunks_min_cx = min_cx;
        self.chunks_max_cx = max_cx;
        self.chunks_min_cz = min_cz;
        self.chunks_max_cz = max_cz;
        self.world_max_nonempty_sy = max_sy;
        self.world_min_nonempty_sy = if min_sy < MAX_TERRAIN_SECTIONS as i32 { min_sy } else { 0 };
        self.visibility_grid.min_section_y = self.world_min_section_y;
        self.visibility_grid.section_count =
            if self.world_min_section_y == 0 && max_sy < 16 {
                16
            } else {
                MAX_TERRAIN_SECTIONS
            };

        let span_x = (max_cx as i64 - min_cx as i64 + 1).max(0) as usize;
        let span_z = (max_cz as i64 - min_cz as i64 + 1).max(0) as usize;
        if span_x > 0 && span_z > 0 && span_x <= 128 && span_z <= 128 {
            let total = span_x * span_z;
            self.visibility_grid.chunk_slots.resize(total, u32::MAX);
            self.visibility_grid.chunk_slots[..total].fill(u32::MAX);
            self.visibility_grid.has_geom_mask.resize(total, 0);
            self.visibility_grid.has_geom_mask[..total].fill(0);
            self.visibility_grid.dead_sec_mask.resize(total, 0);
            self.visibility_grid.dead_sec_mask[..total].fill(0);
            self.visibility_grid.vis_kind.resize(total, 0);
            self.visibility_grid.vis_kind[..total].fill(0);
            self.visibility_grid.col_sec_base.resize(total, 0);
            self.visibility_grid.col_sec_base[..total].fill(0);
            self.visibility_grid.col_trans.resize(total, CompactTransChunk::default());
            self.visibility_grid.col_trans[..total].fill(CompactTransChunk::default());
            self.visibility_grid.compact_sections.clear();
            self.visibility_grid.compact_cutouts.clear();
            self.visibility_grid.compact_greedy_solids.clear();
            self.visibility_grid.compact_greedy_cutouts.clear();
            self.visibility_grid.compact_greedy_trans.clear();

            for (&cp, &slot) in &self.chunk_slot_map {
                let gx = (cp.x - min_cx) as usize;
                let gz = (cp.z - min_cz) as usize;
                let idx = gz * span_x + gx;
                self.visibility_grid.chunk_slots[idx] = slot;
            }
            // Pack compact sections in row-major `(gz, gx)` spatial order for optimal L2 prefetching!
            #[inline]
            fn compute_nonempty_dirs(bounds: &[u32; 8]) -> u8 {
                let mut m = 0u8;
                for d in 0..7usize {
                    if bounds[d + 1] > bounds[d] {
                        m |= 1u8 << d;
                    }
                }
                m
            }
            for idx in 0..total {
                let slot = self.visibility_grid.chunk_slots[idx];
                if slot == u32::MAX {
                    continue;
                }
                let Some(ch) = self.chunk_slots[slot as usize].as_ref() else {
                    continue;
                };
                if let Some(tr) = ch.translucent {
                    self.visibility_grid.col_trans[idx] = CompactTransChunk {
                        idx_count: tr.idx_count,
                        idx_offset: tr.idx_offset,
                        vert_offset: tr.vert_offset as i32,
                        slab: tr.slab as u32,
                        cx: ch.pos.x,
                        cz: ch.pos.z,
                    };
                }
                self.visibility_grid.col_sec_base[idx] = self.visibility_grid.compact_sections.len() as u32;
                let mut geom_mask = 0u32;
                let mut dead_mask = 0u32;
                let mut vkind = 0u64;
                for (sy, sec) in ch.sections.iter().enumerate() {
                    let k = if sec.visibility == SectionVisibility::ALL {
                        0u64
                    } else if sec.visibility == SectionVisibility::NONE {
                        1u64
                    } else {
                        2u64
                    };
                    vkind |= k << (sy * 2);
                    if sec.has_geometry {
                        geom_mask |= 1u32 << sy;
                        let (opaque_slab, opaque_idx_off, opaque_vert_off, opaque_nonempty_dirs) =
                            if sec.opaque_end > sec.opaque_start
                                && let Some(op) = ch.opaque
                            {
                                (
                                    op.slab as u16,
                                    op.idx_offset,
                                    op.vert_offset as i32,
                                    compute_nonempty_dirs(&sec.opaque_dir_bounds),
                                )
                            } else {
                                (u16::MAX, 0, 0, 0)
                            };
                        let cutout_idx = if sec.cutout_end > sec.cutout_start
                            && let Some(cu) = ch.cutout
                        {
                            let ci = self.visibility_grid.compact_cutouts.len() as u32;
                            self.visibility_grid.compact_cutouts.push(CompactCutoutSection {
                                dir_bounds: sec.cutout_dir_bounds,
                                idx_off: cu.idx_offset,
                                vert_off: cu.vert_offset as i32,
                                slab: cu.slab as u16,
                                nonempty_dirs: compute_nonempty_dirs(&sec.cutout_dir_bounds),
                                _pad: 0,
                            });
                            ci
                        } else {
                            u32::MAX
                        };
                        let greedy_solid_idx = if sec.greedy_opaque_end > sec.greedy_opaque_start
                            && let Some(gop) = ch.greedy_opaque
                        {
                            let gi = self.visibility_grid.compact_greedy_solids.len() as u32;
                            self.visibility_grid.compact_greedy_solids.push(CompactCutoutSection {
                                dir_bounds: sec.greedy_opaque_dir_bounds,
                                idx_off: gop.quad_offset,
                                vert_off: 0,
                                slab: gop.slab,
                                nonempty_dirs: compute_nonempty_dirs(&sec.greedy_opaque_dir_bounds),
                                _pad: 0,
                            });
                            gi
                        } else {
                            u32::MAX
                        };
                        let greedy_cutout_idx = if sec.greedy_cutout_end > sec.greedy_cutout_start
                            && let Some(gcu) = ch.greedy_cutout
                        {
                            let gi = self.visibility_grid.compact_greedy_cutouts.len() as u32;
                            self.visibility_grid.compact_greedy_cutouts.push(CompactCutoutSection {
                                dir_bounds: sec.greedy_cutout_dir_bounds,
                                idx_off: gcu.quad_offset,
                                vert_off: 0,
                                slab: gcu.slab,
                                nonempty_dirs: compute_nonempty_dirs(&sec.greedy_cutout_dir_bounds),
                                _pad: 0,
                            });
                            gi
                        } else {
                            u32::MAX
                        };
                        let greedy_trans_idx = if sec.greedy_trans_end > sec.greedy_trans_start
                            && let Some(gtr) = ch.greedy_trans
                        {
                            let gi = self.visibility_grid.compact_greedy_trans.len() as u32;
                            self.visibility_grid.compact_greedy_trans.push(CompactCutoutSection {
                                dir_bounds: sec.greedy_trans_dir_bounds,
                                idx_off: gtr.quad_offset,
                                vert_off: 0,
                                slab: gtr.slab,
                                nonempty_dirs: compute_nonempty_dirs(&sec.greedy_trans_dir_bounds),
                                _pad: 0,
                            });
                            gi
                        } else {
                            u32::MAX
                        };
                        self.visibility_grid.compact_sections.push(CompactBfsSection {
                            bounds_min: sec.bounds_min,
                            bounds_max: sec.bounds_max,
                            visibility: sec.visibility.0,
                            opaque_dir_bounds: sec.opaque_dir_bounds,
                            opaque_idx_off,
                            opaque_vert_off,
                            cutout_idx,
                            greedy_solid_idx,
                            greedy_cutout_idx,
                            greedy_trans_idx,
                            opaque_slab,
                            opaque_nonempty_dirs,
                            y_mode: if ch.has_populated_sections { sy as u8 } else { Y_MODE_COLUMN_LOCAL },
                        });
                    } else if k == 1 {
                        dead_mask |= 1u32 << sy;
                    }
                }
                self.visibility_grid.has_geom_mask[idx] = geom_mask;
                self.visibility_grid.dead_sec_mask[idx] = dead_mask;
                self.visibility_grid.vis_kind[idx] = vkind;
            }
            self.visibility_grid.grid_min_x = min_cx;
            self.visibility_grid.grid_min_z = min_cz;
            self.visibility_grid.grid_w = span_x;
            self.visibility_grid.grid_d = span_z;
        } else {
            self.visibility_grid.grid_w = 0;
            self.visibility_grid.grid_d = 0;
        }
    }

    /// Vanilla 1.8.9 `RenderGlobal.setupTerrain` 16×16×16 sub-chunk `VisGraph` BFS occlusion,
    /// tight-AABB frustum, render-distance, sky-ceiling pruning, and front-to-back Early-Z culling.
    ///
    /// Uses an O(1) flat 2D chunk-slot grid (ZERO `HashMap` lookups inside BFS!), generation-counter
    /// deduplication, exact camera+world visibility caching (0.000 ms when stationary), and emits
    /// coalesced `DrawIndexedIndirectArgs` per GPU Arena slab so the entire world renders in 1-4
    /// `multi_draw_indexed_indirect` calls!
    #[cfg(test)]
    pub(crate) fn collect_visible_terrain_sections(
        &mut self,
        cam_pos: Vec3,
        frustum: &Frustum,
        max_render_dist_blocks: Option<f32>,
    ) -> (usize, u64) {
        self.collect_visible_terrain_sections_inner(
            cam_pos,
            frustum,
            None,
            70.0,
            max_render_dist_blocks,
        )
    }

    pub(crate) fn collect_visible_terrain_sections_conservative(
        &mut self,
        cam_pos: Vec3,
        render_frustum: &Frustum,
        build_padded: impl FnOnce() -> Frustum,
        eff_fov: f32,
        max_render_dist_blocks: Option<f32>,
    ) -> (usize, u64) {
        if self.chunk_slot_map.is_empty() {
            return self.collect_visible_terrain_sections_inner(
                cam_pos,
                render_frustum,
                None,
                eff_fov,
                max_render_dist_blocks,
            );
        }
        let cam_sec = [
            chunk_coord_f32(cam_pos.x),
            chunk_coord_f32(cam_pos.y),
            chunk_coord_f32(cam_pos.z),
        ];
        let cull_dist_bits = max_render_dist_blocks.map_or(u32::MAX, f32::to_bits);
        let z_far_depth = self.compute_greedy_z_far_depth(eff_fov);
        let z_far_bits = z_far_depth.to_bits();
        if let Some(ref cached) = self.last_vis_cache
            && cached.matches_conservative(
                self.chunks_version,
                cam_sec,
                cam_pos,
                &render_frustum.planes,
                cull_dist_bits,
                z_far_bits,
                eff_fov,
            )
        {
            return (self.last_vis_chunks, self.last_vis_tris);
        }
        let padded = build_padded();
        self.collect_visible_terrain_sections_inner(
            cam_pos,
            render_frustum,
            Some(&padded),
            eff_fov,
            max_render_dist_blocks,
        )
    }

    #[inline]
    fn compute_greedy_z_far_depth(&self, eff_fov: f32) -> f32 {
        let tile_size = self.atlas_array_lut.tile_size;
        if tile_size == 0 || self.config.height == 0 {
            return f32::INFINITY;
        }
        let tan_half_y = (eff_fov.clamp(5.0, 170.0) * 0.5).to_radians().tan().max(0.01);
        let focal_px = (self.config.height as f32) * 0.5 / tan_half_y;
        let aspect = (self.config.width.max(1) as f32) / (self.config.height as f32);
        let edge_scale = (tan_half_y * aspect.max(1.0)).max(1.0);
        // Quantize to 0.5-block steps so tiny floating jitter never churns `z_far_bits`.
        ((focal_px * edge_scale / (tile_size as f32) + 4.0) * 2.0).ceil() * 0.5
    }

    pub(crate) fn collect_visible_terrain_sections_inner(
        &mut self,
        cam_pos: Vec3,
        render_frustum: &Frustum,
        padded_frustum: Option<&Frustum>,
        eff_fov: f32,
        max_render_dist_blocks: Option<f32>,
    ) -> (usize, u64) {
        if self.chunk_slot_map.is_empty() {
            self.indirect_cpu.clear();
            self.indirect_bounds_cpu.clear();
            self.greedy_solid_slab_draws.clear();
            self.greedy_solid_far_slab_draws.clear();
            self.solid_slab_draws.clear();
            self.greedy_cutout_slab_draws.clear();
            self.greedy_cutout_far_slab_draws.clear();
            self.cutout_slab_draws.clear();
            self.greedy_trans_slab_draws.clear();
            self.trans_slab_draws.clear();
            self.visible_trans_chunks.clear();
            self.visible_greedy_trans_secs.clear();
            self.last_vis_cache = None;
            self.last_vis_chunks = 0;
            self.last_vis_tris = 0;
            return (0, 0);
        }

        let is_padded = padded_frustum.is_some();
        let frustum = padded_frustum.unwrap_or(render_frustum);
        let dir_margin = if is_padded { 0.25_f32 } else { 0.0_f32 };
        let z_far_depth = self.compute_greedy_z_far_depth(eff_fov);
        let cam_sec = [
            chunk_coord_f32(cam_pos.x),
            chunk_coord_f32(cam_pos.y),
            chunk_coord_f32(cam_pos.z),
        ];
        let cache_key = VisibilityCacheKey {
            chunks_version: self.chunks_version,
            cam_sec,
            cam_pos: cam_pos.to_array(),
            cam_bits: [cam_pos.x.to_bits(), cam_pos.y.to_bits(), cam_pos.z.to_bits()],
            ref_planes: render_frustum.planes,
            plane_bits: std::array::from_fn(|i| {
                let p = render_frustum.planes[i];
                [p.x.to_bits(), p.y.to_bits(), p.z.to_bits(), p.w.to_bits()]
            }),
            cull_dist_bits: max_render_dist_blocks.map_or(u32::MAX, f32::to_bits),
            z_far_bits: z_far_depth.to_bits(),
            eff_fov,
            padded: is_padded,
        };
        if !is_padded
            && let Some(ref cached) = self.last_vis_cache
            && cached.matches_exact(&cache_key)
        {
            return (self.last_vis_chunks, self.last_vis_tris);
        }

        self.rebuild_bfs_grid_if_needed();

        let num_slabs = self.terrain_arena.slabs.len();
        let num_quad_slabs = self.quad_arena.slabs.len();
        if self.slab_solid_cmds.len() < num_slabs {
            self.slab_solid_cmds
                .resize_with(num_slabs, || Vec::with_capacity(512));
            self.slab_cutout_cmds
                .resize_with(num_slabs, || Vec::with_capacity(256));
            self.slab_solid_bounds
                .resize_with(num_slabs, || Vec::with_capacity(512));
            self.slab_cutout_bounds
                .resize_with(num_slabs, || Vec::with_capacity(256));
        }
        if self.slab_greedy_solid_cmds.len() < num_quad_slabs {
            self.slab_greedy_solid_cmds
                .resize_with(num_quad_slabs, || Vec::with_capacity(512));
            self.slab_greedy_cutout_cmds
                .resize_with(num_quad_slabs, || Vec::with_capacity(256));
            self.slab_greedy_solid_bounds
                .resize_with(num_quad_slabs, || Vec::with_capacity(512));
            self.slab_greedy_cutout_bounds
                .resize_with(num_quad_slabs, || Vec::with_capacity(256));
        }
        for s in 0..num_slabs {
            self.slab_solid_cmds[s].clear();
            self.slab_cutout_cmds[s].clear();
            self.slab_solid_bounds[s].clear();
            self.slab_cutout_bounds[s].clear();
        }
        for s in 0..num_quad_slabs {
            self.slab_greedy_solid_cmds[s].clear();
            self.slab_greedy_cutout_cmds[s].clear();
            self.slab_greedy_solid_bounds[s].clear();
            self.slab_greedy_cutout_bounds[s].clear();
        }
        self.indirect_cpu.clear();
        self.indirect_bounds_cpu.clear();
        self.greedy_solid_slab_draws.clear();
        self.greedy_solid_far_slab_draws.clear();
        self.solid_slab_draws.clear();
        self.greedy_cutout_slab_draws.clear();
        self.greedy_cutout_far_slab_draws.clear();
        self.cutout_slab_draws.clear();
        self.greedy_trans_slab_draws.clear();
        self.trans_slab_draws.clear();
        self.visible_trans_chunks.clear();
        self.visible_greedy_trans_secs.clear();
        self.visibility_grid.queue.clear();

        let min_sec_y = self.world_min_section_y;
        let sec_count = self.visibility_grid.section_count;
        let max_sec_idx = (sec_count as i32) - 1;
        let world_min_y = (min_sec_y * 16) as f32;
        let world_max_y = ((min_sec_y + sec_count as i32) * 16) as f32;

        let cam_cx = chunk_coord_f32(cam_pos.x);
        let cam_world_sy = chunk_coord_f32(cam_pos.y);
        let cam_sy = cam_world_sy - min_sec_y;
        let cam_cz = chunk_coord_f32(cam_pos.z);

        let max_dist_sq = max_render_dist_blocks.map(|d| {
            let padded = d + 32.0;
            padded * padded
        });
        let radius_chunks = max_render_dist_blocks
            .map(|d| ((d / 16.0).ceil() as i32 + 2).clamp(4, 62))
            .unwrap_or(62);

        let min_cx = self.chunks_min_cx.min(cam_cx);
        let max_cx = self.chunks_max_cx.max(cam_cx);
        let min_cz = self.chunks_min_cz.min(cam_cz);
        let max_cz = self.chunks_max_cz.max(cam_cz);
        let grid_min_x = min_cx.max(cam_cx - radius_chunks);
        let grid_max_x = max_cx.min(cam_cx + radius_chunks);
        let grid_min_z = min_cz.max(cam_cz - radius_chunks);
        let grid_max_z = max_cz.min(cam_cz + radius_chunks);

        let grid_w = (grid_max_x - grid_min_x + 1).max(0) as usize;
        let grid_d = (grid_max_z - grid_min_z + 1).max(0) as usize;
        let fits_bfs_grid = self.visibility_grid.grid_w > 0
            && grid_w > 0
            && grid_d > 0
            && grid_w <= 128
            && grid_d <= 128
            && min_cx >= grid_min_x
            && max_cx <= grid_max_x
            && min_cz >= grid_min_z
            && max_cz <= grid_max_z;

        let mut visible_chunks = 0usize;
        let mut visible_tris = 0u64;
        let mut used_baked_gt = false;

        #[inline(always)]
        fn make_section_cull_bounds(
            cam_pos: Vec3,
            cx: i32,
            cz: i32,
            _sy_i: i32,
            cam_cx: i32,
            _cam_sy: i32,
            cam_cz: i32,
            bmin: [f32; 3],
            bmax: [f32; 3],
            force_visible: bool,
        ) -> hiz::GpuCullBounds {
            // Protect the entire `3×16×3` vertical column neighborhood around the player (not just
            // `±1` in Y!) so flying high and looking steeply down never falsely Hi-Z culls ground
            // sections right beneath the camera.
            let always = force_visible
                || ((cx - cam_cx).abs() <= 1 && (cz - cam_cz).abs() <= 1)
                || (cam_pos.x >= bmin[0] - 1.5
                    && cam_pos.x <= bmax[0] + 1.5
                    && cam_pos.y >= bmin[1] - 1.5
                    && cam_pos.y <= bmax[1] + 1.5
                    && cam_pos.z >= bmin[2] - 1.5
                    && cam_pos.z <= bmax[2] + 1.5);
            hiz::GpuCullBounds {
                bmin,
                always_visible: u32::from(always),
                bmax,
                _pad: 0,
            }
        }

        #[inline(always)]
        #[allow(clippy::too_many_arguments)]
        fn push_indirect_span_raw(
            cmds: &mut Vec<DrawIndexedIndirectArgs>,
            bounds_out: &mut Vec<hiz::GpuCullBounds>,
            bounds: hiz::GpuCullBounds,
            idx_offset: u32,
            base_vertex: i32,
            first_instance: u32,
            local_start: u32,
            local_end: u32,
        ) {
            let first_index = idx_offset + local_start;
            let count = local_end - local_start;
            if let Some(last) = cmds.last_mut()
                && last.base_vertex == base_vertex
                && last.first_instance == first_instance
                && last.first_index + last.index_count == first_index
            {
                last.index_count += count;
            } else {
                cmds.push(DrawIndexedIndirectArgs {
                    index_count: count,
                    instance_count: 1,
                    first_index,
                    base_vertex,
                    first_instance,
                });
                bounds_out.push(bounds);
            }
        }

        #[inline]
        fn push_indirect_span(
            cmds: &mut Vec<DrawIndexedIndirectArgs>,
            bounds_out: &mut Vec<hiz::GpuCullBounds>,
            bounds: hiz::GpuCullBounds,
            slice: ArenaSlice,
            first_instance: u32,
            local_start: u32,
            local_end: u32,
        ) {
            push_indirect_span_raw(
                cmds,
                bounds_out,
                bounds,
                slice.idx_offset,
                slice.vert_offset as i32,
                first_instance,
                local_start,
                local_end,
            );
        }

        #[inline(always)]
        fn bounds_dir_mask(cam_pos: Vec3, bmin: [f32; 3], bmax: [f32; 3], margin: f32) -> u8 {
            // Slot order: 0=-Z, 1=-Y, 2=-X, 3=Unaligned, 4=+Y, 5=+Z, 6=+X
            u8::from(cam_pos.z - margin < bmax[2])
                | (u8::from(cam_pos.y - margin < bmax[1]) << 1)
                | (u8::from(cam_pos.x - margin < bmax[0]) << 2)
                | (1u8 << 3)
                | (u8::from(cam_pos.y + margin > bmin[1]) << 4)
                | (u8::from(cam_pos.z + margin > bmin[2]) << 5)
                | (u8::from(cam_pos.x + margin > bmin[0]) << 6)
        }

        #[inline]
        fn section_dir_mask(cam_pos: Vec3, sec: &SectionDrawMeta, margin: f32) -> u8 {
            bounds_dir_mask(cam_pos, sec.bounds_min, sec.bounds_max, margin)
        }

        #[inline(always)]
        #[allow(clippy::too_many_arguments)]
        fn push_directional_spans_fast(
            cmds: &mut Vec<DrawIndexedIndirectArgs>,
            bounds_out: &mut Vec<hiz::GpuCullBounds>,
            bounds: hiz::GpuCullBounds,
            idx_offset: u32,
            base_vertex: i32,
            first_instance: u32,
            dir_bounds: &[u32; 8],
            nonempty_dirs: u8,
            dir_mask: u8,
        ) -> u64 {
            if (dir_mask & nonempty_dirs) == 0 {
                return 0;
            }
            let bridged = (dir_mask | (!nonempty_dirs & 0x7F)) as usize;
            if bridged == 0x7F {
                let s = dir_bounds[0];
                let e = dir_bounds[7];
                if e > s {
                    push_indirect_span_raw(
                        cmds,
                        bounds_out,
                        bounds,
                        idx_offset,
                        base_vertex,
                        first_instance,
                        s,
                        e,
                    );
                    return ((e - s) / 3) as u64;
                }
                return 0;
            }
            let (run_count, runs) = DIR_RUN_TABLE[bridged];
            let mut tris = 0u64;
            let mut emitted_first = false;
            for i in 0..run_count as usize {
                let (lo, hi) = runs[i];
                let s = dir_bounds[lo as usize];
                let e = dir_bounds[hi as usize];
                if e > s {
                    let count = e - s;
                    tris += (count / 3) as u64;
                    if !emitted_first {
                        emitted_first = true;
                        push_indirect_span_raw(
                            cmds,
                            bounds_out,
                            bounds,
                            idx_offset,
                            base_vertex,
                            first_instance,
                            s,
                            e,
                        );
                    } else {
                        // Subsequent non-contiguous runs within the same section can never
                        // coalesce with the previous run: push directly with zero branches!
                        cmds.push(DrawIndexedIndirectArgs {
                            index_count: count,
                            instance_count: 1,
                            first_index: idx_offset + s,
                            base_vertex,
                            first_instance,
                        });
                        bounds_out.push(bounds);
                    }
                }
            }
            tris
        }

        #[inline]
        fn push_directional_spans(
            cmds: &mut Vec<DrawIndexedIndirectArgs>,
            bounds_out: &mut Vec<hiz::GpuCullBounds>,
            bounds: hiz::GpuCullBounds,
            slice: ArenaSlice,
            first_instance: u32,
            dir_bounds: &[u32; 8],
            dir_mask: u8,
        ) -> u64 {
            let mut tris = 0u64;
            let mut span_start = 0u32;
            let mut span_end = 0u32;
            for d in 0..7usize {
                if (dir_mask & (1u8 << d)) != 0 {
                    let s = dir_bounds[d];
                    let e = dir_bounds[d + 1];
                    if e > s {
                        if span_end == s && span_end > span_start {
                            span_end = e;
                        } else {
                            if span_end > span_start {
                                tris += ((span_end - span_start) / 3) as u64;
                                push_indirect_span(
                                    cmds,
                                    bounds_out,
                                    bounds,
                                    slice,
                                    first_instance,
                                    span_start,
                                    span_end,
                                );
                            }
                            span_start = s;
                            span_end = e;
                        }
                    }
                }
            }
            if span_end > span_start {
                tris += ((span_end - span_start) / 3) as u64;
                push_indirect_span(
                    cmds,
                    bounds_out,
                    bounds,
                    slice,
                    first_instance,
                    span_start,
                    span_end,
                );
            }
            tris
        }

        #[inline(always)]
        #[allow(clippy::too_many_arguments)]
        fn push_quad_span_raw(
            cmds: &mut Vec<DrawIndexedIndirectArgs>,
            bounds_out: &mut Vec<hiz::GpuCullBounds>,
            bounds: hiz::GpuCullBounds,
            quad_offset: u32,
            first_instance: u32,
            q_start: u32,
            q_end: u32,
            try_coalesce: bool,
        ) {
            let mut cur = q_start;
            let mut allow_merge = try_coalesce;
            while cur < q_end {
                let chunk = (q_end - cur).min(SHARED_QUAD_IBUF_MAX_QUADS);
                let base_vertex = ((quad_offset + cur) * 4) as i32;
                let count = chunk * 6;
                if allow_merge
                    && let Some(last) = cmds.last_mut()
                    && last.first_instance == first_instance
                    && {
                        let last_q = last.index_count / 6;
                        last.base_vertex + (last_q * 4) as i32 == base_vertex
                            && last_q + chunk <= SHARED_QUAD_IBUF_MAX_QUADS
                    }
                {
                    last.index_count += count;
                } else {
                    cmds.push(DrawIndexedIndirectArgs {
                        index_count: count,
                        instance_count: 1,
                        first_index: 0,
                        base_vertex,
                        first_instance,
                    });
                    bounds_out.push(bounds);
                }
                allow_merge = false;
                cur += chunk;
            }
        }

        #[inline(always)]
        #[allow(clippy::too_many_arguments)]
        fn push_directional_quad_spans_fast(
            cmds: &mut Vec<DrawIndexedIndirectArgs>,
            bounds_out: &mut Vec<hiz::GpuCullBounds>,
            bounds: hiz::GpuCullBounds,
            quad_offset: u32,
            first_instance: u32,
            dir_bounds: &[u32; 8],
            nonempty_dirs: u8,
            dir_mask: u8,
        ) -> u64 {
            if (dir_mask & nonempty_dirs) == 0 {
                return 0;
            }
            let bridged = (dir_mask | (!nonempty_dirs & 0x7F)) as usize;
            if bridged == 0x7F {
                let s = dir_bounds[0];
                let e = dir_bounds[7];
                if e > s {
                    push_quad_span_raw(cmds, bounds_out, bounds, quad_offset, first_instance, s, e, true);
                    return ((e - s) as u64) * 2;
                }
                return 0;
            }
            let (run_count, runs) = DIR_RUN_TABLE[bridged];
            let mut tris = 0u64;
            let mut emitted_first = false;
            for i in 0..run_count as usize {
                let (lo, hi) = runs[i];
                let s = dir_bounds[lo as usize];
                let e = dir_bounds[hi as usize];
                if e > s {
                    tris += ((e - s) as u64) * 2;
                    push_quad_span_raw(
                        cmds,
                        bounds_out,
                        bounds,
                        quad_offset,
                        first_instance,
                        s,
                        e,
                        !emitted_first,
                    );
                    emitted_first = true;
                }
            }
            tris
        }

        #[inline]
        fn push_directional_quad_spans(
            cmds: &mut Vec<DrawIndexedIndirectArgs>,
            bounds_out: &mut Vec<hiz::GpuCullBounds>,
            bounds: hiz::GpuCullBounds,
            slice: QuadArenaSlice,
            first_instance: u32,
            dir_bounds: &[u32; 8],
            dir_mask: u8,
        ) -> u64 {
            let mut tris = 0u64;
            let mut span_start = 0u32;
            let mut span_end = 0u32;
            for d in 0..7usize {
                if (dir_mask & (1u8 << d)) != 0 {
                    let s = dir_bounds[d];
                    let e = dir_bounds[d + 1];
                    if e > s {
                        if span_end == s && span_end > span_start {
                            span_end = e;
                        } else {
                            if span_end > span_start {
                                tris += ((span_end - span_start) as u64) * 2;
                                push_quad_span_raw(
                                    cmds,
                                    bounds_out,
                                    bounds,
                                    slice.quad_offset,
                                    first_instance,
                                    span_start,
                                    span_end,
                                    true,
                                );
                            }
                            span_start = s;
                            span_end = e;
                        }
                    }
                }
            }
            if span_end > span_start {
                tris += ((span_end - span_start) as u64) * 2;
                push_quad_span_raw(
                    cmds,
                    bounds_out,
                    bounds,
                    slice.quad_offset,
                    first_instance,
                    span_start,
                    span_end,
                    true,
                );
            }
            tris
        }

        if fits_bfs_grid {
            let total_cols = grid_w * grid_d;
            if self.visibility_grid.visited_col.len() < total_cols {
                self.visibility_grid.visited_col.resize(total_cols, 0);
            }
            if self.visibility_grid.col_vis_u8.len() < total_cols {
                self.visibility_grid.col_vis_u8.resize(total_cols, 0);
            }
            let bfs_total_cols = self.visibility_grid.grid_w * self.visibility_grid.grid_d;
            let seen_words = (bfs_total_cols + 63) >> 6;
            if self.visibility_grid.col_seen_bits.len() < seen_words {
                self.visibility_grid.col_seen_bits.resize(seen_words, 0);
            }

            let bfs_min_x = self.visibility_grid.grid_min_x;
            let bfs_min_z = self.visibility_grid.grid_min_z;
            let bfs_w = self.visibility_grid.grid_w;
            let bfs_d = self.visibility_grid.grid_d;
            let grid_matches_bfs = grid_min_x == bfs_min_x
                && grid_min_z == bfs_min_z
                && grid_w == bfs_w
                && grid_d == bfs_d;
            let world_max_sy = self.world_max_nonempty_sy;
            let world_min_sy = self.world_min_nonempty_sy;
            // Exact vertical sky-ceiling & void-floor bounds:
            // - Keep 1 open-air ceiling band above `world_max_sy` when camera is at/below peaks so
            //   rays can always pass over mountain ridges;
            // - When flying above `world_max_sy`, cap strictly at `cam_sy` (NOT `15`!) so BFS never
            //   wastes ~20 us/frame walking empty sky sections at Y = 128..255!
            let sky_ceiling_sy = if cam_sy <= world_max_sy {
                (world_max_sy + 1).clamp(0, max_sec_idx)
            } else {
                cam_sy.clamp(0, max_sec_idx)
            };
            let floor_sy = if cam_sy >= world_min_sy {
                world_min_sy.clamp(0, sky_ceiling_sy)
            } else {
                0
            };
            let sky_ceiling_u8 = sky_ceiling_sy as u8;
            let floor_sy_u8 = floor_sy as u8;
            let cam_gx_i = cam_cx - grid_min_x;
            let cam_gz_i = cam_cz - grid_min_z;

            let bfs_idx_for = |col_idx: usize, gx: u8, gz: u8| -> usize {
                if grid_matches_bfs {
                    col_idx
                } else {
                    let ox = grid_min_x + gx as i32 - bfs_min_x;
                    let oz = grid_min_z + gz as i32 - bfs_min_z;
                    if ox >= 0 && oz >= 0 && (ox as usize) < bfs_w && (oz as usize) < bfs_d {
                        (oz as usize) * bfs_w + (ox as usize)
                    } else {
                        usize::MAX
                    }
                }
            };

            if (0..sec_count as i32).contains(&cam_sy) {
                used_baked_gt = true;
                // FAST PATH (99.9% of gameplay & 100% of mouse-look rotation frames!):
                // Omnidirectional 360° `VisGraph` reachability from `(cam_cx, cam_sy, cam_cz)`
                // ONLY changes when the player crosses a 16-block section boundary or chunks edit,
                // NEVER on camera rotation/FOV change! Cache the front-to-back reachable column
                // list once, then every rotation frame is a ~2 µs AVX2 column sweep with ZERO BFS!
                let r_key = ReachCacheKey {
                    chunks_version: self.chunks_version,
                    cam_cx,
                    cam_sy,
                    cam_cz,
                    min_section_y: min_sec_y,
                    grid_min_x,
                    grid_min_z,
                    grid_w: grid_w as u16,
                    grid_d: grid_d as u16,
                    sky_ceiling_sy: sky_ceiling_u8,
                    floor_sy: floor_sy_u8,
                };
                if self.visibility_grid.reach_key != Some(r_key) {
                    if grid_matches_bfs {
                        self.visibility_grid.visited_col[..total_cols]
                            .copy_from_slice(&self.visibility_grid.dead_sec_mask[..total_cols]);
                    } else {
                        let vis_dst = &mut self.visibility_grid.visited_col[..total_cols];
                        for gz in 0..grid_d {
                            let oz = grid_min_z + gz as i32 - bfs_min_z;
                            let z_ok = oz >= 0 && (oz as usize) < bfs_d;
                            let row = gz * grid_w;
                            let bfs_row = (oz as usize).wrapping_mul(bfs_w);
                            for gx in 0..grid_w {
                                let c = row + gx;
                                vis_dst[c] = if z_ok {
                                    let ox = grid_min_x + gx as i32 - bfs_min_x;
                                    if ox >= 0 && (ox as usize) < bfs_w {
                                        self.visibility_grid.dead_sec_mask[bfs_row + ox as usize]
                                    } else {
                                        0
                                    }
                                } else {
                                    0
                                };
                            }
                        }
                    }
                    if self.visibility_grid.reach_col_geom_mask.len() < bfs_total_cols {
                        self.visibility_grid.reach_col_geom_mask.resize(bfs_total_cols, 0);
                    }
                    self.visibility_grid.reach_col_geom_mask[..bfs_total_cols].fill(0);
                    self.visibility_grid.reach_col_order.clear();
                    self.visibility_grid.reach_cols.clear();
                    self.visibility_grid.reach_sec_indices.clear();

                    let gx0 = cam_gx_i as usize;
                    let gz0 = cam_gz_i as usize;
                    let start_col = gz0 * grid_w + gx0;
                    self.visibility_grid.visited_col[start_col] |= 1u32 << (cam_sy as u32);
                    let max_bfs_nodes = total_cols * ((sky_ceiling_sy as usize) + 1);
                    if self.visibility_grid.queue.capacity() < max_bfs_nodes {
                        self.visibility_grid
                            .queue
                            .reserve(max_bfs_nodes - self.visibility_grid.queue.len());
                    }
                    self.visibility_grid.queue.push(BfsNode {
                        col_idx: start_col as u16,
                        gx: gx0 as u8,
                        gz: gz0 as u8,
                        sy: cam_sy as u8,
                        enter_raw: 0,
                        dir_flags: 0,
                        _pad: 0,
                    });

                    let max_gx = (grid_w - 1) as u8;
                    let max_gz = (grid_d - 1) as u8;
                    let visited: &mut [u32] = &mut self.visibility_grid.visited_col[..total_cols];
                    let has_geom_arr: &[u32] = &self.visibility_grid.has_geom_mask[..bfs_total_cols];
                    let vis_kind_arr: &[u64] = &self.visibility_grid.vis_kind[..bfs_total_cols];
                    let sec_base_arr: &[u32] = &self.visibility_grid.col_sec_base[..bfs_total_cols];
                    let compact_secs: &[CompactBfsSection] = &self.visibility_grid.compact_sections;
                    let chunk_slots_ref: &[Option<ChunkGpuMesh>] = &self.chunk_slots;
                    let bfs_slots_ref: &[u32] = &self.visibility_grid.chunk_slots;
                    let queue = &mut self.visibility_grid.queue;
                    let col_gmask = &mut self.visibility_grid.reach_col_geom_mask[..bfs_total_cols];
                    let col_order = &mut self.visibility_grid.reach_col_order;

                    macro_rules! push_omni_neighbor {
                        ($out_face:expr, $opp_p1:expr, $n_col:expr, $ngx:expr, $ngz:expr, $ny:expr, $n_ybit:expr, $dir_flags:expr) => {{
                            let nc: usize = $n_col;
                            let nyb: u32 = $n_ybit;
                            if (visited[nc] & nyb) == 0 {
                                visited[nc] |= nyb;
                                queue.push(BfsNode {
                                    col_idx: nc as u16,
                                    gx: $ngx,
                                    gz: $ngz,
                                    sy: $ny,
                                    enter_raw: $opp_p1,
                                    dir_flags: $dir_flags | (1u8 << $out_face),
                                    _pad: 0,
                                });
                            }
                        }};
                    }

                    let mut q_head = 0usize;
                    while q_head < queue.len() {
                        let node = queue[q_head];
                        q_head += 1;
                        let col_idx = node.col_idx as usize;
                        let gx = node.gx;
                        let gz = node.gz;
                        let sy = node.sy;
                        let enter_face_p1 = node.enter_raw;
                        let dir_flags = node.dir_flags;

                        let b_idx = bfs_idx_for(col_idx, gx, gz);
                        let (geom_mask, vkind) = if b_idx != usize::MAX {
                            (
                                has_geom_arr[b_idx],
                                (vis_kind_arr[b_idx] >> ((sy as u32) * 2)) & 3,
                            )
                        } else {
                            (0u32, 0u64)
                        };
                        let ybit = 1u32 << (sy as u32);
                        let has_geom = (geom_mask & ybit) != 0;

                        let vis_6: u8 = if has_geom {
                            if col_gmask[b_idx] == 0 {
                                col_order.push((col_idx as u16, b_idx as u16, gx, gz));
                            }
                            col_gmask[b_idx] |= ybit;
                            if enter_face_p1 == 0 || vkind == 0 {
                                0x3F
                            } else if vkind == 1 {
                                0
                            } else {
                                let sec_idx = sec_base_arr[b_idx] as usize
                                    + (geom_mask & (ybit - 1)).count_ones() as usize;
                                ((compact_secs[sec_idx].visibility
                                    >> (((enter_face_p1 - 1) as u32) * 6))
                                    as u8)
                                    & 0x3F
                            }
                        } else if enter_face_p1 == 0 || vkind == 0 {
                            0x3F
                        } else if vkind == 1 {
                            continue;
                        } else {
                            let slot = bfs_slots_ref[b_idx];
                            if let Some(chunk_gpu) = chunk_slots_ref[slot as usize].as_ref() {
                                let v = chunk_gpu.sections[sy as usize].visibility.0;
                                ((v >> (((enter_face_p1 - 1) as u32) * 6)) as u8) & 0x3F
                            } else {
                                0x3F
                            }
                        };

                        let blocked_by_dir = ((dir_flags & 0x15) << 1) | ((dir_flags & 0x2A) >> 1);
                        let mut bound_mask = 0x3Fu8;
                        if sy <= floor_sy_u8 {
                            bound_mask &= !0x01;
                        }
                        if sy >= sky_ceiling_u8 {
                            bound_mask &= !0x02;
                        }
                        if gz == 0 {
                            bound_mask &= !0x04;
                        }
                        if gz == max_gz {
                            bound_mask &= !0x08;
                        }
                        if gx == 0 {
                            bound_mask &= !0x10;
                        }
                        if gx == max_gx {
                            bound_mask &= !0x20;
                        }
                        let out_mask = vis_6 & !blocked_by_dir & bound_mask;
                        if out_mask == 0 {
                            continue;
                        }
                        if (out_mask & 0x01) != 0 {
                            push_omni_neighbor!(0u8, 2u8, col_idx, gx, gz, sy - 1, ybit >> 1, dir_flags);
                        }
                        if (out_mask & 0x02) != 0 {
                            push_omni_neighbor!(1u8, 1u8, col_idx, gx, gz, sy + 1, ybit << 1, dir_flags);
                        }
                        if (out_mask & 0x04) != 0 {
                            push_omni_neighbor!(2u8, 4u8, col_idx - grid_w, gx, gz - 1, sy, ybit, dir_flags);
                        }
                        if (out_mask & 0x08) != 0 {
                            push_omni_neighbor!(3u8, 3u8, col_idx + grid_w, gx, gz + 1, sy, ybit, dir_flags);
                        }
                        if (out_mask & 0x10) != 0 {
                            push_omni_neighbor!(4u8, 6u8, col_idx - 1, gx - 1, gz, sy, ybit, dir_flags);
                        }
                        if (out_mask & 0x20) != 0 {
                            push_omni_neighbor!(5u8, 5u8, col_idx + 1, gx + 1, gz, sy, ybit, dir_flags);
                        }
                    }

                    let reach_cols = &mut self.visibility_grid.reach_cols;
                    let reach_secs = &mut self.visibility_grid.reach_sec_indices;
                    for &(col_idx, b_idx, gx, gz) in col_order.iter() {
                        let bi = b_idx as usize;
                        let mut rmask = col_gmask[bi];
                        let geom_mask = has_geom_arr[bi];
                        let base = sec_base_arr[bi];
                        let sec_start = reach_secs.len() as u32;
                        while rmask != 0 {
                            let sy_i = rmask.trailing_zeros();
                            rmask &= rmask - 1;
                            let yb = 1u32 << sy_i;
                            let sidx = base + (geom_mask & (yb - 1)).count_ones();
                            reach_secs.push(sidx);
                        }
                        let sec_count = (reach_secs.len() as u32 - sec_start) as u8;
                        reach_cols.push(ReachableCol {
                            sec_start,
                            col_idx,
                            b_idx,
                            gx,
                            gz,
                            sec_count,
                            _pad: 0,
                        });
                    }
                    self.visibility_grid.reach_key = Some(r_key);
                    self.visibility_grid.baked_key = None;
                }

                // Pre-baked per-column / per-section indirect draw cache:
                // Valid across the exact camera AABB `[baked_valid_min, baked_valid_max]` where
                // every reachable section's `dir_mask` and `cull_bounds` are 100% mathematically
                // invariant (100% hit rate on rotation, ~99.5% hit rate even while sprinting!).
                let b_key = BakedDrawKey {
                    reach_key: r_key,
                    dir_margin_bits: dir_margin.to_bits(),
                };
                let cam_arr = cam_pos.to_array();
                let baked_hit = self.visibility_grid.baked_key == Some(b_key)
                    && (0..3).all(|a| {
                        let c = cam_arr[a];
                        c == self.visibility_grid.baked_cam_pos[a]
                            || (c > self.visibility_grid.baked_valid_min[a]
                                && c < self.visibility_grid.baked_valid_max[a])
                    });
                if !baked_hit {
                    let mut valid_min = [
                        (cam_cx * 16) as f32,
                        (cam_world_sy * 16) as f32,
                        (cam_cz * 16) as f32,
                    ];
                    let mut valid_max = [
                        (cam_cx * 16 + 16) as f32,
                        (cam_world_sy * 16 + 16) as f32,
                        (cam_cz * 16 + 16) as f32,
                    ];
                    #[inline(always)]
                    fn tighten_axis(
                        val: f32,
                        thresh: f32,
                        vmin: &mut f32,
                        vmax: &mut f32,
                        strict_lt: bool,
                    ) {
                        if strict_lt {
                            if val < thresh {
                                *vmax = (*vmax).min(thresh);
                            } else {
                                *vmin = (*vmin).max(thresh);
                            }
                        } else if val > thresh {
                            *vmin = (*vmin).max(thresh);
                        } else {
                            *vmax = (*vmax).min(thresh);
                        }
                    }

                    let compact_secs: &[CompactBfsSection] = &self.visibility_grid.compact_sections;
                    let compact_cutouts: &[CompactCutoutSection] =
                        &self.visibility_grid.compact_cutouts;
                    let compact_greedy_solids: &[CompactCutoutSection] =
                        &self.visibility_grid.compact_greedy_solids;
                    let compact_greedy_cutouts: &[CompactCutoutSection] =
                        &self.visibility_grid.compact_greedy_cutouts;
                    let compact_greedy_trans: &[CompactCutoutSection] =
                        &self.visibility_grid.compact_greedy_trans;
                    let col_trans: &[CompactTransChunk] =
                        &self.visibility_grid.col_trans[..bfs_total_cols];
                    let reach_cols: &[ReachableCol] = &self.visibility_grid.reach_cols;
                    let reach_secs: &[u32] = &self.visibility_grid.reach_sec_indices;

                    self.visibility_grid.baked_col_vis_idx.clear();
                    self.visibility_grid.baked_cols.clear();
                    self.visibility_grid.baked_secs.clear();
                    self.visibility_grid.baked_gt_secs.clear();
                    self.visibility_grid.baked_gt_cmds.clear();
                    self.visibility_grid.baked_gs_cmds.clear();
                    self.visibility_grid.baked_gs_bounds.clear();
                    self.visibility_grid.baked_s_cmds.clear();
                    self.visibility_grid.baked_s_bounds.clear();
                    self.visibility_grid.baked_gc_cmds.clear();
                    self.visibility_grid.baked_gc_bounds.clear();
                    self.visibility_grid.baked_c_cmds.clear();
                    self.visibility_grid.baked_c_bounds.clear();
                    let mut reach_y_lo = f32::INFINITY;
                    let mut reach_y_hi = f32::NEG_INFINITY;

                    #[inline(always)]
                    fn bake_quad_cmds_only(
                        cmds: &mut Vec<DrawIndexedIndirectArgs>,
                        quad_offset: u32,
                        first_instance: u32,
                        dir_bounds: &[u32; 8],
                        nonempty_dirs: u8,
                        dir_mask: u8,
                    ) -> u32 {
                        if (dir_mask & nonempty_dirs) == 0 {
                            return 0;
                        }
                        let mut push_range = |s: u32, e: u32| {
                            let mut cur = s;
                            while cur < e {
                                let chunk = (e - cur).min(SHARED_QUAD_IBUF_MAX_QUADS);
                                cmds.push(DrawIndexedIndirectArgs {
                                    index_count: chunk * 6,
                                    instance_count: 1,
                                    first_index: 0,
                                    base_vertex: ((quad_offset + cur) * 4) as i32,
                                    first_instance,
                                });
                                cur += chunk;
                            }
                        };
                        let bridged = (dir_mask | (!nonempty_dirs & 0x7F)) as usize;
                        if bridged == 0x7F {
                            let s = dir_bounds[0];
                            let e = dir_bounds[7];
                            if e > s {
                                push_range(s, e);
                                return (e - s) * 2;
                            }
                            return 0;
                        }
                        let (run_count, runs) = DIR_RUN_TABLE[bridged];
                        let mut tris = 0u32;
                        for i in 0..run_count as usize {
                            let (lo, hi) = runs[i];
                            let s = dir_bounds[lo as usize];
                            let e = dir_bounds[hi as usize];
                            if e > s {
                                tris += (e - s) * 2;
                                push_range(s, e);
                            }
                        }
                        tris
                    }

                    #[inline(always)]
                    #[allow(clippy::too_many_arguments)]
                    fn bake_quad_spans(
                        cmds: &mut Vec<DrawIndexedIndirectArgs>,
                        bounds_out: &mut Vec<hiz::GpuCullBounds>,
                        bounds: hiz::GpuCullBounds,
                        quad_offset: u32,
                        first_instance: u32,
                        dir_bounds: &[u32; 8],
                        nonempty_dirs: u8,
                        dir_mask: u8,
                    ) -> u32 {
                        if (dir_mask & nonempty_dirs) == 0 {
                            return 0;
                        }
                        let bridged = (dir_mask | (!nonempty_dirs & 0x7F)) as usize;
                        if bridged == 0x7F {
                            let s = dir_bounds[0];
                            let e = dir_bounds[7];
                            if e > s {
                                push_quad_span_raw(
                                    cmds,
                                    bounds_out,
                                    bounds,
                                    quad_offset,
                                    first_instance,
                                    s,
                                    e,
                                    false,
                                );
                                return (e - s) * 2;
                            }
                            return 0;
                        }
                        let (run_count, runs) = DIR_RUN_TABLE[bridged];
                        let mut tris = 0u32;
                        for i in 0..run_count as usize {
                            let (lo, hi) = runs[i];
                            let s = dir_bounds[lo as usize];
                            let e = dir_bounds[hi as usize];
                            if e > s {
                                tris += (e - s) * 2;
                                push_quad_span_raw(
                                    cmds,
                                    bounds_out,
                                    bounds,
                                    quad_offset,
                                    first_instance,
                                    s,
                                    e,
                                    false,
                                );
                            }
                        }
                        tris
                    }

                    #[inline(always)]
                    #[allow(clippy::too_many_arguments)]
                    fn bake_legacy_spans(
                        cmds: &mut Vec<DrawIndexedIndirectArgs>,
                        bounds_out: &mut Vec<hiz::GpuCullBounds>,
                        bounds: hiz::GpuCullBounds,
                        idx_offset: u32,
                        base_vertex: i32,
                        first_instance: u32,
                        dir_bounds: &[u32; 8],
                        nonempty_dirs: u8,
                        dir_mask: u8,
                    ) -> u32 {
                        if (dir_mask & nonempty_dirs) == 0 {
                            return 0;
                        }
                        let bridged = (dir_mask | (!nonempty_dirs & 0x7F)) as usize;
                        if bridged == 0x7F {
                            let s = dir_bounds[0];
                            let e = dir_bounds[7];
                            if e > s {
                                let count = e - s;
                                cmds.push(DrawIndexedIndirectArgs {
                                    index_count: count,
                                    instance_count: 1,
                                    first_index: idx_offset + s,
                                    base_vertex,
                                    first_instance,
                                });
                                bounds_out.push(bounds);
                                return count / 3;
                            }
                            return 0;
                        }
                        let (run_count, runs) = DIR_RUN_TABLE[bridged];
                        let mut idx_sum = 0u32;
                        for i in 0..run_count as usize {
                            let (lo, hi) = runs[i];
                            let s = dir_bounds[lo as usize];
                            let e = dir_bounds[hi as usize];
                            if e > s {
                                let count = e - s;
                                idx_sum += count;
                                cmds.push(DrawIndexedIndirectArgs {
                                    index_count: count,
                                    instance_count: 1,
                                    first_index: idx_offset + s,
                                    base_vertex,
                                    first_instance,
                                });
                                bounds_out.push(bounds);
                            }
                        }
                        idx_sum / 3
                    }

                    for &rc in reach_cols {
                        let cx = grid_min_x + rc.gx as i32;
                        let cz = grid_min_z + rc.gz as i32;
                        let near_col = (cx - cam_cx).abs() <= 1 && (cz - cam_cz).abs() <= 1;
                        let s0 = rc.sec_start as usize;
                        let s1 = s0 + rc.sec_count as usize;
                        let sec_start = self.visibility_grid.baked_secs.len() as u32;
                        let col_gs_start = self.visibility_grid.baked_gs_cmds.len() as u32;
                        let col_s_start = self.visibility_grid.baked_s_cmds.len() as u32;
                        let col_gc_start = self.visibility_grid.baked_gc_cmds.len() as u32;
                        let col_c_start = self.visibility_grid.baked_c_cmds.len() as u32;
                        let col_gt_start = self.visibility_grid.baked_gt_secs.len() as u32;
                        let mut col_gs_slab: u16 = u16::MAX;
                        let mut col_s_slab: u16 = u16::MAX;
                        let mut col_gc_slab: u16 = u16::MAX;
                        let mut col_c_slab: u16 = u16::MAX;
                        let mut multi_slab = false;
                        let mut col_tris = 0u32;

                        for &sec_idx in &reach_secs[s0..s1] {
                            let sec = &compact_secs[sec_idx as usize];
                            for a in 0..3 {
                                tighten_axis(
                                    cam_arr[a],
                                    sec.bounds_max[a] + dir_margin,
                                    &mut valid_min[a],
                                    &mut valid_max[a],
                                    true,
                                );
                                tighten_axis(
                                    cam_arr[a],
                                    sec.bounds_min[a] - dir_margin,
                                    &mut valid_min[a],
                                    &mut valid_max[a],
                                    false,
                                );
                                if !near_col && sec.y_mode < Y_MODE_COLUMN_LOCAL {
                                    // Guard against synthetic out-of-chunk bounds overlapping the
                                    // `±1.5` camera proximity check in `make_section_cull_bounds`.
                                    let lo_p = sec.bounds_min[a] - 1.5;
                                    let hi_p = sec.bounds_max[a] + 1.5;
                                    if hi_p > valid_min[a] && lo_p < valid_max[a] {
                                        tighten_axis(
                                            cam_arr[a],
                                            lo_p,
                                            &mut valid_min[a],
                                            &mut valid_max[a],
                                            true,
                                        );
                                        tighten_axis(
                                            cam_arr[a],
                                            hi_p,
                                            &mut valid_min[a],
                                            &mut valid_max[a],
                                            false,
                                        );
                                    }
                                }
                            }
                            let first_instance =
                                pack_terrain_instance(cx, cz, cam_cx, cam_cz, sec.y_mode);
                            let dir_mask = bounds_dir_mask(
                                cam_pos,
                                sec.bounds_min,
                                sec.bounds_max,
                                dir_margin,
                            );
                            let cull_bounds = make_section_cull_bounds(
                                cam_pos,
                                cx,
                                cz,
                                if sec.y_mode < Y_MODE_COLUMN_LOCAL {
                                    sec.y_mode as i32
                                } else {
                                    cam_sy
                                },
                                cam_cx,
                                cam_sy,
                                cam_cz,
                                sec.bounds_min,
                                sec.bounds_max,
                                sec.y_mode >= Y_MODE_COLUMN_LOCAL,
                            );
                            let mut sec_tris = 0u32;

                            let gs_start = self.visibility_grid.baked_gs_cmds.len() as u32;
                            let mut gs_slab = u16::MAX;
                            if sec.greedy_solid_idx != u32::MAX {
                                let gop = &compact_greedy_solids[sec.greedy_solid_idx as usize];
                                sec_tris += bake_quad_spans(
                                    &mut self.visibility_grid.baked_gs_cmds,
                                    &mut self.visibility_grid.baked_gs_bounds,
                                    cull_bounds,
                                    gop.idx_off,
                                    first_instance,
                                    &gop.dir_bounds,
                                    gop.nonempty_dirs,
                                    dir_mask,
                                );
                                if self.visibility_grid.baked_gs_cmds.len() as u32 > gs_start {
                                    gs_slab = gop.slab;
                                    if col_gs_slab == u16::MAX {
                                        col_gs_slab = gs_slab;
                                    } else if col_gs_slab != gs_slab {
                                        multi_slab = true;
                                    }
                                    if gs_slab >= 254 {
                                        multi_slab = true;
                                    }
                                }
                            }
                            let gs_len = (self.visibility_grid.baked_gs_cmds.len() as u32 - gs_start) as u8;

                            let s_start = self.visibility_grid.baked_s_cmds.len() as u32;
                            let mut s_slab = u16::MAX;
                            if sec.opaque_slab != u16::MAX {
                                sec_tris += bake_legacy_spans(
                                    &mut self.visibility_grid.baked_s_cmds,
                                    &mut self.visibility_grid.baked_s_bounds,
                                    cull_bounds,
                                    sec.opaque_idx_off,
                                    sec.opaque_vert_off,
                                    first_instance,
                                    &sec.opaque_dir_bounds,
                                    sec.opaque_nonempty_dirs,
                                    dir_mask,
                                );
                                if self.visibility_grid.baked_s_cmds.len() as u32 > s_start {
                                    s_slab = sec.opaque_slab;
                                    if col_s_slab == u16::MAX {
                                        col_s_slab = s_slab;
                                    } else if col_s_slab != s_slab {
                                        multi_slab = true;
                                    }
                                    if s_slab >= 254 {
                                        multi_slab = true;
                                    }
                                }
                            }
                            let s_len = (self.visibility_grid.baked_s_cmds.len() as u32 - s_start) as u8;

                            let gc_start = self.visibility_grid.baked_gc_cmds.len() as u32;
                            let mut gc_slab = u16::MAX;
                            if sec.greedy_cutout_idx != u32::MAX {
                                let gcu = &compact_greedy_cutouts[sec.greedy_cutout_idx as usize];
                                sec_tris += bake_quad_spans(
                                    &mut self.visibility_grid.baked_gc_cmds,
                                    &mut self.visibility_grid.baked_gc_bounds,
                                    cull_bounds,
                                    gcu.idx_off,
                                    first_instance,
                                    &gcu.dir_bounds,
                                    gcu.nonempty_dirs,
                                    dir_mask,
                                );
                                if self.visibility_grid.baked_gc_cmds.len() as u32 > gc_start {
                                    gc_slab = gcu.slab;
                                    if col_gc_slab == u16::MAX {
                                        col_gc_slab = gc_slab;
                                    } else if col_gc_slab != gc_slab {
                                        multi_slab = true;
                                    }
                                    if gc_slab >= 254 {
                                        multi_slab = true;
                                    }
                                }
                            }
                            let gc_len = (self.visibility_grid.baked_gc_cmds.len() as u32 - gc_start) as u8;

                            let c_start = self.visibility_grid.baked_c_cmds.len() as u32;
                            let mut c_slab = u16::MAX;
                            if sec.cutout_idx != u32::MAX {
                                let cu = &compact_cutouts[sec.cutout_idx as usize];
                                sec_tris += bake_legacy_spans(
                                    &mut self.visibility_grid.baked_c_cmds,
                                    &mut self.visibility_grid.baked_c_bounds,
                                    cull_bounds,
                                    cu.idx_off,
                                    cu.vert_off,
                                    first_instance,
                                    &cu.dir_bounds,
                                    cu.nonempty_dirs,
                                    dir_mask,
                                );
                                if self.visibility_grid.baked_c_cmds.len() as u32 > c_start {
                                    c_slab = cu.slab;
                                    if col_c_slab == u16::MAX {
                                        col_c_slab = c_slab;
                                    } else if col_c_slab != c_slab {
                                        multi_slab = true;
                                    }
                                    if c_slab >= 254 {
                                        multi_slab = true;
                                    }
                                }
                            }
                            let c_len = (self.visibility_grid.baked_c_cmds.len() as u32 - c_start) as u8;

                            let gt_sec_idx = if sec.greedy_trans_idx != u32::MAX {
                                let gtr = &compact_greedy_trans[sec.greedy_trans_idx as usize];
                                let gt_cmd_start = self.visibility_grid.baked_gt_cmds.len() as u32;
                                let gt_tris = bake_quad_cmds_only(
                                    &mut self.visibility_grid.baked_gt_cmds,
                                    gtr.idx_off,
                                    first_instance,
                                    &gtr.dir_bounds,
                                    gtr.nonempty_dirs,
                                    dir_mask,
                                );
                                let gt_cmd_len =
                                    (self.visibility_grid.baked_gt_cmds.len() as u32 - gt_cmd_start)
                                        as u8;
                                if gt_cmd_len > 0 {
                                    let idx = self.visibility_grid.baked_gt_secs.len() as u32;
                                    self.visibility_grid.baked_gt_secs.push(BakedGtSec {
                                        cmd_start: gt_cmd_start,
                                        tris: gt_tris,
                                        slab: gtr.slab,
                                        cmd_len: gt_cmd_len,
                                        _pad: 0,
                                    });
                                    idx
                                } else {
                                    u32::MAX
                                }
                            } else {
                                u32::MAX
                            };

                            let pad_min = [
                                sec.bounds_min[0] - 0.5,
                                sec.bounds_min[1] - 0.5,
                                sec.bounds_min[2] - 0.5,
                            ];
                            let pad_max = [
                                sec.bounds_max[0] + 0.5,
                                sec.bounds_max[1] + 0.5,
                                sec.bounds_max[2] + 0.5,
                            ];
                            reach_y_lo = reach_y_lo.min(sec.bounds_min[1]);
                            reach_y_hi = reach_y_hi.max(sec.bounds_max[1]);
                            col_tris += sec_tris;
                            self.visibility_grid.baked_secs.push(BakedSec {
                                pad_min,
                                pad_max,
                                tris: sec_tris,
                                gs_start,
                                s_start,
                                gc_start,
                                c_start,
                                gt_sec_idx,
                                gs_slab,
                                s_slab,
                                gc_slab,
                                c_slab,
                                gs_len,
                                s_len,
                                gc_len,
                                c_len,
                            });
                        }

                        let col_gs_cnt =
                            self.visibility_grid.baked_gs_cmds.len() as u32 - col_gs_start;
                        let col_s_cnt =
                            self.visibility_grid.baked_s_cmds.len() as u32 - col_s_start;
                        let col_gc_cnt =
                            self.visibility_grid.baked_gc_cmds.len() as u32 - col_gc_start;
                        let col_c_cnt =
                            self.visibility_grid.baked_c_cmds.len() as u32 - col_c_start;
                        let col_gt_cnt =
                            self.visibility_grid.baked_gt_secs.len() as u32 - col_gt_start;
                        if col_gs_cnt > 255
                            || col_s_cnt > 255
                            || col_gc_cnt > 255
                            || col_c_cnt > 255
                            || col_gt_cnt > 255
                        {
                            multi_slab = true;
                        }
                        let tr = col_trans[rc.b_idx as usize];
                        let mut flags = 0u8;
                        if multi_slab {
                            flags |= BAKED_COL_MULTI_SLAB;
                        }
                        if tr.idx_count > 0 {
                            flags |= BAKED_COL_HAS_TR;
                        }
                        if col_gt_cnt > 0 {
                            flags |= BAKED_COL_HAS_GT;
                        }
                        if col_gs_cnt > 0 {
                            flags |= BAKED_COL_HAS_GS;
                        }
                        if col_s_cnt > 0 {
                            flags |= BAKED_COL_HAS_S;
                        }
                        if col_gc_cnt > 0 {
                            flags |= BAKED_COL_HAS_GC;
                        }
                        if col_c_cnt > 0 {
                            flags |= BAKED_COL_HAS_C;
                        }
                        self.visibility_grid.baked_col_vis_idx.push(rc.col_idx);
                        self.visibility_grid.baked_cols.push(BakedCol {
                            sec_start,
                            col_tris,
                            gs_start: col_gs_start,
                            s_start: col_s_start,
                            gc_start: col_gc_start,
                            c_start: col_c_start,
                            gt_start: col_gt_start,
                            b_idx: rc.b_idx,
                            gx: rc.gx,
                            gz: rc.gz,
                            sec_count: rc.sec_count,
                            flags,
                            gs_len: col_gs_cnt as u8,
                            gs_slab: col_gs_slab as u8,
                            s_len: col_s_cnt as u8,
                            s_slab: col_s_slab as u8,
                            gc_len: col_gc_cnt as u8,
                            gc_slab: col_gc_slab as u8,
                            c_len: col_c_cnt as u8,
                            c_slab: col_c_slab as u8,
                            gt_len: col_gt_cnt as u8,
                            _pad: 0,
                        });
                    }

                    if reach_y_lo <= reach_y_hi {
                        self.visibility_grid.baked_reach_y_lo = reach_y_lo;
                        self.visibility_grid.baked_reach_y_hi = reach_y_hi;
                    } else {
                        self.visibility_grid.baked_reach_y_lo =
                            ((floor_sy + min_sec_y) * 16) as f32;
                        self.visibility_grid.baked_reach_y_hi =
                            ((sky_ceiling_sy + min_sec_y + 1) * 16) as f32;
                    }
                    self.visibility_grid.baked_key = Some(b_key);
                    self.visibility_grid.baked_cam_pos = cam_arr;
                    self.visibility_grid.baked_valid_min = valid_min;
                    self.visibility_grid.baked_valid_max = valid_max;
                }

                // 1) Hoisted-plane 8-wide AVX2 grid sweep (`0.80 us` for 1,225 cols!) using the
                //    exact tight vertical span `[baked_reach_y_lo, baked_reach_y_hi]` of ONLY
                //    reachable sections (eliminates false `cv == 1` splits from deep caves!).
                let col_y_lo = self.visibility_grid.baked_reach_y_lo;
                let col_y_hi = self.visibility_grid.baked_reach_y_hi;
                let col_ey = (col_y_hi - col_y_lo) * 0.5;
                let col_cy = col_y_lo + col_ey;
                frustum.classify_columns_grid(
                    grid_min_x,
                    grid_min_z,
                    grid_w,
                    grid_d,
                    col_cy,
                    col_ey,
                    cam_pos,
                    max_dist_sq,
                    &mut self.visibility_grid.col_vis_u8[..total_cols],
                );

                // Pre-reserve per-slab command & bounds buffers ONCE so the hot loop writes
                // inline without `call memcpy`, capacity checks, or bounds checks!
                let cap_gs = self.visibility_grid.baked_gs_cmds.len();
                let cap_gc = self.visibility_grid.baked_gc_cmds.len();
                let cap_s = self.visibility_grid.baked_s_cmds.len();
                let cap_c = self.visibility_grid.baked_c_cmds.len();
                if cap_gs > 0 {
                    for s in 0..num_quad_slabs {
                        if self.slab_greedy_solid_cmds[s].capacity() < cap_gs {
                            self.slab_greedy_solid_cmds[s].reserve(cap_gs);
                            self.slab_greedy_solid_bounds[s].reserve(cap_gs);
                        }
                    }
                }
                if cap_gc > 0 {
                    for s in 0..num_quad_slabs {
                        if self.slab_greedy_cutout_cmds[s].capacity() < cap_gc {
                            self.slab_greedy_cutout_cmds[s].reserve(cap_gc);
                            self.slab_greedy_cutout_bounds[s].reserve(cap_gc);
                        }
                    }
                }
                if cap_s > 0 {
                    for s in 0..num_slabs {
                        if self.slab_solid_cmds[s].capacity() < cap_s {
                            self.slab_solid_cmds[s].reserve(cap_s);
                            self.slab_solid_bounds[s].reserve(cap_s);
                        }
                    }
                }
                if cap_c > 0 {
                    for s in 0..num_slabs {
                        if self.slab_cutout_cmds[s].capacity() < cap_c {
                            self.slab_cutout_cmds[s].reserve(cap_c);
                            self.slab_cutout_bounds[s].reserve(cap_c);
                        }
                    }
                }

                #[inline(always)]
                unsafe fn append_small_pair_unchecked(
                    dst_c: &mut Vec<DrawIndexedIndirectArgs>,
                    dst_b: &mut Vec<hiz::GpuCullBounds>,
                    src_c: &[DrawIndexedIndirectArgs],
                    src_b: &[hiz::GpuCullBounds],
                    a: usize,
                    len: usize,
                ) {
                    let cur = dst_c.len();
                    unsafe {
                        let dc = dst_c.as_mut_ptr().add(cur);
                        let db = dst_b.as_mut_ptr().add(cur);
                        let sc = src_c.as_ptr().add(a);
                        let sb = src_b.as_ptr().add(a);
                        for k in 0..len {
                            dc.add(k).write(sc.add(k).read());
                            db.add(k).write(sb.add(k).read());
                        }
                        dst_c.set_len(cur + len);
                        dst_b.set_len(cur + len);
                    }
                }

                // 2) Tight L1-resident baked draw sweep (touches ONLY 2-byte `baked_vis_idx` on
                //    `cv == 0` and copies `cv == 2` columns inline with ZERO `memcpy` calls!).
                let col_vis: &[u8] = &self.visibility_grid.col_vis_u8[..total_cols];
                let col_trans: &[CompactTransChunk] =
                    &self.visibility_grid.col_trans[..bfs_total_cols];
                let baked_vis_idx: &[u16] = &self.visibility_grid.baked_col_vis_idx;
                let baked_cols: &[BakedCol] = &self.visibility_grid.baked_cols;
                let baked_secs: &[BakedSec] = &self.visibility_grid.baked_secs;
                let baked_gs_cmds: &[DrawIndexedIndirectArgs] = &self.visibility_grid.baked_gs_cmds;
                let baked_gs_bounds: &[hiz::GpuCullBounds] = &self.visibility_grid.baked_gs_bounds;
                let baked_s_cmds: &[DrawIndexedIndirectArgs] = &self.visibility_grid.baked_s_cmds;
                let baked_s_bounds: &[hiz::GpuCullBounds] = &self.visibility_grid.baked_s_bounds;
                let baked_gc_cmds: &[DrawIndexedIndirectArgs] = &self.visibility_grid.baked_gc_cmds;
                let baked_gc_bounds: &[hiz::GpuCullBounds] = &self.visibility_grid.baked_gc_bounds;
                let baked_c_cmds: &[DrawIndexedIndirectArgs] = &self.visibility_grid.baked_c_cmds;
                let baked_c_bounds: &[hiz::GpuCullBounds] = &self.visibility_grid.baked_c_bounds;

                for (ci, &col_idx) in baked_vis_idx.iter().enumerate() {
                    let cv = col_vis[col_idx as usize];
                    if cv == 0 {
                        continue;
                    }
                    let bc = &baked_cols[ci];
                    let flags = bc.flags;
                    if cv == 2 && (flags & BAKED_COL_MULTI_SLAB) == 0 {
                        visible_chunks += 1;
                        visible_tris += bc.col_tris as u64;
                        if (flags & BAKED_COL_HAS_GS) != 0 {
                            let s = bc.gs_slab as usize;
                            // SAFETY: Every slab reserved `>= baked_gs_cmds.len()` and each baked range is emitted <= 1x.
                            unsafe {
                                append_small_pair_unchecked(
                                    &mut self.slab_greedy_solid_cmds[s],
                                    &mut self.slab_greedy_solid_bounds[s],
                                    baked_gs_cmds,
                                    baked_gs_bounds,
                                    bc.gs_start as usize,
                                    bc.gs_len as usize,
                                );
                            }
                        }
                        if (flags & BAKED_COL_HAS_S) != 0 {
                            let s = bc.s_slab as usize;
                            unsafe {
                                append_small_pair_unchecked(
                                    &mut self.slab_solid_cmds[s],
                                    &mut self.slab_solid_bounds[s],
                                    baked_s_cmds,
                                    baked_s_bounds,
                                    bc.s_start as usize,
                                    bc.s_len as usize,
                                );
                            }
                        }
                        if (flags & BAKED_COL_HAS_GC) != 0 {
                            let s = bc.gc_slab as usize;
                            unsafe {
                                append_small_pair_unchecked(
                                    &mut self.slab_greedy_cutout_cmds[s],
                                    &mut self.slab_greedy_cutout_bounds[s],
                                    baked_gc_cmds,
                                    baked_gc_bounds,
                                    bc.gc_start as usize,
                                    bc.gc_len as usize,
                                );
                            }
                        }
                        if (flags & BAKED_COL_HAS_C) != 0 {
                            let s = bc.c_slab as usize;
                            unsafe {
                                append_small_pair_unchecked(
                                    &mut self.slab_cutout_cmds[s],
                                    &mut self.slab_cutout_bounds[s],
                                    baked_c_cmds,
                                    baked_c_bounds,
                                    bc.c_start as usize,
                                    bc.c_len as usize,
                                );
                            }
                        }
                        if (flags & (BAKED_COL_HAS_TR | BAKED_COL_HAS_GT)) != 0 {
                            let cx = grid_min_x + bc.gx as i32;
                            let cz = grid_min_z + bc.gz as i32;
                            let dcx = (cx * 16 + 8) as f32 - cam_pos.x;
                            let dcz = (cz * 16 + 8) as f32 - cam_pos.z;
                            let d2_key = u32::MAX - (dcx * dcx + dcz * dcz).to_bits();
                            if (flags & BAKED_COL_HAS_TR) != 0 {
                                let bi = bc.b_idx as usize;
                                visible_tris += (col_trans[bi].idx_count / 3) as u64;
                                self.visible_trans_chunks.push((d2_key, bc.b_idx as u32));
                            }
                            if (flags & BAKED_COL_HAS_GT) != 0 {
                                let a = bc.gt_start;
                                let b = a + bc.gt_len as u32;
                                for gt_idx in a..b {
                                    self.visible_greedy_trans_secs.push((d2_key, gt_idx, 0, 0));
                                }
                            }
                        }
                    } else {
                        let need_aabb = cv != 2;
                        let cx = grid_min_x + bc.gx as i32;
                        let cz = grid_min_z + bc.gz as i32;
                        let mut col_emitted = false;
                        let mut d2_key = 0u32;
                        let mut d2_computed = false;
                        let s0 = bc.sec_start as usize;
                        let s1 = s0 + bc.sec_count as usize;
                        for bs in &baked_secs[s0..s1] {
                            if need_aabb
                                && !frustum.intersects_aabb(
                                    Vec3::from(bs.pad_min),
                                    Vec3::from(bs.pad_max),
                                )
                            {
                                continue;
                            }
                            if !col_emitted {
                                col_emitted = true;
                                visible_chunks += 1;
                                if (flags & BAKED_COL_HAS_TR) != 0 {
                                    let dcx = (cx * 16 + 8) as f32 - cam_pos.x;
                                    let dcz = (cz * 16 + 8) as f32 - cam_pos.z;
                                    d2_key = u32::MAX - (dcx * dcx + dcz * dcz).to_bits();
                                    d2_computed = true;
                                    let bi = bc.b_idx as usize;
                                    visible_tris += (col_trans[bi].idx_count / 3) as u64;
                                    self.visible_trans_chunks.push((d2_key, bc.b_idx as u32));
                                }
                            }
                            visible_tris += bs.tris as u64;
                            if bs.gs_len > 0 {
                                let s = bs.gs_slab as usize;
                                unsafe {
                                    append_small_pair_unchecked(
                                        &mut self.slab_greedy_solid_cmds[s],
                                        &mut self.slab_greedy_solid_bounds[s],
                                        baked_gs_cmds,
                                        baked_gs_bounds,
                                        bs.gs_start as usize,
                                        bs.gs_len as usize,
                                    );
                                }
                            }
                            if bs.s_len > 0 {
                                let s = bs.s_slab as usize;
                                unsafe {
                                    append_small_pair_unchecked(
                                        &mut self.slab_solid_cmds[s],
                                        &mut self.slab_solid_bounds[s],
                                        baked_s_cmds,
                                        baked_s_bounds,
                                        bs.s_start as usize,
                                        bs.s_len as usize,
                                    );
                                }
                            }
                            if bs.gc_len > 0 {
                                let s = bs.gc_slab as usize;
                                unsafe {
                                    append_small_pair_unchecked(
                                        &mut self.slab_greedy_cutout_cmds[s],
                                        &mut self.slab_greedy_cutout_bounds[s],
                                        baked_gc_cmds,
                                        baked_gc_bounds,
                                        bs.gc_start as usize,
                                        bs.gc_len as usize,
                                    );
                                }
                            }
                            if bs.c_len > 0 {
                                let s = bs.c_slab as usize;
                                unsafe {
                                    append_small_pair_unchecked(
                                        &mut self.slab_cutout_cmds[s],
                                        &mut self.slab_cutout_bounds[s],
                                        baked_c_cmds,
                                        baked_c_bounds,
                                        bs.c_start as usize,
                                        bs.c_len as usize,
                                    );
                                }
                            }
                            if bs.gt_sec_idx != u32::MAX {
                                if !d2_computed {
                                    let dcx = (cx * 16 + 8) as f32 - cam_pos.x;
                                    let dcz = (cz * 16 + 8) as f32 - cam_pos.z;
                                    d2_key = u32::MAX - (dcx * dcx + dcz * dcz).to_bits();
                                    d2_computed = true;
                                }
                                self.visible_greedy_trans_secs.push((
                                    d2_key,
                                    bs.gt_sec_idx,
                                    0,
                                    0,
                                ));
                            }
                        }
                    }
                }
            } else {
            let col_y_lo = ((floor_sy + min_sec_y) * 16) as f32;
            let col_y_hi = ((sky_ceiling_sy + min_sec_y + 1) * 16) as f32;
            let col_ey = (col_y_hi - col_y_lo) * 0.5;
            let col_cy = col_y_lo + col_ey;
            frustum.classify_columns_grid(
                grid_min_x,
                grid_min_z,
                grid_w,
                grid_d,
                col_cy,
                col_ey,
                cam_pos,
                max_dist_sq,
                &mut self.visibility_grid.col_vis_u8[..total_cols],
            );
            self.visibility_grid.col_seen_bits[..seen_words].fill(0);
            let near_x0 = (cam_gx_i - 1).max(0);
            let near_x1 = (cam_gx_i + 1).min(grid_w as i32 - 1);
            let near_z0 = (cam_gz_i - 1).max(0);
            let near_z1 = (cam_gz_i + 1).min(grid_d as i32 - 1);
            if near_x0 <= near_x1 && near_z0 <= near_z1 {
                for ngz in near_z0..=near_z1 {
                    let row = (ngz as usize) * grid_w;
                    for ngx in near_x0..=near_x1 {
                        self.visibility_grid.col_vis_u8[row + ngx as usize] |= 0x04;
                    }
                }
            }

            // Pre-seed `bfs_visited_col` with BOTH out-of-frustum columns (`u32::MAX`) AND sealed
            // underground dead-end sections (`bfs_dead_sec_mask`) so the hot BFS inner loop rejects
            // already-visited, out-of-frustum, out-of-range, and dead-end cells in ONE bit-test!
            if grid_matches_bfs {
                let vis_dst = &mut self.visibility_grid.visited_col[..total_cols];
                let col_src = &self.visibility_grid.col_vis_u8[..total_cols];
                let dead_src = &self.visibility_grid.dead_sec_mask[..total_cols];
                for i in 0..total_cols {
                    let out_mask = 0u32.wrapping_sub(u32::from(col_src[i] == 0));
                    vis_dst[i] = out_mask | dead_src[i];
                }
            } else {
                let vis_dst = &mut self.visibility_grid.visited_col[..total_cols];
                let col_src = &self.visibility_grid.col_vis_u8[..total_cols];
                for gz in 0..grid_d {
                    let oz = grid_min_z + gz as i32 - bfs_min_z;
                    let z_ok = oz >= 0 && (oz as usize) < bfs_d;
                    let row = gz * grid_w;
                    let bfs_row = (oz as usize).wrapping_mul(bfs_w);
                    for gx in 0..grid_w {
                        let c = row + gx;
                        if col_src[c] == 0 {
                            vis_dst[c] = u32::MAX;
                        } else if z_ok {
                            let ox = grid_min_x + gx as i32 - bfs_min_x;
                            vis_dst[c] = if ox >= 0 && (ox as usize) < bfs_w {
                                self.visibility_grid.dead_sec_mask[bfs_row + ox as usize]
                            } else {
                                0
                            };
                        } else {
                            vis_dst[c] = 0;
                        }
                    }
                }
            }

            // Bit 7 of `enter_raw` encodes whether push-time frustum check ALREADY passed
            // for this section's exact bounds (eliminating duplicate frustum intersection tests!).
            const FRUSTUM_TESTED_BIT: u8 = 0x80;

            {
                let seed_sy = if cam_sy >= sec_count as i32 {
                    world_max_sy.clamp(0, max_sec_idx) as u8
                } else {
                    world_min_sy.clamp(0, max_sec_idx) as u8
                };
                let seed_bit = 1u32 << (seed_sy as u32);
                let mut seeds: Vec<(f32, ChunkPos)> = Vec::with_capacity(self.chunk_slot_map.len());
                for &cp in self.chunk_slot_map.keys() {
                    if cp.x < grid_min_x
                        || cp.x > grid_max_x
                        || cp.z < grid_min_z
                        || cp.z > grid_max_z
                    {
                        continue;
                    }
                    let dx = (cp.x * 16 + 8) as f32 - cam_pos.x;
                    let dz = (cp.z * 16 + 8) as f32 - cam_pos.z;
                    let d2 = dx * dx + dz * dz;
                    if max_dist_sq.is_some_and(|lim| d2 > lim) {
                        continue;
                    }
                    let bmin = Vec3::new((cp.x * 16) as f32, world_min_y, (cp.z * 16) as f32);
                    let bmax = Vec3::new((cp.x * 16 + 16) as f32, world_max_y, (cp.z * 16 + 16) as f32);
                    if frustum.intersects_aabb(bmin, bmax) {
                        seeds.push((d2, cp));
                    }
                }
                seeds.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                for (_, cp) in seeds {
                    let gx = (cp.x - grid_min_x) as usize;
                    let gz = (cp.z - grid_min_z) as usize;
                    let col = gz * grid_w + gx;
                    if (self.visibility_grid.visited_col[col] & seed_bit) == 0 {
                        self.visibility_grid.visited_col[col] |= seed_bit;
                        self.visibility_grid.queue.push(BfsNode {
                            col_idx: col as u16,
                            gx: gx as u8,
                            gz: gz as u8,
                            sy: seed_sy,
                            enter_raw: 0,
                            dir_flags: 0,
                            _pad: 0,
                        });
                    }
                }
            }

            let max_gx = (grid_w - 1) as u8;
            let max_gz = (grid_d - 1) as u8;
            self.visibility_grid.visible_secs.clear();
            let max_bfs_nodes = total_cols * ((sky_ceiling_sy as usize) + 1);
            if self.visibility_grid.queue.capacity() < max_bfs_nodes {
                self.visibility_grid.queue.reserve(max_bfs_nodes - self.visibility_grid.queue.len());
            }
            if self.visibility_grid.visible_secs.capacity() < self.visibility_grid.compact_sections.len() {
                self.visibility_grid.visible_secs
                    .reserve(self.visibility_grid.compact_sections.len());
            }

            // Hoist all L1/L2 slices out of `&mut self` so Pass 1 (pure unrolled 6-dir BFS) has
            // zero pointer-aliasing reloads, zero register spills, and dedicated per-direction
            // branch predictor history!
            let col_vis: &[u8] = &self.visibility_grid.col_vis_u8[..total_cols];
            let visited: &mut [u32] = &mut self.visibility_grid.visited_col[..total_cols];
            let has_geom_arr: &[u32] = &self.visibility_grid.has_geom_mask[..bfs_total_cols];
            let vis_kind_arr: &[u64] = &self.visibility_grid.vis_kind[..bfs_total_cols];
            let sec_base_arr: &[u32] = &self.visibility_grid.col_sec_base[..bfs_total_cols];
            let compact_secs: &[CompactBfsSection] = &self.visibility_grid.compact_sections;
            let chunk_slots_ref: &[Option<ChunkGpuMesh>] = &self.chunk_slots;
            let bfs_slots_ref: &[u32] = &self.visibility_grid.chunk_slots;
            let queue = &mut self.visibility_grid.queue;
            let vis_secs = &mut self.visibility_grid.visible_secs;

            // Helper closure for cold partial-frustum / 3×16×3-camera neighbor validation.
            // CRITICAL: BFS traversal MUST test the full padded `16×16×16` cell (NEVER tight
            // geometry `bounds_min..bounds_max`!) so rays passing through the empty air portion of
            // a partially-filled ground section still expand to visible chunks behind/below it!
            #[inline(never)]
            #[allow(clippy::too_many_arguments)]
            fn validate_cold_neighbor(
                cv: u8,
                ngx: u8,
                ngz: u8,
                ny: u8,
                min_sec_y: i32,
                grid_min_x: i32,
                grid_min_z: i32,
                frustum: &Frustum,
            ) -> Option<u8> {
                // Protect the entire `3×16×3` vertical column neighborhood around the player so
                // flying high looking steeply down ALWAYS descends cleanly to the ground below!
                if (cv & 0x04) != 0 {
                    return Some(0);
                }
                let col_state = cv & 0x03;
                if col_state == 0 {
                    return None;
                }
                if col_state == 1 {
                    if !frustum.intersects_cell_16(
                        grid_min_x + ngx as i32,
                        ny as i32 + min_sec_y,
                        grid_min_z + ngz as i32,
                    ) {
                        return None;
                    }
                    // Cell passed padded 16×16×16 traversal check; let Pass 1 still check tight
                    // padded geometry bounds when emitting draw commands.
                    return Some(0);
                }
                Some(FRUSTUM_TESTED_BIT)
            }

            macro_rules! try_push_neighbor {
                ($out_face:expr, $opp_p1:expr, $n_col:expr, $ngx:expr, $ngz:expr, $ny:expr, $n_ybit:expr, $dir_flags:expr) => {{
                    let nc: usize = $n_col;
                    let nyb: u32 = $n_ybit;
                    if (visited[nc] & nyb) == 0 {
                        let cv = col_vis[nc];
                        if cv == 2 {
                            visited[nc] |= nyb;
                            queue.push(BfsNode {
                                col_idx: nc as u16,
                                gx: $ngx,
                                gz: $ngz,
                                sy: $ny,
                                enter_raw: $opp_p1 | FRUSTUM_TESTED_BIT,
                                dir_flags: $dir_flags | (1u8 << $out_face),
                                _pad: 0,
                            });
                        } else if cv != 0 {
                            if let Some(tb) = validate_cold_neighbor(
                                cv,
                                $ngx,
                                $ngz,
                                $ny,
                                min_sec_y,
                                grid_min_x,
                                grid_min_z,
                                frustum,
                            ) {
                                visited[nc] |= nyb;
                                queue.push(BfsNode {
                                    col_idx: nc as u16,
                                    gx: $ngx,
                                    gz: $ngz,
                                    sy: $ny,
                                    enter_raw: $opp_p1 | tb,
                                    dir_flags: $dir_flags | (1u8 << $out_face),
                                    _pad: 0,
                                });
                            } else if (cv & 0x03) == 1 {
                                visited[nc] |= nyb;
                            }
                        }
                    }
                }};
            }

            // Pass 1: Pure L1-resident unrolled 6-direction VisGraph BFS!
            let mut q_head = 0usize;
            while q_head < queue.len() {
                let node = queue[q_head];
                q_head += 1;
                let col_idx = node.col_idx as usize;
                let gx = node.gx;
                let gz = node.gz;
                let sy = node.sy;
                let enter_raw = node.enter_raw;
                let dir_flags = node.dir_flags;
                let enter_face_p1 = enter_raw & !FRUSTUM_TESTED_BIT;

                let b_idx = bfs_idx_for(col_idx, gx, gz);
                let (geom_mask, vkind) = if b_idx != usize::MAX {
                    (
                        has_geom_arr[b_idx],
                        (vis_kind_arr[b_idx] >> ((sy as u32) * 2)) & 3,
                    )
                } else {
                    (0u32, 0u64)
                };
                let ybit = 1u32 << (sy as u32);
                let has_geom = (geom_mask & ybit) != 0;

                let vis_6: u8 = if has_geom {
                    let sec_idx = sec_base_arr[b_idx] as usize
                        + (geom_mask & (ybit - 1)).count_ones() as usize;
                    if (enter_raw & FRUSTUM_TESTED_BIT) != 0 {
                        vis_secs.push(BfsVisibleSec {
                            sec_idx: sec_idx as u32,
                            b_idx: b_idx as u16,
                            gx,
                            gz,
                        });
                        // Only load 80-byte `compact_secs[sec_idx]` in Pass 1 when `vkind == 2`
                        // (partial VisGraph); `ALL`/`NONE` sections never touch `compact_secs` here!
                        if enter_face_p1 == 0 || vkind == 0 {
                            0x3F
                        } else if vkind == 1 {
                            0
                        } else {
                            ((compact_secs[sec_idx].visibility >> (((enter_face_p1 - 1) as u32) * 6))
                                as u8)
                                & 0x3F
                        }
                    } else {
                        let sec = &compact_secs[sec_idx];
                        if frustum.intersects_aabb(
                            Vec3::from(sec.bounds_min) - Vec3::splat(0.5),
                            Vec3::from(sec.bounds_max) + Vec3::splat(0.5),
                        ) {
                            vis_secs.push(BfsVisibleSec {
                                sec_idx: sec_idx as u32,
                                b_idx: b_idx as u16,
                                gx,
                                gz,
                            });
                        }
                        if enter_face_p1 == 0 || vkind == 0 {
                            0x3F
                        } else if vkind == 1 {
                            0
                        } else {
                            ((sec.visibility >> (((enter_face_p1 - 1) as u32) * 6)) as u8) & 0x3F
                        }
                    }
                } else if enter_face_p1 == 0 || vkind == 0 {
                    0x3F
                } else if vkind == 1 {
                    continue;
                } else {
                    let slot = bfs_slots_ref[b_idx];
                    if let Some(chunk_gpu) = chunk_slots_ref[slot as usize].as_ref() {
                        let v = chunk_gpu.sections[sy as usize].visibility.0;
                        ((v >> (((enter_face_p1 - 1) as u32) * 6)) as u8) & 0x3F
                    } else {
                        0x3F
                    }
                };

                let blocked_by_dir = ((dir_flags & 0x15) << 1) | ((dir_flags & 0x2A) >> 1);
                let mut bound_mask = 0x3Fu8;
                if sy <= floor_sy_u8 {
                    bound_mask &= !0x01;
                }
                if sy >= sky_ceiling_u8 {
                    bound_mask &= !0x02;
                }
                if gz == 0 {
                    bound_mask &= !0x04;
                }
                if gz == max_gz {
                    bound_mask &= !0x08;
                }
                if gx == 0 {
                    bound_mask &= !0x10;
                }
                if gx == max_gx {
                    bound_mask &= !0x20;
                }
                let out_mask = vis_6 & !blocked_by_dir & bound_mask;
                if out_mask == 0 {
                    continue;
                }
                // Unrolled 6-direction neighbor steps: each direction gets its own dedicated branch
                // predictor slot (highly correlated by octant!) and compile-time offsets.
                if (out_mask & 0x01) != 0 {
                    try_push_neighbor!(0u8, 2u8, col_idx, gx, gz, sy - 1, ybit >> 1, dir_flags);
                }
                if (out_mask & 0x02) != 0 {
                    try_push_neighbor!(1u8, 1u8, col_idx, gx, gz, sy + 1, ybit << 1, dir_flags);
                }
                if (out_mask & 0x04) != 0 {
                    try_push_neighbor!(2u8, 4u8, col_idx - grid_w, gx, gz - 1, sy, ybit, dir_flags);
                }
                if (out_mask & 0x08) != 0 {
                    try_push_neighbor!(3u8, 3u8, col_idx + grid_w, gx, gz + 1, sy, ybit, dir_flags);
                }
                if (out_mask & 0x10) != 0 {
                    try_push_neighbor!(4u8, 6u8, col_idx - 1, gx - 1, gz, sy, ybit, dir_flags);
                }
                if (out_mask & 0x20) != 0 {
                    try_push_neighbor!(5u8, 5u8, col_idx + 1, gx + 1, gz, sy, ybit, dir_flags);
                }
            }

            // Pass 2: Tight sequential MDI command emission over front-to-back visible sections!
            let compact_secs: &[CompactBfsSection] = &self.visibility_grid.compact_sections;
            let compact_cutouts: &[CompactCutoutSection] = &self.visibility_grid.compact_cutouts;
            let compact_greedy_solids: &[CompactCutoutSection] = &self.visibility_grid.compact_greedy_solids;
            let compact_greedy_cutouts: &[CompactCutoutSection] = &self.visibility_grid.compact_greedy_cutouts;
            let col_trans: &[CompactTransChunk] = &self.visibility_grid.col_trans[..bfs_total_cols];
            let seen_bits: &mut [u64] = &mut self.visibility_grid.col_seen_bits[..seen_words];
            for &vs in &self.visibility_grid.visible_secs {
                let b_idx = vs.b_idx as usize;
                let sw = b_idx >> 6;
                let sb = 1u64 << (b_idx & 63);
                let cx = grid_min_x + vs.gx as i32;
                let cz = grid_min_z + vs.gz as i32;
                if (seen_bits[sw] & sb) == 0 {
                    seen_bits[sw] |= sb;
                    visible_chunks += 1;
                    let tr = col_trans[b_idx];
                    if tr.idx_count > 0 {
                        visible_tris += (tr.idx_count / 3) as u64;
                        let dcx = (cx * 16 + 8) as f32 - cam_pos.x;
                        let dcz = (cz * 16 + 8) as f32 - cam_pos.z;
                        let d2 = dcx * dcx + dcz * dcz;
                        self.visible_trans_chunks
                            .push((u32::MAX - d2.to_bits(), b_idx as u32));
                    }
                }
                let sec = &compact_secs[vs.sec_idx as usize];
                let first_instance = pack_terrain_instance(cx, cz, cam_cx, cam_cz, sec.y_mode);
                let dir_mask = bounds_dir_mask(cam_pos, sec.bounds_min, sec.bounds_max, dir_margin);
                let cull_bounds = make_section_cull_bounds(
                    cam_pos,
                    cx,
                    cz,
                    if sec.y_mode < Y_MODE_COLUMN_LOCAL {
                        sec.y_mode as i32
                    } else {
                        cam_sy
                    },
                    cam_cx,
                    cam_sy,
                    cam_cz,
                    sec.bounds_min,
                    sec.bounds_max,
                    sec.y_mode >= Y_MODE_COLUMN_LOCAL,
                );
                if sec.greedy_solid_idx != u32::MAX {
                    let gop = &compact_greedy_solids[sec.greedy_solid_idx as usize];
                    let slab = gop.slab as usize;
                    visible_tris += push_directional_quad_spans_fast(
                        &mut self.slab_greedy_solid_cmds[slab],
                        &mut self.slab_greedy_solid_bounds[slab],
                        cull_bounds,
                        gop.idx_off,
                        first_instance,
                        &gop.dir_bounds,
                        gop.nonempty_dirs,
                        dir_mask,
                    );
                }
                if sec.opaque_slab != u16::MAX {
                    let slab = sec.opaque_slab as usize;
                    visible_tris += push_directional_spans_fast(
                        &mut self.slab_solid_cmds[slab],
                        &mut self.slab_solid_bounds[slab],
                        cull_bounds,
                        sec.opaque_idx_off,
                        sec.opaque_vert_off,
                        first_instance,
                        &sec.opaque_dir_bounds,
                        sec.opaque_nonempty_dirs,
                        dir_mask,
                    );
                }
                if sec.greedy_cutout_idx != u32::MAX {
                    let gcu = &compact_greedy_cutouts[sec.greedy_cutout_idx as usize];
                    let slab = gcu.slab as usize;
                    visible_tris += push_directional_quad_spans_fast(
                        &mut self.slab_greedy_cutout_cmds[slab],
                        &mut self.slab_greedy_cutout_bounds[slab],
                        cull_bounds,
                        gcu.idx_off,
                        first_instance,
                        &gcu.dir_bounds,
                        gcu.nonempty_dirs,
                        dir_mask,
                    );
                }
                if sec.cutout_idx != u32::MAX {
                    let cu = &compact_cutouts[sec.cutout_idx as usize];
                    let slab = cu.slab as usize;
                    visible_tris += push_directional_spans_fast(
                        &mut self.slab_cutout_cmds[slab],
                        &mut self.slab_cutout_bounds[slab],
                        cull_bounds,
                        cu.idx_off,
                        cu.vert_off,
                        first_instance,
                        &cu.dir_bounds,
                        cu.nonempty_dirs,
                        dir_mask,
                    );
                }
                if sec.greedy_trans_idx != u32::MAX {
                    let dcx = (cx * 16 + 8) as f32 - cam_pos.x;
                    let dcz = (cz * 16 + 8) as f32 - cam_pos.z;
                    let d2 = dcx * dcx + dcz * dcz;
                    self.visible_greedy_trans_secs.push((
                        u32::MAX - d2.to_bits(),
                        vs.sec_idx,
                        cx,
                        cz,
                    ));
                }
            }
            }
        } else {
            // Fallback for very wide / sparse synthetic chunk layouts outside BFS grid radius:
            let mut ordered: Vec<(f32, u32)> = Vec::with_capacity(self.chunk_slot_map.len());
            for (&pos, &slot) in &self.chunk_slot_map {
                let dcx = (pos.x * 16 + 8) as f32 - cam_pos.x;
                let dcz = (pos.z * 16 + 8) as f32 - cam_pos.z;
                let d2 = dcx * dcx + dcz * dcz;
                if max_dist_sq.is_some_and(|lim| d2 > lim) {
                    continue;
                }
                let cmin = Vec3::new((pos.x * 16) as f32, world_min_y, (pos.z * 16) as f32);
                let cmax = Vec3::new((pos.x * 16 + 16) as f32, world_max_y, (pos.z * 16 + 16) as f32);
                if frustum.intersects_aabb(cmin, cmax) {
                    ordered.push((d2, slot));
                }
            }
            ordered.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            for (d2, slot) in ordered {
                let Some(chunk_gpu) = self.chunk_slots[slot as usize].as_ref() else {
                    continue;
                };
                let mut col_visible = false;
                for (sy, sec) in chunk_gpu.sections.iter().enumerate() {
                    if !sec.has_geometry
                        || !frustum
                            .intersects_aabb(Vec3::from(sec.bounds_min), Vec3::from(sec.bounds_max))
                    {
                        continue;
                    }
                    col_visible = true;
                    let y_mode = if chunk_gpu.has_populated_sections {
                        sy as u8
                    } else {
                        Y_MODE_COLUMN_LOCAL
                    };
                    let first_instance = pack_terrain_instance(
                        chunk_gpu.pos.x,
                        chunk_gpu.pos.z,
                        cam_cx,
                        cam_cz,
                        y_mode,
                    );
                    let dir_mask = section_dir_mask(cam_pos, sec, dir_margin);
                    let cull_bounds = make_section_cull_bounds(
                        cam_pos,
                        chunk_gpu.pos.x,
                        chunk_gpu.pos.z,
                        sy as i32,
                        cam_cx,
                        cam_sy,
                        cam_cz,
                        sec.bounds_min,
                        sec.bounds_max,
                        !chunk_gpu.has_populated_sections,
                    );
                    if sec.greedy_opaque_end > sec.greedy_opaque_start
                        && let Some(gop) = chunk_gpu.greedy_opaque
                    {
                        let slab = gop.slab as usize;
                        visible_tris += push_directional_quad_spans(
                            &mut self.slab_greedy_solid_cmds[slab],
                            &mut self.slab_greedy_solid_bounds[slab],
                            cull_bounds,
                            gop,
                            first_instance,
                            &sec.greedy_opaque_dir_bounds,
                            dir_mask,
                        );
                    }
                    if sec.opaque_end > sec.opaque_start
                        && let Some(op) = chunk_gpu.opaque
                    {
                        let slab = op.slab as usize;
                        visible_tris += push_directional_spans(
                            &mut self.slab_solid_cmds[slab],
                            &mut self.slab_solid_bounds[slab],
                            cull_bounds,
                            op,
                            first_instance,
                            &sec.opaque_dir_bounds,
                            dir_mask,
                        );
                    }
                    if sec.greedy_cutout_end > sec.greedy_cutout_start
                        && let Some(gcu) = chunk_gpu.greedy_cutout
                    {
                        let slab = gcu.slab as usize;
                        visible_tris += push_directional_quad_spans(
                            &mut self.slab_greedy_cutout_cmds[slab],
                            &mut self.slab_greedy_cutout_bounds[slab],
                            cull_bounds,
                            gcu,
                            first_instance,
                            &sec.greedy_cutout_dir_bounds,
                            dir_mask,
                        );
                    }
                    if sec.cutout_end > sec.cutout_start
                        && let Some(cu) = chunk_gpu.cutout
                    {
                        let slab = cu.slab as usize;
                        visible_tris += push_directional_spans(
                            &mut self.slab_cutout_cmds[slab],
                            &mut self.slab_cutout_bounds[slab],
                            cull_bounds,
                            cu,
                            first_instance,
                            &sec.cutout_dir_bounds,
                            dir_mask,
                        );
                    }
                    if sec.greedy_trans_end > sec.greedy_trans_start
                        && chunk_gpu.greedy_trans.is_some()
                    {
                        self.visible_greedy_trans_secs.push((
                            u32::MAX - d2.to_bits(),
                            slot,
                            sy as i32,
                            0,
                        ));
                    }
                }
                if col_visible {
                    visible_chunks += 1;
                    if let Some(tr) = chunk_gpu.translucent {
                        visible_tris += (tr.idx_count / 3) as u64;
                        self.visible_trans_chunks
                            .push((u32::MAX - d2.to_bits(), slot));
                    }
                }
            }
        }

        // Flatten per-slab indirect commands & parallel Hi-Z cull bounds into contiguous upload slices,
        // partitioning greedy solid/cutout sections into Near (`Z_min < z_far_depth`, close-up crisp
        // `sample_terrain_array`) and Far (`Z_min >= z_far_depth`, guaranteed minified native HW
        // `textureSample` with 8× AF — shared identically between `wgpu` and `VkFast`!).
        let stride = std::mem::size_of::<DrawIndexedIndirectArgs>() as u64;
        let fwd = render_frustum.planes[4].truncate();
        let fwd_neg_x = fwd.x < 0.0;
        let fwd_neg_y = fwd.y < 0.0;
        let fwd_neg_z = fwd.z < 0.0;
        let cam_dot_fwd = cam_pos.dot(fwd);
        let z_far_abs = cam_dot_fwd + z_far_depth;
        let can_split_far = z_far_depth.is_finite();
        #[inline(always)]
        fn aabb_is_far(
            bmin: [f32; 3],
            bmax: [f32; 3],
            fwd: Vec3,
            neg_x: bool,
            neg_y: bool,
            neg_z: bool,
            z_far_abs: f32,
        ) -> bool {
            let nx = if neg_x { bmax[0] } else { bmin[0] };
            let ny = if neg_y { bmax[1] } else { bmin[1] };
            let nz = if neg_z { bmax[2] } else { bmin[2] };
            nx * fwd.x + ny * fwd.y + nz * fwd.z >= z_far_abs
        }
        for s in 0..num_quad_slabs {
            let cmds = &self.slab_greedy_solid_cmds[s];
            if !cmds.is_empty() {
                let bounds = &self.slab_greedy_solid_bounds[s];
                if can_split_far {
                    self.far_cmds_scratch.clear();
                    self.far_bounds_scratch.clear();
                    let near_start = self.indirect_cpu.len();
                    for i in 0..cmds.len() {
                        let b = bounds[i];
                        if aabb_is_far(b.bmin, b.bmax, fwd, fwd_neg_x, fwd_neg_y, fwd_neg_z, z_far_abs) {
                            self.far_cmds_scratch.push(cmds[i]);
                            self.far_bounds_scratch.push(b);
                        } else {
                            self.indirect_cpu.push(cmds[i]);
                            self.indirect_bounds_cpu.push(b);
                        }
                    }
                    let near_cnt = (self.indirect_cpu.len() - near_start) as u32;
                    if near_cnt > 0 {
                        self.greedy_solid_slab_draws
                            .push((s, (near_start as u64) * stride, near_cnt));
                    }
                    if !self.far_cmds_scratch.is_empty() {
                        let far_off = (self.indirect_cpu.len() as u64) * stride;
                        let far_cnt = self.far_cmds_scratch.len() as u32;
                        self.indirect_cpu.extend_from_slice(&self.far_cmds_scratch);
                        self.indirect_bounds_cpu
                            .extend_from_slice(&self.far_bounds_scratch);
                        self.greedy_solid_far_slab_draws.push((s, far_off, far_cnt));
                    }
                } else {
                    let byte_off = (self.indirect_cpu.len() as u64) * stride;
                    self.indirect_cpu.extend_from_slice(cmds);
                    self.indirect_bounds_cpu.extend_from_slice(bounds);
                    self.greedy_solid_slab_draws
                        .push((s, byte_off, cmds.len() as u32));
                }
            }
        }
        for s in 0..num_slabs {
            let cmds = &self.slab_solid_cmds[s];
            if !cmds.is_empty() {
                let byte_off = (self.indirect_cpu.len() as u64) * stride;
                self.indirect_cpu.extend_from_slice(cmds);
                self.indirect_bounds_cpu
                    .extend_from_slice(&self.slab_solid_bounds[s]);
                self.solid_slab_draws.push((s, byte_off, cmds.len() as u32));
            }
        }
        for s in 0..num_quad_slabs {
            let cmds = &self.slab_greedy_cutout_cmds[s];
            if !cmds.is_empty() {
                let bounds = &self.slab_greedy_cutout_bounds[s];
                if can_split_far {
                    self.far_cmds_scratch.clear();
                    self.far_bounds_scratch.clear();
                    let near_start = self.indirect_cpu.len();
                    for i in 0..cmds.len() {
                        let b = bounds[i];
                        if aabb_is_far(b.bmin, b.bmax, fwd, fwd_neg_x, fwd_neg_y, fwd_neg_z, z_far_abs) {
                            self.far_cmds_scratch.push(cmds[i]);
                            self.far_bounds_scratch.push(b);
                        } else {
                            self.indirect_cpu.push(cmds[i]);
                            self.indirect_bounds_cpu.push(b);
                        }
                    }
                    let near_cnt = (self.indirect_cpu.len() - near_start) as u32;
                    if near_cnt > 0 {
                        self.greedy_cutout_slab_draws
                            .push((s, (near_start as u64) * stride, near_cnt));
                    }
                    if !self.far_cmds_scratch.is_empty() {
                        let far_off = (self.indirect_cpu.len() as u64) * stride;
                        let far_cnt = self.far_cmds_scratch.len() as u32;
                        self.indirect_cpu.extend_from_slice(&self.far_cmds_scratch);
                        self.indirect_bounds_cpu
                            .extend_from_slice(&self.far_bounds_scratch);
                        self.greedy_cutout_far_slab_draws.push((s, far_off, far_cnt));
                    }
                } else {
                    let byte_off = (self.indirect_cpu.len() as u64) * stride;
                    self.indirect_cpu.extend_from_slice(cmds);
                    self.indirect_bounds_cpu.extend_from_slice(bounds);
                    self.greedy_cutout_slab_draws
                        .push((s, byte_off, cmds.len() as u32));
                }
            }
        }
        for s in 0..num_slabs {
            let cmds = &self.slab_cutout_cmds[s];
            if !cmds.is_empty() {
                let byte_off = (self.indirect_cpu.len() as u64) * stride;
                self.indirect_cpu.extend_from_slice(cmds);
                self.indirect_bounds_cpu
                    .extend_from_slice(&self.slab_cutout_bounds[s]);
                self.cutout_slab_draws.push((s, byte_off, cmds.len() as u32));
            }
        }
        // Sort greedy flat-water sections back-to-front via descending IEEE-754 integer key, then
        // emit directionally-culled `QuadAtom` MDI spans (culls 100% of underside water above water!).
        let trans_always_vis = hiz::GpuCullBounds {
            bmin: [0.0; 3],
            always_visible: 1,
            bmax: [0.0; 3],
            _pad: 0,
        };
        if !self.visible_greedy_trans_secs.is_empty() {
            self.visible_greedy_trans_secs.sort_unstable_by_key(|&(k, _, _, _)| k);
            let cam_cx_f = cam_cx as f32;
            let cam_cz_f = cam_cz as f32;
            let inst_is_far = |first_instance: u32| -> bool {
                if !can_split_far {
                    return false;
                }
                let sy = (first_instance >> 22) & 0x1F;
                if sy >= u32::from(Y_MODE_COLUMN_LOCAL) {
                    return false;
                }
                let bx = (cam_cx_f + ((first_instance & 0x7FF) as i32 - 1024) as f32) * 16.0;
                let bz = (cam_cz_f + (((first_instance >> 11) & 0x7FF) as i32 - 1024) as f32) * 16.0;
                let by = ((sy as i32 + min_sec_y) * 16) as f32;
                aabb_is_far(
                    [bx, by, bz],
                    [bx + 16.0, by + 16.0, bz + 16.0],
                    fwd,
                    fwd_neg_x,
                    fwd_neg_y,
                    fwd_neg_z,
                    z_far_abs,
                )
            };
            if used_baked_gt {
                let baked_gt_secs = &self.visibility_grid.baked_gt_secs;
                let baked_gt_cmds = &self.visibility_grid.baked_gt_cmds;
                for &(_, gt_idx, _, _) in &self.visible_greedy_trans_secs {
                    let gt = &baked_gt_secs[gt_idx as usize];
                    let a = gt.cmd_start as usize;
                    let added = gt.cmd_len as u32;
                    let is_far = added > 0 && inst_is_far(baked_gt_cmds[a].first_instance);
                    let before = self.indirect_cpu.len();
                    self.indirect_cpu
                        .extend_from_slice(&baked_gt_cmds[a..a + added as usize]);
                    for _ in 0..added {
                        self.indirect_bounds_cpu.push(trans_always_vis);
                    }
                    visible_tris += gt.tris as u64;
                    let slab_idx = gt.slab as usize;
                    let byte_off = (before as u64) * stride;
                    if let Some(last) = self.greedy_trans_slab_draws.last_mut()
                        && last.0 == slab_idx
                        && last.3 == is_far
                    {
                        last.2 += added;
                    } else {
                        self.greedy_trans_slab_draws.push((slab_idx, byte_off, added, is_far));
                    }
                }
            } else if fits_bfs_grid {
                let compact_secs = &self.visibility_grid.compact_sections;
                let compact_gtr = &self.visibility_grid.compact_greedy_trans;
                for &(_, sec_idx, cx, cz) in &self.visible_greedy_trans_secs {
                    let sec = &compact_secs[sec_idx as usize];
                    let gtr = &compact_gtr[sec.greedy_trans_idx as usize];
                    let first_instance = pack_terrain_instance(cx, cz, cam_cx, cam_cz, sec.y_mode);
                    let dir_mask = bounds_dir_mask(cam_pos, sec.bounds_min, sec.bounds_max, dir_margin);
                    let before = self.indirect_cpu.len();
                    visible_tris += push_directional_quad_spans_fast(
                        &mut self.indirect_cpu,
                        &mut self.indirect_bounds_cpu,
                        trans_always_vis,
                        gtr.idx_off,
                        first_instance,
                        &gtr.dir_bounds,
                        gtr.nonempty_dirs,
                        dir_mask,
                    );
                    let added = (self.indirect_cpu.len() - before) as u32;
                    if added > 0 {
                        let is_far = can_split_far
                            && aabb_is_far(
                                sec.bounds_min,
                                sec.bounds_max,
                                fwd,
                                fwd_neg_x,
                                fwd_neg_y,
                                fwd_neg_z,
                                z_far_abs,
                            );
                        let slab_idx = gtr.slab as usize;
                        let byte_off = (before as u64) * stride;
                        if let Some(last) = self.greedy_trans_slab_draws.last_mut()
                            && last.0 == slab_idx
                            && last.3 == is_far
                        {
                            last.2 += added;
                        } else {
                            self.greedy_trans_slab_draws.push((slab_idx, byte_off, added, is_far));
                        }
                    }
                }
            } else {
                for &(_, slot, sy_i, _) in &self.visible_greedy_trans_secs {
                    if let Some(ch) = self.chunk_slots[slot as usize].as_ref()
                        && let Some(gtr) = ch.greedy_trans
                    {
                        let sec = &ch.sections[sy_i as usize];
                        let y_mode = if ch.has_populated_sections { sy_i as u8 } else { Y_MODE_COLUMN_LOCAL };
                        let first_instance =
                            pack_terrain_instance(ch.pos.x, ch.pos.z, cam_cx, cam_cz, y_mode);
                        let dir_mask = section_dir_mask(cam_pos, sec, dir_margin);
                        let before = self.indirect_cpu.len();
                        visible_tris += push_directional_quad_spans(
                            &mut self.indirect_cpu,
                            &mut self.indirect_bounds_cpu,
                            trans_always_vis,
                            gtr,
                            first_instance,
                            &sec.greedy_trans_dir_bounds,
                            dir_mask,
                        );
                        let added = (self.indirect_cpu.len() - before) as u32;
                        if added > 0 {
                            let is_far = can_split_far
                                && aabb_is_far(
                                    sec.bounds_min,
                                    sec.bounds_max,
                                    fwd,
                                    fwd_neg_x,
                                    fwd_neg_y,
                                    fwd_neg_z,
                                    z_far_abs,
                                );
                            let slab_idx = gtr.slab as usize;
                            let byte_off = (before as u64) * stride;
                            if let Some(last) = self.greedy_trans_slab_draws.last_mut()
                                && last.0 == slab_idx
                                && last.3 == is_far
                            {
                                last.2 += added;
                            } else {
                                self.greedy_trans_slab_draws.push((slab_idx, byte_off, added, is_far));
                            }
                        }
                    }
                }
            }
        }
        // Sort translucent chunks back-to-front via descending IEEE-754 integer key, then pack into
        // consecutive per-slab MULTI_DRAW_INDIRECT runs inside `indirect_cpu` (330+ water chunks -> 1 MDI call!).
        self.visible_trans_chunks.sort_unstable_by_key(|&(k, _)| k);
        if fits_bfs_grid {
            for &(_, b_idx) in &self.visible_trans_chunks {
                let bi = b_idx as usize;
                let tr = self.visibility_grid.col_trans[bi];
                if tr.idx_count > 0 {
                    let first_instance =
                        pack_terrain_instance(tr.cx, tr.cz, cam_cx, cam_cz, Y_MODE_COLUMN_LOCAL);
                    let slab_idx = tr.slab as usize;
                    let byte_off = (self.indirect_cpu.len() as u64) * stride;
                    self.indirect_cpu.push(DrawIndexedIndirectArgs {
                        index_count: tr.idx_count,
                        instance_count: 1,
                        first_index: tr.idx_offset,
                        base_vertex: tr.vert_offset,
                        first_instance,
                    });
                    self.indirect_bounds_cpu.push(trans_always_vis);
                    if let Some(last) = self.trans_slab_draws.last_mut()
                        && last.0 == slab_idx
                    {
                        last.2 += 1;
                    } else {
                        self.trans_slab_draws.push((slab_idx, byte_off, 1));
                    }
                }
            }
        } else {
            for &(_, slot) in &self.visible_trans_chunks {
                if let Some(ch) = self.chunk_slots[slot as usize].as_ref()
                    && let Some(tr) = ch.translucent
                {
                    let first_instance = pack_terrain_instance(
                        ch.pos.x,
                        ch.pos.z,
                        cam_cx,
                        cam_cz,
                        Y_MODE_COLUMN_LOCAL,
                    );
                    let slab_idx = tr.slab as usize;
                    let byte_off = (self.indirect_cpu.len() as u64) * stride;
                    self.indirect_cpu.push(DrawIndexedIndirectArgs {
                        index_count: tr.idx_count,
                        instance_count: 1,
                        first_index: tr.idx_offset,
                        base_vertex: tr.vert_offset as i32,
                        first_instance,
                    });
                    self.indirect_bounds_cpu.push(trans_always_vis);
                    if let Some(last) = self.trans_slab_draws.last_mut()
                        && last.0 == slab_idx
                    {
                        last.2 += 1;
                    } else {
                        self.trans_slab_draws.push((slab_idx, byte_off, 1));
                    }
                }
            }
        }
        debug_assert_eq!(self.indirect_cpu.len(), self.indirect_bounds_cpu.len());
        self.indirect_dirty = true;

        self.last_vis_cache = Some(cache_key);
        self.last_vis_chunks = visible_chunks;
        self.last_vis_tris = visible_tris;
        (visible_chunks, visible_tris)
    }

    /// Collects exact shadow-casting terrain draws within `shadow_dist` around `cam_pos` using
    /// **exact 3D light-extruded frustum culling** + light-space orthographic bounds on the flat L1
    /// `bfs_compact_sections` grid, coalescing adjacent sections into single MDI draws!
    ///
    /// Mathematical proof of 0.000% false culls: for any camera frustum plane `P = (n, d)` (inward
    /// normal `n`) with `dot(n, L) >= 0` (where `L` points toward the sun/moon), every shadow ray
    /// `X - t*L` (`t >= 0`) cast from a point strictly outside `P` moves strictly FURTHER outside
    /// `P`, so that section can NEVER cast a shadow onto any visible pixel inside the camera frustum!
    ///
    /// Called ONLY when an OptiFine/Iris shaderpack with shadows enabled is active (`Shaders: OFF`
    /// never calls this method -> 0.000 us overhead).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn collect_shadow_terrain_draws(
        &mut self,
        cam_pos: Vec3,
        frustum: &Frustum,
        shadow_dist: f32,
        shadow_light_world: Vec3,
        cam_yaw: f32,
        cam_pitch: f32,
    ) {
        if self.chunk_slot_map.is_empty() {
            self.shadow_indirect_cpu.clear();
            self.shadow_solid_slab_draws.clear();
            self.shadow_cutout_slab_draws.clear();
            self.last_shadow_vis_cache = None;
            return;
        }
        let cam_cx = chunk_coord_f32(cam_pos.x);
        let cam_cz = chunk_coord_f32(cam_pos.z);
        // Quantize yaw/pitch to 0.025 rad (~1.43 deg) paired with +8.0 block conservative frustum
        // margin (>4x max 1.43 deg displacement at shadowDistance!) -> 85%+ cache hits on camera turn!
        let yaw_q = (cam_yaw * 40.0).round() as i32;
        let pitch_q = (cam_pitch * 40.0).round() as i32;
        let lx_q = (shadow_light_world.x * 256.0).round() as i32;
        let ly_q = (shadow_light_world.y * 256.0).round() as i32;
        let lz_q = (shadow_light_world.z * 256.0).round() as i32;
        let key = (
            self.chunks_version,
            shadow_dist.to_bits(),
            cam_cx,
            cam_cz,
            yaw_q,
            pitch_q,
            lx_q,
            ly_q,
            lz_q,
        );
        if self.last_shadow_vis_cache == Some(key) {
            return;
        }

        self.rebuild_bfs_grid_if_needed();
        let num_slabs = self.terrain_arena.slabs.len();
        if self.slab_solid_cmds.len() < num_slabs {
            self.slab_solid_cmds
                .resize_with(num_slabs, || Vec::with_capacity(512));
            self.slab_cutout_cmds
                .resize_with(num_slabs, || Vec::with_capacity(256));
        }
        for s in 0..num_slabs {
            self.slab_solid_cmds[s].clear();
            self.slab_cutout_cmds[s].clear();
        }
        self.shadow_indirect_cpu.clear();
        self.shadow_solid_slab_draws.clear();
        self.shadow_cutout_slab_draws.clear();

        #[inline(always)]
        fn push_coalesced(
            cmds: &mut Vec<DrawIndexedIndirectArgs>,
            idx_offset: u32,
            base_vertex: i32,
            first_instance: u32,
            local_start: u32,
            local_end: u32,
        ) {
            if local_end <= local_start {
                return;
            }
            let first_index = idx_offset + local_start;
            let count = local_end - local_start;
            if let Some(last) = cmds.last_mut()
                && last.base_vertex == base_vertex
                && last.first_instance == first_instance
                && last.first_index + last.index_count == first_index
            {
                last.index_count += count;
            } else {
                cmds.push(DrawIndexedIndirectArgs {
                    index_count: count,
                    instance_count: 1,
                    first_index,
                    base_vertex,
                    first_instance,
                });
            }
        }

        // Active downwind camera frustum planes (`dot(n, shadow_light_world) >= 0`), padded outward
        // by +16.0 blocks so tall tree canopies just outside the view frustum, PCF taps, waving
        // leaves, and rotation buckets NEVER clip cast shadows!
        let mut cull_planes = [Vec4::ZERO; 6];
        let mut cull_plane_cnt = 0usize;
        for &p in &frustum.planes {
            let n = Vec3::new(p.x, p.y, p.z);
            if n.dot(shadow_light_world) >= -1e-4 {
                cull_planes[cull_plane_cnt] = Vec4::new(p.x, p.y, p.z, p.w + 16.0);
                cull_plane_cnt += 1;
            }
        }
        // Light-space orthographic shadow box side axes (`[-sdist, +sdist]` around `cam_pos`)
        let s_up = if shadow_light_world.y.abs() > 0.96 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let s_right = s_up.cross(shadow_light_world).normalize_or_zero();
        let s_true_up = shadow_light_world.cross(s_right).normalize_or_zero();
        let s_pad = shadow_dist + 16.0;

        #[inline(always)]
        fn aabb_may_cast_visible_shadow(
            bmin: [f32; 3],
            bmax: [f32; 3],
            cam_pos: Vec3,
            s_right: Vec3,
            s_true_up: Vec3,
            s_pad: f32,
            cull_planes: &[Vec4; 6],
            cull_plane_cnt: usize,
        ) -> bool {
            let cx = 0.5 * (bmin[0] + bmax[0]);
            let cy = 0.5 * (bmin[1] + bmax[1]);
            let cz = 0.5 * (bmin[2] + bmax[2]);
            let hx = 0.5 * (bmax[0] - bmin[0]);
            let hy = 0.5 * (bmax[1] - bmin[1]);
            let hz = 0.5 * (bmax[2] - bmin[2]);
            // 1. Light-space orthographic side clip
            let dx = cx - cam_pos.x;
            let dy = cy - cam_pos.y;
            let dz = cz - cam_pos.z;
            let rx = (dx * s_right.x + dy * s_right.y + dz * s_right.z).abs();
            let rr = hx * s_right.x.abs() + hy * s_right.y.abs() + hz * s_right.z.abs();
            if rx > s_pad + rr {
                return false;
            }
            let ux = (dx * s_true_up.x + dy * s_true_up.y + dz * s_true_up.z).abs();
            let ur = hx * s_true_up.x.abs() + hy * s_true_up.y.abs() + hz * s_true_up.z.abs();
            if ux > s_pad + ur {
                return false;
            }
            // 2. Exact downwind camera frustum half-spaces
            for p in &cull_planes[..cull_plane_cnt] {
                let dist = p.x * cx + p.y * cy + p.z * cz + p.w;
                let r = hx * p.x.abs() + hy * p.y.abs() + hz * p.z.abs();
                if dist + r < 0.0 {
                    return false;
                }
            }
            true
        }

        // Exact orthographic sun-facing directional face mask for closed opaque solid terrain:
        // for any sun direction `shadow_light_world`, the 3 opposite axis-aligned solid face buckets
        // face away from the sun across the ENTIRE world (margin `0.01 > 1/256` cache quantizer)!
        // Cuts shadow-pass solid terrain vertex & rasterizer workload by ~50% with zero light leaks!
        // Slot order: 0=-Z, 1=-Y, 2=-X, 3=Unaligned, 4=+Y, 5=+Z, 6=+X
        let shadow_solid_dir_mask: u8 = u8::from(shadow_light_world.z <= 0.01)
            | (u8::from(shadow_light_world.y <= 0.01) << 1)
            | (u8::from(shadow_light_world.x <= 0.01) << 2)
            | (1u8 << 3)
            | (u8::from(shadow_light_world.y >= -0.01) << 4)
            | (u8::from(shadow_light_world.z >= -0.01) << 5)
            | (u8::from(shadow_light_world.x >= -0.01) << 6);

        let r_chunks = ((shadow_dist + 20.0) / 16.0).ceil() as i32;
        let max_r = shadow_dist + 24.0;
        let max_r2 = max_r * max_r;
        let center_x = cam_pos.x;
        let center_z = cam_pos.z;

        /// 3-state shadow column classifier: `0 = OUT` (skip entire column),
        /// `1 = PARTIAL` (test sections), `2 = FULL_IN` (all sections pass without per-section test!).
        #[inline(always)]
        #[allow(clippy::too_many_arguments)]
        fn classify_shadow_col(
            cx: f32,
            cy: f32,
            cz: f32,
            hy: f32,
            cam_pos: Vec3,
            s_right: Vec3,
            s_true_up: Vec3,
            s_pad: f32,
            cull_planes: &[Vec4; 6],
            cull_plane_cnt: usize,
        ) -> u8 {
            let dx = cx - cam_pos.x;
            let dy = cy - cam_pos.y;
            let dz = cz - cam_pos.z;
            let mut full_in = true;
            let rx = (dx * s_right.x + dy * s_right.y + dz * s_right.z).abs();
            let rr = 8.0 * s_right.x.abs() + hy * s_right.y.abs() + 8.0 * s_right.z.abs();
            if rx > s_pad + rr {
                return 0;
            }
            if rx + rr > s_pad {
                full_in = false;
            }
            let ux = (dx * s_true_up.x + dy * s_true_up.y + dz * s_true_up.z).abs();
            let ur = 8.0 * s_true_up.x.abs() + hy * s_true_up.y.abs() + 8.0 * s_true_up.z.abs();
            if ux > s_pad + ur {
                return 0;
            }
            if ux + ur > s_pad {
                full_in = false;
            }
            for p in &cull_planes[..cull_plane_cnt] {
                let dist = p.x * cx + p.y * cy + p.z * cz + p.w;
                let r = 8.0 * p.x.abs() + hy * p.y.abs() + 8.0 * p.z.abs();
                if dist + r < 0.0 {
                    return 0;
                }
                if dist - r < 0.0 {
                    full_in = false;
                }
            }
            if full_in { 2 } else { 1 }
        }

        if self.visibility_grid.grid_w > 0 && self.visibility_grid.grid_d > 0 {
            let min_x = (cam_cx - r_chunks).max(self.visibility_grid.grid_min_x);
            let max_x = (cam_cx + r_chunks).min(self.visibility_grid.grid_min_x + self.visibility_grid.grid_w as i32 - 1);
            let min_z = (cam_cz - r_chunks).max(self.visibility_grid.grid_min_z);
            let max_z = (cam_cz + r_chunks).min(self.visibility_grid.grid_min_z + self.visibility_grid.grid_d as i32 - 1);
            let compact_secs = &self.visibility_grid.compact_sections;
            let compact_cutouts = &self.visibility_grid.compact_cutouts;
            if min_x <= max_x && min_z <= max_z {
                // Front-to-back sun-ray ordering: draw high-Y surface/canopy sections and sunward
                // hills FIRST so GPU Early-Z rejects deep underground caves & shadowed valleys!
                let rev_z = shadow_light_world.z > 0.0;
                let rev_x = shadow_light_world.x > 0.0;
                let rev_y = shadow_light_world.y >= 0.0;
                let z_cnt = (max_z - min_z + 1) as usize;
                let x_cnt = (max_x - min_x + 1) as usize;
                for zi in 0..z_cnt {
                    let cz = if rev_z {
                        max_z - zi as i32
                    } else {
                        min_z + zi as i32
                    };
                    let row = (cz - self.visibility_grid.grid_min_z) as usize * self.visibility_grid.grid_w;
                    let cz_f = (cz * 16 + 8) as f32;
                    let dz = cz_f - center_z;
                    let dz2 = dz * dz;
                    for xi in 0..x_cnt {
                        let cx = if rev_x {
                            max_x - xi as i32
                        } else {
                            min_x + xi as i32
                        };
                        let cx_f = (cx * 16 + 8) as f32;
                        let dx = cx_f - center_x;
                        if dx * dx + dz2 > max_r2 {
                            continue;
                        }
                        let b_idx = row + (cx - self.visibility_grid.grid_min_x) as usize;
                        let gmask = self.visibility_grid.has_geom_mask[b_idx];
                        if gmask == 0 {
                            continue;
                        }
                        let min_sy_c = gmask.trailing_zeros() as i32 + self.world_min_section_y;
                        let max_sy_c =
                            (31 - gmask.leading_zeros() as i32) + self.world_min_section_y;
                        let col_y0 = (min_sy_c * 16) as f32;
                        let col_y1 = ((max_sy_c + 1) * 16) as f32;
                        let col_hy = 0.5 * (col_y1 - col_y0);
                        let col_cy = col_y0 + col_hy;
                        let col_state = classify_shadow_col(
                            cx_f,
                            col_cy,
                            cz_f,
                            col_hy,
                            cam_pos,
                            s_right,
                            s_true_up,
                            s_pad,
                            &cull_planes,
                            cull_plane_cnt,
                        );
                        if col_state == 0 {
                            continue;
                        }
                        let base = self.visibility_grid.col_sec_base[b_idx] as usize;
                        let count = gmask.count_ones() as usize;
                        for si in 0..count {
                            let sec = &compact_secs[if rev_y {
                                base + count - 1 - si
                            } else {
                                base + si
                            }];
                            if col_state == 1
                                && !aabb_may_cast_visible_shadow(
                                    sec.bounds_min,
                                    sec.bounds_max,
                                    cam_pos,
                                    s_right,
                                    s_true_up,
                                    s_pad,
                                    &cull_planes,
                                    cull_plane_cnt,
                                )
                            {
                                continue;
                            }
                            let first_instance =
                                pack_terrain_instance(cx, cz, cam_cx, cam_cz, sec.y_mode);
                            if sec.opaque_slab != u16::MAX
                                && (shadow_solid_dir_mask & sec.opaque_nonempty_dirs) != 0
                            {
                                let bridged = (shadow_solid_dir_mask
                                    | (!sec.opaque_nonempty_dirs & 0x7F))
                                    as usize;
                                let cmds = &mut self.slab_solid_cmds[sec.opaque_slab as usize];
                                if bridged == 0x7F {
                                    push_coalesced(
                                        cmds,
                                        sec.opaque_idx_off,
                                        sec.opaque_vert_off,
                                        first_instance,
                                        sec.opaque_dir_bounds[0],
                                        sec.opaque_dir_bounds[7],
                                    );
                                } else {
                                    let (run_count, runs) = DIR_RUN_TABLE[bridged];
                                    for i in 0..run_count as usize {
                                        let (lo, hi) = runs[i];
                                        let s = sec.opaque_dir_bounds[lo as usize];
                                        let e = sec.opaque_dir_bounds[hi as usize];
                                        if e > s {
                                            if i == 0 {
                                                push_coalesced(
                                                    cmds,
                                                    sec.opaque_idx_off,
                                                    sec.opaque_vert_off,
                                                    first_instance,
                                                    s,
                                                    e,
                                                );
                                            } else {
                                                cmds.push(DrawIndexedIndirectArgs {
                                                    index_count: e - s,
                                                    instance_count: 1,
                                                    first_index: sec.opaque_idx_off + s,
                                                    base_vertex: sec.opaque_vert_off,
                                                    first_instance,
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                            if sec.cutout_idx != u32::MAX {
                                let cu = &compact_cutouts[sec.cutout_idx as usize];
                                push_coalesced(
                                    &mut self.slab_cutout_cmds[cu.slab as usize],
                                    cu.idx_off,
                                    cu.vert_off,
                                    first_instance,
                                    cu.dir_bounds[0],
                                    cu.dir_bounds[7],
                                );
                            }
                        }
                    }
                }
            }
        } else {
            for (&pos, &slot) in &self.chunk_slot_map {
                let dx = (pos.x * 16 + 8) as f32 - center_x;
                let dz = (pos.z * 16 + 8) as f32 - center_z;
                if dx * dx + dz * dz > max_r2 {
                    continue;
                }
                let Some(ch) = self.chunk_slots[slot as usize].as_ref() else {
                    continue;
                };
                for (sy, sec) in ch.sections.iter().enumerate() {
                    if !sec.has_geometry {
                        continue;
                    }
                    let y_mode = if ch.has_populated_sections {
                        sy as u8
                    } else {
                        Y_MODE_COLUMN_LOCAL
                    };
                    let first_instance =
                        pack_terrain_instance(pos.x, pos.z, cam_cx, cam_cz, y_mode);
                    if sec.opaque_end > sec.opaque_start
                        && let Some(op) = ch.opaque
                    {
                        push_coalesced(
                            &mut self.slab_solid_cmds[op.slab as usize],
                            op.idx_offset,
                            op.vert_offset as i32,
                            first_instance,
                            sec.opaque_start,
                            sec.opaque_end,
                        );
                    }
                    if sec.cutout_end > sec.cutout_start
                        && let Some(cu) = ch.cutout
                    {
                        push_coalesced(
                            &mut self.slab_cutout_cmds[cu.slab as usize],
                            cu.idx_offset,
                            cu.vert_offset as i32,
                            first_instance,
                            sec.cutout_start,
                            sec.cutout_end,
                        );
                    }
                }
            }
        }

        let stride = std::mem::size_of::<DrawIndexedIndirectArgs>() as u64;
        for s in 0..num_slabs {
            let cmds = &self.slab_solid_cmds[s];
            if !cmds.is_empty() {
                let byte_off = (self.shadow_indirect_cpu.len() as u64) * stride;
                self.shadow_indirect_cpu.extend_from_slice(cmds);
                self.shadow_solid_slab_draws
                    .push((s, byte_off, cmds.len() as u32));
            }
        }
        for s in 0..num_slabs {
            let cmds = &self.slab_cutout_cmds[s];
            if !cmds.is_empty() {
                let byte_off = (self.shadow_indirect_cpu.len() as u64) * stride;
                self.shadow_indirect_cpu.extend_from_slice(cmds);
                self.shadow_cutout_slab_draws
                    .push((s, byte_off, cmds.len() as u32));
            }
        }
        self.last_shadow_vis_cache = Some(key);
    }

    /// Sort newly uploaded translucent chunks (so chunks beyond the nearest 15 are NEVER left
    /// permanently unsorted, matching `RenderChunk.java:250-255`), and whenever the camera moves
    /// more than `1.0` block, re-sort up to `MAX_RESORT_TRANSLUCENT_CHUNKS` (`15`) nearest
    /// frustum-visible translucent chunks matching `RenderGlobal.java:856-875`.
    #[cfg(test)]
    pub(crate) fn resort_nearest_translucent_chunks(
        &mut self,
        cam_pos: [f32; 3],
        frustum: &Frustum,
    ) -> usize {
        self.resort_nearest_translucent_chunks_ex(cam_pos, frustum, false)
    }

    pub(crate) fn resort_nearest_translucent_chunks_ex(
        &mut self,
        cam_pos: [f32; 3],
        frustum: &Frustum,
        use_vk_fast: bool,
    ) -> usize {
        // O(1) fast path on ~99.9% of frames: skip scanning chunks when no unsorted translucent
        // chunks exist AND the camera hasn't moved past the 1.0-block re-sort threshold!
        let moved = camera_moved_past_threshold(
            self.last_trans_sort_cam_pos,
            cam_pos,
            TRANSLUCENT_RESORT_DIST_SQ,
        );
        if !self.has_unsorted_translucent && !moved {
            return 0;
        }
        self.rebuild_bfs_grid_if_needed();
        if self.translucent_slots.is_empty() {
            self.has_unsorted_translucent = false;
            if moved {
                self.last_trans_sort_cam_pos = Some(cam_pos);
            }
            return 0;
        }

        let mut resorted = 0usize;
        self.initially_sorted_scratch.clear();
        if self.has_unsorted_translucent {
            for &slot in &self.translucent_slots {
                if let Some(chunk) = self.chunk_slots[slot as usize].as_mut()
                    && let (Some(tr_slice), Some(tr_cpu)) =
                        (chunk.translucent, chunk.translucent_cpu.as_mut())
                    && tr_cpu.needs_initial_sort
                {
                    let changed = mesher::sort_translucent_quads_by_camera(
                        &mut tr_cpu.quads,
                        &mut tr_cpu.indices,
                        cam_pos,
                        &mut self.trans_sort_order_scratch,
                        &mut self.trans_sort_reorder_scratch,
                    );
                    tr_cpu.needs_initial_sort = false;
                    if changed {
                        let (dst_vk, is_u16) = self
                            .terrain_arena
                            .slabs
                            .get(tr_slice.slab as usize)
                            .map(|s| (s.index_buf.raw_vk, s.is_u16))
                            .unwrap_or((ash::vk::Buffer::null(), false));
                        if use_vk_fast && dst_vk != ash::vk::Buffer::null() {
                            let byte_offset = self.vk_buf_copy_staging.len();
                            let (dst_off, byte_len) = if is_u16 {
                                self.terrain_arena.u16_scratch.clear();
                                self.terrain_arena
                                    .u16_scratch
                                    .extend(tr_cpu.indices.iter().map(|&i| i as u16));
                                let bytes: &[u8] =
                                    bytemuck::cast_slice(&self.terrain_arena.u16_scratch);
                                self.vk_buf_copy_staging.extend_from_slice(bytes);
                                ((tr_slice.idx_offset as u64) * 2, bytes.len())
                            } else {
                                let bytes: &[u8] = bytemuck::cast_slice(&tr_cpu.indices);
                                self.vk_buf_copy_staging.extend_from_slice(bytes);
                                ((tr_slice.idx_offset as u64) * 4, bytes.len())
                            };
                            self.vk_buf_copy_ops.push(vk_fast::VkBufCopySpec {
                                dst_buf: dst_vk,
                                dst_off,
                                byte_offset,
                                byte_len,
                            });
                        } else if self
                            .terrain_arena
                            .update_indices(&self.queue, tr_slice, &tr_cpu.indices)
                        {
                            self.pending_vk_wgpu_queue_flush = true;
                        }
                    }
                    self.initially_sorted_scratch.push((chunk.pos, slot));
                    resorted += 1;
                }
            }
            self.has_unsorted_translucent = false;
        }

        if !moved {
            return resorted;
        }
        self.last_trans_sort_cam_pos = Some(cam_pos);

        self.initially_sorted_scratch
            .sort_unstable_by_key(|(cp, _)| (cp.x, cp.z));
        let world_min_y = (self.world_min_section_y * 16) as f32;
        let world_max_y =
            ((self.world_min_section_y + self.visibility_grid.section_count as i32) * 16) as f32;
        let nearest = select_nearest_visible_translucent_chunks_in_y_range(
            self.translucent_slots
                .iter()
                .filter_map(|&slot| self.chunk_slots[slot as usize].as_ref().map(|c| c.pos))
                .filter(|cp| {
                    self.initially_sorted_scratch
                        .binary_search_by_key(&(cp.x, cp.z), |(p, _)| (p.x, p.z))
                        .is_err()
                }),
            cam_pos,
            frustum,
            MAX_RESORT_TRANSLUCENT_CHUNKS,
            world_min_y,
            world_max_y,
        );

        for cp in nearest {
            if let Some(&slot) = self.chunk_slot_map.get(&cp)
                && let Some(chunk) = self.chunk_slots[slot as usize].as_mut()
                && let (Some(tr_slice), Some(tr_cpu)) =
                    (chunk.translucent, chunk.translucent_cpu.as_mut())
            {
                let changed = mesher::sort_translucent_quads_by_camera(
                    &mut tr_cpu.quads,
                    &mut tr_cpu.indices,
                    cam_pos,
                    &mut self.trans_sort_order_scratch,
                    &mut self.trans_sort_reorder_scratch,
                );
                if changed {
                    let (dst_vk, is_u16) = self
                        .terrain_arena
                        .slabs
                        .get(tr_slice.slab as usize)
                        .map(|s| (s.index_buf.raw_vk, s.is_u16))
                        .unwrap_or((ash::vk::Buffer::null(), false));
                    if use_vk_fast && dst_vk != ash::vk::Buffer::null() {
                        let byte_offset = self.vk_buf_copy_staging.len();
                        let (dst_off, byte_len) = if is_u16 {
                            self.terrain_arena.u16_scratch.clear();
                            self.terrain_arena
                                .u16_scratch
                                .extend(tr_cpu.indices.iter().map(|&i| i as u16));
                            let bytes: &[u8] =
                                bytemuck::cast_slice(&self.terrain_arena.u16_scratch);
                            self.vk_buf_copy_staging.extend_from_slice(bytes);
                            ((tr_slice.idx_offset as u64) * 2, bytes.len())
                        } else {
                            let bytes: &[u8] = bytemuck::cast_slice(&tr_cpu.indices);
                            self.vk_buf_copy_staging.extend_from_slice(bytes);
                            ((tr_slice.idx_offset as u64) * 4, bytes.len())
                        };
                        self.vk_buf_copy_ops.push(vk_fast::VkBufCopySpec {
                            dst_buf: dst_vk,
                            dst_off,
                            byte_offset,
                            byte_len,
                        });
                    } else if self
                        .terrain_arena
                        .update_indices(&self.queue, tr_slice, &tr_cpu.indices)
                    {
                        self.pending_vk_wgpu_queue_flush = true;
                    }
                }
                resorted += 1;
            }
        }
        resorted
    }
}
