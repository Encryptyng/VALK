//! Poll asset workers and schedule texture uploads before simulation.

use crate::session::GameSession;
use crate::session::render_items::{
    banner_item_base_and_patterns, banner_spec_hash, extract_skull_te_profile, parse_uuid_str, skin_key_from_uuid,
    tab_head_ui_icon_key,
};
use valkyria_assets::flipbook::{AtlasDomain, calculate_celestial_angle};
use valkyria_world::tile_entity_store::TileEntityData;

impl GameSession {
    pub(super) fn tick_skin_uploads(&mut self) {
        // Trigger non-blocking skin fetches for any chunk-loaded `TileEntityData::Skull` player heads
        let te_len = self.tile_entities.len();
        if te_len != self.last_skull_te_count {
            self.last_skull_te_count = te_len;
            let skull_profiles: Vec<([u8; 16], Option<String>)> = self
                .tile_entities
                .iter()
                .filter_map(|(_, te)| match te {
                    TileEntityData::Skull {
                        skull_type: 3,
                        owner_id,
                        owner_textures_b64,
                        ..
                    } => extract_skull_te_profile(owner_id.as_deref(), owner_textures_b64.as_deref()),
                    _ => None,
                })
                .collect();
            for prof in skull_profiles {
                self.request_skull_profile(Some(prof));
            }
        }
        let local_uuid_bytes = parse_uuid_str(&self.self_uuid);
        for (uuid, resolved) in self.skin_cache.poll_ready() {
            let is_local = local_uuid_bytes == Some(uuid);
            let skin_key = skin_key_from_uuid(uuid);
            if resolved.skin_rgba.len() == 64 * 64 * 4 {
                self.uploaded_skin_keys.insert(skin_key);
                // Keep the cache bounded even on servers cycling many NPC skins.
                if let Some(mask) = valkyria_models::cosmetics::SkinMask::from_rgba(&resolved.skin_rgba) {
                    if is_local {
                        self.extras.local_mask = Some(mask);
                    } else if self.extras.skin_masks.len() < 512 || self.extras.skin_masks.contains_key(&skin_key) {
                        self.extras.skin_masks.insert(skin_key, mask);
                    }
                }
                self.pending_keyed_skin_uploads
                    .push((skin_key, resolved.skin_rgba.clone()));
                // Only upload into the 2D UI icon cache when this UUID is actually in the Tab list
                // (or is the local player), preventing non-tab lobby NPCs from churning UI icons.
                if is_local || self.tab_players.contains_key(&uuid) {
                    let ui_key = tab_head_ui_icon_key(uuid);
                    self.uploaded_ui_icon_keys.insert(ui_key);
                    self.pending_keyed_ui_icon_uploads
                        .push((ui_key, 64, 64, resolved.skin_rgba.clone()));
                }
                if is_local {
                    self.self_slim_arms = resolved.is_slim_alex;
                    self.self_has_custom_skin = true;
                    self.extras.local_pixels = Some(resolved.skin_rgba.clone());
                    self.caches.first_person_mesh.get_mut().base_key = None;
                    self.caches.paper_doll.get_mut().key = None;
                    self.pending_custom_skin_rgba = Some(resolved.skin_rgba);
                }
            }
            if let Some((cape_rgba, _, _)) = resolved.cape_rgba
                && cape_rgba.len() == 64 * 32 * 4
            {
                self.uploaded_cape_keys.insert(skin_key);
                self.pending_keyed_cape_uploads.push((skin_key, cape_rgba.clone()));
                if is_local {
                    self.pending_custom_cape_rgba = Some(cape_rgba);
                    self.self_has_cape = true;
                }
            }
        }
        self.update_head_icons();
    }

    pub(super) fn tick_map_and_banner_uploads(&mut self) {
        // Switch GPU FilledMap texture when holding a different map ID (`S34PacketMaps`)
        if let Some(held) = self.inventory.held_item()
            && held.item_id == 358
        {
            let map_id = i32::from(held.damage);
            if self.last_uploaded_map_id != Some(map_id)
                && let Some(ms) = self.client_maps.get_mut(&map_id)
            {
                let rgba = ms.decode_rgba().to_vec();
                if rgba.len() == 128 * 128 * 4 {
                    self.pending_filled_map_rgba = Some(rgba);
                    self.last_uploaded_map_id = Some(map_id);
                }
            }
        }
        // Compose dynamic 64x64 RGBA texture for held Banner (with BlockEntityTag.Base & Patterns)
        // or placed world Banner tile entity using real PNG masks
        let banner_spec = self
            .inventory
            .held_item()
            .filter(|st| st.item_id == 425)
            .map(banner_item_base_and_patterns)
            .or_else(|| {
                self.tile_entities.iter().find_map(|(_, te)| match te {
                    TileEntityData::Banner { base_color, patterns } => Some((*base_color, patterns.clone())),
                    _ => None,
                })
            });
        if let Some((base_color, patterns)) = banner_spec {
            let h = banner_spec_hash(base_color, &patterns);
            if self.last_uploaded_banner_hash != Some(h) {
                let rgba = self.compose_banner_texture(base_color, &patterns);
                if self.uploaded_banner_keys.insert(h) {
                    self.pending_keyed_banner_uploads.push((h, rgba.clone()));
                }
                self.pending_banner_rgba = Some(rgba);
                self.last_uploaded_banner_hash = Some(h);
            }
        }
        // Upload every distinct world banner into the keyed GPU banner cache (`CachedBanner`)!
        let missing_banners: Vec<(u64, u8, Vec<(String, u8)>)> = self
            .tile_entities
            .iter()
            .filter_map(|(_, te)| match te {
                TileEntityData::Banner { base_color, patterns } => {
                    let h = banner_spec_hash(*base_color, patterns);
                    if !self.uploaded_banner_keys.contains(&h) {
                        Some((h, *base_color, patterns.clone()))
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .collect();
        for (h, base_color, patterns) in missing_banners {
            if self.uploaded_banner_keys.insert(h) {
                let rgba = self.compose_banner_texture(base_color, &patterns);
                self.pending_keyed_banner_uploads.push((h, rgba));
            }
        }
    }

    pub(super) fn tick_animated_textures(&mut self, yaw_deg: f32) {
        // Advance 20 TPS animated flipbook textures (water, lava, fire, portal, prismarine, clock, compass)
        if let Some(fb) = &mut self.flipbooks {
            let celestial = calculate_celestial_angle(self.time_of_day, 0.0);
            let compass_pos = [self.physics.pos_x, self.physics.pos_y, self.physics.pos_z];
            let is_surface_world = self.dimension == 0;
            let patches = fb.tick_all_patches(
                self.time_of_day.wrapping_add(self.tick_count as i64),
                celestial,
                compass_pos,
                yaw_deg,
                self.spawn_pos,
                is_surface_world,
            );
            let mut uploaded_compass = false;
            let mut uploaded_clock = false;
            for patch in patches {
                match patch.domain {
                    AtlasDomain::Blocks => {
                        if let Some((ox, oy, tile_px, rgba)) = patch.copy_for_atlas(&self.block_atlas) {
                            self.pending_block_atlas_updates.push((ox, oy, tile_px, rgba));
                        }
                    }
                    AtlasDomain::Items => {
                        if patch.tile_name == "compass" {
                            uploaded_compass = true;
                        } else if patch.tile_name == "clock" {
                            uploaded_clock = true;
                        }
                        if let Some((ox, oy, tile_px, rgba)) = patch.copy_for_atlas(&self.item_atlas) {
                            self.pending_item_atlas_updates.push((ox, oy, tile_px, rgba));
                        }
                    }
                }
            }
            if self.flipbook_item_sync_needed {
                self.flipbook_item_sync_needed = false;
                for (name, already) in [("compass", uploaded_compass), ("clock", uploaded_clock)] {
                    if !already
                        && let Some(sprite) = fb.get(name)
                        && let Some((ox, oy, tile_w, tile_h)) = self.item_atlas.tile_rect_px(name)
                    {
                        let tile_sz = tile_w.min(tile_h);
                        if tile_sz == 0 {
                            continue;
                        }
                        let rgba = if sprite.frame_width == tile_sz && sprite.frame_height == tile_sz {
                            sprite.current_rgba().to_vec()
                        } else {
                            let mut out = vec![0u8; (tile_sz * tile_sz * 4) as usize];
                            let src = sprite.current_rgba();
                            for y in 0..tile_sz {
                                let sy = (y * sprite.frame_height / tile_sz).min(sprite.frame_height.saturating_sub(1));
                                for x in 0..tile_sz {
                                    let sx =
                                        (x * sprite.frame_width / tile_sz).min(sprite.frame_width.saturating_sub(1));
                                    let si = ((sy * sprite.frame_width + sx) * 4) as usize;
                                    let di = ((y * tile_sz + x) * 4) as usize;
                                    if si + 4 <= src.len() {
                                        out[di..di + 4].copy_from_slice(&src[si..si + 4]);
                                    }
                                }
                            }
                            out
                        };
                        self.pending_item_atlas_updates.push((ox, oy, tile_sz, rgba));
                    }
                }
            }
        }
    }
}
