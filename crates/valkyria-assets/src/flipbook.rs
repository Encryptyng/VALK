//! 1-to-1 Minecraft 1.8.9 animated flipbook texture loader & 20 TPS sprite animator.
//!
//! Direct Rust port of vanilla 1.8.9:
//! - `net.minecraft.client.resources.data.AnimationMetadataSectionSerializer`
//! - `net.minecraft.client.resources.data.AnimationMetadataSection`
//! - `net.minecraft.client.resources.data.AnimationFrame`
//! - `net.minecraft.client.renderer.texture.TextureAtlasSprite`
//! - `net.minecraft.client.renderer.texture.TextureClock`
//! - `net.minecraft.client.renderer.texture.TextureCompass`
//!
//! Scans `assets/minecraft/textures/{blocks,items}/*.png.mcmeta` directly out of a user's
//! official `1.8.9.jar` / `client.zip`, extracts every vertically stacked animation frame,
//! advances standard, interpolated (`interpolate: true`), clock (`0..64`), and compass
//! (`0..32`) sprites at 20 TPS, and yields dirty RGBA8 patches ready for sub-rect
//! `wgpu::Queue::write_texture` uploads onto the GPU block/item texture atlas.

use std::f64::consts::{PI, TAU};
use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;

use serde_json::Value;
use thiserror::Error;
use zip::ZipArchive;

/// Archive directory prefix for vanilla 1.8.9 block textures and `.png.mcmeta` files.
pub const BLOCK_TEXTURES_PREFIX: &str = "assets/minecraft/textures/blocks/";
/// Archive directory prefix for vanilla 1.8.9 item textures and `.png.mcmeta` files.
pub const ITEM_TEXTURES_PREFIX: &str = "assets/minecraft/textures/items/";

/// Errors produced while loading or parsing Minecraft 1.8.9 flipbook animations.
#[derive(Debug, Error)]
pub enum FlipbookError {
    #[error("failed to open archive: {0}")]
    Io(#[from] std::io::Error),
    #[error("zip archive error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("png image decode error: {0}")]
    Image(#[from] image::ImageError),
    #[error("mcmeta json parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("missing texture in archive: {0}")]
    MissingTexture(String),
    #[error("invalid animation metadata for '{sprite}': {reason}")]
    InvalidMetadata { sprite: String, reason: String },
    #[error("invalid frame dimensions for '{sprite}': image {width}x{height}, frame {frame_width}x{frame_height}")]
    InvalidFrameDimensions {
        sprite: String,
        width: u32,
        height: u32,
        frame_width: u32,
        frame_height: u32,
    },
}

/// Which atlas domain an animated sprite belongs to (`blocks` vs `items`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AtlasDomain {
    Blocks,
    Items,
}

/// Vanilla 1.8.9 sprite animation driver kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpriteKind {
    /// Standard `.png.mcmeta` flipbook sprite (`TextureAtlasSprite.updateAnimation`).
    Standard,
    /// Live time-of-day clock sprite (`TextureClock.updateAnimation`, 64 frames in vanilla).
    Clock,
    /// Live spawn-pointing compass sprite (`TextureCompass.updateCompass`, 32 frames in vanilla).
    Compass,
}

/// A single entry in an animation's `frames` sequence, matching `AnimationFrame.java`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimationFrame {
    /// Zero-based index into the PNG's vertically stacked frame strip.
    pub index: usize,
    /// Optional per-frame duration in 20 TPS game ticks (`None` inherits `AnimationMetadata::frame_time`).
    pub time: Option<u32>,
}

/// Parsed `"animation"` section of a Minecraft 1.8.9 `*.png.mcmeta` file,
/// matching `AnimationMetadataSection.java` and `AnimationMetadataSectionSerializer.java`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimationMetadata {
    /// Default ticks per frame (`"frametime"`, default `1`, must be `>= 1`).
    pub frame_time: u32,
    /// Whether to linearly crossfade RGB between consecutive frames (`"interpolate"`, default `false`).
    pub interpolate: bool,
    /// Optional explicit frame width override (`"width"`, `None` when omitted / `-1`).
    pub frame_width: Option<u32>,
    /// Optional explicit frame height override (`"height"`, `None` when omitted / `-1`).
    pub frame_height: Option<u32>,
    /// Ordered frame playback sequence. Empty in raw metadata when `"frames"` is omitted;
    /// automatically expanded to `0..strip_frame_count` when bound to a PNG strip.
    pub frames: Vec<AnimationFrame>,
}

impl AnimationMetadata {
    /// Duration in ticks for playback step `frame_counter`, matching
    /// `AnimationMetadataSection.getFrameTimeSingle(int)`.
    pub fn frame_time_single(&self, frame_counter: usize) -> u32 {
        self.frames
            .get(frame_counter)
            .and_then(|f| f.time)
            .unwrap_or(self.frame_time)
            .max(1)
    }

    /// Strip frame index for playback step `frame_counter`, matching
    /// `AnimationMetadataSection.getFrameIndex(int)`.
    pub fn frame_index(&self, frame_counter: usize) -> usize {
        self.frames
            .get(frame_counter)
            .map(|f| f.index)
            .unwrap_or(frame_counter)
    }

    /// Whether playback step `frame_counter` specifies an explicit per-frame `"time"`.
    pub fn frame_has_time(&self, frame_counter: usize) -> bool {
        self.frames
            .get(frame_counter)
            .is_some_and(|f| f.time.is_some())
    }

    /// Number of playback steps in the frame sequence (`AnimationMetadataSection.getFrameCount`).
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }
}

/// Parse the `"animation"` section of a vanilla 1.8.9 `*.png.mcmeta` JSON document.
///
/// Mirrors `AnimationMetadataSectionSerializer.deserialize`:
/// - Returns `Ok(None)` if the JSON has no `"animation"` key (e.g., `"texture"`-only metadata).
/// - Validates `frametime >= 1`, `width >= 1`, `height >= 1`, `frames[i].index >= 0`,
///   and `frames[i].time >= 1` when present.
/// - Supports both plain integer frame entries (`16`) and object entries
///   (`{ "index": 16, "time": 4 }`).
pub fn parse_animation_mcmeta(
    sprite_name: &str,
    json_str: &str,
) -> Result<Option<AnimationMetadata>, FlipbookError> {
    let clean = json_str.strip_prefix('\u{FEFF}').unwrap_or(json_str);
    let root: Value = serde_json::from_str(clean)?;
    let root_obj = root
        .as_object()
        .ok_or_else(|| FlipbookError::InvalidMetadata {
            sprite: sprite_name.to_owned(),
            reason: "root metadata must be a JSON object".to_owned(),
        })?;

    let Some(anim_val) = root_obj.get("animation") else {
        return Ok(None);
    };

    let anim_obj = anim_val
        .as_object()
        .ok_or_else(|| FlipbookError::InvalidMetadata {
            sprite: sprite_name.to_owned(),
            reason: "'animation' section must be a JSON object".to_owned(),
        })?;

    let frame_time = match anim_obj.get("frametime") {
        None => 1u32,
        Some(v) => parse_positive_i32(sprite_name, "frametime", v)?,
    };

    let frame_width = match anim_obj.get("width") {
        None => None,
        Some(v) => Some(parse_positive_i32(sprite_name, "width", v)?),
    };

    let frame_height = match anim_obj.get("height") {
        None => None,
        Some(v) => Some(parse_positive_i32(sprite_name, "height", v)?),
    };

    let interpolate = match anim_obj.get("interpolate") {
        None => false,
        Some(v) => v.as_bool().ok_or_else(|| FlipbookError::InvalidMetadata {
            sprite: sprite_name.to_owned(),
            reason: "'interpolate' must be a boolean".to_owned(),
        })?,
    };

    let mut frames = Vec::new();
    if let Some(frames_val) = anim_obj.get("frames") {
        let arr = frames_val
            .as_array()
            .ok_or_else(|| FlipbookError::InvalidMetadata {
                sprite: sprite_name.to_owned(),
                reason: "'frames' must be a JSON array".to_owned(),
            })?;

        frames.reserve(arr.len());
        for (i, elem) in arr.iter().enumerate() {
            if let Some(frame) = parse_animation_frame(sprite_name, i, elem)? {
                frames.push(frame);
            }
        }
    }

    Ok(Some(AnimationMetadata {
        frame_time,
        interpolate,
        frame_width,
        frame_height,
        frames,
    }))
}

fn parse_positive_i32(
    sprite_name: &str,
    field: &str,
    value: &Value,
) -> Result<u32, FlipbookError> {
    let raw = value
        .as_i64()
        .ok_or_else(|| FlipbookError::InvalidMetadata {
            sprite: sprite_name.to_owned(),
            reason: format!("'{field}' must be an integer"),
        })?;
    if !(1..=i32::MAX as i64).contains(&raw) {
        return Err(FlipbookError::InvalidMetadata {
            sprite: sprite_name.to_owned(),
            reason: format!("'{field}' out of range [1, {}]: {raw}", i32::MAX),
        });
    }
    Ok(raw as u32)
}

fn parse_non_negative_index(
    sprite_name: &str,
    field: &str,
    value: &Value,
) -> Result<usize, FlipbookError> {
    let raw = value
        .as_i64()
        .ok_or_else(|| FlipbookError::InvalidMetadata {
            sprite: sprite_name.to_owned(),
            reason: format!("'{field}' must be an integer"),
        })?;
    if !(0..=i32::MAX as i64).contains(&raw) {
        return Err(FlipbookError::InvalidMetadata {
            sprite: sprite_name.to_owned(),
            reason: format!("'{field}' out of range [0, {}]: {raw}", i32::MAX),
        });
    }
    Ok(raw as usize)
}

fn parse_animation_frame(
    sprite_name: &str,
    slot: usize,
    elem: &Value,
) -> Result<Option<AnimationFrame>, FlipbookError> {
    if elem.is_number() {
        let index = parse_non_negative_index(sprite_name, &format!("frames[{slot}]"), elem)?;
        Ok(Some(AnimationFrame { index, time: None }))
    } else if let Some(obj) = elem.as_object() {
        let index_val = obj
            .get("index")
            .ok_or_else(|| FlipbookError::InvalidMetadata {
                sprite: sprite_name.to_owned(),
                reason: format!("frames[{slot}] object missing required 'index' field"),
            })?;
        let index =
            parse_non_negative_index(sprite_name, &format!("frames[{slot}].index"), index_val)?;
        let time = match obj.get("time") {
            None => None,
            Some(tv) => Some(parse_positive_i32(
                sprite_name,
                &format!("frames[{slot}].time"),
                tv,
            )?),
        };
        Ok(Some(AnimationFrame { index, time }))
    } else if elem.is_null() {
        // Matches AnimationMetadataSectionSerializer.parseAnimationFrame returning null
        // for non-primitive, non-object JSON elements.
        Ok(None)
    } else {
        Err(FlipbookError::InvalidMetadata {
            sprite: sprite_name.to_owned(),
            reason: format!("frames[{slot}] must be an integer or object"),
        })
    }
}

/// Extract vertically stacked animation frames from tightly packed RGBA8 image pixels.
///
/// Matches `TextureAtlasSprite.loadSprite`: by default each frame is a square
/// `width x width` tile stacked vertically (`frame_count = height / width`).
/// Optional `frame_width` / `frame_height` overrides from `.mcmeta` are also supported.
pub fn extract_rgba_frames(
    sprite_name: &str,
    img_width: u32,
    img_height: u32,
    rgba: &[u8],
    frame_width_override: Option<u32>,
    frame_height_override: Option<u32>,
) -> Result<(u32, u32, Vec<Vec<u8>>), FlipbookError> {
    let expected_len = (img_width as usize)
        .saturating_mul(img_height as usize)
        .saturating_mul(4);
    if img_width == 0 || img_height == 0 || rgba.len() != expected_len {
        return Err(FlipbookError::InvalidFrameDimensions {
            sprite: sprite_name.to_owned(),
            width: img_width,
            height: img_height,
            frame_width: frame_width_override.unwrap_or(img_width),
            frame_height: frame_height_override.unwrap_or(img_width),
        });
    }

    let frame_w = frame_width_override.unwrap_or(img_width);
    let frame_h = frame_height_override.unwrap_or(frame_w);

    if frame_w == 0 || frame_h == 0 || frame_w > img_width || frame_h > img_height {
        return Err(FlipbookError::InvalidFrameDimensions {
            sprite: sprite_name.to_owned(),
            width: img_width,
            height: img_height,
            frame_width: frame_w,
            frame_height: frame_h,
        });
    }

    let cols = img_width / frame_w;
    let rows = img_height / frame_h;
    let total_frames = (cols as usize) * (rows as usize);
    if total_frames == 0 {
        return Err(FlipbookError::InvalidFrameDimensions {
            sprite: sprite_name.to_owned(),
            width: img_width,
            height: img_height,
            frame_width: frame_w,
            frame_height: frame_h,
        });
    }

    let frame_byte_len = (frame_w as usize) * (frame_h as usize) * 4;
    let mut frames = Vec::with_capacity(total_frames);

    if frame_w == img_width {
        // Fast contiguous slice copy for standard vertical sprite strips.
        for row in 0..rows as usize {
            let start = row * frame_byte_len;
            let end = start + frame_byte_len;
            frames.push(rgba[start..end].to_vec());
        }
    } else {
        let img_stride = (img_width as usize) * 4;
        let row_bytes = (frame_w as usize) * 4;
        for row in 0..rows as usize {
            for col in 0..cols as usize {
                let mut frame = Vec::with_capacity(frame_byte_len);
                let x_off = col * row_bytes;
                for y in 0..frame_h as usize {
                    let src_start = (row * frame_h as usize + y) * img_stride + x_off;
                    frame.extend_from_slice(&rgba[src_start..src_start + row_bytes]);
                }
                frames.push(frame);
            }
        }
    }

    Ok((frame_w, frame_h, frames))
}

/// Vanilla 1.8.9 `WorldProvider.calculateCelestialAngle(long worldTime, float partialTicks)`.
///
/// Returns a normalized angle in `[0.0, 1.0)` where `0.0` is noon (`time_of_day == 6000`)
/// and `0.5` is midnight (`time_of_day == 18000`).
pub fn calculate_celestial_angle(world_time: i64, partial_ticks: f32) -> f32 {
    let time_of_day = world_time.rem_euclid(24_000) as f32;
    let mut f = (time_of_day + partial_ticks) / 24_000.0 - 0.25;
    if f < 0.0 {
        f += 1.0;
    }
    if f > 1.0 {
        f -= 1.0;
    }
    let f1 = 1.0 - (((f as f64) * PI).cos() + 1.0) as f32 / 2.0;
    f + (f1 - f) / 3.0
}

/// Metadata + pixel patch emitted when a sprite updates on a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyFlipbookPatch<'a> {
    /// Tile short name matching `BlockAtlas` keys (e.g. `"water_still"`, `"clock"`, `"compass"`).
    pub tile_name: &'a str,
    /// Whether this tile belongs to the block atlas or the item atlas.
    pub domain: AtlasDomain,
    /// Patch width in pixels (`16` for standard tiles, `32` for `water_flow` / `lava_flow`).
    pub width: u32,
    /// Patch height in pixels (`16` for standard tiles, `32` for `water_flow` / `lava_flow`).
    pub height: u32,
    /// Tightly packed RGBA8 pixel data (`width * height * 4` bytes).
    pub rgba: &'a [u8],
}

impl DirtyFlipbookPatch<'_> {
    /// Extract a tightly packed `tile_size x tile_size` RGBA8 sub-rectangle from the top-left
    /// of this patch.
    ///
    /// If `self.width == tile_size && self.height == tile_size` (including `32x32` for native
    /// `water_flow` / `lava_flow` slots), returns an exact 1:1 copy of `self.rgba`.
    pub fn copy_for_tile_size(&self, tile_size: u32) -> Vec<u8> {
        if self.width == tile_size && self.height == tile_size {
            return self.rgba.to_vec();
        }
        let copy_w = self.width.min(tile_size) as usize;
        let copy_h = self.height.min(tile_size) as usize;
        let dst_stride = (tile_size as usize) * 4;
        let src_stride = (self.width as usize) * 4;
        let mut out = vec![0u8; (tile_size as usize) * dst_stride];
        for y in 0..copy_h {
            let src = y * src_stride;
            let dst = y * dst_stride;
            out[dst..dst + copy_w * 4].copy_from_slice(&self.rgba[src..src + copy_w * 4]);
        }
        out
    }

    /// Resolve this patch's native `(ox, oy, tile_px, rgba)` upload tuple against `atlas`.
    ///
    /// Inspects the tile's actual packed dimensions in `atlas` (`BlockAtlas::tile_rect_px`):
    /// - For native `32x32` slots (`water_flow`, `lava_flow`), returns the full native `32x32`
    ///   RGBA8 buffer (`4096` bytes) with zero downsampling or cropping.
    /// - For standard `16x16` slots, returns the `16x16` RGBA8 buffer (`1024` bytes).
    pub fn copy_for_atlas(&self, atlas: &crate::BlockAtlas) -> Option<(u32, u32, u32, Vec<u8>)> {
        let (ox, oy, tile_w, tile_h) = atlas.tile_rect_px(self.tile_name)?;
        let target_px = tile_w.min(tile_h);
        if target_px == 0 {
            return None;
        }
        Some((ox, oy, target_px, self.copy_for_tile_size(target_px)))
    }

    /// Blit this patch directly into the CPU-side `atlas.rgba` buffer at the tile's native
    /// packed dimensions (`32x32` for `water_flow`/`lava_flow`, `16x16` for standard sprites).
    pub fn apply_to_atlas(&self, atlas: &mut crate::BlockAtlas) -> Option<(u32, u32, u32, u32)> {
        atlas.write_tile_rgba(self.tile_name, self.width, self.height, self.rgba)
    }
}

/// A single animated vanilla 1.8.9 texture sprite with extracted RGBA8 frames and runtime state.
#[derive(Debug, Clone)]
pub struct FlipbookSprite {
    /// Short tile name (e.g. `"water_still"`, `"prismarine_rough"`, `"clock"`, `"compass"`).
    pub name: String,
    /// Atlas domain (`Blocks` or `Items`).
    pub domain: AtlasDomain,
    /// Sprite driver kind (`Standard`, `Clock`, or `Compass`).
    pub kind: SpriteKind,
    /// Single-frame width in pixels (`16` or `32` in vanilla 1.8.9).
    pub frame_width: u32,
    /// Single-frame height in pixels (`16` or `32` in vanilla 1.8.9).
    pub frame_height: u32,
    /// Parsed animation metadata (with `frames` expanded if originally omitted).
    pub metadata: AnimationMetadata,
    /// Extracted RGBA8 frames indexed by raw strip frame index (`0..strip_frame_count`).
    pub frames: Vec<Vec<u8>>,
    /// Current tick counter within the active frame (`TextureAtlasSprite.tickCounter`).
    pub tick_counter: u32,
    /// Current playback frame index (`TextureAtlasSprite.frameCounter`).
    pub frame_counter: usize,
    /// Reusable scratch buffer for `interpolate: true` crossfade output.
    interpolated_rgba: Vec<u8>,
    /// True when `interpolated_rgba` holds the most recently computed frame.
    using_interpolated: bool,
    /// Live angle state for `TextureClock` (revolutions) and `TextureCompass` (radians).
    pub current_angle: f64,
    /// Live angular velocity state for `TextureClock` and `TextureCompass`.
    pub angle_delta: f64,
    /// Deterministic PRNG state for non-surface-world (Nether/End) clock/compass spinning.
    rng_state: u64,
}

impl FlipbookSprite {
    /// Build a [`FlipbookSprite`] from decoded RGBA8 strip pixels and parsed `.png.mcmeta`.
    pub fn from_rgba(
        name: impl Into<String>,
        domain: AtlasDomain,
        img_width: u32,
        img_height: u32,
        rgba: &[u8],
        mut metadata: AnimationMetadata,
    ) -> Result<Self, FlipbookError> {
        let name = name.into();
        let (frame_width, frame_height, frames) = extract_rgba_frames(
            &name,
            img_width,
            img_height,
            rgba,
            metadata.frame_width,
            metadata.frame_height,
        )?;

        let strip_count = frames.len();
        if metadata.frames.is_empty() {
            // TextureAtlasSprite.loadSprite lines 238-245: default sequence 0..strip_count.
            metadata.frames = (0..strip_count)
                .map(|index| AnimationFrame { index, time: None })
                .collect();
        } else {
            // TextureAtlasSprite.loadSprite lines 227-230: validate every referenced frame index.
            for frame in &metadata.frames {
                if frame.index >= strip_count {
                    return Err(FlipbookError::InvalidMetadata {
                        sprite: name,
                        reason: format!(
                            "invalid frame index {} (texture only has {} frames)",
                            frame.index, strip_count
                        ),
                    });
                }
            }
        }

        let kind = match (domain, name.as_str()) {
            (AtlasDomain::Items, "clock") => SpriteKind::Clock,
            (AtlasDomain::Items, "compass") => SpriteKind::Compass,
            _ => SpriteKind::Standard,
        };

        let interpolated_rgba = if metadata.interpolate {
            vec![0u8; (frame_width as usize) * (frame_height as usize) * 4]
        } else {
            Vec::new()
        };

        let rng_state = match kind {
            SpriteKind::Clock => 0xC10C_CAFE_1890_0001u64,
            SpriteKind::Compass => 0xC039_A551_1890_0002u64,
            SpriteKind::Standard => 0x57A0_DA7D_1890_0003u64,
        };

        Ok(Self {
            name,
            domain,
            kind,
            frame_width,
            frame_height,
            metadata,
            frames,
            tick_counter: 0,
            frame_counter: 0,
            interpolated_rgba,
            using_interpolated: false,
            current_angle: 0.0,
            angle_delta: 0.0,
            rng_state,
        })
    }

    /// Number of raw square frames extracted from the PNG strip.
    pub fn strip_frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Number of playback steps in the animation sequence.
    pub fn sequence_len(&self) -> usize {
        if self.metadata.frame_count() == 0 {
            self.frames.len()
        } else {
            self.metadata.frame_count()
        }
    }

    /// Active raw frame index (`0..strip_frame_count()`) currently displayed by this sprite.
    pub fn current_frame_index(&self) -> usize {
        match self.kind {
            SpriteKind::Standard => self.metadata.frame_index(self.frame_counter),
            SpriteKind::Clock | SpriteKind::Compass => self.frame_counter,
        }
    }

    /// Whether the current pixel buffer is an interpolated blend between two consecutive frames.
    pub fn is_currently_interpolated(&self) -> bool {
        self.using_interpolated
    }

    /// Tightly packed RGBA8 pixels for the sprite's current frame (or interpolated blend).
    pub fn current_rgba(&self) -> &[u8] {
        if self.using_interpolated {
            &self.interpolated_rgba
        } else {
            &self.frames[self.current_frame_index()]
        }
    }

    /// Reset animation counters and clock/compass angular state back to initial values.
    pub fn reset(&mut self) {
        self.tick_counter = 0;
        self.frame_counter = 0;
        self.using_interpolated = false;
        self.current_angle = 0.0;
        self.angle_delta = 0.0;
    }

    /// Advance a standard flipbook sprite by 1 tick (at 20 TPS), matching
    /// `TextureAtlasSprite.updateAnimation()` and `updateAnimationInterpolated()`.
    ///
    /// Returns `true` if the sprite's visible pixel buffer changed and should be re-uploaded.
    pub fn tick_standard(&mut self) -> bool {
        if self.frames.is_empty() {
            return false;
        }

        self.tick_counter += 1;
        let frame_time = self.metadata.frame_time_single(self.frame_counter);

        if self.tick_counter >= frame_time {
            let prev_idx = self.metadata.frame_index(self.frame_counter);
            let seq_len = self.sequence_len();
            self.frame_counter = (self.frame_counter + 1) % seq_len;
            self.tick_counter = 0;
            let next_idx = self.metadata.frame_index(self.frame_counter);
            self.using_interpolated = false;

            prev_idx != next_idx && next_idx < self.frames.len()
        } else if self.metadata.interpolate {
            self.update_interpolated(frame_time)
        } else {
            false
        }
    }

    /// Exact 1-to-1 port of `TextureAtlasSprite.updateAnimationInterpolated()`.
    ///
    /// Linearly crossfades RGB channels between the current frame (`weight = 1.0 - tick / frame_time`)
    /// and the next sequence frame (`1.0 - weight`), preserving the current frame's alpha channel
    /// (`var10 & 0xFF000000 | r << 16 | g << 8 | b`).
    fn update_interpolated(&mut self, frame_time: u32) -> bool {
        let weight = 1.0 - (self.tick_counter as f64) / (frame_time as f64);
        let inv_weight = 1.0 - weight;

        let cur_idx = self.metadata.frame_index(self.frame_counter);
        let seq_len = self.sequence_len();
        let next_idx = self.metadata.frame_index((self.frame_counter + 1) % seq_len);

        if cur_idx == next_idx || cur_idx >= self.frames.len() || next_idx >= self.frames.len() {
            self.using_interpolated = false;
            return false;
        }

        let cur = &self.frames[cur_idx];
        let nxt = &self.frames[next_idx];
        if cur.len() != nxt.len() {
            self.using_interpolated = false;
            return false;
        }

        if self.interpolated_rgba.len() != cur.len() {
            self.interpolated_rgba.resize(cur.len(), 0);
        }

        for ((out_px, cur_px), nxt_px) in self
            .interpolated_rgba
            .chunks_exact_mut(4)
            .zip(cur.chunks_exact(4))
            .zip(nxt.chunks_exact(4))
        {
            out_px[0] = ((cur_px[0] as f64) * weight + (nxt_px[0] as f64) * inv_weight)
                .clamp(0.0, 255.0) as u8;
            out_px[1] = ((cur_px[1] as f64) * weight + (nxt_px[1] as f64) * inv_weight)
                .clamp(0.0, 255.0) as u8;
            out_px[2] = ((cur_px[2] as f64) * weight + (nxt_px[2] as f64) * inv_weight)
                .clamp(0.0, 255.0) as u8;
            // Vanilla TextureAtlasSprite.java line 166 preserves the current frame's alpha.
            out_px[3] = cur_px[3];
        }

        self.using_interpolated = true;
        true
    }

    /// Exact 1-to-1 port of `TextureClock.updateAnimation()`.
    ///
    /// - `celestial_angle`: normalized sky angle in `[0.0, 1.0)` (`0.0` = noon, `0.5` = midnight).
    /// - `is_surface_world`: `true` in Overworld; `false` in Nether/End (causes erratic spin).
    /// - `snap`: when `true`, snaps `current_angle` immediately to the target without wobble.
    ///
    /// Returns `true` if `frame_counter` changed and the clock tile should be re-uploaded.
    pub fn tick_clock(
        &mut self,
        celestial_angle: f32,
        is_surface_world: bool,
        snap: bool,
        world_time: i64,
    ) -> bool {
        if self.frames.is_empty() {
            return false;
        }

        let target = if is_surface_world {
            if celestial_angle.is_finite() {
                celestial_angle as f64
            } else {
                0.0
            }
        } else {
            self.next_unit_random(world_time)
        };

        if snap {
            self.current_angle = target;
            self.angle_delta = 0.0;
        } else {
            let mut diff = target - self.current_angle;
            if diff.abs() > 16.0 {
                diff = (diff + 0.5).rem_euclid(1.0) - 0.5;
            } else {
                while diff < -0.5 {
                    diff += 1.0;
                }
                while diff >= 0.5 {
                    diff -= 1.0;
                }
            }
            diff = diff.clamp(-1.0, 1.0);
            self.angle_delta += diff * 0.1;
            self.angle_delta *= 0.8;
            self.current_angle += self.angle_delta;
        }

        let count = self.frames.len() as i64;
        let next_frame =
            (((self.current_angle + 1.0) * (count as f64)) as i64).rem_euclid(count) as usize;
        self.using_interpolated = false;

        if next_frame != self.frame_counter {
            self.frame_counter = next_frame;
            true
        } else {
            false
        }
    }

    /// Exact 1-to-1 port of `TextureCompass.updateCompass()`.
    ///
    /// - `player_pos`: `[x, y, z]` world coordinates of the player.
    /// - `player_yaw`: Minecraft yaw in degrees (`0` = South/+Z, `90` = West/-X, `180` = North/-Z).
    /// - `spawn_pos`: `[x, y, z]` world spawn coordinates.
    /// - `is_surface_world`: `true` in Overworld; `false` in Nether/End (causes erratic spin).
    /// - `snap`: matches vanilla `TextureCompass.updateCompass(..., boolean noWobble)` (`var9`).
    ///
    /// Returns `true` if `frame_counter` changed and the compass tile should be re-uploaded.
    pub fn tick_compass(
        &mut self,
        player_pos: [f64; 3],
        player_yaw: f32,
        spawn_pos: [f64; 3],
        is_surface_world: bool,
        snap: bool,
        world_time: i64,
    ) -> bool {
        if self.frames.is_empty() {
            return false;
        }

        let target = if is_surface_world {
            let dx = spawn_pos[0] - player_pos[0];
            let dz = spawn_pos[2] - player_pos[2];
            let yaw = if player_yaw.is_finite() {
                (player_yaw as f64) % 360.0
            } else {
                0.0
            };
            if dx.is_finite() && dz.is_finite() {
                -((yaw - 90.0) * PI / 180.0 - dz.atan2(dx))
            } else {
                0.0
            }
        } else {
            self.next_unit_random(world_time) * TAU
        };

        if snap {
            self.current_angle = target;
            self.angle_delta = 0.0;
        } else {
            let mut diff = target - self.current_angle;
            if diff.abs() > 16.0 * TAU {
                diff = (diff + PI).rem_euclid(TAU) - PI;
            } else {
                while diff < -PI {
                    diff += TAU;
                }
                while diff >= PI {
                    diff -= TAU;
                }
            }
            diff = diff.clamp(-1.0, 1.0);
            self.angle_delta += diff * 0.1;
            self.angle_delta *= 0.8;
            self.current_angle += self.angle_delta;
        }

        let count = self.frames.len() as i64;
        let next_frame =
            (((self.current_angle / TAU + 1.0) * (count as f64)) as i64).rem_euclid(count) as usize;
        self.using_interpolated = false;

        if next_frame != self.frame_counter {
            self.frame_counter = next_frame;
            true
        } else {
            false
        }
    }

    fn next_unit_random(&mut self, world_time: i64) -> f64 {
        // SplitMix64 step mixed with world_time for deterministic non-surface-world spin.
        self.rng_state = self
            .rng_state
            .wrapping_add(0x9E37_79B9_7F4A_7C15u64 ^ (world_time as u64));
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        // Convert top 53 bits to uniform f64 in [0.0, 1.0).
        ((z >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }
}

/// Manages all vanilla 1.8.9 animated block and item sprites and advances them at 20 TPS.
///
/// Mirrors `TextureMap.updateAnimations()`, emitting only the dirty `(tile_name, &[u8])`
/// RGBA8 patches whose pixels actually changed on the current tick so the renderer can
/// issue minimal `wgpu::Queue::write_texture` sub-rect updates on the GPU atlas.
#[derive(Debug, Clone)]
pub struct FlipbookAnimator {
    sprites: Vec<FlipbookSprite>,
    last_world_time: i64,
    total_ticks: u64,
}

impl FlipbookAnimator {
    /// Construct a [`FlipbookAnimator`] from an already-assembled list of sprites.
    pub fn from_sprites(mut sprites: Vec<FlipbookSprite>) -> Self {
        sprites.sort_by(|a, b| a.domain.cmp(&b.domain).then_with(|| a.name.cmp(&b.name)));
        Self {
            sprites,
            last_world_time: 0,
            total_ticks: 0,
        }
    }

    /// Open a Minecraft 1.8.9 client archive (`1.8.9.jar` / `client.zip`) and load every
    /// animated block and item texture that carries an `"animation"` `.png.mcmeta`.
    pub fn load_from_jar(path: impl AsRef<Path>) -> Result<Self, FlipbookError> {
        let file = File::open(path)?;
        let mut archive = ZipArchive::new(file)?;
        Self::load_from_archive(&mut archive)
    }

    /// Scan an already-open [`ZipArchive`] for all animated `blocks/*.png.mcmeta` and
    /// `items/*.png.mcmeta` textures and extract all of their RGBA8 animation frames.
    pub fn load_from_archive<R: Read + Seek>(
        archive: &mut ZipArchive<R>,
    ) -> Result<Self, FlipbookError> {
        let mut candidates: Vec<(AtlasDomain, String, String)> = Vec::new();

        for i in 0..archive.len() {
            let Some(entry_name) = archive.name_for_index(i).transpose()? else {
                continue;
            };
            if !entry_name.ends_with(".png.mcmeta") {
                continue;
            }
            if let Some(stem) = entry_name
                .strip_prefix(BLOCK_TEXTURES_PREFIX)
                .and_then(|s| s.strip_suffix(".png.mcmeta"))
            {
                candidates.push((AtlasDomain::Blocks, stem.to_owned(), entry_name.into_owned()));
            } else if let Some(stem) = entry_name
                .strip_prefix(ITEM_TEXTURES_PREFIX)
                .and_then(|s| s.strip_suffix(".png.mcmeta"))
            {
                candidates.push((AtlasDomain::Items, stem.to_owned(), entry_name.into_owned()));
            }
        }

        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let mut sprites = Vec::with_capacity(candidates.len());
        for (domain, tile_name, mcmeta_path) in candidates {
            let mcmeta_bytes = read_zip_entry(archive, &mcmeta_path)?;
            let mcmeta_text = String::from_utf8_lossy(&mcmeta_bytes);
            let Some(metadata) = parse_animation_mcmeta(&tile_name, &mcmeta_text)? else {
                continue;
            };

            let png_path = mcmeta_path
                .strip_suffix(".mcmeta")
                .unwrap_or(&mcmeta_path)
                .to_owned();
            let png_bytes = read_zip_entry(archive, &png_path)
                .map_err(|_| FlipbookError::MissingTexture(png_path.clone()))?;
            let img = image::load_from_memory(&png_bytes)?.to_rgba8();
            let (width, height) = (img.width(), img.height());
            let sprite = FlipbookSprite::from_rgba(
                tile_name,
                domain,
                width,
                height,
                &img.into_raw(),
                metadata,
            )?;
            sprites.push(sprite);
        }

        Ok(Self {
            sprites,
            last_world_time: 0,
            total_ticks: 0,
        })
    }

    /// Load all animated `blocks/*.png` and `items/*.png` sprites across a [`crate::resource_packs::ResourcePackStack`]
    /// following vanilla 1.8.9 `FallbackResourceManager.getResource` `.mcmeta` pairing rules.
    ///
    /// - Higher-priority overlay packs override lower-priority packs and vanilla base sprites.
    /// - Custom pack animations (e.g. animated `diamond`, `emerald`, `gold_ingot`, `glowstone`,
    ///   `torch_on`, `furnace_front_on`) are discovered automatically alongside untouched vanilla
    ///   animations (`portal`, `clock`, `compass`).
    /// - If a higher-priority pack replaces a `.png` without shipping a paired `.png.mcmeta`,
    ///   vanilla's lower-priority `.mcmeta` is NOT inherited onto the static replacement image
    ///   (matching `FallbackResourceManager.java:40-54`).
    pub fn load_from_stack(
        stack: &crate::resource_packs::ResourcePackStack,
    ) -> Result<Self, FlipbookError> {
        let mut sprites = Vec::new();
        for (domain, prefix) in [
            (AtlasDomain::Blocks, BLOCK_TEXTURES_PREFIX),
            (AtlasDomain::Items, ITEM_TEXTURES_PREFIX),
        ] {
            for png_path in stack.list_entries(prefix) {
                let Some(tile_name) = png_path
                    .strip_prefix(prefix)
                    .and_then(|s| s.strip_suffix(".png"))
                else {
                    continue;
                };
                if tile_name.is_empty() {
                    continue;
                }
                let Some(resolved) = stack.resolve_entry(&png_path) else {
                    continue;
                };
                let Some(mcmeta_bytes) = resolved.mcmeta else {
                    continue;
                };
                let mcmeta_text = String::from_utf8_lossy(&mcmeta_bytes);
                let Some(metadata) = parse_animation_mcmeta(tile_name, &mcmeta_text)? else {
                    continue;
                };

                let img = image::load_from_memory(&resolved.data)?.to_rgba8();
                let (width, height) = (img.width(), img.height());
                let sprite = FlipbookSprite::from_rgba(
                    tile_name,
                    domain,
                    width,
                    height,
                    &img.into_raw(),
                    metadata,
                )?;
                sprites.push(sprite);
            }
        }

        Ok(Self::from_sprites(sprites))
    }

    /// Best-effort variant of [`Self::load_from_stack`] that skips individual malformed `.mcmeta`
    /// or undecodable sprite strips (matching vanilla `TextureMap.java:114-120` fault tolerance)
    /// while returning all valid animated sprites plus any skipped sprite names.
    pub fn load_from_stack_lenient(
        stack: &crate::resource_packs::ResourcePackStack,
    ) -> (Self, Vec<(String, FlipbookError)>) {
        let mut sprites = Vec::new();
        let mut errors = Vec::new();
        for (domain, prefix) in [
            (AtlasDomain::Blocks, BLOCK_TEXTURES_PREFIX),
            (AtlasDomain::Items, ITEM_TEXTURES_PREFIX),
        ] {
            for png_path in stack.list_entries(prefix) {
                let Some(tile_name) = png_path
                    .strip_prefix(prefix)
                    .and_then(|s| s.strip_suffix(".png"))
                else {
                    continue;
                };
                if tile_name.is_empty() {
                    continue;
                }
                let Some(resolved) = stack.resolve_entry(&png_path) else {
                    continue;
                };
                let Some(mcmeta_bytes) = resolved.mcmeta else {
                    continue;
                };
                let mcmeta_text = String::from_utf8_lossy(&mcmeta_bytes);
                let metadata = match parse_animation_mcmeta(tile_name, &mcmeta_text) {
                    Ok(Some(m)) => m,
                    Ok(None) => continue,
                    Err(e) => {
                        errors.push((png_path, e));
                        continue;
                    }
                };
                let img = match image::load_from_memory(&resolved.data) {
                    Ok(decoded) => decoded.to_rgba8(),
                    Err(e) => {
                        errors.push((png_path, FlipbookError::Image(e)));
                        continue;
                    }
                };
                let (width, height) = (img.width(), img.height());
                match FlipbookSprite::from_rgba(
                    tile_name,
                    domain,
                    width,
                    height,
                    &img.into_raw(),
                    metadata,
                ) {
                    Ok(sprite) => sprites.push(sprite),
                    Err(e) => errors.push((png_path, e)),
                }
            }
        }
        (Self::from_sprites(sprites), errors)
    }

    /// Number of loaded animated sprites (`11` in vanilla 1.8.9: 9 block + 2 item).
    pub fn len(&self) -> usize {
        self.sprites.len()
    }

    /// Returns `true` if no animated sprites are loaded.
    pub fn is_empty(&self) -> bool {
        self.sprites.is_empty()
    }

    /// Read-only slice of all loaded animated sprites.
    pub fn sprites(&self) -> &[FlipbookSprite] {
        &self.sprites
    }

    /// All loaded sprite tile names in deterministic `(domain, name)` order.
    pub fn sprite_names(&self) -> Vec<&str> {
        self.sprites.iter().map(|s| s.name.as_str()).collect()
    }

    /// Look up a sprite by short tile name (e.g. `"water_still"`, `"clock"`, `"compass"`).
    pub fn get(&self, name: &str) -> Option<&FlipbookSprite> {
        self.sprites.iter().find(|s| s.name == name)
    }

    /// Look up a sprite mutably by short tile name.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut FlipbookSprite> {
        self.sprites.iter_mut().find(|s| s.name == name)
    }

    /// Look up a sprite by both atlas domain and short tile name.
    pub fn get_in_domain(&self, domain: AtlasDomain, name: &str) -> Option<&FlipbookSprite> {
        self.sprites
            .iter()
            .find(|s| s.domain == domain && s.name == name)
    }

    /// Total number of 20 TPS ticks processed so far.
    pub fn total_ticks(&self) -> u64 {
        self.total_ticks
    }

    /// Most recent `world_time` supplied to [`Self::tick_all`].
    pub fn last_world_time(&self) -> i64 {
        self.last_world_time
    }

    /// Return initial RGBA8 patches for every loaded sprite (useful right after atlas creation
    /// so custom-offset sprites such as `fire_layer_0`, which starts at strip frame 16, match
    /// their exact initial frame).
    pub fn initial_patches(&self) -> Vec<DirtyFlipbookPatch<'_>> {
        self.sprites
            .iter()
            .map(|sprite| DirtyFlipbookPatch {
                tile_name: sprite.name.as_str(),
                domain: sprite.domain,
                width: sprite.frame_width,
                height: sprite.frame_height,
                rgba: sprite.current_rgba(),
            })
            .collect()
    }

    /// Blit every sprite's initial frame for `domain` directly into `atlas` at each tile's native
    /// packed dimensions (`32x32` for `water_flow`/`lava_flow`, `16x16` for standard sprites).
    pub fn apply_initial_to_atlas(
        &self,
        domain: AtlasDomain,
        atlas: &mut crate::BlockAtlas,
    ) -> usize {
        let patches = self.initial_patches();
        Self::apply_patches_to_atlas(&patches, domain, atlas)
    }

    /// Blit a slice of dirty patches matching `domain` directly into `atlas` at each tile's native
    /// packed dimensions (`32x32` for `water_flow`/`lava_flow`, `16x16` for standard sprites).
    pub fn apply_patches_to_atlas(
        patches: &[DirtyFlipbookPatch<'_>],
        domain: AtlasDomain,
        atlas: &mut crate::BlockAtlas,
    ) -> usize {
        let mut applied = 0usize;
        for patch in patches {
            if patch.domain == domain && patch.apply_to_atlas(atlas).is_some() {
                applied += 1;
            }
        }
        applied
    }

    /// Advance all animated sprites by 1 game tick (20 TPS) in the Overworld (`is_surface_world = true`),
    /// returning `(tile_name, rgba_bytes)` for every sprite whose pixel buffer changed on this tick.
    ///
    /// Each returned byte slice is tightly packed RGBA8 (`sprite.frame_width * sprite.frame_height * 4`
    /// bytes), ready for direct `wgpu::Queue::write_texture` sub-rect updates on the GPU atlas.
    pub fn tick_all(
        &mut self,
        world_time: i64,
        celestial_angle: f32,
        player_pos: [f64; 3],
        player_yaw: f32,
        spawn_pos: [f64; 3],
    ) -> Vec<(&str, &[u8])> {
        self.tick_all_patches(
            world_time,
            celestial_angle,
            player_pos,
            player_yaw,
            spawn_pos,
            true,
        )
        .into_iter()
        .map(|patch| (patch.tile_name, patch.rgba))
        .collect()
    }

    /// Advance all animated sprites by 1 game tick (20 TPS) with explicit dimension context
    /// (`is_surface_world = false` enables Nether/End erratic clock & compass spinning),
    /// returning rich [`DirtyFlipbookPatch`] descriptors including atlas domain and dimensions.
    pub fn tick_all_patches(
        &mut self,
        world_time: i64,
        celestial_angle: f32,
        player_pos: [f64; 3],
        player_yaw: f32,
        spawn_pos: [f64; 3],
        is_surface_world: bool,
    ) -> Vec<DirtyFlipbookPatch<'_>> {
        self.last_world_time = world_time;
        self.total_ticks = self.total_ticks.wrapping_add(1);

        let mut dirty = Vec::new();
        for sprite in &mut self.sprites {
            let changed = match sprite.kind {
                SpriteKind::Standard => sprite.tick_standard(),
                SpriteKind::Clock => {
                    sprite.tick_clock(celestial_angle, is_surface_world, false, world_time)
                }
                SpriteKind::Compass => sprite.tick_compass(
                    player_pos,
                    player_yaw,
                    spawn_pos,
                    is_surface_world,
                    false,
                    world_time,
                ),
            };
            if changed {
                let sprite_ref: &FlipbookSprite = &*sprite;
                dirty.push(DirtyFlipbookPatch {
                    tile_name: sprite_ref.name.as_str(),
                    domain: sprite_ref.domain,
                    width: sprite_ref.frame_width,
                    height: sprite_ref.frame_height,
                    rgba: sprite_ref.current_rgba(),
                });
            }
        }
        dirty
    }
}

/// Convenience helper matching [`FlipbookAnimator::load_from_stack`] for loading all animated
/// block and item flipbooks from a [`crate::resource_packs::ResourcePackStack`].
#[cfg(test)]
fn load_flipbooks_from_stack(
    stack: &crate::resource_packs::ResourcePackStack,
) -> Result<FlipbookAnimator, FlipbookError> {
    FlipbookAnimator::load_from_stack(stack)
}

fn read_zip_entry<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    inner_path: &str,
) -> Result<Vec<u8>, FlipbookError> {
    let mut entry = archive.by_name(inner_path)?;
    let mut buf = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const CLIENT_ZIP_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip");

    #[test]
    fn parses_mcmeta_plain_ints_objects_defaults_and_rejects_invalid() {
        // Empty animation object uses vanilla defaults: frametime=1, interpolate=false, frames=[].
        let empty = parse_animation_mcmeta("portal", r#"{ "animation": {} }"#)
            .expect("parse empty animation")
            .expect("animation section present");
        assert_eq!(empty.frame_time, 1);
        assert!(!empty.interpolate);
        assert!(empty.frames.is_empty());
        assert_eq!(empty.frame_width, None);
        assert_eq!(empty.frame_height, None);

        // Mixed plain integers and { index, time } objects.
        let mixed = parse_animation_mcmeta(
            "custom",
            r#"{
                "animation": {
                    "frametime": 4,
                    "interpolate": true,
                    "width": 16,
                    "height": 16,
                    "frames": [
                        0,
                        { "index": 2, "time": 10 },
                        { "index": 3 },
                        1
                    ]
                }
            }"#,
        )
        .expect("parse mixed frames")
        .expect("animation section present");
        assert_eq!(mixed.frame_time, 4);
        assert!(mixed.interpolate);
        assert_eq!(mixed.frame_width, Some(16));
        assert_eq!(mixed.frame_height, Some(16));
        assert_eq!(mixed.frame_count(), 4);
        assert_eq!(mixed.frame_index(0), 0);
        assert_eq!(mixed.frame_time_single(0), 4);
        assert!(!mixed.frame_has_time(0));
        assert_eq!(mixed.frame_index(1), 2);
        assert_eq!(mixed.frame_time_single(1), 10);
        assert!(mixed.frame_has_time(1));
        assert_eq!(mixed.frame_index(2), 3);
        assert_eq!(mixed.frame_time_single(2), 4);
        assert_eq!(mixed.frame_index(3), 1);

        // Non-animation metadata returns Ok(None).
        let tex_only =
            parse_animation_mcmeta("vignette", r#"{ "texture": { "blur": true } }"#)
                .expect("parse texture-only mcmeta");
        assert!(tex_only.is_none());

        // Invalid frametime / frame time / negative index are rejected.
        assert!(parse_animation_mcmeta("bad", r#"{ "animation": { "frametime": 0 } }"#).is_err());
        assert!(
            parse_animation_mcmeta("bad", r#"{ "animation": { "frames": [-1] } }"#).is_err()
        );
        assert!(
            parse_animation_mcmeta(
                "bad",
                r#"{ "animation": { "frames": [{ "index": 0, "time": 0 }] } }"#
            )
            .is_err()
        );
    }

    #[test]
    fn discovers_all_11_vanilla_189_animated_sprites_from_real_client_zip() {
        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if !jar_path.exists() {
            eprintln!("skipping real client.zip flipbook test: client.zip not found");
            return;
        }

        let animator = FlipbookAnimator::load_from_jar(jar_path).expect("load flipbooks");
        assert_eq!(
            animator.len(),
            11,
            "vanilla 1.8.9 has exactly 11 animated block/item sprites, got {:?}",
            animator.sprite_names()
        );

        let expected: [(&str, AtlasDomain, SpriteKind, u32, usize, u32, bool, usize); 11] = [
            // (name, domain, kind, frame_size, strip_frames, frametime, interpolate, seq_len)
            ("fire_layer_0", AtlasDomain::Blocks, SpriteKind::Standard, 16, 32, 1, false, 32),
            ("fire_layer_1", AtlasDomain::Blocks, SpriteKind::Standard, 16, 32, 1, false, 32),
            ("lava_flow", AtlasDomain::Blocks, SpriteKind::Standard, 32, 16, 3, false, 16),
            ("lava_still", AtlasDomain::Blocks, SpriteKind::Standard, 16, 20, 2, false, 38),
            ("portal", AtlasDomain::Blocks, SpriteKind::Standard, 16, 32, 1, false, 32),
            ("prismarine_rough", AtlasDomain::Blocks, SpriteKind::Standard, 16, 4, 300, true, 22),
            ("sea_lantern", AtlasDomain::Blocks, SpriteKind::Standard, 16, 5, 5, false, 5),
            ("water_flow", AtlasDomain::Blocks, SpriteKind::Standard, 32, 32, 1, false, 32),
            ("water_still", AtlasDomain::Blocks, SpriteKind::Standard, 16, 32, 2, false, 32),
            ("clock", AtlasDomain::Items, SpriteKind::Clock, 16, 64, 1, false, 64),
            ("compass", AtlasDomain::Items, SpriteKind::Compass, 16, 32, 1, false, 32),
        ];

        for (name, domain, kind, size, strip_frames, frametime, interp, seq_len) in expected {
            let sprite = animator
                .get_in_domain(domain, name)
                .unwrap_or_else(|| panic!("missing animated sprite '{name}' in {domain:?}"));
            assert_eq!(sprite.kind, kind, "kind mismatch for '{name}'");
            assert_eq!(sprite.frame_width, size, "width mismatch for '{name}'");
            assert_eq!(sprite.frame_height, size, "height mismatch for '{name}'");
            assert_eq!(
                sprite.strip_frame_count(),
                strip_frames,
                "strip frame count mismatch for '{name}'"
            );
            assert_eq!(
                sprite.metadata.frame_time, frametime,
                "frametime mismatch for '{name}'"
            );
            assert_eq!(
                sprite.metadata.interpolate, interp,
                "interpolate mismatch for '{name}'"
            );
            assert_eq!(
                sprite.sequence_len(),
                seq_len,
                "sequence len mismatch for '{name}'"
            );
            for (idx, frame) in sprite.frames.iter().enumerate() {
                assert_eq!(
                    frame.len(),
                    (size * size * 4) as usize,
                    "frame {idx} byte length mismatch for '{name}'"
                );
            }
        }
    }

    #[test]
    fn water_still_lava_still_fire_layer_0_and_portal_step_exact_vanilla_sequences() {
        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if !jar_path.exists() {
            return;
        }

        let mut animator = FlipbookAnimator::load_from_jar(jar_path).expect("load flipbooks");

        // Initial states match TextureAtlasSprite before first tick.
        assert_eq!(animator.get("fire_layer_0").unwrap().current_frame_index(), 16);
        assert_eq!(animator.get("water_still").unwrap().current_frame_index(), 0);
        assert_eq!(animator.get("lava_still").unwrap().current_frame_index(), 0);
        assert_eq!(animator.get("portal").unwrap().current_frame_index(), 0);

        let expected_fire_17 = animator.get("fire_layer_0").unwrap().frames[17].clone();
        let expected_portal_1 = animator.get("portal").unwrap().frames[1].clone();

        // Tick 1: frametime=1 sprites (fire_layer_0, fire_layer_1, portal, water_flow) advance,
        // while frametime=2 sprites (water_still, lava_still) stay on frame 0 with tick_counter=1.
        {
            let dirty = animator.tick_all(0, 0.0, [0.0, 64.0, 0.0], 0.0, [0.0, 64.0, -10.0]);
            let names: Vec<&str> = dirty.iter().map(|(n, _)| *n).collect();
            assert!(names.contains(&"fire_layer_0"));
            assert!(names.contains(&"fire_layer_1"));
            assert!(names.contains(&"portal"));
            assert!(names.contains(&"water_flow"));
            assert!(names.contains(&"prismarine_rough")); // interpolated every tick!
            assert!(!names.contains(&"water_still"));
            assert!(!names.contains(&"lava_still"));
            assert!(!names.contains(&"lava_flow"));
            assert!(!names.contains(&"sea_lantern"));

            // Verify fire_layer_0 patch is frame 17 and portal patch is frame 1.
            let fire_patch = dirty.iter().find(|(n, _)| *n == "fire_layer_0").unwrap().1;
            let portal_patch = dirty.iter().find(|(n, _)| *n == "portal").unwrap().1;
            assert_eq!(fire_patch.len(), 16 * 16 * 4);
            assert_eq!(portal_patch.len(), 16 * 16 * 4);
            assert_eq!(fire_patch, expected_fire_17.as_slice());
            assert_eq!(portal_patch, expected_portal_1.as_slice());
        }

        assert_eq!(animator.get("fire_layer_0").unwrap().current_frame_index(), 17);
        assert_eq!(animator.get("water_still").unwrap().tick_counter, 1);
        assert_eq!(animator.get("water_still").unwrap().current_frame_index(), 0);

        // Tick 2: water_still and lava_still advance to frame 1.
        {
            let dirty = animator.tick_all(1, 0.0, [0.0, 64.0, 0.0], 0.0, [0.0, 64.0, -10.0]);
            let names: Vec<&str> = dirty.iter().map(|(n, _)| *n).collect();
            assert!(names.contains(&"water_still"));
            assert!(names.contains(&"lava_still"));
            assert!(!names.contains(&"lava_flow")); // frametime=3
            assert!(!names.contains(&"sea_lantern")); // frametime=5
        }
        assert_eq!(animator.get("water_still").unwrap().current_frame_index(), 1);
        assert_eq!(animator.get("lava_still").unwrap().current_frame_index(), 1);

        // Advance fire_layer_0 through wrap-around from 31 -> 0 (total 16 ticks from start).
        for t in 2..16 {
            animator.tick_all(t, 0.0, [0.0, 64.0, 0.0], 0.0, [0.0, 64.0, -10.0]);
        }
        assert_eq!(
            animator.get("fire_layer_0").unwrap().current_frame_index(),
            0,
            "fire_layer_0 sequence [16..31, 0..15] must hit strip frame 0 on tick 16"
        );
        assert_eq!(animator.get("portal").unwrap().current_frame_index(), 16);

        // Verify lava_still ping-pong sequence [0..=19, 18..=1] at tick 40 (frame_counter=20 -> strip 18).
        for t in 16..40 {
            animator.tick_all(t, 0.0, [0.0, 64.0, 0.0], 0.0, [0.0, 64.0, -10.0]);
        }
        let lava = animator.get("lava_still").unwrap();
        assert_eq!(lava.frame_counter, 20);
        assert_eq!(
            lava.current_frame_index(),
            18,
            "lava_still must ping-pong back from frame 19 to frame 18"
        );

        // Verify DirtyFlipbookPatch::copy_for_tile_size crops 32x32 water_flow cleanly to 16x16.
        let patches = animator.tick_all_patches(40, 0.0, [0.0, 64.0, 0.0], 0.0, [0.0, 64.0, -10.0], true);
        let wf = patches.iter().find(|p| p.tile_name == "water_flow").unwrap();
        assert_eq!((wf.width, wf.height), (32, 32));
        assert_eq!(wf.rgba.len(), 32 * 32 * 4);
        let cropped = wf.copy_for_tile_size(16);
        assert_eq!(cropped.len(), 16 * 16 * 4);
        assert_eq!(&cropped[0..64], &wf.rgba[0..64]);
    }

    #[test]
    fn prismarine_rough_interpolates_rgb_exact_vanilla_formula_and_preserves_alpha() {
        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if !jar_path.exists() {
            return;
        }

        let mut animator = FlipbookAnimator::load_from_jar(jar_path).expect("load flipbooks");
        let frame0 = animator.get("prismarine_rough").unwrap().frames[0].clone();
        let frame1 = animator.get("prismarine_rough").unwrap().frames[1].clone();
        assert_ne!(frame0, frame1, "prismarine_rough frames 0 and 1 must differ");

        // Advance to halfway through frametime=300 (tick 150 -> weight = 0.5).
        for t in 0..150 {
            let dirty = animator.tick_all(t, 0.0, [0.0, 64.0, 0.0], 0.0, [0.0, 64.0, -10.0]);
            assert!(
                dirty.iter().any(|(n, _)| *n == "prismarine_rough"),
                "prismarine_rough must emit an interpolated patch on tick {}",
                t + 1
            );
        }

        let prismarine = animator.get("prismarine_rough").unwrap();
        assert_eq!(prismarine.frame_counter, 0);
        assert_eq!(prismarine.tick_counter, 150);
        assert!(prismarine.is_currently_interpolated());

        let blended = prismarine.current_rgba();
        assert_eq!(blended.len(), 16 * 16 * 4);
        let mut saw_midtone = false;
        for px in 0..(16 * 16) {
            let i = px * 4;
            for c in 0..3 {
                let expected = ((frame0[i + c] as f64) * 0.5 + (frame1[i + c] as f64) * 0.5) as u8;
                assert_eq!(
                    blended[i + c], expected,
                    "pixel {px} channel {c} mismatch at 50% interpolation"
                );
                if frame0[i + c] != frame1[i + c]
                    && blended[i + c] != frame0[i + c]
                    && blended[i + c] != frame1[i + c]
                {
                    saw_midtone = true;
                }
            }
            // Vanilla TextureAtlasSprite.updateAnimationInterpolated preserves current frame alpha.
            assert_eq!(blended[i + 3], frame0[i + 3]);
        }
        assert!(saw_midtone, "expected genuine interpolated midtone RGB pixels");

        // Advance remaining 150 ticks to tick 300 -> snaps cleanly to raw frame 1 (non-interpolated).
        for t in 150..300 {
            animator.tick_all(t, 0.0, [0.0, 64.0, 0.0], 0.0, [0.0, 64.0, -10.0]);
        }
        let prismarine = animator.get("prismarine_rough").unwrap();
        assert_eq!(prismarine.frame_counter, 1);
        assert_eq!(prismarine.tick_counter, 0);
        assert!(!prismarine.is_currently_interpolated());
        assert_eq!(prismarine.current_rgba(), frame1.as_slice());
    }

    #[test]
    fn clock_tracks_celestial_angle_from_noon_to_midnight_with_vanilla_damping() {
        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if !jar_path.exists() {
            return;
        }

        let mut animator = FlipbookAnimator::load_from_jar(jar_path).expect("load flipbooks");

        // Noon: world_time = 6000 -> celestial_angle ~= 0.0 -> clock frame 0.
        let noon_angle = calculate_celestial_angle(6000, 1.0);
        assert!(noon_angle.abs() < 0.01, "expected noon angle ~0.0, got {noon_angle}");
        assert_eq!(animator.get("clock").unwrap().current_frame_index(), 0);

        // Midnight: world_time = 18000 -> celestial_angle ~= 0.5 -> clock converges to frame 32.
        let midnight_angle = calculate_celestial_angle(18_000, 1.0);
        assert!(
            (midnight_angle - 0.5).abs() < 0.01,
            "expected midnight angle ~0.5, got {midnight_angle}"
        );

        let mut clock_dirty_count = 0usize;
        for t in 0..80 {
            let dirty = animator.tick_all(
                18_000 + t,
                midnight_angle,
                [0.0, 64.0, 0.0],
                0.0,
                [0.0, 64.0, -10.0],
            );
            if let Some((_, bytes)) = dirty.iter().find(|(n, _)| *n == "clock") {
                assert_eq!(bytes.len(), 16 * 16 * 4);
                clock_dirty_count += 1;
            }
        }
        assert!(clock_dirty_count > 5, "clock should step across multiple frames toward midnight");
        let midnight_frame = animator.get("clock").unwrap().current_frame_index();
        assert!(
            (31..=33).contains(&midnight_frame),
            "expected clock near frame 32 at midnight, got {midnight_frame}"
        );

        // Quarter day (celestial_angle = 0.25 -> dusk) converges tightly to 0.25 (frame 15 or 16
        // due to vanilla's floor truncation at the exact 0.25 boundary after damped oscillation).
        for t in 0..80 {
            animator.tick_all(12_000 + t, 0.25, [0.0, 64.0, 0.0], 0.0, [0.0, 64.0, -10.0]);
        }
        let clock = animator.get("clock").unwrap();
        let wrapped_angle = clock.current_angle.rem_euclid(1.0);
        assert!(
            (wrapped_angle - 0.25).abs() < 1e-3,
            "clock wrapped current_angle should converge to 0.25, got {wrapped_angle} (raw {})",
            clock.current_angle
        );
        assert!(
            (15..=16).contains(&clock.current_frame_index()),
            "celestial_angle 0.25 must settle on clock frame 15..=16, got {}",
            clock.current_frame_index()
        );

        // Exact snap mode hits canonical vanilla clock frames (0=noon, 16=dusk, 32=midnight, 48=dawn).
        let clock = animator.get_mut("clock").unwrap();
        clock.tick_clock(0.0, true, true, 6_000);
        assert_eq!(clock.current_frame_index(), 0);
        clock.tick_clock(0.25, true, true, 12_000);
        assert_eq!(clock.current_frame_index(), 16);
        clock.tick_clock(0.5, true, true, 18_000);
        assert_eq!(clock.current_frame_index(), 32);
        clock.tick_clock(0.75, true, true, 0);
        assert_eq!(clock.current_frame_index(), 48);
    }

    #[test]
    fn compass_points_toward_world_spawn_across_32_frames() {
        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if !jar_path.exists() {
            return;
        }

        let mut animator = FlipbookAnimator::load_from_jar(jar_path).expect("load flipbooks");

        // Player at origin facing South (yaw = 0, +Z); spawn directly ahead at (0, 64, +100).
        // Vanilla TextureCompass: target = PI -> frame 16 (needle pointing straight UP).
        let mut compass_dirty = 0usize;
        for t in 0..100 {
            let dirty = animator.tick_all(t, 0.0, [0.0, 64.0, 0.0], 0.0, [0.0, 64.0, 100.0]);
            if let Some((_, bytes)) = dirty.iter().find(|(n, _)| *n == "compass") {
                assert_eq!(bytes.len(), 16 * 16 * 4);
                compass_dirty += 1;
            }
        }
        assert!(compass_dirty > 0, "compass should emit dirty patches while rotating");
        let ahead_frame = animator.get("compass").unwrap().current_frame_index();
        assert_eq!(
            ahead_frame, 16,
            "spawn directly ahead must settle on compass frame 16 (pointing up)"
        );

        // Turn 180 degrees to face North (yaw = 180, -Z) so spawn is directly behind -> frame 0.
        for t in 100..220 {
            animator.tick_all(t, 0.0, [0.0, 64.0, 0.0], 180.0, [0.0, 64.0, 100.0]);
        }
        let behind_frame = animator.get("compass").unwrap().current_frame_index();
        assert!(
            behind_frame == 0 || behind_frame == 31,
            "spawn directly behind must settle on compass frame 0 (got {behind_frame})"
        );

        // Spawn directly to player's right (player facing South/+Z at yaw=0, West is -X):
        // dx = -100, dz = 0 -> atan2(0, -100) = PI, target = -(-PI/2 - PI) = 3*PI/2 -> frame 24.
        let compass = animator.get_mut("compass").unwrap();
        compass.tick_compass([0.0, 64.0, 0.0], 0.0, [-100.0, 64.0, 0.0], true, true, 220);
        assert_eq!(compass.current_frame_index(), 24);

        // Non-surface world (Nether/End) causes clock & compass to spin erratically.
        let mut seen_clock_frames = std::collections::HashSet::new();
        let mut seen_compass_frames = std::collections::HashSet::new();
        for t in 0..40 {
            animator.tick_all_patches(
                t,
                0.0,
                [0.0, 64.0, 0.0],
                0.0,
                [0.0, 64.0, 100.0],
                false,
            );
            seen_clock_frames.insert(animator.get("clock").unwrap().current_frame_index());
            seen_compass_frames.insert(animator.get("compass").unwrap().current_frame_index());
        }
        assert!(
            seen_clock_frames.len() > 3,
            "Nether/End clock should spin across multiple frames, saw {seen_clock_frames:?}"
        );
        assert!(
            seen_compass_frames.len() > 3,
            "Nether/End compass should spin across multiple frames, saw {seen_compass_frames:?}"
        );
    }

    #[test]
    fn custom_per_frame_time_and_repeated_frame_index_match_vanilla() {
        // 3 synthetic 2x2 RGBA frames stacked vertically (2x6 image).
        let mut strip = Vec::with_capacity(2 * 6 * 4);
        strip.extend_from_slice(&[255, 0, 0, 255].repeat(4)); // frame 0: red
        strip.extend_from_slice(&[0, 255, 0, 255].repeat(4)); // frame 1: green
        strip.extend_from_slice(&[0, 0, 255, 255].repeat(4)); // frame 2: blue

        let meta = parse_animation_mcmeta(
            "synth",
            r#"{
                "animation": {
                    "frametime": 2,
                    "frames": [
                        { "index": 0, "time": 3 },
                        0,
                        { "index": 2, "time": 1 }
                    ]
                }
            }"#,
        )
        .unwrap()
        .unwrap();

        let mut sprite =
            FlipbookSprite::from_rgba("synth", AtlasDomain::Blocks, 2, 6, &strip, meta).unwrap();
        assert_eq!(sprite.current_frame_index(), 0);

        // Frame step 0 has time=3: ticks 1 & 2 do not advance; tick 3 advances to step 1 (still index 0 -> NOT dirty!).
        assert!(!sprite.tick_standard());
        assert!(!sprite.tick_standard());
        assert!(!sprite.tick_standard(), "0 -> 0 transition must not mark dirty");
        assert_eq!(sprite.frame_counter, 1);
        assert_eq!(sprite.current_frame_index(), 0);

        // Frame step 1 inherits frametime=2: tick 4 stays on step 1; tick 5 advances to step 2 (index 2 -> dirty!).
        assert!(!sprite.tick_standard());
        assert!(sprite.tick_standard());
        assert_eq!(sprite.frame_counter, 2);
        assert_eq!(sprite.current_frame_index(), 2);
        assert_eq!(&sprite.current_rgba()[0..4], &[0, 0, 255, 255]);

        // Frame step 2 has time=1: tick 6 wraps back to step 0 (index 0 -> dirty!).
        assert!(sprite.tick_standard());
        assert_eq!(sprite.frame_counter, 0);
        assert_eq!(sprite.current_frame_index(), 0);
        assert_eq!(&sprite.current_rgba()[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn flipbook_updates_native_32x32_flow_sprites_and_32x32_interpolation_cleanly() {
        // 1. Verify synthetic 32x64 interpolated sprite blends all 32x32 pixels at native resolution.
        let mut strip_32 = Vec::with_capacity(32 * 64 * 4);
        for y in 0..32u8 {
            for x in 0..32u8 {
                strip_32.extend_from_slice(&[x.saturating_mul(4), y.saturating_mul(4), 0, 255]);
            }
        }
        for _ in 0..(32 * 32) {
            strip_32.extend_from_slice(&[200, 200, 200, 255]);
        }
        let meta = parse_animation_mcmeta(
            "interp32",
            r#"{ "animation": { "frametime": 4, "interpolate": true } }"#,
        )
        .unwrap()
        .unwrap();
        let mut sprite_32 =
            FlipbookSprite::from_rgba("interp32", AtlasDomain::Blocks, 32, 64, &strip_32, meta)
                .unwrap();
        assert_eq!((sprite_32.frame_width, sprite_32.frame_height), (32, 32));
        // Tick 2 of frametime=4 -> exact 50/50 blend across all 32x32 pixels.
        assert!(sprite_32.tick_standard());
        assert!(sprite_32.tick_standard());
        assert!(sprite_32.is_currently_interpolated());
        let blended = sprite_32.current_rgba();
        assert_eq!(blended.len(), 32 * 32 * 4);
        // Bottom-right corner (31, 31): frame0 = (124, 124, 0), frame1 = (200, 200, 200) -> (162, 162, 100).
        let br_idx = ((31 * 32 + 31) * 4) as usize;
        assert_eq!(&blended[br_idx..br_idx + 4], &[162, 162, 100, 255]);

        // 2. Verify real vanilla `water_flow` & `lava_flow` update all 32x32 pixels in BlockAtlas!
        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if !jar_path.exists() {
            return;
        }
        let mut assets = crate::VanillaAssets::open(jar_path).expect("open client.zip");
        let mut block_atlas = assets.build_block_atlas().expect("build block atlas");
        let mut animator = FlipbookAnimator::load_from_jar(jar_path).expect("load flipbooks");

        let init_applied = animator.apply_initial_to_atlas(AtlasDomain::Blocks, &mut block_atlas);
        assert_eq!(init_applied, 9, "expected all 9 animated block sprites to apply initially");

        // Advance 3 ticks so both water_flow (frametime=1 -> frame 3) and lava_flow (frametime=3 -> frame 1) advance.
        for t in 0..3 {
            let patches = animator.tick_all_patches(t, 0.0, [0.0, 64.0, 0.0], 0.0, [0.0, 64.0, 0.0], true);
            for p in &patches {
                if p.domain == AtlasDomain::Blocks {
                    let (ox, oy, tile_px, rgba) = p
                        .copy_for_atlas(&block_atlas)
                        .unwrap_or_else(|| panic!("copy_for_atlas failed for '{}'", p.tile_name));
                    let expected_px = if matches!(p.tile_name, "water_flow" | "lava_flow") {
                        32
                    } else {
                        16
                    };
                    assert_eq!(tile_px, expected_px, "tile_px mismatch for '{}'", p.tile_name);
                    assert_eq!(rgba.len(), (expected_px * expected_px * 4) as usize);
                    assert_eq!(block_atlas.tile_origin_px(p.tile_name), Some((ox, oy)));
                }
            }
            FlipbookAnimator::apply_patches_to_atlas(&patches, AtlasDomain::Blocks, &mut block_atlas);
        }

        // Verify every single pixel (0..32 x 0..32) of water_flow and lava_flow in block_atlas.rgba
        // matches the animator's current native 32x32 frame!
        for name in ["water_flow", "lava_flow"] {
            let sprite = animator.get(name).unwrap();
            assert!(sprite.current_frame_index() >= 1, "{name} should have advanced past frame 0");
            let expected_rgba = sprite.current_rgba();
            assert_eq!(expected_rgba.len(), 32 * 32 * 4);

            let (ox, oy, w, h) = block_atlas.tile_rect_px(name).unwrap();
            assert_eq!((w, h), (32, 32));
            for y in 0..32u32 {
                let src_off = (y * 32 * 4) as usize;
                let dst_off = (((oy + y) * block_atlas.width + ox) * 4) as usize;
                assert_eq!(
                    &block_atlas.rgba[dst_off..dst_off + 32 * 4],
                    &expected_rgba[src_off..src_off + 32 * 4],
                    "{name} row {y} in BlockAtlas must match native 32x32 animated frame"
                );
            }
        }
    }

    #[test]
    fn load_flipbooks_from_stack_discovers_pack_overlays_and_respects_mcmeta_non_inheritance() {
        use std::io::Cursor;
        use std::io::Write;

        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if !jar_path.exists() {
            return;
        }
        let base = crate::resource_packs::ResourcePackSource::open_zip(jar_path)
            .expect("open client.zip");

        // Build an in-memory pack that replaces `water_still.png` with a static 16x16 PNG
        // (no `.mcmeta`), verifying vanilla's `water_still.png.mcmeta` is NOT inherited.
        let mut png_bytes = Vec::new();
        let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([0, 128, 255, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .expect("encode static png");

        let mut zip_buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(Cursor::new(&mut zip_buf));
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("pack.mcmeta", opts).unwrap();
            z.write_all(br#"{"pack":{"pack_format":1,"description":"Static Water"}}"#)
                .unwrap();
            z.start_file("assets/minecraft/textures/blocks/water_still.png", opts)
                .unwrap();
            z.write_all(&png_bytes).unwrap();
            z.finish().unwrap();
        }
        let overlay = crate::resource_packs::ResourcePackSource::from_zip_bytes(
            "static_water.zip",
            zip_buf,
        )
        .expect("load in-memory overlay");
        let stack = crate::resource_packs::ResourcePackStack::with_overlays(base, vec![overlay]);
        let animator = load_flipbooks_from_stack(&stack).expect("load flipbooks from stack");
        assert!(
            animator.get("water_still").is_none(),
            "static water_still.png replacement without .mcmeta must NOT inherit vanilla mcmeta"
        );
        assert_eq!(animator.len(), 10);
    }
}
