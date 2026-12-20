//! Small, scene-local atlas. No resource pack lookup, downloads or baked texture files.
use valkyria_assets::{AtlasTile, BlockAtlas, RgbaTexture, VanillaAssets};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

pub(super) struct Tiles {
    pub blocks: BlockAtlas,
    pub items: BlockAtlas,
    pub gpu: Arc<RgbaTexture>,
}
fn copy_rect(
    buf: &mut [u8],
    x: usize,
    y: usize,
    image: &RgbaTexture,
    w: usize,
    h: usize,
) -> Result<(), String> {
    if image.width as usize != w || (image.height as usize) < h || image.rgba.len() < w * h * 4 {
        return Err(format!("Expected vanilla {w}x{h} frame"));
    }
    for j in 0..h {
        let at = ((y + j) * 256 + x) * 4;
        buf[at..at + w * 4].copy_from_slice(&image.rgba[j * w * 4..(j + 1) * w * 4]);
    }
    Ok(())
}
pub(super) fn load(jar: &Path, keys: BTreeSet<(bool, &str)>, chest: bool) -> Result<Tiles, String> {
    if keys.len() > 192 {
        return Err("Cinematic atlas exceeds 192 tiles".into());
    }
    let mut assets = VanillaAssets::open(jar).map_err(|e| format!("Vanilla assets: {e}"))?;
    let mut rgba = vec![0u8; 256 * 256 * 4];
    // Reserve the first four rows for the 128x64 chest and the moon phase sheet.
    for (name, x) in [
        ("entity/chest/normal_double", 0),
        ("environment/moon_phases", 128),
    ] {
        if x == 0 && !chest {
            continue;
        }
        let image = assets
            .load_rgba_texture(&format!("assets/minecraft/textures/{name}.png"))
            .map_err(|e| format!("{name}: {e}"))?;
        copy_rect(&mut rgba, x, 0, &image, 128, 64)?;
    }
    let empty = || BlockAtlas {
        width: 256,
        height: 256,
        tile_size: 16,
        grid_cols: 16,
        rgba: Vec::new(),
        tiles: HashMap::new(),
    };
    let (mut blocks, mut items) = (empty(), empty());
    for (i, (item, key)) in keys.into_iter().enumerate() {
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!("Invalid vanilla sprite key {key}"));
        }
        let dir = if item { "items" } else { "blocks" };
        let img = assets
            .load_rgba_texture(&format!("assets/minecraft/textures/{dir}/{key}.png"))
            .map_err(|e| format!("Missing vanilla tile {key}: {e}"))?;
        let (x, y) = (i % 16 * 16, 64 + i / 16 * 16);
        copy_rect(&mut rgba, x, y, &img, 16, 16)?;
        let atlas = if item { &mut items } else { &mut blocks };
        atlas.tiles.insert(
            key.to_string(),
            AtlasTile {
                u0: x as f32 / 256.,
                v0: y as f32 / 256.,
                u1: (x + 16) as f32 / 256.,
                v1: (y + 16) as f32 / 256.,
                tile_index: 64 + i as u32,
            },
        );
    }
    blocks.rgba = rgba.clone();
    items.rgba = rgba.clone();
    Ok(Tiles {
        blocks,
        items,
        gpu: Arc::new(RgbaTexture {
            width: 256,
            height: 256,
            rgba,
        }),
    })
}
