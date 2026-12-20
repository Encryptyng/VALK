//! Adaptive Vulkan GPU Hierarchical-Z (Hi-Z) Occlusion Culling for `VkFastRenderer`.
//!
//! Eliminates overdraw & vertex-processing cost of sub-chunks hidden behind open-air geometry
//! (castle walls, mountains, buildings, spawn hubs) that CPU `VisGraph` cannot cull because the
//! sky above is open:
//! - Uses a **2-dispatch Shared-Memory Single-Pass Downsample (SPD)** pyramid (`HIZ_SPD_HI_WGSL`
//!   reduces depth -> mips `0..=4` in workgroup shared memory; 1 barrier; `HIZ_SPD_LO_WGSL` reduces
//!   mip 4 -> mips `5..=10` in a single workgroup), replacing 11 compute dispatches + 12 barriers
//!   with **2 dispatches + 2 barriers** on 100% of Vulkan 1.1+ GPUs (zero vendor extensions!).
//! - On Vulkan 1.2+ GPUs supporting `vkCmdDrawIndexedIndirectCount`, compacts surviving draw
//!   commands via a 64-thread workgroup-local prefix sum (`HIZ_CULL_COMPACT_WGSL`) preserving
//!   front-to-back Early-Z order while eliminating empty zero-instance draws from the hardware
//!   indirect command processor (automatically falling back to in-place `instance_count = 0`
//!   on older Vulkan 1.1 hardware).

use ash::vk;
use bytemuck::{Pod, Zeroable};

use crate::vk_fast::{MAX_FRAMES_IN_FLIGHT, compile_wgsl_module, find_memory_type};

/// Maximum mip levels in the power-of-two Hi-Z pyramid (up to `1024×1024` -> 11 mips `0..=10`).
pub(crate) const MAX_HIZ_MIPS: usize = 11;

/// Maximum per-slab solid/cutout draw ranges compacted in one GPU pass via `DrawIndexedIndirectCount`.
pub(crate) const MAX_HIZ_COMPACT_RANGES: usize = 16;

/// Byte offset inside `stats_buf` for the static 16-byte `SpdParams` uniform written on resize.
const SPD_UBO_OFFSET: u64 = (MAX_FRAMES_IN_FLIGHT * 64) as u64;

/// Per-MDI-command conservative world-space AABB uploaded alongside `DrawIndexedIndirectArgs`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuCullBounds {
    pub bmin: [f32; 3],
    /// `0` = eligible for GPU Hi-Z occlusion test; `1` = always visible (near camera or translucent).
    pub always_visible: u32,
    pub bmax: [f32; 3],
    pub _pad: u32,
}

/// Uniform block for `HIZ_CULL_WGSL` and `HIZ_CULL_COMPACT_WGSL`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct HizCullUniform {
    pub prev_view_proj: [[f32; 4]; 4],
    /// `[hiz_w, hiz_h, mip_count, cmd_count]` (filled at record time when pyramid dimensions are known).
    pub hiz_info: [u32; 4],
    /// `[hiz_valid, prev_has_fp_pass, num_compact_ranges, 0]`
    pub flags: [u32; 4],
    /// `[cmd_start, cmd_count, 0, 0]` for each compacted slab draw range (`0..num_compact_ranges`).
    pub ranges: [[u32; 4]; MAX_HIZ_COMPACT_RANGES],
}

/// Per-frame GPU Hi-Z cull + depth-pyramid build instructions passed into `p_cmd` recording.
#[derive(Clone, Copy)]
pub(crate) struct HizFrameJob {
    pub slot_idx: usize,
    pub enable_cull: bool,
    pub prev_has_fp_pass: bool,
    pub prev_view_proj: [[f32; 4]; 4],
    pub ubo_buf: vk::Buffer,
    pub ubo_off: u64,
    pub ubo_ptr: *mut u8,
    pub bounds_off: u64,
    pub cmds_buf: vk::Buffer,
    pub cmds_off: u64,
    pub cmd_count: u32,
    /// When `compact_num_ranges > 0`, surviving commands in `compact_ranges[..compact_num_ranges]`
    /// are stream-compacted into `dst_cmds_buf` and per-range counts written to `counts_buf` for
    /// `vkCmdDrawIndexedIndirectCount`.
    pub dst_cmds_buf: vk::Buffer,
    pub dst_cmds_off: u64,
    pub counts_buf: vk::Buffer,
    pub counts_off: u64,
    pub counts_ptr: *mut u32,
    pub compact_num_ranges: u32,
    pub compact_copy_cmds: u32,
    pub compact_ranges: [[u32; 4]; MAX_HIZ_COMPACT_RANGES],
}

unsafe impl Send for HizFrameJob {}

/// Pass 1 of Shared-Memory SPD: conservatively reduces `src_depth` (`W × H`) into Hi-Z mips
/// `0, 1, 2, 3, 4` inside one `16×16` workgroup using 4 hardware `textureGather` ops (zero loops,
/// zero integer divides, zero intermediate VRAM reads or barriers!).
const HIZ_SPD_HI_WGSL: &str = r#"
struct SpdParams {
    info0: vec4<u32>, // [hiz_w, hiz_h, mip_count, shift_x]
    info1: vec4<u32>, // [shift_y, src_w, src_h, use_gather]
};

@group(0) @binding(0) var<uniform> params: SpdParams;
@group(0) @binding(1) var src_depth: texture_depth_2d;
@group(0) @binding(2) var dst_mip0: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var dst_mip1: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var dst_mip2: texture_storage_2d<r32float, write>;
@group(0) @binding(5) var dst_mip3: texture_storage_2d<r32float, write>;
@group(0) @binding(6) var dst_mip4: texture_storage_2d<r32float, write>;
@group(0) @binding(7) var depth_samp: sampler;

var<workgroup> sh0: array<f32, 256>;
var<workgroup> sh1: array<f32, 64>;
var<workgroup> sh2: array<f32, 16>;
var<workgroup> sh3: array<f32, 4>;

@compute @workgroup_size(16, 16, 1)
fn cs_main(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wgid: vec3<u32>,
) {
    let w0 = params.info0.x;
    let h0 = params.info0.y;
    let mip_count = params.info0.z;
    let shift_x = params.info0.w;
    let shift_y = params.info1.x;
    let src_w = params.info1.y;
    let src_h = params.info1.z;
    let lx = lid.x;
    let ly = lid.y;
    let wg = wgid.xy;

    // Mip 0: conservative max-depth reduction from full-res `src_depth`.
    var z0 = 0.0;
    if (gid.x < w0 && gid.y < h0) {
        let sx0 = (gid.x * src_w) >> shift_x;
        let sx1 = min(((gid.x + 1u) * src_w + w0 - 1u) >> shift_x, src_w);
        let sy0 = (gid.y * src_h) >> shift_y;
        let sy1 = min(((gid.y + 1u) * src_h + h0 - 1u) >> shift_y, src_h);
        if (params.info1.w != 0u) {
            // 4 hardware GATHER4 ops cover any 2..=4 × 2..=4 footprint with zero loops & zero IDIVs!
            let inv_src = vec2<f32>(1.0 / f32(src_w), 1.0 / f32(src_h));
            let tx0 = f32(sx0) + 1.0;
            let tx1 = f32(max(sx1, sx0 + 2u) - 2u) + 1.0;
            let ty0 = f32(sy0) + 1.0;
            let ty1 = f32(max(sy1, sy0 + 2u) - 2u) + 1.0;
            let g00 = textureGather(src_depth, depth_samp, vec2<f32>(tx0, ty0) * inv_src);
            let g10 = textureGather(src_depth, depth_samp, vec2<f32>(tx1, ty0) * inv_src);
            let g01 = textureGather(src_depth, depth_samp, vec2<f32>(tx0, ty1) * inv_src);
            let g11 = textureGather(src_depth, depth_samp, vec2<f32>(tx1, ty1) * inv_src);
            let fp_thresh = vec4<f32>(0.0495);
            let d00 = select(g00, vec4<f32>(1.0), g00 < fp_thresh);
            let d10 = select(g10, vec4<f32>(1.0), g10 < fp_thresh);
            let d01 = select(g01, vec4<f32>(1.0), g01 < fp_thresh);
            let d11 = select(g11, vec4<f32>(1.0), g11 < fp_thresh);
            let m4 = max(max(d00, d10), max(d01, d11));
            z0 = max(max(m4.x, m4.y), max(m4.z, m4.w));
        } else {
            for (var sy = sy0; sy < sy1; sy = sy + 1u) {
                for (var sx = sx0; sx < sx1; sx = sx + 1u) {
                    let raw_d = textureLoad(src_depth, vec2<i32>(i32(sx), i32(sy)), 0);
                    let d = select(raw_d, 1.0, raw_d < 0.0495);
                    z0 = max(z0, d);
                }
            }
        }
        textureStore(dst_mip0, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(z0, 0.0, 0.0, 1.0));
    }
    sh0[ly * 16u + lx] = z0;
    workgroupBarrier();

    // Mip 1 (`8×8` per workgroup)
    let w1 = max(w0 >> 1u, 1u);
    let h1 = max(h0 >> 1u, 1u);
    if (mip_count > 1u && lx < 8u && ly < 8u) {
        let gx1 = wg.x * 8u + lx;
        let gy1 = wg.y * 8u + ly;
        if (gx1 < w1 && gy1 < h1) {
            let sx0 = lx * 2u;
            let sy0 = ly * 2u;
            let sx1 = select(sx0 + 1u, sx0, (wg.x * 16u + sx0 + 1u) >= w0);
            let sy1 = select(sy0 + 1u, sy0, (wg.y * 16u + sy0 + 1u) >= h0);
            let z1 = max(
                max(sh0[sy0 * 16u + sx0], sh0[sy0 * 16u + sx1]),
                max(sh0[sy1 * 16u + sx0], sh0[sy1 * 16u + sx1]),
            );
            textureStore(dst_mip1, vec2<i32>(i32(gx1), i32(gy1)), vec4<f32>(z1, 0.0, 0.0, 1.0));
            sh1[ly * 8u + lx] = z1;
        }
    }
    workgroupBarrier();

    // Mip 2 (`4×4` per workgroup)
    let w2 = max(w0 >> 2u, 1u);
    let h2 = max(h0 >> 2u, 1u);
    if (mip_count > 2u && lx < 4u && ly < 4u) {
        let gx2 = wg.x * 4u + lx;
        let gy2 = wg.y * 4u + ly;
        if (gx2 < w2 && gy2 < h2) {
            let sx0 = lx * 2u;
            let sy0 = ly * 2u;
            let sx1 = select(sx0 + 1u, sx0, (wg.x * 8u + sx0 + 1u) >= w1);
            let sy1 = select(sy0 + 1u, sy0, (wg.y * 8u + sy0 + 1u) >= h1);
            let z2 = max(
                max(sh1[sy0 * 8u + sx0], sh1[sy0 * 8u + sx1]),
                max(sh1[sy1 * 8u + sx0], sh1[sy1 * 8u + sx1]),
            );
            textureStore(dst_mip2, vec2<i32>(i32(gx2), i32(gy2)), vec4<f32>(z2, 0.0, 0.0, 1.0));
            sh2[ly * 4u + lx] = z2;
        }
    }
    workgroupBarrier();

    // Mip 3 (`2×2` per workgroup)
    let w3 = max(w0 >> 3u, 1u);
    let h3 = max(h0 >> 3u, 1u);
    if (mip_count > 3u && lx < 2u && ly < 2u) {
        let gx3 = wg.x * 2u + lx;
        let gy3 = wg.y * 2u + ly;
        if (gx3 < w3 && gy3 < h3) {
            let sx0 = lx * 2u;
            let sy0 = ly * 2u;
            let sx1 = select(sx0 + 1u, sx0, (wg.x * 4u + sx0 + 1u) >= w2);
            let sy1 = select(sy0 + 1u, sy0, (wg.y * 4u + sy0 + 1u) >= h2);
            let z3 = max(
                max(sh2[sy0 * 4u + sx0], sh2[sy0 * 4u + sx1]),
                max(sh2[sy1 * 4u + sx0], sh2[sy1 * 4u + sx1]),
            );
            textureStore(dst_mip3, vec2<i32>(i32(gx3), i32(gy3)), vec4<f32>(z3, 0.0, 0.0, 1.0));
            sh3[ly * 2u + lx] = z3;
        }
    }
    workgroupBarrier();

    // Mip 4 (`1×1` per workgroup)
    let w4 = max(w0 >> 4u, 1u);
    let h4 = max(h0 >> 4u, 1u);
    if (mip_count > 4u && lx == 0u && ly == 0u && wg.x < w4 && wg.y < h4) {
        let sx1 = select(1u, 0u, (wg.x * 2u + 1u) >= w3);
        let sy1 = select(1u, 0u, (wg.y * 2u + 1u) >= h3);
        let z4 = max(
            max(sh3[0u], sh3[sx1]),
            max(sh3[sy1 * 2u], sh3[sy1 * 2u + sx1]),
        );
        textureStore(dst_mip4, vec2<i32>(i32(wg.x), i32(wg.y)), vec4<f32>(z4, 0.0, 0.0, 1.0));
    }
}
"#;

/// Pass 2 of Shared-Memory SPD: single workgroup (`dispatch(1, 1, 1)`) reduces `src_mip4`
/// (`<= 64×64`) all the way down through mips `5, 6, 7, 8, 9, 10` (`1×1`) in one pass!
const HIZ_SPD_LO_WGSL: &str = r#"
struct SpdParams {
    info0: vec4<u32>, // [hiz_w, hiz_h, mip_count, shift_x]
    info1: vec4<u32>, // [shift_y, src_w, src_h, use_gather]
};

@group(0) @binding(0) var<uniform> params: SpdParams;
@group(0) @binding(1) var src_mip4: texture_2d<f32>;
@group(0) @binding(2) var dst_mip5: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var dst_mip6: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var dst_mip7: texture_storage_2d<r32float, write>;
@group(0) @binding(5) var dst_mip8: texture_storage_2d<r32float, write>;
@group(0) @binding(6) var dst_mip9: texture_storage_2d<r32float, write>;
@group(0) @binding(7) var dst_mip10: texture_storage_2d<r32float, write>;

var<workgroup> sh5: array<f32, 1024>;
var<workgroup> sh6: array<f32, 256>;
var<workgroup> sh7: array<f32, 64>;
var<workgroup> sh8: array<f32, 16>;
var<workgroup> sh9: array<f32, 4>;

@compute @workgroup_size(16, 16, 1)
fn cs_main(@builtin(local_invocation_id) lid: vec3<u32>) {
    let w0 = params.info0.x;
    let h0 = params.info0.y;
    let mip_count = params.info0.z;
    let lx = lid.x;
    let ly = lid.y;

    let w4 = max(w0 >> 4u, 1u);
    let h4 = max(h0 >> 4u, 1u);
    let w5 = max(w0 >> 5u, 1u);
    let h5 = max(h0 >> 5u, 1u);

    // Mip 5 (`<= 32×32`, up to 2×2 output texels per thread)
    for (var oy = 0u; oy < 2u; oy = oy + 1u) {
        let y = ly + oy * 16u;
        if (y < h5) {
            for (var ox = 0u; ox < 2u; ox = ox + 1u) {
                let x = lx + ox * 16u;
                if (x < w5) {
                    let sx0 = i32(x * 2u);
                    let sy0 = i32(y * 2u);
                    let sx1 = min(sx0 + 1, i32(w4) - 1);
                    let sy1 = min(sy0 + 1, i32(h4) - 1);
                    let z00 = textureLoad(src_mip4, vec2<i32>(sx0, sy0), 0).x;
                    let z10 = textureLoad(src_mip4, vec2<i32>(sx1, sy0), 0).x;
                    let z01 = textureLoad(src_mip4, vec2<i32>(sx0, sy1), 0).x;
                    let z11 = textureLoad(src_mip4, vec2<i32>(sx1, sy1), 0).x;
                    let z5 = max(max(z00, z10), max(z01, z11));
                    textureStore(dst_mip5, vec2<i32>(i32(x), i32(y)), vec4<f32>(z5, 0.0, 0.0, 1.0));
                    sh5[y * 32u + x] = z5;
                }
            }
        }
    }
    workgroupBarrier();

    // Mip 6 (`<= 16×16`)
    let w6 = max(w0 >> 6u, 1u);
    let h6 = max(h0 >> 6u, 1u);
    if (mip_count > 6u && lx < w6 && ly < h6) {
        let sx0 = lx * 2u;
        let sy0 = ly * 2u;
        let sx1 = min(sx0 + 1u, w5 - 1u);
        let sy1 = min(sy0 + 1u, h5 - 1u);
        let z6 = max(
            max(sh5[sy0 * 32u + sx0], sh5[sy0 * 32u + sx1]),
            max(sh5[sy1 * 32u + sx0], sh5[sy1 * 32u + sx1]),
        );
        textureStore(dst_mip6, vec2<i32>(i32(lx), i32(ly)), vec4<f32>(z6, 0.0, 0.0, 1.0));
        sh6[ly * 16u + lx] = z6;
    }
    workgroupBarrier();

    // Mip 7 (`<= 8×8`)
    let w7 = max(w0 >> 7u, 1u);
    let h7 = max(h0 >> 7u, 1u);
    if (mip_count > 7u && lx < w7 && ly < h7) {
        let sx0 = lx * 2u;
        let sy0 = ly * 2u;
        let sx1 = min(sx0 + 1u, w6 - 1u);
        let sy1 = min(sy0 + 1u, h6 - 1u);
        let z7 = max(
            max(sh6[sy0 * 16u + sx0], sh6[sy0 * 16u + sx1]),
            max(sh6[sy1 * 16u + sx0], sh6[sy1 * 16u + sx1]),
        );
        textureStore(dst_mip7, vec2<i32>(i32(lx), i32(ly)), vec4<f32>(z7, 0.0, 0.0, 1.0));
        sh7[ly * 8u + lx] = z7;
    }
    workgroupBarrier();

    // Mip 8 (`<= 4×4`)
    let w8 = max(w0 >> 8u, 1u);
    let h8 = max(h0 >> 8u, 1u);
    if (mip_count > 8u && lx < w8 && ly < h8) {
        let sx0 = lx * 2u;
        let sy0 = ly * 2u;
        let sx1 = min(sx0 + 1u, w7 - 1u);
        let sy1 = min(sy0 + 1u, h7 - 1u);
        let z8 = max(
            max(sh7[sy0 * 8u + sx0], sh7[sy0 * 8u + sx1]),
            max(sh7[sy1 * 8u + sx0], sh7[sy1 * 8u + sx1]),
        );
        textureStore(dst_mip8, vec2<i32>(i32(lx), i32(ly)), vec4<f32>(z8, 0.0, 0.0, 1.0));
        sh8[ly * 4u + lx] = z8;
    }
    workgroupBarrier();

    // Mip 9 (`<= 2×2`)
    let w9 = max(w0 >> 9u, 1u);
    let h9 = max(h0 >> 9u, 1u);
    if (mip_count > 9u && lx < w9 && ly < h9) {
        let sx0 = lx * 2u;
        let sy0 = ly * 2u;
        let sx1 = min(sx0 + 1u, w8 - 1u);
        let sy1 = min(sy0 + 1u, h8 - 1u);
        let z9 = max(
            max(sh8[sy0 * 4u + sx0], sh8[sy0 * 4u + sx1]),
            max(sh8[sy1 * 4u + sx0], sh8[sy1 * 4u + sx1]),
        );
        textureStore(dst_mip9, vec2<i32>(i32(lx), i32(ly)), vec4<f32>(z9, 0.0, 0.0, 1.0));
        sh9[ly * 2u + lx] = z9;
    }
    workgroupBarrier();

    // Mip 10 (`1×1`)
    if (mip_count > 10u && lx == 0u && ly == 0u) {
        let sx1 = min(1u, w9 - 1u);
        let sy1 = min(1u, h9 - 1u);
        let z10 = max(
            max(sh9[0u], sh9[sx1]),
            max(sh9[sy1 * 2u], sh9[sy1 * 2u + sx1]),
        );
        textureStore(dst_mip10, vec2<i32>(0, 0), vec4<f32>(z10, 0.0, 0.0, 1.0));
    }
}
"#;

/// In-place Hi-Z culling fallback (zeroes `instance_count` for Vulkan 1.1 hardware without
/// `vkCmdDrawIndexedIndirectCount` or frames with `> MAX_HIZ_COMPACT_RANGES` slab ranges).
const HIZ_CULL_WGSL: &str = r#"
struct HizCullUniform {
    prev_view_proj: mat4x4<f32>,
    hiz_info: vec4<u32>,
    flags: vec4<u32>,
    ranges: array<vec4<u32>, 16>,
};

struct DrawIndexedIndirectCmd {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
};

struct CullBounds {
    bmin: vec3<f32>,
    always_visible: u32,
    bmax: vec3<f32>,
    _pad: u32,
};

@group(0) @binding(0) var<uniform> params: HizCullUniform;
@group(0) @binding(1) var hiz_tex: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> bounds_buf: array<CullBounds>;
@group(0) @binding(3) var<storage, read_write> cmds_buf: array<DrawIndexedIndirectCmd>;
@group(0) @binding(4) var<storage, read_write> cull_stats: array<atomic<u32>, 4>;

fn is_occluded(b: CullBounds) -> bool {
    if (b.always_visible != 0u) {
        return false;
    }
    let pmin = b.bmin - vec3<f32>(1.25);
    let pmax = b.bmax + vec3<f32>(1.25);
    let vp = params.prev_view_proj;

    // Affine 8-corner AABB projection: 1 mat4*vec4 + 3 scalar-vec4 muls + 7 vec4 adds (4x fewer ALU ops!).
    let c0 = vp * vec4<f32>(pmin, 1.0);
    let dx = vp[0] * (pmax.x - pmin.x);
    let dy = vp[1] * (pmax.y - pmin.y);
    let dz = vp[2] * (pmax.z - pmin.z);
    let c1 = c0 + dx;
    let c2 = c0 + dy;
    let c3 = c1 + dy;
    let c4 = c0 + dz;
    let c5 = c1 + dz;
    let c6 = c2 + dz;
    let c7 = c3 + dz;
    let min_w = min(min(min(c0.w, c1.w), min(c2.w, c3.w)), min(min(c4.w, c5.w), min(c6.w, c7.w)));
    if (min_w <= 0.1) {
        return false;
    }
    let p0 = c0.xyz / c0.w;
    let p1 = c1.xyz / c1.w;
    let p2 = c2.xyz / c2.w;
    let p3 = c3.xyz / c3.w;
    let p4 = c4.xyz / c4.w;
    let p5 = c5.xyz / c5.w;
    let p6 = c6.xyz / c6.w;
    let p7 = c7.xyz / c7.w;
    let ndc_min = min(min(min(p0, p1), min(p2, p3)), min(min(p4, p5), min(p6, p7)));
    let ndc_max = max(max(max(p0, p1), max(p2, p3)), max(max(p4, p5), max(p6, p7)));
    let min_u = ndc_min.x * 0.5 + 0.5;
    let max_u = ndc_max.x * 0.5 + 0.5;
    let min_v = 0.5 - ndc_max.y * 0.5;
    let max_v = 0.5 - ndc_min.y * 0.5;
    let min_z = ndc_min.z;

    if (min_u < 0.02 || max_u > 0.98 || min_v < 0.02 || max_v > 0.98 || min_z <= 0.0) {
        return false;
    }

    let hiz_w = params.hiz_info.x;
    let hiz_h = params.hiz_info.y;
    let mip_count = params.hiz_info.z;
    let rect_w = (max_u - min_u) * f32(hiz_w);
    let rect_h = (max_v - min_v) * f32(hiz_h);
    let max_dim = max(rect_w, rect_h);
    let mip_f = clamp(ceil(log2(max(max_dim, 1.0))), 0.0, f32(mip_count - 1u));
    var mip = i32(mip_f);

    var mdim = vec2<i32>(textureDimensions(hiz_tex, mip));
    var x0 = clamp(i32(floor(min_u * f32(mdim.x))), 0, mdim.x - 1);
    var x1 = clamp(i32(floor(max_u * f32(mdim.x))), 0, mdim.x - 1);
    var y0 = clamp(i32(floor(min_v * f32(mdim.y))), 0, mdim.y - 1);
    var y1 = clamp(i32(floor(max_v * f32(mdim.y))), 0, mdim.y - 1);
    if ((x1 - x0) > 1 || (y1 - y0) > 1) {
        mip = min(mip + 1, i32(mip_count - 1u));
        mdim = vec2<i32>(textureDimensions(hiz_tex, mip));
        x0 = clamp(i32(floor(min_u * f32(mdim.x))), 0, mdim.x - 1);
        x1 = clamp(i32(floor(max_u * f32(mdim.x))), 0, mdim.x - 1);
        y0 = clamp(i32(floor(min_v * f32(mdim.y))), 0, mdim.y - 1);
        y1 = clamp(i32(floor(max_v * f32(mdim.y))), 0, mdim.y - 1);
    }

    let z00 = textureLoad(hiz_tex, vec2<i32>(x0, y0), mip).x;
    let z10 = textureLoad(hiz_tex, vec2<i32>(x1, y0), mip).x;
    let z01 = textureLoad(hiz_tex, vec2<i32>(x0, y1), mip).x;
    let z11 = textureLoad(hiz_tex, vec2<i32>(x1, y1), mip).x;
    let max_occluder_z = max(max(z00, z10), max(z01, z11));

    let min_depth = select(0.0, 0.05, params.flags.y != 0u);
    let test_z = min_depth + (1.0 - min_depth) * min_z;
    return (test_z - 0.0001) > max_occluder_z;
}

@compute @workgroup_size(64, 1, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if (idx >= params.hiz_info.w || params.flags.x == 0u) {
        return;
    }
    if (is_occluded(bounds_buf[idx])) {
        cmds_buf[idx].instance_count = 0u;
        atomicAdd(&cull_stats[0], 1u);
        atomicAdd(&cull_stats[1], cmds_buf[idx].index_count / 3u);
    }
}
"#;

/// Stream-compacting Hi-Z occlusion culling for Vulkan 1.2+ `vkCmdDrawIndexedIndirectCount`.
///
/// Dispatched as `(max_range_groups, num_ranges, 1)` where every `64`-thread workgroup belongs
/// exclusively to one slab draw range `wgid.y`, runs a 6-step shared-memory prefix sum (1 atomic
/// per 64 commands!), preserves exact front-to-back Early-Z order within every block, and emits
/// a tightly compacted indirect buffer with ZERO empty draws!
const HIZ_CULL_COMPACT_WGSL: &str = r#"
struct HizCullUniform {
    prev_view_proj: mat4x4<f32>,
    hiz_info: vec4<u32>,
    flags: vec4<u32>,
    ranges: array<vec4<u32>, 16>,
};

struct DrawIndexedIndirectCmd {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
};

struct CullBounds {
    bmin: vec3<f32>,
    always_visible: u32,
    bmax: vec3<f32>,
    _pad: u32,
};

@group(0) @binding(0) var<uniform> params: HizCullUniform;
@group(0) @binding(1) var hiz_tex: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> bounds_buf: array<CullBounds>;
@group(0) @binding(3) var<storage, read> src_cmds: array<DrawIndexedIndirectCmd>;
@group(0) @binding(4) var<storage, read_write> cull_stats: array<atomic<u32>, 4>;
@group(0) @binding(5) var<storage, read_write> dst_cmds: array<DrawIndexedIndirectCmd>;
@group(0) @binding(6) var<storage, read_write> draw_counts: array<atomic<u32>, 16>;

var<workgroup> wg_scan_a: array<u32, 64>;
var<workgroup> wg_scan_b: array<u32, 64>;
var<workgroup> wg_tris_a: array<u32, 64>;
var<workgroup> wg_tris_b: array<u32, 64>;
var<workgroup> wg_base: u32;

fn is_occluded(b: CullBounds) -> bool {
    if (b.always_visible != 0u || params.flags.x == 0u) {
        return false;
    }
    let pmin = b.bmin - vec3<f32>(1.25);
    let pmax = b.bmax + vec3<f32>(1.25);
    let vp = params.prev_view_proj;

    // Affine 8-corner AABB projection: 1 mat4*vec4 + 3 scalar-vec4 muls + 7 vec4 adds (4x fewer ALU ops!).
    let c0 = vp * vec4<f32>(pmin, 1.0);
    let dx = vp[0] * (pmax.x - pmin.x);
    let dy = vp[1] * (pmax.y - pmin.y);
    let dz = vp[2] * (pmax.z - pmin.z);
    let c1 = c0 + dx;
    let c2 = c0 + dy;
    let c3 = c1 + dy;
    let c4 = c0 + dz;
    let c5 = c1 + dz;
    let c6 = c2 + dz;
    let c7 = c3 + dz;
    let min_w = min(min(min(c0.w, c1.w), min(c2.w, c3.w)), min(min(c4.w, c5.w), min(c6.w, c7.w)));
    if (min_w <= 0.1) {
        return false;
    }
    let p0 = c0.xyz / c0.w;
    let p1 = c1.xyz / c1.w;
    let p2 = c2.xyz / c2.w;
    let p3 = c3.xyz / c3.w;
    let p4 = c4.xyz / c4.w;
    let p5 = c5.xyz / c5.w;
    let p6 = c6.xyz / c6.w;
    let p7 = c7.xyz / c7.w;
    let ndc_min = min(min(min(p0, p1), min(p2, p3)), min(min(p4, p5), min(p6, p7)));
    let ndc_max = max(max(max(p0, p1), max(p2, p3)), max(max(p4, p5), max(p6, p7)));
    let min_u = ndc_min.x * 0.5 + 0.5;
    let max_u = ndc_max.x * 0.5 + 0.5;
    let min_v = 0.5 - ndc_max.y * 0.5;
    let max_v = 0.5 - ndc_min.y * 0.5;
    let min_z = ndc_min.z;

    if (min_u < 0.02 || max_u > 0.98 || min_v < 0.02 || max_v > 0.98 || min_z <= 0.0) {
        return false;
    }

    let hiz_w = params.hiz_info.x;
    let hiz_h = params.hiz_info.y;
    let mip_count = params.hiz_info.z;
    let rect_w = (max_u - min_u) * f32(hiz_w);
    let rect_h = (max_v - min_v) * f32(hiz_h);
    let max_dim = max(rect_w, rect_h);
    let mip_f = clamp(ceil(log2(max(max_dim, 1.0))), 0.0, f32(mip_count - 1u));
    var mip = i32(mip_f);

    var mdim = vec2<i32>(textureDimensions(hiz_tex, mip));
    var x0 = clamp(i32(floor(min_u * f32(mdim.x))), 0, mdim.x - 1);
    var x1 = clamp(i32(floor(max_u * f32(mdim.x))), 0, mdim.x - 1);
    var y0 = clamp(i32(floor(min_v * f32(mdim.y))), 0, mdim.y - 1);
    var y1 = clamp(i32(floor(max_v * f32(mdim.y))), 0, mdim.y - 1);
    if ((x1 - x0) > 1 || (y1 - y0) > 1) {
        mip = min(mip + 1, i32(mip_count - 1u));
        mdim = vec2<i32>(textureDimensions(hiz_tex, mip));
        x0 = clamp(i32(floor(min_u * f32(mdim.x))), 0, mdim.x - 1);
        x1 = clamp(i32(floor(max_u * f32(mdim.x))), 0, mdim.x - 1);
        y0 = clamp(i32(floor(min_v * f32(mdim.y))), 0, mdim.y - 1);
        y1 = clamp(i32(floor(max_v * f32(mdim.y))), 0, mdim.y - 1);
    }

    let z00 = textureLoad(hiz_tex, vec2<i32>(x0, y0), mip).x;
    let z10 = textureLoad(hiz_tex, vec2<i32>(x1, y0), mip).x;
    let z01 = textureLoad(hiz_tex, vec2<i32>(x0, y1), mip).x;
    let z11 = textureLoad(hiz_tex, vec2<i32>(x1, y1), mip).x;
    let max_occluder_z = max(max(z00, z10), max(z01, z11));

    let min_depth = select(0.0, 0.05, params.flags.y != 0u);
    let test_z = min_depth + (1.0 - min_depth) * min_z;
    return (test_z - 0.0001) > max_occluder_z;
}

@compute @workgroup_size(64, 1, 1)
fn cs_main(
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wgid: vec3<u32>,
) {
    let range_idx = wgid.y;
    let r_meta = params.ranges[range_idx];
    let r_start = r_meta.x;
    let r_count = r_meta.y;
    let wg_offset = wgid.x * 64u;
    if (wg_offset >= r_count) {
        return;
    }
    let local_idx = wg_offset + lid.x;
    let in_range = local_idx < r_count;
    let idx = r_start + local_idx;

    var keep = 0u;
    var culled_t = 0u;
    if (in_range) {
        if (is_occluded(bounds_buf[idx])) {
            culled_t = src_cmds[idx].index_count / 3u;
        } else {
            keep = 1u;
        }
    }

    wg_scan_a[lid.x] = keep;
    wg_tris_a[lid.x] = culled_t;
    workgroupBarrier();

    // Double-buffered 6-step inclusive scan (6 barriers total instead of 12!).
    wg_scan_b[lid.x] = wg_scan_a[lid.x] + select(0u, wg_scan_a[lid.x - 1u], lid.x >= 1u);
    wg_tris_b[lid.x] = wg_tris_a[lid.x] + select(0u, wg_tris_a[lid.x - 1u], lid.x >= 1u);
    workgroupBarrier();
    wg_scan_a[lid.x] = wg_scan_b[lid.x] + select(0u, wg_scan_b[lid.x - 2u], lid.x >= 2u);
    wg_tris_a[lid.x] = wg_tris_b[lid.x] + select(0u, wg_tris_b[lid.x - 2u], lid.x >= 2u);
    workgroupBarrier();
    wg_scan_b[lid.x] = wg_scan_a[lid.x] + select(0u, wg_scan_a[lid.x - 4u], lid.x >= 4u);
    wg_tris_b[lid.x] = wg_tris_a[lid.x] + select(0u, wg_tris_a[lid.x - 4u], lid.x >= 4u);
    workgroupBarrier();
    wg_scan_a[lid.x] = wg_scan_b[lid.x] + select(0u, wg_scan_b[lid.x - 8u], lid.x >= 8u);
    wg_tris_a[lid.x] = wg_tris_b[lid.x] + select(0u, wg_tris_b[lid.x - 8u], lid.x >= 8u);
    workgroupBarrier();
    wg_scan_b[lid.x] = wg_scan_a[lid.x] + select(0u, wg_scan_a[lid.x - 16u], lid.x >= 16u);
    wg_tris_b[lid.x] = wg_tris_a[lid.x] + select(0u, wg_tris_a[lid.x - 16u], lid.x >= 16u);
    workgroupBarrier();
    wg_scan_a[lid.x] = wg_scan_b[lid.x] + select(0u, wg_scan_b[lid.x - 32u], lid.x >= 32u);
    wg_tris_a[lid.x] = wg_tris_b[lid.x] + select(0u, wg_tris_b[lid.x - 32u], lid.x >= 32u);
    workgroupBarrier();

    if (lid.x == 0u) {
        let total_kept = wg_scan_a[63u];
        if (total_kept > 0u) {
            wg_base = atomicAdd(&draw_counts[range_idx], total_kept);
        } else {
            wg_base = 0u;
        }
        let wg_cmds = min(64u, r_count - wg_offset);
        let culled_cmds = wg_cmds - total_kept;
        if (culled_cmds > 0u) {
            atomicAdd(&cull_stats[0], culled_cmds);
        }
        let total_culled_tris = wg_tris_a[63u];
        if (total_culled_tris > 0u) {
            atomicAdd(&cull_stats[1], total_culled_tris);
        }
    }
    workgroupBarrier();

    if (keep != 0u) {
        let dst_idx = r_start + wg_base + (wg_scan_a[lid.x] - 1u);
        dst_cmds[dst_idx] = src_cmds[idx];
    }
}
"#;

#[inline]
fn prev_pow2(v: u32) -> u32 {
    let v = v.max(1);
    1u32 << (31 - v.leading_zeros())
}

pub(crate) struct HizGpuState {
    device: ash::Device,
    mem_props: vk::PhysicalDeviceMemoryProperties,
    spd_hi_dsl: vk::DescriptorSetLayout,
    spd_lo_dsl: vk::DescriptorSetLayout,
    cull_dsl: vk::DescriptorSetLayout,
    cull_compact_dsl: vk::DescriptorSetLayout,
    spd_hi_pl: vk::PipelineLayout,
    spd_lo_pl: vk::PipelineLayout,
    cull_pl: vk::PipelineLayout,
    cull_compact_pl: vk::PipelineLayout,
    p_spd_hi: vk::Pipeline,
    p_spd_lo: vk::Pipeline,
    p_cull: vk::Pipeline,
    p_cull_compact: vk::Pipeline,
    depth_sampler: vk::Sampler,
    desc_pool: vk::DescriptorPool,
    cull_sets: [vk::DescriptorSet; MAX_FRAMES_IN_FLIGHT],
    cull_compact_sets: [vk::DescriptorSet; MAX_FRAMES_IN_FLIGHT],
    spd_hi_sets: [vk::DescriptorSet; MAX_FRAMES_IN_FLIGHT],
    spd_lo_sets: [vk::DescriptorSet; MAX_FRAMES_IN_FLIGHT],
    // Cached arena buffer / depth view handles per slot -> ZERO per-frame `vkUpdateDescriptorSets`!
    bound_cull_arena: [vk::Buffer; MAX_FRAMES_IN_FLIGHT],
    bound_depth_view: [vk::ImageView; MAX_FRAMES_IN_FLIGHT],
    // Tiny HOST_CACHED buffer: per-slot atomic cull stats (`[culled_cmds, culled_tris, 0, 0]`,
    // 64B/slot) + static 16-byte `SpdParams` UBO at `SPD_UBO_OFFSET`.
    stats_buf: vk::Buffer,
    stats_mem: vk::DeviceMemory,
    stats_mapped: *mut u32,
    // Power-of-two `R32_SFLOAT` Hi-Z pyramid image & views (allocated lazily on first heavy scene)
    src_extent: vk::Extent2D,
    hiz_w: u32,
    hiz_h: u32,
    mip_count: u32,
    hiz_image: vk::Image,
    hiz_mem: vk::DeviceMemory,
    hiz_full_view: vk::ImageView,
    hiz_mip_views: Vec<vk::ImageView>,
    valid: bool,
    image_initialized: bool,
}

impl HizGpuState {
    pub(crate) fn new(
        device: &ash::Device,
        mem_props: vk::PhysicalDeviceMemoryProperties,
    ) -> Result<Self, String> {
        let cs = vk::ShaderStageFlags::COMPUTE;
        let bind = |binding: u32, ty: vk::DescriptorType| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(ty)
                .descriptor_count(1)
                .stage_flags(cs)
        };
        let make_dsl = |bindings: &[vk::DescriptorSetLayoutBinding], label: &str| -> Result<vk::DescriptorSetLayout, String> {
            unsafe {
                device
                    .create_descriptor_set_layout(
                        &vk::DescriptorSetLayoutCreateInfo::default().bindings(bindings),
                        None,
                    )
                    .map_err(|e| format!("{label}: {e:?}"))
            }
        };
        let make_pl = |dsl: vk::DescriptorSetLayout, label: &str| -> Result<vk::PipelineLayout, String> {
            let dsls = [dsl];
            unsafe {
                device
                    .create_pipeline_layout(
                        &vk::PipelineLayoutCreateInfo::default().set_layouts(&dsls),
                        None,
                    )
                    .map_err(|e| format!("{label}: {e:?}"))
            }
        };

        let spd_hi_dsl = make_dsl(
            &[
                bind(0, vk::DescriptorType::UNIFORM_BUFFER),
                bind(1, vk::DescriptorType::SAMPLED_IMAGE),
                bind(2, vk::DescriptorType::STORAGE_IMAGE),
                bind(3, vk::DescriptorType::STORAGE_IMAGE),
                bind(4, vk::DescriptorType::STORAGE_IMAGE),
                bind(5, vk::DescriptorType::STORAGE_IMAGE),
                bind(6, vk::DescriptorType::STORAGE_IMAGE),
                bind(7, vk::DescriptorType::SAMPLER),
            ],
            "hiz spd_hi dsl",
        )?;
        let spd_lo_dsl = make_dsl(
            &[
                bind(0, vk::DescriptorType::UNIFORM_BUFFER),
                bind(1, vk::DescriptorType::SAMPLED_IMAGE),
                bind(2, vk::DescriptorType::STORAGE_IMAGE),
                bind(3, vk::DescriptorType::STORAGE_IMAGE),
                bind(4, vk::DescriptorType::STORAGE_IMAGE),
                bind(5, vk::DescriptorType::STORAGE_IMAGE),
                bind(6, vk::DescriptorType::STORAGE_IMAGE),
                bind(7, vk::DescriptorType::STORAGE_IMAGE),
            ],
            "hiz spd_lo dsl",
        )?;
        let cull_dsl = make_dsl(
            &[
                bind(0, vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC),
                bind(1, vk::DescriptorType::SAMPLED_IMAGE),
                bind(2, vk::DescriptorType::STORAGE_BUFFER_DYNAMIC),
                bind(3, vk::DescriptorType::STORAGE_BUFFER_DYNAMIC),
                bind(4, vk::DescriptorType::STORAGE_BUFFER),
            ],
            "hiz cull dsl",
        )?;
        let cull_compact_dsl = make_dsl(
            &[
                bind(0, vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC),
                bind(1, vk::DescriptorType::SAMPLED_IMAGE),
                bind(2, vk::DescriptorType::STORAGE_BUFFER_DYNAMIC),
                bind(3, vk::DescriptorType::STORAGE_BUFFER_DYNAMIC),
                bind(4, vk::DescriptorType::STORAGE_BUFFER),
                bind(5, vk::DescriptorType::STORAGE_BUFFER_DYNAMIC),
                bind(6, vk::DescriptorType::STORAGE_BUFFER_DYNAMIC),
            ],
            "hiz cull_compact dsl",
        )?;

        let spd_hi_pl = make_pl(spd_hi_dsl, "hiz spd_hi pl")?;
        let spd_lo_pl = make_pl(spd_lo_dsl, "hiz spd_lo pl")?;
        let cull_pl = make_pl(cull_dsl, "hiz cull pl")?;
        let cull_compact_pl = make_pl(cull_compact_dsl, "hiz cull_compact pl")?;

        let mod_spd_hi = compile_wgsl_module(device, HIZ_SPD_HI_WGSL)?;
        let mod_spd_lo = compile_wgsl_module(device, HIZ_SPD_LO_WGSL)?;
        let mod_cull = compile_wgsl_module(device, HIZ_CULL_WGSL)?;
        let mod_cull_compact = compile_wgsl_module(device, HIZ_CULL_COMPACT_WGSL)?;

        let build_compute = |pl: vk::PipelineLayout, module: vk::ShaderModule| -> Result<vk::Pipeline, String> {
            let stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::COMPUTE)
                .module(module)
                .name(c"cs_main");
            let info = vk::ComputePipelineCreateInfo::default()
                .stage(stage)
                .layout(pl);
            unsafe {
                device
                    .create_compute_pipelines(vk::PipelineCache::null(), &[info], None)
                    .map(|v| v[0])
                    .map_err(|(_, e)| format!("create hiz compute pipeline: {e:?}"))
            }
        };
        let p_spd_hi = build_compute(spd_hi_pl, mod_spd_hi)?;
        let p_spd_lo = build_compute(spd_lo_pl, mod_spd_lo)?;
        let p_cull = build_compute(cull_pl, mod_cull)?;
        let p_cull_compact = build_compute(cull_compact_pl, mod_cull_compact)?;

        unsafe {
            device.destroy_shader_module(mod_spd_hi, None);
            device.destroy_shader_module(mod_spd_lo, None);
            device.destroy_shader_module(mod_cull, None);
            device.destroy_shader_module(mod_cull_compact, None);
        }

        let n = MAX_FRAMES_IN_FLIGHT as u32;
        let depth_sampler = unsafe {
            device
                .create_sampler(
                    &vk::SamplerCreateInfo::default()
                        .mag_filter(vk::Filter::NEAREST)
                        .min_filter(vk::Filter::NEAREST)
                        .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                        .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                    None,
                )
                .map_err(|e| format!("hiz depth sampler: {e:?}"))?
        };
        let pool_sizes = [
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(n * 2),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                .descriptor_count(n * 2),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::SAMPLED_IMAGE)
                .descriptor_count(n * 4),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::SAMPLER)
                .descriptor_count(n),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::STORAGE_IMAGE)
                .descriptor_count(n * (5 + 6)),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(n * 2),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                .descriptor_count(n * 6),
        ];
        let desc_pool = unsafe {
            device
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(n * 4)
                        .pool_sizes(&pool_sizes),
                    None,
                )
                .map_err(|e| format!("hiz desc pool: {e:?}"))?
        };

        let alloc_slot_sets = |dsl: vk::DescriptorSetLayout, label: &str| -> Result<[vk::DescriptorSet; MAX_FRAMES_IN_FLIGHT], String> {
            let layouts = [dsl; MAX_FRAMES_IN_FLIGHT];
            let v = unsafe {
                device
                    .allocate_descriptor_sets(
                        &vk::DescriptorSetAllocateInfo::default()
                            .descriptor_pool(desc_pool)
                            .set_layouts(&layouts),
                    )
                    .map_err(|e| format!("{label}: {e:?}"))?
            };
            Ok(std::array::from_fn(|i| v[i]))
        };
        let cull_sets = alloc_slot_sets(cull_dsl, "hiz alloc cull sets")?;
        let cull_compact_sets = alloc_slot_sets(cull_compact_dsl, "hiz alloc compact sets")?;
        let spd_hi_sets = alloc_slot_sets(spd_hi_dsl, "hiz alloc spd_hi sets")?;
        let spd_lo_sets = alloc_slot_sets(spd_lo_dsl, "hiz alloc spd_lo sets")?;

        // Allocate tiny 256-byte HOST_CACHED buffer (3×64B per-slot cull stats + 64B static SPD UBO).
        let stats_size = SPD_UBO_OFFSET + 64;
        let stats_buf = unsafe {
            device
                .create_buffer(
                    &vk::BufferCreateInfo::default()
                        .size(stats_size)
                        .usage(vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::UNIFORM_BUFFER)
                        .sharing_mode(vk::SharingMode::EXCLUSIVE),
                    None,
                )
                .map_err(|e| format!("hiz stats buf: {e:?}"))?
        };
        let stats_req = unsafe { device.get_buffer_memory_requirements(stats_buf) };
        let stats_mem_type = find_memory_type(
            &mem_props,
            stats_req.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE
                | vk::MemoryPropertyFlags::HOST_COHERENT
                | vk::MemoryPropertyFlags::HOST_CACHED,
        )
        .or_else(|| {
            find_memory_type(
                &mem_props,
                stats_req.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )
        })
        .ok_or_else(|| "hiz stats mem type".to_string())?;
        let stats_mem = unsafe {
            device
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(stats_req.size)
                        .memory_type_index(stats_mem_type),
                    None,
                )
                .map_err(|e| format!("hiz stats alloc: {e:?}"))?
        };
        unsafe {
            device
                .bind_buffer_memory(stats_buf, stats_mem, 0)
                .map_err(|e| format!("hiz stats bind: {e:?}"))?;
        }
        let stats_mapped = unsafe {
            device
                .map_memory(stats_mem, 0, stats_size, vk::MemoryMapFlags::empty())
                .map_err(|e| format!("hiz stats map: {e:?}"))? as *mut u32
        };
        unsafe {
            std::ptr::write_bytes(stats_mapped as *mut u8, 0, stats_size as usize);
            let spd_ubo_info = [vk::DescriptorBufferInfo::default()
                .buffer(stats_buf)
                .offset(SPD_UBO_OFFSET)
                .range(32)];
            let samp_info = [vk::DescriptorImageInfo::default().sampler(depth_sampler)];
            for slot in 0..MAX_FRAMES_IN_FLIGHT {
                let sinfo = [vk::DescriptorBufferInfo::default()
                    .buffer(stats_buf)
                    .offset((slot * 64) as u64)
                    .range(16)];
                let ws = [
                    vk::WriteDescriptorSet::default()
                        .dst_set(cull_sets[slot])
                        .dst_binding(4)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .buffer_info(&sinfo),
                    vk::WriteDescriptorSet::default()
                        .dst_set(cull_compact_sets[slot])
                        .dst_binding(4)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .buffer_info(&sinfo),
                    vk::WriteDescriptorSet::default()
                        .dst_set(spd_hi_sets[slot])
                        .dst_binding(0)
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                        .buffer_info(&spd_ubo_info),
                    vk::WriteDescriptorSet::default()
                        .dst_set(spd_hi_sets[slot])
                        .dst_binding(7)
                        .descriptor_type(vk::DescriptorType::SAMPLER)
                        .image_info(&samp_info),
                    vk::WriteDescriptorSet::default()
                        .dst_set(spd_lo_sets[slot])
                        .dst_binding(0)
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                        .buffer_info(&spd_ubo_info),
                ];
                device.update_descriptor_sets(&ws, &[]);
            }
        }

        Ok(Self {
            device: device.clone(),
            mem_props,
            spd_hi_dsl,
            spd_lo_dsl,
            cull_dsl,
            cull_compact_dsl,
            spd_hi_pl,
            spd_lo_pl,
            cull_pl,
            cull_compact_pl,
            p_spd_hi,
            p_spd_lo,
            p_cull,
            p_cull_compact,
            depth_sampler,
            desc_pool,
            cull_sets,
            cull_compact_sets,
            spd_hi_sets,
            spd_lo_sets,
            bound_cull_arena: [vk::Buffer::null(); MAX_FRAMES_IN_FLIGHT],
            bound_depth_view: [vk::ImageView::null(); MAX_FRAMES_IN_FLIGHT],
            stats_buf,
            stats_mem,
            stats_mapped,
            src_extent: vk::Extent2D { width: 0, height: 0 },
            hiz_w: 0,
            hiz_h: 0,
            mip_count: 0,
            hiz_image: vk::Image::null(),
            hiz_mem: vk::DeviceMemory::null(),
            hiz_full_view: vk::ImageView::null(),
            hiz_mip_views: Vec::new(),
            valid: false,
            image_initialized: false,
        })
    }

    pub(crate) fn invalidate(&mut self) {
        self.valid = false;
    }

    /// Reads `(culled_cmds, culled_tris)` written by `HIZ_CULL_*` for a retired frame slot
    /// directly from `HOST_CACHED` system RAM (~2 ns, zero PCIe WC readback stall!).
    #[inline]
    pub(crate) fn read_slot_cull_stats(&self, slot_idx: usize) -> (u32, u32) {
        unsafe {
            let base = self.stats_mapped.add(slot_idx * 16);
            (std::ptr::read_volatile(base), std::ptr::read_volatile(base.add(1)))
        }
    }

    fn destroy_pyramid(&mut self) {
        unsafe {
            for v in self.hiz_mip_views.drain(..) {
                self.device.destroy_image_view(v, None);
            }
            if self.hiz_full_view != vk::ImageView::null() {
                self.device.destroy_image_view(self.hiz_full_view, None);
                self.hiz_full_view = vk::ImageView::null();
            }
            if self.hiz_image != vk::Image::null() {
                self.device.destroy_image(self.hiz_image, None);
                self.hiz_image = vk::Image::null();
            }
            if self.hiz_mem != vk::DeviceMemory::null() {
                self.device.free_memory(self.hiz_mem, None);
                self.hiz_mem = vk::DeviceMemory::null();
            }
        }
        self.src_extent = vk::Extent2D { width: 0, height: 0 };
        self.hiz_w = 0;
        self.hiz_h = 0;
        self.mip_count = 0;
        self.valid = false;
        self.image_initialized = false;
    }

    fn ensure_pyramid(&mut self, queue: vk::Queue, extent: vk::Extent2D) -> Result<(), String> {
        if self.hiz_image != vk::Image::null() && self.src_extent == extent {
            return Ok(());
        }
        if self.hiz_image != vk::Image::null() {
            unsafe {
                let _ = self.device.queue_wait_idle(queue);
            }
            self.destroy_pyramid();
        }
        // Cap pyramid at `1024×1024` (matches 1440p `1024×512` & 4K `1024×1024`) so `mip_count <= 11`
        // and Pass 2 of Shared-Memory SPD always finishes mips `5..=10` in ONE workgroup!
        let hiz_w = prev_pow2((extent.width / 2).max(1)).min(1024);
        let hiz_h = prev_pow2((extent.height / 2).max(1)).min(1024);
        let mip_count = ((hiz_w.max(hiz_h).ilog2() + 1) as usize).min(MAX_HIZ_MIPS) as u32;

        let img_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::R32_SFLOAT)
            .extent(vk::Extent3D {
                width: hiz_w,
                height: hiz_h,
                depth: 1,
            })
            .mip_levels(mip_count)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::STORAGE)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let hiz_image = unsafe {
            self.device
                .create_image(&img_info, None)
                .map_err(|e| format!("create hiz image: {e:?}"))?
        };
        let req = unsafe { self.device.get_image_memory_requirements(hiz_image) };
        let mem_type = find_memory_type(
            &self.mem_props,
            req.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )
        .ok_or_else(|| "no DEVICE_LOCAL memory for hiz pyramid".to_string())?;
        let hiz_mem = unsafe {
            self.device
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(req.size)
                        .memory_type_index(mem_type),
                    None,
                )
                .map_err(|e| format!("alloc hiz mem: {e:?}"))?
        };
        unsafe {
            self.device
                .bind_image_memory(hiz_image, hiz_mem, 0)
                .map_err(|e| format!("bind hiz mem: {e:?}"))?;
        }
        let hiz_full_view = unsafe {
            self.device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(hiz_image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(vk::Format::R32_SFLOAT)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: mip_count,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                    None,
                )
                .map_err(|e| format!("create hiz full view: {e:?}"))?
        };
        let mut hiz_mip_views = Vec::with_capacity(mip_count as usize);
        for m in 0..mip_count {
            let v = unsafe {
                self.device
                    .create_image_view(
                        &vk::ImageViewCreateInfo::default()
                            .image(hiz_image)
                            .view_type(vk::ImageViewType::TYPE_2D)
                            .format(vk::Format::R32_SFLOAT)
                            .subresource_range(vk::ImageSubresourceRange {
                                aspect_mask: vk::ImageAspectFlags::COLOR,
                                base_mip_level: m,
                                level_count: 1,
                                base_array_layer: 0,
                                layer_count: 1,
                            }),
                        None,
                    )
                    .map_err(|e| format!("create hiz mip view {m}: {e:?}"))?
            };
            hiz_mip_views.push(v);
        }

        // Write static `SpdParams` once into `stats_buf` at `SPD_UBO_OFFSET`.
        let shift_x = hiz_w.trailing_zeros();
        let shift_y = hiz_h.trailing_zeros();
        let use_gather = u32::from(
            extent.width >= hiz_w * 2
                && extent.height >= hiz_h * 2
                && extent.width <= hiz_w * 4
                && extent.height <= hiz_h * 4,
        );
        unsafe {
            let ubo_ptr = (self.stats_mapped as *mut u8).add(SPD_UBO_OFFSET as usize) as *mut u32;
            std::ptr::write_volatile(ubo_ptr, hiz_w);
            std::ptr::write_volatile(ubo_ptr.add(1), hiz_h);
            std::ptr::write_volatile(ubo_ptr.add(2), mip_count);
            std::ptr::write_volatile(ubo_ptr.add(3), shift_x);
            std::ptr::write_volatile(ubo_ptr.add(4), shift_y);
            std::ptr::write_volatile(ubo_ptr.add(5), extent.width);
            std::ptr::write_volatile(ubo_ptr.add(6), extent.height);
            std::ptr::write_volatile(ubo_ptr.add(7), use_gather);
        }

        let last_mip = (mip_count as usize) - 1;
        // Pre-bind static pyramid views for all 3 frame slots (`cull`, `cull_compact`, `spd_hi`, `spd_lo`).
        for slot in 0..MAX_FRAMES_IN_FLIGHT {
            let full_info = [vk::DescriptorImageInfo::default()
                .image_view(hiz_full_view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let hi_infos: [vk::DescriptorImageInfo; 5] = std::array::from_fn(|k| {
                vk::DescriptorImageInfo::default()
                    .image_view(hiz_mip_views[k.min(last_mip)])
                    .image_layout(vk::ImageLayout::GENERAL)
            });
            let mut writes: Vec<vk::WriteDescriptorSet<'_>> = Vec::with_capacity(14);
            writes.push(
                vk::WriteDescriptorSet::default()
                    .dst_set(self.cull_sets[slot])
                    .dst_binding(1)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .image_info(&full_info),
            );
            writes.push(
                vk::WriteDescriptorSet::default()
                    .dst_set(self.cull_compact_sets[slot])
                    .dst_binding(1)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .image_info(&full_info),
            );
            for k in 0..5usize {
                writes.push(
                    vk::WriteDescriptorSet::default()
                        .dst_set(self.spd_hi_sets[slot])
                        .dst_binding((2 + k) as u32)
                        .descriptor_type(vk::DescriptorType::STORAGE_IMAGE)
                        .image_info(std::slice::from_ref(&hi_infos[k])),
                );
            }
            let src4_info;
            let lo_infos: [vk::DescriptorImageInfo; 6];
            if mip_count > 5 {
                src4_info = [vk::DescriptorImageInfo::default()
                    .image_view(hiz_mip_views[4])
                    .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
                lo_infos = std::array::from_fn(|k| {
                    vk::DescriptorImageInfo::default()
                        .image_view(hiz_mip_views[(5 + k).min(last_mip)])
                        .image_layout(vk::ImageLayout::GENERAL)
                });
                writes.push(
                    vk::WriteDescriptorSet::default()
                        .dst_set(self.spd_lo_sets[slot])
                        .dst_binding(1)
                        .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                        .image_info(&src4_info),
                );
                for k in 0..6usize {
                    writes.push(
                        vk::WriteDescriptorSet::default()
                            .dst_set(self.spd_lo_sets[slot])
                            .dst_binding((2 + k) as u32)
                            .descriptor_type(vk::DescriptorType::STORAGE_IMAGE)
                            .image_info(std::slice::from_ref(&lo_infos[k])),
                    );
                }
            }
            unsafe {
                self.device.update_descriptor_sets(&writes, &[]);
            }
        }

        self.src_extent = extent;
        self.hiz_w = hiz_w;
        self.hiz_h = hiz_h;
        self.mip_count = mip_count;
        self.hiz_image = hiz_image;
        self.hiz_mem = hiz_mem;
        self.hiz_full_view = hiz_full_view;
        self.hiz_mip_views = hiz_mip_views;
        self.valid = false;
        self.image_initialized = false;
        Ok(())
    }

    /// Record pre-render-pass conservative AABB Hi-Z occlusion culling into `p_cmd`:
    /// - When `job.compact_num_ranges > 0`, stream-compacts surviving commands into `dst_cmds_buf`
    ///   and writes per-range counts into `counts_buf` for `vkCmdDrawIndexedIndirectCount`.
    /// - If a resize/invalidation occurred after secondary cmd recording, transparently copies
    ///   unmodified commands + original counts so zero frames ever drop geometry!
    /// - When `job.compact_num_ranges == 0`, zeroes `instance_count` in-place (Vulkan 1.1 fallback).
    pub(crate) unsafe fn record_cull(
        &mut self,
        cmd: vk::CommandBuffer,
        extent: vk::Extent2D,
        job: &HizFrameJob,
    ) {
        let can_cull = job.enable_cull
            && self.valid
            && self.hiz_image != vk::Image::null()
            && self.src_extent == extent
            && job.cmd_count > 0;

        if !can_cull {
            // If the secondary/primary render pass recorded `cmd_draw_indexed_indirect_count`
            // against `dst_cmds_buf` + `counts_buf`, populate them verbatim with zero draws lost!
            if job.compact_num_ranges > 0 && job.compact_copy_cmds > 0 {
                let copy_bytes = (job.compact_copy_cmds as u64) * 20u64;
                let mut orig_counts = [0u32; MAX_HIZ_COMPACT_RANGES];
                for r in 0..(job.compact_num_ranges as usize) {
                    orig_counts[r] = job.compact_ranges[r][1];
                }
                let region = vk::BufferCopy {
                    src_offset: job.cmds_off,
                    dst_offset: job.dst_cmds_off,
                    size: copy_bytes,
                };
                let mem_barrier = vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::INDIRECT_COMMAND_READ);
                unsafe {
                    self.device
                        .cmd_copy_buffer(cmd, job.cmds_buf, job.dst_cmds_buf, &[region]);
                    self.device.cmd_update_buffer(
                        cmd,
                        job.counts_buf,
                        job.counts_off,
                        bytemuck::cast_slice(&orig_counts[..job.compact_num_ranges as usize]),
                    );
                    self.device.cmd_pipeline_barrier(
                        cmd,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::PipelineStageFlags::DRAW_INDIRECT,
                        vk::DependencyFlags::empty(),
                        &[mem_barrier],
                        &[],
                        &[],
                    );
                }
            }
            return;
        }

        let ubo = HizCullUniform {
            prev_view_proj: job.prev_view_proj,
            hiz_info: [self.hiz_w, self.hiz_h, self.mip_count, job.cmd_count],
            flags: [1, u32::from(job.prev_has_fp_pass), job.compact_num_ranges, 0],
            ranges: job.compact_ranges,
        };
        unsafe {
            let sbase = self.stats_mapped.add(job.slot_idx * 16);
            std::ptr::write_volatile(sbase, 0);
            std::ptr::write_volatile(sbase.add(1), 0);
            std::ptr::copy_nonoverlapping(
                bytemuck::bytes_of(&ubo).as_ptr(),
                job.ubo_ptr,
                std::mem::size_of::<HizCullUniform>(),
            );
        }

        // Re-bind dynamic arena buffer handles ONLY when a slot's ring arena is first seen or
        // resized (~once per session -> 0 `vkUpdateDescriptorSets` calls per steady-state frame!).
        let slot = job.slot_idx;
        if self.bound_cull_arena[slot] != job.ubo_buf {
            let ubo_info = [vk::DescriptorBufferInfo::default()
                .buffer(job.ubo_buf)
                .offset(0)
                .range(std::mem::size_of::<HizCullUniform>() as u64)];
            let whole_info = [vk::DescriptorBufferInfo::default()
                .buffer(job.ubo_buf)
                .offset(0)
                .range(vk::WHOLE_SIZE)];
            let cset = self.cull_sets[slot];
            let kset = self.cull_compact_sets[slot];
            let writes = [
                vk::WriteDescriptorSet::default()
                    .dst_set(cset)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                    .buffer_info(&ubo_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(cset)
                    .dst_binding(2)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                    .buffer_info(&whole_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(cset)
                    .dst_binding(3)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                    .buffer_info(&whole_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(kset)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                    .buffer_info(&ubo_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(kset)
                    .dst_binding(2)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                    .buffer_info(&whole_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(kset)
                    .dst_binding(3)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                    .buffer_info(&whole_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(kset)
                    .dst_binding(5)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                    .buffer_info(&whole_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(kset)
                    .dst_binding(6)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                    .buffer_info(&whole_info),
            ];
            unsafe {
                self.device.update_descriptor_sets(&writes, &[]);
            }
            self.bound_cull_arena[slot] = job.ubo_buf;
        }

        if job.compact_num_ranges > 0 {
            let n_ranges = job.compact_num_ranges as usize;
            let mut max_range_cmds = 0u32;
            unsafe {
                for r in 0..n_ranges {
                    std::ptr::write_volatile(job.counts_ptr.add(r), 0u32);
                    max_range_cmds = max_range_cmds.max(job.compact_ranges[r][1]);
                }
            }
            let set = self.cull_compact_sets[slot];
            let dyn_offs = [
                job.ubo_off as u32,
                job.bounds_off as u32,
                job.cmds_off as u32,
                job.dst_cmds_off as u32,
                job.counts_off as u32,
            ];
            let groups_x = max_range_cmds.div_ceil(64).max(1);
            unsafe {
                self.device.cmd_bind_pipeline(
                    cmd,
                    vk::PipelineBindPoint::COMPUTE,
                    self.p_cull_compact,
                );
                self.device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::COMPUTE,
                    self.cull_compact_pl,
                    0,
                    &[set],
                    &dyn_offs,
                );
                self.device
                    .cmd_dispatch(cmd, groups_x, job.compact_num_ranges, 1);

                let mem_barrier = vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                    .dst_access_mask(vk::AccessFlags::INDIRECT_COMMAND_READ);
                self.device.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::PipelineStageFlags::DRAW_INDIRECT,
                    vk::DependencyFlags::empty(),
                    &[mem_barrier],
                    &[],
                    &[],
                );
            }
            return;
        }

        // In-place fallback path (Vulkan 1.1 or `> MAX_HIZ_COMPACT_RANGES` slab ranges).
        let set = self.cull_sets[slot];
        let dyn_offs = [job.ubo_off as u32, job.bounds_off as u32, job.cmds_off as u32];
        unsafe {
            self.device
                .cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.p_cull);
            self.device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::COMPUTE,
                self.cull_pl,
                0,
                &[set],
                &dyn_offs,
            );
            let groups = job.cmd_count.div_ceil(64);
            self.device.cmd_dispatch(cmd, groups, 1, 1);

            let mem_barrier = vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                .dst_access_mask(vk::AccessFlags::INDIRECT_COMMAND_READ);
            self.device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::DRAW_INDIRECT,
                vk::DependencyFlags::empty(),
                &[mem_barrier],
                &[],
                &[],
            );
        }
    }

    /// Record post-render-pass **2-dispatch Shared-Memory SPD** depth pyramid reduction from the
    /// resolved `D32_SFLOAT` depth attachment into all `mip_count` (`<= 11`) levels of `hiz_image`.
    pub(crate) unsafe fn record_build(
        &mut self,
        cmd: vk::CommandBuffer,
        queue: vk::Queue,
        extent: vk::Extent2D,
        depth_view: vk::ImageView,
        slot_idx: usize,
    ) {
        if self.ensure_pyramid(queue, extent).is_err() {
            return;
        }
        let dev = &self.device;
        let hi_set = self.spd_hi_sets[slot_idx];
        if self.bound_depth_view[slot_idx] != depth_view {
            let depth_info = [vk::DescriptorImageInfo::default()
                .image_view(depth_view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let w_depth = [vk::WriteDescriptorSet::default()
                .dst_set(hi_set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .image_info(&depth_info)];
            unsafe {
                dev.update_descriptor_sets(&w_depth, &[]);
            }
            self.bound_depth_view[slot_idx] = depth_view;
        }
        unsafe {

            // 1. Ensure render-pass depth writes are visible to compute AND prior Hi-Z reads finished
            //    before transitioning all pyramid mips to GENERAL for SPD storage writes.
            let depth_mem_barrier = vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags::SHADER_READ);
            let old_hiz_layout = if self.image_initialized {
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
            } else {
                vk::ImageLayout::UNDEFINED
            };
            let hiz_to_general = vk::ImageMemoryBarrier::default()
                .src_access_mask(if self.image_initialized {
                    vk::AccessFlags::SHADER_READ
                } else {
                    vk::AccessFlags::empty()
                })
                .dst_access_mask(vk::AccessFlags::SHADER_WRITE)
                .old_layout(old_hiz_layout)
                .new_layout(vk::ImageLayout::GENERAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(self.hiz_image)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: self.mip_count,
                    base_array_layer: 0,
                    layer_count: 1,
                });
            dev.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::LATE_FRAGMENT_TESTS
                    | vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[depth_mem_barrier],
                &[],
                &[hiz_to_general],
            );

            // 2. SPD Pass 1: reduce `depth_view` -> mips `0..=4` in ONE dispatch!
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.p_spd_hi);
            dev.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::COMPUTE,
                self.spd_hi_pl,
                0,
                &[hi_set],
                &[],
            );
            dev.cmd_dispatch(cmd, self.hiz_w.div_ceil(16), self.hiz_h.div_ceil(16), 1);

            if self.mip_count > 5 {
                // 3. Single intermediate barrier: transition ONLY mip 4 -> SHADER_READ_ONLY_OPTIMAL.
                let mip4_to_read = vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ)
                    .old_layout(vk::ImageLayout::GENERAL)
                    .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(self.hiz_image)
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        base_mip_level: 4,
                        level_count: 1,
                        base_array_layer: 0,
                        layer_count: 1,
                    });
                dev.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[mip4_to_read],
                );

                // 4. SPD Pass 2: ONE workgroup reduces mip 4 -> mips `5..mip_count` (`1×1`)!
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.p_spd_lo);
                dev.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::COMPUTE,
                    self.spd_lo_pl,
                    0,
                    &[self.spd_lo_sets[slot_idx]],
                    &[],
                );
                dev.cmd_dispatch(cmd, 1, 1, 1);

                // 5. Final single barrier transitioning mips `0..4` AND `5..mip_count` to read-only.
                let final_barriers = [
                    vk::ImageMemoryBarrier::default()
                        .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                        .dst_access_mask(vk::AccessFlags::SHADER_READ)
                        .old_layout(vk::ImageLayout::GENERAL)
                        .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .image(self.hiz_image)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 4,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                    vk::ImageMemoryBarrier::default()
                        .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                        .dst_access_mask(vk::AccessFlags::SHADER_READ)
                        .old_layout(vk::ImageLayout::GENERAL)
                        .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .image(self.hiz_image)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 5,
                            level_count: self.mip_count - 5,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                ];
                dev.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &final_barriers,
                );
            } else {
                // Tiny viewport (`mip_count <= 5`): Pass 1 already produced every mip!
                let all_to_read = vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ)
                    .old_layout(vk::ImageLayout::GENERAL)
                    .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(self.hiz_image)
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        base_mip_level: 0,
                        level_count: self.mip_count,
                        base_array_layer: 0,
                        layer_count: 1,
                    });
                dev.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[all_to_read],
                );
            }
        }
        self.image_initialized = true;
        self.valid = true;
    }
}

unsafe impl Send for HizGpuState {}

impl Drop for HizGpuState {
    fn drop(&mut self) {
        self.destroy_pyramid();
        unsafe {
            if !self.stats_mapped.is_null() {
                self.device.unmap_memory(self.stats_mem);
            }
            self.device.destroy_buffer(self.stats_buf, None);
            self.device.free_memory(self.stats_mem, None);
            self.device.destroy_descriptor_pool(self.desc_pool, None);
            self.device.destroy_sampler(self.depth_sampler, None);
            self.device.destroy_pipeline(self.p_spd_hi, None);
            self.device.destroy_pipeline(self.p_spd_lo, None);
            self.device.destroy_pipeline(self.p_cull, None);
            self.device.destroy_pipeline(self.p_cull_compact, None);
            self.device.destroy_pipeline_layout(self.spd_hi_pl, None);
            self.device.destroy_pipeline_layout(self.spd_lo_pl, None);
            self.device.destroy_pipeline_layout(self.cull_pl, None);
            self.device.destroy_pipeline_layout(self.cull_compact_pl, None);
            self.device.destroy_descriptor_set_layout(self.spd_hi_dsl, None);
            self.device.destroy_descriptor_set_layout(self.spd_lo_dsl, None);
            self.device.destroy_descriptor_set_layout(self.cull_dsl, None);
            self.device
                .destroy_descriptor_set_layout(self.cull_compact_dsl, None);
        }
    }
}
