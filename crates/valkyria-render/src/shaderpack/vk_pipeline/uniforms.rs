//! Uniform packing (`OptifineFrameUniforms`) and OpenGL projection / camera
//! inverse matrix math for `VkShaderPackRuntime`.

use super::{ShaderFrameState, VkShaderPackRuntime};
use crate::shaderpack::OptifineFrameUniforms;
use glam::{Mat4, Vec3, Vec4};

impl VkShaderPackRuntime {
    pub(super) fn write_ubo_slot(
        &mut self,
        frame_slot: usize,
        ubo_idx: u32,
        data: &OptifineFrameUniforms,
    ) -> u32 {
        let off = (ubo_idx as u64) * self.ubo_slot_stride;
        let frame_base = (frame_slot as u64) * self.ubo_slot_stride * 16;
        let bytes = bytemuck::bytes_of(data);
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.ubo_ptr.add((frame_base + off) as usize),
                bytes.len(),
            );
        }
        off as u32
    }

    /// Computes live `OptifineFrameUniforms` for world, shadow, and fullscreen stages.
    pub(super) fn build_frame_uniforms(
        &mut self,
        st: &ShaderFrameState,
        min_section_y: i32,
    ) -> (OptifineFrameUniforms, Mat4, Mat4) {
        let aspect = (self.width as f32 / self.height.max(1) as f32).max(0.1);
        let near = st.near.max(0.05);
        let far = st.far.max(256.0);

        // OpenGL right-handed [-1, 1] Z perspective projection + exact analytical inverse!
        let (gbuffer_proj, gbuffer_proj_inv) = opengl_perspective_rh_with_inv(
            st.fov_deg.clamp(10.0, 150.0).to_radians(),
            aspect,
            near,
            far,
        );

        // Player-relative view matrix (`view_fx * look_to_rh`, matching OptiFine/Iris
        // `EntityRenderer.setupCameraTransform` and `Camera::view_proj_with_fx` 1:1) + full world -> view
        let cam_pos = Vec3::from(st.camera_pos);
        let forward = Vec3::new(
            st.camera_yaw_rad.cos() * st.camera_pitch_rad.cos(),
            st.camera_pitch_rad.sin(),
            st.camera_yaw_rad.sin() * st.camera_pitch_rad.cos(),
        )
        .normalize_or_zero();
        let gbuffer_mv_rot = Mat4::look_to_rh(Vec3::ZERO, forward, Vec3::Y);
        let has_view_fx = st.view_fx != Mat4::IDENTITY;
        let gbuffer_mv = if has_view_fx {
            st.view_fx * gbuffer_mv_rot
        } else {
            gbuffer_mv_rot
        };
        let gbuffer_mv_inv = if has_view_fx {
            gbuffer_mv.inverse()
        } else {
            gbuffer_mv_rot.transpose()
        };
        let normal_mat = if has_view_fx {
            gbuffer_mv_inv.transpose()
        } else {
            gbuffer_mv_rot
        };
        let world_mv = gbuffer_mv * Mat4::from_translation(-cam_pos);
        let world_mvp = gbuffer_proj * world_mv;

        // Celestial sun/moon orbit in world space (`sunAngle` in [0, 1), rotated by `sunPathRotation`).
        // Exact OptiFine/Iris convention (`SUN_ROTATION_DATA = (cos(rot), -sin(rot))`): positive
        // `sunPathRotation` tilts noon `(0, 1, 0)` toward `-Z`, negative (e.g. Complementary `-40°`)
        // tilts noon toward `+Z` so `shadowModelView` matches `GetSunVector()` 1:1!
        let sun_rad = st.sun_angle * std::f32::consts::TAU;
        let path_rot = self.pack.config.sun_path_rotation.to_radians();
        let sun_world_raw = Vec3::new(sun_rad.cos(), sun_rad.sin(), 0.0);
        let sun_world = Vec3::new(
            sun_world_raw.x,
            sun_world_raw.y * path_rot.cos(),
            -sun_world_raw.y * path_rot.sin(),
        )
        .normalize_or_zero();
        let moon_world = -sun_world;
        let shadow_light_world = if sun_world.y >= -0.05 {
            sun_world
        } else {
            moon_world
        };
        let shadow_angle = if st.sun_angle < 0.5 {
            st.sun_angle
        } else {
            st.sun_angle - 0.5
        };

        let sun_view = (gbuffer_mv
            * Vec4::new(sun_world.x * 100.0, sun_world.y * 100.0, sun_world.z * 100.0, 0.0))
        .truncate();
        let moon_view = (gbuffer_mv
            * Vec4::new(
                moon_world.x * 100.0,
                moon_world.y * 100.0,
                moon_world.z * 100.0,
                0.0,
            ))
        .truncate();
        let shadow_light_view = (gbuffer_mv
            * Vec4::new(
                shadow_light_world.x * 100.0,
                shadow_light_world.y * 100.0,
                shadow_light_world.z * 100.0,
                0.0,
            ))
        .truncate();
        let up_view = (gbuffer_mv * Vec4::new(0.0, 100.0, 0.0, 0.0)).truncate();

        // Orthographic shadow camera aligned to shadow light direction + texel-grid snapped!
        let sdist = self.pack.config.shadow_distance.clamp(16.0, 512.0);
        let s_up = if shadow_light_world.y.abs() > 0.96 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let shadow_mv = Mat4::look_at_rh(shadow_light_world * (sdist * 0.8), Vec3::ZERO, s_up);
        let shadow_mv_inv = rigid_orthonormal_inverse(shadow_mv);
        let (shadow_proj, shadow_proj_inv) =
            opengl_ortho_rh_with_inv(-sdist, sdist, -sdist, sdist, -sdist, sdist * 1.8);

        // Exponentially smooth eyeBrightness
        let smooth_alpha = (st.frame_time * 4.0).clamp(0.01, 1.0);
        self.eye_brightness_smooth[0] +=
            (st.eye_brightness[0] as f32 - self.eye_brightness_smooth[0]) * smooth_alpha;
        self.eye_brightness_smooth[1] +=
            (st.eye_brightness[1] as f32 - self.eye_brightness_smooth[1]) * smooth_alpha;

        let block_id_table = self.block_id_table_packed;

        let ubo = OptifineFrameUniforms {
            gbuffer_model_view: gbuffer_mv.to_cols_array_2d(),
            gbuffer_model_view_inverse: gbuffer_mv_inv.to_cols_array_2d(),
            gbuffer_projection: gbuffer_proj.to_cols_array_2d(),
            gbuffer_projection_inverse: gbuffer_proj_inv.to_cols_array_2d(),
            gbuffer_previous_model_view: self.prev_model_view.to_cols_array_2d(),
            gbuffer_previous_projection: self.prev_projection.to_cols_array_2d(),
            shadow_model_view: shadow_mv.to_cols_array_2d(),
            shadow_model_view_inverse: shadow_mv_inv.to_cols_array_2d(),
            shadow_projection: shadow_proj.to_cols_array_2d(),
            shadow_projection_inverse: shadow_proj_inv.to_cols_array_2d(),
            gl_model_view_matrix: world_mv.to_cols_array_2d(),
            gl_projection_matrix: gbuffer_proj.to_cols_array_2d(),
            gl_model_view_projection_matrix: world_mvp.to_cols_array_2d(),
            gl_normal_matrix: normal_mat.to_cols_array_2d(),
            gbuffer_view_proj: (gbuffer_proj * gbuffer_mv).to_cols_array_2d(),
            shadow_view_proj: (shadow_proj * shadow_mv).to_cols_array_2d(),
            camera_position: [
                st.camera_pos[0],
                st.camera_pos[1],
                st.camera_pos[2],
                st.camera_pos[1],
            ],
            prev_camera_position: [
                self.prev_cam_pos[0],
                self.prev_cam_pos[1],
                self.prev_cam_pos[2],
                0.5,
            ],
            sun_position: [sun_view.x, sun_view.y, sun_view.z, st.sun_angle],
            moon_position: [moon_view.x, moon_view.y, moon_view.z, shadow_angle],
            shadow_light_position: [
                shadow_light_view.x,
                shadow_light_view.y,
                shadow_light_view.z,
                st.rain_strength,
            ],
            up_position: [up_view.x, up_view.y, up_view.z, st.wetness],
            sky_color: [
                st.sky_color[0],
                st.sky_color[1],
                st.sky_color[2],
                st.screen_brightness,
            ],
            fog_color: [
                st.fog_color[0],
                st.fog_color[1],
                st.fog_color[2],
                st.fog_density,
            ],
            fog_and_clip: [st.fog_start, st.fog_end, near, far],
            viewport_and_dt: [self.width as f32, self.height as f32, aspect, st.frame_time],
            time_and_fx: [st.frame_time_counter, st.night_vision, st.blindness, 0.1],
            entity_color: [0.0, 0.0, 0.0, 0.0],
            atlas_and_shadow: [
                st.atlas_size[0],
                st.atlas_size[1],
                self.pack.config.shadow_map_resolution as f32,
                self.pack.config.shadow_distance,
            ],
            time_ints: [st.world_time, st.world_day, st.moon_phase, self.frame_counter],
            eye_brightness: [
                st.eye_brightness[0],
                st.eye_brightness[1],
                self.eye_brightness_smooth[0] as i32,
                self.eye_brightness_smooth[1] as i32,
            ],
            held_items: [st.held_item_id, st.held_block_light, 0, 0],
            state_ints: [st.is_eye_in_water, st.hide_gui, 0, 0],
            stage_ints: [0, 0, 1, i32::from(self.pack.config.shadow_hw_filtering)],
            block_id_table,
            anim_params: [st.partial_ticks, min_section_y as f32, 0.0, 0.0],
        };

        self.prev_model_view = gbuffer_mv;
        self.prev_projection = gbuffer_proj;
        self.prev_cam_pos = st.camera_pos;
        self.frame_counter = self.frame_counter.wrapping_add(1);

        (ubo, shadow_mv, shadow_proj)
    }
}

/// Exact OpenGL right-handed perspective projection mapping depth `[-near, -far]` to `[-1, +1]`
/// paired with its exact analytical inverse (0 general 4x4 cofactor inversions!).
#[inline]
fn opengl_perspective_rh_with_inv(
    fov_y_rad: f32,
    aspect: f32,
    near: f32,
    far: f32,
) -> (Mat4, Mat4) {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let nf = 1.0 / (near - far);
    let a = f / aspect;
    let c = (far + near) * nf;
    let d = 2.0 * far * near * nf;
    let proj = Mat4::from_cols(
        Vec4::new(a, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, c, -1.0),
        Vec4::new(0.0, 0.0, d, 0.0),
    );
    let inv_d = 1.0 / d;
    let inv = Mat4::from_cols(
        Vec4::new(1.0 / a, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0 / f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 0.0, inv_d),
        Vec4::new(0.0, 0.0, -1.0, c * inv_d),
    );
    (proj, inv)
}

/// Exact OpenGL right-handed orthographic projection mapping depth to `[-1, +1]` paired with its
/// exact analytical inverse.
#[inline]
fn opengl_ortho_rh_with_inv(
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
    near: f32,
    far: f32,
) -> (Mat4, Mat4) {
    let rl = 1.0 / (right - left);
    let tb = 1.0 / (top - bottom);
    let fn_inv = 1.0 / (far - near);
    let proj = Mat4::from_cols(
        Vec4::new(2.0 * rl, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 * tb, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -2.0 * fn_inv, 0.0),
        Vec4::new(
            -(right + left) * rl,
            -(top + bottom) * tb,
            -(far + near) * fn_inv,
            1.0,
        ),
    );
    let inv = Mat4::from_cols(
        Vec4::new((right - left) * 0.5, 0.0, 0.0, 0.0),
        Vec4::new(0.0, (top - bottom) * 0.5, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -(far - near) * 0.5, 0.0),
        Vec4::new(
            (right + left) * 0.5,
            (top + bottom) * 0.5,
            -(far + near) * 0.5,
            1.0,
        ),
    );
    (proj, inv)
}

/// Exact inverse of an orthonormal rigid transform (`Mat4::look_at_rh`) via `R^T` and `-R^T * t`.
#[inline]
fn rigid_orthonormal_inverse(m: Mat4) -> Mat4 {
    let c0 = m.x_axis.truncate();
    let c1 = m.y_axis.truncate();
    let c2 = m.z_axis.truncate();
    let t = m.w_axis.truncate();
    Mat4::from_cols(
        Vec4::new(c0.x, c1.x, c2.x, 0.0),
        Vec4::new(c0.y, c1.y, c2.y, 0.0),
        Vec4::new(c0.z, c1.z, c2.z, 0.0),
        Vec4::new(-c0.dot(t), -c1.dot(t), -c2.dot(t), 1.0),
    )
}
