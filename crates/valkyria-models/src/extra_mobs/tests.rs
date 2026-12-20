#![cfg(test)]

use super::*;
use crate::box_mesh::{BOX_INDEX_COUNT, BOX_VERTEX_COUNT};

fn assert_valid_mesh(label: &str, vertices: &[EntityVertex], indices: &[u32]) {
    assert!(!vertices.is_empty(), "{label}: empty vertex buffer");
    assert!(!indices.is_empty(), "{label}: empty index buffer");
    assert_eq!(
        indices.len() % 3,
        0,
        "{label}: index count {} is not a multiple of 3",
        indices.len()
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
        let uv_ok = if label == "Minecart" {
            // Vanilla ModelMinecart.java sideModels[5] (18x14x1 at UV (44, 10) on 64x32)
            // wraps U to 81/64 = 1.265625 on its concealed underside face.
            v.uv[0].is_finite() && v.uv[1].is_finite()
        } else {
            (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1])
        };
        assert!(
            uv_ok,
            "{label}: vertex {i} UV out of [0, 1]: {:?}",
            v.uv
        );
        let n_len = Vec3::from(v.normal).length();
        assert!(
            (n_len - 1.0).abs() < 1e-4,
            "{label}: vertex {i} normal not unit length: {n_len} ({:?})",
            v.normal
        );
    }
}

fn assert_valid_box_mesh(label: &str, vertices: &[EntityVertex], indices: &[u32]) {
    assert_valid_mesh(label, vertices, indices);
    assert_eq!(
        vertices.len() % BOX_VERTEX_COUNT,
        0,
        "{label}: vertex count {} not multiple of 24",
        vertices.len()
    );
    assert_eq!(
        indices.len() % BOX_INDEX_COUNT,
        0,
        "{label}: index count {} not multiple of 36",
        indices.len()
    );
    for (box_idx, box_verts) in vertices.chunks_exact(BOX_VERTEX_COUNT).enumerate() {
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
                "{label}: box {box_idx} face {face} normal points inward"
            );
        }
    }
}

#[test]
fn all_13_extra_mobs_emit_valid_outward_meshes_and_handle_animations() {
    assert_eq!(ExtraMobKind::ALL.len(), 13);

    let anim = PlayerAnimState {
        limb_swing: 9.75,
        limb_swing_amount: 0.8,
        age_in_ticks: 47.25,
        head_yaw_deg: 32.0,
        head_pitch_deg: -14.0,
        body_yaw_deg: 18.0,
        swing_progress: 0.45,
        is_sneaking: false,
        held_item_right: 0,
        aimed_bow: false,
        hurt_flash: false,
    };

    for kind in ExtraMobKind::ALL {
        let id = kind.mob_type_id();
        assert_eq!(ExtraMobKind::from_mob_type(id), Some(kind));
        let (tw, th) = kind.texture_dimensions();
        assert!(tw >= 64.0 && th >= 32.0);
        assert!(!kind.texture_path().is_empty());

        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        let ok = build_extra_mob_mesh(id, [14.5, 64.0, -9.25], &anim, &mut verts, &mut idxs);
        assert!(ok, "build_extra_mob_mesh returned false for {kind:?} ({id})");
        if kind == ExtraMobKind::EnderDragon {
            // Ender Dragon wing membranes are 0-thickness double-sided quads (`ModelDragon.java:68-75`).
            assert_valid_mesh(&format!("{kind:?}"), &verts, &idxs);
        } else {
            assert_valid_box_mesh(&format!("{kind:?}"), &verts, &idxs);
        }

        // Verify hurt_flash tint propagates to every vertex.
        let hurt = PlayerAnimState {
            hurt_flash: true,
            ..anim
        };
        let mut hv = Vec::new();
        let mut hi = Vec::new();
        assert!(build_extra_mob_mesh(id, [0.0, 0.0, 0.0], &hurt, &mut hv, &mut hi));
        assert!(
            hv.iter().all(|v| v.color == HURT_FLASH_COLOR),
            "{kind:?}: hurt_flash did not tint all vertices"
        );
    }

    // Unknown mob ID returns false and leaves buffers untouched.
    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    assert!(!build_extra_mob_mesh(255, [0.0; 3], &anim, &mut verts, &mut idxs));
    assert!(verts.is_empty());
    assert!(idxs.is_empty());
}

#[test]
fn blaze_has_13_boxes_and_rods_orbit_over_time() {
    let mut v0 = Vec::new();
    let mut i0 = Vec::new();
    let mut v1 = Vec::new();
    let mut i1 = Vec::new();

    let a0 = PlayerAnimState {
        age_in_ticks: 0.0,
        ..Default::default()
    };
    let a1 = PlayerAnimState {
        age_in_ticks: 10.0,
        ..Default::default()
    };

    assert!(build_extra_mob_mesh(MOB_ID_BLAZE, [0.0; 3], &a0, &mut v0, &mut i0));
    assert!(build_extra_mob_mesh(MOB_ID_BLAZE, [0.0; 3], &a1, &mut v1, &mut i1));

    // 1 head + 12 orbiting rods = 13 boxes.
    assert_eq!(v0.len(), 13 * BOX_VERTEX_COUNT);
    assert_eq!(i0.len(), 13 * BOX_INDEX_COUNT);

    // Rod positions must move between ticks 0 and 10.
    let rod_delta: f32 = v0[BOX_VERTEX_COUNT..]
        .iter()
        .zip(&v1[BOX_VERTEX_COUNT..])
        .map(|(p, q)| (Vec3::from(p.pos) - Vec3::from(q.pos)).length())
        .sum();
    assert!(rod_delta > 1.0, "Blaze rods did not orbit: delta={rod_delta}");
}

#[test]
fn ghast_has_body_plus_9_tentacles_and_vanilla_scale() {
    let anim = PlayerAnimState {
        age_in_ticks: 20.0,
        ..Default::default()
    };
    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    assert!(build_extra_mob_mesh(MOB_ID_GHAST, [0.0, 64.0, 0.0], &anim, &mut verts, &mut idxs));
    assert_eq!(verts.len(), 10 * BOX_VERTEX_COUNT);
    assert_eq!(idxs.len(), 10 * BOX_INDEX_COUNT);

    // 16px body scaled by 4.5 = 4.5 blocks wide.
    let body = &verts[..BOX_VERTEX_COUNT];
    let min_x = body.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
    let max_x = body.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max);
    assert!((max_x - min_x - 4.5).abs() < 1e-3, "Ghast width was {}", max_x - min_x);
}

#[test]
fn silverfish_has_7_body_segments_plus_3_wings_and_undulates() {
    let mut v0 = Vec::new();
    let mut i0 = Vec::new();
    let mut v1 = Vec::new();
    let mut i1 = Vec::new();

    assert!(build_extra_mob_mesh(
        MOB_ID_SILVERFISH,
        [0.0; 3],
        &PlayerAnimState { age_in_ticks: 0.0, ..Default::default() },
        &mut v0,
        &mut i0,
    ));
    assert!(build_extra_mob_mesh(
        MOB_ID_SILVERFISH,
        [0.0; 3],
        &PlayerAnimState { age_in_ticks: 5.0, ..Default::default() },
        &mut v1,
        &mut i1,
    ));
    assert_eq!(v0.len(), 10 * BOX_VERTEX_COUNT);
    let diff: f32 = v0
        .iter()
        .zip(&v1)
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(diff > 0.5, "Silverfish segments did not undulate: diff={diff}");
}

#[test]
fn all_world_object_models_emit_valid_meshes_and_reject_unknown_ids() {
    let object_cases: &[(u8, &str, bool)] = &[
        (OBJ_ID_BOAT, "Boat", true),
        (OBJ_ID_DROPPED_ITEM, "DroppedItem", true),
        (OBJ_ID_MINECART, "Minecart", true),
        (OBJ_ID_PRIMED_TNT, "PrimedTNT", true),
        (OBJ_ID_ENDER_CRYSTAL, "EnderCrystal", true),
        (OBJ_ID_ARROW, "Arrow", false),
        (OBJ_ID_SNOWBALL, "Snowball", false),
        (OBJ_ID_EGG, "Egg", false),
        (OBJ_ID_FIREBALL, "Fireball", false),
        (OBJ_ID_SMALL_FIREBALL, "SmallFireball", false),
        (OBJ_ID_ENDER_PEARL, "EnderPearl", false),
        (OBJ_ID_WITHER_SKULL, "WitherSkull", true),
        (OBJ_ID_FALLING_BLOCK, "FallingBlock", true),
        (OBJ_ID_ITEM_FRAME, "ItemFrame", true),
        (OBJ_ID_ENDER_EYE, "EnderEye", false),
        (OBJ_ID_POTION, "Potion", false),
        (OBJ_ID_EXP_BOTTLE, "ExpBottle", false),
        (OBJ_ID_FIREWORK_ROCKET, "FireworkRocket", false),
        (OBJ_ID_LEASH_KNOT, "LeashKnot", true),
        (OBJ_ID_ARMOR_STAND, "ArmorStand", true),
        (OBJ_ID_FISHING_HOOK, "FishingHook", false),
    ];

    for &(obj_type, label, is_box_mesh) in object_cases {
        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        let ok = build_object_mesh(
            obj_type,
            [4.0, 65.0, -12.0],
            37.5,
            -15.0,
            23.0,
            &mut verts,
            &mut idxs,
        );
        assert!(ok, "build_object_mesh returned false for {label} ({obj_type})");
        if is_box_mesh {
            assert_valid_box_mesh(label, &verts, &idxs);
        } else {
            assert_valid_mesh(label, &verts, &idxs);
        }
    }

    // Boat = 5 planks, Minecart = 5 outer panels + 1 inner floor quad, ArmorStand = 10 parts.
    let count_boxes = |obj_type: u8| -> usize {
        let mut v = Vec::new();
        let mut i = Vec::new();
        assert!(build_object_mesh(obj_type, [0.0; 3], 0.0, 0.0, 0.0, &mut v, &mut i));
        v.len() / BOX_VERTEX_COUNT
    };
    assert_eq!(count_boxes(OBJ_ID_BOAT), 5);
    assert_eq!(count_boxes(OBJ_ID_ARMOR_STAND), 10);
    let mut mc_v = Vec::new();
    let mut mc_i = Vec::new();
    assert!(build_object_mesh(OBJ_ID_MINECART, [0.0; 3], 0.0, 0.0, 0.0, &mut mc_v, &mut mc_i));
    assert_eq!(mc_v.len(), 6 * BOX_VERTEX_COUNT);
    assert_eq!(mc_i.len(), 6 * BOX_INDEX_COUNT);

    // Primed TNT (`RenderTNTPrimed.java`): always uses pure white vertex colors (never red-tinted),
    // maps distinct per-face BlockAtlas UVs (`tnt_top`, `tnt_side`, `tnt_bottom`), and alternates
    // the vanilla white-flash overlay (`flash_alpha = 1.0` vs `0.0`) every 5 fuse ticks.
    let mut tnt_flash_v = Vec::new();
    let mut tnt_normal_v = Vec::new();
    let mut scratch_idx = Vec::new();
    let uv_top = [0.0, 0.0, 0.25, 0.25];
    let uv_side = [0.25, 0.0, 0.5, 0.25];
    let uv_bot = [0.5, 0.0, 0.75, 0.25];
    let flash_on = build_primed_tnt_block_mesh(
        [0.0; 3],
        0.0, // fuse = 80 -> (80 / 5) % 2 == 0 -> white flash ON
        uv_top,
        uv_side,
        uv_bot,
        &mut tnt_flash_v,
        &mut scratch_idx,
    );
    scratch_idx.clear();
    let flash_off = build_primed_tnt_block_mesh(
        [0.0; 3],
        5.0, // fuse = 75 -> (75 / 5) % 2 == 1 -> normal TNT block
        uv_top,
        uv_side,
        uv_bot,
        &mut tnt_normal_v,
        &mut scratch_idx,
    );
    assert_eq!(flash_on, 1.0);
    assert_eq!(flash_off, 0.0);
    assert!(tnt_flash_v.iter().all(|v| v.color == [1.0, 1.0, 1.0, 1.0]));
    assert!(tnt_normal_v.iter().all(|v| v.color == [1.0, 1.0, 1.0, 1.0]));
    // Top quad uses uv_top, bottom quad uses uv_bot, side quads use uv_side
    assert_eq!(tnt_normal_v[0].uv, [uv_top[0], uv_top[3]]);
    assert_eq!(tnt_normal_v[4].uv, [uv_bot[0], uv_bot[3]]);
    assert_eq!(tnt_normal_v[8].uv, [uv_side[0], uv_side[3]]);

    // Armor stand stone base plate rests cleanly at world_pos[1] + 0.0078125 (`-1.5078125F`).
    let mut stand_v = Vec::new();
    let mut stand_i = Vec::new();
    assert!(build_object_mesh(OBJ_ID_ARMOR_STAND, [0.0, 64.0, 0.0], 45.0, 0.0, 0.0, &mut stand_v, &mut stand_i));
    let stand_min_y = stand_v.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
    assert!((stand_min_y - (64.0 + 0.0078125)).abs() < 1e-4, "ArmorStand min_y={stand_min_y}");

    // Unknown object ID returns false without touching buffers.
    let mut v = Vec::new();
    let mut i = Vec::new();
    assert!(!build_object_mesh(254, [0.0; 3], 0.0, 0.0, 0.0, &mut v, &mut i));
    assert!(v.is_empty());
    assert!(i.is_empty());
}

#[test]
fn batch_appending_and_key_mob_and_object_animations() {
    // Batch append multiple extra mobs and world objects into shared buffers.
    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    let anim = PlayerAnimState {
        limb_swing: 4.0,
        limb_swing_amount: 0.7,
        age_in_ticks: 16.0,
        is_sneaking: true,
        ..Default::default()
    };

    assert!(build_extra_mob_mesh(MOB_ID_HORSE, [0.0, 64.0, 0.0], &anim, &mut verts, &mut idxs));
    let after_horse = verts.len();
    let after_horse_idx = idxs.len();
    assert!(build_extra_mob_mesh(MOB_ID_WITCH, [3.0, 64.0, 0.0], &anim, &mut verts, &mut idxs));
    assert!(build_extra_mob_mesh(MOB_ID_OCELOT, [6.0, 64.0, 0.0], &anim, &mut verts, &mut idxs));
    assert!(build_extra_mob_mesh(MOB_ID_WITHER, [9.0, 68.0, 0.0], &anim, &mut verts, &mut idxs));
    assert!(build_extra_mob_mesh(MOB_ID_GUARDIAN, [12.0, 64.0, 0.0], &anim, &mut verts, &mut idxs));
    assert!(build_extra_mob_mesh(MOB_ID_ENDER_DRAGON, [20.0, 80.0, 0.0], &anim, &mut verts, &mut idxs));
    assert!(build_object_mesh(OBJ_ID_BOAT, [-4.0, 63.0, 0.0], 90.0, 0.0, 12.0, &mut verts, &mut idxs));
    assert!(build_object_mesh(OBJ_ID_ARROW, [-2.0, 66.0, 2.0], 45.0, -25.0, 5.0, &mut verts, &mut idxs));

    assert_valid_mesh("BatchedExtraMobsAndObjects", &verts, &idxs);
    assert!(
        *idxs[after_horse_idx..].iter().min().unwrap() as usize >= after_horse,
        "second appended mesh indices must be offset past first mesh"
    );

    // Iron Golem attack slam raises arms differently than idle walk.
    let mut golem_idle_v = Vec::new();
    let mut golem_idle_i = Vec::new();
    let mut golem_slam_v = Vec::new();
    let mut golem_slam_i = Vec::new();
    assert!(build_extra_mob_mesh(
        MOB_ID_IRON_GOLEM,
        [0.0; 3],
        &PlayerAnimState::default(),
        &mut golem_idle_v,
        &mut golem_idle_i,
    ));
    assert!(build_extra_mob_mesh(
        MOB_ID_IRON_GOLEM,
        [0.0; 3],
        &PlayerAnimState { swing_progress: 0.3, ..Default::default() },
        &mut golem_slam_v,
        &mut golem_slam_i,
    ));
    let golem_delta: f32 = golem_idle_v
        .iter()
        .zip(&golem_slam_v)
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(golem_delta > 1.0, "Iron Golem slam should displace arms: {golem_delta}");

    // Bat wings flap across ticks.
    let mut bat0_v = Vec::new();
    let mut bat0_i = Vec::new();
    let mut bat1_v = Vec::new();
    let mut bat1_i = Vec::new();
    assert!(build_extra_mob_mesh(
        MOB_ID_BAT,
        [0.0; 3],
        &PlayerAnimState { age_in_ticks: 0.0, ..Default::default() },
        &mut bat0_v,
        &mut bat0_i,
    ));
    assert!(build_extra_mob_mesh(
        MOB_ID_BAT,
        [0.0; 3],
        &PlayerAnimState { age_in_ticks: 2.5, ..Default::default() },
        &mut bat1_v,
        &mut bat1_i,
    ));
    let bat_delta: f32 = bat0_v
        .iter()
        .zip(&bat1_v)
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(bat_delta > 0.5, "Bat wings should flap: {bat_delta}");

    // Dropped item bobs and rotates across ticks, and measures 0.25 blocks.
    let mut item0_v = Vec::new();
    let mut item0_i = Vec::new();
    let mut item1_v = Vec::new();
    let mut item1_i = Vec::new();
    assert!(build_object_mesh(OBJ_ID_DROPPED_ITEM, [0.0; 3], 0.0, 0.0, 0.0, &mut item0_v, &mut item0_i));
    assert!(build_object_mesh(OBJ_ID_DROPPED_ITEM, [0.0; 3], 0.0, 0.0, 15.0, &mut item1_v, &mut item1_i));
    let item_h = item0_v.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max)
        - item0_v.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
    assert!((item_h - 0.25).abs() < 1e-4, "DroppedItem height={item_h}");
    let item_delta: f32 = item0_v
        .iter()
        .zip(&item1_v)
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(item_delta > 0.2, "DroppedItem should bob/rotate: {item_delta}");

    // Arrow changes orientation with yaw and pitch.
    let mut arr0_v = Vec::new();
    let mut arr0_i = Vec::new();
    let mut arr1_v = Vec::new();
    let mut arr1_i = Vec::new();
    assert!(build_object_mesh(OBJ_ID_ARROW, [0.0; 3], 0.0, 0.0, 0.0, &mut arr0_v, &mut arr0_i));
    assert!(build_object_mesh(OBJ_ID_ARROW, [0.0; 3], 90.0, 35.0, 0.0, &mut arr1_v, &mut arr1_i));
    let arr_delta: f32 = arr0_v
        .iter()
        .zip(&arr1_v)
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(arr_delta > 1.0, "Arrow should orient with yaw/pitch: {arr_delta}");
}

#[test]
fn special_world_entity_builders_emit_valid_3d_geometry() {
    // 1. Painting: 2x1 painting facing South, front face has artwork UVs and +Z normal.
    let mut pv = Vec::new();
    let mut pi = Vec::new();
    let art_uv = [0.0, 0.0, 32.0 / 256.0, 16.0 / 256.0];
    build_painting_mesh([5.0, 66.0, 2.0], 0, 2.0, 1.0, art_uv, &mut pv, &mut pi);
    assert_eq!(pv.len(), 24);
    assert_eq!(pi.len(), 36);
    assert_valid_box_mesh("Painting2x1", &pv, &pi);
    assert!((Vec3::from(pv[0].normal) - Vec3::Z).length() < 1e-4);

    // 2. XP Orb: pulsing green-yellow billboard facing camera.
    let mut xv0 = Vec::new();
    let mut xi0 = Vec::new();
    let mut xv1 = Vec::new();
    let mut xi1 = Vec::new();
    build_xp_orb_mesh([1.0, 64.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 100, 0.0, &mut xv0, &mut xi0);
    build_xp_orb_mesh([1.0, 64.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 100, 3.0, &mut xv1, &mut xi1);
    assert_eq!(xv0.len(), 4);
    assert_eq!(xi0.len(), 6);
    assert_valid_mesh("XpOrb", &xv0, &xi0);
    assert_eq!(xv0[0].color[1], 1.0); // Always full green channel.
    assert_ne!(xv0[0].color[0], xv1[0].color[0]); // Red channel pulses over time.

    // 3. Lightning Bolt: deterministic jagged 128-block column with glowing core + aura.
    let mut lv = Vec::new();
    let mut li = Vec::new();
    build_lightning_bolt_mesh([10.0, 64.0, -10.0], 42, &mut lv, &mut li);
    assert_valid_mesh("LightningBolt", &lv, &li);
    let max_y = lv.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
    assert!((max_y - 192.0).abs() < 1e-4);

    // 4. Item Frame: 4 border strips + leather backdrop = 5 cuboids.
    let mut fv = Vec::new();
    let mut fi = Vec::new();
    build_item_frame_mesh([0.0, 65.0, 0.0], 2, &mut fv, &mut fi);
    assert_eq!(fv.len(), 5 * BOX_VERTEX_COUNT);
    assert_eq!(fi.len(), 5 * BOX_INDEX_COUNT);
    assert_valid_box_mesh("ItemFrame", &fv, &fi);

    // 5. Ender Crystal: base + bobbing rotating outer/middle glass + magenta core.
    let mut ev0 = Vec::new();
    let mut ei0 = Vec::new();
    let mut ev1 = Vec::new();
    let mut ei1 = Vec::new();
    build_ender_crystal_mesh([0.0, 70.0, 0.0], 0.0, &mut ev0, &mut ei0);
    build_ender_crystal_mesh([0.0, 70.0, 0.0], 12.0, &mut ev1, &mut ei1);
    assert_eq!(ev0.len(), 4 * BOX_VERTEX_COUNT);
    assert_valid_box_mesh("EnderCrystal", &ev0, &ei0);
    let crystal_move: f32 = ev0[BOX_VERTEX_COUNT..]
        .iter()
        .zip(&ev1[BOX_VERTEX_COUNT..])
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(crystal_move > 2.0, "Ender crystal should bob and spin: {crystal_move}");

    // 6. Falling Block: 1x1x1 cube with outward normals and directional shading.
    let mut bv = Vec::new();
    let mut bi = Vec::new();
    build_falling_block_mesh(
        [3.0, 68.0, -4.0],
        [0.0, 0.0, 0.25, 0.25],
        [0.25, 0.0, 0.5, 0.25],
        [0.5, 0.0, 0.75, 0.25],
        &mut bv,
        &mut bi,
    );
    assert_eq!(bv.len(), 24);
    assert_eq!(bi.len(), 36);
    assert_valid_box_mesh("FallingBlock", &bv, &bi);

    // 7. Public boss/guardian builders directly callable.
    let anim = PlayerAnimState::default();
    let mut boss_v = Vec::new();
    let mut boss_i = Vec::new();
    build_wither_mesh([0.0; 3], &anim, &mut boss_v, &mut boss_i);
    build_guardian_mesh([5.0, 0.0, 0.0], &anim, &mut boss_v, &mut boss_i);
    assert_valid_box_mesh("PublicWitherAndGuardian", &boss_v, &boss_i);
    build_ender_dragon_mesh([20.0, 10.0, 0.0], &anim, &mut boss_v, &mut boss_i);
    assert_valid_mesh("PublicBossAndGuardian", &boss_v, &boss_i);

    // 8. PrimedTNT with global tick (>80) wraps cleanly into 0..80 fuse instead of sticking at max swell.
    let mut tnt_early = Vec::new();
    let mut tnt_late = Vec::new();
    let mut tnt_idx = Vec::new();
    assert!(build_object_mesh(OBJ_ID_PRIMED_TNT, [0.0; 3], 0.0, 0.0, 8010.0, &mut tnt_early, &mut tnt_idx));
    tnt_idx.clear();
    assert!(build_object_mesh(OBJ_ID_PRIMED_TNT, [0.0; 3], 0.0, 0.0, 76.0, &mut tnt_late, &mut tnt_idx));
    let span_early = tnt_early.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max)
        - tnt_early.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
    let span_late = tnt_late.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max)
        - tnt_late.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
    assert!((span_early - 1.0).abs() < 1e-4, "early wrapped TNT should be 1.0 wide: {span_early}");
    assert!(
        (span_late - (1.0 + 0.5_f32.powi(4) * 0.3)).abs() < 1e-4,
        "near-detonation TNT (age=76, fuse=4, fuse+1=5) should match exact vanilla swell 1.01875: {span_late}"
    );
    // Primed TNT maps full [0..1]^2 tile UVs on every face.
    for quad in tnt_early.chunks_exact(4) {
        let u_min = quad.iter().map(|v| v.uv[0]).fold(f32::INFINITY, f32::min);
        let u_max = quad.iter().map(|v| v.uv[0]).fold(f32::NEG_INFINITY, f32::max);
        let v_min = quad.iter().map(|v| v.uv[1]).fold(f32::INFINITY, f32::min);
        let v_max = quad.iter().map(|v| v.uv[1]).fold(f32::NEG_INFINITY, f32::max);
        assert_eq!((u_min, u_max, v_min, v_max), (0.0, 1.0, 0.0, 1.0));
    }

    // 9. Falling block emits unit [1, 1, 1, 1] vertex color on all faces (no double shading).
    assert!(bv.iter().all(|v| v.color == DEFAULT_COLOR));

    // 10. EnderCrystal bedrock base plate has full vanilla 2x size (1.5 x 0.5 x 1.5 blocks),
    // exact vanilla Y placement `[posY - 1.0, posY - 0.5]`, and outward normals on all 4 boxes
    // so `GL_CULL_FACE` (`GL_BACK`) culls interior glass back-faces cleanly.
    let base_slice = &ev0[..BOX_VERTEX_COUNT];
    let base_w = base_slice.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max)
        - base_slice.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
    let base_min_y = base_slice.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
    let base_max_y = base_slice.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
    let base_h = base_max_y - base_min_y;
    assert!((base_w - 1.5).abs() < 1e-4, "EnderCrystal base width={base_w}");
    assert!((base_h - 0.5).abs() < 1e-4, "EnderCrystal base height={base_h}");
    assert!((base_min_y - 69.0).abs() < 1e-4, "EnderCrystal base min_y={base_min_y}");
    assert!((base_max_y - 69.5).abs() < 1e-4, "EnderCrystal base max_y={base_max_y}");
    for box_idx in 0..4 {
        let slice = &ev0[box_idx * BOX_VERTEX_COUNT..(box_idx + 1) * BOX_VERTEX_COUNT];
        let center = slice.iter().fold(Vec3::ZERO, |acc, v| acc + Vec3::from(v.pos))
            / (BOX_VERTEX_COUNT as f32);
        for (v_i, v) in slice.iter().enumerate() {
            let n = Vec3::from(v.normal);
            let outward = (Vec3::from(v.pos) - center).dot(n);
            assert!(
                outward > 0.0,
                "EnderCrystal box {box_idx} vert {v_i} normal must point outward (dot={outward})"
            );
        }
    }

    // 11. Painting motive helper supports all 26 vanilla motives (Kebab 1x1 -> DonkeyKong 4x3).
    let mut dk_v = Vec::new();
    let mut dk_i = Vec::new();
    build_painting_mesh_for_motive([0.0, 64.0, 0.0], "DonkeyKong", 0, &mut dk_v, &mut dk_i);
    assert_valid_mesh("PaintingDonkeyKong", &dk_v, &dk_i);
    let dk_w = dk_v.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max)
        - dk_v.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
    let dk_h = dk_v.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max)
        - dk_v.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
    assert!((dk_w - 4.0).abs() < 1e-4 && (dk_h - 3.0).abs() < 1e-4);

    // 12. Iron Golem extends right arm when hold_rose_tick > 0.
    let mut ig0_v = Vec::new();
    let mut ig0_i = Vec::new();
    let mut ig1_v = Vec::new();
    let mut ig1_i = Vec::new();
    build_iron_golem_mesh_with_rose_ex([0.0; 3], &anim, 0, 0.0, &mut ig0_v, &mut ig0_i);
    build_iron_golem_mesh_with_rose_ex([0.0; 3], &anim, 35, 0.0, &mut ig1_v, &mut ig1_i);
    let ig_arm_delta: f32 = ig0_v[6 * BOX_VERTEX_COUNT..7 * BOX_VERTEX_COUNT]
        .iter()
        .zip(&ig1_v[6 * BOX_VERTEX_COUNT..7 * BOX_VERTEX_COUNT])
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(ig_arm_delta > 4.0, "Iron Golem rose arm delta={ig_arm_delta}");

    // 13. ArmorStand posed helper respects Euler rotations & flags.
    let pose = crate::map_and_banner::ArmorStandPose {
        is_small: true,
        has_arms: true,
        no_base_plate: true,
        head: [25.0, -30.0, 10.0],
        ..Default::default()
    };
    let mut as_v = Vec::new();
    let mut as_i = Vec::new();
    build_armor_stand_mesh_posed([0.0, 64.0, 0.0], &pose, &mut as_v, &mut as_i);
    assert_eq!(as_v.len(), 9 * BOX_VERTEX_COUNT);
    assert_valid_box_mesh("ArmorStandPosed", &as_v, &as_i);

    // 14. Guardian pivots around `y = 0` (`ModelGuardian.java:19-24`) when pitching on head_rx.
    let mut g0_v = Vec::new();
    let mut g0_i = Vec::new();
    let mut g1_v = Vec::new();
    let mut g1_i = Vec::new();
    build_guardian_mesh([0.0, 64.0, 0.0], &anim, &mut g0_v, &mut g0_i);
    build_guardian_mesh(
        [0.0, 64.0, 0.0],
        &PlayerAnimState { head_pitch_deg: 45.0, ..anim },
        &mut g1_v,
        &mut g1_i,
    );
    let g0_cy = g0_v[..BOX_VERTEX_COUNT].iter().map(|v| v.pos[1]).sum::<f32>() / 24.0;
    let g1_cy = g1_v[..BOX_VERTEX_COUNT].iter().map(|v| v.pos[1]).sum::<f32>() / 24.0;
    assert!(
        (g1_cy - g0_cy).abs() > 0.1,
        "Guardian body pitched around y=0 should swing with head_pitch_deg: g0={g0_cy}, g1={g1_cy}"
    );
}

#[test]
fn s0e_throwable_sprites_billboards_wither_skull_and_fish_line_match_1_8_9() {
    // Exact RenderManager.java:164-172 sprite & scale mapping (including Eye of Ender 72 & Fireworks 76).
    let expected: &[(i8, &str, f32, i16)] = &[
        (61, "snowball", 0.5, 332),
        (62, "egg", 0.5, 344),
        (63, "fireball", 2.0, 385),
        (64, "fireball", 0.5, 385),
        (65, "ender_pearl", 0.5, 368),
        (72, "ender_eye", 0.5, 381),
        (73, "potion_bottle_splash", 0.5, 373),
        (75, "experience_bottle", 0.5, 384),
        (76, "fireworks", 0.5, 401),
    ];
    for &(id, sprite, scale, item_id) in expected {
        assert_eq!(s0e_object_item_sprite(id), Some(sprite), "sprite mismatch for {id}");
        assert_eq!(s0e_object_sprite_scale(id), Some(scale), "scale mismatch for {id}");
        assert_eq!(s0e_object_item_id(id), Some(item_id), "item id mismatch for {id}");

        let mut verts = Vec::new();
        let mut idxs = Vec::new();
        let ok = build_object_billboard_mesh(
            id,
            [2.0, 65.0, -4.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.125, 0.25, 0.1875, 0.3125],
            DEFAULT_COLOR,
            &mut verts,
            &mut idxs,
        );
        assert!(ok, "billboard failed for obj_type {id}");
        assert_eq!(verts.len(), 4);
        assert_eq!(idxs.len(), 6);
        assert_valid_mesh(&format!("Billboard_{id}"), &verts, &idxs);

        // Width must equal exact vanilla scale (2.0 for LargeFireball 63, 0.5 for all others).
        let width = verts.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max)
            - verts.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
        assert!((width - scale).abs() < 1e-5, "obj {id} width={width} != {scale}");
        // Camera-facing CCW normal must point +Z (right x up).
        assert!((Vec3::from(verts[0].normal) - Vec3::Z).length() < 1e-5);
    }

    // Non-sprite entities return None / false without mutating buffers.
    assert_eq!(s0e_object_item_sprite(60), None);
    assert_eq!(s0e_object_item_sprite(66), None);
    assert_eq!(s0e_object_item_sprite(1), None);
    let mut empty_v = Vec::new();
    let mut empty_i = Vec::new();
    assert!(!build_object_billboard_mesh(
        66,
        [0.0; 3],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0, 1.0],
        DEFAULT_COLOR,
        &mut empty_v,
        &mut empty_i,
    ));
    assert!(empty_v.is_empty() && empty_i.is_empty());

    // WitherSkull (66) is a real 8x8x8 ModelSkeletonHead cuboid with outward CCW normals.
    let mut ws_v = Vec::new();
    let mut ws_i = Vec::new();
    assert!(build_object_mesh(OBJ_ID_WITHER_SKULL, [0.0, 64.0, 0.0], 45.0, -15.0, 0.0, &mut ws_v, &mut ws_i));
    assert_eq!(ws_v.len(), BOX_VERTEX_COUNT);
    assert_eq!(ws_i.len(), BOX_INDEX_COUNT);
    assert_valid_box_mesh("WitherSkullModelSkeletonHead", &ws_v, &ws_i);

    // RenderFish bobber billboard (90) uses particles.png [0.0625, 0.125, 0.125, 0.1875] and 0.5 scale.
    let mut fb_v = Vec::new();
    let mut fb_i = Vec::new();
    build_fishing_hook_billboard_mesh([1.0, 62.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], &mut fb_v, &mut fb_i);
    assert_eq!(fb_v.len(), 4);
    assert_eq!(fb_i.len(), 6);
    assert_valid_mesh("FishingBobberBillboard", &fb_v, &fb_i);
    assert!((fb_v[0].uv[0] - 0.0625).abs() < 1e-6 && (fb_v[0].uv[1] - 0.1875).abs() < 1e-6);

    // RenderFish 16-segment parabolic fishing line.
    let mut fl_v = Vec::new();
    let mut fl_i = Vec::new();
    build_fishing_line_mesh([0.0, 65.5, 0.0], [5.0, 62.0, 3.0], [0.0, 66.0, 0.0], &mut fl_v, &mut fl_i);
    assert_eq!(fl_v.len(), 16 * 4);
    assert_eq!(fl_i.len(), 16 * 6);
    assert_valid_mesh("FishingLine", &fl_v, &fl_i);
}

#[test]
fn minecart_exact_vanilla_dimensions_and_concealed_side_model_5_floor() {
    let mut v = Vec::new();
    let mut i = Vec::new();
    assert!(build_object_mesh(OBJ_ID_MINECART, [0.0, 10.0, 0.0], 0.0, 0.0, 0.0, &mut v, &mut i));
    assert_eq!(v.len(), 6 * BOX_VERTEX_COUNT);
    assert_eq!(i.len(), 6 * BOX_INDEX_COUNT);

    // Outer tub dimensions: 20x10x16 px = 1.25 x 0.625 x 1.0 blocks (`sideModels[0..5]`),
    // and `sideModels[5]` 3D floor box (18x14x1 px, pivot y=4.1, rotate_x=-PI/2) spans
    // y_model [3.1..4.1], strictly inside the outer bottom slab y_model [3.0..5.0].
    let mut min_p = Vec3::splat(f32::INFINITY);
    let mut max_p = Vec3::splat(f32::NEG_INFINITY);
    for vert in &v[..5 * BOX_VERTEX_COUNT] {
        let p = Vec3::from(vert.pos);
        min_p = min_p.min(p);
        max_p = max_p.max(p);
    }
    assert!(((max_p.x - min_p.x) - 20.0 * MODEL_SCALE).abs() < 1e-4);
    assert!(((max_p.z - min_p.z) - 16.0 * MODEL_SCALE).abs() < 1e-4);
    assert!((min_p.y - (10.0 + 0.0625)).abs() < 1e-4);
    assert!((max_p.y - (10.0 + 0.6875)).abs() < 1e-4);

    // sideModels[5] 3D floor box (18x14x1 px) sits inside y_model [3.1..4.1], strictly above
    // outer underside (y_model = 5.0) and strictly below iron floor top (y_model = 3.0).
    let bottom_box = &v[..BOX_VERTEX_COUNT];
    let bottom_min_y = bottom_box.iter().map(|bv| bv.pos[1]).fold(f32::INFINITY, f32::min);
    let floor_box = &v[5 * BOX_VERTEX_COUNT..];
    let floor_min_y = floor_box.iter().map(|fv| fv.pos[1]).fold(f32::INFINITY, f32::min);
    let floor_max_y = floor_box.iter().map(|fv| fv.pos[1]).fold(f32::NEG_INFINITY, f32::max);
    let iron_floor_y = 10.0 + 0.375 - 3.0 * MODEL_SCALE;
    assert!((floor_min_y - (10.0 + 0.375 - 4.1 * MODEL_SCALE)).abs() < 1e-4);
    assert!((floor_max_y - (10.0 + 0.375 - 3.1 * MODEL_SCALE)).abs() < 1e-4);
    assert!(
        floor_min_y > bottom_min_y,
        "inner_floor sideModels[5] must stay above outer bottom underside: inner={floor_min_y} vs bottom={bottom_min_y}"
    );
    assert!(
        floor_max_y < iron_floor_y,
        "legacy dirt floor sideModels[5] must sit below iron floor: {} vs {}",
        floor_max_y,
        iron_floor_y
    );
}

#[test]
fn minecart_inner_floor_never_extends_below_outer_bottom_underside() {
    for yaw in [0.0_f32, 45.0, 90.0, 180.0, 270.0] {
        let mut v = Vec::new();
        let mut i = Vec::new();
        build_minecart_mesh_with_hit([3.5, 64.0, -7.25], yaw, 0.0, 0.0, 0.0, 1.0, &mut v, &mut i);
        assert_eq!(v.len(), 6 * BOX_VERTEX_COUNT);
        assert_valid_box_mesh("Minecart", &v, &i);

        let bottom_min_y = v[..BOX_VERTEX_COUNT]
            .iter()
            .map(|vert| vert.pos[1])
            .fold(f32::INFINITY, f32::min);
        let inner_floor_min_y = v[5 * BOX_VERTEX_COUNT..]
            .iter()
            .map(|vert| vert.pos[1])
            .fold(f32::INFINITY, f32::min);

        assert!(
            inner_floor_min_y > bottom_min_y + 0.05,
            "yaw={yaw}: sideModels[5] vertex poked below outer bottom floor (inner_min_y={inner_floor_min_y}, bottom_min_y={bottom_min_y})"
        );
    }
}

#[test]
fn rabbit_jump_completion_curve_drives_hop_pose() {
    let anim = PlayerAnimState::default();
    let mut v0 = Vec::new();
    let mut v_mid = Vec::new();
    let mut v1 = Vec::new();
    let mut i0 = Vec::new();
    let mut i_mid = Vec::new();
    let mut i1 = Vec::new();

    build_rabbit_mesh_with_jump([0.0, 64.0, 0.0], &anim, false, 0.0, 0.0, &mut v0, &mut i0);
    build_rabbit_mesh_with_jump([0.0, 64.0, 0.0], &anim, false, 0.5, 0.0, &mut v_mid, &mut i_mid);
    build_rabbit_mesh_with_jump([0.0, 64.0, 0.0], &anim, false, 1.0, 0.0, &mut v1, &mut i1);

    assert_valid_box_mesh("RabbitJump0", &v0, &i0);
    assert_valid_box_mesh("RabbitJumpMid", &v_mid, &i_mid);
    assert_valid_box_mesh("RabbitJump1", &v1, &i1);

    // sin(0) == sin(PI) == 0 -> start and landing poses match within floating-point epsilon.
    let end_diff: f32 = v0
        .iter()
        .zip(&v1)
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(end_diff < 1e-4, "jump_completion 0.0 vs 1.0 should match: diff={end_diff}");

    // Mid-jump (hop = 1.0) strongly extends feet, thighs, and arms (cuboids 0..4 and 5..7).
    let mid_diff: f32 = v0[..4 * BOX_VERTEX_COUNT]
        .iter()
        .zip(&v_mid[..4 * BOX_VERTEX_COUNT])
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(mid_diff > 5.0, "jump_completion=0.5 should extend rabbit hind legs: {mid_diff}");
}

#[test]
fn ocelot_full_state_priority_sprinting_gallop_and_flat_tail() {
    let moving = PlayerAnimState {
        limb_swing: 1.5,
        limb_swing_amount: 0.9,
        ..Default::default()
    };
    let sneaking = PlayerAnimState {
        is_sneaking: true,
        ..moving
    };

    // Priority: sneak (0) overrides sprint (2) and sit (3).
    let mut v_sneak_only = Vec::new();
    let mut v_sneak_all = Vec::new();
    let mut idx = Vec::new();
    build_ocelot_mesh_full([0.0; 3], &sneaking, false, false, false, false, 0.0, &mut v_sneak_only, &mut idx);
    idx.clear();
    build_ocelot_mesh_full([0.0; 3], &sneaking, true, true, false, false, 0.0, &mut v_sneak_all, &mut idx);
    assert_eq!(v_sneak_only, v_sneak_all, "sneak (state 0) must take priority over sprint & sit");

    // Priority: sprint (2) overrides sit (3) when not sneaking.
    let mut v_sprint_only = Vec::new();
    let mut v_sprint_and_sit = Vec::new();
    let mut v_sit_only = Vec::new();
    let mut v_walk = Vec::new();
    idx.clear();
    build_ocelot_mesh_full([0.0; 3], &moving, false, true, false, false, 0.0, &mut v_sprint_only, &mut idx);
    idx.clear();
    build_ocelot_mesh_full([0.0; 3], &moving, true, true, false, false, 0.0, &mut v_sprint_and_sit, &mut idx);
    assert_eq!(v_sprint_only, v_sprint_and_sit, "sprint (state 2) must take priority over sit");

    idx.clear();
    build_ocelot_mesh_full([0.0; 3], &moving, true, false, false, false, 0.0, &mut v_sit_only, &mut idx);
    idx.clear();
    build_ocelot_mesh_full([0.0; 3], &moving, false, false, false, false, 0.0, &mut v_walk, &mut idx);
    assert_valid_box_mesh("OcelotSprint", &v_sprint_only, &idx);
    assert_ne!(v_sprint_only, v_sit_only);
    assert_ne!(v_sprint_only, v_walk);

    // Sprint gallop legs (cuboids 7..11: back_left, back_right, front_left, front_right) differ from walk!
    let leg_delta: f32 = v_sprint_only[7 * BOX_VERTEX_COUNT..]
        .iter()
        .zip(&v_walk[7 * BOX_VERTEX_COUNT..])
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(leg_delta > 2.0, "sprint gallop leg phase (+0.3) should differ from walk: {leg_delta}");
}

#[test]
fn horse_tail_swishing_lifts_and_wags_all_three_tail_segments() {
    let anim0 = PlayerAnimState {
        age_in_ticks: 0.0, // cos(0) = +1.0
        ..Default::default()
    };
    let anim1 = PlayerAnimState {
        age_in_ticks: PI / 0.7, // cos(PI) = -1.0
        ..Default::default()
    };
    let idle_flags = HorseVisualFlags::default();
    assert!(!idle_flags.tail_swishing);
    let swish_flags = HorseVisualFlags {
        tail_swishing: true,
        ..Default::default()
    };

    let mut v_idle = Vec::new();
    let mut v_swish0 = Vec::new();
    let mut v_swish1 = Vec::new();
    let mut i_idle = Vec::new();
    let mut i_swish0 = Vec::new();
    let mut i_swish1 = Vec::new();

    build_horse_mesh_with_flags([0.0, 64.0, 0.0], &anim0, &idle_flags, &mut v_idle, &mut i_idle);
    build_horse_mesh_with_flags([0.0, 64.0, 0.0], &anim0, &swish_flags, &mut v_swish0, &mut i_swish0);
    build_horse_mesh_with_flags([0.0, 64.0, 0.0], &anim1, &swish_flags, &mut v_swish1, &mut i_swish1);
    assert_valid_box_mesh("HorseTailSwish", &v_swish0, &i_swish0);

    // Parts 13, 14, 15 (after 12 leg boxes + 1 body box) are tail_base, tail_middle, tail_tip.
    let tail_range = 13 * BOX_VERTEX_COUNT..16 * BOX_VERTEX_COUNT;
    let cx_idle = v_idle[tail_range.clone()].iter().map(|v| v.pos[0]).sum::<f32>() / (3.0 * 24.0);
    let cx_0 = v_swish0[tail_range.clone()].iter().map(|v| v.pos[0]).sum::<f32>() / (3.0 * 24.0);
    let cx_1 = v_swish1[tail_range].iter().map(|v| v.pos[0]).sum::<f32>() / (3.0 * 24.0);
    assert!(cx_idle.abs() < 1e-4, "idle horse tail should be centered: {cx_idle}");
    assert!(cx_0 * cx_1 < -0.01, "swishing tail should wag across opposite X sides: cx0={cx_0}, cx1={cx_1}");
}

#[test]
fn bat_with_death_tips_90_degrees_while_preserving_hover_and_hang() {
    let anim = PlayerAnimState {
        age_in_ticks: 10.0,
        ..Default::default()
    };
    let mut v_ex = Vec::new();
    let mut v_alive = Vec::new();
    let mut v_dead = Vec::new();
    let mut i_ex = Vec::new();
    let mut i_alive = Vec::new();
    let mut i_dead = Vec::new();

    build_bat_mesh_ex([0.0, 64.0, 0.0], &anim, false, &mut v_ex, &mut i_ex);
    build_bat_mesh_with_death([0.0, 64.0, 0.0], &anim, false, 0.0, &mut v_alive, &mut i_alive);
    build_bat_mesh_with_death([0.0, 64.0, 0.0], &anim, false, 20.0, &mut v_dead, &mut i_dead);

    assert_eq!(v_ex, v_alive);
    assert_valid_box_mesh("BatDead", &v_dead, &i_dead);
    let delta: f32 = v_alive
        .iter()
        .zip(&v_dead)
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(delta > 10.0, "dead bat must tip 90°: delta={delta}");
}

#[test]
fn guardian_full_spikes_tail_and_world_eye_tracking() {
    let anim = PlayerAnimState::default(); // facing South (+Z), head_yaw = 0, body_yaw = 0
    let pos = [0.0, 64.0, 0.0];

    // 1. Spikes extended (1.0) vs retracted (0.0): spine boxes are indices 5..17.
    let mut v_ret = Vec::new();
    let mut v_ext = Vec::new();
    let mut i_ret = Vec::new();
    let mut i_ext = Vec::new();
    build_guardian_mesh_full(pos, &anim, false, 0.0, 0.0, None, 0.0, &mut v_ret, &mut i_ret);
    build_guardian_mesh_full(pos, &anim, false, 0.0, 1.0, None, 0.0, &mut v_ext, &mut i_ext);
    assert_valid_box_mesh("GuardianFullExtended", &v_ext, &i_ext);

    let span_x = |verts: &[EntityVertex]| -> f32 {
        let lo = verts.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
        let hi = verts.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max);
        hi - lo
    };
    let spine_slice = 5 * BOX_VERTEX_COUNT..17 * BOX_VERTEX_COUNT;
    assert!(
        span_x(&v_ext[spine_slice.clone()]) > span_x(&v_ret[spine_slice]) + 0.4,
        "extended guardian spikes must protrude further than retracted spikes"
    );

    // 2. Tail swings to opposite X sides for tail_anim = +PI/2 vs -PI/2 (cuboids 18..22).
    let mut v_tl = Vec::new();
    let mut v_tr = Vec::new();
    let mut idx = Vec::new();
    build_guardian_mesh_full(pos, &anim, false, FRAC_PI_2, 1.0, None, 0.0, &mut v_tl, &mut idx);
    idx.clear();
    build_guardian_mesh_full(pos, &anim, false, -FRAC_PI_2, 1.0, None, 0.0, &mut v_tr, &mut idx);
    let tail_slice = 18 * BOX_VERTEX_COUNT..;
    let tcx_l = v_tl[tail_slice.clone()].iter().map(|v| v.pos[0]).sum::<f32>();
    let tcx_r = v_tr[tail_slice].iter().map(|v| v.pos[0]).sum::<f32>();
    assert!(tcx_l * tcx_r < -1.0, "guardian tail should swing to opposite sides: {tcx_l} vs {tcx_r}");

    // 3. Eye box (index 17) tracks world target vertically (Y) and horizontally (X).
    let eye_slice = 17 * BOX_VERTEX_COUNT..18 * BOX_VERTEX_COUNT;
    let mut v_up_east = Vec::new();
    let mut v_down_west = Vec::new();
    idx.clear();
    build_guardian_mesh_full(
        pos,
        &anim,
        false,
        0.0,
        1.0,
        Some([5.0, 68.0, 0.0]), // above & East (+X)
        0.0,
        &mut v_up_east,
        &mut idx,
    );
    idx.clear();
    build_guardian_mesh_full(
        pos,
        &anim,
        false,
        0.0,
        1.0,
        Some([-5.0, 60.0, 0.0]), // below & West (-X)
        0.0,
        &mut v_down_west,
        &mut idx,
    );
    let eye_c = |verts: &[EntityVertex]| -> Vec3 {
        verts[eye_slice.clone()].iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>()
            / (BOX_VERTEX_COUNT as f32)
    };
    let c_ue = eye_c(&v_up_east);
    let c_dw = eye_c(&v_down_west);
    // Vertical difference = 1.0 px = 0.0625 blocks (eye higher when target is above).
    assert!(
        ((c_ue.y - c_dw.y) - MODEL_SCALE).abs() < 1e-4,
        "guardian eye vertical shift should be 1px (0.0625): {}",
        c_ue.y - c_dw.y
    );
    // Horizontal difference = +2px vs -2px = +4px = 0.25 blocks toward +X (East).
    assert!(
        ((c_ue.x - c_dw.x) - 4.0 * MODEL_SCALE).abs() < 1e-4,
        "guardian eye horizontal shift should be 4px (0.25): {}",
        c_ue.x - c_dw.x
    );
}

#[test]
fn iron_golem_ex_applies_render_walk_sway_while_idle_stays_upright() {
    let idle = PlayerAnimState::default();
    let mut v_model = Vec::new();
    let mut v_ex_idle = Vec::new();
    let mut idx = Vec::new();
    build_iron_golem_mesh_internal([0.0, 64.0, 0.0], &idle, 0, 0.0, false, &mut v_model, &mut idx);
    idx.clear();
    build_iron_golem_mesh_with_rose_ex([0.0, 64.0, 0.0], &idle, 0, 0.0, &mut v_ex_idle, &mut idx);
    assert_eq!(v_model, v_ex_idle);

    // At limb_swing = 0.5 (phase = 6.5 -> wave = -1.0 -> -6.5°) vs limb_swing = 7.0 (phase = 13.0 -> +6.5°).
    let walk_neg = PlayerAnimState {
        limb_swing: 0.5,
        limb_swing_amount: 0.8,
        ..Default::default()
    };
    let walk_pos = PlayerAnimState {
        limb_swing: 7.0,
        limb_swing_amount: 0.8,
        ..Default::default()
    };
    assert!((iron_golem_walk_sway_deg(&walk_neg) - (-6.5)).abs() < 1e-4);
    assert!((iron_golem_walk_sway_deg(&walk_pos) - 6.5).abs() < 1e-4);

    let mut v_neg = Vec::new();
    let mut v_pos = Vec::new();
    let mut i_neg = Vec::new();
    let mut i_pos = Vec::new();
    build_iron_golem_mesh_with_rose_ex([0.0, 64.0, 0.0], &walk_neg, 0, 0.0, &mut v_neg, &mut i_neg);
    build_iron_golem_mesh_with_rose_ex([0.0, 64.0, 0.0], &walk_pos, 0, 0.0, &mut v_pos, &mut i_pos);
    assert_valid_box_mesh("IronGolemWalkSway", &v_neg, &i_neg);

    // Head (first 24 verts) sways symmetrically to opposite X sides by ~2.5 * sin(6.5°) ≈ ±0.28 blocks.
    let hx_neg = v_neg[..BOX_VERTEX_COUNT].iter().map(|v| v.pos[0]).sum::<f32>() / 24.0;
    let hx_pos = v_pos[..BOX_VERTEX_COUNT].iter().map(|v| v.pos[0]).sum::<f32>() / 24.0;
    assert!(hx_neg * hx_pos < -0.04, "Iron Golem head should sway symmetrically: {hx_neg} vs {hx_pos}");
    assert!((hx_neg + hx_pos).abs() < 1e-3, "Iron Golem sway should be symmetric: {hx_neg} vs {hx_pos}");
}

#[test]
fn blaze_rods_match_vanilla_1_8_9_bytecode_90_deg_ring_spacing() {
    let mut v = Vec::new();
    let mut i = Vec::new();
    build_blaze_mesh([0.0, 64.0, 0.0], &PlayerAnimState::default(), &mut v, &mut i);
    // Upper 4 rods (boxes 1..5) at age=0 sit at exact 90° (`FRAC_PI_2`) intervals around radius 9px (0.5625).
    let rod_min_x = v[BOX_VERTEX_COUNT..5 * BOX_VERTEX_COUNT]
        .iter()
        .map(|vert| vert.pos[0])
        .fold(f32::INFINITY, f32::min);
    let rod_max_x = v[BOX_VERTEX_COUNT..5 * BOX_VERTEX_COUNT]
        .iter()
        .map(|vert| vert.pos[0])
        .fold(f32::NEG_INFINITY, f32::max);
    let rod_min_z = v[BOX_VERTEX_COUNT..5 * BOX_VERTEX_COUNT]
        .iter()
        .map(|vert| vert.pos[2])
        .fold(f32::INFINITY, f32::min);
    let rod_max_z = v[BOX_VERTEX_COUNT..5 * BOX_VERTEX_COUNT]
        .iter()
        .map(|vert| vert.pos[2])
        .fold(f32::NEG_INFINITY, f32::max);
    assert!((rod_max_x - rod_min_x - (18.0 + 2.0) * MODEL_SCALE).abs() < 1e-3);
    assert!((rod_max_z - rod_min_z - (18.0 + 2.0) * MODEL_SCALE).abs() < 1e-3);
}

#[test]
fn witch_ex_entity_id_nose_twitch_holding_item_nose_lift_and_death_tip() {
    let anim = PlayerAnimState {
        age_in_ticks: 25.0,
        ..Default::default()
    };
    let mut v_id0 = Vec::new();
    let mut v_id7 = Vec::new();
    let mut v_hold = Vec::new();
    let mut v_dead = Vec::new();
    let mut idx = Vec::new();

    build_witch_mesh_ex([0.0, 64.0, 0.0], &anim, false, 10, 0.0, &mut v_id0, &mut idx);
    idx.clear();
    build_witch_mesh_ex([0.0, 64.0, 0.0], &anim, false, 17, 0.0, &mut v_id7, &mut idx);
    idx.clear();
    build_witch_mesh_ex([0.0, 64.0, 0.0], &anim, true, 17, 0.0, &mut v_hold, &mut idx);
    assert_valid_box_mesh("WitchHolding", &v_hold, &idx);
    idx.clear();
    build_witch_mesh_ex([0.0, 64.0, 0.0], &anim, false, 17, 20.0, &mut v_dead, &mut idx);
    assert_valid_box_mesh("WitchDead", &v_dead, &idx);

    // Nose is box index 1, wart is box index 2.
    let nose_slice = BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT;
    let wart_slice = 2 * BOX_VERTEX_COUNT..3 * BOX_VERTEX_COUNT;
    assert_ne!(
        v_id0[nose_slice.clone()],
        v_id7[nose_slice.clone()],
        "different entity_id % 10 must produce distinct nose twitch"
    );

    // Holding item lifts nose & child wart noticeably (rotate_x = -0.9, offset [0, +3, -1.5] px).
    let hold_nose_delta: f32 = v_id7[nose_slice]
        .iter()
        .zip(&v_hold[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT])
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    let hold_wart_delta: f32 = v_id7[wart_slice]
        .iter()
        .zip(&v_hold[2 * BOX_VERTEX_COUNT..3 * BOX_VERTEX_COUNT])
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(hold_nose_delta > 2.0, "holding item must lift witch nose: {hold_nose_delta}");
    assert!(hold_wart_delta > 2.0, "holding item must carry nose wart: {hold_wart_delta}");

    // Death tips witch 90° sideways.
    let alive_max_y = v_id7.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
    let dead_max_y = v_dead.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
    assert!(dead_max_y < alive_max_y - 1.2, "dead witch should lie flat: {dead_max_y} vs {alive_max_y}");
}

#[test]
fn wave9_fishing_anchors_falling_anvil_hopper_spawner_tnt_cart_and_arrow_shake() {
    // 1. Fishing rod tip 1st-person & 3rd-person anchors (`RenderFish.java:48-69`)
    let fp_stand = compute_fishing_rod_tip_first_person([0.0, 64.0, 0.0], 0.0, 0.0, 0.0, 1.62);
    assert!((fp_stand[0] - (-0.36)).abs() < 1e-5);
    assert!((fp_stand[1] - (64.0 + 1.62 + 0.03)).abs() < 1e-5);
    assert!((fp_stand[2] - 0.35).abs() < 1e-5);

    let fp_sneak = compute_fishing_rod_tip_first_person([0.0, 64.0, 0.0], 0.0, 0.0, 0.0, 1.54);
    assert!((fp_stand[1] - fp_sneak[1] - 0.08).abs() < 1e-5);

    let fp_yaw90 = compute_fishing_rod_tip_first_person([0.0, 64.0, 0.0], 90.0, 0.0, 0.0, 1.62);
    assert!((fp_yaw90[0] - (-0.35)).abs() < 1e-5, "yaw=90 forward (-X) should carry +0.35: {fp_yaw90:?}");
    assert!((fp_yaw90[2] - (-0.36)).abs() < 1e-5, "yaw=90 right (-Z) should carry -0.36: {fp_yaw90:?}");

    let fp_swing = compute_fishing_rod_tip_first_person([0.0, 64.0, 0.0], 0.0, 0.0, 0.25, 1.62);
    assert!(
        (Vec3::from(fp_swing) - Vec3::from(fp_stand)).length() > 0.2,
        "cast swing must move 1st-person rod tip: stand={fp_stand:?}, swing={fp_swing:?}"
    );

    let tp_stand = compute_fishing_rod_tip_third_person([0.0, 64.0, 0.0], 0.0, 1.62, false);
    assert!((tp_stand[0] - (-0.35)).abs() < 1e-5);
    assert!((tp_stand[1] - (64.0 + 1.62 - 0.45)).abs() < 1e-5);
    assert!((tp_stand[2] - 0.80).abs() < 1e-5);

    let tp_sneak = compute_fishing_rod_tip_third_person([0.0, 64.0, 0.0], 0.0, 1.54, true);
    assert!((tp_sneak[1] - (64.0 + 1.54 - 0.45 - 0.1875)).abs() < 1e-5);

    // 2. Falling Anvil 4-cuboid geometry + facing rotation + 6-face Falling Block UVs & tints
    let uv_top = [0.5, 0.5, 0.75, 0.75];
    let uv_base = [0.0, 0.0, 0.25, 0.25];
    let mut av_s = Vec::new();
    let mut ai_s = Vec::new();
    append_falling_anvil_mesh([5.5, 64.0, 5.5], 0, uv_top, uv_base, &mut av_s, &mut ai_s);
    assert_eq!(av_s.len(), 4 * BOX_VERTEX_COUNT);
    assert_eq!(ai_s.len(), 4 * BOX_INDEX_COUNT);
    let span_x_s = av_s.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max)
        - av_s.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
    let span_z_s = av_s.iter().map(|v| v.pos[2]).fold(f32::NEG_INFINITY, f32::max)
        - av_s.iter().map(|v| v.pos[2]).fold(f32::INFINITY, f32::min);
    assert!(span_z_s > span_x_s + 0.1, "South-facing anvil long axis is Z: x={span_x_s}, z={span_z_s}");
    assert!(av_s.iter().any(|v| v.uv[0] >= 0.5), "top anvil cuboid must sample uv_top");

    let mut av_w = Vec::new();
    let mut ai_w = Vec::new();
    append_falling_anvil_mesh([5.5, 64.0, 5.5], 1, uv_top, uv_base, &mut av_w, &mut ai_w);
    let span_x_w = av_w.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max)
        - av_w.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
    let span_z_w = av_w.iter().map(|v| v.pos[2]).fold(f32::NEG_INFINITY, f32::max)
        - av_w.iter().map(|v| v.pos[2]).fold(f32::INFINITY, f32::min);
    assert!(span_x_w > span_z_w + 0.1, "West-facing anvil long axis is X: x={span_x_w}, z={span_z_w}");

    let distinct_uvs = HeldBlockFaceUvs {
        top: [0.0, 0.0, 0.1, 0.1],
        bottom: [0.1, 0.0, 0.2, 0.1],
        south: [0.2, 0.0, 0.3, 0.1],
        north: [0.3, 0.0, 0.4, 0.1],
        east: [0.4, 0.0, 0.5, 0.1],
        west: [0.5, 0.0, 0.6, 0.1],
    };
    let tints = [
        [0.5, 0.8, 0.3],
        [1.0, 1.0, 1.0],
        [0.9, 0.9, 0.9],
        [0.8, 0.8, 0.8],
        [0.7, 0.7, 0.7],
        [0.6, 0.6, 0.6],
    ];
    let mut fbv = Vec::new();
    let mut fbi = Vec::new();
    build_falling_block_mesh_ex([0.5, 64.0, 0.5], &distinct_uvs, tints, &mut fbv, &mut fbi);
    assert_eq!(fbv.len(), 24);
    assert!((fbv[0].color[1] - 0.8).abs() < 1e-6, "top face must carry grass biome tint");
    assert!((fbv[12].uv[0] - 0.3).abs() < 1e-6, "north face must use distinct north UV");
    assert!((fbv[20].uv[0] - 0.5).abs() < 1e-6, "west face must use distinct west UV");

    // 3. Hopper Minecart 7-cuboid recessed geometry, Spawner mini-mob & TNT Minecart swell
    let mut hv = Vec::new();
    let mut hi = Vec::new();
    build_minecart_display_block_mesh_scaled(
        [0.0, 64.0, 0.0],
        0.0,
        0.0,
        154,
        1,
        1.0,
        &distinct_uvs,
        &mut hv,
        &mut hi,
    );
    assert_eq!(hv.len(), 7 * BOX_VERTEX_COUNT, "Hopper must emit 7 cuboids matching hopper_down.json");
    assert_eq!(hi.len(), 7 * BOX_INDEX_COUNT);
    // Exact 4:2:1 Hopper taper: bowl floor (16px) > mid funnel (8px) > bottom spout (4px)!
    let span_z = |slice: &[EntityVertex]| -> f32 {
        slice.iter().map(|v| v.pos[2]).fold(f32::NEG_INFINITY, f32::max)
            - slice.iter().map(|v| v.pos[2]).fold(f32::INFINITY, f32::min)
    };
    let bowl_w = span_z(&hv[0..BOX_VERTEX_COUNT]);
    let mid_w = span_z(&hv[5 * BOX_VERTEX_COUNT..6 * BOX_VERTEX_COUNT]);
    let spout_w = span_z(&hv[6 * BOX_VERTEX_COUNT..7 * BOX_VERTEX_COUNT]);
    assert!(
        (bowl_w - 0.75).abs() < 1e-4 && (mid_w - 0.375).abs() < 1e-4 && (spout_w - 0.1875).abs() < 1e-4,
        "Hopper must taper 0.75 -> 0.375 -> 0.1875: bowl={bowl_w}, mid={mid_w}, spout={spout_w}"
    );

    let mut smv0 = Vec::new();
    let mut smi0 = Vec::new();
    let mut smv1 = Vec::new();
    let mut smi1 = Vec::new();
    let tex0 = build_minecart_spawner_mini_mob_mesh([0.0, 64.0, 0.0], 0.0, 0.0, 6, 90, 0.0, 0.0, &mut smv0, &mut smi0);
    let tex1 = build_minecart_spawner_mini_mob_mesh([0.0, 64.0, 0.0], 0.0, 0.0, 6, 90, 15.0, 6.0, &mut smv1, &mut smi1);
    assert_eq!(tex0, crate::mobs::MobTextureKey::Pig);
    assert_eq!(tex1, crate::mobs::MobTextureKey::Pig);
    assert!(!smv0.is_empty());
    assert_ne!(smv0, smv1, "Spawner Minecart mini-mob must rotate smoothly with mob_rotation");

    assert_eq!(tnt_minecart_swell_scale(-1, 0.0), 1.0);
    assert_eq!(tnt_minecart_swell_scale(20, 0.0), 1.0);
    assert_eq!(tnt_minecart_swell_scale(9, 0.0), 1.0);
    let swell_mid = tnt_minecart_swell_scale(4, 0.0);
    let swell_end = tnt_minecart_swell_scale(0, 1.0);
    assert!(swell_mid > 1.0 && swell_mid < 1.3, "expected mid swell in (1.0, 1.3), got {swell_mid}");
    assert!((swell_end - 1.3).abs() < 1e-5, "expected max TNT cart swell 1.3, got {swell_end}");

    // 4. Arrow impact twang/shake rotation (`RenderArrow.java:39-43`)
    let mut arr0_v = Vec::new();
    let mut arr0_i = Vec::new();
    let mut arr_shake_v = Vec::new();
    let mut arr_shake_i = Vec::new();
    build_arrow_mesh_with_shake([0.0, 64.0, 0.0], 0.0, 0.0, 0.0, &mut arr0_v, &mut arr0_i);
    build_arrow_mesh_with_shake([0.0, 64.0, 0.0], 0.0, 0.0, 5.5, &mut arr_shake_v, &mut arr_shake_i);
    assert_eq!(arr0_v.len(), arr_shake_v.len());
    let shake_delta: f32 = arr0_v
        .iter()
        .zip(&arr_shake_v)
        .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
        .sum();
    assert!(shake_delta > 0.2, "arrow shake > 0 must visibly rotate arrow shaft: {shake_delta}");
}

#[test]
fn lightning_bolt_emits_exact_4_passes_main_trunk_and_2_side_branches() {
    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    build_lightning_bolt_mesh([10.0, 64.0, -10.0], 12345, &mut verts, &mut idxs);
    // 4 concentric passes × (8 trunk segments + 3 branch-1 + 3 branch-2 = 14 segments) × 4 quads = 224 quads.
    assert_eq!(verts.len(), 4 * 14 * 4 * 4);
    assert_eq!(idxs.len(), 4 * 14 * 4 * 6);
    assert_valid_mesh("LightningBoltVanilla1to1", &verts, &idxs);
    let min_y = verts.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
    let max_y = verts.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
    assert!((min_y - 64.0).abs() < 1e-4);
    assert!((max_y - 192.0).abs() < 1e-4);
    assert!(verts.iter().all(|v| v.color == [0.45, 0.45, 0.5, 0.3]));

    // Determinism check across identical boltVertex seed.
    let mut verts2 = Vec::new();
    let mut idxs2 = Vec::new();
    build_lightning_bolt_mesh([10.0, 64.0, -10.0], 12345, &mut verts2, &mut idxs2);
    assert_eq!(verts, verts2);
}
