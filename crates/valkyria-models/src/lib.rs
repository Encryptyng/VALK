//! Exact Minecraft 1.8.9 entity models, box UV unwrapping, and biped/player animations.

pub mod armor_layers;
pub mod biped;
pub mod box_mesh;
pub mod cosmetics;
pub mod extra_mobs;
pub mod first_person;
mod geometry;
pub mod held_item_3d;
pub mod item_entities;
pub mod layers;
pub mod map_and_banner;
pub mod mob_layers;
pub mod mobs;
pub mod tile_entities;
pub mod wave5_layers;
pub mod world_effects;

pub use biped::{
    DEFAULT_COLOR, HURT_FLASH_COLOR, LIVING_ENTITY_Y_OFFSET, ModelBiped, PLAYER_INDEX_COUNT,
    PLAYER_PART_COUNT, PLAYER_RENDER_SCALE, PLAYER_RIDING_Y_OFFSET, PLAYER_VERTEX_COUNT,
    PlayerAnimState, build_player_mesh, build_player_mesh_with_riding,
};
pub use box_mesh::{
    BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex, GPU_ENTITY_BOX_FLAG_FULLBRIGHT,
    GPU_ENTITY_BOX_FLAG_MIRROR, GPU_ENTITY_BOX_FLAG_NO_FOG, GPU_ENTITY_BOX_FLAG_UNSHADED,
    GpuEntityBoxInstance, MODEL_SCALE, ModelBoxPart, SKIN_TEX_HEIGHT, SKIN_TEX_WIDTH,
    pack_rgba8_unorm, upside_down_world_matrix,
};
pub use extra_mobs::{
    HORSE_ARMOR_INFLATE, HORSE_MARKINGS_INFLATE, HorseVisualFlags, build_bat_mesh_ex,
    build_horse_armor_mesh, build_horse_markings_mesh, build_horse_mesh_with_flags,
    build_ocelot_mesh_ex, build_rabbit_mesh_ex,
};
pub use first_person::{
    FIRST_PERSON_ARM_INDEX_COUNT, FIRST_PERSON_ARM_VERTEX_COUNT, FirstPersonState,
    build_first_person_arm_with_sleeve_mesh, build_first_person_arm_with_sleeve_slim_mesh,
    first_person_arm_transform,
};
pub use held_item_3d::{
    GpuExtrudedItemInstance, GpuExtrudedSpriteMeshData, GpuExtrudedSpriteVertex,
};
pub use item_entities::{
    DROPPED_BLOCK_CLUSTER_OFFSETS, GpuDroppedBlockInstance, GpuDroppedBlockUvSet,
};
pub use mob_layers::build_stuck_arrow_mesh;
pub use mobs::{
    MOB_ID_CAVE_SPIDER, MOB_ID_CHICKEN, MOB_ID_COW, MOB_ID_CREEPER, MOB_ID_ENDERMAN,
    MOB_ID_ENDERMITE, MOB_ID_GIANT, MOB_ID_MAGMA_CUBE, MOB_ID_MOOSHROOM, MOB_ID_PIG,
    MOB_ID_PIG_ZOMBIE, MOB_ID_SHEEP, MOB_ID_SKELETON, MOB_ID_SLIME, MOB_ID_SPIDER, MOB_ID_SQUID,
    MOB_ID_VILLAGER, MOB_ID_WOLF, MOB_ID_ZOMBIE, MOB_TEX_HEIGHT_32, MOB_TEX_HEIGHT_64,
    MOB_TEX_WIDTH, MobTextureKey, WITHER_SKELETON_SCALE, build_mob_mesh, build_slime_gel_mesh,
    build_slime_gel_mesh_with_variant, build_wolf_mesh_ex, mob_texture_key, object_extra_texture,
    object_texture_key,
};
pub use wave5_layers::{
    SIGN_CP437_TABLE, VANILLA_SIGN_ASCII_ADVANCES, build_sign_text_mesh,
    build_sign_text_mesh_with_widths, cp437_char_to_index, set_sign_ascii_glyph_advances,
    set_sign_obfuscation_tick, sign_obfuscation_tick,
};
pub use world_effects::{
    BEACON_AURA_ALPHA, BEACON_AURA_MAX, BEACON_AURA_MIN, BEACON_BEAM_TEXTURE, BEACON_CORE_RADIUS,
    BEACON_SEGMENT_AURA_INDEX_COUNT, BEACON_SEGMENT_AURA_VERTEX_COUNT,
    BEACON_SEGMENT_CORE_INDEX_COUNT, BEACON_SEGMENT_CORE_VERTEX_COUNT, BakedBlockQuad,
    BeaconBeamSegment, ENTITY_SHADOW_TEXTURE, ENTITY_SHADOW_Y_BIAS, PLAYER_CAPE_INDEX_COUNT,
    PLAYER_CAPE_TEX_HEIGHT, PLAYER_CAPE_TEX_WIDTH, PLAYER_CAPE_VERTEX_COUNT,
    build_beacon_beam_mesh_scaled, emit_entity_shadow_quads_full_cube,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extra_mobs::{
        horse_armor_texture_path, horse_base_texture_path, horse_markings_texture_path,
    };
    use crate::first_person::build_first_person_arm_mesh;
    use crate::mobs::build_wither_skeleton_mesh;
    use glam::Vec3;

    #[test]
    fn exact_vertex_and_index_counts_and_batch_appending() {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let anim = PlayerAnimState::default();

        build_player_mesh([0.0, 0.0, 0.0], &anim, &mut vertices, &mut indices);
        assert_eq!(vertices.len(), PLAYER_VERTEX_COUNT);
        assert_eq!(vertices.len(), 7 * 24);
        assert_eq!(indices.len(), PLAYER_INDEX_COUNT);
        assert_eq!(indices.len(), 7 * 36);

        // Every index must address a valid vertex.
        for &idx in &indices {
            assert!((idx as usize) < vertices.len());
        }

        // Calling a second time appends cleanly with properly offset indices.
        build_player_mesh([3.0, 64.0, -2.0], &anim, &mut vertices, &mut indices);
        assert_eq!(vertices.len(), 2 * PLAYER_VERTEX_COUNT);
        assert_eq!(indices.len(), 2 * PLAYER_INDEX_COUNT);
        let second_min_idx = *indices[PLAYER_INDEX_COUNT..].iter().min().unwrap();
        let second_max_idx = *indices[PLAYER_INDEX_COUNT..].iter().max().unwrap();
        assert_eq!(second_min_idx as usize, PLAYER_VERTEX_COUNT);
        assert_eq!(second_max_idx as usize, 2 * PLAYER_VERTEX_COUNT - 1);
    }

    #[test]
    fn finite_coordinates_unit_normals_and_valid_normalized_uvs() {
        let anim = PlayerAnimState {
            limb_swing: 12.5,
            limb_swing_amount: 0.85,
            age_in_ticks: 42.0,
            head_yaw_deg: 25.0,
            head_pitch_deg: -15.0,
            body_yaw_deg: 10.0,
            swing_progress: 0.4,
            is_sneaking: false,
            held_item_right: 3,
            aimed_bow: false,
            hurt_flash: false,
        };
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_player_mesh([10.5, 64.0, -22.25], &anim, &mut vertices, &mut indices);

        for v in &vertices {
            assert!(v.pos.iter().all(|c| c.is_finite()), "non-finite pos: {:?}", v.pos);
            assert!(v.uv.iter().all(|c| c.is_finite()), "non-finite uv: {:?}", v.uv);
            assert!(
                v.normal.iter().all(|c| c.is_finite()),
                "non-finite normal: {:?}",
                v.normal
            );
            assert!(v.color.iter().all(|c| c.is_finite()));

            assert!(
                (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                "UV out of [0, 1]: {:?}",
                v.uv
            );

            let n_len = Vec3::from(v.normal).length();
            assert!((n_len - 1.0).abs() < 1e-5, "normal not unit length: {n_len}");
            assert_eq!(v.color, DEFAULT_COLOR);
        }
    }

    #[test]
    fn standing_feet_at_world_y_and_head_top_in_expected_range() {
        let world_pos = [5.0, 64.0, -3.0];
        let anim = PlayerAnimState::default();

        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_player_mesh(world_pos, &anim, &mut vertices, &mut indices);

        let min_y = vertices.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        let max_y = vertices
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);

        // Feet sit at world_pos[1] + 0.0078125 * PLAYER_RENDER_SCALE (`RendererLivingEntity.java:111` `-1.5078125F`).
        let expected_feet_y = world_pos[1] + 0.0078125 * PLAYER_RENDER_SCALE;
        assert!(
            (min_y - expected_feet_y).abs() < 1e-4,
            "feet min_y={min_y} should be near {expected_feet_y}"
        );

        // Head is the first 24 vertices: height above feet is exact 2.0 * 0.9375 = +1.875.
        let head_max_y = vertices[..BOX_VERTEX_COUNT]
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        let head_height = head_max_y - min_y;
        assert!(
            (1.8..=1.9).contains(&head_height),
            "head top height {head_height} not in 1.8..=1.9"
        );
        assert!((head_height - 1.875).abs() < 1e-4);

        // Headwear adds +0.5 model pixels (~0.0293 blocks) above head top -> ~1.9043.
        let total_height = max_y - world_pos[1];
        assert!(
            (1.85..=1.95).contains(&total_height),
            "total height including headwear {total_height} out of expected range"
        );
    }

    #[test]
    fn head_front_face_uv_matches_1_8_9_skin_layout() {
        // Head is at (0, 0) with size 8x8x8 on a 64x64 sheet.
        // Front face (-Z in model space, quad index 4) must map to pixels [8..16, 8..16] -> [0.125..0.25].
        let head = ModelBiped::new_player().head;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        head.append_mesh(
            glam::Mat4::IDENTITY,
            MODEL_SCALE,
            DEFAULT_COLOR,
            &mut vertices,
            &mut indices,
        );

        let front_quad = &vertices[4 * 4..5 * 4];
        let u_min = front_quad.iter().map(|v| v.uv[0]).fold(f32::INFINITY, f32::min);
        let u_max = front_quad
            .iter()
            .map(|v| v.uv[0])
            .fold(f32::NEG_INFINITY, f32::max);
        let v_min = front_quad.iter().map(|v| v.uv[1]).fold(f32::INFINITY, f32::min);
        let v_max = front_quad
            .iter()
            .map(|v| v.uv[1])
            .fold(f32::NEG_INFINITY, f32::max);

        assert!((u_min - 8.0 / 64.0).abs() < 1e-6);
        assert!((u_max - 16.0 / 64.0).abs() < 1e-6);
        assert!((v_min - 8.0 / 64.0).abs() < 1e-6);
        assert!((v_max - 16.0 / 64.0).abs() < 1e-6);
    }

    #[test]
    fn sword_block_hit_pose_raises_and_angles_right_arm() {
        let idle = PlayerAnimState::default();
        let blocking = PlayerAnimState {
            held_item_right: 3,
            ..Default::default()
        };

        let mut model_idle = ModelBiped::new_player();
        model_idle.set_rotation_angles(&idle);

        let mut model_block = ModelBiped::new_player();
        model_block.set_rotation_angles(&blocking);

        // Blocking raises right arm forward (more negative X rotation) and angles inward (Y = -PI/6).
        assert!(model_block.right_arm.rotate_x < model_idle.right_arm.rotate_x - 0.8);
        assert!((model_block.right_arm.rotate_y - (-core::f32::consts::FRAC_PI_6)).abs() < 1e-5);

        // Verify world-space right arm vertices (part index 2: head, body, right_arm) shift forward (+Z) and up (+Y).
        let mut v_idle = Vec::new();
        let mut i_idle = Vec::new();
        build_player_mesh([0.0, 0.0, 0.0], &idle, &mut v_idle, &mut i_idle);

        let mut v_block = Vec::new();
        let mut i_block = Vec::new();
        build_player_mesh([0.0, 0.0, 0.0], &blocking, &mut v_block, &mut i_block);

        let arm_slice = 2 * BOX_VERTEX_COUNT..3 * BOX_VERTEX_COUNT;
        let idle_max_z = v_idle[arm_slice.clone()]
            .iter()
            .map(|v| v.pos[2])
            .fold(f32::NEG_INFINITY, f32::max);
        let block_max_z = v_block[arm_slice]
            .iter()
            .map(|v| v.pos[2])
            .fold(f32::NEG_INFINITY, f32::max);

        assert!(
            block_max_z > idle_max_z + 0.2,
            "sword blocking should extend right arm forward (+Z): idle={idle_max_z}, block={block_max_z}"
        );
    }

    #[test]
    fn sneaking_tilts_body_lowers_head_and_keeps_feet_grounded() {
        let standing = PlayerAnimState::default();
        let sneaking = PlayerAnimState {
            is_sneaking: true,
            ..Default::default()
        };

        let mut model_sneak = ModelBiped::new_player();
        model_sneak.set_rotation_angles(&sneaking);
        assert!((model_sneak.body.rotate_x - 0.5).abs() < 1e-6);
        assert!((model_sneak.right_leg.pivot[2] - 4.0).abs() < 1e-6);
        assert!((model_sneak.right_leg.pivot[1] - 9.0).abs() < 1e-6);
        assert!((model_sneak.head.pivot[1] - 1.0).abs() < 1e-6);
        assert!((model_sneak.headwear.pivot[1] - 1.0).abs() < 1e-6);

        let mut v_stand = Vec::new();
        let mut i_stand = Vec::new();
        build_player_mesh([0.0, 10.0, 0.0], &standing, &mut v_stand, &mut i_stand);

        let mut v_sneak = Vec::new();
        let mut i_sneak = Vec::new();
        build_player_mesh([0.0, 10.0, 0.0], &sneaking, &mut v_sneak, &mut i_sneak);

        let stand_head_y = v_stand[..BOX_VERTEX_COUNT]
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        let sneak_head_y = v_sneak[..BOX_VERTEX_COUNT]
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        let sneak_min_y = v_sneak
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::INFINITY, f32::min);

        // Head lowers noticeably when sneaking (~0.246 blocks lower).
        assert!(
            sneak_head_y < stand_head_y - 0.15,
            "sneaking should lower head: stand={stand_head_y}, sneak={sneak_head_y}"
        );
        // Feet remain right near ground level y = 10.0.
        assert!(
            (sneak_min_y - 10.0).abs() < 0.05,
            "sneaking feet should stay near ground: min_y={sneak_min_y}"
        );
    }

    #[test]
    fn hurt_flash_applies_red_tint_to_all_vertices() {
        let anim = PlayerAnimState {
            hurt_flash: true,
            ..Default::default()
        };
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        build_player_mesh([0.0, 0.0, 0.0], &anim, &mut vertices, &mut indices);

        assert_eq!(vertices.len(), PLAYER_VERTEX_COUNT);
        for v in &vertices {
            assert_eq!(v.color, HURT_FLASH_COLOR);
        }
    }

    #[test]
    fn attack_swing_and_bow_aim_modify_arms() {
        let swinging = PlayerAnimState {
            swing_progress: 0.5,
            ..Default::default()
        };
        let mut m_swing = ModelBiped::new_player();
        m_swing.set_rotation_angles(&swinging);
        assert!(m_swing.right_arm.rotate_x < -0.5);
        assert!(m_swing.body.rotate_y.abs() > 0.01);

        let bowing = PlayerAnimState {
            aimed_bow: true,
            head_yaw_deg: 20.0,
            head_pitch_deg: -10.0,
            ..Default::default()
        };
        let mut m_bow = ModelBiped::new_player();
        m_bow.set_rotation_angles(&bowing);
        assert!((m_bow.right_arm.rotate_x - (-core::f32::consts::FRAC_PI_2 + (-10.0_f32).to_radians())).abs() < 0.1);
        assert!((m_bow.left_arm.rotate_x - (-core::f32::consts::FRAC_PI_2 + (-10.0_f32).to_radians())).abs() < 0.1);
    }

    #[test]
    fn walk_cycle_opposes_legs_and_arms() {
        let walking = PlayerAnimState {
            limb_swing: 0.0,
            limb_swing_amount: 1.0,
            age_in_ticks: 0.0,
            ..Default::default()
        };
        let mut m = ModelBiped::new_player();
        m.set_rotation_angles(&walking);
        // At limb_swing = 0: cos(0) = 1, cos(PI) = -1.
        assert!((m.right_leg.rotate_x - 1.4).abs() < 1e-5);
        assert!((m.left_leg.rotate_x - (-1.4)).abs() < 1e-5);
        assert!((m.right_arm.rotate_x - (-1.0)).abs() < 1e-5);
        assert!((m.left_arm.rotate_x - 1.0).abs() < 1e-5);
    }

    #[test]
    fn world_space_normals_point_outward_and_body_yaw_faces_minecraft_cardinals() {
        assert_eq!(core::mem::size_of::<EntityVertex>(), 48);

        // Verify all 6 faces of the head box have outward normals and CCW winding in world space.
        let anim_south = PlayerAnimState::default(); // body_yaw = 0 -> South (+Z)
        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        build_player_mesh([0.0, 0.0, 0.0], &anim_south, &mut verts, &mut idxs);

        let head_verts = &verts[..BOX_VERTEX_COUNT];
        let head_center: Vec3 = head_verts
            .iter()
            .map(|v| Vec3::from(v.pos))
            .sum::<Vec3>()
            / (BOX_VERTEX_COUNT as f32);

        for face in 0..6 {
            let q = &head_verts[face * 4..(face + 1) * 4];
            let face_center = (Vec3::from(q[0].pos)
                + Vec3::from(q[1].pos)
                + Vec3::from(q[2].pos)
                + Vec3::from(q[3].pos))
                * 0.25;
            let n = Vec3::from(q[0].normal);
            assert!(
                n.dot(face_center - head_center) > 0.0,
                "face {face} normal points inward"
            );
        }

        // Front face (quad index 4) normal at body_yaw = 0 must point South (+Z).
        let front_south = Vec3::from(head_verts[4 * 4].normal);
        assert!((front_south - Vec3::Z).length() < 1e-5);

        // At body_yaw = 90 deg, Minecraft faces West (-X).
        let anim_west = PlayerAnimState {
            body_yaw_deg: 90.0,
            head_yaw_deg: 90.0,
            ..Default::default()
        };
        verts.clear();
        idxs.clear();
        build_player_mesh([0.0, 0.0, 0.0], &anim_west, &mut verts, &mut idxs);
        let front_west = Vec3::from(verts[4 * 4].normal);
        assert!((front_west - (-Vec3::X)).length() < 1e-5);

        // Mirrored box also keeps outward CCW normals.
        let mirrored = ModelBiped::new_player().right_arm.with_mirror(true);
        verts.clear();
        idxs.clear();
        mirrored.append_mesh(
            ModelBiped::world_transform([0.0, 0.0, 0.0], &anim_south),
            MODEL_SCALE,
            DEFAULT_COLOR,
            &mut verts,
            &mut idxs,
        );
        let center: Vec3 =
            verts.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / (verts.len() as f32);
        for face in 0..6 {
            let q = &verts[face * 4..(face + 1) * 4];
            let fc = (Vec3::from(q[0].pos)
                + Vec3::from(q[1].pos)
                + Vec3::from(q[2].pos)
                + Vec3::from(q[3].pos))
                * 0.25;
            assert!(Vec3::from(q[0].normal).dot(fc - center) > 0.0);
        }
    }

    fn assert_valid_mesh(label: &str, vertices: &[EntityVertex], indices: &[u32]) {
        assert!(!vertices.is_empty(), "{label}: empty vertex buffer");
        assert!(!indices.is_empty(), "{label}: empty index buffer");
        if label == "EnderDragon" {
            // Ender Dragon wing membranes are 0-thickness double-sided quads (`ModelDragon.java:68-75`).
            assert_eq!(vertices.len() % 4, 0);
            assert_eq!(indices.len() % 6, 0);
        } else {
            assert_eq!(
                vertices.len() % BOX_VERTEX_COUNT,
                0,
                "{label}: vertex count {} not a multiple of 24",
                vertices.len()
            );
            assert_eq!(
                indices.len() % BOX_INDEX_COUNT,
                0,
                "{label}: index count {} not a multiple of 36",
                indices.len()
            );
        }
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
                "{label}: vertex {i} non-finite pos {:?}",
                v.pos
            );
            assert!(
                v.uv.iter().all(|c| c.is_finite()),
                "{label}: vertex {i} non-finite uv {:?}",
                v.uv
            );
            assert!(
                v.normal.iter().all(|c| c.is_finite()),
                "{label}: vertex {i} non-finite normal {:?}",
                v.normal
            );
            assert!(
                v.color.iter().all(|c| c.is_finite()),
                "{label}: vertex {i} non-finite color {:?}",
                v.color
            );
            assert!(
                (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                "{label}: vertex {i} UV out of 0..=1: {:?}",
                v.uv
            );
            let n_len = Vec3::from(v.normal).length();
            assert!(
                (n_len - 1.0).abs() < 1e-4,
                "{label}: vertex {i} normal not unit length: {n_len}"
            );
        }
        if label != "EnderDragon" {
            // Check outward normals on every cuboid box.
            for box_verts in vertices.chunks_exact(BOX_VERTEX_COUNT) {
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
                        "{label}: face {face} normal points inward"
                    );
                }
            }
        }
    }

    fn mesh_height(vertices: &[EntityVertex]) -> f32 {
        let min_y = vertices.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        let max_y = vertices
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        max_y - min_y
    }

    #[test]
    fn mob_texture_key_all_has_32_unique_variants_exact_asset_keys_and_sheet_dimensions() {
        assert_eq!(MobTextureKey::ALL.len(), 32);
        let unique: std::collections::HashSet<MobTextureKey> =
            MobTextureKey::ALL.iter().copied().collect();
        assert_eq!(unique.len(), 32);

        let expected_asset_keys = [
            "steve",
            "pig",
            "cow",
            "sheep",
            "chicken",
            "creeper",
            "zombie",
            "skeleton",
            "spider",
            "enderman",
            "villager",
            "wolf",
            "slime",
            "squid",
            "horse",
            "iron_golem",
            "blaze",
            "ghast",
            "witch",
            "silverfish",
            "bat",
            "ocelot",
            "rabbit",
            "snowman",
            "wither",
            "guardian",
            "ender_dragon",
            "boat",
            "minecart",
            "arrow",
            "chest_normal",
            "sign",
        ];

        for (idx, (&key, &expected_asset)) in MobTextureKey::ALL
            .iter()
            .zip(expected_asset_keys.iter())
            .enumerate()
        {
            assert_eq!(key.index(), idx, "wrong index for {key:?}");
            assert_eq!(key.asset_key(), expected_asset, "wrong asset_key for {key:?}");
            let expected_dims = match key {
                MobTextureKey::Steve
                | MobTextureKey::Zombie
                | MobTextureKey::Villager
                | MobTextureKey::Bat
                | MobTextureKey::Snowman
                | MobTextureKey::Wither
                | MobTextureKey::Guardian
                | MobTextureKey::ChestNormal => (64.0, 64.0),
                MobTextureKey::Horse | MobTextureKey::IronGolem => (128.0, 128.0),
                MobTextureKey::Witch => (64.0, 128.0),
                MobTextureKey::EnderDragon => (256.0, 256.0),
                MobTextureKey::Arrow => (32.0, 32.0),
                _ => (64.0, 32.0),
            };
            assert_eq!(
                key.texture_dimensions(),
                expected_dims,
                "wrong tex dims for {key:?}"
            );
        }

        // Verify object_texture_key mappings for vanilla S0E world objects.
        assert_eq!(object_texture_key(extra_mobs::OBJ_ID_BOAT), MobTextureKey::Boat);
        assert_eq!(object_texture_key(extra_mobs::OBJ_ID_MINECART), MobTextureKey::Minecart);
        assert_eq!(object_texture_key(extra_mobs::OBJ_ID_ARROW), MobTextureKey::Arrow);
        assert_eq!(object_texture_key(extra_mobs::OBJ_ID_WITHER_SKULL), MobTextureKey::Wither);
        assert_eq!(object_texture_key(extra_mobs::OBJ_ID_ARMOR_STAND), MobTextureKey::ChestNormal);
        assert_eq!(
            object_extra_texture(extra_mobs::OBJ_ID_ARMOR_STAND),
            mobs::ExtraEntityTexture::ArmorStand
        );
        assert_eq!(object_texture_key(255), MobTextureKey::Steve);
    }

    #[test]
    fn all_vanilla_1_8_9_mobs_produce_valid_animated_meshes_with_zero_steve_fallbacks() {
        let cases: &[(u8, MobTextureKey, &str)] = &[
            (MOB_ID_CREEPER, MobTextureKey::Creeper, "Creeper"),
            (MOB_ID_SKELETON, MobTextureKey::Skeleton, "Skeleton"),
            (MOB_ID_SPIDER, MobTextureKey::Spider, "Spider"),
            (MOB_ID_GIANT, MobTextureKey::Zombie, "Giant"),
            (MOB_ID_ZOMBIE, MobTextureKey::Zombie, "Zombie"),
            (MOB_ID_SLIME, MobTextureKey::Slime, "Slime"),
            (extra_mobs::MOB_ID_GHAST, MobTextureKey::Ghast, "Ghast"),
            (MOB_ID_PIG_ZOMBIE, MobTextureKey::Zombie, "PigZombie"),
            (MOB_ID_ENDERMAN, MobTextureKey::Enderman, "Enderman"),
            (MOB_ID_CAVE_SPIDER, MobTextureKey::Spider, "CaveSpider"),
            (extra_mobs::MOB_ID_SILVERFISH, MobTextureKey::Silverfish, "Silverfish"),
            (extra_mobs::MOB_ID_BLAZE, MobTextureKey::Blaze, "Blaze"),
            (MOB_ID_MAGMA_CUBE, MobTextureKey::Slime, "MagmaCube"),
            (extra_mobs::MOB_ID_ENDER_DRAGON, MobTextureKey::EnderDragon, "EnderDragon"),
            (extra_mobs::MOB_ID_WITHER, MobTextureKey::Wither, "Wither"),
            (extra_mobs::MOB_ID_BAT, MobTextureKey::Bat, "Bat"),
            (extra_mobs::MOB_ID_WITCH, MobTextureKey::Witch, "Witch"),
            (MOB_ID_ENDERMITE, MobTextureKey::Silverfish, "Endermite"),
            (extra_mobs::MOB_ID_GUARDIAN, MobTextureKey::Guardian, "Guardian"),
            (MOB_ID_PIG, MobTextureKey::Pig, "Pig"),
            (MOB_ID_SHEEP, MobTextureKey::Sheep, "Sheep"),
            (MOB_ID_COW, MobTextureKey::Cow, "Cow"),
            (MOB_ID_CHICKEN, MobTextureKey::Chicken, "Chicken"),
            (MOB_ID_SQUID, MobTextureKey::Squid, "Squid"),
            (MOB_ID_WOLF, MobTextureKey::Wolf, "Wolf"),
            (MOB_ID_MOOSHROOM, MobTextureKey::Cow, "Mooshroom"),
            (extra_mobs::MOB_ID_SNOWMAN, MobTextureKey::Snowman, "Snowman"),
            (extra_mobs::MOB_ID_OCELOT, MobTextureKey::Ocelot, "Ocelot"),
            (extra_mobs::MOB_ID_IRON_GOLEM, MobTextureKey::IronGolem, "IronGolem"),
            (extra_mobs::MOB_ID_HORSE, MobTextureKey::Horse, "Horse"),
            (extra_mobs::MOB_ID_RABBIT, MobTextureKey::Rabbit, "Rabbit"),
            (MOB_ID_VILLAGER, MobTextureKey::Villager, "Villager"),
            (255, MobTextureKey::Steve, "UnknownFallbackSteve"),
        ];

        let anim = PlayerAnimState {
            limb_swing: 8.25,
            limb_swing_amount: 0.75,
            age_in_ticks: 31.5,
            head_yaw_deg: 35.0,
            head_pitch_deg: -12.0,
            body_yaw_deg: 20.0,
            swing_progress: 0.35,
            is_sneaking: false,
            held_item_right: 0,
            aimed_bow: false,
            hurt_flash: false,
        };

        for &(mob_id, expected_key, label) in cases {
            assert_eq!(mob_texture_key(mob_id), expected_key, "{label} key mismatch");
            if mob_id != 255 {
                assert_ne!(
                    expected_key,
                    MobTextureKey::Steve,
                    "real 1.8.9 mob {label} ({mob_id}) must not fall back to Steve"
                );
            }
            let mut verts = Vec::new();
            let mut idxs = Vec::new();
            let returned = build_mob_mesh(mob_id, [12.0, 64.0, -8.5], &anim, &mut verts, &mut idxs);
            assert_eq!(returned, expected_key, "{label} build_mob_mesh returned wrong key");
            assert_valid_mesh(label, &verts, &idxs);
        }

        // Verify Skeleton bow-aim pose visibly alters arm geometry relative to non-aiming pose.
        let mut skel_idle_v = Vec::new();
        let mut skel_idle_i = Vec::new();
        let mut skel_bow_v = Vec::new();
        let mut skel_bow_i = Vec::new();
        let skel_idle = PlayerAnimState {
            head_yaw_deg: 30.0,
            head_pitch_deg: -25.0,
            ..Default::default()
        };
        let skel_bow = PlayerAnimState {
            aimed_bow: true,
            ..skel_idle
        };
        build_mob_mesh(MOB_ID_SKELETON, [0.0; 3], &skel_idle, &mut skel_idle_v, &mut skel_idle_i);
        build_mob_mesh(MOB_ID_SKELETON, [0.0; 3], &skel_bow, &mut skel_bow_v, &mut skel_bow_i);
        let bow_delta: f32 = skel_idle_v
            .iter()
            .zip(&skel_bow_v)
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(bow_delta > 0.5, "Skeleton bow aim should rotate arms toward look direction: {bow_delta}");

        // Verify hurt flash propagates to mob meshes too.
        let hurt_anim = PlayerAnimState {
            hurt_flash: true,
            ..Default::default()
        };
        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        build_mob_mesh(MOB_ID_CREEPER, [0.0, 0.0, 0.0], &hurt_anim, &mut verts, &mut idxs);
        assert!(verts.iter().all(|v| v.color == HURT_FLASH_COLOR));
    }

    #[test]
    fn mob_bounding_heights_follow_vanilla_1_8_9_proportions() {
        let idle = PlayerAnimState::default();
        let height_of = |mob_id: u8| -> f32 {
            let mut v = Vec::new();
            let mut i = Vec::new();
            build_mob_mesh(mob_id, [0.0, 64.0, 0.0], &idle, &mut v, &mut i);
            mesh_height(&v)
        };

        let mut player_v = Vec::new();
        let mut player_i = Vec::new();
        build_player_mesh([0.0, 64.0, 0.0], &idle, &mut player_v, &mut player_i);
        let player_h = mesh_height(&player_v);

        let slime_h = height_of(MOB_ID_SLIME);
        let chicken_h = height_of(MOB_ID_CHICKEN);
        let pig_h = height_of(MOB_ID_PIG);
        let sheep_h = height_of(MOB_ID_SHEEP);
        let cow_h = height_of(MOB_ID_COW);
        let creeper_h = height_of(MOB_ID_CREEPER);
        let zombie_h = height_of(MOB_ID_ZOMBIE);
        let skeleton_h = height_of(MOB_ID_SKELETON);
        let spider_h = height_of(MOB_ID_SPIDER);
        let cave_spider_h = height_of(MOB_ID_CAVE_SPIDER);
        let enderman_h = height_of(MOB_ID_ENDERMAN);

        assert!(
            slime_h < chicken_h,
            "expected Slime ({slime_h}) < Chicken ({chicken_h})"
        );
        assert!(
            chicken_h < pig_h,
            "expected Chicken ({chicken_h}) < Pig ({pig_h})"
        );
        assert!(
            pig_h < sheep_h && sheep_h < cow_h,
            "expected Pig ({pig_h}) < Sheep ({sheep_h}) < Cow ({cow_h})"
        );
        assert!(
            pig_h < creeper_h,
            "expected Pig ({pig_h}) < Creeper ({creeper_h})"
        );
        assert!(
            creeper_h < player_h,
            "expected Creeper ({creeper_h}) < Player ({player_h})"
        );
        assert!(
            player_h < enderman_h,
            "expected Player ({player_h}) < Enderman ({enderman_h})"
        );
        assert!(
            zombie_h > 1.9 && skeleton_h > 1.9 && enderman_h > 2.7,
            "unexpected biped/enderman heights: zombie={zombie_h}, skeleton={skeleton_h}, enderman={enderman_h}"
        );
        assert!(
            cave_spider_h < spider_h,
            "expected CaveSpider ({cave_spider_h}) < Spider ({spider_h})"
        );
    }

    #[test]
    fn first_person_arm_valid_uvs_swing_curve_and_block_hit_pose() {
        let idle_state = FirstPersonState::default();
        let swing_state = FirstPersonState {
            swing_progress: 0.5,
            ..Default::default()
        };
        let block_state = FirstPersonState {
            is_blocking_sword: true,
            ..Default::default()
        };
        let held_state = FirstPersonState {
            swing_progress: 0.35,
            held_block_or_item: true,
            ..Default::default()
        };
        let unequipped_state = FirstPersonState {
            equip_progress: 0.0,
            ..Default::default()
        };

        let mut v_idle = Vec::new();
        let mut i_idle = Vec::new();
        build_first_person_arm_mesh(&idle_state, &mut v_idle, &mut i_idle);
        assert_eq!(v_idle.len(), FIRST_PERSON_ARM_VERTEX_COUNT);
        assert_eq!(i_idle.len(), FIRST_PERSON_ARM_INDEX_COUNT);
        assert_valid_mesh("FirstPersonIdle", &v_idle, &i_idle);

        // Verify exact steve.png right-arm UV bounds ([40..56]/64 x [16..32]/64).
        for v in &v_idle {
            assert!(
                (40.0 / 64.0 - 1e-6..=56.0 / 64.0 + 1e-6).contains(&v.uv[0]),
                "first-person arm U out of steve right-arm region: {}",
                v.uv[0]
            );
            assert!(
                (16.0 / 64.0 - 1e-6..=32.0 / 64.0 + 1e-6).contains(&v.uv[1]),
                "first-person arm V out of steve right-arm region: {}",
                v.uv[1]
            );
        }

        let centroid = |verts: &[EntityVertex]| -> Vec3 {
            verts.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / (verts.len() as f32)
        };

        let c_idle = centroid(&v_idle);
        // Resting bare hand sits in the bottom-right view frustum (+X, -Y, -Z).
        assert!(c_idle.x > 0.2 && c_idle.y < -0.2 && c_idle.z < -0.3, "idle center: {c_idle}");

        let mut v_swing = Vec::new();
        let mut i_swing = Vec::new();
        build_first_person_arm_mesh(&swing_state, &mut v_swing, &mut i_swing);
        assert_valid_mesh("FirstPersonSwing", &v_swing, &i_swing);
        let c_swing = centroid(&v_swing);
        assert!(
            (c_swing - c_idle).length() > 0.15,
            "LMB swing should visibly displace arm: idle={c_idle}, swing={c_swing}"
        );

        let mut v_block = Vec::new();
        let mut i_block = Vec::new();
        build_first_person_arm_mesh(&block_state, &mut v_block, &mut i_block);
        assert_valid_mesh("FirstPersonBlockHit", &v_block, &i_block);
        let c_block = centroid(&v_block);
        // RMB sword block-hit moves arm inward (smaller X) and raises it (higher Y).
        assert!(
            c_block.x < c_idle.x - 0.05 && c_block.y > c_idle.y + 0.05,
            "sword block-hit should shift arm inward and up: idle={c_idle}, block={c_block}"
        );

        let mut v_held = Vec::new();
        let mut i_held = Vec::new();
        build_first_person_arm_mesh(&held_state, &mut v_held, &mut i_held);
        assert_valid_mesh("FirstPersonHeldItem", &v_held, &i_held);

        let mut v_low = Vec::new();
        let mut i_low = Vec::new();
        build_first_person_arm_mesh(&unequipped_state, &mut v_low, &mut i_low);
        assert_valid_mesh("FirstPersonUnequipped", &v_low, &i_low);
        let c_low = centroid(&v_low);
        assert!(
            ((c_idle.y - c_low.y) - 0.6).abs() < 1e-4,
            "equip_progress=0.0 should lower arm by 0.6: idle.y={}, low.y={}",
            c_idle.y,
            c_low.y
        );
    }

    #[test]
    fn wave_1d_parity_helpers_produce_valid_geometry() {
        // 1. Built-in TileEntity item builders + hopper flat item + non-cube block items.
        assert!(held_item_3d::is_builtin_tile_entity_item(54));
        assert!(held_item_3d::is_builtin_tile_entity_item(146));
        assert!(held_item_3d::is_builtin_tile_entity_item(130));
        assert!(held_item_3d::is_builtin_tile_entity_item(397));
        assert!(held_item_3d::is_builtin_tile_entity_item(425));
        assert!(!held_item_3d::is_builtin_tile_entity_item(1));
        assert!(held_item_3d::is_flat_block_item(154)); // Hopper renders as 2D item in 1.8.9.

        let mut v = Vec::new();
        let mut i = Vec::new();
        held_item_3d::build_held_chest_mesh(glam::Mat4::IDENTITY, &mut v, &mut i);
        assert_valid_mesh("HeldChest", &v, &i);
        assert_eq!(v.len(), 3 * BOX_VERTEX_COUNT);

        v.clear();
        i.clear();
        held_item_3d::build_held_skull_mesh(glam::Mat4::IDENTITY, 3, &mut v, &mut i);
        assert_valid_mesh("HeldPlayerSkull", &v, &i);
        assert_eq!(v.len(), 2 * BOX_VERTEX_COUNT); // Head + humanoid overlay.

        v.clear();
        i.clear();
        held_item_3d::build_held_banner_mesh(glam::Mat4::IDENTITY, DEFAULT_COLOR, &mut v, &mut i);
        assert_valid_mesh("HeldBanner", &v, &i);
        assert_eq!(v.len(), 3 * BOX_VERTEX_COUNT);

        // Check individual faces because some block parts omit internal end faces.
        let uvs = held_item_3d::HeldBlockFaceUvs::default();
        for (item_id, expected_min_quads) in [
            (53i16, 12usize), // Oak Stairs
            (85, 24),         // Oak Fence
            (107, 40),        // Gate posts plus four rails without their hidden end faces
            (139, 12),        // Cobblestone Wall
            (77, 6),         // Stone Button
            (81, 6),         // Cactus
            (122, 48),        // Dragon Egg
            (138, 18),        // Beacon
            (118, 30),        // Cauldron
            (117, 24),        // Brewing Stand
            (92, 6),         // Cake
            (26, 30),         // Bed
        ] {
            v.clear();
            i.clear();
            held_item_3d::append_held_block_for_item_id(
                item_id,
                glam::Mat4::IDENTITY,
                &uvs,
                DEFAULT_COLOR,
                None,
                [1.0, 1.0, 1.0],
                &mut v,
                &mut i,
            );
            if item_id == 107 {
                // Four six-face posts and four four-face crossbars.
                assert_eq!(v.len(), 40 * 4);
                assert_eq!(i.len(), 40 * 6);
                assert_valid_mesh("GatePosts", &v[..4 * BOX_VERTEX_COUNT], &i[..4 * BOX_INDEX_COUNT]);
                for (quad, face) in v.chunks_exact(4).enumerate() {
                    let start = (quad * 4) as u32;
                    assert_eq!(&i[quad * 6..quad * 6 + 6], &[start, start+1, start+2, start, start+2, start+3]);
                    let a = Vec3::from(face[0].pos);
                    let n = (Vec3::from(face[1].pos) - a)
                        .cross(Vec3::from(face[2].pos) - a).normalize();
                    assert!(n.dot(Vec3::from(face[0].normal)) > 0.999);
                    for vertex in face {
                        assert!(vertex.pos.iter().all(|v| v.is_finite()));
                        assert!(vertex.uv.iter().all(|v| (0.0..=1.0).contains(v)));
                    }
                }
                continue;
            }
            assert!(
                v.len() >= expected_min_quads * 4,
                "item_id {item_id} produced only {} faces, expected >= {expected_min_quads}",
                v.len() / 4
            );
        }

        // 2. First-person Alex slim arm + sleeve.
        v.clear();
        i.clear();
        build_first_person_arm_with_sleeve_slim_mesh(
            &FirstPersonState::default(),
            true,
            &mut v,
            &mut i,
        );
        assert_valid_mesh("FirstPersonAlexSlimSleeve", &v, &i);
        assert_eq!(v.len(), 2 * BOX_VERTEX_COUNT);

        // 3. Wither skeleton 1.2x scale vs regular skeleton.
        let mut skel_v = Vec::new();
        let mut skel_i = Vec::new();
        let mut wither_v = Vec::new();
        let mut wither_i = Vec::new();
        build_mob_mesh(
            MOB_ID_SKELETON,
            [0.0, 0.0, 0.0],
            &PlayerAnimState::default(),
            &mut skel_v,
            &mut skel_i,
        );
        build_wither_skeleton_mesh(
            [0.0, 0.0, 0.0],
            &PlayerAnimState::default(),
            &mut wither_v,
            &mut wither_i,
        );
        assert_valid_mesh("WitherSkeleton", &wither_v, &wither_i);
        let ratio = mesh_height(&wither_v) / mesh_height(&skel_v);
        assert!(
            (ratio - WITHER_SKELETON_SCALE).abs() < 1e-3,
            "wither skeleton height ratio {ratio} != {WITHER_SKELETON_SCALE}"
        );

        // 4. Banner mask compositor respects 17-layer cap (`LayeredColorMaskTexture.java:29-73`).
        let base = vec![255u8; wave5_layers::BANNER_RGBA_BYTE_LEN];
        let mask = vec![255u8; wave5_layers::BANNER_RGBA_BYTE_LEN];
        // Dye 1 = Red (`#993333`), Dye 2 = Green (`#667F33`).
        let many_layers: Vec<(&[u8], u8)> = (0..25)
            .map(|k| (mask.as_slice(), if k == 16 { 1u8 } else { 2u8 }))
            .collect();
        let out = wave5_layers::compose_banner_from_masks(&base, &many_layers);
        assert_eq!(out.len(), base.len());
        // Layer index 16 is the 17th layer (red: r > g); layers 17..25 (green: g > r) must be ignored.
        assert!(out[0] > out[1] + 50, "17-layer cap failed: {:?}", &out[..4]);

        // 5. Armor death-tip matches living-entity direction + Zombie Villager armor helmet + leather overlay ex.
        let mut alive_v = Vec::new();
        let mut alive_i = Vec::new();
        let mut dead_v = Vec::new();
        let mut dead_i = Vec::new();
        let piece = armor_layers::ArmorPieceSpec::new(
            armor_layers::ArmorTier::Diamond,
            armor_layers::ArmorLayerSlot::Helmet,
        );
        armor_layers::build_armor_layer_mesh_for_wearer_ex(
            [0.0, 0.0, 0.0],
            &PlayerAnimState::default(),
            &piece,
            armor_layers::ArmorWearerKind::ZombieVillager,
            false,
            0.0,
            &mut alive_v,
            &mut alive_i,
        );
        armor_layers::build_armor_layer_mesh_for_wearer_ex(
            [0.0, 0.0, 0.0],
            &PlayerAnimState::default(),
            &piece,
            armor_layers::ArmorWearerKind::ZombieVillager,
            false,
            20.0,
            &mut dead_v,
            &mut dead_i,
        );
        assert_valid_mesh("ArmorZombieVillagerAlive", &alive_v, &alive_i);
        assert_valid_mesh("ArmorZombieVillagerDead", &dead_v, &dead_i);
        let dead_max_y = dead_v.iter().map(|p| p.pos[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!(
            dead_max_y < 1.0,
            "tipped armor at death_time=20 should lie near ground, got max_y={dead_max_y}"
        );
        let mut ov_v = Vec::new();
        let mut ov_i = Vec::new();
        armor_layers::build_leather_overlay_mesh_for_wearer_ex(
            [0.0, 0.0, 0.0],
            &PlayerAnimState::default(),
            armor_layers::ArmorLayerSlot::Chestplate,
            false,
            armor_layers::ArmorWearerKind::Player,
            true,
            5.0,
            &mut ov_v,
            &mut ov_i,
        );
        assert_valid_mesh("LeatherOverlayEx", &ov_v, &ov_i);
    }

    #[test]
    fn horse_layers_saddle_donkey_chests_and_biped_riding_pose() {
        let anim = PlayerAnimState {
            limb_swing: 5.0,
            limb_swing_amount: 0.6,
            age_in_ticks: 20.0,
            head_yaw_deg: 15.0,
            head_pitch_deg: -10.0,
            ..Default::default()
        };

        // 1. Plain horse vs saddled+ridden horse vs chested donkey
        let plain = HorseVisualFlags::default();
        let saddled_ridden = HorseVisualFlags {
            saddled: true,
            is_ridden: true,
            rearing: 0.5,
            mouth_open: 0.7,
            ..Default::default()
        };
        let chested_donkey = HorseVisualFlags {
            saddled: true,
            chested: true,
            is_donkey_or_mule: true,
            horse_type: 1,
            eating: 0.4,
            ..Default::default()
        };

        let mut base_v = Vec::new();
        let mut base_i = Vec::new();
        build_horse_mesh_with_flags([0.0, 64.0, 0.0], &anim, &plain, &mut base_v, &mut base_i);
        assert_valid_mesh("HorseBase", &base_v, &base_i);
        assert_eq!(base_v.len(), 23 * BOX_VERTEX_COUNT);

        let mut mark_v = Vec::new();
        let mut mark_i = Vec::new();
        build_horse_markings_mesh([0.0, 64.0, 0.0], &anim, &plain, &mut mark_v, &mut mark_i);
        assert_valid_mesh("HorseMarkings", &mark_v, &mark_i);
        assert_eq!(mark_v.len(), base_v.len());

        let mut armor_v = Vec::new();
        let mut armor_i = Vec::new();
        build_horse_armor_mesh([0.0, 64.0, 0.0], &anim, &plain, &mut armor_v, &mut armor_i);
        assert_valid_mesh("HorseArmor", &armor_v, &armor_i);
        assert_eq!(armor_v.len(), base_v.len());

        // Armor overlay extends strictly outside markings, which extends outside base coat.
        let base_h = mesh_height(&base_v);
        let mark_h = mesh_height(&mark_v);
        let armor_h = mesh_height(&armor_v);
        assert!(mark_h > base_h + 0.005, "markings height {mark_h} <= base {base_h}");
        assert!(armor_h > mark_h + 0.005, "armor height {armor_h} <= markings {mark_h}");

        // Saddled + ridden adds 10 saddle/bridle + 2 reins = 12 extra boxes (35 total).
        let mut sr_v = Vec::new();
        let mut sr_i = Vec::new();
        build_horse_mesh_with_flags([0.0, 64.0, 0.0], &anim, &saddled_ridden, &mut sr_v, &mut sr_i);
        assert_valid_mesh("HorseSaddledRidden", &sr_v, &sr_i);
        assert_eq!(sr_v.len(), 35 * BOX_VERTEX_COUNT);

        // Saddled + chested donkey (not ridden) adds 10 saddle/bridle + 2 chests = 12 extra boxes (35 total).
        let mut cd_v = Vec::new();
        let mut cd_i = Vec::new();
        build_horse_mesh_with_flags([0.0, 64.0, 0.0], &anim, &chested_donkey, &mut cd_v, &mut cd_i);
        assert_valid_mesh("DonkeyChested", &cd_v, &cd_i);
        assert_eq!(cd_v.len(), 35 * BOX_VERTEX_COUNT);

        // Texture helpers match exact vanilla paths.
        assert_eq!(horse_base_texture_path(0, 3), "textures/entity/horse/horse_brown.png");
        assert_eq!(horse_base_texture_path(1, 0), "textures/entity/horse/donkey.png");
        assert_eq!(horse_base_texture_path(2, 0), "textures/entity/horse/mule.png");
        assert_eq!(horse_base_texture_path(3, 0), "textures/entity/horse/horse_zombie.png");
        assert_eq!(horse_base_texture_path(4, 0), "textures/entity/horse/horse_skeleton.png");
        assert_eq!(horse_markings_texture_path(0), None);
        assert_eq!(
            horse_markings_texture_path(3),
            Some("textures/entity/horse/horse_markings_whitedots.png")
        );
        assert_eq!(horse_armor_texture_path(0), None);
        assert_eq!(
            horse_armor_texture_path(3),
            Some("textures/entity/horse/armor/horse_armor_diamond.png")
        );

        // 2. ModelBiped riding pose + PLAYER_RIDING_Y_OFFSET
        let mut biped = ModelBiped::new_player();
        biped.set_rotation_angles_with_riding(&PlayerAnimState::default(), true);
        assert!((biped.right_leg.rotate_x - (-core::f32::consts::PI * 2.0 / 5.0)).abs() < 1e-5);
        assert!((biped.left_leg.rotate_x - (-core::f32::consts::PI * 2.0 / 5.0)).abs() < 1e-5);
        assert!((biped.right_leg.rotate_y - (core::f32::consts::PI / 10.0)).abs() < 1e-5);
        assert!((biped.left_leg.rotate_y - (-core::f32::consts::PI / 10.0)).abs() < 1e-5);
        assert!((PLAYER_RIDING_Y_OFFSET - (-0.35)).abs() < 1e-6);

        let mut rv = Vec::new();
        let mut ri = Vec::new();
        build_player_mesh_with_riding([0.0, 64.0, 0.0], &PlayerAnimState::default(), true, &mut rv, &mut ri);
        assert_valid_mesh("BipedRiding", &rv, &ri);
    }

    /// Simulates `entity_box.wgsl` `vs_main` on CPU and asserts `< 1e-4` 1:1 parity in position,
    /// UV, and outward normal against `ModelBoxPart::append_mesh` for Player, Mirrored Armor
    /// (including shared-limb Alex slim-arm armor!), Dinnerbone upside-down flip, and ArmorStand!
    #[test]
    fn gpu_entity_box_instance_matches_cpu_box_mesh_1_to_1() {
        assert_eq!(core::mem::size_of::<GpuEntityBoxInstance>(), 64);

        const CUBE_CORNERS: [[f32; 3]; 8] = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        const FACE_QUADS: [[usize; 4]; 6] = [
            [5, 1, 2, 6],
            [0, 4, 7, 3],
            [5, 4, 0, 1],
            [2, 3, 7, 6],
            [1, 0, 3, 2],
            [4, 5, 6, 7],
        ];
        const QUAD_TRI_ORDER: [usize; 6] = [0, 1, 2, 0, 2, 3];

        let eval_wgsl_tri = |b: &GpuEntityBoxInstance, vid: usize| -> ([f32; 3], [f32; 2], [f32; 3]) {
            let face = vid / 6;
            let tri_i = vid % 6;
            let flags = (b.meta_packed >> 8) & 0xF;
            let mirrored = (flags & 1) != 0;
            let mut q_slot = QUAD_TRI_ORDER[tri_i];
            if mirrored {
                q_slot = 3 - q_slot;
            }
            let q = FACE_QUADS[face];
            let c0 = Vec3::from(CUBE_CORNERS[q[0]]);
            let c1 = Vec3::from(CUBE_CORNERS[q[1]]);
            let c2 = Vec3::from(CUBE_CORNERS[q[2]]);
            let lp = CUBE_CORNERS[q[q_slot]];
            let dot4 = |r: [f32; 4], p: [f32; 3]| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3];
            let dot3 = |r: [f32; 4], v: Vec3| r[0] * v.x + r[1] * v.y + r[2] * v.z;
            let world_pos = [dot4(b.row0, lp), dot4(b.row1, lp), dot4(b.row2, lp)];
            let e1 = c1 - c0;
            let e2 = c2 - c0;
            let e1_w = Vec3::new(dot3(b.row0, e1), dot3(b.row1, e1), dot3(b.row2, e1));
            let e2_w = Vec3::new(dot3(b.row0, e2), dot3(b.row1, e2), dot3(b.row2, e2));
            let raw_n = e1_w.cross(e2_w) * if mirrored { -1.0 } else { 1.0 };
            let normal = raw_n.normalize_or_zero().to_array();

            let u = (b.uv_pos_size & 0xFF) as f32;
            let tv = ((b.uv_pos_size >> 8) & 0xFF) as f32;
            let dx = ((b.uv_pos_size >> 16) & 0xFF) as f32;
            let dy = ((b.uv_pos_size >> 24) & 0xFF) as f32;
            let dz = (b.meta_packed & 0xFF) as f32;
            let (u1, v1, u2, v2) = match face {
                0 => (u + dz + dx, tv + dz, u + dz + dx + dz, tv + dz + dy),
                1 => (u, tv + dz, u + dz, tv + dz + dy),
                2 => (u + dz, tv, u + dz + dx, tv + dz),
                3 => (u + dz + dx, tv + dz, u + dz + dx + dx, tv),
                4 => (u + dz, tv + dz, u + dz + dx, tv + dz + dy),
                _ => (u + dz + dx + dz, tv + dz, u + dz + dx + dz + dx, tv + dz + dy),
            };
            let uv_u = if q_slot == 0 || q_slot == 3 { u2 } else { u1 } * 0.015625;
            let uv_v = if q_slot == 2 || q_slot == 3 { v2 } else { v1 } * 0.015625;
            (world_pos, [uv_u, uv_v], normal)
        };

        let assert_boxes_match = |label: &str,
                                  boxes: &[GpuEntityBoxInstance],
                                  verts: &[EntityVertex],
                                  indices: &[u32],
                                  v_uv_scale: f32| {
            assert_eq!(boxes.len() * 36, indices.len(), "{label}: index count mismatch");
            for (bi, b) in boxes.iter().enumerate() {
                for vid in 0..36 {
                    let (gp, guv, gn) = eval_wgsl_tri(b, vid);
                    let cv = verts[indices[bi * 36 + vid] as usize];
                    let dp = (Vec3::from(gp) - Vec3::from(cv.pos)).length();
                    let dn = (Vec3::from(gn) - Vec3::from(cv.normal)).length();
                    let du = (guv[0] - cv.uv[0]).abs();
                    let dv = (guv[1] - cv.uv[1] * v_uv_scale).abs();
                    assert!(
                        dp < 1e-4 && dn < 1e-4 && du < 1e-5 && dv < 1e-5,
                        "{label} box={bi} vid={vid}: dp={dp} dn={dn} du={du} dv={dv} gp={gp:?} cp={:?} gn={gn:?} cn={:?}",
                        cv.pos,
                        cv.normal
                    );
                }
            }
        };

        // 1. Full posed Player (with Alex slim arms, sneak, swing, and Dinnerbone upside-down!)
        let anim_base = PlayerAnimState {
            limb_swing: 5.2,
            limb_swing_amount: 0.7,
            age_in_ticks: 42.5,
            head_yaw_deg: 60.0,
            head_pitch_deg: -18.0,
            body_yaw_deg: 37.0,
            swing_progress: 0.35,
            is_sneaking: true,
            held_item_right: 3,
            aimed_bow: false,
            hurt_flash: false,
        };
        let mut p_anim = crate::mobs::player::PlayerAnimState::from(anim_base);
        p_anim.slim_arms = true;
        let pos = [12.5, 64.0, -9.25];
        let mut pv = Vec::new();
        let mut pi = Vec::new();
        crate::mobs::player::build_player_mesh(pos, &p_anim, &mut pv, &mut pi);
        let mut pboxes = Vec::new();
        let limbs_normal = crate::mobs::player::append_player_box_instances(
            pos,
            &p_anim,
            None,
            DEFAULT_COLOR,
            [0.0; 4],
            10,
            15,
            32,
            &mut pboxes,
        );
        assert_boxes_match("PlayerNormal", &pboxes, &pv, &pi, 1.0);

        // Shared-limb Alex slim-arm Chestplate parity (`-0.5 * MODEL_SCALE * base.y_axis` pivot shift!)
        let spec = crate::armor_layers::ArmorPieceSpec::new(
            crate::armor_layers::ArmorTier::Diamond,
            crate::armor_layers::ArmorLayerSlot::Chestplate,
        );
        let mut av = Vec::new();
        let mut ai = Vec::new();
        crate::armor_layers::build_armor_layer_mesh_for_wearer_ex(
            pos,
            &anim_base,
            &spec,
            crate::armor_layers::ArmorWearerKind::Player,
            false,
            0.0,
            &mut av,
            &mut ai,
        );
        let mut aboxes = Vec::new();
        crate::armor_layers::append_player_armor_box_instances_from_limbs(
            &limbs_normal,
            &spec,
            [0.0; 4],
            12,
            15,
            14,
            None,
            64,
            &mut aboxes,
        );
        assert_boxes_match("ArmorChestplateSharedLimbsAlex", &aboxes, &av, &ai, 0.5);

        // Dinnerbone upside-down matrix parity
        let ud_mat = upside_down_world_matrix(pos, 1.8, anim_base.body_yaw_deg);
        for v in &mut pv {
            v.pos = ud_mat.transform_point3(Vec3::from(v.pos)).to_array();
            v.normal = ud_mat.transform_vector3(Vec3::from(v.normal)).to_array();
        }
        pboxes.clear();
        let _ = crate::mobs::player::append_player_box_instances(
            pos,
            &p_anim,
            Some(1.8),
            DEFAULT_COLOR,
            [0.0; 4],
            10,
            15,
            32,
            &mut pboxes,
        );
        assert_boxes_match("PlayerDinnerbone", &pboxes, &pv, &pi, 1.0);

        // 2. Standalone Mirrored Armor Chestplate
        aboxes.clear();
        crate::armor_layers::append_armor_layer_box_instances(
            pos,
            &anim_base,
            &spec,
            crate::armor_layers::ArmorWearerKind::Player,
            false,
            0.0,
            None,
            [0.0; 4],
            12,
            15,
            14,
            None,
            64,
            &mut aboxes,
        );
        assert_boxes_match("ArmorChestplateMirrored", &aboxes, &av, &ai, 0.5);

        // 3. Posed Small ArmorStand (with mirrored left_arm + left_leg + 3-axis Euler pose)
        let pose = crate::map_and_banner::ArmorStandPose {
            head: [10.0, -25.0, 5.0],
            body: [4.0, 12.0, -3.0],
            left_arm: [-30.0, 15.0, -20.0],
            right_arm: [-45.0, -10.0, 25.0],
            left_leg: [8.0, 0.0, -6.0],
            right_leg: [-8.0, 0.0, 6.0],
            is_small: true,
            has_arms: true,
            no_base_plate: false,
            is_marker: false,
            yaw_deg: 135.0,
        };
        let mut sv = Vec::new();
        let mut si = Vec::new();
        crate::map_and_banner::build_armor_stand_mesh(pos, &pose, &mut sv, &mut si);
        let mut sboxes = Vec::new();
        crate::map_and_banner::append_armor_stand_box_instances(
            pos,
            &pose,
            [0.0; 4],
            8,
            14,
            3,
            &mut sboxes,
        );
        assert_boxes_match("ArmorStandSmallMirrored", &sboxes, &sv, &si, 1.0);
    }
}
