//! Vanilla 1.8.9 block-breaking crack overlay (`destroy_stage_0`..`destroy_stage_9`)
//! mesh builders (`BreakingFour.remapVert` projection onto baked JSON quads or AABBs).

use valkyria_assets::{BakedQuad, BlockAtlas};
use valkyria_core::{BlockPos, ChunkPos, Face};
use valkyria_mesher::{BakedBlockCache, BlockNeighbors};
use valkyria_world::{ClientWorld, block_props, block_shapes::selection_bounds_for_block};

use super::TerrainVertex;
use super::baked_models::{
    dominant_face_from_normal, emit_box_face, plant_xyz_offset, should_cull_adjacent_face,
};
use super::lighting_ao::{face_from_u8, lerp};

/// Build a slightly expanded (`0.004` block) crack overlay mesh (`destroy_stage_0`..`destroy_stage_9`)
/// wrapping an arbitrary world-space AABB `[min_x, min_y, min_z, max_x, max_y, max_z]` (such as
/// slabs, stairs, chests, fences, torches, doors, etc.).
pub fn build_crack_overlay_mesh_bounds(
    bounds: [f32; 6],
    stage: u8,
    atlas: &BlockAtlas,
) -> (Vec<TerrainVertex>, Vec<u32>) {
    const CRACK_EXPAND: f32 = 0.004;
    let min = [
        bounds[0] - CRACK_EXPAND,
        bounds[1] - CRACK_EXPAND,
        bounds[2] - CRACK_EXPAND,
    ];
    let max = [
        bounds[3] + CRACK_EXPAND,
        bounds[4] + CRACK_EXPAND,
        bounds[5] + CRACK_EXPAND,
    ];
    let tile = atlas.destroy_stage_tile(stage);
    // Exact vanilla 1.8.9 `BreakingFour.remapVert` (`BreakingFour.java:28-52`):
    // map block-local coordinates within `[0..=1]` so upper slabs, trapdoors, and buttons
    // project cracks onto their true position within the block.
    let bx = bounds[0].floor();
    let by = bounds[1].floor();
    let bz = bounds[2].floor();
    let lx0 = (bounds[0] - bx).clamp(0.0, 1.0);
    let ly0 = (bounds[1] - by).clamp(0.0, 1.0);
    let lz0 = (bounds[2] - bz).clamp(0.0, 1.0);
    let lx1 = (bounds[3] - bx).clamp(lx0, 1.0);
    let ly1 = (bounds[4] - by).clamp(ly0, 1.0);
    let lz1 = (bounds[5] - bz).clamp(lz0, 1.0);

    let mut verts = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for face in Face::ALL {
        let uv = match face {
            Face::Up => [
                lerp(tile.u0, tile.u1, lx0),
                lerp(tile.v0, tile.v1, lz0),
                lerp(tile.u0, tile.u1, lx1),
                lerp(tile.v0, tile.v1, lz1),
            ],
            Face::Down => [
                lerp(tile.u0, tile.u1, lx0),
                lerp(tile.v0, tile.v1, 1.0 - lz1),
                lerp(tile.u0, tile.u1, lx1),
                lerp(tile.v0, tile.v1, 1.0 - lz0),
            ],
            Face::North => [
                lerp(tile.u0, tile.u1, 1.0 - lx1),
                lerp(tile.v0, tile.v1, 1.0 - ly1),
                lerp(tile.u0, tile.u1, 1.0 - lx0),
                lerp(tile.v0, tile.v1, 1.0 - ly0),
            ],
            Face::South => [
                lerp(tile.u0, tile.u1, lx0),
                lerp(tile.v0, tile.v1, 1.0 - ly1),
                lerp(tile.u0, tile.u1, lx1),
                lerp(tile.v0, tile.v1, 1.0 - ly0),
            ],
            Face::West => [
                lerp(tile.u0, tile.u1, lz0),
                lerp(tile.v0, tile.v1, 1.0 - ly1),
                lerp(tile.u0, tile.u1, lz1),
                lerp(tile.v0, tile.v1, 1.0 - ly0),
            ],
            Face::East => [
                lerp(tile.u0, tile.u1, 1.0 - lz1),
                lerp(tile.v0, tile.v1, 1.0 - ly1),
                lerp(tile.u0, tile.u1, 1.0 - lz0),
                lerp(tile.v0, tile.v1, 1.0 - ly0),
            ],
        };
        emit_box_face(
            &mut verts,
            &mut indices,
            face,
            min,
            max,
            uv,
            [1.0, 1.0, 1.0],
            [1.0; 4],
            [0.0, 1.0],
            0.75,
        );
    }
    (verts, indices)
}

/// Build a crack overlay mesh wrapping the exact vanilla 1.8.9 selection AABB of the block at `pos`
/// (from [`selection_bounds_for_block`]), falling back to a unit cube if unspecified.
#[cfg(test)]
pub(crate) fn build_crack_overlay_mesh_for_block(
    world: &ClientWorld,
    pos: BlockPos,
    stage: u8,
    atlas: &BlockAtlas,
) -> (Vec<TerrainVertex>, Vec<u32>) {
    let state = world.get_block(pos.x, pos.y, pos.z);
    let bounds = selection_bounds_for_block(world, pos.x, pos.y, pos.z, state)
        .map(|bb| {
            [
                bb.min_x as f32,
                bb.min_y as f32,
                bb.min_z as f32,
                bb.max_x as f32,
                bb.max_y as f32,
                bb.max_z as f32,
            ]
        })
        .unwrap_or([
            pos.x as f32,
            pos.y as f32,
            pos.z as f32,
            pos.x as f32 + 1.0,
            pos.y as f32 + 1.0,
            pos.z as f32 + 1.0,
        ]);
    build_crack_overlay_mesh_bounds(bounds, stage, atlas)
}

/// Project vanilla 1.8.9 `destroy_stage_{stage}` UVs directly onto a slice of baked JSON model
/// quads (`BlockRendererDispatcher.renderBlockDamage` + `BreakingFour.remapVert`), pushing each
/// quad outward along its face normal by `+0.002` blocks so cracks cling tightly to stairs,
/// slabs, fences, walls, brewing stands, cauldrons, anvils, and hoppers without floating in mid-air.
pub fn build_crack_overlay_mesh_from_quads(
    pos: BlockPos,
    state: u16,
    quads: &[BakedQuad],
    stage: u8,
    atlas: &BlockAtlas,
    world: Option<&ClientWorld>,
) -> (Vec<TerrainVertex>, Vec<u32>) {
    const CRACK_NORMAL_PUSH: f32 = 0.002;
    let props = block_props(state);
    let tile = atlas.destroy_stage_tile(stage);
    let (plant_ox, plant_oy, plant_oz) = plant_xyz_offset(props.id, pos.x, pos.z);
    let x = pos.x as f32 + plant_ox;
    let y = pos.y as f32 + plant_oy;
    let z = pos.z as f32 + plant_oz;

    let mut verts = Vec::with_capacity(quads.len() * 4);
    let mut indices = Vec::with_capacity(quads.len() * 6);

    for q in quads {
        if let Some(w) = world
            && let Some(cf_id) = q.cull_face
            && let Some(cf) = face_from_u8(cf_id)
        {
            let [nx, ny, nz] = cf.normal();
            let n_state = w.get_block(pos.x + nx, pos.y + ny, pos.z + nz);
            let n_props = block_props(n_state);
            if should_cull_adjacent_face(state, props, cf, n_state, n_props, true) {
                continue;
            }
        }

        let dom_face = dominant_face_from_normal(q.normal, q.cull_face);
        let n_len_sq =
            q.normal[0] * q.normal[0] + q.normal[1] * q.normal[1] + q.normal[2] * q.normal[2];
        let n_dir = if n_len_sq > 1e-8 {
            let inv = 1.0 / n_len_sq.sqrt();
            [q.normal[0] * inv, q.normal[1] * inv, q.normal[2] * inv]
        } else {
            let [nx, ny, nz] = dom_face.normal();
            [nx as f32, ny as f32, nz as f32]
        };
        let off = [
            n_dir[0] * CRACK_NORMAL_PUSH,
            n_dir[1] * CRACK_NORMAL_PUSH,
            n_dir[2] * CRACK_NORMAL_PUSH,
        ];

        let base_v = verts.len() as u32;
        for &p in &q.positions {
            // Exact vanilla 1.8.9 `BreakingFour.remapVert` (`BreakingFour.java:28-52`):
            let (u_local, v_local) = match dom_face {
                Face::Down => (p[0], 1.0 - p[2]),
                Face::Up => (p[0], p[2]),
                Face::North => (1.0 - p[0], 1.0 - p[1]),
                Face::South => (p[0], 1.0 - p[1]),
                Face::West => (p[2], 1.0 - p[1]),
                Face::East => (1.0 - p[2], 1.0 - p[1]),
            };
            let u = lerp(tile.u0, tile.u1, u_local.clamp(0.0, 1.0));
            let v = lerp(tile.v0, tile.v1, v_local.clamp(0.0, 1.0));
            verts.push(TerrainVertex {
                pos: [x + p[0] + off[0], y + p[1] + off[1], z + p[2] + off[2]],
                uv: [u, v],
                color_shade: [1.0, 1.0, 1.0, 0.75],
                light_uv: [0.0, 1.0],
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
    (verts, indices)
}

/// Build a vanilla 1.8.9 block-breaking crack overlay (`destroy_stage_0..9`) for `state` at `pos`,
/// projecting `BreakingFour` UVs directly onto its baked JSON model quads from `baked` (pushed
/// outward along each face normal by `+0.002`) whenever a baked model exists, and falling back to
/// [`build_crack_overlay_mesh_bounds`] wrapping `selection_bounds_for_block` (or a unit cube) only
/// when no baked model is available.
pub fn build_crack_overlay_mesh_for_baked(
    world: &ClientWorld,
    pos: BlockPos,
    state: u16,
    stage: u8,
    atlas: &BlockAtlas,
    baked: Option<&BakedBlockCache>,
) -> (Vec<TerrainVertex>, Vec<u32>) {
    let props = block_props(state);
    if let Some(cache) = baked
        && !props.opaque
    {
        let mut nb = BlockNeighbors {
            north: world.get_block(pos.x, pos.y, pos.z - 1),
            south: world.get_block(pos.x, pos.y, pos.z + 1),
            west: world.get_block(pos.x - 1, pos.y, pos.z),
            east: world.get_block(pos.x + 1, pos.y, pos.z),
            below: world.get_block(pos.x, pos.y - 1, pos.z),
            above: world.get_block(pos.x, pos.y + 1, pos.z),
            ..Default::default()
        };
        if props.id == 55 {
            nb.north_up = world.get_block(pos.x, pos.y + 1, pos.z - 1);
            nb.south_up = world.get_block(pos.x, pos.y + 1, pos.z + 1);
            nb.west_up = world.get_block(pos.x - 1, pos.y + 1, pos.z);
            nb.east_up = world.get_block(pos.x + 1, pos.y + 1, pos.z);
            nb.north_down = world.get_block(pos.x, pos.y - 1, pos.z - 1);
            nb.south_down = world.get_block(pos.x, pos.y - 1, pos.z + 1);
            nb.west_down = world.get_block(pos.x - 1, pos.y - 1, pos.z);
            nb.east_down = world.get_block(pos.x + 1, pos.y - 1, pos.z);
        }
        let baked_quads_opt = if props.id == 140
            && (0..=255).contains(&pos.y)
            && let Some(col) = world
                .chunks
                .get(&ChunkPos::new(pos.x.div_euclid(16), pos.z.div_euclid(16)))
            && let Some(&(pot_item_id, pot_meta)) = col.flower_pots.get(&[
                pos.x.rem_euclid(16) as u8,
                pos.y as u8,
                pos.z.rem_euclid(16) as u8,
            ]) {
            let var = valkyria_mesher::flower_pot_variant_from_te(pot_item_id, pot_meta as u16);
            cache.get("flower_pot", var)
        } else {
            cache.get_for_state_full_at(state, &nb, pos.x, pos.y, pos.z)
        };
        if let Some(quads) = baked_quads_opt
            && !quads.is_empty()
        {
            return build_crack_overlay_mesh_from_quads(pos, state, quads, stage, atlas, Some(world));
        }
    }

    let bounds = selection_bounds_for_block(world, pos.x, pos.y, pos.z, state)
        .map(|bb| {
            [
                bb.min_x as f32,
                bb.min_y as f32,
                bb.min_z as f32,
                bb.max_x as f32,
                bb.max_y as f32,
                bb.max_z as f32,
            ]
        })
        .unwrap_or([
            pos.x as f32,
            pos.y as f32,
            pos.z as f32,
            pos.x as f32 + 1.0,
            pos.y as f32 + 1.0,
            pos.z as f32 + 1.0,
        ]);
    build_crack_overlay_mesh_bounds(bounds, stage, atlas)
}

/// Build a slightly expanded (`0.004` block) cube mesh for a breaking block's vanilla 1.8.9
/// crack overlay (`destroy_stage_0`..`destroy_stage_9`).
pub fn build_crack_overlay_mesh(
    pos: BlockPos,
    stage: u8,
    atlas: &BlockAtlas,
) -> (Vec<TerrainVertex>, Vec<u32>) {
    build_crack_overlay_mesh_bounds(
        [
            pos.x as f32,
            pos.y as f32,
            pos.z as f32,
            pos.x as f32 + 1.0,
            pos.y as f32 + 1.0,
            pos.z as f32 + 1.0,
        ],
        stage,
        atlas,
    )
}
