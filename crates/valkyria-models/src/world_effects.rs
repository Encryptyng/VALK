//! Vanilla Minecraft 1.8.9 world-effect & entity-layer mesh builders:
//!
//! - [`build_beacon_beam_mesh_scaled`]: multi-segment rotating beacon beam core + translucent aura
//!   (`net.minecraft.client.renderer.tileentity.TileEntityBeaconRenderer`)
//! - [`build_entity_shadow_mesh`]: ground-hugging block-projected entity drop shadow
//!   (`net.minecraft.client.renderer.entity.Render.renderShadow` / `renderShadowBlock`)
//! - [`build_player_cape_mesh`]: 10×16×1 player cape on a 64×32 sheet with velocity pitch/roll & sneak offset
//!   (`net.minecraft.client.renderer.entity.layers.LayerCape` + `ModelPlayer.bipedCape`)
//! - [`build_stuck_arrow_mesh_for_body`]: deterministic `java.util.Random`-seeded stuck arrows
//!   (`net.minecraft.client.renderer.entity.layers.LayerArrow` + `RenderArrow`)
//! - [`build_piston_moving_arm_mesh`]: smooth 2-tick sliding translation for any baked block / piston head quads
//!   (`net.minecraft.client.renderer.tileentity.TileEntityPistonRenderer` + `TileEntityPiston`)
//! - [`build_guardian_beam_mesh`]: rotating Guardian laser cross-ribbon + target starburst with RGB charge cycle
//!   (`net.minecraft.client.renderer.entity.RenderGuardian`)

use crate::geometry::append_quad;
use core::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
use glam::{Mat4, Vec3};

#[cfg(test)]
use crate::armor_layers::{
    ARROW_TEX_HEIGHT, ARROW_TEX_WIDTH, JavaRandom, STUCK_ARROW_INDEX_COUNT,
    STUCK_ARROW_VERTEX_COUNT,
};
#[cfg(test)]
use crate::biped::{
    DEFAULT_COLOR, LIVING_ENTITY_Y_OFFSET, ModelBiped, PLAYER_RENDER_SCALE, PlayerAnimState,
};
use crate::box_mesh::{BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex};
#[cfg(test)]
use crate::box_mesh::{MODEL_SCALE, ModelBoxPart};

// ============================================================================
// Constants
// ============================================================================

/// Vanilla resource path for the beacon beam texture (`TileEntityBeaconRenderer.beaconBeam`).
pub const BEACON_BEAM_TEXTURE: &str = "textures/entity/beacon_beam.png";

/// Inner rotating beacon core radius in blocks (`TileEntityBeaconRenderer.java:43`).
pub const BEACON_CORE_RADIUS: f32 = 0.2;

/// Outer translucent beacon aura minimum XZ coordinate in block space (`TileEntityBeaconRenderer.java:77-78`).
pub const BEACON_AURA_MIN: f32 = 0.2;

/// Outer translucent beacon aura maximum XZ coordinate in block space (`TileEntityBeaconRenderer.java:79-84`).
pub const BEACON_AURA_MAX: f32 = 0.8;

/// Outer translucent beacon aura vertex alpha (`TileEntityBeaconRenderer.java:90-105`: `0.125F`).
pub const BEACON_AURA_ALPHA: f32 = 0.125;

/// Inner core vertices emitted per valid beacon beam segment (`4` quads × `4` vertices).
pub const BEACON_SEGMENT_CORE_VERTEX_COUNT: usize = 16;

/// Inner core indices emitted per valid beacon beam segment (`4` quads × `6` indices).
pub const BEACON_SEGMENT_CORE_INDEX_COUNT: usize = 24;

/// Outer aura vertices emitted per valid beacon beam segment (`4` quads × `4` vertices).
pub const BEACON_SEGMENT_AURA_VERTEX_COUNT: usize = 16;

/// Outer aura indices emitted per valid beacon beam segment (`4` quads × `6` indices).
pub const BEACON_SEGMENT_AURA_INDEX_COUNT: usize = 24;

/// Vanilla resource path for the entity drop shadow texture (`Render.shadowTextures`).
pub const ENTITY_SHADOW_TEXTURE: &str = "textures/misc/shadow.png";

/// Exact vanilla 1.8.9 vertical bias above block top surfaces (`Render.java:189`: `0.015625` = `1/64`).
pub const ENTITY_SHADOW_Y_BIAS: f32 = 0.015_625;

/// Player cape texture sheet width in pixels (`ModelPlayer.java:22`: `64`).
pub const PLAYER_CAPE_TEX_WIDTH: f32 = 64.0;

/// Player cape texture sheet height in pixels (`ModelPlayer.java:22`: `32`).
pub const PLAYER_CAPE_TEX_HEIGHT: f32 = 32.0;

/// Vertices emitted per player cape (`1` cuboid = `24`).
pub const PLAYER_CAPE_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;

/// Indices emitted per player cape (`1` cuboid = `36`).
pub const PLAYER_CAPE_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Render scale factor from `RenderArrow.doRender` (`RenderArrow.java:37`: `0.05625F`).
#[cfg(test)]
const ARROW_RENDER_SCALE: f32 = 0.05625;

/// Vanilla resource path for the Guardian laser beam texture (`RenderGuardian.GUARDIAN_BEAM_TEXTURE`).
pub const GUARDIAN_BEAM_TEXTURE: &str = "textures/entity/guardian_beam.png";

/// Guardian laser beam cross-ribbon half-width in blocks (`RenderGuardian.java:96`: `0.2`).
pub const GUARDIAN_BEAM_RADIUS: f32 = 0.2;

/// Vertices emitted per Guardian laser beam (`2` double-sided cross ribbons + `1` double-sided
/// target starburst cap = `6` quads × `4` vertices = `24`).
pub const GUARDIAN_BEAM_VERTEX_COUNT: usize = 24;

/// Indices emitted per Guardian laser beam (`6` quads × `6` indices = `36`).
pub const GUARDIAN_BEAM_INDEX_COUNT: usize = 36;

// ============================================================================
// 1. Multi-Segment Beacon Beam (TileEntityBeaconRenderer.java:24-114)
// ============================================================================

/// One vertical colored segment of a Minecraft 1.8.9 beacon beam (`TileEntityBeacon.BeamSegment`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BeaconBeamSegment {
    /// Vertical start offset above the beacon block's `by` (in blocks, e.g. `0.0`, `1.0`, ...).
    pub y_offset: f32,
    /// Height of this beam segment in blocks (e.g. `256.0` for the topmost segment).
    pub height: f32,
    /// Linear RGB tint color `[r, g, b]` in `0.0..=1.0` (white `[1, 1, 1]` or stained-glass tint).
    pub color_rgb: [f32; 3],
}

impl BeaconBeamSegment {
    /// Creates a new beacon beam segment starting at `y_offset` with `height` and RGB tint `color_rgb`.
    #[inline]
    #[must_use]
    pub const fn new(y_offset: f32, height: f32, color_rgb: [f32; 3]) -> Self {
        Self {
            y_offset,
            height,
            color_rgb,
        }
    }
}

/// Builds and appends multi-segment Minecraft 1.8.9 beacon beam geometry
/// (`TileEntityBeaconRenderer.java:24-114`) into separate inner-core and outer-aura buffers,
/// applying vanilla `TileEntityBeacon.shouldBeamRender()` (`TileEntityBeacon.java:172-192`,
/// `TileEntityBeaconRenderer.java:17, 55, 88`) extension scale `beam_scale` in `0.0..=1.0`
/// (`+0.025/tick` over 40 ticks when activating; pass `1.0` for full extension).
///
/// - `block_pos`: beacon block coordinates `[bx, by, bz]`.
/// - `segments`: vertical color slices `(y_offset, height, color_rgb)`.
/// - `world_time_f32`: `totalWorldTime + partialTicks`, driving:
///   - Inner core rotation angle `world_time * 0.025 * -1.5` (`TileEntityBeaconRenderer.java:42`),
///   - Vertical UV scroll `v_scroll = frac(-world_time * 0.2 - floor(-world_time * 0.1))`
///     (`TileEntityBeaconRenderer.java:38`).
/// - `core_verts` / `core_indices`: rotating inner square core (radius `0.2`, alpha `1.0`,
///   vertical V span `2.5 * height`, outward CCW normals).
/// - `aura_verts` / `aura_indices`: axis-aligned translucent outer sheath (`0.2..0.8` XZ,
///   alpha `0.125`, vertical V span `height`, outward CCW normals).
///
/// Returns the number of valid non-empty segments emitted.
#[allow(clippy::too_many_arguments)]
pub fn build_beacon_beam_mesh_scaled(
    block_pos: [f32; 3],
    segments: &[BeaconBeamSegment],
    world_time_f32: f32,
    beam_scale: f32,
    core_verts: &mut Vec<EntityVertex>,
    core_indices: &mut Vec<u32>,
    aura_verts: &mut Vec<EntityVertex>,
    aura_indices: &mut Vec<u32>,
) -> usize {
    if !block_pos.iter().all(|c| c.is_finite())
        || !world_time_f32.is_finite()
        || !beam_scale.is_finite()
        || beam_scale <= 0.0
        || segments.is_empty()
    {
        return 0;
    }
    let scale = beam_scale.clamp(0.0, 1.0);

    // TileEntityBeaconRenderer.java:37-55.
    let t = f64::from(world_time_f32);
    let raw_scroll = -t * 0.2 - (-t * 0.1).floor();
    let v_scroll = (raw_scroll - raw_scroll.floor()) as f32;
    let v_bot = -1.0 + v_scroll;

    let angle = (t * 0.025 * -1.5) as f32;
    let corner = |offset_rad: f32| -> [f32; 2] {
        let (sa, ca) = crate::box_mesh::fast_sin_cos_f32(angle + offset_rad);
        [
            0.5 + ca * BEACON_CORE_RADIUS,
            0.5 + sa * BEACON_CORE_RADIUS,
        ]
    };

    // Exact 4 core corners from TileEntityBeaconRenderer.java:44-51.
    let c0 = corner(3.0 * FRAC_PI_4);
    let c1 = corner(FRAC_PI_4);
    let c2 = corner(5.0 * FRAC_PI_4);
    let c3 = corner(7.0 * FRAC_PI_4);
    let inner_edges = [(c0, c1), (c3, c2), (c1, c3), (c2, c0)];

    // Exact outer translucent aura [0.2..0.8] in XZ with outward CCW winding.
    let p00 = [BEACON_AURA_MIN, BEACON_AURA_MIN];
    let p10 = [BEACON_AURA_MAX, BEACON_AURA_MIN];
    let p01 = [BEACON_AURA_MIN, BEACON_AURA_MAX];
    let p11 = [BEACON_AURA_MAX, BEACON_AURA_MAX];
    let outer_edges = [
        (p10, p00), // -Z face
        (p01, p11), // +Z face
        (p11, p10), // +X face
        (p00, p01), // -X face
    ];

    let bx = block_pos[0];
    let by = block_pos[1];
    let bz = block_pos[2];

    let valid_count = segments
        .iter()
        .filter(|s| {
            s.y_offset.is_finite()
                && s.height.is_finite()
                && s.height > 0.0
                && s.color_rgb.iter().all(|c| c.is_finite())
        })
        .count();
    if valid_count == 0 {
        return 0;
    }

    let total_height = segments
        .iter()
        .filter(|s| s.y_offset.is_finite() && s.height.is_finite() && s.height > 0.0)
        .map(|s| s.y_offset + s.height)
        .fold(0.0_f32, f32::max);
    let height_cap = total_height * scale;

    core_verts.reserve(valid_count * BEACON_SEGMENT_CORE_VERTEX_COUNT);
    core_indices.reserve(valid_count * BEACON_SEGMENT_CORE_INDEX_COUNT);
    aura_verts.reserve(valid_count * BEACON_SEGMENT_AURA_VERTEX_COUNT);
    aura_indices.reserve(valid_count * BEACON_SEGMENT_AURA_INDEX_COUNT);

    let mut emitted = 0usize;
    for seg in segments {
        if !seg.y_offset.is_finite()
            || !seg.height.is_finite()
            || seg.height <= 0.0
            || !seg.color_rgb.iter().all(|c| c.is_finite())
        {
            continue;
        }
        let seg_h = (height_cap - seg.y_offset).clamp(0.0, seg.height);
        if seg_h <= 1e-5 {
            continue;
        }

        let y_bot = by + seg.y_offset;
        let y_top = y_bot + seg_h;
        let v_top_core = seg_h * 2.5 + v_bot;
        let v_top_aura = seg_h + v_bot;

        let core_color = [seg.color_rgb[0], seg.color_rgb[1], seg.color_rgb[2], 1.0];
        let aura_color = [
            seg.color_rgb[0],
            seg.color_rgb[1],
            seg.color_rgb[2],
            BEACON_AURA_ALPHA,
        ];

        for (a, b) in inner_edges {
            append_vertical_beam_quad(
                [bx + a[0], bz + a[1]],
                [bx + b[0], bz + b[1]],
                y_bot,
                y_top,
                v_bot,
                v_top_core,
                core_color,
                core_verts,
                core_indices,
            );
        }

        for (a, b) in outer_edges {
            append_vertical_beam_quad(
                [bx + a[0], bz + a[1]],
                [bx + b[0], bz + b[1]],
                y_bot,
                y_top,
                v_bot,
                v_top_aura,
                aura_color,
                aura_verts,
                aura_indices,
            );
        }

        emitted += 1;
    }

    emitted
}

// ============================================================================
// 2. Ground-Hugging Entity Shadow (Render.java:127-202)
// ============================================================================

/// Builds and appends ground-hugging vanilla Minecraft 1.8.9 entity drop shadow quads
/// (`Render.java:127-202`).
///
/// Queries `get_block_top_and_light(bx, by, bz)` for every integer block coordinate in
/// `[floor(ex - r)..=floor(ex + r)] × [floor(ey - r) - 1..=floor(ey)] × [floor(ez - r)..=floor(ez + r)]`
/// (matching `Render.java:145-159`, where the air-cell Y scan runs `floor(ey - shadow_radius)..=floor(ey)`
/// and queries `blockpos.down()`, while keeping `max_y = floor(ey)` for partial-height top surfaces).
/// Returning `Some((top_y, light_brightness))` indicates a full/top-solid block with top surface at
/// `top_y` (in world blocks) and normalized light brightness `light_brightness` (`0.0..=1.0`).
///
/// For each eligible block with `top_y <= ey + 1e-3`:
/// - Vertical falloff alpha: `((shadow_alpha - (ey - top_y) / 2.0) * 0.5 * light_brightness).clamp(0.0, 1.0)`
/// - Quad placed at `y = top_y + 0.015625` spanning `[bx..bx+1] × [bz..bz+1]` with `+Y` CCW normal
/// - Exact vanilla UVs: `u = (ex - x) / (2.0 * shadow_radius) + 0.5`,
///   `v = (ez - z) / (2.0 * shadow_radius) + 0.5`
/// - Vertex color `[1.0, 1.0, 1.0, alpha]` matching `textures/misc/shadow.png` (`CLAMP_TO_EDGE`).
///
/// Zero-copy streaming shadow quad emitter matching [`build_entity_shadow_mesh`] 1:1 without
/// constructing temporary `EntityVertex` buffers (calls `emit_quad(x0, x1, y, z0, z1, u0, u1, v0, v1, alpha)`).
#[cfg(test)]
#[inline]
fn emit_entity_shadow_quads<F, E>(
    entity_pos: [f32; 3],
    shadow_radius: f32,
    shadow_alpha: f32,
    mut get_block_top_and_light: F,
    mut emit_quad: E,
) -> usize
where
    F: FnMut(i32, i32, i32) -> Option<(f32, f32)>,
    E: FnMut(f32, f32, f32, f32, f32, f32, f32, f32, f32, f32),
{
    if !entity_pos.iter().all(|c| c.is_finite())
        || !shadow_radius.is_finite()
        || shadow_radius <= 0.0
        || !shadow_alpha.is_finite()
        || shadow_alpha <= 0.0
    {
        return 0;
    }

    let [ex, ey, ez] = entity_pos;
    let min_x = (ex - shadow_radius).floor() as i32;
    let max_x = (ex + shadow_radius).floor() as i32;
    let min_y = (f64::from(ey) - f64::from(shadow_radius)).floor() as i32 - 1;
    let max_y = ey.floor() as i32;
    let min_z = (ez - shadow_radius).floor() as i32;
    let max_z = (ez + shadow_radius).floor() as i32;

    let inv_2r = 1.0 / (2.0 * shadow_radius);
    let mut emitted = 0usize;

    for bx in min_x..=max_x {
        let x0 = bx as f32;
        let x1 = (bx + 1) as f32;
        let u0 = (ex - x0) * inv_2r + 0.5;
        let u1 = (ex - x1) * inv_2r + 0.5;

        for bz in min_z..=max_z {
            let z0 = bz as f32;
            let z1 = (bz + 1) as f32;
            let v0 = (ez - z0) * inv_2r + 0.5;
            let v1 = (ez - z1) * inv_2r + 0.5;

            for by in min_y..=max_y {
                let Some((top_y, light_brightness)) = get_block_top_and_light(bx, by, bz) else {
                    continue;
                };
                if !top_y.is_finite()
                    || !light_brightness.is_finite()
                    || light_brightness <= 0.0
                    || top_y > ey + 1e-3
                {
                    continue;
                }
                let alpha =
                    ((shadow_alpha - (ey - top_y) * 0.5) * 0.5 * light_brightness).clamp(0.0, 1.0);
                if alpha <= 0.0 {
                    continue;
                }
                emit_quad(x0, x1, top_y + ENTITY_SHADOW_Y_BIAS, z0, z1, u0, u1, v0, v1, alpha);
                emitted += 1;
            }
        }
    }

    emitted
}

/// Tight-bounded full-cube specialization of [`emit_entity_shadow_quads`] when every receiving
/// block has `top_y == (by + 1) as f32` (exact vanilla 1.8.9 `Render.renderShadowBlock`).
///
/// Tightens `max_y = (ey + 1e-3).floor() as i32 - 1` and clamps `min_y` to the exact `alpha > 0`
/// cutoff, and when `max_y == min_y + 1` (100% of dropped items and most mobs) probes `max_y`
/// first: if `max_y` is opaque, `min_y` cannot emit a shadow (`above.opaque == true`), cutting
/// shadow block probes in half while preserving bit-identical vertex order even on glass/slabs.
///
/// `get_block_info(bx, by, bz)` returns `(light_brightness_if_shadow_receiver, block_is_opaque)`.
#[inline]
pub fn emit_entity_shadow_quads_full_cube<F, E>(
    entity_pos: [f32; 3],
    shadow_radius: f32,
    shadow_alpha: f32,
    mut get_block_info: F,
    mut emit_quad: E,
) -> usize
where
    F: FnMut(i32, i32, i32) -> (Option<f32>, bool),
    E: FnMut(f32, f32, f32, f32, f32, f32, f32, f32, f32, f32),
{
    if shadow_radius <= 0.0 || shadow_alpha <= 0.0 {
        return 0;
    }
    let [ex, ey, ez] = entity_pos;
    if !ex.is_finite() || !ey.is_finite() || !ez.is_finite() {
        return 0;
    }

    let min_x = (ex - shadow_radius).floor() as i32;
    let max_x = (ex + shadow_radius).floor() as i32;
    let base_min_y = (f64::from(ey) - f64::from(shadow_radius)).floor() as i32 - 1;
    let alpha_min_y = (ey - 1.0 - 2.0 * shadow_alpha).floor() as i32;
    let min_y = base_min_y.max(alpha_min_y);
    let max_y = (ey + 1e-3).floor() as i32 - 1;
    if min_y > max_y {
        return 0;
    }
    let min_z = (ez - shadow_radius).floor() as i32;
    let max_z = (ez + shadow_radius).floor() as i32;

    let inv_2r = 0.5 / shadow_radius;
    let mut emitted = 0usize;

    // Exact single-layer collapse: when `max_y == min_y + 1` but the lower block's distance-attenuated
    // shadow alpha `shadow_alpha - (ey - (min_y + 1)) * 0.5 <= 0`, `min_y` can NEVER emit a quad!
    let top_hi = (max_y + 1) as f32;
    let base_hi = shadow_alpha - (ey - top_hi) * 0.5;
    let top_lo = (min_y + 1) as f32;
    let base_lo = shadow_alpha - (ey - top_lo) * 0.5;
    let single_layer = min_y == max_y
        || (max_y == min_y + 1 && (base_lo <= 0.0 || top_lo > ey + 1e-3));

    if single_layer {
        if base_hi <= 0.0 || top_hi > ey + 1e-3 {
            return 0;
        }
        let shadow_y = top_hi + ENTITY_SHADOW_Y_BIAS;
        let half_base_a = base_hi * 0.5;
        if min_x == max_x && min_z == max_z {
            let (light_opt, _) = get_block_info(min_x, max_y, min_z);
            if let Some(light_brightness) = light_opt
                && light_brightness > 0.0
            {
                let alpha = (half_base_a * light_brightness).clamp(0.0, 1.0);
                if alpha > 0.0 {
                    let x0 = min_x as f32;
                    let x1 = (min_x + 1) as f32;
                    let z0 = min_z as f32;
                    let z1 = (min_z + 1) as f32;
                    emit_quad(
                        x0,
                        x1,
                        shadow_y,
                        z0,
                        z1,
                        (ex - x0) * inv_2r + 0.5,
                        (ex - x1) * inv_2r + 0.5,
                        (ez - z0) * inv_2r + 0.5,
                        (ez - z1) * inv_2r + 0.5,
                        alpha,
                    );
                    return 1;
                }
            }
            return 0;
        }
        for bx in min_x..=max_x {
            let x0 = bx as f32;
            let x1 = (bx + 1) as f32;
            let u0 = (ex - x0) * inv_2r + 0.5;
            let u1 = (ex - x1) * inv_2r + 0.5;
            for bz in min_z..=max_z {
                let (light_opt, _) = get_block_info(bx, max_y, bz);
                if let Some(light_brightness) = light_opt
                    && light_brightness > 0.0
                {
                    let alpha = (half_base_a * light_brightness).clamp(0.0, 1.0);
                    if alpha > 0.0 {
                        let z0 = bz as f32;
                        let z1 = (bz + 1) as f32;
                        let v0 = (ez - z0) * inv_2r + 0.5;
                        let v1 = (ez - z1) * inv_2r + 0.5;
                        emit_quad(x0, x1, shadow_y, z0, z1, u0, u1, v0, v1, alpha);
                        emitted += 1;
                    }
                }
            }
        }
        return emitted;
    }

    if max_y == min_y + 1 {
        let half_base_lo = base_lo * 0.5;
        let shadow_y_lo = top_lo + ENTITY_SHADOW_Y_BIAS;
        let valid_hi = base_hi > 0.0 && top_hi <= ey + 1e-3;
        let half_base_hi = base_hi * 0.5;
        let shadow_y_hi = top_hi + ENTITY_SHADOW_Y_BIAS;

        if min_x == max_x && min_z == max_z {
            let (light_hi, opaque_hi) = get_block_info(min_x, max_y, min_z);
            let x0 = min_x as f32;
            let x1 = (min_x + 1) as f32;
            let z0 = min_z as f32;
            let z1 = (min_z + 1) as f32;
            if opaque_hi {
                if valid_hi
                    && let Some(lb) = light_hi
                    && lb > 0.0
                {
                    let alpha = (half_base_hi * lb).clamp(0.0, 1.0);
                    if alpha > 0.0 {
                        emit_quad(
                            x0,
                            x1,
                            shadow_y_hi,
                            z0,
                            z1,
                            (ex - x0) * inv_2r + 0.5,
                            (ex - x1) * inv_2r + 0.5,
                            (ez - z0) * inv_2r + 0.5,
                            (ez - z1) * inv_2r + 0.5,
                            alpha,
                        );
                        return 1;
                    }
                }
                return 0;
            }
            let u0 = (ex - x0) * inv_2r + 0.5;
            let u1 = (ex - x1) * inv_2r + 0.5;
            let v0 = (ez - z0) * inv_2r + 0.5;
            let v1 = (ez - z1) * inv_2r + 0.5;
            let (light_lo, _) = get_block_info(min_x, min_y, min_z);
            if let Some(lb) = light_lo
                && lb > 0.0
            {
                let alpha = (half_base_lo * lb).clamp(0.0, 1.0);
                if alpha > 0.0 {
                    emit_quad(x0, x1, shadow_y_lo, z0, z1, u0, u1, v0, v1, alpha);
                    emitted += 1;
                }
            }
            if valid_hi
                && let Some(lb) = light_hi
                && lb > 0.0
            {
                let alpha = (half_base_hi * lb).clamp(0.0, 1.0);
                if alpha > 0.0 {
                    emit_quad(x0, x1, shadow_y_hi, z0, z1, u0, u1, v0, v1, alpha);
                    emitted += 1;
                }
            }
            return emitted;
        }

        for bx in min_x..=max_x {
            let x0 = bx as f32;
            let x1 = (bx + 1) as f32;
            let u0 = (ex - x0) * inv_2r + 0.5;
            let u1 = (ex - x1) * inv_2r + 0.5;
            for bz in min_z..=max_z {
                let (light_hi, opaque_hi) = get_block_info(bx, max_y, bz);
                let mut z_computed = false;
                let mut z0 = 0.0;
                let mut z1 = 0.0;
                let mut v0 = 0.0;
                let mut v1 = 0.0;
                if !opaque_hi {
                    let (light_lo, _) = get_block_info(bx, min_y, bz);
                    if let Some(lb) = light_lo
                        && lb > 0.0
                    {
                        let alpha = (half_base_lo * lb).clamp(0.0, 1.0);
                        if alpha > 0.0 {
                            z0 = bz as f32;
                            z1 = (bz + 1) as f32;
                            v0 = (ez - z0) * inv_2r + 0.5;
                            v1 = (ez - z1) * inv_2r + 0.5;
                            z_computed = true;
                            emit_quad(x0, x1, shadow_y_lo, z0, z1, u0, u1, v0, v1, alpha);
                            emitted += 1;
                        }
                    }
                }
                if valid_hi
                    && let Some(lb) = light_hi
                    && lb > 0.0
                {
                    let alpha = (half_base_hi * lb).clamp(0.0, 1.0);
                    if alpha > 0.0 {
                        if !z_computed {
                            z0 = bz as f32;
                            z1 = (bz + 1) as f32;
                            v0 = (ez - z0) * inv_2r + 0.5;
                            v1 = (ez - z1) * inv_2r + 0.5;
                        }
                        emit_quad(x0, x1, shadow_y_hi, z0, z1, u0, u1, v0, v1, alpha);
                        emitted += 1;
                    }
                }
            }
        }
        return emitted;
    }

    for bx in min_x..=max_x {
        let x0 = bx as f32;
        let x1 = (bx + 1) as f32;
        let u0 = (ex - x0) * inv_2r + 0.5;
        let u1 = (ex - x1) * inv_2r + 0.5;

        for bz in min_z..=max_z {
            let z0 = bz as f32;
            let z1 = (bz + 1) as f32;
            let v0 = (ez - z0) * inv_2r + 0.5;
            let v1 = (ez - z1) * inv_2r + 0.5;

            for by in min_y..=max_y {
                let top_y = (by + 1) as f32;
                let base_a = shadow_alpha - (ey - top_y) * 0.5;
                if base_a <= 0.0 || top_y > ey + 1e-3 {
                    continue;
                }
                let (Some(light_brightness), _) = get_block_info(bx, by, bz) else {
                    continue;
                };
                if light_brightness <= 0.0 {
                    continue;
                }
                let alpha = (base_a * 0.5 * light_brightness).clamp(0.0, 1.0);
                if alpha <= 0.0 {
                    continue;
                }
                emit_quad(
                    x0,
                    x1,
                    top_y + ENTITY_SHADOW_Y_BIAS,
                    z0,
                    z1,
                    u0,
                    u1,
                    v0,
                    v1,
                    alpha,
                );
                emitted += 1;
            }
        }
    }

    emitted
}

/// Returns the number of shadow quads emitted.
#[cfg(test)]
fn build_entity_shadow_mesh<F>(
    entity_pos: [f32; 3],
    shadow_radius: f32,
    shadow_alpha: f32,
    mut get_block_top_and_light: F,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> usize
where
    F: FnMut(i32, i32, i32) -> Option<(f32, f32)>,
{
    if !entity_pos.iter().all(|c| c.is_finite())
        || !shadow_radius.is_finite()
        || shadow_radius <= 0.0
        || !shadow_alpha.is_finite()
        || shadow_alpha <= 0.0
    {
        return 0;
    }

    let [ex, ey, ez] = entity_pos;
    let min_x = (ex - shadow_radius).floor() as i32;
    let max_x = (ex + shadow_radius).floor() as i32;
    // Exact `Render.java:147 & 159`: air-cell Y runs `floor(ey - shadow_radius)..=floor(ey)` and
    // queries `blockpos.down()`, so solid-block Y starts at `floor(ey - shadow_radius) - 1`.
    let min_y = (f64::from(ey) - f64::from(shadow_radius)).floor() as i32 - 1;
    let max_y = ey.floor() as i32;
    let min_z = (ez - shadow_radius).floor() as i32;
    let max_z = (ez + shadow_radius).floor() as i32;

    let inv_2r = 1.0 / (2.0 * shadow_radius);
    let normal = [0.0, 1.0, 0.0];
    let mut emitted = 0usize;

    for bx in min_x..=max_x {
        let x0 = bx as f32;
        let x1 = (bx + 1) as f32;
        let u0 = (ex - x0) * inv_2r + 0.5;
        let u1 = (ex - x1) * inv_2r + 0.5;

        for bz in min_z..=max_z {
            let z0 = bz as f32;
            let z1 = (bz + 1) as f32;
            let v0 = (ez - z0) * inv_2r + 0.5;
            let v1 = (ez - z1) * inv_2r + 0.5;

            for by in min_y..=max_y {
                let Some((top_y, light_brightness)) = get_block_top_and_light(bx, by, bz) else {
                    continue;
                };
                if !top_y.is_finite()
                    || !light_brightness.is_finite()
                    || light_brightness <= 0.0
                    || top_y > ey + 1e-3
                {
                    continue;
                }

                // Render.java:181-185.
                let alpha =
                    ((shadow_alpha - (ey - top_y) * 0.5) * 0.5 * light_brightness).clamp(0.0, 1.0);
                if alpha <= 0.0 {
                    continue;
                }

                let y = top_y + ENTITY_SHADOW_Y_BIAS;
                let color = [1.0, 1.0, 1.0, alpha];
                let base = vertices.len() as u32;

                // Render.java:196-199: exact CCW winding yielding +Y normal.
                vertices.push(EntityVertex {
                    pos: [x0, y, z0],
                    uv: [u0, v0],
                    normal,
                    color,
                });
                vertices.push(EntityVertex {
                    pos: [x0, y, z1],
                    uv: [u0, v1],
                    normal,
                    color,
                });
                vertices.push(EntityVertex {
                    pos: [x1, y, z1],
                    uv: [u1, v1],
                    normal,
                    color,
                });
                vertices.push(EntityVertex {
                    pos: [x1, y, z0],
                    uv: [u1, v0],
                    normal,
                    color,
                });

                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                emitted += 1;
            }
        }
    }

    emitted
}

// ============================================================================
// 3. Player Cape (LayerCape.java:20-50 & ModelPlayer.java:21-23, 110-114)
// ============================================================================

/// Builds and appends the vanilla Minecraft 1.8.9 player cape cuboid (`10×16×1` on a `64×32`
/// cape texture sheet) matching `LayerCape.java:20-50` and `ModelPlayer.java:21-23, 110-114`.
///
/// - `world_pos`: player feet world position `[x, y, z]`.
/// - `body_yaw_deg`: body yaw in degrees (`renderYawOffset`, `0°` = South `+Z`, `90°` = West `-X`).
/// - `is_sneaking`: adds `+25°` backward pitch (`LayerCape.java:40-42`) and drops the cape pivot
///   by `+2 px` along model `+Y` (`ModelPlayer.java:110-114`).
/// - `swing_pitch_deg`: forward-velocity lift term (`f1` in `LayerCape.java:30`, clamped to
///   `0.0..=150.0` and halved in `6° + f1 / 2` per `LayerCape.java:44`).
/// - `roll_deg`: sideways velocity roll angle in degrees (clamped to `-20.0..=20.0`, applied as
///   `R_z(roll) * R_y(-roll)` per `LayerCape.java:45-46`).
///
/// Emits `24` vertices and `36` indices with outward CCW normals and `[1, 1, 1, 1]` vertex color.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn build_player_cape_mesh(
    world_pos: [f32; 3],
    body_yaw_deg: f32,
    is_sneaking: bool,
    swing_pitch_deg: f32,
    roll_deg: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    if !world_pos.iter().all(|c| c.is_finite())
        || !body_yaw_deg.is_finite()
        || !swing_pitch_deg.is_finite()
        || !roll_deg.is_finite()
    {
        return;
    }

    // RendererLivingEntity + RenderPlayer.preRenderCallback base (before ModelBiped sneak push/pop).
    let (sy, cy) = crate::box_mesh::fast_sin_cos_f32((180.0 - body_yaw_deg).to_radians());
    let sc = PLAYER_RENDER_SCALE;
    let base = Mat4::from_cols(
        glam::Vec4::new(-sc * cy, 0.0, sc * sy, 0.0),
        glam::Vec4::new(0.0, -sc, 0.0, 0.0),
        glam::Vec4::new(sc * sy, 0.0, sc * cy, 0.0),
        glam::Vec4::new(
            world_pos[0],
            world_pos[1] - sc * LIVING_ENTITY_Y_OFFSET,
            world_pos[2],
            1.0,
        ),
    );

    let sneak_pitch_deg = if is_sneaking { 25.0 } else { 0.0 };
    let pitch_deg = 6.0 + swing_pitch_deg.clamp(0.0, 150.0) * 0.5 + sneak_pitch_deg;
    let roll_clamped = roll_deg.clamp(-20.0, 20.0);

    // LayerCape.java:21, 44-48: pivot at upper back (0, 0, +2px = +0.125), pitch/roll/twist, flip 180° Y.
    let cape_transform = base
        * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.125))
        * crate::box_mesh::fast_rot_x(pitch_deg.to_radians())
        * crate::box_mesh::fast_rot_z(roll_clamped.to_radians())
        * crate::box_mesh::fast_rot_y((-roll_clamped + 180.0).to_radians());

    // ModelPlayer.java:21-23, 110-114: 10x16x1 on 64x32 cape sheet; pivot_y = 2px when sneaking.
    let pivot_y = if is_sneaking { 2.0 } else { 0.0 };
    let cape_box = ModelBoxPart::new(
        0,
        0,
        [-5.0, 0.0, -1.0],
        [10, 16, 1],
        0.0,
        [0.0, pivot_y, 0.0],
    )
    .with_texture_size(PLAYER_CAPE_TEX_WIDTH, PLAYER_CAPE_TEX_HEIGHT);

    vertices.reserve(PLAYER_CAPE_VERTEX_COUNT);
    indices.reserve(PLAYER_CAPE_INDEX_COUNT);
    cape_box.append_mesh(cape_transform, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
}

// ============================================================================
// 4. Stuck Arrows for Arbitrary Entity Body Dimensions (LayerArrow.java:20-58)
// ============================================================================

/// Builds and appends `arrow_count` deterministic stuck arrows (`LayerArrow.java:20-58`)
/// embedded inside an entity's body boxes (head/torso/arms/legs) scaled to
/// `(body_width, body_height)` and seeded by `entity_id` via `JavaRandom`.
///
/// For players with full [`PlayerAnimState`] limb poses, prefer [`crate::build_stuck_arrow_mesh`].
/// This companion builder supports any living entity where only `(world_pos, body_yaw_deg,
/// is_sneaking, body_width, body_height)` is available, while keeping every arrow strictly
/// unstretched at exact vanilla `RenderArrow` dimensions (`0.05625` scale, `32×32` `arrow.png` UVs).
///
/// Emits `arrow_count * 24` vertices and `arrow_count * 36` indices and returns the number of
/// arrows emitted.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn build_stuck_arrow_mesh_for_body(
    world_pos: [f32; 3],
    body_yaw_deg: f32,
    is_sneaking: bool,
    body_width: f32,
    body_height: f32,
    entity_id: i32,
    arrow_count: u8,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> usize {
    if arrow_count == 0
        || !world_pos.iter().all(|c| c.is_finite())
        || !body_yaw_deg.is_finite()
        || !body_width.is_finite()
        || !body_height.is_finite()
        || body_width <= 0.0
        || body_height <= 0.0
    {
        return 0;
    }

    let sx = body_width / 0.6;
    let sy = body_height / 1.8;

    let anim = PlayerAnimState {
        body_yaw_deg,
        is_sneaking,
        ..Default::default()
    };
    let mut model = ModelBiped::new_player();
    model.set_rotation_angles(&anim);

    let (s, c) = crate::box_mesh::fast_sin_cos_f32((180.0 - body_yaw_deg).to_radians());
    let sc = PLAYER_RENDER_SCALE;
    let y_off = LIVING_ENTITY_Y_OFFSET * sy + if is_sneaking { 0.2 * sy } else { 0.0 };
    let base_transform = Mat4::from_cols(
        glam::Vec4::new(-sc * c, 0.0, sc * s, 0.0),
        glam::Vec4::new(0.0, -sc, 0.0, 0.0),
        glam::Vec4::new(sc * s, 0.0, sc * c, 0.0),
        glam::Vec4::new(world_pos[0], world_pos[1] - sc * y_off, world_pos[2], 1.0),
    );

    // Exact ModelBiped constructor boxList order (`ModelBiped.java:31-53`).
    let parts = [
        model.head,
        model.headwear,
        model.body,
        model.right_arm,
        model.left_arm,
        model.right_leg,
        model.left_leg,
    ];

    let count = usize::from(arrow_count);
    vertices.reserve(count * STUCK_ARROW_VERTEX_COUNT);
    indices.reserve(count * STUCK_ARROW_INDEX_COUNT);

    let mut rng = JavaRandom::new(i64::from(entity_id));
    let part_count = parts.len() as i32;

    for _ in 0..count {
        // LayerArrow.java:30-31.
        let part_index = rng.next_int(part_count) as usize;
        let _cube_index = rng.next_int(1);
        let part = &parts[part_index];

        // LayerArrow.java:33-38: random point inside box scaled to entity body proportions.
        let rx = rng.next_float();
        let ry = rng.next_float();
        let rz = rng.next_float();

        let tx = (part.origin[0] + (part.size[0] as f32) * rx) * sx * MODEL_SCALE;
        let ty = (part.origin[1] + (part.size[1] as f32) * ry) * sy * MODEL_SCALE;
        let tz = (part.origin[2] + (part.size[2] as f32) * rz) * sx * MODEL_SCALE;

        let mut scaled_part = *part;
        scaled_part.pivot = [part.pivot[0] * sx, part.pivot[1] * sy, part.pivot[2] * sx];
        let part_mat = scaled_part.local_transform(MODEL_SCALE);

        // LayerArrow.java:40-48.
        let vx = -(rx * 2.0 - 1.0);
        let vy = -(ry * 2.0 - 1.0);
        let vz = -(rz * 2.0 - 1.0);
        let horiz = (vx * vx + vz * vz).sqrt();
        let yaw_deg = (f64::from(vx).atan2(f64::from(vz)) * 180.0 / 3.141_592_741_012_573_2) as f32;
        let pitch_deg =
            (f64::from(vy).atan2(f64::from(horiz)) * 180.0 / 3.141_592_741_012_573_2) as f32;

        let arrow_origin_mat =
            base_transform * part_mat * Mat4::from_translation(Vec3::new(tx, ty, tz));
        append_single_arrow(arrow_origin_mat, yaw_deg, pitch_deg, vertices, indices);
    }

    count
}

// ============================================================================
// 5. Moving Piston Arm / Pushed Block Helper (TileEntityPistonRenderer.java)
// ============================================================================

/// A single baked block quad (4 vertices in CCW winding order) ready for smooth
/// `TileEntityPiston` sliding translation via [`build_piston_moving_arm_mesh`].
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BakedBlockQuad {
    /// Four quad corner positions `[x, y, z]` (block-local `[0..1]` or world-space; translated
    /// by `block_origin + piston_slide_offset(facing, progress, extending)`).
    pub positions: [[f32; 3]; 4],
    /// Four per-corner texture coordinates `[u, v]`.
    pub uvs: [[f32; 2]; 4],
    /// Four per-corner unit outward normals `[nx, ny, nz]`.
    pub normals: [[f32; 3]; 4],
    /// Four per-corner RGBA vertex colors `[r, g, b, a]` (biome tint / directional shading / AO).
    pub colors: [[f32; 4]; 4],
}

impl BakedBlockQuad {
    /// Constructs a [`BakedBlockQuad`] with a uniform face `normal` and `color` across all 4 corners.
    #[inline]
    #[must_use]
    pub const fn from_flat(
        positions: [[f32; 3]; 4],
        uvs: [[f32; 2]; 4],
        normal: [f32; 3],
        color: [f32; 4],
    ) -> Self {
        Self {
            positions,
            uvs,
            normals: [normal; 4],
            colors: [color; 4],
        }
    }
}

/// Returns the unit direction vector `[dx, dy, dz]` for a vanilla 1.8.9 `EnumFacing` index:
/// `0 = Down (0, -1, 0)`, `1 = Up (0, 1, 0)`, `2 = North (0, 0, -1)`,
/// `3 = South (0, 0, 1)`, `4 = West (-1, 0, 0)`, `5 = East (1, 0, 0)`.
#[cfg(test)]
#[inline]
#[must_use]
const fn piston_facing_normal(facing: u8) -> [f32; 3] {
    match facing {
        0 => [0.0, -1.0, 0.0],
        1 => [0.0, 1.0, 0.0],
        2 => [0.0, 0.0, -1.0],
        3 => [0.0, 0.0, 1.0],
        4 => [-1.0, 0.0, 0.0],
        5 => [1.0, 0.0, 0.0],
        _ => [0.0, 0.0, 0.0],
    }
}

/// Interpolates `TileEntityPiston.getProgress(partialTicks)` (`TileEntityPiston.java:54-60`):
/// `last_progress + (progress - last_progress) * partial_ticks.clamp(0.0, 1.0)`, clamped to `0.0..=1.0`.
#[cfg(test)]
#[inline]
#[must_use]
fn piston_progress(last_progress: f32, progress: f32, partial_ticks: f32) -> f32 {
    let pt = partial_ticks.clamp(0.0, 1.0);
    (last_progress + (progress - last_progress) * pt).clamp(0.0, 1.0)
}

/// Computes the exact vanilla 1.8.9 `TileEntityPiston.getOffset{X,Y,Z}` displacement vector
/// (`TileEntityPiston.java:62-78`):
/// - Extending (`extending == true`): `(progress - 1.0) * (dx, dy, dz)` (slides from `-normal` to `0`).
/// - Retracting (`extending == false`): `(1.0 - progress) * (dx, dy, dz)` (slides from `+normal` to `0`).
#[cfg(test)]
#[inline]
#[must_use]
fn piston_slide_offset(facing: u8, progress: f32, extending: bool) -> [f32; 3] {
    let p = progress.clamp(0.0, 1.0);
    let offset = if extending { p - 1.0 } else { 1.0 - p };
    let [dx, dy, dz] = piston_facing_normal(facing);
    [dx * offset, dy * offset, dz * offset]
}

/// Returns whether a moving `BlockPistonExtension` head should use the `SHORT` arm model variant
/// (`TileEntityPistonRenderer.java:49, 62`): `progress < 0.5` when extending, `progress >= 0.5`
/// when retracting.
#[cfg(test)]
#[inline]
#[must_use]
const fn piston_head_is_short(progress: f32, extending: bool) -> bool {
    if extending {
        progress < 0.5
    } else {
        progress >= 0.5
    }
}

/// Translates any slice of baked block quads (`BakedBlockQuad`) by
/// `block_origin + piston_slide_offset(facing, progress, extending)` and appends them into
/// `(vertices, indices)` with CCW quad indexing (`[0, 1, 2, 0, 2, 3]`), matching
/// `TileEntityPistonRenderer.java:43-78`.
///
/// - Pass `block_origin = [bx, by, bz]` when `quads` are baked in block-local `[0..1]^3` space,
///   or `block_origin = [0.0, 0.0, 0.0]` if `quads` are already in world coordinates.
/// - Works identically for ANY pushed block (stairs, slime blocks, chests, redstone blocks, etc.)
///   as well as `Blocks.piston_head` (`short` or full arm).
///
/// Returns the number of quads emitted.
#[cfg(test)]
fn build_piston_moving_arm_mesh(
    block_origin: [f32; 3],
    facing: u8,
    progress: f32,
    extending: bool,
    quads: &[BakedBlockQuad],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> usize {
    if quads.is_empty()
        || !block_origin.iter().all(|c| c.is_finite())
        || !progress.is_finite()
    {
        return 0;
    }

    let offset = piston_slide_offset(facing, progress, extending);
    let tx = block_origin[0] + offset[0];
    let ty = block_origin[1] + offset[1];
    let tz = block_origin[2] + offset[2];

    vertices.reserve(quads.len() * 4);
    indices.reserve(quads.len() * 6);

    for quad in quads {
        let base = vertices.len() as u32;
        for i in 0..4 {
            let p = quad.positions[i];
            let n = Vec3::from(quad.normals[i]).normalize_or_zero().to_array();
            vertices.push(EntityVertex {
                pos: [p[0] + tx, p[1] + ty, p[2] + tz],
                uv: quad.uvs[i],
                normal: n,
                color: quad.colors[i],
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    quads.len()
}

// ============================================================================
// 6. Guardian Laser Beam (RenderGuardian.java:46-137)
// ============================================================================

/// Builds and appends the vanilla Minecraft 1.8.9 Guardian laser beam (`RenderGuardian.java:46-137`)
/// oriented from `start_pos` (guardian eye position) to `target_pos` (target mid-body).
///
/// Exact vanilla parameters:
/// - Beam length `dist + 1.0` (`RenderGuardian.java:83`) aligned via
///   `R_y(PI/2 - atan2(dz, dx)) * R_x(acos(dy))` (`RenderGuardian.java:85-88`).
/// - Axial spin `world_time_f32 * 0.05 * -1.5` (`RenderGuardian.java:90`) and scrolling V UV
///   (`v_bot = -1.0 + (world_time_f32 * 0.5) % 1.0`, `v_top = beam_len * 2.5 + v_bot`,
///   `RenderGuardian.java:76, 116-117`).
/// - Attack charge RGB progression (`RenderGuardian.java:92-95`):
///   `f = attack_progress * attack_progress`, `r = 64 + (f * 240) as i32`,
///   `g = 32 + (f * 192) as i32`, `b = 128 - (f * 64) as i32` (clamped to `0..=255` and
///   normalized to `0.0..=1.0`), cycling from purple/blue -> orange/yellow -> bright red/yellow.
/// - Two double-sided orthogonal cross-ribbons (`u = 0.0..0.4999`) plus a double-sided target-end
///   starburst cap (`u = 0.5..1.0`, alternating `v` half every tick, `RenderGuardian.java:126-135`).
///
/// Returns the number of quads emitted (`6`, or `0` for degenerate/non-finite inputs).
pub fn build_guardian_beam_mesh(
    start_pos: [f32; 3],
    target_pos: [f32; 3],
    attack_progress: f32,
    world_time_f32: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> usize {
    if !start_pos.iter().all(|c| c.is_finite())
        || !target_pos.iter().all(|c| c.is_finite())
        || !attack_progress.is_finite()
        || !world_time_f32.is_finite()
    {
        return 0;
    }

    let start = Vec3::from(start_pos);
    let target = Vec3::from(target_pos);
    let delta = target - start;
    let dist = delta.length();
    if !dist.is_finite() || dist < 1e-6 {
        return 0;
    }

    // Exact RenderGuardian.java:83-88 beam length & world-space orientation.
    let beam_len = dist + 1.0;
    let dir = delta / dist;
    let pitch_rad = dir.y.clamp(-1.0, 1.0).acos();
    let yaw_rad = dir.z.atan2(dir.x);
    let beam_mat = Mat4::from_translation(start)
        * crate::box_mesh::fast_rot_y(FRAC_PI_2 - yaw_rad)
        * crate::box_mesh::fast_rot_x(pitch_rad);

    // Exact RenderGuardian.java:76, 90, 116-117 UV scroll & axial spin.
    let t = f64::from(world_time_f32);
    let v_scroll = (world_time_f32 * 0.5).rem_euclid(1.0);
    let angle = (t * 0.05 * -1.5) as f32;
    let v_bot = -1.0 + v_scroll;
    let v_top = beam_len * (0.5 / GUARDIAN_BEAM_RADIUS) + v_bot;

    // Exact RenderGuardian.java:92-95 RGB attack charge tint.
    let progress = attack_progress.clamp(0.0, 1.0);
    let f = progress * progress;
    let r = (64 + (f * 240.0) as i32).clamp(0, 255) as f32 / 255.0;
    let g = (32 + (f * 192.0) as i32).clamp(0, 255) as f32 / 255.0;
    let b = (128 - (f * 64.0) as i32).clamp(0, 255) as f32 / 255.0;
    let color = [r, g, b, 1.0];

    let rad = GUARDIAN_BEAM_RADIUS;
    let cap_rad = rad * 1.41;

    let pt_xz = |offset_rad: f32, r_val: f32| -> (f32, f32) {
        let (sa, ca) = crate::box_mesh::fast_sin_cos_f32(angle + offset_rad);
        (ca * r_val, sa * r_val)
    };

    // Orthogonal cross-ribbon endpoints (`RenderGuardian.java:106-113`).
    let (x52, z54) = pt_xz(PI, rad);
    let (x56, z58) = pt_xz(0.0, rad);
    let (x60, z62) = pt_xz(FRAC_PI_2, rad);
    let (x64, z66) = pt_xz(3.0 * FRAC_PI_2, rad);

    // Target-end starburst cap corners (`RenderGuardian.java:98-105`).
    let (x36, z38) = pt_xz(3.0 * FRAC_PI_4, cap_rad);
    let (x40, z42) = pt_xz(FRAC_PI_4, cap_rad);
    let (x44, z46) = pt_xz(5.0 * FRAC_PI_4, cap_rad);
    let (x48, z50) = pt_xz(7.0 * FRAC_PI_4, cap_rad);

    vertices.reserve(GUARDIAN_BEAM_VERTEX_COUNT);
    indices.reserve(GUARDIAN_BEAM_INDEX_COUNT);

    let u_max = 0.4999_f32;
    let ribbons = [((x52, z54), (x56, z58)), ((x60, z62), (x64, z66))];
    for ((ax, az), (bx, bz)) in ribbons {
        let p0 = Vec3::new(ax, beam_len, az);
        let p1 = Vec3::new(ax, 0.0, az);
        let p2 = Vec3::new(bx, 0.0, bz);
        let p3 = Vec3::new(bx, beam_len, bz);
        let uv0 = [u_max, v_top];
        let uv1 = [u_max, v_bot];
        let uv2 = [0.0, v_bot];
        let uv3 = [0.0, v_top];

        append_quad(
            beam_mat, p0, p1, p2, p3, uv0, uv1, uv2, uv3, color, vertices, indices,
        );
        append_quad(
            beam_mat, p0, p3, p2, p1, uv0, uv3, uv2, uv1, color, vertices, indices,
        );
    }

    // Target-end starburst cap (`RenderGuardian.java:126-135`).
    let v_cap = if (world_time_f32.floor() as i64).rem_euclid(2) == 0 {
        0.5_f32
    } else {
        0.0_f32
    };
    let c0 = Vec3::new(x36, beam_len, z38);
    let c1 = Vec3::new(x40, beam_len, z42);
    let c2 = Vec3::new(x48, beam_len, z50);
    let c3 = Vec3::new(x44, beam_len, z46);
    let cuv0 = [0.5, v_cap + 0.5];
    let cuv1 = [1.0, v_cap + 0.5];
    let cuv2 = [1.0, v_cap];
    let cuv3 = [0.5, v_cap];

    append_quad(
        beam_mat, c0, c1, c2, c3, cuv0, cuv1, cuv2, cuv3, color, vertices, indices,
    );
    append_quad(
        beam_mat, c0, c3, c2, c1, cuv0, cuv3, cuv2, cuv1, color, vertices, indices,
    );

    6
}

// ============================================================================
// Internal Helpers
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn append_vertical_beam_quad(
    a: [f32; 2],
    b: [f32; 2],
    y_bot: f32,
    y_top: f32,
    v_bot: f32,
    v_top: f32,
    color: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let p0 = Vec3::new(a[0], y_top, a[1]);
    let p1 = Vec3::new(a[0], y_bot, a[1]);
    let p2 = Vec3::new(b[0], y_bot, b[1]);
    let p3 = Vec3::new(b[0], y_top, b[1]);

    let normal = (p1 - p0).cross(p2 - p0).normalize_or_zero().to_array();
    let base = verts.len() as u32;

    let corners = [
        (p0, [1.0, v_top]),
        (p1, [1.0, v_bot]),
        (p2, [0.0, v_bot]),
        (p3, [0.0, v_top]),
    ];

    for (pos, uv) in corners {
        verts.push(EntityVertex {
            pos: pos.to_array(),
            uv,
            normal,
            color,
        });
    }

    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Appends one vanilla `RenderArrow.doRender` (`RenderArrow.java:24-72`) crossed-vane arrow.
#[cfg(test)]
fn append_single_arrow(
    parent_mat: Mat4,
    yaw_deg: f32,
    pitch_deg: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = parent_mat
        * crate::box_mesh::fast_rot_y((yaw_deg - 90.0).to_radians())
        * crate::box_mesh::fast_rot_z(pitch_deg.to_radians())
        * crate::box_mesh::fast_rot_x(FRAC_PI_4)
        * Mat4::from_scale(Vec3::splat(ARROW_RENDER_SCALE))
        * Mat4::from_translation(Vec3::new(-4.0, 0.0, 0.0));

    let (u0, u1) = (0.0_f32, 0.5_f32);
    let (v0, v1) = (0.0_f32, 5.0 / ARROW_TEX_HEIGHT);
    let (fu0, fu1) = (0.0_f32, 5.0 / ARROW_TEX_WIDTH);
    let (fv0, fv1) = (5.0 / ARROW_TEX_HEIGHT, 10.0 / ARROW_TEX_HEIGHT);

    // Back fletching cross-cap (front & back faces, RenderArrow.java:49-61).
    append_quad(
        base,
        Vec3::new(-7.0, -2.0, -2.0),
        Vec3::new(-7.0, -2.0, 2.0),
        Vec3::new(-7.0, 2.0, 2.0),
        Vec3::new(-7.0, 2.0, -2.0),
        [fu0, fv0],
        [fu1, fv0],
        [fu1, fv1],
        [fu0, fv1],
        DEFAULT_COLOR,
        vertices,
        indices,
    );
    append_quad(
        base,
        Vec3::new(-7.0, 2.0, -2.0),
        Vec3::new(-7.0, 2.0, 2.0),
        Vec3::new(-7.0, -2.0, 2.0),
        Vec3::new(-7.0, -2.0, -2.0),
        [fu0, fv0],
        [fu1, fv0],
        [fu1, fv1],
        [fu0, fv1],
        DEFAULT_COLOR,
        vertices,
        indices,
    );

    // Four 90-degree rotated shaft/vane quads (RenderArrow.java:63-72).
    for i in 0..4 {
        let vane_mat = base * crate::box_mesh::fast_rot_x(((i + 1) as f32) * FRAC_PI_2);
        append_quad(
            vane_mat,
            Vec3::new(-8.0, -2.0, 0.0),
            Vec3::new(8.0, -2.0, 0.0),
            Vec3::new(8.0, 2.0, 0.0),
            Vec3::new(-8.0, 2.0, 0.0),
            [u0, v0],
            [u1, v0],
            [u1, v1],
            [u0, v1],
            DEFAULT_COLOR,
            vertices,
            indices,
        );
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_stuck_arrow_mesh;

    fn assert_valid_quad_mesh(
        label: &str,
        vertices: &[EntityVertex],
        indices: &[u32],
        require_unit_uv: bool,
    ) {
        assert!(!vertices.is_empty(), "{label}: empty vertices");
        assert!(!indices.is_empty(), "{label}: empty indices");
        assert_eq!(vertices.len() % 4, 0, "{label}: vertices not multiple of 4");
        assert_eq!(indices.len() % 6, 0, "{label}: indices not multiple of 6");
        assert_eq!(
            indices.len(),
            (vertices.len() / 4) * 6,
            "{label}: index count mismatch"
        );

        for &idx in indices {
            assert!(
                (idx as usize) < vertices.len(),
                "{label}: out-of-bounds index {idx} >= {}",
                vertices.len()
            );
        }

        for (i, v) in vertices.iter().enumerate() {
            assert!(
                v.pos.iter().all(|c| c.is_finite()),
                "{label}: v[{i}] non-finite pos {:?}",
                v.pos
            );
            assert!(
                v.uv.iter().all(|c| c.is_finite()),
                "{label}: v[{i}] non-finite uv {:?}",
                v.uv
            );
            assert!(
                v.normal.iter().all(|c| c.is_finite()),
                "{label}: v[{i}] non-finite normal {:?}",
                v.normal
            );
            assert!(
                v.color.iter().all(|c| c.is_finite()),
                "{label}: v[{i}] non-finite color {:?}",
                v.color
            );
            if require_unit_uv {
                assert!(
                    (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                    "{label}: v[{i}] UV out of 0..=1: {:?}",
                    v.uv
                );
            }
            let n_len = Vec3::from(v.normal).length();
            assert!(
                (n_len - 1.0).abs() < 1e-4,
                "{label}: v[{i}] normal not unit length: {n_len}"
            );
        }

        // Verify CCW triangle winding agrees with stored normal on every quad.
        for (q_idx, q) in vertices.chunks_exact(4).enumerate() {
            let p0 = Vec3::from(q[0].pos);
            let p1 = Vec3::from(q[1].pos);
            let p2 = Vec3::from(q[2].pos);
            let ccw_n = (p1 - p0).cross(p2 - p0).normalize();
            let stored_n = Vec3::from(q[0].normal);
            assert!(
                ccw_n.dot(stored_n) > 0.999,
                "{label}: quad {q_idx} CCW winding {ccw_n:?} disagrees with stored normal {stored_n:?}"
            );
        }
    }

    #[test]
    fn beacon_beam_multi_segment_splits_core_and_aura_with_outward_ccw_and_uv_scroll() {
        let segments = [
            BeaconBeamSegment::new(0.0, 1.0, [1.0, 1.0, 1.0]),
            BeaconBeamSegment::new(1.0, 4.0, [0.2, 0.6, 1.0]),
            BeaconBeamSegment::new(5.0, 251.0, [1.0, 0.25, 0.5]),
        ];

        let mut core_v = Vec::new();
        let mut core_i = Vec::new();
        let mut aura_v = Vec::new();
        let mut aura_i = Vec::new();

        let emitted = build_beacon_beam_mesh_scaled(
            [10.0, 64.0, -20.0],
            &segments,
            12.5,
            1.0,
            &mut core_v,
            &mut core_i,
            &mut aura_v,
            &mut aura_i,
        );

        assert_eq!(emitted, 3);
        assert_eq!(core_v.len(), 3 * BEACON_SEGMENT_CORE_VERTEX_COUNT);
        assert_eq!(core_i.len(), 3 * BEACON_SEGMENT_CORE_INDEX_COUNT);
        assert_eq!(aura_v.len(), 3 * BEACON_SEGMENT_AURA_VERTEX_COUNT);
        assert_eq!(aura_i.len(), 3 * BEACON_SEGMENT_AURA_INDEX_COUNT);

        assert_valid_quad_mesh("BeaconCore", &core_v, &core_i, false);
        assert_valid_quad_mesh("BeaconAura", &aura_v, &aura_i, false);

        // Verify outward normals from beacon centerline (bx + 0.5, bz + 0.5) on both core and aura.
        let center_xz = Vec3::new(10.5, 0.0, -19.5);
        for (label, verts) in [("Core", &core_v), ("Aura", &aura_v)] {
            for (q_idx, q) in verts.chunks_exact(4).enumerate() {
                let fc = (Vec3::from(q[0].pos)
                    + Vec3::from(q[1].pos)
                    + Vec3::from(q[2].pos)
                    + Vec3::from(q[3].pos))
                    * 0.25;
                let outward_dir = Vec3::new(fc.x - center_xz.x, 0.0, fc.z - center_xz.z);
                assert!(
                    Vec3::from(q[0].normal).dot(outward_dir) > 0.0,
                    "{label} quad {q_idx} normal points inward"
                );
            }
        }

        // Core alpha must be 1.0, aura alpha must be exact 0.125, and RGB matches each segment.
        for (seg_idx, seg) in segments.iter().enumerate() {
            let core_slice = &core_v[seg_idx * 16..(seg_idx + 1) * 16];
            let aura_slice = &aura_v[seg_idx * 16..(seg_idx + 1) * 16];
            for v in core_slice {
                assert_eq!(v.color, [seg.color_rgb[0], seg.color_rgb[1], seg.color_rgb[2], 1.0]);
                // Core radius 0.2 -> exact radial distance from center_xz is 0.2.
                let r = ((v.pos[0] - 10.5).hypot(v.pos[2] - (-19.5))).abs();
                assert!((r - BEACON_CORE_RADIUS).abs() < 1e-4, "core radius={r}");
            }
            for v in aura_slice {
                assert_eq!(
                    v.color,
                    [seg.color_rgb[0], seg.color_rgb[1], seg.color_rgb[2], 0.125]
                );
                // Aura spans exact [bx+0.2..bx+0.8] x [bz+0.2..bz+0.8].
                assert!(v.pos[0] >= 10.2 - 1e-5 && v.pos[0] <= 10.8 + 1e-5);
                assert!(v.pos[2] >= -19.8 - 1e-5 && v.pos[2] <= -19.2 + 1e-5);
            }
        }

        // Verify exact vertical bounds and V-scroll difference across world_time.
        let min_y = core_v.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        let max_y = core_v
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((min_y - 64.0).abs() < 1e-5);
        assert!((max_y - (64.0 + 256.0)).abs() < 1e-4);

        let mut core_v2 = Vec::new();
        let mut core_i2 = Vec::new();
        let mut aura_v2 = Vec::new();
        let mut aura_i2 = Vec::new();
        build_beacon_beam_mesh_scaled(
            [10.0, 64.0, -20.0],
            &segments[..1],
            14.0,
            1.0,
            &mut core_v2,
            &mut core_i2,
            &mut aura_v2,
            &mut aura_i2,
        );
        // Core rotates and UV scrolls between t=12.5 and t=14.0.
        assert!((core_v[0].pos[0] - core_v2[0].pos[0]).abs() > 1e-3);
        assert!((core_v[1].uv[1] - core_v2[1].uv[1]).abs() > 1e-3);
        // Core V span = 2.5 * height, aura V span = 1.0 * height.
        assert!(((core_v2[0].uv[1] - core_v2[1].uv[1]) - 2.5).abs() < 1e-5);
        assert!(((aura_v2[0].uv[1] - aura_v2[1].uv[1]) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn entity_shadow_hugs_multi_level_ground_with_exact_vanilla_uvs_bias_and_falloff() {
        // Entity standing at (0.5, 65.0, 0.5) with radius 0.5, alpha 1.0:
        // - Block (0, 64, 0) top at y=65.0 (right beneath feet), light=1.0 -> alpha = 0.5
        // - Block (1, 63, 0) top at y=64.0 (1-block step down), light=0.8 -> alpha = (1.0 - 0.5) * 0.5 * 0.8 = 0.2
        // - Block (0, 65, 0) adjacent wall top at y=66.0 (> ey) -> must be culled!
        let mut verts = Vec::new();
        let mut idxs = Vec::new();

        let emitted = build_entity_shadow_mesh(
            [0.5, 65.0, 0.5],
            0.5,
            1.0,
            |bx, by, bz| match (bx, by, bz) {
                (0, 64, 0) => Some((65.0, 1.0)),
                (1, 63, 0) => Some((64.0, 0.8)),
                (0, 65, 0) => Some((66.0, 1.0)), // above feet -> must not cast shadow upward
                _ => None,
            },
            &mut verts,
            &mut idxs,
        );

        assert_eq!(emitted, 2);
        assert_eq!(verts.len(), 8);
        assert_eq!(idxs.len(), 12);
        assert_valid_quad_mesh("EntityShadow", &verts, &idxs, false);

        // Quad 0: block (0, 64, 0), top_y=65.0 -> y=65.015625, alpha=0.5, UV spans [0..1]x[0..1].
        let q0 = &verts[0..4];
        for v in q0 {
            assert!((v.pos[1] - (65.0 + ENTITY_SHADOW_Y_BIAS)).abs() < 1e-6);
            assert_eq!(v.normal, [0.0, 1.0, 0.0]);
            assert!((v.color[3] - 0.5).abs() < 1e-6);
        }
        assert!((q0[0].uv[0] - 1.0).abs() < 1e-6); // (0.5 - 0.0)/(2*0.5) + 0.5 = 1.0
        assert!((q0[2].uv[0] - 0.0).abs() < 1e-6); // (0.5 - 1.0)/(2*0.5) + 0.5 = 0.0
        assert!((q0[0].uv[1] - 1.0).abs() < 1e-6);
        assert!((q0[1].uv[1] - 0.0).abs() < 1e-6);

        // Quad 1: block (1, 63, 0), top_y=64.0 -> y=64.015625, alpha=0.2.
        let q1 = &verts[4..8];
        for v in q1 {
            assert!((v.pos[1] - (64.0 + ENTITY_SHADOW_Y_BIAS)).abs() < 1e-6);
            assert!((v.color[3] - 0.2).abs() < 1e-6);
        }

        // Entity 2.5 blocks above ground must emit 0 shadow quads.
        let mut far_v = Vec::new();
        let mut far_i = Vec::new();
        let far_emitted = build_entity_shadow_mesh(
            [0.5, 67.5, 0.5],
            0.5,
            1.0,
            |bx, by, bz| {
                if bx == 0 && by == 64 && bz == 0 {
                    Some((65.0, 1.0))
                } else {
                    None
                }
            },
            &mut far_v,
            &mut far_i,
        );
        assert_eq!(far_emitted, 0);
        assert!(far_v.is_empty());
    }

    #[test]
    fn player_cape_matches_10x16x1_64x32_uvs_pitch_roll_clamps_and_sneak_drop() {
        let mut idle_v = Vec::new();
        let mut idle_i = Vec::new();
        build_player_cape_mesh([0.0, 64.0, 0.0], 0.0, false, 0.0, 0.0, &mut idle_v, &mut idle_i);
        assert_eq!(idle_v.len(), PLAYER_CAPE_VERTEX_COUNT);
        assert_eq!(idle_i.len(), PLAYER_CAPE_INDEX_COUNT);
        assert_valid_quad_mesh("PlayerCapeIdle", &idle_v, &idle_i, true);

        // Outward normals on all 6 faces of the cape cuboid.
        let center: Vec3 =
            idle_v.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / (idle_v.len() as f32);
        for face in 0..6 {
            let q = &idle_v[face * 4..(face + 1) * 4];
            let fc = (Vec3::from(q[0].pos)
                + Vec3::from(q[1].pos)
                + Vec3::from(q[2].pos)
                + Vec3::from(q[3].pos))
                * 0.25;
            assert!(Vec3::from(q[0].normal).dot(fc - center) > 0.0);
        }

        // Exact 64x32 UV bounds for 10x16x1 box at (0, 0): u <= 22/64, v <= 17/32.
        let max_u = idle_v.iter().map(|v| v.uv[0]).fold(0.0_f32, f32::max);
        let max_v = idle_v.iter().map(|v| v.uv[1]).fold(0.0_f32, f32::max);
        assert!((max_u - 22.0 / 64.0).abs() < 1e-6, "max_u={max_u}");
        assert!((max_v - 17.0 / 32.0).abs() < 1e-6, "max_v={max_v}");

        // Facing South (+Z, body_yaw=0): cape sits behind the back (-Z).
        let avg_z_idle = idle_v.iter().map(|v| v.pos[2]).sum::<f32>() / (idle_v.len() as f32);
        assert!(avg_z_idle < -0.1, "cape should sit behind player (-Z): {avg_z_idle}");

        // Forward swing pitch lifts cape backward (-Z) and upward (+Y), and clamps cleanly at 150°.
        let mut run_v = Vec::new();
        let mut run_i = Vec::new();
        build_player_cape_mesh([0.0, 64.0, 0.0], 0.0, false, 150.0, 0.0, &mut run_v, &mut run_i);
        let mut clamped_v = Vec::new();
        let mut clamped_i = Vec::new();
        build_player_cape_mesh(
            [0.0, 64.0, 0.0],
            0.0,
            false,
            999.0,
            0.0,
            &mut clamped_v,
            &mut clamped_i,
        );
        assert_eq!(run_v, clamped_v, "swing_pitch must clamp at 150°");

        let avg_z_run = run_v.iter().map(|v| v.pos[2]).sum::<f32>() / (run_v.len() as f32);
        assert!(
            avg_z_run < avg_z_idle - 0.3,
            "sprinting should billow cape further back (-Z): idle={avg_z_idle}, run={avg_z_run}"
        );

        // Roll clamps at +/-20°.
        let mut roll20_v = Vec::new();
        let mut roll20_i = Vec::new();
        build_player_cape_mesh(
            [0.0, 64.0, 0.0],
            0.0,
            false,
            20.0,
            20.0,
            &mut roll20_v,
            &mut roll20_i,
        );
        let mut roll90_v = Vec::new();
        let mut roll90_i = Vec::new();
        build_player_cape_mesh(
            [0.0, 64.0, 0.0],
            0.0,
            false,
            20.0,
            90.0,
            &mut roll90_v,
            &mut roll90_i,
        );
        assert_eq!(roll20_v, roll90_v, "roll must clamp at 20°");

        // Sneaking drops cape top pivot down and pitches backward by +25°.
        let mut sneak_v = Vec::new();
        let mut sneak_i = Vec::new();
        build_player_cape_mesh([0.0, 64.0, 0.0], 0.0, true, 0.0, 0.0, &mut sneak_v, &mut sneak_i);
        let top_idle = idle_v
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        let top_sneak = sneak_v
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            top_sneak < top_idle - 0.05,
            "sneaking should drop cape pivot Y: idle={top_idle}, sneak={top_sneak}"
        );
    }

    #[test]
    fn stuck_arrows_reexported_and_body_dimensions_builder_are_deterministic_and_valid() {
        let anim = PlayerAnimState {
            body_yaw_deg: 45.0,
            is_sneaking: false,
            ..Default::default()
        };
        let mut v_biped = Vec::new();
        let mut i_biped = Vec::new();
        let n1 = build_stuck_arrow_mesh([5.0, 64.0, -3.0], &anim, 1337, 4, &mut v_biped, &mut i_biped);
        assert_eq!(n1, 4);
        assert_eq!(v_biped.len(), 4 * STUCK_ARROW_VERTEX_COUNT);
        assert_eq!(i_biped.len(), 4 * STUCK_ARROW_INDEX_COUNT);
        assert_valid_quad_mesh("StuckArrowsBiped", &v_biped, &i_biped, true);

        // Body-dimensions builder at player dimensions (0.6 x 1.8) must match bit-identically!
        let mut v_body = Vec::new();
        let mut i_body = Vec::new();
        let n2 = build_stuck_arrow_mesh_for_body(
            [5.0, 64.0, -3.0],
            45.0,
            false,
            0.6,
            1.8,
            1337,
            4,
            &mut v_body,
            &mut i_body,
        );
        assert_eq!(n2, 4);
        assert_eq!(v_body, v_biped);
        assert_eq!(i_body, i_biped);

        // Non-player entity dimensions (e.g. tall 0.6 x 2.9 Enderman) stay valid & unstretched.
        let mut v_tall = Vec::new();
        let mut i_tall = Vec::new();
        let n3 = build_stuck_arrow_mesh_for_body(
            [0.0, 64.0, 0.0],
            0.0,
            false,
            0.6,
            2.9,
            42,
            6,
            &mut v_tall,
            &mut i_tall,
        );
        assert_eq!(n3, 6);
        assert_valid_quad_mesh("StuckArrowsTall", &v_tall, &i_tall, true);
        let max_y = v_tall
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(max_y > 65.5, "tall entity arrows should span upper body: max_y={max_y}");
    }

    #[test]
    fn piston_moving_arm_translates_arbitrary_baked_quads_smoothly_extending_and_retracting() {
        let top_quad = BakedBlockQuad::from_flat(
            [
                [0.0, 1.0, 0.0],
                [0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
                [1.0, 1.0, 0.0],
            ],
            [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
            [0.0, 1.0, 0.0],
            [0.9, 0.85, 0.8, 1.0],
        );

        // Extending East (facing=5, dx=+1): offset = (progress - 1.0) * (+1, 0, 0).
        // At progress=0.25 -> offset = -0.75 -> block_origin.x (10) - 0.75 = 9.25.
        let mut ext_v = Vec::new();
        let mut ext_i = Vec::new();
        let q_ext = build_piston_moving_arm_mesh(
            [10.0, 64.0, 20.0],
            5,
            0.25,
            true,
            &[top_quad],
            &mut ext_v,
            &mut ext_i,
        );
        assert_eq!(q_ext, 1);
        assert_eq!(ext_v.len(), 4);
        assert_eq!(ext_i.len(), 6);
        assert_valid_quad_mesh("PistonExtending", &ext_v, &ext_i, true);
        assert!((ext_v[0].pos[0] - 9.25).abs() < 1e-6);
        assert!((ext_v[2].pos[0] - 10.25).abs() < 1e-6);
        assert!((ext_v[0].pos[1] - 65.0).abs() < 1e-6);
        assert_eq!(ext_v[0].color, [0.9, 0.85, 0.8, 1.0]);

        // Retracting Up (facing=1, dy=+1): offset = (1.0 - progress) * (0, +1, 0).
        // At progress=0.25 -> offset = +0.75 -> block_origin.y (64) + 1.0 + 0.75 = 65.75.
        let mut ret_v = Vec::new();
        let mut ret_i = Vec::new();
        let q_ret = build_piston_moving_arm_mesh(
            [10.0, 64.0, 20.0],
            1,
            0.25,
            false,
            &[top_quad],
            &mut ret_v,
            &mut ret_i,
        );
        assert_eq!(q_ret, 1);
        assert_valid_quad_mesh("PistonRetracting", &ret_v, &ret_i, true);
        assert!((ret_v[0].pos[1] - 65.75).abs() < 1e-6);

        // Verify vanilla TileEntityPistonRenderer SHORT head transition & progress interpolation.
        assert!(piston_head_is_short(0.25, true));
        assert!(!piston_head_is_short(0.5, true));
        assert!(!piston_head_is_short(0.25, false));
        assert!(piston_head_is_short(0.5, false));
        assert!((piston_progress(0.0, 0.5, 0.5) - 0.25).abs() < 1e-6);
        assert!((piston_progress(0.5, 1.0, 1.5) - 1.0).abs() < 1e-6);

        // Verify all 6 facing normals match vanilla EnumFacing indices.
        assert_eq!(piston_facing_normal(0), [0.0, -1.0, 0.0]);
        assert_eq!(piston_facing_normal(1), [0.0, 1.0, 0.0]);
        assert_eq!(piston_facing_normal(2), [0.0, 0.0, -1.0]);
        assert_eq!(piston_facing_normal(3), [0.0, 0.0, 1.0]);
        assert_eq!(piston_facing_normal(4), [-1.0, 0.0, 0.0]);
        assert_eq!(piston_facing_normal(5), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn guardian_beam_orients_scrolls_rotates_and_cycles_rgb_charge() {
        let start = [2.0, 64.5, -3.0];
        let target = [6.0, 67.5, -3.0]; // delta = (4, 3, 0), dist = 5.0 -> beam_len = 6.0

        // Progress = 0.0 -> purple/blue tint (64, 32, 128)
        let mut v0 = Vec::new();
        let mut i0 = Vec::new();
        let q0 = build_guardian_beam_mesh(start, target, 0.0, 10.0, &mut v0, &mut i0);
        assert_eq!(q0, 6);
        assert_eq!(v0.len(), GUARDIAN_BEAM_VERTEX_COUNT);
        assert_eq!(i0.len(), GUARDIAN_BEAM_INDEX_COUNT);
        assert_valid_quad_mesh("GuardianBeamStart", &v0, &i0, false);

        assert!((v0[0].color[0] - 64.0 / 255.0).abs() < 1e-5);
        assert!((v0[0].color[1] - 32.0 / 255.0).abs() < 1e-5);
        assert!((v0[0].color[2] - 128.0 / 255.0).abs() < 1e-5);
        assert_eq!(v0[0].color[3], 1.0);

        // Ribbon V span = beam_len * 2.5 = 6.0 * 2.5 = 15.0
        assert!(((v0[0].uv[1] - v0[1].uv[1]) - 15.0).abs() < 1e-4);

        // Center of end-cap starburst (last 8 verts) lies at start + dir * (dist + 1.0) = (6.8, 68.1, -3.0).
        let cap_center = v0[16..20]
            .iter()
            .map(|v| Vec3::from(v.pos))
            .sum::<Vec3>()
            * 0.25;
        let expected_tip = Vec3::from(start) + (Vec3::from(target) - Vec3::from(start)).normalize() * 6.0;
        assert!(
            (cap_center - expected_tip).length() < 1e-4,
            "cap_center={cap_center:?} expected={expected_tip:?}"
        );

        // Progress = 0.85 -> high red/orange tint, later world_time rotates beam & scrolls V UV.
        let mut v1 = Vec::new();
        let mut i1 = Vec::new();
        let q1 = build_guardian_beam_mesh(start, target, 0.85, 11.25, &mut v1, &mut i1);
        assert_eq!(q1, 6);
        assert_valid_quad_mesh("GuardianBeamCharged", &v1, &i1, false);
        assert!(v1[0].color[0] > v0[0].color[0] + 0.5);
        assert!(v1[0].color[1] > v0[0].color[1] + 0.4);
        assert!(v1[0].color[2] < v0[0].color[2] - 0.1);
        assert!((v1[0].pos[2] - v0[0].pos[2]).abs() > 1e-3, "beam should rotate with world_time");
        assert!((v1[1].uv[1] - v0[1].uv[1]).abs() > 1e-3, "beam V UV should scroll with world_time");

        // Progress = 1.0 clamps red cleanly to 1.0 (no >1.0 or byte-wrap corruption).
        let mut v_full = Vec::new();
        let mut i_full = Vec::new();
        assert_eq!(build_guardian_beam_mesh(start, target, 1.0, 12.0, &mut v_full, &mut i_full), 6);
        assert!((v_full[0].color[0] - 1.0).abs() < 1e-6);
        assert!((v_full[0].color[1] - 224.0 / 255.0).abs() < 1e-5);
        assert!((v_full[0].color[2] - 64.0 / 255.0).abs() < 1e-5);

        // Degenerate / non-finite inputs safely emit 0 quads.
        let mut v_bad = Vec::new();
        let mut i_bad = Vec::new();
        assert_eq!(build_guardian_beam_mesh(start, start, 0.5, 1.0, &mut v_bad, &mut i_bad), 0);
        assert_eq!(
            build_guardian_beam_mesh([f32::NAN, 0.0, 0.0], target, 0.5, 1.0, &mut v_bad, &mut i_bad),
            0
        );
        assert!(v_bad.is_empty());
    }

    #[test]
    fn entity_shadow_vertical_scan_depth_matches_render_java_shadow_radius() {
        // 1. Player (r=0.5) standing on a lower slab at by=64 (top_y=64.5) must NOT cast shadow
        // onto a floor 2 blocks below at by=62 (top_y=63.0), matching `Render.java:147 & 159`.
        let mut v_slab = Vec::new();
        let mut i_slab = Vec::new();
        let emitted_slab = build_entity_shadow_mesh(
            [0.5, 64.5, 0.5],
            0.5,
            1.0,
            |bx, by, bz| match (bx, by, bz) {
                (0, 64, 0) => Some((64.5, 1.0)), // slab right under feet
                (1, 62, 0) => Some((63.0, 1.0)), // floor 2 blocks below slab -> must NOT be scanned!
                _ => None,
            },
            &mut v_slab,
            &mut i_slab,
        );
        assert_eq!(emitted_slab, 1, "shadow must not project 2 blocks down from slab");
        assert!((v_slab[0].pos[1] - (64.5 + ENTITY_SHADOW_Y_BIAS)).abs() < 1e-6);

        // 2. Player jumping 1.6 blocks above ground by=64 (ey=66.6, r=0.5 -> floor(66.1)-1 = 65 > 64)
        // emits 0 shadow quads, whereas jumping 0.6 blocks (ey=65.6 -> floor(65.1)-1 = 64) still casts.
        let mut v_jump_hi = Vec::new();
        let mut i_jump_hi = Vec::new();
        assert_eq!(
            build_entity_shadow_mesh(
                [0.5, 66.6, 0.5],
                0.5,
                1.0,
                |bx, by, bz| (bx == 0 && by == 64 && bz == 0).then_some((65.0, 1.0)),
                &mut v_jump_hi,
                &mut i_jump_hi,
            ),
            0
        );
        let mut v_jump_mid = Vec::new();
        let mut i_jump_mid = Vec::new();
        assert_eq!(
            build_entity_shadow_mesh(
                [0.5, 65.6, 0.5],
                0.5,
                1.0,
                |bx, by, bz| (bx == 0 && by == 64 && bz == 0).then_some((65.0, 1.0)),
                &mut v_jump_mid,
                &mut i_jump_mid,
            ),
            1
        );

        // 3. Dropped item (r=0.15) hovering 0.2 blocks above ground by=64 (ey=65.2) still shadows
        // by=64, without projecting onto by=63 below it.
        let mut v_item = Vec::new();
        let mut i_item = Vec::new();
        let emitted_item = build_entity_shadow_mesh(
            [0.5, 65.2, 0.5],
            0.15,
            1.0,
            |bx, by, bz| match (bx, by, bz) {
                (0, 64, 0) => Some((65.0, 1.0)),
                (0, 63, 0) => Some((64.0, 1.0)),
                _ => None,
            },
            &mut v_item,
            &mut i_item,
        );
        assert_eq!(emitted_item, 1);
        assert!((v_item[0].pos[1] - (65.0 + ENTITY_SHADOW_Y_BIAS)).abs() < 1e-6);
    }

    #[test]
    fn beacon_beam_scaled_ramps_smoothly_and_matches_full_at_one() {
        let segs = [
            BeaconBeamSegment::new(0.0, 10.0, [1.0, 1.0, 1.0]),
            BeaconBeamSegment::new(10.0, 30.0, [1.0, 0.2, 0.2]),
        ];
        let (mut cv0, mut ci0, mut av0, mut ai0) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        assert_eq!(
            build_beacon_beam_mesh_scaled([0.0, 64.0, 0.0], &segs, 10.0, 0.0, &mut cv0, &mut ci0, &mut av0, &mut ai0),
            0
        );
        assert!(cv0.is_empty() && av0.is_empty());

        let (mut cv_half, mut ci_half, mut av_half, mut ai_half) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        assert_eq!(
            build_beacon_beam_mesh_scaled([0.0, 64.0, 0.0], &segs, 10.0, 0.5, &mut cv_half, &mut ci_half, &mut av_half, &mut ai_half),
            2
        );
        let max_y_half = cv_half.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!((max_y_half - 84.0).abs() < 1e-4, "expected 50% of 40 blocks (y=84), got {max_y_half}");

        let (mut cv_full, mut ci_full, mut av_full, mut ai_full) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (mut cv_clamped, mut ci_clamped, mut av_clamped, mut ai_clamped) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        assert_eq!(
            build_beacon_beam_mesh_scaled([0.0, 64.0, 0.0], &segs, 10.0, 1.0, &mut cv_full, &mut ci_full, &mut av_full, &mut ai_full),
            2
        );
        assert_eq!(
            build_beacon_beam_mesh_scaled([0.0, 64.0, 0.0], &segs, 10.0, 1.5, &mut cv_clamped, &mut ci_clamped, &mut av_clamped, &mut ai_clamped),
            2
        );
        let max_y_full = cv_full.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!((max_y_full - 104.0).abs() < 1e-4, "expected 100% of 40 blocks (y=104), got {max_y_full}");
        assert_eq!(cv_full, cv_clamped);
        assert_eq!(av_full, av_clamped);
    }

    #[test]
    fn emit_entity_shadow_quads_full_cube_matches_general_bit_exact() {
        for i in 0..500 {
            let ex = 8.0 + (i % 13) as f32 * 0.13;
            let ey = 64.0 + (i % 37) as f32 * 0.07;
            let ez = -3.0 + (i % 11) as f32 * 0.17;
            let radius = match i % 4 {
                0 => 0.15,
                1 => 0.35,
                2 => 0.5,
                _ => 0.9,
            };
            let alpha = 0.05 + ((i % 20) as f32) * 0.05;
            // Realistic world with opaque stone + transparent glass full-cube blocks!
            let block_kind = |bx: i32, by: i32, bz: i32| -> u8 {
                // 0 = air, 1 = opaque full-cube stone, 2 = non-opaque full-cube glass
                if by == 63 {
                    1
                } else if by == 64 && (bx + bz) & 1 == 0 {
                    if (bx ^ bz) & 2 == 0 { 1 } else { 2 }
                } else if by == 65 && (bx ^ bz) & 3 == 0 {
                    2
                } else {
                    0
                }
            };
            let solid_at = |bx: i32, by: i32, bz: i32| -> (Option<f32>, bool) {
                let k = block_kind(bx, by, bz);
                let is_opaque = k == 1;
                if k == 0 || block_kind(bx, by + 1, bz) == 1 {
                    (None, is_opaque)
                } else {
                    (Some(0.85), is_opaque)
                }
            };
            let mut ref_quads = Vec::new();
            let n_ref = emit_entity_shadow_quads(
                [ex, ey, ez],
                radius,
                alpha,
                |bx, by, bz| solid_at(bx, by, bz).0.map(|l| ((by + 1) as f32, l)),
                |x0, x1, y, z0, z1, u0, u1, v0, v1, a| {
                    ref_quads.push([x0, x1, y, z0, z1, u0, u1, v0, v1, a]);
                },
            );
            let mut fast_quads = Vec::new();
            let n_fast = emit_entity_shadow_quads_full_cube(
                [ex, ey, ez],
                radius,
                alpha,
                solid_at,
                |x0, x1, y, z0, z1, u0, u1, v0, v1, a| {
                    fast_quads.push([x0, x1, y, z0, z1, u0, u1, v0, v1, a]);
                },
            );
            assert_eq!(n_ref, n_fast, "quad count mismatch on case {i}");
            assert_eq!(ref_quads, fast_quads, "quad data mismatch on case {i}");
        }
    }
}
