//! Vanilla Minecraft 1.8.9 entity render layers (leash knot/rope, zombie villager, wither aura,
//! snowman pumpkin head, custom worn heads, witch held item, Ender Dragon glowing eyes & death beams).

use core::f32::consts::{FRAC_PI_2, PI};
use glam::{Mat4, Vec3};

use crate::armor_layers::JavaRandom;
use crate::biped::{
    DEFAULT_COLOR, HURT_FLASH_COLOR, LIVING_ENTITY_Y_OFFSET, ModelBiped, PLAYER_RENDER_SCALE,
    PlayerAnimState, wrap_degrees,
};
use crate::box_mesh::{
    BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex, MODEL_SCALE, ModelBoxPart,
};
use crate::held_item_3d::{HELD_ITEM_THICKNESS, HeldBlockFaceUvs};

use crate::geometry::append_quad;
/// Vanilla resource path for the leash knot texture (`RenderLeashKnot.leashKnotTextures`).
pub const LEASH_KNOT_TEXTURE: &str = "textures/entity/lead_knot.png";

/// Vanilla resource path for the zombie villager skin (`RenderZombie`).
pub const ZOMBIE_VILLAGER_TEXTURE: &str = "textures/entity/zombie/zombie_villager.png";

/// Vanilla resource path for the Wither armor aura (`LayerWitherAura.WITHER_ARMOR`).
pub const WITHER_ARMOR_TEXTURE: &str = "textures/entity/wither/wither_armor.png";

/// Vanilla resource path for the Ender Dragon glowing eyes (`LayerEnderDragonEyes.TEXTURE`).
pub const ENDER_DRAGON_EYES_TEXTURE: &str = "textures/entity/enderdragon/dragon_eyes.png";


/// Leash rope segment count (`RenderLiving.renderLeash`: `24` segments).
pub const LEASH_ROPE_SEGMENTS: usize = 24;

/// Leash rope half-width radius in world blocks (`RenderLiving.renderLeash`: `0.025`).
pub const LEASH_ROPE_RADIUS: f32 = 0.025;

/// Light-brown leash segment color (`RenderLiving.renderLeash`: `0.5, 0.4, 0.3`).
pub const LEASH_COLOR_LIGHT: [f32; 4] = [0.5, 0.4, 0.3, 1.0];

/// Dark-brown alternating leash segment color (`0.7×` of [`LEASH_COLOR_LIGHT`]).
pub const LEASH_COLOR_DARK: [f32; 4] = [0.35, 0.28, 0.21, 1.0];

/// Vertices emitted per leash knot (`1` cuboid = `24`).
pub const LEASH_KNOT_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;
/// Indices emitted per leash knot (`1` cuboid = `36`).
pub const LEASH_KNOT_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Vertices emitted per non-degenerate leash rope (`24` segments × `2` crossed double-sided ribbons × `4`).
pub const LEASH_ROPE_VERTEX_COUNT: usize = LEASH_ROPE_SEGMENTS * 4 * 4;
/// Indices emitted per non-degenerate leash rope (`24` segments × `4` quads × `6`).
pub const LEASH_ROPE_INDEX_COUNT: usize = LEASH_ROPE_SEGMENTS * 4 * 6;

/// Vertices emitted per Zombie Villager (`7` cuboids: head, nose, body, 2 arms, 2 legs = `168`).
pub const ZOMBIE_VILLAGER_VERTEX_COUNT: usize = 7 * BOX_VERTEX_COUNT;
/// Indices emitted per Zombie Villager (`7` cuboids = `252`).
pub const ZOMBIE_VILLAGER_INDEX_COUNT: usize = 7 * BOX_INDEX_COUNT;

/// Wither armor aura inflation in model pixels (`LayerWitherAura`: `new ModelWither(0.5F)`).
pub const WITHER_AURA_INFLATE: f32 = 0.5;

/// Exact vanilla 1.8.9 `LayerWitherAura.java:31` additive vertex color (`0.5, 0.5, 0.5, 1.0`).
pub const WITHER_AURA_COLOR: [f32; 4] = [0.5, 0.5, 0.5, 1.0];

/// Vertices emitted per Wither armor aura (`9` cuboids = `216`).
pub const WITHER_AURA_VERTEX_COUNT: usize = 9 * BOX_VERTEX_COUNT;
/// Indices emitted per Wither armor aura (`9` cuboids = `324`).
pub const WITHER_AURA_INDEX_COUNT: usize = 9 * BOX_INDEX_COUNT;

/// Block scale for worn custom heads and Snowman pumpkin (`LayerSnowmanHead` / `LayerCustomHead`: `0.625F`).
pub const HEAD_BLOCK_SCALE: f32 = 0.625;

/// Slight head inflation in model pixels for `LayerEnderDragonEyes` to prevent Z-fighting.
pub const ENDER_DRAGON_EYES_INFLATE: f32 = 0.08;

/// Fullbright pure white vertex color for `LayerEnderDragonEyes` (`LayerEnderDragonEyes.java:29`:
/// `GlStateManager.color(1.0F, 1.0F, 1.0F, 1.0F)` — `dragon_eyes.png` already carries its purple pigment).
pub const ENDER_DRAGON_EYES_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Vertices emitted per Ender Dragon eyes overlay (`1` head cuboid = `24`).
pub const ENDER_DRAGON_EYES_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;
/// Indices emitted per Ender Dragon eyes overlay (`1` head cuboid = `36`).
pub const ENDER_DRAGON_EYES_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Maximum Ender Dragon death animation duration in ticks (`LayerEnderDragonDeath`: `200.0F`).
pub const ENDER_DRAGON_DEATH_DURATION_TICKS: f32 = 200.0;

/// Vertices emitted per Ender Dragon death light beam cone (`3` side triangles × `3` vertices = `9`).
pub const ENDER_DRAGON_DEATH_BEAM_VERTEX_COUNT: usize = 9;
/// Indices emitted per Ender Dragon death light beam cone (`3` side triangles × `3` indices = `9`).
pub const ENDER_DRAGON_DEATH_BEAM_INDEX_COUNT: usize = 9;


#[inline]
fn mob_world_transform_death(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    render_scale: f32,
    death_time: f32,
) -> Mat4 {
    let death_deg = crate::mobs::player::death_tip_angle_deg(death_time);
    if death_deg <= 0.0 {
        let (s, c) = crate::box_mesh::fast_sin_cos_f32((180.0 - anim.body_yaw_deg).to_radians());
        return Mat4::from_cols(
            glam::Vec4::new(-render_scale * c, 0.0, render_scale * s, 0.0),
            glam::Vec4::new(0.0, -render_scale, 0.0, 0.0),
            glam::Vec4::new(render_scale * s, 0.0, render_scale * c, 0.0),
            glam::Vec4::new(
                world_pos[0],
                world_pos[1] - render_scale * LIVING_ENTITY_Y_OFFSET,
                world_pos[2],
                1.0,
            ),
        );
    }
    let mut m = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians());
    m *= crate::box_mesh::fast_rot_z(death_deg.to_radians());
    m * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_scale(Vec3::splat(render_scale))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0))
}

#[inline]
fn head_angles_rad(anim: &PlayerAnimState) -> (f32, f32) {
    let rx = anim.head_pitch_deg.to_radians();
    let ry = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg).to_radians();
    (rx, ry)
}

#[inline]
fn vertex_color(anim: &PlayerAnimState) -> [f32; 4] {
    if anim.hurt_flash {
        HURT_FLASH_COLOR
    } else {
        DEFAULT_COLOR
    }
}

#[inline]
const fn box64x64(
    tex_u: u32,
    tex_v: u32,
    origin: [f32; 3],
    size: [u32; 3],
    inflate: f32,
    pivot: [f32; 3],
) -> ModelBoxPart {
    ModelBoxPart::new(tex_u, tex_v, origin, size, inflate, pivot).with_texture_size(64.0, 64.0)
}

#[inline]
const fn box256x256(
    tex_u: u32,
    tex_v: u32,
    origin: [f32; 3],
    size: [u32; 3],
    inflate: f32,
    pivot: [f32; 3],
) -> ModelBoxPart {
    ModelBoxPart::new(tex_u, tex_v, origin, size, inflate, pivot).with_texture_size(256.0, 256.0)
}

#[allow(clippy::too_many_arguments)]
fn append_world_quad(
    w0: Vec3,
    w1: Vec3,
    w2: Vec3,
    w3: Vec3,
    uv0: [f32; 2],
    uv1: [f32; 2],
    uv2: [f32; 2],
    uv3: [f32; 2],
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let normal = (w1 - w0).cross(w2 - w0).normalize_or_zero().to_array();
    let base = vertices.len() as u32;
    vertices.push(EntityVertex {
        pos: w0.to_array(),
        uv: uv0,
        normal,
        color,
    });
    vertices.push(EntityVertex {
        pos: w1.to_array(),
        uv: uv1,
        normal,
        color,
    });
    vertices.push(EntityVertex {
        pos: w2.to_array(),
        uv: uv2,
        normal,
        color,
    });
    vertices.push(EntityVertex {
        pos: w3.to_array(),
        uv: uv3,
        normal,
        color,
    });
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Appends a centered axis-aligned shaded cube `[-0.5..+0.5]^3` transformed by `world_mat`
/// (which must have positive determinant for outward CCW winding).
pub(crate) fn append_centered_shaded_cube(
    world_mat: Mat4,
    face_uvs: &HeldBlockFaceUvs,
    base_color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    crate::geometry::append_shaded_box(
        world_mat,
        Vec3::splat(-0.5),
        Vec3::splat(0.5),
        face_uvs,
        base_color,
        vertices,
        indices,
    );
}

/// Appends a thickness-extruded 3D handheld item prism (`[-0.5..+0.5] × [-0.5..+0.5] × [-half_z..+half_z]`)
/// with mirrored back face UVs and 1px rim UVs.
fn append_extruded_item_prism(
    transform: Mat4,
    item_uv: [f32; 4],
    tint: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let [u0, v0, u1, v1] = item_uv;
    let du = (u1 - u0) / 16.0;
    let dv = (v1 - v0) / 16.0;
    let hx = 0.5;
    let hy = 0.5;
    let hz = HELD_ITEM_THICKNESS * 0.5;

    let faces: [([Vec3; 4], [f32; 4], bool); 6] = [
        // +Y top rim
        (
            [
                Vec3::new(-hx, hy, -hz),
                Vec3::new(-hx, hy, hz),
                Vec3::new(hx, hy, hz),
                Vec3::new(hx, hy, -hz),
            ],
            [u0, v0, u1, v0 + dv],
            false,
        ),
        // -Y bottom rim
        (
            [
                Vec3::new(-hx, -hy, hz),
                Vec3::new(-hx, -hy, -hz),
                Vec3::new(hx, -hy, -hz),
                Vec3::new(hx, -hy, hz),
            ],
            [u0, v1 - dv, u1, v1],
            false,
        ),
        // +Z front face
        (
            [
                Vec3::new(-hx, hy, hz),
                Vec3::new(-hx, -hy, hz),
                Vec3::new(hx, -hy, hz),
                Vec3::new(hx, hy, hz),
            ],
            item_uv,
            false,
        ),
        // -Z back face (horizontally mirrored)
        (
            [
                Vec3::new(hx, hy, -hz),
                Vec3::new(hx, -hy, -hz),
                Vec3::new(-hx, -hy, -hz),
                Vec3::new(-hx, hy, -hz),
            ],
            item_uv,
            true,
        ),
        // +X right rim
        (
            [
                Vec3::new(hx, hy, hz),
                Vec3::new(hx, -hy, hz),
                Vec3::new(hx, -hy, -hz),
                Vec3::new(hx, hy, -hz),
            ],
            [u1 - du, v0, u1, v1],
            false,
        ),
        // -X left rim
        (
            [
                Vec3::new(-hx, hy, -hz),
                Vec3::new(-hx, -hy, -hz),
                Vec3::new(-hx, -hy, hz),
                Vec3::new(-hx, hy, hz),
            ],
            [u0, v0, u0 + du, v1],
            false,
        ),
    ];

    vertices.reserve(BOX_VERTEX_COUNT);
    indices.reserve(BOX_INDEX_COUNT);

    for (corners, [fu0, fv0, fu1, fv1], mirror_u) in faces {
        let (ua, ub) = if mirror_u { (fu1, fu0) } else { (fu0, fu1) };
        append_quad(
            transform,
            corners[0],
            corners[1],
            corners[2],
            corners[3],
            [ua, fv0],
            [ua, fv1],
            [ub, fv1],
            [ub, fv0],
            tint,
            vertices,
            indices,
        );
    }
}

// ============================================================================
// 1. Leash Knot & Hanging Leash Rope (ModelLeashKnot + RenderLiving.renderLeash)
// ============================================================================

/// Builds and appends the vanilla Minecraft 1.8.9 `ModelLeashKnot` fence-post knot mesh
/// (`net.minecraft.client.model.ModelLeashKnot` & `RenderLeashKnot.doRender`).
///
/// - Exact `6×8×6` box at `[-3.0, -6.0, -3.0]`, pivot `[0.0, 0.0, 0.0]`, UV `(0, 0)` on `64×32`
///   `textures/entity/lead_knot.png`.
/// - Applies `RenderLeashKnot.doRender` transform: `T(world_pos) * S(-1, -1, 1)` (positive
///   determinant, outward CCW normals).
/// - Appends `24` vertices and `36` indices.
pub fn build_leash_knot_mesh(
    world_pos: [f32; 3],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let knot = ModelBoxPart::new(0, 0, [-3.0, -6.0, -3.0], [6, 8, 6], 0.0, [0.0, 0.0, 0.0])
        .with_texture_size(32.0, 32.0);
    let base =
        Mat4::from_translation(Vec3::from(world_pos)) * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
    knot.append_mesh(base, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
}

/// Evaluates a point along the vanilla 1.8.9 `RenderLiving.renderLeash` 24-segment parabolic
/// hanging leash curve directly connecting `start` (`seg_idx == 0`) to `end` (`seg_idx == 24`).
#[inline]
fn leash_curve_point(start: Vec3, end: Vec3, seg_idx: usize) -> Vec3 {
    let t = seg_idx as f32 / LEASH_ROPE_SEGMENTS as f32;
    let d = end - start;
    // Exact parabolic droop matching `d.y * (t*t + t) * 0.5`, plus gentle catenary sag when level,
    // anchored strictly to `start` at `t = 0` and `end` at `t = 1` (no stray +1.46 block float).
    let y = start.y + d.y * (t * t + t) * 0.5 - 0.12 * 4.0 * t * (1.0 - t);
    Vec3::new(start.x + d.x * t, y, start.z + d.z * t)
}

/// Builds and appends the 24-segment vanilla Minecraft 1.8.9 hanging leash rope ribbon
/// (`net.minecraft.client.renderer.entity.RenderLiving.renderLeash`).
///
/// - Emits `24` segments of crossed double-sided ribbons (`±0.025` radius) along the parabolic
///   hanging curve from `start` to `end`, alternating between [`LEASH_COLOR_DARK`] (even segments)
///   and [`LEASH_COLOR_LIGHT`] (odd segments).
/// - Returns early without emitting geometry if `start` and `end` are coincident (`dist < 1e-4`)
///   or non-finite.
/// - Emits [`LEASH_ROPE_VERTEX_COUNT`] (`384`) vertices and [`LEASH_ROPE_INDEX_COUNT`] (`576`)
///   indices for any non-degenerate rope.
pub fn build_leash_rope_mesh(
    start: [f32; 3],
    end: [f32; 3],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let start_v = Vec3::from(start);
    let end_v = Vec3::from(end);
    if !start_v.is_finite() || !end_v.is_finite() {
        return;
    }
    let delta = end_v - start_v;
    if delta.length_squared() < 1e-8 {
        return;
    }

    // Build stable orthonormal cross-section vectors perpendicular to the rope chord.
    let dir = delta.normalize();
    let ref_up = if dir.y.abs() < 0.98 { Vec3::Y } else { Vec3::X };
    let right = dir.cross(ref_up).normalize();
    let up = right.cross(dir).normalize();

    // Two orthogonal diagonal ribbon cross-sections (X-shaped cross section matching vanilla's 2 strips).
    let diag_a = (right + up).normalize() * LEASH_ROPE_RADIUS;
    let diag_b = (right - up).normalize() * LEASH_ROPE_RADIUS;

    vertices.reserve(LEASH_ROPE_VERTEX_COUNT);
    indices.reserve(LEASH_ROPE_INDEX_COUNT);

    for seg in 0..LEASH_ROPE_SEGMENTS {
        let t0 = seg as f32 / LEASH_ROPE_SEGMENTS as f32;
        let t1 = (seg + 1) as f32 / LEASH_ROPE_SEGMENTS as f32;
        let p0 = leash_curve_point(start_v, end_v, seg);
        let p1 = leash_curve_point(start_v, end_v, seg + 1);

        let color = if seg % 2 == 0 {
            LEASH_COLOR_DARK
        } else {
            LEASH_COLOR_LIGHT
        };

        for offset in [diag_a, diag_b] {
            let a0 = p0 - offset;
            let a1 = p0 + offset;
            let b1 = p1 + offset;
            let b0 = p1 - offset;

            // Front side
            append_world_quad(
                a0,
                a1,
                b1,
                b0,
                [0.0, t0],
                [1.0, t0],
                [1.0, t1],
                [0.0, t1],
                color,
                vertices,
                indices,
            );
            // Back side (visible from all camera angles under backface culling)
            append_world_quad(
                a1,
                a0,
                b0,
                b1,
                [1.0, t0],
                [0.0, t0],
                [0.0, t1],
                [1.0, t1],
                color,
                vertices,
                indices,
            );
        }
    }
}

// ============================================================================
// 2. Zombie Villager (ModelZombieVillager.java)
// ============================================================================

/// Builds and appends the vanilla Minecraft 1.8.9 `ModelZombieVillager` mesh (`64×64` texture).
///
/// - Tall `8×10×8` villager head at `[-4, -10, -4]` with UV `(0, 32)` + `2×4×2` villager nose at
///   `[-1, -3, -6]` with UV `(24, 32)` sharing the head pivot `[0, 0, 0]`.
/// - Standard `64×64` biped torso (`8×12×4`), mirrored legs (`4×12×4`), and outstretched horizontal
///   zombie arms (`-PI/2` X rotation + attack swing + idle sway matching `ModelZombieVillager.setRotationAngles`).
/// - Supports `hurt_flash`, sneaking, head look angles, walk cycle, and attack swing.
/// - Appends [`ZOMBIE_VILLAGER_VERTEX_COUNT`] (`168`) vertices and [`ZOMBIE_VILLAGER_INDEX_COUNT`] (`252`) indices.
/// Builds and appends the vanilla Minecraft 1.8.9 `ModelZombieVillager` mesh (`64×64` texture)
/// with exact `is_baby` scaling (`0.75×` head+nose + `0.5×` body/limbs matching `ModelBiped.render`)
/// and `death_time` 90° sideways tip-over (`RendererLivingEntity.rotateCorpse`).
pub fn build_zombie_villager_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_baby: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut model = ModelBiped {
        head: box64x64(0, 32, [-4.0, -10.0, -4.0], [8, 10, 8], 0.0, [0.0, 0.0, 0.0]),
        headwear: box64x64(32, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.5, [0.0, 0.0, 0.0]),
        body: box64x64(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 0.0, [0.0, 0.0, 0.0]),
        right_arm: box64x64(40, 16, [-3.0, -2.0, -2.0], [4, 12, 4], 0.0, [-5.0, 2.0, 0.0]),
        left_arm: box64x64(40, 16, [-1.0, -2.0, -2.0], [4, 12, 4], 0.0, [5.0, 2.0, 0.0])
            .with_mirror(true),
        right_leg: box64x64(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [-1.9, 12.0, 0.0]),
        left_leg: box64x64(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], 0.0, [1.9, 12.0, 0.0])
            .with_mirror(true),
    };
    model.set_rotation_angles(anim);

    // Exact ModelZombieVillager.setRotationAngles lines 28-41 outstretched arms.
    let swing = anim.swing_progress.clamp(0.0, 1.0);
    let f = crate::box_mesh::fast_sin_f32(swing * PI);
    let f1 = crate::box_mesh::fast_sin_f32((1.0 - (1.0 - swing) * (1.0 - swing)) * PI);
    let sway_z = crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.09) * 0.05 + 0.05;
    let sway_x = crate::box_mesh::fast_sin_f32(anim.age_in_ticks * 0.067) * 0.05;

    model.right_arm.rotate_z = sway_z;
    model.left_arm.rotate_z = -sway_z;
    model.right_arm.rotate_y = -(0.1 - f * 0.6);
    model.left_arm.rotate_y = 0.1 - f * 0.6;
    model.right_arm.rotate_x = -FRAC_PI_2 - (f * 1.2 - f1 * 0.4) + sway_x;
    model.left_arm.rotate_x = -FRAC_PI_2 - (f * 1.2 - f1 * 0.4) - sway_x;

    // Nose box is attached directly to bipedHead (ModelZombieVillager.java line 21).
    let mut nose = box64x64(24, 32, [-1.0, -3.0, -6.0], [2, 4, 2], 0.0, [0.0, 0.0, 0.0]);
    nose.copy_angles_from(&model.head);

    let mut base = mob_world_transform_death(world_pos, anim, 1.0, death_time);
    if anim.is_sneaking {
        base *= Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0));
    }
    let color = vertex_color(anim);

    vertices.reserve(ZOMBIE_VILLAGER_VERTEX_COUNT);
    indices.reserve(ZOMBIE_VILLAGER_INDEX_COUNT);

    if is_baby {
        // Exact ModelBiped.render baby scaling (`0.75×` head+nose, `0.5×` body/limbs).
        let head_base = base
            * Mat4::from_scale(Vec3::splat(0.75))
            * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0));
        let body_base = base
            * Mat4::from_scale(Vec3::splat(0.5))
            * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0));
        for part in [model.head, nose] {
            part.append_mesh(head_base, MODEL_SCALE, color, vertices, indices);
        }
        for part in [
            model.body,
            model.right_arm,
            model.left_arm,
            model.right_leg,
            model.left_leg,
        ] {
            part.append_mesh(body_base, MODEL_SCALE, color, vertices, indices);
        }
    } else {
        for part in [
            model.head,
            nose,
            model.body,
            model.right_arm,
            model.left_arm,
            model.right_leg,
            model.left_leg,
        ] {
            part.append_mesh(base, MODEL_SCALE, color, vertices, indices);
        }
    }
}

#[cfg(test)]
pub(super) fn build_zombie_villager_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_zombie_villager_mesh_ex(world_pos, anim, false, 0.0, vertices, indices);
}

// ============================================================================
// 3. Wither Armor Aura (LayerWitherAura.java)
// ============================================================================

/// Builds and appends the vanilla Minecraft 1.8.9 `LayerWitherAura` armored energy shell over
/// `ModelWither` (`textures/entity/wither/wither_armor.png`, `64×64`).
///
/// - Exact `new ModelWither(0.5F)` inflated `+0.5` model-pixel shell across all 9 Wither parts
///   (`center_head`, `left_head`, `right_head`, `upper_body`, `spine`, `rib1..rib3`, `tail`) at
///   `RenderWither`'s `2.0×` scale.
/// - Applies exact `LayerWitherAura` scrolling UV offsets:
///   `u_off = cos(age_in_ticks * 0.02) * 3.0`, `v_off = age_in_ticks * 0.01`.
/// - Emits translucent cyan glow [`WITHER_AURA_COLOR`] (`[0.5, 0.5, 0.85, 0.5]`, unaffected by
///   `hurt_flash`).
/// - Appends [`WITHER_AURA_VERTEX_COUNT`] (`216`) vertices and [`WITHER_AURA_INDEX_COUNT`] (`324`) indices.
/// Builds and appends the Wither armor aura shell with exact `invul_scale` (`RenderWither.preRenderCallback`),
/// independent `side_head_angles` (`ModelWither.setLivingAnimations`), and optional `death_time` 90° tip-over.
#[allow(clippy::too_many_arguments)]
pub fn build_wither_aura_mesh_full(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    age_in_ticks: f32,
    invul_scale: f32,
    side_head_angles: Option<[(f32, f32); 2]>,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = mob_world_transform_death(world_pos, anim, invul_scale, death_time);
    let (head_rx, head_ry) = head_angles_rad(anim);
    let hover_cos = crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.1);
    let inflate = WITHER_AURA_INFLATE;

    let mut center_head = box64x64(0, 0, [-4.0, -4.0, -4.0], [8, 8, 8], inflate, [0.0, 0.0, 0.0]);
    center_head.rotate_x = head_rx;
    center_head.rotate_y = head_ry;

    let [(left_rx, left_ry), (right_rx, right_ry)] = side_head_angles.unwrap_or([
        (head_rx * 0.6, head_ry * 0.5 - 0.15),
        (head_rx * 0.6, head_ry * 0.5 + 0.15),
    ]);

    let mut left_head = box64x64(32, 0, [-4.0, -4.0, -4.0], [6, 6, 6], inflate, [-8.0, 4.0, 0.0]);
    left_head.rotate_x = left_rx;
    left_head.rotate_y = left_ry;

    let mut right_head = box64x64(32, 0, [-4.0, -4.0, -4.0], [6, 6, 6], inflate, [10.0, 4.0, 0.0]);
    right_head.rotate_x = right_rx;
    right_head.rotate_y = right_ry;

    let upper_body = box64x64(0, 16, [-10.0, 3.9, -0.5], [20, 3, 3], inflate, [0.0, 0.0, 0.0]);

    let spine_rx = (0.065 + 0.05 * hover_cos) * PI;
    let spine_pivot = [-2.0, 6.9, -0.5];
    let mut spine = box64x64(0, 22, [0.0, 0.0, 0.0], [3, 10, 3], inflate, spine_pivot);
    let mut rib1 = box64x64(24, 22, [-4.0, 1.5, 0.5], [11, 2, 2], inflate, spine_pivot);
    let mut rib2 = box64x64(24, 22, [-4.0, 4.0, 0.5], [11, 2, 2], inflate, spine_pivot);
    let mut rib3 = box64x64(24, 22, [-4.0, 6.5, 0.5], [11, 2, 2], inflate, spine_pivot);
    for p in [&mut spine, &mut rib1, &mut rib2, &mut rib3] {
        p.rotate_x = spine_rx;
    }

    let (spine_s, spine_c) = crate::box_mesh::fast_sin_cos_f32(spine_rx);
    let mut tail = box64x64(
        12,
        22,
        [0.0, 0.0, 0.0],
        [3, 6, 3],
        inflate,
        [-2.0, 6.9 + spine_c * 10.0, -0.5 + spine_s * 10.0],
    );
    tail.rotate_x = (0.265 + 0.1 * hover_cos) * PI;

    let start_vert = vertices.len();
    vertices.reserve(WITHER_AURA_VERTEX_COUNT);
    indices.reserve(WITHER_AURA_INDEX_COUNT);

    for part in [
        center_head,
        left_head,
        right_head,
        upper_body,
        spine,
        rib1,
        rib2,
        rib3,
        tail,
    ] {
        part.append_mesh(base, MODEL_SCALE, WITHER_AURA_COLOR, vertices, indices);
    }

    // LayerWitherAura.java lines 26-28: scrolling texture matrix offset.
    let u_off = crate::box_mesh::fast_cos_f32(age_in_ticks * 0.02) * 3.0;
    let v_off = age_in_ticks * 0.01;
    for v in &mut vertices[start_vert..] {
        v.uv[0] += u_off;
        v.uv[1] += v_off;
    }
}

#[cfg(test)]
pub(super) fn build_wither_aura_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    age_in_ticks: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_wither_aura_mesh_full(
        world_pos,
        anim,
        age_in_ticks,
        2.0,
        None,
        0.0,
        vertices,
        indices,
    );
}

// ============================================================================
// 4. Snowman Carved Pumpkin Head (LayerSnowmanHead.java)
// ============================================================================

/// Builds and appends the vanilla Minecraft 1.8.9 `LayerSnowmanHead` `0.625`-scale carved pumpkin
/// cube anchored to `ModelSnowMan.head`'s pivot (`[0, 4, 0]` px).
///
/// Exact `LayerSnowmanHead.doRenderLayer` matrix stack:
/// 1. `ModelSnowMan.head.postRender(0.0625F)` (`pivot = [0, 4, 0]` px, rotating with `head_yaw_deg` / `head_pitch_deg`)
/// 2. `translate(0.0, -0.34375, 0.0)`
/// 3. `rotate(180°, Y)`
/// 4. `scale(0.625, -0.625, -0.625)` over centered unit cube `[-0.5..+0.5]^3`
///
/// Combines hurt-flash tint (`LayerSnowmanHead.shouldCombineTextures() == true`).
/// Appends `24` vertices and `36` indices.
/// Builds and appends Snowman's carved pumpkin head with optional `death_time` 90° tip-over.
pub fn build_snowman_head_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    face_uvs: &HeldBlockFaceUvs,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = mob_world_transform_death(world_pos, anim, 1.0, death_time);
    let (head_rx, head_ry) = head_angles_rad(anim);

    let mut head = box64x64(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], -0.5, [0.0, 4.0, 0.0]);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let s = HEAD_BLOCK_SCALE;
    let pumpkin_mat = base
        * head.local_transform(MODEL_SCALE)
        * Mat4::from_translation(Vec3::new(0.0, -0.34375, 0.0))
        * Mat4::from_scale(Vec3::new(-s, -s, s));

    append_centered_shaded_cube(
        pumpkin_mat,
        face_uvs,
        vertex_color(anim),
        vertices,
        indices,
    );
}

#[cfg(test)]
pub(super) fn build_snowman_head_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    face_uvs: &HeldBlockFaceUvs,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_snowman_head_mesh_ex(world_pos, anim, face_uvs, 0.0, vertices, indices);
}

// ============================================================================
// 5. Custom Worn Head Block (LayerCustomHead.java)
// ============================================================================

/// Builds and appends the vanilla Minecraft 1.8.9 `LayerCustomHead` `0.625`-scale worn block cube
/// on any humanoid head (Player `0.9375`, Zombie/Skeleton/PigZombie `1.0`, Wither Skeleton `1.2`,
/// Villager `0.9375`), honoring `LayerCustomHead.java:35-59`:
/// - `is_sneaking`: `translate(0, 0.2, 0)` + `head.pivot.y = 1.0` px
/// - `!is_villager && is_baby`: `scale(0.7)` + `translate(0, 16 * 0.0625, 0)`
/// - `is_villager`: `translate(0, 0.1875, 0)` (raises block onto 10 px Villager / Zombie Villager head)
/// - `death_time`: `RendererLivingEntity.rotateCorpse` 90° sideways tip-over
#[allow(clippy::too_many_arguments)]
pub fn build_custom_head_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    face_uvs: &HeldBlockFaceUvs,
    render_scale: f32,
    is_villager: bool,
    is_baby: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut base = mob_world_transform_death(world_pos, anim, render_scale, death_time);
    if anim.is_sneaking {
        base *= Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0));
    }
    // Exact LayerCustomHead.java lines 41-46: non-villager child (e.g., Baby Zombie / Baby PigZombie)
    // scales by 1.4 / 2.0 = 0.7 and translates down by 16 * MODEL_SCALE = 1.0 before head.postRender.
    if !is_villager && is_baby {
        base *= Mat4::from_scale(Vec3::splat(0.7))
            * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0));
    }

    let (head_rx, head_ry) = head_angles_rad(anim);
    let head_pivot_y = if anim.is_sneaking { 1.0 } else { 0.0 };
    let mut head = box64x64(
        0,
        0,
        [-4.0, -8.0, -4.0],
        [8, 8, 8],
        0.0,
        [0.0, head_pivot_y, 0.0],
    );
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    let s = HEAD_BLOCK_SCALE;
    let mut block_mat = base
        * head.local_transform(MODEL_SCALE)
        * Mat4::from_translation(Vec3::new(0.0, -0.25, 0.0))
        * Mat4::from_scale(Vec3::new(-s, -s, s));

    if is_villager {
        block_mat *= Mat4::from_translation(Vec3::new(0.0, 0.1875, 0.0));
    }

    append_centered_shaded_cube(block_mat, face_uvs, vertex_color(anim), vertices, indices);
}

/// Builds and appends the vanilla Minecraft 1.8.9 `LayerCustomHead` `0.625`-scale worn block cube
/// on a player/villager head (`PLAYER_RENDER_SCALE = 0.9375`).
#[cfg(test)]
pub(super) fn build_custom_head_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    face_uvs: &HeldBlockFaceUvs,
    is_villager: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_custom_head_mesh_ex(
        world_pos,
        anim,
        face_uvs,
        PLAYER_RENDER_SCALE,
        is_villager,
        false,
        0.0,
        vertices,
        indices,
    );
}

// ============================================================================
// 6. Witch Held Item / Potion (LayerHeldItemWitch.java)
// ============================================================================

/// Builds and appends the vanilla Minecraft 1.8.9 `LayerHeldItemWitch` extruded potion/item prism
/// held tilted at the Witch's nose/hand pivot.
///
/// Exact `ModelWitch` (`field_82900_g = true`) + `LayerHeldItemWitch.doRenderLayer` stack:
/// 1. `RenderWitch` base (`PLAYER_RENDER_SCALE = 0.9375`) * `head` look transform
/// 2. `villagerNose.postRender(0.0625F)` with drinking pose (`offset = [0, 0.1875, -0.09375]`,
///    `pivot = [0, -2, 0]` px, `rotate_x = -0.9` rad)
/// 3. `translate(-0.0625, 0.53125, 0.21875)`
/// 4. Non-full3D item branch (`potion` / generic item): `translate(0.1875, 0.1875, 0.0)`,
///    `scale(0.875)`, `Rz(-20°)`, `Rx(-60°)`, `Rz(-30°)`, `Rx(-15°)`, `Rz(40°)`
/// 5. Third-person item display scale `0.55` over extruded prism (`1/16` thickness)
///
/// Appends `24` vertices and `36` indices tinted by `[tint_rgb[0], tint_rgb[1], tint_rgb[2], 1.0]`.
/// Builds and appends Witch's held potion/item prism with optional `death_time` 90° tip-over.
pub fn build_witch_held_item_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    item_uv: [f32; 4],
    tint_rgb: [f32; 3],
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let base = mob_world_transform_death(world_pos, anim, PLAYER_RENDER_SCALE, death_time);
    let (head_rx, head_ry) = head_angles_rad(anim);

    let mut head = ModelBoxPart::new(0, 0, [-4.0, -10.0, -4.0], [8, 10, 8], 0.0, [0.0, 0.0, 0.0])
        .with_texture_size(64.0, 128.0);
    head.rotate_x = head_rx;
    head.rotate_y = head_ry;

    // ModelWitch.java lines 48-52: holding-item nose pose (`field_82900_g == true`).
    let mut nose = ModelBoxPart::new(24, 0, [-1.0, -1.0, -6.0], [2, 4, 2], 0.0, [0.0, -2.0, 0.0])
        .with_texture_size(64.0, 128.0);
    nose.rotate_x = -0.9;
    let nose_offset = Mat4::from_translation(Vec3::new(0.0, 0.1875, -0.09375));

    // LayerHeldItemWitch.java lines 34-35 & 64-74.
    let item_mat = base
        * head.local_transform(MODEL_SCALE)
        * nose_offset
        * nose.local_transform(MODEL_SCALE)
        * Mat4::from_translation(Vec3::new(0.125, 0.71875, 0.21875))
        * Mat4::from_scale(Vec3::splat(0.875))
        * crate::box_mesh::fast_rot_z((-20.0_f32).to_radians())
        * crate::box_mesh::fast_rot_x((-60.0_f32).to_radians())
        * crate::box_mesh::fast_rot_z((-30.0_f32).to_radians())
        * crate::box_mesh::fast_rot_x((-15.0_f32).to_radians())
        * crate::box_mesh::fast_rot_z(40.0_f32.to_radians())
        * Mat4::from_scale(Vec3::splat(0.55));

    let color = [tint_rgb[0], tint_rgb[1], tint_rgb[2], 1.0];
    append_extruded_item_prism(item_mat, item_uv, color, vertices, indices);
}

#[cfg(test)]
pub(super) fn build_witch_held_item_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    item_uv: [f32; 4],
    tint_rgb: [f32; 3],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_witch_held_item_mesh_ex(world_pos, anim, item_uv, tint_rgb, 0.0, vertices, indices);
}

// ============================================================================
// 7. Ender Dragon Eyes & Death Beams (LayerEnderDragonEyes, LayerEnderDragonDeath)
// ============================================================================

/// Builds and appends the fullbright glowing magenta eyes overlay slightly inflated over
/// `ModelDragon`'s head (`net.minecraft.client.renderer.entity.layers.LayerEnderDragonEyes`).
///
/// - Tracks the exact 5-segment `ModelDragon` neck kinematic chain and wing-bob offset matching
///   `extra_mobs::build_ender_dragon_mesh`.
/// - Emits the `16×16×16` dragon head box (`[-8, -8, -10]`, UV `(112, 30)` on `256×256`
///   `textures/entity/enderdragon/dragon_eyes.png`) inflated by [`ENDER_DRAGON_EYES_INFLATE`]
///   (`+0.08` px) in fullbright magenta [`ENDER_DRAGON_EYES_COLOR`].
/// - Appends `24` vertices and `36` indices.
pub fn build_ender_dragon_eyes_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let (head_rx, head_ry) = head_angles_rad(anim);
    let anim_time = anim.age_in_ticks * 0.05;
    let wing_phase = anim_time * PI * 2.0;
    let mut bob = crate::box_mesh::fast_sin_f32(wing_phase - 1.0) + 1.0;
    bob = (bob * bob + bob * 2.0) * 0.05;

    // Match `RenderDragon.rotateCorpse` (`Ry(-body_yaw_deg)`) and `extra_mobs::build_ender_dragon_mesh`.
    let dragon_world = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((-anim.body_yaw_deg).to_radians())
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0));
    let base = dragon_world
        * Mat4::from_translation(Vec3::new(0.0, bob - 2.0, -3.0))
        * crate::box_mesh::fast_rot_x((bob * 2.0).to_radians());

    // Exact 5-segment neck kinematic chain from extra_mobs::build_ender_dragon_mesh.
    let mut nx = 0.0_f32;
    let mut ny = 20.0_f32;
    let mut nz = -12.0_f32;
    for i in 0..5 {
        let seg_rx = crate::box_mesh::fast_cos_f32(i as f32 * 0.45 + wing_phase) * 0.15
            + head_rx * 0.12;
        let seg_ry = head_ry * ((i + 1) as f32 / 6.0);
        let (rx_s, rx_c) = crate::box_mesh::fast_sin_cos_f32(seg_rx);
        let (ry_s, ry_c) = crate::box_mesh::fast_sin_cos_f32(seg_ry);
        ny += rx_s * 10.0;
        nz -= ry_c * rx_c * 10.0;
        nx -= ry_s * rx_c * 10.0;
    }

    let mut head = box256x256(
        112,
        30,
        [-8.0, -8.0, -10.0],
        [16, 16, 16],
        ENDER_DRAGON_EYES_INFLATE,
        [nx, ny, nz],
    );
    head.rotate_x = head_rx * 0.5;
    head.rotate_y = head_ry;

    head.append_mesh(base, MODEL_SCALE, ENDER_DRAGON_EYES_COLOR, vertices, indices);
}

/// Builds and appends the rotating translucent violet-white light beam cones radiating outward
/// during the Ender Dragon's 200-tick death sequence (`LayerEnderDragonDeath.doRenderLayer`).
///
/// - Returns early without emitting geometry when `death_ticks <= 0.0` or non-finite.
/// - Uses exact `JavaRandom::new(432)` (`new Random(432L)`) and accumulates the 6 Euler rotations
///   (with `+ progress * 90°` Z spin) per beam cone across `0..((p + p²) / 2 * 60)` beams, where
///   `p = (death_ticks / 200.0).clamp(0.0, 1.0)` and `fade = ((p - 0.8) / 0.2).clamp(0.0, 1.0)`.
/// - Each beam cone is a 3-sided pyramid (`9` vertices, `9` indices) fading from white
///   `[1.0, 1.0, 1.0, 1.0 - fade]` at the apex to transparent violet `[1.0, 0.0, 1.0, 0.0]` at the
///   outer triangular rim.
pub fn build_ender_dragon_death_beams_mesh(
    world_pos: [f32; 3],
    death_ticks: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    if !death_ticks.is_finite() || death_ticks <= 0.0 {
        return;
    }

    let progress = (death_ticks / ENDER_DRAGON_DEATH_DURATION_TICKS).clamp(0.0, 1.0);
    let fade = if progress > 0.8 {
        ((progress - 0.8) / 0.2).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let beam_limit = (progress + progress * progress) * 0.5 * 60.0;
    let beam_count = beam_limit.ceil() as usize;
    if beam_count == 0 {
        return;
    }

    let mut rng = JavaRandom::new(432);
    // LayerEnderDragonDeath.java line 32: translate(0, -1, -2) in Y-down model space -> +1 Y in world space.
    let mut beam_mat = Mat4::from_translation(Vec3::new(world_pos[0], world_pos[1] + 1.0, world_pos[2]));

    let apex_color = [1.0, 1.0, 1.0, (1.0 - fade).clamp(0.0, 1.0)];
    let outer_color = [1.0, 0.0, 1.0, 0.0];
    let uv = [0.5, 0.5];

    vertices.reserve(beam_count * ENDER_DRAGON_DEATH_BEAM_VERTEX_COUNT);
    indices.reserve(beam_count * ENDER_DRAGON_DEATH_BEAM_INDEX_COUNT);

    let mut i = 0usize;
    while (i as f32) < beam_limit {
        beam_mat *= crate::box_mesh::fast_rot_x((rng.next_float() * 360.0).to_radians());
        beam_mat *= crate::box_mesh::fast_rot_y((rng.next_float() * 360.0).to_radians());
        beam_mat *= crate::box_mesh::fast_rot_z((rng.next_float() * 360.0).to_radians());
        beam_mat *= crate::box_mesh::fast_rot_x((rng.next_float() * 360.0).to_radians());
        beam_mat *= crate::box_mesh::fast_rot_y((rng.next_float() * 360.0).to_radians());
        beam_mat *=
            crate::box_mesh::fast_rot_z((rng.next_float() * 360.0 + progress * 90.0).to_radians());

        let len = rng.next_float() * 20.0 + 5.0 + fade * 10.0;
        let width = rng.next_float() * 2.0 + 1.0 + fade * 2.0;

        let apex = beam_mat.transform_point3(Vec3::ZERO);
        let b0 = beam_mat.transform_point3(Vec3::new(-0.866 * width, len, -0.5 * width));
        let b1 = beam_mat.transform_point3(Vec3::new(0.866 * width, len, -0.5 * width));
        let b2 = beam_mat.transform_point3(Vec3::new(0.0, len, width));

        for (p1, p2) in [(b0, b1), (b1, b2), (b2, b0)] {
            let normal = (p1 - apex).cross(p2 - apex).normalize_or_zero().to_array();
            let base = vertices.len() as u32;
            vertices.push(EntityVertex {
                pos: apex.to_array(),
                uv,
                normal,
                color: apex_color,
            });
            vertices.push(EntityVertex {
                pos: p1.to_array(),
                uv,
                normal,
                color: outer_color,
            });
            vertices.push(EntityVertex {
                pos: p2.to_array(),
                uv,
                normal,
                color: outer_color,
            });
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        }

        i += 1;
    }
}
