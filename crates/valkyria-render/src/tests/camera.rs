use super::*;

#[test]
fn frustum_culling_accepts_front_and_rejects_behind_or_side() {
    let cam = Camera {
        pos: DVec3::new(0.0, 64.0, 0.0),
        yaw: -std::f32::consts::FRAC_PI_2, // Looking along -Z
        pitch: 0.0,
        fov_deg: 80.0,
    };
    let vp = cam.view_proj(16.0 / 9.0, 512.0);
    let frustum = Frustum::from_view_proj(vp);

    // Chunk directly in front (-Z)
    assert!(frustum.intersects_aabb(Vec3::new(-8.0, 0.0, -48.0), Vec3::new(8.0, 256.0, -32.0)));
    // Chunk containing the camera itself
    assert!(frustum.intersects_aabb(Vec3::new(-16.0, 0.0, -16.0), Vec3::new(16.0, 256.0, 16.0)));
    // Chunk completely behind camera (+Z)
    assert!(!frustum.intersects_aabb(Vec3::new(-8.0, 0.0, 32.0), Vec3::new(8.0, 256.0, 48.0)));
    // Chunk far off to the right (+X, outside FOV)
    assert!(!frustum.intersects_aabb(
        Vec3::new(200.0, 0.0, -24.0),
        Vec3::new(216.0, 256.0, -8.0)
    ));
    // Chunk beyond far plane
    assert!(!frustum.intersects_aabb(
        Vec3::new(-8.0, 0.0, -700.0),
        Vec3::new(8.0, 256.0, -684.0)
    ));
}

#[test]
fn mc_teleport_converts_cardinal_yaws_and_pitch() {
    let mut cam = Camera {
        pos: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        fov_deg: 80.0,
    };

    // 0 deg = South (+Z)
    cam.apply_mc_teleport(10.0, 70.0, -5.0, 0.0, 0.0);
    assert_eq!(cam.pos, DVec3::new(10.0, 70.0, -5.0));
    let f = cam.forward();
    assert!(f.z > 0.99 && f.x.abs() < 1e-4 && f.y.abs() < 1e-4);

    // 90 deg = West (-X)
    cam.apply_mc_teleport(0.0, 64.0, 0.0, 90.0, 0.0);
    let f = cam.forward();
    assert!(f.x < -0.99 && f.z.abs() < 1e-4);

    // 180 deg = North (-Z), pitch +45 deg (looking down)
    cam.apply_mc_teleport(0.0, 64.0, 0.0, 180.0, 45.0);
    let f = cam.forward();
    assert!(f.z < -0.65 && f.y < -0.65);

    // Round-trip conversion helper
    let (yr, pr) = mc_yaw_pitch_to_camera(135.0, -22.5);
    let (yd, pd) = camera_to_mc_yaw_pitch(yr, pr);
    assert!((yd - 135.0).abs() < 1e-4);
    assert!((pd - (-22.5)).abs() < 1e-4);
}

#[test]
fn selection_box_lines_has_12_edges_and_exact_189_bounds() {
    let block = BlockPos::new(10, 64, -5);
    let verts = build_selection_box_lines(block);
    assert_eq!(verts.len(), 24);

    let min_x = verts.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
    let max_x = verts.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max);
    let min_y = verts.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
    let max_y = verts.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
    let min_z = verts.iter().map(|v| v.pos[2]).fold(f32::INFINITY, f32::min);
    let max_z = verts.iter().map(|v| v.pos[2]).fold(f32::NEG_INFINITY, f32::max);

    assert!((min_x - 9.998).abs() < 1e-5);
    assert!((max_x - 11.002).abs() < 1e-5);
    assert!((min_y - 63.998).abs() < 1e-5);
    assert!((max_y - 65.002).abs() < 1e-5);
    assert!((min_z - (-5.002)).abs() < 1e-5);
    assert!((max_z - (-3.998)).abs() < 1e-5);

    for edge in verts.chunks_exact(2) {
        assert_eq!(edge[0].color, [0.0, 0.0, 0.0, 0.4]);
        assert_eq!(edge[1].color, [0.0, 0.0, 0.0, 0.4]);
        let len = Vec3::from(edge[0].pos).distance(Vec3::from(edge[1].pos));
        assert!((len - 1.004).abs() < 1e-4, "edge length {len} != 1.004");
    }
}

#[test]
fn camera_billboard_basis_is_orthonormal_and_faces_camera() {
    let cam = Camera {
        pos: DVec3::new(0.0, 70.0, 0.0),
        yaw: 0.7,
        pitch: -0.35,
        fov_deg: 80.0,
    };
    let fwd = cam.forward();
    let right = cam.right();
    let up = cam.up();
    assert!((right.length() - 1.0).abs() < 1e-5);
    assert!((up.length() - 1.0).abs() < 1e-5);
    assert!(right.dot(up).abs() < 1e-5);
    assert!(right.dot(fwd).abs() < 1e-5);
    assert!((right.cross(up) - (-fwd)).length() < 1e-5);
}

#[test]
fn paper_doll_ortho_preserves_ccw_front_winding_and_wgpu_depth_order() {
    let ortho = build_paper_doll_ortho(1280.0, 720.0, 500.0, 360.0, 60.0);

    // Feet at (0, 0, 0) map to exact screen anchor with depth 0.5 in wgpu [0, 1].
    let feet = ortho.project_point3(Vec3::ZERO);
    assert!((feet.x - (2.0 * 500.0 / 1280.0 - 1.0)).abs() < 1e-5);
    assert!((feet.y - (1.0 - 2.0 * 360.0 / 720.0)).abs() < 1e-5);
    assert!((feet.z - 0.5).abs() < 1e-5);

    // Head top (+Y) maps strictly above feet (+NDC Y).
    let head_top = ortho.project_point3(Vec3::new(0.0, 1.875, 0.0));
    assert!(head_top.y > feet.y);

    // Front face (+Z) maps to strictly smaller wgpu depth than back face (-Z), both in (0, 1).
    let front = ortho.project_point3(Vec3::new(0.0, 1.6, 0.234));
    let back = ortho.project_point3(Vec3::new(0.0, 1.6, -0.234));
    assert!(front.z > 0.0 && front.z < back.z && back.z < 1.0);

    // Outward CCW front-face quad (+Z normal) stays strictly CCW (positive 2D signed area),
    // while back-face quad (-Z normal) is CW (negative 2D signed area -> culled by Face::Back).
    let q0 = ortho.project_point3(Vec3::new(0.25, 1.8, 0.234));
    let q1 = ortho.project_point3(Vec3::new(-0.25, 1.8, 0.234));
    let q2 = ortho.project_point3(Vec3::new(-0.25, 1.4, 0.234));
    let front_area_2x = (q1.x - q0.x) * (q2.y - q0.y) - (q1.y - q0.y) * (q2.x - q0.x);
    assert!(
        front_area_2x > 0.0,
        "front face must stay CCW in screen space, got 2x area = {front_area_2x}"
    );

    let b0 = ortho.project_point3(Vec3::new(-0.25, 1.8, -0.234));
    let b1 = ortho.project_point3(Vec3::new(0.25, 1.8, -0.234));
    let b2 = ortho.project_point3(Vec3::new(0.25, 1.4, -0.234));
    let back_area_2x = (b1.x - b0.x) * (b2.y - b0.y) - (b1.y - b0.y) * (b2.x - b0.x);
    assert!(
        back_area_2x < 0.0,
        "back face must be CW so Face::Back culls it, got 2x area = {back_area_2x}"
    );
}

#[test]
fn gui_3d_book_projection_centers_at_target_px_and_orders_perspective_depth() {
    let extras = FrameExtras::default();
    assert!(extras.gui_3d_book.is_none());

    let proj = build_gui_3d_book_proj(1280.0, 720.0, 420.0, 210.0, 2.0);
    let origin = proj * Vec4::new(0.0, 0.0, 0.0, 1.0);
    let origin_ndc = origin.truncate() / origin.w;
    let expected_cx = 2.0 * 420.0 / 1280.0 - 1.0;
    let expected_cy = 1.0 - 2.0 * 210.0 / 720.0;
    assert!((origin_ndc.x - expected_cx).abs() < 1e-5);
    assert!((origin_ndc.y - expected_cy).abs() < 1e-5);
    assert!(origin_ndc.z > 0.0 && origin_ndc.z < 1.0);

    // Front point (+Z) has smaller depth (< origin) and slightly larger perspective scale than back point (-Z)
    let front = proj * Vec4::new(0.25, 0.0, 0.3, 1.0);
    let back = proj * Vec4::new(0.25, 0.0, -0.3, 1.0);
    let front_ndc = front.truncate() / front.w;
    let back_ndc = back.truncate() / back.w;
    assert!(front_ndc.z < origin_ndc.z && origin_ndc.z < back_ndc.z);
    assert!(front_ndc.x - origin_ndc.x > back_ndc.x - origin_ndc.x);
}

#[test]
fn pass3_mouse_filter_189_vanilla_smoothing() {
    // Exact vanilla `MouseFilter.java:3-25` arithmetic check:
    // step1: target=10, remaining=0, last=0 -> diff=10 -> var3=5 -> last=0+(5-0)*0.5=2.5 ->
    //        sign match & var3(5) > last(2.5) -> var3=2.5 -> remaining=2.5 -> returns 2.5
    let mut f = MouseFilter189::default();
    let step1 = f.smooth(10.0, 0.5);
    assert!((step1 - 2.5).abs() < 1e-5, "step1={step1}");
    // step2: target=10, remaining=2.5, last=2.5 -> diff=7.5 -> var3=3.75 ->
    //        last=2.5+(3.75-2.5)*0.5=3.125 -> sign match & 3.75 > 3.125 -> returns 3.125
    let step2 = f.smooth(0.0, 0.5);
    assert!((step2 - 3.125).abs() < 1e-5, "step2={step2}");
    f.reset();
    assert_eq!(f.smooth(0.0, 0.5), 0.0);
}
