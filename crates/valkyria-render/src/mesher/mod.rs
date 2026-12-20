//! Per-chunk culled voxel mesher using real Minecraft 1.8.9 block registry,
//! textures from `BlockAtlas`, 1.8.9 block/sky lighting, and 4-corner vertex AO.

mod baked_models;
mod biome;
mod chunk_loop;
mod crack_overlay;
mod greedy;
mod lighting_ao;
mod special_blocks;
#[cfg(test)]
mod tests;

use bytemuck::{Pod, Zeroable};
use valkyria_assets::BlockAtlas;
use valkyria_core::ChunkPos;
use valkyria_mesher::{BakedBlockCache, smooth_light::SmoothLightSource};
use valkyria_world::{ChunkColumn, ClientWorld, blocks};

pub use self::baked_models::position_random_189;
pub use self::biome::{
    BiomeClimate, BiomeColormapBuffers, VANILLA_189_BIOME_IDS,
    altitude_adjusted_temperature_189_at, biome_climate_189, biome_tint_hex_189,
    biome_tint_rgb_189, compute_biome_tint_189_at, compute_biome_tint_189_with,
    redstone_wire_tint, sample_colormap_256, swamp_grass_hex_189, temperature_noise_1234,
};
pub use self::crack_overlay::{
    build_crack_overlay_mesh, build_crack_overlay_mesh_bounds,
    build_crack_overlay_mesh_for_baked, build_crack_overlay_mesh_from_quads,
};
pub use self::lighting_ao::compute_sky_dominance;

#[cfg(test)]
use self::baked_models::{cube_all_uv_rot_steps, emit_baked_quads, should_cull_adjacent_face};
#[cfg(test)]
use self::biome::{BakedTileMicroCache, ChunkBiomeCache};
#[cfg(test)]
use self::crack_overlay::build_crack_overlay_mesh_for_block;
#[cfg(test)]
use self::lighting_ao::{
    SectionPadCache, SectionPadView, block_light_flags_lut, compute_light_rgb, light_curve,
};
#[cfg(test)]
use valkyria_assets::{AtlasTile, BakedQuad};
#[cfg(test)]
use valkyria_core::{BlockPos, Face};
#[cfg(test)]
use valkyria_mesher::smooth_light::LightmapTable;
#[cfg(test)]
use valkyria_world::{TintKind, block_props};

use self::chunk_loop::mesh_chunk_neighborhood;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct TerrainVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    /// RGB = pure biome/block tint * directional face shade * per-corner AO (NO baked noon lightmap);
    /// A   = per-vertex `sky_dom` (`0.0..=1.0`, kept for diagnostics).
    pub color_shade: [f32; 4],
    /// Per-vertex dynamic lightmap coordinates `[block_light / 15.0, sky_light / 15.0]` in `0.0..=1.0`,
    /// linearly interpolated on GPU and sampled directly from the live 16×16 `lightmap_tex`.
    pub light_uv: [f32; 2],
}

impl TerrainVertex {
    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 20,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: 36,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x2,
                },
            ],
        }
    }
}

/// Compact 16-byte (`uvec4`) GPU quad atom for indexless vertex pulling (`terrain_array.wgsl`).
///
/// Replaces `4 × 16 B` vertices + `6 × 2 B` indices (`76 B/quad` GPU, `120 B/quad` CPU) with a
/// single 128-bit coalesced vector load (`LDG.E.128`) encoding **100% losslessly** both:
/// - Uniform `w × h` greedy-merged `FullCube` quads (`is_smooth == 0`)
/// - `1 × 1` or 1D-constant `w × 1` / `1 × h` Smooth-AO `FullCube` quads (`is_smooth == 1`, exact 5-level AO + 0..=60 light + `flip_quad`, `(w-1)` in `w1[24..28]`, `(h-1)` in `w1[28..32]`)
///
/// Bit layout:
/// - `w0`: `lx(0..4) | ly(4..8) | lz(8..12) | face(12..15) | uv_xform(15..18) | is_grass_comp(18) | is_smooth(19) | tile_layer(20..31) | flip_quad(31)`
/// - `is_smooth == 0`:
///   - `w1`: `r8(0..8) | g8(8..16) | b8(16..24) | shade_only8(24..32)`
///   - `w2`: `w_m1(0..4) | h_m1(4..8) | bl_240(8..16) | sl_240(16..24)`
///   - `w3`: `0`
/// - `is_smooth == 1`:
///   - `w1`: `tint_r8(0..8) | tint_g8(8..16) | tint_b8(16..24)`
///   - `w2`: `c0_15(0..15) | c1_15(16..31)` where `c15 = bl_60(6b) | sl_60(6b)<<6 | ao_0_4(3b)<<12`
///   - `w3`: `c2_15(0..15) | c3_15(16..31)`
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, PartialEq, Eq)]
pub struct GpuQuadAtom {
    pub w0: u32,
    pub w1: u32,
    pub w2: u32,
    pub w3: u32,
}

const _: () = assert!(std::mem::size_of::<GpuQuadAtom>() == 16);

impl GpuQuadAtom {
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    pub const fn pack_uniform(
        lx: u32,
        ly: u32,
        lz: u32,
        face: u32,
        uv_xform: u32,
        is_grass_comp: bool,
        tile_layer: u16,
        w: u32,
        h: u32,
        rgb: [u8; 3],
        shade_only: u8,
        light_240: [u8; 2],
    ) -> Self {
        let w0 = (lx & 15)
            | ((ly & 15) << 4)
            | ((lz & 15) << 8)
            | ((face & 7) << 12)
            | ((uv_xform & 7) << 15)
            | ((is_grass_comp as u32) << 18)
            | (((tile_layer as u32) & 0x7FF) << 20);
        let w1 = (rgb[0] as u32)
            | ((rgb[1] as u32) << 8)
            | ((rgb[2] as u32) << 16)
            | ((shade_only as u32) << 24);
        let w2 = ((w.saturating_sub(1)) & 15)
            | (((h.saturating_sub(1)) & 15) << 4)
            | ((light_240[0] as u32) << 8)
            | ((light_240[1] as u32) << 16);
        Self { w0, w1, w2, w3: 0 }
    }

    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    pub const fn pack_smooth(
        lx: u32,
        ly: u32,
        lz: u32,
        face: u32,
        uv_xform: u32,
        is_grass_comp: bool,
        tile_layer: u16,
        flip_quad: bool,
        tint_rgb: [u8; 3],
        corners_15: [u16; 4],
    ) -> Self {
        let w0 = (lx & 15)
            | ((ly & 15) << 4)
            | ((lz & 15) << 8)
            | ((face & 7) << 12)
            | ((uv_xform & 7) << 15)
            | ((is_grass_comp as u32) << 18)
            | (1u32 << 19)
            | (((tile_layer as u32) & 0x7FF) << 20)
            | ((flip_quad as u32) << 31);
        let w1 = (tint_rgb[0] as u32)
            | ((tint_rgb[1] as u32) << 8)
            | ((tint_rgb[2] as u32) << 16);
        let w2 = (corners_15[0] as u32) | ((corners_15[1] as u32) << 16);
        let w3 = (corners_15[2] as u32) | ((corners_15[3] as u32) << 16);
        Self { w0, w1, w2, w3 }
    }

    #[inline(always)]
    pub const fn lx(self) -> u32 {
        self.w0 & 15
    }
    #[inline(always)]
    pub const fn ly(self) -> u32 {
        (self.w0 >> 4) & 15
    }
    #[inline(always)]
    pub const fn lz(self) -> u32 {
        (self.w0 >> 8) & 15
    }
    #[inline(always)]
    pub const fn face(self) -> u32 {
        (self.w0 >> 12) & 7
    }
    #[inline(always)]
    pub const fn is_smooth(self) -> bool {
        ((self.w0 >> 19) & 1) != 0
    }
    #[inline(always)]
    pub const fn width(self) -> u32 {
        if self.is_smooth() {
            ((self.w1 >> 24) & 15) + 1
        } else {
            (self.w2 & 15) + 1
        }
    }
    #[inline(always)]
    pub const fn height(self) -> u32 {
        if self.is_smooth() {
            ((self.w1 >> 28) & 15) + 1
        } else {
            ((self.w2 >> 4) & 15) + 1
        }
    }
    /// Minimum sky light across the quad's corners in `0..=240` units.
    #[inline(always)]
    pub const fn min_sky_light_240(self) -> u8 {
        if !self.is_smooth() {
            ((self.w2 >> 16) & 0xFF) as u8
        } else {
            let s0 = ((self.w2 >> 6) & 63) * 4;
            let s1 = ((self.w2 >> 22) & 63) * 4;
            let s2 = ((self.w3 >> 6) & 63) * 4;
            let s3 = ((self.w3 >> 22) & 63) * 4;
            let m01 = if s0 < s1 { s0 } else { s1 };
            let m23 = if s2 < s3 { s2 } else { s3 };
            (if m01 < m23 { m01 } else { m23 }) as u8
        }
    }
}

/// Dense `BlockAtlas` -> `Texture2DArray` layer lookup table for square block tiles `<= 64×64`.
///
/// Built deterministically from any [`BlockAtlas`] in `< 50 us`: selects the mode square
/// power-of-two tile dimension `<= 64` (16 for vanilla & 16× packs, 32 for 32×, 64 for 64×;
/// `0` for `>= 128×` HD packs, automatically disabling greedy meshing without upscaling or
/// mipmap distortion).
#[derive(Debug, Clone)]
pub struct AtlasArrayLut {
    pub tile_size: u32,
    pub layer_count: u32,
    pub tile_index_to_layer: Vec<u16>,
    pub layer_rects_px: Vec<(u32, u32)>,
    pub origin_px_to_layer: std::collections::HashMap<(u32, u32), u16>,
    /// When both `grass_side`/`grass_block_side` and `grass_side_overlay`/`grass_block_side_overlay`
    /// exist at `tile_size × tile_size`, stores `(grass_side_layer, (overlay_ox_px, overlay_oy_px))`
    /// so grass block sides are composited into a single opaque `Texture2DArray` pass (`texel.a` =
    /// grass overlay mask) — eliminating Z-fighting, disappearing distant grass rims, and ~75% of
    /// open-world cutout draw calls!
    pub grass_side_composited: Option<(u16, (u32, u32))>,
    /// `true` iff `water_still` exists in the array and has zero `alpha < 26` (`< 0.1`) texels,
    /// allowing `fs_translucent*` to omit `discard` and unlock full Early-Z depth rejection!
    pub water_still_no_alpha_holes: bool,
}

static ACTIVE_MAX_ATLAS_ARRAY_LAYERS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(AtlasArrayLut::MAX_LAYERS);

/// Records the active GPU's `max_texture_array_layers` limit so background CPU greedy meshers
/// and GPU `Texture2DArray` uploads agree 1:1 (preventing out-of-bounds array layer reads on
/// older Vulkan 1.0 GPUs capped at 256 layers).
pub fn set_max_atlas_array_layers(max_layers: usize) {
    ACTIVE_MAX_ATLAS_ARRAY_LAYERS.store(
        max_layers.min(AtlasArrayLut::MAX_LAYERS),
        std::sync::atomic::Ordering::Release,
    );
}

impl AtlasArrayLut {
    /// Maximum layer count matching `wgpu::Limits::max_texture_array_layers` (`2048`).
    pub const MAX_LAYERS: usize = 2048;

    pub fn from_atlas(atlas: &BlockAtlas) -> Self {
        let cap = ACTIVE_MAX_ATLAS_ARRAY_LAYERS.load(std::sync::atomic::Ordering::Acquire);
        Self::from_atlas_with_max_layers(atlas, cap)
    }

    /// Builds a `Texture2DArray` layer lookup table capped to `max_layers` (respecting older
    /// Vulkan 1.0 / legacy GPUs where `maxImageArrayLayers` may be `256`). Any tiles beyond
    /// `max_layers` cleanly fall back to the standard 2D `block_atlas`.
    pub fn from_atlas_with_max_layers(atlas: &BlockAtlas, max_layers: usize) -> Self {
        let cap = max_layers.min(Self::MAX_LAYERS);
        if cap == 0 {
            return Self {
                tile_size: 0,
                layer_count: 0,
                tile_index_to_layer: Vec::new(),
                layer_rects_px: Vec::new(),
                origin_px_to_layer: std::collections::HashMap::new(),
                grass_side_composited: None,
                water_still_no_alpha_holes: false,
            };
        }
        let mut counts = [0u32; 4]; // [8, 16, 32, 64]
        for name in atlas.tiles.keys() {
            if let Some((_, _, sw, sh)) = atlas.tile_rect_px(name)
                && sw == sh
            {
                match sw {
                    8 => counts[0] += 1,
                    16 => counts[1] += 1,
                    32 => counts[2] += 1,
                    64 => counts[3] += 1,
                    _ => {}
                }
            }
        }
        let sizes = [8u32, 16, 32, 64];
        let mut best_size = 0u32;
        let mut best_count = 0u32;
        for i in 0..4 {
            if counts[i] > 0 && counts[i] >= best_count {
                best_count = counts[i];
                best_size = sizes[i];
            }
        }
        if best_size == 0 {
            return Self {
                tile_size: 0,
                layer_count: 0,
                tile_index_to_layer: Vec::new(),
                layer_rects_px: Vec::new(),
                origin_px_to_layer: std::collections::HashMap::new(),
                grass_side_composited: None,
                water_still_no_alpha_holes: false,
            };
        }

        let mut entries: Vec<(u32, u32, u32)> = Vec::with_capacity(best_count as usize);
        for (name, tile) in &atlas.tiles {
            if let Some((ox, oy, sw, sh)) = atlas.tile_rect_px(name)
                && sw == best_size
                && sh == best_size
                && ox + sw <= atlas.width
                && oy + sh <= atlas.height
            {
                entries.push((tile.tile_index, ox, oy));
            }
        }
        entries.sort_unstable_by_key(|&(ti, _, _)| ti);
        entries.dedup_by_key(|e| e.0);
        if entries.len() > cap {
            entries.truncate(cap);
        }

        let max_ti = entries.last().map_or(0, |e| e.0 as usize);
        let mut tile_index_to_layer = vec![u16::MAX; max_ti + 1];
        let mut layer_rects_px = Vec::with_capacity(entries.len());
        let mut origin_px_to_layer = std::collections::HashMap::with_capacity(entries.len());
        for (layer_idx, &(ti, ox, oy)) in entries.iter().enumerate() {
            let l = layer_idx as u16;
            tile_index_to_layer[ti as usize] = l;
            layer_rects_px.push((ox, oy));
            origin_px_to_layer.insert((ox, oy), l);
        }

        let grass_side_composited = if let Some(gs_tile) = atlas
            .get_opt("grass_side")
            .or_else(|| atlas.get_opt("grass_block_side"))
            && let Some((ov_x, ov_y, ov_w, ov_h)) = atlas
                .tile_rect_px("grass_side_overlay")
                .or_else(|| atlas.tile_rect_px("grass_block_side_overlay"))
            && ov_w == best_size
            && ov_h == best_size
            && ov_x + ov_w <= atlas.width
            && ov_y + ov_h <= atlas.height
        {
            let gs_layer = tile_index_to_layer
                .get(gs_tile.tile_index as usize)
                .copied()
                .unwrap_or(u16::MAX);
            if gs_layer != u16::MAX {
                Some((gs_layer, (ov_x, ov_y)))
            } else {
                None
            }
        } else {
            None
        };

        let water_still_no_alpha_holes =
            if let Some((wx, wy, ww, wh)) = atlas.tile_rect_px("water_still")
                && ww == best_size
                && wh == best_size
                && wx + ww <= atlas.width
                && wy + wh <= atlas.height
            {
                let mut ok = true;
                'scan: for ty in 0..wh {
                    let row = ((wy + ty) as usize) * (atlas.width as usize) * 4;
                    for tx in 0..ww {
                        let a = atlas.rgba[row + ((wx + tx) as usize) * 4 + 3];
                        if a < 26 {
                            ok = false;
                            break 'scan;
                        }
                    }
                }
                ok
            } else {
                false
            };

        Self {
            tile_size: best_size,
            layer_count: entries.len() as u32,
            tile_index_to_layer,
            layer_rects_px,
            origin_px_to_layer,
            grass_side_composited,
            water_still_no_alpha_holes,
        }
    }

    #[inline(always)]
    pub fn layer_for_tile(&self, tile_index: u32) -> u16 {
        self.tile_index_to_layer
            .get(tile_index as usize)
            .copied()
            .unwrap_or(u16::MAX)
    }
}

/// Combined mesh used by `--verify` and offline tests.
pub struct BuiltMesh {
    pub vertices: Vec<TerrainVertex>,
    pub indices: Vec<u32>,
}

/// Exact vanilla Minecraft 1.8.9 `net.minecraft.client.renderer.chunk.SetVisibility` / `VisGraph`
/// 6×6 face-to-face visibility bitmask for a `16×16×16` sub-chunk section.
///
/// Face index convention matches [`face_index`]:
/// `0 = Down (-Y), 1 = Up (+Y), 2 = North (-Z), 3 = South (+Z), 4 = West (-X), 5 = East (+X)`.
/// Bit `from * 6 + to` is `1` when a view ray entering through `from` can exit through `to`
/// without passing through solid opaque blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionVisibility(pub u64);

impl SectionVisibility {
    /// All 36 face pairs visible (empty air or `< 256` opaque blocks).
    pub const ALL: Self = Self((1u64 << 36) - 1);
    /// No face pairs visible (completely sealed 4096-block opaque volume).
    pub const NONE: Self = Self(0);

    #[inline]
    pub const fn is_visible(self, from_face: usize, to_face: usize) -> bool {
        (self.0 & (1u64 << (from_face * 6 + to_face))) != 0
    }

    #[inline]
    pub fn set_visible(&mut self, from_face: usize, to_face: usize) {
        self.0 |= (1u64 << (from_face * 6 + to_face)) | (1u64 << (to_face * 6 + from_face));
    }

    #[inline]
    pub fn set_many_visible(&mut self, faces_mask: u8) {
        let mut m1 = faces_mask;
        while m1 != 0 {
            let a = m1.trailing_zeros() as usize;
            m1 &= m1 - 1;
            let mut m2 = faces_mask;
            while m2 != 0 {
                let b = m2.trailing_zeros() as usize;
                m2 &= m2 - 1;
                self.0 |= 1u64 << (a * 6 + b);
            }
        }
    }
}

impl Default for SectionVisibility {
    #[inline]
    fn default() -> Self {
        Self::ALL
    }
}

/// Per-`16×16×16` sub-chunk section draw index ranges, 7-bucket directional bounds, tight world AABB,
/// and `VisGraph` occlusion mask.
#[derive(Debug, Clone, Copy)]
pub struct SectionDrawMeta {
    pub opaque_start: u32,
    pub opaque_end: u32,
    /// Sodium-style 7-bucket directional sub-ranges inside `opaque_indices` in coalescing-optimal
    /// non-alternating order: `0=North(-Z), 1=Down(-Y), 2=West(-X), 3=Unaligned, 4=Up(+Y), 5=South(+Z), 6=East(+X)`.
    /// Bucket `d` spans `opaque_dir_bounds[d]..opaque_dir_bounds[d + 1]`.
    pub opaque_dir_bounds: [u32; 8],
    pub cutout_start: u32,
    pub cutout_end: u32,
    /// Sodium-style 7-bucket directional sub-ranges inside `cutout_indices`.
    pub cutout_dir_bounds: [u32; 8],
    pub greedy_opaque_start: u32,
    pub greedy_opaque_end: u32,
    pub greedy_opaque_dir_bounds: [u32; 8],
    pub greedy_cutout_start: u32,
    pub greedy_cutout_end: u32,
    pub greedy_cutout_dir_bounds: [u32; 8],
    pub greedy_trans_start: u32,
    pub greedy_trans_end: u32,
    pub greedy_trans_dir_bounds: [u32; 8],
    pub trans_start: u32,
    pub trans_end: u32,
    pub visibility: SectionVisibility,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub has_geometry: bool,
}

impl Default for SectionDrawMeta {
    #[inline]
    fn default() -> Self {
        Self {
            opaque_start: 0,
            opaque_end: 0,
            opaque_dir_bounds: [0; 8],
            cutout_start: 0,
            cutout_end: 0,
            cutout_dir_bounds: [0; 8],
            greedy_opaque_start: 0,
            greedy_opaque_end: 0,
            greedy_opaque_dir_bounds: [0; 8],
            greedy_cutout_start: 0,
            greedy_cutout_end: 0,
            greedy_cutout_dir_bounds: [0; 8],
            greedy_trans_start: 0,
            greedy_trans_end: 0,
            greedy_trans_dir_bounds: [0; 8],
            trans_start: 0,
            trans_end: 0,
            visibility: SectionVisibility::ALL,
            bounds_min: [0.0; 3],
            bounds_max: [0.0; 3],
            has_geometry: false,
        }
    }
}

/// Maximum vertical `16×16×16` sub-chunk sections per terrain column (`24` sections = 384 blocks,
/// supporting both Minecraft 1.8.9 `Y = 0..256` (`min_section_y = 0`, 16 sections) and modern
/// Overworld `Y = -64..320` (`min_section_y = -4`, 24 sections)).
pub const MAX_TERRAIN_SECTIONS: usize = 24;

/// Per-chunk solid (no alpha-discard), cutout (`alpha < 0.1` discard), and translucent mesh buffers
/// plus per-`16×16×16` section ranges & `VisGraph` occlusion masks ready for GPU upload.
#[derive(Debug, Clone)]
pub struct ChunkMeshData {
    pub opaque_verts: Vec<TerrainVertex>,
    pub opaque_indices: Vec<u32>,
    pub cutout_verts: Vec<TerrainVertex>,
    pub cutout_indices: Vec<u32>,
    /// 16-byte GPU-ready `Quad-Atom` streams for greedy-merged & smooth-AO `FullCube` faces
    /// (`SectionDrawMeta::greedy_*` bounds index directly into these quad arrays).
    pub greedy_opaque_quads: Vec<GpuQuadAtom>,
    pub greedy_cutout_quads: Vec<GpuQuadAtom>,
    pub greedy_trans_quads: Vec<GpuQuadAtom>,
    pub trans_verts: Vec<TerrainVertex>,
    pub trans_indices: Vec<u32>,
    /// Per-vertex 5-bit shader material class (`shaderpack::block_class`) for OptiFine `mc_Entity`.
    pub opaque_classes: Vec<u8>,
    pub cutout_classes: Vec<u8>,
    pub trans_classes: Vec<u8>,
    /// Per-section (`sec_y = 0..MAX_TERRAIN_SECTIONS`) index/quad ranges, tight culling bounds, and `VisGraph` visibility.
    pub sections: [SectionDrawMeta; MAX_TERRAIN_SECTIONS],
}

impl Default for ChunkMeshData {
    fn default() -> Self {
        Self {
            opaque_verts: Vec::new(),
            opaque_indices: Vec::new(),
            cutout_verts: Vec::new(),
            cutout_indices: Vec::new(),
            greedy_opaque_quads: Vec::new(),
            greedy_cutout_quads: Vec::new(),
            greedy_trans_quads: Vec::new(),
            trans_verts: Vec::new(),
            trans_indices: Vec::new(),
            opaque_classes: Vec::new(),
            cutout_classes: Vec::new(),
            trans_classes: Vec::new(),
            sections: [SectionDrawMeta::default(); MAX_TERRAIN_SECTIONS],
        }
    }
}

impl ChunkMeshData {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.opaque_indices.is_empty()
            && self.cutout_indices.is_empty()
            && self.greedy_opaque_quads.is_empty()
            && self.greedy_cutout_quads.is_empty()
            && self.greedy_trans_quads.is_empty()
            && self.trans_indices.is_empty()
    }
}

/// Graphics options controlling per-chunk terrain meshing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MesherOptions {
    /// `true` = Fancy leaves (Cutout layer, internal faces kept); `false` = Fast leaves (Solid, internal faces culled).
    pub fancy_leaves: bool,
    /// `true` = Vanilla 1.8.9 Smooth Lighting / 4-corner vertex Ambient Occlusion.
    pub ao_enabled: bool,
    /// `true` = Vanilla 1.8.9 `useBlockAlternatives` deterministic `MathHelper.getPositionRandom`
    /// UV rotation/mirroring on opaque terrain blocks (grass, stone, dirt, sand, red sand,
    /// netherrack, bedrock, snow, clay, gravel, soul sand, end stone).
    pub block_alternatives: bool,
    /// `true` = Lossless 2D greedy meshing for uniform-AO/light `FullCube` faces using hardware-repeating
    /// `Texture2DArray` (`Shaders: OFF` only; auto-disabled when OptiFine/Iris shaderpacks are active
    /// or for `>64×` HD packs).
    pub greedy_enabled: bool,
}

impl Default for MesherOptions {
    fn default() -> Self {
        Self {
            fancy_leaves: true,
            ao_enabled: true,
            block_alternatives: true,
            greedy_enabled: false,
        }
    }
}

/// Cached 3x3 chunk neighborhood around a center chunk for fast O(1) border lookups.
struct ChunkNeighborhood<'a> {
    center: ChunkPos,
    cols: [Option<&'a ChunkColumn>; 9],
}

impl<'a> ChunkNeighborhood<'a> {
    fn new(world: &'a ClientWorld, center: ChunkPos) -> Self {
        let mut cols = [None; 9];
        for dz in -1i32..=1 {
            for dx in -1i32..=1 {
                let idx = ((dz + 1) * 3 + (dx + 1)) as usize;
                cols[idx] = world
                    .chunks
                    .get(&ChunkPos::new(center.x + dx, center.z + dz));
            }
        }
        Self { center, cols }
    }

    #[inline]
    fn from_cols(center: ChunkPos, cols: [Option<&'a ChunkColumn>; 9]) -> Self {
        Self { center, cols }
    }

    #[inline]
    fn center_col(&self) -> Option<&'a ChunkColumn> {
        self.cols[4]
    }

    #[inline]
    fn col_for_world(&self, wx: i32, wz: i32) -> Option<&'a ChunkColumn> {
        let dx = (wx >> 4) - self.center.x;
        let dz = (wz >> 4) - self.center.z;
        if (-1..=1).contains(&dx) && (-1..=1).contains(&dz) {
            self.cols[((dz + 1) * 3 + (dx + 1)) as usize]
        } else {
            None
        }
    }

    #[inline]
    fn get_block(&self, wx: i32, wy: i32, wz: i32) -> u16 {
        if !(0..256).contains(&wy) {
            return blocks::AIR;
        }
        match self.col_for_world(wx, wz) {
            Some(col) => col.get_block((wx & 15) as usize, wy as usize, (wz & 15) as usize),
            None => blocks::AIR,
        }
    }

    #[inline]
    fn get_light(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        if wy > 255 {
            return (0, 15);
        }
        if wy < 0 {
            return (0, 0);
        }
        match self.col_for_world(wx, wz) {
            Some(col) => col.get_light((wx & 15) as usize, wy as usize, (wz & 15) as usize),
            None => (0, 15),
        }
    }

    #[inline]
    fn get_biome(&self, wx: i32, wz: i32) -> u8 {
        match self.col_for_world(wx, wz) {
            Some(col) => {
                let lx = (wx & 15) as usize;
                let lz = (wz & 15) as usize;
                col.biomes[(lz << 4) | lx]
            }
            None => 1, // Default Plains biome ID
        }
    }
}

impl SmoothLightSource for ChunkNeighborhood<'_> {
    #[inline]
    fn get_block_state(&self, wx: i32, wy: i32, wz: i32) -> u16 {
        self.get_block(wx, wy, wz)
    }

    #[inline]
    fn get_voxel_light(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        self.get_light(wx, wy, wz)
    }

    #[inline]
    fn get_biome_id(&self, wx: i32, wz: i32) -> u8 {
        self.get_biome(wx, wz)
    }
}

/// Sorts every 6-index translucent quad in `indices` back-to-front by squared distance from
/// `cam_pos` to each quad's geometric centroid, eliminating water/stained-glass/ice blend artifacts.
/// Precomputes `([cx, cy, cz], [i0..i5])` quad centroids once at chunk upload time so live
/// camera-relative back-to-front translucent sorting runs without vertex-buffer indirection,
/// deduplication loops, or storing a redundant `Vec<TerrainVertex>` copy in RAM.
pub(crate) fn build_translucent_quad_centroids(
    verts: &[TerrainVertex],
    indices: &[u32],
) -> Vec<([f32; 3], [u32; 6])> {
    let quad_count = indices.len() / 6;
    if quad_count == 0 || verts.is_empty() {
        return Vec::new();
    }
    let mut quads = Vec::with_capacity(quad_count);
    for chunk in indices[..quad_count * 6].chunks_exact(6) {
        let q = [chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5]];
        let centroid = if q[0] == q[3]
            && q[2] == q[4]
            && (q[0] as usize) < verts.len()
            && (q[1] as usize) < verts.len()
            && (q[2] as usize) < verts.len()
            && (q[5] as usize) < verts.len()
        {
            let v0 = verts[q[0] as usize].pos;
            let v1 = verts[q[1] as usize].pos;
            let v2 = verts[q[2] as usize].pos;
            let v3 = verts[q[5] as usize].pos;
            [
                (v0[0] + v1[0] + v2[0] + v3[0]) * 0.25,
                (v0[1] + v1[1] + v2[1] + v3[1]) * 0.25,
                (v0[2] + v1[2] + v2[2] + v3[2]) * 0.25,
            ]
        } else {
            let mut unique = [0u32; 6];
            let mut unique_len = 0usize;
            for &idx in &q {
                if !unique[..unique_len].contains(&idx) {
                    unique[unique_len] = idx;
                    unique_len += 1;
                }
            }
            let mut cx = 0.0_f32;
            let mut cy = 0.0_f32;
            let mut cz = 0.0_f32;
            let mut count = 0.0_f32;
            for &idx in &unique[..unique_len] {
                if let Some(v) = verts.get(idx as usize) {
                    cx += v.pos[0];
                    cy += v.pos[1];
                    cz += v.pos[2];
                    count += 1.0;
                }
            }
            if count > 0.0 {
                let inv = 1.0 / count;
                [cx * inv, cy * inv, cz * inv]
            } else {
                [0.0; 3]
            }
        };
        quads.push((centroid, q));
    }
    quads
}

/// Sorts precomputed translucent quad centroids back-to-front relative to `cam_pos` using caller
/// scratch buffers (`0` heap allocations on steady frames).
///
/// Returns `true` if the index order actually changed and must be uploaded to VRAM, or `false`
/// when the quads were already in back-to-front order (skipping index copy & GPU upload!).
pub(crate) fn sort_translucent_quads_by_camera(
    quads: &mut Vec<([f32; 3], [u32; 6])>,
    indices_out: &mut [u32],
    cam_pos: [f32; 3],
    order_scratch: &mut Vec<(f32, u32)>,
    reorder_scratch: &mut Vec<([f32; 3], [u32; 6])>,
) -> bool {
    let quad_count = quads.len().min(indices_out.len() / 6);
    if quad_count <= 1 {
        return false;
    }
    order_scratch.clear();
    order_scratch.reserve(quad_count);
    let mut prev_dist = f32::INFINITY;
    let mut already_sorted = true;
    for (i, &(c, _)) in quads.iter().take(quad_count).enumerate() {
        let dx = c[0] - cam_pos[0];
        let dy = c[1] - cam_pos[1];
        let dz = c[2] - cam_pos[2];
        let dist_sq = dx * dx + dy * dy + dz * dz;
        if dist_sq > prev_dist {
            already_sorted = false;
        }
        prev_dist = dist_sq;
        order_scratch.push((dist_sq, i as u32));
    }
    if already_sorted {
        return false;
    }
    order_scratch.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    reorder_scratch.clear();
    reorder_scratch.reserve(quad_count);
    for (slot, &(_, src_idx)) in indices_out[..quad_count * 6]
        .chunks_exact_mut(6)
        .zip(order_scratch.iter())
    {
        let entry = quads[src_idx as usize];
        slot.copy_from_slice(&entry.1);
        reorder_scratch.push(entry);
    }
    quads[..quad_count].copy_from_slice(&reorder_scratch[..quad_count]);
    true
}

#[cfg(test)]
pub(crate) fn sort_translucent_mesh_by_camera(
    verts: &[TerrainVertex],
    indices: &mut [u32],
    cam_pos: [f32; 3],
) {
    let quad_count = indices.len() / 6;
    if quad_count <= 1 || verts.is_empty() {
        return;
    }
    let mut quads = build_translucent_quad_centroids(verts, indices);
    let mut order_scratch = Vec::with_capacity(quad_count);
    let mut reorder_scratch = Vec::with_capacity(quad_count);
    let _ = sort_translucent_quads_by_camera(
        &mut quads,
        indices,
        cam_pos,
        &mut order_scratch,
        &mut reorder_scratch,
    );
}

/// Build opaque/cutout and translucent meshes for a single chunk column in `world`
/// using the fallback geometric mesher (no baked JSON models).
pub fn mesh_chunk(world: &ClientWorld, chunk_pos: ChunkPos, atlas: &BlockAtlas) -> ChunkMeshData {
    mesh_chunk_with_baked(world, chunk_pos, atlas, None)
}

/// Build opaque/cutout and translucent meshes for a single chunk column in `world`,
/// emitting real vanilla 1.8.9 baked JSON block models from `baked` for non-full-cube blocks
/// whenever available (Fancy leaves enabled by default).
pub fn mesh_chunk_with_baked(
    world: &ClientWorld,
    chunk_pos: ChunkPos,
    atlas: &BlockAtlas,
    baked: Option<&BakedBlockCache>,
) -> ChunkMeshData {
    mesh_chunk_with_options(world, chunk_pos, atlas, baked, true)
}

/// Build opaque/cutout and translucent meshes for a single chunk column in `world` with
/// explicit `fancy_leaves` graphics level (`true` = Fancy leaves rendering internal faces,
/// `false` = Fast leaves culling internal leaf faces per `BlockLeavesBase.shouldSideBeRendered`).
pub fn mesh_chunk_with_options(
    world: &ClientWorld,
    chunk_pos: ChunkPos,
    atlas: &BlockAtlas,
    baked: Option<&BakedBlockCache>,
    fancy_leaves: bool,
) -> ChunkMeshData {
    mesh_chunk_with_full_options(world, chunk_pos, atlas, baked, fancy_leaves, true)
}

/// Build opaque/cutout and translucent meshes for a single chunk column in `world` with
/// explicit `fancy_leaves` and `ao_enabled` (Smooth Lighting) graphics options
/// (`block_alternatives` enabled by default).
pub fn mesh_chunk_with_full_options(
    world: &ClientWorld,
    chunk_pos: ChunkPos,
    atlas: &BlockAtlas,
    baked: Option<&BakedBlockCache>,
    fancy_leaves: bool,
    ao_enabled: bool,
) -> ChunkMeshData {
    mesh_chunk_with_settings(
        world,
        chunk_pos,
        atlas,
        baked,
        MesherOptions {
            fancy_leaves,
            ao_enabled,
            block_alternatives: true,
            greedy_enabled: false,
        },
    )
}

/// Build opaque/cutout and translucent meshes for a single chunk column in `world` with
/// full [`MesherOptions`] (`fancy_leaves`, `ao_enabled`, `block_alternatives`).
pub fn mesh_chunk_with_settings(
    world: &ClientWorld,
    chunk_pos: ChunkPos,
    atlas: &BlockAtlas,
    baked: Option<&BakedBlockCache>,
    options: MesherOptions,
) -> ChunkMeshData {
    mesh_chunk_with_colormaps(world, chunk_pos, atlas, baked, options, None)
}

/// Build opaque/cutout and translucent meshes for a single chunk column in `world` with
/// full [`MesherOptions`] and optional 256×256 `grass.png` / `foliage.png` [`BiomeColormapBuffers`].
pub fn mesh_chunk_with_colormaps(
    world: &ClientWorld,
    chunk_pos: ChunkPos,
    atlas: &BlockAtlas,
    baked: Option<&BakedBlockCache>,
    options: MesherOptions,
    colormaps: Option<&BiomeColormapBuffers>,
) -> ChunkMeshData {
    let nh = ChunkNeighborhood::new(world, chunk_pos);
    mesh_chunk_neighborhood(nh, atlas, baked, options, colormaps)
}

/// Build opaque/cutout and translucent meshes directly from an immutable 3×3 array of chunk column
/// references (`cols[(dz + 1) * 3 + (dx + 1)]`, center at index `4`) with ZERO `ClientWorld`
/// `HashMap` overhead — used by the multi-threaded [`crate::ChunkMeshWorker`] pool.
pub fn mesh_chunk_from_columns(
    chunk_pos: ChunkPos,
    cols: [Option<&ChunkColumn>; 9],
    atlas: &BlockAtlas,
    baked: Option<&BakedBlockCache>,
    options: MesherOptions,
    colormaps: Option<&BiomeColormapBuffers>,
) -> ChunkMeshData {
    let nh = ChunkNeighborhood::from_cols(chunk_pos, cols);
    mesh_chunk_neighborhood(nh, atlas, baked, options, colormaps)
}

/// Build a single combined vertex/index mesh (opaque + translucent) for all loaded chunks in `world`.
/// Kept for `--verify` and offline tests.
pub fn mesh_world(world: &ClientWorld, atlas: &BlockAtlas) -> BuiltMesh {
    let mut vertices = Vec::with_capacity(200_000);
    let mut indices = Vec::with_capacity(300_000);

    for &cpos in world.chunks.keys() {
        let cm = mesh_chunk(world, cpos, atlas);

        if !cm.opaque_indices.is_empty() {
            let base = vertices.len() as u32;
            vertices.extend_from_slice(&cm.opaque_verts);
            indices.extend(cm.opaque_indices.iter().map(|&i| i + base));
        }

        if !cm.cutout_indices.is_empty() {
            let base = vertices.len() as u32;
            vertices.extend_from_slice(&cm.cutout_verts);
            indices.extend(cm.cutout_indices.iter().map(|&i| i + base));
        }

        if !cm.trans_indices.is_empty() {
            let base = vertices.len() as u32;
            vertices.extend_from_slice(&cm.trans_verts);
            indices.extend(cm.trans_indices.iter().map(|&i| i + base));
        }
    }

    BuiltMesh { vertices, indices }
}
