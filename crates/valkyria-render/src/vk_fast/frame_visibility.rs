//! Hi-Z visibility history. Consume each completed slot once and reject stale depth
//! when the scene, camera or pipeline has changed.

use super::{VkFastRenderer, VkHotFrame};

impl VkFastRenderer {
    pub(super) fn consume_hiz_feedback(&mut self, slot_idx: usize) {
        // Self-tuning Hi-Z feedback: read ONE cached u32 (`culled_tris`) from `HOST_CACHED` RAM
        // (~2 ns, zero PCIe WC readback stall!). If Hi-Z culled below the break-even fraction
        // (15% vanilla / lightweight packs, 8% heavy forward-lit shaderpacks where depth STORE
        // is already free!), back off for 600 frames!
        if let Some((slot_vis_tris, was_cull)) = self.slot_hiz_cull_meta[slot_idx].take()
            && was_cull
            && !self.test_force_hiz
            && slot_vis_tris > 0
        {
            let min_pct: u64 = if self
                .shader_pack
                .as_ref()
                .is_some_and(|sp| sp.has_heavy_gbuffer())
            {
                8
            } else {
                15
            };
            if let Some(ref hiz_arc) = self.hiz
                && let Ok(mut h) = hiz_arc.lock()
            {
                let (_culled_cmds, culled_tris) = h.read_slot_cull_stats(slot_idx);
                if (culled_tris as u64) * 100 < slot_vis_tris * min_pct {
                    self.hiz_backoff_frames = 600;
                    self.hiz_active = false;
                    self.hiz_has_prev_frame = false;
                    h.invalidate();
                }
            }
        }
    }

    pub(super) fn plan_hiz(&mut self, frame: &VkHotFrame<'_>) -> (bool, bool) {
        // Adaptive Self-Tuning GPU Hi-Z Occlusion Culling auto-gate:
        // - Vanilla: engages on dense/occluded worlds (>= 750k tris, hysteresis >= 550k tris).
        // - OptiFine/Iris shaderpacks: `depthtex0` is ALREADY stored to `SHADER_READ_ONLY_OPTIMAL`
        //   every frame (`0 us` extra depth STORE cost!), so heavy forward-lit packs (Complementary,
        //   BSL, SEUS) engage at >= 150k tris and lightweight packs at >= 400k tris.
        // - Automatically backs off for 600 frames on open-sky / flat terrain with low cull ratio!
        let has_hiz_inputs =
            !frame.indirect_cmds.is_empty() && frame.indirect_bounds.len() == frame.indirect_cmds.len();
        let hiz_allowed_by_backoff = if self.test_force_hiz {
            true
        } else if self.hiz_backoff_frames > 0 {
            self.hiz_backoff_frames -= 1;
            false
        } else {
            true
        };
        #[cfg(test)]
        let hiz_not_disabled = !self.test_disable_hiz;
        #[cfg(not(test))]
        let hiz_not_disabled = true;
        let shader_active = self.shader_pack.is_some() && frame.shader_state.is_some();
        let heavy_shader = shader_active
            && self
                .shader_pack
                .as_ref()
                .is_some_and(|sp| sp.has_heavy_gbuffer());
        let (engage_tris, keep_tris) = if heavy_shader {
            (150_000u64, 100_000u64)
        } else if shader_active {
            (400_000u64, 300_000u64)
        } else {
            (750_000u64, 550_000u64)
        };
        let want_hiz = hiz_not_disabled
            && self.hiz.is_some()
            && (shader_active || (frame.shader_state.is_none() && self.shader_pack.is_none()))
            && frame.paper_doll.is_none()
            && frame.gui_3d_book.is_none()
            && frame.supports_mdi
            && self.device_supports_mdi
            && has_hiz_inputs
            && hiz_allowed_by_backoff
            && (self.test_force_hiz
                || if self.hiz_active {
                    frame.visible_tris >= keep_tris
                } else {
                    frame.visible_tris >= engage_tris
                });
        if !want_hiz && self.hiz_active {
            self.hiz_has_prev_frame = false;
            if let Some(ref hiz_arc) = self.hiz
                && let Ok(mut h) = hiz_arc.lock()
            {
                h.invalidate();
            }
        }
        self.hiz_active = want_hiz;
        let cur_cam = frame.camera_uniform.camera_pos;
        let cur_vp = frame.camera_uniform.view_proj;
        let hiz_moved_or_rotated_fast = {
            let dx = cur_cam[0] - self.hiz_prev_cam_pos[0];
            let dy = cur_cam[1] - self.hiz_prev_cam_pos[1];
            let dz = cur_cam[2] - self.hiz_prev_cam_pos[2];
            let mut max_rot_d = 0.0f32;
            for c in 0..3 {
                for r in 0..3 {
                    let d = (cur_vp[c][r] - self.hiz_prev_cam_vp[c][r]).abs();
                    if d > max_rot_d {
                        max_rot_d = d;
                    }
                }
            }
            (dx * dx + dy * dy + dz * dz) > 0.0625 || max_rot_d > 0.035
        };
        let hiz_can_cull = want_hiz
            && self.hiz_has_prev_frame
            && !hiz_moved_or_rotated_fast
            && self.hiz_prev_chunks_version == frame.chunks_version;
        (want_hiz, hiz_can_cull)
    }
}
