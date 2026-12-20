//! Full Minecraft 1.8.9 Smooth Lighting, 4-Corner Ambient Occlusion, Lightmap Brightness Table,
//! and 3x3 Biome Color Blending.
//!
//! Matches vanilla Minecraft 1.8.9 decompiled sources:
//! - `net.minecraft.client.renderer.BlockModelRenderer$AmbientOcclusionFace`
//!   (`updateVertexBrightness`, `getAoBrightness`, quad diagonal flip)
//! - `net.minecraft.world.WorldProvider` (`generateLightBrightnessTable`)
//! - `net.minecraft.client.renderer.EntityRenderer` (`updateLightmap`)
//! - `net.minecraft.world.biome.BiomeColorHelper` (3x3 horizontal biome color averaging)

use valkyria_core::{ChunkPos, Face};
#[cfg(test)]
use valkyria_world::{TintKind, block_props};
use valkyria_world::ClientWorld;

/// Vanilla 1.8.9 ambient occlusion light value for an opaque occluder (`0.2`).
pub const AO_OCCLUDED: f32 = 0.2;

/// Vanilla 1.8.9 ambient occlusion light value for an unoccluded space (`1.0`).
pub const AO_OPEN: f32 = 1.0;

/// Minimum sky daylight factor (midnight, `0.2`) matching vanilla 1.8.9 `World.getSunBrightness`.
pub const MIN_DAYLIGHT: f32 = 0.2;

/// Maximum sky daylight factor (noon, `1.0`).
pub const MAX_DAYLIGHT: f32 = 1.0;

/// Default Plains biome ID (`1`) used when a neighbor chunk column is unloaded.
const DEFAULT_BIOME_ID: u8 = 1;

/// Vanilla 1.8.9 directional face brightness multipliers (`EnumFacing`).
#[inline]
pub const fn face_shade(face: Face) -> f32 {
    match face {
        Face::Up => 1.0,
        Face::Down => 0.5,
        Face::North | Face::South => 0.8,
        Face::West | Face::East => 0.6,
    }
}

/// Binary corner offsets `(cx, cy, cz) in {0, 1}^3` matching CCW outward-facing quads
/// for each of the 6 cardinal faces.
#[cfg(test)]
#[inline]
const fn face_corner_bits(face: Face) -> [(u8, u8, u8); 4] {
    match face {
        Face::Up => [(0, 1, 1), (1, 1, 1), (1, 1, 0), (0, 1, 0)],
        Face::Down => [(0, 0, 0), (1, 0, 0), (1, 0, 1), (0, 0, 1)],
        Face::North => [(1, 0, 0), (0, 0, 0), (0, 1, 0), (1, 1, 0)],
        Face::South => [(0, 0, 1), (1, 0, 1), (1, 1, 1), (0, 1, 1)],
        Face::West => [(0, 0, 0), (0, 0, 1), (0, 1, 1), (0, 1, 0)],
        Face::East => [(1, 0, 1), (1, 0, 0), (1, 1, 0), (1, 1, 1)],
    }
}

/// Emit optimal CCW triangle indices for a 4-vertex quad `[base, base+1, base+2, base+3]`.
///
/// Connects the brighter AO diagonal to eliminate ambient occlusion interpolation anisotropy:
/// - `flip_quad == true` (`ao[0] + ao[2] > ao[1] + ao[3]`): split along diagonal `0-2`
/// - `flip_quad == false` (`ao[0] + ao[2] <= ao[1] + ao[3]`): split along diagonal `1-3`
#[inline]
pub const fn quad_indices(base: u32, flip_quad: bool) -> [u32; 6] {
    if flip_quad {
        [base, base + 1, base + 2, base, base + 2, base + 3]
    } else {
        [base, base + 1, base + 3, base + 1, base + 2, base + 3]
    }
}

/// Exact vanilla 1.8.9 `WorldProvider.generateLightBrightnessTable()` curve for light levels `0..=15`.
///
/// Formula: `f1 = 1.0 - level / 15.0; (1.0 - f1) / (f1 * 3.0 + 1.0)`.
#[inline]
pub fn raw_light_brightness(level: u8) -> f32 {
    let clamped = level.min(15) as f32;
    let f1 = 1.0 - clamped / 15.0;
    (1.0 - f1) / (f1 * 3.0 + 1.0)
}

/// Precomputed 16x16 Minecraft 1.8.9 lightmap brightness table (`[sky][block] -> [r, g, b]`).
///
/// Combines vanilla's gamma-curved 0..=15 sky & block light ramp with the current sky daylight
/// factor (`0.2..=1.0`), cool moonlight tint at night, warm torchlight tint for block light,
/// and user gamma (`0.0` = Moody .. `1.0` = Bright).
#[derive(Debug, Clone, PartialEq)]
pub struct LightmapTable {
    /// Current sky daylight factor clamped to `0.2..=1.0`.
    pub daylight: f32,
    /// User gamma setting clamped to `0.0..=1.0` (vanilla default `0.5`).
    pub gamma: f32,
    /// Indexed as `entries[sky_light][block_light]` for `0..=15`.
    pub entries: [[[f32; 3]; 16]; 16],
}

impl Default for LightmapTable {
    fn default() -> Self {
        Self::new(MAX_DAYLIGHT, 0.5)
    }
}

impl LightmapTable {
    /// Build a 16x16 vanilla 1.8.9 lightmap for the given `daylight` (`0.2..=1.0`)
    /// and `gamma` (`0.0..=1.0`).
    pub fn new(daylight: f32, gamma: f32) -> Self {
        let daylight = daylight.clamp(MIN_DAYLIGHT, MAX_DAYLIGHT);
        let gamma = gamma.clamp(0.0, 1.0);

        let mut base = [0.0f32; 16];
        for (i, slot) in base.iter_mut().enumerate() {
            *slot = raw_light_brightness(i as u8);
        }

        // Subtle cool-blue tint for moonlight when daylight < 1.0; pure white at noon (1.0).
        let sky_rg_scale = daylight * 0.65 + 0.35;

        let mut entries = [[[0.0f32; 3]; 16]; 16];
        for (sky, row) in entries.iter_mut().enumerate() {
            let f4 = base[sky] * daylight;
            let sky_r = f4 * sky_rg_scale;
            let sky_g = f4 * sky_rg_scale;
            let sky_b = f4;

            for (block, rgb) in row.iter_mut().enumerate() {
                // Exact vanilla 1.8.9 `EntityRenderer.updateLightmap` warm torchlight curve
                // (no artificial 0.92/0.97/0.90 clamps — high block light 14..=15 saturates naturally):
                //   f5 = table[block] * 1.5
                //   f6 = f5 * ((f5 * 0.6 + 0.4) * 0.6 + 0.4)
                //   f7 = f5 * (f5 * f5 * 0.6 + 0.4)
                let f5 = base[block] * 1.5;
                let bl_r = f5;
                let bl_g = f5 * ((f5 * 0.6 + 0.4) * 0.6 + 0.4);
                let bl_b = f5 * (f5 * f5 * 0.6 + 0.4);

                let apply_gamma = |raw: f32| -> f32 {
                    let c = (raw * 0.96 + 0.03).clamp(0.0, 1.0);
                    let inv = 1.0 - c;
                    let curved = 1.0 - inv * inv * inv * inv;
                    let blended = c * (1.0 - gamma) + curved * gamma;
                    (blended * 0.96 + 0.03).clamp(0.0, 1.0)
                };

                *rgb = [
                    apply_gamma(sky_r + bl_r),
                    apply_gamma(sky_g + bl_g),
                    apply_gamma(sky_b + bl_b),
                ];
            }
        }

        Self {
            daylight,
            gamma,
            entries,
        }
    }

    /// Convenience constructor using vanilla's default gamma (`0.5`).
    #[inline]
    pub fn with_daylight(daylight: f32) -> Self {
        Self::new(daylight, 0.5)
    }

    /// Exact discrete lightmap lookup for integer `(sky_light, block_light)` in `0..=15`.
    #[inline]
    pub fn get(&self, sky_light: u8, block_light: u8) -> [f32; 3] {
        self.entries[sky_light.min(15) as usize][block_light.min(15) as usize]
    }

    /// Bilinearly interpolated lightmap lookup for smooth fractional `(sky_light, block_light)`
    /// in `0.0..=15.0`.
    #[inline]
    pub fn sample(&self, sky_light: f32, block_light: f32) -> [f32; 3] {
        let s = sky_light.clamp(0.0, 15.0);
        let b = block_light.clamp(0.0, 15.0);

        let s0 = (s.floor() as usize).min(15);
        let s1 = (s0 + 1).min(15);
        let b0 = (b.floor() as usize).min(15);
        let b1 = (b0 + 1).min(15);

        let fs = s - s0 as f32;
        let fb = b - b0 as f32;

        let c00 = self.entries[s0][b0];
        let c01 = self.entries[s0][b1];
        let c10 = self.entries[s1][b0];
        let c11 = self.entries[s1][b1];

        let mut out = [0.0f32; 3];
        for ch in 0..3 {
            let row0 = c00[ch] + (c01[ch] - c00[ch]) * fb;
            let row1 = c10[ch] + (c11[ch] - c10[ch]) * fb;
            out[ch] = row0 + (row1 - row0) * fs;
        }
        out
    }
}

/// Per-vertex ambient occlusion and smooth light values computed for one corner of a block face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornerLight {
    /// Ambient occlusion multiplier in `0.2..=1.0` (`1.0` = open, `0.4` = blocked corner on open face).
    pub ao: f32,
    /// Smoothly averaged sky light in `0.0..=15.0`.
    pub sky_light: f32,
    /// Smoothly averaged block light in `0.0..=15.0`.
    pub block_light: f32,
}

/// Complete smooth-lighting output for a single face of a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceSmoothLighting {
    /// Exact 4-corner `(ao, sky_light, block_light)` in [`face_corner_bits`] order.
    pub corners: [CornerLight; 4],
    /// Final per-vertex RGB brightness triples (`light_rgb[i] * corners[i].ao * face_shade`).
    pub vertex_rgb: [[f32; 3]; 4],
    /// Unshaded per-vertex lightmap RGB triples (before multiplying by `ao * face_shade`).
    pub light_rgb: [[f32; 3]; 4],
    /// Vanilla directional face shade (`Up=1.0, Down=0.5, N/S=0.8, E/W=0.6`).
    pub face_shade: f32,
    /// Optimal quad diagonal flip boolean (`ao[0] + ao[2] > ao[1] + ao[3]`).
    /// Pass directly to [`quad_indices`] to eliminate AO anisotropy artifacts.
    pub flip_quad: bool,
}

/// Fast O(1) voxel, light, and biome source abstraction for smooth lighting & biome blending.
///
/// Implemented by [`ClientWorld`] directly and by cached 3x3 chunk neighborhoods in the chunk
/// mesher so face lighting avoids per-lookup `HashMap` hashing.
pub trait SmoothLightSource {
    /// Return the 16-bit block state at world coordinates `(wx, wy, wz)`.
    fn get_block_state(&self, wx: i32, wy: i32, wz: i32) -> u16;
    /// Return `(block_light, sky_light)` in `0..=15` at world coordinates `(wx, wy, wz)`.
    fn get_voxel_light(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8);
    /// Return the vanilla biome ID at world column `(wx, wz)`, defaulting to Plains (`1`).
    fn get_biome_id(&self, wx: i32, wz: i32) -> u8;
}

impl SmoothLightSource for ClientWorld {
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
        get_world_biome(self, wx, wz)
    }
}

/// Returns `true` if `block_id` uses neighbor brightness in vanilla 1.8.9
/// (`Block.java:1451-1467`: `BlockStairs`, `BlockSlab`, `Blocks.farmland`, `block.translucent`,
/// or `block.lightOpacity == 0`, excluding `Material.air`).
#[inline]
pub const fn uses_neighbor_brightness(block_id: u16) -> bool {
    if block_id == 0 {
        return false;
    }
    if matches!(
        block_id,
        // Slabs (single & double)
        43 | 44 | 125 | 126 | 181 | 182
            // All 13 stairs
            | 53 | 67 | 108 | 109 | 114 | 128 | 134..=136 | 156 | 163 | 164 | 180
            // Farmland
            | 60
            // Translucent / lightOpacity == 0 non-air blocks (`Block.java:1451-1467`):
            // Excludes Water (`8, 9`, opacity 3), Cobweb (`30`, opacity 1), Ice (`79`, opacity 3);
            // includes Mob Spawner (`52`, opacity 0).
            | 6 | 10 | 11 | 20 | 26..=29 | 31..=34 | 36..=40 | 50..=52 | 54 | 55 | 59
            | 63..=66 | 68..=72 | 75..=78 | 81 | 83 | 85 | 90 | 92..=96
            | 101 | 102 | 104..=107 | 111 | 113 | 115..=120 | 122 | 127
            | 130..=132 | 138..=146 | 147..=151 | 154 | 157 | 160 | 165 | 166
            | 167 | 171 | 175..=178 | 183..=197
    ) {
        return true;
    }
    false
}

/// Returns `true` if `state` casts full ambient occlusion (`getAmbientOcclusionLightValue() == 0.2F`).
///
/// Matches vanilla 1.8.9 `Block.getAmbientOcclusionLightValue()` -> `isBlockNormalCube()`
/// (`blockMaterial.blocksMovement() && isFullCube()`): includes full cubes such as Leaves (`18, 161`),
/// TNT (`46`), Mob Spawner (`52`), Ice (`79`), Glowstone (`89`), End Portal Frame (`120`),
/// Slime (`165`), and Sea Lantern (`169`), while excluding Glass (`20, 95`, `isFullCube() == false`)
/// and Barrier (`166`, overrides `getAmbientOcclusionLightValue() -> 1.0F`).
#[cfg(test)]
#[inline]
fn is_ao_occluder(state: u16) -> bool {
    let props = block_props(state);
    let id = state >> 4;
    if matches!(id, 18 | 46 | 52 | 79 | 89 | 120 | 161 | 165 | 169) {
        return true;
    }
    props.opaque && matches!(props.shape, valkyria_world::BlockShape::FullCube)
}

/// Exact vanilla 1.8.9 `Block.isTranslucent()` (`Block.java:204` `!material.blocksLight()` plus
/// `BlockBarrier.java:14` `this.translucent = true`), used by `BlockModelRenderer.AmbientOcclusionFace`
/// (`BlockModelRenderer.java:324-327`) to test whether two adjacent side blocks block diagonal light.
///
/// Only `MaterialTransparent`, `MaterialLogic`, and `MaterialPortal` override `blocksLight() -> false`.
/// `MaterialLiquid` (water/lava), `Material.rock/wood/iron` (pressure plates, daylight detectors),
/// and `Material.glass` inherit `Material.blocksLight() == true` (`translucent == false`).
#[inline]
pub const fn is_block_translucent(state: u16) -> bool {
    matches!(
        state >> 4,
        0 // Material.air (MaterialTransparent)
            | 6 // sapling (Material.plants / MaterialLogic)
            | 27 | 28 | 66 | 157 // rails (Material.circuits / MaterialLogic)
            | 31 | 32 | 37 | 38 | 39 | 40 | 59 | 83 | 104 | 105 | 111 | 115 | 127 | 141 | 142 | 175 // plants/vine (MaterialLogic)
            | 50 | 55 | 65 | 69 | 75 | 76 | 77 | 93 | 94 | 131 | 132 | 140 | 143 | 144 | 149 | 150 // circuits (MaterialLogic): torch, wire, ladder, lever, buttons, redstone diodes/torches, tripwire/hook, flower_pot, skull
            | 51 // fire (MaterialTransparent)
            | 78 // snow_layer (Material.snow / MaterialLogic)
            | 90 | 119 // portals (MaterialPortal)
            | 106 // vine (Material.vine / MaterialLogic)
            | 166 // barrier (explicit `this.translucent = true`)
            | 171 // carpet (Material.carpet / MaterialLogic)
    )
}

/// Sample effective `(block_light, sky_light)` at a world block coordinate,
/// ensuring self-emissive opaque blocks (e.g. glowstone, lit furnace) report their emission
/// (`ChunkCache.getCombinedLight`, `ChunkCache.java:57-65`) and `useNeighborBrightness` blocks
/// (slabs, stairs, farmland, etc.) sample the max light across all 6 `EnumFacing.values()`
/// including `DOWN` (`ChunkCache.getLightForExt`, `ChunkCache.java:92-107`).
#[cfg(test)]
#[inline]
fn sample_block_and_sky<S: SmoothLightSource>(src: &S, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
    let state = src.get_block_state(wx, wy, wz);
    let id = state >> 4;
    let (mut bl, mut sl) = src.get_voxel_light(wx, wy, wz);
    let emission = block_props(state).light_emission.min(15);
    bl = bl.max(emission);
    if uses_neighbor_brightness(id) {
        for (ox, oy, oz) in [
            (0, -1, 0),
            (0, 1, 0),
            (1, 0, 0),
            (-1, 0, 0),
            (0, 0, 1),
            (0, 0, -1),
        ] {
            let (nbl, nsl) = src.get_voxel_light(wx + ox, wy + oy, wz + oz);
            bl = bl.max(nbl);
            sl = sl.max(nsl);
        }
    }
    (bl, sl)
}

/// Exact vanilla 1.8.9 `BlockModelRenderer.AmbientOcclusionFace.getAoBrightness(int, int, int, int)`.
///
/// Combines four packed Minecraft lightmap ints `((sky << 20) | (block << 4))`, substituting
/// `center` for any zero neighbor sample before averaging `(b1 + b2 + b3 + center) >> 2 & 0x00FF00FF`.
#[cfg(test)]
#[inline]
const fn get_ao_brightness_packed(
    mut b1: i32,
    mut b2: i32,
    mut b3: i32,
    center: i32,
) -> i32 {
    if b1 == 0 {
        b1 = center;
    }
    if b2 == 0 {
        b2 = center;
    }
    if b3 == 0 {
        b3 = center;
    }
    ((b1 + b2 + b3 + center) >> 2) & 0x00FF_00FF
}

/// Vanilla 1.8.9 `AmbientOcclusionFace::getAoBrightness` neighbor light substitution:
/// if a neighbor reports `(0, 0)` (typical inside an opaque solid block), substitute the
/// face neighbor's light so solid blocks don't double-darken the lightmap on top of AO.
#[cfg(test)]
#[inline]
fn substitute_zero_light(sample: (u8, u8), face_light: (u8, u8)) -> (f32, f32) {
    if sample.0 == 0 && sample.1 == 0 {
        (face_light.0 as f32, face_light.1 as f32)
    } else {
        (sample.0 as f32, sample.1 as f32)
    }
}

/// Compute full Minecraft 1.8.9 smooth lighting and 4-corner ambient occlusion for `face`
/// of the block at `(wx, wy, wz)`.
///
/// For each of the 4 face corners (in [`face_corner_bits`] CCW order):
/// - Samples the 4 neighbors touching that vertex: the face neighbor `p = pos + face.normal()`,
///   two edge-adjacent neighbors `side1`, `side2`, and the diagonal `corner`.
/// - Applies vanilla 1.8.9 `BlockModelRenderer.AmbientOcclusionFace` exact corner-occlusion rule:
///   when both `side1` and `side2` are opaque, diagonal light is blocked and `side1`'s AO (`0.2`)
///   and light are substituted for the diagonal corner before averaging all 4 samples, yielding
///   `(1.0 + 0.2 + 0.2 + 0.2) * 0.25 = 0.4` on an exposed face (or `0.2` if the face neighbor
///   itself is opaque); otherwise `ao` averages the 4 neighbors (`1.0`, `0.8`, `0.6`, or `0.4`).
/// - Evaluates the provided [`LightmapTable`] at each corner's smooth `(sky_light, block_light)`
///   and multiplies by `ao * face_shade(face)` to produce `vertex_rgb`.
/// - Sets `flip_quad = ao[0] + ao[2] > ao[1] + ao[3]` to select the anisotropy-free diagonal.
#[cfg(test)]
#[inline]
fn compute_face_smooth_lighting(
    world: &ClientWorld,
    wx: i32,
    wy: i32,
    wz: i32,
    face: Face,
    lightmap: &LightmapTable,
) -> FaceSmoothLighting {
    compute_face_smooth_lighting_with(world, wx, wy, wz, face, lightmap)
}

/// Generic O(1)-friendly version of [`compute_face_smooth_lighting`] backed by any [`SmoothLightSource`].
#[cfg(test)]
fn compute_face_smooth_lighting_with<S: SmoothLightSource>(
    world: &S,
    wx: i32,
    wy: i32,
    wz: i32,
    face: Face,
    lightmap: &LightmapTable,
) -> FaceSmoothLighting {
    compute_face_smooth_lighting_ex(world, wx, wy, wz, face, true, lightmap)
}

/// Exact vanilla 1.8.9 `BlockModelRenderer.AmbientOcclusionFace.updateVertexBrightness`
/// (`BlockModelRenderer.java:309-428`) supporting both outer boundary faces (`use_outer = true`,
/// `var7 = var3.offset(face)`) and inner partial-block faces (`use_outer = false`, `var7 = var3`,
/// such as slab tops/undersides and stair steps):
/// - Diagonal corner translucency plane check (`BlockModelRenderer.java:324-327`) tests
///   `side.offset(face)` (`var3 + side + face`) when `use_outer == false` instead of `var3 + side`,
///   and substitutes `ao1` + `side1_raw` (`var17`, `var13`) when both plane neighbors occlude.
/// - Center light `var63` (`BlockModelRenderer.java:372-375`) samples `var3.offset(face)` whenever
///   `use_outer` is true OR `var3.offset(face)` is non-opaque BEFORE `getAoBrightness` averaging,
///   preserving authentic smooth light gradients across slabs, stairs, and farmland.
#[cfg(test)]
fn compute_face_smooth_lighting_ex<S: SmoothLightSource>(
    world: &S,
    wx: i32,
    wy: i32,
    wz: i32,
    face: Face,
    use_outer: bool,
    lightmap: &LightmapTable,
) -> FaceSmoothLighting {
    let [nx, ny, nz] = face.normal();
    let outer_x = wx + nx;
    let outer_y = wy + ny;
    let outer_z = wz + nz;
    let (px, py, pz) = if use_outer {
        (outer_x, outer_y, outer_z)
    } else {
        (wx, wy, wz)
    };

    // Exact `BlockModelRenderer.java:377-379`: `var34 = use_outer ? ao(var7) : ao(var3)` == `ao(px,py,pz)`.
    let face_state = world.get_block_state(px, py, pz);
    let face_opaque = is_ao_occluder(face_state);
    let face_ao = if face_opaque { AO_OCCLUDED } else { AO_OPEN };

    // Exact `BlockModelRenderer.java:372-375`: center light `var63` uses `var3.offset(face)`
    // whenever `use_outer` is true or `var3.offset(face)` is non-opaque BEFORE `getAoBrightness`.
    let outer_state = world.get_block_state(outer_x, outer_y, outer_z);
    let face_light = if use_outer || !block_props(outer_state).opaque {
        sample_block_and_sky(world, outer_x, outer_y, outer_z)
    } else {
        sample_block_and_sky(world, wx, wy, wz)
    };

    let shade = face_shade(face);
    let corner_bits = face_corner_bits(face);

    let mut corners = [CornerLight {
        ao: AO_OPEN,
        sky_light: 15.0,
        block_light: 0.0,
    }; 4];
    let mut light_rgb = [[1.0f32; 3]; 4];
    let mut vertex_rgb = [[1.0f32; 3]; 4];

    for (i, (cx, cy, cz)) in corner_bits.into_iter().enumerate() {
        let sx = if cx == 1 { 1 } else { -1 };
        let sy = if cy == 1 { 1 } else { -1 };
        let sz = if cz == 1 { 1 } else { -1 };

        let (s1_pos, s2_pos, c_pos) = match face {
            Face::Up | Face::Down => (
                (px + sx, py, pz),
                (px, py, pz + sz),
                (px + sx, py, pz + sz),
            ),
            Face::North | Face::South => (
                (px + sx, py, pz),
                (px, py + sy, pz),
                (px + sx, py + sy, pz),
            ),
            Face::West | Face::East => (
                (px, py + sy, pz),
                (px, py, pz + sz),
                (px, py + sy, pz + sz),
            ),
        };

        let side1_opaque = is_ao_occluder(world.get_block_state(s1_pos.0, s1_pos.1, s1_pos.2));
        let side2_opaque = is_ao_occluder(world.get_block_state(s2_pos.0, s2_pos.1, s2_pos.2));
        let ao1 = if side1_opaque { AO_OCCLUDED } else { AO_OPEN };
        let ao2 = if side2_opaque { AO_OCCLUDED } else { AO_OPEN };

        let side1_raw = sample_block_and_sky(world, s1_pos.0, s1_pos.1, s1_pos.2);
        let side2_raw = sample_block_and_sky(world, s2_pos.0, s2_pos.1, s2_pos.2);

        // Exact `BlockModelRenderer.java:324-337`:
        // Diagonal light occlusion tests `!block.isTranslucent()` (`material.blocksLight()`).
        // For inner faces (`!use_outer`), tests `side.offset(face)` (`var3 + side + face`);
        // for outer faces (`use_outer`), tests the tangent side positions so 1-block-tall walls
        // occlude corners cleanly without light leakage.
        let diag_blocked = if use_outer {
            !is_block_translucent(world.get_block_state(s1_pos.0, s1_pos.1, s1_pos.2))
                && !is_block_translucent(world.get_block_state(s2_pos.0, s2_pos.1, s2_pos.2))
        } else {
            let s1_plane_blocks = !is_block_translucent(world.get_block_state(
                s1_pos.0 + nx,
                s1_pos.1 + ny,
                s1_pos.2 + nz,
            ));
            let s2_plane_blocks = !is_block_translucent(world.get_block_state(
                s2_pos.0 + nx,
                s2_pos.1 + ny,
                s2_pos.2 + nz,
            ));
            s1_plane_blocks && s2_plane_blocks
        };

        let (ao, corner_raw) = if diag_blocked {
            // Exact vanilla 1.8.9 BlockModelRenderer.AmbientOcclusionFace rule (`var25 = var17; var29 = var13`):
            // two occluding sides block diagonal light leakage, substituting side1's AO and light
            // for the diagonal before the 4-way average.
            ((face_ao + ao1 + ao2 + ao1) * 0.25, side1_raw)
        } else {
            let corner_opaque = is_ao_occluder(world.get_block_state(c_pos.0, c_pos.1, c_pos.2));
            let aoc = if corner_opaque { AO_OCCLUDED } else { AO_OPEN };
            let ao_avg = (face_ao + ao1 + ao2 + aoc) * 0.25;
            let c_raw = sample_block_and_sky(world, c_pos.0, c_pos.1, c_pos.2);
            (ao_avg, c_raw)
        };

        let (bl_f, sl_f) = (face_light.0 as f32, face_light.1 as f32);
        let (bl_1, sl_1) = substitute_zero_light(side1_raw, face_light);
        let (bl_2, sl_2) = substitute_zero_light(side2_raw, face_light);
        let (bl_c, sl_c) = substitute_zero_light(corner_raw, face_light);

        let avg_block = (bl_f + bl_1 + bl_2 + bl_c) * 0.25;
        let avg_sky = (sl_f + sl_1 + sl_2 + sl_c) * 0.25;

        let lm = lightmap.sample(avg_sky, avg_block);
        let factor = ao * shade;

        corners[i] = CornerLight {
            ao,
            sky_light: avg_sky,
            block_light: avg_block,
        };
        light_rgb[i] = lm;
        vertex_rgb[i] = [lm[0] * factor, lm[1] * factor, lm[2] * factor];
    }

    // Exact vanilla 1.8.9 `BlockModelRenderer.java:415-427`: pick diagonal by AO sum, falling back
    // to total corner brightness when opposite diagonal AO sums are equal.
    let ao_02 = corners[0].ao + corners[2].ao;
    let ao_13 = corners[1].ao + corners[3].ao;
    let flip_quad = if (ao_02 - ao_13).abs() > 1e-5 {
        ao_02 > ao_13
    } else {
        let lum = |rgb: [f32; 3]| rgb[0] + rgb[1] + rgb[2];
        lum(vertex_rgb[0]) + lum(vertex_rgb[2]) > lum(vertex_rgb[1]) + lum(vertex_rgb[3])
    };

    FaceSmoothLighting {
        corners,
        vertex_rgb,
        light_rgb,
        face_shade: shade,
        flip_quad,
    }
}

/// Unpack a 24-bit `0xRRGGBB` color into normalized linear-ish `[r, g, b]` floats in `0.0..=1.0`.
#[cfg(test)]
#[inline]
const fn rgb_from_hex(hex: u32) -> [f32; 3] {
    [
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
    ]
}

/// Vanilla 1.8.9 biome grass / foliage / water tint color (`0xRRGGBB`) for numeric biome ID `0..=255`.
///
/// Covers all vanilla 1.8.9 biomes (`BiomeGenBase` IDs `0..=39` and mutated variants `129..=167`).
/// Note: in 1.8.9, water textures are already blue so `BiomeGenBase.waterColorMultiplier` is
/// `0xFFFFFF` for all biomes except Swampland (`6`, `134`) which multiplies by `0xE0FFAE`.
#[cfg(test)]
#[inline]
const fn biome_tint_hex(biome_id: u8, tint: TintKind) -> u32 {
    use valkyria_world::biomes::BiomeInfo;
    match tint {
        TintKind::None => 0xFF_FF_FF,
        TintKind::Water => BiomeInfo::water_tint_hex_for(biome_id),
        TintKind::Grass => BiomeInfo::grass_tint_hex_for(biome_id),
        TintKind::Foliage => BiomeInfo::foliage_tint_hex_for(biome_id),
    }
}

/// Single-biome normalized RGB color for `(biome_id, tint)`.
#[cfg(test)]
#[inline]
const fn biome_color_rgb(biome_id: u8, tint: TintKind) -> [f32; 3] {
    rgb_from_hex(biome_tint_hex(biome_id, tint))
}

/// Read the biome ID at world column `(wx, wz)`, defaulting to Plains (`1`) if unloaded.
#[inline]
pub fn get_world_biome(world: &ClientWorld, wx: i32, wz: i32) -> u8 {
    let cp = ChunkPos::new(wx >> 4, wz >> 4);
    match world.chunks.get(&cp) {
        Some(col) => {
            let lx = (wx & 15) as usize;
            let lz = (wz & 15) as usize;
            col.biomes[(lz << 4) | lx]
        }
        None => DEFAULT_BIOME_ID,
    }
}

/// Exact Minecraft 1.8.9 `BiomeColorHelper` 3x3 neighborhood biome tint blending.
///
/// Averages the biome tint RGB across the 9 columns `(wx + dx, wz + dz)` for `dx, dz in -1..=1`,
/// seamlessly handling chunk boundaries (`ChunkColumn::biomes[z << 4 | x]`).
/// Returns `[1.0, 1.0, 1.0]` immediately for [`TintKind::None`].
#[cfg(test)]
#[inline]
fn compute_biome_tint(world: &ClientWorld, wx: i32, wz: i32, tint: TintKind) -> [f32; 3] {
    compute_biome_tint_with(world, wx, wz, tint)
}

/// Generic O(1)-friendly version of [`compute_biome_tint`] backed by any [`SmoothLightSource`].
#[cfg(test)]
fn compute_biome_tint_with<S: SmoothLightSource>(
    src: &S,
    wx: i32,
    wz: i32,
    tint: TintKind,
) -> [f32; 3] {
    if matches!(tint, TintKind::None) {
        return [1.0, 1.0, 1.0];
    }

    let mut r_sum: u32 = 0;
    let mut g_sum: u32 = 0;
    let mut b_sum: u32 = 0;

    for dz in -1i32..=1 {
        for dx in -1i32..=1 {
            let biome_id = src.get_biome_id(wx + dx, wz + dz);
            let hex = biome_tint_hex(biome_id, tint);
            r_sum += (hex >> 16) & 0xFF;
            g_sum += (hex >> 8) & 0xFF;
            b_sum += hex & 0xFF;
        }
    }

    // Match vanilla integer channel average `(sum / 9) / 255.0` or exact float average `sum / (9 * 255)`.
    let inv = 1.0 / (9.0 * 255.0);
    [r_sum as f32 * inv, g_sum as f32 * inv, b_sum as f32 * inv]
}

#[cfg(test)]
mod tests {
    use super::*;
    use valkyria_world::{ChunkColumn, blocks};

    fn set_voxel_light(world: &mut ClientWorld, wx: i32, wy: i32, wz: i32, block: u8, sky: u8) {
        let cp = ChunkPos::new(wx >> 4, wz >> 4);
        let col = world
            .chunks
            .entry(cp)
            .or_insert_with(|| ChunkColumn::new(cp));
        let sec_idx = (wy >> 4) as usize;
        let sec = col.sections[sec_idx].get_or_insert_with(valkyria_world::ChunkSection::new_empty);
        let lx = (wx & 15) as usize;
        let ly = (wy & 15) as usize;
        let lz = (wz & 15) as usize;
        sec.set_block_light(lx, ly, lz, block);
        sec.set_sky_light(lx, ly, lz, sky);
    }

    #[test]
    fn open_face_has_full_ao_and_no_flip() {
        let mut world = ClientWorld::new();
        world.set_block(4, 64, 4, blocks::STONE);
        let lm = LightmapTable::default();

        let res = compute_face_smooth_lighting(&world, 4, 64, 4, Face::Up, &lm);
        for c in res.corners {
            assert!((c.ao - 1.0).abs() < 1e-6, "expected ao=1.0, got {}", c.ao);
            assert!((c.sky_light - 15.0).abs() < 1e-6);
            assert!((c.block_light - 0.0).abs() < 1e-6);
        }
        assert!((res.face_shade - 1.0).abs() < 1e-6);
        assert!(!res.flip_quad);
        for rgb in res.vertex_rgb {
            assert!(rgb[0] > 0.95 && (rgb[0] - rgb[1]).abs() < 1e-5 && (rgb[1] - rgb[2]).abs() < 1e-5);
        }
    }

    #[test]
    fn vanilla_corner_occlusion_rule_blocks_diagonal_when_both_sides_opaque() {
        let mut world = ClientWorld::new();
        // Floor stone block at (4, 64, 4), testing its UP face (face neighbor y = 65).
        world.set_block(4, 64, 4, blocks::STONE);
        // Corner 0 of Face::Up is (cx=0, cy=1, cz=1) -> sx=-1, sz=+1.
        // side1 = (3, 65, 4), side2 = (4, 65, 5), corner = (3, 65, 5) [LEFT AS AIR!].
        world.set_block(3, 65, 4, blocks::STONE);
        world.set_block(4, 65, 5, blocks::STONE);

        let lm = LightmapTable::default();
        let res = compute_face_smooth_lighting(&world, 4, 64, 4, Face::Up, &lm);

        // Corner 0: both sides opaque -> exact vanilla 1.8.9 corner-occlusion rule averages
        // (1.0 + 0.2 + 0.2 + 0.2) * 0.25 = 0.4 even though diagonal corner is air!
        assert!(
            (res.corners[0].ao - 0.4).abs() < 1e-6,
            "expected corner 0 ao=0.4, got {}",
            res.corners[0].ao
        );
        // Corner 1 (sx=+1, sz=+1): side2=(4,65,5) is opaque, side1 & corner are air -> 1 occluder -> 0.8.
        assert!(
            (res.corners[1].ao - 0.8).abs() < 1e-6,
            "expected corner 1 ao=0.8, got {}",
            res.corners[1].ao
        );
        // Corner 2 (sx=+1, sz=-1): completely open -> 1.0.
        assert!(
            (res.corners[2].ao - 1.0).abs() < 1e-6,
            "expected corner 2 ao=1.0, got {}",
            res.corners[2].ao
        );
        // Corner 3 (sx=-1, sz=-1): side1=(3,65,4) is opaque -> 1 occluder -> 0.8.
        assert!(
            (res.corners[3].ao - 0.8).abs() < 1e-6,
            "expected corner 3 ao=0.8, got {}",
            res.corners[3].ao
        );

        // ao[0]+ao[2] = 1.4 < ao[1]+ao[3] = 1.6 -> flip_quad must be false (connect diagonal 1-3).
        assert!(!res.flip_quad);
        assert_eq!(quad_indices(0, res.flip_quad), [0, 1, 3, 1, 2, 3]);
    }

    #[test]
    fn ao_anisotropy_diagonal_flip_triggers_for_opposite_dark_corner() {
        let mut world = ClientWorld::new();
        world.set_block(4, 64, 4, blocks::STONE);
        // Occlude Corner 1 (sx=+1, sz=+1): side1=(5,65,4), side2=(4,65,5).
        world.set_block(5, 65, 4, blocks::STONE);
        world.set_block(4, 65, 5, blocks::STONE);

        let lm = LightmapTable::default();
        let res = compute_face_smooth_lighting(&world, 4, 64, 4, Face::Up, &lm);

        assert!((res.corners[1].ao - 0.4).abs() < 1e-6);
        assert!((res.corners[3].ao - 1.0).abs() < 1e-6);
        // ao[0]+ao[2] = 0.8 + 0.8 = 1.6 > ao[1]+ao[3] = 0.4 + 1.0 = 1.4 -> flip_quad = true!
        assert!(res.flip_quad);
        assert_eq!(quad_indices(10, res.flip_quad), [10, 11, 12, 10, 12, 13]);
    }

    #[test]
    fn single_side_plus_corner_gives_0_6_ao_across_all_six_faces() {
        let lm = LightmapTable::default();
        for face in Face::ALL {
            let mut world = ClientWorld::new();
            world.set_block(8, 64, 8, blocks::STONE);

            let [nx, ny, nz] = face.normal();
            let px = 8 + nx;
            let py = 64 + ny;
            let pz = 8 + nz;
            let (cx, cy, cz) = face_corner_bits(face)[0];
            let sx = if cx == 1 { 1 } else { -1 };
            let sy = if cy == 1 { 1 } else { -1 };
            let sz = if cz == 1 { 1 } else { -1 };

            let (s1, c) = match face {
                Face::Up | Face::Down => ((px + sx, py, pz), (px + sx, py, pz + sz)),
                Face::North | Face::South => ((px + sx, py, pz), (px + sx, py + sy, pz)),
                Face::West | Face::East => ((px, py + sy, pz), (px, py + sy, pz + sz)),
            };
            world.set_block(s1.0, s1.1, s1.2, blocks::STONE);
            world.set_block(c.0, c.1, c.2, blocks::STONE);

            let res = compute_face_smooth_lighting(&world, 8, 64, 8, face, &lm);
            assert!(
                (res.corners[0].ao - 0.6).abs() < 1e-6,
                "face {:?} expected corner 0 ao=0.6, got {}",
                face,
                res.corners[0].ao
            );
            assert!((res.face_shade - face_shade(face)).abs() < 1e-6);
        }
    }

    #[test]
    fn smooth_light_interpolates_torch_gradient_across_corners() {
        let mut world = ClientWorld::new();
        world.set_block(8, 64, 8, blocks::STONE);
        // Dark cave (sky=0 everywhere around y=65), torchlight gradient along +X and +Z.
        for dz in -1..=1 {
            for dx in -1..=1 {
                set_voxel_light(&mut world, 8 + dx, 65, 8 + dz, 0, 0);
            }
        }
        set_voxel_light(&mut world, 8, 65, 8, 6, 0); // face neighbor
        set_voxel_light(&mut world, 9, 65, 8, 10, 0); // +X
        set_voxel_light(&mut world, 8, 65, 9, 10, 0); // +Z
        set_voxel_light(&mut world, 9, 65, 9, 14, 0); // +X, +Z (brightest corner = corner 1!)

        let lm = LightmapTable::with_daylight(1.0);
        let res = compute_face_smooth_lighting(&world, 8, 64, 8, Face::Up, &lm);

        // Corner 1 is (cx=1, cy=1, cz=1) -> averages (6, 10, 10, 14) = 10.0.
        assert!((res.corners[1].block_light - 10.0).abs() < 1e-5);
        // Corner 3 is (cx=0, cy=1, cz=0) -> neighbors (7,65,8),(8,65,7),(7,65,7) are (0,0) -> substituted to 6 -> avg 6.0.
        assert!((res.corners[3].block_light - 6.0).abs() < 1e-5);
        assert!(res.vertex_rgb[1][0] > res.vertex_rgb[3][0]);
        // Warm torchlight: red > green > blue!
        assert!(res.vertex_rgb[1][0] > res.vertex_rgb[1][1]);
        assert!(res.vertex_rgb[1][1] > res.vertex_rgb[1][2]);
    }

    #[test]
    fn lightmap_table_daylight_gamma_and_warm_torchlight() {
        let noon = LightmapTable::new(1.0, 0.5);
        let midnight = LightmapTable::new(0.2, 0.5);
        let moody = LightmapTable::new(1.0, 0.0);
        let bright = LightmapTable::new(1.0, 1.0);

        // Daylight reduces pure skylight brightness from noon to midnight.
        let sky_noon = noon.get(15, 0);
        let sky_night = midnight.get(15, 0);
        assert!(sky_noon[0] > sky_night[0] * 2.0);
        // Midnight skylight has cool moonlight blue > red.
        assert!(sky_night[2] > sky_night[0]);
        // Noon skylight is neutral white (r == g == b).
        assert!((sky_noon[0] - sky_noon[1]).abs() < 1e-6);
        assert!((sky_noon[1] - sky_noon[2]).abs() < 1e-6);

        // Higher gamma raises mid-tone brightness.
        assert!(bright.get(7, 0)[0] > moody.get(7, 0)[0]);

        // Block light is monotonic across 1..=15, warm (r > g > b) for 1..=13, and saturates at 14..=15.
        let mut prev_r = noon.get(0, 0)[0];
        for bl in 1..=15u8 {
            let rgb = noon.get(0, bl);
            assert!(rgb[0] >= prev_r - 1e-6, "non-monotonic at block={bl}");
            if bl <= 13 {
                assert!(rgb[0] > rgb[1] && rgb[1] > rgb[2], "expected warm tint at block={bl}: {rgb:?}");
            } else {
                assert!(rgb[0] >= 0.98 && rgb[1] >= 0.98 && rgb[2] >= 0.98, "expected saturated light at block={bl}: {rgb:?}");
            }
            prev_r = rgb[0];
        }

        // Bilinear sample halfway between sky 4 and 6 should lie strictly between them.
        let mid = noon.sample(5.5, 0.0);
        assert!(mid[0] > noon.get(5, 0)[0] && mid[0] < noon.get(6, 0)[0]);
    }

    #[test]
    fn biome_tint_3x3_blending_across_chunk_boundary() {
        let mut world = ClientWorld::new();
        // Chunk (0, 0) = Plains (biome 1), Chunk (1, 0) = Desert (biome 2).
        let mut c0 = ChunkColumn::new(ChunkPos::new(0, 0));
        c0.biomes.fill(1);
        let mut c1 = ChunkColumn::new(ChunkPos::new(1, 0));
        c1.biomes.fill(2);
        world.chunks.insert(ChunkPos::new(0, 0), c0);
        world.chunks.insert(ChunkPos::new(1, 0), c1);

        let plains_grass = biome_color_rgb(1, TintKind::Grass);
        let desert_grass = biome_color_rgb(2, TintKind::Grass);

        // Deep inside chunk (0, 0): pure Plains.
        let inner_plains = compute_biome_tint(&world, 5, 5, TintKind::Grass);
        for ch in 0..3 {
            assert!((inner_plains[ch] - plains_grass[ch]).abs() < 1e-5);
        }

        // On the east edge x=15: 6 columns are Plains, 3 columns (x=16) are Desert -> 6/9 Plains + 3/9 Desert!
        let border = compute_biome_tint(&world, 15, 5, TintKind::Grass);
        for ch in 0..3 {
            let expected = (6.0 * plains_grass[ch] + 3.0 * desert_grass[ch]) / 9.0;
            assert!(
                (border[ch] - expected).abs() < 1e-5,
                "channel {ch}: got {}, expected {}",
                border[ch],
                expected
            );
        }

        // Swamp water tint blends across boundary with Plains water tint.
        world.chunks.get_mut(&ChunkPos::new(1, 0)).unwrap().biomes.fill(6); // Swampland
        let swamp_border_water = compute_biome_tint(&world, 15, 5, TintKind::Water);
        let plains_water = biome_color_rgb(1, TintKind::Water);
        let swamp_water = biome_color_rgb(6, TintKind::Water);
        for ch in 0..3 {
            let expected = (6.0 * plains_water[ch] + 3.0 * swamp_water[ch]) / 9.0;
            assert!((swamp_border_water[ch] - expected).abs() < 1e-5);
        }

        // TintKind::None always returns pure white.
        assert_eq!(compute_biome_tint(&world, 15, 5, TintKind::None), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn negative_coordinates_cross_chunk_boundaries_and_emissive_occluder_contributes_light() {
        let mut world = ClientWorld::new();
        // Chunk (-1, -1) = Jungle (21), Chunk (0, 0) = Plains (1), (-1, 0) & (0, -1) = Plains (1).
        let mut cm1 = ChunkColumn::new(ChunkPos::new(-1, -1));
        cm1.biomes.fill(21);
        world.chunks.insert(ChunkPos::new(-1, -1), cm1);

        // At (-1, -1): 4 columns in chunk (-1,-1) [x in -2..=-1, z in -2..=-1] are Jungle,
        // 5 columns in chunks (0,-1), (-1,0), (0,0) default to Plains.
        let jungle_g = biome_color_rgb(21, TintKind::Grass);
        let plains_g = biome_color_rgb(1, TintKind::Grass);
        let blended = compute_biome_tint(&world, -1, -1, TintKind::Grass);
        for ch in 0..3 {
            let expected = (4.0 * jungle_g[ch] + 5.0 * plains_g[ch]) / 9.0;
            assert!((blended[ch] - expected).abs() < 1e-5);
        }

        // Glowstone at (0, 65, -1) is NOT an AO occluder (getAmbientOcclusionLightValue == 1.0F)
        // AND still emits block light 15!
        world.set_block(-1, 64, -1, blocks::STONE);
        for dz in -2..=0 {
            for dx in -2..=0 {
                set_voxel_light(&mut world, dx, 65, dz, 0, 0);
            }
        }
        world.set_block(0, 65, -1, blocks::GLOWSTONE);

        let lm = LightmapTable::new(0.0, 2.0); // verifies clamping to daylight=0.2, gamma=1.0
        assert!((lm.daylight - MIN_DAYLIGHT).abs() < 1e-6);
        assert!((lm.gamma - 1.0).abs() < 1e-6);

        let res = compute_face_smooth_lighting(&world, -1, 64, -1, Face::Up, &lm);
        // Exact vanilla Block.getAmbientOcclusionLightValue(): Glowstone (89) has `isBlockNormalCube() == true`
        // (ao = 0.2F, so 1 side occluder gives (1.0 + 1.0 + 1.0 + 0.2) / 4 = 0.8) AND emits block light 15!
        assert!((res.corners[1].ao - 0.8).abs() < 1e-6);
        assert!(
            res.corners[1].block_light > 3.5,
            "emissive glowstone neighbor should contribute block light, got {}",
            res.corners[1].block_light
        );

        // Sea Lantern (169) is also `isBlockNormalCube() == true` (ao = 0.8) and emits block light 15.
        world.set_block(0, 65, -1, 169 << 4);
        let res_sl = compute_face_smooth_lighting(&world, -1, 64, -1, Face::Up, &lm);
        assert!((res_sl.corners[1].ao - 0.8).abs() < 1e-6);
        assert!(res_sl.corners[1].block_light > 3.5);
    }

    #[test]
    fn uses_neighbor_brightness_prevents_pitch_black_slabs_stairs_and_farmland() {
        // Verify exact vanilla block ID coverage.
        for id in [44u16, 126, 182, 53, 67, 108, 109, 114, 128, 134, 135, 136, 156, 163, 164, 180, 60] {
            assert!(uses_neighbor_brightness(id), "expected id {id} to use neighbor brightness");
        }
        assert!(!uses_neighbor_brightness(0));
        assert!(!uses_neighbor_brightness(1));
        assert!(!uses_neighbor_brightness(89));

        // Simulate vanilla 1.8.9 server lighting: bottom slab, stair, and farmland have (0, 0)
        // light inside their own voxel (lightOpacity = 255), while air above has sky_light = 15.
        let mut world = ClientWorld::new();
        let lm = LightmapTable::default();

        for (idx, state) in [(44u16 << 4), (53u16 << 4), (60u16 << 4)].into_iter().enumerate() {
            let x = (idx as i32) * 4 + 4;
            world.set_block(x, 64, 4, state);
            set_voxel_light(&mut world, x, 64, 4, 0, 0); // server sends 0/0 inside slab/stair/farmland
            set_voxel_light(&mut world, x, 65, 4, 0, 15); // open sky directly above

            // Non-boundary top face passes (x, 63, 4) with Face::Up so (px, py, pz) = (x, 64, 4).
            let res = compute_face_smooth_lighting(&world, x, 63, 4, Face::Up, &lm);
            for c in res.corners {
                assert!(
                    c.sky_light >= 14.9,
                    "non-boundary top of block state {state:#x} must not be pitch black, got sky_light={}",
                    c.sky_light
                );
            }
            assert!(res.vertex_rgb[0][0] > 0.9);
        }

        // Top slab underside facing down into a torch-lit room (sky=0, block=12 below, 0/0 everywhere else).
        world.set_block(20, 64, 4, (44 << 4) | 8);
        for dy in -1..=1 {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    set_voxel_light(&mut world, 20 + dx, 64 + dy, 4 + dz, 0, 0);
                }
            }
        }
        set_voxel_light(&mut world, 20, 63, 4, 12, 0);
        let down_res = compute_face_smooth_lighting(&world, 20, 65, 4, Face::Down, &lm);
        assert!(
            down_res.corners[0].block_light >= 11.9,
            "top-slab underside should sample outer voxel below, got {}",
            down_res.corners[0].block_light
        );

        // Exact vanilla 1.8.9 `BlockModelRenderer.AmbientOcclusionFace.getAoBrightness` bit math:
        // sky=15 -> 15<<20 = 0xF00000, block=12 -> 12<<4 = 0xC0; zeros substitute center!
        let center = (15 << 20) | (4 << 4);
        let side1 = (15 << 20) | (12 << 4);
        assert_eq!(
            get_ao_brightness_packed(0, side1, 0, center),
            ((center + side1 + center + center) >> 2) & 0x00FF_00FF
        );
    }

    #[test]
    fn mob_spawner_and_end_portal_frame_cast_ao_while_glass_and_barrier_do_not() {
        // Exact vanilla 1.8.9 `Block.getAmbientOcclusionLightValue()` (`Block.java:233-235, 726-728`):
        // `isBlockNormalCube() = blockMaterial.blocksMovement() && isFullCube()`.
        // `BlockMobSpawner` (52) and `BlockEndPortalFrame` (120) use `Material.rock` and inherit
        // `isFullCube() == true` -> cast AO (`0.2F`). Glass (20, 95) overrides `isFullCube() == false`,
        // and Barrier (166) overrides `getAmbientOcclusionLightValue() == 1.0F` -> no AO.
        assert!(is_ao_occluder(52 << 4));
        assert!(is_ao_occluder(120 << 4));
        assert!(is_ao_occluder((120 << 4) | 4));
        assert!(is_ao_occluder(1 << 4)); // Stone casts AO
        assert!(is_ao_occluder(89 << 4)); // Glowstone casts AO
        assert!(!is_ao_occluder(20 << 4)); // Glass does not cast AO
        assert!(!is_ao_occluder(95 << 4)); // Stained glass does not cast AO
        assert!(!is_ao_occluder(166 << 4)); // Barrier does not cast AO

        // Exact vanilla 1.8.9 `Block.isTranslucent()` (`!material.blocksLight()` + Barrier):
        assert!(is_block_translucent(0)); // Air (MaterialTransparent)
        assert!(is_block_translucent(50 << 4)); // Torch (Material.circuits)
        assert!(is_block_translucent(65 << 4)); // Ladder (Material.circuits)
        assert!(is_block_translucent(144 << 4)); // Skull (Material.circuits)
        assert!(is_block_translucent(166 << 4)); // Barrier (explicit translucent=true)
        assert!(!is_block_translucent(9 << 4)); // Water (MaterialLiquid inherits blocksLight=true!)
        assert!(!is_block_translucent(11 << 4)); // Lava (MaterialLiquid inherits blocksLight=true!)
        assert!(!is_block_translucent(70 << 4)); // Stone pressure plate (Material.rock)
        assert!(!is_block_translucent(151 << 4)); // Daylight detector (Material.wood)
        assert!(!is_block_translucent(1 << 4)); // Stone
        assert!(!is_block_translucent(44 << 4)); // Stone slab
        assert!(!is_block_translucent(53 << 4)); // Oak stairs
        assert!(!is_block_translucent(20 << 4)); // Glass (Material.glass.blocksLight() == true!)

        // Exact vanilla `ChunkCache.getLightForExt` (`ChunkCache.java:92-107`):
        // upside-down stair lit ONLY from below (`EnumFacing.DOWN`) must receive full light, not 0!
        let mut world = ClientWorld::new();
        world.set_block(8, 65, 8, (53 << 4) | 4); // upside-down oak stair
        set_voxel_light(&mut world, 8, 65, 8, 0, 0);
        set_voxel_light(&mut world, 8, 66, 8, 0, 0);
        set_voxel_light(&mut world, 9, 65, 8, 0, 0);
        set_voxel_light(&mut world, 7, 65, 8, 0, 0);
        set_voxel_light(&mut world, 8, 65, 9, 0, 0);
        set_voxel_light(&mut world, 8, 65, 7, 0, 0);
        set_voxel_light(&mut world, 8, 64, 8, 14, 0); // torch directly below
        assert_eq!(sample_block_and_sky(&world, 8, 65, 8), (14, 0));
    }

    #[test]
    fn inner_face_slab_ao_checks_offset_plane_for_diagonal_and_preserves_smooth_light_gradient() {
        let mut world = ClientWorld::new();
        let lm = LightmapTable::default();

        // 1. Diagonal translucency plane check (`BlockModelRenderer.java:324-327`):
        // Bottom slab at (4, 64, 4) with opaque stone walls at (5, 64, 4) and (4, 64, 5),
        // diagonal at (5, 64, 5) open Air, and y=65 completely open Air above all of them!
        // Because `side.offset(Up)` = (5, 65, 4) and (4, 65, 5) are translucent Air, diagonal (5, 64, 5)
        // is NOT blocked -> AO at (+X, +Z) corner = (1.0 + 0.2 + 0.2 + 1.0) * 0.25 = 0.6!
        world.set_block(4, 64, 4, 44 << 4);
        world.set_block(5, 64, 4, blocks::STONE);
        world.set_block(4, 64, 5, blocks::STONE);
        let open_above = compute_face_smooth_lighting_ex(&world, 4, 64, 4, Face::Up, false, &lm);
        // Corner 1 of Face::Up is (cx=1, cy=1, cz=1) -> (+X, +Z).
        assert!(
            (open_above.corners[1].ao - 0.6).abs() < 1e-5,
            "inner slab corner with air at side.offset(Up) must NOT block open diagonal: got {}",
            open_above.corners[1].ao
        );

        // Now place stone walls at BOTH `side.offset(Up)` positions (5, 65, 4) and (4, 65, 5):
        // diagonal IS blocked -> substitutes side1's AO (0.2), yielding (1.0 + 0.2 + 0.2 + 0.2) * 0.25 = 0.4!
        world.set_block(5, 65, 4, blocks::STONE);
        world.set_block(4, 65, 5, blocks::STONE);
        let blocked_above = compute_face_smooth_lighting_ex(&world, 4, 64, 4, Face::Up, false, &lm);
        assert!(
            (blocked_above.corners[1].ao - 0.4).abs() < 1e-5,
            "inner slab corner with stone at both side.offset(Up) must block diagonal to 0.4: got {}",
            blocked_above.corners[1].ao
        );

        // 2. Center light `var63` (`BlockModelRenderer.java:372-375`) + smooth light gradient:
        // Cave slab at (12, 64, 4) with self light (0, 0), air above (12, 65, 4) at block_light=10,
        // bright torch-lit air (14) on +X side (13, 64, 4), dimmer air (4) on -X side (11, 64, 4).
        let mut cave = ClientWorld::new();
        for dy in -1..=1 {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    set_voxel_light(&mut cave, 12 + dx, 64 + dy, 4 + dz, 4, 0);
                }
            }
        }
        cave.set_block(12, 64, 4, 44 << 4);
        set_voxel_light(&mut cave, 12, 64, 4, 0, 0);
        set_voxel_light(&mut cave, 12, 65, 4, 10, 0);
        set_voxel_light(&mut cave, 13, 64, 4, 14, 0);
        set_voxel_light(&mut cave, 13, 64, 5, 14, 0);
        set_voxel_light(&mut cave, 13, 64, 3, 14, 0);

        let grad = compute_face_smooth_lighting_ex(&cave, 12, 64, 4, Face::Up, false, &lm);
        // +X corners (1, 2) must be strictly brighter than -X corners (0, 3), AND -X corners
        // stay smoothly below 10.0 (not flattened upward to outer neighbor 10.0!).
        assert!(
            grad.corners[1].block_light > grad.corners[0].block_light + 2.0,
            "inner slab must preserve smooth block-light gradient: +X={}, -X={}",
            grad.corners[1].block_light,
            grad.corners[0].block_light
        );
        assert!(
            grad.corners[0].block_light < 9.5 && grad.corners[0].block_light > 4.0,
            "-X corner must average center (10) with dim neighbors (4) instead of flattening: {}",
            grad.corners[0].block_light
        );
    }
}
