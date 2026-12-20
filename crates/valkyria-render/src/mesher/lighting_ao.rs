//! L1-resident `18×18×18` section pad cache, VisGraph flood-fill occlusion, and
//! vanilla 1.8.9 4-corner smooth lighting / ambient occlusion helpers.

use valkyria_assets::AtlasTile;
use valkyria_core::Face;
use valkyria_mesher::{
    fluid_mesh::FluidBlockAccess,
    smooth_light::{
        AO_OCCLUDED, AO_OPEN, CornerLight, LightmapTable, SmoothLightSource, is_block_translucent,
    },
    uses_neighbor_brightness,
};
use valkyria_world::{
    BlockProps, BlockShape, block_props, block_shapes::BlockStateLookup, blocks,
};

use super::{ChunkNeighborhood, SectionVisibility};

/// 8 KB L1-resident block-state lookup table packing all hot mesher & smooth-lighting flags
/// into a single `u16` per 1.8.9 block state `0..4096`:
/// - bit 0 (`0x0001`): `is_opaque_full_cube` (`props.opaque && shape == FullCube`)
/// - bit 1 (`0x0002`): `is_ao_occluder` (matches `smooth_light::is_ao_occluder` 1:1)
/// - bit 2 (`0x0004`): `is_block_translucent` (matches `smooth_light::is_block_translucent` 1:1)
/// - bit 3 (`0x0008`): `uses_neighbor_brightness` (matches `uses_neighbor_brightness` 1:1)
/// - bits 4..7 (`(f >> 4) & 0xF`): `light_emission.min(15)`
/// - bit 8 (`0x0100`): `props.opaque` (any shape)
/// - bit 9 (`0x0200`): `is_leaf` (`id in 18 | 161`)
/// - bit 10 (`0x0400`): `is_water` (`id in 8 | 9`)
pub(super) const FLAG_OPAQUE_FULL_CUBE: u16 = 0x0001;
pub(super) const FLAG_AO_OCCLUDER: u16 = 0x0002;
pub(super) const FLAG_TRANSLUCENT: u16 = 0x0004;
pub(super) const FLAG_USE_NEIGHBOR_BRIGHT: u16 = 0x0008;
pub(super) const FLAG_OPAQUE_ANY: u16 = 0x0100;
pub(super) const FLAG_IS_LEAF: u16 = 0x0200;
pub(super) const FLAG_IS_WATER: u16 = 0x0400;

#[inline]
pub(super) fn block_light_flags_lut() -> &'static [u16; 4096] {
    static LUT: std::sync::OnceLock<[u16; 4096]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        let mut table = [0u16; 4096];
        for st in 0..4096u16 {
            let props = block_props(st);
            let id = st >> 4;
            let is_op_cube = props.opaque && props.shape == BlockShape::FullCube;
            let is_ao =
                matches!(id, 18 | 46 | 52 | 79 | 89 | 120 | 161 | 165 | 169) || is_op_cube;
            let is_trans = is_block_translucent(st);
            let use_nb = uses_neighbor_brightness(id);
            let emission = u16::from(props.light_emission.min(15));
            let is_leaf = matches!(id, 18 | 161);
            let is_water = matches!(id, 8 | 9);
            table[st as usize] = u16::from(is_op_cube)
                | (u16::from(is_ao) << 1)
                | (u16::from(is_trans) << 2)
                | (u16::from(use_nb) << 3)
                | (emission << 4)
                | (u16::from(props.opaque) << 8)
                | (u16::from(is_leaf) << 9)
                | (u16::from(is_water) << 10);
        }
        table
    })
}

#[inline]
pub(super) fn default_mesher_lightmap() -> &'static LightmapTable {
    static LM: std::sync::OnceLock<LightmapTable> = std::sync::OnceLock::new();
    LM.get_or_init(|| LightmapTable::new(1.0, 0.7))
}

#[inline(always)]
pub(super) fn block_flags(lut: &[u16; 4096], st: u16) -> u16 {
    if (st as usize) < 4096 {
        lut[st as usize]
    } else {
        0
    }
}

/// Exact IEEE-754 bit-identical lookup table mapping quarter-light integer sums `0..=60`
/// (`bl_0 + bl_1 + bl_2 + bl_3`, each `0..=15`) directly to `((sum as f32) * 0.25) / 15.0`.
pub(super) const LIGHT_QUARTER_TO_UV: [f32; 61] = {
    let mut t = [0.0f32; 61];
    let mut k = 0usize;
    while k < 61 {
        t[k] = ((k as f32) * 0.25) / 15.0;
        k += 1;
    }
    t
};

/// Exact IEEE-754 AO multiplier by open-neighbor count `ao_k in 0..=4` (`0.2..=1.0`).
pub(super) const AO_BY_OPEN_COUNT: [f32; 5] = [
    (AO_OCCLUDED + AO_OCCLUDED + AO_OCCLUDED + AO_OCCLUDED) * 0.25,
    (AO_OPEN + AO_OCCLUDED + AO_OCCLUDED + AO_OCCLUDED) * 0.25,
    (AO_OPEN + AO_OPEN + AO_OCCLUDED + AO_OCCLUDED) * 0.25,
    (AO_OPEN + AO_OPEN + AO_OPEN + AO_OCCLUDED) * 0.25,
    (AO_OPEN + AO_OPEN + AO_OPEN + AO_OPEN) * 0.25,
];

/// Ultra-compact 16-byte smooth-lighting result directly storing the 4 packed 15-bit corners
/// (`bl_60 | (sl_60 << 6) | (ao_k << 12)`) ready for `GpuQuadAtom::pack_smooth` with ZERO
/// `int -> f32 -> /15 -> *60 -> int` round-trips!
#[derive(Debug, Clone, Copy)]
pub(super) struct FastSmoothLighting {
    pub(super) corners_15: [u16; 4],
    pub(super) face_shade: f32,
    pub(super) flip_quad: bool,
    pub(super) is_uniform: bool,
}

impl FastSmoothLighting {
    #[inline(always)]
    pub(super) fn corner_light(c15: u16) -> CornerLight {
        let bl_60 = (c15 & 0x3F) as f32;
        let sl_60 = ((c15 >> 6) & 0x3F) as f32;
        let ao_k = (c15 >> 12) as usize;
        CornerLight {
            ao: AO_BY_OPEN_COUNT[ao_k],
            sky_light: sl_60 * 0.25,
            block_light: bl_60 * 0.25,
        }
    }
}

/// L1-cache-resident `18×18×18` padded block + packed light grid for a single `16×16×16` chunk
/// section (`[-1..=16]^3`, ~17.7 KB total — fits comfortably inside half of L1D cache, reused via
/// thread-local [`ChunkMesherScratch`] with zero per-chunk stack init or heap allocation!).
pub(super) struct SectionPadCache {
    base_x: i32,
    base_y: i32,
    base_z: i32,
    /// Block states indexed as `(py * 18 + pz) * 18 + px` for `px, py, pz in 0..18`.
    pub(super) states: [u16; 5832],
    /// Packed `(sky_light << 4) | (block_light & 0x0F)` at the same index.
    pub(super) light: [u8; 5832],
    /// 18-bit X-row bitmasks of opaque full cubes (`bit px = 1` iff `(px, py, pz)` is an opaque
    /// full cube), enabling branchless 16-block parallel face culling and 64-bit SWAR VisGraph.
    pub(super) opaque_rows: [[u32; 18]; 18],
    /// 16-bit interior X-row bitmasks of non-air blocks (`bit (lx + 1) = 1` iff `state != AIR`).
    pub(super) non_air_rows: [[u32; 16]; 16],
    /// Count of interior (`1..=16`) opaque full-cube blocks in `0..=4096`.
    pub(super) interior_opaque_count: u16,
    /// `true` iff all 6 immediate neighbor shell faces (`1..=16` on the other two axes) are opaque
    /// full cubes.
    pub(super) shell_faces_all_opaque: bool,
}

impl SectionPadCache {
    pub(super) fn new() -> Self {
        Self {
            base_x: 0,
            base_y: 0,
            base_z: 0,
            states: [blocks::AIR; 5832],
            light: [0xF0; 5832],
            opaque_rows: [[0u32; 18]; 18],
            non_air_rows: [[0u32; 16]; 16],
            interior_opaque_count: 0,
            shell_faces_all_opaque: false,
        }
    }

    #[inline]
    pub(super) const fn pad_idx(px: usize, py: usize, pz: usize) -> usize {
        (py * 18 + pz) * 18 + px
    }

    /// Ultra-fast O(1) buried-section probe for solid (`non_air_count == 4096`) underground sections:
    /// checks interior opacity + the 6 direct neighbor `16×16` face planes using `lut` with ZERO
    /// light nibble unpacking, ZERO edge/corner copies, and ZERO `VisGraph` BFS!
    pub(super) fn is_completely_buried_solid(
        nh: &ChunkNeighborhood<'_>,
        sec_idx: usize,
        lut: &[u16; 4096],
    ) -> bool {
        let Some(col) = nh.center_col() else {
            return false;
        };
        let Some(sec) = col.sections[sec_idx].as_ref() else {
            return false;
        };
        if sec.non_air_count < 4096 {
            return false;
        }
        // Bottom/top world boundaries expose y=-1 / y=256 (air) so sec_idx 0 and 15 cannot be buried.
        if sec_idx == 0 || sec_idx == 15 {
            return false;
        }
        let Some(down_sec) = col.sections[sec_idx - 1].as_ref() else {
            return false;
        };
        let Some(up_sec) = col.sections[sec_idx + 1].as_ref() else {
            return false;
        };
        let Some(north_sec) = nh.cols[1].and_then(|c| c.sections[sec_idx].as_ref()) else {
            return false;
        };
        let Some(south_sec) = nh.cols[7].and_then(|c| c.sections[sec_idx].as_ref()) else {
            return false;
        };
        let Some(west_sec) = nh.cols[3].and_then(|c| c.sections[sec_idx].as_ref()) else {
            return false;
        };
        let Some(east_sec) = nh.cols[5].and_then(|c| c.sections[sec_idx].as_ref()) else {
            return false;
        };
        // Check Up face (`up_sec` layer `ly = 0`, 256 blocks) FIRST: surface-adjacent solid
        // sections expose water/air immediately above, rejecting 16× faster than scanning 4,096 interior blocks!
        for row in up_sec.states[0..256].chunks_exact(16) {
            let s0 = row[0];
            let mut diff = 0u16;
            for &st in &row[1..] {
                diff |= st ^ s0;
            }
            if diff == 0 {
                if (block_flags(lut, s0) & FLAG_OPAQUE_FULL_CUBE) == 0 {
                    return false;
                }
            } else {
                for &st in row {
                    if (block_flags(lut, st) & FLAG_OPAQUE_FULL_CUBE) == 0 {
                        return false;
                    }
                }
            }
        }
        // Check interior 4,096 blocks (16-block uniform row check collapses solid stone by 16×!).
        for row in sec.states.chunks_exact(16) {
            let s0 = row[0];
            let mut diff = 0u16;
            for &st in &row[1..] {
                diff |= st ^ s0;
            }
            if diff == 0 {
                if (block_flags(lut, s0) & FLAG_OPAQUE_FULL_CUBE) == 0 {
                    return false;
                }
            } else {
                for &st in row {
                    if (block_flags(lut, st) & FLAG_OPAQUE_FULL_CUBE) == 0 {
                        return false;
                    }
                }
            }
        }
        // Down face: `down_sec` layer `ly = 15` (`3840..4096`)
        for row in down_sec.states[3840..4096].chunks_exact(16) {
            let s0 = row[0];
            let mut diff = 0u16;
            for &st in &row[1..] {
                diff |= st ^ s0;
            }
            if diff == 0 {
                if (block_flags(lut, s0) & FLAG_OPAQUE_FULL_CUBE) == 0 {
                    return false;
                }
            } else {
                for &st in row {
                    if (block_flags(lut, st) & FLAG_OPAQUE_FULL_CUBE) == 0 {
                        return false;
                    }
                }
            }
        }
        // North (`lz = 15`), South (`lz = 0`), West (`lx = 15`), East (`lx = 0`)
        for ly in 0..16usize {
            let y_off = ly << 8;
            let n_row = y_off | (15 << 4);
            for lx in 0..16usize {
                if (block_flags(lut, north_sec.states[n_row | lx]) & FLAG_OPAQUE_FULL_CUBE) == 0
                    || (block_flags(lut, south_sec.states[y_off | lx]) & FLAG_OPAQUE_FULL_CUBE) == 0
                {
                    return false;
                }
            }
            for lz in 0..16usize {
                let z_off = y_off | (lz << 4);
                if (block_flags(lut, west_sec.states[z_off | 15]) & FLAG_OPAQUE_FULL_CUBE) == 0
                    || (block_flags(lut, east_sec.states[z_off]) & FLAG_OPAQUE_FULL_CUBE) == 0
                {
                    return false;
                }
            }
        }
        true
    }

    #[inline(always)]
    fn unpack_light_row(
        dst_light: &mut [u8],
        bl_src: &[u8],
        sl_src: &[u8],
        has_sky: bool,
    ) {
        let bl8 = u64::from_ne_bytes(bl_src[..8].try_into().unwrap());
        if has_sky {
            let sl8 = u64::from_ne_bytes(sl_src[..8].try_into().unwrap());
            if bl8 == 0 && sl8 == u64::MAX {
                dst_light[..16].fill(0xF0);
                return;
            }
            if bl8 == 0 && sl8 == 0 {
                dst_light[..16].fill(0x00);
                return;
            }
            for pair in 0..8usize {
                let bl_b = bl_src[pair];
                let sl_b = sl_src[pair];
                dst_light[pair * 2] = ((sl_b & 0x0F) << 4) | (bl_b & 0x0F);
                dst_light[pair * 2 + 1] = (sl_b & 0xF0) | (bl_b >> 4);
            }
        } else if bl8 == 0 {
            dst_light[..16].fill(0x00);
        } else {
            for pair in 0..8usize {
                let bl_b = bl_src[pair];
                dst_light[pair * 2] = bl_b & 0x0F;
                dst_light[pair * 2 + 1] = bl_b >> 4;
            }
        }
    }

    pub(super) fn populate(
        &mut self,
        nh: &ChunkNeighborhood<'_>,
        base_x: i32,
        base_y: i32,
        base_z: i32,
        lut: &[u16; 4096],
    ) {
        self.base_x = base_x;
        self.base_y = base_y;
        self.base_z = base_z;
        self.interior_opaque_count = 0;
        self.shell_faces_all_opaque = true;
        self.opaque_rows = [[0u32; 18]; 18];
        self.non_air_rows = [[0u32; 16]; 16];

        let sec_idx = (base_y >> 4) as usize;
        let center_col = nh.center_col();
        if let Some(col) = center_col
            && let Some(sec) = col.sections[sec_idx].as_ref()
        {
            let has_sky = col.has_sky;
            let mut op_count = 0u16;
            for ly in 0..16usize {
                let py_off = (ly + 1) * 324;
                let sy_off = ly << 8;
                for lz in 0..16usize {
                    let pz_off = py_off + (lz + 1) * 18 + 1;
                    let sz_off = sy_off | (lz << 4);
                    let src_st = &sec.states[sz_off..sz_off + 16];
                    let byte0 = sz_off >> 1;
                    Self::unpack_light_row(
                        &mut self.light[pz_off..pz_off + 16],
                        &sec.block_light[byte0..byte0 + 8],
                        &sec.sky_light[byte0..byte0 + 8],
                        has_sky,
                    );
                    let s0 = src_st[0];
                    let mut diff = 0u16;
                    for &st in &src_st[1..] {
                        diff |= st ^ s0;
                    }
                    if diff == 0 {
                        self.states[pz_off..pz_off + 16].fill(s0);
                        if s0 != blocks::AIR {
                            self.non_air_rows[ly][lz] = 0x0001_FFFE;
                            if (block_flags(lut, s0) & FLAG_OPAQUE_FULL_CUBE) != 0 {
                                self.opaque_rows[ly + 1][lz + 1] = 0x0001_FFFE;
                                op_count += 16;
                            }
                        }
                        continue;
                    }
                    self.states[pz_off..pz_off + 16].copy_from_slice(src_st);
                    let mut op_row = 0u32;
                    let mut na_row = 0u32;
                    for lx in 0..16usize {
                        let st = src_st[lx];
                        let op = (block_flags(lut, st) & FLAG_OPAQUE_FULL_CUBE) as u32;
                        op_row |= op << (lx + 1);
                        na_row |= u32::from(st != blocks::AIR) << (lx + 1);
                        op_count += op as u16;
                    }
                    self.opaque_rows[ly + 1][lz + 1] = op_row;
                    self.non_air_rows[ly][lz] = na_row;
                }
            }
            self.interior_opaque_count = op_count;
        }

        let mut shell_faces_all_opaque = true;

        // Helper to copy one (lx, ly, lz) cell directly from a known ChunkSection.
        #[inline]
        fn read_sec_cell(
            sec: &valkyria_world::ChunkSection,
            has_sky: bool,
            s_idx: usize,
            lut: &[u16; 4096],
        ) -> (u16, u8, u8) {
            let st = sec.states[s_idx];
            let byte_i = s_idx >> 1;
            let shift = (s_idx & 1) << 2;
            let bl = (sec.block_light[byte_i] >> shift) & 0x0F;
            let sl = if has_sky {
                (sec.sky_light[byte_i] >> shift) & 0x0F
            } else {
                0
            };
            let op = (block_flags(lut, st) & FLAG_OPAQUE_FULL_CUBE) as u8;
            (st, (sl << 4) | bl, op)
        }

        // 1. Direct face-slice copy for Down (`py = 0`) and Up (`py = 17`), `px, pz in 1..17`.
        // Down (`py = 0`, `wy = base_y - 1`)
        if sec_idx > 0
            && let Some(col) = center_col
        {
            if let Some(nsec) = col.sections[sec_idx - 1].as_ref() {
                let has_sky = col.has_sky;
                for lz in 0..16usize {
                    let pz_off = (lz + 1) * 18 + 1;
                    let sz_off = (15 << 8) | (lz << 4);
                    let src_st = &nsec.states[sz_off..sz_off + 16];
                    let byte0 = sz_off >> 1;
                    Self::unpack_light_row(
                        &mut self.light[pz_off..pz_off + 16],
                        &nsec.block_light[byte0..byte0 + 8],
                        &nsec.sky_light[byte0..byte0 + 8],
                        has_sky,
                    );
                    self.states[pz_off..pz_off + 16].copy_from_slice(src_st);
                    let s0 = src_st[0];
                    let mut diff = 0u16;
                    for &st in &src_st[1..] {
                        diff |= st ^ s0;
                    }
                    let op_row = if diff == 0 {
                        if (block_flags(lut, s0) & FLAG_OPAQUE_FULL_CUBE) != 0 {
                            0x0001_FFFE
                        } else {
                            0
                        }
                    } else {
                        let mut r = 0u32;
                        for lx in 0..16usize {
                            let op = (block_flags(lut, src_st[lx]) & FLAG_OPAQUE_FULL_CUBE) as u32;
                            r |= op << (lx + 1);
                        }
                        r
                    };
                    if op_row != 0x0001_FFFE {
                        shell_faces_all_opaque = false;
                    }
                    self.opaque_rows[0][lz + 1] = op_row;
                }
            } else {
                shell_faces_all_opaque = false;
                let wy = (base_y - 1) as usize;
                for lz in 0..16usize {
                    let pz_off = (lz + 1) * 18 + 1;
                    self.states[pz_off..pz_off + 16].fill(blocks::AIR);
                    for lx in 0..16usize {
                        self.light[pz_off + lx] = col.get_sky_light(lx, wy, lz) << 4;
                    }
                }
            }
        } else {
            shell_faces_all_opaque = false;
            let fill_light = if base_y == 0 { 0x00u8 } else { 0xF0u8 };
            for lz in 0..16usize {
                let pz_off = (lz + 1) * 18 + 1;
                self.states[pz_off..pz_off + 16].fill(blocks::AIR);
                self.light[pz_off..pz_off + 16].fill(fill_light);
            }
        }

        // Up (`py = 17`, `wy = base_y + 16`)
        if sec_idx < 15
            && let Some(col) = center_col
        {
            if let Some(nsec) = col.sections[sec_idx + 1].as_ref() {
                let has_sky = col.has_sky;
                for lz in 0..16usize {
                    let pz_off = 17 * 324 + (lz + 1) * 18 + 1;
                    let sz_off = lz << 4;
                    let src_st = &nsec.states[sz_off..sz_off + 16];
                    let byte0 = sz_off >> 1;
                    Self::unpack_light_row(
                        &mut self.light[pz_off..pz_off + 16],
                        &nsec.block_light[byte0..byte0 + 8],
                        &nsec.sky_light[byte0..byte0 + 8],
                        has_sky,
                    );
                    self.states[pz_off..pz_off + 16].copy_from_slice(src_st);
                    let s0 = src_st[0];
                    let mut diff = 0u16;
                    for &st in &src_st[1..] {
                        diff |= st ^ s0;
                    }
                    let op_row = if diff == 0 {
                        if (block_flags(lut, s0) & FLAG_OPAQUE_FULL_CUBE) != 0 {
                            0x0001_FFFE
                        } else {
                            0
                        }
                    } else {
                        let mut r = 0u32;
                        for lx in 0..16usize {
                            let op = (block_flags(lut, src_st[lx]) & FLAG_OPAQUE_FULL_CUBE) as u32;
                            r |= op << (lx + 1);
                        }
                        r
                    };
                    if op_row != 0x0001_FFFE {
                        shell_faces_all_opaque = false;
                    }
                    self.opaque_rows[17][lz + 1] = op_row;
                }
            } else {
                shell_faces_all_opaque = false;
                let wy = (base_y + 16) as usize;
                for lz in 0..16usize {
                    let pz_off = 17 * 324 + (lz + 1) * 18 + 1;
                    self.states[pz_off..pz_off + 16].fill(blocks::AIR);
                    for lx in 0..16usize {
                        self.light[pz_off + lx] = col.get_sky_light(lx, wy, lz) << 4;
                    }
                }
            }
        } else {
            shell_faces_all_opaque = false;
            for lz in 0..16usize {
                let pz_off = 17 * 324 + (lz + 1) * 18 + 1;
                self.states[pz_off..pz_off + 16].fill(blocks::AIR);
                self.light[pz_off..pz_off + 16].fill(0xF0);
            }
        }

        // 2. Direct face-slice copy for North (`pz = 0`, `nh.cols[1]`) and South (`pz = 17`, `nh.cols[7]`).
        for (pz_dest, col_idx, lz_src) in [(0usize, 1usize, 15usize), (17usize, 7usize, 0usize)] {
            if let Some(ncol) = nh.cols[col_idx] {
                if let Some(nsec) = ncol.sections[sec_idx].as_ref() {
                    let has_sky = ncol.has_sky;
                    for ly in 0..16usize {
                        let p_row = (ly + 1) * 324 + pz_dest * 18 + 1;
                        let s_row = (ly << 8) | (lz_src << 4);
                        let src_st = &nsec.states[s_row..s_row + 16];
                        let byte0 = s_row >> 1;
                        Self::unpack_light_row(
                            &mut self.light[p_row..p_row + 16],
                            &nsec.block_light[byte0..byte0 + 8],
                            &nsec.sky_light[byte0..byte0 + 8],
                            has_sky,
                        );
                        self.states[p_row..p_row + 16].copy_from_slice(src_st);
                        let s0 = src_st[0];
                        let mut diff = 0u16;
                        for &st in &src_st[1..] {
                            diff |= st ^ s0;
                        }
                        let op_row = if diff == 0 {
                            if (block_flags(lut, s0) & FLAG_OPAQUE_FULL_CUBE) != 0 {
                                0x0001_FFFE
                            } else {
                                0
                            }
                        } else {
                            let mut r = 0u32;
                            for lx in 0..16usize {
                                let op =
                                    (block_flags(lut, src_st[lx]) & FLAG_OPAQUE_FULL_CUBE) as u32;
                                r |= op << (lx + 1);
                            }
                            r
                        };
                        if op_row != 0x0001_FFFE {
                            shell_faces_all_opaque = false;
                        }
                        self.opaque_rows[ly + 1][pz_dest] = op_row;
                    }
                } else {
                    shell_faces_all_opaque = false;
                    let wy = base_y as usize;
                    for lx in 0..16usize {
                        let packed_l = ncol.get_sky_light(lx, wy, lz_src) << 4;
                        for ly in 0..16usize {
                            let p_idx = (ly + 1) * 324 + pz_dest * 18 + lx + 1;
                            self.states[p_idx] = blocks::AIR;
                            self.light[p_idx] = packed_l;
                        }
                    }
                }
            } else {
                shell_faces_all_opaque = false;
                for ly in 0..16usize {
                    let p_row = (ly + 1) * 324 + pz_dest * 18 + 1;
                    self.states[p_row..p_row + 16].fill(blocks::AIR);
                    self.light[p_row..p_row + 16].fill(0xF0);
                }
            }
        }

        // 3. Direct face-slice copy for West (`px = 0`, `nh.cols[3]`) and East (`px = 17`, `nh.cols[5]`).
        for (px_dest, col_idx, lx_src) in [(0usize, 3usize, 15usize), (17usize, 5usize, 0usize)] {
            if let Some(ncol) = nh.cols[col_idx] {
                if let Some(nsec) = ncol.sections[sec_idx].as_ref() {
                    let has_sky = ncol.has_sky;
                    for ly in 0..16usize {
                        let py_off = (ly + 1) * 324 + px_dest;
                        let sy_off = (ly << 8) | lx_src;
                        for lz in 0..16usize {
                            let p_idx = py_off + (lz + 1) * 18;
                            let s_idx = sy_off | (lz << 4);
                            let (st, l, op) = read_sec_cell(nsec, has_sky, s_idx, lut);
                            self.states[p_idx] = st;
                            self.light[p_idx] = l;
                            if op != 0 {
                                self.opaque_rows[ly + 1][lz + 1] |= 1u32 << px_dest;
                            } else {
                                shell_faces_all_opaque = false;
                            }
                        }
                    }
                } else {
                    shell_faces_all_opaque = false;
                    let wy = base_y as usize;
                    for lz in 0..16usize {
                        let packed_l = ncol.get_sky_light(lx_src, wy, lz) << 4;
                        for ly in 0..16usize {
                            let p_idx = (ly + 1) * 324 + (lz + 1) * 18 + px_dest;
                            self.states[p_idx] = blocks::AIR;
                            self.light[p_idx] = packed_l;
                        }
                    }
                }
            } else {
                shell_faces_all_opaque = false;
                for ly in 0..16usize {
                    let py_off = (ly + 1) * 324 + px_dest;
                    for lz in 0..16usize {
                        let p_idx = py_off + (lz + 1) * 18;
                        self.states[p_idx] = blocks::AIR;
                        self.light[p_idx] = 0xF0;
                    }
                }
            }
        }

        // 4. Direct section-slice copy for all 12 edges (192 cells) + 8 corners!
        //    Eliminates ~384 world-coordinate `nh.get_block`/`nh.get_light` lookups per section.
        // 4a. 4 vertical corner columns (`py in 1..17`, `sec_idx`, 64 cells)
        for (px, pz, col_idx, lx_src, lz_src) in [
            (0usize, 0usize, 0usize, 15usize, 15usize),
            (17, 0, 2, 0, 15),
            (0, 17, 6, 15, 0),
            (17, 17, 8, 0, 0),
        ] {
            let xz_off = pz * 18 + px;
            if let Some(ncol) = nh.cols[col_idx] {
                if let Some(nsec) = ncol.sections[sec_idx].as_ref() {
                    let has_sky = ncol.has_sky;
                    let xz_src = (lz_src << 4) | lx_src;
                    let shift = (lx_src & 1) << 2;
                    for ly in 0..16usize {
                        let p_idx = (ly + 1) * 324 + xz_off;
                        let s_idx = (ly << 8) | xz_src;
                        self.states[p_idx] = nsec.states[s_idx];
                        let byte_i = s_idx >> 1;
                        let bl = (nsec.block_light[byte_i] >> shift) & 0x0F;
                        let sl = if has_sky {
                            (nsec.sky_light[byte_i] >> shift) & 0x0F
                        } else {
                            0
                        };
                        self.light[p_idx] = (sl << 4) | bl;
                    }
                } else {
                    let packed_l = ncol.get_sky_light(lx_src, base_y as usize, lz_src) << 4;
                    for ly in 0..16usize {
                        let p_idx = (ly + 1) * 324 + xz_off;
                        self.states[p_idx] = blocks::AIR;
                        self.light[p_idx] = packed_l;
                    }
                }
            } else {
                for ly in 0..16usize {
                    let p_idx = (ly + 1) * 324 + xz_off;
                    self.states[p_idx] = blocks::AIR;
                    self.light[p_idx] = 0xF0;
                }
            }
        }

        // 4b. 8 horizontal perimeter edges (`py in {0, 17}`, 128 cells)
        for (py, adj_sec_opt, ly_src, wy_edge) in [
            (0usize, sec_idx.checked_sub(1), 15usize, base_y - 1),
            (
                17usize,
                if sec_idx < 15 { Some(sec_idx + 1) } else { None },
                0usize,
                base_y + 16,
            ),
        ] {
            let py_base = py * 324;
            let oob_light = if wy_edge < 0 { 0x00u8 } else { 0xF0u8 };
            // North (`pz = 0`, `cols[1]`, `lz = 15`) & South (`pz = 17`, `cols[7]`, `lz = 0`) X-edges
            for (pz, col_idx, lz_src) in [(0usize, 1usize, 15usize), (17usize, 7usize, 0usize)] {
                let p_row = py_base + pz * 18 + 1;
                if let Some(adj_sec) = adj_sec_opt
                    && let Some(ncol) = nh.cols[col_idx]
                {
                    if let Some(nsec) = ncol.sections[adj_sec].as_ref() {
                        let s_row = (ly_src << 8) | (lz_src << 4);
                        self.states[p_row..p_row + 16]
                            .copy_from_slice(&nsec.states[s_row..s_row + 16]);
                        let byte0 = s_row >> 1;
                        Self::unpack_light_row(
                            &mut self.light[p_row..p_row + 16],
                            &nsec.block_light[byte0..byte0 + 8],
                            &nsec.sky_light[byte0..byte0 + 8],
                            ncol.has_sky,
                        );
                    } else {
                        self.states[p_row..p_row + 16].fill(blocks::AIR);
                        for lx in 0..16usize {
                            self.light[p_row + lx] =
                                ncol.get_sky_light(lx, wy_edge as usize, lz_src) << 4;
                        }
                    }
                } else {
                    self.states[p_row..p_row + 16].fill(blocks::AIR);
                    self.light[p_row..p_row + 16].fill(oob_light);
                }
            }
            // West (`px = 0`, `cols[3]`, `lx = 15`) & East (`px = 17`, `cols[5]`, `lx = 0`) Z-edges
            for (px, col_idx, lx_src) in [(0usize, 3usize, 15usize), (17usize, 5usize, 0usize)] {
                if let Some(adj_sec) = adj_sec_opt
                    && let Some(ncol) = nh.cols[col_idx]
                {
                    if let Some(nsec) = ncol.sections[adj_sec].as_ref() {
                        let has_sky = ncol.has_sky;
                        let shift = (lx_src & 1) << 2;
                        let base_s = (ly_src << 8) | lx_src;
                        for lz in 0..16usize {
                            let p_idx = py_base + (lz + 1) * 18 + px;
                            let s_idx = base_s | (lz << 4);
                            self.states[p_idx] = nsec.states[s_idx];
                            let byte_i = s_idx >> 1;
                            let bl = (nsec.block_light[byte_i] >> shift) & 0x0F;
                            let sl = if has_sky {
                                (nsec.sky_light[byte_i] >> shift) & 0x0F
                            } else {
                                0
                            };
                            self.light[p_idx] = (sl << 4) | bl;
                        }
                    } else {
                        for lz in 0..16usize {
                            let p_idx = py_base + (lz + 1) * 18 + px;
                            self.states[p_idx] = blocks::AIR;
                            self.light[p_idx] =
                                ncol.get_sky_light(lx_src, wy_edge as usize, lz) << 4;
                        }
                    }
                } else {
                    for lz in 0..16usize {
                        let p_idx = py_base + (lz + 1) * 18 + px;
                        self.states[p_idx] = blocks::AIR;
                        self.light[p_idx] = oob_light;
                    }
                }
            }
        }

        // 4c. Only the 8 diagonal corners (`px, py, pz in {0, 17}`)
        for py in [0usize, 17] {
            let wy = base_y + py as i32 - 1;
            for pz in [0usize, 17] {
                let wz = base_z + pz as i32 - 1;
                for px in [0usize, 17] {
                    let wx = base_x + px as i32 - 1;
                    let p_idx = Self::pad_idx(px, py, pz);
                    self.states[p_idx] = nh.get_block(wx, wy, wz);
                    let (bl, sl) = nh.get_light(wx, wy, wz);
                    self.light[p_idx] = ((sl & 0x0F) << 4) | (bl & 0x0F);
                }
            }
        }

        self.shell_faces_all_opaque = shell_faces_all_opaque;
    }

    /// Exact vanilla 1.8.9 `VisGraph.computeVisibility()` over this `16×16×16` section via
    /// 64-bit SWAR bit-parallel 3D flood-fill on `[u64; 64]` (each `u64` packs 4 Z-rows × 16 X-voxels
    /// directly from `self.opaque_rows`). Seeds top-down (`ly = 15` first) and early-exits as soon
    /// as `vis` reaches the mathematical supremum `max_vis` of all open boundary faces!
    pub(super) fn compute_visibility(&self) -> SectionVisibility {
        // Exact vanilla proof (`VisGraph.java:108`): fewer than 256 opaque cubes cannot seal
        // any face from another face (`16×16 = 256` minimum cross-section).
        if self.interior_opaque_count < 256 {
            return SectionVisibility::ALL;
        }
        if self.interior_opaque_count >= 4096 {
            return SectionVisibility::NONE;
        }

        const NOT_X0: u64 = 0xFFFE_FFFE_FFFE_FFFE;
        const NOT_X15: u64 = 0x7FFF_7FFF_7FFF_7FFF;
        const MASK_WEST: u64 = 0x0001_0001_0001_0001;
        const MASK_EAST: u64 = 0x8000_8000_8000_8000;
        const MASK_NORTH: u64 = 0x0000_0000_0000_FFFF;
        const MASK_SOUTH: u64 = 0xFFFF_0000_0000_0000;

        #[inline(always)]
        fn expand_intra_word(mut w: u64, o: u64) -> u64 {
            if w != o {
                loop {
                    let nxt = (w
                        | ((w << 1) & NOT_X0)
                        | ((w >> 1) & NOT_X15)
                        | (w << 16)
                        | (w >> 16))
                        & o;
                    if nxt == w {
                        break;
                    }
                    w = nxt;
                }
            }
            w
        }

        // Pack 4,096 open-voxel bits directly from `self.opaque_rows` in 64 word-packs.
        let mut open = [0u64; 64];
        let mut boundary_open = [0u64; 64];
        let mut north_any = 0u64;
        let mut south_any = 0u64;
        let mut west_any = 0u64;
        let mut east_any = 0u64;

        for ly in 0..16usize {
            let rows = &self.opaque_rows[ly + 1];
            let base = ly << 2;
            let on_y_cap = ly == 0 || ly == 15;
            for q in 0..4usize {
                let r0 = ((rows[q * 4 + 1] >> 1) & 0xFFFF) as u64;
                let r1 = ((rows[q * 4 + 2] >> 1) & 0xFFFF) as u64;
                let r2 = ((rows[q * 4 + 3] >> 1) & 0xFFFF) as u64;
                let r3 = ((rows[q * 4 + 4] >> 1) & 0xFFFF) as u64;
                let o = !(r0 | (r1 << 16) | (r2 << 32) | (r3 << 48));
                open[base | q] = o;
                let bmask = if on_y_cap {
                    u64::MAX
                } else {
                    MASK_WEST
                        | MASK_EAST
                        | if q == 0 { MASK_NORTH } else { 0 }
                        | if q == 3 { MASK_SOUTH } else { 0 }
                };
                boundary_open[base | q] = o & bmask;
                if q == 0 {
                    north_any |= o;
                } else if q == 3 {
                    south_any |= o;
                }
                west_any |= o;
                east_any |= o;
            }
        }

        let mut possible_faces = 0u8;
        if (open[0] | open[1] | open[2] | open[3]) != 0 {
            possible_faces |= 1 << 0;
        }
        if (open[60] | open[61] | open[62] | open[63]) != 0 {
            possible_faces |= 1 << 1;
        }
        if (north_any & MASK_NORTH) != 0 {
            possible_faces |= 1 << 2;
        }
        if (south_any & MASK_SOUTH) != 0 {
            possible_faces |= 1 << 3;
        }
        if (west_any & MASK_WEST) != 0 {
            possible_faces |= 1 << 4;
        }
        if (east_any & MASK_EAST) != 0 {
            possible_faces |= 1 << 5;
        }
        if possible_faces == 0 {
            return SectionVisibility::NONE;
        }
        let mut max_vis = SectionVisibility::NONE;
        max_vis.set_many_visible(possible_faces);

        let mut vis = SectionVisibility::NONE;
        // Seed top-down (`ly = 15` first) so open-sky components hit `max_vis` on iteration 0!
        for seed_i in (0..64usize).rev() {
            while boundary_open[seed_i] != 0 {
                let bword = boundary_open[seed_i];
                let seed_bit = bword & bword.wrapping_neg();
                let mut flood = [0u64; 64];
                flood[seed_i] = expand_intra_word(seed_bit, open[seed_i]);
                let mut min_y = seed_i >> 2;
                let mut max_y = min_y;

                loop {
                    let mut changed = false;
                    // Forward Gauss-Seidel sweep (+Y, +Z)
                    let mut ly = min_y.saturating_sub(1);
                    while ly < 16 && ly <= max_y + 1 {
                        let base = ly << 2;
                        for q in 0..4usize {
                            let i = base | q;
                            let o = open[i];
                            if o == 0 {
                                continue;
                            }
                            let prev = flood[i];
                            if prev == o {
                                continue;
                            }
                            let mut w = prev;
                            if ly > 0 {
                                w |= flood[i - 4];
                            }
                            if ly < 15 {
                                w |= flood[i + 4];
                            }
                            if q > 0 {
                                w |= flood[i - 1] >> 48;
                            }
                            if q < 3 {
                                w |= flood[i + 1] << 48;
                            }
                            w &= o;
                            if w != prev {
                                flood[i] = expand_intra_word(w, o);
                                changed = true;
                                if ly < min_y {
                                    min_y = ly;
                                }
                                if ly > max_y {
                                    max_y = ly;
                                }
                            }
                        }
                        ly += 1;
                    }
                    if !changed {
                        break;
                    }

                    // Backward Gauss-Seidel sweep (-Y, -Z)
                    changed = false;
                    let mut ly_b = (max_y + 1).min(15) as isize;
                    while ly_b >= 0 && (ly_b as usize) + 1 >= min_y {
                        let ly = ly_b as usize;
                        let base = ly << 2;
                        for q in (0..4usize).rev() {
                            let i = base | q;
                            let o = open[i];
                            if o == 0 {
                                continue;
                            }
                            let prev = flood[i];
                            if prev == o {
                                continue;
                            }
                            let mut w = prev;
                            if ly > 0 {
                                w |= flood[i - 4];
                            }
                            if ly < 15 {
                                w |= flood[i + 4];
                            }
                            if q > 0 {
                                w |= flood[i - 1] >> 48;
                            }
                            if q < 3 {
                                w |= flood[i + 1] << 48;
                            }
                            w &= o;
                            if w != prev {
                                flood[i] = expand_intra_word(w, o);
                                changed = true;
                                if ly < min_y {
                                    min_y = ly;
                                }
                                if ly > max_y {
                                    max_y = ly;
                                }
                            }
                        }
                        ly_b -= 1;
                    }
                    if !changed {
                        break;
                    }
                }

                let mut faces_mask = 0u8;
                if min_y == 0 && (flood[0] | flood[1] | flood[2] | flood[3]) != 0 {
                    faces_mask |= 1 << 0;
                }
                if max_y == 15 && (flood[60] | flood[61] | flood[62] | flood[63]) != 0 {
                    faces_mask |= 1 << 1;
                }
                let mut n_bits = 0u64;
                let mut s_bits = 0u64;
                let mut we_bits = 0u64;
                for ly in min_y..=max_y {
                    let base = ly << 2;
                    let f0 = flood[base];
                    let f1 = flood[base + 1];
                    let f2 = flood[base + 2];
                    let f3 = flood[base + 3];
                    n_bits |= f0;
                    s_bits |= f3;
                    we_bits |= f0 | f1 | f2 | f3;
                    open[base] &= !f0;
                    open[base + 1] &= !f1;
                    open[base + 2] &= !f2;
                    open[base + 3] &= !f3;
                    boundary_open[base] &= !f0;
                    boundary_open[base + 1] &= !f1;
                    boundary_open[base + 2] &= !f2;
                    boundary_open[base + 3] &= !f3;
                }
                if (n_bits & MASK_NORTH) != 0 {
                    faces_mask |= 1 << 2;
                }
                if (s_bits & MASK_SOUTH) != 0 {
                    faces_mask |= 1 << 3;
                }
                if (we_bits & MASK_WEST) != 0 {
                    faces_mask |= 1 << 4;
                }
                if (we_bits & MASK_EAST) != 0 {
                    faces_mask |= 1 << 5;
                }
                if faces_mask != 0 {
                    vis.set_many_visible(faces_mask);
                    if vis == max_vis {
                        return vis;
                    }
                }
            }
        }

        vis
    }

    #[inline]
    pub(super) fn get_block(&self, nh: &ChunkNeighborhood<'_>, wx: i32, wy: i32, wz: i32) -> u16 {
        let px = wx - self.base_x + 1;
        let py = wy - self.base_y + 1;
        let pz = wz - self.base_z + 1;
        if (px as u32) < 18 && (py as u32) < 18 && (pz as u32) < 18 {
            self.states[Self::pad_idx(px as usize, py as usize, pz as usize)]
        } else {
            nh.get_block(wx, wy, wz)
        }
    }

    #[inline]
    pub(super) fn get_light(&self, nh: &ChunkNeighborhood<'_>, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        let px = wx - self.base_x + 1;
        let py = wy - self.base_y + 1;
        let pz = wz - self.base_z + 1;
        if (px as u32) < 18 && (py as u32) < 18 && (pz as u32) < 18 {
            let packed = self.light[Self::pad_idx(px as usize, py as usize, pz as usize)];
            (packed & 0x0F, packed >> 4)
        } else {
            nh.get_light(wx, wy, wz)
        }
    }

    #[cold]
    #[inline(never)]
    fn sample_pad_neighbor_bright_cold(
        &self,
        nh: &ChunkNeighborhood<'_>,
        px: usize,
        py: usize,
        pz: usize,
        p_idx: usize,
        mut bl: u8,
        mut sl: u8,
    ) -> (u8, u8) {
        if px > 0 && px < 17 && py > 0 && py < 17 && pz > 0 && pz < 17 {
            for n_idx in [
                p_idx - 324,
                p_idx + 324,
                p_idx + 1,
                p_idx - 1,
                p_idx + 18,
                p_idx - 18,
            ] {
                let np = self.light[n_idx];
                bl = bl.max(np & 0x0F);
                sl = sl.max(np >> 4);
            }
        } else {
            let wx = self.base_x + px as i32 - 1;
            let wy = self.base_y + py as i32 - 1;
            let wz = self.base_z + pz as i32 - 1;
            for (ox, oy, oz) in [
                (0, -1, 0),
                (0, 1, 0),
                (1, 0, 0),
                (-1, 0, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                let (nbl, nsl) = self.get_light(nh, wx + ox, wy + oy, wz + oz);
                bl = bl.max(nbl);
                sl = sl.max(nsl);
            }
        }
        (bl, sl)
    }

    /// Samples `(block_light, sky_light)` for a voxel GUARANTEED inside `0..18` of this pad,
    /// applying self-emission and `uses_neighbor_brightness` via `lut` with ZERO `block_props`
    /// calls and cold-outlined neighbor-brightness fallback!
    #[inline(always)]
    pub(super) fn sample_pad_block_and_sky(
        &self,
        nh: &ChunkNeighborhood<'_>,
        px: usize,
        py: usize,
        pz: usize,
        p_idx: usize,
        flags: u16,
    ) -> (u8, u8) {
        let packed = self.light[p_idx];
        let bl = (packed & 0x0F).max(((flags >> 4) & 0x0F) as u8);
        let sl = packed >> 4;
        if (flags & FLAG_USE_NEIGHBOR_BRIGHT) == 0 {
            (bl, sl)
        } else {
            self.sample_pad_neighbor_bright_cold(nh, px, py, pz, p_idx, bl, sl)
        }
    }

    /// Zero-redundancy 8-neighbor Smooth Lighting + 4-corner AO directly on `SectionPadCache`:
    /// - Bit-identical to `smooth_light::compute_face_smooth_lighting_ex`!
    /// - Reads each of the 4 shared edge neighbors ONCE (instead of 6×) using `BLOCK_LIGHT_FLAGS_LUT`!
    /// - Skips all 4 `LightmapTable::sample()` calls on 95%+ of terrain faces!
    #[inline]
    pub(super) fn compute_face_smooth_lighting_fast(
        &self,
        nh: &ChunkNeighborhood<'_>,
        lx: usize,
        ly: usize,
        lz: usize,
        face: Face,
        use_outer: bool,
        lut: &[u16; 4096],
        lightmap: &LightmapTable,
    ) -> FastSmoothLighting {
        let sx = lx + 1;
        let sy = ly + 1;
        let sz = lz + 1;
        let self_idx = Self::pad_idx(sx, sy, sz);
        let (ox, oy, oz, d_norm): (isize, isize, isize, isize) = match face {
            Face::Down => (0, -1, 0, -324),
            Face::Up => (0, 1, 0, 324),
            Face::North => (0, 0, -1, -18),
            Face::South => (0, 0, 1, 18),
            Face::West => (-1, 0, 0, -1),
            Face::East => (1, 0, 0, 1),
        };
        let outer_x = (sx as isize + ox) as usize;
        let outer_y = (sy as isize + oy) as usize;
        let outer_z = (sz as isize + oz) as usize;
        let outer_idx = (self_idx as isize + d_norm) as usize;

        let (px, py, pz, p_idx) = if use_outer {
            (outer_x, outer_y, outer_z, outer_idx)
        } else {
            (sx, sy, sz, self_idx)
        };

        // Tangent axes (u = s1 axis, v = s2 axis) matching `smooth_light::compute_face_smooth_lighting_ex`:
        // - Up/Down: u = X (±1), v = Z (±18)
        // - North/South: u = X (±1), v = Y (±324)
        // - West/East: u = Y (±324), v = Z (±18)
        let (du_x, du_y, du_z, du_s, dv_x, dv_y, dv_z, dv_s): (
            isize,
            isize,
            isize,
            isize,
            isize,
            isize,
            isize,
            isize,
        ) = match face {
            Face::Up | Face::Down => (1, 0, 0, 1, 0, 0, 1, 18),
            Face::North | Face::South => (1, 0, 0, 1, 0, 1, 0, 324),
            Face::West | Face::East => (0, 1, 0, 324, 0, 0, 1, 18),
        };

        // 9-cell Uniform-Air IEEE-754 bit-exact fast-path:
        // When the outer face plane and all 8 tangent neighbors are AIR (`0`) with identical
        // packed light, all 4 corners have `ao = 1.0`, `bl = l0 & 0xF`, `sl = l0 >> 4`,
        // `flip_quad = false` with ZERO lut lookups and ZERO float averages!
        if use_outer {
            let st0 = self.states[p_idx];
            if st0 == blocks::AIR {
                let idx_un = (p_idx as isize - du_s) as usize;
                let idx_up = (p_idx as isize + du_s) as usize;
                let idx_vn = (p_idx as isize - dv_s) as usize;
                let idx_vp = (p_idx as isize + dv_s) as usize;
                let idx_nn = (idx_un as isize - dv_s) as usize;
                let idx_pn = (idx_up as isize - dv_s) as usize;
                let idx_np = (idx_un as isize + dv_s) as usize;
                let idx_pp = (idx_up as isize + dv_s) as usize;
                if (self.states[idx_un]
                    | self.states[idx_up]
                    | self.states[idx_vn]
                    | self.states[idx_vp]
                    | self.states[idx_nn]
                    | self.states[idx_pn]
                    | self.states[idx_np]
                    | self.states[idx_pp])
                    == blocks::AIR
                {
                    let l0 = self.light[p_idx];
                    if ((l0 ^ self.light[idx_un])
                        | (l0 ^ self.light[idx_up])
                        | (l0 ^ self.light[idx_vn])
                        | (l0 ^ self.light[idx_vp])
                        | (l0 ^ self.light[idx_nn])
                        | (l0 ^ self.light[idx_pn])
                        | (l0 ^ self.light[idx_np])
                        | (l0 ^ self.light[idx_pp]))
                        == 0
                    {
                        let sl_60 = u16::from(l0 >> 4) << 2;
                        let bl_60 = u16::from(l0 & 0x0F) << 2;
                        let c15 = bl_60 | (sl_60 << 6) | (4u16 << 12);
                        return FastSmoothLighting {
                            corners_15: [c15; 4],
                            face_shade: face_shade(face),
                            flip_quad: false,
                            is_uniform: true,
                        };
                    }
                }
            }
        }

        let face_flags = block_flags(lut, self.states[p_idx]);
        let face_open = u16::from((face_flags & FLAG_AO_OCCLUDER) == 0);
        let outer_flags = if use_outer {
            face_flags
        } else {
            block_flags(lut, self.states[outer_idx])
        };
        let (bl_f, sl_f) = if use_outer || (outer_flags & FLAG_OPAQUE_ANY) == 0 {
            self.sample_pad_block_and_sky(nh, outer_x, outer_y, outer_z, outer_idx, outer_flags)
        } else {
            self.sample_pad_block_and_sky(nh, sx, sy, sz, self_idx, face_flags)
        };

        #[derive(Clone, Copy)]
        struct EdgeSample {
            open: u8,
            blocks_diag: bool,
            bl: u8,
            sl: u8,
        }

        let sample_edge = |dx: isize, dy: isize, dz: isize, ds: isize| -> EdgeSample {
            let e_idx = (p_idx as isize + ds) as usize;
            let e_flags = block_flags(lut, self.states[e_idx]);
            let open = u8::from((e_flags & FLAG_AO_OCCLUDER) == 0);
            let blocks_diag = if use_outer {
                (e_flags & FLAG_TRANSLUCENT) == 0
            } else {
                let plane_idx = (e_idx as isize + d_norm) as usize;
                (block_flags(lut, self.states[plane_idx]) & FLAG_TRANSLUCENT) == 0
            };
            let packed = self.light[e_idx];
            let mut bl = (packed & 0x0F).max(((e_flags >> 4) & 0x0F) as u8);
            let mut sl = packed >> 4;
            if (e_flags & FLAG_USE_NEIGHBOR_BRIGHT) != 0 {
                let ex = (px as isize + dx) as usize;
                let ey = (py as isize + dy) as usize;
                let ez = (pz as isize + dz) as usize;
                (bl, sl) = self.sample_pad_neighbor_bright_cold(nh, ex, ey, ez, e_idx, bl, sl);
            }
            if (bl | sl) == 0 {
                bl = bl_f;
                sl = sl_f;
            }
            EdgeSample {
                open,
                blocks_diag,
                bl,
                sl,
            }
        };

        // Sample the 4 unique edge neighbors ONCE each (`[neg, pos]` along u and v).
        let u_edges = [
            sample_edge(-du_x, -du_y, -du_z, -du_s),
            sample_edge(du_x, du_y, du_z, du_s),
        ];
        let v_edges = [
            sample_edge(-dv_x, -dv_y, -dv_z, -dv_s),
            sample_edge(dv_x, dv_y, dv_z, dv_s),
        ];

        // Exact `(u_idx, v_idx)` in `{0=neg, 1=pos}` matching `face_corner_bits(face)`:
        let uv_order: [(usize, usize); 4] = match face {
            Face::Up => [(0, 1), (1, 1), (1, 0), (0, 0)],
            Face::Down | Face::South => [(0, 0), (1, 0), (1, 1), (0, 1)],
            Face::North => [(1, 0), (0, 0), (0, 1), (1, 1)],
            Face::West => [(0, 0), (0, 1), (1, 1), (1, 0)],
            Face::East => [(0, 1), (0, 0), (1, 0), (1, 1)],
        };

        let mut corners_15 = [0u16; 4];

        for (i, &(ui, vi)) in uv_order.iter().enumerate() {
            let s1 = u_edges[ui];
            let s2 = v_edges[vi];
            let (c_open, bl_c, sl_c) = if s1.blocks_diag && s2.blocks_diag {
                (s1.open, s1.bl, s1.sl)
            } else {
                let su = if ui == 1 { 1isize } else { -1isize };
                let sv = if vi == 1 { 1isize } else { -1isize };
                let c_idx = (p_idx as isize + su * du_s + sv * dv_s) as usize;
                let c_flags = block_flags(lut, self.states[c_idx]);
                let open = u8::from((c_flags & FLAG_AO_OCCLUDER) == 0);
                let packed = self.light[c_idx];
                let mut bc = (packed & 0x0F).max(((c_flags >> 4) & 0x0F) as u8);
                let mut sc = packed >> 4;
                if (c_flags & FLAG_USE_NEIGHBOR_BRIGHT) != 0 {
                    let cx = (px as isize + su * du_x + sv * dv_x) as usize;
                    let cy = (py as isize + su * du_y + sv * dv_y) as usize;
                    let cz = (pz as isize + su * du_z + sv * dv_z) as usize;
                    (bc, sc) = self.sample_pad_neighbor_bright_cold(nh, cx, cy, cz, c_idx, bc, sc);
                }
                if (bc | sc) == 0 {
                    bc = bl_f;
                    sc = sl_f;
                }
                (open, bc, sc)
            };
            let ao_k = face_open + u16::from(s1.open + s2.open + c_open);
            let bs = u16::from(bl_f + s1.bl + s2.bl + bl_c);
            let ss = u16::from(sl_f + s1.sl + s2.sl + sl_c);
            corners_15[i] = bs | (ss << 6) | (ao_k << 12);
        }

        let shade = face_shade(face);
        let c0 = corners_15[0];
        let all_equal = ((c0 ^ corners_15[1]) | (c0 ^ corners_15[2]) | (c0 ^ corners_15[3])) == 0;
        let ao_02 = (c0 >> 12) + (corners_15[2] >> 12);
        let ao_13 = (corners_15[1] >> 12) + (corners_15[3] >> 12);
        let flip_quad = if ao_02 != ao_13 {
            ao_02 > ao_13
        } else if all_equal {
            false
        } else {
            let corner_lum = |c15: u16| -> f32 {
                let c = FastSmoothLighting::corner_light(c15);
                let lm = lightmap.sample(c.sky_light, c.block_light);
                let f = c.ao * shade;
                lm[0] * f + lm[1] * f + lm[2] * f
            };
            corner_lum(c0) + corner_lum(corners_15[2])
                > corner_lum(corners_15[1]) + corner_lum(corners_15[3])
        };

        FastSmoothLighting {
            corners_15,
            face_shade: shade,
            flip_quad,
            is_uniform: all_equal,
        }
    }
}

/// Zero-copy view pairing the thread-local [`SectionPadCache`] with a borrowed [`ChunkNeighborhood`]
/// so `FluidBlockAccess`, `BlockStateLookup`, and `SmoothLightSource` work without storing a
/// lifetime inside `thread_local!` scratch state.
pub(super) struct SectionPadView<'a, 'b> {
    pub(super) pad: &'a SectionPadCache,
    pub(super) nh: &'b ChunkNeighborhood<'b>,
}

impl<'a, 'b> SectionPadView<'a, 'b> {
    #[inline]
    pub(super) fn get_block(&self, wx: i32, wy: i32, wz: i32) -> u16 {
        self.pad.get_block(self.nh, wx, wy, wz)
    }

    #[inline]
    pub(super) fn get_light(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        self.pad.get_light(self.nh, wx, wy, wz)
    }
}

impl SmoothLightSource for SectionPadView<'_, '_> {
    #[inline]
    fn get_block_state(&self, wx: i32, wy: i32, wz: i32) -> u16 {
        self.pad.get_block(self.nh, wx, wy, wz)
    }

    #[inline]
    fn get_voxel_light(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        self.pad.get_light(self.nh, wx, wy, wz)
    }

    #[inline]
    fn get_biome_id(&self, wx: i32, wz: i32) -> u8 {
        self.nh.get_biome(wx, wz)
    }
}

impl BlockStateLookup for SectionPadView<'_, '_> {
    #[inline]
    fn lookup_block_state(&self, wx: i32, wy: i32, wz: i32) -> u16 {
        self.pad.get_block(self.nh, wx, wy, wz)
    }
}

impl FluidBlockAccess for SectionPadView<'_, '_> {
    #[inline]
    fn get_light_levels(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        self.pad.get_light(self.nh, wx, wy, wz)
    }
}

/// Vanilla 1.8.9 directional face brightness multipliers.
#[inline]
pub(super) const fn face_shade(face: Face) -> f32 {
    match face {
        Face::Up => 1.0,
        Face::Down => 0.5,
        Face::North | Face::South => 0.8,
        Face::West | Face::East => 0.6,
    }
}

/// Vanilla 1.8.9 brightness curve for light levels `0..=15`.
#[cfg(test)]
#[inline]
pub(crate) fn light_curve(level: u8) -> f32 {
    let t = (level.min(15) as f32) / 15.0;
    t / (3.0 - 2.0 * t)
}

/// Compute RGB light multiplier from `(block_light, sky_light)` (0..=15),
/// blending warm blocklight tint `[1.0, 0.92, 0.78]` with neutral skylight `[1.0, 1.0, 1.0]`
/// and clamping to a minimum ambient floor of `0.06`.
#[cfg(test)]
#[inline]
pub(crate) fn compute_light_rgb(block_light: u8, sky_light: u8) -> [f32; 3] {
    let bl = light_curve(block_light);
    let sl = light_curve(sky_light);
    [
        (bl * 1.0).max(sl).max(0.06),
        (bl * 0.92).max(sl).max(0.06),
        (bl * 0.78).max(sl).max(0.06),
    ]
}

/// Compute per-vertex sky-light dominance fraction (`0.0..=1.0`) for dynamic day/night lighting.
///
/// - Pure open sky (`sky = 15, block = 0`) returns `~0.98` (scales smoothly with `sun_brightness`).
/// - Enclosed cave (`sky = 0, block = 0`) or torch-dominated surface (`block >= 14`) returns `0.0`
///   so caves aren't double-darkened and torches stay warm and bright at midnight.
/// - Intermediate values interpolate smoothly across every triangle on the GPU.
#[inline]
pub fn compute_sky_dominance(sky_light: f32, block_light: f32) -> f32 {
    let sl = sky_light.clamp(0.0, 15.0);
    let bl = block_light.clamp(0.0, 15.0);
    let s_f1 = 1.0 - sl / 15.0;
    let s_curve = (1.0 - s_f1) / (s_f1 * 3.0 + 1.0);
    let b_f1 = 1.0 - bl / 15.0;
    let b_curve = ((1.0 - b_f1) / (b_f1 * 3.0 + 1.0) * 1.5).min(1.0);

    let excess_sky = (s_curve - b_curve).max(0.0);
    let total = s_curve.max(b_curve) + 0.02;
    (excess_sky / total).clamp(0.0, 1.0)
}

#[inline]
pub(super) fn light_levels_to_uv(block_light: f32, sky_light: f32) -> [f32; 2] {
    [
        (block_light.clamp(0.0, 15.0)) / 15.0,
        (sky_light.clamp(0.0, 15.0)) / 15.0,
    ]
}

#[inline]
pub(super) fn combine_tint_shade(tint: [f32; 3], shade_ao: f32, sky_dom: f32) -> [f32; 4] {
    [
        tint[0] * shade_ao,
        tint[1] * shade_ao,
        tint[2] * shade_ao,
        sky_dom,
    ]
}

#[inline]
pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub(super) fn sample_light_uv_and_sky_dom(
    pad: &SectionPadView<'_, '_>,
    wx: i32,
    wy: i32,
    wz: i32,
    props: BlockProps,
) -> ([f32; 2], f32) {
    let (mut bl, mut sl) = pad.get_light(wx, wy, wz);
    if uses_neighbor_brightness(props.id) {
        for (ox, oy, oz) in [
            (0, -1, 0),
            (0, 1, 0),
            (1, 0, 0),
            (-1, 0, 0),
            (0, 0, 1),
            (0, 0, -1),
        ] {
            let (nbl, nsl) = pad.get_light(wx + ox, wy + oy, wz + oz);
            bl = bl.max(nbl);
            sl = sl.max(nsl);
        }
    }
    let eff_bl = bl.max(props.light_emission).min(15) as f32;
    let eff_sl = sl.min(15) as f32;
    (
        light_levels_to_uv(eff_bl, eff_sl),
        compute_sky_dominance(eff_sl, eff_bl),
    )
}

#[inline]
pub(super) fn tile_uv(tile: AtlasTile) -> [f32; 4] {
    [tile.u0, tile.v0, tile.u1, tile.v1]
}

/// Convert Minecraft 1.8.9 `EnumFacing` index (`0..=5`) into [`Face`].
#[inline]
pub(super) const fn face_from_u8(id: u8) -> Option<Face> {
    match id {
        0 => Some(Face::Down),
        1 => Some(Face::Up),
        2 => Some(Face::North),
        3 => Some(Face::South),
        4 => Some(Face::West),
        5 => Some(Face::East),
        _ => None,
    }
}

/// Convert [`Face`] into `0..6` index for smooth-lighting cache lookup.
#[inline]
pub(super) const fn face_index(face: Face) -> usize {
    match face {
        Face::Down => 0,
        Face::Up => 1,
        Face::North => 2,
        Face::South => 3,
        Face::West => 4,
        Face::East => 5,
    }
}
