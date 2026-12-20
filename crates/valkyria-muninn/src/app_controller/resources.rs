//! Resource pack order, icon uploads and live asset reloads.

use super::{AppMode, ValkyriaAppController, language_infos_to_ui};
use crate::item_icons::set_active_biome_colormaps;
use crate::singleplayer_sim::{load_available_resource_packs, ui_icon_key};
use valkyria_ui::resource_pack_and_lang_screens::ResourcePacksScreenState;
use std::path::PathBuf;
use std::sync::Arc;

/// Resource priority is server pack first, then the user's packs in UI order.
/// Accept just these fields so reloading works while a session is mutably borrowed.
pub(super) fn pack_paths(server: Option<&PathBuf>, selected: &[String]) -> Vec<PathBuf> {
    let dir = &crate::paths().packs;
    server
        .into_iter()
        .cloned()
        .chain(
            selected
                .iter()
                .filter_map(|name| valkyria_settings::options::resolve_resource_pack_path(dir, name)),
        )
        .collect()
}

impl ValkyriaAppController {
    pub(crate) fn resolve_user_pack_paths(&self) -> Vec<PathBuf> {
        pack_paths(None, &self.selected_resource_packs)
    }

    pub(crate) fn build_active_pack_stack_paths(&self) -> Vec<PathBuf> {
        pack_paths(self.active_server_pack.as_ref(), &self.selected_resource_packs)
    }
    pub(crate) fn build_active_pack_stack(&self) -> Option<valkyria_assets::resource_packs::ResourcePackStack> {
        let pack_paths = self.build_active_pack_stack_paths();
        if pack_paths.is_empty() {
            return None;
        }
        let base_src = valkyria_assets::resource_packs::ResourcePackSource::open(&self.client_jar_path).ok()?;
        let mut stack = valkyria_assets::resource_packs::ResourcePackStack::new(base_src);
        for p in &pack_paths {
            if let Ok(ov) = valkyria_assets::resource_packs::ResourcePackSource::open(p) {
                stack.push_lowest_overlay(ov);
            }
        }
        Some(stack)
    }

    pub(crate) fn queue_ui_icon_upload(&mut self, key: u64, tex: valkyria_assets::RgbaTexture) {
        if self.uploaded_ui_icon_keys.insert(key) {
            self.pending_ui_icon_uploads
                .push((key, tex.width, tex.height, tex.rgba));
        }
    }

    pub(crate) fn build_resource_packs_state(&mut self) -> ResourcePacksScreenState {
        let discovered = load_available_resource_packs();
        let mut all_packs = Vec::with_capacity(discovered.len());
        for (entry, icon_opt) in discovered {
            if let Some((key, tex)) = icon_opt {
                self.queue_ui_icon_upload(key, tex);
            }
            all_packs.push(entry);
        }
        let mut selected = Vec::new();
        for id in &self.selected_resource_packs {
            if let Some(found) = all_packs.iter().find(|p| &p.id == id) {
                selected.push(found.clone());
            }
        }
        let available: Vec<_> = all_packs
            .into_iter()
            .filter(|p| !self.selected_resource_packs.contains(&p.id))
            .collect();
        let mut state = ResourcePacksScreenState::new(available, selected);
        if let Some(default_key) = self.default_pack_icon_key {
            for entry in &mut state.selected {
                if entry.is_default {
                    entry.icon_key = Some(default_key);
                }
            }
        }
        state
    }

    pub(super) fn reload_resources(&mut self, snapshot: &valkyria_assets::reload_snapshot::ResourceReloadSnapshot) {
        self.block_atlas = Arc::clone(&snapshot.block_atlas);
        self.item_atlas = Arc::clone(&snapshot.item_atlas);
        self.block_icon_atlas = Arc::clone(&snapshot.block_icon_atlas);
        self.i18n = snapshot.i18n.clone();
        valkyria_ui::i18n_bridge::set_ui_translations(self.i18n.entries().clone());
        self.sync_force_unicode_font();
        let discovered_langs = language_infos_to_ui(&snapshot.available_languages);
        if !discovered_langs.is_empty() {
            self.available_languages = discovered_langs;
            if let AppMode::Language { state, .. } = &mut self.mode {
                state.set_languages(&self.available_languages);
            }
        }
        self.pack_overlays = crate::session::PackOverlays::from(snapshot);
        if let Some(default_icon) = snapshot.pack_icons.get("__default__") {
            let key = ui_icon_key("pack:__default__");
            self.default_pack_icon_key = Some(key);
            self.uploaded_ui_icon_keys.insert(key);
            self.pending_ui_icon_uploads.push((
                key,
                default_icon.width,
                default_icon.height,
                default_icon.rgba.clone(),
            ));
        }
        if !snapshot.splashes.is_empty() {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as usize)
                .unwrap_or(0);
            self.splash_text = snapshot.splashes[seed % snapshot.splashes.len()].clone();
        }
        let pack_paths = self.build_active_pack_stack_paths();
        self.menu_audio.reload_resource_pack_sounds(&pack_paths);

        if let Some(session) = self.mode.live_session() {
            session.apply_snapshot_with_overlays(snapshot, self.pack_overlays.clone());
            session.audio.reload_resource_pack_sounds(&pack_paths);
        } else {
            // While in game the session publishes this when it updates its caches.
            set_active_biome_colormaps(self.pack_overlays.biome_colormaps.clone());
        }
    }
}
