//! Active resource-pack grass and foliage maps and fixed block tints.

use super::hex_rgb;
use valkyria_assets::extra_textures::BiomeColormaps;
use std::sync::{OnceLock, RwLock};

/// Vanilla fallback when no resource-pack `colormap/grass.png` has been loaded yet
/// (`ColorizerGrass.getGrassColor(0.5, 1.0)` = `#7CBD6B`).
const DEFAULT_GRASS_TINT: [f32; 4] = hex_rgb(0x7CBD6B);
/// Vanilla fallback when no resource-pack `colormap/foliage.png` has been loaded yet
/// (`ColorizerFoliage.getFoliageColorBasic()` = `#48B518`).
const DEFAULT_FOLIAGE_TINT: [f32; 4] = hex_rgb(0x48B518);
/// Exact vanilla `ColorizerFoliage.getFoliageColorPine()` (`6396257` = `#619961`).
pub(super) const SPRUCE_FOLIAGE_TINT: [f32; 4] = hex_rgb(0x619961);
/// Exact vanilla `ColorizerFoliage.getFoliageColorBirch()` (`8431445` = `#80A755`).
pub(super) const BIRCH_FOLIAGE_TINT: [f32; 4] = hex_rgb(0x80A755);
/// Exact vanilla `BlockLilyPad.getRenderColor()` (`7455580` = `#71C35C`, inventory item icon).
pub(super) const LILY_PAD_ITEM_TINT: [f32; 4] = hex_rgb(0x71C35C);
/// Exact vanilla `BlockLilyPad.colorMultiplier()` (`2129968` = `#208030`, in-world placed block & particles).
pub const LILY_PAD_WORLD_TINT_RGB: [f32; 3] = [0x20 as f32 / 255.0, 0x80 as f32 / 255.0, 0x30 as f32 / 255.0];
pub(super) const WATER_TINT: [f32; 4] = [0.25, 0.48, 0.92, 1.0];
static ACTIVE_BIOME_COLORMAPS: OnceLock<RwLock<Option<BiomeColormaps>>> = OnceLock::new();

#[inline]
fn active_biome_colormaps_lock() -> &'static RwLock<Option<BiomeColormaps>> {
    ACTIVE_BIOME_COLORMAPS.get_or_init(|| RwLock::new(None))
}

/// Installs or replaces the active resource-pack [`BiomeColormaps`] (`grass.png`, `foliage.png`)
/// used for inventory item/block icons (`ColorizerGrass.getGrassColor(0.5, 1.0)` &
/// `ColorizerFoliage.getFoliageColor(0.5, 1.0)`).
pub fn set_active_biome_colormaps(colormaps: Option<BiomeColormaps>) {
    if let Ok(mut guard) = active_biome_colormaps_lock().write() {
        *guard = colormaps;
    }
}

/// Returns a clone of the currently installed active-pack [`BiomeColormaps`], if any.
pub fn active_biome_colormaps() -> Option<BiomeColormaps> {
    active_biome_colormaps_lock().read().ok().and_then(|guard| guard.clone())
}

/// Samples the active pack's grass colormap at vanilla inventory coordinates `(0.5, 1.0)`
/// (`BlockGrass.getBlockColor` -> `ColorizerGrass.getGrassColor(0.5, 1.0)`).
#[inline]
pub fn active_grass_tint_rgb() -> [f32; 3] {
    if let Ok(guard) = active_biome_colormaps_lock().read()
        && let Some(ref cm) = *guard
    {
        return cm.sample_grass(0.5, 1.0);
    }
    [DEFAULT_GRASS_TINT[0], DEFAULT_GRASS_TINT[1], DEFAULT_GRASS_TINT[2]]
}

/// Samples the active pack's foliage colormap at vanilla inventory coordinates `(0.5, 1.0)`
/// (`BlockLeaves.getBlockColor` -> `ColorizerFoliage.getFoliageColor(0.5, 1.0)`).
#[inline]
pub fn active_foliage_tint_rgb() -> [f32; 3] {
    if let Ok(guard) = active_biome_colormaps_lock().read()
        && let Some(ref cm) = *guard
    {
        return cm.sample_foliage(0.5, 1.0);
    }
    [DEFAULT_FOLIAGE_TINT[0], DEFAULT_FOLIAGE_TINT[1], DEFAULT_FOLIAGE_TINT[2]]
}

#[inline]
pub(super) fn active_grass_tint() -> [f32; 4] {
    let rgb = active_grass_tint_rgb();
    [rgb[0], rgb[1], rgb[2], 1.0]
}

#[inline]
pub(super) fn active_foliage_tint() -> [f32; 4] {
    let rgb = active_foliage_tint_rgb();
    [rgb[0], rgb[1], rgb[2], 1.0]
}
