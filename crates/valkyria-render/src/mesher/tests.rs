use super::*;
use std::collections::HashMap;

fn dummy_atlas() -> BlockAtlas {
    let mut tiles = HashMap::new();
    tiles.insert(
        "__missing__".to_owned(),
        AtlasTile {
            u0: 0.0,
            v0: 0.0,
            u1: 0.25,
            v1: 0.25,
            tile_index: 0,
        },
    );
    BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: vec![255u8; 64 * 64 * 4],
        tiles,
    }
}

#[test]
fn lighting_curve_and_tint_bounds() {
    assert!((light_curve(0) - 0.0).abs() < 1e-6);
    assert!((light_curve(15) - 1.0).abs() < 1e-6);
    assert!(light_curve(7) > 0.15 && light_curve(7) < 0.35);

    let dark = compute_light_rgb(0, 0);
    assert!((dark[0] - 0.06).abs() < 1e-6);
    assert!((dark[1] - 0.06).abs() < 1e-6);
    assert!((dark[2] - 0.06).abs() < 1e-6);

    let day = compute_light_rgb(0, 15);
    assert_eq!(day, [1.0, 1.0, 1.0]);

    let torch = compute_light_rgb(14, 0);
    assert!(torch[0] > torch[1] && torch[1] > torch[2]);
}

#[test]
fn mesh_chunk_separates_opaque_and_translucent_and_all_shapes() {
    let atlas = dummy_atlas();
    let mut world = ClientWorld::new();

    // FullCube solid
    world.apply_block_change(2, 64, 2, blocks::STONE);
    // Translucent liquid (water)
    world.apply_block_change(4, 64, 2, blocks::WATER);
    // Adjacent water should cull shared face
    world.apply_block_change(5, 64, 2, blocks::WATER);
    // Cross plant (tallgrass id 31, meta 1)
    world.apply_block_change(6, 64, 2, (31 << 4) | 1);
    // SlabBottom (stone slab id 44)
    world.apply_block_change(8, 64, 2, 44 << 4);
    // FlatLayer (snow layer id 78)
    world.apply_block_change(10, 64, 2, 78 << 4);
    // Torch (id 50)
    world.apply_block_change(12, 64, 2, 50 << 4);

    let cm = mesh_chunk(&world, ChunkPos::new(0, 0), &atlas);
    assert!(!cm.opaque_verts.is_empty());
    assert!(!cm.opaque_indices.is_empty());
    assert!(!cm.trans_verts.is_empty());
    assert!(!cm.trans_indices.is_empty());

    // Two adjacent water blocks: 10 visible faces * 4 verts = 40 verts;
    // 2 top faces (front+underside = 24 idx) + 2 bottom faces (12 idx) + 6 double-sided side faces (72 idx) = 108 indices
    // (matching vanilla 1.8.9 `BlockFluidRenderer.renderFluid` lines 116-121 & 210-217).
    assert_eq!(cm.trans_verts.len(), 40);
    assert_eq!(cm.trans_indices.len(), 108);
    // Water top corners slope smoothly below y + 1.0 when air is above (vanilla BlockFluidRenderer).
    assert!(
        cm.trans_verts
            .iter()
            .any(|v| v.pos[1] > 64.5 && v.pos[1] < 64.95)
    );

    // Cross block produces 8 verts, 24 indices (double-sided) on cutout buffer.
    let mut cross_only = ClientWorld::new();
    cross_only.apply_block_change(3, 64, 3, (31 << 4) | 1);
    let cm_cross = mesh_chunk(&cross_only, ChunkPos::new(0, 0), &atlas);
    assert_eq!(cm_cross.cutout_verts.len(), 8);
    assert_eq!(cm_cross.cutout_indices.len(), 24);
    assert!(cm_cross.opaque_indices.is_empty());
    assert!(cm_cross.trans_indices.is_empty());
}

#[test]
fn vertex_ao_darkens_concave_corners() {
    let atlas = dummy_atlas();
    let mut world = ClientWorld::new();
    // Floor block at (4, 64, 4) with a wall block at (5, 65, 4) creating AO on the +X edge of Up face.
    world.apply_block_change(4, 64, 4, blocks::STONE);
    world.apply_block_change(5, 65, 4, blocks::STONE);

    let cm = mesh_chunk(&world, ChunkPos::new(0, 0), &atlas);
    // Isolate the Up face quad of (4, 64, 4): all 4 vertices sit at y == 65.0 with x in [4, 5], z in [4, 5].
    let up_quad = cm
        .opaque_verts
        .chunks_exact(4)
        .find(|q| {
            q.iter().all(|v| {
                (v.pos[1] - 65.0).abs() < 1e-5
                    && v.pos[0] >= 4.0 - 1e-5
                    && v.pos[0] <= 5.0 + 1e-5
                    && v.pos[2] >= 4.0 - 1e-5
                    && v.pos[2] <= 5.0 + 1e-5
            })
        })
        .expect("Up face quad of (4, 64, 4)");
    let min_r = up_quad
        .iter()
        .map(|v| v.color_shade[0])
        .fold(f32::INFINITY, f32::min);
    let max_r = up_quad
        .iter()
        .map(|v| v.color_shade[0])
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        min_r < max_r * 0.85,
        "expected concave AO darkening on +X edge, min_r={min_r}, max_r={max_r}"
    );
    // Open sky block encodes sky_dom ~ 1.0 in color_shade[3].
    assert!(up_quad.iter().all(|v| v.color_shade[3] > 0.95));
}

fn set_voxel_light(world: &mut ClientWorld, wx: i32, wy: i32, wz: i32, block: u8, sky: u8) {
    let cp = ChunkPos::new(wx >> 4, wz >> 4);
    let col = world
        .chunks
        .entry(cp)
        .or_insert_with(|| ChunkColumn::new(cp));
    let sec_idx = (wy >> 4) as usize;
    let sec = col.sections[sec_idx]
        .get_or_insert_with(valkyria_world::ChunkSection::new_empty);
    let lx = (wx & 15) as usize;
    let ly = (wy & 15) as usize;
    let lz = (wz & 15) as usize;
    sec.set_block_light(lx, ly, lz, block);
    sec.set_sky_light(lx, ly, lz, sky);
}

#[test]
fn sky_dom_encoding_open_sky_vs_enclosed_torch_and_outdoor_torch() {
    // Direct curve checks
    assert!(compute_sky_dominance(15.0, 0.0) > 0.95);
    assert!((compute_sky_dominance(0.0, 14.0) - 0.0).abs() < 1e-6);
    assert!((compute_sky_dominance(15.0, 14.0) - 0.0).abs() < 1e-6);
    assert!((compute_sky_dominance(0.0, 0.0) - 0.0).abs() < 1e-6);
    let mid = compute_sky_dominance(15.0, 8.0);
    assert!(mid > 0.4 && mid < 0.8, "expected intermediate sky_dom={mid}");

    let atlas = dummy_atlas();

    // 1. Open sky stone block -> sky_dom ~ 1.0
    let mut sky_world = ClientWorld::new();
    sky_world.apply_block_change(4, 64, 4, blocks::STONE);
    let sky_mesh = mesh_chunk(&sky_world, ChunkPos::new(0, 0), &atlas);
    let sky_top = sky_mesh
        .opaque_verts
        .chunks_exact(4)
        .find(|q| q.iter().all(|v| (v.pos[1] - 65.0).abs() < 1e-5))
        .expect("Up face quad of open sky stone");
    assert!(
        sky_top.iter().all(|v| v.color_shade[3] > 0.95),
        "open sky top face should have sky_dom ~ 1.0, got {:?}",
        sky_top.iter().map(|v| v.color_shade[3]).collect::<Vec<_>>()
    );

    // 2. Enclosed torch-lit stone block (sky=0, block=14 around y=65) -> sky_dom ~ 0.0 & warm RGB
    let mut cave_world = ClientWorld::new();
    cave_world.apply_block_change(4, 64, 4, blocks::STONE);
    for dz in -1..=1 {
        for dx in -1..=1 {
            set_voxel_light(&mut cave_world, 4 + dx, 65, 4 + dz, 14, 0);
        }
    }
    let cave_mesh = mesh_chunk(&cave_world, ChunkPos::new(0, 0), &atlas);
    let cave_top = cave_mesh
        .opaque_verts
        .chunks_exact(4)
        .find(|q| q.iter().all(|v| (v.pos[1] - 65.0).abs() < 1e-5))
        .expect("Up face quad of torch-lit cave stone");
    assert!(
        cave_top.iter().all(|v| v.color_shade[3] < 0.01),
        "enclosed torch-lit top face should have sky_dom ~ 0.0, got {:?}",
        cave_top.iter().map(|v| v.color_shade[3]).collect::<Vec<_>>()
    );
    // Dynamic light_uv carries exact (block_light=14/15, sky_light=0) for live 16x16 lightmap sampling.
    assert!(
        cave_top
            .iter()
            .all(|v| (v.light_uv[0] - 14.0 / 15.0).abs() < 0.05 && v.light_uv[1] < 0.01),
        "expected cave torch light_uv ~(14/15, 0), got {:?}",
        cave_top.iter().map(|v| v.light_uv).collect::<Vec<_>>()
    );

    // 3. Torch block itself under open sky -> sky_dom == 0.0 (self-emissive 14) on cutout layer
    let mut torch_world = ClientWorld::new();
    torch_world.apply_block_change(6, 64, 6, 50 << 4);
    let torch_mesh = mesh_chunk(&torch_world, ChunkPos::new(0, 0), &atlas);
    assert!(!torch_mesh.cutout_verts.is_empty());
    assert!(torch_mesh.cutout_verts.iter().all(|v| v.color_shade[3] < 0.01));
}

#[test]
fn translucent_culling_stained_glass_colors_and_ice() {
    let atlas = dummy_atlas();

    // Two adjacent RED stained glass (95:14) -> shared face culled (10 faces = 40 verts)
    let mut same_glass = ClientWorld::new();
    same_glass.apply_block_change(4, 64, 4, (95 << 4) | 14);
    same_glass.apply_block_change(5, 64, 4, (95 << 4) | 14);
    let cm_same = mesh_chunk(&same_glass, ChunkPos::new(0, 0), &atlas);
    assert_eq!(cm_same.trans_verts.len(), 40);

    // Adjacent RED (95:14) and BLUE (95:11) stained glass -> shared faces NOT culled (12 faces = 48 verts)
    let mut diff_glass = ClientWorld::new();
    diff_glass.apply_block_change(4, 64, 4, (95 << 4) | 14);
    diff_glass.apply_block_change(5, 64, 4, (95 << 4) | 11);
    let cm_diff = mesh_chunk(&diff_glass, ChunkPos::new(0, 0), &atlas);
    assert_eq!(cm_diff.trans_verts.len(), 48);

    // Adjacent ice (79) blocks -> shared face culled (10 faces = 40 verts)
    let mut ice_world = ClientWorld::new();
    ice_world.apply_block_change(4, 64, 4, 79 << 4);
    ice_world.apply_block_change(5, 64, 4, 79 << 4);
    let cm_ice = mesh_chunk(&ice_world, ChunkPos::new(0, 0), &atlas);
    assert_eq!(cm_ice.trans_verts.len(), 40);
}

#[test]
fn water_and_lava_fold_face_shade_and_encode_sky_dom() {
    let atlas = dummy_atlas();
    let mut world = ClientWorld::new();
    // Open-sky water at (4, 64, 4)
    world.apply_block_change(4, 64, 4, blocks::WATER);
    // Lava at (8, 64, 4) (solid layer, self-emissive -> sky_dom == 0.0)
    world.apply_block_change(8, 64, 4, 11 << 4);

    let cm = mesh_chunk(&world, ChunkPos::new(0, 0), &atlas);
    assert!(!cm.trans_verts.is_empty());
    assert!(
        cm.trans_verts.iter().all(|v| v.color_shade[3] > 0.95),
        "open-sky water must encode sky_dom ~ 1.0"
    );
    assert!(!cm.opaque_verts.is_empty());
    assert!(
        cm.opaque_verts.iter().all(|v| v.color_shade[3] < 0.01),
        "lava must encode sky_dom == 0.0 so it glows at midnight"
    );
}

#[test]
fn crack_overlay_mesh_has_exact_expansion_and_destroy_stage_uvs() {
    let mut atlas = dummy_atlas();
    atlas.tiles.insert(
        "destroy_stage_5".to_owned(),
        AtlasTile {
            u0: 0.5,
            v0: 0.25,
            u1: 0.75,
            v1: 0.5,
            tile_index: 6,
        },
    );
    let pos = BlockPos::new(10, 64, -3);
    let (verts, indices) = build_crack_overlay_mesh(pos, 5, &atlas);
    assert_eq!(verts.len(), 24);
    assert_eq!(indices.len(), 36);

    let min_x = verts.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
    let max_x = verts.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max);
    let min_y = verts.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
    let max_y = verts.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
    let min_z = verts.iter().map(|v| v.pos[2]).fold(f32::INFINITY, f32::min);
    let max_z = verts.iter().map(|v| v.pos[2]).fold(f32::NEG_INFINITY, f32::max);

    assert!((min_x - 9.996).abs() < 1e-5);
    assert!((max_x - 11.004).abs() < 1e-5);
    assert!((min_y - 63.996).abs() < 1e-5);
    assert!((max_y - 65.004).abs() < 1e-5);
    assert!((min_z - (-3.004)).abs() < 1e-5);
    assert!((max_z - (-1.996)).abs() < 1e-5);

    for v in &verts {
        assert!((0.5..=0.75).contains(&v.uv[0]), "unexpected crack u={}", v.uv[0]);
        assert!((0.25..=0.5).contains(&v.uv[1]), "unexpected crack v={}", v.uv[1]);
    }
}

#[test]
fn mesh_chunk_with_baked_emits_real_stairs_and_connected_fence_quads() {
    let jar_path = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if !jar_path.exists() {
        return;
    }
    let mut assets = valkyria_assets::VanillaAssets::open(jar_path).expect("open client.zip");
    let atlas = assets.build_block_atlas().expect("build block atlas");
    let mut cache = BakedBlockCache::new();
    {
        let mut resolver = assets.model_resolver();
        cache.preload_common(&mut resolver);
    }

    let mut world = ClientWorld::new();
    // Oak stairs (53) facing east, bottom half
    world.apply_block_change(4, 64, 4, 53 << 4);
    // Oak fence (85) connected to a stone block on the east (+X)
    world.apply_block_change(8, 64, 4, 85 << 4);
    world.apply_block_change(9, 64, 4, blocks::STONE);
    // Tall grass (31, meta 1) to verify grass tinting on baked cross quad
    world.apply_block_change(6, 64, 4, (31 << 4) | 1);

    let fallback = mesh_chunk(&world, ChunkPos::new(0, 0), &atlas);
    let baked = mesh_chunk_with_baked(&world, ChunkPos::new(0, 0), &atlas, Some(&cache));

    // Baked oak stairs + connected fence produce significantly more quads than fallback full cubes.
    assert!(
        baked.opaque_verts.len() > fallback.opaque_verts.len(),
        "baked ({}) should have more vertices than fallback ({})",
        baked.opaque_verts.len(),
        fallback.opaque_verts.len()
    );
    // Verify grass tint applied to tall grass (green channel > red and blue) and open sky_dom ~ 1.0
    let grass_verts: Vec<_> = baked
        .cutout_verts
        .iter()
        .filter(|v| v.pos[0] >= 6.0 && v.pos[0] <= 7.0 && v.pos[2] >= 4.0 && v.pos[2] <= 5.0)
        .collect();
    assert!(!grass_verts.is_empty());
    assert!(
        grass_verts
            .iter()
            .all(|v| v.color_shade[1] > v.color_shade[0]
                && v.color_shade[1] > v.color_shade[2]
                && v.color_shade[3] > 0.95)
    );

    // Verify baked stairs & fence receive smooth AO + open sky_dom (~1.0), and desert biome tint
    // changes tall grass tint via 3x3 biome blending.
    let stair_verts: Vec<_> = baked
        .opaque_verts
        .iter()
        .filter(|v| v.pos[0] >= 4.0 && v.pos[0] <= 5.0 && v.pos[2] >= 4.0 && v.pos[2] <= 5.0)
        .collect();
    assert!(!stair_verts.is_empty());
    assert!(stair_verts.iter().all(|v| v.color_shade[3] > 0.95));

    // Put a stone block next to the oak stairs at (4, 64, 5) so AO darkens corners touching z=5.
    world.apply_block_change(4, 64, 5, blocks::STONE);
    // Set chunk biome to Desert (2) so tall grass shifts yellower (higher red channel than Plains).
    let plains_r = grass_verts[0].color_shade[0];
    world
        .chunks
        .get_mut(&ChunkPos::new(0, 0))
        .unwrap()
        .biomes
        .fill(2);
    let desert_baked = mesh_chunk_with_baked(&world, ChunkPos::new(0, 0), &atlas, Some(&cache));
    let desert_grass_r = desert_baked
        .cutout_verts
        .iter()
        .find(|v| v.pos[0] >= 6.0 && v.pos[0] <= 7.0 && v.pos[2] >= 4.0 && v.pos[2] <= 5.0)
        .expect("desert tall grass verts")
        .color_shade[0];
    assert!(
        desert_grass_r > plains_r + 0.1,
        "3x3 biome tint should shift baked tall grass red channel in Desert: plains={plains_r}, desert={desert_grass_r}"
    );
    // Check oak stairs top/step vertices show smooth AO variation next to stone wall at z=5
    let stair_up_r: Vec<f32> = desert_baked
        .opaque_verts
        .iter()
        .filter(|v| {
            v.pos[0] >= 4.0
                && v.pos[0] <= 5.0
                && v.pos[2] >= 4.0
                && v.pos[2] <= 5.0
                && (v.pos[1] - 64.5).abs() < 1e-4
        })
        .map(|v| v.color_shade[0])
        .collect();
    if !stair_up_r.is_empty() {
        let min_r = stair_up_r.iter().copied().fold(f32::INFINITY, f32::min);
        let max_r = stair_up_r.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            min_r < max_r,
            "baked stair step should show smooth AO gradient next to wall: min={min_r}, max={max_r}"
        );
    }
}

#[test]
fn redstone_wire_tint_follows_vanilla_power_formula_and_skips_tile_entities() {
    // Power 0 -> dark red [0.3, 0.0, 0.0], Power 15 -> bright red [1.0, 0.2, 0.0]
    let p0 = redstone_wire_tint(0);
    assert!((p0[0] - 0.3).abs() < 1e-6 && p0[1] == 0.0 && p0[2] == 0.0);
    let p15 = redstone_wire_tint(15);
    assert!((p15[0] - 1.0).abs() < 1e-6 && (p15[1] - 0.2).abs() < 1e-5 && p15[2] == 0.0);

    let atlas = dummy_atlas();
    let mut world = ClientWorld::new();
    // Chest, ender chest, trapped chest, standing/wall signs, skulls, banners, and end portal
    // -> zero terrain faces (3D TESR pass draws them with zero Z-fighting).
    world.apply_block_change(2, 64, 2, (54 << 4) | 3);
    world.apply_block_change(4, 64, 2, (130 << 4) | 3);
    world.apply_block_change(6, 64, 2, (146 << 4) | 3);
    world.apply_block_change(8, 64, 2, 63 << 4);
    world.apply_block_change(10, 64, 2, (68 << 4) | 3);
    world.apply_block_change(12, 64, 2, (144 << 4) | 1);
    world.apply_block_change(14, 64, 2, 176 << 4);
    world.apply_block_change(14, 64, 4, (177 << 4) | 2);
    world.apply_block_change(12, 64, 4, 119 << 4);
    let te_mesh = mesh_chunk(&world, ChunkPos::new(0, 0), &atlas);
    assert!(
        te_mesh.is_empty(),
        "chests, signs, skulls, banners, and end portal must emit no terrain faces"
    );

    // Crack overlay for bottom slab wraps [0..0.5] height instead of 1x1x1 cube
    let mut slab_world = ClientWorld::new();
    slab_world.apply_block_change(3, 64, 3, 44 << 4);
    let (cv, ci) = build_crack_overlay_mesh_for_block(
        &slab_world,
        BlockPos::new(3, 64, 3),
        4,
        &atlas,
    );
    assert_eq!(cv.len(), 24);
    assert_eq!(ci.len(), 36);
    let crack_max_y = cv.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
    assert!(
        (crack_max_y - 64.504).abs() < 1e-4,
        "slab crack overlay should wrap y=64.504, got {crack_max_y}"
    );
}

#[test]
fn sort_translucent_mesh_by_camera_orders_quads_back_to_front() {
    let make_quad = |z: f32, verts: &mut Vec<TerrainVertex>, indices: &mut Vec<u32>| {
        let b = verts.len() as u32;
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            verts.push(TerrainVertex {
                pos: [dx, dy, z],
                uv: [0.0, 0.0],
                color_shade: [1.0; 4],
                light_uv: [0.0, 1.0],
            });
        }
        indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    };

    let mut verts = Vec::new();
    let mut indices = Vec::new();
    make_quad(2.0, &mut verts, &mut indices);  // near
    make_quad(10.0, &mut verts, &mut indices); // far
    make_quad(6.0, &mut verts, &mut indices);  // mid

    // Camera at origin looking toward +Z: expected back-to-front order is z = 10 -> 6 -> 2.
    sort_translucent_mesh_by_camera(&verts, &mut indices, [0.5, 0.5, 0.0]);
    let z_order: Vec<f32> = indices
        .chunks_exact(6)
        .map(|q| verts[q[0] as usize].pos[2])
        .collect();
    assert_eq!(z_order, vec![10.0, 6.0, 2.0]);

    // Move camera to z = 20 looking toward -Z: order flips to z = 2 -> 6 -> 10!
    sort_translucent_mesh_by_camera(&verts, &mut indices, [0.5, 0.5, 20.0]);
    let flipped_order: Vec<f32> = indices
        .chunks_exact(6)
        .map(|q| verts[q[0] as usize].pos[2])
        .collect();
    assert_eq!(flipped_order, vec![2.0, 6.0, 10.0]);
}

#[test]
fn water_and_lava_keep_underside_top_quad_for_backface_culled_pipelines() {
    let atlas = dummy_atlas();
    let mut water_world = ClientWorld::new();
    // Single isolated water source resting on stone: 1 top (front+underside = 12) + 4 double-sided sides (48) = 60 indices.
    water_world.apply_block_change(4, 63, 4, blocks::STONE);
    water_world.apply_block_change(4, 64, 4, blocks::WATER);
    let cm_water = mesh_chunk(&water_world, ChunkPos::new(0, 0), &atlas);
    assert_eq!(cm_water.trans_verts.len(), 20);
    assert_eq!(cm_water.trans_indices.len(), 60);

    // Single isolated lava source (no stone): 1 top (12) + 1 bottom (6) + 4 double-sided sides (48) = 66 indices.
    let mut lava_world = ClientWorld::new();
    lava_world.apply_block_change(8, 64, 4, 11 << 4);
    let cm_lava = mesh_chunk(&lava_world, ChunkPos::new(0, 0), &atlas);
    assert_eq!(cm_lava.opaque_verts.len(), 24);
    assert_eq!(cm_lava.opaque_indices.len(), 66);
    assert!(
        cm_lava
            .opaque_verts
            .iter()
            .all(|v| (v.light_uv[0] - 1.0).abs() < 1e-5 && v.light_uv[1] < 1e-5)
    );

    // The baked slime model has two translucent shells.
    let jar_path =
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if jar_path.exists() {
        let mut assets = valkyria_assets::VanillaAssets::open(jar_path).expect("open jar");
        let real_atlas = assets.build_block_atlas().expect("block atlas");
        let mut cache = BakedBlockCache::new();
        {
            let mut resolver = assets.model_resolver();
            cache.preload_common(&mut resolver);
        }
        let mut single_slime = ClientWorld::new();
        single_slime.apply_block_change(4, 64, 4, 165 << 4);
        let m1 = mesh_chunk_with_baked(&single_slime, ChunkPos::new(0, 0), &real_atlas, Some(&cache));

        let mut pair_slime = ClientWorld::new();
        pair_slime.apply_block_change(4, 64, 4, 165 << 4);
        pair_slime.apply_block_change(5, 64, 4, 165 << 4);
        let m2 = mesh_chunk_with_baked(&pair_slime, ChunkPos::new(0, 0), &real_atlas, Some(&cache));

        // The shared boundary is visible through the translucent outer
        // shell. The vanilla model contains no cullface on either shell.
        assert_eq!(m2.trans_verts.len(), m1.trans_verts.len() * 2);
        // Count complete faces on the common plane. The rims of the
        // perpendicular faces also touch x = 5 but share only one edge.
        let boundary: Vec<_> = m2.trans_verts.chunks_exact(4)
            .filter(|quad| quad.iter().all(|v| (v.pos[0] - 5.0).abs() < 1e-5))
            .collect();
        assert_eq!(boundary.len(), 2);
        let winding = |face: &[TerrainVertex]| {
            let [a, b, c] = [face[0].pos, face[1].pos, face[2].pos];
            (b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1])
        };
        assert_eq!(winding(boundary[0]) * winding(boundary[1]), -1.0);

        pair_slime.apply_block_change(5, 64, 4, blocks::STONE);
        let mixed = mesh_chunk_with_baked(&pair_slime, ChunkPos::new(0, 0), &real_atlas, Some(&cache));
        assert_eq!(mixed.trans_verts.len(), m1.trans_verts.len());
    }
}

#[test]
fn snowy_ground_uses_untinted_grass_top_for_all_three_ground_states() {
    let mut atlas = dummy_atlas();
    atlas.tiles.insert(
        "grass_top".to_owned(),
        AtlasTile {
            u0: 0.75,
            v0: 0.0,
            u1: 1.0,
            v1: 0.25,
            tile_index: 3,
        },
    );
    for state in [2 << 4, (3 << 4) | 2, 110 << 4] {
        let mut world = ClientWorld::new();
        world.apply_block_change(4, 64, 4, state);
        world.apply_block_change(4, 65, 4, (78 << 4) | 3);
        let mesh = mesh_chunk(&world, ChunkPos::new(0, 0), &atlas);
        let top: Vec<_> = mesh.opaque_verts.iter().filter(|v| v.uv[0] >= 0.749).collect();
        assert_eq!(top.len(), 4, "snowy state {state:#x}");
        for v in top {
            assert!((v.pos[1] - 65.0).abs() < 1e-5);
            let [r, g, b, _] = v.color_shade;
            assert_eq!(r, g);
            assert_eq!(g, b);
        }
    }
}

#[test]
fn slabs_farmland_grass_overlay_horizontal_logs_and_down_uv_parity() {
    let mut atlas = dummy_atlas();
    atlas.tiles.insert(
        "grass_side_overlay".to_owned(),
        AtlasTile {
            u0: 0.25,
            v0: 0.0,
            u1: 0.5,
            v1: 0.25,
            tile_index: 1,
        },
    );
    atlas.tiles.insert(
        "grass_side_snowed".to_owned(),
        AtlasTile {
            u0: 0.5,
            v0: 0.0,
            u1: 0.75,
            v1: 0.25,
            tile_index: 2,
        },
    );

    // 1. Slab with (0, 0) self light (vanilla lightOpacity=255) under open sky (0, 15) must NOT be pitch black.
    let mut slab_world = ClientWorld::new();
    slab_world.apply_block_change(4, 64, 4, 44 << 4);
    set_voxel_light(&mut slab_world, 4, 64, 4, 0, 0);
    set_voxel_light(&mut slab_world, 4, 65, 4, 0, 15);
    let slab_mesh = mesh_chunk(&slab_world, ChunkPos::new(0, 0), &atlas);
    assert!(
        slab_mesh.opaque_verts.iter().all(|v| v.light_uv[1] > 0.9),
        "slab with (0,0) self light must sample neighbor sky light, got {:?}",
        slab_mesh
            .opaque_verts
            .iter()
            .map(|v| v.light_uv)
            .collect::<Vec<_>>()
    );

    // 2. Grass side emits biome-tinted overlay on cutout layer; snow above switches to grass_side_snowed (no overlay).
    let mut grass_world = ClientWorld::new();
    grass_world.apply_block_change(4, 64, 4, 2 << 4);
    let grass_mesh = mesh_chunk(&grass_world, ChunkPos::new(0, 0), &atlas);
    // 6 base faces on solid (24 verts) + 4 side overlays on cutout (16 verts) = 40 total verts
    assert_eq!(grass_mesh.opaque_verts.len(), 24);
    assert_eq!(grass_mesh.cutout_verts.len(), 16);

    let mut snowy_world = ClientWorld::new();
    snowy_world.apply_block_change(4, 64, 4, 2 << 4);
    snowy_world.apply_block_change(4, 65, 4, 78 << 4); // snow layer above
    let snowy_mesh = mesh_chunk(&snowy_world, ChunkPos::new(0, 0), &atlas);
    assert!(
        snowy_mesh
            .opaque_verts
            .iter()
            .any(|v| (v.uv[0] - 0.5).abs() < 1e-5),
        "snowy grass side should use grass_side_snowed tile"
    );

    // 3. Horizontal log (17, axis=X -> meta 4) rotates side UVs 90 degrees vs vertical log (meta 0).
    let mut log_v_world = ClientWorld::new();
    log_v_world.apply_block_change(4, 64, 4, 17 << 4);
    let log_v = mesh_chunk(&log_v_world, ChunkPos::new(0, 0), &atlas);
    let mut log_x_world = ClientWorld::new();
    log_x_world.apply_block_change(4, 64, 4, (17 << 4) | 4);
    let log_x = mesh_chunk(&log_x_world, ChunkPos::new(0, 0), &atlas);
    let north_uvs = |cm: &ChunkMeshData| -> Vec<[f32; 2]> {
        cm.opaque_verts
            .chunks_exact(4)
            .find(|q| q.iter().all(|v| (v.pos[2] - 4.0).abs() < 1e-5))
            .expect("north face")
            .iter()
            .map(|v| v.uv)
            .collect()
    };
    assert_ne!(north_uvs(&log_v), north_uvs(&log_x));

    // 4. Face::Down V-coordinate matches models.rs (z0 -> v1, z1 -> v0).
    let down_quad = log_v
        .opaque_verts
        .chunks_exact(4)
        .find(|q| q.iter().all(|v| (v.pos[1] - 64.0).abs() < 1e-5))
        .expect("down face");
    let v_at_z0 = down_quad.iter().find(|v| (v.pos[2] - 4.0).abs() < 1e-5).unwrap().uv[1];
    let v_at_z1 = down_quad.iter().find(|v| (v.pos[2] - 5.0).abs() < 1e-5).unwrap().uv[1];
    assert!(
        v_at_z0 > v_at_z1,
        "Face::Down must map z0 -> v1 and z1 -> v0 matching FaceBakery: z0={v_at_z0}, z1={v_at_z1}"
    );

    // 5. Lily pad (111) fixed tint 0x208030 (cutout layer)
    let mut lily_world = ClientWorld::new();
    lily_world.apply_block_change(4, 64, 4, 111 << 4);
    let lily_mesh = mesh_chunk(&lily_world, ChunkPos::new(0, 0), &atlas);
    assert!(
        !lily_mesh.cutout_verts.is_empty()
            && lily_mesh
                .cutout_verts
                .iter()
                .all(|v| v.color_shade[1] > v.color_shade[0] && v.color_shade[1] > v.color_shade[2])
    );
}

#[test]
fn biome_colormap_189_covers_all_vanilla_biomes_and_matches_real_jar_colormaps() {
    assert_eq!(VANILLA_189_BIOME_IDS.len(), 61);

    // Verify distinct exact 1.8.9 colors for key biomes including cold beaches/oceans,
    // Swampland, Mesa, Roofed Forest, Jungle, Desert, Savanna, Taiga, MushroomIsland.
    assert_eq!(biome_tint_hex_189(1, TintKind::Grass), 0x91_BD_59);   // Plains
    assert_eq!(biome_tint_hex_189(2, TintKind::Grass), 0xBF_B7_55);   // Desert
    assert_eq!(biome_tint_hex_189(6, TintKind::Grass), 0x6A_70_39);   // Swampland
    assert_eq!(biome_tint_hex_189(6, TintKind::Water), 0xE0_FF_AE);   // Swampland water
    assert_eq!(biome_tint_hex_189(10, TintKind::Grass), 0x80_B4_97);  // FrozenOcean
    assert_eq!(biome_tint_hex_189(14, TintKind::Grass), 0x55_C9_3F);  // MushroomIsland
    assert_eq!(biome_tint_hex_189(21, TintKind::Grass), 0x59_C9_3C);  // Jungle
    assert_eq!(biome_tint_hex_189(25, TintKind::Grass), 0x8A_B6_89);  // StoneBeach
    assert_eq!(biome_tint_hex_189(26, TintKind::Grass), 0x83_B5_93);  // ColdBeach
    assert_eq!(biome_tint_hex_189(29, TintKind::Grass), 0x50_7A_32);  // Roofed Forest
    assert_eq!(biome_tint_hex_189(35, TintKind::Grass), 0xBF_B7_55);  // Savanna
    assert_eq!(biome_tint_hex_189(37, TintKind::Grass), 0x90_81_4D);  // Mesa grass
    assert_eq!(biome_tint_hex_189(37, TintKind::Foliage), 0x9E_81_4D);// Mesa foliage
    assert_eq!(biome_tint_hex_189(5, TintKind::Grass), 0x86_B7_83);   // Taiga

    // Verify real `grass.png` & `foliage.png` sampling matches `biome_tint_hex_189` on client.zip!
    let jar_path =
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if jar_path.exists() {
        let mut assets = valkyria_assets::VanillaAssets::open(jar_path).expect("open jar");
        let grass = assets
            .load_rgba_texture("assets/minecraft/textures/colormap/grass.png")
            .expect("grass.png");
        let foliage = assets
            .load_rgba_texture("assets/minecraft/textures/colormap/foliage.png")
            .expect("foliage.png");

        for &id in &VANILLA_189_BIOME_IDS {
            // Skip hardcoded-override biomes (Swampland, Roofed Forest grass, Mesa).
            if matches!(id, 6 | 134 | 29 | 157 | 37 | 38 | 39 | 165 | 166 | 167) {
                continue;
            }
            let climate = biome_climate_189(id);
            let g_png = sample_colormap_256(&grass.rgba, climate.temperature, climate.rainfall);
            let g_tbl = biome_tint_rgb_189(id, TintKind::Grass);
            let f_png =
                sample_colormap_256(&foliage.rgba, climate.temperature, climate.rainfall);
            let f_tbl = biome_tint_rgb_189(id, TintKind::Foliage);
            for ch in 0..3 {
                assert!(
                    (g_png[ch] - g_tbl[ch]).abs() < 1e-5,
                    "biome {id} grass ch {ch}: png={} tbl={}",
                    g_png[ch],
                    g_tbl[ch]
                );
                assert!(
                    (f_png[ch] - f_tbl[ch]).abs() < 1e-5,
                    "biome {id} foliage ch {ch}: png={} tbl={}",
                    f_png[ch],
                    f_tbl[ch]
                );
            }
        }
    }
}

#[test]
fn end_portal_frame_eye_pops_3d_cube_and_fancy_vs_fast_leaves_and_slab_culling() {
    let atlas = dummy_atlas();

    // 1. Non-opaque blocks (Glass, Fancy Leaves, End Portal Frame) NEVER cull adjacent full opaque stone!
    for non_opaque in [20u16 << 4, 18 << 4, 120 << 4] {
        let mut w = ClientWorld::new();
        w.apply_block_change(4, 64, 4, blocks::STONE);
        w.apply_block_change(5, 64, 4, non_opaque);
        let m = mesh_chunk(&w, ChunkPos::new(0, 0), &atlas);
        // Stone's East face (x == 5.0, y in [64..65], z in [4..5]) MUST still be present!
        let has_stone_east = m.opaque_verts.chunks_exact(4).any(|q| {
            q.iter().all(|v| (v.pos[0] - 5.0).abs() < 1e-5)
                && q.iter().any(|v| (v.pos[1] - 65.0).abs() < 1e-5)
        });
        assert!(
            has_stone_east,
            "non-opaque block {non_opaque:#x} must not cull adjacent stone face"
        );
    }

    // 2. Fancy vs Fast Leaves (`BlockLeavesBase.shouldSideBeRendered` & `BlockLeaves.getBlockLayer`):
    // Two adjacent oak leaves (18:0):
    // - Fancy emits 12 faces (48 verts) on the Cutout layer (alpha-tested transparent holes)
    // - Fast culls shared face -> 10 faces (40 verts) on the Solid layer (no alpha discard -> no hollow black holes!)
    let mut leaves_world = ClientWorld::new();
    leaves_world.apply_block_change(4, 64, 4, 18 << 4);
    leaves_world.apply_block_change(5, 64, 4, 18 << 4);
    let fancy = mesh_chunk_with_options(&leaves_world, ChunkPos::new(0, 0), &atlas, None, true);
    let fast = mesh_chunk_with_options(&leaves_world, ChunkPos::new(0, 0), &atlas, None, false);
    assert_eq!(fancy.cutout_verts.len(), 48);
    assert!(fancy.opaque_verts.is_empty());
    assert_eq!(fast.opaque_verts.len(), 40);
    assert!(fast.cutout_verts.is_empty());

    // 2b. OptiFine-style 2-deep Smart Leaves culling on a 5×5×5 Fancy Spruce canopy (125 blocks):
    //     Raw unculled would emit 125 × 6 = 750 faces (3,000 verts). Keeping the outer shell +
    //     1-block-deep inner layer (2 layers of Fancy transparency from every side) while
    //     culling deep-interior faces emits 300 faces (1,200 verts) — 60% fewer leaf triangles!
    let mut spruce_canopy = ClientWorld::new();
    for y in 64..69 {
        for z in 4..9 {
            for x in 4..9 {
                spruce_canopy.apply_block_change(x, y, z, (18 << 4) | 1); // spruce leaves
            }
        }
    }
    let smart_fancy =
        mesh_chunk_with_options(&spruce_canopy, ChunkPos::new(0, 0), &atlas, None, true);
    let smart_faces = smart_fancy.cutout_verts.len() / 4;
    assert_eq!(
        smart_faces, 300,
        "5×5×5 Fancy spruce canopy with 2-deep Smart Leaves must emit 300 faces (outer 150 + 2nd-layer 150), got {smart_faces}"
    );

    // 3. Adjacent same-half slabs cull shared horizontal face (`BlockSlab.shouldSideBeRendered`).
    let mut slab_world = ClientWorld::new();
    slab_world.apply_block_change(4, 64, 4, 44 << 4);
    slab_world.apply_block_change(5, 64, 4, 44 << 4);
    let slabs = mesh_chunk(&slab_world, ChunkPos::new(0, 0), &atlas);
    assert_eq!(slabs.opaque_verts.len(), 40); // 10 faces instead of 12

    // 4. End Portal Frame (120) with baked cache: eye=false -> 6 quads (24 verts), eye=true -> 12 quads (48 verts) with Eye cube at y=65.0!
    let jar_path =
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if jar_path.exists() {
        let mut assets = valkyria_assets::VanillaAssets::open(jar_path).expect("open jar");
        let real_atlas = assets.build_block_atlas().expect("block atlas");
        let mut cache = BakedBlockCache::new();
        {
            let mut resolver = assets.model_resolver();
            cache.preload_common(&mut resolver);
        }

        let mut w_empty = ClientWorld::new();
        w_empty.apply_block_change(4, 64, 4, (120 << 4) | 2); // facing=north, eye=false
        let m_empty = mesh_chunk_with_baked(&w_empty, ChunkPos::new(0, 0), &real_atlas, Some(&cache));
        assert_eq!(m_empty.opaque_verts.len(), 24);
        let empty_max_y = m_empty
            .opaque_verts
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((empty_max_y - 64.8125).abs() < 1e-4);

        let mut w_filled = ClientWorld::new();
        w_filled.apply_block_change(4, 64, 4, (120 << 4) | 6); // facing=north, eye=true
        let m_filled = mesh_chunk_with_baked(&w_filled, ChunkPos::new(0, 0), &real_atlas, Some(&cache));
        assert_eq!(m_filled.opaque_verts.len(), 48);
        let filled_max_y = m_filled
            .opaque_verts
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((filled_max_y - 65.0).abs() < 1e-4);
    }
}

#[test]
fn block_alternatives_rotates_terrain_uvs_and_fallback_slabs_layers_have_smooth_ao() {
    let atlas = dummy_atlas();

    // 1. Grass top (`2:0`), Stone (`1:0`), Dirt (`3:0`), Sand (`12:0`), Netherrack (`87:0`),
    //    and Bedrock (`7:0`) produce multiple distinct UV orientations across positions when
    //    `block_alternatives = true`, and identical UVs when `block_alternatives = false`.
    for state in [
        2u16 << 4,
        blocks::STONE,
        3u16 << 4,
        12u16 << 4,
        87u16 << 4,
        7u16 << 4,
    ] {
        let mut world = ClientWorld::new();
        for z in 1..=6 {
            for x in 1..=6 {
                world.apply_block_change(x, 64, z, state);
            }
        }
        let alt_on = mesh_chunk_with_settings(
            &world,
            ChunkPos::new(0, 0),
            &atlas,
            None,
            MesherOptions {
                fancy_leaves: true,
                ao_enabled: true,
                block_alternatives: true,
                ..Default::default()
            },
        );
        let alt_off = mesh_chunk_with_settings(
            &world,
            ChunkPos::new(0, 0),
            &atlas,
            None,
            MesherOptions {
                fancy_leaves: true,
                ao_enabled: true,
                block_alternatives: false,
                ..Default::default()
            },
        );
        let collect_up_uv_patterns = |cm: &ChunkMeshData| -> std::collections::HashSet<[u32; 8]> {
            cm.opaque_verts
                .chunks_exact(4)
                .filter(|q| q.iter().all(|v| (v.pos[1] - 65.0).abs() < 1e-5))
                .map(|q| {
                    [
                        q[0].uv[0].to_bits(),
                        q[0].uv[1].to_bits(),
                        q[1].uv[0].to_bits(),
                        q[1].uv[1].to_bits(),
                        q[2].uv[0].to_bits(),
                        q[2].uv[1].to_bits(),
                        q[3].uv[0].to_bits(),
                        q[3].uv[1].to_bits(),
                    ]
                })
                .collect()
        };
        let on_patterns = collect_up_uv_patterns(&alt_on);
        let off_patterns = collect_up_uv_patterns(&alt_off);
        assert!(
            on_patterns.len() >= 2,
            "expected multiple block_alternatives UV patterns for state {state:#x}, got {}",
            on_patterns.len()
        );
        assert_eq!(
            off_patterns.len(),
            1,
            "expected single uniform UV pattern when block_alternatives=false for state {state:#x}"
        );
    }

    // 2. Fallback SlabBottom (44:0) and FlatLayer (78:0) receive smooth vertex AO darkening
    //    on corners adjacent to an opaque wall block when `ao_enabled = true`.
    for (state, top_y) in [(44u16 << 4, 64.5f32), (78u16 << 4, 64.125f32)] {
        let mut world = ClientWorld::new();
        world.apply_block_change(4, 64, 4, state);
        world.apply_block_change(5, 64, 4, blocks::STONE); // wall on +X edge
        let cm = mesh_chunk(&world, ChunkPos::new(0, 0), &atlas);
        let top_quad = cm
            .opaque_verts
            .chunks_exact(4)
            .find(|q| {
                q.iter().all(|v| {
                    (v.pos[1] - top_y).abs() < 1e-4
                        && v.pos[0] >= 4.0 - 1e-4
                        && v.pos[0] <= 5.0 + 1e-4
                        && v.pos[2] >= 4.0 - 1e-4
                        && v.pos[2] <= 5.0 + 1e-4
                })
            })
            .expect("top face quad for partial block");
        let min_r = top_quad
            .iter()
            .map(|v| v.color_shade[0])
            .fold(f32::INFINITY, f32::min);
        let max_r = top_quad
            .iter()
            .map(|v| v.color_shade[0])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            min_r < max_r * 0.9,
            "expected smooth AO gradient on fallback partial block {state:#x}, min_r={min_r}, max_r={max_r}"
        );
    }
}

#[test]
fn biome_colormaps_altitude_cooling_swamp_noise_and_glass_faces_against_stone() {
    let atlas = dummy_atlas();

    // BlockBreakable keeps the glass face whenever its neighbor differs.
    // The adjacent stone also keeps its own face.
    for glass_state in [20u16 << 4, (95u16 << 4) | 3] {
        let mut w = ClientWorld::new();
        w.apply_block_change(4, 64, 4, blocks::STONE);
        w.apply_block_change(5, 64, 4, glass_state);
        let m = mesh_chunk(&w, ChunkPos::new(0, 0), &atlas);
        let glass_verts = if (glass_state >> 4) == 20 {
            &m.cutout_verts
        } else {
            &m.trans_verts
        };
        assert_eq!(
            glass_verts.len(),
            24,
            "glass state {glass_state:#x} must retain its face against stone"
        );
        // Stone still has all 6 faces (24 verts) because glass is non-opaque.
        assert_eq!(m.opaque_verts.len(), 24);
    }

    // 2. Swampland 2D Perlin grass dither produces BOTH vanilla colors (0x4C763C and 0x6A7039).
    let mut saw_dark = false;
    let mut saw_olive = false;
    for z in 0..80 {
        for x in 0..80 {
            match swamp_grass_hex_189(x, z) {
                0x4C_76_3C => saw_dark = true,
                0x6A_70_39 => saw_olive = true,
                other => panic!("unexpected swamp grass hex {other:#x}"),
            }
        }
    }
    assert!(saw_dark && saw_olive, "swampland noise must produce both 0x4C763C and 0x6A7039");

    // 3. Altitude temperature cooling + sample_colormap_256 wiring in compute_biome_tint_189_at.
    let mut grad_rgba = vec![0u8; 256 * 256 * 4];
    for y in 0..256usize {
        for x in 0..256usize {
            let idx = (y * 256 + x) * 4;
            grad_rgba[idx] = x as u8;     // increases as temperature drops
            grad_rgba[idx + 1] = y as u8;
            grad_rgba[idx + 2] = 128;
            grad_rgba[idx + 3] = 255;
        }
    }
    let cm = BiomeColormapBuffers {
        grass_rgba: grad_rgba.clone(),
        foliage_rgba: grad_rgba,
    };
    let mut world = ClientWorld::new();
    world.apply_block_change(4, 64, 4, blocks::GRASS);
    let low = compute_biome_tint_189_at(&world, 4, 64, 4, TintKind::Grass, Some(&cm));
    let high = compute_biome_tint_189_at(&world, 4, 220, 4, TintKind::Grass, Some(&cm));
    assert!(
        high[0] > low[0] + 0.1,
        "altitude y=220 must sample cooler colormap coordinate than y=64: low={low:?}, high={high:?}"
    );
}

#[test]
fn temperature_noise_1234_is_deterministic_and_undulates_altitude_temp() {
    // Determinism across repeated evaluations
    let n_a = temperature_noise_1234(10.0 / 8.0, -24.0 / 8.0);
    let n_b = temperature_noise_1234(10.0 / 8.0, -24.0 / 8.0);
    assert_eq!(n_a.to_bits(), n_b.to_bits());

    // Below or at sea level (Y <= 64): exact base_temp, zero wobble
    assert_eq!(altitude_adjusted_temperature_189_at(0.8, 17, 64, -33), 0.8);
    assert_eq!(altitude_adjusted_temperature_189_at(0.2, -91, 40, 128), 0.2);

    // Above sea level (Y = 96): noise wobble var2 = noise(x/8, z/8) * 4.0 shifts effective
    // altitude organically by +/- ~4 blocks around linear cooling.
    let base_temp = 0.25_f32;
    let wy = 96;
    let linear = base_temp - (wy - 64) as f32 * (0.05 / 30.0);
    let mut min_delta = f32::INFINITY;
    let mut max_delta = f32::NEG_INFINITY;
    let mut min_var2 = f64::INFINITY;
    let mut max_var2 = f64::NEG_INFINITY;
    for z in -64..=64 {
        for x in -64..=64 {
            let var2 = temperature_noise_1234(x as f64 / 8.0, z as f64 / 8.0) * 4.0;
            min_var2 = min_var2.min(var2);
            max_var2 = max_var2.max(var2);
            let t = altitude_adjusted_temperature_189_at(base_temp, x, wy, z);
            let expected = base_temp - (var2 as f32 + wy as f32 - 64.0) * 0.05 / 30.0;
            assert!((t - expected).abs() < 1e-6);
            let delta = t - linear;
            min_delta = min_delta.min(delta);
            max_delta = max_delta.max(delta);
        }
    }
    // Simplex2d spans roughly [-0.7..+0.7] -> var2 spans roughly [-2.8..+2.8] (up to ~+/-4 blocks)
    assert!(
        min_var2 < -2.0 && max_var2 > 2.0,
        "temperatureNoise * 4.0 should wobble organically across [-4..+4] blocks, got [{min_var2}, {max_var2}]"
    );
    assert!(
        min_var2 >= -4.5 && max_var2 <= 4.5,
        "temperatureNoise * 4.0 exceeded expected +/-4-block envelope: [{min_var2}, {max_var2}]"
    );
    // Must produce both warmer and cooler patches than linear cooling at identical Y
    assert!(
        min_delta < -0.003 && max_delta > 0.003,
        "altitude temperature must undulate both above and below linear at Y={wy}: [{min_delta}, {max_delta}]"
    );
}

#[test]
fn build_crack_overlay_mesh_for_baked_clings_to_non_full_quads() {
    let atlas = dummy_atlas();
    let tile = atlas.destroy_stage_tile(6);
    let pos = BlockPos::new(5, 65, 7);
    let stair_state = 53 << 4; // oak stairs facing east, bottom half

    // Synthetic 2-quad L-step (top of bottom tread y=0.5, and riser face x=0.5)
    let quads = vec![
        BakedQuad {
            positions: [
                [0.0, 0.5, 0.0],
                [0.0, 0.5, 1.0],
                [0.5, 0.5, 1.0],
                [0.5, 0.5, 0.0],
            ],
            uvs: [[0.0, 0.0], [0.0, 1.0], [0.5, 1.0], [0.5, 0.0]],
            normal: [0.0, 1.0, 0.0],
            cull_face: None,
            tint_index: -1,
            shade: true,
            ambient_occlusion: true,
            texture_name: "planks_oak".to_string(),
        },
        BakedQuad {
            positions: [
                [0.5, 0.5, 0.0],
                [0.5, 0.5, 1.0],
                [0.5, 1.0, 1.0],
                [0.5, 1.0, 0.0],
            ],
            uvs: [[0.0, 0.5], [1.0, 0.5], [1.0, 0.0], [0.0, 0.0]],
            normal: [-1.0, 0.0, 0.0],
            cull_face: None,
            tint_index: -1,
            shade: true,
            ambient_occlusion: true,
            texture_name: "planks_oak".to_string(),
        },
        // Culled bottom quad touching opaque stone below
        BakedQuad {
            positions: [
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
            ],
            uvs: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            normal: [0.0, -1.0, 0.0],
            cull_face: Some(0), // Down
            tint_index: -1,
            shade: true,
            ambient_occlusion: true,
            texture_name: "planks_oak".to_string(),
        },
    ];

    let mut world = ClientWorld::new();
    world.apply_block_change(5, 65, 7, stair_state);
    world.apply_block_change(5, 64, 7, blocks::STONE);

    let (verts, indices) =
        build_crack_overlay_mesh_from_quads(pos, stair_state, &quads, 6, &atlas, Some(&world));
    // Bottom quad culled against stone -> exactly 2 visible quads (8 verts, 12 indices)
    assert_eq!(verts.len(), 8);
    assert_eq!(indices.len(), 12);
    // Tread quad pushed +0.002 along +Y -> y == 65.502
    for v in &verts[0..4] {
        assert!((v.pos[1] - 65.502).abs() < 1e-5, "tread y={}", v.pos[1]);
    }
    // Riser quad pushed +0.002 along -X -> x == 5.498
    for v in &verts[4..8] {
        assert!((v.pos[0] - 5.498).abs() < 1e-5, "riser x={}", v.pos[0]);
    }
    // All UVs must remain strictly inside the destroy_stage_6 atlas tile
    for v in &verts {
        assert!(v.uv[0] >= tile.u0 - 1e-6 && v.uv[0] <= tile.u1 + 1e-6);
        assert!(v.uv[1] >= tile.v0 - 1e-6 && v.uv[1] <= tile.v1 + 1e-6);
    }

    // Fallback when `baked` is None returns standard 6-face selection-bounds cube (24 verts)
    let (fb_v, fb_i) =
        build_crack_overlay_mesh_for_baked(&world, pos, stair_state, 6, &atlas, None);
    assert_eq!(fb_v.len(), 24);
    assert_eq!(fb_i.len(), 36);

    // When real client.zip baked models are available, verify stairs emit multi-box (>6) quads!
    let jar_path =
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if jar_path.exists() {
        let mut assets =
            valkyria_assets::VanillaAssets::open(jar_path).expect("open client.zip");
        let real_atlas = assets.build_block_atlas().expect("build block atlas");
        let mut cache = BakedBlockCache::new();
        {
            let mut resolver = assets.model_resolver();
            cache.preload_common(&mut resolver);
        }
        let (sv, si) = build_crack_overlay_mesh_for_baked(
            &world,
            pos,
            stair_state,
            6,
            &real_atlas,
            Some(&cache),
        );
        assert!(
            sv.len() > 24 && si.len() > 36,
            "baked oak stair crack mesh should wrap multi-element L-shape (>24 verts), got {}",
            sv.len()
        );
        // Must NOT place any vertex on the empty upper-west notch corner (x=5.0, y=66.0)
        let has_empty_notch_corner = sv
            .iter()
            .any(|v| v.pos[0] < 5.05 && v.pos[1] > 65.95);
        assert!(
            !has_empty_notch_corner,
            "oak stair crack overlay must not float in the empty upper-west step notch!"
        );
    }
}

#[test]
fn pass25_mesher_ao_culling_uv_and_double_plant_parity() {
    // 1. `cube_all_uv_rot_steps`: identity (0, 0) gives 0 on ALL 6 faces (fixes Netherrack +1 bug),
    //    and y=90 rotates Face::Up and Face::Down in opposite directions (3 vs 1).
    for face in Face::ALL {
        assert_eq!(cube_all_uv_rot_steps(face, 0, 0), 0, "identity on {face:?}");
    }
    assert_eq!(cube_all_uv_rot_steps(Face::Up, 0, 1), 3);
    assert_eq!(cube_all_uv_rot_steps(Face::Down, 0, 1), 1);
    assert_eq!(cube_all_uv_rot_steps(Face::Up, 0, 2), 2);
    assert_eq!(cube_all_uv_rot_steps(Face::Down, 0, 2), 2);
    // x=90 on North->Down gives 2, South->Up gives 0, East gives 3, West gives 1
    assert_eq!(cube_all_uv_rot_steps(Face::Up, 1, 0), 0);
    assert_eq!(cube_all_uv_rot_steps(Face::Down, 1, 0), 2);
    assert_eq!(cube_all_uv_rot_steps(Face::East, 1, 0), 3);
    assert_eq!(cube_all_uv_rot_steps(Face::West, 1, 0), 1);

    // 2. Vanilla `shouldSideBeRendered` overrides: Anvil (145), DragonEgg (122), FenceGate (107),
    //    Hopper (154), PistonHead (34) NEVER cull against opaque Stone; Farmland (60), Snow (78),
    //    and Carpet (171) NEVER cull Face::Up under opaque Stone.
    let stone_props = block_props(blocks::STONE);
    for id in [34u16, 107, 122, 145, 154, 183] {
        let st = id << 4;
        let p = block_props(st);
        for face in Face::ALL {
            assert!(
                !should_cull_adjacent_face(st, p, face, blocks::STONE, stone_props, true),
                "id={id} face={face:?} must never cull against opaque neighbor"
            );
        }
    }
    for id in [60u16, 78, 171] {
        let st = id << 4;
        let p = block_props(st);
        assert!(
            !should_cull_adjacent_face(st, p, Face::Up, blocks::STONE, stone_props, true),
            "id={id} UP face must never cull under opaque neighbor"
        );
        assert!(
            should_cull_adjacent_face(st, p, Face::Down, blocks::STONE, stone_props, true),
            "id={id} DOWN face still culls over opaque neighbor"
        );
    }

    // 3. `emit_baked_quads` applies smooth AO to `ambient_occlusion=true, shade=false` quads
    //    (e.g. Repeater/Comparator unshaded parts), with directional shade = 1.0 instead of flat lighting.
    let atlas = dummy_atlas();
    let mut world = ClientWorld::new();
    world.apply_block_change(4, 64, 4, 93 << 4); // unpowered repeater
    world.apply_block_change(5, 64, 4, blocks::STONE); // wall on +X to cast AO
    let nh = ChunkNeighborhood::new(&world, ChunkPos::new(0, 0));
    let lut = block_light_flags_lut();
    let mut pad_cache = SectionPadCache::new();
    pad_cache.populate(&nh, 0, 64, 0, lut);
    let pad = SectionPadView {
        pad: &pad_cache,
        nh: &nh,
    };
    let mut biome_cache = ChunkBiomeCache::new();
    let mut baked_tile_cache = BakedTileMicroCache::new();
    let lm = LightmapTable::new(1.0, 0.7);
    let unshaded_ao_quad = [BakedQuad {
        positions: [
            [0.0, 0.5, 0.0],
            [0.0, 0.5, 1.0],
            [1.0, 0.5, 1.0],
            [1.0, 0.5, 0.0],
        ],
        uvs: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
        normal: [0.0, 1.0, 0.0],
        cull_face: None,
        tint_index: -1,
        shade: false,
        ambient_occlusion: true,
        texture_name: "__missing__".to_string(),
    }];
    let mut qv = Vec::new();
    let mut qi = Vec::new();
    emit_baked_quads(
        &pad,
        &mut biome_cache,
        &mut baked_tile_cache,
        4,
        0,
        4,
        4,
        64,
        4,
        93 << 4,
        block_props(93 << 4),
        &unshaded_ao_quad,
        &atlas,
        lut,
        &lm,
        None,
        true,
        true,
        &mut qv,
        &mut qi,
    );
    let min_r = qv.iter().map(|v| v.color_shade[0]).fold(f32::INFINITY, f32::min);
    let max_r = qv.iter().map(|v| v.color_shade[0]).fold(f32::NEG_INFINITY, f32::max);
    assert!(
        min_r < max_r * 0.9,
        "ambient_occlusion=true, shade=false quad must still receive smooth AO gradient: min={min_r}, max={max_r}"
    );

    // 4. `BlockShape::Cross` fallback resolves DoublePlant (175) upper half (meta=8) from lower
    //    Double Tallgrass (meta=2) -> receives green biome grass tint instead of untinted sunflower!
    let mut plant_world = ClientWorld::new();
    plant_world.apply_block_change(4, 64, 4, (175 << 4) | 2); // lower double_grass
    plant_world.apply_block_change(4, 65, 4, (175 << 4) | 8); // upper half (species in lower)
    let pm = mesh_chunk(&plant_world, ChunkPos::new(0, 0), &atlas);
    let upper_verts: Vec<_> = pm
        .cutout_verts
        .iter()
        .filter(|v| v.pos[1] >= 65.5)
        .collect();
    assert!(!upper_verts.is_empty());
    assert!(
        upper_verts
            .iter()
            .all(|v| v.color_shade[1] > v.color_shade[0] && v.color_shade[1] > v.color_shade[2]),
        "upper double_grass must inherit grass tint from lower half"
    );

    // 5. `build_crack_overlay_mesh_bounds` maps upper slab [64.5..65.0] side cracks to upper
    //    half of `destroy_stage` tile (`v <= mid_v`) matching `BreakingFour.remapVert`.
    let mut crack_atlas = dummy_atlas();
    crack_atlas.tiles.insert(
        "destroy_stage_3".to_owned(),
        AtlasTile {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 1.0,
            tile_index: 3,
        },
    );
    let (uv_verts, _) = build_crack_overlay_mesh_bounds(
        [4.0, 64.5, 4.0, 5.0, 65.0, 5.0],
        3,
        &crack_atlas,
    );
    // Side faces (North/South/West/East) must have V in [0.0..=0.5], NOT [0.5..=1.0]!
    let south_quad = &uv_verts[12..16]; // Face::ALL order: Up(0..4), Down(4..8), North(8..12), South(12..16)
    assert!(
        south_quad.iter().all(|v| v.uv[1] <= 0.5 + 1e-5),
        "upper slab south crack V must lie in upper half [0..0.5], got {:?}",
        south_quad.iter().map(|v| v.uv[1]).collect::<Vec<_>>()
    );
}

#[test]
fn visgraph_section_visibility_seals_solid_walls_and_passes_open_tunnels() {
    let atlas = dummy_atlas();

    // 1. Solid 16×16×16 stone cube in section 3 (y = 48..64): SectionVisibility::NONE!
    let mut solid_world = ClientWorld::new();
    for y in 48..64 {
        for z in 0..16 {
            for x in 0..16 {
                solid_world.set_block(x, y, z, blocks::STONE);
            }
        }
    }
    let solid_mesh = mesh_chunk(&solid_world, ChunkPos::new(0, 0), &atlas);
    assert_eq!(solid_mesh.sections[3].visibility, SectionVisibility::NONE);
    assert!(solid_mesh.sections[3].has_geometry);
    assert!(solid_mesh.sections[3].opaque_end > solid_mesh.sections[3].opaque_start);
    assert_eq!(solid_mesh.sections[4].visibility, SectionVisibility::ALL);
    assert!(!solid_mesh.sections[4].has_geometry);

    // 2. Single solid horizontal floor at y = 56 inside section 3 separates Down(0) from Up(1)!
    let mut floor_world = ClientWorld::new();
    for z in 0..16 {
        for x in 0..16 {
            floor_world.set_block(x, 56, z, blocks::STONE);
        }
    }
    let floor_mesh = mesh_chunk(&floor_world, ChunkPos::new(0, 0), &atlas);
    let vis = floor_mesh.sections[3].visibility;
    assert!(!vis.is_visible(0, 1), "solid 16x16 floor must seal Down <-> Up");
    assert!(!vis.is_visible(1, 0), "solid 16x16 floor must seal Up <-> Down");
    assert!(vis.is_visible(1, 2), "Up must still reach North above the floor");
    assert!(vis.is_visible(0, 3), "Down must still reach South below the floor");

    // 3. Punching a 1-block skylight hole at (8, 56, 8) reconnects Down(0) <-> Up(1)!
    floor_world.set_block(8, 56, 8, blocks::AIR);
    let hole_mesh = mesh_chunk(&floor_world, ChunkPos::new(0, 0), &atlas);
    assert!(
        hole_mesh.sections[3].visibility.is_visible(0, 1),
        "1-block hole in floor must reconnect Down <-> Up in VisGraph"
    );
}

#[test]
#[ignore = "Phase 7B-5 chunk meshing & smooth-lighting throughput + parity hash benchmark"]
fn bench_chunk_meshing_throughput() {
    let jar_path =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar_path,
        &[],
        None,
        "en_US",
        4,
    )
    .expect("load vanilla snapshot");
    let atlas = &snapshot.block_atlas;
    let base = valkyria_assets::resource_packs::ResourcePackSource::open(&jar_path)
        .expect("open base jar");
    let stack =
        valkyria_assets::resource_packs::ResourcePackStack::with_overlays(base, Vec::new());
    let mut baked = valkyria_mesher::BakedBlockCache::new();
    let _ = baked.preload_common_from_stack(&stack);
    let cm_bufs = crate::biome_colormaps_to_buffers(&snapshot.biome_colormaps);

    let world = ClientWorld::generate_showcase(8); // 289 chunks
    let mut positions: Vec<ChunkPos> = world.chunks.keys().copied().collect();
    positions.sort_unstable_by_key(|p| (p.x, p.z));

    let hash_mesh = |m: &ChunkMeshData| -> (u64, usize, usize, usize) {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, v: u64| {
            *h ^= v;
            *h = h.wrapping_mul(0x100_0000_01b3);
        };
        for v in m
            .opaque_verts
            .iter()
            .chain(m.cutout_verts.iter())
            .chain(m.trans_verts.iter())
        {
            for f in v
                .pos
                .iter()
                .chain(v.uv.iter())
                .chain(v.color_shade.iter())
                .chain(v.light_uv.iter())
            {
                mix(&mut h, f.to_bits() as u64);
            }
        }
        for &idx in m
            .opaque_indices
            .iter()
            .chain(m.cutout_indices.iter())
            .chain(m.trans_indices.iter())
        {
            mix(&mut h, idx as u64);
        }
        for s in &m.sections {
            mix(&mut h, s.visibility.0);
            for &b in &s.opaque_dir_bounds {
                mix(&mut h, b as u64);
            }
            for &b in &s.cutout_dir_bounds {
                mix(&mut h, b as u64);
            }
        }
        (
            h,
            m.opaque_indices.len() / 3,
            m.cutout_indices.len() / 3,
            m.trans_indices.len() / 3,
        )
    };

    for (label, opts) in [
        (
            "SMOOTH_AO_FANCY_BAKED",
            MesherOptions {
                fancy_leaves: true,
                ao_enabled: true,
                block_alternatives: true,
                ..Default::default()
            },
        ),
        (
            "FLAT_FAST_BAKED",
            MesherOptions {
                fancy_leaves: false,
                ao_enabled: false,
                block_alternatives: true,
                ..Default::default()
            },
        ),
    ] {
        // Warmup 16 chunks
        for &pos in positions.iter().take(16) {
            let _ = mesh_chunk_with_colormaps(
                &world,
                pos,
                atlas,
                Some(&baked),
                opts,
                cm_bufs.as_ref(),
            );
        }
        let t0 = std::time::Instant::now();
        let mut total_hash: u64 = 0;
        let mut op_tris = 0usize;
        let mut cut_tris = 0usize;
        let mut tr_tris = 0usize;
        for &pos in &positions {
            let m = mesh_chunk_with_colormaps(
                &world,
                pos,
                atlas,
                Some(&baked),
                opts,
                cm_bufs.as_ref(),
            );
            let (h, ot, ct, tt) = hash_mesh(&m);
            total_hash = total_hash.wrapping_mul(31).wrapping_add(h);
            op_tris += ot;
            cut_tris += ct;
            tr_tris += tt;
        }
        let elapsed = t0.elapsed();
        let us_per_chunk = elapsed.as_secs_f64() * 1e6 / (positions.len() as f64);
        let chunks_per_sec = (positions.len() as f64) / elapsed.as_secs_f64();
        eprintln!(
            "MESH_BENCH [{}] ({} chunks, 1-thread): total={:.2}ms | {:.1}us/chunk ({:.0} chunks/s) | tris=({} op, {} cut, {} tr) | hash=0x{:016x}",
            label,
            positions.len(),
            elapsed.as_secs_f64() * 1e3,
            us_per_chunk,
            chunks_per_sec,
            op_tris,
            cut_tris,
            tr_tris,
            total_hash,
        );
    }

    // Also benchmark live gameplay 64-bit bitmask + 16-byte GpuQuadAtom greedy path (1T & 12T) + VRAM footprint!
    {
        let opts_greedy = MesherOptions {
            fancy_leaves: true,
            ao_enabled: true,
            block_alternatives: true,
            greedy_enabled: true,
            ..Default::default()
        };
        for &pos in positions.iter().take(16) {
            let _ = mesh_chunk_with_colormaps(&world, pos, atlas, Some(&baked), opts_greedy, cm_bufs.as_ref());
        }
        let t0 = std::time::Instant::now();
        let mut g_quads = 0usize;
        let mut g_fallback_tris = 0usize;
        let mut g_vram_bytes = 0usize;
        let mut g_hash = 0u64;
        for &pos in &positions {
            let m = mesh_chunk_with_colormaps(&world, pos, atlas, Some(&baked), opts_greedy, cm_bufs.as_ref());
            let (mut ch, _, _, _) = hash_mesh(&m);
            for qa in m
                .greedy_opaque_quads
                .iter()
                .chain(m.greedy_cutout_quads.iter())
                .chain(m.greedy_trans_quads.iter())
            {
                for w in [qa.w0, qa.w1, qa.w2, qa.w3] {
                    ch ^= w as u64;
                    ch = ch.wrapping_mul(0x100_0000_01b3);
                }
            }
            for s in &m.sections {
                for &b in s
                    .greedy_opaque_dir_bounds
                    .iter()
                    .chain(s.greedy_cutout_dir_bounds.iter())
                    .chain(s.greedy_trans_dir_bounds.iter())
                {
                    ch ^= b as u64;
                    ch = ch.wrapping_mul(0x100_0000_01b3);
                }
            }
            g_hash = g_hash.wrapping_mul(31).wrapping_add(ch);
            let q = m.greedy_opaque_quads.len() + m.greedy_cutout_quads.len();
            g_quads += q;
            g_fallback_tris += (m.opaque_indices.len() + m.cutout_indices.len()) / 3;
            g_vram_bytes += q * std::mem::size_of::<GpuQuadAtom>()
                + (m.opaque_verts.len() + m.cutout_verts.len()) * 16
                + (m.opaque_indices.len() + m.cutout_indices.len()) * 2;
        }
        let el = t0.elapsed();
        eprintln!(
            "MESH_BENCH [SMOOTH_AO_FANCY_QUAD_ATOM_1T] ({} chunks, 1-thread): total={:.2}ms | {:.1}us/chunk ({:.0} chunks/s) | quad_atoms={} ({} tris, fallback={} tris) | gpu_vram={:.2} MB | hash=0x{:016x}",
            positions.len(),
            el.as_secs_f64() * 1e3,
            el.as_secs_f64() * 1e6 / (positions.len() as f64),
            (positions.len() as f64) / el.as_secs_f64(),
            g_quads,
            g_quads * 2,
            g_fallback_tris,
            (g_vram_bytes as f64) / (1024.0 * 1024.0),
            g_hash,
        );
    }

    // Single-chunk hot remesh latency (center chunk (0,0) repeated 200x)
    let center = ChunkPos::new(0, 0);
    let opts = MesherOptions::default();
    let t0 = std::time::Instant::now();
    let mut sink = 0usize;
    for _ in 0..200 {
        let m = mesh_chunk_with_colormaps(
            &world,
            center,
            atlas,
            Some(&baked),
            opts,
            cm_bufs.as_ref(),
        );
        sink += m.opaque_indices.len();
    }
    let us_single = t0.elapsed().as_secs_f64() * 1e6 / 200.0;
    eprintln!(
        "MESH_BENCH [CENTER_REMESH_200X]: {:.1}us/chunk (sink={})",
        us_single, sink
    );

    // 12-worker parallel scaling over 289 chunks (verifying exact same bit-exact parity hash!)
    let workers = 12usize;
    let opts_mt = MesherOptions {
        fancy_leaves: true,
        ao_enabled: true,
        block_alternatives: true,
        ..Default::default()
    };
    let t_mt = std::time::Instant::now();
    let hashes_mt: Vec<u64> = std::thread::scope(|s| {
        let chunk_size = positions.len().div_ceil(workers);
        let mut handles = Vec::with_capacity(workers);
        for slice in positions.chunks(chunk_size) {
            let world_ref = &world;
            let baked_ref = &baked;
            let cm_ref = cm_bufs.as_ref();
            handles.push(s.spawn(move || {
                let mut out = Vec::with_capacity(slice.len());
                for &pos in slice {
                    let m = mesh_chunk_with_colormaps(
                        world_ref,
                        pos,
                        atlas,
                        Some(baked_ref),
                        opts_mt,
                        cm_ref,
                    );
                    out.push(hash_mesh(&m).0);
                }
                out
            }));
        }
        let mut all = Vec::with_capacity(positions.len());
        for h in handles {
            all.extend(h.join().expect("worker join"));
        }
        all
    });
    let mt_elapsed = t_mt.elapsed();
    let mt_hash = hashes_mt
        .iter()
        .fold(0u64, |acc, &h| acc.wrapping_mul(31).wrapping_add(h));
    eprintln!(
        "MESH_BENCH [SMOOTH_AO_FANCY_BAKED_12T] ({} chunks, {} threads): total={:.2}ms | {:.1}us/chunk effective ({:.0} chunks/s) | hash=0x{:016x}",
        positions.len(),
        workers,
        mt_elapsed.as_secs_f64() * 1e3,
        mt_elapsed.as_secs_f64() * 1e6 / (positions.len() as f64),
        (positions.len() as f64) / mt_elapsed.as_secs_f64(),
        mt_hash,
    );

    // Full 17-render-distance world (35x35 = 1,225 chunks) parallel 12-thread mesh load time
    let world_17rd = ClientWorld::generate_showcase(17);
    let mut pos_17rd: Vec<ChunkPos> = world_17rd.chunks.keys().copied().collect();
    pos_17rd.sort_unstable_by_key(|p| (p.x, p.z));
    let t_17 = std::time::Instant::now();
    let total_tris_17: usize = std::thread::scope(|s| {
        let chunk_size = pos_17rd.len().div_ceil(workers);
        let mut handles = Vec::with_capacity(workers);
        for slice in pos_17rd.chunks(chunk_size) {
            let world_ref = &world_17rd;
            let baked_ref = &baked;
            let cm_ref = cm_bufs.as_ref();
            handles.push(s.spawn(move || {
                let mut tris = 0usize;
                for &pos in slice {
                    let m = mesh_chunk_with_colormaps(
                        world_ref,
                        pos,
                        atlas,
                        Some(baked_ref),
                        opts_mt,
                        cm_ref,
                    );
                    tris += (m.opaque_indices.len() + m.cutout_indices.len() + m.trans_indices.len()) / 3;
                }
                tris
            }));
        }
        handles.into_iter().map(|h| h.join().expect("worker join")).sum()
    });
    let el_17 = t_17.elapsed();
    eprintln!(
        "MESH_BENCH [17RD_1225_CHUNKS_12T] ({} chunks, {} threads): total={:.2}ms | {:.1}us/chunk effective ({:.0} chunks/s) | total_tris={}",
        pos_17rd.len(),
        workers,
        el_17.as_secs_f64() * 1e3,
        el_17.as_secs_f64() * 1e6 / (pos_17rd.len() as f64),
        (pos_17rd.len() as f64) / el_17.as_secs_f64(),
        total_tris_17,
    );
}

#[test]
#[ignore = "Phase 7A-3: 1,000-edit randomized World + Lighting + Mesher fuzz torture suite"]
fn fuzz_world_lighting_and_mesher_stability() {
    let jar_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar_path,
        &[],
        None,
        "en_US",
        4,
        // Note: matches bench setup
    )
    .expect("load vanilla snapshot");
    let atlas = &snapshot.block_atlas;
    let base = valkyria_assets::resource_packs::ResourcePackSource::open(&jar_path)
        .expect("open base jar");
    let stack = valkyria_assets::resource_packs::ResourcePackStack::with_overlays(base, Vec::new());
    let mut baked = valkyria_mesher::BakedBlockCache::new();
    let _ = baked.preload_common_from_stack(&stack);
    let cm_bufs = crate::biome_colormaps_to_buffers(&snapshot.biome_colormaps);

    // Build a real 5x5 Overworld chunk grid with full skylight, blocklight, and border stitching!
    let gen_ov = valkyria_world::worldgen::OverworldGenerator::new(20261210);
    let mut raw_cols: Vec<Option<valkyria_world::ChunkColumn>> = Vec::with_capacity(25);
    for cz in -2..=2 {
        for cx in -2..=2 {
            raw_cols.push(Some(gen_ov.generate_chunk(cx, cz)));
        }
    }
    for gz in 0..5usize {
        for gx in 0..5usize {
            let idx = gz * 5 + gx;
            let mut center = raw_cols[idx].take().unwrap();
            let nbs = [
                if gz > 0 { raw_cols[(gz - 1) * 5 + gx].as_ref() } else { None },
                if gz < 4 { raw_cols[(gz + 1) * 5 + gx].as_ref() } else { None },
                if gx > 0 { raw_cols[gz * 5 + (gx - 1)].as_ref() } else { None },
                if gx < 4 { raw_cols[gz * 5 + (gx + 1)].as_ref() } else { None },
            ];
            let _ = valkyria_world::worldgen::propagate_chunk_border_light(&mut center, nbs);
            raw_cols[idx] = Some(center);
        }
    }
    let mut world = ClientWorld::new();
    for col in raw_cols.into_iter().flatten() {
        world.chunks.insert(col.pos, col);
    }

    // Diverse palette spanning every lighting & meshing edge case in Minecraft 1.8.9:
    // Air, Stone, Grass, Water (source/flowing), Lava, Leaves, Glass, StainedGlass, Stairs,
    // Slabs, Fences, Panes, IronBars, Torches, Glowstone, SeaLantern, RedstoneLamp, Chest,
    // Piston, Anvil, Carpet, SnowLayer, Door, Trapdoor, Vine, Ladder, Rail, TallGrass, Flower,
    // Cobweb, Ice, Slime, Barrier, EnchantingTable, BrewingStand, Cauldron, Hopper, Bed, Cake.
    let palette: &[u16] = &[
        0,
        1 << 4,
        2 << 4,
        (8 << 4) | 1,
        9 << 4,
        10 << 4,
        11 << 4,
        (18 << 4) | 1,
        20 << 4,
        (26 << 4) | 2,
        29 << 4,
        30 << 4,
        (31 << 4) | 1,
        38 << 4,
        (44 << 4) | 3,
        (50 << 4) | 5,
        (53 << 4) | 2,
        (54 << 4) | 3,
        (64 << 4) | 1,
        (65 << 4) | 4,
        (66 << 4) | 3,
        78 << 4,
        79 << 4,
        85 << 4,
        89 << 4,
        (92 << 4) | 2,
        (95 << 4) | 11,
        (96 << 4) | 5,
        101 << 4,
        102 << 4,
        (106 << 4) | 4,
        116 << 4,
        117 << 4,
        118 << 4,
        124 << 4,
        (145 << 4) | 1,
        154 << 4,
        165 << 4,
        166 << 4,
        169 << 4,
        (171 << 4) | 14,
    ];

    let mut rng: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next_u32 = || -> u32 {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (rng >> 32) as u32
    };

    let t0 = std::time::Instant::now();
    let mut total_remeshes = 0usize;
    let mut total_verts_checked = 0usize;
    let mut total_tris_checked = 0usize;

    for edit in 0..1000usize {
        // Bias 40% of edits directly onto chunk borders (`lx in {0, 15}` or `lz in {0, 15}`)!
        let (wx, wz) = if edit % 5 < 2 {
            let cx = -1 + (next_u32() % 3) as i32;
            let cz = -1 + (next_u32() % 3) as i32;
            let lx = if (next_u32() & 1) == 0 { 0 } else { 15 };
            let lz = (next_u32() % 16) as i32;
            (cx * 16 + lx, cz * 16 + lz)
        } else {
            (-24 + (next_u32() % 48) as i32, -24 + (next_u32() % 48) as i32)
        };
        let wy = match edit % 10 {
            0 => (next_u32() % 4) as i32,         // bottom bedrock boundary y=0..3
            1 => 252 + (next_u32() % 4) as i32,   // top build limit y=252..255
            _ => 48 + (next_u32() % 40) as i32,   // active surface/overhang band
        };
        let state = palette[(next_u32() as usize) % palette.len()];
        world.set_block(wx, wy, wz, state);
        valkyria_world::lighting::relight_at(&mut world, wx, wy, wz);

        // Remesh dirty chunks every 4 edits (exercising both Smooth AO Fancy & Flat Fast!)
        if edit % 4 == 3 || edit == 999 {
            let opts = if (edit & 4) == 0 {
                MesherOptions {
                    fancy_leaves: true,
                    ao_enabled: true,
                    block_alternatives: true,
                    ..Default::default()
                }
            } else {
                MesherOptions {
                    fancy_leaves: false,
                    ao_enabled: false,
                    block_alternatives: true,
                    ..Default::default()
                }
            };
            let dirty: Vec<ChunkPos> = world.dirty_chunks.drain().collect();
            for cp in dirty {
                if !world.chunks.contains_key(&cp) {
                    continue;
                }
                let m = mesh_chunk_with_colormaps(
                    &world,
                    cp,
                    atlas,
                    Some(&baked),
                    opts,
                    cm_bufs.as_ref(),
                );
                total_remeshes += 1;
                // Strict validation of every emitted vertex, index, and section visibility graph!
                let validate_layer = |verts: &[TerrainVertex], indices: &[u32]| {
                    assert_eq!(indices.len() % 3, 0, "non-triangle index count in chunk {cp:?}");
                    let vlen = verts.len() as u32;
                    for &idx in indices {
                        assert!(idx < vlen, "index {idx} OOB >= {vlen} in chunk {cp:?}");
                    }
                    for v in verts {
                        assert!(
                            v.pos[0].is_finite()
                                && v.pos[1].is_finite()
                                && v.pos[2].is_finite()
                                && v.uv[0].is_finite()
                                && v.uv[1].is_finite()
                                && v.light_uv[0].is_finite()
                                && v.light_uv[1].is_finite()
                                && v.color_shade[0].is_finite()
                                && v.color_shade[1].is_finite()
                                && v.color_shade[2].is_finite()
                                && v.color_shade[3].is_finite(),
                            "non-finite terrain vertex in chunk {cp:?}: {v:?}"
                        );
                    }
                };
                validate_layer(&m.opaque_verts, &m.opaque_indices);
                validate_layer(&m.cutout_verts, &m.cutout_indices);
                validate_layer(&m.trans_verts, &m.trans_indices);
                for (sy, s) in m.sections.iter().enumerate() {
                    // Directional sub-range monotonicity + bounds check
                    assert!(s.opaque_start <= s.opaque_end && s.opaque_end <= m.opaque_indices.len() as u32);
                    assert!(s.cutout_start <= s.cutout_end && s.cutout_end <= m.cutout_indices.len() as u32);
                    assert!(s.trans_start <= s.trans_end && s.trans_end <= m.trans_indices.len() as u32);
                    for d in 0..7 {
                        assert!(s.opaque_dir_bounds[d] <= s.opaque_dir_bounds[d + 1]);
                        assert!(s.cutout_dir_bounds[d] <= s.cutout_dir_bounds[d + 1]);
                    }
                    // Visibility graph must be symmetric (`is_visible(a, b) == is_visible(b, a)`)
                    for a in 0..6usize {
                        for b in 0..6usize {
                            assert_eq!(
                                s.visibility.is_visible(a, b),
                                s.visibility.is_visible(b, a),
                                "asymmetric visibility at chunk {cp:?} section {sy} faces {a}<->{b}",
                            );
                        }
                    }
                }
                total_verts_checked +=
                    m.opaque_verts.len() + m.cutout_verts.len() + m.trans_verts.len();
                total_tris_checked +=
                    (m.opaque_indices.len() + m.cutout_indices.len() + m.trans_indices.len()) / 3;
            }
        }
    }

    // Verify all 25 chunks have valid light nibbles (0..=15) everywhere!
    for col in world.chunks.values() {
        for sec in col.sections.iter().flatten() {
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        let (bl, sl) = sec.get_light(x, y, z);
                        assert!(bl <= 15 && sl <= 15);
                    }
                }
            }
        }
    }

    let elapsed = t0.elapsed();
    eprintln!(
        "FUZZ_7A3_PASS: 1000 random world/light edits in {:.2}s | remeshes={} | verts_checked={} | tris_checked={} | 0 NaN/OOB/vis-graph errors",
        elapsed.as_secs_f64(),
        total_remeshes,
        total_verts_checked,
        total_tris_checked,
    );
}

#[test]
fn bedwars_slab_pit_wall_flat_and_smooth_lighting_not_black() {
    // Exact Hypixel Bedwars generator pit geometry:
    // - Lower stone half-slabs (`44:0`) at `y = 64` storing server-sent `(block=0, sky=0)`
    // - Hardened clay wall blocks (`172:0`) bordering the slabs at `y = 64`
    // - Open sky-lit air (`block=0, sky=15`) at `y = 65` above the slabs
    // Also tests a chunk-border wall at `wx = 15` facing a stone slab at `wx = 16`!
    let set_col_light =
        |col: &mut valkyria_world::ChunkColumn, x: usize, y: usize, z: usize, bl: u8, sl: u8| {
            let sec = col.sections[y >> 4]
                .get_or_insert_with(valkyria_world::ChunkSection::new_empty);
            sec.set_block_light(x, y & 15, z, bl);
            sec.set_sky_light(x, y & 15, z, sl);
        };
    let atlas = dummy_atlas();
    let mut world = ClientWorld::new();
    let mut col0 = valkyria_world::ChunkColumn::new(ChunkPos::new(0, 0));
    let mut col1 = valkyria_world::ChunkColumn::new(ChunkPos::new(1, 0));

    // Solid floor under pit
    for z in 3..=7 {
        for x in 3..=7 {
            col0.set_block(x, 63, z, blocks::STONE);
            set_col_light(&mut col0, x, 65, z, 0, 15);
        }
    }
    // 3x3 stone-slab pit (`x in 4..=6, z in 4..=6`) with dark `(0, 0)` inside slab voxels
    for z in 4..=6 {
        for x in 4..=6 {
            col0.set_block(x, 64, z, 44 << 4);
            set_col_light(&mut col0, x, 64, z, 0, 0);
        }
    }
    // Hardened clay border ring (`172:0`) at `y = 64` around the 3x3 slab pit
    for i in 3..=7 {
        col0.set_block(i, 64, 3, 172 << 4);
        col0.set_block(i, 64, 7, 172 << 4);
        col0.set_block(3, 64, i, 172 << 4);
        col0.set_block(7, 64, i, 172 << 4);
        set_col_light(&mut col0, i, 64, 3, 0, 0);
        set_col_light(&mut col0, i, 64, 7, 0, 0);
        set_col_light(&mut col0, 3, 64, i, 0, 0);
        set_col_light(&mut col0, 7, 64, i, 0, 0);
    }

    // Cross-chunk case: clay wall at `(15, 64, 10)` facing dark stone slab at `(16, 64, 10)`
    col0.set_block(15, 63, 10, blocks::STONE);
    col0.set_block(15, 64, 10, 172 << 4);
    set_col_light(&mut col0, 15, 64, 10, 0, 0);
    set_col_light(&mut col0, 15, 65, 10, 0, 15);
    col1.set_block(0, 63, 10, blocks::STONE);
    col1.set_block(0, 64, 10, 44 << 4);
    set_col_light(&mut col1, 0, 64, 10, 0, 0);
    set_col_light(&mut col1, 0, 65, 10, 0, 15);

    world.chunks.insert(ChunkPos::new(0, 0), col0);
    world.chunks.insert(ChunkPos::new(1, 0), col1);

    // 1. Smooth Lighting OFF (`ao_enabled = false`, standard + greedy)
    for greedy_enabled in [false, true] {
        let opts = MesherOptions {
            fancy_leaves: true,
            ao_enabled: false,
            block_alternatives: true,
            greedy_enabled,
        };
        let cm = mesh_chunk_with_settings(&world, ChunkPos::new(0, 0), &atlas, None, opts);

        // Check inner +X face of clay wall at `(3, 64, 5)` (`x == 4.0`, facing stone slab at `x=4`)
        let mut found_interior_wall = false;
        for v in &cm.opaque_verts {
            if (v.pos[0] - 4.0).abs() < 1e-4
                && v.pos[1] >= 64.0 - 1e-4
                && v.pos[1] <= 65.0 + 1e-4
                && v.pos[2] >= 5.0 - 1e-4
                && v.pos[2] <= 6.0 + 1e-4
            {
                found_interior_wall = true;
                assert!(
                    v.light_uv[1] >= 14.5 / 16.0,
                    "Flat-lit clay wall facing stone slab is pitch black! greedy={greedy_enabled} light_uv={:?}",
                    v.light_uv
                );
            }
        }
        // Section y=4 covers world y=64..80; local (lx, ly, lz) = (3, 0, 5) +X face -> x=4, y=64..65, z=5..6
        let sec4 = &cm.sections[4];
        for q in &cm.greedy_opaque_quads[sec4.greedy_opaque_start as usize..sec4.greedy_opaque_end as usize] {
            if q.face() == 5
                && q.lx() == 3
                && q.ly() <= 0
                && q.ly() + q.height() >= 1
                && q.lz() <= 5
                && q.lz() + q.width() >= 6
            {
                found_interior_wall = true;
                let sky_l = q.min_sky_light_240();
                assert!(
                    sky_l >= 224,
                    "Greedy flat-lit clay wall facing stone slab is pitch black! sky_l={sky_l}"
                );
            }
        }
        assert!(
            found_interior_wall,
            "Expected inner clay wall face at x=4, y=64..65, z=5..6 (greedy={greedy_enabled})"
        );

        // Check cross-chunk +X face of clay wall at `(15, 64, 10)` (`x == 16.0`, facing slab in chunk (1,0))
        let mut found_border_wall = false;
        for v in &cm.opaque_verts {
            if (v.pos[0] - 16.0).abs() < 1e-4
                && v.pos[1] >= 64.0 - 1e-4
                && v.pos[1] <= 65.0 + 1e-4
                && v.pos[2] >= 10.0 - 1e-4
                && v.pos[2] <= 11.0 + 1e-4
            {
                found_border_wall = true;
                assert!(
                    v.light_uv[1] >= 14.5 / 16.0,
                    "Cross-chunk flat-lit clay wall facing slab is pitch black! light_uv={:?}",
                    v.light_uv
                );
            }
        }
        for q in &cm.greedy_opaque_quads[sec4.greedy_opaque_start as usize..sec4.greedy_opaque_end as usize] {
            if q.face() == 5
                && q.lx() == 15
                && q.ly() <= 0
                && q.ly() + q.height() >= 1
                && q.lz() <= 10
                && q.lz() + q.width() >= 11
            {
                found_border_wall = true;
                let sky_l = q.min_sky_light_240();
                assert!(
                    sky_l >= 224,
                    "Cross-chunk greedy flat-lit clay wall facing slab is pitch black! sky_l={sky_l}"
                );
            }
        }
        assert!(
            found_border_wall,
            "Expected cross-chunk clay wall face at x=16, y=64..65, z=10..11"
        );
    }

    // 2. Smooth Lighting ON (`ao_enabled = true`)
    let cm_ao = mesh_chunk_with_settings(
        &world,
        ChunkPos::new(0, 0),
        &atlas,
        None,
        MesherOptions {
            fancy_leaves: true,
            ao_enabled: true,
            block_alternatives: true,
            greedy_enabled: false,
        },
    );
    let mut found_ao_wall = false;
    for v in &cm_ao.opaque_verts {
        if (v.pos[0] - 4.0).abs() < 1e-4
            && v.pos[1] >= 64.0 - 1e-4
            && v.pos[1] <= 65.0 + 1e-4
            && v.pos[2] >= 5.0 - 1e-4
            && v.pos[2] <= 6.0 + 1e-4
        {
            found_ao_wall = true;
            assert!(
                v.light_uv[1] >= 14.0 / 16.0,
                "Smooth-lit clay wall facing stone slab lost sky light! light_uv={:?}",
                v.light_uv
            );
        }
    }
    assert!(found_ao_wall, "Expected smooth-lit clay wall face at x=4");
}

#[test]
fn atlas_array_lut_respects_legacy_gpu_max_texture_array_layers() {
    let mut tiles = HashMap::new();
    for idx in 0..8u32 {
        let col = idx % 4;
        let row = idx / 4;
        tiles.insert(
            format!("tile_{idx}"),
            AtlasTile {
                u0: (col as f32) * 0.25,
                v0: (row as f32) * 0.25,
                u1: ((col + 1) as f32) * 0.25,
                v1: ((row + 1) as f32) * 0.25,
                tile_index: idx,
            },
        );
    }
    let atlas = BlockAtlas {
        width: 64,
        height: 64,
        tile_size: 16,
        grid_cols: 4,
        rgba: vec![255u8; 64 * 64 * 4],
        tiles,
    };
    let full = AtlasArrayLut::from_atlas_with_max_layers(&atlas, AtlasArrayLut::MAX_LAYERS);
    assert_eq!(full.layer_count, 8, "8-tile atlas must map all 8 layers");
    let capped = AtlasArrayLut::from_atlas_with_max_layers(&atlas, 4);
    assert_eq!(capped.layer_count, 4, "AtlasArrayLut must cap cleanly to legacy GPU layer limit");
    assert_eq!(capped.layer_for_tile(3), 3);
    assert_eq!(capped.layer_for_tile(4), u16::MAX, "overflow tiles must fall back to 2D atlas");
    let zero = AtlasArrayLut::from_atlas_with_max_layers(&atlas, 0);
    assert_eq!(zero.layer_count, 0);
}

#[test]
fn swar_visgraph_matches_reference_bfs() {
    fn ref_bfs(opaque: &[bool; 4096]) -> SectionVisibility {
        let mut vis = SectionVisibility::NONE;
        let mut visited = *opaque;
        let mut queue = Vec::with_capacity(4096);
        for ly in 0..16usize {
            for lz in 0..16usize {
                for lx in 0..16usize {
                    let on_border =
                        lx == 0 || lx == 15 || ly == 0 || ly == 15 || lz == 0 || lz == 15;
                    let idx = (ly << 8) | (lz << 4) | lx;
                    if !on_border || visited[idx] {
                        continue;
                    }
                    visited[idx] = true;
                    queue.clear();
                    queue.push(idx);
                    let mut head = 0usize;
                    let mut fm = 0u8;
                    while head < queue.len() {
                        let cur = queue[head];
                        head += 1;
                        let cx = cur & 15;
                        let cz = (cur >> 4) & 15;
                        let cy = (cur >> 8) & 15;
                        if cy == 0 { fm |= 1 << 0; }
                        if cy == 15 { fm |= 1 << 1; }
                        if cz == 0 { fm |= 1 << 2; }
                        if cz == 15 { fm |= 1 << 3; }
                        if cx == 0 { fm |= 1 << 4; }
                        if cx == 15 { fm |= 1 << 5; }
                        let neighbors = [
                            (cx > 0).then(|| cur - 1),
                            (cx < 15).then(|| cur + 1),
                            (cz > 0).then(|| cur - 16),
                            (cz < 15).then(|| cur + 16),
                            (cy > 0).then(|| cur - 256),
                            (cy < 15).then(|| cur + 256),
                        ];
                        for n in neighbors.into_iter().flatten() {
                            if !visited[n] {
                                visited[n] = true;
                                queue.push(n);
                            }
                        }
                    }
                    if fm != 0 {
                        vis.set_many_visible(fm);
                    }
                }
            }
        }
        vis
    }

    let mut pad = SectionPadCache::new();
    let mut rng = 0x5EED_CAFE_BABE_189u64;
    let mut next_u64 = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };

    // Test 256 challenging randomized topologies: dividing walls, winding snakes, sparse/dense caves,
    // diagonal barriers, sealed pockets, and single-voxel holes.
    for case in 0..256usize {
        let mut opaque = [false; 4096];
        pad.opaque_rows = [[0u32; 18]; 18];
        let mut count = 0u16;
        let mode = case % 6;
        let density = match mode {
            0 => 50,  // random swiss cheese near percolation threshold
            1 => 70,  // dense cave
            2 => 85,  // nearly sealed
            3 => 30,  // sparse + dividing plane
            4 => 60,  // winding barrier
            _ => 95,  // tiny tunnels
        };
        let split_axis = (next_u64() % 3) as usize;
        let split_coord = ((next_u64() % 14) + 1) as usize;
        for ly in 0..16usize {
            for lz in 0..16usize {
                let mut row_mask = 0u32;
                for lx in 0..16usize {
                    let mut is_op = (next_u64() % 100) < density;
                    if mode == 3 {
                        let c = [lx, ly, lz][split_axis];
                        if c == split_coord {
                            is_op = true;
                        }
                    } else if mode == 4 {
                        // Diagonal plane x + y == z + 8
                        if lx + ly == lz + 8 || lx + ly == lz + 9 {
                            is_op = (next_u64() % 100) < 92;
                        }
                    }
                    if is_op {
                        opaque[(ly << 8) | (lz << 4) | lx] = true;
                        row_mask |= 1u32 << (lx + 1);
                        count += 1;
                    }
                }
                pad.opaque_rows[ly + 1][lz + 1] = row_mask;
            }
        }
        pad.interior_opaque_count = count;
        let got = pad.compute_visibility();
        let expected = ref_bfs(&opaque);
        assert_eq!(
            got, expected,
            "SWAR VisGraph mismatch on case {case} (mode={mode}, count={count}): got=0x{:09x} expected=0x{:09x}",
            got.0, expected.0
        );
    }
}
