//! Complete Minecraft 1.8.9 `BlockFluidRenderer` mesh builder for water and lava.
//!
//! Matches vanilla Minecraft 1.8.9 decompiled sources:
//! - `net.minecraft.client.renderer.BlockFluidRenderer` (`renderFluid`, `getFluidHeight`)
//! - `net.minecraft.block.BlockLiquid` (`getLiquidHeightPercent`, `getFlowVector`, `getFlowDirection`,
//!   `shouldSideBeRendered`)

use valkyria_assets::{AtlasTile, BlockAtlas};
use valkyria_core::Face;
use valkyria_world::block_shapes::{
    BlockStateLookup, compute_liquid_flow_vector, liquid_height_percent,
};
use valkyria_world::{BlockShape, ClientWorld, block_props, blocks};

/// Fast read-only world accessor for fluid meshing so chunk meshers can query L1-cached
/// padded section arrays / 3x3 chunk neighborhoods without `HashMap<ChunkPos, ChunkColumn>` lookups.
pub trait FluidBlockAccess: BlockStateLookup {
    fn get_light_levels(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8);
}

impl FluidBlockAccess for ClientWorld {
    #[inline]
    fn get_light_levels(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        self.get_light(wx, wy, wz)
    }
}

use crate::smooth_light::LightmapTable;

/// Tiny offset (`0.001F`) applied in vanilla `BlockFluidRenderer.renderFluid`:
/// - Subtracted from all 4 top corner heights whenever the top face is rendered.
/// - Inset inward on exposed horizontal side planes to avoid z-fighting with adjacent non-opaque blocks.
const FLUID_RENDER_EPSILON: f32 = 0.001;

/// Vanilla 1.8.9 fluid family (`water`: IDs 8, 9; `lava`: IDs 10, 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FluidKind {
    Water,
    Lava,
}

impl FluidKind {
    /// Identify whether a 1.8.9 block state `(id << 4) | meta` is water (`8 | 9`) or lava (`10 | 11`).
    #[inline]
    pub const fn from_block_state(state: u16) -> Option<Self> {
        match blocks::block_id(state) {
            8 | 9 => Some(Self::Water),
            10 | 11 => Some(Self::Lava),
            _ => None,
        }
    }

    /// Returns `true` if `state` belongs to the same fluid family as `self`.
    #[inline]
    pub const fn is_same_fluid(self, state: u16) -> bool {
        let id = blocks::block_id(state);
        match self {
            Self::Water => id == 8 || id == 9,
            Self::Lava => id == 10 || id == 11,
        }
    }

    /// Returns `true` if this fluid is lava.
    #[inline]
    pub const fn is_lava(self) -> bool {
        matches!(self, Self::Lava)
    }

    /// Vanilla 1.8.9 still texture name inside `assets/minecraft/textures/blocks/`.
    #[inline]
    pub const fn still_texture_name(self) -> &'static str {
        match self {
            Self::Water => "water_still",
            Self::Lava => "lava_still",
        }
    }

    /// Vanilla 1.8.9 flowing texture name inside `assets/minecraft/textures/blocks/`.
    #[inline]
    pub const fn flow_texture_name(self) -> &'static str {
        match self {
            Self::Water => "water_flow",
            Self::Lava => "lava_flow",
        }
    }
}

/// UV atlas tiles for one fluid family (`still` + `flow`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FluidTiles {
    pub still: AtlasTile,
    pub flow: AtlasTile,
}

impl FluidTiles {
    /// Look up both `*_still` and `*_flow` tiles for `kind` from a packed [`BlockAtlas`].
    pub fn from_atlas(atlas: &BlockAtlas, kind: FluidKind) -> Self {
        Self {
            still: atlas.get(kind.still_texture_name()),
            flow: atlas.get(kind.flow_texture_name()),
        }
    }

    /// Unit `[0..1, 0..1]` tiles for standalone meshing or unit tests without a texture atlas.
    pub const fn unit() -> Self {
        let tile = AtlasTile {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 1.0,
            tile_index: 0,
        };
        Self {
            still: tile,
            flow: tile,
        }
    }
}

/// Rendering configuration passed to [`append_fluid_block_mesh_with_light`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FluidMeshConfig {
    /// Atlas UV rectangles for the fluid's still and flowing textures.
    pub tiles: FluidTiles,
    /// Biome tint RGB applied to water (ignored for lava, which always uses `[1.0, 1.0, 1.0]`).
    pub tint_rgb: [f32; 3],
    /// Sky daylight factor (`0.2..=1.0`, default `1.0` = noon).
    pub daylight: f32,
    /// `true` = Fancy Leaves (leaves are non-opaque, fluid side/bottom faces render against leaves);
    /// `false` = Fast Leaves (`BlockLeaves.isOpaqueCube() == true`, leaves cull fluid side/bottom faces).
    pub fancy_leaves: bool,
}

impl Default for FluidMeshConfig {
    fn default() -> Self {
        Self {
            tiles: FluidTiles::unit(),
            tint_rgb: [1.0, 1.0, 1.0],
            daylight: 1.0,
            fancy_leaves: true,
        }
    }
}

/// Clean translucent-pass fluid vertex layout matching `TerrainVertex` (`#[repr(C)]`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FluidVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    /// RGB = tint multiplied by block/sky light; A = directional face shade.
    pub color_shade: [f32; 4],
}

/// Fluid geometry with the corresponding light coordinates and corner samples.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FluidBlockMesh {
    pub vertices: Vec<FluidVertex>,
    pub indices: Vec<u32>,
    pub kind: Option<FluidKind>,
    /// Corner top heights `[h00 (x0,z0), h01 (x0,z1), h11 (x1,z1), h10 (x1,z0)]` in `0.0..=1.0`.
    pub corner_heights: [f32; 4],
    /// Horizontal flow angle in radians (`None` = still, `Some(rad)` = flowing).
    pub flow_angle: Option<f32>,
    /// `true` when the top face selects `water_flow`/`lava_flow` with rotated UVs,
    /// `false` when it selects `water_still`/`lava_still`.
    pub uses_flow_texture: bool,
    /// Per-vertex normalized dynamic lightmap coordinates `[block_light / 15.0, sky_light / 15.0]`
    /// sampled per-face at `pos` (top), `pos.down()` (bottom), and `pos.offset(side)` (N/S/W/E).
    pub vertex_light_uv: Vec<[f32; 2]>,
}

impl FluidBlockMesh {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
}

/// Vanilla 1.8.9 directional face shade for fluid quads (`BlockFluidRenderer.java`).
#[inline]
const fn fluid_face_shade(face: Face) -> f32 {
    match face {
        Face::Up => 1.0,
        Face::Down => 0.5,
        Face::North | Face::South => 0.8,
        Face::West | Face::East => 0.6,
    }
}

/// Vanilla 1.8.9 `Material.isSolid()` classification used by `BlockFluidRenderer.getFluidHeight`.
///
/// Air, fire, liquids, plants, vines, rails, torches, circuits, snow layers, carpets, and portals
/// are non-solid and pull adjacent fluid corners downward; opaque blocks, glass, leaves, slabs,
/// stairs, fences, ice, and cobweb are solid and keep adjacent fluid corners flat.
#[inline]
const fn is_material_solid(state: u16) -> bool {
    let id = blocks::block_id(state);
    if id == 0 || id >= valkyria_world::BLOCK_ID_COUNT as u16 {
        return false;
    }
    if id == 30 {
        // Material.web has isSolid() == true in 1.8.9.
        return true;
    }
    !matches!(
        id,
        0 | 6
            | 8..=11
            | 27
            | 28
            | 31..=32
            | 37..=40
            | 50
            | 51
            | 55
            | 59
            | 65
            | 66
            | 69
            | 75..=78
            | 83
            | 90
            | 93
            | 94
            | 104..=106
            | 111
            | 115
            | 119
            | 127
            | 131
            | 132
            | 140..=144
            | 149
            | 150
            | 157
            | 171
            | 175
    )
}

/// Returns `true` if `state` is an opaque full cube that completely hides an adjacent fluid face.
#[inline]
const fn is_opaque_full_cube(state: u16) -> bool {
    let props = block_props(state);
    props.opaque && matches!(props.shape, BlockShape::FullCube)
}

/// Exact Minecraft 1.8.9 `BlockFluidRenderer.getFluidHeight` for a corner at grid vertex `(cx, wy, cz)`.
///
/// Samples the 2x2 horizontal neighborhood `{(cx, cz), (cx-1, cz), (cx, cz-1), (cx-1, cz-1)}`:
/// - If any of the 4 cells has matching fluid directly above (`wy + 1`), immediately returns `1.0`.
/// - Matching full source (`meta == 0`) or falling (`meta >= 8`) blocks add `10x` AND then the
///   unconditional `1x` (`BlockFluidRenderer.java:239-245`, total weight `11`) at `liquid_height_percent(meta)`.
/// - Matching flowing blocks (`meta in 1..=7`) are weighted `1x` at `liquid_height_percent(meta)`.
/// - Non-matching, non-solid blocks (air, plants, other fluid) contribute weight `1x` at drop `1.0`.
/// - Solid non-matching blocks are skipped so fluid surfaces stay flat against walls.
pub fn get_fluid_height<W: FluidBlockAccess + ?Sized>(
    world: &W,
    cx: i32,
    wy: i32,
    cz: i32,
    kind: FluidKind,
) -> f32 {
    let mut weight: u32 = 0;
    let mut drop_sum: f32 = 0.0;

    for j in 0..4 {
        let bx = cx - (j & 1);
        let bz = cz - ((j >> 1) & 1);

        if kind.is_same_fluid(world.lookup_block_state(bx, wy + 1, bz)) {
            return 1.0;
        }

        let state = world.lookup_block_state(bx, wy, bz);
        if kind.is_same_fluid(state) {
            let level = blocks::meta(state);
            let drop = liquid_height_percent(level);
            // Exact vanilla 1.8.9 `BlockFluidRenderer.getFluidHeight`: no `else`!
            // Source (0) and falling (>= 8) add 10x AND the unconditional 1x below (weight = 11).
            if level == 0 || level >= 8 {
                drop_sum += drop * 10.0;
                weight += 10;
            }
            drop_sum += drop;
            weight += 1;
        } else if !is_material_solid(state) {
            drop_sum += 1.0;
            weight += 1;
        }
    }

    if weight == 0 {
        1.0 - liquid_height_percent(0)
    } else {
        (1.0 - drop_sum / (weight as f32)).clamp(0.0, 1.0)
    }
}

/// Exact Minecraft 1.8.9 `BlockLiquid.getFlowDirection` horizontal flow angle in radians.
///
/// Computes the 1.8.9 flow vector via [`compute_liquid_flow_vector`]:
/// - Returns `None` when horizontal flow `(fx, fz)` is zero (use `water_still` / `lava_still`).
/// - Returns `Some(atan2(fz, fx) - PI/2)` when flowing horizontally (use `water_flow` / `lava_flow`
///   rotated by this angle).
pub fn compute_flow_angle<W: FluidBlockAccess + ?Sized>(
    world: &W,
    wx: i32,
    wy: i32,
    wz: i32,
    kind: FluidKind,
) -> Option<f32> {
    let flow = compute_liquid_flow_vector(world, wx, wy, wz, kind.is_lava());
    let fx = flow[0];
    let fz = flow[2];
    if fx.abs() < 1.0e-5 && fz.abs() < 1.0e-5 {
        None
    } else {
        Some((fz.atan2(fx) - std::f64::consts::FRAC_PI_2) as f32)
    }
}

/// Returns `true` if `neighbor` culls a side or bottom face of fluid `kind`
/// per vanilla 1.8.9 `BlockLiquid.shouldSideBeRendered` (`BlockLiquid.java:87-93`):
/// `material == this.blockMaterial` -> false; `side == UP` -> true;
/// else `!neighbor.isOpaqueCube()` (Ice `79` has `isOpaqueCube() == false`, so faces DO render;
/// Fast Leaves `18 | 161` when `!fancy_leaves` have `isOpaqueCube() == true`, so they cull!).
#[inline]
const fn culls_fluid_side_or_bottom(kind: FluidKind, neighbor: u16, fancy_leaves: bool) -> bool {
    kind.is_same_fluid(neighbor)
        || is_opaque_full_cube(neighbor)
        || (!fancy_leaves && matches!(blocks::block_id(neighbor), 18 | 161))
}

/// Exact vanilla 1.8.9 `BlockLiquid.shouldRenderSides(blockAccess, pos)` (`BlockLiquid.java:101`):
/// checks `!neighbor.isFullBlock()` (`leaves`/`leaves2` permanently have `isFullBlock() == true`).
#[inline]
fn should_render_sides<W: FluidBlockAccess + ?Sized>(
    world: &W,
    wx: i32,
    wy: i32,
    wz: i32,
    kind: FluidKind,
) -> bool {
    for dx in -1..=1 {
        for dz in -1..=1 {
            let neighbor = world.lookup_block_state(wx + dx, wy, wz + dz);
            let nid = blocks::block_id(neighbor);
            if !kind.is_same_fluid(neighbor)
                && !is_opaque_full_cube(neighbor)
                && !matches!(nid, 18 | 161)
            {
                return true;
            }
        }
    }
    false
}

/// Vanilla 1.8.9 per-face fluid light sampling (`BlockLiquid.getMixedBrightnessForBlock`):
/// returns `(block_light, sky_light)` taking max of `(wx, wy, wz)` and `(wx, wy + 1, wz)` including
/// block self-emission (e.g. lava emits block light `15`).
#[inline]
fn fluid_light_levels<W: FluidBlockAccess + ?Sized>(
    world: &W,
    wx: i32,
    wy: i32,
    wz: i32,
) -> (u8, u8) {
    let s0 = world.lookup_block_state(wx, wy, wz);
    let s1 = world.lookup_block_state(wx, wy + 1, wz);
    let (bl0, sl0) = world.get_light_levels(wx, wy, wz);
    let (bl1, sl1) = world.get_light_levels(wx, wy + 1, wz);
    let em0 = block_props(s0).light_emission.min(15);
    let em1 = block_props(s1).light_emission.min(15);
    let bl = bl0.max(em0).max(bl1.max(em1)).min(15);
    let sl = sl0.max(sl1).min(15);
    (bl, sl)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Compute top-face UV coordinates for the 4 corners `[v0(x0,z1), v1(x1,z1), v2(x1,z0), v3(x0,z0)]`.
///
/// Matches exact vanilla 1.8.9 `BlockFluidRenderer.java:93-104`:
/// - When `flow_angle` is `None`: returns axis-aligned full-tile UVs from `tiles.still`.
/// - When `flow_angle` is `Some(angle)`: rotates a half-tile (`0..8` of `0..16`, radius `0.25`)
///   square around the center `(0.5, 0.5)` of the 32×32 `tiles.flow` sprite (`sin(angle)*0.25`,
///   `cos(angle)*0.25`).
#[inline]
fn compute_top_uvs(tiles: &FluidTiles, flow_angle: Option<f32>) -> [[f32; 2]; 4] {
    match flow_angle {
        None => {
            let t = tiles.still;
            [[t.u0, t.v1], [t.u1, t.v1], [t.u1, t.v0], [t.u0, t.v0]]
        }
        Some(angle) => {
            let t = tiles.flow;
            let (sin_a, cos_a) = angle.sin_cos();
            let s = sin_a * 0.25;
            let c = cos_a * 0.25;
            let map_uv = |ou: f32, ov: f32| -> [f32; 2] {
                [
                    lerp(t.u0, t.u1, (0.5 + ou).clamp(0.0, 1.0)),
                    lerp(t.v0, t.v1, (0.5 + ov).clamp(0.0, 1.0)),
                ]
            };
            // Matches vertex order: v0=(x0,z1), v1=(x1,z1), v2=(x1,z0), v3=(x0,z0)
            [
                map_uv(-c + s, c + s),  // (x0, z1)
                map_uv(c + s, c - s),   // (x1, z1)
                map_uv(c - s, -c - s),  // (x1, z0)
                map_uv(-c - s, -c + s), // (x0, z0)
            ]
        }
    }
}

#[inline]
fn corner_heights<W: FluidBlockAccess + ?Sized>(
    world: &W,
    x: i32,
    y: i32,
    z: i32,
    kind: FluidKind,
) -> [f32; 4] {
    [
        get_fluid_height(world, x, y, z, kind),
        get_fluid_height(world, x, y, z + 1, kind),
        get_fluid_height(world, x + 1, y, z + 1, kind),
        get_fluid_height(world, x + 1, y, z, kind),
    ]
}

#[inline]
fn noon_fluid_lightmap() -> &'static LightmapTable {
    static LM: std::sync::OnceLock<LightmapTable> = std::sync::OnceLock::new();
    LM.get_or_init(|| LightmapTable::with_daylight(1.0))
}

/// Append one fluid block directly to caller-owned geometry and lightmap buffers.
/// Fully hidden cells return before sampling heights, flow or lighting. Each
/// visible face gets one normalized `[block light, sky light]` pair per vertex.
#[allow(clippy::too_many_arguments)]
pub fn append_fluid_block_mesh_with_light<W: FluidBlockAccess + ?Sized>(
    world: &W,
    wx: i32,
    wy: i32,
    wz: i32,
    config: &FluidMeshConfig,
    verts: &mut Vec<FluidVertex>,
    light_uvs: &mut Vec<[f32; 2]>,
    indices: &mut Vec<u32>,
) -> bool {
    let state = world.lookup_block_state(wx, wy, wz);
    let Some(kind) = FluidKind::from_block_state(state) else {
        return false;
    };

    let above_state = world.lookup_block_state(wx, wy + 1, wz);
    let below_state = world.lookup_block_state(wx, wy - 1, wz);
    let north_state = world.lookup_block_state(wx, wy, wz - 1);
    let south_state = world.lookup_block_state(wx, wy, wz + 1);
    let west_state = world.lookup_block_state(wx - 1, wy, wz);
    let east_state = world.lookup_block_state(wx + 1, wy, wz);

    let render_top = !kind.is_same_fluid(above_state);
    let render_bottom = !culls_fluid_side_or_bottom(kind, below_state, config.fancy_leaves);
    let render_north = !culls_fluid_side_or_bottom(kind, north_state, config.fancy_leaves);
    let render_south = !culls_fluid_side_or_bottom(kind, south_state, config.fancy_leaves);
    let render_west = !culls_fluid_side_or_bottom(kind, west_state, config.fancy_leaves);
    let render_east = !culls_fluid_side_or_bottom(kind, east_state, config.fancy_leaves);

    if !(render_top || render_bottom || render_north || render_south || render_west || render_east) {
        return false;
    }

    let need_heights = render_top || render_north || render_south || render_west || render_east;
    let [h00, h01, h11, h10] = if need_heights {
        corner_heights(world, wx, wy, wz, kind)
    } else {
        [1.0; 4]
    };
    let flow_angle = if render_top {
        compute_flow_angle(world, wx, wy, wz, kind)
    } else {
        None
    };

    let tint = if kind.is_lava() {
        [1.0, 1.0, 1.0]
    } else {
        config.tint_rgb
    };
    let custom_lm;
    let lightmap: &LightmapTable = if (config.daylight - 1.0).abs() < 1e-6 {
        noon_fluid_lightmap()
    } else {
        custom_lm = LightmapTable::with_daylight(config.daylight);
        &custom_lm
    };
    let sample_tinted_rgb_and_uv = |sx: i32, sy: i32, sz: i32| -> ([f32; 3], [f32; 2]) {
        let (bl, sl) = if kind.is_lava() {
            (15, 0)
        } else {
            fluid_light_levels(world, sx, sy, sz)
        };
        let light = lightmap.get(sl, bl);
        (
            [tint[0] * light[0], tint[1] * light[1], tint[2] * light[2]],
            [bl as f32 / 15.0, sl as f32 / 15.0],
        )
    };

    let x0 = wx as f32;
    let y0 = wy as f32;
    let z0 = wz as f32;
    let x1 = x0 + 1.0;
    let z1 = z0 + 1.0;

    let adj_h = |h: f32| -> f32 {
        if render_top {
            (h - FLUID_RENDER_EPSILON).max(0.0)
        } else {
            h
        }
    };
    let ah00 = adj_h(h00);
    let ah01 = adj_h(h01);
    let ah11 = adj_h(h11);
    let ah10 = adj_h(h10);
    let y00 = y0 + ah00;
    let y01 = y0 + ah01;
    let y11 = y0 + ah11;
    let y10 = y0 + ah10;

    let start_idx_len = indices.len();

    if render_top {
        let uvs = compute_top_uvs(&config.tiles, flow_angle);
        let (top_rgb, top_luv) = sample_tinted_rgb_and_uv(wx, wy, wz);
        let cs = [top_rgb[0], top_rgb[1], top_rgb[2], fluid_face_shade(Face::Up)];
        let base_v = verts.len() as u32;

        verts.extend_from_slice(&[
            FluidVertex { pos: [x0, y01, z1], uv: uvs[0], color_shade: cs },
            FluidVertex { pos: [x1, y11, z1], uv: uvs[1], color_shade: cs },
            FluidVertex { pos: [x1, y10, z0], uv: uvs[2], color_shade: cs },
            FluidVertex { pos: [x0, y00, z0], uv: uvs[3], color_shade: cs },
        ]);
        light_uvs.extend_from_slice(&[top_luv; 4]);
        indices.extend_from_slice(&[
            base_v,
            base_v + 1,
            base_v + 2,
            base_v,
            base_v + 2,
            base_v + 3,
        ]);

        if should_render_sides(world, wx, wy + 1, wz, kind) {
            indices.extend_from_slice(&[
                base_v,
                base_v + 2,
                base_v + 1,
                base_v,
                base_v + 3,
                base_v + 2,
            ]);
        }
    }

    if render_bottom {
        let t = config.tiles.still;
        let (bot_bl, bot_sl) = if kind.is_lava() {
            (15, 0)
        } else {
            fluid_light_levels(world, wx, wy - 1, wz)
        };
        let bot_light = lightmap.get(bot_sl, bot_bl);
        let bot_luv = [bot_bl as f32 / 15.0, bot_sl as f32 / 15.0];
        let cs = [bot_light[0], bot_light[1], bot_light[2], fluid_face_shade(Face::Down)];
        let base_v = verts.len() as u32;

        verts.extend_from_slice(&[
            FluidVertex { pos: [x0, y0, z0], uv: [t.u0, t.v0], color_shade: cs },
            FluidVertex { pos: [x1, y0, z0], uv: [t.u1, t.v0], color_shade: cs },
            FluidVertex { pos: [x1, y0, z1], uv: [t.u1, t.v1], color_shade: cs },
            FluidVertex { pos: [x0, y0, z1], uv: [t.u0, t.v1], color_shade: cs },
        ]);
        light_uvs.extend_from_slice(&[bot_luv; 4]);
        indices.extend_from_slice(&[
            base_v,
            base_v + 1,
            base_v + 2,
            base_v,
            base_v + 2,
            base_v + 3,
        ]);
    }

    if render_north || render_south || render_west || render_east {
        let side_tile = config.tiles.flow;
        let side_u0 = side_tile.u0;
        let side_u1 = lerp(side_tile.u0, side_tile.u1, 0.5);
        let side_v_bot = lerp(side_tile.v0, side_tile.v1, 0.5);
        let mut emit_side = |face: Face,
                             p0: [f32; 3],
                             p1: [f32; 3],
                             p2: [f32; 3],
                             p3: [f32; 3],
                             h_left: f32,
                             h_right: f32| {
            if h_left <= 0.0 && h_right <= 0.0 {
                return;
            }
            let [nx, ny, nz] = face.normal();
            let (side_rgb, side_luv) = sample_tinted_rgb_and_uv(wx + nx, wy + ny, wz + nz);
            let cs = [side_rgb[0], side_rgb[1], side_rgb[2], fluid_face_shade(face)];
            let v_top_l = lerp(side_tile.v0, side_tile.v1, (1.0 - h_left.clamp(0.0, 1.0)) * 0.5);
            let v_top_r = lerp(side_tile.v0, side_tile.v1, (1.0 - h_right.clamp(0.0, 1.0)) * 0.5);
            let base_v = verts.len() as u32;

            verts.extend_from_slice(&[
                FluidVertex { pos: p0, uv: [side_u1, side_v_bot], color_shade: cs },
                FluidVertex { pos: p1, uv: [side_u0, side_v_bot], color_shade: cs },
                FluidVertex { pos: p2, uv: [side_u0, v_top_r], color_shade: cs },
                FluidVertex { pos: p3, uv: [side_u1, v_top_l], color_shade: cs },
            ]);
            light_uvs.extend_from_slice(&[side_luv; 4]);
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
        };

        let eps = FLUID_RENDER_EPSILON;
        if render_north {
            emit_side(
                Face::North,
                [x1, y0, z0 + eps],
                [x0, y0, z0 + eps],
                [x0, y00, z0 + eps],
                [x1, y10, z0 + eps],
                ah10,
                ah00,
            );
        }
        if render_south {
            emit_side(
                Face::South,
                [x0, y0, z1 - eps],
                [x1, y0, z1 - eps],
                [x1, y11, z1 - eps],
                [x0, y01, z1 - eps],
                ah01,
                ah11,
            );
        }
        if render_west {
            emit_side(
                Face::West,
                [x0 + eps, y0, z0],
                [x0 + eps, y0, z1],
                [x0 + eps, y01, z1],
                [x0 + eps, y00, z0],
                ah00,
                ah01,
            );
        }
        if render_east {
            emit_side(
                Face::East,
                [x1 - eps, y0, z1],
                [x1 - eps, y0, z0],
                [x1 - eps, y10, z0],
                [x1 - eps, y11, z1],
                ah11,
                ah10,
            );
        }
    }

    indices.len() > start_idx_len
}

#[cfg(test)]
mod tests;
