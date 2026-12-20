//! Bake custom server skulls into the spare tail of the block icon sheet.
use super::{GameSession, render_items::extract_skull_owner_profile};
use valkyria_assets::block_icons::{BLOCK_ICON_TILE_SIZE, HEAD_TILES, bake_player_head, head_tile_origin};
use valkyria_nbt::ItemStack;
use valkyria_ui::screens::{ItemIconAtlas, SlotItem};
use std::collections::HashMap;

type Id = [u8; 16];

#[derive(Default)]
pub(super) struct HeadIcons {
    pub dirty: bool,
    visible: Vec<Id>,
    tiles: HashMap<Id, u32>,
    pub pending: Vec<(u32, Vec<u8>)>,
}

fn profile(stack: &ItemStack) -> Option<(Id, Option<String>)> {
    if stack.item_id != 397 || stack.damage != 3 { return None; }
    let (uuid, mut url) = extract_skull_owner_profile(stack.nbt.as_ref())?;
    if let Some(s) = &mut url {
        let path = s.strip_prefix("https://textures.minecraft.net/texture/")
            .or_else(|| s.strip_prefix("http://textures.minecraft.net/texture/"))?;
        if !(32..=64).contains(&path.len()) || !path.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        *s = format!("https://textures.minecraft.net/texture/{path}");
    }
    Some((uuid,url))
}

impl GameSession {
    pub(super) fn update_head_icons(&mut self) {
        if self.extras.heads.dirty {
            self.extras.heads.dirty = false;
            self.extras.heads.visible.clear();
            let mut profiles = Vec::new();
            for st in self.inventory.slots.iter().flatten().chain(self.inventory.cursor.iter())
                .chain(self.screen.container().into_iter().flat_map(|c| c.slots.iter().flatten())) {
                if let Some((id,url)) = profile(st) && !self.extras.heads.visible.contains(&id) {
                    self.extras.heads.visible.push(id);
                    profiles.push((id,url));
                    if profiles.len() == HEAD_TILES as usize { break; }
                }
            }
            for p in profiles {
                if !self.extras.heads.tiles.contains_key(&p.0) && self.skin_cache.get(p.0).is_none() {
                    self.request_skull_profile(Some(p));
                }
            }
        }
        let heads = &mut self.extras.heads;
        let mut changed = false;
        for &id in &heads.visible {
            if heads.tiles.contains_key(&id) { continue; }
            let Some(skin) = self.skin_cache.get(id) else { continue };
            let Some(pixels) = bake_player_head(&skin.skin_rgba) else { continue };
            let slot = if heads.tiles.len() < HEAD_TILES as usize {
                heads.tiles.len() as u32
            } else {
                let Some(&old) = heads.tiles.keys().find(|k| !heads.visible.contains(k)) else { break };
                heads.tiles.remove(&old).unwrap()
            };
            heads.tiles.insert(id,slot);
            heads.pending.push((slot,pixels));
            changed = true;
        }
        if changed {
            self.caches.inventory_screen.get_mut().key = None;
            self.caches.chest_screen.get_mut().key = None;
            self.caches.crafting_screen.get_mut().key = None;
            self.caches.creative_screen.get_mut().key = None;
            self.caches.hud_state.get_mut().key_hash = 0;
            self.extras.inventory_tick = None;
        }
    }

    pub(super) fn head_uv(&self, stack: &ItemStack) -> Option<[f32;4]> {
        let (id,_) = profile(stack)?;
        let slot = *self.extras.heads.tiles.get(&id)?;
        let tex = &self.block_icon_atlas.texture;
        let (x,y) = head_tile_origin(tex.width,tex.height,slot)?;
        let (w,h) = (tex.width as f32, tex.height as f32);
        Some([x as f32/w, y as f32/h, (x+BLOCK_ICON_TILE_SIZE) as f32/w, (y+BLOCK_ICON_TILE_SIZE) as f32/h])
    }

    pub(super) fn inventory_icon(&self, st: &ItemStack, advanced: bool) -> SlotItem {
        let mut slot = crate::item_icons::to_slot_item_with_advanced(st, &self.block_atlas, &self.item_atlas,
            Some(&self.block_icon_atlas), advanced);
        if let Some(uv) = self.head_uv(st) {
            slot.atlas = ItemIconAtlas::BlockIcons;
            slot.uv = Some(uv);
        }
        slot
    }
}
