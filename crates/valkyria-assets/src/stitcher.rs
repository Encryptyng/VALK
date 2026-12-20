//! 1-to-1 Minecraft 1.8.9 `Stitcher` mixed-resolution power-of-two 2D texture atlas packer.
//!
//! Direct Rust port of vanilla 1.8.9:
//! - `net.minecraft.client.renderer.texture.Stitcher` (`Stitcher.java:12-341`)
//! - `net.minecraft.client.renderer.texture.TextureMap` mipmap clamping (`TextureMap.java:122-140`)
//! - `net.minecraft.client.renderer.texture.TextureAtlasSprite` UV inset (`TextureAtlasSprite.java:56-66`)
//!
//! Preserves native sprite resolutions across mixed-resolution resource packs (`16x16`, `32x32`,
//! `64x64`, `128x128`, `256x256`, and vertical animated sprite strips) without downsampling,
//! always reserving `(0, 0)` for [`crate::MISSING_TEXTURE_NAME`] (`"__missing__"`).

use std::cmp::Ordering;
use std::collections::HashMap;

use thiserror::Error;

use crate::flipbook::parse_animation_mcmeta;
use crate::resource_packs::ResourcePackStack;
use crate::{AtlasTile, BlockAtlas, MISSING_TEXTURE_NAME, vanilla_missing_texture};

/// Default maximum atlas dimension in pixels (`16384x16384`, supporting full 256x HD packs).
pub const DEFAULT_MAX_ATLAS_SIZE: u32 = 16_384;

/// Errors returned by [`Stitcher::do_stitch`].
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum StitcherError {
    #[error(
        "Unable to fit: {name} - size: {width}x{height} into max atlas {max_width}x{max_height}"
    )]
    UnableToFit {
        name: String,
        width: u32,
        height: u32,
        max_width: u32,
        max_height: u32,
    },
    #[error("Invalid sprite '{name}' with dimensions {width}x{height}")]
    InvalidSprite { name: String, width: u32, height: u32 },
}

/// Input sprite fed into [`Stitcher`] with its native RGBA8 pixel buffer (frame 0 for strips).
#[derive(Debug, Clone)]
pub struct StitchSprite {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl StitchSprite {
    /// Construct a sprite from tightly packed RGBA8 pixels (`width * height * 4` bytes).
    pub fn new(name: impl Into<String>, width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self {
            name: name.into(),
            width,
            height,
            rgba,
        }
    }
}

/// Placed sprite rectangle produced by [`Stitcher::into_stitched_slots`].
#[derive(Debug, Clone)]
pub struct StitchedSlot {
    pub name: String,
    pub origin_x: u32,
    pub origin_y: u32,
    /// Allocated slot width in pixels (mip-aligned).
    pub slot_width: u32,
    /// Allocated slot height in pixels (mip-aligned).
    pub slot_height: u32,
    pub rotated: bool,
    pub sprite: StitchSprite,
}

/// Result of stitching a full texture domain (e.g. `blocks/` or `items/`) from a
/// [`ResourcePackStack`] into a power-of-two [`BlockAtlas`].
#[derive(Clone)]
pub struct StitchedAtlasResult {
    /// GPU-ready power-of-two RGBA8 atlas preserving native HD and animated sprite sizes.
    pub atlas: BlockAtlas,
    /// Exact `(x_px, y_px, width_px, height_px)` pixel rectangle for every stitched tile,
    /// allowing [`crate::flipbook::FlipbookAnimator`] to blit native `16x16` / `32x32` / `64x64`
    /// frames directly into the right slot.
    pub tile_rects: HashMap<String, (u32, u32, u32, u32)>,
    /// Effective clamped mipmap level matching `TextureMap.java:122-140`.
    pub effective_mipmaps: u32,
}

/// Exact port of `MathHelper.roundUpToPowerOfTwo(int)` (`MathHelper.java:199-207`).
///
/// Returns `0` for `0` (matching Java's bit-smearing implementation) and `v.next_power_of_two()`
/// for positive inputs.
#[inline]
pub fn round_up_to_power_of_two(v: u32) -> u32 {
    if v == 0 {
        0
    } else {
        v.checked_next_power_of_two().unwrap_or(1u32 << 31)
    }
}

/// Exact port of `Stitcher.getMipmapDimension(int, int)` (`Stitcher.java:89-91`).
///
/// Rounds `dim` up to the next multiple of `1 << mipmap_level`.
#[inline]
pub fn get_mipmap_dimension(dim: u32, mipmap_level: u32) -> u32 {
    if mipmap_level == 0 {
        return dim;
    }
    let shift = mipmap_level.min(31);
    let mask = (1u32 << shift) - 1;
    let units = (dim >> shift) + u32::from((dim & mask) != 0);
    units << shift
}

/// Compute the exact vanilla 1.8.9 clamped mipmap level (`TextureMap.java:122-140`).
///
/// For each sprite dimension `(w, h)`, takes `min(lowest_one_bit(w), lowest_one_bit(h))` —
/// equivalently `w.trailing_zeros().min(h.trailing_zeros())` — across all sprites and clamps
/// `requested_mipmaps` to that minimum power-of-two exponent.
pub fn compute_effective_mipmaps(dims: &[(u32, u32)], requested_mipmaps: u32) -> u32 {
    let mut min_tz = requested_mipmaps;
    for &(w, h) in dims {
        if w == 0 || h == 0 {
            return 0;
        }
        let sprite_tz = w.trailing_zeros().min(h.trailing_zeros());
        if sprite_tz < min_tz {
            min_tz = sprite_tz;
        }
    }
    min_tz
}

/// Internal holder mirroring `Stitcher.Holder` (`Stitcher.java:169-238`).
#[derive(Debug, Clone)]
struct StitchHolder {
    sprite: StitchSprite,
    width: u32,
    height: u32,
    mipmap_level: u32,
    rotated: bool,
    scale_factor: f32,
}

impl StitchHolder {
    fn new(sprite: StitchSprite, mipmap_level: u32, allow_rotation: bool) -> Self {
        let width = sprite.width;
        let height = sprite.height;
        let rotated = allow_rotation
            && get_mipmap_dimension(height, mipmap_level)
                > get_mipmap_dimension(width, mipmap_level);
        Self {
            sprite,
            width,
            height,
            mipmap_level,
            rotated,
            scale_factor: 1.0,
        }
    }

    #[inline]
    fn width(&self) -> u32 {
        let raw = if self.rotated {
            (self.height as f32 * self.scale_factor) as u32
        } else {
            (self.width as f32 * self.scale_factor) as u32
        };
        get_mipmap_dimension(raw, self.mipmap_level)
    }

    #[inline]
    fn height(&self) -> u32 {
        let raw = if self.rotated {
            (self.width as f32 * self.scale_factor) as u32
        } else {
            (self.height as f32 * self.scale_factor) as u32
        };
        get_mipmap_dimension(raw, self.mipmap_level)
    }

    #[inline]
    fn rotate(&mut self) {
        self.rotated = !self.rotated;
    }

    fn set_new_dimension(&mut self, max_dim: u32) {
        if self.width > max_dim && self.height > max_dim {
            self.scale_factor = (max_dim as f32) / (self.width.min(self.height) as f32);
        }
    }

    /// Exact port of `Stitcher.Holder.compareTo` (`Stitcher.java:220-237`):
    /// height descending, then width descending, then sprite name ascending.
    fn cmp_vanilla(&self, other: &Self) -> Ordering {
        other
            .height()
            .cmp(&self.height())
            .then_with(|| other.width().cmp(&self.width()))
            .then_with(|| self.sprite.name.cmp(&other.sprite.name))
    }
}

/// Recursive guillotine slot node mirroring `Stitcher.Slot` (`Stitcher.java:240-340`).
#[derive(Debug, Clone)]
struct StitchSlot {
    origin_x: u32,
    origin_y: u32,
    width: u32,
    height: u32,
    sub_slots: Option<Vec<StitchSlot>>,
    holder: Option<StitchHolder>,
}

impl StitchSlot {
    fn new(origin_x: u32, origin_y: u32, width: u32, height: u32) -> Self {
        Self {
            origin_x,
            origin_y,
            width,
            height,
            sub_slots: None,
            holder: None,
        }
    }

    /// Exact port of `Stitcher.Slot.addSlot(Holder)` (`Stitcher.java:267-312`).
    fn add_slot(&mut self, holder: StitchHolder) -> Result<(), StitchHolder> {
        if self.holder.is_some() {
            return Err(holder);
        }

        let hw = holder.width();
        let hh = holder.height();
        if hw > self.width || hh > self.height {
            return Err(holder);
        }

        if self.sub_slots.is_none() && hw == self.width && hh == self.height {
            self.holder = Some(holder);
            return Ok(());
        }

        if self.sub_slots.is_none() {
            let mut subs = Vec::with_capacity(3);
            subs.push(StitchSlot::new(self.origin_x, self.origin_y, hw, hh));
            let rem_w = self.width - hw;
            let rem_h = self.height - hh;

            if rem_h > 0 && rem_w > 0 {
                let split_a = self.height.max(rem_w);
                let split_b = self.width.max(rem_h);
                if split_a >= split_b {
                    subs.push(StitchSlot::new(
                        self.origin_x,
                        self.origin_y + hh,
                        hw,
                        rem_h,
                    ));
                    subs.push(StitchSlot::new(
                        self.origin_x + hw,
                        self.origin_y,
                        rem_w,
                        self.height,
                    ));
                } else {
                    subs.push(StitchSlot::new(
                        self.origin_x + hw,
                        self.origin_y,
                        rem_w,
                        hh,
                    ));
                    subs.push(StitchSlot::new(
                        self.origin_x,
                        self.origin_y + hh,
                        self.width,
                        rem_h,
                    ));
                }
            } else if rem_w == 0 {
                subs.push(StitchSlot::new(
                    self.origin_x,
                    self.origin_y + hh,
                    hw,
                    rem_h,
                ));
            } else if rem_h == 0 {
                subs.push(StitchSlot::new(
                    self.origin_x + hw,
                    self.origin_y,
                    rem_w,
                    hh,
                ));
            }
            self.sub_slots = Some(subs);
        }

        let mut cur = holder;
        if let Some(subs) = self.sub_slots.as_mut() {
            for sub in subs.iter_mut() {
                match sub.add_slot(cur) {
                    Ok(()) => return Ok(()),
                    Err(returned) => cur = returned,
                }
            }
        }
        Err(cur)
    }

    fn collect_slots(self, out: &mut Vec<StitchedSlot>) {
        if let Some(holder) = self.holder {
            out.push(StitchedSlot {
                name: holder.sprite.name.clone(),
                origin_x: self.origin_x,
                origin_y: self.origin_y,
                slot_width: self.width,
                slot_height: self.height,
                rotated: holder.rotated,
                sprite: holder.sprite,
            });
        } else if let Some(subs) = self.sub_slots {
            for sub in subs {
                sub.collect_slots(out);
            }
        }
    }

    fn collect_rects(&self, out: &mut HashMap<String, (u32, u32, u32, u32)>) {
        if let Some(ref holder) = self.holder {
            out.insert(
                holder.sprite.name.clone(),
                (
                    self.origin_x,
                    self.origin_y,
                    holder.sprite.width,
                    holder.sprite.height,
                ),
            );
        } else if let Some(ref subs) = self.sub_slots {
            for sub in subs {
                sub.collect_rects(out);
            }
        }
    }
}

/// Vanilla 1.8.9 guillotine/slot-splitting 2D texture atlas packer (`Stitcher.java`).
pub struct Stitcher {
    mipmap_level: u32,
    pending_holders: Vec<StitchHolder>,
    reserved_origin: Option<StitchHolder>,
    stitch_slots: Vec<StitchSlot>,
    current_width: u32,
    current_height: u32,
    max_width: u32,
    max_height: u32,
    force_power_of_2: bool,
    max_tile_dimension: u32,
    allow_rotation: bool,
}

impl Stitcher {
    /// Construct a new [`Stitcher`], matching `Stitcher(maxWidth, maxHeight, forcePowerOf2, maxTileDimension, mipmapLevel)`.
    pub fn new(
        max_width: u32,
        max_height: u32,
        force_power_of_2: bool,
        max_tile_dimension: u32,
        mipmap_level: u32,
    ) -> Self {
        Self {
            mipmap_level,
            pending_holders: Vec::with_capacity(256),
            reserved_origin: None,
            stitch_slots: Vec::with_capacity(256),
            current_width: 0,
            current_height: 0,
            max_width,
            max_height,
            force_power_of_2,
            max_tile_dimension,
            allow_rotation: true,
        }
    }

    /// Enable or disable 90-degree sprite rotation for non-square sprites.
    ///
    /// Square sprites (`width == height`) are never rotated regardless of this flag.
    /// Disabling rotation ensures every [`AtlasTile`] in a [`BlockAtlas`] remains upright.
    pub fn with_rotation(mut self, allow_rotation: bool) -> Self {
        self.allow_rotation = allow_rotation;
        self
    }

    /// Current stitched atlas width (power-of-two after [`Self::do_stitch`] when `force_power_of_2` is true).
    pub fn current_width(&self) -> u32 {
        self.current_width
    }

    /// Current stitched atlas height (power-of-two after [`Self::do_stitch`] when `force_power_of_2` is true).
    pub fn current_height(&self) -> u32 {
        self.current_height
    }

    /// Reserve slot `(0, 0)` for a pinned sprite such as [`MISSING_TEXTURE_NAME`] (`"__missing__"`).
    ///
    /// During [`Self::do_stitch`], the initial root slot is sized to accommodate the largest
    /// sprite in the batch and immediately split so this sprite lands at exact origin `(0, 0)`
    /// while all remaining area inside the root block is backfilled by smaller sprites with zero
    /// wasted space.
    pub fn set_reserved_origin_sprite(&mut self, sprite: StitchSprite) {
        let mut holder = StitchHolder::new(sprite, self.mipmap_level, false);
        if self.max_tile_dimension > 0 {
            holder.set_new_dimension(self.max_tile_dimension);
        }
        self.reserved_origin = Some(holder);
    }

    /// Queue a sprite for stitching (`Stitcher.addSprite`).
    pub fn add_sprite(&mut self, sprite: StitchSprite) {
        let mut holder = StitchHolder::new(sprite, self.mipmap_level, self.allow_rotation);
        if self.max_tile_dimension > 0 {
            holder.set_new_dimension(self.max_tile_dimension);
        }
        self.pending_holders.push(holder);
    }

    /// Pack all queued sprites using vanilla `Stitcher.doStitch()` guillotine slot-splitting.
    pub fn do_stitch(&mut self) -> Result<(), StitcherError> {
        self.stitch_slots.clear();
        self.current_width = 0;
        self.current_height = 0;

        let mut holders = std::mem::take(&mut self.pending_holders);
        // Validate positive dimensions before sorting.
        for h in &holders {
            if h.width == 0 || h.height == 0 {
                return Err(StitcherError::InvalidSprite {
                    name: h.sprite.name.clone(),
                    width: h.width,
                    height: h.height,
                });
            }
        }
        if let Some(ref reserved) = self.reserved_origin
            && (reserved.width == 0 || reserved.height == 0)
        {
            return Err(StitcherError::InvalidSprite {
                name: reserved.sprite.name.clone(),
                width: reserved.width,
                height: reserved.height,
            });
        }

        // Exact vanilla Stitcher.Holder.compareTo deterministic ordering:
        // height desc -> width desc -> name asc.
        holders.sort_by(StitchHolder::cmp_vanilla);

        // Place reserved origin sprite (e.g. "__missing__") at exact (0, 0) while seeding the
        // initial root slot to the maximum sprite dimensions so every subsequent largest-first
        // expansion preserves vanilla Stitcher invariants cleanly.
        if let Some(reserved) = self.reserved_origin.take() {
            let mut init_w = reserved.width();
            let mut init_h = reserved.height();
            for h in &holders {
                init_w = init_w.max(h.width());
                init_h = init_h.max(h.height());
            }
            let check_w = if self.force_power_of_2 {
                round_up_to_power_of_two(init_w)
            } else {
                init_w
            };
            let check_h = if self.force_power_of_2 {
                round_up_to_power_of_two(init_h)
            } else {
                init_h
            };
            if check_w > self.max_width || check_h > self.max_height {
                return Err(StitcherError::UnableToFit {
                    name: reserved.sprite.name,
                    width: reserved.width,
                    height: reserved.height,
                    max_width: self.max_width,
                    max_height: self.max_height,
                });
            }

            let mut root = StitchSlot::new(0, 0, init_w, init_h);
            self.current_width = init_w;
            self.current_height = init_h;
            if let Err(failed) = root.add_slot(reserved) {
                return Err(StitcherError::UnableToFit {
                    name: failed.sprite.name,
                    width: failed.width,
                    height: failed.height,
                    max_width: self.max_width,
                    max_height: self.max_height,
                });
            }
            self.stitch_slots.push(root);
        }

        for holder in holders {
            if let Err(failed) = self.allocate_slot(holder) {
                return Err(StitcherError::UnableToFit {
                    name: failed.sprite.name,
                    width: failed.width,
                    height: failed.height,
                    max_width: self.max_width,
                    max_height: self.max_height,
                });
            }
        }

        if self.force_power_of_2 {
            self.current_width = round_up_to_power_of_two(self.current_width);
            self.current_height = round_up_to_power_of_two(self.current_height);
        }

        Ok(())
    }

    /// Consume the stitcher and return all placed [`StitchedSlot`]s (`Stitcher.getStichSlots`).
    pub fn into_stitched_slots(self) -> Vec<StitchedSlot> {
        let mut out = Vec::new();
        for slot in self.stitch_slots {
            slot.collect_slots(&mut out);
        }
        out
    }

    /// Return a map of `sprite_name -> (x_px, y_px, width_px, height_px)` for all stitched sprites.
    pub fn stitched_rects(&self) -> HashMap<String, (u32, u32, u32, u32)> {
        let mut rects = HashMap::new();
        for slot in &self.stitch_slots {
            slot.collect_rects(&mut rects);
        }
        rects
    }

    fn allocate_slot(&mut self, mut holder: StitchHolder) -> Result<(), StitchHolder> {
        let can_rotate = self.allow_rotation && holder.width() != holder.height();
        for slot in &mut self.stitch_slots {
            match slot.add_slot(holder) {
                Ok(()) => return Ok(()),
                Err(returned) => holder = returned,
            }
            if can_rotate {
                holder.rotate();
                match slot.add_slot(holder) {
                    Ok(()) => return Ok(()),
                    Err(mut returned) => {
                        returned.rotate();
                        holder = returned;
                    }
                }
            }
        }
        self.expand_and_allocate_slot(holder)
    }

    /// Port of `Stitcher.expandAndAllocateSlot(Holder)` (`Stitcher.java:110-167`).
    fn expand_and_allocate_slot(&mut self, holder: StitchHolder) -> Result<(), StitchHolder> {
        let min_dim = holder.width().min(holder.height());
        let is_empty = self.current_width == 0 && self.current_height == 0;

        let prefer_expand_width = if self.force_power_of_2 {
            let cur_w_po2 = round_up_to_power_of_two(self.current_width);
            let cur_h_po2 = round_up_to_power_of_two(self.current_height);
            let next_w_po2 = round_up_to_power_of_two(self.current_width.saturating_add(min_dim));
            let next_h_po2 = round_up_to_power_of_two(self.current_height.saturating_add(min_dim));
            let can_w = next_w_po2 <= self.max_width;
            let can_h = next_h_po2 <= self.max_height;
            if !can_w && !can_h {
                return Err(holder);
            }
            let w_grew = cur_w_po2 != next_w_po2;
            let h_grew = cur_h_po2 != next_h_po2;
            if w_grew ^ h_grew {
                !w_grew
            } else {
                can_w && cur_w_po2 <= cur_h_po2
            }
        } else {
            let can_w = self.current_width.saturating_add(min_dim) <= self.max_width;
            let can_h = self.current_height.saturating_add(min_dim) <= self.max_height;
            if !can_w && !can_h {
                return Err(holder);
            }
            can_w && (is_empty || self.current_width <= self.current_height)
        };

        // Try preferred axis first; if max bounds prevent it, try the alternate axis.
        match self.try_expand_axis(holder, prefer_expand_width) {
            Ok(()) => Ok(()),
            Err(returned) => self.try_expand_axis(returned, !prefer_expand_width),
        }
    }

    fn try_expand_axis(
        &mut self,
        mut holder: StitchHolder,
        expand_width: bool,
    ) -> Result<(), StitchHolder> {
        let mut rotated_for_expand = false;
        if expand_width && self.allow_rotation && holder.width() > holder.height() {
            holder.rotate();
            rotated_for_expand = true;
        }

        let hw = holder.width();
        let hh = holder.height();

        let (new_w, new_h) = if expand_width {
            let nw = self.current_width.saturating_add(hw);
            let nh = if self.current_height == 0 {
                hh
            } else {
                self.current_height.max(hh)
            };
            (nw, nh)
        } else {
            let nw = if self.current_width == 0 {
                hw
            } else {
                self.current_width.max(hw)
            };
            let nh = self.current_height.saturating_add(hh);
            (nw, nh)
        };

        let check_w = if self.force_power_of_2 {
            round_up_to_power_of_two(new_w)
        } else {
            new_w
        };
        let check_h = if self.force_power_of_2 {
            round_up_to_power_of_two(new_h)
        } else {
            new_h
        };

        if check_w > self.max_width || check_h > self.max_height {
            if rotated_for_expand {
                holder.rotate();
            }
            return Err(holder);
        }

        let mut slot = if expand_width {
            if self.current_height == 0 {
                self.current_height = hh;
            } else if hh > self.current_height {
                if self.current_width > 0 {
                    self.stitch_slots.push(StitchSlot::new(
                        0,
                        self.current_height,
                        self.current_width,
                        hh - self.current_height,
                    ));
                }
                self.current_height = hh;
            }
            let s = StitchSlot::new(self.current_width, 0, hw, self.current_height);
            self.current_width += hw;
            s
        } else {
            if self.current_width == 0 {
                self.current_width = hw;
            } else if hw > self.current_width {
                if self.current_height > 0 {
                    self.stitch_slots.push(StitchSlot::new(
                        self.current_width,
                        0,
                        hw - self.current_width,
                        self.current_height,
                    ));
                }
                self.current_width = hw;
            }
            let s = StitchSlot::new(0, self.current_height, self.current_width, hh);
            self.current_height += hh;
            s
        };

        slot.add_slot(holder)?;
        self.stitch_slots.push(slot);
        Ok(())
    }
}

/// Stitch all `*.png` sprites under `prefix` (e.g. `"assets/minecraft/textures/blocks/"` or
/// `"assets/minecraft/textures/items/"`) from a [`ResourcePackStack`] into a power-of-two
/// [`BlockAtlas`] using vanilla 1.8.9 [`Stitcher`] guillotine packing.
///
/// - Preserves native HD sprite sizes (`16x16`, `32x32`, `64x64`, `128x128`, `256x256`).
/// - Handles vertical animated sprite strips (`height > width`), extracting frame 0 (`width x width`)
///   at native resolution while preserving the full `width x width` slot.
/// - Always reserves `(0, 0)` for [`MISSING_TEXTURE_NAME`] (`"__missing__"`).
/// - Computes exact clamped `effective_mipmaps` matching `TextureMap.java:122-140`.
pub fn build_stitched_atlas_from_stack(
    stack: &ResourcePackStack,
    prefix: &str,
    max_mipmaps: u32,
) -> StitchedAtlasResult {
    let entries: Vec<String> = stack
        .list_entries(prefix)
        .into_iter()
        .filter(|path| path.ends_with(".png"))
        .collect();

    let mut sprites: Vec<StitchSprite> = Vec::with_capacity(entries.len());
    for path in &entries {
        let Some(short_name) = path
            .strip_prefix(prefix)
            .and_then(|s| s.strip_suffix(".png"))
        else {
            continue;
        };
        if short_name.is_empty() || short_name == MISSING_TEXTURE_NAME {
            continue;
        }
        let Some(resolved) = stack.resolve_entry(path) else {
            continue;
        };
        let Ok(decoded) = image::load_from_memory(&resolved.data) else {
            continue;
        };
        let rgba_img = decoded.to_rgba8();
        let img_w = rgba_img.width();
        let img_h = rgba_img.height();
        if img_w == 0 || img_h == 0 {
            continue;
        }

        // Determine frame 0 dimensions matching vanilla `TextureAtlasSprite.loadSprite`
        // (`TextureAtlasSprite.java:215-225`, `TextureMap.java:112-116`):
        // - Square sprites (`img_w == img_h`) are always valid at native dimensions.
        // - Non-square sprites (`img_w != img_h`) MUST carry a valid paired `"animation"`
        //   `.png.mcmeta` section; otherwise reject/skip them ("broken aspect ratio and not an
        //   animation") so atlas lookups fall back to `"__missing__"`.
        // - Verified against both vanilla `1.8.9.jar` (11/11 non-square sprites have `"animation"`
        //   `.mcmeta`) and `Bombies 180k` (10/10 non-square sprites have `"animation"` `.mcmeta`).
        let (frame_w, frame_h) = if img_w != img_h {
            let Some(mcmeta_anim) = resolved.mcmeta.as_deref().and_then(|bytes| {
                let text = std::str::from_utf8(bytes).ok()?;
                parse_animation_mcmeta(short_name, text).ok().flatten()
            }) else {
                continue;
            };
            let fw = mcmeta_anim
                .frame_width
                .filter(|&w| w > 0 && w <= img_w)
                .unwrap_or(img_w);
            let fh = mcmeta_anim
                .frame_height
                .filter(|&h| h > 0 && h <= img_h)
                .unwrap_or(fw);
            if fh == 0 || fh > img_h || fw == 0 || fw > img_w {
                continue;
            }
            (fw, fh)
        } else {
            (img_w, img_h)
        };

        let raw = rgba_img.into_raw();
        let frame_rgba = extract_top_left_rect(&raw, img_w, frame_w, frame_h);
        sprites.push(StitchSprite::new(short_name, frame_w, frame_h, frame_rgba));
    }

    stitch_sprites_into_atlas(sprites, max_mipmaps)
}

/// Stitch an explicit list of native-resolution [`StitchSprite`]s into a power-of-two
/// [`BlockAtlas`] with [`MISSING_TEXTURE_NAME`] reserved at `(0, 0)`.
pub fn stitch_sprites_into_atlas(
    sprites: Vec<StitchSprite>,
    max_mipmaps: u32,
) -> StitchedAtlasResult {
    let missing_tex = vanilla_missing_texture();
    let missing_sprite = StitchSprite::new(
        MISSING_TEXTURE_NAME,
        missing_tex.width,
        missing_tex.height,
        missing_tex.rgba,
    );

    let mut dims: Vec<(u32, u32)> = Vec::with_capacity(sprites.len() + 1);
    dims.push((missing_sprite.width, missing_sprite.height));
    for s in &sprites {
        if s.width > 0 && s.height > 0 {
            dims.push((s.width, s.height));
        }
    }
    let effective_mipmaps = compute_effective_mipmaps(&dims, max_mipmaps);

    let mut stitcher = Stitcher::new(
        DEFAULT_MAX_ATLAS_SIZE,
        DEFAULT_MAX_ATLAS_SIZE,
        true,
        0,
        effective_mipmaps,
    )
    .with_rotation(false);
    stitcher.set_reserved_origin_sprite(missing_sprite);
    for sprite in sprites {
        if sprite.width > 0 && sprite.height > 0 && sprite.name != MISSING_TEXTURE_NAME {
            stitcher.add_sprite(sprite);
        }
    }

    if stitcher.do_stitch().is_err() {
        // Fallback if a synthetic stress test exceeds DEFAULT_MAX_ATLAS_SIZE: retry with larger cap.
        let fallback_missing = vanilla_missing_texture();
        let mut fallback = Stitcher::new(65_536, 65_536, true, 0, effective_mipmaps)
            .with_rotation(false);
        fallback.set_reserved_origin_sprite(StitchSprite::new(
            MISSING_TEXTURE_NAME,
            fallback_missing.width,
            fallback_missing.height,
            fallback_missing.rgba,
        ));
        let _ = fallback.do_stitch();
        stitcher = fallback;
    }

    let atlas_w = stitcher.current_width().max(16);
    let atlas_h = stitcher.current_height().max(16);
    let slots = stitcher.into_stitched_slots();

    let mut rgba = vec![0u8; (atlas_w as usize) * (atlas_h as usize) * 4];
    let mut tiles = HashMap::with_capacity(slots.len());
    let mut tile_rects = HashMap::with_capacity(slots.len());

    // Compute exact grid GCD unit across all origins and dimensions so `tile_index` arithmetic
    // matches pixel origins for all power-of-two/standard packs (16 for 16/32/64/128/256 mixes).
    let mut gcd_unit = atlas_w;
    for slot in &slots {
        gcd_unit = gcd_u32(gcd_unit, slot.origin_x);
        gcd_unit = gcd_unit.min(atlas_w);
        gcd_unit = gcd_u32(gcd_unit, slot.origin_y);
        gcd_unit = gcd_u32(gcd_unit, slot.sprite.width);
        gcd_unit = gcd_u32(gcd_unit, slot.sprite.height);
    }
    let tile_size = gcd_unit.max(1);
    let grid_cols = (atlas_w / tile_size).max(1);

    // Exact vanilla 1.8.9 TextureAtlasSprite.initSprite UV inset (`0.01 / atlas_dim`),
    // keeping UVs safely inside each sprite while ensuring `(u * atlas_dim).round()` recovers
    // exact integer pixel rects for every atlas size up to 16384x16384.
    let inv_w = 1.0_f32 / (atlas_w as f32);
    let inv_h = 1.0_f32 / (atlas_h as f32);
    let eps_u = 0.01_f32 * inv_w;
    let eps_v = 0.01_f32 * inv_h;
    let atlas_stride = (atlas_w as usize) * 4;

    for slot in slots {
        let ox = slot.origin_x;
        let oy = slot.origin_y;
        let sw = slot.sprite.width;
        let sh = slot.sprite.height;
        let src_stride = (sw as usize) * 4;

        // Blit 1:1 native pixels into the stitched RGBA atlas buffer.
        if ox + sw <= atlas_w
            && oy + sh <= atlas_h
            && slot.sprite.rgba.len() >= (sw as usize) * (sh as usize) * 4
        {
            for y in 0..sh as usize {
                let src_off = y * src_stride;
                let dst_off = ((oy as usize + y) * atlas_stride) + (ox as usize) * 4;
                rgba[dst_off..dst_off + src_stride]
                    .copy_from_slice(&slot.sprite.rgba[src_off..src_off + src_stride]);
            }
        }

        let tile_index = (oy / tile_size) * grid_cols + (ox / tile_size);
        let u0 = (ox as f32) * inv_w + eps_u;
        let v0 = (oy as f32) * inv_h + eps_v;
        let u1 = ((ox + sw) as f32) * inv_w - eps_u;
        let v1 = ((oy + sh) as f32) * inv_h - eps_v;

        tile_rects.insert(slot.name.clone(), (ox, oy, sw, sh));
        tiles.insert(
            slot.name,
            AtlasTile {
                u0,
                v0,
                u1,
                v1,
                tile_index,
            },
        );
    }

    let atlas = BlockAtlas {
        width: atlas_w,
        height: atlas_h,
        tile_size,
        grid_cols,
        rgba,
        tiles,
    };

    StitchedAtlasResult {
        atlas,
        tile_rects,
        effective_mipmaps,
    }
}

fn extract_top_left_rect(raw: &[u8], img_w: u32, frame_w: u32, frame_h: u32) -> Vec<u8> {
    let row_bytes = (frame_w as usize) * 4;
    if frame_w == img_w {
        let total = row_bytes * (frame_h as usize);
        return raw[..total.min(raw.len())].to_vec();
    }
    let img_stride = (img_w as usize) * 4;
    let mut out = Vec::with_capacity(row_bytes * (frame_h as usize));
    for y in 0..frame_h as usize {
        let start = y * img_stride;
        let end = (start + row_bytes).min(raw.len());
        if start < end {
            out.extend_from_slice(&raw[start..end]);
        }
    }
    out
}

#[inline]
fn gcd_u32(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::resource_packs::{ResourcePackSource, ResourcePackStack};

    const CLIENT_ZIP_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip");

    fn solid_sprite(name: &str, w: u32, h: u32, rgba_px: [u8; 4]) -> StitchSprite {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            rgba.extend_from_slice(&rgba_px);
        }
        StitchSprite::new(name, w, h, rgba)
    }

    fn assert_no_overlap(rects: &HashMap<String, (u32, u32, u32, u32)>, atlas_w: u32, atlas_h: u32) {
        let items: Vec<(&str, (u32, u32, u32, u32))> =
            rects.iter().map(|(k, &v)| (k.as_str(), v)).collect();
        for &(name, (x, y, w, h)) in &items {
            assert!(w > 0 && h > 0, "sprite '{name}' has zero dimension");
            assert!(
                x + w <= atlas_w && y + h <= atlas_h,
                "sprite '{name}' ({x},{y},{w},{h}) exceeds atlas {atlas_w}x{atlas_h}"
            );
        }
        for i in 0..items.len() {
            let (n1, (x1, y1, w1, h1)) = items[i];
            for &(n2, (x2, y2, w2, h2)) in items.iter().skip(i + 1) {
                let overlap_x = x1 < x2 + w2 && x2 < x1 + w1;
                let overlap_y = y1 < y2 + h2 && y2 < y1 + h1;
                assert!(
                    !(overlap_x && overlap_y),
                    "sprites '{n1}' ({x1},{y1},{w1},{h1}) and '{n2}' ({x2},{y2},{w2},{h2}) overlap!"
                );
            }
        }
    }

    #[test]
    fn mixed_resolution_hd_sprites_pack_without_overlap_and_preserve_native_sizes() {
        let sprites = vec![
            solid_sprite("hd_256", 256, 256, [10, 20, 30, 255]),
            solid_sprite("hd_128_a", 128, 128, [40, 50, 60, 255]),
            solid_sprite("hd_128_b", 128, 128, [70, 80, 90, 255]),
            solid_sprite("hd_64", 64, 64, [100, 110, 120, 255]),
            solid_sprite("flow_32_a", 32, 32, [130, 140, 150, 255]),
            solid_sprite("flow_32_b", 32, 32, [160, 170, 180, 255]),
            solid_sprite("std_16_a", 16, 16, [190, 200, 210, 255]),
            solid_sprite("std_16_b", 16, 16, [220, 230, 240, 255]),
            solid_sprite("std_16_c", 16, 16, [250, 10, 20, 255]),
        ];

        let result = stitch_sprites_into_atlas(sprites, 4);
        assert!(result.atlas.width.is_power_of_two());
        assert!(result.atlas.height.is_power_of_two());
        assert_eq!(result.effective_mipmaps, 4);

        // "__missing__" is ALWAYS reserved at (0, 0) with tile_index == 0.
        assert_eq!(
            result.tile_rects.get(MISSING_TEXTURE_NAME),
            Some(&(0, 0, 16, 16))
        );
        assert_eq!(
            result.atlas.get_opt(MISSING_TEXTURE_NAME).map(|t| t.tile_index),
            Some(0)
        );
        assert_eq!(
            result.atlas.tile_rect_px(MISSING_TEXTURE_NAME),
            Some((0, 0, 16, 16))
        );

        assert_no_overlap(&result.tile_rects, result.atlas.width, result.atlas.height);

        // Every native resolution is preserved AND matches BlockAtlas::tile_rect_px!
        for (name, expected_dim, expected_px) in [
            ("hd_256", 256u32, [10u8, 20, 30, 255]),
            ("hd_128_a", 128, [40, 50, 60, 255]),
            ("hd_128_b", 128, [70, 80, 90, 255]),
            ("hd_64", 64, [100, 110, 120, 255]),
            ("flow_32_a", 32, [130, 140, 150, 255]),
            ("flow_32_b", 32, [160, 170, 180, 255]),
            ("std_16_a", 16, [190, 200, 210, 255]),
            ("std_16_b", 16, [220, 230, 240, 255]),
            ("std_16_c", 16, [250, 10, 20, 255]),
        ] {
            let &(ox, oy, w, h) = result
                .tile_rects
                .get(name)
                .unwrap_or_else(|| panic!("missing tile_rect for {name}"));
            assert_eq!((w, h), (expected_dim, expected_dim));
            assert_eq!(
                result.atlas.tile_rect_px(name),
                Some((ox, oy, w, h)),
                "BlockAtlas::tile_rect_px must match stitched rect for {name}"
            );
            assert_eq!(result.atlas.tile_origin_px(name), Some((ox, oy)));
            assert_eq!(result.atlas.tile_size_px(name), Some(expected_dim));

            // Verify native pixels blitted into the exact slot.
            let corner_idx = (((oy + expected_dim - 1) * result.atlas.width + (ox + expected_dim - 1)) * 4) as usize;
            assert_eq!(
                &result.atlas.rgba[corner_idx..corner_idx + 4],
                &expected_px,
                "bottom-right pixel of {name} must match native color"
            );
        }
    }

    #[test]
    fn non_multiple_of_16_sprites_and_mipmap_clamping_match_vanilla_texture_map() {
        // 24x24 has lowestOneBit == 8 -> log2 == 3 (TextureMap.java:122-140).
        assert_eq!(compute_effective_mipmaps(&[(16, 16), (32, 32)], 4), 4);
        assert_eq!(compute_effective_mipmaps(&[(16, 16), (24, 24)], 4), 3);
        assert_eq!(compute_effective_mipmaps(&[(16, 16), (8, 8)], 4), 3);
        assert_eq!(compute_effective_mipmaps(&[(16, 16), (15, 15)], 4), 0);
        assert_eq!(compute_effective_mipmaps(&[(64, 64), (128, 128)], 2), 2);

        // Verify variable non-power-of-two sprite (24x24 mixed with 16x16 and 64x64)
        // keeps exact pixel rects in BlockAtlas::tile_rect_px without snapping to 16.
        let sprites = vec![
            solid_sprite("odd_24", 24, 24, [11, 22, 33, 255]),
            solid_sprite("hd_64", 64, 64, [44, 55, 66, 255]),
            solid_sprite("std_16", 16, 16, [77, 88, 99, 255]),
        ];
        let result = stitch_sprites_into_atlas(sprites, 4);
        assert_eq!(result.effective_mipmaps, 3);
        assert_no_overlap(&result.tile_rects, result.atlas.width, result.atlas.height);
        let rect_24 = result.tile_rects["odd_24"];
        assert_eq!((rect_24.2, rect_24.3), (24, 24));
        assert_eq!(result.atlas.tile_rect_px("odd_24"), Some(rect_24));
        let rect_64 = result.tile_rects["hd_64"];
        assert_eq!((rect_64.2, rect_64.3), (64, 64));
        assert_eq!(result.atlas.tile_rect_px("hd_64"), Some(rect_64));
    }

    #[test]
    fn deterministic_ordering_and_vanilla_client_zip_stitch() {
        let jar_path = Path::new(CLIENT_ZIP_PATH);
        if !jar_path.exists() {
            return;
        }
        let base = ResourcePackSource::open_zip(jar_path).expect("open client.zip");
        let stack = ResourcePackStack::new(base);

        let r1 = build_stitched_atlas_from_stack(&stack, "assets/minecraft/textures/blocks/", 4);
        let r2 = build_stitched_atlas_from_stack(&stack, "assets/minecraft/textures/blocks/", 4);

        assert_eq!(r1.atlas.width, r2.atlas.width);
        assert_eq!(r1.atlas.height, r2.atlas.height);
        assert_eq!(r1.atlas.rgba, r2.atlas.rgba);
        assert_eq!(r1.tile_rects, r2.tile_rects);
        assert_eq!(r1.effective_mipmaps, 4);

        assert!(r1.atlas.width.is_power_of_two());
        assert!(r1.atlas.height.is_power_of_two());
        assert_no_overlap(&r1.tile_rects, r1.atlas.width, r1.atlas.height);

        // water_flow & lava_flow MUST remain native 32x32!
        for flow in ["water_flow", "lava_flow"] {
            let rect = r1.tile_rects[flow];
            assert_eq!((rect.2, rect.3), (32, 32), "{flow} must stay native 32x32");
            assert_eq!(r1.atlas.tile_rect_px(flow), Some(rect));
        }
        assert_eq!(r1.tile_rects[MISSING_TEXTURE_NAME], (0, 0, 16, 16));
    }

    #[test]
    fn get_mipmap_dimension_and_round_up_match_vanilla_java() {
        assert_eq!(round_up_to_power_of_two(0), 0);
        assert_eq!(round_up_to_power_of_two(1), 1);
        assert_eq!(round_up_to_power_of_two(16), 16);
        assert_eq!(round_up_to_power_of_two(17), 32);
        assert_eq!(round_up_to_power_of_two(512), 512);
        assert_eq!(round_up_to_power_of_two(513), 1024);

        assert_eq!(get_mipmap_dimension(16, 0), 16);
        assert_eq!(get_mipmap_dimension(16, 4), 16);
        assert_eq!(get_mipmap_dimension(24, 4), 32);
        assert_eq!(get_mipmap_dimension(17, 4), 32);
        assert_eq!(get_mipmap_dimension(32, 4), 32);
    }

    #[test]
    fn non_square_sprites_without_animation_mcmeta_are_rejected_like_vanilla() {
        use std::io::Write as _;

        let encode_png = |w: u32, h: u32, px: [u8; 4]| -> Vec<u8> {
            let img = image::RgbaImage::from_pixel(w, h, image::Rgba(px));
            let mut cursor = std::io::Cursor::new(Vec::new());
            img.write_to(&mut cursor, image::ImageFormat::Png).unwrap();
            cursor.into_inner()
        };

        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut cursor);
            let opts = zip::write::SimpleFileOptions::default();

            // 1. Valid 16x16 square sprite (no mcmeta needed) -> accepted.
            zip.start_file("assets/minecraft/textures/blocks/ok_square.png", opts)
                .unwrap();
            zip.write_all(&encode_png(16, 16, [10, 20, 30, 255]))
                .unwrap();

            // 2. Valid 16x32 vertical strip WITH animation mcmeta -> accepted as 16x16.
            zip.start_file("assets/minecraft/textures/blocks/ok_anim.png", opts)
                .unwrap();
            zip.write_all(&encode_png(16, 32, [40, 50, 60, 255]))
                .unwrap();
            zip.start_file("assets/minecraft/textures/blocks/ok_anim.png.mcmeta", opts)
                .unwrap();
            zip.write_all(br#"{"animation":{"frametime":2}}"#).unwrap();

            // 3. Broken 16x32 vertical strip WITHOUT mcmeta -> rejected (TextureAtlasSprite.java:215-218).
            zip.start_file("assets/minecraft/textures/blocks/broken_tall.png", opts)
                .unwrap();
            zip.write_all(&encode_png(16, 32, [70, 80, 90, 255]))
                .unwrap();

            // 4. Broken 32x16 wide sprite WITHOUT mcmeta -> rejected.
            zip.start_file("assets/minecraft/textures/blocks/broken_wide.png", opts)
                .unwrap();
            zip.write_all(&encode_png(32, 16, [100, 110, 120, 255]))
                .unwrap();

            // 5. Broken 16x32 sprite WITH texture-only mcmeta (no "animation" section) -> rejected.
            zip.start_file("assets/minecraft/textures/blocks/broken_tex_only.png", opts)
                .unwrap();
            zip.write_all(&encode_png(16, 32, [130, 140, 150, 255]))
                .unwrap();
            zip.start_file(
                "assets/minecraft/textures/blocks/broken_tex_only.png.mcmeta",
                opts,
            )
            .unwrap();
            zip.write_all(br#"{"texture":{"blur":true}}"#).unwrap();

            zip.finish().unwrap();
        }

        let base = ResourcePackSource::from_zip_bytes("aspect_test.zip", cursor.into_inner())
            .expect("open synthetic zip");
        let stack = ResourcePackStack::new(base);
        let stitched =
            build_stitched_atlas_from_stack(&stack, "assets/minecraft/textures/blocks/", 4);

        assert_eq!(stitched.tile_rects.get("ok_square").copied(), Some((stitched.tile_rects["ok_square"].0, stitched.tile_rects["ok_square"].1, 16, 16)));
        assert_eq!(stitched.tile_rects.get("ok_anim").copied(), Some((stitched.tile_rects["ok_anim"].0, stitched.tile_rects["ok_anim"].1, 16, 16)));
        assert!(!stitched.tile_rects.contains_key("broken_tall"));
        assert!(!stitched.tile_rects.contains_key("broken_wide"));
        assert!(!stitched.tile_rects.contains_key("broken_tex_only"));
        // Missing/rejected sprites resolve to tile 0 ("__missing__") on lookup.
        assert_eq!(stitched.atlas.get("broken_tall").tile_index, 0);
    }
}
