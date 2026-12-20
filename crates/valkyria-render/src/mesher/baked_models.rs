//! Face culling, UV transforms, box/cross geometry emitters, and baked JSON
//! block model emission with bilinear smooth lighting and AO.

use valkyria_assets::{AtlasTile, BakedQuad, BlockAtlas};
use valkyria_core::Face;
use valkyria_mesher::{
    smooth_light::{LightmapTable, quad_indices},
    uses_neighbor_brightness,
};
use valkyria_world::{
    BlockProps, TintKind, block_props, blocks, face_texture_and_tint, fixed_block_tint_rgb,
};

use super::TerrainVertex;
use super::biome::{BakedTileMicroCache, BiomeColormapBuffers, ChunkBiomeCache, redstone_wire_tint};
use super::lighting_ao::{
    FLAG_OPAQUE_ANY, FastSmoothLighting, SectionPadCache, SectionPadView, block_flags,
    combine_tint_shade, compute_sky_dominance, face_from_u8, face_index, face_shade, lerp,
    light_levels_to_uv,
};

/// Exact CCW outward-facing quad corner positions for an axis-aligned box `[min..max]`,
/// matching vanilla 1.8.9 `FaceBakery` corner ordering.
#[inline(always)]
pub(super) fn box_face_positions(face: Face, min: [f32; 3], max: [f32; 3]) -> [[f32; 3]; 4] {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    match face {
        Face::Up => [
            [x0, y1, z1],
            [x1, y1, z1],
            [x1, y1, z0],
            [x0, y1, z0],
        ],
        Face::Down => [
            [x0, y0, z0],
            [x1, y0, z0],
            [x1, y0, z1],
            [x0, y0, z1],
        ],
        Face::North => [
            [x1, y0, z0],
            [x0, y0, z0],
            [x0, y1, z0],
            [x1, y1, z0],
        ],
        Face::South => [
            [x0, y0, z1],
            [x1, y0, z1],
            [x1, y1, z1],
            [x0, y1, z1],
        ],
        Face::West => [
            [x0, y0, z0],
            [x0, y0, z1],
            [x0, y1, z1],
            [x0, y1, z0],
        ],
        Face::East => [
            [x1, y0, z1],
            [x1, y0, z0],
            [x1, y1, z0],
            [x1, y1, z1],
        ],
    }
}

/// Applies optional horizontal mirror (`flip_uv_u`) and quarter-turn CW/CCW rotation
/// (`uv_rot_steps & 3`) to a 4-corner UV array.
#[inline(always)]
pub(super) fn transform_quad_uvs<T: Copy>(
    mut uvs: [[T; 2]; 4],
    uv_rot_steps: u8,
    flip_uv_u: bool,
) -> [[T; 2]; 4] {
    if flip_uv_u {
        let prev = uvs;
        uvs = [prev[1], prev[0], prev[3], prev[2]];
    }
    match uv_rot_steps & 3 {
        1 => {
            let prev = uvs;
            [prev[3], prev[0], prev[1], prev[2]]
        }
        2 => {
            let prev = uvs;
            [prev[2], prev[3], prev[0], prev[1]]
        }
        3 => {
            let prev = uvs;
            [prev[1], prev[2], prev[3], prev[0]]
        }
        _ => uvs,
    }
}

/// Exact `Block.EnumOffsetType` (`BlockModelRenderer.java:107-115, 216-227`):
/// XZ offset for flowers & double_plant (`y = 0` so upper/lower halves align), XYZ for tallgrass.
#[inline]
pub(super) fn plant_xyz_offset(block_id: u16, wx: i32, wz: i32) -> (f32, f32, f32) {
    match block_id {
        31 | 37 | 38 | 175 => {
            let seed = valkyria_mesher::get_position_random(wx, 0, wz);
            let ox = ((((seed >> 16) & 15) as f32 / 15.0) - 0.5) * 0.5;
            let oz = ((((seed >> 24) & 15) as f32 / 15.0) - 0.5) * 0.5;
            let oy = if block_id == 31 {
                ((((seed >> 20) & 15) as f32 / 15.0) - 1.0) * 0.2
            } else {
                0.0
            };
            (ox, oy, oz)
        }
        _ => (0.0, 0.0, 0.0),
    }
}

/// Vanilla 1.8.9 `shouldSideBeRendered` neighbor face culling (`Block`, `BlockBreakable`,
/// `BlockPane`, `BlockLeavesBase`, `BlockSlab`, `BlockFarmland`).
///
/// - An opaque neighbor normally hides the touching face, subject to block overrides.
/// - Non-opaque neighbors NEVER cull adjacent full opaque blocks.
/// - Glass (`20`) and stained glass (`95`) cull only the same glass state.
/// - Ice (`79`), portal (`90`), iron bars (`101`), panes (`102`, `160`), and slime (`165`)
///   cull same block ID.
/// - Half slabs (`44, 126, 182`) cull horizontal faces against adjacent same-half slabs.
/// - Farmland (`60`) culls horizontal faces against adjacent farmland.
/// - Fancy leaves (`18, 161`, `fancy_leaves = true`) render internal faces between adjacent leaves;
///   Fast leaves (`fancy_leaves = false`) cull faces against adjacent leaves and act as opaque cubes.
#[inline]
pub(super) fn should_cull_adjacent_face(
    state: u16,
    props: BlockProps,
    face: Face,
    n_state: u16,
    n_props: BlockProps,
    fancy_leaves: bool,
) -> bool {
    let n_is_leaves = matches!(n_props.id, 18 | 161);
    let self_is_leaves = matches!(props.id, 18 | 161);
    // Exact vanilla 1.8.9 `shouldSideBeRendered` overrides returning unconditional `true` (never cull):
    // - `BlockPistonExtension` (34), `BlockFence` (85, 113, 188..=192), `BlockFenceGate` (107, 183..=187),
    //   `BlockDragonEgg` (122), `BlockAnvil` (145), `BlockHopper` (154).
    // - `BlockWall` (139): returns `true` for all faces except `DOWN` (`BlockWall.java:138-140`).
    // - `BlockFarmland` (60), `BlockSnow` (78), `BlockCarpet` (171): never cull `UP`.
    // - `BlockRedstoneDiode` (93, 94, 149, 150): culls `UP`/`DOWN`, never culls horizontal faces.
    // BlockBreakable checks state equality first for glass. A different
    // neighbor keeps the glass face, even when that neighbor is opaque.
    if props.id == 20 {
        return n_props.id == 20;
    }
    if props.id == 95 {
        return n_state == state;
    }
    if matches!(
        props.id,
        34 | 85 | 107 | 113 | 122 | 145 | 154 | 183..=192
    ) {
        return false;
    }
    if props.id == 139 && face != Face::Down {
        return false;
    }
    if matches!(props.id, 60 | 78 | 171) && face == Face::Up {
        return false;
    }
    if matches!(props.id, 93 | 94 | 149 | 150) {
        return matches!(face, Face::Up | Face::Down);
    }
    let n_opaque = n_props.opaque || (!fancy_leaves && n_is_leaves);
    if n_opaque {
        return true;
    }
    let self_opaque = props.opaque || (!fancy_leaves && self_is_leaves);
    if self_opaque {
        return false;
    }
    let is_horizontal = matches!(face, Face::North | Face::South | Face::West | Face::East);
    match props.id {
        // Exact vanilla `BlockPane.java:60-62` (not overridden by `BlockStainedGlassPane`):
        // stained glass panes cull against any stained glass pane regardless of dye color.
        79 | 90 | 101 | 102 | 160 | 165 => n_props.id == props.id,
        44 | 126 | 182 if is_horizontal => {
            matches!(n_props.id, 44 | 126 | 182) && ((n_state & 8) == (state & 8))
        }
        60 if is_horizontal => n_props.id == 60,
        _ => false,
    }
}

/// Returns the exact vanilla 1.8.9 quarter-turn UV rotation (`0..=3`) for horizontal Log/Hay/Quartz Pillar
/// faces (`oak_log.json`: `axis=z` -> `x=90`, `axis=x` -> `x=90, y=90`).
#[inline]
const fn pillar_uv_rot_steps(state: u16, face: Face) -> u8 {
    let id = blocks::block_id(state);
    let meta = blocks::meta(state);
    let axis_x = (matches!(id, 17 | 162 | 170) && (meta & 12) == 4) || (id == 155 && meta == 3);
    let axis_z = (matches!(id, 17 | 162 | 170) && (meta & 12) == 8) || (id == 155 && meta == 4);
    if axis_x {
        match face {
            Face::Up | Face::South => 1,
            Face::Down | Face::North => 3,
            Face::West | Face::East => 0,
        }
    } else if axis_z {
        match face {
            Face::Down => 2,
            Face::East => 1,
            Face::West => 3,
            Face::Up | Face::North | Face::South => 0,
        }
    } else {
        0
    }
}

/// Emit one CCW outward-facing quad for an axis-aligned box `[x0..x1, y0..y1, z0..z1]`.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_box_face(
    verts: &mut Vec<TerrainVertex>,
    indices: &mut Vec<u32>,
    face: Face,
    min: [f32; 3],
    max: [f32; 3],
    uv_rect: [f32; 4], // [u0, v0, u1, v1]
    tint: [f32; 3],
    ao: [f32; 4],
    light_uv: [f32; 2],
    sky_dom: f32,
) {
    let [u0, v0, u1, v1] = uv_rect;
    let shade = face_shade(face);
    let positions = box_face_positions(face, min, max);
    let uvs = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];

    let base_v = verts.len() as u32;
    for i in 0..4 {
        verts.push(TerrainVertex {
            pos: positions[i],
            uv: uvs[i],
            color_shade: combine_tint_shade(tint, shade * ao[i], sky_dom),
            light_uv,
        });
    }

    // Flip quad diagonal when needed to avoid AO interpolation anisotropy artifacts.
    if ao[0] + ao[2] < ao[1] + ao[3] {
        indices.extend_from_slice(&[
            base_v,
            base_v + 1,
            base_v + 3,
            base_v + 1,
            base_v + 2,
            base_v + 3,
        ]);
    } else {
        indices.extend_from_slice(&[
            base_v,
            base_v + 1,
            base_v + 2,
            base_v,
            base_v + 2,
            base_v + 3,
        ]);
    }
}

/// Exact vanilla 1.8.9 `MathHelper.getPositionRandom(x, y, z)` (`getCoordinateRandom`).
#[inline]
pub const fn position_random_189(wx: i32, wy: i32, wz: i32) -> i64 {
    // Exact vanilla `MathHelper.getCoordinateRandom`: `wx * 3129871` is 32-bit int multiply BEFORE cast to i64!
    let l = (wx.wrapping_mul(3_129_871) as i64)
        ^ (wz as i64).wrapping_mul(116_129_781)
        ^ (wy as i64);
    l.wrapping_mul(l)
        .wrapping_mul(42_317_861)
        .wrapping_add(l.wrapping_mul(11))
}

/// Exact `emit_box_face_smooth` UV quarter-turn step (`0..=3`) for a `cube_all` block rotated
/// by `x_steps * 90°` around `+X` then `y_steps * 90°` around `+Y`, matching vanilla 1.8.9
/// `ModelRotation` + `FaceBakery.makeBakedQuad` 1-to-1 across all 16 `(x, y)` combinations.
#[inline]
pub(super) const fn cube_all_uv_rot_steps(dst_face: Face, x_steps: u8, y_steps: u8) -> u8 {
    #[inline]
    const fn rot_x_cw(v: [i32; 3], steps: u8) -> [i32; 3] {
        let [x, y, z] = v;
        match steps & 3 {
            0 => [x, y, z],
            1 => [x, z, -y],
            2 => [x, -y, -z],
            _ => [x, -z, y],
        }
    }
    #[inline]
    const fn rot_y_cw(v: [i32; 3], steps: u8) -> [i32; 3] {
        let [x, y, z] = v;
        match steps & 3 {
            0 => [x, y, z],
            1 => [-z, y, x],
            2 => [-x, y, -z],
            _ => [z, y, -x],
        }
    }
    #[inline]
    const fn face_uv_basis(f: Face) -> ([i32; 3], [i32; 3]) {
        match f {
            Face::Up => ([1, 0, 0], [0, 0, 1]),
            Face::Down => ([1, 0, 0], [0, 0, -1]),
            Face::North => ([-1, 0, 0], [0, -1, 0]),
            Face::South => ([1, 0, 0], [0, -1, 0]),
            Face::West => ([0, 0, 1], [0, -1, 0]),
            Face::East => ([0, 0, -1], [0, -1, 0]),
        }
    }
    #[inline]
    const fn face_from_normal_i32(n: [i32; 3]) -> Face {
        match n {
            [0, -1, 0] => Face::Down,
            [0, 1, 0] => Face::Up,
            [0, 0, -1] => Face::North,
            [0, 0, 1] => Face::South,
            [-1, 0, 0] => Face::West,
            _ => Face::East,
        }
    }
    // Invert `R_y * R_x` on `dst_face.normal()` to find which original face rotated onto `dst_face`.
    let dst_n = dst_face.normal();
    let inv_y = (4 - (y_steps & 3)) & 3;
    let inv_x = (4 - (x_steps & 3)) & 3;
    let src_n = rot_x_cw(rot_y_cw(dst_n, inv_y), inv_x);
    let src_face = face_from_normal_i32(src_n);
    let (src_u, _) = face_uv_basis(src_face);
    let rot_u = rot_y_cw(rot_x_cw(src_u, x_steps), y_steps);
    let (dst_u, dst_v) = face_uv_basis(dst_face);
    let dot_u = rot_u[0] * dst_u[0] + rot_u[1] * dst_u[1] + rot_u[2] * dst_u[2];
    let dot_v = rot_u[0] * dst_v[0] + rot_u[1] * dst_v[1] + rot_u[2] * dst_v[2];
    if dot_u > 0 {
        0
    } else if dot_u < 0 {
        2
    } else if dot_v > 0 {
        // +U rotated onto +V => 90° CW on face => `emit_box_face_smooth` step 3.
        3
    } else {
        // +U rotated onto -V => 90° CCW on face => `emit_box_face_smooth` step 1.
        1
    }
}

/// Compile-time 96-byte lookup table `[face_idx][x_steps & 3][y_steps & 3]` for
/// [`cube_all_uv_rot_steps`], turning 40 runtime ALU ops into 1 byte load.
const CUBE_ALL_UV_ROT_LUT: [[[u8; 4]; 4]; 6] = {
    const FACES: [Face; 6] = [
        Face::Down,
        Face::Up,
        Face::North,
        Face::South,
        Face::West,
        Face::East,
    ];
    let mut table = [[[0u8; 4]; 4]; 6];
    let mut fi = 0usize;
    while fi < 6 {
        let mut x = 0usize;
        while x < 4 {
            let mut y = 0usize;
            while y < 4 {
                table[fi][x][y] = cube_all_uv_rot_steps(FACES[fi], x as u8, y as u8);
                y += 1;
            }
            x += 1;
        }
        fi += 1;
    }
    table
};

/// Returns `(rot_steps_90, flip_u)` for a full-cube face, combining axis-aligned pillar/log
/// rotation with vanilla 1.8.9 `block_alternatives` (`MathHelper.getPositionRandom`) UV variation.
#[inline(always)]
pub(super) const fn full_cube_uv_transform(
    state: u16,
    face: Face,
    wx: i32,
    wy: i32,
    wz: i32,
    is_snowy_ground: bool,
    block_alternatives: bool,
) -> (u8, bool) {
    let pillar_rot = pillar_uv_rot_steps(state, face);
    if pillar_rot != 0 {
        return (pillar_rot, false);
    }
    if !block_alternatives {
        return (0, false);
    }
    let id = blocks::block_id(state);
    let meta = blocks::meta(state);

    match (id, meta) {
        // Exact vanilla 1.8.9 9 `block_alternatives` blockstates (compute `position_random_189`
        // ONLY for blocks + faces that actually use UV variation!):
        // 1. `grass.json`: `snowy=false` rotates y in {0, 90, 180, 270} -> Up & Down faces.
        (2, _) => {
            if !is_snowy_ground && matches!(face, Face::Up | Face::Down) {
                let pick = ((position_random_189(wx, wy, wz) as i32) >> 16).unsigned_abs();
                (CUBE_ALL_UV_ROT_LUT[face_index(face)][0][(pick & 3) as usize], false)
            } else {
                (0, false)
            }
        }
        // 2-3. `stone.json` (`1:0`) & `bedrock.json` (`7`): 4 variants (normal, mirrored, y=180, mirrored y=180).
        (1, 0) | (7, _) => {
            let pick = ((position_random_189(wx, wy, wz) as i32) >> 16).unsigned_abs();
            let v = pick & 3;
            let flip_u = (v & 1) != 0;
            let rot = if v >= 2 && matches!(face, Face::Up | Face::Down) {
                2
            } else {
                0
            };
            (rot, flip_u)
        }
        // 4-8. `dirt.json` (`3:0`), `sand.json` (`12:0`), `red_sand.json` (`12:1`), `tnt.json` (`46`): y in {0, 90, 180, 270}.
        (3, 0) | (12, 0) | (12, 1) | (46, _) => {
            if matches!(face, Face::Up | Face::Down) {
                let pick = ((position_random_189(wx, wy, wz) as i32) >> 16).unsigned_abs();
                (CUBE_ALL_UV_ROT_LUT[face_index(face)][0][(pick & 3) as usize], false)
            } else {
                (0, false)
            }
        }
        // 9. `netherrack.json` (`87`): 16 variants (y in {0,90,180,270} outer x x in {0,90,180,270} inner).
        (87, _) => {
            let pick = ((position_random_189(wx, wy, wz) as i32) >> 16).unsigned_abs();
            let v = (pick & 15) as usize;
            (CUBE_ALL_UV_ROT_LUT[face_index(face)][v & 3][v >> 2], false)
        }
        _ => (0, false),
    }
}

/// Emit one CCW outward-facing quad using full 1.8.9 Smooth Lighting + AO per-corner shade
/// and per-corner dynamic `light_uv` (`[block / 15, sky / 15]`) + `sky_dom`.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_box_face_smooth(
    verts: &mut Vec<TerrainVertex>,
    indices: &mut Vec<u32>,
    face: Face,
    min: [f32; 3],
    max: [f32; 3],
    uv_rect: [f32; 4],
    uv_rot_steps: u8,
    flip_uv_u: bool,
    tint: [f32; 3],
    vertex_shade: [f32; 4],
    vertex_light_uv: [[f32; 2]; 4],
    vertex_sky_dom: [f32; 4],
    flip_quad: bool,
) {
    let [u0, v0, u1, v1] = uv_rect;
    let positions = box_face_positions(face, min, max);
    let uvs = transform_quad_uvs(
        [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
        uv_rot_steps,
        flip_uv_u,
    );

    let base_v = verts.len() as u32;
    for i in 0..4 {
        let s = vertex_shade[i];
        verts.push(TerrainVertex {
            pos: positions[i],
            uv: uvs[i],
            color_shade: [
                tint[0] * s,
                tint[1] * s,
                tint[2] * s,
                vertex_sky_dom[i],
            ],
            light_uv: vertex_light_uv[i],
        });
    }
    indices.extend_from_slice(&quad_indices(base_v, flip_quad));
}

/// Emit a partial axis-aligned box face (e.g. fallback `SlabBottom` or `FlatLayer`) with
/// full vanilla 1.8.9 bilinear Smooth Lighting + vertex AO when `ao_enabled` is true.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_partial_box_face_lit(
    pad: &SectionPadView<'_, '_>,
    lx: usize,
    ly: usize,
    lz: usize,
    wx: i32,
    wy: i32,
    wz: i32,
    props: BlockProps,
    face: Face,
    local_min: [f32; 3],
    local_max: [f32; 3],
    uv_rect: [f32; 4],
    tint: [f32; 3],
    fallback_light_uv: [f32; 2],
    fallback_sky_dom: f32,
    lut: &[u16; 4096],
    lightmap: &LightmapTable,
    ao_enabled: bool,
    verts: &mut Vec<TerrainVertex>,
    indices: &mut Vec<u32>,
) {
    let min = [
        wx as f32 + local_min[0],
        wy as f32 + local_min[1],
        wz as f32 + local_min[2],
    ];
    let max = [
        wx as f32 + local_max[0],
        wy as f32 + local_max[1],
        wz as f32 + local_max[2],
    ];
    if !ao_enabled || props.light_emission > 0 {
        emit_box_face(
            verts,
            indices,
            face,
            min,
            max,
            uv_rect,
            tint,
            [1.0; 4],
            fallback_light_uv,
            fallback_sky_dom,
        );
        return;
    }

    let local_corners = box_face_positions(face, local_min, local_max);

    let [nx, ny, nz] = face.normal();
    let on_boundary = quad_on_face_boundary(&local_corners, face);
    let neighbor_opaque =
        (block_flags(lut, pad.get_block(wx + nx, wy + ny, wz + nz)) & FLAG_OPAQUE_ANY) != 0;
    let use_outer = on_boundary && !neighbor_opaque;
    let smooth = pad.pad.compute_face_smooth_lighting_fast(
        pad.nh, lx, ly, lz, face, use_outer, lut, lightmap,
    );

    // Fallback guard ONLY for outer boundary faces of `useNeighborBrightness` blocks whose
    // unpropagated air neighbor reports `(0, 0)` (never clamps inner `!use_outer` faces so
    // slab/stair smooth lighting gradients are never flattened!).
    let (floor_bl, floor_sl) = if use_outer && uses_neighbor_brightness(props.id) && !neighbor_opaque {
        let (obl, osl) = pad.get_light(wx + nx, wy + ny, wz + nz);
        if obl == 0 && osl == 0 {
            (fallback_light_uv[0] * 15.0, fallback_light_uv[1] * 15.0)
        } else {
            (0.0, 0.0)
        }
    } else {
        (0.0, 0.0)
    };

    let corners = [
        FastSmoothLighting::corner_light(smooth.corners_15[0]),
        FastSmoothLighting::corner_light(smooth.corners_15[1]),
        FastSmoothLighting::corner_light(smooth.corners_15[2]),
        FastSmoothLighting::corner_light(smooth.corners_15[3]),
    ];
    let mut v_aos = [1.0f32; 4];
    let mut v_bright = [0.0f32; 4];
    let mut vertex_shade = [0.0f32; 4];
    let mut vertex_light_uv = [[0.0f32; 2]; 4];
    let mut vertex_sky_dom = [0.0f32; 4];
    for i in 0..4 {
        let w = face_bilinear_weights(face, local_corners[i]);
        let v_ao = w[0] * corners[0].ao
            + w[1] * corners[1].ao
            + w[2] * corners[2].ao
            + w[3] * corners[3].ao;
        let v_sky = (w[0] * corners[0].sky_light
            + w[1] * corners[1].sky_light
            + w[2] * corners[2].sky_light
            + w[3] * corners[3].sky_light)
            .max(floor_sl);
        let v_blk = (w[0] * corners[0].block_light
            + w[1] * corners[1].block_light
            + w[2] * corners[2].block_light
            + w[3] * corners[3].block_light)
            .max(floor_bl);
        v_aos[i] = v_ao;
        v_bright[i] = v_blk.max(v_sky);
        vertex_shade[i] = v_ao * smooth.face_shade;
        vertex_light_uv[i] = light_levels_to_uv(v_blk, v_sky);
        vertex_sky_dom[i] = compute_sky_dominance(v_sky, v_blk);
    }

    let ao_diff = (v_aos[0] + v_aos[2]) - (v_aos[1] + v_aos[3]);
    let flip_quad = if ao_diff.abs() > 1e-4 {
        ao_diff > 0.0
    } else {
        v_bright[0] + v_bright[2] > v_bright[1] + v_bright[3]
    };
    emit_box_face_smooth(
        verts,
        indices,
        face,
        min,
        max,
        uv_rect,
        0,
        false,
        tint,
        vertex_shade,
        vertex_light_uv,
        vertex_sky_dom,
        flip_quad,
    );
}

/// Emit two double-sided intersecting diagonal quads (`BlockShape::Cross`).
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_cross(
    verts: &mut Vec<TerrainVertex>,
    indices: &mut Vec<u32>,
    wx: i32,
    wy: i32,
    wz: i32,
    block_id: u16,
    tile: AtlasTile,
    tint: [f32; 3],
    light_uv: [f32; 2],
    sky_dom: f32,
) {
    let (plant_ox, plant_oy, plant_oz) = plant_xyz_offset(block_id, wx, wz);
    let x = wx as f32 + plant_ox;
    let y = wy as f32 + plant_oy;
    let z = wz as f32 + plant_oz;
    let d0 = 0.15;
    let d1 = 0.85;
    // Exact vanilla 1.8.9 `BlockModelRenderer`: cross plants (tall grass, flowers, crops) use
    // unshaded tint `1.0` with no artificial `0.95` darkening.
    let color_shade = combine_tint_shade(tint, 1.0, sky_dom);

    let quads: [[([f32; 3], [f32; 2]); 4]; 2] = [
        [
            ([x + d0, y, z + d0], [tile.u0, tile.v1]),
            ([x + d1, y, z + d1], [tile.u1, tile.v1]),
            ([x + d1, y + 1.0, z + d1], [tile.u1, tile.v0]),
            ([x + d0, y + 1.0, z + d0], [tile.u0, tile.v0]),
        ],
        [
            ([x + d0, y, z + d1], [tile.u0, tile.v1]),
            ([x + d1, y, z + d0], [tile.u1, tile.v1]),
            ([x + d1, y + 1.0, z + d0], [tile.u1, tile.v0]),
            ([x + d0, y + 1.0, z + d1], [tile.u0, tile.v0]),
        ],
    ];

    for quad in quads {
        let base_v = verts.len() as u32;
        for (pos, uv) in quad {
            verts.push(TerrainVertex {
                pos,
                uv,
                color_shade,
                light_uv,
            });
        }
        // Emit both front and back winding so `cull_mode: Some(Back)` renders both sides.
        indices.extend_from_slice(&[
            base_v,
            base_v + 1,
            base_v + 2,
            base_v,
            base_v + 2,
            base_v + 3,
            base_v,
            base_v + 2,
            base_v + 1,
            base_v,
            base_v + 3,
            base_v + 2,
        ]);
    }
}

/// Dominant cardinal [`Face`] for a baked quad from its `cull_face` or normal vector.
#[inline]
pub(super) fn dominant_face_from_normal(normal: [f32; 3], cull_face: Option<u8>) -> Face {
    if let Some(cf_id) = cull_face
        && let Some(cf) = face_from_u8(cf_id)
    {
        return cf;
    }
    let ax = normal[0].abs();
    let ay = normal[1].abs();
    let az = normal[2].abs();
    if ay >= ax && ay >= az {
        if normal[1] >= 0.0 {
            Face::Up
        } else {
            Face::Down
        }
    } else if az >= ax {
        if normal[2] >= 0.0 {
            Face::South
        } else {
            Face::North
        }
    } else if normal[0] >= 0.0 {
        Face::East
    } else {
        Face::West
    }
}

/// Returns `true` if all 4 vertices of a baked quad sit on the outer block boundary of `face`
/// (matching `BlockModelRenderer.fillQuadBounds` bit 0).
#[inline]
fn quad_on_face_boundary(positions: &[[f32; 3]; 4], face: Face) -> bool {
    const EPS_LO: f32 = 1.0e-4;
    const EPS_HI: f32 = 0.9999;
    match face {
        Face::Down => positions.iter().all(|p| p[1] < EPS_LO),
        Face::Up => positions.iter().all(|p| p[1] > EPS_HI),
        Face::North => positions.iter().all(|p| p[2] < EPS_LO),
        Face::South => positions.iter().all(|p| p[2] > EPS_HI),
        Face::West => positions.iter().all(|p| p[0] < EPS_LO),
        Face::East => positions.iter().all(|p| p[0] > EPS_HI),
    }
}

/// Bilinear corner weights for a local block-space point `p` in `[0, 1]^3`, ordered to match
/// `valkyria_mesher::smooth_light::face_corner_bits(face)` exactly.
#[inline]
fn face_bilinear_weights(face: Face, p: [f32; 3]) -> [f32; 4] {
    let tx = p[0].clamp(0.0, 1.0);
    let ty = p[1].clamp(0.0, 1.0);
    let tz = p[2].clamp(0.0, 1.0);
    match face {
        // Up: [(0,1,1), (1,1,1), (1,1,0), (0,1,0)]
        Face::Up => [
            (1.0 - tx) * tz,
            tx * tz,
            tx * (1.0 - tz),
            (1.0 - tx) * (1.0 - tz),
        ],
        // Down: [(0,0,0), (1,0,0), (1,0,1), (0,0,1)]
        Face::Down => [
            (1.0 - tx) * (1.0 - tz),
            tx * (1.0 - tz),
            tx * tz,
            (1.0 - tx) * tz,
        ],
        // North: [(1,0,0), (0,0,0), (0,1,0), (1,1,0)]
        Face::North => [
            tx * (1.0 - ty),
            (1.0 - tx) * (1.0 - ty),
            (1.0 - tx) * ty,
            tx * ty,
        ],
        // South: [(0,0,1), (1,0,1), (1,1,1), (0,1,1)]
        Face::South => [
            (1.0 - tx) * (1.0 - ty),
            tx * (1.0 - ty),
            tx * ty,
            (1.0 - tx) * ty,
        ],
        // West: [(0,0,0), (0,0,1), (0,1,1), (0,1,0)]
        Face::West => [
            (1.0 - ty) * (1.0 - tz),
            (1.0 - ty) * tz,
            ty * tz,
            ty * (1.0 - tz),
        ],
        // East: [(1,0,1), (1,0,0), (1,1,0), (1,1,1)]
        Face::East => [
            (1.0 - ty) * tz,
            (1.0 - ty) * (1.0 - tz),
            ty * (1.0 - tz),
            ty * tz,
        ],
    }
}

/// Emit baked Minecraft 1.8.9 JSON model quads for a non-full-cube block at `(wx, wy, wz)`
/// with full 1-to-1 smooth lighting, bilinear AO interpolation, 3x3 biome tint, and `sky_dom`.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_baked_quads(
    pad: &SectionPadView<'_, '_>,
    biome_cache: &mut ChunkBiomeCache,
    baked_tile_cache: &mut BakedTileMicroCache,
    lx: usize,
    ly: usize,
    lz: usize,
    wx: i32,
    wy: i32,
    wz: i32,
    state: u16,
    props: BlockProps,
    quads: &[BakedQuad],
    atlas: &BlockAtlas,
    lut: &[u16; 4096],
    lightmap: &LightmapTable,
    colormaps: Option<&BiomeColormapBuffers>,
    fancy_leaves: bool,
    ao_enabled: bool,
    verts: &mut Vec<TerrainVertex>,
    indices: &mut Vec<u32>,
) {
    let (plant_ox, plant_oy, plant_oz) = plant_xyz_offset(props.id, wx, wz);
    let x = wx as f32 + plant_ox;
    let y = wy as f32 + plant_oy;
    let z = wz as f32 + plant_oz;
    let self_idx = SectionPadCache::pad_idx(lx + 1, ly + 1, lz + 1);
    let self_packed = pad.pad.light[self_idx];
    let self_bl = self_packed & 0x0F;
    let self_sl = self_packed >> 4;
    let use_nb = uses_neighbor_brightness(props.id);
    #[inline]
    const fn face_pad_stride(f: Face) -> isize {
        match f {
            Face::Down => -324,
            Face::Up => 324,
            Face::North => -18,
            Face::South => 18,
            Face::West => -1,
            Face::East => 1,
        }
    }
    // Lazily resolve block biome tint ONLY if at least one quad has `tint_index >= 0`!
    let mut cached_block_tint: Option<[f32; 3]> = None;

    // Cache up to 12 smooth-lighting solutions (6 cardinal faces x {inner, outer} plane).
    let mut smooth_cache: [Option<FastSmoothLighting>; 12] = [None; 12];

    for q in quads {
        if let Some(cf_id) = q.cull_face
            && let Some(cf) = face_from_u8(cf_id)
        {
            let n_idx = (self_idx as isize + face_pad_stride(cf)) as usize;
            let n_state = pad.pad.states[n_idx];
            let n_props = block_props(n_state);
            if should_cull_adjacent_face(state, props, cf, n_state, n_props, fancy_leaves) {
                continue;
            }
        }
        // General quads have no cullface. In particular, both translucent
        // shells of slime.json remain visible through neighboring slime.

        let tile = baked_tile_cache.get(atlas, &q.texture_name);
        let tint = if q.tint_index >= 0 {
            *cached_block_tint.get_or_insert_with(|| {
                if let Some(fixed) = fixed_block_tint_rgb(state) {
                    fixed
                } else if blocks::block_id(state) == 55 {
                    redstone_wire_tint(blocks::meta(state))
                } else {
                    let tint_kind = match face_texture_and_tint(state, Face::Up).1 {
                        TintKind::None => TintKind::Grass,
                        other => other,
                    };
                    biome_cache.get_block_tint(
                        pad.nh, lx, lz, wx, wy, wz, state, tint_kind, colormaps,
                    )
                }
            })
        } else {
            [1.0, 1.0, 1.0]
        };

        let base_v = verts.len() as u32;

        // Exact vanilla 1.8.9 `BlockModelRenderer.renderModel` (`BlockModelRenderer.java:29`):
        // AO depends ONLY on `ao_enabled && model.isAmbientOcclusion() && block.getLightValue() == 0`;
        // `q.shade` only toggles directional face brightness (`0.5/0.6/0.8/1.0`), NEVER AO!
        if ao_enabled && q.ambient_occlusion && props.light_emission == 0 {
            let dom_face = dominant_face_from_normal(q.normal, q.cull_face);
            let n_idx = (self_idx as isize + face_pad_stride(dom_face)) as usize;
            // Exact `BlockModelRenderer.fillQuadBounds` (`BlockModelRenderer.java:199-205`):
            // bit 0 checks quad vertex coordinates on the face boundary, NOT `cull_face`.
            let on_boundary = quad_on_face_boundary(&q.positions, dom_face);
            let neighbor_opaque =
                (block_flags(lut, pad.pad.states[n_idx]) & FLAG_OPAQUE_ANY) != 0;
            let use_outer = on_boundary && !neighbor_opaque;
            let cache_idx = face_index(dom_face) * 2 + usize::from(use_outer);
            let smooth = *smooth_cache[cache_idx].get_or_insert_with(|| {
                pad.pad.compute_face_smooth_lighting_fast(
                    pad.nh, lx, ly, lz, dom_face, use_outer, lut, lightmap,
                )
            });

            // Exact `FaceBakery.getFaceBrightness(EnumFacing)` directional shading by dominant face.
            let shade = if q.shade { face_shade(dom_face) } else { 1.0 };
            let corners = [
                FastSmoothLighting::corner_light(smooth.corners_15[0]),
                FastSmoothLighting::corner_light(smooth.corners_15[1]),
                FastSmoothLighting::corner_light(smooth.corners_15[2]),
                FastSmoothLighting::corner_light(smooth.corners_15[3]),
            ];
            let mut v_aos = [1.0f32; 4];
            let mut v_bright = [0.0f32; 4];

            for i in 0..4 {
                let p = q.positions[i];
                let uv = q.uvs[i];
                let w = face_bilinear_weights(dom_face, p);

                let v_ao = w[0] * corners[0].ao
                    + w[1] * corners[1].ao
                    + w[2] * corners[2].ao
                    + w[3] * corners[3].ao;
                let v_sky = w[0] * corners[0].sky_light
                    + w[1] * corners[1].sky_light
                    + w[2] * corners[2].sky_light
                    + w[3] * corners[3].sky_light;
                let v_blk = w[0] * corners[0].block_light
                    + w[1] * corners[1].block_light
                    + w[2] * corners[2].block_light
                    + w[3] * corners[3].block_light;

                v_aos[i] = v_ao;
                v_bright[i] = v_blk.max(v_sky);
                let factor = v_ao * shade;
                let sky_dom = compute_sky_dominance(v_sky, v_blk);

                verts.push(TerrainVertex {
                    pos: [x + p[0], y + p[1], z + p[2]],
                    uv: [lerp(tile.u0, tile.u1, uv[0]), lerp(tile.v0, tile.v1, uv[1])],
                    color_shade: [
                        tint[0] * factor,
                        tint[1] * factor,
                        tint[2] * factor,
                        sky_dom,
                    ],
                    light_uv: light_levels_to_uv(v_blk, v_sky),
                });
            }

            let ao_diff = (v_aos[0] + v_aos[2]) - (v_aos[1] + v_aos[3]);
            let flip_quad = if ao_diff.abs() > 1e-4 {
                ao_diff > 0.0
            } else {
                v_bright[0] + v_bright[2] > v_bright[1] + v_bright[3]
            };
            indices.extend_from_slice(&quad_indices(base_v, flip_quad));
        } else {
            // Unshaded / non-AO plants/crosses or self-emissive blocks (torches, fire, end_portal_frame,
            // brewing_stand, beacon, dragon_egg): matches vanilla `BlockModelRenderer.renderModelStandardQuads`
            // (BlockModelRenderer.java:230-233), which calls `fillQuadBounds` to sample the offset neighbor
            // when a quad lies on the outer block face boundary.
            let mut bl = self_bl;
            let mut sl = self_sl;
            let dom_face = dominant_face_from_normal(q.normal, q.cull_face);
            let n_idx = (self_idx as isize + face_pad_stride(dom_face)) as usize;
            let on_boundary = quad_on_face_boundary(&q.positions, dom_face);
            let n_state = pad.pad.states[n_idx];
            let n_flags = block_flags(lut, n_state);
            let n_opaque = (n_flags & FLAG_OPAQUE_ANY) != 0;
            if on_boundary && !n_opaque {
                let [dx, dy, dz] = dom_face.normal();
                let (nbl, nsl) = pad.pad.sample_pad_block_and_sky(
                    pad.nh,
                    (lx as isize + 1 + dx as isize) as usize,
                    (ly as isize + 1 + dy as isize) as usize,
                    (lz as isize + 1 + dz as isize) as usize,
                    n_idx,
                    n_flags,
                );
                bl = bl.max(nbl);
                sl = sl.max(nsl);
            } else if use_nb {
                let (sbl, ssl) = pad.pad.sample_pad_block_and_sky(
                    pad.nh,
                    lx + 1,
                    ly + 1,
                    lz + 1,
                    self_idx,
                    block_flags(lut, state),
                );
                bl = bl.max(sbl);
                sl = sl.max(ssl);
                if !n_opaque {
                    let [dx, dy, dz] = dom_face.normal();
                    let (nbl, nsl) = pad.pad.sample_pad_block_and_sky(
                        pad.nh,
                        (lx as isize + 1 + dx as isize) as usize,
                        (ly as isize + 1 + dy as isize) as usize,
                        (lz as isize + 1 + dz as isize) as usize,
                        n_idx,
                        block_flags(lut, n_state),
                    );
                    bl = bl.max(nbl);
                    sl = sl.max(nsl);
                }
            }
            let eff_bl = bl.max(props.light_emission).min(15) as f32;
            let eff_sl = sl.min(15) as f32;
            let shade = if q.shade { face_shade(dom_face) } else { 1.0 };
            let sky_dom = compute_sky_dominance(eff_sl, eff_bl);
            let color_shade = combine_tint_shade(tint, shade, sky_dom);
            let light_uv = light_levels_to_uv(eff_bl, eff_sl);

            for i in 0..4 {
                let p = q.positions[i];
                let uv = q.uvs[i];
                verts.push(TerrainVertex {
                    pos: [x + p[0], y + p[1], z + p[2]],
                    uv: [lerp(tile.u0, tile.u1, uv[0]), lerp(tile.v0, tile.v1, uv[1])],
                    color_shade,
                    light_uv,
                });
            }
            indices.extend_from_slice(&[
                base_v,
                base_v + 1,
                base_v + 2,
                base_v,
                base_v + 2,
                base_v + 3,
            ]);
        }
    }
}
