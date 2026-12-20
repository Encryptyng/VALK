//! 1-to-1 Minecraft 1.8.9 `RenderItem` GUI 3D Block Icon Atlas Generator.
//!
//! Ported directly from vanilla 1.8.9:
//! - `net.minecraft.client.renderer.entity.RenderItem` (`setupGuiTransform`, `renderItem`, `renderModel`)
//! - `net.minecraft.client.renderer.RenderHelper` (`enableGUIStandardItemLighting`, `enableStandardItemLighting`)
//! - `net.minecraft.client.renderer.block.model.ItemCameraTransforms` (`applyTransform`)
//! - `net.minecraft.client.renderer.block.model.FaceBakery` (`makeBakedQuad` via [`crate::models::bake_model`])
//!
//! Rasterizes real [`BakedQuad`] meshes with software Z-buffer, exact OpenGL `GL_CCW` backface
//! culling, `alphaFunc(GL_GREATER, 0.1)`, biome tinting (`tint_index >= 0`), and back-to-front
//! translucent blending into a single GPU-ready [`RgbaTexture`] atlas at startup.

use std::collections::HashMap;

use crate::models::{
    BakedQuad, ItemCameraTransforms, ItemTransformVec3f, ModelElement, ModelFace, ResolvedItemModel,
    ResolvedModel, TransformType, VariantModel, bake_model,
};
use crate::{BlockAtlas, RgbaTexture, VanillaAssets, VanillaMobTextures};

/// Resolution in pixels of each pre-rendered 3D isometric block icon cell (`64x64`).
pub const BLOCK_ICON_TILE_SIZE: u32 = 64;

/// Isometric 3D geometry silhouette rendered for a block icon in GUI slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockIconShape {
    /// Standard full 1×1×1 cube (`[0..1]^3`).
    Cube,
    /// Lower half-slab (`[0..16, 0..8, 0..16]`).
    Slab,
    /// Vanilla 1.8.9 L-shaped stairs (`models/block/stairs.json` + `gui.rotation [0, 180, 0]`).
    Stairs,
    /// Thin carpet / snow layer / pressure plate (normalized per block ID to exact vanilla JSON).
    ThinPlate,
    /// Enchanting table (`models/block/enchanting_table_base.json`: `[0..16, 0..12, 0..16]`).
    EnchantingTable,
    /// Cactus (`models/block/cactus.json`: 3-element inset sides).
    Cactus,
    /// Fence silhouette (`models/block/fence_inventory.json` + `gui.rotation [0, 90, 0]`).
    Fence,
    /// Cobblestone wall silhouette (`models/block/wall_inventory.json`).
    Wall,
    /// Chest (`ModelChest`: `[1..15, 0..14, 1..15]` body + `2×4×1` latch).
    Chest,
    /// 4-part vanilla anvil silhouette (`models/block/anvil.json`).
    Anvil,
    /// Beacon silhouette (`models/block/beacon.json`: glass + obsidian base + inner core).
    Beacon,
    /// Slime block (`models/block/slime.json`: translucent outer shell + inner core).
    Slime,
    /// Daylight detector (`models/block/daylight_detector.json`: `[0..16, 0..6, 0..16]`).
    DaylightDetector,
    /// Trapdoor (`models/block/trapdoor_bottom.json`: `[0..16, 0..3, 0..16]`).
    Trapdoor,
    /// Fence gate (`models/block/fence_gate_closed.json`: 8-element closed gate).
    FenceGate,
    /// 3D isometric 8×8×8 mob/player skull head (`144` / `397`, damage `0..=4`).
    Skull,
    /// End Portal Frame (`models/block/end_portal_frame_empty.json`: `[0..16, 0..13, 0..16]`).
    EndPortalFrame,
    /// Dragon Egg (`models/block/dragon_egg.json`: 8 stacked tapered boxes).
    DragonEgg,
    /// Farmland (`models/block/farmland.json`: `[0..16, 0..15, 0..16]`).
    Farmland,
    /// Carpet (`models/block/carpet.json`: `[0..16, 0..1, 0..16]`).
    Carpet,
    /// Snow layer (`models/block/snow_height2.json`: `[0..16, 0..2, 0..16]`).
    SnowLayer,
    /// Pressure plate (`models/block/pressure_plate_inventory.json`: `[1..15, 6..10, 1..15]`).
    PressurePlate,
    /// Button (`models/block/button_inventory.json`: `[5..11, 6..10, 6..10]`).
    Button,
    /// 3D upright `ModelBanner` (`176` / `177` / `425`, base dye colors `0..=15`).
    Banner,
}

/// Exact vanilla 1.8.9 `ItemDye.dyeColors[0..16]` RGB table (`ItemDye.java:20-22`),
/// indexed by dye damage (`0` = Black .. `15` = White) for banner base cloth tinting.
pub const ITEM_DYE_COLORS: [u32; 16] = [
    1_973_019,  // 0: Black (#1E1B1B)
    11_743_532, // 1: Red (#B3312C)
    3_887_386,  // 2: Green (#3B511A)
    5_320_730,  // 3: Brown (#51301A)
    2_437_522,  // 4: Blue (#253192)
    8_073_150,  // 5: Purple (#7B2FBE)
    2_651_799,  // 6: Cyan (#287697)
    11_250_603, // 7: Light Gray (#ABABAB)
    4_408_131,  // 8: Gray (#434343)
    14_188_952, // 9: Pink (#D88198)
    4_312_372,  // 10: Lime (#41CD34)
    14_602_026, // 11: Yellow (#DECF2A)
    6_719_955,  // 12: Light Blue (#6689D3)
    12_801_229, // 13: Magenta (#C354CD)
    15_435_844, // 14: Orange (#EB8844)
    15_790_320, // 15: White (#F0F0F0)
];

/// Canonical icon keys for all 16 base-color 3D `ModelBanner` icons in [`BlockIconAtlas`].
pub const BANNER_ICON_KEYS: [&str; 16] = [
    "item_banner_0",
    "item_banner_1",
    "item_banner_2",
    "item_banner_3",
    "item_banner_4",
    "item_banner_5",
    "item_banner_6",
    "item_banner_7",
    "item_banner_8",
    "item_banner_9",
    "item_banner_10",
    "item_banner_11",
    "item_banner_12",
    "item_banner_13",
    "item_banner_14",
    "item_banner_15",
];

/// Return the canonical [`BlockIconAtlas`] named key (`"item_banner_0"` .. `"item_banner_15"`)
/// for banner dye color metadata `color_meta` (`0..=15`).
#[inline]
pub fn banner_icon_key(color_meta: u16) -> &'static str {
    BANNER_ICON_KEYS[(color_meta & 15) as usize]
}

/// Convert vanilla `ItemDye.dyeColors[color_meta & 15]` into normalized linear-range `[r, g, b]` in `0.0..=1.0`.
#[inline]
pub fn banner_dye_rgb(color_meta: u16) -> [f32; 3] {
    let rgb = ITEM_DYE_COLORS[(color_meta & 15) as usize];
    [
        ((rgb >> 16) & 0xFF) as f32 / 255.0,
        ((rgb >> 8) & 0xFF) as f32 / 255.0,
        (rgb & 0xFF) as f32 / 255.0,
    ]
}

/// Complete specification for baking one `(item_id, damage)` 3D isometric block icon.
#[derive(Debug, Clone, Copy)]
pub struct BlockIconEntry<'a> {
    pub item_id: u16,
    pub damage: u16,
    pub shape: BlockIconShape,
    pub top_tex: &'a str,
    pub left_tex: &'a str,
    pub right_tex: &'a str,
    /// Optional overlay texture composited on the side faces (e.g. `"grass_side_overlay"`).
    pub side_overlay_tex: Option<&'a str>,
    pub top_tint: [f32; 3],
    pub side_tint: [f32; 3],
    pub side_overlay_tint: [f32; 3],
}

/// Packed GPU texture atlas of pre-rendered 3D isometric 1.8.9 block icons.
#[derive(Debug, Clone)]
pub struct BlockIconAtlas {
    pub texture: RgbaTexture,
    pub uvs: HashMap<(u16, u16), [f32; 4]>,
    /// Named 3D tile-entity icon UVs (e.g. `"item_banner_0"`..`"item_banner_15"`,
    /// `"skull_skeleton"`..`"skull_creeper"`, `"chest"`, `"trapped_chest"`, `"ender_chest"`).
    pub named_uvs: HashMap<String, [f32; 4]>,
}

impl BlockIconAtlas {
    /// Look up the `[u0, v0, u1, v1]` UV rectangle for a baked 3D block icon.
    #[inline]
    pub fn get(&self, item_id: u16, damage: u16) -> Option<[f32; 4]> {
        self.uvs
            .get(&(item_id, damage))
            .or_else(|| self.uvs.get(&(item_id, 0)))
            .copied()
    }

    /// Look up the `[u0, v0, u1, v1]` UV rectangle for a named 3D icon key
    /// (such as `"item_banner_0"` .. `"item_banner_15"`).
    #[inline]
    pub fn get_named(&self, key: &str) -> Option<[f32; 4]> {
        self.named_uvs.get(key).copied()
    }

    /// Returns a 1×1 transparent placeholder atlas (for headless unit tests).
    pub fn empty() -> Self {
        Self {
            texture: RgbaTexture {
                width: 1,
                height: 1,
                rgba: vec![0, 0, 0, 0],
            },
            uvs: HashMap::new(),
            named_uvs: HashMap::new(),
        }
    }
}

// ============================================================================
// 1-to-1 OpenGL Fixed-Function Matrix Stack & `RenderHelper` GUI Lighting
// ============================================================================

/// Column-major 4×4 matrix matching OpenGL `GL_MODELVIEW` right-multiplication order.
#[derive(Debug, Clone, Copy)]
struct Mat4 {
    c: [[f32; 4]; 4],
}

impl Mat4 {
    const IDENTITY: Self = Self {
        c: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    };

    #[inline]
    fn mul(self, rhs: Self) -> Self {
        let mut out = [[0.0f32; 4]; 4];
        for col in 0..4 {
            for row in 0..4 {
                out[col][row] = self.c[0][row] * rhs.c[col][0]
                    + self.c[1][row] * rhs.c[col][1]
                    + self.c[2][row] * rhs.c[col][2]
                    + self.c[3][row] * rhs.c[col][3];
            }
        }
        Self { c: out }
    }

    #[inline]
    fn translate(self, tx: f32, ty: f32, tz: f32) -> Self {
        self.mul(Self {
            c: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [tx, ty, tz, 1.0],
            ],
        })
    }

    #[inline]
    fn scale(self, sx: f32, sy: f32, sz: f32) -> Self {
        self.mul(Self {
            c: [
                [sx, 0.0, 0.0, 0.0],
                [0.0, sy, 0.0, 0.0],
                [0.0, 0.0, sz, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        })
    }

    #[inline]
    fn rotate_x(self, deg: f32) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        self.mul(Self {
            c: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, c, s, 0.0],
                [0.0, -s, c, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        })
    }

    #[inline]
    fn rotate_y(self, deg: f32) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        self.mul(Self {
            c: [
                [c, 0.0, -s, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [s, 0.0, c, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        })
    }

    #[inline]
    fn rotate_z(self, deg: f32) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        self.mul(Self {
            c: [
                [c, s, 0.0, 0.0],
                [-s, c, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        })
    }

    #[inline]
    fn transform_point(self, p: [f32; 3]) -> [f32; 3] {
        [
            self.c[0][0] * p[0] + self.c[1][0] * p[1] + self.c[2][0] * p[2] + self.c[3][0],
            self.c[0][1] * p[0] + self.c[1][1] * p[1] + self.c[2][1] * p[2] + self.c[3][1],
            self.c[0][2] * p[0] + self.c[1][2] * p[1] + self.c[2][2] * p[2] + self.c[3][2],
        ]
    }

    /// Transform a direction normal by `inverse(transpose(upper_3x3(self)))` and normalize,
    /// matching OpenGL `GL_RESCALE_NORMAL` / `GL_NORMALIZE`.
    #[inline]
    fn transform_normal(self, n: [f32; 3]) -> [f32; 3] {
        let m00 = self.c[0][0];
        let m01 = self.c[1][0];
        let m02 = self.c[2][0];
        let m10 = self.c[0][1];
        let m11 = self.c[1][1];
        let m12 = self.c[2][1];
        let m20 = self.c[0][2];
        let m21 = self.c[1][2];
        let m22 = self.c[2][2];

        // Cofactor matrix of upper 3x3 = det(M) * (M^-1)^T.
        let c00 = m11 * m22 - m12 * m21;
        let c01 = -(m10 * m22 - m12 * m20);
        let c02 = m10 * m21 - m11 * m20;
        let c10 = -(m01 * m22 - m02 * m21);
        let c11 = m00 * m22 - m02 * m20;
        let c12 = -(m00 * m21 - m01 * m20);
        let c20 = m01 * m12 - m02 * m11;
        let c21 = -(m00 * m12 - m02 * m10);
        let c22 = m00 * m11 - m01 * m10;

        let det = m00 * c00 + m01 * c01 + m02 * c02;
        if det.abs() < 1e-12 {
            return [0.0, -1.0, 0.0];
        }
        let inv_det = 1.0 / det;
        let out = [
            (c00 * n[0] + c01 * n[1] + c02 * n[2]) * inv_det,
            (c10 * n[0] + c11 * n[1] + c12 * n[2]) * inv_det,
            (c20 * n[0] + c21 * n[1] + c22 * n[2]) * inv_det,
        ];
        normalize3(out)
    }
}

#[inline]
fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-7 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Build the exact vanilla 1.8.9 `RenderItem.setupGuiTransform(0, 0, is_gui_3d)` +
/// `ItemCameraTransforms.applyTransform(TransformType.GUI)` + `RenderItem.renderItem` modelview
/// matrix mapping unit block coordinates `[0..1]^3` into 16×16 GUI slot coordinates `[0..16]^2`
/// with eye-space depth `z` (larger `z` = closer to viewer).
fn build_gui_modelview(
    display: &ItemCameraTransforms,
    is_gui_3d: bool,
    is_built_in_renderer: bool,
) -> Mat4 {
    // RenderItem.setupGuiTransform(0, 0, is_gui_3d):
    let mut m = Mat4::IDENTITY
        .translate(8.0, 8.0, 0.0)
        .scale(1.0, 1.0, -1.0)
        .scale(0.5, 0.5, 0.5);

    if is_gui_3d {
        m = m
            .scale(40.0, 40.0, 40.0)
            .rotate_x(210.0)
            .rotate_y(-135.0);
    } else {
        m = m.scale(64.0, 64.0, 64.0).rotate_x(180.0);
    }

    // ItemCameraTransforms.applyTransform(TransformType.GUI):
    let gui = display.get(TransformType::Gui);
    if !gui.is_default() {
        m = m
            .translate(gui.translation[0], gui.translation[1], gui.translation[2])
            .rotate_y(gui.rotation[1])
            .rotate_x(gui.rotation[0])
            .rotate_z(gui.rotation[2])
            .scale(gui.scale[0], gui.scale[1], gui.scale[2]);
    }

    // RenderItem.renderItem(ItemStack, IBakedModel):
    m = m.scale(0.5, 0.5, 0.5);
    if is_built_in_renderer {
        m = m.rotate_y(180.0);
    }
    m.translate(-0.5, -0.5, -0.5)
}

/// Exact vanilla 1.8.9 `RenderHelper.enableGUIStandardItemLighting()` directional diffuse
/// lighting evaluated for an eye-space unit normal `n_eye`.
///
/// Ported 1-to-1 from `RenderHelper.java`:
/// - `LIGHT0_POS = normalize(0.2, 1.0, -0.7)`
/// - `LIGHT1_POS = normalize(-0.2, 1.0, 0.7)`
/// - `M_light = rotate(-30°, Y) * rotate(165°, X)`
/// - `GL_LIGHT_MODEL_AMBIENT = 0.4`, `GL_LIGHT0/1 GL_DIFFUSE = 0.6`
#[inline]
fn gui_diffuse_lighting(n_eye: [f32; 3]) -> f32 {
    let m_light = Mat4::IDENTITY.rotate_y(-30.0).rotate_x(165.0);
    let l0 = m_light.transform_point(normalize3([0.2, 1.0, -0.7]));
    let l1 = m_light.transform_point(normalize3([-0.2, 1.0, 0.7]));
    let d0 = dot3(n_eye, l0).max(0.0);
    let d1 = dot3(n_eye, l1).max(0.0);
    (0.4 + 0.6 * d0 + 0.6 * d1).clamp(0.0, 1.0)
}

// ============================================================================
// Software Z-Buffer BakedQuad GUI Rasterizer
// ============================================================================

/// Sample a single RGBA texel from `block_atlas` tile `tex_name` at local UV `(u, v)` in `0..1`.
#[inline]
fn sample_tile_rgba(block_atlas: &BlockAtlas, tex_name: &str, u: f32, v: f32) -> [f32; 4] {
    let tile = block_atlas.get(tex_name);
    let au = (tile.u0 + u.clamp(0.0, 0.9999) * (tile.u1 - tile.u0)).clamp(0.0, 0.9999);
    let av = (tile.v0 + v.clamp(0.0, 0.9999) * (tile.v1 - tile.v0)).clamp(0.0, 0.9999);
    let px = ((au * block_atlas.width as f32).floor() as u32).min(block_atlas.width.saturating_sub(1));
    let py = ((av * block_atlas.height as f32).floor() as u32).min(block_atlas.height.saturating_sub(1));
    let idx = ((py * block_atlas.width + px) * 4) as usize;
    [
        block_atlas.rgba[idx] as f32 / 255.0,
        block_atlas.rgba[idx + 1] as f32 / 255.0,
        block_atlas.rgba[idx + 2] as f32 / 255.0,
        block_atlas.rgba[idx + 3] as f32 / 255.0,
    ]
}

/// Returns `true` if the `BlockAtlas` tile `tex_name` contains any semi-transparent texels
/// (`0.1 < alpha < 0.99`, such as `slime`, `ice`, or stained glass).
fn tile_has_translucency(block_atlas: &BlockAtlas, tex_name: &str) -> bool {
    let Some((ox, oy, tw, th)) = block_atlas.tile_rect_px(tex_name) else {
        return false;
    };
    for y in oy..(oy + th).min(block_atlas.height) {
        for x in ox..(ox + tw).min(block_atlas.width) {
            let a = block_atlas.rgba[((y * block_atlas.width + x) * 4 + 3) as usize];
            if a > 25 && a < 252 {
                return true;
            }
        }
    }
    false
}

/// Vanilla 1.8.9 `GlStateManager.alphaFunc(516 /* GL_GREATER */, 0.1F)` cutoff threshold.
const ALPHA_CUTOUT_THRESHOLD: f32 = 0.1;

struct GuiRasterBuffer {
    size: usize,
    rgba: Vec<[f32; 4]>,
    depth: Vec<f32>,
}

impl GuiRasterBuffer {
    fn new(size: usize) -> Self {
        Self {
            size,
            rgba: vec![[0.0; 4]; size * size],
            depth: vec![f32::NEG_INFINITY; size * size],
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn raster_tri_atlas(
        &mut self,
        p0: [f32; 3],
        uv0: [f32; 2],
        p1: [f32; 3],
        uv1: [f32; 2],
        p2: [f32; 3],
        uv2: [f32; 2],
        block_atlas: &BlockAtlas,
        tex_name: &str,
        tint: [f32; 3],
        shade: f32,
        flip_cull: bool,
        translucent_pass: bool,
    ) {
        // 2D screen-space signed area in Y-down coordinates:
        // GL_CCW front-facing <=> area < 0.0 (flipped when odd number of negative scales).
        let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p1[1] - p0[1]) * (p2[0] - p0[0]);
        if area.abs() < 1e-6 {
            return;
        }
        let is_front = if flip_cull { area > 0.0 } else { area < 0.0 };
        if !is_front {
            return;
        }

        let min_x = p0[0].min(p1[0]).min(p2[0]).floor().max(0.0) as usize;
        let max_x = (p0[0].max(p1[0]).max(p2[0]).ceil() as usize).min(self.size);
        let min_y = p0[1].min(p1[1]).min(p2[1]).floor().max(0.0) as usize;
        let max_y = (p0[1].max(p1[1]).max(p2[1]).ceil() as usize).min(self.size);

        let denom = (p1[1] - p2[1]) * (p0[0] - p2[0]) + (p2[0] - p1[0]) * (p0[1] - p2[1]);
        if denom.abs() < 1e-6 {
            return;
        }
        let inv_denom = 1.0 / denom;

        for py in min_y..max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..max_x {
                let fx = px as f32 + 0.5;
                let w0 =
                    ((p1[1] - p2[1]) * (fx - p2[0]) + (p2[0] - p1[0]) * (fy - p2[1])) * inv_denom;
                let w1 =
                    ((p2[1] - p0[1]) * (fx - p2[0]) + (p0[0] - p2[0]) * (fy - p2[1])) * inv_denom;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let z = w0 * p0[2] + w1 * p1[2] + w2 * p2[2];
                let idx = py * self.size + px;
                if z < self.depth[idx] - 1e-5 {
                    continue;
                }

                let u = w0 * uv0[0] + w1 * uv1[0] + w2 * uv2[0];
                let v = w0 * uv0[1] + w1 * uv1[1] + w2 * uv2[1];
                let base = sample_tile_rgba(block_atlas, tex_name, u, v);
                if base[3] <= ALPHA_CUTOUT_THRESHOLD {
                    continue;
                }

                let r = (base[0] * tint[0] * shade).clamp(0.0, 1.0);
                let g = (base[1] * tint[1] * shade).clamp(0.0, 1.0);
                let b = (base[2] * tint[2] * shade).clamp(0.0, 1.0);
                let a = base[3];

                if !translucent_pass || a >= 0.99 || self.rgba[idx][3] <= 0.01 {
                    self.rgba[idx] = [r, g, b, a];
                    if !translucent_pass {
                        self.depth[idx] = z;
                    }
                } else {
                    // GlStateManager.blendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA)
                    let dst = self.rgba[idx];
                    let out_a = a + dst[3] * (1.0 - a);
                    if out_a > 1e-4 {
                        self.rgba[idx] = [
                            (r * a + dst[0] * dst[3] * (1.0 - a)) / out_a,
                            (g * a + dst[1] * dst[3] * (1.0 - a)) / out_a,
                            (b * a + dst[2] * dst[3] * (1.0 - a)) / out_a,
                            out_a,
                        ];
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn raster_tri_rgba(
        &mut self,
        p0: [f32; 3],
        uv0: [f32; 2],
        p1: [f32; 3],
        uv1: [f32; 2],
        p2: [f32; 3],
        uv2: [f32; 2],
        tex: &RgbaTexture,
        shade: f32,
        flip_cull: bool,
    ) {
        self.raster_tri_rgba_tinted(
            p0,
            uv0,
            p1,
            uv1,
            p2,
            uv2,
            tex,
            [1.0, 1.0, 1.0],
            shade,
            flip_cull,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn raster_tri_rgba_tinted(
        &mut self,
        p0: [f32; 3],
        uv0: [f32; 2],
        p1: [f32; 3],
        uv1: [f32; 2],
        p2: [f32; 3],
        uv2: [f32; 2],
        tex: &RgbaTexture,
        tint: [f32; 3],
        shade: f32,
        flip_cull: bool,
    ) {
        let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p1[1] - p0[1]) * (p2[0] - p0[0]);
        if area.abs() < 1e-6 {
            return;
        }
        let is_front = if flip_cull { area > 0.0 } else { area < 0.0 };
        if !is_front {
            return;
        }

        let min_x = p0[0].min(p1[0]).min(p2[0]).floor().max(0.0) as usize;
        let max_x = (p0[0].max(p1[0]).max(p2[0]).ceil() as usize).min(self.size);
        let min_y = p0[1].min(p1[1]).min(p2[1]).floor().max(0.0) as usize;
        let max_y = (p0[1].max(p1[1]).max(p2[1]).ceil() as usize).min(self.size);

        let denom = (p1[1] - p2[1]) * (p0[0] - p2[0]) + (p2[0] - p1[0]) * (p0[1] - p2[1]);
        if denom.abs() < 1e-6 {
            return;
        }
        let inv_denom = 1.0 / denom;

        for py in min_y..max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..max_x {
                let fx = px as f32 + 0.5;
                let w0 =
                    ((p1[1] - p2[1]) * (fx - p2[0]) + (p2[0] - p1[0]) * (fy - p2[1])) * inv_denom;
                let w1 =
                    ((p2[1] - p0[1]) * (fx - p2[0]) + (p0[0] - p2[0]) * (fy - p2[1])) * inv_denom;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let z = w0 * p0[2] + w1 * p1[2] + w2 * p2[2];
                let idx = py * self.size + px;
                if z < self.depth[idx] - 1e-5 {
                    continue;
                }

                let u = (w0 * uv0[0] + w1 * uv1[0] + w2 * uv2[0]).clamp(0.0, 0.9999);
                let v = (w0 * uv0[1] + w1 * uv1[1] + w2 * uv2[1]).clamp(0.0, 0.9999);
                let tx = ((u * tex.width as f32).floor() as u32).min(tex.width.saturating_sub(1));
                let ty = ((v * tex.height as f32).floor() as u32).min(tex.height.saturating_sub(1));
                let tidx = ((ty * tex.width + tx) * 4) as usize;
                let a = tex.rgba[tidx + 3] as f32 / 255.0;
                if a <= ALPHA_CUTOUT_THRESHOLD {
                    continue;
                }
                let r = ((tex.rgba[tidx] as f32 / 255.0) * tint[0] * shade).clamp(0.0, 1.0);
                let g = ((tex.rgba[tidx + 1] as f32 / 255.0) * tint[1] * shade).clamp(0.0, 1.0);
                let b = ((tex.rgba[tidx + 2] as f32 / 255.0) * tint[2] * shade).clamp(0.0, 1.0);
                self.rgba[idx] = [r, g, b, a];
                self.depth[idx] = z;
            }
        }
    }

    fn into_rgba8(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.size * self.size * 4);
        for px in self.rgba {
            out.push((px[0] * 255.0).round() as u8);
            out.push((px[1] * 255.0).round() as u8);
            out.push((px[2] * 255.0).round() as u8);
            out.push((px[3] * 255.0).round() as u8);
        }
        out
    }
}

/// Rasterize a slice of [`BakedQuad`]s using exact vanilla 1.8.9 `RenderItem.renderItemIntoGUI`
/// transform, `ItemCameraTransforms.applyTransform(GUI)`, `RenderHelper.enableGUIStandardItemLighting`,
/// alpha cutout (`> 0.1`), and per-`tint_index` color lookup.
fn render_baked_quads_with_tints<F>(
    quads: &[BakedQuad],
    display: &ItemCameraTransforms,
    is_gui_3d: bool,
    block_atlas: &BlockAtlas,
    tint_for_index: F,
    size: usize,
) -> Vec<u8>
where
    F: Fn(i32) -> [f32; 3],
{
    let mv = build_gui_modelview(display, is_gui_3d, false);
    let slot_scale = size as f32 / 16.0;
    let flip_cull = display.get(TransformType::Gui).has_one_negative_scale();

    let mut buf = GuiRasterBuffer::new(size);
    let mut translucent_quads: Vec<(f32, usize)> = Vec::new();

    for (q_idx, quad) in quads.iter().enumerate() {
        let mut pts = [[0.0f32; 3]; 4];
        let mut z_sum = 0.0f32;
        for i in 0..4 {
            let p = mv.transform_point(quad.positions[i]);
            pts[i] = [p[0] * slot_scale, p[1] * slot_scale, p[2]];
            z_sum += p[2];
        }

        if tile_has_translucency(block_atlas, &quad.texture_name) {
            translucent_quads.push((z_sum * 0.25, q_idx));
            continue;
        }

        let shade = if is_gui_3d {
            gui_diffuse_lighting(mv.transform_normal(quad.normal))
        } else {
            1.0
        };
        let tint = if quad.tint_index >= 0 {
            tint_for_index(quad.tint_index)
        } else {
            [1.0, 1.0, 1.0]
        };

        buf.raster_tri_atlas(
            pts[0],
            quad.uvs[0],
            pts[1],
            quad.uvs[1],
            pts[2],
            quad.uvs[2],
            block_atlas,
            &quad.texture_name,
            tint,
            shade,
            flip_cull,
            false,
        );
        buf.raster_tri_atlas(
            pts[0],
            quad.uvs[0],
            pts[2],
            quad.uvs[2],
            pts[3],
            quad.uvs[3],
            block_atlas,
            &quad.texture_name,
            tint,
            shade,
            flip_cull,
            false,
        );
    }

    // Pass 2: sort translucent quads back-to-front (smaller depth z first) and alpha-blend.
    translucent_quads.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, q_idx) in translucent_quads {
        let quad = &quads[q_idx];
        let mut pts = [[0.0f32; 3]; 4];
        for i in 0..4 {
            let p = mv.transform_point(quad.positions[i]);
            pts[i] = [p[0] * slot_scale, p[1] * slot_scale, p[2]];
        }
        let shade = if is_gui_3d {
            gui_diffuse_lighting(mv.transform_normal(quad.normal))
        } else {
            1.0
        };
        let tint = if quad.tint_index >= 0 {
            tint_for_index(quad.tint_index)
        } else {
            [1.0, 1.0, 1.0]
        };

        buf.raster_tri_atlas(
            pts[0],
            quad.uvs[0],
            pts[1],
            quad.uvs[1],
            pts[2],
            quad.uvs[2],
            block_atlas,
            &quad.texture_name,
            tint,
            shade,
            flip_cull,
            true,
        );
        buf.raster_tri_atlas(
            pts[0],
            quad.uvs[0],
            pts[2],
            quad.uvs[2],
            pts[3],
            quad.uvs[3],
            block_atlas,
            &quad.texture_name,
            tint,
            shade,
            flip_cull,
            true,
        );
    }

    buf.into_rgba8()
}

/// Bake and rasterize a [`ResolvedItemModel`] into a `size × size` RGBA8 GUI icon.
pub fn render_resolved_item_into_gui(
    item: &ResolvedItemModel,
    block_atlas: &BlockAtlas,
    tint_rgb: [f32; 3],
    size: usize,
) -> Vec<u8> {
    let quads = bake_model(&item.model, &VariantModel::identity(&item.name));
    render_baked_quads_with_tints(
        &quads,
        &item.display,
        item.is_gui_3d,
        block_atlas,
        |_| tint_rgb,
        size,
    )
}

// ============================================================================
// Exact Vanilla 1.8.9 `RenderItem.registerItems()` Block-Item Model Map
// ============================================================================

/// Maps a vanilla 1.8.9 `(block_id, damage)` pair to its exact `assets/minecraft/models/item/<name>.json`
/// stem, ported 1-to-1 from `RenderItem.registerItems()` (`RenderItem.java`).
pub fn vanilla_item_model_name(item_id: u16, damage: u16) -> Option<&'static str> {
    const DYES: [&str; 16] = [
        "white",
        "orange",
        "magenta",
        "light_blue",
        "yellow",
        "lime",
        "pink",
        "gray",
        "silver",
        "cyan",
        "purple",
        "blue",
        "brown",
        "green",
        "red",
        "black",
    ];
    let _ = DYES;
    Some(match item_id {
        1 => match damage {
            1 => "granite",
            2 => "granite_smooth",
            3 => "diorite",
            4 => "diorite_smooth",
            5 => "andesite",
            6 => "andesite_smooth",
            _ => "stone",
        },
        2 => "grass",
        3 => match damage {
            1 => "coarse_dirt",
            2 => "podzol",
            _ => "dirt",
        },
        4 => "cobblestone",
        5 => match damage {
            1 => "spruce_planks",
            2 => "birch_planks",
            3 => "jungle_planks",
            4 => "acacia_planks",
            5 => "dark_oak_planks",
            _ => "oak_planks",
        },
        7 => "bedrock",
        12 => match damage {
            1 => "red_sand",
            _ => "sand",
        },
        13 => "gravel",
        14 => "gold_ore",
        15 => "iron_ore",
        16 => "coal_ore",
        17 => match damage & 3 {
            1 => "spruce_log",
            2 => "birch_log",
            3 => "jungle_log",
            _ => "oak_log",
        },
        18 => match damage & 3 {
            1 => "spruce_leaves",
            2 => "birch_leaves",
            3 => "jungle_leaves",
            _ => "oak_leaves",
        },
        19 => match damage {
            1 => "sponge_wet",
            _ => "sponge",
        },
        20 => "glass",
        21 => "lapis_ore",
        22 => "lapis_block",
        23 => "dispenser",
        24 => match damage {
            1 => "chiseled_sandstone",
            2 => "smooth_sandstone",
            _ => "sandstone",
        },
        25 => "noteblock",
        29 => "sticky_piston",
        33 => "piston",
        35 => match damage & 15 {
            1 => "orange_wool",
            2 => "magenta_wool",
            3 => "light_blue_wool",
            4 => "yellow_wool",
            5 => "lime_wool",
            6 => "pink_wool",
            7 => "gray_wool",
            8 => "silver_wool",
            9 => "cyan_wool",
            10 => "purple_wool",
            11 => "blue_wool",
            12 => "brown_wool",
            13 => "green_wool",
            14 => "red_wool",
            15 => "black_wool",
            _ => "white_wool",
        },
        41 => "gold_block",
        42 => "iron_block",
        44 => match damage & 7 {
            1 => "sandstone_slab",
            2 => "old_wood_slab",
            3 => "cobblestone_slab",
            4 => "brick_slab",
            5 => "stone_brick_slab",
            6 => "nether_brick_slab",
            7 => "quartz_slab",
            _ => "stone_slab",
        },
        45 => "brick_block",
        46 => "tnt",
        47 => "bookshelf",
        48 => "mossy_cobblestone",
        49 => "obsidian",
        52 => "mob_spawner",
        53 => "oak_stairs",
        54 => "chest",
        56 => "diamond_ore",
        57 => "diamond_block",
        58 => "crafting_table",
        60 => "farmland",
        61 => "furnace",
        62 => "lit_furnace",
        67 => "stone_stairs",
        70 => "stone_pressure_plate",
        72 => "wooden_pressure_plate",
        73 => "redstone_ore",
        77 => "stone_button",
        78 => "snow_layer",
        79 => "ice",
        80 => "snow",
        81 => "cactus",
        82 => "clay",
        84 => "jukebox",
        85 => "oak_fence",
        86 => "pumpkin",
        87 => "netherrack",
        88 => "soul_sand",
        89 => "glowstone",
        91 => "lit_pumpkin",
        95 => match damage & 15 {
            1 => "orange_stained_glass",
            2 => "magenta_stained_glass",
            3 => "light_blue_stained_glass",
            4 => "yellow_stained_glass",
            5 => "lime_stained_glass",
            6 => "pink_stained_glass",
            7 => "gray_stained_glass",
            8 => "silver_stained_glass",
            9 => "cyan_stained_glass",
            10 => "purple_stained_glass",
            11 => "blue_stained_glass",
            12 => "brown_stained_glass",
            13 => "green_stained_glass",
            14 => "red_stained_glass",
            15 => "black_stained_glass",
            _ => "white_stained_glass",
        },
        96 => "trapdoor",
        97 => match damage {
            1 => "cobblestone_monster_egg",
            2 => "stone_brick_monster_egg",
            3 => "mossy_brick_monster_egg",
            4 => "cracked_brick_monster_egg",
            5 => "chiseled_brick_monster_egg",
            _ => "stone_monster_egg",
        },
        98 => match damage {
            1 => "mossy_stonebrick",
            2 => "cracked_stonebrick",
            3 => "chiseled_stonebrick",
            _ => "stonebrick",
        },
        99 => "brown_mushroom_block",
        100 => "red_mushroom_block",
        103 => "melon_block",
        107 => "oak_fence_gate",
        108 => "brick_stairs",
        109 => "stone_brick_stairs",
        110 => "mycelium",
        112 => "nether_brick",
        113 => "nether_brick_fence",
        114 => "nether_brick_stairs",
        116 => "enchanting_table",
        120 => "end_portal_frame",
        121 => "end_stone",
        122 => "dragon_egg",
        123 => "redstone_lamp",
        126 => match damage & 7 {
            1 => "spruce_slab",
            2 => "birch_slab",
            3 => "jungle_slab",
            4 => "acacia_slab",
            5 => "dark_oak_slab",
            _ => "oak_slab",
        },
        128 => "sandstone_stairs",
        129 => "emerald_ore",
        130 => "ender_chest",
        133 => "emerald_block",
        134 => "spruce_stairs",
        135 => "birch_stairs",
        136 => "jungle_stairs",
        137 => "command_block",
        138 => "beacon",
        139 => match damage {
            1 => "mossy_cobblestone_wall",
            _ => "cobblestone_wall",
        },
        143 => "wooden_button",
        144 | 397 => match damage {
            1 => "skull_wither",
            2 => "skull_zombie",
            3 => "skull_char",
            4 => "skull_creeper",
            _ => "skull_skeleton",
        },
        145 => match damage {
            1 => "anvil_slightly_damaged",
            2 => "anvil_very_damaged",
            _ => match (damage >> 2) & 3 {
                1 => "anvil_slightly_damaged",
                2 => "anvil_very_damaged",
                _ => "anvil_intact",
            },
        },
        146 => "trapped_chest",
        147 => "light_weighted_pressure_plate",
        148 => "heavy_weighted_pressure_plate",
        151 => "daylight_detector",
        152 => "redstone_block",
        153 => "quartz_ore",
        155 => match damage {
            1 => "chiseled_quartz_block",
            2 => "quartz_column",
            _ => "quartz_block",
        },
        156 => "quartz_stairs",
        158 => "dropper",
        159 => match damage & 15 {
            1 => "orange_stained_hardened_clay",
            2 => "magenta_stained_hardened_clay",
            3 => "light_blue_stained_hardened_clay",
            4 => "yellow_stained_hardened_clay",
            5 => "lime_stained_hardened_clay",
            6 => "pink_stained_hardened_clay",
            7 => "gray_stained_hardened_clay",
            8 => "silver_stained_hardened_clay",
            9 => "cyan_stained_hardened_clay",
            10 => "purple_stained_hardened_clay",
            11 => "blue_stained_hardened_clay",
            12 => "brown_stained_hardened_clay",
            13 => "green_stained_hardened_clay",
            14 => "red_stained_hardened_clay",
            15 => "black_stained_hardened_clay",
            _ => "white_stained_hardened_clay",
        },
        161 => match damage & 1 {
            1 => "dark_oak_leaves",
            _ => "acacia_leaves",
        },
        162 => match damage & 1 {
            1 => "dark_oak_log",
            _ => "acacia_log",
        },
        163 => "acacia_stairs",
        164 => "dark_oak_stairs",
        165 => "slime",
        167 => "iron_trapdoor",
        168 => match damage {
            1 => "prismarine_bricks",
            2 => "dark_prismarine",
            _ => "prismarine",
        },
        169 => "sea_lantern",
        170 => "hay_block",
        171 => match damage & 15 {
            1 => "orange_carpet",
            2 => "magenta_carpet",
            3 => "light_blue_carpet",
            4 => "yellow_carpet",
            5 => "lime_carpet",
            6 => "pink_carpet",
            7 => "gray_carpet",
            8 => "silver_carpet",
            9 => "cyan_carpet",
            10 => "purple_carpet",
            11 => "blue_carpet",
            12 => "brown_carpet",
            13 => "green_carpet",
            14 => "red_carpet",
            15 => "black_carpet",
            _ => "white_carpet",
        },
        172 => "hardened_clay",
        173 => "coal_block",
        174 => "packed_ice",
        176 | 177 | 425 => "banner",
        179 => match damage {
            1 => "chiseled_red_sandstone",
            2 => "smooth_red_sandstone",
            _ => "red_sandstone",
        },
        180 => "red_sandstone_stairs",
        182 => "red_sandstone_slab",
        183 => "spruce_fence_gate",
        184 => "birch_fence_gate",
        185 => "jungle_fence_gate",
        186 => "dark_oak_fence_gate",
        187 => "acacia_fence_gate",
        188 => "spruce_fence",
        189 => "birch_fence",
        190 => "jungle_fence",
        191 => "dark_oak_fence",
        192 => "acacia_fence",
        _ => return None,
    })
}

// ============================================================================
// Exact Vanilla 1.8.9 ModelElement Builders for `BlockIconEntry`
// ============================================================================

/// Normalize vanilla 1.8.9 GUI block orientation, textures, and shape for blocks whose default
/// `meta == 0` facing hides their front/top feature or whose shape is non-full-cube.
fn normalize_entry<'a>(entry: &BlockIconEntry<'a>) -> BlockIconEntry<'a> {
    let mut e = *entry;
    match e.item_id {
        // Crafting Table (58): crafting_table.json (north=front, east=side, up=top)
        58 => {
            e.top_tex = "crafting_table_top";
            e.left_tex = "crafting_table_front";
            e.right_tex = "crafting_table_side";
        }
        // Farmland (60): farmland.json (height 15/16)
        60 => {
            e.shape = BlockIconShape::Farmland;
            e.left_tex = "dirt";
            e.right_tex = "dirt";
        }
        // Furnace (61) & Lit Furnace (62): orientable.json (north=front, east=side, up=top)
        61 => {
            e.top_tex = "furnace_top";
            e.left_tex = "furnace_front_off";
            e.right_tex = "furnace_side";
        }
        62 => {
            e.top_tex = "furnace_top";
            e.left_tex = "furnace_front_on";
            e.right_tex = "furnace_side";
        }
        // Dispenser (23) & Dropper (158): orientable.json (north=front, east=side, up=top)
        23 => {
            e.top_tex = "furnace_top";
            e.left_tex = "dispenser_front_horizontal";
            e.right_tex = "furnace_side";
        }
        158 => {
            e.top_tex = "furnace_top";
            e.left_tex = "dropper_front_horizontal";
            e.right_tex = "furnace_side";
        }
        // Sticky Piston (29): piston_inventory_sticky.json
        29 => {
            e.top_tex = "piston_top_sticky";
            e.left_tex = "piston_side";
            e.right_tex = "piston_side";
        }
        // Normal Piston (33): piston_inventory_normal.json
        33 => {
            e.top_tex = "piston_top_normal";
            e.left_tex = "piston_side";
            e.right_tex = "piston_side";
        }
        // Mushroom blocks (99, 100): models/item/{brown,red}_mushroom_block.json -> cap_all
        99 => {
            e.top_tex = "mushroom_block_skin_brown";
            e.left_tex = "mushroom_block_skin_brown";
            e.right_tex = "mushroom_block_skin_brown";
        }
        100 => {
            e.top_tex = "mushroom_block_skin_red";
            e.left_tex = "mushroom_block_skin_red";
            e.right_tex = "mushroom_block_skin_red";
        }
        // Pressure plates (70, 72, 147, 148): pressure_plate_inventory.json ([1,6,1]..[15,10,15])
        70 | 72 | 147 | 148 => {
            e.shape = BlockIconShape::PressurePlate;
        }
        // Buttons (77, 143): button_inventory.json ([5,6,6]..[11,10,10])
        77 | 143 => {
            e.shape = BlockIconShape::Button;
        }
        // Snow Layer (78): snow_height2.json ([0,0,0]..[16,2,16])
        78 => {
            e.shape = BlockIconShape::SnowLayer;
            e.top_tex = "snow";
            e.left_tex = "snow";
            e.right_tex = "snow";
        }
        // Cactus (81): cactus.json
        81 => {
            e.shape = BlockIconShape::Cactus;
            e.top_tex = "cactus_top";
            e.left_tex = "cactus_side";
            e.right_tex = "cactus_side";
        }
        // Pumpkin (86) & Jack o'Lantern (91): orientable.json (north=front, east=side, up=top)
        86 => {
            e.top_tex = "pumpkin_top";
            e.left_tex = "pumpkin_face_off";
            e.right_tex = "pumpkin_side";
        }
        91 => {
            e.top_tex = "pumpkin_top";
            e.left_tex = "pumpkin_face_on";
            e.right_tex = "pumpkin_side";
        }
        // Chests (54, 130, 146)
        54 | 130 | 146 => {
            e.shape = BlockIconShape::Chest;
        }
        // Trapdoors (96, 167): trapdoor_bottom.json ([0,0,0]..[16,3,16])
        96 | 167 => {
            e.shape = BlockIconShape::Trapdoor;
        }
        // Fence Gates (107, 183..=187): fence_gate_closed.json
        107 | 183..=187 => {
            e.shape = BlockIconShape::FenceGate;
        }
        // Enchanting Table (116): enchanting_table_base.json ([0,0,0]..[16,12,16])
        116 => {
            e.shape = BlockIconShape::EnchantingTable;
            e.top_tex = "enchanting_table_top";
            e.left_tex = "enchanting_table_side";
            e.right_tex = "enchanting_table_side";
        }
        // End Portal Frame (120): BlockEndPortalFrame (`0.8125F` = 13/16), end_portal_frame_empty.json
        120 => {
            e.shape = BlockIconShape::EndPortalFrame;
            e.top_tex = "endframe_top";
            e.left_tex = "endframe_side";
            e.right_tex = "endframe_side";
        }
        // Dragon Egg (122): dragon_egg.json
        122 => {
            e.shape = BlockIconShape::DragonEgg;
            e.top_tex = "dragon_egg";
            e.left_tex = "dragon_egg";
            e.right_tex = "dragon_egg";
        }
        // Beacon (138): beacon.json
        138 => {
            e.shape = BlockIconShape::Beacon;
        }
        // Skulls (144, 397)
        144 | 397 => {
            e.shape = BlockIconShape::Skull;
        }
        // Anvil (145): anvil.json
        145 => {
            e.shape = BlockIconShape::Anvil;
            e.top_tex = match e.damage {
                1 => "anvil_top_damaged_1",
                2 => "anvil_top_damaged_2",
                _ => match (e.damage >> 2) & 3 {
                    1 => "anvil_top_damaged_1",
                    2 => "anvil_top_damaged_2",
                    _ => "anvil_top_damaged_0",
                },
            };
            e.left_tex = "anvil_base";
            e.right_tex = "anvil_base";
        }
        // Daylight Detector (151, 178): daylight_detector.json ([0,0,0]..[16,6,16])
        151 => {
            e.shape = BlockIconShape::DaylightDetector;
            e.top_tex = "daylight_detector_top";
            e.left_tex = "daylight_detector_side";
            e.right_tex = "daylight_detector_side";
        }
        165 => {
            e.shape = BlockIconShape::Slime;
            e.top_tex = "slime";
            e.left_tex = "slime";
            e.right_tex = "slime";
        }
        171 => {
            e.shape = BlockIconShape::Carpet;
        }
        178 => {
            e.shape = BlockIconShape::DaylightDetector;
            e.top_tex = "daylight_detector_inverted_top";
            e.left_tex = "daylight_detector_side";
            e.right_tex = "daylight_detector_side";
        }
        // Banners (176 standing, 177 wall, 425 item): 3D `ModelBanner`
        176 | 177 | 425 => {
            e.shape = BlockIconShape::Banner;
        }
        _ => {}
    }
    e
}

fn face(tex: &str, uv: Option<[f32; 4]>, rot: i32, tint: Option<i32>) -> ModelFace {
    ModelFace {
        uv,
        texture: tex.to_owned(),
        cullface: None,
        rotation: rot,
        tintindex: tint,
    }
}

fn elem_box(from: [f32; 3], to: [f32; 3], faces: Vec<(&str, ModelFace)>) -> ModelElement {
    let mut map = HashMap::with_capacity(faces.len());
    for (dir, f) in faces {
        map.insert(dir.to_owned(), f);
    }
    ModelElement {
        from,
        to,
        rotation: None,
        shade: true,
        faces: map,
    }
}

fn uniform_box(
    from: [f32; 3],
    to: [f32; 3],
    top_tex: &str,
    north_tex: &str,
    east_tex: &str,
    side_uv: Option<[f32; 4]>,
    top_uv: Option<[f32; 4]>,
    top_tint: Option<i32>,
    side_tint: Option<i32>,
) -> ModelElement {
    elem_box(
        from,
        to,
        vec![
            ("down", face(top_tex, top_uv, 0, side_tint)),
            ("up", face(top_tex, top_uv, 0, top_tint)),
            ("north", face(north_tex, side_uv, 0, side_tint)),
            ("south", face(north_tex, side_uv, 0, side_tint)),
            ("west", face(east_tex, side_uv, 0, side_tint)),
            ("east", face(east_tex, side_uv, 0, side_tint)),
        ],
    )
}

/// Build the exact vanilla 1.8.9 [`ResolvedModel`] + [`ItemCameraTransforms`] corresponding to a
/// normalized [`BlockIconEntry`], so all GUI icon rendering goes through `bake_model` -> `BakedQuad`.
///
/// Tint channel convention for `BlockIconEntry`:
/// - `tint_index == 0` -> `entry.top_tint`
/// - `tint_index == 1` -> `entry.side_tint`
/// - `tint_index == 2` -> `entry.side_overlay_tint`
fn build_entry_model(entry: &BlockIconEntry<'_>) -> (ResolvedModel, ItemCameraTransforms) {
    let has_top_tint = entry.top_tint != [1.0, 1.0, 1.0];
    let has_side_tint = entry.side_tint != [1.0, 1.0, 1.0];
    let top_ti = if has_top_tint { Some(0) } else { None };
    let side_ti = if has_side_tint { Some(1) } else { None };

    let mut display = ItemCameraTransforms::DEFAULT;
    let elements: Vec<ModelElement> = match entry.shape {
        BlockIconShape::Cube => {
            let mut elems = vec![uniform_box(
                [0.0, 0.0, 0.0],
                [16.0, 16.0, 16.0],
                entry.top_tex,
                entry.left_tex,
                entry.right_tex,
                Some([0.0, 0.0, 16.0, 16.0]),
                Some([0.0, 0.0, 16.0, 16.0]),
                top_ti,
                side_ti,
            )];
            // `models/block/grass.json` element 1: coplanar tinted side overlay
            if let Some(ov_tex) = entry.side_overlay_tex {
                elems.push(elem_box(
                    [0.0, 0.0, 0.0],
                    [16.0, 16.0, 16.0],
                    vec![
                        ("north", face(ov_tex, Some([0.0, 0.0, 16.0, 16.0]), 0, Some(2))),
                        ("south", face(ov_tex, Some([0.0, 0.0, 16.0, 16.0]), 0, Some(2))),
                        ("west", face(ov_tex, Some([0.0, 0.0, 16.0, 16.0]), 0, Some(2))),
                        ("east", face(ov_tex, Some([0.0, 0.0, 16.0, 16.0]), 0, Some(2))),
                    ],
                ));
            }
            elems
        }
        // `models/block/end_portal_frame_empty.json` (BlockEndPortalFrame height = 0.8125 = 13/16)
        BlockIconShape::EndPortalFrame => vec![elem_box(
            [0.0, 0.0, 0.0],
            [16.0, 13.0, 16.0],
            vec![
                ("down", face("end_stone", Some([0.0, 0.0, 16.0, 16.0]), 0, None)),
                ("up", face(entry.top_tex, Some([0.0, 0.0, 16.0, 16.0]), 0, top_ti)),
                ("north", face(entry.left_tex, Some([0.0, 3.0, 16.0, 16.0]), 0, side_ti)),
                ("south", face(entry.left_tex, Some([0.0, 3.0, 16.0, 16.0]), 0, side_ti)),
                ("west", face(entry.right_tex, Some([0.0, 3.0, 16.0, 16.0]), 0, side_ti)),
                ("east", face(entry.right_tex, Some([0.0, 3.0, 16.0, 16.0]), 0, side_ti)),
            ],
        )],
        // `models/block/enchanting_table_base.json` (height = 12/16)
        BlockIconShape::EnchantingTable => vec![elem_box(
            [0.0, 0.0, 0.0],
            [16.0, 12.0, 16.0],
            vec![
                ("down", face("enchanting_table_bottom", Some([0.0, 0.0, 16.0, 16.0]), 0, None)),
                ("up", face(entry.top_tex, Some([0.0, 0.0, 16.0, 16.0]), 0, top_ti)),
                ("north", face(entry.left_tex, Some([0.0, 4.0, 16.0, 16.0]), 0, side_ti)),
                ("south", face(entry.left_tex, Some([0.0, 4.0, 16.0, 16.0]), 0, side_ti)),
                ("west", face(entry.right_tex, Some([0.0, 4.0, 16.0, 16.0]), 0, side_ti)),
                ("east", face(entry.right_tex, Some([0.0, 4.0, 16.0, 16.0]), 0, side_ti)),
            ],
        )],
        // `models/block/daylight_detector.json` (height = 6/16)
        BlockIconShape::DaylightDetector => vec![uniform_box(
            [0.0, 0.0, 0.0],
            [16.0, 6.0, 16.0],
            entry.top_tex,
            entry.left_tex,
            entry.right_tex,
            Some([0.0, 10.0, 16.0, 16.0]),
            Some([0.0, 0.0, 16.0, 16.0]),
            top_ti,
            side_ti,
        )],
        // `models/block/farmland.json` (height = 15/16)
        BlockIconShape::Farmland => vec![uniform_box(
            [0.0, 0.0, 0.0],
            [16.0, 15.0, 16.0],
            entry.top_tex,
            entry.left_tex,
            entry.right_tex,
            Some([0.0, 1.0, 16.0, 16.0]),
            Some([0.0, 0.0, 16.0, 16.0]),
            top_ti,
            side_ti,
        )],
        // `models/block/half_slab.json` (height = 8/16)
        BlockIconShape::Slab => vec![uniform_box(
            [0.0, 0.0, 0.0],
            [16.0, 8.0, 16.0],
            entry.top_tex,
            entry.left_tex,
            entry.right_tex,
            Some([0.0, 8.0, 16.0, 16.0]),
            Some([0.0, 0.0, 16.0, 16.0]),
            top_ti,
            side_ti,
        )],
        // `models/block/stairs.json` + `models/item/*_stairs.json` `gui: { rotation: [0, 180, 0] }`
        BlockIconShape::Stairs => {
            display.gui = ItemTransformVec3f::from_json_values(
                [0.0, 180.0, 0.0],
                [0.0, 0.0, 0.0],
                [1.0, 1.0, 1.0],
            );
            vec![
                uniform_box(
                    [0.0, 0.0, 0.0],
                    [16.0, 8.0, 16.0],
                    entry.top_tex,
                    entry.left_tex,
                    entry.right_tex,
                    Some([0.0, 8.0, 16.0, 16.0]),
                    Some([0.0, 0.0, 16.0, 16.0]),
                    top_ti,
                    side_ti,
                ),
                elem_box(
                    [8.0, 8.0, 0.0],
                    [16.0, 16.0, 16.0],
                    vec![
                        ("down", face(entry.top_tex, Some([8.0, 0.0, 16.0, 16.0]), 0, top_ti)),
                        ("up", face(entry.top_tex, Some([8.0, 0.0, 16.0, 16.0]), 0, top_ti)),
                        ("north", face(entry.left_tex, Some([0.0, 0.0, 8.0, 8.0]), 0, side_ti)),
                        ("south", face(entry.left_tex, Some([8.0, 0.0, 16.0, 8.0]), 0, side_ti)),
                        ("west", face(entry.right_tex, Some([0.0, 0.0, 16.0, 8.0]), 0, side_ti)),
                        ("east", face(entry.right_tex, Some([0.0, 0.0, 16.0, 8.0]), 0, side_ti)),
                    ],
                ),
            ]
        }
        // `models/block/carpet.json` (height = 1/16)
        BlockIconShape::Carpet => vec![uniform_box(
            [0.0, 0.0, 0.0],
            [16.0, 1.0, 16.0],
            entry.top_tex,
            entry.left_tex,
            entry.right_tex,
            Some([0.0, 15.0, 16.0, 16.0]),
            Some([0.0, 0.0, 16.0, 16.0]),
            top_ti,
            side_ti,
        )],
        // `models/block/snow_height2.json` (height = 2/16)
        BlockIconShape::SnowLayer | BlockIconShape::ThinPlate => vec![uniform_box(
            [0.0, 0.0, 0.0],
            [16.0, 2.0, 16.0],
            entry.top_tex,
            entry.left_tex,
            entry.right_tex,
            Some([0.0, 14.0, 16.0, 16.0]),
            Some([0.0, 0.0, 16.0, 16.0]),
            top_ti,
            side_ti,
        )],
        // `models/block/pressure_plate_inventory.json`
        BlockIconShape::PressurePlate => vec![uniform_box(
            [1.0, 6.0, 1.0],
            [15.0, 10.0, 15.0],
            entry.top_tex,
            entry.left_tex,
            entry.right_tex,
            Some([1.0, 6.0, 15.0, 10.0]),
            Some([1.0, 1.0, 15.0, 15.0]),
            top_ti,
            side_ti,
        )],
        // `models/block/button_inventory.json`
        BlockIconShape::Button => vec![elem_box(
            [5.0, 6.0, 6.0],
            [11.0, 10.0, 10.0],
            vec![
                ("down", face(entry.top_tex, Some([5.0, 6.0, 11.0, 10.0]), 0, top_ti)),
                ("up", face(entry.top_tex, Some([5.0, 10.0, 11.0, 6.0]), 0, top_ti)),
                ("north", face(entry.left_tex, Some([5.0, 12.0, 11.0, 16.0]), 0, side_ti)),
                ("south", face(entry.left_tex, Some([5.0, 12.0, 11.0, 16.0]), 0, side_ti)),
                ("west", face(entry.right_tex, Some([6.0, 12.0, 10.0, 16.0]), 0, side_ti)),
                ("east", face(entry.right_tex, Some([6.0, 12.0, 10.0, 16.0]), 0, side_ti)),
            ],
        )],
        // `models/block/trapdoor_bottom.json` (height = 3/16)
        BlockIconShape::Trapdoor => vec![uniform_box(
            [0.0, 0.0, 0.0],
            [16.0, 3.0, 16.0],
            entry.top_tex,
            entry.left_tex,
            entry.right_tex,
            Some([0.0, 16.0, 16.0, 13.0]),
            Some([0.0, 0.0, 16.0, 16.0]),
            top_ti,
            side_ti,
        )],
        // `models/block/cactus.json` (3 elements: full top/bottom, Z-inset N/S, X-inset E/W)
        BlockIconShape::Cactus => vec![
            elem_box(
                [0.0, 0.0, 0.0],
                [16.0, 16.0, 16.0],
                vec![
                    ("down", face("cactus_bottom", Some([0.0, 0.0, 16.0, 16.0]), 0, None)),
                    ("up", face(entry.top_tex, Some([0.0, 0.0, 16.0, 16.0]), 0, top_ti)),
                ],
            ),
            elem_box(
                [0.0, 0.0, 1.0],
                [16.0, 16.0, 15.0],
                vec![
                    ("north", face(entry.left_tex, Some([0.0, 0.0, 16.0, 16.0]), 0, side_ti)),
                    ("south", face(entry.left_tex, Some([0.0, 0.0, 16.0, 16.0]), 0, side_ti)),
                ],
            ),
            elem_box(
                [1.0, 0.0, 0.0],
                [15.0, 16.0, 16.0],
                vec![
                    ("west", face(entry.right_tex, Some([0.0, 0.0, 16.0, 16.0]), 0, side_ti)),
                    ("east", face(entry.right_tex, Some([0.0, 0.0, 16.0, 16.0]), 0, side_ti)),
                ],
            ),
        ],
        // `models/block/fence_inventory.json` + `gui: { rotation: [0, 90, 0] }`
        BlockIconShape::Fence => {
            display.gui = ItemTransformVec3f::from_json_values(
                [0.0, 90.0, 0.0],
                [0.0, 0.0, 0.0],
                [1.0, 1.0, 1.0],
            );
            let t = entry.left_tex;
            vec![
                elem_box(
                    [6.0, 0.0, 0.0],
                    [10.0, 16.0, 4.0],
                    vec![
                        ("down", face(t, Some([6.0, 0.0, 10.0, 4.0]), 0, side_ti)),
                        ("up", face(t, Some([6.0, 0.0, 10.0, 4.0]), 0, side_ti)),
                        ("north", face(t, Some([6.0, 0.0, 10.0, 16.0]), 0, side_ti)),
                        ("south", face(t, Some([6.0, 0.0, 10.0, 16.0]), 0, side_ti)),
                        ("west", face(t, Some([0.0, 0.0, 4.0, 16.0]), 0, side_ti)),
                        ("east", face(t, Some([0.0, 0.0, 4.0, 16.0]), 0, side_ti)),
                    ],
                ),
                elem_box(
                    [6.0, 0.0, 12.0],
                    [10.0, 16.0, 16.0],
                    vec![
                        ("down", face(t, Some([6.0, 12.0, 10.0, 16.0]), 0, side_ti)),
                        ("up", face(t, Some([6.0, 12.0, 10.0, 16.0]), 0, side_ti)),
                        ("north", face(t, Some([6.0, 0.0, 10.0, 16.0]), 0, side_ti)),
                        ("south", face(t, Some([6.0, 0.0, 10.0, 16.0]), 0, side_ti)),
                        ("west", face(t, Some([12.0, 0.0, 16.0, 16.0]), 0, side_ti)),
                        ("east", face(t, Some([12.0, 0.0, 16.0, 16.0]), 0, side_ti)),
                    ],
                ),
                elem_box(
                    [7.0, 13.0, -2.0],
                    [9.0, 15.0, 18.0],
                    vec![
                        ("down", face(t, Some([7.0, 0.0, 9.0, 16.0]), 0, side_ti)),
                        ("up", face(t, Some([7.0, 0.0, 9.0, 16.0]), 0, side_ti)),
                        ("north", face(t, Some([7.0, 1.0, 9.0, 3.0]), 0, side_ti)),
                        ("south", face(t, Some([7.0, 1.0, 9.0, 3.0]), 0, side_ti)),
                        ("west", face(t, Some([0.0, 1.0, 16.0, 3.0]), 0, side_ti)),
                        ("east", face(t, Some([0.0, 1.0, 16.0, 3.0]), 0, side_ti)),
                    ],
                ),
                elem_box(
                    [7.0, 5.0, -2.0],
                    [9.0, 7.0, 18.0],
                    vec![
                        ("down", face(t, Some([7.0, 0.0, 9.0, 16.0]), 0, side_ti)),
                        ("up", face(t, Some([7.0, 0.0, 9.0, 16.0]), 0, side_ti)),
                        ("north", face(t, Some([7.0, 9.0, 9.0, 11.0]), 0, side_ti)),
                        ("south", face(t, Some([7.0, 9.0, 9.0, 11.0]), 0, side_ti)),
                        ("west", face(t, Some([0.0, 9.0, 16.0, 11.0]), 0, side_ti)),
                        ("east", face(t, Some([0.0, 9.0, 16.0, 11.0]), 0, side_ti)),
                    ],
                ),
            ]
        }
        // `models/block/wall_inventory.json`
        BlockIconShape::Wall => {
            let t = entry.left_tex;
            vec![
                elem_box(
                    [4.0, 0.0, 4.0],
                    [12.0, 16.0, 12.0],
                    vec![
                        ("down", face(t, Some([4.0, 4.0, 12.0, 12.0]), 0, side_ti)),
                        ("up", face(t, Some([4.0, 4.0, 12.0, 12.0]), 0, side_ti)),
                        ("north", face(t, Some([4.0, 0.0, 12.0, 16.0]), 0, side_ti)),
                        ("south", face(t, Some([4.0, 0.0, 12.0, 16.0]), 0, side_ti)),
                        ("west", face(t, Some([4.0, 0.0, 12.0, 16.0]), 0, side_ti)),
                        ("east", face(t, Some([4.0, 0.0, 12.0, 16.0]), 0, side_ti)),
                    ],
                ),
                elem_box(
                    [5.0, 0.0, 0.0],
                    [11.0, 13.0, 16.0],
                    vec![
                        ("down", face(t, Some([5.0, 0.0, 11.0, 16.0]), 0, side_ti)),
                        ("up", face(t, Some([5.0, 0.0, 11.0, 16.0]), 0, side_ti)),
                        ("north", face(t, Some([5.0, 3.0, 11.0, 16.0]), 0, side_ti)),
                        ("south", face(t, Some([5.0, 3.0, 11.0, 16.0]), 0, side_ti)),
                        ("west", face(t, Some([0.0, 3.0, 16.0, 16.0]), 0, side_ti)),
                        ("east", face(t, Some([0.0, 3.0, 16.0, 16.0]), 0, side_ti)),
                    ],
                ),
            ]
        }
        // `models/block/fence_gate_closed.json` (8 elements)
        BlockIconShape::FenceGate => {
            let t = entry.left_tex;
            let bar = |from: [f32; 3], to: [f32; 3], ns_uv: [f32; 4], ud_uv: [f32; 4]| {
                elem_box(
                    from,
                    to,
                    vec![
                        ("down", face(t, Some(ud_uv), 0, side_ti)),
                        ("up", face(t, Some(ud_uv), 0, side_ti)),
                        ("north", face(t, Some(ns_uv), 0, side_ti)),
                        ("south", face(t, Some(ns_uv), 0, side_ti)),
                    ],
                )
            };
            let post = |from: [f32; 3], to: [f32; 3], ns_uv: [f32; 4], ew_uv: [f32; 4], ud_uv: [f32; 4]| {
                elem_box(
                    from,
                    to,
                    vec![
                        ("down", face(t, Some(ud_uv), 0, side_ti)),
                        ("up", face(t, Some(ud_uv), 0, side_ti)),
                        ("north", face(t, Some(ns_uv), 0, side_ti)),
                        ("south", face(t, Some(ns_uv), 0, side_ti)),
                        ("west", face(t, Some(ew_uv), 0, side_ti)),
                        ("east", face(t, Some(ew_uv), 0, side_ti)),
                    ],
                )
            };
            vec![
                post([0.0, 5.0, 7.0], [2.0, 16.0, 9.0], [0.0, 0.0, 2.0, 11.0], [7.0, 0.0, 9.0, 11.0], [0.0, 7.0, 2.0, 9.0]),
                post([14.0, 5.0, 7.0], [16.0, 16.0, 9.0], [14.0, 0.0, 16.0, 11.0], [7.0, 0.0, 9.0, 11.0], [14.0, 7.0, 16.0, 9.0]),
                post([6.0, 6.0, 7.0], [8.0, 15.0, 9.0], [6.0, 1.0, 8.0, 10.0], [7.0, 1.0, 9.0, 10.0], [6.0, 7.0, 8.0, 9.0]),
                post([8.0, 6.0, 7.0], [10.0, 15.0, 9.0], [8.0, 1.0, 10.0, 10.0], [7.0, 1.0, 9.0, 10.0], [8.0, 7.0, 10.0, 9.0]),
                bar([2.0, 6.0, 7.0], [6.0, 9.0, 9.0], [2.0, 7.0, 6.0, 10.0], [2.0, 7.0, 6.0, 9.0]),
                bar([2.0, 12.0, 7.0], [6.0, 15.0, 9.0], [2.0, 1.0, 6.0, 4.0], [2.0, 7.0, 6.0, 9.0]),
                bar([10.0, 6.0, 7.0], [14.0, 9.0, 9.0], [10.0, 7.0, 14.0, 10.0], [10.0, 7.0, 14.0, 9.0]),
                bar([10.0, 12.0, 7.0], [14.0, 15.0, 9.0], [10.0, 1.0, 14.0, 4.0], [10.0, 7.0, 14.0, 9.0]),
            ]
        }
        // `models/block/anvil.json` (4 elements with exact vanilla face rotations & UVs)
        BlockIconShape::Anvil => {
            let body = "anvil_base";
            let top = entry.top_tex;
            vec![
                elem_box(
                    [2.0, 0.0, 2.0],
                    [14.0, 4.0, 14.0],
                    vec![
                        ("down", face(body, Some([2.0, 2.0, 14.0, 14.0]), 180, None)),
                        ("up", face(body, Some([2.0, 2.0, 14.0, 14.0]), 180, None)),
                        ("north", face(body, Some([2.0, 12.0, 14.0, 16.0]), 0, None)),
                        ("south", face(body, Some([2.0, 12.0, 14.0, 16.0]), 0, None)),
                        ("west", face(body, Some([0.0, 2.0, 4.0, 14.0]), 90, None)),
                        ("east", face(body, Some([4.0, 2.0, 0.0, 14.0]), 270, None)),
                    ],
                ),
                elem_box(
                    [4.0, 4.0, 3.0],
                    [12.0, 5.0, 13.0],
                    vec![
                        ("down", face(body, Some([4.0, 3.0, 12.0, 13.0]), 180, None)),
                        ("up", face(body, Some([4.0, 3.0, 12.0, 13.0]), 180, None)),
                        ("north", face(body, Some([4.0, 11.0, 12.0, 12.0]), 0, None)),
                        ("south", face(body, Some([4.0, 11.0, 12.0, 12.0]), 0, None)),
                        ("west", face(body, Some([4.0, 3.0, 5.0, 13.0]), 90, None)),
                        ("east", face(body, Some([5.0, 3.0, 4.0, 13.0]), 270, None)),
                    ],
                ),
                elem_box(
                    [6.0, 5.0, 4.0],
                    [10.0, 10.0, 12.0],
                    vec![
                        ("down", face(body, Some([10.0, 12.0, 6.0, 4.0]), 180, None)),
                        ("up", face(body, Some([10.0, 12.0, 6.0, 4.0]), 180, None)),
                        ("north", face(body, Some([6.0, 6.0, 10.0, 11.0]), 0, None)),
                        ("south", face(body, Some([6.0, 6.0, 10.0, 11.0]), 0, None)),
                        ("west", face(body, Some([5.0, 4.0, 10.0, 12.0]), 90, None)),
                        ("east", face(body, Some([10.0, 4.0, 5.0, 12.0]), 270, None)),
                    ],
                ),
                elem_box(
                    [3.0, 10.0, 0.0],
                    [13.0, 16.0, 16.0],
                    vec![
                        ("down", face(body, Some([3.0, 0.0, 13.0, 16.0]), 180, None)),
                        ("up", face(top, Some([3.0, 0.0, 13.0, 16.0]), 180, None)),
                        ("north", face(body, Some([3.0, 0.0, 13.0, 6.0]), 0, None)),
                        ("south", face(body, Some([3.0, 0.0, 13.0, 6.0]), 0, None)),
                        ("west", face(body, Some([10.0, 0.0, 16.0, 16.0]), 90, None)),
                        ("east", face(body, Some([16.0, 0.0, 10.0, 16.0]), 270, None)),
                    ],
                ),
            ]
        }
        // `models/block/beacon.json` (glass shell + obsidian base + inner beacon crystal)
        BlockIconShape::Beacon => vec![
            uniform_box(
                [0.0, 0.0, 0.0],
                [16.0, 16.0, 16.0],
                "glass",
                "glass",
                "glass",
                Some([0.0, 0.0, 16.0, 16.0]),
                Some([0.0, 0.0, 16.0, 16.0]),
                None,
                None,
            ),
            uniform_box(
                [2.0, 0.1, 2.0],
                [14.0, 3.0, 14.0],
                "obsidian",
                "obsidian",
                "obsidian",
                Some([2.0, 13.0, 14.0, 16.0]),
                Some([2.0, 2.0, 14.0, 14.0]),
                None,
                None,
            ),
            uniform_box(
                [3.0, 3.0, 3.0],
                [13.0, 14.0, 13.0],
                "beacon",
                "beacon",
                "beacon",
                Some([3.0, 2.0, 13.0, 13.0]),
                Some([3.0, 3.0, 13.0, 13.0]),
                None,
                None,
            ),
        ],
        // `models/block/slime.json` (translucent outer shell + inner core)
        BlockIconShape::Slime => vec![
            uniform_box(
                [0.0, 0.0, 0.0],
                [16.0, 16.0, 16.0],
                "slime",
                "slime",
                "slime",
                Some([0.0, 0.0, 16.0, 16.0]),
                Some([0.0, 0.0, 16.0, 16.0]),
                None,
                None,
            ),
            uniform_box(
                [3.0, 3.0, 3.0],
                [13.0, 13.0, 13.0],
                "slime",
                "slime",
                "slime",
                Some([3.0, 3.0, 13.0, 13.0]),
                Some([3.0, 3.0, 13.0, 13.0]),
                None,
                None,
            ),
        ],
        // `models/block/dragon_egg.json` (8 stacked boxes)
        BlockIconShape::DragonEgg => {
            let layers: [([f32; 3], [f32; 3], [f32; 4], [f32; 4]); 8] = [
                ([6.0, 15.0, 6.0], [10.0, 16.0, 10.0], [6.0, 15.0, 10.0, 16.0], [6.0, 6.0, 10.0, 10.0]),
                ([5.0, 14.0, 5.0], [11.0, 15.0, 11.0], [5.0, 14.0, 11.0, 15.0], [5.0, 5.0, 11.0, 11.0]),
                ([5.0, 13.0, 5.0], [11.0, 14.0, 11.0], [4.0, 13.0, 12.0, 14.0], [4.0, 4.0, 12.0, 12.0]),
                ([3.0, 11.0, 3.0], [13.0, 13.0, 13.0], [3.0, 11.0, 13.0, 13.0], [3.0, 3.0, 13.0, 13.0]),
                ([2.0, 8.0, 2.0], [14.0, 11.0, 14.0], [2.0, 8.0, 14.0, 11.0], [2.0, 2.0, 14.0, 14.0]),
                ([1.0, 3.0, 1.0], [15.0, 8.0, 15.0], [1.0, 3.0, 15.0, 8.0], [1.0, 1.0, 15.0, 15.0]),
                ([2.0, 1.0, 2.0], [14.0, 3.0, 14.0], [2.0, 1.0, 14.0, 3.0], [2.0, 2.0, 14.0, 14.0]),
                ([3.0, 0.0, 3.0], [13.0, 1.0, 13.0], [3.0, 0.0, 13.0, 1.0], [3.0, 3.0, 13.0, 13.0]),
            ];
            layers
                .into_iter()
                .map(|(from, to, side_uv, top_uv)| {
                    uniform_box(
                        from,
                        to,
                        "dragon_egg",
                        "dragon_egg",
                        "dragon_egg",
                        Some(side_uv),
                        Some(top_uv),
                        None,
                        None,
                    )
                })
                .collect()
        }
        // `ModelChest` (`TileEntityItemStackRenderer` + `RenderItem` `rotate(180, Y)` -> latch on NORTH `-Z`)
        BlockIconShape::Chest => {
            let body_tex = if entry.item_id == 130 {
                "obsidian"
            } else {
                "planks_oak"
            };
            vec![
                uniform_box(
                    [1.0, 0.0, 1.0],
                    [15.0, 14.0, 15.0],
                    body_tex,
                    body_tex,
                    body_tex,
                    None,
                    None,
                    Some(3),
                    Some(3),
                ),
                uniform_box(
                    [7.0, 7.0, 0.0],
                    [9.0, 11.0, 1.0],
                    "gold_block",
                    "gold_block",
                    "gold_block",
                    None,
                    None,
                    None,
                    None,
                ),
            ]
        }
        BlockIconShape::Skull | BlockIconShape::Banner => Vec::new(),
    };

    let resolved = ResolvedModel {
        name: format!("block_icon_{}_{}", entry.item_id, entry.damage),
        ambient_occlusion: true,
        textures: HashMap::new(),
        elements,
    };
    (resolved, display)
}

// ============================================================================
// Vanilla 1.8.9 3D Mob/Player Skull Renderer (`TileEntitySkullRenderer`)
// ============================================================================

fn skull_mob_key(skull_type: u16) -> &'static str {
    match skull_type {
        1 => "wither_skeleton",
        2 => "zombie",
        3 => "steve",
        4 => "creeper",
        _ => "skeleton",
    }
}

/// Render a crisp 3D isometric 8×8×8 mob/player head cube for skull variants `0..=4` through
/// the exact vanilla 1.8.9 `RenderItem.setupGuiTransform` + `skull_*.json` (`scale: [0.7, 0.7, 0.7]`)
/// + `RenderHelper.enableGUIStandardItemLighting` pipeline, sampling the real loaded PNG from
/// `VanillaMobTextures` (including `wither_skeleton.png`). Falls back to vanilla's canonical
/// 16×16 magenta/black missing texture if `mob_textures` is absent.
fn render_skull_icon_tile(
    skull_type: u16,
    mob_textures: Option<&VanillaMobTextures>,
    size: usize,
) -> Vec<u8> {
    let fallback;
    let tex: &RgbaTexture = match mob_textures.and_then(|m| m.get(skull_mob_key(skull_type))) {
        Some(t) if t.width >= 32 && t.height >= 16 => t,
        _ => {
            fallback = crate::vanilla_missing_texture();
            &fallback
        }
    };

    render_head_tile(tex, size)
}

/// Reserved atlas tail for server inventory icons. Never changes the UVs of live static tiles.
pub const HEAD_TILES: u32 = 128;

pub fn head_tile_origin(width: u32, height: u32, index: u32) -> Option<(u32,u32)> {
    let n = BLOCK_ICON_TILE_SIZE;
    let cols = width / n;
    if index >= HEAD_TILES || cols == 0 { return None; }
    let slot = (cols * (height / n)).checked_sub(HEAD_TILES)? + index;
    Some((slot % cols * n, slot / cols * n))
}

pub fn bake_player_head(skin: &[u8]) -> Option<Vec<u8>> {
    if skin.len() != 64 * 64 * 4 { return None; }
    let mut rgba = skin.to_vec();
    // Composite the outer skin layer over the corresponding head texels.
    for y in 0..16 {
        for x in 0..32 {
            let i = (64*y + x)*4;
            let j = i + 32*4;
            let alpha = rgba[j+3] as u32;
            for k in 0..3 {
                rgba[i+k] = ((rgba[j+k] as u32 * alpha + rgba[i+k] as u32 * (255-alpha) + 127)/255) as u8;
            }
        }
    }
    let tex = RgbaTexture { width:64, height:64, rgba };
    Some(render_head_tile(&tex, BLOCK_ICON_TILE_SIZE as usize))
}

fn render_head_tile(tex: &RgbaTexture, size: usize) -> Vec<u8> {
    let tw = tex.width as f32;
    let th = tex.height as f32;

    // Vanilla 1.8.9 `models/item/skull_*.json` display.gui scale [0.7, 0.7, 0.7]
    let mut display = ItemCameraTransforms::DEFAULT;
    display.gui = ItemTransformVec3f::from_json_values([0.0, 0.0, 0.0], [0.0; 3], [0.7, 0.7, 0.7]);
    let mv = build_gui_modelview(&display, true, false);
    let slot_scale = size as f32 / 16.0;

    // 8×8×8 head scaled to full unit box [0..1]^3 (display.gui scales to 0.75).
    // Front face on NORTH (-Z, right-front), right side of head on EAST (+X, left-front), top on UP (+Y).
    let faces: [([[f32; 3]; 4], [[f32; 2]; 4], [f32; 3]); 3] = [
        // UP (+Y): head top [8..16, 0..8]
        (
            [[0.0, 1.0, 0.0], [0.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 0.0]],
            [
                [16.0 / tw, 8.0 / th],
                [16.0 / tw, 0.0 / th],
                [8.0 / tw, 0.0 / th],
                [8.0 / tw, 8.0 / th],
            ],
            [0.0, 1.0, 0.0],
        ),
        // NORTH (-Z, right-front): head front face [8..16, 8..16]
        (
            [[1.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            [
                [8.0 / tw, 8.0 / th],
                [8.0 / tw, 16.0 / th],
                [16.0 / tw, 16.0 / th],
                [16.0 / tw, 8.0 / th],
            ],
            [0.0, 0.0, -1.0],
        ),
        // EAST (+X, left-front): head right side [0..8, 8..16]
        (
            [[1.0, 1.0, 1.0], [1.0, 0.0, 1.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
            [
                [0.0 / tw, 8.0 / th],
                [0.0 / tw, 16.0 / th],
                [8.0 / tw, 16.0 / th],
                [8.0 / tw, 8.0 / th],
            ],
            [1.0, 0.0, 0.0],
        ),
    ];

    let mut buf = GuiRasterBuffer::new(size);
    for (corners, uvs, normal) in faces {
        let mut pts = [[0.0f32; 3]; 4];
        for i in 0..4 {
            let p = mv.transform_point(corners[i]);
            pts[i] = [p[0] * slot_scale, p[1] * slot_scale, p[2]];
        }
        let shade = gui_diffuse_lighting(mv.transform_normal(normal));
        buf.raster_tri_rgba(pts[0], uvs[0], pts[1], uvs[1], pts[2], uvs[2], tex, shade, false);
        buf.raster_tri_rgba(pts[0], uvs[0], pts[2], uvs[2], pts[3], uvs[3], tex, shade, false);
    }
    buf.into_rgba8()
}

/// Rasterize a vanilla 1.8.9 `ModelChest` (`chestBelow`, `chestLid`, `chestKnob`) using the real
/// `64×64` entity texture (`textures/entity/chest/{normal,trapped,ender}.png`).
fn render_chest_icon_tile(tex: &RgbaTexture, size: usize) -> Vec<u8> {
    let tw = tex.width as f32;
    let th = tex.height as f32;
    let mv = build_gui_modelview(&ItemCameraTransforms::DEFAULT, true, false);
    let slot_scale = size as f32 / 16.0;
    let mut buf = GuiRasterBuffer::new(size);

    let mut draw_box = |from: [f32; 3], to: [f32; 3], top_uv: [f32; 4], front_uv: [f32; 4], right_uv: [f32; 4]| {
        let [x0, y0, z0] = [from[0] / 16.0, from[1] / 16.0, from[2] / 16.0];
        let [x1, y1, z1] = [to[0] / 16.0, to[1] / 16.0, to[2] / 16.0];
        let uv_quad = |u: [f32; 4]| {
            [
                [u[0] / tw, u[1] / th],
                [u[0] / tw, u[3] / th],
                [u[2] / tw, u[3] / th],
                [u[2] / tw, u[1] / th],
            ]
        };
        let faces: [([[f32; 3]; 4], [[f32; 2]; 4], [f32; 3]); 3] = [
            // UP (+Y)
            ([[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], uv_quad(top_uv), [0.0, 1.0, 0.0]),
            // NORTH (-Z, right-front facing viewer in GUI)
            ([[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]], uv_quad(front_uv), [0.0, 0.0, -1.0]),
            // EAST (+X, left-front facing viewer in GUI)
            ([[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]], uv_quad(right_uv), [1.0, 0.0, 0.0]),
        ];
        for (corners, uvs, normal) in faces {
            let mut pts = [[0.0f32; 3]; 4];
            for i in 0..4 {
                let p = mv.transform_point(corners[i]);
                pts[i] = [p[0] * slot_scale, p[1] * slot_scale, p[2]];
            }
            let shade = gui_diffuse_lighting(mv.transform_normal(normal));
            buf.raster_tri_rgba(pts[0], uvs[0], pts[1], uvs[1], pts[2], uvs[2], tex, shade, false);
            buf.raster_tri_rgba(pts[0], uvs[0], pts[2], uvs[2], pts[3], uvs[3], tex, shade, false);
        }
    };

    // `ModelChest.java`: chestBelow (14×10×14), chestLid (14×5×14), chestKnob (2×4×1)
    draw_box([1.0, 0.0, 1.0], [15.0, 10.0, 15.0], [14.0, 19.0, 28.0, 33.0], [14.0, 33.0, 28.0, 43.0], [0.0, 33.0, 14.0, 43.0]);
    draw_box([1.0, 9.0, 1.0], [15.0, 14.0, 15.0], [14.0, 0.0, 28.0, 14.0], [14.0, 14.0, 28.0, 19.0], [0.0, 14.0, 14.0, 19.0]);
    draw_box([7.0, 7.0, 0.0], [9.0, 11.0, 1.0], [1.0, 0.0, 3.0, 1.0], [1.0, 1.0, 3.0, 5.0], [0.0, 1.0, 1.0, 5.0]);
    buf.into_rgba8()
}

/// Render a crisp 1-to-1 vanilla 1.8.9 3D upright `ModelBanner` GUI icon for base dye color
/// `dye_damage` (`0..=15`) using:
/// - `models/item/banner.json` (`gui: rotation [0, -65, 0], translation [0, -3, 0], scale [0.85, 0.85, 0.85]`)
/// - `RenderItem.setupGuiTransform` + `RenderItem.renderItem` (`isBuiltInRenderer = true`)
/// - `TileEntityItemStackRenderer.renderByItem` -> `TileEntityBannerRenderer.renderTileEntityAt`
///   (`T(0.5, 0.75 * 2/3, 0.5) * S(2/3, -2/3, -2/3)`)
/// - `ModelBanner.java` (`bannerSlate` tinted with exact `ItemDye.dyeColors[dye_damage & 15]`,
///   untinted oak `bannerStand` pole & `bannerTop` crossbar from `textures/entity/banner_base.png`).
pub fn render_banner_icon_tile(
    dye_damage: u16,
    banner_base_tex: Option<&RgbaTexture>,
    size: usize,
) -> Vec<u8> {
    let fallback;
    let tex: &RgbaTexture = match banner_base_tex {
        Some(t) if t.width > 0 && t.height > 0 && !t.rgba.is_empty() => t,
        _ => {
            fallback = crate::vanilla_missing_texture();
            &fallback
        }
    };

    // Exact `ModelBanner` logical texture space (`textureWidth = 64`, `textureHeight = 64`),
    // so both standard 64×64 and HD resource-pack `banner_base.png` sheets sample full UVs.
    let tw = 64.0_f32;
    let th = 64.0_f32;
    let cloth_tint = banner_dye_rgb(dye_damage);

    // Exact `assets/minecraft/models/item/banner.json` display.gui transform.
    let mut display = ItemCameraTransforms::DEFAULT;
    display.gui = ItemTransformVec3f::from_json_values(
        [0.0, -65.0, 0.0],
        [0.0, -3.0, 0.0],
        [0.85, 0.85, 0.85],
    );
    let mv_item = build_gui_modelview(&display, true, true);

    // Exact `TileEntityBannerRenderer.renderTileEntityAt` (world == null -> standing, yaw = 0).
    const SIGN_BANNER_SCALE: f32 = 2.0 / 3.0;
    let mv_banner = mv_item
        .translate(0.5, 0.75 * SIGN_BANNER_SCALE, 0.5)
        .scale(SIGN_BANNER_SCALE, -SIGN_BANNER_SCALE, -SIGN_BANNER_SCALE);

    // Exact `ModelBanner.renderBanner()`: `bannerSlate.rotationPointY = -32.0F` and static
    // `TileEntityBannerRenderer` rest hang angle `(-0.0125 + 0.01 * cos(0)) * PI = -0.45 deg`.
    let mv_slate = mv_banner
        .translate(0.0, -32.0 * 0.0625, 0.0)
        .rotate_x(-0.45);

    let slot_scale = size as f32 / 16.0;
    let mut buf = GuiRasterBuffer::new(size);

    // Exact `ModelBox.java` + `TexturedQuad.java` 6-face box rasterizer (model units * 0.0625).
    let mut draw_model_box = |box_mv: Mat4,
                              tex_u: f32,
                              tex_v: f32,
                              x0: f32,
                              y0: f32,
                              z0: f32,
                              dx: f32,
                              dy: f32,
                              dz: f32,
                              tint: [f32; 3]| {
        const S: f32 = 0.0625;
        let x1 = x0 + dx;
        let y1 = y0 + dy;
        let z1 = z0 + dz;

        let v0 = [x0 * S, y0 * S, z0 * S];
        let v1 = [x1 * S, y0 * S, z0 * S];
        let v2 = [x1 * S, y1 * S, z0 * S];
        let v3 = [x0 * S, y1 * S, z0 * S];
        let v4 = [x0 * S, y0 * S, z1 * S];
        let v5 = [x1 * S, y0 * S, z1 * S];
        let v6 = [x1 * S, y1 * S, z1 * S];
        let v7 = [x0 * S, y1 * S, z1 * S];

        // TexturedQuad(verts, u0, v0, u1, v1):
        // v[0]=(u1,v0), v[1]=(u0,v0), v[2]=(u0,v1), v[3]=(u1,v1).
        let tq_uv = |u0: f32, v0: f32, u1: f32, v1: f32| -> [[f32; 2]; 4] {
            [
                [u1 / tw, v0 / th],
                [u0 / tw, v0 / th],
                [u0 / tw, v1 / th],
                [u1 / tw, v1 / th],
            ]
        };

        let quads: [([[f32; 3]; 4], [[f32; 2]; 4], [f32; 3]); 6] = [
            // quadList[0]: +X
            (
                [v5, v1, v2, v6],
                tq_uv(tex_u + dz + dx, tex_v + dz, tex_u + dz + dx + dz, tex_v + dz + dy),
                [1.0, 0.0, 0.0],
            ),
            // quadList[1]: -X
            (
                [v0, v4, v7, v3],
                tq_uv(tex_u, tex_v + dz, tex_u + dz, tex_v + dz + dy),
                [-1.0, 0.0, 0.0],
            ),
            // quadList[2]: -Y (top in world after S(s, -s, -s))
            (
                [v5, v4, v0, v1],
                tq_uv(tex_u + dz, tex_v, tex_u + dz + dx, tex_v + dz),
                [0.0, -1.0, 0.0],
            ),
            // quadList[3]: +Y (bottom in world after S(s, -s, -s))
            (
                [v2, v3, v7, v6],
                tq_uv(tex_u + dz + dx, tex_v + dz, tex_u + dz + dx + dx, tex_v),
                [0.0, 1.0, 0.0],
            ),
            // quadList[4]: -Z (front face of banner in world after S(s, -s, -s))
            (
                [v1, v0, v3, v2],
                tq_uv(tex_u + dz, tex_v + dz, tex_u + dz + dx, tex_v + dz + dy),
                [0.0, 0.0, -1.0],
            ),
            // quadList[5]: +Z (back face of banner in world)
            (
                [v4, v5, v6, v7],
                tq_uv(
                    tex_u + dz + dx + dz,
                    tex_v + dz,
                    tex_u + dz + dx + dz + dx,
                    tex_v + dz + dy,
                ),
                [0.0, 0.0, 1.0],
            ),
        ];

        for (corners, uvs, normal) in quads {
            let mut pts = [[0.0f32; 3]; 4];
            for i in 0..4 {
                let p = box_mv.transform_point(corners[i]);
                pts[i] = [p[0] * slot_scale, p[1] * slot_scale, p[2]];
            }
            let shade = gui_diffuse_lighting(box_mv.transform_normal(normal));
            buf.raster_tri_rgba_tinted(
                pts[0], uvs[0], pts[1], uvs[1], pts[2], uvs[2], tex, tint, shade, false,
            );
            buf.raster_tri_rgba_tinted(
                pts[0], uvs[0], pts[2], uvs[2], pts[3], uvs[3], tex, tint, shade, false,
            );
        }
    };

    // Exact `ModelBanner.java:11-16`:
    // 1. bannerSlate: tex(0, 0), addBox(-10, 0, -2, 20, 40, 1) tinted by `ItemDye.dyeColors[meta]`
    draw_model_box(mv_slate, 0.0, 0.0, -10.0, 0.0, -2.0, 20.0, 40.0, 1.0, cloth_tint);
    // 2. bannerStand: tex(44, 0), addBox(-1, -30, -1, 2, 42, 2), untinted oak wood
    draw_model_box(mv_banner, 44.0, 0.0, -1.0, -30.0, -1.0, 2.0, 42.0, 2.0, [1.0, 1.0, 1.0]);
    // 3. bannerTop: tex(0, 42), addBox(-10, -32, -1, 20, 2, 2), untinted oak wood
    draw_model_box(mv_banner, 0.0, 42.0, -10.0, -32.0, -1.0, 20.0, 2.0, 2.0, [1.0, 1.0, 1.0]);

    buf.into_rgba8()
}

/// Render a single `BlockIconEntry` tile through the real `ResolvedModel` -> `bake_model` ->
/// `RenderItem` GUI rasterizer pipeline.
fn render_icon_tile(
    block_atlas: &BlockAtlas,
    raw_entry: &BlockIconEntry<'_>,
    mob_textures: Option<&VanillaMobTextures>,
    size: usize,
) -> Vec<u8> {
    let entry = normalize_entry(raw_entry);
    if entry.shape == BlockIconShape::Skull {
        return render_skull_icon_tile(entry.damage, mob_textures, size);
    }
    if entry.shape == BlockIconShape::Banner {
        return render_banner_icon_tile(entry.damage, None, size);
    }

    let (resolved, display) = build_entry_model(&entry);
    let quads = bake_model(&resolved, &VariantModel::identity(&resolved.name));
    let chest_tint = match entry.item_id {
        130 => [0.46, 0.72, 0.72],
        146 => [0.95, 0.72, 0.42],
        _ => [0.92, 0.76, 0.46],
    };

    render_baked_quads_with_tints(
        &quads,
        &display,
        true,
        block_atlas,
        |tint_idx| match tint_idx {
            0 => entry.top_tint,
            1 => entry.side_tint,
            2 => entry.side_overlay_tint,
            3 => chest_tint,
            _ => [1.0, 1.0, 1.0],
        },
        size,
    )
}

/// Build a packed GPU-ready 3D isometric block icon atlas from `block_atlas` and `entries`.
///
/// Automatically includes 3D isometric 8×8×8 skull icons for `(144, 0..=4)` and `(397, 0..=4)`
/// when baking a full catalog (`entries.len() >= 10`).
#[cfg(test)]
fn build_block_icon_atlas(
    block_atlas: &BlockAtlas,
    entries: &[BlockIconEntry<'_>],
) -> BlockIconAtlas {
    build_block_icon_atlas_with_mobs(block_atlas, entries, None)
}

/// Build a packed GPU-ready 3D isometric block icon atlas using optional [`VanillaMobTextures`]
/// for exact vanilla 1.8.9 3D mob/player skull icons (`144` / `397`, damage `0..=4`).
pub fn build_block_icon_atlas_with_mobs(
    block_atlas: &BlockAtlas,
    entries: &[BlockIconEntry<'_>],
    mob_textures: Option<&VanillaMobTextures>,
) -> BlockIconAtlas {
    if entries.is_empty() {
        return BlockIconAtlas::empty();
    }

    let all_entries = collect_entries_with_skulls_and_banners(entries);
    pack_icon_tiles(&all_entries, |entry, tile_size| {
        render_icon_tile(block_atlas, entry, mob_textures, tile_size)
    })
}

/// Build a packed GPU-ready 3D isometric block icon atlas directly from the real JSON models in
/// [`VanillaAssets`] (`assets/minecraft/models/item/*.json` -> `models/block/*.json`), falling
/// back to [`render_icon_tile`] for `builtin/entity` tile-entity renderers (chests & skulls) or
/// non-standard block IDs without an item model JSON.
pub fn build_block_icon_atlas_from_models(
    assets: &mut VanillaAssets,
    block_atlas: &BlockAtlas,
    mob_textures: Option<&VanillaMobTextures>,
    entries: &[BlockIconEntry<'_>],
) -> BlockIconAtlas {
    if entries.is_empty() {
        return BlockIconAtlas::empty();
    }

    let all_entries = collect_entries_with_skulls_and_banners(entries);
    // Load real 64×64 entity chest & banner textures (`TileEntityItemStackRenderer.java:25-60`)
    let chest_normal = assets
        .load_rgba_texture("assets/minecraft/textures/entity/chest/normal.png")
        .ok();
    let chest_trapped = assets
        .load_rgba_texture("assets/minecraft/textures/entity/chest/trapped.png")
        .ok();
    let chest_ender = assets
        .load_rgba_texture("assets/minecraft/textures/entity/chest/ender.png")
        .ok();
    let banner_base = assets
        .load_rgba_texture("assets/minecraft/textures/entity/banner_base.png")
        .ok();
    let mut resolver = assets.model_resolver();

    pack_icon_tiles(&all_entries, |entry, tile_size| {
        if matches!(entry.item_id, 144 | 397) || entry.shape == BlockIconShape::Skull {
            return render_skull_icon_tile(entry.damage, mob_textures, tile_size);
        }
        if matches!(entry.item_id, 176 | 177 | 425) || entry.shape == BlockIconShape::Banner {
            return render_banner_icon_tile(entry.damage, banner_base.as_ref(), tile_size);
        }
        if matches!(entry.item_id, 54 | 130 | 146) {
            let tex = match entry.item_id {
                130 => chest_ender.as_ref(),
                146 => chest_trapped.as_ref(),
                _ => chest_normal.as_ref(),
            };
            if let Some(t) = tex
                && t.width >= 64
                && t.height >= 64
            {
                return render_chest_icon_tile(t, tile_size);
            }
        }
        if let Some(model_name) = vanilla_item_model_name(entry.item_id, entry.damage) {
            if let Ok(resolved_item) = resolver.resolve_item_model(model_name) {
                if !resolved_item.is_built_in_renderer && !resolved_item.model.elements.is_empty() {
                    // Use top_tint (or side_tint if top_tint is white) for vanilla `tintindex == 0`
                    // (grass_top, grass_side_overlay, leaves_*).
                    let tint = if entry.top_tint != [1.0, 1.0, 1.0] {
                        entry.top_tint
                    } else {
                        entry.side_tint
                    };
                    return render_resolved_item_into_gui(
                        &resolved_item,
                        block_atlas,
                        tint,
                        tile_size,
                    );
                }
            }
        }
        render_icon_tile(block_atlas, entry, mob_textures, tile_size)
    })
}

fn collect_entries_with_skulls_and_banners<'a>(
    entries: &[BlockIconEntry<'a>],
) -> Vec<BlockIconEntry<'a>> {
    let mut all_entries: Vec<BlockIconEntry<'a>> = entries.to_vec();
    if entries.len() >= 10 {
        for item_id in [144u16, 397u16] {
            for dmg in 0u16..=4u16 {
                if !all_entries
                    .iter()
                    .any(|e| e.item_id == item_id && e.damage == dmg)
                {
                    all_entries.push(BlockIconEntry {
                        item_id,
                        damage: dmg,
                        shape: BlockIconShape::Skull,
                        top_tex: "",
                        left_tex: "",
                        right_tex: "",
                        side_overlay_tex: None,
                        top_tint: [1.0, 1.0, 1.0],
                        side_tint: [1.0, 1.0, 1.0],
                        side_overlay_tint: [1.0, 1.0, 1.0],
                    });
                }
            }
        }
        for dmg in 0u16..=15u16 {
            if !all_entries
                .iter()
                .any(|e| e.item_id == 425 && e.damage == dmg)
            {
                all_entries.push(BlockIconEntry {
                    item_id: 425,
                    damage: dmg,
                    shape: BlockIconShape::Banner,
                    top_tex: "",
                    left_tex: "",
                    right_tex: "",
                    side_overlay_tex: None,
                    top_tint: [1.0, 1.0, 1.0],
                    side_tint: [1.0, 1.0, 1.0],
                    side_overlay_tint: [1.0, 1.0, 1.0],
                });
            }
        }
    }
    all_entries
}

fn pack_icon_tiles<'a, F>(all_entries: &[BlockIconEntry<'a>], mut render_fn: F) -> BlockIconAtlas
where
    F: FnMut(&BlockIconEntry<'a>, usize) -> Vec<u8>,
{
    let tile_size = BLOCK_ICON_TILE_SIZE;
    let cols = (all_entries.len() as f32).sqrt().ceil().max(1.0) as u32;
    let rows = (all_entries.len() as u32).div_ceil(cols);
    let atlas_w = (cols * tile_size).next_power_of_two();
    let atlas_h = (rows * tile_size).next_power_of_two()
        .max((rows + HEAD_TILES.div_ceil(atlas_w / tile_size)) * tile_size);
    let mut atlas_rgba = vec![0u8; (atlas_w * atlas_h * 4) as usize];
    let mut uvs = HashMap::with_capacity(all_entries.len());
    let mut named_uvs = HashMap::new();

    let inv_w = 1.0 / atlas_w as f32;
    let inv_h = 1.0 / atlas_h as f32;

    for (idx, entry) in all_entries.iter().enumerate() {
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let ox = col * tile_size;
        let oy = row * tile_size;

        let tile_rgba = render_fn(entry, tile_size as usize);
        for y in 0..tile_size {
            let src_off = (y * tile_size * 4) as usize;
            let dst_off = (((oy + y) * atlas_w + ox) * 4) as usize;
            let row_bytes = (tile_size * 4) as usize;
            atlas_rgba[dst_off..dst_off + row_bytes]
                .copy_from_slice(&tile_rgba[src_off..src_off + row_bytes]);
        }

        let u0 = ox as f32 * inv_w;
        let v0 = oy as f32 * inv_h;
        let u1 = (ox + tile_size) as f32 * inv_w;
        let v1 = (oy + tile_size) as f32 * inv_h;
        let rect = [u0, v0, u1, v1];
        uvs.insert((entry.item_id, entry.damage), rect);

        if matches!(entry.item_id, 176 | 177 | 425) || entry.shape == BlockIconShape::Banner {
            let dmg = entry.damage & 15;
            named_uvs.insert(banner_icon_key(dmg).to_owned(), rect);
            if entry.item_id == 425 {
                uvs.entry((176, dmg)).or_insert(rect);
                uvs.entry((177, dmg)).or_insert(rect);
            }
        } else if matches!(entry.item_id, 144 | 397) {
            let key = match entry.damage {
                1 => "skull_wither",
                2 => "skull_zombie",
                3 => "skull_char",
                4 => "skull_creeper",
                _ => "skull_skeleton",
            };
            named_uvs.entry(key.to_owned()).or_insert(rect);
        } else if matches!(entry.item_id, 54 | 130 | 146) {
            let key = match entry.item_id {
                130 => "ender_chest",
                146 => "trapped_chest",
                _ => "chest",
            };
            named_uvs.entry(key.to_owned()).or_insert(rect);
        }
    }

    BlockIconAtlas {
        texture: RgbaTexture {
            width: atlas_w,
            height: atlas_h,
            rgba: atlas_rgba,
        },
        uvs,
        named_uvs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VanillaAssets;
    use std::path::Path;

    fn vanilla_jar() -> Option<&'static Path> {
        let p = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if p.exists() { Some(p) } else { None }
    }

    fn count_opaque(rgba: &[u8]) -> usize {
        rgba.chunks_exact(4).filter(|px| px[3] > 200).count()
    }

    #[test]
    fn isometric_cube_has_distinct_shaded_faces() {
        let Some(jar_path) = vanilla_jar() else {
            return;
        };
        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let block_atlas = assets.build_block_atlas().expect("block atlas");
        let entries = [BlockIconEntry {
            item_id: 2,
            damage: 0,
            shape: BlockIconShape::Cube,
            top_tex: "grass_top",
            left_tex: "grass_side",
            right_tex: "grass_side",
            side_overlay_tex: Some("grass_side_overlay"),
            top_tint: [0x7C as f32 / 255.0, 0xBD as f32 / 255.0, 0x6B as f32 / 255.0],
            side_tint: [1.0, 1.0, 1.0],
            side_overlay_tint: [0x7C as f32 / 255.0, 0xBD as f32 / 255.0, 0x6B as f32 / 255.0],
        }];
        let icon_atlas = build_block_icon_atlas(&block_atlas, &entries);
        assert!(icon_atlas.get(2, 0).is_some());
        let opaque_pixels = count_opaque(&icon_atlas.texture.rgba);
        assert!(
            opaque_pixels > 1600,
            "isometric grass cube should cover >1600 pixels of a 64x64 tile, got {opaque_pixels}"
        );

        // Verify RenderHelper.enableGUIStandardItemLighting() produces Top > Left (EAST) > Right (NORTH)
        let mv = build_gui_modelview(&ItemCameraTransforms::DEFAULT, true, false);
        let top_shade = gui_diffuse_lighting(mv.transform_normal([0.0, 1.0, 0.0]));
        let left_shade = gui_diffuse_lighting(mv.transform_normal([1.0, 0.0, 0.0]));
        let right_shade = gui_diffuse_lighting(mv.transform_normal([0.0, 0.0, -1.0]));
        assert!(
            top_shade > left_shade && left_shade > right_shade,
            "expected top ({top_shade}) > left ({left_shade}) > right ({right_shade})"
        );
    }

    #[test]
    fn end_portal_frame_has_no_transparent_horizontal_gap_between_lid_and_walls() {
        let Some(jar_path) = vanilla_jar() else {
            return;
        };
        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let block_atlas = assets.build_block_atlas().expect("block atlas");

        // Even when a caller passes shape = Cube (legacy item_icons.rs), item_id 120 MUST render
        // as 13/16 height with side UV [0, 3, 16, 16] matching `end_portal_frame_empty.json`.
        let epf_entry = BlockIconEntry {
            item_id: 120,
            damage: 0,
            shape: BlockIconShape::Cube,
            top_tex: "endframe_top",
            left_tex: "endframe_side",
            right_tex: "endframe_side",
            side_overlay_tex: None,
            top_tint: [1.0, 1.0, 1.0],
            side_tint: [1.0, 1.0, 1.0],
            side_overlay_tint: [1.0, 1.0, 1.0],
        };

        let tile_entry = render_icon_tile(&block_atlas, &epf_entry, None, 64);

        // Also render directly from the actual `assets/minecraft/models/item/end_portal_frame.json`
        let resolved_item = assets
            .model_resolver()
            .resolve_item_model("end_portal_frame")
            .expect("resolve end_portal_frame");
        let tile_json = render_resolved_item_into_gui(&resolved_item, &block_atlas, [1.0; 3], 64);

        // Both paths must be pixel-for-pixel identical!
        assert_eq!(
            tile_entry, tile_json,
            "End Portal Frame icon must match models/item/end_portal_frame.json pixel-for-pixel"
        );

        // Verify ZERO interior transparent gap in EVERY vertical column of the 64x64 tile:
        // once a column enters the opaque End Portal Frame silhouette, it must NOT drop to
        // alpha == 0 and then reappear below (which was the floating top lid bug!).
        let mut opaque_columns = 0usize;
        for x in 0..64usize {
            let mut seen_opaque = false;
            let mut seen_gap_after_opaque = false;
            for y in 0..64usize {
                let alpha = tile_entry[(y * 64 + x) * 4 + 3];
                if alpha > 200 {
                    assert!(
                        !seen_gap_after_opaque,
                        "End Portal Frame (120:0) has floating-lid transparent gap at column x={x}, row y={y}"
                    );
                    seen_opaque = true;
                } else if seen_opaque {
                    seen_gap_after_opaque = true;
                }
            }
            if seen_opaque {
                opaque_columns += 1;
            }
        }
        assert!(
            opaque_columns >= 45,
            "expected End Portal Frame to span >=45 columns of 64x64 tile, got {opaque_columns}"
        );

        // End Portal Frame (13/16 tall) must have strictly fewer opaque pixels than a full 16/16 cube!
        let stone_entry = BlockIconEntry {
            item_id: 1,
            damage: 0,
            shape: BlockIconShape::Cube,
            top_tex: "stone",
            left_tex: "stone",
            right_tex: "stone",
            side_overlay_tex: None,
            top_tint: [1.0, 1.0, 1.0],
            side_tint: [1.0, 1.0, 1.0],
            side_overlay_tint: [1.0, 1.0, 1.0],
        };
        let stone_tile = render_icon_tile(&block_atlas, &stone_entry, None, 64);
        assert!(
            count_opaque(&tile_entry) < count_opaque(&stone_tile),
            "13/16 End Portal Frame ({}) must have smaller silhouette than 16/16 cube ({})",
            count_opaque(&tile_entry),
            count_opaque(&stone_tile)
        );
    }

    #[test]
    fn non_full_cube_blocks_have_accurate_vanilla_silhouettes() {
        let Some(jar_path) = vanilla_jar() else {
            return;
        };
        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let block_atlas = assets.build_block_atlas().expect("block atlas");

        let make = |id: u16, shape: BlockIconShape, top: &'static str, side: &'static str| {
            BlockIconEntry {
                item_id: id,
                damage: 0,
                shape,
                top_tex: top,
                left_tex: side,
                right_tex: side,
                side_overlay_tex: None,
                top_tint: [1.0, 1.0, 1.0],
                side_tint: [1.0, 1.0, 1.0],
                side_overlay_tint: [1.0, 1.0, 1.0],
            }
        };

        let cube_px = count_opaque(&render_icon_tile(
            &block_atlas,
            &make(1, BlockIconShape::Cube, "stone", "stone"),
            None,
            64,
        ));
        let slab_px = count_opaque(&render_icon_tile(
            &block_atlas,
            &make(44, BlockIconShape::Slab, "stone_slab_top", "stone_slab_side"),
            None,
            64,
        ));
        let stairs_px = count_opaque(&render_icon_tile(
            &block_atlas,
            &make(53, BlockIconShape::Stairs, "planks_oak", "planks_oak"),
            None,
            64,
        ));
        let ench_tile = render_icon_tile(
            &block_atlas,
            &make(116, BlockIconShape::Cube, "enchanting_table_top", "enchanting_table_side"),
            None,
            64,
        );
        let ench_px = count_opaque(&ench_tile);
        let daylight_px = count_opaque(&render_icon_tile(
            &block_atlas,
            &make(151, BlockIconShape::Cube, "daylight_detector_top", "daylight_detector_side"),
            None,
            64,
        ));
        let carpet_px = count_opaque(&render_icon_tile(
            &block_atlas,
            &make(171, BlockIconShape::ThinPlate, "wool_colored_white", "wool_colored_white"),
            None,
            64,
        ));
        let egg_px = count_opaque(&render_icon_tile(
            &block_atlas,
            &make(122, BlockIconShape::Cube, "dragon_egg", "dragon_egg"),
            None,
            64,
        ));

        // Every non-full-cube block must have a distinctly smaller silhouette than a 16/16 cube
        assert!(slab_px > 1000 && slab_px < cube_px, "slab={slab_px}, cube={cube_px}");
        assert!(stairs_px > slab_px && stairs_px < cube_px, "stairs={stairs_px}, slab={slab_px}, cube={cube_px}");
        assert!(ench_px > slab_px && ench_px < cube_px, "ench={ench_px}, slab={slab_px}, cube={cube_px}");
        assert!(daylight_px > carpet_px && daylight_px < slab_px, "daylight={daylight_px}, carpet={carpet_px}, slab={slab_px}");
        assert!(carpet_px > 500 && carpet_px < daylight_px, "carpet={carpet_px}, daylight={daylight_px}");
        assert!(egg_px > 800 && egg_px < cube_px, "dragon_egg={egg_px}, cube={cube_px}");

        // Enchanting table (116:0) must ALSO have ZERO floating-lid gap!
        for x in 0..64usize {
            let mut seen_opaque = false;
            let mut seen_gap = false;
            for y in 0..64usize {
                let a = ench_tile[(y * 64 + x) * 4 + 3];
                if a > 200 {
                    assert!(!seen_gap, "Enchanting Table (116:0) has floating-lid gap at x={x}, y={y}");
                    seen_opaque = true;
                } else if seen_opaque {
                    seen_gap = true;
                }
            }
        }

        // Verify `build_block_icon_atlas_from_models` works cleanly on all key non-cube blocks
        let entries = [
            make(120, BlockIconShape::Cube, "endframe_top", "endframe_side"),
            make(116, BlockIconShape::Cube, "enchanting_table_top", "enchanting_table_side"),
            make(44, BlockIconShape::Slab, "stone_slab_top", "stone_slab_side"),
            make(53, BlockIconShape::Stairs, "planks_oak", "planks_oak"),
            make(85, BlockIconShape::Fence, "planks_oak", "planks_oak"),
            make(138, BlockIconShape::Beacon, "glass", "glass"),
            make(165, BlockIconShape::Slime, "slime", "slime"),
            make(145, BlockIconShape::Anvil, "anvil_top_damaged_0", "anvil_base"),
            make(151, BlockIconShape::DaylightDetector, "daylight_detector_top", "daylight_detector_side"),
            make(122, BlockIconShape::DragonEgg, "dragon_egg", "dragon_egg"),
        ];
        let model_atlas = build_block_icon_atlas_from_models(&mut assets, &block_atlas, None, &entries);
        for e in &entries {
            assert!(
                model_atlas.get(e.item_id, e.damage).is_some(),
                "missing UV for ({}, {}) in model-backed icon atlas",
                e.item_id,
                e.damage
            );
        }
    }

    #[test]
    fn icons_64x64_include_distinct_skulls_pistons_furnace_and_special_shapes() {
        assert_eq!(BLOCK_ICON_TILE_SIZE, 64);
        let Some(jar_path) = vanilla_jar() else {
            return;
        };
        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let block_atlas = assets.build_block_atlas().expect("block atlas");
        let mob_textures = assets.load_mob_textures().expect("mob textures");

        let make_entry = |item_id: u16, damage: u16| BlockIconEntry {
            item_id,
            damage,
            shape: BlockIconShape::Cube,
            top_tex: "stone",
            left_tex: "stone",
            right_tex: "stone",
            side_overlay_tex: None,
            top_tint: [1.0, 1.0, 1.0],
            side_tint: [1.0, 1.0, 1.0],
            side_overlay_tint: [1.0, 1.0, 1.0],
        };

        // Sticky piston (29) vs Piston (33) must produce distinct rendered tiles!
        let sticky_px = render_icon_tile(&block_atlas, &make_entry(29, 0), Some(&mob_textures), 64);
        let normal_px = render_icon_tile(&block_atlas, &make_entry(33, 0), Some(&mob_textures), 64);
        assert_ne!(
            sticky_px, normal_px,
            "sticky piston must differ visually from normal piston"
        );

        // Furnace (61), Dispenser (23), Dropper (158) must show front face on NORTH
        let norm_furnace = normalize_entry(&make_entry(61, 0));
        assert_eq!(norm_furnace.left_tex, "furnace_front_off");
        assert_eq!(
            normalize_entry(&make_entry(23, 0)).left_tex,
            "dispenser_front_horizontal"
        );
        assert_eq!(
            normalize_entry(&make_entry(158, 0)).left_tex,
            "dropper_front_horizontal"
        );

        // All 5 skull variants (0..=4) render distinct 3D heads
        let skull_tiles: Vec<Vec<u8>> = (0..=4)
            .map(|dmg| render_skull_icon_tile(dmg, Some(&mob_textures), 64))
            .collect();
        for i in 0..5 {
            let opaque = count_opaque(&skull_tiles[i]);
            assert!(
                opaque > 800,
                "skull variant {i} should fill >800 px in 64x64 tile, got {opaque}"
            );
            for j in (i + 1)..5 {
                assert_ne!(
                    skull_tiles[i], skull_tiles[j],
                    "skull {i} and {j} must be distinct"
                );
            }
        }

        // Specialized shapes (chest, anvil, beacon, slime, daylight detector, trapdoor, fence gate, epf)
        let entries: Vec<BlockIconEntry<'_>> = [
            54, 130, 146, 145, 138, 165, 151, 96, 167, 107, 61, 23, 158, 29, 33, 120,
        ]
        .into_iter()
        .map(|id| make_entry(id, 0))
        .collect();
        let atlas = build_block_icon_atlas_with_mobs(&block_atlas, &entries, Some(&mob_textures));
        for dmg in 0..=4 {
            assert!(atlas.get(144, dmg).is_some(), "missing skull block (144, {dmg})");
            assert!(atlas.get(397, dmg).is_some(), "missing skull item (397, {dmg})");
        }
    }

    #[test]
    fn damaged_anvil_variants_use_distinct_damaged_top_textures() {
        let make_anvil = |damage: u16| BlockIconEntry {
            item_id: 145,
            damage,
            shape: BlockIconShape::Cube,
            top_tex: "anvil_top_damaged_0",
            left_tex: "anvil_base",
            right_tex: "anvil_base",
            side_overlay_tex: None,
            top_tint: [1.0, 1.0, 1.0],
            side_tint: [1.0, 1.0, 1.0],
            side_overlay_tint: [1.0, 1.0, 1.0],
        };

        assert_eq!(normalize_entry(&make_anvil(0)).top_tex, "anvil_top_damaged_0");
        assert_eq!(normalize_entry(&make_anvil(1)).top_tex, "anvil_top_damaged_1");
        assert_eq!(normalize_entry(&make_anvil(2)).top_tex, "anvil_top_damaged_2");
        assert_eq!(normalize_entry(&make_anvil(4)).top_tex, "anvil_top_damaged_1");
        assert_eq!(normalize_entry(&make_anvil(8)).top_tex, "anvil_top_damaged_2");

        let Some(jar_path) = vanilla_jar() else {
            return;
        };
        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let block_atlas = assets.build_block_atlas().expect("block atlas");

        let intact = render_icon_tile(&block_atlas, &make_anvil(0), None, 64);
        let slightly = render_icon_tile(&block_atlas, &make_anvil(1), None, 64);
        let very = render_icon_tile(&block_atlas, &make_anvil(2), None, 64);
        assert_ne!(intact, slightly, "145:1 slightly damaged anvil must differ from 145:0 intact");
        assert_ne!(intact, very, "145:2 very damaged anvil must differ from 145:0 intact");
        assert_ne!(slightly, very, "145:1 and 145:2 damaged anvils must differ from each other");
    }

    #[test]
    fn banners_3d_model_icons_render_all_16_dye_colors_with_upright_silhouette() {
        let Some(jar_path) = vanilla_jar() else {
            return;
        };
        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let block_atlas = assets.build_block_atlas().expect("block atlas");

        let dummy_entries: Vec<BlockIconEntry<'_>> = (1u16..=10)
            .map(|id| BlockIconEntry {
                item_id: id,
                damage: 0,
                shape: BlockIconShape::Cube,
                top_tex: "stone",
                left_tex: "stone",
                right_tex: "stone",
                side_overlay_tex: None,
                top_tint: [1.0, 1.0, 1.0],
                side_tint: [1.0, 1.0, 1.0],
                side_overlay_tint: [1.0, 1.0, 1.0],
            })
            .collect();

        let atlas = build_block_icon_atlas_from_models(&mut assets, &block_atlas, None, &dummy_entries);

        let extract_tile = |uv: [f32; 4]| -> Vec<u8> {
            let ox = (uv[0] * atlas.texture.width as f32).round() as u32;
            let oy = (uv[1] * atlas.texture.height as f32).round() as u32;
            let ts = BLOCK_ICON_TILE_SIZE;
            let mut out = Vec::with_capacity((ts * ts * 4) as usize);
            for y in 0..ts {
                let start = (((oy + y) * atlas.texture.width + ox) * 4) as usize;
                out.extend_from_slice(&atlas.texture.rgba[start..start + (ts * 4) as usize]);
            }
            out
        };

        let mut tiles: Vec<Vec<u8>> = Vec::with_capacity(16);
        for dmg in 0u16..=15 {
            let key = format!("item_banner_{dmg}");
            assert_eq!(banner_icon_key(dmg), key);
            let uv_named = atlas
                .get_named(&key)
                .unwrap_or_else(|| panic!("missing named banner icon '{key}' in BlockIconAtlas"));
            let uv_item = atlas
                .get(425, dmg)
                .unwrap_or_else(|| panic!("missing banner item UV (425, {dmg}) in BlockIconAtlas"));
            assert_eq!(uv_named, uv_item, "named key '{key}' must match (425, {dmg}) UV");
            assert_eq!(atlas.get(176, dmg), Some(uv_item));
            assert_eq!(atlas.get(177, dmg), Some(uv_item));

            let tile = extract_tile(uv_named);
            let opaque = count_opaque(&tile);
            assert!(
                opaque > 800,
                "3D banner '{key}' should cover >800 opaque pixels in 64x64 tile, got {opaque}"
            );

            // Verify upright banner bounding box (taller than wide, spanning both top & bottom halves).
            let mut min_x = 64usize;
            let mut max_x = 0usize;
            let mut min_y = 64usize;
            let mut max_y = 0usize;
            for y in 0..64usize {
                for x in 0..64usize {
                    if tile[(y * 64 + x) * 4 + 3] > 200 {
                        min_x = min_x.min(x);
                        max_x = max_x.max(x);
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                    }
                }
            }
            let span_w = max_x - min_x + 1;
            let span_h = max_y - min_y + 1;
            assert!(
                span_h > span_w && span_h >= 40,
                "3D banner '{key}' must be upright (height {span_h} > width {span_w}, min_y={min_y}..max_y={max_y})"
            );

            tiles.push(tile);
        }

        // All 16 dye colors must be pairwise visually distinct.
        for i in 0..16 {
            for j in (i + 1)..16 {
                assert_ne!(
                    tiles[i], tiles[j],
                    "item_banner_{i} and item_banner_{j} must render with distinct dye colors"
                );
            }
        }

        // Verify exact dye color dominance on cloth pixels (red=1, blue=4, black=0 vs white=15)
        // and untinted warm oak wood pixels on the bottom stand pole.
        let avg_rgb = |tile: &[u8]| -> [f32; 3] {
            let mut sum = [0.0f32; 3];
            let mut n = 0.0f32;
            for px in tile.chunks_exact(4) {
                if px[3] > 200 {
                    sum[0] += px[0] as f32;
                    sum[1] += px[1] as f32;
                    sum[2] += px[2] as f32;
                    n += 1.0;
                }
            }
            [sum[0] / n, sum[1] / n, sum[2] / n]
        };
        let black_avg = avg_rgb(&tiles[0]);
        let red_avg = avg_rgb(&tiles[1]);
        let blue_avg = avg_rgb(&tiles[4]);
        let white_avg = avg_rgb(&tiles[15]);
        assert!(
            red_avg[0] > red_avg[1] + 25.0 && red_avg[0] > red_avg[2] + 25.0,
            "red banner (1) must be strongly red-dominant, got {red_avg:?}"
        );
        assert!(
            blue_avg[2] > blue_avg[0] + 25.0 && blue_avg[2] > blue_avg[1] + 15.0,
            "blue banner (4) must be strongly blue-dominant, got {blue_avg:?}"
        );
        assert!(
            white_avg[0] > black_avg[0] + 80.0 && white_avg[2] > black_avg[2] + 80.0,
            "white banner (15) {white_avg:?} must be much brighter than black banner (0) {black_avg:?}"
        );

        // Verify the lower stand pole (bottom 6 opaque rows) on Blue banner (4) has untinted oak wood (R > B).
        let blue_tile = &tiles[4];
        let mut pole_wood_pixels = 0usize;
        for y in 52..64usize {
            for x in 0..64usize {
                let idx = (y * 64 + x) * 4;
                if blue_tile[idx + 3] > 200 && blue_tile[idx] > blue_tile[idx + 2] + 10 {
                    pole_wood_pixels += 1;
                }
            }
        }
        assert!(
            pole_wood_pixels > 0,
            "blue banner bottom stand pole must render untinted warm oak wood from banner_base.png"
        );
    }
}
