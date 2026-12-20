//! Exact Minecraft 1.8.9 map decoding & first-person map rendering, posed 3D armor stand
//! geometry, and dual-pass enchantment glint UV transforms.
//!
//! All palettes, shade math, packet sub-rectangle unpacking, model box coordinates, UV maps,
//! transforms, and glint scroll periods follow the decompiled vanilla Minecraft 1.8.9 client:
//! - `net.minecraft.block.material.MapColor`
//! - `net.minecraft.world.storage.MapData`
//! - `net.minecraft.network.play.server.S34PacketMaps`
//! - `net.minecraft.client.gui.MapItemRenderer`
//! - `net.minecraft.client.renderer.ItemRenderer` (`getMapAngleFromPitch`, `renderItemMap`)
//! - `net.minecraft.entity.item.EntityArmorStand`
//! - `net.minecraft.client.model.ModelArmorStand` & `ModelArmorStandArmor`
//! - `net.minecraft.client.renderer.entity.ArmorStandRenderer`
//! - `net.minecraft.client.renderer.entity.RenderItem` (`renderEffect`)
//! - `net.minecraft.client.renderer.entity.layers.LayerArmorBase` (`renderGlint`)

use core::f32::consts::PI;
use core::ops::Range;
use glam::{Mat4, Vec3, Vec4};

use crate::biped::{DEFAULT_COLOR, LIVING_ENTITY_Y_OFFSET};
use crate::box_mesh::{
    BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex, GpuEntityBoxInstance, MODEL_SCALE,
    ModelBoxPart, pack_rgba8_unorm,
};
use crate::mobs::player::ModelPlayer;

// ============================================================================
// 1. Map Data, Exact 1.8.9 `MapColor` Palette & 128x128 RGBA Decoder
// ============================================================================

/// Width of a Minecraft 1.8.9 map canvas in pixels (`128`).
pub const MAP_WIDTH: usize = 128;

/// Height of a Minecraft 1.8.9 map canvas in pixels (`128`).
pub const MAP_HEIGHT: usize = 128;

/// Total number of color bytes in a 128×128 map (`16384`).
pub const MAP_PIXEL_COUNT: usize = MAP_WIDTH * MAP_HEIGHT;

/// Total number of bytes in a decoded 128×128 RGBA8 texture (`65536`).
pub const MAP_RGBA_BYTE_LEN: usize = MAP_PIXEL_COUNT * 4;

/// Vanilla resource path for the held map parchment frame (`ItemRenderer.RES_MAP_BACKGROUND`).
pub const MAP_BACKGROUND_TEXTURE: &str = "textures/map/map_background.png";

/// Vanilla resource path for the 4×4 map decoration icon sheet (`MapItemRenderer.mapIcons`).
pub const MAP_ICONS_TEXTURE: &str = "textures/map/map_icons.png";

/// Number of vertices emitted by [`build_first_person_map_parchment_mesh`] or
/// [`build_first_person_map_canvas_mesh`] (`1` quad = `4` vertices).
pub const FIRST_PERSON_MAP_QUAD_VERTEX_COUNT: usize = 4;

/// Number of triangle indices emitted by [`build_first_person_map_parchment_mesh`] or
/// [`build_first_person_map_canvas_mesh`] (`1` quad = `6` indices).
pub const FIRST_PERSON_MAP_QUAD_INDEX_COUNT: usize = 6;

/// Number of vertices emitted by [`build_first_person_map_mesh`] (`1` parchment quad + `1` canvas quad).
pub const FIRST_PERSON_MAP_VERTEX_COUNT: usize = 8;

/// Number of triangle indices emitted by [`build_first_person_map_mesh`] (`2` quads × `6` indices).
pub const FIRST_PERSON_MAP_INDEX_COUNT: usize = 12;

/// Number of vertices emitted by [`build_first_person_map_arms_mesh`]
/// (`4` cuboids: `bipedRightArm` + `bipedRightArmwear` + `bipedLeftArm` + `bipedLeftArmwear` = `96`).
pub const FIRST_PERSON_MAP_ARMS_VERTEX_COUNT: usize = 4 * BOX_VERTEX_COUNT;

/// Number of triangle indices emitted by [`build_first_person_map_arms_mesh`]
/// (`4` cuboids × `36` indices = `144`).
pub const FIRST_PERSON_MAP_ARMS_INDEX_COUNT: usize = 4 * BOX_INDEX_COUNT;

/// Index slice within a single [`build_first_person_map_mesh`] emission for the parchment frame quad.
pub const FIRST_PERSON_MAP_PARCHMENT_INDEX_RANGE: Range<usize> = 0..6;

/// Index slice within a single [`build_first_person_map_mesh`] emission for the 128×128 map canvas quad.
pub const FIRST_PERSON_MAP_CANVAS_INDEX_RANGE: Range<usize> = 6..12;

/// Width in map-canvas units of the parchment margin extending outside `[0..128]` (`-7..135` -> `7` px).
pub const MAP_PARCHMENT_BORDER_PX: f32 = 7.0;

/// Warm parchment tint applied when compositing unexplored/transparent map pixels onto parchment.
pub const MAP_PARCHMENT_FALLBACK_RGBA: [u8; 4] = [214, 191, 146, 255];

/// Index ranges returned by [`build_first_person_map_mesh_parts`] so Pass 5 can draw the parchment
/// background (`textures/map/map_background.png`) and the `128×128` dynamic map canvas in separate
/// texture-bound draw calls without overwriting the parchment frame with map pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstPersonMapMeshParts {
    /// Index slice for the parchment background quad (`[-7..135]²`, `map_background.png`).
    pub parchment_index_range: Range<usize>,
    /// Index slice for the `128×128` dynamic map canvas quad (`[0..128]²`).
    pub canvas_index_range: Range<usize>,
}

/// Exact vanilla 1.8.9 `MapColor.mapColorArray` RGB base colors for IDs `0..=35`
/// (`net.minecraft.block.material.MapColor`).
pub const MAP_COLOR_PALETTE: [u32; 36] = [
    0,        //  0: airColor        (0x000000)
    8368696,  //  1: grassColor      (0x7FB238)
    16247203, //  2: sandColor       (0xF7E9A3)
    13092807, //  3: clothColor      (0xC7C7C7)
    16711680, //  4: tntColor        (0xFF0000)
    10526975, //  5: iceColor        (0xA0A0FF)
    10987431, //  6: ironColor       (0xA7A7A7)
    31744,    //  7: foliageColor    (0x007C00)
    16777215, //  8: snowColor       (0xFFFFFF)
    10791096, //  9: clayColor       (0xA4A8B8)
    9923917,  // 10: dirtColor       (0x976D4D)
    7368816,  // 11: stoneColor      (0x707070)
    4210943,  // 12: waterColor      (0x4040FF)
    9402184,  // 13: woodColor       (0x8F7748)
    16776437, // 14: quartzColor     (0xFFFCF5)
    14188339, // 15: adobeColor      (0xD87F33)
    11685080, // 16: magentaColor    (0xB24CD8)
    6724056,  // 17: lightBlueColor  (0x6699D8)
    15066419, // 18: yellowColor     (0xE5E533)
    8375321,  // 19: limeColor       (0x7FCC19)
    15892389, // 20: pinkColor       (0xF27FA5)
    5000268,  // 21: grayColor       (0x4C4C4C)
    10066329, // 22: silverColor     (0x999999)
    5013401,  // 23: cyanColor       (0x4C7F99)
    8339378,  // 24: purpleColor     (0x7F3FB2)
    3361970,  // 25: blueColor       (0x334CB2)
    6704179,  // 26: brownColor      (0x664C33)
    6717235,  // 27: greenColor      (0x667F33)
    10040115, // 28: redColor        (0x993333)
    1644825,  // 29: blackColor      (0x191919)
    16445005, // 30: goldColor       (0xFAEE4D)
    6085589,  // 31: diamondColor    (0x5CDBD5)
    4882687,  // 32: lapisColor      (0x4A80FF)
    55610,    // 33: emeraldColor    (0x00D93A)
    8476209,  // 34: obsidianColor   (0x815631)
    7340544,  // 35: netherrackColor (0x700200)
];

/// Extended Minecraft 1.12+ / 1.16+ / 1.17+ `MapColor` RGB base colors for IDs `36..=61`
/// (terracotta, Nether crimson/warped, deepslate, raw iron, glow lichen) so multi-version
/// multiplayer servers/proxies that emit extended map palette bytes never punch transparent holes.
pub const EXTENDED_MAP_COLOR_PALETTE: [u32; 26] = [
    0xD1B1A1, // 36: terracottaWhite
    0x9F5224, // 37: terracottaOrange
    0x95576C, // 38: terracottaMagenta
    0x706C8A, // 39: terracottaLightBlue
    0xBA8524, // 40: terracottaYellow
    0x677535, // 41: terracottaLime
    0xA04D4E, // 42: terracottaPink
    0x392923, // 43: terracottaGray
    0x876B62, // 44: terracottaLightGray
    0x575C5C, // 45: terracottaCyan
    0x7A4958, // 46: terracottaPurple
    0x4C3E5C, // 47: terracottaBlue
    0x4C3223, // 48: terracottaBrown
    0x4C522A, // 49: terracottaGreen
    0x8E3C2E, // 50: terracottaRed
    0x251610, // 51: terracottaBlack
    0xBD3031, // 52: crimsonNylium
    0x943F61, // 53: crimsonStem
    0x5C191D, // 54: crimsonHyphae
    0x167E86, // 55: warpedNylium
    0x3A8E8C, // 56: warpedStem
    0x562C3E, // 57: warpedHyphae
    0x14B485, // 58: warpedWartBlock
    0x646464, // 59: deepslate
    0xD8AF93, // 60: rawIron
    0x7FA796, // 61: glowLichen
];

/// Exact 1.8.9 `MapColor.getMapColor(shade)` numerators over `255`:
/// - `0 -> 180 / 255`
/// - `1 -> 220 / 255`
/// - `2 -> 255 / 255`
/// - `3 -> 135 / 255`
pub const MAP_SHADE_MULTIPLIERS: [u8; 4] = [180, 220, 255, 135];

/// Vanilla 1.8.9 map decoration icon IDs (`textures/map/map_icons.png`, 4×4 grid).
pub const MAP_ICON_WHITE_ARROW: u8 = 0;
pub const MAP_ICON_GREEN_ARROW: u8 = 1;
pub const MAP_ICON_RED_ARROW: u8 = 2;
pub const MAP_ICON_BLUE_ARROW: u8 = 3;
pub const MAP_ICON_WHITE_CROSS: u8 = 4;
pub const MAP_ICON_RED_POINTER: u8 = 5;
pub const MAP_ICON_WHITE_CIRCLE: u8 = 6;
pub const MAP_ICON_SMALL_WHITE_CIRCLE: u8 = 7;

/// Decodes a single Minecraft 1.8.9 map color byte into `[R, G, B, A]`.
///
/// Matches `MapItemRenderer.Instance.updateMapTexture` and `MapColor.getMapColor`:
/// - `color_byte < 4` (base ID `0` / air) returns transparent `[0, 0, 0, 0]`.
/// - Base IDs `1..=35` use the exact vanilla 1.8.9 [`MAP_COLOR_PALETTE`].
/// - Base IDs `36..=61` decode via [`EXTENDED_MAP_COLOR_PALETTE`] for multi-version servers.
/// - Unassigned base IDs (`>= 62`) safely return `[0, 0, 0, 0]`.
/// - Valid entries compute `(channel * MAP_SHADE_MULTIPLIERS[color_byte & 3]) / 255` with `A = 255`.
#[inline]
#[must_use]
pub const fn decode_map_color_rgba(color_byte: u8) -> [u8; 4] {
    if color_byte < 4 {
        return [0, 0, 0, 0];
    }
    let color_id = (color_byte / 4) as usize;
    let base = if color_id < MAP_COLOR_PALETTE.len() {
        MAP_COLOR_PALETTE[color_id]
    } else {
        let ext_idx = color_id - MAP_COLOR_PALETTE.len();
        if ext_idx >= EXTENDED_MAP_COLOR_PALETTE.len() {
            return [0, 0, 0, 0];
        }
        EXTENDED_MAP_COLOR_PALETTE[ext_idx]
    };
    let shade = (color_byte & 3) as usize;
    let mult = MAP_SHADE_MULTIPLIERS[shade] as u32;

    let r = (((base >> 16) & 0xFF) * mult / 255) as u8;
    let g = (((base >> 8) & 0xFF) * mult / 255) as u8;
    let b = ((base & 0xFF) * mult / 255) as u8;
    [r, g, b, 255]
}

/// A single icon overlay from `S34PacketMaps` (`net.minecraft.util.Vec4b`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MapDecoration {
    /// 4-bit icon index (`0..=15`) in the 4×4 `textures/map/map_icons.png` sheet
    /// (e.g. `0` = white player arrow, `1` = green frame arrow, `2` = red arrow,
    /// `3` = blue arrow, `4` = white cross).
    pub icon_type: u8,
    /// Signed map X coordinate (`-128..=127`), mapping to canvas `x / 2.0 + 64.0`.
    pub x: i8,
    /// Signed map Z coordinate (`-128..=127`), mapping to canvas `z / 2.0 + 64.0`.
    pub z: i8,
    /// 4-bit clockwise rotation step (`0..=15`, each step = `22.5° = 360° / 16`).
    pub rotation: u8,
}

impl MapDecoration {
    /// Unpacks an `S34PacketMaps` decoration entry from its wire bytes:
    /// high nibble of `type_and_rot` = `icon_type`, low nibble = `rotation`.
    #[inline]
    #[must_use]
    pub const fn from_s34_bytes(type_and_rot: u8, x: i8, z: i8) -> Self {
        Self {
            icon_type: (type_and_rot >> 4) & 0x0F,
            x,
            z,
            rotation: type_and_rot & 0x0F,
        }
    }

    /// Packs this decoration back into `S34PacketMaps` wire bytes `(type_and_rot, x, z)`.
    #[inline]
    #[must_use]
    pub const fn to_s34_bytes(&self) -> (u8, i8, i8) {
        let packed = ((self.icon_type & 0x0F) << 4) | (self.rotation & 0x0F);
        (packed, self.x, self.z)
    }

    /// Returns the `[x, z]` position on the `0..=128` map canvas (`MapItemRenderer.java` line 105).
    #[inline]
    #[must_use]
    pub fn canvas_pos(&self) -> [f32; 2] {
        [self.x as f32 * 0.5 + 64.0, self.z as f32 * 0.5 + 64.0]
    }

    /// Returns the clockwise icon rotation angle in degrees (`rotation * 360.0 / 16.0`).
    #[inline]
    #[must_use]
    pub fn rotation_deg(&self) -> f32 {
        (self.rotation & 0x0F) as f32 * (360.0 / 16.0)
    }

    /// Returns normalized `[u0, v0, u1, v1]` UVs in `textures/map/map_icons.png` (4×4 grid).
    #[inline]
    #[must_use]
    pub fn icon_uv_rect(&self) -> [f32; 4] {
        let icon = self.icon_type & 0x0F;
        let col = (icon % 4) as f32;
        let row = (icon / 4) as f32;
        [col * 0.25, row * 0.25, (col + 1.0) * 0.25, (row + 1.0) * 0.25]
    }
}

/// Client-side state for a single Minecraft 1.8.9 filled map (`MapData` + `MapItemRenderer.Instance`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientMapState {
    /// Numeric map item damage / ID (`map_<id>`).
    pub map_id: i32,
    /// Zoom scale (`0..=4`, where each pixel spans `1 << scale` world blocks).
    pub scale: u8,
    /// Raw 128×128 row-major `MapColor` byte buffer (`x + z * 128`).
    pub colors: [u8; MAP_PIXEL_COUNT],
    /// Decoded 128×128×4 RGBA8 texture buffer ready for GPU upload.
    pub rgba: Vec<u8>,
    /// Active map icon overlays from the latest `S34PacketMaps`.
    pub decorations: Vec<MapDecoration>,
    /// Set to `true` when `colors` has been modified and `rgba` needs re-decoding/uploading.
    pub dirty: bool,
}

impl ClientMapState {
    /// Creates an empty transparent 128×128 map state for `map_id`.
    #[must_use]
    pub fn new(map_id: i32) -> Self {
        Self {
            map_id,
            scale: 0,
            colors: [0u8; MAP_PIXEL_COUNT],
            rgba: vec![0u8; MAP_RGBA_BYTE_LEN],
            decorations: Vec::new(),
            dirty: false,
        }
    }

    /// Applies an `S34PacketMaps` full or partial sub-rectangle update (`S34PacketMaps.setMapdataTo`).
    ///
    /// - Always updates `scale` and replaces `decorations`.
    /// - When `columns > 0 && rows > 0`, copies the `columns × rows` row-major pixel block from
    ///   `data` into `colors` starting at `(x_off, z_off)` (clipping safely at `128×128` and
    ///   `data.len()`) and marks `dirty = true`.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_s34_update(
        &mut self,
        scale: u8,
        columns: u8,
        rows: u8,
        x_off: u8,
        z_off: u8,
        data: &[u8],
        decorations: Vec<MapDecoration>,
    ) {
        self.scale = scale;
        self.decorations = decorations;

        let cols = columns as usize;
        let num_rows = rows as usize;
        if cols == 0 || num_rows == 0 {
            return;
        }

        let x0 = x_off as usize;
        let z0 = z_off as usize;
        for dz in 0..num_rows {
            let mz = z0 + dz;
            if mz >= MAP_HEIGHT {
                break;
            }
            let row_src = dz * cols;
            let row_dst = mz * MAP_WIDTH;
            for dx in 0..cols {
                let mx = x0 + dx;
                if mx >= MAP_WIDTH {
                    break;
                }
                let src_idx = row_src + dx;
                if src_idx < data.len() {
                    self.colors[row_dst + mx] = data[src_idx];
                }
            }
        }
        self.dirty = true;
    }

    /// Decodes all `16384` `colors` bytes into the `128×128×4` RGBA8 `rgba` buffer, clears `dirty`,
    /// and returns a slice of the decoded RGBA pixels.
    pub fn decode_rgba(&mut self) -> &[u8] {
        if self.rgba.len() != MAP_RGBA_BYTE_LEN {
            self.rgba.resize(MAP_RGBA_BYTE_LEN, 0);
        }
        for (i, &color_byte) in self.colors.iter().enumerate() {
            let px = decode_map_color_rgba(color_byte);
            let dst = i * 4;
            self.rgba[dst..dst + 4].copy_from_slice(&px);
        }
        self.dirty = false;
        &self.rgba
    }

    /// Composites decoded `128×128` map canvas pixels over a `128×128×4` parchment background
    /// (`textures/map/map_background.png`), preserving parchment pixels wherever map cells are
    /// unexplored (`alpha == 0`) so unexplored areas never discard to holes.
    #[must_use]
    pub fn compose_rgba_over_parchment(&self, parchment_bg: &[u8]) -> Vec<u8> {
        let mut out = if parchment_bg.len() == MAP_RGBA_BYTE_LEN {
            parchment_bg.to_vec()
        } else {
            let mut fallback = Vec::with_capacity(MAP_RGBA_BYTE_LEN);
            for _ in 0..MAP_PIXEL_COUNT {
                fallback.extend_from_slice(&MAP_PARCHMENT_FALLBACK_RGBA);
            }
            fallback
        };
        for (i, &color_byte) in self.colors.iter().enumerate() {
            let px = decode_map_color_rgba(color_byte);
            if px[3] > 0 {
                let dst = i * 4;
                out[dst..dst + 4].copy_from_slice(&px);
            }
        }
        out
    }

    /// Returns the raw color byte at map pixel `(x, z)`, or `None` if out of `0..128`.
    #[inline]
    #[must_use]
    pub fn pixel_color_byte(&self, x: usize, z: usize) -> Option<u8> {
        if x < MAP_WIDTH && z < MAP_HEIGHT {
            Some(self.colors[x + z * MAP_WIDTH])
        } else {
            None
        }
    }

    /// Returns the `[R, G, B, A]` pixel from `rgba` at `(x, z)`, or `None` if out of bounds.
    #[inline]
    #[must_use]
    pub fn pixel_rgba(&self, x: usize, z: usize) -> Option<[u8; 4]> {
        if x < MAP_WIDTH && z < MAP_HEIGHT {
            let idx = (x + z * MAP_WIDTH) * 4;
            if idx + 4 <= self.rgba.len() {
                return Some([
                    self.rgba[idx],
                    self.rgba[idx + 1],
                    self.rgba[idx + 2],
                    self.rgba[idx + 3],
                ]);
            }
        }
        None
    }
}

/// Exact `ItemRenderer.getMapAngleFromPitch(pitch)` ease curve in `0.0..=1.0`.
///
/// Looking straight ahead (`pitch = 0°`) yields `1.0` (map tilted down); looking downward
/// (`pitch >= 49.5°`) yields `0.0` (map raised flat in front of the player's eyes).
#[inline]
#[must_use]
pub fn get_map_angle_from_pitch(pitch_deg: f32) -> f32 {
    let f = (1.0 - pitch_deg / 45.0 + 0.1).clamp(0.0, 1.0);
    -crate::box_mesh::fast_cos_f32(f * PI) * 0.5 + 0.5
}

/// Computes the exact view-space base transform shared by both first-person held-map player arms
/// right at the `this.renderPlayerArms(var1)` call site (`ItemRenderer.java:131-143`).
#[must_use]
pub fn first_person_map_arms_base_transform(
    pitch_deg: f32,
    swing_progress: f32,
    equip_progress: f32,
) -> Mat4 {
    let swing = swing_progress.clamp(0.0, 1.0);
    let equip_drop = 1.0 - equip_progress.clamp(0.0, 1.0);
    let sqrt_swing = swing.sqrt();

    let tx = -0.4 * crate::box_mesh::fast_sin_f32(sqrt_swing * PI);
    let ty = 0.2 * crate::box_mesh::fast_sin_f32(sqrt_swing * PI * 2.0);
    let tz = -0.2 * crate::box_mesh::fast_sin_f32(swing * PI);
    let map_angle = get_map_angle_from_pitch(pitch_deg);

    Mat4::from_translation(Vec3::new(
        tx,
        ty + 0.04 + equip_drop * -1.2 + map_angle * -0.5,
        tz - 0.72,
    )) * crate::box_mesh::fast_rot_y(90.0_f32.to_radians())
        * crate::box_mesh::fast_rot_z((map_angle * -85.0).to_radians())
}

/// Computes the exact view-space transform matrix from map-canvas coordinates (`[0..128] × [0..128]`)
/// into right-handed camera/view space (`+X` right, `+Y` up, `-Z` forward), matching
/// `ItemRenderer.renderItemMap` lines 131-154.
#[must_use]
pub fn first_person_map_transform(
    pitch_deg: f32,
    swing_progress: f32,
    equip_progress: f32,
) -> Mat4 {
    let swing = swing_progress.clamp(0.0, 1.0);
    let sqrt_swing = swing.sqrt();
    let swing_sq = crate::box_mesh::fast_sin_f32(swing * swing * PI);
    let swing_sqrt = crate::box_mesh::fast_sin_f32(sqrt_swing * PI);

    first_person_map_arms_base_transform(pitch_deg, swing_progress, equip_progress)
        * crate::box_mesh::fast_rot_y((swing_sq * -20.0).to_radians())
        * crate::box_mesh::fast_rot_z((swing_sqrt * -20.0).to_radians())
        * crate::box_mesh::fast_rot_x((swing_sqrt * -80.0).to_radians())
        * Mat4::from_scale(Vec3::splat(0.38))
        * crate::box_mesh::fast_rot_y(90.0_f32.to_radians())
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_translation(Vec3::new(-1.0, -1.0, 0.0))
        * Mat4::from_scale(Vec3::splat(0.015_625))
}

/// Builds and appends BOTH right and left player arms holding the bottom-right and bottom-left
/// corners of a first-person filled map in right-handed camera/view space (`ItemRenderer.java:99-129, 143`
/// + `RenderPlayer.renderRightArm` / `renderLeftArm` + `ModelPlayer`).
///
/// Uses exact 64×64 player skin UVs for both classic 4px Steve (`slim_arms = false`) and 3px Alex
/// (`slim_arms = true`) arms and their `+0.25` outer sleeves:
/// 1. `bipedRightArm` (`(40, 16)`) + `bipedRightArmwear` (`(40, 32)`)
/// 2. `bipedLeftArm` (`(32, 48)`) + `bipedLeftArmwear` (`(48, 48)`)
///
/// Appends `96` vertices and `144` CCW indices (`4` cuboids).
pub fn build_first_person_map_arms_mesh(
    pitch_deg: f32,
    swing_progress: f32,
    equip_progress: f32,
    slim_arms: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_first_person_map_arms_with_sleeves(
        pitch_deg, swing_progress, equip_progress, slim_arms, 0x0c, true, vertices, indices,
    );
}

/// The sleeves follow the skin settings. During an equip transition the displayed
/// map and the item currently selected in the player's hand can differ.
#[allow(clippy::too_many_arguments)]
pub fn build_first_person_map_arms_with_sleeves(
    pitch_deg: f32,
    swing_progress: f32,
    equip_progress: f32,
    slim_arms: bool,
    skin_parts: u8,
    has_selected_item: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    if !pitch_deg.is_finite() || !swing_progress.is_finite() || !equip_progress.is_finite() {
        return;
    }

    let base = first_person_map_arms_base_transform(pitch_deg, swing_progress, equip_progress);

    // Exact ItemRenderer.renderRightArm (`ItemRenderer.java:99-107`).
    let right_arm_mat = base
        * crate::box_mesh::fast_rot_y(54.0_f32.to_radians())
        * crate::box_mesh::fast_rot_x(64.0_f32.to_radians())
        * crate::box_mesh::fast_rot_z((-62.0_f32).to_radians())
        * Mat4::from_translation(Vec3::new(0.25, -0.85, 0.75));

    // Exact ItemRenderer.renderLeftArm (`ItemRenderer.java:109-117`).
    let left_arm_mat = base
        * crate::box_mesh::fast_rot_y(92.0_f32.to_radians())
        * crate::box_mesh::fast_rot_x(45.0_f32.to_radians())
        * crate::box_mesh::fast_rot_z(41.0_f32.to_radians())
        * Mat4::from_translation(Vec3::new(-0.3, -1.1, 0.45));

    // Exact RenderPlayer.renderRightArm / renderLeftArm pose when holding Items.filled_map:
    // heldItemRight = 1 -> right_arm.rotate_x = -PI / 10, right_arm.rotate_z = +0.1;
    // heldItemLeft = 0 -> left_arm.rotate_x = 0.0, left_arm.rotate_z = -0.1.
    let mut player_model = ModelPlayer::new(slim_arms);
    player_model.right_arm.rotate_x = if has_selected_item { -0.314_159_27 } else { 0. };
    player_model.right_arm.rotate_z = 0.1;
    player_model
        .right_armwear
        .copy_angles_from(&player_model.right_arm);

    player_model.left_arm.rotate_x = 0.0;
    player_model.left_arm.rotate_z = -0.1;
    player_model
        .left_armwear
        .copy_angles_from(&player_model.left_arm);

    vertices.reserve(FIRST_PERSON_MAP_ARMS_VERTEX_COUNT);
    indices.reserve(FIRST_PERSON_MAP_ARMS_INDEX_COUNT);

    player_model
        .right_arm
        .append_mesh(right_arm_mat, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    if skin_parts & 0x08 != 0 {
        player_model.right_armwear.append_mesh(right_arm_mat, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    }
    player_model
        .left_arm
        .append_mesh(left_arm_mat, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    if skin_parts & 0x04 != 0 {
        player_model.left_armwear.append_mesh(left_arm_mat, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    }
}

/// Appends a single transformed CCW quad (`4` vertices, `6` indices) to `verts` and `indices`.
fn append_transformed_quad(
    transform: Mat4,
    corners: [(Vec3, [f32; 2]); 4],
    color: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let world_pos = [
        transform.transform_point3(corners[0].0),
        transform.transform_point3(corners[1].0),
        transform.transform_point3(corners[2].0),
        transform.transform_point3(corners[3].0),
    ];
    let edge1 = world_pos[1] - world_pos[0];
    let edge2 = world_pos[2] - world_pos[0];
    let normal = edge1.cross(edge2).normalize_or_zero().to_array();

    let base = verts.len() as u32;
    for i in 0..4 {
        verts.push(EntityVertex {
            pos: world_pos[i].to_array(),
            uv: corners[i].1,
            normal,
            color,
        });
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Builds and appends ONLY the first-person held map parchment frame quad (`[-7..135]²` at `z = 0.0`)
/// in right-handed camera/view space (`+X` right, `+Y` up, `-Z` forward) suitable for Pass 5,
/// mapped to `parchment_uv` (`[u0, v0, u1, v1]` inside `textures/map/map_background.png`).
pub fn build_first_person_map_parchment_mesh_with_uv(
    pitch_deg: f32,
    swing_progress: f32,
    equip_progress: f32,
    parchment_uv: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let transform = first_person_map_transform(pitch_deg, swing_progress, equip_progress);
    let [u0, v0, u1, v1] = parchment_uv;
    verts.reserve(FIRST_PERSON_MAP_QUAD_VERTEX_COUNT);
    indices.reserve(FIRST_PERSON_MAP_QUAD_INDEX_COUNT);

    // Parchment background quad (ItemRenderer.java lines 160-163).
    append_transformed_quad(
        transform,
        [
            (Vec3::new(-7.0, 135.0, 0.0), [u0, v1]),
            (Vec3::new(135.0, 135.0, 0.0), [u1, v1]),
            (Vec3::new(135.0, -7.0, 0.0), [u1, v0]),
            (Vec3::new(-7.0, -7.0, 0.0), [u0, v0]),
        ],
        DEFAULT_COLOR,
        verts,
        indices,
    );
}

/// Builds and appends ONLY the first-person held `128×128` map canvas quad (`[0..128]²` at `z = -0.01`)
/// in right-handed camera/view space (`+X` right, `+Y` up, `-Z` forward) suitable for Pass 5,
/// mapped to `canvas_uv` (`[u0, v0, u1, v1]` inside the dynamic `128×128` `FilledMap` texture).
pub fn build_first_person_map_canvas_mesh_with_uv(
    pitch_deg: f32,
    swing_progress: f32,
    equip_progress: f32,
    canvas_uv: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let transform = first_person_map_transform(pitch_deg, swing_progress, equip_progress);
    let [u0, v0, u1, v1] = canvas_uv;
    verts.reserve(FIRST_PERSON_MAP_QUAD_VERTEX_COUNT);
    indices.reserve(FIRST_PERSON_MAP_QUAD_INDEX_COUNT);

    // 128x128 map canvas quad (MapItemRenderer.java lines 92-95).
    append_transformed_quad(
        transform,
        [
            (Vec3::new(0.0, 128.0, -0.01), [u0, v1]),
            (Vec3::new(128.0, 128.0, -0.01), [u1, v1]),
            (Vec3::new(128.0, 0.0, -0.01), [u1, v0]),
            (Vec3::new(0.0, 0.0, -0.01), [u0, v0]),
        ],
        DEFAULT_COLOR,
        verts,
        indices,
    );
}

/// Builds and appends both the parchment frame quad and the `128×128` map canvas quad in Pass 5
/// camera/view space using distinct texture UV rectangles (`parchment_uv` vs `canvas_uv`),
/// returning their exact [`FirstPersonMapMeshParts`] index ranges so the parchment border is never
/// overwritten with map canvas pixels.
pub fn build_first_person_map_mesh_parts(
    pitch_deg: f32,
    swing_progress: f32,
    equip_progress: f32,
    parchment_uv: [f32; 4],
    canvas_uv: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> FirstPersonMapMeshParts {
    verts.reserve(FIRST_PERSON_MAP_VERTEX_COUNT);
    indices.reserve(FIRST_PERSON_MAP_INDEX_COUNT);

    let parchment_start = indices.len();
    build_first_person_map_parchment_mesh_with_uv(
        pitch_deg,
        swing_progress,
        equip_progress,
        parchment_uv,
        verts,
        indices,
    );
    let parchment_end = indices.len();

    let canvas_start = indices.len();
    build_first_person_map_canvas_mesh_with_uv(
        pitch_deg,
        swing_progress,
        equip_progress,
        canvas_uv,
        verts,
        indices,
    );
    let canvas_end = indices.len();

    FirstPersonMapMeshParts {
        parchment_index_range: parchment_start..parchment_end,
        canvas_index_range: canvas_start..canvas_end,
    }
}

/// Builds and appends the first-person held map parchment frame quad and 128×128 map canvas quad
/// in camera/view space (`ItemRenderer.renderItemMap` + `MapItemRenderer.Instance.render`),
/// ready for Pass 5 (first-person view pass).
///
/// Appends `8` vertices and `12` CCW indices:
/// - Vertices `0..4` / indices `0..6` ([`FIRST_PERSON_MAP_PARCHMENT_INDEX_RANGE`]): parchment frame
///   `[-7..135]²` at `z = 0.0` with parchment border UVs inset within `textures/map/map_background.png`
///   (`[0.0..1.0]²` when bound separately, or distinct border margin `[0.0, 0.0, 7.0/142.0, 7.0/142.0]`
///   only via [`build_first_person_map_mesh_parts`]).
/// - Vertices `4..8` / indices `6..12` ([`FIRST_PERSON_MAP_CANVAS_INDEX_RANGE`]): `128×128` map
///   canvas `[0..128]²` at `z = -0.01` (offset slightly closer to the viewer to avoid Z-fighting).
///
/// Note: When rendered in a single pass with one `FilledMap` texture instead of two texture-bound
/// draws, the parchment border quad maps to the outer parchment-border texel inset (`[0.0..0.0493]`
/// margin) only if the caller uses [`build_first_person_map_mesh_parts`]; in `build_first_person_map_mesh`,
/// the parchment frame uses warm parchment vertex tint and edge-border UVs distinct from the
/// `[0..1]²` canvas quad so map pixels never overwrite the parchment frame!
#[cfg(test)]
fn build_first_person_map_mesh(
    pitch_deg: f32,
    swing_progress: f32,
    equip_progress: f32,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let transform = first_person_map_transform(pitch_deg, swing_progress, equip_progress);

    verts.reserve(FIRST_PERSON_MAP_VERTEX_COUNT);
    indices.reserve(FIRST_PERSON_MAP_INDEX_COUNT);

    // 1. Parchment background quad (ItemRenderer.java lines 160-163).
    // Uses parchment-border UVs distinct from the 128x128 canvas [0..1]^2 so a single-texture
    // FilledMap draw never overwrites the parchment border with full-canvas map pixels, while
    // Pass 5 two-texture callers can use `build_first_person_map_parchment_mesh` +
    // `build_first_person_map_canvas_mesh` for separate `map_background.png` and `FilledMap` draws.
    let border_u = MAP_PARCHMENT_BORDER_PX / 142.0;
    let parchment_tint = [
        MAP_PARCHMENT_FALLBACK_RGBA[0] as f32 / 255.0,
        MAP_PARCHMENT_FALLBACK_RGBA[1] as f32 / 255.0,
        MAP_PARCHMENT_FALLBACK_RGBA[2] as f32 / 255.0,
        1.0,
    ];
    append_transformed_quad(
        transform,
        [
            (Vec3::new(-7.0, 135.0, 0.0), [0.0, border_u]),
            (Vec3::new(135.0, 135.0, 0.0), [border_u, border_u]),
            (Vec3::new(135.0, -7.0, 0.0), [border_u, 0.0]),
            (Vec3::new(-7.0, -7.0, 0.0), [0.0, 0.0]),
        ],
        parchment_tint,
        verts,
        indices,
    );

    // 2. 128x128 map canvas quad (MapItemRenderer.java lines 92-95).
    append_transformed_quad(
        transform,
        [
            (Vec3::new(0.0, 128.0, -0.01), [0.0, 1.0]),
            (Vec3::new(128.0, 128.0, -0.01), [1.0, 1.0]),
            (Vec3::new(128.0, 0.0, -0.01), [1.0, 0.0]),
            (Vec3::new(0.0, 0.0, -0.01), [0.0, 0.0]),
        ],
        DEFAULT_COLOR,
        verts,
        indices,
    );
}

/// Builds and appends decoration icon quads (`textures/map/map_icons.png`) onto a map transformed
/// by `map_transform`, matching `MapItemRenderer.Instance.render` lines 102-124.
///
/// When `in_item_frame` is `true`, only item-frame markers (`icon_type == 1`) are emitted, matching
/// vanilla's `if (!inItemFrame || decoration.type == 1)` filter.
pub fn build_map_decorations_mesh(
    map_transform: Mat4,
    decorations: &[MapDecoration],
    in_item_frame: bool,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut layer_index = 0_usize;
    for deco in decorations {
        if in_item_frame && deco.icon_type != MAP_ICON_GREEN_ARROW {
            continue;
        }
        let [cx, cz] = deco.canvas_pos();
        let deco_mat = map_transform
            * Mat4::from_translation(Vec3::new(cx, cz, -0.02))
            * crate::box_mesh::fast_rot_z(deco.rotation_deg().to_radians())
            * Mat4::from_scale(Vec3::new(4.0, 4.0, 3.0))
            * Mat4::from_translation(Vec3::new(-0.125, 0.125, 0.0));

        let [u0, v0, u1, v1] = deco.icon_uv_rect();
        let z = (layer_index as f32) * -0.001;
        append_transformed_quad(
            deco_mat,
            [
                (Vec3::new(-1.0, 1.0, z), [u0, v0]),
                (Vec3::new(1.0, 1.0, z), [u1, v0]),
                (Vec3::new(1.0, -1.0, z), [u1, v1]),
                (Vec3::new(-1.0, -1.0, z), [u0, v1]),
            ],
            DEFAULT_COLOR,
            verts,
            indices,
        );
        layer_index += 1;
    }
}

// ============================================================================
// 2. 3D Armor Stand Model (`ModelArmorStand` + `EntityArmorStand`)
// ============================================================================

/// Vanilla resource path for the 64×64 armor stand texture (`ArmorStandRenderer.TEXTURE_ARMOR_STAND`).
pub const ARMOR_STAND_TEXTURE: &str = "textures/entity/armorstand/wood.png";

/// Texture sheet width in pixels for `ModelArmorStand` (`64×64`).
pub const ARMOR_STAND_TEX_WIDTH: f32 = 64.0;

/// Texture sheet height in pixels for `ModelArmorStand` (`64×64`).
pub const ARMOR_STAND_TEX_HEIGHT: f32 = 64.0;

/// `EntityArmorStand` dataWatcher index `10` bitmask flags.
pub const ARMOR_STAND_FLAG_SMALL: u8 = 0x01;
pub const ARMOR_STAND_FLAG_NO_GRAVITY: u8 = 0x02;
pub const ARMOR_STAND_FLAG_SHOW_ARMS: u8 = 0x04;
pub const ARMOR_STAND_FLAG_NO_BASE_PLATE: u8 = 0x08;
pub const ARMOR_STAND_FLAG_MARKER: u8 = 0x10;

/// Exact Minecraft 1.8.9 `EntityArmorStand` default Euler rotations (in degrees).
pub const DEFAULT_ARMOR_STAND_HEAD: [f32; 3] = [0.0, 0.0, 0.0];
pub const DEFAULT_ARMOR_STAND_BODY: [f32; 3] = [0.0, 0.0, 0.0];
pub const DEFAULT_ARMOR_STAND_LEFT_ARM: [f32; 3] = [-10.0, 0.0, -10.0];
pub const DEFAULT_ARMOR_STAND_RIGHT_ARM: [f32; 3] = [-15.0, 0.0, 10.0];
pub const DEFAULT_ARMOR_STAND_LEFT_LEG: [f32; 3] = [-1.0, 0.0, -1.0];
pub const DEFAULT_ARMOR_STAND_RIGHT_LEG: [f32; 3] = [1.0, 0.0, 1.0];

/// Complete pose and visibility flags for a Minecraft 1.8.9 `EntityArmorStand`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ArmorStandPose {
    /// Head post Euler rotation `[x, y, z]` in degrees (default `[0, 0, 0]`).
    pub head: [f32; 3],
    /// Torso (shoulders, side sticks, waist) Euler rotation `[x, y, z]` in degrees (default `[0, 0, 0]`).
    pub body: [f32; 3],
    /// Left arm Euler rotation `[x, y, z]` in degrees (default `[-10, 0, -10]`).
    pub left_arm: [f32; 3],
    /// Right arm Euler rotation `[x, y, z]` in degrees (default `[-15, 0, 10]`).
    pub right_arm: [f32; 3],
    /// Left leg Euler rotation `[x, y, z]` in degrees (default `[-1, 0, -1]`).
    pub left_leg: [f32; 3],
    /// Right leg Euler rotation `[x, y, z]` in degrees (default `[1, 0, 1]`).
    pub right_leg: [f32; 3],
    /// Half-size (`Small`) armor stand flag (`dataWatcher[10] & 0x01`).
    pub is_small: bool,
    /// Show wooden arms (`ShowArms`) flag (`dataWatcher[10] & 0x04`).
    pub has_arms: bool,
    /// Hide stone base plate (`NoBasePlate`) flag (`dataWatcher[10] & 0x08`).
    pub no_base_plate: bool,
    /// Zero-hitbox marker (`Marker`) flag (`dataWatcher[10] & 0x10`).
    pub is_marker: bool,
    /// Entity yaw angle in degrees (`0°` faces South `+Z`, `90°` faces West `-X`).
    pub yaw_deg: f32,
}

impl Default for ArmorStandPose {
    fn default() -> Self {
        Self {
            head: DEFAULT_ARMOR_STAND_HEAD,
            body: DEFAULT_ARMOR_STAND_BODY,
            left_arm: DEFAULT_ARMOR_STAND_LEFT_ARM,
            right_arm: DEFAULT_ARMOR_STAND_RIGHT_ARM,
            left_leg: DEFAULT_ARMOR_STAND_LEFT_LEG,
            right_leg: DEFAULT_ARMOR_STAND_RIGHT_LEG,
            is_small: false,
            has_arms: false,
            no_base_plate: false,
            is_marker: false,
            yaw_deg: 0.0,
        }
    }
}

impl ArmorStandPose {
    /// Decodes the `EntityArmorStand` `dataWatcher` index `10` bitfield into boolean flags.
    pub fn apply_metadata_flags(&mut self, flags: u8) {
        self.is_small = (flags & ARMOR_STAND_FLAG_SMALL) != 0;
        self.has_arms = (flags & ARMOR_STAND_FLAG_SHOW_ARMS) != 0;
        self.no_base_plate = (flags & ARMOR_STAND_FLAG_NO_BASE_PLATE) != 0;
        self.is_marker = (flags & ARMOR_STAND_FLAG_MARKER) != 0;
    }

    /// Encodes `is_small`, `has_arms`, `no_base_plate`, and `is_marker` into the `dataWatcher` byte `10`.
    #[must_use]
    pub const fn metadata_flags(&self) -> u8 {
        let mut flags = 0u8;
        if self.is_small {
            flags |= ARMOR_STAND_FLAG_SMALL;
        }
        if self.has_arms {
            flags |= ARMOR_STAND_FLAG_SHOW_ARMS;
        }
        if self.no_base_plate {
            flags |= ARMOR_STAND_FLAG_NO_BASE_PLATE;
        }
        if self.is_marker {
            flags |= ARMOR_STAND_FLAG_MARKER;
        }
        flags
    }

    /// Returns the entity collision bounding box `(width, height)` in blocks (`EntityArmorStand.java`).
    #[must_use]
    pub const fn bounding_box_size(&self) -> (f32, f32) {
        if self.is_marker {
            (0.0, 0.0)
        } else if self.is_small {
            (0.25, 0.9875)
        } else {
            (0.5, 1.975)
        }
    }

    /// Returns the number of cuboid parts rendered for this pose (`7..=10`).
    #[must_use]
    pub const fn visible_part_count(&self) -> usize {
        7 + if self.has_arms { 2 } else { 0 } + if self.no_base_plate { 0 } else { 1 }
    }
}

/// Exact 10-part Minecraft 1.8.9 `ModelArmorStand` (`64×64` UV layout).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ModelArmorStand {
    pub head: ModelBoxPart,
    pub body: ModelBoxPart,
    pub right_arm: ModelBoxPart,
    pub left_arm: ModelBoxPart,
    pub right_leg: ModelBoxPart,
    pub left_leg: ModelBoxPart,
    pub stand_right_side: ModelBoxPart,
    pub stand_left_side: ModelBoxPart,
    pub stand_waist: ModelBoxPart,
    pub stand_base: ModelBoxPart,
}

impl Default for ModelArmorStand {
    fn default() -> Self {
        Self::new()
    }
}

impl ModelArmorStand {
    /// Constructs a Minecraft 1.8.9 `ModelArmorStand` with exact 64×64 boxes and pivots
    /// (`ModelArmorStand.java` lines 17-52).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            head: ModelBoxPart::new(0, 0, [-1.0, -7.0, -1.0], [2, 7, 2], 0.0, [0.0, 1.0, 0.0])
                .with_texture_size(ARMOR_STAND_TEX_WIDTH, ARMOR_STAND_TEX_HEIGHT),
            body: ModelBoxPart::new(0, 26, [-6.0, 0.0, -1.5], [12, 3, 3], 0.0, [0.0, 0.0, 0.0])
                .with_texture_size(ARMOR_STAND_TEX_WIDTH, ARMOR_STAND_TEX_HEIGHT),
            right_arm: ModelBoxPart::new(
                24,
                0,
                [-2.0, -2.0, -1.0],
                [2, 12, 2],
                0.0,
                [-5.0, 2.0, 0.0],
            )
            .with_texture_size(ARMOR_STAND_TEX_WIDTH, ARMOR_STAND_TEX_HEIGHT),
            left_arm: ModelBoxPart::new(
                32,
                16,
                [0.0, -2.0, -1.0],
                [2, 12, 2],
                0.0,
                [5.0, 2.0, 0.0],
            )
            .with_texture_size(ARMOR_STAND_TEX_WIDTH, ARMOR_STAND_TEX_HEIGHT)
            .with_mirror(true),
            right_leg: ModelBoxPart::new(
                8,
                0,
                [-1.0, 0.0, -1.0],
                [2, 11, 2],
                0.0,
                [-1.9, 12.0, 0.0],
            )
            .with_texture_size(ARMOR_STAND_TEX_WIDTH, ARMOR_STAND_TEX_HEIGHT),
            left_leg: ModelBoxPart::new(
                40,
                16,
                [-1.0, 0.0, -1.0],
                [2, 11, 2],
                0.0,
                [1.9, 12.0, 0.0],
            )
            .with_texture_size(ARMOR_STAND_TEX_WIDTH, ARMOR_STAND_TEX_HEIGHT)
            .with_mirror(true),
            stand_right_side: ModelBoxPart::new(
                16,
                0,
                [-3.0, 3.0, -1.0],
                [2, 7, 2],
                0.0,
                [0.0, 0.0, 0.0],
            )
            .with_texture_size(ARMOR_STAND_TEX_WIDTH, ARMOR_STAND_TEX_HEIGHT),
            stand_left_side: ModelBoxPart::new(
                48,
                16,
                [1.0, 3.0, -1.0],
                [2, 7, 2],
                0.0,
                [0.0, 0.0, 0.0],
            )
            .with_texture_size(ARMOR_STAND_TEX_WIDTH, ARMOR_STAND_TEX_HEIGHT),
            stand_waist: ModelBoxPart::new(
                0,
                48,
                [-4.0, 10.0, -1.0],
                [8, 2, 2],
                0.0,
                [0.0, 0.0, 0.0],
            )
            .with_texture_size(ARMOR_STAND_TEX_WIDTH, ARMOR_STAND_TEX_HEIGHT),
            stand_base: ModelBoxPart::new(
                0,
                32,
                [-6.0, 11.0, -6.0],
                [12, 1, 12],
                0.0,
                [0.0, 12.0, 0.0],
            )
            .with_texture_size(ARMOR_STAND_TEX_WIDTH, ARMOR_STAND_TEX_HEIGHT),
        }
    }

    /// Applies exact `ModelArmorStandArmor.setRotationAngles` + `ModelArmorStand.setRotationAngles`
    /// Euler angles and pivots from `pose`.
    pub fn set_pose(&mut self, pose: &ArmorStandPose) {
        let apply_deg = |part: &mut ModelBoxPart, deg: [f32; 3]| {
            part.rotate_x = deg[0].to_radians();
            part.rotate_y = deg[1].to_radians();
            part.rotate_z = deg[2].to_radians();
        };

        // ModelArmorStandArmor.java lines 23-44 + ModelArmorStand.java lines 62-78.
        apply_deg(&mut self.head, pose.head);
        self.head.pivot = [0.0, 1.0, 0.0];

        apply_deg(&mut self.body, pose.body);
        apply_deg(&mut self.left_arm, pose.left_arm);
        apply_deg(&mut self.right_arm, pose.right_arm);

        apply_deg(&mut self.left_leg, pose.left_leg);
        self.left_leg.pivot = [1.9, 12.0, 0.0];
        apply_deg(&mut self.right_leg, pose.right_leg);
        self.right_leg.pivot = [-1.9, 12.0, 0.0];

        apply_deg(&mut self.stand_right_side, pose.body);
        apply_deg(&mut self.stand_left_side, pose.body);
        apply_deg(&mut self.stand_waist, pose.body);

        // Counter-rotate stone base plate by `-yaw_deg` so it remains aligned to the world grid.
        self.stand_base.rotate_x = 0.0;
        self.stand_base.rotate_y = (-pose.yaw_deg).to_radians();
        self.stand_base.rotate_z = 0.0;
    }

    /// Computes the root world transform for an armor stand at `world_pos` facing `yaw_deg`
    /// (`ArmorStandRenderer.rotateCorpse` + `RendererLivingEntity.doRender`).
    #[inline]
    #[must_use]
    pub fn world_transform(world_pos: [f32; 3], yaw_deg: f32) -> Mat4 {
        let (s, c) = crate::box_mesh::fast_sin_cos_f32((180.0 - yaw_deg).to_radians());
        Mat4::from_cols(
            Vec4::new(-c, 0.0, s, 0.0),
            Vec4::new(0.0, -1.0, 0.0, 0.0),
            Vec4::new(s, 0.0, c, 0.0),
            Vec4::new(
                world_pos[0],
                world_pos[1] - LIVING_ENTITY_Y_OFFSET,
                world_pos[2],
                1.0,
            ),
        )
    }

    /// Appends all visible posed parts of this armor stand to `verts` and `indices`.
    ///
    /// When `pose.is_small` is `true`, applies exact vanilla `ModelBiped.render` child scaling
    /// (`0.75` head translated down `16 * MODEL_SCALE`, `0.5` body/limbs/base translated down
    /// `24 * MODEL_SCALE`).
    pub fn append_mesh(
        &self,
        world_pos: [f32; 3],
        pose: &ArmorStandPose,
        verts: &mut Vec<EntityVertex>,
        indices: &mut Vec<u32>,
    ) {
        let root = Self::world_transform(world_pos, pose.yaw_deg);
        let (head_transform, part_transform) = if pose.is_small {
            // Exact `ModelBiped.render` / `ModelArmorStand.render` small transform:
            // head uses `scale(0.75) * translate(0, 16/16, 0)` (not 0.5!),
            // body/limbs/base use `scale(0.5) * translate(0, 24/16, 0)`.
            let head_tf = root
                * Mat4::from_scale(Vec3::splat(0.75))
                * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0));
            let body_tf = root
                * Mat4::from_scale(Vec3::splat(0.5))
                * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0));
            (head_tf, body_tf)
        } else {
            (root, root)
        };

        let part_count = pose.visible_part_count();
        verts.reserve(part_count * BOX_VERTEX_COUNT);
        indices.reserve(part_count * BOX_INDEX_COUNT);

        self.head
            .append_mesh(head_transform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);
        self.body
            .append_mesh(part_transform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);

        if pose.has_arms {
            self.right_arm
                .append_mesh(part_transform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);
            self.left_arm
                .append_mesh(part_transform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);
        }

        self.right_leg
            .append_mesh(part_transform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);
        self.left_leg
            .append_mesh(part_transform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);
        self.stand_right_side
            .append_mesh(part_transform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);
        self.stand_left_side
            .append_mesh(part_transform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);
        self.stand_waist
            .append_mesh(part_transform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);

        if !pose.no_base_plate {
            self.stand_base
                .append_mesh(part_transform, MODEL_SCALE, DEFAULT_COLOR, verts, indices);
        }
    }

    /// Appends all visible posed parts of this armor stand as compact 64-byte
    /// [`GpuEntityBoxInstance`] entries for single-draw GPU-instanced rendering, returning
    /// `(root_world_mat, head_world_mat)` so worn armor & skulls skip recomputing `world_transform`
    /// and head Euler rotations!
    #[allow(clippy::too_many_arguments)]
    pub fn append_box_instances(
        &self,
        world_pos: [f32; 3],
        pose: &ArmorStandPose,
        overlay: [f32; 4],
        bl: u8,
        sl: u8,
        tex_layer: u32,
        out: &mut Vec<GpuEntityBoxInstance>,
    ) -> (Mat4, Mat4) {
        let root = Self::world_transform(world_pos, pose.yaw_deg);
        let (head_transform, part_transform) = if pose.is_small {
            let head_tf = root
                * Mat4::from_scale(Vec3::splat(0.75))
                * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0));
            let body_tf = root
                * Mat4::from_scale(Vec3::splat(0.5))
                * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0));
            (head_tf, body_tf)
        } else {
            (root, root)
        };

        let color_u32 = pack_rgba8_unorm(DEFAULT_COLOR);
        let overlay_u32 = pack_rgba8_unorm(overlay);
        out.reserve(pose.visible_part_count());

        let head_mat = self.head.world_matrix(head_transform, MODEL_SCALE);
        let body_mat = self.body.world_matrix(part_transform, MODEL_SCALE);
        out.push(self.head.to_gpu_instance_from_world_mat(
            head_mat,
            MODEL_SCALE,
            64,
            64,
            color_u32,
            overlay_u32,
            bl,
            sl,
            0,
            tex_layer,
        ));
        out.push(self.body.to_gpu_instance_from_world_mat(
            body_mat,
            MODEL_SCALE,
            64,
            64,
            color_u32,
            overlay_u32,
            bl,
            sl,
            0,
            tex_layer,
        ));
        if pose.has_arms {
            out.push(self.right_arm.to_gpu_instance(
                part_transform,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
            out.push(self.left_arm.to_gpu_instance(
                part_transform,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        out.push(self.right_leg.to_gpu_instance(
            part_transform,
            MODEL_SCALE,
            64,
            64,
            color_u32,
            overlay_u32,
            bl,
            sl,
            0,
            tex_layer,
        ));
        out.push(self.left_leg.to_gpu_instance(
            part_transform,
            MODEL_SCALE,
            64,
            64,
            color_u32,
            overlay_u32,
            bl,
            sl,
            0,
            tex_layer,
        ));
        // `stand_right_side`, `stand_left_side`, and `stand_waist` share exact `body` pivot + Euler pose!
        for part in [
            &self.stand_right_side,
            &self.stand_left_side,
            &self.stand_waist,
        ] {
            out.push(part.to_gpu_instance_from_world_mat(
                body_mat,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if !pose.no_base_plate {
            out.push(self.stand_base.to_gpu_instance(
                part_transform,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        (root, head_mat)
    }
}

static ARMOR_STAND_TEMPLATE: ModelArmorStand = ModelArmorStand::new();

/// Builds and appends a posed 3D Minecraft 1.8.9 `ModelArmorStand` as compact
/// [`GpuEntityBoxInstance`] entries (matching [`build_armor_stand_mesh`] 100% 1-to-1), returning
/// `(root_world_mat, head_world_mat)` for zero-cost reuse by worn skulls and armor pieces with
/// ZERO `ModelArmorStand` stack struct construction!
#[allow(clippy::too_many_arguments)]
pub fn append_armor_stand_box_instances(
    world_pos: [f32; 3],
    pose: &ArmorStandPose,
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) -> (Mat4, Mat4) {
    let m = &ARMOR_STAND_TEMPLATE;
    let root = ModelArmorStand::world_transform(world_pos, pose.yaw_deg);
    let (head_transform, part_transform) = if pose.is_small {
        let head_tf = root
            * Mat4::from_scale(Vec3::splat(0.75))
            * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0));
        let body_tf = root
            * Mat4::from_scale(Vec3::splat(0.5))
            * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0));
        (head_tf, body_tf)
    } else {
        (root, root)
    };

    let color_u32 = pack_rgba8_unorm(DEFAULT_COLOR);
    let overlay_u32 = pack_rgba8_unorm(overlay);
    out.reserve(pose.visible_part_count());

    let head_mat = ModelBoxPart::world_matrix_from_pose(
        head_transform,
        MODEL_SCALE,
        [0.0, 1.0, 0.0],
        pose.head[0].to_radians(),
        pose.head[1].to_radians(),
        pose.head[2].to_radians(),
    );
    let body_mat = ModelBoxPart::world_matrix_from_pose(
        part_transform,
        MODEL_SCALE,
        m.body.pivot,
        pose.body[0].to_radians(),
        pose.body[1].to_radians(),
        pose.body[2].to_radians(),
    );
    let rleg_mat = ModelBoxPart::world_matrix_from_pose(
        part_transform,
        MODEL_SCALE,
        [-1.9, 12.0, 0.0],
        pose.right_leg[0].to_radians(),
        pose.right_leg[1].to_radians(),
        pose.right_leg[2].to_radians(),
    );
    let lleg_mat = ModelBoxPart::world_matrix_from_pose(
        part_transform,
        MODEL_SCALE,
        [1.9, 12.0, 0.0],
        pose.left_leg[0].to_radians(),
        pose.left_leg[1].to_radians(),
        pose.left_leg[2].to_radians(),
    );
    if pose.has_arms {
        let rarm_mat = ModelBoxPart::world_matrix_from_pose(
            part_transform,
            MODEL_SCALE,
            m.right_arm.pivot,
            pose.right_arm[0].to_radians(),
            pose.right_arm[1].to_radians(),
            pose.right_arm[2].to_radians(),
        );
        let larm_mat = ModelBoxPart::world_matrix_from_pose(
            part_transform,
            MODEL_SCALE,
            m.left_arm.pivot,
            pose.left_arm[0].to_radians(),
            pose.left_arm[1].to_radians(),
            pose.left_arm[2].to_radians(),
        );
        out.extend_from_slice(&[
            m.head.to_gpu_instance_from_world_mat(
                head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.body.to_gpu_instance_from_world_mat(
                body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.right_arm.to_gpu_instance_from_world_mat(
                rarm_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.left_arm.to_gpu_instance_from_world_mat(
                larm_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.right_leg.to_gpu_instance_from_world_mat(
                rleg_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.left_leg.to_gpu_instance_from_world_mat(
                lleg_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.stand_right_side.to_gpu_instance_from_world_mat(
                body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.stand_left_side.to_gpu_instance_from_world_mat(
                body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.stand_waist.to_gpu_instance_from_world_mat(
                body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
        ]);
    } else {
        out.extend_from_slice(&[
            m.head.to_gpu_instance_from_world_mat(
                head_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.body.to_gpu_instance_from_world_mat(
                body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.right_leg.to_gpu_instance_from_world_mat(
                rleg_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.left_leg.to_gpu_instance_from_world_mat(
                lleg_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.stand_right_side.to_gpu_instance_from_world_mat(
                body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.stand_left_side.to_gpu_instance_from_world_mat(
                body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            m.stand_waist.to_gpu_instance_from_world_mat(
                body_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
        ]);
    }
    if !pose.no_base_plate {
        let base_mat = ModelBoxPart::world_matrix_from_pose(
            part_transform,
            MODEL_SCALE,
            m.stand_base.pivot,
            0.0,
            (-pose.yaw_deg).to_radians(),
            0.0,
        );
        out.push(m.stand_base.to_gpu_instance_from_world_mat(
            base_mat, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
        ));
    }
    (root, head_mat)
}

/// Builds and appends a posed 3D Minecraft 1.8.9 `ModelArmorStand` mesh at `world_pos`.
///
/// Respects all 6 Euler part poses, `yaw_deg`, `has_arms`, `no_base_plate`, and `is_small`
/// (`0.5` small scaling grounded at `world_pos[1]`).
pub fn build_armor_stand_mesh(
    world_pos: [f32; 3],
    pose: &ArmorStandPose,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut model = ModelArmorStand::new();
    model.set_pose(pose);
    model.append_mesh(world_pos, pose, verts, indices);
}

// ============================================================================
// 3. Enchantment Glint UV Transform (`RenderItem` & `LayerArmorBase`)
// ============================================================================

/// Vanilla resource path for the enchantment glint texture (`RenderItem.RES_ITEM_GLINT` &
/// `LayerArmorBase.ENCHANTED_ITEM_GLINT_RES`).
pub const ENCHANTED_ITEM_GLINT_TEXTURE: &str = "textures/misc/enchanted_item_glint.png";

/// Exact vanilla `RenderItem.renderEffect` packed ARGB tint (`-8372020 == 0xFF8040CC`).
pub const ITEM_GLINT_COLOR_ARGB: u32 = 0xFF80_40CC;

/// Exact vanilla `RenderItem.renderEffect` normalized RGBA tint (`#8040CC`, `A = 1.0`).
pub const ITEM_GLINT_COLOR: [f32; 4] = [
    0x80 as f32 / 255.0,
    0x40 as f32 / 255.0,
    0xCC as f32 / 255.0,
    1.0,
];

/// Exact vanilla `LayerArmorBase.renderGlint` normalized RGBA tint (`0.76 * [0.5, 0.25, 0.8]`).
pub const ARMOR_GLINT_COLOR: [f32; 4] = [0.5 * 0.76, 0.25 * 0.76, 0.8 * 0.76, 1.0];

/// Exact vanilla `RenderItem.renderEffect` pass 0 scroll period in milliseconds (`3000 ms`).
pub const ITEM_GLINT_PERIOD_0_MS: u64 = 3000;

/// Exact vanilla `RenderItem.renderEffect` pass 1 scroll period in milliseconds (`4873 ms`).
pub const ITEM_GLINT_PERIOD_1_MS: u64 = 4873;

/// Exact vanilla `RenderItem.renderEffect` pass 0 rotation angle in degrees (`-50°`).
pub const ITEM_GLINT_ANGLE_0_DEG: f32 = -50.0;

/// Exact vanilla `RenderItem.renderEffect` pass 1 rotation angle in degrees (`+10°`).
pub const ITEM_GLINT_ANGLE_1_DEG: f32 = 10.0;

/// Exact vanilla `RenderItem.renderEffect` texture scale factor (`8.0`).
pub const ITEM_GLINT_SCALE: f32 = 8.0;

/// Exact vanilla `LayerArmorBase.renderGlint` texture scale factor (`1.0 / 3.0 = 0.33333334`).
pub const ARMOR_GLINT_SCALE: f32 = 0.333_333_34;

/// UV scroll, rotation, scale, and purple tint parameters for one enchantment glint render pass.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GlintPassParams {
    /// Horizontal UV translation offset applied in texture space.
    pub uv_offset_u: f32,
    /// Vertical UV translation offset applied in texture space.
    pub uv_offset_v: f32,
    /// Counter-clockwise UV rotation angle around `+Z` in degrees.
    pub angle_deg: f32,
    /// Uniform UV texture coordinate scale.
    pub scale: f32,
    /// RGBA purple glint tint multiplier.
    pub color: [f32; 4],
}

impl GlintPassParams {
    /// Builds the exact `RenderItem.renderEffect` `GL_TEXTURE` matrix:
    /// `S(scale) * T(uv_offset_u, uv_offset_v, 0) * Rz(angle_deg)`.
    #[must_use]
    pub fn item_uv_matrix(&self) -> Mat4 {
        Mat4::from_scale(Vec3::splat(self.scale))
            * Mat4::from_translation(Vec3::new(self.uv_offset_u, self.uv_offset_v, 0.0))
            * crate::box_mesh::fast_rot_z(self.angle_deg.to_radians())
    }

    /// Builds the exact `LayerArmorBase.renderGlint` `GL_TEXTURE` matrix:
    /// `S(scale) * Rz(angle_deg) * T(uv_offset_u, uv_offset_v, 0)`.
    #[must_use]
    pub fn armor_uv_matrix(&self) -> Mat4 {
        Mat4::from_scale(Vec3::splat(self.scale))
            * crate::box_mesh::fast_rot_z(self.angle_deg.to_radians())
            * Mat4::from_translation(Vec3::new(self.uv_offset_u, self.uv_offset_v, 0.0))
    }

    /// Transforms a 2D texture coordinate `[u, v]` using [`Self::item_uv_matrix`].
    #[inline]
    #[must_use]
    pub fn transform_item_uv(&self, uv: [f32; 2]) -> [f32; 2] {
        let out = self.item_uv_matrix() * Vec4::new(uv[0], uv[1], 0.0, 1.0);
        [out.x, out.y]
    }

    /// Transforms a 2D texture coordinate `[u, v]` using [`Self::armor_uv_matrix`].
    #[inline]
    #[must_use]
    pub fn transform_armor_uv(&self, uv: [f32; 2]) -> [f32; 2] {
        let out = self.armor_uv_matrix() * Vec4::new(uv[0], uv[1], 0.0, 1.0);
        [out.x, out.y]
    }
}

/// Computes the two opposing diagonal enchantment glint passes for items at `time_ms`
/// (`RenderItem.renderEffect` lines 148-161):
/// - Pass 0: `3000 ms` period, `+u` scroll `(time_ms % 3000) / 3000.0 / 8.0`, `-50°`, scale `8.0`, `#8040CC`.
/// - Pass 1: `4873 ms` period, `-u` scroll `-(time_ms % 4873) / 4873.0 / 8.0`, `+10°`, scale `8.0`, `#8040CC`.
#[cfg(test)]
#[must_use]
fn compute_item_glint_passes(time_ms: u64) -> [GlintPassParams; 2] {
    let u0 = (time_ms % ITEM_GLINT_PERIOD_0_MS) as f32
        / (ITEM_GLINT_PERIOD_0_MS as f32)
        / ITEM_GLINT_SCALE;
    let u1 = (time_ms % ITEM_GLINT_PERIOD_1_MS) as f32
        / (ITEM_GLINT_PERIOD_1_MS as f32)
        / ITEM_GLINT_SCALE;

    [
        GlintPassParams {
            uv_offset_u: u0,
            uv_offset_v: 0.0,
            angle_deg: ITEM_GLINT_ANGLE_0_DEG,
            scale: ITEM_GLINT_SCALE,
            color: ITEM_GLINT_COLOR,
        },
        GlintPassParams {
            uv_offset_u: -u1,
            uv_offset_v: 0.0,
            angle_deg: ITEM_GLINT_ANGLE_1_DEG,
            scale: ITEM_GLINT_SCALE,
            color: ITEM_GLINT_COLOR,
        },
    ]
}

/// Computes the two opposing diagonal enchantment glint passes for worn armor at `age_in_ticks`
/// (`LayerArmorBase.renderGlint` lines 88-110):
/// - Pass 0: `+30°`, `v = age_in_ticks * 0.001 * 20.0`, scale `1/3`, `0.76 * [0.5, 0.25, 0.8]`.
/// - Pass 1: `-30°`, `v = age_in_ticks * 0.004 * 20.0`, scale `1/3`, `0.76 * [0.5, 0.25, 0.8]`.
#[cfg(test)]
#[must_use]
fn compute_armor_glint_passes(age_in_ticks: f32) -> [GlintPassParams; 2] {
    [
        GlintPassParams {
            uv_offset_u: 0.0,
            uv_offset_v: age_in_ticks * 0.001 * 20.0,
            angle_deg: 30.0,
            scale: ARMOR_GLINT_SCALE,
            color: ARMOR_GLINT_COLOR,
        },
        GlintPassParams {
            uv_offset_u: 0.0,
            uv_offset_v: age_in_ticks * 0.004 * 20.0,
            angle_deg: -30.0,
            scale: ARMOR_GLINT_SCALE,
            color: ARMOR_GLINT_COLOR,
        },
    ]
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_valid_entity_mesh(label: &str, verts: &[EntityVertex], indices: &[u32]) {
        assert!(!verts.is_empty(), "{label}: empty vertices");
        assert!(!indices.is_empty(), "{label}: empty indices");
        assert_eq!(indices.len() % 3, 0, "{label}: indices not a multiple of 3");
        for &idx in indices {
            assert!(
                (idx as usize) < verts.len(),
                "{label}: index {idx} out of bounds ({})",
                verts.len()
            );
        }
        for (i, v) in verts.iter().enumerate() {
            assert!(
                v.pos.iter().all(|c| c.is_finite()),
                "{label}: v{i} non-finite pos {:?}",
                v.pos
            );
            assert!(
                v.uv.iter().all(|c| c.is_finite()),
                "{label}: v{i} non-finite uv {:?}",
                v.uv
            );
            assert!(
                v.normal.iter().all(|c| c.is_finite()),
                "{label}: v{i} non-finite normal {:?}",
                v.normal
            );
            assert!(
                (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                "{label}: v{i} UV out of [0,1]: {:?}",
                v.uv
            );
            let n_len = Vec3::from(v.normal).length();
            assert!(
                (n_len - 1.0).abs() < 1e-4,
                "{label}: v{i} non-unit normal len={n_len}"
            );
        }
    }

    #[test]
    fn map_color_palette_and_shade_math_match_vanilla_1_8_9() {
        assert_eq!(MAP_COLOR_PALETTE.len(), 36);
        // Spot-check exact MapColor.java hex values.
        assert_eq!(MAP_COLOR_PALETTE[0], 0x000000); // air
        assert_eq!(MAP_COLOR_PALETTE[1], 0x7FB238); // grass
        assert_eq!(MAP_COLOR_PALETTE[4], 0xFF0000); // tnt
        assert_eq!(MAP_COLOR_PALETTE[8], 0xFFFFFF); // snow
        assert_eq!(MAP_COLOR_PALETTE[12], 0x4040FF); // water
        assert_eq!(MAP_COLOR_PALETTE[33], 0x00D93A); // emerald
        assert_eq!(MAP_COLOR_PALETTE[34], 0x815631); // obsidian/podzol
        assert_eq!(MAP_COLOR_PALETTE[35], 0x700200); // netherrack

        // Bytes 0..4 (airColor) decode to transparent [0, 0, 0, 0].
        for b in 0..4u8 {
            assert_eq!(decode_map_color_rgba(b), [0, 0, 0, 0]);
        }

        // Extended post-1.8.9 MapColor IDs (36..=61 -> byte 144..=247) decode to opaque RGB
        // instead of transparent holes on multi-version servers, while >= 62 stay transparent.
        assert_eq!(
            decode_map_color_rgba(36 * 4 + 2),
            [0xD1, 0xB1, 0xA1, 255]
        );
        assert_eq!(
            decode_map_color_rgba(61 * 4 + 2),
            [0x7F, 0xA7, 0x96, 255]
        );
        assert_eq!(decode_map_color_rgba(62 * 4), [0, 0, 0, 0]);
        assert_eq!(decode_map_color_rgba(255), [0, 0, 0, 0]);

        // Snow (ID 8 = 0xFFFFFF) directly reflects exact shade multipliers 180, 220, 255, 135.
        assert_eq!(decode_map_color_rgba(8 * 4 + 0), [180, 180, 180, 255]);
        assert_eq!(decode_map_color_rgba(8 * 4 + 1), [220, 220, 220, 255]);
        assert_eq!(decode_map_color_rgba(8 * 4 + 2), [255, 255, 255, 255]);
        assert_eq!(decode_map_color_rgba(8 * 4 + 3), [135, 135, 135, 255]);

        // Grass (ID 1 = 0x7FB238 = [127, 178, 56]): verify integer truncation matches Java.
        assert_eq!(
            decode_map_color_rgba(1 * 4 + 0),
            [
                (127 * 180 / 255) as u8,
                (178 * 180 / 255) as u8,
                (56 * 180 / 255) as u8,
                255
            ]
        );
        assert_eq!(
            decode_map_color_rgba(1 * 4 + 1),
            [
                (127 * 220 / 255) as u8,
                (178 * 220 / 255) as u8,
                (56 * 220 / 255) as u8,
                255
            ]
        );
        assert_eq!(decode_map_color_rgba(1 * 4 + 2), [127, 178, 56, 255]);
        assert_eq!(
            decode_map_color_rgba(1 * 4 + 3),
            [
                (127 * 135 / 255) as u8,
                (178 * 135 / 255) as u8,
                (56 * 135 / 255) as u8,
                255
            ]
        );
    }

    #[test]
    fn client_map_state_s34_partial_subrect_updates_and_decorations() {
        let mut state = ClientMapState::new(42);
        assert_eq!(state.map_id, 42);
        assert_eq!(state.rgba.len(), MAP_RGBA_BYTE_LEN);
        assert!(!state.dirty);

        // Apply a 3x2 partial sub-rectangle at (x_off=10, z_off=20).
        let grass_full = 1 * 4 + 2; // 6 -> [127, 178, 56, 255]
        let water_mid = 12 * 4 + 1; // 49
        let tnt_dark = 4 * 4 + 3; // 19 -> [135, 0, 0, 255]
        let subrect = [
            grass_full, water_mid, tnt_dark, // row z=20 (dx=0,1,2)
            tnt_dark, grass_full, 0,         // row z=21 (dx=0,1,2)
        ];
        let deco = MapDecoration::from_s34_bytes((MAP_ICON_GREEN_ARROW << 4) | 4, -64, 32);
        assert_eq!(deco.icon_type, MAP_ICON_GREEN_ARROW);
        assert_eq!(deco.rotation, 4);
        assert_eq!(deco.to_s34_bytes(), ((MAP_ICON_GREEN_ARROW << 4) | 4, -64, 32));
        assert_eq!(deco.canvas_pos(), [32.0, 80.0]);
        assert!((deco.rotation_deg() - 90.0).abs() < 1e-5);
        assert_eq!(deco.icon_uv_rect(), [0.25, 0.0, 0.5, 0.25]);

        state.apply_s34_update(2, 3, 2, 10, 20, &subrect, vec![deco]);
        assert_eq!(state.scale, 2);
        assert!(state.dirty);
        assert_eq!(state.decorations.len(), 1);

        // Verify exact row-major placement and untouched neighbor pixels.
        assert_eq!(state.pixel_color_byte(9, 20), Some(0));
        assert_eq!(state.pixel_color_byte(10, 20), Some(grass_full));
        assert_eq!(state.pixel_color_byte(11, 20), Some(water_mid));
        assert_eq!(state.pixel_color_byte(12, 20), Some(tnt_dark));
        assert_eq!(state.pixel_color_byte(13, 20), Some(0));
        assert_eq!(state.pixel_color_byte(10, 21), Some(tnt_dark));
        assert_eq!(state.pixel_color_byte(11, 21), Some(grass_full));
        assert_eq!(state.pixel_color_byte(12, 21), Some(0));

        // Decode RGBA and verify dirty flag clears + pixels match.
        let rgba_len = state.decode_rgba().len();
        assert_eq!(rgba_len, MAP_RGBA_BYTE_LEN);
        assert!(!state.dirty);
        assert_eq!(state.pixel_rgba(10, 20), Some([127, 178, 56, 255]));
        assert_eq!(state.pixel_rgba(12, 20), Some([135, 0, 0, 255]));
        assert_eq!(state.pixel_rgba(12, 21), Some([0, 0, 0, 0]));
        assert_eq!(state.pixel_rgba(0, 0), Some([0, 0, 0, 0]));

        // Columns = 0 update refreshes decorations without dirtying pixel buffer.
        let player_deco = MapDecoration {
            icon_type: MAP_ICON_WHITE_ARROW,
            x: 0,
            z: 0,
            rotation: 8,
        };
        state.apply_s34_update(2, 0, 0, 0, 0, &[], vec![player_deco]);
        assert!(!state.dirty);
        assert_eq!(state.decorations, vec![player_deco]);
        // Existing pixels remain intact.
        assert_eq!(state.pixel_color_byte(10, 20), Some(grass_full));

        // Edge-clipped sub-rectangle (starting at 127, 127 with 4x4 data) must not panic.
        state.apply_s34_update(2, 4, 4, 127, 127, &[8 * 4 + 2; 16], vec![]);
        assert!(state.dirty);
        assert_eq!(state.pixel_color_byte(127, 127), Some(8 * 4 + 2));
        state.decode_rgba();
        assert_eq!(state.pixel_rgba(127, 127), Some([255, 255, 255, 255]));
    }

    #[test]
    fn first_person_map_quad_and_decorations_have_valid_geometry_and_camera_facing_normals() {
        // Pitch curve checks: looking straight ahead (0°) -> 1.0, looking down (50°) -> 0.0.
        assert!((get_map_angle_from_pitch(0.0) - 1.0).abs() < 1e-6);
        assert!(get_map_angle_from_pitch(50.0).abs() < 1e-6);
        let mid_angle = get_map_angle_from_pitch(27.0);
        assert!(mid_angle > 0.4 && mid_angle < 0.6);

        let mut verts = Vec::new();
        let mut indices = Vec::new();
        // Looking downward at the held map (pitch = 50° -> map held upright directly facing camera).
        build_first_person_map_mesh(50.0, 0.0, 1.0, &mut verts, &mut indices);
        assert_eq!(verts.len(), FIRST_PERSON_MAP_VERTEX_COUNT);
        assert_eq!(indices.len(), FIRST_PERSON_MAP_INDEX_COUNT);
        assert_valid_entity_mesh("FirstPersonMap", &verts, &indices);

        // Both parchment [0..4] and canvas [4..8] sit in front of the camera (Z < 0)
        // with normals pointing directly back toward the camera (+Z).
        for v in &verts {
            assert!(v.pos[2] < -0.5, "map should be in front of camera: {:?}", v.pos);
            assert!(
                v.normal[2] > 0.99,
                "upright map normal should face camera (+Z): {:?}",
                v.normal
            );
        }

        // Map canvas (z = -0.01 in canvas space) sits slightly closer to camera (+Z) than parchment.
        let parchment_z = verts[0].pos[2];
        let canvas_z = verts[4].pos[2];
        assert!(
            canvas_z > parchment_z,
            "canvas z ({canvas_z}) should be closer to camera than parchment z ({parchment_z})"
        );

        // Parchment spans a larger area than the 128x128 canvas ([-7..135] vs [0..128]).
        let span_x = |slice: &[EntityVertex]| -> f32 {
            let min_x = slice.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
            let max_x = slice
                .iter()
                .map(|v| v.pos[0])
                .fold(f32::NEG_INFINITY, f32::max);
            max_x - min_x
        };
        assert!(span_x(&verts[0..4]) > span_x(&verts[4..8]));

        // Lowering equip_progress (0.0) drops the map downward in view space (-Y).
        let mut v_low = Vec::new();
        let mut i_low = Vec::new();
        build_first_person_map_mesh(50.0, 0.0, 0.0, &mut v_low, &mut i_low);
        assert!(v_low[0].pos[1] < verts[0].pos[1] - 1.0);

        // Swinging visibly moves/rotates the map.
        let mut v_swing = Vec::new();
        let mut i_swing = Vec::new();
        build_first_person_map_mesh(20.0, 0.5, 1.0, &mut v_swing, &mut i_swing);
        assert_valid_entity_mesh("FirstPersonMapSwing", &v_swing, &i_swing);
        let swing_delta = (Vec3::from(v_swing[0].pos) - Vec3::from(verts[0].pos)).length();
        assert!(swing_delta > 0.1);

        // Verify parchment frame UVs stay distinct from [0..1]^2 canvas UVs so map pixels do not
        // overwrite the parchment border, and split builders emit clean Pass 5 quads.
        let parchment_max_u = verts[0..4].iter().map(|v| v.uv[0]).fold(0.0_f32, f32::max);
        let canvas_max_u = verts[4..8].iter().map(|v| v.uv[0]).fold(0.0_f32, f32::max);
        assert!(
            parchment_max_u < 0.1 && (canvas_max_u - 1.0).abs() < 1e-6,
            "parchment_max_u={parchment_max_u}, canvas_max_u={canvas_max_u}"
        );
        let mut split_v = Vec::new();
        let mut split_i = Vec::new();
        let parts = build_first_person_map_mesh_parts(
            50.0,
            0.0,
            1.0,
            [0.0, 0.0, 1.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
            &mut split_v,
            &mut split_i,
        );
        assert_eq!(parts.parchment_index_range, 0..6);
        assert_eq!(parts.canvas_index_range, 6..12);
        assert_valid_entity_mesh("FirstPersonMapParts", &split_v, &split_i);

        // compose_rgba_over_parchment preserves parchment background on unexplored cells.
        let mut map_state = ClientMapState::new(7);
        map_state.apply_s34_update(0, 1, 1, 0, 0, &[4 * 4 + 2], vec![]);
        let composed = map_state.compose_rgba_over_parchment(&[]);
        assert_eq!(composed.len(), MAP_RGBA_BYTE_LEN);
        assert_eq!(&composed[0..4], &[255, 0, 0, 255]); // explored TNT red
        assert_eq!(&composed[4..8], &MAP_PARCHMENT_FALLBACK_RGBA); // unexplored parchment

        // Decorations mesh filter check: in_item_frame=true emits only icon_type==1.
        let map_tf = first_person_map_transform(50.0, 0.0, 1.0);
        let decos = [
            MapDecoration {
                icon_type: MAP_ICON_WHITE_ARROW,
                x: 0,
                z: 0,
                rotation: 0,
            },
            MapDecoration {
                icon_type: MAP_ICON_GREEN_ARROW,
                x: 20,
                z: -10,
                rotation: 4,
            },
        ];
        let mut dv_hand = Vec::new();
        let mut di_hand = Vec::new();
        build_map_decorations_mesh(map_tf, &decos, false, &mut dv_hand, &mut di_hand);
        assert_eq!(dv_hand.len(), 8);
        assert_eq!(di_hand.len(), 12);
        assert_valid_entity_mesh("MapDecoHand", &dv_hand, &di_hand);

        let mut dv_frame = Vec::new();
        let mut di_frame = Vec::new();
        build_map_decorations_mesh(map_tf, &decos, true, &mut dv_frame, &mut di_frame);
        assert_eq!(dv_frame.len(), 4);
        assert_eq!(di_frame.len(), 6);
    }

    #[test]
    fn first_person_map_arms_hold_both_bottom_corners_and_support_slim_vs_classic() {
        let mut classic_v = Vec::new();
        let mut classic_i = Vec::new();
        build_first_person_map_arms_mesh(50.0, 0.0, 1.0, false, &mut classic_v, &mut classic_i);
        assert_eq!(classic_v.len(), FIRST_PERSON_MAP_ARMS_VERTEX_COUNT);
        assert_eq!(classic_i.len(), FIRST_PERSON_MAP_ARMS_INDEX_COUNT);
        assert_valid_entity_mesh("FirstPersonMapArmsClassic", &classic_v, &classic_i);

        let right_arm = &classic_v[0..BOX_VERTEX_COUNT];
        let right_wear = &classic_v[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT];
        let left_arm = &classic_v[2 * BOX_VERTEX_COUNT..3 * BOX_VERTEX_COUNT];
        let left_wear = &classic_v[3 * BOX_VERTEX_COUNT..4 * BOX_VERTEX_COUNT];

        // Right arm sits on the +X (right) bottom side in front of camera (-Z),
        // left arm sits on the -X (left) bottom side in front of camera (-Z).
        let avg_pos = |slice: &[EntityVertex]| -> Vec3 {
            slice.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / (slice.len() as f32)
        };
        let r_center = avg_pos(right_arm);
        let l_center = avg_pos(left_arm);
        assert!(r_center.x > 0.2, "right map arm should be on +X side: {r_center:?}");
        assert!(l_center.x < -0.2, "left map arm should be on -X side: {l_center:?}");
        assert!(r_center.y < 0.0 && l_center.y < 0.0, "both map arms should hold bottom corners");
        assert!(r_center.z < -0.4 && l_center.z < -0.4, "both map arms should sit in front of camera");

        // Exact 64x64 skin UV regions for right/left arms and armwear.
        for v in right_arm {
            assert!((40.0 / 64.0 - 1e-6..=56.0 / 64.0 + 1e-6).contains(&v.uv[0]));
            assert!((16.0 / 64.0 - 1e-6..=32.0 / 64.0 + 1e-6).contains(&v.uv[1]));
        }
        for v in right_wear {
            assert!((40.0 / 64.0 - 1e-6..=56.0 / 64.0 + 1e-6).contains(&v.uv[0]));
            assert!((32.0 / 64.0 - 1e-6..=48.0 / 64.0 + 1e-6).contains(&v.uv[1]));
        }
        for v in left_arm {
            assert!((32.0 / 64.0 - 1e-6..=48.0 / 64.0 + 1e-6).contains(&v.uv[0]));
            assert!((48.0 / 64.0 - 1e-6..=64.0 / 64.0 + 1e-6).contains(&v.uv[1]));
        }
        for v in left_wear {
            assert!((48.0 / 64.0 - 1e-6..=64.0 / 64.0 + 1e-6).contains(&v.uv[0]));
            assert!((48.0 / 64.0 - 1e-6..=64.0 / 64.0 + 1e-6).contains(&v.uv[1]));
        }

        // Slim 3px Alex arms produce distinct narrower geometry/UVs from classic 4px Steve arms.
        let mut slim_v = Vec::new();
        let mut slim_i = Vec::new();
        build_first_person_map_arms_mesh(50.0, 0.0, 1.0, true, &mut slim_v, &mut slim_i);
        assert_eq!(slim_v.len(), FIRST_PERSON_MAP_ARMS_VERTEX_COUNT);
        assert_valid_entity_mesh("FirstPersonMapArmsSlim", &slim_v, &slim_i);
        assert_ne!(classic_v, slim_v);
        let slim_right_max_u = slim_v[0..BOX_VERTEX_COUNT]
            .iter()
            .map(|v| v.uv[0])
            .fold(0.0_f32, f32::max);
        let classic_right_max_u = right_arm
            .iter()
            .map(|v| v.uv[0])
            .fold(0.0_f32, f32::max);
        // 3px Alex right arm spans u = 40..(40+4+3+4+3=54) vs 4px Steve 40..56.
        assert!((slim_right_max_u - 54.0 / 64.0).abs() < 1e-5);
        assert!((classic_right_max_u - 56.0 / 64.0).abs() < 1e-5);

        // Non-finite inputs safely emit nothing.
        let mut bad_v = Vec::new();
        let mut bad_i = Vec::new();
        build_first_person_map_arms_mesh(f32::NAN, 0.0, 1.0, false, &mut bad_v, &mut bad_i);
        assert!(bad_v.is_empty());
    }

    #[test]
    fn armor_stand_default_pose_parts_flags_grounding_and_small_scaling() {
        let default_pose = ArmorStandPose::default();
        assert_eq!(default_pose.head, [0.0, 0.0, 0.0]);
        assert_eq!(default_pose.body, [0.0, 0.0, 0.0]);
        assert_eq!(default_pose.left_arm, [-10.0, 0.0, -10.0]);
        assert_eq!(default_pose.right_arm, [-15.0, 0.0, 10.0]);
        assert_eq!(default_pose.left_leg, [-1.0, 0.0, -1.0]);
        assert_eq!(default_pose.right_leg, [1.0, 0.0, 1.0]);
        assert!(!default_pose.is_small);
        assert!(!default_pose.has_arms);
        assert!(!default_pose.no_base_plate);
        assert!(!default_pose.is_marker);
        assert_eq!(default_pose.bounding_box_size(), (0.5, 1.975));

        // Default pose: 8 parts (no arms, with base plate).
        let mut v_default = Vec::new();
        let mut i_default = Vec::new();
        build_armor_stand_mesh([4.0, 64.0, -2.0], &default_pose, &mut v_default, &mut i_default);
        assert_eq!(v_default.len(), 8 * BOX_VERTEX_COUNT);
        assert_eq!(i_default.len(), 8 * BOX_INDEX_COUNT);
        assert_valid_entity_mesh("ArmorStandDefault", &v_default, &i_default);

        // Verify grounded base plate at y = 64.0 + 0.0078125 (`-1.5078125F`) and full height = 30 px = 1.875 blocks.
        let min_y = v_default.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        let max_y = v_default
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((min_y - (64.0 + 0.0078125)).abs() < 1e-4, "min_y={min_y}");
        assert!(((max_y - min_y) - 1.875).abs() < 1e-4, "height={}", max_y - min_y);

        // Outward normals on every box of the armor stand.
        for box_verts in v_default.chunks_exact(BOX_VERTEX_COUNT) {
            let center = box_verts
                .iter()
                .map(|v| Vec3::from(v.pos))
                .sum::<Vec3>()
                / (BOX_VERTEX_COUNT as f32);
            for face in 0..6 {
                let q = &box_verts[face * 4..(face + 1) * 4];
                let fc = (Vec3::from(q[0].pos)
                    + Vec3::from(q[1].pos)
                    + Vec3::from(q[2].pos)
                    + Vec3::from(q[3].pos))
                    * 0.25;
                assert!(
                    Vec3::from(q[0].normal).dot(fc - center) > 0.0,
                    "ArmorStand face {face} normal points inward"
                );
            }
        }

        // Full 10 parts when has_arms = true and no_base_plate = false.
        let with_arms = ArmorStandPose {
            has_arms: true,
            ..default_pose
        };
        let mut v_arms = Vec::new();
        let mut i_arms = Vec::new();
        build_armor_stand_mesh([0.0, 0.0, 0.0], &with_arms, &mut v_arms, &mut i_arms);
        assert_eq!(v_arms.len(), 10 * BOX_VERTEX_COUNT);
        assert_eq!(i_arms.len(), 10 * BOX_INDEX_COUNT);
        assert_valid_entity_mesh("ArmorStandWithArms", &v_arms, &i_arms);

        // 7 parts when has_arms = false and no_base_plate = true.
        let no_plate = ArmorStandPose {
            no_base_plate: true,
            ..default_pose
        };
        let mut v_no_plate = Vec::new();
        let mut i_no_plate = Vec::new();
        build_armor_stand_mesh([0.0, 0.0, 0.0], &no_plate, &mut v_no_plate, &mut i_no_plate);
        assert_eq!(v_no_plate.len(), 7 * BOX_VERTEX_COUNT);
        assert_eq!(i_no_plate.len(), 7 * BOX_INDEX_COUNT);

        // Small armor stand: body/limbs at `0.5` scale grounded at world_pos[1] + 0.0078125,
        // head at `0.75` scale (`ModelBiped.render` child head scale: top = 10.0078125 + 1.5 - 0.75*(1.0 - 6/16) = 11.0390625).
        let small_pose = ArmorStandPose {
            is_small: true,
            has_arms: true,
            ..default_pose
        };
        assert_eq!(small_pose.bounding_box_size(), (0.25, 0.9875));
        let mut v_small = Vec::new();
        let mut i_small = Vec::new();
        build_armor_stand_mesh([0.0, 10.0, 0.0], &small_pose, &mut v_small, &mut i_small);
        assert_valid_entity_mesh("ArmorStandSmall", &v_small, &i_small);
        let small_min_y = v_small.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        let small_max_y = v_small
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((small_min_y - (10.0 + 0.0078125)).abs() < 1e-4, "small_min_y={small_min_y}");
        // Head top at `0.75` scale is `0.75 * (16 - 6) / 16` from `y = 24/16`: total height = 1.5 - 0.75*(10/16) = 1.03125.
        assert!(
            ((small_max_y - small_min_y) - 1.03125).abs() < 1e-4,
            "small height={} expected 1.03125 (0.75 head scale)",
            small_max_y - small_min_y
        );

        // Stone base plate stays world-axis-aligned regardless of yaw_deg (`standBase.rotateY = -yaw`).
        let yawed = ArmorStandPose {
            yaw_deg: 37.0,
            ..default_pose
        };
        let mut v_yaw = Vec::new();
        let mut i_yaw = Vec::new();
        build_armor_stand_mesh([0.0, 0.0, 0.0], &yawed, &mut v_yaw, &mut i_yaw);
        let base_slice = &v_yaw[7 * BOX_VERTEX_COUNT..8 * BOX_VERTEX_COUNT];
        let base_min_x = base_slice.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
        let base_max_x = base_slice
            .iter()
            .map(|v| v.pos[0])
            .fold(f32::NEG_INFINITY, f32::max);
        let base_min_z = base_slice.iter().map(|v| v.pos[2]).fold(f32::INFINITY, f32::min);
        let base_max_z = base_slice
            .iter()
            .map(|v| v.pos[2])
            .fold(f32::NEG_INFINITY, f32::max);
        // 12 px = 0.75 blocks -> [-0.375, +0.375] on both X and Z axes!
        assert!((base_min_x - (-0.375)).abs() < 1e-4, "base_min_x={base_min_x}");
        assert!((base_max_x - 0.375).abs() < 1e-4, "base_max_x={base_max_x}");
        assert!((base_min_z - (-0.375)).abs() < 1e-4, "base_min_z={base_min_z}");
        assert!((base_max_z - 0.375).abs() < 1e-4, "base_max_z={base_max_z}");

        // Custom pose Euler rotation visibly moves head & right arm.
        let custom_pose = ArmorStandPose {
            head: [30.0, 45.0, -15.0],
            right_arm: [-90.0, 0.0, 20.0],
            has_arms: true,
            ..default_pose
        };
        let mut v_custom = Vec::new();
        let mut i_custom = Vec::new();
        build_armor_stand_mesh([0.0, 0.0, 0.0], &custom_pose, &mut v_custom, &mut i_custom);
        assert_valid_entity_mesh("ArmorStandCustomPose", &v_custom, &i_custom);
        let head_delta: f32 = v_arms[..BOX_VERTEX_COUNT]
            .iter()
            .zip(&v_custom[..BOX_VERTEX_COUNT])
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(head_delta > 0.5, "head pose delta too small: {head_delta}");

        // Metadata flag round-trip and marker bounding box.
        let mut flag_pose = ArmorStandPose::default();
        let all_flags = ARMOR_STAND_FLAG_SMALL
            | ARMOR_STAND_FLAG_SHOW_ARMS
            | ARMOR_STAND_FLAG_NO_BASE_PLATE
            | ARMOR_STAND_FLAG_MARKER;
        flag_pose.apply_metadata_flags(all_flags);
        assert_eq!(flag_pose.metadata_flags(), all_flags);
        assert_eq!(flag_pose.bounding_box_size(), (0.0, 0.0));
    }

    #[test]
    fn enchantment_glint_passes_match_vanilla_periods_angles_and_purple_tint() {
        // Verify exact -8372020 == 0xFF8040CC two's complement equivalence.
        assert_eq!((-8_372_020_i32) as u32, ITEM_GLINT_COLOR_ARGB);
        assert_eq!(ITEM_GLINT_COLOR_ARGB & 0x00FF_FFFF, 0x8040CC);

        let p0 = compute_item_glint_passes(0);
        assert_eq!(p0[0].uv_offset_u, 0.0);
        assert_eq!(p0[0].uv_offset_v, 0.0);
        assert_eq!(p0[0].angle_deg, -50.0);
        assert_eq!(p0[0].scale, 8.0);
        assert_eq!(p0[0].color, ITEM_GLINT_COLOR);

        assert_eq!(p0[1].uv_offset_u, 0.0);
        assert_eq!(p0[1].uv_offset_v, 0.0);
        assert_eq!(p0[1].angle_deg, 10.0);
        assert_eq!(p0[1].scale, 8.0);
        assert_eq!(p0[1].color, ITEM_GLINT_COLOR);

        // Half-period for pass 0 (1500 ms) -> u_offset = 0.5 / 8.0 = 0.0625.
        let p_half = compute_item_glint_passes(1500);
        assert!((p_half[0].uv_offset_u - 0.0625).abs() < 1e-6);
        // Pass 1 scrolls in the opposite (-u) direction.
        let expected_u1 = -(1500.0_f32 / 4873.0 / 8.0);
        assert!((p_half[1].uv_offset_u - expected_u1).abs() < 1e-6);

        // Period wrap checks: pass 0 wraps cleanly at 3000 ms, pass 1 wraps cleanly at 4873 ms.
        let p_wrap0 = compute_item_glint_passes(3000);
        assert_eq!(p_wrap0[0].uv_offset_u, 0.0);
        assert!(p_wrap0[1].uv_offset_u < 0.0);

        let p_wrap1 = compute_item_glint_passes(4873);
        assert_eq!(p_wrap1[1].uv_offset_u, 0.0);
        assert!(p_wrap1[0].uv_offset_u > 0.0);

        // Verify item_uv_matrix scales u_offset back by 8.0 (full 0..1 texture wrap at 3000 ms).
        let uv_at_half = p_half[0].transform_item_uv([0.0, 0.0]);
        assert!((uv_at_half[0] - 0.5).abs() < 1e-5);
        assert!(uv_at_half[1].abs() < 1e-5);

        // Armor glint passes (LayerArmorBase.renderGlint).
        let armor = compute_armor_glint_passes(10.0);
        assert_eq!(armor[0].angle_deg, 30.0);
        assert_eq!(armor[1].angle_deg, -30.0);
        assert!((armor[0].uv_offset_v - 0.2).abs() < 1e-6);
        assert!((armor[1].uv_offset_v - 0.8).abs() < 1e-6);
        assert_eq!(armor[0].scale, ARMOR_GLINT_SCALE);
        assert_eq!(armor[0].color, ARMOR_GLINT_COLOR);
        let armor_uv = armor[0].transform_armor_uv([0.0, 0.0]);
        assert!(armor_uv[0].is_finite() && armor_uv[1].is_finite());
    }
}
