//! Shared VALK guest and the player's local skin, using standard 64x64 skin coordinates.
use valkyria_assets::{reload_snapshot::decode_png_rgba, skins::convert_legacy_64x32_to_64x64};
pub(super) fn local(bytes: &[u8]) -> Option<(Vec<u8>, bool)> {
    let tex = decode_png_rgba(bytes)?;
    if tex.width != 64 || !matches!(tex.height, 32 | 64) {
        return None;
    }
    let slim = tex.height == 64 && (20..32).all(|y| tex.rgba[(y * 64 + 54) * 4 + 3] == 0);
    Some((convert_legacy_64x32_to_64x64(&tex.rgba, 64, tex.height), slim))
}

pub(super) const GUEST_PNG: &[u8] = include_bytes!("../../../../branding/guest.png");

/// Detect arm width from the original PNG before normalizing the texture's alpha.
pub(super) fn guest() -> (Vec<u8>, bool) {
    local(GUEST_PNG).expect("branding/guest.png must be a valid Minecraft skin")
}
