//! Exact Minecraft 1.8.9 client-side riding input, horse jump bar, boat physics,
//! and minecart rail interpolation.
//!
//! Derived line-by-line from decompiled vanilla 1.8.9:
//! - `net.minecraft.client.entity.EntityPlayerSP` (`onUpdate`, `onLivingUpdate`,
//!   `isRidingHorse`, `sendHorseJump`, `sendHorseInventory`, `getHorseJumpPower`)
//! - `net.minecraft.util.MovementInputFromOptions` (`updatePlayerMoveState`)
//! - `net.minecraft.entity.EntityLivingBase` (`onLivingUpdate` `0.98F` travel scaling)
//! - `net.minecraft.network.play.client.C0CPacketInput`
//! - `net.minecraft.network.play.client.C0BPacketEntityAction`
//! - `net.minecraft.entity.passive.EntityHorse` (`isHorseSaddled`, `setJumpPower`)
//! - `net.minecraft.client.gui.GuiIngame` (`renderHorseJumpBar`)
//! - `net.minecraft.entity.item.EntityBoat` (`onUpdate`, `setPositionAndRotation2`,
//!   `setVelocity`, `updateRiderPosition`)
//! - `net.minecraft.entity.item.EntityMinecart` (`onUpdate`, `func_70489_a`,
//!   `func_70495_a`, `setPositionAndRotation2`, `setVelocity`, `matrix`)
//! - `net.minecraft.client.renderer.entity.RenderMinecart` (`doRender`)
//! - `net.minecraft.block.BlockRailBase.EnumRailDirection`

mod boat;
mod minecart;
mod mounts;
mod rails;
mod riding;
#[cfg(test)]
mod tests;

pub use boat::*;
pub use minecart::*;
pub use mounts::*;
pub use rails::*;
pub use riding::*;

pub use crate::aabb::Aabb as VehicleAabb;
pub use valkyria_core::{Vec3d, jmath::floor_double};

/// Vanilla `MathHelper.wrapAngleTo180_double(double)`.
#[inline]
pub fn wrap_angle_to_180_double(mut value: f64) -> f64 {
    value %= 360.0;
    if value >= 180.0 {
        value -= 360.0;
    }
    if value < -180.0 {
        value += 360.0;
    }
    value
}

/// Vanilla `MathHelper.wrapAngleTo180_float(float)`.
#[inline]
pub fn wrap_angle_to_180_float(mut value: f32) -> f32 {
    value %= 360.0_f32;
    if value >= 180.0_f32 {
        value -= 360.0_f32;
    }
    if value < -180.0_f32 {
        value += 360.0_f32;
    }
    value
}
