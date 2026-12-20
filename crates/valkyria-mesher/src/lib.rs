//! Minecraft 1.8.9 baked JSON blockstate model cache & block-state variant mapper.
//!
//! Resolves real vanilla `assets/minecraft/blockstates/*.json` and
//! `assets/minecraft/models/block/*.json` directly from a 1.8.9 client jar via
//! [`valkyria_assets::ModelResolver`] and caches the resulting [`valkyria_assets::BakedQuad`]
//! slices in O(1) for chunk meshing.

pub mod baked_cache;
pub mod fluid_mesh;
pub mod smooth_light;
pub mod state_mapper;

pub use baked_cache::{BakedBlockCache, get_position_random};
pub use smooth_light::uses_neighbor_brightness;
pub use state_mapper::{
    BlockNeighbors, NEIGHBOR_EAST, NEIGHBOR_NORTH, NEIGHBOR_SOUTH, NEIGHBOR_WEST, RedstoneAttach,
    StairShape, block_state_to_vanilla_key_full_at, block_state_to_vanilla_key_with_neighbors,
    door_variant_key, flower_pot_variant_from_te, is_nether_brick_fence_connectable,
    is_pane_connectable, is_wall_connectable, is_wood_fence_connectable,
};
