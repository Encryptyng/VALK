use super::*;

/// Exercise the production emitter. Keep height and angle observations even
/// when all faces are hidden, which the renderer skips on its fast path.
fn build_fluid_block_mesh<W: FluidBlockAccess + ?Sized>(
    world: &W,
    x: i32,
    y: i32,
    z: i32,
    config: &FluidMeshConfig,
) -> FluidBlockMesh {
    let mut mesh = FluidBlockMesh::default();
    let emitted = append_fluid_block_mesh_with_light(
        world,
        x,
        y,
        z,
        config,
        &mut mesh.vertices,
        &mut mesh.vertex_light_uv,
        &mut mesh.indices,
    );
    assert_eq!(emitted, !mesh.is_empty());
    assert_eq!(mesh.vertices.len(), mesh.vertex_light_uv.len());

    mesh.kind = FluidKind::from_block_state(world.lookup_block_state(x, y, z));
    if let Some(kind) = mesh.kind {
        mesh.corner_heights = corner_heights(world, x, y, z, kind);
        mesh.flow_angle = compute_flow_angle(world, x, y, z, kind);
        mesh.uses_flow_texture = mesh.flow_angle.is_some();
    }
    mesh
}

#[test]
fn fully_hidden_cells_skip_height_and_lighting_queries() {
    struct Submerged(std::cell::Cell<usize>);
    impl BlockStateLookup for Submerged {
        fn lookup_block_state(&self, _: i32, _: i32, _: i32) -> u16 {
            self.0.set(self.0.get() + 1);
            blocks::WATER
        }
    }
    impl FluidBlockAccess for Submerged {
        fn get_light_levels(&self, _: i32, _: i32, _: i32) -> (u8, u8) {
            panic!("a submerged cell has no visible faces");
        }
    }

    let world = Submerged(std::cell::Cell::new(0));
    let mut mesh = FluidBlockMesh::default();
    assert!(!append_fluid_block_mesh_with_light(
        &world,
        0,
        64,
        0,
        &FluidMeshConfig::default(),
        &mut mesh.vertices,
        &mut mesh.vertex_light_uv,
        &mut mesh.indices,
    ));
    assert_eq!(world.0.get(), 7, "only the cell and its six neighbors");
    assert_eq!(mesh, FluidBlockMesh::default());
}

#[inline]
fn fluid_light_rgb(world: &ClientWorld, wx: i32, wy: i32, wz: i32, lightmap: &LightmapTable) -> [f32; 3] {
    let (bl, sl) = fluid_light_levels(world, wx, wy, wz);
    lightmap.get(sl, bl)
}

fn state(id: u16, meta: u8) -> u16 {
    (id << 4) | ((meta & 0xF) as u16)
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[test]
fn non_fluid_block_returns_empty_mesh() {
    let mut world = ClientWorld::new();
    world.set_block(0, 64, 0, blocks::STONE);
    let mesh = build_fluid_block_mesh(&world, 0, 64, 0, &FluidMeshConfig::default());
    assert!(mesh.is_empty());
    assert_eq!(mesh.kind, None);
}

#[test]
fn still_water_pool_has_exact_eight_ninths_height_and_culls_internal_faces() {
    let mut world = ClientWorld::new();
    // 3x3 still water pool on top of stone floor.
    for z in -1..=1 {
        for x in -1..=1 {
            world.set_block(x, 63, z, blocks::STONE);
            world.set_block(x, 64, z, state(9, 0));
        }
    }

    let cfg = FluidMeshConfig::default();
    let center = build_fluid_block_mesh(&world, 0, 64, 0, &cfg);
    assert_eq!(center.kind, Some(FluidKind::Water));
    assert!(!center.uses_flow_texture);
    assert_eq!(center.flow_angle, None);

    // All 4 corners must be exact 8/9 = 0.8888889!
    let expected_h = 8.0 / 9.0;
    for h in center.corner_heights {
        assert!((h - expected_h).abs() < 1e-6, "got {h}, expected {expected_h}");
    }

    // Center block: bottom culled by stone, all 4 sides culled by adjacent water!
    // Only top face emitted (4 vertices, 12 indices = 2 upward + 2 underside triangles).
    assert_eq!(center.vertices.len(), 4);
    assert_eq!(center.indices.len(), 12);

    // Verify 2 upward (+Y) triangles and 2 underside (-Y) triangles.
    let mut up_tris = 0;
    let mut down_tris = 0;
    for tri in center.indices.chunks_exact(3) {
        let p0 = center.vertices[tri[0] as usize].pos;
        let p1 = center.vertices[tri[1] as usize].pos;
        let p2 = center.vertices[tri[2] as usize].pos;
        let n = cross(sub(p1, p0), sub(p2, p0));
        if n[1] > 0.0 {
            up_tris += 1;
        } else if n[1] < 0.0 {
            down_tris += 1;
        }
    }
    assert_eq!(up_tris, 2);
    assert_eq!(down_tris, 2);
}

#[test]
fn completely_submerged_water_culls_all_six_faces() {
    let mut world = ClientWorld::new();
    for y in 63..=65 {
        for z in -1..=1 {
            for x in -1..=1 {
                world.set_block(x, y, z, state(9, 0));
            }
        }
    }
    let mesh = build_fluid_block_mesh(&world, 0, 64, 0, &FluidMeshConfig::default());
    assert!(mesh.is_empty());
    assert_eq!(mesh.corner_heights, [1.0, 1.0, 1.0, 1.0]);
}

#[test]
fn corner_height_averaging_source_10x_flowing_1x_and_above_same_fluid_is_1() {
    let mut world = ClientWorld::new();
    // Solid walls on z = -1 and z = 1 so channel is isolated along X.
    for x in -1..=2 {
        world.set_block(x, 63, 0, blocks::STONE);
        world.set_block(x, 64, -1, blocks::STONE);
        world.set_block(x, 64, 1, blocks::STONE);
    }
    world.set_block(0, 64, 0, state(9, 0)); // source (drop = 1/9, weight = 10)
    world.set_block(1, 64, 0, state(8, 1)); // flowing 1 (drop = 2/9, weight = 1)
    world.set_block(2, 64, 0, state(8, 2)); // flowing 2 (drop = 3/9, weight = 1)

    // Vertex at x=1, z=0 sees (0,0)=source(w=10+1=11, d=1/9), (1,0)=flow1(w=1, d=2/9),
    // and two stone walls at z=-1 (solid -> skipped).
    // Exact vanilla 1.8.9 `BlockFluidRenderer.getFluidHeight`:
    // height = 1.0 - (11*(1/9) + 1*(2/9)) / 12 = 1.0 - 13/108 = 95/108.
    let h_src_flow = get_fluid_height(&world, 1, 64, 0, FluidKind::Water);
    assert!(
        (h_src_flow - (95.0 / 108.0)).abs() < 1e-6,
        "got {h_src_flow}, expected {}",
        95.0 / 108.0
    );

    // Vertex at x=2, z=0 sees (1,0)=flow1(w=1, d=2/9), (2,0)=flow2(w=1, d=3/9), two stone walls.
    // Expected height = 1.0 - (2/9 + 3/9) / 2 = 1.0 - 5/18 = 13/18.
    let h_flow_flow = get_fluid_height(&world, 2, 64, 0, FluidKind::Water);
    assert!(
        (h_flow_flow - (13.0 / 18.0)).abs() < 1e-6,
        "got {h_flow_flow}, expected {}",
        13.0 / 18.0
    );
    assert!(h_src_flow > h_flow_flow, "fluid must slope downward along flow");

    // Place water directly above (0, 65, 0): corner (1, 64, 0) immediately snaps to 1.0!
    world.set_block(0, 65, 0, state(8, 8));
    assert_eq!(get_fluid_height(&world, 1, 64, 0, FluidKind::Water), 1.0);
}

#[test]
fn flowing_water_computes_atan2_angle_and_keeps_rotated_uvs_inside_tile() {
    let mut world = ClientWorld::new();
    // Water flowing East (+X) from x=0 (source) to x=3 (level 3).
    for x in 0..=3 {
        world.set_block(x, 63, 0, blocks::STONE);
        world.set_block(x, 64, 0, state(8, x as u8));
    }

    let tile_still = AtlasTile {
        u0: 0.0,
        v0: 0.0,
        u1: 0.25,
        v1: 0.25,
        tile_index: 1,
    };
    let tile_flow = AtlasTile {
        u0: 0.5,
        v0: 0.25,
        u1: 0.75,
        v1: 0.5,
        tile_index: 2,
    };
    let cfg = FluidMeshConfig {
        tiles: FluidTiles {
            still: tile_still,
            flow: tile_flow,
        },
        tint_rgb: [1.0, 1.0, 1.0],
        daylight: 1.0,
        fancy_leaves: true,
    };

    let mesh = build_fluid_block_mesh(&world, 1, 64, 0, &cfg);
    assert!(mesh.uses_flow_texture);
    let angle = mesh.flow_angle.expect("expected flowing angle");
    // Flow vector is (+1, 0, 0) -> atan2(0, 1) - PI/2 = -PI/2.
    assert!(
        (angle - (-std::f32::consts::FRAC_PI_2)).abs() < 1e-5,
        "expected -PI/2, got {angle}"
    );

    // Top face vertices (first 4) must all lie strictly inside tile_flow (never bleeding).
    for v in &mesh.vertices[0..4] {
        assert!(
            v.uv[0] >= tile_flow.u0 && v.uv[0] <= tile_flow.u1,
            "u={} out of flow tile [{}, {}]",
            v.uv[0],
            tile_flow.u0,
            tile_flow.u1
        );
        assert!(
            v.uv[1] >= tile_flow.v0 && v.uv[1] <= tile_flow.v1,
            "v={} out of flow tile [{}, {}]",
            v.uv[1],
            tile_flow.v0,
            tile_flow.v1
        );
    }
}

#[test]
fn side_faces_have_outward_ccw_normals_and_height_matched_uvs() {
    let mut world = ClientWorld::new();
    // Isolated floating flowing water block (level 3) surrounded by air on all 6 sides.
    world.set_block(0, 64, 0, state(8, 3));

    let cfg = FluidMeshConfig::default();
    let mesh = build_fluid_block_mesh(&world, 0, 64, 0, &cfg);
    // Top (4 verts, 12 idx) + Bottom (4 verts, 6 idx) + 4 double-sided Sides (16 verts, 48 idx) = 24 verts, 66 idx.
    assert_eq!(mesh.vertices.len(), 24);
    assert_eq!(mesh.indices.len(), 66);

    // Verify all 4 side faces (vertices 8..24) use exact 1.8.9 half-tile (`0..8`) UVs
    // (`BlockFluidRenderer.java:198-202`) and vertex Y lowered by exact 0.001F when top is rendered.
    // Since corner_heights are equal for an isolated block, h = 1 - (4/9 + 3)/4 = 1 - 31/36 = 5/36.
    // Exact `BlockFluidRenderer.java:71-74, 167-218`: V uses `h - 0.001` and non-mirrored U (`p0/p3=0.5, p1/p2=0.0`).
    let expected_h = 5.0 / 36.0;
    let expected_v_top = (1.0 - (expected_h - FLUID_RENDER_EPSILON)) * 0.5;
    for side_idx in 0..4 {
        let base = 8 + side_idx * 4;
        let v0 = mesh.vertices[base];
        let v1 = mesh.vertices[base + 1];
        let v2 = mesh.vertices[base + 2];
        let v3 = mesh.vertices[base + 3];

        // Bottom vertices sit at y=64, v=0.5 (half-tile); top vertices sit at y=64+h-0.001, v=(1-(h-0.001))*0.5.
        assert!((v0.pos[1] - 64.0).abs() < 1e-6);
        assert!((v1.pos[1] - 64.0).abs() < 1e-6);
        assert!((v0.uv[0] - 0.5).abs() < 1e-6);
        assert!((v1.uv[0] - 0.0).abs() < 1e-6);
        assert!((v0.uv[1] - 0.5).abs() < 1e-6);
        assert!((v1.uv[1] - 0.5).abs() < 1e-6);
        assert!((v2.pos[1] - (64.0 + expected_h - FLUID_RENDER_EPSILON)).abs() < 1e-5);
        assert!((v3.pos[1] - (64.0 + expected_h - FLUID_RENDER_EPSILON)).abs() < 1e-5);
        assert!((v2.uv[0] - 0.0).abs() < 1e-6);
        assert!((v3.uv[0] - 0.5).abs() < 1e-6);
        assert!((v2.uv[1] - expected_v_top).abs() < 1e-5);
        assert!((v3.uv[1] - expected_v_top).abs() < 1e-5);

        // Verify outward normal direction for N, S, W, E.
        let n = cross(sub(v1.pos, v0.pos), sub(v3.pos, v0.pos));
        match side_idx {
            0 => assert!(n[2] < 0.0, "North must face -Z, got {n:?}"),
            1 => assert!(n[2] > 0.0, "South must face +Z, got {n:?}"),
            2 => assert!(n[0] < 0.0, "West must face -X, got {n:?}"),
            3 => assert!(n[0] > 0.0, "East must face +X, got {n:?}"),
            _ => unreachable!(),
        }
    }
}

#[test]
fn lava_and_water_do_not_cull_each_other_and_lava_is_fullbright() {
    let mut world = ClientWorld::new();
    world.set_block(0, 63, 0, blocks::STONE);
    world.set_block(1, 63, 0, blocks::STONE);
    world.set_block(0, 64, 0, state(11, 0)); // still lava
    world.set_block(1, 64, 0, state(9, 0)); // still water adjacent on East (+X)

    // Lava ignores water biome tint and emits fullbright warm glow even at midnight!
    let cfg = FluidMeshConfig {
        tiles: FluidTiles::unit(),
        tint_rgb: [0.2, 0.4, 0.9], // should be ignored for lava
        daylight: 0.2,
        fancy_leaves: true,
    };
    let lava = build_fluid_block_mesh(&world, 0, 64, 0, &cfg);
    assert_eq!(lava.kind, Some(FluidKind::Lava));
    // Top (4 verts) + 4 side faces including East touching water (16 verts) = 20 verts (bottom culled by stone).
    assert_eq!(lava.vertices.len(), 20);
    // Lava ignores water tint and samples block light 15 through LightmapTable!
    let lm_night = LightmapTable::with_daylight(0.2);
    let expected_lava = lm_night.get(15, 15);
    for ch in 0..3 {
        assert!((lava.vertices[0].color_shade[ch] - expected_lava[ch]).abs() < 1e-5);
    }
    assert!(lava.vertices[0].color_shade[0] >= 0.98);

    // Append helper re-indexes cleanly into shared chunk buffers.
    let mut verts = Vec::new();
    let mut indices = Vec::new();
    let mut lights = Vec::new();
    for x in 0..=1 {
        let base = verts.len() as u32;
        let start = indices.len();
        assert!(append_fluid_block_mesh_with_light(
            &world,
            x,
            64,
            0,
            &cfg,
            &mut verts,
            &mut lights,
            &mut indices,
        ));
        assert!(indices[start..].iter().all(|&i| i >= base));
        assert_eq!(verts.len(), lights.len());
    }
    assert_eq!(verts.len(), 40);
    assert!(indices.iter().all(|&i| (i as usize) < verts.len()));
}

#[test]
fn adjacent_sloped_blocks_are_watertight_and_glass_does_not_cull_or_drop_height() {
    let mut world = ClientWorld::new();
    // Flowing water channel from (0,64,0) -> (1,64,0) with glass wall at (0,64,-1) and (1,64,-1).
    world.set_block(0, 63, 0, blocks::STONE);
    world.set_block(1, 63, 0, blocks::STONE);
    world.set_block(0, 64, -1, blocks::GLASS);
    world.set_block(1, 64, -1, blocks::GLASS);
    world.set_block(0, 64, 1, blocks::STONE);
    world.set_block(1, 64, 1, blocks::STONE);
    world.set_block(0, 64, 0, state(9, 0));
    world.set_block(1, 64, 0, state(8, 2));

    let cfg = FluidMeshConfig::default();
    let m0 = build_fluid_block_mesh(&world, 0, 64, 0, &cfg);
    let m1 = build_fluid_block_mesh(&world, 1, 64, 0, &cfg);

    // Shared edge x=1: m0's east corners (h10, h11) MUST match m1's west corners (h00, h01)!
    assert!((m0.corner_heights[3] - m1.corner_heights[0]).abs() < 1e-6);
    assert!((m0.corner_heights[2] - m1.corner_heights[1]).abs() < 1e-6);

    // Glass on North (-Z) is non-opaque -> North side face IS rendered, while South (stone) and East (water) are culled!
    // For m0: top (4 verts) + North (glass, 4 verts) + West (air, 4 verts) = 12 verts.
    assert_eq!(m0.vertices.len(), 12);
    // Glass is solid material so North edge corner (h10) equals South edge corner (h11) (both see solid walls).
    assert!((m0.corner_heights[3] - m0.corner_heights[2]).abs() < 1e-6);
}

#[test]
fn waterfall_column_culls_top_and_emits_full_height_sides_and_diagonal_flow() {
    let mut world = ClientWorld::new();
    // Falling water column at (0,64,0) and (0,65,0) surrounded by air horizontally.
    world.set_block(0, 63, 0, blocks::STONE);
    world.set_block(0, 64, 0, state(8, 8));
    world.set_block(0, 65, 0, state(8, 8));

    let cfg = FluidMeshConfig::default();
    let fall = build_fluid_block_mesh(&world, 0, 64, 0, &cfg);
    // Top culled by water above, bottom culled by stone below -> 4 double-sided side faces (16 verts, 48 indices).
    assert_eq!(fall.corner_heights, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(fall.vertices.len(), 16);
    assert_eq!(fall.indices.len(), 48);
    // Every side top vertex reaches full y=65.0 with v=0.0.
    for side in 0..4 {
        assert!((fall.vertices[side * 4 + 2].pos[1] - 65.0).abs() < 1e-6);
        assert!((fall.vertices[side * 4 + 2].uv[1] - 0.0).abs() < 1e-6);
    }

    // Diagonal flowing lava (+X and +Z): check texture names & rotated UVs stay in tile bounds.
    world.set_block(10, 63, 10, blocks::STONE);
    world.set_block(10, 64, 10, state(10, 0));
    world.set_block(11, 64, 10, state(10, 2));
    world.set_block(10, 64, 11, state(10, 2));
    let lava_mesh = build_fluid_block_mesh(&world, 10, 64, 10, &cfg);
    assert_eq!(lava_mesh.kind, Some(FluidKind::Lava));
    assert_eq!(FluidKind::Lava.flow_texture_name(), "lava_flow");
    assert_eq!(FluidKind::Lava.still_texture_name(), "lava_still");
    assert_eq!(FluidKind::Water.flow_texture_name(), "water_flow");
    assert_eq!(FluidKind::Water.still_texture_name(), "water_still");
    assert!(lava_mesh.uses_flow_texture);
    // Flow vector (+0.707, 0, +0.707) -> atan2(+1, +1) - PI/2 = -PI/4.
    let angle = lava_mesh.flow_angle.expect("expected diagonal lava flow angle");
    assert!((angle - (-std::f32::consts::FRAC_PI_4)).abs() < 1e-5);
    for v in &lava_mesh.vertices[0..4] {
        assert!((0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]));
    }
}

#[test]
fn water_follows_vanilla_189_should_side_be_rendered_and_gamma_lightmap_and_full_cardinal_uvs() {
    let mut world = ClientWorld::new();
    // Exact vanilla 1.8.9 `BlockLiquid.shouldSideBeRendered` (`BlockLiquid.java:87-93`):
    // Packed Ice (174, opaque) culls water side/bottom faces; regular Ice (79, isOpaqueCube()==false)
    // and Glass (20) do NOT cull water side/bottom faces; side == UP NEVER culls against Packed Ice!
    world.set_block(0, 64, 0, state(9, 0));
    world.set_block(0, 63, 0, state(174, 0)); // Packed Ice (opaque) -> culls bottom
    world.set_block(0, 65, 0, state(174, 0)); // Packed Ice above -> NEVER culls top (side == UP -> true)
    world.set_block(0, 64, -1, state(174, 0));
    world.set_block(0, 64, 1, state(79, 0)); // Regular Ice (non-opaque) -> South side rendered!
    world.set_block(-1, 64, 0, state(174, 0));
    world.set_block(1, 64, 0, state(20, 0)); // Glass (non-opaque) -> East side rendered!

    let mesh = build_fluid_block_mesh(&world, 0, 64, 0, &FluidMeshConfig::default());
    // Top (4 verts, 12 indices) + South facing Ice (4 verts, 12 indices) + East facing Glass (4 verts, 12 indices) = 12 verts, 36 indices.
    assert_eq!(mesh.vertices.len(), 12);
    assert_eq!(mesh.indices.len(), 36);

    // Verify fluid_light_rgb matches LightmapTable::with_daylight exactly (gamma-curved, not linear).
    let lm = crate::smooth_light::LightmapTable::with_daylight(0.6);
    let expected = lm.get(15, 0);
    let water_rgb = fluid_light_rgb(&world, 0, 64, 0, &lm);
    for ch in 0..3 {
        assert!(
            (water_rgb[ch] - expected[ch]).abs() < 1e-5,
            "channel {ch}: fluid={}, lightmap={}",
            water_rgb[ch],
            expected[ch]
        );
    }

    // Verify cardinal flowing top UVs span exact 1.8.9 half-tile (`0.5` = 8/16 on 32x32 *_flow).
    let uvs = compute_top_uvs(&FluidTiles::unit(), Some(-std::f32::consts::FRAC_PI_2));
    let u_min = uvs.iter().map(|uv| uv[0]).fold(f32::INFINITY, f32::min);
    let u_max = uvs.iter().map(|uv| uv[0]).fold(f32::NEG_INFINITY, f32::max);
    let v_min = uvs.iter().map(|uv| uv[1]).fold(f32::INFINITY, f32::min);
    let v_max = uvs.iter().map(|uv| uv[1]).fold(f32::NEG_INFINITY, f32::max);
    assert!(
        (u_max - u_min - 0.5).abs() < 1e-5,
        "expected half-tile U span 0.5, got {}",
        u_max - u_min
    );
    assert!(
        (v_max - v_min - 0.5).abs() < 1e-5,
        "expected half-tile V span 0.5, got {}",
        v_max - v_min
    );

    // Verify `shouldRenderSides` suppresses top underside when completely roofed by a 3x3 solid ceiling.
    for dx in -1..=1 {
        for dz in -1..=1 {
            world.set_block(dx, 65, dz, state(174, 0));
        }
    }
    let roofed = build_fluid_block_mesh(&world, 0, 64, 0, &FluidMeshConfig::default());
    // Top emits only 6 upward indices (no underside) + South 12 + East 12 = 30 indices total.
    assert_eq!(roofed.indices.len(), 30);
}

#[test]
fn flowing_water_and_lava_sample_crisp_16x16_texels_from_native_32x32_flow_tiles() {
    let jar_path = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if !jar_path.exists() {
        return;
    }
    let mut assets = valkyria_assets::VanillaAssets::open(jar_path).expect("open client.zip");
    let atlas = assets.build_block_atlas().expect("build block atlas");

    for (kind, id) in [(FluidKind::Water, 8u16), (FluidKind::Lava, 10u16)] {
        let flow_name = kind.flow_texture_name();
        assert_eq!(
            atlas.tile_size_px(flow_name),
            Some(32),
            "{flow_name} must occupy a native 32x32 region in BlockAtlas"
        );

        // Flowing channel along +X from x=0 (source) to x=2 (level 2), open on North/South sides.
        let mut world = ClientWorld::new();
        for x in 0..=2 {
            world.set_block(x, 63, 0, blocks::STONE);
            world.set_block(x, 64, 0, state(id, x as u8));
        }
        let cfg = FluidMeshConfig {
            tiles: FluidTiles::from_atlas(&atlas, kind),
            tint_rgb: [1.0, 1.0, 1.0],
            daylight: 1.0,
            fancy_leaves: true,
        };
        let mesh = build_fluid_block_mesh(&world, 1, 64, 0, &cfg);
        assert!(mesh.uses_flow_texture);

        // Top face (first 4 verts): cardinal flow must sample exact 16x16 atlas texels
        // centered inside the 32x32 flow tile (NOT 8x8 downsampled!).
        let top = &mesh.vertices[0..4];
        let top_u_min = top.iter().map(|v| v.uv[0]).fold(f32::INFINITY, f32::min);
        let top_u_max = top.iter().map(|v| v.uv[0]).fold(f32::NEG_INFINITY, f32::max);
        let top_v_min = top.iter().map(|v| v.uv[1]).fold(f32::INFINITY, f32::min);
        let top_v_max = top.iter().map(|v| v.uv[1]).fold(f32::NEG_INFINITY, f32::max);
        let top_px_w = (top_u_max - top_u_min) * atlas.width as f32;
        let top_px_h = (top_v_max - top_v_min) * atlas.height as f32;
        assert!(
            (top_px_w - 16.0).abs() < 0.25 && (top_px_h - 16.0).abs() < 0.25,
            "{flow_name} top face must sample crisp 16x16 texels, got {top_px_w:.2}x{top_px_h:.2}"
        );

        // Exposed North side face (vertices 4..8, since bottom is culled by stone):
        // horizontal span = 0..0.5 of 32px = crisp 16.0 texels!
        let side = &mesh.vertices[4..8];
        let side_px_w = (side[1].uv[0] - side[0].uv[0]).abs() * atlas.width as f32;
        assert!(
            (side_px_w - 16.0).abs() < 0.25,
            "{flow_name} side face must span crisp 16.0 texels horizontally, got {side_px_w:.2}"
        );
        let h_left = mesh.corner_heights[3];
        let side_px_h = (side[0].uv[1] - side[3].uv[1]).abs() * atlas.height as f32;
        let expected_h_px = h_left * 16.0;
        assert!(
            (side_px_h - expected_h_px).abs() < 0.25,
            "{flow_name} side face vertical span must match {expected_h_px:.2} texels, got {side_px_h:.2}"
        );
    }
}

#[test]
fn water_culls_ice_side_and_bottom_but_keeps_top_and_per_face_light_uv() {
    let mut world = ClientWorld::new();
    // Water source surrounded by Ice (79) on all 4 horizontal sides & bottom, and Ice above too!
    world.apply_block_change(5, 64, 5, blocks::WATER);
    world.apply_block_change(5, 65, 5, state(79, 0)); // Ice above: top face MUST still render!
    world.apply_block_change(5, 63, 5, state(79, 0)); // Ice below: culled!
    world.apply_block_change(4, 64, 5, state(79, 0)); // Ice west: culled!
    world.apply_block_change(6, 64, 5, state(79, 0)); // Ice east: culled!
    world.apply_block_change(5, 64, 4, state(79, 0)); // Ice north: culled!
    world.apply_block_change(5, 64, 6, state(79, 0)); // Ice south: culled!

    let mesh = build_fluid_block_mesh(&world, 5, 64, 5, &FluidMeshConfig::default());
    // Exact vanilla 1.8.9 `BlockLiquid.shouldSideBeRendered`: Ice has `isOpaqueCube() == false`,
    // so all 6 faces (24 verts) render when surrounded by translucent Ice!
    assert_eq!(
        mesh.vertices.len(),
        24,
        "Translucent Ice must NOT cull adjacent water faces in vanilla 1.8.9"
    );
    assert_eq!(mesh.vertex_light_uv.len(), mesh.vertices.len());

    // Per-face light UV: water in dark cave with glowstone (light 15) on East face
    let mut cave = ClientWorld::new();
    cave.apply_block_change(2, 10, 2, blocks::WATER);
    cave.apply_block_change(3, 10, 2, state(50, 5)); // Torch (emission 14) on East side
    let m2 = build_fluid_block_mesh(&cave, 2, 10, 2, &FluidMeshConfig::default());
    assert_eq!(m2.vertex_light_uv.len(), m2.vertices.len());
    assert!(
        m2.vertex_light_uv.iter().any(|uv| uv[0] > 0.8),
        "East water side face next to torch must sample torch block light"
    );
}

#[test]
fn fast_leaves_cull_fluid_side_and_bottom_while_fancy_leaves_preserve_them() {
    let mut world = ClientWorld::new();
    world.set_block(5, 64, 5, state(9, 0));
    world.set_block(5, 63, 5, state(18, 0)); // Oak Leaves below
    world.set_block(5, 64, 4, state(18, 0)); // Oak Leaves North
    world.set_block(5, 64, 6, state(161, 0)); // Acacia Leaves South
    world.set_block(4, 64, 5, blocks::STONE);
    world.set_block(6, 64, 5, blocks::STONE);

    let fancy = build_fluid_block_mesh(
        &world,
        5,
        64,
        5,
        &FluidMeshConfig {
            fancy_leaves: true,
            ..FluidMeshConfig::default()
        },
    );
    // Fancy: top (4) + bottom (4) + North (4) + South (4) = 16 verts.
    assert_eq!(fancy.vertices.len(), 16);

    let fast = build_fluid_block_mesh(
        &world,
        5,
        64,
        5,
        &FluidMeshConfig {
            fancy_leaves: false,
            ..FluidMeshConfig::default()
        },
    );
    // Fast: bottom, North, South culled by opaque leaves -> only top face (4 verts) remains!
    assert_eq!(fast.vertices.len(), 4);
}
