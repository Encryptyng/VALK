//! Minecraft 1.8.9 entity tracking, 3-tick vanilla client interpolation, and exact combat raycasting.
//!
//! Matches vanilla 1.8.9 (`net.minecraft.entity.*`, `net.minecraft.client.network.NetHandlerPlayClient`,
//! `net.minecraft.client.entity.EntityOtherPlayerMP`, and `net.minecraft.client.renderer.EntityRenderer.getMouseOver`).

pub mod dragon;
pub mod entity;
pub mod living_state;
pub mod mob_ai;
pub mod raycast;
pub mod store;

/// Ultra-fast non-cryptographic multiply-mix hasher for dense integer entity IDs.
#[derive(Default)]
pub(crate) struct FastIntHasher {
    state: u64,
}

impl std::hash::Hasher for FastIntHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.state
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.state;
        for &b in bytes {
            h = h.rotate_left(5).wrapping_add(u64::from(b)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        self.state = h;
    }

    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.state = (i as u32 as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.state = u64::from(i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.state = i.wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

pub(crate) type FastIntBuildHasher = std::hash::BuildHasherDefault<FastIntHasher>;
pub(crate) type FastIntMap<K, V> = std::collections::HashMap<K, V, FastIntBuildHasher>;

pub use entity::{
    COLLISION_BORDER_SIZE, EntityKind, FIXED_POINT_SCALE, TrackedEntity, VELOCITY_SCALE,
    angle_byte_to_deg, default_dimensions, fixed_to_world,
};
pub use raycast::{
    CREATIVE_REACH, EntityHit, SURVIVAL_REACH, expand_aabb, is_vec_inside,
    look_dir_from_yaw_pitch, ray_aabb_intersect, raycast_entities, raycast_entities_with_riding,
    raycast_entities_with_riding_candidates,
};
pub use store::EntityStore;
