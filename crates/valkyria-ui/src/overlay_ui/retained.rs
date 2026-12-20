//! Retain only the settled library. Cursor motion, previews and editor controls
//! use the live path. The same version is used for CPU geometry and GPU upload.
use super::*;
use crate::overlay_state::OverlayPrefs;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[derive(Clone, Debug)]
pub(super) struct CatalogCache {
    version: u64,
    batches: Arc<ScreenDrawBatches>,
    changed: f64,
    state: u64,
    category: ModCategory,
    keyboard: Option<ModId>,
    scroll: f32,
    resolution: [u32; 2],
    pointer: [f32; 2],
    query: String,
    username: String,
    host: String,
    profile: String,
    skin: Option<u64>,
    prefs: OverlayPrefs,
    enabled: [bool; ModId::ALL.len()],
    font: bool,
}

pub fn build_retained_catalog(
    rt: &mut OverlayRuntime,
    ui: &mut OverlayUiState,
    tel: &OverlayTelemetry,
    res: ScaledResolution,
    pointer: [f32; 2],
    font: Option<&ModernFontAtlas>,
) -> Option<(u64, Arc<ScreenDrawBatches>)> {
    if !catalog::active(rt)
        || rt.search_focused
        || rt.toast.is_some()
        || rt.dragging_glass
        || rt.color_picker.is_some()
        || rt.capturing_keybind.is_some()
    {
        ui.catalog_cache = None;
        return None;
    }
    let now = tel.elapsed_secs;
    let resolution = [res.display_width, res.display_height];
    let profile = rt.store.profile();
    let enabled = ModId::ALL.map(|id| profile.get(id).enabled);
    let reusable = ui.catalog_cache.as_ref().is_some_and(|old| {
        old.state == rt.state_version
            && old.resolution == resolution
            && old.scroll == rt.scroll_y
            && old.category == rt.category
            && old.keyboard == rt.keyboard_mod
            && old.query == rt.search_query
            && old.username == tel.username
            && old.host == tel.server_host
            && old.profile == rt.store.active_profile
            && old.skin == tel.profile_skin
            && old.prefs == rt.store.prefs
            && old.enabled == enabled
            && old.font == font.is_some()
    });
    let same = ui
        .catalog_cache
        .as_ref()
        .filter(|old| reusable && old.pointer == pointer && now >= old.changed && !ui.live_preview);
    let changed = same.map_or(now, |old| old.changed);
    // Allow hover, card and page transitions to settle. Advance the clock on
    // hits so the next pointer movement still animates from the last position.
    if let Some(old) = same
        && (now - changed >= 1.0 || rt.store.prefs.reduce_motion)
        && rt.scroll_y == ui.motion.grid_scroll
    {
        rt.prune_clicks(now);
        ui.motion.advance(rt, tel);
        return Some((old.version, Arc::clone(&old.batches)));
    }
    let reuse = ui.catalog_cache.take().filter(|_| reusable);
    let batches = Arc::new(build_overlay_full_batches(
        rt, ui, tel, res, pointer[0], pointer[1], font,
    ));
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let version = (0xEA_u64 << 56) | NEXT.fetch_add(1, Ordering::Relaxed);
    let mut entry = reuse.unwrap_or_else(|| {
        Box::new(CatalogCache {
            version,
            batches: Arc::clone(&batches),
            changed,
            state: rt.state_version,
            category: rt.category,
            keyboard: rt.keyboard_mod,
            scroll: rt.scroll_y,
            resolution,
            pointer,
            query: rt.search_query.clone(),
            username: tel.username.clone(),
            host: tel.server_host.clone(),
            profile: rt.store.active_profile.clone(),
            skin: tel.profile_skin,
            prefs: rt.store.prefs.clone(),
            enabled,
            font: font.is_some(),
        })
    });
    entry.pointer = pointer;
    entry.changed = changed;
    entry.version = version;
    entry.batches = Arc::clone(&batches);
    ui.catalog_cache = Some(entry);
    Some((version, batches))
}
