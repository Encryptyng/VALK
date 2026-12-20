//! Magnification and final 4x Voronoi interpolation.

use super::{Area, BiomeGenLayers, BufferPool, rng::LayerRng};

#[inline]
fn uniform(nw: i32, ne: i32, sw: i32, se: i32) -> bool {
    (nw == ne) & (nw == sw) & (nw == se)
}

impl BiomeGenLayers {
    pub(super) fn eval_zoom(
        &self,
        parent: usize,
        fuzzy: bool,
        rng: &mut LayerRng,
        area: Area,
        pool: &mut BufferPool,
    ) -> Vec<i32> {
        let Area {
            x: area_x,
            z: area_z,
            w,
            h,
        } = area;
        let parent_x = area_x >> 1;
        let parent_z = area_z >> 1;
        let crop_x = (area_x & 1) as usize;
        let crop_z = (area_z & 1) as usize;
        // Include exactly one more parent sample than the number of 2x2
        // squares touched. The low bit accounts for an odd starting column.
        let parent_width = (crop_x + w).div_ceil(2) + 1;
        let parent_height = (crop_z + h).div_ceil(2) + 1;

        let parent_cells = self.eval(
            parent,
            Area {
                x: parent_x,
                z: parent_z,
                w: parent_width,
                h: parent_height,
            },
            pool,
        );
        let stride_out = (parent_width - 1) << 1;
        let zoom_height = (parent_height - 1) << 1;
        let mut zoomed = pool.acquire(stride_out * zoom_height);

        for lz in 0..(parent_height - 1) {
            let mut dst = (lz << 1) * stride_out;
            let row0 = lz * parent_width;
            let row1 = (lz + 1) * parent_width;
            let mut nw = parent_cells[row0];
            let mut sw = parent_cells[row1];
            let cz = ((parent_z + lz as i32).wrapping_shl(1)) as i64;

            for lx in 0..(parent_width - 1) {
                let ne = parent_cells[row0 + lx + 1];
                let se = parent_cells[row1 + lx + 1];

                // Each square has its own seed. A uniform square has the same
                // result for every draw, so it can bypass the generator entirely.
                if uniform(nw, ne, sw, se) {
                    zoomed[dst] = nw;
                    zoomed[dst + 1] = nw;
                    zoomed[dst + stride_out] = nw;
                    zoomed[dst + stride_out + 1] = nw;
                    dst += 2;
                    continue;
                }
                rng.init_chunk_seed(((parent_x + lx as i32).wrapping_shl(1)) as i64, cz);
                zoomed[dst] = nw;
                zoomed[dst + stride_out] = rng.select_random_2(nw, sw);
                dst += 1;
                zoomed[dst] = rng.select_random_2(nw, ne);
                zoomed[dst + stride_out] = if fuzzy {
                    rng.select_random_4(nw, ne, sw, se)
                } else {
                    rng.select_mode_or_random(nw, ne, sw, se)
                };
                dst += 1;

                nw = ne;
                sw = se;
            }
        }

        if crop_x == 0 && crop_z == 0 && stride_out == w && zoom_height == h {
            pool.release(parent_cells);
            return zoomed;
        }

        let mut out = pool.acquire(w * h);
        crop(&zoomed, stride_out, crop_x, crop_z, w, &mut out);
        pool.release(zoomed);
        pool.release(parent_cells);
        out
    }

    pub(super) fn eval_voronoi(
        &self,
        parent: usize,
        rng: &mut LayerRng,
        area: Area,
        pool: &mut BufferPool,
    ) -> Vec<i32> {
        let ax = area.x - 2;
        let az = area.z - 2;
        let crop_x = (ax & 3) as usize;
        let crop_z = (az & 3) as usize;
        // Include the parent cell to the east and south for interpolation.
        let region = Area {
            x: ax >> 2,
            z: az >> 2,
            w: (crop_x + area.w).div_ceil(4) + 1,
            h: (crop_z + area.h).div_ceil(4) + 1,
        };
        let cells = self.eval(parent, region, pool);
        let width = (region.w - 1) * 4;
        let height = (region.h - 1) * 4;
        let mut zoomed = pool.acquire(width * height);
        voronoi(rng, region, &cells, region.w, &mut zoomed);
        let mut out = pool.acquire(area.w * area.h);
        crop(&zoomed, width, crop_x, crop_z, area.w, &mut out);
        pool.release(zoomed);
        pool.release(cells);
        out
    }
}

pub(super) fn crop<T: Copy>(src: &[T], stride: usize, x: usize, z: usize, width: usize, out: &mut [T]) {
    if width == 0 {
        return;
    }
    for (row, dst) in out.chunks_exact_mut(width).enumerate() {
        let start = (z + row) * stride + x;
        dst.copy_from_slice(&src[start..start + width]);
    }
}

/// Both the general query and the combined chunk query interpolate the same
/// cells. A separate input stride permits borrowing a region of the height grid.
pub(super) fn voronoi<T: From<u8> + Copy>(
    rng: &mut LayerRng,
    region: Area,
    cells: &[i32],
    stride: usize,
    zoomed: &mut [T],
) {
    let Area {
        x: parent_x,
        z: parent_z,
        w: parent_width,
        h: parent_height,
    } = region;
    let stride_out = (parent_width - 1) * 4;
    for lz in 0..(parent_height - 1) {
        let row0 = lz * stride;
        let row1 = (lz + 1) * stride;
        let mut c00 = cells[row0] & 0xFF;
        let mut c01 = cells[row1] & 0xFF;
        let z0 = ((parent_z + lz as i32).wrapping_shl(2)) as i64;
        let z1 = ((parent_z + lz as i32 + 1).wrapping_shl(2)) as i64;

        for lx in 0..(parent_width - 1) {
            let x0 = ((parent_x + lx as i32).wrapping_shl(2)) as i64;
            let x1 = ((parent_x + lx as i32 + 1).wrapping_shl(2)) as i64;

            let c10 = cells[row0 + lx + 1] & 0xFF;
            let c11 = cells[row1 + lx + 1] & 0xFF;

            if uniform(c00, c10, c01, c11) {
                for sz in 0..4 {
                    let start = ((lz << 2) + sz) * stride_out + (lx << 2);
                    zoomed[start..start + 4].fill(T::from(c00 as u8));
                }
                continue;
            }

            let (dx00, dz00) = corner(rng, x0, z0, 0., 0.);
            let (dx10, dz10) = corner(rng, x1, z0, 4., 0.);
            let (dx01, dz01) = corner(rng, x0, z1, 0., 4.);
            let (dx11, dz11) = corner(rng, x1, z1, 4., 4.);

            for sz in 0..4usize {
                let sz_f = sz as f64;
                let mut dst = ((lz << 2) + sz) * stride_out + (lx << 2);
                let zd00 = (sz_f - dz00) * (sz_f - dz00);
                let zd10 = (sz_f - dz10) * (sz_f - dz10);
                let zd01 = (sz_f - dz01) * (sz_f - dz01);
                let zd11 = (sz_f - dz11) * (sz_f - dz11);

                for sx in 0..4usize {
                    let sx_f = sx as f64;
                    let d00 = zd00 + (sx_f - dx00) * (sx_f - dx00);
                    let d10 = zd10 + (sx_f - dx10) * (sx_f - dx10);
                    let d01 = zd01 + (sx_f - dx01) * (sx_f - dx01);
                    let d11 = zd11 + (sx_f - dx11) * (sx_f - dx11);

                    let value = if d00 < d10 && d00 < d01 && d00 < d11 {
                        c00
                    } else if d10 < d00 && d10 < d01 && d10 < d11 {
                        c10
                    } else if d01 < d00 && d01 < d10 && d01 < d11 {
                        c01
                    } else {
                        c11
                    };
                    zoomed[dst] = T::from(value as u8);
                    dst += 1;
                }
            }

            c00 = c10;
            c01 = c11;
        }
    }
}

/// Specialized 16x16 chunk Voronoi pass writing directly to `out` (skipping the 144
/// cropped border pixels and eliminating the 400-byte intermediate buffer and crop copy).
/// `region` must be `6x6` covering `(chunk_x * 4 - 1, chunk_z * 4 - 1)`, with `cells`
/// pointing to cell `(0, 0)` of that 6x6 subgrid at row stride `stride`.
pub(super) fn voronoi_chunk_16x16(
    rng: &mut LayerRng,
    parent_x: i32,
    parent_z: i32,
    cells: &[u8],
    stride: usize,
    out: &mut [u8; 256],
) {
    for lz in 0..5usize {
        let row0 = lz * stride;
        let row1 = (lz + 1) * stride;
        let mut c00 = cells[row0];
        let mut c01 = cells[row1];
        let z0 = ((parent_z + lz as i32).wrapping_shl(2)) as i64;
        let z1 = ((parent_z + lz as i32 + 1).wrapping_shl(2)) as i64;

        let sz_min = if lz == 0 { 2usize } else { 0usize };
        let sz_max = if lz == 4 { 2usize } else { 4usize };
        let base_z = lz * 4;

        for lx in 0..5usize {
            let c10 = cells[row0 + lx + 1];
            let c11 = cells[row1 + lx + 1];

            let sx_min = if lx == 0 { 2usize } else { 0usize };
            let sx_max = if lx == 4 { 2usize } else { 4usize };
            let base_x = lx * 4;

            if (c00 == c10) & (c00 == c01) & (c00 == c11) {
                for sz in sz_min..sz_max {
                    let row_out = (base_z + sz - 2) * 16 + (base_x + sx_min - 2);
                    out[row_out..row_out + (sx_max - sx_min)].fill(c00);
                }
                continue;
            }

            let x0 = ((parent_x + lx as i32).wrapping_shl(2)) as i64;
            let x1 = ((parent_x + lx as i32 + 1).wrapping_shl(2)) as i64;

            let (dx00, dz00) = corner(rng, x0, z0, 0., 0.);
            let (dx10, dz10) = corner(rng, x1, z0, 4., 0.);
            let (dx01, dz01) = corner(rng, x0, z1, 0., 4.);
            let (dx11, dz11) = corner(rng, x1, z1, 4., 4.);

            let mut xd00 = [0.0f64; 4];
            let mut xd10 = [0.0f64; 4];
            let mut xd01 = [0.0f64; 4];
            let mut xd11 = [0.0f64; 4];
            for sx in sx_min..sx_max {
                let sx_f = sx as f64;
                xd00[sx] = (sx_f - dx00) * (sx_f - dx00);
                xd10[sx] = (sx_f - dx10) * (sx_f - dx10);
                xd01[sx] = (sx_f - dx01) * (sx_f - dx01);
                xd11[sx] = (sx_f - dx11) * (sx_f - dx11);
            }

            for sz in sz_min..sz_max {
                let sz_f = sz as f64;
                let zd00 = (sz_f - dz00) * (sz_f - dz00);
                let zd10 = (sz_f - dz10) * (sz_f - dz10);
                let zd01 = (sz_f - dz01) * (sz_f - dz01);
                let zd11 = (sz_f - dz11) * (sz_f - dz11);
                let mut dst = (base_z + sz - 2) * 16 + (base_x + sx_min - 2);

                for sx in sx_min..sx_max {
                    let d00 = zd00 + xd00[sx];
                    let d10 = zd10 + xd10[sx];
                    let d01 = zd01 + xd01[sx];
                    let d11 = zd11 + xd11[sx];

                    out[dst] = if d00 < d10 && d00 < d01 && d00 < d11 {
                        c00
                    } else if d10 < d00 && d10 < d01 && d10 < d11 {
                        c10
                    } else if d01 < d00 && d01 < d10 && d01 < d11 {
                        c01
                    } else {
                        c11
                    };
                    dst += 1;
                }
            }

            c00 = c10;
            c01 = c11;
        }
    }
}

#[inline(always)]
fn corner(rng: &mut LayerRng, x: i64, z: i64, offset_x: f64, offset_z: f64) -> (f64, f64) {
    rng.init_chunk_seed(x, z);
    let dx = (rng.next_int_pow2_mask(1023) as f64 * (1.0 / 1024.0) - 0.5) * 3.6;
    let dz = (rng.next_int_pow2_mask(1023) as f64 * (1.0 / 1024.0) - 0.5) * 3.6;
    (dx + offset_x, dz + offset_z)
}
