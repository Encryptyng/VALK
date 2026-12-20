//! Persistent working set for section visibility traversal and the compact draw list.
//! A new grid always forces the first traversal to populate the chunk indices.

use super::culling::{BfsNode, BfsVisibleSec, CompactBfsSection, CompactCutoutSection, CompactTransChunk};
use crate::gpu_buffers::DrawIndexedIndirectArgs;
use crate::hiz;

/// Cache key for the omnidirectional 360° `VisGraph` reachability list (`reach_cols` /
/// `reach_sec_indices`). Because 3D `VisGraph` reachability from `(cam_cx, cam_sy, cam_cz)`
/// depends ONLY on world chunks and the player's 16×16×16 section coordinate (NEVER on yaw/pitch/FOV!),
/// mouse rotation skips the entire 3D BFS and sweeps only L1-cached reachable columns!
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ReachCacheKey {
    pub(super) chunks_version: u64,
    pub(super) cam_cx: i32,
    pub(super) cam_sy: i32,
    pub(super) cam_cz: i32,
    pub(super) min_section_y: i32,
    pub(super) grid_min_x: i32,
    pub(super) grid_min_z: i32,
    pub(super) grid_w: u16,
    pub(super) grid_d: u16,
    pub(super) sky_ceiling_sy: u8,
    pub(super) floor_sy: u8,
}

/// Cache key for pre-baked per-column / per-section `DrawIndexedIndirectArgs` + `GpuCullBounds`
/// streams valid across the entire exact camera-position interval `[baked_valid_min, baked_valid_max]`
/// (100% hit rate on mouse rotation, ~99.5% hit rate even while sprinting at high FPS!).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct BakedDrawKey {
    pub(super) reach_key: ReachCacheKey,
    pub(super) dir_margin_bits: u32,
}

pub(super) const BAKED_COL_MULTI_SLAB: u8 = 1 << 0;
pub(super) const BAKED_COL_HAS_TR: u8 = 1 << 1;
pub(super) const BAKED_COL_HAS_GT: u8 = 1 << 2;
pub(super) const BAKED_COL_HAS_GS: u8 = 1 << 3;
pub(super) const BAKED_COL_HAS_S: u8 = 1 << 4;
pub(super) const BAKED_COL_HAS_GC: u8 = 1 << 5;
pub(super) const BAKED_COL_HAS_C: u8 = 1 << 6;

/// Compact 40-byte column descriptor for O(1) `memcpy` draw emission when `cv == 2` (fully inside
/// frustum) and single-slab, falling back to `baked_secs[sec_start..sec_start+sec_count]` on `cv == 1`.
#[derive(Clone, Copy)]
pub(super) struct BakedCol {
    pub(super) sec_start: u32,
    pub(super) col_tris: u32,
    pub(super) gs_start: u32,
    pub(super) s_start: u32,
    pub(super) gc_start: u32,
    pub(super) c_start: u32,
    pub(super) gt_start: u32,
    pub(super) b_idx: u16,
    pub(super) gx: u8,
    pub(super) gz: u8,
    pub(super) sec_count: u8,
    pub(super) flags: u8,
    pub(super) gs_len: u8,
    pub(super) gs_slab: u8,
    pub(super) s_len: u8,
    pub(super) s_slab: u8,
    pub(super) gc_len: u8,
    pub(super) gc_slab: u8,
    pub(super) c_len: u8,
    pub(super) c_slab: u8,
    pub(super) gt_len: u8,
    pub(super) _pad: u8,
}

/// Compact pre-baked section record used for `cv == 1` frustum-edge columns and multi-slab columns.
/// Bounds are pre-padded by `±0.5` blocks for zero-arithmetic frustum AABB tests!
#[derive(Clone, Copy)]
pub(super) struct BakedSec {
    pub(super) pad_min: [f32; 3],
    pub(super) pad_max: [f32; 3],
    pub(super) tris: u32,
    pub(super) gs_start: u32,
    pub(super) s_start: u32,
    pub(super) gc_start: u32,
    pub(super) c_start: u32,
    pub(super) gt_sec_idx: u32,
    pub(super) gs_slab: u16,
    pub(super) s_slab: u16,
    pub(super) gc_slab: u16,
    pub(super) c_slab: u16,
    pub(super) gs_len: u8,
    pub(super) s_len: u8,
    pub(super) gc_len: u8,
    pub(super) c_len: u8,
}

/// Pre-baked greedy flat-water section draws so sorting & emitting 200+ ocean water sections
/// copies pre-built `DrawIndexedIndirectArgs` with ZERO `compact_secs`/`DIR_RUN_TABLE` lookups!
#[derive(Clone, Copy)]
pub(super) struct BakedGtSec {
    pub(super) cmd_start: u32,
    pub(super) tris: u32,
    pub(super) slab: u16,
    pub(super) cmd_len: u8,
    pub(super) _pad: u8,
}

/// Compact 12-byte column record in front-to-back BFS order pointing to its reachable sections.
#[derive(Clone, Copy)]
pub(super) struct ReachableCol {
    pub(super) sec_start: u32,
    pub(super) col_idx: u16,
    pub(super) b_idx: u16,
    pub(super) gx: u8,
    pub(super) gz: u8,
    pub(super) sec_count: u8,
    pub(super) _pad: u8,
}

pub(crate) struct VisibilityGrid {
    pub(super) grid_version: u64,
    pub(crate) min_section_y: i32,
    pub(crate) section_count: usize,
    pub(super) grid_min_x: i32,
    pub(super) grid_min_z: i32,
    pub(super) grid_w: usize,
    pub(super) grid_d: usize,
    pub(super) chunk_slots: Vec<u32>,
    /// L1-resident per-column bitmask (bit `sy` = `1` iff section `sy` has draw geometry).
    pub(crate) has_geom_mask: Vec<u32>,
    /// L1-resident per-column bitmask (bit `sy` = `1` iff section `sy` has NO geometry AND
    /// `SectionVisibility::NONE` — pre-loaded into `visited_col` so BFS rejects already-visited,
    /// out-of-frustum, and sealed-underground sections in ONE single bit-test!).
    pub(super) dead_sec_mask: Vec<u32>,
    /// L1-resident per-column 2-bit-per-section `VisGraph` classification
    /// (`0` = `ALL`, `1` = `NONE`, `2` = partial -> read `CompactBfsSection::visibility`, up to 32 sections).
    pub(crate) vis_kind: Vec<u64>,
    /// Per-column starting offset into `compact_sections` for non-empty sections.
    pub(super) col_sec_base: Vec<u32>,
    /// Contiguous packed draw/visibility records ONLY for non-empty sections (80 B each).
    pub(super) compact_sections: Vec<CompactBfsSection>,
    /// Contiguous packed cutout records ONLY for sections that have cutout geometry (44 B each).
    pub(super) compact_cutouts: Vec<CompactCutoutSection>,
    /// Contiguous packed greedy-solid records ONLY for sections with greedy opaque quads.
    pub(super) compact_greedy_solids: Vec<CompactCutoutSection>,
    /// Contiguous packed greedy-cutout records ONLY for sections with greedy cutout quads.
    pub(super) compact_greedy_cutouts: Vec<CompactCutoutSection>,
    /// Contiguous packed greedy-translucent records ONLY for sections with flat still water quads.
    pub(super) compact_greedy_trans: Vec<CompactCutoutSection>,
    /// Per-column compact translucent slice (`idx_count == 0` if none), indexed by `b_idx`.
    pub(super) col_trans: Vec<CompactTransChunk>,
    pub(crate) queue: Vec<BfsNode>,
    /// Front-to-back visible section indices collected by Pass 1 BFS for Pass 2 MDI emission.
    pub(super) visible_secs: Vec<BfsVisibleSec>,
    /// L1-resident per-column 32-bit visited bitset (bit `sy` = section `(gx, sy, gz)` visited).
    pub(crate) visited_col: Vec<u32>,
    /// L1-resident per-column pre-classified frustum+distance state (`0/1/2` in bits 0..2,
    /// bit 2 = `1` iff column is in the 3×3 camera neighborhood).
    pub(super) col_vis_u8: Vec<u8>,
    /// L1-resident 1-bit-per-column seen bitset for chunk & translucent deduplication (`20 u64`s for 1,225 chunks!).
    pub(crate) col_seen_bits: Vec<u64>,
    /// Omnidirectional 360° `VisGraph` reachability cache (rebuilt ONLY on chunk edit or 16-block section cross!).
    pub(super) reach_key: Option<ReachCacheKey>,
    pub(super) reach_cols: Vec<ReachableCol>,
    pub(super) reach_sec_indices: Vec<u32>,
    /// Scratch per-column bitmask of reached geometry sections during omnidirectional BFS rebuild.
    pub(super) reach_col_geom_mask: Vec<u32>,
    /// Scratch column discovery order (`(col_idx, b_idx, gx, gz)`) during omnidirectional BFS rebuild.
    pub(super) reach_col_order: Vec<(u16, u16, u8, u8)>,
    /// Pre-baked per-column / per-section draw command cache (valid across exact `baked_valid_min..max` box).
    pub(super) baked_key: Option<BakedDrawKey>,
    pub(super) baked_cam_pos: [f32; 3],
    pub(super) baked_valid_min: [f32; 3],
    pub(super) baked_valid_max: [f32; 3],
    /// Exact tight vertical bounds `[min_y, max_y]` across all reachable sections so
    /// `classify_columns_grid` avoids false `PARTIAL` splits from unreachable bedrock caves!
    pub(super) baked_reach_y_lo: f32,
    pub(super) baked_reach_y_hi: f32,
    /// Tight 2-byte L1 array parallel to `baked_cols` so `cv == 0` skips touching `baked_cols`!
    pub(super) baked_col_vis_idx: Vec<u16>,
    pub(super) baked_cols: Vec<BakedCol>,
    pub(super) baked_secs: Vec<BakedSec>,
    pub(super) baked_gt_secs: Vec<BakedGtSec>,
    pub(super) baked_gt_cmds: Vec<DrawIndexedIndirectArgs>,
    pub(super) baked_gs_cmds: Vec<DrawIndexedIndirectArgs>,
    pub(super) baked_gs_bounds: Vec<hiz::GpuCullBounds>,
    pub(super) baked_s_cmds: Vec<DrawIndexedIndirectArgs>,
    pub(super) baked_s_bounds: Vec<hiz::GpuCullBounds>,
    pub(super) baked_gc_cmds: Vec<DrawIndexedIndirectArgs>,
    pub(super) baked_gc_bounds: Vec<hiz::GpuCullBounds>,
    pub(super) baked_c_cmds: Vec<DrawIndexedIndirectArgs>,
    pub(super) baked_c_bounds: Vec<hiz::GpuCullBounds>,
}

impl Default for VisibilityGrid {
    fn default() -> Self {
        Self {
            grid_version: u64::MAX,
            min_section_y: 0,
            section_count: 16,
            grid_min_x: 0,
            grid_min_z: 0,
            grid_w: 0,
            grid_d: 0,
            chunk_slots: Vec::new(),
            has_geom_mask: Vec::new(),
            dead_sec_mask: Vec::new(),
            vis_kind: Vec::new(),
            col_sec_base: Vec::new(),
            compact_sections: Vec::new(),
            compact_cutouts: Vec::new(),
            compact_greedy_solids: Vec::new(),
            compact_greedy_cutouts: Vec::new(),
            compact_greedy_trans: Vec::new(),
            col_trans: Vec::new(),
            queue: Vec::with_capacity(4096),
            visible_secs: Vec::with_capacity(2048),
            visited_col: Vec::new(),
            col_vis_u8: Vec::new(),
            col_seen_bits: Vec::new(),
            reach_key: None,
            reach_cols: Vec::with_capacity(1024),
            reach_sec_indices: Vec::with_capacity(4096),
            reach_col_geom_mask: Vec::new(),
            reach_col_order: Vec::with_capacity(1024),
            baked_key: None,
            baked_cam_pos: [0.0; 3],
            baked_valid_min: [0.0; 3],
            baked_valid_max: [0.0; 3],
            baked_reach_y_lo: 0.0,
            baked_reach_y_hi: 256.0,
            baked_col_vis_idx: Vec::with_capacity(1024),
            baked_cols: Vec::with_capacity(1024),
            baked_secs: Vec::with_capacity(4096),
            baked_gt_secs: Vec::with_capacity(1024),
            baked_gt_cmds: Vec::with_capacity(1024),
            baked_gs_cmds: Vec::with_capacity(4096),
            baked_gs_bounds: Vec::with_capacity(4096),
            baked_s_cmds: Vec::with_capacity(4096),
            baked_s_bounds: Vec::with_capacity(4096),
            baked_gc_cmds: Vec::with_capacity(1024),
            baked_gc_bounds: Vec::with_capacity(1024),
            baked_c_cmds: Vec::with_capacity(1024),
            baked_c_bounds: Vec::with_capacity(1024),
        }
    }
}
