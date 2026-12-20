use super::*;
use super::entity_layers::{
    build_custom_head_mesh, build_snowman_head_mesh, build_witch_held_item_mesh,
    build_wither_aura_mesh, build_zombie_villager_mesh,
};
use super::sign_text::{
    SIGN_SOLID_BAR_UV, clear_sign_ascii_glyph_advances, sign_ascii_glyph_advance,
};
use crate::biped::{HURT_FLASH_COLOR, PLAYER_RENDER_SCALE, PlayerAnimState};
use crate::box_mesh::{BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex};
use crate::held_item_3d::HeldBlockFaceUvs;
use glam::Vec3;
use crate::extra_mobs::build_wither_mesh;
use crate::tile_entities::build_sign_mesh;

fn assert_valid_mesh(label: &str, vertices: &[EntityVertex], indices: &[u32], check_uv_01: bool) {
    assert!(!vertices.is_empty(), "{label}: empty vertex buffer");
    assert!(!indices.is_empty(), "{label}: empty index buffer");
    assert_eq!(indices.len() % 3, 0, "{label}: indices not multiple of 3");
    for &idx in indices {
        assert!(
            (idx as usize) < vertices.len(),
            "{label}: out-of-bounds index {idx} >= {}",
            vertices.len()
        );
    }
    for (i, v) in vertices.iter().enumerate() {
        assert!(v.pos.iter().all(|c| c.is_finite()), "{label}: non-finite pos at {i}");
        assert!(v.uv.iter().all(|c| c.is_finite()), "{label}: non-finite uv at {i}");
        assert!(v.normal.iter().all(|c| c.is_finite()), "{label}: non-finite normal at {i}");
        assert!(v.color.iter().all(|c| c.is_finite()), "{label}: non-finite color at {i}");
        if check_uv_01 {
            assert!(
                (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                "{label}: vertex {i} UV out of [0, 1]: {:?}",
                v.uv
            );
        }
        let n_len = Vec3::from(v.normal).length();
        assert!(
            (n_len - 1.0).abs() < 1e-4,
            "{label}: vertex {i} normal not unit length: {n_len}"
        );
    }
}

fn assert_outward_cuboid_normals(label: &str, vertices: &[EntityVertex]) {
    assert_eq!(vertices.len() % BOX_VERTEX_COUNT, 0);
    for (box_i, box_verts) in vertices.chunks_exact(BOX_VERTEX_COUNT).enumerate() {
        let center: Vec3 =
            box_verts.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / (BOX_VERTEX_COUNT as f32);
        for face in 0..6 {
            let q = &box_verts[face * 4..(face + 1) * 4];
            let fc = (Vec3::from(q[0].pos)
                + Vec3::from(q[1].pos)
                + Vec3::from(q[2].pos)
                + Vec3::from(q[3].pos))
                * 0.25;
            assert!(
                Vec3::from(q[0].normal).dot(fc - center) > 0.0,
                "{label}: box {box_i} face {face} normal points inward"
            );
        }
    }
}

fn mesh_bounds(vertices: &[EntityVertex]) -> (Vec3, Vec3) {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for v in vertices {
        let p = Vec3::from(v.pos);
        min = min.min(p);
        max = max.max(p);
    }
    (min, max)
}

#[test]
fn leash_knot_dimensions_uvs_and_outward_normals() {
    let pos = [4.5, 65.5, -2.5];
    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    build_leash_knot_mesh(pos, &mut verts, &mut idxs);

    assert_eq!(verts.len(), LEASH_KNOT_VERTEX_COUNT);
    assert_eq!(idxs.len(), LEASH_KNOT_INDEX_COUNT);
    assert_valid_mesh("LeashKnot", &verts, &idxs, true);
    assert_outward_cuboid_normals("LeashKnot", &verts);

    let (min, max) = mesh_bounds(&verts);
    let size = max - min;
    // 6x8x6 model pixels = 0.375 x 0.5 x 0.375 blocks.
    assert!((size.x - 6.0 / 16.0).abs() < 1e-5);
    assert!((size.y - 8.0 / 16.0).abs() < 1e-5);
    assert!((size.z - 6.0 / 16.0).abs() < 1e-5);
    // Box [-3, -6, -3]..[3, 2, 3] flipped by S(-1, -1, 1) -> Y in [-2/16..+6/16] relative to pos.
    assert!((min.y - (pos[1] - 2.0 / 16.0)).abs() < 1e-5);
    assert!((max.y - (pos[1] + 6.0 / 16.0)).abs() < 1e-5);
}

#[test]
fn leash_rope_24_segments_alternating_colors_sag_and_degenerate_guard() {
    // Coincident endpoints emit nothing.
    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    build_leash_rope_mesh([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], &mut verts, &mut idxs);
    assert!(verts.is_empty() && idxs.is_empty());

    let start = [0.0, 64.0, 0.0];
    let end = [6.0, 65.0, 2.0];
    build_leash_rope_mesh(start, end, &mut verts, &mut idxs);
    assert_eq!(verts.len(), LEASH_ROPE_VERTEX_COUNT);
    assert_eq!(idxs.len(), LEASH_ROPE_INDEX_COUNT);
    assert_valid_mesh("LeashRope", &verts, &idxs, true);

    // Verify alternating dark / light brown segments across all 24 segments.
    let verts_per_seg = LEASH_ROPE_VERTEX_COUNT / LEASH_ROPE_SEGMENTS;
    for seg in 0..LEASH_ROPE_SEGMENTS {
        let expected = if seg % 2 == 0 {
            LEASH_COLOR_DARK
        } else {
            LEASH_COLOR_LIGHT
        };
        for v in &verts[seg * verts_per_seg..(seg + 1) * verts_per_seg] {
            assert_eq!(v.color, expected, "segment {seg} color mismatch");
        }
    }

    // Verify parabolic sag curve at midpoint segment (i=12..13) anchored strictly at start/end:
    let mid_seg = LEASH_ROPE_SEGMENTS / 2;
    let mid_y_avg: f32 = verts[mid_seg * verts_per_seg..(mid_seg + 1) * verts_per_seg]
        .iter()
        .map(|v| v.pos[1])
        .sum::<f32>()
        / (verts_per_seg as f32);
    let y_expected_0 = 64.0 + 1.0 * (0.5 * 0.5 + 0.5) * 0.5 - 0.12 * 4.0 * 0.5 * 0.5;
    let t13 = 13.0_f32 / 24.0;
    let y_expected_1 =
        64.0 + 1.0 * (t13 * t13 + t13) * 0.5 - 0.12 * 4.0 * t13 * (1.0 - t13);
    let y_expected = 0.5 * (y_expected_0 + y_expected_1);
    assert!(
        (mid_y_avg - y_expected).abs() < 1e-4,
        "expected anchored sag curve y={y_expected}, got {mid_y_avg}"
    );

    // Vertical rope must also remain valid with unit normals (no degenerate cross product).
    verts.clear();
    idxs.clear();
    build_leash_rope_mesh([0.0, 10.0, 0.0], [0.0, 14.0, 0.0], &mut verts, &mut idxs);
    assert_valid_mesh("LeashRopeVertical", &verts, &idxs, true);
}

#[test]
fn zombie_villager_tall_head_nose_outstretched_arms_and_hurt_flash() {
    let anim = PlayerAnimState {
        limb_swing: 5.0,
        limb_swing_amount: 0.6,
        age_in_ticks: 18.0,
        head_yaw_deg: 20.0,
        head_pitch_deg: -10.0,
        ..Default::default()
    };
    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    build_zombie_villager_mesh([0.0, 64.0, 0.0], &anim, &mut verts, &mut idxs);

    assert_eq!(verts.len(), ZOMBIE_VILLAGER_VERTEX_COUNT);
    assert_eq!(idxs.len(), ZOMBIE_VILLAGER_INDEX_COUNT);
    assert_valid_mesh("ZombieVillager", &verts, &idxs, true);
    assert_outward_cuboid_normals("ZombieVillager", &verts);

    // Idle standing height: legs to y=24px, tall 10px head to y=-10px -> 34/16 = 2.125 blocks.
    // Feet sit at world_pos[1] + 0.0078125 (`RendererLivingEntity.java:111` `-1.5078125F`).
    let idle = PlayerAnimState::default();
    verts.clear();
    idxs.clear();
    build_zombie_villager_mesh([0.0, 64.0, 0.0], &idle, &mut verts, &mut idxs);
    let (min, max) = mesh_bounds(&verts);
    assert!((min.y - (64.0 + 0.0078125)).abs() < 1e-4, "feet min_y={}", min.y);
    assert!(
        ((max.y - min.y) - 2.125).abs() < 1e-4,
        "expected height 2.125, got {}",
        max.y - min.y
    );

    // Outstretched arms extend noticeably forward (+Z at body_yaw = 0).
    let right_arm_slice = &verts[3 * BOX_VERTEX_COUNT..4 * BOX_VERTEX_COUNT];
    let (_, arm_max) = mesh_bounds(right_arm_slice);
    assert!(arm_max.z > 0.5, "zombie arms should extend forward (+Z): {}", arm_max.z);

    // Hurt flash propagates red tint.
    let hurt = PlayerAnimState {
        hurt_flash: true,
        ..Default::default()
    };
    verts.clear();
    idxs.clear();
    build_zombie_villager_mesh([0.0, 0.0, 0.0], &hurt, &mut verts, &mut idxs);
    assert!(verts.iter().all(|v| v.color == HURT_FLASH_COLOR));
}

#[test]
fn wither_aura_inflated_shell_scrolling_uvs_and_cyan_glow() {
    let anim = PlayerAnimState {
        age_in_ticks: 25.0,
        head_yaw_deg: 15.0,
        head_pitch_deg: -5.0,
        ..Default::default()
    };

    let mut base_v = Vec::new();
    let mut base_i = Vec::new();
    build_wither_mesh([0.0, 64.0, 0.0], &anim, &mut base_v, &mut base_i);

    let mut aura_v0 = Vec::new();
    let mut aura_i0 = Vec::new();
    build_wither_aura_mesh([0.0, 64.0, 0.0], &anim, 10.0, &mut aura_v0, &mut aura_i0);

    let mut aura_v1 = Vec::new();
    let mut aura_i1 = Vec::new();
    build_wither_aura_mesh([0.0, 64.0, 0.0], &anim, 50.0, &mut aura_v1, &mut aura_i1);

    assert_eq!(aura_v0.len(), WITHER_AURA_VERTEX_COUNT);
    assert_eq!(aura_i0.len(), WITHER_AURA_INDEX_COUNT);
    assert_valid_mesh("WitherAura", &aura_v0, &aura_i0, false);
    assert_outward_cuboid_normals("WitherAura", &aura_v0);

    // Aura must strictly enclose the base Wither bounding box due to +0.5 px inflation.
    let (bmin, bmax) = mesh_bounds(&base_v);
    let (amin, amax) = mesh_bounds(&aura_v0);
    assert!(amin.x < bmin.x && amax.x > bmax.x);
    assert!(amin.y < bmin.y && amax.y > bmax.y);
    assert!(amin.z < bmin.z && amax.z > bmax.z);

    // Translucent cyan glow color on all vertices.
    assert!(aura_v0.iter().all(|v| v.color == WITHER_AURA_COLOR));

    // Verify exact LayerWitherAura scrolling UV delta between age=10 and age=50.
    let du_expected = (50.0_f32 * 0.02).cos() * 3.0 - (10.0_f32 * 0.02).cos() * 3.0;
    let dv_expected = (50.0 - 10.0) * 0.01;
    for (a, b) in aura_v0.iter().zip(&aura_v1) {
        assert!(((b.uv[0] - a.uv[0]) - du_expected).abs() < 1e-5);
        assert!(((b.uv[1] - a.uv[1]) - dv_expected).abs() < 1e-5);
    }
}

#[test]
fn snowman_head_pumpkin_scale_pivot_and_head_rotation() {
    let uvs = HeldBlockFaceUvs::default();
    let idle = PlayerAnimState::default();
    let turned = PlayerAnimState {
        head_yaw_deg: 45.0,
        head_pitch_deg: -20.0,
        ..Default::default()
    };

    let mut v_idle = Vec::new();
    let mut i_idle = Vec::new();
    build_snowman_head_mesh([0.0, 64.0, 0.0], &idle, &uvs, &mut v_idle, &mut i_idle);

    assert_eq!(v_idle.len(), BOX_VERTEX_COUNT);
    assert_eq!(i_idle.len(), BOX_INDEX_COUNT);
    assert_valid_mesh("SnowmanHead", &v_idle, &i_idle, true);
    assert_outward_cuboid_normals("SnowmanHead", &v_idle);

    // Exact 0.625 block cube dimensions centered around y = 64 + 1.5078125 - 0.25 + 0.34375 = 65.6015625.
    let (min, max) = mesh_bounds(&v_idle);
    let size = max - min;
    assert!((size.x - HEAD_BLOCK_SCALE).abs() < 1e-5);
    assert!((size.y - HEAD_BLOCK_SCALE).abs() < 1e-5);
    assert!((size.z - HEAD_BLOCK_SCALE).abs() < 1e-5);
    let center_y = (min.y + max.y) * 0.5;
    assert!((center_y - (64.0 + 1.5078125 - 0.25 + 0.34375)).abs() < 1e-4);

    // Head yaw/pitch visibly rotates the pumpkin cube.
    let mut v_turned = Vec::new();
    let mut i_turned = Vec::new();
    build_snowman_head_mesh([0.0, 64.0, 0.0], &turned, &uvs, &mut v_turned, &mut i_turned);
    assert_valid_mesh("SnowmanHeadTurned", &v_turned, &i_turned, true);
    let delta: f32 = v_idle
        .iter()
        .zip(&v_turned)
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(delta > 1.0, "head yaw/pitch should rotate pumpkin: {delta}");
}

#[test]
fn custom_head_block_scale_villager_lift_and_sneak_drop() {
    let uvs = HeldBlockFaceUvs::default();
    let standing = PlayerAnimState::default();
    let sneaking = PlayerAnimState {
        is_sneaking: true,
        ..Default::default()
    };

    let mut v_human = Vec::new();
    let mut i_human = Vec::new();
    build_custom_head_mesh([0.0, 64.0, 0.0], &standing, &uvs, false, &mut v_human, &mut i_human);
    assert_eq!(v_human.len(), BOX_VERTEX_COUNT);
    assert_eq!(i_human.len(), BOX_INDEX_COUNT);
    assert_valid_mesh("CustomHeadHuman", &v_human, &i_human, true);
    assert_outward_cuboid_normals("CustomHeadHuman", &v_human);

    let expected_size = HEAD_BLOCK_SCALE * PLAYER_RENDER_SCALE;
    let (hmin, hmax) = mesh_bounds(&v_human);
    assert!(((hmax.x - hmin.x) - expected_size).abs() < 1e-5);
    assert!(((hmax.y - hmin.y) - expected_size).abs() < 1e-5);

    // Villager flag shifts the worn block upward by 0.1875 * 0.625 * PLAYER_RENDER_SCALE.
    let mut v_vil = Vec::new();
    let mut i_vil = Vec::new();
    build_custom_head_mesh([0.0, 64.0, 0.0], &standing, &uvs, true, &mut v_vil, &mut i_vil);
    let (vmin, vmax) = mesh_bounds(&v_vil);
    let lift = ((vmin.y + vmax.y) - (hmin.y + hmax.y)) * 0.5;
    assert!((lift - 0.1875 * expected_size).abs() < 1e-5, "villager lift={lift}");

    // Sneaking lowers the custom head block.
    let mut v_sneak = Vec::new();
    let mut i_sneak = Vec::new();
    build_custom_head_mesh([0.0, 64.0, 0.0], &sneaking, &uvs, false, &mut v_sneak, &mut i_sneak);
    let (smin, smax) = mesh_bounds(&v_sneak);
    assert!(
        (smin.y + smax.y) * 0.5 < (hmin.y + hmax.y) * 0.5 - 0.2,
        "sneaking should lower custom head block"
    );
}

#[test]
fn witch_held_item_extruded_prism_tint_and_head_tracking() {
    let item_uv = [0.25, 0.5, 0.3125, 0.5625];
    let tint_rgb = [0.95, 0.15, 0.25];
    let idle = PlayerAnimState::default();
    let looking = PlayerAnimState {
        head_yaw_deg: 35.0,
        head_pitch_deg: -15.0,
        ..Default::default()
    };

    let mut v_idle = Vec::new();
    let mut i_idle = Vec::new();
    build_witch_held_item_mesh([0.0, 64.0, 0.0], &idle, item_uv, tint_rgb, &mut v_idle, &mut i_idle);

    assert_eq!(v_idle.len(), BOX_VERTEX_COUNT);
    assert_eq!(i_idle.len(), BOX_INDEX_COUNT);
    assert_valid_mesh("WitchHeldItem", &v_idle, &i_idle, true);
    assert_outward_cuboid_normals("WitchHeldItem", &v_idle);

    // Verify tint propagation and UV containment within item_uv.
    for v in &v_idle {
        assert_eq!(v.color, [tint_rgb[0], tint_rgb[1], tint_rgb[2], 1.0]);
        assert!((item_uv[0] - 1e-6..=item_uv[2] + 1e-6).contains(&v.uv[0]));
        assert!((item_uv[1] - 1e-6..=item_uv[3] + 1e-6).contains(&v.uv[1]));
    }

    // Potion sits near the Witch's upper torso/hands (between y = 64.4 and y = 66.0).
    let (min, max) = mesh_bounds(&v_idle);
    let cy = (min.y + max.y) * 0.5;
    assert!((64.4..=66.0).contains(&cy), "unexpected witch item y={cy}");

    // Turning head moves the held potion along with the Witch's nose pivot.
    let mut v_look = Vec::new();
    let mut i_look = Vec::new();
    build_witch_held_item_mesh(
        [0.0, 64.0, 0.0],
        &looking,
        item_uv,
        tint_rgb,
        &mut v_look,
        &mut i_look,
    );
    let delta: f32 = v_idle
        .iter()
        .zip(&v_look)
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(delta > 0.5, "head rotation should move witch held item: {delta}");
}

#[test]
fn ender_dragon_eyes_fullbright_magenta_and_valid_256_uvs() {
    let anim = PlayerAnimState {
        age_in_ticks: 40.0,
        head_yaw_deg: 25.0,
        head_pitch_deg: -10.0,
        hurt_flash: true, // eyes are fullbright emissive and unaffected by hurt_flash
        ..Default::default()
    };

    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    build_ender_dragon_eyes_mesh([0.0, 80.0, 0.0], &anim, &mut verts, &mut idxs);

    assert_eq!(verts.len(), ENDER_DRAGON_EYES_VERTEX_COUNT);
    assert_eq!(idxs.len(), ENDER_DRAGON_EYES_INDEX_COUNT);
    assert_valid_mesh("EnderDragonEyes", &verts, &idxs, true);
    assert_outward_cuboid_normals("EnderDragonEyes", &verts);
    assert!(verts.iter().all(|v| v.color == ENDER_DRAGON_EYES_COLOR));
}

#[test]
fn ender_dragon_death_beams_growth_fade_and_zero_guard() {
    let mut verts = Vec::new();
    let mut idxs = Vec::new();

    // death_ticks <= 0 emits nothing.
    build_ender_dragon_death_beams_mesh([0.0, 80.0, 0.0], 0.0, &mut verts, &mut idxs);
    assert!(verts.is_empty() && idxs.is_empty());
    build_ender_dragon_death_beams_mesh([0.0, 80.0, 0.0], -5.0, &mut verts, &mut idxs);
    assert!(verts.is_empty() && idxs.is_empty());

    // Mid-death (100 ticks -> p = 0.5 -> (0.5 + 0.25)/2 * 60 = 22.5 -> 23 beams).
    build_ender_dragon_death_beams_mesh([0.0, 80.0, 0.0], 100.0, &mut verts, &mut idxs);
    assert_eq!(verts.len(), 23 * ENDER_DRAGON_DEATH_BEAM_VERTEX_COUNT);
    assert_eq!(idxs.len(), 23 * ENDER_DRAGON_DEATH_BEAM_INDEX_COUNT);
    assert_valid_mesh("DragonDeath100", &verts, &idxs, true);
    // Apex is opaque white (fade == 0 at p = 0.5), tips are transparent magenta.
    assert_eq!(verts[0].color, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(verts[1].color, [1.0, 0.0, 1.0, 0.0]);

    // Late-death (190 ticks -> p = 0.95 -> fade = 0.75 -> apex alpha = 0.25, more beams).
    let mut late_v = Vec::new();
    let mut late_i = Vec::new();
    build_ender_dragon_death_beams_mesh([0.0, 80.0, 0.0], 190.0, &mut late_v, &mut late_i);
    assert!(late_v.len() > verts.len());
    assert_valid_mesh("DragonDeath190", &late_v, &late_i, true);
    assert!((late_v[0].color[3] - 0.25).abs() < 1e-4);

    // Clamped at 200 ticks -> 60 beams max, apex alpha = 0.0.
    let mut end_v = Vec::new();
    let mut end_i = Vec::new();
    build_ender_dragon_death_beams_mesh([0.0, 80.0, 0.0], 200.0, &mut end_v, &mut end_i);
    assert_eq!(end_v.len(), 60 * ENDER_DRAGON_DEATH_BEAM_VERTEX_COUNT);
    assert_valid_mesh("DragonDeath200", &end_v, &end_i, true);
    assert!(end_v[0].color[3].abs() < 1e-5);
}

#[test]
fn sign_text_standing_wall_centering_uvs_and_no_z_fighting() {
    let block_pos = [10.0, 64.0, -5.0];
    let lines = [
        String::from("Hello"),
        String::from("World!"),
        String::from(""),
        String::from("1.8.9"),
    ];

    // Compare against actual sign board geometry at yaw = 0 (facing South +Z).
    let mut board_v = Vec::new();
    let mut board_i = Vec::new();
    build_sign_mesh(block_pos, true, 0.0, &mut board_v, &mut board_i);
    let (_, board_max) = mesh_bounds(&board_v[..BOX_VERTEX_COUNT]);

    let mut text_v = Vec::new();
    let mut text_i = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &lines, &mut text_v, &mut text_i);

    // 5 + 6 + 0 + 5 = 16 visible characters -> 16 quads = 64 vertices, 96 indices.
    assert_eq!(text_v.len(), 16 * 4);
    assert_eq!(text_i.len(), 16 * 6);
    assert_valid_mesh("SignTextStanding", &text_v, &text_i, true);

    // Every text vertex sits strictly in front of the signboard's front face (+Z) and faces +Z.
    for v in &text_v {
        assert!(
            v.pos[2] > board_max.z + 0.002,
            "text z={} must be in front of board z={}",
            v.pos[2],
            board_max.z
        );
        assert!((Vec3::from(v.normal) - Vec3::Z).length() < 1e-5);
        assert_eq!(v.color, SIGN_TEXT_COLOR);
    }

    // Verify exact ascii.png 16x16 UV for first glyph 'H' (0x48: col = 8, row = 4).
    let h_quad = &text_v[0..4];
    assert!((h_quad[0].uv[0] - 8.0 / 16.0).abs() < 1e-6);
    assert!((h_quad[0].uv[1] - 4.0 / 16.0).abs() < 1e-6);
    assert!((h_quad[2].uv[0] - 9.0 / 16.0).abs() < 1e-6);
    assert!((h_quad[2].uv[1] - 5.0 / 16.0).abs() < 1e-6);

    // Wall sign offsets flush against the wall matching build_sign_mesh(standing = false).
    let mut wall_board_v = Vec::new();
    let mut wall_board_i = Vec::new();
    build_sign_mesh(block_pos, false, 90.0, &mut wall_board_v, &mut wall_board_i);

    let mut wall_text_v = Vec::new();
    let mut wall_text_i = Vec::new();
    build_sign_text_mesh(block_pos, false, 90.0, &lines, &mut wall_text_v, &mut wall_text_i);
    assert_valid_mesh("SignTextWall", &wall_text_v, &wall_text_i, true);
    // At yaw = 90 deg, Ry(-90 deg) rotates +Z to -X (West).
    assert!((Vec3::from(wall_text_v[0].normal) - (-Vec3::X)).length() < 1e-5);

    // Empty sign emits zero vertices.
    let empty = [String::new(), String::new(), String::new(), String::new()];
    let mut empty_v = Vec::new();
    let mut empty_i = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &empty, &mut empty_v, &mut empty_i);
    assert!(empty_v.is_empty() && empty_i.is_empty());

    // Color code §c sets red tint without emitting the §c characters themselves.
    let colored = [
        String::from("\u{00A7}cRed"),
        String::new(),
        String::new(),
        String::new(),
    ];
    let mut col_v = Vec::new();
    let mut col_i = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &colored, &mut col_v, &mut col_i);
    assert_eq!(col_v.len(), 3 * 4);
    assert!(col_v[0].color[0] > 0.9 && col_v[0].color[1] < 0.4 && col_v[0].color[2] < 0.4);
}

#[test]
fn sign_text_live_custom_ascii_widths_change_advance_centering_and_clipping() {
    clear_sign_ascii_glyph_advances();
    let block_pos = [0.0, 64.0, 0.0];
    let lines = [
        String::from("AB"),
        String::new(),
        String::new(),
        String::new(),
    ];

    // Baseline vanilla widths: 'A' = 6 px, 'B' = 6 px -> total = 12 px, start x = -6 px,
    // 'B' starts at 0 px (world x = 0.5 + 0 * SIGN_TEXT_SCALE).
    let mut v_vanilla = Vec::new();
    let mut i_vanilla = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &lines, &mut v_vanilla, &mut i_vanilla);
    assert_eq!(v_vanilla.len(), 2 * 4);
    let a_x0_vanilla = v_vanilla[0].pos[0];
    let b_x0_vanilla = v_vanilla[4].pos[0];
    assert!(
        ((a_x0_vanilla - 0.5) / SIGN_TEXT_SCALE - (-6.0)).abs() < 1e-4,
        "vanilla 'A' x0={}",
        (a_x0_vanilla - 0.5) / SIGN_TEXT_SCALE
    );
    assert!(
        ((b_x0_vanilla - a_x0_vanilla) / SIGN_TEXT_SCALE - 6.0).abs() < 1e-4,
        "vanilla A->B advance={}",
        (b_x0_vanilla - a_x0_vanilla) / SIGN_TEXT_SCALE
    );

    // Install custom resource-pack widths (e.g., Bombies 180k 256x256 custom scanned metrics):
    // 'A' = 8 px, 'B' = 4 px -> total = 12 px? Use 'A' = 9 px, 'B' = 7 px -> total = 16 px,
    // start x = -8 px, 'B' starts at +1 px (advance 9 px).
    let mut custom = [6.0_f32; 256];
    custom[b'A' as usize] = 9.0;
    custom[b'B' as usize] = 7.0;
    set_sign_ascii_glyph_advances(&custom);
    assert!((sign_ascii_glyph_advance(b'A') - 9.0).abs() < 1e-6);
    assert!((sign_ascii_glyph_advance(b'B') - 7.0).abs() < 1e-6);
    assert!((sign_ascii_glyph_advance(b' ') - 4.0).abs() < 1e-6);

    let mut v_custom = Vec::new();
    let mut i_custom = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &lines, &mut v_custom, &mut i_custom);
    assert_valid_mesh("SignTextCustomWidths", &v_custom, &i_custom, true);
    let a_x0_custom = v_custom[0].pos[0];
    let b_x0_custom = v_custom[4].pos[0];
    assert!(
        ((a_x0_custom - 0.5) / SIGN_TEXT_SCALE - (-8.0)).abs() < 1e-4,
        "custom 'A' centered x0 should shift to -8.0, got {}",
        (a_x0_custom - 0.5) / SIGN_TEXT_SCALE
    );
    assert!(
        ((b_x0_custom - a_x0_custom) / SIGN_TEXT_SCALE - 9.0).abs() < 1e-4,
        "custom A->B advance should be 9.0, got {}",
        (b_x0_custom - a_x0_custom) / SIGN_TEXT_SCALE
    );

    // Explicit advances argument overrides the live store without mutating it.
    let mut override_w = [6.0_f32; 256];
    override_w[b'A' as usize] = 3.0;
    override_w[b'B' as usize] = 5.0;
    let mut v_explicit = Vec::new();
    let mut i_explicit = Vec::new();
    build_sign_text_mesh_with_widths(
        block_pos,
        true,
        0.0,
        &lines,
        Some(&override_w),
        &mut v_explicit,
        &mut i_explicit,
    );
    assert!(
        ((v_explicit[0].pos[0] - 0.5) / SIGN_TEXT_SCALE - (-4.0)).abs() < 1e-4,
        "explicit 'A' centered x0 should be -4.0"
    );
    assert!(
        ((v_explicit[4].pos[0] - v_explicit[0].pos[0]) / SIGN_TEXT_SCALE - 3.0).abs() < 1e-4,
        "explicit A->B advance should be 3.0"
    );

    // Custom widths also govern 90px sign-line clipping: 10 x 9px = 90px fits all 10,
    // whereas an 11th 'A' (99px > 90px) is clipped cleanly.
    let wide_lines = [
        String::from("AAAAAAAAAAA"),
        String::new(),
        String::new(),
        String::new(),
    ];
    let mut v_clip = Vec::new();
    let mut i_clip = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &wide_lines, &mut v_clip, &mut i_clip);
    assert_eq!(v_clip.len(), 10 * 4, "10x9px=90px should fit, 11th clipped");

    // Clearing live widths restores vanilla 1.8.9 metrics cleanly.
    clear_sign_ascii_glyph_advances();
    assert!((sign_ascii_glyph_advance(b'A') - 6.0).abs() < 1e-6);
    let mut v_restored = Vec::new();
    let mut i_restored = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &lines, &mut v_restored, &mut i_restored);
    assert!((v_restored[0].pos[0] - a_x0_vanilla).abs() < 1e-6);
    assert!((v_restored[4].pos[0] - b_x0_vanilla).abs() < 1e-6);
    // Under vanilla 6px width, all 11 'A's (66px <= 90px) fit without clipping.
    let mut v_unclipped = Vec::new();
    let mut i_unclipped = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &wide_lines, &mut v_unclipped, &mut i_unclipped);
    assert_eq!(v_unclipped.len(), 11 * 4);
}

#[test]
fn sign_text_full_cp437_extended_characters_emit_exact_uvs() {
    clear_sign_ascii_glyph_advances();
    // Verify every non-NUL CP437 entry round-trips cleanly and NUL returns None.
    assert_eq!(SIGN_CP437_TABLE.len(), 256);
    assert_eq!(cp437_char_to_index('\0'), None);
    for (idx, &ch) in SIGN_CP437_TABLE.iter().enumerate() {
        if ch != '\0' {
            assert_eq!(
                cp437_char_to_index(ch),
                Some(idx as u8),
                "CP437 round-trip failed for {:?} at 0x{:02X}",
                ch,
                idx
            );
        }
    }

    // Render extended CP437 characters across 0..=24 and 128..=254: 'é', '£', '°', '█', 'À', 'ȇ'.
    let block_pos = [2.0, 70.0, -3.0];
    let lines = [
        String::from("é£°█"),
        String::from("Àȇ\n\r\t■"),
        String::new(),
        String::new(),
    ];
    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &lines, &mut verts, &mut idxs);

    // Line 0: 4 glyphs ('é', '£', '°', '█'), Line 1: 3 visible glyphs ('À', 'ȇ', '■'; \n\r\t skipped).
    assert_eq!(verts.len(), 7 * 4);
    assert_eq!(idxs.len(), 7 * 6);
    assert_valid_mesh("SignTextCp437", &verts, &idxs, true);

    let expected_indices: [(usize, u8, char); 7] = [
        (0, 0x82, 'é'),
        (1, 0x9C, '£'),
        (2, 0xF8, '°'),
        (3, 0xDB, '█'),
        (4, 0x00, 'À'),
        (5, 0x18, 'ȇ'),
        (6, 0xFE, '■'),
    ];
    for (quad_idx, byte, ch) in expected_indices {
        let q = &verts[quad_idx * 4..(quad_idx + 1) * 4];
        let col = (byte % 16) as f32;
        let row = (byte / 16) as f32;
        assert!(
            (q[0].uv[0] - col / 16.0).abs() < 1e-6 && (q[0].uv[1] - row / 16.0).abs() < 1e-6,
            "CP437 glyph {:?} (0x{:02X}) u0/v0 mismatch: {:?}",
            ch,
            byte,
            q[0].uv
        );
        assert!(
            (q[2].uv[0] - (col + 1.0) / 16.0).abs() < 1e-6
                && (q[2].uv[1] - (row + 1.0) / 16.0).abs() < 1e-6,
            "CP437 glyph {:?} (0x{:02X}) u1/v1 mismatch: {:?}",
            ch,
            byte,
            q[2].uv
        );
    }
}

#[test]
fn sign_text_formatting_codes_bold_italic_underline_strikethrough_obfuscated_color_and_reset() {
    clear_sign_ascii_glyph_advances();
    set_sign_obfuscation_tick(0);
    let block_pos = [0.0, 64.0, 0.0];

    // 1. Bold (§l): 2 quads per glyph offset by +1.0 px and +1.0 px horizontal advance.
    let bold_lines = [
        String::from("\u{00A7}lAB"),
        String::new(),
        String::new(),
        String::new(),
    ];
    let mut bold_v = Vec::new();
    let mut bold_i = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &bold_lines, &mut bold_v, &mut bold_i);
    assert_eq!(bold_v.len(), 4 * 4, "bold 'AB' must emit 2 passes x 2 glyphs = 4 quads");
    assert_valid_mesh("SignTextBold", &bold_v, &bold_i, true);

    // 'A' (6+1=7) + 'B' (6+1=7) = 14 px -> centered start at -7.0 px.
    let a_pass0_x = (bold_v[0].pos[0] - 0.5) / SIGN_TEXT_SCALE;
    let a_pass1_x = (bold_v[4].pos[0] - 0.5) / SIGN_TEXT_SCALE;
    let b_pass0_x = (bold_v[8].pos[0] - 0.5) / SIGN_TEXT_SCALE;
    assert!((a_pass0_x - (-7.0)).abs() < 1e-4, "bold 'A' pass0={a_pass0_x}");
    assert!((a_pass1_x - (-6.0)).abs() < 1e-4, "bold 'A' pass1={a_pass1_x}");
    assert!((b_pass0_x - 0.0).abs() < 1e-4, "bold 'B' pass0={b_pass0_x}");

    // 2. Italic (§o): top vertices skewed +1.0 px right, bottom vertices skewed -1.0 px left.
    let italic_lines = [
        String::from("\u{00A7}oA"),
        String::new(),
        String::new(),
        String::new(),
    ];
    let mut italic_v = Vec::new();
    let mut italic_i = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &italic_lines, &mut italic_v, &mut italic_i);
    assert_eq!(italic_v.len(), 4);
    assert_valid_mesh("SignTextItalic", &italic_v, &italic_i, true);
    // 'A' width = 6 px -> cursor_x = -3.0. Top-left = -3 + 1 = -2, Bottom-left = -3 - 1 = -4.
    let tl_x = (italic_v[0].pos[0] - 0.5) / SIGN_TEXT_SCALE;
    let bl_x = (italic_v[1].pos[0] - 0.5) / SIGN_TEXT_SCALE;
    let br_x = (italic_v[2].pos[0] - 0.5) / SIGN_TEXT_SCALE;
    let tr_x = (italic_v[3].pos[0] - 0.5) / SIGN_TEXT_SCALE;
    assert!((tl_x - (-2.0)).abs() < 1e-4, "italic tl_x={tl_x}");
    assert!((bl_x - (-4.0)).abs() < 1e-4, "italic bl_x={bl_x}");
    assert!((tr_x - 6.0).abs() < 1e-4, "italic tr_x={tr_x}");
    assert!((br_x - 4.0).abs() < 1e-4, "italic br_x={br_x}");
    assert!((Vec3::from(italic_v[0].normal) - Vec3::Z).length() < 1e-5);

    // 3. Dark red (§4) + bold (§l) + reset (§r), plus vanilla rule that color resets styles (§l§4).
    let color_reset_lines = [
        String::from("\u{00A7}4\u{00A7}lA\u{00A7}rB"),
        String::from("\u{00A7}l\u{00A7}4C"),
        String::new(),
        String::new(),
    ];
    let mut cr_v = Vec::new();
    let mut cr_i = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &color_reset_lines, &mut cr_v, &mut cr_i);
    assert_valid_mesh("SignTextColorReset", &cr_v, &cr_i, true);
    // Line 0: 'A' (2 bold quads, dark red 0xAA0000) + 'B' (1 normal quad, SIGN_TEXT_COLOR).
    // Line 1: 'C' (1 normal quad, dark red — §4 cleared §l per FontRenderer.java:272-279).
    assert_eq!(cr_v.len(), 4 * 4);
    let dark_red = [0xAA as f32 / 255.0, 0.0, 0.0, 1.0];
    for v in &cr_v[0..8] {
        assert_eq!(v.color, dark_red, "§4§lA must be dark red");
    }
    for v in &cr_v[8..12] {
        assert_eq!(v.color, SIGN_TEXT_COLOR, "§rB must reset to SIGN_TEXT_COLOR");
    }
    for v in &cr_v[12..16] {
        assert_eq!(v.color, dark_red, "§l§4C must be dark red (non-bold)");
    }

    // 4. Underline (§n) and strikethrough (§m) emit valid solid-bar quads inside [0, 1] UVs.
    let bars_lines = [
        String::from("\u{00A7}4\u{00A7}n\u{00A7}mA"),
        String::new(),
        String::new(),
        String::new(),
    ];
    let mut bars_v = Vec::new();
    let mut bars_i = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &bars_lines, &mut bars_v, &mut bars_i);
    // 1 glyph quad + 1 strikethrough bar + 1 underline bar = 3 quads (12 verts).
    assert_eq!(bars_v.len(), 3 * 4);
    assert_valid_mesh("SignTextBars", &bars_v, &bars_i, true);
    let strike_q = &bars_v[4..8];
    let under_q = &bars_v[8..12];
    // Both bars inherit dark red and sample SIGN_SOLID_BAR_UV (0xDB full block).
    assert_eq!(strike_q[0].color, dark_red);
    assert_eq!(under_q[0].color, dark_red);
    assert_eq!(strike_q[0].uv, SIGN_SOLID_BAR_UV);
    assert_eq!(under_q[0].uv, SIGN_SOLID_BAR_UV);
    // In world Y (which decreases as font Y increases), strikethrough sits strictly above underline.
    assert!(strike_q[0].pos[1] > under_q[0].pos[1]);

    // 5. Obfuscated (§k): preserves exact line centering & advance width while scrambling UVs across ticks.
    let plain_lines = [
        String::from("Hello"),
        String::new(),
        String::new(),
        String::new(),
    ];
    let obf_lines = [
        String::from("\u{00A7}kHello"),
        String::new(),
        String::new(),
        String::new(),
    ];
    let mut plain_v = Vec::new();
    let mut plain_i = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &plain_lines, &mut plain_v, &mut plain_i);

    set_sign_obfuscation_tick(1);
    let mut obf_v1 = Vec::new();
    let mut obf_i1 = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &obf_lines, &mut obf_v1, &mut obf_i1);

    set_sign_obfuscation_tick(2);
    let mut obf_v2 = Vec::new();
    let mut obf_i2 = Vec::new();
    build_sign_text_mesh(block_pos, true, 0.0, &obf_lines, &mut obf_v2, &mut obf_i2);
    set_sign_obfuscation_tick(0);

    assert_eq!(obf_v1.len(), plain_v.len());
    assert_valid_mesh("SignTextObf1", &obf_v1, &obf_i1, true);
    assert_valid_mesh("SignTextObf2", &obf_v2, &obf_i2, true);
    // Same-width obfuscation guarantees identical quad positions across plain, tick 1, and tick 2.
    for ((p, o1), o2) in plain_v.iter().zip(&obf_v1).zip(&obf_v2) {
        assert!((p.pos[0] - o1.pos[0]).abs() < 1e-6);
        assert!((p.pos[0] - o2.pos[0]).abs() < 1e-6);
    }
    // At least one glyph UV must differ between ticks 1 and 2 and from plain text.
    assert!(obf_v1.iter().zip(&plain_v).any(|(a, b)| a.uv != b.uv));
    assert!(obf_v1.iter().zip(&obf_v2).any(|(a, b)| a.uv != b.uv));
}

#[test]
fn banner_compositor_all_39_patterns_wood_pole_and_dye_colors() {
    assert_eq!(BANNER_PATTERN_CODES.len(), 39);

    // Base white banner with no patterns.
    let base_white = compose_banner_rgba(15, &[]);
    assert_eq!(base_white.len(), BANNER_RGBA_BYTE_LEN);

    // Front cloth (1..21, 1..41) and back cloth (22..42, 1..41) must be opaque white-ish and match.
    for ly in 0..40 {
        for lx in 0..20 {
            let f_idx = ((1 + ly) * BANNER_TEX_WIDTH + (1 + lx)) * 4;
            let b_idx = ((1 + ly) * BANNER_TEX_WIDTH + (22 + lx)) * 4;
            assert_eq!(&base_white[f_idx..f_idx + 4], &base_white[b_idx..b_idx + 4]);
            assert_eq!(base_white[f_idx + 3], 255);
            assert!(base_white[f_idx] >= 248);
        }
    }

    // Wood pole (44..52, 0..44) and crossbar (0..44, 42..46) must have opaque warm brown wood pixels.
    let pole_idx = (10 * BANNER_TEX_WIDTH + 46) * 4;
    assert_eq!(base_white[pole_idx + 3], 255);
    assert!(base_white[pole_idx] > base_white[pole_idx + 2] + 40);
    let bar_idx = (43 * BANNER_TEX_WIDTH + 10) * 4;
    assert_eq!(base_white[bar_idx + 3], 255);
    assert!(base_white[bar_idx] > base_white[bar_idx + 2] + 40);

    // Every single one of the 39 pattern codes must modify the white cloth when drawn in red (1).
    for &code in &BANNER_PATTERN_CODES {
        let composed = compose_banner_rgba(15, &[(String::from(code), 1)]);
        assert_eq!(composed.len(), BANNER_RGBA_BYTE_LEN);

        let mut changed_front_pixels = 0usize;
        for ly in 0..40 {
            for lx in 0..20 {
                let f_idx = ((1 + ly) * BANNER_TEX_WIDTH + (1 + lx)) * 4;
                let b_idx = ((1 + ly) * BANNER_TEX_WIDTH + (22 + lx)) * 4;
                // Front and back remain synchronized.
                assert_eq!(
                    &composed[f_idx..f_idx + 4],
                    &composed[b_idx..b_idx + 4],
                    "pattern '{code}' front/back mismatch at ({lx}, {ly})"
                );
                if composed[f_idx..f_idx + 3] != base_white[f_idx..f_idx + 3] {
                    changed_front_pixels += 1;
                }
            }
        }
        assert!(
            changed_front_pixels > 0,
            "pattern '{code}' did not paint any cloth pixels"
        );
    }

    // Gradients: 'gra' is strongest at top (ly=0) and fades to base at bottom (ly=39); 'gru' is opposite.
    let gra = compose_banner_rgba(15, &[(String::from("gra"), 0)]); // black gradient over white
    let gra_top = gra[(1 * BANNER_TEX_WIDTH + 10) * 4];
    let gra_bot = gra[(40 * BANNER_TEX_WIDTH + 10) * 4];
    assert!(gra_top < 40 && gra_bot > 235, "gra top={gra_top}, bot={gra_bot}");

    let gru = compose_banner_rgba(15, &[(String::from("gru"), 0)]);
    let gru_top = gru[(1 * BANNER_TEX_WIDTH + 10) * 4];
    let gru_bot = gru[(40 * BANNER_TEX_WIDTH + 10) * 4];
    assert!(gru_top > 235 && gru_bot < 40, "gru top={gru_top}, bot={gru_bot}");

    // Unknown pattern codes and out-of-range dye indices are handled cleanly without panic.
    let safe = compose_banner_rgba(99, &[(String::from("unknown_xyz"), 255)]);
    assert_eq!(safe.len(), BANNER_RGBA_BYTE_LEN);

    // Verify all 16 vanilla dye colors are pairwise distinct.
    let unique_dyes: std::collections::HashSet<[u8; 3]> =
        BANNER_DYE_COLORS.iter().copied().collect();
    assert_eq!(unique_dyes.len(), 16);

    // Layered multi-pattern composition: blue base + yellow border + white creeper charge.
    let layered = compose_banner_rgba(
        4,
        &[
            (String::from("bo"), 11),
            (String::from("cre"), 15),
        ],
    );
    // Border pixel (1, 1) -> yellow (~229, 229, 51); center mouth pixel (10, 22) -> white;
    // background cloth pixel (4, 4) -> blue (~51, 76, 178).
    let border_px = &layered[(1 * BANNER_TEX_WIDTH + 1) * 4..][..4];
    let bg_px = &layered[(4 * BANNER_TEX_WIDTH + 4) * 4..][..4];
    let eye_px = &layered[(15 * BANNER_TEX_WIDTH + 5) * 4..][..4]; // lx=4, ly=14 -> creeper eye
    assert!(border_px[0] > 200 && border_px[1] > 200 && border_px[2] < 80);
    assert!(bg_px[2] > 150 && bg_px[0] < 80);
    assert!(eye_px[0] > 240 && eye_px[1] > 240 && eye_px[2] > 240);
}

#[test]
fn batch_appending_preserves_index_offsets_across_all_wave5_mesh_builders() {
    let anim = PlayerAnimState {
        limb_swing: 3.0,
        limb_swing_amount: 0.5,
        age_in_ticks: 22.0,
        head_yaw_deg: 15.0,
        head_pitch_deg: -8.0,
        ..Default::default()
    };
    let uvs = HeldBlockFaceUvs::default();
    let lines = [
        String::from("Wave 5"),
        String::from("OK"),
        String::new(),
        String::new(),
    ];

    let mut verts = Vec::new();
    let mut idxs = Vec::new();

    let builders: [(&str, fn(&mut Vec<EntityVertex>, &mut Vec<u32>, &PlayerAnimState, &HeldBlockFaceUvs, &[String; 4])); 10] = [
        ("leash_knot", |v, i, _, _, _| build_leash_knot_mesh([0.0, 64.0, 0.0], v, i)),
        ("leash_rope", |v, i, _, _, _| build_leash_rope_mesh([0.0, 64.0, 0.0], [3.0, 65.0, 1.0], v, i)),
        ("zombie_villager", |v, i, a, _, _| build_zombie_villager_mesh([2.0, 64.0, 0.0], a, v, i)),
        ("wither_aura", |v, i, a, _, _| build_wither_aura_mesh([4.0, 64.0, 0.0], a, 12.0, v, i)),
        ("snowman_head", |v, i, a, u, _| build_snowman_head_mesh([6.0, 64.0, 0.0], a, u, v, i)),
        ("custom_head", |v, i, a, u, _| build_custom_head_mesh([8.0, 64.0, 0.0], a, u, false, v, i)),
        ("witch_item", |v, i, a, _, _| build_witch_held_item_mesh([10.0, 64.0, 0.0], a, [0.0, 0.0, 0.0625, 0.0625], [0.2, 0.8, 0.4], v, i)),
        ("dragon_eyes", |v, i, a, _, _| build_ender_dragon_eyes_mesh([12.0, 70.0, 0.0], a, v, i)),
        ("dragon_death", |v, i, _, _, _| build_ender_dragon_death_beams_mesh([14.0, 70.0, 0.0], 80.0, v, i)),
        ("sign_text", |v, i, _, _, l| build_sign_text_mesh([16.0, 64.0, 0.0], true, 0.0, l, v, i)),
    ];

    for (label, f) in builders {
        let v_start = verts.len();
        let i_start = idxs.len();
        f(&mut verts, &mut idxs, &anim, &uvs, &lines);
        assert!(verts.len() > v_start, "{label}: emitted no vertices");
        assert!(idxs.len() > i_start, "{label}: emitted no indices");
        let slice_min = *idxs[i_start..].iter().min().unwrap() as usize;
        let slice_max = *idxs[i_start..].iter().max().unwrap() as usize;
        assert!(
            slice_min >= v_start && slice_max < verts.len(),
            "{label}: index range {slice_min}..={slice_max} outside {v_start}..{}",
            verts.len()
        );
    }

    assert_valid_mesh("Wave5BatchAll", &verts, &idxs, false);
}

#[test]
fn custom_head_ex_supports_wearer_scale_baby_0_7_and_wither_aura_tracks_invul_and_side_heads() {
    let uvs = HeldBlockFaceUvs::default();
    let anim = PlayerAnimState::default();

    // 1. Wither Skeleton (1.2×) vs Zombie (1.0×) vs Baby Zombie (1.0 × 0.7 = 0.7×).
    let mut vz = Vec::new();
    let mut iz = Vec::new();
    let mut vws = Vec::new();
    let mut iws = Vec::new();
    let mut vbz = Vec::new();
    let mut ibz = Vec::new();
    build_custom_head_mesh_ex([0.0, 64.0, 0.0], &anim, &uvs, 1.0, false, false, 0.0, &mut vz, &mut iz);
    build_custom_head_mesh_ex([0.0, 64.0, 0.0], &anim, &uvs, 1.2, false, false, 0.0, &mut vws, &mut iws);
    build_custom_head_mesh_ex([0.0, 64.0, 0.0], &anim, &uvs, 1.0, false, true, 0.0, &mut vbz, &mut ibz);

    let (zmin, zmax) = mesh_bounds(&vz);
    let (wsmin, wsmax) = mesh_bounds(&vws);
    let (bzmin, bzmax) = mesh_bounds(&vbz);
    assert!(((zmax.x - zmin.x) - HEAD_BLOCK_SCALE).abs() < 1e-5);
    assert!(((wsmax.x - wsmin.x) - HEAD_BLOCK_SCALE * 1.2).abs() < 1e-5);
    assert!(((bzmax.x - bzmin.x) - HEAD_BLOCK_SCALE * 0.7).abs() < 1e-5);
    // Baby zombie head sits much lower than adult zombie head.
    assert!((bzmin.y + bzmax.y) * 0.5 < (zmin.y + zmax.y) * 0.5 - 0.5);

    // 2. Wither Aura respects invul_scale and side_head_angles.
    let mut wa_full = Vec::new();
    let mut wai_full = Vec::new();
    let mut wa_invul = Vec::new();
    let mut wai_invul = Vec::new();
    build_wither_aura_mesh_full(
        [0.0, 64.0, 0.0],
        &anim,
        10.0,
        2.0,
        Some([(0.0, 0.0), (0.0, 0.0)]),
        0.0,
        &mut wa_full,
        &mut wai_full,
    );
    build_wither_aura_mesh_full(
        [0.0, 64.0, 0.0],
        &anim,
        10.0,
        1.5,
        Some([(0.4, 0.8), (-0.4, -0.8)]),
        0.0,
        &mut wa_invul,
        &mut wai_invul,
    );
    assert_valid_mesh("WitherAuraFull", &wa_invul, &wai_invul, false);
    let (fmin, fmax) = mesh_bounds(&wa_full);
    let (imin, imax) = mesh_bounds(&wa_invul);
    assert!(imax.y - imin.y < (fmax.y - fmin.y) * 0.85, "invul_scale=1.5 must shrink aura");
}
