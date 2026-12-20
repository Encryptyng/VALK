//! Dynamic GPU texture LRU caches (`EntityTextureArrayAtlas`, skins/maps/banners, UI icons) and entity lightmap UBO.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;

use valkyria_assets::RgbaTexture;
use valkyria_models::MobTextureKey;
use valkyria_world::FastHashMap;

use crate::gpu_buffers::TexBindGroup;
use crate::texture_upload::{
    fit_rgba_to_size, resolve_extra_entity_texture, resolve_mob_skin_texture,
    upload_rgba_texture_with_handle,
};
use crate::types::{
    EntityBatchTexture, ExtraEntityTexture, PINNED_MODERN_FONT_ATLAS_KEY,
    PINNED_TAB_HEAD_ALEX_ICON_KEY, PINNED_TAB_HEAD_STEVE_ICON_KEY, RenderResources,
    entity_box_layers,
};
use crate::vk_fast;

pub(crate) struct ExtraEntityDrawCmd {
    pub(crate) tex: ExtraEntityTexture,
    pub(crate) index_range: Range<u32>,
    pub(crate) translucent: bool,
}

pub(crate) struct LitEntityDrawCmd {
    pub(crate) tex: EntityBatchTexture,
    pub(crate) index_range: Range<u32>,
    pub(crate) vertex_offset: i32,
    pub(crate) is_retained: bool,
    pub(crate) light_slot: u32,
    pub(crate) translucent: bool,
    pub(crate) additive: bool,
    pub(crate) enchanted: bool,
    pub(crate) cull_backface: bool,
    pub(crate) crack_light_slot: Option<u32>,
}

/// Selects and removes the oldest unpinned key from `order` for LRU eviction.
pub(crate) fn pop_oldest_unpinned_key(order: &mut VecDeque<u64>, pinned: &HashSet<u64>) -> Option<u64> {
    let idx = order.iter().position(|k| !pinned.contains(k))?;
    order.remove(idx)
}

/// Bounded GPU bind-group LRU cache for per-player skins (`64×64`), capes (`64×32`),
/// filled maps (`128×128`), and per-banner composite textures (`64×64`) so multiple players,
/// GPU `Texture2DArray` atlas backing the single-draw GPU-instanced `ModelBox` renderer
/// (`entity_box.wgsl`): holds fixed layers `0..16` (Steve, Alex, CustomSelfSkin, ArmorStand,
/// and all 12 vanilla armor layers) plus up to `480` LRU dynamic remote player skin layers
/// (`32..max_layers`). Automatically uses `64×64` layers on vanilla/16× packs (8 MiB, zero-copy
/// remote skin upload) and `128×128` layers when an active HD resource pack supplies `> 64px`
/// player/armor textures.
pub(crate) struct EntityTextureArrayAtlas {
    pub(crate) texture: wgpu::Texture,
    pub(crate) vk_image: ash::vk::Image,
    pub(crate) bg: TexBindGroup,
    pub(crate) layer_dim: u32,
    pub(crate) max_layers: u32,
    pub(crate) dynamic_entries: FastHashMap<u64, u32>,
    pub(crate) free_layers: Vec<u32>,
    pub(crate) lru_order: VecDeque<u64>,
    pub(crate) dynamic_gen: u64,
}

impl EntityTextureArrayAtlas {
    pub(crate) const FIXED_EXTRA_SPEC: [(u32, ExtraEntityTexture, bool); 28] = [
        (entity_box_layers::ALEX, ExtraEntityTexture::Alex, false),
        (
            entity_box_layers::ARMOR_STAND,
            ExtraEntityTexture::ArmorStand,
            false,
        ),
        (
            entity_box_layers::ARMOR_LEATHER_1,
            ExtraEntityTexture::ArmorLeather1,
            true,
        ),
        (
            entity_box_layers::ARMOR_LEATHER_2,
            ExtraEntityTexture::ArmorLeather2,
            true,
        ),
        (
            entity_box_layers::ARMOR_LEATHER_1_OVERLAY,
            ExtraEntityTexture::ArmorLeather1Overlay,
            true,
        ),
        (
            entity_box_layers::ARMOR_LEATHER_2_OVERLAY,
            ExtraEntityTexture::ArmorLeather2Overlay,
            true,
        ),
        (
            entity_box_layers::ARMOR_CHAIN_1,
            ExtraEntityTexture::ArmorChain1,
            true,
        ),
        (
            entity_box_layers::ARMOR_CHAIN_2,
            ExtraEntityTexture::ArmorChain2,
            true,
        ),
        (
            entity_box_layers::ARMOR_IRON_1,
            ExtraEntityTexture::ArmorIron1,
            true,
        ),
        (
            entity_box_layers::ARMOR_IRON_2,
            ExtraEntityTexture::ArmorIron2,
            true,
        ),
        (
            entity_box_layers::ARMOR_GOLD_1,
            ExtraEntityTexture::ArmorGold1,
            true,
        ),
        (
            entity_box_layers::ARMOR_GOLD_2,
            ExtraEntityTexture::ArmorGold2,
            true,
        ),
        (
            entity_box_layers::ARMOR_DIAMOND_1,
            ExtraEntityTexture::ArmorDiamond1,
            true,
        ),
        (
            entity_box_layers::ARMOR_DIAMOND_2,
            ExtraEntityTexture::ArmorDiamond2,
            true,
        ),
        (entity_box_layers::PIG_ZOMBIE, ExtraEntityTexture::PigZombie, false),
        (
            entity_box_layers::WITHER_SKELETON,
            ExtraEntityTexture::WitherSkeleton,
            true,
        ),
        (entity_box_layers::CAVE_SPIDER, ExtraEntityTexture::CaveSpider, true),
        (entity_box_layers::MOOSHROOM, ExtraEntityTexture::Mooshroom, true),
        (entity_box_layers::SHEEP_FUR, ExtraEntityTexture::SheepFur, true),
        (
            entity_box_layers::VILLAGER_FARMER,
            ExtraEntityTexture::VillagerFarmer,
            false,
        ),
        (
            entity_box_layers::VILLAGER_LIBRARIAN,
            ExtraEntityTexture::VillagerLibrarian,
            false,
        ),
        (
            entity_box_layers::VILLAGER_PRIEST,
            ExtraEntityTexture::VillagerPriest,
            false,
        ),
        (
            entity_box_layers::VILLAGER_SMITH,
            ExtraEntityTexture::VillagerSmith,
            false,
        ),
        (
            entity_box_layers::VILLAGER_BUTCHER,
            ExtraEntityTexture::VillagerButcher,
            false,
        ),
        (
            entity_box_layers::CHEST_NORMAL,
            ExtraEntityTexture::ChestNormal,
            false,
        ),
        (
            entity_box_layers::CHEST_TRAPPED,
            ExtraEntityTexture::TrappedChest,
            false,
        ),
        (
            entity_box_layers::CHEST_ENDER,
            ExtraEntityTexture::ChestEnder,
            false,
        ),
        (
            entity_box_layers::CHEST_XMAS,
            ExtraEntityTexture::ChestChristmas,
            false,
        ),
    ];

    pub(crate) const FIXED_MOB_SPEC: [(u32, MobTextureKey, bool); 11] = [
        (entity_box_layers::ZOMBIE, MobTextureKey::Zombie, false),
        (entity_box_layers::SKELETON, MobTextureKey::Skeleton, true),
        (entity_box_layers::CREEPER, MobTextureKey::Creeper, true),
        (entity_box_layers::SPIDER, MobTextureKey::Spider, true),
        (entity_box_layers::PIG, MobTextureKey::Pig, true),
        (entity_box_layers::COW, MobTextureKey::Cow, true),
        (entity_box_layers::SHEEP, MobTextureKey::Sheep, true),
        (entity_box_layers::CHICKEN, MobTextureKey::Chicken, true),
        (entity_box_layers::VILLAGER, MobTextureKey::Villager, false),
        (entity_box_layers::SLIME, MobTextureKey::Slime, true),
        (entity_box_layers::SIGN, MobTextureKey::Sign, true),
    ];

    pub(crate) fn allocate(
        device: &wgpu::Device,
        bgl: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        layer_dim: u32,
        max_layers: u32,
    ) -> (wgpu::Texture, TexBindGroup) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("entity-box-texture-array"),
            size: wgpu::Extent3d {
                width: layer_dim,
                height: layer_dim,
                depth_or_array_layers: max_layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("entity-box-texture-array-view"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            base_array_layer: 0,
            array_layer_count: Some(max_layers),
            ..Default::default()
        });
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("entity-box-texture-array-bg"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        (
            texture,
            TexBindGroup::new(bg, &view, vk_fast::VkSamplerKind::NearestClamp),
        )
    }

    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        resources: &RenderResources,
        vanilla_archive: &mut Option<valkyria_assets::VanillaAssets>,
        custom_skin_init: &RgbaTexture,
    ) -> Self {
        let max_layers = device.limits().max_texture_array_layers.min(512).max(1);
        let steve = resolve_mob_skin_texture(MobTextureKey::Steve, resources, vanilla_archive);
        let fixed_extras: Vec<(u32, RgbaTexture, bool)> = Self::FIXED_EXTRA_SPEC
            .iter()
            .map(|&(layer, kind, half_h)| {
                (
                    layer,
                    resolve_extra_entity_texture(kind, resources, vanilla_archive),
                    half_h,
                )
            })
            .collect();
        let fixed_mobs: Vec<(u32, RgbaTexture, bool)> = Self::FIXED_MOB_SPEC
            .iter()
            .map(|&(layer, key, half_h)| {
                (
                    layer,
                    resolve_mob_skin_texture(key, resources, vanilla_archive),
                    half_h,
                )
            })
            .collect();
        let needs_hd = steve.width > 64
            || steve.height > 64
            || custom_skin_init.width > 64
            || custom_skin_init.height > 64
            || fixed_extras.iter().any(|(_, t, _)| t.width > 64 || t.height > 64)
            || fixed_mobs.iter().any(|(_, t, _)| t.width > 64 || t.height > 64);
        let layer_dim = if needs_hd { 128 } else { 64 };
        let (texture, bg) = Self::allocate(device, bgl, sampler, layer_dim, max_layers);
        let vk_image = vk_fast::extract_vk_image(&texture);
        let atlas = Self {
            texture,
            vk_image,
            bg,
            layer_dim,
            max_layers,
            dynamic_entries: FastHashMap::default(),
            free_layers: (entity_box_layers::DYNAMIC_SKIN_BASE..max_layers)
                .rev()
                .collect(),
            lru_order: VecDeque::with_capacity(
                (max_layers.saturating_sub(entity_box_layers::DYNAMIC_SKIN_BASE)) as usize,
            ),
            dynamic_gen: 1,
        };
        atlas.upload_rgba_to_layer(queue, entity_box_layers::STEVE, &steve, false);
        atlas.upload_rgba_to_layer(
            queue,
            entity_box_layers::CUSTOM_SELF_SKIN,
            custom_skin_init,
            false,
        );
        for (layer, tex, half_h) in &fixed_extras {
            atlas.upload_rgba_to_layer(queue, *layer, tex, *half_h);
        }
        for (layer, tex, half_h) in &fixed_mobs {
            atlas.upload_rgba_to_layer(queue, *layer, tex, *half_h);
        }
        atlas
    }

    pub(crate) fn reload_fixed_layers(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        resources: &RenderResources,
        vanilla_archive: &mut Option<valkyria_assets::VanillaAssets>,
        custom_skin_init: &RgbaTexture,
    ) {
        let steve = resolve_mob_skin_texture(MobTextureKey::Steve, resources, vanilla_archive);
        let fixed_extras: Vec<(u32, RgbaTexture, bool)> = Self::FIXED_EXTRA_SPEC
            .iter()
            .map(|&(layer, kind, half_h)| {
                (
                    layer,
                    resolve_extra_entity_texture(kind, resources, vanilla_archive),
                    half_h,
                )
            })
            .collect();
        let fixed_mobs: Vec<(u32, RgbaTexture, bool)> = Self::FIXED_MOB_SPEC
            .iter()
            .map(|&(layer, key, half_h)| {
                (
                    layer,
                    resolve_mob_skin_texture(key, resources, vanilla_archive),
                    half_h,
                )
            })
            .collect();
        let needs_hd = steve.width > 64
            || steve.height > 64
            || custom_skin_init.width > 64
            || custom_skin_init.height > 64
            || fixed_extras.iter().any(|(_, t, _)| t.width > 64 || t.height > 64)
            || fixed_mobs.iter().any(|(_, t, _)| t.width > 64 || t.height > 64);
        let want_dim = if needs_hd { 128 } else { 64 };
        if want_dim != self.layer_dim {
            let (texture, bg) = Self::allocate(device, bgl, sampler, want_dim, self.max_layers);
            self.vk_image = vk_fast::extract_vk_image(&texture);
            self.texture = texture;
            self.bg = bg;
            self.layer_dim = want_dim;
        }
        self.dynamic_entries.clear();
        self.lru_order.clear();
        self.free_layers.clear();
        self.dynamic_gen = self.dynamic_gen.wrapping_add(1).max(1);
        self.free_layers
            .extend((entity_box_layers::DYNAMIC_SKIN_BASE..self.max_layers).rev());
        self.upload_rgba_to_layer(queue, entity_box_layers::STEVE, &steve, false);
        self.upload_rgba_to_layer(
            queue,
            entity_box_layers::CUSTOM_SELF_SKIN,
            custom_skin_init,
            false,
        );
        for (layer, tex, half_h) in &fixed_extras {
            self.upload_rgba_to_layer(queue, *layer, tex, *half_h);
        }
        for (layer, tex, half_h) in &fixed_mobs {
            self.upload_rgba_to_layer(queue, *layer, tex, *half_h);
        }
    }

    pub(crate) fn write_layer_bytes(
        &self,
        queue: &wgpu::Queue,
        layer: u32,
        w: u32,
        h: u32,
        bytes: &[u8],
    ) {
        if layer >= self.max_layers || bytes.len() != (w as usize) * (h as usize) * 4 {
            return;
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::All,
            },
            bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
    }

    pub(crate) fn upload_rgba_to_layer(
        &self,
        queue: &wgpu::Queue,
        layer: u32,
        tex: &RgbaTexture,
        is_half_height: bool,
    ) {
        let target_w = self.layer_dim;
        let target_h = if is_half_height {
            self.layer_dim / 2
        } else {
            self.layer_dim
        };
        if tex.width == target_w
            && tex.height == target_h
            && tex.rgba.len() == (target_w as usize) * (target_h as usize) * 4
        {
            self.write_layer_bytes(queue, layer, target_w, target_h, &tex.rgba);
        } else {
            let fitted = fit_rgba_to_size(tex, target_w, target_h);
            self.write_layer_bytes(queue, layer, target_w, target_h, &fitted.rgba);
        }
    }

    pub(crate) fn upload_skin_64x64(&self, queue: &wgpu::Queue, layer: u32, rgba_64x64: &[u8]) {
        if rgba_64x64.len() != 64 * 64 * 4 {
            return;
        }
        if self.layer_dim == 64 {
            self.write_layer_bytes(queue, layer, 64, 64, rgba_64x64);
        } else {
            let src = RgbaTexture {
                width: 64,
                height: 64,
                rgba: rgba_64x64.to_vec(),
            };
            let fitted = fit_rgba_to_size(&src, self.layer_dim, self.layer_dim);
            self.write_layer_bytes(queue, layer, self.layer_dim, self.layer_dim, &fitted.rgba);
        }
    }

    pub(crate) fn upload_custom_self_skin(&self, queue: &wgpu::Queue, rgba_64x64: &[u8]) {
        self.upload_skin_64x64(queue, entity_box_layers::CUSTOM_SELF_SKIN, rgba_64x64);
    }

    pub(crate) fn upload_remote_skin(&mut self, queue: &wgpu::Queue, key: u64, rgba_64x64: &[u8]) {
        if rgba_64x64.len() != 64 * 64 * 4 {
            return;
        }
        if let Some(&layer) = self.dynamic_entries.get(&key) {
            self.upload_skin_64x64(queue, layer, rgba_64x64);
            self.lru_order.retain(|&k| k != key);
            self.lru_order.push_back(key);
            return;
        }
        let layer = if let Some(free) = self.free_layers.pop() {
            free
        } else if let Some(oldest_key) = self.lru_order.pop_front() {
            self.dynamic_entries
                .remove(&oldest_key)
                .unwrap_or(entity_box_layers::DYNAMIC_SKIN_BASE)
        } else {
            return;
        };
        self.upload_skin_64x64(queue, layer, rgba_64x64);
        self.dynamic_entries.insert(key, layer);
        self.lru_order.push_back(key);
        self.dynamic_gen = self.dynamic_gen.wrapping_add(1).max(1);
    }

    #[inline]
    pub(crate) fn get_skin_layer(&self, key: u64) -> Option<u32> {
        self.dynamic_entries.get(&key).copied()
    }
}

/// billboards, and banners never overwrite one another's GPU texture in the same frame.
pub(crate) struct DynamicTextureCache {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) capacity: usize,
    pub(crate) entries: HashMap<u64, (wgpu::Texture, TexBindGroup)>,
    pub(crate) order: VecDeque<u64>,
}

impl DynamicTextureCache {
    pub(crate) fn new(width: u32, height: u32, capacity: usize) -> Self {
        Self {
            width,
            height,
            capacity: capacity.max(1),
            entries: HashMap::with_capacity(capacity.min(256)),
            order: VecDeque::with_capacity(capacity.min(256)),
        }
    }

    /// Upload/update a cached dynamic texture. Returns `(evicted_old_view, synced_bg)`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        label_prefix: &str,
        key: u64,
        rgba: &[u8],
    ) -> (bool, Option<wgpu::BindGroup>) {
        let expected = (self.width as usize) * (self.height as usize) * 4;
        if rgba.len() != expected {
            return (false, None);
        }
        if let Some((tex, bg)) = self.entries.get(&key) {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.width * 4),
                    rows_per_image: Some(self.height),
                },
                wgpu::Extent3d {
                    width: self.width,
                    height: self.height,
                    depth_or_array_layers: 1,
                },
            );
            let out_bg = bg.bg.clone();
            // Refresh recency so actively updated maps/skins stay hot in LRU order.
            self.order.retain(|&k| k != key);
            self.order.push_back(key);
            return (false, Some(out_bg));
        }
        let mut evicted = false;
        while self.entries.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                if self.entries.remove(&oldest).is_some() {
                    evicted = true;
                }
            } else {
                break;
            }
        }
        let rgba_tex = RgbaTexture {
            width: self.width,
            height: self.height,
            rgba: rgba.to_vec(),
        };
        let label = format!("{label_prefix}-{key:016x}");
        let (tex, view) = upload_rgba_texture_with_handle(device, queue, &rgba_tex, &label);
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&label),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        let out_bg = bg.clone();
        self.entries.insert(
            key,
            (
                tex,
                TexBindGroup::new(bg, &view, vk_fast::VkSamplerKind::NearestClamp),
            ),
        );
        self.order.push_back(key);
        (evicted, Some(out_bg))
    }

    #[inline]
    pub(crate) fn would_evict(&self, key: u64) -> bool {
        !self.entries.contains_key(&key) && self.entries.len() >= self.capacity
    }

    #[inline]
    pub(crate) fn get_bg(&self, key: u64) -> Option<&TexBindGroup> {
        self.entries.get(&key).map(|(_, bg)| bg)
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    #[cfg(test)]
    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Bounded GPU UI bind-group LRU cache (default [`MAX_UI_ICON_CACHE_ENTRIES`] = 512) for
/// arbitrary-resolution 2D UI icons (`ScreenTexture::DynamicUiIcon(u64)`), backing Tab-list
/// player heads, resource-pack `pack.png` thumbnails, and Multiplayer 64×64 server favicons.
///
/// Default Steve/Alex Tab-head keys are pinned so they can never be evicted by skin churn.
pub(crate) struct DynamicUiIconCache {
    pub(crate) capacity: usize,
    pub(crate) entries: HashMap<u64, (u32, u32, wgpu::Texture, wgpu::TextureView, TexBindGroup)>,
    pub(crate) order: VecDeque<u64>,
    pub(crate) pinned: HashSet<u64>,
}

impl DynamicUiIconCache {
    pub(crate) fn new(capacity: usize) -> Self {
        let mut pinned = HashSet::new();
        pinned.insert(PINNED_TAB_HEAD_STEVE_ICON_KEY);
        pinned.insert(PINNED_TAB_HEAD_ALEX_ICON_KEY);
        pinned.insert(PINNED_MODERN_FONT_ATLAS_KEY);
        pinned.insert(valkyria_ui::menus::TITLE_WORLD_ATLAS);
        pinned.insert(valkyria_ui::details::RETICLE_KEY);
        Self {
            capacity: capacity.max(1),
            entries: HashMap::with_capacity(capacity.min(256)),
            order: VecDeque::with_capacity(capacity.min(256)),
            pinned,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_ui_bg(
        device: &wgpu::Device,
        ui_bgl: &wgpu::BindGroupLayout,
        ui_uniform_buf: &wgpu::Buffer,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
        vk_sampler_kind: vk_fast::VkSamplerKind,
        glint_view: &wgpu::TextureView,
        repeat_sampler: &wgpu::Sampler,
        label: &str,
    ) -> TexBindGroup {
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: ui_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ui_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(glint_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(repeat_sampler),
                },
            ],
        });
        TexBindGroup::new(bg, view, vk_sampler_kind)
    }

    #[inline]
    pub(crate) fn would_evict(&self, key: u64, width: u32, height: u32) -> bool {
        if let Some((w, h, _, _, _)) = self.entries.get(&key) {
            *w != width || *h != height
        } else {
            self.entries.len() >= self.capacity
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ui_bgl: &wgpu::BindGroupLayout,
        ui_uniform_buf: &wgpu::Buffer,
        nearest_sampler: &wgpu::Sampler,
        linear_sampler: &wgpu::Sampler,
        glint_view: &wgpu::TextureView,
        repeat_sampler: &wgpu::Sampler,
        key: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> (bool, Option<wgpu::BindGroup>) {
        if width == 0 || height == 0 {
            return (false, None);
        }
        let Some(expected) = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
        else {
            return (false, None);
        };
        if rgba.len() != expected {
            return (false, None);
        }
        if let Some((w, h, tex, _, bg)) = self.entries.get(&key)
            && *w == width
            && *h == height
        {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            let out_bg = bg.bg.clone();
            self.order.retain(|&k| k != key);
            self.order.push_back(key);
            return (false, Some(out_bg));
        }
        let mut evicted = false;
        if self.entries.remove(&key).is_some() {
            self.order.retain(|&k| k != key);
            evicted = true;
        }
        while self.entries.len() >= self.capacity {
            if let Some(oldest) = pop_oldest_unpinned_key(&mut self.order, &self.pinned) {
                if self.entries.remove(&oldest).is_some() {
                    evicted = true;
                }
            } else {
                break;
            }
        }
        let rgba_tex = RgbaTexture {
            width,
            height,
            rgba: rgba.to_vec(),
        };
        let label = format!("cached-ui-icon-{key:016x}");
        let (tex, view) = upload_rgba_texture_with_handle(device, queue, &rgba_tex, &label);
        let (sampler, vk_kind) = if matches!(key, PINNED_MODERN_FONT_ATLAS_KEY | valkyria_ui::menus::TITLE_WORLD_ATLAS) {
            (linear_sampler, vk_fast::VkSamplerKind::LinearClamp)
        } else {
            (nearest_sampler, vk_fast::VkSamplerKind::NearestClamp)
        };
        let bg = Self::create_ui_bg(
            device,
            ui_bgl,
            ui_uniform_buf,
            &view,
            sampler,
            vk_kind,
            glint_view,
            repeat_sampler,
            &label,
        );
        let out_bg = bg.bg.clone();
        self.entries.insert(key, (width, height, tex, view, bg));
        self.order.push_back(key);
        (evicted, Some(out_bg))
    }

    /// Rebuild bind groups after a resource-pack hot-reload updates `glint_view`, preserving all
    /// cached `pack.png` / server favicon textures without re-uploading pixels.
    pub(crate) fn rebuild_bind_groups(
        &mut self,
        device: &wgpu::Device,
        ui_bgl: &wgpu::BindGroupLayout,
        ui_uniform_buf: &wgpu::Buffer,
        nearest_sampler: &wgpu::Sampler,
        linear_sampler: &wgpu::Sampler,
        glint_view: &wgpu::TextureView,
        repeat_sampler: &wgpu::Sampler,
    ) {
        for (&key, (_, _, _, view, bg)) in &mut self.entries {
            let label = format!("cached-ui-icon-r-{key:016x}");
            let (sampler, vk_kind) = if matches!(key, PINNED_MODERN_FONT_ATLAS_KEY | valkyria_ui::menus::TITLE_WORLD_ATLAS) {
                (linear_sampler, vk_fast::VkSamplerKind::LinearClamp)
            } else {
                (nearest_sampler, vk_fast::VkSamplerKind::NearestClamp)
            };
            *bg = Self::create_ui_bg(
                device,
                ui_bgl,
                ui_uniform_buf,
                view,
                sampler,
                vk_kind,
                glint_view,
                repeat_sampler,
                &label,
            );
        }
    }

    #[inline]
    pub(crate) fn get_bg(&self, key: u64) -> Option<&TexBindGroup> {
        self.entries.get(&key).map(|(_, _, _, _, bg)| bg)
    }
}

/// Padded per-entity lightmap dynamic uniform buffer (`@group(3) @binding(0)` in `entity.wgsl`).
pub(crate) struct EntityLightUniformBuffer {
    pub(crate) bgl: wgpu::BindGroupLayout,
    pub(crate) stride: u32,
    pub(crate) capacity_slots: usize,
    pub(crate) buf: wgpu::Buffer,
    pub(crate) bg: wgpu::BindGroup,
    pub(crate) staging: Vec<u8>,
    pub(crate) last_uploaded: Vec<u8>,
    /// Fast inline dedup for the first 8 slots (avoids touching `slot_dedup` HashMap on 95% of frames).
    pub(crate) small_keys: [[u32; 8]; 8],
    pub(crate) slot_dedup: FastHashMap<[u32; 8], u32>,
    pub(crate) slot_count: usize,
}

impl EntityLightUniformBuffer {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let align = device.limits().min_uniform_buffer_offset_alignment.max(32);
        let stride = 32u32.div_ceil(align) * align;
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("entity-light-dynamic-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: std::num::NonZeroU64::new(32),
                },
                count: None,
            }],
        });
        let capacity_slots = 64usize;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("entity-light-dynamic-buf"),
            size: (capacity_slots as u64) * (stride as u64),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("entity-light-dynamic-bg"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buf,
                    offset: 0,
                    size: std::num::NonZeroU64::new(32),
                }),
            }],
        });
        Self {
            bgl,
            stride,
            capacity_slots,
            buf,
            bg,
            staging: Vec::with_capacity(capacity_slots * stride as usize),
            last_uploaded: Vec::new(),
            small_keys: [[0u32; 8]; 8],
            slot_dedup: FastHashMap::with_capacity_and_hasher(64, Default::default()),
            slot_count: 0,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.staging.clear();
        if !self.slot_dedup.is_empty() {
            self.slot_dedup.clear();
        }
        self.slot_count = 0;
    }

    pub(crate) fn push(&mut self, params: [f32; 4], overlay_color: [f32; 4]) -> u32 {
        let key = [
            params[0].to_bits(),
            params[1].to_bits(),
            params[2].to_bits(),
            params[3].to_bits(),
            overlay_color[0].to_bits(),
            overlay_color[1].to_bits(),
            overlay_color[2].to_bits(),
            overlay_color[3].to_bits(),
        ];
        let inline_len = self.slot_count.min(8);
        for i in 0..inline_len {
            if self.small_keys[i] == key {
                return i as u32;
            }
        }
        if self.slot_count > 8
            && let Some(&existing) = self.slot_dedup.get(&key)
        {
            return existing;
        }
        let slot = self.slot_count as u32;
        let start = self.staging.len();
        self.staging.resize(start + self.stride as usize, 0);
        self.staging[start..start + 16].copy_from_slice(bytemuck::bytes_of(&params));
        self.staging[start + 16..start + 32].copy_from_slice(bytemuck::bytes_of(&overlay_color));
        if self.slot_count < 8 {
            self.small_keys[self.slot_count] = key;
        } else {
            self.slot_dedup.insert(key, slot);
        }
        self.slot_count += 1;
        slot
    }

    pub(crate) fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.slot_count == 0 {
            return;
        }
        if self.last_uploaded.as_slice() == self.staging.as_slice() {
            return;
        }
        if self.slot_count > self.capacity_slots {
            self.capacity_slots = self.slot_count.next_power_of_two();
            self.buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("entity-light-dynamic-buf"),
                size: (self.capacity_slots as u64) * (self.stride as u64),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("entity-light-dynamic-bg"),
                layout: &self.bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.buf,
                        offset: 0,
                        size: std::num::NonZeroU64::new(32),
                    }),
                }],
            });
        }
        queue.write_buffer(&self.buf, 0, &self.staging);
        self.last_uploaded.clear();
        self.last_uploaded.extend_from_slice(&self.staging);
    }

    #[inline]
    pub(crate) fn dynamic_offset(&self, slot: u32) -> u32 {
        slot * self.stride
    }
}
