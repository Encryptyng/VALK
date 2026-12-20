//! Thread-local chunk meshing scratch arena, bitmask-accelerated lossless 2D greedy meshing
//! into 16-byte `GpuQuadAtom`s for `Texture2DArray` vertex pulling, and 7-bucket directional
//! triangle classification.

use valkyria_assets::BlockAtlas;
use valkyria_core::Face;
use valkyria_mesher::fluid_mesh::FluidVertex;

use super::biome::{AtlasTileMicroCache, BakedTileMicroCache, ChunkBiomeCache};
use super::lighting_ao::SectionPadCache;
use super::{AtlasArrayLut, GpuQuadAtom, TerrainVertex};

/// Thread-local reusable chunk-meshing scratch state (100% lock-free across `ChunkMeshWorker`
/// threads, eliminating ~10 Vec heap allocations and ~32 KB stack zero-init per chunk!).
pub(super) struct ChunkMesherScratch {
    pub(super) pad: SectionPadCache,
    pub(super) tile_cache: AtlasTileMicroCache,
    pub(super) baked_tile_cache: BakedTileMicroCache,
    pub(super) biome_cache: ChunkBiomeCache,
    pub(super) fluid_verts: Vec<FluidVertex>,
    pub(super) fluid_light: Vec<[f32; 2]>,
    pub(super) fluid_idx: Vec<u32>,
    pub(super) opaque_dir_buckets: [Vec<u32>; 7],
    pub(super) cutout_dir_buckets: [Vec<u32>; 7],
    pub(super) greedy_solid_entries: [Vec<(u16, u64)>; 6],
    pub(super) greedy_cutout_entries: [Vec<(u16, u64)>; 6],
    pub(super) greedy_trans_entries: [Vec<(u16, u64)>; 6],
    pub(super) greedy_slice_entries: [Vec<(u8, u64)>; 16],
    pub(super) greedy_grid: [u64; 256],
    pub(super) smooth_u_tail: [u32; 256],
    pub(super) smooth_v_tail: [u32; 256],
    pub(super) smooth_gen: u32,
    pub(super) greedy_solid_dir_buckets: [Vec<GpuQuadAtom>; 7],
    pub(super) greedy_cutout_dir_buckets: [Vec<GpuQuadAtom>; 7],
    pub(super) greedy_trans_dir_buckets: [Vec<GpuQuadAtom>; 7],
    pub(super) cached_atlas_sig: Option<(usize, usize, usize, u32, u32, usize)>,
    pub(super) cached_baked_ptr: usize,
    pub(super) cached_atlas_lut: Option<((usize, usize, usize, u32, u32, usize), AtlasArrayLut)>,
    pub(super) unclassified_idx: Vec<u32>,
}

impl ChunkMesherScratch {
    pub(super) fn new() -> Self {
        Self {
            pad: SectionPadCache::new(),
            tile_cache: AtlasTileMicroCache::new(),
            baked_tile_cache: BakedTileMicroCache::new(),
            biome_cache: ChunkBiomeCache::new(),
            fluid_verts: Vec::with_capacity(24),
            fluid_light: Vec::with_capacity(24),
            fluid_idx: Vec::with_capacity(36),
            opaque_dir_buckets: std::array::from_fn(|_| Vec::with_capacity(512)),
            cutout_dir_buckets: std::array::from_fn(|_| Vec::with_capacity(128)),
            greedy_solid_entries: std::array::from_fn(|_| Vec::with_capacity(256)),
            greedy_cutout_entries: std::array::from_fn(|_| Vec::with_capacity(64)),
            greedy_trans_entries: std::array::from_fn(|_| Vec::with_capacity(64)),
            greedy_slice_entries: std::array::from_fn(|_| Vec::with_capacity(64)),
            greedy_grid: [0u64; 256],
            smooth_u_tail: [0u32; 256],
            smooth_v_tail: [0u32; 256],
            smooth_gen: 0,
            greedy_solid_dir_buckets: std::array::from_fn(|_| Vec::with_capacity(128)),
            greedy_cutout_dir_buckets: std::array::from_fn(|_| Vec::with_capacity(32)),
            greedy_trans_dir_buckets: std::array::from_fn(|_| Vec::with_capacity(16)),
            cached_atlas_sig: None,
            cached_baked_ptr: 0,
            cached_atlas_lut: None,
            unclassified_idx: Vec::with_capacity(128),
        }
    }

    #[inline(always)]
    fn atlas_sig(atlas: &BlockAtlas) -> (usize, usize, usize, u32, u32, usize) {
        (
            atlas as *const BlockAtlas as usize,
            atlas.rgba.as_ptr() as usize,
            atlas.rgba.len(),
            atlas.width,
            atlas.height,
            atlas.tiles.len(),
        )
    }

    #[inline]
    pub(super) fn get_or_build_atlas_lut(&mut self, atlas: &BlockAtlas) -> &AtlasArrayLut {
        let sig = Self::atlas_sig(atlas);
        let rebuild = match self.cached_atlas_lut {
            Some((prev_sig, _)) => prev_sig != sig,
            None => true,
        };
        if rebuild {
            self.cached_atlas_lut = Some((sig, AtlasArrayLut::from_atlas(atlas)));
        }
        &self.cached_atlas_lut.as_ref().unwrap().1
    }

    #[inline]
    pub(super) fn reset_for_chunk(&mut self, atlas: &BlockAtlas, baked_ptr: usize) {
        let sig = Self::atlas_sig(atlas);
        if self.cached_atlas_sig != Some(sig) {
            self.cached_atlas_sig = Some(sig);
            self.tile_cache.reset();
            self.baked_tile_cache.reset();
            self.cached_baked_ptr = baked_ptr;
        } else if self.cached_baked_ptr != baked_ptr {
            self.baked_tile_cache.reset();
            self.cached_baked_ptr = baked_ptr;
        }
        self.biome_cache.reset();
    }
}

thread_local! {
    pub(super) static MESHER_SCRATCH: std::cell::RefCell<ChunkMesherScratch> =
        std::cell::RefCell::new(ChunkMesherScratch::new());
}

#[inline(always)]
pub(super) fn quant_u8_01(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline(always)]
pub(super) fn uniform_face_color_light_packed(
    tint: [f32; 3],
    face_shade: f32,
    corners_15: [u16; 4],
) -> Option<([u8; 3], [u8; 2])> {
    let c0 = corners_15[0];
    let l0 = c0 & 0x0FFF;
    if ((l0 ^ (corners_15[1] & 0x0FFF))
        | (l0 ^ (corners_15[2] & 0x0FFF))
        | (l0 ^ (corners_15[3] & 0x0FFF)))
        != 0
    {
        return None;
    }
    let ao_lut = &super::lighting_ao::AO_BY_OPEN_COUNT;
    let s0 = ao_lut[(c0 >> 12) as usize] * face_shade;
    let r0 = quant_u8_01(tint[0] * s0);
    let g0 = quant_u8_01(tint[1] * s0);
    let b0 = quant_u8_01(tint[2] * s0);
    for &ci in &corners_15[1..] {
        if (ci >> 12) == (c0 >> 12) {
            continue;
        }
        let si = ao_lut[(ci >> 12) as usize] * face_shade;
        if quant_u8_01(tint[0] * si) != r0
            || quant_u8_01(tint[1] * si) != g0
            || quant_u8_01(tint[2] * si) != b0
        {
            return None;
        }
    }
    let bl_240 = ((c0 & 0x3F) as u8) << 2;
    let sl_240 = (((c0 >> 6) & 0x3F) as u8) << 2;
    Some(([r0, g0, b0], [bl_240, sl_240]))
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_smooth_quad_atom_packed(
    quads: &mut Vec<GpuQuadAtom>,
    dir_bucket: usize,
    lx: usize,
    ly: usize,
    lz: usize,
    tile_layer: u16,
    uv_rot_steps: u8,
    flip_uv_u: bool,
    tint: [f32; 3],
    corners_15: [u16; 4],
    is_composited_grass_side: bool,
    flip_quad: bool,
) {
    let uv_xform = u32::from((uv_rot_steps & 3) | (u8::from(flip_uv_u) << 2));
    let tint_rgb = [
        quant_u8_01(tint[0]),
        quant_u8_01(tint[1]),
        quant_u8_01(tint[2]),
    ];
    quads.push(GpuQuadAtom::pack_smooth(
        lx as u32,
        ly as u32,
        lz as u32,
        dir_bucket as u32,
        uv_xform,
        is_composited_grass_side,
        tile_layer,
        flip_quad,
        tint_rgb,
        corners_15,
    ));
}

#[inline(always)]
pub(super) fn pack_greedy_key(
    tile_layer: u16,
    uv_rot_steps: u8,
    flip_uv_u: bool,
    rgb: [u8; 3],
    light_240: [u8; 2],
    shade_only: u8,
) -> u64 {
    let xform = u64::from((uv_rot_steps & 3) | (u8::from(flip_uv_u) << 2));
    (1u64 << 63)
        | u64::from(tile_layer & 0x7FF)
        | (xform << 11)
        | (u64::from(rgb[0]) << 14)
        | (u64::from(rgb[1]) << 22)
        | (u64::from(rgb[2]) << 30)
        | (u64::from(light_240[0]) << 38)
        | (u64::from(light_240[1]) << 46)
        | (u64::from(shade_only) << 54)
}

#[inline(always)]
pub(super) fn pack_greedy_cell(face: Face, lx: usize, ly: usize, lz: usize) -> u16 {
    let (slice, u, v) = match face {
        Face::Down | Face::Up => (ly, lx, lz),
        Face::North | Face::South => (lz, lx, ly),
        Face::West | Face::East => (lx, lz, ly),
    };
    ((slice as u16) << 8) | ((v as u16) << 4) | (u as u16)
}

/// Lossless 1D-constant Smooth-AO strip coalescer.
///
/// Whenever a smooth quad's 4 corner values are constant along `u` (`c0 == c1 && c3 == c2`) or
/// constant along `v` (`c0 == c3 && c1 == c2`), its interpolated AO + light is a pure 1D linear
/// ramp independent of the quad diagonal — so adjacent matching faces in `(ly, lz, lx)` monotonic
/// traversal order merge into exact `w × 1` or `1 × h` strips packed in the unused top 8 bits of
/// `GpuQuadAtom::w1` (0 extra VRAM bytes, 100% mathematically identical Smooth AO & Smooth Light!).
#[inline]
fn coalesce_smooth_strips(
    quads: &mut Vec<GpuQuadAtom>,
    dir_bucket: usize,
    u_tail: &mut [u32; 256],
    v_tail: &mut [u32; 256],
    epoch: &mut u32,
) {
    let n = quads.len();
    if n < 2 {
        return;
    }
    let next_gen = epoch.wrapping_add(1);
    if next_gen == 0 || next_gen >= 0xFFFF {
        u_tail.fill(0);
        v_tail.fill(0);
        *epoch = 1;
    } else {
        *epoch = next_gen;
    }
    let g_tag = (*epoch) << 16;
    let mut write_i = 0usize;
    for read_i in 0..n {
        let mut q = quads[read_i];
        let c0 = q.w2 & 0xFFFF;
        let c1 = q.w2 >> 16;
        let c2 = q.w3 & 0xFFFF;
        let c3 = q.w3 >> 16;
        let u_const = c0 == c1 && c3 == c2;
        let v_const = !u_const && c0 == c3 && c1 == c2;
        if u_const || v_const {
            // 1D linear ramp is identical across both diagonals; canonicalize `flip_quad = 1`.
            q.w0 |= 1u32 << 31;
            let lx = q.w0 & 15;
            let ly = (q.w0 >> 4) & 15;
            let lz = (q.w0 >> 8) & 15;
            let (slice, u, v) = match dir_bucket {
                0 | 1 => (ly, lx, lz),
                2 | 3 => (lz, lx, ly),
                _ => (lx, lz, ly),
            };
            if u_const {
                let slot = ((slice << 4) | v) as usize;
                let entry = u_tail[slot];
                if (entry & 0xFFFF_0000) == g_tag {
                    let prev_idx = (entry & 0xFFFF) as usize;
                    let prev = &mut quads[prev_idx];
                    let prev_u = match dir_bucket {
                        0..=3 => prev.w0 & 15,
                        _ => (prev.w0 >> 8) & 15,
                    };
                    let prev_w = ((prev.w1 >> 24) & 15) + 1;
                    if prev_u + prev_w == u
                        && prev_w < 16
                        && (prev.w0 & !0xFFF) == (q.w0 & !0xFFF)
                        && (prev.w1 & 0x00FF_FFFF) == (q.w1 & 0x00FF_FFFF)
                        && prev.w2 == q.w2
                        && prev.w3 == q.w3
                    {
                        prev.w1 = (prev.w1 & 0xF0FF_FFFF) | (prev_w << 24);
                        continue;
                    }
                }
                quads[write_i] = q;
                u_tail[slot] = g_tag | (write_i as u32);
                write_i += 1;
            } else {
                let slot = ((slice << 4) | u) as usize;
                let entry = v_tail[slot];
                if (entry & 0xFFFF_0000) == g_tag {
                    let prev_idx = (entry & 0xFFFF) as usize;
                    let prev = &mut quads[prev_idx];
                    let prev_v = match dir_bucket {
                        0 | 1 => (prev.w0 >> 8) & 15,
                        _ => (prev.w0 >> 4) & 15,
                    };
                    let prev_h = ((prev.w1 >> 28) & 15) + 1;
                    if prev_v + prev_h == v
                        && prev_h < 16
                        && (prev.w0 & !0xFFF) == (q.w0 & !0xFFF)
                        && (prev.w1 & 0x00FF_FFFF) == (q.w1 & 0x00FF_FFFF)
                        && prev.w2 == q.w2
                        && prev.w3 == q.w3
                    {
                        prev.w1 = (prev.w1 & 0x0FFF_FFFF) | (prev_h << 28);
                        continue;
                    }
                }
                quads[write_i] = q;
                v_tail[slot] = g_tag | (write_i as u32);
                write_i += 1;
            }
        } else {
            quads[write_i] = q;
            write_i += 1;
        }
    }
    quads.truncate(write_i);
}

/// Bitmask row-occupancy 2D greedy rectangle sweeper: partitions entries by slice in one pass,
/// skips empty columns via `trailing_zeros()`, rejects non-matching rows in 1 bitmask op, and
/// emits final 16-byte `GpuQuadAtom`s directly with zero vertex expansion or stack zeroing.
#[allow(clippy::too_many_arguments)]
pub(super) fn flush_greedy_layer(
    entries_by_face: &mut [Vec<(u16, u64)>; 6],
    slice_entries: &mut [Vec<(u8, u64)>; 16],
    grid: &mut [u64; 256],
    smooth_u_tail: &mut [u32; 256],
    smooth_v_tail: &mut [u32; 256],
    smooth_gen: &mut u32,
    dir_buckets: &mut [Vec<GpuQuadAtom>; 7],
) {
    for dir_bucket in 0..6usize {
        coalesce_smooth_strips(
            &mut dir_buckets[dir_bucket],
            dir_bucket,
            smooth_u_tail,
            smooth_v_tail,
            smooth_gen,
        );
        let entries = &mut entries_by_face[dir_bucket];
        if entries.is_empty() {
            continue;
        }
        let quads = &mut dir_buckets[dir_bucket];
        let mut slice_mask = 0u16;
        for &(cell, key) in entries.iter() {
            let slice = ((cell >> 8) & 15) as usize;
            slice_mask |= 1u16 << slice;
            slice_entries[slice].push((cell as u8, key));
        }
        entries.clear();

        let mut m = slice_mask;
        while m != 0 {
            let slice = m.trailing_zeros() as usize;
            m &= m - 1;
            let mut row_occ = [0u16; 16];
            for &(uv, key) in &slice_entries[slice] {
                let v = (uv >> 4) as usize;
                let u = (uv & 15) as usize;
                row_occ[v] |= 1u16 << u;
                grid[uv as usize] = key;
            }
            slice_entries[slice].clear();

            for v0 in 0..16usize {
                while row_occ[v0] != 0 {
                    let u0 = row_occ[v0].trailing_zeros() as usize;
                    let row0 = v0 << 4;
                    let key = grid[row0 | u0];
                    let max_w = (!(row_occ[v0] >> u0)).trailing_zeros() as usize;
                    let mut w = 1usize;
                    while w < max_w && grid[row0 | (u0 + w)] == key {
                        w += 1;
                    }
                    let span_mask = (((1u32 << w) - 1) << u0) as u16;
                    let mut h = 1usize;
                    'grow_v: while v0 + h < 16 {
                        if (row_occ[v0 + h] & span_mask) != span_mask {
                            break;
                        }
                        let row = (v0 + h) << 4;
                        for du in 0..w {
                            if grid[row | (u0 + du)] != key {
                                break 'grow_v;
                            }
                        }
                        h += 1;
                    }
                    for dv in 0..h {
                        row_occ[v0 + dv] &= !span_mask;
                    }

                    let tile_layer = (key & 0x7FF) as u16;
                    let xform = ((key >> 11) & 7) as u32;
                    let r = ((key >> 14) & 0xFF) as u8;
                    let g = ((key >> 22) & 0xFF) as u8;
                    let b = ((key >> 30) & 0xFF) as u8;
                    let bl = ((key >> 38) & 0xFF) as u8;
                    let sl = ((key >> 46) & 0xFF) as u8;
                    let shade_only = ((key >> 54) & 0xFF) as u8;

                    let (lx, ly, lz) = match dir_bucket {
                        0 | 1 => (u0 as u32, slice as u32, v0 as u32),
                        2 | 3 => (u0 as u32, v0 as u32, slice as u32),
                        _ => (slice as u32, v0 as u32, u0 as u32),
                    };
                    quads.push(GpuQuadAtom::pack_uniform(
                        lx,
                        ly,
                        lz,
                        dir_bucket as u32,
                        xform,
                        shade_only != 0,
                        tile_layer,
                        w as u32,
                        h as u32,
                        [r, g, b],
                        shade_only,
                        [bl, sl],
                    ));
                }
            }
        }
    }
}

/// Classifies newly-emitted non-FullCube triangle indices (`unclassified`) into the 7 Sodium
/// directional buckets (`0=-Y, 1=+Y, 2=-Z, 3=+Z, 4=-X, 5=+X, 6=Unaligned`) in exact block
/// traversal order.
#[inline]
pub(super) fn classify_triangles_into_buckets(
    verts: &[TerrainVertex],
    unclassified: &[u32],
    buckets: &mut [Vec<u32>; 7],
) {
    let mut i = 0usize;
    while i + 2 < unclassified.len() {
        let i0 = unclassified[i];
        let i1 = unclassified[i + 1];
        let i2 = unclassified[i + 2];
        let p0 = verts[i0 as usize].pos;
        let p1 = verts[i1 as usize].pos;
        let p2 = verts[i2 as usize].pos;
        let e1x = p1[0] - p0[0];
        let e1y = p1[1] - p0[1];
        let e1z = p1[2] - p0[2];
        let e2x = p2[0] - p0[0];
        let e2y = p2[1] - p0[1];
        let e2z = p2[2] - p0[2];
        let nx = e1y * e2z - e1z * e2y;
        let ny = e1z * e2x - e1x * e2z;
        let nz = e1x * e2y - e1y * e2x;
        let ax = nx.abs();
        let ay = ny.abs();
        let az = nz.abs();
        let max_a = ax.max(ay).max(az);
        let bucket = if max_a <= 1e-9 {
            6
        } else {
            let eps = max_a * 1e-3;
            if ax <= eps && az <= eps {
                usize::from(ny > 0.0) // 0 = -Y, 1 = +Y
            } else if ax <= eps && ay <= eps {
                2 + usize::from(nz > 0.0) // 2 = -Z, 3 = +Z
            } else if ay <= eps && az <= eps {
                4 + usize::from(nx > 0.0) // 4 = -X, 5 = +X
            } else {
                6 // Unaligned
            }
        };
        let b = &mut buckets[bucket];
        b.push(i0);
        b.push(i1);
        b.push(i2);
        i += 3;
    }
}
