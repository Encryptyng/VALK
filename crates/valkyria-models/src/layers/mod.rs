//! Vanilla Minecraft 1.8.9 entity render layers, 3D world sign text, and 39-pattern banner
//! texture composition.
//!
//! Organized by domain:
//! - entity_layers: Leash knot/rope, Zombie Villager, Wither armor aura, Snowman pumpkin head,
//!   worn custom heads, Witch held item, Ender Dragon glowing eyes & death light beams.
//! - sign_text: TileEntitySignRenderer 3D sign text, CP437 mapping, live scii.png widths,
//!   and § formatting / obfuscation.
//! - anner_compose: 39-pattern TileEntityBanner / LayeredColorMaskTexture RGBA compositor.

mod banner_compose;
mod entity_layers;
mod sign_text;

#[cfg(test)]
mod tests;

pub use banner_compose::*;
pub use entity_layers::*;
pub use sign_text::*;
pub(crate) use entity_layers::append_centered_shaded_cube;
