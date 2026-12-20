//! View-space arm and item meshes, hand camera, fire, water and block overlays.

use super::GpuState;
use crate::camera::{CameraUniform, build_fp_camera_matrices};
use crate::gpu_buffers::FpOverlayTex;
use crate::types::FrameExtras;
use glam::{Mat4, Vec3};
use valkyria_assets::BlockAtlas;
use valkyria_models::EntityVertex;

pub(super) struct FirstPersonFrame {
    pub(super) fp_extra_index_count: u32,
    pub(super) fp_index_count: u32,
    pub(super) fp_visible_indices: Option<Vec<u32>>,
    pub(super) vk_fp_cam_uniform: Option<CameraUniform>,
    pub(super) vk_fp_overlay_cam_uniform: Option<CameraUniform>,
}

/// The shared translucent entity pipeline is two-sided. For a held item the
/// far side must not blend over the near side. Use the actual hand projection
/// for winding, preserving the original index order and the full source mesh.
fn front_facing_hand_indices(
    vertices: &[EntityVertex],
    indices: &[u32],
    projection: Mat4,
) -> Vec<u32> {
    let mut visible = Vec::with_capacity(indices.len());
    for tri in indices.chunks_exact(3) {
        let [a, b, c] = [tri[0], tri[1], tri[2]].map(|index| {
            let p = projection * Vec3::from_array(vertices[index as usize].pos).extend(1.0);
            Vec3::new(p.x, p.y, p.w)
        });
        // Signed area in homogeneous clip coordinates, including near-plane crossings.
        if a.dot(b.cross(c)) > 0.0 {
            visible.extend_from_slice(tri);
        }
    }
    visible
}

#[test]
fn first_person_translucent_preserves_layers_and_source_indices() {
    let vertex = |pos| EntityVertex {
        pos, normal: [0.0, 0.0, 1.0], uv: [0.0; 2], color: [1.0; 4],
    };
    let verts = [
        vertex([-0.5, 0.5, -1.0]), vertex([-0.5, -0.5, -1.0]), vertex([0.5, -0.5, -1.0]),
        vertex([-0.3, 0.3, -1.2]), vertex([-0.3, -0.3, -1.2]), vertex([0.3, -0.3, -1.2]),
    ];
    let indices = [0, 1, 2, 2, 1, 0, 5, 4, 3, 3, 4, 5];
    let (proj, _) = build_fp_camera_matrices(70.0, 1.5, None);
    assert_eq!(front_facing_hand_indices(&verts, &indices, proj), [0, 1, 2, 3, 4, 5]);
    let flipped = proj * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    assert_eq!(front_facing_hand_indices(&verts, &indices, flipped), [2, 1, 0, 5, 4, 3]);
    assert_eq!(indices.len(), 12);
    let mut extras = FrameExtras::default();
    extras.first_person_translucent = true;
    extras.clear_for_reuse();
    assert!(!extras.first_person_translucent);
}

impl GpuState {
    pub(super) fn prepare_first_person(
        &mut self,
        frame_extras: &FrameExtras,
        atlas: &BlockAtlas,
        aspect: f32,
        camera: &CameraUniform,
        use_vk_fast: bool,
    ) -> FirstPersonFrame {
        let fp_extra_index_count = self.pack_hand_extras(frame_extras, use_vk_fast);
        self.pack_hand_overlays(frame_extras, atlas, use_vk_fast);
        let entity_lm_v = camera.camera_pos[3];
        let [_, _, sun_brightness, entity_lm_u] = camera.fog_params;
        let fog_color = camera.fog_color;
        // The hand and screen overlays share lighting, but only the hand inherits camera motion.
        let view_uniform = |projection: Mat4| {
            CameraUniform::new(
                projection.to_cols_array_2d(),
                [0.0, 0.0, 0.0, entity_lm_v],
                [1000.0, 2000.0, sun_brightness, entity_lm_u],
                [fog_color[0], fog_color[1], fog_color[2], 0.0],
            )
        };
        let has_fp_primary =
            !frame_extras.first_person_verts.is_empty() && !frame_extras.first_person_indices.is_empty();
        let mut fp_visible_indices = None;
        let mut vk_fp_cam_uniform: Option<CameraUniform> = None;
        let mut vk_fp_overlay_cam_uniform: Option<CameraUniform> = None;
        if has_fp_primary || fp_extra_index_count > 0 || !self.fp_overlay_cmds_scratch.is_empty() {
            let fp_fov = frame_extras
                .first_person_fov_deg
                .unwrap_or(if frame_extras.first_person_underwater {
                    60.0
                } else {
                    70.0
                });
            let (fp_hand_proj, fp_overlay_proj) = build_fp_camera_matrices(
                fp_fov,
                aspect,
                frame_extras.hand_fx_matrix.or(frame_extras.view_fx_matrix),
            );
            if has_fp_primary && frame_extras.first_person_translucent {
                fp_visible_indices = Some(front_facing_hand_indices(
                    &frame_extras.first_person_verts,
                    &frame_extras.first_person_indices,
                    fp_hand_proj,
                ));
            }
            if has_fp_primary || fp_extra_index_count > 0 {
                let fp_uniform = view_uniform(fp_hand_proj);
                vk_fp_cam_uniform = Some(fp_uniform);
                if !use_vk_fast {
                    let bytes = bytemuck::bytes_of(&fp_uniform);
                    if self.last_fp_cam_bytes.as_slice() != bytes {
                        self.queue.write_buffer(&self.fp_camera_buf, 0, bytes);
                        self.last_fp_cam_bytes.clear();
                        self.last_fp_cam_bytes.extend_from_slice(bytes);
                    }
                }
            }
            if !self.fp_overlay_cmds_scratch.is_empty() {
                // Exact vanilla 1.8.9 `EntityRenderer.java:651-673`: `renderOverlays` runs AFTER
                // popping `hurtCameraEffect` and `setupViewBobbing`, so Suffocation, Underwater,
                // and First-Person Fire never inherit bobbing / hurt tilt / nausea `view_fx_matrix`.
                let fp_overlay_uniform = view_uniform(fp_overlay_proj);
                vk_fp_overlay_cam_uniform = Some(fp_overlay_uniform);
                if !use_vk_fast {
                    let bytes = bytemuck::bytes_of(&fp_overlay_uniform);
                    if self.last_fp_overlay_cam_bytes.as_slice() != bytes {
                        self.queue.write_buffer(&self.fp_overlay_cam_buf, 0, bytes);
                        self.last_fp_overlay_cam_bytes.clear();
                        self.last_fp_overlay_cam_bytes.extend_from_slice(bytes);
                    }
                }
            }
        }
        let fp_index_count = if has_fp_primary {
            let indices = fp_visible_indices.as_deref().unwrap_or(&frame_extras.first_person_indices);
            if !use_vk_fast && !indices.is_empty() {
                self.buffers.fp.write(
                    &self.device,
                    &self.queue,
                    &frame_extras.first_person_verts,
                    indices,
                );
            }
            indices.len() as u32
        } else {
            0
        };
        FirstPersonFrame {
            fp_extra_index_count,
            fp_index_count,
            fp_visible_indices,
            vk_fp_cam_uniform,
            vk_fp_overlay_cam_uniform,
        }
    }

    fn pack_hand_extras(&mut self, frame_extras: &FrameExtras, use_vk_fast: bool) -> u32 {
        // Upload Pass 5 (View-space First-Person Right Arm / Held Item / FilledMap) if present
        self.fp_extra_packed_verts.clear();
        self.fp_extra_packed_indices.clear();
        self.fp_extra_draw_cmds.clear();
        for (tex, verts, indices) in &frame_extras.first_person_extra_batches {
            if verts.is_empty() || indices.is_empty() {
                continue;
            }
            let base_v = self.fp_extra_packed_verts.len() as u32;
            let start_i = self.fp_extra_packed_indices.len() as u32;
            self.fp_extra_packed_verts.extend_from_slice(verts);
            self.fp_extra_packed_indices.extend(indices.iter().map(|&i| i + base_v));
            let end_i = self.fp_extra_packed_indices.len() as u32;
            self.fp_extra_draw_cmds.push((*tex, start_i..end_i));
        }
        if !self.fp_extra_draw_cmds.is_empty() {
            if !use_vk_fast {
                self.buffers.fp_extra.write(
                    &self.device,
                    &self.queue,
                    &self.fp_extra_packed_verts,
                    &self.fp_extra_packed_indices,
                );
            }
            self.fp_extra_packed_indices.len() as u32
        } else {
            0
        }
    }

    fn pack_hand_overlays(&mut self, frame_extras: &FrameExtras, atlas: &BlockAtlas, use_vk_fast: bool) {
        // Build Pass 5 3D First-Person Overlays (`ItemRenderer.renderOverlays`: Suffocate, Underwater, Fire)
        self.fp_overlay_verts_scratch.clear();
        self.fp_overlay_indices_scratch.clear();
        self.fp_overlay_cmds_scratch.clear();

        if let Some([u0, v0, u1, v1]) = frame_extras.first_person_suffocate_uv {
            let base = self.fp_overlay_verts_scratch.len() as u32;
            let i_start = self.fp_overlay_indices_scratch.len() as u32;
            let col = [0.1_f32, 0.1, 0.1, 1.0];
            let n = [0.0, 0.0, 1.0];
            self.fp_overlay_verts_scratch.extend_from_slice(&[
                EntityVertex {
                    pos: [-1.0, -1.0, -0.5],
                    uv: [u1, v1],
                    normal: n,
                    color: col,
                },
                EntityVertex {
                    pos: [1.0, -1.0, -0.5],
                    uv: [u0, v1],
                    normal: n,
                    color: col,
                },
                EntityVertex {
                    pos: [1.0, 1.0, -0.5],
                    uv: [u0, v0],
                    normal: n,
                    color: col,
                },
                EntityVertex {
                    pos: [-1.0, 1.0, -0.5],
                    uv: [u1, v0],
                    normal: n,
                    color: col,
                },
            ]);
            self.fp_overlay_indices_scratch
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            self.fp_overlay_cmds_scratch.push((
                FpOverlayTex::Atlas,
                i_start..self.fp_overlay_indices_scratch.len() as u32,
            ));
        }
        if frame_extras.first_person_underwater {
            let b = if frame_extras.first_person_brightness > 0.0 {
                frame_extras.first_person_brightness.clamp(0.0, 1.0)
            } else {
                1.0
            };
            let u_off = -frame_extras.first_person_cam_yaw_pitch[0] / 64.0;
            let v_off = frame_extras.first_person_cam_yaw_pitch[1] / 64.0;
            let base = self.fp_overlay_verts_scratch.len() as u32;
            let i_start = self.fp_overlay_indices_scratch.len() as u32;
            let col = [b, b, b, 0.5];
            let n = [0.0, 0.0, 1.0];
            self.fp_overlay_verts_scratch.extend_from_slice(&[
                EntityVertex {
                    pos: [-1.0, -1.0, -0.5],
                    uv: [4.0 + u_off, 4.0 + v_off],
                    normal: n,
                    color: col,
                },
                EntityVertex {
                    pos: [1.0, -1.0, -0.5],
                    uv: [0.0 + u_off, 4.0 + v_off],
                    normal: n,
                    color: col,
                },
                EntityVertex {
                    pos: [1.0, 1.0, -0.5],
                    uv: [0.0 + u_off, 0.0 + v_off],
                    normal: n,
                    color: col,
                },
                EntityVertex {
                    pos: [-1.0, 1.0, -0.5],
                    uv: [4.0 + u_off, 0.0 + v_off],
                    normal: n,
                    color: col,
                },
            ]);
            self.fp_overlay_indices_scratch
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            self.fp_overlay_cmds_scratch.push((
                FpOverlayTex::Underwater,
                i_start..self.fp_overlay_indices_scratch.len() as u32,
            ));
        }
        if frame_extras.first_person_fire && frame_extras.fire_height != Some(0.) {
            // Exact `ItemRenderer.renderFireInFirstPerson` (`ItemRenderer.java:399-437`):
            // 2 angled `fire_layer_1` quads at `z = -0.5`, `alpha = 0.9`, unshaded fullbright.
            let tile = atlas
                .get_opt("fire_layer_1")
                .unwrap_or_else(|| atlas.get("fire_layer_0"));
            let i_start = self.fp_overlay_indices_scratch.len() as u32;
            let col = [1.0_f32, 1.0, 1.0, 0.9];
            let n = [0.0, 0.0, 1.0];
            for i in 0..2 {
                let side = (i * 2 - 1) as f32;
                let mat = Mat4::from_translation(Vec3::new(
                    -side * 0.24,
                    -0.3 - 0.56 * (1. - frame_extras.fire_height.unwrap_or(1.)),
                    0.0,
                )) * Mat4::from_rotation_y((side * 10.0_f32).to_radians());
                let corners: [([f32; 3], [f32; 2]); 4] = [
                    ([-0.5, -0.5, -0.5], [tile.u1, tile.v1]),
                    ([0.5, -0.5, -0.5], [tile.u0, tile.v1]),
                    ([0.5, 0.5, -0.5], [tile.u0, tile.v0]),
                    ([-0.5, 0.5, -0.5], [tile.u1, tile.v0]),
                ];
                let base = self.fp_overlay_verts_scratch.len() as u32;
                for (p, uv) in corners {
                    let tp = mat.transform_point3(Vec3::from(p));
                    self.fp_overlay_verts_scratch.push(EntityVertex {
                        pos: tp.to_array(),
                        uv,
                        normal: n,
                        color: col,
                    });
                }
                self.fp_overlay_indices_scratch.extend_from_slice(&[
                    base,
                    base + 1,
                    base + 2,
                    base,
                    base + 2,
                    base + 3,
                ]);
            }
            self.fp_overlay_cmds_scratch.push((
                FpOverlayTex::Atlas,
                i_start..self.fp_overlay_indices_scratch.len() as u32,
            ));
        }
        if !self.fp_overlay_cmds_scratch.is_empty() && !use_vk_fast {
            self.buffers.fp_overlay.write(
                &self.device,
                &self.queue,
                &self.fp_overlay_verts_scratch,
                &self.fp_overlay_indices_scratch,
            );
        }
    }
}
