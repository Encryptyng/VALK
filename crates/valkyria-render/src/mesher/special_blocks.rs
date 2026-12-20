//! Fallback non-full-cube geometry emitters (`Cross`, `SlabBottom`, `FlatLayer`,
//! `Liquid` fluids, and `Torch`) used when no baked JSON model applies or for fluids.

use valkyria_assets::BlockAtlas;
use valkyria_core::Face;
use valkyria_mesher::{
    fluid_mesh::{
        FluidKind, FluidMeshConfig, FluidTiles, FluidVertex, append_fluid_block_mesh_with_light,
    },
    smooth_light::LightmapTable,
    uses_neighbor_brightness,
};
use valkyria_world::{BlockProps, BlockShape, block_props, blocks};

use super::TerrainVertex;
use super::baked_models::{emit_box_face, emit_cross, emit_partial_box_face_lit};
use super::biome::{AtlasTileMicroCache, BiomeColormapBuffers, ChunkBiomeCache};
use super::lighting_ao::{
    SectionPadCache, SectionPadView, block_flags, compute_sky_dominance, lerp, light_levels_to_uv,
    sample_light_uv_and_sky_dom, tile_uv,
};

/// Emit non-`FullCube` fallback shapes (`Cross`, `SlabBottom`, `FlatLayer`, `Liquid`, `Torch`)
/// into the active render-layer vertex/index buffers.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_special_shape(
    pad: &SectionPadView<'_, '_>,
    tile_cache: &mut AtlasTileMicroCache,
    biome_cache: &mut ChunkBiomeCache,
    fluid_verts: &mut Vec<FluidVertex>,
    fluid_light: &mut Vec<[f32; 2]>,
    fluid_idx: &mut Vec<u32>,
    water_tiles_opt: &mut Option<FluidTiles>,
    lava_tiles_opt: &mut Option<FluidTiles>,
    atlas: &BlockAtlas,
    lut: &[u16; 4096],
    lightmap: &LightmapTable,
    colormaps: Option<&BiomeColormapBuffers>,
    fancy_leaves: bool,
    ao_enabled: bool,
    lx: usize,
    ly: usize,
    lz: usize,
    self_idx: usize,
    wx: i32,
    wy: i32,
    wz: i32,
    state: u16,
    meta: u8,
    props: BlockProps,
    verts: &mut Vec<TerrainVertex>,
    indices: &mut Vec<u32>,
) {
    let x = wx as f32;
    let y = wy as f32;
    let z = wz as f32;
    match props.shape {
        BlockShape::Empty | BlockShape::FullCube => {}

        BlockShape::Cross => {
            // Exact vanilla 1.8.9 `BlockDoublePlant.getActualState` (`BlockDoublePlant.java:161-171`):
            // upper half (meta bit 3) inherits species from the lower block below.
            let effective_state = if props.id == 175 && (meta & 8) != 0 {
                let below = pad.get_block(wx, wy - 1, wz);
                if blocks::block_id(below) == 175 && (below & 8) == 0 {
                    (175 << 4) | 8 | (below & 7)
                } else {
                    state
                }
            } else {
                state
            };
            let (tile, tint_kind) =
                tile_cache.get_full_cube(atlas, effective_state, Face::North, false);
            let tint = biome_cache.get_block_tint(
                pad.nh,
                lx,
                lz,
                wx,
                wy,
                wz,
                effective_state,
                tint_kind,
                colormaps,
            );
            let (light_uv, sky_dom) =
                sample_light_uv_and_sky_dom(pad, wx, wy, wz, props);
            emit_cross(
                verts,
                indices,
                wx,
                wy,
                wz,
                props.id,
                tile,
                tint,
                light_uv,
                sky_dom,
            );
        }

        BlockShape::SlabBottom => {
            // Vanilla 1.8.9 stone/wood slabs (44, 126, 182) use bit 3 for upper slab.
            let is_upper =
                matches!(props.id, 44 | 126 | 182) && (meta & 8) != 0;
            let (y0, y1) = if is_upper { (0.5, 1.0) } else { (0.0, 0.5) };
            let use_nb = uses_neighbor_brightness(props.id);
            let (self_light_uv, self_sky_dom) =
                sample_light_uv_and_sky_dom(pad, wx, wy, wz, props);

            for face in Face::ALL {
                let [nx, ny, nz] = face.normal();
                let n_state = pad.get_block(wx + nx, wy + ny, wz + nz);
                let n_props = block_props(n_state);

                let cull = match face {
                    Face::Down => !is_upper && n_props.opaque,
                    Face::Up => is_upper && n_props.opaque,
                    _ => {
                        n_props.opaque
                            || (matches!(props.id, 44 | 126 | 182)
                                && matches!(n_props.id, 44 | 126 | 182)
                                && ((n_state & 8) == (state & 8)))
                    }
                };
                if cull {
                    continue;
                }

                let (tile, tint_kind) =
                    tile_cache.get_full_cube(atlas, state, face, false);
                let tint = biome_cache.get_block_tint(
                    pad.nh, lx, lz, wx, wy, wz, state, tint_kind, colormaps,
                );
                let (light_uv, sky_dom) = match face {
                    Face::Up if !is_upper => {
                        if use_nb {
                            let (n_uv, _) = sample_light_uv_and_sky_dom(
                                pad,
                                wx + nx,
                                wy + ny,
                                wz + nz,
                                props,
                            );
                            let bl = self_light_uv[0].max(n_uv[0]);
                            let sl = self_light_uv[1].max(n_uv[1]);
                            (
                                [bl, sl],
                                compute_sky_dominance(sl * 15.0, bl * 15.0),
                            )
                        } else {
                            (self_light_uv, self_sky_dom)
                        }
                    }
                    Face::Down if is_upper => {
                        if use_nb {
                            let (n_uv, _) = sample_light_uv_and_sky_dom(
                                pad,
                                wx + nx,
                                wy + ny,
                                wz + nz,
                                props,
                            );
                            let bl = self_light_uv[0].max(n_uv[0]);
                            let sl = self_light_uv[1].max(n_uv[1]);
                            (
                                [bl, sl],
                                compute_sky_dominance(sl * 15.0, bl * 15.0),
                            )
                        } else {
                            (self_light_uv, self_sky_dom)
                        }
                    }
                    _ => sample_light_uv_and_sky_dom(
                        pad,
                        wx + nx,
                        wy + ny,
                        wz + nz,
                        props,
                    ),
                };
                let uv = match face {
                    Face::Up | Face::Down => tile_uv(tile),
                    _ => [
                        tile.u0,
                        lerp(tile.v0, tile.v1, 1.0 - y1),
                        tile.u1,
                        lerp(tile.v0, tile.v1, 1.0 - y0),
                    ],
                };

                emit_partial_box_face_lit(
                    pad,
                    lx,
                    ly,
                    lz,
                    wx,
                    wy,
                    wz,
                    props,
                    face,
                    [0.0, y0, 0.0],
                    [1.0, y1, 1.0],
                    uv,
                    tint,
                    light_uv,
                    sky_dom,
                    lut,
                    lightmap,
                    ao_enabled,
                    verts,
                    indices,
                );
            }
        }

        BlockShape::FlatLayer => {
            // Snow layers (78) scale by `(meta & 7) + 1` eighths; others use 0.125.
            let h = if props.id == 78 {
                (((meta & 7) + 1) as f32) * 0.125
            } else {
                0.125
            };
            let (self_bl, self_sl) = pad.pad.sample_pad_block_and_sky(
                pad.nh,
                lx + 1,
                ly + 1,
                lz + 1,
                self_idx,
                block_flags(lut, state),
            );
            let (self_light_uv, self_sky_dom) =
                sample_light_uv_and_sky_dom(pad, wx, wy, wz, props);

            for face in Face::ALL {
                let [nx, ny, nz] = face.normal();
                let n_state = pad.get_block(wx + nx, wy + ny, wz + nz);
                let n_props = block_props(n_state);

                let cull = match face {
                    Face::Up => false,
                    _ => n_props.opaque,
                };
                if cull {
                    continue;
                }

                let (tile, tint_kind) =
                    tile_cache.get_full_cube(atlas, state, face, false);
                let tint = biome_cache.get_block_tint(
                    pad.nh, lx, lz, wx, wy, wz, state, tint_kind, colormaps,
                );
                let (light_uv, sky_dom) = if face == Face::Up {
                    (self_light_uv, self_sky_dom)
                } else {
                    let npx = (lx as isize + 1 + nx as isize) as usize;
                    let npy = (ly as isize + 1 + ny as isize) as usize;
                    let npz = (lz as isize + 1 + nz as isize) as usize;
                    let n_idx = SectionPadCache::pad_idx(npx, npy, npz);
                    let (n_bl, n_sl) = pad.pad.sample_pad_block_and_sky(
                        pad.nh,
                        npx,
                        npy,
                        npz,
                        n_idx,
                        block_flags(lut, n_state),
                    );
                    let eff_bl =
                        self_bl.max(n_bl).max(props.light_emission).min(15) as f32;
                    let eff_sl = self_sl.max(n_sl).min(15) as f32;
                    (
                        light_levels_to_uv(eff_bl, eff_sl),
                        compute_sky_dominance(eff_sl, eff_bl),
                    )
                };
                let uv = match face {
                    Face::Up | Face::Down => tile_uv(tile),
                    _ => [
                        tile.u0,
                        lerp(tile.v0, tile.v1, 1.0 - h),
                        tile.u1,
                        tile.v1,
                    ],
                };

                emit_partial_box_face_lit(
                    pad,
                    lx,
                    ly,
                    lz,
                    wx,
                    wy,
                    wz,
                    props,
                    face,
                    [0.0, 0.0, 0.0],
                    [1.0, h, 1.0],
                    uv,
                    tint,
                    light_uv,
                    sky_dom,
                    lut,
                    lightmap,
                    ao_enabled,
                    verts,
                    indices,
                );
            }
        }

        BlockShape::Liquid => {
            let is_lava = matches!(props.id, 10 | 11);
            let fluid_tint = if is_lava {
                [1.0, 1.0, 1.0]
            } else {
                biome_cache.get_water_tint(pad.nh, lx, lz, wx, wz)
            };
            let tiles = if is_lava {
                *lava_tiles_opt.get_or_insert_with(|| {
                    FluidTiles::from_atlas(atlas, FluidKind::Lava)
                })
            } else {
                *water_tiles_opt.get_or_insert_with(|| {
                    FluidTiles::from_atlas(atlas, FluidKind::Water)
                })
            };
            let cfg = FluidMeshConfig {
                tiles,
                tint_rgb: fluid_tint,
                daylight: 1.0,
                fancy_leaves,
            };
            fluid_verts.clear();
            fluid_light.clear();
            fluid_idx.clear();
            append_fluid_block_mesh_with_light(
                pad,
                wx,
                wy,
                wz,
                &cfg,
                fluid_verts,
                fluid_light,
                fluid_idx,
            );
            if !fluid_idx.is_empty() {
                let base_v = verts.len() as u32;
                verts.extend(
                    fluid_verts
                        .iter()
                        .zip(fluid_light.iter())
                        .map(|(fv, &luv)| {
                            let shade = fv.color_shade[3];
                            let sky_dom = if is_lava {
                                0.0
                            } else {
                                compute_sky_dominance(
                                    luv[1] * 15.0,
                                    luv[0] * 15.0,
                                )
                            };
                            let rgb = if (shade - 0.5).abs() < 1e-4 {
                                [0.5, 0.5, 0.5]
                            } else {
                                [
                                    fluid_tint[0] * shade,
                                    fluid_tint[1] * shade,
                                    fluid_tint[2] * shade,
                                ]
                            };
                            TerrainVertex {
                                pos: fv.pos,
                                uv: fv.uv,
                                color_shade: [rgb[0], rgb[1], rgb[2], sky_dom],
                                light_uv: luv,
                            }
                        }),
                );
                indices.extend(fluid_idx.iter().map(|&idx| idx + base_v));
            }
        }

        BlockShape::Torch => {
            let (self_light_uv, self_sky_dom) =
                sample_light_uv_and_sky_dom(pad, wx, wy, wz, props);
            let min = [x + 0.4375, y, z + 0.4375];
            let max = [x + 0.5625, y + 0.625, z + 0.5625];

            for face in Face::ALL {
                if face == Face::Down
                    && block_props(pad.get_block(wx, wy - 1, wz)).opaque
                {
                    continue;
                }
                let (tile, tint_kind) =
                    tile_cache.get_full_cube(atlas, state, face, false);
                let tint = biome_cache.get_block_tint(
                    pad.nh, lx, lz, wx, wy, wz, state, tint_kind, colormaps,
                );

                // Sample the centered 2px-wide stick & flame region of 16x16 torch textures.
                let u0 = lerp(tile.u0, tile.u1, 0.4375);
                let u1 = lerp(tile.u0, tile.u1, 0.5625);
                let uv = match face {
                    Face::Up => [
                        u0,
                        lerp(tile.v0, tile.v1, 0.375),
                        u1,
                        lerp(tile.v0, tile.v1, 0.5),
                    ],
                    Face::Down => [
                        u0,
                        lerp(tile.v0, tile.v1, 0.875),
                        u1,
                        tile.v1,
                    ],
                    _ => [u0, lerp(tile.v0, tile.v1, 0.375), u1, tile.v1],
                };

                emit_box_face(
                    verts,
                    indices,
                    face,
                    min,
                    max,
                    uv,
                    tint,
                    [1.0; 4],
                    self_light_uv,
                    self_sky_dom,
                );
            }
        }
    }
}
