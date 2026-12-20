//! Core per-chunk `16×16×16` section meshing loop (`mesh_chunk_neighborhood`).

use valkyria_assets::{AtlasTile, BlockAtlas};
use valkyria_core::Face;
use valkyria_mesher::{BakedBlockCache, BlockNeighbors, fluid_mesh::FluidTiles};
use valkyria_world::{BlockShape, RenderLayer, TintKind, block_props, blocks};

use super::baked_models::{
    emit_baked_quads, emit_box_face_smooth, full_cube_uv_transform, should_cull_adjacent_face,
};
use super::biome::BiomeColormapBuffers;
use super::greedy::{
    MESHER_SCRATCH, classify_triangles_into_buckets, emit_smooth_quad_atom_packed,
    flush_greedy_layer, pack_greedy_cell, pack_greedy_key, quant_u8_01,
    uniform_face_color_light_packed,
};
use super::lighting_ao::{
    AO_BY_OPEN_COUNT, FLAG_IS_LEAF, FLAG_IS_WATER, FLAG_OPAQUE_ANY, FLAG_OPAQUE_FULL_CUBE,
    FastSmoothLighting, LIGHT_QUARTER_TO_UV, SectionPadCache, SectionPadView, block_flags,
    block_light_flags_lut, compute_sky_dominance, default_mesher_lightmap, tile_uv,
};
use super::special_blocks::emit_special_shape;
use super::{
    ChunkMeshData, ChunkNeighborhood, GpuQuadAtom, MAX_TERRAIN_SECTIONS, MesherOptions,
    SectionDrawMeta, SectionVisibility,
};

/// Optimal 7-bucket flush permutation mapping raw mesher face IDs
/// (`0=-Y, 1=+Y, 2=-Z, 3=+Z, 4=-X, 5=+X, 6=Unaligned`) into contiguous index slots
/// (`0=-Z, 1=-Y, 2=-X, 3=Unaligned, 4=+Y, 5=+Z, 6=+X`).
///
/// Separating opposite face pairs (`-Y/+Y`, `-Z/+Z`, `-X/+X`) across the central `Unaligned` slot
/// eliminates the alternating `1010101` octant bitmask split, cutting terrain & shadow MDI draw
/// commands by 30-45% with ZERO extra back-facing triangles!
const DIR_BUCKET_FLUSH_ORDER: [usize; 7] = [2, 0, 4, 6, 1, 3, 5];

#[inline]
fn flush_dir_buckets<T: Copy>(
    start: u32,
    buckets: &[Vec<T>; 7],
    dst: &mut Vec<T>,
    active: bool,
) -> ([u32; 8], u32) {
    let mut bounds = [start; 8];
    let mut cur = start;
    if active {
        for (slot, &raw_dir) in DIR_BUCKET_FLUSH_ORDER.iter().enumerate() {
            bounds[slot] = cur;
            let b = &buckets[raw_dir];
            if !b.is_empty() {
                dst.extend_from_slice(b);
                cur = dst.len() as u32;
            }
        }
    }
    bounds[7] = cur;
    (bounds, cur)
}

pub(super) fn mesh_chunk_neighborhood(
    nh: ChunkNeighborhood<'_>,
    atlas: &BlockAtlas,
    baked: Option<&BakedBlockCache>,
    options: MesherOptions,
    colormaps: Option<&BiomeColormapBuffers>,
) -> ChunkMeshData {
    let chunk_pos = nh.center;
    let fancy_leaves = options.fancy_leaves;
    let ao_enabled = options.ao_enabled;
    let block_alternatives = options.block_alternatives;
    let greedy_enabled = options.greedy_enabled;
    let Some(col) = nh.center_col() else {
        return ChunkMeshData::default();
    };

    let mut out = ChunkMeshData {
        opaque_verts: Vec::with_capacity(if greedy_enabled { 0 } else { 2048 }),
        opaque_indices: Vec::with_capacity(if greedy_enabled { 0 } else { 3072 }),
        cutout_verts: Vec::with_capacity(if greedy_enabled { 0 } else { 256 }),
        cutout_indices: Vec::with_capacity(if greedy_enabled { 0 } else { 384 }),
        greedy_opaque_quads: Vec::with_capacity(if greedy_enabled { 256 } else { 0 }),
        greedy_cutout_quads: Vec::with_capacity(if greedy_enabled { 64 } else { 0 }),
        greedy_trans_quads: Vec::with_capacity(if greedy_enabled { 32 } else { 0 }),
        trans_verts: Vec::with_capacity(if greedy_enabled { 0 } else { 256 }),
        trans_indices: Vec::with_capacity(if greedy_enabled { 0 } else { 384 }),
        opaque_classes: Vec::with_capacity(if greedy_enabled { 0 } else { 2048 }),
        cutout_classes: Vec::with_capacity(if greedy_enabled { 0 } else { 256 }),
        trans_classes: Vec::with_capacity(if greedy_enabled { 0 } else { 256 }),
        sections: [SectionDrawMeta::default(); MAX_TERRAIN_SECTIONS],
    };


    let base_x = chunk_pos.x * 16;
    let base_z = chunk_pos.z * 16;
    let lightmap = default_mesher_lightmap();
    let lut = block_light_flags_lut();
    let mut water_tiles_opt: Option<FluidTiles> = None;
    let mut lava_tiles_opt: Option<FluidTiles> = None;
    let mut grass_overlay_opt: Option<Option<AtlasTile>> = None;
    let baked_ptr = baked.map_or(0usize, |b| b as *const BakedBlockCache as usize);


    MESHER_SCRATCH.with(|scratch_cell| {
    let mut scratch_guard = scratch_cell.borrow_mut();
    let s = &mut *scratch_guard;
    s.reset_for_chunk(atlas, baked_ptr);
    s.biome_cache.set_chunk_origin(base_x, base_z);
    let (greedy_active, has_composited_grass) = if greedy_enabled {
        let lut_arr = s.get_or_build_atlas_lut(atlas);
        (lut_arr.tile_size > 0, lut_arr.grass_side_composited.is_some())
    } else {
        (false, false)
    };

    for (sec_idx, sec_opt) in col.sections.iter().enumerate() {
        let Some(sec) = sec_opt else { continue };
        if sec.non_air_count == 0 {
            continue;
        }
        // Ultra-fast buried solid-section short-circuit: skips light nibble unpacking, shell
        // edge/corner copies, and VisGraph completely for 100% solid underground rock sections!
        if SectionPadCache::is_completely_buried_solid(&nh, sec_idx, lut) {
            out.sections[sec_idx] = SectionDrawMeta {
                visibility: SectionVisibility::NONE,
                ..SectionDrawMeta::default()
            };
            continue;
        }
        let base_y = (sec_idx as i32) * 16;
        s.pad.populate(&nh, base_x, base_y, base_z, lut);

        let sec_vis = s.pad.compute_visibility();
        if s.pad.interior_opaque_count >= 4096 && s.pad.shell_faces_all_opaque {
            out.sections[sec_idx] = SectionDrawMeta {
                visibility: SectionVisibility::NONE,
                ..SectionDrawMeta::default()
            };
            continue;
        }
        let pad_view = SectionPadView {
            pad: &s.pad,
            nh: &nh,
        };
        let pad = &pad_view;
        let opaque_start = out.opaque_indices.len() as u32;
        let cutout_start = out.cutout_indices.len() as u32;
        let greedy_opaque_start = out.greedy_opaque_quads.len() as u32;
        let greedy_cutout_start = out.greedy_cutout_quads.len() as u32;
        let greedy_trans_start = out.greedy_trans_quads.len() as u32;
        let trans_start = out.trans_indices.len() as u32;
        for b in &mut s.opaque_dir_buckets {
            b.clear();
        }
        for b in &mut s.cutout_dir_buckets {
            b.clear();
        }
        if greedy_active {
            for e in &mut s.greedy_solid_entries {
                e.clear();
            }
            for e in &mut s.greedy_cutout_entries {
                e.clear();
            }
            for e in &mut s.greedy_trans_entries {
                e.clear();
            }
            for b in &mut s.greedy_solid_dir_buckets {
                b.clear();
            }
            for b in &mut s.greedy_cutout_dir_buckets {
                b.clear();
            }
            for b in &mut s.greedy_trans_dir_buckets {
                b.clear();
            }
        }

        let mut min_lx = 16i32;
        let mut min_ly = 16i32;
        let mut min_lz = 16i32;
        let mut max_lx = -1i32;
        let mut max_ly = -1i32;
        let mut max_lz = -1i32;

        for ly in 0..16 {
            let py = ly + 1;
            let sy_base = ly << 8;
            let py_base = py * 324;
            for lz in 0..16 {
                let row_na = s.pad.non_air_rows[ly][lz];
                if row_na == 0 {
                    continue;
                }
                let pz = lz + 1;
                let row_op = s.pad.opaque_rows[py][pz];
                let row_op_in = row_op & 0x0001_FFFE;
                // 16-block parallel bitmask face exposure test:
                // skips entire buried interior rows in 6 bitwise ops and yields the exact
                // 6-bit exposed-face mask per opaque block!
                let exp_down = row_op_in & !s.pad.opaque_rows[py - 1][pz];
                let exp_up = row_op_in & !s.pad.opaque_rows[py + 1][pz];
                let exp_north = row_op_in & !s.pad.opaque_rows[py][pz - 1];
                let exp_south = row_op_in & !s.pad.opaque_rows[py][pz + 1];
                let exp_west = row_op_in & !(row_op << 1);
                let exp_east = row_op_in & !(row_op >> 1);
                let any_exp_op = exp_down | exp_up | exp_north | exp_south | exp_west | exp_east;
                let mut active = any_exp_op | (row_na & !row_op_in);
                if active == 0 {
                    continue;
                }
                let sy_row = sy_base | (lz << 4);
                let py_row = py_base + pz * 18 + 1;
                while active != 0 {
                    let px = active.trailing_zeros() as usize;
                    active &= active - 1;
                    let lx = px - 1;
                    let state = sec.states[sy_row | lx];
                    let self_idx = py_row + lx;
                    let props = block_props(state);
                    if props.shape == BlockShape::Empty {
                        continue;
                    }

                    let wx = base_x + lx as i32;
                    let wy = base_y + ly as i32;
                    let wz = base_z + lz as i32;
                    let x = wx as f32;
                    let y = wy as f32;
                    let z = wz as f32;
                    let meta = blocks::meta(state);

                    // Exact vanilla 1.8.9 `Block.getBlockLayer()`:
                    // - Fast Leaves (`!fancy_leaves`, IDs 18/161) render on `Solid` (no alpha discard -> no hollow black holes!)
                    // - Fancy Leaves & cutout foliage/torches/glass render on `Cutout` (`texel.a < 0.1` discard)
                    // - Grass block side overlays emit into `cutout_*` (alpha-masked over solid dirt).
                    let is_fast_leaves = !fancy_leaves && matches!(props.id, 18 | 161);
                    let is_cutout = matches!(props.layer, RenderLayer::Cutout) && !is_fast_leaves;

                    // Skip terrain geometry for TileEntity-rendered blocks (Chests, Signs, Skulls,
                    // Banners, and End Portal) so they never Z-fight with the live 3D TESR pass.
                    if matches!(props.id, 54 | 63 | 68 | 119 | 130 | 144 | 146 | 176 | 177) {
                        continue;
                    }

                    let prev_op_v = out.opaque_verts.len();
                    let prev_cut_v = out.cutout_verts.len();
                    let prev_tr_v = out.trans_verts.len();
                    let mut emitted_greedy = false;

                    if let Some(cache) = baked
                        && !props.opaque
                        && props.shape != BlockShape::Liquid
                        && !matches!(props.id, 18 | 20 | 52 | 79 | 89 | 95 | 161 | 169)
                    {
                        let mut nb = BlockNeighbors {
                            north: s.pad.states[self_idx - 18],
                            south: s.pad.states[self_idx + 18],
                            west: s.pad.states[self_idx - 1],
                            east: s.pad.states[self_idx + 1],
                            below: s.pad.states[self_idx - 324],
                            above: s.pad.states[self_idx + 324],
                            ..Default::default()
                        };
                        if props.id == 55 {
                            nb.north_up = s.pad.states[self_idx + 324 - 18];
                            nb.south_up = s.pad.states[self_idx + 324 + 18];
                            nb.west_up = s.pad.states[self_idx + 324 - 1];
                            nb.east_up = s.pad.states[self_idx + 324 + 1];
                            nb.north_down = s.pad.states[self_idx - 324 - 18];
                            nb.south_down = s.pad.states[self_idx - 324 + 18];
                            nb.west_down = s.pad.states[self_idx - 324 - 1];
                            nb.east_down = s.pad.states[self_idx - 324 + 1];
                        }
                        let baked_quads_opt = if props.id == 140
                            && let Some(&(pot_item_id, pot_meta)) =
                                col.flower_pots.get(&[lx as u8, wy as u8, lz as u8])
                        {
                            let var = valkyria_mesher::flower_pot_variant_from_te(
                                pot_item_id,
                                pot_meta as u16,
                            );
                            cache.get("flower_pot", var)
                        } else {
                            cache.get_for_state_full_at_with_alternatives(
                                state,
                                &nb,
                                wx,
                                wy,
                                wz,
                                block_alternatives,
                            )
                        };
                        if let Some(quads) = baked_quads_opt {
                            match props.layer {
                                RenderLayer::Translucent => {
                                    emit_baked_quads(
                                        pad,
                                        &mut s.biome_cache,
                                        &mut s.baked_tile_cache,
                                        lx,
                                        ly,
                                        lz,
                                        wx,
                                        wy,
                                        wz,
                                        state,
                                        props,
                                        quads,
                                        atlas,
                                        lut,
                                        lightmap,
                                        colormaps,
                                        fancy_leaves,
                                        ao_enabled,
                                        &mut out.trans_verts,
                                        &mut out.trans_indices,
                                    );
                                }
                                RenderLayer::Cutout if !is_fast_leaves => {
                                    s.unclassified_idx.clear();
                                    emit_baked_quads(
                                        pad,
                                        &mut s.biome_cache,
                                        &mut s.baked_tile_cache,
                                        lx,
                                        ly,
                                        lz,
                                        wx,
                                        wy,
                                        wz,
                                        state,
                                        props,
                                        quads,
                                        atlas,
                                        lut,
                                        lightmap,
                                        colormaps,
                                        fancy_leaves,
                                        ao_enabled,
                                        &mut out.cutout_verts,
                                        &mut s.unclassified_idx,
                                    );
                                    if !s.unclassified_idx.is_empty() {
                                        classify_triangles_into_buckets(
                                            &out.cutout_verts,
                                            &s.unclassified_idx,
                                            &mut s.cutout_dir_buckets,
                                        );
                                    }
                                }
                                RenderLayer::Solid | RenderLayer::Cutout => {
                                    s.unclassified_idx.clear();
                                    emit_baked_quads(
                                        pad,
                                        &mut s.biome_cache,
                                        &mut s.baked_tile_cache,
                                        lx,
                                        ly,
                                        lz,
                                        wx,
                                        wy,
                                        wz,
                                        state,
                                        props,
                                        quads,
                                        atlas,
                                        lut,
                                        lightmap,
                                        colormaps,
                                        fancy_leaves,
                                        ao_enabled,
                                        &mut out.opaque_verts,
                                        &mut s.unclassified_idx,
                                    );
                                    if !s.unclassified_idx.is_empty() {
                                        classify_triangles_into_buckets(
                                            &out.opaque_verts,
                                            &s.unclassified_idx,
                                            &mut s.opaque_dir_buckets,
                                        );
                                    }
                                }
                            }
                            if out.opaque_verts.len() != prev_op_v
                                || out.cutout_verts.len() != prev_cut_v
                                || out.trans_verts.len() != prev_tr_v
                            {
                                let cls = crate::shaderpack::block_class::from_block_id(props.id);
                                if out.opaque_verts.len() > prev_op_v {
                                    out.opaque_classes.resize(out.opaque_verts.len(), cls);
                                }
                                if out.cutout_verts.len() > prev_cut_v {
                                    out.cutout_classes.resize(out.cutout_verts.len(), cls);
                                }
                                if out.trans_verts.len() > prev_tr_v {
                                    out.trans_classes.resize(out.trans_verts.len(), cls);
                                }
                                min_lx = min_lx.min(lx as i32);
                                min_ly = min_ly.min(ly as i32);
                                min_lz = min_lz.min(lz as i32);
                                max_lx = max_lx.max(lx as i32);
                                max_ly = max_ly.max(ly as i32);
                                max_lz = max_lz.max(lz as i32);
                            }
                            continue;
                        }
                    }

                    match props.shape {
                        BlockShape::Empty => {}

                        BlockShape::FullCube => {
                            let emission = props.light_emission as f32;
                            let is_snowy_ground = (props.id == 2
                                || props.id == 110
                                || (props.id == 3 && meta == 2))
                                && matches!(
                                    blocks::block_id(s.pad.states[self_idx + 324]),
                                    78 | 80
                                );
                            const FACE_STRIDES: [(Face, isize, isize, isize, isize); 6] = [
                                (Face::Down, -324, 0, -1, 0),
                                (Face::Up, 324, 0, 1, 0),
                                (Face::North, -18, 0, 0, -1),
                                (Face::South, 18, 0, 0, 1),
                                (Face::West, -1, -1, 0, 0),
                                (Face::East, 1, 1, 0, 0),
                            ];
                            let mut fm: u8 = if props.opaque {
                                (((exp_down >> px) & 1)
                                    | (((exp_up >> px) & 1) << 1)
                                    | (((exp_north >> px) & 1) << 2)
                                    | (((exp_south >> px) & 1) << 3)
                                    | (((exp_west >> px) & 1) << 4)
                                    | (((exp_east >> px) & 1) << 5)) as u8
                            } else {
                                0x3F
                            };
                            while fm != 0 {
                                let dir_bucket = fm.trailing_zeros() as usize;
                                fm &= fm - 1;
                                let (face, stride, fdx, fdy, fdz) = FACE_STRIDES[dir_bucket];
                                let n_idx = (self_idx as isize + stride) as usize;
                                if props.opaque {
                                    let n_state = s.pad.states[n_idx];
                                    if n_state != blocks::AIR {
                                        let n_flags = block_flags(lut, n_state);
                                        if (n_flags & FLAG_OPAQUE_ANY) != 0
                                            || (!fancy_leaves && (n_flags & FLAG_IS_LEAF) != 0)
                                        {
                                            continue;
                                        }
                                    }
                                } else {
                                    let n_state = s.pad.states[n_idx];
                                    let n_props = block_props(n_state);
                                    if should_cull_adjacent_face(
                                        state,
                                        props,
                                        face,
                                        n_state,
                                        n_props,
                                        fancy_leaves,
                                    ) {
                                        continue;
                                    }
                                    // OptiFine/Sodium-style 2-deep Smart Leaves culling:
                                    // Keep outer canopy faces (touching air) AND 1-block-deep inner
                                    // leaf faces (visible right through outer leaf holes) for rich
                                    // 3D Fancy transparency, while culling deep-interior leaf faces
                                    // buried behind 2+ layers of leaves or opaque blocks — slashing
                                    // giant spruce/forest leaf triangles & `discard` overdraw!
                                    if fancy_leaves
                                        && matches!(props.id, 18 | 161)
                                        && matches!(n_props.id, 18 | 161)
                                    {
                                        let px2 = lx as isize + 1 + fdx * 2;
                                        let py2 = ly as isize + 1 + fdy * 2;
                                        let pz2 = lz as isize + 1 + fdz * 2;
                                        let n2_state = if (0..=17).contains(&px2)
                                            && (0..=17).contains(&py2)
                                            && (0..=17).contains(&pz2)
                                        {
                                            let n2_idx = (py2 as usize) * 324
                                                + (pz2 as usize) * 18
                                                + (px2 as usize);
                                            s.pad.states[n2_idx]
                                        } else {
                                            pad.nh.get_block(
                                                wx + (fdx as i32) * 2,
                                                wy + (fdy as i32) * 2,
                                                wz + (fdz as i32) * 2,
                                            )
                                        };
                                        if (block_flags(lut, n2_state)
                                            & (FLAG_OPAQUE_ANY | FLAG_IS_LEAF))
                                            != 0
                                        {
                                            continue;
                                        }
                                    }
                                }

                                let is_side = dir_bucket >= 2;
                                // Snow-covered grass, mycelium and podzol share the
                                // untinted grass_snowed model, including its top face.
                                let snowy_top = is_snowy_ground && face == Face::Up;
                                let texture_state = if snowy_top { 2 << 4 } else { state };
                                let (tile, tint_kind, cached_arr_layer) = if greedy_active {
                                    let atlas_lut = s.cached_atlas_lut.as_ref().map(|(_, l)| l);
                                    s.tile_cache.get_full_cube_with_layer(
                                        atlas,
                                        atlas_lut,
                                        texture_state,
                                        face,
                                        is_side && is_snowy_ground,
                                    )
                                } else {
                                    let (t, tk) = s.tile_cache.get_full_cube(
                                        atlas,
                                        texture_state,
                                        face,
                                        is_side && is_snowy_ground,
                                    );
                                    (t, tk, u16::MAX)
                                };
                                let tint_kind = if snowy_top { TintKind::None } else { tint_kind };
                                let tint = s.biome_cache.get_block_tint(
                                    pad.nh, lx, lz, wx, wy, wz, state, tint_kind, colormaps,
                                );
                                // Exact vanilla `BlockModelRenderer.renderModel` (`BlockModelRenderer.java:29, 214-272`):
                                // when AO is disabled OR `block.getLightValue() != 0`, use flat per-face
                                // neighbor light (`renderModelStandard`) instead of 4-corner smooth AO light!
                                let smooth_packed = if !ao_enabled || emission > 0.0 {
                                    let n_state = s.pad.states[n_idx];
                                    let (n_bl, n_sl) = s.pad.sample_pad_block_and_sky(
                                        pad.nh,
                                        (lx as isize + 1 + fdx) as usize,
                                        (ly as isize + 1 + fdy) as usize,
                                        (lz as isize + 1 + fdz) as usize,
                                        n_idx,
                                        block_flags(lut, n_state),
                                    );
                                    let eff_bl_60 = u16::from(n_bl.max(props.light_emission).min(15)) << 2;
                                    let eff_sl_60 = u16::from(n_sl.min(15)) << 2;
                                    let c15 = eff_bl_60 | (eff_sl_60 << 6) | (4u16 << 12);
                                    let f_shade = match face {
                                        Face::Up => 1.0,
                                        Face::Down => 0.5,
                                        Face::North | Face::South => 0.8,
                                        Face::West | Face::East => 0.6,
                                    };
                                    FastSmoothLighting {
                                        corners_15: [c15; 4],
                                        face_shade: f_shade,
                                        flip_quad: false,
                                        is_uniform: true,
                                    }
                                } else {
                                    s.pad.compute_face_smooth_lighting_fast(
                                        pad.nh, lx, ly, lz, face, true, lut, lightmap,
                                    )
                                };
                                let (uv_rot_steps, flip_uv_u) = full_cube_uv_transform(
                                    state,
                                    face,
                                    wx,
                                    wy,
                                    wz,
                                    is_snowy_ground,
                                    block_alternatives,
                                );

                                // Direct directional bucket emission into the 8× Anisotropic
                                // `Texture2DArray` (`terrain_array.wgsl`):
                                // - Solid FullCubes + Fast Leaves -> `greedy_opaque`
                                // - Grass block sides (`id 2`, non-snowy) -> single-pass composited
                                //   into `greedy_opaque` (`texel.a` = grass overlay mask, `color_shade.w`
                                //   = untinted dirt shade) -> ZERO Z-fighting & -75% cutout draws!
                                // - Fancy Leaves (`18 | 161`) -> `greedy_cutout` (`CUTOUT_MIPPED`)
                                // - Non-mipped Cutout FullCubes (Glass `20`, Mob Spawner `52`) stay
                                //   on the unmipped `cutout` 2D atlas so 1px glass borders stay crisp.
                                let is_cutout_mipped_leaf =
                                    matches!(props.id, 18 | 161) && !is_fast_leaves;
                                let greedy_layer_ok = !matches!(props.layer, RenderLayer::Translucent)
                                    && (!is_cutout || is_cutout_mipped_leaf);
                                let mut pushed_greedy = false;
                                let mut composited_grass_side_emitted = false;
                                if greedy_active && greedy_layer_ok {
                                    let arr_layer = cached_arr_layer;
                                    if arr_layer != u16::MAX {
                                        let use_composited_grass = props.id == 2
                                            && is_side
                                            && !is_snowy_ground
                                            && !is_cutout
                                            && has_composited_grass;
                                        let eff_tint = if use_composited_grass {
                                            s.biome_cache.get_block_tint(
                                                pad.nh,
                                                lx,
                                                lz,
                                                wx,
                                                wy,
                                                wz,
                                                state,
                                                TintKind::Grass,
                                                colormaps,
                                            )
                                        } else {
                                            tint
                                        };
                                        let c0 = smooth_packed.corners_15[0];
                                        let s0 = AO_BY_OPEN_COUNT[(c0 >> 12) as usize]
                                            * smooth_packed.face_shade;
                                        let uniform_packed = if smooth_packed.is_uniform {
                                            Some((
                                                [
                                                    quant_u8_01(eff_tint[0] * s0),
                                                    quant_u8_01(eff_tint[1] * s0),
                                                    quant_u8_01(eff_tint[2] * s0),
                                                ],
                                                [
                                                    ((c0 & 0x3F) as u8) << 2,
                                                    (((c0 >> 6) & 0x3F) as u8) << 2,
                                                ],
                                            ))
                                        } else {
                                            let ao0 = c0 >> 12;
                                            let shade_uniform = !use_composited_grass
                                                || (ao0 == (smooth_packed.corners_15[1] >> 12)
                                                    && ao0 == (smooth_packed.corners_15[2] >> 12)
                                                    && ao0 == (smooth_packed.corners_15[3] >> 12));
                                            if shade_uniform {
                                                uniform_face_color_light_packed(
                                                    eff_tint,
                                                    smooth_packed.face_shade,
                                                    smooth_packed.corners_15,
                                                )
                                            } else {
                                                None
                                            }
                                        };
                                        if let Some((rgb, light_240)) = uniform_packed {
                                            let (key_rgb, shade_only) = if use_composited_grass {
                                                // Pack pure un-shaded biome grass tint into RGB +
                                                // uniform shade into A so `terrain_array.wgsl`
                                                // passes grass tint as a `@interpolate(flat)` u32!
                                                (
                                                    [
                                                        quant_u8_01(eff_tint[0]),
                                                        quant_u8_01(eff_tint[1]),
                                                        quant_u8_01(eff_tint[2]),
                                                    ],
                                                    quant_u8_01(s0).max(1),
                                                )
                                            } else {
                                                (rgb, 0)
                                            };
                                            let key = pack_greedy_key(
                                                arr_layer,
                                                uv_rot_steps,
                                                flip_uv_u,
                                                key_rgb,
                                                light_240,
                                                shade_only,
                                            );
                                            let cell = pack_greedy_cell(face, lx, ly, lz);
                                            if is_cutout_mipped_leaf {
                                                s.greedy_cutout_entries[dir_bucket]
                                                    .push((cell, key));
                                            } else {
                                                s.greedy_solid_entries[dir_bucket]
                                                    .push((cell, key));
                                            }
                                        } else {
                                            let gquads = if is_cutout_mipped_leaf {
                                                &mut s.greedy_cutout_dir_buckets[dir_bucket]
                                            } else {
                                                &mut s.greedy_solid_dir_buckets[dir_bucket]
                                            };
                                            emit_smooth_quad_atom_packed(
                                                gquads,
                                                dir_bucket,
                                                lx,
                                                ly,
                                                lz,
                                                arr_layer,
                                                uv_rot_steps,
                                                flip_uv_u,
                                                eff_tint,
                                                smooth_packed.corners_15,
                                                use_composited_grass,
                                                smooth_packed.flip_quad,
                                            );
                                        }
                                        pushed_greedy = true;
                                        emitted_greedy = true;
                                        composited_grass_side_emitted = use_composited_grass;
                                    }
                                }
                                if !pushed_greedy {
                                    let (vertex_shade, vertex_light_uv, vertex_sky_dom) =
                                        if smooth_packed.is_uniform {
                                            let c0 = smooth_packed.corners_15[0];
                                            let bl60 = (c0 & 0x3F) as usize;
                                            let sl60 = ((c0 >> 6) & 0x3F) as usize;
                                            let sh = AO_BY_OPEN_COUNT[(c0 >> 12) as usize]
                                                * smooth_packed.face_shade;
                                            let luv = [
                                                LIGHT_QUARTER_TO_UV[bl60],
                                                LIGHT_QUARTER_TO_UV[sl60],
                                            ];
                                            let sd = compute_sky_dominance(
                                                (sl60 as f32) * 0.25,
                                                (bl60 as f32) * 0.25,
                                            );
                                            ([sh; 4], [luv; 4], [sd; 4])
                                        } else {
                                            let mut vs = [0.0f32; 4];
                                            let mut vluv = [[0.0f32; 2]; 4];
                                            let mut vsd = [0.0f32; 4];
                                            for i in 0..4 {
                                                let ci = smooth_packed.corners_15[i];
                                                let bl60 = (ci & 0x3F) as usize;
                                                let sl60 = ((ci >> 6) & 0x3F) as usize;
                                                vs[i] = AO_BY_OPEN_COUNT[(ci >> 12) as usize]
                                                    * smooth_packed.face_shade;
                                                vluv[i] = [
                                                    LIGHT_QUARTER_TO_UV[bl60],
                                                    LIGHT_QUARTER_TO_UV[sl60],
                                                ];
                                                vsd[i] = compute_sky_dominance(
                                                    (sl60 as f32) * 0.25,
                                                    (bl60 as f32) * 0.25,
                                                );
                                            }
                                            (vs, vluv, vsd)
                                        };
                                    let flip_quad = smooth_packed.flip_quad;
                                    let (verts, indices) = match props.layer {
                                        RenderLayer::Translucent => {
                                            (&mut out.trans_verts, &mut out.trans_indices)
                                        }
                                        RenderLayer::Cutout if !is_fast_leaves => (
                                            &mut out.cutout_verts,
                                            &mut s.cutout_dir_buckets[dir_bucket],
                                        ),
                                        RenderLayer::Solid | RenderLayer::Cutout => (
                                            &mut out.opaque_verts,
                                            &mut s.opaque_dir_buckets[dir_bucket],
                                        ),
                                    };
                                    emit_box_face_smooth(
                                        verts,
                                        indices,
                                        face,
                                        [x, y, z],
                                        [x + 1.0, y + 1.0, z + 1.0],
                                        tile_uv(tile),
                                        uv_rot_steps,
                                        flip_uv_u,
                                        tint,
                                        vertex_shade,
                                        vertex_light_uv,
                                        vertex_sky_dom,
                                        flip_quad,
                                    );
                                }

                                // Vanilla 1.8.9 biome-tinted grass side overlay (skipped when already
                                // single-pass composited into `greedy_opaque`!).
                                if props.id == 2
                                    && is_side
                                    && !is_snowy_ground
                                    && !is_cutout
                                    && !composited_grass_side_emitted
                                    && let Some(overlay_tile) = *grass_overlay_opt.get_or_insert_with(
                                        || {
                                            atlas
                                                .get_opt("grass_side_overlay")
                                                .or_else(|| atlas.get_opt("grass_block_side_overlay"))
                                        },
                                    )
                                {
                                    let grass_tint = s.biome_cache.get_block_tint(
                                        pad.nh,
                                        lx,
                                        lz,
                                        wx,
                                        wy,
                                        wz,
                                        state,
                                        TintKind::Grass,
                                        colormaps,
                                    );
                                    let mut pushed_overlay_greedy = false;
                                    if greedy_active {
                                        let arr_layer = s
                                            .cached_atlas_lut
                                            .as_ref()
                                            .map_or(u16::MAX, |(_, lut)| {
                                                lut.layer_for_tile(overlay_tile.tile_index)
                                            });
                                        if arr_layer != u16::MAX {
                                            if let Some((rgb, light_240)) =
                                                uniform_face_color_light_packed(
                                                    grass_tint,
                                                    smooth_packed.face_shade,
                                                    smooth_packed.corners_15,
                                                )
                                            {
                                                let key = pack_greedy_key(
                                                    arr_layer, 0, false, rgb, light_240, 0,
                                                );
                                                let cell = pack_greedy_cell(face, lx, ly, lz);
                                                s.greedy_cutout_entries[dir_bucket]
                                                    .push((cell, key));
                                            } else {
                                                emit_smooth_quad_atom_packed(
                                                    &mut s.greedy_cutout_dir_buckets[dir_bucket],
                                                    dir_bucket,
                                                    lx,
                                                    ly,
                                                    lz,
                                                    arr_layer,
                                                    0,
                                                    false,
                                                    grass_tint,
                                                    smooth_packed.corners_15,
                                                    false,
                                                    smooth_packed.flip_quad,
                                                );
                                            }
                                            pushed_overlay_greedy = true;
                                            emitted_greedy = true;
                                        }
                                    }
                                    if !pushed_overlay_greedy {
                                        let (vertex_shade, vertex_light_uv, vertex_sky_dom) =
                                            if smooth_packed.is_uniform {
                                                let c0 = smooth_packed.corners_15[0];
                                                let bl60 = (c0 & 0x3F) as usize;
                                                let sl60 = ((c0 >> 6) & 0x3F) as usize;
                                                let sh = AO_BY_OPEN_COUNT[(c0 >> 12) as usize]
                                                    * smooth_packed.face_shade;
                                                let luv = [
                                                    LIGHT_QUARTER_TO_UV[bl60],
                                                    LIGHT_QUARTER_TO_UV[sl60],
                                                ];
                                                let sd = compute_sky_dominance(
                                                    (sl60 as f32) * 0.25,
                                                    (bl60 as f32) * 0.25,
                                                );
                                                ([sh; 4], [luv; 4], [sd; 4])
                                            } else {
                                                let mut vs = [0.0f32; 4];
                                                let mut vluv = [[0.0f32; 2]; 4];
                                                let mut vsd = [0.0f32; 4];
                                                for i in 0..4 {
                                                    let ci = smooth_packed.corners_15[i];
                                                    let bl60 = (ci & 0x3F) as usize;
                                                    let sl60 = ((ci >> 6) & 0x3F) as usize;
                                                    vs[i] = AO_BY_OPEN_COUNT[(ci >> 12) as usize]
                                                        * smooth_packed.face_shade;
                                                    vluv[i] = [
                                                        LIGHT_QUARTER_TO_UV[bl60],
                                                        LIGHT_QUARTER_TO_UV[sl60],
                                                    ];
                                                    vsd[i] = compute_sky_dominance(
                                                        (sl60 as f32) * 0.25,
                                                        (bl60 as f32) * 0.25,
                                                    );
                                                }
                                                (vs, vluv, vsd)
                                            };
                                        emit_box_face_smooth(
                                            &mut out.cutout_verts,
                                            &mut s.cutout_dir_buckets[dir_bucket],
                                            face,
                                            [x, y, z],
                                            [x + 1.0, y + 1.0, z + 1.0],
                                            tile_uv(overlay_tile),
                                            0,
                                            false,
                                            grass_tint,
                                            vertex_shade,
                                            vertex_light_uv,
                                            vertex_sky_dom,
                                            smooth_packed.flip_quad,
                                        );
                                    }
                                }
                            }
                        }

                        _ => {
                            // Fast L1 buried-water skip & lossless flat-still-water 2D greedy merging
                            // (`16×16` ocean surface collapses from 1,024 tris -> 2-4 `GpuQuadAtom`s
                            // with directional underside culling!).
                            let mut handled_greedy_water = false;
                            if props.shape == BlockShape::Liquid && matches!(props.id, 8 | 9) {
                                let cull_mask = FLAG_IS_WATER
                                    | FLAG_OPAQUE_FULL_CUBE
                                    | if !fancy_leaves { FLAG_IS_LEAF } else { 0 };
                                let culls_water =
                                    |st: u16| (block_flags(lut, st) & cull_mask) != 0;
                                let above = s.pad.states[self_idx + 324];
                                let below = s.pad.states[self_idx - 324];
                                let north = s.pad.states[self_idx - 18];
                                let south = s.pad.states[self_idx + 18];
                                let west = s.pad.states[self_idx - 1];
                                let east = s.pad.states[self_idx + 1];
                                let above_flags = block_flags(lut, above);
                                let above_is_water = (above_flags & FLAG_IS_WATER) != 0;
                                if above_is_water
                                    && culls_water(below)
                                    && culls_water(north)
                                    && culls_water(south)
                                    && culls_water(west)
                                    && culls_water(east)
                                {
                                    continue;
                                }
                                if greedy_active
                                    && meta == 0
                                    && !above_is_water
                                    && culls_water(below)
                                {
                                    let flat_side = |st: u16| -> bool {
                                        let f = block_flags(lut, st);
                                        ((f & FLAG_IS_WATER) != 0 && (st & 0x0F) == 0)
                                            || (f & FLAG_OPAQUE_FULL_CUBE) != 0
                                            || (!fancy_leaves && (f & FLAG_IS_LEAF) != 0)
                                    };
                                    let flat_diag = |st: u16| -> bool {
                                        let f = block_flags(lut, st);
                                        ((f & FLAG_IS_WATER) != 0 && (st & 0x0F) == 0)
                                            || (f & FLAG_OPAQUE_FULL_CUBE) != 0
                                    };
                                    if flat_side(north)
                                        && flat_side(south)
                                        && flat_side(west)
                                        && flat_side(east)
                                        && flat_diag(s.pad.states[self_idx - 19])
                                        && flat_diag(s.pad.states[self_idx - 17])
                                        && flat_diag(s.pad.states[self_idx + 17])
                                        && flat_diag(s.pad.states[self_idx + 19])
                                    {
                                        let up_base = self_idx + 324;
                                        let mut any_water_above = false;
                                        let mut emit_underside = false;
                                        for off in [-19isize, -18, -17, -1, 0, 1, 17, 18, 19] {
                                            let st = s.pad.states[(up_base as isize + off) as usize];
                                            let f = block_flags(lut, st);
                                            if (f & FLAG_IS_WATER) != 0 {
                                                any_water_above = true;
                                                break;
                                            }
                                            if (f & (FLAG_OPAQUE_FULL_CUBE | FLAG_IS_LEAF)) == 0 {
                                                emit_underside = true;
                                            }
                                        }
                                        if !any_water_above {
                                            let wt = *water_tiles_opt.get_or_insert_with(|| {
                                                FluidTiles::from_atlas(
                                                    atlas,
                                                    valkyria_mesher::fluid_mesh::FluidKind::Water,
                                                )
                                            });
                                            let arr_layer = s
                                                .cached_atlas_lut
                                                .as_ref()
                                                .filter(|(_, lut)| lut.water_still_no_alpha_holes)
                                                .map_or(u16::MAX, |(_, lut)| {
                                                    lut.layer_for_tile(wt.still.tile_index)
                                                });
                                            if arr_layer != u16::MAX {
                                                let l0 = s.pad.light[self_idx];
                                                let l1 = s.pad.light[self_idx + 324];
                                                let em1 = ((above_flags >> 4) & 0x0F) as u8;
                                                let bl = (l0 & 0x0F).max((l1 & 0x0F).max(em1)).min(15);
                                                let sl = (l0 >> 4).max(l1 >> 4).min(15);
                                                let wtint = s.biome_cache.get_water_tint(
                                                    pad.nh, lx, lz, wx, wz,
                                                );
                                                let rgb = [
                                                    quant_u8_01(wtint[0]),
                                                    quant_u8_01(wtint[1]),
                                                    quant_u8_01(wtint[2]),
                                                ];
                                                let key = pack_greedy_key(
                                                    arr_layer,
                                                    0,
                                                    false,
                                                    rgb,
                                                    [bl * 16, sl * 16],
                                                    0,
                                                );
                                                s.greedy_trans_entries[1].push((
                                                    pack_greedy_cell(Face::Up, lx, ly, lz),
                                                    key,
                                                ));
                                                if emit_underside {
                                                    s.greedy_trans_entries[0].push((
                                                        pack_greedy_cell(Face::Down, lx, ly, lz),
                                                        key,
                                                    ));
                                                }
                                                emitted_greedy = true;
                                                handled_greedy_water = true;
                                            }
                                        }
                                    }
                                }
                            }
                            if !handled_greedy_water {
                            let target_kind: u8 = match props.layer {
                                RenderLayer::Translucent => 2,
                                RenderLayer::Cutout if !is_fast_leaves => 1,
                                RenderLayer::Solid | RenderLayer::Cutout => 0,
                            };
                            if target_kind != 2 {
                                s.unclassified_idx.clear();
                            }
                            {
                            let (verts, indices) = match target_kind {
                                2 => (&mut out.trans_verts, &mut out.trans_indices),
                                1 => (&mut out.cutout_verts, &mut s.unclassified_idx),
                                _ => (&mut out.opaque_verts, &mut s.unclassified_idx),
                            };
                            emit_special_shape(
                                pad,
                                &mut s.tile_cache,
                                &mut s.biome_cache,
                                &mut s.fluid_verts,
                                &mut s.fluid_light,
                                &mut s.fluid_idx,
                                &mut water_tiles_opt,
                                &mut lava_tiles_opt,
                                atlas,
                                lut,
                                lightmap,
                                colormaps,
                                fancy_leaves,
                                ao_enabled,
                                lx,
                                ly,
                                lz,
                                self_idx,
                                wx,
                                wy,
                                wz,
                                state,
                                meta,
                                props,
                                verts,
                                indices,
                            );
                            }
                            if target_kind == 0 && !s.unclassified_idx.is_empty() {
                                classify_triangles_into_buckets(
                                    &out.opaque_verts,
                                    &s.unclassified_idx,
                                    &mut s.opaque_dir_buckets,
                                );
                            } else if target_kind == 1 && !s.unclassified_idx.is_empty() {
                                classify_triangles_into_buckets(
                                    &out.cutout_verts,
                                    &s.unclassified_idx,
                                    &mut s.cutout_dir_buckets,
                                );
                            }
                            }
                        }
                    }

                    let emitted_fallback = out.opaque_verts.len() != prev_op_v
                        || out.cutout_verts.len() != prev_cut_v
                        || out.trans_verts.len() != prev_tr_v;
                    if emitted_greedy || emitted_fallback {
                        if emitted_fallback {
                            let cls = crate::shaderpack::block_class::from_block_id(props.id);
                            if out.opaque_verts.len() > prev_op_v {
                                out.opaque_classes.resize(out.opaque_verts.len(), cls);
                            }
                            if out.cutout_verts.len() > prev_cut_v {
                                out.cutout_classes.resize(out.cutout_verts.len(), cls);
                            }
                            if out.trans_verts.len() > prev_tr_v {
                                out.trans_classes.resize(out.trans_verts.len(), cls);
                            }
                        }
                        min_lx = min_lx.min(lx as i32);
                        min_ly = min_ly.min(ly as i32);
                        min_lz = min_lz.min(lz as i32);
                        max_lx = max_lx.max(lx as i32);
                        max_ly = max_ly.max(ly as i32);
                        max_lz = max_lz.max(lz as i32);
                    }
                }
            }
        }

        if greedy_active {
            flush_greedy_layer(
                &mut s.greedy_solid_entries,
                &mut s.greedy_slice_entries,
                &mut s.greedy_grid,
                &mut s.smooth_u_tail,
                &mut s.smooth_v_tail,
                &mut s.smooth_gen,
                &mut s.greedy_solid_dir_buckets,
            );
            flush_greedy_layer(
                &mut s.greedy_cutout_entries,
                &mut s.greedy_slice_entries,
                &mut s.greedy_grid,
                &mut s.smooth_u_tail,
                &mut s.smooth_v_tail,
                &mut s.smooth_gen,
                &mut s.greedy_cutout_dir_buckets,
            );
            flush_greedy_layer(
                &mut s.greedy_trans_entries,
                &mut s.greedy_slice_entries,
                &mut s.greedy_grid,
                &mut s.smooth_u_tail,
                &mut s.smooth_v_tail,
                &mut s.smooth_gen,
                &mut s.greedy_trans_dir_buckets,
            );
        }


        let (opaque_dir_bounds, opaque_end) = flush_dir_buckets(
            opaque_start,
            &s.opaque_dir_buckets,
            &mut out.opaque_indices,
            true,
        );
        let (cutout_dir_bounds, cutout_end) = flush_dir_buckets(
            cutout_start,
            &s.cutout_dir_buckets,
            &mut out.cutout_indices,
            true,
        );
        let (greedy_opaque_dir_bounds, greedy_opaque_end) = flush_dir_buckets::<GpuQuadAtom>(
            greedy_opaque_start,
            &s.greedy_solid_dir_buckets,
            &mut out.greedy_opaque_quads,
            greedy_active,
        );
        let (greedy_cutout_dir_bounds, greedy_cutout_end) = flush_dir_buckets::<GpuQuadAtom>(
            greedy_cutout_start,
            &s.greedy_cutout_dir_buckets,
            &mut out.greedy_cutout_quads,
            greedy_active,
        );
        let (greedy_trans_dir_bounds, greedy_trans_end) = flush_dir_buckets::<GpuQuadAtom>(
            greedy_trans_start,
            &s.greedy_trans_dir_buckets,
            &mut out.greedy_trans_quads,
            greedy_active,
        );

        let trans_end = out.trans_indices.len() as u32;
        let has_geometry = opaque_end > opaque_start
            || cutout_end > cutout_start
            || greedy_opaque_end > greedy_opaque_start
            || greedy_cutout_end > greedy_cutout_start
            || greedy_trans_end > greedy_trans_start
            || trans_end > trans_start;
        let (bounds_min, bounds_max) = if has_geometry && max_lx >= min_lx {
            (
                [
                    (base_x + min_lx) as f32 - 0.25,
                    (base_y + min_ly) as f32 - 0.25,
                    (base_z + min_lz) as f32 - 0.25,
                ],
                [
                    (base_x + max_lx + 1) as f32 + 0.25,
                    (base_y + max_ly + 1) as f32 + 0.25,
                    (base_z + max_lz + 1) as f32 + 0.25,
                ],
            )
        } else {
            (
                [base_x as f32, base_y as f32, base_z as f32],
                [(base_x + 16) as f32, (base_y + 16) as f32, (base_z + 16) as f32],
            )
        };
        out.sections[sec_idx] = SectionDrawMeta {
            opaque_start,
            opaque_end,
            opaque_dir_bounds,
            cutout_start,
            cutout_end,
            cutout_dir_bounds,
            greedy_opaque_start,
            greedy_opaque_end,
            greedy_opaque_dir_bounds,
            greedy_cutout_start,
            greedy_cutout_end,
            greedy_cutout_dir_bounds,
            greedy_trans_start,
            greedy_trans_end,
            greedy_trans_dir_bounds,
            trans_start,
            trans_end,
            visibility: sec_vis,
            bounds_min,
            bounds_max,
            has_geometry,
        };
    }
    });

    out
}
