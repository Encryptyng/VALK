//! Direct Minecraft 1.8.9 asset reader & GPU texture atlas builder.
//!
//! Reads `assets/minecraft/...` directly out of a user's official `1.8.9.jar`
//! (or `client.zip`) without shipping any Mojang files in the repository.

pub mod block_icons;
pub mod extra_entity_textures;
pub mod extra_textures;
pub mod flipbook;
pub mod i18n;
pub mod models;
pub mod reload_snapshot;
pub mod resource_packs;
pub mod skins;
pub mod stitcher;

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use image::{Rgba, RgbaImage};
use sha1::{Digest, Sha1};
use thiserror::Error;
use zip::ZipArchive;

pub use extra_textures::TextureMcmeta;
pub use models::{
    BakedQuad, BlockStateFile, BlockStateVariant, ElementRotation, ModelElement, ModelFace,
    ModelResolver, RawBlockModel, ResolvedModel, ResolvedVariant, VariantModel,
};

/// Official Mojang SHA-1 for Minecraft 1.8.9 client jar.
pub const VANILLA_189_CLIENT_SHA1: &str = "3870888a6c3d349d3771a3e9d16c9bf5e076b908";

/// Reserved tile name at index `0` for the purple/black missing-texture checkerboard.
pub const MISSING_TEXTURE_NAME: &str = "__missing__";

/// Core vanilla 1.8.9 mob skin keys and their exact paths inside `1.8.9.jar`.
pub const VANILLA_MOB_SKIN_PATHS: [(&str, &str); 15] = [
    ("steve", "assets/minecraft/textures/entity/steve.png"),
    ("pig", "assets/minecraft/textures/entity/pig/pig.png"),
    ("cow", "assets/minecraft/textures/entity/cow/cow.png"),
    ("sheep", "assets/minecraft/textures/entity/sheep/sheep.png"),
    ("chicken", "assets/minecraft/textures/entity/chicken.png"),
    (
        "creeper",
        "assets/minecraft/textures/entity/creeper/creeper.png",
    ),
    ("zombie", "assets/minecraft/textures/entity/zombie/zombie.png"),
    (
        "skeleton",
        "assets/minecraft/textures/entity/skeleton/skeleton.png",
    ),
    (
        "wither_skeleton",
        "assets/minecraft/textures/entity/skeleton/wither_skeleton.png",
    ),
    ("spider", "assets/minecraft/textures/entity/spider/spider.png"),
    (
        "enderman",
        "assets/minecraft/textures/entity/enderman/enderman.png",
    ),
    (
        "villager",
        "assets/minecraft/textures/entity/villager/villager.png",
    ),
    ("wolf", "assets/minecraft/textures/entity/wolf/wolf.png"),
    ("slime", "assets/minecraft/textures/entity/slime/slime.png"),
    ("squid", "assets/minecraft/textures/entity/squid.png"),
];

const DESTROY_STAGE_NAMES: [&str; 10] = [
    "destroy_stage_0",
    "destroy_stage_1",
    "destroy_stage_2",
    "destroy_stage_3",
    "destroy_stage_4",
    "destroy_stage_5",
    "destroy_stage_6",
    "destroy_stage_7",
    "destroy_stage_8",
    "destroy_stage_9",
];

#[derive(Debug, Error)]
pub enum AssetError {
    #[error("failed to open archive: {0}")]
    Io(#[from] std::io::Error),
    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("image decode error: {0}")]
    Image(#[from] image::ImageError),
    #[error("json parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("missing asset in archive: {0}")]
    Missing(String),
    #[error("invalid block model: {0}")]
    InvalidModel(String),
}

/// Decoded RGBA8 image loaded directly from a Minecraft 1.8.9 archive.
#[derive(Debug, Clone)]
pub struct RgbaTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Square, transparent app mark shared by both windows and the in-game menus.
pub fn valk_icon() -> RgbaTexture {
    let image = image::load_from_memory(include_bytes!("../../../branding/valk-64.png"))
        .expect("embedded Valk icon")
        .into_rgba8();
    RgbaTexture { width: image.width(), height: image.height(), rgba: image.into_raw() }
}

/// Core vanilla 1.8.9 GUI, font, and player skin textures loaded from `1.8.9.jar`.
#[derive(Debug, Clone)]
pub struct VanillaGuiTextures {
    pub font_ascii: RgbaTexture,
    pub gui_widgets: RgbaTexture,
    pub gui_icons: RgbaTexture,
    pub skin_steve: RgbaTexture,
}

/// Vanilla 1.8.9 mob skin textures loaded from `1.8.9.jar`, keyed by short mob name
/// (e.g. `"steve"`, `"pig"`, `"creeper"`, `"enderman"`).
#[derive(Debug, Clone)]
pub struct VanillaMobTextures {
    pub skins: HashMap<String, RgbaTexture>,
}

impl VanillaMobTextures {
    /// Look up a loaded mob skin texture by short name (e.g. `"zombie"`, `"villager"`).
    pub fn get(&self, name: &str) -> Option<&RgbaTexture> {
        self.skins.get(name)
    }

    /// Return all loaded mob skin names, sorted alphabetically.
    pub fn list_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.skins.keys().map(String::as_str).collect();
        names.sort_unstable();
        names
    }
}

/// Vanilla 1.8.9 container GUI and menu background textures loaded from `1.8.9.jar`.
#[derive(Debug, Clone)]
pub struct VanillaScreenTextures {
    pub inventory: RgbaTexture,
    pub generic_54: RgbaTexture,
    pub crafting_table: RgbaTexture,
    pub furnace: RgbaTexture,
    pub options_background: RgbaTexture,
    pub title_minecraft: RgbaTexture,
    pub creative_items: RgbaTexture,
    pub creative_search: RgbaTexture,
    pub creative_tabs: RgbaTexture,
    pub creative_inventory: RgbaTexture,
    pub anvil: RgbaTexture,
    pub enchanting_table: RgbaTexture,
    pub brewing_stand: RgbaTexture,
    pub dispenser: RgbaTexture,
    pub hopper: RgbaTexture,
}

/// UV rectangle inside the packed RGBA block texture atlas (normalized `0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasTile {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub tile_index: u32,
}

/// Packed square RGBA texture atlas built from 16x16 block textures inside `1.8.9.jar`.
///
/// Tile index `0` is always reserved for [`MISSING_TEXTURE_NAME`] (`"__missing__"`),
/// rendered as a crisp 16x16 purple/black checkerboard so unknown texture names fall back
/// visibly instead of mapping to an unrelated block texture.
#[derive(Clone)]
pub struct BlockAtlas {
    pub width: u32,
    pub height: u32,
    pub tile_size: u32,
    pub grid_cols: u32,
    pub rgba: Vec<u8>,
    pub tiles: HashMap<String, AtlasTile>,
}

impl BlockAtlas {
    /// Look up a block texture tile by name, falling back to the reserved `"__missing__"`
    /// purple/black checkerboard tile (`tile_index == 0`) if the name is unknown.
    pub fn get(&self, name: &str) -> AtlasTile {
        self.tiles
            .get(name)
            .copied()
            .or_else(|| self.tiles.get(MISSING_TEXTURE_NAME).copied())
            .unwrap_or(AtlasTile {
                u0: 0.0,
                v0: 0.0,
                u1: 1.0,
                v1: 1.0,
                tile_index: 0,
            })
    }

    /// Look up a block texture tile by exact name without falling back to `"__missing__"`.
    pub fn get_opt(&self, name: &str) -> Option<AtlasTile> {
        self.tiles.get(name).copied()
    }

    /// Return the `(x_px, y_px)` top-left pixel origin of `name` inside the packed atlas,
    /// suitable for GPU sub-rectangle updates (`wgpu::Queue::write_texture`) of animated sprites.
    ///
    /// Supports both uniform-grid atlases and variable-resolution stitched atlases (`16x16`,
    /// `32x32`, `64x64`, `128x128`, `256x256`, or non-multiple-of-16 custom tiles).
    pub fn tile_origin_px(&self, name: &str) -> Option<(u32, u32)> {
        if let Some((ox, oy, _, _)) = self.tile_rect_px(name) {
            return Some((ox, oy));
        }
        let tile = self.tiles.get(name)?;
        if self.grid_cols == 0 {
            return None;
        }
        let col = tile.tile_index % self.grid_cols;
        let row = tile.tile_index / self.grid_cols;
        Some((col * self.tile_size, row * self.tile_size))
    }

    /// Return the `(x_px, y_px, width_px, height_px)` pixel rectangle of `name` inside the
    /// packed atlas, accurately supporting variable-resolution stitched tiles (`16x16`, `24x24`,
    /// `32x32`, `64x64`, `128x128`, `256x256`, etc.) without assuming a uniform `tile_size`.
    pub fn tile_rect_px(&self, name: &str) -> Option<(u32, u32, u32, u32)> {
        let tile = self.tiles.get(name)?;
        if self.width == 0 || self.height == 0 {
            return None;
        }
        if tile.u1 > tile.u0 && tile.v1 > tile.v0 {
            let max_ox = self.width.saturating_sub(1) as f32;
            let max_oy = self.height.saturating_sub(1) as f32;
            let ox = (tile.u0 * self.width as f32).round().clamp(0.0, max_ox) as u32;
            let oy = (tile.v0 * self.height as f32).round().clamp(0.0, max_oy) as u32;
            let x1 = (tile.u1 * self.width as f32)
                .round()
                .clamp((ox + 1) as f32, self.width as f32) as u32;
            let y1 = (tile.v1 * self.height as f32)
                .round()
                .clamp((oy + 1) as f32, self.height as f32) as u32;
            let w = x1.saturating_sub(ox).max(1);
            let h = y1.saturating_sub(oy).max(1);
            return Some((ox, oy, w, h));
        }
        if self.grid_cols == 0 || self.tile_size == 0 {
            return None;
        }
        let col = tile.tile_index % self.grid_cols;
        let row = tile.tile_index / self.grid_cols;
        let ox = col * self.tile_size;
        let oy = row * self.tile_size;
        let w = self.tile_size.min(self.width.saturating_sub(ox));
        let h = self.tile_size.min(self.height.saturating_sub(oy));
        if w == 0 || h == 0 {
            return None;
        }
        Some((ox, oy, w, h))
    }

    /// Return the native square pixel size of `name` inside the packed atlas (`16` for standard
    /// tiles, `32` for native `32x32` tiles such as `water_flow` / `lava_flow`).
    pub fn tile_size_px(&self, name: &str) -> Option<u32> {
        self.tile_rect_px(name).map(|(_, _, w, _)| w)
    }

    /// Blit tightly packed RGBA8 pixels (`src_w * src_h * 4` bytes) into the CPU-side atlas buffer
    /// at the exact native rectangle of `name`, returning `(ox, oy, dst_w, dst_h)` on success.
    ///
    /// When `src_w == dst_w && src_h == dst_h` (e.g. `32x32` `water_flow`/`lava_flow` or `16x16`
    /// standard sprites), pixels are copied 1:1 without downsampling.
    pub fn write_tile_rgba(
        &mut self,
        name: &str,
        src_w: u32,
        src_h: u32,
        src_rgba: &[u8],
    ) -> Option<(u32, u32, u32, u32)> {
        let (ox, oy, dst_w, dst_h) = self.tile_rect_px(name)?;
        if src_w == 0
            || src_h == 0
            || dst_w == 0
            || dst_h == 0
            || src_rgba.len() < (src_w as usize) * (src_h as usize) * 4
        {
            return None;
        }
        let atlas_stride = (self.width as usize) * 4;
        if src_w == dst_w && src_h == dst_h {
            let row_bytes = (dst_w as usize) * 4;
            for y in 0..dst_h as usize {
                let src_off = y * row_bytes;
                let dst_off = ((oy as usize + y) * atlas_stride) + (ox as usize) * 4;
                self.rgba[dst_off..dst_off + row_bytes]
                    .copy_from_slice(&src_rgba[src_off..src_off + row_bytes]);
            }
        } else {
            let src_stride = (src_w as usize) * 4;
            for dy in 0..dst_h {
                let sy0 = (dy * src_h) / dst_h;
                let sy1 = (((dy + 1) * src_h) / dst_h).max(sy0 + 1).min(src_h);
                for dx in 0..dst_w {
                    let sx0 = (dx * src_w) / dst_w;
                    let sx1 = (((dx + 1) * src_w) / dst_w).max(sx0 + 1).min(src_w);
                    let mut sum = [0u32; 4];
                    let mut count = 0u32;
                    for sy in sy0..sy1 {
                        for sx in sx0..sx1 {
                            let sidx = (sy as usize) * src_stride + (sx as usize) * 4;
                            sum[0] += u32::from(src_rgba[sidx]);
                            sum[1] += u32::from(src_rgba[sidx + 1]);
                            sum[2] += u32::from(src_rgba[sidx + 2]);
                            sum[3] += u32::from(src_rgba[sidx + 3]);
                            count += 1;
                        }
                    }
                    let half = count / 2;
                    let didx = ((oy + dy) as usize) * atlas_stride + ((ox + dx) as usize) * 4;
                    self.rgba[didx] = ((sum[0] + half) / count) as u8;
                    self.rgba[didx + 1] = ((sum[1] + half) / count) as u8;
                    self.rgba[didx + 2] = ((sum[2] + half) / count) as u8;
                    self.rgba[didx + 3] = ((sum[3] + half) / count) as u8;
                }
            }
        }
        Some((ox, oy, dst_w, dst_h))
    }

    /// Return all registered tile names in the atlas, sorted alphabetically.
    pub fn list_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.tiles.keys().map(String::as_str).collect();
        names.sort_unstable();
        names
    }

    /// Look up the block-breaking crack overlay tile (`destroy_stage_0`..`destroy_stage_9`).
    ///
    /// Stage values above `9` are clamped to `9`.
    pub fn destroy_stage_tile(&self, stage: u8) -> AtlasTile {
        let idx = usize::from(stage.min(9));
        self.get(DESTROY_STAGE_NAMES[idx])
    }
}

/// Summary statistics from inspecting an official `1.8.9.jar`.
#[derive(Debug, Clone)]
pub struct JarSummary {
    pub sha1: String,
    pub matches_vanilla_189: bool,
    pub block_textures: usize,
    pub blockstates: usize,
    pub block_models: usize,
}

pub struct VanillaAssets {
    archive: ZipArchive<File>,
}

impl VanillaAssets {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, AssetError> {
        let file = File::open(path)?;
        let archive = ZipArchive::new(file)?;
        Ok(Self { archive })
    }

    /// Compute SHA-1 and count 1.8.9 block assets inside the jar.
    pub fn inspect(path: impl AsRef<Path>) -> Result<JarSummary, AssetError> {
        let mut f = File::open(path.as_ref())?;
        let mut hasher = Sha1::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let sha1 = format!("{:x}", hasher.finalize());

        let archive = ZipArchive::new(File::open(path.as_ref())?)?;
        let mut block_textures = 0;
        let mut blockstates = 0;
        let mut block_models = 0;
        for i in 0..archive.len() {
            if let Some(entry) = archive.name_for_index(i).transpose()? {
                if entry.starts_with("assets/minecraft/textures/blocks/") && entry.ends_with(".png")
                {
                    block_textures += 1;
                } else if entry.starts_with("assets/minecraft/blockstates/")
                    && entry.ends_with(".json")
                {
                    blockstates += 1;
                } else if entry.starts_with("assets/minecraft/models/block/")
                    && entry.ends_with(".json")
                {
                    block_models += 1;
                }
            }
        }

        Ok(JarSummary {
            matches_vanilla_189: sha1 == VANILLA_189_CLIENT_SHA1,
            sha1,
            block_textures,
            blockstates,
            block_models,
        })
    }

    pub fn read_bytes(&mut self, inner_path: &str) -> Result<Vec<u8>, AssetError> {
        let mut entry = self
            .archive
            .by_name(inner_path)
            .map_err(|_| AssetError::Missing(inner_path.to_owned()))?;
        let mut out = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut out)?;
        Ok(out)
    }

    /// Decode an arbitrary PNG asset inside the archive into tightly packed RGBA8 pixels.
    pub fn load_rgba_texture(&mut self, inner_path: &str) -> Result<RgbaTexture, AssetError> {
        let bytes = self.read_bytes(inner_path)?;
        let img = image::load_from_memory(&bytes)?.to_rgba8();
        Ok(RgbaTexture {
            width: img.width(),
            height: img.height(),
            rgba: img.into_raw(),
        })
    }

    /// Load the core vanilla 1.8.9 GUI, ASCII bitmap font, and Steve skin textures.
    pub fn load_gui_textures(&mut self) -> Result<VanillaGuiTextures, AssetError> {
        Ok(VanillaGuiTextures {
            font_ascii: self.load_rgba_texture("assets/minecraft/textures/font/ascii.png")?,
            gui_widgets: self.load_rgba_texture("assets/minecraft/textures/gui/widgets.png")?,
            gui_icons: self.load_rgba_texture("assets/minecraft/textures/gui/icons.png")?,
            skin_steve: self.load_rgba_texture("assets/minecraft/textures/entity/steve.png")?,
        })
    }

    /// Load all core vanilla 1.8.9 mob skin textures (including `wither_skeleton`) from the archive.
    pub fn load_mob_textures(&mut self) -> Result<VanillaMobTextures, AssetError> {
        let mut skins = HashMap::with_capacity(VANILLA_MOB_SKIN_PATHS.len());
        for &(name, inner_path) in &VANILLA_MOB_SKIN_PATHS {
            let tex = self.load_rgba_texture(inner_path)?;
            skins.insert(name.to_owned(), tex);
        }
        Ok(VanillaMobTextures { skins })
    }

    /// Load all 14 vanilla 1.8.9 container GUI and menu background textures from the archive.
    pub fn load_screen_textures(&mut self) -> Result<VanillaScreenTextures, AssetError> {
        Ok(VanillaScreenTextures {
            inventory: self
                .load_rgba_texture("assets/minecraft/textures/gui/container/inventory.png")?,
            generic_54: self
                .load_rgba_texture("assets/minecraft/textures/gui/container/generic_54.png")?,
            crafting_table: self
                .load_rgba_texture("assets/minecraft/textures/gui/container/crafting_table.png")?,
            furnace: self
                .load_rgba_texture("assets/minecraft/textures/gui/container/furnace.png")?,
            options_background: self
                .load_rgba_texture("assets/minecraft/textures/gui/options_background.png")?,
            title_minecraft: self
                .load_rgba_texture("assets/minecraft/textures/gui/title/minecraft.png")?,
            creative_items: self.load_rgba_texture(
                "assets/minecraft/textures/gui/container/creative_inventory/tab_items.png",
            )?,
            creative_search: self.load_rgba_texture(
                "assets/minecraft/textures/gui/container/creative_inventory/tab_item_search.png",
            )?,
            creative_tabs: self.load_rgba_texture(
                "assets/minecraft/textures/gui/container/creative_inventory/tabs.png",
            )?,
            creative_inventory: self.load_rgba_texture(
                "assets/minecraft/textures/gui/container/creative_inventory/tab_inventory.png",
            )?,
            anvil: self
                .load_rgba_texture("assets/minecraft/textures/gui/container/anvil.png")?,
            enchanting_table: self.load_rgba_texture(
                "assets/minecraft/textures/gui/container/enchanting_table.png",
            )?,
            brewing_stand: self
                .load_rgba_texture("assets/minecraft/textures/gui/container/brewing_stand.png")?,
            dispenser: self
                .load_rgba_texture("assets/minecraft/textures/gui/container/dispenser.png")?,
            hopper: self
                .load_rgba_texture("assets/minecraft/textures/gui/container/hopper.png")?,
        })
    }

    /// Create a cached [`ModelResolver`] backed by this archive.
    pub fn model_resolver(&mut self) -> ModelResolver<'_> {
        ModelResolver::new(self)
    }

    /// List all archive entry paths starting with `prefix`, sorted lexicographically.
    pub fn list_entries_with_prefix(&self, prefix: &str) -> Vec<String> {
        let mut names: Vec<String> = (0..self.archive.len())
            .filter_map(|i| self.archive.name_for_index(i)?.ok())
            .filter(|n| n.starts_with(prefix) && !n.ends_with('/'))
            .map(|name| name.into_owned())
            .collect();
        names.sort();
        names
    }

    /// List all blockstate stem names (`assets/minecraft/blockstates/<name>.json`), sorted.
    pub fn list_blockstates(&self) -> Vec<String> {
        let mut names: Vec<String> = (0..self.archive.len())
            .filter_map(|i| self.archive.name_for_index(i)?.ok())
            .filter_map(|n| {
                n.strip_prefix("assets/minecraft/blockstates/")
                    .and_then(|s| s.strip_suffix(".json"))
                    .map(str::to_owned)
            })
            .collect();
        names.sort();
        names
    }

    /// List all block model stem names (`assets/minecraft/models/block/<name>.json`), sorted.
    pub fn list_block_models(&self) -> Vec<String> {
        let mut names: Vec<String> = (0..self.archive.len())
            .filter_map(|i| self.archive.name_for_index(i)?.ok())
            .filter_map(|n| {
                n.strip_prefix("assets/minecraft/models/block/")
                    .and_then(|s| s.strip_suffix(".json"))
                    .map(str::to_owned)
            })
            .collect();
        names.sort();
        names
    }

    /// Pack all `assets/minecraft/textures/blocks/*.png` (first 16x16 frame for animated strips)
    /// into a single power-of-two RGBA atlas for GPU rendering.
    ///
    /// Tile index `0` is reserved for `"__missing__"` (a 16x16 purple/black checkerboard).
    pub fn build_block_atlas(&mut self) -> Result<BlockAtlas, AssetError> {
        self.build_tile_atlas("assets/minecraft/textures/blocks/")
    }

    /// Pack all `assets/minecraft/textures/items/*.png` (first 16x16 frame for animated strips
    /// such as `clock` and `compass`) into a single power-of-two RGBA atlas for GPU rendering.
    ///
    /// Tile index `0` is reserved for `"__missing__"` (a 16x16 purple/black checkerboard).
    pub fn build_item_atlas(&mut self) -> Result<BlockAtlas, AssetError> {
        self.build_tile_atlas("assets/minecraft/textures/items/")
    }

    fn build_tile_atlas(&mut self, prefix: &str) -> Result<BlockAtlas, AssetError> {
        let mut names: Vec<String> = (0..self.archive.len())
            .filter_map(|i| self.archive.name_for_index(i)?.ok())
            .filter(|n| n.starts_with(prefix) && n.ends_with(".png"))
            .map(|name| name.into_owned())
            .collect();
        names.sort();

        let tile_size: u32 = 16;
        let mut decoded: Vec<(String, RgbaImage, u32)> = Vec::with_capacity(names.len());
        for path in &names {
            let bytes = self.read_bytes(path)?;
            let img = image::load_from_memory(&bytes)?.to_rgba8();
            let short_name = path
                .strip_prefix(prefix)
                .unwrap_or(path)
                .strip_suffix(".png")
                .unwrap_or(path)
                .to_owned();
            // Reserve native multi-cell blocks (e.g. 2x2 = 32x32 for vanilla `water_flow` / `lava_flow`)
            // whenever a sprite's square frame width is a clean multiple of `tile_size`.
            let w = img.width();
            let h = img.height();
            let span_cells = if w >= tile_size && h >= w && w % tile_size == 0 {
                (w / tile_size).max(1)
            } else {
                1
            };
            decoded.push((short_name, img, span_cells));
        }

        // Reserve cell (0, 0) for "__missing__", plus `span * span` cells for every sprite.
        let total_cells: u32 = 1 + decoded.iter().map(|(_, _, span)| span * span).sum::<u32>();
        let max_span: u32 = decoded.iter().map(|(_, _, span)| *span).max().unwrap_or(1);
        let mut grid_cols = ((total_cells as f32).sqrt().ceil() as u32)
            .max(max_span)
            .next_power_of_two()
            .max(1);

        // 2D occupancy grid allocator: ensures multi-cell sprites (32x32 flow textures) reserve all
        // `span x span` cells with zero overlap against any 16x16 neighbor.
        let placements = loop {
            let mut occupied = vec![false; (grid_cols as usize) * (grid_cols as usize)];
            occupied[0] = true; // Cell (0, 0) is always reserved for "__missing__".
            let mut placed: Vec<(u32, u32)> = Vec::with_capacity(decoded.len());
            let mut all_fit = true;

            for &(_, _, span) in &decoded {
                if span > grid_cols {
                    all_fit = false;
                    break;
                }
                let mut found = None;
                'search: for row in 0..=(grid_cols - span) {
                    for col in 0..=(grid_cols - span) {
                        let mut free = true;
                        'check: for dy in 0..span {
                            let base = ((row + dy) * grid_cols + col) as usize;
                            for dx in 0..span {
                                if occupied[base + dx as usize] {
                                    free = false;
                                    break 'check;
                                }
                            }
                        }
                        if free {
                            for dy in 0..span {
                                let base = ((row + dy) * grid_cols + col) as usize;
                                for dx in 0..span {
                                    occupied[base + dx as usize] = true;
                                }
                            }
                            found = Some((col, row));
                            break 'search;
                        }
                    }
                }
                if let Some(pos) = found {
                    placed.push(pos);
                } else {
                    all_fit = false;
                    break;
                }
            }

            if all_fit {
                break placed;
            }
            grid_cols *= 2;
        };

        let atlas_dim = grid_cols * tile_size;
        let mut atlas_img = RgbaImage::new(atlas_dim, atlas_dim);
        let mut tiles = HashMap::with_capacity(decoded.len() + 1);

        let inv = 1.0 / (atlas_dim as f32);
        // Tiny half-texel inset avoids atlas bleeding across neighboring tiles.
        let eps = 0.0001;

        // Paint tile 0: crisp 16x16 purple/black checkerboard ("__missing__").
        paint_missing_checkerboard(&mut atlas_img, 0, 0, tile_size);
        tiles.insert(
            MISSING_TEXTURE_NAME.to_owned(),
            AtlasTile {
                u0: eps,
                v0: eps,
                u1: (tile_size as f32) * inv - eps,
                v1: (tile_size as f32) * inv - eps,
                tile_index: 0,
            },
        );

        for ((short_name, img, span), (col, row)) in decoded.into_iter().zip(placements) {
            let tile_index = row * grid_cols + col;
            let ox = col * tile_size;
            let oy = row * tile_size;
            let tile_px = span * tile_size;

            // Blit frame 0 at native `tile_px x tile_px` resolution:
            // - 16x16 (and 16x16*N strips) copy frame 0 1:1 into 16x16.
            // - 32x32 (`water_flow`, `lava_flow`) copy frame 0 1:1 into 32x32 with zero downsampling.
            blit_first_frame_to_atlas(&img, &mut atlas_img, ox, oy, tile_px);

            tiles.insert(
                short_name,
                AtlasTile {
                    u0: (ox as f32) * inv + eps,
                    v0: (oy as f32) * inv + eps,
                    u1: ((ox + tile_px) as f32) * inv - eps,
                    v1: ((oy + tile_px) as f32) * inv - eps,
                    tile_index,
                },
            );
        }

        Ok(BlockAtlas {
            width: atlas_dim,
            height: atlas_dim,
            tile_size,
            grid_cols,
            rgba: atlas_img.into_raw(),
            tiles,
        })
    }
}

/// Blit the first square frame of `img` into `atlas_img` at `(ox, oy)` sized `tile_size x tile_size`.
///
/// When `img.width() > tile_size && img.height() >= img.width()` (e.g. vanilla `water_flow.png`
/// 32×1024 and `lava_flow.png` 32×512 whose frames are 32×32), cleanly box-filter downsamples
/// the entire `frame_dim × frame_dim` first frame to `tile_size × tile_size`.
fn blit_first_frame_to_atlas(
    img: &RgbaImage,
    atlas_img: &mut RgbaImage,
    ox: u32,
    oy: u32,
    tile_size: u32,
) {
    let w = img.width();
    let h = img.height();
    if w > tile_size && h >= w && tile_size > 0 {
        let frame_dim = w;
        for dy in 0..tile_size {
            let sy0 = (dy * frame_dim) / tile_size;
            let sy1 = (((dy + 1) * frame_dim) / tile_size).max(sy0 + 1).min(frame_dim);
            for dx in 0..tile_size {
                let sx0 = (dx * frame_dim) / tile_size;
                let sx1 = (((dx + 1) * frame_dim) / tile_size).max(sx0 + 1).min(frame_dim);
                let mut sum = [0u32; 4];
                let mut count = 0u32;
                for sy in sy0..sy1 {
                    for sx in sx0..sx1 {
                        let px = img.get_pixel(sx, sy);
                        sum[0] += u32::from(px[0]);
                        sum[1] += u32::from(px[1]);
                        sum[2] += u32::from(px[2]);
                        sum[3] += u32::from(px[3]);
                        count += 1;
                    }
                }
                let half = count / 2;
                atlas_img.put_pixel(
                    ox + dx,
                    oy + dy,
                    Rgba([
                        ((sum[0] + half) / count) as u8,
                        ((sum[1] + half) / count) as u8,
                        ((sum[2] + half) / count) as u8,
                        ((sum[3] + half) / count) as u8,
                    ]),
                );
            }
        }
    } else {
        let copy_w = w.min(tile_size);
        let copy_h = h.min(tile_size);
        for y in 0..copy_h {
            for x in 0..copy_w {
                atlas_img.put_pixel(ox + x, oy + y, *img.get_pixel(x, y));
            }
        }
    }
}

/// Paint the classic 16x16 purple (`#F800F8`) / black (`#000000`) 2x2 checkerboard tile.
fn paint_missing_checkerboard(img: &mut RgbaImage, ox: u32, oy: u32, tile_size: u32) {
    let half = (tile_size / 2).max(1);
    let purple = Rgba([248, 0, 248, 255]);
    let black = Rgba([0, 0, 0, 255]);
    for y in 0..tile_size {
        for x in 0..tile_size {
            let color = if ((x / half) + (y / half)) % 2 == 0 {
                purple
            } else {
                black
            };
            img.put_pixel(ox + x, oy + y, color);
        }
    }
}

/// Build vanilla 1.8.9's canonical 16×16 magenta (`#F800F8`) / black (`#000000`) 2×2 quadrant
/// missing texture (`TextureUtil.java:22-23, 306-310`).
pub fn vanilla_missing_texture() -> RgbaTexture {
    let mut img = RgbaImage::new(16, 16);
    paint_missing_checkerboard(&mut img, 0, 0, 16);
    RgbaTexture {
        width: 16,
        height: 16,
        rgba: img.into_raw(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn missing_checkerboard_pattern_is_crisp() {
        let mut img = RgbaImage::new(16, 16);
        paint_missing_checkerboard(&mut img, 0, 0, 16);
        assert_eq!(*img.get_pixel(0, 0), Rgba([248, 0, 248, 255]));
        assert_eq!(*img.get_pixel(7, 7), Rgba([248, 0, 248, 255]));
        assert_eq!(*img.get_pixel(8, 0), Rgba([0, 0, 0, 255]));
        assert_eq!(*img.get_pixel(0, 8), Rgba([0, 0, 0, 255]));
        assert_eq!(*img.get_pixel(8, 8), Rgba([248, 0, 248, 255]));
        assert_eq!(*img.get_pixel(15, 15), Rgba([248, 0, 248, 255]));
    }

    #[test]
    fn block_atlas_reserves_tile_zero_and_supports_lookup_helpers() {
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if !jar_path.exists() {
            eprintln!("skipping vanilla atlas test: client.zip not found");
            return;
        }

        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let atlas = assets.build_block_atlas().expect("build block atlas");

        // Tile 0 must be "__missing__".
        let missing = atlas
            .get_opt(MISSING_TEXTURE_NAME)
            .expect("__missing__ tile must be registered");
        assert_eq!(missing.tile_index, 0);

        // Unknown names return None from get_opt() and fall back to tile 0 in get().
        assert!(atlas.get_opt("definitely_not_a_real_block_texture").is_none());
        assert_eq!(atlas.get("definitely_not_a_real_block_texture"), missing);

        // Verify tile 0 pixels in the RGBA buffer are purple/black checkerboard.
        let pixel = |x: u32, y: u32| -> [u8; 4] {
            let idx = ((y * atlas.width + x) * 4) as usize;
            [
                atlas.rgba[idx],
                atlas.rgba[idx + 1],
                atlas.rgba[idx + 2],
                atlas.rgba[idx + 3],
            ]
        };
        assert_eq!(pixel(0, 0), [248, 0, 248, 255]);
        assert_eq!(pixel(8, 0), [0, 0, 0, 255]);
        assert_eq!(pixel(0, 8), [0, 0, 0, 255]);
        assert_eq!(pixel(8, 8), [248, 0, 248, 255]);

        // Vanilla block textures start at tile_index >= 1.
        let stone = atlas.get_opt("stone").expect("stone tile must exist");
        assert!(stone.tile_index >= 1);
        assert_eq!(atlas.get("stone"), stone);

        // list_names returns sorted tile names including "__missing__" and vanilla tiles.
        let names = atlas.list_names();
        assert!(names.len() > 300);
        assert!(names.contains(&MISSING_TEXTURE_NAME));
        assert!(names.contains(&"stone"));
        assert!(names.contains(&"grass_top"));
        assert!(names.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn loads_vanilla_189_gui_and_font_textures() {
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if !jar_path.exists() {
            eprintln!("skipping vanilla GUI textures test: client.zip not found");
            return;
        }

        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let gui = assets.load_gui_textures().expect("load GUI textures");

        assert_eq!((gui.font_ascii.width, gui.font_ascii.height), (128, 128));
        assert_eq!(gui.font_ascii.rgba.len(), 128 * 128 * 4);
        assert!(gui.font_ascii.rgba.iter().any(|&b| b != 0));

        assert_eq!((gui.gui_widgets.width, gui.gui_widgets.height), (256, 256));
        assert_eq!(gui.gui_widgets.rgba.len(), 256 * 256 * 4);
        assert!(gui.gui_widgets.rgba.iter().any(|&b| b != 0));

        assert_eq!((gui.gui_icons.width, gui.gui_icons.height), (256, 256));
        assert_eq!(gui.gui_icons.rgba.len(), 256 * 256 * 4);
        assert!(gui.gui_icons.rgba.iter().any(|&b| b != 0));

        assert_eq!((gui.skin_steve.width, gui.skin_steve.height), (64, 64));
        assert_eq!(gui.skin_steve.rgba.len(), 64 * 64 * 4);
        assert!(gui.skin_steve.rgba.iter().any(|&b| b != 0));
    }

    #[test]
    fn loads_all_14_vanilla_mob_skins() {
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if !jar_path.exists() {
            eprintln!("skipping vanilla mob skins test: client.zip not found");
            return;
        }

        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let mobs = assets.load_mob_textures().expect("load mob textures");

        let expected = [
            "steve",
            "pig",
            "cow",
            "sheep",
            "chicken",
            "creeper",
            "zombie",
            "skeleton",
            "wither_skeleton",
            "spider",
            "enderman",
            "villager",
            "wolf",
            "slime",
            "squid",
        ];
        assert_eq!(mobs.skins.len(), expected.len());

        for name in expected {
            let tex = mobs
                .get(name)
                .unwrap_or_else(|| panic!("missing mob skin '{name}'"));
            assert!(tex.width > 0, "mob skin '{name}' width must be non-zero");
            assert!(tex.height > 0, "mob skin '{name}' height must be non-zero");
            assert_eq!(
                tex.rgba.len(),
                (tex.width * tex.height * 4) as usize,
                "mob skin '{name}' RGBA length mismatch"
            );
            assert!(
                tex.rgba.iter().any(|&b| b != 0),
                "mob skin '{name}' should have non-zero pixel data"
            );
        }

        let names = mobs.list_names();
        assert_eq!(names.len(), 15);
        assert!(names.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn loads_vanilla_189_screen_textures() {
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if !jar_path.exists() {
            eprintln!("skipping vanilla screen textures test: client.zip not found");
            return;
        }

        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let screens = assets.load_screen_textures().expect("load screen textures");

        let textures = [
            ("inventory", &screens.inventory, (256, 256)),
            ("generic_54", &screens.generic_54, (256, 256)),
            ("crafting_table", &screens.crafting_table, (256, 256)),
            ("furnace", &screens.furnace, (256, 256)),
            ("options_background", &screens.options_background, (16, 16)),
            ("title_minecraft", &screens.title_minecraft, (256, 256)),
            ("creative_items", &screens.creative_items, (256, 256)),
            ("creative_search", &screens.creative_search, (256, 256)),
            ("creative_tabs", &screens.creative_tabs, (256, 256)),
            ("anvil", &screens.anvil, (256, 256)),
            ("enchanting_table", &screens.enchanting_table, (256, 256)),
            ("brewing_stand", &screens.brewing_stand, (256, 256)),
            ("dispenser", &screens.dispenser, (256, 256)),
            ("hopper", &screens.hopper, (256, 256)),
        ];
        assert_eq!(textures.len(), 14);

        for (label, tex, expected_dims) in textures {
            assert_eq!(
                (tex.width, tex.height),
                expected_dims,
                "screen texture '{label}' dimensions mismatch"
            );
            assert_eq!(
                tex.rgba.len(),
                (tex.width * tex.height * 4) as usize,
                "screen texture '{label}' RGBA length mismatch"
            );
            assert!(
                tex.rgba.iter().any(|&b| b != 0),
                "screen texture '{label}' should have non-zero pixel data"
            );
        }
    }

    #[test]
    fn builds_vanilla_189_item_atlas() {
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if !jar_path.exists() {
            eprintln!("skipping vanilla item atlas test: client.zip not found");
            return;
        }

        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let atlas = assets.build_item_atlas().expect("build item atlas");

        assert_eq!(atlas.width, atlas.height);
        assert!(atlas.width.is_power_of_two());
        assert_eq!(atlas.tile_size, 16);
        assert_eq!(atlas.rgba.len(), (atlas.width * atlas.height * 4) as usize);

        // Tile 0 is reserved for "__missing__".
        let missing = atlas
            .get_opt(MISSING_TEXTURE_NAME)
            .expect("__missing__ tile must be registered in item atlas");
        assert_eq!(missing.tile_index, 0);
        assert_eq!(atlas.get("definitely_not_an_item"), missing);

        // Vanilla 1.8.9 ships 227 item PNGs (+ 1 reserved missing tile = 228 total).
        let item_count = atlas.tiles.len() - 1;
        assert!(
            item_count >= 220,
            "expected 220+ vanilla 1.8.9 item icons, got {item_count}"
        );

        let mut seen_indices = std::collections::HashSet::new();
        for name in [
            "diamond_sword",
            "apple",
            "bow_standby",
            "ender_pearl",
            "diamond_pickaxe",
            "clock",
            "compass",
            "empty_armor_slot_helmet",
            "empty_armor_slot_chestplate",
            "empty_armor_slot_leggings",
            "empty_armor_slot_boots",
        ] {
            let tile = atlas
                .get_opt(name)
                .unwrap_or_else(|| panic!("expected item icon '{name}' in item atlas"));
            assert!(
                tile.tile_index >= 1,
                "item icon '{name}' must not map to missing tile 0"
            );
            assert!(
                seen_indices.insert(tile.tile_index),
                "item icon '{name}' must have a unique tile index"
            );
            assert_eq!(
                atlas.tile_size_px(name),
                Some(16),
                "item icon '{name}' must be packed at native 16x16"
            );

            // Verify at least one non-transparent pixel was copied into the tile slot.
            let col = tile.tile_index % atlas.grid_cols;
            let row = tile.tile_index / atlas.grid_cols;
            let ox = col * atlas.tile_size;
            let oy = row * atlas.tile_size;
            let mut has_visible_pixel = false;
            for y in 0..atlas.tile_size {
                for x in 0..atlas.tile_size {
                    let alpha = atlas.rgba[(((oy + y) * atlas.width + (ox + x)) * 4 + 3) as usize];
                    if alpha > 0 {
                        has_visible_pixel = true;
                        break;
                    }
                }
            }
            assert!(
                has_visible_pixel,
                "item icon '{name}' has no visible pixels in packed atlas"
            );
        }
    }

    #[test]
    fn block_atlas_destroy_stage_tiles_resolve_to_10_distinct_tiles() {
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if !jar_path.exists() {
            eprintln!("skipping destroy stage tiles test: client.zip not found");
            return;
        }

        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let atlas = assets.build_block_atlas().expect("build block atlas");

        let mut seen = std::collections::HashSet::new();
        for stage in 0u8..=9 {
            let tile = atlas.destroy_stage_tile(stage);
            let expected_name = format!("destroy_stage_{stage}");
            let exact = atlas
                .get_opt(&expected_name)
                .unwrap_or_else(|| panic!("missing '{expected_name}' in block atlas"));
            assert_eq!(tile, exact);
            assert!(
                tile.tile_index >= 1,
                "destroy stage {stage} must not resolve to missing tile 0"
            );
            assert!(
                seen.insert(tile.tile_index),
                "destroy stage {stage} tile_index {} duplicated",
                tile.tile_index
            );
        }
        assert_eq!(seen.len(), 10);

        // Stages above 9 clamp cleanly to stage 9.
        assert_eq!(atlas.destroy_stage_tile(10), atlas.destroy_stage_tile(9));
        assert_eq!(atlas.destroy_stage_tile(255), atlas.destroy_stage_tile(9));
    }

    #[test]
    fn block_atlas_packs_32x32_flow_frames_at_native_resolution_without_overlap() {
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if !jar_path.exists() {
            return;
        }
        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let atlas = assets.build_block_atlas().expect("build block atlas");

        // Verify ZERO grid-cell overlap across EVERY tile in the packed atlas.
        let total_cells = (atlas.grid_cols * atlas.grid_cols) as usize;
        let mut cell_owner: Vec<Option<String>> = vec![None; total_cells];
        for name in atlas.list_names() {
            let (ox, oy, w, h) = atlas
                .tile_rect_px(name)
                .unwrap_or_else(|| panic!("tile_rect_px missing for '{name}'"));
            assert_eq!(ox % atlas.tile_size, 0);
            assert_eq!(oy % atlas.tile_size, 0);
            assert_eq!(w % atlas.tile_size, 0);
            assert_eq!(h % atlas.tile_size, 0);
            let col0 = ox / atlas.tile_size;
            let row0 = oy / atlas.tile_size;
            let span_x = w / atlas.tile_size;
            let span_y = h / atlas.tile_size;
            assert!(col0 + span_x <= atlas.grid_cols);
            assert!(row0 + span_y <= atlas.grid_cols);
            for dy in 0..span_y {
                for dx in 0..span_x {
                    let idx = ((row0 + dy) * atlas.grid_cols + (col0 + dx)) as usize;
                    if let Some(prev) = &cell_owner[idx] {
                        panic!(
                            "cell ({}, {}) overlapped by '{prev}' and '{name}'",
                            col0 + dx,
                            row0 + dy
                        );
                    }
                    cell_owner[idx] = Some(name.to_owned());
                }
            }
        }

        // Standard 16x16 still sprites remain 16x16.
        for still in ["water_still", "lava_still", "stone"] {
            assert_eq!(atlas.tile_size_px(still), Some(16), "{still} must be 16x16");
        }

        // 32x32 flowing liquid sprites must be packed at exact native 32x32 with pixel-perfect frame 0.
        for name in ["water_flow", "lava_flow"] {
            let raw_bytes = assets
                .read_bytes(&format!("assets/minecraft/textures/blocks/{name}.png"))
                .expect("read flow png");
            let raw_img = image::load_from_memory(&raw_bytes).unwrap().to_rgba8();
            assert_eq!(raw_img.width(), 32);

            let (ox, oy, w, h) = atlas.tile_rect_px(name).expect("flow tile rect");
            assert_eq!((w, h), (32, 32), "{name} must reserve native 32x32 region");
            assert_eq!(atlas.tile_size_px(name), Some(32));

            let tile = atlas.get_opt(name).expect("flow tile in atlas");
            let uv_px_w = (tile.u1 - tile.u0) * atlas.width as f32;
            let uv_px_h = (tile.v1 - tile.v0) * atlas.height as f32;
            assert!(
                (uv_px_w - 32.0).abs() < 0.5 && (uv_px_h - 32.0).abs() < 0.5,
                "{name} UV span should cover 32x32 px, got {uv_px_w}x{uv_px_h}"
            );

            for sy in 0..32u32 {
                for sx in 0..32u32 {
                    let expected = raw_img.get_pixel(sx, sy).0;
                    let idx = (((oy + sy) * atlas.width + (ox + sx)) * 4) as usize;
                    let actual = [
                        atlas.rgba[idx],
                        atlas.rgba[idx + 1],
                        atlas.rgba[idx + 2],
                        atlas.rgba[idx + 3],
                    ];
                    assert_eq!(
                        actual, expected,
                        "{name} pixel ({sx}, {sy}) mismatch — must be copied at native 32x32 without downsampling"
                    );
                }
            }
        }
    }
}
