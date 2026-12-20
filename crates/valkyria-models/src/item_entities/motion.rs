//! Render-only orientation of dropped stacks. One pose drives both CPU meshes and GPU instances.
use super::*;
use crate::held_item_3d::GpuExtrudedItemInstance;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropMotion {
    pub yaw: f32,
    /// Radians about local X, relative to the resting orientation.
    pub spin: f32,
    pub bounce: f32,
    /// Blend from a fixed airborne pivot to the lowest point of the rotated stack.
    pub airborne: f32,
}

impl DropMotion {
    fn pivot(self, mut pos: [f32; 3], count: usize, block: bool) -> (Vec3, f32) {
        let pitch = if block { self.spin } else { self.spin - PI * 0.5 };
        let (sin, cos) = pitch.sin_cos();
        let support = if block {
            let offset = DROPPED_BLOCK_CLUSTER_OFFSETS[..count]
                .iter()
                .map(|[_, y, z]| z * sin - y * cos)
                .fold(0., f32::max);
            offset + DROPPED_ITEM_BLOCK_SCALE * 0.5 * (cos.abs() + sin.abs())
        } else {
            let half_depth = (DROPPED_ITEM_FLAT_Z_STEP * count.saturating_sub(1) as f32
                + HELD_ITEM_THICKNESS * DROPPED_ITEM_FLAT_SCALE)
                * 0.5;
            half_depth * sin.abs() + DROPPED_ITEM_FLAT_SCALE * 0.5 * cos.abs()
        };
        pos[1] += support + (DROPPED_ITEM_Y_LIFT - support) * self.airborne + self.bounce + 0.004;
        (pos.into(), pitch)
    }

    fn transform(self, pos: [f32; 3], count: usize, block: bool) -> Mat4 {
        let (center, pitch) = self.pivot(pos, count, block);
        Mat4::from_translation(center) * Mat4::from_rotation_y(self.yaw) * Mat4::from_rotation_x(pitch)
    }

    pub fn pose_blocks(self, pos: [f32; 3], instances: &mut [GpuDroppedBlockInstance]) {
        let (center, pitch) = self.pivot(pos, instances.len(), true);
        for inst in instances {
            inst.pos_rot = [center.x, center.y, center.z, self.yaw];
            if pitch != 0. {
                // Flag 31 reuses the fixed scale slot for pitch without enlarging the 32-byte instance.
                inst.meta_packed |= 1 << 31;
                inst.scale = pitch;
            }
        }
    }

    pub fn append_flat(
        self,
        pos: [f32; 3],
        stack_size: u8,
        base: [f32; 4],
        overlay: [f32; 4],
        light: [u8; 2],
        out: &mut Vec<GpuExtrudedItemInstance>,
    ) {
        let count = dropped_item_model_count(stack_size);
        let transform = self.transform(pos, count, false);
        let scale = Mat4::from_scale(Vec3::splat(DROPPED_ITEM_FLAT_SCALE));
        for layer in 0..count {
            let z = (layer as f32 - (count - 1) as f32 * 0.5) * DROPPED_ITEM_FLAT_Z_STEP;
            let model = transform * Mat4::from_translation(Vec3::Z * z) * scale;
            out.push(GpuExtrudedItemInstance::from_transform(
                model, base, overlay, light[0], light[1],
            ));
        }
    }
}

impl DroppedItemState {
    pub(super) fn base_transform(&self, pos: [f32; 3], block: bool) -> Mat4 {
        if let Some(motion) = self.motion {
            return motion.transform(pos, dropped_item_model_count(self.stack_size), block);
        }
        let bob = dropped_item_bob_offset(self.age, self.partial_ticks, self.hover_start);
        let yaw = dropped_item_rotation_deg(self.age, self.partial_ticks, self.hover_start).to_radians();
        Mat4::from_translation(Vec3::new(pos[0], pos[1] + bob + DROPPED_ITEM_Y_LIFT, pos[2]))
            * crate::box_mesh::fast_rot_y(yaw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resting_stacks_touch_the_floor_and_keep_all_layers() {
        let pose = DropMotion {
            yaw: 1.2,
            spin: 0.,
            bounce: 0.,
            airborne: 0.,
        };
        for stack in [1, 2, 17, 33, 64] {
            let mut out = vec![];
            pose.append_flat([0.; 3], stack, [1.; 4], [1.; 4], [8, 15], &mut out);
            assert_eq!(out.len(), dropped_item_model_count(stack));
            assert!((out[0].col0_tx[1]).abs() < 1e-6);
            assert!((out[0].col2_tz[1] - 0.5).abs() < 1e-6);
            assert!(
                (out[0].col1_ty[3] - 0.5 * HELD_ITEM_THICKNESS * DROPPED_ITEM_FLAT_SCALE - 0.004).abs() < 1e-5
            );
            let block = pose.transform([0.; 3], out.len(), true);
            let floor = dropped_item_cluster_offsets(out.len(), true)
                .iter()
                .map(|off| block.transform_point3(Vec3::from(*off)).y - DROPPED_ITEM_BLOCK_SCALE * 0.5)
                .fold(f32::INFINITY, f32::min);
            assert!((floor - 0.004).abs() < 1e-5);
        }
    }
}
