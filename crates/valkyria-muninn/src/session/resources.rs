//! Synchronize resource packs with session atlases, caches and pending GPU uploads.

mod server_pack;

use super::GameSession;
use super::render_items::{TAB_HEAD_ALEX_ICON_KEY, TAB_HEAD_STEVE_ICON_KEY, skin_key_from_uuid};
use crate::item_icons::{populate_creative_icon_overrides, set_active_biome_colormaps};
use valkyria_assets::block_icons::BlockIconAtlas;
use valkyria_assets::extra_textures::BiomeColormaps;
use valkyria_assets::flipbook::FlipbookAnimator;
use valkyria_assets::{BlockAtlas, RgbaTexture};
use valkyria_models::wave5_layers::{compose_banner_from_masks, compose_banner_rgba};
use valkyria_render::biome_colormaps_to_buffers;
use valkyria_ui::containers_ui::CreativeInventoryState;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Pack assets needed by new sessions as well as a running game. Optional
/// fields let the initial connection supply only the resources available yet.
#[derive(Clone, Default)]
pub(crate) struct PackOverlays {
    pub(crate) flipbooks: Option<FlipbookAnimator>,
    pub(crate) banner_base: Option<Vec<u8>>,
    pub(crate) banner_masks: Option<HashMap<String, Vec<u8>>>,
    pub(crate) clouds: Option<(Vec<u8>, u32, u32)>,
    pub(crate) biome_colormaps: Option<BiomeColormaps>,
    pub(crate) skin_steve: Option<RgbaTexture>,
    pub(crate) skin_alex: Option<RgbaTexture>,
}

impl From<&valkyria_assets::reload_snapshot::ResourceReloadSnapshot> for PackOverlays {
    fn from(snapshot: &valkyria_assets::reload_snapshot::ResourceReloadSnapshot) -> Self {
        let entities = &snapshot.extra_entity_assets;
        let clouds = &snapshot.environment_textures.clouds;
        Self {
            flipbooks: Some(snapshot.flipbooks.clone()),
            banner_base: Some(entities.special_world.banner_base.rgba.clone()),
            banner_masks: Some(
                entities
                    .banner_patterns
                    .iter()
                    .map(|(key, image)| (key.clone(), image.as_raw().clone()))
                    .collect(),
            ),
            clouds: Some((clouds.rgba.clone(), clouds.width, clouds.height)),
            biome_colormaps: Some(snapshot.biome_colormaps.clone()),
            skin_steve: Some(snapshot.gui_textures.skin_steve.clone()),
            skin_alex: entities.entity_variants.textures.get("alex").cloned(),
        }
    }
}

impl GameSession {
    /// Atomically apply a unified 12-domain `ResourceReloadSnapshot` to this live session,
    /// synchronizing CPU-side block/item/icon atlases, flipbook animations, creative tab slot UVs,
    /// empty armor slot UVs, and banner masks with the freshly uploaded GPU textures.
    pub(crate) fn apply_snapshot_with_overlays(
        &mut self,
        snapshot: &valkyria_assets::reload_snapshot::ResourceReloadSnapshot,
        overlays: PackOverlays,
    ) {
        self.block_atlas = Arc::clone(&snapshot.block_atlas);
        self.item_atlas = Arc::clone(&snapshot.item_atlas);
        self.block_icon_atlas = Arc::clone(&snapshot.block_icon_atlas);
        *self.caches.gpu_particles.get_mut() = Default::default();
        *self.caches.gpu_nametags.get_mut() = Default::default();
        self.extras.heads = Default::default();
        self.extras.heads.dirty = true;
        self.extras.inventory_tick = None;
        refresh_creative_icons(
            &mut self.creative_state,
            &self.block_atlas,
            &self.item_atlas,
            &self.block_icon_atlas,
        );
        self.uploaded_banner_keys.clear();
        self.last_uploaded_banner_hash = None;
        self.requeue_maps_and_skins();

        self.apply_cached_pack_overlays(overlays);
    }

    fn requeue_maps_and_skins(&mut self) {
        // GPU `reload_all_resources` clears `map_cache` and `skin_cache`, so immediately
        // re-queue all cached `S34PacketMaps` and resolved player/NPC skins from CPU memory.
        self.uploaded_map_ids.clear();
        self.last_uploaded_map_id = None;
        self.pending_keyed_map_uploads.clear();
        for (&map_id, ms) in &mut self.client_maps {
            let rgba = ms.decode_rgba().to_vec();
            if rgba.len() == 128 * 128 * 4 {
                self.uploaded_map_ids.insert(map_id);
                self.pending_keyed_map_uploads.push((map_id, rgba));
            }
        }
        self.uploaded_skin_keys.clear();
        self.pending_keyed_skin_uploads.clear();
        self.uploaded_cape_keys.clear();
        self.pending_keyed_cape_uploads.clear();
        self.pending_custom_skin_rgba = self.extras.local_pixels.clone();
        self.extras.fallback_uploaded = false;
        let local = super::render_items::parse_uuid_str(&self.self_uuid);
        for (&uuid, resolved) in self.skin_cache.iter_memory() {
            let skin_key = skin_key_from_uuid(uuid);
            if let Some((pixels, _, _)) = &resolved.cape_rgba
                && pixels.len() == 64 * 32 * 4
            {
                self.uploaded_cape_keys.insert(skin_key);
                self.pending_keyed_cape_uploads.push((skin_key, pixels.clone()));
                if local == Some(uuid) {
                    self.pending_custom_cape_rgba = Some(pixels.clone());
                }
            }
            if resolved.skin_rgba.len() == 64 * 64 * 4 {
                self.uploaded_skin_keys.insert(skin_key);
                self.pending_keyed_skin_uploads
                    .push((skin_key, resolved.skin_rgba.clone()));
            }
        }
    }

    /// Apply shared pack data on initial connection and full resource reload.
    /// Missing values leave that domain's current data intact.
    pub(crate) fn apply_cached_pack_overlays(&mut self, overlays: PackOverlays) {
        let PackOverlays {
            flipbooks,
            banner_base,
            banner_masks,
            clouds,
            biome_colormaps,
            skin_steve,
            skin_alex,
        } = overlays;
        if let Some(fb) = flipbooks {
            self.flipbooks = Some(fb);
            self.pending_block_atlas_updates.clear();
            self.pending_item_atlas_updates.clear();
            self.flipbook_item_sync_needed = true;
        }
        if let Some(base) = banner_base {
            self.banner_base_rgba = Some(base);
        }
        if let Some(masks) = banner_masks {
            self.banner_pattern_masks = masks;
        }
        if let Some(c) = clouds {
            self.cloud_rgba = Some(c);
            self.caches.fancy_clouds.get_mut().key = None;
        }
        self.caches.invalidate_resources();
        self.item_physics.clear();
        if let Some(cm) = biome_colormaps {
            self.biome_colormap_buffers = biome_colormaps_to_buffers(&cm);
            set_active_biome_colormaps(Some(cm.clone()));
            self.biome_colormaps = Some(cm);
        }
        if let Some(texture) = skin_steve {
            self.queue_tab_icon(TAB_HEAD_STEVE_ICON_KEY, texture);
        }
        if let Some(texture) = skin_alex {
            self.queue_tab_icon(TAB_HEAD_ALEX_ICON_KEY, texture);
        }
    }

    fn queue_tab_icon(&mut self, key: u64, texture: RgbaTexture) {
        let RgbaTexture {
            width, height, rgba, ..
        } = texture;
        if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
            return;
        }
        self.uploaded_ui_icon_keys.insert(key);
        self.pending_keyed_ui_icon_uploads.retain(|(k, ..)| *k != key);
        self.pending_keyed_ui_icon_uploads.push((key, width, height, rgba));
    }

    pub(crate) fn invalidate_gpu_nametags(&self) {
        self.caches.gpu_nametags.borrow_mut().mesh_version = 0;
    }

    /// Take any newly downloaded `S48` server resource pack path waiting to be overlaid.
    pub fn take_pending_server_pack_apply(&mut self) -> Option<PathBuf> {
        self.pending_server_pack_apply.take()
    }

    /// Composes a real 64×64 RGBA banner texture using vanilla PNG pattern masks (`compose_banner_from_masks`),
    /// falling back to procedural `compose_banner_rgba` if `client.zip` masks were unavailable.
    pub(super) fn compose_banner_texture(&self, base_color: u8, patterns: &[(String, u8)]) -> Vec<u8> {
        if let Some(base_rgba) = &self.banner_base_rgba {
            let mut mask_layers: Vec<(&[u8], u8)> = Vec::with_capacity(1 + patterns.len());
            if let Some(b_mask) = self.banner_pattern_masks.get("b") {
                mask_layers.push((b_mask.as_slice(), base_color & 0x0F));
            }
            for (code, dye) in patterns {
                if let Some(m) = self.banner_pattern_masks.get(code.as_str()) {
                    mask_layers.push((m.as_slice(), dye & 0x0F));
                }
            }
            if !mask_layers.is_empty() {
                return compose_banner_from_masks(base_rgba, &mask_layers);
            }
        }
        compose_banner_rgba(base_color, patterns)
    }
}

pub(super) fn refresh_creative_icons(
    creative: &mut CreativeInventoryState,
    blocks: &BlockAtlas,
    items: &BlockAtlas,
    icons: &BlockIconAtlas,
) {
    populate_creative_icon_overrides(creative, blocks, items, Some(icons));
    creative.empty_armor_uvs = Some(
        [
            "empty_armor_slot_helmet",
            "empty_armor_slot_chestplate",
            "empty_armor_slot_leggings",
            "empty_armor_slot_boots",
        ]
        .map(|name| {
            let t = items.get(name);
            [t.u0, t.v0, t.u1, t.v1]
        }),
    );
}

/// Session animations use the same archive as the startup texture atlas.
pub(super) fn load_vanilla_flipbooks() -> Option<FlipbookAnimator> {
    FlipbookAnimator::load_from_jar(&crate::paths().jar).ok()
}
