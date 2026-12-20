//! Main-menu panorama cube mesh, projection, and fullscreen crop UV helpers.

use glam::{Mat4, Vec3};
use valkyria_particles::ParticleVertex;

/// Builds the 6 inward-facing cube faces (`24` vertices, `36` indices) for the vanilla 1.8.9
/// `GuiMainMenu` panorama skybox (`panorama_0.png`..`panorama_5.png`, `GuiMainMenu.java:286-318`).
///
/// Face order: `0 = Front (-Z)`, `1 = Right (+X)`, `2 = Back (+Z)`, `3 = Left (-X)`,
/// `4 = Top (+Y)`, `5 = Bottom (-Y)`.
pub fn build_main_menu_panorama_mesh() -> ([ParticleVertex; 24], [u32; 36]) {
    const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
    // Each face: [TL (0,0), TR (1,0), BR (1,1), BL (0,1)] matching `GuiMainMenu.drawPanorama`.
    let face_corners: [[[f32; 3]; 4]; 6] = [
        // 0: panorama_0 (-Z front)
        [[-1.0, 1.0, -1.0], [1.0, 1.0, -1.0], [1.0, -1.0, -1.0], [-1.0, -1.0, -1.0]],
        // 1: panorama_1 (+X right)
        [[1.0, 1.0, -1.0], [1.0, 1.0, 1.0], [1.0, -1.0, 1.0], [1.0, -1.0, -1.0]],
        // 2: panorama_2 (+Z back)
        [[1.0, 1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, -1.0, 1.0], [1.0, -1.0, 1.0]],
        // 3: panorama_3 (-X left)
        [[-1.0, 1.0, 1.0], [-1.0, 1.0, -1.0], [-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0]],
        // 4: panorama_4 (+Y top)
        [[-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0]],
        // 5: panorama_5 (-Y bottom)
        [[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]],
    ];
    let uvs: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

    let mut verts = [ParticleVertex {
        pos: [0.0; 3],
        uv: [0.0; 2],
        color: WHITE,
    }; 24];
    let mut indices = [0u32; 36];

    for (face_idx, corners) in face_corners.iter().enumerate() {
        let vbase = face_idx * 4;
        for c in 0..4 {
            verts[vbase + c] = ParticleVertex {
                pos: corners[c],
                uv: uvs[c],
                color: WHITE,
            };
        }
        let ibase = face_idx * 6;
        let b = vbase as u32;
        indices[ibase] = b;
        indices[ibase + 1] = b + 2;
        indices[ibase + 2] = b + 1;
        indices[ibase + 3] = b;
        indices[ibase + 4] = b + 3;
        indices[ibase + 5] = b + 2;
    }

    (verts, indices)
}

/// Computes the exact vanilla 1.8.9 `GuiMainMenu.drawPanorama` view-projection matrix
/// (`Project.gluPerspective(120.0F, aspect, 0.05F, 10.0F)`, `pitch = sin(timer / 400) * 25 + 20 deg`,
/// `yaw = timer * 0.1 deg`, `GuiMainMenu.java:274, 294-295`).
pub fn build_main_menu_panorama_view_proj(timer_ticks: f32, aspect: f32) -> Mat4 {
    let t = if timer_ticks.is_finite() { timer_ticks } else { 0.0 };
    let aspect_safe = if aspect.is_finite() && aspect > 0.1 {
        aspect
    } else {
        1.0
    };
    let pitch = ((t / 400.0).sin() * 25.0 + 20.0).to_radians();
    let yaw = (t * 0.1).to_radians();
    let forward = Vec3::new(
        yaw.sin() * pitch.cos(),
        -pitch.sin(),
        -yaw.cos() * pitch.cos(),
    )
    .normalize_or(Vec3::NEG_Z);
    let view = Mat4::look_to_rh(Vec3::ZERO, forward, Vec3::Y);
    let proj = Mat4::perspective_rh(120.0_f32.to_radians(), aspect_safe, 0.05, 10.0);
    proj * view
}

/// Computes exact vanilla 1.8.9 `GuiMainMenu.renderSkybox` fullscreen crop half-extents `[half_u, half_v]`
/// (`GuiMainMenu.java:389-391`: `f = 120 / max(w, h)`, `half_u = w * f / 256`, `half_v = h * f / 256`).
#[inline]
pub fn compute_main_menu_panorama_crop_uv(width: u32, height: u32) -> [f32; 2] {
    let w = width.max(1) as f32;
    let h = height.max(1) as f32;
    let f = if w > h { 120.0 / w } else { 120.0 / h };
    [(w * f) / 256.0, (h * f) / 256.0]
}
