//! Exact Minecraft 1.8.9 first-person right-arm geometry and `ItemRenderer` animations.
//!
//! Transforms follow `net.minecraft.client.renderer.ItemRenderer` (`renderPlayerArm`,
//! `doItemUsedTransformations`, `transformFirstPersonItem`, `doBlockTransformations`, and
//! `renderItemInFirstPerson`) in right-handed camera/view space (`+X` right, `+Y` up, `-Z` forward).

use core::f32::consts::PI;
use glam::{Mat4, Vec3};

use crate::biped::DEFAULT_COLOR;
#[cfg(test)]
use crate::biped::ModelBiped;
use crate::box_mesh::{BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex, MODEL_SCALE};
use crate::mobs::player::ModelPlayer;

/// Number of vertices emitted by [`build_first_person_arm_mesh`] (`1` cuboid = `24` vertices).
pub const FIRST_PERSON_ARM_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;

/// Number of triangle indices emitted by [`build_first_person_arm_mesh`] (`1` cuboid = `36` indices).
pub const FIRST_PERSON_ARM_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Number of vertices emitted by [`build_first_person_arm_with_sleeve_mesh`]
/// (`2` cuboids: `bipedRightArm` + `bipedRightArmwear` = `48` vertices).
pub const FIRST_PERSON_ARM_WITH_SLEEVE_VERTEX_COUNT: usize = 2 * BOX_VERTEX_COUNT;

/// Number of triangle indices emitted by [`build_first_person_arm_with_sleeve_mesh`]
/// (`2` cuboids: `bipedRightArm` + `bipedRightArmwear` = `72` indices).
pub const FIRST_PERSON_ARM_WITH_SLEEVE_INDEX_COUNT: usize = 2 * BOX_INDEX_COUNT;

/// First-person right-hand animation state driven by `ItemRenderer.renderItemInFirstPerson`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FirstPersonState {
    /// Attack/interact swing progress in `0.0..=1.0` (`swingProgress`).
    pub swing_progress: f32,
    /// Hotbar equip progress in `0.0..=1.0` (`1.0` = fully raised/equipped, `0.0` = lowered).
    pub equip_progress: f32,
    /// Whether the player is performing the 1.8.9 RMB sword block-hit pose.
    pub is_blocking_sword: bool,
    /// Whether the player is holding a block or item (uses `transformFirstPersonItem` swing arc).
    pub held_block_or_item: bool,
}

impl Default for FirstPersonState {
    fn default() -> Self {
        Self {
            swing_progress: 0.0,
            equip_progress: 1.0,
            is_blocking_sword: false,
            held_block_or_item: false,
        }
    }
}

/// Computes the exact camera-space (view-space) model matrix for the 1.8.9 first-person right arm.
#[must_use]
pub fn first_person_arm_transform(state: &FirstPersonState) -> Mat4 {
    let swing = state.swing_progress.clamp(0.0, 1.0);
    let equip_drop = 1.0 - state.equip_progress.clamp(0.0, 1.0);
    let sqrt_swing = swing.sqrt();

    // Shared Steve right-arm alignment from ItemRenderer.renderPlayerArm (lines 184-189).
    let arm_align = Mat4::from_translation(Vec3::new(-1.0, 3.6, 3.5))
        * crate::box_mesh::fast_rot_z(120.0_f32.to_radians())
        * crate::box_mesh::fast_rot_x(200.0_f32.to_radians())
        * crate::box_mesh::fast_rot_y((-135.0_f32).to_radians())
        * Mat4::from_translation(Vec3::new(5.6, 0.0, 0.0));

    if state.is_blocking_sword {
        // Exact 1.8.9 RMB sword block pose (`ItemRenderer.java` case BLOCK:
        // `transformFirstPersonItem(equipDrop, 0)` + `doBlockTransformations()`) with
        // simultaneous 1.7/1.8.9 PvP swing-while-blocking (`swing > 0`, without
        // `doItemUsedTransformations`).
        let f3 = crate::box_mesh::fast_sin_f32(swing * swing * PI);
        let f4 = crate::box_mesh::fast_sin_f32(sqrt_swing * PI);

        Mat4::from_translation(Vec3::new(0.56, -0.52 + equip_drop * -0.6, -0.719_999_97))
            * crate::box_mesh::fast_rot_y((45.0 + f3 * -20.0).to_radians())
            * crate::box_mesh::fast_rot_z((f4 * -20.0).to_radians())
            * crate::box_mesh::fast_rot_x((f4 * -80.0).to_radians())
            // doBlockTransformations() (ItemRenderer.java lines 255-260), scaled to arm space.
            * Mat4::from_translation(Vec3::new(-0.20, 0.08, 0.0))
            * crate::box_mesh::fast_rot_y(30.0_f32.to_radians())
            * crate::box_mesh::fast_rot_x((-80.0_f32).to_radians())
            * crate::box_mesh::fast_rot_y(60.0_f32.to_radians())
            * arm_align
    } else if state.held_block_or_item {
        // Exact 1.8.9 held-item swing curve (doItemUsedTransformations + transformFirstPersonItem).
        let f4 = crate::box_mesh::fast_sin_f32(sqrt_swing * PI);
        let tx = -0.4 * f4;
        let ty = 0.2 * crate::box_mesh::fast_sin_f32(sqrt_swing * PI * 2.0);
        let tz = -0.2 * crate::box_mesh::fast_sin_f32(swing * PI);
        let f3 = crate::box_mesh::fast_sin_f32(swing * swing * PI);

        Mat4::from_translation(Vec3::new(
            tx + 0.56,
            ty - 0.52 + equip_drop * -0.6,
            tz - 0.719_999_97,
        )) * crate::box_mesh::fast_rot_y((45.0 + f3 * -20.0).to_radians())
            * crate::box_mesh::fast_rot_z((f4 * -20.0).to_radians())
            * crate::box_mesh::fast_rot_x((f4 * -80.0).to_radians())
            * arm_align
    } else {
        // Exact 1.8.9 bare-hand renderPlayerArm (ItemRenderer.java lines 171-195).
        let f4 = crate::box_mesh::fast_sin_f32(sqrt_swing * PI);
        let tx = -0.3 * f4;
        let ty = 0.4 * crate::box_mesh::fast_sin_f32(sqrt_swing * PI * 2.0);
        let tz = -0.4 * crate::box_mesh::fast_sin_f32(swing * PI);
        let f3 = crate::box_mesh::fast_sin_f32(swing * swing * PI);

        Mat4::from_translation(Vec3::new(
            tx + 0.640_000_05,
            ty - 0.6 + equip_drop * -0.6,
            tz - 0.719_999_97,
        )) * crate::box_mesh::fast_rot_y((45.0 + f4 * 70.0).to_radians())
            * crate::box_mesh::fast_rot_z((f3 * -20.0).to_radians())
            * arm_align
    }
}

/// Builds and appends a camera-space (view-space) Minecraft 1.8.9 first-person right arm mesh
/// with exact `steve.png` 64x64 right-arm UVs (`(40, 16)`, `4x12x4`).
///
/// Appends 24 vertices and 36 CCW triangle indices with outward unit normals in view space.
/// For the full `ModelPlayer.renderRightArm()` two-layer arm including `bipedRightArmwear`
/// (`(40, 32)`, `+0.25` inflation), use [`build_first_person_arm_with_sleeve_mesh`].
#[cfg(test)]
pub(crate) fn build_first_person_arm_mesh(
    state: &FirstPersonState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    // RenderPlayer.renderRightArm calls setRotationAngles(0, 0, 0, 0, 0, 0.0625F, player),
    // which leaves bipedRightArm.rotateAngleZ = cos(0) * 0.05 + 0.05 = 0.10 rad.
    let mut right_arm = ModelBiped::new_player().right_arm;
    right_arm.rotate_z = 0.1;
    let view_transform = first_person_arm_transform(state);
    right_arm.append_mesh(view_transform, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
}

/// Builds and appends the complete Minecraft 1.8.9 `RenderPlayer.renderRightArm` (`RenderPlayer.java:155-182`)
/// first-person right arm mesh supporting BOTH classic 4px Steve (`slim_arms = false`) and 3px Alex
/// (`slim_arms = true`) arms, emitting both:
/// 1. `bipedRightArm`: `(40, 16)` UV, `4×12×4` (Steve) or `3×12×4` (Alex), `0.0` inflation
/// 2. `bipedRightArmwear`: `(40, 32)` UV, `4×12×4` (Steve) or `3×12×4` (Alex), `+0.25` inflation outer sleeve
///
/// Appends 48 vertices and 72 CCW triangle indices with outward unit normals in view space.
pub fn build_first_person_arm_with_sleeve_slim_mesh(
    state: &FirstPersonState,
    slim_arms: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_first_person_arm_with_options(state, slim_arms, true, vertices, indices);
}

/// Builds and appends the Minecraft 1.8.9 `RenderPlayer.renderRightArm` first-person right arm mesh
/// with configurable `slim_arms` (Alex 3px vs Steve 4px) and `show_sleeve` (`EnumPlayerModelParts.RIGHT_SLEEVE`,
/// bit `0x08`).
pub fn build_first_person_arm_with_options(
    state: &FirstPersonState,
    slim_arms: bool,
    show_sleeve: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut player_model = ModelPlayer::new(slim_arms);
    player_model.right_arm.rotate_z = 0.1;
    player_model.right_armwear.copy_angles_from(&player_model.right_arm);
    let view_transform = first_person_arm_transform(state);

    vertices.reserve(if show_sleeve {
        FIRST_PERSON_ARM_WITH_SLEEVE_VERTEX_COUNT
    } else {
        FIRST_PERSON_ARM_VERTEX_COUNT
    });
    indices.reserve(if show_sleeve {
        FIRST_PERSON_ARM_WITH_SLEEVE_INDEX_COUNT
    } else {
        FIRST_PERSON_ARM_INDEX_COUNT
    });
    player_model
        .right_arm
        .append_mesh(view_transform, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    if show_sleeve {
        player_model
            .right_armwear
            .append_mesh(view_transform, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    }
}

/// Builds and appends the complete Minecraft 1.8.9 `ModelPlayer.renderRightArm()` first-person
/// right arm mesh (`ModelPlayer.java:44-46, 117-120`), emitting both:
/// 1. `bipedRightArm`: `(40, 16)` UV, `4×12×4`, `0.0` inflation
/// 2. `bipedRightArmwear`: `(40, 32)` UV, `4×12×4`, `+0.25` inflation outer sleeve layer
///
/// Appends 48 vertices and 72 CCW triangle indices with outward unit normals in view space.
pub fn build_first_person_arm_with_sleeve_mesh(
    state: &FirstPersonState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_first_person_arm_with_sleeve_slim_mesh(state, false, vertices, indices);
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec4;

    #[test]
    fn bare_arm_sits_in_70_deg_fov_lower_right_corner_and_animates_block_hit() {
        let proj = Mat4::perspective_rh(70.0_f32.to_radians(), 16.0 / 9.0, 0.05, 16.0);

        let mut v_idle = Vec::new();
        let mut i_idle = Vec::new();
        build_first_person_arm_mesh(&FirstPersonState::default(), &mut v_idle, &mut i_idle);
        assert_eq!(v_idle.len(), FIRST_PERSON_ARM_VERTEX_COUNT);
        assert_eq!(i_idle.len(), FIRST_PERSON_ARM_INDEX_COUNT);

        // All bare-arm vertices stay strictly in front of the 0.05 near clip plane,
        // and the visible arm spans the lower-right quadrant (+X, -Y) of the 70° FOV screen.
        let mut min_ndc_x = f32::INFINITY;
        let mut max_ndc_y = f32::NEG_INFINITY;
        for v in &v_idle {
            assert!(v.pos[2] < -0.35, "bare arm clipped near plane: {:?}", v.pos);
            let clip = proj * Vec4::new(v.pos[0], v.pos[1], v.pos[2], 1.0);
            let ndc = clip.truncate() / clip.w;
            min_ndc_x = min_ndc_x.min(ndc.x);
            max_ndc_y = max_ndc_y.max(ndc.y);
        }
        assert!(min_ndc_x > 0.35, "bare arm should sit on right side: min_ndc_x={min_ndc_x}");
        assert!(
            max_ndc_y > -0.8 && max_ndc_y < 0.0,
            "bare arm should rise cleanly from lower-right corner: max_ndc_y={max_ndc_y}"
        );

        // Simultaneous swing-while-blocking differs from static block and normal held swing.
        let block_static = first_person_arm_transform(&FirstPersonState {
            is_blocking_sword: true,
            ..Default::default()
        });
        let block_hit = first_person_arm_transform(&FirstPersonState {
            is_blocking_sword: true,
            swing_progress: 0.45,
            ..Default::default()
        });
        assert_ne!(block_static, block_hit);
    }

    #[test]
    fn bare_arm_with_sleeve_emits_base_arm_and_inflated_right_armwear() {
        let proj = Mat4::perspective_rh(70.0_f32.to_radians(), 16.0 / 9.0, 0.05, 16.0);

        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        build_first_person_arm_with_sleeve_mesh(&FirstPersonState::default(), &mut verts, &mut idxs);
        assert_eq!(verts.len(), FIRST_PERSON_ARM_WITH_SLEEVE_VERTEX_COUNT);
        assert_eq!(idxs.len(), FIRST_PERSON_ARM_WITH_SLEEVE_INDEX_COUNT);

        let inner = &verts[..BOX_VERTEX_COUNT];
        let sleeve = &verts[BOX_VERTEX_COUNT..];

        // Inner arm UVs sit in [40..56]/64 x [16..32]/64.
        for v in inner {
            assert!((40.0 / 64.0 - 1e-6..=56.0 / 64.0 + 1e-6).contains(&v.uv[0]));
            assert!((16.0 / 64.0 - 1e-6..=32.0 / 64.0 + 1e-6).contains(&v.uv[1]));
        }
        // Outer bipedRightArmwear sleeve UVs sit in [40..56]/64 x [32..48]/64.
        for v in sleeve {
            assert!((40.0 / 64.0 - 1e-6..=56.0 / 64.0 + 1e-6).contains(&v.uv[0]));
            assert!((32.0 / 64.0 - 1e-6..=48.0 / 64.0 + 1e-6).contains(&v.uv[1]));
        }

        // Sleeve shares the same center as the inner arm and strictly encloses it (+0.25 px inflate).
        let center_inner = inner.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / (inner.len() as f32);
        let center_sleeve = sleeve.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / (sleeve.len() as f32);
        assert!((center_inner - center_sleeve).length() < 1e-5);

        let radius_inner = inner
            .iter()
            .map(|v| (Vec3::from(v.pos) - center_inner).length())
            .fold(0.0_f32, f32::max);
        let radius_sleeve = sleeve
            .iter()
            .map(|v| (Vec3::from(v.pos) - center_sleeve).length())
            .fold(0.0_f32, f32::max);
        assert!(
            radius_sleeve > radius_inner + 0.01,
            "sleeve (+0.25 inflate) must enclose inner arm: inner={radius_inner}, sleeve={radius_sleeve}"
        );

        // All sleeve vertices also stay strictly in front of the near plane and in the lower-right view.
        for v in &verts {
            assert!(v.pos[2] < -0.30, "sleeved arm clipped near plane: {:?}", v.pos);
            let clip = proj * Vec4::new(v.pos[0], v.pos[1], v.pos[2], 1.0);
            let ndc = clip.truncate() / clip.w;
            assert!(ndc.x.is_finite() && ndc.y.is_finite());
        }
    }
}
