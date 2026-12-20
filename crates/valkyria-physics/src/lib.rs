//! Exact Minecraft 1.8.9 player physics, collision resolution, and movement sync.
//!
//! All constants, operation orders, `f32`/`f64` casts, and packet thresholds are
//! derived directly from the decompiled vanilla 1.8.9 client (`Entity`,
//! `EntityLivingBase`, `EntityPlayer`, `EntityPlayerSP`, `AxisAlignedBB`).

pub mod aabb;
pub mod entity_physics;
mod movement;
pub mod player;
pub mod player_sp;
pub mod projectiles_and_items;
pub mod vehicles;
pub mod world_view;

pub use aabb::{Aabb, AxisAlignedBB};
pub use player::{
    EntityAction, MovementPacketOut, PlayerInput, PlayerPhysicsState, WalkingPacket,
    PLAYER_HEIGHT, PLAYER_STEP_HEIGHT, PLAYER_WIDTH,
};
pub use vehicles::{HorsePhysicsState, HorseRiderInput, PigPhysicsState, PigRiderInput};
pub use world_view::{
    DEFAULT_SLIPPERINESS, ICE_SLIPPERINESS, PhysicsWorld, SLIME_SLIPPERINESS,
};
